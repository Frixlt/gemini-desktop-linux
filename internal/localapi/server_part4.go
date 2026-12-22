package localapi

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"io"
	"net/http"
	"strings"
	"time"
)

// enrichGeneratedImages matches generated image URLs from server media artifacts to their corresponding conversation turns.
// Turns with generated images lacking a placeholder (`image_generation_content/`) are still recovered via exact ResponseID/RequestID matching,
// while using stale-while-revalidate to avoid synchronous blocking when opening plain-text conversations.
func (s *Server) enrichGeneratedImages(ctx context.Context, convID string, turns []proto.ConversationTurn) {
	if s.robinCli == nil || len(turns) == 0 {
		return
	}
	hasPlaceholder := false
	for i := range turns {
		if strings.Contains(turns[i].ModelText, "googleusercontent.com/image_generation_content/") {
			hasPlaceholder = true
			break
		}
	}

	var media []proto.AppArtifact
	if hasPlaceholder {
		media = s.getCachedMediaArtifacts(ctx, false)
	} else {
		const ttl = 30 * time.Second
		s.mediaMu.Lock()
		cached := s.mediaCache
		stale := s.mediaCacheAt.IsZero() || time.Since(s.mediaCacheAt) >= ttl
		s.mediaMu.Unlock()
		if stale {
			s.warmMediaCacheAsync()
		}
		media = cached
	}
	filterConv := func(all []proto.AppArtifact) []proto.AppArtifact {
		var out []proto.AppArtifact
		for _, m := range all {
			if m.ConversationID == convID && m.URL != "" {
				out = append(out, m)
			}
		}
		return out
	}

	convMedia := filterConv(media)
	// If a placeholder exists but the cache has no media for this conversation, force a single refresh (for newly generated images).
	if len(convMedia) == 0 && hasPlaceholder {
		media = s.getCachedMediaArtifacts(ctx, true)
		convMedia = filterConv(media)
	}
	if len(convMedia) == 0 {
		return
	}

	// Sort oldest-first so multi-image turns align with placeholder order.
	for i := 0; i < len(convMedia)-1; i++ {
		for j := i + 1; j < len(convMedia); j++ {
			if convMedia[j].CreatedAtUnix < convMedia[i].CreatedAtUnix {
				convMedia[i], convMedia[j] = convMedia[j], convMedia[i]
			}
		}
	}

	used := make([]bool, len(convMedia))
	// Pass 1: exact ResponseID / RequestID match (regardless of whether a placeholder is present).
	for i := range turns {
		t := &turns[i]
		for mi, m := range convMedia {
			if used[mi] {
				continue
			}
			if (m.ResponseID != "" && m.ResponseID == t.ResponseID) ||
				(m.RequestID != "" && m.RequestID == t.RequestID) {
				t.GeneratedImages = append(t.GeneratedImages, proto.GeneratedImage{
					URL:   m.URL,
					Title: m.Title,
				})
				used[mi] = true
			}
		}
	}
	// Pass 2: match remaining placeholder turns without an ID match by creation timestamp proximity (+/-180s).
	// Cap matches per turn at its placeholder count so it does not absorb images from adjacent turns.
	for i := range turns {
		t := &turns[i]
		needed := strings.Count(t.ModelText, "googleusercontent.com/image_generation_content/")
		if len(t.GeneratedImages) > 0 || needed == 0 {
			continue
		}
		for mi, m := range convMedia {
			if used[mi] {
				continue
			}
			diff := m.CreatedAtUnix - t.TimestampUnix
			if diff < 0 {
				diff = -diff
			}
			if diff <= 180 || len(convMedia) == 1 {
				t.GeneratedImages = append(t.GeneratedImages, proto.GeneratedImage{
					URL:   m.URL,
					Title: m.Title,
				})
				used[mi] = true
				if len(t.GeneratedImages) >= needed {
					break
				}
			}
		}
	}
}

func (s *Server) handleRenameConversation(w http.ResponseWriter, r *http.Request) {
	convID := strings.TrimSpace(r.PathValue("id"))
	var req struct {
		Title  string `json:"title"`
		Pinned *bool  `json:"pinned"`
		Unread *bool  `json:"unread"`
	}
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	if convID == "" || (strings.TrimSpace(req.Title) == "" && req.Pinned == nil && req.Unread == nil) {
		writeError(w, http.StatusBadRequest, fmt.Errorf("conversation_id and title, pinned, or unread are required"))
		return
	}
	if strings.TrimSpace(req.Title) != "" {
		if !s.requireRobinClient(w) {
			return
		}
		if err := s.robinCli.RenameConversation(r.Context(), convID, req.Title); err != nil {
			writeError(w, http.StatusBadGateway, err)
			return
		}
	}
	if req.Pinned != nil {
		if !s.requireRobinClient(w) {
			return
		}
		if err := s.robinCli.PinConversation(r.Context(), convID, *req.Pinned); err != nil {
			writeError(w, http.StatusBadGateway, err)
			return
		}
	}
	if req.Unread != nil {
		_ = s.store.SetUnreadOverride(convID, *req.Unread)
		if s.robinCli != nil {
			_ = s.robinCli.MarkConversationUnread(r.Context(), convID, *req.Unread)
		}
	}
	writeJSON(w, http.StatusOK, map[string]bool{"ok": true})
}

func (s *Server) handleDeleteConversation(w http.ResponseWriter, r *http.Request) {
	convID := strings.TrimSpace(r.PathValue("id"))
	if convID == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("conversation_id is empty"))
		return
	}
	if !s.requireRobinClient(w) {
		return
	}
	if err := s.robinCli.DeleteConversation(r.Context(), convID); err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]bool{"ok": true})
}

func (s *Server) handleChatAbort(w http.ResponseWriter, r *http.Request) {
	var req struct {
		ConversationID string `json:"conversation_id"`
		RequestID      string `json:"request_id"`
	}
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	if req.ConversationID == "" || req.RequestID == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("conversation_id and request_id are required"))
		return
	}
	if !s.requireRobinClient(w) {
		return
	}
	if err := s.robinCli.AbortGeneration(r.Context(), req.ConversationID, req.RequestID); err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]bool{"ok": true})
}

// startSSE opens an event stream and returns a helper to emit one SSE event.
func startSSE(w http.ResponseWriter) (func(event string, payload any) error, bool) {
	flusher, ok := w.(http.Flusher)
	if !ok {
		writeError(w, http.StatusInternalServerError, fmt.Errorf("streaming flush is not supported"))
		return nil, false
	}
	w.Header().Set("Content-Type", "text/event-stream")
	w.Header().Set("Cache-Control", "no-cache")
	w.Header().Set("Connection", "keep-alive")
	w.WriteHeader(http.StatusOK)
	flusher.Flush()
	return func(event string, payload any) error {
		b, err := json.Marshal(payload)
		if err != nil {
			return err
		}
		if _, err := fmt.Fprintf(w, "event: %s\ndata: %s\n\n", event, b); err != nil {
			return err
		}
		flusher.Flush()
		return nil
	}, true
}

func (s *Server) recoverChatTurnAfterEOF(
	ctx context.Context,
	convID, reqID, parentReqID string,
	base *proto.ChatStreamChunk,
) (*proto.ChatStreamChunk, bool) {
	recoverCtx := ctx
	if recoverCtx == nil || recoverCtx.Err() != nil {
		var cancel context.CancelFunc
		recoverCtx, cancel = context.WithTimeout(context.Background(), 30*time.Second)
		defer cancel()
	}
	delay := s.eofRecoverDelay
	if delay <= 0 {
		delay = 1500 * time.Millisecond
	}
	const maxAttempts = 12
	var lastPartial *proto.ConversationTurn
	for attempt := 0; attempt < maxAttempts; attempt++ {
		if attempt > 0 {
			select {
			case <-time.After(delay):
			case <-recoverCtx.Done():
				if lastPartial != nil {
					return mergeRecoveredTurn(base, convID, *lastPartial), true
				}
				return nil, false
			}
		}
		res, err := s.robinCli.ListConversationTurns(recoverCtx, convID, 5, "")
		if err != nil || res == nil || len(res.Turns) == 0 {
			continue
		}
		turn, ok := findRecoveredTurn(res.Turns, reqID, parentReqID)
		if !ok {
			continue
		}
		hasFinalPayload := strings.TrimSpace(turn.ModelText) != "" ||
			len(turn.Artifacts) > 0 ||
			len(turn.GeneratedImages) > 0 ||
			turn.FollowUp != nil ||
			turn.Elicitations != nil ||
			turn.ConfirmationRequest != nil ||
			turn.Aborted
		if hasFinalPayload {
			if base != nil && len(turn.ModelText) < len(base.Text) {
				if lastPartial == nil || len(turn.ModelText) > len(lastPartial.ModelText) {
					tCopy := turn
					lastPartial = &tCopy
				}
				continue
			}
			return mergeRecoveredTurn(base, convID, turn), true
		}
		// Tool-only turn means remote tools ran but the model may still be writing the final report text.
		// Keep polling until final text arrives, falling back to lastPartial only if all attempts time out.
		if len(turn.ToolActivities) > 0 {
			tCopy := turn
			lastPartial = &tCopy
		}
	}
	if lastPartial != nil {
		return mergeRecoveredTurn(base, convID, *lastPartial), true
	}
	return nil, false
}

func findRecoveredTurn(turns []proto.ConversationTurn, reqID, parentReqID string) (proto.ConversationTurn, bool) {
	if reqID != "" {
		for _, t := range turns {
			if t.RequestID == reqID {
				return t, true
			}
		}
		return proto.ConversationTurn{}, false
	}
	var best proto.ConversationTurn
	found := false
	for _, t := range turns {
		if parentReqID != "" && t.RequestID == parentReqID {
			continue
		}
		if !found || t.TimestampUnix > best.TimestampUnix {
			best = t
			found = true
		} else if t.TimestampUnix == best.TimestampUnix && t.ResponseID != "" && best.ResponseID != "" && t.ResponseID > best.ResponseID {
			best = t
		}
	}
	return best, found
}

func mergeRecoveredTurn(base *proto.ChatStreamChunk, convID string, turn proto.ConversationTurn) *proto.ChatStreamChunk {
	out := &proto.ChatStreamChunk{
		Type:           "done",
		ConversationID: convID,
		TreeCompleted:  true,
	}
	if base != nil {
		cp := *base
		out = &cp
		out.Type = "done"
		out.TreeCompleted = true
		if out.ConversationID == "" {
			out.ConversationID = convID
		}
	}
	if turn.ConversationID != "" {
		out.ConversationID = turn.ConversationID
	}
	if turn.RequestID != "" {
		out.RequestID = turn.RequestID
	}
	if turn.ResponseID != "" {
		out.ResponseID = turn.ResponseID
	}
	if turn.ModelText != "" && len(turn.ModelText) >= len(out.Text) {
		out.Text = turn.ModelText
	}
	if turn.Thoughts != "" {
		out.Thoughts = turn.Thoughts
	}
	if turn.StatusText != "" {
		out.StatusText = turn.StatusText
	}
	if turn.ModelAttribution != "" {
		out.ModelAttribution = turn.ModelAttribution
	}
	if turn.ModelDisplayName != "" {
		out.ModelDisplayName = turn.ModelDisplayName
	}
	if turn.BardModeID != "" {
		out.BardModeID = turn.BardModeID
	}
	if turn.MemorySaved {
		out.MemorySaved = true
	}
	if len(turn.SegmentBreaks) > 0 {
		out.SegmentBreaks = turn.SegmentBreaks
	}
	if len(turn.CollapsedBrowsers) > 0 {
		out.CollapsedBrowsers = turn.CollapsedBrowsers
	}
	if len(turn.ToolActivities) > 0 {
		out.ToolActivities = turn.ToolActivities
	}
	if len(turn.Artifacts) > 0 {
		out.Artifacts = turn.Artifacts
	}
	if turn.FollowUp != nil {
		out.FollowUp = turn.FollowUp
	}
	if turn.Elicitations != nil {
		out.Elicitations = turn.Elicitations
	}
	if turn.ConfirmationRequest != nil {
		out.ConfirmationRequest = turn.ConfirmationRequest
	}
	// Note: proto.ChatStreamChunk lacks GeneratedImages and Aborted fields;
	// internal/proto/chat.go is outside this task's file ownership.
	return out
}

// handleBranchConversation branches a new conversation from a specific turn.
func (s *Server) handleBranchConversation(w http.ResponseWriter, r *http.Request) {
	if !s.requireRobinClient(w) {
		return
	}
	convID := strings.TrimSpace(r.PathValue("id"))
	if convID == "" {
		writeError(w, http.StatusBadRequest, errors.New("conversation id is required"))
		return
	}
	var body struct {
		RequestID  string `json:"request_id"`
		ResponseID string `json:"response_id"`
	}
	if r.Body != nil {
		dec := json.NewDecoder(http.MaxBytesReader(w, r.Body, 2<<20))
		if err := dec.Decode(&body); err != nil && !errors.Is(err, io.EOF) {
			writeError(w, http.StatusBadRequest, fmt.Errorf("invalid JSON body: %w", err))
			return
		}
	}
	reqID := strings.TrimSpace(body.RequestID)
	respID := strings.TrimSpace(body.ResponseID)
	if reqID == "" || respID == "" {
		turns, err := s.robinCli.ListConversationTurns(r.Context(), convID, 1, "")
		if err != nil {
			writeError(w, http.StatusBadGateway, err)
			return
		}
		if len(turns.Turns) == 0 {
			writeError(w, http.StatusBadRequest, errors.New("conversation turn to branch from not found"))
			return
		}
		if reqID == "" {
			reqID = turns.Turns[0].RequestID
		}
		if respID == "" {
			respID = turns.Turns[0].ResponseID
		}
	}
	conv, err := s.robinCli.BranchConversation(r.Context(), convID, reqID, respID)
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"conversation": conv})
}

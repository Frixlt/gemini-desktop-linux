package localapi

import (
	"context"
	"errors"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"io"
	"net/http"
	"strconv"
	"strings"
	"time"
)

func (s *Server) handleAddRecommendedSchedule(w http.ResponseWriter, r *http.Request) {
	var req struct {
		ID          string `json:"id"`
		Title       string `json:"title"`
		Description string `json:"description"`
		Prompt      string `json:"prompt"`
	}
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	if s.robinCli != nil && strings.TrimSpace(req.ID) != "" {
		if err := s.robinCli.AddRecommendedSchedule(r.Context(), req.ID); err == nil {
			s.schedulesCache.Invalidate()
			s.recommendedCache.Invalidate()
			writeJSON(w, http.StatusOK, map[string]any{"ok": true, "remote": true})
			return
		}
	}
	prompt := strings.TrimSpace(req.Prompt)
	if prompt == "" {
		prompt = strings.TrimSpace(req.Description)
	}
	if prompt == "" {
		prompt = strings.TrimSpace(req.Title)
	}
	created, err := s.store.CreateSchedule(ScheduledTask{
		Title:        strings.TrimSpace(req.Title),
		Prompt:       prompt,
		ScheduleType: "daily",
		TimeOfDay:    "09:00",
		ScheduleDesc: "Daily at 9:00 AM",
	})
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"ok": true, "remote": false, "schedule": created})
}

func (s *Server) handlePatchSchedule(w http.ResponseWriter, r *http.Request) {
	id := strings.TrimSpace(r.PathValue("id"))
	var req struct {
		Enabled *bool `json:"enabled"`
	}
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	if req.Enabled == nil {
		writeError(w, http.StatusBadRequest, fmt.Errorf("enabled value is required"))
		return
	}
	updated, err := s.store.SetScheduleEnabled(id, *req.Enabled)
	if err != nil {
		writeError(w, http.StatusNotFound, err)
		return
	}
	writeJSON(w, http.StatusOK, updated)
}

func (s *Server) handleDeleteSchedule(w http.ResponseWriter, r *http.Request) {
	id := strings.TrimSpace(r.PathValue("id"))
	if _, ok := s.store.GetSchedule(id); ok {
		if err := s.store.DeleteSchedule(id); err != nil {
			writeError(w, http.StatusInternalServerError, err)
			return
		}
		writeJSON(w, http.StatusOK, map[string]bool{"ok": true})
		return
	}
	if s.robinCli != nil && id != "" {
		if err := s.robinCli.DeleteRemySchedule(r.Context(), id); err != nil {
			writeError(w, http.StatusBadGateway, err)
			return
		}
		s.schedulesCache.Invalidate()
	}
	writeJSON(w, http.StatusOK, map[string]bool{"ok": true})
}

func (s *Server) handleRunScheduleNow(w http.ResponseWriter, r *http.Request) {
	id := strings.TrimSpace(r.PathValue("id"))
	task, ok := s.store.GetSchedule(id)
	if !ok {
		if s.robinCli != nil && id != "" {
			if err := s.robinCli.ExecuteRemySchedule(r.Context(), id); err == nil {
				s.schedulesCache.Invalidate()
				writeJSON(w, http.StatusOK, map[string]any{
					"ok":     true,
					"remote": true,
				})
				return
			}
			// If the remote execution RPC fails, fall back to streaming the prompt directly.
			if remotes, err := s.robinCli.ListRemySchedules(r.Context()); err == nil {
				for _, rs := range remotes {
					if rs.ID == id && strings.TrimSpace(rs.Prompt) != "" {
						final, serr := s.robinCli.StreamQuery(r.Context(), proto.ChatQueryParams{
							Text: rs.Prompt,
						}, nil)
						if serr != nil {
							writeError(w, http.StatusBadGateway, serr)
							return
						}
						writeJSON(w, http.StatusOK, map[string]any{
							"ok":              true,
							"conversation_id": final.ConversationID,
							"title":           final.Title,
							"excerpt":         final.Text,
						})
						return
					}
				}
			}
		}
		writeError(w, http.StatusNotFound, fmt.Errorf("scheduled task not found"))
		return
	}
	if !s.requireRobinClient(w) {
		return
	}
	final, err := s.robinCli.StreamQuery(r.Context(), proto.ChatQueryParams{
		Text: task.Prompt,
	}, nil)
	if err != nil {
		s.store.RecordScheduleRun(id, "", "Error: "+err.Error(), "", false)
		writeError(w, http.StatusBadGateway, err)
		return
	}
	s.store.RecordScheduleRun(id, final.ConversationID, "Completed", final.Text, false)
	writeJSON(w, http.StatusOK, map[string]any{
		"ok":              true,
		"conversation_id": final.ConversationID,
		"title":           final.Title,
		"excerpt":         final.Text,
	})
}

func (s *Server) handleListLibrary(w http.ResponseWriter, r *http.Request) {
	items := make([]LibraryEntry, 0)
	if s.robinCli != nil {
		if arts, err := s.libraryCache.GetOrDo(r.Context(), 20*time.Second, func(ctx context.Context) ([]proto.AppArtifact, error) {
			return s.robinCli.ListGeminiAppArtifacts(ctx, 24)
		}); err == nil {
			for _, a := range arts {
				items = append(items, LibraryEntry{
					ID:             a.ID,
					Kind:           a.Kind,
					Title:          a.Title,
					URL:            a.URL,
					ContentPreview: a.ContentPreview,
					Preview:        a.ContentPreview,
					IsRemote:       true,
					ConversationID: a.ConversationID,
					CreatedAtUnix:  a.CreatedAtUnix,
				})
			}
		}
	}
	items = append(items, s.store.ListLibrary()...)
	writeJSON(w, http.StatusOK, map[string]any{"items": items})
}

func (s *Server) handleProxyLibraryImage(w http.ResponseWriter, r *http.Request) {
	rawURL := strings.TrimSpace(r.URL.Query().Get("url"))
	if rawURL == "" {
		w.WriteHeader(http.StatusBadRequest)
		return
	}
	if s.imgCache != nil {
		if data, ct, ok := s.imgCache.Get(rawURL); ok {
			w.Header().Set("Content-Type", sanitizeImageContentType(ct))
			w.Header().Set("X-Content-Type-Options", "nosniff")
			w.Header().Set("Cache-Control", "private, max-age=300")
			w.WriteHeader(http.StatusOK)
			_, _ = w.Write(data)
			return
		}
	}
	if s.robinCli == nil {
		w.WriteHeader(http.StatusServiceUnavailable)
		return
	}
	img, err := s.imgSF.Do(r.Context(), rawURL, func(ctx context.Context) (cachedImage, error) {
		data, ct, err := s.robinCli.FetchRemoteImageBytes(ctx, rawURL)
		if err != nil {
			return cachedImage{}, err
		}
		ct = sanitizeImageContentType(ct)
		if s.imgCache != nil {
			s.imgCache.Put(rawURL, data, ct)
		}
		return cachedImage{data: data, contentType: ct}, nil
	})
	if err != nil {
		w.WriteHeader(http.StatusBadGateway)
		return
	}
	w.Header().Set("Content-Type", sanitizeImageContentType(img.contentType))
	w.Header().Set("X-Content-Type-Options", "nosniff")
	w.Header().Set("Cache-Control", "private, max-age=300")
	w.WriteHeader(http.StatusOK)
	_, _ = w.Write(img.data)
}

func (s *Server) handleDownloadMedia(w http.ResponseWriter, r *http.Request) {
	rawURL := strings.TrimSpace(r.URL.Query().Get("url"))
	if rawURL == "" {
		w.WriteHeader(http.StatusBadRequest)
		return
	}
	if s.robinCli == nil {
		w.WriteHeader(http.StatusServiceUnavailable)
		return
	}
	data, ct, err := s.robinCli.FetchRemoteFileBytes(r.Context(), rawURL)
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	w.Header().Set("Content-Type", ct)
	w.Header().Set("X-Content-Type-Options", "nosniff")
	w.WriteHeader(http.StatusOK)
	_, _ = w.Write(data)
}

func (s *Server) handleShareConversation(w http.ResponseWriter, r *http.Request) {
	convID := strings.TrimSpace(r.PathValue("id"))
	if convID == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("conversation_id is empty"))
		return
	}
	var req struct {
		Title string `json:"title"`
	}
	if err := decodeJSONBody(w, r, &req); err != nil && !errors.Is(err, io.EOF) {
		var maxErr *http.MaxBytesError
		if errors.As(err, &maxErr) {
			writeDecodeError(w, err)
			return
		}
	}

	if s.robinCli != nil {
		if shareURL, err := s.robinCli.CreateSharedConversation(r.Context(), convID, req.Title); err == nil && shareURL != "" {
			writeJSON(w, http.StatusOK, map[string]any{"ok": true, "url": shareURL, "remote": true})
			return
		}
	}
	// Fall back to a web link for conversations where the remote share RPC is unsupported (e.g. temporary/local).
	cleanID := strings.TrimPrefix(convID, "c_")
	writeJSON(w, http.StatusOK, map[string]any{
		"ok":     true,
		"url":    "https://gemini.google.com/app/" + cleanID,
		"remote": false,
	})
}

func (s *Server) handleFeedback(w http.ResponseWriter, r *http.Request) {
	var req struct {
		ConversationID string `json:"conversation_id"`
		RequestID      string `json:"request_id"`
		ResponseID     string `json:"response_id"`
		Positive       bool   `json:"positive"`
		Comment        string `json:"comment"`
	}
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	convID := strings.TrimSpace(req.ConversationID)
	reqID := strings.TrimSpace(req.RequestID)
	respID := strings.TrimSpace(req.ResponseID)
	if convID == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("conversation_id is required"))
		return
	}
	if s.robinCli != nil {
		if reqID == "" || respID == "" {
			writeError(w, http.StatusBadRequest, fmt.Errorf("request_id and response_id are required"))
			return
		}
		if err := s.robinCli.WriteFeedback(r.Context(), convID, reqID, respID, req.Positive, req.Comment); err != nil {
			writeError(w, http.StatusBadGateway, err)
			return
		}
		writeJSON(w, http.StatusOK, map[string]any{"ok": true, "remote": true})
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"ok": true, "remote": false})
}

func (s *Server) handleListTurns(w http.ResponseWriter, r *http.Request) {
	convID := strings.TrimSpace(r.PathValue("id"))
	if convID == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("conversation_id is empty"))
		return
	}
	if !s.requireRobinClient(w) {
		return
	}
	pageSize := int32(50)
	if ps := r.URL.Query().Get("page_size"); ps != "" {
		if n, err := strconv.Atoi(ps); err == nil && n > 0 && n <= 100 {
			pageSize = int32(n)
		}
	}
	pageToken := r.URL.Query().Get("page_token")
	res, err := s.robinCli.ListConversationTurns(r.Context(), convID, pageSize, pageToken)
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	s.enrichGeneratedImages(r.Context(), convID, res.Turns)
	if s.remoteCtrl != nil {
		for i := range res.Turns {
			s.remoteCtrl.AnnotateToolActivities(convID, res.Turns[i].ToolActivities)
			// Keep pending calls on partial/in-flight turns from being falsely flagged as policy-blocked.
			if res.Turns[i].CompletenessState == proto.CompletenessPartial {
				for j := range res.Turns[i].ToolActivities {
					res.Turns[i].ToolActivities[j].PolicyBlocked = false
				}
			}
		}
	}
	writeJSON(w, http.StatusOK, res)
}

// invalidateMediaCache immediately invalidates the media cache freshness timestamp when new images or media are generated.
func (s *Server) invalidateMediaCache() {
	s.mediaMu.Lock()
	s.mediaGen++
	s.mediaCacheAt = time.Time{}
	s.mediaMu.Unlock()
}

// warmMediaCacheAsync asynchronously refreshes the media cache in the background when empty or past its TTL.
func (s *Server) warmMediaCacheAsync() {
	if s.robinCli == nil {
		return
	}
	const ttl = 30 * time.Second
	s.mediaMu.Lock()
	fresh := !s.mediaCacheAt.IsZero() && time.Since(s.mediaCacheAt) < ttl
	s.mediaMu.Unlock()
	if fresh {
		return
	}
	go func() {
		ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
		defer cancel()
		_ = s.getCachedMediaArtifacts(ctx, false)
	}()
}

// getCachedMediaArtifacts caches the list of generated image artifacts with a 30s TTL and coalesces concurrent requests via singleflight.
func (s *Server) getCachedMediaArtifacts(ctx context.Context, forceRefresh bool) []proto.AppArtifact {
	const ttl = 30 * time.Second
	s.mediaMu.Lock()
	if !forceRefresh && !s.mediaCacheAt.IsZero() && time.Since(s.mediaCacheAt) < ttl {
		cached := s.mediaCache
		s.mediaMu.Unlock()
		return cached
	}
	startGen := s.mediaGen
	s.mediaMu.Unlock()

	media, err := s.mediaSF.Do(ctx, "media_artifacts:"+strconv.FormatUint(startGen, 10), func(runCtx context.Context) ([]proto.AppArtifact, error) {
		fetched, err := s.robinCli.ListGeminiMediaArtifacts(runCtx, 80)
		if err != nil {
			return nil, err
		}
		s.mediaMu.Lock()
		if s.mediaGen == startGen {
			s.mediaCache = fetched
			s.mediaCacheAt = time.Now()
		}
		s.mediaMu.Unlock()
		return fetched, nil
	})
	if err != nil {
		s.mediaMu.Lock()
		fallback := s.mediaCache
		s.mediaMu.Unlock()
		return fallback
	}
	return media
}

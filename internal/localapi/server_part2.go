package localapi

import (
	"context"
	"errors"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"net/http"
	"os"
	"strconv"
	"strings"
	"sync"
	"time"
)

func (s *Server) handleGetProfile(w http.ResponseWriter, r *http.Request) {
	if !s.requireRobinClient(w) {
		return
	}
	prof, err := s.robinCli.GetUserProfile(r.Context())
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	if s.cfg != nil && prof != nil && s.cfg.SetAccountInfo(prof.Name, prof.Email) {
		_ = s.cfg.Save()
	}
	writeJSON(w, http.StatusOK, prof)
}

func (s *Server) handleGetAvatar(w http.ResponseWriter, r *http.Request) {
	s.avatarMu.Lock()
	cached := s.avatarBytes
	ct := s.avatarType
	s.avatarMu.Unlock()

	if len(cached) == 0 {
		if s.robinCli == nil {
			w.WriteHeader(http.StatusServiceUnavailable)
			return
		}
		img, err := s.avatarSF.Do(r.Context(), "avatar", func(ctx context.Context) (cachedImage, error) {
			prof, err := s.robinCli.GetUserProfile(ctx)
			if err != nil {
				return cachedImage{}, err
			}
			if prof.Picture == "" {
				return cachedImage{}, os.ErrNotExist
			}
			data, contentType, err := s.robinCli.FetchAvatarBytes(ctx, prof.Picture)
			if err != nil {
				return cachedImage{}, err
			}
			contentType = sanitizeImageContentType(contentType)
			s.avatarMu.Lock()
			s.avatarBytes = data
			s.avatarType = contentType
			s.avatarURL = prof.Picture
			s.avatarMu.Unlock()
			return cachedImage{data: data, contentType: contentType}, nil
		})
		if err != nil {
			if errors.Is(err, os.ErrNotExist) {
				w.WriteHeader(http.StatusNotFound)
			} else {
				w.WriteHeader(http.StatusBadGateway)
			}
			return
		}
		cached = img.data
		ct = img.contentType
	}
	w.Header().Set("Content-Type", sanitizeImageContentType(ct))
	w.Header().Set("X-Content-Type-Options", "nosniff")
	w.WriteHeader(http.StatusOK)
	_, _ = w.Write(cached)
}

func (s *Server) handleGetModels(w http.ResponseWriter, r *http.Request) {
	if !s.requireRobinClient(w) {
		return
	}
	res, err := s.robinCli.GetUserStatus(r.Context())
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, res)
}

func (s *Server) handleListBots(w http.ResponseWriter, r *http.Request) {
	if !s.requireRobinClient(w) {
		return
	}
	bots, err := s.robinCli.ListBots(r.Context())
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"bots": bots})
}

func (s *Server) handleListDevices(w http.ResponseWriter, r *http.Request) {
	if !s.requireRobinClient(w) {
		return
	}
	devices, err := s.robinCli.ListDevices(r.Context())
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"devices": devices})
}

// RecordSubagentParent records a child conversation spawned via local-subagent MCP
// under its parent conversation so folder view and subagent filters group them together.
func (s *Server) RecordSubagentParent(childID, parentID string) {
	if s == nil || s.store == nil {
		return
	}
	_ = s.store.SetSubagentParent(childID, parentID)
}

func (s *Server) handleListConversations(w http.ResponseWriter, r *http.Request) {
	if !s.requireRobinClient(w) {
		return
	}
	pageSize := int32(50)
	if ps := r.URL.Query().Get("page_size"); ps != "" {
		if n, err := strconv.Atoi(ps); err == nil && n > 0 && n <= 100 {
			pageSize = int32(n)
		}
	}
	pageToken := strings.TrimSpace(r.URL.Query().Get("page_token"))
	var (
		res *proto.ListConversationsResult
		err error
	)
	if pageToken != "" {
		res, err = s.robinCli.ListConversationsWithFilter(r.Context(), pageSize, pageToken, proto.ListConversationsFilter{IncludeProjects: true})
	} else {
		res, err = s.robinCli.ListAllConversations(r.Context(), pageSize)
	}
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	// Warm the media cache in the background on initial conversation list load to avoid synchronous blocking when opening a chat.
	s.warmMediaCacheAsync()
	prefs := s.store.GetPreferences()
	if len(prefs.UnreadOverrides) > 0 {
		for i := range res.Conversations {
			if ov, ok := prefs.UnreadOverrides[res.Conversations[i].ConversationID]; ok {
				res.Conversations[i].HasUnread = ov
			}
		}
	}
	if len(prefs.SubagentMeta) > 0 {
		for i := range res.Conversations {
			meta, ok := prefs.SubagentMeta[res.Conversations[i].ConversationID]
			if !ok {
				continue
			}
			if res.Conversations[i].ParentConversationID == "" && meta.ParentID != "" {
				res.Conversations[i].ParentConversationID = meta.ParentID
				res.Conversations[i].IsAgentChat = true
			}
			if meta.IsMCP && meta.Status == "completed" {
				if _, hasManualOverride := prefs.UnreadOverrides[res.Conversations[i].ConversationID]; !hasManualOverride {
					res.Conversations[i].HasUnread = false
				}
			}
		}
	}
	if len(prefs.SubagentParents) > 0 {
		for i := range res.Conversations {
			if res.Conversations[i].ParentConversationID == "" {
				if parentID, ok := prefs.SubagentParents[res.Conversations[i].ConversationID]; ok && parentID != "" {
					res.Conversations[i].ParentConversationID = parentID
					res.Conversations[i].IsAgentChat = true
				}
			}
		}
	}
	if s.remoteCtrl != nil {
		if running := s.remoteCtrl.RemoteStatus().RunningSessions; len(running) > 0 {
			runningSet := make(map[string]struct{}, len(running))
			for _, id := range running {
				runningSet[id] = struct{}{}
			}
			for i := range res.Conversations {
				if _, ok := runningSet[res.Conversations[i].ConversationID]; ok {
					res.Conversations[i].InProgress = true
				}
			}
		}
	}
	writeJSON(w, http.StatusOK, res)
}

func (s *Server) handleGetUsage(w http.ResponseWriter, r *http.Request) {
	if s.robinCli == nil {
		writeJSON(w, http.StatusOK, &proto.UsageInfo{Buckets: []proto.UsageBucket{}})
		return
	}
	info, err := s.robinCli.GetUsageInfo(r.Context())
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, info)
}

func (s *Server) handleGetPreferences(w http.ResponseWriter, r *http.Request) {
	writeJSON(w, http.StatusOK, s.store.GetPreferences())
}

func (s *Server) handlePatchPreferences(w http.ResponseWriter, r *http.Request) {
	var patch map[string]any
	if err := decodeJSONBody(w, r, &patch); err != nil {
		writeDecodeError(w, err)
		return
	}
	updated, err := s.store.PatchPreferences(patch)
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	if _, hasLang := patch["language"]; hasLang && s.cfg != nil {
		s.cfg.SetLocale(config.LocaleForLanguage(updated.Language))
		_ = s.cfg.Save()
	}
	writeJSON(w, http.StatusOK, updated)
}

func (s *Server) handleSearchConversations(w http.ResponseWriter, r *http.Request) {
	q := strings.TrimSpace(r.URL.Query().Get("q"))
	if q == "" {
		writeJSON(w, http.StatusOK, map[string]any{"hits": []proto.SearchConversationHit{}})
		return
	}
	if !s.requireRobinClient(w) {
		return
	}
	hits, err := s.robinCli.SearchConversations(r.Context(), q, 25)
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"hits": hits})
}

func (s *Server) handleListNotebooks(w http.ResponseWriter, r *http.Request) {
	prefs := s.store.GetPreferences()
	merged := make([]Notebook, 0)
	seen := map[string]bool{}

	if s.robinCli != nil {
		if remotes, err := s.notebooksCache.GetOrDo(r.Context(), 15*time.Second, s.robinCli.ListGeminiNotebooks); err == nil {
			for _, rn := range remotes {
				nb := Notebook{
					ID:              rn.ID,
					Title:           rn.Title,
					SourceCount:     rn.SourceCount,
					IsRemote:        true,
					ConversationIDs: prefs.NotebookLinks[rn.ID],
					UpdatedAtUnix:   rn.UpdatedAtUnix,
				}
				merged = append(merged, nb)
				seen[rn.ID] = true
			}
		}
	}
	for _, local := range s.store.ListNotebooks() {
		if seen[local.ID] {
			continue
		}
		if local.SourceCount == 0 {
			local.SourceCount = len(local.Sources)
		}
		if len(local.ConversationIDs) == 0 {
			local.ConversationIDs = prefs.NotebookLinks[local.ID]
		}
		merged = append(merged, local)
	}
	writeJSON(w, http.StatusOK, map[string]any{"notebooks": merged})
}

func (s *Server) handleUpsertNotebook(w http.ResponseWriter, r *http.Request) {
	var nb Notebook
	if err := decodeJSONBody(w, r, &nb); err != nil {
		writeDecodeError(w, err)
		return
	}
	if nb.ID == "" && s.robinCli != nil && nb.Title != "" {
		if createdRemote, err := s.robinCli.CreateGbhNotebook(r.Context(), nb.Title); err == nil && createdRemote != nil && createdRemote.ID != "" {
			nb.ID = createdRemote.ID
			nb.IsRemote = true
			s.notebooksCache.Invalidate()
		}
	}
	nb.SourceCount = len(nb.Sources)
	saved, err := s.store.UpsertNotebook(nb)
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	s.notebooksCache.Invalidate()
	writeJSON(w, http.StatusOK, saved)
}

func (s *Server) handleAddNotebookConversation(w http.ResponseWriter, r *http.Request) {
	id := strings.TrimSpace(r.PathValue("id"))
	var req struct {
		ConversationID string `json:"conversation_id"`
	}
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	if id == "" || strings.TrimSpace(req.ConversationID) == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("notebook id and conversation_id are required"))
		return
	}
	if err := s.store.AddConversationToNotebook(id, strings.TrimSpace(req.ConversationID)); err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]bool{"ok": true})
}

func (s *Server) handleDeleteNotebook(w http.ResponseWriter, r *http.Request) {
	id := strings.TrimSpace(r.PathValue("id"))
	if id == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("id is required"))
		return
	}
	if err := s.store.DeleteNotebook(id); err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	s.notebooksCache.Invalidate()
	writeJSON(w, http.StatusOK, map[string]bool{"ok": true})
}

func (s *Server) handleListSchedules(w http.ResponseWriter, r *http.Request) {
	var (
		wg          sync.WaitGroup
		remoteList  []proto.RemoteSchedule
		recommended []proto.RecommendedSchedule
	)
	if s.robinCli != nil {
		wg.Add(2)
		go func() {
			defer wg.Done()
			remoteList, _ = s.schedulesCache.GetOrDo(r.Context(), 15*time.Second, s.robinCli.ListRemySchedules)
		}()
		go func() {
			defer wg.Done()
			recommended, _ = s.recommendedCache.GetOrDo(r.Context(), 60*time.Second, s.robinCli.ListRecommendedSchedules)
		}()
		wg.Wait()
	}

	merged := make([]ScheduledTask, 0, len(remoteList)+8)
	seen := map[string]bool{}
	for _, rs := range remoteList {
		merged = append(merged, ScheduledTask{
			ID:                 rs.ID,
			Title:              rs.Title,
			Prompt:             rs.Prompt,
			ScheduleType:       rs.ScheduleType,
			TimeOfDay:          rs.TimeOfDay,
			ScheduleDesc:       rs.ScheduleDesc,
			IsRemote:           true,
			Enabled:            rs.Enabled,
			LastRunUnix:        rs.LastRunUnix,
			LastConversationID: rs.LastConversationID,
			LastStatus:         "Server scheduled",
		})
		seen[rs.ID] = true
	}
	for _, local := range s.store.ListSchedules() {
		if seen[local.ID] {
			continue
		}
		merged = append(merged, local)
	}
	if recommended == nil {
		recommended = []proto.RecommendedSchedule{}
	}
	writeJSON(w, http.StatusOK, map[string]any{
		"schedules":   merged,
		"recommended": recommended,
	})
}

func (s *Server) handleCreateSchedule(w http.ResponseWriter, r *http.Request) {
	var task ScheduledTask
	if err := decodeJSONBody(w, r, &task); err != nil {
		writeDecodeError(w, err)
		return
	}
	if strings.TrimSpace(task.Prompt) == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("prompt is empty"))
		return
	}
	created, err := s.store.CreateSchedule(task)
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	writeJSON(w, http.StatusOK, created)
}

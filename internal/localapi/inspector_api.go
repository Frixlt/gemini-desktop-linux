package localapi

import (
	"fmt"
	"net/http"
	"strings"

	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/tools"
)

// SetInspector attaches shared TaskRegistry, GoalsStore, and DiffTracker instances
// (typically owned by the daemon's tools.Executor) to the local IPC server.
func (s *Server) SetInspector(tasks *tools.TaskRegistry, goals *tools.GoalsStore, diffs *tools.DiffTracker) {
	s.inspectorMu.Lock()
	defer s.inspectorMu.Unlock()
	s.tasks = tasks
	s.goals = goals
	s.diffs = diffs
}

func (s *Server) activeAccountID() string {
	return tools.NormalizeAccountID(config.ActiveProfile())
}

func (s *Server) inspectorTasks() *tools.TaskRegistry {
	s.inspectorMu.RLock()
	defer s.inspectorMu.RUnlock()
	return s.tasks
}

func (s *Server) inspectorGoals() *tools.GoalsStore {
	s.inspectorMu.RLock()
	defer s.inspectorMu.RUnlock()
	return s.goals
}

func (s *Server) inspectorDiffs() *tools.DiffTracker {
	s.inspectorMu.RLock()
	defer s.inspectorMu.RUnlock()
	return s.diffs
}

func (s *Server) registerInspectorRoutes(mux *http.ServeMux) {
	mux.HandleFunc("GET /api/conversations/{id}/tasks", s.handleListConversationTasks)
	mux.HandleFunc("GET /api/tasks/{task_id}/output", s.handleGetTaskOutput)
	mux.HandleFunc("POST /api/tasks/{task_id}/cancel", s.handleCancelTask)
	mux.HandleFunc("GET /api/conversations/{id}/goals", s.handleGetConversationGoals)
	mux.HandleFunc("PUT /api/conversations/{id}/goals", s.handlePutConversationGoals)
	mux.HandleFunc("GET /api/conversations/{id}/diffs", s.handleGetConversationDiffs)
}

func (s *Server) handleListConversationTasks(w http.ResponseWriter, r *http.Request) {
	convID := strings.TrimSpace(r.PathValue("id"))
	if convID == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("missing conversation id"))
		return
	}
	reg := s.inspectorTasks()
	if reg == nil {
		writeJSON(w, http.StatusOK, map[string]any{"tasks": []tools.TaskInfo{}})
		return
	}
	tasks := reg.ListTasks(s.activeAccountID(), convID)
	writeJSON(w, http.StatusOK, map[string]any{"tasks": tasks})
}

func (s *Server) handleGetTaskOutput(w http.ResponseWriter, r *http.Request) {
	taskID := strings.TrimSpace(r.PathValue("task_id"))
	if taskID == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("missing task id"))
		return
	}
	reg := s.inspectorTasks()
	if reg == nil {
		writeError(w, http.StatusNotFound, fmt.Errorf("task not found"))
		return
	}
	info, lines, ok := reg.GetTaskOutput(s.activeAccountID(), taskID)
	if !ok {
		writeError(w, http.StatusNotFound, fmt.Errorf("task not found"))
		return
	}
	if lines == nil {
		lines = []string{}
	}
	writeJSON(w, http.StatusOK, map[string]any{
		"task":  info,
		"lines": lines,
	})
}

func (s *Server) handleCancelTask(w http.ResponseWriter, r *http.Request) {
	taskID := strings.TrimSpace(r.PathValue("task_id"))
	if taskID == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("missing task id"))
		return
	}
	reg := s.inspectorTasks()
	if reg == nil || !reg.CancelTaskForAccount(s.activeAccountID(), taskID) {
		writeError(w, http.StatusNotFound, fmt.Errorf("task not found"))
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"ok": true})
}

func (s *Server) handleGetConversationGoals(w http.ResponseWriter, r *http.Request) {
	convID := strings.TrimSpace(r.PathValue("id"))
	if convID == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("missing conversation id"))
		return
	}
	acct := s.activeAccountID()
	gs := s.inspectorGoals()
	if gs == nil {
		writeJSON(w, http.StatusOK, tools.GoalState{
			AccountID:      acct,
			ConversationID: convID,
			Items:          []tools.GoalItem{},
		})
		return
	}
	st, err := gs.Load(acct, convID)
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	writeJSON(w, http.StatusOK, st)
}

func (s *Server) handlePutConversationGoals(w http.ResponseWriter, r *http.Request) {
	convID := strings.TrimSpace(r.PathValue("id"))
	if convID == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("missing conversation id"))
		return
	}
	gs := s.inspectorGoals()
	if gs == nil {
		writeError(w, http.StatusServiceUnavailable, fmt.Errorf("goals store is not initialized"))
		return
	}
	var req tools.GoalState
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	req.AccountID = s.activeAccountID()
	req.ConversationID = convID
	saved, err := gs.SaveAndSync(req)
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	writeJSON(w, http.StatusOK, saved)
}

func (s *Server) handleGetConversationDiffs(w http.ResponseWriter, r *http.Request) {
	convID := strings.TrimSpace(r.PathValue("id"))
	if convID == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("missing conversation id"))
		return
	}
	dt := s.inspectorDiffs()
	if dt == nil {
		writeJSON(w, http.StatusOK, map[string]any{
			"files":         []tools.FileDiffEntry{},
			"total_added":   0,
			"total_removed": 0,
		})
		return
	}
	files, added, removed := dt.Diffs(s.activeAccountID(), convID)
	writeJSON(w, http.StatusOK, map[string]any{
		"files":         files,
		"total_added":   added,
		"total_removed": removed,
	})
}

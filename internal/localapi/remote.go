package localapi

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"strings"
	"time"

	"github.com/sam/gemini-remote-linux/internal/computeruse"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
)

// RemoteMCPServerStatus summarizes the status of a configured MCP server.
type RemoteMCPServerStatus struct {
	ServerID    string `json:"server_id"`
	DisplayName string `json:"display_name"`
	Enabled     bool   `json:"enabled"`
}

// RemoteStatusSnapshot is a live status snapshot of this PC's remote control daemon.
type RemoteStatusSnapshot struct {
	DeviceID          string                  `json:"device_id"`
	DeviceName        string                  `json:"device_name"`
	RemoteEnabled     bool                    `json:"remote_enabled"`
	PunctualConnected bool                    `json:"punctual_connected"`
	ActiveSessions    []string                `json:"active_sessions"`
	RunningSessions   []string                `json:"running_sessions,omitempty"`
	CurrentTool       string                  `json:"current_tool,omitempty"`
	CurrentToolArgs   string                  `json:"current_tool_args,omitempty"`
	ToolCount         int                     `json:"tool_count"`
	ConnectedFolders  []string                `json:"connected_folders"`
	MCPServers        []RemoteMCPServerStatus `json:"mcp_servers"`
	RecentEvents      []robin.ToolExecEvent   `json:"recent_events"`
	LastSyncUnix      int64                   `json:"last_sync_unix,omitempty"`
	ComputerUse       computeruse.State       `json:"computer_use"`
}

// RemoteController defines the daemon interface for remote connection control and live activity subscriptions.
type RemoteController interface {
	RemoteStatus() RemoteStatusSnapshot
	SubscribeRemoteEvents() (<-chan robin.ToolExecEvent, func())
	SetRemoteEnabled(ctx context.Context, enabled bool) error
	SyncRegistration(ctx context.Context) error
	AddConnectedFolder(ctx context.Context, dir string) error
	RemoveConnectedFolder(ctx context.Context, dir string) error
	AnnotateToolActivities(convID string, acts []proto.RemoteToolActivity)
	EnsureProactiveSession(routingKey string) bool
	ComputerUse() *computeruse.Guard
	UpdateComputerUse(ctx context.Context, patch computeruse.SettingsPatch) error
	RunFastComputerUse(ctx context.Context, prompt string, onText func(all string) error) (string, error)
	WarmFastComputerUse(on bool)
	SetLiveKey(ctx context.Context, key string) error
	SetChromeKey(key string) error
}

// SetRemoteController injects the daemon's remote controller into the local IPC server.
func (s *Server) SetRemoteController(ctrl RemoteController) {
	s.remoteCtrl = ctrl
}

func (s *Server) fallbackRemoteStatus() RemoteStatusSnapshot {
	folders := s.cfg.CloneConnectedFolders()
	if folders == nil {
		folders = []string{}
	}
	cfgMCPs := s.cfg.CloneMCPServers()
	mcps := make([]RemoteMCPServerStatus, 0, len(cfgMCPs))
	for _, m := range cfgMCPs {
		mcps = append(mcps, RemoteMCPServerStatus{
			ServerID:    m.ServerID,
			DisplayName: m.DisplayName,
			Enabled:     m.Enabled,
		})
	}
	toolCount := 0
	if s.robinCli != nil {
		toolCount = s.robinCli.ToolCount()
	}
	return RemoteStatusSnapshot{
		DeviceID:         s.cfg.DeviceID,
		DeviceName:       s.cfg.DeviceName,
		RemoteEnabled:    s.cfg.IsRemoteEnabled(),
		ActiveSessions:   []string{},
		ToolCount:        toolCount,
		ConnectedFolders: folders,
		MCPServers:       mcps,
		RecentEvents:     []robin.ToolExecEvent{},
	}
}

func (s *Server) currentRemoteStatus() RemoteStatusSnapshot {
	if s.remoteCtrl != nil {
		return s.remoteCtrl.RemoteStatus()
	}
	return s.fallbackRemoteStatus()
}

func (s *Server) handleGetRemoteStatus(w http.ResponseWriter, r *http.Request) {
	writeJSON(w, http.StatusOK, s.currentRemoteStatus())
}

func (s *Server) handleToggleRemote(w http.ResponseWriter, r *http.Request) {
	if s.remoteCtrl == nil {
		writeError(w, http.StatusServiceUnavailable, fmt.Errorf("remote controller is not connected"))
		return
	}
	var req struct {
		Enabled bool `json:"enabled"`
	}
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	if err := s.remoteCtrl.SetRemoteEnabled(r.Context(), req.Enabled); err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, s.currentRemoteStatus())
}

func (s *Server) handleEnsureRemoteSession(w http.ResponseWriter, r *http.Request) {
	if s.remoteCtrl == nil {
		writeError(w, http.StatusServiceUnavailable, fmt.Errorf("remote controller is not connected"))
		return
	}
	var req struct {
		RoutingKey string `json:"routing_key"`
	}
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	rk := strings.TrimSpace(req.RoutingKey)
	if rk == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("routing_key is required"))
		return
	}
	ok := s.remoteCtrl.EnsureProactiveSession(rk)
	writeJSON(w, http.StatusOK, map[string]any{
		"ok":          ok,
		"routing_key": rk,
	})
}

func (s *Server) handleRegisterRemote(w http.ResponseWriter, r *http.Request) {
	if s.remoteCtrl == nil {
		writeError(w, http.StatusServiceUnavailable, fmt.Errorf("remote controller is not connected"))
		return
	}
	if err := s.remoteCtrl.SyncRegistration(r.Context()); err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, s.currentRemoteStatus())
}

func (s *Server) handleAddRemoteFolder(w http.ResponseWriter, r *http.Request) {
	if s.remoteCtrl == nil {
		writeError(w, http.StatusServiceUnavailable, fmt.Errorf("remote controller is not connected"))
		return
	}
	var req struct {
		Path string `json:"path"`
	}
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	if strings.TrimSpace(req.Path) == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("folder path is empty"))
		return
	}
	if err := s.remoteCtrl.AddConnectedFolder(r.Context(), req.Path); err != nil {
		writeError(w, http.StatusBadRequest, err)
		return
	}
	writeJSON(w, http.StatusOK, s.currentRemoteStatus())
}

func (s *Server) handleRemoveRemoteFolder(w http.ResponseWriter, r *http.Request) {
	if s.remoteCtrl == nil {
		writeError(w, http.StatusServiceUnavailable, fmt.Errorf("remote controller is not connected"))
		return
	}
	var req struct {
		Path string `json:"path"`
	}
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	if strings.TrimSpace(req.Path) == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("folder path is empty"))
		return
	}
	if err := s.remoteCtrl.RemoveConnectedFolder(r.Context(), req.Path); err != nil {
		writeError(w, http.StatusBadRequest, err)
		return
	}
	writeJSON(w, http.StatusOK, s.currentRemoteStatus())
}

func (s *Server) handleRemoteEvents(w http.ResponseWriter, r *http.Request) {
	flusher, ok := w.(http.Flusher)
	if !ok {
		writeError(w, http.StatusInternalServerError, fmt.Errorf("streaming flush is not supported"))
		return
	}

	w.Header().Set("Content-Type", "text/event-stream")
	w.Header().Set("Cache-Control", "no-cache")
	w.Header().Set("Connection", "keep-alive")
	w.WriteHeader(http.StatusOK)

	writeSSE := func(event string, payload any) error {
		b, err := json.Marshal(payload)
		if err != nil {
			return err
		}
		if _, err := fmt.Fprintf(w, "event: %s\ndata: %s\n\n", event, b); err != nil {
			return err
		}
		flusher.Flush()
		return nil
	}

	// Immediately send the current snapshot upon initial connection.
	if err := writeSSE("status", s.currentRemoteStatus()); err != nil {
		return
	}

	if s.remoteCtrl == nil {
		return
	}
	ch, unsub := s.remoteCtrl.SubscribeRemoteEvents()
	defer unsub()

	keepalive := time.NewTicker(20 * time.Second)
	defer keepalive.Stop()

	for {
		select {
		case <-r.Context().Done():
			return
		case <-keepalive.C:
			if _, err := fmt.Fprint(w, ": keepalive\n\n"); err != nil {
				return
			}
			flusher.Flush()
		case ev, ok := <-ch:
			if !ok {
				return
			}
			if err := writeSSE("tool", ev); err != nil {
				return
			}
			if err := writeSSE("status", s.currentRemoteStatus()); err != nil {
				return
			}
		}
	}
}

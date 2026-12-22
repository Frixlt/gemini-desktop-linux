package mcp

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/swarm"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

// enrichMCPActivitiesLocked augments items reported generically as "Running MCP tool"
// with concrete MCP tool names (e.g., git/git_show) collected in order from local daemon SSE.
func (j *bridgeJob) enrichMCPActivitiesLocked() {
	for i := range j.activities {
		if j.daemonMCPNextIdx >= len(j.daemonMCPDetails) {
			return
		}
		if j.activities[i].Name != "Running MCP tool" {
			continue
		}
		if j.activities[i].Explanation != "" || j.activities[i].Summary != "" {
			continue
		}
		j.activities[i].Summary = j.daemonMCPDetails[j.daemonMCPNextIdx]
		j.daemonMCPNextIdx++
	}
}

func (j *bridgeJob) annotatePolicyBlockedLocked() {
	if !j.daemonObservedSession || len(j.activities) == 0 {
		return
	}
	for i := range j.activities {
		if !j.activities[i].IsClientTool() || j.activities[i].ID == "" {
			continue
		}
		if _, received := j.daemonReceivedCallIDs[j.activities[i].ID]; !received {
			j.activities[i].PolicyBlocked = true
		}
	}
}

func (j *bridgeJob) recordDaemonEventLocked(ev daemonToolEvent) {
	now := time.Now()
	switch ev.Phase {
	case "session_connected", "started", "finished", "error", "turn_completed":
		j.daemonObservedSession = true
		if callID := strings.TrimSpace(ev.CallID); callID != "" {
			if j.daemonReceivedCallIDs == nil {
				j.daemonReceivedCallIDs = make(map[string]struct{})
			}
			if len(j.daemonReceivedCallIDs) < 256 {
				j.daemonReceivedCallIDs[callID] = struct{}{}
			}
		}
	}
	switch ev.Phase {
	case "started":
		if ev.ToolName == "" || ev.ToolName == "list_mcp" || ev.ToolName == "remote_session" {
			return
		}
		label := ev.ToolName
		if ev.ArgsBrief != "" {
			label = fmt.Sprintf("%s: %s", ev.ToolName, ev.ArgsBrief)
		}
		j.liveTool = label
		j.lastTool = label
		if ev.ToolName == "execute_mcp" && ev.ArgsBrief != "" && len(j.daemonMCPDetails) < bridgeMaxDaemonMCPDetails {
			j.daemonMCPDetails = append(j.daemonMCPDetails, ev.ArgsBrief)
			j.enrichMCPActivitiesLocked()
		}
		j.lastActivityAt = now
		j.emitProgressLocked("Running: " + label)
	case "finished", "error":
		if ev.ToolName == "" || ev.ToolName == "list_mcp" || ev.ToolName == "remote_session" {
			return
		}
		if ev.ArgsBrief != "" {
			j.lastTool = fmt.Sprintf("%s: %s", ev.ToolName, ev.ArgsBrief)
		} else {
			j.lastTool = ev.ToolName
		}
		j.liveTool = ""
		j.lastActivityAt = now
		if ev.Phase == "error" && ev.Error != "" {
			j.emitProgressLocked(fmt.Sprintf("Tool error (%s): %s", ev.ToolName, ev.Error))
		}
	case "turn_completed":
		j.liveTool = ""
		j.lastActivityAt = now
		j.emitProgressLocked("Tool execution complete, finalizing response")
	case "session_ended":
		j.liveTool = ""
		j.lastActivityAt = now
	}
}

func (j *bridgeJob) snapshotRunning(now time.Time) bridgeToolCallResult {
	j.mu.Lock()
	defer j.mu.Unlock()
	j.enrichMCPActivitiesLocked()
	j.lastSnapshotKey = j.briefingKeyLocked()

	elapsed := int(now.Sub(j.startedAt).Seconds())
	if elapsed < 0 {
		elapsed = 0
	}
	lastActSec := 0
	if !j.lastActivityAt.IsZero() {
		lastActSec = int(now.Sub(j.lastActivityAt).Seconds())
		if lastActSec < 0 {
			lastActSec = 0
		}
	}
	recent := make([]string, 0, min(len(j.activities), 5))
	startIdx := 0
	if len(j.activities) > 5 {
		startIdx = len(j.activities) - 5
	}
	for _, a := range j.activities[startIdx:] {
		if formatted := formatActivity(a); formatted != "" {
			recent = append(recent, formatted)
		}
	}

	payload := map[string]any{
		"status":                    string(bridgeJobRunning),
		"job_id":                    j.id,
		"phase":                     j.phase,
		"elapsed_seconds":           elapsed,
		"last_activity_seconds_ago": lastActSec,
		"partial_chars":             j.streamedText.Len(),
		"tools_count":               len(j.activities),
		"message":                   fmt.Sprintf("Task is still running in the background. Call gemini_remote_wait(job_id=%q) to continue waiting until completion.", j.id),
	}
	if j.conversationID != "" {
		payload["conversation_id"] = j.conversationID
	}
	if j.modelAttr != "" {
		payload["model"] = j.modelAttr
	}
	if j.targetDevice != "" && j.agentTask {
		payload["device"] = j.targetDevice
	}
	if j.statusText != "" {
		payload["status_text"] = j.statusText
	}
	if j.liveTool != "" {
		payload["live_tool"] = j.liveTool
	}
	if j.lastTool != "" && j.lastTool != j.liveTool {
		payload["last_tool"] = j.lastTool
	}
	if thoughtsTail := tailRunes(j.thoughts.String(), 400); thoughtsTail != "" {
		payload["thoughts_tail"] = thoughtsTail
	}
	if len(recent) > 0 {
		payload["recent_tools"] = recent
	}
	if blocked := collectPolicyBlockedActivities(j.activities); len(blocked) > 0 {
		payload["policy_blocked_tools"] = blocked
		payload["policy_blocked_notice"] = policyBlockedNotice
	}
	b, _ := json.MarshalIndent(payload, "", "  ")
	return bridgeTextResult(string(b))
}

type liveStatusSnapshot struct {
	ClientConvID string
	JobID        string
	StartedAt    time.Time
	UpdatedAt    time.Time
	Phase        string
	Summary      string
	ToolsCount   int
}

// BridgeServer is a stdio JSON-RPC 2.0 MCP server delegating to gemini-remote.
type BridgeServer struct {
	backend              BridgeBackend
	loadConfig           func() (*config.Config, error)
	writeMu              sync.Mutex
	logLevel             atomic.Int32 // 0=disabled, 1=debug, 2=info, 3=notice, 4=warning, 5=error
	defaultRunWait       time.Duration
	runEarlyMinWait      time.Duration
	defaultWait          time.Duration
	waitIdleMax          time.Duration
	recoveryPollInterval time.Duration
	recoveryIdleTimeout  time.Duration
	recoveryMaxWait      time.Duration
	recoverySettleDelay  time.Duration
	daemonSocketPath     string
	daemonConnectTimeout time.Duration
	daemonHTTPMu         sync.Mutex
	daemonHTTPPath       string
	daemonHTTP           *http.Client
	subscribeHints       func(ctx context.Context, convID string) (<-chan struct{}, func())
	checkLocalDaemon     func(ctx context.Context) bool
	ensureLocalSession   func(ctx context.Context, routingKey string) bool
	getwd                func() (string, error)

	liveStatusMu       sync.Mutex
	liveStatusDir      string
	liveStatusLastSent map[string]time.Time
	liveStatusLastBody map[string]string

	jobsMu   sync.Mutex
	jobs     map[string]*bridgeJob
	jobOrder []string
	jobSeq   atomic.Uint64

	swarmStore           *swarm.Store
	swarmHubMode         bool
	swarmAllowedProfiles []string
}

// Close cancels all running background jobs and closes the daemon HTTP connection pool.
func (s *BridgeServer) Close() {
	s.cancelAllJobs()
	s.daemonHTTPMu.Lock()
	if s.daemonHTTP != nil {
		s.daemonHTTP.CloseIdleConnections()
		s.daemonHTTP = nil
		s.daemonHTTPPath = ""
	}
	s.daemonHTTPMu.Unlock()
}

// DefaultLiveStatusDir returns the directory holding live remote-job status files read by status bars and external tools.
func DefaultLiveStatusDir() string {
	if base := strings.TrimSpace(os.Getenv("XDG_RUNTIME_DIR")); base != "" {
		return filepath.Join(base, "gemini-remote")
	}
	if base, err := os.UserCacheDir(); err == nil && strings.TrimSpace(base) != "" {
		return filepath.Join(base, "gemini-remote")
	}
	if home, err := os.UserHomeDir(); err == nil && strings.TrimSpace(home) != "" {
		return filepath.Join(home, ".cache", "gemini-remote")
	}
	return ""
}

// SetLiveStatusDir configures the live status file directory and cleans up stale files (empty string disables it).
func (s *BridgeServer) SetLiveStatusDir(dir string) {
	clean := strings.TrimSpace(dir)
	s.liveStatusMu.Lock()
	s.liveStatusDir = clean
	if clean != "" {
		s.cleanupStaleLiveStatusFilesLocked(time.Now())
	}
	s.liveStatusMu.Unlock()
}

func (s *BridgeServer) cleanupStaleLiveStatusFilesLocked(now time.Time) {
	if s.liveStatusDir == "" {
		return
	}
	entries, err := os.ReadDir(s.liveStatusDir)
	if err != nil {
		return
	}
	for _, ent := range entries {
		if ent.IsDir() {
			continue
		}
		name := ent.Name()
		full := filepath.Join(s.liveStatusDir, name)
		if strings.HasSuffix(name, ".tmp") && strings.Contains(name, "mcp-live-status") {
			_ = os.Remove(full)
			continue
		}
		if strings.HasPrefix(name, "mcp-live-status") && strings.HasSuffix(name, ".txt") {
			if info, ierr := ent.Info(); ierr == nil && now.Sub(info.ModTime()) > bridgeLiveStatusStaleTTL {
				_ = os.Remove(full)
			}
		}
	}
}

// NewBridgeServer creates an MCP BridgeServer backed by the given BridgeBackend and config loader.
func NewBridgeServer(backend BridgeBackend, loadConfig func() (*config.Config, error)) *BridgeServer {
	if loadConfig == nil {
		loadConfig = config.LoadOrInit
	}
	sockPath, _ := config.SocketPath()
	return &BridgeServer{
		backend:              backend,
		loadConfig:           loadConfig,
		runEarlyMinWait:      bridgeRunEarlyReturnMinWait,
		defaultWait:          bridgeDefaultWaitDuration,
		waitIdleMax:          bridgeWaitIdleMaxDuration,
		recoveryPollInterval: bridgeDefaultRecoveryInterval,
		recoveryIdleTimeout:  bridgeDefaultRecoveryIdleTimeout,
		recoveryMaxWait:      bridgeDefaultRecoveryMaxWait,
		recoverySettleDelay:  bridgeDefaultRecoverySettleDelay,
		daemonSocketPath:     sockPath,
		liveStatusLastSent:   make(map[string]time.Time),
		liveStatusLastBody:   make(map[string]string),
		jobs:                 make(map[string]*bridgeJob),
		getwd:                os.Getwd,
	}
}

type bridgeRPCRequest struct {
	JSONRPC string          `json:"jsonrpc"`
	ID      json.RawMessage `json:"id,omitempty"`
	Method  string          `json:"method"`
	Params  json.RawMessage `json:"params,omitempty"`
}

type bridgeRPCError struct {
	Code    int    `json:"code"`
	Message string `json:"message"`
}

type bridgeRPCResponse struct {
	JSONRPC string          `json:"jsonrpc"`
	ID      json.RawMessage `json:"id,omitempty"`
	Result  any             `json:"result,omitempty"`
	Error   *bridgeRPCError `json:"error,omitempty"`
}

type bridgeRPCNotification struct {
	JSONRPC string `json:"jsonrpc"`
	Method  string `json:"method"`
	Params  any    `json:"params,omitempty"`
}

type bridgeToolDef struct {
	Name        string         `json:"name"`
	Description string         `json:"description"`
	InputSchema map[string]any `json:"inputSchema"`
}

type bridgeToolCallMeta struct {
	ProgressToken  json.RawMessage `json:"progressToken,omitempty"`
	ConversationID string          `json:"antigravity.google/conversation_id,omitempty"`
}

type bridgeToolCallParams struct {
	Name      string              `json:"name"`
	Arguments json.RawMessage     `json:"arguments,omitempty"`
	Meta      *bridgeToolCallMeta `json:"_meta,omitempty"`
}

type bridgeToolContent struct {
	Type string `json:"type"`
	Text string `json:"text"`
}

type bridgeToolCallResult struct {
	Content []bridgeToolContent `json:"content"`
	IsError bool                `json:"isError,omitempty"`
}

func canonicalRPCID(raw json.RawMessage) string {
	b := bytes.TrimSpace(raw)
	if len(b) == 0 || string(b) == "null" {
		return ""
	}
	var v any
	if err := json.Unmarshal(b, &v); err == nil {
		if cb, err := json.Marshal(v); err == nil {
			return string(cb)
		}
	}
	return string(b)
}

type cancelledNotificationParams struct {
	RequestID json.RawMessage `json:"requestId"`
	Reason    string          `json:"reason,omitempty"`
}

package mcp

import (
	"context"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"time"
)

func (s *BridgeServer) callTool(ctx context.Context, params bridgeToolCallParams, notify func(method string, params any)) bridgeToolCallResult {
	var progressToken json.RawMessage
	clientConvID := ""
	if params.Meta != nil {
		if len(params.Meta.ProgressToken) > 0 && string(params.Meta.ProgressToken) != "null" {
			progressToken = params.Meta.ProgressToken
		}
		clientConvID = sanitizeLiveID(params.Meta.ConversationID)
	}
	switch params.Name {
	case "gemini_remote_run":
		return s.handleRun(ctx, params.Arguments, progressToken, clientConvID, notify)
	case "gemini_remote_wait":
		return s.handleWait(ctx, params.Arguments, progressToken, notify)
	case "gemini_remote_cancel":
		return s.handleCancel(params.Arguments)
	case "gemini_remote_models":
		return s.handleModels(ctx)
	case "gemini_remote_status":
		return s.handleStatus()
	case "gemini_remote_devices":
		return s.handleDevices(ctx)
	case "gemini_remote_usage":
		return s.handleUsage(ctx)
	case "swarm_post":
		return s.handleSwarmPost(params.Arguments)
	case "swarm_read":
		return s.handleSwarmRead(params.Arguments)
	case "swarm_wait":
		return s.handleSwarmWait(ctx, params.Arguments)
	case "swarm_plan_set":
		return s.handleSwarmPlanSet(params.Arguments)
	case "swarm_stop":
		return s.handleSwarmStop(params.Arguments)
	case "swarm_list":
		return s.handleSwarmList()
	default:
		return bridgeErrorResult(fmt.Errorf("unknown tool: %s", params.Name))
	}
}

type bridgeRunArgs struct {
	Prompt               string   `json:"prompt"`
	Model                string   `json:"model,omitempty"`
	ThinkingLevel        string   `json:"thinking_level,omitempty"`
	ConversationID       string   `json:"conversation_id,omitempty"`
	DeviceID             string   `json:"device_id,omitempty"`
	AgentTask            *bool    `json:"agent_task,omitempty"`
	Temporary            *bool    `json:"temporary,omitempty"`
	FilePaths            []string `json:"file_paths,omitempty"`
	WaitSeconds          *int     `json:"wait_seconds,omitempty"`
	WorkingDir           string   `json:"working_directory,omitempty"`
	ComputerUse          string   `json:"computer_use,omitempty"`
	SwarmID              string   `json:"swarm_id,omitempty"`
	AgentName            string   `json:"agent_name,omitempty"`
	Role                 string   `json:"role,omitempty"`
	Channels             []string `json:"channels,omitempty"`
	Profile              string   `json:"profile,omitempty"`
	ExternalOrchestrator bool     `json:"external_orchestrator,omitempty"`
}

type bridgeWaitArgs struct {
	JobID       string `json:"job_id"`
	WaitSeconds *int   `json:"wait_seconds,omitempty"`
}

type bridgeCancelArgs struct {
	JobID string `json:"job_id"`
}

type waitPolicy struct {
	baseWait     time.Duration
	earlyMinWait time.Duration
	idleMaxWait  time.Duration
}

func clampWaitSeconds(sec int) time.Duration {
	if sec <= 0 {
		return 0
	}
	d := time.Duration(sec) * time.Second
	if d > bridgeMaxWaitDuration {
		return bridgeMaxWaitDuration
	}
	return d
}

func (s *BridgeServer) resolveRunWaitPolicy(waitSeconds *int) waitPolicy {
	if waitSeconds != nil {
		return waitPolicy{baseWait: clampWaitSeconds(*waitSeconds)}
	}
	if s.defaultRunWait > 0 {
		early := s.runEarlyMinWait
		if early >= s.defaultRunWait {
			early = 0
		}
		return waitPolicy{baseWait: s.defaultRunWait, earlyMinWait: early}
	}
	// Preserve backward compatibility with fixed waiting when tests override only defaultWait.
	if s.defaultWait > 0 && s.defaultWait != bridgeDefaultWaitDuration {
		return waitPolicy{baseWait: s.defaultWait}
	}
	early := s.runEarlyMinWait
	if early >= bridgeDefaultRunWaitDuration {
		early = 0
	}
	return waitPolicy{
		baseWait:     bridgeDefaultRunWaitDuration,
		earlyMinWait: early,
	}
}

func (s *BridgeServer) resolveWaitPolicy(waitSeconds *int) waitPolicy {
	if waitSeconds != nil {
		return waitPolicy{baseWait: clampWaitSeconds(*waitSeconds)}
	}
	base := s.defaultWait
	if base <= 0 {
		base = bridgeDefaultWaitDuration
	}
	if base != bridgeDefaultWaitDuration && s.waitIdleMax == bridgeWaitIdleMaxDuration {
		return waitPolicy{baseWait: base}
	}
	idleMax := s.waitIdleMax
	if idleMax <= base {
		idleMax = 0
	}
	return waitPolicy{
		baseWait:    base,
		idleMaxWait: idleMax,
	}
}

func sanitizeLiveID(raw string) string {
	raw = strings.TrimSpace(raw)
	if raw == "" {
		return ""
	}
	var b strings.Builder
	for i := 0; i < len(raw) && b.Len() < 80; i++ {
		c := raw[i]
		if (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '-' || c == '_' {
			b.WriteByte(c)
		}
	}
	return b.String()
}

func sanitizeSingleLine(s string, maxRunes int) string {
	if s == "" {
		return ""
	}
	var b strings.Builder
	b.Grow(len(s))
	prevSpace := true
	for _, r := range s {
		if r < 0x20 || r == 0x7f {
			if !prevSpace {
				b.WriteByte(' ')
				prevSpace = true
			}
			continue
		}
		if r == ' ' {
			if prevSpace {
				continue
			}
			prevSpace = true
			b.WriteByte(' ')
			continue
		}
		prevSpace = false
		b.WriteRune(r)
	}
	out := strings.TrimSpace(b.String())
	if maxRunes <= 0 {
		return out
	}
	runes := []rune(out)
	if len(runes) <= maxRunes {
		return out
	}
	if maxRunes <= 1 {
		return "…"
	}
	return strings.TrimSpace(string(runes[:maxRunes-1])) + "…"
}

func (s *BridgeServer) liveStatusFilePathLocked(clientConvID string) string {
	if s.liveStatusDir == "" {
		return ""
	}
	if id := sanitizeLiveID(clientConvID); id != "" {
		return filepath.Join(s.liveStatusDir, "mcp-live-status-"+id+".txt")
	}
	return filepath.Join(s.liveStatusDir, "mcp-live-status.txt")
}

func (s *BridgeServer) isJobRunning(jobID string) bool {
	if jobID == "" {
		return false
	}
	s.jobsMu.Lock()
	j := s.jobs[jobID]
	s.jobsMu.Unlock()
	if j == nil {
		return false
	}
	j.mu.Lock()
	running := j.status == bridgeJobRunning
	j.mu.Unlock()
	return running
}

func (s *BridgeServer) writeLiveStatusSnapshot(snap liveStatusSnapshot, force bool) {
	s.liveStatusMu.Lock()
	defer s.liveStatusMu.Unlock()
	if s.liveStatusDir == "" {
		return
	}
	// Re-check active state under lock so a late snapshot/heartbeat from a finished or canceled job does not recreate its deleted status file.
	if !s.isJobRunning(snap.JobID) {
		return
	}
	s.writeLiveStatusSnapshotLocked(snap, force)
}

func (s *BridgeServer) writeLiveStatusSnapshotLocked(snap liveStatusSnapshot, force bool) {
	path := s.liveStatusFilePathLocked(snap.ClientConvID)
	if path == "" {
		return
	}
	now := snap.UpdatedAt
	if now.IsZero() {
		now = time.Now()
	}
	body := fmt.Sprintf("%d\n%d\n%s\n%s\n%d\n%s\n%s\n",
		now.Unix(),
		snap.StartedAt.Unix(),
		sanitizeSingleLine(snap.Phase, 24),
		sanitizeSingleLine(snap.Summary, 160),
		snap.ToolsCount,
		sanitizeSingleLine(snap.JobID, 40),
		sanitizeLiveID(snap.ClientConvID),
	)
	if !force {
		if lastSent, ok := s.liveStatusLastSent[path]; ok && now.Sub(lastSent) < bridgeLiveStatusThrottle {
			return
		}
	}
	if s.liveStatusLastBody[path] == body && !force {
		return
	}
	if err := os.MkdirAll(s.liveStatusDir, 0o700); err != nil {
		return
	}
	tmpFile, err := os.CreateTemp(s.liveStatusDir, ".mcp-live-status-*.tmp")
	if err != nil {
		return
	}
	tmpPath := tmpFile.Name()
	committed := false
	defer func() {
		if !committed {
			_ = os.Remove(tmpPath)
		}
	}()
	if err := tmpFile.Chmod(0o600); err != nil {
		_ = tmpFile.Close()
		return
	}
	if _, err := tmpFile.WriteString(body); err != nil {
		_ = tmpFile.Close()
		return
	}
	if err := tmpFile.Close(); err != nil {
		return
	}
	if err := os.Rename(tmpPath, path); err != nil {
		return
	}
	committed = true
	if s.liveStatusLastSent == nil {
		s.liveStatusLastSent = make(map[string]time.Time)
	}
	if s.liveStatusLastBody == nil {
		s.liveStatusLastBody = make(map[string]string)
	}
	s.liveStatusLastSent[path] = now
	s.liveStatusLastBody[path] = body
}

func (s *BridgeServer) removeLiveStatusPathLocked(clientConvID string) {
	path := s.liveStatusFilePathLocked(clientConvID)
	if path == "" {
		return
	}
	_ = os.Remove(path)
	delete(s.liveStatusLastSent, path)
	delete(s.liveStatusLastBody, path)
}

func (s *BridgeServer) syncLiveStatusAfterDone(clientConvID string) {
	s.liveStatusMu.Lock()
	defer s.liveStatusMu.Unlock()
	if s.liveStatusDir == "" {
		return
	}
	var replacement *liveStatusSnapshot
	s.jobsMu.Lock()
	for i := len(s.jobOrder) - 1; i >= 0; i-- {
		j := s.jobs[s.jobOrder[i]]
		if j == nil {
			continue
		}
		j.mu.Lock()
		if j.status == bridgeJobRunning && j.clientConvID == clientConvID {
			snap := j.liveStatusSnapshotLocked(time.Now())
			replacement = &snap
			j.mu.Unlock()
			break
		}
		j.mu.Unlock()
	}
	s.jobsMu.Unlock()

	if replacement != nil {
		s.writeLiveStatusSnapshotLocked(*replacement, true)
		return
	}
	s.removeLiveStatusPathLocked(clientConvID)
}

func (j *bridgeJob) liveStatusSnapshotLocked(now time.Time) liveStatusSnapshot {
	return liveStatusSnapshot{
		ClientConvID: j.clientConvID,
		JobID:        j.id,
		StartedAt:    j.startedAt,
		UpdatedAt:    now,
		Phase:        j.phase,
		Summary:      j.liveSummaryLocked(),
		ToolsCount:   len(j.activities),
	}
}

func (s *BridgeServer) cancelAllJobs() {
	var convIDs []string
	s.jobsMu.Lock()
	for _, j := range s.jobs {
		j.mu.Lock()
		if j.status == bridgeJobRunning && j.cancel != nil {
			j.status = bridgeJobCancelled
			j.cancel()
			convIDs = append(convIDs, j.clientConvID)
		}
		j.mu.Unlock()
	}
	s.jobsMu.Unlock()
	for _, cid := range convIDs {
		s.syncLiveStatusAfterDone(cid)
	}
}

func (s *BridgeServer) pruneJobsLocked() {
	completed := 0
	for _, id := range s.jobOrder {
		j := s.jobs[id]
		if j == nil {
			continue
		}
		j.mu.Lock()
		isDone := j.status != bridgeJobRunning
		j.mu.Unlock()
		if isDone {
			completed++
		}
	}
	if completed <= bridgeMaxCompletedJobs {
		return
	}
	toDrop := completed - bridgeMaxCompletedJobs
	kept := make([]string, 0, len(s.jobOrder))
	for _, id := range s.jobOrder {
		j := s.jobs[id]
		if j == nil {
			continue
		}
		if toDrop > 0 {
			j.mu.Lock()
			isDone := j.status != bridgeJobRunning
			j.mu.Unlock()
			if isDone {
				delete(s.jobs, id)
				toDrop--
				continue
			}
		}
		kept = append(kept, id)
	}
	s.jobOrder = kept
}

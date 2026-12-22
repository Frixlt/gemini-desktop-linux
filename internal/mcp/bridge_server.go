package mcp

import (
	"context"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"strings"
	"sync"
	"time"
	"unicode/utf8"
)

const (
	bridgeDefaultProtocolVersion = "2024-11-05"
	bridgeServerName             = "gemini-remote"
	bridgeServerVersion          = "1.4.0"

	// The first gemini_remote_run finishes typical tasks in a single turn within 20-25s (and gives a first briefing for long jobs),
	// while follow-up gemini_remote_wait waits 45s when progress changed and up to 75s when idle,
	// reducing unnecessary turn round-trips while safely avoiding the 3-minute MCP timeout.
	bridgeDefaultRunWaitDuration     = 25 * time.Second
	bridgeRunEarlyReturnMinWait      = 20 * time.Second
	bridgeDefaultWaitDuration        = 45 * time.Second
	bridgeWaitIdleMaxDuration        = 75 * time.Second
	bridgeMaxWaitDuration            = 150 * time.Second
	bridgeMaxCompletedJobs           = 64
	bridgeDefaultRecoveryInterval    = 10 * time.Second
	bridgeSSEFallbackInterval        = 60 * time.Second
	bridgeDefaultRecoveryIdleTimeout = 15 * time.Minute
	bridgeDefaultRecoveryMaxWait     = 2 * time.Hour
	bridgeDefaultRecoverySettleDelay = 4 * time.Second
	bridgeProgressThrottle           = 1500 * time.Millisecond
	bridgeLiveStatusThrottle         = 1 * time.Second
	bridgeLiveStatusHeartbeat        = 15 * time.Second
	bridgeLiveStatusStaleTTL         = 2 * time.Minute
	bridgeDefaultDaemonSubTimeout    = 2 * time.Second
	bridgeDefaultLocalDaemonTimeout  = 500 * time.Millisecond
	bridgeMaxStreamedTextBytes       = 4 * 1024 * 1024
	bridgeMaxThoughtsBytes           = 256 * 1024
	bridgeMaxActivities              = 256
	bridgeMaxDaemonMCPDetails        = 256
)

// BridgeBackend abstracts the RobinService operations used by the MCP bridge server.
type BridgeBackend interface {
	GetUserStatus(ctx context.Context) (*proto.UserStatusResult, error)
	GetUsageInfo(ctx context.Context) (*proto.UsageInfo, error)
	ListDevices(ctx context.Context) ([]proto.RegisteredDeviceSummary, error)
	ListConversationTurns(ctx context.Context, conversationID string, pageSize int32, pageToken string) (*proto.ListConversationTurnsResult, error)
	StreamQuery(ctx context.Context, params proto.ChatQueryParams, onChunk func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error)
}

// ResolveModel matches a model by ID, display title, or case-insensitive substring.
func ResolveModel(models []proto.BardModeOption, query string) (proto.BardModeOption, bool) {
	q := strings.TrimSpace(query)
	if q == "" {
		return proto.BardModeOption{}, false
	}
	lowerQ := strings.ToLower(q)

	for _, m := range models {
		if strings.EqualFold(m.ID, q) {
			return m, true
		}
	}
	for _, m := range models {
		if strings.EqualFold(m.TitleForPicker, q) || strings.EqualFold(m.Title, q) || strings.EqualFold(m.ModeName, q) {
			return m, true
		}
	}
	for _, m := range models {
		if strings.Contains(strings.ToLower(m.ID), lowerQ) ||
			strings.Contains(strings.ToLower(m.TitleForPicker), lowerQ) ||
			strings.Contains(strings.ToLower(m.Title), lowerQ) {
			return m, true
		}
	}
	return proto.BardModeOption{}, false
}

type bridgeJobStatus string

const (
	bridgeJobRunning   bridgeJobStatus = "running"
	bridgeJobCompleted bridgeJobStatus = "completed"
	bridgeJobFailed    bridgeJobStatus = "failed"
	bridgeJobCancelled bridgeJobStatus = "cancelled"
)

type progressUpdate struct {
	Progress int
	Message  string
}

type daemonToolEvent struct {
	SessionID string `json:"session_id"`
	CallID    string `json:"call_id,omitempty"`
	ToolName  string `json:"tool_name"`
	ArgsBrief string `json:"args_brief,omitempty"`
	Phase     string `json:"phase"`
	Error     string `json:"error,omitempty"`
}

type bridgeJob struct {
	mu                    sync.Mutex
	id                    string
	clientConvID          string
	startedAt             time.Time
	lastActivityAt        time.Time
	finishedAt            time.Time
	status                bridgeJobStatus
	phase                 string
	agentTask             bool
	conversationID        string
	modelAttr             string
	targetDevice          string
	statusText            string
	liveTool              string
	lastTool              string
	daemonMCPDetails      []string
	daemonMCPNextIdx      int
	daemonObservedSession bool
	daemonReceivedCallIDs map[string]struct{}
	thoughts              strings.Builder
	streamedText          strings.Builder
	seenTools             map[string]int
	activities            []proto.RemoteToolActivity
	lastProgressMsg       string
	lastSnapshotKey       string
	progressEmitSeq       int
	progressSeq           uint64
	progressSubs          map[uint64]chan progressUpdate
	pendingLive           bool
	pendingLiveForce      bool
	finalResult           bridgeToolCallResult
	errText               string
	done                  chan struct{}
	cancel                context.CancelFunc
}

func truncateUTF8Prefix(s string, maxBytes int) string {
	if maxBytes <= 0 || len(s) <= maxBytes {
		return s
	}
	cut := maxBytes
	for cut > 0 && !utf8.RuneStart(s[cut]) {
		cut--
	}
	return s[:cut]
}

func truncateUTF8Suffix(s string, maxBytes int) string {
	if maxBytes <= 0 || len(s) <= maxBytes {
		return s
	}
	start := len(s) - maxBytes
	for start < len(s) && !utf8.RuneStart(s[start]) {
		start++
	}
	return s[start:]
}

func (j *bridgeJob) appendStreamedTextLocked(s string) {
	if s == "" {
		return
	}
	rem := bridgeMaxStreamedTextBytes - j.streamedText.Len()
	if rem <= 0 {
		return
	}
	if len(s) > rem {
		s = truncateUTF8Prefix(s, rem)
	}
	j.streamedText.WriteString(s)
}

func (j *bridgeJob) setStreamedTextLocked(s string) {
	j.streamedText.Reset()
	if s == "" {
		return
	}
	if len(s) > bridgeMaxStreamedTextBytes {
		s = truncateUTF8Prefix(s, bridgeMaxStreamedTextBytes)
	}
	j.streamedText.WriteString(s)
}

func (j *bridgeJob) appendThoughtsLocked(s string) {
	if s == "" {
		return
	}
	if j.thoughts.Len()+len(s) <= bridgeMaxThoughtsBytes {
		j.thoughts.WriteString(s)
		return
	}
	combined := j.thoughts.String() + s
	j.thoughts.Reset()
	j.thoughts.WriteString(truncateUTF8Suffix(combined, bridgeMaxThoughtsBytes))
}

func (j *bridgeJob) setThoughtsLocked(s string) {
	j.thoughts.Reset()
	if s == "" {
		return
	}
	j.thoughts.WriteString(truncateUTF8Suffix(s, bridgeMaxThoughtsBytes))
}

func (j *bridgeJob) takePendingLiveSnapshotLocked(now time.Time) (liveStatusSnapshot, bool, bool) {
	if !j.pendingLive {
		return liveStatusSnapshot{}, false, false
	}
	force := j.pendingLiveForce
	j.pendingLive = false
	j.pendingLiveForce = false
	return j.liveStatusSnapshotLocked(now), force, true
}

const policyBlockedNotice = "Blocked by Google server policy before reaching this PC (not a device permission issue) — retry without raw screenshots or specify target file paths and contents explicitly"

func formatActivityBase(a proto.RemoteToolActivity) string {
	detail := strings.TrimSpace(a.Explanation)
	if detail == "" {
		detail = strings.TrimSpace(a.Summary)
	}
	name := strings.TrimSpace(a.Name)
	if name == "" && a.ToolName != "" {
		name = a.ToolName
	}
	if detail != "" && name != "" {
		return fmt.Sprintf("%s(%s)", name, detail)
	}
	if name != "" {
		return name
	}
	return detail
}

func formatActivity(a proto.RemoteToolActivity) string {
	base := formatActivityBase(a)
	if base == "" {
		return ""
	}
	if a.PolicyBlocked {
		return "[Policy Blocked] " + base
	}
	return base
}

func collectPolicyBlockedActivities(acts []proto.RemoteToolActivity) []string {
	var blocked []string
	for _, a := range acts {
		if !a.PolicyBlocked {
			continue
		}
		if label := formatActivityBase(a); label != "" {
			blocked = append(blocked, label)
		}
	}
	return blocked
}

func tailRunes(s string, maxRunes int) string {
	s = strings.TrimSpace(s)
	if s == "" || maxRunes <= 0 {
		return ""
	}
	r := []rune(s)
	if len(r) <= maxRunes {
		return s
	}
	return "..." + strings.TrimSpace(string(r[len(r)-maxRunes:]))
}

func (j *bridgeJob) subscribeProgress() (uint64, <-chan progressUpdate) {
	j.mu.Lock()
	defer j.mu.Unlock()
	if j.progressSubs == nil {
		j.progressSubs = make(map[uint64]chan progressUpdate)
	}
	j.progressSeq++
	id := j.progressSeq
	ch := make(chan progressUpdate, 1)
	j.progressSubs[id] = ch
	return id, ch
}

func (j *bridgeJob) unsubscribeProgress(id uint64) {
	j.mu.Lock()
	delete(j.progressSubs, id)
	j.mu.Unlock()
}

func (j *bridgeJob) emitProgressLocked(msg string) {
	msg = strings.TrimSpace(msg)
	if msg == "" || msg == j.lastProgressMsg {
		return
	}
	j.lastProgressMsg = msg
	j.progressEmitSeq++
	upd := progressUpdate{
		Progress: j.progressEmitSeq,
		Message:  msg,
	}
	for _, ch := range j.progressSubs {
		select {
		case ch <- upd:
		default:
			select {
			case <-ch:
			default:
			}
			select {
			case ch <- upd:
			default:
			}
		}
	}
	j.pendingLive = true
	if j.progressEmitSeq == 1 {
		j.pendingLiveForce = true
	}
}

func (j *bridgeJob) hasBriefingLocked() bool {
	return strings.TrimSpace(j.statusText) != "" ||
		strings.TrimSpace(j.liveTool) != "" ||
		strings.TrimSpace(j.lastTool) != "" ||
		len(j.activities) > 0
}

func (j *bridgeJob) briefingKeyLocked() string {
	lastAct := ""
	if n := len(j.activities); n > 0 {
		lastAct = formatActivity(j.activities[n-1])
	}
	return fmt.Sprintf("%s|%s|%s|%s|%d|%s",
		j.phase,
		strings.TrimSpace(j.statusText),
		strings.TrimSpace(j.liveTool),
		strings.TrimSpace(j.lastTool),
		len(j.activities),
		lastAct,
	)
}

func (j *bridgeJob) liveSummaryLocked() string {
	if s := strings.TrimSpace(j.liveTool); s != "" {
		return s
	}
	if s := strings.TrimSpace(j.statusText); s != "" {
		return s
	}
	if n := len(j.activities); n > 0 {
		if s := formatActivity(j.activities[n-1]); s != "" {
			return s
		}
	}
	if s := strings.TrimSpace(j.lastTool); s != "" {
		return s
	}
	if s := tailRunes(j.thoughts.String(), 80); s != "" {
		return "Thinking: " + s
	}
	if j.phase == "recovering" {
		return "Retrieving remote response"
	}
	return "Running remote task"
}

func (j *bridgeJob) appendActivitiesLocked(acts []proto.RemoteToolActivity) bool {
	if j.seenTools == nil {
		j.seenTools = make(map[string]int)
	}
	changed := false
	for _, a := range acts {
		if a.Name == "" && a.Explanation == "" && a.Summary == "" {
			continue
		}
		isGenericEmptyMCP := a.ID == "" && a.Name == "Running MCP tool" && a.Summary == "" && a.Explanation == ""
		key := a.ID
		if key == "" && !isGenericEmptyMCP {
			key = a.Name + "|" + a.Summary + "|" + a.Explanation
		}
		if key != "" {
			if idx, ok := j.seenTools[key]; ok {
				prev := j.activities[idx]
				if prev.Explanation == "" && a.Explanation != "" {
					j.activities[idx].Explanation = a.Explanation
					changed = true
				}
				if prev.Summary == "" && a.Summary != "" {
					j.activities[idx].Summary = a.Summary
					changed = true
				}
				if prev.Namespace == "" && a.Namespace != "" {
					j.activities[idx].Namespace = a.Namespace
					changed = true
				}
				if prev.ToolName == "" && a.ToolName != "" {
					j.activities[idx].ToolName = a.ToolName
					changed = true
				}
				if !prev.PolicyBlocked && a.PolicyBlocked {
					j.activities[idx].PolicyBlocked = true
					changed = true
				}
				continue
			}
		}
		if len(j.activities) >= bridgeMaxActivities {
			continue
		}
		if key != "" {
			j.seenTools[key] = len(j.activities)
		}
		j.activities = append(j.activities, a)
		changed = true
	}
	if changed {
		j.enrichMCPActivitiesLocked()
		j.lastActivityAt = time.Now()
		if len(j.activities) > 0 {
			j.emitProgressLocked(formatActivity(j.activities[len(j.activities)-1]))
		}
	}
	return changed
}

package mcp

import (
	"bufio"
	"context"
	"encoding/json"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"net/http"
	"strings"
	"sync/atomic"
	"time"
)

func (s *BridgeServer) subscribeDaemonEvents(ctx context.Context) (<-chan daemonToolEvent, func()) {
	sock := strings.TrimSpace(s.daemonSocketPath)
	if sock == "" {
		return nil, func() {}
	}
	connectTimeout := s.daemonConnectTimeout
	if connectTimeout <= 0 {
		connectTimeout = bridgeDefaultDaemonSubTimeout
	}
	subCtx, cancel := context.WithCancel(ctx)
	client := s.getDaemonHTTPClient(sock)
	req, err := http.NewRequestWithContext(subCtx, http.MethodGet, "http://unix/v1/remote/events", nil)
	if err != nil {
		cancel()
		return nil, func() {}
	}
	// If waiting for the connection/response headers takes too long, drop the SSE subscription while keeping the main stream.
	connectTimer := time.AfterFunc(connectTimeout, cancel)
	resp, err := client.Do(req)
	if !connectTimer.Stop() {
		if resp != nil && resp.Body != nil {
			_ = resp.Body.Close()
		}
		cancel()
		return nil, func() {}
	}
	if err != nil {
		cancel()
		return nil, func() {}
	}
	if resp.StatusCode != http.StatusOK {
		_ = resp.Body.Close()
		cancel()
		return nil, func() {}
	}

	events := make(chan daemonToolEvent, 32)
	go func() {
		defer resp.Body.Close()
		defer close(events)
		sc := bufio.NewScanner(resp.Body)
		sc.Buffer(make([]byte, 16*1024), 1<<20)
		curEvent := ""
		for sc.Scan() {
			line := sc.Text()
			if line == "" {
				curEvent = ""
				continue
			}
			if strings.HasPrefix(line, "event:") {
				curEvent = strings.TrimSpace(strings.TrimPrefix(line, "event:"))
				continue
			}
			if curEvent != "tool" || !strings.HasPrefix(line, "data:") {
				continue
			}
			raw := strings.TrimSpace(strings.TrimPrefix(line, "data:"))
			var ev daemonToolEvent
			if json.Unmarshal([]byte(raw), &ev) != nil {
				continue
			}
			select {
			case events <- ev:
			case <-subCtx.Done():
				return
			}
		}
	}()

	return events, cancel
}

func (s *BridgeServer) recoverAgentTurn(
	ctx context.Context,
	job *bridgeJob,
	convID, parentReqID string,
	liveHints <-chan struct{},
	turnDone *atomic.Bool,
	sseAlive *atomic.Bool,
) (string, error) {
	pollInterval := s.recoveryPollInterval
	if pollInterval <= 0 {
		pollInterval = bridgeDefaultRecoveryInterval
	}
	idleTimeout := s.recoveryIdleTimeout
	if idleTimeout <= 0 {
		idleTimeout = bridgeDefaultRecoveryIdleTimeout
	}
	maxWait := s.recoveryMaxWait
	if maxWait <= 0 {
		maxWait = bridgeDefaultRecoveryMaxWait
	}
	settleDelay := s.recoverySettleDelay
	if settleDelay < 0 {
		settleDelay = 0
	}

	now := time.Now()
	absDeadline := now.Add(maxWait)
	lastActivity := now

	hints := liveHints
	if hints == nil && s.subscribeHints != nil {
		h, unsub := s.subscribeHints(ctx, convID)
		defer unsub()
		hints = h
	}

	var (
		lastText        string
		textStableSince time.Time
		lastStatus      string
		lastThoughts    string
		lastToolCount   int
		consecutiveErrs int
	)

	for {
		now = time.Now()
		turns, err := s.backend.ListConversationTurns(ctx, convID, 1, "")
		if err != nil {
			consecutiveErrs++
			job.mu.Lock()
			if job.lastActivityAt.After(lastActivity) {
				lastActivity = job.lastActivityAt
			}
			job.mu.Unlock()
		} else {
			consecutiveErrs = 0
			if turns != nil && len(turns.Turns) > 0 {
				turn := turns.Turns[0]
				if parentReqID == "" || turn.RequestID != parentReqID {
					progressed := false
					job.mu.Lock()
					if turn.ModelAttribution != "" {
						job.modelAttr = turn.ModelAttribution
					}
					if st := strings.TrimSpace(turn.StatusText); st != "" && st != lastStatus {
						lastStatus = st
						job.statusText = st
						job.lastActivityAt = now
						job.emitProgressLocked(st)
						progressed = true
					}
					if turn.Thoughts != "" && turn.Thoughts != lastThoughts {
						lastThoughts = turn.Thoughts
						job.setThoughtsLocked(turn.Thoughts)
						job.lastActivityAt = now
						if tail := tailRunes(turn.Thoughts, 120); tail != "" {
							job.emitProgressLocked("Thinking: " + tail)
						}
						progressed = true
					}
					if job.appendActivitiesLocked(turn.ToolActivities) {
						progressed = true
					}
					if len(turn.ToolActivities) > lastToolCount {
						lastToolCount = len(turn.ToolActivities)
						progressed = true
					}
					if turn.ModelText != "" {
						job.setStreamedTextLocked(turn.ModelText)
					}
					if job.lastActivityAt.After(lastActivity) {
						lastActivity = job.lastActivityAt
					}
					snap, forceSnap, hasSnap := job.takePendingLiveSnapshotLocked(now)
					job.mu.Unlock()
					if hasSnap {
						s.writeLiveStatusSnapshot(snap, forceSnap)
					}

					if progressed {
						lastActivity = now
					}

					// Treat aborted turns as immediate errors even if partial text remains, rather than mistaking them for completion.
					if turn.Aborted {
						return "", fmt.Errorf("remote job was aborted (conversation_id=%s)", convID)
					}
					if trimmed := strings.TrimSpace(turn.ModelText); trimmed != "" {
						switch turn.CompletenessState {
						case proto.CompletenessComplete:
							return turn.ModelText, nil
						case proto.CompletenessPartial:
							// The server explicitly reports PARTIAL generation state, so keep waiting until complete.
							if turn.ModelText != lastText {
								lastText = turn.ModelText
								lastActivity = now
							}
							textStableSince = time.Time{}
						default:
							// A stored turn omitting CompletenessState may be a truncated snapshot right after first detection,
							// so only return it once the text stops changing and remains stable for settleDelay.
							if turn.ModelText != lastText {
								lastText = turn.ModelText
								textStableSince = now
								lastActivity = now
								if settleDelay == 0 {
									return turn.ModelText, nil
								}
							} else {
								need := settleDelay
								if turnDone != nil && turnDone.Load() && need > time.Second {
									need = time.Second
								}
								if need <= 0 || now.Sub(textStableSince) >= need {
									return turn.ModelText, nil
								}
							}
						}
					}
				}
			} else {
				job.mu.Lock()
				if job.lastActivityAt.After(lastActivity) {
					lastActivity = job.lastActivityAt
				}
				job.mu.Unlock()
			}
		}

		if now.After(absDeadline) || now.Sub(lastActivity) >= idleTimeout {
			if strings.TrimSpace(lastText) != "" {
				return lastText, nil
			}
			return "", fmt.Errorf("timed out waiting for remote job response (conversation_id=%s, idle %v) — the job may still be running on the remote daemon", convID, now.Sub(lastActivity).Round(time.Second))
		}

		waitStep := pollInterval
		if consecutiveErrs > 0 {
			shift := consecutiveErrs
			if shift > 4 {
				shift = 4
			}
			backoff := pollInterval << shift
			if backoff > bridgeSSEFallbackInterval {
				backoff = bridgeSSEFallbackInterval
			}
			if backoff > waitStep {
				waitStep = backoff
			}
		} else if strings.TrimSpace(lastText) != "" {
			// Poll faster while generating or settling to minimize latency right after completion.
			fastStep := 2 * time.Second
			if settleDelay > 0 && settleDelay/2 < fastStep {
				fastStep = settleDelay / 2
			}
			if fastStep < 10*time.Millisecond {
				fastStep = 10 * time.Millisecond
			}
			if fastStep < waitStep {
				waitStep = fastStep
			}
		} else if hints != nil && (sseAlive == nil || sseAlive.Load() || s.subscribeHints != nil) && waitStep < bridgeSSEFallbackInterval {
			waitStep = bridgeSSEFallbackInterval
		}

		timer := time.NewTimer(waitStep)
		select {
		case <-ctx.Done():
			timer.Stop()
			return "", ctx.Err()
		case _, ok := <-hints:
			timer.Stop()
			if !ok {
				// Fall back to the regular polling interval if the SSE connection drops.
				hints = nil
			} else {
				lastActivity = time.Now()
			}
		case <-timer.C:
		}
	}
}

func (s *BridgeServer) waitForJob(
	ctx context.Context,
	job *bridgeJob,
	policy waitPolicy,
	progressToken json.RawMessage,
	notify func(method string, params any),
) bridgeToolCallResult {
	select {
	case <-job.done:
		job.mu.Lock()
		res := job.finalResult
		job.mu.Unlock()
		return res
	default:
	}

	if policy.baseWait <= 0 {
		return job.snapshotRunning(time.Now())
	}

	job.mu.Lock()
	prevSnapKey := job.lastSnapshotKey
	job.mu.Unlock()

	var (
		progCh   <-chan progressUpdate
		lastSent time.Time
	)
	wantProgress := notify != nil && (len(progressToken) > 0 || s.infoLoggingEnabled())
	needWatch := wantProgress || policy.earlyMinWait > 0 || policy.idleMaxWait > policy.baseWait
	if needWatch {
		subID, ch := job.subscribeProgress()
		defer job.unsubscribeProgress(subID)
		progCh = ch
	}

	sendUpdate := func(upd progressUpdate) {
		if !wantProgress || strings.TrimSpace(upd.Message) == "" {
			return
		}
		now := time.Now()
		if !lastSent.IsZero() && now.Sub(lastSent) < bridgeProgressThrottle {
			return
		}
		lastSent = now
		if len(progressToken) > 0 {
			notify("notifications/progress", map[string]any{
				"progressToken": progressToken,
				"progress":      upd.Progress,
				"message":       upd.Message,
			})
		}
		if s.infoLoggingEnabled() {
			notify("notifications/message", map[string]any{
				"level":  "info",
				"logger": bridgeServerName,
				"data":   upd.Message,
			})
		}
	}

	baseTimer := time.NewTimer(policy.baseWait)
	defer baseTimer.Stop()

	var (
		earlyTimer   *time.Timer
		earlyCh      <-chan time.Time
		earlyReached bool
	)
	if policy.earlyMinWait > 0 && policy.earlyMinWait < policy.baseWait {
		earlyTimer = time.NewTimer(policy.earlyMinWait)
		defer earlyTimer.Stop()
		earlyCh = earlyTimer.C
	}

	var (
		idleExtTimer *time.Timer
		idleExtCh    <-chan time.Time
		inIdleExt    bool
	)
	defer func() {
		if idleExtTimer != nil {
			idleExtTimer.Stop()
		}
	}()

	hasBriefing := func() bool {
		job.mu.Lock()
		ok := job.hasBriefingLocked()
		job.mu.Unlock()
		return ok
	}
	briefingChanged := func() bool {
		job.mu.Lock()
		changed := job.briefingKeyLocked() != prevSnapKey
		job.mu.Unlock()
		return changed
	}

	for {
		select {
		case <-job.done:
			job.mu.Lock()
			res := job.finalResult
			job.mu.Unlock()
			return res
		case upd := <-progCh:
			sendUpdate(upd)
			if earlyReached && hasBriefing() {
				return job.snapshotRunning(time.Now())
			}
			if inIdleExt && briefingChanged() {
				return job.snapshotRunning(time.Now())
			}
		case <-earlyCh:
			earlyCh = nil
			earlyReached = true
			if hasBriefing() {
				return job.snapshotRunning(time.Now())
			}
		case <-baseTimer.C:
			if policy.idleMaxWait > policy.baseWait && !briefingChanged() {
				inIdleExt = true
				idleExtTimer = time.NewTimer(policy.idleMaxWait - policy.baseWait)
				idleExtCh = idleExtTimer.C
				continue
			}
			return job.snapshotRunning(time.Now())
		case <-idleExtCh:
			return job.snapshotRunning(time.Now())
		case <-ctx.Done():
			return job.snapshotRunning(time.Now())
		}
	}
}

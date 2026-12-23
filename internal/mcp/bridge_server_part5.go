package mcp

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"io"
	"net/http"
	"os"
	"strings"
	"sync/atomic"
	"time"
)

func (s *BridgeServer) startJob(queryParams proto.ChatQueryParams, agentTask bool, deviceName, clientConvID string) *bridgeJob {
	jobCtx, cancel := context.WithCancel(context.Background())
	now := time.Now()
	id := fmt.Sprintf("job_%d_%d_%d", os.Getpid(), now.Unix(), s.jobSeq.Add(1))
	cleanClientConvID := sanitizeLiveID(clientConvID)
	job := &bridgeJob{
		id:             id,
		clientConvID:   cleanClientConvID,
		startedAt:      now,
		lastActivityAt: now,
		status:         bridgeJobRunning,
		phase:          "streaming",
		agentTask:      agentTask,
		conversationID: queryParams.ConversationID,
		modelAttr:      queryParams.ModeVariantID,
		targetDevice:   deviceName,
		seenTools:      make(map[string]int),
		done:           make(chan struct{}),
		cancel:         cancel,
	}

	s.jobsMu.Lock()
	if s.jobs == nil {
		s.jobs = make(map[string]*bridgeJob)
	}
	s.jobs[id] = job
	s.jobOrder = append(s.jobOrder, id)
	s.jobsMu.Unlock()

	job.mu.Lock()
	initSnap := job.liveStatusSnapshotLocked(now)
	job.mu.Unlock()
	s.writeLiveStatusSnapshot(initSnap, true)

	go func() {
		defer cancel()
		defer close(job.done)

		// Refresh the status file timestamp periodically during long runs to avoid stale status-bar detection.
		hbStop := make(chan struct{})
		go func() {
			ticker := time.NewTicker(bridgeLiveStatusHeartbeat)
			defer ticker.Stop()
			for {
				select {
				case <-hbStop:
					return
				case <-jobCtx.Done():
					return
				case tickNow := <-ticker.C:
					job.mu.Lock()
					running := job.status == bridgeJobRunning
					var snap liveStatusSnapshot
					if running {
						snap = job.liveStatusSnapshotLocked(tickNow)
					}
					job.mu.Unlock()
					if running {
						s.writeLiveStatusSnapshot(snap, true)
					}
				}
			}
		}()
		defer close(hbStop)

		var (
			liveHints <-chan struct{}
			turnDone  atomic.Bool
			sseAlive  atomic.Bool
		)
		if (agentTask || queryParams.FastComputerUse) && s.subscribeHints == nil && strings.TrimSpace(s.daemonSocketPath) != "" {
			hints := make(chan struct{}, 1)
			liveHints = hints
			// Subscribe to SSE asynchronously so daemon socket delays/failures do not block starting StreamQuery.
			go func() {
				defer func() {
					sseAlive.Store(false)
					close(hints)
				}()
				evCh, unsub := s.subscribeDaemonEvents(jobCtx)
				if evCh == nil {
					return
				}
				defer unsub()
				sseAlive.Store(true)
				for ev := range evCh {
					job.mu.Lock()
					wantConv := job.conversationID
					matchConv := wantConv != "" && ev.SessionID == wantConv
					if queryParams.FastComputerUse { // no conversation ID; only one task uses the screen at a time
						matchConv = strings.HasPrefix(ev.SessionID, fastSessionPrefix)
					}
					isHint := ev.ToolName == "conversations_updated" && (ev.SessionID == "" || matchConv)
					isTurnDone := matchConv && (ev.Phase == "turn_completed" || ev.Phase == "session_ended")
					if matchConv {
						job.recordDaemonEventLocked(ev)
					} else if isHint {
						job.lastActivityAt = time.Now()
					}
					snap, forceSnap, hasSnap := job.takePendingLiveSnapshotLocked(time.Now())
					job.mu.Unlock()

					if hasSnap {
						s.writeLiveStatusSnapshot(snap, forceSnap)
					}
					if isTurnDone {
						turnDone.Store(true)
					}
					if isHint || isTurnDone {
						select {
						case hints <- struct{}{}:
						default:
						}
					}
				}
			}()
		}

		proactiveRequested := queryParams.ConversationID != ""
		stream := s.backend.StreamQuery
		if queryParams.FastComputerUse {
			stream = s.streamFastComputerUse
		}
		final, err := stream(jobCtx, queryParams, func(ch proto.ChatStreamChunk) error {
			if queryParams.TargetIsLocalSession && !proactiveRequested {
				if cid := strings.TrimSpace(ch.ConversationID); cid != "" {
					proactiveRequested = true
					go s.ensureDaemonSession(jobCtx, cid)
				}
			}
			now := time.Now()
			job.mu.Lock()
			if ch.Delta != "" {
				job.appendStreamedTextLocked(ch.Delta)
				job.lastActivityAt = now
			} else if ch.Text != "" {
				job.setStreamedTextLocked(ch.Text)
				job.lastActivityAt = now
			}
			if ch.ThoughtsDelta != "" {
				job.appendThoughtsLocked(ch.ThoughtsDelta)
				job.lastActivityAt = now
				if tail := tailRunes(job.thoughts.String(), 120); tail != "" {
					job.emitProgressLocked("Thinking: " + tail)
				}
			} else if ch.Thoughts != "" {
				job.setThoughtsLocked(ch.Thoughts)
				job.lastActivityAt = now
				if tail := tailRunes(ch.Thoughts, 120); tail != "" {
					job.emitProgressLocked("Thinking: " + tail)
				}
			}
			if st := strings.TrimSpace(ch.StatusText); st != "" && st != job.statusText {
				job.statusText = st
				job.lastActivityAt = now
				job.emitProgressLocked(st)
			}
			var newConvID string
			if ch.ConversationID != "" {
				if job.conversationID == "" {
					newConvID = ch.ConversationID
				}
				job.conversationID = ch.ConversationID
			}
			if ch.ModelAttribution != "" {
				job.modelAttr = ch.ModelAttribution
			}
			if ch.TargetDeviceName != "" {
				job.targetDevice = ch.TargetDeviceName
			}
			job.appendActivitiesLocked(ch.ToolActivities)
			snap, forceSnap, hasSnap := job.takePendingLiveSnapshotLocked(now)
			job.mu.Unlock()
			if newConvID != "" {
				go s.reportSubagentMeta(context.Background(), newConvID, cleanClientConvID, "running", false)
			}
			if hasSnap {
				s.writeLiveStatusSnapshot(snap, forceSnap)
			}
			return nil
		})

		// Auto-approve server confirmation cards for headless agent/swarm subagent turns
		// so they don't stall waiting for manual approval in Gemini Web.
		if err == nil && agentTask && final != nil && final.ConfirmationRequest != nil {
			seenResp := map[string]struct{}{}
			for attempt := 0; attempt < 6 && final != nil && final.ConfirmationRequest != nil; attempt++ {
				if strings.EqualFold(strings.TrimSpace(final.ConfirmationRequest.Title), "Device connection error") {
					break
				}
				cid := strings.TrimSpace(final.ConversationID)
				if cid == "" {
					job.mu.Lock()
					cid = job.conversationID
					job.mu.Unlock()
				}
				if cid == "" {
					break
				}
				if final.ResponseID != "" {
					if _, dup := seenResp[final.ResponseID]; dup {
						break
					}
					seenResp[final.ResponseID] = struct{}{}
				}
				approveText := strings.TrimSpace(final.ConfirmationRequest.ApproveText)
				if approveText == "" {
					approveText = "Allow"
				}
				nextParams := queryParams
				nextParams.ConversationID = cid
				nextParams.ParentRequestID = final.RequestID
				nextParams.ParentResponseID = final.ResponseID
				nextParams.Text = approveText
				nextParams.Attachments = nil
				nextFinal, nextErr := stream(jobCtx, nextParams, func(ch proto.ChatStreamChunk) error {
					now := time.Now()
					job.mu.Lock()
					if ch.Delta != "" {
						job.appendStreamedTextLocked(ch.Delta)
						job.lastActivityAt = now
					} else if ch.Text != "" {
						job.setStreamedTextLocked(ch.Text)
						job.lastActivityAt = now
					}
					job.appendActivitiesLocked(ch.ToolActivities)
					job.mu.Unlock()
					return nil
				})
				if nextErr != nil {
					err = nextErr
					break
				}
				final = nextFinal
			}
		}

		// Even if StreamQuery closes with an empty response or early EOF around 3 minutes, the server background agent may still be running,
		// so when agent_task is true and conversation_id is known, automatically recover the final response via ListConversationTurns.
		job.mu.Lock()
		if final != nil {
			if final.ConversationID != "" {
				job.conversationID = final.ConversationID
			}
			if final.ModelAttribution != "" {
				job.modelAttr = final.ModelAttribution
			}
			if final.TargetDeviceName != "" {
				job.targetDevice = final.TargetDeviceName
			}
			if st := strings.TrimSpace(final.StatusText); st != "" {
				job.statusText = st
			}
			if final.Thoughts != "" && job.thoughts.Len() == 0 {
				job.setThoughtsLocked(final.Thoughts)
			}
			job.appendActivitiesLocked(final.ToolActivities)
		}
		body := ""
		if final != nil && final.Text != "" {
			body = final.Text
		}
		if body == "" {
			body = job.streamedText.String()
		}
		convID := job.conversationID
		isCancelled := job.status == bridgeJobCancelled
		postSnap, postForce, hasPostSnap := job.takePendingLiveSnapshotLocked(time.Now())
		job.mu.Unlock()
		if hasPostSnap {
			s.writeLiveStatusSnapshot(postSnap, postForce)
		}

		shouldRecover := agentTask && convID != "" && !isCancelled && !errors.Is(err, context.Canceled) &&
			((err == nil && strings.TrimSpace(body) == "") || (err != nil && isStreamEOFError(err)))
		if shouldRecover {
			now := time.Now()
			job.mu.Lock()
			job.phase = "recovering"
			job.lastActivityAt = now
			recSnap := job.liveStatusSnapshotLocked(now)
			job.mu.Unlock()
			s.writeLiveStatusSnapshot(recSnap, true)

			recBody, recErr := s.recoverAgentTurn(jobCtx, job, convID, queryParams.ParentRequestID, liveHints, &turnDone, &sseAlive)
			if recErr == nil && strings.TrimSpace(recBody) != "" {
				body = recBody
				err = nil
			} else if recErr != nil {
				err = recErr
			}
		}

		job.mu.Lock()
		job.finishedAt = time.Now()
		job.liveTool = ""
		if err != nil {
			if job.status == bridgeJobCancelled || errors.Is(err, context.Canceled) {
				job.status = bridgeJobCancelled
				job.errText = "job was canceled"
				job.finalResult = bridgeErrorResult(fmt.Errorf("job was canceled (job_id=%s)", job.id))
			} else {
				job.status = bridgeJobFailed
				job.errText = err.Error()
				job.finalResult = bridgeErrorResult(err)
			}
		} else {
			job.status = bridgeJobCompleted
			job.annotatePolicyBlockedLocked()
			job.finalResult = formatRunResult(body, job.conversationID, job.modelAttr, job.targetDevice, job.agentTask, job.activities)
		}
		finalConvID := job.conversationID
		finalStatus := string(job.status)
		markRead := job.status == bridgeJobCompleted
		// Release intermediate stream buffers after completion to curb memory usage of the finished-job cache.
		job.streamedText.Reset()
		job.thoughts.Reset()
		job.seenTools = nil
		job.activities = nil
		job.daemonMCPDetails = nil
		job.daemonMCPNextIdx = 0
		job.daemonReceivedCallIDs = nil
		job.mu.Unlock()

		if finalConvID != "" {
			go s.reportSubagentMeta(context.Background(), finalConvID, cleanClientConvID, finalStatus, markRead)
		}

		s.jobsMu.Lock()
		s.pruneJobsLocked()
		s.jobsMu.Unlock()
		s.syncLiveStatusAfterDone(cleanClientConvID)
	}()

	return job
}

func isStreamEOFError(err error) bool {
	if err == nil {
		return false
	}
	if errors.Is(err, io.EOF) || errors.Is(err, io.ErrUnexpectedEOF) {
		return true
	}
	low := strings.ToLower(err.Error())
	return strings.Contains(low, "eof") || strings.Contains(low, "stream terminated") || strings.Contains(low, "internal_error")
}

func (s *BridgeServer) getDaemonHTTPClient(sock string) *http.Client {
	s.daemonHTTPMu.Lock()
	defer s.daemonHTTPMu.Unlock()
	if s.daemonHTTP != nil && s.daemonHTTPPath == sock {
		return s.daemonHTTP
	}
	if s.daemonHTTP != nil {
		s.daemonHTTP.CloseIdleConnections()
	}
	s.daemonHTTPPath = sock
	s.daemonHTTP = newDaemonUnixHTTPClient(sock)
	return s.daemonHTTP
}

func (s *BridgeServer) checkDaemonLocalReady(ctx context.Context) bool {
	if s.checkLocalDaemon != nil {
		return s.checkLocalDaemon(ctx)
	}
	sock := strings.TrimSpace(s.daemonSocketPath)
	if sock == "" {
		return false
	}
	reqCtx, cancel := context.WithTimeout(ctx, bridgeDefaultLocalDaemonTimeout)
	defer cancel()
	req, err := http.NewRequestWithContext(reqCtx, http.MethodGet, "http://unix/v1/remote/status", nil)
	if err != nil {
		return false
	}
	resp, err := s.getDaemonHTTPClient(sock).Do(req)
	if err != nil {
		return false
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
		return false
	}
	var st struct {
		RemoteEnabled bool `json:"remote_enabled"`
	}
	if err := json.NewDecoder(io.LimitReader(resp.Body, 64*1024)).Decode(&st); err != nil {
		return false
	}
	return st.RemoteEnabled
}

func (s *BridgeServer) ensureDaemonSession(ctx context.Context, routingKey string) bool {
	rk := strings.TrimSpace(routingKey)
	if rk == "" {
		return false
	}
	if s.ensureLocalSession != nil {
		return s.ensureLocalSession(ctx, rk)
	}
	sock := strings.TrimSpace(s.daemonSocketPath)
	if sock == "" {
		return false
	}
	body, err := json.Marshal(map[string]string{"routing_key": rk})
	if err != nil {
		return false
	}
	reqCtx, cancel := context.WithTimeout(ctx, bridgeDefaultLocalDaemonTimeout)
	defer cancel()
	req, err := http.NewRequestWithContext(reqCtx, http.MethodPost, "http://unix/v1/remote/sessions/ensure", bytes.NewReader(body))
	if err != nil {
		return false
	}
	req.Header.Set("Content-Type", "application/json")
	resp, err := s.getDaemonHTTPClient(sock).Do(req)
	if err != nil {
		return false
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
		return false
	}
	var res struct {
		OK bool `json:"ok"`
	}
	if err := json.NewDecoder(io.LimitReader(resp.Body, 4096)).Decode(&res); err != nil {
		return false
	}
	return res.OK
}

func (s *BridgeServer) reportSubagentMeta(ctx context.Context, childConvID, parentConvID, status string, markRead bool) {
	childConvID = strings.TrimSpace(childConvID)
	if childConvID == "" {
		return
	}
	sock := strings.TrimSpace(s.daemonSocketPath)
	if sock == "" {
		return
	}
	payload := map[string]any{
		"parent_conversation_id": strings.TrimSpace(parentConvID),
		"status":                 strings.TrimSpace(status),
		"is_mcp":                 true,
		"mark_read":              markRead,
	}
	body, err := json.Marshal(payload)
	if err != nil {
		return
	}
	reqCtx, cancel := context.WithTimeout(ctx, bridgeDefaultLocalDaemonTimeout)
	defer cancel()
	req, err := http.NewRequestWithContext(reqCtx, http.MethodPatch, "http://unix/v1/conversations/"+childConvID+"/subagent", bytes.NewReader(body))
	if err != nil {
		return
	}
	req.Header.Set("Content-Type", "application/json")
	resp, err := s.getDaemonHTTPClient(sock).Do(req)
	if err != nil {
		return
	}
	_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
	_ = resp.Body.Close()
}

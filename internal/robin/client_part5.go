package robin

import (
	"context"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/tools"
	"io"
	"net/http"
	"strings"
	"sync"
	"time"
)

func (c *Client) runSingleRemoteToolStream(ctx context.Context, sessionRoutingKey, routingToken string, hooks SessionHooks) streamResult {
	streamStartedAt := time.Now()
	hadHealthyActivity := false
	makeRes := func(outcome streamOutcome, hadToolCalls bool, grpcStatus string, gracefulEOF, fromHintRefresh bool, err error) streamResult {
		return streamResult{
			outcome:            outcome,
			hadHealthyActivity: hadHealthyActivity,
			hadToolCalls:       hadToolCalls,
			grpcStatus:         grpcStatus,
			gracefulEOF:        gracefulEOF,
			fromHintRefresh:    fromHintRefresh,
			duration:           time.Since(streamStartedAt),
			err:                err,
		}
	}

	token, err := c.getAccessToken(ctx)
	if err != nil {
		return makeRes(streamError, false, "", false, false, err)
	}

	pr, pw := io.Pipe()
	var writeMu sync.Mutex
	var closeWriteOnce sync.Once
	closeReqWrite := func() {
		closeWriteOnce.Do(func() {
			writeMu.Lock()
			_ = pw.Close()
			writeMu.Unlock()
		})
	}
	sendFrame := func(payload []byte) error {
		writeMu.Lock()
		defer writeMu.Unlock()
		_, err := pw.Write(FrameGRPC(payload))
		return err
	}

	grpcURL := c.remoteToolsURL()
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, grpcURL, pr)
	if err != nil {
		closeReqWrite()
		return makeRes(streamError, false, "", false, false, err)
	}
	req.Header.Set("Content-Type", "application/grpc")
	req.Header.Set("TE", "trailers")
	req.Header.Set("Authorization", "Bearer "+token)
	req.Header.Set("X-Ios-Bundle-Identifier", BundleID)
	req.Header.Set("Accept-Language", c.locale())
	req.Header.Set("User-Agent", "grpc-c++/1.62.0 grpc-objc/1.62.0")

	// Send the first message (RemoteToolConnectRequest) asynchronously right away
	errCh := make(chan error, 1)
	go func() {
		connMsg := proto.EncodeRemoteToolConnectRequest(
			c.buildMetadata(),
			sessionRoutingKey,
			strings.ToUpper(c.cfg.DeviceID),
			routingToken,
		)
		if werr := sendFrame(connMsg); werr != nil {
			errCh <- fmt.Errorf("failed to send RemoteToolConnectRequest: %w", werr)
		}
	}()

	resp, err := c.h2Client.Do(req)
	if err != nil {
		closeReqWrite()
		return makeRes(streamError, false, "", false, false, fmt.Errorf("failed to connect ExecuteRemoteTools stream: %w", err))
	}
	var closeBodyOnce sync.Once
	closeRespBody := func() {
		closeBodyOnce.Do(func() {
			_ = resp.Body.Close()
		})
	}
	// By LIFO order, request stream half-close (closeReqWrite) runs before response stream close (closeRespBody).
	defer closeRespBody()
	defer closeReqWrite()

	if resp.StatusCode == http.StatusUnauthorized {
		_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
		if c.authMgr != nil {
			_, _ = c.authMgr.ForceRefresh(ctx)
		}
		return makeRes(streamError, false, "16", false, false, fmt.Errorf("ExecuteRemoteTools HTTP 401 (retry after token refresh)"))
	}
	if resp.StatusCode != http.StatusOK {
		body, _ := readLimitedBody(resp.Body, maxHTTPResponseBodyBytes)
		return makeRes(streamError, false, "", false, false, fmt.Errorf("ExecuteRemoteTools HTTP %d: %s", resp.StatusCode, string(body)))
	}

	hadToolCalls := false

	// Matches macOS Gemini.app: 240s (4 min) proactive stream rollover watchdog.
	// However, defer closing during an active turn while tools are running or waiting for SessionComplete after tool calls.
	var stateMu sync.Mutex
	inToolExecution := false
	turnActive := false
	closingForRenew := false
	closedByHintRefresh := false
	rolloverDeferred := false
	var graceTimer *time.Timer
	var drainTimer *time.Timer

	stopTimers := func() {
		stateMu.Lock()
		if graceTimer != nil {
			graceTimer.Stop()
			graceTimer = nil
		}
		if drainTimer != nil {
			drainTimer.Stop()
			drainTimer = nil
		}
		stateMu.Unlock()
	}
	defer stopTimers()

	startDeferredGraceLocked := func() {
		if graceTimer != nil || closingForRenew {
			return
		}
		grace := c.streamActiveTurnRolloverGrace()
		graceTimer = time.AfterFunc(grace, func() {
			stateMu.Lock()
			if closingForRenew || inToolExecution || !rolloverDeferred {
				stateMu.Unlock()
				return
			}
			closingForRenew = true
			graceTimer = nil
			drainTimer = time.AfterFunc(c.streamGracefulCloseTimeout(), closeRespBody)
			stateMu.Unlock()
			fmt.Printf("[robin] Deferred rollover grace period (%v) exceeded -> gracefully closing and renewing stream (routing_key=%s)\n", grace, sessionRoutingKey)
			closeReqWrite()
		})
	}

	rolloverInterval := c.streamRolloverInterval()
	rolloverTimer := time.AfterFunc(rolloverInterval, func() {
		stateMu.Lock()
		if closingForRenew {
			stateMu.Unlock()
			return
		}
		if inToolExecution {
			rolloverDeferred = true
			stateMu.Unlock()
			fmt.Printf("[robin] 240s rollover deferred -> waiting for tool execution to finish (routing_key=%s)\n", sessionRoutingKey)
			return
		}
		if turnActive {
			rolloverDeferred = true
			startDeferredGraceLocked()
			stateMu.Unlock()
			fmt.Printf("[robin] 240s rollover deferred -> waiting for active turn completion (SessionComplete) (routing_key=%s)\n", sessionRoutingKey)
			return
		}
		closingForRenew = true
		drainTimer = time.AfterFunc(c.streamGracefulCloseTimeout(), closeRespBody)
		stateMu.Unlock()
		fmt.Printf("[robin] 240s proactive stream rollover watchdog triggered -> gracefully closing and renewing stream (routing_key=%s)\n", sessionRoutingKey)
		closeReqWrite()
	})
	defer rolloverTimer.Stop()

	streamDone := make(chan struct{})
	defer close(streamDone)
	if hooks.RefreshCh != nil {
		go func() {
			for {
				select {
				case <-streamDone:
					return
				case <-ctx.Done():
					return
				case <-hooks.RefreshCh:
					stateMu.Lock()
					if closingForRenew || inToolExecution || turnActive {
						stateMu.Unlock()
						continue
					}
					closingForRenew = true
					closedByHintRefresh = true
					if graceTimer != nil {
						graceTimer.Stop()
						graceTimer = nil
					}
					drainTimer = time.AfterFunc(c.streamGracefulCloseTimeout(), closeRespBody)
					stateMu.Unlock()
					rolloverTimer.Stop()
					fmt.Printf("[robin] Received idle stream refresh signal -> gracefully closing and renewing stream (routing_key=%s)\n", sessionRoutingKey)
					closeReqWrite()
					return
				}
			}
		}()
	}

	for {
		select {
		case werr := <-errCh:
			return makeRes(streamError, hadToolCalls, "", false, false, werr)
		default:
		}

		frameBytes, err := ReadGRPCFrame(resp.Body)
		stateMu.Lock()
		renewClosing := closingForRenew
		byHint := closedByHintRefresh
		stateMu.Unlock()
		if renewClosing {
			if err == io.EOF {
				return makeRes(streamRenewAcrossTurns, hadToolCalls, "0", true, byHint, nil)
			}
			if err != nil {
				return makeRes(streamRenewAcrossTurns, hadToolCalls, "0", false, byHint, nil)
			}
			// Client half-close was already sent; drain remaining frames until server EOF.
			continue
		}
		if err == io.EOF {
			grpcStatus := resp.Trailer.Get("Grpc-Status")
			if grpcStatus == "" {
				grpcStatus = resp.Header.Get("Grpc-Status")
			}
			grpcMsg := resp.Trailer.Get("Grpc-Message")
			if grpcMsg == "" {
				grpcMsg = resp.Header.Get("Grpc-Message")
			}
			if grpcStatus != "" && grpcStatus != "0" {
				if hadHealthyActivity && (grpcStatus == "1" || grpcStatus == "4" || grpcStatus == "13" || grpcStatus == "14") {
					// After a normal connection, renew on a new stream when an idle timeout or renewal close occurs.
					return makeRes(streamRenewAcrossTurns, hadToolCalls, grpcStatus, true, false, nil)
				}
				return makeRes(streamError, hadToolCalls, grpcStatus, true, false, fmt.Errorf("ExecuteRemoteTools stream ended (status=%s, msg=%s)", grpcStatus, grpcMsg))
			}
			if hadHealthyActivity {
				return makeRes(streamRenewAcrossTurns, hadToolCalls, "0", true, false, nil)
			}
			return makeRes(streamNoActiveSession, hadToolCalls, "0", true, false, nil)
		}
		if err != nil {
			return makeRes(streamError, hadToolCalls, "", false, false, fmt.Errorf("ExecuteRemoteTools frame read error: %w", err))
		}

		if isDebugWireEnabled() {
			fmt.Printf("[robin] ExecuteRemoteTools frame received (len=%d, hex=%x)\n", len(frameBytes), frameBytes)
		}

		ev, err := proto.DecodeExecuteRemoteToolsResponse(frameBytes)
		if err != nil {
			fmt.Printf("[robin] Response decode warning: %v\n", err)
			continue
		}

		if ev.ConnectAck {
			fmt.Printf("[robin] Remote session connect response (connected=%v, session_id=%s, local=%v)\n", ev.Connected, ev.SessionID, ev.IsLocalExecution)
			if !ev.Connected {
				return makeRes(streamNoActiveSession, hadToolCalls, "0", true, false, nil)
			}
			hadHealthyActivity = true
			if hooks.OnToolEvent != nil {
				sid := ev.SessionID
				if sid == "" {
					sid = sessionRoutingKey
				}
				hooks.OnToolEvent(ToolExecEvent{
					SessionID:     sid,
					ToolName:      "remote_session",
					Phase:         "session_connected",
					TimestampUnix: time.Now().Unix(),
				})
			}
		}

		if len(ev.FunctionCalls) > 0 {
			stateMu.Lock()
			if closingForRenew {
				byHint = closedByHintRefresh
				stateMu.Unlock()
				gracefulEOF := drainResponseUntilEOF(resp.Body, c.streamGracefulCloseTimeout(), closeRespBody)
				return makeRes(streamRenewAcrossTurns, hadToolCalls, "0", gracefulEOF, byHint, nil)
			}
			inToolExecution = true
			turnActive = true
			if graceTimer != nil {
				graceTimer.Stop()
				graceTimer = nil
			}
			stateMu.Unlock()

			hadHealthyActivity = true
			hadToolCalls = true
			if hooks.OnIdle != nil {
				hooks.OnIdle(false)
			}
			if hooks.OnToolCallStart != nil {
				hooks.OnToolCallStart()
			}

			results := make([]proto.FunctionResponseInput, len(ev.FunctionCalls))
			execOne := func(i int, fc proto.RemoteFunctionCall) proto.FunctionResponseInput {
				startedAt := time.Now()
				argsBrief := summarizeToolArgs(fc.Args)
				if isDebugWireEnabled() {
					fmt.Printf("[robin] Tool execution request: %s (id=%s, args=%v)\n", fc.Name, fc.ID, fc.Args)
				} else if argsBrief != "" {
					fmt.Printf("[robin] Tool execution request: %s (id=%s, brief=%s)\n", fc.Name, fc.ID, argsBrief)
				} else {
					fmt.Printf("[robin] Tool execution request: %s (id=%s)\n", fc.Name, fc.ID)
				}
				toolShort := strings.TrimPrefix(fc.Name, "client:")
				displayTool := tools.DisplayToolName(fc.Name, fc.Args)
				cmdStr := formatToolCommand(toolShort, fc.Args)
				detailStr := formatToolDetail(toolShort, fc.Args)
				viewedImgs := extractViewedImages(toolShort, fc.Args)
				if hooks.OnToolEvent != nil {
					hooks.OnToolEvent(ToolExecEvent{
						SessionID:     sessionRoutingKey,
						CallID:        fc.ID,
						ToolName:      displayTool,
						ArgsBrief:     argsBrief,
						Command:       cmdStr,
						Detail:        detailStr,
						Phase:         "started",
						TimestampUnix: startedAt.Unix(),
						ViewedImages:  viewedImgs,
					})
				}
				skipPost := i < len(ev.FunctionCalls)-1
				callCtx := ctx
				if acct, conv := tools.TaskScopeFromContext(callCtx); conv == "" && sessionRoutingKey != "" {
					callCtx = tools.WithTaskScope(callCtx, acct, sessionRoutingKey)
				}
				callResp := c.executor.ExecuteCall(callCtx, tools.CallRequest{
					ID:        fc.ID,
					Name:      fc.Name,
					Args:      fc.Args,
					SessionID: sessionRoutingKey,
				}, skipPost)
				errMsg := extractToolError(callResp.Response)
				if errMsg != "" {
					fmt.Printf("[robin] Tool execution error (%s): %s\n", fc.Name, errMsg)
				}
				if hooks.OnToolEvent != nil {
					failed := isToolResponseFailed(callResp.Response, errMsg)
					phase := "finished"
					if failed {
						phase = "error"
					}
					childConvID := ""
					if toolShort == "execute_mcp" || strings.HasPrefix(toolShort, "gemini_remote_") {
						childConvID = extractChildConversationID(callResp.Response)
					}
					hooks.OnToolEvent(ToolExecEvent{
						SessionID:           sessionRoutingKey,
						CallID:              fc.ID,
						ToolName:            displayTool,
						ArgsBrief:           argsBrief,
						Command:             cmdStr,
						Output:              formatToolOutput(callResp.Response, errMsg),
						Detail:              detailStr,
						Phase:               phase,
						Error:               errMsg,
						Failed:              failed,
						DurationMs:          time.Since(startedAt).Milliseconds(),
						TimestampUnix:       time.Now().Unix(),
						ChildConversationID: childConvID,
						ViewedImages:        viewedImgs,
						SearchResults:       extractSearchResults(toolShort, callResp.Response),
					})
				}
				var atts []proto.AttachmentInput
				for _, a := range callResp.Attachments {
					attName := a.Name
					if attName == "" {
						attName = fc.Name
					}
					atts = append(atts, proto.AttachmentInput{
						BlobID:     a.BlobID,
						FileType:   a.FileType,
						MimeType:   a.MimeType,
						FileSource: a.FileSource,
						Name:       attName,
					})
				}
				return proto.FunctionResponseInput{
					Name:        callResp.Name,
					ID:          callResp.ID,
					Response:    callResp.Response,
					Attachments: atts,
					UIState:     callResp.UIState,
				}
			}

			if canParallelizeToolBatch(ev.FunctionCalls) {
				sem := make(chan struct{}, 4)
				var batchWG sync.WaitGroup
				for i, fc := range ev.FunctionCalls {
					batchWG.Add(1)
					go func(idx int, call proto.RemoteFunctionCall) {
						defer batchWG.Done()
						sem <- struct{}{}
						defer func() { <-sem }()
						results[idx] = execOne(idx, call)
					}(i, fc)
				}
				batchWG.Wait()
			} else {
				for i, fc := range ev.FunctionCalls {
					results[i] = execOne(i, fc)
				}
			}

			resMsg := proto.EncodeRemoteToolResultRequest(c.buildMetadata(), results)
			if err := sendFrame(resMsg); err != nil {
				stateMu.Lock()
				inToolExecution = false
				stateMu.Unlock()
				if hooks.OnToolCallEnd != nil {
					hooks.OnToolCallEnd()
				}
				return makeRes(streamError, hadToolCalls, "", false, false, fmt.Errorf("failed to send tool execution result: %w", err))
			}
			fmt.Printf("[robin] Sent %d tool execution result(s)\n", len(results))

			stateMu.Lock()
			inToolExecution = false
			// Even if the 240s rollover is deferred, do not cut off immediately before SessionComplete arrives;
			// only arm the safety grace timer so it converges to a single renewal.
			if rolloverDeferred && turnActive {
				startDeferredGraceLocked()
			}
			stateMu.Unlock()
			if hooks.OnToolCallEnd != nil {
				hooks.OnToolCallEnd()
			}
		}

		if ev.SessionComplete {
			stateMu.Lock()
			turnActive = false
			rolloverDeferred = false
			if graceTimer != nil {
				graceTimer.Stop()
				graceTimer = nil
			}
			closingForRenew = true
			stateMu.Unlock()
			rolloverTimer.Stop()

			fmt.Printf("[robin] Turn tool execution complete (conversation_id=%s) -> gracefully closing and renewing stream\n", ev.ConversationID)
			if hooks.OnToolEvent != nil {
				sid := ev.ConversationID
				if sid == "" {
					sid = sessionRoutingKey
				}
				hooks.OnToolEvent(ToolExecEvent{
					SessionID:     sid,
					ToolName:      "remote_session",
					Phase:         "turn_completed",
					TimestampUnix: time.Now().Unix(),
				})
			}
			closeReqWrite()
			gracefulEOF := drainResponseUntilEOF(resp.Body, c.streamGracefulCloseTimeout(), closeRespBody)
			return makeRes(streamRenewAcrossTurns, hadToolCalls, "0", gracefulEOF, false, nil)
		}
	}
}

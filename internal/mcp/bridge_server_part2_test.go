package mcp

import (
	"context"
	"encoding/json"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"strings"
	"testing"
	"time"
)

func TestBridgeServerRecoversFromEarlyEmptyStreamEOF(t *testing.T) {
	calls := 0
	fb := &fakeBridgeBackend{
		streamFn: func(_ context.Context, _ proto.ChatQueryParams, onChunk func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
			if onChunk != nil {
				_ = onChunk(proto.ChatStreamChunk{
					Type:           "data",
					ConversationID: "c_eof",
					ToolActivities: []proto.RemoteToolActivity{{ID: "t1", Name: "view_file", Summary: "main.go"}},
				})
			}
			// Simulate StreamQuery terminating early with an empty response around 3 minutes.
			return &proto.ChatStreamChunk{Type: "done", Text: "", ConversationID: "c_eof"}, nil
		},
		turnsFn: func(_ context.Context, convID string) (*proto.ListConversationTurnsResult, error) {
			calls++
			if calls < 3 {
				return &proto.ListConversationTurnsResult{
					Turns: []proto.ConversationTurn{{ConversationID: convID, RequestID: "r_new", ModelText: ""}},
				}, nil
			}
			return &proto.ListConversationTurnsResult{
				Turns: []proto.ConversationTurn{{
					ConversationID:    convID,
					RequestID:         "r_new",
					ModelText:         "Final response auto-recovered after early EOF",
					ModelAttribution:  "4 Neon",
					CompletenessState: proto.CompletenessComplete,
				}},
			}, nil
		},
	}

	srv := NewBridgeServer(fb, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srv.daemonSocketPath = "" // verify polling fallback when daemon is not running
	srv.recoveryPollInterval = 10 * time.Millisecond
	srv.recoveryMaxWait = 2 * time.Second

	resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":30,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"long task","wait_seconds":2}}}`)
	if resp.Error != nil {
		t.Fatalf("run error: %+v", resp.Error)
	}
	text := resp.Result.(map[string]any)["content"].([]any)[0].(map[string]any)["text"].(string)
	if !strings.Contains(text, "Final response auto-recovered after early EOF") || !strings.Contains(text, "conversation_id=c_eof") {
		t.Fatalf("early EOF recovery failed: %q", text)
	}
	if calls < 3 {
		t.Fatalf("recovery polling was not called enough times: calls=%d", calls)
	}
}

func TestBridgeServerRecoverWakesImmediatelyOnPunctualHint(t *testing.T) {
	calls := 0
	hintCh := make(chan struct{}, 1)
	fb := &fakeBridgeBackend{
		streamFn: func(_ context.Context, _ proto.ChatQueryParams, _ func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
			return &proto.ChatStreamChunk{Type: "done", Text: "", ConversationID: "c_hint"}, nil
		},
		turnsFn: func(_ context.Context, convID string) (*proto.ListConversationTurnsResult, error) {
			calls++
			if calls == 1 {
				return &proto.ListConversationTurnsResult{
					Turns: []proto.ConversationTurn{{ConversationID: convID, RequestID: "r_hint", ModelText: ""}},
				}, nil
			}
			return &proto.ListConversationTurnsResult{
				Turns: []proto.ConversationTurn{{
					ConversationID:    convID,
					RequestID:         "r_hint",
					ModelText:         "Response recovered immediately via Punctual hint",
					ModelAttribution:  "4 Neon",
					CompletenessState: proto.CompletenessComplete,
				}},
			}, nil
		},
	}

	srv := NewBridgeServer(fb, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srv.recoveryPollInterval = 30 * time.Second
	srv.recoveryMaxWait = 2 * time.Second
	srv.subscribeHints = func(_ context.Context, _ string) (<-chan struct{}, func()) {
		return hintCh, func() {}
	}

	go func() {
		time.Sleep(25 * time.Millisecond)
		hintCh <- struct{}{}
	}()

	start := time.Now()
	resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":31,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"immediate hint recovery","wait_seconds":2}}}`)
	elapsed := time.Since(start)
	if resp.Error != nil {
		t.Fatalf("run error: %+v", resp.Error)
	}
	text := resp.Result.(map[string]any)["content"].([]any)[0].(map[string]any)["text"].(string)
	if !strings.Contains(text, "Response recovered immediately via Punctual hint") {
		t.Fatalf("hint recovery response mismatch: %q", text)
	}
	if elapsed > 1*time.Second {
		t.Fatalf("Punctual hint failed to wake immediately: elapsed=%v", elapsed)
	}
}

func TestBridgeServerRecoverWaitsForCompleteAndSettle(t *testing.T) {
	calls := 0
	fb := &fakeBridgeBackend{
		streamFn: func(_ context.Context, _ proto.ChatQueryParams, _ func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
			return &proto.ChatStreamChunk{Type: "done", Text: "", ConversationID: "c_partial"}, nil
		},
		turnsFn: func(_ context.Context, convID string) (*proto.ListConversationTurnsResult, error) {
			calls++
			switch calls {
			case 1:
				return &proto.ListConversationTurnsResult{
					Turns: []proto.ConversationTurn{{
						ConversationID:    convID,
						RequestID:         "r_p",
						ModelText:         "Generating first part...",
						CompletenessState: proto.CompletenessPartial,
					}},
				}, nil
			case 2:
				return &proto.ListConversationTurnsResult{
					Turns: []proto.ConversationTurn{{
						ConversationID: convID,
						RequestID:      "r_p",
						ModelText:      "Generating first part... middle",
					}},
				}, nil
			default:
				return &proto.ListConversationTurnsResult{
					Turns: []proto.ConversationTurn{{
						ConversationID: convID,
						RequestID:      "r_p",
						ModelText:      "Generating first part... middle and complete!",
					}},
				}, nil
			}
		},
	}

	srv := NewBridgeServer(fb, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srv.daemonSocketPath = ""
	srv.recoveryPollInterval = 15 * time.Millisecond
	srv.recoverySettleDelay = 30 * time.Millisecond
	srv.recoveryMaxWait = 2 * time.Second

	resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":32,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"long review","wait_seconds":2}}}`)
	if resp.Error != nil {
		t.Fatalf("run error: %+v", resp.Error)
	}
	text := resp.Result.(map[string]any)["content"].([]any)[0].(map[string]any)["text"].(string)
	if !strings.Contains(text, "and complete!") {
		t.Fatalf("incomplete text was returned early: %q (calls=%d)", text, calls)
	}
	if calls < 4 {
		t.Fatalf("returned early without settling re-poll: calls=%d", calls)
	}
}

func TestBridgeServerRecoverIdleTimeoutReturnsError(t *testing.T) {
	fb := &fakeBridgeBackend{
		streamFn: func(_ context.Context, _ proto.ChatQueryParams, _ func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
			return &proto.ChatStreamChunk{Type: "done", Text: "", ConversationID: "c_timeout"}, nil
		},
		turnsFn: func(_ context.Context, convID string) (*proto.ListConversationTurnsResult, error) {
			return &proto.ListConversationTurnsResult{
				Turns: []proto.ConversationTurn{{ConversationID: convID, RequestID: "r_t", ModelText: ""}},
			}, nil
		},
	}

	srv := NewBridgeServer(fb, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srv.daemonSocketPath = ""
	srv.recoveryPollInterval = 10 * time.Millisecond
	srv.recoveryIdleTimeout = 45 * time.Millisecond
	srv.recoveryMaxWait = 2 * time.Second

	resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":33,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"unresponsive task","wait_seconds":2}}}`)
	if resp.Error != nil {
		t.Fatalf("RPC-level error: %+v", resp.Error)
	}
	resMap := resp.Result.(map[string]any)
	if resMap["isError"] != true {
		t.Fatalf("idle timeout must return isError=true instead of normal completion: %#v", resMap)
	}
	text := resMap["content"].([]any)[0].(map[string]any)["text"].(string)
	if !strings.Contains(text, "timed out waiting") {
		t.Fatalf("timeout error message mismatch: %q", text)
	}
}

func TestBridgeServerProgressPayloadAndNotifications(t *testing.T) {
	release := make(chan struct{})
	fb := &fakeBridgeBackend{
		streamFn: func(ctx context.Context, _ proto.ChatQueryParams, onChunk func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
			time.Sleep(15 * time.Millisecond)
			if onChunk != nil {
				_ = onChunk(proto.ChatStreamChunk{
					Type:           "data",
					ConversationID: "c_prog",
					StatusText:     "Saving and committing changes",
					ThoughtsDelta:  "Should check whether tests pass first.",
					ToolActivities: []proto.RemoteToolActivity{
						{ID: "call_1", Name: "Running command", Explanation: "Building release binary and installing locally"},
					},
				})
			}
			select {
			case <-release:
				return &proto.ChatStreamChunk{Type: "done", Text: "Done", ConversationID: "c_prog"}, nil
			case <-ctx.Done():
				return nil, ctx.Err()
			}
		},
	}

	srv := NewBridgeServer(fb, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srv.daemonSocketPath = ""
	srv.defaultWait = 80 * time.Millisecond
	sess := startBridgeSession(t, srv)

	_ = sess.call(`{"jsonrpc":"2.0","id":40,"method":"logging/setLevel","params":{"level":"info"}}`)
	sess.sendRaw(`{"jsonrpc":"2.0","id":41,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"progress relay test"},"_meta":{"progressToken":"tok-41"}}}`)

	var gotProgress, gotLog bool
	var runResp bridgeRPCResponse
	var rawLog strings.Builder
	for {
		line := sess.readLine()
		rawLog.WriteString(line + "\n")
		var raw map[string]any
		if err := json.Unmarshal([]byte(line), &raw); err != nil {
			t.Fatalf("failed to parse line JSON (%q): %v", line, err)
		}
		if method, ok := raw["method"].(string); ok {
			switch method {
			case "notifications/progress":
				params := raw["params"].(map[string]any)
				if params["progressToken"] == "tok-41" && params["message"] != "" {
					gotProgress = true
				}
			case "notifications/message":
				params := raw["params"].(map[string]any)
				if params["level"] == "info" && params["data"] != "" {
					gotLog = true
				}
			}
			continue
		}
		var resp bridgeRPCResponse
		_ = json.Unmarshal([]byte(line), &resp)
		if string(resp.ID) == "41" {
			runResp = resp
			break
		}
	}
	close(release)
	sess.close()

	if !gotProgress {
		t.Fatalf("notifications/progress notification was not sent: %s", rawLog.String())
	}
	if !gotLog {
		t.Fatalf("notifications/message log notification was not sent: %s", rawLog.String())
	}
	runText := runResp.Result.(map[string]any)["content"].([]any)[0].(map[string]any)["text"].(string)
	var payload map[string]any
	if err := json.Unmarshal([]byte(runText), &payload); err != nil {
		t.Fatalf("failed to parse running JSON: %v", err)
	}
	if payload["status_text"] != "Saving and committing changes" {
		t.Fatalf("status_text missing/mismatch: %#v", payload)
	}
	if !strings.Contains(payload["thoughts_tail"].(string), "whether tests pass") {
		t.Fatalf("thoughts_tail missing/mismatch: %#v", payload)
	}
	recent := payload["recent_tools"].([]any)
	if len(recent) == 0 || !strings.Contains(recent[0].(string), "Building release binary and installing locally") {
		t.Fatalf("recent_tools does not include Explanation: %#v", recent)
	}
}

func TestBridgeJobEnrichesRunningMCPToolsAndPreservesLastTool(t *testing.T) {
	now := time.Now()
	job := &bridgeJob{
		id:             "job_mcp",
		startedAt:      now.Add(-25 * time.Second),
		lastActivityAt: now.Add(-5 * time.Second),
		status:         bridgeJobRunning,
		phase:          "streaming",
		agentTask:      true,
		conversationID: "c_mcp",
		seenTools:      make(map[string]int),
	}

	job.mu.Lock()
	job.recordDaemonEventLocked(daemonToolEvent{
		SessionID: "c_mcp",
		ToolName:  "execute_mcp",
		ArgsBrief: "git/git_status",
		Phase:     "started",
	})
	job.recordDaemonEventLocked(daemonToolEvent{
		SessionID: "c_mcp",
		ToolName:  "execute_mcp",
		ArgsBrief: "git/git_status",
		Phase:     "finished",
	})
	job.recordDaemonEventLocked(daemonToolEvent{
		SessionID: "c_mcp",
		ToolName:  "execute_mcp",
		ArgsBrief: "git/git_show",
		Phase:     "started",
	})
	job.recordDaemonEventLocked(daemonToolEvent{
		SessionID: "c_mcp",
		ToolName:  "execute_mcp",
		ArgsBrief: "git/git_show",
		Phase:     "finished",
	})
	job.appendActivitiesLocked([]proto.RemoteToolActivity{
		{ID: "a1", Name: "Running MCP tool"},
		{ID: "a2", Name: "Running MCP tool"},
	})
	job.mu.Unlock()

	snap := job.snapshotRunning(now)
	var payload map[string]any
	if err := json.Unmarshal([]byte(snap.Content[0].Text), &payload); err != nil {
		t.Fatalf("failed to parse snapshot JSON: %v", err)
	}
	if _, hasLive := payload["live_tool"]; hasLive {
		t.Fatalf("live_tool must be empty after completion: %#v", payload)
	}
	if payload["last_tool"] != "execute_mcp: git/git_show" {
		t.Fatalf("failed to preserve last_tool: %#v", payload["last_tool"])
	}
	recent := payload["recent_tools"].([]any)
	if len(recent) != 2 || recent[0] != "Running MCP tool(git/git_status)" || recent[1] != "Running MCP tool(git/git_show)" {
		t.Fatalf("failed to enrich Running MCP tool details: %#v", recent)
	}
}

func TestBridgeJobProgressEmitSeqMonotonicallyIncreases(t *testing.T) {
	job := &bridgeJob{
		id:        "job_seq",
		status:    bridgeJobRunning,
		seenTools: make(map[string]int),
	}
	subID, ch := job.subscribeProgress()
	defer job.unsubscribeProgress(subID)

	job.mu.Lock()
	job.emitProgressLocked("Step 1: searching files")
	job.mu.Unlock()
	u1 := <-ch

	job.mu.Lock()
	job.emitProgressLocked("Step 2: summarizing results")
	job.mu.Unlock()
	u2 := <-ch

	if u1.Progress != 1 || u2.Progress != 2 || u2.Progress <= u1.Progress {
		t.Fatalf("progress value must increase monotonically: u1=%+v u2=%+v", u1, u2)
	}
}

func TestBridgeServerAdaptiveRunEarlyReturn(t *testing.T) {
	release := make(chan struct{})
	fb := &fakeBridgeBackend{
		streamFn: func(ctx context.Context, _ proto.ChatQueryParams, onChunk func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
			time.Sleep(15 * time.Millisecond)
			if onChunk != nil {
				_ = onChunk(proto.ChatStreamChunk{
					Type:           "data",
					ConversationID: "c_early",
					StatusText:     "Checking remote repository log",
				})
			}
			select {
			case <-release:
				return &proto.ChatStreamChunk{Type: "done", Text: "Done", ConversationID: "c_early"}, nil
			case <-ctx.Done():
				return nil, ctx.Err()
			}
		},
	}

	srv := NewBridgeServer(fb, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srv.daemonSocketPath = ""
	srv.defaultRunWait = 350 * time.Millisecond
	srv.runEarlyMinWait = 40 * time.Millisecond

	start := time.Now()
	resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":50,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"early briefing test"}}}`)
	elapsed := time.Since(start)
	close(release)

	if resp.Error != nil {
		t.Fatalf("run error: %+v", resp.Error)
	}
	if elapsed >= 250*time.Millisecond {
		t.Fatalf("did not return early after initial briefing arrived: elapsed=%v", elapsed)
	}
	text := resp.Result.(map[string]any)["content"].([]any)[0].(map[string]any)["text"].(string)
	if !strings.Contains(text, "Checking remote repository log") {
		t.Fatalf("missing status_text in early-return payload: %s", text)
	}
}

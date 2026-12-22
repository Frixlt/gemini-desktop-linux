package mcp

import (
	"context"
	"errors"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func newWorkdirTestServer(t *testing.T, root string, getwd func() (string, error)) (*BridgeServer, *fakeBridgeBackend) {
	t.Helper()
	fb := &fakeBridgeBackend{
		status:      &proto.UserStatusResult{},
		streamFinal: &proto.ChatStreamChunk{Type: "done", Text: "ok", ConversationID: "c_wd"},
	}
	cfg := &config.Config{DeviceID: "dev-local", DeviceName: "linux-box", ConnectedFolders: []string{root}}
	srv := NewBridgeServer(fb, func() (*config.Config, error) { return cfg, nil })
	srv.getwd = getwd
	return srv, fb
}

func TestBridgeServerRunInjectsWorkingDirectory(t *testing.T) {
	root := t.TempDir()
	proj := filepath.Join(root, "proj")
	if err := os.MkdirAll(proj, 0o755); err != nil {
		t.Fatal(err)
	}
	resolvedProj, _ := filepath.EvalSymlinks(proj)
	noWd := func() (string, error) { return "", errors.New("no cwd") }

	t.Run("explicit argument", func(t *testing.T) {
		srv, fb := newWorkdirTestServer(t, root, noWd)
		resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"build it","working_directory":"`+proj+`"}}}`)
		if resp.Error != nil {
			t.Fatalf("error: %+v", resp.Error)
		}
		if !strings.Contains(fb.lastParams.Text, proj) || !strings.HasPrefix(fb.lastParams.Text, "build it") {
			t.Fatalf("missing working directory context: %q", fb.lastParams.Text)
		}
	})

	t.Run("explicit outside connected folders is rejected", func(t *testing.T) {
		srv, fb := newWorkdirTestServer(t, root, noWd)
		resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"x","working_directory":"/etc"}}}`)
		res := resp.Result.(map[string]any)
		if res["isError"] != true {
			t.Fatalf("path outside connected folders should be rejected: %+v", res)
		}
		if fb.lastParams.Text != "" {
			t.Fatal("rejected request should not have been sent")
		}
	})

	t.Run("falls back to process cwd", func(t *testing.T) {
		srv, fb := newWorkdirTestServer(t, root, func() (string, error) { return proj, nil })
		runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"hi"}}}`)
		if !strings.Contains(fb.lastParams.Text, resolvedProj) && !strings.Contains(fb.lastParams.Text, proj) {
			t.Fatalf("missing cwd fallback: %q", fb.lastParams.Text)
		}
	})

	t.Run("cwd at connected root or outside is skipped", func(t *testing.T) {
		for _, wd := range []string{root, "/"} {
			srv, fb := newWorkdirTestServer(t, root, func() (string, error) { return wd, nil })
			runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"hi"}}}`)
			if fb.lastParams.Text != "hi" {
				t.Fatalf("context must not be attached for wd=%s: %q", wd, fb.lastParams.Text)
			}
		}
	})

	t.Run("other device or non-agent is untouched", func(t *testing.T) {
		for _, extra := range []string{`"device_id":"dev-other"`, `"agent_task":false`} {
			srv, fb := newWorkdirTestServer(t, root, noWd)
			runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"hi","working_directory":"`+proj+`",`+extra+`}}}`)
			if fb.lastParams.Text != "hi" {
				t.Fatalf("context must not be attached for %s: %q", extra, fb.lastParams.Text)
			}
		}
	})
}

func TestBridgePolicyBlockedReportingAndAnnotation(t *testing.T) {
	// 1) formatRunResult must include the policy-blocked list and cause/resolution guidance.
	res := formatRunResult(
		"Attempted the task, but some file edits were not applied.",
		"c_pb",
		"gemini-2.5-pro",
		"linux-box",
		true,
		[]proto.RemoteToolActivity{
			{ID: "t1", Name: "view_file", Namespace: "client", ToolName: "view_file", Summary: "main.go"},
			{ID: "t2", Name: "write_to_file", Namespace: "client", ToolName: "write_to_file", Summary: "main.go", PolicyBlocked: true},
		},
	)
	if len(res.Content) == 0 {
		t.Fatal("result body is empty")
	}
	text := res.Content[0].Text
	if !strings.Contains(text, "Server policy block detected") || !strings.Contains(text, "write_to_file(main.go)") {
		t.Fatalf("blocked tool list missing from result: %s", text)
	}
	if !strings.Contains(text, "Blocked by Google server policy before reaching this PC") {
		t.Fatalf("cause/resolution guidance missing from result: %s", text)
	}

	// 2) In-progress briefing (snapshotRunning) must also include policy block info.
	job := &bridgeJob{
		id:        "job_pb",
		status:    bridgeJobRunning,
		phase:     "streaming",
		startedAt: time.Now(),
	}
	job.recordDaemonEventLocked(daemonToolEvent{SessionID: "c_pb", Phase: "session_connected"})
	job.recordDaemonEventLocked(daemonToolEvent{SessionID: "c_pb", CallID: "t1", ToolName: "view_file", Phase: "started"})
	job.appendActivitiesLocked([]proto.RemoteToolActivity{
		{ID: "t1", Name: "view_file", Namespace: "client", ToolName: "view_file"},
		{ID: "t2", Name: "write_to_file", Namespace: "client", ToolName: "write_to_file"},
		{ID: "t3", Name: "Google Search", Namespace: "google", ToolName: "search"},
	})
	job.annotatePolicyBlockedLocked()

	if job.activities[0].PolicyBlocked {
		t.Fatal("received t1 was falsely flagged as policy blocked")
	}
	if !job.activities[1].PolicyBlocked {
		t.Fatal("unreceived client tool t2 should be marked PolicyBlocked=true")
	}
	if job.activities[2].PolicyBlocked {
		t.Fatal("server tool t3 was falsely flagged as policy blocked")
	}

	brief := job.snapshotRunning(time.Now())
	if len(brief.Content) == 0 || !strings.Contains(brief.Content[0].Text, "policy_blocked_tools") || !strings.Contains(brief.Content[0].Text, "policy_blocked_notice") {
		t.Fatalf("policy block fields missing from progress briefing: %+v", brief.Content)
	}
}

func TestBridgeServerRunPrefetchesMetadataInParallel(t *testing.T) {
	const rpcDelay = 80 * time.Millisecond
	fb := &fakeBridgeBackend{
		statusFn: func(_ context.Context) (*proto.UserStatusResult, error) {
			time.Sleep(rpcDelay)
			return &proto.UserStatusResult{
				Models: []proto.BardModeOption{
					{ID: "m-pro", TitleForPicker: "Pro", ModeCategory: 5, SupportsThinking: true},
				},
			}, nil
		},
		turnsFn: func(_ context.Context, _ string) (*proto.ListConversationTurnsResult, error) {
			time.Sleep(rpcDelay)
			return &proto.ListConversationTurnsResult{
				Turns: []proto.ConversationTurn{
					{RequestID: "req_prev", ResponseID: "resp_prev"},
				},
			}, nil
		},
		devicesFn: func(_ context.Context) ([]proto.RegisteredDeviceSummary, error) {
			time.Sleep(rpcDelay)
			return []proto.RegisteredDeviceSummary{
				{
					DeviceID:       "dev-1",
					DeviceName:     "dev-box",
					DeliveryToken:  "tok-delivery",
					RawDesktopInfo: []byte{0x0a, 0x03, 'b', 'o', 'x'},
				},
			}, nil
		},
		streamFinal: &proto.ChatStreamChunk{
			Type:           "done",
			Text:           "ok",
			ConversationID: "c_par",
		},
	}

	cfg := &config.Config{
		DeviceID:   "dev-1",
		DeviceName: "dev-box",
		MCPBridge: config.MCPBridgeConfig{
			DefaultModel:         "Pro",
			DefaultThinkingLevel: "medium",
		},
	}
	srv := NewBridgeServer(fb, func() (*config.Config, error) { return cfg, nil })
	srv.daemonSocketPath = ""

	start := time.Now()
	resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":99,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"parallel prefetch test","conversation_id":"c_par"}}}`)
	elapsed := time.Since(start)
	if resp.Error != nil {
		t.Fatalf("run error: %+v", resp.Error)
	}
	if elapsed >= 210*time.Millisecond {
		t.Fatalf("3 prefetch RPCs ran serially instead of in parallel: elapsed=%v", elapsed)
	}
	if fb.lastParams.ModeVariantID != "m-pro" || fb.lastParams.ParentRequestID != "req_prev" ||
		fb.lastParams.TargetDeliveryToken != "tok-delivery" || len(fb.lastParams.TargetDesktopInfoRaw) == 0 {
		t.Fatalf("parallel prefetch results were not applied to StreamQuery params: %+v", fb.lastParams)
	}
}

func TestBridgeServerLocalSessionProactiveAndFallback(t *testing.T) {
	t.Run("enables TargetIsLocalSession and pre-connects when local daemon is ready for existing conversation", func(t *testing.T) {
		fb := &fakeBridgeBackend{
			devices: []proto.RegisteredDeviceSummary{{
				DeviceID:       "dev-local",
				DeviceName:     "linux-box",
				DeliveryToken:  "tok-remote",
				RawDesktopInfo: []byte{0x0a, 0x03, 'b', 'o', 'x'},
			}},
			streamFinal: &proto.ChatStreamChunk{Type: "done", Text: "ok", ConversationID: "c_existing"},
		}
		cfg := &config.Config{DeviceID: "dev-local", DeviceName: "linux-box"}
		srv := NewBridgeServer(fb, func() (*config.Config, error) { return cfg, nil })
		srv.daemonSocketPath = ""

		var ensured []string
		srv.ensureLocalSession = func(_ context.Context, routingKey string) bool {
			ensured = append(ensured, routingKey)
			return true
		}

		resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":101,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"test","conversation_id":"c_existing"}}}`)
		if resp.Error != nil {
			t.Fatalf("run error: %+v", resp.Error)
		}
		if !fb.lastParams.TargetIsLocalSession {
			t.Fatal("TargetIsLocalSession was not set to true")
		}
		if fb.lastParams.TargetDeliveryToken != "" {
			t.Fatalf("TargetDeliveryToken must be empty in local session mode: %q", fb.lastParams.TargetDeliveryToken)
		}
		if len(ensured) != 1 || ensured[0] != "c_existing" {
			t.Fatalf("pre-connected session call mismatch for existing conversation: %+v", ensured)
		}
	})

	t.Run("starts pre-connected session immediately upon receiving identifiers in new local conversation", func(t *testing.T) {
		ensuredCh := make(chan string, 1)
		fb := &fakeBridgeBackend{
			devices: []proto.RegisteredDeviceSummary{{
				DeviceID:       "dev-local",
				DeviceName:     "linux-box",
				DeliveryToken:  "tok-remote",
				RawDesktopInfo: []byte{0x0a, 0x03, 'b', 'o', 'x'},
			}},
			streamChunks: []proto.ChatStreamChunk{
				{Type: "identifiers", ConversationID: "c_new_local"},
				{Type: "data", Delta: "Done", ConversationID: "c_new_local"},
			},
			streamFinal: &proto.ChatStreamChunk{Type: "done", Text: "Done", ConversationID: "c_new_local"},
		}
		cfg := &config.Config{DeviceID: "dev-local", DeviceName: "linux-box"}
		srv := NewBridgeServer(fb, func() (*config.Config, error) { return cfg, nil })
		srv.daemonSocketPath = ""
		srv.checkLocalDaemon = func(_ context.Context) bool { return true }
		srv.ensureLocalSession = func(_ context.Context, routingKey string) bool {
			select {
			case ensuredCh <- routingKey:
			default:
			}
			return true
		}

		resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":102,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"new conversation"}}}`)
		if resp.Error != nil {
			t.Fatalf("run error: %+v", resp.Error)
		}
		if !fb.lastParams.TargetIsLocalSession || fb.lastParams.TargetDeliveryToken != "" {
			t.Fatalf("new local conversation session params mismatch: %+v", fb.lastParams)
		}
		select {
		case got := <-ensuredCh:
			if got != "c_new_local" {
				t.Fatalf("pre-connected session key mismatch: got=%q", got)
			}
		case <-time.After(time.Second):
			t.Fatal("pre-connected session call did not fire after receiving identifiers")
		}
	})

	t.Run("falls back to remote mode with delivery_token when daemon is unresponsive", func(t *testing.T) {
		fb := &fakeBridgeBackend{
			devices: []proto.RegisteredDeviceSummary{{
				DeviceID:       "dev-local",
				DeviceName:     "linux-box",
				DeliveryToken:  "tok-remote",
				RawDesktopInfo: []byte{0x0a, 0x03, 'b', 'o', 'x'},
			}},
			streamFinal: &proto.ChatStreamChunk{Type: "done", Text: "ok", ConversationID: "c_fb"},
		}
		cfg := &config.Config{DeviceID: "dev-local", DeviceName: "linux-box"}
		srv := NewBridgeServer(fb, func() (*config.Config, error) { return cfg, nil })
		srv.daemonSocketPath = ""
		srv.checkLocalDaemon = func(_ context.Context) bool { return false }

		resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":103,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"fallback test"}}}`)
		if resp.Error != nil {
			t.Fatalf("run error: %+v", resp.Error)
		}
		if fb.lastParams.TargetIsLocalSession {
			t.Fatal("must fall back to TargetIsLocalSession=false when daemon is unresponsive")
		}
		if fb.lastParams.TargetDeliveryToken != "tok-remote" {
			t.Fatalf("TargetDeliveryToken must be kept on fallback: %q", fb.lastParams.TargetDeliveryToken)
		}
	})

	t.Run("keeps remote mode when GEMINI_DISABLE_LOCAL_SESSION=1 is set", func(t *testing.T) {
		t.Setenv("GEMINI_DISABLE_LOCAL_SESSION", "1")
		fb := &fakeBridgeBackend{
			devices: []proto.RegisteredDeviceSummary{{
				DeviceID:       "dev-local",
				DeviceName:     "linux-box",
				DeliveryToken:  "tok-remote",
				RawDesktopInfo: []byte{0x0a, 0x03, 'b', 'o', 'x'},
			}},
			streamFinal: &proto.ChatStreamChunk{Type: "done", Text: "ok", ConversationID: "c_off"},
		}
		cfg := &config.Config{DeviceID: "dev-local", DeviceName: "linux-box"}
		srv := NewBridgeServer(fb, func() (*config.Config, error) { return cfg, nil })
		srv.daemonSocketPath = ""
		srv.checkLocalDaemon = func(_ context.Context) bool { return true }

		resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":104,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"killswitch test"}}}`)
		if resp.Error != nil {
			t.Fatalf("run error: %+v", resp.Error)
		}
		if fb.lastParams.TargetIsLocalSession || fb.lastParams.TargetDeliveryToken != "tok-remote" {
			t.Fatalf("killswitch did not take effect: %+v", fb.lastParams)
		}
	})
}

func TestBridgeJobMCPEnrichmentNoDriftAndEmptyIDNoCollision(t *testing.T) {
	job := &bridgeJob{
		id:        "job_mcp_fix",
		status:    bridgeJobRunning,
		phase:     "streaming",
		startedAt: time.Now(),
	}

	job.mu.Lock()
	job.recordDaemonEventLocked(daemonToolEvent{
		SessionID: "c_fix",
		ToolName:  "execute_mcp",
		ArgsBrief: "git/git_status",
		Phase:     "started",
	})
	job.recordDaemonEventLocked(daemonToolEvent{
		SessionID: "c_fix",
		ToolName:  "execute_mcp",
		ArgsBrief: "git/git_diff",
		Phase:     "started",
	})
	// First item already has an upstream Summary (must NOT consume daemonMCPDetails[0]).
	// Next two have empty IDs and empty Summary/Explanation (must NOT collide in seenTools).
	job.appendActivitiesLocked([]proto.RemoteToolActivity{
		{ID: "a_upstream", Name: "Running MCP tool", Summary: "upstream/info"},
		{Name: "Running MCP tool"},
		{Name: "Running MCP tool"},
	})
	job.mu.Unlock()

	if len(job.activities) != 3 {
		t.Fatalf("expected 3 activities without empty-ID collapse, got %d: %+v", len(job.activities), job.activities)
	}
	if job.activities[0].Summary != "upstream/info" {
		t.Fatalf("expected upstream summary preserved, got %q", job.activities[0].Summary)
	}
	if job.activities[1].Summary != "git/git_status" {
		t.Fatalf("expected activities[1] enriched with git/git_status, got %q", job.activities[1].Summary)
	}
	if job.activities[2].Summary != "git/git_diff" {
		t.Fatalf("expected activities[2] enriched with git/git_diff, got %q", job.activities[2].Summary)
	}

	// Incremental detail arrival must enrich only the newly added empty entry.
	job.mu.Lock()
	job.recordDaemonEventLocked(daemonToolEvent{
		SessionID: "c_fix",
		ToolName:  "execute_mcp",
		ArgsBrief: "git/git_log",
		Phase:     "started",
	})
	job.appendActivitiesLocked([]proto.RemoteToolActivity{
		{Name: "Running MCP tool"},
	})
	job.mu.Unlock()

	if len(job.activities) != 4 {
		t.Fatalf("expected 4 activities after incremental append, got %d", len(job.activities))
	}
	if job.activities[3].Summary != "git/git_log" {
		t.Fatalf("expected activities[3] enriched with git/git_log, got %q", job.activities[3].Summary)
	}
}

package mcp

import (
	"bufio"
	"context"
	"encoding/json"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"io"
	"strings"
	"testing"
	"time"
)

type fakeBridgeBackend struct {
	status       *proto.UserStatusResult
	statusFn     func(ctx context.Context) (*proto.UserStatusResult, error)
	usage        *proto.UsageInfo
	devices      []proto.RegisteredDeviceSummary
	devicesFn    func(ctx context.Context) ([]proto.RegisteredDeviceSummary, error)
	turns        *proto.ListConversationTurnsResult
	turnsFn      func(ctx context.Context, conversationID string) (*proto.ListConversationTurnsResult, error)
	lastParams   proto.ChatQueryParams
	streamChunks []proto.ChatStreamChunk
	streamFinal  *proto.ChatStreamChunk
	streamFn     func(ctx context.Context, params proto.ChatQueryParams, onChunk func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error)
}

func (f *fakeBridgeBackend) GetUserStatus(ctx context.Context) (*proto.UserStatusResult, error) {
	if f.statusFn != nil {
		return f.statusFn(ctx)
	}
	return f.status, nil
}

func (f *fakeBridgeBackend) GetUsageInfo(_ context.Context) (*proto.UsageInfo, error) {
	return f.usage, nil
}

func (f *fakeBridgeBackend) ListDevices(ctx context.Context) ([]proto.RegisteredDeviceSummary, error) {
	if f.devicesFn != nil {
		return f.devicesFn(ctx)
	}
	return f.devices, nil
}

func (f *fakeBridgeBackend) ListConversationTurns(ctx context.Context, convID string, _ int32, _ string) (*proto.ListConversationTurnsResult, error) {
	if f.turnsFn != nil {
		return f.turnsFn(ctx, convID)
	}
	return f.turns, nil
}

func (f *fakeBridgeBackend) StreamQuery(ctx context.Context, params proto.ChatQueryParams, onChunk func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
	f.lastParams = params
	if f.streamFn != nil {
		return f.streamFn(ctx, params, onChunk)
	}
	for _, ch := range f.streamChunks {
		if onChunk != nil {
			if err := onChunk(ch); err != nil {
				return nil, err
			}
		}
	}
	return f.streamFinal, nil
}

type bridgeTestSession struct {
	t      *testing.T
	inW    *io.PipeWriter
	outSc  *bufio.Scanner
	done   chan error
	closed bool
}

func startBridgeSession(t *testing.T, srv *BridgeServer) *bridgeTestSession {
	t.Helper()
	inR, inW := io.Pipe()
	outR, outW := io.Pipe()
	done := make(chan error, 1)
	go func() {
		err := srv.ServeStdio(context.Background(), inR, outW)
		_ = outW.Close()
		done <- err
	}()
	sc := bufio.NewScanner(outR)
	sc.Buffer(make([]byte, 64*1024), 8<<20)
	sess := &bridgeTestSession{
		t:     t,
		inW:   inW,
		outSc: sc,
		done:  done,
	}
	t.Cleanup(func() {
		sess.close()
	})
	return sess
}

func (s *bridgeTestSession) sendRaw(line string) {
	s.t.Helper()
	if _, err := io.WriteString(s.inW, line+"\n"); err != nil {
		s.t.Fatalf("failed to send request: %v", err)
	}
}

func (s *bridgeTestSession) readLine() string {
	s.t.Helper()
	if !s.outSc.Scan() {
		s.t.Fatalf("failed to read response line: err=%v", s.outSc.Err())
	}
	return s.outSc.Text()
}

func (s *bridgeTestSession) call(req string) bridgeRPCResponse {
	s.t.Helper()
	s.sendRaw(req)
	for {
		line := s.readLine()
		var raw map[string]any
		if err := json.Unmarshal([]byte(line), &raw); err != nil {
			s.t.Fatalf("failed to parse response JSON (%q): %v", line, err)
		}
		if _, isNotify := raw["method"]; isNotify {
			continue
		}
		var resp bridgeRPCResponse
		if err := json.Unmarshal([]byte(line), &resp); err != nil {
			s.t.Fatalf("failed to parse response structure (%q): %v", line, err)
		}
		return resp
	}
}

func (s *bridgeTestSession) close() {
	if s.closed {
		return
	}
	s.closed = true
	_ = s.inW.Close()
	<-s.done
}

func runBridgeRPC(t *testing.T, srv *BridgeServer, req string) bridgeRPCResponse {
	t.Helper()
	sess := startBridgeSession(t, srv)
	resp := sess.call(req)
	sess.close()
	return resp
}

func TestBridgeServerInitializeAndToolsList(t *testing.T) {
	srv := NewBridgeServer(&fakeBridgeBackend{}, func() (*config.Config, error) {
		return &config.Config{DeviceID: "dev-1", DeviceName: "linux-box"}, nil
	})

	initResp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}`)
	if initResp.Error != nil {
		t.Fatalf("initialize error: %+v", initResp.Error)
	}
	resMap, ok := initResp.Result.(map[string]any)
	if !ok || resMap["protocolVersion"] != "2025-03-26" {
		t.Fatalf("protocolVersion mismatch: %#v", initResp.Result)
	}

	listResp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":2,"method":"tools/list"}`)
	if listResp.Error != nil {
		t.Fatalf("tools/list error: %+v", listResp.Error)
	}
	listMap := listResp.Result.(map[string]any)
	tools := listMap["tools"].([]any)
	if len(tools) != 13 {
		t.Fatalf("expected 13 tools, got=%d", len(tools))
	}
}

func TestBridgeServerRunUsesDefaultsAndResolvesModel(t *testing.T) {
	fb := &fakeBridgeBackend{
		status: &proto.UserStatusResult{
			Tier: "ULTRA",
			Models: []proto.BardModeOption{
				{ID: "gemini-3-pro", TitleForPicker: "Pro", ModeCategory: 5, SupportsThinking: true},
				{ID: "gemini-3-flash", TitleForPicker: "Fast", ModeCategory: 6, SupportsThinking: false},
			},
		},
		turns: &proto.ListConversationTurnsResult{
			Turns: []proto.ConversationTurn{
				{RequestID: "r_prev", ResponseID: "rc_prev"},
			},
		},
		streamChunks: []proto.ChatStreamChunk{
			{
				Type:  "data",
				Delta: "Execution complete",
				ToolActivities: []proto.RemoteToolActivity{
					{ID: "tc1", Name: "run_command", Summary: "git status"},
				},
			},
		},
		streamFinal: &proto.ChatStreamChunk{
			Type:             "done",
			Text:             "Execution complete",
			ConversationID:   "c_123",
			ModelAttribution: "gemini-3-pro",
			TargetDeviceName: "linux-box",
		},
	}

	cfg := &config.Config{
		DeviceID:   "dev-local",
		DeviceName: "linux-box",
		MCPBridge: config.MCPBridgeConfig{
			DefaultModel:         "Pro",
			DefaultThinkingLevel: "high",
		},
	}
	srv := NewBridgeServer(fb, func() (*config.Config, error) { return cfg, nil })

	resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"check git status","conversation_id":"c_123"}}}`)
	if resp.Error != nil {
		t.Fatalf("tools/call error: %+v", resp.Error)
	}

	if !fb.lastParams.AgentTask {
		t.Fatal("default agent_task should be true")
	}
	if fb.lastParams.TargetDeviceID != "dev-local" {
		t.Fatalf("TargetDeviceID mismatch: got=%q", fb.lastParams.TargetDeviceID)
	}
	if fb.lastParams.ModeCategory != 5 || fb.lastParams.ModeVariantID != "gemini-3-pro" {
		t.Fatalf("model resolution mismatch: cat=%d variant=%q", fb.lastParams.ModeCategory, fb.lastParams.ModeVariantID)
	}
	if fb.lastParams.ThinkingLevel != proto.ThinkingLevelHigh {
		t.Fatalf("ThinkingLevel mismatch: got=%d want=%d", fb.lastParams.ThinkingLevel, proto.ThinkingLevelHigh)
	}
	if fb.lastParams.ParentRequestID != "r_prev" || fb.lastParams.ParentResponseID != "rc_prev" {
		t.Fatalf("multi-turn continuation ID mismatch: req=%q resp=%q", fb.lastParams.ParentRequestID, fb.lastParams.ParentResponseID)
	}

	resMap := resp.Result.(map[string]any)
	content := resMap["content"].([]any)[0].(map[string]any)["text"].(string)
	if !strings.Contains(content, "Execution complete") || !strings.Contains(content, "conversation_id=c_123") || !strings.Contains(content, "run_command(git status)") {
		t.Fatalf("missing response body or metadata: %q", content)
	}
}

func TestBridgeServerRunSkipsThinkingForNonThinkingModel(t *testing.T) {
	fb := &fakeBridgeBackend{
		status: &proto.UserStatusResult{
			Models: []proto.BardModeOption{
				{ID: "gemini-3-flash", TitleForPicker: "Fast", ModeCategory: 6, SupportsThinking: false},
			},
		},
		streamFinal: &proto.ChatStreamChunk{Type: "done", Text: "ok"},
	}
	cfg := &config.Config{DeviceID: "dev-1", DeviceName: "box"}
	srv := NewBridgeServer(fb, func() (*config.Config, error) { return cfg, nil })

	resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"hi","model":"Fast","thinking_level":"high"}}}`)
	if resp.Error != nil {
		t.Fatalf("tools/call error: %+v", resp.Error)
	}
	if fb.lastParams.ThinkingLevel != 0 {
		t.Fatalf("model with SupportsThinking=false must have ThinkingLevel=0: got=%d", fb.lastParams.ThinkingLevel)
	}
}

func TestBridgeServerUsage(t *testing.T) {
	fb := &fakeBridgeBackend{
		usage: &proto.UsageInfo{
			Buckets: []proto.UsageBucket{
				{BucketType: 1, Label: "Current usage", UsedRatio: 0.35, ResetAtUnix: 1795665000, RemainingVal: 65, MaxVal: 100},
				{BucketType: 2, Label: "Weekly limit", UsedRatio: 0.125, ResetAtUnix: 1796097000},
			},
		},
	}
	srv := NewBridgeServer(fb, func() (*config.Config, error) { return &config.Config{}, nil })

	resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"gemini_remote_usage","arguments":{}}}`)
	if resp.Error != nil {
		t.Fatalf("gemini_remote_usage error: %+v", resp.Error)
	}
	resMap := resp.Result.(map[string]any)
	text := resMap["content"].([]any)[0].(map[string]any)["text"].(string)
	if !strings.Contains(text, "session_5h") || !strings.Contains(text, "weekly") || !strings.Contains(text, "Used 35.0% / Remaining 65.0%") || !strings.Contains(text, "Used 12.5% / Remaining 87.5%") {
		t.Fatalf("usage output mismatch: %s", text)
	}
}

func TestBridgeServerAsyncJobDetachesAndCompletesOnWait(t *testing.T) {
	started := make(chan struct{})
	release := make(chan struct{})
	fb := &fakeBridgeBackend{
		streamFn: func(ctx context.Context, _ proto.ChatQueryParams, onChunk func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
			if onChunk != nil {
				_ = onChunk(proto.ChatStreamChunk{
					Type:           "data",
					Delta:          "Working in progress...",
					ConversationID: "c_async",
					ToolActivities: []proto.RemoteToolActivity{{ID: "t1", Name: "read_file", Summary: "README.md"}},
				})
			}
			close(started)
			select {
			case <-release:
				return &proto.ChatStreamChunk{
					Type:             "done",
					Text:             "Long job final result",
					ConversationID:   "c_async",
					ModelAttribution: "4 Neon",
				}, nil
			case <-ctx.Done():
				return nil, ctx.Err()
			}
		},
	}

	srv := NewBridgeServer(fb, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srv.defaultWait = 20 * time.Millisecond
	sess := startBridgeSession(t, srv)

	runResp := sess.call(`{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"long running task"}}}`)
	if runResp.Error != nil {
		t.Fatalf("run error: %+v", runResp.Error)
	}
	<-started

	runText := runResp.Result.(map[string]any)["content"].([]any)[0].(map[string]any)["text"].(string)
	var runningPayload map[string]any
	if err := json.Unmarshal([]byte(runText), &runningPayload); err != nil {
		t.Fatalf("failed to parse running JSON (%q): %v", runText, err)
	}
	if runningPayload["status"] != "running" {
		t.Fatalf("expected status=running, got=%v", runningPayload["status"])
	}
	jobID, _ := runningPayload["job_id"].(string)
	if jobID == "" {
		t.Fatalf("missing job_id: %v", runningPayload)
	}
	if runningPayload["conversation_id"] != "c_async" {
		t.Fatalf("missing intermediate conversation_id: %v", runningPayload)
	}

	// Complete the job and collect the final result with gemini_remote_wait.
	close(release)
	waitReq := `{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"gemini_remote_wait","arguments":{"job_id":"` + jobID + `","wait_seconds":5}}}`
	waitResp := sess.call(waitReq)
	if waitResp.Error != nil {
		t.Fatalf("wait error: %+v", waitResp.Error)
	}
	waitText := waitResp.Result.(map[string]any)["content"].([]any)[0].(map[string]any)["text"].(string)
	if !strings.Contains(waitText, "Long job final result") || !strings.Contains(waitText, "conversation_id=c_async") || !strings.Contains(waitText, "read_file(README.md)") {
		t.Fatalf("final result mismatch: %q", waitText)
	}
}

func TestBridgeServerCancelRunningJob(t *testing.T) {
	started := make(chan struct{})
	cancelled := make(chan struct{})
	fb := &fakeBridgeBackend{
		streamFn: func(ctx context.Context, _ proto.ChatQueryParams, _ func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
			close(started)
			<-ctx.Done()
			close(cancelled)
			return nil, ctx.Err()
		},
	}

	srv := NewBridgeServer(fb, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	sess := startBridgeSession(t, srv)

	runResp := sess.call(`{"jsonrpc":"2.0","id":20,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"cancel test","wait_seconds":0}}}`)
	<-started
	runText := runResp.Result.(map[string]any)["content"].([]any)[0].(map[string]any)["text"].(string)
	var runningPayload map[string]any
	if err := json.Unmarshal([]byte(runText), &runningPayload); err != nil {
		t.Fatalf("failed to parse running JSON: %v", err)
	}
	jobID := runningPayload["job_id"].(string)

	cancelResp := sess.call(`{"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"gemini_remote_cancel","arguments":{"job_id":"` + jobID + `"}}}`)
	if cancelResp.Error != nil {
		t.Fatalf("cancel error: %+v", cancelResp.Error)
	}
	select {
	case <-cancelled:
	case <-time.After(2 * time.Second):
		t.Fatal("cancel signal did not propagate to StreamQuery context")
	}

	waitResp := sess.call(`{"jsonrpc":"2.0","id":22,"method":"tools/call","params":{"name":"gemini_remote_wait","arguments":{"job_id":"` + jobID + `","wait_seconds":2}}}`)
	resMap := waitResp.Result.(map[string]any)
	if resMap["isError"] != true {
		t.Fatalf("wait result for canceled job must have isError=true: %#v", resMap)
	}
}

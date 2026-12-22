package mcp

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"io"
	"net"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

func TestBridgeServerAdaptiveWaitExtendsWhenIdleAndWakesOnChange(t *testing.T) {
	release := make(chan struct{})
	triggerSecond := make(chan struct{})
	fb := &fakeBridgeBackend{
		streamFn: func(ctx context.Context, _ proto.ChatQueryParams, onChunk func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
			if onChunk != nil {
				_ = onChunk(proto.ChatStreamChunk{
					Type:           "data",
					ConversationID: "c_adapt",
					StatusText:     "Phase 1: analyzing",
				})
			}
			select {
			case <-triggerSecond:
				if onChunk != nil {
					_ = onChunk(proto.ChatStreamChunk{
						Type:           "data",
						ConversationID: "c_adapt",
						StatusText:     "Phase 2: running tests",
					})
				}
			case <-ctx.Done():
				return nil, ctx.Err()
			}
			select {
			case <-release:
				return &proto.ChatStreamChunk{Type: "done", Text: "All done", ConversationID: "c_adapt"}, nil
			case <-ctx.Done():
				return nil, ctx.Err()
			}
		},
	}

	srv := NewBridgeServer(fb, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srv.daemonSocketPath = ""
	srv.defaultRunWait = 30 * time.Millisecond
	srv.runEarlyMinWait = 0
	srv.defaultWait = 45 * time.Millisecond
	srv.waitIdleMax = 400 * time.Millisecond
	sess := startBridgeSession(t, srv)

	runResp := sess.call(`{"jsonrpc":"2.0","id":60,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"adaptive wait test"}}}`)
	runText := runResp.Result.(map[string]any)["content"].([]any)[0].(map[string]any)["text"].(string)
	var running map[string]any
	if err := json.Unmarshal([]byte(runText), &running); err != nil {
		t.Fatalf("failed to parse running JSON: %v", err)
	}
	jobID := running["job_id"].(string)

	// No change at baseWait (45ms) triggers extended waiting; return immediately when new status arrives at 100ms.
	go func() {
		time.Sleep(100 * time.Millisecond)
		close(triggerSecond)
	}()

	start := time.Now()
	waitResp := sess.call(`{"jsonrpc":"2.0","id":61,"method":"tools/call","params":{"name":"gemini_remote_wait","arguments":{"job_id":"` + jobID + `"}}}`)
	elapsed := time.Since(start)
	close(release)

	if waitResp.Error != nil {
		t.Fatalf("wait error: %+v", waitResp.Error)
	}
	if elapsed < 80*time.Millisecond || elapsed >= 320*time.Millisecond {
		t.Fatalf("elapsed time outside expected adaptive-wait return window (80ms~320ms): elapsed=%v", elapsed)
	}
	waitText := waitResp.Result.(map[string]any)["content"].([]any)[0].(map[string]any)["text"].(string)
	if !strings.Contains(waitText, "Phase 2: running tests") {
		t.Fatalf("missing new status_text: %s", waitText)
	}
}

func TestBridgeServerLiveStatusFileLifecycle(t *testing.T) {
	statusDir := t.TempDir()
	chunkSent := make(chan struct{})
	release := make(chan struct{})
	fb := &fakeBridgeBackend{
		streamFn: func(ctx context.Context, _ proto.ChatQueryParams, onChunk func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
			if onChunk != nil {
				_ = onChunk(proto.ChatStreamChunk{
					Type:           "data",
					ConversationID: "c_live",
					StatusText:     "Searching weather\nnewline check",
					ToolActivities: []proto.RemoteToolActivity{{ID: "t1", Name: "Google Search"}},
				})
			}
			close(chunkSent)
			select {
			case <-release:
				return &proto.ChatStreamChunk{Type: "done", Text: "Done", ConversationID: "c_live"}, nil
			case <-ctx.Done():
				return nil, ctx.Err()
			}
		},
	}

	srv := NewBridgeServer(fb, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srv.daemonSocketPath = ""
	srv.SetLiveStatusDir(statusDir)
	srv.defaultWait = 40 * time.Millisecond
	sess := startBridgeSession(t, srv)

	req := `{"jsonrpc":"2.0","id":70,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"status file test"},"_meta":{"antigravity.google/conversation_id":"conv-abc-123"}}}`
	runResp := sess.call(req)
	<-chunkSent
	if runResp.Error != nil {
		t.Fatalf("run error: %+v", runResp.Error)
	}

	livePath := filepath.Join(statusDir, "mcp-live-status-conv-abc-123.txt")
	// Because of the 1s throttle, the initial file should already be created in startJob.
	raw, err := os.ReadFile(livePath)
	if err != nil {
		t.Fatalf("live status file was not created: %v", err)
	}
	lines := strings.Split(strings.TrimRight(string(raw), "\n"), "\n")
	if len(lines) < 7 || lines[2] != "streaming" || lines[6] != "conv-abc-123" || !strings.Contains(lines[3], "Searching weather newline check") {
		t.Fatalf("live status file format/content mismatch: %q", string(raw))
	}

	// The status file should be deleted automatically after the job finishes.
	runText := runResp.Result.(map[string]any)["content"].([]any)[0].(map[string]any)["text"].(string)
	var running map[string]any
	_ = json.Unmarshal([]byte(runText), &running)
	jobID := running["job_id"].(string)

	close(release)
	_ = sess.call(`{"jsonrpc":"2.0","id":71,"method":"tools/call","params":{"name":"gemini_remote_wait","arguments":{"job_id":"` + jobID + `","wait_seconds":2}}}`)

	deadline := time.Now().Add(1 * time.Second)
	for {
		if _, err := os.Stat(livePath); os.IsNotExist(err) {
			break
		}
		if time.Now().After(deadline) {
			t.Fatalf("live status file was not deleted after job completion: %s", livePath)
		}
		time.Sleep(15 * time.Millisecond)
	}
}

func TestBridgeServerServeStdioEOFCancelsJobsAndInFlight(t *testing.T) {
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
	srv.daemonSocketPath = ""

	inR, inW := io.Pipe()
	var out bytes.Buffer
	done := make(chan error, 1)
	go func() {
		done <- srv.ServeStdio(context.Background(), inR, &out)
	}()

	// Send a long-waiting request (wait_seconds=60) and immediately trigger stdin EOF.
	_, _ = io.WriteString(inW, `{"jsonrpc":"2.0","id":80,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"EOF cancel test","wait_seconds":60}}}`+"\n")
	<-started
	_ = inW.Close()

	select {
	case <-cancelled:
	case <-time.After(2 * time.Second):
		t.Fatal("background job should be canceled immediately on stdin EOF")
	}
	select {
	case err := <-done:
		if err != nil {
			t.Fatalf("ServeStdio EOF return error: %v", err)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("ServeStdio should exit immediately after stdin EOF")
	}
}

func TestBridgeServerNotificationsCancelledCancelsInFlightRequest(t *testing.T) {
	started := make(chan struct{})
	fb := &fakeBridgeBackend{
		streamFn: func(ctx context.Context, _ proto.ChatQueryParams, _ func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
			close(started)
			<-ctx.Done()
			return nil, ctx.Err()
		},
	}

	srv := NewBridgeServer(fb, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srv.daemonSocketPath = ""
	sess := startBridgeSession(t, srv)

	// Start a 60s wait request and cancel its requestId via notifications/cancelled.
	start := time.Now()
	sess.sendRaw(`{"jsonrpc":"2.0","id":91,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"cancel request","wait_seconds":60}}}`)
	<-started
	sess.sendRaw(`{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":91,"reason":"user cancelled"}}`)

	line := sess.readLine()
	elapsed := time.Since(start)
	if elapsed > 2*time.Second {
		t.Fatalf("waiting request should return immediately on notifications/cancelled: elapsed=%v", elapsed)
	}
	var resp bridgeRPCResponse
	if err := json.Unmarshal([]byte(line), &resp); err != nil {
		t.Fatalf("failed to parse response (%q): %v", line, err)
	}
	if string(resp.ID) != "91" {
		t.Fatalf("response ID mismatch: got=%s want=91", string(resp.ID))
	}
}

func TestBridgeServerParseErrorNullIDAndToolsCallNotificationSilent(t *testing.T) {
	srv := NewBridgeServer(&fakeBridgeBackend{}, func() (*config.Config, error) {
		return &config.Config{DeviceID: "dev-1", DeviceName: "box"}, nil
	})
	sess := startBridgeSession(t, srv)

	// 1) Verify JSON parse error includes id: null
	sess.sendRaw(`{invalid-json`)
	errLine := sess.readLine()
	if !strings.Contains(errLine, `"id":null`) || !strings.Contains(errLine, `-32700`) {
		t.Fatalf("JSON-RPC 2.0 parse error response must contain id:null and -32700: %s", errLine)
	}

	// 2) tools/call notification without an ID must not send a response
	sess.sendRaw(`{"jsonrpc":"2.0","method":"tools/call","params":{"name":"gemini_remote_status","arguments":{}}}`)
	// Send a follow-up ping to verify the only response received is for the ping
	pingResp := sess.call(`{"jsonrpc":"2.0","id":102,"method":"ping"}`)
	if string(pingResp.ID) != "102" || pingResp.Error != nil {
		t.Fatalf("ping response mismatch after notification: %+v", pingResp)
	}
}

func TestBridgeServerDaemonSSEHangDoesNotBlockStreamQuery(t *testing.T) {
	sockPath := filepath.Join(t.TempDir(), "hang.sock")
	ln, err := net.Listen("unix", sockPath)
	if err != nil {
		t.Fatalf("failed to create test unix socket: %v", err)
	}
	var accepted sync.WaitGroup
	stopServer := make(chan struct{})
	go func() {
		for {
			conn, err := ln.Accept()
			if err != nil {
				return
			}
			accepted.Add(1)
			go func(c net.Conn) {
				defer accepted.Done()
				defer c.Close()
				// Accept connection without sending HTTP headers to simulate a hang
				<-stopServer
			}(conn)
		}
	}()
	defer func() {
		close(stopServer)
		_ = ln.Close()
		accepted.Wait()
	}()

	fb := &fakeBridgeBackend{
		streamFinal: &proto.ChatStreamChunk{Type: "done", Text: "Completed immediately", ConversationID: "c_fast"},
	}
	srv := NewBridgeServer(fb, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srv.daemonSocketPath = sockPath
	srv.daemonConnectTimeout = 150 * time.Millisecond
	defer srv.Close()

	start := time.Now()
	resp := runBridgeRPC(t, srv, `{"jsonrpc":"2.0","id":110,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"fast response","wait_seconds":2}}}`)
	elapsed := time.Since(start)
	if resp.Error != nil {
		t.Fatalf("run error: %+v", resp.Error)
	}
	if elapsed > 800*time.Millisecond {
		t.Fatalf("daemon SSE hang blocked StreamQuery: elapsed=%v", elapsed)
	}
	text := resp.Result.(map[string]any)["content"].([]any)[0].(map[string]any)["text"].(string)
	if !strings.Contains(text, "Completed immediately") {
		t.Fatalf("response body mismatch: %q", text)
	}
}

func TestBridgeServerLiveStatusStaleCleanupAndNoResurrection(t *testing.T) {
	statusDir := t.TempDir()
	staleTmp := filepath.Join(statusDir, ".mcp-live-status-old.tmp")
	staleTxt := filepath.Join(statusDir, "mcp-live-status-stale.txt")
	freshTxt := filepath.Join(statusDir, "mcp-live-status-fresh.txt")
	for _, p := range []string{staleTmp, staleTxt, freshTxt} {
		if err := os.WriteFile(p, []byte("x"), 0o600); err != nil {
			t.Fatalf("failed to create test file: %v", err)
		}
	}
	oldTime := time.Now().Add(-10 * time.Minute)
	_ = os.Chtimes(staleTxt, oldTime, oldTime)

	srv := NewBridgeServer(&fakeBridgeBackend{}, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srv.SetLiveStatusDir(statusDir)

	if _, err := os.Stat(staleTmp); !os.IsNotExist(err) {
		t.Fatalf("leftover .tmp file should be cleaned up")
	}
	if _, err := os.Stat(staleTxt); !os.IsNotExist(err) {
		t.Fatalf("old stale status file should be cleaned up")
	}
	if _, err := os.Stat(freshTxt); err != nil {
		t.Fatalf("recent status file should be preserved: %v", err)
	}

	// A late heartbeat snapshot from a completed job must not recreate its status file.
	doneJob := &bridgeJob{
		id:           "job_done",
		clientConvID: "conv-no-resurrect",
		status:       bridgeJobCompleted,
		startedAt:    time.Now(),
		phase:        "streaming",
	}
	srv.jobsMu.Lock()
	srv.jobs[doneJob.id] = doneJob
	srv.jobsMu.Unlock()

	srv.writeLiveStatusSnapshot(liveStatusSnapshot{
		ClientConvID: "conv-no-resurrect",
		JobID:        doneJob.id,
		StartedAt:    time.Now(),
		UpdatedAt:    time.Now(),
		Phase:        "streaming",
		Summary:      "Must not resurrect",
	}, true)

	livePath := filepath.Join(statusDir, "mcp-live-status-conv-no-resurrect.txt")
	if _, err := os.Stat(livePath); !os.IsNotExist(err) {
		t.Fatalf("status file for completed job was resurrected: %s", livePath)
	}
}

func TestBridgeServerRecoverAbortedTurnAndErrorBackoff(t *testing.T) {
	// 1) A turn with Aborted=true must be treated as an abort error even if partial text exists.
	fbAbort := &fakeBridgeBackend{
		streamFn: func(_ context.Context, _ proto.ChatQueryParams, _ func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
			return &proto.ChatStreamChunk{Type: "done", Text: "", ConversationID: "c_abort"}, nil
		},
		turnsFn: func(_ context.Context, convID string) (*proto.ListConversationTurnsResult, error) {
			return &proto.ListConversationTurnsResult{
				Turns: []proto.ConversationTurn{{
					ConversationID:    convID,
					RequestID:         "r_abort",
					ModelText:         "Partial output before abort",
					CompletenessState: proto.CompletenessComplete,
					Aborted:           true,
				}},
			}, nil
		},
	}
	srvAbort := NewBridgeServer(fbAbort, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srvAbort.daemonSocketPath = ""
	srvAbort.recoveryPollInterval = 10 * time.Millisecond
	srvAbort.recoverySettleDelay = 0

	resp := runBridgeRPC(t, srvAbort, `{"jsonrpc":"2.0","id":120,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"abort test","wait_seconds":2}}}`)
	resMap := resp.Result.(map[string]any)
	if resMap["isError"] != true {
		t.Fatalf("aborted turn must return isError=true instead of completion: %#v", resMap)
	}
	text := resMap["content"].([]any)[0].(map[string]any)["text"].(string)
	if !strings.Contains(text, "aborted") {
		t.Fatalf("missing abort error text: %q", text)
	}

	// 2) Consecutive ListConversationTurns failures should apply backoff to curb polling count.
	var errCalls atomic.Int32
	fbBackoff := &fakeBridgeBackend{
		streamFn: func(_ context.Context, _ proto.ChatQueryParams, _ func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
			return &proto.ChatStreamChunk{Type: "done", Text: "", ConversationID: "c_backoff"}, nil
		},
		turnsFn: func(_ context.Context, _ string) (*proto.ListConversationTurnsResult, error) {
			errCalls.Add(1)
			return nil, errors.New("temporary rpc error")
		},
	}
	srvBackoff := NewBridgeServer(fbBackoff, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srvBackoff.daemonSocketPath = ""
	srvBackoff.recoveryPollInterval = 10 * time.Millisecond
	srvBackoff.recoveryIdleTimeout = 130 * time.Millisecond
	srvBackoff.recoveryMaxWait = 1 * time.Second

	_ = runBridgeRPC(t, srvBackoff, `{"jsonrpc":"2.0","id":121,"method":"tools/call","params":{"name":"gemini_remote_run","arguments":{"prompt":"backoff test","wait_seconds":2}}}`)
	// Without backoff, 10ms polling makes 13+ calls in 130ms; with 20ms+40ms+80ms backoff it stays at 5 or fewer.
	if got := errCalls.Load(); got > 6 {
		t.Fatalf("consecutive failure backoff was not applied: calls=%d", got)
	}
}

func TestBridgeJobBufferCapsAndPostDoneCleanup(t *testing.T) {
	job := &bridgeJob{
		id:        "job_cap",
		status:    bridgeJobRunning,
		seenTools: make(map[string]int),
	}
	job.mu.Lock()
	job.appendThoughtsLocked(strings.Repeat("thought ", bridgeMaxThoughtsBytes))
	if job.thoughts.Len() > bridgeMaxThoughtsBytes {
		job.mu.Unlock()
		t.Fatalf("thoughts exceeded limit: got=%d max=%d", job.thoughts.Len(), bridgeMaxThoughtsBytes)
	}
	acts := make([]proto.RemoteToolActivity, bridgeMaxActivities+50)
	for i := range acts {
		acts[i] = proto.RemoteToolActivity{ID: string(rune('a'+i%26)) + "_" + strings.Repeat("x", 2) + time.Duration(i).String(), Name: "tool"}
	}
	job.appendActivitiesLocked(acts)
	if len(job.activities) > bridgeMaxActivities {
		job.mu.Unlock()
		t.Fatalf("activities exceeded limit: got=%d max=%d", len(job.activities), bridgeMaxActivities)
	}
	job.mu.Unlock()

	// Verify intermediate stream buffers are cleared after completion.
	fb := &fakeBridgeBackend{
		streamChunks: []proto.ChatStreamChunk{{Type: "data", Delta: "body", ThoughtsDelta: "mid thought"}},
		streamFinal:  &proto.ChatStreamChunk{Type: "done", Text: "final response", ConversationID: "c_clean"},
	}
	srv := NewBridgeServer(fb, func() (*config.Config, error) { return &config.Config{DeviceID: "dev-1"}, nil })
	srv.daemonSocketPath = ""
	j := srv.startJob(proto.ChatQueryParams{Text: "hi"}, false, "", "")
	<-j.done
	j.mu.Lock()
	defer j.mu.Unlock()
	if j.streamedText.Len() != 0 || j.thoughts.Len() != 0 || j.activities != nil {
		t.Fatalf("intermediate stream buffers must be cleared after completion: streamed=%d thoughts=%d acts=%d", j.streamedText.Len(), j.thoughts.Len(), len(j.activities))
	}
}

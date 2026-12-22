package localapi

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"io"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func TestHandleChatStreamMonothreadAutoAttachesLocalDevice(t *testing.T) {
	var capturedBody []byte
	rt := roundTripFunc(func(req *http.Request) (*http.Response, error) {
		if strings.HasSuffix(req.URL.Path, robin.PathProcessQuery) {
			capturedBody, _ = io.ReadAll(req.Body)
			frame := buildProcessQueryGRPCFrame("c_mono_1", "r_1", "rc_1", "Confirmed", "", true)
			return &http.Response{
				StatusCode: http.StatusOK,
				Header:     http.Header{"Content-Type": []string{"application/grpc"}},
				Body:       io.NopCloser(bytes.NewReader(robin.FrameGRPC(frame))),
				Trailer:    http.Header{"Grpc-Status": []string{"0"}},
			}, nil
		}
		return &http.Response{
			StatusCode: http.StatusOK,
			Header:     http.Header{"Content-Type": []string{"application/grpc"}},
			Body:       io.NopCloser(bytes.NewReader(robin.FrameGRPC(nil))),
			Trailer:    http.Header{"Grpc-Status": []string{"0"}},
		}, nil
	})
	cli := newTestRobinClient(t, rt, nil)
	srv := NewServer(&config.Config{
		DeviceID:   "TEST-DEV-SSE",
		DeviceName: "TestLinux",
	}, cli, filepath.Join(t.TempDir(), "s.sock"))
	ctrl := &fakeRemoteController{ch: make(chan robin.ToolExecEvent, 2)}
	srv.SetRemoteController(ctrl)

	req := httptest.NewRequest(
		http.MethodPost,
		"/v1/chat/stream",
		strings.NewReader(`{"text":"local test","conversation_id":"c_mono_1","agent_direct_message":true}`),
	)
	rec := httptest.NewRecorder()
	srv.httpSrv.Handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("status code mismatch: got=%d body=%s", rec.Code, rec.Body.String())
	}

	ctrl.mu.Lock()
	gotKeys := append([]string(nil), ctrl.ensuredKeys...)
	ctrl.mu.Unlock()
	if len(gotKeys) != 1 || gotKeys[0] != "c_mono_1" {
		t.Fatalf("missing proactive local session connection for Monothread: %+v", gotKeys)
	}
	if !bytes.Contains(capturedBody, []byte("TEST-DEV-SSE")) {
		t.Fatalf("ProcessQuery request did not include remote_device_target(TEST-DEV-SSE)")
	}
}

func TestHandleRemoteEventsSSEInitialStatusAndLiveTool(t *testing.T) {
	srv := NewServer(&config.Config{DeviceID: "DEV-REMOTE"}, nil, filepath.Join(t.TempDir(), "s.sock"))
	ctrl := &fakeRemoteController{
		status: RemoteStatusSnapshot{
			DeviceID:          "DEV-REMOTE",
			DeviceName:        "LinuxBox",
			RemoteEnabled:     true,
			PunctualConnected: true,
			ActiveSessions:    []string{},
			ConnectedFolders:  []string{"/tmp"},
			MCPServers:        []RemoteMCPServerStatus{},
			RecentEvents:      []robin.ToolExecEvent{},
		},
		ch: make(chan robin.ToolExecEvent, 4),
	}
	srv.SetRemoteController(ctrl)

	ts := httptest.NewServer(srv.httpSrv.Handler)
	defer ts.Close()

	reqCtx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	req, err := http.NewRequestWithContext(reqCtx, http.MethodGet, ts.URL+"/v1/remote/events", nil)
	if err != nil {
		t.Fatal(err)
	}
	resp, err := ts.Client().Do(req)
	if err != nil {
		t.Fatalf("failed to connect to /v1/remote/events: %v", err)
	}
	defer resp.Body.Close()

	if resp.StatusCode != http.StatusOK || resp.Header.Get("Content-Type") != "text/event-stream" {
		t.Fatalf("unexpected SSE response headers: code=%d ct=%q", resp.StatusCode, resp.Header.Get("Content-Type"))
	}

	br := bufio.NewReader(resp.Body)

	// 1) Receive initial status snapshot event immediately after connecting.
	firstEv, err := readNextSSEEvent(br)
	if err != nil {
		t.Fatalf("failed to receive initial status SSE: %v", err)
	}
	if firstEv.Event != "status" {
		t.Fatalf("first event should be status: got=%q", firstEv.Event)
	}
	var snap1 RemoteStatusSnapshot
	if err := json.Unmarshal([]byte(firstEv.Data), &snap1); err != nil {
		t.Fatalf("failed to parse initial status JSON: %v", err)
	}
	if snap1.DeviceID != "DEV-REMOTE" || !snap1.RemoteEnabled || !snap1.PunctualConnected {
		t.Fatalf("initial status snapshot mismatch: %+v", snap1)
	}

	// 2) Emit live tool event -> receive tool event + updated status event.
	ctrl.mu.Lock()
	ctrl.status.CurrentTool = "run_shell_command"
	ctrl.mu.Unlock()
	ctrl.ch <- robin.ToolExecEvent{
		SessionID: "sess_live_1",
		ToolName:  "run_shell_command",
		Phase:     "started",
		ArgsBrief: "ls -la",
	}

	toolEv, err := readNextSSEEvent(br)
	if err != nil {
		t.Fatalf("failed to receive live tool SSE: %v", err)
	}
	if toolEv.Event != "tool" {
		t.Fatalf("second event should be tool: got=%q", toolEv.Event)
	}
	var gotTool robin.ToolExecEvent
	if err := json.Unmarshal([]byte(toolEv.Data), &gotTool); err != nil {
		t.Fatalf("failed to parse tool event JSON: %v", err)
	}
	if gotTool.SessionID != "sess_live_1" || gotTool.ToolName != "run_shell_command" || gotTool.Phase != "started" {
		t.Fatalf("tool event payload mismatch: %+v", gotTool)
	}

	statusEv2, err := readNextSSEEvent(br)
	if err != nil {
		t.Fatalf("failed to receive follow-up status SSE: %v", err)
	}
	if statusEv2.Event != "status" {
		t.Fatalf("third event should be status: got=%q", statusEv2.Event)
	}
	var snap2 RemoteStatusSnapshot
	if err := json.Unmarshal([]byte(statusEv2.Data), &snap2); err != nil {
		t.Fatalf("failed to parse follow-up status JSON: %v", err)
	}
	if snap2.CurrentTool != "run_shell_command" {
		t.Fatalf("updated status CurrentTool mismatch: %+v", snap2)
	}

	// 3) Verify unsubscribe callback runs when stream closes.
	cancel()
	_ = resp.Body.Close()
	deadline := time.Now().Add(time.Second)
	for !ctrl.unsubscribed.Load() && time.Now().Before(deadline) {
		time.Sleep(10 * time.Millisecond)
	}
	if !ctrl.unsubscribed.Load() {
		t.Fatal("SubscribeRemoteEvents unsubscribe was not called after client disconnect")
	}
}

func TestHandleProxyLibraryImageCacheHitAndNonImageDefense(t *testing.T) {
	var remoteCalls atomic.Int32
	pngBytes := []byte{0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n'}
	htmlBytes := []byte("<html><script>alert(1)</script></html>")

	cli := newTestRobinClient(t, nil, roundTripFunc(func(req *http.Request) (*http.Response, error) {
		remoteCalls.Add(1)
		switch req.URL.Path {
		case "/ok.png":
			return &http.Response{
				StatusCode: http.StatusOK,
				Header:     http.Header{"Content-Type": []string{"image/png; charset=binary"}},
				Body:       io.NopCloser(bytes.NewReader(pngBytes)),
			}, nil
		case "/not-image":
			return &http.Response{
				StatusCode: http.StatusOK,
				Header:     http.Header{"Content-Type": []string{"text/html; charset=utf-8"}},
				Body:       io.NopCloser(bytes.NewReader(htmlBytes)),
			}, nil
		case "/evil.svg":
			return &http.Response{
				StatusCode: http.StatusOK,
				Header:     http.Header{"Content-Type": []string{"image/svg+xml"}},
				Body:       io.NopCloser(bytes.NewReader([]byte("<svg/>"))),
			}, nil
		default:
			return &http.Response{
				StatusCode: http.StatusNotFound,
				Header:     http.Header{},
				Body:       io.NopCloser(strings.NewReader("not found")),
			}, nil
		}
	}))

	srv := NewServer(&config.Config{DeviceID: "DEV-IMG"}, cli, filepath.Join(t.TempDir(), "s.sock"))

	// 1) Valid PNG: first call (miss -> 1 remote call) + second call (cache hit -> still 1 remote call).
	okURL := "https://lh3.googleusercontent.com/ok.png"
	for attempt := 1; attempt <= 2; attempt++ {
		req := httptest.NewRequest(http.MethodGet, "/v1/library/image?url="+okURL, nil)
		rec := httptest.NewRecorder()
		srv.handleProxyLibraryImage(rec, req)
		if rec.Code != http.StatusOK {
			t.Fatalf("attempt=%d expected 200, got=%d", attempt, rec.Code)
		}
		if got := rec.Header().Get("Content-Type"); got != "image/png" {
			t.Fatalf("attempt=%d Content-Type mismatch: got=%q", attempt, got)
		}
		if got := rec.Header().Get("X-Content-Type-Options"); got != "nosniff" {
			t.Fatalf("attempt=%d missing nosniff header: got=%q", attempt, got)
		}
		if !bytes.Equal(rec.Body.Bytes(), pngBytes) {
			t.Fatalf("attempt=%d PNG bytes mismatch", attempt)
		}
	}
	if got := remoteCalls.Load(); got != 1 {
		t.Fatalf("remote call count should stay at 1 on cache hit: got=%d", got)
	}

	// 2) Verify defense against non-image remote Content-Types (text/html, image/svg+xml) and cache hits.
	for _, u := range []string{
		"https://lh3.googleusercontent.com/not-image",
		"https://lh3.googleusercontent.com/evil.svg",
	} {
		before := remoteCalls.Load()
		for attempt := 1; attempt <= 2; attempt++ {
			req := httptest.NewRequest(http.MethodGet, "/v1/library/image?url="+u, nil)
			rec := httptest.NewRecorder()
			srv.handleProxyLibraryImage(rec, req)
			if rec.Code != http.StatusOK {
				t.Fatalf("%s attempt=%d expected 200, got=%d", u, attempt, rec.Code)
			}
			if got := rec.Header().Get("Content-Type"); got != "application/octet-stream" {
				t.Fatalf("%s attempt=%d non-image Content-Type defense failed: got=%q", u, attempt, got)
			}
			if got := rec.Header().Get("X-Content-Type-Options"); got != "nosniff" {
				t.Fatalf("%s attempt=%d missing nosniff: got=%q", u, attempt, got)
			}
		}
		if remoteCalls.Load() != before+1 {
			t.Fatalf("%s remote calls should remain 1 including cache hit: got=%d", u, remoteCalls.Load()-before)
		}
	}

	// 3) Block disallowed hosts with 502 without making any remote call.
	callsBeforeBlocked := remoteCalls.Load()
	reqBlocked := httptest.NewRequest(http.MethodGet, "/v1/library/image?url=https://evil.example.com/x.png", nil)
	recBlocked := httptest.NewRecorder()
	srv.handleProxyLibraryImage(recBlocked, reqBlocked)
	if recBlocked.Code != http.StatusBadGateway {
		t.Fatalf("disallowed host should return 502: got=%d", recBlocked.Code)
	}
	if remoteCalls.Load() != callsBeforeBlocked {
		t.Fatalf("remote HTTP call was made to a disallowed host")
	}
}

func buildListTurnsResponseGRPCFrame(convID, reqID, respID, userText, modelText string) []byte {
	curIDs := proto.NewBuilder()
	curIDs.AppendString(1, convID)
	curIDs.AppendString(2, reqID)

	suq := proto.NewBuilder()
	suq.AppendString(1, userText)
	sgr := proto.NewBuilder()
	sgr.AppendMessage(1, suq.Bytes())

	dt := proto.NewBuilder()
	dt.AppendString(1, modelText)
	mr := proto.NewBuilder()
	mr.AppendString(1, respID)
	mr.AppendMessage(2, dt.Bytes())
	mr.AppendInt32(19, proto.CompletenessComplete)

	sgResp := proto.NewBuilder()
	sgResp.AppendMessage(1, mr.Bytes())
	sgResp.AppendString(4, respID)

	turn := proto.NewBuilder()
	turn.AppendMessage(1, curIDs.Bytes())
	turn.AppendMessage(3, sgr.Bytes())
	turn.AppendMessage(4, sgResp.Bytes())

	resp := proto.NewBuilder()
	resp.AppendMessage(1, turn.Bytes())
	return robin.FrameGRPC(resp.Bytes())
}

func TestHandleChatStreamRetriesBeforeFirstFrameEOF(t *testing.T) {
	var calls atomic.Int32
	cli := newTestRobinClient(t, roundTripFunc(func(req *http.Request) (*http.Response, error) {
		n := calls.Add(1)
		hdr := make(http.Header)
		hdr.Set("Content-Type", "application/grpc")
		if n == 1 {
			// First attempt hits premature EOF with no frames or Grpc-Status.
			return &http.Response{
				StatusCode: http.StatusOK,
				Header:     hdr,
				Body:       io.NopCloser(bytes.NewReader(nil)),
			}, nil
		}
		hdr.Set("Grpc-Status", "0")
		frame := buildProcessQueryGRPCFrame("c_retry_1", "r_retry_1", "rc_retry_1", "Retry succeeded", "", true)
		return &http.Response{
			StatusCode: http.StatusOK,
			Header:     hdr,
			Body:       io.NopCloser(bytes.NewReader(frame)),
		}, nil
	}), nil)

	srv := NewServer(&config.Config{DeviceID: "TEST-DEV-RETRY"}, cli, filepath.Join(t.TempDir(), "s.sock"))
	req := httptest.NewRequest(http.MethodPost, "/v1/chat/stream", strings.NewReader(`{"text":"Describe the screenshot"}`))
	rec := httptest.NewRecorder()
	srv.handleChatStream(rec, req)

	if calls.Load() != 2 {
		t.Fatalf("premature EOF before first frame should retry exactly once (2 total calls): got=%d", calls.Load())
	}
	br := bufio.NewReader(rec.Body)
	var doneChunk *proto.ChatStreamChunk
	for {
		ev, err := readNextSSEEvent(br)
		if errors.Is(err, io.EOF) {
			break
		}
		if err != nil {
			t.Fatalf("SSE parse failed: %v", err)
		}
		if ev.Event == "error" {
			t.Fatalf("expected retry success, got error: %s", ev.Data)
		}
		if ev.Event == "done" {
			var ch proto.ChatStreamChunk
			if err := json.Unmarshal([]byte(ev.Data), &ch); err != nil {
				t.Fatalf("failed to decode done event: %v", err)
			}
			doneChunk = &ch
		}
	}
	if doneChunk == nil || doneChunk.Text != "Retry succeeded" || doneChunk.ConversationID != "c_retry_1" {
		t.Fatalf("retry recovery result mismatch: %+v", doneChunk)
	}
}

func TestHandleChatStreamRecoversFromMidStreamEOFViaTurns(t *testing.T) {
	var pqCalls atomic.Int32
	var turnsCalls atomic.Int32
	cli := newTestRobinClient(t, roundTripFunc(func(req *http.Request) (*http.Response, error) {
		hdr := make(http.Header)
		hdr.Set("Content-Type", "application/grpc")
		switch req.URL.Path {
		case robin.PathProcessQuery:
			pqCalls.Add(1)
			// After receiving the first frame, truncate mid-header on the second gRPC frame to trigger io.ErrUnexpectedEOF.
			var broken bytes.Buffer
			broken.Write(buildProcessQueryGRPCFrame("c_rec_1", "r_rec_1", "rc_part", "Partial response", "", false))
			broken.Write([]byte{0x00, 0x00, 0x00, 0x00, 0x20, 0x01, 0x02}) // Advertise 32 bytes, truncate after 2 bytes
			return &http.Response{
				StatusCode: http.StatusOK,
				Header:     hdr,
				Body:       io.NopCloser(bytes.NewReader(broken.Bytes())),
			}, nil
		case robin.PathListConversationTurns:
			turnsCalls.Add(1)
			hdr.Set("Grpc-Status", "0")
			frame := buildListTurnsResponseGRPCFrame("c_rec_1", "r_rec_1", "rc_final", "Screenshot analysis", "Recovered final answer")
			return &http.Response{
				StatusCode: http.StatusOK,
				Header:     hdr,
				Body:       io.NopCloser(bytes.NewReader(frame)),
			}, nil
		default:
			t.Fatalf("unexpected RPC call: %s", req.URL.Path)
			return nil, nil
		}
	}), nil)

	srv := NewServer(&config.Config{DeviceID: "TEST-DEV-REC"}, cli, filepath.Join(t.TempDir(), "s.sock"))
	srv.eofRecoverDelay = time.Millisecond
	req := httptest.NewRequest(http.MethodPost, "/v1/chat/stream", strings.NewReader(`{"text":"Screenshot analysis"}`))
	rec := httptest.NewRecorder()
	srv.handleChatStream(rec, req)

	if pqCalls.Load() != 1 {
		t.Fatalf("must not resend ProcessQuery on EOF after receiving the first frame: got=%d", pqCalls.Load())
	}
	if turnsCalls.Load() != 1 {
		t.Fatalf("expected 1 ListConversationTurns recovery query: got=%d", turnsCalls.Load())
	}

	br := bufio.NewReader(rec.Body)
	var doneChunk *proto.ChatStreamChunk
	for {
		ev, err := readNextSSEEvent(br)
		if errors.Is(err, io.EOF) {
			break
		}
		if err != nil {
			t.Fatalf("SSE parse failed: %v", err)
		}
		if ev.Event == "error" {
			t.Fatalf("expected turn recovery success, got error: %s", ev.Data)
		}
		if ev.Event == "done" {
			var ch proto.ChatStreamChunk
			if err := json.Unmarshal([]byte(ev.Data), &ch); err != nil {
				t.Fatalf("failed to decode done event: %v", err)
			}
			doneChunk = &ch
		}
	}
	if doneChunk == nil || doneChunk.Text != "Recovered final answer" || doneChunk.ResponseID != "rc_final" || !doneChunk.TreeCompleted {
		t.Fatalf("premature EOF turn recovery result mismatch: %+v", doneChunk)
	}
}

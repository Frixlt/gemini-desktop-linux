package localapi

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"github.com/sam/gemini-remote-linux/internal/computeruse"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

func TestLocalAPIServerRejectsActiveSocketTakeover(t *testing.T) {
	sock := filepath.Join(t.TempDir(), "active.sock")
	cfg := &config.Config{DeviceID: "DEV-1", DeviceName: "Linux"}

	srv1 := NewServer(cfg, nil, sock)
	ctx1, cancel1 := context.WithCancel(context.Background())
	defer cancel1()
	errCh1 := make(chan error, 1)
	go func() {
		errCh1 <- srv1.Serve(ctx1)
	}()

	// Wait until the first server socket opens.
	var ready bool
	for i := 0; i < 30; i++ {
		if c, err := net.DialTimeout("unix", sock, 100*time.Millisecond); err == nil {
			_ = c.Close()
			ready = true
			break
		}
		time.Sleep(20 * time.Millisecond)
	}
	if !ready {
		t.Fatal("first local API server socket did not open")
	}

	// Starting a second server on the same socket must fail without hijacking it.
	srv2 := NewServer(cfg, nil, sock)
	if err := srv2.Serve(context.Background()); err == nil || !strings.Contains(err.Error(), "already in use") {
		t.Fatalf("duplicate startup on active socket was not blocked: %v", err)
	}

	cancel1()
	if err := <-errCh1; err != nil {
		t.Fatalf("first server failed to shut down cleanly: %v", err)
	}
}

func TestDecodeJSONBodyLimitAndNilRobinGuards(t *testing.T) {
	srv := NewServer(&config.Config{
		DeviceID:         "DEV-1",
		DeviceName:       "Linux",
		ConnectedFolders: []string{"/tmp"},
		MCPServers:       []config.MCPServerConfig{{ServerID: "git", DisplayName: "Git", Enabled: true}},
	}, nil, filepath.Join(t.TempDir(), "s.sock"))

	// 1) Block JSON bodies over 2MB (413).
	oversized := `{"conversation_id":"c_1","comment":"` + strings.Repeat("a", maxJSONBodyBytes+64) + `"}`
	reqOver := httptest.NewRequest(http.MethodPost, "/v1/feedback", strings.NewReader(oversized))
	recOver := httptest.NewRecorder()
	srv.handleFeedback(recOver, reqOver)
	if recOver.Code != http.StatusRequestEntityTooLarge {
		t.Fatalf("JSON body over 2MB should return 413: got=%d", recOver.Code)
	}

	// 2) Verify safe 503 guards on handlers when robinCli == nil.
	nilEndpoints := []struct {
		method string
		path   string
		body   string
	}{
		{http.MethodGet, "/v1/profile", ""},
		{http.MethodGet, "/v1/profile/avatar", ""},
		{http.MethodGet, "/v1/models", ""},
		{http.MethodGet, "/v1/bots", ""},
		{http.MethodGet, "/v1/devices", ""},
		{http.MethodGet, "/v1/conversations", ""},
		{http.MethodGet, "/v1/conversations/search?q=hello", ""},
		{http.MethodGet, "/v1/conversations/c_1/turns", ""},
		{http.MethodPatch, "/v1/conversations/c_1", `{"title":"new"}`},
		{http.MethodDelete, "/v1/conversations/c_1", ""},
		{http.MethodPost, "/v1/chat/abort", `{"conversation_id":"c_1","request_id":"r_1"}`},
		{http.MethodPost, "/v1/chat/stream", `{"text":"hello"}`},
	}
	for _, ep := range nilEndpoints {
		req := httptest.NewRequest(ep.method, ep.path, strings.NewReader(ep.body))
		rec := httptest.NewRecorder()
		srv.httpSrv.Handler.ServeHTTP(rec, req)
		if rec.Code != http.StatusServiceUnavailable {
			t.Fatalf("%s %s should return 503 when robinCli=nil: got=%d body=%s", ep.method, ep.path, rec.Code, rec.Body.String())
		}
	}

	// 3) Verify fallbackRemoteStatus responds thread-safely without panicking when robinCli == nil.
	reqStatus := httptest.NewRequest(http.MethodGet, "/v1/remote/status", nil)
	recStatus := httptest.NewRecorder()
	srv.httpSrv.Handler.ServeHTTP(recStatus, reqStatus)
	if recStatus.Code != http.StatusOK {
		t.Fatalf("/v1/remote/status failed: got=%d", recStatus.Code)
	}
}

func TestProxyLibraryImageSanitizesNonImageContentType(t *testing.T) {
	srv := NewServer(&config.Config{}, nil, filepath.Join(t.TempDir(), "s.sock"))
	srv.imgCache.Put("https://lh3.googleusercontent.com/evil", []byte("<script>alert(1)</script>"), "text/html; charset=utf-8")
	srv.imgCache.Put("https://lh3.googleusercontent.com/svg", []byte("<svg/>"), "image/svg+xml")
	srv.imgCache.Put("https://lh3.googleusercontent.com/ok", []byte{0x89, 'P', 'N', 'G'}, "image/png; charset=binary")

	cases := []struct {
		url    string
		wantCT string
	}{
		{"https://lh3.googleusercontent.com/evil", "application/octet-stream"},
		{"https://lh3.googleusercontent.com/svg", "application/octet-stream"},
		{"https://lh3.googleusercontent.com/ok", "image/png"},
	}
	for _, tc := range cases {
		req := httptest.NewRequest(http.MethodGet, "/v1/library/image?url="+tc.url, nil)
		rec := httptest.NewRecorder()
		srv.handleProxyLibraryImage(rec, req)
		if rec.Code != http.StatusOK {
			t.Fatalf("%s expected status 200, got=%d", tc.url, rec.Code)
		}
		if got := rec.Header().Get("Content-Type"); got != tc.wantCT {
			t.Fatalf("%s Content-Type mismatch: got=%q want=%q", tc.url, got, tc.wantCT)
		}
		if got := rec.Header().Get("X-Content-Type-Options"); got != "nosniff" {
			t.Fatalf("missing X-Content-Type-Options=nosniff: got=%q", got)
		}
	}
}

type roundTripFunc func(*http.Request) (*http.Response, error)

func (f roundTripFunc) RoundTrip(req *http.Request) (*http.Response, error) {
	return f(req)
}

func buildProcessQueryGRPCFrame(convID, reqID, respID, text, thoughts string, treeCompleted bool) []byte {
	const extClientGenerateRespStream uint32 = 1003

	mr := proto.NewBuilder()
	mr.AppendString(1, respID)
	if text != "" {
		dt := proto.NewBuilder()
		dt.AppendString(1, text)
		mr.AppendMessage(2, dt.Bytes())
	}
	if thoughts != "" {
		thDt := proto.NewBuilder()
		thDt.AppendString(1, thoughts)
		th := proto.NewBuilder()
		th.AppendMessage(1, thDt.Bytes())
		mr.AppendMessage(12, th.Bytes())
	}
	if treeCompleted {
		mr.AppendInt32(19, proto.CompletenessComplete)
	} else {
		mr.AppendInt32(19, proto.CompletenessPartial)
	}

	ids := proto.NewBuilder()
	ids.AppendString(1, convID)
	ids.AppendString(2, reqID)

	cgr := proto.NewBuilder()
	cgr.AppendMessage(1, mr.Bytes())
	cgr.AppendMessage(2, ids.Bytes())
	if treeCompleted {
		cgr.AppendBool(9, true)
	}

	stream := proto.NewBuilder()
	stream.AppendMessage(1, cgr.Bytes())

	respFrame := proto.NewBuilder()
	respFrame.AppendMessage(extClientGenerateRespStream, stream.Bytes())
	return robin.FrameGRPC(respFrame.Bytes())
}

type sseEvent struct {
	Event string
	Data  string
}

func readNextSSEEvent(r *bufio.Reader) (sseEvent, error) {
	var ev sseEvent
	for {
		line, err := r.ReadString('\n')
		if err != nil {
			if errors.Is(err, io.EOF) && (ev.Event != "" || ev.Data != "") {
				return ev, nil
			}
			return sseEvent{}, err
		}
		line = strings.TrimRight(line, "\r\n")
		if line == "" {
			if ev.Event != "" || ev.Data != "" {
				return ev, nil
			}
			continue
		}
		if strings.HasPrefix(line, ":") {
			continue
		}
		if strings.HasPrefix(line, "event:") {
			ev.Event = strings.TrimSpace(strings.TrimPrefix(line, "event:"))
		} else if strings.HasPrefix(line, "data:") {
			ev.Data = strings.TrimSpace(strings.TrimPrefix(line, "data:"))
		}
	}
}

func TestHandleChatStreamSSEIncrementalAndDone(t *testing.T) {
	var bodyBuf bytes.Buffer
	bodyBuf.Write(buildProcessQueryGRPCFrame("c_sse_1", "r_sse_1", "rc_1", "Hello", "Thought 1", false))
	bodyBuf.Write(buildProcessQueryGRPCFrame("c_sse_1", "r_sse_1", "rc_1", "Hello world", "Thought 1 -> Thought 2", false))
	bodyBuf.Write(buildProcessQueryGRPCFrame("c_sse_1", "r_sse_1", "rc_1", "Replaced body", "Thought 1 -> Thought 2", false))
	bodyBuf.Write(buildProcessQueryGRPCFrame("c_sse_1", "r_sse_1", "rc_1", "Replaced body!", "Thought 1 -> Thought 2", true))

	cli := newTestRobinClient(t, roundTripFunc(func(req *http.Request) (*http.Response, error) {
		hdr := make(http.Header)
		hdr.Set("Content-Type", "application/grpc")
		hdr.Set("Grpc-Status", "0")
		return &http.Response{
			StatusCode: http.StatusOK,
			Header:     hdr,
			Body:       io.NopCloser(bytes.NewReader(bodyBuf.Bytes())),
		}, nil
	}), nil)

	srv := NewServer(&config.Config{DeviceID: "TEST-DEV-SSE"}, cli, filepath.Join(t.TempDir(), "s.sock"))
	req := httptest.NewRequest(http.MethodPost, "/v1/chat/stream", strings.NewReader(`{"text":"Say hello"}`))
	rec := httptest.NewRecorder()
	srv.handleChatStream(rec, req)

	if rec.Code != http.StatusOK {
		t.Fatalf("expected SSE status 200, got=%d body=%s", rec.Code, rec.Body.String())
	}
	if ct := rec.Header().Get("Content-Type"); ct != "text/event-stream" {
		t.Fatalf("SSE Content-Type mismatch: got=%q", ct)
	}

	br := bufio.NewReader(rec.Body)
	var chunks []proto.ChatStreamChunk
	var doneChunk *proto.ChatStreamChunk
	for {
		ev, err := readNextSSEEvent(br)
		if errors.Is(err, io.EOF) {
			break
		}
		if err != nil {
			t.Fatalf("SSE parse failed: %v", err)
		}
		var ch proto.ChatStreamChunk
		if err := json.Unmarshal([]byte(ev.Data), &ch); err != nil {
			t.Fatalf("SSE JSON decode failed (event=%s data=%s): %v", ev.Event, ev.Data, err)
		}
		switch ev.Event {
		case "chunk":
			chunks = append(chunks, ch)
		case "done":
			c := ch
			doneChunk = &c
		default:
			t.Fatalf("unexpected SSE event: %s (%s)", ev.Event, ev.Data)
		}
	}

	if len(chunks) != 4 {
		t.Fatalf("expected 4 chunk events, got=%d (%+v)", len(chunks), chunks)
	}
	// 1) First chunk: prefix growth -> omit Text/Thoughts, send only Delta/ThoughtsDelta.
	if chunks[0].Text != "" || chunks[0].Delta != "Hello" || chunks[0].Thoughts != "" || chunks[0].ThoughtsDelta != "Thought 1" {
		t.Fatalf("chunk 1 delta mismatch: %+v", chunks[0])
	}
	// 2) Second chunk: prefix growth -> send only deltas.
	if chunks[1].Text != "" || chunks[1].Delta != " world" || chunks[1].Thoughts != "" || chunks[1].ThoughtsDelta != " -> Thought 2" {
		t.Fatalf("chunk 2 delta mismatch: %+v", chunks[1])
	}
	// 3) Third chunk: non-prefix replacement -> keep full Text, clear Delta.
	if chunks[2].Text != "Replaced body" || chunks[2].Delta != "" {
		t.Fatalf("chunk 3 non-prefix replacement mismatch: %+v", chunks[2])
	}
	// 4) Fourth chunk: prefix growth after replacement -> send only deltas.
	if chunks[3].Text != "" || chunks[3].Delta != "!" {
		t.Fatalf("chunk 4 delta mismatch: %+v", chunks[3])
	}
	// 5) done event: delivers final full Text/Thoughts.
	if doneChunk == nil {
		t.Fatal("done SSE event missing")
	}
	if doneChunk.Text != "Replaced body!" || doneChunk.Thoughts != "Thought 1 -> Thought 2" || doneChunk.ConversationID != "c_sse_1" || !doneChunk.TreeCompleted {
		t.Fatalf("done full payload mismatch: %+v", doneChunk)
	}
}

type fakeRemoteController struct {
	mu           sync.Mutex
	status       RemoteStatusSnapshot
	ch           chan robin.ToolExecEvent
	unsubscribed atomic.Bool
	annotateFn   func(convID string, acts []proto.RemoteToolActivity)
	ensuredKeys  []string
	guard        *computeruse.Guard
	warm         []bool
	chromeKey    string
}

func (f *fakeRemoteController) RemoteStatus() RemoteStatusSnapshot {
	f.mu.Lock()
	defer f.mu.Unlock()
	return f.status
}

func (f *fakeRemoteController) SubscribeRemoteEvents() (<-chan robin.ToolExecEvent, func()) {
	return f.ch, func() {
		f.unsubscribed.Store(true)
	}
}

func (f *fakeRemoteController) SetRemoteEnabled(ctx context.Context, enabled bool) error { return nil }

func (f *fakeRemoteController) SyncRegistration(ctx context.Context) error { return nil }

func (f *fakeRemoteController) AddConnectedFolder(ctx context.Context, dir string) error {
	return nil
}

func (f *fakeRemoteController) RemoveConnectedFolder(ctx context.Context, dir string) error {
	return nil
}

func (f *fakeRemoteController) AnnotateToolActivities(convID string, acts []proto.RemoteToolActivity) {
	if f.annotateFn != nil {
		f.annotateFn(convID, acts)
	}
}

func (f *fakeRemoteController) ComputerUse() *computeruse.Guard { return f.guard }

func (f *fakeRemoteController) RunFastComputerUse(_ context.Context, prompt string, onText func(string) error) (string, error) {
	if prompt == "fail" {
		return "", errors.New("out of credits")
	}
	_ = onText("open")
	_ = onText("opened")
	return "opened", nil
}

func (f *fakeRemoteController) SetLiveKey(context.Context, string) error { return nil }

func (f *fakeRemoteController) SetChromeKey(key string) error {
	f.chromeKey = key
	return nil
}

func (f *fakeRemoteController) WarmFastComputerUse(on bool) { f.warm = append(f.warm, on) }

func (f *fakeRemoteController) UpdateComputerUse(ctx context.Context, patch computeruse.SettingsPatch) error {
	return f.guard.UpdateSettings(patch)
}

func (f *fakeRemoteController) EnsureProactiveSession(routingKey string) bool {
	f.mu.Lock()
	defer f.mu.Unlock()
	if strings.TrimSpace(routingKey) == "" {
		return false
	}
	f.ensuredKeys = append(f.ensuredKeys, routingKey)
	return true
}

func TestHandleEnsureRemoteSession(t *testing.T) {
	srv := NewServer(&config.Config{DeviceID: "DEV-REMOTE"}, nil, filepath.Join(t.TempDir(), "s.sock"))
	ctrl := &fakeRemoteController{ch: make(chan robin.ToolExecEvent, 2)}
	srv.SetRemoteController(ctrl)

	req := httptest.NewRequest(http.MethodPost, "/v1/remote/sessions/ensure", strings.NewReader(`{"routing_key":"c_ensure_1"}`))
	rec := httptest.NewRecorder()
	srv.httpSrv.Handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("status code mismatch: got=%d body=%s", rec.Code, rec.Body.String())
	}
	var out struct {
		OK         bool   `json:"ok"`
		RoutingKey string `json:"routing_key"`
	}
	if err := json.Unmarshal(rec.Body.Bytes(), &out); err != nil {
		t.Fatalf("failed to parse response: %v", err)
	}
	if !out.OK || out.RoutingKey != "c_ensure_1" {
		t.Fatalf("response mismatch: %+v", out)
	}
	ctrl.mu.Lock()
	gotKeys := append([]string(nil), ctrl.ensuredKeys...)
	ctrl.mu.Unlock()
	if len(gotKeys) != 1 || gotKeys[0] != "c_ensure_1" {
		t.Fatalf("EnsureProactiveSession call log mismatch: %+v", gotKeys)
	}
}

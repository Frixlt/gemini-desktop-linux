package punctual

import (
	"bufio"
	"context"
	"encoding/base64"
	"fmt"
	"io"
	"net/http"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/sam/gemini-remote-linux/internal/proto"
)

func TestParseWebChannelChunk(t *testing.T) {
	dispatch := proto.NewBuilder()
	dispatch.AppendString(1, "session_key_777")
	dispatch.AppendString(2, "routing_tok_888")

	wakeup := proto.NewBuilder()
	wakeup.AppendMessage(1, dispatch.Bytes())

	objPath := proto.NewBuilder()
	objPath.AppendString(4, "remote-tool-wakeup")

	objChange := proto.NewBuilder()
	objChange.AppendBytes(2, wakeup.Bytes())
	objChange.AppendMessage(6, objPath.Bytes())

	watchResp := proto.NewBuilder()
	watchResp.AppendMessage(2, objChange.Bytes())

	multiResp := proto.NewBuilder()
	multiResp.AppendInt64Always(1, 2)
	multiResp.AppendMessage(2, watchResp.Bytes())

	batch := proto.NewBuilder()
	batch.AppendMessage(1, multiResp.Bytes())

	b64 := base64.StdEncoding.EncodeToString(batch.Bytes())
	chunk := fmt.Sprintf(`[[0, ["c", "SID_12345", null, 8]], [1, ["%s"]]]`, b64)

	if sid := extractSID(chunk); sid != "SID_12345" {
		t.Fatalf("failed to extract SID: %s", sid)
	}

	aid, payloads, shouldStop := ParseWebChannelChunk(chunk)
	if aid != 1 || len(payloads) != 1 || shouldStop {
		t.Fatalf("chunk parse result mismatch: aid=%d, payloads=%d, stop=%v", aid, len(payloads), shouldStop)
	}

	changes, needsReconnect, err := proto.DecodeMultiWatchResponseBatch(payloads[0])
	if err != nil || len(changes) != 1 || needsReconnect {
		t.Fatalf("MultiWatchResponseBatch decode failed: %v, len=%d, reconnect=%v", err, len(changes), needsReconnect)
	}
	ev, err := proto.DecodeWakeUpPayload(changes[0].StreamID, changes[0].ObjectPath, changes[0].Payload)
	if err != nil {
		t.Fatalf("WakeUpPayload decode failed: %v", err)
	}
	if ev.SessionRoutingKey != "session_key_777" || ev.RoutingToken != "routing_tok_888" {
		t.Fatalf("decoded event mismatch: %+v", ev)
	}
}

func makeCheckpointChunk(aid int) string {
	watchResp := proto.NewBuilder()
	watchResp.AppendBytes(3, []byte{0x08, 0x01})
	multiResp := proto.NewBuilder()
	multiResp.AppendInt64Always(1, 1)
	multiResp.AppendMessage(2, watchResp.Bytes())
	batch := proto.NewBuilder()
	batch.AppendMessage(1, multiResp.Bytes())
	b64 := base64.StdEncoding.EncodeToString(batch.Bytes())
	return fmt.Sprintf("[[%d, [\"%s\"]]]\n", aid, b64)
}

func TestConsumeBackChannelZombiePunctualTimeout(t *testing.T) {
	pr, pw := io.Pipe()
	defer pw.Close()

	w := &Watcher{
		deviceID:        "DEV-1",
		readTimeout:     500 * time.Millisecond,
		punctualTimeout: 80 * time.Millisecond,
	}

	stopWriter := make(chan struct{})
	defer close(stopWriter)
	go func() {
		ticker := time.NewTicker(15 * time.Millisecond)
		defer ticker.Stop()
		aid := 1
		for {
			select {
			case <-stopWriter:
				return
			case <-ticker.C:
				chunk := fmt.Sprintf("[[%d, [\"noop\"]]]\n", aid)
				aid++
				if _, err := io.WriteString(pw, chunk); err != nil {
					return
				}
			}
		}
	}()

	var lastPunctual atomic.Int64
	lastPunctual.Store(time.Now().UnixNano())

	doneCh := make(chan error, 1)
	go func() {
		_, err := w.consumeBackChannel(context.Background(), pr, 0, &lastPunctual, func(context.Context, *proto.WakeUpEvent) {})
		doneCh <- err
	}()

	select {
	case err := <-doneCh:
		if err == nil || !strings.Contains(err.Error(), "zombie subscription") {
			t.Fatalf("expected Punctual zombie subscription timeout error, got=%v", err)
		}
	case <-time.After(450 * time.Millisecond):
		t.Fatal("Punctual watchdog did not fire on time while receiving noop frames")
	}
}

func TestConsumeBackChannelPunctualCheckpointKeepsAlive(t *testing.T) {
	pr, pw := io.Pipe()

	w := &Watcher{
		deviceID:        "DEV-1",
		readTimeout:     500 * time.Millisecond,
		punctualTimeout: 70 * time.Millisecond,
	}

	var lastPunctual atomic.Int64
	lastPunctual.Store(time.Now().UnixNano())

	doneCh := make(chan struct {
		aid int
		err error
	}, 1)
	go func() {
		aid, err := w.consumeBackChannel(context.Background(), pr, 0, &lastPunctual, func(context.Context, *proto.WakeUpEvent) {})
		doneCh <- struct {
			aid int
			err error
		}{aid: aid, err: err}
	}()

	// Must stay alive while sending Checkpoints every 25ms for 140ms (> 2x punctualTimeout of 70ms).
	for i := 1; i <= 6; i++ {
		if _, err := io.WriteString(pw, makeCheckpointChunk(i)); err != nil {
			t.Fatalf("Checkpoint write failed (watchdog exited early, step=%d): %v", i, err)
		}
		time.Sleep(25 * time.Millisecond)
	}
	_ = pw.Close()

	select {
	case res := <-doneCh:
		if res.err != io.EOF {
			t.Fatalf("expected io.EOF on clean close, got=%v", res.err)
		}
		if res.aid != 6 {
			t.Fatalf("last AID mismatch: got=%d, want=6", res.aid)
		}
	case <-time.After(500 * time.Millisecond):
		t.Fatal("consumeBackChannel did not return in time after pipe closed")
	}
}

type fakeTokenProvider struct {
	mu           sync.Mutex
	token        string
	refreshCount int
}

func (f *fakeTokenProvider) AccessToken(ctx context.Context) (string, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	return f.token, nil
}

func (f *fakeTokenProvider) ForceRefresh(ctx context.Context) (string, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.refreshCount++
	f.token = fmt.Sprintf("fresh-tok-%d", f.refreshCount)
	return f.token, nil
}

type roundTripFunc func(*http.Request) (*http.Response, error)

func (f roundTripFunc) RoundTrip(req *http.Request) (*http.Response, error) {
	return f(req)
}

func makeChooseServerResp(gsid string) []byte {
	b := proto.NewBuilder()
	b.AppendString(1, gsid)
	return b.Bytes()
}

func TestWatcher401TriggersForceRefreshAcrossChannels(t *testing.T) {
	tp := &fakeTokenProvider{token: "stale-0"}

	var chooseCalls, fwdCalls, backCalls atomic.Int32
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	w := &Watcher{
		authMgr:         tp,
		deviceID:        "DEV-1",
		baseURL:         "https://signaler.test",
		sessionMaxAge:   5 * time.Second,
		readTimeout:     time.Second,
		punctualTimeout: time.Second,
		httpClient: &http.Client{
			Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
				authHdr := req.Header.Get("Authorization")
				switch {
				case strings.HasSuffix(req.URL.Path, "/chooseServer"):
					n := chooseCalls.Add(1)
					if n == 1 {
						return &http.Response{
							StatusCode: http.StatusUnauthorized,
							Header:     make(http.Header),
							Body:       io.NopCloser(strings.NewReader("expired")),
						}, nil
					}
					if authHdr != "Bearer fresh-tok-1" {
						t.Errorf("chooseServer retry token mismatch: %q", authHdr)
					}
					return &http.Response{
						StatusCode: http.StatusOK,
						Header:     make(http.Header),
						Body:       io.NopCloser(strings.NewReader(string(makeChooseServerResp("GSID-1")))),
					}, nil

				case req.Method == http.MethodPost:
					n := fwdCalls.Add(1)
					if n == 1 {
						return &http.Response{
							StatusCode: http.StatusUnauthorized,
							Header:     make(http.Header),
							Body:       io.NopCloser(strings.NewReader("expired fwd")),
						}, nil
					}
					if authHdr != "Bearer fresh-tok-2" {
						t.Errorf("ForwardChannel retry token mismatch: %q", authHdr)
					}
					return &http.Response{
						StatusCode: http.StatusOK,
						Header:     make(http.Header),
						Body:       io.NopCloser(strings.NewReader(`[[0, ["c", "SID-OK", null, 8]]]`)),
					}, nil

				case req.Method == http.MethodGet:
					n := backCalls.Add(1)
					if n == 1 {
						return &http.Response{
							StatusCode: http.StatusUnauthorized,
							Header:     make(http.Header),
							Body:       io.NopCloser(strings.NewReader("expired back")),
						}, nil
					}
					if authHdr != "Bearer fresh-tok-3" {
						t.Errorf("BackChannel retry token mismatch: %q", authHdr)
					}
					cancel()
					return &http.Response{
						StatusCode: http.StatusOK,
						Header:     make(http.Header),
						Body:       io.NopCloser(strings.NewReader("")),
					}, nil
				default:
					t.Fatalf("unexpected request: %s %s", req.Method, req.URL.String())
					return nil, nil
				}
			}),
		},
	}

	_ = w.watchOnce(ctx, func(context.Context, *proto.WakeUpEvent) {})

	tp.mu.Lock()
	refreshes := tp.refreshCount
	tp.mu.Unlock()
	if refreshes != 3 {
		t.Fatalf("expected 3 ForceRefresh calls across chooseServer/ForwardChannel/BackChannel 401s: got=%d", refreshes)
	}
	if chooseCalls.Load() != 2 || fwdCalls.Load() != 2 || backCalls.Load() != 2 {
		t.Fatalf("per-stage 401 retry count mismatch: choose=%d fwd=%d back=%d", chooseCalls.Load(), fwdCalls.Load(), backCalls.Load())
	}
}

func TestReadBoundedLineEnforcesLimitAndTransportTimeouts(t *testing.T) {
	// 1) Verify lines exceeding the max length are rejected.
	r := bufio.NewReaderSize(strings.NewReader(strings.Repeat("a", 200)+"\n"), 32)
	if _, err := readBoundedLine(r, 128); err == nil || !strings.Contains(err.Error(), "line size exceeded") {
		t.Fatalf("expected error when line exceeds max length, got=%v", err)
	}

	// 2) Verify valid lines larger than buffer (32B) but within cap (256B) succeed.
	want := strings.Repeat("b", 100) + "\n"
	r2 := bufio.NewReaderSize(strings.NewReader(want), 32)
	got, err := readBoundedLine(r2, 256)
	if err != nil || got != want {
		t.Fatalf("failed to read valid multi-slice line: len=%d err=%v", len(got), err)
	}

	// 3) Verify NewWatcher Transport timeouts.
	w := NewWatcher(nil, "DEV-1")
	tr, ok := w.httpClient.Transport.(*http.Transport)
	if !ok {
		t.Fatalf("Transport must be of type *http.Transport")
	}
	if tr.DialContext == nil {
		t.Fatal("Transport.DialContext must be set")
	}
	if tr.ResponseHeaderTimeout != 30*time.Second {
		t.Fatalf("ResponseHeaderTimeout must be 30s: got=%v", tr.ResponseHeaderTimeout)
	}
}

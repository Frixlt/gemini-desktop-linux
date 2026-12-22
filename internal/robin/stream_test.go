package robin

import (
	"context"
	"crypto/tls"
	"io"
	"net/http"
	"net/http/httptest"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"golang.org/x/net/http2"

	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/mcp"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/tools"
)

func encodeConnectAck(connected bool, sessionID string) []byte {
	ack := proto.NewBuilder()
	ack.AppendBool(1, connected)
	if sessionID != "" {
		ack.AppendString(2, sessionID)
	}
	resp := proto.NewBuilder()
	resp.AppendMessage(1, ack.Bytes())
	return resp.Bytes()
}

func encodeToolCall(name, id string, args map[string]any) []byte {
	fc := proto.NewBuilder()
	fc.AppendString(1, name)
	if id != "" {
		fc.AppendString(2, id)
	}
	if len(args) > 0 {
		fc.AppendMessage(3, proto.EncodeStruct(args))
	}
	argsMsg := proto.NewBuilder()
	argsMsg.AppendMessage(1, fc.Bytes())
	resp := proto.NewBuilder()
	resp.AppendMessage(2, argsMsg.Bytes())
	return resp.Bytes()
}

func encodeSessionComplete(convID string) []byte {
	resp := proto.NewBuilder()
	resp.AppendMessage(3, nil)
	if convID != "" {
		resp.AppendString(5, convID)
	}
	return resp.Bytes()
}

func writeGRPCResponseFrame(w http.ResponseWriter, flusher http.Flusher, payload []byte) error {
	if _, err := w.Write(FrameGRPC(payload)); err != nil {
		return err
	}
	flusher.Flush()
	return nil
}

func newTestH2StreamClient(t *testing.T, handler http.HandlerFunc) (*Client, *httptest.Server) {
	t.Helper()
	srv := httptest.NewUnstartedServer(handler)
	srv.EnableHTTP2 = true
	srv.StartTLS()
	t.Cleanup(srv.Close)

	tr := &http2.Transport{
		TLSClientConfig: &tls.Config{
			InsecureSkipVerify: true,
			NextProtos:         []string{"h2"},
		},
	}
	t.Cleanup(tr.CloseIdleConnections)

	cfg := &config.Config{
		DeviceID:   "TEST-DEVICE-STREAM",
		DeviceName: "TestLinux",
	}
	mcpReg := mcp.NewRegistry(cfg)
	t.Cleanup(mcpReg.Close)
	exec := tools.NewExecutor(cfg, nil, nil, mcpReg)
	t.Cleanup(exec.Close)

	cli := &Client{
		cfg:                cfg,
		executor:           exec,
		mcpReg:             mcpReg,
		h2Client:           &http.Client{Transport: tr},
		sessionID:          "test-session",
		remoteToolEndpoint: srv.URL + PathExecuteTools,
		accessTokenFn: func(ctx context.Context) (string, error) {
			return "test-token", nil
		},
	}
	return cli, srv
}

func TestActiveTurnDefersRolloverUntilSessionComplete(t *testing.T) {
	var streamCount atomic.Int32
	var clientHalfClosed atomic.Bool
	var secondStreamOpened atomic.Bool

	cli, _ := newTestH2StreamClient(t, func(w http.ResponseWriter, r *http.Request) {
		flusher, ok := w.(http.Flusher)
		if !ok {
			http.Error(w, "no flusher", http.StatusInternalServerError)
			return
		}
		w.Header().Set("Content-Type", "application/grpc")
		w.Header().Set("Trailer", "Grpc-Status")
		w.WriteHeader(http.StatusOK)
		flusher.Flush()

		n := streamCount.Add(1)
		// Read initial connect frame
		if _, err := ReadGRPCFrame(r.Body); err != nil {
			t.Errorf("stream %d failed to read connect frame: %v", n, err)
			return
		}

		if n == 1 {
			_ = writeGRPCResponseFrame(w, flusher, encodeConnectAck(true, "c_turn13"))
			// Turn start: send list_mcp tool call
			_ = writeGRPCResponseFrame(w, flusher, encodeToolCall("list_mcp", "", nil))
			// Wait for client tool response frame
			if _, err := ReadGRPCFrame(r.Body); err != nil {
				t.Errorf("failed to receive tool result frame: %v", err)
				return
			}
			// Wait 180ms past the rollover interval (90ms) — client must not close during an active turn.
			time.Sleep(180 * time.Millisecond)
			if err := writeGRPCResponseFrame(w, flusher, encodeSessionComplete("c_turn13")); err != nil {
				t.Errorf("failed to send SessionComplete (rollover closed stream during active turn): %v", err)
				return
			}
			// Verify client sends half-close (EOF) first and closes gracefully
			if _, err := io.ReadAll(r.Body); err == nil {
				clientHalfClosed.Store(true)
			}
			w.Header().Set("Grpc-Status", "0")
			return
		}

		// Second stream returns session end (connected=false) to exit the overall session loop.
		secondStreamOpened.Store(true)
		_ = writeGRPCResponseFrame(w, flusher, encodeConnectAck(false, "c_turn13"))
		w.Header().Set("Grpc-Status", "0")
	})

	cli.rolloverInterval = 90 * time.Millisecond
	cli.activeTurnRolloverGrace = 600 * time.Millisecond
	cli.gracefulCloseTimeout = 500 * time.Millisecond
	cli.gracefulReconnectDelay = 30 * time.Millisecond
	cli.forcedReconnectDelay = 200 * time.Millisecond
	cli.shortStreamThreshold = 10 * time.Millisecond

	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()

	if err := cli.ExecuteRemoteToolsSessionWithHooks(ctx, "c_turn13", "tok_1", SessionHooks{}); err != nil {
		t.Fatalf("session execution error: %v", err)
	}
	if !clientHalfClosed.Load() {
		t.Fatal("client forcibly closed stream without half-close (EOF) after SessionComplete")
	}
	if !secondStreamOpened.Load() {
		t.Fatal("follow-up stream was not opened after SessionComplete")
	}
	if got := streamCount.Load(); got != 2 {
		t.Fatalf("expected exactly 2 connections (initial + 1 renewal) without duplicate rollover during active turn: got=%d", got)
	}
}

func TestDeferredRolloverGraceTimeoutFallback(t *testing.T) {
	var halfClosed atomic.Bool

	cli, _ := newTestH2StreamClient(t, func(w http.ResponseWriter, r *http.Request) {
		flusher := w.(http.Flusher)
		w.Header().Set("Content-Type", "application/grpc")
		w.Header().Set("Trailer", "Grpc-Status")
		w.WriteHeader(http.StatusOK)
		flusher.Flush()

		if _, err := ReadGRPCFrame(r.Body); err != nil {
			return
		}
		_ = writeGRPCResponseFrame(w, flusher, encodeConnectAck(true, "c_stuck"))
		_ = writeGRPCResponseFrame(w, flusher, encodeToolCall("list_mcp", "", nil))
		if _, err := ReadGRPCFrame(r.Body); err != nil {
			return
		}
		// Without sending SessionComplete, wait for the client's deferred rollover grace expiry (half-close).
		if _, err := io.ReadAll(r.Body); err == nil {
			halfClosed.Store(true)
		}
		w.Header().Set("Grpc-Status", "0")
	})

	cli.rolloverInterval = 60 * time.Millisecond
	cli.activeTurnRolloverGrace = 100 * time.Millisecond
	cli.gracefulCloseTimeout = 400 * time.Millisecond

	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()

	start := time.Now()
	res := cli.runSingleRemoteToolStream(ctx, "c_stuck", "", SessionHooks{})
	elapsed := time.Since(start)

	if res.outcome != streamRenewAcrossTurns {
		t.Fatalf("expected streamRenewAcrossTurns after grace expiry: got=%v err=%v", res.outcome, res.err)
	}
	if !res.gracefulEOF || !halfClosed.Load() {
		t.Fatalf("expected graceful half-close shutdown on grace expiry: gracefulEOF=%v halfClosed=%v", res.gracefulEOF, halfClosed.Load())
	}
	if elapsed < 140*time.Millisecond {
		t.Fatalf("closed prematurely before rollover (60ms) + grace (100ms): elapsed=%v", elapsed)
	}
}

func TestForcedCloseUsesLongerReconnectCooldown(t *testing.T) {
	var mu sync.Mutex
	var connectTimes []time.Time
	releaseFirst := make(chan struct{})
	defer close(releaseFirst)

	cli, _ := newTestH2StreamClient(t, func(w http.ResponseWriter, r *http.Request) {
		flusher := w.(http.Flusher)
		w.Header().Set("Content-Type", "application/grpc")
		w.Header().Set("Trailer", "Grpc-Status")
		w.WriteHeader(http.StatusOK)
		flusher.Flush()

		mu.Lock()
		connectTimes = append(connectTimes, time.Now())
		idx := len(connectTimes)
		mu.Unlock()

		if _, err := ReadGRPCFrame(r.Body); err != nil {
			return
		}
		if idx == 1 {
			_ = writeGRPCResponseFrame(w, flusher, encodeConnectAck(true, "c_forced"))
			// Hold the response stream open without sending EOF even after half-close to trigger forced close (gracefulEOF=false).
			select {
			case <-r.Context().Done():
			case <-releaseFirst:
			}
			return
		}
		_ = writeGRPCResponseFrame(w, flusher, encodeConnectAck(false, "c_forced"))
		w.Header().Set("Grpc-Status", "0")
	})

	cli.rolloverInterval = 60 * time.Millisecond
	cli.gracefulCloseTimeout = 80 * time.Millisecond
	cli.gracefulReconnectDelay = 20 * time.Millisecond
	cli.forcedReconnectDelay = 220 * time.Millisecond
	cli.shortStreamThreshold = 10 * time.Millisecond

	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()

	if err := cli.ExecuteRemoteToolsSessionWithHooks(ctx, "c_forced", "", SessionHooks{}); err != nil {
		t.Fatalf("session execution error: %v", err)
	}

	mu.Lock()
	defer mu.Unlock()
	if len(connectTimes) != 2 {
		t.Fatalf("expected 2 total connections: got=%d", len(connectTimes))
	}
	gap := connectTimes[1].Sub(connectTimes[0])
	// Approximately rollover(60ms) + gracefulCloseTimeout(80ms) + forcedReconnectDelay(220ms) = 360ms minimum
	if gap < 300*time.Millisecond {
		t.Fatalf("insufficient reconnect cooldown (forcedReconnectDelay) after forced close: gap=%v", gap)
	}
}

func TestRefreshChRefreshesOnlyWhenIdle(t *testing.T) {
	t.Run("idle_state_gracefully_closes_and_renews_immediately", func(t *testing.T) {
		var halfClosed atomic.Bool
		connectedCh := make(chan struct{})

		cli, _ := newTestH2StreamClient(t, func(w http.ResponseWriter, r *http.Request) {
			flusher := w.(http.Flusher)
			w.Header().Set("Content-Type", "application/grpc")
			w.Header().Set("Trailer", "Grpc-Status")
			w.WriteHeader(http.StatusOK)
			flusher.Flush()

			if _, err := ReadGRPCFrame(r.Body); err != nil {
				return
			}
			_ = writeGRPCResponseFrame(w, flusher, encodeConnectAck(true, "c_hint_idle"))
			close(connectedCh)
			if _, err := io.ReadAll(r.Body); err == nil {
				halfClosed.Store(true)
			}
			w.Header().Set("Grpc-Status", "0")
		})

		cli.rolloverInterval = 5 * time.Second
		cli.gracefulCloseTimeout = 400 * time.Millisecond

		refreshCh := make(chan struct{}, 1)
		go func() {
			<-connectedCh
			refreshCh <- struct{}{}
		}()

		ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
		defer cancel()

		res := cli.runSingleRemoteToolStream(ctx, "c_hint_idle", "", SessionHooks{RefreshCh: refreshCh})
		if res.outcome != streamRenewAcrossTurns || !res.fromHintRefresh || !res.gracefulEOF || !halfClosed.Load() {
			t.Fatalf("idle hint renewal result mismatch: %+v halfClosed=%v", res, halfClosed.Load())
		}
	})

	t.Run("ignores_RefreshCh_during_active_turn", func(t *testing.T) {
		toolDoneCh := make(chan struct{})
		refreshSent := make(chan struct{})

		cli, _ := newTestH2StreamClient(t, func(w http.ResponseWriter, r *http.Request) {
			flusher := w.(http.Flusher)
			w.Header().Set("Content-Type", "application/grpc")
			w.Header().Set("Trailer", "Grpc-Status")
			w.WriteHeader(http.StatusOK)
			flusher.Flush()

			if _, err := ReadGRPCFrame(r.Body); err != nil {
				return
			}
			_ = writeGRPCResponseFrame(w, flusher, encodeConnectAck(true, "c_hint_active"))
			_ = writeGRPCResponseFrame(w, flusher, encodeToolCall("list_mcp", "", nil))
			if _, err := ReadGRPCFrame(r.Body); err != nil {
				t.Errorf("failed to receive tool result: %v", err)
				return
			}
			close(toolDoneCh)
			<-refreshSent
			time.Sleep(80 * time.Millisecond)
			if err := writeGRPCResponseFrame(w, flusher, encodeSessionComplete("c_hint_active")); err != nil {
				t.Errorf("RefreshCh closed stream during active turn: %v", err)
				return
			}
			_, _ = io.ReadAll(r.Body)
			w.Header().Set("Grpc-Status", "0")
		})

		cli.rolloverInterval = 5 * time.Second
		cli.gracefulCloseTimeout = 400 * time.Millisecond

		refreshCh := make(chan struct{}, 1)
		go func() {
			<-toolDoneCh
			refreshCh <- struct{}{}
			close(refreshSent)
		}()

		ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
		defer cancel()

		res := cli.runSingleRemoteToolStream(ctx, "c_hint_active", "", SessionHooks{RefreshCh: refreshCh})
		if res.outcome != streamRenewAcrossTurns || res.fromHintRefresh || !res.gracefulEOF {
			t.Fatalf("must ignore RefreshCh during active turn and close on SessionComplete: %+v", res)
		}
	})
}

func TestCanParallelizeToolBatch(t *testing.T) {
	if canParallelizeToolBatch([]proto.RemoteFunctionCall{{Name: "client:read_file"}}) {
		t.Fatal("single call must not be treated as a parallel batch")
	}
	if !canParallelizeToolBatch([]proto.RemoteFunctionCall{
		{Name: "client:view_file"},
		{Name: "grep_search"},
		{Name: "client:list_dir"},
	}) {
		t.Fatal("multiple read-only calls should be eligible for parallel execution")
	}
	if canParallelizeToolBatch([]proto.RemoteFunctionCall{
		{Name: "client:view_file"},
		{Name: "client:replace_file_content"},
	}) {
		t.Fatal("batch containing a write tool must run sequentially")
	}
	if canParallelizeToolBatch([]proto.RemoteFunctionCall{
		{Name: "client:run_command"},
		{Name: "client:read_file"},
	}) {
		t.Fatal("batch containing a shell command must run sequentially")
	}
}

func TestExecuteRemoteToolsProactiveRetriesUntilSessionReady(t *testing.T) {
	var attempts atomic.Int32
	cli, _ := newTestH2StreamClient(t, func(w http.ResponseWriter, r *http.Request) {
		n := attempts.Add(1)
		flusher := w.(http.Flusher)
		w.Header().Set("Content-Type", "application/grpc")
		w.Header().Set("Trailer", "Grpc-Status")
		w.WriteHeader(http.StatusOK)
		flusher.Flush()

		if _, err := ReadGRPCFrame(r.Body); err != nil {
			return
		}
		if n == 1 {
			// First attempt returns server session not registered (connected=false)
			_ = writeGRPCResponseFrame(w, flusher, encodeConnectAck(false, ""))
			w.Header().Set("Grpc-Status", "0")
			return
		}
		if n == 2 {
			// Second attempt returns NOT_FOUND (status=5)
			w.Header().Set("Grpc-Status", "5")
			return
		}
		if n == 3 {
			// Third attempt connects normally and completes the turn
			_ = writeGRPCResponseFrame(w, flusher, encodeConnectAck(true, "c_proactive"))
			_ = writeGRPCResponseFrame(w, flusher, encodeSessionComplete("c_proactive"))
			_, _ = io.ReadAll(r.Body)
			w.Header().Set("Grpc-Status", "0")
			return
		}
		// Confirm session end on multi-turn renewal connection after turn completion
		_ = writeGRPCResponseFrame(w, flusher, encodeConnectAck(false, ""))
		w.Header().Set("Grpc-Status", "0")
	})

	cli.proactiveRetryBaseDelay = 10 * time.Millisecond
	cli.gracefulReconnectDelay = 10 * time.Millisecond
	cli.forcedReconnectDelay = 10 * time.Millisecond
	cli.gracefulCloseTimeout = 200 * time.Millisecond

	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()

	if err := cli.ExecuteRemoteToolsSessionWithHooks(ctx, "c_proactive", "", SessionHooks{Proactive: true}); err != nil {
		t.Fatalf("proactive local session retry failed: %v", err)
	}
	if got := attempts.Load(); got != 4 {
		t.Fatalf("unexpected connection attempt count: got=%d want=4", got)
	}
}

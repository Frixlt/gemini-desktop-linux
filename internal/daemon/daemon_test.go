package daemon

import (
	"context"
	"errors"
	"github.com/sam/gemini-remote-linux/internal/auth"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

func TestHandleWakeUpPreservesHandshakeSession(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	var runCount atomic.Int32
	hintStarted := make(chan struct{})
	finishHint := make(chan struct{})
	hintDone := make(chan struct{})
	var hintCanceled atomic.Bool

	d := &Daemon{
		activeSessions: make(map[string]*sessionEntry),
		lastHintProbe:  make(map[string]time.Time),
		sessionRunner: func(sCtx context.Context, routingKey, routingToken string, hooks robin.SessionHooks) error {
			n := runCount.Add(1)
			if n == 1 {
				close(hintStarted)
				select {
				case <-sCtx.Done():
					hintCanceled.Store(true)
					return sCtx.Err()
				case <-finishHint:
					if hooks.OnToolCallStart != nil {
						hooks.OnToolCallStart()
					}
					if hooks.OnToolCallEnd != nil {
						hooks.OnToolCallEnd()
					}
					return nil
				}
			}
			return nil
		},
	}

	go func() {
		d.handleWakeUpEvent(ctx, &proto.WakeUpEvent{
			SessionRoutingKey: "c_race1",
			IsClientSyncHint:  true,
		})
		close(hintDone)
	}()

	<-hintStarted

	// A WakeUp arriving immediately after a hint session starts must preserve the existing session without canceling it.
	d.handleWakeUpEvent(ctx, &proto.WakeUpEvent{
		SessionRoutingKey: "c_race1",
		RoutingToken:      "tok_first",
	})

	if hintCanceled.Load() {
		t.Fatal("hint session in initial handshake was canceled by follow-up WakeUp")
	}
	if got := runCount.Load(); got != 1 {
		t.Fatalf("session run count mismatch: got=%d, want=1", got)
	}

	close(finishHint)
	<-hintDone

	if got := runCount.Load(); got != 1 {
		t.Fatalf("unexpected rerun after session completed a tool call: runCount=%d", got)
	}
}

func TestHandleWakeUpResumesPendingAfterEarlyExit(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	var mu sync.Mutex
	var calls []string
	firstStarted := make(chan struct{})
	allowFirstExit := make(chan struct{})
	secondDone := make(chan struct{})

	d := &Daemon{
		activeSessions: make(map[string]*sessionEntry),
		lastHintProbe:  make(map[string]time.Time),
		sessionRunner: func(sCtx context.Context, routingKey, routingToken string, hooks robin.SessionHooks) error {
			mu.Lock()
			calls = append(calls, routingToken)
			idx := len(calls)
			mu.Unlock()
			if idx == 1 {
				close(firstStarted)
				<-allowFirstExit
				// Exit early without any tool call (simulating connected=false).
				return nil
			}
			close(secondDone)
			return nil
		},
	}

	doneFirstGoroutine := make(chan struct{})
	go func() {
		d.handleWakeUpEvent(ctx, &proto.WakeUpEvent{
			SessionRoutingKey: "c_early1",
			IsClientSyncHint:  true,
		})
		close(doneFirstGoroutine)
	}()

	<-firstStarted
	d.handleWakeUpEvent(ctx, &proto.WakeUpEvent{
		SessionRoutingKey: "c_early1",
		RoutingToken:      "tok_pending_99",
	})
	close(allowFirstExit)

	select {
	case <-secondDone:
	case <-time.After(time.Second):
		t.Fatal("pending WakeUp (tok_pending_99) was not resumed after early exit of hint session")
	}
	<-doneFirstGoroutine

	mu.Lock()
	defer mu.Unlock()
	if len(calls) != 2 || calls[0] != "" || calls[1] != "tok_pending_99" {
		t.Fatalf("run token history mismatch: %v", calls)
	}
}

func TestHandleWakeUpReplacesIdleSession(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	enteredIdle := make(chan struct{})
	firstCanceled := make(chan struct{})
	secondDone := make(chan struct{})
	var mu sync.Mutex
	var calls []string

	d := &Daemon{
		activeSessions: make(map[string]*sessionEntry),
		lastHintProbe:  make(map[string]time.Time),
		sessionRunner: func(sCtx context.Context, routingKey, routingToken string, hooks robin.SessionHooks) error {
			mu.Lock()
			calls = append(calls, routingToken)
			idx := len(calls)
			mu.Unlock()
			if idx == 1 {
				if hooks.OnToolCallStart != nil {
					hooks.OnToolCallStart()
				}
				if hooks.OnToolCallEnd != nil {
					hooks.OnToolCallEnd()
				}
				if hooks.OnIdle != nil {
					hooks.OnIdle(true)
				}
				close(enteredIdle)
				<-sCtx.Done()
				close(firstCanceled)
				return sCtx.Err()
			}
			close(secondDone)
			return nil
		},
	}

	go d.handleWakeUpEvent(ctx, &proto.WakeUpEvent{
		SessionRoutingKey: "c_idle1",
		RoutingToken:      "tok_turn1",
	})

	<-enteredIdle

	go d.handleWakeUpEvent(ctx, &proto.WakeUpEvent{
		SessionRoutingKey: "c_idle1",
		RoutingToken:      "tok_turn2",
	})

	select {
	case <-firstCanceled:
	case <-time.After(time.Second):
		t.Fatal("idle session was not canceled when a new WakeUp arrived")
	}
	select {
	case <-secondDone:
	case <-time.After(time.Second):
		t.Fatal("new WakeUp session did not run after replacing idle session")
	}

	mu.Lock()
	defer mu.Unlock()
	if len(calls) != 2 || calls[0] != "tok_turn1" || calls[1] != "tok_turn2" {
		t.Fatalf("execution order mismatch: %v", calls)
	}
}

func TestRegisterWithBackoffRecoversAndReportsPresence(t *testing.T) {
	var regAttempts atomic.Int32
	var presenceCalls atomic.Int32

	d := &Daemon{
		cfg:                &config.Config{},
		activeSessions:     make(map[string]*sessionEntry),
		lastHintProbe:      make(map[string]time.Time),
		subscribers:        make(map[chan robin.ToolExecEvent]struct{}),
		initialRetryDelays: []time.Duration{5 * time.Millisecond, 10 * time.Millisecond},
		registerDeviceFn: func(ctx context.Context) (*proto.RegisterDeviceResult, error) {
			n := regAttempts.Add(1)
			if n < 3 {
				return nil, errors.New("offline")
			}
			return &proto.RegisterDeviceResult{TargetSurface: 9, DeliveryAddress: "secret-addr"}, nil
		},
		reportPresenceFn: func(ctx context.Context) error {
			presenceCalls.Add(1)
			return nil
		},
	}

	ctx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()

	d.registerWithBackoff(ctx)

	if got := regAttempts.Load(); got != 3 {
		t.Fatalf("RegisterDevice retry count mismatch: got=%d want=3", got)
	}
	if got := presenceCalls.Load(); got != 1 {
		t.Fatalf("expected 1 presence report after successful registration: got=%d", got)
	}
	if d.RemoteStatus().LastSyncUnix == 0 {
		t.Fatal("expected LastSyncUnix to be updated after successful registration")
	}
}

func TestSessionSeqIsolatedPerDaemonInstance(t *testing.T) {
	d1 := &Daemon{
		activeSessions: make(map[string]*sessionEntry),
		lastHintProbe:  make(map[string]time.Time),
	}
	d2 := &Daemon{
		activeSessions: make(map[string]*sessionEntry),
		lastHintProbe:  make(map[string]time.Time),
	}

	var wg sync.WaitGroup
	for i := 0; i < 4; i++ {
		wg.Add(2)
		go func(k string) {
			defer wg.Done()
			_, e, ok := d1.acquireWakeUpSession(context.Background(), k, "t")
			if ok {
				d1.releaseSession(k, e.id)
			}
		}("rk-a-" + string(rune('0'+i)))
		go func(k string) {
			defer wg.Done()
			_, e, ok := d2.acquireWakeUpSession(context.Background(), k, "t")
			if ok {
				d2.releaseSession(k, e.id)
			}
		}("rk-b-" + string(rune('0'+i)))
	}
	wg.Wait()

	if d1.sessionSeq.Load() != 4 || d2.sessionSeq.Load() != 4 {
		t.Fatalf("expected per-instance sessionSeq to independently be 4: d1=%d d2=%d", d1.sessionSeq.Load(), d2.sessionSeq.Load())
	}
}

func TestDaemonCloseIdempotent(t *testing.T) {
	cfg := &config.Config{
		DeviceID:   "TEST-DEV-CLOSE",
		DeviceName: "TestLinux",
	}
	d := New(cfg, auth.NewManager())
	if d.executor == nil || d.mcpReg == nil {
		t.Fatal("New() must store executor and mcpReg on the Daemon struct")
	}

	var wg sync.WaitGroup
	for i := 0; i < 4; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			d.Close()
		}()
	}
	wg.Wait()
	// Must be idempotent without panicking on repeated calls or instances with nil fields.
	d.Close()
	(&Daemon{}).Close()
	var nilDaemon *Daemon
	nilDaemon.Close()
}

func TestRenderSystemdUserServiceUnitEscaping(t *testing.T) {
	exePath := `/opt/my "quoted"\dir/100%bin/gemini-remote`
	pathEnv := `/usr/local/bin:/home/user/dir with space:/opt/a"b\c%d` + "\nInjected=1"

	unit := renderSystemdUserServiceUnit(exePath, pathEnv)

	wantExec := `ExecStart="/opt/my \"quoted\"\\dir/100%%bin/gemini-remote" serve`
	if !strings.Contains(unit, wantExec) {
		t.Fatalf("ExecStart escaping mismatch:\nwant=%s\ngot:\n%s", wantExec, unit)
	}
	wantEnv := `Environment="PATH=/usr/local/bin:/home/user/dir with space:/opt/a\"b\\c%%dInjected=1"`
	if !strings.Contains(unit, wantEnv) {
		t.Fatalf("Environment PATH escaping mismatch:\nwant=%s\ngot:\n%s", wantEnv, unit)
	}
	if strings.Contains(unit, "\nInjected=1") {
		t.Fatalf("newline character was injected as a unit directive:\n%s", unit)
	}
}

func TestIdleHintWatchdogTriggersRefreshOnSilentStream(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	enteredIdle := make(chan struct{})
	refreshReceived := make(chan struct{}, 2)

	d := &Daemon{
		activeSessions:       make(map[string]*sessionEntry),
		lastHintProbe:        make(map[string]time.Time),
		hintRecoveryDelay:    60 * time.Millisecond,
		hintRecoveryMinIdle:  20 * time.Millisecond,
		hintRecoveryCooldown: 500 * time.Millisecond,
		sessionRunner: func(sCtx context.Context, routingKey, routingToken string, hooks robin.SessionHooks) error {
			if hooks.OnIdle != nil {
				hooks.OnIdle(true)
			}
			close(enteredIdle)
			for {
				select {
				case <-sCtx.Done():
					return sCtx.Err()
				case <-hooks.RefreshCh:
					refreshReceived <- struct{}{}
				}
			}
		},
	}

	done := make(chan struct{})
	go func() {
		d.handleWakeUpEvent(ctx, &proto.WakeUpEvent{
			SessionRoutingKey: "c_ghost1",
			RoutingToken:      "tok_1",
		})
		close(done)
	}()

	<-enteredIdle
	// Wait past minIdle (20ms), then simulate receiving 4 consecutive ClientSync hints.
	time.Sleep(35 * time.Millisecond)
	for i := 0; i < 4; i++ {
		d.handleWakeUpEvent(ctx, &proto.WakeUpEvent{
			SessionRoutingKey: "c_ghost1",
			IsClientSyncHint:  true,
		})
	}

	select {
	case <-refreshReceived:
	case <-time.After(time.Second):
		t.Fatal("expected RefreshCh signal after no response to ClientSync hint on idle stream")
	}

	// Additional hints within the cooldown window must not trigger duplicates.
	d.handleWakeUpEvent(ctx, &proto.WakeUpEvent{
		SessionRoutingKey: "c_ghost1",
		IsClientSyncHint:  true,
	})
	select {
	case <-refreshReceived:
		t.Fatal("RefreshCh fired twice for duplicate hints within cooldown")
	case <-time.After(150 * time.Millisecond):
	}

	cancel()
	<-done
}

package daemon

import (
	"context"
	"errors"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

func TestIdleHintWatchdogCanceledWhenToolCallArrives(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	enteredIdle := make(chan struct{})
	triggerTool := make(chan struct{})
	refreshReceived := make(chan struct{}, 1)

	d := &Daemon{
		activeSessions:       make(map[string]*sessionEntry),
		lastHintProbe:        make(map[string]time.Time),
		hintRecoveryDelay:    100 * time.Millisecond,
		hintRecoveryMinIdle:  10 * time.Millisecond,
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
				case <-triggerTool:
					if hooks.OnToolCallStart != nil {
						hooks.OnToolCallStart()
					}
					if hooks.OnToolCallEnd != nil {
						hooks.OnToolCallEnd()
					}
				case <-hooks.RefreshCh:
					refreshReceived <- struct{}{}
				}
			}
		},
	}

	done := make(chan struct{})
	go func() {
		d.handleWakeUpEvent(ctx, &proto.WakeUpEvent{
			SessionRoutingKey: "c_healthy1",
			RoutingToken:      "tok_1",
		})
		close(done)
	}()

	<-enteredIdle
	time.Sleep(25 * time.Millisecond)
	d.handleWakeUpEvent(ctx, &proto.WakeUpEvent{
		SessionRoutingKey: "c_healthy1",
		IsClientSyncHint:  true,
	})

	// Tool call arrives normally before watchdog expiration (100ms).
	time.Sleep(30 * time.Millisecond)
	close(triggerTool)

	select {
	case <-refreshReceived:
		t.Fatal("idle hint watchdog fired RefreshCh even though a tool call arrived normally")
	case <-time.After(180 * time.Millisecond):
	}

	cancel()
	<-done
}

func TestIdleHintWatchdogIgnoresImmediatePostTurnSyncHint(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	enteredIdle := make(chan struct{})
	refreshReceived := make(chan struct{}, 1)

	d := &Daemon{
		activeSessions:       make(map[string]*sessionEntry),
		lastHintProbe:        make(map[string]time.Time),
		hintRecoveryDelay:    50 * time.Millisecond,
		hintRecoveryMinIdle:  200 * time.Millisecond,
		hintRecoveryCooldown: 500 * time.Millisecond,
		sessionRunner: func(sCtx context.Context, routingKey, routingToken string, hooks robin.SessionHooks) error {
			if hooks.OnIdle != nil {
				hooks.OnIdle(true)
			}
			close(enteredIdle)
			select {
			case <-sCtx.Done():
				return sCtx.Err()
			case <-hooks.RefreshCh:
				refreshReceived <- struct{}{}
				<-sCtx.Done()
				return sCtx.Err()
			}
		},
	}

	done := make(chan struct{})
	go func() {
		d.handleWakeUpEvent(ctx, &proto.WakeUpEvent{
			SessionRoutingKey: "c_post_turn",
			RoutingToken:      "tok_1",
		})
		close(done)
	}()

	<-enteredIdle
	// End-of-turn sync hints arriving immediately after entering idle (< minIdle 200ms) must be ignored.
	d.handleWakeUpEvent(ctx, &proto.WakeUpEvent{
		SessionRoutingKey: "c_post_turn",
		IsClientSyncHint:  true,
	})

	select {
	case <-refreshReceived:
		t.Fatal("watchdog fired unnecessarily for sync hint immediately after turn end")
	case <-time.After(150 * time.Millisecond):
	}

	cancel()
	<-done
}

func TestEnsureProactiveSessionStartsOnceAndReuses(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	cfg := &config.Config{}
	cfg.SetRemoteEnabled(true)
	started := make(chan robin.SessionHooks, 2)
	var starts atomic.Int32
	d := &Daemon{
		cfg:            cfg,
		activeSessions: make(map[string]*sessionEntry),
		lastHintProbe:  make(map[string]time.Time),
		sessionRunner: func(sCtx context.Context, routingKey, routingToken string, hooks robin.SessionHooks) error {
			starts.Add(1)
			started <- hooks
			<-sCtx.Done()
			return sCtx.Err()
		},
	}
	d.setServeCtx(ctx)
	defer d.setServeCtx(nil)

	if !d.EnsureProactiveSession("c_local_1") {
		t.Fatal("failed to start first proactive session")
	}
	if !d.EnsureProactiveSession("c_local_1") {
		t.Fatal("failed to reuse duplicate proactive session")
	}

	select {
	case hooks := <-started:
		if !hooks.Proactive {
			t.Fatal("Proactive=true hook was not passed to proactive session")
		}
	case <-time.After(time.Second):
		t.Fatal("proactive session execution did not start")
	}
	time.Sleep(50 * time.Millisecond)
	if got := starts.Load(); got != 1 {
		t.Fatalf("duplicate call must reuse existing session: starts=%d", got)
	}

	d.cfg.SetRemoteEnabled(false)
	if d.EnsureProactiveSession("c_disabled") {
		t.Fatal("proactive session must be rejected when remote control is disabled")
	}
}

func TestDefaultPeriodicIntervals(t *testing.T) {
	d := &Daemon{}
	if got := d.getRegisterInterval(); got != 5*time.Minute {
		t.Fatalf("default RegisterDevice interval mismatch: got=%v want=%v", got, 5*time.Minute)
	}
	if defaultRegisterInterval != 5*time.Minute {
		t.Fatalf("defaultRegisterInterval mismatch: got=%v want=%v", defaultRegisterInterval, 5*time.Minute)
	}
	if got := d.getPresenceInterval(); got != 2*time.Minute {
		t.Fatalf("default ReportClientPresence interval mismatch: got=%v want=%v", got, 2*time.Minute)
	}
}

func TestPeriodicRegisterEmitsSyncEventAndSkipsWhenDisabled(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	cfg := &config.Config{}
	cfg.SetRemoteEnabled(true)

	var regCalls atomic.Int32
	d := &Daemon{
		cfg:              cfg,
		registerInterval: 15 * time.Millisecond,
		subscribers:      make(map[chan robin.ToolExecEvent]struct{}),
		registerDeviceFn: func(ctx context.Context) (*proto.RegisterDeviceResult, error) {
			regCalls.Add(1)
			return &proto.RegisterDeviceResult{TargetSurface: 1}, nil
		},
	}

	evCh, unsub := d.SubscribeRemoteEvents()
	defer unsub()

	done := make(chan struct{})
	go func() {
		d.runRegisterLoop(ctx)
		close(done)
	}()

	deadline := time.After(time.Second)
	gotSyncEvent := false
	for !gotSyncEvent {
		select {
		case ev := <-evCh:
			if ev.Phase == "status_changed" && ev.ToolName == "register_sync" {
				gotSyncEvent = true
			}
		case <-deadline:
			t.Fatal("register_sync status event was not emitted after periodic RegisterDevice succeeded")
		}
	}
	if d.RemoteStatus().LastSyncUnix == 0 {
		t.Fatal("LastSyncUnix must be updated after periodic RegisterDevice succeeds")
	}

	// No further re-registration should be called after remote control is disabled.
	d.cfgMu.Lock()
	d.cfg.SetRemoteEnabled(false)
	d.cfgMu.Unlock()
	time.Sleep(25 * time.Millisecond)
	countAfterDisable := regCalls.Load()
	time.Sleep(50 * time.Millisecond)
	if got := regCalls.Load(); got != countAfterDisable {
		t.Fatalf("periodic RegisterDevice was called while remote control was disabled: before=%d after=%d", countAfterDisable, got)
	}

	cancel()
	<-done
}

func TestPeriodicRegisterSkipsDuringInitialBackoff(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	cfg := &config.Config{}
	cfg.SetRemoteEnabled(true)

	var regCalls atomic.Int32
	var allowSuccess atomic.Bool
	firstAttemptSeen := make(chan struct{})
	var firstOnce sync.Once

	d := &Daemon{
		cfg:                cfg,
		initialRetryDelays: []time.Duration{200 * time.Millisecond},
		registerInterval:   15 * time.Millisecond,
		subscribers:        make(map[chan robin.ToolExecEvent]struct{}),
		registerDeviceFn: func(ctx context.Context) (*proto.RegisterDeviceResult, error) {
			regCalls.Add(1)
			firstOnce.Do(func() { close(firstAttemptSeen) })
			if !allowSuccess.Load() {
				return nil, errors.New("offline")
			}
			return &proto.RegisterDeviceResult{TargetSurface: 1}, nil
		},
		reportPresenceFn: func(ctx context.Context) error {
			return nil
		},
	}

	d.initialRegistering.Store(true)
	backoffDone := make(chan struct{})
	go func() {
		d.registerWithBackoff(ctx)
		close(backoffDone)
	}()

	loopDone := make(chan struct{})
	go func() {
		d.runRegisterLoop(ctx)
		close(loopDone)
	}()

	<-firstAttemptSeen
	// Even if registerTicker (15ms) fires multiple times during initial backoff wait (200ms), it must not trigger duplicate calls.
	time.Sleep(75 * time.Millisecond)
	if got := regCalls.Load(); got != 1 {
		t.Fatalf("registerTicker triggered duplicate RegisterDevice during initial backoff: got=%d want=1", got)
	}

	// Once initial registration succeeds and finishes, periodic re-registration must resume normally.
	allowSuccess.Store(true)
	select {
	case <-backoffDone:
	case <-time.After(time.Second):
		t.Fatal("registerWithBackoff did not return after succeeding")
	}

	countAfterBackoff := regCalls.Load()
	deadline := time.Now().Add(time.Second)
	for time.Now().Before(deadline) {
		if regCalls.Load() > countAfterBackoff {
			break
		}
		time.Sleep(10 * time.Millisecond)
	}
	if regCalls.Load() <= countAfterBackoff {
		t.Fatal("periodic RegisterDevice did not resume after initial backoff finished")
	}

	cancel()
	<-loopDone
}

func TestSlowRegisterDoesNotBlockPresenceLoop(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	cfg := &config.Config{}
	cfg.SetRemoteEnabled(true)

	registerStarted := make(chan struct{})
	releaseRegister := make(chan struct{})
	var regCalls atomic.Int32
	var presenceCalls atomic.Int32
	var startOnce sync.Once

	d := &Daemon{
		cfg:              cfg,
		presenceInterval: 15 * time.Millisecond,
		registerInterval: 15 * time.Millisecond,
		subscribers:      make(map[chan robin.ToolExecEvent]struct{}),
		registerDeviceFn: func(ctx context.Context) (*proto.RegisterDeviceResult, error) {
			regCalls.Add(1)
			startOnce.Do(func() { close(registerStarted) })
			select {
			case <-releaseRegister:
				return &proto.RegisterDeviceResult{TargetSurface: 1}, nil
			case <-ctx.Done():
				return nil, ctx.Err()
			}
		},
		reportPresenceFn: func(ctx context.Context) error {
			presenceCalls.Add(1)
			return nil
		},
	}

	var wg sync.WaitGroup
	wg.Add(2)
	go func() {
		defer wg.Done()
		d.runPresenceLoop(ctx)
	}()
	go func() {
		defer wg.Done()
		d.runRegisterLoop(ctx)
	}()

	select {
	case <-registerStarted:
	case <-time.After(time.Second):
		t.Fatal("periodic RegisterDevice did not start")
	}

	// The presence loop must continue running even while RegisterDevice is blocked.
	deadline := time.Now().Add(time.Second)
	for time.Now().Before(deadline) {
		if presenceCalls.Load() >= 3 {
			break
		}
		time.Sleep(10 * time.Millisecond)
	}
	if got := presenceCalls.Load(); got < 3 {
		t.Fatalf("slow RegisterDevice blocked the presence loop: presenceCalls=%d", got)
	}

	// Concurrent duplicate calls must not occur while RegisterDevice is already in flight.
	d.runPeriodicRegisterOnce(ctx)
	if got := regCalls.Load(); got != 1 {
		t.Fatalf("duplicate call occurred while periodic RegisterDevice was in flight: got=%d want=1", got)
	}

	close(releaseRegister)
	cancel()
	wg.Wait()
}

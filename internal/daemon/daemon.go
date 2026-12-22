package daemon

import (
	"context"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/auth"
	"github.com/sam/gemini-remote-linux/internal/chrome"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/cua"
	"github.com/sam/gemini-remote-linux/internal/live"
	"github.com/sam/gemini-remote-linux/internal/localapi"
	"github.com/sam/gemini-remote-linux/internal/mcp"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/punctual"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"github.com/sam/gemini-remote-linux/internal/scotty"
	"github.com/sam/gemini-remote-linux/internal/tools"
	"sync"
	"sync/atomic"
	"time"
)

func New(cfg *config.Config, authMgr *auth.Manager) *Daemon {
	uploader := scotty.NewUploader()
	mcpReg := mcp.NewRegistry(cfg)
	executor := tools.NewExecutor(cfg, authMgr, uploader, mcpReg)
	robinCli := robin.NewClient(cfg, authMgr, executor, mcpReg)
	watcher := punctual.NewWatcher(authMgr, cfg.DeviceID)
	d := &Daemon{
		cfg:            cfg,
		authMgr:        authMgr,
		executor:       executor,
		mcpReg:         mcpReg,
		robinCli:       robinCli,
		live:           live.NewStore(),
		watcher:        watcher,
		sessionRunner:  robinCli.ExecuteRemoteToolsSessionWithHooks,
		activeSessions: make(map[string]*sessionEntry),
		lastHintProbe:  make(map[string]time.Time),
		subscribers:    make(map[chan robin.ToolExecEvent]struct{}),
	}
	executor.ComputerUse().SetLiveInfo(d.live.Info)
	d.chrome = executor.EnableChrome(mcpReg)
	if set := cfg.GetComputerUse(); set.Enabled && set.Chrome && d.chrome.Need() == "" {
		go d.chrome.Prepare()
	}
	executor.ComputerUse().SetA11y(cua.A11ySwitch{})
	executor.ComputerUse().SetOnChange(d.computerUseChanged)
	executor.SetOnFoldersChanged(func() {
		ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
		defer cancel()
		if _, err := robinCli.RegisterDevice(ctx); err != nil {
			fmt.Printf("[daemon] RegisterDevice warning after folder change: %v\n", err)
		} else {
			d.markSynced()
			fmt.Printf("[daemon] Registered connected folder changes with server (%d)\n", len(cfg.CloneConnectedFolders()))
		}
		d.notifyStatusChanged("folders_changed")
	})
	watcher.SetOnConnectionChange(func(connected bool) {
		d.notifyStatusChanged("punctual_connection")
	})
	return d
}

// Daemon coordinates RegisterDevice, periodic ReportClientPresence, Punctual WakeUp handling, and ExecuteRemoteTools streams.
type Daemon struct {
	cfg           *config.Config
	authMgr       *auth.Manager
	executor      *tools.Executor
	mcpReg        *mcp.Registry
	robinCli      *robin.Client
	live          *live.Store
	chrome        *chrome.Controller
	watcher       *punctual.Watcher
	apiSrv        *localapi.Server
	sessionRunner func(ctx context.Context, routingKey, routingToken string, hooks robin.SessionHooks) error
	closeOnce     sync.Once

	// Remote RPC and retry hooks for test injection (nil uses default robinCli and backoff).
	registerDeviceFn     func(ctx context.Context) (*proto.RegisterDeviceResult, error)
	unregisterDeviceFn   func(ctx context.Context) error
	reportPresenceFn     func(ctx context.Context) error
	initialRetryDelays   []time.Duration
	presenceInterval     time.Duration
	registerInterval     time.Duration
	hintRecoveryDelay    time.Duration
	hintRecoveryMinIdle  time.Duration
	hintRecoveryCooldown time.Duration

	initialRegistering  atomic.Bool
	periodicRegInFlight atomic.Bool

	// showQuickBar opens the quick bar window; nil in tests before Serve.
	showQuickBar func()
	screenBusy   atomic.Bool

	cfgMu          sync.RWMutex
	serveCtxMu     sync.RWMutex
	serveCtx       context.Context
	sessionMu      sync.Mutex
	sessionSeq     atomic.Uint64
	activeSessions map[string]*sessionEntry
	lastHintProbe  map[string]time.Time

	statusMu             sync.RWMutex
	currentTool          string
	currentToolArgs      string
	lastSyncUnix         int64
	recentEvents         []robin.ToolExecEvent
	subscribers          map[chan robin.ToolExecEvent]struct{}
	observedSessions     map[string]*observedSession
	observedSessionOrder []string
}

type sessionEntry struct {
	id                 uint64
	cancel             context.CancelFunc
	refreshCh          chan struct{}
	startedAt          time.Time
	routingToken       string
	proactive          bool
	isIdle             bool
	idleSince          time.Time
	hadToolCall        bool
	inToolCall         bool
	turnActive         bool
	activitySeq        uint64
	hintWatchdogActive bool
	hintWatchdogTimer  *time.Timer
	lastHintRecoveryAt time.Time
	pendingWakeUp      bool
	pendingToken       string
}

func (e *sessionEntry) stopHintWatchdogLocked() {
	if e == nil {
		return
	}
	if e.hintWatchdogTimer != nil {
		e.hintWatchdogTimer.Stop()
		e.hintWatchdogTimer = nil
	}
	e.hintWatchdogActive = false
}

func (d *Daemon) RobinClient() *robin.Client {
	return d.robinCli
}

// Close idempotently releases the tool executor and MCP registry resources owned by the daemon.
func (d *Daemon) Close() {
	if d == nil {
		return
	}
	d.closeOnce.Do(func() {
		if d.executor != nil {
			d.executor.Close()
		}
		if d.mcpReg != nil {
			d.mcpReg.Close()
		}
	})
}

func (d *Daemon) runSession(ctx context.Context, routingKey, routingToken string, hooks robin.SessionHooks) error {
	if d.sessionRunner != nil {
		return d.sessionRunner(ctx, routingKey, routingToken, hooks)
	}
	return d.robinCli.ExecuteRemoteToolsSessionWithHooks(ctx, routingKey, routingToken, hooks)
}

func (d *Daemon) doRegisterDevice(ctx context.Context) (*proto.RegisterDeviceResult, error) {
	if d.registerDeviceFn != nil {
		return d.registerDeviceFn(ctx)
	}
	return d.robinCli.RegisterDevice(ctx)
}

func (d *Daemon) doUnregisterDevice(ctx context.Context) error {
	if d.unregisterDeviceFn != nil {
		return d.unregisterDeviceFn(ctx)
	}
	return d.robinCli.UnregisterDevice(ctx)
}

func (d *Daemon) doReportPresence(ctx context.Context) error {
	if d.reportPresenceFn != nil {
		return d.reportPresenceFn(ctx)
	}
	return d.robinCli.ReportClientPresence(ctx)
}

const (
	defaultPresenceInterval = 2 * time.Minute
	defaultRegisterInterval = 5 * time.Minute
)

func (d *Daemon) getPresenceInterval() time.Duration {
	if d.presenceInterval > 0 {
		return d.presenceInterval
	}
	return defaultPresenceInterval
}

func (d *Daemon) getRegisterInterval() time.Duration {
	if d.registerInterval > 0 {
		return d.registerInterval
	}
	return defaultRegisterInterval
}

func (d *Daemon) registerWithBackoff(ctx context.Context) {
	d.initialRegistering.Store(true)
	defer d.initialRegistering.Store(false)

	delays := d.initialRetryDelays
	if len(delays) == 0 {
		delays = []time.Duration{5 * time.Second, 10 * time.Second, 20 * time.Second, 60 * time.Second}
	}
	attempt := 0
	for {
		if ctx.Err() != nil {
			return
		}
		d.cfgMu.RLock()
		enabled := d.cfg.IsRemoteEnabled()
		d.cfgMu.RUnlock()
		if !enabled {
			return
		}

		res, err := d.doRegisterDevice(ctx)
		if err == nil {
			d.markSynced()
			surface := int32(0)
			if res != nil {
				surface = res.TargetSurface
			}
			fmt.Printf("[daemon] Device registered (surface=%d)\n", surface)
			_ = d.doReportPresence(ctx)
			d.notifyStatusChanged("register_sync")
			return
		}
		if ctx.Err() != nil {
			return
		}

		delayIdx := attempt
		if delayIdx >= len(delays) {
			delayIdx = len(delays) - 1
		}
		delay := delays[delayIdx]
		attempt++
		fmt.Printf("[daemon] Initial RegisterDevice failed (%v), retrying in %v...\n", err, delay)
		select {
		case <-ctx.Done():
			return
		case <-time.After(delay):
		}
	}
}

func (d *Daemon) runPresenceLoop(ctx context.Context) {
	presenceTicker := time.NewTicker(d.getPresenceInterval())
	defer presenceTicker.Stop()

	for {
		select {
		case <-ctx.Done():
			return
		case <-presenceTicker.C:
			d.cfgMu.RLock()
			enabled := d.cfg.IsRemoteEnabled()
			d.cfgMu.RUnlock()
			if !enabled {
				continue
			}
			if err := d.doReportPresence(ctx); err != nil && ctx.Err() == nil {
				fmt.Printf("[daemon] ReportClientPresence warning: %v\n", err)
			}
		}
	}
}

func (d *Daemon) runPeriodicRegisterOnce(ctx context.Context) {
	if d.initialRegistering.Load() {
		return
	}
	d.cfgMu.RLock()
	enabled := d.cfg.IsRemoteEnabled()
	d.cfgMu.RUnlock()
	if !enabled {
		return
	}
	if !d.periodicRegInFlight.CompareAndSwap(false, true) {
		return
	}
	defer d.periodicRegInFlight.Store(false)

	if _, err := d.doRegisterDevice(ctx); err != nil {
		if ctx.Err() == nil {
			fmt.Printf("[daemon] Periodic RegisterDevice warning: %v\n", err)
		}
		return
	}
	d.markSynced()
	d.notifyStatusChanged("register_sync")
}

func (d *Daemon) runRegisterLoop(ctx context.Context) {
	registerTicker := time.NewTicker(d.getRegisterInterval())
	defer registerTicker.Stop()

	for {
		select {
		case <-ctx.Done():
			return
		case <-registerTicker.C:
			d.runPeriodicRegisterOnce(ctx)
		}
	}
}

func (d *Daemon) startPeriodicLoops(ctx context.Context) {
	go d.runPresenceLoop(ctx)
	go d.runRegisterLoop(ctx)
}

// Serve runs the daemon main loop.
func (d *Daemon) Serve(ctx context.Context) error {
	defer d.Close()
	d.setServeCtx(ctx)
	defer d.setServeCtx(nil)
	d.showQuickBar = launchQuickBar
	fmt.Printf("[daemon] Starting Linux remote control daemon\n")

	// Start the local IPC socket server first so the local UI stays connected even offline or during initial network failures.
	if sockPath, err := config.SocketPath(); err == nil {
		apiSrv := localapi.NewServer(d.cfg, d.robinCli, sockPath)
		apiSrv.SetRemoteController(d)
		if d.executor != nil {
			apiSrv.SetInspector(d.executor.Tasks(), d.executor.Goals(), d.executor.Diffs())
		}
		d.cfgMu.Lock()
		d.apiSrv = apiSrv
		d.cfgMu.Unlock()
		go func() {
			if err := apiSrv.Serve(ctx); err != nil && ctx.Err() == nil {
				fmt.Printf("[daemon] Local IPC server warning: %v\n", err)
			}
		}()
	} else {
		fmt.Printf("[daemon] Failed to resolve local socket path: %v\n", err)
	}

	if d.cfg.IsRemoteEnabled() {
		d.initialRegistering.Store(true)
		go d.registerWithBackoff(ctx)
	} else {
		fmt.Printf("[daemon] Starting with remote control disabled (waiting for device registration)\n")
	}

	// Periodic presence reporting and re-registration loops (run in separate goroutines so they don't block each other).
	d.startPeriodicLoops(ctx)

	// Punctual WebChannel real-time watcher loop.
	return d.watcher.Run(ctx, d.handleWakeUpEvent)
}

func (d *Daemon) handleWakeUpEvent(ctx context.Context, ev *proto.WakeUpEvent) {
	if ev == nil {
		return
	}
	if ev.RefreshDeviceStatus {
		if d.robinCli != nil {
			d.robinCli.InvalidateDevicesCache()
			go func() {
				syncCtx, cancel := context.WithTimeout(ctx, 10*time.Second)
				defer cancel()
				_, _ = d.robinCli.ListDevices(syncCtx)
				d.notifyStatusChanged("device_status_sync")
			}()
		} else {
			d.notifyStatusChanged("device_status_sync")
		}
		if ev.SessionRoutingKey == "" {
			return
		}
	}
	if ev.ScheduledTaskName != "" {
		fmt.Printf("[daemon] Received scheduled task completion notification: %s\n", ev.ScheduledTaskName)
		notifyDesktop(
			localizeDaemonText(d.cfg, "Gemini Scheduled Task", "Gemini: запланированная задача", "Gemini Scheduled Task"),
			ev.ScheduledTaskName,
		)
		d.notifyStatusChanged("scheduled_task:" + ev.ScheduledTaskName)
	}
	if ev.IsClientSyncHint {
		d.notifyConversationUpdated(ev.SessionRoutingKey)
	}
	if ev.SessionRoutingKey == "" {
		return
	}
	d.cfgMu.RLock()
	enabled := d.cfg.IsRemoteEnabled()
	d.cfgMu.RUnlock()
	if !enabled {
		return
	}
	if ev.IsClientSyncHint {
		sessionCtx, entry, ok := d.tryStartSessionFromHint(ctx, ev.SessionRoutingKey)
		if !ok {
			return
		}
		defer d.releaseSession(ev.SessionRoutingKey, entry.id)
		fmt.Printf("[daemon] Attempting session recovery from ClientSync conversation hint (routing_key=%s, seq=%d)\n", ev.SessionRoutingKey, entry.id)
		d.runSessionLoop(ctx, sessionCtx, ev.SessionRoutingKey, entry, "", false)
		return
	}

	sessionCtx, entry, ok := d.acquireWakeUpSession(ctx, ev.SessionRoutingKey, ev.RoutingToken)
	if !ok {
		return
	}
	defer d.releaseSession(ev.SessionRoutingKey, entry.id)
	fmt.Printf("[daemon] WakeUp received -> starting remote tool session (routing_key=%s, seq=%d)\n", ev.SessionRoutingKey, entry.id)
	d.runSessionLoop(ctx, sessionCtx, ev.SessionRoutingKey, entry, ev.RoutingToken, false)
}

func (d *Daemon) setServeCtx(ctx context.Context) {
	d.serveCtxMu.Lock()
	d.serveCtx = ctx
	d.serveCtxMu.Unlock()
}

func (d *Daemon) getServeCtx() context.Context {
	d.serveCtxMu.RLock()
	ctx := d.serveCtx
	d.serveCtxMu.RUnlock()
	if ctx != nil {
		return ctx
	}
	return context.Background()
}

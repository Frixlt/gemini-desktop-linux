package daemon

import (
	"context"
	"errors"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"time"
)

func TestSubscribeUnsubscribeAndRecordToolEventNoPanic(t *testing.T) {
	d := &Daemon{
		cfg:            &config.Config{},
		activeSessions: make(map[string]*sessionEntry),
		lastHintProbe:  make(map[string]time.Time),
		subscribers:    make(map[chan robin.ToolExecEvent]struct{}),
	}

	var wg sync.WaitGroup
	for i := 0; i < 8; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for j := 0; j < 200; j++ {
				_, unsub := d.SubscribeRemoteEvents()
				d.recordToolEvent(robin.ToolExecEvent{
					ToolName: "run_command",
					Phase:    "started",
				})
				unsub()
			}
		}()
	}
	wg.Wait()
}

func TestPendingWakeUpSurvivesToolCall(t *testing.T) {
	d := &Daemon{
		cfg:            &config.Config{},
		activeSessions: make(map[string]*sessionEntry),
		lastHintProbe:  make(map[string]time.Time),
		subscribers:    make(map[chan robin.ToolExecEvent]struct{}),
	}

	var mu sync.Mutex
	var tokens []string
	d.sessionRunner = func(ctx context.Context, routingKey, routingToken string, hooks robin.SessionHooks) error {
		mu.Lock()
		tokens = append(tokens, routingToken)
		callNum := len(tokens)
		mu.Unlock()
		if callNum == 1 {
			hooks.OnToolCallStart()
			// Simulate a follow-up WakeUp arriving during tool execution.
			d.handleWakeUpEvent(ctx, &proto.WakeUpEvent{
				SessionRoutingKey: routingKey,
				RoutingToken:      "tok-2",
			})
			hooks.OnToolCallEnd()
		}
		return nil
	}

	d.handleWakeUpEvent(context.Background(), &proto.WakeUpEvent{
		SessionRoutingKey: "rk-1",
		RoutingToken:      "tok-1",
	})

	mu.Lock()
	defer mu.Unlock()
	if len(tokens) != 2 || tokens[0] != "tok-1" || tokens[1] != "tok-2" {
		t.Fatalf("follow-up WakeUp arriving during tool execution must be resumed: got %v", tokens)
	}
}

func TestSetRemoteEnabledConsistencyAndRollback(t *testing.T) {
	cfgDir := t.TempDir()
	t.Setenv("XDG_CONFIG_HOME", cfgDir)

	cfg := &config.Config{DeviceID: "DEV-TEST"}
	cfg.SetRemoteEnabled(false)

	// 1) When RegisterDevice fails, both in-memory state and config.json must stay false.
	d := &Daemon{
		cfg:            cfg,
		activeSessions: make(map[string]*sessionEntry),
		lastHintProbe:  make(map[string]time.Time),
		subscribers:    make(map[chan robin.ToolExecEvent]struct{}),
		registerDeviceFn: func(ctx context.Context) (*proto.RegisterDeviceResult, error) {
			return nil, errors.New("rpc unavailable")
		},
		unregisterDeviceFn: func(ctx context.Context) error {
			return errors.New("unregister failed")
		},
		reportPresenceFn: func(ctx context.Context) error { return nil },
	}

	if err := d.SetRemoteEnabled(context.Background(), true); err == nil {
		t.Fatal("expected error when RegisterDevice fails")
	}
	if cfg.IsRemoteEnabled() {
		t.Fatal("in-memory RemoteEnabled must not become true after RegisterDevice fails")
	}

	// 2) Saved as true when RegisterDevice succeeds.
	d.registerDeviceFn = func(ctx context.Context) (*proto.RegisterDeviceResult, error) {
		return &proto.RegisterDeviceResult{TargetSurface: 1}, nil
	}
	if err := d.SetRemoteEnabled(context.Background(), true); err != nil {
		t.Fatalf("SetRemoteEnabled(true) failed: %v", err)
	}
	if !cfg.IsRemoteEnabled() {
		t.Fatal("expected RemoteEnabled to be true after SetRemoteEnabled(true) succeeded")
	}

	// 3) When UnregisterDevice fails, state must remain true.
	if err := d.SetRemoteEnabled(context.Background(), false); err == nil {
		t.Fatal("expected error when UnregisterDevice fails")
	}
	if !cfg.IsRemoteEnabled() {
		t.Fatal("in-memory RemoteEnabled must not become false after UnregisterDevice fails")
	}

	// 4) If saving config.json fails after RPC succeeds, in-memory state must roll back to its previous value.
	blockerFile := filepath.Join(t.TempDir(), "not-a-dir")
	if err := os.WriteFile(blockerFile, []byte("x"), 0o600); err != nil {
		t.Fatal(err)
	}
	t.Setenv("XDG_CONFIG_HOME", blockerFile)
	d.unregisterDeviceFn = func(ctx context.Context) error { return nil }

	if err := d.SetRemoteEnabled(context.Background(), false); err == nil {
		t.Fatal("expected error when saving config.json fails")
	}
	if !cfg.IsRemoteEnabled() {
		t.Fatal("in-memory RemoteEnabled must roll back to true when saving config.json fails")
	}
}

func TestAnnotateToolActivitiesAndFalsePositivePrevention(t *testing.T) {
	cfg := &config.Config{DeviceID: "DEV-OBS", DeviceName: "LinuxBox"}
	d := &Daemon{
		cfg:            cfg,
		activeSessions: make(map[string]*sessionEntry),
		subscribers:    make(map[chan robin.ToolExecEvent]struct{}),
	}

	// 1) Unobserved sessions (past conversations / other devices) must not produce false positives.
	pastActs := []proto.RemoteToolActivity{
		{ID: "call_old_1", Name: "write_to_file", Namespace: "client", ToolName: "write_to_file"},
	}
	d.AnnotateToolActivities("c_past", pastActs)
	if pastActs[0].PolicyBlocked {
		t.Fatal("false positive PolicyBlocked on unobserved past session")
	}

	// 2) Sessions that only received status_changed (conversations_updated) must not be treated as observed.
	d.notifyConversationUpdated("c_other_dev")
	otherActs := []proto.RemoteToolActivity{
		{ID: "call_other_1", Name: "run_command", Namespace: "client", ToolName: "run_command"},
	}
	d.AnnotateToolActivities("c_other_dev", otherActs)
	if otherActs[0].PolicyBlocked {
		t.Fatal("false positive PolicyBlocked on another device session that only received status_changed")
	}

	// 3) Session with observed ExecuteRemoteTools connection and tool calls:
	//    received call_id passes; only unreceived client:* calls are marked PolicyBlocked=true.
	d.recordToolEvent(robin.ToolExecEvent{
		SessionID: "c_live",
		ToolName:  "remote_session",
		Phase:     "session_connected",
	})
	d.recordToolEvent(robin.ToolExecEvent{
		SessionID: "c_live",
		CallID:    "call_ok",
		ToolName:  "view_file",
		Phase:     "started",
	})

	acts := []proto.RemoteToolActivity{
		{ID: "call_ok", Name: "view_file", Namespace: "client", ToolName: "view_file"},
		{ID: "call_blocked", Name: "write_to_file", Namespace: "client", ToolName: "write_to_file"},
		{ID: "call_search", Name: "Google Search", Namespace: "google", ToolName: "search"},
		{ID: "", Name: "run_command", Namespace: "client", ToolName: "run_command"},
	}
	d.AnnotateToolActivities("c_live", acts)
	if acts[0].PolicyBlocked {
		t.Fatal("actually received call_ok must not be marked blocked")
	}
	if !acts[1].PolicyBlocked {
		t.Fatal("unreceived client:* call_blocked in observed session must have PolicyBlocked=true")
	}
	if acts[2].PolicyBlocked {
		t.Fatal("non-client namespace tool (Google Search) must not be marked blocked")
	}
	if acts[3].PolicyBlocked {
		t.Fatal("items with empty IDs must not be marked blocked to avoid false positives")
	}

	// 4) Verify memory caps (sessions / call_ids per session) remain bounded.
	for i := 0; i < maxObservedSessions+10; i++ {
		d.recordToolEvent(robin.ToolExecEvent{
			SessionID: "c_bound_" + string(rune('A'+i%26)) + "_" + time.Duration(i).String(),
			Phase:     "session_connected",
		})
	}
	d.statusMu.RLock()
	sessCount := len(d.observedSessions)
	d.statusMu.RUnlock()
	if sessCount > maxObservedSessions {
		t.Fatalf("observed session count exceeded cap: got=%d max=%d", sessCount, maxObservedSessions)
	}

	for i := 0; i < maxObservedCallIDsPerSession+20; i++ {
		d.recordToolEvent(robin.ToolExecEvent{
			SessionID: "c_call_bound",
			CallID:    "cid_" + time.Duration(i).String(),
			Phase:     "started",
		})
	}
	d.statusMu.RLock()
	callCount := len(d.observedSessions["c_call_bound"].callIDs)
	d.statusMu.RUnlock()
	if callCount > maxObservedCallIDsPerSession {
		t.Fatalf("call_id count per session exceeded cap: got=%d max=%d", callCount, maxObservedCallIDsPerSession)
	}
}

func TestRemoteStatusRunningSessionsExcludesIdleStreams(t *testing.T) {
	cfg := &config.Config{DeviceID: "DEV-RUN", DeviceName: "LinuxBox"}
	d := &Daemon{
		cfg: cfg,
		activeSessions: map[string]*sessionEntry{
			"c_dummy_idle":    {id: 1, isIdle: true, hadToolCall: true, turnActive: false},
			"c_dummy_probing": {id: 2, isIdle: false, hadToolCall: false, inToolCall: false, turnActive: false},
			"c_dummy_running": {id: 3, isIdle: false, hadToolCall: true, inToolCall: false, turnActive: true},
			"c_dummy_tool":    {id: 4, isIdle: false, hadToolCall: true, inToolCall: true, turnActive: true},
		},
		subscribers: make(map[chan robin.ToolExecEvent]struct{}),
	}

	snap := d.RemoteStatus()
	if len(snap.ActiveSessions) != 4 {
		t.Fatalf("expected 4 ActiveSessions, got=%v", snap.ActiveSessions)
	}
	if len(snap.RunningSessions) != 2 || snap.RunningSessions[0] != "c_dummy_running" || snap.RunningSessions[1] != "c_dummy_tool" {
		t.Fatalf("expected only 2 running sessions (excluding idle/probe): got=%v", snap.RunningSessions)
	}

	// Must be immediately removed from RunningSessions upon receiving turn_completed.
	d.recordToolEvent(robin.ToolExecEvent{
		SessionID: "c_dummy_running",
		ToolName:  "remote_session",
		Phase:     "turn_completed",
	})
	snapAfter := d.RemoteStatus()
	if len(snapAfter.RunningSessions) != 1 || snapAfter.RunningSessions[0] != "c_dummy_tool" {
		t.Fatalf("c_dummy_running must be cleared after turn_completed: got=%v", snapAfter.RunningSessions)
	}
}

func TestAnnotateToolActivitiesEnrichesDetailsMCPImagesAndSearch(t *testing.T) {
	cfg := &config.Config{DeviceID: "DEV-ENR", DeviceName: "LinuxBox"}
	d := &Daemon{
		cfg:            cfg,
		activeSessions: make(map[string]*sessionEntry),
		subscribers:    make(map[chan robin.ToolExecEvent]struct{}),
	}

	d.recordToolEvent(robin.ToolExecEvent{
		SessionID:  "c_enr",
		CallID:     "call_sh_1",
		ToolName:   "run_command",
		Command:    "echo hello",
		Output:     "hello\n",
		Detail:     "Print hello",
		DurationMs: 420,
		Phase:      "finished",
	})
	d.recordToolEvent(robin.ToolExecEvent{
		SessionID:  "c_enr",
		CallID:     "call_mcp_1",
		ToolName:   "execute_mcp",
		Command:    `local-subagent/gemini_remote_run {"prompt":"audit"}`,
		Output:     `{"status":"running"}`,
		Detail:     "local-subagent / gemini_remote_run — audit",
		DurationMs: 1200,
		Phase:      "finished",
	})
	d.recordToolEvent(robin.ToolExecEvent{
		SessionID:    "c_enr",
		CallID:       "call_img_1",
		ToolName:     "view_file",
		Command:      "/tmp/render.png",
		ViewedImages: []string{"/tmp/render.png"},
		DurationMs:   55,
		Phase:        "finished",
	})

	acts := []proto.RemoteToolActivity{
		{ID: "call_sh_1", Name: "Running command", Namespace: "client", ToolName: "run_command"},
		// Generic MCP entry with empty ID should match sequentially.
		{ID: "", Name: "Running MCP tool", Namespace: "client", ToolName: "execute_mcp"},
		{ID: "call_img_1", Name: "Viewing file", Namespace: "client", ToolName: "view_file"},
		{ID: "google", Name: "Google Search", Explanation: "Checking https://docs.blender.org/manual/en/latest/render/cycles/gpu_rendering.html"},
	}
	d.AnnotateToolActivities("c_enr", acts)

	if acts[0].Command != "echo hello" || acts[0].Output != "hello\n" || acts[0].DurationMs != 420 {
		t.Fatalf("unexpected shell enrichment: %+v", acts[0])
	}
	if acts[1].Detail != "local-subagent / gemini_remote_run — audit" || acts[1].Summary != acts[1].Detail {
		t.Fatalf("expected MCP detail and summary enrichment: %+v", acts[1])
	}
	if len(acts[2].ViewedImages) != 1 || acts[2].ViewedImages[0] != "/tmp/render.png" {
		t.Fatalf("expected viewed image path enrichment: %+v", acts[2])
	}
	if len(acts[3].SearchResults) != 1 || acts[3].SearchResults[0] != "https://docs.blender.org/manual/en/latest/render/cycles/gpu_rendering.html" {
		t.Fatalf("expected URL extraction for search activity: %+v", acts[3])
	}
}

func TestWriteFileAtomicConcurrentAndNoLeftoverTemp(t *testing.T) {
	dir := t.TempDir()
	fp := filepath.Join(dir, "session.json")

	var wg sync.WaitGroup
	for i := 0; i < 16; i++ {
		wg.Add(1)
		go func(n int) {
			defer wg.Done()
			payload := []byte(`[{"call_id":"c1","command":"echo ` + string(rune('a'+n%26)) + `"}]`)
			if err := writeFileAtomic(fp, payload); err != nil {
				t.Errorf("writeFileAtomic failed: %v", err)
			}
		}(i)
	}
	wg.Wait()

	data, err := os.ReadFile(fp)
	if err != nil {
		t.Fatalf("expected final file to exist: %v", err)
	}
	if len(data) == 0 {
		t.Fatal("expected non-empty atomic write result")
	}

	entries, err := os.ReadDir(dir)
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) != 1 || entries[0].Name() != "session.json" {
		t.Fatalf("expected no leftover temp files, got: %v", entries)
	}
}

func TestToolHistoryProfileIsolationAndDiskCap(t *testing.T) {
	cacheDir := t.TempDir()
	t.Setenv("XDG_CACHE_HOME", cacheDir)
	t.Setenv("GEMINI_REMOTE_PROFILE", "")

	defaultPath := toolHistoryFilePath("conv-123")
	t.Setenv("GEMINI_REMOTE_PROFILE", "work")
	workPath := toolHistoryFilePath("conv-123")

	if defaultPath == "" || workPath == "" {
		t.Fatalf("expected non-empty paths: default=%q work=%q", defaultPath, workPath)
	}
	if defaultPath == workPath {
		t.Fatalf("profiles must not share tool history file path: %q", defaultPath)
	}
	if filepath.Dir(defaultPath) == filepath.Dir(workPath) {
		t.Fatalf("profiles must use separate directories: default=%q work=%q", defaultPath, workPath)
	}
	if filepath.Base(filepath.Dir(defaultPath)) != "default" {
		t.Fatalf("expected default profile subdir, got: %q", defaultPath)
	}
	if filepath.Base(filepath.Dir(workPath)) != "work" {
		t.Fatalf("expected work profile subdir, got: %q", workPath)
	}

	// Verify disk cap eviction prunes oldest .json files by ModTime.
	dir := filepath.Dir(workPath)
	if err := os.MkdirAll(dir, 0o700); err != nil {
		t.Fatal(err)
	}
	baseTime := time.Date(2026, 1, 1, 0, 0, 0, 0, time.UTC)
	total := maxToolHistoryFilesPerProfile + 5
	for i := 0; i < total; i++ {
		name := filepath.Join(dir, "s_"+time.Duration(i).String()+".json")
		if err := os.WriteFile(name, []byte(`[]`), 0o600); err != nil {
			t.Fatal(err)
		}
		mt := baseTime.Add(time.Duration(i) * time.Minute)
		if err := os.Chtimes(name, mt, mt); err != nil {
			t.Fatal(err)
		}
	}
	pruneToolHistoryDir(dir, maxToolHistoryFilesPerProfile)

	entries, err := os.ReadDir(dir)
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) != maxToolHistoryFilesPerProfile {
		t.Fatalf("expected %d files after pruning, got %d", maxToolHistoryFilesPerProfile, len(entries))
	}
	for i := 0; i < 5; i++ {
		oldest := filepath.Join(dir, "s_"+time.Duration(i).String()+".json")
		if _, err := os.Stat(oldest); !errors.Is(err, os.ErrNotExist) {
			t.Fatalf("expected oldest file %s to be pruned", oldest)
		}
	}
}

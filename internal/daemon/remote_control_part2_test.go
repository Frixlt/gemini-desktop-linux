package daemon

import (
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"os"
	"strings"
	"testing"
	"time"
)

func TestAnnotateToolActivitiesNoSequentialFallbackForNonEmptyID(t *testing.T) {
	cfg := &config.Config{DeviceID: "DEV-SEQ", DeviceName: "LinuxBox"}
	d := &Daemon{
		cfg:            cfg,
		activeSessions: make(map[string]*sessionEntry),
		subscribers:    make(map[chan robin.ToolExecEvent]struct{}),
	}

	d.recordToolEvent(robin.ToolExecEvent{
		SessionID: "c_seq",
		CallID:    "call_mcp_1",
		ToolName:  "execute_mcp",
		Detail:    "first mcp detail",
		Phase:     "finished",
	})
	d.recordToolEvent(robin.ToolExecEvent{
		SessionID: "c_seq",
		CallID:    "call_sh_1",
		ToolName:  "run_command",
		Command:   "ls -la",
		Phase:     "finished",
	})

	acts := []proto.RemoteToolActivity{
		// Unmatched non-empty ID must NOT attach call_mcp_1 or consume mcpIdx.
		{ID: "call_mcp_missing", Name: "Running MCP tool", Namespace: "client", ToolName: "execute_mcp"},
		// Unmatched non-empty ID must NOT attach call_sh_1 or consume toolIdxByName["run_command"].
		{ID: "call_sh_missing", Name: "Running command", Namespace: "client", ToolName: "run_command"},
		// Exact match must NOT consume sequential index either.
		{ID: "call_mcp_1", Name: "Running MCP tool", Namespace: "client", ToolName: "execute_mcp"},
		// Empty ID should still consume the first entry via sequential fallback.
		{ID: "", Name: "Running MCP tool", Namespace: "client", ToolName: "execute_mcp"},
		{ID: "", Name: "Running command", Namespace: "client", ToolName: "run_command"},
	}
	d.AnnotateToolActivities("c_seq", acts)

	if acts[0].Detail != "" {
		t.Fatalf("unmatched non-empty MCP ID must not inherit unrelated metadata, got %q", acts[0].Detail)
	}
	if acts[1].Command != "" {
		t.Fatalf("unmatched non-empty tool ID must not inherit unrelated command, got %q", acts[1].Command)
	}
	if acts[2].Detail != "first mcp detail" {
		t.Fatalf("expected exact ID match for call_mcp_1, got %q", acts[2].Detail)
	}
	if acts[3].Detail != "" {
		t.Fatalf("expected empty-ID MCP entry to skip already-used call_mcp_1, got %q", acts[3].Detail)
	}
	if acts[4].Command != "ls -la" {
		t.Fatalf("expected empty-ID tool entry to consume index 0, got %q", acts[4].Command)
	}
}

func TestFromDiskSessionConnectAndEvictionPreventFalsePolicyBlocked(t *testing.T) {
	cacheDir := t.TempDir()
	t.Setenv("XDG_CACHE_HOME", cacheDir)
	t.Setenv("GEMINI_REMOTE_PROFILE", "testprof")

	cfg := &config.Config{DeviceID: "DEV-LIFE", DeviceName: "LinuxBox"}
	d := &Daemon{
		cfg:            cfg,
		activeSessions: make(map[string]*sessionEntry),
		subscribers:    make(map[chan robin.ToolExecEvent]struct{}),
	}

	// Persist a record directly to disk and load it through AnnotateToolActivities.
	fp := toolHistoryFilePath("c_disk")
	if err := writeFileAtomic(fp, []byte(`[{"call_id":"old_1","tool_name":"view_file","command":"/a"}]`)); err != nil {
		t.Fatal(err)
	}
	acts := []proto.RemoteToolActivity{
		{ID: "old_1", Name: "view_file", Namespace: "client", ToolName: "view_file"},
		{ID: "older_not_in_file", Name: "run_command", Namespace: "client", ToolName: "run_command"},
	}
	d.AnnotateToolActivities("c_disk", acts)
	if acts[0].Command != "/a" {
		t.Fatalf("expected loaded disk record to enrich command, got %+v", acts[0])
	}
	if acts[1].PolicyBlocked {
		t.Fatal("disk-loaded session must not mark unrecorded historical calls as PolicyBlocked")
	}

	// Reconnecting must NOT flip fromDisk=false and trigger false PolicyBlocked.
	d.recordToolEvent(robin.ToolExecEvent{
		SessionID: "c_disk",
		ToolName:  "remote_session",
		Phase:     "session_connected",
	})
	acts[1].PolicyBlocked = false
	d.AnnotateToolActivities("c_disk", acts)
	if acts[1].PolicyBlocked {
		t.Fatal("session_connected on disk-loaded session must not trigger false PolicyBlocked")
	}

	// Evicting >256 callIDs must clean mcpCalls/byTool and prevent false PolicyBlocked on evicted IDs.
	for i := 0; i < maxObservedCallIDsPerSession+5; i++ {
		toolName := "view_file"
		if i == 0 {
			toolName = "execute_mcp"
		}
		d.recordToolEvent(robin.ToolExecEvent{
			SessionID: "c_evict",
			CallID:    "ev_" + time.Duration(i).String(),
			ToolName:  toolName,
			Phase:     "started",
		})
	}
	d.statusMu.RLock()
	obs := d.observedSessions["c_evict"]
	evicted := obs.callEvicted
	mcpLen := len(obs.mcpCalls)
	_, firstExists := obs.callDetails["ev_0s"]
	d.statusMu.RUnlock()
	if !evicted {
		t.Fatal("expected callEvicted=true after exceeding maxObservedCallIDsPerSession")
	}
	if firstExists {
		t.Fatal("expected evicted callID ev_0s to be removed from callDetails")
	}
	if mcpLen != 0 {
		t.Fatalf("expected evicted execute_mcp call to be removed from mcpCalls, got len=%d", mcpLen)
	}

	evictActs := []proto.RemoteToolActivity{
		{ID: "ev_0s", Name: "Running MCP tool", Namespace: "client", ToolName: "execute_mcp"},
	}
	d.AnnotateToolActivities("c_evict", evictActs)
	if evictActs[0].PolicyBlocked {
		t.Fatal("evicted callID must not falsely trigger PolicyBlocked")
	}
}

func TestRecordToolEventForSessionGuardsStaleGeneration(t *testing.T) {
	cfg := &config.Config{DeviceID: "DEV-GEN", DeviceName: "LinuxBox"}
	d := &Daemon{
		cfg: cfg,
		activeSessions: map[string]*sessionEntry{
			"c_gen": {id: 2, isIdle: false, inToolCall: true, turnActive: true},
		},
		subscribers: make(map[chan robin.ToolExecEvent]struct{}),
	}

	// Late event from superseded generation 1 must NOT clear generation 2's turnActive/inToolCall.
	d.recordToolEventForSession(robin.ToolExecEvent{
		SessionID: "c_gen",
		ToolName:  "remote_session",
		Phase:     "turn_completed",
	}, 1)

	d.sessionMu.Lock()
	entry := d.activeSessions["c_gen"]
	activeAfterStale := entry.turnActive
	inToolAfterStale := entry.inToolCall
	d.sessionMu.Unlock()
	if !activeAfterStale || !inToolAfterStale {
		t.Fatalf("stale generation event cleared active session flags: turnActive=%v inToolCall=%v", activeAfterStale, inToolAfterStale)
	}

	// Event from matching generation 2 must clear turnActive and inToolCall.
	d.recordToolEventForSession(robin.ToolExecEvent{
		SessionID: "c_gen",
		ToolName:  "remote_session",
		Phase:     "turn_completed",
	}, 2)

	d.sessionMu.Lock()
	activeAfterCurrent := d.activeSessions["c_gen"].turnActive
	inToolAfterCurrent := d.activeSessions["c_gen"].inToolCall
	d.sessionMu.Unlock()
	if activeAfterCurrent || inToolAfterCurrent {
		t.Fatalf("matching generation turn_completed must clear flags: turnActive=%v inToolCall=%v", activeAfterCurrent, inToolAfterCurrent)
	}
}

func TestObservedDirectMCPMatchingSyntheticIDAndStartedPersistence(t *testing.T) {
	cacheDir := t.TempDir()
	t.Setenv("XDG_CACHE_HOME", cacheDir)
	t.Setenv("GEMINI_REMOTE_PROFILE", "mcptest")

	cfg := &config.Config{DeviceID: "DEV-MCP", DeviceName: "LinuxBox"}
	d := &Daemon{
		cfg:            cfg,
		activeSessions: make(map[string]*sessionEntry),
		subscribers:    make(map[chan robin.ToolExecEvent]struct{}),
	}

	// 1) Direct gemini_remote_run with started phase must persist to disk immediately (async write).
	d.recordToolEvent(robin.ToolExecEvent{
		SessionID: "c_mcp_direct",
		CallID:    "cid_run_1",
		ToolName:  "gemini_remote_run",
		Command:   `{"server":"local-subagent","tool":"gemini_remote_run","arguments":{"prompt":"build"}}`,
		Detail:    "local-subagent/gemini_remote_run — build",
		Phase:     "started",
	})
	histFP := toolHistoryFilePath("c_mcp_direct")
	deadline := time.Now().Add(2 * time.Second)
	for {
		if _, err := os.Stat(histFP); err == nil {
			break
		}
		if time.Now().After(deadline) {
			t.Fatalf("expected started event to persist snapshot to disk at %s", histFP)
		}
		time.Sleep(10 * time.Millisecond)
	}

	// 2) Direct gemini_remote_wait with EMPTY CallID must generate a deterministic synthetic key instead of dropping.
	d.recordToolEvent(robin.ToolExecEvent{
		SessionID: "c_mcp_direct",
		CallID:    "",
		ToolName:  "gemini_remote_wait",
		Command:   `{"server":"local-subagent","tool":"gemini_remote_wait","arguments":{"job_id":"job-1"}}`,
		Detail:    "local-subagent/gemini_remote_wait — job_id=job-1",
		Output:    `{"status":"completed"}`,
		Phase:     "finished",
	})
	// Wait briefly for the async snapshot containing the second call to flush.
	deadline = time.Now().Add(2 * time.Second)
	for {
		if b, err := os.ReadFile(histFP); err == nil && strings.Contains(string(b), "gemini_remote_run") && strings.Contains(string(b), "gemini_remote_wait") {
			break
		}
		if time.Now().After(deadline) {
			t.Fatalf("expected finished event snapshot to include both MCP calls")
		}
		time.Sleep(10 * time.Millisecond)
	}

	// Simulate fresh daemon loading from disk.
	d2 := &Daemon{
		cfg:            cfg,
		activeSessions: make(map[string]*sessionEntry),
		subscribers:    make(map[chan robin.ToolExecEvent]struct{}),
	}
	acts := []proto.RemoteToolActivity{
		{ID: "", Name: "Running MCP tool", ToolName: "execute_mcp"},
		{ID: "", Name: "Running MCP tool", ToolName: ""},
	}
	d2.AnnotateToolActivities("c_mcp_direct", acts)

	if acts[0].ToolName != "local-subagent/gemini_remote_run" || acts[0].Detail != "local-subagent/gemini_remote_run — build" {
		t.Fatalf("expected first MCP activity enriched and tool_name backfilled: %+v", acts[0])
	}
	if acts[1].ToolName != "local-subagent/gemini_remote_wait" || acts[1].Output != `{"status":"completed"}` {
		t.Fatalf("expected second empty-CallID MCP activity enriched: %+v", acts[1])
	}
}

func TestMultiCallSameFileSequentialContentMatching(t *testing.T) {
	cfg := &config.Config{DeviceID: "DEV-MULTI", DeviceName: "LinuxBox"}
	d := &Daemon{
		cfg:            cfg,
		activeSessions: make(map[string]*sessionEntry),
		subscribers:    make(map[chan robin.ToolExecEvent]struct{}),
	}

	d.recordToolEvent(robin.ToolExecEvent{
		SessionID: "c_samefile",
		CallID:    "obs_edit_1",
		ToolName:  "replace_file_content",
		Command:   "replace_file_content /repo/app.go\n@@ L1-L1 @@\n- a\n+ b",
		Output:    "@@ L1-L1 @@\n- a\n+ b",
		Phase:     "finished",
	})
	d.recordToolEvent(robin.ToolExecEvent{
		SessionID: "c_samefile",
		CallID:    "obs_edit_2",
		ToolName:  "replace_file_content",
		Command:   "replace_file_content /repo/app.go\n@@ L10-L10 @@\n- c\n+ d",
		Output:    "@@ L10-L10 @@\n- c\n+ d",
		Phase:     "finished",
	})

	acts := []proto.RemoteToolActivity{
		{ID: "srv_1", ToolName: "replace_file_content", Explanation: "Edit app.go first block"},
		{ID: "srv_2", ToolName: "replace_file_content", Explanation: "Edit app.go second block"},
	}
	d.AnnotateToolActivities("c_samefile", acts)

	if acts[0].Output != "" || acts[1].Output != "" {
		t.Fatalf("expected ambiguous basename-only candidates not to match: %+v / %+v", acts[0], acts[1])
	}
}

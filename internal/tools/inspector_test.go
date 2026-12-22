package tools

import (
	"context"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/sam/gemini-remote-linux/internal/config"
)

func TestTaskRegistryScopeIsolationAndCaps(t *testing.T) {
	reg := NewTaskRegistry()
	reg.maxDone = 3
	reg.maxScp = 4

	t1 := reg.StartTask("acct-a", "conv-1", "first task", "echo a1", "run_command", nil)
	reg.AppendLine(t1.ID, "hello from a1")
	reg.FinishTask(t1.ID, "done", 0)

	t2 := reg.StartTask("acct-b", "conv-1", "other acct", "echo b1", "run_command", nil)
	reg.AppendLine(t2.ID, "hello from b1")
	reg.FinishTask(t2.ID, "done", 0)

	t3 := reg.StartTask("acct-a", "conv-2", "other conv", "echo a2", "run_command", nil)
	reg.AppendLine(t3.ID, "hello from a2")
	reg.FinishTask(t3.ID, "done", 0)

	listA1 := reg.ListTasks("acct-a", "conv-1")
	if len(listA1) != 1 || listA1[0].ID != t1.ID {
		t.Fatalf("expected only t1 for (acct-a, conv-1), got %+v", listA1)
	}
	if _, _, ok := reg.GetTaskOutput("acct-b", t1.ID); ok {
		t.Fatalf("cross-account GetTaskOutput should fail")
	}
	info, lines, ok := reg.GetTaskOutput("acct-a", t1.ID)
	if !ok || info.LineCount != 1 || len(lines) != 1 || lines[0] != "hello from a1" {
		t.Fatalf("unexpected task output: ok=%v info=%+v lines=%v", ok, info, lines)
	}

	// Verify completed task cap per scope.
	for i := 0; i < 5; i++ {
		ti := reg.StartTask("acct-a", "conv-1", "extra", "echo x", "run_command", nil)
		reg.FinishTask(ti.ID, "done", 0)
	}
	if got := len(reg.ListTasks("acct-a", "conv-1")); got != 3 {
		t.Fatalf("expected maxDone=3 tasks retained, got %d", got)
	}

	// Verify scope cap eviction.
	for i := 0; i < 6; i++ {
		ti := reg.StartTask("acct-evict", "c"+string(rune('0'+i)), "ev", "true", "run_command", nil)
		reg.FinishTask(ti.ID, "done", 0)
	}
	reg.mu.Lock()
	scopeCount := len(reg.scopes)
	reg.mu.Unlock()
	if scopeCount > 4 {
		t.Fatalf("expected scopeCount <= 4, got %d", scopeCount)
	}
}

func TestRunCommandLiveStreamingAndCancel(t *testing.T) {
	ws := t.TempDir()
	ex := NewExecutor(&config.Config{ConnectedFolders: []string{ws}}, nil, nil, nil)
	defer ex.Close()
	ex.goals = NewGoalsStoreWithBaseDir(t.TempDir())

	ctx := WithTaskScope(context.Background(), "acct-live", "conv-live")

	// 1. Live line streaming during execution + GEMINI_WORKSPACE_DIR env.
	res, err := ex.toolRunCommand(ctx, map[string]any{
		"command":           "echo line1; echo line2; echo WS=$GEMINI_WORKSPACE_DIR",
		"explanation":       "stream test",
		"WaitMsBeforeAsync": 5000,
	})
	if err != nil {
		t.Fatalf("toolRunCommand failed: %v", err)
	}
	if res["status"] != "completed" || res["exit_code"] != 0 {
		t.Fatalf("unexpected result: %+v", res)
	}
	tasks := ex.Tasks().ListTasks("acct-live", "conv-live")
	if len(tasks) != 1 || tasks[0].Status != "done" || tasks[0].Title != "stream test" {
		t.Fatalf("unexpected tasks: %+v", tasks)
	}
	_, lines, ok := ex.Tasks().GetTaskOutput("acct-live", tasks[0].ID)
	if !ok || len(lines) < 3 {
		t.Fatalf("expected >= 3 streamed lines, got ok=%v lines=%v", ok, lines)
	}
	wsExpected := "WS=" + ex.Goals().WorkspaceDir("acct-live", "conv-live")
	if lines[0] != "line1" || lines[1] != "line2" || lines[2] != wsExpected {
		t.Fatalf("unexpected streamed lines: %v (want %s)", lines, wsExpected)
	}

	// 2. CancelTask kills a running command cleanly.
	bgRes, err := ex.toolRunCommand(ctx, map[string]any{
		"command":           "echo started; sleep 30",
		"WaitMsBeforeAsync": 300,
	})
	if err != nil {
		t.Fatalf("background run_command failed: %v", err)
	}
	if bgRes["status"] != "running" {
		t.Fatalf("expected running status, got %+v", bgRes)
	}
	list := ex.Tasks().ListTasks("acct-live", "conv-live")
	var runningID string
	for _, ti := range list {
		if ti.Status == "running" {
			runningID = ti.ID
		}
	}
	if runningID == "" {
		t.Fatalf("expected a running task in registry, got %+v", list)
	}
	if !ex.Tasks().CancelTaskForAccount("acct-live", runningID) {
		t.Fatalf("CancelTaskForAccount returned false")
	}
	deadline := time.Now().Add(3 * time.Second)
	for time.Now().Before(deadline) {
		info, _, _ := ex.Tasks().GetTaskOutput("acct-live", runningID)
		if info.Status == "killed" {
			return
		}
		time.Sleep(50 * time.Millisecond)
	}
	info, _, _ := ex.Tasks().GetTaskOutput("acct-live", runningID)
	t.Fatalf("expected killed status after cancel, got %+v", info)
}

func TestGoalsStoreWorkspaceExpansionAndMarkdownSync(t *testing.T) {
	base := t.TempDir()
	gs := NewGoalsStoreWithBaseDir(base)
	ex := NewExecutor(&config.Config{}, nil, nil, nil)
	defer ex.Close()
	ex.goals = gs

	ctxA := WithTaskScope(context.Background(), "acct-1", "conv-1")

	// Seed a user goal item first.
	_, err := gs.SaveAndSync(GoalState{
		AccountID:      "acct-1",
		ConversationID: "conv-1",
		MainGoal:       "Ship Inspector Backend",
		AutoContinue:   true,
		MaxAutoTurns:   5,
		Items: []GoalItem{
			{ID: "u1", Text: "User-defined check", Status: "pending", Source: "user"},
		},
	})
	if err != nil {
		t.Fatalf("SaveAndSync failed: %v", err)
	}

	// Agent writes artifacts/planner/task.md via $GEMINI_WORKSPACE_DIR.
	md := "# Ignored Heading\n\n- [x] Done step\n- [/] Working step\n- [ ] Next step\n"
	if _, err := ex.toolWriteFileCtx(ctxA, map[string]any{
		"TargetFile": "$GEMINI_WORKSPACE_DIR/artifacts/planner/task.md",
		"Content":    md,
	}); err != nil {
		t.Fatalf("toolWriteFileCtx with $GEMINI_WORKSPACE_DIR failed: %v", err)
	}

	stA, err := gs.Load("acct-1", "conv-1")
	if err != nil {
		t.Fatalf("Load failed: %v", err)
	}
	if stA.MainGoal != "Ship Inspector Backend" {
		t.Fatalf("expected existing MainGoal preserved, got %q", stA.MainGoal)
	}
	if len(stA.Items) != 4 {
		t.Fatalf("expected 1 user + 3 agent items = 4, got %+v", stA.Items)
	}
	if stA.Items[0].Source != "user" || stA.Items[0].ID != "u1" {
		t.Fatalf("expected user item preserved first, got %+v", stA.Items[0])
	}
	if stA.Items[1].Status != "done" || stA.Items[2].Status != "in_progress" || stA.Items[3].Status != "pending" {
		t.Fatalf("unexpected merged agent statuses: %+v", stA.Items)
	}

	// Planner file should be excluded from DiffTracker.
	if files, _, _ := ex.Diffs().Diffs("acct-1", "conv-1"); len(files) != 0 {
		t.Fatalf("expected task.md excluded from diff tracker, got %+v", files)
	}

	// Scope isolation: acct-2 should see an empty GoalState.
	stB, err := gs.Load("acct-2", "conv-1")
	if err != nil {
		t.Fatalf("Load B failed: %v", err)
	}
	if len(stB.Items) != 0 || stB.MainGoal != "" {
		t.Fatalf("expected empty isolated state for acct-2, got %+v", stB)
	}

	// Reading with ${GEMINI_WORKSPACE_DIR} expansion works.
	rRes, err := ex.toolReadFileCtx(ctxA, map[string]any{
		"AbsolutePath": "${GEMINI_WORKSPACE_DIR}/artifacts/planner/task.md",
	})
	if err != nil || !strings.Contains(rRes["content"].(string), "Working step") {
		t.Fatalf("toolReadFileCtx expansion failed: res=%+v err=%v", rRes, err)
	}

	// Ensure SyncTaskMarkdown writes back user edits.
	stA.Items[0].Status = "done"
	if _, err := gs.SaveAndSync(stA); err != nil {
		t.Fatalf("SaveAndSync update failed: %v", err)
	}
	raw, err := os.ReadFile(gs.TaskMarkdownPath("acct-1", "conv-1"))
	if err != nil {
		t.Fatalf("reading synced task.md failed: %v", err)
	}
	if !strings.Contains(string(raw), "- [x] User-defined check") {
		t.Fatalf("expected user edit synced to task.md, got:\n%s", string(raw))
	}

	// Sensitive paths inside/outside remain blocked even when env var is used.
	if _, err := ex.validatePathInWorkspaceCtx(ctxA, filepath.Join(os.Getenv("HOME"), ".config", "gemini-remote", "token.json")); err == nil {
		t.Fatalf("expected sensitive path to be blocked")
	}
}

func TestDiffTrackerCumulativeAndIsolation(t *testing.T) {
	ws := t.TempDir()
	ex := NewExecutor(&config.Config{ConnectedFolders: []string{ws}}, nil, nil, nil)
	defer ex.Close()

	target := filepath.Join(ws, "sample.txt")
	if err := os.WriteFile(target, []byte("line1\nline2\nline3\nline4\n"), 0o644); err != nil {
		t.Fatal(err)
	}

	ctxA := WithTaskScope(context.Background(), "acct-1", "conv-d")
	if _, err := ex.toolReplaceFileContentCtx(ctxA, map[string]any{
		"TargetFile":         target,
		"TargetContent":      "line2",
		"ReplacementContent": "line2-edited",
	}); err != nil {
		t.Fatalf("replace 1 failed: %v", err)
	}
	if _, err := ex.toolMultiReplaceFileContentCtx(ctxA, map[string]any{
		"TargetFile": target,
		"ReplacementChunks": []any{
			map[string]any{"TargetContent": "line4", "ReplacementContent": "line4-a\nline5-b"},
		},
	}); err != nil {
		t.Fatalf("multi replace failed: %v", err)
	}

	files, totalAdded, totalRemoved := ex.Diffs().Diffs("acct-1", "conv-d")
	if len(files) != 1 {
		t.Fatalf("expected 1 tracked file, got %d", len(files))
	}
	if totalAdded != 3 || totalRemoved != 2 {
		t.Fatalf("expected cumulative +3/-2, got +%d/-%d (entry=%+v)", totalAdded, totalRemoved, files[0])
	}
	if len(files[0].Hunks) == 0 || len(files[0].FullLines) != 5 {
		t.Fatalf("expected non-empty hunks and 5 full lines, got hunks=%d full=%d", len(files[0].Hunks), len(files[0].FullLines))
	}

	// Other conversation sees no diffs.
	other, oa, or := ex.Diffs().Diffs("acct-1", "conv-other")
	if len(other) != 0 || oa != 0 || or != 0 {
		t.Fatalf("expected empty diffs for other conv, got %+v +%d/-%d", other, oa, or)
	}
}

func TestGoalsStoreMergeUpdatesUserItemStatus(t *testing.T) {
	t.Setenv("XDG_CACHE_HOME", t.TempDir())
	gs := NewGoalsStore()
	if _, err := gs.SaveAndSync(GoalState{
		AccountID:      "acct-u",
		ConversationID: "conv-u",
		MainGoal:       "Refactor plan",
		Items: []GoalItem{
			{ID: "u1", Text: "Split main.rs", Status: "pending", Source: "user"},
			{ID: "u2", Text: "Split chat_view.rs", Status: "pending", Source: "user"},
		},
	}); err != nil {
		t.Fatalf("SaveAndSync failed: %v", err)
	}
	st, err := gs.MergeTaskMarkdown("acct-u", "conv-u", "# Refactor plan\n- [x] Split main.rs\n- [/] Split chat_view.rs (in progress)\n")
	if err != nil {
		t.Fatalf("MergeTaskMarkdown failed: %v", err)
	}
	if len(st.Items) != 2 {
		t.Fatalf("expected 2 merged items without duplicates, got %+v", st.Items)
	}
	if st.Items[0].Status != "done" || st.Items[0].Source != "user" {
		t.Fatalf("expected u1 updated to done, got %+v", st.Items[0])
	}
	if st.Items[1].Status != "in_progress" || st.Items[1].Source != "user" {
		t.Fatalf("expected u2 prefix-matched to in_progress, got %+v", st.Items[1])
	}
}

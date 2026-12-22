package daemon

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"

	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
)

func TestWriteObservedSessionSnapshotGenRejectsStaleGeneration(t *testing.T) {
	dir := t.TempDir()
	fp := filepath.Join(dir, "session_gen_test.json")

	newer := []*observedToolCall{
		{CallID: "c1", ToolName: "run_command", Command: "echo newer"},
		{CallID: "c2", ToolName: "view_file", Detail: "/tmp/b.go"},
	}
	older := []*observedToolCall{
		{CallID: "c1", ToolName: "run_command", Command: "echo older"},
	}

	writeObservedSessionSnapshotGen(fp, 2, newer)
	writeObservedSessionSnapshotGen(fp, 1, older)

	raw, err := os.ReadFile(fp)
	if err != nil {
		t.Fatalf("read snapshot: %v", err)
	}
	var got []*observedToolCall
	if err := json.Unmarshal(raw, &got); err != nil {
		t.Fatalf("unmarshal snapshot: %v", err)
	}
	if len(got) != 2 || got[0].Command != "echo newer" {
		t.Fatalf("expected newer generation snapshot to remain on disk, got=%+v", got)
	}
}

func TestAnnotateToolActivitiesPositionalFallbackSkipsUsedCallIDs(t *testing.T) {
	d := &Daemon{
		cfg:              &config.Config{DeviceID: "DEV-TEST"},
		observedSessions: make(map[string]*observedSession),
	}
	r1 := &observedToolCall{CallID: "cid_1", ToolName: "run_command", Command: "cmd one"}
	r2 := &observedToolCall{CallID: "cid_2", ToolName: "run_command", Command: "cmd two"}
	d.observedSessions["conv_pos"] = &observedSession{
		callIDs:     map[string]struct{}{"cid_1": {}, "cid_2": {}},
		callOrder:   []string{"cid_1", "cid_2"},
		callDetails: map[string]*observedToolCall{"cid_1": r1, "cid_2": r2},
		byTool:      map[string][]*observedToolCall{"run_command": {r1, r2}},
	}

	acts := []proto.RemoteToolActivity{
		{ID: "cid_1", ToolName: "run_command"},
		{ID: "", ToolName: "run_command"},
	}
	d.AnnotateToolActivities("conv_pos", acts)

	if acts[0].Command != "cmd one" {
		t.Fatalf("expected acts[0] matched to cid_1, got %q", acts[0].Command)
	}
	if acts[1].Command != "cmd two" {
		t.Fatalf("expected positional fallback to skip used cid_1 and pick cid_2, got %q", acts[1].Command)
	}

	// Also verify MCP positional fallback skips used CallIDs.
	m1 := &observedToolCall{CallID: "mcp_1", ToolName: "git/git_status", Command: `{"server":"git","tool":"git_status"}`}
	m2 := &observedToolCall{CallID: "mcp_2", ToolName: "git/git_diff", Command: `{"server":"git","tool":"git_diff"}`}
	d.observedSessions["conv_mcp_pos"] = &observedSession{
		callIDs:     map[string]struct{}{"mcp_1": {}, "mcp_2": {}},
		callOrder:   []string{"mcp_1", "mcp_2"},
		callDetails: map[string]*observedToolCall{"mcp_1": m1, "mcp_2": m2},
		mcpCalls:    []*observedToolCall{m1, m2},
		byTool:      map[string][]*observedToolCall{"git/git_status": {m1}, "git/git_diff": {m2}},
	}
	mcpActs := []proto.RemoteToolActivity{
		{ID: "mcp_1", Name: "Running MCP tool", ToolName: "git/git_status"},
		{ID: "server_diff_id", Name: "Running MCP tool", ToolName: "git/git_diff"},
	}
	d.AnnotateToolActivities("conv_mcp_pos", mcpActs)
	if mcpActs[1].Command != m2.Command {
		t.Fatalf("expected MCP positional fallback to skip used mcp_1 and pick mcp_2, got %q", mcpActs[1].Command)
	}
}

func TestMatchObservedCallByContentPrefersExplanationAndUniqueBase(t *testing.T) {
	c1 := &observedToolCall{CallID: "a", Detail: "/src/build_v19.py — Updating alpha thruster"}
	c2 := &observedToolCall{CallID: "b", Detail: "/src/build_v19.py — Updating beta fairing"}

	// Matches by explanation substring after " — " even though both share the same basename.
	got := matchObservedCallByContent([]*observedToolCall{c1, c2}, &proto.RemoteToolActivity{
		Explanation: "Updating beta fairing in build_v19.py",
	}, map[string]struct{}{})
	if got == nil || got.CallID != "b" {
		t.Fatalf("expected match on explanation substring 'Updating beta fairing' (call b), got=%+v", got)
	}

	// Basename-only match must return nil when two unused candidates share the same file.
	gotAmbiguous := matchObservedCallByContent([]*observedToolCall{c1, c2}, &proto.RemoteToolActivity{
		Explanation: "Editing build_v19.py",
	}, map[string]struct{}{})
	if gotAmbiguous != nil {
		t.Fatalf("expected nil for ambiguous basename-only match, got=%+v", gotAmbiguous)
	}

	// Basename-only match succeeds once only one unused candidate remains for that file.
	gotUnique := matchObservedCallByContent([]*observedToolCall{c1, c2}, &proto.RemoteToolActivity{
		Explanation: "Editing build_v19.py",
	}, map[string]struct{}{"a": {}})
	if gotUnique == nil || gotUnique.CallID != "b" {
		t.Fatalf("expected unique remaining basename candidate b, got=%+v", gotUnique)
	}
}

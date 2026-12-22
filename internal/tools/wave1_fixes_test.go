package tools

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/sam/gemini-remote-linux/internal/config"
)

func TestToolMultiReplaceFileContentJSONStringAndSkipped(t *testing.T) {
	ws := t.TempDir()
	fp := filepath.Join(ws, "sample.txt")
	if err := os.WriteFile(fp, []byte("hello world\nsecond line\n"), 0o644); err != nil {
		t.Fatalf("write sample: %v", err)
	}
	exec := NewExecutor(&config.Config{ConnectedFolders: []string{ws}}, nil, nil, nil)
	res, err := exec.toolMultiReplaceFileContent(map[string]any{
		"TargetFile":        fp,
		"ReplacementChunks": `[{"TargetContent":"hello","ReplacementContent":"hi"},{"TargetContent":"missing","ReplacementContent":"nope"}]`,
	})
	if err != nil {
		t.Fatalf("toolMultiReplaceFileContent failed: %v", err)
	}
	if got, _ := res["applied_edits"].(int); got != 1 {
		t.Fatalf("expected applied_edits=1, got %v", res["applied_edits"])
	}
	if got, _ := res["skipped_count"].(int); got != 1 {
		t.Fatalf("expected skipped_count=1, got %v", res["skipped_count"])
	}
	skipped, ok := res["skipped_indices"].([]int)
	if !ok || len(skipped) != 1 || skipped[0] != 1 {
		t.Fatalf("expected skipped_indices=[1], got %#v", res["skipped_indices"])
	}
	updated, err := os.ReadFile(fp)
	if err != nil {
		t.Fatalf("read updated: %v", err)
	}
	if !strings.Contains(string(updated), "hi world") {
		t.Fatalf("expected file content updated, got %q", string(updated))
	}
}

func TestFormatUnifiedEditDiffWithoutPath(t *testing.T) {
	diff := formatUnifiedEditDiff([]editSnippet{
		{Old: "old", New: "new", StartLine: 3, EndLine: 3},
	})
	if !strings.Contains(diff, "@@ L3-L3 @@") || !strings.Contains(diff, "- old") || !strings.Contains(diff, "+ new") {
		t.Fatalf("unexpected diff output: %q", diff)
	}
}

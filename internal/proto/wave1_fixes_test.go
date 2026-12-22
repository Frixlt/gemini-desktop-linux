package proto

import "testing"

func TestDedupToolActivitiesKeying(t *testing.T) {
	in := []RemoteToolActivity{
		{ID: "call-1", Name: "Running command", ToolName: "run_command", Command: "ls"},
		{ID: "call-1", Name: "Finished command", Output: "file.go", DurationMs: 42},
		{ID: "", ToolName: "view_file", Command: "/a.go", Detail: "/a.go"},
		{ID: "", ToolName: "view_file", Command: "/b.go", Detail: "/b.go"},
	}

	got := dedupToolActivities(in)
	if len(got) != 3 {
		t.Fatalf("expected 3 deduplicated activities, got %d: %+v", len(got), got)
	}
	if got[0].ID != "call-1" || got[0].Command != "ls" || got[0].Output != "file.go" || got[0].DurationMs != 42 {
		t.Fatalf("expected lossless merge for matching non-empty ID, got %+v", got[0])
	}
	if got[1].Command != "/a.go" || got[2].Command != "/b.go" {
		t.Fatalf("expected distinct empty-ID activities to stay separate, got %+v and %+v", got[1], got[2])
	}
}

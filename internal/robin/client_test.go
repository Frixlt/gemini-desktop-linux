package robin

import (
	"encoding/json"
	"strings"
	"testing"
)

func TestMCPToolDetectionAndInference(t *testing.T) {
	cases := []struct {
		toolShort string
		args      map[string]any
		wantMCP   bool
		wantSrv   string
		wantTool  string
	}{
		{"execute_mcp", map[string]any{"ServerName": "local-subagent", "ToolName": "gemini_remote_run"}, true, "local-subagent", "gemini_remote_run"},
		{"gemini_remote_run", nil, true, "local-subagent", "gemini_remote_run"},
		{"gemini_remote_wait", nil, true, "local-subagent", "gemini_remote_wait"},
		{"git_status", nil, true, "git", "git_status"},
		{"obsidian_read_note", nil, true, "obsidian", "obsidian_read_note"},
		{"custom__fetch", nil, true, "custom", "fetch"},
		{"run_command", nil, false, "", "run_command"},
		{"replace_file_content", nil, false, "", "replace_file_content"},
	}
	for _, tc := range cases {
		if got := isMCPToolName(tc.toolShort); got != tc.wantMCP {
			t.Fatalf("isMCPToolName(%q) = %v, want %v", tc.toolShort, got, tc.wantMCP)
		}
		if tc.wantMCP {
			srv, tool := inferMCPServerAndTool(tc.toolShort, tc.args)
			if srv != tc.wantSrv || tool != tc.wantTool {
				t.Fatalf("inferMCPServerAndTool(%q) = (%q, %q), want (%q, %q)", tc.toolShort, srv, tool, tc.wantSrv, tc.wantTool)
			}
		}
	}
}

func TestFormatMCPToolDetailAndCommandNoTruncationAt600(t *testing.T) {
	longPrompt := strings.Repeat("A", 950) + " TAIL_MARKER"

	// Direct gemini_remote_run
	directArgs := map[string]any{
		"prompt":            longPrompt,
		"model":             "gemini-2.5-pro",
		"thinking_level":    "high",
		"working_directory": "/home/frixit/Projects/app",
		"job_id":            "job-123",
	}
	detail := formatToolDetail("gemini_remote_run", directArgs)
	for _, want := range []string{"local-subagent/gemini_remote_run", "job_id=job-123", "model=gemini-2.5-pro", "thinking_level=high", "working_directory=/home/frixit/Projects/app"} {
		if !strings.Contains(detail, want) {
			t.Fatalf("direct detail missing %q: %s", want, detail)
		}
	}
	cmd := formatToolCommand("gemini_remote_run", directArgs)
	var parsed struct {
		Server    string         `json:"server"`
		Tool      string         `json:"tool"`
		Arguments map[string]any `json:"arguments"`
	}
	if err := json.Unmarshal([]byte(cmd), &parsed); err != nil {
		t.Fatalf("direct command is not valid JSON: %v\n%s", err, cmd)
	}
	if parsed.Server != "local-subagent" || parsed.Tool != "gemini_remote_run" {
		t.Fatalf("unexpected server/tool in command JSON: %+v", parsed)
	}
	if gotPrompt, _ := parsed.Arguments["prompt"].(string); !strings.Contains(gotPrompt, "TAIL_MARKER") {
		t.Fatalf("prompt was truncated under 600 chars: len=%d", len(gotPrompt))
	}

	// execute_mcp wrapper
	execArgs := map[string]any{
		"ServerName": "local-subagent",
		"ToolName":   "gemini_remote_run",
		"Arguments": map[string]any{
			"prompt": longPrompt,
			"job_id": "job-456",
		},
	}
	execDetail := formatToolDetail("execute_mcp", execArgs)
	if !strings.Contains(execDetail, "local-subagent/gemini_remote_run") || !strings.Contains(execDetail, "job_id=job-456") {
		t.Fatalf("execute_mcp detail mismatch: %s", execDetail)
	}
	execCmd := formatToolCommand("execute_mcp", execArgs)
	if !strings.Contains(execCmd, "TAIL_MARKER") {
		t.Fatalf("execute_mcp command chopped prompt: len=%d", len(execCmd))
	}
}

func TestFormatFileEditDetailAndCommandDiffPreview(t *testing.T) {
	detail := formatToolDetail("replace_file_content", map[string]any{
		"TargetFile":  "/tmp/repo/pkg/handler.go",
		"explanation": "Update timeout value",
	})
	if detail != "handler.go — Update timeout value" {
		t.Fatalf("unexpected file edit detail: %q", detail)
	}

	cmd := formatToolCommand("replace_file_content", map[string]any{
		"TargetFile":         "/tmp/repo/pkg/handler.go",
		"StartLine":          12,
		"EndLine":            14,
		"TargetContent":      "timeout := 5\nretry := 1",
		"ReplacementContent": "timeout := 30\nretry := 3",
	})
	for _, want := range []string{"replace_file_content /tmp/repo/pkg/handler.go", "@@ L12-L14 @@", "- timeout := 5", "+ timeout := 30"} {
		if !strings.Contains(cmd, want) {
			t.Fatalf("replace command missing %q:\n%s", want, cmd)
		}
	}

	mcmd := formatToolCommand("multi_replace_file_content", map[string]any{
		"TargetFile": "/tmp/repo/pkg/handler.go",
		"ReplacementChunks": []any{
			map[string]any{"StartLine": 2, "EndLine": 2, "TargetContent": "oldA", "ReplacementContent": "newA"},
			map[string]any{"StartLine": 8, "EndLine": 9, "TargetContent": "oldB", "ReplacementContent": "newB"},
		},
	})
	for _, want := range []string{"@@ L2-L2 @@", "- oldA", "+ newA", "@@ L8-L9 @@", "- oldB", "+ newB"} {
		if !strings.Contains(mcmd, want) {
			t.Fatalf("multi_replace command missing %q:\n%s", want, mcmd)
		}
	}
}

func TestFormatToolOutputDiffAndRemoteStructured(t *testing.T) {
	outDiff := formatToolOutput(map[string]any{
		"success": true,
		"path":    "/tmp/a.go",
		"diff":    "@@ L1-L1 @@\n- old\n+ new",
		"output":  "ignored when diff present",
	}, "")
	if outDiff != "@@ L1-L1 @@\n- old\n+ new" {
		t.Fatalf("expected diff priority, got: %q", outDiff)
	}

	longResp := strings.Repeat("B", 1200) + " END_RESP"
	outMCP := formatToolOutput(map[string]any{
		"status":      "completed",
		"job_id":      "job-789",
		"status_text": "done",
		"response":    longResp,
	}, "")
	for _, want := range []string{`"status": "completed"`, `"job_id": "job-789"`, `"status_text": "done"`, "END_RESP"} {
		if !strings.Contains(outMCP, want) {
			t.Fatalf("structured MCP output missing %q: %s", want, outMCP)
		}
	}
}

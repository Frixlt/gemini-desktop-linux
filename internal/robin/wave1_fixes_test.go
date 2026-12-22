package robin

import (
	"encoding/json"
	"strings"
	"testing"
	"unicode/utf8"
)

func TestExtractMCPSubArgsAndCommandJSONString(t *testing.T) {
	args := map[string]any{
		"ServerName": "git",
		"ToolName":   "git_log",
		"Arguments":  `{"repo_path":"/tmp/repo","limit":5}`,
	}
	sub := extractMCPSubArgs("execute_mcp", args)
	if sub == nil || sub["repo_path"] != "/tmp/repo" {
		t.Fatalf("expected JSON-string Arguments to unmarshal into map, got %+v", sub)
	}
	cmd := formatMCPToolCommand("execute_mcp", args)
	var decoded map[string]any
	if err := json.Unmarshal([]byte(cmd), &decoded); err != nil {
		t.Fatalf("formatMCPToolCommand output not JSON: %v (%s)", err, cmd)
	}
	argMap, ok := decoded["arguments"].(map[string]any)
	if !ok || argMap["repo_path"] != "/tmp/repo" {
		t.Fatalf("expected decoded arguments map in command, got %+v", decoded["arguments"])
	}
}

func TestFormatToolCommandRuneCap4000(t *testing.T) {
	// 3500 multi-byte runes (> 600 bytes and > 4000 bytes, < 4000 runes): must NOT be truncated.
	under := strings.Repeat("é", 3500)
	cmdUnder := formatToolCommand("custom_tool", map[string]any{"body": under})
	var parsedUnder map[string]any
	jsonPart := strings.TrimPrefix(cmdUnder, "custom_tool ")
	if err := json.Unmarshal([]byte(jsonPart), &parsedUnder); err == nil {
		if body, _ := parsedUnder["body"].(string); body != under {
			t.Fatalf("expected 3500-rune string to remain intact, got %d runes", utf8.RuneCountInString(body))
		}
	}

	// 4500 runes: must be truncated to 4000 runes (or truncated by outer command cap).
	over := strings.Repeat("界", 4500)
	cmdOver := formatToolCommand("custom_tool", map[string]any{"body": over})
	if strings.Contains(cmdOver, over) {
		t.Fatalf("expected 4500-rune string to be truncated")
	}
}

func TestFormatStructuredMCPRemoteOutputUnwrapsEnvelope(t *testing.T) {
	env := map[string]any{
		"content": []any{
			map[string]any{
				"type": "text",
				"text": `{"status":"running","job_id":"job_123","status_text":"working"}`,
			},
		},
	}
	if !isStructuredMCPRemoteResponse(env) {
		t.Fatalf("expected enveloped MCP response to be recognized as structured")
	}
	out := formatStructuredMCPRemoteOutput(env)
	if !strings.Contains(out, `"job_id": "job_123"`) || !strings.Contains(out, `"status_text": "working"`) {
		t.Fatalf("expected unwrapped structured output, got: %s", out)
	}
}

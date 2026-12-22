package robin

import (
	"context"
	"encoding/json"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"strings"
	"time"
	"unicode/utf8"
)

// ToolExecEvent is a real-time event emitted when the local daemon executes a remote tool call.
type ToolExecEvent struct {
	SessionID           string   `json:"session_id"`
	CallID              string   `json:"call_id,omitempty"`
	ToolName            string   `json:"tool_name"`
	ArgsBrief           string   `json:"args_brief,omitempty"`
	Command             string   `json:"command,omitempty"`
	Output              string   `json:"output,omitempty"`
	Detail              string   `json:"detail,omitempty"`
	Phase               string   `json:"phase"` // session_connected, started, finished, error, session_ended
	Error               string   `json:"error,omitempty"`
	Failed              bool     `json:"failed,omitempty"`
	DurationMs          int64    `json:"duration_ms,omitempty"`
	TimestampUnix       int64    `json:"timestamp_unix"`
	ChildConversationID string   `json:"child_conversation_id,omitempty"`
	ViewedImages        []string `json:"viewed_images,omitempty"`
	SearchResults       []string `json:"search_results,omitempty"`
}

// SessionHooks is an optional set of callbacks to notify the daemon of remote tool session state changes.
type SessionHooks struct {
	OnToolCallStart func()
	OnToolCallEnd   func()
	OnIdle          func(idle bool)
	OnToolEvent     func(ToolExecEvent)
	// When a signal arrives on RefreshCh, gracefully close and reconnect only if the current stream is completely idle.
	RefreshCh <-chan struct{}
	// When Proactive is true, briefly retry if the initial session is not yet registered (NoActiveSession/NOT_FOUND) immediately after ProcessQuery.
	Proactive bool
}

// extractChildConversationID extracts a child conversation_id (e.g. "c_...") from an MCP tool response map,
// inspecting nested maps, slices, and JSON-encoded text blocks.
func extractChildConversationID(v any) string {
	switch x := v.(type) {
	case map[string]any:
		if raw, ok := x["conversation_id"]; ok {
			if s, ok := raw.(string); ok {
				s = strings.TrimSpace(s)
				if strings.HasPrefix(s, "c_") {
					return s
				}
			}
		}
		for _, k := range []string{"result", "content", "structuredContent", "text", "output"} {
			if sub, ok := x[k]; ok {
				if id := extractChildConversationID(sub); id != "" {
					return id
				}
			}
		}
	case []any:
		for _, item := range x {
			if id := extractChildConversationID(item); id != "" {
				return id
			}
		}
	case string:
		trimmed := strings.TrimSpace(x)
		if strings.HasPrefix(trimmed, "{") && strings.Contains(trimmed, "conversation_id") {
			var parsed map[string]any
			if err := json.Unmarshal([]byte(trimmed), &parsed); err == nil {
				return extractChildConversationID(parsed)
			}
		}
	}
	return ""
}

// ToolCount returns the number of currently registered desktop tools.
func (c *Client) ToolCount() int {
	if c.executor == nil {
		return 0
	}
	return len(c.executor.Declarations())
}

func truncateRunes(s string, maxRunes int) string {
	r := []rune(s)
	if len(r) <= maxRunes {
		return s
	}
	if maxRunes <= 1 {
		return string(r[:maxRunes])
	}
	return string(r[:maxRunes-1]) + "…"
}

func stringArg(args map[string]any, keys ...string) string {
	for _, k := range keys {
		if v, ok := args[k]; ok && v != nil {
			if s, ok := v.(string); ok {
				if trimmed := strings.TrimSpace(s); trimmed != "" {
					return trimmed
				}
			} else if trimmed := strings.TrimSpace(fmt.Sprintf("%v", v)); trimmed != "" && trimmed != "<nil>" {
				return trimmed
			}
		}
	}
	return ""
}

func isImagePath(p string) bool {
	lower := strings.ToLower(strings.TrimSpace(p))
	for _, ext := range []string{".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".heic", ".heif", ".svg", ".avif"} {
		if strings.HasSuffix(lower, ext) {
			return true
		}
	}
	return false
}

func summarizeToolArgs(args map[string]any) string {
	if len(args) == 0 {
		return ""
	}
	if srv := stringArg(args, "ServerName", "server_name", "server"); srv != "" {
		if tool := stringArg(args, "ToolName", "tool_name", "tool"); tool != "" {
			return srv + "/" + tool
		}
	}
	for _, key := range []string{"intent", "explanation", "TargetFile", "AbsolutePath", "FilePath", "DirectoryPath", "SearchPath", "command", "CommandLine", "path", "directory", "Query", "query", "pattern", "ToolName", "name"} {
		if s := stringArg(args, key); s != "" {
			return truncateRunes(strings.ReplaceAll(s, "\n", " "), 80)
		}
	}
	return ""
}

func formatToolDetail(toolShort string, args map[string]any) string {
	if len(args) == 0 {
		return ""
	}
	if isMCPToolName(toolShort) {
		return formatMCPToolDetail(toolShort, args)
	}
	if isFileEditTool(toolShort) {
		return formatFileEditDetail(toolShort, args)
	}
	if expl := stringArg(args, "explanation", "intent"); expl != "" {
		return truncateRunes(strings.ReplaceAll(expl, "\n", " "), 120)
	}
	if p := stringArg(args, "AbsolutePath", "TargetFile", "FilePath", "DirectoryPath", "SearchPath", "path"); p != "" {
		if q := stringArg(args, "Query", "query", "Pattern", "pattern"); q != "" {
			return truncateRunes(q+" in "+p, 120)
		}
		return truncateRunes(p, 120)
	}
	return summarizeToolArgs(args)
}

func formatToolCommand(toolShort string, args map[string]any) string {
	if len(args) == 0 {
		return ""
	}
	if isMCPToolName(toolShort) {
		return formatMCPToolCommand(toolShort, args)
	}
	switch toolShort {
	case "run_command":
		return truncateRunes(stringArg(args, "CommandLine", "command"), 4000)
	case "run_python":
		return truncateRunes(stringArg(args, "code", "script", "Code"), 4000)
	case "command_status":
		if id := stringArg(args, "CommandId", "command_id"); id != "" {
			return "command_status " + id
		}
	case "send_command_input":
		id := stringArg(args, "CommandId", "command_id")
		if inp := stringArg(args, "Input", "input"); inp != "" {
			return truncateRunes(fmt.Sprintf("send_command_input %s: %s", id, inp), 2000)
		}
		if term, ok := args["Terminate"].(bool); ok && term {
			return "terminate " + id
		}
	case "view_file", "read_file", "list_dir", "list_directory":
		p := stringArg(args, "AbsolutePath", "DirectoryPath", "FilePath", "path")
		if p != "" {
			sl := stringArg(args, "StartLine", "start_line")
			el := stringArg(args, "EndLine", "end_line")
			if sl != "" || el != "" {
				return fmt.Sprintf("%s:%s-%s", p, sl, el)
			}
			return p
		}
	case "grep_search":
		q := stringArg(args, "Query", "query")
		p := stringArg(args, "SearchPath", "path")
		if q != "" && p != "" {
			return fmt.Sprintf("grep %q %s", q, p)
		}
		return q
	case "find_by_name":
		pat := stringArg(args, "Pattern", "pattern")
		dir := stringArg(args, "SearchDirectory", "directory", "path")
		if pat != "" && dir != "" {
			return fmt.Sprintf("find %s -name %q", dir, pat)
		}
		return pat
	case "write_to_file", "write_file", "replace_file_content", "multi_replace_file_content":
		if cmd := formatFileEditCommand(toolShort, args); cmd != "" {
			return cmd
		}
	}
	clean := make(map[string]any, len(args))
	for k, v := range args {
		if k == "explanation" || k == "waitForPreviousTools" {
			continue
		}
		if s, ok := v.(string); ok && utf8.RuneCountInString(s) > 4000 {
			clean[k] = truncateRunes(s, 4000)
		} else {
			clean[k] = v
		}
	}
	if len(clean) == 0 {
		return ""
	}
	if b, err := json.Marshal(clean); err == nil {
		return truncateRunes(toolShort+" "+string(b), 8000)
	}
	return ""
}

func formatToolOutput(resp map[string]any, errMsg string) string {
	const maxOutRunes = 14000
	appendErr := func(out string) string {
		if errMsg != "" && !strings.Contains(out, errMsg) {
			if out != "" {
				out += "\n"
			}
			out += "Error: " + errMsg
		}
		return truncateRunes(out, maxOutRunes)
	}
	if len(resp) == 0 {
		return appendErr("")
	}
	stdout := stringArg(resp, "stdout")
	stderr := stringArg(resp, "stderr")
	if stdout != "" || stderr != "" {
		var sb strings.Builder
		if stdout != "" {
			sb.WriteString(stdout)
		}
		if stderr != "" {
			if sb.Len() > 0 {
				sb.WriteString("\n[stderr]\n")
			}
			sb.WriteString(stderr)
		}
		return appendErr(sb.String())
	}
	if diff := stringArg(resp, "diff"); diff != "" {
		return appendErr(diff)
	}
	if isStructuredMCPRemoteResponse(resp) {
		if formatted := formatStructuredMCPRemoteOutput(resp); formatted != "" {
			return appendErr(formatted)
		}
	}
	for _, key := range []string{"output", "result", "content", "text", "message", "status"} {
		if v, ok := resp[key]; ok && v != nil {
			switch tv := v.(type) {
			case string:
				if strings.TrimSpace(tv) != "" {
					return appendErr(tv)
				}
			default:
				if b, err := json.MarshalIndent(tv, "", "  "); err == nil && len(b) > 0 {
					return appendErr(string(b))
				}
			}
		}
	}
	if errMsg != "" {
		return appendErr("")
	}
	if b, err := json.MarshalIndent(resp, "", "  "); err == nil {
		return truncateRunes(string(b), maxOutRunes)
	}
	return ""
}

func extractToolError(resp map[string]any) string {
	if len(resp) == 0 {
		return ""
	}
	errVal, ok := resp["error"]
	if !ok || errVal == nil {
		return ""
	}
	switch v := errVal.(type) {
	case bool:
		if !v {
			return ""
		}
		return "true"
	case string:
		return strings.TrimSpace(v)
	default:
		s := strings.TrimSpace(fmt.Sprintf("%v", errVal))
		if s == "" || s == "<nil>" {
			return ""
		}
		return s
	}
}

func extractViewedImages(toolShort string, args map[string]any) []string {
	if toolShort != "view_file" && toolShort != "read_file" {
		return nil
	}
	p := stringArg(args, "AbsolutePath", "FilePath", "path")
	if p != "" && isImagePath(p) {
		return []string{p}
	}
	return nil
}

func extractSearchResults(toolShort string, resp map[string]any) []string {
	if len(resp) == 0 {
		return nil
	}
	var out []string
	seen := make(map[string]struct{})
	add := func(s string) {
		s = strings.TrimSpace(s)
		if s == "" || len(out) >= 12 {
			return
		}
		if _, ok := seen[s]; ok {
			return
		}
		seen[s] = struct{}{}
		out = append(out, s)
	}
	if toolShort == "grep_search" || toolShort == "find_by_name" {
		if raw, ok := resp["matches"]; ok {
			if list, ok := raw.([]any); ok {
				for _, item := range list {
					if m, ok := item.(map[string]any); ok {
						if p := stringArg(m, "path", "file", "relative_path"); p != "" {
							add(p)
						}
					} else if s, ok := item.(string); ok {
						add(s)
					}
				}
			}
		}
	}
	return out
}

func isToolResponseFailed(resp map[string]any, errMsg string) bool {
	if errMsg != "" {
		return true
	}
	if len(resp) == 0 {
		return false
	}
	if ec, ok := resp["exit_code"]; ok {
		switch v := ec.(type) {
		case int:
			if v != 0 {
				return true
			}
		case int64:
			if v != 0 {
				return true
			}
		case float64:
			if int(v) != 0 {
				return true
			}
		}
	}
	return false
}

// ExecuteRemoteToolsSession opens a bidirectional gRPC stream on WakeUpEvent to handle tool calls,
// automatically renewing the stream while the server keeps the session active for multi-turn conversations.
func (c *Client) ExecuteRemoteToolsSession(ctx context.Context, sessionRoutingKey, routingToken string) error {
	return c.ExecuteRemoteToolsSessionWithHooks(ctx, sessionRoutingKey, routingToken, SessionHooks{})
}

const (
	defaultRolloverInterval        = 240 * time.Second
	defaultActiveTurnRolloverGrace = 60 * time.Second
	defaultGracefulCloseTimeout    = 1500 * time.Millisecond
	defaultGracefulReconnectDelay  = 150 * time.Millisecond
	defaultForcedReconnectDelay    = 1500 * time.Millisecond
	defaultShortStreamThreshold    = 5 * time.Second
	defaultProactiveRetryBaseDelay = 150 * time.Millisecond
)

func isParallelSafeReadOnlyTool(name string) bool {
	switch strings.TrimPrefix(name, "client:") {
	case "read_file", "view_file", "list_directory", "list_dir", "find_by_name",
		"grep_search", "find_folders", "list_skills", "ReadSkill", "list_mcp":
		return true
	default:
		return false
	}
}

func canParallelizeToolBatch(calls []proto.RemoteFunctionCall) bool {
	if len(calls) <= 1 {
		return false
	}
	for _, fc := range calls {
		if !isParallelSafeReadOnlyTool(fc.Name) {
			return false
		}
	}
	return true
}

func (c *Client) streamRolloverInterval() time.Duration {
	if c.rolloverInterval > 0 {
		return c.rolloverInterval
	}
	return defaultRolloverInterval
}

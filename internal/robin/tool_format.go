package robin

import (
	"encoding/json"
	"fmt"
	"path/filepath"
	"strings"
)

const (
	maxMCPCommandRunes = 8000
	maxMCPOutputRunes  = 8000
	maxEditDiffRunes   = 4000
)

// isMCPToolName returns true for execute_mcp, direct MCP server tools (gemini_remote_*, git_*, obsidian_*),
// and double-underscore prefixed tools (<server>__<tool>).
func isMCPToolName(toolShort string) bool {
	t := strings.TrimSpace(toolShort)
	if t == "" {
		return false
	}
	if t == "execute_mcp" ||
		strings.HasPrefix(t, "gemini_remote_") ||
		strings.HasPrefix(t, "swarm_") ||
		strings.HasPrefix(t, "git_") ||
		strings.HasPrefix(t, "obsidian_") {
		return true
	}
	if idx := strings.Index(t, "__"); idx > 0 && idx+2 < len(t) {
		return true
	}
	return false
}

// inferMCPServerAndTool extracts the logical MCP server and tool name from either execute_mcp args
// or a direct/prefixed MCP tool name.
func inferMCPServerAndTool(toolShort string, args map[string]any) (server, tool string) {
	t := strings.TrimSpace(toolShort)
	if t == "execute_mcp" {
		srv := stringArg(args, "ServerName", "server_name", "server")
		tn := stringArg(args, "ToolName", "tool_name", "tool")
		return srv, tn
	}
	if strings.HasPrefix(t, "gemini_remote_") || strings.HasPrefix(t, "swarm_") {
		return "local-subagent", t
	}
	if strings.HasPrefix(t, "git_") {
		return "git", t
	}
	if strings.HasPrefix(t, "obsidian_") {
		return "obsidian", t
	}
	if idx := strings.Index(t, "__"); idx > 0 && idx+2 < len(t) {
		return t[:idx], t[idx+2:]
	}
	return "", t
}

func decodeMCPArguments(raw any) map[string]any {
	switch v := raw.(type) {
	case map[string]any:
		return v
	case string:
		trimmed := strings.TrimSpace(v)
		if strings.HasPrefix(trimmed, "{") {
			var m map[string]any
			if err := json.Unmarshal([]byte(trimmed), &m); err == nil {
				return m
			}
		}
	}
	return nil
}

func extractMCPSubArgs(toolShort string, args map[string]any) map[string]any {
	if toolShort == "execute_mcp" {
		if m := decodeMCPArguments(args["Arguments"]); m != nil {
			return m
		}
		if m := decodeMCPArguments(args["arguments"]); m != nil {
			return m
		}
		return nil
	}
	clean := make(map[string]any, len(args))
	for k, v := range args {
		if k == "explanation" || k == "waitForPreviousTools" {
			continue
		}
		clean[k] = v
	}
	return clean
}

func formatMCPToolDetail(toolShort string, args map[string]any) string {
	srv, tool := inferMCPServerAndTool(toolShort, args)
	header := tool
	if srv != "" && tool != "" {
		header = srv + "/" + tool
	} else if srv != "" {
		header = srv
	}
	sub := extractMCPSubArgs(toolShort, args)
	var parts []string
	for _, key := range []string{"swarm_id", "agent_name", "profile", "role", "channel", "job_id", "conversation_id", "model", "thinking_level", "working_directory", "repo_path", "branch", "note_path"} {
		if v := stringArg(sub, key); v != "" {
			parts = append(parts, fmt.Sprintf("%s=%s", key, truncateRunes(strings.ReplaceAll(v, "\n", " "), 80)))
		}
	}
	promptBrief := stringArg(sub, "goal_title", "prompt", "text", "query", "command", "message", "reason", "path", "url", "commit", "target")
	expl := stringArg(args, "explanation", "intent")
	if promptBrief != "" {
		parts = append(parts, truncateRunes(strings.ReplaceAll(promptBrief, "\n", " "), 120))
	} else if expl != "" {
		parts = append(parts, truncateRunes(strings.ReplaceAll(expl, "\n", " "), 120))
	}
	if len(parts) > 0 {
		detail := strings.Join(parts, " · ")
		if header != "" {
			return header + " — " + detail
		}
		return detail
	}
	return header
}

func isFileEditTool(toolShort string) bool {
	switch toolShort {
	case "replace_file_content", "multi_replace_file_content", "write_to_file", "write_file":
		return true
	}
	return false
}

func formatFileEditDetail(toolShort string, args map[string]any) string {
	p := stringArg(args, "TargetFile", "FilePath", "AbsolutePath", "path")
	expl := stringArg(args, "explanation", "intent")
	if p != "" && expl != "" {
		return filepath.Base(p) + " — " + truncateRunes(strings.ReplaceAll(expl, "\n", " "), 120)
	}
	if p != "" {
		return truncateRunes(p, 120)
	}
	if expl != "" {
		return truncateRunes(strings.ReplaceAll(expl, "\n", " "), 120)
	}
	return summarizeToolArgs(args)
}

func capMCPArgsRecursive(v any, maxStrRunes int) any {
	switch tv := v.(type) {
	case string:
		return truncateRunes(tv, maxStrRunes)
	case map[string]any:
		out := make(map[string]any, len(tv))
		for k, val := range tv {
			out[k] = capMCPArgsRecursive(val, maxStrRunes)
		}
		return out
	case []any:
		out := make([]any, len(tv))
		for i, val := range tv {
			out[i] = capMCPArgsRecursive(val, maxStrRunes)
		}
		return out
	default:
		return v
	}
}

func formatMCPToolCommand(toolShort string, args map[string]any) string {
	srv, tool := inferMCPServerAndTool(toolShort, args)
	var sub any
	if toolShort == "execute_mcp" {
		if v, ok := args["Arguments"]; ok && v != nil {
			if m := decodeMCPArguments(v); m != nil {
				sub = m
			} else {
				sub = v
			}
		} else if v, ok := args["arguments"]; ok && v != nil {
			if m := decodeMCPArguments(v); m != nil {
				sub = m
			} else {
				sub = v
			}
		}
	} else {
		clean := extractMCPSubArgs(toolShort, args)
		if len(clean) > 0 {
			sub = clean
		}
	}
	if sub != nil {
		sub = capMCPArgsRecursive(sub, maxMCPCommandRunes)
	}
	payload := map[string]any{
		"server":    srv,
		"tool":      tool,
		"arguments": sub,
	}
	if b, err := json.Marshal(payload); err == nil {
		return truncateRunes(string(b), maxMCPCommandRunes)
	}
	if srv != "" && tool != "" {
		return srv + "/" + tool
	}
	return tool
}

func formatFileEditCommand(toolShort string, args map[string]any) string {
	p := stringArg(args, "TargetFile", "FilePath", "AbsolutePath", "path")
	if p == "" {
		return ""
	}
	var sb strings.Builder
	sb.WriteString(toolShort)
	sb.WriteByte(' ')
	sb.WriteString(p)

	sl := stringArg(args, "StartLine", "start_line")
	el := stringArg(args, "EndLine", "end_line")
	if sl != "" || el != "" {
		if el != "" {
			fmt.Fprintf(&sb, "\n@@ L%s-L%s @@", sl, el)
		} else {
			fmt.Fprintf(&sb, "\n@@ L%s @@", sl)
		}
	}

	switch toolShort {
	case "replace_file_content":
		oldStr := stringArg(args, "TargetContent", "old_str")
		newStr := stringArg(args, "ReplacementContent", "new_str")
		writePrefixedLines(&sb, "- ", oldStr)
		writePrefixedLines(&sb, "+ ", newStr)
	case "multi_replace_file_content":
		chunks := extractReplacementChunks(args)
		for _, cm := range chunks {
			csl := stringArg(cm, "StartLine", "start_line")
			cel := stringArg(cm, "EndLine", "end_line")
			if csl != "" || cel != "" {
				if cel != "" {
					fmt.Fprintf(&sb, "\n@@ L%s-L%s @@", csl, cel)
				} else {
					fmt.Fprintf(&sb, "\n@@ L%s @@", csl)
				}
			}
			writePrefixedLines(&sb, "- ", stringArg(cm, "TargetContent", "old_str"))
			writePrefixedLines(&sb, "+ ", stringArg(cm, "ReplacementContent", "new_str"))
		}
	case "write_to_file", "write_file":
		if content := stringArg(args, "Content", "content"); content != "" {
			writePrefixedLines(&sb, "+ ", content)
		}
	}
	return truncateRunes(sb.String(), maxEditDiffRunes)
}

func extractReplacementChunks(args map[string]any) []map[string]any {
	var raw []any
	if c, ok := args["ReplacementChunks"].([]any); ok && len(c) > 0 {
		raw = c
	} else if c, ok := args["replacement_chunks"].([]any); ok && len(c) > 0 {
		raw = c
	} else if s, ok := args["ReplacementChunks"].(string); ok && strings.HasPrefix(strings.TrimSpace(s), "[") {
		_ = json.Unmarshal([]byte(s), &raw)
	}
	var out []map[string]any
	for _, item := range raw {
		if m, ok := item.(map[string]any); ok {
			out = append(out, m)
		}
	}
	return out
}

func writePrefixedLines(sb *strings.Builder, prefix, s string) {
	if s == "" {
		return
	}
	trimmed := strings.TrimSuffix(s, "\n")
	for _, line := range strings.Split(trimmed, "\n") {
		sb.WriteByte('\n')
		sb.WriteString(prefix)
		sb.WriteString(line)
	}
}

func unwrapMCPEnvelope(resp map[string]any) map[string]any {
	if len(resp) == 0 {
		return resp
	}
	items, ok := resp["content"].([]any)
	if !ok || len(items) == 0 {
		return resp
	}
	for _, item := range items {
		m, ok := item.(map[string]any)
		if !ok {
			continue
		}
		if typ, _ := m["type"].(string); typ != "text" {
			continue
		}
		text, _ := m["text"].(string)
		trimmed := strings.TrimSpace(text)
		if !strings.HasPrefix(trimmed, "{") {
			continue
		}
		var unwrapped map[string]any
		if err := json.Unmarshal([]byte(trimmed), &unwrapped); err == nil && len(unwrapped) > 0 {
			return unwrapped
		}
	}
	return resp
}

func isStructuredMCPRemoteResponse(resp map[string]any) bool {
	resp = unwrapMCPEnvelope(resp)
	if len(resp) == 0 {
		return false
	}
	if _, hasJob := resp["job_id"]; hasJob {
		return true
	}
	if _, hasStatusText := resp["status_text"]; hasStatusText {
		return true
	}
	if _, hasResp := resp["response"]; hasResp {
		return true
	}
	return false
}

func formatStructuredMCPRemoteOutput(resp map[string]any) string {
	resp = unwrapMCPEnvelope(resp)
	keep := make(map[string]any)
	for _, k := range []string{"status", "job_id", "conversation_id", "status_text", "response", "text", "error"} {
		if v, ok := resp[k]; ok && v != nil {
			if s, ok := v.(string); ok {
				if strings.TrimSpace(s) == "" {
					continue
				}
				keep[k] = truncateRunes(s, maxMCPOutputRunes)
			} else {
				keep[k] = v
			}
		}
	}
	if len(keep) == 0 {
		return ""
	}
	if b, err := json.MarshalIndent(keep, "", "  "); err == nil {
		return truncateRunes(string(b), maxMCPOutputRunes)
	}
	return ""
}

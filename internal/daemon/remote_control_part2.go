package daemon

import (
	"encoding/json"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"path/filepath"
	"strings"
)

func (d *Daemon) ensureObservedSessionLocked(sessionID string) *observedSession {
	sessionID = strings.TrimSpace(sessionID)
	if sessionID == "" {
		return nil
	}
	if d.observedSessions == nil {
		d.observedSessions = make(map[string]*observedSession)
	}
	obs, exists := d.observedSessions[sessionID]
	if !exists {
		if len(d.observedSessionOrder) >= maxObservedSessions {
			evict := d.observedSessionOrder[0]
			d.observedSessionOrder = d.observedSessionOrder[1:]
			delete(d.observedSessions, evict)
		}
		obs = &observedSession{
			callIDs:     make(map[string]struct{}),
			callDetails: make(map[string]*observedToolCall),
			byTool:      make(map[string][]*observedToolCall),
		}
		d.observedSessions[sessionID] = obs
		d.observedSessionOrder = append(d.observedSessionOrder, sessionID)
	}
	return obs
}

func removeCallFromSlice(list []*observedToolCall, callID string) []*observedToolCall {
	if len(list) == 0 || callID == "" {
		return list
	}
	for i, rec := range list {
		if rec != nil && rec.CallID == callID {
			copy(list[i:], list[i+1:])
			list[len(list)-1] = nil
			return list[:len(list)-1]
		}
	}
	return list
}

func (d *Daemon) recordObservedSessionLocked(ev robin.ToolExecEvent) (string, []*observedToolCall) {
	obs := d.ensureObservedSessionLocked(ev.SessionID)
	if obs == nil {
		return "", nil
	}
	callID := strings.TrimSpace(ev.CallID)
	if callID == "" {
		callID = syntheticCallID(ev)
	}
	if _, seen := obs.callIDs[callID]; !seen {
		if len(obs.callOrder) >= maxObservedCallIDsPerSession {
			evictCall := obs.callOrder[0]
			obs.callOrder = obs.callOrder[1:]
			evictRec := obs.callDetails[evictCall]
			delete(obs.callIDs, evictCall)
			delete(obs.callDetails, evictCall)
			obs.callEvicted = true
			if evictRec != nil {
				if isObservedMCPTool(evictRec.ToolName) {
					obs.mcpCalls = removeCallFromSlice(obs.mcpCalls, evictCall)
				}
				if evictRec.ToolName != "" && obs.byTool != nil {
					next := removeCallFromSlice(obs.byTool[evictRec.ToolName], evictCall)
					if len(next) == 0 {
						delete(obs.byTool, evictRec.ToolName)
					} else {
						obs.byTool[evictRec.ToolName] = next
					}
				}
			}
		}
		obs.callIDs[callID] = struct{}{}
		obs.callOrder = append(obs.callOrder, callID)
	}
	rec := obs.callDetails[callID]
	if rec == nil {
		rec = &observedToolCall{
			CallID:   callID,
			ToolName: ev.ToolName,
		}
		obs.callDetails[callID] = rec
		if isObservedMCPTool(ev.ToolName) {
			obs.mcpCalls = append(obs.mcpCalls, rec)
		}
		if ev.ToolName != "" {
			if obs.byTool == nil {
				obs.byTool = make(map[string][]*observedToolCall)
			}
			obs.byTool[ev.ToolName] = append(obs.byTool[ev.ToolName], rec)
		}
	}
	if ev.ToolName != "" {
		rec.ToolName = ev.ToolName
	}
	if ev.Command != "" {
		rec.Command = ev.Command
	}
	if ev.Output != "" {
		rec.Output = ev.Output
	}
	if ev.Detail != "" {
		rec.Detail = ev.Detail
	}
	if ev.DurationMs > 0 {
		rec.DurationMs = ev.DurationMs
	}
	if ev.Failed || ev.Phase == "error" {
		rec.Failed = true
	}
	if len(ev.ViewedImages) > 0 {
		rec.ViewedImages = append([]string(nil), ev.ViewedImages...)
	}
	if len(ev.SearchResults) > 0 {
		rec.SearchResults = append([]string(nil), ev.SearchResults...)
	}
	if ev.Phase == "started" || ev.Phase == "finished" || ev.Phase == "error" {
		return d.snapshotObservedSessionLocked(ev.SessionID, obs)
	}
	return "", nil
}

func inferMCPServerToolFromCommand(cmd string) string {
	cmd = strings.TrimSpace(cmd)
	if !strings.HasPrefix(cmd, "{") {
		return ""
	}
	var payload struct {
		Server string `json:"server"`
		Tool   string `json:"tool"`
	}
	if err := json.Unmarshal([]byte(cmd), &payload); err != nil {
		return ""
	}
	srv := strings.TrimSpace(payload.Server)
	tool := strings.TrimSpace(payload.Tool)
	if srv != "" && tool != "" {
		return srv + "/" + tool
	}
	return tool
}

func applyObservedCallToActivity(act *proto.RemoteToolActivity, rec *observedToolCall) {
	if act == nil || rec == nil {
		return
	}
	if act.Command == "" && rec.Command != "" {
		act.Command = rec.Command
	}
	if act.Output == "" && rec.Output != "" {
		act.Output = rec.Output
	}
	if act.Detail == "" && rec.Detail != "" {
		act.Detail = rec.Detail
	}
	if act.DurationMs == 0 && rec.DurationMs > 0 {
		act.DurationMs = rec.DurationMs
	}
	if rec.Failed {
		act.Failed = true
	}
	if len(act.ViewedImages) == 0 && len(rec.ViewedImages) > 0 {
		act.ViewedImages = append([]string(nil), rec.ViewedImages...)
	}
	if len(act.SearchResults) == 0 && len(rec.SearchResults) > 0 {
		act.SearchResults = append([]string(nil), rec.SearchResults...)
	}
	if act.ToolName == "" || act.ToolName == "execute_mcp" {
		if st := inferMCPServerToolFromCommand(rec.Command); st != "" {
			act.ToolName = st
		} else if rec.ToolName != "" && (act.ToolName == "" || rec.ToolName != "execute_mcp") {
			act.ToolName = rec.ToolName
		}
	}
	if act.Summary == "" && rec.Detail != "" {
		act.Summary = rec.Detail
	}
}

func extractURLsFromText(s string) []string {
	if !strings.Contains(s, "http://") && !strings.Contains(s, "https://") {
		return nil
	}
	var urls []string
	seen := make(map[string]struct{})
	for _, tok := range strings.Fields(s) {
		u := strings.Trim(tok, "()[]{}<>\"'`,;.")
		if !strings.HasPrefix(u, "http://") && !strings.HasPrefix(u, "https://") {
			continue
		}
		if _, ok := seen[u]; ok {
			continue
		}
		seen[u] = struct{}{}
		urls = append(urls, u)
		if len(urls) >= 12 {
			break
		}
	}
	return urls
}

func extractCommandFileToken(cmd string) string {
	cmd = strings.TrimSpace(cmd)
	if cmd == "" {
		return ""
	}
	firstLine := cmd
	if nl := strings.IndexByte(cmd, '\n'); nl >= 0 {
		firstLine = cmd[:nl]
	}
	fields := strings.Fields(firstLine)
	for _, f := range fields {
		f = strings.Trim(f, "\"'")
		if strings.Contains(f, "/") && !strings.HasPrefix(f, "http://") && !strings.HasPrefix(f, "https://") {
			return f
		}
	}
	return ""
}

func observedCallFileBase(rec *observedToolCall) string {
	if rec == nil {
		return ""
	}
	if detail := strings.TrimSpace(rec.Detail); detail != "" {
		pathPart := detail
		if idx := strings.Index(detail, " — "); idx > 0 {
			pathPart = strings.TrimSpace(detail[:idx])
		}
		if strings.Contains(pathPart, "/") {
			base := strings.ToLower(filepath.Base(pathPart))
			if len(base) >= 4 {
				return base
			}
		} else if strings.Contains(pathPart, ".") && !strings.Contains(pathPart, " ") {
			base := strings.ToLower(pathPart)
			if len(base) >= 4 {
				return base
			}
		}
	}
	if cmd := strings.TrimSpace(rec.Command); cmd != "" {
		if ft := extractCommandFileToken(cmd); ft != "" {
			base := strings.ToLower(filepath.Base(ft))
			if len(base) >= 4 {
				return base
			}
		}
	}
	return ""
}

func matchObservedCallByContent(candidates []*observedToolCall, act *proto.RemoteToolActivity, used map[string]struct{}) *observedToolCall {
	if len(candidates) == 0 || act == nil {
		return nil
	}
	haystack := strings.ToLower(strings.TrimSpace(act.Explanation + " " + act.Summary + " " + act.Action))
	if haystack == "" {
		return nil
	}
	var unused []*observedToolCall
	baseCounts := make(map[string]int)
	for _, rec := range candidates {
		if rec == nil || rec.CallID == "" {
			continue
		}
		if _, taken := used[rec.CallID]; taken {
			continue
		}
		unused = append(unused, rec)
		if base := observedCallFileBase(rec); base != "" {
			baseCounts[base]++
		}
	}
	// Pass 1: prefer full detail, explanation/action substring after " — ", prefix before " — ", or command/MCP content.
	for _, rec := range unused {
		if detail := strings.TrimSpace(rec.Detail); detail != "" {
			detailLower := strings.ToLower(detail)
			if strings.Contains(haystack, detailLower) {
				return rec
			}
			if idx := strings.Index(detail, " — "); idx > 0 {
				after := strings.ToLower(strings.TrimSpace(detail[idx+len(" — "):]))
				if len(after) >= 4 && strings.Contains(haystack, after) {
					return rec
				}
				prefix := strings.ToLower(strings.TrimSpace(detail[:idx]))
				if len(prefix) >= 4 && !strings.Contains(prefix, "/") && strings.Contains(haystack, prefix) {
					return rec
				}
			}
		}
		if cmd := strings.TrimSpace(rec.Command); cmd != "" {
			if st := inferMCPServerToolFromCommand(cmd); st != "" && strings.Contains(haystack, strings.ToLower(st)) {
				return rec
			}
			cmdLower := strings.ToLower(cmd)
			if len(cmdLower) >= 6 && strings.Contains(haystack, cmdLower) {
				return rec
			}
			firstLine := cmdLower
			if nl := strings.IndexByte(firstLine, '\n'); nl >= 0 {
				firstLine = strings.TrimSpace(firstLine[:nl])
			}
			if len(firstLine) >= 8 && strings.Contains(haystack, firstLine) {
				return rec
			}
		}
	}
	// Pass 2: fall back to basename-only matching only when a single unused candidate exists for that file.
	for _, rec := range unused {
		if base := observedCallFileBase(rec); base != "" && baseCounts[base] == 1 {
			if strings.Contains(haystack, base) {
				return rec
			}
		}
	}
	return nil
}

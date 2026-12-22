package daemon

import (
	"context"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/computeruse"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"os"
	"path/filepath"
	"strings"
	"time"
)

// AnnotateToolActivities marks PolicyBlocked = true on client:* tool calls that never arrived
// on this PC within sessions the daemon actually connected to and observed, and enriches
// executed tool activities with captured command, output, MCP description, duration, and media info.
func (d *Daemon) AnnotateToolActivities(convID string, acts []proto.RemoteToolActivity) {
	convID = strings.TrimSpace(convID)
	if len(acts) == 0 {
		return
	}
	// Enrich web search / browse activities with any embedded URLs even for unobserved sessions.
	for i := range acts {
		if len(acts[i].SearchResults) == 0 {
			combined := acts[i].Explanation + " " + acts[i].Summary + " " + acts[i].Action
			if urls := extractURLsFromText(combined); len(urls) > 0 {
				acts[i].SearchResults = urls
			}
		}
	}
	if convID == "" {
		return
	}
	d.statusMu.RLock()
	obs := d.observedSessions[convID]
	shouldLoad := obs == nil && d.shouldPersistToolHistory()
	d.statusMu.RUnlock()

	if shouldLoad {
		loaded := d.loadObservedSessionFromDisk(toolHistoryFilePath(convID))
		if loaded != nil {
			d.statusMu.Lock()
			obs = d.storeObservedSessionLocked(convID, loaded)
			d.statusMu.Unlock()
		}
	}

	d.statusMu.RLock()
	if obs == nil {
		obs = d.observedSessions[convID]
	}
	if obs == nil {
		d.statusMu.RUnlock()
		return
	}
	mcpIdx := 0
	toolIdxByName := make(map[string]int)
	usedContentCallIDs := make(map[string]struct{})
	for i := range acts {
		if acts[i].ID != "" {
			if _, ok := obs.callDetails[acts[i].ID]; ok {
				usedContentCallIDs[acts[i].ID] = struct{}{}
			}
		}
	}
	for i := range acts {
		nameLower := strings.ToLower(strings.TrimSpace(acts[i].Name))
		isMCP := acts[i].Name == "Running MCP tool" ||
			strings.Contains(nameLower, "mcp") ||
			isObservedMCPTool(acts[i].ToolName)
		var rec *observedToolCall
		if acts[i].ID != "" {
			rec = obs.callDetails[acts[i].ID]
		}
		// Prefer content-based matching before positional fallback so out-of-order MCP/tool calls bind accurately.
		if rec == nil && isMCP && len(obs.mcpCalls) > 0 {
			if matched := matchObservedCallByContent(obs.mcpCalls, &acts[i], usedContentCallIDs); matched != nil {
				rec = matched
				if matched.CallID != "" {
					usedContentCallIDs[matched.CallID] = struct{}{}
				}
			}
		}
		if rec == nil && acts[i].ToolName != "" {
			if matched := matchObservedCallByContent(obs.byTool[acts[i].ToolName], &acts[i], usedContentCallIDs); matched != nil {
				rec = matched
				if matched.CallID != "" {
					usedContentCallIDs[matched.CallID] = struct{}{}
				}
			}
		}
		if rec == nil && (acts[i].ID == "" || (isMCP && !acts[i].IsClientTool() && !acts[i].PolicyBlocked)) {
			if isMCP {
				for mcpIdx < len(obs.mcpCalls) {
					cand := obs.mcpCalls[mcpIdx]
					mcpIdx++
					if cand == nil {
						continue
					}
					if cand.CallID != "" {
						if _, taken := usedContentCallIDs[cand.CallID]; taken {
							continue
						}
					}
					rec = cand
					break
				}
			}
			if rec == nil && acts[i].ID == "" && acts[i].ToolName != "" {
				list := obs.byTool[acts[i].ToolName]
				idx := toolIdxByName[acts[i].ToolName]
				for idx < len(list) {
					cand := list[idx]
					idx++
					if cand == nil {
						continue
					}
					if cand.CallID != "" {
						if _, taken := usedContentCallIDs[cand.CallID]; taken {
							continue
						}
					}
					rec = cand
					break
				}
				toolIdxByName[acts[i].ToolName] = idx
			}
			if rec != nil && rec.CallID != "" {
				usedContentCallIDs[rec.CallID] = struct{}{}
			}
		}
		if rec != nil {
			applyObservedCallToActivity(&acts[i], rec)
			acts[i].PolicyBlocked = false
			continue
		}
		if acts[i].DurationMs > 0 || acts[i].Output != "" || len(acts[i].ViewedImages) > 0 {
			acts[i].PolicyBlocked = false
			continue
		}
		if obs.fromDisk || obs.callEvicted || !acts[i].IsClientTool() || acts[i].ID == "" {
			continue
		}
		if _, received := obs.callIDs[acts[i].ID]; !received {
			acts[i].PolicyBlocked = true
		}
	}
	d.statusMu.RUnlock()
}

func (d *Daemon) recordToolEvent(ev robin.ToolExecEvent) {
	d.recordToolEventForSession(ev, 0)
}

func (d *Daemon) recordToolEventForSession(ev robin.ToolExecEvent, sessionGen uint64) {
	if ev.TimestampUnix == 0 {
		ev.TimestampUnix = time.Now().Unix()
	}

	if sid := strings.TrimSpace(ev.SessionID); sid != "" {
		switch ev.Phase {
		case "started":
			d.sessionMu.Lock()
			if entry := d.activeSessions[sid]; entry != nil && (sessionGen == 0 || entry.id == sessionGen) {
				entry.isIdle = false
				entry.turnActive = true
			}
			d.sessionMu.Unlock()
		case "turn_completed", "session_ended":
			d.ComputerUse().EndTurn(sid)
			d.sessionMu.Lock()
			if entry := d.activeSessions[sid]; entry != nil && (sessionGen == 0 || entry.id == sessionGen) {
				entry.turnActive = false
				entry.inToolCall = false
			}
			d.sessionMu.Unlock()
		}
	}

	var saveFP string
	var saveGen uint64
	var saveRecords []*observedToolCall

	d.statusMu.Lock()
	switch ev.Phase {
	case "session_connected", "started", "finished", "error", "turn_completed":
		saveFP, saveRecords = d.recordObservedSessionLocked(ev)
		if saveFP != "" && len(saveRecords) > 0 {
			saveGen = nextSnapshotGen(saveFP)
		}
	}
	switch ev.Phase {
	case "started":
		d.currentTool = ev.ToolName
		if ev.Detail != "" {
			d.currentToolArgs = ev.Detail
		} else {
			d.currentToolArgs = ev.ArgsBrief
		}
	case "finished", "error", "session_ended", "turn_completed":
		if ev.Phase == "session_ended" || ev.Phase == "turn_completed" || d.currentTool == ev.ToolName {
			d.currentTool = ""
			d.currentToolArgs = ""
		}
	}
	// Store lightweight events in recent history (strip large Output blobs so status snapshots stay small).
	if ev.Phase != "status_changed" && ev.ToolName != "remote_session" {
		slim := ev
		slim.Output = ""
		d.recentEvents = append(d.recentEvents, slim)
		if len(d.recentEvents) > maxRecentToolEvents {
			d.recentEvents = d.recentEvents[len(d.recentEvents)-maxRecentToolEvents:]
		}
	}
	for ch := range d.subscribers {
		select {
		case ch <- ev:
		default:
		}
	}
	d.statusMu.Unlock()

	if saveFP != "" && len(saveRecords) > 0 {
		go writeObservedSessionSnapshotGen(saveFP, saveGen, saveRecords)
	}
}

func (d *Daemon) notifyStatusChanged(toolName string) {
	d.recordToolEvent(robin.ToolExecEvent{
		ToolName:      toolName,
		Phase:         "status_changed",
		TimestampUnix: time.Now().Unix(),
	})
}

func (d *Daemon) notifyConversationUpdated(convID string) {
	d.recordToolEvent(robin.ToolExecEvent{
		SessionID:     convID,
		ToolName:      "conversations_updated",
		Phase:         "status_changed",
		TimestampUnix: time.Now().Unix(),
	})
}

func (d *Daemon) markSynced() {
	d.statusMu.Lock()
	d.lastSyncUnix = time.Now().Unix()
	d.statusMu.Unlock()
}

func (d *Daemon) cancelAllSessions() {
	d.sessionMu.Lock()
	for rk, entry := range d.activeSessions {
		if entry != nil {
			entry.stopHintWatchdogLocked()
			if entry.cancel != nil {
				entry.cancel()
			}
		}
		delete(d.activeSessions, rk)
	}
	d.sessionMu.Unlock()

	d.statusMu.Lock()
	d.currentTool = ""
	d.currentToolArgs = ""
	d.statusMu.Unlock()
}

// SetRemoteEnabled toggles whether this PC accepts remote control and immediately syncs the change to the server.
func (d *Daemon) SetRemoteEnabled(ctx context.Context, enabled bool) error {
	d.cfgMu.RLock()
	prevEnabled := d.cfg.IsRemoteEnabled()
	d.cfgMu.RUnlock()

	if enabled {
		if _, err := d.doRegisterDevice(ctx); err != nil {
			return fmt.Errorf("device registration failed: %w", err)
		}
		d.cfgMu.Lock()
		d.cfg.SetRemoteEnabled(true)
		saveErr := d.cfg.Save()
		if saveErr != nil {
			d.cfg.SetRemoteEnabled(prevEnabled)
			d.cfgMu.Unlock()
			return fmt.Errorf("failed to save config: %w", saveErr)
		}
		d.cfgMu.Unlock()

		_ = d.doReportPresence(ctx)
		d.markSynced()
		fmt.Printf("[daemon] Remote control enabled and device registered\n")
	} else {
		if err := d.doUnregisterDevice(ctx); err != nil {
			return fmt.Errorf("device unregistration failed: %w", err)
		}
		d.cfgMu.Lock()
		d.cfg.SetRemoteEnabled(false)
		saveErr := d.cfg.Save()
		if saveErr != nil {
			d.cfg.SetRemoteEnabled(prevEnabled)
			d.cfgMu.Unlock()
			return fmt.Errorf("failed to save config: %w", saveErr)
		}
		d.cfgMu.Unlock()

		d.cancelAllSessions()
		d.markSynced()
		fmt.Printf("[daemon] Remote control disabled and device unregistered\n")
	}
	d.notifyStatusChanged("remote_toggle")
	return nil
}

// ComputerUse returns the guard controlling computer use actions.
func (d *Daemon) ComputerUse() *computeruse.Guard {
	if d.executor == nil {
		return nil
	}
	return d.executor.ComputerUse()
}

// UpdateComputerUse saves computer use settings and immediately notifies the server when enabled changes.
func (d *Daemon) UpdateComputerUse(ctx context.Context, patch computeruse.SettingsPatch) error {
	before := d.cfg.GetComputerUse().Enabled
	if err := d.executor.ComputerUse().UpdateSettings(patch); err != nil {
		return err
	}
	if set := d.cfg.GetComputerUse(); !set.Enabled || !set.Chrome {
		d.chrome.Close()
	} else if patch.Chrome != nil && d.chrome.Need() == "" {
		go d.chrome.Prepare()
	}
	if d.cfg.GetComputerUse().Enabled == before || !d.cfg.IsRemoteEnabled() {
		return nil
	}
	// Settings are already saved and enforced by the guard, so leave registration failures to periodic sync.
	if _, err := d.doRegisterDevice(ctx); err != nil {
		fmt.Printf("[daemon] RegisterDevice warning after computer use change: %v\n", err)
		return nil
	}
	d.markSynced()
	d.notifyStatusChanged("computer_use")
	return nil
}

// SyncRegistration immediately re-registers the current settings (allowed folders, tools, MCP) with the server.
func (d *Daemon) SyncRegistration(ctx context.Context) error {
	d.cfgMu.RLock()
	enabled := d.cfg.IsRemoteEnabled()
	d.cfgMu.RUnlock()
	if !enabled {
		return fmt.Errorf("remote control is disabled; enable remote connection first")
	}
	if _, err := d.doRegisterDevice(ctx); err != nil {
		return fmt.Errorf("RegisterDevice failed: %w", err)
	}
	_ = d.doReportPresence(ctx)
	d.markSynced()
	d.notifyStatusChanged("register_sync")
	return nil
}

func normalizeFolderPath(raw string) (string, error) {
	p := strings.TrimSpace(raw)
	if p == "" {
		return "", fmt.Errorf("folder path is empty")
	}
	if p == "~" || strings.HasPrefix(p, "~/") {
		if home, err := os.UserHomeDir(); err == nil {
			if p == "~" {
				p = home
			} else {
				p = filepath.Join(home, p[2:])
			}
		}
	}
	abs, err := filepath.Abs(p)
	if err != nil {
		return "", fmt.Errorf("invalid folder path: %w", err)
	}
	return filepath.Clean(abs), nil
}

// AddConnectedFolder adds and saves an allowed remote folder, syncing immediately to the server if remote control is enabled.
func (d *Daemon) AddConnectedFolder(ctx context.Context, dir string) error {
	clean, err := normalizeFolderPath(dir)
	if err != nil {
		return err
	}
	st, err := os.Stat(clean)
	if err != nil {
		return fmt.Errorf("folder not found (%s): %w", clean, err)
	}
	if !st.IsDir() {
		return fmt.Errorf("not a directory: %s", clean)
	}

	d.cfgMu.Lock()
	d.cfg.AddConnectedFolder(clean)
	enabled := d.cfg.IsRemoteEnabled()
	saveErr := d.cfg.Save()
	d.cfgMu.Unlock()
	if saveErr != nil {
		return fmt.Errorf("failed to save config: %w", saveErr)
	}

	if enabled {
		if _, err := d.robinCli.RegisterDevice(ctx); err != nil {
			fmt.Printf("[daemon] RegisterDevice warning after adding folder: %v\n", err)
		} else {
			d.markSynced()
		}
	}
	d.notifyStatusChanged("folders_changed")
	return nil
}

// RemoveConnectedFolder removes and saves an allowed remote folder, syncing immediately to the server if remote control is enabled.
func (d *Daemon) RemoveConnectedFolder(ctx context.Context, dir string) error {
	clean, err := normalizeFolderPath(dir)
	if err != nil {
		return err
	}

	d.cfgMu.Lock()
	removed := d.cfg.RemoveConnectedFolder(clean, dir)
	if !removed {
		d.cfgMu.Unlock()
		return fmt.Errorf("folder not in list: %s", clean)
	}
	enabled := d.cfg.IsRemoteEnabled()
	saveErr := d.cfg.Save()
	d.cfgMu.Unlock()
	if saveErr != nil {
		return fmt.Errorf("failed to save config: %w", saveErr)
	}

	if enabled {
		if _, err := d.robinCli.RegisterDevice(ctx); err != nil {
			fmt.Printf("[daemon] RegisterDevice warning after removing folder: %v\n", err)
		} else {
			d.markSynced()
		}
	}
	d.notifyStatusChanged("folders_changed")
	return nil
}

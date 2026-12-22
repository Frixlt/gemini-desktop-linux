package daemon

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/localapi"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"time"
)

const (
	maxRecentToolEvents           = 30
	maxObservedSessions           = 64
	maxObservedCallIDsPerSession  = 1024
	maxToolHistoryFilesPerProfile = 200
)

type observedToolCall struct {
	CallID        string   `json:"call_id,omitempty"`
	ToolName      string   `json:"tool_name,omitempty"`
	Command       string   `json:"command,omitempty"`
	Output        string   `json:"output,omitempty"`
	Detail        string   `json:"detail,omitempty"`
	DurationMs    int64    `json:"duration_ms,omitempty"`
	Failed        bool     `json:"failed,omitempty"`
	ViewedImages  []string `json:"viewed_images,omitempty"`
	SearchResults []string `json:"search_results,omitempty"`
}

type observedSession struct {
	callIDs     map[string]struct{}
	callOrder   []string
	callDetails map[string]*observedToolCall
	mcpCalls    []*observedToolCall
	byTool      map[string][]*observedToolCall
	fromDisk    bool
	callEvicted bool
}

func sanitizeToolHistoryToken(s string) string {
	return strings.Map(func(r rune) rune {
		if (r >= 'a' && r <= 'z') || (r >= 'A' && r <= 'Z') || (r >= '0' && r <= '9') || r == '_' || r == '-' {
			return r
		}
		return '_'
	}, s)
}

func toolHistoryDir() string {
	base := strings.TrimSpace(os.Getenv("XDG_CACHE_HOME"))
	if base == "" {
		var err error
		base, err = os.UserCacheDir()
		if err != nil || base == "" {
			return ""
		}
	}
	profile := strings.TrimSpace(config.ActiveProfile())
	if profile == "" {
		profile = "default"
	}
	safeProfile := sanitizeToolHistoryToken(profile)
	if safeProfile == "" {
		safeProfile = "default"
	}
	return filepath.Join(base, "gemini-remote", "tool_history", safeProfile)
}

func toolHistoryFilePath(convID string) string {
	convID = strings.TrimSpace(convID)
	if convID == "" {
		return ""
	}
	dir := toolHistoryDir()
	if dir == "" {
		return ""
	}
	safe := sanitizeToolHistoryToken(convID)
	if safe == "" {
		return ""
	}
	return filepath.Join(dir, safe+".json")
}

func (d *Daemon) shouldPersistToolHistory() bool {
	if d.cfg == nil {
		return false
	}
	if strings.HasPrefix(d.cfg.DeviceID, "DEV-") && os.Getenv("XDG_CACHE_HOME") == "" {
		return false
	}
	return true
}

func writeFileAtomic(fp string, data []byte) error {
	dir := filepath.Dir(fp)
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return err
	}
	f, err := os.CreateTemp(dir, ".tool_history.*.tmp")
	if err != nil {
		return err
	}
	tmpPath := f.Name()
	cleanup := true
	defer func() {
		if cleanup {
			_ = os.Remove(tmpPath)
		}
	}()
	if _, err := f.Write(data); err != nil {
		_ = f.Close()
		return err
	}
	if err := f.Sync(); err != nil {
		_ = f.Close()
		return err
	}
	if err := f.Close(); err != nil {
		return err
	}
	if err := os.Rename(tmpPath, fp); err != nil {
		return err
	}
	cleanup = false
	return nil
}

func pruneToolHistoryDir(dir string, maxFiles int) {
	if dir == "" || maxFiles <= 0 {
		return
	}
	entries, err := os.ReadDir(dir)
	if err != nil {
		return
	}
	type histFile struct {
		name    string
		modTime time.Time
	}
	var files []histFile
	for _, e := range entries {
		if e.IsDir() || !strings.HasSuffix(e.Name(), ".json") {
			continue
		}
		info, err := e.Info()
		if err != nil {
			continue
		}
		files = append(files, histFile{name: e.Name(), modTime: info.ModTime()})
	}
	if len(files) <= maxFiles {
		return
	}
	sort.Slice(files, func(i, j int) bool {
		if !files[i].modTime.Equal(files[j].modTime) {
			return files[i].modTime.Before(files[j].modTime)
		}
		return files[i].name < files[j].name
	})
	toRemove := len(files) - maxFiles
	for i := 0; i < toRemove; i++ {
		_ = os.Remove(filepath.Join(dir, files[i].name))
	}
}

func (d *Daemon) snapshotObservedSessionLocked(sessionID string, obs *observedSession) (string, []*observedToolCall) {
	if !d.shouldPersistToolHistory() || obs == nil || len(obs.callOrder) == 0 {
		return "", nil
	}
	fp := toolHistoryFilePath(sessionID)
	if fp == "" {
		return "", nil
	}
	records := make([]*observedToolCall, 0, len(obs.callOrder))
	for _, cid := range obs.callOrder {
		if rec := obs.callDetails[cid]; rec != nil {
			cp := *rec
			if len(rec.ViewedImages) > 0 {
				cp.ViewedImages = append([]string(nil), rec.ViewedImages...)
			}
			if len(rec.SearchResults) > 0 {
				cp.SearchResults = append([]string(nil), rec.SearchResults...)
			}
			records = append(records, &cp)
		}
	}
	if len(records) == 0 {
		return "", nil
	}
	return fp, records
}

type snapshotWriteQueue struct {
	mu         sync.Mutex
	writtenGen uint64
	latestGen  uint64
}

var (
	snapshotWritersMu sync.Mutex
	snapshotWriters   = make(map[string]*snapshotWriteQueue)
)

func getSnapshotWriteQueue(fp string) *snapshotWriteQueue {
	snapshotWritersMu.Lock()
	defer snapshotWritersMu.Unlock()
	q := snapshotWriters[fp]
	if q == nil {
		q = &snapshotWriteQueue{}
		snapshotWriters[fp] = q
	}
	return q
}

func nextSnapshotGen(fp string) uint64 {
	snapshotWritersMu.Lock()
	defer snapshotWritersMu.Unlock()
	q := snapshotWriters[fp]
	if q == nil {
		q = &snapshotWriteQueue{}
		snapshotWriters[fp] = q
	}
	q.latestGen++
	return q.latestGen
}

func writeObservedSessionSnapshot(fp string, records []*observedToolCall) {
	writeObservedSessionSnapshotGen(fp, nextSnapshotGen(fp), records)
}

func writeObservedSessionSnapshotGen(fp string, gen uint64, records []*observedToolCall) {
	if fp == "" || len(records) == 0 {
		return
	}
	data, err := json.Marshal(records)
	if err != nil {
		return
	}
	q := getSnapshotWriteQueue(fp)
	q.mu.Lock()
	if gen < q.writtenGen {
		q.mu.Unlock()
		return
	}
	err = writeFileAtomic(fp, data)
	if gen > q.writtenGen {
		q.writtenGen = gen
	}
	q.mu.Unlock()
	if err != nil {
		return
	}
	pruneToolHistoryDir(filepath.Dir(fp), maxToolHistoryFilesPerProfile)
}

func isObservedMCPTool(toolName string) bool {
	t := strings.TrimSpace(toolName)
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
	if idx := strings.Index(t, "/"); idx > 0 && idx+1 < len(t) && !strings.HasPrefix(t, "/") {
		return true
	}
	return false
}

func syntheticCallID(ev robin.ToolExecEvent) string {
	h := sha256.New()
	_, _ = h.Write([]byte(strings.TrimSpace(ev.SessionID)))
	_, _ = h.Write([]byte{0})
	_, _ = h.Write([]byte(strings.TrimSpace(ev.ToolName)))
	_, _ = h.Write([]byte{0})
	if ev.Command != "" {
		_, _ = h.Write([]byte(ev.Command))
	} else {
		_, _ = h.Write([]byte(ev.Detail))
	}
	sum := hex.EncodeToString(h.Sum(nil))[:12]
	name := sanitizeToolHistoryToken(ev.ToolName)
	if name == "" {
		name = "tool"
	}
	return fmt.Sprintf("syn:%s:%s", name, sum)
}

func (d *Daemon) loadObservedSessionFromDisk(fp string) *observedSession {
	if fp == "" {
		return nil
	}
	data, err := os.ReadFile(fp)
	if err != nil || len(data) == 0 {
		return nil
	}
	var records []*observedToolCall
	if err := json.Unmarshal(data, &records); err != nil || len(records) == 0 {
		return nil
	}
	obs := &observedSession{
		callIDs:     make(map[string]struct{}, len(records)),
		callDetails: make(map[string]*observedToolCall, len(records)),
		byTool:      make(map[string][]*observedToolCall),
		fromDisk:    true,
	}
	for _, rec := range records {
		if rec == nil || rec.CallID == "" {
			continue
		}
		obs.callIDs[rec.CallID] = struct{}{}
		obs.callOrder = append(obs.callOrder, rec.CallID)
		obs.callDetails[rec.CallID] = rec
		if isObservedMCPTool(rec.ToolName) {
			obs.mcpCalls = append(obs.mcpCalls, rec)
		}
		if rec.ToolName != "" {
			obs.byTool[rec.ToolName] = append(obs.byTool[rec.ToolName], rec)
		}
	}
	return obs
}

func (d *Daemon) storeObservedSessionLocked(sessionID string, obs *observedSession) *observedSession {
	if d.observedSessions == nil {
		d.observedSessions = make(map[string]*observedSession)
	}
	if existing := d.observedSessions[sessionID]; existing != nil {
		return existing
	}
	if len(d.observedSessionOrder) >= maxObservedSessions {
		evict := d.observedSessionOrder[0]
		d.observedSessionOrder = d.observedSessionOrder[1:]
		delete(d.observedSessions, evict)
	}
	d.observedSessions[sessionID] = obs
	d.observedSessionOrder = append(d.observedSessionOrder, sessionID)
	return obs
}

// RemoteStatus returns a live status snapshot of this PC's remote control daemon.
func (d *Daemon) RemoteStatus() localapi.RemoteStatusSnapshot {
	d.sessionMu.Lock()
	sessions := make([]string, 0, len(d.activeSessions))
	var runningSessions []string
	for rk, entry := range d.activeSessions {
		sessions = append(sessions, rk)
		if entry != nil && !entry.isIdle && (entry.inToolCall || entry.turnActive) {
			runningSessions = append(runningSessions, rk)
		}
	}
	d.sessionMu.Unlock()
	sort.Strings(sessions)
	sort.Strings(runningSessions)

	d.statusMu.RLock()
	curTool := d.currentTool
	curArgs := d.currentToolArgs
	lastSync := d.lastSyncUnix
	events := make([]robin.ToolExecEvent, len(d.recentEvents))
	copy(events, d.recentEvents)
	d.statusMu.RUnlock()

	enabled := d.cfg.IsRemoteEnabled()
	folders := d.cfg.CloneConnectedFolders()
	cfgMCPs := d.cfg.CloneMCPServers()
	mcps := make([]localapi.RemoteMCPServerStatus, 0, len(cfgMCPs))
	for _, m := range cfgMCPs {
		mcps = append(mcps, localapi.RemoteMCPServerStatus{
			ServerID:    m.ServerID,
			DisplayName: m.DisplayName,
			Enabled:     m.Enabled,
		})
	}

	punctualConnected := false
	if d.watcher != nil {
		punctualConnected = d.watcher.IsConnected()
	}
	toolCount := 0
	if d.robinCli != nil {
		toolCount = d.robinCli.ToolCount()
	}

	return localapi.RemoteStatusSnapshot{
		DeviceID:          d.cfg.DeviceID,
		DeviceName:        d.cfg.DeviceName,
		RemoteEnabled:     enabled,
		PunctualConnected: punctualConnected,
		ActiveSessions:    sessions,
		RunningSessions:   runningSessions,
		CurrentTool:       curTool,
		CurrentToolArgs:   curArgs,
		ToolCount:         toolCount,
		ConnectedFolders:  folders,
		MCPServers:        mcps,
		RecentEvents:      events,
		LastSyncUnix:      lastSync,
		ComputerUse:       d.ComputerUse().State(),
	}
}

// SubscribeRemoteEvents subscribes to remote tool execution and connection state change events.
func (d *Daemon) SubscribeRemoteEvents() (<-chan robin.ToolExecEvent, func()) {
	ch := make(chan robin.ToolExecEvent, 32)
	d.statusMu.Lock()
	if d.subscribers == nil {
		d.subscribers = make(map[chan robin.ToolExecEvent]struct{})
	}
	d.subscribers[ch] = struct{}{}
	d.statusMu.Unlock()

	unsub := func() {
		d.statusMu.Lock()
		delete(d.subscribers, ch)
		d.statusMu.Unlock()
	}
	return ch, unsub
}

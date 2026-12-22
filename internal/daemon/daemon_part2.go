package daemon

import (
	"context"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"github.com/sam/gemini-remote-linux/internal/tools"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"time"
)

// EnsureProactiveSession proactively opens an ExecuteRemoteTools stream for a conversation
// targeting this local device without waiting for a Punctual WakeUp.
func (d *Daemon) EnsureProactiveSession(routingKey string) bool {
	routingKey = strings.TrimSpace(routingKey)
	if routingKey == "" {
		return false
	}
	d.cfgMu.RLock()
	remoteEnabled := d.cfg.IsRemoteEnabled()
	d.cfgMu.RUnlock()
	if !remoteEnabled {
		return false
	}
	parentCtx := d.getServeCtx()
	if parentCtx.Err() != nil {
		return false
	}

	d.sessionMu.Lock()
	if prev, exists := d.activeSessions[routingKey]; exists && prev != nil {
		// Reuse an already active session if present, and arm the stale-stream recovery watchdog if it is idle.
		if prev.isIdle && !prev.inToolCall {
			d.armIdleHintWatchdogLocked(routingKey, prev)
		}
		d.sessionMu.Unlock()
		return true
	}
	seq := d.sessionSeq.Add(1)
	sessionCtx, cancel := context.WithCancel(parentCtx)
	entry := &sessionEntry{
		id:        seq,
		cancel:    cancel,
		refreshCh: make(chan struct{}, 1),
		startedAt: time.Now(),
		proactive: true,
	}
	d.activeSessions[routingKey] = entry
	d.sessionMu.Unlock()

	go func() {
		defer d.releaseSession(routingKey, entry.id)
		fmt.Printf("[daemon] Starting proactive local session (routing_key=%s, seq=%d)\n", routingKey, entry.id)
		d.runSessionLoop(parentCtx, sessionCtx, routingKey, entry, "", true)
	}()
	return true
}

func (d *Daemon) runSessionLoop(parentCtx, sessionCtx context.Context, routingKey string, entry *sessionEntry, initialToken string, proactive bool) {
	hooks := robin.SessionHooks{
		Proactive: proactive,
		OnToolCallStart: func() {
			d.sessionMu.Lock()
			if !entry.hadToolCall {
				// Clear any pending WakeUp from the same turn queued during the initial handshake, since the first tool call has already started.
				entry.pendingWakeUp = false
				entry.pendingToken = ""
			}
			entry.activitySeq++
			entry.hadToolCall = true
			entry.inToolCall = true
			entry.turnActive = true
			entry.isIdle = false
			entry.idleSince = time.Time{}
			entry.stopHintWatchdogLocked()
			d.sessionMu.Unlock()
		},
		OnToolCallEnd: func() {
			d.sessionMu.Lock()
			entry.inToolCall = false
			d.sessionMu.Unlock()
		},
		OnIdle: func(idle bool) {
			d.sessionMu.Lock()
			entry.isIdle = idle
			if idle {
				entry.turnActive = false
				entry.idleSince = time.Now()
			} else {
				entry.idleSince = time.Time{}
				entry.stopHintWatchdogLocked()
			}
			d.sessionMu.Unlock()
		},
		OnToolEvent: func(ev robin.ToolExecEvent) {
			if ev.ChildConversationID != "" && ev.SessionID != "" && ev.ChildConversationID != ev.SessionID {
				d.cfgMu.RLock()
				apiSrv := d.apiSrv
				d.cfgMu.RUnlock()
				if apiSrv != nil {
					apiSrv.RecordSubagentParent(ev.ChildConversationID, ev.SessionID)
				}
			}
			d.recordToolEventForSession(ev, entry.id)
		},
		RefreshCh: entry.refreshCh,
	}

	currentToken := initialToken
	for {
		scopedCtx := tools.WithTaskScope(sessionCtx, config.ActiveProfile(), routingKey)
		err := d.runSession(scopedCtx, routingKey, currentToken, hooks)
		d.sessionMu.Lock()
		hadToolCall := entry.hadToolCall
		resumePending := entry.pendingWakeUp && parentCtx.Err() == nil && sessionCtx.Err() == nil
		nextToken := entry.pendingToken
		if resumePending {
			entry.pendingWakeUp = false
			entry.pendingToken = ""
			entry.startedAt = time.Now()
			if nextToken != "" {
				entry.routingToken = nextToken
			}
		}
		d.sessionMu.Unlock()

		if err != nil {
			if currentToken == "" && !hadToolCall {
				fmt.Printf("[daemon] Conversation hint session ended (routing_key=%s): %v\n", routingKey, err)
			} else {
				fmt.Printf("[daemon] Remote tool session error (routing_key=%s): %v\n", routingKey, err)
			}
		}
		if !resumePending {
			if hadToolCall {
				// To avoid spamming desktop notifications on every tool call during compilation or multi-step tasks,
				// per-tool notifications are sent only when explicitly opted in via GEMINI_NOTIFY_REMOTE_TOOLS=1.
				if os.Getenv("GEMINI_NOTIFY_REMOTE_TOOLS") == "1" {
					if err != nil {
						notifyDesktop(
							localizeDaemonText(d.cfg, "Gemini Remote Task Error", "Gemini: ошибка удалённой задачи", "Gemini Remote Task Error"),
							localizeDaemonText(d.cfg, "An error occurred while executing a remote tool.", "Произошла ошибка при выполнении удалённого инструмента.", "An error occurred while executing a remote tool."),
						)
					} else {
						notifyDesktop(
							localizeDaemonText(d.cfg, "Gemini Remote Task Completed", "Gemini: удалённая задача завершена", "Gemini Remote Task Completed"),
							localizeDaemonText(d.cfg, "Remote tool execution completed.", "Выполнение удалённого инструмента завершено.", "Remote tool execution completed."),
						)
					}
				}
				d.notifyStatusChanged("conversations_updated")
			}
			return
		}
		fmt.Printf("[daemon] Resuming pending follow-up WakeUp (routing_key=%s, seq=%d)\n", routingKey, entry.id)
		currentToken = nextToken
	}
}

func localizeDaemonText(cfg *config.Config, ko, ru, en string) string {
	loc := ""
	if cfg != nil {
		loc = strings.TrimSpace(cfg.Locale)
	}
	if loc == "" {
		for _, k := range []string{"LC_ALL", "LC_MESSAGES", "LANG"} {
			if v := strings.TrimSpace(os.Getenv(k)); v != "" && !strings.EqualFold(v, "C") && !strings.EqualFold(v, "POSIX") {
				loc = v
				break
			}
		}
	}
	lower := strings.ToLower(loc)
	switch {
	case strings.HasPrefix(lower, "ru"):
		return ru
	case strings.HasPrefix(lower, "ko"):
		return ko
	default:
		return en
	}
}

// notifyDesktop displays an asynchronous desktop notification on Linux environments with notify-send installed.
func notifyDesktop(title, body string) {
	if os.Getenv("GEMINI_DISABLE_NOTIFICATIONS") == "1" {
		return
	}
	bin, err := exec.LookPath("notify-send")
	if err != nil {
		return
	}
	go func() {
		ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
		defer cancel()
		_ = exec.CommandContext(ctx, bin, "--app-name=Gemini", title, body).Run()
	}()
}

const (
	defaultHintRecoveryDelay    = 2 * time.Second
	defaultHintRecoveryMinIdle  = 5 * time.Second
	defaultHintRecoveryCooldown = 30 * time.Second
)

func (d *Daemon) getHintRecoveryDelay() time.Duration {
	if d.hintRecoveryDelay > 0 {
		return d.hintRecoveryDelay
	}
	return defaultHintRecoveryDelay
}

func (d *Daemon) getHintRecoveryMinIdle() time.Duration {
	if d.hintRecoveryMinIdle > 0 {
		return d.hintRecoveryMinIdle
	}
	return defaultHintRecoveryMinIdle
}

func (d *Daemon) getHintRecoveryCooldown() time.Duration {
	if d.hintRecoveryCooldown > 0 {
		return d.hintRecoveryCooldown
	}
	return defaultHintRecoveryCooldown
}

// armIdleHintWatchdogLocked requests a stream refresh when a ClientSync conversation hint arrives on an idle session
// and no tool call follows within a short grace period, treating the stream as stale.
func (d *Daemon) armIdleHintWatchdogLocked(routingKey string, entry *sessionEntry) {
	if entry == nil || !entry.isIdle || entry.inToolCall || entry.refreshCh == nil {
		return
	}
	if entry.hintWatchdogActive {
		return
	}
	now := time.Now()
	if !entry.idleSince.IsZero() && now.Sub(entry.idleSince) < d.getHintRecoveryMinIdle() {
		return
	}
	if !entry.lastHintRecoveryAt.IsZero() && now.Sub(entry.lastHintRecoveryAt) < d.getHintRecoveryCooldown() {
		return
	}

	delay := d.getHintRecoveryDelay()
	snapshotSeq := entry.activitySeq
	entryID := entry.id
	entry.hintWatchdogActive = true
	entry.hintWatchdogTimer = time.AfterFunc(delay, func() {
		d.sessionMu.Lock()
		cur, exists := d.activeSessions[routingKey]
		if !exists || cur == nil || cur.id != entryID {
			d.sessionMu.Unlock()
			return
		}
		cur.hintWatchdogActive = false
		cur.hintWatchdogTimer = nil
		if !cur.isIdle || cur.inToolCall || cur.activitySeq != snapshotSeq {
			d.sessionMu.Unlock()
			return
		}
		cur.lastHintRecoveryAt = time.Now()
		refreshCh := cur.refreshCh
		d.sessionMu.Unlock()

		fmt.Printf("[daemon] No response %v after ClientSync hint on idle stream -> requesting stream refresh (routing_key=%s, seq=%d)\n", delay, routingKey, entryID)
		select {
		case refreshCh <- struct{}{}:
		default:
		}
	})
}

func (d *Daemon) tryStartSessionFromHint(parent context.Context, routingKey string) (context.Context, *sessionEntry, bool) {
	d.sessionMu.Lock()
	defer d.sessionMu.Unlock()
	if prev, exists := d.activeSessions[routingKey]; exists && prev != nil {
		d.armIdleHintWatchdogLocked(routingKey, prev)
		return nil, nil, false
	}
	now := time.Now()
	if len(d.lastHintProbe) > 64 {
		for k, ts := range d.lastHintProbe {
			if now.Sub(ts) > time.Minute {
				delete(d.lastHintProbe, k)
			}
		}
	}
	if last, ok := d.lastHintProbe[routingKey]; ok && now.Sub(last) < 3*time.Second {
		return nil, nil, false
	}
	d.lastHintProbe[routingKey] = now
	seq := d.sessionSeq.Add(1)
	sessionCtx, cancel := context.WithCancel(parent)
	entry := &sessionEntry{
		id:        seq,
		cancel:    cancel,
		refreshCh: make(chan struct{}, 1),
		startedAt: time.Now(),
	}
	d.activeSessions[routingKey] = entry
	return sessionCtx, entry, true
}

func (d *Daemon) acquireWakeUpSession(parent context.Context, routingKey, routingToken string) (context.Context, *sessionEntry, bool) {
	d.sessionMu.Lock()
	defer d.sessionMu.Unlock()
	if prev, exists := d.activeSessions[routingKey]; exists && prev != nil {
		// Replace the existing session only if it is idle between turns or a tokenless session with no response for 15+ seconds.
		// Overwriting a session during its initial handshake or active tool execution drops the first-turn tool call sent on the first stream.
		shouldReplace := prev.isIdle || (!prev.inToolCall && !prev.hadToolCall && prev.routingToken == "" && routingToken != "" && time.Since(prev.startedAt) >= 15*time.Second)
		if !shouldReplace {
			prev.pendingWakeUp = true
			if routingToken != "" {
				prev.pendingToken = routingToken
			}
			fmt.Printf("[daemon] Protecting active/handshake session -> deferring follow-up WakeUp (routing_key=%s, seq=%d, idle=%v)\n", routingKey, prev.id, prev.isIdle)
			return nil, nil, false
		}
		fmt.Printf("[daemon] Replacing idle stream -> starting new WakeUp session (routing_key=%s, prev_seq=%d)\n", routingKey, prev.id)
		prev.stopHintWatchdogLocked()
		prev.cancel()
	}
	seq := d.sessionSeq.Add(1)
	sessionCtx, cancel := context.WithCancel(parent)
	entry := &sessionEntry{
		id:           seq,
		cancel:       cancel,
		refreshCh:    make(chan struct{}, 1),
		startedAt:    time.Now(),
		routingToken: routingToken,
	}
	d.activeSessions[routingKey] = entry
	return sessionCtx, entry, true
}

func (d *Daemon) releaseSession(routingKey string, seq uint64) {
	released := false
	d.sessionMu.Lock()
	if cur, exists := d.activeSessions[routingKey]; exists && cur.id == seq {
		cur.stopHintWatchdogLocked()
		cur.cancel()
		delete(d.activeSessions, routingKey)
		released = true
	}
	d.sessionMu.Unlock()
	if released {
		d.recordToolEventForSession(robin.ToolExecEvent{
			SessionID:     routingKey,
			ToolName:      "remote_session",
			Phase:         "session_ended",
			TimestampUnix: time.Now().Unix(),
		}, seq)
	}
}

// escapeSystemdQuotedValue safely escapes backslashes (\), double quotes ("),
// specifiers (%), and newlines inside double-quoted ("...") systemd unit values.
func escapeSystemdQuotedValue(s string) string {
	var b strings.Builder
	b.Grow(len(s))
	for i := 0; i < len(s); i++ {
		switch s[i] {
		case '\\':
			b.WriteString(`\\`)
		case '"':
			b.WriteString(`\"`)
		case '%':
			b.WriteString(`%%`)
		case '\r', '\n':
			// Prevent newline injection in unit files.
		default:
			b.WriteByte(s[i])
		}
	}
	return b.String()
}

func systemdUnitName() string {
	if p := config.ActiveProfile(); p != "" {
		return fmt.Sprintf("gemini-remote-%s.service", p)
	}
	return "gemini-remote.service"
}

func renderSystemdUserServiceUnit(exePath, pathEnv string) string {
	profile := config.ActiveProfile()
	desc := "Gemini Remote Control Daemon for Linux (macOS Gemini.app compatible)"
	profileEnv := ""
	if profile != "" {
		desc = fmt.Sprintf("Gemini Remote Control Daemon for Linux (profile: %s)", profile)
		profileEnv = fmt.Sprintf("Environment=\"GEMINI_REMOTE_PROFILE=%s\"\n", escapeSystemdQuotedValue(profile))
	}
	return fmt.Sprintf(`[Unit]
Description=%s
After=network-online.target graphical-session.target
Wants=network-online.target

[Service]
Type=simple
ExecStart="%s" serve
Restart=always
RestartSec=5
Environment="PATH=%s"
%s
[Install]
WantedBy=default.target
`, desc, escapeSystemdQuotedValue(exePath), escapeSystemdQuotedValue(pathEnv), profileEnv)
}

// InstallSystemdUserService creates and enables the ~/.config/systemd/user/gemini-remote[-<profile>].service unit.
func InstallSystemdUserService() (string, error) {
	exePath, err := os.Executable()
	if err != nil {
		return "", err
	}
	exePath, err = filepath.EvalSymlinks(exePath)
	if err != nil {
		return "", err
	}

	home, err := os.UserHomeDir()
	if err != nil {
		return "", err
	}
	unitDir := filepath.Join(home, ".config", "systemd", "user")
	if err := os.MkdirAll(unitDir, 0o755); err != nil {
		return "", err
	}
	unitName := systemdUnitName()
	unitPath := filepath.Join(unitDir, unitName)

	unitContent := renderSystemdUserServiceUnit(exePath, os.Getenv("PATH"))

	if err := os.WriteFile(unitPath, []byte(unitContent), 0o644); err != nil {
		return "", err
	}

	_ = exec.Command("systemctl", "--user", "daemon-reload").Run()
	if out, err := exec.Command("systemctl", "--user", "enable", "--now", unitName).CombinedOutput(); err != nil {
		return unitPath, fmt.Errorf("unit file created (%s), systemctl enable warning: %v (%s)", unitPath, err, string(out))
	}
	return unitPath, nil
}

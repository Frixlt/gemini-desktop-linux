package cua

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	_ "image/png"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
	"time"
)

var cuaPaused atomic.Bool

// TakeControl pauses CUA automation and yields control back to the user.
func TakeControl() {
	cuaPaused.Store(true)
}

// GiveBack restores CUA automation to a resumable state.
func GiveBack() {
	cuaPaused.Store(false)
}

// IsControlPaused reports whether CUA automation is currently paused because the user took control.
func IsControlPaused() bool {
	return cuaPaused.Load()
}

// acquireIdleInhibit opens a systemd-inhibit session to prevent Linux screen sleep/locking during CUA execution.
// Returns a no-op release function when systemd-inhibit is unavailable or lacks permissions.
func acquireIdleInhibit(ctx context.Context) func() {
	bin, err := exec.LookPath("systemd-inhibit")
	if err != nil {
		return func() {}
	}
	inhibitCtx, cancel := context.WithCancel(ctx)
	cmd := exec.CommandContext(inhibitCtx, bin,
		"--what=idle",
		"--who=gemini-remote",
		"--why=Computer Use active",
		"--mode=block",
		"sleep", "120",
	)
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	if err := cmd.Start(); err != nil {
		cancel()
		return func() {}
	}
	var once sync.Once
	return func() {
		once.Do(func() {
			cancel()
			killProcessGroup(cmd)
			_ = cmd.Wait()
		})
	}
}

const maxCUAOutputBytes = 256 * 1024

type cappedBuffer struct {
	mu        sync.Mutex
	buf       bytes.Buffer
	maxBytes  int
	truncated bool
}

func newCappedBuffer(maxBytes int) *cappedBuffer {
	return &cappedBuffer{maxBytes: maxBytes}
}

func (cb *cappedBuffer) Write(p []byte) (int, error) {
	cb.mu.Lock()
	defer cb.mu.Unlock()
	if cb.maxBytes <= 0 {
		return cb.buf.Write(p)
	}
	rem := cb.maxBytes - cb.buf.Len()
	if rem > 0 {
		if len(p) <= rem {
			_, _ = cb.buf.Write(p)
		} else {
			_, _ = cb.buf.Write(p[:rem])
			cb.truncated = true
		}
	} else if len(p) > 0 {
		cb.truncated = true
	}
	return len(p), nil
}

func (cb *cappedBuffer) String() string {
	cb.mu.Lock()
	defer cb.mu.Unlock()
	s := cb.buf.String()
	if cb.truncated {
		return s + "\n...[output capped]"
	}
	return s
}

func killProcessGroup(cmd *exec.Cmd) {
	if cmd == nil || cmd.Process == nil {
		return
	}
	pid := cmd.Process.Pid
	if pid > 0 {
		_ = syscall.Kill(-pid, syscall.SIGKILL)
	}
	_ = cmd.Process.Kill()
}

// ExecutionResult holds the ui_control execution output, captured screenshot, and UI tree state.
type ExecutionResult struct {
	Stdout         string
	Stderr         string
	ExitCode       int
	ScreenshotJPEG []byte
	ScreenshotMime string
	UIState        string
}

// RunOptions configures optional runtime parameters for CUA execution.
type RunOptions struct {
	PreferredBrowser  string
	BrowserPermission string
}

var (
	cuaBrowserMu         sync.RWMutex
	cuaPreferredBrowser  string
	cuaBrowserPermission string
)

// SetBrowserConfig sets default browser selection and permission values used by RunUIControl.
func SetBrowserConfig(preferredBrowser, browserPermission string) {
	cuaBrowserMu.Lock()
	cuaPreferredBrowser = strings.TrimSpace(preferredBrowser)
	cuaBrowserPermission = strings.ToLower(strings.TrimSpace(browserPermission))
	cuaBrowserMu.Unlock()
}

// GetBrowserConfig returns the default browser selection and permission values used by RunUIControl.
func GetBrowserConfig() (preferredBrowser, browserPermission string) {
	cuaBrowserMu.RLock()
	defer cuaBrowserMu.RUnlock()
	return cuaPreferredBrowser, cuaBrowserPermission
}

func buildCUAEnv(baseEnv []string, opts RunOptions) []string {
	out := make([]string, 0, len(baseEnv)+2)
	for _, entry := range baseEnv {
		if strings.HasPrefix(entry, "GEMINI_BROWSER=") || strings.HasPrefix(entry, "GEMINI_BROWSER_PERMISSION=") {
			continue
		}
		out = append(out, entry)
	}
	if pref := strings.TrimSpace(opts.PreferredBrowser); pref != "" {
		out = append(out, "GEMINI_BROWSER="+pref)
	}
	perm := strings.ToLower(strings.TrimSpace(opts.BrowserPermission))
	if perm == "" {
		perm = "always"
	}
	out = append(out, "GEMINI_BROWSER_PERMISSION="+perm)
	return out
}

// RunUIControl configures a Python environment compatible with macOS Gemini.app's CUAScriptRuntime
// to perform GUI automation on Wayland (Hyprland: hyprctl + grim + wtype) and X11 (xdotool + import).
func RunUIControl(ctx context.Context, code string, captureScreenshot bool) (*ExecutionResult, error) {
	pref, perm := GetBrowserConfig()
	return RunUIControlWithOptions(ctx, code, captureScreenshot, RunOptions{
		PreferredBrowser:  pref,
		BrowserPermission: perm,
	})
}

// RunUIControlWithOptions executes Python GUI automation with explicit browser options passed via env vars.
func RunUIControlWithOptions(ctx context.Context, code string, captureScreenshot bool, opts RunOptions) (*ExecutionResult, error) {
	if IsControlPaused() {
		return nil, fmt.Errorf("Computer Use is paused because the user took control (call GiveBack to resume)")
	}
	releaseInhibit := acquireIdleInhibit(ctx)
	defer releaseInhibit()

	tmpDir, err := os.MkdirTemp("", "gemini-cua-*")
	if err != nil {
		return nil, err
	}
	defer os.RemoveAll(tmpDir)

	shotPath := filepath.Join(tmpDir, "cua_screenshot.png")
	prelude := buildPythonPrelude(shotPath)
	fullScript := prelude + "\n" + code

	scriptFile := filepath.Join(tmpDir, "run_cua.py")
	if err := os.WriteFile(scriptFile, []byte(fullScript), 0o600); err != nil {
		return nil, err
	}

	runCtx, cancel := context.WithTimeout(ctx, 60*time.Second)
	defer cancel()

	cmd := screenCommand(runCtx, "python3", scriptFile)
	cmd.Env = buildCUAEnv(os.Environ(), opts)
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	cmd.Cancel = func() error {
		killProcessGroup(cmd)
		return nil
	}
	cmd.WaitDelay = 2 * time.Second
	stdout := newCappedBuffer(maxCUAOutputBytes)
	stderr := newCappedBuffer(maxCUAOutputBytes)
	cmd.Stdout = stdout
	cmd.Stderr = stderr

	err = cmd.Run()
	exitCode := 0
	if err != nil {
		if ee, ok := err.(*exec.ExitError); ok {
			exitCode = ee.ExitCode()
		} else {
			exitCode = 1
		}
	}

	if captureScreenshot { // give the compositor a moment to render the result
		select {
		case <-time.After(150 * time.Millisecond):
		case <-ctx.Done():
		}
	}
	uiState := ""
	if ctx.Err() == nil {
		uiState = CollectUIState(ctx)
	}
	res := &ExecutionResult{
		Stdout:   stdout.String(),
		Stderr:   stderr.String(),
		ExitCode: exitCode,
		UIState:  uiState,
	}

	if captureScreenshot && ctx.Err() == nil {
		// Prefer the screenshot taken by the script itself; otherwise capture the current screen.
		if pngBytes, err := os.ReadFile(shotPath); err == nil && len(pngBytes) > 0 {
			res.ScreenshotJPEG, res.ScreenshotMime = encodeScreenshot(pngBytes)
		} else if shot, mime, err := CaptureScreenshotBytes(ctx, ""); err == nil {
			res.ScreenshotJPEG, res.ScreenshotMime = shot, mime
		}
	}

	return res, nil
}

// CollectUIState queries Hyprland window/active-window info and the AT-SPI2 accessibility tree in parallel.
func CollectUIState(ctx context.Context) string {
	cctx, cancel := context.WithTimeout(ctx, 3*time.Second)
	defer cancel()

	var (
		wg        sync.WaitGroup
		activeOut []byte
		clientOut []byte
		a11yTree  string
	)
	wg.Add(3)
	go func() {
		defer wg.Done()
		if out, err := screenCommand(cctx, "hyprctl", "activewindow", "-j").Output(); err == nil {
			activeOut = out
		}
	}()
	go func() {
		defer wg.Done()
		if out, err := screenCommand(cctx, "hyprctl", "clients", "-j").Output(); err == nil {
			clientOut = out
		}
	}()
	go func() {
		defer wg.Done()
		a11yTree = collectATSPITree(cctx)
	}()
	wg.Wait()

	var sb strings.Builder
	if len(activeOut) > 0 {
		var win map[string]any
		if json.Unmarshal(activeOut, &win) == nil {
			sb.WriteString(fmt.Sprintf("ActiveWindow: class=%v title=%q at=%v size=%v workspace=%v\n",
				win["class"], win["title"], win["at"], win["size"], win["workspace"]))
		}
	}
	if len(clientOut) > 0 {
		var clients []map[string]any
		if json.Unmarshal(clientOut, &clients) == nil {
			sb.WriteString("Windows:\n")
			for i, c := range clients {
				if i >= 25 {
					break
				}
				sb.WriteString(fmt.Sprintf("  - [%v] %q at=%v size=%v\n",
					c["class"], c["title"], c["at"], c["size"]))
			}
		}
	}
	if a11yTree != "" {
		sb.WriteString("AccessibilityTree:\n")
		sb.WriteString(a11yTree)
		sb.WriteByte('\n')
	}
	return strings.TrimSpace(sb.String())
}

// collectATSPITree collects a summary of interactive UI elements for the focused app when pyatspi is available.
func collectATSPITree(ctx context.Context) string {
	actx, cancel := context.WithTimeout(ctx, 1500*time.Millisecond)
	defer cancel()
	const script = `import sys
try:
    import pyatspi
except Exception:
    sys.exit(0)
try:
    desktop = pyatspi.Registry.getDesktop(0)
except Exception:
    sys.exit(0)
lines = []
INTERACTIVE = {
    "push button", "toggle button", "check box", "radio button",
    "text", "entry", "password text", "menu item", "page tab",
    "combo box", "link", "list item", "spin button", "slider"
}
def walk(acc, depth=0):
    if len(lines) >= 40 or depth > 6 or acc is None:
        return
    try:
        role = acc.getRoleName()
        name = (acc.name or "").strip()
    except Exception:
        return
    if role in INTERACTIVE and name:
        rect = ""
        try:
            comp = acc.queryComponent()
            ext = comp.getExtents(pyatspi.DESKTOP_COORDS)
            if ext.width > 0 and ext.height > 0:
                rect = f" rect=({ext.x},{ext.y},{ext.width},{ext.height})"
        except Exception:
            pass
        lines.append(f"  - [{role}] {name[:60]!r}{rect}")
    try:
        n = min(acc.childCount, 40)
        for i in range(n):
            walk(acc.getChildAtIndex(i), depth + 1)
    except Exception:
        pass
for app in desktop:
    try:
        for i in range(min(app.childCount, 8)):
            win = app.getChildAtIndex(i)
            st = win.getState()
            if st.contains(pyatspi.STATE_ACTIVE):
                walk(win, 0)
                break
    except Exception:
        continue
    if lines:
        break
print("\n".join(lines))
`
	out, err := screenCommand(actx, "python3", "-c", script).Output()
	if err != nil {
		return ""
	}
	return strings.TrimSpace(string(out))
}

// CaptureScreenshotBytes captures the current screen and returns JPEG (falling back to PNG) bytes and its MIME type.
// If savePath is non-empty, the original PNG is also saved to that path.
func CaptureScreenshotBytes(ctx context.Context, savePath string) ([]byte, string, error) {
	if strings.TrimSpace(savePath) == "" {
		if jpg, err := captureFastJPEG(ctx); err == nil {
			return jpg, "image/jpeg", nil
		}
	}
	tmpDir, err := os.MkdirTemp("", "gemini-cua-shot-*")
	if err != nil {
		return nil, "", err
	}
	defer os.RemoveAll(tmpDir)

	shotPath := filepath.Join(tmpDir, "screenshot.png")
	if err := takeScreenshotPNG(ctx, shotPath); err != nil {
		return nil, "", err
	}
	pngBytes, err := os.ReadFile(shotPath)
	if err != nil {
		return nil, "", err
	}
	if strings.TrimSpace(savePath) != "" {
		if err := os.MkdirAll(filepath.Dir(savePath), 0o755); err != nil {
			return nil, "", err
		}
		if err := os.WriteFile(savePath, pngBytes, 0o600); err != nil {
			return nil, "", err
		}
	}
	encoded, mime := encodeScreenshot(pngBytes)
	return encoded, mime, nil
}

func takeScreenshotPNG(ctx context.Context, outPath string) error {
	cctx, cancel := context.WithTimeout(ctx, 5*time.Second)
	defer cancel()
	if _, err := exec.LookPath("grim"); err == nil {
		return screenCommand(cctx, "grim", outPath).Run()
	}
	if _, err := exec.LookPath("import"); err == nil {
		return screenCommand(cctx, "import", "-window", "root", outPath).Run()
	}
	return fmt.Errorf("screenshot tool not found (requires grim or imagemagick)")
}

func encodeScreenshot(pngBytes []byte) ([]byte, string) {
	if jpgBytes, err := pngToJPEG(pngBytes); err == nil {
		return jpgBytes, "image/jpeg"
	}
	return pngBytes, "image/png"
}

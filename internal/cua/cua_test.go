package cua

import (
	"bytes"
	"context"
	"image"
	"image/color"
	"image/png"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
	"testing"
	"time"
)

func TestBuildPythonPreludeSyntaxAndHelpers(t *testing.T) {
	prelude := buildPythonPrelude("/tmp/gemini_test_shot.png")
	for _, want := range []string{
		"class _WlrVirtualPointer",
		"def move_to(",
		"def click(",
		"def double_click(",
		"def right_click(",
		"def drag_to(",
		"def scroll(",
		"def hotkey(",
		"def open_app(",
	} {
		if !strings.Contains(prelude, want) {
			t.Fatalf("missing required symbol in Python prelude: %s", want)
		}
	}

	if _, err := exec.LookPath("python3"); err != nil {
		t.Skip("python3 is not installed")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, "python3", "-c", "import ast, sys; ast.parse(sys.stdin.read())")
	cmd.Stdin = bytes.NewBufferString(prelude)
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("Python prelude syntax error: %v\n%s", err, string(out))
	}
}

func TestRunUIControlSimpleScript(t *testing.T) {
	if _, err := exec.LookPath("python3"); err != nil {
		t.Skip("python3 is not installed")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	res, err := RunUIControl(ctx, `print("keymap:", _norm_key("cmd"), _norm_key("return"))`, false)
	if err != nil {
		t.Fatalf("RunUIControl execution failed: %v", err)
	}
	if !strings.Contains(res.Stdout, "keymap:") || !strings.Contains(res.Stdout, "Return") {
		t.Fatalf("key mapping output mismatch: stdout=%q stderr=%q", res.Stdout, res.Stderr)
	}
}

func TestOpenAppNoShellFallbackAndKeyGuards(t *testing.T) {
	prelude := buildPythonPrelude("/tmp/gemini_test_shot.png")
	if strings.Contains(prelude, `["sh", "-c"`) {
		t.Fatalf("sh -c fallback should be removed from open_app")
	}

	if _, err := exec.LookPath("python3"); err != nil {
		t.Skip("python3 is not installed")
	}
	marker := filepath.Join(t.TempDir(), "pwn_marker")
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	script := `
failed_open = False
try:
    open_app("nonexistent_app_xyz; touch ` + marker + `")
except RuntimeError:
    failed_open = True
assert failed_open, "open_app must reject unknown/shell-injected command"

for bad_key in ["-s", "--help", " -x", ""]:
    rejected = False
    try:
        press_key(bad_key)
    except ValueError:
        rejected = True
    assert rejected, f"press_key must reject {bad_key!r}"

for combo in [("-M", "a"), ("ctrl", "-k"), (" -x", "Return")]:
    rejected = False
    try:
        hotkey(*combo)
    except ValueError:
        rejected = True
    assert rejected, f"hotkey must reject {combo!r}"

print("GUARDS_OK")
`
	res, err := RunUIControl(ctx, script, false)
	if err != nil {
		t.Fatalf("RunUIControl execution failed: %v", err)
	}
	if res.ExitCode != 0 || !strings.Contains(res.Stdout, "GUARDS_OK") {
		t.Fatalf("CUA guard check failed: exit=%d stdout=%q stderr=%q", res.ExitCode, res.Stdout, res.Stderr)
	}
	if _, err := os.Stat(marker); err == nil {
		t.Fatalf("open_app shell command must not execute")
	}
}

func TestWlrVirtualPointerMalformedFrameAndZeroScaleGuard(t *testing.T) {
	if _, err := exec.LookPath("python3"); err != nil {
		t.Skip("python3 is not installed")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	script := `
class FakeSock:
    def __init__(self, chunks):
        self.chunks = list(chunks)
    def recv(self, n):
        return self.chunks.pop(0) if self.chunks else b""

vp = _WlrVirtualPointer.__new__(_WlrVirtualPointer)
vp.globals = {}
# sz=0 (malformed header): must break without infinite loop
vp.sock = FakeSock([struct.pack("<II", 1, 0)])
vp._read_until_callback(2, 3)

# sz=4 (<8 malformed header): must break without infinite loop
vp.sock = FakeSock([struct.pack("<II", 1, (4 << 16) | 0)])
vp._read_until_callback(2, 3)

# _bounds scale <= 0 / None guard
orig_which = shutil.which
orig_run = _run
class DummyRes:
    returncode = 0
    stdout = json.dumps([
        {"x": 0, "y": 0, "width": 1920, "height": 1080, "scale": 0},
        {"x": 1920, "y": 0, "width": 1920, "height": 1080, "scale": -1.5},
        {"x": 0, "y": 1080, "width": 1920, "height": 1080, "scale": None},
    ])
shutil.which = lambda name: "/usr/bin/hyprctl" if name == "hyprctl" else orig_which(name)
_run = lambda cmd: DummyRes()
bounds = vp._bounds()
shutil.which = orig_which
_run = orig_run
assert bounds == (0, 0, 3840, 2160), f"unexpected bounds: {bounds}"
print("WLR_GUARDS_OK")
`
	res, err := RunUIControl(ctx, script, false)
	if err != nil {
		t.Fatalf("RunUIControl execution failed: %v", err)
	}
	if res.ExitCode != 0 || !strings.Contains(res.Stdout, "WLR_GUARDS_OK") {
		t.Fatalf("WLR protocol/scale guard check failed: exit=%d stdout=%q stderr=%q", res.ExitCode, res.Stdout, res.Stderr)
	}
}

func TestEncodeScreenshotMime(t *testing.T) {
	img := image.NewRGBA(image.Rect(0, 0, 2, 2))
	img.Set(0, 0, color.RGBA{R: 255, G: 0, B: 0, A: 255})
	var pngBuf bytes.Buffer
	if err := png.Encode(&pngBuf, img); err != nil {
		t.Fatalf("PNG encoding failed: %v", err)
	}

	jpgBytes, mime := encodeScreenshot(pngBuf.Bytes())
	if mime != "image/jpeg" || len(jpgBytes) < 2 || jpgBytes[0] != 0xff || jpgBytes[1] != 0xd8 {
		t.Fatalf("valid PNG should convert to JPEG with image/jpeg MIME: mime=%q len=%d", mime, len(jpgBytes))
	}

	raw := []byte("not-a-valid-png")
	fallbackBytes, fallbackMime := encodeScreenshot(raw)
	if fallbackMime != "image/png" || !bytes.Equal(fallbackBytes, raw) {
		t.Fatalf("conversion failure should fall back to PNG with image/png MIME: mime=%q", fallbackMime)
	}
}

func TestRunUIControlCapsOutputAndKillsProcessGroup(t *testing.T) {
	if _, err := exec.LookPath("python3"); err != nil {
		t.Skip("python3 is not installed")
	}

	// 1) Verify output size cap
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	res, err := RunUIControl(ctx, `print("A" * 400000)`, false)
	if err != nil {
		t.Fatalf("RunUIControl execution failed: %v", err)
	}
	if !strings.Contains(res.Stdout, "[output capped]") || len(res.Stdout) > maxCUAOutputBytes+64 {
		t.Fatalf("failed to apply CUA stdout limit: len=%d", len(res.Stdout))
	}

	// 2) Verify process group termination kills grandchild processes on cancel
	pidFile := filepath.Join(t.TempDir(), "cua_grandchild.pid")
	cctx, ccancel := context.WithCancel(context.Background())
	go func() {
		deadline := time.Now().Add(2 * time.Second)
		for time.Now().Before(deadline) {
			if b, err := os.ReadFile(pidFile); err == nil && strings.TrimSpace(string(b)) != "" {
				ccancel()
				return
			}
			time.Sleep(15 * time.Millisecond)
		}
		ccancel()
	}()
	_, _ = RunUIControl(cctx, `
p = subprocess.Popen(["sleep", "60"])
open(`+strconv.Quote(pidFile)+`, "w").write(str(p.pid))
time.sleep(60)
`, false)
	rawPID, err := os.ReadFile(pidFile)
	if err != nil {
		t.Fatalf("failed to read grandchild PID file: %v", err)
	}
	gpid, _ := strconv.Atoi(strings.TrimSpace(string(rawPID)))
	if gpid <= 0 {
		t.Fatalf("invalid grandchild PID: %q", string(rawPID))
	}
	deadline := time.Now().Add(2 * time.Second)
	for {
		if err := syscall.Kill(gpid, 0); err != nil {
			break
		}
		if time.Now().After(deadline) {
			_ = syscall.Kill(gpid, syscall.SIGKILL)
			t.Fatalf("grandchild process (pid=%d) is still alive after RunUIControl cancel", gpid)
		}
		time.Sleep(25 * time.Millisecond)
	}
}

func TestTakeControlAndGiveBack(t *testing.T) {
	GiveBack()
	defer GiveBack()

	if IsControlPaused() {
		t.Fatalf("initial state should not be paused")
	}
	TakeControl()
	if !IsControlPaused() {
		t.Fatalf("state should be paused after TakeControl")
	}
	if _, err := RunUIControl(context.Background(), `print("should_not_run")`, false); err == nil {
		t.Fatalf("RunUIControl should be rejected while paused")
	}
	GiveBack()
	if IsControlPaused() {
		t.Fatalf("state should be resumed after GiveBack")
	}
}

func TestBuildCUAEnvAndRunOptions(t *testing.T) {
	base := []string{"PATH=/usr/bin", "GEMINI_BROWSER=stale", "GEMINI_BROWSER_PERMISSION=disabled"}
	env := buildCUAEnv(base, RunOptions{PreferredBrowser: "zen", BrowserPermission: "ask"})
	var gotBrowser, gotPerm string
	for _, entry := range env {
		if strings.HasPrefix(entry, "GEMINI_BROWSER=") {
			gotBrowser = strings.TrimPrefix(entry, "GEMINI_BROWSER=")
		}
		if strings.HasPrefix(entry, "GEMINI_BROWSER_PERMISSION=") {
			gotPerm = strings.TrimPrefix(entry, "GEMINI_BROWSER_PERMISSION=")
		}
	}
	if gotBrowser != "zen" || gotPerm != "ask" {
		t.Fatalf("unexpected env values: GEMINI_BROWSER=%q GEMINI_BROWSER_PERMISSION=%q", gotBrowser, gotPerm)
	}

	envCleared := buildCUAEnv(base, RunOptions{})
	gotBrowser = "UNSET"
	gotPerm = ""
	for _, entry := range envCleared {
		if strings.HasPrefix(entry, "GEMINI_BROWSER=") {
			gotBrowser = strings.TrimPrefix(entry, "GEMINI_BROWSER=")
		}
		if strings.HasPrefix(entry, "GEMINI_BROWSER_PERMISSION=") {
			gotPerm = strings.TrimPrefix(entry, "GEMINI_BROWSER_PERMISSION=")
		}
	}
	if gotBrowser != "UNSET" || gotPerm != "always" {
		t.Fatalf("expected cleared GEMINI_BROWSER and default always permission: browser=%q perm=%q", gotBrowser, gotPerm)
	}

	if _, err := exec.LookPath("python3"); err != nil {
		t.Skip("python3 is not installed")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	res, err := RunUIControlWithOptions(ctx, `print(os.environ.get("GEMINI_BROWSER", ""), os.environ.get("GEMINI_BROWSER_PERMISSION", ""))`, false, RunOptions{
		PreferredBrowser:  "zen",
		BrowserPermission: "ask",
	})
	if err != nil {
		t.Fatalf("RunUIControlWithOptions failed: %v", err)
	}
	if strings.TrimSpace(res.Stdout) != "zen ask" {
		t.Fatalf("unexpected Python env output: stdout=%q stderr=%q", res.Stdout, res.Stderr)
	}
}

func TestOpenAppBrowserSelectionAndOpenURL(t *testing.T) {
	if _, err := exec.LookPath("python3"); err != nil {
		t.Skip("python3 is not installed")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	script := `
spawned = []
available = {"zen-browser", "firefox", "google-chrome-stable", "chromium", "brave"}
orig_which = shutil.which
orig_popen = subprocess.Popen
orig_run = _run

def fake_which(name):
    return f"/fake/bin/{name}" if name in available else None

class FakeProc:
    pass

def fake_popen(args, **kwargs):
    spawned.append(list(args))
    return FakeProc()

shutil.which = fake_which
subprocess.Popen = fake_popen

# 1) GEMINI_BROWSER=zen takes priority over $BROWSER and auto-detect
os.environ["GEMINI_BROWSER"] = "zen"
os.environ["BROWSER"] = "firefox"
os.environ["GEMINI_BROWSER_PERMISSION"] = "always"
open_app("default_web_browser")
assert spawned[-1] == ["zen-browser"], f"expected zen-browser, got {spawned[-1]}"

# 2) open_url respects GEMINI_BROWSER=chrome
os.environ["GEMINI_BROWSER"] = "chrome"
ret = open_url("https://example.com/test")
assert ret == "https://example.com/test"
assert spawned[-1] == ["google-chrome-stable", "https://example.com/test"], f"unexpected open_url cmd: {spawned[-1]}"

# 3) GEMINI_BROWSER=auto falls back to $BROWSER
os.environ["GEMINI_BROWSER"] = "auto"
os.environ["BROWSER"] = "firefox"
open_app("default_web_browser")
assert spawned[-1] == ["firefox"], f"expected $BROWSER firefox, got {spawned[-1]}"

# 4) Auto-detect includes zen-browser when GEMINI_BROWSER and $BROWSER are unset
os.environ["GEMINI_BROWSER"] = ""
os.environ["BROWSER"] = ""
open_app("default_web_browser")
assert spawned[-1] == ["zen-browser"], f"expected auto-detect zen-browser, got {spawned[-1]}"

# 5) Disabled permission blocks both open_app("default_web_browser") and open_url
os.environ["GEMINI_BROWSER_PERMISSION"] = "disabled"
for fn in (lambda: open_app("default_web_browser"), lambda: open_url("https://example.com")):
    blocked = False
    try:
        fn()
    except RuntimeError:
        blocked = True
    assert blocked, "browser call must fail when GEMINI_BROWSER_PERMISSION=disabled"

# 6) Invalid URL rejected
os.environ["GEMINI_BROWSER_PERMISSION"] = "always"
for bad_url in ("", "--flag", "https://example.com extra"):
    rejected = False
    try:
        open_url(bad_url)
    except ValueError:
        rejected = True
    assert rejected, f"open_url must reject {bad_url!r}"

shutil.which = orig_which
subprocess.Popen = orig_popen
_run = orig_run
print("BROWSER_HELPERS_OK")
`
	res, err := RunUIControlWithOptions(ctx, script, false, RunOptions{})
	if err != nil {
		t.Fatalf("RunUIControlWithOptions failed: %v", err)
	}
	if res.ExitCode != 0 || !strings.Contains(res.Stdout, "BROWSER_HELPERS_OK") {
		t.Fatalf("browser helper test failed: exit=%d stdout=%q stderr=%q", res.ExitCode, res.Stdout, res.Stderr)
	}
}

func TestBrowserLaunchDetachedPermissionAliasesAndNoFallback(t *testing.T) {
	if _, err := exec.LookPath("python3"); err != nil {
		t.Skip("python3 is not installed")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	script := `
spawned = []
orig_which = shutil.which
orig_popen = subprocess.Popen
orig_run = _run

class DummyRes:
    def __init__(self, rc=0, stdout=""):
        self.returncode = rc
        self.stdout = stdout

def fake_popen(args, **kwargs):
    spawned.append((list(args), dict(kwargs)))
    return object()

# Only flatpak is available for zen fallback, plus xdg-open and a regular app "myapp".
avail = {"flatpak": "/usr/bin/flatpak", "xdg-open": "/usr/bin/xdg-open", "firefox": "/usr/bin/firefox", "myapp": "/usr/bin/myapp"}
shutil.which = lambda name: avail.get(name)
subprocess.Popen = fake_popen
def fake_run(cmd):
    if cmd == ["flatpak", "info", "app.zen_browser.zen"]:
        return DummyRes(0)
    return DummyRes(1)
_run = fake_run

# 1) open_app("zen") uses Flatpak fallback with start_new_session=True
os.environ["GEMINI_BROWSER_PERMISSION"] = "always"
os.environ["GEMINI_BROWSER"] = ""
os.environ["BROWSER"] = ""
open_app("zen")
assert spawned[-1][0] == ["flatpak", "run", "app.zen_browser.zen"], f"unexpected flatpak cmd: {spawned[-1]}"
assert spawned[-1][1].get("start_new_session") is True, f"missing start_new_session: {spawned[-1][1]}"

# 2) open_app("firefox") uses native binary with start_new_session=True
open_app("firefox")
assert spawned[-1][0] == ["firefox"], f"unexpected firefox cmd: {spawned[-1]}"
assert spawned[-1][1].get("start_new_session") is True, f"missing start_new_session: {spawned[-1][1]}"

# 3) Non-browser open_app uses start_new_session=True
open_app("myapp")
assert spawned[-1][0] == ["myapp"] and spawned[-1][1].get("start_new_session") is True

# 4) xdg-open fallback uses start_new_session=True
avail_no_ff = {"xdg-open": "/usr/bin/xdg-open"}
shutil.which = lambda name: avail_no_ff.get(name)
open_url("https://example.com/xdg")
assert spawned[-1][0] == ["xdg-open", "https://example.com/xdg"]
assert spawned[-1][1].get("start_new_session") is True
shutil.which = lambda name: avail.get(name)

# 5) Browser aliases respect GEMINI_BROWSER_PERMISSION=disabled
os.environ["GEMINI_BROWSER_PERMISSION"] = "disabled"
for alias in ("zen", "firefox", "chrome", "zen-browser", "app.zen_browser.zen"):
    blocked = False
    try:
        open_app(alias)
    except RuntimeError:
        blocked = True
    assert blocked, f"open_app({alias!r}) must fail when GEMINI_BROWSER_PERMISSION=disabled"

# 6) Explicit GEMINI_BROWSER must NOT fall back to another browser if unavailable
os.environ["GEMINI_BROWSER_PERMISSION"] = "always"
os.environ["GEMINI_BROWSER"] = "brave"
os.environ["BROWSER"] = "firefox"
count_before = len(spawned)
failed = False
try:
    open_url("https://example.com/no-fallback")
except RuntimeError as exc:
    failed = "brave" in str(exc).lower()
assert failed, "explicit unavailable GEMINI_BROWSER must raise RuntimeError"
assert len(spawned) == count_before, "explicit unavailable GEMINI_BROWSER must not spawn fallback browser"

shutil.which = orig_which
subprocess.Popen = orig_popen
_run = orig_run
print("P1_BROWSER_FIXES_OK")
`
	res, err := RunUIControlWithOptions(ctx, script, false, RunOptions{})
	if err != nil {
		t.Fatalf("RunUIControlWithOptions failed: %v", err)
	}
	if res.ExitCode != 0 || !strings.Contains(res.Stdout, "P1_BROWSER_FIXES_OK") {
		t.Fatalf("P1 browser fix test failed: exit=%d stdout=%q stderr=%q", res.ExitCode, res.Stdout, res.Stderr)
	}
}

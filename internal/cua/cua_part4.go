package cua

func pythonPreludeTail() string {
	return `

# wtype uses its own virtual keyboard keymap, so input methods like kime can produce wrong keys
# while still reporting success. On Hyprland, dispatch keys directly through the compositor.
def _is_hyprland():
    return bool(os.environ.get("HYPRLAND_INSTANCE_SIGNATURE")) and shutil.which("hyprctl") is not None

_PUNCT_KEYSYM = {
    "-": "minus", "=": "equal", "/": "slash", ".": "period", ",": "comma", ";": "semicolon",
    "'": "apostrophe", "[": "bracketleft", "]": "bracketright", "\\": "backslash", chr(96): "grave",
}
# Hyprland expects unshifted key names; map US-layout shifted symbols to Shift + base key.
_SHIFTED = dict(zip("!@#$^&*()_+{}|:<>?~" + chr(37) + chr(34), "123467890-=[]\\;,./" + chr(96) + "5'"))
_SHIFTED_NAME = {
    "plus": "+", "asterisk": "*", "question": "?", "exclam": "!", "underscore": "_", "colon": ":",
    "parenleft": "(", "parenright": ")", "percent": chr(37), "at": "@", "numbersign": "#", "dollar": "$",
    "ampersand": "&", "quotedbl": chr(34), "less": "<", "greater": ">", "bar": "|", "asciitilde": "~",
    "asciicircum": "^", "braceleft": "{", "braceright": "}",
}

def _hypr_shortcut(mods, key):
    mods = list(mods)
    key = _SHIFTED_NAME.get(key, key)
    if key in _SHIFTED or (len(key) == 1 and "A" <= key <= "Z" and not mods):
        key = _SHIFTED.get(key, key.lower())
        if "shift" not in mods:
            mods.append("shift")
    key = _PUNCT_KEYSYM.get(key, key)
    # Inserted into a Lua expression, so allow only ASCII alphanumeric and underscore tokens.
    for token in mods + [key]:
        if not token.isascii() or not token.replace("_", "").isalnum():
            raise ValueError(f"unsupported key: {token!r}")
    expr = 'hl.dsp.send_shortcut({ mods = "' + " ".join(m.upper() for m in mods) + '", key = "' + key + '" })'
    r = _run(["hyprctl", "dispatch", expr])
    if r.returncode != 0 or r.stdout.strip() != "ok":
        raise RuntimeError(f"Hyprland rejected key {key!r}: {(r.stdout or r.stderr).strip()}")

def _clip_flag(primary):
    return ["--primary"] if primary else []

def _clip_save(primary):
    r = _run(["wl-paste"] + _clip_flag(primary) + ["--list-types"])
    types = r.stdout.split("\n") if r.returncode == 0 else []
    types = [t for t in types if t]
    if not types:
        return None
    kind = next((t for t in ("text/plain;charset=utf-8", "text/plain", "UTF8_STRING") if t in types), types[0])
    r = subprocess.run(["wl-paste"] + _clip_flag(primary) + ["--no-newline", "--type", kind],
                       stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=6)
    if r.returncode != 0:
        raise RuntimeError("could not save the clipboard, so nothing was typed")
    return kind, r.stdout

def _clip_offer(primary, data):
    args = ["wl-copy"] + _clip_flag(primary) + ["--foreground", "--type", "text/plain;charset=utf-8"]
    if "--sensitive" in _run(["wl-copy", "--help"]).stdout:
        args.append("--sensitive")
    owner = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    owner.stdin.write(data)
    owner.stdin.close()
    return owner

def _clip_holds(primary, data):
    r = subprocess.run(["wl-paste"] + _clip_flag(primary) + ["--no-newline"],
                       stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=6)
    return r.returncode == 0 and r.stdout == data

def _clip_restore(primary, saved):
    args = ["wl-copy"] + _clip_flag(primary)
    args += ["--type", saved[0]] if saved else ["--clear"]
    subprocess.run(args, input=saved[1] if saved else b"",
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=6)

def _hypr_paste(text):
    if not shutil.which("wl-copy") or not shutil.which("wl-paste"):
        raise RuntimeError("typing on Hyprland needs wl-clipboard (wl-copy, wl-paste)")
    data = text.encode("utf-8")
    # Shift+Insert pastes primary in terminals and clipboard in most other apps, so populate both.
    saved = [_clip_save(False), _clip_save(True)]
    owners = []
    try:
        for primary in (False, True):
            owners.append(_clip_offer(primary, data))
        for _ in range(20):
            if _clip_holds(False, data) and _clip_holds(True, data):
                break
            time.sleep(0.05)
        else:
            raise RuntimeError("clipboard changed, so nothing was typed")
        _hypr_shortcut(["shift"], "Insert")
        time.sleep(0.25)
    finally:
        for n, owner in enumerate(owners):
            if owner.poll() is None:
                _clip_restore(n == 1, saved[n])
                owner.terminate()
            owner.wait()

def _hypr_type_keys(text):
    if len(text) > 40 or any(not (c.isascii() and c.isprintable()) or c.isalpha() for c in text):
        return False
    for n, c in enumerate(text):
        try:
            _hypr_shortcut([], "space" if c == " " else c)
        except RuntimeError:
            if n == 0:
                return False
            raise
        time.sleep(0.03)
    return True

def type_text(text):
    if not str(text):
        return
    if _is_hyprland():
        if not _hypr_type_keys(str(text)):
            _hypr_paste(str(text))
            print("The text was sent as a paste. Some apps ignore pasted text, so check the screenshot; if it is missing, use press_key or click instead.")
    elif shutil.which("wtype"):
        _run(["wtype", "--", str(text)])
    elif shutil.which("xdotool"):
        _run(["xdotool", "type", "--clearmodifiers", "--", str(text)])

def _validate_key_token(token, label="key"):
    s = str(token).strip()
    if not s or s.startswith("-"):
        raise ValueError(f"invalid {label}: {token!r}")
    return s

def press_key(key):
    raw = _validate_key_token(key, "key")
    nk = _validate_key_token(_norm_key(raw), "key")
    if _is_hyprland():
        _hypr_shortcut([], nk)
    elif shutil.which("wtype"):
        _run(["wtype", "-k", nk])
    elif shutil.which("xdotool"):
        _run(["xdotool", "key", nk])

def key_down(key):
    raw = _validate_key_token(key, "key")
    nk = _validate_key_token(_norm_key(raw), "key")
    if _is_hyprland():
        raise RuntimeError("holding a key is not supported on Hyprland; use hotkey instead")
    elif shutil.which("wtype"):
        _run(["wtype", "-P", nk])
    elif shutil.which("xdotool"):
        _run(["xdotool", "keydown", nk])

def key_up(key):
    raw = _validate_key_token(key, "key")
    nk = _validate_key_token(_norm_key(raw), "key")
    if _is_hyprland():
        raise RuntimeError("holding a key is not supported on Hyprland; use hotkey instead")
    elif shutil.which("wtype"):
        _run(["wtype", "-p", nk])
    elif shutil.which("xdotool"):
        _run(["xdotool", "keyup", nk])

def hotkey(*keys):
    if not keys:
        return
    mods = []
    for k in keys[:-1]:
        raw_m = _validate_key_token(k, "modifier")
        m = _validate_key_token(_MOD_ALIAS.get(raw_m.lower(), raw_m.lower()), "modifier")
        mods.append(m)
    raw_last = _validate_key_token(keys[-1], "key")
    last = _validate_key_token(_norm_key(raw_last), "key")
    if _is_hyprland():
        _hypr_shortcut(mods, last)
    elif shutil.which("wtype"):
        args = ["wtype"]
        for m in mods:
            args += ["-M", m]
        args += ["-k", last]
        for m in reversed(mods):
            args += ["-m", m]
        _run(args)
    elif shutil.which("xdotool"):
        _run(["xdotool", "key", "+".join(mods + [last])])

def scroll(dx=0, dy=0, x=None, y=None):
    vp = _get_wlr_ptr()
    if vp is not None:
        if x is not None and y is not None:
            vp.move_abs(x, y)
            time.sleep(0.04)
        vp.scroll(dx, dy)
        return
    if x is not None and y is not None:
        move_to(x, y)
    if shutil.which("xdotool") and dy != 0:
        btn = "4" if dy > 0 else "5"
        _run(["xdotool", "click", "--repeat", str(abs(int(dy))), btn])

def wait(seconds=1.0):
    time.sleep(float(seconds))

_BROWSER_CANDIDATES = {
    "zen": ("zen-browser", "zen", "app.zen_browser.zen"),
    "firefox": ("firefox",),
    "chrome": ("google-chrome-stable", "google-chrome"),
    "chromium": ("chromium", "chromium-browser"),
    "brave": ("brave", "brave-browser"),
}
_BROWSER_ALIASES = {}
for _bkey, _bcands in _BROWSER_CANDIDATES.items():
    _BROWSER_ALIASES[_bkey] = _bkey
    for _bc in _bcands:
        _BROWSER_ALIASES[_bc.lower()] = _bkey
_AUTO_BROWSER_CANDIDATES = (
    "zen-browser",
    "zen",
    "app.zen_browser.zen",
    "chromium",
    "chromium-browser",
    "google-chrome-stable",
    "google-chrome",
    "firefox",
    "brave",
    "brave-browser",
)

def _browser_permission():
    perm = os.environ.get("GEMINI_BROWSER_PERMISSION", "always").strip().lower()
    return perm if perm else "always"

def _check_browser_permission():
    if _browser_permission() == "disabled":
        raise RuntimeError("Browser automation is disabled (GEMINI_BROWSER_PERMISSION=disabled)")

# Launched apps outlive this script and the daemon:
# - Close inherited stdio pipes so the tool call doesn't wait for the app to exit.
# - Move into a separate user scope so restarting the daemon doesn't kill launched apps.
_DETACHED = dict(stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True,
    env=dict(os.environ, QT_LINUX_ACCESSIBILITY_ALWAYS_ON="1"))

def _own_scope(cmd):
    if shutil.which("systemd-run"):
        return ["systemd-run", "--user", "--scope", "--collect", "--quiet", "--"] + cmd
    return cmd

def _spawn(cmd):
    p = subprocess.Popen(_own_scope(cmd), **_DETACHED)
    if not hasattr(p, "wait"):
        return
    try:
        failed = p.wait(timeout=0.3) != 0
    except subprocess.TimeoutExpired:
        return
    if failed and shutil.which("systemd-run"):
        subprocess.Popen(cmd, **_DETACHED)

def _gtk_launch(desktop_id):
    cmd = ["gtk-launch", "--", desktop_id]
    if subprocess.run(_own_scope(cmd), **_DETACHED).returncode == 0:
        return True
    # Fallback if user systemd is unavailable.
    return bool(shutil.which("systemd-run")) and subprocess.run(cmd, **_DETACHED).returncode == 0

def _launch_browser_candidate(cand, url=None):
    c = str(cand).strip()
    if not c or c.startswith("-") or any(ch.isspace() for ch in c):
        return False
    if shutil.which(c):
        args = [c, url] if url else [c]
        subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        return True
    if "." in c and "/" not in c and shutil.which("flatpak"):
        if _run(["flatpak", "info", c]).returncode == 0:
            args = ["flatpak", "run", c]
            if url:
                args.append(url)
            subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
            return True
    return False

def _resolve_and_launch_browser(url=None):
    _check_browser_permission()
    pref = os.environ.get("GEMINI_BROWSER", "").strip()
    if pref and pref.lower() != "auto":
        cands = _BROWSER_CANDIDATES.get(pref.lower(), (pref,))
        for cand in cands:
            if _launch_browser_candidate(cand, url=url):
                return True
        raise RuntimeError(f"preferred browser {pref!r} is not available")
    env_browser = os.environ.get("BROWSER", "").strip()
    if env_browser and _launch_browser_candidate(env_browser, url=url):
        return True
    if url is None and shutil.which("xdg-settings"):
        r = _run(["xdg-settings", "get", "default-web-browser"])
        desktop_id = r.stdout.strip()
        if desktop_id and shutil.which("gtk-launch") and " " not in desktop_id and "/" not in desktop_id and not desktop_id.startswith("-"):
            if _gtk_launch(desktop_id):
                return True
    if url is not None and shutil.which("xdg-open"):
        subprocess.Popen(["xdg-open", url], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        return True
    for cand in _AUTO_BROWSER_CANDIDATES:
        if _launch_browser_candidate(cand, url=url):
            return True
    raise RuntimeError("default_web_browser not found")

def open_url(url):
    u = str(url).strip()
    if not u:
        raise ValueError("url must not be empty")
    if u.startswith("-") or any(ch.isspace() for ch in u):
        raise ValueError(f"invalid url: {url!r}")
    _resolve_and_launch_browser(url=u)
    return u

def open_app(name):
    s = str(name).strip()
    if not s:
        return
    lower = s.lower()
    if lower == "default_web_browser":
        _resolve_and_launch_browser(url=None)
        return
    if lower in _BROWSER_ALIASES:
        _check_browser_permission()
        for cand in _BROWSER_CANDIDATES[_BROWSER_ALIASES[lower]]:
            if _launch_browser_candidate(cand, url=None):
                return
        if shutil.which("gtk-launch") and " " not in s and "/" not in s and not s.startswith("-"):
            if _gtk_launch(s):
                return
        raise RuntimeError(f"application not found: {s}")
    if shutil.which(s):
        _spawn([s])
        return
    if shutil.which("gtk-launch") and " " not in s and "/" not in s and not s.startswith("-"):
        if _gtk_launch(s):
            return
    raise RuntimeError(f"application not found: {s}")

def _hypr_windows():
    if not shutil.which("hyprctl"):
        return None
    try:
        shown = {c["address"] for c in json.loads(_run(["hyprctl", "clients", "-j"]).stdout) if c.get("mapped")}
        return shown, json.loads(_run(["hyprctl", "activewindow", "-j"]).stdout).get("address")
    except Exception:
        return None

# Wait briefly for a new/focused window so the follow-up screenshot shows the launched app.
def _await_window(before, timeout=2.5):
    end = time.monotonic() + timeout
    while before is not None and time.monotonic() < end:
        now = _hypr_windows()
        if now is not None and (now[0] - before[0] or now[1] != before[1]):
            time.sleep(0.35)
            return
        time.sleep(0.1)

def launch_desktop(desktop_id):
    if not shutil.which("gtk-launch"):
        raise RuntimeError("gtk-launch not found")
    before = _hypr_windows()
    if not _gtk_launch(desktop_id):
        raise RuntimeError(f"application could not be opened: {desktop_id}")
    _await_window(before)

def open_application(name):
    return open_app(name)

def screenshot():
    if shutil.which("grim"):
        _run(["grim", _SHOT_PATH])
    elif shutil.which("import"):
        _run(["import", "-window", "root", _SHOT_PATH])
    return _SHOT_PATH

def observe_window():
    if shutil.which("hyprctl"):
        r = _run(["hyprctl", "activewindow", "-j"])
        return r.stdout
    return ""

read_screen = observe_window
read_som = observe_window
handleClick = click
handleType = type_text
handleMove = move_to
handleWait = wait
handleTakeScreenshot = screenshot
`
}

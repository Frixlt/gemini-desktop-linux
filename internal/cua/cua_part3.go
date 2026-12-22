package cua

import (
	"fmt"
)

func buildPythonPrelude(shotPath string) string {
	return fmt.Sprintf(`import os, subprocess, time, shutil, json, socket, struct

_SHOT_PATH = %q

def _run(cmd):
    return subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)

def _wl_str(s):
    b = s.encode("utf-8") + b"\x00"
    pad = (4 - (len(b) %% 4)) %% 4
    return struct.pack("<I", len(b)) + b + (b"\x00" * pad)

def _wl_msg(oid, op, payload=b""):
    size = 8 + len(payload)
    return struct.pack("<II", oid, (size << 16) | op) + payload

class _WlrVirtualPointer:
    def __init__(self):
        runtime = os.environ.get("XDG_RUNTIME_DIR", f"/run/user/{os.getuid()}")
        disp = os.environ.get("WAYLAND_DISPLAY", "")
        if not disp:
            raise RuntimeError("WAYLAND_DISPLAY not set")
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.settimeout(3.0)
        self.sock.connect(os.path.join(runtime, disp))
        self.next_id = 2
        reg_id = self._alloc_id()
        cb_id = self._alloc_id()
        self.sock.sendall(
            _wl_msg(1, 1, struct.pack("<I", reg_id))
            + _wl_msg(1, 0, struct.pack("<I", cb_id))
        )
        self.globals = {}
        self._read_until_callback(reg_id, cb_id)
        if "zwlr_virtual_pointer_manager_v1" not in self.globals:
            self.sock.close()
            raise RuntimeError("zwlr_virtual_pointer_manager_v1 not supported")
        mgr_name, mgr_ver = self.globals["zwlr_virtual_pointer_manager_v1"]
        self.mgr_id = self._alloc_id()
        bind_payload = (
            struct.pack("<I", mgr_name)
            + _wl_str("zwlr_virtual_pointer_manager_v1")
            + struct.pack("<II", min(mgr_ver, 2), self.mgr_id)
        )
        self.ptr_id = self._alloc_id()
        create_payload = struct.pack("<II", 0, self.ptr_id)
        self.sock.sendall(
            _wl_msg(reg_id, 0, bind_payload) + _wl_msg(self.mgr_id, 0, create_payload)
        )
        self.sync()
        self._last_x = 0
        self._last_y = 0

    def _alloc_id(self):
        i = self.next_id
        self.next_id += 1
        return i

    def _read_until_callback(self, reg_id, cb_id):
        buf = b""
        while True:
            chunk = self.sock.recv(4096)
            if not chunk:
                break
            buf += chunk
            malformed = False
            while len(buf) >= 8:
                oid, sz_op = struct.unpack("<II", buf[:8])
                sz, op = sz_op >> 16, sz_op & 0xFFFF
                if sz < 8:
                    malformed = True
                    break
                if len(buf) < sz:
                    break
                payload = buf[8:sz]
                buf = buf[sz:]
                if oid == reg_id and op == 0:
                    name, slen = struct.unpack("<II", payload[:8])
                    iface = payload[8 : 8 + slen - 1].decode("utf-8", "replace")
                    ver_off = 8 + ((slen + 3) & ~3)
                    ver = struct.unpack("<I", payload[ver_off : ver_off + 4])[0]
                    self.globals[iface] = (name, ver)
                elif oid == cb_id and op == 0:
                    return
            if malformed:
                break

    def sync(self):
        cb_id = self._alloc_id()
        self.sock.sendall(_wl_msg(1, 0, struct.pack("<I", cb_id)))
        self._read_until_callback(-1, cb_id)

    def _ts(self):
        return int(time.monotonic() * 1000) & 0xFFFFFFFF

    def _bounds(self):
        if shutil.which("hyprctl"):
            r = _run(["hyprctl", "monitors", "-j"])
            if r.returncode == 0 and r.stdout.strip():
                mons = json.loads(r.stdout)
                if mons:
                    def _safe_scale(m):
                        try:
                            sc = float(m.get("scale", 1.0))
                        except (TypeError, ValueError):
                            return 1.0
                        return sc if sc > 0 else 1.0
                    min_x = min(m["x"] for m in mons)
                    min_y = min(m["y"] for m in mons)
                    max_x = max(m["x"] + int(round(m["width"] / _safe_scale(m))) for m in mons)
                    max_y = max(m["y"] + int(round(m["height"] / _safe_scale(m))) for m in mons)
                    return min_x, min_y, max(1, max_x - min_x), max(1, max_y - min_y)
        return 0, 0, 1920, 1080

    def move_abs(self, x, y):
        min_x, min_y, w, h = self._bounds()
        lx = max(0, min(w - 1, int(x) - min_x))
        ly = max(0, min(h - 1, int(y) - min_y))
        self._last_x = int(x)
        self._last_y = int(y)
        self.sock.sendall(
            _wl_msg(self.ptr_id, 1, struct.pack("<IIIII", self._ts(), lx, ly, w, h))
            + _wl_msg(self.ptr_id, 4)
        )
        self.sync()

    def button(self, code, pressed):
        self.sock.sendall(
            _wl_msg(self.ptr_id, 2, struct.pack("<III", self._ts(), code, 1 if pressed else 0))
            + _wl_msg(self.ptr_id, 4)
        )
        self.sync()

    def scroll(self, dx, dy):
        for axis, delta in ((0, dy), (1, dx)):
            if not delta:
                continue
            steps = max(1, min(20, abs(int(delta))))
            step_px = 15 if delta > 0 else -15
            disc = 1 if delta > 0 else -1
            val_fixed = int(step_px * 256)
            for _ in range(steps):
                self.sock.sendall(
                    _wl_msg(self.ptr_id, 5, struct.pack("<I", 0))
                    + _wl_msg(self.ptr_id, 7, struct.pack("<IIii", self._ts(), axis, val_fixed, disc))
                    + _wl_msg(self.ptr_id, 4)
                )
                self.sync()
                time.sleep(0.03)

_WLR_PTR = None
_WLR_INIT_FAILED = False

def _get_wlr_ptr():
    global _WLR_PTR, _WLR_INIT_FAILED
    if _WLR_PTR is not None:
        return _WLR_PTR
    if _WLR_INIT_FAILED:
        return None
    try:
        _WLR_PTR = _WlrVirtualPointer()
        return _WLR_PTR
    except Exception:
        _WLR_INIT_FAILED = True
        return None

_BTN_LINUX = {"left": 272, "right": 273, "middle": 274}
_MOD_ALIAS = {
    "cmd": "super", "command": "super", "meta": "super", "win": "super", "super": "super", "logo": "super",
    "ctrl": "ctrl", "control": "ctrl",
    "alt": "alt", "opt": "alt", "option": "alt",
    "shift": "shift",
}
_KEY_ALIAS = {
    "enter": "Return", "return": "Return", "esc": "Escape", "escape": "Escape",
    "tab": "Tab", "space": "space", "backspace": "BackSpace", "delete": "Delete",
    "up": "Up", "down": "Down", "left": "Left", "right": "Right",
    "home": "Home", "end": "End", "pageup": "Page_Up", "pagedown": "Page_Down",
}

def _norm_key(k):
    s = str(k).strip()
    return _KEY_ALIAS.get(s.lower(), s)

def _screen_bounds():
    vp = _get_wlr_ptr()
    if vp is not None:
        return vp._bounds()
    if shutil.which("hyprctl"):
        r = _run(["hyprctl", "monitors", "-j"])
        if r.returncode == 0 and r.stdout.strip():
            try:
                mons = json.loads(r.stdout)
                if mons:
                    def _sc(m):
                        try:
                            sc = float(m.get("scale", 1.0))
                            return sc if sc > 0 else 1.0
                        except (TypeError, ValueError):
                            return 1.0
                    min_x = min(m["x"] for m in mons)
                    min_y = min(m["y"] for m in mons)
                    max_x = max(m["x"] + int(round(m["width"] / _sc(m))) for m in mons)
                    max_y = max(m["y"] + int(round(m["height"] / _sc(m))) for m in mons)
                    return min_x, min_y, max(1, max_x - min_x), max(1, max_y - min_y)
            except Exception:
                pass
    if shutil.which("xdotool"):
        r = _run(["xdotool", "getdisplaygeometry"])
        if r.returncode == 0 and r.stdout.strip():
            parts = r.stdout.strip().split()
            if len(parts) >= 2 and parts[0].isdigit() and parts[1].isdigit():
                return 0, 0, max(1, int(parts[0])), max(1, int(parts[1]))
    return 0, 0, 1920, 1080

def norm_to_abs(nx, ny):
    min_x, min_y, w, h = _screen_bounds()
    cx = max(0.0, min(999.0, float(nx)))
    cy = max(0.0, min(999.0, float(ny)))
    ax = min_x + int(round((cx / 999.0) * max(1, w - 1)))
    ay = min_y + int(round((cy / 999.0) * max(1, h - 1)))
    return ax, ay

def move_to(x, y):
    vp = _get_wlr_ptr()
    if vp is not None:
        vp.move_abs(x, y)
        return
    if shutil.which("xdotool"):
        _run(["xdotool", "mousemove", str(int(x)), str(int(y))])
    elif shutil.which("ydotool"):
        _run(["ydotool", "mousemove", "--absolute", "-x", str(int(x)), "-y", str(int(y))])

def click(x=None, y=None, button="left"):
    b_name = str(button).lower()
    vp = _get_wlr_ptr()
    if vp is not None:
        if x is not None and y is not None:
            vp.move_abs(x, y)
            time.sleep(0.05)
        code = _BTN_LINUX.get(b_name, 272)
        vp.button(code, True)
        time.sleep(0.04)
        vp.button(code, False)
        return
    if x is not None and y is not None:
        move_to(x, y)
        time.sleep(0.05)
    btn_map = {"left": "1", "middle": "2", "right": "3"}
    b = btn_map.get(b_name, "1")
    if shutil.which("ydotool"):
        code_map = {"1": "0xC0", "2": "0xC2", "3": "0xC1"}
        _run(["ydotool", "click", code_map.get(b, "0xC0")])
    elif shutil.which("xdotool"):
        _run(["xdotool", "click", b])

def double_click(x=None, y=None):
    click(x, y, "left")
    time.sleep(0.08)
    click(None, None, "left")

def triple_click(x=None, y=None):
    click(x, y, "left")
    time.sleep(0.07)
    click(None, None, "left")
    time.sleep(0.07)
    click(None, None, "left")

def right_click(x=None, y=None):
    click(x, y, "right")

def middle_click(x=None, y=None):
    click(x, y, "middle")

def mouse_down(x=None, y=None, button="left"):
    b_name = str(button).lower()
    vp = _get_wlr_ptr()
    if vp is not None:
        if x is not None and y is not None:
            vp.move_abs(x, y)
            time.sleep(0.04)
        vp.button(_BTN_LINUX.get(b_name, 272), True)
        return
    if x is not None and y is not None:
        move_to(x, y)
        time.sleep(0.04)
    btn_map = {"left": "1", "middle": "2", "right": "3"}
    b = btn_map.get(b_name, "1")
    if shutil.which("ydotool"):
        down_map = {"1": "0x40", "2": "0x42", "3": "0x41"}
        _run(["ydotool", "click", down_map.get(b, "0x40")])
    elif shutil.which("xdotool"):
        _run(["xdotool", "mousedown", b])

def mouse_up(x=None, y=None, button="left"):
    b_name = str(button).lower()
    vp = _get_wlr_ptr()
    if vp is not None:
        if x is not None and y is not None:
            vp.move_abs(x, y)
            time.sleep(0.04)
        vp.button(_BTN_LINUX.get(b_name, 272), False)
        return
    if x is not None and y is not None:
        move_to(x, y)
        time.sleep(0.04)
    btn_map = {"left": "1", "middle": "2", "right": "3"}
    b = btn_map.get(b_name, "1")
    if shutil.which("ydotool"):
        up_map = {"1": "0x80", "2": "0x82", "3": "0x81"}
        _run(["ydotool", "click", up_map.get(b, "0x80")])
    elif shutil.which("xdotool"):
        _run(["xdotool", "mouseup", b])

def drag_to(x, y, button="left", start_x=None, start_y=None):
    b_name = str(button).lower()
    vp = _get_wlr_ptr()
    if vp is not None:
        if start_x is not None and start_y is not None:
            vp.move_abs(start_x, start_y)
            time.sleep(0.04)
        sx, sy = vp._last_x, vp._last_y
        code = _BTN_LINUX.get(b_name, 272)
        vp.button(code, True)
        time.sleep(0.04)
        steps = 6
        for i in range(1, steps + 1):
            nx = sx + (int(x) - sx) * i // steps
            ny = sy + (int(y) - sy) * i // steps
            vp.move_abs(nx, ny)
            time.sleep(0.02)
        vp.button(code, False)
        return
    btn_map = {"left": "1", "middle": "2", "right": "3"}
    b = btn_map.get(b_name, "1")
    if start_x is not None and start_y is not None:
        move_to(start_x, start_y)
        time.sleep(0.04)
    if shutil.which("ydotool"):
        down_map = {"1": "0x40", "2": "0x42", "3": "0x41"}
        up_map = {"1": "0x80", "2": "0x82", "3": "0x81"}
        _run(["ydotool", "click", down_map.get(b, "0x40")])
        time.sleep(0.05)
        move_to(x, y)
        time.sleep(0.05)
        _run(["ydotool", "click", up_map.get(b, "0x80")])
    elif shutil.which("xdotool"):
        _run(["xdotool", "mousedown", b, "mousemove", "--sync", str(int(x)), str(int(y)), "mouseup", b])
    else:
        move_to(x, y)
`, shotPath) + pythonPreludeTail()
}

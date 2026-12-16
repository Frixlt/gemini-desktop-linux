#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CLIENT_GO="$ROOT_DIR/internal/robin/client.go"
BASELINE_JSON="$ROOT_DIR/scripts/upstream-baseline.json"

DMG_URL="https://dl.google.com/release2/j33ro/release/Gemini.dmg"
OMAHA_URL="https://update.googleapis.com/service/update2/json"
APP_ID="com.google.GeminiMacOS"
CHANNEL="m1-prod"

MODE_JSON=0
MODE_GH_OUTPUT=0
MODE_EXIT_CODE=0
FETCH_HEADERS=0

for arg in "$@"; do
  case "$arg" in
    --json) MODE_JSON=1; FETCH_HEADERS=1 ;;
    --github-output) MODE_GH_OUTPUT=1; FETCH_HEADERS=1 ;;
    --headers) FETCH_HEADERS=1 ;;
    --exit-code) MODE_EXIT_CODE=1 ;;
    -h|--help)
      cat <<'EOF'
Usage: ./scripts/upstream-check.sh [--json] [--headers] [--github-output] [--exit-code]

Lightweight (~1KB) Google Update (Omaha) version check for macOS Gemini.app.
Compares the latest m1-prod release against AppVersion in internal/robin/client.go.

Options:
  --json           Print machine-readable JSON output (includes DMG HTTP headers)
  --headers        Also fetch HEAD metadata (ETag, Last-Modified, Content-Length) from official DMG
  --github-output  Append outputs to $GITHUB_OUTPUT (for GitHub Actions)
  --exit-code      Exit with code 10 if a newer upstream version is available, 0 otherwise
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 2
      ;;
  esac
done

exec python3 - "$CLIENT_GO" "$BASELINE_JSON" "$DMG_URL" "$OMAHA_URL" "$APP_ID" "$CHANNEL" "$MODE_JSON" "$MODE_GH_OUTPUT" "$MODE_EXIT_CODE" "$FETCH_HEADERS" <<'PY'
import json
import os
import re
import sys
import urllib.request

(
    client_go,
    baseline_json,
    dmg_url,
    omaha_url,
    app_id,
    channel,
    mode_json,
    mode_gh_output,
    mode_exit_code,
    fetch_headers,
) = sys.argv[1:]

mode_json = mode_json == "1"
mode_gh_output = mode_gh_output == "1"
mode_exit_code = mode_exit_code == "1"
fetch_headers = fetch_headers == "1"

def read_current_version() -> str:
    if os.path.exists(client_go):
        text = open(client_go, "r", encoding="utf-8").read()
        m = re.search(r'AppVersion\s*=\s*"([^"]+)"', text)
        if m:
            return m.group(1)
    if os.path.exists(baseline_json):
        try:
            data = json.load(open(baseline_json, "r", encoding="utf-8"))
            if data.get("version"):
                return str(data["version"])
        except Exception:
            pass
    return "0.0.0.0"

def parse_ver(v: str):
    parts = []
    for tok in re.split(r"[^0-9]+", v.strip()):
        if tok:
            parts.append(int(tok))
    return tuple(parts) if parts else (0,)

def query_omaha():
    payload = json.dumps({
        "request": {
            "@os": "mac",
            "@updater": "updater",
            "acceptformat": "crx3,puff",
            "os": {"arch": "arm64", "platform": "mac", "version": "15.4.0"},
            "protocol": "3.1",
            "updaterversion": "134.0.6998.0",
            "app": [{
                "appid": app_id,
                "ap": channel,
                "version": "1.0.0.0",
                "updatecheck": {},
            }],
        }
    }).encode("utf-8")
    req = urllib.request.Request(
        omaha_url,
        data=payload,
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=15) as resp:
        raw = resp.read().decode("utf-8", "replace")
    clean = raw.lstrip(")]}'\n ")
    obj = json.loads(clean)
    app = (obj.get("response") or {}).get("app", [{}])[0]
    uc = app.get("updatecheck") or {}
    manifest = uc.get("manifest") or {}
    urls = [u.get("codebase", "") for u in (uc.get("urls") or {}).get("url", []) if u.get("codebase")]
    https_urls = [u for u in urls if u.startswith("https://")]
    codebase = https_urls[0] if https_urls else (urls[0] if urls else "")
    return uc.get("status", "unknown"), str(manifest.get("version") or ""), codebase

def head_dmg():
    req = urllib.request.Request(dmg_url, method="HEAD")
    with urllib.request.urlopen(req, timeout=15) as resp:
        return {
            "etag": resp.headers.get("ETag", ""),
            "last_modified": resp.headers.get("Last-Modified", ""),
            "content_length": int(resp.headers.get("Content-Length", "0") or 0),
        }

current_ver = read_current_version()
status, latest_ver, codebase_url = query_omaha()
if status != "ok" or not latest_ver:
    print(f"[ERROR] Omaha update check failed (status={status}, version={latest_ver})", file=sys.stderr)
    sys.exit(1)

update_available = parse_ver(latest_ver) > parse_ver(current_ver)
dmg_meta = {"etag": "", "last_modified": "", "content_length": 0}
if fetch_headers:
    try:
        dmg_meta = head_dmg()
    except Exception as e:
        print(f"[WARN] DMG HEAD request failed: {e}", file=sys.stderr)

result = {
    "app_id": app_id,
    "channel": channel,
    "current_version": current_ver,
    "latest_version": latest_ver,
    "update_available": update_available,
    "codebase_url": codebase_url,
    "dmg_url": dmg_url,
    "dmg_etag": dmg_meta["etag"],
    "dmg_last_modified": dmg_meta["last_modified"],
    "dmg_content_length": dmg_meta["content_length"],
}

if mode_gh_output:
    gh_out = os.environ.get("GITHUB_OUTPUT")
    lines = [
        f"current_version={current_ver}",
        f"latest_version={latest_ver}",
        f"update_available={'true' if update_available else 'false'}",
        f"codebase_url={codebase_url}",
        f"dmg_url={dmg_url}",
        f"dmg_etag={dmg_meta['etag']}",
        f"dmg_last_modified={dmg_meta['last_modified']}",
    ]
    if gh_out:
        with open(gh_out, "a", encoding="utf-8") as f:
            for line in lines:
                f.write(line + "\n")
    else:
        for line in lines:
            print(line)

if mode_json:
    print(json.dumps(result, ensure_ascii=False, indent=2))
elif not mode_gh_output:
    state = "UPDATE AVAILABLE" if update_available else "UP TO DATE"
    print(f"[{state}] current={current_ver} latest={latest_ver} channel={channel}")
    if fetch_headers and dmg_meta["last_modified"]:
        print(f"  dmg_last_modified={dmg_meta['last_modified']} etag={dmg_meta['etag']} bytes={dmg_meta['content_length']}")
    if update_available:
        print(f"  next: ./scripts/upstream-diff.sh")

if mode_exit_code and update_available:
    sys.exit(10)
PY

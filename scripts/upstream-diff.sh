#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BASELINE_PUBLIC_JSON="$ROOT_DIR/scripts/upstream-baseline.json"
CACHE_DIR="${GEMINI_UPSTREAM_CACHE_DIR:-$HOME/.cache/gemini-remote-linux/upstream-baselines}"
DMG_URL="https://dl.google.com/release2/j33ro/release/Gemini.dmg"

DMG_PATH=""
BASE_VERSION=""
REPORT_PATH=""
SAVE_BASELINE=0
KEEP_TMP=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dmg)
      DMG_PATH="${2:-}"
      shift 2
      ;;
    --base)
      BASE_VERSION="${2:-}"
      shift 2
      ;;
    --report)
      REPORT_PATH="${2:-}"
      shift 2
      ;;
    --init-baseline|--save-baseline)
      SAVE_BASELINE=1
      shift
      ;;
    --keep-tmp)
      KEEP_TMP=1
      shift
      ;;
    -h|--help)
      cat <<'EOF'
Usage: ./scripts/upstream-diff.sh [options]

Downloads (or uses a local) macOS Gemini.dmg, extracts protocol/tool/lproj metadata,
saves a local detailed snapshot under ~/.cache/gemini-remote-linux/upstream-baselines/<ver>/,
and prints a Markdown diff report against the previous baseline.

Options:
  --dmg <path>         Use an existing local Gemini.dmg instead of downloading
  --base <version>     Compare against a specific cached baseline version
  --report <path>      Also write the Markdown diff report to <path>
  --save-baseline      Update scripts/upstream-baseline.json (safe public metadata only)
  --init-baseline      Alias for --save-baseline
  --keep-tmp           Keep temporary extraction directory for manual inspection
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 2
      ;;
  esac
done

SEVENZ=""
for cand in 7z 7zz 7za; do
  if command -v "$cand" >/dev/null 2>&1; then
    SEVENZ="$cand"
    break
  fi
done
if [[ -z "$SEVENZ" ]]; then
  echo "[ERROR] 7z (p7zip / 7zip) is required to extract Gemini.dmg" >&2
  exit 1
fi

mkdir -p "$CACHE_DIR"
TMP_DIR="$(mktemp -d /tmp/gemini-upstream-diff.XXXXXX)"
cleanup() {
  if [[ "$KEEP_TMP" -eq 0 ]]; then
    rm -rf "$TMP_DIR"
  else
    echo "[INFO] Kept temporary directory: $TMP_DIR" >&2
  fi
}
trap cleanup EXIT

CHECK_JSON="$("$ROOT_DIR/scripts/upstream-check.sh" --json 2>/dev/null || echo '{}')"

if [[ -z "$DMG_PATH" ]]; then
  DMG_PATH="$TMP_DIR/Gemini.dmg"
  echo "[1/3] Downloading official Gemini.dmg..." >&2
  curl -fsSL -o "$DMG_PATH" "$DMG_URL"
else
  echo "[1/3] Using local DMG: $DMG_PATH" >&2
fi

echo "[2/3] Extracting Info.plist, main binary, tool schemas, and lproj strings..." >&2
"$SEVENZ" x -y -o"$TMP_DIR/extract" "$DMG_PATH" \
  "*/Gemini.app/Contents/Info.plist" \
  "*/Gemini.app/Contents/MacOS/Gemini" \
  "*/Gemini.app/Contents/Resources/FirstPartyToolSchemas.bundle/*" \
  "*/Gemini.app/Contents/Resources/ko.lproj/*" \
  "*/Gemini.app/Contents/Resources/en.lproj/*" >/dev/null

echo "[3/3] Analyzing snapshot and generating diff report..." >&2
python3 - "$TMP_DIR/extract" "$CACHE_DIR" "$BASELINE_PUBLIC_JSON" "$BASE_VERSION" "$REPORT_PATH" "$SAVE_BASELINE" "$CHECK_JSON" <<'PY'
import glob
import json
import os
import plistlib
import re
import sys
from datetime import datetime, timezone

(
    extract_dir,
    cache_dir,
    public_json_path,
    base_version_arg,
    report_path,
    save_baseline_str,
    check_json_str,
) = sys.argv[1:]
save_baseline = save_baseline_str == "1"

try:
    check_meta = json.loads(check_json_str) if check_json_str.strip() else {}
except Exception:
    check_meta = {}

plist_files = glob.glob(os.path.join(extract_dir, "**", "Gemini.app", "Contents", "Info.plist"), recursive=True)
if not plist_files:
    print("[ERROR] Info.plist not found in extracted DMG", file=sys.stderr)
    sys.exit(1)

app_contents = os.path.dirname(plist_files[0])
pl = plistlib.load(open(plist_files[0], "rb"))
version = str(pl.get("CFBundleShortVersionString") or pl.get("CFBundleVersion") or "unknown")
bundle_id = str(pl.get("CFBundleIdentifier") or "com.google.GeminiMacOS")
channel = str(pl.get("KSChannelID") or "m1-prod")

bin_path = os.path.join(app_contents, "MacOS", "Gemini")
bin_data = open(bin_path, "rb").read() if os.path.exists(bin_path) else b""

# 1. RPC paths (/$rpc/...)
rpc_paths = sorted(set(
    m.decode("ascii", "ignore")
    for m in re.findall(rb'/\$rpc/[A-Za-z0-9_./]+', bin_data)
))

# 2. FEATURE_MODE_* constants
feature_modes = sorted(set(
    m.decode("ascii", "ignore")
    for m in re.findall(rb'FEATURE_MODE_[A-Z0-9_]+', bin_data)
))

# 3. FirstPartyToolSchemas.bundle operations/files
tool_schemas = {}
schema_files = sorted(glob.glob(os.path.join(app_contents, "Resources", "FirstPartyToolSchemas.bundle", "**", "*.json"), recursive=True))
for sf in schema_files:
    rel = os.path.relpath(sf, os.path.join(app_contents, "Resources", "FirstPartyToolSchemas.bundle"))
    try:
        j = json.load(open(sf, "r", encoding="utf-8"))
        ops = set()
        def walk(node):
            if isinstance(node, dict):
                if "name" in node and isinstance(node["name"], str) and ("description" in node or "parameters" in node):
                    ops.add(node["name"])
                for v in node.values():
                    walk(v)
            elif isinstance(node, list):
                for item in node:
                    walk(item)
        walk(j)
        tool_schemas[rel] = sorted(ops)
    except Exception:
        tool_schemas[rel] = []

# 4. ko.lproj / en.lproj Localizable.strings keys
def load_lproj_strings(lang: str):
    out = {}
    for p in sorted(glob.glob(os.path.join(app_contents, "Resources", f"{lang}.lproj", "*.strings"))):
        try:
            d = plistlib.load(open(p, "rb"))
            if isinstance(d, dict):
                for k, v in d.items():
                    if isinstance(k, str) and isinstance(v, str):
                        out[k] = v
        except Exception:
            try:
                txt = open(p, "r", encoding="utf-8", errors="ignore").read()
                for km, vm in re.findall(r'"([^"]+)"\s*=\s*"([^"]*)"\s*;', txt):
                    out[km] = vm
            except Exception:
                pass
    return out

ko_strings = load_lproj_strings("ko")
en_strings = load_lproj_strings("en")

# Save detailed snapshot locally (untracked cache dir, never committed to public repo)
snap_dir = os.path.join(cache_dir, version)
os.makedirs(snap_dir, exist_ok=True)
with open(os.path.join(snap_dir, "rpc_paths.txt"), "w", encoding="utf-8") as f:
    f.write("\n".join(rpc_paths) + ("\n" if rpc_paths else ""))
with open(os.path.join(snap_dir, "feature_modes.txt"), "w", encoding="utf-8") as f:
    f.write("\n".join(feature_modes) + ("\n" if feature_modes else ""))
with open(os.path.join(snap_dir, "tool_schemas.json"), "w", encoding="utf-8") as f:
    json.dump(tool_schemas, f, ensure_ascii=False, indent=2, sort_keys=True)
with open(os.path.join(snap_dir, "ko_strings.json"), "w", encoding="utf-8") as f:
    json.dump(ko_strings, f, ensure_ascii=False, indent=2, sort_keys=True)
with open(os.path.join(snap_dir, "en_strings.json"), "w", encoding="utf-8") as f:
    json.dump(en_strings, f, ensure_ascii=False, indent=2, sort_keys=True)

public_meta = {
    "version": version,
    "bundle_id": bundle_id,
    "channel": channel,
    "min_macos": str(pl.get("LSMinimumSystemVersion") or ""),
    "dmg_url": check_meta.get("dmg_url") or "https://dl.google.com/release2/j33ro/release/Gemini.dmg",
    "dmg_etag": check_meta.get("dmg_etag") or "",
    "dmg_last_modified": check_meta.get("dmg_last_modified") or "",
    "dmg_content_length": check_meta.get("dmg_content_length") or 0,
    "counts": {
        "rpc_paths": len(rpc_paths),
        "feature_modes": len(feature_modes),
        "tool_schema_files": len(tool_schemas),
        "tool_operations": {k: len(v) for k, v in tool_schemas.items()},
        "ko_lproj_strings": len(ko_strings),
        "en_lproj_strings": len(en_strings),
    },
    "updated_at_utc": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
}
with open(os.path.join(snap_dir, "meta.json"), "w", encoding="utf-8") as f:
    json.dump(public_meta, f, ensure_ascii=False, indent=2)

# Determine previous baseline version for diff
def parse_ver(v: str):
    parts = [int(x) for x in re.split(r"[^0-9]+", v) if x]
    return tuple(parts) if parts else (0,)

base_ver = base_version_arg.strip()
if not base_ver and os.path.exists(public_json_path):
    try:
        prev_pub = json.load(open(public_json_path, "r", encoding="utf-8"))
        cand = str(prev_pub.get("version") or "")
        if cand and cand != version and os.path.isdir(os.path.join(cache_dir, cand)):
            base_ver = cand
    except Exception:
        pass
if not base_ver:
    cached = [
        d for d in os.listdir(cache_dir)
        if d != version and os.path.isdir(os.path.join(cache_dir, d)) and os.path.exists(os.path.join(cache_dir, d, "meta.json"))
    ]
    if cached:
        cached.sort(key=parse_ver)
        base_ver = cached[-1]

lines = []
lines.append(f"# Gemini macOS Upstream Diff Report (`{version}`)")
lines.append("")
lines.append(f"- **Target Version**: `{version}` (`{bundle_id}`, channel `{channel}`)")
if public_meta["dmg_last_modified"]:
    lines.append(f"- **DMG Metadata**: `Last-Modified: {public_meta['dmg_last_modified']}`, `ETag: {public_meta['dmg_etag']}`")
lines.append(f"- **Local Snapshot**: `{snap_dir}`")
lines.append(f"- **Summary Counts**: RPC `{len(rpc_paths)}`, FeatureModes `{len(feature_modes)}`, ToolSchemas `{len(tool_schemas)}` files, `ko.lproj` `{len(ko_strings)}` strings")
lines.append("")

if not base_ver or not os.path.isdir(os.path.join(cache_dir, base_ver)):
    lines.append("## Baseline Initialized")
    lines.append("")
    lines.append(f"No prior local baseline found in `{cache_dir}`. Saved `{version}` as the initial detailed baseline.")
    if tool_schemas:
        lines.append("")
        lines.append("### Tool Schema Operations")
        for k, ops in tool_schemas.items():
            lines.append(f"- `{k}`: {len(ops)} ops")
else:
    base_dir = os.path.join(cache_dir, base_ver)
    lines.append(f"## Diff vs Baseline `{base_ver}`")
    lines.append("")

    def read_lines(p):
        if not os.path.exists(p):
            return set()
        return set(x.strip() for x in open(p, "r", encoding="utf-8") if x.strip())

    def read_json(p):
        if not os.path.exists(p):
            return {}
        return json.load(open(p, "r", encoding="utf-8"))

    old_rpcs = read_lines(os.path.join(base_dir, "rpc_paths.txt"))
    new_rpcs = set(rpc_paths)
    added_rpcs = sorted(new_rpcs - old_rpcs)
    removed_rpcs = sorted(old_rpcs - new_rpcs)
    lines.append(f"### 1. RPC Paths (+{len(added_rpcs)} / -{len(removed_rpcs)})")
    if added_rpcs:
        for r in added_rpcs:
            lines.append(f"- `+ {r}`")
    if removed_rpcs:
        for r in removed_rpcs:
            lines.append(f"- `- {r}`")
    if not added_rpcs and not removed_rpcs:
        lines.append("- No changes.")
    lines.append("")

    old_fms = read_lines(os.path.join(base_dir, "feature_modes.txt"))
    new_fms = set(feature_modes)
    added_fms = sorted(new_fms - old_fms)
    removed_fms = sorted(old_fms - new_fms)
    lines.append(f"### 2. Feature Modes (+{len(added_fms)} / -{len(removed_fms)})")
    for x in added_fms:
        lines.append(f"- `+ {x}`")
    for x in removed_fms:
        lines.append(f"- `- {x}`")
    if not added_fms and not removed_fms:
        lines.append("- No changes.")
    lines.append("")

    old_tools = read_json(os.path.join(base_dir, "tool_schemas.json"))
    lines.append("### 3. FirstPartyToolSchemas")
    any_tool_diff = False
    for k in sorted(set(old_tools.keys()) | set(tool_schemas.keys())):
        o_set = set(old_tools.get(k, []))
        n_set = set(tool_schemas.get(k, []))
        add_ops = sorted(n_set - o_set)
        rem_ops = sorted(o_set - n_set)
        if add_ops or rem_ops:
            any_tool_diff = True
            lines.append(f"- `{k}` (+{len(add_ops)} / -{len(rem_ops)}): added={add_ops}, removed={rem_ops}")
    if not any_tool_diff:
        lines.append("- No changes.")
    lines.append("")

    old_ko = read_json(os.path.join(base_dir, "ko_strings.json"))
    added_ko = sorted(set(ko_strings.keys()) - set(old_ko.keys()))
    lines.append(f"### 4. New `ko.lproj` UI Strings (+{len(added_ko)})")
    for k in added_ko[:40]:
        val = ko_strings[k].replace("\n", " ")[:100]
        lines.append(f"- `{k}`: {val}")
    if len(added_ko) > 40:
        lines.append(f"- ... and {len(added_ko) - 40} more (see `{snap_dir}/ko_strings.json`)")
    if not added_ko:
        lines.append("- No new keys.")
    lines.append("")

if save_baseline:
    with open(public_json_path, "w", encoding="utf-8") as f:
        json.dump(public_meta, f, ensure_ascii=False, indent=2)
        f.write("\n")
    lines.append(f"> Updated public baseline metadata: `{public_json_path}`")

report_text = "\n".join(lines) + "\n"
default_report_file = os.path.join(cache_dir, f"report-{version}.md")
with open(default_report_file, "w", encoding="utf-8") as f:
    f.write(report_text)
if report_path:
    with open(report_path, "w", encoding="utf-8") as f:
        f.write(report_text)

print(report_text, end="")
PY

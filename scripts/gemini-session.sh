#!/usr/bin/env bash
set -euo pipefail

# Multi-account / multi-window launcher for gemini-desktop-linux (up to 4+ simultaneous windows).
# Usage:
#   gemini-session 2              # start daemon (if needed) + open window for profile "2"
#   gemini-session 1 2 3 4        # open up to 4 account windows simultaneously (1 = default)
#   gemini-session --all          # open profiles: default, 2, 3, 4
#   gemini-session login 2        # sign in Google account for profile "2"
#   gemini-session list           # list configured profiles and status

BIN_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REMOTE_BIN="${GEMINI_REMOTE_BIN:-$(command -v gemini-remote || echo "$BIN_DIR/gemini-remote")}"
UI_BIN="${GEMINI_UI_BIN:-$(command -v gemini-ui || echo "$BIN_DIR/gemini-ui")}"
PROXY_RUN_BIN=""
if [[ "${GEMINI_NO_PROXY_RUN:-0}" != "1" ]]; then
  PROXY_RUN_BIN="${GEMINI_PROXY_RUN_BIN:-$(command -v proxy-run 2>/dev/null || ([ -x "$HOME/.local/bin/proxy-run" ] && echo "$HOME/.local/bin/proxy-run") || true)}"
fi

usage() {
  cat <<'EOF'
Usage:
  gemini-session <profile> [profile2 ...]   Launch one or more account windows simultaneously
  gemini-session --all                      Launch 4 windows (default, 2, 3, 4)
  gemini-session login <profile>            Sign in with Google for the given profile
  gemini-session list                       Show configured profiles and daemon status
  gemini-session stop <profile>             Stop background daemon for the given profile

Notes:
  Profile "1" or "default" uses the main ~/.config/gemini-remote config.
  Profiles "2", "3", "4" (or any name like "work") use ~/.config/gemini-remote/profiles/<name>.
  If proxy-run is installed, daemon/login commands are automatically launched through it
  (set GEMINI_NO_PROXY_RUN=1 to disable).
EOF
}

norm_profile() {
  local raw="${1:-}"
  if [[ -z "$raw" || "$raw" == "1" || "$raw" == "default" ]]; then
    echo "default"
  else
    echo "$raw"
  fi
}

socket_for_profile() {
  local prof="$1"
  local rt="${XDG_RUNTIME_DIR:-}"
  if [[ -n "$rt" && -d "$rt" ]]; then
    if [[ "$prof" == "default" ]]; then
      echo "$rt/gemini-remote.sock"
    else
      echo "$rt/gemini-remote-${prof}.sock"
    fi
  else
    local cfg="${XDG_CONFIG_HOME:-$HOME/.config}/gemini-remote"
    if [[ "$prof" == "default" ]]; then
      echo "$cfg/daemon.sock"
    else
      echo "$cfg/profiles/${prof}/daemon.sock"
    fi
  fi
}

ensure_daemon() {
  local prof="$1"
  local sock
  sock="$(socket_for_profile "$prof")"
  if [[ -S "$sock" ]]; then
    return 0
  fi

  local log_dir="${XDG_STATE_HOME:-$HOME/.local/state}/gemini-remote"
  mkdir -p "$log_dir"
  local cmd=("$REMOTE_BIN")
  if [[ -n "$PROXY_RUN_BIN" && -x "$PROXY_RUN_BIN" ]]; then
    cmd=("$PROXY_RUN_BIN" "$REMOTE_BIN")
  fi
  if [[ "$prof" == "default" ]]; then
    nohup "${cmd[@]}" serve >"$log_dir/daemon-default.log" 2>&1 </dev/null &
  else
    nohup "${cmd[@]}" --profile "$prof" serve >"$log_dir/daemon-${prof}.log" 2>&1 </dev/null &
  fi

  for _ in $(seq 1 30); do
    [[ -S "$sock" ]] && return 0
    sleep 0.1
  done
}

launch_profile() {
  local prof
  prof="$(norm_profile "$1")"
  ensure_daemon "$prof"
  if [[ "$prof" == "default" ]]; then
    nohup "$UI_BIN" >/dev/null 2>&1 </dev/null &
  else
    nohup "$UI_BIN" --profile "$prof" >/dev/null 2>&1 </dev/null &
  fi
}

if [[ $# -eq 0 ]]; then
  usage
  exit 0
fi

case "$1" in
  -h|--help)
    usage
    exit 0
    ;;
  list)
    exec "$REMOTE_BIN" profiles
    ;;
  login)
    if [[ $# -lt 2 ]]; then
      echo "Usage: gemini-session login <profile>" >&2
      exit 1
    fi
    prof="$(norm_profile "$2")"
    cmd=("$REMOTE_BIN")
    if [[ -n "$PROXY_RUN_BIN" && -x "$PROXY_RUN_BIN" ]]; then
      cmd=("$PROXY_RUN_BIN" "$REMOTE_BIN")
    fi
    if [[ "$prof" == "default" ]]; then
      exec "${cmd[@]}" login
    else
      exec "${cmd[@]}" --profile "$prof" login
    fi
    ;;
  stop)
    if [[ $# -lt 2 ]]; then
      echo "Usage: gemini-session stop <profile>" >&2
      exit 1
    fi
    prof="$(norm_profile "$2")"
    if [[ "$prof" == "default" ]]; then
      pkill -f "gemini-remote serve" 2>/dev/null || true
    else
      pkill -f "gemini-remote --profile ${prof} serve" 2>/dev/null || true
    fi
    ;;
  --all)
    for p in default 2 3 4; do
      launch_profile "$p"
    done
    ;;
  *)
    for p in "$@"; do
      launch_profile "$p"
    done
    ;;
esac

#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

RUN_FULL=0
if [[ "${1:-}" == "--full" ]]; then
  RUN_FULL=1
fi

if command -v rg >/dev/null 2>&1; then
  HAS_RG=1
elif command -v grep >/dev/null 2>&1; then
  HAS_RG=0
  echo "[WARN] ripgrep (rg) not found; falling back to grep -rnE." >&2
else
  echo "[ERROR] Neither rg nor grep is available; cannot run perf-guard checks." >&2
  exit 2
fi

search_lines() {
  local pattern="$1"
  local path="$2"
  shift 2
  if [[ "$HAS_RG" -eq 1 ]]; then
    rg -n "$pattern" "$path" "$@" || true
  else
    local grep_args=(-rnE)
    while [[ "$#" -gt 0 ]]; do
      case "$1" in
        --glob)
          shift
          local glob="$1"
          if [[ "$glob" == \!* ]]; then
            grep_args+=(--exclude="${glob#!}")
          else
            grep_args+=(--include="$glob")
          fi
          ;;
      esac
      shift || true
    done
    grep "${grep_args[@]}" -- "$pattern" "$path" || true
  fi
}

search_quiet() {
  local pattern="$1"
  local file="$2"
  if [[ "$HAS_RG" -eq 1 ]]; then
    rg -q "$pattern" "$file"
  else
    grep -qE -- "$pattern" "$file"
  fi
}

search_count() {
  local pattern="$1"
  local file="$2"
  if [[ "$HAS_RG" -eq 1 ]]; then
    local c
    c="$(rg -c "$pattern" "$file" || true)"
    echo "${c:-0}"
  else
    local c
    c="$(grep -cE -- "$pattern" "$file" || true)"
    echo "${c:-0}"
  fi
}

violations=0

report_violation() {
  local rule="$1"
  local msg="$2"
  local detail="${3:-}"
  echo "[FAIL][$rule] $msg" >&2
  if [[ -n "$detail" ]]; then
    echo "$detail" | sed 's/^/  /' >&2
  fi
  violations=$((violations + 1))
}

# [UI-01] Disallow unfiltered event::listen()
if hits="$(search_lines '\bevent::listen\s*\(' ui/src/)" && [[ -n "$hits" ]]; then
  report_violation "UI-01" "Unfiltered event::listen() is forbidden — use event::listen_with to filter only the events you need." "$hits"
fi

# [UI-02] Disallow cloning large body strings (raw_text, content, output) directly into CopyText
if hits="$(search_lines 'Message::CopyText\([^)]*(\.raw_text|\.content|\.output)\.clone\(\)' ui/src/)" && [[ -n "$hits" ]]; then
  report_violation "UI-02" "Do not clone raw_text/content/output directly into CopyText — use an index-based deferred copy message." "$hits"
fi

# [UI-03] Every canvas::Program impl in ui/src/**/*.rs must use canvas::Cache (.cache.draw)
ui03_bad=""
while IFS= read -r rs_file; do
  [[ -f "$rs_file" ]] || continue
  prog_cnt="$(search_count 'impl(<[^>]*>)?[[:space:]]+canvas::Program' "$rs_file")"
  if [[ "$prog_cnt" -gt 0 ]]; then
    cache_cnt="$(search_count 'self\.cache\.draw\(' "$rs_file")"
    if [[ "$prog_cnt" -gt "$cache_cnt" ]]; then
      ui03_bad+="${rs_file}: Program=${prog_cnt}, cache.draw=${cache_cnt}"$'\n'
    fi
  fi
done < <(find ui/src -type f -name '*.rs')
if [[ -n "$ui03_bad" ]]; then
  report_violation "UI-03" "Found canvas::Program without canvas::Cache (self.cache.draw) in ui/src/." "${ui03_bad%$'\n'}"
fi

# [UI-04] Prevent growth of direct svg::Handle::from_memory calls across ui/src/*.rs
if hits="$(search_lines 'svg::Handle::from_memory\(' ui/src/ --glob '!icons.rs')" && [[ -n "$hits" ]]; then
  report_violation "UI-04" "svg::Handle::from_memory() is forbidden outside static OnceLock caches in ui/src/icons.rs." "$hits"
fi
if [[ -f ui/src/icons.rs ]]; then
  svg_mem_cnt="$(search_count 'svg::Handle::from_memory\(' ui/src/icons.rs)"
  if [[ "$svg_mem_cnt" -gt 2 ]]; then
    hits="$(search_lines 'svg::Handle::from_memory\(' ui/src/icons.rs)"
    report_violation "UI-04" "ui/src/icons.rs has extra svg::Handle::from_memory calls outside static caches (allowed: 2, current: ${svg_mem_cnt})." "$hits"
  fi
fi

# [UI-05] Keep passing palette by reference to markdown_view::view
if [[ -d ui/src/markdown_view ]]; then
  if ! search_quiet 'palette:\s*&'\''a\s+AppTheme' ui/src/markdown_view/; then
    report_violation "UI-05" "ui/src/markdown_view/ view() must keep passing palette: &'a AppTheme by reference."
  fi
fi

# [UI-06] Disallow per-frame self.palette.clone() or local palette.clone() allocations in view() paths
if hits="$(search_lines '\bpalette\.clone\(\)' ui/src/)" && [[ -n "$hits" ]]; then
  report_violation "UI-06" "palette.clone() is forbidden — copy only needed Color fields or use AppTheme::subtle_scrollable_style_with_fg." "$hits"
fi

# [GO-01] Disallow ad-hoc &http.Client{} construction outside shared client constructors in internal/
if hits="$(search_lines '&http\.Client\{' internal/ --glob '!client.go' --glob '!watcher.go' --glob '!executor.go' --glob '!upload.go' --glob '!oauth.go' --glob '!*_test.go')" && [[ -n "$hits" ]]; then
  report_violation "GO-01" "Do not construct ad-hoc &http.Client{} inside handlers/methods — reuse the shared http.Client pool." "$hits"
fi

# [GO-02] Disallow direct scotty.NewUploader() calls outside client.go in internal/robin and internal/localapi
if hits="$(search_lines 'scotty\.NewUploader\(' internal/robin/ --glob '!client.go' --glob '!*_test.go')" && [[ -n "$hits" ]]; then
  report_violation "GO-02" "Do not construct ad-hoc scotty.NewUploader() — reuse robin.Client.getUploader()." "$hits"
fi
if hits="$(search_lines 'scotty\.NewUploader\(' internal/localapi/ --glob '!client.go' --glob '!*_test.go')" && [[ -n "$hits" ]]; then
  report_violation "GO-02" "Do not construct ad-hoc scotty.NewUploader() — reuse robin.Client.getUploader()." "$hits"
fi

# [GO-03] Preserve lightweight incremental SSE streaming (compactStreamChunk)
if [[ -f internal/localapi/server.go ]]; then
  if ! search_quiet 'compactStreamChunk\(' internal/localapi/server.go; then
    report_violation "GO-03" "internal/localapi/server.go is missing incremental SSE streaming (compactStreamChunk)."
  fi
fi

# [GO-04] Wire hex dump logs (hex=%x) require a GEMINI_DEBUG_WIRE guard within the preceding context (6 lines including the current line)
go04_hits=""
while IFS=: read -r f lineno _rest; do
  [[ -z "$f" || -z "$lineno" ]] && continue
  start=$((lineno > 5 ? lineno - 5 : 1))
  ctx="$(sed -n "${start},${lineno}p" "$f")"
  if ! grep -Eiq 'GEMINI_DEBUG_WIRE|debugWire' <<<"$ctx"; then
    go04_hits+="${f}:${lineno}: $(sed -n "${lineno}p" "$f")"$'\n'
  fi
done < <(search_lines 'hex=%x' internal/ --glob '!*_test.go')
if [[ -n "$go04_hits" ]]; then
  report_violation "GO-04" "Found hex=%x wire log without a GEMINI_DEBUG_WIRE guard within the preceding 6 lines." "${go04_hits%$'\n'}"
fi

# [GO-05] Disallow enabling PC-wide accessibility switch (slows down Chrome)
if hits="$(search_lines 'toolkit-accessibility|force-renderer-accessibility|GNOME_ACCESSIBILITY|\bQT_ACCESSIBILITY *=|ACCESSIBILITY_ENABLED|ScreenReaderEnabled|"IsEnabled", *"b", *("true"|[^" ])' internal/ cmd/ ui/src/ --glob '!*_test.go')" && [[ -n "$hits" ]]; then
  report_violation "GO-05" "Do not enable PC-wide accessibility switch — only TurnOff is allowed." "$hits"
fi

if [[ "$violations" -gt 0 ]]; then
  echo "Detected ${violations} perf-guard violation(s)." >&2
  exit 1
fi

echo "[OK] All 11 static performance regression guards passed"

if [[ "$RUN_FULL" -eq 1 ]]; then
  echo "[1/4] go vet ./..."
  go vet ./...
  echo "[2/4] go test -race ./..."
  go test -race ./...
  echo "[3/4] cargo test"
  cargo test --manifest-path ui/Cargo.toml
  echo "[4/4] cargo clippy --all-targets -- -D warnings"
  cargo clippy --manifest-path ui/Cargo.toml --all-targets -- -D warnings
  echo "[OK] Full verification passed"
fi

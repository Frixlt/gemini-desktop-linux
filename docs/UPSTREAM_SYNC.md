# Upstream Change Response & Sync Runbook (`UPSTREAM_SYNC.md`)

Google servers (Robin / Punctual / Scotty) and the original Gemini desktop and web UIs may change protocol fields, client version policies, or screen layouts without notice. This document defines the **standard operating procedure for quickly isolating root causes when previously working features break and safely tracking new UI/feature changes**.

> **Security principle**: This repository is public. Never commit device UUIDs, hostnames, OAuth tokens, client secrets, internal reverse-engineering offsets, or private symbols to Git docs, code, tests, or logs.

---

## 1. Layer Isolation Principle (Shock-Absorbing Architecture)

To minimize the blast radius of changes, all fixes must respect the following 3-layer boundary.

1. **Protocol adapter layer (`internal/proto`, `internal/robin`, `internal/punctual`)**
   - Absorb all changes to Google Protobuf extension numbers, field numbers, and metadata (`app_version`, `client_type`) **entirely in the Go layer**.
   - The CLI remote-control daemon (`gemini-remote`) is a completely independent binary from the Rust GUI (`gemini-ui`), so UI refactors never affect phone-to-PC remote control.
2. **Stable IPC contract layer (`internal/localapi` ↔ `ui/src/ipc.rs`)**
   - Maintain backward compatibility when adding JSON fields by using `omitempty` (Go) + `#[serde(default)]` (Rust).
   - Cross-verify required contracts via `internal/localapi/contract_test.go` and `ui/src/ipc.rs` unit tests.
3. **Modular GUI layer (`ui/src/`)**
   - Modify only the affected screen modules (`sidebar.rs`, `chat_view.rs`, `modals.rs`, `popovers.rs`, `pages.rs`, `markdown_view.rs`) to limit regression scope.

---

## 2. One-Minute Failure Triage Flow

When a previously working feature (chat, remote control, conversation list, scheduling, etc.) suddenly fails, isolate the layer in the order below instead of guessing from code.

### Step 1. Run `gemini-remote doctor`
```bash
gemini-remote doctor
# Machine-readable JSON output
gemini-remote doctor --json
```

Use the diagnostic output to isolate the failing layer immediately.

| Failing Check | Likely Cause | First Action |
| :--- | :--- | :--- |
| `oauth_token` | Token expired/revoked or missing credentials | Re-run `gemini-remote login` or `extract-keys` |
| `robin_user_status` / `INVALID_ARGUMENT` | `app_version` or `RequestMetadata` field changed | Check Upstream Diff Checklist 3.1 |
| `robin_conversations` / `robin_devices` | Specific RPC response schema or field number changed | Check unknown tags with Step 2 wire debug |
| `punctual_choose_server` | Signaler endpoint, header, or namespace changed | Inspect `internal/punctual/watcher.go` |
| `local_daemon_socket` | `gemini-remote.service` stopped or socket permission error | Run `systemctl --user status gemini-remote.service` |

### Step 2. Capture Unknown Protocol Fields (`GEMINI_DEBUG_WIRE=1`)
To check whether the server started sending new extension or field numbers, temporarily enable wire debugging.

```bash
GEMINI_DEBUG_WIRE=1 gemini-remote ask --temp "ping"
```

- Prints only field number, wire type, and size to stderr in the form `[proto][unknown] ... unhandled field detected: #1042(bytes,24B)` — **without sensitive payloads**.
- Always keep debug output behind the `GEMINI_DEBUG_WIRE=1` guard and never log raw hex unconditionally (`GO-04` guard in `scripts/perf-guard.sh`).

---

## 3. Automated Upstream App/UI Detection & Tracking Workflow

New Gemini app version detection and diff analysis are automated via repository scripts and GitHub Actions.

### 3.1 Lightweight Version Detection (`scripts/upstream-check.sh` + GitHub Actions)
- Performs a 1KB local Omaha lookup to compare the latest `m1-prod` version against `AppVersion` in `internal/robin/client.go`.
  ```bash
  ./scripts/upstream-check.sh              # Human-readable summary
  ./scripts/upstream-check.sh --json       # JSON + DMG ETag/Last-Modified
  ./scripts/upstream-check.sh --exit-code  # Exit 10 if a new version exists
  ```
- `.github/workflows/upstream-check.yml` runs automatically every day at 09:00 KST and opens a deduplicated tracking issue when a new version is found.

### 3.2 One-Click Upstream Diff (`scripts/upstream-diff.sh`)
- Downloads the official DMG, extracts `Info.plist`, RPC paths, `FEATURE_MODE_*`, `FirstPartyToolSchemas.bundle`, and `ko.lproj` UI strings into the local cache (`~/.cache/gemini-remote-linux/upstream-baselines/<version>/`), and prints a Markdown report containing only the delta against the previous baseline.
  ```bash
  # Print delta report against the previous baseline
  ./scripts/upstream-diff.sh

  # Update the public safe metadata baseline (scripts/upstream-baseline.json) after porting
  ./scripts/upstream-diff.sh --save-baseline
  ```
- **Security separation**: Detailed symbol and string snapshots stay strictly in the local cache (`~/.cache/...`). Only public version numbers, ETags, and aggregate counts are recorded in `scripts/upstream-baseline.json`.

### 3.3 New Version Porting Checklist

1. **Check metadata & auth changes**
   - Verify any changes to the `app_version` string, OAuth request scopes, or required `RequestMetadata` fields.
2. **Diff protocol schemas & add golden tests**
   - Port new RPC methods, Proto2 extension numbers, `FEATURE_MODE_*`, and tool declaration schema changes from the `upstream-diff.sh` report into `internal/proto`.
   - Add sanitized synthetic/anonymous wire fixtures in `internal/proto/*_test.go` to pin parser regressions.
3. **Sync the IPC contract**
   - When the UI needs new data, add fields with `omitempty` + `#[serde(default)]` to `internal/localapi` JSON responses and `ui/src/ipc.rs` structs.
   - Add verification tests for the new fields in `internal/localapi/contract_test.go` and `ui/src/ipc.rs`.
4. **Apply targeted UI module updates**
   - Edit only the relevant screen files (`sidebar.rs`, `chat_view.rs`, `modals.rs`, `popovers.rs`, `pages.rs`, `markdown_view.rs`) while upholding the zero-idle-redraw and low-allocation invariants in `AGENTS.md`.
   - Afterward, update `## [Unreleased]` (English) in `CHANGELOG.md` and `scripts/upstream-baseline.json`.

---

## 4. Required Pre-Release Gate

All protocol and UI sync work must pass the checks below before local installation and commit.

```bash
# 1) 10 static performance regression guards + Go vet/test -race + Rust test/clippy
./scripts/perf-guard.sh --full

# 2) Local release build, install, and daemon restart
./install.sh

# 3) Live-server self-diagnostics
gemini-remote doctor
```

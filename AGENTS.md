# gemini-desktop-linux Project Harness

This repository consists of a Go backend daemon (`gemini-remote`, `cmd/`·`internal/`) and a Rust/iced desktop app (`gemini-ui`, `ui/`). Apply the performance and reliability invariants below by default whenever adding features or refactoring.

## 1. Go Backend (`internal/localapi`, `internal/robin`, `internal/punctual`, `internal/scotty`)

1. **Reuse connection pools and uploaders**: Do not create a new `&http.Client{}` or `scotty.NewUploader()` per handler or method. Always use the shared pools on `robin.Client` (`getHTTPClient`, `getImageClient`, `getUploader`).
2. **TTL cache + singleflight coalescing (non-contagious cancellation)**: Coalesce duplicate RPC and remote requests for metadata, profile, devices, notebooks, schedules, library, avatars, and remote images—repeatedly called during startup, refresh, and conversation switches—using `ttlCallCache[T]`, `ttlCache[T]`, or `singleflightGroup[T]` (`internal/localapi/cache.go`, `internal/robin/client.go`). Use a detached execution context so that cancellation of the first caller's `ctx` does not propagate to the shared execution or other waiters.
3. **Incremental SSE streaming (`O(N)`)**: Streaming chunks in `handleChatStream` must send only deltas via `compactStreamChunk` during pure prefix-growth segments instead of re-sending the entire accumulated body (send the full final text only in the `done` event).
4. **Non-blocking conversation switching**: Do not synchronously block regular conversations on heavy media indexing or remote lookups in interactive paths such as `ListTurns`. Keep stale-while-revalidate + async warm-up (`warmMediaCacheAsync`).
5. **Parallelize independent I/O**: Execute independent network I/O (such as multi-file uploads) in parallel with bounded concurrency (e.g., max 4 workers) while preserving original order.

## 2. Rust / iced Frontend (`ui/src/`)

1. **Zero idle redraws**: Do not use always-on `time::every(...)` subscriptions. Subscribe to timers only during active states (e.g., voice recording, toasts). Handle file/theme watching via background streams (`watch_omarchy_theme`) that emit events only on actual changes.
2. **Global event filtering**: Do not use unfiltered `event::listen()`. Always use `event::listen_with` to pass only required events (file drops, assigned shortcuts, etc.) so mouse movement and normal typing do not trigger full `view()` rebuilds.
3. **Minimize per-frame allocations in `view()`**:
   - Pass large structs such as `AppTheme` by `&'a` reference instead of calling `.clone()` every frame.
   - Do not clone raw strings (`raw_text`, `content`, `code`) directly into copy buttons for messages, tables, code blocks, or Canvas. Use index-based messages (`CopyChatItem`, `CopyCanvasPreview`, `CopyMarkdownTable`, `CopyMarkdownCode`) and look up the text lazily on click.
   - `canvas::Program` implementations must take a `canvas::Cache` and cache geometry via `self.cache.draw(...)`, invalidating only on theme or mode changes.
   - Create static SVG/icon handles once using `OnceLock` and reuse them.
4. **Streaming `O(delta)` + throttling**:
   - Keep the incremental trailing `Rich` block path in `ParsedMarkdown::push_delta`, and throttle structural re-parses (80ms) and auto-scroll (60ms).
   - Flush any deferred `stream_markdown_dirty` immediately (`flush_dirty_stream_markdown`) when a stream finishes (`Done`), aborts (`AbortStream`), or errors (`Error`).
5. **Lazy loading and IPC hygiene**:
   - Do not eagerly preload library/image tab thumbnails at app startup; load them only when entering that section.
   - Cache the Unix socket path (invalidate on connection failure), and use a cursor-based `LineBuffer` when parsing SSE streams to avoid `drain` memmoves.
6. **SVG icons on fractional-scale (1.5x) displays**: Blurry or distorted icons come from one of two causes. Snapshots (`iced_test`) are fixed at scale 2 and won't catch this, so verify on a 1.5x monitor.
   - If icon size × scale is not an integer (e.g., 19 × 1.5 = 28.5), the rendered raster (29px) mismatches the layout slot (28px). Only use even icon sizes.
   - `iced_wgpu 0.14.0`'s `src/shader/image.wgsl` aligns corners independently with `round` (ties to even), causing images at half-pixel positions to stretch or shrink by 1px (dropping a line and blurring). Patch it to `floor(x + 0.5)`. Example fix: `patches/iced_wgpu` in the sibling repo `slack-desktop-linux` (commit `6421bcb`).

## 3. Security and Hygiene

- Never expose sensitive data such as device UUIDs, hostnames, or OAuth tokens in logs, docs, or commit messages.
- Guard all raw protocol debug output such as wire hex dumps (`hex=%x`) behind `GEMINI_DEBUG_WIRE=1`.
- Gate external URL launches through the `http://`/`https://` allowlist check (`open_safe_external_url`).

## 4. Verification and Deployment Commands

- Static performance regression guard (fast): `./scripts/perf-guard.sh`
- Full verification (guard + Go vet/test -race + Rust test/clippy): `./scripts/perf-guard.sh --full`
- Headless UI snapshots (renders screens to PNG without a window, daemon, or account for visual before/after comparison):
  `cd ui && GEMINI_UI_SNAPSHOT_DIR=<output_dir> ICED_TEST_BACKEND=tiny-skia cargo test snapshots`
  (Subset: `GEMINI_UI_SNAPSHOT_ONLY=chat,settings`. Screen/state list in `ui/src/snapshots.rs`.)
- Local build, install, and daemon restart: `./install.sh`

## 5. Releases

- Record user-facing changes in English under `## [Unreleased]` in `CHANGELOG.md`. The release workflow (`release.yml`) automatically promotes and extracts that section to `[vX.Y.Z]` via `scripts/release-notes.sh` and publishes it as the GitHub Release body (falling back to the commit list between tags if empty).
- Trigger Actions → Release → Run workflow with the new version (e.g., `0.3.3`) or run `gh workflow run release.yml -f version=0.3.3`.
  The workflow handles version bumping, release note promotion, verification, committing, tagging, building, and publishing in one pass. Agents must not bump versions or create tags directly.
- Locally: `sh scripts/bump-version.sh 0.3.3 && sh scripts/release-notes.sh promote 0.3.3` → commit → `git tag v0.3.3 && git push origin main v0.3.3`.

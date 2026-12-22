@AGENTS.md

## When Running in GitHub Actions

- The runner (`ubuntu-latest`) has no display output. Do not attempt visual UI verification; note "Local visual verification required" in the PR description instead.
- Gemini OAuth credentials (`~/.config/gemini-remote/`) are not provided. Do not run actions that connect to a real Gemini account (e.g., `serve` or live server calls).
- Always run before finishing changes: `./scripts/perf-guard.sh --full`
  (static perf guard + `go vet`/`go test -race` + `cargo test`/`cargo clippy --all-targets -D warnings`)
- Write commit messages and PR descriptions in English.

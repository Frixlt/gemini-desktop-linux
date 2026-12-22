#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
PAYLOAD="$(cat)"

python3 - "$REPO_ROOT" "$PAYLOAD" <<'PY'
import json
import subprocess
import sys

repo_root = sys.argv[1]
raw_payload = sys.argv[2]

try:
    data = json.loads(raw_payload) if raw_payload.strip() else {}
except json.JSONDecodeError:
    print("{}")
    sys.exit(0)

# Run the fast static perf guard only on clean stop (NO_TOOL_CALL) and outside a continuation loop
if data.get("terminationReason") != "NO_TOOL_CALL" or data.get("continuationActive"):
    print("{}")
    sys.exit(0)

res = subprocess.run(
    [f"{repo_root}/scripts/perf-guard.sh"],
    capture_output=True,
    text=True,
    check=False,
)
if res.returncode == 0:
    print("{}")
    sys.exit(0)

msg = (res.stderr or res.stdout).strip()
print(
    json.dumps(
        {
            "decision": "continue",
            "reason": (
                "Project perf-guard (scripts/perf-guard.sh) violations were detected. "
                "Fix them to match AGENTS.md invariants before finishing:\n" + msg
            ),
        },
        ensure_ascii=False,
    )
)
PY

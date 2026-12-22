#!/bin/sh
# Bump version: updates gemini-ui version strings in Cargo.toml and Cargo.lock together. Usage: sh scripts/bump-version.sh 0.3.3
# Both manual release.yml (workflow_dispatch) runs and local releases use this script.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
v=${1:-}
v=${v#v}
if ! printf '%s' "$v" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'; then
  echo "Usage: $0 <major.minor.patch>  (e.g., 0.3.3)" >&2; exit 2
fi

old=$(sed -n '0,/^version = "\(.*\)"$/s//\1/p' "$root/ui/Cargo.toml")
[ -n "$old" ] || { echo "Could not find current version in ui/Cargo.toml" >&2; exit 1; }
[ "$old" != "$v" ] || { echo "Already at v$v" >&2; exit 1; }

sed -i "0,/^version = \"$old\"$/s//version = \"$v\"/" "$root/ui/Cargo.toml"
# Cargo.lock: update only the version line immediately following name = "gemini-ui".
awk -v old="$old" -v new="$v" '
  hit && $0 == "version = \"" old "\"" { print "version = \"" new "\""; hit = 0; next }
  { hit = ($0 == "name = \"gemini-ui\""); print }
' "$root/ui/Cargo.lock" > "$root/ui/Cargo.lock.tmp" && mv "$root/ui/Cargo.lock.tmp" "$root/ui/Cargo.lock"

grep -q "^version = \"$v\"$" "$root/ui/Cargo.toml" \
  && grep -A1 '^name = "gemini-ui"$' "$root/ui/Cargo.lock" | grep -q "^version = \"$v\"$" \
  || { echo "Failed to update version" >&2; exit 1; }
echo "v$old → v$v"

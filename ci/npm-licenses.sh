#!/usr/bin/env bash
# Checks the licences of the viewer's npm packages (ADR-0006, ADR-0062):
# cargo-deny reads only Rust crates. Fails on a package whose licence is not
# on the list, or that names none.
#
# The list is deny.toml's, for what the built page contains and for the tools
# that build and test it, so there is one list for the whole repository.
#
# Usage: ci/npm-licenses.sh [package-lock.json] [deny.toml]
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
lock=${1:-$root/viewer/package-lock.json}
deny=${2:-$root/deny.toml}

# The strings of `allow` in deny.toml's [licenses], one to a line, without
# comments. A list written another way gives none, and that is an error.
allowed=$(awk '{sub(/#.*/, ""); sub(/[ \t]+$/, "")}
  /^\[/{on = $0 == "[licenses]"} on && /^allow = \[$/{list = 1; next} list && /^[ \t]*\]/{exit} list' "$deny" |
  { grep -o '"[^"]*"' || true; } | jq -s .)
if [ "$allowed" = "[]" ]; then
  echo "error: no licences read from [licenses] allow in $deny; expected one to a line" >&2
  exit 1
fi

# An expression is allowed if one side of an OR is, and of that every side of
# an AND. One with further brackets inside is not taken apart, so it fails.
# shellcheck disable=SC2016
bad=$(jq -r --argjson allowed "$allowed" '
  if (.lockfileVersion // 0) < 3 then error("lockfileVersion 3 or later expected") else . end
  | .packages | to_entries[] | select(.key != "" and (.value.link | not))
  | (.value.license // "none named") as $license
  | select($license | tostring | sub("^\\((?<inner>.*)\\)$"; .inner)
      | [splits(" OR ") | [splits(" AND ")] | all(. as $one | $allowed | index([$one]))]
        as $sides | (test("[()]") | not) and ($sides | any) | not)
  | "\(.key): \($license)" + (if .value.dev then " (a tool)" else " (ships in the page)" end)
' "$lock")

if [ -n "$bad" ]; then
  echo "error: licences that are not allowed (deny.toml, ci/npm-licenses.sh):" >&2
  sed 's/^/  /' <<<"$bad" >&2
  exit 1
fi
echo "npm licences: $(jq '.packages | length - 1' "$lock") packages allowed"

#!/usr/bin/env bash
# Tests for ci/ci-targets.sh. In every case the four required checks are each
# reported once: by a job that runs or by its stand-in.
# Usage: ci/ci-targets-test.sh
set -euo pipefail
cd "$(dirname "$0")/.."

linux="x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu"
others="x86_64-pc-windows-msvc aarch64-apple-darwin"
failures=0

# expect <case> <rust> <event> <label> <targets that run> <targets that do not>
expect() {
  local name=$1 out run stand_in count
  out=$(ci/ci-targets.sh "$2" "$3" "$4")
  run=$(sed -n 's/^run=//p' <<<"$out" | grep -o '"target":"[^"]*"' | cut -d'"' -f4 | xargs || true)
  stand_in=$(sed -n 's/^stand_in=//p' <<<"$out" | tr -d '[]"' | tr ',' ' ')
  count=$(sed -n 's/^count=//p' <<<"$out")
  if [ "$run" = "$5" ] && [ "$stand_in" = "$6" ] && [ "$count" -eq "$(wc -w <<<"$5")" ]; then
    echo "ok   $name"
  else
    echo "FAIL $name:"
    sed 's/^/    /' <<<"$out"
    failures=$((failures + 1))
  fi
}

expect "pull request" true pull_request false "$linux" "$others"
expect "pull request with the label" true pull_request true "$linux $others" ""
expect "main" true push false "$linux $others" ""
expect "docs-only pull request" false pull_request false "" "$linux $others"
expect "docs-only pull request with the label" false pull_request true "" "$linux $others"
expect "docs-only push to main" false push false "" "$linux $others"
expect "label not known" true pull_request "" "$linux $others" ""

[ "$failures" -eq 0 ] || { echo "$failures failed" >&2; exit 1; }

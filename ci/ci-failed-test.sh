#!/usr/bin/env bash
# Tests for the decision of ci/ci-failed.sh: a run counts as "only without a
# machine" when nothing else went wrong. The job lines are shaped like those of
# real runs.
# Usage: ci/ci-failed-test.sh
set -euo pipefail
cd "$(dirname "$0")/.."

failures=0
fail() { echo "FAIL $*"; failures=$((failures + 1)); }
job() { printf '%s\t%s\t%s\t%s\n' "$@"; }

# expect <starved|real> <case>, with the jobs on stdin
expect() {
  local want=$1 name=$2 got=starved
  ci/ci-failed.sh --decide >/dev/null || got=real
  if [ "$got" = "$want" ]; then echo "ok   $name"; else fail "$name: $got, expected $want"; fi
}

windows="test (x86_64-pc-windows-msvc)"
hashes="trace hashes (identical on every target)"
passed() { job success 1000009820 9 "lint"; job skipped none 0 "python"; }
starved() { job cancelled 0 0 "$windows"; }

{ passed; starved; } | expect starved "a Windows job without a machine"
{ passed; starved; job cancelled 0 0 "download (build, x86_64-pc-windows-msvc)"; } \
  | expect starved "two of them, as in a release run"
{ passed; starved; job failure 1000009821 7 "$hashes"; } \
  | expect starved "with the hash comparison, which lacks a target then"
passed | expect real "nothing failed"
job failure 1000009827 7 "$hashes" | expect real "trace hashes that differ"
{ passed; starved; job failure 1000009823 8 "coverage"; } | expect real "a real failure beside it"
{ passed; starved; job timed_out 1000009824 8 "test (aarch64-unknown-linux-gnu)"; } \
  | expect real "a timeout beside it"
{ passed; job failure 1000009825 9 "$windows"; } | expect real "a Windows job that failed"
{ passed; job cancelled 1000009826 9 "$windows"; } | expect real "a Windows job cancelled while it ran"
echo | expect real "no jobs"

grep -Fq "name: $hashes" .github/workflows/ci.yml || fail "ci.yml has no job named $hashes"

[ "$failures" -eq 0 ] || { echo "$failures failed" >&2; exit 1; }

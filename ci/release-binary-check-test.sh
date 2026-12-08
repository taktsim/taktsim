#!/usr/bin/env bash
# Tests how ci/release-binary-check.sh reads an archive's name (ADR-0048 §4):
# the version, the target and the program, for releases and pre-releases, and
# which names it refuses. Needs no archive and no program.
# Usage: ci/release-binary-check-test.sh
set -euo pipefail
check=$(cd "$(dirname "$0")" && pwd)/release-binary-check.sh

passed=0 failed=0
ok() {
  local name=$1 want=$2 got
  if got=$("$check" --name "$name" 2>/dev/null) && [ "$got" = "$want" ]; then
    passed=$((passed + 1))
  else
    echo "FAIL: $name: expected '$want', got '${got:-an error}'" >&2
    failed=$((failed + 1))
  fi
}
refused() {
  local name=$1
  if "$check" --name "$name" >/dev/null 2>&1; then
    echo "FAIL: $name: accepted, should be refused" >&2
    failed=$((failed + 1))
  else
    passed=$((passed + 1))
  fi
}

# The four targets, at a release version.
ok taktsim-0.2.0-x86_64-unknown-linux-gnu.tar.gz "0.2.0 x86_64-unknown-linux-gnu taktsim"
ok taktsim-0.2.0-aarch64-unknown-linux-gnu.tar.gz "0.2.0 aarch64-unknown-linux-gnu taktsim"
ok taktsim-0.2.0-aarch64-apple-darwin.tar.gz "0.2.0 aarch64-apple-darwin taktsim"
ok taktsim-0.2.0-x86_64-pc-windows-msvc.zip "0.2.0 x86_64-pc-windows-msvc taktsim.exe"
# Pre-releases and build metadata: the tag v0.2.0-rc.1 matches `v[0-9]*`.
ok taktsim-0.2.0-rc.1-x86_64-unknown-linux-gnu.tar.gz "0.2.0-rc.1 x86_64-unknown-linux-gnu taktsim"
ok taktsim-0.2.0-rc.1-x86_64-pc-windows-msvc.zip "0.2.0-rc.1 x86_64-pc-windows-msvc taktsim.exe"
ok taktsim-1.0.0-beta.2-aarch64-apple-darwin.tar.gz "1.0.0-beta.2 aarch64-apple-darwin taktsim"
ok taktsim-10.20.30+build.5-aarch64-unknown-linux-gnu.tar.gz "10.20.30+build.5 aarch64-unknown-linux-gnu taktsim"

# The wrong extension for the target.
refused taktsim-0.2.0-x86_64-pc-windows-msvc.tar.gz
refused taktsim-0.2.0-x86_64-unknown-linux-gnu.zip
refused taktsim-0.2.0-aarch64-apple-darwin.zip
# Not a tier-1 target (ADR-0010).
refused taktsim-0.2.0-x86_64-unknown-linux-musl.tar.gz
refused taktsim-0.2.0-x86_64-apple-darwin.tar.gz
refused taktsim-0.2.0-aarch64-pc-windows-msvc.zip
# No version, or not one.
refused taktsim-x86_64-unknown-linux-gnu.tar.gz
refused taktsim--x86_64-unknown-linux-gnu.tar.gz
refused taktsim-v0.2.0-x86_64-unknown-linux-gnu.tar.gz
refused taktsim-0.2-x86_64-unknown-linux-gnu.tar.gz
refused taktsim-latest-x86_64-unknown-linux-gnu.tar.gz
# Another name or format.
refused taktsim-cli-0.2.0-x86_64-unknown-linux-gnu.tar.gz
refused taktsim-0.2.0-x86_64-unknown-linux-gnu.tar.xz
refused other-0.2.0-x86_64-unknown-linux-gnu.tar.gz

echo "release-binary-check name tests: $passed passed, $failed failed"
[ "$failed" -eq 0 ]

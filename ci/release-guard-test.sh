#!/usr/bin/env bash
# Tests of ci/release-guard.sh: a clean tree passes, and each way to publish fails.
# Usage: ci/release-guard-test.sh
set -euo pipefail
guard="$(cd "$(dirname "$0")" && pwd)/release-guard.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

clean='name: release
on: workflow_dispatch
permissions:
  contents: read
jobs:
  publish:
    runs-on: ubuntu-24.04
    steps:
      # cargo publish is rehearsed only, never run for real
      - run: cargo publish --dry-run --locked -p taktsim-units
      - run: gh release create "$TAG" --draft --verify-tag --notes-file CHANGELOG.md
        env:
          GH_TOKEN: ${{ github.token }}'

tree() {
  rm -rf "$tmp/root"
  mkdir -p "$tmp/root/.github/workflows" "$tmp/root/ci"
  printf '%s\n' "$clean" >"$tmp/root/.github/workflows/release.yml"
}

passed=0 failed=0
expect() {
  local want=$1 label=$2 got=pass
  "$guard" "$tmp/root" >/dev/null 2>&1 || got=fail
  if [ "$got" = "$want" ]; then
    passed=$((passed + 1))
  else
    echo "FAIL: $label: expected $want, got $got" >&2
    failed=$((failed + 1))
  fi
}

# Appends <line> to the release workflow (or to <file>), then expects <want>.
case_line() {
  local want=$1 line=$2 file=${3:-.github/workflows/release.yml}
  tree
  printf '%s\n' "$line" >>"$tmp/root/$file"
  expect "$want" "$line ($file)"
}

tree
expect pass "the clean workflow"

case_line fail '      - run: cargo publish --locked -p taktsim-units'
case_line fail '      - run: cargo publish -p taktsim-core' ci/release.sh
case_line pass '# cargo publish for real comes later' ci/release.sh
case_line pass '      - run: cargo publish --dry-run -p taktsim-core' ci/other.sh
case_line fail '          CARGO_REGISTRY_TOKEN: x'
case_line fail '      - run: cargo login abc'
case_line fail 'export CARGO_REGISTRIES_CRATES_IO_TOKEN=x' ci/release.sh
case_line fail '      - run: maturin publish'
case_line fail '      - run: twine upload dist/*' .github/workflows/other.yml
case_line fail '      - uses: pypa/gh-action-pypi-publish@abc'
case_line fail '      - run: gh release create v0.1.0 --notes x'
case_line fail '      - run: gh release edit v0.1.0 --draft=false'
case_line fail '      - run: gh api -X POST repos/o/r/releases'
case_line fail '          draft: false'
case_line fail '          GH_TOKEN: ${{ secrets.RELEASE_TOKEN }}'
case_line fail '      id-token: write'
case_line pass '      id-token: write' .github/workflows/site.yml
case_line pass '          GH_TOKEN: ${{ secrets.OTHER }}' .github/workflows/other.yml

tree
rm "$tmp/root/.github/workflows/release.yml"
expect fail "no release workflow"

echo "release-guard tests: $passed passed, $failed failed"
[ "$failed" -eq 0 ]

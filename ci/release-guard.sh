#!/usr/bin/env bash
# The release rehearsal publishes nothing (ADR-0031 §4): publishing to crates.io
# or PyPI, and a release anyone can see, are the owner's (CLAUDE.md, Roles). This
# check fails if the workflows or the CI scripts gain a way to do either:
#
# - `cargo publish` without `--dry-run`, `cargo login`, or a registry token
#   (CARGO_REGISTRY_TOKEN, CARGO_REGISTRIES_*);
# - a PyPI upload (`maturin publish`, `twine upload`, the PyPA publish action);
# - `gh release create` without `--draft`, `gh release edit`, `--draft=false`, or
#   the releases API called directly;
# - in the release workflow: any secret, or `id-token: write` (what trusted
#   publishing to crates.io and PyPI needs).
#
# A line whose first word starts with `#` is a comment and is not read.
#
# It matches text, line by line: defence in depth, not proof. It misses a command
# split across lines with `\`, built from variables (`$cmd publish`) or aliases,
# run from a file it does not read (Python, a Makefile, a script outside ci/, a
# reusable workflow or action from elsewhere), or calling crates.io's or GitHub's
# HTTP API by another spelling. The first line of defence is that no job is given
# a token (ADR-0031 §4).
# Usage: ci/release-guard.sh [root]   (default: the repository)
set -euo pipefail
root=${1:-$(cd "$(dirname "$0")/.." && pwd)}

fail=0
err() { echo "error: $1:$2: $3" >&2; fail=1; }

# The files read: every workflow and every CI script but this one and its test.
files=()
for f in "$root"/.github/workflows/*.yml "$root"/ci/*.sh; do
  [ -f "$f" ] || continue
  case "$(basename "$f")" in release-guard.sh | release-guard-test.sh) continue ;; esac
  files+=("$f")
done

for f in "${files[@]}"; do
  name=${f#"$root"/}
  n=0
  while IFS= read -r line || [ -n "$line" ]; do
    n=$((n + 1))
    [[ $line =~ ^[[:space:]]*# ]] && continue
    if [[ $line == *"cargo publish"* && $line != *"--dry-run"* ]]; then
      err "$name" "$n" "cargo publish without --dry-run"
    fi
    case "$line" in
      *"cargo login"* | *CARGO_REGISTRY_TOKEN* | *CARGO_REGISTRIES_*)
        err "$name" "$n" "a registry login or token" ;;
      *"maturin publish"* | *"maturin upload"* | *"twine upload"* | *"gh-action-pypi-publish"*)
        err "$name" "$n" "an upload to PyPI" ;;
    esac
    if [[ $line == *"gh release create"* && $line != *"--draft"* ]]; then
      err "$name" "$n" "gh release create without --draft"
    fi
    case "$line" in
      *"gh release edit"* | *"--draft=false"* | *"draft: false"* | *"/releases"*)
        err "$name" "$n" "a release made public or edited" ;;
    esac
  done <"$f"
done

release=$root/.github/workflows/release.yml
if [ -f "$release" ]; then
  n=0
  while IFS= read -r line || [ -n "$line" ]; do
    n=$((n + 1))
    [[ $line =~ ^[[:space:]]*# ]] && continue
    case "$line" in
      *"secrets."*) err ".github/workflows/release.yml" "$n" "a secret in the release rehearsal" ;;
      *"id-token:"*) err ".github/workflows/release.yml" "$n" "id-token, what trusted publishing needs" ;;
    esac
  done <"$release"
else
  err ".github/workflows/release.yml" 0 "missing"
fi

if [ "$fail" -ne 0 ]; then
  exit 1
fi
echo "release rehearsal: no path publishes anything (${#files[@]} files read)"

#!/usr/bin/env bash
# The publish rehearsal of the v0.1 release (ADR-0031 §4, §5). Packages every
# published crate and verifies that each builds from its package alone, against
# the others served as a local registry (cargo's `publish --dry-run` of several
# packages). It uploads nothing: `--dry-run` stops before the upload, and no token
# is given or read. Then checks each package: its two licence texts are in it and
# are the repository's. Prints a Markdown table; the packages stay in
# target/package/.
#
# The list below is the decision of ADR-0031 §5, with taktsim-adapters from v0.2
# (ADR-0036 §2) and taktsim-calibrate from v0.6 (ADR-0073 §7), in dependency
# order (the direction ci/check-crates.sh enforces); it must match the manifests
# exactly: a crate with `publish = true` that is not listed, or a listed one that
# is not, fails.
#
# Then the same for the placeholder crate `taktsim` in packaging/taktsim/, a
# workspace of its own (ADR-0032 §6), whose rust-version, licence and repository
# must be the workspace's.
# Needs jq.
# Usage: ci/publish-dry-run.sh
set -euo pipefail
cd "$(dirname "$0")/.."

crates=(
  taktsim-units taktsim-core taktsim-stats taktsim-calibrate taktsim-model taktsim-trace
  taktsim-components taktsim-adapters taktsim-run taktsim-cli
)

metadata=$(cargo metadata --no-deps --format-version 1 --locked)
# `publish` is null in cargo's metadata for a crate any registry may take.
manifests=$(jq -r '.packages[] | select(.publish == null) | .name' <<<"$metadata" | sort)
listed=$(printf '%s\n' "${crates[@]}" | sort)
if [ "$manifests" != "$listed" ]; then
  echo "error: the crates marked publishable differ from ADR-0031's list:" >&2
  diff <(echo "$listed") <(echo "$manifests") >&2 || true
  exit 1
fi

args=()
for c in "${crates[@]}"; do args+=(-p "$c"); done
cargo publish --dry-run --locked "${args[@]}" >&2
# The dry run keeps no .crate files; write the same packages again, without
# building them a second time, to check and keep them.
cargo package --no-verify --locked "${args[@]}" >&2

placeholder=packaging/taktsim/Cargo.toml
placeholder_metadata=$(cargo metadata --no-deps --format-version 1 --locked --manifest-path "$placeholder")
for field in rust_version license repository; do
  want=$(jq -r --arg f "$field" '.packages[] | select(.name == "taktsim-units") | .[$f]' <<<"$metadata")
  got=$(jq -r --arg f "$field" '.packages[0][$f]' <<<"$placeholder_metadata")
  if [ "$got" != "$want" ]; then
    echo "error: $placeholder: $field is '$got', the workspace's is '$want'" >&2
    exit 1
  fi
done
cargo publish --dry-run --locked --manifest-path "$placeholder" --target-dir target >&2
cargo package --no-verify --locked --manifest-path "$placeholder" --target-dir target >&2

fail=0
echo "### Publish rehearsal (cargo publish --dry-run, nothing uploaded)"
echo
echo "| crate | version | files | packaged size | licence texts |"
echo "| --- | --- | --- | --- | --- |"
for c in "${crates[@]}" taktsim; do
  version=$(jq -rs --arg c "$c" '[.[].packages[] | select(.name == $c) | .version][0]' \
    <<<"$metadata$placeholder_metadata")
  crate=target/package/$c-$version.crate
  if [ ! -f "$crate" ]; then
    echo "error: $crate was not written" >&2
    fail=1
    continue
  fi
  files=$(tar tzf "$crate" | grep -cv '/$')
  size=$(wc -c <"$crate" | awk '{ printf "%.1f KiB", $1 / 1024 }')
  licences=ok
  for licence in LICENSE-MIT LICENSE-APACHE; do
    if ! tar xzf "$crate" -O "$c-$version/$licence" 2>/dev/null | cmp -s - "$licence"; then
      echo "error: $c: $licence missing from its package, or not the repository's" >&2
      licences=missing
      fail=1
    fi
  done
  echo "| $c | $version | $files | $size | $licences |"
done
exit "$fail"

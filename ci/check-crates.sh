#!/usr/bin/env bash
# Every crate under crates/ is a workspace member, uses the workspace lints and
# license, and declares forbid(unsafe_code) and deny(missing_docs) at its root
# (spec §7 Layer 1). Workspace crates depend in one direction only, dev
# dependencies included (ADR-0022 §2, ADR-0024 §1): units <- core <- model, trace
# <- components <- run <- cli; units <- stats <- calibrate <- run (ADR-0073 §7);
# units <- adapters <- run (ADR-0036 §2), and a
# crate that uses adapters switches on only the features it is allowed.
set -euo pipefail
cd "$(dirname "$0")/.."

fail=0
err() { echo "error: $*" >&2; fail=1; }

members=$(cargo metadata --no-deps --format-version 1 | jq -r '.workspace_members[]')

for dir in crates/*/; do
  dir=${dir%/}
  name=$(basename "$dir")
  manifest="$dir/Cargo.toml"
  grep -q "/$dir#\|/$dir)" <<<"$members" || err "$dir is not a workspace member (Cargo.toml [workspace] members)"
  awk 'prev == "[lints]" && $0 == "workspace = true" {ok = 1} {prev = $0} END {exit !ok}' "$manifest" || err "$manifest: missing [lints] workspace = true"
  grep -q '^license.workspace = true' "$manifest" || err "$manifest: missing license.workspace = true"
  for root in "$dir/src/lib.rs" "$dir/src/main.rs"; do
    [ -f "$root" ] || continue
    grep -q '^#!\[forbid(unsafe_code)\]' "$root" || err "$root: missing #![forbid(unsafe_code)]"
    grep -q '^#!\[deny(missing_docs)\]' "$root" || err "$root: missing #![deny(missing_docs)]"
  done
done

# allowed <crate> <workspace crates it may depend on>
allowed() {
  local crate=$1 may=$2 dep deps
  # Fails the script through `fail` if the crate is gone: a renamed crate must
  # not drop out of this check.
  jq -e --arg c "$crate" '.packages[] | select(.name == $c)' <<<"$metadata" >/dev/null ||
    err "$crate: not found in cargo metadata; update ci/check-crates.sh"
  # Assigned first: a failing jq inside `for ... in $(...)` would pass unnoticed.
  deps=$(jq -r --arg c "$crate" \
    '.packages[] | select(.name == $c) | .dependencies[].name | select(startswith("taktsim-"))' \
    <<<"$metadata" | sort -u) || { err "$crate: jq could not read its dependencies"; return; }
  for dep in $deps; do
    case " $may " in
      *" $dep "*) ;;
      *) err "$crate depends on $dep, against the direction of ADR-0022 §2 (allowed: ${may:-none})" ;;
    esac
  done
}

# features <crate> <dependency> <features of the dependency it may switch on>
# Counts the features named on the dependency, its default features unless they
# are turned off, and the crate's own features that switch one on
# ("<key>/<feature>", where the key is the dependency's name in the crate's
# manifest, renamed or not). Adapters are opt-in features (CLAUDE.md,
# Architecture): a crate allowed CSV must not switch on a network adapter later.
features() {
  local crate=$1 dep=$2 may=$3 f found
  found=$(jq -r --arg c "$crate" --arg d "$dep" '
      ([.packages[] | select(.name == $d) | .features.default // []] | add // []) as $defaults
      | .packages[] | select(.name == $c)
      | ([.dependencies[] | select(.name == $d) | .rename // .name] | unique) as $keys
      | ((.dependencies[] | select(.name == $d)
          | .features[], (if .uses_default_features then $defaults[] else empty end)),
         (.features[][] | . as $v
          | select(any($keys[]; . as $k | $v | startswith($k + "/") or startswith($k + "?/")))
          | sub("^[^/]*/"; "")))' <<<"$metadata" | sort -u) ||
    { err "$crate: jq could not read the features it switches on in $dep"; return; }
  for f in $found; do
    case " $may " in
      *" $f "*) ;;
      *) err "$crate switches on feature $f of $dep (allowed: ${may:-none}; ADR-0036 §2)" ;;
    esac
  done
}

metadata=$(cargo metadata --no-deps --format-version 1)
allowed taktsim-units ""
allowed taktsim-core "taktsim-units"
# Pure numbers: core only as a dev-dependency, for seeded test data (ADR-0014, ADR-0025 §1).
allowed taktsim-stats "taktsim-units taktsim-core"
# The search of `calibrate`, pure numbers too: it knows neither models nor files
# (ADR-0073 §7). Core only as a dev-dependency, for seeded test data.
allowed taktsim-calibrate "taktsim-units taktsim-stats taktsim-core"
allowed taktsim-model "taktsim-units taktsim-core"
allowed taktsim-trace "taktsim-units taktsim-core"
allowed taktsim-components "taktsim-units taktsim-core taktsim-model taktsim-trace"
allowed taktsim-adapters "taktsim-units"
# Adapters for CSV reading only, its `csv` feature (ADR-0036 §2, owner 2026-12-06).
allowed taktsim-run "taktsim-units taktsim-core taktsim-model taktsim-trace taktsim-components taktsim-stats taktsim-calibrate taktsim-adapters"
features taktsim-run taktsim-adapters "csv"
allowed taktsim-cli "taktsim-units taktsim-model taktsim-components taktsim-run"

exit "$fail"

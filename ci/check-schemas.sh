#!/usr/bin/env bash
# Fails if a committed JSON Schema differs from what the Rust types generate
# (spec §7 Layer 1: "JSON Schema ... generated from them and committed; CI
# fails if ... stale"; ADR-0020 §11, ADR-0024 §10, ADR-0036's one-way doors).
# Checks schemas/model/, schemas/cli/, schemas/checks/, schemas/observations/ and
# schemas/layout/:
# every file the generators write must be committed unchanged, no other file may
# be in those directories, and no other entry may be in schemas/.
#
# Usage: ci/check-schemas.sh [schemas directory]   (default: schemas)
# To regenerate:
#   cargo run -p taktsim-components --example schemas -- schemas
#   cargo run -p taktsim-cli -- describe > schemas/cli/describe.json
#   cargo run -p taktsim-cli -- schema checks > schemas/checks/1.json
#   cargo run -p taktsim-cli -- schema observations > schemas/observations/1.json
#   cargo run -p taktsim-cli -- schema layout > schemas/layout/1.0.json
set -euo pipefail
cd "$(dirname "$0")/.."

committed=${1:-schemas}
fresh=$(mktemp -d)
trap 'rm -rf "$fresh"' EXIT

cargo run --quiet --locked -p taktsim-components --example schemas -- "$fresh"

if ! diff -r -u "$committed/model" "$fresh/model"; then
  echo "error: $committed/model is stale; regenerate it with" >&2
  echo "  cargo run -p taktsim-components --example schemas -- schemas" >&2
  echo "and commit the result in the same change as the types (CLAUDE.md)." >&2
  exit 1
fi

# The CLI's documents: <directory> <file> <the arguments of taktsim that print it>.
cli_schemas=(
  "cli describe.json describe"
  "checks 1.json schema checks"
  "observations 1.json schema observations"
  "layout 1.0.json schema layout"
)
for entry in "${cli_schemas[@]}"; do
  read -r dir file args <<<"$entry"
  mkdir -p "$fresh/$dir"
  # shellcheck disable=SC2086 # the arguments are one or two words
  cargo run --quiet --locked -p taktsim-cli -- $args >"$fresh/$dir/$file"
  if ! diff -r -u "$committed/$dir" "$fresh/$dir"; then
    echo "error: $committed/$dir is stale; regenerate it with" >&2
    echo "  cargo run -p taktsim-cli -- $args > schemas/$dir/$file" >&2
    echo "and commit the result in the same change as the CLI (ADR-0024 §10)." >&2
    exit 1
  fi
done

# No entry the generators do not write: a stale directory would pass unchecked.
want=$(cd "$fresh" && find . -mindepth 1 -maxdepth 1 | sed 's|^\./||' | sort)
got=$(cd "$committed" && find . -mindepth 1 -maxdepth 1 | sed 's|^\./||' | sort)
if [ "$got" != "$want" ]; then
  echo "error: $committed holds other entries than the generated ones:" >&2
  diff <(echo "$want") <(echo "$got") >&2 || true
  exit 1
fi
echo "schemas fresh: $(cd "$fresh" && find . -type f | sed 's|^\./||' | sort | tr '\n' ' ')"

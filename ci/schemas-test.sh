#!/usr/bin/env bash
# Tests for ci/check-schemas.sh: it passes on the committed schemas and fails
# on a stale copy (a changed byte, an extra file, a missing file), so a broken
# freshness check fails CI instead of passing every pull request.
#
# Usage: ci/schemas-test.sh
set -euo pipefail
cd "$(dirname "$0")/.."

check=ci/check-schemas.sh
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0

# expect <name> <exit code> <schemas directory>
expect() {
  local name=$1 want=$2 dir=$3 got=0 out
  out=$("$check" "$dir" 2>&1) || got=$?
  if [ "$got" -ne "$want" ]; then
    echo "FAIL $name: exit $got, expected $want"
    sed 's/^/    /' <<<"$out"
    failures=$((failures + 1))
  else
    echo "ok   $name"
  fi
}

# copy <case>: a fresh copy of the committed schemas.
copy() {
  rm -rf "${work:?}/$1"
  cp -R schemas "$work/$1"
  echo "$work/$1"
}

expect "the committed schemas are fresh" 0 schemas

dir=$(copy changed)
file=$(find "$dir/model" -type f -name '*.json' | sort | head -n 1)
sed -i.bak 's/"title": "taktsim model/"title": "stale model/' "$file" && rm -f "$file.bak"
if cmp -s "$file" "schemas/model/$(basename "$file")"; then
  echo "FAIL setup: the edit did not change $file"
  failures=$((failures + 1))
fi
expect "a changed schema fails" 1 "$dir"

dir=$(copy extra)
echo '{}' >"$dir/model/0.9.json"
expect "an extra schema fails" 1 "$dir"

dir=$(copy missing)
find "$dir/model" -type f -name '*.json' -delete
expect "a missing schema fails" 1 "$dir"

dir=$(copy empty)
rm -rf "${dir:?}/model"
expect "a missing directory fails" 1 "$dir"

dir=$(copy cli-changed)
file=$dir/cli/describe.json
sed -i.bak 's/"format": "taktsim-describe/"format": "stale-describe/' "$file" && rm -f "$file.bak"
if cmp -s "$file" schemas/cli/describe.json; then
  echo "FAIL setup: the edit did not change $file"
  failures=$((failures + 1))
fi
expect "a changed CLI description fails" 1 "$dir"

dir=$(copy cli-extra)
echo '{}' >"$dir/cli/old.json"
expect "an extra file beside the CLI description fails" 1 "$dir"

dir=$(copy cli-missing)
rm -f "$dir/cli/describe.json"
expect "a missing CLI description fails" 1 "$dir"

dir=$(copy cli-empty)
rm -rf "${dir:?}/cli"
expect "a missing CLI directory fails" 1 "$dir"

for kind in checks observations; do
  dir=$(copy "$kind-changed")
  file=$dir/$kind/1.json
  sed -i.bak 's/"title": "taktsim/"title": "stale/' "$file" && rm -f "$file.bak"
  if cmp -s "$file" "schemas/$kind/1.json"; then
    echo "FAIL setup: the edit did not change $file"
    failures=$((failures + 1))
  fi
  expect "a changed $kind schema fails" 1 "$dir"

  dir=$(copy "$kind-extra")
  echo '{}' >"$dir/$kind/0.json"
  expect "an extra file beside the $kind schema fails" 1 "$dir"

  dir=$(copy "$kind-missing")
  rm -rf "${dir:?}/$kind"
  expect "a missing $kind directory fails" 1 "$dir"
done

dir=$(copy layout-changed)
file=$dir/layout/1.0.json
sed -i.bak 's/"const": "1.0"/"const": "0.9"/' "$file" && rm -f "$file.bak"
if cmp -s "$file" schemas/layout/1.0.json; then
  echo "FAIL setup: the edit did not change $file"
  failures=$((failures + 1))
fi
expect "a changed layout schema fails" 1 "$dir"

dir=$(copy unknown-directory)
mkdir "$dir/comparison"
echo '{}' >"$dir/comparison/1.json"
expect "a directory no generator writes fails" 1 "$dir"

if [ "$failures" -gt 0 ]; then
  echo "$failures case(s) failed" >&2
  exit 1
fi
echo "all cases passed"

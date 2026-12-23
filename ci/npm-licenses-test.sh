#!/usr/bin/env bash
# Tests for ci/npm-licenses.sh, run by ci.yml before the check itself, so a
# broken check cannot pass every pull request.
# Usage: ci/npm-licenses-test.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0

cat >"$work/deny.toml" <<'TOML'
[advisories]
allow = [
    "GPL-3.0-only",
]
[licenses]
allow = [
    "MIT",
    # "Zlib" is not wanted
    "ISC", # not "0BSD"
]
[bans]
TOML

# lock <expected exit> <description> <the package's fields as JSON>
lock() {
  local expected=$1 what=$2 got=0
  printf '{"lockfileVersion": 3, "packages": {"": {}, "node_modules/a": %s}}' "$3" >"$work/lock.json"
  "$here/npm-licenses.sh" "$work/lock.json" "$work/deny.toml" >/dev/null 2>&1 || got=$?
  if [ "$got" = "$expected" ]; then
    echo "ok   $what"
  else
    echo "FAIL $what: expected exit $expected, got $got"
    failures=$((failures + 1))
  fi
}

lock 0 "a shipped package with an allowed licence" '{"license": "MIT"}'
lock 1 "a shipped package with another licence" '{"license": "GPL-3.0-only"}'
lock 0 "a tool with an allowed licence" '{"license": "MIT", "dev": true}'
lock 1 "a tool with another licence" '{"license": "GPL-3.0-only", "dev": true}'
lock 1 "a licence only a comment names" '{"license": "Zlib"}'
lock 1 "a licence only a comment behind another names" '{"license": "0BSD"}'
lock 1 "no licence named" '{}'
lock 1 "part of an allowed name" '{"license": "MI"}'
lock 0 "a choice with one allowed" '{"license": "(GPL-3.0-only OR MIT)"}'
lock 1 "a choice with none allowed" '{"license": "(GPL-3.0-only OR Zlib)"}'
lock 0 "both, all allowed" '{"license": "MIT AND ISC"}'
lock 1 "both, one not allowed" '{"license": "MIT AND GPL-3.0-only"}'
lock 1 "brackets inside" '{"license": "MIT AND (ISC OR GPL-3.0-only)"}'
lock 1 "brackets inside, an allowed one last" '{"license": "GPL-3.0-only AND (ISC OR MIT)"}'

# A list on one line is not read, and the next one must not stand in for it.
printf '[licenses]\nallow = ["MIT"]\nexceptions = [\n    "GPL-3.0-only",\n]\n' >"$work/deny.toml"
lock 1 "a list in another form" '{"license": "GPL-3.0-only"}'
lock 1 "a list in another form, a licence in it" '{"license": "MIT"}'
printf '[licenses]\nallow = [\n    "MIT",\n    ]\nexceptions = [\n    "GPL-3.0-only",\n]\n' >"$work/deny.toml"
lock 1 "a list whose end is indented, a licence of the next" '{"license": "GPL-3.0-only"}'

[ "$failures" = 0 ] || { echo "$failures failed" >&2; exit 1; }

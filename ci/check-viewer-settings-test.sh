#!/usr/bin/env bash
# Tests for ci/check-viewer-settings.sh, run by ci.yml before the check itself.
# Usage: ci/check-viewer-settings-test.sh
set -euo pipefail
script=$(cd "$(dirname "$0")" && pwd)/check-viewer-settings.sh
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0

cd "$work"
git init -q -b main
git config user.name test
git config user.email test@example.com
git config commit.gpgsign false
mkdir -p viewer/src viewer/test
echo node_modules >viewer/.gitignore
touch viewer/{.oxlintrc.json,.oxfmtrc.json,tsconfig.json,vite.config.ts,package.json} viewer/src/{app.ts,format.ts} viewer/test/app.test.ts
git add -A
git commit -q -m base

# files <expected exit> <description> <command>: runs the command on the base,
# commits what it changed and checks the result.
files() {
  local expected=$1 what=$2 got=0
  git checkout -q -B case main
  sh -c "$3"
  git add -A -f
  git commit -q --allow-empty -m case
  "$script" "$work" >/dev/null 2>&1 || got=$?
  if [ "$got" = "$expected" ]; then
    echo "ok   $what"
  else
    echo "FAIL $what: expected exit $expected, got $got"
    failures=$((failures + 1))
  fi
}

files 0 "the locked files only" true
files 0 "another source file" 'echo x >viewer/src/prettier-names.ts'
files 1 "settings of Oxlint in a folder" 'echo {} >viewer/src/.oxlintrc.json'
files 1 "settings of Oxlint in another form" 'echo x >viewer/oxlint.config.ts'
files 1 "settings of Oxfmt in a folder" 'echo {} >viewer/src/.oxfmtrc.jsonc'
files 1 "an ignore file of ESLint, which Oxlint obeys" 'echo src >viewer/.eslintignore'
files 1 "the same at the root of the repository" 'echo viewer/src >.eslintignore'
files 1 "settings of npm, which can switch the audit off" 'echo audit-level=none >viewer/.npmrc'
files 1 "a committed package" 'mkdir -p viewer/src/node_modules; echo x >viewer/src/node_modules/a.ts'
files 1 "an ignore file of Prettier, which Oxfmt obeys" 'echo src >viewer/.prettierignore'
files 1 "settings of Vitest" 'echo x >viewer/vitest.config.ts'
files 1 "a second tsconfig" 'echo {} >viewer/src/tsconfig.json'
files 1 "a .gitignore in a folder" 'echo app.ts >viewer/src/.gitignore'
files 1 "a committed file on the viewer's .gitignore" 'echo app.ts >>viewer/.gitignore'
files 1 "a committed file on the repository's .gitignore" 'echo "viewer/test/*" >.gitignore'

[ "$failures" = 0 ] || { echo "$failures failed" >&2; exit 1; }

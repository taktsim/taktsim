#!/usr/bin/env bash
# Tests for ci/site-changes.sh. site.yml runs them before deciding, so a
# broken decision fails the job instead of skipping the build.
#
# Each case commits files to a scratch repository and checks the decision.
# Usage: ci/site-changes-test.sh
set -euo pipefail
script=$(cd "$(dirname "$0")" && pwd)/site-changes.sh
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0

mkdir "$work/repo"
cd "$work/repo"
git init -q -b main
git config user.name test
git config user.email test@example.com
git config commit.gpgsign false
mkdir -p crates/core/src docs/adr website .github/workflows
echo 'fn main() {}' >crates/core/src/lib.rs
echo '# Summary' >docs/SUMMARY.md
echo 'title' >website/book.toml
echo 'name: site' >.github/workflows/site.yml
echo 'name: ci' >.github/workflows/ci.yml
git add -A
git commit -q -m base
base=$(git rev-parse HEAD)

# The directory the script is run from, inside the scratch repository.
from=.

# check <expected> <description> <event> <base> <head>
# The run's summary is switched off, so that a case never writes to the
# summary of the job that runs these tests.
check() {
  local expected=$1 what=$2
  shift 2
  local got
  got=$(cd "$from" && GITHUB_STEP_SUMMARY='' "$script" "$@" 2>/dev/null)
  if [ "$got" = "build=$expected" ]; then
    echo "ok   $what"
  else
    echo "FAIL $what: expected build=$expected, got $got"
    failures=$((failures + 1))
  fi
}

# change <expected> <description> <command...>: runs the command on a branch
# from base, commits, and checks the decision for a pull request.
change() {
  local expected=$1 what=$2
  shift 2
  git checkout -q -B case "$base"
  "$@"
  git add -A
  git commit -q --allow-empty -m case
  check "$expected" "$what" pull_request "$base" HEAD
}

change true "a docs page" sh -c 'echo more >>docs/SUMMARY.md'
change true "a new ADR" sh -c 'echo x >docs/adr/0028-x.md'
change true "the site configuration" sh -c 'echo more >>website/book.toml'
change true "the site workflow" sh -c 'echo more >>.github/workflows/site.yml'
change true "the page that plays a line" sh -c 'mkdir -p ci; echo x >ci/playable-line.sh'
change true "docs and Rust together" sh -c 'echo more >>docs/SUMMARY.md; echo "// x" >>crates/core/src/lib.rs'
change true "a deleted docs page" git rm -q docs/SUMMARY.md
change true "a file moved out of docs" git mv docs/SUMMARY.md SUMMARY.md
change true "a file moved into docs" git mv crates/core/src/lib.rs docs/lib.rs
change false "Rust source only" sh -c 'echo "// x" >>crates/core/src/lib.rs'
change false "another workflow" sh -c 'echo more >>.github/workflows/ci.yml'
change false "a new file outside the site" sh -c 'echo x >Cargo.lock'
change false "no change at all" true

# The paths are those of the repository, not of the directory the script
# happens to run from.
from=crates
change true "a docs page, run from a subdirectory" sh -c 'echo more >>docs/SUMMARY.md'
change false "Rust source only, run from a subdirectory" sh -c 'echo "// x" >>crates/core/src/lib.rs'
from=.

# main moved on in docs/ after the branch was cut. The branch touches no
# docs, and three dots compare it from where it left main: not built.
git checkout -q -B case "$base"
echo "// x" >>crates/core/src/lib.rs
git commit -q -am case
head=$(git rev-parse HEAD)
git checkout -q main
echo more >>docs/SUMMARY.md
git commit -q -am "main moves on"
check false "main changed docs, the branch did not" pull_request main "$head"

# When the change cannot be read, and when it is not a pull request: build.
# The branch checked out touches no docs, so an empty base or head that git
# read as HEAD would say "no change"; each guard has to catch its own case.
git checkout -q case
check true "a base the repository does not have" pull_request 0000000000000000000000000000000000000000 "$head"
check true "no base and no head" pull_request "" ""
check true "no base" pull_request "" "$head"
check true "no head" pull_request "$base" ""
check true "a push to main" push "" ""
check true "a manual run" workflow_dispatch "" ""

# A build that is left out is noted in the run's summary; a build is not.
summary=$work/summary
: >"$summary"
(GITHUB_STEP_SUMMARY=$summary "$script" pull_request "$base" "$head" >/dev/null 2>&1)
if grep -q "the site is not built" "$summary"; then
  echo "ok   a build left out is noted in the summary"
else
  echo "FAIL a build left out is noted in the summary"
  failures=$((failures + 1))
fi
: >"$summary"
(GITHUB_STEP_SUMMARY=$summary "$script" push "" "" >/dev/null 2>&1)
if [ -s "$summary" ]; then
  echo "FAIL a build writes nothing to the summary"
  failures=$((failures + 1))
else
  echo "ok   a build writes nothing to the summary"
fi

if [ "$failures" -gt 0 ]; then
  echo "$failures case(s) failed"
  exit 1
fi
echo "all cases passed"

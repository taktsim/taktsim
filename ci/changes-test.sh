#!/usr/bin/env bash
# Tests for ci/changes.sh. ci.yml and bench.yml run them before deciding, so
# a broken decision fails the job instead of skipping the gates.
#
# Each case commits files to a scratch repository and checks the decision.
# Usage: ci/changes-test.sh
set -euo pipefail
script=$(cd "$(dirname "$0")" && pwd)/changes.sh
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0

cd "$work"
git init -q -b main
git config user.name test
git config user.email test@example.com
git config commit.gpgsign false
mkdir -p crates/core/src docs/concepts docs/adr website
echo 'fn main() {}' >crates/core/src/lib.rs
echo '# Spec' >docs/spec.md
echo '# Roadmap' >docs/roadmap.md
echo '# Introduction' >docs/introduction.md
echo '# Try it' >docs/try-it.md
echo '# Page 1' >docs/concepts/01-production-line.md
echo '# Read me' >crates/core/README.md
echo 'root' >README.md
git add -A
git commit -q -m base
base=$(git rev-parse HEAD)

# change <expected> <description> <command...>: runs the command on a branch
# from base, commits, and checks the decision for base...HEAD. Expected is
# true (every gate), page (only those that the viewer's page or a document read
# by tests can affect) or false.
change() {
  local expected=$1 what=$2
  shift 2
  git checkout -q -B case "$base"
  "$@"
  git add -A
  git commit -q --allow-empty -m case
  local got want
  case "$expected" in
    page) want="rust=true engine=false" ;;
    *) want="rust=$expected engine=$expected" ;;
  esac
  got=$("$script" "$base" HEAD 2>/dev/null | paste -sd ' ')
  if [ "$got" = "$want" ]; then
    echo "ok   $what"
  else
    echo "FAIL $what: expected $want, got $got"
    failures=$((failures + 1))
  fi
}

change false "docs only" sh -c 'echo more >>docs/roadmap.md; echo x >docs/adr/0001-x.md'
change false "site only" sh -c 'echo x >website/book.toml'
change true "the colours, which the viewer's page is built from" sh -c 'mkdir -p website/theme; echo x >website/theme/tokens.json'
change true "a font, which the viewer's page contains" sh -c 'mkdir -p website/theme/fonts; echo x >website/theme/fonts/a.woff2'
change false "another file of the theme" sh -c 'mkdir -p website/theme; echo x >website/theme/site.css'
change true "the version of Node, which the viewer's job uses" sh -c 'echo 24 >.nvmrc'
change false "top-level Markdown" sh -c 'echo x >CONTRIBUTING.md; echo x >CLAUDE.md'
change page "the README, which tests read" sh -c 'echo more >>README.md'
change page "the spec, which only the test jobs read" sh -c 'echo more >>docs/spec.md'
change page "the introduction, which tests read" sh -c 'echo more >>docs/introduction.md'
change page "the try-it page, which tests read" sh -c 'echo more >>docs/try-it.md'
change page "the explore-more page, which tests read" sh -c 'echo x >docs/try-it-more.md'
change page "the tried-it template, which tests read" sh -c 'mkdir -p .github/ISSUE_TEMPLATE; echo x >.github/ISSUE_TEMPLATE/tried-it.yml'
change false "another issue template" sh -c 'mkdir -p .github/ISSUE_TEMPLATE; echo x >.github/ISSUE_TEMPLATE/bug.yml'
change page "the tutorial, which tests read" sh -c 'echo x >docs/tutorial.md'
change page "the CLI reference, which tests read" sh -c 'echo x >docs/cli-reference.md'
change page "a concept page, which tests read" sh -c 'echo more >>docs/concepts/01-production-line.md'
change page "ADR-0022, which tests read" sh -c 'mkdir -p docs/adr; echo x >docs/adr/0022-components-source-machine-buffer-sink.md'
change page "ADR-0066, which tests read" sh -c 'mkdir -p docs/adr; echo x >docs/adr/0066-shapes-of-ones-own.md'
change true "the concept page that the docs job reads too" sh -c 'echo x >docs/concepts/12-scrap-rework.md'
change page "a new concept page" sh -c 'echo x >docs/concepts/09-new.md'
change false "site and PR workflows" sh -c 'mkdir -p .github/workflows; echo x >.github/workflows/site.yml; echo x >.github/workflows/pr.yml'
change false "the scripts of the site" sh -c 'mkdir -p ci; echo x >ci/playable-line.sh; echo x >ci/site-changes.sh; echo x >ci/site-changes-test.sh'
change page "the README, a try-it page and the site" sh -c 'mkdir -p ci .github/workflows website; echo more >>README.md; echo x >docs/try-it-more.md; echo x >ci/playable-line.sh; echo x >.github/workflows/site.yml; echo x >website/a.sha256'
change true "the README and Rust together" sh -c 'echo more >>README.md; echo "// x" >>crates/core/src/lib.rs'
change false "no change at all" true
change page "the viewer's sources and its built page" sh -c 'mkdir -p viewer/src crates/taktsim-cli/viewer; echo x >viewer/src/app.ts; echo x >crates/taktsim-cli/viewer/viewer.js'
change page "the viewer and documentation" sh -c 'mkdir -p viewer; echo x >viewer/README.md; echo more >>docs/roadmap.md'
change true "the viewer and Rust together" sh -c 'mkdir -p viewer; echo x >viewer/README.md; echo "// x" >>crates/core/src/lib.rs'
change true "the program's part of the viewer" sh -c 'mkdir -p crates/taktsim-cli/src/view; echo x >crates/taktsim-cli/src/view/page.rs'
change true "Rust source" sh -c 'echo "// x" >>crates/core/src/lib.rs'
change true "docs and Rust together" sh -c 'echo more >>docs/roadmap.md; echo "// x" >>crates/core/src/lib.rs'
change true "Markdown inside a crate" sh -c 'echo more >>crates/core/README.md'
change true "the ci workflow" sh -c 'mkdir -p .github/workflows; echo x >.github/workflows/ci.yml'
change true "the bench workflow" sh -c 'mkdir -p .github/workflows; echo x >.github/workflows/bench.yml'
change true "a ci script" sh -c 'mkdir -p ci; echo x >ci/changes.sh'
change true "a file not on the list" sh -c 'echo x >Cargo.lock'
change true "a file moved from a crate to docs" git mv crates/core/src/lib.rs docs/lib.rs
change true "a deleted crate file" git rm -q crates/core/src/lib.rs

# A base the repository does not have, as on the first push of a branch.
got=$("$script" 0000000000000000000000000000000000000000 HEAD 2>/dev/null | paste -sd ' ')
if [ "$got" = "rust=true engine=true" ]; then
  echo "ok   unknown base"
else
  echo "FAIL unknown base: expected rust=true engine=true, got $got"
  failures=$((failures + 1))
fi

if [ "$failures" -gt 0 ]; then
  echo "$failures case(s) failed"
  exit 1
fi
echo "all cases passed"

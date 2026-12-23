#!/usr/bin/env bash
# Decides whether a change can affect the Rust and viewer gates (ci.yml)
# and the instruction-count gate (bench.yml). Prints `rust=true` or `rust=false`
# for $GITHUB_OUTPUT on stdout, and the reason on stderr.
#
# The gates are skipped only if every changed file is on the list in
# skippable() below: files that no build, test, lint or benchmark reads. Any
# other file, or a range that cannot be diffed, runs everything. Renames
# count as a deletion and an addition, so moving a file out of crates/ runs
# the gates too.
#
# Usage: ci/changes.sh <base> <head>
set -euo pipefail
base=$1 head=$2

# Some documents are read by tests, which load and run the models they show
# and pin results taken from them: README.md and docs/spec.md
# (taktsim-model's examples.rs), README.md, docs/introduction.md and the
# concept pages and ADR-0022 (taktsim-components' docs_examples.rs), and
# docs/try-it.md and docs/try-it-more.md (taktsim-cli's try_it.rs,
# compare.rs and what_if.rs; try_it.rs also reads the "I tried it" issue
# template), and docs/tutorial.md and
# docs/cli-reference.md (taktsim-cli's tutorial.rs and cli_reference.rs,
# taktsim-run's compare.rs; ADR-0044). Changing one runs the gates, so
# a docs-only pull request cannot leave main failing for the next.
# A test that reads another document adds it here.
#
# The viewer's page is built from the colours and fonts in website/theme/,
# and its job takes the version of Node from .nvmrc.
skippable() {
  case "$1" in
    README.md | docs/spec.md | docs/introduction.md | docs/concepts/*) return 1 ;;
    docs/try-it.md | docs/try-it-more.md) return 1 ;;
    docs/tutorial.md | docs/cli-reference.md) return 1 ;;
    docs/adr/0022-components-source-machine-buffer-sink.md) return 1 ;;
    .github/ISSUE_TEMPLATE/tried-it.yml) return 1 ;;
    website/theme/tokens.json | website/theme/fonts/* | .nvmrc) return 1 ;;
    docs/* | website/*) return 0 ;;
    CONTRIBUTING.md | CLAUDE.md | CODE_OF_CONDUCT.md | SECURITY.md) return 0 ;;
    LICENSE-APACHE | LICENSE-MIT | cliff.toml) return 0 ;;
    .github/ISSUE_TEMPLATE/* | .github/pull_request_template.md) return 0 ;;
    .github/CODEOWNERS | .github/dependabot.yml) return 0 ;;
    .github/workflows/site.yml | .github/workflows/pr.yml) return 0 ;;
    *) return 1 ;;
  esac
}

run_all() {
  echo "$1: the Rust and viewer gates run" >&2
  echo "rust=true"
  exit 0
}

if ! git cat-file -e "$base^{commit}" 2>/dev/null; then
  run_all "base $base is not a commit here (first push of a branch?)"
fi
if ! files=$(git diff --name-only --no-renames "$base...$head"); then
  run_all "cannot diff $base...$head"
fi

while IFS= read -r f; do
  [ -z "$f" ] && continue
  if ! skippable "$f"; then
    run_all "$f changed"
  fi
done <<<"$files"

echo "only documentation, site or repository files changed: the Rust and viewer gates are skipped" >&2
echo "rust=false"

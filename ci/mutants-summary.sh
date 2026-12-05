#!/usr/bin/env bash
# Writes a Markdown summary of a cargo-mutants run (ADR-0007), for the CI
# job summary: the counts, the score, and each missed mutant.
# Usage: ci/mutants-summary.sh [mutants.out] [changed|all]
#   changed (default): a pull request's run on the core code it changes
#   all: the nightly run on every mutant of core (ADR-0031 §6)
set -euo pipefail
out=${1:-mutants.out}
scope=${2:-changed}

count() { if [ -f "$out/$1.txt" ]; then grep -c . "$out/$1.txt" || true; else echo 0; fi; }

case "$scope" in
  changed) echo "## Mutation testing (taktsim-core, changed code)" ;;
  all) echo "## Mutation testing (taktsim-core, every mutant)" ;;
  *)
    echo "usage: ci/mutants-summary.sh [mutants.out] [changed|all]" >&2
    exit 2
    ;;
esac
echo
if [ ! -d "$out" ]; then
  case "$scope" in
    changed) echo "No mutants: this change does not touch taktsim-core." ;;
    all) echo "No mutants were tested: cargo-mutants wrote no \`$out\`; see the log." ;;
  esac
  exit 0
fi
caught=$(count caught) missed=$(count missed) timeout=$(count timeout) unviable=$(count unviable)
echo "| caught | timed out (counts as caught) | missed | unviable |"
echo "| --- | --- | --- | --- |"
echo "| $caught | $timeout | $missed | $unviable |"
viable=$((caught + timeout + missed))
if [ "$viable" -gt 0 ]; then
  echo
  # Caught or timed out, of the viable mutants; v1.0 requires 80 % (spec §11, ADR-0007).
  awk -v k=$((caught + timeout)) -v n="$viable" \
    'BEGIN { printf "Mutation score: %d of %d viable mutants caught, %.1f %% (v1.0 requires 80 %%).\n", k, n, 100 * k / n }'
fi
if [ "$missed" -gt 0 ]; then
  echo
  echo "Missed mutants: add a test that fails for each, or, if it is"
  echo "equivalent, list it in \`.cargo/mutants.toml\` with the reason."
  echo
  sed 's/^/- `/; s/$/`/' "$out/missed.txt"
fi

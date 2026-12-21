#!/usr/bin/env bash
# A8 (spec §11, ADR-0031 §1): the README's example, timed from the CLI and from
# Rust in a release build. Builds the `taktsim` binary and examples/readme.rs,
# then runs the ignored test a8_the_readme_example_runs_in_under_a_second of
# crates/taktsim-cli/tests/readme.rs, which reads the example from README.md,
# runs each half 10 times in fresh directories, and fails if a median is 1 s or
# more (ADR-0007: release binary, run only, excluding the build; ADR-0010:
# median of at least 10 runs). Prints the test's table, also when it fails.
# Runs on every tier-1 target on main (ci/ci-targets.sh), Windows included (Git Bash).
# Usage: ci/readme-timing.sh
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release --locked -p taktsim-cli --bin taktsim --example readme >&2
status=0
log=$(cargo nextest run --release --locked -p taktsim-cli --test readme \
  --run-ignored ignored-only --no-capture \
  -E 'test(=a8_the_readme_example_runs_in_under_a_second)' 2>&1) || status=$?
echo "$log" >&2
echo "### A8: the README example in under 1 s (release build, median of 10 runs)"
echo
# The processor is per job: GitHub gives each job a machine of its own.
case "$(uname -s)" in
  Linux) cpu=$(awk -F': ' '/^model name/ { print $2; exit }' /proc/cpuinfo) ;;
  Darwin) cpu=$(sysctl -n machdep.cpu.brand_string 2>/dev/null || true) ;;
  *) cpu=${PROCESSOR_IDENTIFIER:-} ;;
esac
echo "Runner: $(uname -sm), processor: ${cpu:-not reported}"
echo
grep '^| ' <<<"$log" || echo "No table: the test did not get as far as timing; see the log."
exit "$status"

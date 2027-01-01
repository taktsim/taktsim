#!/usr/bin/env bash
# The statistical tests: A1 (the analytical suite), A2 (coverage of the
# confidence intervals), A3 (warm-up recovery), B5 (compare's error rate
# and power, ADR-0036 §14, and its rule over shifts, ADR-0037 §10),
# B11, B12 and the claim of §5 (the what-if's coverage and error rate,
# ADR-0038 §14), and the search of `calibrate` on four generated lines
# (ADR-0073 §8), each of which runs hundreds or thousands of seeded
# experiments. ADR-0025 §7 and ADR-0027 §8 planned a
# separate required job for them once they made the test jobs too slow; the
# owner approved it on 2026-12-05.
#
# Prints a nextest filterset (https://nexte.st/docs/filtersets/). The
# statistics job of ci.yml runs the set in a release build on ubuntu-24.04;
# the test and coverage jobs run its complement. Both sides read this one
# list, so every test runs in exactly one of them: a test that is renamed
# and no longer matches here falls back to the test jobs, on every target,
# and is never dropped.
#
# Their seeds are fixed, so their counts are the same on every target
# (ADR-0025 §11); the trace-hashes job checks that the engine gives the
# same bytes on every target.
#
# The statistics job compiles only the test binaries named here, not all of
# the package's: --build prints them as cargo's arguments, read from this list.
# So every line names its binary. The set is limited to the binaries that
# --build prints: a line without one, or with one from another package, matches
# nothing in the set, so its test stays in the complement and still runs in the
# test jobs.
#
# Usage: ci/statistics-filter.sh            the statistical tests
#        ci/statistics-filter.sh --others   every other test
#        ci/statistics-filter.sh --build    cargo's arguments to compile them
set -euo pipefail

package=taktsim-run
list=$(tr -s ' \n' ' ' <<'EOF'
(binary_id(taktsim-run::analytical) & (
  test(/^a1_theory_lies_in_the_simulated_interval::/)
  | test(=a2_coverage_on_the_analytical_cases)
))
| (binary_id(taktsim-run::coverage) & (
  test(=a2_fixed_n_coverage_on_mm1) | test(=sequential_coverage_on_mm1)
))
| (binary_id(taktsim-run::warm_up_recovery)
  & test(=a3_mser5_recovers_the_end_of_a_known_transient))
| (binary_id(taktsim-run::compare_coverage) & (
  test(=b5_false_failures_stay_within_the_error_rate)
  | test(=b5_a_wrong_cycle_time_is_found)
))
| (binary_id(taktsim-run::compare_calendar_coverage) & (
  test(=calendar_periods_keep_the_error_rate)
  | test(=calendar_periods_find_a_wrong_cycle_time)
))
| (binary_id(taktsim-run::what_if_coverage) & (
  test(=b11_paired_coverage_on_the_analytical_cases)
  | test(=b12_share_coverage_on_a_poisson_count)
  | test(=a_model_against_itself_is_rarely_called_different)
))
| (binary_id(taktsim-run::calibrate_recovery)
  & test(=calibrate_finds_four_lines_again))
EOF
)
binaries=$(grep -o "binary_id($package::[^)]*)" <<<"$list" | sort -u)
filter="($(paste -sd '|' <<<"$binaries")) & (${list% })"

case "${1:-}" in
  "") echo "$filter" ;;
  --others) echo "not ($filter)" ;;
  --build)
    tests=$(sed 's/.*::\(.*\))/--test \1/' <<<"$binaries")
    echo "-p $package" $tests
    ;;
  *)
    echo "usage: ci/statistics-filter.sh [--others | --build]" >&2
    exit 2
    ;;
esac

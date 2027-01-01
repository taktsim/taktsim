#!/usr/bin/env bash
# Runs a test on one processor core; cargo-nextest calls it for every test of
# the coverage job (ci.yml), as the runner of the target.
#
# Coverage counts every executed region in counters that all threads of a
# process share. Threads that run the same engine code write to the same cache
# lines and wait for each other, so a test that runs replications in parallel
# took as long on four cores as on one, and kept the other tests off those
# cores. With one core per test, nextest still runs as many tests at a time as
# there are cores. The number of threads reaches no result (ADR-0025 §8). That it
# does not is tested in the test jobs, which use all cores: here a run with
# `--threads 8` has one thread too.
#
# NEXTEST_TEST_GLOBAL_SLOT is a number from 0 that no other running test has
# (https://nexte.st/docs/configuration/env-vars/). It is not set while nextest
# lists the tests: that runs as it is.
#
# Usage: ci/one-core.sh <program> [<argument>...]
set -euo pipefail
if [ -z "${NEXTEST_TEST_GLOBAL_SLOT:-}" ]; then
  exec "$@"
fi
exec taskset --cpu-list "$((NEXTEST_TEST_GLOBAL_SLOT % $(nproc --all)))" "$@"

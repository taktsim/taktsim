#!/usr/bin/env bash
# Decides on which tier-1 targets (ADR-0010) the jobs test and readme of
# ci.yml run. On main, all four. On a pull request, the two Linux ones; GitHub's
# macOS and Windows machines are too scarce and too slow to wait for on every
# pull request (owner, 2026-12-21; ADR-0010, amendment of that day). The label
# `all-targets` on a pull request asks for all four.
#
# Prints three lines for $GITHUB_OUTPUT:
#   run=<JSON matrix: target and machine of each target that runs>
#   count=<how many run>
#   stand_in=<JSON list of the targets whose required checks only say "not run">
# If the change cannot affect the tests (ci/changes.sh says rust=false), none
# runs and all four are on the second list.
#
# Usage: ci/ci-targets.sh <rust: true|false> <event name> <has all-targets: true|false>
set -euo pipefail
rust=$1 event=$2 label=$3

linux=("x86_64-unknown-linux-gnu ubuntu-24.04" "aarch64-unknown-linux-gnu ubuntu-24.04-arm")
others=("x86_64-pc-windows-msvc windows-2025" "aarch64-apple-darwin macos-15")

run=() stand_in=()
if [ "$rust" = false ]; then
  stand_in=("${linux[@]}" "${others[@]}")
elif [ "$event" = pull_request ] && [ "$label" = false ]; then
  run=("${linux[@]}")
  stand_in=("${others[@]}")
else
  # Anything unexpected runs everything.
  run=("${linux[@]}" "${others[@]}")
fi

runs="" names=""
for t in "${run[@]}"; do
  runs+="${runs:+,}{\"target\":\"${t% *}\",\"os\":\"${t#* }\"}"
done
for t in "${stand_in[@]}"; do
  names+="${names:+,}\"${t% *}\""
done
echo "run=[$runs]"
echo "count=${#run[@]}"
echo "stand_in=[$names]"

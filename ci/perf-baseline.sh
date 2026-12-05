#!/usr/bin/env bash
# The performance baseline of the v0.1 release (roadmap M13, ADR-0031 §2): events
# per second on spec §9's reference line model (benchmarks/models/line_20.yaml,
# 20 components, 8 h), with invariant checks on and off, and peak memory. Each
# measurement runs the model's 8 h experiment for seeds 1..<replications>, one
# after the other on one thread, with no trace, and times the runs only; each is
# repeated <runs> times and the table shows the median, with min and max
# (ADR-0010: absolute numbers come from the CI proxy runner, median of at least
# 10 runs). Every repetition must process the same number of events. Needs
# Linux: peak memory is the process's VmHWM.
# Usage: ci/perf-baseline.sh [replications] [runs]   (defaults: 200 10)
set -euo pipefail
cd "$(dirname "$0")/.."
replications=${1:-200}
runs=${2:-10}
model=benchmarks/models/line_20.yaml

cargo build --release --locked -p taktsim-bench --example measure >&2
bin=target/release/examples/measure

field() { grep -o "$1=[^ ]*" <<<"$2" | cut -d= -f2; }
median() { sort -n | awk '{ a[NR] = $1 } END { print (NR % 2) ? a[(NR + 1) / 2] : (a[NR / 2] + a[NR / 2 + 1]) / 2 }'; }
fmt() { awk '{ printf "%\047.0f", $1 }'; }

# Runs one mode <runs> times; prints a table row.
row() {
  local mode=$1 events="" rates="" peaks="" out e
  for _ in $(seq "$runs"); do
    out=$("$bin" events "$model" "$mode" "$replications")
    e=$(field events "$out")
    if [ -n "$events" ] && [ "$e" != "$events" ]; then
      echo "error: $mode: $e events, an earlier run had $events" >&2
      exit 1
    fi
    events=$e
    rates+="$(field events_per_second "$out")"$'\n'
    peaks+="$(field peak_rss_kib "$out")"$'\n'
  done
  rates=$(sed '/^$/d' <<<"$rates")
  peaks=$(sed '/^$/d' <<<"$peaks")
  printf '| %s | %s | %s | %s | %s | %s |\n' "$mode" "$(fmt <<<"$events")" \
    "$(median <<<"$rates" | fmt)" "$(sort -n <<<"$rates" | head -n1 | fmt)" \
    "$(sort -n <<<"$rates" | tail -n1 | fmt)" \
    "$(median <<<"$peaks" | awk '{ printf "%.1f", $1 / 1024 }')"
}

cpu=$(awk -F': ' '/^model name/ { print $2; exit }' /proc/cpuinfo)
echo "### Performance baseline: reference line, $replications replications × 8 h, $runs runs per mode"
echo
echo "Runner: $(uname -sm), $(nproc) CPUs ($cpu), $(awk '/MemTotal/ {printf "%.1f GiB", $2 / 1048576}' /proc/meminfo); commit $(git rev-parse --short HEAD)"
echo
echo "| checks | events per measurement | median events/s | min | max | median peak RSS (MiB) |"
echo "| --- | --- | --- | --- | --- | --- |"
row checks
row unchecked
echo
echo "One thread; the time of the runs only (not loading or building); no trace."

#!/usr/bin/env bash
# The performance baseline of the releases (roadmap M13, ADR-0031 §2; M20, ADR-0040): events
# per second on spec §9's reference line model (benchmarks/models/line_20.yaml,
# 20 components, 8 h), with invariant checks on and off, and peak memory. Each
# measurement runs the model's 8 h experiment for seeds 1..<replications>, one
# after the other on one thread, with no trace, and times the runs only; each is
# repeated <runs> times and the table shows the median, with min and max
# (ADR-0010: absolute numbers come from the CI proxy runner, median of at least
# 10 runs). Every repetition must process the same number of events. Needs
# Linux: peak memory is the process's VmHWM.
#
# From v0.2 the targets are required (ADR-0007, ADR-0040): the script fails if
# the median is below 200,000 events per second with checks on or below
# 1,000,000 with checks off. Below the table, the same measurement with checks
# on for every reference model in benchmarks/models/ (<model_replications>
# replications each), for orientation, not gated: spec §9 states its target on
# the reference line.
# Usage: ci/perf-baseline.sh [replications] [runs] [model_replications]
#        (defaults: 200 10 100)
set -euo pipefail
cd "$(dirname "$0")/.."
replications=${1:-200}
runs=${2:-10}
model_replications=${3:-100}
model=benchmarks/models/line_20.yaml
# Spec §9's targets, events per second per core (ADR-0040).
target_checks=200000
target_unchecked=1000000

cargo build --release --locked -p taktsim-bench --example measure >&2
bin=target/release/examples/measure

field() { grep -o "$1=[^ ]*" <<<"$2" | cut -d= -f2; }
median() { sort -n | awk '{ a[NR] = $1 } END { printf "%.1f\n", (NR % 2) ? a[(NR + 1) / 2] : (a[NR / 2] + a[NR / 2 + 1]) / 2 }'; }
fmt() { awk '{ printf "%\047.0f", $1 }'; }

# Runs one mode on one model <runs> times; prints a table row and writes the
# median events per second to $medians/<label>.
medians=$(mktemp -d)
trap 'rm -rf "$medians"' EXIT
row() {
  local mode=$1 model=$2 replications=$3 label=$4 events="" rates="" peaks="" out e
  for _ in $(seq "$runs"); do
    out=$("$bin" events "$model" "$mode" "$replications")
    e=$(field events "$out")
    if [ -n "$events" ] && [ "$e" != "$events" ]; then
      echo "error: $label: $e events, an earlier run had $events" >&2
      exit 1
    fi
    events=$e
    rates+="$(field events_per_second "$out")"$'\n'
    peaks+="$(field peak_rss_kib "$out")"$'\n'
  done
  rates=$(sed '/^$/d' <<<"$rates")
  peaks=$(sed '/^$/d' <<<"$peaks")
  median <<<"$rates" >"$medians/$label"
  printf '| %s | %s | %s | %s | %s | %s |\n' "$label" "$(fmt <<<"$events")" \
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
row checks "$model" "$replications" checks
row unchecked "$model" "$replications" unchecked
echo
echo "One thread; the time of the runs only (not loading or building); no trace."
echo

# The required targets (ADR-0007 from v0.2, ADR-0040).
fail=0
check() {
  local label=$1 target=$2 got
  got=$(cat "$medians/$label")
  if awk -v g="$got" -v t="$target" 'BEGIN { exit !(g >= t) }'; then
    echo "Target met, $label: median $(fmt <<<"$got") events/s ≥ $(fmt <<<"$target")."
  else
    echo "Target missed, $label: median $(fmt <<<"$got") events/s < $(fmt <<<"$target")."
    echo "error: $label: median $(fmt <<<"$got") events/s is below spec §9's target of $target" >&2
    fail=1
  fi
}
check checks "$target_checks"
check unchecked "$target_unchecked"
echo

echo "#### Every reference model, checks on, $model_replications replications, $runs runs each"
echo
echo "| model | events per measurement | median events/s | min | max | median peak RSS (MiB) |"
echo "| --- | --- | --- | --- | --- | --- |"
for m in benchmarks/models/*.yaml; do
  name=$(basename "$m" .yaml)
  row checks "$m" "$model_replications" "$name"
done
echo
echo "For orientation, not gated: spec §9 states its target on the reference line."
exit "$fail"

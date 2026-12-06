#!/usr/bin/env bash
# Spec §9's model-size target (roadmap M20, ADR-0040): 1,000 components and
# 10 million events in a run within 2 GB of memory, traces streamed to disk.
#
# The model is taktsim_bench::lines::line(1000, <horizon>), the one of
# ci/min-machine.sh: a Source, 499 pairs of a Buffer and a Machine, a Sink;
# 50 h gives over 10 million events. Each run goes in a transient systemd
# scope (cgroup v2) with MemoryMax=2000000000 (2 GB, not 2 GiB; the kernel
# rounds it down to a whole page) and
# MemorySwapMax=0, so a run that needed more memory is killed by the kernel
# instead of swapping, and fails here. The page cache of a trace being
# written counts against the limit too; the kernel reclaims it under the limit.
#
# Two modes, <runs> times each (ADR-0010: absolute numbers are a median of at
# least 10 runs), each mode in a scope of its own:
#   engine   `measure events <model> checks 1`: the run alone, in one process,
#            no trace; times the run only, peak memory is VmHWM;
#   cli      `taktsim run <model>` as a user runs it: loading, the run, its
#            trace streamed to the store (`run --no-traces` writes and folds
#            the same trace, ADR-0033 §7), the KPIs folded from it, the
#            result; timed from outside, peak memory is the child's ru_maxrss.
# Every run of a mode must give the same events (and, for cli, the same trace
# stream hash): the model and seed are the same.
#
# Fails if a run fails or is incomplete, has fewer than 10 million events, or
# differs from another run of its mode; if a process's peak resident memory is
# over 2 GB; if the kernel reports another memory limit than 2 GB or a swap
# limit other than 0; or if the scope swapped or killed anything for lack of
# memory.
#
# Needs Linux with systemd, cgroup v2, python3, jq and passwordless sudo: the
# GitHub-hosted ubuntu-24.04 runner, the CI proxy of ADR-0010.
# Usage: ci/model-size.sh [runs] [horizon]   (defaults: 10 50h)
set -euo pipefail
cd "$(dirname "$0")/.."
runs=${1:-10}
horizon=${2:-50h}
components=1000
min_events=10000000
limit_bytes=2000000000

cargo build --release --locked -p taktsim-cli --bin taktsim >&2
cargo build --release --locked -p taktsim-bench --example measure >&2
root=$(pwd)
dir=$(mktemp -d)
chmod 755 "$dir"
trap 'rm -rf "$dir"' EXIT
model=$dir/line-1000.yaml

"$root/target/release/examples/measure" line "$components" "$horizon" "$model" >&2
listed=$(grep -c '^  - {id: ' "$model")
if [ "$listed" -ne "$components" ]; then
  echo "error: the model lists $listed components, not $components" >&2
  exit 1
fi

# Runs a command, its stdout to a file; prints its exit code, wall time and peak
# resident memory (the waited-for child's ru_maxrss, KiB on Linux).
cat >"$dir/measure-child.py" <<'EOF'
import resource, subprocess, sys, time
start = time.monotonic()
with open(sys.argv[1], "wb") as out:
    code = subprocess.run(sys.argv[2:], stdout=out).returncode
seconds = time.monotonic() - start
kib = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
print(f"exit={code} seconds={seconds:.3f} max_rss_kib={kib}")
EOF

# Inside a scope: one mode, <runs> times. One line per run, then the scope's
# limits and peaks as the kernel reports them.
cat >"$dir/inner.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
cd "$1"
mode=$2
runs=$3
taktsim=$4
measure=$5
cg=/sys/fs/cgroup$(cut -d: -f3- /proc/self/cgroup)
read_cg() { cat "$cg/$1" 2>/dev/null || echo unknown; }
echo "memory_max=$(read_cg memory.max)"
echo "swap_max=$(read_cg memory.swap.max)"
for i in $(seq "$runs"); do
  case "$mode" in
    engine)
      out=$("$measure" events line-1000.yaml checks 1) || out="failed"
      echo "run $i $out"
      ;;
    cli)
      echo "run $i $(python3 measure-child.py "cli-$i.json" "$taktsim" run line-1000.yaml --store "store-$i" --format json)"
      # Each trace is about half a gigabyte; the result keeps its size and hash.
      rm -rf "store-$i"
      ;;
  esac
done
echo "memory_peak=$(read_cg memory.peak)"
echo "swap_peak=$(read_cg memory.swap.peak)"
echo "oom_kills=$(awk '$1 == "oom_kill" { print $2 }' "$cg/memory.events" 2>/dev/null || echo unknown)"
EOF

fail=0
err() { echo "error: $*" >&2; fail=1; }

user=$(id -un)
for mode in engine cli; do
  # A scope that fails (systemd-run itself, or its script) still prints what it
  # wrote, and the checks below report what is missing.
  code=0
  sudo systemd-run --scope --quiet --collect \
    -p MemoryMax="$limit_bytes" -p MemorySwapMax=0 \
    -- sudo -u "$user" -- bash "$dir/inner.sh" "$dir" "$mode" "$runs" \
    "$root/target/release/taktsim" "$root/target/release/examples/measure" \
    >"$dir/$mode.out" || code=$?
  cat "$dir/$mode.out" >&2
  [ "$code" = 0 ] || err "$mode: the scope exited with $code"
done
value() { awk -v k="$2" -F= '$1 == k { print $2 }' "$dir/$1.out"; }
# Empty, not a failure, for a key the line lacks (a run that was killed).
field() { grep -o "$1=[^ ]*" <<<"$2" | cut -d= -f2 || true; }
median() { sort -g | awk '{ a[NR] = $1 } END { print (NR % 2) ? a[(NR + 1) / 2] : (a[NR / 2] + a[NR / 2 + 1]) / 2 }'; }
mib() { awk '{ printf "%.1f", $1 / 1024 }'; }
fmt() { awk '{ printf "%\047.0f", $1 }'; }
two() { awk '{ printf "%.2f", $1 }'; }

for mode in engine cli; do
  # The kernel rounds the limit down to a whole page (4 KiB on the runner).
  max=$(value "$mode" memory_max)
  case "$max" in '' | *[!0-9]*) max=0 ;; esac
  [ "$max" -le "$limit_bytes" ] && [ "$max" -gt $((limit_bytes - 65536)) ] ||
    err "$mode: the scope's memory.max is $(value "$mode" memory_max), not 2 GB rounded down to a page"
  [ "$(value "$mode" swap_max)" = 0 ] ||
    err "$mode: the scope's memory.swap.max is $(value "$mode" swap_max), not 0"
  [ "$(value "$mode" oom_kills)" = 0 ] ||
    err "$mode: $(value "$mode" oom_kills) processes were killed for lack of memory"
  case "$(value "$mode" swap_peak)" in 0 | unknown) ;; *) err "$mode: the scope swapped: memory.swap.peak $(value "$mode" swap_peak)" ;; esac
done

# Collects one mode's runs into $dir/<mode>.rows, lines of
# "events seconds peak_kib identity". Not in a subshell, so err() counts.
collect() {
  local mode=$1 line i events seconds peak id json code
  for i in $(seq "$runs"); do
    line=$(grep "^run $i " "$dir/$mode.out" || true)
    case "$mode" in
      engine)
        events=$(field events "$line")
        seconds=$(field seconds "$line")
        peak=$(field peak_rss_kib "$line")
        id=$events
        if [ -z "$events" ] || [ -z "$seconds" ] || [ -z "$peak" ]; then
          err "engine run $i failed: ${line:-no output}"
          continue
        fi
        ;;
      cli)
        json=$dir/cli-$i.json
        code=$(field exit "$line")
        if [ "$code" != 0 ]; then
          err "cli run $i exited with ${code:-no code: killed with its wrapper}"
          continue
        fi
        [ "$(jq -r '.complete' "$json")" = true ] || err "cli run $i is not complete"
        events=$(jq -r '.runs[0].events' "$json")
        seconds=$(field seconds "$line")
        peak=$(field max_rss_kib "$line")
        id="$events $(jq -r '.runs[0].trace.stream_hash' "$json") $(jq -r '.runs[0].trace.bytes' "$json")"
        ;;
    esac
    [ "$events" -ge "$min_events" ] || err "$mode run $i has $events events, fewer than $min_events"
    case "$peak" in
      '' | *[!0-9]*) err "$mode run $i reported no peak memory ('$peak')"; continue ;;
    esac
    [ "$((peak * 1024))" -le "$limit_bytes" ] || err "$mode run $i peaked at $peak KiB resident, over 2 GB"
    echo "$events $seconds $peak $id" >>"$dir/$mode.rows"
  done
}

echo "### Model size: $components components, $horizon, within 2 GB (spec §9), $runs runs per mode"
echo
# The processor is per job: GitHub gives each job a machine of its own.
cpu=$(awk -F': ' '/^model name/ { print $2; exit }' /proc/cpuinfo)
echo "Runner: $(uname -sm), $(nproc) CPUs (${cpu:-model not reported}), $(awk '/MemTotal/ {printf "%.1f GiB", $2 / 1048576}' /proc/meminfo); commit $(git rev-parse --short HEAD)"
echo
echo "| mode | events per run | trace | median wall time (s) | min | max | median events/s | max peak RSS (MiB) | scope peak (MiB) |"
echo "| --- | --- | --- | --- | --- | --- | --- | --- | --- |"
for mode in engine cli; do
  : >"$dir/$mode.rows"
  collect "$mode"
  rows=$(sed '/^$/d' "$dir/$mode.rows")
  if [ -z "$rows" ]; then
    printf '| %s | – | – | – | – | – | – | – | – |\n' "$mode"
    continue
  fi
  ids=$(cut -d' ' -f4- <<<"$rows" | sort -u | wc -l)
  [ "$ids" -eq 1 ] || err "$mode: the runs differ (events, or trace hash and size): $(cut -d' ' -f4- <<<"$rows" | sort -u | tr '\n' ';')"
  [ "$(wc -l <<<"$rows")" -eq "$runs" ] || err "$mode: $(wc -l <<<"$rows") of $runs runs succeeded"
  events=$(head -n1 <<<"$rows" | cut -d' ' -f1)
  seconds=$(cut -d' ' -f2 <<<"$rows")
  trace="none"
  [ "$mode" = cli ] && trace="$(head -n1 <<<"$rows" | cut -d' ' -f6 | awk '{ printf "%.1f MiB to the store", $1 / 1048576 }')"
  med=$(median <<<"$seconds")
  printf '| %s | %s | %s | %s | %s | %s | %s | %s | %s |\n' "$mode" "$(fmt <<<"$events")" "$trace" \
    "$(two <<<"$med")" "$(sort -g <<<"$seconds" | head -n1 | two)" "$(sort -g <<<"$seconds" | tail -n1 | two)" \
    "$(awk -v e="$events" -v s="$med" 'BEGIN { printf "%\047.0f", e / s }')" \
    "$(cut -d' ' -f3 <<<"$rows" | sort -n | tail -n1 | mib)" \
    "$(value "$mode" memory_peak | awk '{ printf "%.1f", $1 / 1048576 }')"
done
echo
echo "engine: the run alone, in one process, no trace, its time only. cli: \`taktsim run\` end to end, the trace streamed to the store. Each mode in a scope of memory.max $(value cli memory_max) bytes, swap max $(value cli swap_max); swap peaks $(value engine swap_peak) and $(value cli swap_peak); OOM kills $(value engine oom_kills) and $(value cli oom_kills). The scope peak counts the page cache of the traces written. Components: $listed listed, the loader agreeing."
exit "$fail"

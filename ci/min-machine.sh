#!/usr/bin/env bash
# ADR-0010's minimum machine (roadmap M13, ADR-0031 §3): the 1,000-component model
# completes with 2 CPUs and 4 GiB of memory, without swapping.
#
# The model is taktsim_bench::lines::line(1000, <horizon>): a Source, 499 pairs of
# a Buffer and a Machine, a Sink. Its components are counted twice, by the loader
# (`measure line` refuses another count) and here, in the file's list.
#
# The runs go through the `taktsim` binary, as a user runs them, in a transient
# systemd scope: a cgroup v2 with MemoryMax=4G and MemorySwapMax=0, so a run that
# needed more memory is killed by the kernel instead of swapping, and fails here;
# AllowedCPUs and taskset give it two CPUs on two different cores, so it sees
# two (nproc, and the replications' thread pool); two hyperthreads of one core
# would be one core. First one run of the model's seed, then two seeds at
# once (--seed 1..2), both cores busy. The table shows each run's events, wall time
# and peak resident memory; below it, the scope's limits as the kernel reports them,
# its peak (page cache included), its swap peak and its OOM kills.
#
# Needs Linux with systemd, cgroup v2, python3, jq and passwordless sudo: the
# GitHub-hosted ubuntu-24.04 runner, the CI proxy of ADR-0010.
# Usage: ci/min-machine.sh [horizon]   (default 50h: over 10 million events)
set -euo pipefail
cd "$(dirname "$0")/.."
horizon=${1:-50h}
components=1000
min_events=10000000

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
print(f"exit={code} seconds={seconds:.2f} max_rss_kib={kib}")
EOF

# Inside the scope.
cat >"$dir/inner.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
cd "$1"
bin=$2
cg=/sys/fs/cgroup$(cut -d: -f3- /proc/self/cgroup)
echo "cpus=$(nproc)"
read_cg() { cat "$cg/$1" 2>/dev/null || echo unknown; }
echo "memory_max=$(read_cg memory.max)"
echo "swap_max=$(read_cg memory.swap.max)"
"$bin" validate line-1000.yaml >&2
echo "one $(python3 measure-child.py one.json "$bin" run line-1000.yaml --store one --format json)"
echo "two $(python3 measure-child.py two.json "$bin" run line-1000.yaml --store two --seed 1..2 --format json)"
echo "memory_peak=$(read_cg memory.peak)"
echo "swap_peak=$(read_cg memory.swap.peak)"
echo "oom_kills=$(awk '$1 == "oom_kill" { print $2 }' "$cg/memory.events" 2>/dev/null || echo unknown)"
EOF

# The first two CPUs on different cores (package and core id).
picked=()
seen=" "
for cpu in /sys/devices/system/cpu/cpu[0-9]*; do
  [ -r "$cpu/topology/core_id" ] || continue
  key="$(cat "$cpu/topology/physical_package_id"):$(cat "$cpu/topology/core_id")"
  case "$seen" in *" $key "*) continue ;; esac
  seen+="$key "
  picked+=("${cpu##*cpu}")
  [ "${#picked[@]}" -eq 2 ] && break
done
if [ "${#picked[@]}" -ne 2 ]; then
  echo "error: this machine has no two CPUs on different cores" >&2
  exit 1
fi
cpus="${picked[0]},${picked[1]}"

user=$(id -un)
sudo systemd-run --scope --quiet --collect \
  -p MemoryMax=4G -p MemorySwapMax=0 -p AllowedCPUs="$cpus" \
  -- sudo -u "$user" -- taskset -c "$cpus" bash "$dir/inner.sh" "$dir" "$root/target/release/taktsim" \
  >"$dir/scope.out"
cat "$dir/scope.out" >&2

value() { awk -v k="$1" -F= '$1 == k { print $2 }' "$dir/scope.out"; }
field() { grep "^$1 " "$dir/scope.out" | grep -o "$2=[^ ]*" | cut -d= -f2; }
mib() { awk '{ printf "%.1f", $1 / 1024 }'; }

fail=0
err() { echo "error: $*" >&2; fail=1; }
[ "$(value cpus)" = 2 ] || err "the scope has $(value cpus) CPUs, not 2"
[ "$(value memory_max)" = 4294967296 ] || err "the scope's memory.max is $(value memory_max), not 4 GiB"
[ "$(value swap_max)" = 0 ] || err "the scope's memory.swap.max is $(value swap_max), not 0"
[ "$(value oom_kills)" = 0 ] || err "$(value oom_kills) processes were killed for lack of memory"
case "$(value swap_peak)" in 0 | unknown) ;; *) err "the scope swapped: memory.swap.peak $(value swap_peak)" ;; esac

echo "### Minimum machine: $components components, $horizon, 2 CPUs, 4 GiB, no swap"
echo
# The processor is per job: GitHub gives each job a machine of its own.
cpu=$(awk -F': ' '/^model name/ { print $2; exit }' /proc/cpuinfo)
echo "Runner: $(uname -sm), $(nproc) CPUs (${cpu:-model not reported}), $(awk '/MemTotal/ {printf "%.1f GiB", $2 / 1048576}' /proc/meminfo); commit $(git rev-parse --short HEAD)"
echo
echo "| run | complete | events | wall time (s) | peak RSS (MiB) |"
echo "| --- | --- | --- | --- | --- |"
for run in one two; do
  json=$dir/$run.json
  code=$(field "$run" exit)
  if [ "$code" != 0 ]; then
    err "run '$run' exited with $code"
    printf '| %s | exit %s | – | %s | %s |\n' "$run" "$code" "$(field "$run" seconds)" "$(field "$run" max_rss_kib | mib)"
    continue
  fi
  complete=$(jq -r '.complete' "$json")
  events=$(jq -r '[.runs[].events] | map(tostring) | join(" + ")' "$json")
  least=$(jq -r '[.runs[].events] | min' "$json")
  [ "$complete" = true ] || err "run '$run' is not complete"
  [ "$least" -ge "$min_events" ] || err "run '$run' has a replication of $least events, fewer than $min_events"
  label=$([ "$run" = one ] && echo "one seed" || echo "two seeds at once (--seed 1..2)")
  printf '| %s | %s | %s | %s | %s |\n' "$label" "$complete" "$events" "$(field "$run" seconds)" "$(field "$run" max_rss_kib | mib)"
done
echo
echo "Scope (as the kernel reports it): $(value cpus) CPUs (numbers $cpus, on two cores), memory.max $(value memory_max | awk '{ printf "%.1f GiB", $1 / 1073741824 }'), memory.swap.max $(value swap_max); peak $(value memory_peak | awk '{ printf "%.1f MiB", $1 / 1048576 }') with page cache; swap peak $(value swap_peak); OOM kills $(value oom_kills). Components: $listed listed, the loader agreeing."
exit "$fail"

# ADR-0040: The engine's performance and model-size targets at v0.2

- Status: proposed (accepted by review when its pull request merges)
- Date: 2026-12-06
- Blocks: M20 (B10)
- Amends: spec §9 (Performance, Model size: no longer *initial* targets); ADR-0007
  ("Measurements", and what "required" means for the two targets); ADR-0031 §2 (the
  baseline is gated from v0.2)
- Spec: §9 (Performance, Model size), §11 (v0.2: "the engine's performance and
  model-size targets (section 9) met or revised in an ADR with measurements"), §15
  (initial targets); ADR-0007 (both targets required at v0.2), ADR-0010 (the CI proxy
  runner; the physical reference machine comes with the viewer, amendment of
  2026-12-05), ADR-0016 (the instruction-count gate), ADR-0021 (the trace streams to
  disk), ADR-0024 §3 and ADR-0033 §7 (the trace in the store, `run --no-traces`),
  ADR-0031 §2 and §3 (the reference line, the 1,000-component line, the baseline)
- Gate change: PR #117 (`ci/perf-baseline.sh`, `ci/model-size.sh`, `release.yml`)

## Why acceptance by review

Measuring the targets and confirming them as spec §9 states them are engineering
decisions (CLAUDE.md, "Roles": "a number marked *initial target* is confirmed in an
ADR with measurements"). Nothing is lowered or raised, and no claim is added that
users were not already given. Had a target been missed, lowering it would have been a
change to what taktsim promises, and this ADR would have asked the owner.

The gate that makes the targets binding touches locked files (`ci/`, `.github/`,
`crates/taktsim-bench/`). It is in its own pull request, PR #117, with the
`gate-change` label, and waits for the owner's approval there. It tightens a gate
and loosens nothing.

## Context

Spec §9 sets two engine targets, both *initial*:

- **Performance**: at least 1,000,000 events per second per core on the reference
  line model (20 components, 8 h; `benchmarks/models/line_20.yaml`) with invariant
  checks off, and at least 200,000 with checks on.
- **Model size**: 1,000 components and 10 million events in a run within 2 GB of
  memory; traces stream to disk, never fully in memory.

ADR-0007 made both required at v0.2, measured on the reference hardware of ADR-0010.
Its amendment of 2026-12-05 moved the physical reference machine to the tier that
brings the viewer. Until then "v0.2 confirms or revises the engine's targets on [the
CI proxy] runner, labelled as such". M13 measured both and recorded them, without
gating (ADR-0031 §2 and §3): 6.0 to 8.0 million events per second with checks on,
and 25.8 MiB resident for the 1,000-component run, in ADR-0007's "Measurements".

M13 left five things open, which this ADR settles:

1. **Not binding.** The numbers were recorded. A release could miss a target and
   still be drafted.
2. **"Within 2 GB" was not measured as such.** The 1,000-component run went in a
   4 GiB scope, the minimum machine's (ADR-0010), whose peak was 1,699.8 MiB
   (1.78 GB) with the page cache of two traces. That shows the run fits in 4 GiB. It does not show it
   fits in 2 GB.
3. **One run.** The 1,000-component run was measured once per run of the workflow,
   with no spread.
4. **Only with the trace.** The large model was measured only through `taktsim run`,
   which writes the trace. There was no number for the run alone at that size.
5. **One model.** Events per second came from the reference line only.

The owner ran M20's measurement as a parallel track on 2026-12-06, beside the
feature work of v0.2. So this ADR measures today's `main`. Its gate then measures
every later rehearsal, including the one on v0.2's release commit.

## 1. What counts as an event

An event is **one entry the engine takes from its event queue and delivers to a
component**. `Engine::run` counts it in `RunSummary::events`. The trace writes one
`Event` record for it (ADR-0021). The result reports the count as `runs[].events`
(ADR-0024). A replication's count is fixed by model, seed and engine version, so
every repetition of a measurement must process the same number; the scripts check
this.

A message one component sends another without delay (`Context::send`) is a queue
entry too, so it counts. On the reference line that gives about 63 events per part
(37,846 per 8 h replication, for about 600 parts). A tool that counts only timed
events would report fewer for the same work. Even at half the count, the margins
below are 16 times with checks on and 3.9 times with checks off.

These are not events: the start of each component, an item created or disposed of,
a note and a decision. They are trace records or work done inside an event. So one
model's events can cost more than another's, and spec §9 states its rate on one
model, the reference line. The other reference models are measured for orientation
only (§2).

## 2. The models

| Model | What it is | Measures |
| --- | --- | --- |
| Reference line, `benchmarks/models/line_20.yaml` | ADR-0031 §2: a Source, nine Buffer–Machine pairs (every third Machine fails), a Sink; 8 h | the performance target, checks on and off |
| Every reference model in `benchmarks/models/` (16 today: M/M/1, M/M/3, tandem lines, chains, fill, line C with its Inspection) | the analytical and golden reference models | events per second with checks on, for orientation, not gated |
| The 1,000-component line, `taktsim_bench::lines::line(1000, 50h)` | ADR-0031 §3: the reference line's pattern at 1,000 components (a Source, 499 Buffers, 499 Machines, a Sink); 10,676,386 events for its seed | the model-size target, with and without the trace |

The 1,000-component line uses only components that exist, and no engine feature
was added for it. It stays the line M13 measured, so the numbers compare
(ADR-0031's one-way door: "a new model starts a new baseline").

The v0.2 vocabulary (Inspection, a Source with an order of variants, shift calendars)
is not built into it. Spec §9 states the size target without saying which components
make up the model. These components schedule the same kinds of events as a Machine,
and line C, with its Inspection, is in the orientation table.

## 3. Events per second

The method of ADR-0031 §2 is unchanged. `ci/perf-baseline.sh` runs the `measure`
example of `taktsim-bench`: the reference line's 8 h experiment for seeds 1 to 200,
one after another on one thread, through `Registry::prepare` and `Prepared::run`,
with no trace. It times the runs only, not loading the model or building each
engine, which a long run spends once. Checks on is the default; checks off is
`RunOptions::without_checks`. Each mode is measured **10 times**. The table gives the
**median, min and max** events per second, and the median peak resident memory
(`VmHWM`).

**The rule.** The target is met when the median of the 10 is at least the target:
200,000 with checks on, 1,000,000 with checks off. Otherwise the script fails.

- Median, as ADR-0010 asks for absolute numbers ("median of at least 10 runs").
- Not the minimum: on a shared hosted runner, one slow repetition would fail a
  release whose engine is fine. The min and max are printed, so a wide spread is
  seen.

**The other reference models** get the same measurement with checks on, 100
replications each, 10 runs, in a second table. It is not gated: §9 states its
target on the reference line. The table shows whether the rate depends on that one
model.

## 4. Model size: what "within 2 GB of memory" means

**The reading.** A run is within 2 GB when:

1. it completes inside a memory cgroup limited to **2,000,000,000 bytes** (2 GB, not
   2 GiB; the kernel rounds the limit down to a whole page), with **no swap**, and no
   process in it is killed for lack of memory; and
2. the process's peak resident memory is at most 2 GB.

The first condition is the target: everything the run makes the machine hold,
including the page cache of the trace being written, is counted, and the kernel
enforces the limit. A run that needed more would be killed, not just measured as
too big. The second condition says how much of that the program itself needs, which
is the number a user compares with their machine. Decimal gigabytes are the stricter
reading, about 7 % below 2 GiB.

**Options for measuring memory**, all without a new dependency:

| | M1. GNU `time -v`, max RSS | M2. The process reads its own `VmHWM` | M3. A counting global allocator in the measured binary | M4. A cgroup v2 scope with the limit, plus the child's `ru_maxrss` |
| --- | --- | --- | --- | --- |
| Counts the page cache of the trace | no | no | no | yes (the scope), and RSS separately |
| Enforces the limit | no | no | no | yes: the kernel kills a run over it |
| Measures the binary users run | yes | only the `measure` example, not `taktsim` | no: the binary measured differs from the one shipped | yes |
| On the runner already | no: the `time` package from apt | yes | needs code | yes: systemd, python3's `resource`, jq (as `ci/min-machine.sh`) |

**M4**, because only it tests the claim itself, that the run fits in 2 GB, and does
so with the binary users run. M2 is kept for the engine mode below, where the
measuring program is the process measured. M3 counts heap allocations only, and
puts a measuring allocator in the program it measures.

**The two modes**, each in a scope of its own, 10 runs each:

| Mode | What runs | Trace | Timed | Peak memory |
| --- | --- | --- | --- | --- |
| `engine` | `measure events <line-1000> checks 1`: the run alone, in one process | none | the run only | `VmHWM` |
| `cli` | `taktsim run <line-1000> --store <dir> --format json`, as a user runs it: load, run, the trace streamed to the store, the KPIs folded from it, the result | streamed to the store, about 0.5 GB | the whole process, from outside | the child's `ru_maxrss` |

`run --no-traces` is not a third mode. It writes and folds the same trace in the
store's `tmp/` and only leaves it out at commit (ADR-0033 §7), so it takes the same
path, memory and time as `cli`. Each `cli` run gets its own store, which is deleted
after the run, so ten traces do not fill the runner's disk.

**What is reported**: events per run; the trace's size; the median, min and max wall
time; events per second (events over the median wall time); the largest peak RSS;
and the scope's peak, page cache included.

**What fails**: a run that fails or is incomplete; fewer than 10,000,000 events; runs
of one mode that differ (in events, or, for `cli`, in trace stream hash and size: same
model and seed); a peak RSS over 2 GB; a kernel limit other than 2 GB rounded down to
a page, or a swap limit other than 0; any swap; any OOM kill.

**The 10 million floor has a margin of 6.8 %** (10,676,386 events). If a later change
to how components exchange messages cut the events per part by more than that, the
gate would fail on a sound engine. The fix is a longer horizon for the model: that
is a two-way change to `ci/model-size.sh` (a gate file, so a gate change), and the
target stays as it is.

`ci/min-machine.sh` stays as it is. It answers ADR-0010's other question: does the
model complete on 2 CPUs and 4 GiB, also with two replications at once?

## 5. Where it runs, and when

**The runner.** GitHub's `ubuntu-24.04`, x86-64, 4 CPUs: the CI proxy of ADR-0010.
GitHub gives each job its own machine, so each table names its processor. ADR-0031
saw a quarter's difference between two Xeons.

**When.** In the release workflow (`release.yml`), jobs `baseline` and `model-size`:

- on every pushed tag, where the run drafts the release;
- on demand, `gh workflow run release.yml --ref <branch>`;
- on a pull request that changes the rehearsal or its scripts.

Not nightly. The instruction-count gate (ADR-0016) already catches a regression on
every pull request, independent of the runner's speed. The absolute numbers bind a
release, so they are measured where a release is made. A nightly job would spend
runner time on a number that moves only when the engine does, and that the gate
already watches. Not per pull request, for the same reason; it would also add noisy
wall-clock jobs to every change.

**"Required" (ADR-0007).** A miss fails its job. The `report` job needs both, so the
rehearsal fails and a tag's run drafts no release. Both jobs keep their artifact when
a target is missed, so the numbers can be read. They are not required status checks
on `main`: a target binds a release, not each change, and the regression gate
guards each change on the way.

**A known limit.** `publish.yml`, which publishes the crates when the owner starts it
on a tag and approves it (ADR-0032), does not check that `release.yml` passed on that
tag. So "binding" rests on two things: a missed target leaves no draft release, and
the owner approves the publishing run. A check in `publish.yml` would close the gap;
publishing is the owner's matter, so it is raised with the owner and not decided here.

**Reproducing it.**

```sh
ci/perf-baseline.sh          # Linux; [replications runs model_replications], defaults 200 10 100
ci/model-size.sh             # Linux with systemd, cgroup v2, passwordless sudo, python3, jq; [runs horizon], defaults 10 50h
gh workflow run release.yml --ref <branch>   # the same on the CI proxy runner
```

Only the last gives evidence (ADR-0010). The first two on a developer's machine are
for finding gross problems.

## 6. Decision

Both targets are **met** on the CI proxy runner, in two runs on three different
processors (Results, below). So:

- **Confirmed as spec §9 states them**, on the CI proxy runner. They lose the word
  *initial*, and spec §9 names this ADR.
- **Not raised**, though they are met at least 32 times over with checks on, 7.8
  times with checks off, and with 1.4 % of the memory allowed. The reference
  machine of ADR-0010 (a 2021 mid-range laptop on Windows 11) is slower than the
  runner. Later components add work per event (setups, calendars, the components
  moved out of v0.2). And a target users plan with should hold on their machines,
  not on ours. The margin is recorded here, and the next measurement compares with
  it.
- **Measured again on the physical reference machine** when it exists, in the tier
  that brings the viewer (ADR-0010, amendment of 2026-12-05). If it misses there,
  that is a new ADR.
- **Binding on every release from now on** (§5). The rehearsal on v0.2's release
  commit measures again, with the features v0.2 adds after today's `main`, and fails
  if either target is missed.

Had a target been missed on the runner, this ADR would not have lowered it: the
cause would be found and fixed, or the question would go to the owner (CLAUDE.md,
"Roles").

## Results

On the CI proxy runner (GitHub-hosted `ubuntu-24.04`, x86-64, 4 CPUs), two runs of
`release.yml` with PR #117's scripts, on the engine of `main` at `1b4fdb9`
(2026-12-06). GitHub gives each job its own machine, so the processor belongs to a
job:

- **R1**, run [47697568975](https://github.com/taktsim/taktsim/actions/runs/47697568975),
  the pull request's merge commit `8c5ebeb`. Baseline job: Intel Xeon 6973P-C.
  Model-size job: AMD EPYC 9V74.
- **R2**, run [47698066081](https://github.com/taktsim/taktsim/actions/runs/47698066081),
  started by hand on the branch, `676b2eb`. Baseline job: AMD EPYC 9V74. Model-size
  job: AMD EPYC 7763.

Both runs have the report as the artifact `release-rehearsal`.

**Events per second**, reference line, 200 replications × 8 h per measurement
(7,569,249 events, the same in every measurement), 10 measurements per mode:

| Run | Checks | Median events/s | Min | Max | Median peak RSS | Target | Met |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1 | on | 7,765,324 | 7,340,226 | 8,536,087 | 4.3 MiB | 200,000 | yes, 38.8× |
| R1 | off | 9,769,436 | 9,377,358 | 9,829,196 | 4.3 MiB | 1,000,000 | yes, 9.8× |
| R2 | on | 6,524,794 | 6,503,598 | 6,563,874 | 4.3 MiB | 200,000 | yes, 32.6× |
| R2 | off | 7,802,828 | 7,727,734 | 7,824,946 | 4.3 MiB | 1,000,000 | yes, 7.8× |

Checks cost 16 to 21 %. At M13 the same measurement gave 7,988,460 (Xeon 6975P-C)
and 6,004,211 (Xeon Platinum 8370C) with checks on (ADR-0031). The processors
differ, so the two sets bound each other and no trend is read from them.

**Every reference model**, checks on, 100 replications, 10 measurements each, for
orientation: the medians range from 8.5 to 11.7 million events per second in R1 and
from 6.5 to 8.3 million in R2, over the 16 models. The slowest per event is the
reference line itself in both runs, so §9's choice of model is the conservative
one. Line C, with its Inspection, is at 9.8 million (R1) and 7.2 million (R2). Each
run's table is in its report.

**Model size**, 1,000 components, 50 h (10,676,386 events, the same in every run),
each mode in a scope with `memory.max` 1,999,998,976 bytes (2 GB rounded down to a
page) and no swap, 10 runs per mode:

| Run | Mode | Trace | Median wall time (s) | Min | Max | Events/s (median) | Largest peak RSS | Scope peak | Met |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| R1 | engine | none | 2.47 | 2.46 | 2.50 | 4,314,650 | 12.3 MiB | 11.0 MiB | yes |
| R1 | cli | 528.4 MiB to the store | 6.05 | 5.72 | 7.90 | 1,763,380 | 26.6 MiB | 592.9 MiB | yes |
| R2 | engine | none | 3.02 | 2.99 | 3.10 | 3,536,691 | 12.2 MiB | 10.8 MiB | yes |
| R2 | cli | 528.4 MiB to the store | 6.92 | 6.86 | 8.99 | 1,542,607 | 26.5 MiB | 592.7 MiB | yes |

No swap and no OOM kill in either run. The ten `cli` runs of each run wrote the
same trace (stream hash and size), as the script checks. The program needs at most
26.6 MiB, 1.4 % of 2 GB. With the page cache of the trace it is writing, the scope
peaked at 593 MiB, 31 % of the limit, so the kernel never had to reclaim to keep
the run inside 2 GB.

On one processor model, the AMD EPYC 9V74 (R2's baseline job, R1's model-size job),
the engine alone does 6.5 million events per second on the 20-component line and
4.3 million on the 1,000-component line: about a third fewer, from a larger event
queue and more components. That is measured, not gated.

The minimum-machine job (ADR-0031 §3) passed in both runs too: one seed in 5.70 s
(R1) and 4.76 s (R2), 26.5 and 26.6 MiB, in 2 CPUs and 4 GiB without swap.

**Not evidence**, labelled as ADR-0010 allows: the scripts were developed on a
developer's machine (AMD Ryzen 5 5600X, shared with another build), where they gave
numbers of the same order. Nothing above relies on them.

## Consequences

- B10 is proven by a measurement any release repeats, and a release cannot be
  drafted from an engine that misses either target.
- "Within 2 GB" means one checkable thing, page cache included, and the run is
  shown to fit in that limit, not just measured under a larger one.
- The release rehearsal does more runner work: the model-size job, about 3 minutes
  with its build, and a minute or two more in the baseline job for the
  reference-model table. Both run beside the other jobs, so the rehearsal's length is
  still set by its slowest A8 job.
- Wall-clock numbers stay out of pull requests; the instruction-count gate remains
  the per-change guard.

## Amendments

Written where they stand, with this ADR's acceptance:

1. **Spec §9, Performance**: "Initial targets" becomes "Targets (confirmed on the CI
   proxy runner in ADR-0040, which every release rehearsal checks; measured again on
   the reference machine when there is one)". **Model size**: "(initial target)"
   becomes "(confirmed on the CI proxy runner in ADR-0040: the run completes in a
   2 GB memory limit, page cache included, without swap)".
2. **ADR-0007**: its status line names this ADR. Its table's two rows say the
   targets are required from v0.2: the release rehearsal fails on a miss. The
   "Measurements" section gains the rows of the run above.
3. **ADR-0031 §2**: "recorded, not gated" holds for v0.1. From v0.2 the baseline is
   gated (this ADR, §3). Its status line names this ADR.

## One-way doors

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| The targets confirmed as spec §9 states them (§6) | what users and the docs are told the engine does | lowering later is a change to a promise: an ADR the owner accepts; raising is free | `ci/perf-baseline.sh` and `ci/model-size.sh` in every release rehearsal |
| "Within 2 GB" read as a 2 GB decimal cgroup limit without swap, page cache counted, and peak RSS ≤ 2 GB (§4) | what the model-size claim means | a looser reading needs an ADR and a gate change for the owner; a stricter one is free | `ci/model-size.sh` |
| What counts as an event (§1) | how every events-per-second number is read | the count is the engine's `RunSummary::events`, in every result as `runs[].events` (ADR-0024); this ADR only names it, and a different count would start a new baseline | `ci/perf-baseline.sh` (same events every repetition) |

Two-way, free to change by review: the number of repetitions, the replications per
measurement, the orientation table, and whether the measurement also runs nightly.
Taking the targets out of the release rehearsal again would loosen a gate: the
owner's.

## Review of PR #118, and what changed

Thorough review: PASS. Its notes are folded in: zero-delay messages count as events
(§1, with the margins at half the count); M13's scope peak written as 1,699.8 MiB
(1.78 GB); the spec's Model size row names the CI proxy runner, as the Performance
row does; the 6.8 % margin of the 10 million floor and its fix (§4); the
`publish.yml` gap as a known limit (§5). The review of PR #117 (full, PASS) led to
one change there: `ci/model-size.sh` prints what a failed scope wrote.

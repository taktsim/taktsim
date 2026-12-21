# ADR-0040: The engine's performance and model-size targets at v0.2

- Status: accepted (2026-12-06, PR #118), by review; condensed 2026-12-21
- Full text, with the options and every table:
  `git show c6c70f4:docs/adr/0040-performance-and-model-size-at-v0.2.md`

Code and other records cite the section numbers, so they stay as they were.

## Context

Spec §9 set two initial targets for the engine: events per second, and a large model in 2 GB of
memory. This record confirms both with measurements on the CI proxy runner (ADR-0010) and makes
them binding on every release.

## Decision

### 1. What counts as an event

One entry the engine takes from its event queue and delivers to a component:
`RunSummary::events`, in the result `runs[].events`. A message sent without delay counts too, so
the reference line has about 63 events per part. The start of a component, an item created or
disposed of, a note and a decision are not events.

### 2. The models

| Model | For |
| --- | --- |
| `benchmarks/models/line_20.yaml`, 20 components, 8 h | the performance target |
| `taktsim_bench::lines::line(1000, 50h)`, 1,000 components, 10,676,386 events | the size target |
| every other model in `benchmarks/models/` | orientation, not gated |

### 3. Events per second

`ci/perf-baseline.sh`: 200 replications on one thread, no trace, only the runs timed, 10
measurements. **The median must reach 200,000 with checks on and 1,000,000 with checks off.** The
minimum is printed but not judged, since one slow repetition on a shared runner says nothing
about the engine.

### 4. Model size: what "within 2 GB of memory" means

1. The run completes in a memory cgroup of **2,000,000,000 bytes**, page cache included, without
   swap, and nothing in it is killed for lack of memory; and
2. the process's own peak resident memory is at most 2 GB.

`ci/model-size.sh` runs it ten times as the engine alone and ten times as `taktsim run` with the
trace streamed to the store. It also fails below 10,000,000 events or when runs of one mode
differ. If a sound engine change drops below that floor, the horizon gets longer and the target
stays.

### 5. Where it runs, and when

In `release.yml`, jobs `baseline` and `model-size`: on every tag, by hand, and on a pull request
that changes the rehearsal. A miss fails the job, and no release is drafted. They are not checks
on ordinary pull requests, where the instruction-count gate stands (ADR-0016). Numbers from a
developer's machine are not evidence.

Known limit: `publish.yml` does not check that `release.yml` passed on the tag. The missing draft
and the owner's approval are what stop such a release.

### 6. The targets are confirmed

As spec §9 states them, **not raised**: the reference machine will be slower than the runner, and
later components add work to each event. They are measured again on the physical reference machine
when there is one (ADR-0010). A miss is fixed in the engine or goes to the owner.

## Results

Two runs on the CI proxy, three processors, `main` at `1b4fdb9`, 2026-12-06:

| | Measured | Target |
| --- | --- | --- |
| Events per second, checks on | 6.5 and 7.8 million | 0.2 million |
| Events per second, checks off | 7.8 and 9.8 million | 1 million |
| Large model with its trace: peak of the program | 26.6 MiB | 2 GB |
| The same, page cache included | 593 MiB | 2 GB |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The two targets | lowering one changes a promise, which the owner decides; raising is free |
| What "within 2 GB" means | a looser reading needs the owner |
| What counts as an event | a new baseline |

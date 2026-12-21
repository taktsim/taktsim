# ADR-0026: Steady-state experiments and warm-up

- Status: accepted (2026-12-05, PR #80); questions 1 and 2 by the owner, explicitly, the rest by
  review; condensed 2026-12-21
- Changed since by ADR-0030 (the runs that find the warm-up are not counted), ADR-0033 §7
  (`--no-traces`) and ADR-0037 §9 (no MSER-5 with a calendar); the text below is what holds now
- Full text, with the options and tests:
  `git show c6c70f4:docs/adr/0026-steady-state-experiments-and-warm-up.md`

Code and other records cite the section numbers and questions, so they stay as they were.

## Context

Spec §6: a steady-state experiment states a warm-up rule, a fixed time or a detected one, and its
statistics leave the warm-up out. Acceptance criterion A3 asks that detection finds a known
transient.

## Decision

### 1. The model syntax

`experiment: {type: steady_state, horizon: 24h, warm_up: 2h}`, or `warm_up: {detect: mser5}`. `0s`
is allowed and says that the model starts in its steady state. The rule is in the model hash, not
in the system hash.

### 2. Load-time rules and errors

At `experiment.warm_up`, each with what was found, what is allowed and an example:

| Case | Error |
| --- | --- |
| steady state without a warm-up | `model.warm_up_required`, at the experiment |
| a warm-up in a terminating experiment | `model.not_allowed` |
| a fixed warm-up not shorter than the horizon | `model.not_allowed` |
| `mser5` with a horizon under 1 µs | `model.not_allowed` |
| `mser5` in a model with a shift calendar | `model.not_allowed`: a series that stops every night does not settle; write a fixed warm-up of whole weeks |

The same rules hold after `--horizon`, and the model schema states the two about the type.

### 3. The series MSER-5 reads, and how replications combine

The system WIP, `wip()`, averaged over each of 1,000 equal intervals of the horizon. So a warm-up
is found to a two-hundredth of the horizon, and is at most half of it.

An experiment reads **the mean over its pilot**, ten runs that are not counted (ADR-0030). They
run first, so a precision target knows its warm-up before its stopping rule reads a value. A run
on its own reads its own WIP. One experiment has one warm-up.

### 4. What the statistics exclude

- Every KPI covers `[w, end]`. A unit counts if it is delivered at or after w, whenever it was
  released.
- `created`, `delivered`, `scrapped`, `consumed` and `items_alive` cover the whole run. Each metric's
  `over` says which window it has.
- A stored steady-state run is over its own warm-up. An experiment with another warm-up computes
  the run's KPIs again from its trace, so a model that detects its warm-up is never stored
  without traces.
- With fewer than 15 observations, in a run cut short, the warm-up is the whole run and no KPI
  has a value. Nothing is guessed.

### 5. What the result document reports

`warm_up`, exactly for a steady-state result: `rule` (`fixed` or `mser5`), `length`, and under
`mser5` the series, interval, `replications`, `pilot_seeds`, observations, batches,
`deleted_batches` and `at_search_limit`. When that last one is true the warm-up may be longer than
the run can show, and the text says to try a longer horizon. The text view has one line for the
warm-up, first among the facts.

### 6. Determinism

The series are integer integrals on a fixed grid, summed in seed order and divided once. The
thread count changes no byte.

### 7. A3 on a real model: the measurement

`benchmarks/models/fill_steady_state.yaml` fills for L = 240 min. Over 100 experiments, the warm-up
found lies in [0.9 L, 2 L]:

| | Mean of ten runs | Single runs |
| --- | --- | --- |
| The model | 100 | 85 |
| With a busier station downstream | 92 | 80 |

MSER-5 is weaker when the work in progress moves slowly. It then leaves out more than it needs,
and says how much. The model, seeds, window and count of this test never change.

### 8. Tests

The reference experiments `fill_steady_state_list` and `fill_steady_state_sequential`, in
`benchmarks/experiments/`, have golden results that must be the same bytes on every target and for
every thread count.

## Owner's answers (2026-12-05)

1. **A3 is about an experiment's detection over the mean of ten runs**, not about a single run.
   The docs say that a single run's warm-up is less sure.
2. **Batch means come after v0.1**, if at all. Independent runs already give every number its
   interval.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| `warm_up: 2h` | `{fixed: 2h}` | a duration is written as a duration everywhere else |
| System WIP | lead time per unit | another time in each run, and it sees a filling line late |
| | an observable the model names | can come later as an optional key |
| One warm-up per experiment | one per run | windows would differ, and detection on one run is weaker |
| Counters over the whole run | everything after the warm-up | `items_alive` would no longer add up |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The syntax and the load rules | a major version; relaxing a rule is free |
| The series, its 1,000 intervals and the pilot | every steady-state number |
| Which window each number has, and the `warm_up` key | a result format change |

# ADR-0025: KPIs and terminating experiments

- Status: accepted (2026-12-05, PR #70); questions 1 to 4 and 7 by the owner, explicitly, the
  rest by review; condensed 2026-12-21
- Changed since by ADR-0026 and ADR-0030 (warm-up), ADR-0033 (§5, §10), ADR-0035 (outcomes),
  ADR-0037 (`off`, KPIs per shift), ADR-0038 (§4), ADR-0039 (OEE, setups), ADR-0041
  (`planned_stop`, `stopped`), ADR-0047 (error names), issues #137, #181 and #219 (§8), ADR-0054
  (materials, Assembly: §1, §2), ADR-0055 (Split: §1, §2), ADR-0056 (orders:
  §2, §5) and ADR-0076 (units at the start: §1, §3); the text below is what holds now
- Full text, with the options and tests:
  `git show c6c70f4:docs/adr/0025-kpis-and-terminating-experiments.md`

Code and other records cite the section numbers and labels, so they stay as they were.

## Context

One run gives numbers without an error bound. This record defines the KPIs of spec §4 and
how several seeds become one result with an interval. ADR-0024 fixes the document, its
accuracy tags, the ids and the store.

## Decision

### 1. Where the KPI fold lives

The fold is in `taktsim-stats`, which knows no factory word and no domain (**F1**). A bridge
in `taktsim-run` (`facts.rs`) turns trace records into neutral `Fact`s, matching every record
and message exhaustively, so a new message does not compile until it answers.

- A component type declares `STATES`, `CREATION`, `OUTCOMES`, `TIME_ROLES`, `ideal_time` and
  `places`. `Domain::read_message` gives the facts in a message. An undeclared state is exit
  2, `run.kpi_undeclared_state`.
- The fold is given its start, and learns its end last (`finish(end)`), because a live run
  does not know it. Levels are exact integer item-nanoseconds in a `u128`, not
  `TimeWeightedAccumulator`, which needs its window first (disagreement 11); a test requires
  the two to agree. A trace with no end marker is refused.
- A level below zero, or an item that is not where an event says, is exit 2,
  `run.kpi_conservation`. At every record the levels sum to created − disposed.
- Release, where WIP and lead time start, is what the creator's type says:

| `CREATION` | Types | Released |
| --- | --- | --- |
| `Never` | Machine, Inspection, Buffer, Sink | creating an item is `run.kpi_conservation` |
| `HeldUntilFirstMove` | Source | at its first move; until then it counts in `held` |
| `InSystem` | Assembly | at creation; its lead time counts from the release of its main part (ADR-0054 §2) |
| `InSystem` | Split | at creation; a piece's lead time counts from the release of the unit it came from (ADR-0055 §2) |

- A unit that the model's `fill` puts in the line is in the system from the start of the run. No
  component created it, so a Buffer may have one (ADR-0076 §6).

### 2. The KPIs

| Metric | Unit | Accepts | Definition |
| --- | --- | --- | --- |
| `throughput(<id>)` | `items/s` | Sink | delivered in the window ÷ window; one more row per class when there are two or more, such as `{variant: a}` |
| `lead_time(<id>)` | `s` | Sink | release to delivery (§3) |
| `wip()`, `wip(<id>, …)` | `items` | Buffer, Machine, Inspection | time-weighted mean of the level; `wip()` is all released and not yet disposed |
| `held(<id>)` | `items` | Source | time-weighted mean of items created and not released |
| `state_shares(<id>, …)` | `share` | Machine, Inspection, Source, ShiftCalendar | time in each state ÷ window; a row for every state the component can enter |
| `utilization(<id>)` | `share` | Machine, Inspection | time-weighted units in a cycle ÷ `places` |

`inspected` and `outcome_shares` are in ADR-0035 §8; `oee`, `setup_share` and `setups` in
ADR-0039; `order_status`, `order_on_time`, `order_on_time_in_full`, `order_lateness`,
`order_completion`, `order_lead_time` and `order_scrapped`, for a model
with orders, in ADR-0056 §5. What accepts a Machine accepts an Assembly and a Split, and in a model with materials
some metrics have a row per material (ADR-0054 §7, ADR-0055 §6).

- **Order.** The counts of ADR-0024 come first, in their order; then the KPIs, sorted by name, the
  system's row before the components in model order.
- **`busy` is not utilization.** Any unit in a cycle makes a machine `busy`; the two are
  equal only at capacity 1.
- Every registered KPI is reported for every component it accepts, declared or not. A
  metric's name is the text of an observable that answers it.
- `observables` on a metric is the sorted list of every declared text it answers. A declared
  observable is in some metric's list or in `unreported`.
- `Registry::with_kpi` registers a name, a signature and a computation (`Kpi`), so a package
  brings its KPIs as data. A new kind of computation is a new `Kpi` variant.
- Units are base units. `throughput` is a `Rate`, `lead_time` a time, `wip`, `held` and
  `utilization` numbers; `state_shares` is not a scalar.

**Undefined values.** A run with no delivered unit has no lead time, and an empty window has
no time-weighted value. Such a row is left out, and a declared one is in `unreported` with
`reason: undefined`. A true zero is stated as 0.

### 3. Lead time as a distribution

Every lead time is kept as integer nanoseconds during the fold (**L1**). Rows: `mean`, `min`,
`p50`, `p90`, `p95`, `p99`, `max`, with nearest-rank quantiles, `sorted[⌈p·n⌉ − 1]`. Across
replications each row has its own interval; units are never pooled. If units were inside at
the end, each row also carries `{kind: censored, units_inside}`. A unit that was there at the start
has no lead time, as it is not known when it came (ADR-0076 §6).

### 4. Seeds and budget: what the flags ask for

| Asked | Mode | Budget |
| --- | --- | --- |
| one seed, no precision | one run | none |
| a seed list, at most 1,000 | fixed list | the list |
| a list of 1,001 to 100,000 | fixed list | `--max-runs` (at least the list) and `--max-seconds`, both required |
| more than 100,000 seeds or runs | refused before allocating, `run.budget_too_large` | |
| `experiment.precision` and one seed s | sequential over s, s+1, … (**S1**) | both flags required |
| precision and a list | refused, `run.seed_list_with_precision` | |
| a model that draws nothing | one run, `no_random_draws`; unused flags warn | none |

A missing budget is `run.no_budget`; `--max-runs` below the list or below 10 is
`run.budget_too_small`. A list is sorted before use, and a duplicate is refused. The minimum is
10 replications and the level 95 %, with no flag for either. `--max-events` holds per
replication. A steady-state experiment's ten pilot runs are outside `--max-runs` and inside
`--max-seconds` (ADR-0030). `what-if` pairs two runs over the seeds both ran (ADR-0038 §3).

### 5. The experiment document

`runs` and `provenance.seeds` list exactly the counted replications, in seed order. Each
value keeps its column `per_replication`. Counted windows must be equal.

**The rows come from the model, not from a run:** the registry's and the model's rows, plus
any `scrapped`, `consumed`, class or `setups` row some counted run has. A run without the
row counts 0 for a count or rate; a lead time is undefined.

| Defined values | `value` | Accuracy |
| --- | --- | --- |
| at least 2, not all equal | mean | `sampling`; `stopping: sequential` under precision |
| at least 2, all equal | that value | `none`, `no_variation_observed` (§6) |
| one, of one run | that value | `none`, `single_replication` |
| one, of several | that value | `none`, `one_defined_value` |
| none | row left out | `unreported` if declared |

If some runs left it undefined, the row also carries `{kind: partly_undefined, undefined, of}`.
Whether one order was on time is yes or no in a run, so over two runs or more its row carries
`binomial`, an exact interval, in place of the first two (ADR-0056 §5).

**Targets.** A precision covers `throughput` totals, `wip`, `held`, `utilization`, the mean
lead time, every row of `state_shares`, the `oee` row and `setup_share`. The tightest target
on a row governs. The experiment stops when every target row has reached its target.
A row that is undefined in some replication never reaches it, so such an experiment runs to its
budget.

| Ending | `complete` | `stop_reason` | Exit | Stored |
| --- | --- | --- | --- | --- |
| list finished | `true` | `seeds_finished` | 0 | yes |
| every target reached | `true` | `precision_reached` | 0 | yes |
| `--max-runs`, or `--max-seconds` under targets | `false` | `budget_exhausted` | 3 | yes |
| `--max-seconds` on a list | `false` | `budget_exhausted` | 3 | no |
| `--max-events` | `false` | `event_limit` | 3 | no |
| a signal | `false` | `cancelled` | 4 | no |
| a replication failed | no document | | 2 | no |

A cut run enters no statistic. If none finished, the document is the lowest seed's partial
one, without ids.

### 6. A KPI that does not vary, in a model that draws

No zero-width interval is ever stated, because `± 0` reads as certainty. The accuracy is
`no_variation_observed`, and a target on it is `reached: true` (**D2**). This narrows spec §6's
"states the half-width"; the owner accepted it.

### 7. What sequential stopping does to coverage

Stopping when the interval is narrow enough lowers its coverage below 95 %. So every
interval of a sequential experiment says `stopping: sequential`, and text prints "nominal".

**A2 is proven on fixed-n intervals:** 1,000 experiments of 10 seeds on
`benchmarks/models/mm1.yaml`, seeds `100·i` to `100·i + 9`, true throughput 299/600 items/s, and
a count within [930, 970]. Measured: 948. The sequential procedure, at 3 % and a window of
[900, 970], covers 930. Seeds and windows never change; a count outside is a finding. Both
run in the `statistics` job on one target, in release (owner, 2026-12-05).

### 8. Parallel replications with the same bytes

**An experiment is a prefix of its seed order.** Runs enter the store, the statistics and the
stop decision strictly in that order, so the thread count reaches no byte. A run past the
stop is never stored. The lowest failing seed is the one reported.

- Workers run into `tmp/`; one coordinator commits and decides through a pure `Sequencer`,
  whose decision is a function of the value matrix, the targets and the minimum.
- `rayon` in `taktsim-run` only (**R1**), with an explicit thread count, never the environment's.
- The first run goes alone and gives a memory estimate, which counts the units it delivered, the
  most alive at once and the model's orders. Parallel runs are limited by cores,
  `--threads`, and `--max-memory-mib` (default 2048) ÷ estimate, at least 1. With `--no-traces`
  they are also limited by 4 GiB ÷ the first run's trace, which each writes while it runs. The
  `run.threads` line gives the most that ran together.

### 9. Signals, the clock and exit 4

A signal cuts running replications after at most the current event plus 100 ms, and only finished ones count (**C2**). `ctrlc`
sets a flag that Python can set too. The store is valid at any moment, and running the same
command again gives the bytes of an uninterrupted run. `--max-seconds` is measured outside
core, is in no id, and can only shorten the prefix, which the outcome says.

### 10. The store: an id, one document

Only what the model and the set of runs determine is stored, in `experiments/<id>/result.json`
(**X1**). It is never overwritten; under `--no-reuse` all but `provenance.platform` must match,
or exit 2. One exception: a document from before `per_replication` existed is replaced if the
rest matches.

### 11. Same bytes on every target

IEEE operations, `sqrt` and `libm` only, in seed order; golden results mask only
`provenance.platform`.

### 12. Tests

In `kpis.rs`, `coverage.rs`, the `Sequencer` properties, and the golden results of
`benchmarks/experiments/*.yaml`, whose flags are on a `# run:` line. A model that draws nothing
never gets an interval.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| The fold in stats | in components (F2) or the run layer (F3) | loosens a gate, or cannot be tested without an engine |
| Exact lead times | a histogram or P² estimators | not hand-checkable; a histogram can still come |
| Consecutive seeds | hashed or drawn seeds | not readable, and experiments would not share runs |
| Listing every KPI | only declared ones | a new question would need a new run |
| `no_variation_observed` | `± 0`, or running to the budget | false certainty, or a wasted budget |
| Cutting at a signal | finishing running replications | could take hours |
| `rayon` | `std::thread::scope` | calibration will want the pool |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| KPI names, units, labels, definitions; what each accepts | a deprecation, or every result; accepting more is free |
| `observables`, the row set and order, a 0 for a missing count | every experiment document |
| The accuracy words; no zero-width interval | what every number claims |
| Stop words, exit codes, flags, both budgets required | every script; requiring less is free |
| The seed sequence and the prefix rule | every experiment's numbers, determinism |
| A2's model, seeds and window | never moves; a new test goes beside it |
| What is stored under an experiment id | a store migration |
| The facts interface, `RunRequest`, `Budget`, `Ended` | every package and client |

## Open

A precision target and `observe` are in the model hash, so tightening a target reruns
everything (disagreement 9, question 8). A pool's own utilization has no KPI.

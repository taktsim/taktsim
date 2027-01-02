# ADR-0036: Comparing a run with measured data

- Status: accepted (2026-12-06, PR #107), questions 1 and 2 by the owner, the rest by review;
  condensed 2026-12-21
- Changed since by PR #116 and #123 (details the code settled), ADR-0037 (§3, §5, §7, §9, §13),
  ADR-0038 (§8), ADR-0039 (§3, §5, §9), ADR-0041 (§3), ADR-0042 and ADR-0043 (§3, §7, §8),
  ADR-0046 (§3, §8), ADR-0047 (§3, §7, §8, §11), ADR-0049 (§7, §8), ADR-0051 (§5, §8) and, from
  v0.3, ADR-0052 (§5, §7, §8, question 1), ADR-0054, ADR-0056 and ADR-0067 (§3, §5, a list of
  stops), #181 (§8, `gaps_beyond_threshold`) and, from v0.6, PR #371 (§3, §5, §7, §8, §11, §14: when
  orders were finished), ADR-0073 (§3, §8, §9, the key `fit`) and PR #378 (§7, §8: `score`); the
  text below is what holds now
- Full text, with the options, worked examples and tests:
  `git show 33f4d47:docs/adr/0036-comparing-a-run-with-measured-data.md`

Code and other records cite the section numbers and the two questions, so they stay as they
were.

## Context

A model says what it would do; `compare` is the first check against a real line. A run's
values have intervals (ADR-0025), measured rows have exact instants (ADR-0017). What was open:
how the two clocks meet, how the data's names meet the model, how rows become a value, and the
rule behind "agrees" and "differs".

## Decision

### 1. The start date in the model

`experiment.start`, optional, is the instant of simulation time zero: simulation time τ is the
instant `start + τ`, exactly, in nanoseconds.

- An RFC 3339 date-time with a numeric offset or `Z`, quoted in YAML. Refused
  (`model.invalid_start`): no offset, `-00:00`, a leap second, a malformed date. A start whose
  run leaves the range of `Timestamp` (1677 to 2262) is `model.start_out_of_range`.
- The canonical text keeps the offset as written: the same instant at another offset is another
  model, because calendars read local time.
- It is in the model hash, not in the system hash. Absent, it is left out, so a model without
  it keeps its bytes, hashes and runs.
- On its own it changes nothing in a run. A model with a calendar requires it (ADR-0037 §3).

### 2. Where the logic lives

`taktsim_run::compare`; the rule of §7 is `taktsim_stats::judge`, pure numbers, which returns
an error for a value that is not finite or a bad threshold. `basis` tells beforehand whether an
interval exists, so k can be counted. Which metrics can be compared follows the KPI's kind, not
its name, so another package's KPI can join.

The time types (`Timestamp`, `UtcOffset`, …) live in `taktsim_units::instant`, because the model
loader needs them; `taktsim-adapters` re-exports them. `taktsim-run` depends on
`taktsim-adapters` with only its `csv` feature (question 2), and `ci/check-crates.sh` holds it
to that: a network adapter stays a feature that no taktsim crate turns on.

### 3. The checks file: the mapping, the periods and the thresholds

A YAML or JSON file, `taktsim-checks/1`, read with the model's decoder. It is the model's
acceptance test against one source of data, so it is not part of the model and changes no run
id.

```yaml
format: taktsim-checks/1
observations: {naive_offset: "+01:00"}   # optional; default: refuse timestamps without an offset
periods: {every: 24h, count: 10, except: [5, 6]}   # optional; default: one period
checks:
  - metric: throughput(sink)
    data: {entity: "Line 1", signal: good, kind: events}
    threshold: {relative: 3%}
  - metric: state_shares(weld)
    data: {entity: "Schweißen", signal: state, kind: held}
    states: {"1": busy, "2": [idle, starved], "3": down, "4": blocked}
    ignore_codes: {"8": break}   # optional: codes with no model state
    threshold: {absolute: 2%}
```

- **One check is one metric of one component.** A row is picked in brackets,
  `lead_time(sink)[statistic=p90]`, `oee(weld)[factor=availability]` (ADR-0047 §2); without
  them a lead time is its `mean`, and `oee` the whole `oee`. The same
  metric and row twice is `checks.duplicate`.
- `entity` and `signal` are compared byte for byte, never guessed. Unknown keys are errors.
  For a list of stops `signal` is the reason, or a list of reasons that are one kind
  (ADR-0067 §7).
- `order_completion()` checks when every order was finished, and `order_completion()[order=W10-1]`
  one. The `entity` of a row is the order's id, so the check names none; with one order it may name
  another. The threshold is absolute: a share of a time since the start means nothing. An order is
  finished once, so `periods` has one period (`checks.periods`).
- `interval` and `stamped` (`start` or `end`) are required for `interval_counts` and
  `reported`, and refused for the other kinds.
- `states` is required for state shares and maps each code to one or several states of the
  type. Codes that name the same states are read as one row; a state under two codes with
  different states is an error (ADR-0046). `off`, and `stopped`, are allowed for a component on
  a calendar that has them (ADR-0037 §10, ADR-0041 §9).
- `ignore_codes` names codes that have no state in the model, each with a label of 1 to 64
  characters. A code in both lists is an error. If a state no code names holds time in the run,
  `compare.unequal_totals` warns (ADR-0042 §5).
- `threshold` is `{relative: 3%}` of the measured value, or `{absolute: …}` in the metric's
  dimension. Zero asks for the statistical test alone.
- `periods`: `every`, not shorter than the horizon; `count`, 1 to 10,000; `except`, period
  numbers from 0. Or `{calendar, shifts, except}` for the shifts of the model's calendar
  (ADR-0037 §10).
- `naive_offset`: `Z`, `±hh:mm`, or `run` for the run's own local time.
- `fit`, optional, from v0.6: what `calibrate` may change and how many periods it leaves out of the
  fit. With it, `compare` judges those left out (ADR-0073 §1).

| KPI | Kinds of data | Unit of the rows |
| --- | --- | --- |
| `throughput(<id>)`, the total or one material's (ADR-0054 §7) | `events`, `interval_counts`, `counter` | a count |
| `state_shares(<id>)`, one row per code | `held` | whole numbers, mapped by `states` |
| `wip(<id>)`, `wip()` | `held` | a count |
| `lead_time(<id>)`, one statistic | `events` | a duration |
| `stops(<id>)`, all or one kind's; `stop_length(<id>)`, one kind's | `events` | a duration, how long the stop took |
| `oee(<id>)`, one factor; `setup_share(<id>)` | `reported` | a share |
| `order_completion()`, all orders or one | `events` | a count: the parts delivered, or 1 |

Any other metric is `checks.not_comparable`, the other ones of orders among them: an order's
lateness and its time from release have the same gap as its completion.

### 4. Reading the CSV

ADR-0017's reader. A malformed row is `observations.<problem>` at `observations[<row>].<column>`,
where the number is the file's line. Two contradictions between data and checks file are errors
too, not unused rows: a unit of another dimension (`compare.unit_mismatch`), and a state code
that neither `states` nor `ignore_codes` names (`compare.unmapped_state`). Missing and
implausible values are not errors; their rows are listed as unused (§9).

### 5. From rows to a measured value

Period i starts at `start + i × every`. For each metric its window is the metric's own `over`
moved there, so a steady-state run compares only the time after the warm-up. Windows are closed;
a row on the edge of two periods counts in the earlier one. Rows at one instant keep the input
order.

| Kind | A row means | Value of one period | Undefined when |
| --- | --- | --- | --- |
| `events` | something happened: a count, or one unit with its lead time | the counts ÷ the window's length; or the statistic of the durations, nearest rank; of stops, the number of rows, or the statistic of those that end inside | lead time, or a stop's length, with no row (`no_events`) |
| `interval_counts` | a count over an interval that ends or starts at the timestamp | the sum inside the window ÷ its length | the intervals do not cover it exactly (`gap`) |
| `counter` | a cumulative count | the difference between the window's bounds ÷ its length | no reading exactly at a bound (`no_reading_at_bound`); a decrease (`counter_decreased`) |
| `held` | a value that holds until the next row | the time in each code's states ÷ the time not in an ignored code; or the time-weighted mean | nothing at or before the start (`unknown_at_start`); all time ignored (`all_ignored`) |
| `reported` | a value the plant computed over its span | the row whose span is exactly the window | no such row (`no_reported_value`); two of them are `compare.repeated_report`, exit 1 |

- **An order** is finished at its last row with a value above 0, so a part delivery is not the end;
  the value is that time since the run's start. Undefined when that row lies after the run's end
  (`after_end`), or when none has a value above 0 (`no_events`). These rows are no readings:
  a list of orders is not silent between them, so neither `compare.beyond_readings` nor the
  rule for too few readings looks at them.
- **An order that only one side has** is named and fails nothing. A check of every order leaves out
  those without any row: they are in `orders_not_compared`, and one `compare.orders_without_rows`
  names them. Names with the check's signal within the run that are no order of the model are
  `unmapped` rows (§9), and `compare.orders_not_in_model` names them. An order asked for by its id
  is `not_judged` without a row, and data that name no order at all are the error
  `compare.no_order_in_data`.
- A window of no length is `empty_window`. **A period with no row of any mapped signal is
  undefined for every check** (`no_rows`): a holiday is not a day without output.
- Within a period that has rows the declaration is taken at its word: no event means none
  happened, and a held value holds to the end. When the time compared reaches further beyond
  the readings than they are ever apart, `compare.beyond_readings` says so (ADR-0051).
- `ignore_codes` adjusts state shares only, never throughput. The seconds left out are stated
  on the value (`ignored`), and in `error_rate.assumes`.
- **The assumption**, stated in the result: each period is like one run of the model, starting
  as it starts, and periods are independent. Shifts of a calendar are not: their mean is one
  value (ADR-0037 §10).

*Amended by ADR-0052 §2, from v0.3:* for `events` and `held`, a period the file stops well
before the end of, or starts well after the start of, is undefined (`readings_fall_short`),
and fewer than 10 readings are too few to judge.

### 6. The simulated side

`<ID>` is a run or an experiment in the store. Its model must state a start
(`compare.no_start`). The values are one per counted replication, `null` ones dropped and
counted as `partly_undefined`; a row of several states sums them per replication. A model that
draws nothing has one exact value. A document with `complete: false` is compared over its
counted runs, and the comparison says so. Accuracy notes are carried over.

### 7. The rule behind "agrees" and "differs"

The gap D is the simulated mean minus the measured mean. Its standard error combines both sides:

| Simulated n | Measured p | Standard error | Degrees of freedom | `method` |
| --- | --- | --- | --- | --- |
| 2 or more | 2 or more | √(s_x²/n + s_y²/p) | Welch–Satterthwaite, rounded down | `welch` |
| 2 or more | 1 | s_x · √(1 + 1/n) | n − 1 | `prediction_from_simulated` |
| 1 | 2 or more | s_y · √(1 + 1/p) | p − 1 | `prediction_from_measured` |
| exact | 2 or more | s_y / √p | p − 1 | `measured_only` |
| 2 or more | exact | s_x / √n | n − 1 | `simulated_only` (`compare` never needs it) |
| 2 or more, over 2 or more calendar shifts | their mean | with the plant's spread beyond the model's added; never below `prediction_from_simulated` | ADR-0042 §2, ADR-0043 | `prediction_both_spreads` |
| 19 or more | the time of an order | s_x · √(1 + 1/n) | the joint factor below in place of t | `prediction_joint` |

The half-width is h = t(df, 1 − α/2k) × the standard error, with **α = 5 % for the whole
comparison** and k the number of values judged this way (Bonferroni). T is the threshold.

**All orders are judged together, as one of the k values.** An order that just misses the end of a
shift is finished the next morning, so its times are far from normal, and the orders of a run are
late together. Instead of t, the runs say how far a list strays: each run's score is the largest
distance, over the orders, between its time and the mean of the other runs, in standard errors
s·√(1 + 1/(n − 1)) of those others. The factor is the ⌈(1 − α/k)(n + 1)⌉-th smallest score. That
takes k/α − 1 runs, 19 when nothing else is judged; with fewer, the orders are `not_judged`,
`too_few_runs`, and take no share of α.

**An order that some runs do not finish** is judged on the runs that do, as the plant's list has
only what was finished in time. That time is biased early, and the text says on how many runs it
rests. Below half of the runs it is `not_judged`, `undefined_in_run`. The factor is read from every
order that at least half of the runs finish, also those without a time in the plant's list: which
orders are finished in time is part of how a list strays.

An order finished only after the run's end, on either side, needs a `longer_run` in `next_step`;
one whose time never varies in the model, `varying_times`.

- **`differs`** when |D| > T + h: neither chance nor the tolerance explains the gap.
- **`agrees`** otherwise. `shown_within_threshold` is true when |D| + h ≤ T. When false,
  `differs_beyond` (T + h) says how large a gap could have hidden, and
  `compare.not_shown_within` warns.
- **`not_judged`** when no interval exists: `no_spread`, `undefined_in_run`, `no_measured_value`,
  `too_few_runs`. One exception: when every value on both sides is the same number, the verdict is
  `agrees` with accuracy `none`, `no_variation_observed`, not counted in k.
- Each side always states its accuracy: where its own interval cannot be computed, `none`,
  `no_interval`, with the cause.
- A value the model holds constant, against shifts that vary, is judged on the plant's spread;
  one replication of a model that draws stays `no_spread` (ADR-0042 §4).

**The comparison passes** (exit 0) when no value `differs` and none is `not_judged`; else exit
5, with the complete document.

*Amended by ADR-0052 §2, from v0.3:* an agreement not shown within its threshold is
`cannot_tell_yet`, with the reason `not_shown_within`, and still passes; a value with too
little data is `cannot_tell_yet` too, and fails the comparison.

**The score** says how far the model is from the data, in one measure for values of any unit: |D|
divided by its standard error, and for the whole comparison the root of the mean of the squares
over every value that has one. About 1 is what chance alone makes. It is 0 where every value on
both sides is the same number, and absent without an interval. Every order counts as one value. The
score judges nothing: it lets a search see which of two models is closer to the same data
(M49), while the verdicts rest on the threshold. Two scores can be compared only when the same
values have one, with the same data and checks and as many runs: a model that varies more gets a
smaller score for the same gap. After a fit to the same data it goes towards 0 and proves nothing.
Unlike the score of `check-data`, smaller is better, and it has no upper limit.

**What is claimed**, worded exactly:

> If the model is right within its thresholds (for every value, the true gap is no larger
> than its threshold), then the comparison wrongly says **"differs"** for at least one value
> with a probability of at most 5 %.

Except for orders, it is exact for normal values with T = 0, approximate for skewed values and relative
thresholds, nominal under sequential stopping, and rests on §5's assumption. `not_judged` is no
statement about the model and is counted apart, never inside the 5 %. **`agrees` is not a proof
that the model is right:** with few data a wrong model can still agree, which is why "not shown
within" is counted, warned of and printed as "can't tell yet" (ADR-0049 §4).

For orders this is close, not exact: it rests on the plant's list being like one more run, and a
run is scored against n − 1 others where the plant is scored against n. In simulations of a right
model mostly 1 to 5 % of lists are refused. Where single orders rarely slip by a whole night and
otherwise hardly vary, it is up to 13 % with a threshold near 0, and below 5 % with one of 15
minutes.

### 8. The comparison document

`taktsim-comparison/2`, an open record: readers ignore unknown keys. Keys sort, and the same
inputs give the same bytes on every platform. `compare` writes nothing.

*Amended by ADR-0052 §2, from v0.3:* the format is
`taktsim-comparison/2`: `cannot_tell_yet` among the verdicts and in `counts`, whose keys no
longer overlap, `failed_because` and `gap_beyond_threshold` new, `shown_within_threshold`
gone. A value also has the ends of its gap's interval, its window (`over`) and its
`next_step`; the table below has the names of now.

| Field | Rule |
| --- | --- |
| `passed` | true exactly when exit 0; true too while a gap over its threshold is not shown yet |
| `gaps_beyond_threshold` | how many values have a gap larger than their threshold, whatever their verdict, so that a reader sees them beside `passed`; not in `counts`, which adds up to the number of values |
| `compared` | the id, its `complete` and `stop_reason`, the counted replications, `start`, horizon, and the run's `provenance` copied whole |
| `against` | `observations`: the file's SHA-256, its rows, used and unused, its readings, its offsets. A run against a run is `what-if` (ADR-0038) |
| `checks_file` | its SHA-256. With it, the id and `taktsim_version` a comparison can be made again |
| `periods` | every compared period with its window and its number of rows |
| `fit_periods` | from v0.6, only with `fit` in the checks file: how many periods are `fitted` and `held_out`, and which were `judged` (ADR-0073 §1) |
| `error_rate` | §7's claim: `stated`, `judged` (k), `per_value` (absent when k = 0, ADR-0047 §3), `correction`, `assumes` |
| `checks[]` | one entry per value, in the checks file's order, and within a check by code. `metric`, `row`, `unit`, `data`; `simulated` and `measured` with `value`, `accuracy` and `values` (`null` where undefined, with the reason); `gap` with `value`, `lower`, `upper`, `half_width`, `level`, `degrees_of_freedom`, `method` (over shifts also `spread_ratio`); `threshold`, without `value` where a relative one has no measured value; `over`; `verdict`, `reason`, `gap_beyond_threshold`, `differs_beyond`, `next_step`; and over calendar shifts `per_shift`, each shift's values, shown and not judged |
| `score` | §7's score of the whole comparison, and in `checks[]` of each value; absent where there is none |
| `failed_because` | what made it fail, each once: `differs`, `not_judged`, `readings_fall_short`, `too_few_readings`; empty when `passed` |
| `counts` | one key per verdict word (ADR-0047 §1) |
| `not_compared` | states of a mapped component that no code names: information, not a failure |
| `orders_not_compared` | orders that a check of every order left out, as no row names them (`no_row`); absent when there is none |
| `warnings` | every warning of the comparison, in stderr's order (ADR-0042 §6); `compare.beyond_readings` last |
| `unused` | §9 |
| `taktsim_version` | the comparing build's |

Units are the result's base units. The text view is ADR-0049 §10's.

### 9. Every unused observation, with its reason (B6)

Every data row is used by some check, or counted under exactly one reason: the first that
applies, in this order.

| Reason | The row |
| --- | --- |
| `missing_value` | has no value; a stop without a length is used where stops are counted (ADR-0067 §7) |
| `implausible` | has a negative count, or one that is not whole |
| `ambiguous_local_time` | with `naive_offset: run`, falls in a repeated hour. Such a row with an implausible value is listed here |
| `unmapped` | has an entity and signal that no check names |
| `ignored_code` | holds a code under `ignore_codes`; the group carries the code and its label |
| `before_start` | lies before the first period, and is not the held value at a window's start |
| `after_end` | lies after the last period |
| `excepted_period` | lies in a period that `except` leaves out |
| `fitted_period` | from v0.6, lies in a period that `fit` leaves to `calibrate` (ADR-0073 §1) |
| `held_out_period` | from v0.6, in `calibrate`'s comparison of the fitted periods: lies in one held out |
| `between_periods` | lies between two periods |
| `outside_shifts` | with a calendar, lies outside every compared shift, and is not the held value at one's start |
| `in_warm_up` | lies in a period before its metrics' window |
| `straddles_window` | is an interval that crosses a window's edge |
| `span_mismatch` | is a reported value whose span is no compared window |
| `period_undefined` | lies in a window whose value is undefined for every check that names it |

Rows are grouped by reason, entity and signal, sorted in that order, each group with its count
and first and last row. **`rows = used + Σ unused[].count`.** A held row that sets the state at a
window's start, and a counter reading checked for a decrease, are used. The reason is an open
word, so a new one is not a new format.

### 10. Provenance (spec §7, layer 3)

| The stored result | Error | Exit |
| --- | --- | --- |
| does not read as a result | `store.result` | 7 |
| has no `provenance`, or lacks a required field of it | `compare.provenance` | 1 |
| has another model's hash, or is not the run it is filed under | `run.stored_run_differs` | 2 |

### 11. `taktsim compare`: arguments, errors, exit codes, `describe`

```text
taktsim compare <ID> <OBSERVATIONS> --checks <PATH> [--store <DIR>] [--format text|json]
```

An error about an argument is at its name in lowercase (`<id>`, `<observations>`, `--checks`).
The level α is fixed.

| Code | When |
| --- | --- |
| 0 | the comparison passed |
| 1 | `args.*`, `store.unknown_id`, `checks.*`, `observations.*`, `compare.*` |
| 2 | `run.stored_run_differs` |
| 5 | a value differs or could not be judged; the complete document is on stdout |
| 7 | `io.stdout`, `store.*`, and `checks.io` or `observations.io` for a file that cannot be read |
| 101 | `internal.*`, `internal.compare` too (ADR-0047 §4) |

`checks.*` takes the loader's names (`checks.unknown_field`, `checks.wrong_type`,
`checks.yaml`, …) and adds `unsupported_format`, `metric_syntax`, `not_comparable`,
`unknown_component`, `not_accepted`, `unknown_state`, `duplicate`, `periods`, `not_allowed` (a
value or key this check does not take) and `missing_field`. The list is not closed. Every
exit-1 line has `path`, `found`, `allowed` and `example`. Errors are collected per stage (the
id, the checks file, the CSV, the rows against the checks), and a stage with errors stops the
later ones. `describe` and `taktsim schema` have `checks`, `observations` and `comparison`.

### 12. CSV export of results and traces: not now

The JSON documents hold every number with its accuracy, and a trace is read by the page. The
"measured" CSVs of the tests and the Try it are made from runs by a test helper. A command can
come later without breaking anything.

### 13. What M16 inherits, and what it decides

`experiment.start` is time zero, and local time at the start is its offset's. Each row keeps its
own offset, so data line up across a daylight-saving change without a zone database. The rest
is answered in ADR-0037: local time after the start (`offset_changes`), local dates and
weekdays, `start` required with a calendar, and calendar shifts as periods.

### 14. Tests

- **B5, the error rate:** 1,000 seeded cases of a model against data from that same model
  (`benchmarks/compare/line.yaml`, every threshold 0), in two blocks: five measured periods,
  and one. Every failed comparison counts: at most 39 of 500 in each block and 70 of 1,000 in
  all, which is 5 % plus three standard errors.
- **B5, the wrong parameter:** with `weld` 20 % slower and 20 measured periods, at least 95 of
  100 cases fail and name its throughput or a state share. **With one week of five periods this
  rule finds it only in 65 of 100.**
- **The times of orders**, every threshold 0: of 1,000 lists that are one more run of the model,
  at most 70 are refused, on the Try it week of orders and, through `compare`, on a model
  whose runs finish about half of 24 orders in time. With orders that take 10 % longer, at least
  800 of 1,000 are found.
- **Said beforehand:** if a count comes out above its limit, the rule changes and is reviewed
  again. The seeds, the limits and the model are never changed to make the test pass.

## Owner's answers

1. **When should taktsim say that a model agrees with a plant's numbers?** (2026-12-06) **A:**
   fail only when the gap is clearly bigger than allowed, after the uncertainty on both sides.
   And "warning is enough": a pass not shown within its threshold passes, with a flag. **Added
   by the owner, 2026-12-21** (ADR-0052, question 1): a check with too little data fails.
2. **May `taktsim-run` use `taktsim-adapters`, which the release must then publish?**
   (2026-12-06) Yes, with the checks of §2; when to publish stays the owner's call.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 an offset | a zone name; UTC only; a second key | zone rules are a dependency; the local time would be lost; two keys for one instant |
| §3 a file of its own | the mapping in the model, or in flags | every run id would change with it; not under version control |
| §2 the edge to `taktsim-adapters` | the CLI reads the CSV; a crate `taktsim-compare` | logic in one client only; one more crate to publish |
| §7 rule A | B, the gap alone against the threshold | chance decides, and nobody can say how often |
| §7 rule A | C, pass only when shown within | with few data the right model fails |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `experiment.start` and its canonical text | a model format change, and every calendar |
| `taktsim-checks/1` | every checks file |
| The kinds, closed windows, a period without rows undefined | every comparison changes |
| The rule of §7 and its words | a public claim withdrawn, and every verdict |
| `taktsim-comparison/2`: `passed` is true exactly when `failed_because` is empty and the exit code is 0, whatever `gaps_beyond_threshold` says | a new format |
| The unused reasons, their order and the count rule | a format change; a new reason is free |
| The command, its exit codes and error types | semver major (ADR-0019) |
| `taktsim_run::compare`, `taktsim_stats::judge`, the time types in `taktsim-units` | a breaking change of the Rust API |

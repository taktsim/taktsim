# ADR-0036: Comparing a run with measured data

- Status: proposed (needs the owner's explicit acceptance for questions 1 and 2; the rest
  by review)
- Date: 2026-12-06
- Blocks: M15a; M16 (it builds on the start date, §1 and §13); used by M15b (the
  comparison document, §8), M18 (OEE joins the comparable KPIs), M19 (the tutorial ends
  with `compare`), the reality check after M15c
- Amends: spec §4 (the start date), §5 (the `compare` row), §8 (CSV out); ADR-0017
  (answer 3, time zones); ADR-0019 item 7 (the `compare` row); ADR-0020 §10 (an optional
  key); ADR-0024 §3 (the refusal of a result without provenance)
- Spec: §2 principles 1 to 4 and 7, §4, §5, §6 (output analysis, calibration's
  thresholds), §7 layer 3 (provenance), §8, §11 (v0.2: B2 to B6); ADR-0013, ADR-0014,
  ADR-0017, ADR-0019, ADR-0020, ADR-0024, ADR-0025, ADR-0026, ADR-0027, ADR-0030; ADR-0033
  (proposed, passed review: each replication's value, `store.unknown_id`)

## Why the owner's acceptance, for two questions

Everything here is an engineering decision (CLAUDE.md, "Roles") except two points:

1. **The rule behind "agrees" and "differs"** (§7) is what taktsim will claim in public
   about a model checked against a plant's data, and how often it may wrongly fail a
   correct model. The lead told the owner this rule would come to them as a question.
   Question 1.
2. **`taktsim-run` gains `taktsim-adapters` as a dependency** (§2). It widens one line
   of the crate-direction gate, `ci/check-crates.sh`, in the direction that gate allows.
   CLAUDE.md says a change that may loosen a gate is treated as loosening, which is the
   owner's; and it makes v0.2 publish `taktsim-adapters`, which is public. Question 2.

## Context

Up to v0.1 a model says what it would do, and nothing says whether a real line does the
same. M15a is the first check against reality: the roadmap's "a run against measured
data". What exists:

- **The observation table** (ADR-0017, track D, merged): CSV in five columns,
  `timestamp, entity, signal, value, unit`, read strictly, timestamps converted exactly
  to UTC with each row's offset kept, units from a closed list, missing and implausible
  values flagged. Nothing reads it yet.
- **Results with intervals** (ADR-0024, ADR-0025, ADR-0026): every KPI value with its
  accuracy, experiments over seed lists, steady state after a warm-up. ADR-0033 (M14a,
  being built) adds each replication's value beside the mean (`per_replication`).
- **A rule the owner has already read.** Concept page 14 ("From model to reality")
  compares a model with 20 observed shifts: a gap is what chance alone could explain when
  it is within $\sqrt{h_\text{model}^2 + h_\text{observed}^2}$, so "differs means the gap
  is larger than chance explains, not merely that the numbers are not equal". Both sides
  need intervals, "because the 20 observed shifts are a sample too".

What is open: how measured timestamps meet the simulation clock (the start date); how
names in the data meet the model (the mapping); how a stream of rows becomes a measured
value with its own accuracy; the rule that turns two values into a verdict; the document;
what `compare` reports about data it did not use; and what M16 (shift calendars) inherits.

**The data it must take.** After M15c an agent compares a model with public data of a
real line (roadmap, "Reality check"). The two candidates: a heavy-clay brick line's
extrusion and cutting station (one shift a day, every stop with its reason, good and total
pieces, product codes), and a model factory's event log (the start and end of each step at
several stations). Both fit the five columns once an agent has converted them: good pieces
as counts, stops as state codes that hold until the next row, steps as state changes and
finished units as events with their lead time. §5's four kinds of data are chosen so that
both can be read without an importer of their own (the roadmap keeps importers out).

## 1. The start date in the model

The simulation clock counts from zero (`SimTime`, ADR-0001); measured timestamps are
instants (`Timestamp`, nanoseconds of Unix time in UTC, ADR-0017). To line them up, a model
states the instant its clock's zero stands for.

| | T1. RFC 3339 with an offset: `"2026-03-02T06:00:00+01:00"` | T2. A local date-time and a zone name: `{at: "2026-03-02T06:00", zone: Europe/Berlin}` | T3. UTC only: `"2026-03-02T05:00:00Z"` | T4. A local date-time and an `offset` key beside it |
| --- | --- | --- | --- | --- |
| Exact without a time-zone database | yes | no: needs zone rules | yes | yes |
| States the local time at the start, which M16's calendars read | yes | yes, and after it | no | yes |
| Same text and parser as the observation table | yes (ADR-0017) | no | yes | no |
| One spelling of one fact | yes | yes | yes | two keys for one instant |
| New dependency | none | a zone database (§13) | none | none |

**T1.** Rules:

- **Where:** `experiment.start`, beside `horizon`, optional. The run covers the instants
  from `start` to `start + horizon`; the simulation time τ is the instant `start + τ`,
  exactly, in nanoseconds. It sits in `experiment` because it is part of what is asked of
  the system, as the horizon is, not part of what the system is.
- **Form:** an RFC 3339 date-time with a numeric offset or `Z`, read by ADR-0017's
  parser (`Timestamp::parse_rfc3339`): `T`, `t` or a space between date and time, a
  fraction of up to nine digits, `Z`/`z` or `±hh:mm`. Refused: no offset (a local time
  with nothing to fix it), `-00:00` (RFC 3339's "offset unknown", which names no local
  time), a leap second, and a start for which `start + horizon` is outside the range of
  `Timestamp` (1677 to 2262). In YAML it is quoted: ADR-0020 §3 refuses a plain scalar
  that a YAML 1.1 parser reads as a date, with the fix to quote it.
- **Canonical text:** `YYYY-MM-DDTHH:MM:SS`, a fraction of 0, 3, 6 or 9 digits, then `Z`
  for a zero offset or `±hh:mm`, as ADR-0017 writes timestamps. The offset is kept as
  written: `"2026-03-02T06:00:00+01:00"` and `"2026-03-02T05:00:00Z"` are the same instant
  but different models, because their local times differ and M16's calendars read local
  time.
- **Hashes:** in the model hash, like every key of the model; not in the system hash
  (ADR-0020 §8: `experiment` is outside `SYSTEM_SECTIONS`), so a calibration certificate
  (v0.3) stays valid when only the start moves.
- **Absent:** left out of the normalized form, as every absent optional key is (ADR-0020
  §7). So every model without it keeps its canonical text, both hashes, its run ids, its
  traces and its golden results, byte for byte.
- **What it changes in a run in M15a: nothing.** No component reads it. A model with a
  start gives the same record stream as the same model without one (equal stream hash);
  only the trace header's model hash differs. `compare` reads it from the stored
  `model.json` (§6). The result document does not change; adding a `start` field there
  later breaks no reader.
- Errors at `experiment.start`, each with what was found, what is allowed and an example
  (principle 2): `model.invalid_start` (with ADR-0017's reason: no offset, unknown offset,
  a leap second, a malformed date) and `model.start_out_of_range`.
- No `run --start` flag in M15a; adding one later breaks nothing.

## 2. Where the logic lives

ADR-0024 §1: nothing but parsing arguments and rendering stays in the binary.

```rust
// taktsim-run, generic over Domain like run and query_trace
pub enum ObservationSource<'a> { Path(&'a Path), Text(&'a str) }
pub struct CompareRequest<'a> { pub id: &'a StoredId,            // ADR-0033 §1
                                pub observations: ObservationSource<'a>,
                                pub checks: ModelSource<'a> }   // the checks file, YAML or JSON
pub fn compare<D: Domain>(registry: &Registry<D>, store: &Store, request: &CompareRequest<'_>)
                          -> Result<CompareResponse, Failure>;
pub struct CompareResponse { pub result: ComparisonDocument, pub text: String,
                             pub passed: bool, pub warnings: Vec<Diagnostic> }

// taktsim-stats, pure numbers: the rule of §7
pub enum Side<'a> { Values(&'a [f64]), Exact(f64) }
pub fn judge(simulated: Side<'_>, measured: Side<'_>, threshold: f64, alpha: Probability,
             judged: u32) -> Judgement;
```

`passed` is typed, so the CLI never parses a word to choose exit 5. `Failure` keeps its
classes: invalid input (exit 1) and I/O (exit 7).

`taktsim-run` names no KPI: which metrics can be compared, and which data each takes,
follows the KPI's `Kpi` variant (ADR-0025 §2), not its name. A package that registers
`census` as `Kpi::Occupancy` can compare it as `wip` is compared (principle 7).

**Dependencies.** `taktsim-run` gains `taktsim-adapters` with its `csv` feature, which
brings only `taktsim-units` and `thiserror`, both already in the tree. No new external
crate. SHA-256 of the input files uses the `sha2` already in the tree (ADR-0021).
`ci/check-crates.sh` gains `allowed taktsim-adapters "taktsim-units"` (adapters had no
line: this pins it) and `taktsim-adapters` on `taktsim-run`'s line (question 2), and the
root `Cargo.toml` a `[workspace.dependencies]` entry for it. Both files are locked, so that
small pull request waits for the owner anyway.

**Publishing.** `taktsim-run` and `taktsim-cli` are on crates.io, and crates.io needs every
crate they depend on. So the v0.2 release must publish `taktsim-adapters` too, which
ADR-0031 §5 held back until it had a user; `compare` is that user. Publishing stays the
owner's call at the release (CLAUDE.md, "Roles"); question 2 says so.

| | D1. `taktsim-run` depends on `taktsim-adapters` | D2. The CLI reads the CSV and hands `taktsim-run` plain rows | D3. A new crate `taktsim-compare` over run and adapters |
| --- | --- | --- | --- |
| Logic only in one client | no | yes: the CSV reading, which Python would repeat | no |
| Gate lines widened | `taktsim-run`'s | `taktsim-cli`'s | `taktsim-cli`'s, and a new crate |
| Crates to publish at v0.2 | adapters | adapters (the CLI is published) | adapters and compare |

**D1.**

## 3. The checks file: the mapping, the periods and the thresholds

Where the mapping and the thresholds live:

| | M1. In the model | M2. A file of its own, named by a flag | M3. Flags of `compare` |
| --- | --- | --- | --- |
| A new mapping reruns every run | yes: the model hash covers it, so every run id changes | no | no |
| One model, several data sources (an MES export, a public dataset) | one model file each | one checks file each | long command lines |
| Under version control, next to the model (principle 1; spec §7 layer 4 keeps acceptance thresholds next to the model) | yes | yes | no |
| Checked at load with paths, published schema (principle 2) | yes | yes | flags have no paths inside |
| v0.3's `calibrate` reuses the thresholds | yes | yes | no |

**M2,** the **checks file**: a YAML or JSON document read by `taktsim-model`'s loader
(the same YAML subset, decoder and positions, ADR-0020), with its own schema, `taktsim
schema checks`. It says what the data's names mean and how close is close enough, so it
is the model's acceptance test against one source of data.

```yaml
format: taktsim-checks/1
observations: {naive_offset: "+01:00"}   # optional (ADR-0017); default: refuse naive timestamps
periods: {every: 24h, count: 10, except: [5, 6]}   # optional; default: one period
checks:
  - metric: throughput(sink)
    data: {entity: "Line 1", signal: good, kind: events}
    threshold: {relative: 3%}
  - metric: state_shares(weld)
    data: {entity: "Schweißen", signal: state, kind: held}
    states: {"1": busy, "2": [idle, starved], "3": down, "4": blocked}
    threshold: {absolute: 2%}
  - metric: wip(buffer)
    data: {entity: "Puffer", signal: level, kind: held}
    threshold: {absolute: 1.5 parts}
  - metric: lead_time(sink)
    data: {entity: "Line 1", signal: lead_time, kind: events}
    statistic: p90
    threshold: {relative: 10%}
```

Rules, all checked when `compare` loads the file against the run's stored model, each
error with its path in the file, what was found, what is allowed and an example; unknown
keys are errors, as in a model:

- `format`: required, exactly `taktsim-checks/1`. Another value stops decoding with that
  one error, as a model's `format` does.
- `checks`: at least one entry. **Each check is one metric of one component**, with its
  data and its threshold: "which signal of which entity is which observable of which
  component".
- `metric`: an observable in the expression language's canonical text (ADR-0015 §5),
  whose KPI is comparable (the table below), with exactly one component of the run's model
  that the KPI's signature accepts (`wip()`, the whole line, takes none). Another KPI
  (`held`, `utilization`, M7's counters) is `checks.not_comparable`, listing those that
  are; a component that is not in the model, or not accepted, is `checks.unknown_component`
  or `checks.not_accepted`. Several components (`wip(a, b)`) are one check each.
- `data.entity`, `data.signal`: names as ADR-0017's `Name` allows (1 to 256 bytes of
  UTF-8, no control characters, no surrounding spaces). They are compared byte for byte:
  nothing is matched by similarity, case or trimming. Never guessed.
- `data.kind`: how the rows of that entity and signal are read (§5). `interval` (a
  duration above zero) and `stamped` (`start` or `end`) are required for
  `interval_counts` and refused for the other kinds.
- `states`: required for a state-share check and refused otherwise. Each key is a state
  code as the data writes it, a whole number in decimal (keys are text in the format,
  ADR-0020 §3); each value is a state name of the component's type (`STATES`, ADR-0025 §1)
  or a list of them, when the plant records several of the model's states under one code.
  A state named under two codes is an error. A model state named by no code is not
  compared, and the result says so (§8).
- `statistic`: for a lead time only, one of its rows (ADR-0025 §3): `mean` (the default),
  `min`, `p50`, `p90`, `p95`, `p99`, `max`.
- `threshold`: required. `{relative: 3%}`, a share of the measured value written with its
  unit (ADR-0020 §10), or `{absolute: <quantity>}` in the metric's dimension: a rate for a
  throughput (`5 parts/h`), a share for a state share (`2%`, two points), a duration for a
  lead time (`30s`), a number of parts for a WIP, where a fraction is allowed (`1.5
  parts`, the exception ADR-0025 §2 records for a time-weighted mean). Zero is allowed:
  it asks for the statistical test alone.
- The same metric with the same statistic twice is `checks.duplicate`: two thresholds for
  one value would contradict each other.
- `periods` (§5): `every`, a duration not shorter than the run's horizon, so periods do
  not overlap; `count`, 1 to 10,000; `except`, period numbers from 0 that are not
  compared, each once and in range, leaving at least one. Without `periods`, one period.
- `observations.naive_offset`: `Z` or `±hh:mm`, ADR-0017's `NaiveTimestamps::AtOffset`
  for an export whose timestamps carry no offset. It belongs to the data, so it is here,
  not in the model.

**Which data each comparable KPI takes:**

| KPI (`Kpi`, ADR-0025) | Standard name | Kinds | Unit of the rows |
| --- | --- | --- | --- |
| `Deliveries` | `throughput(<id>)`, the total row | `events`, `interval_counts`, `counter` | a count, `parts` |
| `StateShares` | `state_shares(<id>)`, one row per code | `held` | `1`, whole numbers, mapped by `states` |
| `Occupancy` | `wip(<id>)`, `wip()` | `held` | a count, `parts` |
| `Transit` | `lead_time(<id>)`, the row of `statistic` | `events` | a duration |

`parts` in the data and `items` in a result are the same thing: one engine item
(ADR-0024 §3). Per-variant throughput rows, `held` and `utilization` are not comparable in
M15a; a check for one is refused, so making them comparable later breaks no file. M16 to
M18 add theirs (roadmap): planned time off, OEE, inspection outcomes.

## 4. Reading the CSV

ADR-0017's reader, unchanged: `read_observations` with its defaults (rows up to 64 KiB,
up to 100 errors collected), and naive timestamps refused unless the checks file states an
offset. Malformed input is rejected with row and column, as ADR-0017 already does; this
ADR only decides how such an error reaches an agent:

- One error line per error (ADR-0024 §9), with `type` `observations.<problem>`, one name
  per variant of ADR-0017's `Problem` from an exhaustive match, `observations.header` for
  a header that stops reading, and `observations.stopped` when reading stopped early (its
  reason: the error limit, an unclosed quote, a row too long).
- `path` is `observations[<row>].<column>`, such as `observations[42].value`, where the
  number is the file's line (ADR-0017: the line a record starts on, blank lines counted),
  and the column is the column's name, or `field 6` for a field beyond the header. `file`
  and `line` are set as for a model error; `found`, `allowed` and `example` come from
  ADR-0017's `FieldError`. The error-line schema does not change.

Then the rows are checked against the checks file, exit 1, at the same kind of path:

- `compare.unit_mismatch`: a row of a mapped entity and signal whose unit is not of the
  dimension its check reads (a lead time in `parts`, a count in `s`), at
  `observations[<row>].unit`, allowed: the units of that dimension. Units of the right
  dimension are converted exactly (`parts/h`, `min`).
- `compare.unmapped_state`: a state code that the check's `states` does not name, at
  `observations[<row>].value`, with the fix to add it under `states` at the check's path.

Both are errors, not unused rows: the data contradict what the checks file declares, so
the declaration or the data is wrong, and reading on would guess which (principle 2;
"Readings", 2). ADR-0017's flags stay flags: a missing or implausible value is not an
error, and its row is listed as unused (§9).

The table takes about 37 bytes a row (ADR-0017), so ten million rows fit the 2 GB target
(spec §9) with room. `compare` reads one result and one CSV: it is not long-running and
needs no budget (ADR-0019 item 4).

## 5. From rows to a measured value

**Periods.** The data are compared period by period. Period i spans `[S_i, S_i +
horizon]` with `S_i = start + i × every` (i from 0 to `count − 1`; those in `except` are
not compared). For each metric its window in period i
is the metric's own `over` (ADR-0024 §3) moved to that start: `[S_i + from, S_i + to]`. For
a terminating experiment that is the whole run, for a steady-state experiment the time
after the warm-up (ADR-0026 §4), whose data are then unused as `in_warm_up`. Without
`periods`, one period, starting at `start`.

Each period is compared as one more replication of the run: **the assumption** is that
the line starts each period the way the model starts its run, and that periods do not
depend on each other. A line that keeps its WIP overnight is not that; M16's KPIs per
shift are the answer for it (§13). The result states the assumption (§8).

**Windows** are closed, as the KPI fold's (`[start, end]`, ADR-0025 §1): a row at a
window's end counts in it. A row on the boundary of two adjacent periods (`every` equal
to the horizon) counts in the earlier one.

**The four kinds**, each a rule with no free choice:

| Kind | A row means | Value of one period | Undefined when |
| --- | --- | --- | --- |
| `events` | something happened at its timestamp: so many units left (a count), or one unit left with this lead time (a duration) | throughput: the sum of counts in the window ÷ its length; lead time: the `statistic` of the durations stamped in the window, nearest rank as ADR-0025 §3 | lead time: no row in the window |
| `interval_counts` | so many units in the interval of length `interval` that ends (or starts) at its timestamp | the sum over intervals inside the window ÷ the window's length | the intervals inside do not cover the window exactly (`gap`) |
| `counter` | a cumulative count read at its timestamp | (reading at the window's end − reading at its start) ÷ the window's length | no reading exactly at a bound (`no_reading_at_bound`); a reading in the window lower than the one before (`counter_decreased`) |
| `held` | a value that holds from its timestamp until the next row of the same entity and signal: a state code, or a level | state shares: the time in each code's states ÷ the window's length; WIP: the time-weighted mean of the level | no row at or before the window's start (`unknown_at_start`) |

Rows at one instant keep the input order (ADR-0017's stable sort), so for `held` the last
of them holds and the others held for no time: a rule, not a guess. A counter's count is
the difference of its readings at the exact instants of the window's bounds; readings in
between only show whether it was reset. A reading a minute early is not stretched to fit;
a looser rule can come later, since a stricter reader breaks no file.

**Periods without data.** A period with no row of any mapped entity and signal in its
window is undefined for every check (`no_rows`): a day the export does not cover, or a
holiday, is not read as a day without output. (The price: a checks file whose only signal
is a state that did not change all period gets that period `no_rows`; any other mapped
signal in the period, or a periodic reading, avoids it.) Within a period that has rows, the checks
file's declaration is taken at its word: no event means none happened, and a held value
holds to the window's end. The result lists every undefined period with its reason, and
the rows of an undefined period as unused (§9).

The measured values of a check are y₁ … y_p, one per defined period, `p` at most the number
of periods.

## 6. The simulated side

`<ID>` is a run id or an experiment id in the store (ADR-0033 §6). `compare` reads its
`result.json`, and the `model.json` of its first run, whose start, components and types it
needs. The run's model must state `experiment.start`; otherwise `compare.no_start`, exit 1,
with the fix to add it and run again (the run id changes, since the model does).

The simulated values x₁ … x_n are, per check:

- an experiment: the row's `per_replication.values` (ADR-0033 §4), one per counted run,
  `null` entries dropped and stated as `partly_undefined` with the count;
- a state-share row of several states: per replication, the sum of those states' rows,
  which `per_replication` makes exact;
- one run: its value, n = 1;
- a model that draws nothing (`no_random_draws`, ADR-0024 §4): the value is exact for the
  model, with no spread (`Side::Exact`).

A row defined in no replication (a lead time with no delivery) is not judged
(`undefined_in_run`). A document with `complete: false` (`budget_exhausted`, 14 of 20
runs, ADR-0025 §5) is compared over its counted runs, each complete; the comparison states
`complete: false` beside the id. Partial runs are never in the store (ADR-0024 §8), so no
cut number can be compared. Accuracy notes of a value (`censored`, `stopping: sequential`)
are carried into the comparison.

## 7. The rule behind "agrees" and "differs"

B5: "over 1,000 seeded cases, `compare` fails a model against data generated from that same
model no more often than its stated error rate; it fails a model with one deliberately wrong
parameter and names the metric". B6: "`compare` reports every observation it did not use,
with the reason". The rule has to state an error rate, so it must be a statistical test;
and the roadmap asks for a declared threshold, so the test must leave room for a gap that
is real but small enough not to matter.

**The gap and its interval.** D = x̄ − ȳ, simulated minus measured (page 14's "model −
observed"). Its standard error combines both sides, which is page 14's rule written with
standard errors instead of half-widths:

| Simulated n | Measured p | Standard error | Degrees of freedom | `method` |
| --- | --- | --- | --- | --- |
| 2 or more | 2 or more | √(s_x²/n + s_y²/p) | Welch–Satterthwaite, rounded down | `welch` |
| 2 or more | 1 | s_x · √(1 + 1/n) | n − 1 | `prediction_from_simulated` |
| 1 | 2 or more | s_y · √(1 + 1/p) | p − 1 | `prediction_from_measured` |
| exact (draws nothing) | 2 or more | s_y / √p | p − 1 | `measured_only` |

With one measured period, the measured value is one more draw of what the replications
show, so their spread is its spread when the model is right: a prediction interval, exact
for normal values. Likewise for one run against several periods. Rounding Welch's degrees
of freedom down widens the interval, since `StudentT` takes whole numbers (ADR-0014).

The half-width is h = t(df, 1 − α/2k) × standard error, with **α = 5 % for the whole
comparison** and k the number of values judged by this formula, Bonferroni over them, as
ADR-0007 and ADR-0027 §4 correct over a suite. The threshold T is the absolute one, or the
relative one times |ȳ|.

**The verdict** (question 1):

- **`differs`** when the whole interval of the gap lies beyond the threshold: |D| > T + h.
  Neither chance nor the tolerance explains the gap.
- **`agrees`** otherwise. With `shown_within_threshold: true` when the whole interval
  lies inside: |D| + h ≤ T, so the data show the model within its tolerance; with
  `false` when they cannot tell, and then `differs_beyond` (= T + h) says how large a gap
  could have hidden. Text: "agrees (shown within 3 %)", or "agrees, but these data cannot
  show it is within 3 %: a gap up to 5.1 % would not show".
- **`not_judged`**, with a reason, when no interval exists: `no_spread` (neither side has
  two values with a spread: one run against one period, or a standard error of zero, which
  would read as certainty, ADR-0025 §6), `undefined_in_run`, `no_measured_value` (every
  period undefined). One exception: when every simulated and every measured value is the
  same number (a state that never occurs on either side, or an exact model matching exact
  data), the verdict is `agrees` with accuracy `none`, `no_variation_observed`, and it is
  not counted in k.

**The comparison passes** (exit 0) when no value `differs` and none is `not_judged`; else
exit 5 (ADR-0019 item 3), with the complete document on stdout. A declared check that
could not be judged never passes.

**What is claimed** (`error_rate` in the document): if the model is right, in the sense of
the assumption of §5 (each period is distributed as one run of the model, and periods are
independent), the comparison wrongly says `differs` for at least one value with a
probability of at most 5 %. Exactly so for normal values and T = 0; approximately for
skewed ones, as t intervals over a few skewed values are (ADR-0027 §6); and less when T is
above zero. Under sequential stopping the level is nominal (ADR-0025 §7), and the document
says so. `agrees` is not a proof that the model is right: `shown_within_threshold` and
`differs_beyond` say how much it shows.

**How the interval's own uncertainty enters.** Through both standard errors and the t
quantile at the corrected level. The simulated value's 95 % interval in the result is
printed as it is, beside the gap's, and is not used directly: few replications give a
wide gap interval, which makes `differs` harder and `shown_within_threshold` rarer, and
the document shows both.

Page 14's table under this rule, k = 1 and a threshold of 2 % of the observed 623.4
(12.5 parts a shift):

| Model | Gap | h | Verdict, threshold 0 (page 14) | Verdict, threshold 2 % |
| --- | --- | --- | --- | --- |
| Lognormal | −5.3 | 7.3 (Welch, df 42) | agrees | agrees, not shown within (5.3 + 7.3 > 12.5) |
| Constant | +7.4 | 5.8 (df 20) | differs | agrees, not shown within |
| Exponential | −29.2 | 9.3 (df 47) | differs | differs (29.2 > 12.5 + 9.3) |

The h values are near the page's (7.5 and 5.8, from combined half-widths), and every
verdict at threshold 0 is the page's.

## 8. The comparison document

`taktsim compare … --format json` prints one document, format `taktsim-comparison/1`, an
open record like a result (ADR-0024 §2): readers ignore unknown keys, and a new optional
key is not a new format. Keys sort, numbers are shortest round-trip, there is no time of
day, host or path, so the same run, CSV bytes, checks bytes and taktsim version give the
same bytes on every platform.

```json
{
  "against": {"observations": {"rows": 14412, "sha256": "4be1…", "source_offsets": ["+01:00"],
                               "unused": 2210, "used": 12202}},
  "checks": [
    {
      "data": {"entity": "Line 1", "kind": "events", "signal": "good"},
      "differs_beyond": 0.00144,
      "gap": {"degrees_of_freedom": 21, "half_width": 0.00091, "level": 0.99375,
              "method": "welch", "value": -0.00048},
      "measured": {"accuracy": [{"interval": {"…": "…"}, "kind": "sampling"}],
                   "undefined": [{"period": 3, "reason": "no_rows"}],
                   "value": 0.01781, "values": [0.01802, 0.01766, 0.01795, null, 0.01761]},
      "metric": "throughput(sink)",
      "row": {},
      "shown_within_threshold": false,
      "simulated": {"accuracy": [{"interval": {"…": "…"}, "kind": "sampling"}],
                    "value": 0.01733, "values": [0.01721, 0.01750, "…"]},
      "threshold": {"relative": 0.03, "value": 0.00053},
      "unit": "items/s",
      "verdict": "agrees"
    }
  ],
  "checks_file": {"sha256": "91c0…"},
  "compared": {"complete": true, "horizon": "8h", "id": "exp-1f…",
               "provenance": {"…": "the run's, as stored"}, "replications": 10,
               "start": "2026-03-02T06:00:00+01:00", "stop_reason": "seeds_finished"},
  "counts": {"agree": 7, "differ": 1, "not_judged": 0},
  "error_rate": {"assumes": ["each period is like one run of the model, starting as it starts",
                             "periods are independent of each other"],
                 "correction": "bonferroni", "judged": 8, "per_value": 0.00625, "stated": 0.05},
  "format": "taktsim-comparison/1",
  "not_compared": [{"metric": "state_shares(weld)", "reason": "no_code", "state": "setup"}],
  "passed": false,
  "periods": [{"from": "2026-03-02T06:00:00+01:00", "index": 0, "rows": 2890,
               "to": "2026-03-02T14:00:00+01:00"}],
  "taktsim_version": "0.2.0",
  "unused": [{"count": 1440, "entity": "M3", "first_row": 4, "last_row": 14411,
              "reason": "unmapped", "signal": "temperature"}]
}
```

Every number above is illustrative.

| Field | Rule |
| --- | --- |
| `format` | `taktsim-comparison/1`. A new major number only for a breaking change. |
| `passed` | **The only field a reader uses to decide**, as `complete` is for a result: true exactly when exit 0. |
| `compared` | The id as given, its document's `complete` and `stop_reason`, the counted replications (1 for one run), the model's `start` and horizon, and the stored result's `provenance` copied whole (§10). |
| `against` | What it was compared with. M15a has `observations`: the file's SHA-256, its data rows, how many were used and unused (`rows = used + unused`), and the set of source offsets (ADR-0017). M15b may add `run` here, for a second run in place of data. |
| `checks_file` | Its SHA-256. With the two hashes, the run id and `taktsim_version`, the comparison can be made again. |
| `periods` | Every compared period with its window in the start's offset and its number of rows; an excepted one is not listed. |
| `error_rate` | §7's claim: `stated` (0.05), `judged` (k), `per_value` (α/k), `correction`, and `assumes`, the assumptions in words. |
| `checks[]` | One entry per value asked for, judged or not, in the order of the checks file, and within a check by code (state shares) in numeric order. `row` says which row (`{statistic: p90}`, `{code: 2, states: [idle, starved]}`). `simulated` and `measured` each carry `value`, `accuracy` (as ADR-0024 §4, a measured value over two or more periods with `kind: sampling` over its periods, over one period `none` with `single_period`) and `values`, one per replication or per period (`null` where undefined), so the gap can be recomputed from the document. `measured.undefined` lists each undefined period with its reason. `gap`: `value`, `half_width`, `level` of the interval (1 − α/k), `degrees_of_freedom`, `method`. `threshold`: as declared, and `value` in the metric's unit. `verdict`, `shown_within_threshold`, `differs_beyond`, and `reason` for `not_judged`. |
| `counts` | How many values agree, differ and were not judged. |
| `not_compared` | Model rows the checks file did not ask about where it could have: a state of a mapped component named by no code. Information, not a failure. |
| `unused` | §9. |
| `taktsim_version` | The comparing build's package version. |

Units are the result's base units (`items/s`, `share`, `s`, `items`); the text view may show
per hour, as `run`'s does. `compare` writes nothing: no file in the store, nothing in the
working directory. It is a read (spec §5, "idempotent reads"); an agent that wants to keep a
comparison saves stdout.

## 9. Every unused observation, with its reason (B6)

Every data row of the file is used by some check or counted under exactly one reason.
Groups make that complete without listing a million rows one by one: a group is the rows
with one reason, entity and signal, so its key alone says which rows it holds; it gives
their count and the first and last row numbers. Groups are sorted by the reason's place
below, then entity, then signal (byte order).

| Reason, in order of priority | The row |
| --- | --- |
| `missing_value` | has no value (ADR-0017's flag; it is not in the table) |
| `implausible` | has a value ADR-0017 flags as implausible: a negative count, a count that is not whole |
| `unmapped` | has an entity and signal that no check names |
| `before_start` | lies before the first period starts, and is not the held value at a window's start |
| `after_end` | lies after the last period ends |
| `excepted_period` | lies in a period that `except` leaves out |
| `between_periods` | lies between two periods, in none of them (`every` longer than the horizon) |
| `in_warm_up` | lies in a compared period before its metrics' window: the warm-up |
| `straddles_window` | an interval count whose interval crosses a window's edge |
| `period_undefined` | lies in a window whose value is undefined for every check that names it (§5) |

A row unused by every check takes the first reason that applies in this order. A row used
by any check is used. "Used" means read into a measured value: a held row that sets the
state at a window's start, and a counter reading checked for a decrease, are used. The
reason is an open word in the format, so a later reason is not a new format.

**The count invariant:** `against.observations.rows = used + Σ unused[].count`, and every
row of the file is in exactly one of the two; a property test requires it (§14). The text
view prints each group in one line and the total.

## 10. Provenance (spec §7, layer 3)

`compare` refuses a stored result, exit 1, type `compare.provenance`, at `<ID>`, when its
`provenance` is absent, lacks a field ADR-0024 §3 requires, names a `model_hash` that is not
the SHA-256 of the stored `model.json`, or, for a run, gives an id other than the one it is
filed under (ADR-0024 §6). The fix it names: remove the run and run the model again
(`taktsim store remove`, ADR-0033). A result that does not read at all stays `store.result`,
exit 7.

The comparison carries provenance of its own: the run's, copied whole, the two input
hashes and `taktsim_version`. So no comparison exists without the provenance of what it
compared.

## 11. `taktsim compare`: arguments, errors, exit codes, `describe`

```text
taktsim compare <ID> <OBSERVATIONS> --checks <PATH> [--store <DIR>] [--format text|json]
```

- `<ID>`: a run id or an experiment id (ADR-0033's value name `ID`; if M14b has not landed
  when M15a's code does, M15a adds it with that meaning).
- `<OBSERVATIONS>`: the CSV file (§4), value name `PATH`.
- `--checks <PATH>`: the checks file (§3), required. A later default, such as a file
  beside the model, breaks nothing.
- No other flag. The level α is fixed in M15a; a key for it can join the checks file later.

| Code | When |
| --- | --- |
| 0 | the comparison passed |
| 1 | `args.*`; `store.unknown_id`; `checks.*`; `observations.*`; `compare.no_start`, `compare.provenance`, `compare.unit_mismatch`, `compare.unmapped_state` |
| 5 | a value differs or a check could not be judged; the complete document is on stdout |
| 7 | `io.stdout`; `store.format`, `store.read`, `store.result`; `checks.io` and `observations.io` for a file that cannot be read |
| 101 | `internal.*` (ADR-0007) |

`checks.*` takes the loader's error names under its own namespace (`checks.unknown_key`,
`checks.wrong_type`, `checks.syntax`, as `model.*` has them) and adds `checks.format`,
`checks.not_comparable`, `checks.unknown_component`, `checks.not_accepted`,
`checks.unknown_state`, `checks.duplicate` and `checks.periods`. Every exit-1 line has
`path`, `found`, `allowed` and `example`; a checks error also `file`, `line` and `column`,
a CSV error `file` and `line` (§4). Errors are collected per stage (the id, the checks
file, the CSV, the rows against the checks) and a stage with errors stops the later ones,
so an agent gets every error of the first stage that has any.

**`describe` (B3).** `compare` gets its facts in ADR-0024 §10's exhaustive `match`:
purpose ("compare a stored run or experiment with measured data, check by check"), writes
nothing, not long-running, needs no person, input schemas `checks` and `observations` by
reference, result schema `comparison`, exit codes 0, 1, 5, 7 and 101, and one example:
`taktsim compare exp-1f… measured.csv --checks line.checks.yaml --format json`. `taktsim
schema` gains `checks`, `observations` (one CSV row's five fields as JSON Schema strings with
their patterns, the header and dialect in its description) and `comparison`. `describe.json`
is regenerated and committed with the code.

**B2.** A table of malformed invocations and files in `crates/taktsim-cli/tests/`, each
with its path-level JSON error and exit code: every malformed CSV fixture of ADR-0017; a
checks file with an unknown key, a wrong format, an uncomparable metric, an unknown
component, a state not of the type, a code twice, a missing threshold, an `interval` on
`events`, a period shorter than the horizon, an `except` out of range; a row in the wrong
unit; an unmapped code; an id that is unknown, malformed, or of a run without a start; a
result without provenance.

## 12. CSV export of results and traces: not now

Spec §8 lists it for v0.2 "if `trace query` and the JSON result leave a need". They do not:

- Every number a run or a comparison states is in a JSON document with a published schema,
  which every data tool reads, and a CSV of it would drop the accuracy that belongs to each
  number (principle 4), or need a column scheme of its own.
- A trace is read a page at a time with `trace query` (ADR-0033), filtered in the
  expression language; a CSV dump of a trace is the whole trace at once, which ADR-0019
  item 6 rules out for agents.
- The "measured" CSVs the tests and the Try it step need are made from runs by a test
  helper (`crates/taktsim-run/tests/support/observations.rs`): Sink deliveries as events,
  lead times as events, machine states as held codes, buffer levels as held counts, written
  with ADR-0017's `write_observations` and read back through the same reader as a user's
  file. The Try it CSV is generated by it and committed with a freshness test. Not a
  command.

ADR-0017's `CsvWriter` stays ready. If the reality check or the tutorial shows a need, a
command can come later; adding one breaks nothing. Spec §8's row says so (amendment 3).

## 13. What M16 inherits, and what it decides

Settled here, and M16 builds on it:

- `experiment.start` is the instant of simulation time zero, written with an offset; its
  canonical text keeps the offset; absent, nothing changes (§1).
- The local time at the start is the written offset's.
- Measured data meet the run as instants in UTC. Each row keeps its offset (ADR-0017), so
  data across a daylight-saving change line up exactly with no zone rules: **`compare` needs
  no time-zone database in M15a**, and this ADR adds none.
- Periods (§5) are the M15a way to compare several days. Each is compared as an independent
  run that starts as the model starts.

Left to M16's ADR (roadmap: "local time and daylight saving"; ADR-0017 answer 3, whose
OPC UA and MQTT moved out of v0.2):

- **Local time after the start.** A calendar such as "06:00 to 14:00, Monday to Friday" is
  in a plant's wall-clock time, which jumps by an hour twice a year in most of Europe. Read
  with the start's fixed offset, a week-long run across the change has its shifts an hour
  off after it. M16 decides between a fixed offset for the whole run, documented as such,
  and zone rules by name.
- **If zones by name:** a new form beside the string, such as `start: {at:
  "2026-03-02T06:00:00", zone: Europe/Berlin}`, or a zone key on the calendar; the string
  form keeps meaning one instant at a fixed offset, so no model changes. The rules must
  never come from the operating system (principle 3: no environment in engine logic); they
  would be data compiled into the build, versioned with the package, so the run id
  (ADR-0024 §6, the package version) covers them and `provenance` names them. A zone
  database is a new dependency; if it grows the bill of materials substantially, the
  owner decides it (CLAUDE.md, "Roles").
- **The repeated and the missing hour** of a change, for a calendar, and for a CSV in local
  time without offsets, which ADR-0017 reads only with one fixed offset today.
- **Calendar periods in `compare`.** "`compare` lines measured days up with the calendar"
  (roadmap M16): `periods` can gain a form taken from a calendar's shifts, and KPIs per
  shift within one long run replace the assumption that each period starts as the model
  does. Values of shifts in one run are not independent of each other, so M16's ADR says
  how §7's rule treats them (for example, one value per replication, averaged over its
  shifts).

## 14. Tests

| Test | Where |
| --- | --- |
| **B5, the error rate:** 1,000 seeded cases on `benchmarks/compare/line.yaml` (the chain with failures of `chain_failures.yaml`, with a start), its checks file over throughput, both machines' state shares, the buffer's WIP and the mean lead time, every threshold 0, the strictest case. The simulated side is an experiment of 10 seeds; the "measured" side is p runs of other seeds made into a CSV by the helper of §12, period j at `start + j × 24h`. Two blocks of 500: p = 5 (Welch) and p = 1 (prediction). Seeds fixed here: case i simulates seeds 4,000,000 + 100·i + 1 to + 10 and measures seeds 5,000,000 + 10·i + 1 to + p. Each block passes with at most 39 failed comparisons of 500 (5 % plus three standard errors), the whole with at most 70 of 1,000; the counts go into this ADR when measured. Runs in the `statistics` job, beside A2. | `taktsim-run/tests/compare_coverage.rs` |
| **B5, the wrong parameter:** the same, with the model's `weld` cycle time 20 % longer than the one the data come from, 100 cases with p = 5, seeds 6,000,000 + 100·i and up: at least 95 fail, and each names `throughput(sink)` or a state share of `weld` among the values that differ. | the same |
| `the_rule_on_page_14`: the table of §7 from the page's numbers, gap, h, degrees of freedom and verdicts; `prediction_interval_is_exact_on_normal_values` (proptest over seeded normal samples); `welch_df_is_rounded_down`; `zero_spread_is_not_judged`; `same_everywhere_agrees_without_an_interval`; `bonferroni_over_judged_values_only` | `taktsim-stats` |
| Each kind of §5 against values worked out by hand from rows written in the test: events, interval counts (with a gap and a straddling interval), a counter (a missing bound, a decrease), held states and levels (unknown at start, rows at one instant), a period with no rows | `taktsim-run/tests/compare.rs` |
| `every_row_is_used_or_listed_once` (proptest over generated tables, checks files and periods: `rows = used + Σ count`, and each group's key selects exactly its rows); one fixture per reason of §9 | the same |
| `a_result_without_provenance_is_refused`, and with a wrong model hash, and filed under another id | the same |
| `a_model_without_start_keeps_its_bytes` (canonical text, both hashes, run ids and golden results of every reference model); `start_changes_no_stream`; `start_is_canonical` (proptest: every accepted spelling normalizes to one text that reads back); `start_is_not_in_the_system_hash`; the refusals of §1 | `taktsim-model`, `taktsim-run` |
| `the_same_inputs_give_the_same_bytes` (two stores, two working directories); `a_comparison_writes_nothing` | `taktsim-run/tests/compare.rs` |
| Recorded CSV fixtures (B4): a "measured" week of the Try it line, made by the helper with one parameter changed, committed with a freshness test, compared in a CLI snapshot that names the metric that differs; ADR-0017's fixtures through `compare` | `taktsim-cli/tests/` |
| B2 and B3: §11's tables, `describe_is_fresh`, the walk-through with `compare` | `taktsim-cli/tests/` |

The B5 cases cost about four times A2's (10 runs and 1 to 5 more per case, of a line with
failures); an estimate, measured in the implementing pull request. `ci/statistics-filter.sh`
gains them, a tightened gate (`gate-change`).

## Consequences

- An agent can check a model against a CSV of a line in one command and read, value by
  value, how far it is, whether chance explains it, and which data it did not use.
- `taktsim-model`: `experiment.start` (§1); the model schema regenerates. A loader for the
  checks file on the same machinery, with its schema.
- `taktsim-stats`: §7's rule as a pure function. `taktsim-run`: the `compare` module and
  the dependency on `taktsim-adapters` (question 2). `taktsim-cli`: the command.
- `describe.json`, `schemas/` (`checks`, `observations`, `comparison`) regenerate.
- No new external dependency. Locked files: `ci/check-crates.sh` and the root
  `Cargo.toml` in question 2's pull request; `ci/statistics-filter.sh` with the code
  (`gate-change`, tightened).
- The v0.2 release publishes `taktsim-adapters` with the others (§2), on the owner's
  call; `ci/publish-dry-run.sh`'s list gains it then.
- M15a's code depends on M14a (ADR-0033 §4, `per_replication`); it needs nothing from M14b
  but the value name `ID` (§11).
- Concept page 14 gets one sentence when the code lands: taktsim combines the two standard
  errors at a level corrected for the number of values, which gives about the page's
  numbers.
- The Try it page gains M15a's step: a "measured" week of the Try it line, compare, read
  which number is off, change the model, compare again.

## Amendments

Written where they belong, marked "Amended by ADR-0036", in this pull request:

1. **Spec §4**, after the shift calendars' paragraph: an experiment may state the
   calendar date and time its run starts at, `experiment.start`.
2. **Spec §5**, the `compare` row: its input (a run or experiment id, a CSV of
   observations, a checks file), its output (per value: simulated with its interval,
   measured, the gap with its interval, the threshold and the verdict; the unused rows with
   their reasons), and exit 5.
3. **Spec §8**, the CSV out row: not in v0.2; JSON results and trace pages leave no need
   (§12).
4. **ADR-0017**, answer 3: M15a needs no zone names (§13); M16's ADR decides whether
   calendars or CSVs without offsets need them.
5. **ADR-0019** item 7, the `compare` row: `--checks <file>`.
6. **ADR-0020** §10: `experiment.start` joins the optional keys.
7. **ADR-0024** §3: `compare` refuses a result without provenance as `compare.provenance`
   (§10).

## One-way doors

None ships before the v0.2 release; the cost below is after it.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| `experiment.start`: the key, its place, RFC 3339 with an offset, the canonical text with the offset kept, in the model hash and not the system hash, absent changes nothing | every model with a start; M16's calendars | a model format change | `start_is_canonical`, `a_model_without_start_keeps_its_bytes`, `start_is_not_in_the_system_hash`, model schema freshness |
| Simulation time τ is the instant `start + τ` | M16, every comparison | every comparison and calendar | `start_changes_no_stream`, the kinds' hand tests |
| The checks file, `taktsim-checks/1`: its keys, one metric of one component per check, `states` from codes to state names, thresholds `relative` of the measured value or `absolute` | every checks file; v0.3's `calibrate` | a new format; every checks file | B2 table, schema freshness |
| The four kinds and their rules (§5), closed windows, a period without rows undefined | every measured value | every comparison changes | the kinds' hand tests |
| The rule of §7: Welch and prediction intervals, α = 5 % with Bonferroni, `differs` only beyond threshold plus half-width, `not_judged` fails, the words `agrees`, `differs`, `not_judged` (question 1) | what taktsim claims about a model and its data | a public claim withdrawn; every comparison's verdict | B5 tests, `the_rule_on_page_14` |
| `taktsim-comparison/1`: its fields, `passed` as the reader's only test, `against` as the place for what was compared with | M15b, M19, every reader | a new format | CLI snapshots, schema freshness |
| The unused reasons, their order and groups, the count invariant | every reader of B6 | a format change for the groups; a new reason is free | `every_row_is_used_or_listed_once` |
| `compare`'s arguments, `--checks`, exit codes, the error types of §11 | every script and agent | semver major (ADR-0019) | `describe_is_fresh`, the walk-through, B2 table |
| `taktsim_run::compare`, `CompareRequest`, `ObservationSource`, `taktsim_stats::judge`; `taktsim-run` depends on `taktsim-adapters` | every client | every client | doc tests, `ci/check-crates.sh` |
| No CSV export; no zone database in M15a | | none: adding either later breaks nothing | |

## Readings and disagreements

| # | What | Where | Resolution |
| --- | --- | --- | --- |
| 1 | "Throughput per interval" among the metrics; the engine's throughput is over one window | roadmap M15a | read as the throughput of each compared period (§5); a series within a period needs KPIs per interval, which M16's per-shift KPIs begin |
| 2 | The roadmap's examples of unused observations include "another unit"; a mapped row in a unit of another dimension contradicts the checks file | roadmap M15a, principle 2 | read as an error with row and column, `compare.unit_mismatch` (§4), not an unused row: skipping it would guess whether the declaration or the data is wrong. Unknown names and times outside the run are unused rows (§9) |
| 3 | Spec §5's `compare` takes "metrics" as an input | spec §5 | the metrics come from the checks file, with their data and thresholds; amendment 2 |
| 4 | Page 14 combines half-widths; the rule here combines standard errors at a level corrected for k | concept page 14 | the same idea, exact for the prediction case and Welch's; at k = 1 the page's numbers are nearly the same (§7); one sentence on the page with the code |
| 5 | ADR-0024 §3: "`compare` (M11) can refuse a result without" provenance | ADR-0024 §3 | it does, `compare.provenance` (§10); amendment 7 |
| 6 | ADR-0024 §8 left room for "M11's reports" beside a run in the store | ADR-0024 §8 | `compare` stores nothing (§8): a comparison is a read, and its inputs make it again |
| 7 | ADR-0017 answer 3 put IANA zones in v0.2 with OPC UA and MQTT, which moved out | ADR-0017, roadmap M16 | not in M15a; M16's ADR decides (§13); amendment 4 |

## Questions for the owner

1. **When does a model "agree" with measured data?** (§7) Three ways to read a gap
   between the model's number and the plant's, with a declared threshold such as "within
   3 %":

   - **A. Recommended: it differs only when chance and the threshold together cannot
     explain the gap.** The gap's uncertainty comes from both sides: the model's
     replications and the plant's periods. A correct model is wrongly failed at most once in
     20 comparisons, over all its numbers together, and the result says so. When the data
     are too few to show the model is within the threshold, it still agrees, but the result
     says that it could not show it, and how large a gap could have hidden.
   - **B. The gap alone against the threshold**, ignoring uncertainty. Simple, but a correct
     model is failed whenever the data happen to be noisy, and nothing says how often, so
     B5's "no more often than its stated error rate" cannot be met.
   - **C. It agrees only when the data show it within the threshold.** The burden is on
     the model: with too few data, even the true model fails, so how often a correct model
     fails depends on how much data there is. B5 would need rewording.

   *Example,* concept page 14's table, threshold 2 % (12.5 parts a shift): under A the
   lognormal (the true model) and the constant agree, the exponential differs (its gap of
   29.2 is beyond 12.5 + 9.3). Under C all three fail, the true model too: its gap of 5.3
   with an uncertainty of 7.3 reaches 12.6, a hair beyond 12.5, because 20 shifts cannot
   show more. With threshold 0, A gives exactly the page's verdicts.

   *Recommended:* A, at 5 % for the whole comparison, with "agrees" labelled when it is
   not shown within the threshold, and a check that cannot be judged at all failing the
   comparison.
2. **May `taktsim-run` depend on `taktsim-adapters`?** (§2) `compare` lives in
   `taktsim-run`, as every command's logic does, and reads the CSV through the adapter
   crate, which depends only on `taktsim-units`. That adds one name to `taktsim-run`'s line
   in `ci/check-crates.sh`, in the direction the gate allows, while a new line pins
   `taktsim-adapters` itself. CLAUDE.md treats a change that may loosen a gate as
   loosening. It also means the v0.2 release publishes `taktsim-adapters` beside the other
   crates, since crates.io needs every crate a published one depends on; whether and when
   to publish stays your call at the release. *Recommended:* yes, in its own small pull
   request before M15a's code (the gate line and the root `Cargo.toml` entry, both locked
   files), so the rule "never loosen a gate in the same pull request as the code" holds
   either way.

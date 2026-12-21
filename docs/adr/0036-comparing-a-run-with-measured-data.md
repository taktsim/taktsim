# ADR-0036: Comparing a run with measured data

- Status: accepted (2026-12-06, PR #107). Questions 1 and 2 by the owner, explicitly:
  answered in the lead session on 2026-12-06 ("A", "Warning is enough", "Yes"); the rest
  by review; §8 amended by ADR-0038 (`against` gets no `run`); §3, §5, §7, §9 and §13
  amended by ADR-0037 (shift calendars); §3, §5 and §9 amended by ADR-0039 (OEE and
  setup share); §3, §7 and §8 amended by ADR-0042 (both spreads over shifts, the guards);
  §3 and §8 amended by ADR-0046 (several codes for the same states); §3 amended by
  ADR-0041 (`stopped` in `states`); §7 amended by ADR-0043 (a floor under the degrees
  of freedom); §3, §7, §8 and §11 amended by ADR-0047 (a row in brackets, `counts` keys,
  `per_value`, error names); §7 and §8 amended by ADR-0049 (the text view for people, its
  warnings not repeated on stderr);
  version numbers after v0.2 amended by ADR-0050 (Calibrate is v0.4, Optimize v0.5,
  Plant v0.6; each was one lower when this was written); §5 and §8 amended by ADR-0051
  (the time compared beyond the readings is stated); §5, §7, §8 and the owner's answer to
  question 1 amended by ADR-0052 (`cannot_tell_yet`, and too little data fails)
- Date: 2026-12-06, revised the same day after the review of PR #107
- Amended: §14 by the pull request of the M15a code, PR #116 (accepted by review,
  2026-12-06): the counts of B5 as measured, and the wrong-parameter test over 20
  measured periods instead of 5, since 5 found the wrong parameter in 65 of 100. Slips
  settled by the code in PR #116, written in §2, §3, §5, §7 and §11: the
  value name `OBSERVATIONS`, lowercase argument paths, `checks.unknown_field`,
  `checks.not_allowed` and `checks.missing_field`, `no_events` and `empty_window`,
  `internal.compare` at exit 2, `judge` returning a `Result`, `basis`,
  `Method::SimulatedOnly`, `observations.invalid`, `wip(a, b)` refused, and a code's
  path as `states["2"]`
- Blocks: M15a; M16 (it builds on the start date, §1 and §13); used by M15b (the
  comparison document, §8), M18 (OEE joins the comparable KPIs), M19 (the tutorial ends
  with `compare`), the reality check after M15c
- Amends: spec §4 (the start date), §5 (the `compare` row), §8 (CSV out); ADR-0017
  (answer 3, time zones; the time types move to `taktsim-units`); ADR-0019 item 7 (the `compare` row); ADR-0020 §10 (an optional
  key); ADR-0024 §3 (the refusal of a result without provenance)
- Spec: §2 principles 1 to 4 and 7, §4, §5, §6 (output analysis, calibration's
  thresholds), §7 layer 3 (provenance), §8, §11 (v0.2: B2 to B6); ADR-0013, ADR-0014,
  ADR-0017, ADR-0019, ADR-0020, ADR-0024, ADR-0025, ADR-0026, ADR-0027, ADR-0030; ADR-0033
  (accepted, PR #105: each replication's value, `store.unknown_id`)

## Why the owner's acceptance, for two questions

Everything here is an engineering decision (CLAUDE.md, "Roles") except two points:

1. **The rule behind "agrees" and "differs"** (§7) is what taktsim will claim in public
   about a model checked against a plant's data, and how often it may wrongly fail a
   correct model. The lead told the owner this rule would come to them as a question.
   Question 1.
2. **`taktsim-run` gains `taktsim-adapters` as a dependency** (§2), the one new edge
   between taktsim crates this ADR needs. It widens one line of the crate-direction gate,
   `ci/check-crates.sh`, in the direction that gate allows. CLAUDE.md says a change that
   may loosen a gate is treated as loosening, which is the owner's; and it makes v0.2
   publish `taktsim-adapters`, which is public. Question 2.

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
  done in PR #105) adds each replication's value beside the mean (`per_replication`).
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
  parser (`Timestamp::parse_rfc3339`, which moves to `taktsim-units` so that the model
  loader can use it, §2): `T`, `t` or a space between date and time, a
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
  (v0.4) stays valid when only the start moves.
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

*Slip settled by the code in PR #116:* `judge` returns `Result<Judgement, StatsError>`: a
value that is not finite, or a threshold that is negative or not finite, is an error, not
a verdict (`StatsError::NotFinite`, `StatsError::InvalidThreshold`); `compare` never
passes either, so for it the error is `internal.compare` (§11). `basis(simulated,
measured)` tells, without a threshold, whether an interval exists and by which method, or
whether every value is the same; `compare` counts k with it before judging (§7).

`passed` is typed, so the CLI never parses a word to choose exit 5. `Failure` keeps its
classes: invalid input (exit 1) and I/O (exit 7).

`taktsim-run` names no KPI: which metrics can be compared, and which data each takes,
follows the KPI's `Kpi` variant (ADR-0025 §2), not its name. A package that registers
`census` as `Kpi::Occupancy` can compare it as `wip` is compared (principle 7).

**Three crates need ADR-0017's types, not one.** The model loader parses and writes
`experiment.start` (§1), so `taktsim-model` needs the RFC 3339 parser and `Timestamp`. The
checks file names entities and signals (`Name`) and may state an offset (`UtcOffset`, §3).
`compare` reads the CSV into the observation table. All of these live in
`taktsim-adapters` today, and `ci/check-crates.sh` lets `taktsim-model` depend only on
units and core.

| | H1. Move the pure time types down to `taktsim-units`; the checks loader in `taktsim-run` | H2. `taktsim-model` and `taktsim-run` both depend on `taktsim-adapters` | H3. Move the whole observation table and CSV reader into `taktsim-run` |
| --- | --- | --- | --- |
| New edges between taktsim crates | one: run → adapters | two: model → adapters, run → adapters | none |
| The model loader depends on a data adapter | no | yes: the crate that later holds OPC UA and MQTT features sits under the loader | no |
| Adapters stay one crate of opt-in features (CLAUDE.md, spec §10) | yes | yes | no: the CSV adapter leaves it |
| Cost now | moving one self-contained file (`observation/time.rs`, std only) and re-exporting it at its old path | none | moving the crate's content |

**H1.** `Timestamp`, `UtcOffset`, `SourceOffset`, `NaiveTimestamps`, `Rfc3339` and
`TimestampError` move to `taktsim_units::instant`: they are quantities of time, beside
`SimTime` and `SimDuration`, pure and with no I/O, and `time.rs` uses only `std` and
`thiserror`, which units already has. `taktsim-adapters` re-exports them at
`taktsim_adapters::observation`, so no path changes for a user of the adapter. This is
free now: adapters is not published (ADR-0031 §5), and adding public types to the
published `taktsim-units` breaks nothing. `Name` stays in adapters, since the checks
file's loader lives in `taktsim-run` (§3), which reads it through adapters anyway, using
`taktsim-model`'s public decoder (`Decoder`, `Fields`, `Record`, `parse`). So the model
loader gains no edge, and the observation table and the CSV reader stay where spec §10
puts them.

**Dependencies.** `taktsim-run` gains `taktsim-adapters` with its `csv` feature, which
brings only `taktsim-units` and `thiserror`, both already in the tree. No new external
crate. SHA-256 of the input files uses the `sha2` already in the tree (ADR-0021).
`ci/check-crates.sh` gains, in one small pull request (question 2):

- `taktsim-adapters` on `taktsim-run`'s line: **the one new edge**;
- `allowed taktsim-adapters "taktsim-units"`: adapters had no line, so this pins it (a
  tightening);
- a feature check: `taktsim-run` may enable only the `csv` feature of `taktsim-adapters`
  (a tightening). Without it the name-only gate would let `taktsim-run` switch on a network
  adapter's feature later unnoticed.

The root `Cargo.toml` gains a `[workspace.dependencies]` entry for adapters. Both files are
locked, so that pull request waits for the owner anyway.

**"Adapters are opt-in Cargo features"** (CLAUDE.md, Architecture). They stay so: CSV is
the `csv` feature of `taktsim-adapters`, off by default there, and `taktsim-run` opts in
to that one feature. CSV import reads the bytes of a file it is given and has no network
code, so having it always on in `taktsim-run` keeps "no network code in engine crates" and
"read-only toward production systems". A `compare` feature of `taktsim-run` was
considered: it would let a library user drop the CSV reader and the observation table
(about 5,000 lines with their tests and docs), at the price of a `describe` that differs
between builds of the same version, which an agent cannot tell apart. Not taken; adding it
later breaks nothing. A network adapter (OPC UA, MQTT) stays a feature that no taktsim
crate enables by default, which the feature check above holds.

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
| v0.4's `calibrate` reuses the thresholds | yes | yes | no |

**M2,** the **checks file**: a YAML or JSON document read in `taktsim-run` with
`taktsim-model`'s public decoder (the same YAML subset, decoder and positions as a model,
ADR-0020; §2), with its own schema, `taktsim schema checks`. It says what the data's names
mean and how close is close enough, so it is the model's acceptance test against one
source of data.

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
    ignore_codes: {"8": break, "9": no order}   # optional: codes with no model state yet
    threshold: {absolute: 2%}
  - metric: wip(buffer)
    data: {entity: "Puffer", signal: level, kind: held}
    threshold: {absolute: 1.5 parts}
  - metric: lead_time(sink)[statistic=p90]   # amended by ADR-0047 §2: was `statistic: p90`
    data: {entity: "Line 1", signal: lead_time, kind: events}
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
  (*Slip settled by the code in PR #116:* a metric naming two components is
  `checks.not_comparable`, "each check is one metric of one component"; write one check
  per component.)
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
  A state named under two codes is an error. *Amended by ADR-0046:* codes that name the
  same states are one row, read together; only a state under two codes with different
  states is an error. A model state named by no code is not compared, and the result says
  so (§8).
- `ignore_codes`: optional, for a state-share check only. Codes the plant records that
  have no state in the model yet, such as a break or "no order" before M16 brings planned
  time off, each with a short label of the user's (1 to 64 characters, shown in the
  result). A code in both `states` and `ignore_codes` is an error. Their rows are unused,
  `ignored_code`, with the label (§9), and the time they hold is left out of the measured
  shares (§5). Declared, not guessed: a code in neither list is still
  `compare.unmapped_state` (§4). *Amended by ADR-0042 §5:* when ignored codes hold rows in
  the compared periods and a state of the component named by no code holds time in the
  run (a mean share above zero over those periods), the shares compare over unequal
  totals; `compare` warns, `compare.unequal_totals`, naming the states, their shares and
  the fix (map the ignored code under `states` if it is the plant's record of that state).
- `statistic`: for a lead time only, one of its rows (ADR-0025 §3): `mean` (the default),
  `min`, `p50`, `p90`, `p95`, `p99`, `max`. *Amended by ADR-0047 §2:* written in brackets
  after the metric, as `what-if --metric` writes it, `lead_time(sink)[statistic=p90]`; the
  key `statistic` goes (`checks.unknown_field`), another label is `checks.not_allowed`
  and a selector that does not parse `checks.metric_syntax`, at `checks[i].metric`.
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
- *Amended by ADR-0037 §10:* `periods` may instead be `{calendar, shifts, except}`, a
  calendar of the run's model, names of its shifts (default all) and shift numbers of the
  run left out, exclusive with `every` and `count`; `states` may map a code to `off` for a
  component on a calendar (*amended by ADR-0041 §9:* and to `stopped` for one whose
  calendar has a planned stop that counts as a loss); and `observations.naive_offset` may be `run`, reading naive
  timestamps in the run's local time (its start's offset and its offset changes), a time in
  a missing hour an error with row and column, `observations.missing_local_time`.
- *Amended by ADR-0039 §10:* `data.kind` may be `reported`, with `interval` and `stamped`
  as for `interval_counts`, for `oee` and `setup_share` only; a check of `oee(<id>)` takes
  `factor` (`availability`, `performance`, `quality`, `oee` by default), refused for any
  other metric (*amended by ADR-0047 §2:* in brackets, `oee(weld)[factor=availability]`); a `threshold` of `{absolute: …}` for `oee` and `setup_share` is a share
  (`2%`, two points).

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

*Amended by ADR-0039 §10:* `Oee`, `oee(<id>)`, the row of `factor`, and `ChangeoverShare`,
`setup_share(<id>)`, are comparable, kind `reported`, rows a share (`%` or `1`).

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
- `compare.unmapped_state`: a state code that neither the check's `states` nor its
  `ignore_codes` names, at `observations[<row>].value`, with the fix to add it under
  `states` or `ignore_codes` at the check's path.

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
| `events` | something happened at its timestamp: so many units left (a count), or one unit left with this lead time (a duration) | throughput: the sum of counts in the window ÷ its length; lead time: the `statistic` of the durations stamped in the window, nearest rank as ADR-0025 §3 | lead time: no row in the window (`no_events`) |
| `interval_counts` | so many units in the interval of length `interval` that ends (or starts) at its timestamp | the sum over intervals inside the window ÷ the window's length | the intervals inside do not cover the window exactly (`gap`) |
| `counter` | a cumulative count read at its timestamp | (reading at the window's end − reading at its start) ÷ the window's length | no reading exactly at a bound (`no_reading_at_bound`); a reading in the window lower than the one before (`counter_decreased`) |
| `held` | a value that holds from its timestamp until the next row of the same entity and signal: a state code, or a level | state shares: the time in each code's states ÷ the window's time not in an ignored code; WIP: the time-weighted mean of the level | no row at or before the window's start (`unknown_at_start`); every moment in an ignored code (`all_ignored`) |

*Slip settled by the code in PR #116:* the reason words of an undefined period are
`no_rows` (no mapped row in the period, above), `no_events`, `gap`, `no_reading_at_bound`,
`counter_decreased`, `unknown_at_start`, `all_ignored`, and `empty_window`: the metric's
window has no length (a warm-up as long as the horizon), so no rate or share exists.

**Ignored codes** (§3) are what a plant records and the model cannot yet say. Leaving
their time out of the measured shares compares the model with the plant's time outside
breaks, while the model works through them: until M16's calendars, that is an
approximation, and the result says so on the value (`ignored`: the seconds left out in each
period) so a reader can judge it, and the result's `error_rate.assumes` gains a line for
each check with an ignored code ("the time in codes 8, 9 of Schweißen is left out of its
measured shares; the model does not stop for it"). **`ignore_codes` adjusts state shares
only, never throughput:** until M16, a model that works through the plant's breaks
produces in that time too, so the break time shows as a throughput gap (the model ahead of
the plant), and the comparison may rightly say `differs`. Lead time and WIP are read as
they are too.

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

*Amended by ADR-0051:* taken at its word, but not silently. When the compared time before
the first reading or after the last, over the readings of every checked signal, is longer
than the longest compared time between two readings that follow each other, the
comparison says so: one `compare.beyond_readings` warning with the facts as fields
(ADR-0051 §1 to §3), and one sentence after the text view's answer. No value or verdict
changes.

*Amended by ADR-0037 §10:* with `periods: {calendar, …}` each compared shift of the run is
a window, with the kinds' rules above, and the shifts are not independent periods: the
measured value is the mean over the compared shifts with a defined value (p = 1), and each
replication's simulated value the mean over the same shifts. Rows outside every compared
shift are unused, `outside_shifts`.

*Amended by ADR-0039 §10:* the kind `reported`: a row is a value the plant computed over
its span; a period's value is the one row whose span is exactly the period's window
(cut shifts are not compared, as for every kind), undefined `no_reported_value` without
one; the row is placed by its span, not its timestamp, for `no_rows` and the unused
reasons; two rows with one span are `compare.repeated_report`, exit 1.

*Amended by ADR-0052 §2, from v0.3:* for `events` and `held`, a period the file stops well
before the end of, or starts well after the start of, is undefined (`readings_fall_short`),
and fewer than 10 readings are too few to judge.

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
| 2 or more | exact | s_x / √n | n − 1 | `simulated_only` (*slip settled by the code in PR #116:* `judge` keeps the rule symmetric; `compare` never measures an exact value, so it never shows) |
| over m ≥ 2 calendar shifts, 2 or more | 1 (the mean over the shifts) | √((1 + 1/n) s_x̄² + c), c the plant's spread beyond the model's over single shifts (batches of ⌈√m⌉ from 17 shifts), when positive; never below `prediction_from_simulated`'s | Satterthwaite, rounded down, at least the columns − 1 (*amended by ADR-0043*) | `prediction_both_spreads` (*amended by ADR-0042 §2*) |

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
  show it is within 3 %: a gap up to 5.1 % would not show". *Extended for issue #135
  (wording only, the rule unchanged):* the text also gives the gap's interval, its level
  and its ends, and says when it lies wholly above or below zero ("the gap's 99 % interval
  is 1.6 % to 12.7 %, above zero: the model is higher than the plant"); and the warning's
  fix says whether more seeds could show the value within, and how many, or only more
  periods (issue #139).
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

*Amended by ADR-0052 §2, from v0.3:* an agreement not shown within its threshold is
`cannot_tell_yet`, with the reason `not_shown_within`, and still passes; a value with too
little data is `cannot_tell_yet` too, and fails the comparison.

**What is claimed** (`error_rate` in the document), worded exactly:

> If the model is right within its thresholds (for every value, the true gap is no larger
> than its threshold), then the comparison wrongly says **"differs"** for at least one value
> with a probability of at most 5 %.

Why it holds: if the true gap δ is within T, then |D| > T + h implies |D − δ| > h, which
the interval allows with probability α/k per value; Bonferroni bounds the sum by α. For a
model that is exactly right (δ = 0) this is B5's case. It is exact for normal values with
T = 0, approximate for skewed values, as t intervals over a few skewed values are
(ADR-0027 §6), and approximate for a relative threshold, since T is computed from the
measured mean. It rests on the assumption of §5 (each period is distributed as one run of
the model, periods independent of each other), which `error_rate.assumes` states. Under
sequential stopping the level is nominal (ADR-0025 §7), and the document says so.

**What is not in the 5 %:** a check that cannot be judged (`not_judged`) also fails the
comparison, but it is no statement about the model: it says the runs or the data are too
few to give an interval at all, and it names the fix (more seeds, more periods). It is
counted apart (`counts.not_judged`), never folded into the 5 %. B5's test counts every
failed comparison against its limits, with the `not_judged` ones in a count of their own
(§14).

**What "agrees" does not claim.** `agrees` is not a proof that the model is right. With
few data a model whose true gap is beyond its threshold can still agree, because the gap's
interval is wide (the example below, with 3 shifts). `shown_within_threshold` and
`differs_beyond` say how much an agreement shows. So that an agent reading only `passed`
still meets it, an agreement not shown within its threshold is made visible in three
places: `counts.agree_not_shown` (*amended by ADR-0047 §1:* `agrees_not_shown`) in the document; a `warning` line on stderr per such value
(`compare.not_shown_within`, with the value, `differs_beyond` and the fix: more seeds or
more periods); and the text view's first line ("passed, but 2 of 8 values could not be
shown within their thresholds"). (*Amended by ADR-0049 §4, §5, §10:* the warning goes to
stderr with `--format json`; as text, the view prints each such value under "Can't tell
yet" and its answer counts them, "the data are too few to tell for 2 of 8 values", and
`--details` gives the fix.) It does not fail the comparison: the owner chose the
warning over option C (question 1, answered 2026-12-06).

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

*Amended by ADR-0037 §10:* with calendar periods the rule above applies unchanged to one
measured mean against the replications' means over the same shifts, so the method is
`prediction_from_simulated`; each value also lists `per_shift`, its shifts shown and not
judged, and `error_rate.assumes` states that the measured shifts together are distributed as
the same shifts of one run from its start.

*Amended by ADR-0042:* over calendar periods with two or more compared shifts and two or
more replications, the measured side's spread enters too. When the plant's shifts (from 17
shifts, its batch means of about √m shifts) vary around the model's shift levels more
than the replications' do, the standard error adds that excess, c (ADR-0042 §2), the method is
`prediction_both_spreads`, and the half-width is never below
`prediction_from_simulated`'s (whose `method` and degrees of freedom are reported when it
wins). `error_rate.assumes` adds that the plant's extra variation is taken as independent
between those columns, with the error rate measured when it is not, as a number. The ratio of the
two spreads is shown as `gap.spread_ratio`, and `compare.measured_varies_more` warns when
the plant varies clearly more, or in clearly longer runs (§3 there). A value the model holds
constant (it draws nothing, or two or more replications agree within rounding), against
shifts that vary, is judged `measured_only` on the plant's spread, with the same
warning (§4 there); it is no longer `no_spread`. One replication of a model that draws
stays `no_spread`.

The h values are near the page's (7.5 and 5.8, from combined half-widths), and every
verdict at threshold 0 is the page's. At 2 % the constant model agrees because its gap of
7.4 is within the 12.5 the threshold allows: passing it is what that threshold asks.

**With few data.** The same means, but only 3 observed shifts (each shift's spread, 12.2
parts, is the page's), so the measured side is far less certain:

| Model | Gap | h (df) | Threshold 0 | Threshold 2 % |
| --- | --- | --- | --- | --- |
| Lognormal | −5.3 | 31.9 (2) | agrees | agrees, not shown within |
| Constant | +7.4 | 30.4 (2) | agrees | agrees, not shown within |
| Exponential | −29.2 | 25.3 (3) | differs | agrees, not shown within (29.2 < 12.5 + 25.3) |

The exponential model, wrong by 29 parts a shift, agrees at 2 % on 3 shifts: that is the
cost of this rule, and why "not shown within" is made prominent above.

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
  "counts": {"agrees": 7, "agrees_not_shown": 2, "differs": 1, "not_judged": 0},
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

Every number above is illustrative. *Amended by ADR-0052 §2, from v0.3:* the format is
`taktsim-comparison/2`: `cannot_tell_yet` among the verdicts and in `counts`, whose keys no
longer overlap, `failed_because` and `gap_beyond_threshold` new, `shown_within_threshold`
gone.

| Field | Rule |
| --- | --- |
| `format` | `taktsim-comparison/1`. A new major number only for a breaking change. |
| `passed` | **The only field a reader uses to decide**, as `complete` is for a result: true exactly when exit 0. |
| `compared` | The id as given, its document's `complete` and `stop_reason`, the counted replications (1 for one run), the model's `start` and horizon, and the stored result's `provenance` copied whole (§10). |
| `against` | What it was compared with. M15a has `observations`: the file's SHA-256, its data rows, how many were used and unused (`rows = used + unused`), and the set of source offsets (ADR-0017). M15b may add `run` here, for a second run in place of data. (*Amended by ADR-0038 §10:* it does not; a run against another run is `what-if`, with its own document, `taktsim-what-if/1`.) |
| `checks_file` | Its SHA-256. With the two hashes, the run id and `taktsim_version`, the comparison can be made again. |
| `periods` | Every compared period with its window in the start's offset and its number of rows; an excepted one is not listed. |
| `error_rate` | §7's claim, which covers a wrong `differs` and not `not_judged`: `stated` (0.05), `judged` (k), `per_value` (α/k; *amended by ADR-0047 §3:* absent when k = 0, as in the what-if), `correction`, and `assumes`, the assumptions in words, with one line per check that ignores codes (§5). |
| `checks[]` | One entry per value asked for, judged or not, in the order of the checks file, and within a check by code (state shares) in numeric order. `row` says which row (`{statistic: p90}`, `{code: 2, states: [idle, starved]}`; *amended by ADR-0046:* `{code: 6, codes: [6, 8], states: [off]}` for several codes read as one). `simulated` and `measured` each carry `value`, `accuracy` (as ADR-0024 §4, a measured value over two or more periods with `kind: sampling` over its periods, over one period `none` with `single_period`) and `values`, one per replication or per period (`null` where undefined), so the gap can be recomputed from the document. `measured.undefined` lists each undefined period with its reason. `gap`: `value`, `half_width`, `level` of the interval (1 − α/k), `degrees_of_freedom`, `method`. `threshold`: as declared, and `value` in the metric's unit. `verdict`, `shown_within_threshold`, `differs_beyond`, and `reason` for `not_judged`. |
| `counts` | How many values agree, how many of those are not shown within their threshold (`agree_not_shown`, also a `warning` line each, §7), how many differ and how many were not judged. *Amended by ADR-0047 §1:* the keys are the verdict words, `agrees`, `agrees_not_shown`, `differs`, `not_judged` (the example above is written so). |
| `not_compared` | Model rows the checks file did not ask about where it could have: a state of a mapped component named by no code. Information, not a failure. |
| `warnings` | *Amended by ADR-0042 §6:* every warning the comparison gives (`compare.not_shown_within`, `compare.measured_varies_more`, `compare.unequal_totals`), with code, path, message, `found`, `allowed` and example, in stderr's order; stderr keeps them too. *Amended by ADR-0051:* also `compare.beyond_readings`, last, whose `coverage` gives its facts as fields. |
| `unused` | §9. |
| `taktsim_version` | The comparing build's package version. |

Units are the result's base units (`items/s`, `share`, `s`, `items`); the text view may show
per hour, as `run`'s does. (*Amended by ADR-0049 §10:* the text view is for people, in the
units they use, its technical lines with `--details`.) `compare` writes nothing: no file in the store, nothing in the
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
| `ambiguous_local_time` | *amended by ADR-0037 §10:* a naive timestamp read with `naive_offset: run` that falls in a repeated hour, so its instant cannot be told; *settled by PR #123:* such a row with an implausible value is `ambiguous_local_time`, since only a row in the table, which has an instant, is flagged implausible (a missing value still comes first) |
| `unmapped` | has an entity and signal that no check names |
| `ignored_code` | holds a code the check lists under `ignore_codes` (§3); the group also carries the code and its label |
| `before_start` | lies before the first period starts, and is not the held value at a window's start |
| `after_end` | lies after the last period ends |
| `excepted_period` | lies in a period that `except` leaves out |
| `between_periods` | lies between two periods, in none of them (`every` longer than the horizon) |
| `outside_shifts` | *amended by ADR-0037 §10:* with calendar periods, lies outside every compared shift's window, and is not the held value at one's start |
| `in_warm_up` | lies in a compared period before its metrics' window: the warm-up |
| `straddles_window` | an interval count whose interval crosses a window's edge |
| `span_mismatch` | *amended by ADR-0039 §10:* a reported value whose span is no compared window |
| `period_undefined` | lies in a window whose value is undefined for every check that names it (§5) |

A row unused by every check takes the first reason that applies in this order. A row used
by any check is used. "Used" means read into a measured value: a held row that sets the
state at a window's start, and a counter reading checked for a decrease, are used. The
reason is an open word in the format, so a later reason is not a new format.

**The count invariant:** `against.observations.rows = used + Σ unused[].count`, and every
row of the file is in exactly one of the two; a property test requires it (§14). The text
view prints each group in one line and the total.

## 10. Provenance (spec §7, layer 3)

`compare` refuses a stored result in one of three ways, each with the codes the store's
other readers already give:

| The stored result | Error | Exit |
| --- | --- | --- |
| does not read as JSON of the result's schema at all | `store.result` (ADR-0024, ADR-0033 §8) | 7 |
| reads, but has no `provenance`, or lacks a field of it that ADR-0024 §3 requires | `compare.provenance`, at `<ID>` | 1 |
| has provenance, but its `model_hash` is not the SHA-256 of the stored `model.json`, or, for a run, it computes to an id other than the one it is filed under (ADR-0024 §6) | `run.stored_run_differs`, as reuse gives it (ADR-0024 §8, §9) | 2 |

The second row is the refusal spec §7 names, with a type of its own so that it is visible
and testable; it is exit 1 because what is missing is part of the input `compare` was
given, and nothing ran. The third keeps ADR-0024 §9's reading: a stored result that is not
its run's is exit 2 wherever it is found. Both name the fix: remove the entry and run the
model again (`taktsim store remove`, ADR-0033).

The comparison carries provenance of its own: the run's, copied whole, the two input
hashes and `taktsim_version`. So no comparison exists without the provenance of what it
compared.

## 11. `taktsim compare`: arguments, errors, exit codes, `describe`

```text
taktsim compare <ID> <OBSERVATIONS> --checks <PATH> [--store <DIR>] [--format text|json]
```

- `<ID>`: a run id or an experiment id (ADR-0033's value name `ID`; if M14b has not landed
  when M15a's code does, M15a adds it with that meaning).
- `<OBSERVATIONS>`: the CSV file (§4), value name `PATH`. *Slip settled by the code in PR
  #116:* the value name is `OBSERVATIONS`, so `describe` and `--help` tell it from
  `--checks <PATH>`; with `PATH` both showed as `<path>`. An error about an argument is
  at its name in lowercase, as `args.*` and `store.*` already write it: `<id>`,
  `<observations>`, `--checks`.
- `--checks <PATH>`: the checks file (§3), required. A later default, such as a file
  beside the model, breaks nothing.
- No other flag. The level α is fixed in M15a; a key for it can join the checks file later.

| Code | When |
| --- | --- |
| 0 | the comparison passed |
| 1 | `args.*`; `store.unknown_id`; `checks.*`; `observations.*`; `compare.no_start`, `compare.provenance`, `compare.unit_mismatch`, `compare.unmapped_state` |
| 2 | `run.stored_run_differs`: the stored result is not its run's (§10); `internal.compare` (below; *amended by ADR-0047 §4:* at 101) |
| 5 | a value differs or a check could not be judged; the complete document is on stdout |
| 7 | `io.stdout`; `store.format`, `store.read`, `store.result`; `checks.io` and `observations.io` for a file that cannot be read |
| 101 | `internal.*` (ADR-0007) |

`checks.*` takes the loader's error names under its own namespace (`checks.unknown_key`,
`checks.wrong_type`, `checks.syntax`, as `model.*` has them) and adds `checks.format`
(*amended by ADR-0047 §4:* `checks.unsupported_format`, as `model.unsupported_format`;
and `checks.metric_syntax`, §2),
`checks.not_comparable`, `checks.unknown_component`, `checks.not_accepted`,
`checks.unknown_state`, `checks.duplicate` and `checks.periods`. *Slip settled by the
code in PR #116:* "as `model.*` has them" decides: an unknown key is
`checks.unknown_field`, as `model.unknown_field`, and a YAML error `checks.yaml`. The
list is not closed: `checks.not_allowed` is a value or key the check does not take (a
kind of data the KPI does not read, `interval` or `stamped` where the kind has none,
`statistic` off a lead time (*amended by ADR-0047 §2:* a label in brackets the metric
does not take, at `checks[i].metric`), `states` or `ignore_codes` off state shares, a threshold
with both keys or neither, or not in the metric's dimension), and
`checks.missing_field` a key the check needs (`interval` and `stamped` of
`interval_counts`, `states` of state shares, `threshold`); `checks.io` is the file that
cannot be read (exit 7). A path to a state code is written as the loader writes a key
that is not a name: `checks[0].states["2"]`. `observations.*` are ADR-0017's problem
words, `observations.io`, and `observations.invalid` for a reader's error this build does
not know (ADR-0017's `ReadError` is non-exhaustive). An error of the comparison's own
arithmetic that the checks rule out (a value `judge` refuses) is `internal.compare`,
exit 2, as `run` reports its own `internal.*` failures; 101 stays the panic path of
ADR-0007. (*Amended by ADR-0047 §4:* every `internal.*` error exits 101, this one too: it
is a bug in taktsim, and exit 2 says the run failed.) One warning type:
`compare.not_shown_within` (§7), a `warning` line, not an error. Every exit-1 line has
`path`, `found`, `allowed` and `example`; a checks error also `file`, `line` and `column`,
a CSV error `file` and `line` (§4). Errors are collected per stage (the id, the checks
file, the CSV, the rows against the checks) and a stage with errors stops the later ones,
so an agent gets every error of the first stage that has any.

**`describe` (B3).** `compare` gets its facts in ADR-0024 §10's exhaustive `match`:
purpose ("compare a stored run or experiment with measured data, check by check"), writes
nothing, not long-running, needs no person, input schemas `checks` and `observations` by
reference, result schema `comparison`, exit codes 0, 1, 2, 5, 7 and 101, and one example:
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
result without provenance. (*Slip settled by the code in PR #116:* the ADR-0017 fixtures and every
`checks.*` error are tested through `compare` in `crates/taktsim-run/tests/compare.rs`,
where each is one call; the binary's table in `crates/taktsim-cli/tests/compare.rs`
covers the rest, a result without provenance included.)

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

*Amended by ADR-0037:* each point below is answered there: local time is the start's offset
and the model's `offset_changes`, with no zone database (§3); a time the change skips happens
at the change, a repeated one at its first occurrence; `start` is required with a calendar;
weekdays and dates are local; calendar shifts become periods judged by their mean per
replication (§10).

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
- **Whether `start` becomes required with `shifts:`.** It is optional here because nothing
  in a run reads it. A calendar of weekdays and clock times means nothing without a date
  to start from, so M16 decides whether a model with `shifts:` and no `start` is refused at
  load (making a key required where it was optional breaks no model that lacks `shifts:`),
  or whether a calendar can be read from a relative start ("day 1, 00:00").
- **The weekday and the date.** The start's local date, and so its day of the week, follow
  from the instant and its offset (`2026-03-02T06:00:00+01:00` is a Monday in that offset,
  and `2026-03-02T05:00:00Z` is a Monday too, but `2026-03-01T23:30:00-07:00` is a Sunday
  locally and a Monday in UTC). M16 says that a calendar reads local dates, which is what a
  plant means, and how the date moves on after the start: by the fixed offset, or by a
  zone's rules (the first point above).
- **Calendar periods in `compare`.** "`compare` lines measured days up with the calendar"
  (roadmap M16): `periods` can gain a form taken from a calendar's shifts, and KPIs per
  shift within one long run replace the assumption that each period starts as the model
  does. Values of shifts in one run are not independent of each other, so M16's ADR says
  how §7's rule treats them (for example, one value per replication, averaged over its
  shifts).

## 14. Tests

| Test | Where |
| --- | --- |
| **B5, the error rate:** 1,000 seeded cases on `benchmarks/compare/line.yaml` (the chain with failures of `chain_failures.yaml`, with a start), its checks file over throughput, both machines' state shares, the buffer's WIP and the mean lead time, every threshold 0, the strictest case. The simulated side is an experiment of 10 seeds; the "measured" side is p runs of other seeds made into a CSV by the helper of §12, period j at `start + j × 24h`. Two blocks of 500: p = 5 (Welch) and p = 1 (prediction). Seeds fixed here: case i simulates seeds 4,000,000 + 100·i + 1 to + 10 and measures seeds 5,000,000 + 10·i + 1 to + p. **Every failed comparison counts** (`passed: false`, whether a value differs or a check was not judged) against the limits: each block passes with at most 39 failed of 500 (5 % plus three standard errors, 25 + 3 × 4.87), the whole with at most 70 of 1,000 (50 + 3 × 6.89). So the test shows that the failure rate is not detectably above 5 %; it cannot show it is at most 5 % exactly. The `not_judged` failures are also reported in a count of their own (expected 0 on this model, whose machines both fail within a shift). Measured (M15a): p = 5, 13 of 500 failed; p = 1, 22 of 500; 35 of 1,000 in all; none of them `not_judged`. The two blocks are not independent: case i of the p = 1 block reuses the simulated seeds of case i of the p = 5 block and its first measured seed, so the bound of 70 of 1,000, which assumes independent cases, is a little optimistic; 35 is far inside it. Runs in the `statistics` job, beside A2. | `taktsim-run/tests/compare_coverage.rs` |
| **B5, the wrong parameter:** the same, with the model's `weld` cycle time 20 % longer than the one the data come from, 100 cases with p = 20 (four weeks of shifts); case i simulates seeds 6,000,000 + 100·i + 1 to + 10 and measures seeds 6,000,000 + 100·i + 51 to + 70: at least 95 fail, and each names `throughput(sink)` or a state share of `weld` among the values that differ. *Amended by the M15a code:* this row first said p = 5, which measured 65 of 100. Measured over the same seeds: p = 5, 65 of 100; p = 10, 97; p = 20, 100; and at p = 5 a cycle time 30 % longer, 86, 40 % longer, 95. The rule is working as written: `weld` is the bottleneck, so the error shows mostly in throughput (about 15 %), which `weld`'s breakdowns make noisy from shift to shift, and Bonferroni over k = 9 judged values with Welch's few degrees of freedom gives t near 4. In plain words: **with one week of data at threshold 0, a 20 % slower bottleneck is found about 2 times in 3.** p = 10 passes at 97 with these seeds but could fail on a small change to the random streams; p = 20 leaves more room. | the same |
| `the_rule_on_page_14`: the table of §7 from the page's numbers, gap, h, degrees of freedom and verdicts; `prediction_interval_is_exact_on_normal_values` (proptest over seeded normal samples); `welch_df_is_rounded_down`; `zero_spread_is_not_judged`; `same_everywhere_agrees_without_an_interval`; `bonferroni_over_judged_values_only` | `taktsim-stats` |
| Each kind of §5 against values worked out by hand from rows written in the test: events, interval counts (with a gap and a straddling interval), a counter (a missing bound, a decrease), held states and levels (unknown at start, rows at one instant), a period with no rows | `taktsim-run/tests/compare.rs` |
| `every_row_is_used_or_listed_once` (proptest over generated tables, checks files and periods: `rows = used + Σ count`, and each group's key selects exactly its rows); one fixture per reason of §9 | the same |
| `a_result_without_provenance_is_refused`, and with a wrong model hash, and filed under another id | the same |
| `a_model_without_start_keeps_its_bytes` (canonical text, both hashes, run ids and golden results of every reference model); `start_changes_no_stream`; `start_is_canonical` (proptest: every accepted spelling normalizes to one text that reads back); `start_is_not_in_the_system_hash`; the refusals of §1 | `taktsim-model`, `taktsim-run` |
| `the_same_inputs_give_the_same_bytes` (two stores, two working directories); `a_comparison_writes_nothing` | `taktsim-run/tests/compare.rs` |
| Recorded CSV fixtures (B4): a "measured" week of the Try it line, made by the helper with one parameter changed, committed with a freshness test, compared in a CLI snapshot that names the metric that differs; ADR-0017's fixtures through `compare` | `taktsim-cli/tests/` |
| B2 and B3: §11's tables, `describe_is_fresh`, the walk-through with `compare` | `taktsim-cli/tests/` |
| `ignored_codes_leave_their_time_out` (hand-worked shares with a break code), `a_code_in_both_lists_is_refused`, `an_ignored_row_is_unused_with_its_label` | `taktsim-run/tests/compare.rs` |
| `not_shown_within_warns` (the stderr line and `counts.agree_not_shown`), `the_few_data_table_of_section_7` | `taktsim-stats`, `taktsim-cli/tests/` |
| `a_stored_result_that_is_not_its_run_exits_2`; `a_result_without_provenance_exits_1` | `taktsim-run/tests/compare.rs` |
| The moved time types: ADR-0017's tests run unchanged against the re-exports, `adapters_reexports_the_time_types_of_units`; the feature check of `ci/check-crates.sh` refuses a manifest where `taktsim-run` enables another adapters feature (its own test, as `ci/schemas-test.sh` does for the schema check) | `taktsim-adapters`, `ci/` |

**Said beforehand:** if a B5 count comes out above its limit, the rule changes (for
example, a different interval for state shares, whose rare states are skewed and are read
at tails of about α/2k ≈ 0.2 %), and this ADR is revised and reviewed again. The seeds, the
limits and the model are not changed to make the test pass (CLAUDE.md, "Tests").

The B5 cases cost about four times A2's (10 runs and 1 to 5 more per case, of a line with
failures); an estimate, measured in the implementing pull request. `ci/statistics-filter.sh`
gains them, a tightened gate (`gate-change`).

## Consequences

- An agent can check a model against a CSV of a line in one command and read, value by
  value, how far it is, whether chance explains it, and which data it did not use.
- `taktsim-units`: the time types of ADR-0017 move here (`instant`), re-exported by
  adapters at their old path (§2); new public items of a published crate, so no breaking
  change.
- `taktsim-model`: `experiment.start` (§1), through `taktsim-units`; the model schema
  regenerates. No new dependency.
- `taktsim-stats`: §7's rule as a pure function. `taktsim-run`: the `compare` module, the
  checks file's loader on `taktsim-model`'s public decoder, and the dependency on
  `taktsim-adapters` (question 2). `taktsim-cli`: the command.
- `describe.json`, `schemas/` (`checks`, `observations`, `comparison`) regenerate.
- No new external dependency. Locked files: `ci/check-crates.sh` and the root
  `Cargo.toml` in question 2's pull request; `ci/statistics-filter.sh` with the code
  (`gate-change`, tightened).
- The v0.2 release publishes `taktsim-adapters` with the others (§2), on the owner's
  call; `ci/publish-dry-run.sh`'s list gains it then.
- M15a's code depends on M14a (ADR-0033 §4, `per_replication`); it needs nothing from M14b
  but the value name `ID` (§11).
- Rebased after #105 (ADR-0033) merged: the status lines of ADR-0019 and ADR-0024 carry
  both ADRs' amendments, the spec §5 rows both, and the ADR-0033 section numbers cited here
  (§1, §4, §6, §8) are those of the accepted text.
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
8. **ADR-0017**, Recommendation: the time types move to `taktsim-units` and are
   re-exported by the adapter at the same path (§2).

## One-way doors

None ships before the v0.2 release; the cost below is after it.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| `experiment.start`: the key, its place, RFC 3339 with an offset, the canonical text with the offset kept, in the model hash and not the system hash, absent changes nothing | every model with a start; M16's calendars | a model format change | `start_is_canonical`, `a_model_without_start_keeps_its_bytes`, `start_is_not_in_the_system_hash`, model schema freshness |
| Simulation time τ is the instant `start + τ` | M16, every comparison | every comparison and calendar | `start_changes_no_stream`, the kinds' hand tests |
| The checks file, `taktsim-checks/1`: its keys, one metric of one component per check, `states` from codes to state names, thresholds `relative` of the measured value or `absolute` | every checks file; v0.4's `calibrate` | a new format; every checks file | B2 table, schema freshness |
| The four kinds and their rules (§5), closed windows, a period without rows undefined | every measured value | every comparison changes | the kinds' hand tests |
| The rule of §7: Welch and prediction intervals, α = 5 % with Bonferroni, `differs` only beyond threshold plus half-width, `not_judged` fails and is counted apart, the 5 % worded as "wrongly said to differ" for any model within its thresholds, `agree_not_shown` and its warning, the words `agrees`, `differs`, `not_judged` (question 1) | what taktsim claims about a model and its data | a public claim withdrawn; every comparison's verdict | B5 tests, `the_rule_on_page_14` |
| `taktsim-comparison/1`: its fields, `passed` as the reader's only test, `against` as the place for what was compared with | M15b, M19, every reader | a new format | CLI snapshots, schema freshness |
| The unused reasons, their order and groups, the count invariant | every reader of B6 | a format change for the groups; a new reason is free | `every_row_is_used_or_listed_once` |
| `compare`'s arguments, `--checks`, exit codes, the error types of §11 | every script and agent | semver major (ADR-0019) | `describe_is_fresh`, the walk-through, B2 table |
| `taktsim_run::compare`, `CompareRequest`, `ObservationSource`, `taktsim_stats::judge` | every client | every client | doc tests |
| Crate layout (H1): the time types in `taktsim-units`, re-exported by adapters; the checks loader in `taktsim-run`; the one new edge `taktsim-run` → `taktsim-adapters`, with only `csv` enabled (question 2) | the crate graph; the public API of `taktsim-units` once released | moving the types again is a breaking change of `taktsim-units`; removing the edge means moving `compare` | `ci/check-crates.sh`, `adapters_reexports_the_time_types_of_units`, `cargo deny check` |
| `ignore_codes` and the share over the time not ignored | every checks file that uses it | a format change of the checks file | `ignored_codes_leave_their_time_out` |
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
| 8 | ADR-0024 §9 gives exit 2 for "a stored result that is not its run's"; a result without provenance is named by spec §7 | ADR-0024 §8, §9, spec §7 | a mismatch is `run.stored_run_differs`, exit 2, as ADR-0024 says; missing provenance is `compare.provenance`, exit 1, a refusal of input, nothing having run (§10) |
| 9 | "Adapters are opt-in Cargo features"; `taktsim-run` turns `csv` on always | CLAUDE.md, Architecture | CSV is still a feature of adapters, chosen by `taktsim-run`; it has no network code; the feature check keeps every other adapter feature off (§2) |
| 10 | The time types of the observation table live in adapters; the model loader needs them | ADR-0017, `ci/check-crates.sh` | moved to `taktsim-units` (§2, H1); amendment 8 |

## Questions for the owner

1. **When should taktsim say a model "agrees" with a plant's numbers?** (§7)

   **Answered by the owner, 2026-12-06: A** ("A: clearly beyond"), and on the
   sub-question, **"Warning is enough"**: a pass not shown within its threshold passes,
   with the flag of §7, and does not fail. **Added by the owner, 2026-12-21** (ADR-0052,
   question 1): a check with too little data fails.

   The model gives a number, say 618 parts a shift, with some uncertainty, because each
   simulated shift comes out a little different. The plant gives a number too, say 623,
   with its own uncertainty, because its shifts differ as well. You declare how close is
   close enough: "within 2 %", 12.5 parts. The question is what to do with the uncertainty
   when the gap (here 5) is compared with the 12.5.

   - **A. Fail only when the gap is clearly bigger than allowed.** The model fails only if
     the gap is beyond 12.5 even after allowing for the uncertainty on both sides. A model
     that is within its threshold is wrongly failed at most once in 20 comparisons, and
     taktsim can say so. *Cost:* with few data, a model that is really too far off can still
     pass, because the uncertainty is wide. The result then flags the pass as "not shown
     within the threshold" and says how big a gap could have hidden.
   - **B. Compare the gap alone with the threshold.** Simple to explain. *Cost:* chance
     alone decides some verdicts. A correct model fails whenever a few noisy shifts happen
     to be off, and nobody can say how often, so B5's "no more often than its stated error
     rate" cannot be met.
   - **C. Pass only when the data show the model is within the threshold.** The safest for
     whoever uses the model. *Cost:* with few data even the right model fails, and how often
     depends on how much data there is, so B5 would need rewording.

   *Example,* concept page 14's line, threshold 2 % (12.5 parts a shift). The lognormal
   model is the right one, the constant model is 7 parts off (inside the threshold), the
   exponential model is 29 parts off (outside it).

   | | Lognormal (right) | Constant (7 off) | Exponential (29 off) |
   | --- | --- | --- | --- |
   | A, 20 observed shifts | passes, flagged | passes, flagged | fails |
   | B, 20 observed shifts | passes | passes | fails |
   | C, 20 observed shifts | fails (by a hair) | fails | fails |
   | A, 3 observed shifts | passes, flagged | passes, flagged | **passes, flagged** |
   | B, 3 observed shifts | passes on these numbers; fails about 1 time in 11 by chance | passes on these numbers; fails about 1 time in 4 by chance, though inside its threshold | fails |
   | C, 3 observed shifts | fails | fails | fails |

   With many data, A and B give the same verdicts. They differ only when the data are
   noisy: B then fails correct models by chance, A lets a wrong model through with a flag.
   With threshold 0, A gives exactly page 14's verdicts.

   *Recommended:* A, with three things around it. The 5 % is worded exactly: it covers
   "wrongly said to differ", for any model within its threshold. A check that cannot be
   judged at all (too few runs or periods to give any uncertainty) also fails the
   comparison, counted apart and never inside the 5 %. And a pass "not shown within the
   threshold" is made prominent: a count in the result, a warning line for every such
   number, and the first line of the text output. *Your call besides:* should such a
   flagged pass instead fail the comparison (that is C), or is the warning enough?

2. **May the comparison code use the CSV crate, which the v0.2 release must then publish?**
   (§2)

   **Answered by the owner, 2026-12-06: "Yes."** `taktsim-run` may use
   `taktsim-adapters`, with the tightening checks of §2, and v0.2 publishes
   `taktsim-adapters`; when to publish stays the owner's call at the release.

   `compare` reads a CSV file, and the code that reads CSV lives in the crate
   `taktsim-adapters`. The comparison itself lives in `taktsim-run`, where every command's
   logic lives so that a future Python package gets the same behaviour. So `taktsim-run`
   must be allowed to use `taktsim-adapters`. This is the only new link between taktsim's
   crates: the model loader needed some date-and-time types from the adapters crate too,
   and those move down into `taktsim-units` instead, at no cost. The same small pull
   request also tightens the rules: it fixes what the adapters crate may use, and checks
   that `taktsim-run` switches on only the CSV part of it, never a future network adapter.

   *Example:* today `ci/check-crates.sh` lists, for `taktsim-run`, the six crates it may
   use; `taktsim-adapters` becomes the seventh.

   *Cost:* because `taktsim-run` is on crates.io, the v0.2 release must publish
   `taktsim-adapters` as well (crates.io needs every crate a published one uses). It was
   held back in v0.1 because nothing used it; `compare` now does. Whether and when to
   publish stays your call at the release. The change touches two locked files (the gate
   script and the root `Cargo.toml`), so it waits for your approval either way.

   *Recommended:* yes, as its own small pull request before M15a's code. CLAUDE.md treats a
   change to a gate that might loosen it as loosening, which is yours to allow, and never in
   the same pull request as the code that needs it.

## Review of PR #107, and what changed

The thorough review (CHANGES NEEDED) found, and this revision answers:

1. `taktsim-model` needed the adapters' time and name types too (for `experiment.start`
   and the checks loader). Now the time types move to `taktsim-units`, re-exported by
   adapters, and the checks loader lives in `taktsim-run` (§2, H1). So the one new edge is
   still run → adapters, with a feature check added. Question 2 lists every change to the
   gate.
2. The 5 % covered `differs` only, while `not_judged` fails too. The claim is now worded
   exactly, and in its stronger form: any model within its thresholds is wrongly said to
   differ at most 5 % of the time. `not_judged` is counted apart, and B5 counts every
   failed comparison against its limits (§7, §14).
3. Said beforehand: a B5 count above its limit changes the rule, not the seeds or the
   limits (§14).
4. Question 1 is posed neutrally: B's verdicts on the example, A's cost with 3 shifts, and
   the "not shown within" flag made prominent (a count, a warning line, the text's first
   line), with the choice to make it fail put to the owner.
5. "Adapters are opt-in features": CSV stays a feature that `taktsim-run` opts in to. It
   has no network code, and the feature check keeps every other adapter feature off (§2).
6. M16's list gains whether `start` is required with `shifts:`, and how the weekday follows
   from the start's offset (§13).
7. Codes without a model state: `ignore_codes`, with a label, their rows unused as
   `ignored_code` and their time left out of the measured shares (§3, §5, §9).
8. A stored result that is not its run's is exit 2, `run.stored_run_differs`, as ADR-0024
   §9 says. Missing provenance stays exit 1 (§10; Readings 8).
9. Rebase notes for #105 (Consequences).

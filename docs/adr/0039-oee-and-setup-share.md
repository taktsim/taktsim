# ADR-0039: OEE and setup share

- Status: accepted (2026-12-06, PR #114), by review; §1, §2, §10 and the open point
  "conventions as keys" amended by ADR-0041 (a planned stop that counts as a loss); §10,
  its tests and its one-way doors amended by ADR-0047 (`factor` in brackets after the
  metric);
  version numbers after v0.2 amended by ADR-0050 (Calibrate is v0.4, Optimize v0.5,
  Plant v0.6; each was one lower when this was written)
- Date: 2026-12-06
- Blocks: M18; used by M19 (the tutorial reads a line's OEE), the reality check after M15c
  (a plant's reported OEE is the first number to check a model against)
- Amends: spec §4 (the Machine and Inspection rows, the OEE and setup share KPIs);
  ADR-0022 §9 (tag 28); ADR-0025 §1 (facts and `PlaceSpec`), §2 (three KPIs), §5 (target
  rows); ADR-0035 §8 (OEE's quality, and which machine a scrap counts against); ADR-0036
  §3 (`oee` and `setup_share` comparable, the kind `reported`, the key `factor`), §5 (the
  kind's rule), §9 (the reason `span_mismatch`); ADR-0037 (its open points for M18);
  ADR-0038 §6 (the default rows)
- Spec: §2 principles 2 to 4 and 7, §4 (KPIs, Machine, Inspection), §6 (output analysis),
  §11 (v0.2: B9); roadmap M18; ISO 22400-2; ADR-0015, ADR-0022, ADR-0023, ADR-0024,
  ADR-0025, ADR-0033, ADR-0035, ADR-0036, ADR-0037, ADR-0038

## Context

Spec §4 lists two KPIs that v0.1 does not report:

- **OEE**, "availability × performance × quality, per machine; planned downtime taken from
  ShiftCalendar";
- **Setup share**, "share of available time spent in setup; number of setups, per resource
  and per variant change".

The roadmap asks M18 to report OEE's three factors beside their product, to make both
metrics for `compare` ("OEE is a number a plant already reports, so it is the first one to
check a model against"), and to decide which time counts as planned, available and
productive, and which machine a scrapped unit counts against. Spec §4 says KPI definitions
follow ISO 22400 where it defines them.

What exists that this builds on:

- **States** partition each resource's time, and `state_shares` reports them exactly, in
  integer nanoseconds (ADR-0022 §5, ADR-0025 §2): `idle`, `busy`, `blocked`, `starved`,
  `down`, `setup`, and `off` on a calendar (ADR-0037 §4). `off` is planned time off: a
  break, the time between shifts, a holiday. In overtime under `work: finish` the state is
  the one the work gives (`busy`, `setup`, `down`), not `off`.
- **A calendar's own states** split planned time off into `break` and `off` (ADR-0037 §4).
- **Outcomes**: an Inspection decides `passed`, `rework` or `scrap` for each inspection,
  and the fold learns it as `Fact::Outcome { time, item, resource, outcome }`. ADR-0035 §8
  carried `item` in that fact "so that M18 can say which unit a scrap counts against".
- **Mean times**: a station states `mean_time`, the mean of its cycle time per variant
  (ADR-0023 §13, `MeanTimes`), in integer nanoseconds.
- **Setups**: a Machine changes over when a unit of another variant comes, priced by
  `matrix` for the pair, otherwise `per_variant`, otherwise free. The first unit costs
  none; a `0s` entry is no changeover (ADR-0022 §7). The `setup` note names the variant
  set up for, not the one before it (tag 9).
- **The `shifts` block** folds every metric over each shift's window (ADR-0037 §8).
- **`compare`** compares one metric of one component per check, period by period, with
  the data kinds `events`, `interval_counts`, `counter` and `held` (ADR-0036 §3, §5).

ISO 22400-2's terms are used below: planned busy time (PBT), actual production time
(APT), actual unit setup time (AUST), planned run time per item (PRI), produced quantity
(PQ) and good quantity (GQ), with availability = APT / PBT, effectiveness (performance) =
PRI × PQ / APT, quality ratio = GQ / PQ, and OEE their product. The standard itself is
not free; the definitions here are taken from secondary sources that agree on these
formulas (OPC 40001-1 annex C maps machine states to the same time elements). Where the
standard leaves a choice, or a simulation needs a rule it does not give, this ADR decides
and says so.

**Who decides.** Everything here is an engineering decision (CLAUDE.md, "Roles"): KPI
definitions, keys, a trace tag, result rows, a data kind, error and reason names. The
feature is in v0.2's scope by the owner's placement; it adds no dependency, breaks no
design principle and loosens no gate. There are no questions for the owner.

## The vocabulary

```yaml
components:
  - id: weld
    type: Machine
    cycle_time: { dist: lognormal, mean: 47s, sd: 6s }   # fitted from measured cycles
    cycle_time_by_variant: { premium: 60s }
    ideal_cycle_time: 42s                   # optional: PRI, the nameplate time per unit
    ideal_cycle_time_by_variant: { premium: 55s }   # optional, as cycle_time_by_variant
  - id: qc
    type: Inspection
    inspection_time: 40s
    ideal_inspection_time: 36s              # optional: PRI of an inspection
```

| Key | Meaning |
| --- | --- |
| `ideal_cycle_time` | the time one unit takes at the machine's rated speed, a constant duration above zero: ISO 22400's planned run time per item. Absent: the mean of `cycle_time` (§3) |
| `ideal_cycle_time_by_variant` | the same per variant, as `cycle_time_by_variant` is to `cycle_time`. A variant not listed takes `ideal_cycle_time`, or, if that is absent, its own mean cycle time |
| `ideal_inspection_time` | the same for an Inspection. Absent: the mean of `inspection_time` |

The result gains three metrics:

```text
oee(weld)          share     availability 0.81, performance 0.89, quality 0.97, oee 0.70
setup_share(weld)  share     0.06
setups(weld)       setups    total 14; {from: basic, to: premium} 7; {from: premium, to: basic} 7
```

## Decisions

### 1. Planned time: which time counts

Each factor needs a time to divide by. The choices are about breaks, the time between
shifts, overtime under `work: finish`, and a resource on no calendar.

| | T1. Planned time is the window less the resource's own `off` time | T2. Planned time is the calendar's `working` time | T3. Planned time includes breaks (ISO's planned operation time) |
| --- | --- | --- | --- |
| Availability ≤ 100 % with overtime under `finish` | yes: overtime is not `off`, so it is planned | no: work in overtime is outside the denominator (ADR-0037's open point) | no, as T2 |
| Read from the resource's own `state_shares`, by hand | yes: availability = `busy` ÷ (1 − `off`) | no: needs the calendar's shares too | no |
| The same fold rule with and without a calendar | yes: no calendar, no `off`, the whole window | needs a rule for no calendar | as T2 |
| A break counts as a loss | no | no | yes: a plant that reports this way shows lower availability |

**T1.** **Planned time is the window less the time the resource itself is `off`.** That
is ISO 22400's planned busy time (PBT):

- **Breaks and the time between shifts** are planned downtime, outside planned busy time,
  so they are never a loss. A plant that writes them into planned operation time and then
  subtracts them as planned downtime gets the same PBT; ISO's planned operation time
  (breaks included) is not reported, since no factor divides by it.
- **Overtime under `work: finish` is planned time.** The model declared that work under way
  is finished after the end of a shift, so that time was planned to be worked, though the
  calendar does not list it. A failure in overtime is a loss in it. This is what keeps
  availability at or below 100 %, the open point ADR-0037 left to M18.
- **A resource on no calendar** is planned for the whole window, as a v0.1 line works
  around the clock: a model without `shifts:` needs no rule of its own.
- **A shift's window** (ADR-0037 §8) gets the same rule: its planned time is the shift
  less the time the resource was `off` in it, its breaks. Overtime after a shift's end
  belongs to no shift, as ADR-0037 §8 already says, so it is in the run's planned time
  only.

*Amended by ADR-0041 §5:* a planned stop at a varying time is planned downtime, outside
planned time like a break, unless it `counts_as: loss`. Then the resource is `stopped`,
not `off`, so the stop is inside planned time. Planned time is still the window less the
resource's own `off` time.

The cost: a plant that counts breaks as lost time (T3) reports a lower availability than
the model, and a check against its number would differ. A `breaks: planned` option for that
convention can be added later without changing a model; the plant's convention is the
first thing the tutorial asks.

### 2. Availability: what counts as production

| | V1. Productive time is `busy`: setups, failures, starving, blocking and idling are losses | V2. Setups are planned (outside availability) | V3. Starving and blocking are not the machine's loss |
| --- | --- | --- | --- |
| ISO 22400 (availability = APT ÷ PBT, APT excludes setup) | yes | no | no: they are not APT |
| Shows on whom a line's losses fall | through `state_shares`, which say which state | hides setups | hides the line's balance, which is what a model is for |
| Read from `state_shares` | yes | yes | yes |

**V1.** **Availability = time `busy` ÷ planned time**, in integer nanoseconds over the
window, undefined when the planned time is zero (a window the resource spent wholly
`off`). Every planned moment not in a cycle is a loss: `setup`, `down`, `blocked`,
`starved`, `idle`. The factor says how much, and `state_shares` in the same result says
which. That is the answer to the roadmap's "which factor costs most", and then "why".
*Amended by ADR-0041 §5:* and `stopped`, a planned stop that counts as a loss; it has no
time role (§8).

**Capacity above one.** `busy` means at least one unit in a cycle (ADR-0022 §5), so
availability is the share of planned time with any work. A furnace with two places that
runs one load is available, and the half it does not use shows in performance (§3), where
ISO puts a rate below the rated one.

### 3. Performance: against what ideal time

**Performance = (Σ PRI of the units whose cycle ended in the window) ÷ (capacity × time
`busy`)**, undefined when the time `busy` is zero.

- **PRI per unit, by its variant.** The fold knows each living unit's variant (from its
  last class fact) and the resource's ideal time per variant, so Σ PRI is a sum of integer
  nanoseconds, one term per finished cycle. A Machine with `cycle_time_by_variant` has a
  mean per variant, so a mix of variants is weighed by the time each should take, as ISO's
  PRI × PQ is per product.
- **A cycle counts in the window it ends in.** A cycle paused across a shift's end (under
  `pause`) counts in the shift in which it ends, as a plant counts a unit when it is made.
- **An Inspection's cycle is an inspection**: Σ PRI counts each inspection ended, a
  reinspection again.

The ideal time:

| | I1. The mean cycle time, with an optional key for the rated time | I2. A required key | I3. The distribution's minimum |
| --- | --- | --- | --- |
| The Try it line and every v0.1 model get an OEE without editing | yes | no | no: an exponential or lognormal has none above zero |
| A model fitted to measured cycles (minor stops inside) can state the plant's rated time | yes, by the key | yes | no |
| Performance means something without the key | the speed against the model's own mean: 1 in expectation, less only by part load and window edges | | |

**I1.** Absent the key, PRI is the variant's mean cycle time, so performance is 1 in
expectation for a machine at capacity one, and what it shows is part load (capacity above
one) and the edges of the window. That is the truth about such a model: it has no speed
losses unless its cycle times include them. The key `ideal_cycle_time` says what the
plant's rated time is, and then a model whose cycle times were fitted from measured cycles,
with their minor stops and slow cycles inside, shows a performance below 1, as the plant
does. A key whose ideal time is above the variant's mean cycle time is refused (§9):
performance would exceed 1 in expectation, which means the ideal time is wrong.

**Performance can exceed 1 in one window.** With a random cycle time, a window whose
cycles happened to be short, or a window that gains a cycle begun before it, gives a value
above 1. It is not clipped, since clipping would bias every mean; it is an estimate, and
the accuracy of the value says how much it moves (§6). Availability and quality never
exceed 1.

### 4. Quality: from the Inspection's outcomes, and which machine a scrap counts against

**An Inspection's own quality** is its passed inspections ÷ its inspections ended in the
window: `outcome_shares(qc){passed}` (ADR-0035 §8), ISO's GQ ÷ PQ with an inspection as the
unit produced.

**A Machine's quality** depends on outcomes decided later, at an Inspection downstream.

| | Q1. Every station that worked on the unit since its last inspection | Q2. The last station before the inspection | Q3. The rework target only | Q4. No station: quality 1 at a Machine |
| --- | --- | --- | --- | --- |
| What the model states | the inspection checks the work done since the last check; nothing says which step caused a defect | a cause the model does not state | a repair place, not a cause | nothing about machines |
| A finer attribution, where a plant has one | an Inspection after each step, the model's way to say where a defect is found | | | |
| A Machine's OEE includes the scrap its output turns into | yes | only the last one's | only for rework | no |

**Q1.** **A cycle at a Machine is good unless the unit's next inspection after it sends
the unit to rework or scraps it.** Each unit carries the list of its cycles since its last
inspection (at stations that decide no outcome); its next outcome is the verdict on all of
them, and clears the list:

- `passed`: each cycle on the list is good;
- `rework` or `scrap`: each is not good. A unit sent back and made again at `rework_to`
  has a second cycle there, judged by its next inspection. Performance credits that pass
  and quality fails the first, so the product counts the unit's good ideal time once;
- the unit leaves the system without another inspection (delivered, or consumed by an
  assembly in a later tier): each is good, since no inspection found it bad;
- a disposal as scrapped without an outcome (no v0.2 component does it; the match is
  exhaustive): each is not good.

An Inspection's own cycle never goes on a unit's list, so a later inspection does not
charge an earlier one; its quality is its own outcomes. So a scrap at the final test of
`cut → weld → qc1 → paint → qc2` counts against `paint` and `qc2`, not `cut`, `weld` or
`qc1`. The reason against Q2 and Q3: the model states where a part is repaired and where it
is checked, never where its defect arose, and charging one station would invent that.

**Quality of a Machine = good cycles ÷ judged cycles**, among the cycles ended in the
window: a cycle's quality counts in the window its cycle ended in, though its verdict may
come later (in the next shift, or after the window). Undefined when no cycle in the window
is judged.

**A cycle nothing can judge is good at once.** At a station from which no component that
decides outcomes can be reached along the flow (a Machine after the last Inspection, and
every Machine of a model without one), no unit can be found bad, so its cycles are good
when they end: quality is exact, with no censoring entry. Every edge counts for this,
whatever its routing condition: a safe over-approximation, since a station it keeps is
only censored, never judged wrongly. The run layer computes this
per station from the flow graph at build, and gives it to the fold as
`PlaceSpec::judged_later: bool`; the fold learns no flow word. This keeps a v0.1 line's
OEE from carrying a note about units that nothing could ever judge.

**Censored cycles.** At any other station, a cycle not judged by the run's end (its unit
still inside, ahead of an Inspection it may reach) is left out of both counts, and when
there is any, the value carries ADR-0025 §3's entry `{kind: censored, units_inside:
<count>, detail}`. `units_inside` counts units, as ADR-0025 §3 does: the units still inside
with at least one unjudged cycle of that station in the window. `detail` also gives the
number of such cycles, larger only when a unit passed the station twice without an
inspection between.

### 5. OEE: the product, and when a factor is undefined

**`oee(<id>)` has four rows, in this order: `availability`, `performance`, `quality`,
`oee`**, labels `{resource, factor}`. Each factor is one division of two integers,
computed as the state shares are; the `oee` row is the product of the three rounded factors
in that order, so in every run and every shift it equals their product exactly as an `f64`,
which a property test requires.

- **Nothing made: `oee` is 0.** With planned time above zero and no cycle ended in the
  window (Σ PRI = 0), `oee` is 0, whatever the other factors are: availability may be 0
  (never `busy`, so performance is undefined) or above it (a cycle under way at the
  window's end, so performance is 0), and quality is then undefined (no cycle ended, so
  none judged). It is ISO's PRI × GQ ÷ PBT with nothing made.
- **Otherwise**, if any factor is undefined, `oee` is undefined; with no planned time
  every row is. So a window whose cycles ended but are all censored has `oee` undefined:
  something was made, and whether it was good is not known; its `censored` entry says how
  much. An undefined row is left out of that run's document, as `lead_time` is (ADR-0025
  §2).

**The identity, and the usual formula.** A × P × Q is the `oee` row by construction. It
equals the usual Σ PRI(good) ÷ (capacity × planned time) only when the resource has one
ideal time (or every variant the same quality) and no cycle is censored: with several
ideal times, Q weighs units by count and P by ideal time, and censored cycles are in P's
count but not Q's. ISO's formulas for a mix of products have the same property. The
document reports the product of the factors, and says nothing about the other form.

**Across replications** each row has its own interval, as every row does (ADR-0025 §5):
the `oee` row is the mean of the runs' OEE, an interval for the expected OEE of a run. It
is not the product of the three means, and the experiment document does not claim it is;
the identity holds per run and per shift, where the test checks it. A run in which a row
is undefined gives it `null` in `per_replication`; the mean is over the runs that define
it, and the row carries ADR-0025 §5's `{kind: partly_undefined, undefined, of, detail}`.
For `performance` and `quality` that mean is conditional on the runs that made (or
judged) something, as lead time's is on the runs that delivered. `oee` is 0, not undefined,
in a run that made nothing, so its mean leaves out only runs whose ended cycles were all
censored.

### 6. Accuracy

Every value carries ADR-0024 §4's accuracy: `single_replication` for one run, `sampling`
over replications, `no_random_draws` for a model that draws nothing. Quality, and the OEE
that multiplies it, carry `censored` as §4 says, the count averaged over replications as
lead time's is. Per shift, the values of one run carry `single_replication`, and no
interval is formed from the shifts of one run (ADR-0037 §8).

**A default ideal time is marked.** When a resource's ideal time is the mean cycle time
for some variant (no key states it, §3), its `performance` and `oee` rows carry a further
entry `{kind: ideal_time_not_stated, detail}`: performance is then about 1 by
construction, above 1 in about half the runs, and says nothing about speed losses. A
reader that does not know the kind reads it as no statement (ADR-0024 §4); the text view
prints it beside the value.

**OEE is a target row** (ADR-0025 §5): `precision: {oee(weld): 2%}` asks for the `oee`
row's half-width within 2 % of its mean; the factors are reported with their own intervals
but are not targets, so a precision rule does not run for four rows that move together.
`setup_share` is a target row too. A what-if without `--metric` (ADR-0038 §6) therefore
judges each Machine's and Inspection's `oee` row and each Machine's `setup_share`; a
`setup_share` that is 0 in every run (a machine without `setup`) does not vary and drops
out of the correction.

*Slips settled by the code in PR #125:* the text view prints `ideal_time_not_stated` as one
note below the tables, `Performance: no ideal time is stated, so it is measured against the
mean time ...`, not beside each value: the reason is the same for every resource, and a
mark in each cell would widen the table without saying more; the JSON carries the entry on
each value, as above. And across replications the `censored` count on `quality` and `oee`
is the mean over the runs that define the row, where lead time's is over every run: a run
whose ended cycles are all censored has neither row in its document, so its count is not
kept, and the row's `partly_undefined` entry counts that run instead. Keeping it would
need the run's fold again, as lead time reads its units inside from the trace; that can
come if the difference matters.

### 7. Setup share and the number of setups

**`setup_share(<id>)`, one row: time in `setup` ÷ planned time** (§1), the roadmap's
"share of available time spent in setup". Undefined when planned time is zero. ISO 22400-2
also defines a setup rate, which relates setup time to production time; this is not it, and
the name says "share" so as not to be mistaken for it.

**`setups(<id>)`: the changeovers begun in the window**, unit `setups`, one total row, and
one row per change of variant `{from, to}` that some counted run made, in the order of
the variants' ids (from, then to); a run that made none of that change counts 0, a true
value. Labels are `{resource, from, to}`, with the variants' names, as class rows name
theirs (ADR-0025 §2). This is the precedent of ADR-0025 §5 for scrapped and class rows:
rows of the changes that happened, not all n × (n − 1) pairs of up to 65,535 variants. A
change priced `0s` is no changeover (ADR-0022 §7) and is not counted; a drawn time of zero
is a changeover that took no time, and is.

**The trace does not yet say which variant a changeover leaves.** The `setup` note (tag
9) names the variant set up for, and the variant before cannot be read back from earlier
records: a change priced `0s` changes what the machine is set up for without a note. So
the Machine writes a new note when a changeover begins:

| Tag | Message | Kind | Priority | Fields | `message_name` |
| --- | --- | --- | --- | --- | --- |
| 28 | `Changeover` | note | never delivered | from u16, to u16 (variant ids) | `changeover` |

Added to `taktsim-components/3` (ADR-0035 §6), numbered from the next free one when this
lands (28 if no other track took it). It is written at the instant the changeover starts,
before that instant's `setup` note. The decoder refuses `from` equal to `to`. A trace
without setups gains no record. A machine is always set up for some variant before its
first changeover, since the first unit costs none (ADR-0022 §7), so `from` is always
known. `trace query` (ADR-0033 §1) gains the name.

Setup share and the number of setups accept a Machine only: an Inspection never enters
`setup` (ADR-0035 §1).

### 8. How the fold learns it, in neutral words

The fold in `taktsim-stats` has no factory word (ADR-0025 §1). These pieces carry what §2
to §7 need, as ADR-0035 §8 did for outcomes:

| Piece | Where | What |
| --- | --- | --- |
| `ComponentType::TIME_ROLES` | `taktsim-components` | which of the type's `STATES` is productive (`busy`), a changeover (`setup`, if any) and planned time off (`off`, if any). The run layer maps them to positions, as it does states |
| `ComponentType::ideal_time(&self) -> Option<MeanTimes>` | `taktsim-components` | PRI per variant, from the keys or the means (§3); `None` for a type that does no work |
| `MessageFact::Finished { item }` | `taktsim-components` | what `read_message` gives for a `CycleDone` delivered: the receiver ended a cycle of `item`. One delivered per finished cycle, a paused cycle's cancelled timer never is |
| `MessageFact::Change { dimension, from, to }` | `taktsim-components` | what it gives for tag 28 |
| `Fact::Finished { time, item, resource }`, `Fact::Change { time, resource, dimension, from, to }` | `taktsim-stats` | the same, in positions |
| `PlaceSpec` gains `roles`, `ideal` (integer nanoseconds per class, and a default), `decides: bool` (from `outcomes > 0`), `judged_later: bool` (§4) | `taktsim-stats` | what the fold divides by and whom a verdict charges |
| `Kpi::Oee`, `Kpi::ChangeoverShare`, `Kpi::Changeovers` | `taktsim-components` | the computations; `oee`, `setup_share` and `setups` are the package's words, given to `with_kpi` |

The fold keeps, per living item, its class and the list of its cycles awaiting a verdict
(a resource and an end time), so its memory grows with the work in process and the cycles
since a unit's last inspection, not with the run. A verdict adds each cycle to every window
its end time lies in: the run's and, with `with_windows` (ADR-0037 §8), its shift's, found
by a binary search over the sorted windows. Every new match is exhaustive, in the fold and
the run layer.

*Slips settled by the code in PR #125:* `ideal_time` returns an `IdealTime`, the means per
variant together with which of them a key states, since the run layer needs both: the ideal
time, and whether to mark the value `ideal_time_not_stated` (§6). The keys name variants,
the fold counts classes, so the run layer reads each variant's class id through a new
`Domain::classes` hook (a list of class names per dimension, `variant` for the flow
package), as it already reads class names from the trace. A unit consumed by an assembly
was a `Fact::Removed`, like a scrap; §4 judges the two differently (consumed: good;
scrapped without an outcome: not good), so the bridge gives a new `Fact::Consumed`. And a
verdict is good when the outcome is the first of the type's outcomes (`passed` for the
Inspection), which is how the fold reads "passed" without the word.

### 9. Model keys: validation

Each with its path, what was found, what is allowed and one valid example (principle 2).
No new type names.

| Path | Found | Type | Allowed, with the example |
| --- | --- | --- | --- |
| `components[i].ideal_cycle_time`, `.ideal_inspection_time` | a distribution; zero or negative; not a duration | `model.wrong_type`, `model.not_allowed` | `42s` |
| `components[i].ideal_cycle_time_by_variant` | not a mapping; an undeclared variant; an entry as above | `model.wrong_type`, `model.unknown_value` (with "did you mean"), as above | `{premium: 55s}` |
| `components[i].ideal_cycle_time` (or an entry of the mapping) | above the mean cycle time of a variant it applies to | `model.not_allowed` | the mean, which the message gives; the reason says performance would exceed 100 % in expectation |
| `components[i].ideal_inspection_time` | above the mean inspection time | `model.not_allowed` | the mean |
| `ideal_*` on a type that does not take it | | `model.unknown_field` | the type's keys |

*Slip settled by the code in PR #125:* a value that is not a duration is `model.unit`, as
for every duration key of the catalog, not `model.wrong_type`; a distribution in place of
the constant is `model.wrong_type`, as the table says.

The keys sit in `components`, so in the system hash as every component key is (ADR-0020
§8): absent, each is left out, and no existing canonical text, hash or run id moves.
Changing one changes the system hash, so a calibration (v0.4) would be run again; that is
the price of one rule for every component key. The model format stays `"1.0"`.

### 10. `compare`: OEE and setup share against the plant's figures

A plant reports OEE as a number per shift or per day, computed by its own system from its
own states and counts. That number is what M18 compares.

| | K1. A new kind `reported`: a value the plant computed over a stated span | K2. OEE recomputed from raw state and count rows | K3. `held` rows of the OEE figure |
| --- | --- | --- | --- |
| Compares the number a plant reports | yes | no: a recomputation with the model's conventions | yes, read wrongly: a daily figure does not hold until the next row |
| Rules with no free choice | yes: the span must be the window | many: which code is planned, PRI per product | |
| Data a plant has | its OEE report | an MES state log and counts | |

**K1.** The kind **`reported`**: a row is a value the plant computed over the span of
length `interval` that ends (or starts, `stamped: start`) at its timestamp, the keys of
`interval_counts` (ADR-0036 §3). The value of a period is the value of the one row of the
check's entity and signal whose span is exactly the period's window; undefined, with the
reason `no_reported_value`, when there is none. A row whose span is no compared window is
unused, `span_mismatch` (a new reason, after `straddles_window`). Two rows of one entity and
signal with the same span contradict each other, so they are an error, exit 1, type
`compare.repeated_report` (new), at `observations[<row>].timestamp`, with the other row's
number, as `compare.unmapped_state` is an error and not an unused row (ADR-0036 §4).

- **The window must be whole.** With `periods: {every, count}`, the window is the metric's
  window moved to the period's start (ADR-0036 §5), so a plant's daily figure meets a run
  of 24 h without a warm-up. With `periods: {calendar, …}`, it is the shift's window; a
  shift the run's window cut (`whole: false`) is not compared at all, as ADR-0037 §10
  already says for every kind.
- **A `reported` row is placed by its span, not its timestamp.** ADR-0036 §5 counts a row
  on the boundary of two adjacent periods in the earlier one; a row stamped at the start
  of a day, with `every` equal to the horizon, would then fall in the day before. So a
  `reported` row belongs to the window that is its span, for the period's value, for
  `no_rows` and for the unused reasons: a span that is the window of a period `except`
  leaves out is `excepted_period`; of a period undefined for every check,
  `period_undefined`; of a shift not compared, `outside_shifts`; a span that is no
  period's window, `span_mismatch`. Its timestamp places it in no period.
- **Units**: a share, `%` or `1`, converted exactly; another unit is
  `compare.unit_mismatch`. A `threshold` of `{absolute: …}` is a share, `2%` two points,
  as for a state share (ADR-0036 §3).
- **Which factor.** A check of `oee(<id>)` takes the optional key `factor`:
  `availability`, `performance`, `quality` or `oee` (the default), so a plant that reports
  its three factors gives four checks. `factor` is refused for any other metric. The same
  metric with the same factor twice is `checks.duplicate`. *Amended by ADR-0047 §2:* the
  factor is written in brackets after the metric, `oee(weld)[factor=availability]`, as
  `what-if --metric` writes it; the key `factor` goes.

**Comparable KPIs** (ADR-0036 §3's table) gain:

| KPI (`Kpi`) | Standard name | Kinds | Unit of the rows |
| --- | --- | --- | --- |
| `Oee` | `oee(<id>)`, the row of `factor` | `reported` | a share |
| `ChangeoverShare` | `setup_share(<id>)` | `reported` | a share |

`setups` is not comparable in M18; a plant's changeover log as `events` can come later, and
making a KPI comparable breaks no checks file. `reported` is refused for the other KPIs,
as any kind a KPI does not take.

The rule behind "agrees" and "differs" does not change (ADR-0036 §7): each period, or the
mean over compared shifts, is compared against the simulated values of the same window per
replication. The comparison's `assumes` gains, for each `oee` check, the conventions a
plant's figure must share to be compared:

- "planned time is time not off: breaks and time between shifts are outside it, overtime
  inside it (ADR-0039 §1)";
- "a scrap or rework counts against every station that worked on the unit since its
  last inspection (ADR-0039 §4)", when the factor is `quality` or `oee`;
- "the ideal time of <id> is its mean cycle time, so performance is about 1 by
  construction (ADR-0039 §3)", when no key states it and the factor is `performance` or
  `oee`.
- *Amended by ADR-0041 §9:* "planned stops are outside planned time, except those that
  count as a loss: <names> (ADR-0041 §5)", when the model has planned stops.

*Slips settled by the code in PR #141:* each line is written once per comparison, however
many `oee` checks need it, and the ideal-time line once per component. The planned-stop
line is written when a checked component follows a calendar with planned stops, and names
the stops of the calendars the checked components follow that count as a loss, each once,
in the order of the checks and then of each calendar; the domain gives them per component
through a new `Domain::loss_stops`, `None` by default. The comparison's `assumes` lines
come in one order: how the values are judged (the periods or shifts, ADR-0042 §4's line
for a value the model holds constant, runs stopped sequentially), then what the two sides
are taken to mean (codes left out of the measured shares, then these lines).
The comparison's row records an `oee` check's factor as `row.factor`, and the text view
prints it after the metric (`oee(cut) availability`). `%` is divided by 100, so `61 %` is
the share nearest 0.61. The window of a shift not compared, for `outside_shifts`, is its
whole window from the model's calendar: a shift the run cut, or one of a name not
compared. A period where some mapped row lies but none spans the check's window is
`no_reported_value`; one with no mapped row at all stays `no_rows`, as for every kind.

## Amendments

Each written where it belongs, marked "Amended by ADR-0039", when this is accepted:

1. **Spec §4**, KPI table: OEE as §1 to §5 define it, "planned time is time not off";
   setup share as §7. The Machine row gains the ideal cycle time, per variant; the
   Inspection row the ideal inspection time.
2. **ADR-0022** §9: tag 28, `Changeover`.
3. **ADR-0025** §1: `TIME_ROLES`, `ideal_time`, `Fact::Finished`, `Fact::Change` and
   `PlaceSpec`'s new fields; §2: `oee`, `setup_share` and `setups` in the KPI table and the
   registry table; §5: `setups` rows per change that some run made, as scrapped rows;
   `oee`'s `oee` row and `setup_share` among the target rows.
4. **ADR-0035** §8: a Machine's quality from the outcomes downstream, by §4's rule; the
   Inspection's own quality is its passed share.
5. **ADR-0036** §3: `oee` and `setup_share` comparable, the kind `reported`, the key
   `factor`; §5: the kind's rule; §9: the reason `span_mismatch`.
6. **ADR-0037**, open points for M18: planned time and setup share answered here.
7. **ADR-0038** §6: the default rows include `oee`'s `oee` row and `setup_share`.

## Tests

B9 for M18: each KPI against hand-computed traces.

| Test | Kind | What it requires |
| --- | --- | --- |
| `oee_by_hand_on_a_two_shift_week` | analytical (`rstest`), constant times, a calendar with a 30-minute break, failures at fixed times | each factor and the product equal fractions worked by hand in the test: planned time, `busy` time, Σ PRI, good and judged cycles |
| `oee_is_the_product_of_its_factors` | proptest over generated lines (capacity 1 to 3, variants, setups, failures, an Inspection, a calendar or none, warm-up) | where all three factors are defined, the `oee` row equals availability × performance × quality bit for bit, in the run and in every shift (it is computed so); each factor equals its integer ratio within 1 ulp; availability and quality in [0, 1] |
| `availability_reads_from_state_shares` | proptest | from the fold's integers, availability = busy ns ÷ planned ns and setup share = setup ns ÷ planned ns, exactly; against the document's rounded `state_shares`, `busy` ÷ (1 − `off`) within 4 ulps |
| `overtime_is_planned_time` | unit, `work: finish` into the night | the overtime's `busy` time is in the run's planned time; availability ≤ 1; a failure in overtime is a loss |
| `a_machine_on_no_calendar_is_planned_all_window` | unit | planned time = the window |
| `mm1_oee_is_rho` | analytical, M/M/1 at ρ = 0.8, no ideal key, 50 replications | the interval of availability covers 0.8, of performance 1, quality is exactly 1 |
| `performance_counts_part_load` | unit, capacity 2, one unit at a time | performance 0.5 by hand |
| `performance_per_variant` | unit, two variants with their own ideal times | Σ PRI by hand |
| `a_scrap_counts_against_the_stations_since_the_last_inspection` | unit, `cut → weld → qc1 → paint → qc2`, constant draws | a scrap at `qc2` lowers `paint`'s quality, not `cut`'s, `weld`'s or `qc1`'s |
| `a_rework_pass_counts_twice` | unit, a rework loop to `weld` | `weld`'s judged cycles count the unit twice, the first not good |
| `quality_without_an_inspection_is_one_and_exact` | unit | quality 1, no `censored` entry, though units are inside at the end |
| `unjudged_cycles_are_censored` | unit, units inside at the end ahead of an Inspection | the count in the `censored` entry, by hand; they are in neither count |
| `an_inspection_quality_is_its_passed_share` | proptest | an Inspection's quality equals `outcome_shares{passed}` exactly |
| `setups_count_by_change_of_variant` | unit, a `matrix`, a `per_variant` entry, a `0s` entry and a drawn zero | the rows of the changes made, by hand; the `0s` change neither counted nor listed; the drawn zero counted |
| `setup_rows_come_from_every_run` | unit, an experiment where one seed makes a change no other does | the row is present, 0 in the other runs |
| `tag_28_round_trips`, `tag_28_refuses_from_equal_to` | unit | the decoder |
| `an_undefined_factor_leaves_oee_out` | unit | §5's second rule |
| `nothing_made_is_oee_zero` | unit, windows with planned time: never `busy`; `busy` with a cycle under way at the window's end and none ended | `oee` 0 in each, quality undefined; and a window whose ended cycles are all censored has `oee` undefined |
| `a_machine_after_the_last_inspection_is_exact` | unit, `weld → qc → pack`, units inside `pack` at the end | `pack`'s quality exact, no `censored` entry; `weld`'s censored entry counts units |
| `a_default_ideal_time_is_marked` | unit | `ideal_time_not_stated` on `performance` and `oee` without the key, absent with it |
| `partly_undefined_oee` | experiment, a seed whose run makes nothing and one whose ended cycles are all censored | the first: `null` for `quality` (and `performance` if never `busy`), `oee` 0; the second: `null` for `quality` and `oee`; each mean over the runs that define it, with `partly_undefined` |
| `a_reported_oee_is_compared_per_shift` | integration | measured mean over whole shifts, simulated mean per replication; a `whole: false` shift not compared |
| `reported_rows_are_placed_by_their_span` | integration, `every` equal to the horizon, `stamped: start` and `stamped: end` | each day's figure compared with its own day; the last period defined; no row `no_rows` or misplaced |
| `a_span_that_is_no_window_is_unused`, `two_reports_for_one_span_are_refused` | integration | `span_mismatch`; `compare.repeated_report` with both rows |
| `factor_only_for_oee` | schema contract | `factor` on another metric refused with its path (*amended by ADR-0047 §2:* `[factor=…]`, at `checks[i].metric`; the cases are in `compare_reported.rs`'s errors) |
| malformed corpus | schema contract | every row of §9's table, each with path and example |
| `precision_on_oee` | experiment | `precision: {oee(weld): 2%}` runs on the `oee` row alone and stops when its half-width is within 2 % |
| `models_keep_their_dynamics` | golden traces | a model without setups keeps its trace bytes; with setups, tag 28 is the only new record |

Golden results change once: every result with a Machine or an Inspection gains the new
metrics (ADR-0025 §2 lists every registered KPI for every component it accepts). The
commit that regenerates them says so.

## Consequences

- A plant's reported OEE can be checked against a model, factor by factor, shift by shift.
- The Try it line has an OEE without editing it; the factor that costs most, and
  `state_shares` beside it, say where its losses are.
- Every result with a Machine grows by three metrics, and with an Inspection by one; the
  golden results change once. Run ids do not, since models do not change.
- A what-if without `--metric` judges one or two more rows per station, so its correction
  is a little wider; `--metric` remains the sharp question (ADR-0038 §6).
- Traces with setups gain a record per changeover, so the golden traces and the pinned
  stream hashes (`ci/trace-hashes.sh`) of models with setups change once; the commit that
  regenerates them says so. Traces without setups keep their bytes.
- The published 0.1.0 crates' types change: `Kpi`, `MessageFact` and `Fact` gain variants
  and are matched exhaustively by design, not `non_exhaustive`; `PlaceSpec` and
  `ComponentType` gain members. This is a semver break, taken with v0.2's others
  (ADR-0035, ADR-0037).
- **Stores of earlier builds.** Run ids do not change, since neither the model nor the
  message format's name does, but under the same id a result now has the new metrics,
  and a trace with setups has tag-28 records. A store written by a build before this
  change serves the old documents: reusing returns results without `oee`, one experiment
  could mix old and fresh runs, and `--no-reuse` only detects a stale run: it exits 2,
  `run.store_differs`, which says the engine changed (ADR-0024 §6, ADR-0033 §4). Nothing
  has been released, so no store needs migrating: delete a development store, or use a
  fresh `--store`, as ADR-0030 said.

## One-way doors

None ships before the v0.2 release; the cost below is after it.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| Planned time = window less the resource's `off`; breaks outside, overtime inside, no calendar the whole window | every OEE and setup share | every such result | `overtime_is_planned_time`, `availability_reads_from_state_shares` |
| Availability = `busy` ÷ planned; every other state a loss | every OEE | every such result | the same |
| Performance = Σ PRI ÷ (capacity × `busy`), counted at a cycle's end, not clipped | every OEE | every such result | `performance_counts_part_load`, `mm1_oee_is_rho` |
| `ideal_cycle_time`, `ideal_cycle_time_by_variant`, `ideal_inspection_time`; absent, the mean; above the mean refused | every model that states them | a format change; relaxing the refusal is free | malformed corpus |
| Quality: a Machine's cycle judged by the unit's next inspection, every station since the last one charged; unjudged cycles censored, `units_inside` counting units; a cycle at a station that reaches no Inspection good at once | every Machine's OEE | every such result | §4's tests |
| `oee` rows `availability`, `performance`, `quality`, `oee`, label `factor`; the product of the rounded factors; `oee` 0 when nothing was made | every reader of results, every checks file with `factor` (*amended by ADR-0047 §2:* `[factor=…]` in the metric) | a result format change | `oee_is_the_product_of_its_factors` |
| `setup_share` over planned time; `setups` rows per change made, from the runs, labels `{resource, from, to}` with variant names | every reader | every such result | `setups_count_by_change_of_variant`, `setup_rows_come_from_every_run` |
| `oee` 0 when nothing was made; a cycle nothing can judge good at once; `ideal_time_not_stated` | every OEE | every such result | `nothing_made_is_oee_zero`, `a_machine_after_the_last_inspection_is_exact`, `a_default_ideal_time_is_marked` |
| Semver: `Kpi`, `MessageFact`, `Fact` gain variants; `PlaceSpec`, `ComponentType` gain members | every user of the published 0.1.0 crates | a major version, taken once with v0.2's others | no automatic check yet; the release checklist (ADR-0031) |
| Tag 28 `Changeover`, its fields and name | every trace with setups | a new message format | `tag_28_round_trips`, golden trace |
| `reported` kind, exact span, a row placed by its span, `compare.repeated_report`, `span_mismatch`, `no_reported_value`; `factor` (*amended by ADR-0047 §2:* in brackets after the metric); the `assumes` lines | every checks file and comparison with them | a checks or comparison format change | §10's tests |
| `oee` and `setup_share` target rows | precision rules, the what-if's default k | which rows a rule runs on | `precision_on_oee` in the experiment tests |
| Error and reason names: `compare.repeated_report`, `span_mismatch`, `no_reported_value` | agents that match on them | a rename breaks them | malformed corpus |

## Readings and disagreements

1. **Breaks.** ISO 22400 places breaks in planned operation time and subtracts them as
   planned downtime; T1 reaches the same planned busy time without reporting planned
   operation time. Plants differ (some count breaks as loss), so the comparison states the
   convention it assumes (§10).
2. **Starving and blocking** are availability losses here, as ISO's APT ÷ PBT makes them,
   when the whole resource waits. At capacity above one, a resource with some places
   empty or holding finished parts while another works is `busy`, so that partial
   starving or blocking lands in performance, with part load (§2, §3). Some plants
   exclude "no material" or "no order" from planned time. A model shows these states
   apart in `state_shares`, so a reader can recompute that convention by hand; a key for
   it can come later.
3. **Part load as a performance loss.** ISO speaks of a work unit; for a machine with
   several places this ADR puts unused places in performance. Putting them in availability
   instead would make availability disagree with `state_shares{busy}`, which a reader
   checks first.
4. **Spec §4 says "planned downtime taken from ShiftCalendar".** Read as T1: the calendar
   decides when a resource is `off`, and the resource's `off` time is the planned
   downtime, with overtime under `finish` planned. The spec row is amended to say so.
5. **ADR-0035 §8** called the outcome shares ISO's scrap and rework ratios with
   inspections as the produced quantity; §4 keeps that for the Inspection and adds the
   Machine's rule.

## Open points

- **Line OEE**: one figure for a whole line (by its bottleneck, or by good units at the
  end against the line's rated rate). Not in the roadmap; additive.
- **Setup time per change of variant**, beside the count, and **setups as a `compare`
  metric** from a changeover log.
- **A rate per hour of working time** (ADR-0037's open point) stays open: no M18 KPI needs
  it.
- **Conventions as keys**: breaks as loss, starving as planned. Each additive. (*Amended by
  ADR-0041 §5:* a planned stop says how it counts, with `counts_as`; breaks as loss could
  reuse its state `stopped`.)
- **TEEP** (OEE over all time, not planned time) is availability × the planned share; it
  can come as a row if asked.

## Review of PR #114, and what changed

The thorough review (CHANGES NEEDED) found, and this revision answers:

1. Results and traces change under unchanged run ids, so a development store could serve
   or mix old documents. Consequences now has "Stores of earlier builds" (delete the store
   or use a fresh `--store`; `--no-reuse` only detects it) and names the one-time change to golden traces and pinned stream
   hashes of models with setups.
2. §5's zero rule disagreed with itself. Now any window with planned time and no cycle
   ended (Σ PRI = 0) has `oee` 0, whatever quality is. A window whose cycles ended but are
   all censored made something of unknown quality, so its `oee` is undefined, and §5 says
   so; `nothing_made_is_oee_zero` covers the cases.
3. A `reported` row stamped at a day's start would fall in the day before under ADR-0036
   §5. Now a `reported` row is placed by its span, for the value, `no_rows` and the unused
   reasons (§10); `reported_rows_are_placed_by_their_span`.
4. §5 says when A × P × Q equals the usual formula: one ideal time, no censoring.
5. The tests compare integers exactly and rounded shares within a few ulps.
6. Readings 2 says where partial starving and blocking go at capacity above one.
7. A default ideal time is marked on the value (`ideal_time_not_stated`, §6), and
   `compare`'s `assumes` names the ideal time and the scrap rule (§10).
8. A cycle at a station that reaches no Inspection is good at once, so a Machine after the
   last Inspection has no `censored` entry; `units_inside` counts units (§4).
9. "As ISO counts it" is gone; §4 says why a rework pass is not counted twice.
10. Cut shifts are left out as ADR-0037 §10 says; ADR-0036 §3's threshold line covers the
    two shares; §5 says what an undefined row does across replications.
11. `Kpi` is in the semver list; the doors table has a semver row and the `setups` labels
    (`{resource, from, to}`, variant names).

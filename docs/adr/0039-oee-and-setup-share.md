# ADR-0039: OEE and setup share

- Status: accepted (2026-12-06, PR #114), by review; condensed 2026-12-21
- Changed since by PRs #125 and #141 (details of §6, §8, §9 and §10), ADR-0041 (planned stops),
  ADR-0047 (`factor` in brackets), ADR-0053 (an Inspection's ideal time per variant) and ADR-0054
  (an Assembly, §7) and ADR-0055 (a Split, §4, §7); the text below is what holds now
- Full text, with the options and tests:
  `git show c6c70f4:docs/adr/0039-oee-and-setup-share.md`

Code and other records cite the section numbers and labels, so they stay as they were.

## Context

OEE is the first number a plant can check a model against, because it already reports it.
Spec §4 asks for OEE per machine and for the share of time spent in setups. Definitions
follow ISO 22400-2 as secondary sources give it; where it leaves a choice, this record decides.

## The vocabulary

| Key | Meaning |
| --- | --- |
| `ideal_cycle_time` | a Machine's rated time per unit (ISO's planned run time per item): a constant above zero. Absent, the mean of `cycle_time` |
| `ideal_cycle_time_by_variant` | the same per variant; one not listed takes `ideal_cycle_time`, or its own mean |
| `ideal_inspection_time`, `ideal_inspection_time_by_variant` | the same for an Inspection (per variant: ADR-0053) |

## Decision

### 1. Planned time: which time counts

**Planned time is the window less the time the resource itself is `off`** (**T1**), ISO's
planned busy time.

- Breaks, time between shifts and planned stops lie outside it. A planned stop that
  `counts_as: loss` lies inside it (ADR-0041 §5).
- Overtime under `work: finish` lies inside it, so availability never exceeds 100 %.
- A resource on no calendar is planned for the whole window.
- A shift's window follows the same rule; overtime after it belongs to the run only.

### 2. Availability: what counts as production

**Availability = time `busy` ÷ planned time** (**V1**). Every other state is a loss: `setup`,
`down`, `blocked`, `starved`, `idle`, `stopped`. So it can be read by hand from `state_shares`:
`busy` ÷ (1 − `off`). Above capacity 1, `busy` means at least one unit in a cycle.

### 3. Performance: against what ideal time

**Performance = Σ ideal time of the units whose cycle ended in the window ÷ (capacity × time
`busy`)**, each unit by its variant (**I1**). An Inspection's cycle is an inspection. Unused
places count here, as part load. Without a stated ideal time, performance is about 1 by
construction. It can exceed 1 in one window and is not clipped, which would bias the mean.

### 4. Quality: from the Inspection's outcomes, and which machine a scrap counts against

An Inspection's quality is its passed share. For a Machine (**Q1**): **a cycle is good unless
the unit's next inspection sends it to rework or scraps it.** The verdict falls on every
station that worked on the unit since its last inspection, because the model never states
which step caused a defect.

- A unit that leaves without another inspection makes its cycles good; one scrapped without
  an outcome does not. A part that an Assembly uses (ADR-0054 §7) and a unit that a Split takes
  apart (ADR-0055 §6) make theirs good.
- Quality = good ÷ judged cycles, among the cycles that ended in the window.
- At a station from which no inspection can be reached, over any edge, a cycle is good at once,
  so quality there is exact.
- Elsewhere, cycles not judged by the end are in neither count, and the value carries
  `{kind: censored, units_inside}`, which counts units.

### 5. OEE: the product, and when a factor is undefined

`oee(<id>)` has the rows `availability`, `performance`, `quality` and `oee`, labels
`{resource, factor}`. The `oee` row is the product of the three rounded factors, in that order.

- **Nothing made:** with planned time and no cycle ended, `oee` is 0.
- Otherwise it is undefined if a factor is, and an undefined row is left out.
- Across replications each row has its own interval, and the `oee` row is not the product of
  the three means.
- With several ideal times or censored cycles, the product differs a little from Σ ideal time
  of the good units ÷ (capacity × planned time).

### 6. Accuracy

ADR-0024 §4's, plus `censored` from §4 on `quality` and `oee`, averaged over the runs that define
the row. Where no key states the ideal time, `performance` and `oee` carry
`{kind: ideal_time_not_stated}`, which text prints as one note. The `oee` row and `setup_share`
are target rows for `precision` and the default rows of a what-if.

### 7. Setup share and the number of setups

- **`setup_share(<id>)`** = time in `setup` ÷ planned time.
- **`setups(<id>)`** = changeovers begun in the window: a total, and a row `{resource, from, to}`
  for each change some counted run made. A change priced `0s` is no changeover; a drawn zero
  is one.
- The trace gains a note, **tag 28, `Changeover`** (from u16, to u16, never equal), written
  before the `setup` note.
- Both accept a Machine, an Assembly (ADR-0054 §7), a Split (ADR-0055 §6) or a Line, for the
  changeovers its stations make together (ADR-0058 §5).

### 8. How the fold learns it, in neutral words

A type declares `TIME_ROLES` (productive, changeover, off) and `ideal_time`. `read_message` gives
`MessageFact::Finished` and `Change`; the fold sees `Fact::Finished`, `Fact::Change` and
`Fact::Consumed`. `PlaceSpec` holds the roles, the ideal times and `judged_later`, which the run
layer works out from the flow graph. A verdict is good when the outcome is the first of the
type's `OUTCOMES`. Memory grows with work in process, not with the run.

### 9. Model keys: validation

Refused with path and example: a distribution, zero or a negative time; an undeclared variant;
an ideal time above the mean it applies to, since performance would then exceed 100 % in
expectation. An absent key moves no hash.

### 10. `compare`: OEE and setup share against the plant's figures

The data kind **`reported`** (**K1**) is a value the plant computed over a span of `interval` that
ends at its timestamp, or starts there with `stamped: start`.

- A row belongs to the period whose window is exactly its span, whatever its timestamp. One that
  matches no window is unused, `span_mismatch`; a period with mapped rows but none for its span is
  undefined, `no_reported_value`, and one with no mapped row is `no_rows`; two rows for one span
  are an error, `compare.repeated_report`.
- Units are `%` or `1`. `oee(weld)[factor=availability]` picks a factor; without it, `oee`.
- `oee` and `setup_share` are comparable, `setups` is not.
- `assumes` states the conventions the plant's figure must share: what planned time is, which
  planned stops count as a loss, whom a scrap counts against, and which ideal times are only
  means.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| Planned time from the resource's `off` | the calendar's `working` time (T2) | overtime would push availability above 100 % |
| | breaks inside planned time (T3) | plants differ; it can come as a key |
| Setups, starving, blocking as losses | leaving them out (V2, V3) | not ISO, and it hides the line's balance |
| An optional ideal time | a required key (I2), the distribution's minimum (I3) | old models would have no OEE; many distributions have no minimum above zero |
| Charging every station since the last check | the last station, or the rework target (Q2, Q3) | the model does not state a cause |
| `reported` | recomputing the plant's OEE from raw logs, or `held` rows (K2, K3) | many free choices; a daily figure does not hold until the next |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The definitions of §1 to §5 and §7 | every OEE, setup share and count of setups |
| The ideal-time keys; above the mean refused | a model format change; relaxing is free |
| Row names, labels, `ideal_time_not_stated` | a result format change |
| Tag 28 | a new message format |
| `reported`, exact spans, `factor`, the reason and error names | a checks or comparison format change |
| The target rows | which rows a precision rule and a what-if judge |

## Not now

A line's OEE, setup time per change, setups in `compare`, breaks as a loss, starving as planned,
and OEE over all time (TEEP). Each can be added without changing a model.

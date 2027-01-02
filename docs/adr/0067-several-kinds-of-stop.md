# ADR-0067: Several kinds of stop on one station

- Status: accepted (2026-12-27, PR #324)
- Blocks: M35, M36
- Changed since by ADR-0068 (§1, §3, §4, §6: a stop that waits for people) and, from v0.6, ADR-0073 (§7: a
  stop without a length) and ADR-0077 (§2, §3, §5, §6: stops at recorded times)
- Amends: spec §3 to §5; ADR-0022 §5, §6, §8; ADR-0036 §3, §5; ADR-0037 §5; ADR-0038 §7; ADR-0041 §5;
  ADR-0057 §5, §6

## Context

A station has one kind of breakdown, `mtbf` with `mttr`, counted in calendar time. A real one jams
while it works, needs a new tool after 500 parts, and loses power at any time. Two
public logs of stops, both CC BY 4.0, say what matters: five packaging machines over two years
(zenodo.org, record 7071747) and a brick plant (record 24553268).

- Of about 91,800 stops of the packaging machines 10 began while the machine stood idle.
- 1 to 5 kinds make 80 % of the time down on four of the machines, 9 on the fifth. Most stops last
  minutes.
- The brick plant has cleaning both as planned and as unplanned, in one list with its breakdowns.

```yaml
- id: cut
  type: Machine
  cycle_time: 40s
  stops:
    - {stop: jam, every: {running_time: {dist: exponential, mean: 20min}}, duration: {dist: lognormal, mean: 3min, sigma: 0.8}}
    - {stop: tool-change, every: {cycles: 500}, duration: 6min, planned: true}
    - {stop: power, every: {calendar_time: {dist: exponential, mean: 30h}}, duration: 15min}
```

## Decision

### 1. The key `stops`

- On Machine, Assembly, Split and Inspection, a list of at least one kind. `stop` is its name, of
  the form of a component id, once per station.
- `every` has exactly one of three keys: `calendar_time` and `running_time` take a distribution,
  `cycles` a whole number of at least 1. `duration` is a distribution. None is a constant `0s`.
- `planned: true` marks a stop that somebody decided on. Left out, it is a breakdown.
- `mtbf` and `mttr` stay as they are, in format, trace, draws and results. **A station has
  `stops` or `mtbf`, not both:** what they say is one kind in `calendar_time`, and two places for
  breakdowns would be added up wrongly.
- `--set` names a kind by its name: `components.cut.stops.jam.duration=2min`.
- `by` says who clears it (ADR-0068). Room is left for what a stop costs, such as parts lost: one
  more key of a kind.

### 2. What counts

- **Every kind counts from the end of its own last stop,** or from time zero. The stops of other
  kinds do not set it back.
- `calendar_time` passes always; `running_time` only while the station is `busy`, so it stands
  still in a stop, a changeover and while it is `off`; `cycles` are the cycles that ended, of
  all its places together.
- On a calendar, `shifts[].failures` says whether `calendar_time` passes while the station is
  `off` or in a planned stop of the calendar, needed only for that count or `mtbf`;
  `shifts[].repairs`, needed for any stop, whether one under way goes on then.

### 3. One stop at a time

- **What falls due during a stop follows it,** in the order in which it fell due, and at one
  instant in the order of the list. So a tool change that is due when the power fails is made
  after the repair, not during it.
- A stop begins after everything else of its instant. **A tool change after 500 cycles therefore
  begins when cycle 500 ends, once its unit has left and the next has been put in,** if they can
  at once. A unit in the station keeps the time it has left. `mtbf` goes on to fail first in its
  instant, so that its traces stay.
- **Recorded stops** (ADR-0077 §1) take the place of all drawn ones of a station. They begin at their times, and of
  two that overlap the time counts once.

### 4. The state

A breakdown is `down`. A planned stop is `stopped`, the state of a planned stop that counts as a
loss (ADR-0041): both are inside planned time and lower availability. A station can now be
`stopped` without a calendar. While either waits for its people the station is `unattended`, and the
stop is under way (ADR-0068 §4). A Line stands still with either and takes its state.

### 5. Draws and trace

- The streams of a kind are `stop/<name>/after` and `stop/<name>/duration`. Its draws do not
  change when another kind is added, or the list is sorted anew.

| Tag | Message | Fields | Priority |
| --- | --- | --- | --- |
| 52 | `StopDue`, the station to itself | none | 10, the last |
| 53 | `StopOver`, the same | none | 1, as `Repaired` |
| 54 | `StationStopName`, a note at the start | kind u16, planned u8, name | |
| 55 | `StationStop`, a note at each step | kind u16, step u8: 0 begins, 1 pauses, 2 goes on, 3 ends | |

- A kind's number is its place in the list.
- A stop pauses while the station is `off` or in a planned stop of the calendar (ADR-0041 §4),
  whether or not `repairs` let its duration pass meanwhile. One that begins and ends then is not noted.
- A recorded stop of no kind has the number 65,535 and no name (ADR-0077 §7).
- The message format stays `taktsim-components/4`: a model without `stops` keeps every byte.

### 6. Results

Only for a station with `stops`, or one in `recorded` (ADR-0077 §7), each in the order of the list, over the run and per shift:

| Metric | Rows | Counts |
| --- | --- | --- |
| `stops(<id>)` | the total; `{resource, stop}` per kind | stops that began in the window |
| `stop_length(<id>)`, seconds | `{resource, statistic, stop}` per kind, `mean` and `max` | how long each stop that ended in it took, without its pauses; no row for a kind of which none did |
| `stop_share(<id>)` | the total; `{resource, stop}` per kind | the share of planned time; the kinds add up to `down` + `stopped` of its own |

A stop under way at the end has a number and a share, and no length. A constant rate
is a simplification: on three of the five machines the stops of a week hardly follow its running
hours.

### 7. `compare` with the plant's list of stops

- A row of the data is one stop: its start, the machine as `entity`, **the reason as `signal`**, and
  how long it took as `value`. The kind of data is `events`.
- `stops(<id>)`, `stops(<id>)[stop=jam]` and `stop_length(<id>)[stop=jam]`, its `mean` or with
  `statistic=max` its longest, can be checked.
- `signal` may be a list there, `[jam, foil jam]`: the plant's words for one kind. In every other
  check it stays one name.
- A reason no check names is listed under `unused`: a plant's list holds much that is not a stop
  of the machine. A reason that a check names and no row has counts as no stops, with the warning
  `compare.reason_without_rows`: it may be rare, or mistyped.
- Each check reads its rows by itself: a reason under two kinds counts for both.
- A stop counts in the period it began in, and its length in the one it ended in, as in the model.
  The length is taken as planned time, and the comparison says so.
- **A stop without a length** counts from v0.6 on; only `stop_length` leaves it out.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 `stops` beside `mtbf` refused | `mtbf` as one more kind, with a name of its own | two ways to say one thing, and its results would change |
| §1 `every` with one key | `every: 500, in: cycles` | a schema could not say which value goes with which count |
| §2 its own last stop | a tool's life that any repair renews | true of some repairs only; a key can add it |
| §3 one after another | stops side by side | a tool would be changed while the power is out |
| §3 after the instant | a tool change that waits for an empty station | with several places it might never come |
| §4 `stopped` | a third state for a tool change | every reader of states would need it, and the name of the stop says more |
| §7 a new kind of data | | a stop is an event with a duration, as a lead time is |
| §7 an unknown reason is an error | | it is listed, as others are; a state code has to be known, because its time is part of a share |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `stops`, its keys and names | a model format migration |
| What counts, from when, and the order of stops (§2, §3) | every result with `stops` |
| A planned stop is `stopped` | every such trace, result and OEE comment |
| The stream names | every draw of a stop |
| Tags 52 to 55, the steps, priority 10 | a new message format |
| The metrics, their rows and what each counts | every such result |
| A reason is the `signal`, stamped at the start; the name of the warning (§7) | every checks file and list of stops |

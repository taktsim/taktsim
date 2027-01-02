# ADR-0057: A paced line

- Status: accepted (2026-12-22, PR #222), by review
- Changed since by ADR-0058 (`setup`, and a Line without a `takt`, §1; the unit that waits for a
  changeover, §3, §5, §6; what starts a takt, §3, §7, §8) and ADR-0067 (a station's own planned stop, §5; `stop_share` of
  a station, §6), ADR-0076 (units at the start, §3)
- Blocks: M25a. A changeover that stations make together gets its own record (M25b)
- Amends: spec §4; ADR-0022 §4, §8, §10; ADR-0054 §3

## Context

On a car line every station works to one takt, all cars move on together, and a breakdown at one
station stops them all. Today each station passes its unit on alone, so a model sets every cycle
time to the takt and hides the real work times ([`docs/coverage-2026-12.md`](../coverage-2026-12.md)).

```yaml
components:
  - {id: bodies, type: Source}
  - {id: trim, type: Machine, cycle_time: 52s}
  - {id: doors, type: Machine, cycle_time: 47s, mtbf: {dist: exponential, mean: 5h}, mttr: 6min}
  - {id: glass, type: Machine, cycle_time: {dist: triangular, min: 40s, mode: 50s, max: 70s}}
  - {id: final, type: Line, stations: [trim, doors, glass], takt: 60s}
  - {id: sink, type: Sink}
flow:
  - [bodies, trim, doors, glass, sink]
```

## Decision

### 1. `Line`: a component that names its stations

- A `Line` is a component in no edge, as a ShiftCalendar is. `stations` lists at least two, in
  the order of the flow. `takt` is a constant duration above zero.
- `setup` is a changeover its stations make together (ADR-0058). With it, `takt` may be left out;
  what follows is a Line with one.
- The engine does not change: the Line tells its stations when to move.

### 2. Which stations, checked at load

- A Machine or an Assembly, with room for one unit (`capacity` absent or `1 parts`), in one Line
  at most.
- **A chain:** each station but the last has one edge, to the next, without a condition. Into each
  but the first come only units of the one before it and, at an Assembly, its other parts. A return
  (`rework_to`, or a split back) may go to the first station, not to another, and none may leave
  the last.
- At an Assembly past the first station, the unit the line brings is the main part. At every
  Assembly of a Line the main part's quantity is 1 for every variant.

An Inspection sends scrap and rework away at once, off the beat, and a Split makes several units
of one, so neither is a station of a Line; a test stands before or behind it.

### 3. When the line advances

As soon as all of this holds:

1. **The takt is over.** It counts from the last advance, and **stands still while a station is
   down or outside its working time**, as a conveyor does: a stop of a minute costs the line a
   minute, also where a station had slack. The other stations go on with their work meanwhile.
   Overtime under `work: finish` does not move the line.
2. Every station is up, in its working time, and empty or finished with its unit; the unit that
   waits at the first one for a changeover does not count, and stays (ADR-0058 §3).
3. The component behind has room for the unit of the last station, if it has one.
4. There is something to move: a unit on the line, or one that enters it.

Then each unit goes one station on, all at one instant. The first station is open for all of that
instant and takes one unit, a returned one before any other. **Without one, an empty place travels
down the line:** if the line waited for the next unit, the last ones before a gap would never come
off. A unit that comes later waits for the next advance.

**Only an advance that moved a unit starts a takt,** or the end of a changeover (ADR-0058 §3). So at the start of a run, and on a line that
has been empty for a takt, a unit enters at once and the takt counts from then. If the model's `fill` puts units in the line, a
takt starts with the run (ADR-0076 §3).

A station whose work, changeover or missing part outlasts the takt makes the line wait. The next
takt counts from the late advance: lost time is not caught up.

A finished unit that waits for the advance keeps its station `blocked`. An empty first station that
is up reports room to a choice rule (ADR-0023 §5), though its unit may wait for the advance.

### 4. No standstill

A unit in a Line may now wait for any other station of it. So the argument of ADR-0053 §1 and
ADR-0054 §4 is made with the Line as one node. By §2 units enter it at the first station, leave it
at the last, and only parts of an Assembly come in between, so a cycle through that node is a
cycle of the flow, which is refused. A circle of waits through a station short of a part would
join that part's supply to the Line without passing the Assembly, which ADR-0054 §4 rule 3
refuses.

### 5. The Line's states

The first that holds wins.

| Code | State | When |
| --- | --- | --- |
| 5 | `off` | a station is outside working time, but for a planned stop that counts as a loss |
| 6 | `stopped` | a station is in such a stop, or in a planned one of its own (ADR-0067) |
| 4 | `down` | a station is down |
| 7 | `setup` | its stations change over together (ADR-0058 §3) |
| 0 | `empty` | no unit is on the line |
| 1 | `running` | the takt is not over |
| 2 | `overrun` | the takt is over and a station is not finished; the unit that waits for a changeover does not count |
| 3 | `blocked` | all are finished and the component behind has no room |

`state_shares(<line>)` has them as rows, in the order `running`, `overrun`, `blocked`, `empty`,
`setup`, `down`, `stopped`, `off`; `setup` only with that key, and the last two only where a
station's calendar, or for `stopped` its own `stops`, can cause them (ADR-0037 L2, ADR-0041 §5). The state is not judged while units are between two stations.

### 6. Who stopped the line: `stop_share`

Of a station with `stops`, the metric of the same name says which kind held it (ADR-0067 §6).

**`stop_share(<line>)`** is the share of the line's planned time (the window less its `off`) in
which a station held the line: it was down, in a planned stop that counts as a loss, or not
finished when the takt was over (but for a unit that waits for a changeover). Time in which the line is `off` counts nowhere. A takt
  that ends as a station goes down is over only after the repair (§7).

- A total without labels, equal to `down` + `stopped` + `overrun` over planned time; and a row
  `{resource, station}` for each station, zeros included.
- **Where two stations hold the line at once, the time counts for both,** so the rows can sum to
  more than the total.
- The total can be a target of `precision` and is the default row of a what-if. `compare` does not
  take it yet. Time behind a full exit is `blocked` in `state_shares`, not here. A line
  whose last unit is taken at once is `blocked` for zero time, as a Machine is.

### 7. Messages and trace

| Tag | Message | Fields | Priority |
| --- | --- | --- | --- |
| 40 | `StationReport`, station to Line, when it changed | holds a unit u8, finished u8, down u8, rest u8 (0 working, 1 off, 2 stopped), a unit waits to enter u8 | 5 |
| 41 | `TaktOver`, the Line to itself: decide whether to advance, or to change over | none | 8 |
| 42 | `ExitOpen`, Line to its last station: it may offer its unit, or no longer | open u8 | 5 |
| 43 | `Advance`, Line to each other station, from the last to the first | none | 5 |
| 44 | `LineState`, a note at the start and at each change | state u8 | |
| 45 | `LineStop`, a note as a station begins or ends to stop the line | station u32, begins u8 | |

- **Every decision to open the exit or to advance is made at `TaktOver`**, on the reports as they
  then stand, whether the takt has just ended, a station has just become ready or
  a unit has come to an empty line. Failures,
  calendars, ended cycles and reports come before it, so no stop of that instant is missed. The
  one exception is a line `blocked` until now: the `Accept` of its last unit is its advance.
- `TaktOver` goes before `Pick` (9), so a station with a dispatching rule still picks after every
  offer of the instant, those of several Lines included (ADR-0023 §6).
- So whether a unit makes an advance does not depend on event order. Which of several offers a
  first station, or the component behind, takes without a rule does, as at any merge (ADR-0022 §3).
- Inside the Line a unit moves by `Arrive` without an offer. The last station offers and the
  first accepts as every station does, but only when the Line says so.
- This did not change the message format. A model without a Line keeps every byte of its
  trace, hashes and results. No random stream and no error name is new.

### 8. Runtime invariants

- Units leave the stations of a Line only at an advance, all at that instant.
- At an advance the last takt has run in full since the last advance or changeover, and no station is down, outside working time or
  unfinished.
- Outside an advance, no station of a Line offers or accepts a unit of the line. The rule that a
  free place never waits beside an offer (ADR-0022 §10) holds at its first station only at an
  advance.
- The Line's state and stops are what its stations' reports give.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 a component `Line` | a section `lines:`, as `shifts:` | nothing could name it in a metric or a `--set` path |
| | `PacedLine`, and another type for a joint changeover | a paced line that changes over as one would need both, and a rule between them |
| §3 the takt stands still at a stop | it runs on, so slack absorbs a short stop | spec §4: a breakdown stops the group. A key can add the other later |
| §3 an empty place | the line waits for the next unit | the last units of an order list would never finish |
| §6 time counted for each station | all of it for the first, or the last, to hold the line | with two late stations it hides one of them |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `Line`, `stations`, `takt` | a model format migration |
| When the line advances: the takt at a stop, the first takt, the empty place, no catching up | every result of a paced line |
| The rules of §2 | relaxing is free, tightening breaks models |
| The states, their codes and order; `stop_share` and its rows | every such trace and result |
| Tags 40 to 45 | a new message format |
| `TaktOver` at priority 8 | every result where two things fall on one instant |

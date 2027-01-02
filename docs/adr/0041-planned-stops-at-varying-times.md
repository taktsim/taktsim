# ADR-0041: Planned stops at varying times

- Status: accepted (2026-12-07, PR #127), by review; scope by the owner; condensed 2026-12-21
- Changed since by ADR-0050 (version numbers after v0.2, and stops by operating hours in v0.5) and ADR-0067 (§5: a station's own planned stop is `stopped`
  too); §3: a warning of a stop due at time zero (2027-01-01); the text below is what holds now
- Full text, with the options, the worked brick line and the tests:
  `git show c6c70f4:docs/adr/0041-planned-stops-at-varying-times.md`

Code and other records cite the section numbers and labels, so they stay as they were.

## Context

A real brick plant cleans its extruder every day at a different time, and on one day in
three stops for an hour because nothing is scheduled. ADR-0037's calendar knew only breaks
at fixed times. So the model's planned time off had no spread, `compare` could not judge it,
and OEE's planned time was wrong on most days. The plant also counts cleaning as an OEE
loss and the unscheduled hour as planned downtime, so a model must say which is which.

The owner decided the scope (2026-12-07): "A planned stop per shift with a random start
and/or duration, as part of the shift calendar. […] Full maintenance (by machine counters,
crews, spare parts)" stays in the Plant version, now v0.8; stops counted
by a machine's hours or cycles have since moved to v0.5 (owner, 2026-12-24).

## The vocabulary

```yaml
- id: one-shift
  type: ShiftCalendar
  pattern:
    - shift: day
      days: [mon, tue, thu]
      from: "07:15"
      to: "15:30"
      planned_stops:                              # optional, as breaks
        - stop: clean
          window: {from: "12:00", to: "15:20"}    # it begins in this window
          after: {dist: triangular, min: 0s, mode: 150min, max: 200min}
          duration: {dist: lognormal, mean: 22min, sigma: 0.84}
          chance: 70%
          counts_as: loss
```

| Key | Meaning |
| --- | --- |
| `stop` | required: a name in component-id form, at most 255 bytes, once per pattern entry |
| `window` | required: local times of day; the stop **begins** in it |
| `after` | time from `window.from` to the start; absent, uniform over the window |
| `duration` | required: any distribution of ADR-0003 |
| `chance` | share of the shift's occurrences with this stop, above 0 to 100 %; absent, 100 % |
| `counts_as` | `planned_downtime` (default) or `loss` (§5) |

## Decision

### 1. Where planned stops are declared

In a pattern entry, beside `breaks` (**L1**). A stop stops every follower of the calendar.
Machines cleaned at different times follow two calendars with the same pattern, and each
draws its own stops.

### 2. When a stop begins, how long it lasts, how many there are

- **Window.** `from` is the first such time at or after the shift's start, `to` the first
  after `from`. It lies inside the shift. Unlike a break it may begin at the shift's start.
  Windows may overlap each other and contain breaks.
- **Start.** `window.from + s`, with s from `after`: a constant, `uniform` or `triangular`
  that fits the written window, checked at load (**S3**). Rule G1 (ADR-0037 §3) turns it
  into an instant. A window that a clock change shrinks to nothing takes no stop.
- **Duration.** Elapsed time. The stop ends at its drawn end or its shift's end, whichever
  is first. A constant `0s` is refused; a drawn zero takes no stop.
- **How many.** Each entry gives at most one stop per occurrence of its shift (**C1**), when
  the draw is below `chance`. Write more entries for more stops, at most 65,535.

### 3. Random streams: one per calendar, stop name and purpose

Under the calendar's id: `planned_stop/<name>/chance`, `/after` and `/duration`. A stream is
taken when the run starts, only if some entry with that name needs it. The same name in two
pattern entries is the same stop on other days and shares the streams.

- All of an occurrence's draws are made when its shift begins, or when the calendar starts
  for a shift already under way: entries in written order, each chance, then `after`, then
  duration.
- An occurrence draws only what is random in its own entry, but draws it whether or not the
  stop happens. A cancelled or dropped shift draws nothing.
- So changing one stop moves no other stop's draws and no other component's, and a model
  whose stops are all constant at 100 % still counts as drawing nothing.
- **At time zero:** a stop that would begin at or before time zero is not taken, though its
  draws are made, because a follower learns at build whether it starts `off`. `validate`,
  `run` and `sweep` warn of a stop with a constant `after` that is due exactly at time zero
  (`model.stop_at_start`).

### 4. With breaks, other stops, holidays and clock changes

The calendar's state inside a shift is `break`, else `planned_stop` while a taken stop is
under way, else `working`. **A break wins,** and the stop runs on beneath it in wall-clock
time. Overlapping stops are one stretch. A holiday cancels the shift and its stops.

A follower's condition is `off` outside shifts, in a break, or in a stop that counts as
planned downtime; otherwise `stopped` in a stop that counts as a loss; otherwise `working`.

| From | To | Message |
| --- | --- | --- |
| `working` | `off` | `OffBegins` |
| `off` | `working` | `OffEnds` |
| `working` or `off` | `stopped` | `StopBegins` |
| `stopped` | `working` | `StopEnds` |
| `stopped` | `off` | `OffBegins` |

**In `stopped` a follower does what it does in `off`:** `work`, `repairs` and `failures` of
`shifts:` act as at a break, a Source holds its interval, and nothing is accepted or
offered. Between `off` and `stopped` nothing under way changes.

### 5. Its state, and how it counts in OEE: a choice per stop

- `planned_downtime`: followers are `off`, outside planned time, as in a break.
- `loss`: followers are in the state **`stopped`**, inside planned time and not `busy`, so
  an availability loss.

Availability stays readable from the resource's own shares: `busy` ÷ (1 − `off`).
`stopped` comes first in the state rule with `off`, so a machine that fails just before a
loss stop is `stopped`, not `down`. Every state may go to `stopped` and come from it. A station
with a planned kind in its `stops` is `stopped` in it as well, with or without a calendar
(ADR-0067 §4).

| Type | `STATES`, in row order | Code of `stopped` |
| --- | --- | --- |
| Machine | `idle`, `busy`, `blocked`, `starved`, `down`, `setup`, `stopped`, `off` | 7 |
| Inspection | the same without `setup` | 7 |
| Source | `waiting`, `blocked`, `stopped`, `off` | 3 |
| ShiftCalendar | `working`, `break`, `planned_stop`, `off` | 3, for `planned_stop` |

`STATES` of a follower still end with `off` (`CatalogError::NoOffState`). `Roles::states_of`
drops, by name, what a component cannot enter: `off` and `stopped` without a calendar,
`stopped` when neither its calendar has a loss stop nor its own `stops` a planned kind, `planned_stop` for a calendar without stops.
A type without `stopped` cannot follow a calendar with a loss stop: a load error.

### 6. Trace

| Tag | Message | Fields |
| --- | --- | --- |
| 29 | `StopBegins`, to a follower, priority 2 | none |
| 30 | `StopEnds`, to a follower, priority 2 | none |
| 31 | `PlannedStopEdge`, a note | entry u16, stop u16, begins u8 (0 or 1) |
| 32 | `PlannedStopName`, a note per stop at start, after the `ShiftName` notes | entry u16, stop u16, name |

A taken stop writes both edges, even under a break; one not taken, or left with no time,
writes nothing. At one instant: end notes, begin notes, then `CalendarState`. The decoder
refuses `planned_stop` without a shift, and `stopped` with units in cycle or a setup. To
find every stop of either kind, query `planned_stop_edge`. A model without planned stops
keeps every byte of its trace, ids and results.

### 7. Runtime invariants

A taken stop begins inside its window and after time zero, and ends by its shift's end. The
calendar's state and what it last told each follower are what §4 gives. What holds while
`off` holds while `stopped`.

### 8. KPIs per shift

The calendar's `state_shares` gain `planned_stop` after `break`; `working`, `break` and
`planned_stop` sum to one over a shift. OEE and setup share need no new rule, and there is
no new KPI.

### 9. `compare`

No new key: a plant's code maps to `off` or `stopped`, by how the stop counts. An `oee`
check's `assumes` names the stops that count as a loss, or "none".

### 10. The brick line, worked

In the full text; the model is `benchmarks/models/brick_line_calendar.yaml`.

### 11. Validation errors

ADR-0037 §11's, for each key above, each with its path and an example. Also refused: a name
twice in one entry; a window outside its shift; an unbounded `after`, or one longer than
the window; a constant `after` that puts the start at the shift's end.

### 12. Hashes, schema, `describe`, `render`

An absent key moves no hash. A written default stays written (N1): it changes the model and
system hashes, not the draws. `planned_stops` keeps its written order, so swapping two is
another model. A `--set` path has no list places (ADR-0038 §7): to change one stop, set the
calendar's whole `pattern`.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| Stops in the pattern | a key per group in `shifts:` (L2), a calendar-level list (L3), stops on a Machine (L4) | L2 can be added later; the owner asked for the calendar |
| A bounded start | any distribution, redrawn until it fits | the number of draws varies and an unlikely window could loop |
| One stop per entry with a chance | a Poisson count per shift | a changed rate would move every later draw |
| The state `stopped` | always `off` (D1) | the brick plant's availability would be about 5 points too high |
| | a rule in the KPI fold (D3) | availability could not be read from the resource's own shares |
| | `down` (D4) | cleaning would read as failure and mix into MTBF |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The six keys; one stop per entry and occurrence | a model format change; new keys are free |
| Start in the window, G1, cut at the shift's end, none at time zero | every result with planned stops |
| Bounded starts, uniform by default | relaxing is free; another default changes results |
| Streams by name, and when they are drawn | every such result and what-if |
| Written defaults and written order in the hash | every such hash and run id |
| `counts_as`, its default, downtime before loss | every OEE and state share of such a model |
| `stopped` and `planned_stop`: codes, order, when their rows appear | a new message format, every such result |
| `off` last, `states_of` by name | a breaking release for outside component types |
| Tags 29 to 32 | a new message format |

## Not now

All can be added without changing a model: stops per group of followers, breaks as a loss,
unbounded starts, a count per shift, a KPI per stop name. A stop by operating hours is
v0.5. Time off known only afterwards, a dated fact, is a separate thing.

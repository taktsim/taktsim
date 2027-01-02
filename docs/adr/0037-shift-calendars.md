# ADR-0037: Shift calendars

- Status: accepted (2026-12-06, PR #113), by review; condensed 2026-12-21
- Changed since by ADR-0041 (planned stops: §1, §2, §4 to §8, §10), ADR-0042 and ADR-0043
  (the rule over shifts, §10), ADR-0039 (planned time for OEE) and PR #121 and #123
  (details the code settled) and, from v0.3, ADR-0052 (§10, a shift the readings do not cover)
  and ADR-0056 (§8), ADR-0067 (§5, `repairs` and `failures` of `stops`), ADR-0068 (§5, the hours of people), ADR-0069 (§5, equipment), ADR-0076 (§9, `fill`), ADR-0074 (§2, §3, §7, exceptions on single dates); amended 2026-12-23 (PR #279): a cycle that ends as its station stops (§5);
  and 2026-12-24 (issue #282): what a station finishes at a shift's bound (§8);
  the text below is what holds now
- Full text, with every test and option weighed: `git show 33f4d47:docs/adr/0037-shift-calendars.md`

Code and other records cite the section numbers and the labels (R1, Z3, G1, L2, W1 to W4),
so they stay as they were.

## Context

A real line works in shifts, stops for breaks, closes on holidays, and is read per shift.
The owner asked for KPIs per shift in one run, so that a line left as it is overnight
starts the next shift where it stopped.

## Decision

### 1. Where a calendar is declared, and what it applies to

A calendar is a component of type `ShiftCalendar`, in no edge. The top-level `shifts:`
assigns it: `calendar`, `applies_to`, and `work`, `repairs`, `failures` where they act
(§5). `shifts` is part of the system hash. A type says whether it is a calendar
(`CALENDAR`) or can follow one (`FOLLOWS_CALENDAR`): Machine, Inspection and Source can,
Buffer and Sink cannot. A follower's `STATES` end with `off`, with `stopped` just before it
if it can be in a planned stop that counts as a loss. A component follows at most one
calendar. A calendar nobody follows is allowed: it only gives shifts to report by.
`validate` and `run` warn of it (`model.unused_calendar`), since a forgotten `shifts` entry
looks the same.

### 2. The calendar's form

- `pattern`: entries with `shift` (a name, which may repeat), `days`, `from`, `to`,
  optional `breaks` and `planned_stops` (ADR-0041). `holidays`: local dates.
- Times are quoted `"HH:MM"`, 00:00 to 23:59; `"24:00"` is refused. A `to` at or before
  `from` is the next day; equal times are refused.
- A shift belongs to the local date it starts on, and a holiday cancels the shifts that
  start on it. What else is different on one date is in the section `exceptions` (ADR-0074).
- Breaks lie strictly inside their shift and do not overlap. Shifts of one calendar may
  touch but not overlap. At most 65,535 entries.
- Normalized: days in week order, breaks in order, holidays sorted; `pattern` keeps its
  written order, since the position is the entry's number in the trace.

### 3. Local time

- **R1.** A model with a calendar needs `experiment.start`.
- **Z3.** The model lists each daylight-saving change in `experiment.offset_changes`, as
  the instant with its new offset. This is exact, needs no time-zone database, and a model
  never changes meaning when zone data are updated. The start's offset holds until the
  first change, also before `start`. Each change's skipped or repeated stretch of local
  time begins at or after the end of the previous one's, so local time never runs
  backwards. At most 1,000 entries; in the model hash, not the system hash.
- **G1.** A calendar time, of an exception too, in the skipped hour happens at the instant of the change, and one
  in the repeated hour at its first occurrence. A span this shrinks to nothing is dropped.
- Weekdays and dates are local.

### 4. The state `off`

`off` means the calendar says the resource is not working and no work under way is
finishing. It comes first in the state rule, before `down`, so planned time is never
counted as a failure. Every state may go to `off` and back. Its code is 6 for a Machine or
an Inspection and 2 for a Source. `stopped` (7 and 3) is a planned stop that counts as a
loss. The calendar has states of its own: `working`, `break`, `off`, and `planned_stop`
when it has such stops.

**L2.** `state_shares` has a row only for the states a component can enter, so a model
without a calendar keeps its result bytes.

### 5. While off, and work under way

- Outside working time a resource starts nothing, accepts and offers no part, and has no
  room for routing. Two moves still happen: a part already promised lands, and a part that
  needs no handshake (a return into a loop, scrap, rework) moves at once. A loop cannot
  deadlock because of that second rule.
- `work: pause` (W1) stops a cycle or changeover, which resumes with what remains.
  `work: finish` (W2) runs it to its end in overtime; the finished part then waits for
  working time if it needs an `Accept`. A changeover that people do goes on only while they are there
  (ADR-0068 §3). Restarting (W3) and starting nothing that cannot
  finish (W4) can be added.
- `repairs` and `failures` are each `pause` or `continue`. None of the three keys has a
  default: each is required where it acts and refused where it cannot. For a station with
  `stops`, `repairs` acts on every kind, `failures` on those that count `calendar_time`
  (ADR-0067 §2). An `Operator` has `work` alone: whether its people finish the task they are on
  (ADR-0068 §3). Of a cycle whose steps people do, a station finishes the step under way (ADR-0068 §8).
  A cycle keeps its equipment until it ends, also overnight (ADR-0069 §3).
- A clock on `pause` stands still exactly while the calendar holds the state `off` or `stopped`. A Source's
  interval always does. No other component's random draws move; only a random planned stop
  takes streams, its own.
- At one instant, calendar messages come after failures and repairs and before completions, at
  priority 2. So under `work: pause`, or at a breakdown, a cycle or changeover that ends at the
  very instant its station stops ends when the station is back. A cycle is done at that instant
  after all if its unit may leave without an `Accept`: an inspection that may end in scrap or
  rework, any cycle at a station with a way back into a loop, and a unit that a Split may take
  apart into nothing. Such a unit would otherwise stay for the whole stop, and what waits for it to
  be gone with it. If the unit does not leave after all, it is finished, and waits for the station
  like any other. (For a changeover a Line makes together, see ADR-0058 §3.)
- A run with a calendar always ends at its horizon, so `run.stalled` cannot fire. The
  invariants of §7 and `no_follower_sleeps_through_working_time` stand in for it.

### 6. Trace

The calendar writes a note at the start and at every boundary, and tells each follower, in
the order of `shifts` and `applies_to`. Tags 23 to 27 are `CalendarTick`, `OffBegins`,
`OffEnds`, `CalendarState` and `ShiftName`; ADR-0041 adds 29 to 32. A model without a
calendar keeps every byte of its trace, hashes, run ids and results
(`models_without_shifts_keep_their_bytes`).

### 7. Runtime invariants

- Outside working time a follower starts no unit, has no standing offer, sends no `Accept`,
  and takes in no part except a promised one or a return. While `off` or `stopped` it runs
  no cycle, changeover or interval.
- A calendar's state is the one its pattern and its exceptions give now, its next boundary is later, and each
  follower has been told the current state.
- Taken planned stops begin in their windows and end by their shift's end.

### 8. KPIs per shift

- The result gains `shifts`, present exactly when the model has a calendar: one entry per
  shift occurrence, with its number (from 0, counted from time zero), local date, window,
  `whole`, and every metric of the run, but those of orders (ADR-0056 §5), folded over that window.
- A window is half-open, `[from, to)`, but for what a station finishes; it includes breaks.
  `whole` is `false` when the run's window cuts it. A shift wholly inside the warm-up is not listed.
- What a station that follows the calendar **finishes** at a bound of a shift counts in the shift
  before it, in which it did the work, whether or not another starts then: cycles with their
  verdicts, decisions, units scrapped, and what a Split takes apart and makes. So does what it
  finishes at the very instant the next shift starts, after a gap: a cycle with no time left (§5),
  and also overtime that ends just then. For these, a window is `(from, to]`.
- A cycle counts whole where it ends. A station that starts one as its shift starts, is never
  without work, and whose cycle divides the shift performs at 100 % at most; one that carries a
  cycle over the start of a shift can perform above it.
- What **begins** at a bound counts in the shift that starts: a changeover, a Source's units, and
  what an Assembly makes and consumes. So does all that a Sink, a Buffer or a station on no
  calendar or another does. The last unit of a shift can so be delivered in the next, or in none.
- What a station finishes as the warm-up ends is in the run's metrics, and in no shift. So is a
  cycle with no time left that ends as the first listed shift starts, if the warm-up
  ended in the gap before it.
- Work outside every shift is in the run's metrics only.
- The shifts of one run are not independent, so no interval is ever formed from them.
  Intervals come from replications, shift by shift.
- A shift that a clock change drops has no number.
- At most 10,000 shifts per calendar in a run.

### 9. Experiments

Steady state with a fixed warm-up is allowed. `{detect: mser5}` is refused with a calendar,
because a line that stops every night does not settle in the sense that method needs. Every
run starts empty, or with the units that the model's `fill` states (ADR-0076).

### 10. `compare` with a calendar

- `states` may map a plant's codes to `off` or `stopped` for a component on a calendar.
- `periods: {calendar, shifts, except}` compares whole shifts. Rows outside them are unused
  (`outside_shifts`, or `before_start`, `after_end` and `excepted_period`).
- **The rule over shifts.** Each replication gives one value, its mean over the compared
  shifts, against the measured mean over the same shifts. A week of shifts is one
  realization, because each shift inherits the state of the one before. The interval is the
  prediction interval over replications. With two or more shifts, the plant's spread beyond
  the model's is added (ADR-0042, ADR-0043). One run of a
  model that draws has no spread and is not judged. A value the model holds constant is judged on
  the plant's spread over two or more shifts (ADR-0042 §4).
  *Amended by ADR-0052 §2, from v0.3:* a shift the file stops well before the end of has no
  measured value, so it is not among the compared shifts.
- `per_shift` shows each shift's values without judging them.
- `naive_offset: run` reads timestamps without an offset in the run's local time. One in the
  skipped hour is an error (`observations.missing_local_time`); one in the repeated hour is
  unused (`ambiguous_local_time`).
- The error rate is tested by `calendar_periods_keep_the_error_rate`: at most 39 of 500
  comparisons may fail, and at least 90 of 100 must find a wrong cycle time. Its seeds and
  limits are never changed to pass. Code that cites this record's "Tests" means that section of
  the full text.

### 11. Validation errors

Every rule above is checked at load, with a path and an example. New names:
`model.invalid_time`, `model.invalid_date`, `model.overlap`, `model.invalid_offset_change`,
`model.too_many_shifts`, `checks.unknown_calendar`, `observations.missing_local_time`. A
repeated day or date is reported at its list. Any refusal can be relaxed later without
changing a model that loads.

### 12. Hashes, schema, `render`

The model format stays `"1.0"`: absent keys are left out. `render` draws the calendar as a
hexagon and adds a `calendar:` line to each follower.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 a component and `shifts:` | a `calendars:` section, or a key on each resource | the model crate would learn days and breaks; no groups with different rules |
| §3 listed changes | zone names from a database | a large dependency, and a model's meaning would move with its data. The owner may still want names; they can expand into `offset_changes` |
| §3 a required `start` | a default start | it would assume a weekday |
| §4 `off` | counting it as `down`, or leaving it out of the shares | a loss that is none; shares that no longer sum to one |
| §8 a `shifts` block | rows by shift inside each metric | every reader of `metrics` would break |
| §10 one mean per run | each shift as an independent period | the stated 5 % would not hold |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `shifts:`, `ShiftCalendar` and their keys; a shift belongs to its start date | a format change |
| `offset_changes` and G1 | every result of a model with a calendar |
| `off` and its place, codes and transitions; what moves while off; the clocks; priority 2 | every trace and result with a calendar |
| Which cycles are done if they end as their station stops (§5) | the results of a model with such a tie |
| Which shift has what is finished at a bound (§8) | the shifts' numbers in a model with such a tie |
| Tags 23 to 27 | a new message format |
| The result's `shifts` block, half-open windows, no interval over one run's shifts | a result format change |
| `periods: {calendar, …}`, `per_shift`, the rule over shifts | a checks or comparison format change |
| The error names of §11, and the public Rust items | semver major |

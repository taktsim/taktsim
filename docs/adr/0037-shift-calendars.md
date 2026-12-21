# ADR-0037: Shift calendars

- Status: accepted (2026-12-06, PR #113), by review; its open points for M18 answered by
  ADR-0039; §10 amended by ADR-0042 (both spreads over shifts, the guards); §1, §2, §4,
  §5, §6, §7, §8 and §10 amended by ADR-0041 (planned stops at varying times); §10
  amended by ADR-0043 (a floor under the degrees of freedom); its open points amended by
  ADR-0050 (a start from a stated fill is placed in v0.4); §10 amended by ADR-0052 (a shift
  the readings do not cover)
- Date: 2026-12-06
- Blocks: M16; used by M18 (OEE's planned time, setup share's available time), M19 (the
  tutorial's line works in shifts), the reality check after M15c (a brick line that works
  one shift a day)
- Amends: spec §4 (`shifts:`, the ShiftCalendar and Machine rows, the start date, the
  state shares KPI); ADR-0017 answer 3 (zone names); ADR-0020 §8 (`SYSTEM_SECTIONS`), §10
  (optional keys); ADR-0022 §5, §6, §8, §9, §10; ADR-0023 §5 (`room`); ADR-0024 §3 (the
  result's `shifts`); ADR-0025 §1, §2; ADR-0026 §2 (MSER-5 with a calendar); ADR-0033 §1,
  §2, §5; ADR-0036 §3, §5, §7, §9, §13
- Spec: §2 principles 1 to 4 and 7, §4 (`shifts:`, ShiftCalendar, KPIs), §6 (output
  analysis), §11 (v0.2: B2, B7, B9); roadmap M16; ADR-0001, ADR-0013, ADR-0017, ADR-0018,
  ADR-0020, ADR-0021, ADR-0022, ADR-0023, ADR-0024, ADR-0025, ADR-0026, ADR-0027, ADR-0033,
  ADR-0035, ADR-0036

## Context

A v0.1 line works around the clock. A real one works in shifts, stops for breaks and
closes on holidays, and its numbers are read per shift. Two of the eight limits that
agents met with v0.1.0 (roadmap, "Eight limits of v0.1.0") are M16's: a break in a shift,
and a line left as it is overnight. The owner placed both here and added (2026-12-06):

- a run over several shifts reports its KPIs per shift, so the state one shift leaves to
  the next needs no trick: a line left as it is overnight starts the next shift where it
  stopped;
- a start from a stated fill, a snapshot of the line, is not in v0.2.

The roadmap asks this ADR for the calendar's form, the rules for work under way at a
shift's end and for the clocks that stand still while a resource is off, how state shares
tell planned time off from idle time, how `compare` lines measured days up with the
calendar, local time and daylight saving, and KPIs per shift. ADR-0036 §13 lists what it
settled and what it left here: the start date (`experiment.start`, RFC 3339 with its offset)
is settled; local time after the start, the repeated and the missing hour, whether `start`
becomes required with `shifts:`, the weekday, calendar periods in `compare`, and how the
values of shifts within one run are treated statistically are left to this ADR.

What exists and is built on:

- `experiment.start` (ADR-0036 §1): simulation time τ is the instant `start + τ`, and the
  canonical text keeps the written offset because a calendar reads local time. The pure
  time types (`Timestamp`, `UtcOffset`, the RFC 3339 parser and the Gregorian arithmetic)
  move to `taktsim_units::instant` with M15a's code (ADR-0036 §2).
- A type with `Ports::None` may be a component that is in no edge, "like a calendar or an
  operator" (ADR-0022 §3, `run.rs`); `render` draws it as a hexagon (ADR-0033 §5).
- A Machine already stops and resumes: a failure cancels each timer, keeps what remains and
  schedules it again at repair, in the order the cycles started (ADR-0022 §6). States are
  computed from what the machine holds, the first line that holds wins, and a note records
  each change (ADR-0022 §5, §9).
- The KPI fold has no factory word: a type names its `STATES`, the bridge maps names to
  positions (ADR-0025 §1). ADR-0035 §8 added outcomes the same way.
- The trace's message format is `taktsim-components/3` for all of v0.2: a milestone that
  needs new tags adds them to `/3` without another step (ADR-0035 §6).
- `compare` compares period by period, each period as an independent run that starts as the
  model starts (ADR-0036 §5); `ignore_codes` stands in for planned time off until M16.

**Who decides.** Everything here is an engineering decision (CLAUDE.md, "Roles"): keys,
states, trace tags, result fields, errors and the rules of local time. The feature is in
v0.2's scope by the owner's placement; it adds no dependency (§3 decides against a
time-zone database, which would have been the owner's call), needs no exception to a design
principle and changes no gate. So it is accepted by review. One point reverses an earlier
answer of the owner's (zone names, ADR-0017 answer 3), which the owner handed to this ADR;
"A note for the owner" at the end says so plainly, for the owner to overrule. The review is thorough: several one-way doors (a model section, a state name, trace
tags, a result block, rules of local time).

## The vocabulary

```yaml
format: "1.0"
model: {name: line-a}
experiment:
  type: terminating
  start: "2026-03-23T06:00:00+01:00"            # required with a calendar (§3)
  offset_changes: ["2026-03-29T03:00:00+02:00"]  # optional: summer time from this instant (§3)
  horizon: 14d
components:
  - id: two-shift
    type: ShiftCalendar
    pattern:
      - shift: early
        days: [mon, tue, wed, thu, fri]
        from: "06:00"
        to: "14:00"
        breaks: [{from: "09:00", to: "09:15"}, {from: "11:45", to: "12:15"}]
      - shift: late
        days: [mon, tue, wed, thu, fri]
        from: "14:00"
        to: "22:00"
        breaks: [{from: "18:00", to: "18:30"}]
    holidays: ["2026-04-03", "2026-04-06"]
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 40s}}
  - {id: cut, type: Machine, cycle_time: 42s, mtbf: {dist: exponential, mean: 6h}, mttr: 12min}
  - {id: buf1, type: Buffer, capacity: 20 parts}
  - {id: weld, type: Machine, cycle_time: 45s}
  - {id: sink, type: Sink}
flow:
  - [source, cut, buf1, weld, sink]
shifts:
  - calendar: two-shift
    applies_to: [cut, weld]
    work: pause          # a cycle or changeover under way when working time ends (§5)
    repairs: pause       # a repair while off
    failures: pause      # the up-time clock (mtbf) while off
```

The dates are real: 2026-03-23 is a Monday, Europe's summer time starts on Sunday
2026-03-29 at 01:00 UTC, and Good Friday and Easter Monday 2026 are 3 and 6 April. The
Source here is on no calendar: at night it makes its next part and holds it until `cut`
takes it in the morning (ADR-0022 §7, S2); with a Buffer between them the night's parts
would wait there instead.

## Decisions

### 1. Where a calendar is declared, and what it applies to

| | K1. A `ShiftCalendar` component; `shifts:` assigns it (spec §4) | K2. A top-level `calendars:` section; `shifts:` assigns | K3. A `ShiftCalendar` component; a `calendar:` key on each resource | K4. The pattern written inline in each `shifts:` entry |
| --- | --- | --- | --- | --- |
| Matches spec §4 (the `shifts:` example, the ShiftCalendar row, `simcode-components`) | yes | the section is new | no `shifts:` | no named calendar |
| One calendar, several groups with different rules for work under way | yes: one entry per group | yes | the rules on each resource | the pattern repeated |
| The calendar's words live in the component package (principle 7) | yes: its keys are the type's | no: `taktsim-model` learns days and breaks | yes | no |
| In the system hash with no list to change | the calendar yes; `shifts` joins `SYSTEM_SECTIONS` | both join | yes | `shifts` joins |
| A calendar for reporting only, stopping nothing (§8) | yes: name it in no entry | yes | yes | no |
| Change to `taktsim-model` | a small section of references and three words, as `control` (ADR-0023 §2) | a section with time types | none | a section with time types |

**K1.** The calendar is a component entry of type `ShiftCalendar`: `Ports::None`, so it is
in no edge, it draws nothing, holds no item, and its parameters are its type's, decoded in
`taktsim-components` (§2). It is in `components`, so the system hash covers it. The
assignment is spec §4's top-level `shifts:`, a list of entries:

| Key | Required | Meaning |
| --- | --- | --- |
| `calendar` | yes | the id of a component whose type is a calendar |
| `applies_to` | yes | at least one id, each of a type that can follow a calendar |
| `work` | where it acts (§5) | `pause` or `finish`: a cycle or changeover under way when working time ends |
| `repairs` | where it acts (§5) | `pause` or `continue`: a repair while off |
| `failures` | where it acts (§5) | `pause` or `continue`: the up-time clock while off |

`shifts` is decoded in `taktsim-model` as `control` is (ADR-0023 §2, V1): ids as
references, the three words as typed enums, honoured only where the catalog says so
(`Catalog::with_shifts`, which `Flow` declares through its `Domain`); elsewhere `shifts`
is an unknown key at its path and `model_schema` leaves it out. The model crate learns no
day, time or break. Entries and `applies_to` keep their written order in the normalized
form, since that order is the order of the calendar's messages (§6). A shift calendar
changes what a line produces, as a dispatching rule does, so `SYSTEM_SECTIONS` gains
`shifts`, left out when absent, and no existing system hash moves.

**Which types.** A type says it, not its name (as `STATION` does, ADR-0022 §5):

| Facet | Default | Meaning | `Flow` |
| --- | --- | --- | --- |
| `ComponentType::CALENDAR: bool` | `false` | it is a calendar: `shifts[i].calendar` may name it, and it answers when working time begins and ends | ShiftCalendar |
| `ComponentType::FOLLOWS_CALENDAR: bool` | `false` | it can be off: `applies_to` may name it; its `STATES` end with `off`; it answers `OffBegins` and `OffEnds` (§6) | Machine, Inspection, Source |

A type that declares `FOLLOWS_CALENDAR` without `off` as the last of its `STATES` is
refused when it registers (`CatalogError`), so §4's rows cannot go wrong.

*Amended by ADR-0041 §5:* the rule and the check stay: `off` is last. A follower may also
name `stopped`, just before `off`, entered during a planned stop that counts as a loss,
and it then answers `StopBegins` and `StopEnds`. A type without `stopped` cannot follow a
calendar with such a stop (refused at load). `states_of` drops `off`, `stopped` and the
calendar's `planned_stop` by name, where the component cannot enter them.

- **Machine and Inspection** do work, so they follow a calendar; an Inspection can fail
  like a Machine (ADR-0035), so all three keys can act on it.
- **Source, too.** A Source on a calendar models supply that comes only in working time; a
  Source on none models demand or supply that does not stop at night, whose parts then wait
  at the Source or in a Buffer. Both are real, and the model says which by naming the
  Source or not. A Source has no cycle, setup or failure, so none of the three keys acts on
  it; its interval stands still while off (§5).
- **Buffer and Sink** do no work and have no clock: a Buffer's fill only changes when a
  neighbour moves a part. Naming one is an error whose fix names the types that can follow
  a calendar.
- A component follows at most one calendar: one id in two entries, or twice in one, is an
  error at the second.
- A calendar named by no entry is allowed: it stops nothing and still gives its shifts to
  the result (§8) and to `compare` (§10), which is how a line that works around the clock
  is read per shift.

### 2. The calendar's form: pattern, breaks, holidays

```yaml
- id: two-shift
  type: ShiftCalendar
  pattern:                                   # required, at least one entry
    - shift: early                           # a name, component-id form; may repeat
      days: [mon, tue, wed, thu, fri]        # required, the days the shift starts on
      from: "06:00"                          # required, local time of day
      to: "14:00"                            # required; at or before `from`: the next day
      breaks: [{from: "09:00", to: "09:15"}] # optional
  holidays: ["2026-04-03"]                   # optional: local dates
```

Rules, each checked at load with its path:

- **Times of day** are quoted `"HH:MM"`, 00:00 to 23:59. Midnight at a shift's end is
  `to: "00:00"`, which the next rule reads as the next day; `"24:00"` is refused with that
  fix, so a calendar has one text and one hash. Unquoted, YAML 1.1 reads `06:00` as a number, and ADR-0020 §3
  already refuses such a plain scalar with the fix to quote it. Seconds are not taken:
  "when in doubt, reject"; allowing `"HH:MM:SS"` later breaks no model.
- **A shift belongs to the local date it starts on.** `days` lists those days (`mon` to
  `sun`, each once); a `to` at or before `from` ends on the next day, so `{from: "22:00",
  to: "06:00"}` is a night shift. `from` equal to `to` is refused, `{from: "00:00", to:
  "00:00"}` included: zero or 24 hours would be a guess, and a day-long shift is written as
  two (`00:00` to `12:00`, `12:00` to `00:00`).
- **Breaks** lie inside their shift. A break's `from` is the first time of day it names at
  or after the shift's start, its `to` the first after its `from`, so a night shift's break
  at `"02:00"` is the next morning's. A break starts after the shift starts and ends before
  it ends (a break at either end is a shorter shift), and breaks of one shift do not
  overlap.
- **Shifts of one calendar do not overlap**, checked on the week: each entry's spans for
  each of its days, laid on the seven days from Monday 00:00 with Sunday's night running
  into Monday, may touch but not overlap. Touching shifts (`14:00` ends one, `14:00`
  starts the next) make one stretch of working time, with no time off between them. The
  rules of local time (§3) never make shifts overlap, since they never put two local times
  in the other order.
- **A name may label several entries**, such as an early shift that is shorter on
  Saturday: `{shift: early, days: [sat], from: "06:00", to: "12:00"}` beside the weekday
  one. `compare` and the result group by name (§8, §10).
- **Holidays** are quoted local dates, `"YYYY-MM-DD"`, each once, real dates (no
  `2026-02-30`). A holiday cancels every shift that starts on it: a Thursday night shift
  runs into Good Friday morning in full. A holiday outside the run is allowed, so one
  calendar serves several runs.
- At most 65,535 entries (the shift's number travels as a `u16`, §6); names at most 255
  bytes, so a note always fits a record.

**Normalized form.** `days` in week order, Monday first; `breaks` in the order they occur
in their shift; `holidays` sorted; times as `"HH:MM"`. `pattern` keeps its written order,
since the entry's position is its number in the trace. An absent `breaks` or `holidays` is
left out (ADR-0020 §7).

**Not now, each additive later:** an extra working day on one date (a Saturday shift in
one week), holidays that repeat every year, breaks that float, a calendar built from
another. A different Saturday is already a second entry.

*Amended by ADR-0041 §1, §2:* a pattern entry may list `planned_stops` beside `breaks`: each
a named stop that begins in a `window` of its shift, `after` its start a time drawn from a bounded
distribution, lasts a drawn `duration`, happens with a `chance`, and `counts_as`
`planned_downtime` or `loss`. That covers breaks that float.

### 3. Local time: the start, daylight saving, the weekday

**`start` is required with a calendar.**

| | R1. Refuse a model with a calendar and no `start` | R2. Read a calendar from a relative start, "day 1, 00:00, a Monday" | R3. Default `start` to some fixed Monday |
| --- | --- | --- | --- |
| The model says when its shifts are (principle 2) | yes | it assumes a weekday and a time | it assumes a date |
| `compare` can line the run up with data | yes | no | by luck |
| Breaks a model that loads today | no: no model has a calendar | no | no |

**R1.** A model with a component whose type is a calendar and no `experiment.start` is
`model.missing_field` at `experiment.start`, with the reason and the example
`start: "2026-03-02T06:00:00+01:00"`. Making it optional later breaks no model.

**Local time after the start.** A calendar is in a plant's wall-clock time, which in most
of Europe and North America jumps by an hour twice a year.

| | Z1. The start's offset for the whole run | Z2. A zone by name, `Europe/Berlin`, from a time-zone database | Z3. The model lists each change of offset | Z4. Built-in rules by name (`eu`, `us`), no database |
| --- | --- | --- | --- | --- |
| Shifts right after a change | an hour off | right | right | right where the rule applies |
| New dependency | none | a zone database (`jiff` with its bundled data, or `chrono-tz` with `chrono` and `phf`): a large addition to the bill of materials, the owner's call | none | none |
| A model's meaning stays fixed across releases (principle 3) | yes | no: zone data change with each release of the database, so the same model and version pin moves | yes | until a rule changes (the EU has debated ending summer time) |
| Self-contained model (principle 1) | yes | the rules live outside the file | yes | partly |
| Works for every place and year | no | yes | yes | no |
| Cost to the modeller | nothing, and wrong across a change | a name | one line per change in the run, from any public table | a word |

**Z3.** `experiment.offset_changes`, optional, a list of RFC 3339 date-times, each read by
ADR-0036 §1's parser: each entry is the instant from which local time has the offset it is
written with. `"2026-03-29T03:00:00+02:00"` is 01:00 UTC, and from then on local time is
UTC+02:00. Rules: each instant after `start`, in strictly increasing order, each with an
offset other than the one before it, `-00:00` refused as for `start`; at most 1,000
entries. An entry after the run's end is allowed and has no effect, so `run --horizon`
never makes a model invalid through it.

**Local time never runs backwards across two changes.** Each change skips or repeats a
stretch of local time: from the local time just before it (the old offset) to the one just
after (the new offset), in either order. Each change's stretch must begin at or after the
end of the previous change's stretch; with `start` there is no stretch before the first. So
local time read across the whole run is in the order of the instants, as G1 needs (below).
Every real schedule passes: changes are months apart and of an hour, and even Samoa's
skipped day at the end of 2011 is one change of 24 hours. Refused: `start` at `+01:00`, then
`"2026-03-29T03:00:00+02:00"` (skips 02:00 to 03:00) and `"2026-03-29T01:30:00+00:00"`
(repeats 01:30 to 03:30, which begins before 03:00), where local 03:15 would come at 01:15
UTC and local 02:30 again at 02:30 UTC. A rule of "24 hours apart" was considered: simpler to
say, but it is not enough for changes of more than 24 hours and refuses nothing real that
this rule admits. Canonical text as `start`'s; in the model hash,
not the system hash (it sits in `experiment`, ADR-0020 §8), so the same calendar placed in
another year or country is the same system. Without `start` it is
`model.missing_field` at `experiment.start`. Absent, it is left out, and local time is the
start's offset for the whole run, which is Z1 for a run that crosses no change. The
start's offset also holds before `start`: a shift already running at time zero (a night
shift begun the evening before) is placed with it, and so is G1's first occurrence of a
time read before the first change.

Why not a database now: Z3 is exact, adds nothing to the build, and keeps a model's meaning
in its own text. A zone by name is a convenience over it: a later `zone:` key that the
loader expands into exactly these entries would leave every hash of a model written with
the list unchanged, so adding Z2 then breaks nothing. ADR-0017's answer 3 ("IANA time zones
come in v0.2, together with OPC UA and MQTT") was tied to the network adapters, which left
v0.2, and ADR-0036 §13 gave the question to this ADR; zone names come with the adapters
that need them, on the owner's word for the dependency.

**The weekday and the date are local.** A calendar reads the local date of an instant,
with the offset in force at that instant, and the Gregorian calendar (proleptic, as
ADR-0017's arithmetic already is). `2026-03-01T23:30:00-07:00` is a Sunday for a calendar,
though it is a Monday in UTC (ADR-0036 §13's example).

**The missing and the repeated hour.** A calendar is a plan and needs a rule for every time
it names; data are readings and are treated apart (§10).

| | G1. A skipped time happens at the instant of the change; a repeated one at its first occurrence | G2. RFC 5545 and Temporal's `compatible`: a skipped time is read with the offset before the change; a repeated one at its first | G3. Refuse a calendar whose times fall in a change |
| --- | --- | --- | --- |
| Keeps the order of times (no break leaves its shift, no shifts overlap) | yes: local to instant never goes backwards | no: in spring, 02:30 lands at 03:30 summer time, after 03:00 | yes |
| Works for every calendar | yes | yes | no: a night shift ending at 02:30 is refused on one day a year |

**G1.** In spring (the clock goes from 02:00 to 03:00), a time between them happens at the
change: a break from 02:15 to 02:45 vanishes that night, and a boundary at 02:30 falls at
01:00 UTC. In autumn (03:00 back to 02:00), a time between 02:00 and 03:00 happens the first
time the clock shows it. Real durations follow: on 2026-03-28/29 a night shift from 22:00 to
06:00 lasts 7 hours; on 2026-10-24/25, 9 hours. **A span the change shrinks to nothing is
dropped:** a shift whose whole span falls in the skipped hour does not occur, gets no number
(§8) and writes no note; a break in it writes none. A break that G1 moves onto its shift's
start or end stays a break up to there, so the shift starts in its break or ends in it. With the vocabulary's model, Tuesday 31 March's early shift starts at
04:00 UTC, simulation time 7d 23h, where a fixed offset would put it at 8d.

**Where the code lives.** `taktsim_units::instant` gains `Date`, `Weekday`, `TimeOfDay`
and `LocalTime` (the start's offset with its changes, which maps an instant to its local
date and time and a local date and time to an instant by G1): pure, no I/O, no platform
call, beside the types ADR-0036 §2 moves there. They are new public items of a published
crate, so no break. The calendar's expansion into instants is `ShiftCalendar`'s, in
`taktsim-components`.

### 4. Planned time off: the state `off`

| | O1. A state `off` in each type that can follow a calendar | O2. Show it as `down` | O3. Leave planned time out of the shares (shares over working time only) |
| --- | --- | --- | --- |
| State shares tell planned time off from idle and from failures (roadmap) | yes | no: OEE's availability would count it as a loss | yes, by leaving it out |
| Shares still sum to one over the window (ADR-0022 §5, ADR-0025 §2) | yes | yes | no: a second denominator |
| The same window for every KPI of a run | yes | yes | no |

**O1.** The state is **`off`: the calendar says the resource is not working (a break,
the time between shifts, a holiday), and no work under way is finishing** (§5). It comes
first in the state rule, before `down`:

| State | When |
| --- | --- |
| `off` | outside working time, and no cycle or changeover is finishing under `work: finish` |
| `down`, `setup`, `busy`, `blocked`, `idle` / `starved` | as ADR-0022 §5, in that order |

So planned time is never counted as a failure: a machine that fails at 21:50 and is still
broken at 22:00 is `off` from 22:00, not `down`. During overtime under `work: finish` the
state is the one the work gives (`busy`, `setup`, or `down` if it fails then), because the
resource is working, though outside its calendar.

| Type | `STATES`, in row order | Note code of `off` |
| --- | --- | --- |
| Machine | `idle`, `busy`, `blocked`, `starved`, `down`, `setup`, `off` | 6 in `MachineState` (tag 9) |
| Inspection | `idle`, `busy`, `blocked`, `starved`, `down`, `off` | 6 in `MachineState`, as a Machine's |
| Source | `waiting`, `blocked`, `off` | 2 in `SourceState` (tag 10) |
| ShiftCalendar | `working`, `break`, `off` | its own note (§6) |

The calendar's own states split planned time off into breaks and the rest, which M18 needs
(open points): `state_shares(two-shift)` is the planned time of the week, read by hand.

*Amended by ADR-0041 §4, §5:* a calendar with planned stops has a fourth state,
`planned_stop` (a break wins over it). Its followers are `off` during a stop that counts as
planned downtime, and in a new state, `stopped`, during one that counts as a loss: code 7
in `MachineState`, 3 in `SourceState`, listed just before `off` and only for a follower
whose calendar has such a stop. Rule L2 drops names by what the component can enter, not
only the last one (ADR-0041 §5).

**Transitions** (ADR-0022 §5's table): every state may go to `off`, and `off` may go to
every other state, since what the resource holds when working time begins decides which
(a paused cycle makes it `busy`, a finished part `blocked`, a repair not yet done `down`).
A resource may start `off` at time zero. `off` never goes to `off`. The table stays one
function with an exhaustive match.

**Rows only where a calendar is.**

| | L1. `off` in every Machine's `state_shares`, 0 when on no calendar | L2. The `off` row only for a component on a calendar |
| --- | --- | --- |
| A model without `shifts:` keeps its result bytes | no: every result with a Machine gains a row | yes |
| ADR-0025 §2's "always all", so a reader finds every row it may look for | yes | per component: every state it can enter |
| Fold change | none | `PlaceSpec::states` counts the names the component can enter |

**L2.** A type that follows a calendar names `off` last, so a component on no calendar
lists its type's `STATES` without the last name, and `PlaceSpec::states` (ADR-0025 §1) is
that count. A note stating `off` for such a component is a position past the count, which
the fold refuses as it refuses an undeclared state (exit 2, `run.kpi_undeclared_state`).
ADR-0025 §2's rule becomes "one per name its component can enter: its type's `STATES`,
without `off` when it is on no calendar, always all of those".

`state_shares` accepts ShiftCalendar; `utilization` and `wip` do not (a calendar holds
nothing). In `trace query` (ADR-0033 §2), `state == 'off'` finds every resource's time off
and the calendar's own, `state == 'break'` the calendar's breaks.

### 5. What a resource does while off, and what happens to work under way

**Moving parts.** Outside working time, whether `off` or in overtime under `work: finish`,
a resource accepts no new part, offers none and states no room. At `OffBegins` it withdraws
a standing offer (`Withdraw`), and an `Accept` that crosses it is answered with `Decline`,
as when it has nothing to give. It starts nothing new; in overtime it only runs the work
already under way. Promises already made are kept: a part it has accepted lands and waits.
**A part that moves without a handshake moves at once, outside working time as inside
it.** A part returning on a loop lands in an off resource's return lane and waits there
for working time; a part a Machine finishes in overtime whose route goes back into a loop
leaves at once; a part an Inspection scraps or sends to rework in overtime leaves as its
inspection ends (`leave_at_once`: disposed, or returned with no offer). The resource it
leaves passes through `blocked` for zero time, as now. Only a part that
needs an `Accept` waits for working time. Why: a return never waits (ADR-0023 §8), and the
argument that a loop cannot deadlock rests on it; the return lane already holds parts at a
resource that starts nothing for a while, a down one; and scrap and rework need no
neighbour's consent. A routing rule sees an off target as having no room, as a down one
(ADR-0023 §5). When working time begins it settles again, as after a repair.
The protocol of ADR-0022 §4 gains no message for this; its argument that nothing deadlocks
holds, since a resource off for a while is like one that takes no part for a while.

**Work under way when working time ends** (a shift's end, a break, a holiday's first
instant): the roadmap asks that the model declare it.

| | W1. `pause`: it stops, keeps what remains, and resumes when working time begins | W2. `finish`: it runs to its end outside working time; nothing new starts | W3. Restart: the work done is lost, the unit waits for the next shift | W4. Start nothing that cannot finish before the end |
| --- | --- | --- | --- | --- |
| "A line left as it is overnight starts the next shift where it stopped" | exactly | after the overtime | the unit stays, its work does not | yes |
| Same mechanism as a failure (ADR-0022 §6) | yes | no pause at all | a new draw | no |
| Typical process | a press, a manual station | a furnace batch, a curing step, a welder who finishes the seam | a step that spoils when stopped | an operator who does not start a long job at 21:55 |
| Cost | none | overtime is outside the calendar | a rule for the draw | a lookahead on the drawn time, and a rule for the gap it leaves |

**`work: pause | finish`.** W3 and W4 are each a new value later, which breaks no model.
`work` covers cycles and changeovers together: an operator who stops in the middle of a
changeover also stops in the middle of a cycle. With `finish`, every cycle and changeover
under way runs on (each of several units at capacity above one); none starts; the resource
goes `off` when the last ends, unless working time has begun again, in which case it simply
goes on. **A part finished in overtime that needs an `Accept` stays in the resource until
working time begins**, with the parts that were finished before the end: the resource is
`busy` while other work runs, `off` once the last ends, and offers them all when working
time begins. Why this and not "offered until it leaves": one rule moves parts outside
working time for both values of `work` (none moves, beyond promises already made and moves
without a handshake), so `work` only decides what the clock of the work does; a furnace batch finished at 22:20 is unloaded by the morning shift; and the
other rule would keep a resource out of `off` until a neighbour took the part, all night
when the neighbour is off too, so its `off` share would depend on its neighbour.

**A repair under way, and the up-time clock** (ADR-0022 §6: up time counts all time the
machine is up, whatever it does):

| Key | `pause` | `continue` |
| --- | --- | --- |
| `repairs` | a repair stands still while off, as a crew that works the same shifts | a repair runs on through the night; the machine may be repaired while off and is `off` until working time begins |
| `failures` | the up-time clock stands still while off: MTBF is a time of planned operation, as a plant measures it | it runs while off: the machine wears whether it works or not; a failure at night shows when working time begins (`down`, with its repair paused or done) |

**No default: each key is required where it acts, refused where it cannot.** `work` is
required when `applies_to` names a station (a type with `STATION`), `repairs` and
`failures` when it names a component with `mtbf`; each is refused when nothing it names has
what it acts on, as ADR-0035 refuses `retest` without rework. This is ADR-0020 §10's "when
in doubt, a field is required", and the roadmap's "declared in the model, not assumed".
Should a default be added later, which breaks no model, it would be `pause` for all three:
the owner's line left as it is overnight.

**Which clocks stand still, exactly:** a clock whose key says `pause` stands still exactly
while the resource's state is `off`. During overtime under `finish` the state is not `off`,
so every clock runs. A Source on a calendar has one clock, its interval, which stands still
while off with no key to choose: putting a Source on a calendar is that choice. Its held
parts stay held, and on demand it creates nothing while off. A paused timer keeps its
remaining time and resumes in the order its cycle started, as at a repair; a cycle or
changeover runs only while the resource is neither down nor `off`. So **no draw moves**: a
calendar takes no stream, every stream is drawn at the same moments of the resource's own
history, and a model that draws nothing still draws nothing.

*Amended by ADR-0041 §3, §4:* a calendar with a random planned stop takes its own streams,
`planned_stop/<name>/{chance,after,duration}`, drawn at each shift occurrence's start; no
other component's draw moves. In `stopped` a resource does what it does in `off`, and a
clock whose key says `pause` stands still while the state is `off` or `stopped`.

**The same instant.** The calendar's messages (§6) come after `Failure` and `Repaired` and
before completions:

| Priority | Messages |
| --- | --- |
| 0, 1 | `Failure`, `Repaired` (as ADR-0022 §8) |
| **2** | **`CalendarTick`, `OffBegins`, `OffEnds`** |
| 3 to 9 | the rest, each one higher than in ADR-0022 §8, in the same order |

Why before completions: a cycle that ends exactly when working time ends then pauses with
nothing left and finishes at once when working time begins, as a failure at a cycle's end
does (ADR-0022 §6); under `finish` it ends at that instant, and no new cycle starts at the
end of a shift, which an order after completions would allow (the machine would start the
next unit in the same event and then run it into the night). At the start of working time,
the resource is on before any part lands at that instant. Raising the other priorities by
one keeps their order, and a priority is not written in any record (ADR-0021: an event
record holds its sequence number, target, sender, item and message), so no trace of a model
without a calendar changes.

**At time zero** a resource learns from its calendar at build whether it starts `off`, so
its first note is right; a Source that starts off draws its first interval at once and
holds it paused. **At the end**, a calendar always has a next boundary, so a run with one
always ends at its horizon (`stop_reason: horizon`), never `drained`. For the same reason
core never reports `Idle` for such a run, so **`run.stalled` (ADR-0024 §3) cannot fire with
a calendar**: a lost wake-up that leaves parts sitting would run on to the horizon and read
as complete. That is accepted, with no second stall rule, because the stall rule is a detector
of broken components, not a finding about a model (ADR-0024 §3: "a stall is a failure in M7,
not a finding"), and that detection stays: the invariants checked after every event catch a
lost wake-up where it happens (a free place beside a waiting offer, a finished part with no
offer, both outside time off; §7), and a property test, `no_follower_sleeps_through_working_time`,
requires on generated models with calendars that no follower holds a part that could move at
the end of an instant in working time. A stall rule of its own (say, no event but the
calendar's for a whole week with parts inside) is not taken: it would need a length, and the
invariants already cover what it would find. v0.2's stalls that belong to the model (an
Assembly waiting on an empty Store, ADR-0024 §3) are not in this ADR.

### 6. Trace

The calendar is a component (§1), so its boundaries are its own events: it keeps one timer,
for its next boundary, and at each it writes a note and sends `OffBegins` or `OffEnds` to
each component that follows it, in the order of `shifts` and then `applies_to`. A property
test can then read from the trace alone whether each resource was off exactly when its
calendar was (B7). Each resource computing the boundaries itself would save a few events
but keep the calendar's own state out of the trace.

New tags, added to `taktsim-components/3` (ADR-0035 §6), numbered from the next free one
when this lands (23 if no other track took it) and fixed when v0.2 ships:

| Tag | Message | Kind | Priority | Fields | `message_name` |
| --- | --- | --- | --- | --- | --- |
| 23 | `CalendarTick` | timer, to itself | 2 | none | `calendar_tick` |
| 24 | `OffBegins` | message, calendar → resource | 2 | none | `off_begins` |
| 25 | `OffEnds` | message, calendar → resource | 2 | none | `off_ends` |
| 26 | `CalendarState` | note | never delivered | state u8 (0 working, 1 break, 2 off), has shift u8, shift u16 (its entry in `pattern`, 0 if none), period u32 (its number in the run, §8; 0 if none) | `calendar_state` |
| 27 | `ShiftName` | note, one per entry at start | never delivered | entry u16, name text | `shift_name` |

`MachineState` (tag 9) gains state code 6, `off`, with units in cycle 0 and no setup
variant; `SourceState` (tag 10) gains code 2, `off`, with its held count. The decoder
refuses what disagrees: a calendar state outside 0 to 2; a flag other than 0 or 1;
`working` or `break` without a shift, `off` with one (time off between shifts belongs to no
shift; a break belongs to its shift); shift or period other than 0 without a shift; a
`MachineState` of `off` with units in cycle other than 0 or with a setup variant. A
calendar writes a note at start and at every boundary, also when two shifts touch and only
the period changes. `OffBegins` and `OffEnds` alternate for each resource, and a resource
never receives them from a calendar it does not follow; property tests read both from the
trace.

*Amended by ADR-0041 §4, §6:* tags 29 to 32 are `StopBegins`, `StopEnds` (priority 2),
`PlannedStopEdge` and `PlannedStopName`; `CalendarState` gains code 3, `planned_stop`, with
a shift; `MachineState` code 7 and `SourceState` code 3, `stopped`. With a stop that counts
as a loss, `OffBegins` and `OffEnds` no longer simply alternate: each message moves a
follower between `working`, `off` and `stopped` as ADR-0041 §4's table says.

**What changes for a model without `shifts:` and without a calendar: nothing.**

| What | Changes | Why |
| --- | --- | --- |
| Records, stream hash, golden snapshot lines, trace header | no | no new tag appears; codes 0 to 5 and 0 to 1 keep their meaning; the message format stays `/3` |
| Order of events | no | priorities keep their order (§5) |
| Canonical text, model hash, system hash | no | `shifts` and `offset_changes` are left out when absent |
| Run ids, experiment ids | no | the run id hashes the model hash, the formats and the versions (ADR-0024 §6), none of which moves |
| Result documents | no | no `shifts` block (§8); no `off` row (§4, L2) |

`models_without_shifts_keep_their_bytes` pins all five rows over every golden case and
reference model.

### 7. Runtime invariants

Added to ADR-0022 §10 (on own state, first violation returned):

| Component | Invariants |
| --- | --- |
| Machine, Inspection, on a calendar | outside working time (`off` or in overtime), no unit has started since working time ended, it has no standing offer of its own and has sent no `Accept` since, and no part has entered it since but by an `Accept` sent before or a return; while `off`, no cycle or changeover timer runs; a free place and a waiting offer, or a finished part and no offer, may coexist only while down or outside working time (ADR-0022's rules, widened) |
| Source, on a calendar | while `off`, its interval does not run and `created` has not moved since working time ended |
| ShiftCalendar | its state is the one its expansion gives at the current time; its next boundary is after now; it has told each follower the state it is in |

Across components, read from the trace by property tests (§Tests): each follower's `off`
intervals and its calendar's.

*Amended by ADR-0041 §7:* a calendar's taken stops begin in their windows and end by their
shift's end, its state is `planned_stop` exactly when in no break and in a taken stop, and
what holds for a follower while `off` holds while `stopped`. Across components, a
follower's `off` and `stopped` intervals together are its calendar's.

### 8. KPIs per shift: the result

**A shift in a run** is one occurrence of one `pattern` entry: `early` on Monday 23 March.
Its window is from its start to its end, breaks inside included, as instants turned into
simulation time by §3. Shifts are numbered in the run, per calendar, from 0 in time order,
counting every shift whose window meets the run's, from time zero to the horizon, so a
shift's number does not depend on the warm-up. A shift that the clock change drops (§3) has
no number.

*Slip settled by the code in PR #121:* a window is half-open, `[from, to)`, in the
expansion, the fold and the counters alike: a fact at a shift's end belongs to the window
that starts there, so a part delivered at 14:00 is the late shift's, not the early one's,
and two shifts that touch share no instant. A window the run's end cuts is folded up to the
end, as the run's own window is.

| | P1. Rows labelled by shift inside each metric | P2. The same metric repeated with other `over` windows | P3. A `shifts` block beside `metrics`, each shift with its own metrics |
| --- | --- | --- | --- |
| Whole-run metrics keep their bytes | no: every metric gains rows | no: a name is no longer one metric | yes |
| A reader of `metrics` keyed by name | breaks | breaks | unaffected |
| Each shift's metrics read like a run's | no | yes | yes |
| Model without a calendar | rows unchanged | unchanged | no key at all |

**P3.** The result document (`taktsim-result/1`, ADR-0024 §3) gains `shifts`, present
exactly when the model has a calendar, empty if no shift meets the run:

```json
"shifts": [
  {
    "calendar": "two-shift",
    "shift": "early",
    "number": 0,
    "date": "2026-03-23",
    "from": "2026-03-23T06:00:00+01:00",
    "to": "2026-03-23T14:00:00+01:00",
    "over": { "from": "0s", "to": "8h" },
    "whole": true,
    "metrics": [ { "name": "throughput(sink)", "over": { "from": "0s", "to": "8h" }, "unit": "items/s", "values": [ … ] } ],
    "unreported": []
  }
]
```

| Field | Rule |
| --- | --- |
| `calendar`, `shift`, `number` | the calendar's id, the entry's name, the shift's number in the run for that calendar |
| `date` | the local date the shift starts on (§2, §3) |
| `from`, `to` | the shift's start and end as RFC 3339, with the local offset in force at each, in ADR-0036 §1's canonical text |
| `over` | the window in simulation time, clipped to the run's metric window |
| `whole` | `false` when the run's window cut the shift: a run that starts or ends inside it, or a warm-up that ends inside it. `over` then says which part was folded. A shift wholly inside the warm-up is not listed (its window meets no metric window), so the first listed number may be above 0 |
| `metrics` | every metric of the run's `metrics`, with the same names, units, labels and accuracy rules, folded over this window; a reading `{at}` is at the window's end. `observables` is left out (it belongs to the declaration, at the top) |
| `unreported` | each declared observable undefined in this window (a lead time in a shift that delivered nothing), with `reason: undefined`, as ADR-0025 §2 does for the run |

Entries are sorted by calendar, in model order, then by number. Every calendar gives its
shifts, whether `shifts:` names it or not (§1). Work after a shift's end (overtime under
`finish`, or a resource on no calendar working at night) belongs to no shift: it is in the
run's metrics only. So the identities hold that make hand checks possible: the shifts'
`delivered` and the deliveries outside every shift add up to the run's `delivered`, and a
calendar's `working` and `break` shares of a shift sum to one. (*Amended by ADR-0041 §8:*
`working`, `break` and `planned_stop`, for a calendar with planned stops.)

**Limit.** At most 10,000 shifts per calendar meet the run (nine years of three shifts a
day). More is refused at load, `model.too_many_shifts` at `experiment.horizon`, with the
count and the longest horizon that fits as the example; `run --horizon` is checked the same
way, and refused at the flag (as ADR-0026 §2 does). It bounds the result's size on every PC;
raising it later breaks no model.

**Accuracy.** A shift's value across the replications of an experiment has its own
interval, as any row (ADR-0024 §4): replications are independent, so the k-th shift of
each run is an independent sample of the k-th shift. **The shifts of one run are not
independent of each other**: a shift inherits the WIP, the blocked parts and the failures of
the one before it, which is exactly what the owner asked to keep. So taktsim never forms an
interval from the shifts of one run, and a single run's shift values carry accuracy `none`,
`single_replication`, with the fix to run several seeds; the result's schema description
says that the spread between shifts of one run is not an accuracy statement. `compare`
treats them by §10's rule.

*Slip settled by the code in PR #121:* a single run's shift values carry the run's own
accuracy statement, the one its whole-run rows carry (ADR-0024 §4): `none`,
`single_replication` for a model that draws, and `none`, `no_random_draws` ("exact for this
model") for one that draws nothing, whose run is the same for every seed, as ADR-0025 already
does for the run. The sentence above names the first case only. Either way no interval is
formed from the shifts of one run.

**The fold.** `KpiFold` in `taktsim-stats` takes, besides the run's window, a sorted list of
non-overlapping windows and reports each in the same pass (`with_windows`), so a year of
shifts costs one pass per calendar, not one per shift. The fold learns no calendar word: it
gets windows.

**The text view** of `run` gains one table per calendar: a row per shift, with its number,
name, date and the values of the observables the model declares (throughput of each Sink if
it declares none).

**The other KPIs keep their definitions, over all time in the window.** Throughput is per
second of the window, breaks and nights included; lead time counts the night a part waits;
utilization counts time off as time without work. A rate per hour of working time, and which
time counts as planned, available and productive, are M18's (open points).

### 9. Experiments: terminating, steady state, warm-up

- **Terminating** is the case M16 is for: a week, a month.
- **A start from a stated fill is not in v0.2** (owner): every run starts empty
  (ADR-0027), so its first shifts show the line filling. The `shifts` block makes that
  visible, and `compare` can leave those shifts out (§10).
- **Steady state** with a fixed warm-up is allowed: the long-run average over whole weeks
  is meaningful, and the result says nothing more than it does today. **`warm_up: {detect:
  mser5}` with a calendar is refused** (`model.not_allowed` at `experiment.warm_up`, example
  a fixed warm-up of whole weeks): MSER-5 reads the run as one series that settles, and a
  series that stops every night does not settle in that sense, so its cut-off would mean
  nothing (principle 4). Relaxing it later, with a rule for periodic series, breaks no model.

### 10. `compare` with a calendar

M15a's code builds `compare`; these are additions to ADR-0036, built by M16's code after
it.

**Planned time off in the data.** A check's `states` (ADR-0036 §3) may map a plant's codes
to `off` for a component on a calendar: a break code, a "no shift" code. For a component on
no calendar, `off` is not among its states and is refused as any state it cannot enter,
with its states listed. `ignore_codes` stays, for codes the model still cannot say (a
quality hold, "no order"); with the calendar in the model, a break code belongs in `states`
and no longer in `ignore_codes`, and its time is compared instead of left out.
*Amended by ADR-0041 §9:* a code may also map to `stopped`, for a component whose calendar
has a planned stop that counts as a loss, such as a plant's cleaning code. The
throughput gap that breaks caused before M16 (ADR-0036 §5) is gone when the model has them.
*Amended by ADR-0042 §5:* an ignored code that is the plant's record of a state the model
has (such as `off`) compares the shares over unequal totals; `compare` warns,
`compare.unequal_totals`, when ignored codes hold rows and a state named by no code holds
time.

**Shifts as periods.** `periods` (ADR-0036 §3) gains a second form, exclusive with `every`
and `count`:

```yaml
periods: {calendar: two-shift, shifts: [early], except: [0]}
```

- `calendar`: a calendar of the run's model, `checks.unknown_calendar` otherwise.
- `shifts`: optional, names of its entries; default every shift.
- `except`: optional, shift numbers of the run (§8) not compared, such as the first shift,
  in which the model fills from empty. At least one compared shift must remain.
- The shifts compared are those of the run's `shifts` block with that calendar, a name in
  `shifts`, a number not in `except`, and `whole: true`.

Each compared shift j has a window, its `from` and `to` as instants, and ADR-0036 §5's
kinds give a measured value yⱼ over it, with the same rules (`held` needs a row at or before
the window's start; a shift with no row of any mapped signal is undefined, `no_rows`). Rows
outside every compared shift's window, and not needed by a `held` value, are unused, reason
`outside_shifts` (ADR-0036 §9), which takes the place of `between_periods` in its order; a row
in a shift that `except` leaves out is `excepted_period`, as for any period.

**The rule over shifts that are not independent.** Treating the shifts of a week as p
independent periods would understate the spread, since a shift inherits the state of the
one before it, and `compare` would say `differs` too often: the stated 5 % would not hold.
So the replication stays the unit:

- J is the set of compared shifts with a defined measured value. (*Amended by ADR-0052 §2,
  from v0.3:* a shift the file stops well before the end of has none.)
- Measured: ȳ = the mean of yⱼ over J, **one** value (p = 1): the plant's week is one
  realization of the run, shift for shift.
- Simulated: per replication i, x̄ᵢ = the mean of its values over J, read from each shift's
  `per_replication` (ADR-0033 §4). A replication in which a shift of J is undefined is
  dropped and counted (`partly_undefined`), as ADR-0036 §6 does.
- ADR-0036 §7 then applies unchanged with n replications against p = 1: the prediction
  interval `prediction_from_simulated`, s_x̄ · √(1 + 1/n), n − 1 degrees of freedom. The
  spread of x̄ over replications already holds every dependence between the shifts of a run,
  so the interval is right for them, exact for normal values. With one run, or a model that
  draws nothing, there is no spread: `not_judged`, `no_spread`, with the fix (more seeds;
  for a model that draws nothing, several measured weeks compared as ADR-0036's periods).
- *Amended by ADR-0042:* the interval above is right only when the plant varies as the
  model does. With m ≥ 2 shifts in J and n ≥ 2 replications, the plant's spread around the
  model's shift levels, beyond the replications' own, is added when positive: SE² =
  (1 + 1/n) s²_x̄ + c, c = (s²_e − (1 + 1/n) s²_r)/(columns), over single shifts up to 16
  shifts and over ⌈√m⌉ batches of consecutive shifts from 17, Satterthwaite's degrees of freedom but never fewer than columns − 1 (*amended by ADR-0043*), `method` `prediction_both_spreads`, the
  half-width never below `prediction_from_simulated`'s (ADR-0042 §2). The within-week
  dependence cancels in c, since both spreads are taken over the same columns of a week;
  the replications still carry it. With m = 1, n = 1 or c ≤ 0, the rule above holds
  unchanged: **one run is still `no_spread`**. The ratio of the two spreads is
  `gap.spread_ratio`, with the warning `compare.measured_varies_more` (ADR-0042 §3). A value
  without spread in the model (a model that draws nothing, or n ≥ 2 replications equal
  within rounding in every shift, as a fixed break gives) against m ≥ 2 shifts that vary
  is judged `measured_only` over the same columns, with the warning (ADR-0042 §4); it stays
  `no_spread` with one shift.
- Each value of the comparison document (`taktsim-comparison/1`) gains `per_shift`: for
  each shift of J, its number, name, window, measured value, and simulated mean with its
  interval across replications. **Shown, not judged**: they let an agent see that the late
  shift is where the model is off, while the verdict rests on the mean. A per-shift verdict,
  Bonferroni over the shifts, would be valid but weak; it can come later as an option.
- `error_rate.assumes` gains: "the measured shifts, together, are distributed as the same
  shifts of one run of the model from its start; the run starts empty (ADR-0027), so the
  first shifts are left out with `except` when the line takes them to fill". *Amended by
  ADR-0042:* with `prediction_both_spreads`, also that the plant's variation beyond the
  model's is taken as independent from shift to shift (between batches of about √m
  shifts, from 17), with the error rate
  measured for campaigns as a number (and, with two shifts, the rate measured even for
  independent shifts); with `measured_only`, that the measured shifts are taken as
  independent likewise, with its measured rates, since the model holds the value
  constant (ADR-0042 §2, §4).

**Local timestamps without offsets.** ADR-0017 reads naive timestamps only at one fixed
offset (`observations.naive_offset`). The checks file gains `naive_offset: run`: read each
naive timestamp in the run's local time, its start's offset and then each offset change
(§3). Data are readings, not a plan, so G1 does not apply: a local time in a missing hour
cannot have been read and is an error with row and column, `observations.missing_local_time`;
one in a repeated hour cannot be placed and is unused, reason `ambiguous_local_time`, so the
rest of the file is still compared (ADR-0036 §9 lists them, right after `implausible`: a row
without an instant takes no reason that needs one). The docs keep saying to write
offsets at the source. In `taktsim_units::instant`, `NaiveTimestamps` gains the variant
`Local(LocalTime)`.

*Settled by the code in PR #123*, where the text above leaves a choice:

- **A shift's window is `[from, to)` for the data too**, as for the run (§8's slip): an
  event at 14:00 is the late shift's, so the data and the model count it in the same
  shift. `every` periods keep ADR-0036's closed windows; a counter still reads at both
  bounds, and a `held` row at a window's start still sets it.
- **Before and after are the run's**: with calendar periods a row before the run's start
  is `before_start`, one at or after its end `after_end`, and every other row outside a
  compared or excepted shift `outside_shifts`, including rows in a shift whose name
  `shifts` leaves out and in a shift the run's window cuts (`whole: false`, ADR-0039
  §10).
- **The checks are checked at load against the model's calendars**: the calendar, the
  names and the range of `except` (the shift numbers that meet the run, from 0); a
  calendar with no whole shift left once the result is read is `checks.periods` at
  `periods`, its example `periods: {calendar: <id>}` and its fix, a shorter warm-up or
  fewer shifts in `except`, in the message. Without `every` or `count` and without `calendar`, `periods` is
  `checks.missing_field`, as before.
- **The measured side's statement** is `none`, `single_realization`: the compared
  shifts are one realization of a run, one value, judged against the spread of the
  replications' means (*amended by ADR-0042:* and, over two or more shifts, the plant's
  spread beyond the model's; the statement's detail says so). Its `values` hold that one value, ȳ; each shift's own value is in
  `per_shift`, with the simulated mean of the same shift and its accuracy across the
  replications. With no shift of J, the simulated side is shown over every compared
  shift and the value is not judged (`no_measured_value`).
- **A row in a repeated hour with an implausible value** is `ambiguous_local_time`: the
  reader flags an implausible value only for a row in its table, and a row without an
  instant is not in it. A missing value still comes first. The reader flags such a row
  as `QualityIssue::AmbiguousLocalTime`, its timestamp the first of the two instants.
- **The wrong-parameter seeds** of the last test row: case i simulates seeds 9,000,000 +
  100·i + 1 to + 10 and measures 9,000,000 + 100·i + 50, a fixed offset in the case's
  block of 100 past its simulated seeds, as B5 measures from + 51 (ADR-0036 §14); the
  row names the base only. It is a test of its own,
  `calendar_periods_find_a_wrong_cycle_time`, beside
  `calendar_periods_keep_the_error_rate`. `each_replication_is_its_mean_over_the_same_shifts`
  checks each replication's mean against the result's per-shift values, and the drop
  of a replication with an undefined shift.
- **ADR-0039 §10** (accepted after this ADR): `whole: false` shifts are not compared, as
  above. Its `reported` kind does not exist yet; placing its rows by their span comes
  with M18's code.

### 11. Validation errors

Each with its path, what was found, what is allowed and one valid example (principle 2), so
`taktsim validate` reports them (B2). Type names are the loader's existing ones where they
fit; five model types are new, and `compare` adds `checks.unknown_calendar` and
`observations.missing_local_time` (§10).

| Path | Found | Type | Allowed, with the example |
| --- | --- | --- | --- |
| `shifts` | in a catalog that does not honour it | `model.unknown_field` | the model's keys |
| `shifts[i]` | not a mapping; a key missing; an unknown key | `model.wrong_type`, `model.missing_field`, `model.unknown_field` | `{calendar: two-shift, applies_to: [cut], work: pause}` |
| `shifts[i].calendar` | an unknown id | `model.unknown_component` | a component id, with "did you mean" |
| `shifts[i].calendar` | a component whose type is not a calendar | `model.not_allowed` | the calendars of the model, or a new `ShiftCalendar` entry |
| `shifts[i].applies_to` | empty | `model.too_few` | at least one id |
| `shifts[i].applies_to[k]` | an unknown id | `model.unknown_component` | a component id, with "did you mean" |
| `shifts[i].applies_to[k]` | a type that cannot follow a calendar (Buffer, Sink, a calendar) | `model.not_allowed` | the types that can (Machine, Inspection, Source) |
| `shifts[i].applies_to[k]` | an id already following a calendar, here or in an earlier entry | `model.repeated` | each component in one entry |
| `shifts[i].work`, `.repairs`, `.failures` | missing where it acts (§5) | `model.missing_field` | `work: pause`; the reason names the station or the component with `mtbf` |
| `shifts[i].work`, `.repairs`, `.failures` | present where nothing it names has what it acts on | `model.not_allowed` | the entry without it |
| `shifts[i].work` | another word | `model.unknown_value` | `pause`, `finish` |
| `shifts[i].repairs`, `.failures` | another word | `model.unknown_value` | `pause`, `continue` |
| `components[i].pattern` | missing; empty; more than 65,535 entries | `model.missing_field`, `model.too_few`, `model.not_allowed` | one entry, as in the vocabulary |
| `…pattern[j].shift` | not of the component-id form; longer than 255 bytes | `model.invalid_id` | `early` |
| `…pattern[j].days` | empty; an unknown day; a day twice | `model.too_few`, `model.unknown_value`, `model.repeated` | `[mon, tue, wed, thu, fri]`, with "did you mean" |
| `…pattern[j].from`, `.to`, `…breaks[k].from`, `.to` | unquoted | as ADR-0020 §3 | `"06:00"` |
| the same | not `HH:MM` within 00:00 to 23:59, `"24:00"` included | `model.invalid_time` (new) | `"06:00"`; for `24:00`, `"00:00"` |
| `…pattern[j]` | `from` equal to `to` | `model.not_allowed` | two shifts, or another `to` |
| `…pattern[j].breaks[k]` | not inside its shift, or at its start or end | `model.not_allowed` | a break inside, built from the shift's times |
| `…pattern[j].breaks[k]` | overlapping an earlier break of the shift | `model.overlap` (new) | a break after the earlier one ends |
| `…pattern[j]` | overlapping another entry on some day of the week | `model.overlap` | the entry starting when the other ends; the message names both and the day |
| `components[i].holidays[k]` | unquoted; not `YYYY-MM-DD`; not a real date; a date twice | as ADR-0020 §3, `model.invalid_date` (new), `model.repeated` | `"2026-04-03"` |
| `experiment.start` | missing in a model with a calendar | `model.missing_field` | `start: "2026-03-02T06:00:00+01:00"` |
| `experiment.offset_changes[k]` | malformed, by ADR-0017's reasons; `-00:00` | `model.invalid_offset_change` (new) | `"2026-03-29T03:00:00+02:00"` |
| `experiment.offset_changes[k]` | at or before `start`, or before the entry before it; the same offset as the one in force | `model.not_allowed` | an instant after the one before, with another offset |
| `experiment.offset_changes[k]` | a change whose skipped or repeated stretch of local time begins before the previous change's ends (§3) | `model.not_allowed` | a later instant, from the stretch's end; the message names both changes and their stretches |
| `experiment.offset_changes` | more than 1,000 entries; present without `start` | `model.not_allowed`, `model.missing_field` | at most 1,000; `start` beside it |
| `experiment.horizon` (or `--horizon`) | more than 10,000 shifts of one calendar meet the run | `model.too_many_shifts` (new) | the longest horizon that fits |
| `experiment.warm_up` | `{detect: mser5}` with a calendar | `model.not_allowed` | a fixed warm-up of whole weeks, `14d` |
| the checks file, `periods` | `calendar` with `every` or `count`; an unknown calendar; an unknown shift name; `except` out of range or leaving none | `checks.*` as ADR-0036 §3 | `{calendar: two-shift}` |
| the checks file, `states` | `off` for a component on no calendar | as any state it cannot enter | its states |

Every rule that refuses can be relaxed later without changing a model that loads.

*Slip settled by the code in PR #121:* a day or a date listed twice is reported at its
list, `…pattern[j].days` or `components[i].holidays`, not at `holidays[k]`, so the example
is that list with the value once (`[mon]`, `["2026-04-03"]`), as every other list in a
model reports a repeat. A rule on `experiment.horizon` or `experiment.warm_up` points at
that key in the model, where the fix goes.

### 12. Hashes, schema, `describe`, `render`

- A new type, a new optional section and a new optional key: absent, each is left out, so
  no existing canonical text, model hash, system hash or run id moves. The model format
  stays `"1.0"`.
- `schemas/model/1.0.json` regenerates with the ShiftCalendar entry, `shifts` and
  `offset_changes`; the result schema with `shifts`; `describe.json` with the result schema
  it embeds; the checks and comparison schemas with §10's keys, once M15a's exist. All in the
  same change as the types (CLAUDE.md).
- **`render`** (ADR-0033 §5): the calendar is a hexagon (`Ports::None`) with its id and type.
  Its `SUMMARY` is empty: a pattern in flow style is too long for a box. Each component that
  follows it gains a line `calendar: two-shift`, as a station gains `dispatch: <rule>`.
  The diagram stays a function of the system: `shifts` is in the system hash.
- **`trace query`** (ADR-0033 §1, §2): `Domain::MESSAGES` gains §6's five names; the `state`
  enumeration gains `off`, `working` and `break`.

## Amendments

Written where they belong, each marked "Amended by ADR-0037", in this pull request:

1. **Spec §4**, `shifts:`: the full form of an entry, the calendar as a `ShiftCalendar`
   component, `start` required with a calendar, and `experiment.offset_changes`.
2. **Spec §4**, component table: the ShiftCalendar row's parameters and invariant; the
   Machine row's states gain `off`.
3. **Spec §4**, KPI table: state shares include `off`, planned time off, for a component on
   a calendar.
4. **ADR-0017**, answer 3: zone names are not needed in v0.2; local time is the start's
   offset and the model's offset changes (§3); naive timestamps may be read in the run's
   local time (§10).
5. **ADR-0020** §8: `SYSTEM_SECTIONS` gains `shifts`; §10: `experiment.offset_changes` and
   `shifts` are optional, `start` is required with a calendar.
6. **ADR-0022** §5: the state `off`, first in the rule, and its transitions; §6: on a
   calendar, the model declares what the up-time clock and a repair do while off; §8: the
   calendar's priority and the shift of the others by one; §9: tags 23 to 27, codes 6 and 2;
   §10: the invariants of §7.
7. **ADR-0023** §5: `room` is false while the target is off.
8. **ADR-0024** §3: the result's `shifts` block.
9. **ADR-0025** §1: `PlaceSpec::states` counts the states a component can enter; §2:
   `state_shares` rows without `off` for a component on no calendar, and it accepts a
   calendar.
10. **ADR-0026** §2: `{detect: mser5}` is refused with a calendar.
11. **ADR-0033** §1: the message names; §2: the states; §5: the `calendar:` line.
12. **ADR-0036** §3: `periods` from a calendar, `off` in `states`, `naive_offset: run`; §5
    and §7: shifts as periods, judged by their mean per replication; §9: the reasons
    `outside_shifts` and `ambiguous_local_time`; §13: answered here.

## Tests

| Test | Kind | What it proves |
| --- | --- | --- |
| `a_resource_is_off_exactly_when_its_calendar_says` | proptest over generated calendars (1 to 4 entries, random days, times on a 5-minute grid, 0 to 2 breaks, holidays), starts on any weekday and offset, 0 to 2 offset changes drawn only as §3's order rule admits, horizons of 1 to 21 days, Machines, Inspections and Sources, all three keys in every combination | **B7**, from the trace alone: under `work: pause` a follower's `off` intervals equal its calendar's `break` and `off` intervals, instant for instant; under `finish` they lie inside them, begin at the calendar's time off or when the last work under way ends, and end when working time begins; no cycle, changeover or interval starts outside working time; no part enters a follower outside working time except by an `Accept` it sent before or a return, and none leaves it then except at once without a handshake (scrap, rework, a return into a loop); `OffBegins` and `OffEnds` alternate |
| `no_work_is_lost_inside_working_time` | the same generator | for each finished cycle, the time it ran, summed over its pieces between pauses, equals the time drawn for it from its stream; no cycle is shortened, repeated or lost |
| `the_calendar_follows_its_pattern` | proptest, against an expansion written in the test with no shared code | the calendar's notes give the pattern's shifts, breaks and holidays, local dates and weekdays, and the G1 rule on change days |
| `models_without_shifts_keep_their_bytes` | every golden case and reference model | canonical text, both hashes, run ids, record lines, stream hashes and result documents unchanged (§6) |
| `priorities_keep_their_order` | unit | the renumbered table orders every pair of old messages as before |
| `two_shifts_with_breaks` | `insta` golden trace | a reference model: the vocabulary's line over one week, without offset changes; and a second with the spring change |
| `a_week_of_state_shares_by_hand` | unit, constant times | over Monday 00:00 to Monday 00:00 with the vocabulary's calendar and no holiday, the calendar's shares are 73.75 h working, 6.25 h break and 88 h off of 168 h (0.438988…, 0.037202…, 0.523810…); a saturated machine on it under `pause` is `busy` 73.75/168 and `off` 94.25/168 |
| `kpis_per_shift_by_hand` | unit, constant times | throughput, state shares and WIP of each shift of a two-day run, worked by hand in the test's doc comment; deliveries in shift windows equal the shifts' `delivered` |
| `a_line_left_overnight_starts_where_it_stopped` | unit | the WIP, the blocked part and the paused cycle at 22:00 are the same at 06:00, and the first part of the morning finishes after its remaining time |
| `finish_runs_into_the_night` | unit, constant times, capacity 1 and 2, a Machine and an Inspection | the cycles under way at 22:00 end in overtime at their hand-worked times; nothing starts; the parts finished then, and the last above all, stay in the machine, which declines an `Accept`, and leave after 06:00; the machine is `busy` until the last ends, then `off`; an Inspection whose inspection ends in overtime scraps or returns that part at once, through `blocked` for zero time, and keeps a passed one |
| `a_return_lands_in_an_off_lane` | unit, a loop whose return target is off | a part sent back at 23:00 moves at once, lands in the off target's return lane, waits there, and starts at 06:00 ahead of new parts (ADR-0023 §8); a Machine finishing in overtime whose route goes back into the loop sends its part at once |
| `repairs_continue_at_night`, `failures_continue_at_night`, `a_source_on_a_calendar_holds_its_interval` | unit, constant times | each key's meaning, against hand-worked times |
| `close_offset_changes_are_refused`, `every_real_schedule_loads` | unit | §3's order rule: the review's example is refused; the EU rule (1996 on) and the US rule (2007 on), each to 2040, and Samoa's 2011 change load |
| `a_span_the_change_removes_is_dropped` | unit | §3, §8: no number, no note |
| `no_follower_sleeps_through_working_time` | proptest, the B7 generator | §5's stall argument |
| `routing_skips_an_off_target` | unit | `first_free`, `shortest_queue`, `preferred` send parts to the target that is on |
| `the_spring_night_shift_lasts_seven_hours`, `the_autumn_one_nine`, `a_break_in_the_missing_hour_vanishes`, `the_repeated_hour_takes_the_first` | unit | §3's G1 |
| `the_weekday_is_local` | unit | ADR-0036 §13's three starts |
| `a_shift_per_replication_has_an_interval`, `one_run_has_no_interval_over_its_shifts` | unit | §8's accuracy |
| `too_many_shifts_is_refused_at_load_and_at_the_flag` | unit | §8's limit |
| the malformed corpus, one case per row of §11; `schema_contract` | schema contract | **B2** for `shifts`, the calendar and `offset_changes` |
| each invariant of §7 | unit, `its_invariants_catch_what_they_say` | a violation is caught |
| `compare_shifts_by_hand`, `outside_shifts_rows_are_unused`, `a_break_code_maps_to_off`, `naive_local_time_in_the_repeated_hour_is_unused`, `naive_local_time_in_the_missing_hour_is_an_error` | `taktsim-run/tests/compare.rs` | §10 |
| `calendar_periods_keep_the_error_rate` | statistical, `statistics` job | 500 seeded cases on `benchmarks/compare/two_shifts.yaml` (the vocabulary's line over one week, `except: [0]`, throughput, both machines' state shares with codes for `off`, the buffer's WIP, every threshold 0). Seeds fixed here: case i simulates seeds 7,000,000 + 100·i + 1 to + 10 and measures seed 8,000,000 + i. At most 39 failed comparisons of 500 (5 % plus three standard errors, as ADR-0036 §14). With `weld`'s cycle 20 % longer than the data's, 100 cases from seed 9,000,000 + 100·i: at least 90 fail and name `throughput(sink)` or a share of `weld` |

**Said beforehand:** if a count of the last row is outside its limit, the rule of §10
changes and this ADR is revised and reviewed again; the seeds, limits and model do not
change to make the test pass (CLAUDE.md, "Tests").

## Consequences

- An agent can say that a line works two shifts with breaks, closes for Easter, and stops
  as it is at night; read each shift's numbers; and compare a model with a plant's week shift
  by shift, without scripting around the tool.
- `taktsim-units`: `Date`, `Weekday`, `TimeOfDay`, `LocalTime` in `instant`, new public
  items.
- `taktsim-model`: the `shifts` section and its catalog flag, `experiment.offset_changes`,
  `start` required with a calendar (the model crate asks the catalog whether a type is a
  calendar), `SYSTEM_SECTIONS`.
- `taktsim-components`: `ShiftCalendar`; `CALENDAR` and `FOLLOWS_CALENDAR`; the state
  `off` in Machine, Inspection and Source; the paused timers of a failure process and a
  Source's interval; five messages, the priority table; `Flow::check`'s rules of §11; the
  calendar's instants in `FlowShared`.
- `taktsim-stats`: `KpiFold::with_windows`; `PlaceSpec::states` per component.
- `taktsim-run`: the `shifts` block; `compare`'s additions (§10) after M15a's code.
- `taktsim-cli`: the text view's shift tables; `describe.json` regenerates.
- `taktsim-core` and the trace format do not change. No new dependency, no gate change.
- `taktsim-components` breaks its published 0.1.0 API (the `Off` variants, the new
  messages), and `taktsim-stats` changes what `PlaceSpec::states` means; both are released
  as 0.2.0 at v0.2, which ADR-0033 already makes a breaking release of
  `taktsim-components` (ADR-0031 §7). `taktsim-units` only gains items.
- The Try it page gains M16's step: the Try it line over a week of two shifts, its shift
  table, and its state shares with `off` beside `idle`.
- **Order of work.** The calendar, the state and the result need only `experiment.start`
  and the time types, which M15a's code brings (ADR-0036 §2); `compare`'s part of §10 needs
  M15a's `compare`. M16's code is in two pull requests in that order, or one after M15a's
  code merges.

## One-way doors

None ships before the v0.2 release; the cost below is after it.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| `shifts:` and its entries (`calendar`, `applies_to`, `work`, `repairs`, `failures`, their words), in the system hash; one calendar per component | every model with shifts | a format change; a new word or key is free | malformed corpus, `schema_contract`, schema freshness |
| `ShiftCalendar` and its keys (`pattern` with `shift`, `days`, `from`, `to`, `breaks`; `holidays`); a shift belongs to the date it starts on; `to` at or before `from` is the next day; a holiday cancels the shifts that start on it | every calendar | a format change | `the_calendar_follows_its_pattern` |
| `start` required with a calendar | every model with one | none: making it optional breaks nothing | malformed corpus |
| `experiment.offset_changes`; local time is the start's offset and these changes; each change's stretch of local time after the previous one's; G1 for missing and repeated hours, spans it shrinks to nothing dropped; local dates and weekdays | every calendar's instants, so every result of a model with shifts | every such result | §3's tests, `the_weekday_is_local` |
| No zone database | | none: zone names can come as an expansion into `offset_changes` | |
| The state `off`, its place first in the rule, its codes (6 for a machine, 2 for a Source), its transitions; the calendar's states `working`, `break`, `off` | every trace and result of a model with shifts; every saved `state == 'off'` filter | a new message format; every such result | B7 proptest, golden trace |
| `off` rows only for a component on a calendar | every reader of `state_shares` | every result | `models_without_shifts_keep_their_bytes` |
| Outside working time (`off`, and overtime under `finish`): nothing new starts, no part moves but a promised one or one that needs no handshake (a return, scrap, rework), which moves at once, `room` false; a part finished in overtime that needs an `Accept` waits for working time | every result of a model with shifts | every such result | B7 proptest, `finish_runs_into_the_night`, `a_return_lands_in_an_off_lane`, `routing_skips_an_off_target` |
| `pause` and `finish`, `pause` and `continue`; clocks stand still exactly while `off`; no draw moves | every result of a model with shifts | every such result | the key tests, `no_work_is_lost_inside_working_time` |
| The calendar's priority between repairs and completions | every same-instant order with shifts | every such trace | golden trace, `priorities_keep_their_order` |
| Tags 23 to 27, their fields and names | every trace and query with shifts | a new message format | golden trace, decoder tests, `every_message_name_is_listed` |
| The result's `shifts` block, its fields, shifts per calendar, the window from start to end with breaks, `whole`, no interval from the shifts of one run | M18, `compare`, every reader | a result format change | CLI snapshots, schema freshness, §8's tests |
| The 10,000-shift limit | which runs load | none to raise it | malformed corpus |
| `compare`: `periods: {calendar, shifts, except}`, the mean over shifts per replication against one measured mean, `per_shift` shown not judged, `naive_offset: run`, the reasons `outside_shifts` and `ambiguous_local_time` | every checks file with a calendar, every comparison of one | a checks or comparison format change | `calendar_periods_keep_the_error_rate`, §10's tests |
| MSER-5 refused with a calendar | which models load | none to relax it | malformed corpus |
| No stall rule with a calendar (`run.stalled` cannot fire; invariants and a property test stand in) | which broken components are caught | none: a rule can be added | `no_follower_sleeps_through_working_time` |
| The error names `model.invalid_time`, `model.overlap`, `model.invalid_date`, `model.invalid_offset_change`, `model.too_many_shifts`, `checks.unknown_calendar`, `observations.missing_local_time` | every script and agent that reads errors | semver major (ADR-0019) | malformed corpus, `describe_is_fresh` |
| Public Rust items: `ComponentType::CALENDAR` and `FOLLOWS_CALENDAR` (defaulted, additive); `taktsim_units::instant::{Date, Weekday, TimeOfDay, LocalTime}` (additive to the published `taktsim-units`); `KpiFold::with_windows` (additive); the `Off` variants of `MachineState` and `SourceState`, `FlowMessage`'s five new variants and `ShiftCalendar`, which **break the published `taktsim-components` 0.1.0** (neither enum is `#[non_exhaustive]`, by the no-wildcard rule), and the changed meaning of `PlaceSpec::states` in `taktsim-stats` | every client of these crates | every client | doc tests, `cargo semver` at the release |

## Readings and disagreements

| # | What | Where | Resolution |
| --- | --- | --- | --- |
| 1 | ADR-0022 §6: "the clock runs while up, whatever the machine does" | ADR-0022 §6 | holds without a calendar; with one, the model declares it (`failures`), and "up" excludes planned time off under `pause`; amendment 6 |
| 2 | ADR-0022 §5: "a down machine: nothing moves in or out"; the code still honours a standing offer while down | ADR-0022 §5, `machine.rs` | `down` keeps its behaviour and bytes; `off`, new, withdraws its offer (§5), so nothing leaves an off resource but a promise already made |
| 3 | ADR-0017 answer 3: IANA zones in v0.2 | ADR-0017, ADR-0036 §13 | ADR-0036 gave the question here; not needed in v0.2, since offset changes are exact; zone names come with the adapters, on the owner's word for the dependency; amendment 4 |
| 4 | Spec §4's ShiftCalendar row lists "shift pattern, breaks, holidays", and `simcode-components` lists ShiftCalendar | spec §4, §10 | a component type, as both say (K1); amendment 2 |
| 5 | Spec §4's `shifts:` example has no keys for work under way | spec §4, roadmap M16 | the roadmap asks for them to be declared; the example gains them; amendment 1 |
| 6 | ADR-0025 §2: state shares list "always all" of a type's states | ADR-0025 §2 | all a component can enter; `off` only on a calendar (§4, L2); amendment 9 |
| 7 | ADR-0036 §5: "each period is compared as one more replication"; a week of shifts is not independent shifts | ADR-0036 §5, §13 | shifts compared by their mean, one value per replication against one measured mean (§10); amendment 12 |
| 8 | Spec §4's OEE: "planned downtime taken from ShiftCalendar" | spec §4 | M16 gives the planned time (`off`, the calendar's states); OEE is M18's |

## Open points for M18 and later

- **Planned time for OEE** (ISO 22400). M16 provides, per resource, its `off` share and its
  state in every other moment; per calendar, `working`, `break` and `off`. M18 decides which
  of these is planned time: whether breaks are planned downtime inside planned operating time
  or outside it, and how overtime under `finish` counts (work done outside the calendar would
  otherwise make availability exceed 100 %). *Answered by ADR-0039 §1:* planned time is the
  window less the resource's own `off` time, so breaks are outside and overtime inside.
- **Setup share** ("share of available time spent in setup"): available time is M18's, from
  the same states. *Answered by ADR-0039 §7:* setup time over that planned time.
- **Rates per hour of working time**, beside the rates over the window, if M18 or the
  tutorial needs them.
- **A start from a stated fill** (roadmap, "Not placed in a tier"): the `shifts` block and
  `except` are the v0.2 answer to the empty start. (*Amended by ADR-0050:* the owner placed
  it in v0.4 Calibrate on 2026-12-20, and with it dated calendar exceptions for part of a
  day, the reality check's G2.)
- **Operators with shifts** (spec §4's Operator row) come with Operator: they would follow a
  calendar through `FOLLOWS_CALENDAR`, with no change here.
- **`work` values W3 (restart) and W4 (start nothing that cannot finish)**, extra working
  days, yearly holidays, zone names: each additive.

## A note for the owner: zone names

No question blocks this ADR: the section, the calendar, the state, the trace, the result,
the rules of local time and `compare`'s additions are engineering decisions (CLAUDE.md,
"Roles"), and the roadmap's M16 text, approved in PR #86, gave this ADR the choice "whether a
calendar or a CSV without offsets needs them now". But it does reverse an answer of yours,
so here it is plainly, for you to overrule:

In October you answered that time zones by name (`Europe/Berlin`) come in v0.2, together
with OPC UA and MQTT (ADR-0017, answer 3). Those adapters have since moved out of v0.2.
ADR-0037 leaves zone names out too: a model lists its own daylight-saving changes
(`offset_changes`, one line each), which is exact, needs no new dependency, and never
changes a model's meaning when the zone data are updated. Zone names can be added later
without changing any model. Tell us if you want them in v0.2 anyway; a zone database is a
large dependency, so that is your call.

## Review of PR #113, and what changed

The thorough review (CHANGES NEEDED) found, and this revision answers:

1. Two offset changes close together could make local time run backwards, so G1 lost the
   order of times. Now each change's skipped or repeated stretch of local time must begin
   after the previous one's ends (§3), with its error row (§11); the B7 generator draws only
   such changes; `close_offset_changes_are_refused` and `every_real_schedule_loads`.
2. Overtime under `finish` had no rule for moving parts, and the last part could never
   leave. Now nothing moves outside working time, in overtime as while `off`, beyond
   promises already made; a part finished in overtime waits for working time, with the
   reasons (§5); pinned in `finish_runs_into_the_night`, the B7 test and §7.
3. Zone names: the reversal of ADR-0017's answer 3 is now a plain note for the owner.
4. A span the clock change shrinks to nothing is dropped, with no number and no note (§3,
   §8).
5. `"24:00"` is refused for `"00:00"`, so a calendar has one text; `{from: "00:00", to:
   "00:00"}` is refused as any equal pair (§2).
6. The doors table names the seven new error names and the new public Rust items, and says
   which break the published 0.1.0 crates; Consequences too.
7. The header's "Amends" line names ADR-0036 §13.
8. `run.stalled` cannot fire with a calendar; accepted, with the invariants and
   `no_follower_sleeps_through_working_time` standing in (§5).
9. A shift wholly inside the warm-up is not listed, and numbers count from time zero (§8);
   the decoder refuses an `off` machine note with units in cycle or a setup variant (§6).

The second pass (CHANGES NEEDED) found, and this revision answers:

1. Parts that move without a handshake were left out of the overtime rule: a return into
   an off resource's lane, and scrap or rework from an Inspection in overtime. Now they
   move at once, outside working time as inside it, so a return never waits (§5); B7, §7
   and the doors row say "no part enters outside working time but by a promised `Accept`
   or a return"; `finish_runs_into_the_night` gains an Inspection, and
   `a_return_lands_in_an_off_lane` is new.
2. The start's offset also holds before `start`, for a shift already running at time
   zero (§3).

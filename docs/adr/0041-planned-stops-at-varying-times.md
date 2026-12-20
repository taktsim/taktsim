# ADR-0041: Planned stops at varying times

- Status: accepted (2026-12-07, PR #127), by review;
  version numbers after v0.2 amended by ADR-0050 (Calibrate is v0.4, Optimize v0.5,
  Plant v0.6; each was one lower when this was written)
- Date: 2026-12-07
- Blocks: the code of planned stops (before M18's code); used by M18 (planned time for OEE
  and setup share), M19 (a tutorial on real data), the reality check's model
  (`benchmarks/reality-check/`, PR #126)
- Amends: spec §4 (`shifts:`, the ShiftCalendar, state shares and OEE rows), §11 (the v0.2
  row); ADR-0022 §5 (the state `stopped`), §9 (tags 29 to 32); ADR-0025 §2 (the rows
  `planned_stop` and `stopped`); ADR-0033 §1, §2 (message names, states); ADR-0036 §3
  (`stopped` in `states`); ADR-0037 §1, §2, §4, §5, §6, §7, §8, §10; ADR-0039 §1, §2, §10
  and its open points
- Spec: §2 principles 1 to 4 and 7, §4 (ShiftCalendar, KPIs), §11 (v0.2: B7, B9); ADR-0003,
  ADR-0013, ADR-0020, ADR-0022, ADR-0025, ADR-0033, ADR-0036, ADR-0037, ADR-0038, ADR-0039

## Context

The v0.2 reality check (`docs/reality-check-v0.2.md`, PR #126) modelled a real brick
plant's extrusion station from its public stop log. The plant cleans the station and runs
quality checks every day, but at a different time each day: some days at 07:15, most days
somewhere between noon and 15:20, and some days twice. On about one day in three it also
stops for an hour because no production is scheduled. ADR-0037's calendar knows only
breaks, which happen at the same time every day. So the model had to put the cleaning in as
a fixed 25-minute break. That had two costs:

- The model's planned time off was the same in every replication. `compare` cannot judge a
  value that has no spread (`no_spread`), and a value it cannot judge fails the comparison
  (ADR-0036 §7). So every comparison of this plant failed, exit 5.
- The station's planned time off, which OEE leaves out of planned time (ADR-0039 §1), was
  wrong on most days.

And one more need came with it:

- The plant reports OEE every day, and it counts its stops two ways. Cleaning and quality
  control are "planned, counted in OEE": an availability loss. "No production scheduled"
  is "planned, not counted in OEE": outside planned time. A model that is to match the
  plant's OEE must be able to say which of its planned stops is which.

The report asked whether planned stops at varying times are engineering in v0.2 or
maintenance (v0.6). **The owner decided (2026-12-07), on these words:** "A planned stop
per shift with a random start and/or duration, as part of the shift calendar (M16/M18).
Small, needed for OEE on real data. Full maintenance (by machine counters, crews, spare
parts) stays in v0.5." (*Amended by ADR-0050:* the owner's words are kept; Plant, their
v0.5, is v0.6 since 2026-12-20.)

What exists and is built on:

- A `ShiftCalendar` is a component with a `pattern` of shifts, their breaks, and holidays.
  It keeps one timer for its next boundary. At each boundary it writes a `CalendarState`
  note and sends `OffBegins` or `OffEnds` to the components that follow it (ADR-0037 §2,
  §6).
- A follower cannot tell why working time ended. A break, the end of a shift and a holiday
  all make it `off`. What its work under way, its repair and its up-time clock do then is
  declared in `shifts:` (`work`, `repairs`, `failures`, ADR-0037 §5).
- Breaks and other times of day are local times. ADR-0037 §3's rule G1 places them on a
  clock-change day.
- `off` is planned time off. OEE's planned time is the window less the resource's own `off`
  time (ADR-0039 §1).
- So far a calendar takes no random stream, and no draw of any component moves because of a
  calendar (ADR-0037 §5).
- Random numbers come only from `Stream`, one stream per component and purpose, taken when
  the run starts (ADR-0013, `Context::stream`).

**Who decides.** The owner has decided the scope: a minimal planned stop, in the calendar,
in v0.2. Everything here is an engineering decision (CLAUDE.md, "Roles"): the keys, the
draws, the state, the trace tags, the result rows and the errors. It adds no dependency,
needs no exception to a design principle and changes no gate. So it is accepted by review.
The review is thorough, because it opens one-way doors: model keys, two state names, trace
tags and a rule about random streams.

## The vocabulary

The brick line's calendar, fitted on the same seven weeks as the reality check (22
September to 7 November 2025, 33 days). The numbers are §10's. The shift ends at 15:30 on
Mondays, Tuesdays and Thursdays, 15:15 on Wednesdays and 15:00 on Fridays, so the pattern
has three entries named `day`. The first is shown:

```yaml
- id: one-shift
  type: ShiftCalendar
  pattern:
    - shift: day
      days: [mon, tue, thu]
      from: "07:15"
      to: "15:30"
      planned_stops:                                   # optional, as breaks
        - stop: start-up-clean                         # a name, component-id form
          window: {from: "07:15", to: "07:20"}         # it begins in this window
          duration: {dist: lognormal, mean: 7.6min, sigma: 0.51}
          chance: 64%                                  # optional: in 64 % of the shifts
          counts_as: loss                              # optional: a loss in OEE
        - stop: clean
          window: {from: "12:00", to: "15:20"}
          after: {dist: triangular, min: 0s, mode: 2h30min, max: 3h20min}  # optional
          duration: {dist: lognormal, mean: 22min, sigma: 0.84}
          chance: 70%
          counts_as: loss
        - stop: second-clean
          window: {from: "12:00", to: "15:20"}
          duration: {dist: lognormal, mean: 22min, sigma: 0.84}
          chance: 21%
          counts_as: loss
        - stop: no-schedule                            # planned downtime, the default
          window: {from: "13:00", to: "15:10"}
          duration: {dist: lognormal, mean: 57.6min, sigma: 0.50}
          chance: 30%
    # The Wednesday entry (to "15:15") and the Friday entry (to "15:00") list the same
    # four stops. `start-up-clean` is as here; the three afternoon windows end, and the
    # triangular's `mode` and `max` lie, 15 and 30 minutes earlier. The same names share
    # their streams (§3).
```

| Key | Required | Meaning |
| --- | --- | --- |
| `stop` | yes | the stop's name, in component-id form, at most 255 bytes, each name once per pattern entry |
| `window` | yes | `{from, to}`, local times of day, as for a break: the stop **begins** in this window |
| `after` | no | when in the window it begins: a bounded distribution of the time from `window.from` to the stop's start (§2). Absent, uniform over the whole window |
| `duration` | yes | how long it lasts: any distribution of ADR-0003 |
| `chance` | no | the share of the shift's occurrences in which it happens, above 0 and at most 100 % (ADR-0020's ratio form). Absent, 100 % |
| `counts_as` | no | how the stop counts in OEE and setup share: `planned_downtime`, outside planned time like a break, or `loss`, inside planned time as an availability loss (§5). Absent, `planned_downtime` |

Each entry is **at most one stop in each occurrence of its shift**. For more stops in a
shift, write more entries: here `clean` happens on 70 % of days, and `second-clean` adds a
second one on 21 %, as in the plant.

## Decisions

### 1. Where planned stops are declared

| | L1. A `planned_stops` list in each `pattern` entry, beside `breaks` | L2. A key in each `shifts:` entry, per group of followers | L3. A calendar-level list naming the shifts it applies to | L4. A second kind of stop on a Machine (the reality check's first idea) |
| --- | --- | --- | --- | --- |
| "As part of the shift calendar" (owner) | yes | no: in the assignment | yes | no |
| Checked like a break: inside its shift, with times that G1 places | yes | yes, once a calendar is known | each window against each shift it names | no times of day |
| Every follower stops together, as at a break | yes | per group | yes | per machine |
| Different machines with different stops | one calendar each, same pattern | yes | one calendar each | yes |
| The calendar's own states show it (M18, `compare`) | yes | no: the calendar does not know it | yes | no |
| Repeated text for a shift written as two entries (a shorter Saturday) | the stop is written in both | no | no | no |

**L1.** `planned_stops` sits in a pattern entry, as `breaks` does. Its keys are the
ShiftCalendar's, decoded in `taktsim-components`. The model crate learns nothing new, and
`components` is already in the system hash. A planned stop stops every follower of its
calendar, exactly as a break does. Two machines that are cleaned at different times follow
two calendars with the same pattern: each calendar draws its own stops (§3), so the two are
independent. A key on a `shifts:` entry for stops per group (L2) can come later without
changing a model.

### 2. When a stop begins, how long it lasts, how many there are

**The window.** `window: {from, to}` holds local times of day, quoted `"HH:MM"`, read as a
break's are (ADR-0037 §2):

- `from` is the first such time at or after the shift's start, and `to` the first after
  `from`, so a night shift's window can lie in the morning after it started.
- The window lies inside its shift: `from` at or after the shift's start, `to` at or before
  its end, and `from` before `to`.
- **Unlike a break, a window may begin at the shift's start.** The brick plant cleans at
  07:15, the moment its shift begins. A stop that begins there takes the follower from the
  end of the night into the stop with no working time between: it stays `off`, or goes
  straight to `stopped` for a stop that counts as a loss (§4).
- Windows may overlap each other and may contain breaks (§4).

**The start.** The stop begins at the local time `window.from + s`, where s is drawn from
`after`, a duration distribution. (Not `start`, which is the experiment's date-time.)

| | S1. Uniform over the window, nothing else | S2. Any distribution, redrawn until it falls in the window | S3. A bounded distribution: a constant, `uniform` or `triangular`, checked at load to fit the window | S4. A list of times with weights |
| --- | --- | --- | --- | --- |
| A plant's "mostly late in the afternoon" | no | yes | yes, with `triangular` | yes, coarsely |
| Each draw takes one number from its stream, always | yes | no: the number of tries varies, and an unlikely window could loop for a long time | yes | yes |
| Always lands in the window | yes | yes | yes, by the load check | yes |
| New syntax | none | none | none: ADR-0003's distributions | a new form |

**S3**, with S1 as the default. A constant is a stop at a fixed time with a random
duration, the owner's "and/or". The load check uses the written window: the constant, or
`max` of a `uniform` or `triangular`, is at most `to − from` on the clock. An unbounded
distribution (`exponential`, `normal`, `lognormal`, `gamma`, `erlang`, `weibull`) is
refused with the example `{dist: uniform, min: 0s, max: <the window's length>}`. Allowing
them later, with a rule for draws outside the window, breaks no model.

`window.from + s` is a local time and becomes an instant by G1 (ADR-0037 §3):

- A start in the hour that spring skips happens at the instant of the change.
- A start in the hour that autumn repeats happens the first time the clock shows it.
- A window that a change shrinks to nothing takes no stop. Its draws are still made (§3),
  so later draws keep their place.

**The duration** is any distribution of ADR-0003, drawn as a cycle time is, in elapsed
time. A constant `0s` is refused, since it would be a stop of no time. A drawn zero takes no
stop. **A stop ends at its drawn end or at the end of its shift, whichever comes first.** A
planned stop belongs to its shift, and the time after the shift is `off` anyway. So a long
draw at the end of a day is cut, and the stop time the result shows is the time actually
stopped, which can be less than the mean of `duration` (§8).

**How many.** Each entry gives at most one stop in each occurrence of its shift. It happens
when a draw from its `chance` stream is below `chance`; with 100 % nothing is drawn.

| | C1. One per entry, with a chance; more entries for more stops | C2. A fixed count n per entry | C3. A count drawn from a Poisson rate |
| --- | --- | --- | --- |
| "A stop on about one day in three" (the brick plant's unscheduled hour) | `chance: 33%` | no | yes |
| Several stops in one shift, each with its own window and length | more entries | n with the same window and length | the same |
| Each stop's draws keep their place when another changes | yes: a stream per name (§3) | partly | no: a changed rate moves every later draw |
| Simple to read in a model and a trace | yes | yes | less |

**C1.** At most 65,535 entries in one pattern entry (the stop's index travels as a `u16`,
§6), and a name at most once per pattern entry. The same name in two pattern entries is the
same stop on other days, such as a cleaning on weekdays and on a shorter Saturday: the two
share streams (§3).

### 3. Random streams: one per calendar, stop name and purpose

A calendar with a random planned stop takes streams for it when the run starts, from
`Context::stream`, under its own component id (ADR-0013):

| Purpose | Taken when | Drawn |
| --- | --- | --- |
| `planned_stop/<name>/chance` | `chance` is below 100 % in some entry with this name | once per occurrence of an entry whose `chance` is below 100 % |
| `planned_stop/<name>/after` | `after` is absent (uniform) or not a constant in some entry with this name | once per occurrence of an entry whose `after` is random |
| `planned_stop/<name>/duration` | `duration` is not a constant in some entry with this name | once per occurrence of an entry whose `duration` is random |

One name can be constant in one pattern entry and random in another (a fixed cleaning on
Saturdays, a random one on weekdays). The entries share the name's streams, and **an
occurrence draws from a stream only when its own entry's value is random**. So the
Saturday's cleaning draws nothing, and the weekday's draws keep their order.

A stop name is in component-id form, so it holds no `/`, and no two purposes can be the
same. A distribution that consumes a varying number of draws (a `normal` truncated by
rejection, ADR-0013) uses only its own stream.

**When the draws are made.** At the instant a shift occurrence begins, the calendar draws
for each of its entry's planned stops, in written order: the chance, then `after`, then the
duration, each from its own stream, each only if it is random in this entry. Each of them
is drawn whether or not the stop happens, so the draws of one occurrence never depend on
another draw's value. For the shift that is
already under way when the run starts, they are drawn when the calendar starts. A shift that
a holiday cancels, or that a clock change drops (ADR-0037 §3), does not occur and draws
nothing.

What that buys:

- **Common random numbers.** A what-if that changes one stop's duration, chance or start
  (ADR-0038) leaves every other stream's draws in place. Each draw is made at the same
  moment of the calendar's own history, and that history does not depend on the line.
  (*Corrected 2026-12-08:* this said `--set
  components[0].pattern[0].planned_stops[3].chance=15%`, which ADR-0038 §7 does not allow:
  a `--set` path names a component by its id and then keys, never a place in a list. To
  change one stop, set the calendar's whole `pattern`, written out with that stop changed,
  or use a second model file. For `benchmarks/models/brick_line_calendar.yaml`, the old
  path's change (the first entry's `no-schedule` at 15 % instead of 30 %) is the
  benchmark's pattern with only that `chance` changed:

  ```sh
  taktsim validate benchmarks/models/brick_line_calendar.yaml --set 'components.one-shift.pattern=[{shift: day, days: [mon, tue, thu], from: "07:15", to: "15:30", planned_stops: [{stop: start-up-clean, window: {from: "07:15", to: "07:20"}, duration: {dist: lognormal, mean: 7.6min, sigma: 0.51}, chance: 64%, counts_as: loss}, {stop: clean, window: {from: "12:00", to: "15:20"}, after: {dist: triangular, min: 0s, mode: 150min, max: 200min}, duration: {dist: lognormal, mean: 22min, sigma: 0.84}, chance: 70%, counts_as: loss}, {stop: second-clean, window: {from: "12:00", to: "15:20"}, duration: {dist: lognormal, mean: 22min, sigma: 0.84}, chance: 21%, counts_as: loss}, {stop: no-schedule, window: {from: "13:00", to: "15:10"}, duration: {dist: lognormal, mean: 57.6min, sigma: 0.50}, chance: 15%}]}, {shift: day, days: [wed], from: "07:15", to: "15:15", planned_stops: [{stop: start-up-clean, window: {from: "07:15", to: "07:20"}, duration: {dist: lognormal, mean: 7.6min, sigma: 0.51}, chance: 64%, counts_as: loss}, {stop: clean, window: {from: "12:00", to: "15:05"}, after: {dist: triangular, min: 0s, mode: 135min, max: 185min}, duration: {dist: lognormal, mean: 22min, sigma: 0.84}, chance: 70%, counts_as: loss}, {stop: second-clean, window: {from: "12:00", to: "15:05"}, duration: {dist: lognormal, mean: 22min, sigma: 0.84}, chance: 21%, counts_as: loss}, {stop: no-schedule, window: {from: "13:00", to: "14:55"}, duration: {dist: lognormal, mean: 57.6min, sigma: 0.50}, chance: 30%}]}, {shift: day, days: [fri], from: "07:15", to: "15:00", planned_stops: [{stop: start-up-clean, window: {from: "07:15", to: "07:20"}, duration: {dist: lognormal, mean: 7.6min, sigma: 0.51}, chance: 64%, counts_as: loss}, {stop: clean, window: {from: "12:00", to: "14:50"}, after: {dist: triangular, min: 0s, mode: 120min, max: 170min}, duration: {dist: lognormal, mean: 22min, sigma: 0.84}, chance: 70%, counts_as: loss}, {stop: second-clean, window: {from: "12:00", to: "14:50"}, duration: {dist: lognormal, mean: 22min, sigma: 0.84}, chance: 21%, counts_as: loss}, {stop: no-schedule, window: {from: "13:00", to: "14:40"}, duration: {dist: lognormal, mean: 57.6min, sigma: 0.50}, chance: 30%}]}]'
  ```

  It is valid, with the same model and system hashes as the file with that one `chance`
  edited (checked 2026-12-08). The what-if then lists the whole `pattern` as its one
  change, since a list is compared whole, ADR-0038 §8.)
- **No other component's draws move.** Followers still draw at the same moments of their
  own history (ADR-0037 §5).
- **A model that draws nothing still draws nothing.** Planned stops with a constant start,
  a constant duration and a chance of 100 % take no stream, so the accuracy statement
  `no_random_draws` (ADR-0025) still holds for such a model.

**At time zero.** A follower learns at build whether it starts `off` (ADR-0037 §5), before
any draw. **So a stop that would begin at or before time zero is not taken.** Its draws are
made, but it writes nothing and stops nothing. This keeps a follower's first note true.
The cost is small:

- With a uniform or triangular start the chance of a stop beginning exactly at time zero is
  nil.
- A constant start at the shift's first instant is lost on the first day of a run that
  starts at that instant. Start the run earlier, at midnight say, to keep it.
- Runs usually leave out their first shift anyway (`except: [0]`, ADR-0037 §10).

### 4. With breaks, other stops, holidays and clock changes

Within a shift the calendar is in exactly one state:

| Calendar state | When |
| --- | --- |
| `break` | inside one of the shift's breaks |
| `planned_stop` | not in a break, and inside at least one planned stop that was taken |
| `working` | the rest of the shift |
| `off` | outside every shift, as ADR-0037 §4 says |

- **A break wins.** A stop that runs into a break keeps going in wall-clock time: the break
  shows as `break`, and if the stop is still under way when the break ends, the calendar is
  in `planned_stop` until the stop ends. A stop wholly inside a break changes no state, but
  its notes are still written (§6). Planned stop time is not lengthened by a break: a
  cleaning does not wait for lunch to finish.
- **Overlapping stops** are one stretch of planned stop, from the first one's start to the
  last one's end. Each stop still writes its own begin and end notes.
- **Holidays** cancel the shift and its stops (§3).
- **Clock changes** follow G1 for the window and the start (§2). Durations are elapsed
  time.

**What followers are told.** A follower's condition is one of three. The calendar works it
out at each boundary:

| Follower's condition | When |
| --- | --- |
| `off` | outside every shift; in a break; or in a taken stop that counts as planned downtime |
| `stopped` | otherwise, in a taken stop that counts as a loss (§5) |
| `working` | the rest of the shift |

So where they overlap, a break beats every stop, and a stop that counts as planned downtime
beats one that counts as a loss. The calendar sends one message for each change of
condition, to each follower in the order of ADR-0037 §6:

| From | To | Message |
| --- | --- | --- |
| `working` | `off` | `OffBegins`, as at a break |
| `off` | `working` | `OffEnds`, as at a break |
| `working` or `off` | `stopped` | `StopBegins` (new) |
| `stopped` | `working` | `StopEnds` (new) |
| `stopped` | `off` | `OffBegins` |

A calendar whose stops all count as planned downtime sends only `OffBegins` and `OffEnds`.
Its followers see a planned stop exactly as they see a break. Between `break` and such a
stop, or between the end of the night and such a stop at the shift's start, it sends
nothing, since the follower stays `off`.

**In `stopped` a follower does what it does in `off`.** Only the name of its state differs,
and with it how the time counts (§5):

- `work: pause | finish` decides what a cycle or changeover under way does when a planned
  stop begins (`OffBegins` or `StopBegins` from `working`), as at a break. Under `finish`
  the work under way runs on, and the follower enters the condition it was last told when
  the work ends.
- `repairs` and `failures` decide what a repair and the up-time clock do during the stop. A
  clock whose key says `pause` stands still while the state is `off` or `stopped`. Under
  `failures: pause` the stops lower the number of failures per day, as breaks do.
- A Source on the calendar holds its interval during the stop.
- Moving parts follow ADR-0037 §5 exactly: no new part is accepted or offered, and a
  standing offer is withdrawn.
- Between `off` and `stopped` nothing under way changes: the follower was not working, and
  still is not.

### 5. Its state, and how it counts in OEE: a choice per stop

The brick plant counts its cleaning as an availability loss and its unscheduled hour as
outside planned time (Context). ADR-0039 §1 defines planned time as the window less the
resource's own `off` time, and §2 counts every other non-`busy` moment of it as a loss. So
the question is what state a follower is in during a planned stop.

| | D1. Always `off`: every planned stop is planned downtime | D2. A key per stop, `counts_as`; a loss stop puts followers in a new state, `stopped` | D3. A key per stop; followers stay `off`, and the fold adds a loss stop's time back into planned time | D4. A loss stop puts followers in `down` |
| --- | --- | --- | --- | --- |
| The brick plant's OEE: cleaning a loss, the unscheduled hour not | no: both outside planned time, about 5 points of availability too high | yes | yes | yes |
| ADR-0039's planned time, read by hand from the resource's own `state_shares`: availability = `busy` ÷ (1 − `off`) | yes | yes: `stopped` is inside planned time and not `busy`, so a loss by §2 | no: needs the calendar's stops too, which ADR-0039 §1 rejected for T2 | yes |
| The fold (ADR-0039 §8) | no change | no change: `stopped` has no time role, so V1 counts it as a loss | a new cross-component rule | no change |
| Follower states and trace | unchanged | a state code in `MachineState` and `SourceState`, two new messages, only for a calendar with a loss stop | unchanged | unchanged, but a stop is read as a failure |
| `down`'s meaning (a failure, a repair running) | kept | kept | kept | lost: MTBF, repairs and a failure in a stop mix with cleaning |
| Size | none | a state in two enums, two messages, one key | a fold rule | none |

**D2.** A planned stop has a key **`counts_as`**:

- **`planned_downtime`**, the default: the followers are `off` during the stop. It lies
  outside planned time for OEE, setup share and availability, exactly as a break does
  (ADR-0039 §1).
- **`loss`**: the followers are in a new state, **`stopped`**, during the stop. `stopped`
  is inside planned time, and it is not `busy`, so ADR-0039 §2 counts it as an
  availability loss, as it counts `down` or `setup`. Setup share divides by the same
  planned time, so a loss stop lowers it slightly, as it would on the plant.

The default is `planned_downtime` because that is ISO 22400's planned downtime and
ADR-0039 §1's reading of a break. A model that leaves the key out gets D1, and its
followers' states, codes and trace are those of ADR-0037.

**Why a new state, not a rule in the fold (D3).** ADR-0039 chose a planned time that a
reader can work out from the resource's own `state_shares`: availability is `busy` ÷ (1 −
`off`). D2 keeps that. `stopped` is one more row, and it is one more loss beside `down`,
`setup`, `blocked`, `starved` and `idle`. D3 would hide a loss inside the `off` row, and
the fold would need the calendar's intervals for each resource. `down` (D4) would make
cleaning look like a failure.

**The state.** `stopped` comes in the state rule with `off`, first (it is below `break`
and below a downtime stop in §4's precedence, which decides between them): outside working
time,
the state is `off` or `stopped`, by the condition last told (§4), once no work under way
under `finish` is still running. So a machine that fails just before a loss stop is
`stopped` from the stop's start, not `down`. That is ADR-0037 §4's rule that planned time
is never counted as a failure. Transitions: every state may go to `stopped` and come from
it, `stopped` and `off` go to each other, and `stopped` never goes to `stopped`.

| Type | `STATES`, in row order | Note code of `stopped` |
| --- | --- | --- |
| Machine | `idle`, `busy`, `blocked`, `starved`, `down`, `setup`, `stopped`, `off` | 7 in `MachineState` (tag 9) |
| Inspection | `idle`, `busy`, `blocked`, `starved`, `down`, `stopped`, `off` | 7 in `MachineState`, as a Machine's |
| Source | `waiting`, `blocked`, `stopped`, `off` | 3 in `SourceState` (tag 10) |
| ShiftCalendar | `working`, `break`, `planned_stop`, `off` | 3 in `CalendarState` (tag 26) |

**`off` stays last.** ADR-0037 §1 says a type that follows a calendar ends its `STATES`
with `off`, and the registry refuses one that does not (`CatalogError::NoOffState`,
`taktsim-model`). That rule, the check and the error do not change. `stopped` goes just
before `off` in the three standard types. The codes keep their numbers (`off` stays 6 and
2, `stopped` takes 7 and 3), since codes are not row positions: the fold learns a state by
its name (`MessageFact::State`), and an Inspection already lists `off` sixth with code 6.

**Rows only where the component can enter the state.** ADR-0037 §4's rule L2 ("one row per
state its component can enter") now drops up to two names from a follower and one from a
calendar, by name rather than from the end:

| Component | Drops |
| --- | --- |
| a follower on no calendar | `off` and `stopped` |
| a follower whose calendar has no stop with `counts_as: loss` | `stopped` |
| a follower whose calendar has one | nothing |
| a calendar without `planned_stops` | `planned_stop` |
| a calendar with them | nothing |

`Roles::states_of` (`taktsim-components`) is that rule. Today it returns a slice of
`STATES` without its last name; it becomes the list of `STATES` without the dropped names,
in `STATES` order, which the fold (`taktsim-run`'s `Places`, then `PlaceSpec::states`, a
count) and `compare`'s check of `states` (ADR-0036 §3) read as now. To know a calendar's
stops it reads the calendar's entry in the document, through the domain, as
`D::calendars` (ADR-0037 §8) already reads its shifts. Every result of a model without
planned stops keeps its bytes, since the dropped names are exactly those it could not
enter.

**A type without `stopped`.** A type written outside the project may follow a calendar
and not name `stopped`. It cannot follow a calendar with a loss stop: the model is refused
at load, `model.not_allowed` at `shifts[i].applies_to[j]` ("type `<T>` has no state
`stopped`"), with the example `counts_as: planned_downtime` (§11). Its `STATES` still end
with `off`, so it registers as today.

**The calendar's own state** is `planned_stop` for every taken stop, whatever it counts as
(§4). A reader who needs the split reads the followers' `off` and `stopped` rows.

### 6. Trace

The calendar keeps its single timer (`CalendarTick`, ADR-0037 §6). A stop's begin and end
are boundaries like any other: the calendar schedules its next tick at the earliest
boundary of shifts, breaks and taken stops. The trace gains two messages and two notes,
added to `taktsim-components/3` (ADR-0035 §6) and numbered from the next free tag when this
lands (29 to 32 if no other track took them; 28 is ADR-0039's):

| Tag | Message | Kind | Priority | Fields | `message_name` |
| --- | --- | --- | --- | --- | --- |
| 29 | `StopBegins` | message, calendar → resource | 2 | none | `stop_begins` |
| 30 | `StopEnds` | message, calendar → resource | 2 | none | `stop_ends` |
| 31 | `PlannedStopEdge` | note | never delivered | entry u16 (its entry in `pattern`), stop u16 (its index in that entry's `planned_stops`), begins u8 (1 when it begins, 0 when it ends) | `planned_stop_edge` |
| 32 | `PlannedStopName` | note, one per planned stop at start, after the `ShiftName` notes | never delivered | entry u16, stop u16, name text | `planned_stop_name` |

`StopBegins` and `StopEnds` take ADR-0037 §5's place among messages at one instant, with
`OffBegins` and `OffEnds` (priority 2). A calendar sends them only if it declares a stop
with `counts_as: loss`.

**`CalendarState`** (tag 26) gains state code **3, `planned_stop`**, which, like `working`
and `break`, has a shift. The decoder refuses `planned_stop` without a shift, and refuses a
`begins` flag other than 0 or 1.

**`MachineState`** (tag 9) gains code **7, `stopped`**, and **`SourceState`** (tag 10) code
**3, `stopped`**. As for `off`, the decoder refuses a `MachineState` of `stopped` with units
in cycle other than 0 or with a setup variant. For each follower the messages follow §4's
table: `StopEnds` only after `StopBegins`, `OffEnds` only while the calendar's last message
to it was `OffBegins`. Property tests read this from the trace.

**What a taken stop writes.** It writes a begin note at its start and an end note at its
end (its drawn end, or the shift's end). It writes them even when a break covers part or all
of it, so `trace query` finds every stop the run drew. A stop that is not taken writes
nothing: a chance that failed, a zero duration, a window shrunk to nothing, a stop at or
before time zero, or a stop that begins at its shift's end, which the cut leaves with no
time. The last can happen by a draw at the end of a window that ends with its shift, or by
G1; a constant `after` that always does it is refused at load (§11). Notes at one instant
come in this order: end notes, then begin notes, then the `CalendarState` note.

**Finding stops in a trace.** `stop_begins` and `stop_ends` are messages to followers, sent
only for loss stops, and once per follower. To find every stop the run took, of either
kind, query `planned_stop_edge`; its `entry` and `stop` name the stop, through
`planned_stop_name`.

**What does not change.** A calendar without `planned_stops` writes no new record, no new
code and no new tag. The canonical text, model and system hashes, run ids, records, stream
hashes and result documents of every model without planned stops stay byte for byte,
including the golden traces of M16 (`two_shifts_with_breaks`). The test
`models_without_planned_stops_keep_their_bytes` pins this. A model whose stops all count as
planned downtime adds tag 31 and 32 notes and code 3, but no follower record changes.

### 7. Runtime invariants

Added to ADR-0037 §7's row for ShiftCalendar:

- each taken stop begins inside its window, as G1 places it, and after time zero;
- it ends no later than its shift's end, and its length is the drawn duration or the rest
  of the shift;
- the calendar's state is `planned_stop` exactly when it is in no break and in a taken stop
  of the current shift;
- the condition it last told each follower is the one §4's table gives now.

Added to ADR-0037 §7's rows for Machine, Inspection and Source: what holds while `off`
holds while `stopped` (no cycle or changeover timer runs; a Source's interval does not run
and `created` does not move).

### 8. KPIs per shift

- **The calendar's `state_shares`** gains the row `planned_stop`, after `break`, only for a
  calendar that declares `planned_stops`. ShiftCalendar's `STATES` become `working`,
  `break`, `planned_stop`, `off`. A calendar without planned stops lists the other three, by
  ADR-0037 §4's rule L2 as §5 extends it, so its results keep their bytes.
- **A follower's `off` row** includes its stops that count as planned downtime, as it
  includes breaks. Its **`stopped` row**, present only when its calendar has a loss stop
  (§5), holds the stops that count as a loss.
- **Per shift** (ADR-0037 §8), the same rows are folded over each shift's window. ADR-0037's
  identity becomes: a calendar's `working`, `break` and `planned_stop` shares of a shift sum
  to one.
- **OEE and setup share** need no new rule. A stop that counts as planned downtime is
  `off`, outside planned time; one that counts as a loss is `stopped`, inside it and not
  `busy`, so a loss (§5, ADR-0039 §1, §2). A follower's availability is still `busy` ÷ (1 −
  `off`) from its own `state_shares`.
- **No new KPI.** A count of stops per name, or the stopped time per name, can be read
  from the trace (`trace query` on `planned_stop_edge`). A `planned_stops(<calendar>)` KPI
  can come later, additively, if M19 or a comparison needs it.

The shares are exact over each window, as every state share is (ADR-0025). Across
replications a shift's `planned_stop` share has its own interval (ADR-0037 §8). Unlike a
break, a planned stop varies, so its share has a spread.

### 9. `compare`

**No new key and no new rule.** A plant's code for a planned stop maps, in a check's
`states`, to the follower's `off` when the model's stop counts as planned downtime, as a
break code does (ADR-0037 §10), and to `stopped` when it counts as a loss. What changes is
the outcome:

- A model whose planned time off comes from random stops has a spread in its `off` (or
  `stopped`) share, so `compare` can judge it, where a fixed break gave `not_judged`
  (`no_spread`).
- A plant's "no production scheduled" code, which the reality check had to put in
  `ignore_codes`, can now map to `off` too when the model has a stop for it, so the
  measured and simulated shares are over the same time.

`state_shares(<calendar>)` with its `planned_stop` row can be compared like any state share
(ADR-0036 §3), for a plant that logs its stops apart from the station's states.

For an `oee` check, the comparison's `assumes` gains a line when the model has planned
stops (ADR-0039 §10): "planned stops are outside planned time, except those that count as
a loss: <names> (ADR-0041 §5)", the names listed, or "none".

Two points the reality check found are left to their own issues and not decided here:

- a value without spread fails the comparison (ADR-0036 §7);
- two plant codes cannot name one state (ADR-0036 §3).

### 10. The brick line, worked

**The fit.** The vocabulary's numbers come from the stop log of the fit weeks (33 days).
The stops are split by kind and by time of day:

| Stop in the log | Stops | Days with one | Starts | Mean, σ of the log | In the model |
| --- | --- | --- | --- | --- | --- |
| cleaning and quality control before 08:00 | 22 | 21 | 07:15 to 07:20 | 7.6 min, 0.51 | `start-up-clean`, chance 21/33 = 64 % |
| cleaning and quality control from 08:00 | 30 | 23 | mostly 12:10 to 15:17 (from 09:05) | 22.0 min, 0.84 | `clean`, chance 23/33 = 70 %; `second-clean` 7/33 = 21 % for the days with two |
| no production scheduled, afternoon | 11 | 10 | 13:09 to 15:04 | 57.6 min, 0.50 | `no-schedule`, chance 10/33 = 30 % |

One unscheduled stop of 3 h 17 min on a morning is left out. It is the kind of time off
decided on the day that the reality check's G2 names (a dated exception), not a daily
pattern. **Modelling the afternoon's "no production scheduled" as a random stop is a
choice.** On the plant it is decided on the day, a dated fact (G2), and a dated exception
would reproduce the measured days exactly. A random stop instead says how often and how
long such time comes, which is what a model of future weeks needs, and what this ADR can
offer before G2 is designed. `clean` uses a `triangular` start, peaking at 14:30, to say "mostly late in the
afternoon". The others begin uniformly in their windows.

**Expected planned stop time a day**, before stops are cut at the shift's end and overlaps
are merged:

| Stop | Chance × mean duration |
| --- | --- |
| `start-up-clean` | 0.64 × 7.6 = 4.9 min |
| `clean` | 0.70 × 22.0 = 15.4 min |
| `second-clean` | 0.21 × 22.0 = 4.6 min |
| `no-schedule` | 0.30 × 57.6 = 17.3 min |
| **total** | **42.2 min** |

The plant's figure is 25.1 minutes of cleaning and quality control plus 17.5 of afternoon
unscheduled time, 42.6 minutes. The model's will be a little lower, since a `no-schedule`
stop drawn late for an hour is cut at the shift's end. Of the model's 42.2 minutes, 24.9
count as a loss (the three cleanings) and 17.3 as planned downtime, as the plant counts
them.

**One day in the run.** At 07:15 on a Monday the shift begins, and the calendar draws for
its four stops. Say `start-up-clean` happens with 6 minutes from 07:17, `clean` happens at
14:41 for 19 minutes, and the other two do not happen.

- 07:15: the calendar goes from `off` to `working`, writes its note and sends `OffEnds`.
  The extruder starts its paused cycle.
- 07:17: `PlannedStopEdge` begins; the calendar goes to `planned_stop` and, since the stop
  counts as a loss, sends `StopBegins`. The extruder becomes `stopped`. Under `work: pause`
  it pauses its cycle; under `failures: pause` its up-time clock stops.
- 07:23: `PlannedStopEdge` ends; the calendar goes to `working` and sends `StopEnds`.
- 14:41 to 15:00: the same, for `clean`.
- 15:30: the shift ends: `OffBegins`.

That day the extruder is `stopped` for 25 minutes inside its shift. On another day it may
be stopped for 6 minutes, or for 50; and on a day with `no-schedule` it is also `off` for
about an hour.

**What `compare` then says.** The plant's code for cleaning and quality control maps to the
extruder's `stopped`; its codes for no production scheduled and for the time after the
shift map to `off`. Today the converter must write those last two as one code, because of
the issue in §9. The model's `stopped` and `off` shares now differ from replication to
replication, so `compare` judges them instead of failing on `no_spread`. And the
unscheduled hour is in both the model and the data, so the model no longer works through
the afternoons the plant had nothing scheduled, the main cause of its 7 % excess of good
pieces (reality check, §3).

**What OEE then says.** The extruder's planned time is the shift less its breaks and its
`no-schedule` stops, as the plant's is. Cleaning is a loss inside it, as the plant counts
it. So the model's availability can be checked against the plant's daily figure with the
same convention. With D1 it would have been about 5 points high (25 minutes of cleaning in
a shift of about 490).

### 11. Validation errors

Each with its path, what was found, what is allowed and one valid example (principle 2). No
new error type.

| Path | Found | Type | Allowed, with the example |
| --- | --- | --- | --- |
| `components[i].pattern[j].planned_stops` | not a list; empty; more than 65,535 entries | `model.wrong_type`, `model.too_few`, `model.not_allowed` | one entry, as in the vocabulary |
| `…planned_stops[k]` | not a mapping; a key missing; an unknown key | `model.wrong_type`, `model.missing_field`, `model.unknown_field` | `{stop: clean, window: {from: "12:00", to: "15:20"}, duration: 20min}` |
| `…planned_stops[k].stop` | not of the component-id form; longer than 255 bytes | `model.invalid_id` | `clean` |
| `…planned_stops` | a name twice in one pattern entry | `model.repeated` | each name once; another name for a second stop, such as `second-clean` |
| `…planned_stops[k].window.from`, `.to` | unquoted; not `HH:MM` | as ADR-0037 §11 | `"12:00"` |
| `…planned_stops[k].window` | `from` equal to `to`; outside its shift | `model.not_allowed` | a window inside the shift, built from its times |
| `…planned_stops[k].after` | an unbounded distribution | `model.not_allowed` | `{dist: uniform, min: 0s, max: <the window's length>}` |
| `…planned_stops[k].after` | a constant, or a `max`, above the window's length | `model.not_allowed` | the window's length, which the message gives |
| `…planned_stops[k].duration` | not a distribution; a constant `0s` | `model.wrong_type`, `model.not_allowed` | `20min` |
| `…planned_stops[k].chance` | not a share; 0 or less; above 100 % | `model.wrong_type`, `model.not_allowed` | `30%` |
| `…planned_stops[k].counts_as` | another word | `model.unknown_value` | `planned_downtime`, `loss` |
| `…planned_stops[k].after` | a constant that puts the start at its shift's end (`window.to` is the shift's end and the constant is the window's length), so the stop never has time | `model.not_allowed` | a constant below the window's length |
| `shifts[i].applies_to[j]` | a component whose type has no state `stopped`, on a calendar with a stop that counts as a loss | `model.not_allowed` | `counts_as: planned_downtime` on that calendar's stops |

Every rule that refuses can be relaxed later without changing a model that loads.

### 12. Hashes, schema, `describe`, `render`

- A new optional key of a component type: when absent it is left out, so no canonical text,
  hash or run id moves. In a model it sits in `components`, so it is in the system hash, as
  every component key is (ADR-0020 §8). The model format stays `"1.0"`.
- **A written default stays written** (ADR-0022 §1, N1). `counts_as: planned_downtime`,
  `chance: 100%` and `after: {dist: uniform, min: 0s, max: <the window's length>}` each
  give a different canonical text, model hash and system hash from the same stop without
  that key. The draws and the results are the same: the absent `after` is defined as
  exactly that uniform distribution and draws from the same stream, an absent `chance`
  and a written 100 % both take no stream, and the two `counts_as` act alike. The test
  `written_default_is_part_of_the_hash` (ADR-0022's) gains these three cases.
- **`planned_stops` keeps its written order**, as `pattern` does (ADR-0037 §2): a stop's
  index is in tag 31, and the draws of an occurrence follow it (§3).
  Reordering two stops gives another model, with another hash and other draws.
  (*Corrected 2026-12-08:* this also put the index "in a `--set` path"; a `--set` path
  has no list indexes (ADR-0038 §7), so one stop is changed by setting the calendar's
  whole `pattern`, as §3 shows.)
- `schemas/model/1.0.json`, the result schema (the rows `planned_stop` and `stopped` in its
  description) and `describe.json` regenerate in the same change as the types (CLAUDE.md).
- `render`: no change. A calendar's box has no summary (ADR-0037 §12).
- `trace query`: `Domain::MESSAGES` gains `stop_begins`, `stop_ends`, `planned_stop_edge`
  and `planned_stop_name`; the `state` enumeration gains `planned_stop` and `stopped`.

## Amendments

Written where they belong, each marked "Amended by ADR-0041", in this pull request:

1. **Spec §4**, `shifts:` and the ShiftCalendar row: planned stops at varying times, in a
   pattern entry; the state shares row: `stopped`; the OEE row: a stop that counts as a
   loss is inside planned time.
2. **Spec §11**, the v0.2 row: a minimal planned stop at varying times (owner, 2026-12-07).
3. **ADR-0022** §5: the state `stopped`, with `off`, and its transitions; §9: tags 29 to 32,
   `CalendarState` code 3, `MachineState` code 7, `SourceState` code 3.
4. **ADR-0025** §2: the calendar's `planned_stop` row, only for one with planned stops; a
   follower's `stopped` row, only when its calendar has a loss stop.
5. **ADR-0033** §1, §2: the message names and the states.
6. **ADR-0037**: §1, a follower's `STATES` still end with `off`, may name `stopped` before
   it, and a type without `stopped` cannot follow a calendar with a loss stop; §2, planned
   stops beside breaks (no longer "breaks that float: not now");
   §4, the calendar's state `planned_stop` and the followers' `stopped`; §5, a calendar with
   a random planned stop takes streams, and no other draw moves; a `pause` clock stands
   still while `off` or `stopped`; §6, tags 29 to 32 and the codes; §7, the invariants; §8,
   the rows and the identity of a shift's shares; §10, a check's `states` may map a code to
   `stopped` where the component can enter it.
7. **ADR-0036** §3: `states` may map a code to `stopped`, only for a component whose
   `states_of` lists it.
8. **ADR-0039** §1: a planned stop is planned downtime, like a break, unless it counts as a
   loss; §2: `stopped` among the losses; §10: the `assumes` line; its open point
   "conventions as keys" gains that a planned stop can be a loss (this ADR).

## Tests

| Test | Kind | What it proves |
| --- | --- | --- |
| `a_resource_is_off_exactly_when_its_calendar_says`, extended | proptest, ADR-0037's B7 generator with 0 to 3 planned stops per entry (windows on a 5-minute grid, with and without breaks inside, overlapping, starting at the shift's start; constant, uniform and triangular starts; chances of 30 to 100 %) | **B7** with stops, from the trace alone, with `counts_as` drawn per stop: under `work: pause` each follower's `off` and `stopped` intervals together equal its calendar's `break`, `planned_stop` and `off` intervals, and it is `stopped` exactly when §4's table says; under `finish` they lie inside them. Each taken stop's notes lie inside its window and shift (§7) |
| `planned_stops_follow_their_streams` | unit, fixed seed | each stop's start, duration and chance equal the values computed in the test from `Stream::new(seed, StreamKey::new("one-shift", "planned_stop/clean/after"))` and its siblings, with no shared code |
| `changing_one_stop_moves_no_other_draw` | unit | a changed `duration` of `clean` leaves every other stop's notes, and every follower's drawn cycle and repair times, in place |
| `constant_stops_draw_nothing` | unit | a model whose stops are all constant with chance 100 % takes no stream, and its accuracy is `no_random_draws` |
| `chance_is_the_share_of_shifts` | statistical, fixed seeds | over 10,000 shifts with `chance: 30%`, seed 11,000,001, the number of stops lies within 3,000 ± 4 standard errors (2,817 to 3,183) |
| `a_stop_is_cut_at_its_shift_end`, `a_zero_draw_takes_no_stop`, `a_holiday_draws_nothing`, `a_stop_at_its_shift_end_is_not_taken` | unit | §2, §3, §6 |
| `a_constant_entry_draws_nothing_from_a_shared_name` | unit | §3: a name constant on Saturdays and random on weekdays; the weekday draws equal those of a model without the Saturday entry |
| `written_default_is_part_of_the_hash` (ADR-0022's), extended; `planned_stops_keep_their_order` | unit | §12: written `counts_as: planned_downtime`, `chance: 100%` and the uniform `after` each change the model and system hashes and leave the trace's records equal; two stops swapped give another hash |
| `states_of_drops_by_name`, `a_type_without_stopped_is_refused_with_a_loss_stop` | unit | §5's table for each case; a test type ending with `off` and without `stopped` registers, and is refused at load only on a calendar with a loss stop |
| `a_stop_at_time_zero_is_not_taken` | unit | §3: no note, no `off`, and the next day's stop is where the same seed puts it without the rule |
| `a_break_wins_and_a_stop_runs_through_it`, `overlapping_stops_are_one_stretch` | unit, constant times | §4's state table, by hand |
| `a_stop_at_the_shift_start_sends_nothing` | unit | between the night's `off` and a stop at 07:15 the follower gets no `OffEnds` |
| `the_spring_change_moves_a_start` | unit | §2's G1: a start in the skipped hour at the change |
| `finish_runs_into_a_planned_stop`, `failures_pause_in_a_planned_stop` | unit | §4: the keys act as at a break |
| `kpis_per_shift_with_planned_stops_by_hand` | unit, constant times | the calendar's `working`, `break` and `planned_stop` shares of each shift by hand, summing to one; a follower's `off` and `stopped` |
| `a_loss_stop_overlapping_a_downtime_stop` | unit, constant times | §4's table: a `loss` stop inside a `planned_downtime` stop and a break; the messages `StopBegins`, `OffBegins`, `StopEnds` in that order; no `OffEnds` while `stopped` |
| `stops_count_in_oee_as_declared` | analytical, constant times (M18's code) | availability = `busy` ÷ (window − `off`) by hand: a `planned_downtime` stop outside planned time, a `loss` stop inside it and a loss; setup share over the same time; the `assumes` line in an `oee` comparison |
| `a_model_without_loss_stops_keeps_its_follower_bytes` | unit | stops that all count as planned downtime: no `stopped` row, no tag 29 or 30, follower records as with a break at the same times |
| `compare_judges_a_share_with_stops` | `taktsim-run/tests/compare.rs` | plant codes mapped to `off` and `stopped` against a model with random stops are judged, not `no_spread` |
| `models_without_planned_stops_keep_their_bytes` | every golden case and reference model, M16's included | §6's last paragraph |
| `tags_29_to_32_round_trip`, `calendar_state_3_needs_a_shift`, `begins_is_0_or_1`, `stopped_holds_no_cycle` | unit | the decoder |
| `brick_line_calendar` | `insta` golden trace | the vocabulary's calendar with the extruder over one week of `benchmarks/models/`, seed 1 |
| the malformed corpus, one case per row of §11; `schema_contract` | schema contract | **B2** for `planned_stops` |

**Said beforehand:** if `chance_is_the_share_of_shifts` falls outside its limits, the draw
rule is wrong and this ADR is revised. The seed and limits do not change to make it pass.

## Consequences

- An agent can say that a station is cleaned once or twice a day at varying times, and is
  idle for an hour on one day in three for lack of orders. Its planned time off then varies
  as the plant's does.
- `compare` can judge planned time off, and the reality check's model can drop its fixed
  break. It is updated once this code lands: a follow-up to PR #126.
- `taktsim-components`: `planned_stops` in ShiftCalendar, its draws and streams, the
  calendar's state `planned_stop`, the followers' `stopped`, tags 29 to 32, the invariants,
  and `Flow::check`'s rules of §11. Machine, Inspection and Source handle `StopBegins` and
  `StopEnds` as `OffBegins` and `OffEnds`, entering `stopped`. Buffer and Sink never follow
  a calendar, so they refuse the calendar's messages as unexpected today (`buffer.rs`,
  `sink.rs`); the two new messages join that arm, refused the same way. `Roles::states_of`
  drops names as §5's table says, and returns a list instead of a slice of `STATES`.
- `taktsim-run`: `Places` (`facts.rs`) and `KpiSpec.states` (`metrics.rs`) hold that list
  instead of a static slice; the fold and `compare` read it as now. `taktsim-stats`, `taktsim-model`, `taktsim-core` and the trace
  format do not change: `CatalogError::NoOffState` and the registry's check stay as they
  are (§5). M18's time roles give `stopped` no role, so it is a loss.
- `taktsim-components` 0.2.0 was already a breaking release (ADR-0037). The `Stopped`
  variants of `MachineState` and `SourceState` (so `MachineState::ALL` has 8 entries and
  `SourceState::ALL` 4, with `Off` moved to the end after `Stopped`), `CalendarState::PlannedStop`
  (`CalendarState::ALL` 4, `Off` last), the four `FlowMessage` variants and the new signature
  of `Roles::states_of` are among those breaks.
- The Try it page's M16 step may show a planned stop; that is the code PR's choice.
- **Order of work.** The code can land before M18's. M18's ADR-0039 rule needs no change
  for it.

## One-way doors

None ships before the v0.2 release; the cost below is after it.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| `planned_stops` in a pattern entry, with `stop`, `window`, `after`, `duration`, `chance`, `counts_as`; one stop per entry and occurrence; a name once per entry | every model with planned stops | a format change; new keys are free | malformed corpus, `schema_contract` |
| A window holds the stop's start, inside its shift, from its start allowed; G1 for the start; elapsed durations; a stop cut at its shift's end | every result of such a model | every such result | `the_spring_change_moves_a_start`, `a_stop_is_cut_at_its_shift_end` |
| Bounded starts only (constant, uniform, triangular); uniform by default | which models load; every result | relaxing is free; changing the default changes results | malformed corpus |
| Streams `planned_stop/<name>/{chance,after,duration}` under the calendar's id, shared by every entry with the name; drawn at each occurrence's start in written order, each one that is random in that entry, whether or not the stop happens; nothing for a constant or at a cancelled shift | every result of such a model; every what-if over one | every such result | `planned_stops_follow_their_streams`, `changing_one_stop_moves_no_other_draw`, `a_constant_entry_draws_nothing_from_a_shared_name` |
| Written defaults stay written (N1) for `counts_as`, `chance` and `after`; `planned_stops` keeps its written order | every model and system hash and run id of such a model (*Corrected 2026-12-08:* this also listed its `--set` path, but a `--set` path has no list indexes, ADR-0038 §7; see §3) | every such hash and run id | `written_default_is_part_of_the_hash`, `planned_stops_keep_their_order` |
| A stop at or before time zero is not taken | the first day of every such run | every such result | `a_stop_at_time_zero_is_not_taken` |
| `counts_as: planned_downtime \| loss` per stop, `planned_downtime` by default; followers `off` during a downtime stop and `stopped` during a loss stop; a downtime stop beats a loss stop where they overlap | every OEE, setup share and state share of such a model | every such result; changing the default changes every model that leaves the key out | `stops_count_in_oee_as_declared`, `a_loss_stop_overlapping_a_downtime_stop` |
| The follower state `stopped`: codes 7 (`MachineState`) and 3 (`SourceState`), just before `off` in `STATES`, first in the rule with `off`, its row only with a loss stop; it behaves as `off` | every trace, result and saved `state == 'stopped'` filter with loss stops | a new message format; every such result | B7 proptest, decoder tests |
| The contract for a type that follows a calendar: `STATES` still end with `off` (`NoOffState` unchanged); `stopped`, if named, is entered only in loss stops; a type without it cannot follow a calendar with one (load error); `states_of` drops names by §5's table and returns a list | every component type written outside the project, and every reader of `states_of` | a breaking change for such types and readers | `states_of_drops_by_name`, `a_type_without_stopped_is_refused_with_a_loss_stop` |
| The calendar's state `planned_stop` (code 3), below `break` in precedence, after `break` and before `off` in `STATES`; its row only for a calendar with stops | every trace, result and saved filter with stops | a new message format; every such result | golden trace, decoder tests |
| Rust API: `MachineState::Stopped`, `SourceState::Stopped`, `CalendarState::PlannedStop`, the `ALL` lengths (8, 4 and 4) and order (`Off` last), `FlowMessage::{StopBegins, StopEnds, PlannedStopEdge, PlannedStopName}`, `Roles::states_of` returning a list | every client of `taktsim-components` | a breaking release; these enums are not `#[non_exhaustive]` (no-wildcard rule) | doc tests, `cargo semver` at the release |
| Tags 29 `StopBegins`, 30 `StopEnds`, 31 `PlannedStopEdge` and 32 `PlannedStopName`, their fields and names | every trace and query with stops | a new message format | `tags_29_to_32_round_trip`, `every_message_name_is_listed` |

## Readings and disagreements

| # | What | Where | Resolution |
| --- | --- | --- | --- |
| 1 | ADR-0037 §2 lists "breaks that float" under "not now" | ADR-0037 §2 | a planned stop is that, and more: a random start, duration and chance; amendment 6 |
| 2 | ADR-0037 §5: "a calendar takes no stream" | ADR-0037 §5 | true for a calendar without random stops; with them it takes its own, and no other component's draws move; amendment 6 |
| 3 | "Planned" means decided in advance, yet the time is random here | owner's wording, ISO 22400 | planned as in planned downtime: the plant intends the stop and does not count it as a failure; the model knows its pattern, not its day. OEE treats it as ISO's planned downtime unless the model says it counts as a loss (§5) |
| 4 | The brick plant counts cleaning as an OEE loss, its unscheduled hour not | the plant's data, ADR-0039 §1 | each stop says how it counts (`counts_as`, §5); planned downtime by default, as ADR-0039 §1 reads a break |
| 5 | ADR-0039 §1: availability can be read from the resource's own `state_shares` | ADR-0039 §1 | kept: a loss stop is its own state, `stopped`, not a rule in the fold (§5) |
| 6 | Maintenance is v0.6 | roadmap, owner (2026-12-07) | a planned stop has no machine counter, crew or spare part; it is a pattern in the calendar, the owner's "small" version. A planned stop on a Machine by operating hours stays in v0.6 |
| 7 | ADR-0037 §1: a follower's `STATES` end with `off`, and `states_of` drops only that last name | ADR-0037 §1, §4; `run.rs` | `off` stays last and the check stays; `stopped` goes before it, and `states_of` drops by name (§5); amendment 6 |

## Open points

- **Stops per group of followers** (L2), as a key on a `shifts:` entry. Additive.
- **Breaks as a loss** (ADR-0039's open point) could reuse `stopped`, with a key on a
  break. Additive.
- **A planned stop on a Machine by operating hours or counts**: maintenance, v0.6 (owner,
  2026-12-07).
- **Unbounded start distributions**, with a rule for draws outside the window. Additive.
- **A count drawn per shift** (C3) and **a stop per day rather than per shift**. Each
  additive.
- **A `planned_stops(<calendar>)` KPI**, counts and times per name. Additive.
- **Time off known only afterwards** (the reality check's G2: dated, part-day exceptions
  and overtime). It is a different thing, a dated fact rather than a pattern, and stays
  separate.

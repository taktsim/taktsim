# ADR-0074: What is different on one date, and who is missing

- Status: accepted (2027-01-02, PR #376 and, for §6, PR #377)
- Blocks: M46
- Amends: spec §4, §14; ADR-0020 §8; ADR-0037 §2, §3, §7; ADR-0068 §3, §6, §7

## Context

"On Friday we close at twelve." "On Tuesday one fitter is missing." The comparison with a real line
missed this most. A calendar knows only whole holidays, and a group always has all its people. And
who is ill is missing on days that nobody can state beforehand.

Spec §4 put such exceptions inside the calendar, and so in the system hash (ADR-0020 §8), which from
v0.6 decides whether a fitted model is still valid. Next week's exceptions do not make another line.

## Decision

### 1. In the model

```yaml
exceptions:
  - {date: "2026-03-06", calendar: two-shift, shift: early, to: "12:00"}
  - {date: "2026-03-06", calendar: two-shift, shift: late, closed: true}
  - {date: "2026-03-07", calendar: two-shift, shift: early, extra: true, breaks: []}
  - {date: "2026-03-03", group: fitters, missing: 1}
```

- **A section of its own, as `orders` is (ADR-0056 §1): in the model hash, not in the system hash.**
  `holidays` stay in the calendar. The main file only holds it, and `--set` does not reach it.
- An entry is about a `calendar` or a `group`. With `calendar`: `closed: true`; or other hours, with
  one or more of `from`, `to`, `breaks` and `extra: true`. With `group`: `missing`, from 0 to all of its people.
- `shift` names the shift. Only `closed` and `missing` may leave it out; they are then about every
  shift of the date. A switch is `true` or not written.
- One entry per date, calendar or group, and shift. Their order has no meaning: normalized, they are
  sorted. At most 65,535. Dates outside the run are allowed, so that one list serves many runs; if all are, `validate`
  and `run` warn of it (`model.exceptions_outside_run`).
- A model with exceptions needs `experiment.start`.

### 2. Other hours

- **A shift belongs to the date it usually starts on,** as in ADR-0037 §2, also where its exception
  begins after midnight. What is not written is as usual.
- In a shift over midnight, a `from` before the usual end is on the day after. `to` is the first such
  time after the start.
- Written `breaks` are all breaks of that shift, strictly inside it. Otherwise the usual ones hold, cut
  to the new hours. Planned stops keep their usual window, and one takes place only if it begins
  within the new hours.
- `extra` adds a shift on a day without it, a holiday too, with the hours of the first entry of the
  pattern that has its name. It does not change what the pattern says for other days.
- A shift with other hours may touch another and not overlap it. To move a boundary, both shifts get an entry.
- Everything that follows the calendar follows its exceptions: stations, Sources, people, the
  shifts of the results, `periods` in `compare`, and the planned time of OEE.

Refused, each with a date or an entry that would do: a date on which the shift does not start, `extra`
on one on which it does, and other hours for a name that starts twice that day.

### 3. When the clock changes

Nothing special: the times of an exception are local times as all others are, and G1 of ADR-0037 §3
holds. `to: "02:30"` in the night that skips from 02:00 to 03:00 is the instant of the change; in the
night that repeats the hour it is the first 02:30. So an exception that writes the usual hours changes nothing.

### 4. People who are missing

- **They are missing from the start of a shift to the start of the next one,** so overtime after a
  shift is done by those who are there. A group that follows no calendar counts from midnight to midnight.
- People are counted, not named (spec §4). The model says how many are missing, never who.
- If more are on a task than will be there, `work` decides, as at the end of a shift (ADR-0068 §3):
  with `finish` they finish it and are missing then; with `pause` the task that came last loses its
  people first, and keeps its place and the time it has left.
- A task that needs more people than are there waits. That is no error, as the next shift may have them;
  and a run that ends before they are back did not stall.

### 5. Trace and results

| Tag | Message | Priority |
| --- | --- | --- |
| 79 | `PresenceDue`: a group to itself, when the number changes | 2 |
| 80 | `PeopleThere`: group to the one that gives out people, with how many are there and whether the others leave | 2 |

- `PersonState` gains `missing`, code 4: working time, and not there. Outside it everybody is `off`.
  The last numbers of those who are free are marked, as the first ones are sent to tasks.
- `state_shares(<group>)` has `missing` if the model has an exception or a share for that group.
- The message format stays `taktsim-components/4`. A model with neither keeps every byte of its trace,
  its hashes and its results.
- Checked at every event: as many are marked `missing` as the model says, but for those who finish a
  task; and nobody else is free.

### 6. Missing by chance

```yaml
- {id: fitters, type: Operator, people: 4, missing: 6%}
- {id: loaders, type: Operator, people: 4, missing: {share: 6%, shifts: 3}}
```

- `share`, from 0 % to 90 %, is how many are missing over many shifts. `shifts`, 1 to 500, is how many
  shifts of the group's calendar in a row somebody stays away on average. Without it each shift is
  drawn on its own.
- **Each person draws once for each usual shift, from a stream of their own, `missing/<number>`.** In the
  first shift they are missing with chance *s*. After one in which they were missing they still are
  with 1 − 1/*L*, and after one in which they were there they are missing with *s* / (*L* (1 − *s*)),
  where *L* is `shifts`; without it both are *s*. So the share holds in every shift, also the first, and
  one person more changes nothing for the others. *L* is at least *s* / (1 − *s*), or it is refused.
- The draws say how many are missing, not who: §4 holds, and the last numbers are marked.
- **An entry of `exceptions` never changes who is missing in another shift.** So the draws follow the
  calendar without its exceptions. A number stated for a date replaces the draw, and a closed shift
  takes its own all the same. An extra shift has none: who was drawn for the usual shift before it
  is missing, or for the first one if none came before. Beyond 10,000 usual shifts of a calendar in one
  run, which only closed shifts make possible, the draws follow the calendar with its exceptions.
- The group follows a calendar in `shifts`, or the model is refused: without one there is no shift.
- The key is part of the component, so of the system hash.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| a section of its own | `exceptions` in the calendar, as spec §4 had it | every new week would end every fitted model |
| a section of its own | `exceptions` in `experiment` | a run with another horizon would have to repeat them |
| `extra: true` | an entry on a day without the shift adds it | a mistyped date would silently add a shift |
| `to: "12:00"` and the late shift closed | `closed_from: "12:00"` for the whole calendar | no later start, no overtime, and with a night shift the date is unclear |
| `missing: 1` | `people: 2`, the number there | another size of the group would change every exception |
| until the next shift starts | until the shift ends | everybody would be back for the overtime |
| counting | naming who is missing | spec §4: never named persons |
| a mean number of shifts | always each shift on its own | who is ill is away for days, which costs more than the same share spread out |
| a stream per person | one stream for the group | a second fitter would change when the first is ill |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `exceptions` and its keys | a breaking format change |
| Not in the system hash | fitted models lose their link |
| A shift belongs to its usual start date | the same file would mean another day |
| State `missing` (code 4), tags 79 and 80 | a new message format |
| Missing until the next shift starts | results of such models change |
| `missing` of an Operator, and its draws | a breaking format change; results of such models change |

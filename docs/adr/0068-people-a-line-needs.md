# ADR-0068: The people a line needs

- Status: proposed (accepted by review when its pull request merges)
- Blocks: M36, M37
- Amends: spec §4, §14; ADR-0022 §5, §8; ADR-0033 §2; ADR-0037 §5; ADR-0061 §3; ADR-0067 §1, §4

## Context

Somebody walks to a stop and clears it; if they are at another machine, the station waits. A model
could only hide this in its repair times. §8 covers the work itself: loading and a cycle by hand.

```yaml
components:
  - {id: fitters, type: Operator, people: 2, walking_time: 1min}
  - {id: setter, type: Operator, people: 1}
  - id: cut
    type: Machine
    cycle_time: 40s
    setup: {per_variant: 10min, by: setter}
    stops:
      - {stop: jam, every: {running_time: 20min}, duration: 3min, by: [setter, fitters]}
      - {stop: roll, every: {cycles: 500}, duration: 6min, planned: true, by: {people: 2, of: fitters}}
```

## Decision

### 1. In the model

- An **`Operator`** is a group of 1 to 1,000 `people` who can stand in for each other, never named
  persons. `walking_time` is a distribution; left out, nobody walks.
- **A task says who does it: `by`,** in a kind of stop and in `setup`, and `repair_by` beside `mttr`. It
  is a group, a list of groups, or `{people: 2, of: ...}` for a task that needs several at once. A task
  without `by` needs nobody, and a model without `by` keeps every byte of its trace and results.
- In a list the first group that can go goes, so a second one covers for the first one's break. It means
  "or": `{people: 2, of: [setter, fitters]}` can be two fitters. One of each would get a key of its own.
- The duration of a task with `by` starts when its people are there. A plant's repair times often
  include the wait, which would count twice; the schema says so.
- A Line that changes over together needs its `by` at every station.

### 2. Who is served first

- **The task that has waited longest;** of two that began to wait at one instant, that of the station
  written first in the model.
- A person does one task at a time and finishes it: nobody is called away.
- **A task gets all its people at once, or none.** So no task holds a person while it waits for
  another, and no two tasks can wait for each other. While a task that needs several waits, and enough
  of its groups' people are at work for it, younger tasks do not get those who are free.
- People are given out after everything else of an instant. Each then walks, and the task starts when
  the last of them arrives.
- **Nobody walks to where they are.** Who has worked at the station until this very instant is there, also
  if their task was interrupted, such as a changeover by a breakdown that the same group repairs. Of a
  group they go first, and no walk is drawn for them. Whoever else the task needs does walk.

### 3. When working time ends

- An `Operator` follows a calendar as a station does, in `shifts`. `work: finish`: whoever is on a task,
  or on the way to one, finishes it and then goes. `work: pause`: they leave at once. **The task keeps the
  time it has left and its place in the queue,** and whoever comes next goes on with it: the next
  shift, a group that covers, or the same people after their break. They walk again.
- A planned stop of their calendar is time off for people.
- **People stay only with a task that goes on.** When a station goes off and its repair pauses, or a
  breakdown interrupts a changeover, they are free, and the task asks anew once it goes on.
- **A changeover with `by` is under way only while its people are there.** With `finish`, a station whose
  setter still walks, or whose changeover a breakdown interrupts, goes off at once; one without `by` ends it.
- Nobody checks that groups are ever at work together: a task for one person of the early and one of the
  late shift waits for ever, `unattended`.
- A task that ends at the instant its people leave has ended. Who arrives as a shift ends is there in time.

### 4. The state `unattended`

- A station whose task waits for people, or for them to arrive, is `unattended`: not `down`, `stopped`
  or `setup`, which begin when the work on it does. It is inside planned time and lowers availability.
- **A stop still begins when it falls due.** `stops`, `stop_length` and `stop_share` include the wait, as
  a plant's list of stops does.
- To its Line, a station that waits with a stop is stopped by it.

### 5. One mechanism for people and shared equipment

Inside they are one: a pool with a number and the rule of §2. The first pool written gives out all of
them, because only one place can give a task a person *and* a gripper at once. In the model they stay two
words; M37 adds its own.

### 6. Trace

| Tag | Message | Priority |
| --- | --- | --- |
| 56, 57 | `PeopleWanted`, `PeopleReleased`: station to the first pool | 5 |
| 58 | `PeopleDue`: the first pool to itself | 11, the last |
| 59, 60 | `PersonGoes`, `PeopleReturn`: first pool to a group | 5 |
| 61 | `WalkOver`: a group to itself | 1 |
| 62 | `PersonArrived`: group to station | 1 |
| 63 | `PeopleLeft`: first pool to station | 2 |
| 64 | `GroupWorks`: group to the first pool | 2 |
| 65 | `PersonState`: a note at the start and at each change | |
| 66 | `StepDone`: a station to itself, for a step of a cycle that is not the last (§8) | 3 |

- A task's kind is 0 the repair of `mttr`, 1 a stop, 2 the changeover, 3 loading, 4 a cycle by hand, 5
  unloading. `person` counts from 0, and the lowest one free goes, but for §2. `unattended` is code 8.
- The message format stays `taktsim-components/4`. In `trace query`, a `person_state` has `person`, from 1,
  and `station`.

### 7. Results

`state_shares(<group>)` has `busy` (at a station, also while waiting there for a second person),
`walking`, `free` and `off`: shares of the time of all its people. `state_shares(<station>)` has
`unattended` if it has a `by`. Both work per shift, in `compare`, `what-if` and `observe`.

### 8. The work itself

```yaml
- {id: mill, type: Machine, cycle_time: 4min, load: {time: 40s, by: hands}, unload: {time: 20s, by: hands}}
- {id: bench, type: Machine, cycle_time: 90s, cycle_by: hands}
- {id: look, type: Inspection, inspection_time: 30s, inspect_by: hands}
```

- A cycle has up to three steps: `load`, the work, `unload`. **`load` and `unload` come on top of
  `cycle_time`,** in which the station runs alone, unless `cycle_by` says who does it. The people are
  free in between.
- Each step with a `by` is a task of its own by §2 and §3. Waiting for it is `unattended`, the steps are
  `busy`. A unit is finished once unloaded.
- When the station's own shift ends with `finish`, it finishes the step under way, and the next one if
  that needs nobody. A step that waits for people waits for the next shift.
- A stop sends the people of a step away; the step asks anew and goes on with the time it has left.
- The three times are drawn as the cycle starts, from the streams `cycle_time` (or `inspection_time`),
  `loading_time` and `unloading_time`. The mean and ideal time of a unit include all of them.
- These keys need a `capacity` of 1: with several units it would be open who serves which.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 `by` at the task | a list of tasks at the group | each task would need a name that two places must agree on |
| §2 the longest wait | a priority | plants differ; a key can add it |
| §2 all at once | each person as soon as one is free | two tasks that need two people could hold one each for good |
| §4 one state | waiting as part of `down` | how long a station waits is the question that staffing asks |
| §8 on top of `cycle_time` | part of it | the time a machine runs alone is what its records and data sheet say |
| §5 the first pool gives out | each pool its own queue | a preference between groups would depend on the order of events |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `Operator`, `people`, `walking_time`, `by`, `repair_by`, `cycle_by`, `inspect_by`, `load`, `unload`, and that the last two come on top | a model format migration |
| Who is served first, all at once, and the end of a shift (§2, §3) | every result with people |
| `unattended`, and that a stop includes the wait (§4) | every such trace and result, and comparisons with stop lists |
| Tags 56 to 66, state code 8, priority 11, the streams `walking_time`, `loading_time`, `unloading_time` | a new message format, or every such draw |
| The states of a group (§7) | every such result |

# ADR-0001: Event queue and simulation time

- Status: accepted (2026-10-25), by the owner; the structure of the queue stays provisional until
  it is compared on the reference hardware of ADR-0010; condensed 2026-12-21
- Changed since by ADR-0018 (its deviations 1 to 3); the text below is what holds now
- Full text, with the options and every count: `git show c6c70f4:docs/adr/0001-event-queue.md`

## Context

The engine needs a list of future events. Two events at the same instant must always come out in
the same order, on every platform; a failure must be able to cancel a cycle's end; and it has to be
fast.

## Decision

### Time

**Whole nanoseconds in a `u64`** (`SimTime`, `SimDuration`), good for about 584 years. A sampled
duration is rounded once, half to even, and never goes below zero. Arithmetic is checked: an
overflow is a typed error.

### Queue

- A binary heap ordered by **time, then priority, then scheduling order**. This order is part of
  the trace contract: changing it changes traces.
- Priorities belong to the message type, since core knows no machines (ADR-0018).
- Cancelling is lazy: a cancelled timer is skipped when its turn comes, and the heap is cleaned
  when more than half of it is cancelled.

## M2 measurements

Instruction counts on the CI runner, checks off; not a speed claim (ADR-0010):

- Ten times as many pending events cost about 120 more instructions per message and 230 per
  timer. The reference models have a few tens pending.
- Timers cost up to twice as much as messages, because every timer is also kept in a map.
- Many events at one instant cost no more than events at different times.

**Still open.** The heap was not compared with a 4-ary heap, a pairing heap or a calendar queue.
Slots with generation numbers in place of the timer map and the set of cancelled timers look worth
trying. That would change what `EventId` means, which the trace carries.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| Whole nanoseconds | `f64` seconds | no total order, and rounding depends on the order of sums |
| | ticks of the model's `time_unit` | changing a display unit would change results |
| A binary heap | a pairing heap | more complex, and unlikely to be faster at these sizes |
| | a calendar queue | needs tuning, and suffers when event times are uneven |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| Nanoseconds and their rounding | every trace, result and format with a time |
| The order at one instant | every trace |
| The queue's structure | nothing outside core |

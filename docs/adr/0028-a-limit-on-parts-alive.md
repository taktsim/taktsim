# ADR-0028: A limit on parts alive

- Status: accepted (2026-12-05, PR #85), by review; condensed 2026-12-21
- Changed since by ADR-0029 (checked runs reach the limit as fast as unchecked ones, §6) and
  ADR-0053 (a return lane without a bound, §5); the text below is what holds now
- Full text, with the measurements and tests:
  `git show c6c70f4:docs/adr/0028-a-limit-on-parts-alive.md`

Code and other records cite the section numbers, so they stay as they were.

## Context

A Source that is too fast for its line fills a Buffer of 10¹² places, and one event can make
65,535 parts. Such a run grew until memory decided, at a different point on every PC.
Principle 3 asks that it end the same way everywhere. Core calls a part an *item*, and so do
the names here.

## Decision

### 1. What is counted

Items alive in the run: created minus disposed of. It is what bounds memory, and it is the
result's `items_alive`.

### 2. The value

`MAX_ITEMS_ALIVE` = 1,000,000, the same on every PC. An item takes at most about 220 bytes, so
a full run needs some 220 MB, and two fit on the minimum machine of ADR-0010. Real lines hold
thousands.

### 3. No model key, no flag

Whoever wants a smaller bound caps a Buffer.

### 4. Where and how it is checked

- In the run layer, on every record on its way to the trace. Past the limit it cancels the
  engine, which stops after the event that created the item. It is always on, also without
  checks. Code that drives an `Engine` directly has no limit.
- The engine's cancel flag is therefore the run layer's own. The caller's flag is passed on
  before every step and after every record, so it still stops the run before the next event.
- If one event passes this limit and the limit on a clock that does not move, `ClockStopped` is
  reported.

### 5. The failure, and what a user sees

`RunFailure::TooManyItems`; in the CLI `run.too_many_items`, exit 2, nothing stored, with `path`,
`time`, `items_alive`, `found`, `allowed` and `example`, and no `recent`.

- It names **the fullest component whose type gives an entry to hold fewer**, and that entry is
  the example, valid at the path. If none does, it names the fullest of all, without an example.
  When components without such an entry together hold more than half of all parts alive, the
  fullest of them is named instead, such as a repair bench that is too slow (ADR-0053 §3).
- A type gives that entry as `ComponentType::HOLD_FEWER`, none by default, and only if writing it
  lowers the items alive instead of moving them: a Buffer `capacity: 100 parts`, a Source
  `batch: 1 parts`, a Machine and a Sink none.
- It also names who created the last item. The count may pass the limit by the rest of what that
  event made.
- In an experiment it is a failed replication like any other (ADR-0025 §8). The trace stops
  there, without an end marker. `validate` does not change.

### 6. Checked runs

The conservation check once cost more with every item held, so a checked runaway behind one
Buffer took hours to reach the limit. ADR-0029 made the check cost only what moved.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| Items in the run | items in one component | would cap Buffers, and misses many growing together |
| | WIP as the KPI counts it | leaves out a blocked Source's batch |
| | bytes | differ between platforms |
| A fixed value | a model key or a flag | more surface, and either can be added later |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The limit and what it counts | raising it is free; lowering it or counting differently breaks models |
| The failure's fields and which component it names | a major version for scripts that read them |
| `HOLD_FEWER` | removing it breaks packages that set it; a value is free to change |

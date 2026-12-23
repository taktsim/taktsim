# ADR-0058: A changeover a line makes together

- Status: accepted (2026-12-22, PR #225), by review; §3 amended 2026-12-23 (PR #252): a changeover
  that ends as a break or a breakdown starts is done
- Blocks: M25b
- Amends: spec §4; ADR-0022 §5, §7; ADR-0023 §6; ADR-0039 §7; ADR-0054 §3; ADR-0057 §1, §3,
  §5 to §8

## Context

On a circuit-board or bottling line a change of product is made by the whole line: it runs
empty, every station is changed over, and it starts again. Today each Machine changes over alone
when the first unit of a new variant reaches it, so a model puts the line's whole time on one
machine ([`docs/coverage-2026-12.md`](../coverage-2026-12.md)). The time to run empty is
lost.

```yaml
components:
  - {id: boards, type: Source, sequence: [{variant: a, count: 200}, {variant: b, count: 150}]}
  - {id: printer, type: Machine, cycle_time: 20s}
  - {id: belt, type: Buffer, capacity: 5 parts}
  - {id: placer, type: Machine, cycle_time: 28s}
  - {id: oven, type: Machine, cycle_time: 5min, capacity: 12 parts}
  - {id: smt, type: Line, stations: [printer, belt, placer, oven], setup: {per_variant: 40min}}
  - {id: sink, type: Sink}
flow:
  - [boards, printer, belt, placer, oven, sink]
```

## Decision

### 1. `setup` on a `Line`

- `setup` is a Machine's `setup`, with the same keys and meaning: `per_variant`, `matrix`, no
  cost for the first unit, `0s` is no changeover (ADR-0022 §7).
- **`takt` may now be left out.** A Line has a `takt`, a `setup` or both. Without a `takt` its
  stations pass their units on as they do without a Line; only the changeover is common.
- **One time for the line**, drawn once per changeover. A station of a Line with a `setup` has
  none of its own. `minimum_setup` at the first station ranks by the Line's (ADR-0023 §6).

### 2. Which stations

With a `takt`, as in ADR-0057 §2. Without one:

- The first is a Machine or an Assembly. The others may be Buffers and Inspections too, and
  each may have any `capacity`.
- The chain, the entrance at the first station, the Assembly's main part and "in one Line at
  most" are as in ADR-0057 §2. An Inspection may send rework to the first station or to a
  place outside the Line, also from the last station.

### 3. What a changeover is

1. A unit whose variant needs one is taken by the first station, as today, and **waits there
   without being worked** until the line has run empty: no unit in a cycle or finished at the first
   station, and none at a later station or Buffer. Units that wait behind it, a returned one
   too, are worked after it. An Assembly's other parts, which lie beside it, do not count.
2. Then every Machine and Assembly of the line changes over, all from the same instant, each
   for the time drawn. A breakdown or the end of a shift holds that station's changeover, as
   today (ADR-0022 §6, ADR-0037), and not the others'. A station that is down or outside its
   working time at that instant begins its own when it is up and in working time. One whose time
   is over at the very instant its station stops is done, and does not hold up the start
   of the unit's work. (A Machine that changes over alone ends its changeover when it is
   back, in the order of ADR-0022 §8; only its own unit waits for it.)
3. When the last of them has finished, the unit's work starts.

So the line makes one changeover per change, and none of its stations works the new variant
before that has ended.

**With a `takt`,** the line goes on advancing while it runs empty; the waiting unit stays and
empty places follow the last unit. The waiting unit is not a station's unfinished work: it makes
the line neither `overrun` nor stopped. The takt under way ends as the changeover begins, and a new
one counts from its end; the changeover itself is no stop in `stop_share`.

A unit out for rework is not on the line. If it comes back after the changeover, the line
changes over for it and back again.

### 4. No standstill

The new unit waits for those ahead of it to leave. Each of them waits only for something further
along the flow, or for an Assembly's parts, whose supply does not pass the line (ADR-0054 §4). What
goes back to the first station goes into a return lane, which always has room (ADR-0053 §1). With a
`takt` the others also wait for the first to be up and in working time, which ADR-0057 §4 covers,
but not for its waiting unit (§3). So every chain of waits still ends.

### 5. States and results

- **At a station:** a changeover is `setup`, as today. The first station is `blocked` while its
  new unit waits, for the line to run empty or for the others to finish their changeover. Another
  station that has finished before the others is `idle` or `starved`. An Inspection and a Buffer have no changeover state.
- **The Line** gets the state 7, `setup`, from the start of the changeover until its last station
  has finished. With a `takt` it stands after `down` and before `empty` in ADR-0057 §5.
- **Without a `takt`** a Line is `off` when every Machine, Assembly and Inspection of it is
  outside its working time (a planned stop that counts as a loss does not count here), then `setup`, `empty` or `running` (a unit is on it). A breakdown stops only its station,
  so it is not a state of the line, and `stop_share` needs a `takt`. `state_shares` has only the
  rows that can occur: `running`, `empty`, `setup`, and `off` if all of those follow a calendar.
- **`setup_share(<line>)`** and **`setups(<line>)`**, with a row for each change, as a Machine's
  (ADR-0039 §7): each changeover counts once. Each station still has its own.

### 6. Messages and trace

| Tag | Message | Fields | Priority |
| --- | --- | --- | --- |
| 46 | `SetupWanted`, first station to Line: its next unit needs a changeover | from u16, to u16 | 5 |
| 47 | `SetupTogether`, Line to each Machine and Assembly: change over now | from u16, to u16, duration u64 | 5 |
| 48 | `SetupOver`, station to Line: it has finished | none | 5 |
| 49 | `StartWork`, Line to its first station: the waiting unit may start | none | 5 |

`Changeover` (ADR-0039 §7) is noted by the Line and by each station. Without a `takt` every
station, Buffers and Inspections too, still sends `StationReport` (ADR-0057 §7), whose unit is then
only "none" or "unfinished". `SetupWanted` is sent once no other unit is in a cycle or finished at
the first station, so what the others report is then the whole line. The Line decides at `TaktOver`, after every other event of the
instant, whether it is empty. The time comes from the
Line's own stream `setup`. A model without a `setup` on a Line keeps every byte of its trace,
hashes and results.

### 7. Runtime invariants

- When a changeover begins, no unit is in a cycle or finished at the first station, and none is at
  a later one.
- From then until the last station has finished, no station of the line begins a cycle.
- The Line's changeovers are those its first station asked for, one each.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 one time for the line | each station its own `setup`, begun together | plants know one figure for the line; it can be allowed later |
| §2 Buffers and Inspections inside | a chain of Machines only | a bottling or circuit-board line has belts and tests between its machines |
| §3 the line runs empty first | each station changes over as the last old unit leaves it | a `setup` at each Machine does that today |
| §3 the unit waits inside the first station | it waits outside, at the door | the first station would need to choose a unit without taking it, against ADR-0022 §4 |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `setup` on `Line`, `takt` optional | a model format migration |
| The line runs empty; one time; where the new unit waits | every result of such a line |
| The rules of §2 | relaxing is free, tightening breaks models |
| A changeover that ends as its station stops is done (§3) | the results of a line with such a tie |
| State 7 and its place; `setup_share` and `setups` of a Line | every such trace and result |
| Tags 46 to 49 | a new message format |
| The Line's stream `setup`, one draw for each changeover | every run with random times |

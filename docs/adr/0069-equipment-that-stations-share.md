# ADR-0069: Equipment that stations share

- Status: accepted (2026-12-27, PR #331)
- Blocks: M37
- Amends: spec §4, §14; ADR-0022 §5, §8; ADR-0024 §3; ADR-0033 §2; ADR-0037 §5; ADR-0061 §3; ADR-0068 §5, §6
- Changed since by ADR-0076 (§6, pieces at the start)

## Context

Pallets, fixtures and grippers exist in a limited number. A part may keep one over several stations,
and with none free the first station waits. A model could only hide this in a Buffer's capacity or in
its cycle times.

```yaml
components:
  - {id: pallets, type: Equipment, count: 4, return_time: 60s}
  - {id: gripper, type: Equipment, count: 1}
  - {id: load, type: Machine, cycle_time: 20s, attaches: pallets, uses: gripper}
  - {id: press, type: Machine, cycle_time: 55s}
  - {id: unload, type: Machine, cycle_time: 20s, releases: pallets, uses: gripper}
```

## Decision

### 1. In the model

- An **`Equipment`** is a `count` of 1 to 10,000 pieces that can stand in for each other. It is on no
  edge of the flow. `return_time` is a distribution: how long a piece is on its way back, or is
  cleaned, before it is free again; left out, it is free at once. It has no calendar.
- A Machine, an Assembly, a Split and an Inspection each can have, with the id of one Equipment:
  - **`uses`**: one piece for the time of the cycle, `load` and `unload` included;
  - **`attaches`**: the unit gets one as the cycle starts and keeps it when it moves on;
  - **`releases`**: the unit gives it back as the cycle ends, with an Assembly before it all it has of
    that kind.
- `uses` and `attaches` need a `capacity` of 1. A unit that has a piece of what its station `uses` or
  `attaches` gets no second one.
- What leaves the line gives back what it has: a scrapped unit, and one that a Split takes apart. A
  unit that an Assembly makes has what its parts had.
- **Refused at load time:** an `attaches` from which a Sink can be reached without a `releases`; a
  `releases` that no unit with a piece can reach; an Assembly whose parts always need more pieces
  than there are; one Equipment in two keys of a station.

### 2. Who gets a piece first

- **The unit that has waited longest;** of two since the same instant, that at the station written
  first in the model. As for people (ADR-0068 §2).
- **A cycle gets all it needs, or nothing.** What is free is not kept for one that needs two kinds. It
  starts once both are free at the same instant, so while others use either of them it can wait
  practically for ever. That is no standstill (§5): only a high share of `unequipped` shows it.
- Of a kind, the free piece with the lowest number goes first.
- Pieces are given out after everything else of an instant, but before people.

### 3. With people, stops and shifts

- **Changeover, then equipment, then people.** A cycle calls its people only once it has its equipment, so nobody
  stands beside a station that has no pallet.
- Waiting for equipment is no running time: a stop `every: {running_time: …}` does not come closer, and
  with `work: finish` a station that waits as its shift ends goes off.
- A stop, or time off, while a station waits ends the wait; after it, it asks anew, at the end. Once a
  cycle has its equipment, it keeps it until it ends, also through a stop and a night.

### 4. The state `unequipped`

A station that has a unit and waits for equipment is `unequipped`, in words "waiting for equipment":
not `starved`, because its part is there. It is inside planned time and lowers availability.

### 5. A line that stands still for good

- **The run fails with `run.standstill`** (exit code 2) and names who waits, for what, where the pieces
  are, since when and with which seed, with a `count` to try. An average over a line at work and one that
  never moves again would mislead.
- A part of the line stands still for good if each of its stations waits for another of it and at least
  one for pieces that its units have. It is looked for whenever something waits for equipment, so also
  while the rest of the line goes on, a machine breaks down now and then, or a night passes.
- **What it reports is always a standstill. It does not find each one:** where it cannot tell, such as
  before a Line with a takt, it takes the wait for one that ends, unless no event is left at all.
  A wait for the takt of a Line ends by itself.

### 6. Trace

| Tag | Message | Priority |
| --- | --- | --- |
| 67, 68 | `equipment_wanted`, `equipment_not_wanted`: station to the first Equipment | 5 |
| 69 | `equipment_due`: the first Equipment to itself | 11 |
| 70 | `piece_goes`: the first Equipment to one: a unit has a piece | 5 |
| 71 | `equipment_given`: to the station | 5 |
| 72 | `work_over`: station to the first Equipment | 5 |
| 73, 74 | `part_of`, `pieces_move`: what a part had is the new unit's | 5 |
| 75 | `piece_comes`: a unit gives one back | 5 |
| 76 | `return_over`: a timer | 1 |
| 77 | `piece_free`: to the first Equipment | 5 |
| 78 | `piece_state`: a note at the start and at each change | 9 |

`PeopleDue` moves from priority 11 to 12, still the last. The first Equipment written gives out the
pieces of all; people have a place of their own that does (ADR-0068 §5). `unequipped` is state code 9.
In `trace query`, `piece_state` has `piece`, from 1, and the unit as `item`.
ADR-0076 §5 adds tag 82, for a piece that a unit has when the run starts.
The message format stays `taktsim-components/4`, and a model without equipment keeps every byte.

### 7. Results

- `state_shares(<equipment>)` has `held`, `returning` and `free`: shares of the time of all its
  pieces. **At every event the three add up to `count`,** which the run checks.
- `state_shares(<station>)` has `unequipped` if it has `uses` or `attaches`.
- Both work per shift, in `compare`, `what-if` and `observe`.

### 8. In the viewer

A mark on the floor for each piece; a free one lies on its mark, one on its way back is hatched. A held
one is a plate under its unit, wherever that goes. The panel says who has each piece and who waits for
one, and that of a station which piece it waits for and where these are.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 a type of its own | an `Operator` with another name | people have shifts and walk; pallets travel with parts |
| §1 keys at the station | a list of stations at the equipment | who reads a station should see what it needs |
| §1 one Equipment for each key | a list | no line in the coverage check needs it; a list can be added |
| §2 nothing kept for later | keeping one piece for who needs two | what it waits for may only come back once the others go on |
| §5 the run fails | a result with a warning | an average over a line that stood still answers no question |
| §5 found as it happens | only when nothing moves any more | breakdowns and shifts move for ever, so it would never be found |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `Equipment`, `count`, `return_time`, `uses`, `attaches`, `releases` | a model format migration |
| Who gets a piece first, equipment before people, kept through a stop (§2, §3) | every result with equipment |
| `unequipped`, `held`, `returning`, `free` | every such trace and result |
| Tags 67 to 78, state code 9, priority 12 of `PeopleDue`, the stream `return_time` | a new message format, or every such draw |
| `run.standstill` | whoever reads the error by its name |

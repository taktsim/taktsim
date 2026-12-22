# ADR-0055: Split, and pieces grouped into loads

- Status: accepted (2026-12-22, PR #215), by review
- Blocks: M23b
- Amends: spec §4; ADR-0022 §5; ADR-0023 §8; ADR-0025 §1, §2; ADR-0035 §3, §4; ADR-0039 §4, §7;
  ADR-0053 §3; ADR-0054 §2, §4 to §7

## Context

ADR-0054 joins many units into one. Nothing makes one unit into many: a panel is cut into boards,
a kiln car is unloaded into bricks. Models count panels and cars instead, and every number after
the cut is per panel ([`docs/coverage-2026-12.md`](../coverage-2026-12.md)).

```yaml
products:
  - {id: car-load, bom: [{material: brick, qty: 480 parts}]}
components:
  - {id: set, type: Assembly, produces: car-load, cycle_time: 10min}
  - {id: kiln, type: Machine, cycle_time: 40h, capacity: 30 parts}
  - {id: unload, type: Split, takes: car-load, cycle_time: 8min}      # gives 480 bricks
```

```yaml
  - id: cut
    type: Split
    takes: panel
    gives:
      - {material: board, qty_mix: [{qty: 8 parts, share: 95%}, {qty: 7 parts, share: 5%}]}
      - {material: frame, qty: 2 parts, qty_by_variant: {wide: 1 parts}}
    cycle_time: 30s
```

## Decision

### 1. A load is a product

There is no new section and no new component for grouping: a load is a product whose parts list
names the pieces, an Assembly makes it, and a Split takes it apart. In between it is one unit: it
takes one place, and counts as one in `wip` and `throughput`, in the row of its own material.

An Assembly waits for a full load: a last one that never fills stays there. As ADR-0054 §2 says,
a load carries the variant, priority, due date and release of its oldest main piece. So its pieces
come back as old as that one, and a load of several variants comes back as one. A line that
loads by variant orders its Source by whole loads (ADR-0034), which holds as long as nothing is
scrapped or reordered before the loading.

### 2. The Split

Its keys are a Machine's, plus:

- **`takes`** (required): the one material it takes. As with `produces`, it is written, though the
  flow implies it, so that a wrong edge is an error and not another product.
- **`gives`**: what one unit becomes, a list with the lines of a `bom`: each material once, not the
  one it takes, `qty` with `qty_by_variant`. It may be left out if `takes` is a product with a
  parts list: then it gives back that list, for the unit's variant. So a load gives back what went
  in, and the number is written once. If it is written for a
  product, it applies and the parts list does not.
- **`qty_mix`**, in place of `qty` and `qty_by_variant` on a line: a sampled yield, with the
  rules of `priority_mix` (ADR-0023 §7): at least two entries, each quantity once, shares above
  0 % that sum to 100 %, sorted by quantity in the normalized form and for the draw. A mix per
  variant can be added.

A quantity is 0 to 65,535 parts; a line is above 0 for some variant, and the most one unit can
give is 65,535.

It behaves as a Machine, with states, failures, calendars, changeovers and rules at either end, but
for the end of a cycle:

- The pieces are created, in the order of the list, and the unit leaves the model as `consumed`.
  Each line with a mix then draws its quantity, once, from the station's stream `yield`, also in
  the order of the list, which the normalized form keeps.
- Each piece takes over the unit's variant, priority and due date, and its lead time counts from
  that unit's release. Its quality starts anew.
- Each piece leaves on its own, by the edge its material or variant calls for. The unit's work place
  is free when its last piece has left, at once if there are none. Until then the Split can be
  `blocked`, like a Machine that holds a finished unit. For `capacity` and for a rule that reads
  its queue, all pieces of one unit count as one.
- A unit that comes back (`rework_to: unload`) is taken apart like any other.

### 3. What is checked at load

The rules of ADR-0054 §4 hold, with a Split passing on what it gives and not what it takes. New:
every edge and every return into a Split brings `takes` and nothing else. So a piece cannot go
back to the station that cut it; it is reworked at a station after the Split.

**No standstill, still.** A Split adds a wait down the flow: for room for its pieces. It never
waits for a second material, so in the argument of ADR-0054 §4 a circle of waits still turns only
at an Assembly, and the two supplies it joins may now meet at a Split: rule 3 follows the flow
through it and refuses them. That is the price again: two materials that one Split gives never
meet again in one product, at any depth.

**A loop may pass a Split,** as when fired bricks go back for a second firing. Then:

- What comes back is a new piece, `unchecked` and with no reworks. So where a way
  over the flow from an Inspection's `rework_to`, that station included, back to the Inspection
  passes a Split,
  `retest`, `max_reworks` and a rework rate of 100 %, for any variant, are refused: the third would
  never end, and the first two would start anew with each piece.
- A return lane of such a loop has no bound (ADR-0053 §3), since one place in it can stand for
  many pieces. If more comes out than went in, the loop grows until the limit on parts alive ends
  the run (ADR-0028).

### 4. Conservation

As ADR-0054 §5, and: each unit a Split consumes comes with pieces as its list says, exactly for a
stated quantity, and one of the quantities listed for a mix. That the shares are right is
a matter of statistics, and tested.

### 5. Trace

| Tag | Message | Fields |
| --- | --- | --- |
| 37 | `Pieces`, a note once the pieces of one line are created | first item u64, count u32 (the rest follow it), unit they came from u64, material u16 |

A Split writes, for each line that gives any, the new items and tag 37, and then the unit
consumed. At the start it writes tag 35 for each material it gives. The format stays
`taktsim-components/3`.

### 6. Results

No metric is new. `created(<split>)` has a row per material given, also for only one, and
`consumed(<split>)` is the units taken apart, without rows, and their ratio is the yield. `wip(<split>)` counts the unit until its cycle ends,
then the pieces still there, with a row per material. Every KPI of a Machine accepts a Split. For
OEE, a cycle on a unit is good once a Split has taken it apart, its own cycle included: what an
inspection finds in a piece counts against the stations after the Split, not against the kiln.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 a load is a product | a container that keeps its pieces, each with its variant and age | a second kind of unit, in every queue, KPI and trace; lineage is not placed in a version (ADR-0050) |
| §1 the oldest piece's variant | a key that loads one variant at a time | it needs stock per variant and a rule for the last, part-filled load; it can be added |
| §2 a mix of quantities | a yield as a share of good pieces | an Inspection after the Split scraps them, and counts them |
| §2 a mix of quantities | a distribution, rounded | the mean is no longer the one declared, and the most it gives is unbounded |
| §2 `gives` left out for a load | writing the list twice | two numbers that must agree, and a wrong one makes bricks from nothing |
| §2 the place is held until the last piece leaves | pieces wait outside | a station would hold any number of pieces, and never block |
| §3 refusing `max_reworks` there | pieces that inherit the reworks of a load's oldest one | the limit would hit pieces by the load they were in |
| §5 one note per line | one per piece | 480 notes that say one thing |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `Split`, `takes`, `gives`, `qty_mix`; what an absent `gives` means | a model format migration |
| When pieces are created, what they take over, when the place is free | every result of a line with a Split |
| The draw: when, one per line with a mix, sorted, stream `yield` | every result with a sampled yield |
| The load rules | relaxing is free, tightening breaks models |
| Tag 37, and tag 35 from a Split | a new message format |
| The rows per material of `created`; a cycle is good once the unit is taken apart | a result format change |

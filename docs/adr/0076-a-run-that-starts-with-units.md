# ADR-0076: A run that starts with units in the line

- Status: proposed (accepted by review when its pull request merges)
- Blocks: M47; M51 builds on it
- Amends: spec §4; ADR-0020 §8; ADR-0025 §1, §3; ADR-0037 §9; ADR-0057 §3; ADR-0069 §6

## Context

On Monday at six there are parts in the line. A run started empty, so its first hours were wrong, and
one shift is mostly first hours. What a stop cost on one day (M51) can be asked only of a line that
starts as it was that day.

## Decision

### 1. In the model

```yaml
fill:
  - {at: painted, variant: light, quantity: 14 parts}
  - {at: paint, variant: heavy, left: 90s}
```

- **A section of its own, as `orders` and `exceptions` are: in the model hash, not in the system hash**
  (ADR-0020 §8). Next Monday's parts do not make another line, so a model that `calibrate` has fitted
  stays fitted. In the main file only; `--set` does not reach it.
- `at` is a Buffer, Machine, Assembly, Inspection or Split. `quantity` is 1 if left out, `priority` 0.
- `variant` is needed where the model has several, and `material` in every model with materials.
- The entries of one place are in the order in which the units came there. So their order has a
  meaning, and is kept.
- Without `fill` a run starts empty, as before.

### 2. How far along a unit is

- `left` is the working time that the cycle still needs. The unit is loaded already, and is unloaded
  after it. With `left: 0s` it is finished and waits to go on.
- **Without `left` a whole cycle begins with the run**, drawn as any other. Whoever does not know how
  far a unit was states nothing wrong by more than one cycle.
- Time off, people and stops act on it as on any cycle.
- A station with a `setup` is set up for the first unit in its cycle. What it was set up for when empty cannot be
  stated: the first unit then costs no changeover, as before.

### 3. What else a unit brings

- At an Assembly the product is the unit in its cycle, and units of its materials lie beside it, as
  many as one unit takes. At a Split it is the unit to be taken apart.
- In a Line with a `takt`, a whole takt begins with the run. In one that changes over together, all
  units are of one variant, and the first station is set up for it.
- A unit that would have a piece of Equipment at its place has one, and so has a cycle under way at a
  station that `uses` or `attaches` one.
- It belongs to no order, has no due date and was never inspected.

### 4. Refused at load

Each with its path and what would do: more units than places, or more pieces than the `count`; a
place, material or variant that cannot be; `left` in a Buffer, of parts beside an Assembly, longer
than a constant cycle, or of another variant than the station is set up for.

### 5. Trace

The components create the units before the first event, in the order of the model. Two tags are new:

| Tag | Message | Priority |
| --- | --- | --- |
| 81 | `AtStart`: note of a unit just created, with its variant, priority and material | 9 |
| 82 | `HasAtStart`: from a component to the Equipment, that a unit has a piece, and whether for this cycle only | 5 |

The message format stays `taktsim-components/4`. A model without `fill` keeps every byte of its trace,
its hashes and its results. Checked in every run, before its first event: exactly the units that the
model states are there, each at its place. From then on conservation counts them as all others.

### 6. Results

- **They count in `delivered`, `throughput` and `wip`, and have no lead time:** nobody knows when it
  began. What is assembled onto one has none either.
- No component made them, so `created(<id>)` leaves them out. `items_at_start` says how many there were.
- A warm-up leaves out the beginning as before, with what leaves the line in it. So `fill` is mostly
  for terminating runs; in a steady-state one it can shorten the warm-up that MSER-5 finds.

### 7. Limits

- A cycle under way counts as a whole one in the performance of OEE: at most one cycle per place too many.
- A finished unit still has the piece that its station `uses`, so two of them cannot share one.
- The clocks of stops begin with the run, so how long ago the last one was cannot be stated. Nor can a
  stop or a changeover under way, pieces a Split has already given, units on their way back to
  rework, or the rest of a takt.
- A change of the model in `sweep` or `explain` that leaves less room, or a constant cycle shorter than
  `left`, is refused or not tried, as the model itself would be.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| a section of its own | `fill` in each component, such as `initial: 12 parts` of a Buffer | every Monday would be another system, and its fitted model lost |
| a section of its own | `fill` in `experiment` | `orders` and `exceptions`, which change as often, are not there either |
| `left: 40s` | `done: 50s`, or a share | with a drawn cycle there is no whole to take it from |
| a whole cycle without `left` | a random part of one | it would draw numbers nobody asked for, and is right only for a line that never stops |
| no lead time | from the start of the run | shorter than it was, and the reader would not see it |
| no lead time | `since: <time>` for each unit | few know it; it can be added later without a break |
| refusing what does not fit | the rest waits in front | the run would not start as the model says |
| a list in the model | a file of its own, as orders can be read from CSV | no such list was seen yet; it can be added later |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `fill` and its keys | a breaking format change |
| Not in the system hash | a new hash for every model with a `fill`, and fitted models lose their link |
| The order of entries is the order of arrival | the same file would mean another line |
| A whole cycle without `left`; no lead time; `created` without them | results of such models change |
| Tags 81 and 82; the name `items_at_start` | a new message format; scripts that read it break |

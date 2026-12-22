# ADR-0054: Materials, parts lists and Assembly

- Status: accepted (2026-12-22, PR #212), by review
- Changed since by ADR-0055 (a Split: §2, §4 to §7), ADR-0057 and
  ADR-0058 (§3, in a Line); the text below
  is what holds now
- Blocks: M23a. Split, and grouping pieces into loads, get their own record (M23b)
- Amends: spec §4; ADR-0020 §8, §10; ADR-0022 §5; ADR-0023 §2; ADR-0025 §1, §2;
  ADR-0035 §4, §6; ADR-0036 §3; ADR-0039 §7; ADR-0047 §2;
  ADR-0053 §3

## Context

A station that joins a frame and six bolts cannot be modelled: every unit is alike but for its
variant, and every station gives out the unit it took in. Most kinds of line need it
([`docs/coverage-2026-12.md`](../coverage-2026-12.md)).

```yaml
materials:
  - {id: frame, unit: parts}
  - {id: bolt, unit: parts}
products:
  - id: frame-assembly
    bom:
      - {material: frame, qty: 1 parts}       # first: the main part
      - {material: bolt, qty: 6 parts, qty_by_variant: {heavy: 8 parts}}
components:
  - {id: frames, type: Source, material: frame, variants: {light: 70%, heavy: 30%}}
  - {id: bolts, type: Source, material: bolt}
  - {id: asm, type: Assembly, produces: frame-assembly, cycle_time: 3min}
  - {id: sink, type: Sink}
flow:
  - [frames, asm, sink]
  - [bolts, asm]
```

## Decision

### 1. The sections

- `materials` are what a line buys, `products` what it makes. An id is unique, ignoring case,
  across both, and wherever a material is asked for, either will do. So a parts list may name
  another product, which another Assembly makes: lists of any depth. No product contains
  itself, at any depth.
- `unit` is required, and only `parts` is accepted.
- A `bom` names each material once. `qty` is 1 to 65,535 parts, as is a list's sum for each
  variant. `qty_by_variant` gives a variant that some Source declares its own number; there
  `0 parts` is allowed, and in `qty` if some variant takes more. The main part is never 0.
- Both sections are in the model file only, sorted by `id` in the normalized form, left out when
  absent, and in the system hash. The order inside a `bom` is kept. A catalog says whether it
  honours them, as with `shifts`.

**A model has materials throughout or not at all.** With either section, every Source names its
`material` (a product too: one that is bought). Without them, that key is refused. An entry
nothing uses is allowed.

### 2. Material and variant

A unit's **material** says what it is; only an Assembly or a Split gives out another. Its **variant** says
which version of it. An Assembly makes one product. Light and heavy frames are its
variants, and `qty_by_variant` holds what differs.

The **main part** is the first line of the parts list. The new unit takes the variant, priority
and due date of the oldest main part used, and its lead time counts from that part's release.
*Oldest* is always by arrival at the Assembly. What the other main parts carried is lost. Its
quality starts anew, as `unchecked` with no reworks.

Conditions can read `material`, in a model that has materials.

### 3. The Assembly

Its keys are a Machine's, plus `produces`. States, streams, failures, calendars, changeovers (by
the variant of the unit to be made) and OEE are a Machine's, with these rules of its own:

- **It keeps the parts for one unit beside its work places**: of each material, the largest
  quantity that any variant its main part can have takes. A free place takes the oldest offer of that material. More
  stock is a Buffer in front.
- **It starts** the moment all of this holds: every quantity for the variant of its oldest main
  part is there, a work place is free, it is up, in working time and set up for that variant,
  and no returned unit goes first. A changeover starts when only the setup is missing and no unit is
  in a cycle.
- **At the start** it takes exactly those quantities, the oldest of each material, and creates
  the new unit, which occupies the work place until it leaves. The parts leave the model as
  `consumed` at that moment.
- **A returned unit** (`rework_to: asm`) gets another cycle and uses no parts. It goes before
  any new unit but one whose changeover has begun, or that waits for its Line to run empty for one
  (ADR-0058 §3), which keeps its work place.
- **In a Line with a `takt`** it takes a main part, or a returned unit if it is the first station, only as the
  Line advances, and never both (ADR-0057 §3).
- **Without work** it is `idle` if every material of its list has a supplier that a Source
  reaches with no station on the way, otherwise `starved`.
- It takes no dispatching rule, and `first_free` is the only choice rule to it. Both can come
  later.

### 4. What is checked at load

The loader works out which materials can reach each component (past a Split, those it gives;
ADR-0055 §3), reading conditions on `material`
and taking any other condition as possibly true. Then:

1. Every line of an Assembly's list has a supplier.
2. Each component with an edge to an Assembly brings it one material, and that is in the list.
   Only the Assembly's own product comes back by a return.
3. **Separate supply:** with the Assembly and all Sinks taken out, no path over flow edges and
   every `rework_to`, in either direction, joins the suppliers of two of its materials.
   Parallel Assemblies count as one and are taken out together: those that make one product and
   are all the targets of every edge that enters any of them, each a `first_free` edge that is
   the only one to leave its supplier. A part then waits only when all are full of it.

**Why 3: no standstill.** If doors and bodies share a paint station, a body can wait in it for a
place at the Assembly, which waits for a door, which waits for the paint station. In general a
wait goes down the flow (a unit without a place) or up it (a station without a unit). Without its
ways back, which never wait, the flow has no cycle, so a circle of waits turns from down to up
somewhere. Only an Assembly full of one material and short of another does that, and the rest of
the circle joins the two supplies without passing it: the path that 3 rules out.

**The price:** a station shared by two materials is common on real floors; the model then needs
one per material, with its share of the time. A bought part used at two levels takes two Sources.
The rule can be relaxed later, not tightened.

**What the rules do not promise:** that an Assembly gets each material. A condition may never
hold, or a `first_free` edge may always find room elsewhere; then the Assembly stays `starved`, and
so may what shares a supply with it or needs its product. That is the model as written, and its
state shares show it.

### 5. Conservation per material

Core stays as it is: it counts items and knows no material. The run layer of
`taktsim-components` reads every record on its way to the trace, as it does for the limit on
parts alive, and checks after every event, unless checks are off:

- a unit's material is the one it was created with;
- per material, created = alive + consumed + scrapped + delivered;
- each unit an Assembly creates comes with exactly its list's quantities consumed, and each unit a
  Split consumes with the pieces its list says (ADR-0055 §4).

A violation ends the run like any broken invariant.

### 6. Trace

Four tags are new, and the message format stays `taktsim-components/3`, since a model without
materials keeps every byte.

| Tag | Message | Fields |
| --- | --- | --- |
| 33, 34 | `Arrive`, `Return` of a unit with a material | as tags 20 and 21, any quality, then material u16 |
| 35 | `MaterialName`, a note at the start: each Source for its material, each Assembly for its product, each Split for what it gives | id u16 (its place among the ids of both sections, sorted), name |
| 36 | `Assembled`, a note at each start of a new unit | item u64, main part u64, material u16 |

An Assembly writes, in this order: the new item, tag 36, the parts consumed.

### 7. Results

No metric is new.

- `throughput(<sink>)`, `wip()` and `wip(<assembly>)` get a row per material, `{material: bolt}`,
  where two or more can be there; `consumed(<assembly>)` has one per line of its list. They are no
  target of a precision.
- Every KPI of a Machine accepts an Assembly, and a Split (ADR-0055 §6). `Assembled` moves the main part's release time
  and its variant to the new unit. `compare` accepts a row, `throughput(sink)[material=bolt]`,
  given back as the row's `label`, `material=bolt`, and a diagram shows an Assembly's product.
- For OEE, a cycle on a part is good once an Assembly uses that part: what an inspection finds
  later counts against the Assembly and the stations after it.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 materials throughout or not at all | a default material | a forgotten key would be a wrong count, not an error |
| §2 variants of one product | a product per variant, and an Assembly with several products | it needs a rule for what to make next, and every key `_by_variant` a twin for products |
| §2 the first line is the main part | a key that names it | one more key for what almost always reads the same; it can be added |
| §3 a new item | the main part stays the same item | a carton of twelve bottles has no such item |
| §4 refusing shared supply | letting it lock up and reporting it | results look fine until then, as ADR-0023 found for loops |
| §5 the package checks | core checks per material | principle 7 |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `materials`, `products`, `bom`, `qty`, `qty_by_variant`, `material`, `produces`, `Assembly`; the first line as main part | a model format migration |
| Both sections in the system hash | every hash of a model with materials |
| When it starts, what it keeps, what the new unit takes over | every result of a line with an Assembly |
| The load rules | relaxing is free, tightening breaks models |
| Tags 33 to 36 | a new message format |
| The rows per material | a result format change |

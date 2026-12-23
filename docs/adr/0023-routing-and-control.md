# ADR-0023: Routing and control

- Status: accepted (2026-11-30, by the owner, explicitly); condensed 2026-12-21
- Changed since by ADR-0035 (Inspection: §2, §3, §8, §13), ADR-0037 (calendars: §5),
  ADR-0053 (the loop rule and the lane's bound: §8, §12), ADR-0054 (`material`: §2),
  ADR-0055 (a Split in a loop: §8) and ADR-0056 (a draw handed on: §4); the text below is what holds now
- Full text, with the questions and disagreements:
  `git show c6c70f4:docs/adr/0023-routing-and-control.md`

Code and other records cite the section numbers and labels, so they stay as they were.

## Context

ADR-0022 gave a flow with one edge per source, no loops and "first free" as the only rule.
Real lines send parts by variant, share work among machines, rank waiting parts and send
some back for rework.

## Decision

### 1. Rules checked at load

- Edges leaving a component are tried in written order. The last has no `when`, so every
  part has a way out, and no edge follows one without `when`.
- `choose` needs two or more targets. `split` names two or more, with shares that sum to
  100 %, and stands instead of `to` and `choose`.
- `control` is in the model file only, never in an include.
- Every component needs its connections, so the spec §4 example was completed (disagreement 6).
- At most 1,024 edges leave a component and 1,024 targets stand on an edge, so a record of
  the choice always fits the trace.
- An entry of `cycle_time_by_variant` follows the rules of `cycle_time`. A Machine
  whose entries cover every variant that can reach it needs no `cycle_time` (from v0.3);
  an Assembly and a Split always do. What can reach it are the variants of every Source
  from which the flow or a `rework_to` leads to it. Of the conditions on the way only one
  on `material` counts. In a model with materials, only the variants that a material
  reaching the machine can have count: after an Assembly, those of the main part.

### 2. Vocabulary, conditions, hash

- Rule names are typed enums in `taktsim-model`. A catalog says which words it honours
  (`with_routing`); the others are unknown keys.
- A condition is about the part: `variant`, `priority`, with an Inspection `quality`
  and `reworks`, and in a model with materials `material` (ADR-0054 §2). It never reads an observable.
- A condition is stored in canonical text, so its spelling changes no hash.
- `control` is in the system hash, because a dispatching rule changes what a line produces
  and a calibration must not survive that change.

### 3. From a part to a route

1. The first edge whose `when` holds, decided once, when the part is ready to leave.
2. Then the target on that edge: the only one, a `split`, or a `choose` rule.

A part whose target is full waits; it never takes another edge. **H2:** each part has its
own route, so a part for a free target passes one that waits for a full target.

### 4. Split

One edge holds the shares. One draw per part that leaves, on the `route` stream, over sorted
target ids. A part drawn ahead that gives way to a more urgent order (ADR-0056 §2) hands its draw
to the next part on the edge.

### 5. Choice rules

| Rule | Ranks targets by, after "has room" |
| --- | --- |
| `first_free` (default) | nothing: the first that accepts; event order decides ties |
| `preferred` | position in the list |
| `shortest_queue` | units there, reserved places and other holders' offers |
| `lowest_utilization` | time worked per place, in exact integers |

- Targets tell their upstreams of each change with `Status`, only where a rule asks. Room
  means a free place, not down, an empty return lane and inside working time.
- **A waiting part moves when another target gets room.** When an instant ends, no part
  stands at a full target while another on its edge has room.
- A `Status` says when the receiver's own `Accept` follows it, and nothing moves while that
  is due (disagreement 13). A holder whose described part has gone answers `Decline`
  (disagreement 14).

### 6. Dispatching rules

A rule on a station ranks every part waiting for it. Lower wins; ties go to the oldest.

| Rule | Ranks by |
| --- | --- |
| `fifo` | the time the part became ready, across all upstreams |
| `earliest_due_date` | due date; none sorts last |
| `shortest_processing_time` | mean time on this machine (needs `cycle_time_by_variant` to matter) |
| `minimum_setup` | same variant first, then the cheapest change, measured from the last part committed |
| `priority_class` | the higher priority |

- The station picks after every offer of the instant is in, through a `Pick` timer, so the
  result does not depend on the order components are listed in.
- Its rule replaces an upstream Buffer's `discipline`. `fifo` is not the same as no rule:
  without one, a merge takes the oldest offer.
- `minimum_setup` takes one place at a time at one instant (disagreement 17). At the first station
  of a Line with a `setup` it ranks by the Line's (ADR-0058 §1).
- Means are those of what the sampler draws, a cut-off normal included.

### 7. Due dates and priorities

- `due_in` counts from creation and needs `interarrival`. A date past the end of the clock
  is no date, so no run fails by its seed.
- `priority_mix` replaces `priority`. Both are drawn once per batch.

### 8. Loops

Finite places in a loop can lock up. So:

- **L4. A return never waits.** A part sent back goes straight into a return lane at its
  target, ahead of new parts. Where all ways back of a loop go to one station and new parts
  enter only there, the lane is bounded by C, the sum of `capacity` in the loop; elsewhere it
  has no bound (ADR-0053 §3), nor in a loop with a Split (ADR-0055 §3).
- A *loop* is a largest set of components that all reach each other, over the flow edges and
  every `rework_to`. A *gate* is a component of it whose every leaving edge can leave it (all
  its targets are outside, or it is a `split` with a target outside).
- A *way back* is every `rework_to`, and each target of a gate's `split` from which the flow
  edges alone lead back to the gate (ADR-0053 §1). With the ways back left out, the flow has no
  cycle. Each goes to a station that takes returns, and among components that all reach each other
  over the flow edges alone, the splits back all go to one. `when` alone is no exit.
- Anything else is refused with a fix. Each refusal can be relaxed later.

### 9. The decision record

- A routing choice is written when the part leaves, and a dispatching pick when the part
  arrives, or, when a Buffer applies the station's rule, as the Buffer answers the `Accept`. So a
  record exists exactly when the choice had an effect.
- It is a record kind of its own (5, `Context::decide`); core never looks inside.
- **A record explains itself:** its own fields give its choice again. `first_free` is the
  exception, since event order chose; it only states the target. So
  is a record marked `crossed`, where an `Accept` crossed a move at that instant.
- **C2.** A dispatch lists its best 1,024 candidates and the total.
- Orders nobody declared (a Buffer's discipline, the oldest offer) write no record.
- Rule codes 128 to 255 are reserved for a package's own rules.

### 10. Messages

Tags 13 to 19: `Status`, `OfferOf`, `Return`, `RouteDecision`, `DispatchDecision`,
`EdgeCondition`, `Pick`. A model without routing keeps its event bytes and its cost.

### 11. Streams

`route` with a `split`, `priority` with `priority_mix`, `due_in` with `due_in`. Adding one
shifts no other.

### 12. Runtime invariants

The return lane stays within its bound, where it has one; a free place and a waiting return
never stand together unless the station is down or outside working time; §5's rule on
standing offers.

### 13. What a type states for a rule

A type states facts (`StationFacts`): whether it routes, reports status, keeps work,
its places, mean times and setups, takes returns, sends rework or sets quality. A rule on a
type that lacks a fact it needs is refused at load, so a new station can never silently get
a default. A dispatching rule also needs upstreams that route.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §3 a route per part | only the head of the queue has a route | one full target starves the others |
| §5 parts that move | commit when ready | a part waits beside an idle machine |
| §8 the return lane | letting a line lock up and reporting it, or sizing buffers | results look fine until then; no size is enough |
| §9 a kind of its own | a note, or neutral fields in core | readers could not find it; core would learn rules |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The words `when`, `choose`, `split`, `control.dispatch`, `due_in`, `priority_mix`, `cycle_time_by_variant` and the rule names | a format migration |
| First match, waiting at a full target, each rule's rank and ties, the loop rule | every routed result |
| `control` in the system hash | every hash of a routed model |
| Record kind 5, its layout and codes, the tags | a new trace format |
| `StationFacts`, `Domain::ROUTING` | every later package |

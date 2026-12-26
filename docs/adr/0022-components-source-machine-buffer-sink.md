# ADR-0022: Components: Source, Machine, Buffer, Sink

- Status: accepted (2026-11-30, by the owner, explicitly); condensed 2026-12-21
- Changed since by ADR-0023 (routing), ADR-0028 (a limit on parts), ADR-0029 (cost of the
  checks), ADR-0034 (`sequence`), ADR-0035 (Inspection), ADR-0037 and ADR-0041
  (calendars), ADR-0039 (setup notes), ADR-0067 (§5, §6, §8, several kinds of stop), ADR-0068 (§5, §8, people), ADR-0069 (§5, §8, equipment), ADR-0054 (§5, an Assembly),
  ADR-0055 (§5, a Split), ADR-0056 (§7, orders), ADR-0057 (§4, §8, §10, a paced line) and
  PR #279 (§4, §6, a cycle that ends as a breakdown starts); the text below is what holds now
- Full text, with the questions and the check table that tests cite:
  `git show c6c70f4:docs/adr/0022-components-source-machine-buffer-sink.md`

Code and other records cite the section numbers and labels, so they stay as they were.

## Context

This is the first component package. Later ones copy its names, states and message
protocol, so they are expensive to change.

## The vocabulary

The keys and their meaning are in the model schema. The rules behind them:

- `batch` and a Machine's `capacity` are at most 65,535, so that a model that loads runs on
  every PC. For the same reason the Buffers an on-demand Source fills through Buffers alone
  hold at most 65,535 places together (question 20 a). A run that grows without limit ends
  at 1,000,000 parts (question 20 b, ADR-0028).
- Every path from an on-demand Source to a Sink passes a station (a Machine or an Inspection), and no repeating time is a
  constant `0s`: otherwise time could stand still.
- `mtbf` is the up time from the end of a repair to the next failure, and comes with `mttr`.
  `mtbf: 6h` is a constant, not a mean: a machine then fails exactly every 6 h. The owner
  kept this on purpose; the docs say to name a distribution.
- A parameter says what the system is, never how a run is computed. Factory words stay in
  this package, never in core or the record format.

## Decision

### 1. Hash and normalized form

A written default stays written (N1), so `capacity: 1 parts` and nothing are two hashes. An
absent key is left out. `variants` and `setup.matrix` are sorted.

### 2. From document to run

- `taktsim-components` depends on the model, trace and core crates, never the reverse.
- `Registry` holds the catalog and the builders and is generic over a `Domain`.
  `Prepared` holds the engine with its header and limits, so a header cannot name a run
  that did not happen.
- The seed is the option's, then the model's, otherwise an error; never entropy. Another
  horizon makes a new version of the model (`Model::with_horizon`).
- What spans a document is checked at load (`Catalog::with_check`), so `validate` sees it.

### 3. Flow

A type's `PORTS` says which edges it may have. With several targets, the part goes to the
first that has room, in list order. If room opens at several at one instant, event order
decides. A merge serves the oldest offer. ADR-0023 adds conditions, rules and loops.

### 4. The protocol between neighbours

- **Blocking after service:** a machine starts without asking, and a finished part keeps its
  place until the next component has room.
- `Offer`, `Accept`, `Arrive`: a part moves only after its place is promised. `Decline`
  answers an `Accept` when nothing is left, and `Withdraw` takes an offer back. Each `Accept`
  gets one reply at the same instant.
- Free room beside a waiting offer, or a waiting part with no offer, is never left standing,
  except while the station is down, off or stopped, and with a dispatching rule until its `Pick` or
  the reply it waits for (ADR-0023 §6).
- An `Accept` that crosses a `Withdraw` is answered by what the outlet has now, a part or a
  `Decline`, and the `Withdraw` is sent again.
- No deadlock: a waiting chain always ends at a component that can act.
- A failed machine moves nothing, but takes a part it already promised to take, and lets go of a
  unit that needs no `Accept` if its cycle ends as the failure comes (ADR-0037 §5).
- The stations of a Line with a `takt` move their units only when it advances (ADR-0057 §3, §7).

### 5. States

A state is computed from what the machine holds; the first line that holds wins.

| State | When |
| --- | --- |
| `off`, `stopped` | its calendar says so (ADR-0037, ADR-0041) |
| `unattended` | a repair, a stop, a changeover or a step of a cycle waits for its people (ADR-0068 §4, §8) |
| `unequipped` | a unit is there and waits for the station's equipment (ADR-0069 §4) |
| `down` | failed, repair running; or in a breakdown of its `stops` (ADR-0067) |
| `stopped` | in a planned stop of its own `stops` (ADR-0067 §4) |
| `setup` | a changeover is running |
| `busy` | at least one unit is in its cycle |
| `blocked` | no unit in a cycle, a finished one waits, or a piece of one that a Split took apart (ADR-0055 §2), or a new unit waits for its Line to run empty and change over (ADR-0058 §3) |
| `idle` | none of these, and a Source reaches it with no station on the way |
| `starved` | none of these, and every path from a Source passes a station |

**Idle against starved.** Both wait with an empty machine; the difference is where to look.
*Starved* means another station has not delivered, so look upstream. *Idle* means nobody
asked: a Source reaches this station directly or through buffers alone, even if a machine
feeds it as well, so its waiting says something about demand. The rule is fixed when the
model is built and counts stations (`STATION`), not the type Machine. An Assembly is *idle* only
if every material of its list has a supplier that a Source reaches that way (ADR-0054 §3).

Allowed changes, beside `off`, `stopped`, `unattended` and `unequipped`, which every state may enter and leave: `idle`
and `starved` go to `busy`, `setup`, `down`, and to `blocked` at the first station of a Line that
changes over together (ADR-0058); `setup` to `busy`, `down`, and at a station of such a Line to
`idle`, `starved` and `blocked`, while the others change over; `busy` to `blocked`,
`setup`, `down`; `blocked` to all but itself; `down` to all but itself. `busy` never
goes straight to `idle` or `starved`: a finished part passes through `blocked` first, if only for
zero time. `idle` and `starved` never turn into each other. A Source is `waiting` or `blocked`; a Buffer has
no state.

### 6. Failures

`mtbf` with `mttr` is one kind of breakdown. `stops` names several and says what each counts
(ADR-0067); a station has one or the other.

- The clock counts up time whatever the machine does, so a machine can fail while idle,
  blocked or in setup. All its units stop, and each resumes with the time it had left, but for
  a cycle that ends at that instant and may let its unit go (ADR-0037 §5). Up
  time starts again at the end of a repair, so availability is MTBF/(MTBF + MTTR) in the
  long run. On a calendar the model says what these clocks do (ADR-0037 §5).
- A wait that ends past the simulation clock's limit (about 584 years) never ends, and the
  report says so (`ClockEnd`), so whether a run fails never depends on the seed.
- A component that sends itself more than 1,000,000 events at one instant ends the run with
  `RunFailure::ClockStopped` (question 21 b).

### 7. Setup, batch, capacity, Source, attributes

- The first unit costs no setup. A change of variant takes the `matrix` time if it has the
  pair, otherwise `per_variant`. A `0s` entry is no changeover. A changeover waits until no
  unit is in its cycle; one that a Line makes together, until the line is empty (ADR-0058 §3).
- Units start in arrival order, and leave in the order they finished, among those meant for the
  target asking. A batch is made at one instant, with one variant and one
  priority.
- **S2.** The first batch comes after the first interval, not at time zero. A blocked Source holds its parts, and the next interval starts when the batch has
  left. So `interarrival` is an offered rate, reached only if there is room.
- Without `interarrival` a Source makes a part whenever the next component takes one. With
  `releases: orders` it does so only while a released order has units left (ADR-0056 §2).
- Lead time and WIP count from release, when the part leaves its Source.
- Attributes travel in `Arrive`, not in core. A higher `priority` goes first; absent is 0.
- A Buffer chooses its part when the `Accept` arrives, by entry order, never by item number.

### 8. Streams and ties

Streams are keyed by component id and purpose, and the names are a contract: Source
`interarrival`, `variant`; Machine `cycle_time`, `failures`, `repairs`, `setup`; Line `setup`
(ADR-0058 §6), two for each kind of stop (ADR-0067 §5), an Operator's `walking_time` (ADR-0068 §6), and `loading_time` and `unloading_time` (ADR-0068 §8), and an Equipment's `return_time` (ADR-0069 §6). Each is taken only when its key is there, and `variant` only with two or more variants, never with
`sequence`.

At one instant, lower goes first: 0 `Failure`, 1 `Repaired`, `StopOver` and a person's arrival, 2 calendar messages,
3 `CycleDone` and `SetupDone`, 4 `NextArrival`, 5 `Arrive`, `Return` and `Status`,
6 `Accept`, 7 `Decline`, 8 `Offer`, `OfferOf`, `Withdraw` and a
Line's `TaktOver`, 9 `Pick`, 10 `StopDue`, 11 giving out equipment (ADR-0069 §6), 12 giving out people (ADR-0068 §6). A Line's other messages go with 5 (ADR-0057 §7).

### 9. Trace

- States reach the trace as notes (`Context::note`, record kind 4), one at the start and one
  per change, so replay checks them. Units in cycle are 0 while down.
- The end marker states the run's end time and outcome.
- Message tags and fields are in `message.rs`, format `taktsim-components/4` (ADR-0061 §7). A
  tag or a field never changes its meaning.

### 10. Runtime invariants

- Source: created = emitted + held, held at most one batch.
- Machine: units and reserved places within `capacity`; only the changes of §5; no setup
  while a unit is in its cycle.
- Buffer: fill and reservations within `capacity`.
- Sink: received = delivered.
- All: §4's rule that nothing is left standing; in a Line with a `takt`, at its advances (ADR-0057 §8).

### 11. Registry

`standard()` lists the types, and `with::<T>()` adds one. A type from outside can reuse
`FlowMessage` but not extend it (question 15).

### 12. In ADR-0020

A setting of the method is never a component parameter, and the catalog, not the loader,
decides what may connect to what. `schemas/model/1.0.json` is the standard catalog's schema; a
second domain gets its own file, `schemas/<catalog>/1.0.json`, and no document names its catalog
(question 17).

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §4 offer and accept | credits given in advance | an idle neighbour's credit leaves another blocked beside a free place |
| §7 a holding Source | an unbounded backlog | memory without limit in an overloaded model |
| §9 notes | rebuilding states from events | the state machine twice, which can drift |
| §11 a table | the `inventory` crate | it puts `unsafe` code in our crate without the lint seeing it |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| Type names, keys and their meaning; N1 | a format migration; every hash |
| States, the protocol, failure, setup and Source rules, lead time from release | every result and trace |
| Stream names, priorities, tags | every draw and trace |
| The limits | lowering one breaks models; raising one breaks none, but `batch` or `capacity` above 65,535 means checking §6's 1,000,000 events again, which was chosen from it |
| `Domain`, `ComponentType`, `Registry`, `Prepared` | every client |

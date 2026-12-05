# ADR-0029: A conservation check at fixed cost

- Status: proposed (accepted by review when its pull request merges)
- Date: 2026-12-05
- Amends: ADR-0018 ("Components are trait objects", "Checks"), ADR-0028 §6, §7 and
  Consequences, ADR-0022 §10
- Spec: §2 principles 3, 4 and 7, §4 (conservation), §7 Layer 3 (runtime self-checks);
  ADR-0007, ADR-0010, ADR-0016, ADR-0018, ADR-0022, ADR-0028

## Context

After a component starts or handles an event, core compares the items the component
reports holding with its own records (ADR-0018). The report is `held_items`: the
component lists, from its own data structures, every item it holds, and core sorts the
list and compares it. For k items held that costs O(k log k) per event at that component.
A run that grows behind one uncapped Buffer then slows down as the square of what the
Buffer holds: on a developer's machine a checked run took 11.5 s to put 20,000 parts in
one Buffer, 4 times what 10,000 took, while the same run unchecked reaches the limit of
1,000,000 items alive (ADR-0028) in about a second. Every CLI run is checked, so the limit
ended such a run only after hours (ADR-0028 §6), which recommended a check that costs a
fixed amount per item moved, before v0.1.

The reviewer of ADR-0028 added the condition this ADR keeps: the check must still compare
what each component itself reports with core's records, which is what ADR-0018 relies on.
Reading back core's own counts would compare core with core and check nothing.

Measured numbers below come from a developer's machine (x86-64 Linux, 12 CPUs, release
build, while another build ran beside it). They show the shape of a cost, not that a
target is met (ADR-0010).

This is an engineering decision: it adds no dependency, changes no format and no run's
output, and loses no guarantee (§3). It has no questions for the owner.

## 1. What the check guarantees today

After every call of component c's `start` or `handle`, with checks on, core holds the
multiset R that c reports and the set H of items it records c holding, and finds, in this
order:

| Problem | When | Report |
| --- | --- | --- |
| `ReportedTwice` | an item is in R twice | the smallest such item |
| `NotHeld` | an item in R is not in H: in transit, held by another component, disposed of, or never created | the smallest such item |
| `CountMismatch` | otherwise, \|R\| ≠ \|H\|: core records c holding an item it does not report | both counts |
| `Unbalanced` | otherwise, created ≠ held + in transit + delivered + scrapped + consumed: an engine bug | both totals |

The run stops at that event with the component, the time and the last 32 events. Only the
component called can have changed, so checking it is checking every component (ADR-0018).
The guarantee rests on one duty of the component: R comes from the data structures it acts
on. A `held_items` that read a stale copy would defeat it.

## 2. Options

| | O1. Keep the full list | O2. Core's own counts | O3. A running fingerprint of holdings | O4. A ledger of moves | O5. The full list now and then |
| --- | --- | --- | --- | --- | --- |
| What is compared | c's list with core's records | core with core | c's (count, Σ h(id)) with core's | what c's structures took in and let go of during the call with what core recorded c moving | c's list, at some events |
| Cost per event | O(k log k) | O(1) | O(1) | O(m log m), m entries of the call | O(log k) amortized |
| Catches what §1 catches | yes | nothing of c's | a difference of one item, always; of two or more on each side, unless the hash sums collide | yes, at the same event, with the same report (§3) | yes, but events later, the run past the slip |
| Names the item | yes | no | no: needs a full list to say which | yes | yes, late |
| Memory | one reused buffer | none | none | one reused buffer per component, a call's entries | one reused buffer |
| Change to components | none | none | containers keep the fingerprint | containers write the ledger | none |

**O4.** It is the only option that is both exact and independent of k. O2 is what the
reviewer ruled out. O3 is O(1), but its guarantee becomes "unless a hash sum collides": a
deterministic but real hole, and a weaker check (principle 4). O5 lets a run continue past
a slip, and a report events late points at the wrong event.

## 3. Why the ledger catches exactly what the full list caught

A component that keeps a `Ledger` writes +1 for each item its data structures take in and
-1 for each they let go of. During the same call core writes, for that component, +1 for
each item it creates or receives and -1 for each it transfers or disposes of. After the
call core sums both by item, and for every item x where they differ by d(x) ≠ 0:

- **Before the call, c's structures held exactly H.** Before its first call c held
  nothing, nor did core's records; after each call the same comparison passed, or the run
  stopped for good (ADR-0018: a failed engine refuses every later run).
- **So now c holds** R(x) = H(x) + d(x) of each item, H(x) being 1 if core records c
  holding x now, else 0, and R(x) = H(x) for every other item.
- **The full list's report follows from those items alone:** an item with R(x) ≥ 2 is
  reported twice; one with R(x) ≥ 1 and H(x) = 0 is not held; otherwise
  \|R\| = \|H\| + Σ d(x). Core takes the smallest item of each kind, as the sorted list
  did, so the report is the one `held_items` would have given, word for word.
- **One more problem only a ledger can show:** R(x) < 0, an item let go more often than
  taken in. No list can hold an item minus once, so it means the ledger is written beside
  the structures instead of by them. It is reported first, as
  `ConservationProblem::LetGoUnheld` ("its ledger lets go of item 7, which it does not
  hold").

`Unbalanced` is core's own identity and does not change. Each slip, with the same text in
both checks (`every_violation_the_full_list_catches_is_caught_through_the_ledger`, three
runs each: ledger, list, both):

| Slip in the component's structures | Report |
| --- | --- |
| keeps the arriving item twice | `ReportedTwice` |
| receives an item and does not keep it | `CountMismatch` |
| keeps an item and drops another it held | `CountMismatch` |
| sends an item on and keeps it | `NotHeld` |
| keeps again an item it sent on earlier | `NotHeld` |
| keeps an item that was never created | `NotHeld` |
| (core's totals corrupted) | `Unbalanced` (`engine_bookkeeping_errors_are_conservation_errors`) |
| lets go of an item it does not hold (ledger only) | `LetGoUnheld` |

`the_ledger_and_the_full_list_agree_on_any_line` (property) runs generated lines with a
random slip at a random event three ways and finds the same outcome, error text or counts.

**What the report rests on.** Before, on `held_items` reading the structures the
component acts on; now, on the ledger being written by them. In the standard catalog the
structures write it themselves (§5): a Buffer's, Machine's or Source's parts live only in
containers whose every insertion and removal writes the ledger, and which give no mutable
access to the item. A part moving between a Machine's queues is written out of one and into
the next, so a part lost between them is caught as before. Nothing the full list caught
escapes. A package's component that writes its ledger beside its structures instead of by
them can miss a change the list would have shown
(`a_ledger_not_written_by_its_structures_is_caught_only_in_full`): the same kind of duty
`held_items` carries, now on the ledger. Three things keep it visible:

- the ledger is opt-in: a component without one is checked through `held_items`, as
  before;
- `Engine::check_in_full` checks every component through both, for a package's tests; a
  run that passes shows that the ledger and the list agree at every event;
- the standard catalog's generated models (`generated_chains_keep_their_invariants`,
  `generated_acyclic_graphs_keep_their_invariants`,
  `generated_routed_graphs_keep_their_invariants`) also run under it.

So the property checked at run time, that what each component reports holding equals core's
records after every event, is the same, and so is what reports a slip. Principle 4 loses
nothing, and there is no question for the owner.

## 4. The design in core

- **`Ledger`**, a public type: `new`, `took(item)`, `let_go(item)`, `len`, `is_empty`.
  Internally a list of (item, ±1) that the engine reads and empties after each call. In a
  run without checks, nobody reads it, so the engine closes it when the component is added,
  and writing is then a no-op: it never grows.
- **`Component::ledger(&mut self) -> Option<&mut Ledger>`**, a new trait method that
  defaults to `None`. No package breaks; one that keeps a ledger returns it, the same
  answer every time, and does nothing else in it.
- **The engine's side.** `create_item`, `transfer`, `receive` and `dispose` write the move
  in a list of the call, with checks on only.
- **The check** after each call: the component's invariants, as before; then its ledger
  against the engine's list, if it keeps one, else `held_items` in full; then core's
  identity. Problems in the order of §3: `LetGoUnheld`, `ReportedTwice`, `NotHeld`,
  `CountMismatch`, `Unbalanced`.
- **`Engine::check_in_full()`**: also compares every component's `held_items` in full after
  each call, at O(k log k). Off by default; for tests.
- **`ConservationProblem::LetGoUnheld { item }`**: the enum is `#[non_exhaustive]`, so a
  new variant breaks no caller.
- **Determinism.** No hashing and no hash map: the entries are sorted as (item, ±1) pairs,
  a total order on equal values, so any sort gives the same result; integer sums only. The
  check reads; it writes nothing to the trace and changes no run. Traces, results and
  golden snapshots are byte for byte the same.

## 5. The standard components

`taktsim-components` gets two crate-private containers, `KeptQueue<T>` over a `VecDeque`
and `KeptMap<K, V>` over a `BTreeMap`. Reading goes through `Deref`; every method that
adds or removes takes the ledger and writes it; a map whose key is the item also lets its
values change, never the key. Buffer (`parts`), Source (`held`) and Machine (`lane`,
`waiting`, `cycles`, `finished`) keep their parts only in these and return their ledger. A
Sink holds nothing and keeps none: its list is empty, so the full check costs O(1) there.
`held_items` stays, for `check_in_full` and for packages that read it.

## 6. Cost

Per call, with checks on: the component's invariants, one call to `ledger`, and a sort of
the call's entries, m of them, both sides: 2 when a Buffer takes in a part, 2 when a
Machine starts a cycle (out of `waiting`, into `cycles`), up to 2 × 65,535 when a Source
creates a batch. O(m log m), never depending on how much the component holds. Without
checks: one branch per move, in the engine and in each ledger write; the ledger is never
read.

Measured on the developer's machine, CPU time of the run's thread, release build, the
binaries before and after run alternately, best of three:

| Run | Before | After |
| --- | --- | --- |
| A part a second into a Buffer of 10¹² places, to the limit (1,000,278 s), checked | hours: 20,000 parts in 11.5 s, × 4 per doubling | 0.68 s |
| The same, unchecked | 0.67 s | 0.68 s |
| Spec §4's reference line (`taktsim-bench`'s model), 10,000 h, checked | 0.62 s | 0.51 s (−18 %) |
| The same, unchecked | 0.416 s | 0.424 s (+2 %) |

A checked run of the runaway now costs what an unchecked one does. An ordinary checked run
is faster, since the Buffer of 20 places is no longer sorted after each of its events. An
unchecked run pays a branch per move, about 2 %, within noise of that machine.

The instruction-count benchmarks (ADR-0016) need Valgrind, which that machine lacks; CI's
`bench` job measures them on the pull request. `instructions_line` drives the reference
line with checks on, where a Buffer holds at most 20 parts, so a large change either way is
not expected; if it rises past 10 %, that is an entry in `ci/bench-accepted.txt` for the
review.

Component invariants are the components' own and unchanged. One still costs O(k): a
Source's "a batch has one priority and one due date" reads its whole batch, at most 65,535
parts, after each event. In routed mode a Buffer's choice of part reads every part it holds,
checked or not. Neither grows without bound behind an uncapped Buffer fed one part at a
time, which is the case of ADR-0028 §6; both are follow-ups if a model needs them.

## 7. Tests

`crates/taktsim-core/src/ledger.rs` (unit): `the_same_moves_in_any_order_agree`,
`each_problem_is_the_one_a_full_report_shows`, `the_first_problem_wins_as_in_a_full_report`,
`a_closed_ledger_writes_nothing`. `crates/taktsim-core/src/engine.rs` (unit):
`the_moves_of_a_call_are_kept_only_for_its_check`, the engine's list emptied by each check
and never written without checks.

`crates/taktsim-core/tests/ledger.rs`, with a test station whose list writes its ledger:

- `every_violation_the_full_list_catches_is_caught_through_the_ledger`: each slip of §3, at
  the same event with the same text through the ledger, the list and both.
- `the_ledger_and_the_full_list_agree_on_any_line` (property): generated lines, a random
  slip at a random event or none; the three checks give the same outcome.
- `a_ledger_that_lets_go_of_an_item_it_does_not_hold_is_caught`: `LetGoUnheld`.
- `a_ledger_not_written_by_its_structures_is_caught_only_in_full`: the boundary of §3.
- `a_component_with_a_ledger_is_never_asked_for_its_full_list`: 3,001 checks of a station
  holding up to 1,000 items read its list 0 times, and its ledger never holds more than one
  entry at the end of a call; without a ledger, or in full, 3,001 times.
- `a_run_without_checks_writes_nothing_in_ledgers`.

`crates/taktsim-components`: the unit tests of `kept.rs` (every change written, no read
written); `a_checked_line_that_grows_without_limit_ends_the_same_way` (`items_alive.rs`):
ADR-0028's runaway, checked, ends at 1,000,278 s with 1,000,001 items alive and the same
failure as unchecked, in about 8 s in a debug build; the generated models of
`properties.rs` under `check_in_full`. Every existing test passes unchanged, golden traces
included.

## Consequences

- A checked run costs, per event, what the component moved, not what it holds. ADR-0028's
  limit ends a runaway behind an uncapped Buffer in about the time an unchecked run takes,
  in the CLI too.
- What each component reports holding is still compared with core's records after every
  event, with the same reports; a ledger written beside the structures, a new kind of slip,
  is reported as `LetGoUnheld` when it shows, and `check_in_full` finds the rest in tests.
- `Ledger`, `Component::ledger`, `Engine::check_in_full` and
  `ConservationProblem::LetGoUnheld` are public in `taktsim-core`. A component package that
  wants the fixed cost writes its ledger where its structures change; one that does not
  keeps the full check.

## One-way doors

Before v0.1 ships each costs a code change; the cost below is after.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| `Component::ledger`, default `None`: a component that returns a ledger is checked through it, else through `held_items` | every component package's trait impls | removing the method breaks packages that implement it (semver major); its default keeps adding it free | `a_component_with_a_ledger_is_never_asked_for_its_full_list`, the doc test of `Component::ledger` |
| `Ledger` with `new`, `took`, `let_go`, `len`, `is_empty`; closed in a run without checks | what a package calls | removing or renaming a method is semver major; more methods are free | the doc tests of `Ledger`, `a_run_without_checks_writes_nothing_in_ledgers` |
| A ledger's report is the one the full list gives (§3); `LetGoUnheld` first | the error a slip produces, which tests and agents read | another order changes reports; the variant's removal is semver major | `every_violation_the_full_list_catches_is_caught_through_the_ledger`, `the_ledger_and_the_full_list_agree_on_any_line`, `the_first_problem_wins_as_in_a_full_report` |
| `Engine::check_in_full` | packages' tests | removing it breaks their tests (semver major) | `a_ledger_not_written_by_its_structures_is_caught_only_in_full`, `properties.rs` |

`KeptQueue`, `KeptMap` and the engine's list of moves are crate-private: free to change.

## Amendments

Written where they stand, with this ADR's acceptance:

- ADR-0018, "Components are trait objects": a component also has `ledger`. "Checks": the
  report is the ledger where the component keeps one, compared in O(m log m) for m moves of
  the call; `held_items` otherwise, or under `check_in_full`.
- ADR-0028 §6: the follow-up it recommends is this ADR; a checked runaway behind one Buffer
  now reaches the limit in about the time of an unchecked one. §7 and Consequences say the
  same, and name the new test.
- ADR-0022 §10: a check no longer costs O(k log k) for a full buffer.

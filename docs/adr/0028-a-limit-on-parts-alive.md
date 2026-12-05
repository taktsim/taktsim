# ADR-0028: A limit on parts alive

- Status: accepted (2026-12-05, PR #85), by review; §6 resolved by ADR-0029
- Date: 2026-12-05
- Resolves: ADR-0022 question 20 (b) and disagreement 13; amends ADR-0022 (§7's
  consequences, question 20, the one-way doors) and ADR-0024 §3 and §9
- Spec: §2 principles 2 to 4, §4, §7 Layer 3; ADR-0007, ADR-0010, ADR-0018, ADR-0021,
  ADR-0022 §6 and §7, ADR-0024 §3, §8 and §9, ADR-0025 §8

## Context

A timed Source whose intervals are short against what the line can take fills a Buffer
of 10¹² places, which loads (ADR-0022 §7: a Buffer behind a timed Source stays
uncapped, as page 5 needs). A Source whose interval keeps drawing 0 ns does the same at
one instant: the budget of ADR-0022 §6 counts events a component addresses to itself, and
with a batch of 65,535 one event makes 65,535 parts. Such a run grows until memory
decides, at a different point on every PC. Principle 3 asks that it end the same way
everywhere.

The owner accepted ADR-0022 with every recommendation, and question 20 (b)'s was "a typed
limit on parts alive", left to a separate change. This ADR is that change. It is an
engineering decision within that direction: it adds no dependency, needs no exception to a
principle, and changes no format. Nothing here is the owner's to decide, so it has no
questions for the owner (CLAUDE.md, "Roles").

Measured numbers below come from a developer's machine (x86-64 Linux, release build). They
are used for two things only: bytes per item, which follow from 64-bit data structures,
not from the machine, and the shape of a growth curve. Neither is cited as evidence that a
target is met (ADR-0010); the measurement for the record is M13's, on the CI proxy.

Core calls a part an *item*; so do the trace, the result (`items_alive`) and this ADR's
names. "Parts alive" in the title is ADR-0022's wording.

## 1. What is counted

| | C1. Items alive in the run: created minus disposed of | C2. Items in one component | C3. WIP as the KPI fold counts it, from release | C4. Bytes |
| --- | --- | --- | --- | --- |
| What memory holds | yes: each has an entry in core's map and a place in its holder | one component's share | leaves out a blocked Source's batch, which takes memory | yes |
| The same on every PC | yes | yes | yes | no: allocators and platforms differ |
| Catches many components growing together | yes | no | yes | yes |
| Agrees with a number users see | `items_alive` in the result, core's held plus in transit | no | `wip` | no |

**C1.** It is what bounds memory, and it is core's `held + in_transit`, the result's
`items_alive` (ADR-0024 §3). C2 would cap Buffers, which page 5 needs large and the owner's
answer keeps uncapped. C3 misses 16 Sources each holding a batch of 65,535 parts. C4 cannot
be the same on every PC.

## 2. The value

`MAX_ITEMS_ALIVE` = 1,000,000, fixed, the same on every PC.

**From the minimum machine up.** ADR-0010's minimum machine has 4 GB and 2 cores, so up to
two replications at once; the spec's target for one run is 2 GB. Peak resident memory per
item alive, measured as the growth of the process's peak over runs of 250,000 to 4,000,000
items: about 218 bytes for an item in a Buffer (core's map, the Buffer's queue, its slack),
about 114 bytes for an item held by a Source's batch. At 1,000,000 items that is some
220 MB a replication: two fit beside the operating system on 4 GB, and one is a tenth of
the 2 GB target. Four million would be about 0.9 GB each, 1.8 GB for two, too close to
4 GB with an operating system and an office suite open. The KPI fold reads the trace after
the engine is gone (ADR-0024 §8), so its memory comes after, not on top.

**From the models down.** One `batch`, one Machine `capacity` and one on-demand fill hold at
most 65,535 parts each (ADR-0022 §7); 1,000,000 is about 15 times that, the same reading as
`TIMERS_PER_INSTANT`. Page 5's queue needs "far more places than the queue ever reaches":
hundreds, and the M/M/1 reference model uses 1,000. A real line holds thousands.

So the limit ends runs that grow without bound, and a model whose queues are sized for a
real line never meets it. A model that holds more than a million items at once, which
loads, now fails instead of running; such a model ran until now only if the PC had the
memory, and only slowly (§6).

## 3. No model key, no flag

| | K1. Fixed | K2. A model key, say `experiment.max_items_alive` | K3. A flag or run option |
| --- | --- | --- | --- |
| Format surface | none | a key in every format reader, in the model hash | none in the format; one in every client |
| A run fails the same way on every PC | yes | yes | only with the same flag |
| A user who wants a smaller bound | caps a Buffer: what `capacity` is for | sets the key | sets the flag |
| Later | raising is free; a key or flag can be added | removing breaks models | removing breaks scripts |

**K1.** It has the least surface, and raising the number later is free for every model that
runs today. A key is an optional addition later, if a real model needs more; nothing breaks
then. Lowering the number later is what breaks models.

## 4. Where and how it is checked

In the run layer, beside the budget of ADR-0022 §6, and for the same reasons: core does not
change, and the run layer already sees every record on its way to the trace.

- `Prepared::drive`'s watch, which passes every record to the trace sink, counts
  `ItemCreated` up and `ItemDisposed` down. When the count passes the limit it notes the
  instant and the component that created the item, and sets the engine's cancel flag. Core
  reads that flag before every event, so the run stops right after the event that created
  the item past the limit. The count follows the records, which are the same on every
  platform, so the run stops at the same event everywhere.
- The engine's cancel flag is therefore the run layer's own. The caller's flag (`--max-seconds`,
  Ctrl+C, an experiment's coordinator) is passed on to it before every step and after every
  record has reached the trace sink, so a flag set before or during an event stops the run
  before the next one, as when core read the caller's flag itself.
- The watch also counts, per component, the items it holds; an item in transit counts with
  the component that sent it until its event is delivered. Only the failure reads it.
- Always on, with checks on or off (`--fast` does not change it); counts items, never bytes
  or wall-clock time. Code that drives an `Engine` directly, as the benchmarks do, has no
  limit, as it has no budget.
- If both limits are passed by the same event, `ClockStopped` is reported. Otherwise the
  first passed ends the run, so only one can be.
- Cost: a few integer updates per record, no allocation. The instruction-count benchmarks
  drive the engine directly and do not see it.

## 5. The failure, and what a user sees

`RunFailure::TooManyItems` (`taktsim-components`, `#[non_exhaustive]` enum, so a new variant
breaks no caller):

| Field | Meaning |
| --- | --- |
| `path`, `component` | the entry and id of the fullest component whose type gives an entry to hold fewer (`ComponentType::HOLD_FEWER`); if none of those holds an item, of the fullest component of all. The first in engine order of equal ones |
| `held` | the items it holds, counting those it sent that have not arrived yet |
| `example` | that entry, valid at `path`; none in the fallback |
| `created_by` | the id of the component that created the item past the limit, usually a Source |
| `time` | the instant the limit was passed |
| `items` | items alive when the run stopped: above the limit by the rest of what the event that passed it created (less than 65,535 more in the standard catalog), or, if it was passed while the components started, by everything they created before the first event, since core reads the cancel flag only between events |

`found`, `allowed` and `example` follow ADR-0024 §9's exception for `run.clock_stopped`: the
failure has a fix in the model. **The example is valid at the path** (principle 2), and
written there it lowers the items alive whenever the named component holds more than the
example leaves it (a rare corner, many nearly full Machines fed by Sources without a
batch, can name a Source holding one part, where it changes nothing). Each type says what does that at one of its
components, through a new associated constant with a default,
`ComponentType::HOLD_FEWER: Option<&'static str> = None`, so a package that adds a type
breaks nothing. A type gives one only if it lowers the items alive, not merely moves them:

| Type | `HOLD_FEWER` | Why |
| --- | --- | --- |
| Buffer | `capacity: 100 parts` | a full Buffer holds its upstream back (ADR-0022 §7), and a blocked Source makes no more: the case of a runaway |
| Source | `batch: 1 parts` | a Source holds the parts of its batch until they leave; a Source holding any is timed, where `batch` is allowed |
| Machine | none | a Machine creates nothing: a smaller `capacity` leaves the parts waiting upstream, and the run fails again at the same count |
| Sink | none | it holds nothing |

The failure names the fullest component whose type gives an entry, not the fullest of all
and not the fullest Buffer first. Where 16 Sources hold their batches and a Buffer holds 58
parts, a `capacity` on the Buffer would leave the run failing, while `batch: 1 parts` on the
first Source ends it (`the_fullest_component_is_named_even_beside_a_buffer`). Where a
Machine of 65,535 units is full beside 19 Sources holding 50,000 each, the first of those
Sources is named, and `batch: 1 parts` there brings the count to 965,536
(`a_full_machine_is_passed_over_for_a_source_that_can_hold_fewer`).

If no component whose type gives an entry holds an item, which the standard catalog cannot
reach since the creator of the item past the limit is a Source that still holds it, the
fullest component of all is named with no example, and the text ends "give the line Buffers
with a capacity it can work off, or arrivals it can take"
(`with_nothing_to_write_the_fullest_is_named_without_an_example`).

**CLI.** `run.too_many_items`, exit 2, nothing stored, as for every failed run (ADR-0024 §8).
The error line carries `path`, `time`, `items_alive`, `found`, `allowed` and `example`; no
`recent`, since the last events say nothing a count does not. `describe` lists the type
under `run`'s exit 2. It is not `run.stalled`: that run has no events left.

The CLI test's model has 16 Sources that each release a batch of 65,535 at 1 h into one
Machine, with a horizon of 2 h. Before, it reached its horizon, and the same model with a
thousand such Sources needed some 7 GB, so it finished on one PC and not on another. After,
both stop at the same event on every PC; `batch: 1 parts` written in `s00` makes it run:

```text
$ taktsim run m.yaml
error[run.too_many_items] components[0]: 1048560 items alive at 1h, more than the 1000000 a run allows at once; `s00` holds 65535 of them, and `s15` created the last; let it hold fewer, e.g. `batch: 1 parts`
  found: 1048560 items alive at 1h, 65535 of them in `s00`; `s15` created the last
  allowed: at most 1000000 items alive at once: fewer where they pile up, through Buffer capacities, smaller batches or fewer arrivals
  example: batch: 1 parts
  time: 1h
  items alive: 1048560
$ echo $?
2
```

The runaway of question 20, a part a second into a Buffer of 10¹² places, names the Buffer
(through the Rust API without checks, §6):

```text
components[1]: 1000001 items alive at 1000278s, more than the 1000000 a run allows at once; `queue` holds 999999 of them, and `source` created the last; let it hold fewer, e.g. `capacity: 100 parts`
```

The text of a line no longer repeats its path (`components[0]: components[0]: …`), for this
type and for `run.clock_stopped`, which shares the code: a slip in M7, fixed here. The
message field of the JSON line loses the same prefix; `path` carries it.

**Experiments.** A replication that passes the limit fails like any other (ADR-0025 §8): the
lowest failing seed is the one reported, lower seeds finish, nothing is stored for it, and
the experiment exits 2. A steady-state pilot (ADR-0026) is the same.

**The trace** stops where the run stops: every record of the event that passed the limit is
written, then nothing, with no end marker, as for every failed run (ADR-0021). A reader
sees it as cut off.

**`validate`** does not change: no load-time rule is added, and every model that loads still
loads.

## 6. Checked runs reach the limit slowly behind one Buffer

After every event core checks conservation for the component that handled it, at
O(k log k) for k items held (ADR-0018). A single Buffer that grows makes each event at it
cost O(k), so the run slows down as the square of its size. On the developer's machine, an
order of magnitude only: a checked run reached 20,000 parts in one Buffer in 14 s, so a
million would take hours, while the same run unchecked reaches the limit in about a
second.

So in the CLI, whose runs are always checked, a runaway behind one uncapped Buffer, the
case question 20 names, slows to a crawl long before it would run out of memory, and the
limit ends it only after hours; several Buffers growing side by side are faster, but still
take minutes. A blocked Source holds its batch and waits (ADR-0022 §7), so without an
uncapped Buffer a line does not run away. The limit ends promptly the runs whose items
arrive in large batches, and every unchecked run (the Rust API's `without_checks`,
calibration inner loops later). In no case does a run end differently on two PCs: the
limit, `--max-events` or the user ends it.

A lower limit does not solve this. A minute on that machine is about 40,000 items, below
the 65,535 a model may legitimately fill. The fix is a conservation check that costs O(1)
per item moved instead of O(k) per event. It must still check what each component itself
reports against core's records, as ADR-0018 requires, for instance by having the component
report each item it takes in and lets go and comparing those with core's moves; merely
reading back core's own counts would check nothing. That is core's and ADR-0018's, a change
of its own; it is recommended before v0.1 ships.

*Amended by ADR-0029 (2026-12-05):* that change is made. A component's ledger, written by its
own data structures, is compared with core's records of what it moved, at O(m log m) for m
moves of the event, with the same reports as the full comparison. The checked runaway behind
one Buffer reaches the limit at the same event as unchecked and in about the same time (0.68 s
against 0.67 s on the developer's machine), so the limit ends it promptly in the CLI too.

## 7. Tests

`crates/taktsim-components/tests/items_alive.rs`, with fixed seeds:

- `a_line_that_grows_without_limit_ends_with_the_typed_failure`: a part a second into a
  Buffer of 10¹² places before a Machine of an hour; ends at 1,000,278 s with 1,000,001
  items alive, 999,999 in the Buffer (derived by hand in the test), with the exact text,
  `found`, `allowed` and the example `capacity: 100 parts` at the Buffer, which written
  there runs to its horizon.
- `a_source_drawing_0_ns_fills_one_instant_until_the_limit`: a gamma of cv 10⁶ with a batch
  of 65,535 ends at 0 s after the sixteenth batch, which the budget of §6 would not catch.
- `the_most_items_the_limit_allows_run_untouched`: exactly 1,000,000 alive at once reaches
  its horizon, checks on.
- `one_item_past_the_limit_ends_the_run_at_its_event`: 1,000,001 fails, with the same fields
  checked or unchecked, traced or not; the path is a Source, the example `batch: 1 parts`,
  and written there the model runs.
- `the_fullest_component_is_named_even_beside_a_buffer`: a Buffer holding 58 parts beside
  Sources holding 65,535 each: the first Source is named.
- `a_full_machine_is_passed_over_for_a_source_that_can_hold_fewer`: a full Machine of 65,535
  beside 19 Sources of 50,000: `t01` is named with `batch: 1 parts`, and written there the
  run reaches its horizon.
- `with_nothing_to_write_the_fullest_is_named_without_an_example`: a test type that creates
  1,000,005 items as it starts and gives no entry is named, with no example and the text
  above; the limit, passed while the components start, is overshot by all five.
- `every_types_entry_to_hold_fewer_loads_in_an_entry_of_that_type`: each standard type's
  `HOLD_FEWER` loads, and runs, in an entry of that type.
- `the_trace_stops_after_the_event_that_passed_the_limit`: the trace holds every part of the
  last batch and no event after it, and reads as cut off.
- `a_cancel_flag_still_cancels`: the caller's flag still reaches the engine.
- `a_cancel_set_during_a_run_stops_it_before_the_next_event`: a flag set while the tenth
  event is recorded stops the run after ten events, within a step of 1,000; without the copy
  at every record the run reaches its event limit.
- `the_limit_holds_for_any_batches_around_it` (property): batches released together around
  the limit fail exactly when they pass it, at the batch that does, with the items up to
  it; otherwise the run is untouched.

`crates/taktsim-cli/tests/examples.rs`: `too_many_items_alive_exits_2_and_is_not_kept`
(validate exit 0, run exit 2, the JSON line's fields with the path at a Source and the
example `batch: 1 parts`, nothing kept, the text once, and the example written at the path
runs). A checked run cannot reach the limit behind a Buffer in a test's time (§6), so the
Buffer's case is tested through the Rust API. *Amended by ADR-0029 (2026-12-05):* it can
now; `a_checked_line_that_grows_without_limit_ends_the_same_way` (`items_alive.rs`) runs the
Buffer's case checked, as the CLI does, and ends with the same failure as unchecked.
`describe_is_fresh` with the regenerated `schemas/cli/describe.json`. No golden trace changes:
no reference model comes near the limit.

## Consequences

- Every run of a model that loads ends the same way on every PC: at its horizon, idle,
  at an event limit, cancelled, or with a typed failure. No run is ended by memory, though
  a checked runaway behind one Buffer takes hours to reach the limit (§6). *Amended by
  ADR-0029 (2026-12-05):* it reaches the limit in about the time of an unchecked run.
- A model with more than a million items alive at once, which loads, fails at run time,
  even where the PC had the memory to finish it.
- `RunFailure::TooManyItems`, `MAX_ITEMS_ALIVE`, `ComponentType::HOLD_FEWER` and
  `Roles::hold_fewer` are public in `taktsim-components`; the run layer owns the engine's
  cancel flag.
- Follow-up, recommended before v0.1: an incremental conservation check in core (§6), its own
  ADR amending ADR-0018 (*done: ADR-0029*). M13 measures bytes per item on the CI proxy.

## One-way doors

Before v0.1 ships each costs a code change and regenerated files; the cost below is after.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| `RunFailure::TooManyItems` past `MAX_ITEMS_ALIVE` = 1,000,000 items alive (created minus disposed of), checked in the run layer, always on, no model key or flag | which runs end with a failure, and where the trace stops | raising the number, or adding an optional key, is free for every model that runs today; lowering it, counting differently, or a required key breaks models | `the_most_items_the_limit_allows_run_untouched`, `one_item_past_the_limit_ends_the_run_at_its_event`, `the_limit_holds_for_any_batches_around_it` |
| The failure's fields: the entry of the fullest component whose type gives `HOLD_FEWER` (else of the fullest of all), its count, that entry as the example (else none), the creator of the last item, the instant, the count | every caller that reads them, Python in M12 | semver major for a removed or renamed field; another rule for the path changes which entry a fix is written in | `a_line_that_grows_without_limit_ends_with_the_typed_failure`, `one_item_past_the_limit_ends_the_run_at_its_event`, `the_fullest_component_is_named_even_beside_a_buffer`, `a_full_machine_is_passed_over_for_a_source_that_can_hold_fewer`, `with_nothing_to_write_the_fullest_is_named_without_an_example` |
| `ComponentType::HOLD_FEWER`, defaulting to none, given only where writing it in lowers the items alive; Buffer and Source give one, Machine and Sink none | every package's types; the example of every such failure | removing it breaks packages that set it; a value is free to change | the doc test of `HOLD_FEWER`, `every_types_entry_to_hold_fewer_loads_in_an_entry_of_that_type`, the tests above |
| `run.too_many_items`, exit 2, not kept, with `path`, `time`, `items_alive`, `found`, `allowed`, `example` and no `recent` | every agent's handling of such a run | an error type's use (semver major) | `too_many_items_alive_exits_2_and_is_not_kept`, `describe_is_fresh` |
| The engine's cancel flag belongs to the run layer; the caller's is passed on before every step and after every record | a cancel stops the run before the next event, as before | free: internal | `a_cancel_flag_still_cancels`, `a_cancel_set_during_a_run_stops_it_before_the_next_event` |

## Spec and code disagreements

| # | What | Where | Recommendation | Blocks |
| --- | --- | --- | --- | --- |
| 1 | "Until memory decides": in a checked run behind one Buffer, time decides first (§6) | ADR-0022 question 20, disagreement 13, Consequences | record it there with the amendment; an incremental conservation check is the follow-up | no |
| 2 | ADR-0025 §8 estimates 128 bytes per item alive; 114 to 218 bytes were measured, depending on where items are | ADR-0025 §8, `crates/taktsim-run/src/memory.rs` | it costs only the parallel count, never a result byte; M13 measures on the CI proxy and updates the constant then | no |
| 3 | "None for exit 2 and 7 but `run.clock_stopped`": a second failed run now has a fix in the model | ADR-0024 §9 | amended there: `run.too_many_items` is the second exception | no |
| 4 | The text of `run.clock_stopped` repeated its path | `taktsim-run`'s diagnostic for it | a slip, fixed here (§5) | no |

## Amendments

Written where they belong with this ADR's acceptance:

- ADR-0022: the status line, question 20, disagreement 13 and the Consequences say that (b)
  is resolved here; its one-way-doors row on buffer memory names this ADR.
- ADR-0024 §3: a row in the table of how a run ends, and a paragraph beside the clock that
  stops moving. §9: `run.too_many_items` under exit 2, and as the second exception that
  carries `found`, `allowed` and `example`.

# ADR-0035: Inspection: scrap and rework

- Status: proposed (accepted by review when its pull request merges)
- Date: 2026-12-06
- Blocks: M17; used by M18 (OEE quality), M19 (the tutorial)
- Amends: spec §4 (the Inspection row, conditions on unit attributes), ADR-0022 §5, §7,
  §8, §9 and §10, ADR-0023 §2, §3, §8 and §13, ADR-0025 §2
- Spec: §2 principles 2, 3, 4 and 7, §4 (Inspection, conservation, routing), §11 (B2, B8,
  B9); roadmap M17; ADR-0009, ADR-0013, ADR-0015, ADR-0018, ADR-0020, ADR-0021, ADR-0022,
  ADR-0023, ADR-0024, ADR-0025, ADR-0029; `docs/concepts` page 12

## Context

Spec §4 lists an `Inspection` component with an inspection time, a scrap rate, a rework
rate and a rework destination, and the invariant "units inspected = units passed + units
scrapped + units sent to rework". Edge conditions may name "quality state" (spec §4,
ADR-0009), but ADR-0023 §2 left it to v0.2, since nothing could set it: conditions read
only `variant` and `priority`.

v0.1 can already draw a rework loop. ADR-0023 §8 allows a loop through a gate, with a
return lane at one return target, and concept page 12 writes line C as a Machine `qc` with
`{from: qc, split: {weld: 5%, sink: 95%}}`. What it cannot say:

- **scrap**: a part that leaves the line without reaching a Sink;
- **a retest that depends on the part's history** (owner, 2026-12-06). In the second
  trial of v0.1.0 (2026-12-06) an agent modelled a leak test that sends 1 in 8 back to
  sealing, "then gets tested again". It tried `visits > 1` in a condition, to say that a
  resealed part passes, and could not: the tool knows `priority` and `variant` only. It
  stood in for the rule with a lower failure rate.

What exists that this builds on:

- Core already disposes of an item as `Disposal::Scrapped`, counts scrapped items, and its
  conservation identity is created = held + in transit + delivered + scrapped + consumed
  (ADR-0018, ADR-0029). The trace already writes `ItemDisposed` with the disposal. The
  result already lists `scrapped(<id>)` for any component that scrapped (ADR-0024 §3), "none
  in M7's catalog".
- Item attributes travel on the message that carries the item, `Arrive(ItemAttrs)` and
  `Return(ItemAttrs)`; `ItemAttrs` is `#[non_exhaustive]` (ADR-0022 §7).
- A type states what the domain's rules need through `StationFacts` (ADR-0023 §13), so a
  new station is a new type, not an edit of `flow.rs`'s rules by type name.

This is an engineering decision under "Roles": the feature is in v0.2's scope (roadmap
M17), and it adds no dependency, changes no design principle and loosens no gate. It has no
questions for the owner.

## The vocabulary

```yaml
components:
  - id: weld
    type: Machine
    cycle_time: 45s
  - id: qc
    type: Inspection
    inspection_time: 40s            # required; duration or distribution, as cycle_time
    scrap_rate: 2%                  # default 0%
    rework_rate: 5%                 # with rework_to; default 0%
    rework_to: weld                 # with rework_rate: the station the part goes back to
    retest:                         # optional: the rates for a part that comes back
      scrap_rate: 1%                #   from rework; both keys required
      rework_rate: 2%               #   ({scrap_rate: 0%, rework_rate: 0%}: always passes)
    max_reworks: 2                  # optional: then a part that fails again is scrapped
    capacity: 1 parts               # default 1 parts, as a Machine's
    mtbf: { dist: exponential, mean: 20h }   # optional, with mttr, as a Machine's
    mttr: 15min
flow:
  - [source, cut, buf1, weld, qc, sink]   # what passes leaves qc on its edges
```

| Key | Meaning |
| --- | --- |
| `inspection_time` | the time one inspection takes, per part, as a Machine's `cycle_time`: not a constant `0s` |
| `scrap_rate`, `rework_rate` | the chance that an inspection scraps the part, or sends it back to `rework_to`. The rest pass |
| `rework_to` | a station the part goes back to, from which flow leads to this Inspection again: the rework loop's return target (§4) |
| `retest` | the two rates for a part whose last inspection sent it to rework (§3). Absent: the first rates apply to every inspection |
| `max_reworks` | the most times a part may be sent to rework in its life. A part that has been sent to rework that often and fails again is scrapped (§3). Absent: no limit |
| `capacity`, `mtbf`, `mttr` | as a Machine's (ADR-0022 §5, §6, §7): places, and failures on a calendar clock with an interrupted inspection resumed |

Shares are written with their unit, `2%` (ADR-0020 §10); a bare `0.02` is `BareShare` with
the fix `2%`. Names follow the spec's keys and the existing lowercase words; `retest` and
`max_reworks` are new.

Conditions gain two paths when the model has an Inspection (§2):

```yaml
flow:
  - { from: qc, to: grade-b, when: "reworks > 0" }    # passed after a rework
  - { from: qc, to: pack }
```

| Path | Type | Value |
| --- | --- | --- |
| `quality` | enum `unchecked`, `passed`, `rework` | the outcome of the part's last inspection: `unchecked` before any, `rework` from being sent back until its next inspection |
| `reworks` | int | how many times the part has been sent to rework, by any Inspection, in its life |

## Decisions

### 1. The component

| | C1. Keys on Machine | C2. Its own type, sharing Machine's code | C3. An outcome any station can carry |
| --- | --- | --- | --- |
| Vocabulary (spec §4 has a row of its own) | Machine grows four keys that mean nothing without each other | the spec's row | a new generic key on every station |
| `describe` tells an agent what an inspection is | buried in Machine | yes | spread over types |
| Failures, capacity, ports, return lane | Machine's | Machine's, by reuse | each station's |
| Changes every Machine model's schema | yes | no | yes |

**C2.** `Inspection` is a registered type of `taktsim-components`, with its own entry and
keys. Its behaviour is Machine's (the handshake, places, blocking after service, failures,
the return lane), with one step at the end of each inspection: the outcome. The engine does
not change; this is a component package addition (principle 7).

**Can it fail?** Yes, with `mtbf` and `mttr` meaning exactly what they mean on a Machine
(ADR-0022 §6): a leak-test fixture or a camera stops too, and M18's OEE needs the
availability of an inspection station as of any other. The cost is nothing new: the code is
Machine's.

**Setups and times per variant:** not in M17. A changeover of test program and
`inspection_time_by_variant` are keys that can be added later without changing a model.

**Its states** are Machine's `MachineState`, of which an Inspection uses five: `idle`,
`starved`, `busy`, `blocked`, `down`. It never enters `setup`. Its `STATES` lists those five,
so `state_shares(qc)` has five rows. Its transition table is ADR-0022 §5's without `setup`,
plus `busy` → `idle` and `busy` → `starved`: a part scrapped or sent to rework leaves as its
inspection ends, without passing through `blocked`. Every handler matches `MachineState`
exhaustively; the `setup` arm is the invariant-violation path (ADR-0007), never a wildcard.
Reusing the enum and its note means M8's fold reads an Inspection's states and units in
inspection with no new code, and M18 treats it as a machine.

**At the end of an inspection,** in the handler of its `CycleDone` (the Machine's timer,
tag 2, priority 2):

1. The outcome is decided (§3) and its record written (§6).
2. **Scrap:** the part is disposed of as `Disposal::Scrapped`. Its place frees at once.
3. **Rework:** its quality becomes `rework` and `reworks` one more; it goes straight into
   `rework_to`'s return lane by `Return` (ADR-0023 §8). It never waits; its place frees at
   once.
4. **Pass:** its quality becomes `passed`; it becomes a finished part, whose route is
   decided now from its new attributes (ADR-0023 §3), and it waits for room downstream like
   a Machine's.

**Facts** (ADR-0023 §13): as a Machine's (`routes`, `status: reports`, `work`, `places` =
`capacity`, `takes_rule`, `mean_time` = the mean of `inspection_time` for every variant,
`setup` = a stated "no setups", `takes_returns`), plus two new facts (§4):
`rework_to: Option<id>` and `sets_quality: bool`. `STATION` is true.

### 2. The quality state and what a condition reads

**What the item carries.** `ItemAttrs` gains one field, `quality: Quality`, which holds:

| State | `reworks` | Set by |
| --- | --- | --- |
| `unchecked` | 0 | creation; nothing else |
| `passed` | 0 or more | an Inspection that passes it |
| `rework` | 1 or more | an Inspection that sends it to rework |

Nothing but an Inspection changes it, and an Inspection changes it only for the part whose
inspection ends. In Rust the type cannot hold `unchecked` with a rework, or `rework` with
none; it is a `u32` with the state in its top two bits, so `ItemAttrs` keeps its size and
`a_model_without_rules_moves_no_larger_message_than_it_did` stands. `reworks` stops at
2^30 − 1 and stays there: each rework costs an inspection time above zero, so no run reaches
it in practice, and the schema description says so.

| | A1. In `ItemAttrs`, on the message | A2. A table in each Inspection, by item | A3. A general visit counter on every item |
| --- | --- | --- | --- |
| Conditions can read it | yes | no | yes |
| Core change | none | none | none |
| In the trace, checked by replay | yes | no | yes |
| Memory | 4 bytes per part held | a table that keeps parts that left the loop another way | as A1 |
| Changes the bytes of a model without Inspection | no (§6) | no | yes: every holder counts, every loop's messages change |

**A1**, as ADR-0022 §7 chose for every attribute. A3, `visits`, is what the agent tried; it
would count passes through any station, which is not what a retest depends on, and it would
change the trace of every v0.1 rework loop built with a `split`.

**What a condition reads.** `condition_env` (`flow.rs`) gains, only when some component in
the model states `sets_quality`:

- `quality`: `with_enum("quality", ["unchecked", "passed", "rework"])` and
  `with_path("quality", Type::Enum("quality"))`;
- `reworks`: `with_path("reworks", Type::Int)`.

Both are integers or enums, so no condition compares a float, and ADR-0009's rules hold by
construction (ADR-0023 §2). A model with no Inspection that names either gets the loader's
unknown-path error at the condition, with the fix "add an Inspection; nothing else sets the
quality state", as a model without variants cannot name `variant` today. `quality == 'scrap'`
gets the enum's "did you mean" error: a scrapped part has left, so no edge sees it.
`UnitValues` (`route.rs`) answers both from the part's attributes. The environment is built
from facts, never from a type's name.

**When a condition sees it.** A route is decided once per holder, when the part becomes
ready there (ADR-0023 §3), and a part's attributes change only at an Inspection, as its
inspection ends, before it is ready to leave. So within a holder they never change, and
first-match stays decided once. ADR-0023 §3's sentence "attributes do not change" becomes
"attributes do not change while a part is in a holder" (amendment). On an Inspection's own
edges every part has `quality == 'passed'`; `reworks` tells first-time passes from repaired
ones. On the return target's edges, `quality == 'rework'` tells a rework pass from a new part.

**The loop rule stays as it is.** ADR-0023 §8 says a condition alone is no exit "since a
part's attributes never change". They now can, but only at an Inspection, and the rule stays
conservative: a `when` is still no exit. Relaxing it later, for a condition on `reworks`,
breaks no model. Only the reason changes (amendment).

### 3. What limits a unit's rework passes

Each inspection ends in exactly one outcome. A part can come back many times; something must
say how that ends.

| | R1. The rates alone | R2. `max_reworks`, then scrap | R3. `retest` rates | R4. A list of rates per pass | R5. Conditions only |
| --- | --- | --- | --- | --- | --- |
| Passes per part | geometric: 1/(1 − r) on average, unbounded | at most `max_reworks` + 1 | geometric with the retest rate | as listed, the last repeating | not the Inspection's |
| "A repaired part always passes" | no | no | `retest: {scrap_rate: 0%, rework_rate: 0%}` | yes | only by skipping the retest, and its time |
| "After two failed repairs, scrap" | no | `max_reworks: 2` | no | yes, if one writes the shares that make it so | no |
| Keys | none | one | one | one, which replaces the spec's two | none |

**R1 + R2 + R3.** Without `retest` or `max_reworks` an Inspection is R1, the model of page 12
and its formula. `retest` answers the owner's case directly; `max_reworks` is the plant rule
"scrap after N repairs", which bounds every part's passes. R4 says both, but an agent would
have to compute the shares that turn a rework into a scrap, and it replaces the spec's keys.
R5 alone cannot keep the retest's time while skipping its failure. The conditions of §2 come
anyway, for routing by history.

**How the outcome is decided,** for a part arriving with quality q and r reworks:

1. **The rates:** `retest`'s if q is `rework`, otherwise the first ones. So a repaired part is
   retested at whichever Inspection it reaches next, as with two parallel leak testers
   that both send back to sealing. A part that passed one inspection
   and comes to the next is new there: its quality is `passed`.
2. **The draw**, only if the outcome is uncertain under those rates (§5): u from the
   `outcome` stream (`next_open01`); scrap if u < s, rework if u < s + rr, pass otherwise.
   With s or rr at 100 %, or both at 0 %, nothing is drawn and the outcome is the certain one.
3. **The limit:** a rework when r ≥ `max_reworks` becomes a scrap, and the record says so.

**What `max_reworks` counts.** The part's `reworks`, its whole life, the number a condition
reads. So `max_reworks: 2` means: with `reworks == 2`, the next failure is scrap.

| | M1. The part's life | M2. This Inspection's reworks of the part | M3. Since the part last passed an inspection |
| --- | --- | --- | --- |
| One loop (nearly every line) | the same | the same | the same |
| The number a condition reads | yes | no | no, or a third attribute |
| Item carries | `reworks` | an Inspection id and a count | a second count |
| Two loops in sequence, each with a limit | a part repaired in the first has fewer repairs left in the second | each loop its own | each loop its own |

**M1:** one number, the same in the model, the conditions, the record and the result, and
also a real plant rule ("a housing may be resealed at most twice"). Per-loop limits, M2 or
M3, would be a new key beside it; the name `max_reworks` keeps M1's meaning for ever.

**Rates and loops end.** `rework_rate: 100%` would send a part round for ever, so it needs
`max_reworks` or a `retest` whose `rework_rate` is below 100 %; a `retest` rework rate of
100 % needs `max_reworks`. With those, rework rates of 100 % are allowed, which gives exact
models: `rework_rate: 100%` with `retest: {scrap_rate: 0%, rework_rate: 0%}` inspects every
part exactly twice, and with `max_reworks: 2` instead, three times, then scraps it. Such a
model draws nothing (§5), so its numbers are hand-computable (B9).

**The owner's case, explicitly.** "About 1 in 8 fails and goes back to sealing, then gets
tested again", with a resealed part always passing:

```yaml
  - id: leak
    type: Inspection
    inspection_time: 52s
    rework_rate: 12.5%
    rework_to: seal
    retest: { scrap_rate: 0%, rework_rate: 0% }
```

The retest still takes its 52 s at the leak test, which a condition that skipped the test
could not say. If resealed parts failed less often instead of never, `retest` says that
rate. And if the agent wants the condition it tried, it reads `reworks`: `visits > 1` at the
leak test is `reworks > 0` (or `quality == 'rework'` at sealing). `visits` is not added (§2).

### 4. Rework: the loop

| | X1. `rework_to`, a key of the Inspection | X2. Flow edges with `when: "quality == 'rework'"` | X3. Both |
| --- | --- | --- | --- |
| Spec §4 and page 12 | as written | the spec's key goes | two ways |
| A rework that never waits (ADR-0023 §8) | yes: `Return` into the lane | the loop rule must learn conditions as exits | |
| Who decides where a rework goes | the Inspection's outcome | the outcome, then routing again | |

**X1.** For the domain's checks, `rework_to` is an edge from the Inspection to that station,
found through the new fact `rework_to`, so the loop rule of ADR-0023 §8 sees the loop
without knowing the type. With it, ADR-0023's rule applies unchanged, and gives:

- `rework_to` must reach the Inspection again along flow: rework is always re-inspected
  (page 12, "and then through the inspection again"). A repair that does not come back is a
  later key; relaxing breaks nothing.
- `rework_to` is the loop's return target: a station whose type states `takes_returns`
  (Machine, Inspection), not the Inspection itself, and where new parts enter the loop. A
  Buffer is rejected with ADR-0023's fix: send it to the machine after the buffer.
- The Inspection is a gate: every flow edge leaving it leaves the loop. Scrap leaves the line
  and rework is its way back, as a `split`'s branch back is. One loop has one return target,
  so two Inspections that send back into one loop send to the same station, and nested loops
  stay rejected (ADR-0023 question 6).

**At run time** a rework is a `Return` (ADR-0023 §8), with the part's new attributes: T takes
it into its lane ahead of new parts, even while down. ADR-0023's no-deadlock argument and its
bound `lane ≤ C` hold as written, with the Inspection's `capacity` counted in C; scrap only
lowers the parts in a loop.

**Not in M17:** an off-line repair bench that sends parts back to the inspection
(`qc → repair → qc`). New parts enter that loop at `qc`, not at its return target, so
ADR-0023 §8 rejects it; the error says so. Allowing it is a change of the loop rule, with
its own deadlock argument, and breaks no model when it comes.

### 5. Streams and draws

| Component | Purpose | Drawn | Taken |
| --- | --- | --- | --- |
| Inspection | `inspection_time` | at each inspection's start | always |
| Inspection | `outcome` | at each inspection's end whose rates leave the outcome uncertain | when the first rates or `retest`'s leave an outcome uncertain |
| Inspection | `failures`, `repairs` | as a Machine's | with `mtbf` |

The outcome is drawn against cumulative fractions s, s + rr, the shares divided by 100 in
binary64, exact operations only, as for `variants` and `split` (ADR-0013, ADR-0023 §4). One
draw per uncertain inspection, in the order inspections end; ties at one instant follow event
order, which is deterministic (ADR-0022 §8). No other component's stream shifts, and changing
a rate shifts no other purpose's draws, so two designs that differ in a rate keep common
random numbers for every time (M15b).

**Exact models.** `Inspection::draws_random` (ADR-0024 §5) is true when `inspection_time`,
`mtbf` or `mttr` is not constant, or when the first rates or `retest`'s leave an outcome
uncertain: neither rate at 100 % and not both at 0 %. It destructures its parameters and
`retest` without `..`, as ADR-0024 §5 requires. A certain outcome writes its record with no
draw, so the trace does not depend on the seed, which the check run confirms.

### 6. Trace

**Core does not change.** A scrapped part is `ItemDisposed` with `Disposal::Scrapped`,
written by the engine; a rework is a `Return` event; both exist.

**The quality travels with the part, and a part without one keeps its bytes.**

| | B1. Always encode the quality on `Arrive` and `Return` | B2. A second tag for a part whose quality is not the initial one | B3. A note when the quality changes |
| --- | --- | --- | --- |
| Bytes of a model without Inspection | every `Arrive` 5 bytes longer: every golden trace changes | unchanged | unchanged |
| Each message has one encoding | yes | yes: tag 5 for the initial quality, the other tag otherwise, and the decoder refuses the other tag with the initial quality | yes |
| A holder learns the quality from the message that carries the part | yes | yes | no: a second source of truth |

**B2.** Tags 20 and 21 are `Arrive` and `Return` with the quality; the Rust variants stay
`Arrive(ItemAttrs)` and `Return(ItemAttrs)`, and the encoder chooses the tag.

**The outcome is a decision record** (kind 5, `Context::decide`), written when the outcome is
decided, before the part leaves or is scrapped. ADR-0023 §9 writes a record for every choice
that sends a part somewhere, so that `explain` can say why it went there; an outcome is such a
choice, and a stochastic one, like a `split`. A note (kind 4) is for a component's state.
Inferring outcomes from `ItemDisposed`, `Return` and a later `Arrive` would date a pass by when
the part found room, not by when it was inspected.

| Tag | Message | Priority | Fields |
| --- | --- | --- | --- |
| 20 | `Arrive`, quality other than initial | 4 | as tag 5, then quality u8 (0 unchecked, 1 passed, 2 rework), reworks u32 |
| 21 | `Return`, quality other than initial | 4 | as tag 15, then the same two |
| 22 | `InspectionDecision` (decision, never delivered) | 8 | item u64, outcome u8 (0 pass, 1 rework, 2 scrap), retest u8 (1 if `retest`'s rates applied), limited u8 (1 if `max_reworks` turned a rework into scrap), drawn u8, reworks u32 (before this inspection), scrap share f64 bits, rework share f64 bits, draw f64 bits (0 if not drawn) |

The record **explains itself**, as ADR-0023 §9 requires: from its own fields, with u the draw,
the outcome is scrap if u < s, rework if u < s + rr, pass otherwise, or the certain outcome if
nothing was drawn, then scrap if `limited`. `every_record_recomputes_its_own_choice` covers it.
A part leaving an Inspection on an edge with a rule also writes ADR-0023's route record when it
leaves, as from any holder. An Inspection writes `MachineState` notes (tag 9) as a Machine
does, never with state `setup`.

**Message format.** v0.1.0 released `taktsim-components/2`. New tags are a new `FORMAT`,
`taktsim-components/3`, so a v0.1.0 reader refuses a v0.2 trace at its header, as ADR-0021
requires, instead of failing at the first unknown tag. Within v0.2 the format is not released:
the first v0.2 milestone that adds a message moves it to `/3`, and the others add to `/3`
without another step (M15c adds none, ADR-0034). Tag numbers are the next free ones when this
lands, 20 to 22 if no other track took them first, and are fixed when v0.2 ships.

**What "byte for byte" means here.** A model without an Inspection writes the same records:
every part keeps tag 5 and tag 15, no new tag appears, and its stream hashes, record lines and
result documents do not change (`models_without_inspection_keep_their_records`, over every
golden case). The one line that changes in each golden snapshot is `messages:`, which names the
format, once for v0.2, as in ADR-0023 §10. The alternative, writing `/2` into the header of a
trace without new tags, needs a trace-crate change (a format chosen per run, and a writer that
refuses a tag the named format lacks) to keep one line of the header; the engine version in the
same header changes with every release anyway, and replay refuses another engine version
(ADR-0021).

### 7. Conservation and invariants

**Scrap in core's terms, without core knowing "scrap".** `Disposal::Scrapped` is one of core's
three ways an item ends, named by what happens to the item, not by a machine (ADR-0018). An
Inspection calls `ctx.dispose(item, Disposal::Scrapped)`; core counts it, and its identity
created = held + in transit + delivered + scrapped + consumed holds at every event, with no
change. The Inspection keeps its parts in the ledger-writing containers (ADR-0029 §5), so a
scrap is its ledger's `let_go` and the engine's −1 in the same call, and a lost part is caught
as for a Machine.

**Runtime invariants** on own state (ADR-0022 §10, added to the table):

| Component | Invariants |
| --- | --- |
| Inspection | Machine's, with `inspection_time` for `cycle_time`; never `setup`; inspected = passed + scrapped + reworked, its own counters, each counted when the outcome is decided (B8); `limited` outcomes ≤ scrapped; a part it holds after its outcome has quality `passed` |

"Units inspected" counts inspections: a part inspected twice counts twice, and each inspection
has exactly one outcome, so B8's identity holds per inspection.

Cross-component facts are read from the trace by property tests, as ADR-0022 §10 does: a
part's `reworks` never falls along its events; quality `rework` appears only between an
Inspection's rework outcome and the part's next inspection; each `InspectionDecision` with
outcome 1 is followed at its instant by the part's `Return` to `rework_to`, each with outcome 2
by its `ItemDisposed` scrapped by the Inspection.

### 8. KPIs and the result

`scrapped(qc)` already exists (ADR-0024 §3). M17 adds two KPIs for the Inspection, B9's part
here; ADR-0025 §2's table gains:

| Metric | Unit | `over` | Rows | Definition |
| --- | --- | --- | --- | --- |
| `inspected(<id>)` | `items` | window | one, plus one per outcome, always all three, label `{outcome: passed \| rework \| scrap}` | inspections whose outcome was decided in the window, in all and by outcome |
| `outcome_shares(<id>)` | `share` | window | one per outcome, always all three, labels `{resource, outcome}` | that outcome's count ÷ inspections, in the window; undefined if none, left out as `lead_time` is (ADR-0025 §2) |

Both come from `InspectionDecision` records through the fold of ADR-0022 §9, as new `Kpi`
variants (`Inspections`, `OutcomeShares`) registered with `with_kpi`, matched exhaustively in
`taktsim-stats` and the run layer (ADR-0025 §2). The accuracy of a replicated value is
ADR-0024 §4's. The shares are ISO 22400's scrap ratio and rework ratio read with the
inspections as the produced quantity; M18 settles OEE's quality factor and which machine a
scrapped part counts against. `state_shares`, `utilization` and `wip` also accept an
Inspection.

A model without an Inspection gets none of these rows, so its result document does not change.

### 9. Validation errors

Each with a field path, what was found, what is allowed and an example, through
`Catalog::with_check` or the type's decoder, so `taktsim validate` reports them (B2):

| Path | Found | Allowed, with the example |
| --- | --- | --- |
| `components[i].inspection_time` | missing; a constant `0s` | a duration above zero, `40s` |
| `…scrap_rate`, `…rework_rate`, `…retest.*` | a bare number | `BareShare`, `2%` |
| the same | below 0 % or above 100 % | 0 % to 100 %, `2%` |
| the entry, or `…retest` | `scrap_rate` + `rework_rate` above 100 % | at most 100 % together |
| the entry | `rework_rate` without `rework_to`, or the other way | both or neither, as `mtbf` and `mttr` |
| `…rework_to` | an unknown id | a component id, with "did you mean" |
| `…rework_to` | the Inspection itself; a Source, Sink or Buffer | a station before it on the flow; for a Buffer, the machine after it |
| `…rework_to` | a station from which flow does not lead back to this Inspection | a station upstream of it, built from the model's own ids |
| `…rework_to`, `flow` | a loop that breaks ADR-0023 §8: an edge leaving the Inspection stays in the loop, new parts enter elsewhere, two return targets | ADR-0023's errors and fixes |
| `…rework_rate`, `…retest.rework_rate` | 100 % with nothing that ends the loop (§3) | `max_reworks`, or a `retest` below 100 % |
| `…retest` | without rework; `{}`; one key missing | both keys, `{scrap_rate: 0%, rework_rate: 0%}`, on an Inspection with `rework_rate` |
| `…max_reworks` | 0, above 65,535, not an integer, or without rework | 1 to 65,535, `2` |
| `flow[j].when` | `quality` or `reworks` in a model without an Inspection | unknown path; the fix: add an Inspection |
| any | an unknown key, e.g. `cycle_time` | an unknown key; the Inspection's keys, `inspection_time` among them |

Every rule that rejects can be relaxed later without changing a model that loads.

### 10. Hashes, schema and `describe`

A new type with new keys: absent keys are left out, so no existing model, system hash or run
id moves. `retest` is a mapping, so its keys sort. Written defaults stay written
(`scrap_rate: 0%`, `capacity: 1 parts`; N1, ADR-0022 §1). The model format stays `"1.0"`: the
catalog adds a type, as M6 added keys. `schemas/model/1.0.json`, the stubs and `describe` are
regenerated from the types in the same change (CLAUDE.md, B3).

## Amendments

Written where they stand, with this ADR's acceptance, each marked "Amended by ADR-0035":

- **Spec §4**, the Inspection row: its parameters gain `retest`, `max_reworks`, `capacity`,
  MTBF and MTTR as a Machine's; its invariant reads per inspection. "Routing and control
  logic": a condition reads quality state as `quality` and the rework count as `reworks`.
- **ADR-0022 §5:** an Inspection's transition table. **§7:** `ItemAttrs` carries the quality
  state, which only an Inspection changes. **§8:** the Inspection's streams. **§9:** tags 20 to
  22 and the encoding rule of B2. **§10:** the Inspection's invariants.
- **ADR-0023 §2:** `quality` and `reworks` in the environment, with an Inspection; disagreement
  4 resolved. **§3:** attributes do not change while a part is in a holder. **§8:** an
  Inspection's `rework_to` is a gate's way back; the reason for "a condition alone is no exit"
  reworded. **§13:** facts `rework_to` and `sets_quality`.
- **ADR-0025 §2:** the two KPIs, and the signatures that accept an Inspection.

## Tests

- **B8, property** (`properties.rs`): generated lines and loops with Inspections, failures and
  every rate kind, under `check_in_full`: inspected = passed + scrapped + reworked per
  Inspection, from its records and from its invariant; core's conservation with scrap at every
  event; the trace facts of §7; no deadlock.
- **Shares converge:** a fixed seed, 200,000 inspections at 2 % and 5 %: each share within 5
  standard deviations of its rate (a false failure about once in 1.7 million), and the retest's
  shares over the reworked parts likewise.
- **B9, hand-computed:** with constant times and certain outcomes, so exact and with no seed:
  `rework_rate: 100%` with a retest of 0 % and 0 %, every part inspected twice; with
  `max_reworks: 2`, three times and scrapped, nothing delivered; `scrap_rate: 100%`; each
  KPI row against counts worked out by hand, and line C's throughput against its closed form.
- **Golden:** `m17_rework`, page 12's line C with 2 % scrap and 5 % rework, and `m17_retest`, the
  leak test above.
- **Unchanged:** `models_without_inspection_keep_their_records`, every existing golden case's
  record lines and stream hash; `m5_event_lines_are_unchanged` stands;
  `a_model_without_rules_moves_no_larger_message_than_it_did` stands.
- **Conditions:** `quality` and `reworks` route as written; `reworks > 0` on an Inspection's
  edge sends exactly the repaired parts; an unknown path without an Inspection.
- **Determinism and streams:** `stream_purposes_are_pinned` gains `inspection_time` and
  `outcome`; `changing_a_rate_keeps_every_time_draw`; `certain_outcomes_draw_nothing` with the
  `no_draw_claim` property; the cross-platform trace hashes.
- **Messages:** `messages_round_trip` and `the_byte_layout_is_pinned` with tags 20 to 22; the
  decoder refuses tag 20 or 21 with the initial quality, and an impossible quality.
- **B2:** a `malformed` corpus entry for each row of §9.
- **Page 12:** its Inspection example loads and runs once the page writes `2%` and `5%`.

## Consequences

- An agent writes scrap, rework, a retest after repair and a limit on repairs in the model,
  and routes by a part's history with `quality` and `reworks`.
- Core, the record format and the trace framing do not change. A model without an Inspection
  writes the same records and the same result; its golden snapshots change only in the
  `messages:` line, once for v0.2.
- Concept page 12 drops its "planned" label and writes shares with units; its sentence that a
  part's attributes never change is corrected. The glossary's quality words point to the type.
- M18 reads outcomes from `InspectionDecision` and states from the Inspection's notes.

## One-way doors

The cost below is after v0.2 ships; before that each costs a code change and regenerated files.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| Type `Inspection` and its keys: `inspection_time`, `scrap_rate`, `rework_rate`, `rework_to`, `retest` (both keys required), `max_reworks`, `capacity`, `mtbf`, `mttr` | every model with an inspection; `describe` | a format migration | `ci/check-schemas.sh`, `schema_contract`, `malformed` corpus |
| Meaning of the outcome: one per inspection; scrap if u < s, rework if u < s + rr; retest rates for a part whose quality is `rework`; `max_reworks` over the part's life turns a rework into scrap | every result with an inspection | silently different results; only a new key is honest | `retest_applies_to_a_part_back_from_rework`, `max_reworks_counts_the_part_s_life`, the B9 cases, `shares_converge_to_the_declared_rates` |
| `rework_to` as an edge for the loop rule: re-inspected, a return target, the Inspection a gate | which rework models load | relaxing is free; tightening breaks models | `rework_to_must_lead_back`, `rework_to_is_the_return_target`, loop corpus |
| Condition paths `quality` (enum `unchecked`, `passed`, `rework`) and `reworks` (int, the part's life), only with an Inspection | every condition on history | a format migration | `conditions_read_the_quality_state`, `reworks_counts_every_rework` |
| Inspection states: Machine's minus `setup`, with `busy` → `idle` and `busy` → `starved`; `STATES` of five | state shares, M18 | every state share of an inspection | `inspection_transitions_are_in_its_table`, `inspection_never_enters_setup` |
| Streams `inspection_time` and `outcome`; a draw only for an uncertain outcome; one per inspection in end order | common random numbers, exact models | every draw of every model with an inspection | `stream_purposes_are_pinned`, `certain_outcomes_draw_nothing` |
| Tags 20 and 21: the quality only for a part whose quality is not the initial one; tag 22 `InspectionDecision` and its fields; format `taktsim-components/3` | trace contract, M18, `explain` | a new `FORMAT`, every trace with an inspection | `messages_round_trip`, `the_byte_layout_is_pinned`, `every_record_recomputes_its_own_choice`, `models_without_inspection_keep_their_records` |
| KPIs `inspected` and `outcome_shares`, their rows, labels and units; `Kpi::Inspections`, `Kpi::OutcomeShares` | scripts and `compare` reading results | a deprecation | `kpis_match_hand_counts`, CLI snapshots |
| Facts `rework_to` and `sets_quality` on `StationFacts`; `ItemAttrs::quality` | later packages and stations | every package | doc tests, `a_rule_on_a_type_without_the_facts_is_rejected` |
| No core change, no new external crate | the small core, the bill of materials | none | `ci/check-crates.sh`, `cargo deny check`, `Cargo.lock` diff |

Free to change later: the limits of §9 (relaxing breaks nothing), where the code is shared with
Machine, and the packing of `Quality` in memory.

## Spec and code disagreements

| # | What | Where | Resolution |
| --- | --- | --- | --- |
| 1 | Spec §4's row lists four parameters; an inspection station also fails, has places, and needs a rule for parts that come back | spec §4 | add `retest`, `max_reworks`, `capacity`, MTBF, MTTR (amendment) |
| 2 | ADR-0023 §3 and §8 rest on "attributes never change" | ADR-0023 | true within a holder; amended, and the loop rule kept |
| 3 | ADR-0022 §5 says `busy` never goes straight to `idle` or `starved` | ADR-0022 §5 | true for a Machine; an Inspection's table adds both (amendment) |
| 4 | Page 12 writes `scrap_rate: 0.02`, which ADR-0020 §10 rejects | `docs/concepts/12-scrap-rework.md` | write `2%` and `5%` in the M17 pull request, with the page's run |
| 5 | ADR-0024 §3 says no component in the catalog scraps | ADR-0024 §3 | an Inspection does; the rule is unchanged, so no amendment |

## Order of work

1. Model side: none; the loader learns no type.
2. Components: `Quality` in `ItemAttrs`, tags 20 to 22, the format; the type, its keys and
   decoder; facts; the outcome step on Machine's code; the checks of §9 in `flow.rs`, with
   `rework_to` in the loop rule; conditions.
3. Stats and the run layer: the two KPIs.
4. Schemas, stubs, `describe`, the malformed corpus, golden cases, property tests, page 12.

## Questions for the owner

None. Every point is an engineering decision under "Roles": the component is in v0.2's scope,
no principle has an exception, no dependency is added and no gate is loosened.

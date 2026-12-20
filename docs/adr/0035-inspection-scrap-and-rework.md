# ADR-0035: Inspection: scrap and rework

- Status: accepted (2026-12-06, PR #106), by review; §8 amended by ADR-0039 (OEE's quality);
  §4 amended by ADR-0050 (rework beside the line is placed in v0.3)
- Date: 2026-12-06; revised 2026-12-06 after the first review (CHANGES NEEDED, PR #106)
- Blocks: M17; used by M18 (OEE quality), M19 (the tutorial)
- Amends: spec §4 (the Inspection row, conditions on unit attributes), ADR-0022 §5, §7,
  §8, §9 and §10, ADR-0023 §2, §3, §8 and §13, ADR-0025 §1 and §2, ADR-0033 §1 and §5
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
so `state_shares(qc)` has five rows. Its transition table is ADR-0022 §5's, one
`successors()` for both types: a change into `setup` is refused by the existing
`bad_transition` invariant, so nothing unreachable panics and there is no wildcard arm.
Reusing the enum and its note means M8's fold, which goes by state name, reads an
Inspection's states and units in inspection with no new code, and M18 treats it as a
machine. A separate enum would need a new note tag and new fold code.

**A part that leaves at once still passes through `blocked`, for zero time,** as a Machine's
part returning into a loop does today (`machine.rs`, `CycleDone`): the finished part is
written into its finished places, the note is written, then the part is scrapped or sent
back. So ADR-0022 §5's sentence "`busy` never goes straight to `idle` or `starved`" holds for
an Inspection too, and the table needs no new transition. (The first draft added `busy` →
`idle` and `busy` → `starved` instead; the review found the two types inconsistent.)

**At the end of an inspection,** in the handler of its `CycleDone` (the Machine's timer,
tag 2, priority 2):

1. The outcome is decided (§3) and its record written (§6).
2. **Scrap:** after the zero-time `blocked` note, the part is disposed of as
   `Disposal::Scrapped`. Its place frees at once.
3. **Rework:** its quality becomes `rework` and `reworks` one more; after the zero-time
   `blocked` note, it goes straight into `rework_to`'s return lane by `Return` (ADR-0023
   §8). It never waits; its place frees at once.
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
construction (ADR-0023 §2). A model with no component that sets the quality state and names
either gets the loader's unknown-path error at the condition, as a model without variants
cannot name `variant` today. Its fix names the types that state `sets_quality`, read from
the registry ("add a component of type Inspection: nothing else sets the quality state" in
the standard catalog), never a type name written into `flow.rs`. `quality == 'scrap'`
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
2. **The draw**, only if the bounds below leave the outcome uncertain (§5): u from the
   `outcome` stream (`next_open01`), against two bounds worked out once at build, c₁ = s/100
   and c₂ = c₁ + rr/100 in binary64; scrap if u < c₁, rework if u < c₂, pass otherwise.
   When s + rr is 100 % within 10⁻⁹ percentage points, the tolerance `variants` and `split`
   use (`SHARE_TOLERANCE`), nothing passes, and the last outcome that can happen takes what
   rounding leaves, as the last variant does (ADR-0022 §8): with rr above 0 %, c₂ is 1
   exactly, so rework takes it; with rr at 0 %, c₁ is 1 exactly (and so c₂), so scrap takes
   it, and a rework, which would have no `rework_to` to go to, cannot happen. Otherwise
   30 % and 70 % could leave a pass possible at about 10⁻¹⁶, and 99.9999999995 % with 0 %
   could give a rework at about 5 · 10⁻¹². **Whether to draw is read from the bounds, not
   from the declared shares:** the bounds are certain when c₁ = 1 (scrap), c₁ = 0 and c₂ = 1
   (rework), or c₂ = 0 (pass), and then nothing is drawn and the outcome is the certain one.
   So 99.9999999995 % with 0 %, whose bounds are c₁ = c₂ = 1, draws nothing, as its record
   must (§6); 100 % scrap, 100 % rework and 0 % with 0 % are certain too.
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

**X1.** Page 12's line has no edge back in `flow`: the loop exists only through
`rework_to`. So the loop rule of ADR-0023 §8 reads `rework_to`, found through the new fact
`rework_to`, without knowing the type, in three places:

1. **Finding loops.** The strongly connected parts are computed over the flow edges and every
   `rework_to`, so `weld → qc` with `rework_to: weld` is a loop.
2. **Gates (rule 1).** An Inspection's flow edges and its `rework_to` together count as one
   exit edge with a way back, as a `split` with a target outside does: the Inspection is a
   gate when every flow edge leaving it has all its targets outside the part. Scrap leaves the
   line; rework is the branch back. An Inspection with a flow edge that stays in the part is
   not a gate, and its loop has none.
3. **The way back (rule 3).** `rework_to` is a gate's back edge, so it must name the loop's
   return target T, and every other back edge and every entry from outside must reach the
   same T (rules 3 and 4).

What follows:

- `rework_to` must reach the Inspection again along flow: rework is always re-inspected
  (page 12, "and then through the inspection again"). A repair that does not come back is a
  later key; relaxing breaks nothing.
- `rework_to` names a station whose type states `takes_returns` (Machine, Inspection), not the
  Inspection itself, and is where new parts enter the loop. A Buffer is rejected with
  ADR-0023's fix: send it to the machine after the buffer.
- One loop has one return target, so two Inspections that send back into one loop send to the
  same station, and nested loops stay rejected (ADR-0023 question 6).
- Every error that the loop rule finds through a `rework_to` points at
  `components[i].rework_to`, the field the model wrote, with ADR-0023's reason and a fix built
  from the model's own ids; an error about a flow edge points at that edge, as today.

**At run time** a rework is a `Return` (ADR-0023 §8), with the part's new attributes: T takes
it into its lane ahead of new parts, even while down. ADR-0023's no-deadlock argument and its
bound `lane ≤ C` hold as written, with the Inspection's `capacity` counted in C; scrap only
lowers the parts in a loop.

**Not in M17:** an off-line repair bench that sends parts back to the inspection
(`qc → repair → qc`). New parts enter that loop at `qc`, not at its return target, so
ADR-0023 §8 rejects it; the error says so. Allowing it is a change of the loop rule, with
its own deadlock argument, and breaks no model when it comes. (*Amended by ADR-0050:* the
owner placed it in v0.3 Lines on 2026-12-20, with inspection time and rates per variant;
its ADR gives the argument.)

### 5. Streams and draws

| Component | Purpose | Drawn | Taken |
| --- | --- | --- | --- |
| Inspection | `inspection_time` | at each inspection's start | always |
| Inspection | `outcome` | at each inspection's end whose bounds c₁, c₂ leave the outcome uncertain (§3) | when the first bounds or `retest`'s are uncertain |
| Inspection | `failures`, `repairs` | as a Machine's | with `mtbf` |

The outcome is drawn against cumulative fractions s, s + rr, the shares divided by 100 in
binary64, exact operations only, as for `variants` and `split` (ADR-0013, ADR-0023 §4). One
draw per uncertain inspection, in the order inspections end; ties at one instant follow event
order, which is deterministic (ADR-0022 §8). No other component's stream shifts, and changing
a rate shifts no other purpose's draws, so two designs that differ in a rate keep common
random numbers for every time (M15b).

**Exact models.** `Inspection::draws_random` (ADR-0024 §5) is true when `inspection_time`,
`mtbf` or `mttr` is not constant, or when the bounds of the first rates or of `retest`'s are
uncertain (§3): the same test the run uses to decide whether to draw, computed by the same
function, so the claim and the trace cannot disagree. It destructures its parameters and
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
| 22 | `InspectionDecision` (decision, never delivered) | 8 | item u64, outcome u8 (0 pass, 1 rework, 2 scrap), retest u8 (1 if `retest`'s rates applied), limited u8 (1 if `max_reworks` turned a rework into scrap), drawn u8, reworks u32 (before this inspection), c₁ f64 bits, c₂ f64 bits (§3), draw f64 bits (0 if not drawn) |

The record **explains itself**, as ADR-0023 §9 requires: from its own fields, with u the draw,
the outcome is scrap if u < c₁, rework if u < c₂, pass otherwise; if nothing was drawn, it is
the certain one (scrap if c₁ = 1, rework if c₁ = 0 and c₂ = 1, pass if c₂ = 0); then scrap if
`limited`. `every_record_recomputes_its_own_choice` covers it.

**One encoding per meaning.** Some fields repeat each other, so the decoder refuses every
combination that disagrees, with a typed `DecodeError`: a flag other than 0 or 1; `drawn` 0
with a draw other than 0, or with bounds that leave the outcome uncertain; `drawn` 1 with a
draw outside (0, 1) or with certain bounds; bounds that are not 0 ≤ c₁ ≤ c₂ ≤ 1; an `outcome`
that the fields do not recompute; `limited` 1 with an outcome other than scrap, or with a
draw that gave no rework; `retest` 1 with `reworks` 0. `limited` 1 with nothing drawn and
certain bounds that give rework (c₁ = 0, c₂ = 1) is valid: it is the B9 case
`rework_rate: 100%` with `max_reworks: 2`, whose third inspection turns a certain rework into
scrap. In Rust the variant is boxed,
`InspectionDecision(Box<InspectionDecision>)`, like `RouteDecision`: its fields are larger than
the 24 bytes `ItemAttrs` takes, and `FlowMessage` keeps its size.
A part leaving an Inspection on an edge with a rule also writes ADR-0023's route record when it
leaves, as from any holder. An Inspection writes `MachineState` notes (tag 9) as a Machine
does, never with state `setup`.

**Message format.** v0.1.0 released `taktsim-components/2`. New tags are a new `FORMAT`,
`taktsim-components/3`, so a v0.1.0 reader refuses a v0.2 trace at its header, as ADR-0021
requires, instead of failing at the first unknown tag. Within v0.2 the format is not released:
the first v0.2 milestone that adds a message moves it to `/3`, and the others add to `/3`
without another step (M15c adds none, ADR-0034). Tag numbers are the next free ones when this
lands, 20 to 22 if no other track took them first, and are fixed when v0.2 ships.

**What changes for a model without an Inspection, and what does not.** The format is named in
three places outside the records, so the move to `/3` changes, once for v0.2 and for every
model:

| What | Changes | Why |
| --- | --- | --- |
| The trace header's message format; the `messages:` line of every golden snapshot; each trace's file hash | yes | the header names the format (ADR-0021) |
| `runs[].trace.message_format` in every result document | yes | the result states the trace's format (ADR-0024 §3) |
| Every run id, so every experiment id | yes | the run id hashes the message format (ADR-0024 §6; `every_input_changes_the_run_id` in `crates/taktsim-run/tests/ids.rs` checks it). So no run stored before is reused: the first `run` after the change runs again |
| Every record, every stream hash, the record lines of every golden snapshot | no | every part keeps tag 5 and tag 15 and no new tag appears; a stream hash leaves out the header (ADR-0021) |
| Every metric of every result: values, rows, accuracy | no | the same records give the same fold |

`models_without_inspection_keep_their_records` pins the last two rows over every golden case.
The changed run ids cost one rerun of each stored run; the v0.2 release changes every run id in
any case, since the id also hashes `package_version` (ADR-0024 §6). M15c and M16 compare their
traces with `main` when they merge, so whichever lands after this sees `/3` there.

The alternative, writing `/2` into the header of a trace without new tags, would keep these run
ids, but needs a trace-crate change (a format chosen per run, and a writer that refuses a tag
the named format lacks) for ids that the v0.2 release changes anyway. The review agreed to
reject it.

**Reading older traces.** After the move, `trace query` (ADR-0033) refuses a stored
`taktsim-components/2` trace with exit 7, `trace.format`, naming both formats, as ADR-0033 §3
does for any format not this build's; it does not read both. Such a run's id names `/2`, so it
is not a run this build would make: rerunning the model gives a `/3` trace under a new id, and
v0.1.0 still reads the old one. Reading both would need a reader that accepts a list of formats,
a trace-crate change for runs of v0.1.0 alone. A reader for `/2` can be added later, when
someone needs one (ADR-0022 §7), without changing a trace.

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
| `inspected(<id>)` | `outcomes` | window | one, plus one per outcome, always all three, label `{outcome: passed \| rework \| scrap}` | inspections whose outcome was decided in the window, in all and by outcome. The unit counts outcomes, not items: a part inspected twice counts twice |
| `outcome_shares(<id>)` | `share` | window | one per outcome, always all three, labels `{resource, outcome}` | that outcome's count ÷ inspections, in the window; undefined if none, left out as `lead_time` is (ADR-0025 §2) |

**How an outcome reaches the fold.** The fold in `taktsim-stats` has no factory word
(ADR-0025 §1), so it learns of outcomes in neutral words, the way it learns of states:

| Piece | Where | What |
| --- | --- | --- |
| `ComponentType::OUTCOMES: &'static [&'static str]`, default empty | `taktsim-components` | the names of the outcomes a type decides, as `STATES` names its states. An Inspection's are `passed`, `rework`, `scrap`, in that order, the order of tag 22's `outcome` |
| `MessageFact::Outcome { name: &'static str, item: u64 }` | `taktsim-components` | what `Domain::read_message` gives for an `InspectionDecision`: the record's `by` decided this outcome, for `item`. `name` is one of its type's `OUTCOMES`. A decision record carries no item of its own (the bridge reads it as a note, with none), so the message fact gives the one tag 22 names |
| `Fact::Outcome { time, item, resource, outcome }` | `taktsim-stats` | `resource` decided `outcome`, a position in what its type declares, for `item`. The bridge maps the name to its position, as it does for `Fact::State`, and takes `item` from the message fact |
| `PlaceSpec::outcomes: u16` | `taktsim-stats` | how many outcomes its type declares; with none it writes no `Fact::Outcome`, and the fold refuses a position past the count |
| `Kpi::Outcomes`, `Kpi::OutcomeShares` | `taktsim-components` | the computations: outcomes decided in the window, in all and per name; each name's count over the total. They name computations, as `Deliveries` and `Occupancy` do; the words `inspected` and `outcome_shares` are the package's, given to `with_kpi` |

`item` is carried so that M18 can say which unit a scrap counts against, and so which machine;
the M17 KPIs do not read it. Leaving it out until M18 would change both types then, at the
cost of a second semver break. `outcomes` is the unit the run layer gives `Kpi::Outcomes`, a neutral
word for what it counts. Both `Kpi` variants are matched exhaustively in `taktsim-stats` and
the run layer (ADR-0025 §2). The accuracy of a replicated value is ADR-0024 §4's. The shares are ISO 22400's scrap ratio and rework ratio read with the
inspections as the produced quantity; M18 settles OEE's quality factor and which machine a
scrapped part counts against. `state_shares`, `utilization` and `wip` also accept an
Inspection.

*Amended by ADR-0039 §4:* an Inspection's OEE quality is its passed share. A Machine's
cycle is judged by the unit's next outcome after it: `passed` good, `rework` or `scrap` not
good, leaving without another inspection good. Every station that decides no outcome and
worked on the unit since its last inspection is charged; a cycle not judged by the run's
end is censored. A cycle at a station from which no Inspection can be reached (after the
last one, or in a model without one) is good at once, exactly.

A model without an Inspection gets none of these rows, so its metrics do not change; its
`runs[].trace.message_format` and run ids do, once, from the format (§6).

### 9. Validation errors

Each with a field path, what was found, what is allowed and an example, through
`Catalog::with_check` or the type's decoder, so `taktsim validate` reports them (B2):

| Path | Found | Allowed, with the example |
| --- | --- | --- |
| `components[i].inspection_time` | missing; a constant `0s` | a duration above zero, `40s` |
| `…scrap_rate`, `…rework_rate`, `…retest.*` | a bare number | `BareShare`, `2%` |
| the same | below 0 % or above 100 % | 0 % to 100 %, `2%` |
| the entry, or `…retest` | `scrap_rate` + `rework_rate` above 100 % by more than 10⁻⁹ percentage points | at most 100 % together |
| the entry | `rework_rate` without `rework_to`, or the other way | both or neither, as `mtbf` and `mttr` |
| `…rework_to` | an unknown id | a component id, with "did you mean" |
| `…rework_to` | the Inspection itself; a Source, Sink or Buffer | a station before it on the flow; for a Buffer, the machine after it |
| `…rework_to` | a station from which flow does not lead back to this Inspection | a station upstream of it, built from the model's own ids |
| `…rework_to` (or the flow edge at fault) | a loop that breaks ADR-0023 §8 as §4 reads it: an edge leaving the Inspection stays in the loop, new parts enter elsewhere, two return targets | ADR-0023's errors and fixes, at `components[i].rework_to` when the loop is found through it |
| `…rework_rate`, `…retest.rework_rate` | 100 % with nothing that ends the loop (§3) | `max_reworks`, or a `retest` below 100 % |
| `…retest` | `{}`; one key missing | both keys, `{scrap_rate: 0%, rework_rate: 0%}` |
| the entry | `retest` or `max_reworks` without `rework_rate` and `rework_to` | each only on an Inspection with rework; the whole entry with `rework_rate` and `rework_to` beside it |
| `…max_reworks` | 0, above 65,535, not an integer | 1 to 65,535, `2` |
| `flow[j].when` | `quality` or `reworks` in a model without a component that sets the quality state | unknown path; the fix names the types that state `sets_quality` (Inspection) |
| any | an unknown key, e.g. `cycle_time` | an unknown key; the Inspection's keys, `inspection_time` among them |

`retest` and `max_reworks` without rework are reported at the entry, `components[i]`, not at
their own keys: their values are valid, the fix adds `rework_rate` and `rework_to` beside them,
and an error's example has the shape of the value at its path, here a whole entry.

Every rule that rejects can be relaxed later without changing a model that loads.

### 10. Hashes, schema and `describe`

A new type with new keys: absent keys are left out, so no existing model, system hash or run
id moves. `retest` is a mapping, so its keys sort. Written defaults stay written
(`scrap_rate: 0%`, `capacity: 1 parts`; N1, ADR-0022 §1). The model format stays `"1.0"`: the
catalog adds a type, as M6 added keys. `schemas/model/1.0.json`, the stubs and `describe` are
regenerated from the types in the same change (CLAUDE.md, B3).

**Reading a run (ADR-0033).** Tag 22's name in a trace query is `inspection_decision`
(`Domain::MESSAGES`, `message_name`); tags 20 and 21 keep `arrive` and `return`, so
`message == 'inspection_decision'` finds every outcome, one per inspection, as a `decision`
record of the Inspection. An outcome is no state: a page's `state` stays empty for it. The
Inspection's `SUMMARY`, what `render` writes in its box, is `inspection_time`, `scrap_rate`,
`rework_rate`, `rework_to`, `retest`, `max_reworks`, `capacity`, `mtbf`, `mttr`, each only
when the model holds it. Its shape follows from `Ports::Both`, a rectangle. `rework_to` is
not drawn as an arrow: the diagram's edges are the flow's (ADR-0033 §5), and the box names
the way back. Page 12's line C has a diagram snapshot, as every reference model does.

## Amendments

Written where they stand, with this ADR's acceptance, each marked "Amended by ADR-0035":

- **Spec §4**, the Inspection row: its parameters gain `retest`, `max_reworks`, `capacity`,
  MTBF and MTTR as a Machine's; its invariant reads per inspection. "Routing and control
  logic": a condition reads quality state as `quality` and the rework count as `reworks`.
- **ADR-0022 §5:** an Inspection uses the table and never enters `setup`; a part it scraps or
  sends back passes through `blocked` for zero time. **§7:** `ItemAttrs` carries the quality
  state, which only an Inspection changes. **§8:** the Inspection's streams. **§9:** tags 20 to
  22 and the encoding rule of B2. **§10:** the Inspection's invariants.
- **ADR-0023 §2:** `quality` and `reworks` in the environment, with an Inspection; disagreement
  4 resolved. **§3:** attributes do not change while a part is in a holder. **§8:** loops are
  found over flow and every `rework_to`; an Inspection's flow edges with its `rework_to` count
  as one exit edge with a way back, as a split's; `rework_to` is a gate's back edge (rule 3);
  errors found through it point at `components[i].rework_to`; the reason for "a condition alone
  is no exit" reworded. **§13:** facts `rework_to` and `sets_quality`.
- **ADR-0025 §1:** `MessageFact::Outcome`, `Fact::Outcome`, `PlaceSpec::outcomes`,
  `ComponentType::OUTCOMES`. **§2:** the two KPIs, `Kpi::Outcomes` and `Kpi::OutcomeShares`,
  and the signatures that accept an Inspection.
- **ADR-0033 §1:** `Flow`'s names gain `inspection_decision`. **§5:** `Flow` names the
  Inspection's `SUMMARY` (§10).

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
  record lines, stream hash and metrics; `m5_event_lines_are_unchanged` stands;
  `a_model_without_rules_moves_no_larger_message_than_it_did` stands. **Changed, and the commit
  says why:** each golden snapshot's `messages:` line, the CLI snapshots' `message_format`, and
  every run id and experiment id in the CLI and run-layer snapshots, all from the move to `/3`
  (§6). `ids.rs` builds its own inputs, with its own format, so its pinned ids stay.
- **The fold:** `Fact::Outcome` counts by position; a position past `PlaceSpec::outcomes` is
  refused; `inspected` and `outcome_shares` against hand counts from a written list of facts.
- **States:** `inspection_never_enters_setup`; a scrapped or reworked part writes the zero-time
  `blocked` note, as a Machine's returning part does.
- **Tag 22:** the decoder refuses each disagreeing combination of §6;
  `rework_takes_what_rounding_leaves` with 30 % and 70 %, and with shares whose binary64 sum
  falls short of 1; `scrap_takes_what_rounding_leaves` with 99.9999999995 % and 0 %, which
  never gives a rework; a `limited` record with a certain rework decodes;
  `certain_bounds_draw_nothing`: 99.9999999995 % with 0 % and 100 % with `max_reworks` draw
  nothing and `draws_random` is false, while 2 % with 5 % draws and it is true.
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
  writes the same records and the same metrics. Once for v0.2 and for every model, the move to
  `taktsim-components/3` changes the trace header's message format, each result's
  `runs[].trace.message_format` and every run id, so no earlier stored run is reused, and
  `trace query` refuses traces written before the move (§6).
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
| Inspection states: Machine's `MachineState` and table, never `setup`; a part that leaves at once passes through `blocked` for zero time; `STATES` of five | state shares, M18 | every state share of an inspection | `inspection_transitions_are_in_its_table`, `inspection_never_enters_setup` |
| The outcome bounds c₁, c₂ in binary64; when the shares sum to 100 % within 10⁻⁹ pp, c₂ = 1 with a rework rate above 0 %, else c₁ = 1 | every outcome drawn | every result with an inspection | `rework_takes_what_rounding_leaves`, `scrap_takes_what_rounding_leaves`, `shares_converge_to_the_declared_rates` |
| Streams `inspection_time` and `outcome`; a draw only for an uncertain outcome; one per inspection in end order | common random numbers, exact models | every draw of every model with an inspection | `stream_purposes_are_pinned`, `certain_outcomes_draw_nothing` |
| Tags 20 and 21: the quality only for a part whose quality is not the initial one; tag 22 `InspectionDecision`, its fields and the combinations the decoder refuses | trace contract, M18, `explain` | a new `FORMAT`, every trace with an inspection | `messages_round_trip`, `the_byte_layout_is_pinned`, `every_record_recomputes_its_own_choice`, `tag_22_has_one_encoding_per_meaning` |
| Format `taktsim-components/3`: changes the header, each result's `runs[].trace.message_format` and every run id once, for every model; records, stream hashes and metrics of a model without an Inspection stay; `trace query` refuses `/2` | every stored run, every run id, every reader | a new `FORMAT` again; reading `/2` can be added later | `models_without_inspection_keep_their_records`, `every_input_changes_the_run_id`, CLI snapshots, `a_trace_of_another_message_format_is_refused` |
| KPIs `inspected` (unit `outcomes`) and `outcome_shares`, their rows, labels and units; `Kpi::Outcomes`, `Kpi::OutcomeShares` | scripts and `compare` reading results | a deprecation | `kpis_match_hand_counts`, CLI snapshots |
| The neutral path of an outcome: `ComponentType::OUTCOMES`, `MessageFact::Outcome { name, item }`, `Fact::Outcome { time, item, resource, outcome }`, `PlaceSpec::outcomes` | every later package that decides outcomes; the fold | every package (semver major) | doc tests, `flow_reads_every_message`, `outcome_facts_count_by_position` |
| Facts `rework_to` and `sets_quality` on `StationFacts`; `ItemAttrs::quality` | later packages and stations | every package | doc tests, `a_rule_on_a_type_without_the_facts_is_rejected` |
| No core change, no new external crate | the small core, the bill of materials | none | `ci/check-crates.sh`, `cargo deny check`, `Cargo.lock` diff |

Free to change later: the limits of §9 (relaxing breaks nothing), where the code is shared with
Machine, and the packing of `Quality` in memory.

## Spec and code disagreements

| # | What | Where | Resolution |
| --- | --- | --- | --- |
| 1 | Spec §4's row lists four parameters; an inspection station also fails, has places, and needs a rule for parts that come back | spec §4 | add `retest`, `max_reworks`, `capacity`, MTBF, MTTR (amendment) |
| 2 | ADR-0023 §3 and §8 rest on "attributes never change" | ADR-0023 | true within a holder; amended, and the loop rule kept |
| 3 | ADR-0022 §5 says `busy` never goes straight to `idle` or `starved`, while a scrapped or reworked part leaves as its inspection ends | ADR-0022 §5 | it passes through `blocked` for zero time, as a Machine's returning part does; the table stays |
| 4 | Page 12 writes `scrap_rate: 0.02`, which ADR-0020 §10 rejects | `docs/concepts/12-scrap-rework.md` | write `2%` and `5%` in the M17 pull request, with the page's run |
| 5 | ADR-0024 §3 says no component in the catalog scraps | ADR-0024 §3 | an Inspection does; the rule is unchanged, so no amendment |
| 6 | ADR-0034 (M15c, open) says `taktsim-components/2` stays | ADR-0034 | true for M15c alone; with this ADR the format is `/3` for v0.2 (§6) |

**Other v0.2 tracks.** ADR-0033 (M14, open) adds `Domain::MESSAGES`, the names a trace filter
compares `message` with: it needs `inspection_decision` for tag 22, while tags 20 and 21 keep
the names `arrive` and `return`. Whichever of the two pull requests merges second adds it. Both
edit ADR-0025's status line; the second to merge rebases that line.

## Order of work

1. Model side: none; the loader learns no type.
2. Components: `Quality` in `ItemAttrs`, tags 20 to 22, the format; the type, its keys and
   decoder; facts; the outcome step on Machine's code; the checks of §9 in `flow.rs`, with
   `rework_to` in the loop rule; conditions.
3. Stats and the run layer: `Fact::Outcome`, `PlaceSpec::outcomes`, the two KPIs.
4. Schemas, stubs, `describe`, the malformed corpus, golden cases, property tests, page 12.

## Questions for the owner

None. Every point is an engineering decision under "Roles": the component is in v0.2's scope,
no principle has an exception, no dependency is added and no gate is loosened.

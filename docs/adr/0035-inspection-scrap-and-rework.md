# ADR-0035: Inspection: scrap and rework

- Status: accepted (2026-12-06, PR #106), by review; condensed 2026-12-21
- Changed since by ADR-0039 (§8, OEE's quality), ADR-0041 (`stopped`) and ADR-0053 (a repair
  bench, §4, and its arrow in a diagram, §10; time and rates per variant, §3, §9) and ADR-0054
  (an Assembly, §4, §6) and ADR-0055 (a Split, §3, §4); the text below is what holds now
- Full text, with the options and tests:
  `git show c6c70f4:docs/adr/0035-inspection-scrap-and-rework.md`

Code and other records cite the section numbers and labels, so they stay as they were.

## Context

v0.1 could draw a rework loop with a `split`, but could not scrap a part, nor say that a
repaired part is tested differently. An agent that modelled a leak test could not write "a
resealed part passes".

## The vocabulary

```yaml
- id: qc
  type: Inspection
  inspection_time: 40s            # required, not a constant 0s
  scrap_rate: 2%                  # default 0%
  rework_rate: 5%                 # with rework_to; default 0%
  rework_to: weld                 # with rework_rate
  retest:                         # optional, both keys required
    scrap_rate: 1%
    rework_rate: 2%
  max_reworks: 2                  # optional, 1 to 65,535
  capacity: 1 parts               # as a Machine's, as are mtbf and mttr
```

`inspection_time_by_variant`, `scrap_rate_by_variant` and `rework_rate_by_variant` give a
variant its own value (ADR-0053 §4).

With an Inspection in the model, conditions can read `quality` (`unchecked`, `passed` or
`rework`: the part's last outcome) and `reworks` (how often the part has been sent to rework,
in its life).

## Decision

### 1. The component

`Inspection` is its own type that shares Machine's code (**C2**): handshake, places, blocking,
failures, return lane. It uses Machine's states without `setup`.

At the end of each inspection the outcome is decided and recorded. A scrapped part is
disposed of as `Disposal::Scrapped`. A reworked part goes straight into `rework_to`'s return
lane and never waits. Both pass through `blocked` for zero time, so `busy` still never goes
straight to `idle` or `starved`. A passed part is routed from its new attributes and waits
for room like a Machine's.

### 2. The quality state and what a condition reads

`ItemAttrs` carries `quality` with the rework count, and only an Inspection changes it, as
its inspection ends (**A1**). So a part's attributes never change while it is in a holder. The two
paths exist only when some component states the fact `sets_quality`; otherwise they are
unknown paths, with a fix that names the types that set it. A `when` is still no exit from
a loop (ADR-0023 §8).

### 3. What limits a unit's rework passes

1. **The rates:** `retest`'s if the part's quality is `rework`, otherwise the first ones,
   its variant's where it has its own. So a repaired part is retested at whichever Inspection
   it reaches next.
2. **The draw:** u against c₁ = scrap and c₂ = scrap + rework: scrap if u < c₁, rework if
   u < c₂, otherwise pass. When the shares sum to 100 % within 10⁻⁹ percentage points, c₂ is
   exactly 1 if the rework rate is above 0 %, else c₁ is. Nothing is drawn when the bounds
   leave one outcome.
3. **The limit:** a rework when `reworks` ≥ `max_reworks` becomes a scrap. The count is over the
   part's life, across Inspections (**M1**).

A rework rate of 100 % needs `max_reworks` or a `retest` that ends the loop; if the repaired
part first passes another Inspection, only `max_reworks` ends it. Where the way back passes a
Split, neither can, since the pieces are new: there all three are refused (ADR-0055 §3). "A repaired part
always passes" is `retest: {scrap_rate: 0%, rework_rate: 0%}`.

### 4. Rework: the loop

`rework_to` is a key, not an edge in `flow` (**X1**), and ADR-0023 §8's loop rule reads it:

- loops are found over the flow edges and every `rework_to`;
- every `rework_to` is a way back, wherever the Inspection's flow edges go;
- `rework_to` names a Machine, Inspection, Assembly (ADR-0054 §3) or Split (ADR-0055 §2), not itself, from which flow
  leads back to it;
- errors found through it point at `components[i].rework_to`.

So a repair bench beside the line (`qc → repair → qc`) loads (ADR-0053).

### 5. Streams and draws

`inspection_time` at each start; `outcome` at each end whose bounds are uncertain; `failures`
and `repairs` as a Machine's. Changing a rate moves no other draw. `draws_random` uses the same
test as the run, so a model with certain outcomes and constant times draws nothing.

### 6. Trace

| Tag | Message | Fields |
| --- | --- | --- |
| 20, 21 | `Arrive`, `Return` with a quality other than the initial one (**B2**) | as tags 5 and 15, then quality u8, reworks u32 |
| 22 | `InspectionDecision`, a decision record, never delivered | item u64, outcome u8 (0 pass, 1 rework, 2 scrap), retest, limited, drawn (u8 each), reworks u32 (before), c₁, c₂, draw (f64 bits) |

A record explains its own outcome, and the decoder refuses fields that disagree, or tag 20 or 21
with the initial quality. A part without a quality keeps its bytes. A unit with a material has
tags of its own, 33 and 34, whatever its quality (ADR-0054 §6).

The message format moved to `taktsim-components/3`, once for v0.2. That changed every trace
header and run id, but no record, stream hash or metric of a model without an Inspection.
`trace query` refuses `/2` traces (exit 7, `trace.format`); rerun the model.

### 7. Conservation and invariants

Core's identity covers scrap unchanged. Machine's invariants hold, and inspected = passed +
scrapped + reworked, counted per inspection: a part inspected twice counts twice (B8).

### 8. KPIs and the result

| Metric | Unit | Rows |
| --- | --- | --- |
| `inspected(<id>)` | `outcomes` | the total and one per outcome, `{outcome: passed, rework or scrap}` |
| `outcome_shares(<id>)` | `share` | one per outcome, ÷ inspections; undefined if none |

`scrapped(<id>)` exists for any component that scraps. An outcome reaches the fold in neutral
words: `ComponentType::OUTCOMES`, `MessageFact::Outcome { name, item }`, `Fact::Outcome`. An
Inspection's OEE quality is its passed share; how a scrap counts against a Machine is in
ADR-0039 §4.

### 9. Validation errors

Each with its path and an example: a bare share (`2%` is the fix); shares outside 0 to 100 %
or together above it, also for one variant; a rate per variant without the general one;
`rework_rate` without `rework_to`, or the reverse; `retest` or `max_reworks` without rework,
reported at the whole entry; a `rework_to` that breaks §4; an endless loop (§3).

### 10. Hashes, schema and `describe`

A new type moves no existing hash, and the model format stays `"1.0"`. Tag 22's query name is
`inspection_decision`; tags 20 and 21 keep `arrive` and `return`. A diagram writes `rework_to`
in the box and draws it as a dotted arrow, so a repair bench hangs together with its line.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| Its own type | keys on Machine, or an outcome on any station | every Machine model's schema would grow |
| The quality on the item | a visit counter on every item | a retest does not depend on visits, and every loop's trace would change |
| `retest` and `max_reworks` | a list of rates per pass | an agent would have to work out shares that mean "then scrap" |
| | conditions alone | they cannot keep the retest's time and skip its failure |
| A limit over the part's life | per Inspection, or since the last pass | a second number; a new key can add it |
| `rework_to` | flow edges on `quality == 'rework'` | a rework would have to wait like any part |
| The outcome as a record | inferring it from later events | a pass would be dated by when it found room |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The type and its keys | a model format migration |
| What an outcome, `retest` and `max_reworks` mean; the bounds; the streams | silently different results |
| `rework_to` in the loop rule | relaxing is free, tightening breaks models |
| `quality` and `reworks` in conditions | a model format migration |
| Never `setup`; zero-time `blocked` | every state share of an inspection |
| Tags 20 to 22 and the format `/3` | a new message format |
| `inspected`, `outcome_shares`, their rows and units | a deprecation |
| `OUTCOMES`, the outcome facts, `rework_to` and `sets_quality` on `StationFacts` | every later package |

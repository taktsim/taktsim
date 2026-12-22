# ADR-0053: Repair beside the line, and inspection per variant

- Status: accepted (2026-12-22, PR #208), by review
- Changed since by ADR-0054 (an Assembly, §3) and ADR-0055 (a Split, §3); the text below is what
  holds now
- Blocks: M22
- Amends: ADR-0023 §8, §12; ADR-0028 §5; ADR-0035 (vocabulary, §3, §4, §9); ADR-0039
  (vocabulary)

## Context

`test → repair → test`, where only units sent to rework go to the bench, is refused today:
new units enter the loop at the test, and the loop rule lets them enter only where rework
comes back. Five of seven kinds of line met that refusal
([`docs/coverage-2026-12.md`](../coverage-2026-12.md)). And an Inspection has one time and one
set of rates, whatever the variant.

```yaml
components:
  - {id: test, type: Inspection, inspection_time: 40s, rework_rate: 8%, rework_to: repair}
  - {id: repair, type: Machine, cycle_time: 5min}
flow:
  - [source, test, pack]
  - [repair, test]
```

## Decision

### 1. The loop rule: only what the argument needs

A **way back** is a move that never waits, into a return lane. There are two:

- every `rework_to`;
- a target of a gate's `split`, when the flow edges alone, without any `rework_to`, lead from it
  back to the gate. A gate is what it was (ADR-0023 §8), judged on the loop over the flow edges
  and every `rework_to`. A split that goes forward offers and waits like any edge.

The rule:

1. With the ways back left out, the flow has no cycle.
2. Every way back goes to a station that takes returns.
3. Among components that all reach each other over the flow edges alone, all splits back go to
   one station. So two splits that close one cycle between them, where neither is plainly the
   way back, stay refused.

A station that only a `rework_to` names counts as connected.

Gone are the conditions that new parts enter a loop only at its return target, that all its
`rework_to` name one station, and that an Inspection's flow edges all leave it. So these load
too: two tests in a row that send rework to one station or each to its own bench, one bench for
two tests, and rework to one of two parallel machines.

**No loop comes to a standstill.** A part waits only for a place at a target of an edge that is
not a way back. By 1 those edges have no cycle, so every chain of waiting ends: at a station
that is working, being repaired or outside working time, or at a Sink. Each ends by itself, and
the chain moves. A test never waits for its bench.

**What the rule does not promise.** That each part gets its turn. Returns go ahead of new parts,
so where new parts also enter elsewhere in the loop, a lane that never empties holds back those
offered at its station; and a dispatching rule can prefer other parts, as at any merge.

### 2. The test has no lane for repaired units

A repaired unit is offered to the test and waits at the bench, like any part at a merge.
Without a rule the test takes the oldest offer. A Buffer between bench and test is a shelf for
repaired units. No rule puts them first yet; one can be added to `control.dispatch`.

### 3. The return lane may have no bound

ADR-0023's bound C, summed over the loop of flow edges and every `rework_to`, holds because new
parts enter only at the one return target, and only while its lane is empty. Where that is still
so, C stays, checked at every event, unless an Assembly stands in the loop past the target, or a
Split anywhere in it: the parts an Assembly keeps, and the pieces a Split gives, can be more units
than C counts (ADR-0054 §3, ADR-0055 §3). Elsewhere the lane has **no bound**: a bench that is too
slow gets a growing pile, as on a real floor, and the test goes on. It shows as a bench always
`busy` and in `held(repair)`.

Memory stays bounded by the limit on parts alive (ADR-0028). Its failure names the fullest
component that has a key to hold fewer, here perhaps an innocent Buffer. So **when components
without such a key together hold more than half of all parts alive, the fullest of them is
named**, without an example.

### 4. Inspection per variant

Four optional keys, each a mapping from variant to value, as a Machine's
`cycle_time_by_variant`:

| Key | Instead of | Stream |
| --- | --- | --- |
| `inspection_time_by_variant` | `inspection_time` | `inspection_time` |
| `scrap_rate_by_variant` | `scrap_rate` | `outcome` |
| `rework_rate_by_variant` | `rework_rate` | `outcome` |
| `ideal_inspection_time_by_variant` | `ideal_inspection_time` | none |

- A variant not listed takes the key without `_by_variant`. For the two rates that key must be
  written too, `0%` included, so a reader sees what the others get; `rework_rate: 0%` counts
  as rework for `rework_to`, `retest` and `max_reworks`. A variant no Source declares is
  refused. The ideal times follow ADR-0039's rules for a Machine's.
- Each entry follows the rules of the key it replaces. Scrap and rework sum to at most 100 % for
  each listed variant, with the general rate where it has no own. A rework rate of 100 % needs
  an end for a variant as in general (ADR-0035 §3).
- `retest` and `max_reworks` hold for all variants. Without `retest`, a repaired unit is tested
  again at its variant's rates.
- No stream is new, so an entry moves no draw of another component or purpose.
- The mean times per variant reach the dispatching rules, so `shortest_processing_time` works
  at an Inspection.

### 5. What does not change

No new message, tag, metric or error name: `inspection_decision` already carries the bounds it
used. The model format stays `"1.0"`. Every model that loads today loads, with the same hash and
the same trace byte for byte.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 the rule as the argument needs it | also allowing "a station that only return visits pass" | one more concept to explain, and it still refuses a bench shared by two paths, or two tests in a row |
| | every split target inside a rework loop as a way back | a split forward to a test would skip its places, and adding 1 % rework would remove blocking |
| | gates judged on the flow edges alone | it refuses models that load today |
| §2 no lane at the test | a second kind of lane, for units that come by flow | nothing locks up without it, and it would fix an order that a dispatching rule can state |
| §3 no bound | holding new units back while the loop holds C | with one place each, the line would stop whenever two units need repair |
| | a full bench that makes the test wait | the bench waits for the test and the test for the bench: the standstill |
| | a `capacity` for the lane | it needs one of the two above; a key can be added |
| §4 flat keys | one key `by_variant` with a set of keys per variant | Machine has the flat form, and one pattern is enough |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The loop rule, and which moves are ways back | every result of a line with rework; tightening it breaks models that load; relaxing it is free |
| A repaired unit waits as an offer; the lane without a bound | every result of a line with a bench |
| The four keys, what an unlisted variant takes, the streams | a model format migration |
| Which component the limit on parts alive names | scripts that read the failure |

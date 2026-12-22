# ADR-0053: Repair beside the line, and inspection per variant

- Status: proposed (accepted by review when its pull request merges)
- Date: 2026-12-22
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

A **way back** is a move that never waits: every `rework_to`, and, as before, each target
inside the loop of a `split` that leaves a gate (ADR-0023 §8). The rule becomes:

1. **With the ways back left out, the flow has no cycle.**
2. Every way back goes to a station that takes returns.

A station that only a `rework_to` names counts as connected.

Gone are three conditions: that all ways back of a loop go to one station, that new parts enter
only there, and that an Inspection counts only when its flow edges all leave the loop. So these
load too: two tests in a row that send rework to the same station or each to its own bench, one
bench for two tests, and rework to one of two parallel machines.

**No loop comes to a standstill.** A part waits only for a place at a target of an edge that is
not a way back. By 1 those edges have no cycle, so every chain of waiting ends: at a station
that is working, being repaired or outside working time, or at a Sink. Each of these ends by
itself, and then the chain moves. A test never waits for its bench: it hands the unit over and
is free.

**What the rule does not promise.** A unit may go round often, as its rates say, and a
dispatching rule at the test can prefer new units for as long as they come, as at any merge.

### 2. The test has no lane for repaired units

A repaired unit is offered to the test and waits at the bench, like any part at a merge.
Without a rule the test takes the oldest offer, so new units cannot hold it back for ever. A
Buffer between bench and test is a shelf for repaired units. No rule puts repaired units first
yet; one can be added to `control.dispatch`.

### 3. The return lane may have no bound

ADR-0023's bound C, the places of the loop, holds because new parts enter only at the return
target, and only while its lane is empty. Where that is still so, C stays, computed at load and
checked at every event. Elsewhere the lane has **no bound**: a bench that is too slow gets a
growing pile, as on a real floor, and the test goes on. It shows as a bench always `busy` and in
`held(repair)`.

Memory stays bounded by the limit on parts alive (ADR-0028). Its failure names the fullest
component that has a key to hold fewer, which here could be an innocent Buffer. So **a component
that holds more than half of all parts alive is named first**, with an example only if its type
gives one. Until now only a loop around a very large Buffer could put that many on a lane, so
hardly any other failure changes.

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
  written too, `0%` included, so a reader sees what the others get. The ideal times follow
  ADR-0039's rules for a Machine's.
- Each entry follows the rules of the key it replaces. Scrap and rework sum to at most 100 % for
  each listed variant, with the general rate where it has no own. A rework rate of 100 % needs
  an end for a variant as in general (ADR-0035 §3), and the error points at the entry.
- `retest` and `max_reworks` hold for all variants. Without `retest`, a repaired unit is tested
  again at its variant's rates.
- No stream is new, so an entry moves no draw of another component or purpose.
- The mean times per variant reach the dispatching rules, so `shortest_processing_time` works
  at an Inspection.

### 5. What does not change

No new message, tag or metric: `inspection_decision` already carries the bounds it used, so a
trace shows which rates a unit met. The model format stays `"1.0"`. Every model that loads today
loads, with the same hash and the same trace byte for byte. A loop still refused gets the errors
of today, `model.not_allowed` at the edge that keeps it closed, with a fix.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 the rule as the argument needs it | also allowing "a station that only return visits pass" | one more concept to explain, and it still refuses a bench shared by two paths, or two tests in a row |
| §2 no lane at the test | a second kind of lane, for units that come by flow | nothing locks up without it, and it would fix an order that a dispatching rule can state |
| §3 no bound | holding new units back while the loop holds C | with one place each, the line would stop whenever two units need repair |
| | a full bench that makes the test wait | the bench waits for the test and the test for the bench: the standstill |
| | a `capacity` for the lane | it needs one of the two above; a key can be added |
| §4 flat keys | one key `by_variant` with a set of keys per variant | Machine has the flat form, and one pattern is enough |
| | rates per variant inside `retest` | nobody asked yet; adding them later breaks nothing |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The loop rule | tightening it breaks models that load; relaxing it is free |
| A repaired unit waits as an offer; the lane without a bound | every result of a line with a bench |
| The four keys, what an unlisted variant takes, the streams | a model format migration |
| Which component the limit on parts alive names | scripts that read the failure |

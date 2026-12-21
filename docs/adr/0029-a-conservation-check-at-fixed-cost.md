# ADR-0029: A conservation check at fixed cost

- Status: accepted (2026-12-05, PR #89), by review; condensed 2026-12-21
- Full text, with the proof, the measurements and the tests:
  `git show c6c70f4:docs/adr/0029-a-conservation-check-at-fixed-cost.md`

Code and other records cite the section numbers, so they stay as they were.

## Context

After every event core compares the items a component reports holding with its own records
(ADR-0018). Listing them all costs more with every item held, so a checked run with a growing
Buffer slowed down as the square of its size. The check must stay a comparison of what the
component's **own data structures** say with core's records. Core reading back its own counts
would check nothing.

## Decision

### 1. What is checked

After each call, in this order, the first problem stops the run and names the smallest item:

| Problem | Meaning |
| --- | --- |
| `LetGoUnheld` | the component let go of an item it does not hold (only a ledger can show this) |
| `ReportedTwice` | it holds an item twice |
| `NotHeld` | it holds an item that core records elsewhere, gone or never created |
| `CountMismatch` | core records it holding an item it does not have |
| `Unbalanced` | core's totals do not add up: an engine bug |

### 2. How: a ledger of moves

A component may keep a `Ledger`. Its data structures write +1 for each item they take in and −1
for each they let go of. Core writes down what it moved for that component during the same call and
compares the two, at O(m log m) for m moves, whatever the component holds.

### 3. Nothing the full list caught escapes

Before a call both sides agreed, so what they hold afterwards differs exactly where the moves
differ. The report is the same, word for word, at the same event. It rests on one duty of the
component: **the ledger is written by the structures that hold the parts, not beside them.** A
ledger written beside them can miss a slip, and `check_in_full` in a package's tests finds that.

### 4. The design in core

- `Component::ledger` returns `None` by default; such a component is checked through `held_items`
  in full, as before.
- `Engine::check_in_full()` compares both ways, for tests.
- Without checks a ledger is closed and writing in it does nothing.
- The check only reads. Traces and results are byte for byte the same.

### 5. The standard components

Buffer, Source and Machine keep their parts only in the crate-private `KeptQueue` and `KeptMap`,
whose every insertion and removal writes the ledger. A Sink holds nothing.

### 6. Cost

A checked runaway reaches the limit of ADR-0028 in about the time of an unchecked one. Still
proportional to what is held: a Source checking its own batch, at most 65,535 parts, and a Buffer
choosing a part by a routing rule.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| A ledger | core's own counts | compares core with itself |
| | a fingerprint of what is held | misses a slip when hashes collide, and names no item |
| | the full list now and then | reports events later, at the wrong event |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `Component::ledger`, `Ledger` and `check_in_full` | a major version for component packages |
| The order and text of the reports | tests and scripts that read them |

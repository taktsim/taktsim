# ADR-0046: Several plant codes for the same states

- Status: proposed (accepted by review when its pull request merges)
- Date: 2026-12-08
- Amends: ADR-0036 §3 (`states`: a state named under two codes) and §8 (the comparison
  document's `row`)
- Spec: §2 principles 2 (typed end to end: invalid input refused with its fix) and 4
  (verifiable: every row used or listed); ADR-0036 §3, §5, §8, §9
- Issue: #136, from the v0.2 reality check (`docs/reality-check-v0.2.md` §5, point 8)

## Why acceptance by review

The checks format and the comparison document are formats, and a format is an engineering
decision (CLAUDE.md, "Roles"). This one is a pure addition: every checks file that loads
today loads with the same meaning, and every comparison document of today reads as it
did. It still has a one-way door (a new key in the comparison document, and a meaning for
input that was refused), so it is recorded here rather than in the pull request alone.

## Context

Real data often write one state under several codes. In the reality check's brick plant,
code 6 and code 8 both meant "off". ADR-0036 §3 says "a state named under two codes is an
error", so `states: {"6": off, "8": off}` is `checks.duplicate`. That error's example,
`states: {"2": [idle, starved]}`, shows the opposite case (one code for several states),
so it does not say how to proceed. The workaround, putting code 8 under `ignore_codes`,
leaves its time out of the measured shares, which changes them.

## Decision

1. **Codes that name the same states are one row.** Within a state-share check, two or
   more codes of `states` whose values name the same set of states (order and repeats
   aside: `off` and `[off]` are the same) are read as one row. Its measured share in a
   period is the time under any of its codes ÷ the time not in an ignored code (ADR-0036
   §5, unchanged otherwise). Its simulated share is the share of those states, as for
   one code. The checks format does not change: `states` stays a mapping from each code
   to a state name or a list of them, and `taktsim-checks/1` stays.
2. **A state under two codes with different sets is still `checks.duplicate`.**
   `{"6": idle, "8": [idle, starved]}` cannot be read as one row or two without
   guessing, so it is refused as before. The message now says why ("with different
   states; codes that mean the same take the same states, and are read as one"). The
   allowed text says "each state under one code, or the same states under several
   codes". The example shows the two codes of the error with the same state:
   `states: {"6": idle, "8": idle}`.
3. **The row says which codes it read.** In the comparison document a row's `code` is
   the lowest of its codes, so the row is identified as before. A new optional key
   `codes` lists all of them in numeric order, and is absent for a row of one code. Its
   `states` are written as the first of its codes in the file lists them. The text view
   writes such a row `codes 6, 8 (off)`. Rows stay ordered by `code`.
   `taktsim-comparison/1` stays: the key is optional and new.
4. **Nothing else changes.** A state named twice in one code's list is still
   `checks.duplicate`, now with its own message ("named twice under code 6") and the list
   as it should read. A code in both `states` and `ignore_codes` is still an
   error, whichever row it joined. A row of any merged code is used, never
   `unmapped`. Each type state named by no code is still listed as not compared.

## Consequences

- A plant's data with several codes per state compare without editing the data and
  without dropping time. The reality check's code 8 can be named as `off` beside
  code 6.
- An agent that reads `row.code` alone still finds the row. One that wants every code
  reads `row.codes`.
- The one-way doors are below.

## One-way doors

| Decision | Reversing costs |
| --- | --- |
| Codes with the same states are one row (§1) | Making it an error again refuses checks files that load today |
| `row.codes` in the comparison document (§3) | Removing or renaming it is a comparison-format version |
| `code` is the lowest code of a merged row (§3) | Changing it changes how existing documents identify rows |

## Tests

| Test | Crate |
| --- | --- |
| `codes_for_the_same_states_are_read_as_one` (the share by hand, `code` and `codes`, the text view, the document read back) | `taktsim-run/tests/compare.rs` |
| `a_state_under_two_codes_with_different_states_is_refused` (path and example), and ADR-0036's "a state under two codes" case, unchanged | `taktsim-run/tests/compare.rs` |
| `describe_is_fresh` (the comparison schema with `codes`) | `taktsim-cli/tests/contract.rs` |

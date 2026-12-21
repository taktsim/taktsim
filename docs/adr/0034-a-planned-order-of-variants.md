# ADR-0034: A planned order of variants

- Status: accepted (2026-12-06, PR #104), by review; condensed 2026-12-21
- Changed since by ADR-0050 (order lists are placed in v0.3); the text below is what holds now
- Full text, with the options, error texts and tests:
  `git show c6c70f4:docs/adr/0034-a-planned-order-of-variants.md`

Code and other records cite the section numbers and labels, so they stay as they were.

## Context

A Source could draw each part's variant only at random from shares. A line that runs a planned
order, such as "3 large in every 10, evenly spaced", could not be written, and with
changeovers the order decides how many there are. This record says which variant comes next,
never when, how many or for whom: order lists with dates come in v0.3.

## Decision

### 1. The key and its form

```yaml
- id: source
  type: Source
  interarrival: 1min
  sequence: [large, {variant: small, count: 2 parts}, large]
```

`sequence` is a list of at least one entry: a variant name (one part) or a run
`{variant, count}` with a count in `parts` (**K1**). The Source releases parts in that order and
starts again after the last. The names in it are the variants the Source makes, visible to
conditions, cycle times and setup matrices.

### 2. "Evenly spaced": written out, not computed

The user writes the order (**E1**). taktsim does not spread counts by a rule. A key with a named
rule could come beside it later.

### 3. With other keys

- With `variants` or `batch`: an error. Shares follow from the sequence, and a batch has one
  variant.
- With `priority`, `priority_mix`, `due_in`, or on demand: allowed, unchanged.

### 4. Where the order starts, and what stays random

At the first entry, in every replication (**P1**). A warm-up, a break or a shift does not reset it.
The sequence draws nothing and takes no `variant` stream, so no other draw moves, and a model
with constant times stays exact and needs no seed.

### 5. What "releases in that order" means at run time

The Source takes the next entry when it decides a part's attributes, and the parts leave in
that order in every mode. An invariant checks the position against the number of parts taken,
at constant cost.

### 6. Setups, dispatching, conditions and pools

The sequence is the order parts leave the Source. FIFO buffers keep it; `minimum_setup`, pools,
splits and other disciplines may reorder, as they always do.

### 7. Load-time errors

Each with path, found, allowed and an example. The limits are 65,535 written entries and
4,294,967,295 parts in one pass. A rule between two keys is reported at the Source's entry.

### 8. Normalized form and hashes

Adjacent entries of one variant merge into one run; a run of one part is its bare name. Runs are
not merged across the end of the list, and a repeating list is not shortened: `[a, b, a, b]` has
its own hash. `sequence` is in the system hash. A model without it keeps its hashes.

### 9. Trace and result: nothing new

The variant travels on `Arrive` as before. The position is not traced: it follows from the model
and the number of parts.

### 10. Acceptance B13

Proven from the trace by `a_source_releases_its_sequence_exactly_and_repeating`.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| A list of names and runs | counts spread by taktsim (K2, E2) | rules differ for three or more variants, and every result would depend on one no plan names |
| | names only (K3) | a campaign of 200 would need 200 names |
| | the names `order`, `pattern` | `order` is for a customer's order |
| Starting at the first entry | a random start (P2) | a draw nobody declared would make an exact model a sampled one |
| | a stated start (P3) | rotating the list says the same |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The key, its entries, and that its names are the variants | a model format change; new keys are free |
| The start, no draw, one entry per part | every result with a sequence |
| The normalized form | every such hash and run id |
| The errors and limits | nothing: relaxing breaks no model |

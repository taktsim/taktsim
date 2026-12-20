# ADR-0034: A planned order of variants

- Status: accepted (2026-12-06, PR #104), by review; Context amended by ADR-0050 (order
  lists are placed in v0.3)
- Date: 2026-12-06
- Blocks: M15c; used by M15b's Try it step and M18 (a line whose setups can be
  counted by hand)
- Spec: §2 principles 1 to 4 and 7, §4 (the Source row, rules, routing), §11 (v0.2,
  B2 and B13); ADR-0013 (streams), ADR-0020 (loader, units in models, normalized
  form), ADR-0022 §1, §7, §8, §9, §10 (Source, setups, streams, trace, invariants),
  ADR-0023 §1, §6, §7, §11 (conditions on `variant`, `minimum_setup`,
  `priority_mix`), ADR-0024 §5 (`draws_random`), ADR-0027 (models start empty),
  ADR-0029 (invariants at fixed cost)

## Context

A Source draws the variant of each batch at random from its shares
(`variants: {large: 30%, small: 70%}`, ADR-0022 §7 and §8): one draw from the
`variant` stream against cumulative fractions over the sorted names. A line that
runs a planned order, such as "3 large in every 10, evenly spaced", cannot be
written. With changeovers (`setup` on a Machine) the order decides how many there
are, so such a line cannot be matched to measured data without it. Agents trying
v0.1.0 on two invented lines met this limit (roadmap, "Eight limits of v0.1.0"),
and the owner placed it in v0.2 as M15c (2026-12-06).

The roadmap asks this ADR for the key and its form, how it goes with `batch`,
`priority_mix` and `variants`, and where the order starts in each replication.
B13 asks that "a Source with a stated order of variants releases them in exactly
that order, repeating". Order lists (order id, quantity, release and due dates,
on-time delivery) stay under "Moved out of v0.2": this ADR says which variant a
Source makes next, never when, how many, or for whom. (*Amended by ADR-0050:* the owner
placed order lists and on-time delivery in v0.3 Lines on 2026-12-20; what this ADR
decides is unchanged.)

Every decision here is an engineering one (CLAUDE.md, "Roles"): a model key, its
errors, its normalized form and its run-time meaning. It adds no dependency, needs
no exception to a principle and changes no trace or result format. So the ADR is
accepted by review, and it has no questions for the owner.

What exists in the code today (`crates/taktsim-components/src/source.rs`):
`VariantMix` decodes `variants` (names, shares above 0 % summing to 100 %);
`Source::build` turns it into cumulative fractions; `SourceBehaviour::next_attrs`
draws one value of the `variant` stream per batch (per part on demand) and finds
the variant; `start` takes the stream only with two or more variants and notes each
name (`VariantName`). `flow.rs` collects the model's variant names from every
Source (`declared_variants`), and conditions, `cycle_time_by_variant` and setup
matrices are checked against them.

## 1. The key and its form

| | K1. `sequence`: a list of names and runs | K2. Counts, spread by taktsim | K3. A list of names only | K4. A one-key mapping per run, `[{large: 1}, {small: 2}]` |
| --- | --- | --- | --- | --- |
| "3 large in 10, evenly spaced" | `[large, small, small, large, small, small, large, small, small, small]` | `{large: 3, small: 7}` | as K1 | `[{large: 1}, {small: 2}, …]` |
| A campaign of 200 A, then 100 B | `[{variant: A, count: 200 parts}, {variant: B, count: 100 parts}]` | not expressible: the rule spreads | 300 names | `[{A: 200 parts}, {B: 100 parts}]` |
| What the model file says is what runs (principle 1) | yes | only through a rule the reader must know | yes | yes |
| Schema | a list of a name or a closed record, like `cycle_time`'s constant or mapping | a mapping | a list of names | names as keys, at most one per mapping |
| Like the existing vocabulary | `priority_mix`'s records `{priority, share}` | `variants`' mapping, with another meaning for the same shape | | no key is data elsewhere in a list |

**K1.** A Source gains one optional key, `sequence`: a list, at least one entry,
each entry either a variant name (one part of it) or a run
`{variant: <name>, count: <n> parts}` (n parts of it in a row). The Source releases
the parts in the order the list gives, from the first entry, and starts again at
the first after the last, for as long as the run lasts.

```yaml
- id: source
  type: Source
  interarrival: 1min
  sequence: [large, small, small, large, small, small, large, small, small, small]
```

A campaign, the same shares in runs:

```yaml
  sequence:
    - {variant: large, count: 30 parts}
    - {variant: small, count: 70 parts}
```

- **The name `sequence`.** It is what a line calls a planned order of variants
  (mixed-model sequencing, sequenced delivery). `order` is rejected because order
  lists will use the word for a customer's order; `pattern` says less;
  `variant_sequence` is longer and the Source has no other sequence.
- **A run's `count` carries `parts`**, as `batch` and `capacity` do (spec §4: every
  quantity carries a unit). A bare name is a run of `1 parts`. A count goes from 1
  up to the limit of a pass (§7), not to `batch`'s 65,535: the normalized form merges
  adjacent runs (§8) and must load again (ADR-0020 §7), so two runs of 60,000 parts
  of one variant must make a run that loads.
- **The variants a Source makes are the names in its sequence.** No separate
  declaration: `when`, `cycle_time_by_variant` and setup matrices see them exactly
  as they see the keys of `variants` (§6).
- **Shares follow from the sequence.** `[large, small, small]` makes one third large
  over each pass. Nothing else states them, so nothing can disagree.

## 2. "Evenly spaced": written out, not computed

| | E1. The user writes the order | E2. taktsim spreads counts by a named rule |
| --- | --- | --- |
| What is released | exactly what is written | what the rule yields: for two variants Bresenham and largest remainder agree; for three or more, Sainte-Laguë, largest remainder and goal chasing give different orders |
| Visible before a run | in the model file | only by running the rule |
| A one-way door | the key only | the key and the rule's output for every count, which every result of every such model depends on |
| A planned line | has its plan written down already: the order is the plan | must find counts whose spread matches its plan |
| An agent writing "3 in 10, evenly spaced" | one line of ten names | one mapping |

**E1.** A line that runs a planned order has the order as its plan, and the model
says what the plan says. An agent turns "3 in 10, evenly spaced" into ten names in
one step, and a reader sees the order without knowing a rule. E2 commits every
result to a rule no plan names, for a saving of one line. If users later ask for
it, a separate key with a named rule can come beside `sequence` with its own ADR;
it breaks no model, and `sequence` stays the form the rule's output can be written
in.

## 3. With `variants`, `batch`, priorities, due dates, on demand

| Key beside `sequence` | Decision | Why |
| --- | --- | --- |
| `variants` | an error | two answers to "which variant next"; shares follow from the sequence |
| `batch` | an error | ADR-0022 §7 gives a batch one variant. A sequence entry per batch would count runs in batches, not in parts, and a batch taking several entries would break "one variant per batch". A run, `{variant: large, count: 4 parts}`, gives parts of one variant in a row; parts that arrive together *and* follow an order wait until a line needs them. Relaxing the error later breaks no model |
| `priority`, `priority_mix` | allowed, unchanged | the priority is drawn per part from its own stream (ADR-0023 §7, §11); the sequence draws nothing and shifts nothing |
| `due_in` | allowed, unchanged | per part, its own stream; `due_in` still needs `interarrival` |
| `interarrival` absent (on demand) | allowed | the next entry is taken when the next part is made, or drawn ahead for a routed Source (§5) |

With `batch` rejected, every Source with a sequence makes one part at a time, so an
entry is always one part, and "in that order" means the order of parts.

## 4. Where the order starts, and what stays random

| | P1. At the first entry, in every replication | P2. At a random entry, drawn once per replication | P3. At an entry the model states |
| --- | --- | --- | --- |
| Randomness | none from the sequence | one draw, on a new stream | none |
| A model with constant times | draws nothing: exact, no seed (ADR-0024 §5) | draws: one sample path per seed | draws nothing |
| What a line does | starts its plan at the plan's start (models start empty, ADR-0027) | | |
| Expressible now | yes | | yes, by rotating the list |

**P1.** Each replication starts at the first entry, and nothing about the sequence
is random. Replications differ only through the streams they already have. A user
who wants another start rotates the list: `[small, large, small]` instead of
`[large, small, small]`. A key for a start (P3) is free to add later; P2 adds a draw
nobody declared and would turn an exact model into a sampled one.

- **Within a run** the position carries on for the whole horizon. A steady-state
  warm-up does not reset it (ADR-0026); M16's shifts and breaks pause resources and
  will not reset it either, since a run is one run of the plan.
- **Streams.** A Source with a sequence takes no `variant` stream. Stream keys come
  from names (ADR-0013), so no other stream shifts. That is what lets M15b compare a
  sequence with the same shares drawn at random under common random numbers: the
  interarrival and cycle-time draws are the same in both models.
- **`draws_random`.** The sequence draws nothing. `Source::draws_random` stays true
  for a non-constant `interarrival` or `due_in`, two or more `variants`, and
  `priority_mix`, and adds nothing for `sequence`. Its destructuring (ADR-0024 §5)
  fails to compile until `sequence` is answered for, and the property test
  `no_draw_claim_holds_on_generated_models` gains generated sequences. A line with a
  sequence and constant times therefore has no seed and an exact answer, which M18
  needs for a hand count of setups.

## 5. What "releases in that order" means at run time

A part is released when it leaves the Source, at its first `Arrive` (ADR-0022 §7).
The Source takes the next entry exactly when it decides a part's attributes today,
in `next_attrs`: at each arrival of a timed Source, at each `Accept` of an
on-demand Source without routes, and when an on-demand Source with routes draws its
next part ahead (ADR-0023 §6). Released order equals that order in each case:

- a timed Source holds at most one batch (ADR-0022 §7, S2), here one part, so the
  part it holds is the next one released, routes or not;
- an on-demand Source without routes makes the part at the moment it leaves;
- an on-demand Source with routes draws one part ahead and draws the next only once
  that one is made, so a declined offer keeps its part and its place.

So the released variants are always the start of the endless repetition of the
sequence. The only part taken and not released is the one a Source holds, or has
drawn ahead, when the run ends.

**State.** The written list is stored as runs `(VariantId, count)` after merging
adjacent entries of one variant (§8), with a cursor: the run's index and how many
of its parts were taken. Each part costs O(1) and no list is expanded.

**Runtime invariant**, added to ADR-0022 §10 and checked at fixed cost
(ADR-0029): the cursor lies inside the list, and its position in the pass equals
the parts taken so far modulo the length of a pass. The start of each run in the
pass is computed once at build, so the check is one addition and one comparison. A
cursor that skipped or repeated an entry breaks it at the event that did so.

## 6. Setups, dispatching, conditions and pools

The sequence decides the order parts *leave the Source*. What a machine downstream
sees is that order unless something between them reorders:

- **A serial line with FIFO buffers** keeps it, so a machine's changeovers are the
  changes of variant between neighbouring entries of the sequence (ADR-0022 §7:
  the first part costs none). "3 large in 10, evenly spaced" changes six times per
  ten parts (five in the first pass); a campaign `[3 large, 7 small]` twice; the same
  shares drawn at random 4.2 times on average (1 − 0.3² − 0.7²). The order, not the
  shares, decides the count, which is why the feature exists.
- **`minimum_setup`** (ADR-0023 §6) takes the same variant first among waiting
  units, so it can take units out of the released order. That is its job; the
  roadmap says so for M15c. B13 is proven at the Source, and the hand count of
  changeovers on a line without a dispatching rule.
- **Pools, `split`, a Buffer with `lifo` or `priority`,** and machines with capacity
  above one can reorder as they do today. Nothing changes in them.
- **Conditions on `variant`** (`when: "variant == 'large'"`) type-check against the
  model's variant names (ADR-0023 §1). `declared_variants` gains the names of every
  Source's sequence, so a condition, a `cycle_time_by_variant` entry or a setup
  matrix may name them, and one that names a variant no Source makes stays an error,
  as today. The limit of 65,535 names in a model counts them too.
- **`VariantId`** stays the index of a name in the model's sorted names
  (ADR-0022 §7). A model without a sequence has the same names and the same ids.

## 7. Load-time errors

Each is reported through the loader or `Flow::check`, so `taktsim validate` and
`run` give it with a field path, what was found, what is allowed and an example.
Paths are written for the Source at `components[0]`.

| Mistake | Path | Found | Allowed | Example |
| --- | --- | --- | --- | --- |
| `sequence` and `variants` | `components[0]` | `` `sequence` together with `variants` `` | one of them: a stated order, or shares drawn at random | `{id: source, type: Source, interarrival: 1min, sequence: [large, small, small]}` |
| `sequence` and `batch` | `components[0]` | `` `batch` together with `sequence` `` | `sequence` makes one part at a time; for parts of one variant in a row write a run | `{id: source, type: Source, interarrival: 1min, sequence: [{variant: large, count: 4 parts}, small]}` |
| an empty list | `components[0].sequence` | 0 entries | at least 1 (`TooFew`) | `[large, small, small]` |
| not a list, such as counts `{large: 3, small: 7}` | `components[0].sequence` | a mapping (`WrongType`) | a list in the order of release; counts are not spread for you, so write the order out | `[large, small, small]` |
| an entry that is neither a name nor a run | `components[0].sequence[2]` | its type | a variant name, or a run | `{variant: large, count: 4 parts}` |
| a name that breaks the variant-name rule | `components[0].sequence[2]` or `….sequence[2].variant` | the name | the rule `variants` already uses (`VARIANT_NAME_RULE`) | `large` |
| a run's count below 1, above the pass limit, or not in `parts` | `components[0].sequence[2].count` | the value | a count from 1 to 4,294,967,295 parts | `4 parts` |
| a run without `variant` or `count`, or with another key | `components[0].sequence[2]` | the missing or unknown key | the record's keys, as every record reports them | `{variant: large, count: 4 parts}` |
| more than 65,535 entries | `components[0].sequence` | the number of entries | at most 65,535 written entries; a longer plan is an order list | `[large, small, small]` |
| a pass longer than 4,294,967,295 parts | `components[0].sequence` | the parts in one pass | at most 4,294,967,295 | `[{variant: large, count: 30 parts}, {variant: small, count: 70 parts}]` |
| a condition, `cycle_time_by_variant` or matrix naming a variant no Source makes | where it is written, as today | `` the variant `x`, which no Source declares `` | the declared names, now with sequences' | a declared name |

A sequence of one variant is allowed, as `variants: {a: 100%}` is. The two limits
keep a normalized form small and every position inside a `u64` with room; a pass of
four billion parts is one variant for any horizon a run can reach. Each malformed
case joins the malformed corpus, which proves B2 for this key; 65,536 entries make
a file too large for it, so a test writes that one.

The two rules between keys are reported at the Source's entry, as the rule that
`batch` needs `interarrival` already is: no value of one key alone fixes them, and
the corpus checks that every example has the shape of the value at its path, so an
example that is a whole Source belongs at the entry.

## 8. Normalized form and hashes

`sequence` is a parameter of a component, so it is in both the model hash and the
system hash (ADR-0020 §8). Its normalized form forgets spelling and keeps the order:

- adjacent entries of one variant merge into one run, so `[a, a, b]` and
  `[{variant: a, count: 2 parts}, b]` are the same model with the same hash;
- a run of one part is written as its bare name, a longer run as
  `{"count": "2 parts", "variant": "a"}` (keys sorted, count as `batch` writes it);
- the first and last entries are not merged across the end of the pass, and a list
  is not shortened to a shorter list it repeats: `[a, b, a, b]` keeps its own hash,
  as the length of a pass is part of what the user wrote.

A model without `sequence` has the same normalized form, so the same hashes and run
ids, as before (`with_optional` leaves the key out).

## 9. Trace and result: nothing new

- **No new message, record kind or field.** The variant travels on `Arrive` as
  before (ADR-0022 §7); the `VariantName` notes at start name the sequence's
  distinct variants once each, sorted by name, as for `variants`. The message format
  `taktsim-components/2` and the record format do not change.
- **The position in the sequence is not traced.** It follows from the model and the
  number of parts the Source has taken, both of which the trace and the model hold.
  Replay re-runs and compares bytes, so it checks the sequence like any behaviour.
- **No new result key.** Throughput per variant and the setup state share exist
  (ADR-0025); the number of setups is M18's.
- **A model without `sequence` keeps its golden traces byte for byte.** Its Source
  takes the path it takes today: the same streams, the same notes, the same bytes.
  No snapshot changes in M15c's pull request; it only adds new ones.
- **The format stays `"1.0"`.** An optional key is additive, as M6's keys were,
  and as ADR-0026's one-way doors put it for its own keys ("new optional keys are
  free"); a model with `sequence` is rejected
  by v0.1.0 as an unknown key, with its path.
- `schemas/model/1.0.json` regenerates in the same change as the types;
  `schemas/cli/describe.json` holds no component parameters and does not change.
  The schema leaves out the entry limit (`maxItems`, which the repository's schema
  checker does not support) and the two rules between keys, and the loader enforces
  all three, as it does for `priority_mix` with `priority`.

## 10. Acceptance B13 and the tests

B13, "a Source with a stated order of variants releases them in exactly that order,
repeating", is proven from the trace, by an oracle written in the test, not by the
Source's own counters:

| Test | Kind | What it proves |
| --- | --- | --- |
| `a_source_releases_its_sequence_exactly_and_repeating` | proptest over generated sequences: 1 to 6 names, 1 to 20 entries, counts 1 to 5, timed (constant and exponential) or on demand, with and without `when` routes on `variant` leaving the Source, with and without `priority_mix` | the variants of the Source's releases (each item's first `Arrive` from it, in trace order) equal the start of the expanded list repeated, and at least two full passes were released — B13 |
| `a_sequence_restarts_in_every_replication` | unit, seeds 1 to 3 | each replication's first release is the first entry |
| `changeovers_behind_a_sequence_equal_the_hand_count` | unit, constant times, the even 3-in-10 behind an on-demand Source | parts delivered, changeovers started and done, and the time in setup equal the numbers worked by hand in its doc comment |
| `the_order_not_the_shares_decides_the_changeovers` | unit, constant times, serial line with a FIFO buffer; the even 3-in-10, a campaign, one variant | the changeovers started equal the changes between neighbouring released parts, and their counts are pinned |
| `a_sequence_draws_nothing`, `a_planned_order_with_constant_times_runs_without_a_seed`, and the generator of `no_draw_claim_holds_on_generated_models` | unit, property | a sequence with constant times draws nothing and runs with `seeds: []`; the claim holds on generated models with sequences |
| `a_merged_run_loads_again` | unit | two runs of 60,000 parts merge into one that loads again to the same hash (§1, §8) |
| `a_sequence_of_more_than_65535_entries_is_rejected` | unit | the entry limit, with path, found, allowed and example |
| `sequence_spelling_changes_no_hash`, `sequence_order_changes_the_hash` | unit | §8 |
| `a_source_with_a_sequence_takes_no_variant_stream` | unit, beside `stream_purposes_are_pinned` | §4 |
| `conditions_see_the_names_of_a_sequence` | unit | `when` on a sequence's name loads and routes; one on an undeclared name is rejected |
| the malformed corpus, one case per row of §7; `schema_contract` | schema contract | B2 for `sequence`, and every documented example accepted |
| the runtime invariant of §5 | unit, `its_invariant_catches_what_it_says` | a cursor off its count is caught |
| a golden trace of a reference model with a sequence, `m15c_sequence` | `insta` | the bytes per engine version |
| every existing golden trace and pinned hash, unchanged | `insta`, `spec_example_keeps_its_pinned_hashes`, `m5_event_lines_are_unchanged` | a model without `sequence` keeps its bytes |

## 11. The Try it step

M15c's Try it step uses the Try it line with a changeover on `weld`
(`setup: {per_variant: 30s}`) and three Sources in turn: the even 3-in-10 sequence,
the campaign `[30 large, 70 small]`, and `variants: {large: 30%, small: 70%}`. The
user runs each with `--seed 1..20` and looks at `weld`'s setup column: the same
shares, three orders, three very different times in setup. The roadmap's version
also asks whether the difference is more than noise; that needs M15b's comparison
of two runs, which does not exist yet, so the step says so and M15b adds that part.

## Consequences

- `taktsim-components`: `Source` gains `sequence: Option<VariantSequence>`, a new
  `Decode` type for the list and its entries; `ComponentParams::decode` rejects it
  with `variants` and `batch`; `draws_random`, `build`, `next_attrs`, `start`, and
  `check_invariants` answer for it; `flow.rs`'s `add_names` and `too_many_variants`
  read the sequence's names and where it is written.
- `schemas/model/1.0.json` regenerates.
- The try-it page gains a step; M15c's roadmap status line and the ADR index are the
  lead session's (parallel track).
- No new dependency, no gate change, no change to `taktsim-core`, the trace format
  or the result format.

## Amendments, written with the acceptance

- **Spec §4, the Source row** (written in this change): its parameters read
  "variant mix, or a stated order of variants that repeats (`sequence`; amended by
  ADR-0034)", and its invariants add "with a sequence, the variants released follow
  it, from its first entry, repeating (amended by ADR-0034)".
- **ADR-0022 §10**, the Source's invariants (written in this change): with a
  sequence, the cursor lies inside the list and its position in the pass equals the
  parts taken modulo the length of a pass (§5).
- **ADR-0022 §8**, the `variant` stream row: never taken with `sequence`.
- **ADR-0024 §5**, what `Source::draws_random` answers: a `sequence` draws nothing.

## One-way doors

The cost below is after v0.2 ships.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| The key `sequence`, its entries (a name, or `{variant, count}` with `parts`), and that its names are the Source's variants | every model with a planned order | a format migration; adding entry keys or a key beside it is free | `schema_contract`, malformed corpus, `ci/check-schemas.sh` |
| Mutually exclusive with `variants` and `batch` | what models can say | none: relaxing either breaks no model | malformed corpus |
| Written out, not spread by a rule | what a model with an order means | none: a spreading key can come beside it | the K1 doc test |
| Starts at the first entry in every replication; nothing random; no `variant` stream | every result of a model with a sequence; common random numbers in M15b | every such result | `a_sequence_restarts_in_every_replication`, `a_source_with_a_sequence_takes_no_variant_stream`, `a_sequence_draws_nothing` |
| One entry per part, taken where `next_attrs` is called today, one part drawn ahead when routed on demand | released order, so every such result | every such result | `a_source_releases_its_sequence_exactly_and_repeating` |
| Normalized form: adjacent runs merged, bare name for one part, no merge across the end, no shortening | hashes and run ids of models with a sequence | every such hash and stored run | `sequence_spelling_changes_no_hash`, `sequence_order_changes_the_hash` |
| Limits: 65,535 entries, 4,294,967,295 parts in a pass | which models load | none to raise them | malformed corpus |
| Nothing new in the trace or the result | readers of both | adding later is a new `FORMAT` or result key, as for any field | existing golden traces unchanged |

## Spec and code disagreements

| # | What | Where | Recommendation | Blocks |
| --- | --- | --- | --- | --- |
| 1 | The Source row lists "variant mix" only | spec §4 | amended above | no |
| 2 | "Demand is either stochastic (Sources with arrival distributions) or an explicit order list" | spec §4, "Orders and demand" | no change: a sequence says which variant comes next, not when or how many, so demand stays stochastic or on demand | no |

## Questions for the owner

None. The key, its meaning, its errors and its hash are engineering decisions
(CLAUDE.md, "Roles"); the feature is in scope by the owner's placement of
2026-12-06, and no principle needs an exception.

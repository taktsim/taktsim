# ADR-0038: Comparing two runs: the what-if

- Status: accepted (2026-12-06, PR #112), by review; §6 amended by ADR-0039 (the default
  rows); §3, §10, §12 and §14 amended by PR #120 (one window per pair, found by its review);
  §5, §12 and the document's table amended by ADR-0047 (`per_value`, `internal.what_if` at
  101); §5 and §12 amended by ADR-0049 (the text view for people: the lines this ADR
  quotes are what `--details` prints; as text, the warnings only with `--format json`);
  version numbers after v0.2 amended by ADR-0050 (Calibrate is v0.4, Optimize v0.5,
  Plant v0.6; each was one lower when this was written; the sample output of §13 keeps
  the "(v0.4)" the text printed then, which ADR-0049 §6 removed)
- Date: 2026-12-06, revised the same day after the review of PR #112
- Blocks: M15b; used by M15c's Try it step (its "more than noise?"), M19 (the tutorial
  ends with a what-if)
- Amends: spec §5 (a `what-if` row; the `compare`, `run`, `validate` and `render` rows;
  the contract on new model versions), §6 (design comparisons); ADR-0020 §5 (an error's
  file can be an override; overrides in the load pipeline); ADR-0024 §9 (`model` in
  `taktsim-validation/1`); ADR-0013 (common random numbers in v0.2, not
  v0.5); ADR-0014 (Bonferroni over two designs in v0.2); ADR-0019 item 7 (a `what-if` row);
  ADR-0024 §3 (`--set` beside `--horizon`) and §10 (`repeatable` in `describe`); ADR-0025
  §4 (what the overlap of seed lists is for); ADR-0036 §8 (`against` gets no `run`)
- Spec: §2 principles 1 to 5, §5, §6 (output analysis: paired differences, common random
  numbers, Bonferroni, "no significant difference"), §11 (v0.2: B2, B3, B11, B12);
  ADR-0013, ADR-0014, ADR-0019, ADR-0020, ADR-0024, ADR-0025, ADR-0026, ADR-0027, ADR-0030,
  ADR-0033 (`per_replication`, `store.unknown_id`), ADR-0034 (a sequence draws nothing),
  ADR-0036 (accepted, PR #107: the comparison with data, its rule and its document)

## Why acceptance by review

Everything here is an engineering decision (CLAUDE.md, "Roles"): a command, a document,
an error vocabulary, a statistical rule within what spec §6 already prescribes. Three
points could look like the owner's, and are not:

1. **B11 is not reworded.** B11 fixes each difference's interval at 95 %. Here each
   difference states its 95 % interval, as every ± in taktsim does, and the correction for
   several values goes into the verdict only (§5). B11's text stands as written.
2. **The rule behind "higher", "lower" and "no significant difference"** is a public claim,
   as ADR-0036's "agrees" and "differs" was. But spec §6 already states it: "design
   comparisons use paired differences with common random numbers and correct for multiple
   comparisons (default: Bonferroni). When the interval of a difference contains zero, the
   result says 'no significant difference'". §5 follows that sentence and words the claim,
   with the scope the owner gave A2 in ADR-0027 question 1 (throughput and utilization on
   short steady-state runs, every KPI on long ones); it adds no claim of its own.
3. **An override that makes a new model version** (`--set`, §7) amends spec §5's contract
   that only `calibrate` and `optimize` make new versions. The contract is a spec detail;
   the principle behind it (5: "never silently rewrite a model; return new versions instead
   of overwriting") holds: an override is stated on the command line, never touches the
   file, and the new version gets its own hash, is kept in the run store and is returned
   by `validate`. `run --horizon` does the same since M7 (ADR-0024 §3), and the owner asked
   for "one change without a second model file" on 2026-12-06, with that precedent.

So the ADR has no question for the owner. The owner may reopen any part; the one-way
doors table says what reversing costs.

## Context

v0.1 runs a model; M15a (ADR-0036) checks a run against measured data. The next question
is "what if we change this?" (roadmap, M15b): two runs, and whether the second differs from
the first by more than noise. What exists:

- **Each replication's value** (ADR-0033 §4): every value of an experiment carries
  `per_replication.values`, one per counted run in seed order. ADR-0033 already says M15b
  uses that column for paired differences and for the share of replications that reach a
  value, and needs no other key.
- **Common random numbers** (ADR-0013): Philox keyed by (seed, stream key), the stream key
  a hash of the component id and a purpose. Two models run with the same seed draw the
  same numbers for every component whose id and purpose they share. A Source with a
  `sequence` takes no `variant` stream (ADR-0034), so a sequence and shares drawn at random
  share every other stream.
- **Intervals** (ADR-0014): Student t quantiles at any level, `ConfidenceLevel::bonferroni`,
  and the incomplete beta function behind them.
- **What A2 claims** (ADR-0027, owner's answer (a) and (d)): 95 % intervals cover the true
  value in 93 to 97 % of experiments for throughput and utilization on short steady-state
  runs, and for every KPI on long runs, the latter checked nightly. B11 inherits exactly
  that scope.
- **Warm-ups** (ADR-0026, ADR-0030): each experiment finds its own, on a pilot of ten runs
  from seeds s + 2^52. Two designs can cut different warm-ups; each side's values are over
  its own window (a paired difference is over one, §3 as amended by PR #120).
- **The comparison with data** (ADR-0036): `taktsim compare <ID> <OBSERVATIONS> --checks`,
  the document `taktsim-comparison/1` with `passed` as its reader's only test, verdicts
  `agrees`, `differs`, `not_judged`, Bonferroni at 5 % over the judged values. Its §8 left
  room in `against` for a second run.

What is open: where the second run goes (a form of `compare` or a command of its own),
the pairing rule, the verdict and several values at once, how a what-if states its one
change without a second model file, the target and the interval of its share, the
document, and the tests of B11 and B12.

**The question it must answer first.** The Try it page's step 10 (M15c) runs one line
three ways (`even.yaml`, a planned order; `shares.yaml`, the same shares drawn at random;
`campaign.yaml`) and asks whether the gap in `weld`'s setup share between `even` and
`shares` is more than noise. Today the reader judges that from two intervals. §13 shows
the answer with this ADR.

## 1. A command of its own: `taktsim what-if`

| | C1. A second run in `compare`: `compare <ID> --against <ID>` | C2. A command of its own: `what-if <BASE> [<OTHER>]` | C3. `compare <ID> <X>`, `<X>` read as a run id or a file |
| --- | --- | --- | --- |
| `describe` holds it as it is (one result schema, one list of exit codes, one example per command, arguments without conditions; ADR-0024 §10) | no: two forms, each with its own required arguments, schema and example | yes | no |
| The outcome's meaning | mixed: data can fail (exit 5, `passed`); a what-if has no pass, only an answer | one meaning | mixed |
| M15a's command, being built now | its required `<OBSERVATIONS>` becomes optional, and its exit 5 means two things | untouched | its argument's meaning changes |
| Never guesses (principle 2) | yes | yes | no: a file named like an id is read as one |
| One verb for "compare" | yes | no: two verbs | yes |

**C2.** A what-if is not a check: nothing passes or fails, the difference and its
accuracy are the answer. `describe` gives each command one result schema, one set of exit
codes and one example, and an agent reads a command's arguments without conditions
between them; C1 would need all three to change and would make exit 5 ambiguous. The
name is the roadmap's word and the tutorial's ("it ends with a what-if"), and sits beside
v0.5's `experiment`, which spec §5 describes as "design of experiments for what-if
questions" over many designs.

```text
taktsim what-if <BASE> [<OTHER>] [--metric <METRIC>]… [--target <TARGET>]… [--store <DIR>] [--format text|json]
```

`<BASE>` and `<OTHER>` are run or experiment ids (ADR-0033's value name `ID`). Every
difference is **other − base**: "higher" means the other run's value is higher. With
`<OTHER>`, the command compares (§3 to §6); with or without it, it reports each target's
share (§9), for each run given. `<OTHER>` is optional so that one experiment can answer
"do we reach the target?" without a second run; a what-if with neither `<OTHER>` nor a
`--target` asks nothing and is refused (§12).

Spec §5 gains a `what-if` row, and its `compare` row says that a run against another run
is `what-if` (amendment 1).

## 2. Where the logic lives

ADR-0024 §1: nothing but parsing arguments and rendering stays in the binary.

```rust
// taktsim-run, generic over Domain as compare and run are
pub struct WhatIfRequest<'a> { pub base: &'a StoredId, pub other: Option<&'a StoredId>,
                               pub metrics: &'a [MetricSelector], pub targets: &'a [Target] }
pub fn what_if<D: Domain>(registry: &Registry<D>, store: &Store, request: &WhatIfRequest<'_>)
                          -> Result<WhatIfResponse, Failure>;
pub struct WhatIfResponse { pub result: WhatIfDocument, pub text: String,
                            pub warnings: Vec<Diagnostic> }

// taktsim-stats, pure numbers
pub fn paired_difference(base: &[Option<f64>], other: &[Option<f64>]) -> Difference;
pub fn welch_difference(base: Side<'_>, other: Side<'_>) -> Difference;   // ADR-0036's Side
pub fn verdict(difference: &Difference, judged: u32, alpha: Probability) -> Verdict;
pub fn clopper_pearson(reached: u32, of: u32, level: ConfidenceLevel) -> ShareInterval;

// taktsim-model
pub struct Override { /* path and value text, parsed */ }
impl Loader<'_> { pub fn with_overrides(self, overrides: &[Override]) -> Self; }
pub fn changes(base: &Model, other: &Model) -> Vec<Change>;
```

`Registry` is needed for one thing: which rows are a metric's "target rows" when no
`--metric` is given (§6) follows each metric's `Kpi` variant (ADR-0025 §5), not its name,
so `taktsim-run` names no KPI (principle 7). `what_if` reads only the store: it runs
nothing and writes nothing. No new dependency: Clopper–Pearson uses the incomplete beta
function `taktsim-stats` already has for Student t (ADR-0014), with `libm` (ADR-0013).

## 3. Pairing by seed: common random numbers

Two runs with the same seed draw the same random numbers for every stream they share
(ADR-0013), so their values move together, and the difference of each pair varies far
less than either value. Pairing by seed turns that into a sharper interval; it is also
valid when the streams share nothing, since the pairs are still independent of each other
across seeds. It only loses its advantage.

| | P1. Pair only when the two seed lists are equal; otherwise Welch over all values | P2. Pair over the seeds both ran, at least two; the rest left out and listed; otherwise unpaired, over seeds only one side ran | P3. Pair when equal, Welch when disjoint, refuse an overlap |
| --- | --- | --- | --- |
| Valid in every case | no: with an overlap, Welch's two samples share seeds and are not independent | yes | yes |
| Two precision-stopped experiments (`--seed 1 --max-runs 100`, stopped at 12 and at 15) | Welch over 12 and 15 values, wrongly | paired over seeds 1 to 12; 13 to 15 left out and listed | refused, rerun with a list |
| Data used | all | the common seeds | all |
| Rules to learn | one | two | three, one an error |

**P2.** Let C be the counted seeds both results ran (ADR-0024 §5, `provenance.seeds`):

- **|C| ≥ 2: paired** over C. For each seed s in C and each value, the pair is the base's
  `per_replication` entry of s and the other's. A pair with `null` on either side (a lead
  time with no delivery) is dropped, and the value carries `partly_undefined` with the
  count, as ADR-0025 §5 does. Seeds outside C are left out and listed, per side
  (`pairing.left_out`), so nothing is dropped unsaid.
- **|C| < 2: could not pair.** Unpaired (Welch, §4), over the seeds only one side ran: a
  single common seed is left out of both sides and listed, so the two samples are
  independent. `pairing.paired` is false, with the reason `no_common_seeds` or
  `one_common_seed`, and the text says so: "could not pair: the runs have no seed in
  common; the interval is wider than a paired one. Run both with the same `--seed` list."
- **A side that draws nothing** (`seeds: []`, `no_random_draws`, ADR-0024 §5) has one
  exact value and nothing to pair: `paired: false`, reason `no_random_draws`, and §4's
  `one_side_exact` or `exact`.

**What is shared, and what is not.** Streams are keyed by a component's id and a purpose,
so a component in both models with the same id shares its streams, whatever its
parameters; a renamed component counts as changed: its streams are new, and the model
change shows it as one component only in the base and one only in the other (§8). The
document lists those components under `streams.not_shared`, and the text says: "`press`
(only in base) and `press2` (only in other) share no random numbers: a renamed component
counts as changed." A parameter change can also change how many numbers a component draws
per event (a lognormal against an exponential); the streams are still shared, the draws
after the change are not aligned, and the pairing stays valid with less gain.

Neither the run id nor the model is touched: pairing reads `provenance.seeds` and
`runs[].seed` of the two stored documents. A pilot's runs (ADR-0030) are not counted, so
they are not paired; their seeds are the same for two experiments with the same first
seed, so the two warm-ups are found on common random numbers too.

**One window per pair** (amended by PR #120, after its review). A paired difference of
two steady-state experiments is over **one window**, applied to both sides of every
paired seed. The window starts at the latest of three times:

- the base's warm-up cut;
- the other's warm-up cut;
- a tenth of the shorter of the two horizons.

The public function `paired_window_start` computes it, so that `what_if` and B11 use the
same rule. Terminating experiments, single runs and unpaired differences are unchanged.

*Why one window.* Common pilot seeds do not make the two warm-ups equal: in B11 the two
pilots cut differently in 35 to 49 % of experiments. Over each side's own window, a paired
difference is a difference of two windows, and the side that cut earlier keeps more
initialization bias.

*Why not just the later cut: the bias argument.* Over a window from w to T with the
arrivals shared, a design's throughput is (arrivals − ΔN)/(T − w), where ΔN is the change
in its WIP from w to T. The arrivals cancel in the paired difference, which leaves the
difference of the two designs' WIP at w and at T, over T − w:

- At T, the WIP difference has its steady mean ΔL. At w, its mean has relaxed toward ΔL
  as e^(−w/τ), where τ is the relaxation time.
- So the difference's bias is about ΔL·e^(−w/τ)/(T − w). The paired standard error comes
  from the same two WIP values, so it also shrinks like 1/(T − w).
- Their ratio does not depend on T, so a longer run does not help, and a later start
  does.

This holds when the arrivals are shared and the source never blocks, as in the analytical
cases. Then the arrivals cancel exactly, and only the two WIP values are left. When the
source blocks, or the two designs' arrivals differ, the throughput difference also holds
the difference of the counts that entered. Its standard error then shrinks like
1/√(T − w), faster than the bias, so a longer run does help there. The floor still
removes the bias; it is only less needed.
- At w = 0 the bias is ΔL/T. MSER-5 cuts 0 on about 60 % of the long runs' pilots
  (§14), because the transient lasts about one of its batches.

*The floor.* A tenth of a steady-state horizon is many relaxation times for any run long
enough to state a steady-state value. On the analytical cases τ is about a minute: the
floor is 5 min on the 50-min runs (e^(−5) ≈ 0.007 of the transient left) and 80 min on
the 800-min runs. The value 1/10 was fixed from this argument before the counts of the
candidates were seen (the procedure below).

- **What it assumes:** the transient dies out well within a tenth of the horizon.
- **When it does not** (a slow transient): give a fixed warm-up longer than a tenth of the
  horizon, which the rule honours because it takes the latest of the three times; or run
  a longer horizon. A model whose relaxation time is more than a tenth of its horizon is
  run too short for steady state anyway.
- **What it costs:** a paired difference drops up to a tenth of each run, even after a
  fixed warm-up the user gave, so its interval is wider. Dropping a tenth widens it by
  about 5 % when the standard error shrinks like 1/√(T − w), and by about 11 % when it
  shrinks like 1/(T − w). Each side's own value is not affected.
- **Two different horizons:** the floor is a tenth of the shorter one, and each side is
  folded to its own end. So the window starts at one time on both sides, but it does not
  end at one: a fold has no end before the trace's, and adding one is a change to the
  fold, not to `what-if`. Past the transient, both windows estimate the same steady-state
  means, so the difference stays unbiased; the pairing only gains less. Comparing two
  horizons is better done by giving both runs the same one.

*How the rule was chosen* (PR #120). The floor itself was an idea that came from
diagnosing the fixed long block (40,000,000) under the earlier rule, the later cut alone:
mm3's 562 pairs with zero cuts. What was fixed before its counts were seen was the
choice between the candidates, the value 1/10, and the new estimate seeds:
- Two candidates:
  - (a) the later cut and the MSER-5 cut of the paired WIP-difference series of the two
    pilots, where the residual transient lives, with no constant;
  - (b) the later cut and a tenth of the horizon.
- They were compared on estimate blocks only: the three short ones (§14) and a new long
  one, seeds 34,000,000 + 10·i + 1 to + 10.
- (a) would be chosen if every block met B11's limits, else (b) under the same test.
- The fixed CI blocks then ran once with the chosen rule.

(a) missed on the long block, 208 wrong calls of 3,000 against a limit of 185: MSER-5
cuts 0 on the difference series too, on 58 to 66 % of the long pairs. (b) met every limit
(§14 gives every count).

*How it is applied:*
- Each side whose own warm-up ends before the window has its paired runs folded again
  from their stored traces, from the window's start, as `run` folds a run (ADR-0026 §4).
  That can be one side or both. Nothing is run, and nothing is written.
- Each side's own `value`, `accuracy` and `values` stay as stored, over its own window.
  Only `difference` is over the pair's window.
- `pairing.window` says which window was used (§10): `from`, the two cuts
  (`base_warm_up`, `other_warm_up`), `floor`, and `refolded`, the sides folded again.
  When a side was folded again, the text says it in one line: "differences over one
  window from 80min, the later warm-up (base 0s, other 0s), and no earlier than a tenth
  of the horizon (80min): both sides' paired runs were folded again from their traces;
  each side's value is over its own window".
- A side that has to be folded again but keeps no trace (`--no-traces`, which only a
  fixed warm-up allows) cannot be. `pairing.window.not_applied` is `traces_not_kept`,
  every value is judged at a nominal level, and a warning (§12) gives the fix, a warm-up
  of at least the window's start on both runs. The reason names the case:
  - `windows_differ` when the two warm-ups differ: each difference is over the two sides'
    own windows (claim reason and warning `what_if.windows_differ`);
  - `floor_not_applied` when they are equal: the two sides are one window, but it starts
    before a tenth of the horizon and may still hold the transient (claim reason and
    warning `what_if.floor_not_applied`).
- Unpaired differences (Welch) keep each side's own window. Their two samples are
  independent, and each mean is that side's own estimate of its steady state.
- A refold reads traces, so it can meet what reading a trace meets: `store.read`
  (exit 7) and `run.kpi_*` (exit 2, §12).

Folding again rather than refusing keeps what-if a read over two stored results: two
experiments run with their own warm-up rule stay comparable without a rerun. It costs one
fold per paired run of the sides folded again, which is less than running them.

## 4. The difference and its interval

For each value compared (§6), with x the base's values and y the other's:

| Case | Difference | Standard error | Degrees of freedom | `method` |
| --- | --- | --- | --- | --- |
| paired, n pairs ≥ 2 | d̄, the mean of dᵢ = yᵢ − xᵢ | s_d / √n | n − 1 | `paired` |
| unpaired, each side 2 or more | ȳ − x̄ | √(s_x²/n_x + s_y²/n_y) | Welch–Satterthwaite, rounded down | `welch` |
| one side exact (draws nothing), the other 2 or more | ȳ − x (or y − x̄) | s/√n of the replicated side | n − 1 | `one_side_exact` |
| both exact | y − x, exact for the two models | none | | `exact` |

Rounding Welch's degrees of freedom down widens the interval, since `StudentT` takes whole
numbers (ADR-0014), as ADR-0036 §7 does.

**A paired difference is over the paired seeds only.** Each side's `value` is its stored
mean over all its counted seeds, while d̄ is over the pairs: seeds both ran, with pairs
that have `null` on either side dropped (§3). When seeds were left out or pairs dropped,
`difference.value` can then differ from `other.value − base.value` as the document shows
them. The text says so beside the difference ("over 12 paired seeds; the means above are
over 12 and 15"), and `difference.values` lets a reader recompute d̄.

**The stated accuracy is the 95 % interval**, d̄ ± t(df, 0.975) × standard error, under
`difference.accuracy`, as every value in a result states its 95 % interval (ADR-0024 §4,
ADR-0025 §4: "the level is 95 %, with no flag"). This is the interval B11 tests (§14).
`level` is written beside it, so a reader never assumes it.

**No interval** (`difference.accuracy` of kind `none`, with a reason), and then the value
is not judged (§5):

| Reason | When |
| --- | --- |
| `no_variation_observed` | every pair's difference is 0 (paired), or every value on both sides is the same number (unpaired): a state that never occurs in either run, or a model against itself. The difference is 0, stated without an interval, as ADR-0025 §6 states an unvarying value |
| `no_spread` | every pair differs by the same number other than 0, or a standard error of 0 otherwise. A zero-width interval would read as certainty (ADR-0025 §6), so none is given |
| `too_few_pairs` | paired, fewer than two pairs defined on both sides |
| `single_replication` | unpaired, a side with one value (one run with a seed): its spread is unknown, and the two designs need not share it |
| `undefined_in_run` | the row is defined in no run of one side |
| `no_random_draws` | both sides exact (`method: exact`); the difference is exact for the two models |

Accuracy notes of a side's value (`censored`, `stopping: sequential`, `partly_undefined`)
are carried into the difference's accuracy, as ADR-0036 §6 carries them into a gap.

## 5. The verdict, and several values at once

Spec §6 asks for paired differences, a correction for multiple comparisons (Bonferroni by
default) and "no significant difference" when the interval contains zero. B11 asks that
"the 95 % interval of the difference between two designs" cover the true difference in 93
to 97 % of experiments. A what-if usually reports more than one value, so the two meet:

| | V1. Verdict from each value's 95 % interval, no correction | V2. One interval per value, at 1 − 5 %/k, for both the statement and the verdict (ADR-0036's way) | V3. The 95 % interval as each value's accuracy; the verdict from the interval at 1 − 5 %/k | V4. Exactly one value per what-if |
| --- | --- | --- | --- | --- |
| Spec §6's correction | no: with 20 values, one is "higher" by chance in two what-ifs of three | yes | yes | not needed |
| B11 as written | yes | only at k = 1; B11 reworded (the owner's) | yes | yes |
| Every ± in taktsim is a 95 % interval | yes | no | yes | yes |
| One interval to read | yes | yes | two when k > 1 (the same at k = 1) | yes |
| An overview of everything that changed | yes, ranking noise | yes | yes | no |

**V3.** Each value states its difference with a 95 % interval, the accuracy of a number;
the verdict is a decision about all the values asked at once, and uses the interval at
level 1 − α/k, Bonferroni with α = 5 % and k the number of values judged (those with an
interval, §4). With one value asked (`--metric`, §6), k = 1 and the two intervals are the
same, so the usual what-if reads one interval. Spec §6's sentence holds for the interval
the verdict uses.

The verdict half-width is h = t(df, 1 − α/2k) × standard error:

- **`higher`** when d̄ − h > 0: the other run's value is higher, beyond what chance explains
  for k values at once;
- **`lower`** when d̄ + h < 0;
- **`no_significant_difference`** otherwise. This is not "the same": the document gives the
  verdict interval's bounds, and the text says how large a difference could hide: "no
  significant difference: the true difference lies between −0.8 and +1.6 items/h (99.4 %,
  8 values at once)";
- **`not_judged`**, with §4's reason, when the difference has no interval;
- a value with `no_variation_observed` gets `no_significant_difference` without an
  interval and is not counted in k; a value with `method: exact` gets `higher` or `lower`
  when the exact difference is not 0, `no_significant_difference` when it is, and is not
  counted in k.

**What is claimed** (`error_rate` in the document), worded exactly:

> Over the values judged in this what-if that the claim covers, the chance that any of them
> is called **higher** when it is not truly higher, or **lower** when it is not truly lower,
> is at most 5 %. The claim covers every value of a terminating experiment, and throughput
> and utilization of a steady-state one; for every other value of a steady-state
> experiment the level is nominal.

**Why it holds.** Any wrong call (higher or lower when the true difference δ is not in
that direction) means the verdict interval misses δ, which it does with probability at
most α/k per value; Bonferroni bounds the sum over the k values by α, whatever their
dependence. That covers a difference claimed where there is none and a difference claimed
in the wrong direction; it says nothing of a real difference missed (see "What is not
claimed"). It is exact for normal differences, approximate for skewed ones, as t intervals
over a few values are (ADR-0027 §6); under sequential stopping the level is nominal
(ADR-0025 §7), and the document says so.

**Why the claim has a scope.** It may not claim more for a difference than taktsim claims
for one interval, and the owner's answer to ADR-0027 question 1 claims A2's 93 to 97 % for
throughput and utilization on short steady-state runs and for every KPI on long ones. On
short steady-state runs single 95 % intervals of WIP and lead time cover about 94.2 % and
93.1 % (ADR-0030 §7, with the pilot's warm-up), and the verdict reads t quantiles further
out in the tail, where skew matters more. taktsim cannot tell from a run whether a
steady-state run is long enough for its line (ADR-0027 measured 800 min, about 800
relaxation times, on its cases), so every value of a steady-state experiment other than
throughput and utilization is marked `claim: nominal`, with the reason and the fix (a
longer horizon, as ADR-0027's answer (d) says). They are still judged and still count in k,
so the correction stays at least as strict for the covered ones. For a terminating
experiment the claim is no wider than what each of its intervals already states (ADR-0024
§4, ADR-0025): ADR-0027 question 1 was about steady state, and short skewed runs, its §6's
second cause, can still lower a terminating interval's coverage; the evidence for the
claim there is the familywise test of §14 on `mm1.yaml` at 600 s. Throughput and utilization are, in the result,
the rows of the `Kpi` variants `Deliveries` and `InProgress` (ADR-0025 §2), so the rule
names no KPI (principle 7); M7's counters are not KPIs, and in a steady-state experiment
they are nominal too. Widening the scope is a new claim,
and would go to the owner as ADR-0027 question 1 did.

`error_rate.assumes` states the assumptions in words: the replications are independent
across seeds (ADR-0013), each side's values are what its document counted, each value's
difference is near normal, and, when a steady-state value is judged, "WIP, lead time and
other values of a steady-state experiment are judged at a nominal level: their intervals
cover 95 % on long runs (ADR-0027), less on short ones".

**k depends on the data, a little.** Values with `no_variation_observed` or an exact
difference leave k (§4): they get no higher or lower call from an interval, so they cannot
add a wrong one. A row that cannot vary (a state the model never enters) is harmless. A
row that could vary but did not in these replications (a rare state) makes k smaller by
one, so the other values are judged slightly less strictly than if it had been counted;
the bound then holds given which rows varied, and the text names such rows ("not judged:
`state_shares(weld)` blocked, the same in every run"), so a reader can see it.

**What is not claimed.** `no_significant_difference` does not show that the two designs
are the same: with few seeds a real difference hides inside a wide interval. The verdict
interval says how wide. And the 5 % holds for one what-if: **one comparison at a time,
and the result says so** (roadmap). An agent that runs twenty what-ifs and keeps the best
has twenty chances; comparing many designs at once, with the correction that needs, is
`experiment`'s in v0.5. The document says it in `error_rate.scope` (`one_comparison`) and
the text in its last line (*amended by ADR-0049 §1 and §6:* the text names no version.
The plain view says it in a note on how sure its numbers are: "The ± is 95 % sure, for
this one comparison of two runs.", or, with several values judged, that each verdict is
stricter "so that all hold together 95 % sure, for this one comparison of two runs";
`--details` keeps "One comparison of two runs, k values judged". Nothing is said when the
models draw no random numbers, whose differences are exact, or when no value was
judged.)

**An example**, illustrative: buffer of 5 against 40 on the Try it line, 20 paired seeds,
throughput differences with s_d = 1.79 items/h, so a standard error of 0.40 items/h.

| d̄ | 95 % interval (t = 2.093) | k = 1 (`--metric throughput(sink)`) | k = 8 (t = 3.074, ± 1.23) |
| --- | --- | --- | --- |
| +1.5 items/h | +1.5 ± 0.84 | higher | higher |
| +1.1 items/h | +1.1 ± 0.84 | higher | no significant difference |

The second row is the price of asking eight questions at once: its 95 % interval leaves
out zero, and the verdict, which answers for all eight together, does not. The text shows
both, and asking the one question (`--metric`) is the fix it names.

## 6. Which values: all at once, or the one asked

| | Every row of both results | Every target row (ADR-0025 §5) present in both | Only the values `--metric` names, required |
| --- | --- | --- | --- |
| A first look without knowing what to ask | yes | yes | no |
| k on the Try it line (counted from its rows) | about 30, counters and every lead-time quantile included | about 23, and about 15 once rows that never vary (a state that never occurs) drop out | 1 |
| States the question before the answer (spec §6: no ranking noise) | no | the correction does | yes |

**The target rows by default, `--metric` to narrow.** Without `--metric`, the what-if judges
every target row present in both results, which ADR-0025 §5 already defines from each
metric's `Kpi`: the total row of `throughput`, `wip()` and each `wip(<id>)`, `held(<id>)`,
`utilization(<id>)`, the mean row of `lead_time`, every row of `state_shares` (and of
`outcome_shares`, ADR-0035; *amended by ADR-0039 §6:* and the `oee` row of each `oee(<id>)`
and each `setup_share(<id>)`). Rows that do not vary drop out of k (§4). The text's last
line names the cost: "15 values judged at once; ask about one with --metric for a sharper
verdict." (*Amended by ADR-0049 §1:* the plain view says it in its notes, "Each ± is
95 % sure on its own. With several values judged at once, each verdict, and each range,
is stricter, so that all hold together 95 % sure, for this one comparison of two runs: ask
about one with --metric for a sharper verdict."; the count k is in `--details`, which
keeps the line quoted here, since the plain view says two values that read the same in
the same words once and its own counts are of what it lists.) Target rows of only one
result (a component only in one model) are listed in
`not_compared` with the reason `only_in_base` or `only_in_other`.

**`--metric <METRIC>`**, repeatable, names the values to judge, and only those:

```text
<METRIC> = <metric name> | <metric name> "[" <label> "=" <value> ("," <label> "=" <value>)* "]"
```

- `<metric name>` is a result's `metrics[].name` exactly (ADR-0024 §3; for a KPI the
  canonical text of its observable, ADR-0025 §2), such as `throughput(sink)`,
  `delivered(sink)`, `state_shares(weld)`. M7's counters (`delivered`, `created`) can be
  named; they are not target rows, so the default leaves them out.
- Without brackets: the metric's target rows (as above); for a metric with none (M7's
  counters) its one row.
- With brackets: the rows whose `labels` hold every pair given: `state_shares(weld)[state=setup]`,
  `lead_time(sink)[statistic=p90]`, `throughput(sink)[variant=large]`. Labels and values
  are names (component ids, state names, variants, statistics), which hold no `[`, `]`,
  `,` or `=`.
- A selector that matches no row of a result is an error naming the side
  (`what_if.unknown_metric`, with the metric names or label values that exist and a
  "did you mean"); a row whose values are booleans (ADR-0024 §3 allows them; no KPI has
  them yet) is `what_if.not_numeric`. The same row named twice counts once.

## 7. One change without a second model file: `--set`

The owner, 2026-12-06: "`run --horizon` already gives a new version of the model, with its
own hash. The ADR decides how a what-if states its one change."

| | W1. A second model file only | W2. `--set <PATH>=<VALUE>` on the commands that read a model | W3. Named variants inside the model (`scenarios:`) and `run --scenario` | W4. An overlay file, merged over the model |
| --- | --- | --- | --- | --- |
| A change without a second file (the owner's ask) | no | yes | yes | no |
| The new version has its own hash, as with `--horizon` | yes | yes | yes | yes |
| The change is in a file under version control (principle 1) | yes | in the script or tutorial that runs it; `validate` returns the new version as a file (below) | yes | yes |
| Scope | none | a flag | v0.6's "named scenarios" (spec §11), the owner's to move | a second file and a merge format |
| Checked as a model is (principle 2) | yes | yes: applied before decoding, so every rule applies | yes | yes |

**W2, with W1 still working.** A second file stays the way for a change that is not a
value: a component added, a flow rerouted. `--set` is for the one value a what-if usually
changes, and both ways give the same model, so the same run id (below).

```sh
taktsim run line.yaml --seed 1..20 --set "components.buffer.capacity=40 parts"
taktsim run line.yaml --seed 1..20 --set "components.weld.cycle_time={dist: normal, mean: 40s, sd: 5s}"
```

**Form.** `--set <PATH>=<VALUE>`, repeatable, on `validate`, `render` and `run`, every
command that reads a model file.

- `<PATH>`, up to the first `=`: segments separated by `.`. The first is `model`,
  `experiment` or `components`; after `components` comes a component's **id**, then its
  keys, and nested keys below them (`components.weld.cycle_time.mean`). A key that is not
  an identifier is written as ADR-0020 §5 writes it, in brackets and quotes
  (`experiment.precision["throughput(sink)"]`). A component is named by its id, not by
  its place (`components[3]`), because a what-if names the thing it changes, and places
  shift between versions.
- `<VALUE>`, after the first `=`: one YAML node in flow style, read by the model's own
  YAML subset (ADR-0020 §3): a scalar (`40 parts`, `8h`, `"2026-03-02T06:00:00+01:00"`),
  a flow mapping (`{dist: exponential, mean: 12.5s}`) or a flow sequence.
- `format`, `include`, `flow`, `control` and `observe` cannot be set: they are the shape of
  the model, for which a second file is clearer. Nor can a component's `id` or `type`: a
  new id breaks every edge that names it, and a new type leaves parameters of the old one
  that no override can remove. A path to any of these is `set.not_settable`, with the fix
  to edit the file.
- A key in brackets under `experiment.precision` or another key written in the expression
  language is compared in its canonical text (ADR-0015 §5): `["throughput( sink )"]`
  matches a file's `throughput(sink):`, and a new key is written canonically, as the
  normalized form writes it anyway (ADR-0020 §7).

**How it applies.** The loader reads the model file first and its includes after it, each
decoded as a fragment of its own (ADR-0020 §9); there is no merged tree. So overrides apply
to **each file's parsed tree, before that file is decoded**:

- `model.*` and `experiment.*` apply to the model file's tree, the only file that holds
  those sections.
- `components.<id>.*` applies to the tree of the file whose `components` list has the
  entry with that id, read from each entry's `id` scalar as written and matched ignoring
  case, as `model.duplicate_id` compares ids (ADR-0020 §6), so an override never finds a
  different component than the loader would call a duplicate. The model file is
  searched first, then each include as it is read; a component in an include is changed
  before that include is decoded, so its errors and its include hash (ADR-0020 §9, the
  hash of the file's bytes, unchanged by an override) stay as they are, while both model
  hashes, over the resolved content, change.
- An id written twice (ignoring case, ADR-0020 §6) is already `model.duplicate_id`, and
  the load fails. Within one file the override applies to neither entry and is
  `set.ambiguous_component`. Between the model file and an include, the model file's entry
  has already been changed and decoded when the include is read, so the load fails with
  both errors, `model.duplicate_id` and `set.ambiguous_component`; nothing runs either way,
  and the model's own error is never hidden behind a guess. An id in no file is
  `set.unknown_component`, reported once every file has been read, listing the ids.
- Within a tree, the node at the path is replaced, or added when only its last key is
  absent and its parent is a mapping. An absent key on the way is not created:
  `set.no_such_key`, listing the keys there, with the fix to set the whole mapping
  (`experiment.warm_up={detect: mser5}` rather than `experiment.warm_up.detect=mser5`
  when `warm_up` is absent). A path through a value that is not a mapping (`.mean` on a
  constant `42s`) is `set.not_a_mapping`.
- **Removing a key is out of scope.** `=null` sets the value null, which the decoder then
  judges as it would in a file (most keys refuse it); a change that removes a parameter is
  a second file. An `--unset` can come later and breaks nothing.

Then each file is decoded and checked as any model, so a value that is not valid there is
the usual `model.*` error at the usual model path (`components[2].capacity`), with `file`
set to the flag (`--set[0]`), line 1 and `column` inside its value, as an included file's
errors name that file (ADR-0020 §5, amendment 10). Overrides apply in the order given. Two
overrides of one path, or of a path and a key below it, are `set.overlap`.

**`--horizon` stays as it is.** It keeps its own path: clap's `DURATION` at `--horizon`,
then `Model::with_horizon` after decoding (ADR-0024 §3), which stays public, with its errors
at `experiment.horizon` unchanged. `--horizon 10h` and `--set experiment.horizon=10h` give
one model and one run id, which a test checks, and both at once are `set.overlap`. A test
pins that existing run ids, with and without `--horizon`, do not change.

**What it yields.** A new version of the model: normalized, hashed (both hashes, ADR-0020
§8), and run, exactly as if the file had been edited the same way. So
`--set "components.buffer.capacity=40 parts"` and a file with `capacity: 40 parts` have one
model hash and one run id, and the second reuses the first's run. The run store keeps the
version as the run's `model.json` (ADR-0024 §8), the input file is never written, and the
result's `provenance.model_hash` is the new version's. The result document holds no list
of overrides: two spellings of one change give one model and one run id, so a list would
make one stored result depend on how it was first asked. What changed is read by
comparing the two stored models (§8).

**Returning the new version** (principle 5). `validate <model> --set …` adds `model`,
the new version's normalized form, to its report (`taktsim-validation/1`, an open record:
a new optional key, present exactly when `--set` was given). The normalized form is
itself a valid model with the same hash (ADR-0020 §7), so an agent that wants to keep the
what-if under version control saves it as a file: `taktsim validate line.yaml --set …
--format json`, then writes `model` to `bigger-buffer.json`.

**Spec §5's contract** ("only `calibrate` and `optimize` produce new model versions, and
they write them as new files rather than overwriting the input") is amended: `run` with
`--horizon` or `--set` runs a new version of its model, which the run store keeps beside
its run and `validate --set` returns; no command overwrites an input (amendment 2).

## 8. What changed between the two runs

A what-if states its change in the result, whichever way the second model came: a second
file, `--set`, or anything else. `changes` lists every difference between the two stored
models (`model.json` of each side's first counted run, ADR-0024 §8) and between the two
provenances:

- Model differences, on the normalized forms (ADR-0020 §7), in §7's path form, so an agent
  can repeat a change with `--set`: `{path: "components.buffer.capacity", base: "5 parts",
  other: "40 parts"}`. Components are matched by id: a component only in one model is one
  change, `{path: "components.press2", only_in: "other", other: {…}}`. Within a component
  and within `model` and `experiment`, mappings are compared key by key; a list (a
  sequence, a flow) is compared whole. If the shared components appear in another order,
  `{path: "components", what: "order", base: [ids], other: [ids]}`, since order is part of
  the model (ADR-0020 §7). Every top-level section of the normalized form is compared:
  `format`, `model`, `experiment` and `components` as above; `flow`, `control` and
  `observe` whole (each a list, or absent). `include` is not there: it is resolved and
  left out of the normalized form, so moving entries between files is no change, as it is
  no change to either hash (ADR-0020 §9). A section in one model only is a change with
  `only_in`.
- Provenance differences: `engine`, `engine_version`, `package`, `package_version` and
  the record and message formats (ADR-0024 §6), as `{path: "provenance.package_version",
  base, other}`. A difference in the code that ran is a change too.
- Seeds are not a change: they are the pairing (§3).

Order: model paths in byte order, then provenance. The text prints one line per change,
and the count: "1 change: components.buffer.capacity 5 parts → 40 parts". With more than
one: "3 changes; the differences below may come from any of them". With none: "no change:
the two runs are of one model", which is the case B11's "a model against itself" tests.
Nothing is refused: a what-if of two changes at once is still a question someone can ask.

`streams.not_shared` (§3) lists the ids of components only in one model, sorted.

## 9. A target: the share of replications that reach a value

The owner, 2026-12-06: "the share of replications in which a metric reaches a stated
value, with its own accuracy statement. 'Do we reach the target in a shift?' asks for a
share of shifts, not a mean." B12: "states its accuracy; on a case whose true share is
known, its 95 % interval contains the true share in at least 93 % of 1,000 seeded
experiments".

**Where it is asked.**

| | T1. A key in the model, `experiment.targets` | T2. A flag of `run` | T3. A flag of `what-if`, for one run or two |
| --- | --- | --- | --- |
| A new target needs another run | yes: the model hash covers it, so the run id changes (the reason ADR-0025 §2 lists every KPI, declared or not) | no | no |
| The result is the same document stored and printed (ADR-0024 §3) | yes | no: the share is not in the stored result | yes: its own document |
| Shown for both runs of a what-if | if both models declare it | no | yes |
| Next to the model under version control | yes | no | in the script that asks it |

**T3.** A target is a question asked of runs already made: the values are in
`per_replication`. `--target <TARGET>`, repeatable:

```text
<TARGET> = <METRIC> (">=" | "<=") <quantity>
```

- `<METRIC>` is §6's selector and must select exactly one row in each run given; one that
  selects several (`state_shares(weld)`) is `what_if.target_rows`, listing them, with the
  example `state_shares(weld)[state=down] <= 10%`. (*Slip, 2026-12-21, PR #189:* that fixed
  example named a component the model may not have; the example is the target asked of
  the first row the selector selects, `state_shares(weld)[resource=weld,state=idle] <= 10%`
  for this one, issue #181 finding 36.)
- `>=` means "at least", `<=` "at most". `>`, `<` and `==` are refused with the fix: a
  count is whole, so "more than 449" is `>= 450 parts`.
- `<quantity>` is in the dimension of the row's unit, as ADR-0036 §3's absolute thresholds
  are: a count for `items` (`450 parts`; a fraction allowed for a time-weighted WIP,
  `30.5 parts`), a rate for `items/s` (`56.25 parts/h`), a share for `share` (`10%`), a
  duration for `s` (`4min`). Another dimension is `what_if.target_unit`. It is converted
  once to the row's base unit, exactly as a model's quantity is (ADR-0012), and compared
  with each replication's value; a value equal to it reaches it. Targets on counts are
  exact (`delivered(sink) >= 450 parts`: each value is a whole number); on rates and
  shares the comparison is of two binary numbers, and the docs say so.
- Examples: `delivered(sink) >= 450 parts` ("450 parts a shift"), `lead_time(sink)[statistic=p90] <= 4min`,
  `state_shares(weld)[state=down] <= 10%`.

**The share** is m/n: n the replications in which the row is defined, m those that reach
the value. Replications where the row is undefined (a lead time with no delivery) are
left out and counted (`undefined`), so the share is conditional on the row being defined,
as a mean is (ADR-0025 §5, `partly_undefined`), and the text says it.

**Its interval.**

| | Wald, p̂ ± z√(p̂(1−p̂)/n) | Wilson score | Clopper–Pearson ("exact") | Jeffreys |
| --- | --- | --- | --- | --- |
| Lowest coverage of a 95 % interval over all true shares, n = 10 | far below: 0 % at a share near 0 or 1 | about 84 % (83.5 %) | 96.1 % | below 95 % at some shares |
| Same, n = 20 | far below | about 84 % (83.7 %) | 95.8 % | below 95 % at some shares |
| Width at 17 of 20 | 0.69 to 1.01, past 1 | 0.64 to 0.95 | 0.62 to 0.97 | about Wilson's |
| Computed from | a formula | a formula | beta quantiles: the incomplete beta function `taktsim-stats` has | beta quantiles |
| A claim that holds for every true share (B12: "at least") | no | no | yes | no |

The coverage figures are exact binomial sums over every outcome, computed for this ADR;
the last row is the reason (Brown, Cai and DasGupta 2001 measure the same pattern).

**Clopper–Pearson.** For m of n at level 1 − α: the lower bound is the α/2 quantile of
Beta(m, n − m + 1), 0 when m = 0; the upper is the 1 − α/2 quantile of Beta(m + 1, n − m),
1 when m = n. It is conservative: its coverage is at least 95 % for every true share and
every n, so the claim "at least 95 %" holds without an assumption on the share, and
B12's "at least 93 %" has margin. The price is width: at 17 of 20, 62 % to 97 % against
Wilson's 64 % to 95 %. The quantiles are found by bisection on the regularized incomplete
beta function until the bracket stops shrinking in f64, a fixed rule with `libm`'s
functions only, so every target computes the same bounds (principle 3). Level 95 %, fixed,
as every interval a result states.

**No interval:** a model that draws nothing has one exact value, so the share is 0 or 1,
exact, with accuracy `none`, `no_random_draws`. A row defined in no replication has no
share (`undefined_in_run`). One run with a seed gets the interval of 1 of 1 or 0 of 1
(2.5 % to 100 %, or 0 % to 97.5 %), which is true and says how little one run shows.
Under sequential stopping the level is nominal, stated as on any value.

**Not judged in M15b: the difference of two shares.** With `<OTHER>`, each run's share is
reported with its own interval. Whether the other run reaches the target more often than
the base is a paired comparison of two proportions (McNemar's test over the seeds where
the two disagree), which no criterion asks for yet; the metric's own difference (§5)
already says which run is higher. The text says that the two shares are not compared;
adding a verdict later breaks no reader. Targets are not counted in k (§5): a share is a
statement with its accuracy, not a verdict.

## 10. The document: `taktsim-what-if/1`

| | F1. Extend `taktsim-comparison/1` with `against.run` (ADR-0036 §8 left room) | F2. A format of its own |
| --- | --- | --- |
| `passed`, the comparison's only field a reader decides on | must be set for a what-if, which has no pass | absent: nothing passes |
| Verdict words | `agrees`, `differs` and `higher`, `lower` in one field: a reader of M15a's document misreads a what-if | one vocabulary |
| `describe`'s one result schema per command (§1) | a union | one schema |

**F2.** ADR-0036's room in `against` is not used; its §8 says so (amendment 9). Same rules
as every taktsim document: an open record (readers ignore unknown keys; a new optional key
is not a new format), keys sorted, numbers shortest round-trip, no time of day, host or
path, so the same two stored results and the same flags give the same bytes on every
platform.

```json
{
  "base": {"complete": true, "id": "exp-3b…", "provenance": {"…": "copied whole"},
           "replications": 20, "stop_reason": "seeds_finished"},
  "changes": [{"base": "5 parts", "other": "40 parts", "path": "components.buffer.capacity"}],
  "counts": {"higher": 1, "lower": 0, "no_significant_difference": 0, "not_judged": 0},
  "error_rate": {"assumes": ["replications are independent across seeds",
                             "each value's difference is near normal"],
                 "correction": "bonferroni", "covered": 1, "judged": 1, "nominal": 0,
                 "per_value": 0.05, "scope": "one_comparison", "stated": 0.05},
  "format": "taktsim-what-if/1",
  "not_compared": [],
  "other": {"complete": true, "id": "exp-9c…", "provenance": {"…": "copied whole"},
            "replications": 20, "stop_reason": "seeds_finished"},
  "pairing": {"left_out": {"base": [], "other": []}, "paired": true, "seeds": [1, 2, "…", 20]},
  "streams": {"not_shared": []},
  "taktsim_version": "0.2.0",
  "targets": [
    {"base": {"accuracy": [{"interval": {"level": 0.95, "lower": 0.1189, "upper": 0.5428},
                            "kind": "binomial", "method": "clopper_pearson"}],
              "of": 20, "reached": 6, "undefined": 0, "value": 0.3},
     "labels": {}, "metric": "delivered(sink)", "operator": "at_least",
     "other": {"…": "the same, for the other run"},
     "target": "delivered(sink) >= 450 parts", "unit": "items", "value": 450}
  ],
  "values": [
    {"base": {"accuracy": [{"interval": {"…": "…"}, "kind": "sampling"}], "value": 0.015167,
              "values": [0.015, "…"]},
     "claim": "covered",
     "difference": {"accuracy": [{"interval": {"half_width": 0.000234, "level": 0.95,
                                               "mean": 0.000417, "replications": 20,
                                               "std_dev": 0.0005}, "kind": "paired"}],
                    "value": 0.000417, "values": [0.0003, "…"]},
     "labels": {}, "metric": "throughput(sink)",
     "other": {"accuracy": ["…"], "value": 0.015583, "values": [0.0153, "…"]},
     "over": {"base": {"from": "0s", "to": "8h"}, "other": {"from": "0s", "to": "8h"}},
     "unit": "items/s",
     "verdict": "higher",
     "verdict_interval": {"degrees_of_freedom": 19, "half_width": 0.000234,
                          "level": 0.95, "lower": 0.000183, "upper": 0.000651}}
  ]
}
```

Every number above is illustrative.

| Field | Rule |
| --- | --- |
| `format` | `taktsim-what-if/1`. A new major number only for a breaking change. |
| `base`, `other` | The id as given, its document's `complete` and `stop_reason`, the counted replications, and the stored result's `provenance` copied whole (§11). `other` is absent without `<OTHER>`. A document with `complete: false` is compared over its counted runs, as ADR-0036 §6 does, and says so here. |
| `changes` | §8. Absent without `<OTHER>`. |
| `pairing` | `paired`; `seeds`, the seeds paired, in order; `left_out` per side (§3); `reason` when not paired. `window` (amended by PR #120), when the pairing is paired and both sides are steady state: `from`, `base_warm_up`, `other_warm_up`, `floor` (a tenth of the shorter horizon), `refolded` (the sides folded again, `base`, `other` or both; empty when both warm-ups end at `from`), and `not_applied: traces_not_kept` when such a side keeps no trace (§3). Absent without `<OTHER>`. |
| `streams.not_shared` | §3. |
| `values[]` | One entry per value compared, judged or not, in the base result's row order (ADR-0025 §5). `metric`, `labels` and `unit` as in the results. `base` and `other`: `value` and `accuracy` as stored, and `values`, the side's `per_replication.values` (`null` where undefined), so the difference can be recomputed from the document. `over` per side: two warm-ups may differ (ADR-0026), and each side's values are over its own window; a paired `difference` is over `pairing.window` (amended by PR #120). `difference`: `value`, `values` (one per paired seed, for a paired difference), `accuracy` (§4: kind `paired`, `welch` with `standard_error` and `degrees_of_freedom`, `one_side_exact`, or `none` with a reason; always at level 0.95). `verdict` (§5), `verdict_interval` (level 1 − α/k, `half_width`, `lower`, `upper`, `degrees_of_freedom`), absent when not judged. `claim`: `covered` or `nominal` (§5's scope), with `claim_reason` (`steady_state_short_run_coverage`, `sequential_stopping`, and, when `pairing.window` could not be applied, `windows_differ` or `floor_not_applied`, amended by PR #120) when nominal. |
| `counts` | How many values are `higher`, `lower`, `no_significant_difference`, `not_judged`. |
| `error_rate` | §5's claim: `stated` (0.05), `judged` (k), `covered` and `nominal` (how many of the k values the claim covers, and how many are judged at a nominal level), `per_value` (α/k, absent when k = 0; *amended by ADR-0047 §3:* the one rule of both documents, from `ConfidenceLevel::bonferroni`), `correction`, `scope` (`one_comparison`) and `assumes`, in words, with "the level is nominal under sequential stopping" when either side stopped so, and the line on steady-state values of §5 when one is judged. |
| `not_compared` | Target rows of only one side (`only_in_base`, `only_in_other`); information. |
| `targets[]` | One per `--target`, in the order given: the text as given, `metric`, `labels`, `operator` (`at_least`, `at_most`), `value` and `unit` in the row's base unit, and per run given `reached`, `of`, `undefined`, `value` (the share) and `accuracy` (kind `binomial`, `method: clopper_pearson`, `interval` with `lower`, `upper`, `level`; or `none` with a reason, §9). |
| `taktsim_version` | The build's package version. |

Units are the results' base units; the text may show per hour and percentage points, as
`run`'s does. `what-if` writes nothing: it is a read (spec §5, "idempotent reads"), and its
inputs make it again; an agent that wants to keep it saves stdout.

## 11. Provenance and stored results

`what-if` refuses a stored result as `compare` does (ADR-0036 §10), with the same codes
apart from its own namespace:

| The stored result | Error | Exit |
| --- | --- | --- |
| does not read as JSON of the result's schema | `store.result` | 7 |
| has no `provenance`, or lacks a field ADR-0024 §3 requires | `what_if.provenance`, at `<BASE>` or `<OTHER>` | 1 |
| has provenance whose `model_hash` is not that of the stored `model.json`, or a run filed under another id | `run.stored_run_differs` | 2 |
| an experiment document without `per_replication`, stored by a build before ADR-0033 | `what_if.no_replication_values`, with the fix: run the same command again, which replaces it with the same numbers (ADR-0033 §4, O3) | 1 |

An unknown id is `store.unknown_id` (ADR-0033). The what-if carries both provenances whole,
the flags in `values` and `targets`, and `taktsim_version`, so no what-if exists without
the provenance of what it compared.

## 12. Arguments, errors, exit codes, `describe`

| Code | When |
| --- | --- |
| 0 | the document was made, whatever its verdicts: a what-if has no pass or fail |
| 1 | `args.*`; `store.unknown_id`; `what_if.*`; for `validate`, `render` and `run`, `set.*` |
| 2 | `run.stored_run_differs` (§11); `run.kpi_conservation`, `run.kpi_undeclared_state`, `run.kpi_no_end` from a side folded again over the pair's window (§3, amended by PR #120); `internal.what_if` (the slip below; *amended by ADR-0047 §4:* at 101) |
| 7 | `io.stdout`; `store.format`, `store.read`, `store.result` |
| 101 | `internal.*` (ADR-0007) |

`what-if` never exits 5: ADR-0019 gives 5 to "check not passed", and nothing here is a
check. A value that could not be judged is in the document, and one `warning` line per
such value goes to stderr (`what_if.not_judged`, with the reason and the fix, such as "run
both with the same --seed list of at least 2 seeds"), so an agent that reads only the exit
code still meets it in the stream it reads for problems. The same goes for a pair whose
one window could not be applied (§3, amended by PR #120): one `what_if.windows_differ`
or `what_if.floor_not_applied` warning, at an argument whose runs keep no trace, with the
fix (`--set experiment.warm_up=` the window's start, on both runs). (*Amended by ADR-0049
§5:* these warnings go to stderr with `--format json`; as text, the view says each in
plain words with its fix, and `--details` gives the warning's own message.)

**A slip, found in PR #120's review.** The table above gave every `internal.*` error
exit 101. The code also states `internal.what_if` at exit 2: an error that `taktsim-stats`
returns where the inputs should make it impossible, such as an interval of a share with
more replications reaching it than counted, or a difference, interval or verdict over
values that always allow one. Such an error is returned, not a panic. ADR-0007's 101
stays for violated invariants caught on its single panic path, and an error the library
returns is said with the run's other failures, at exit 2, never dropped, as ADR-0036 §12
does for `internal.compare`. `describe` already listed `internal.what_if` under exit 2.
The code is right, and the table now says so. (*Amended by ADR-0047 §4:* reversed; every
`internal.*` error exits 101, a bug in taktsim whichever path finds it.)

Errors, each with `path` (the argument: `<OTHER>`, `--metric[1]`, `--target[0]`,
`--set[0]`), `found`, `allowed` and `example` (principle 2):

| Type | When |
| --- | --- |
| `args.nothing_asked` | neither `<OTHER>` nor `--target` |
| `args.metric_without_other` | `--metric` without `<OTHER>` |
| `what_if.metric_syntax`, `what_if.target_syntax` | a selector or target that does not parse, at the character |
| `what_if.unknown_metric` | §6 |
| `what_if.not_numeric` | §6 |
| `what_if.target_rows` | a target's selector matches more than one row (§9) |
| `what_if.target_unit` | a target's quantity of another dimension (§9) |
| `what_if.provenance`, `what_if.no_replication_values` | §11 |
| `set.syntax` | no `=`, an empty path or a malformed segment, or a value that is not one YAML flow node |
| `set.not_settable`, `set.unknown_component`, `set.ambiguous_component`, `set.no_such_key`, `set.not_a_mapping`, `set.overlap` | §7 |

Errors are collected per stage (the ids, the selectors and targets, the stored results)
and a stage with errors stops the later ones, as in ADR-0036 §11. A model that fails after
its overrides gives the loader's `model.*` errors (§7).

**`describe` (B3).** `what-if` gets its facts in ADR-0024 §10's exhaustive `match`:
purpose ("compare two stored runs or experiments, paired by seed: each value's difference
with its 95 % interval and a verdict, higher, lower or no significant difference; and the
share of replications that reach a target"), writes nothing, not long-running, needs no
person, no input schema (ids), result schema `what-if`, exit codes 0, 1, 2, 7 and 101,
and one example: `taktsim what-if exp-3b… exp-9c… --metric "throughput(sink)" --format
json`. `validate`, `render` and `run` gain `--set`. New value names in the closed table:
`METRIC`, `TARGET`, `OVERRIDE`. **Arguments gain `repeatable`** (a boolean, from clap's
`ArgAction::Append`): `--seed`, `--metric`, `--target` and `--set` are repeatable, and an
agent can now read that from `describe` instead of guessing (amendment 6; an additive key
of `taktsim-describe/1`). `taktsim schema` gains `what-if`. `describe.json` is regenerated
and committed with the code.

**B2.** A table of malformed invocations in `crates/taktsim-cli/tests/`, each with its
path-level JSON error and exit code: `what-if` with one id and no target, `--metric`
without `<OTHER>`, a selector with an unclosed bracket, an unknown metric, an unknown label
value, a target with `>`, a target matching six rows, a target in seconds on a throughput,
an unknown id, a result without provenance, an experiment document without
`per_replication`; `run --set` without `=`, with `flow.0`, an unknown component, `.mean`
on a constant, the same path twice, `--horizon` with `--set experiment.horizon`, and a
value the model refuses (`capacity=-3 parts`), whose error names `--set[0]` as its file.

## 13. Try it

**Step 10's "more than noise?"** (M15c, waiting for M15b). With the three files of that
step run with `--seed 1..20`, each prints its experiment id; then:

```sh
taktsim what-if <even-id> <shares-id> --metric "state_shares(weld)[state=setup]"
```

For example (illustrative):

```text
what-if · base exp-3b… (20 runs) · other exp-8e… (20 runs) · paired on seeds 1..20
2 changes: components.source.sequence only in base; components.source.variants only in other
                              base           other           other − base (95 %)
state_shares(weld) setup      25.3 ± 0.6 %   18.4 ± 0.6 %    −6.9 ± 0.4 points    lower
One comparison of two runs, 1 value judged. Comparing many designs at once waits for experiment (v0.4).
```

The two Sources share their `interarrival` stream, and `weld` its cycle, failure and
repair streams, because ids and purposes match; only `shares` has a `variant` stream
(ADR-0034). So the pairs move together and the interval of the difference is narrower
than the two intervals side by side suggest. The step's "Look for" gets its answer from
one line, and the page's sentence "for now you have to judge that from the two intervals"
goes when the code lands.

**M15b's own step** (roadmap: "make the buffer bigger and ask whether it helped, or
whether it is noise"):

```sh
taktsim run line.yaml --seed 1..20
taktsim run line.yaml --seed 1..20 --set "components.buffer.capacity=40 parts"
taktsim what-if <first-id> <second-id> --metric "throughput(sink)" --target "delivered(sink) >= 450 parts"
```

What to look for: one change listed; the throughput difference with its interval and a
verdict; how often each version reaches 450 parts in a shift, with its interval; and what
happens without `--metric` (more values, a wider verdict interval) and with `--seed 21..40`
for the second run (could not pair, a wider interval).

## 14. Tests

Seeds below are fixed here and never changed; a count outside its window is a finding to
report, and the rule or the claim is revisited in a reviewed revision of this ADR (and
taken to the owner if a claim narrows, as ADR-0027 did), never the seeds, windows or models
(CLAUDE.md, "Tests"). The blocks are apart from every other test's seeds (A1 below 10,100;
A2 1,000,001 to 1,010,000; ADR-0027's measurements 5,000,001 to 5,020,000 and 9,000,001 to
9,020,000; ADR-0036's B5 4,000,001 to 6,010,000; the long-run A2 20,000,001 to 20,030,000;
pilots at s + 2^52, ADR-0030).

**The designs of B11.** M10's analytical cases at ρ = 0.5 (ADR-0027 §1), each as it is (the
base) and two versions made with `Loader::with_overrides` (§7), so the test also runs the
override path:

- **arrival:** `components.source.interarrival={dist: exponential, mean: 12.5s}`, λ from 0.1
  to 0.08/s. Throughput changes; behind the same Source it would not (roadmap).
- **service:** the bottleneck's mean service × 0.8: `components.server.cycle_time` 5 s to
  4 s (`mm1_rho50`), 15 s to 12 s (`mm3_rho50`, capacity 3), and `components.s2.cycle_time`
  5 s to 4 s (`tandem_rho50`). Utilization changes.

True differences, other − base, from ADR-0027 §1's closed forms (in steady state
throughput = λ, utilization ρ, W = L/λ):

| Case | Pair | Throughput, items/s | Utilization | WIP L | Lead time W, s |
| --- | --- | --- | --- | --- | --- |
| `mm1_rho50` | arrival | −0.02 | −0.1 | −1/3 | −5/3 |
| `mm1_rho50` | service | 0 | −0.1 | −1/3 | −10/3 |
| `mm3_rho50` | arrival | −0.02 | −0.1 | 22/17 − 33/19 = −0.4427 | −1.1920 |
| `mm3_rho50` | service | 0 | −0.1 | −0.4427 | −4.4272 |
| `tandem_rho50` | arrival | −0.02 | −0.1 (`s2`) | −0.6422 | −2.7893 |
| `tandem_rho50` | service | 0 | −0.1 (`s2`) | −1/3 | −10/3 |

The test computes these from the closed forms, and `the_true_differences_match_the_table`
checks them against this table.

| Test | Where |
| --- | --- |
| **B11, short runs, every pull request** (`b11_paired_coverage_on_the_analytical_cases`): 1,000 experiments, a third on each case (334, 333, 333, as A2), each three designs of ten seeds, all three with seeds 30,000,000 + 10·i + 1 to + 10 (paired), steady state with taktsim's warm-up rule (the pilot, ADR-0030), horizons of ADR-0027 (50 min). Counted: the throughput difference of the arrival pair and the utilization difference (the bottleneck's) of the service pair, the KPIs and run lengths for which A2 holds (ADR-0027, answer (a)). Each count's 95 % interval of the difference covers the true one in [930, 970] of 1,000, and in at least 90 % of each case's. **Also counted, on the paired path: wrong calls on the service pair's throughput**, whose true difference is 0 (the same Source): with `--metric throughput(sink)` (k = 1), at most 70 of the 1,000 experiments call it higher or lower (5 % plus three standard errors, 50 + 3 × 6.89); a pair whose differences are all 0 (`no_variation_observed`) makes no call. A risk known beforehand: with common arrivals each seed's throughput difference is a small difference of counts over the window, often 0, so a t interval over ten such discrete values may cover more or less than 95 %; a count past 70 is a finding under the same pre-commitment, never a seed change. Runs in the `statistics` job beside A2. | `taktsim-run/tests/what_if_coverage.rs` |
| **B11, long runs, nightly** (`b11_every_kpi_on_long_runs`): 1,000 experiments per case (3,000), 800 min, seeds 40,000,000 + 10·i + 1 to + 10; counted: throughput, WIP and lead time of the arrival pair, utilization, WIP and lead time of the service pair. Each count in [2,790, 2,910] of 3,000 (93 to 97 %), each case at least 90 %; wrong calls on the service pair's throughput at most 185 of 3,000 (150 + 3 × 11.9). Beside the long-run A2 in `nightly.yml` (ADR-0027, answer (d)), which opens an issue on failure. | the same |
| **B12** (`b12_share_coverage_on_a_poisson_count`): `benchmarks/models/poisson_hour.yaml`, a Source with exponential gaps of 1 min straight into a Sink, terminating, horizon 1 h; the first part comes after the first gap (ADR-0022), so `delivered(sink)` is Poisson with mean 60 (up to the rounding of each gap to a nanosecond). Targets `delivered(sink) >= 62 parts` (true share 1 − P(N ≤ 61) = 0.415149) and `delivered(sink) >= 70 parts` (0.111790). 1,000 experiments of 20 seeds, 50,000,000 + 100·i + 1 to + 20. Each target's 95 % interval contains its true share in at least 930 of 1,000. Clopper–Pearson's exact coverage at n = 20 is 97.9 % and 98.1 % for these shares (computed for this ADR), so the expected counts are about 979 and 981. | the same |
| **The claim of §5** (`a_model_against_itself_is_rarely_called_different`): `benchmarks/models/mm1.yaml` (terminating, 600 s) against itself with disjoint seeds (Welch), no `--metric` (every target row, k as it comes), 400 cases, base seeds 60,000,000 + 100·i + 1 to + 10, other + 11 to + 20: at most 33 of 400 cases call any value higher or lower (5 % plus three standard errors, 20 + 3 × 4.36). Bonferroni is conservative for correlated rows, so far fewer are expected. | the same |
| `a_model_against_itself_gives_no_significant_difference` (the same id twice, and two runs of one model with one seed list: every value `no_significant_difference`, `no_variation_observed`, `changes` empty); `the_paired_interval_is_narrower` (`mm1_rho50` against its service design, seeds 70,000,001 to 70,000,020 paired, against the same with the other's seeds 70,000,021 to 70,000,040: the paired 95 % half-width of utilization, WIP and lead time is below the unpaired one); `a_renamed_component_shares_no_stream` (`weld` renamed: listed in `changes` and `streams.not_shared`, and the paired interval wider than without the rename) | the same |
| Pairing (§3): equal lists, a prefix (12 and 15 seeds: paired over 12, three left out and listed), one common seed (unpaired, left out of both), none, a side that draws nothing, `null` pairs dropped and counted | `taktsim-run/tests/what_if.rs` |
| `taktsim-stats`: the paired and Welch differences on hand-worked values; `welch_df_is_rounded_down`; `verdict_uses_the_corrected_level` (§5's example table); `paired_and_welch_cover_on_normal_values` (proptest over seeded normal samples, 95 % within its binomial bounds); `clopper_pearson_matches_known_bounds` (17 of 20: 0.621073, 0.967929; 0 of 20: 0, 0.168433; 20 of 20: 0.831567, 1; and values up to n = 100,000 from a generator committed beside them); `clopper_pearson_covers_at_least_95_percent` (exact binomial sums over a grid of shares, n from 1 to 50); `bisection_is_the_same_on_every_target` (pinned bits) | `taktsim-stats` |
| `an_override_equals_the_same_edit_in_the_file` (proptest over generated paths and values on the reference models: same canonical text, both hashes and run id); `set_errors_name_the_flag`; `validate_returns_the_new_version` (its `model` loads back to the same hash); `horizon_and_set_experiment_horizon_are_one_override`; `existing_run_ids_do_not_change` (the run ids of the reference models, with and without `--horizon`, pinned before the change); `an_override_in_an_include_changes_that_file_only` (the include's hash unchanged, both model hashes changed); `a_duplicate_id_is_not_guessed`; `null_is_judged_as_in_a_file`; the refusals of §7 | `taktsim-model`, `taktsim-run`, `taktsim-cli/tests/` |
| `changes` (§8): one value, a nested key, a component only in one, a reordering, a list changed, a provenance difference, none | `taktsim-model`, `taktsim-run/tests/what_if.rs` |
| Targets (§9): at least and at most, equality reaches, an undefined replication left out and counted, a model that draws nothing (exact 0 or 1), one run | `taktsim-run/tests/what_if.rs` |
| `the_same_inputs_give_the_same_bytes`; `a_what_if_writes_nothing`; provenance refusals of §11 | the same |
| B2 and B3: §12's table, `describe_is_fresh` with `repeatable`, the walk-through with `what-if`; CLI snapshots of §13's two commands | `taktsim-cli/tests/` |
| The Try it page's steps 10 and M15b's run in CI and print the lines the page shows | `taktsim-cli/tests/` |

**The risk in B11's short block, said beforehand.** The intervals of a single run's
utilization covered 940 of 1,000 in A2's block since the pilot warm-up (ADR-0030 §6; 923
before it), and 95.1 % pooled over 6,000 experiments at 50 min (ADR-0030 §7); throughput
943 and 95.7 %. At a true coverage near 95 %, one block of 1,000 falls below 930 with a
chance of roughly 1 to 3 %. The implementing pull request therefore measures three more
blocks of the same design, not in CI (seeds 31,000,000, 32,000,000 and 33,000,000 + 10·i +
1 to + 10), and records them here as the estimate, so that the fixed block is not taken
for it, as ADR-0027 §6 did for A2. The fixed block stays the test.

**Measured in the implementing pull request** (release, the seeds above, unchanged). The
pair's window changed twice in PR #120, and each rule was measured:
- **own:** each side over its own window, as first implemented;
- **later cut:** one window from the later warm-up, after the review found the first
  wrong;
- **(a)** and **(b):** the two candidates of §3, compared on the estimate blocks only.
  The procedure was fixed before they ran, and (b) was chosen.

Then the fixed CI blocks ran once with (b).

Wrong calls on the service pair's throughput, whose true difference is 0:

| Block | Own | Later cut | (a) | **(b), chosen** | Limit |
| --- | --- | --- | --- | --- | --- |
| estimate, short, 31,000,000 | 77 | 40 | 31 | **25** | 70 |
| estimate, short, 32,000,000 | 69 | 42 | 33 | **23** | 70 |
| estimate, short, 33,000,000 | 77 | 38 | 34 | **25** | 70 |
| estimate, long, 34,000,000 (new, of 3,000) | | 225 | 208 | **81** (mm1 23, mm3 36, tandem 22) | 185 |
| **B11 short, fixed (30,000,000)** | 74 | 43 | | **30** (mm1 7, mm3 15, tandem 8) | 70 |
| **B11 long, nightly (40,000,000; of 3,000)** | 239 | 217 | | **68** (mm1 16, mm3 30, tandem 22) | 185 |

Coverage with (b):

| Block | Throughput, arrival pair | Utilization, service pair | WIP and lead time, arrival pair | WIP and lead time, service pair |
| --- | --- | --- | --- | --- |
| estimate, short, 31M / 32M / 33M | 951 / 949 / 960 | 945 / 939 / 954 | | |
| estimate, long, 34M (of 3,000) | 2,844 | 2,871 | 2,852, 2,851 | 2,864, 2,844 |
| **B11 short, fixed** | **951** of 1,000 | **950** | | |
| **B11 long, nightly** (of 3,000) | **2,826** | **2,859** | **2,822, 2,833** | **2,846, 2,842** |

Every coverage count is inside its window, under every rule. With (b), every case of the
long block is at least 931 of 1,000. B12: 987 and 981 of 1,000 (expected about 979 and
981). The claim of §5: 5 of 400 (limit 33).

Reading the wrong calls:
- **Own windows** were past both limits: 7.4 % on short runs.
- **The later cut** fixed the short runs (4.1 %) but not the long ones. On 562 of mm3's
  1,000 long pairs both pilots cut 0 s, so the one window started with the system empty.
  Those pairs' mean throughput difference was +8.9e-6/s, close to ΔL/T =
  0.443/48,000 s ≈ 9.2e-6/s (§3's bias argument), and 21.4 % of them were called, all
  higher.
- **(a)** helps little: on the long pairs MSER-5 also cuts the difference series at 0 in
  58 to 66 %.
- **(b)** removes the bias. It was conceived from the fixed long block's diagnosis
  (§3), and its value and the choice were then fixed before the estimate blocks ran. On the long estimate block the calls are no longer one-sided:
  37 higher, 44 lower, against 214 higher of 225 with the later cut.

The fixed blocks ran once, and no seed, window, limit or model was changed. The claim of
§5 stands as written: no narrowing goes to the owner.

**Cost.** B11's short block is three designs where A2 has one, so about three times A2's
statistics-job time (an estimate). **Measured in the implementing pull request**, so far
only on a developer machine (12 cores), which is not evidence for the limit (CLAUDE.md):
- B11's short block takes 16 s alone and 53 s beside the others; B12 takes 2 s, and §5's
  claim 42 s. They run beside B5, whose own time varied from 143 to 245 s between two runs.
- Main's set (A1 to A3, B5) took 247 s of wall time, and the set with B11, B12 and the
  claim took 147 s: the noise is larger than what they add.

On the CI runner the job takes 5 min 52 s on `main` today (run 47702338532), so the
30-minute limit is far. Its time with B11 is read from the first CI run after the gate
pull request has landed, and written in the milestone summary. If that
takes the `statistics` job past its 30-minute limit, B11 and B12 move to a required job of
their own on the same runner, as ADR-0025 §7 planned for A2, with no count, seed or window
changed. That job is itself a change to `ci.yml` and to the `main` ruleset's required
checks, so it too goes to the owner, as a gate change of its own. The nightly block is about three times the long-run A2's, which ADR-0030 §5
measured at 1,875 CPU-seconds in release (an estimated 8 to 16 minutes on the 4-vCPU
runner), so an estimated 25 to 50 minutes: a job of its own in `nightly.yml`, with its own
timeout (90 minutes for the job, 80 for the step, so a slow run fails the step and the
issue-on-failure report still runs), under the same issue-on-failure step. B12 is 20,000
runs of about 60 parts, seconds.

**The gate change is its own pull request.** `ci/statistics-filter.sh` gains B11's short
block and B12, and `nightly.yml` the long block. Both are tightened gates (`gate-change`),
but `ci/` and `.github/` are locked (CODEOWNERS), so they go in a small pull request of
their own, which waits for the owner's approval, as ADR-0036's question 2 did. The code's
pull request does not touch a locked file.

**Order: the gate pull request lands before the code.** Then B11's and B12's tests never
run in the debug `test` and `coverage` jobs, which `ci/statistics-filter.sh --others`
keeps them out of. Until the code lands, the new nightly filter for
`b11_every_kpi_on_long_runs` matches no test, and nextest fails on that by default, which
would open the nightly issue; so that step runs with `--no-tests=warn`, and a one-line gate
pull request removes the flag once the code has landed (a tightening, but a locked file,
so the owner approves it too). The new names in `ci/statistics-filter.sh` match nothing
meanwhile and the `statistics` job still runs A1, A2 and A3.

## Consequences

- An agent asks "what if?" in two commands: `run … --set` and `what-if`, and gets the
  change, each value's difference with its interval, a verdict corrected for the values
  asked, and the share that reaches a target, with its interval.
- `taktsim-model`: `Override`, `Loader::with_overrides`, `changes`. No format change: an
  override yields an ordinary model.
- `taktsim-stats`: paired and Welch differences, the verdict, Clopper–Pearson; the
  incomplete beta function gains a public quantile, still pure and `libm`-only.
- `taktsim-run`: the `what_if` module, `validate`'s `model` field, `--set` on the three
  model-reading paths. `taktsim-cli`: the command, the flag, `repeatable` in `describe`.
- `describe.json` and the `what-if` schema regenerate; `taktsim-validation/1` gains an
  optional key.
- No new dependency, external or between taktsim crates.
- `benchmarks/models/poisson_hour.yaml` joins the reference models (golden trace).
- M15c's Try it step gets its answer (§13); M19's tutorial ends with §13's second block.
- Comparing many designs at once stays with `experiment` in v0.5; the difference of two
  shares can join `what-if` later, as can a verdict on a target ("reached in at least
  90 % of shifts").

## Amendments

Written where they belong, marked "Amended by ADR-0038", in this pull request:

1. **Spec §5**, the table: a `what-if` row; the `compare` row says that a run against
   another run is `what-if`; the `run`, `validate` and `render` rows gain overrides, and
   `validate`'s output the new version.
2. **Spec §5**, Contracts: `run --horizon` and `run --set` run a new version, kept beside
   the run and returned by `validate --set`; no command overwrites an input (§7).
3. **Spec §6**, Output analysis: each difference states its 95 % interval, the verdict
   uses the Bonferroni-corrected one, and the share of replications that reach a value
   states a Clopper–Pearson interval (§5, §9).
4. **ADR-0013**, "Streams per component and purpose": the comparisons common random
   numbers sharpen are M15b's (v0.2), not v0.5's.
5. **ADR-0014**, Consequences: Bonferroni over two designs comes with M15b; many designs
   at once stay with v0.5's `experiment`.
6. **ADR-0024** §3 ("The horizon and `observe`"): `--set` follows the rule of `--horizon`,
   applied before hashing; §10: arguments state `repeatable` in `describe`.
7. **ADR-0025** §4 (S1): the overlap of seed lists is what M15b pairs on.
8. **ADR-0019** item 7: a `what-if` row.
9. **ADR-0036** §8, the `against` row: M15b does not add `run`; a what-if has its own
   document.
10. **ADR-0020** §5: an error's file can be an override, `--set[i]`; overrides apply to each
    file's parsed tree before that file is decoded, the component found by id across the
    model file and its includes (§7).
11. **ADR-0024** §9: with `--set`, `validate`'s report holds `model`, the new version (§7).

## One-way doors

None ships before the v0.2 release; the cost below is after it.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| `taktsim what-if <BASE> [<OTHER>]`, `--metric`, `--target`, exit codes 0, 1, 2, 7, 101 (never 5), the error types of §12 | every script and agent | semver major (ADR-0019) | `describe_is_fresh`, the walk-through, B2 table |
| The difference is other − base; the words `higher`, `lower`, `no_significant_difference`, `not_judged` | every reader | a format change | CLI snapshots, schema freshness |
| The rule of §5: a 95 % interval as each difference's accuracy, the verdict at 1 − 5 %/k with Bonferroni over the values judged, the default of every target row, the claim worded as "wrongly called higher or lower, at most 5 %" and its scope (every value of a terminating experiment; throughput and utilization of a steady-state one; the rest `nominal`), one comparison at a time | what taktsim claims about a what-if | a public claim changed; every what-if's verdict | B11 tests, `a_model_against_itself_is_rarely_called_different`, `verdict_uses_the_corrected_level` |
| Pairing (§3): over the common seeds, at least two, the rest left out and listed; otherwise unpaired over seeds one side ran | every what-if's interval | every interval changes | pairing tests, `the_paired_interval_is_narrower` |
| The selector `name[label=value,…]` and the target, a selector, `>=` or `<=`, and a quantity | every `--metric` and `--target` written | semver major | B2 table, the selector tests |
| Clopper–Pearson at 95 % for a share, undefined replications left out and counted | every share stated | every share changes | B12, `clopper_pearson_*` |
| `--set <PATH>=<VALUE>`: the path form with components by id, a YAML flow value, applied before decoding, the settable sections, on `validate`, `render` and `run`; equal to the same edit in a file; spec §5's contract amended | every script that uses it; v0.6's scenarios, which should reuse the path form | semver major for the flag; the contract back | `an_override_equals_the_same_edit_in_the_file`, B2 table |
| `taktsim-what-if/1`: its fields; `changes` in §7's path form | M19, every reader | a new format | CLI snapshots, schema freshness |
| `repeatable` in `describe`; `model` in `taktsim-validation/1` | every reader of either | removing a key: semver major | `describe_is_fresh`, `validate_returns_the_new_version` |
| `taktsim_run::what_if`, `WhatIfRequest`; `taktsim_stats::{paired_difference, welch_difference, verdict, clopper_pearson}`; `Loader::with_overrides`, `taktsim_model::changes` | every client | every client | doc tests |
| No verdict on the difference of two shares; no `what-if` exit 5 | | none: adding either later breaks nothing (a new exit code on a flag) | |

## Readings and disagreements

| # | What | Where | Resolution |
| --- | --- | --- | --- |
| 1 | "A second run in `compare`, in place of measured data, or a command of its own" | roadmap M15b | a command of its own (§1); spec §5's `compare` row points to it (amendment 1) |
| 2 | ADR-0036 §8: "M15b may add `run` here", in `against` | ADR-0036 §8 | not used: a what-if has no `passed` and other verdict words (§10); amendment 9 |
| 3 | B11: "the 95 % interval of the difference"; spec §6: correct for multiple comparisons | spec §6, §11 | both: the 95 % interval is each difference's accuracy, the corrected one decides the verdict, equal at k = 1 (§5); B11 unchanged |
| 4 | Spec §6: "when the interval of a difference contains zero, the result says 'no significant difference'" | spec §6 | read for the interval the verdict uses (§5); amendment 3 |
| 5 | "Only `calibrate` and `optimize` produce new model versions"; `run --horizon` already makes one | spec §5 | the contract names `run --horizon` and `--set`, and that nothing overwrites an input (§7); amendment 2 |
| 6 | Principle 1, "a model is a text file under version control", and a version made by `--set` | spec §2 | the base model stays the file; the new version is a text file in the run store and `validate --set` returns it to save (§7); a flag like `--horizon` and `--seed`, accepted since M7 |
| 7 | ADR-0024 §4's `target` and `reached` (a precision target) and the owner's "target" (a value to reach) | ADR-0024 §4, roadmap | the first is a field of an accuracy entry in a result; the second is `targets[]` of the what-if document; the docs name them apart ("a precision target", "a target to reach") |
| 8 | ADR-0025 §2: expressions over observables wait for a v0.5 ADR | ADR-0025 §2, §7 of its disagreements | a target is not an expression: a selector, an operator and a quantity, compared with stored values (§9); nothing is evaluated |
| 9 | ADR-0013, ADR-0014 and ADR-0025 put the comparison of designs in v0.5 | those ADRs; roadmap M15b | two designs in M15b, many in v0.5; amendments 4, 5, 7 |
| 10 | "A renamed component counts as changed" | roadmap M15b | it is two changes (§8), its streams are not shared (§3), and the pairing stays valid with less gain |
| 11 | B12 asks "at least 93 %" with no upper bound | spec §11 | a conservative interval meets it with margin, and states a claim for every true share (§9) |
| 12 | "Many designs at once, with the correction that needs, stay with `experiment` in v0.5. One comparison at a time, and the result says so" | roadmap M15b | `error_rate.scope`, and the text: the plain view's note on how sure its numbers are, "… for this one comparison of two runs", and the last line of `--details` (§5, as amended by ADR-0049); the correction within one what-if covers its values, not a series of what-ifs |
| 13 | M15c's Try it step: "is the gap more than noise?" | `docs/try-it.md` step 10 (corrected 2026-12-10, PR #171: now `docs/try-it-more.md` step 5) | §13: one `what-if` line, paired, with the change listed |
| 14 | B11 is proven "for the KPIs and run lengths for which A2 holds"; a what-if judges WIP and lead time too | spec §11, ADR-0027 question 1 | the 5 % claim has the same scope as A2's (§5): covered for every value of a terminating experiment and for throughput and utilization of a steady-state one, `nominal` for the rest |

## Questions for the owner

None. "Why acceptance by review" says why the three points that might have been yours are
not: B11 keeps its wording, the verdict rule is spec §6's own, and `--set` keeps principle
5 as `--horizon` does.

## Review of PR #112, and what changed

The thorough review (CHANGES NEEDED) found, and this revision answers:

1. **The 5 % claim was wider than A2's.** It now has A2's scope (§5): every value of a
   terminating experiment, throughput and utilization of a steady-state one; every other
   steady-state value is judged at a nominal level and marked `claim: nominal`, in the
   claim, in `assumes`, in `error_rate.covered`/`nominal` and in the text. Not widened, so
   no owner question.
2. **Amendments not named.** ADR-0020 §5 (an error's file can be `--set[i]`; the pipeline),
   ADR-0024 §9 (`model` in `taktsim-validation/1`), spec §5's `validate` and `render` rows:
   named (amendments 1, 10, 11) and written.
3. **No merged tree in the loader.** Overrides apply to each file's parsed tree before that
   file is decoded; the component is found by id across files; an id written twice is
   `set.ambiguous_component` beside the loader's `model.duplicate_id` (§7).
4. **`--set` gaps.** `id` and `type` are `set.not_settable`; removing a key is out of
   scope (`=null` is a value the decoder judges); an absent key on the way is not created
   (`set.no_such_key`); a precision key matches in canonical text (§7).
5. **`--horizon`.** Its path and errors stay; `Model::with_horizon` stays public; a test
   pins existing run ids (§7, §14).
6. **§8's sections.** `format` and `observe` are listed; `include` is not in the normalized
   form, so moving entries between files is no change.
7. **Numbers.** Wilson's worst coverage is about 84 % (83.5 % at n = 10, 83.7 % at
   n = 20); §5's example has a standard error of 0.40, so ± 0.84 and ± 1.23.
8. **k depends on the data.** Said in §5, with the one-line proof of the claim.
9. **`difference.value` over the paired seeds** can differ from other − base as shown
   (§4).
10. **The utilization risk.** Current numbers (940 in A2's block since ADR-0030, 95.1 %
    pooled) and three more blocks measured by the implementing pull request (§14).
11. **CI.** ADR-0030's 1,875 CPU-seconds, so 25 to 50 minutes nightly in a job with its
    own timeout; what happens past the `statistics` job's 30 minutes; the gate change in
    its own pull request, which waits for the owner (§14).
12. **Wrong calls on the paired path.** B11 counts them on the service pair's throughput,
    whose true difference is 0 (§14).

The reviewer agreed that `--set` is an engineering decision; acceptance stays by review.

The second pass (PASS) left five notes, folded in: the claim for a terminating experiment
is no wider than what each interval states, with the `mm1.yaml` test as its evidence (§5);
the id lookup ignores case, and an id in both the model file and an include fails the load
with both errors (§7); the zero-difference throughput intervals are discrete, a known risk
(§14); the fallback job needs the owner too, and the gate pull request lands first, its
nightly step with `--no-tests=warn` until the code has landed (§14).

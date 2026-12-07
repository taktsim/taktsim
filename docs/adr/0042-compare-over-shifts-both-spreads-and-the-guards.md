# ADR-0042: `compare` over shifts: both spreads, and the guards

- Status: proposed (accepted by review when its pull request merges)
- Date: 2026-12-07, revised the same day after the first review of PR #128
- Blocks: the code that follows it (M16's `compare` over calendar periods, after PR #123);
  M18 and M19 build on a `compare` that a real plant can pass
- Amends: ADR-0036 §3 (`ignore_codes`), §7 (the methods, the assumptions), §8 (the
  comparison document's `warnings`); ADR-0037 §10 (the rule over shifts, the measured
  side's statement, a model without spread)
- Spec: §2 principles 2, 3 and 4; ADR-0007 (Bonferroni over a suite), ADR-0013 (`libm`),
  ADR-0014 (`StudentT`), ADR-0025 §6 (a standard error of zero is no certainty), ADR-0027
  §6 (t intervals over skewed values), ADR-0036 §3, §5, §7, §8, §14 (B5) and question 1,
  ADR-0037 §10; the v0.2 reality check (`docs/reality-check-v0.2.md`, PR #126) and its
  review
- Evidence: `benchmarks/statistics/adr-0042/simulate.py` (Python's standard library
  only) and its output, `results.txt` beside it

## Why acceptance by review

How `compare` computes an interval, which warnings it gives and when, and the names they
carry are engineering decisions (CLAUDE.md, "Roles"). The rule stays the one the owner
chose in ADR-0036's question 1, A, "fail only when the gap is clearly bigger than allowed
... after allowing for the uncertainty on both sides", and its sub-answer, "Warning is
enough": this ADR makes the interval include the plant's uncertainty, which A asks for and
ADR-0037 §10 left to the model, and every new item is a warning. "The owner's answer to
question 1" below checks it point by point; it holds provided the error rates are stated,
as numbers, where the user sees them (§2, `error_rate.assumes`).

## Context

The v0.2 reality check ran `compare` on a heavy-clay brick line over three stretches of
29 to 43 daily shifts, 30 replications each, over `periods: {calendar: one-shift}`. Its
review (PR #126, answers 3(a) to 3(c)) found three engineering faults, all in what ADR-0037
§10 built on ADR-0036 §7:

**(a) A value the model holds constant cannot be judged.** ADR-0037 §10 judges the plant's
mean over the compared shifts, ȳ, as one more draw of the replications' means x̄ᵢ:
`prediction_from_simulated`, s_x̄ · √(1 + 1/n). The extruder's planned time off is a fixed
break in the model, so all 30 replications give 5.05 %, s_x̄ = 0, and the value is
`not_judged`, `no_spread`. A value not judged fails the comparison (exit 5), so every model
with a fixed break that maps a code to `off` fails, though the plant measured that share
over 29 shifts with a spread of its own. Over `every` periods the same model is judged
(Welch, which then rests on the measured spread alone); only the calendar path refuses.

**(b) The interval assumes the plant varies as the model does, and nothing checks it.** For
good pieces per second the plant's spread from one shift to the next was 3.3 to 4.1 times
the model's (product mix: the plant's products run at very different speeds, the model has
one cycle time). The interval came from the model alone, about ±5 % at the per-value
level, where the plant's own spread gives two to three times as much. The stated error rate
did not hold for that value, and nothing said so. That breaks principle 4: a result
without a true accuracy statement is not a result.

**(c) `ignore_codes` can compare shares over unequal totals.** Moving code 6 (planned time
off) from `states` to `ignore_codes` made the comparison pass: the measured shares became
shares of the time without code 6, while the model's shares still included its 5 % `off`.
The plant's running share rose from 68.7 % to 73.0 % and the model's stayed at 72.2 %: a
pass on unequal totals.

(a) is what pushed the user to (c): with (a) fixed, a planned stop belongs in `states`.

## 1. Notation

Over the compared shifts J of one value (ADR-0037 §10), in J's order, m = |J| shifts and n
replications, those with a value defined in every shift of J (the others are dropped and
counted, as now):

- xᵢⱼ: replication i's value in shift j; yⱼ: the plant's value in shift j.
- x̄ᵢ = mean over j of xᵢⱼ (a replication's mean over J); x̄·ⱼ = mean over i of xᵢⱼ (the
  model's mean in shift j, its **shift level**); x̄ = the grand mean.
- s²_x̄ = Σᵢ (x̄ᵢ − x̄)² / (n − 1): the spread of the replications' means, as now.
- eⱼ = yⱼ − x̄·ⱼ: the plant around the model's shift levels.
- **Batches.** b = ⌈√m⌉ batches of consecutive shifts of J; batch k holds the shifts from
  cut k to cut k + 1, cut k being k·m/b rounded to the nearest integer, a half to even, so
  sizes differ by at most one. Over batches: Xᵢₖ, a replication's mean over batch k, and
  Eₖ, the mean of eⱼ over it.
- Over any columns (shifts, or batches), with c columns: s²_r = Σᵢₖ (Xᵢₖ − X̄ᵢ − X̄·ₖ +
  X̄)² / ((n − 1)(c − 1)), the model's spread from column to column within a replication
  after each column's own level (the interaction mean square); s²_e = Σₖ (Eₖ − Ē)² /
  (c − 1), the plant's. Subscripts say which: s²_r,shift and s²_e,shift over the m shifts,
  s²_r,batch and s²_e,batch over the b batches.
- D = ȳ − x̄ = ē: the gap (ADR-0036 §7 writes it simulated minus measured; the sign
  changes nothing below).

## 2. Both spreads (answers (b))

**What is wrong with the model's spread alone.** ADR-0037 §10 is right that a shift
inherits the one before it, so the shifts of a week are not independent and Var(ȳ) cannot
be s²_y / m. It takes Var(ȳ) from the replications instead: Var(ȳ) = Var(x̄ᵢ) when the plant
is one more run of the model. That is exact under the model, and silent when the plant
varies more, which is the case (b) found.

**The rule.** With m ≥ 2 shifts in J and n ≥ 2 replications:

> c = (s²_e,batch − (1 + 1/n) · s²_r,batch) / b, used only when c > 0;
>
> SE² = (1 + 1/n) · s²_x̄ + c.

With 2 to 4 shifts there are only two batches; there c is the larger of the batch value
above and the same expression over single shifts, (s²_e,shift − (1 + 1/n) s²_r,shift) / m
("How the procedure was chosen" says why). When c ≤ 0 the plant varies no more than the
model, and the value is judged exactly as ADR-0037 §10 judges it,
`prediction_from_simulated`. When c > 0, `method` is `prediction_both_spreads`.

**Why the dependence argument stays sound.** Let each replication's values over J be
μ + wᵢ, with wᵢ independent between replications and any covariance Σ between the shifts of
one replication, the dependence ADR-0037 §10 worries about; and let the plant be
μ + w₀ + d, with d its variation beyond the model's, of covariance Δ. Let A be any linear
map from shifts to columns (the identity for single shifts, the batch means for batches),
and C the centring over columns. Then:

- E[s²_r] = tr(C A Σ Aᵀ C) / (c − 1), from the replications;
- E[s²_e] = (1 + 1/n) · tr(C A Σ Aᵀ C) / (c − 1) + tr(C A Δ Aᵀ C) / (c − 1), since
  eⱼ = w₀ⱼ + dⱼ − w̄·ⱼ and w̄·ⱼ carries Σ/n.

So E[s²_e − (1 + 1/n) s²_r] = tr(C A Δ Aᵀ C) / (c − 1) **for any Σ**: the within-week
dependence cancels, because both spreads are estimated the same way, over the same columns
of a week, with the same bias. Under the model (d = 0) the expectation is zero, and the
interval is ADR-0037 §10's on average. The dependence between shifts is still taken from
the replications (s²_x̄); only the size of the plant's extra spread comes from the plant.
When the batch means of d are independent of each other with variance δ²_batch, E[c] =
δ²_batch / b, the extra Var(ȳ) they cause.

**What that last condition costs, and its size.** Over single shifts (the first draft) the
condition was that d is independent from shift to shift. Product mix runs in campaigns, so
that is the case most likely to fail: with neighbouring shifts' extra variation correlated
0.5, single shifts failed a correct model 21 to 24 % of the time (table below). Batch means
need only the batches' means of d to be nearly independent, which holds for correlation
that dies out within a batch of about √m shifts, and fails gradually beyond. The error
rate under correlated extra variation is stated in `error_rate.assumes` as a number:

| Shifts in J | Extra variation independent | correlated 0.5 between neighbours | correlated 0.8 |
| --- | --- | --- | --- |
| 2 | up to 13 % | up to 19 % | not measured |
| 3 to 4 | about 5 % | up to 12 % | not measured |
| 5 to 8 | about 6 % | up to 14 % | not measured |
| 9 or more | up to 6 % | up to 9 % | up to 18 % |

(n = 10 and 30, the worst over the model's own shifts independent or correlated 0.8;
`results.txt`.) `error_rate.assumes` gains, for a value judged `prediction_both_spreads`:
"the plant's variation beyond the model's is taken as independent between batches of about
√m shifts; if it runs in longer campaigns the error rate is higher: with m shifts, measured
up to X % with neighbouring shifts correlated 0.5 (Y % at 0.8)", X and Y from the row for
m, and for m = 2: "with two shifts the plant's spread rests on one degree of freedom:
measured up to 13 % even with independent shifts".

**How the procedure was chosen.** Fixed before the grid was run, in `simulate.py`'s
docstring: four candidates for c, each clipped at zero and with the floor below,
S (single shifts), B (batch means, b = ⌈√m⌉), M (the larger of S and B) and H (a Bartlett
lag window over ⌊4 (m/100)^(2/9)⌋ lags, Newey and West's rule, on both sides alike). H
was added after a smoke run of the constant-model table (200 cases a cell) showed batch
means still far from 5 % with correlated shifts, and before any run of the grid. The grid:
n = 10, m ∈ {9, 29}, the model's shifts independent or AR(1) 0.5, and the plant as the
model, or with extra variation of sd 1 or 3.5, independent or AR(1) 0.5 or 0.8 between
neighbours (28 cells, 4,000 cases each). The rule: the lowest worst error rate over the
grid; candidates within one point of it separated by the narrower median half-width under
the model alone.

| Candidate | Worst error over the grid | Summed median half-width under the model |
| --- | --- | --- |
| S, single shifts | 51.1 % | 3.418 |
| **B, batch means** | **17.9 %** | 3.804 |
| M, the larger of S and B | 18.1 % | 3.940 |
| H, lag window | 27.2 % | 3.677 |

So B. The grid had no m below 9. With 2 to 4 shifts B has two batches, one degree of
freedom, and the limits table shows it worse than single shifts even with independent
extra variation (8.1 to 12.6 % against 3.4 to 7.4 %); M is at least as good as either
there in every row (3.4 % independent, up to 12.2 % correlated 0.5, against S's 18.2 %).
So with 2 to 4 shifts the rule takes M: a choice made on the numbers after seeing them, for
a range the declared grid did not cover, and the more conservative one. At m = 2 all
three are the same (batches of one shift).

Selected rows (error rate at threshold 0, k = 1, α = 5 %, n = 10; "δ" the sd of the
plant's extra variation, "ρ_d" its correlation between neighbouring shifts; the model's
own shifts independent):

| Plant | m | ADR-0037 §10 | S | **B** | M | H |
| --- | --- | --- | --- | --- | --- | --- |
| the model | 9 / 29 | 5.2 / 4.8 % | 3.0 / 3.0 % | **3.2 / 2.6 %** | 2.2 / 2.0 % | 3.1 / 2.9 % |
| δ = 1, independent | 9 / 29 | 14.2 / 13.0 % | 3.5 / 4.2 % | **5.5 / 3.8 %** | 2.3 / 2.8 % | 4.2 / 3.5 % |
| δ = 3.5, independent | 9 / 29 | 51.2 / 53.5 % | 4.7 / 5.5 % | **5.0 / 3.8 %** | 2.9 / 3.3 % | 2.4 / 5.0 % |
| δ = 3.5, ρ_d = 0.5 | 9 / 29 | 68.2 / 70.8 % | 22.3 / 24.2 % | **6.2 / 6.6 %** | 9.2 / 7.0 % | 9.7 / 10.9 % |
| δ = 3.5, ρ_d = 0.8 | 9 / 29 | 78.0 / 81.9 % | 46.3 / 51.1 % | **11.6 / 17.9 %** | 15.5 / 18.1 % | 25.6 / 26.7 % |

With few shifts (the chosen rule: M for m = 2 to 4, B for 5; n = 10 / 30; "ρ" the model's
own correlation between neighbouring shifts):

| Plant | m = 2 | m = 3 | m = 4 | m = 5 |
| --- | --- | --- | --- | --- |
| the model, ρ = 0 | 3.1 / 3.5 % | 2.5 / 2.8 % | 2.2 / 2.2 % | 3.6 / 3.4 % |
| δ = 3.5, independent, ρ = 0 | 13.0 / 12.7 % | 3.4 / 3.8 % | 2.8 / 2.0 % | 4.8 / 5.1 % |
| δ = 3.5, independent, ρ = 0.8 | 8.9 / 11.5 % | 3.9 / 5.2 % | 3.4 / 4.0 % | 5.3 / 6.2 % |
| δ = 3.5, ρ_d = 0.5, ρ = 0 | 18.7 / 19.0 % | 8.4 / 7.5 % | 7.5 / 8.8 % | 9.2 / 9.4 % |
| δ = 3.5, ρ_d = 0.5, ρ = 0.8 | 17.1 / 19.4 % | 11.5 / 12.2 % | 11.2 / 12.2 % | 13.8 / 14.0 % |

ADR-0037 §10's rule gave 29 to 70 % in the same rows with extra variation. Under the model
the new rule is a little conservative (it never narrows the interval); with a plant that
varies more, the error rate comes back to about 5 % when the extra variation is
independent between batches, and stays far below the old rule's when it is not. Single
shifts (the first draft) were better only for independent extra variation, and much worse
for campaigns.

**Why c is used only when positive, and the interval never narrower than before.** With
few columns, s²_e rests on few degrees of freedom and is often small by chance; letting c
go negative made the interval narrower than the model's own (15 % at m = 2 and 12 % at
m = 3 under the model, in the first draft's simulation). Clipping at zero means the plant
can widen the interval, never narrow it. And so that no case of the existing tests can
fail more often, **the half-width is at least that of `prediction_from_simulated`**:

> h = max( t(ν, 1 − α/2k) · SE,  t(n − 1, 1 − α/2k) · s_x̄ · √(1 + 1/n) ).

The floor makes the set of `differs` verdicts a subset of ADR-0037 §10's, so under the
model the error rate is at most the old one. **When the floor wins,** the document reports
the floor's interval: `method` `prediction_from_simulated`, `degrees_of_freedom` n − 1,
so `half_width`, `degrees_of_freedom` and `method` always describe the same interval.

**Degrees of freedom.** Satterthwaite over the three estimated terms of SE²,
(1 + 1/n) s²_x̄ on n − 1, s²_e/c on c − 1 and (1 + 1/n) s²_r/c on (n − 1)(c − 1) degrees of
freedom, c the columns that gave the value of c (b batches, or m shifts when M takes the
single-shift value):

> ν = SE⁴ / [ ((1 + 1/n) s²_x̄)² / (n − 1) + (s²_e/c)² / (c − 1) + ((1 + 1/n) s²_r/c)² / ((n − 1)(c − 1)) ],

rounded down (as Welch's, ADR-0036 §7), at least 1. A term with a minus sign enters
Satterthwaite's denominator with its square, as here.

**Edge cases.**

- **One shift** (m = 1): s²_e does not exist, and the rule is ADR-0037 §10's, unchanged.
- **One replication** (n = 1, or one left after the drops), unless the model draws
  nothing: no spread on the model's side, `not_judged`, `no_spread`, as ADR-0037 §10 says,
  unchanged. One run is not a model that holds a value constant (§4).
- **s_x̄ = 0 with s²_r > 0** (every replication has the same mean over J but its shifts
  vary, a fixed weekly total): SE² = c when c > 0, judged `prediction_both_spreads`, ν from
  Satterthwaite without the first term; when c ≤ 0, `no_spread`.
- **s²_r = 0 with s_x̄ > 0** (each replication a constant offset across its shifts): c is
  s²_e/c columns when positive, judged `prediction_both_spreads`; `spread_ratio` is absent
  (it would divide by zero), and when s²_e > 0 the warning of §3 comes with the text of §4's
  constant model ("the model's shifts do not vary within a run").
- **Zero means zero within rounding**: a spread counts as zero when it is below
  10⁻⁹ · max(1, |x̄|). The reality check's shares sum to 1 in floating point, and the
  replications' `off` shares differ in the 17th digit (s_x̄ ≈ 2 · 10⁻¹⁷); bit-for-bit
  equality would call that a spread and print a ratio of 10¹⁶. No real spread is that
  small.

**The reality check under this rule** (30 replications, per-value level 99 %, k = 5 now
that `off` is judged; computed from `taktsim run --seed 1..30` and the comparison's
`per_shift` rows with PR #123's build):

| Stretch | m | Good pieces: ratio q (§3) | h, ADR-0037 §10 | h, this rule | Lag-1 autocorrelation of eⱼ, plant / model |
| --- | --- | --- | --- | --- | --- |
| fitted weeks | 33 | 4.14 | 5.7 % | 12.6 % | +0.09 / −0.12 |
| held-out weeks | 29 | 3.45 | 5.2 % | 14.8 % | +0.15 / −0.13 |
| after the improvement cycle | 43 | 3.25 | 5.9 % | 18.3 % | +0.05 / −0.11 |

Over every value of the three stretches (good pieces and four state shares), the plant's
lag-1 autocorrelation around the model's shift levels lies between −0.36 and +0.29, at most
0.34 above the model's own: no strong day-to-day campaigns in these data, but the
ratio over batches (1.6 to 2.7 for good pieces) shows variation on the scale of a week,
which single shifts missed and batch means count. The held-out gap agrees, not shown
within 5 %, with its warning: the honest statement the report asked for.

## 3. The spread warning (answers (b), the part an interval cannot)

The interval now allows for a plant that varies more; but a plant that varies 3.5 times as
much as the model from shift to shift says the model is missing a source of variation (a
product mix, breaks of varying length, staffing), or that the plant's shift levels differ
from the model's. That is a finding about the model, and the user should hear it. It is a
warning, not a verdict: the claim of §2 holds either way.

**The ratio.** q = √( s²_e,shift / ((1 + 1/n) · s²_r,shift) ): the plant's shift-to-shift
spread over the model's, each around the model's shift levels. It is shown with every
value judged over m ≥ 2 shifts with s²_r,shift > 0, as the gap's `spread_ratio` (a new
optional field of `taktsim-comparison/1`'s `gap`). Under the model, q² follows
F(m − 1, (n − 1)(m − 1)) for independent normal shifts.

**When it warns.** `compare.measured_varies_more` when either test passes, each at
α/(2k), so that together they warn on a correct model with independent normal shifts at
most α/k per value, the level the verdicts use:

1. **More:** q² > F⁻¹(1 − α/(2k); m − 1, (n − 1)(m − 1)) and q ≥ 1.5. The floor: the
   plant's shift-to-shift variance at least 2.25 times the model's, a model missing more
   than half the variation the plant shows. Without it the F test warns on small, harmless
   excesses once m is large (at m = 29 its cut is a ratio of about 1.3), and more often on
   a correct model whose shifts are correlated.
2. **In longer runs:** the lag-1 autocorrelation of eⱼ (centred) exceeds the model's own,
   pooled over its replications' interaction residuals, by more than
   max(z(1 − α/(2k)) / √m, 0.3). This is the case §2's batch means handle only in part.

Measured, n = 10, k = 4, 4,000 cases a cell, the share of comparisons that warn (by the
ratio / by the autocorrelation / either):

| Plant | m = 3 | m = 9 | m = 29 |
| --- | --- | --- | --- |
| the model, independent | 0.5 / 0.0 / 0.5 % | 0.5 / 0.1 / 0.5 % | 0.1 / 0.6 / 0.7 % |
| the model, AR(1) 0.8 | 0.9 / 0.0 / 0.9 % | 3.6 / 0.0 / 3.6 % | 4.7 / 0.0 / 4.7 % |
| extra sd 2, independent (ratio ≈ 2.2) | 27 % (either) | 75 % | 99 % |
| extra sd 3.5, independent (ratio ≈ 3.6) | 58 % | 98 % | 100 % |
| extra sd 1, correlated 0.5 | 2.5 % | 11 % | 27 % |
| extra sd 1, correlated 0.8 | 1.2 % | 6.4 % | 27 % |

The autocorrelation test is nearly silent on a correct model and catches strong campaigns
only with many shifts (19 % alone at m = 29, correlation 0.8): a lag-1 autocorrelation is
hard to estimate from a few dozen values. It is kept because it costs almost no false
warnings and names the one case the interval may still understate. The reality check's
good pieces warn by the ratio in all three stretches; its autocorrelation gaps (at most
0.34 against a cut of about 0.48 at m = 29) do not.

**The message** gives the value, the reason, both numbers and the fix, and points to the
shifts: "throughput(packed): the measured shifts vary 3.5 times as much as the model's
around its shift levels (0.41 against 0.12 pieces/s per shift); the interval allows for it,
but the model is missing a source of variation, or its shift levels differ from the
plant's: see `per_shift`, then model what varies (a product mix, a varying stop) or compare
a stretch where it is constant". For the second test: "the measured shifts run in longer
stretches than the model's (lag-1 autocorrelation 0.62 against 0.10 around its shift
levels); campaigns longer than about √m shifts make the interval too narrow (see
`error_rate.assumes`)". Its path is the check's, `found` the ratio or the autocorrelations,
`allowed` "a ratio below 1.5, or within chance; runs no longer than the model's".

**The F quantile.** `taktsim-stats` has the regularized incomplete beta inside
`StudentT` (`beta_continued_fraction`, generic in its two parameters, with ln B from
`libm::lgamma`); it moves to a module of its own, and an internal F quantile uses it, as
`StudentT` does: a start refined by Newton's method on the exact CDF, safeguarded by
bisection (ADR-0013, ADR-0014). No new dependency; nothing new becomes public but
`spread_ratio` on the judgement.

## 4. A model that holds a value constant (answers (a))

When the model draws nothing, or when n ≥ 2 replications give the same value (§2's
"within rounding") in each shift of J, as a fixed break's `off` share does, the model says
nothing about how the shifts vary or depend on each other; the plant does. With m ≥ 2 and
s_e > 0 the value is judged on the plant's spread alone, by the same batches as §2:

> SE² = s²_e,batch / b, b − 1 degrees of freedom, `method` `measured_only`;

with 2 to 4 shifts, the larger of that and s²_e,shift / m on m − 1 (the half-width of the
wider). eⱼ = yⱼ − xⱼ is the plant against the model's fixed value in each shift. This is
ADR-0036 §7's `measured_only` row, as over `every` periods, made robust to campaigns as §2
is; for independent normal shifts it is an exact t interval over batch means. Measured
(n = 10, the plant's shifts correlated ρ between neighbours, `results.txt`):

| m | independent | ρ = 0.5 | ρ = 0.8 | single shifts (first draft), the same three |
| --- | --- | --- | --- | --- |
| 3 | 1.7 % | 4.6 % | 10.3 % | 5.3 / 13.2 / 30.6 % |
| 9 | 5.5 % | 8.6 % | 18.6 % | 5.1 / 24.8 / 52.6 % |
| 29 | 4.7 % | 8.2 % | 19.9 % | 4.8 / 25.2 / 52.9 % |

`error_rate.assumes` adds: "the model holds this value constant, so the measured shifts
are taken as independent between batches of about √m shifts: measured up to 9 % if
neighbouring shifts are correlated 0.5, 20 % at 0.8". It always comes with
`compare.measured_varies_more`, its text saying instead that "the model holds this value
constant (5.05 % in every replication) while the measured shifts vary (spread 0.9 % per
shift)", and the fix: model what varies, or accept the value as judged on the plant's
spread.

What stays `not_judged`: one shift (m = 1); one replication of a model that draws (§2's
edge cases); a plant that also gives one value in every shift but differs from the model
(a standard error of zero is no certainty, ADR-0025 §6); and every case ADR-0036 §7
already lists. A value equal on both sides in every shift stays `agrees`,
`no_variation_observed`, as now.

So the reality check's fixed break is judged against the plant's 29 to 43 shifts, and the
comparison no longer fails for a value nothing could judge.

## 5. `ignore_codes` and unequal totals (answers (c))

**What the shares mean.** Every code the plant records is in `states` or in
`ignore_codes` (ADR-0036 §3; otherwise `compare.unmapped_state`), so without
`ignore_codes` both sides' shares are shares of the whole window: a model state named by
no code is not compared, and its time shows as a gap in the code the plant records it
under, which `compare` judges. Totals are unequal only when `ignore_codes` takes time out
of the plant's side while the model has a state for that time. `compare` cannot know what
a plant's code means, but it can see the symptom.

**The guard.** For a state-share check whose ignored codes hold rows in the compared
periods, `compare` gives the warning `compare.unequal_totals` when a state of the
component named by no code has a mean share above zero over the compared periods across
the replications. The message names the states and their shares, and the fix: "the
measured shares leave out the time of the ignored codes (9: no production scheduled), but
the model's include `off` (5.05 %), named by no code, so the shares compare over unequal
totals and the stated error rate does not cover them; if an ignored code is the plant's
record of `off`, map it under `states`". The path is the check's `ignore_codes`.

**What it does not catch:** an ignored code whose time the model books under a state that
another code names (the plant's "no order" ignored, the model idle then, and code 2 mapped
to `idle`). The model's idle share then holds time the plant's leaves out; it shows as a
gap in that share, which `compare` judges, but no warning names the cause.

**Why a warning, and not a refusal or a failure.** A refusal at load cannot be right: the
symptom needs the run (does the state hold time?), and an ignored "no order" code with an
unnamed `starved` that holds time is a fair comparison the guard cannot tell from a wrong
one. A `not_judged` would fail comparisons that are fair for the same reason. A warning
names the state and its share, which is all the user needs to decide; it is the same
standing the owner gave `compare.not_shown_within` ("Warning is enough"). With (a) fixed, a
planned stop no longer needs `ignore_codes`, which removes the reason the reality check
reached for it.

**Rejected:** comparing the model's shares over its named states only (renormalizing). It
would make a share mean something other than a share of the time, silently, and hide the
mapping mistake the warning names.

## 6. Warnings in the document

The warnings went to stderr only, so an agent that reads only the comparison document
(`--format json` on stdout) missed them. `taktsim-comparison/1` gains `warnings`: every
warning the comparison gives (`compare.not_shown_within`, `compare.measured_varies_more`,
`compare.unequal_totals`), each with its code, path, message, `found`, `allowed` and
example, in the order stderr shows them. stderr keeps them too.

## 7. What changes for a user

- Over calendar periods, a value whose plant varies more than the model gets a wider,
  honest interval (`prediction_both_spreads`), and a warning naming the ratio when the
  excess is large and clear, or when the plant's shifts run in longer stretches. A value
  the model holds constant is judged on the plant's spread (`measured_only`), with a
  warning. `gap.spread_ratio` shows the ratio; `error_rate.assumes` gives the error rate
  under campaigns, as a number.
- With `ignore_codes`, a model state named by no code that holds time is named in a
  warning.
- The comparison document lists its warnings.
- Over `every` periods nothing changes in the verdicts: the rule there already uses both
  sides' spreads (Welch), and B5's counts stay the same.

## The owner's answer to question 1 (ADR-0036)

- **"A: clearly beyond ... allowing for the uncertainty on both sides."** §2 makes the
  interval include the plant's uncertainty where ADR-0037 §10 used the model's alone; the
  verdict stays `differs` only beyond threshold plus half-width. More faithful to A, not a
  change of it.
- **"A model within its threshold is wrongly failed at most once in 20."** That claim did
  not hold over calendar periods when the plant varied more (up to 82 % in §2's tables); it
  holds again, approximately, when the plant's extra variation is independent between
  batches, and where it cannot (2 shifts, campaigns), the document states the measured
  rate as a number beside the claim.
- **"Warning is enough."** The new items, `compare.measured_varies_more` and
  `compare.unequal_totals`, are warnings; nothing new fails a comparison. One value that
  used to fail, a constant model value (`no_spread`), is now judged; the owner's
  recommendation that "a check that cannot be judged at all ... also fails" still holds,
  since this value can now be judged, on the plant's spread, as it is over `every` periods.
- **The cost A accepted** ("with few data, a model that is really too far off can still
  pass ... flagged"): a wider interval means more "agrees, not shown within" and fewer
  `differs` where the plant is noisy. That is A's stated cost; the flag of ADR-0036 §7 shows
  each one.

Nothing here touches the owner's answer, so there is no question for the owner.

## Decision

1. Over calendar periods with m ≥ 2 and n ≥ 2, the standard error adds the plant's spread
   beyond the model's, c, when positive, over b = ⌈√m⌉ batches of consecutive shifts (with
   2 to 4 shifts, the larger of the batch and single-shift values) (§2); method
   `prediction_both_spreads`; Satterthwaite's degrees of freedom; the half-width never
   below `prediction_from_simulated`'s, and the floor's `method` and degrees of freedom
   reported when it wins. With m = 1, n = 1 or c ≤ 0, ADR-0037 §10's rule unchanged.
2. The ratio q is shown as `gap.spread_ratio`; `compare.measured_varies_more` warns when q
   is beyond the F quantile at α/(2k) and at least 1.5, or when the plant's lag-1
   autocorrelation exceeds the model's beyond chance at α/(2k) and by 0.3 (§3).
3. A value the model holds constant (drawing nothing, or n ≥ 2 replications equal within
   rounding in every shift), against m ≥ 2 shifts that vary, is judged `measured_only` on
   the plant's batch means, with the warning (§4).
4. `compare.unequal_totals` warns when ignored codes hold rows and a state named by no code
   holds time (§5).
5. `error_rate.assumes` gains the lines of §2 and §4, with the measured error rates as
   numbers, when their methods are used.
6. The comparison document gains `warnings` (§6).
7. `taktsim_stats` gains the judgement over shifts beside `judge` (the values per
   replication over J and the plant's values over J in, a `Judgement` with its
   `spread_ratio` out), so `compare` in the CLI and a future Python client share it
   (ADR-0019); the incomplete beta moves to a module of its own, with an internal F
   quantile.

## Tests

Fixed here, before the first run. "Asserted" means the test fails beyond the limit;
"printed" means the rate is printed and checked by no limit. A miss of an asserted limit
is a finding reported in the pull request, never a reason to change a seed or a limit.

| Test | Kind | What it proves |
| --- | --- | --- |
| `both_spreads_keep_the_error_rate` (taktsim-stats, statistics job, release) | coverage, seeded `Stream` | 2,000 cases each, n = 10, threshold 0, k = 1. The model's shifts AR(1) where named, applied to the replications and to the plant's model part w₀; the plant's extra variation d independent of it. **Asserted at most 140 of 2,000** (7 %: the measured worst of these cells, 5.5 %, plus three standard errors): the plant as the model with independent shifts (m = 9, 29), AR(1) 0.5 (m = 9), a run effect (m = 9); extra sd 1 and 3.5, independent, at m = 9 and 29; a constant model against independent shifts (m = 9, 29). **Asserted at looser limits:** m = 3, extra sd 3.5 independent, at most 140 (7 %); m = 2, extra sd 3.5 independent, at most 320 (16 %). **Printed:** extra variation correlated 0.5 and 0.8 at m = 9 and 29; the model's shifts AR(1) 0.8 with extra sd 3.5 |
| `the_spread_warning_is_rare_under_the_model` (same job) | coverage | n = 10, k = 4: independent shifts, m = 9: at most 40 of 2,000 warn (α/k = 1.25 % plus three standard errors), asserted; extra sd 3.5, independent, at m = 9 and m = 29: at least 1,900 of 2,000 warn, asserted; the autocorrelation test's rates printed |
| unit tests of the judgement over shifts | unit, `rstest` | a hand case of the batches, c, SE, ν and h; c ≤ 0 gives `prediction_from_simulated` bit for bit; m = 1 and n = 1 likewise (n = 1 `no_spread`); the floor reports its own ν and method; m = 2 to 4 take the larger of the two values; a constant model gives `measured_only`, and a constant model within rounding (s_x̄ ≈ 10⁻¹⁷) too; a constant plant against a constant, different model is `no_spread`; the two edge cases of §2 |
| `both_spreads_never_narrow_the_interval` | `proptest` | over random values, h is at least `prediction_from_simulated`'s |
| `f_quantiles` | reference | the internal F quantile against values computed independently with mpmath at 60 digits, as `t_quantiles.rs` does, its script in the test's header |
| `calendar_periods_keep_the_error_rate`, `calendar_periods_find_a_wrong_cycle_time` | coverage, rerun unchanged | at most 39 of 500 and at least 90 of 100, as ADR-0037 fixed them. The second will lose a little power: c is above zero by chance about half the time, and over 9 shifts the batches give few degrees of freedom; PR #123 found 100 of 100, so there is room, and a miss is reported |
| `b5_false_failures_stay_within_the_error_rate`, `b5_a_wrong_cycle_time_is_found` | coverage, rerun unchanged | every-period frames are untouched: the same counts as before |
| `one_calendar_case_reads_every_check` | unit | its method check accepts `prediction_both_spreads` beside `prediction_from_simulated` (an intended change) |
| `a_fixed_break_against_a_varying_plant_is_judged` | unit | the two-shift line against a week whose breaks vary by day: the weld's `off` share is judged `measured_only`, with `compare.measured_varies_more`, its assumption line and the warning in the document's `warnings` |
| `ignored_off_time_warns_of_unequal_totals` | unit | the two-shift checks with code 6 under `ignore_codes`: `compare.unequal_totals` names `off`; with code 6 under `states`, no warning |
| `the_reality_check_is_judged` (statistics job, once PR #126 has landed) | regression | the held-out stretch, seeds 1 to 30: no value `not_judged`; good pieces `prediction_both_spreads` with `spread_ratio` between 3 and 4 and the warning; the extruder's `off` `measured_only` |

The schemas (`taktsim-comparison/1` gains `gap.spread_ratio` and `warnings`; `describe`
lists the two warnings) are regenerated in the same pull request as the code.

## Consequences

- A real plant's week can pass `compare` with a model that has fixed breaks, and the
  interval it prints is honest about the plant's own spread, including variation on the
  scale of a week.
- The user learns when the model misses variation the plant has, with a number.
- Over few shifts, or with campaigns longer than the batches, the stated error rate is
  approximate, and the document says by how much.
- `compare` over calendar periods gives wider intervals on noisy plants, so more values
  "agree, not shown within" their thresholds: A's accepted cost, flagged as before. Batch
  means cost some width under the model (about 11 % over single shifts on the grid), the
  price of robustness to campaigns.

## Amendments

Written where they belong, marked "Amended by ADR-0042", in this pull request:

1. **ADR-0036 §3**, `ignore_codes`: the warning `compare.unequal_totals` (§5).
2. **ADR-0036 §7**, the methods: over calendar periods, `prediction_both_spreads`, and
   `measured_only` for a value the model holds constant; the assumptions they add, with
   their error rates.
3. **ADR-0036 §8**, the comparison document: `warnings` (§6).
4. **ADR-0037 §10**, the rule over shifts: both spreads (§2), the ratio and its warning
   (§3), a model without spread against varying shifts (§4), one run unchanged, and the
   measured side's statement.

## One-way doors

None ships before the v0.2 release; the cost below is after it.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| The rule over shifts: c over ⌈√m⌉ batches (the larger with single shifts for 2 to 4 shifts), clipped at zero, the half-width never below `prediction_from_simulated`'s, Satterthwaite's ν; `measured_only` over batches for a constant model value; the edge cases; zero within 10⁻⁹; the assumptions in `error_rate.assumes`, with their numbers | what taktsim claims over calendar periods | every comparison over a calendar changes its verdicts | `both_spreads_keep_the_error_rate`, `calendar_periods_keep_the_error_rate`, the unit tests |
| The method word `prediction_both_spreads` | every reader of `gap.method` | a comparison format change | CLI snapshots, schema freshness |
| `gap.spread_ratio`, its definition; the document's `warnings` | every reader of the comparison document | a comparison format change | schema freshness, unit tests |
| The warning names `compare.measured_varies_more` and `compare.unequal_totals`, their paths | every script and agent that reads warnings | semver major (ADR-0019) | `describe_is_fresh`, the unit tests |
| The warning's tests and thresholds (α/(2k) each, 1.5, 0.3) and the guard's condition | when a user is warned | none: a warning can be tuned | `the_spread_warning_is_rare_under_the_model` |
| The judgement over shifts in `taktsim-stats`, `Judgement::spread_ratio` | every client of the crate | semver of `taktsim-stats` | doc tests |

## Review of PR #128, and what changed

The first review (CHANGES NEEDED) found the single-shift estimate of the plant's extra
variance far off for correlated extra variation (28 % at correlation 0.5, m = 29), and
`measured_only` likewise (25 %). §2 now chooses among four candidates on a grid declared
beforehand and takes batch means (single shifts with 2 to 4 shifts as the larger of the
two), adds a lag-1 autocorrelation test to the warning, and states the error under
correlation as numbers in §2, §4 and `error_rate.assumes`. Also from the review: one
replication stays `no_spread` (§2's edge cases, and the two spread edge cases); the
small-m rates are one table and one set of numbers; the test plan says what is asserted
and what is printed; the warning's message names shift levels and points to `per_shift`;
the floor's `method` and degrees of freedom are reported when it wins; the F quantile gets
a reference test, and `StudentT`'s method is described as it is; `unequal_totals` states
what it does not catch, and the warnings join the document (§6); the wrong-cycle-time
test's power is discussed; and the simulation is committed with its output.

# ADR-0042: `compare` over shifts: both spreads, and the guards

- Status: accepted (2026-12-08, PR #128), by review; §2 rewritten, and Decision 1,
  Tests, Consequences and the first one-way door amended, by ADR-0043 (a floor under
  the degrees of freedom); §6 amended by ADR-0049 (as text, warnings not repeated on
  stderr)
- Date: 2026-12-07, revised the same day after the first and second reviews of PR #128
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
- Evidence: `benchmarks/statistics/adr-0042/simulate.py` and `the_line.py` (Python's
  standard library only) and their output, `results.txt` beside them
- Amended by: ADR-0043 (§2's degrees of freedom, its error-rate and power tables,
  Decision 1, Tests, Consequences and the first one-way door; issue #142)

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

> c = (s²_e − (1 + 1/n) · s²_r) / (columns), used only when c > 0;
>
> SE² = (1 + 1/n) · s²_x̄ + c,

the spreads taken over **single shifts** (m columns) when m ≤ 16, and over **b = ⌈√m⌉
batches** of consecutive shifts (b columns) from m = 17, where b ≥ 5. When c ≤ 0 the plant
varies no more than the model, and the value is judged exactly as ADR-0037 §10 judges it,
`prediction_from_simulated`. When c > 0, `method` is `prediction_both_spreads`. "How the
procedure was chosen" gives the two rounds that led here; **the second round's declared
bounds were met by no candidate, so this rule is the review's and the owner summary's
trade-off, not the output of a declared rule.**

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
When the columns' means of d are independent of each other, E[c] is the extra Var(ȳ) they
cause: over single shifts that needs d independent from shift to shift; over batches, only
that its correlation dies out within a batch of about √m shifts.

**The price, both ways.** Estimating the plant's spread costs power, because c is above
zero by chance about half the time on a correct model, and then the interval widens;
fewer columns cost more (two batches of a short week leave c on one or two degrees of
freedom). Not estimating it, or estimating it over single shifts, costs the error rate
when the plant's extra variation runs in campaigns. No rule measured here keeps both.

The error rate (false `differs`, threshold 0, k = 1, α = 5 %) under the proposed rule,
stated in `error_rate.assumes` as a number:

| Shifts in J | Extra variation independent | correlated 0.5 between neighbours | correlated 0.8 |
| --- | --- | --- | --- |
| 2 | up to 13 % | up to 19 % | not measured |
| 3 | up to 7.4 % | up to 18 % | not measured |
| 4 to 16 | up to 5.7 % | up to 22 % | up to 46 % (measured at 9) |
| 17 or more | up to 4.1 % | up to 7.4 % | up to 19 % (measured at 29) |

(n = 10 and 30, the worst over the model's own shifts independent or correlated 0.5 or
0.8; `results.txt`.) ADR-0037 §10's rule gave 8 to 54 % with independent extra variation
and 14 to 82 % with correlated. `error_rate.assumes` gains, for a value judged
`prediction_both_spreads`: "the plant's variation beyond the model's is taken as
independent from shift to shift (between batches of about √m shifts, from 17 shifts); if
it runs in campaigns the error rate is higher: with m shifts, measured up to X % with
neighbouring shifts correlated 0.5 (Y % at 0.8)", X and Y from the row for m; where the
row says "not measured", the text says so ("(not measured at 0.8)"), and for m = 2:
"with two shifts the plant's spread rests on one degree of freedom: measured up to 13 %
even with independent shifts".

*Amended by ADR-0043:* with ν at least cols − 1 the rates are those of ADR-0043's "The
amended table": independent, 13 %, 7.4 %, 6.2 % and 5.4 % for 2, 3, 4 to 16 and 17 or
more shifts; correlated 0.5, 26 %, 21 %, 24 % and 8.9 %; correlated 0.8, 52 % (at 9) and
20 % (at 29); and a new column, the model's own shifts offsetting each other within a run
(lag-1 correlation −0.5; more when stronger, 13 % at −0.8 with 9 shifts) with
independent extra variation: 18 %, 8.8 %, 9 % and 6.7 %.
`error_rate.assumes` states them, with the offsetting case in words ("if the model's
shifts offset each other within a run (work carried from one shift to the next),
measured up to X % even with independent shifts"). The table above is kept for the
record.

The power cost (the plant as the model, its mean shifted by Δ per-shift standard
deviations, n = 10; `results.txt`, "rechoose"; the line's count predicted by
`the_line.py` from the line's own runs):

| Setting | ADR-0037 §10 | **Proposed** | S everywhere | B (first round) | V |
| --- | --- | --- | --- | --- | --- |
| m = 9, α/9, Δ = 2.0 | 95.7 % | **70.3 %** | 70.3 % | 57.6 % | 63.6 % |
| m = 9, α/9, Δ = 3.0 | 100.0 % | **91.8 %** | 91.8 % | 64.2 % | 79.3 % |
| m = 29, 1 %, Δ = 0.4 | 18.5 % | **10.5 %** | 12.5 % | 10.5 % | 11.2 % |
| m = 29, 1 %, Δ = 0.6 | 48.5 % | **28.8 %** | 38.8 % | 28.8 % | 33.9 % |
| `calendar_periods_find_a_wrong_cycle_time`, of 100 | 100 | **96** | 96 | 75 | 88 |
| `calendar_periods_keep_the_error_rate`, failed of 500 | 12 | **5** | 5 | 5 | 5 |

*Amended by ADR-0043:* with ν at least cols − 1, re-measured on new seeds: 89.1 %,
99.9 %, 12.2 % and 31.4 % (ADR-0037 §10 94.9 %, 100.0 %, 20.2 %, 47.1 %; this rule as
first written 70.4 %, 92.5 %, 11.3 %, 27.9 %), and the wrong cycle time predicted 100 of
100. The paragraph below describes the rule as first written.

So on a one-week line (9 compared shifts) the proposed rule finds a gap of two per-shift
standard deviations 70 % of the time where ADR-0037 §10 found it 96 %, and keeps the
asserted wrong-cycle-time test (96 predicted against its limit of 90); over 29 shifts at a
1 % level it finds a gap of 0.6 standard deviations 29 % of the time against 49 %, in
exchange for 7 % instead of 24 % false calls when the plant's extra variation runs in
campaigns.

**How the procedure was chosen.**

*First round* (the first revision). Fixed before the grid was run, in `simulate.py`'s
docstring: four candidates for c, each clipped at zero and with the floor below,
S (single shifts), B (batch means, b = ⌈√m⌉), M (the larger of S and B) and H (a Bartlett
lag window over ⌊4 (m/100)^(2/9)⌋ lags, Newey and West's rule, on both sides alike). H
was added after a smoke run of the constant-model table (200 cases a cell), before any run
of the grid. The grid: n = 10, m ∈ {9, 29}, the model's shifts independent or AR(1) 0.5,
and the plant as the model, or with extra variation of sd 1 or 3.5, independent or AR(1)
0.5 or 0.8 (28 cells, 4,000 cases each). The rule: the lowest worst error rate, ties by
the narrower median half-width under the model. It chose B (worst 17.9 %, against S
51.1 %, M 18.1 %, H 27.2 %), with M for 2 to 4 shifts. The second review showed that the
median half-width hid B's power loss: the_line.py then predicted 75 of 100 for the
wrong-cycle-time test (S 96, M 77, ADR-0037 §10 100), below its limit of 90, which may not
be loosened.

*Second round.* Fixed in its own commit (52d14fd), pushed before its run, with that
prediction already in its docstring. Candidates: S; the first choice; M; V, S with c
multiplied by 1 + 2ρ̂, ρ̂ the lag-1 autocorrelation of the plant's variation beyond the
model's over all m shifts, clipped to [0, 1]; B5, batch means from 5 batches (m ≥ 17) and S
below; B5V, the same with V below. Bounds: power at most 10 points below ADR-0037 §10's at
the four power cells above; false calls at most 7 % with independent extra variation; at
least 90 of 100 predicted for the wrong-cycle-time test. The choice: the lowest worst
false-call rate at correlation 0.5, ties by mean power.

| Candidate | Worst power loss | Worst false calls, independent | at correlation 0.5 | Wrong cycle time, predicted |
| --- | --- | --- | --- | --- |
| S | 25.3 points | 5.4 % | 24.1 % | 96 |
| first choice (B, M below 5) | 38.1 points | 5.8 % | 9.0 % | 75 |
| M | 46.7 points | 3.4 % | 9.6 % | 77 |
| V | 32.0 points | 4.4 % | 16.9 % | 88 |
| **B5** | 25.3 points | 5.1 % | 21.8 % (7.4 % from 17 shifts) | 96 |
| B5V | 32.0 points | 4.1 % | 16.9 % | 88 |

**No candidate met the power bound**: even S, which estimates c on the most degrees of
freedom, loses 25 points at m = 9, Δ = 2.0. The bound of 10 points was not reachable by any
rule that estimates the plant's spread from one week. Only S and B5 keep the
wrong-cycle-time test. Between them, B5 is proposed: they are the same rule below 17
shifts, and from 17 shifts B5 trades 10 points of power at the 1 % level for a third of the
false calls under campaigns (7.4 % against 24.1 %), which is the reality check's case (29
to 43 shifts, variation on the scale of a week). Choosing between S, B5 and the old rule's
power is the trade-off for the review and the owner's summary.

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
freedom, c the columns (m shifts up to 16, b batches from 17):

> ν = SE⁴ / [ ((1 + 1/n) s²_x̄)² / (n − 1) + (s²_e/c)² / (c − 1) + ((1 + 1/n) s²_r/c)² / ((n − 1)(c − 1)) ],

rounded down (as Welch's, ADR-0036 §7), at least 1. A term with a minus sign enters
Satterthwaite's denominator with its square, as here.

*Amended by ADR-0043:* **ν is never below cols − 1**, the degrees of freedom of the
plant's own spread. When c is a small difference of two large mean squares (the plant
varying about as the model does), the formula above falls to 1 or 2 and the interval
grew many times wider than either spread warrants: up to 27 times
`prediction_from_simulated`'s on a line compared against itself (issue #142).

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
- **Zero means zero within rounding**: a spread counts as zero when its standard deviation
  (not its variance), in the value's SI unit, is below 10⁻⁹ · max(1, |x̄|). The reality check's shares sum to 1 in floating point, and the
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
which single shifts miss and batch means count: these stretches have 29 to 43 shifts, so
the proposed rule takes batches. The held-out gap agrees, not shown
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
   max(z(1 − α/(2k)) / √m, 0.3). This is the case §2's rule handles only in part (from 17 shifts) or not at all.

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
hard to estimate from a few dozen values. **Below about 17 shifts it almost never fires**:
its cut is z(1 − α/(2k)) / √m, about 0.83 at m = 9 with k = 4, beyond what a lag-1
autocorrelation gap reaches in practice; there the error rates under campaigns of §2 are
the only statement. It is kept because it costs almost no false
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
bisection (ADR-0013, ADR-0014). No new dependency; the F quantile stays internal (the
judgement over shifts and its spreads are public, Decision 7).

## 4. A model that holds a value constant (answers (a))

When the model draws nothing, or when n ≥ 2 replications give the same value (§2's
"within rounding") in each shift of J, as a fixed break's `off` share does, the model says
nothing about how the shifts vary or depend on each other; the plant does. With m ≥ 2 and
s_e > 0 the value is judged on the plant's spread alone, over the same columns as §2:

> SE² = s²_e / (columns), (columns) − 1 degrees of freedom, `method` `measured_only`,

over single shifts up to 16 and over b = ⌈√m⌉ batches from 17. eⱼ = yⱼ − xⱼ is the plant
against the model's fixed value in each shift. This is ADR-0036 §7's `measured_only` row,
as over `every` periods; for independent normal columns it is an exact t interval.
Measured (n = 10, the plant's shifts correlated ρ between neighbours, `results.txt`):

| m | columns | independent | ρ = 0.5 | ρ = 0.8 |
| --- | --- | --- | --- | --- |
| 3 | shifts | 5.3 % | 13.2 % | 30.6 % |
| 9 | shifts | 5.1 % | 24.8 % | 52.6 % |
| 29 | batches | 4.7 % | 8.2 % | 19.9 % |

`error_rate.assumes` adds: "the model holds this value constant, so the measured shifts
are taken as independent (between batches of about √m shifts, from 17 shifts): measured
up to 25 % if neighbouring shifts are correlated 0.5 and 53 % at 0.8 below 17 shifts, 8 %
and 20 % from 17". It always comes with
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
(`--format json` on stdout) missed them. `taktsim-comparison/1` gains `warnings`, an
optional key of an open record (ADR-0024 §2): every warning the comparison gives
(`compare.not_shown_within`, `compare.measured_varies_more`, `compare.unequal_totals`), each
in the shape of the diagnostic stderr prints (ADR-0024 §9: code, path, message, `found`,
`allowed`, example), in the order stderr shows them: each value's in turn, then each
check's `compare.unequal_totals`. stderr keeps them too (*amended by ADR-0049 §5:* with
`--format json`; as text, the comparison's view says each warning, and stderr does not
repeat it).

## 7. What changes for a user

- Over calendar periods, a value whose plant varies more than the model gets a wider,
  honest interval (`prediction_both_spreads`); the price is power, about 25 points on a
  one-week line at the per-value level (§2's table), and a warning naming the ratio when the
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
   beyond the model's, c, when positive, over single shifts up to 16 shifts and over
   b = ⌈√m⌉ batches of consecutive shifts from 17 (§2), a trade-off between power and
   campaigns that no candidate settled within the declared bounds; method
   `prediction_both_spreads`; Satterthwaite's degrees of freedom, at least columns − 1
   (*amended by ADR-0043*); the half-width never
   below `prediction_from_simulated`'s, and the floor's `method` and degrees of freedom
   reported when it wins. With m = 1, n = 1 or c ≤ 0, ADR-0037 §10's rule unchanged.
2. The ratio q is shown as `gap.spread_ratio`; `compare.measured_varies_more` warns when q
   is beyond the F quantile at α/(2k) and at least 1.5, or when the plant's lag-1
   autocorrelation exceeds the model's beyond chance at α/(2k) and by 0.3 (§3).
3. A value the model holds constant (drawing nothing, or n ≥ 2 replications equal within
   rounding in every shift), against m ≥ 2 shifts that vary, is judged `measured_only` on
   the plant's spread over the same columns, with the warning (§4).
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
| `both_spreads_keep_the_error_rate` (taktsim-stats, statistics job, release) | coverage, seeded `Stream` | 2,000 cases each, n = 10, threshold 0, k = 1. The model's shifts AR(1) where named, applied to the replications and to the plant's model part w₀; the plant's extra variation d independent of it. **Asserted at most 140 of 2,000** (7 %: more than three standard errors above the measured worst of these cells, 5.1 % under the proposed rule): the plant as the model with independent shifts (m = 9, 29), AR(1) 0.5 (m = 9), a run effect (m = 9); extra sd 1 and 3.5, independent, at m = 9 and 29; a constant model against independent shifts (m = 9, 29). **Asserted at looser limits:** m = 3, extra sd 3.5 independent, at most 140 (7 %); m = 2, extra sd 3.5 independent, at most 320 (16 %). **Printed:** extra variation correlated 0.5 and 0.8 at m = 9 and 29; the model's shifts AR(1) 0.8 with extra sd 3.5 |
| `the_spread_warning_is_rare_under_the_model` (same job) | coverage | n = 10, k = 4: independent shifts, m = 9: at most 40 of 2,000 warn (α/k = 1.25 % plus three standard errors), asserted; extra sd 3.5, independent, at m = 9 and m = 29: at least 1,900 of 2,000 warn, asserted; the autocorrelation test's rates printed |
| unit tests of the judgement over shifts | unit, `rstest` | a hand case of c, SE, ν and h over single shifts and one over batches (m = 17 and 29); c ≤ 0 gives `prediction_from_simulated` bit for bit; m = 1 and n = 1 likewise (n = 1 `no_spread`); the floor reports its own ν and method; m = 16 takes single shifts and m = 17 batches; a constant model gives `measured_only`, and a constant model within rounding (s_x̄ ≈ 10⁻¹⁷) too; a constant plant against a constant, different model is `no_spread`; the two edge cases of §2 |
| `both_spreads_never_narrow_the_interval` | `proptest` | over random values, h is at least `prediction_from_simulated`'s |
| `f_quantiles` | reference | the internal F quantile against values computed independently with mpmath at 60 digits, as `t_quantiles.rs` does, its script in the test's header |
| `calendar_periods_keep_the_error_rate`, `calendar_periods_find_a_wrong_cycle_time` | coverage, rerun unchanged | at most 39 of 500 and at least 90 of 100, as ADR-0037 fixed them. `the_line.py` predicts 5 of 500 and 96 of 100 under the proposed rule (ADR-0037 §10: 12 and 100), from the line's own runs; the comparison's counts can differ by a case or two. A miss is reported |
| `b5_false_failures_stay_within_the_error_rate`, `b5_a_wrong_cycle_time_is_found` | coverage, rerun unchanged | every-period frames are untouched: the same counts as before |
| `one_calendar_case_reads_every_check` | unit | its method check accepts `prediction_both_spreads` beside `prediction_from_simulated` (an intended change) |
| `a_fixed_break_against_a_varying_plant_is_judged` | unit | the two-shift line against a week whose breaks vary by day: the weld's `off` share is judged `measured_only`, with `compare.measured_varies_more`, its assumption line and the warning in the document's `warnings` |
| `ignored_off_time_warns_of_unequal_totals` | unit | the two-shift checks with code 6 under `ignore_codes`: `compare.unequal_totals` names `off`; with code 6 under `states`, no warning |
| `the_reality_check_is_judged` (statistics job, once PR #126 has landed) | regression | the held-out stretch, seeds 1 to 30: no value `not_judged`; good pieces `prediction_both_spreads` with `spread_ratio` between 3 and 4 and the warning; the extruder's `off` `measured_only` |

*Amended by ADR-0043:* the hand cases' ν and h follow ν ≥ cols − 1;
`both_spreads_keep_the_error_rate` keeps its cells and limits and prints one more cell
(the model's shifts AR(1) −0.5, extra sd 1, m = 9); `both_spreads_stay_narrow_under_the_model`
asserts the interval's width when the plant is the model; the reality check's test checks
the new assumption text.

The schemas (`taktsim-comparison/1` gains `gap.spread_ratio` and `warnings`; `describe`
lists the two warnings) are regenerated in the same pull request as the code.

*Settled by the code in PR #128*, where the text above leaves a choice:

- **Where the two coverage tests of `taktsim-stats` run:** in the ordinary test jobs, on
  every target, not the statistics job. They are arithmetic only (about two seconds in a
  debug build), and the statistics job's list is a gate file (`ci/`). Their cells, sizes
  and limits are as declared above; their seeds (42,000 and 45,000 onward) were fixed in
  the test before its first run.
- **`the_reality_check_is_judged`** runs in the ordinary test jobs, beside the reality
  check's own tests in `taktsim-cli`, over the held-out stretch's first week (five
  shifts) with seeds 1 to 3, not the whole stretch with 30 seeds. The whole stretch takes
  about seven minutes in a debug build, and the statistics job's list is a gate file.
  Its checks are those above, except that the spread ratio is asserted above 2.5 rather
  than between 3 and 4: this week gives 3.62. The whole stretch with 30 seeds was run on
  the code by hand: ratio 3.45, as in the table above, and the extruder's `off`
  `measured_only` with the warning.
- **`describe` lists warnings** in a new key of each command, `warning_types`, beside
  `exit_codes`: `compare` gives `compare.not_shown_within`,
  `compare.measured_varies_more` and `compare.unequal_totals`; `run`, `what-if` and
  `store remove` list theirs too.
- **The beta module** (`beta.rs`) holds the continued fraction that `StudentT` had. The
  Clopper–Pearson interval of M15b (PR #120), which used it from `StudentT`, now calls
  the module; the code is the same, so its values do not change.
- **The judgement over shifts in `taktsim-stats`** is `judge_over_shifts`, with
  `basis_over_shifts` for k, `Shifts` (the replications' rows over J, or a model's exact
  values), and `ShiftSpread`, which holds both spreads, the ratio, the lag-1
  autocorrelations and the two tests, from `Judgement::spread`. A ragged table is
  refused with a new error, `StatsError::UnequalLengths`.
- **A constant model against a plant equal to it within rounding in every shift** (the
  plant's spread zero and the gap below 10⁻⁹ · max(1, |x̄|)) agrees with no interval, as
  the same number everywhere does; a constant plant at another value is `no_spread`.
- **"Ignored codes hold rows"** is read as "hold time": the seconds in ignored codes over
  the compared periods are above zero.

## Consequences

- A real plant's week can pass `compare` with a model that has fixed breaks, and the
  interval it prints is honest about the plant's own spread, including variation on the
  scale of a week.
- The user learns when the model misses variation the plant has, with a number.
- Over few shifts, or when the plant's extra variation runs in campaigns (below 17
  shifts, any campaign; from 17, campaigns longer than the batches), the stated error
  rate is approximate, and the document says by how much.
- `compare` over calendar periods gives wider intervals on noisy plants, so more values
  "agree, not shown within" their thresholds: A's accepted cost, flagged as before.
- **The power cost, as numbers** (§2): on a one-week line (9 shifts, per-value level
  α/9) a gap of two per-shift standard deviations is found 70 % of the time instead of
  96 %, three standard deviations 92 % instead of 100 %; the line's wrong weld cycle is
  predicted found in 96 of 100 cases instead of 100. Over 29 shifts at 1 %, a gap of 0.6
  standard deviations is found 29 % of the time instead of 49 % (39 % had single shifts
  been kept there, at 24 % false calls under campaigns instead of 7 %). These belong in the
  milestone summary to the owner. *Amended by ADR-0043:* with ν at least cols − 1, 89 %
  instead of 70 % at two standard deviations on a one-week line, 31 % instead of 28 % at
  0.6 over 29 shifts, the weld's cycle predicted found in 100 of 100.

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
| The rule over shifts: c over single shifts up to 16 and ⌈√m⌉ batches from 17, clipped at zero, the half-width never below `prediction_from_simulated`'s, Satterthwaite's ν (at least columns − 1, *amended by ADR-0043*); `measured_only` over the same columns for a constant model value; the edge cases; zero within 10⁻⁹; the assumptions in `error_rate.assumes`, with their numbers | what taktsim claims over calendar periods | every comparison over a calendar changes its verdicts | `both_spreads_keep_the_error_rate`, `calendar_periods_keep_the_error_rate`, the unit tests |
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

The second review (CHANGES NEEDED) found that batch means lose much power when c is above
zero by chance on few batches (m = 9: 66 % against the old rule's 100 % at a shift of 3),
which the median-width tie-break hid, and that the asserted wrong-cycle-time test was at
risk. `the_line.py` predicted it at 75 of 100 under the first choice. A second round of
candidates, bounds and rule was committed before it ran (52d14fd); no candidate met its
power bound, and the ADR now proposes B5 (single shifts up to 16, batches from 17), with
the power cost as numbers in §2 and "Consequences" and the choice left to the review and
the owner's summary. Also: `warnings` reuses the stderr diagnostic's shape, and the 10⁻⁹
rule applies to standard deviations in SI units.

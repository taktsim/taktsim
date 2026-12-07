# ADR-0042: `compare` over shifts: both spreads, and the guards

- Status: proposed (accepted by review when its pull request merges)
- Date: 2026-12-07
- Blocks: the code that follows it (M16's `compare` over calendar periods, after PR #123);
  M18 and M19 build on a `compare` that a real plant can pass
- Amends: ADR-0036 §3 (`ignore_codes`), §7 (the methods, the assumptions); ADR-0037 §10
  (the rule over shifts, the measured side's statement, a model that draws nothing)
- Spec: §2 principles 2, 3 and 4; ADR-0007 (Bonferroni over a suite), ADR-0014
  (`StudentT`), ADR-0025 §6 (a standard error of zero is no certainty), ADR-0027 §6
  (t intervals over skewed values), ADR-0036 §3, §5, §7, §14 (B5) and question 1, ADR-0037
  §10; the v0.2 reality check (`docs/reality-check-v0.2.md`, PR #126) and its review

## Why acceptance by review

How `compare` computes an interval, which warnings it gives and when, and the names they
carry are engineering decisions (CLAUDE.md, "Roles"). The rule stays the one the owner
chose in ADR-0036's question 1, A, "fail only when the gap is clearly bigger than allowed
... after allowing for the uncertainty on both sides", and its sub-answer, "Warning is
enough": this ADR makes the interval include the plant's uncertainty, which A asks for and
ADR-0037 §10 left to the model, and every new item is a warning. "The owner's answer to
question 1" below checks it point by point.

## Context

The v0.2 reality check ran `compare` on a heavy-clay brick line over three stretches of
29 to 43 daily shifts, 30 replications each, over `periods: {calendar: one-shift}`. Its
review (PR #126, answers 3(a) to 3(c)) found three engineering faults, all in what ADR-0037
§10 built on ADR-0036 §7:

**(a) A value the model holds constant cannot be judged.** ADR-0037 §10 judges the plant's
mean over the compared shifts, ȳ, as one more draw of the replications' means x̄ᵢ:
`prediction_from_simulated`, s_x̄ · √(1 + 1/n). The extruder's planned time off is a fixed
break in the model, so all 30 replications give exactly 5.05 %, s_x̄ = 0, and the value is
`not_judged`, `no_spread`. A value not judged fails the comparison (exit 5), so every model
with a fixed break that maps a code to `off` fails, though the plant measured that share
over 29 shifts with a spread of its own. Over `every` periods the same model is judged
(Welch, which then rests on the measured spread alone); only the calendar path refuses.

**(b) The interval assumes the plant varies as the model does, and nothing checks it.** For
good pieces per second the plant's spread from one shift to the next was 3.4 to 4.2 times
the model's (product mix: the plant's products run at very different speeds, the model has
one cycle time). The interval came from the model alone, so it was about ±5 % at 98.75 %
where the plant's own spread gives about ±14 % at 95 % (±19 % at 98.75 %). The stated
error rate did not hold for that value, and nothing said so. That breaks principle 4: a
result without a true accuracy statement is not a result.

**(c) `ignore_codes` can compare shares over unequal totals.** Moving code 6 (planned time
off) from `states` to `ignore_codes` made the comparison pass: the measured shares became
shares of the time without code 6, while the model's shares still included its 5 % `off`.
The plant's running share rose from 68.7 % to 73.0 % and the model's stayed at 72.2 %: a
pass on unequal totals.

(a) is what pushed the user to (c): with (a) fixed, a planned stop belongs in `states`.

## 1. Notation

Over the compared shifts J of one value (ADR-0037 §10), m = |J| shifts and n replications,
those with a value defined in every shift of J (the others are dropped and counted, as now):

- xᵢⱼ: replication i's value in shift j; yⱼ: the plant's value in shift j.
- x̄ᵢ = mean over j of xᵢⱼ (a replication's mean over J); x̄·ⱼ = mean over i of xᵢⱼ (the
  model's mean in shift j); x̄ = the grand mean.
- s²_x̄ = Σᵢ (x̄ᵢ − x̄)² / (n − 1): the spread of the replications' means, as now.
- s²_r = Σᵢⱼ (xᵢⱼ − x̄ᵢ − x̄·ⱼ + x̄)² / ((n − 1)(m − 1)): the model's spread from shift to
  shift within a replication, after each shift's own level (the interaction mean square).
- eⱼ = yⱼ − x̄·ⱼ, and s²_e = Σⱼ (eⱼ − ē)² / (m − 1): the plant's spread from shift to shift
  around the model's shift levels.
- D = ȳ − x̄ = ē: the gap (ADR-0036 §7 writes it simulated minus measured; the sign
  changes nothing below).

## 2. Both spreads (answers (b))

**What is wrong with the model's spread alone.** ADR-0037 §10 is right that a shift
inherits the one before it, so the shifts of a week are not independent and Var(ȳ) cannot
be s²_y / m. It takes Var(ȳ) from the replications instead: Var(ȳ) = Var(x̄ᵢ) when the plant
is one more run of the model. That is exact under the model, and silent when the plant
varies more, which is the case (b) found.

**The rule.** With m ≥ 2 shifts in J:

> V̂(ȳ) = s²_x̄ + c,  c = (s²_e − (1 + 1/n) · s²_r) / m,  used only when c > 0.
>
> SE² = s²_x̄ / n + V̂(ȳ) = (1 + 1/n) · s²_x̄ + c.

When c ≤ 0 the plant varies no more than the model, and the value is judged exactly as
ADR-0037 §10 judges it, `prediction_from_simulated`. When c > 0, `method` is
`prediction_both_spreads`.

**Why the dependence argument stays sound.** Let each replication's values over J be
μ + wᵢ, with wᵢ independent between replications and any covariance Σ between the shifts of
one replication, the dependence ADR-0037 §10 worries about; and let the plant be
μ + w₀ + d, with d the plant's variation beyond the model's. With C the centring over
shifts (I − 11ᵀ/m):

- E[s²_r] = tr(CΣC) / (m − 1), from the replications;
- E[s²_e] = (1 + 1/n) · tr(CΣC) / (m − 1) + tr(C Cov(d) C) / (m − 1), since
  eⱼ = w₀ⱼ + dⱼ − w̄·ⱼ and w̄·ⱼ carries Σ/n.

So E[c] = tr(C Cov(d) C) / (m(m − 1)) **for any Σ**: the within-week dependence cancels,
because both spreads are estimated the same way, over shifts within a week, with the same
bias. Under the model (d = 0), E[c] = 0 and the interval is ADR-0037 §10's on average. When
the plant's extra variation is independent from shift to shift with variance δ², E[c] =
δ²/m, exactly the extra Var(ȳ) it causes. The dependence between shifts is still taken
from the replications (s²_x̄); only the size of the plant's extra spread comes from the
plant. The one new assumption, written into `error_rate.assumes` when the method is used:
**the plant's variation beyond the model's is independent from shift to shift.** A
variation that runs in campaigns over several days is understated; nothing in one stretch
of data can tell.

**Why c is used only when positive, and the interval never narrower than before.** With
few shifts, s²_e rests on m − 1 degrees of freedom and is often small by chance; letting c
go negative made the interval narrower than the model's own and the error rate rose to
15 % at m = 2 and 12 % at m = 3 in the simulations below. Clipping at zero means the plant
can widen the interval, never narrow it. And so that no case of the existing tests can
fail more often, **the half-width is at least that of `prediction_from_simulated`**:

> h = max( t(ν, 1 − α/2k) · SE,  t(n − 1, 1 − α/2k) · s_x̄ · √(1 + 1/n) ).

**Degrees of freedom.** Satterthwaite over the three estimated terms of SE²,
(1 + 1/n) s²_x̄ on n − 1, s²_e/m on m − 1 and (1 + 1/n) s²_r/m on (n − 1)(m − 1) degrees of
freedom:

> ν = SE⁴ / [ ((1 + 1/n) s²_x̄)² / (n − 1) + (s²_e/m)² / (m − 1) + ((1 + 1/n) s²_r/m)² / ((n − 1)(m − 1)) ],

rounded down (as Welch's, ADR-0036 §7), at least 1. A term with a minus sign enters
Satterthwaite's denominator with its square, as here. Dropping the third term or capping ν
at n − 1 changed the error rates below by under one point; capping made the large-m cases
needlessly conservative (2.7 % for 5 %), so neither is used.

**One shift** (m = 1): s²_e does not exist, and the rule is ADR-0037 §10's, unchanged.

**Measured.** Error rate, threshold 0, k = 1, α = 5 %, n = 10 replications, a model with a
shift-to-shift spread of 1 and a level that alternates by shift; 4,000 to 20,000 cases per
row, a pure-standard-library Python simulation of the rule as written (without the `max`
above, which can only lower the rates). "Run effect": each replication and the plant draw a
common level, standard deviation 0.5. "AR(1) ρ": shifts within a run correlated with ρ
between neighbours. "Extra δ": the plant adds independent variation δ per shift, a spread
ratio (§3) of about √(1 + δ²).

| Plant | m | ADR-0037 §10 | This rule |
| --- | --- | --- | --- |
| the model, independent shifts | 3 / 9 / 29 | 4.9 / 4.9 / 5.4 % | 3.1 / 2.7 / 3.8 % |
| the model, AR(1) ρ = 0.8 | 9 / 29 | 5.1 / 5.0 % | 4.7 / 4.9 % |
| the model, run effect | 9 / 29 | 4.9 / 4.6 % | 4.2 / 4.5 % |
| extra δ = 1 (ratio ≈ 1.4) | 9 / 29 | 13.3 / 14.3 % | 3.3 / 4.5 % |
| extra δ = 3.5 (ratio ≈ 3.6) | 3 / 9 / 29 | 52.8 / 53.1 / 53.9 % | 4.7 / 4.6 / 4.8 % |
| extra δ = 3.5, AR(1) ρ = 0.8 | 9 / 29 | 23.4 / 18.7 % | 4.9 / 4.9 % |
| extra δ = 3.5, AR(1) ρ = 0.8 | 3 | 36.0 % | 5.9 % |
| extra δ = 3.5 | 2 | 53.9 % | 12.4 % |
| extra δ = 3.5, n = 30 | 2 / 3 | 57.2 / 57.6 % | 13.3 / 5.6 % |

Under the model the new rule is a little conservative with few shifts (it never narrows);
with a plant that varies more it brings the error rate from up to 54 % back to the stated
5 % from about 5 shifts on. **The limit, stated:** with 2 shifts the plant's spread rests on
one degree of freedom and the error rate can reach about 13 %; with 3 shifts up to about
7.5 % (n = 30, ρ = 0.8, δ = 3.5). With m = 2, `error_rate.assumes` adds: "with two shifts the plant's spread rests on one
degree of freedom, so the stated error rate is approximate". Below the old rule's error
rate in every row, so it is strictly better than what ships today; the document says what
it cannot promise.

**The reality check under this rule** (held-out weeks, good pieces, m = 29, n = 30):
s_e ≈ 0.41, s_r ≈ 0.11 pieces/s, so c ≈ (0.168 − 1.03 · 0.012)/29 ≈ 0.0053 against
(1 + 1/n) s²_x̄ ≈ 0.0004; SE ≈ 0.076, ν ≈ 28, h ≈ 0.20 pieces/s (about ±19 % at 98.75 %,
±14 % at 95 %, the report's own estimate). The gap of +0.8 % agrees, not shown within 5 %,
with its warning: the honest statement the report asked for.

## 3. The spread warning (answers (b), the part an interval cannot)

The interval is now right when the plant varies more; but a plant that varies 3.7 times as
much as the model from shift to shift says the model is missing a source of variation (a
product mix, breaks of varying length, staffing). That is a finding about the model, and
the user should hear it. It is a warning, not a verdict: the claim of §2 holds either way.

**The ratio.** q = √( s²_e / ((1 + 1/n) · s²_r) ): the plant's shift-to-shift spread over
the model's, each around the model's shift levels. It is shown with every value judged
over m ≥ 2 shifts with s²_r > 0, as the gap's `spread_ratio` (a new optional field of
`taktsim-comparison/1`'s `gap`). Under the model, q² follows F(m − 1, (n − 1)(m − 1)) for
independent normal shifts.

**When it warns.** `compare.measured_varies_more`, a warning line on stderr (as
`compare.not_shown_within`), when both:

1. q² > F⁻¹(1 − α/k; m − 1, (n − 1)(m − 1)), at the comparison's own per-value level
   α/k: not chance, at the level the verdicts use; and
2. q ≥ 1.5: the plant's shift-to-shift variance at least 2.25 times the model's, a model
   missing more than half the variation the plant shows.

The F test alone would warn on small, harmless excesses once m is large (at m = 29 its cut
is a ratio of 1.33), and it relies on independent shifts: with neighbouring shifts
correlated at 0.8 it warned on a correct model 15 % of the time at 5 %, 10 % at 1.25 %. The
floor of 1.5 brings that down and keeps the warning for what matters. Measured, n = 10,
k = 4 (α/k = 1.25 %), 6,000 cases a cell, the share of comparisons that warn:

| m | the model, independent | the model, AR(1) ρ = 0.8 | ratio ≈ 1.4 | ≈ 1.8 | ≈ 2.2 | ≈ 3.6 |
| --- | --- | --- | --- | --- | --- | --- |
| 3 | 1.4 % | 1.7 % | 7.5 % | 18 % | 31 % | 62 % |
| 9 | 1.2 % | 5.2 % | 21 % | 54 % | 79 % | 99 % |
| 29 | 0.1 % | 3.7 % | 23 % | 83 % | 99 % | 100 % |

The reality check's good pieces (q ≈ 3.7, m = 29 to 43) warn; its stop shares (1 to 2.3)
warn only where the excess is both large and clear.

**The message** gives the value, q, both spreads and the fix: "throughput(packed): the
measured shifts vary 3.7 times as much as the model's (0.41 against 0.11 pieces/s per
shift); the interval allows for it, but the model is missing a source of variation: model
it (a product mix, a varying stop), or compare a stretch where it is constant". Its path is
the check's, `found` the ratio, `allowed` "a ratio below 1.5, or within chance".

**The F quantile.** `taktsim-stats` has the regularized incomplete beta inside
`StudentT`; it moves to a module of its own, and an internal F quantile uses it, by the
same deterministic bisection and `libm` as `StudentT` (ADR-0013, ADR-0014). Nothing new
becomes public but `spread_ratio` on the judgement.

## 4. A model that holds a value constant (answers (a))

When every replication gives the same value in each shift of J (a fixed break's `off`
share, or a model that draws nothing, ADR-0037 §10's "no spread" case), the model says
nothing about how the shifts vary or depend on each other; the plant does. With m ≥ 2 and
s_e > 0 the value is judged on the plant's spread alone:

> SE = s_e / √m, m − 1 degrees of freedom, `method` `measured_only`,

with eⱼ = yⱼ − xⱼ the plant against the model's fixed value in each shift. This is
ADR-0036 §7's `measured_only` row, as over `every` periods; it is the exact one-sample
t interval for independent normal shifts. `error_rate.assumes` adds: "the model holds this
value constant, so the measured shifts are taken as independent of each other". It always
comes with `compare.measured_varies_more`, its text saying instead that "the model holds
this value constant (5.05 % in every replication) while the measured shifts vary (spread
0.9 % per shift)", and the fix: model what varies, or accept the value as judged on the
plant's spread.

What stays `not_judged`: one shift (m = 1, nothing to estimate a spread from); a plant that
also gives one value in every shift but differs from the model (a standard error of zero
is no certainty, ADR-0025 §6); and every case ADR-0036 §7 already lists. A value equal on
both sides in every shift stays `agrees`, `no_variation_observed`, as now.

So the reality check's fixed break is judged: 5.05 % against the plant's 5.7 %, over 29
shifts, and the comparison no longer fails for a value nothing could judge.

## 5. `ignore_codes` and unequal totals (answers (c))

**What the shares mean.** Every code the plant records is in `states` or in
`ignore_codes` (ADR-0036 §3), so without `ignore_codes` both sides' shares are shares of
the whole time: a model state named by no code is not compared, and its time shows as a
gap in the code the plant records it under, which `compare` judges. Totals are unequal only
when `ignore_codes` takes time out of the plant's side while the model has a state for that
time. `compare` cannot know what a plant's code means, but it can see the symptom.

**The guard.** For a state-share check whose ignored codes hold rows in the compared
periods, `compare` gives the warning `compare.unequal_totals` when a state of the
component named by no code has a mean share above zero over the compared periods across
the replications. The message names the states and their shares, and the fix: "the
measured shares leave out the time of the ignored codes (9: no production scheduled), but
the model's include `off` (5.05 %), named by no code, so the shares compare over unequal
totals and the stated error rate does not cover them; if an ignored code is the plant's
record of `off`, map it under `states`". The path is the check's `ignore_codes`.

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

## 6. What changes for a user

- Over calendar periods, a value whose plant varies more than the model gets a wider,
  honest interval (`prediction_both_spreads`), and a warning naming the ratio when the
  excess is large and clear. A value the model holds constant is judged on the plant's
  spread (`measured_only`), with a warning. `gap.spread_ratio` shows the ratio.
- With `ignore_codes`, a model state named by no code that holds time is named in a
  warning.
- Over `every` periods nothing changes: the rule there already uses both sides' spreads
  (Welch), and B5's counts stay the same.

## The owner's answer to question 1 (ADR-0036)

- **"A: clearly beyond ... allowing for the uncertainty on both sides."** §2 makes the
  interval include the plant's uncertainty where ADR-0037 §10 used the model's alone; the
  verdicts stay `differs` only beyond threshold plus half-width. More faithful to A, not a
  change of it.
- **"A model within its threshold is wrongly failed at most once in 20."** That claim did
  not hold over calendar periods when the plant varied more (up to 54 % in §2's table); it
  holds again, with the limit at 2 to 4 shifts stated in the document.
- **"Warning is enough."** The two new items, `compare.measured_varies_more` and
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

1. Over calendar periods with m ≥ 2, the standard error adds the plant's spread beyond the
   model's, c, when positive (§2); method `prediction_both_spreads`; Satterthwaite's
   degrees of freedom; the half-width never below `prediction_from_simulated`'s. With
   m = 1 or c ≤ 0, ADR-0037 §10's rule unchanged.
2. The ratio q is shown as `gap.spread_ratio`; `compare.measured_varies_more` warns when q
   is beyond the F quantile at α/k and at least 1.5 (§3).
3. A value the model holds constant, against m ≥ 2 shifts that vary, is judged
   `measured_only` on the plant's spread, with the warning (§4).
4. `compare.unequal_totals` warns when ignored codes hold rows and a state named by no code
   holds time (§5).
5. `error_rate.assumes` gains the lines of §2 and §4 when their methods are used.
6. `taktsim_stats` gains the judgement over shifts beside `judge` (the values per
   replication over J and the plant's values over J in, a `Judgement` with its
   `spread_ratio` out), so `compare` in the CLI and a future Python client share it
   (ADR-0019); the incomplete beta moves to a module of its own.

## Tests

Fixed here, before the first run; a miss is a finding reported in the pull request, never
a reason to change a seed or a limit.

| Test | Kind | What it proves |
| --- | --- | --- |
| `both_spreads_keep_the_error_rate` (taktsim-stats, statistics job, release) | coverage, seeded `Stream` | 2,000 cases each, n = 10, threshold 0, k = 1: the plant as the model with independent shifts (m = 9, 29), AR(1) ρ = 0.5 (m = 9), a run effect (m = 9); with extra δ = 1 and δ = 3.5 at m = 9 and 29 (AR(1) ρ = 0.5); a constant model against independent shifts (m = 9, 29). Each fails at most 129 of 2,000 (5 % plus three standard errors). Printed with looser limits, the stated approximation: m = 3, ρ = 0.5, δ = 3.5 at most 160 (8 %); m = 2, δ = 3.5 at most 300 (15 %) |
| `the_spread_warning_is_rare_under_the_model` (same job) | coverage | n = 10, k = 4: independent shifts, m = 9: at most 40 of 2,000 warn (1.25 % plus three standard errors); δ = 3.5 at m = 9 and m = 29: at least 1,900 of 2,000 warn |
| unit tests of the judgement over shifts | unit, `rstest` | a hand case of c, SE, ν and h; c ≤ 0 gives `prediction_from_simulated` bit for bit; m = 1 likewise; a constant model gives `measured_only`; a constant plant against a constant, different model is `no_spread` |
| `both_spreads_never_narrow_the_interval` | `proptest` | over random values, h is at least `prediction_from_simulated`'s |
| `calendar_periods_keep_the_error_rate`, `calendar_periods_find_a_wrong_cycle_time` | coverage, rerun unchanged | at most 39 of 500 and at least 90 of 100, as ADR-0037 fixed them |
| `b5_false_failures_stay_within_the_error_rate`, `b5_a_wrong_cycle_time_is_found` | coverage, rerun unchanged | every-period frames are untouched: the same counts as before |
| `one_calendar_case_reads_every_check` | unit | its method check accepts `prediction_both_spreads` beside `prediction_from_simulated` (an intended change) |
| `a_fixed_break_against_a_varying_plant_is_judged` | unit | the two-shift line against a week whose breaks vary by day: the weld's `off` share is judged `measured_only`, with `compare.measured_varies_more` and its assumption line |
| `ignored_off_time_warns_of_unequal_totals` | unit | the two-shift checks with code 6 under `ignore_codes`: `compare.unequal_totals` names `off`; with code 6 under `states`, no warning |
| `the_reality_check_is_judged` (statistics job, once PR #126 has landed) | regression | the held-out stretch, seeds 1 to 30: no value `not_judged`; good pieces `prediction_both_spreads` with `spread_ratio` between 3 and 4.5 and the warning; the extruder's `off` `measured_only` |

The schemas (`taktsim-comparison/1` gains `gap.spread_ratio`; `describe` lists the two
warnings) are regenerated in the same pull request as the code.

## Consequences

- A real plant's week can pass `compare` with a model that has fixed breaks, and the
  interval it prints is honest about the plant's own spread.
- The user learns when the model misses variation the plant has, with a number.
- Over few shifts the stated error rate is approximate, and the document says so.
- `compare` over calendar periods gives wider intervals on noisy plants, so more values
  "agree, not shown within" their thresholds: A's accepted cost, flagged as before.

## Amendments

Written where they belong, marked "Amended by ADR-0042", in this pull request:

1. **ADR-0036 §3**, `ignore_codes`: the warning `compare.unequal_totals` (§5).
2. **ADR-0036 §7**, the methods: over calendar periods, `prediction_both_spreads`, and
   `measured_only` for a value the model holds constant; the assumptions they add.
3. **ADR-0037 §10**, the rule over shifts: both spreads (§2), the ratio and its warning
   (§3), a model without spread against varying shifts (§4), and the measured side's
   statement.

## One-way doors

None ships before the v0.2 release; the cost below is after it.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| The rule over shifts: c clipped at zero, the half-width never below `prediction_from_simulated`'s, Satterthwaite's ν; `measured_only` for a constant model value; the assumptions in `error_rate.assumes` | what taktsim claims over calendar periods | every comparison over a calendar changes its verdicts | `both_spreads_keep_the_error_rate`, `calendar_periods_keep_the_error_rate`, the unit tests |
| The method word `prediction_both_spreads` | every reader of `gap.method` | a comparison format change | CLI snapshots, schema freshness |
| `gap.spread_ratio`, its definition | every reader of the comparison document | a comparison format change | schema freshness, unit tests |
| The warning names `compare.measured_varies_more` and `compare.unequal_totals`, their paths | every script and agent that reads warnings | semver major (ADR-0019) | `describe_is_fresh`, the unit tests |
| The warning's thresholds (α/k, 1.5) and the guard's condition | when a user is warned | none: a warning can be tuned | `the_spread_warning_is_rare_under_the_model` |
| The judgement over shifts in `taktsim-stats`, `Judgement::spread_ratio` | every client of the crate | semver of `taktsim-stats` | doc tests |

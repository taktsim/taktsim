# ADR-0043: `compare` over shifts: a floor under the degrees of freedom

- Status: proposed (accepted by review when its pull request merges)
- Date: 2026-12-08
- Issue: #142
- Amends: ADR-0042 §2 (the degrees of freedom, the error-rate table, the power table),
  its Decision 1, Tests, Consequences and one-way doors; ADR-0037 §10 and ADR-0036 §7 (the
  lines ADR-0042 wrote there); the text of `error_rate.assumes` for `prediction_both_spreads`
- Spec: §2 principle 4; ADR-0036 §7 and question 1; ADR-0042 §2
- Evidence: `benchmarks/statistics/adr-0043/`: `simulate.py` (the candidates, cells and
  rule, committed and pushed before any run: 78c924a, first pushed as 69ca0d4 before a
  rebase onto `main`), `packing_line.py` and `packing_line.yaml`
  (a line run against itself), and their output, `results.txt`

## Why acceptance by review

How `compare` computes an interval is an engineering decision (CLAUDE.md, "Roles"). The
rule stays the one the owner chose in ADR-0036's question 1, A: "fail only when the gap is
clearly bigger than allowed ... after allowing for the uncertainty on both sides". This ADR
narrows an interval that was many times wider than the uncertainty on both sides, and
states, as numbers, the error rates where the new rule is approximate.

## Context

ADR-0042 §2 judges a value over m ≥ 2 calendar shifts with both spreads:

> c = (s²_e − (1 + 1/n) s²_r) / cols, used when c > 0; SE² = (1 + 1/n) s²_x̄ + c,

on Satterthwaite's degrees of freedom ν, the half-width never below ADR-0037 §10's
(`prediction_from_simulated`, "old" below). ADR-0042 §1 defines the notation; cols is the
number of columns (m single shifts up to 16, ⌈√m⌉ batches from 17).

**The defect (issue #142).** When the plant varies about as the model does, c is a small
difference of two large mean squares, and positive about half the time by chance. ν then
rests on the squares of those mean squares, not on their small difference: the term
(s²_e/cols)² / (cols − 1) in Satterthwaite's denominator can be many times SE⁴, and ν falls
to 1 or 2. At the per-value level of a suite (99.6 % for six values), t(1) is about 76, so
the interval explodes exactly when the model is right. It is worst when the replications'
means vary little against the shifts (s²_x̄ small beside s²_r / cols), for example when a
run's shifts offset each other: work carried from one shift to the next makes neighbouring
shifts negatively correlated, and a run's mean steadier than its shifts.

Found on a packing line (`packing_line.yaml`: a press with breakdowns, a buffer of eight,
a packer; nine day shifts) compared against one more run of itself: the press's down share
got a half-width of 0.65 for a value near 0.03, 27 times ADR-0037 §10's; ν = 1 with
s²_e / ((1 + 1/n) s²_r) = 1.15. That line's shifts are not negatively correlated: the
lag-1 autocorrelation of the model's residuals averages −0.105 over its values, against
−0.125 expected for independent shifts over nine columns. Its collapse is the chance case,
which needs no correlation at all.

ADR-0042's tests counted false calls only, which a wide interval never makes, so nothing
saw it. A too-wide interval costs power: "agrees, not shown within" where a real gap
exists, and an accuracy statement that says less than the data do (principle 4).

## Decision

1. **ν is never below cols − 1.** With c > 0, the degrees of freedom are
   max(Satterthwaite's ν, cols − 1); everything else in ADR-0042 §2 stays as it is: c,
   SE², the columns, the floor at ADR-0037 §10's half-width and the report of the floor's
   own method and ν when it wins, the edge cases.
2. **`error_rate.assumes`** for a value judged `prediction_both_spreads` states the
   amended rates under campaigns (§"The amended table") and adds: "if the model's shifts
   offset each other within a run (work carried from one shift to the next), measured up
   to X % even with independent shifts (lag-1 correlation −0.5; more when stronger, e.g.
   13 % at −0.8 with 9 shifts)", X from the row for m; with two shifts, one clause with
   ADR-0042's 13 % (§"The amended table").
3. **A width test** joins the coverage suite: under the plant as the model, the
   half-width over ADR-0037 §10's at most 1.5 at the median and 3 at the 95th percentile,
   in every cell, so this class of defect cannot come back unseen.

cols − 1 is the degrees of freedom of the plant's own spread s²_e, the term that makes c
positive. The floor says that the interval is never less certain than its measured part
alone. It is an approximation, chosen on the numbers below; the known better one is the
modified large-sample interval of Graybill and Wang (1980), made for a linear combination
of mean squares with a negative coefficient, which is exactly SE². It is more involved
and left for a later refinement (an issue the lead session files).

## How the rule was chosen

Fixed in `simulate.py`'s docstring and pushed before any run (78c924a; first pushed as
69ca0d4, the same content, before a rebase onto `main`).

**Candidates** (for a model that is not constant, n ≥ 2, m ≥ 2):

- **A42**: ADR-0042 as it is.
- **G10, G25**: A42 only when the F test on the spread ratio passes at one-sided 10 % or
  25 %; otherwise old.
- **Fn**: A42 with ν ≥ n − 1. **Fc**: A42 with ν ≥ cols − 1.
- **D**: per-column differences dⱼ = yⱼ − x̄·ⱼ, SE² = s²_d / cols on cols − 1, never below
  old. Var(dⱼ) holds both spreads without a subtraction. **Its blind spot:** the plant's
  run effect a₀ and the replications' mean effect ā are the same in every column, so the
  dⱼ are positively equicorrelated through a₀ − ā, and s²_d, taken around their mean, does
  not see that common part, while Var(D) = (1 + 1/n) σ²_a + (σ²_δ + (1 + 1/n) σ²_u) / m
  for independent columns. The run part reaches D only through the floor, old, whose
  s²_x̄ holds σ²_a + σ²_u / m.
- **Dr**: D plus the run part, SE² = s²_d / cols + (1 + 1/n) max(0, s²_x̄ − s²_r / cols).

**Cells** (n = 10, 4,000 cases each, 5 %, k = 1): m ∈ {9, 29} × the model's shifts AR(1)
ρ ∈ {−0.5, 0, 0.5} × a run effect of sd 0 or 0.3, each with the plant as the model and
with extra variation of sd 1 or 3.5, independent or AR(1) 0.5 or 0.8 (84 cells; ρ = −0.5
is the low-ν case); ADR-0042's four power cells; the two-shift line's 100 cases of
`calendar_periods_find_a_wrong_cycle_time` (ADR-0042's runs); the packing line's 50 cases,
six values each.

**Bounds:** (1) false calls at most 7 % with independent extra variation or none, every
cell; (2) width, the plant as the model, every cell and every packing-line value: median
ratio at most 1.5, 95th percentile at most 3.0; (3) campaigns at correlation 0.5 within
the rates stated, plus a point, in ADR-0042's own cells; (4) power at most 10 points below
old's; (5) the two-shift line's wrong cycle time found in at least 90 of 100. The choice:
the lowest worst false-call rate at correlation 0.5; within a point, the higher mean power.

**Result: no candidate meets every bound** (`results.txt`, "the choice"):

| Candidate | Worst false calls, independent | Width, median / 95th pct. | Packing line, 95th pct. | Campaigns as stated | Worst power loss | Line, of 100 |
| --- | --- | --- | --- | --- | --- | --- |
| A42 (ADR-0042) | 5.4 % | 1.00 / **8.62** | **4.06** | yes | **24.5** points | 96 |
| G10 | **13.8 %** | 1.00 / 3.00 | 1.94 | **no** (25.1 %) | 6.0 | 99 |
| G25 | **9.0 %** | 1.00 / **7.65** | 2.58 | yes | **13.1** | 98 |
| Fn | **9.3 %** | 1.00 / 2.32 | 1.69 | **no** (24.0 %) | 9.9 | 100 |
| **Fc** | **9.0 %** | 1.00 / 2.37 | 1.75 | yes | **15.7** | 100 |
| D | 6.9 % | **1.68 / 3.12** | 2.22 | **no** (25.2 %) | **24.0** | 100 |
| Dr | 5.6 % | **1.68 / 3.12** | 2.22 | yes | **26.0** | 100 |

(Bold: a bound missed. Widths are the worst over the model-alone cells and the packing
line's values.)

**Where Fc misses, and why.**

- *False calls, 9.0 %*, only where the model's shifts offset each other (ρ = −0.5) and the
  plant adds independent variation: there a run's mean varies by a third of s²_r / m, ĉ is
  noisy beside SE², and Satterthwaite's small ν was real uncertainty; overriding it costs
  the error rate. Every rule that narrows the A42 interval there pays this (G10 13.8 %,
  Fn 9.3 %). In ADR-0042's own cells (ρ ≥ 0) Fc's worst is 5.9 %, its width 1.00 / 1.82.
- *Power, 15.7 points* below old at m = 29, Δ = 0.6 (old 47.1 %, A42 27.9 %, Fc 31.4 %).
  The bound is inherited from ADR-0042's second round, which no candidate met there either
  (ADR-0042 chose B5 at 25.3 points): it is out of reach for any rule that adds the plant's
  spread estimated from one stretch of shifts. Fc loses less than A42 in every power cell.

**Why Fc, as a stated trade-off.** The defect is width under a correct model. Dr is the
only candidate within the false-call bound at ρ = −0.5, but it widens every correct
comparison about 1.7 times at the median where shifts offset each other (1.19 times in
ADR-0042's cells) and loses the most power (26.0 points), to protect one family of cells.
Fc fixes the width (95th percentile 2.37 at worst, 1.75 on the packing line, against 8.62
and 4.06), keeps the campaign rates ADR-0042 states and the line test (100 of 100), gains
power over A42 everywhere (m = 9, Δ = 2: 89.1 % against 70.4 %), and costs up to 9 % false
calls only in the case of offsetting shifts, a stated approximation of the same kind
ADR-0042 already accepts for campaigns. The rate goes where the user reads it
(`error_rate.assumes`).

## The amended table

Measured after the choice (`simulate.py table`, which chooses nothing; seeds from
50,000): the error rate (false `differs`, threshold 0, k = 1, α = 5 %) under Fc, the worst
over n = 10 and 30 and over the model's shifts independent or correlated 0.5 or 0.8, and,
where ADR-0042's numbers were higher for a cell this rule leaves unchanged, those:

| Shifts in J | Extra variation independent | correlated 0.5 between neighbours | correlated 0.8 | The model's shifts offsetting (lag-1 −0.5; more when stronger, e.g. 13 % at −0.8), extra variation independent |
| --- | --- | --- | --- | --- |
| 2 | up to 13 % | up to 26 % | not measured | up to 18 % |
| 3 | up to 7.4 % | up to 21 % | not measured | up to 8.8 % |
| 4 to 16 | up to 6.2 % | up to 24 % | up to 52 % (measured at 9) | up to 9 % |
| 17 or more | up to 5.4 % | up to 8.9 % | up to 20 % (measured at 29) | up to 6.7 % |

The correlated columns include the offsetting shifts. The last column holds at lag-1
correlation −0.5 only: stronger offsetting gives more, 13 % at −0.8 with 9 shifts and
extra sd 1 (measured by the review of PR #146). With two shifts, Fc is A42
(cols − 1 = 1), so the last column's 18 % at m = 2 is ADR-0042's own rule in a case it
never measured. `error_rate.assumes` gives, with m shifts: "measured up to {0.5 column}
with neighbouring shifts correlated 0.5 ({0.8 column}); if the model's shifts offset each
other within a run (work carried from one shift to the next), measured up to {last
column} even with independent shifts (lag-1 correlation −0.5; more when stronger, e.g.
13 % at −0.8 with 9 shifts)". For m = 2 the two rates are one clause: "with two shifts
the plant's spread rests on one degree of freedom: measured up to 13 % even with
independent shifts, and up to 18 % if the model's shifts offset each other within a run
(work carried from one shift to the next; lag-1 correlation −0.5, more when stronger)".

**Power** (ADR-0042's cells, n = 10; `results.txt`, "power"; the two-shift line from
ADR-0042's runs):

| Setting | ADR-0037 §10 | ADR-0042 | **This rule** |
| --- | --- | --- | --- |
| m = 9, α/9, Δ = 2.0 | 94.9 % | 70.4 % | **89.1 %** |
| m = 9, α/9, Δ = 3.0 | 100.0 % | 92.5 % | **99.9 %** |
| m = 29, 1 %, Δ = 0.4 | 20.2 % | 11.3 % | **12.2 %** |
| m = 29, 1 %, Δ = 0.6 | 47.1 % | 27.9 % | **31.4 %** |
| `calendar_periods_find_a_wrong_cycle_time`, predicted of 100 | 100 | 96 | **100** |

**The reality check under this rule** (ADR-0042 §2's table; `taktsim run --seed 1..30
--no-traces`, then `compare` with `heavy_clay.checks.yaml`, under both rules):

| Stretch | m, columns | Good pieces: ν and h, ADR-0042 → this rule | The extruder's `setup` share: ν and h | Verdicts |
| --- | --- | --- | --- | --- |
| fitted weeks | 33, 6 batches | 5, 12.6 % → unchanged | 4 → 5, 0.0281 → 0.0246 | unchanged, passes |
| held-out weeks | 29, 6 batches | 5, 14.8 % → unchanged | 4 → 5, 0.0203 → 0.0178 | unchanged, passes |

Where the plant clearly varies more (good pieces, ratio 3.4 to 4.1), Satterthwaite's ν is
already cols − 1 and nothing changes. The stretch after the improvement cycle (43 shifts,
7 batches) was not rerun: its replications' temporary traces exceed the space this
machine's sandbox allows.

## Tests

| Test | Kind | What it proves |
| --- | --- | --- |
| `both_spreads_stay_narrow_under_the_model` (taktsim-stats, ordinary test jobs) | coverage, seeded `Stream`, new | 2,000 cases a cell, n = 10, the plant as the model: independent shifts at m = 9 and 29, AR(1) 0.5 at 9, AR(1) −0.5 at 9 and 29, a run effect at 9; **asserted**: the half-width over ADR-0037 §10's at most 1.5 at the median and 3.0 at the 95th percentile. Measured: 95th percentiles 1.53, 1.83, 1.21, 2.37, 2.04, 1.05; under ADR-0042's rule 2.30, **6.00**, 1.26, **7.97**, **6.78**, 1.05, so the test fails on the defect |
| `a_barely_positive_c_keeps_the_interval_narrow` (taktsim-stats) | regression, new | the packing line's case 17, the press's down share: ν = 8, h = 0.0296 from the reference, at most 1.5 times ADR-0037 §10's 0.0239 (ADR-0042: ν = 1, h = 0.650) |
| `both_spreads_keep_the_error_rate` | coverage, limits unchanged | every asserted cell within its limit (most: 133 of 2,000 at m = 3 against 140, 113 under ADR-0042); a new **printed** cell, AR(1) −0.5 with extra sd 1 at m = 9: 182 of 2,000 (108 under ADR-0042), printed because this ADR states about 9 % there, not 7 % |
| `both_spreads_by_hand`, `equal_means_with_varying_shifts` | unit, numbers changed | the hand cases' ν and h from the reference's Fc (an intended change); the standard errors stay as they were |
| `calendar_periods_keep_the_error_rate`, `calendar_periods_find_a_wrong_cycle_time` | coverage, rerun unchanged | 7 of 500 (at most 39) and 100 of 100 (at least 90) |
| `b5_*` | coverage, rerun unchanged | every-period frames are untouched: the same counts as before (13 and 22 of 500, 100 of 100) |
| `the_reality_check_is_judged` | regression | the good pieces' assumption states this ADR's rates for five shifts |

## Consequences

- A correct model over calendar shifts gets an interval close to ADR-0037 §10's, not
  one many times wider; a one-week line finds a gap of two per-shift standard deviations
  89 % of the time at the per-value level, against 70 % under ADR-0042.
- Where the model's shifts offset each other within a run and the plant adds independent
  variation, the stated 5 % becomes up to 9 %, said in `error_rate.assumes`.
- The stated campaign rates rise (22 % to 24 % at 4 to 16 shifts; 19 % to 26 % at two
  shifts, from offsetting shifts that ADR-0042 did not measure and that its own rule
  shares there), said in `error_rate.assumes`.
- The comparison document's shape does not change: only `degrees_of_freedom`,
  `half_width` and verdicts of `prediction_both_spreads` values, and the `assumes` text.

## Amendments

Written where they belong, marked "Amended by ADR-0043", in this pull request:

1. **ADR-0042 §2**: the degrees of freedom; the error-rate table and the power table
   (replaced by those above, the old ones kept for the record); its Decision 1, Tests,
   Consequences and the first one-way door.
2. **ADR-0037 §10**, the line ADR-0042 wrote: ν at least cols − 1.
3. **ADR-0036 §7**, the methods table's row for `prediction_both_spreads`: likewise.

ADR-0042 §4 (`measured_only`) is unchanged: it already rests on cols − 1 degrees of
freedom.

## One-way doors

None ships before the v0.2 release; the cost below is after it.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| ν at least cols − 1 for `prediction_both_spreads` | what taktsim claims over calendar periods | every comparison over a calendar with c > 0 changes its interval | `both_spreads_stay_narrow_under_the_model`, `a_barely_positive_c_keeps_the_interval_narrow`, `both_spreads_keep_the_error_rate` |
| The width bound (1.5 median, 3.0 at the 95th percentile) as an asserted test | how a later rule (Graybill–Wang) is judged | none: a test can be extended | `both_spreads_stay_narrow_under_the_model` |
| The rates and the offsetting-shifts clause in `error_rate.assumes` | every reader of the assumptions | text, not a format: reworded freely | `the_reality_check_is_judged` |

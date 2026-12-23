# ADR-0042: `compare` over shifts: both spreads, and the guards

- Status: accepted (2026-12-08, PR #128), by review; condensed 2026-12-21
- Changed since by ADR-0043 (§2, the degrees of freedom and the error rates) and ADR-0049 (§6);
  the text below is what holds now
- Full text, with the proofs, the candidates and the tables:
  `git show c6c70f4:docs/adr/0042-compare-over-shifts-both-spreads-and-the-guards.md`
- Evidence: `benchmarks/statistics/adr-0042/`

Code and other records cite the section numbers and labels, so they stay as they were.

## Context

The reality check on a brick line found three faults in how `compare` judged a value over
calendar shifts: (a) a value the model holds constant could not be judged, so the comparison
failed; (b) the interval came from the model's spread alone, though the plant varied 3 to 4
times as much; (c) `ignore_codes` let shares over unequal totals pass. The owner's rule stays
(ADR-0036, question 1): fail only when the gap is clearly bigger than allowed, after the
uncertainty on both sides.

## Decision

### 1. Notation

Over the m compared shifts and the n replications defined in all of them: x̄ᵢ is replication i's
mean, x̄·ⱼ the model's mean in shift j (its **shift level**), yⱼ the plant's value,
eⱼ = yⱼ − x̄·ⱼ. The columns are the single shifts up to m = 16, and from m = 17 the means of
b = ⌈√m⌉ batches of consecutive shifts, cut at k·m/b rounded half to even. s²_x̄ is the spread
of the x̄ᵢ; over the columns, s²_r is the model's spread within a replication after each
column's level, and s²_e the plant's spread of e.

### 2. Both spreads

> c = (s²_e − (1 + 1/n) · s²_r) / columns
>
> SE² = (1 + 1/n) · s²_x̄ + c, when c > 0

- **c > 0:** `method` is `prediction_both_spreads`. The degrees of freedom ν are Satterthwaite's
  over the three terms, rounded down, and **never below columns − 1** (ADR-0043).
- **c ≤ 0:** the plant varies no more than the model. The value is judged by the model's spread,
  `prediction_from_simulated`: s_x̄ · √(1 + 1/n) on n − 1.
- **The half-width is never below `prediction_from_simulated`'s.** When that floor wins, the
  document reports its method and degrees of freedom.

The dependence between the shifts of a week cancels in c, because both spreads are estimated
over the same columns. What c assumes is that the plant's extra variation is independent from
column to column. Where it runs in campaigns the error rate is higher, and
`error_rate.assumes` says so with the measured numbers of ADR-0043's "The amended table".

**Edge cases.**

- One shift: `prediction_from_simulated`.
- One replication of a model that draws: `not_judged`, `no_spread`.
- Equal replication means but varying shifts: judged on c alone if positive, else `no_spread`.
- s²_r = 0: `spread_ratio` is absent, and the warning says the model's shifts do not vary.
- A spread is zero when its standard deviation, in SI units, is below 10⁻⁹ · max(1, |x̄|).

**How the procedure was chosen.** By simulation, with candidates, cells and bounds fixed
before each run. In the second round no candidate met every bound, so the rule is a stated
trade-off: single shifts up to 16 keep power on a short week, batches from 17 keep the error
rate under campaigns.

### 3. The spread warning

`gap.spread_ratio` is q = √(s²_e / ((1 + 1/n) · s²_r)) over single shifts. The warning
`compare.measured_varies_more` comes when either test passes, each at α/(2k):

1. q² is beyond the F quantile on (m − 1, (n − 1)(m − 1)), and q ≥ 1.5;
2. the plant's lag-1 autocorrelation around the shift levels exceeds the model's by more than
   max(z / √m, 0.3), which almost never fires below 17 shifts.

It is a finding about the model, not a verdict: the model misses a source of variation, or its
shift levels differ from the plant's. The message gives both numbers and points to
`per_shift`.

### 4. A model that holds a value constant

When the model draws nothing, or at least two replications agree in every shift, and the plant
varies over at least two shifts, the value is judged on the plant's spread alone:
SE² = s²_e / columns, on columns − 1, `method` `measured_only`. The warning of §3 always comes with
it, and `assumes` states the error rate when shifts are correlated: up to 9 % at 0.5 and 15 % at
0.8 with 2 shifts, 26 % and 54 % from 3 to 16, 10 % and 25 % from 17 (measured 2026-12-23,
`benchmarks/statistics/adr-0043/simulate.py rates`).

Still `not_judged`: one shift, one replication of a model that draws, and a plant constant at
another value. Equal on both sides everywhere is `agrees`, `no_variation_observed`.

**Tests.** The cells, seeds and limits of `crates/taktsim-stats/tests/over_shifts_coverage.rs` and
`crates/taktsim-run/tests/compare_calendar_coverage.rs` were fixed before their first run and are
never changed to pass. Code that cites this record's "Tests" means that section of the full text.

### 5. `ignore_codes` and unequal totals

`compare.unequal_totals` warns when ignored codes hold time in the compared periods and a state
of the component that no code names holds time in the model. It names the states, their shares and
the fix: map the code under `states`. It does not catch ignored time that the model books under a
state another code names.

### 6. Warnings in the document

The comparison document has `warnings`: every warning in the shape of a diagnostic, each value's in
turn, then each check's `compare.unequal_totals`. With `--format json` they are on stderr too; as
text, only the comparison's view says them.

The judgement is `judge_over_shifts` in `taktsim-stats`, so every client shares it. `describe`
lists a command's warnings under `warning_types`.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| Batches from 17 shifts | single shifts always | 24 % false calls when the extra variation runs in campaigns |
| Single shifts up to 16 | batches always | misses a wrong cycle time in 25 of 100 weeks |
| Clipping c at zero | letting it go negative | up to 15 % false calls under a correct model |
| A warning for unequal totals | a refusal or a failure | the symptom needs the run, and some such comparisons are fair |
| | rescaling the model's shares | a share would silently stop being a share of the time |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The rule over shifts, with its columns, floor and edge cases | every verdict over a calendar |
| `prediction_both_spreads`, `gap.spread_ratio`, `warnings` | a comparison format change |
| The two warning names and their paths | semver major |
| The thresholds of the warnings | nothing: they can be tuned |

## What it costs

Power. On a one-week line (9 shifts) a gap of two per-shift standard deviations is found 89 % of
the time, against 95 % by the model's spread alone. Over 29 shifts at the 1 % level, a gap of 0.6
is found 31 % of the time against 47 %.

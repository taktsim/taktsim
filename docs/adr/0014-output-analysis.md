# ADR-0014: Output analysis: t quantiles, replication control, time-weighted statistics, MSER-5

- Status: accepted (2026-10-26), by the owner, explicitly; condensed 2026-12-21
- Changed since by ADR-0026 and ADR-0030 (which series MSER-5 reads), ADR-0038 (Bonferroni over two
  designs) and ADR-0050 (version numbers); the text below is what holds now
- Full text, with the measurements and references:
  `git show c6c70f4:docs/adr/0014-output-analysis.md`

Code and other records cite the section numbers and answers, so they stay as they were.

## Context

Spec §6 asks for confidence intervals from independent runs, a procedure that runs until a stated
precision is reached, and warm-up detection by MSER-5. This record settles the details. All of it
is own code on IEEE operations and `libm`, without fused multiply-add and in a fixed order, so
results are the same on every platform (ADR-0013).

## Decision

### 1. Student t quantiles (`StudentT`)

Published algorithms: closed forms for ν = 1 and 2; for large ν the Cornish–Fisher expansion
(Abramowitz & Stegun 26.7.5); otherwise Hill's approximation (CACM 396) improved by Newton's
method on the exact distribution. The normal quantile is Wichura's AS 241. 850 reference values
agree to 10⁻¹⁰ relative or better. A table would not cover Bonferroni levels, and R's code is GPL.

### 2. Confidence intervals (`Summary`, `ConfidenceInterval`)

- mean ± t(n − 1, 1 − α/2)·s/√n, from at least two runs, 95 % by default.
- Results are added in **seed order**, never in the order runs finish.
- A level is stored as α, so `ConfidenceLevel::bonferroni` loses no digits.
- An interval cannot be built without its half-width, level and number of runs.

### 3. Sequential replication control (`ReplicationPlan`, `ReplicationControl`)

- Law's procedure: after n₀ runs, add one at a time until **half-width ≤ γ·|mean|**, or the budget
  is used up. The report says which.
- n₀ is 10 by default and at least 2. With several targets, the run stops when every one is met.
- It covers slightly less than 95 %: 94.35 % at γ = 5 %, n₀ = 10, because stopping depends on the
  sample's spread.

### 4. Time-weighted statistics (`Window`, `TimeWeightedAccumulator`)

- A signal is constant between changes. Several changes at one instant count as the last of them.
- The window may start after a warm-up. The signal must have a value there, or it is an error.
- Mean, variance of the path, minimum and maximum, computed as the changes arrive. Splitting a
  segment changes no bit.

### 5. MSER-5 (`mser5`, `mser5_timed`)

- Batches of five observations; the truncation d with the smallest
  Σ_{j>d} (Z_j − Z̄(d))² / (k − d)², ties to the smallest d.
- At least 15 observations. An incomplete last batch is not used.
- Only the first half is searched. `reached_search_limit` says that the transient may be longer.

### 6. Exception: observed values are bare `f64`

The recorded exception to the rule that quantities are unit types: the statistics are the same in
any unit. The caller declares one unit for each KPI, and the KPI layer wraps results again. Times,
levels and precisions are typed.

### 7. Test models for A2 and A3

1,000 seeded experiments must cover the truth 930 to 970 times, on normal results (n = 5) and on
means of exponentials (n = 10). MSER-5 must find known transients in synthetic series. Models and
seeds never change.

## What the prototypes showed

MSER-5 is weak on autocorrelated output, and queue output is strongly autocorrelated: with
correlation 0.8 only 76 % and 34 % of single runs land in the A3 window. This is why it reads the
mean of ten runs (ADR-0030).

## Owner's answers (2026-10-26)

1. The stop rule is the literal reading, half-width ≤ γ·|mean|, not Law's γ/(1 + γ).
2. A2 is proven on fixed numbers of runs. The sequential procedure is tested against its own
   simulated coverage.
3. MSER-5 on a real model: first try the mean over several runs. Done in ADR-0026.
4. Observed values are bare `f64` in one declared unit per KPI (§6).

## Not now

Batch means with an autocorrelation check, and comparing many designs at once, which comes with
`experiment` in v0.5.

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The stop rule, n₀ and the order of results | every experiment with a precision target |
| MSER-5's details | every detected warm-up |
| The numerics | the last digits of every interval |

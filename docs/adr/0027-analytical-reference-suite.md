# ADR-0027: Analytical reference suite

- Status: accepted (2026-12-05, PR #82); question 1 by the owner, explicitly, the rest by
  review; condensed 2026-12-21
- Changed since by ADR-0030 (the warm-up is found on uncounted runs, with new coverage numbers)
  and by the owner (2026-12-05, §8: the tests run in one release job); the text below is what
  holds now
- Full text, with every measurement: `git show c6c70f4:docs/adr/0027-analytical-reference-suite.md`

Code and other records cite the section numbers and questions, so they stay as they were.

## Context

Acceptance criterion A1 asks that simulation agrees with closed-form theory, and A2 that a
95 % interval contains the true value in 93 to 97 % of experiments. This record fixes the
cases, the level and what is claimed.

## Decision

### 1. The cases

Ten models in `benchmarks/models/`, each with its closed form in a comment. Arrivals have mean
gap 10 s, services are exponential, buffers never fill, and the warm-up is found by MSER-5.

| Case | Line | Runs, horizon | Seeds from |
| --- | --- | --- | --- |
| `mm1_rho50`, `_rho80`, `_rho90` | M/M/1 | 100 of 50 min, 30 of 10 h, 20 of 48 h | 1001, 2001, 3001 |
| `mm3_rho50`, `_rho80`, `_rho90` | M/M/3, one Machine of capacity 3 | the same | 4001, 5001, 6001 |
| `mm3_pool_rho80` | M/M/3 as a pool of three Machines | 30 of 10 h | 7001 |
| `tandem_rho50`, `_rho80`, `_rho90` | three stations in a row | as M/M/1 | 8001, 9001, 10001 |

### 2. M/M/c with the existing components

As capacity 3 at every load, and as a pool at ρ = 0.8, which would show a part left waiting
beside a free machine.

### 3. The serial line

With unlimited buffers, where the closed form is exact (Jackson). Finite buffers have none for
three stations; blocking is checked in `analytic_smoke.rs`.

### 4. What is compared, and k

Throughput, WIP, mean lead time and utilization: four comparisons per queue, six per line,
**k = 46**. ADR-0007's "number of cases" is read as comparisons, the stricter reading. Each is
judged at level 1 − 0.05/46.

### 5. Steady state, warm-up, horizon and runs

Horizons are about 50 relaxation times. Half-widths must stay within 20 % of theory for WIP and
lead time and 5 % for throughput and utilization, and each case must reject wrong theories
(services 10 % slower, and one wrong model), so the suite cannot quietly lose its power.

### 6. A2 re-run, and the finding

1,000 experiments of ten runs over the three cases at ρ = 0.5, seeds from 1,000,001. On these
short runs throughput and utilization meet A2. WIP and lead time fall short, for two reasons:
detecting the warm-up on the runs that were counted, which ADR-0030 fixed, and the skew of
short runs, which only longer runs remove. ADR-0030 §6 and §7 have the numbers that hold now.

The test on every pull request holds throughput to [930, 970], and to at least 90 % in each
case, and the other three to a floor of 900.

### 7. A1 results

Every comparison passes, every half-width is within its bound, and every wrong theory is
rejected.

### 8. Cost on the CI

The heavy tests run in the `statistics` job, on one target in release (ADR-0025 §7).

### 9. Tests

`crates/taktsim-run/tests/analytical.rs`, with `rstest`. **Seeds, runs, k, bounds and windows never
change; a new test goes beside the old one.** A count outside its window is a finding.

## Question 1, answered by the owner (2026-12-05)

What does A2 claim for a steady-state experiment? **(a) and (d) together:**

- **(a)** On short runs A2 is claimed for throughput and utilization. The docs say what WIP and
  lead-time intervals cover there (about 94 % and 93 %), and that longer runs bring both back to
  95 %.
- **(d)** On long runs, 800 minutes, A2 is claimed for every KPI. A nightly job checks it
  (`a2_every_kpi_on_long_runs`).

Not chosen: (b), holding v0.1 for a fix that might not reach the window, and (c), claiming every
KPI on short runs, which is not true.

## Hard to reverse

The cases, seeds, k and windows are what A1 and A2 rest on. They are never edited; new cases and
tests join them.

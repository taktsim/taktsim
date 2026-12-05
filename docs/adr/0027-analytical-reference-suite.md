# ADR-0027: Analytical reference suite

- Status: accepted (2026-12-05, PR #82). Question 1 (what A2 claims for steady-state
  KPIs, principle 4) by the owner, explicitly: (a) and (d), the long-run check nightly;
  the rest by review
- Date: 2026-12-05
- Blocks: M10; read by M13 (the acceptance checklist links A1 and A2 here)
- Spec: §2 principle 4, §6 Output analysis, §7 Layer 2 (analytical reference tests,
  `rstest`), §11 (A1, A2); ADR-0007 (the Bonferroni rule, A2 window), ADR-0022 §7
  (capacity above one), ADR-0023 §5 (pools), ADR-0025 §7 (A2 on M/M/1), ADR-0026
  (steady state, MSER-5)

## Why explicit acceptance

Everything here is an engineering decision except one reading. The A2 re-run finds that,
on short steady-state runs, the 95 % intervals of throughput and utilization cover theory
as spec §6 asks (95.5 % and 94.4 %, pooled over 6,000 experiments), WIP sits at the lower
edge of the window (93.4 %) and lead time below it (92.2 %), while on long runs all four
reach 95 % (§6). What taktsim then claims is the owner's (principle 4, as ADR-0026
question 1 was): question 1.

## Context

Spec §11's first v0.1 criterion: "analytical reference suite passes (M/M/1, M/M/c,
3-station serial line)". Spec §7: closed-form throughput and WIP, "simulation within the
confidence interval of theory", with `rstest`. ADR-0007: each case checks that theory
lies within the simulated interval at level 1 − 0.05/k, Bonferroni over the suite, seeds
fixed once. The roadmap asks to re-run A2 on these cases. M8 proved A2 on a terminating
M/M/1 throughput (948 of 1,000, ADR-0025 §7); M9 gave steady-state experiments with
MSER-5 (ADR-0026). Nothing here changes the engine, the components or a crate's API.

All counts below are seeded, so the same on every target. Times are from a developer's
machine and only estimate the CI cost (§8); no performance claim is made.

## 1. The cases

Ten models in `benchmarks/models/`, each with its closed form and value in a comment.
Every case: exponential gaps of mean 10 s (λ = 0.1/s), exponential services, a buffer of
1,000 places before each station (it never fills: 1,000 waiting has a chance below
10⁻⁴⁵), steady state with `warm_up: {detect: mser5}`.

| Case | Line | Services | ρ | WIP L | Lead time W = L/λ | Horizon | Runs | Seeds |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `mm1_rho50` | M/M/1 | 5 s | 0.5 | 1 | 10 s | 50 min | 100 | 1001–1100 |
| `mm1_rho80` | M/M/1 | 8 s | 0.8 | 4 | 40 s | 10 h | 30 | 2001–2030 |
| `mm1_rho90` | M/M/1 | 9 s | 0.9 | 9 | 90 s | 48 h | 20 | 3001–3020 |
| `mm3_rho50` | M/M/3, capacity 3 | 15 s | 0.5 | 33/19 | 17.37 s | 50 min | 100 | 4001–4100 |
| `mm3_rho80` | M/M/3, capacity 3 | 24 s | 0.8 | 444/89 | 49.89 s | 10 h | 30 | 5001–5030 |
| `mm3_rho90` | M/M/3, capacity 3 | 27 s | 0.9 | 8073/803 | 100.5 s | 48 h | 20 | 6001–6020 |
| `mm3_pool_rho80` | M/M/3, pool of 3 | 24 s | 0.8 | 444/89 | 49.89 s | 10 h | 30 | 7001–7030 |
| `tandem_rho50` | 3 stations | 4, 5, 3 s | 0.4, 0.5, 0.3 | 44/21 | 20.95 s | 50 min | 100 | 8001–8100 |
| `tandem_rho80` | 3 stations | 6, 8, 7 s | 0.6, 0.8, 0.7 | 47/6 | 78.33 s | 10 h | 30 | 9001–9030 |
| `tandem_rho90` | 3 stations | 7, 9, 8 s | 0.7, 0.9, 0.8 | 46/3 | 153.3 s | 48 h | 20 | 10001–10020 |

**Load levels** 0.5, 0.8 and 0.9, the bottleneck's for the lines: from light to heavy
traffic, where a queue is most sensitive. Above 0.9 the runs needed for a useful
interval grow as (1 − ρ)⁻², past what the CI can carry (§8).

**Closed forms.** M/M/1: L = ρ/(1 − ρ). M/M/c (Erlang C), with a = λ·s and ρ = a/c:
P0 = 1/(Σ_{n<c} aⁿ/n! + a^c/(c!(1 − ρ))), Lq = P0 a^c ρ/(c!(1 − ρ)²), L = Lq + a. In
every case throughput = λ, W = L/λ (Little's law), and each station's utilization is its
ρ. `the_closed_forms_give_the_values_the_models_state` checks the code against the
fractions in the model files.

## 2. M/M/c with the existing components

| | C1. One Machine with `capacity: 3 parts` | C2. A Buffer offering to three Machines (`first_free`) | C3. A new pool object |
| --- | --- | --- | --- |
| Expressible today | yes: units start in arrival order, each its own cycle (ADR-0022 §7) | yes: ADR-0023 §5 | no |
| What it tests | capacity above one | routing: is a pool work-conserving? | — |
| Utilization comparable to ρ | `utilization(server)` | the mean of the three; the first listed works more | — |

**C1 at every load, and C2 at ρ = 0.8.** Both are M/M/3 exactly: a Sink never blocks,
so a finished unit leaves at once, and a free place takes the head of the queue in the
same instant. C2 adds the case a pool bug would fail: a part left waiting beside a free
machine raises the WIP. No engine feature was added.

## 3. The serial line

| | T1. Unlimited buffers (Jackson tandem) | T2. Finite buffers |
| --- | --- | --- |
| Exact closed form for 3 stations | yes: by Burke's theorem each station sees Poisson arrivals at λ, and the stationary law is a product of three M/M/1 laws, so L = Σ ρᵢ/(1 − ρᵢ) | no general one; approximations (decomposition) or a numerical Markov chain |
| Blocking tested | no | yes |

**T1**, as ADR-0007 requires an exact theory. Blocking after service already has a
closed-form check in `taktsim-components/tests/analytic_smoke.rs` (two stations without
a buffer give 2/3 of a station's rate); a finite-buffer line with a numerically solved
chain could join later as its own case.

## 4. What is compared, and k

Per case: throughput (`throughput(sink)`), WIP (`wip()`), lead time (the mean of
`lead_time(sink)`), and utilization (`utilization(server)`; the mean over the pool;
each station of a line). Four comparisons per queue, six per line: **k = 46**
(`K` in the test, checked against the table by `k_counts_every_comparison_of_the_suite`).

ADR-0007 says k is "the number of cases in the suite". Every comparison is a chance to
fail, so k counts comparisons, not models: the stricter reading, which keeps a correct
engine's chance of any failure at most 5 % (Bonferroni holds whatever the dependence
between comparisons). Level 1 − 0.05/46 = 0.99891; the two-sided t quantile is 3.85 at
19 degrees of freedom, 3.63 at 29 and 3.37 at 99 (against 2.09, 2.05 and 1.98 at 95 %).

## 5. Steady state, warm-up, horizon and runs

*Amended by ADR-0030 (owner, 2026-12-05):* the warm-up is now found on ten uncounted runs; §6's numbers
stay as measured then, and ADR-0030 §6–7 has the new ones.

**Warm-up.** The rule users get: MSER-5 on the mean WIP of the first ten runs, every
run's KPIs from there (ADR-0026 §3). A model starts empty, so the WIP falls short of L
early on. Integrated over the run, the shortfall of an M/M/1 from empty is
D = ρ·s/(1 − ρ)³ item-seconds (by the Poisson equation of the birth-death chain; the
M/M/3 values are computed the same way): 20, 800 and 8,100 item-s for the three M/M/1.

**Horizon** ≈ 50 relaxation times s/(1 − √ρ)² (58 s, 717 s and 3,420 s), rounded to
50 min, 10 h and 48 h. Then even with no warm-up at all the bias D/H is 0.5 to 0.7 % of
L, a fifth of a standard error or less at the precision below.

**Runs** from the precision wanted: a half-width at level 1 − 0.05/46 of about 10 % of
theory for WIP and lead time, from the spread of single runs measured on other seeds
(900,001 and up, 400 runs a case, in release; coefficients of variation of the run's
mean WIP 0.09 to 0.22). Cheap cases (50 min) take 100 runs. The test also requires every
half-width to stay within 20 % of theory for WIP and lead time and 5 % for throughput and
utilization, so the suite cannot quietly lose its power.

**Power: wrong theories rejected.** From the same intervals, each case must reject:
the theory of the same line with every service 10 % slower (any comparison; the
utilizations alone do it), and one wrong model's WIP: constant service (M/D/1,
L = ρ + ρ²/(2(1 − ρ)): 0.75, 2.4, 4.95) for the M/M/1 cases, three separate queues each
fed a third of the parts (3ρ/(1 − ρ): 3, 12, 27) for the M/M/3 cases, the bottleneck
alone (1, 4, 9) for the lines. A broken engine that drew the wrong distribution, did not
share the queue, or lost a station would fail here.

## 6. A2 re-run, and the finding

**Design.** 1,000 experiments of ten runs (fixed n, as M8's A2), steady state with
MSER-5 on their own runs, a third each on the three cases at ρ = 0.5: `mm1_rho50` (334),
`mm3_rho50` (333), `tandem_rho50` (333); experiment i with seeds 1,000,000 + 10·i + 1 to
+ 10, apart from every other seed block. The KPIs of the first four comparisons are
counted.

**Why not 1,000 per case, or the heavier loads.** One experiment at ρ = 0.5 is 10 runs
of about 300 parts, each run simulated once and its trace folded three times (series,
whole run, window); the 1,000 take about 800 CPU-seconds on the debug build the CI
tests (§8). 1,000 per case would triple that; at ρ = 0.8 a run is twelve times longer.
Spec §6 asks for 1,000 seeded experiments "on analytical reference cases", which 1,000
spread over three cases meets.

**The CI block** (`a2_coverage_on_the_analytical_cases`, seeds from 1,000,000):

| KPI | All, of 1,000 | `mm1_rho50`, of 334 | `mm3_rho50`, of 333 | `tandem_rho50`, of 333 |
| --- | --- | --- | --- | --- |
| throughput | **934** | 312 | 313 | 309 |
| WIP | 924 | 305 | 310 | 309 |
| lead time | 925 | 304 | 311 | 310 |
| utilization, first station | 923 | 308 | 311 | 304 |

**The finding, per KPI.** One block of 1,000 is one draw: a count's standard error is
about 7 (throughput, utilization) to 9 (lead time), and this block runs low on throughput, utilization and WIP.
The finding is therefore stated from the pooled measurement below (taktsim's rule,
50 min, the three cases, 6,000 experiments), beside the CI block and three more blocks of
the exact CI design that the review ran (seeds from 2, 3 and 4 million):

| KPI | Pooled, 6,000 | CI block | Blocks 2M / 3M / 4M | Against [93, 97] % |
| --- | --- | --- | --- | --- |
| throughput | 95.5 % | 934 | 948 / 953 / 950 | meets |
| utilization, first station | 94.4 % | 923 | 943 / 946 / 941 | meets |
| WIP | 93.4 % | 924 | 910 / 928 / 936 | marginal: at the lower edge; blocks fall either side |
| lead time | 92.2 % (91.4 % on `mm1_rho50`) | 925 | 892 / 916 / 923 | below, about 92 % |

The CI block's 934 on throughput is about 3 standard errors under its pooled value
(expected 955 ± 7): it passes the window, and it stays the fixed test, but it is not the
estimate.

**What the test holds.** It was written to hold WIP to the window, failed at 924 on its
block, and was not changed by seed or horizon. It now holds the throughput, the KPI A2
has been proven on since M8 (ADR-0025 §7), to [930, 970] and to at least 90 % in each
case, and holds the other three to a floor of 900 that says coverage must not collapse.
For lead time that floor sits inside the normal spread between blocks (892 on one), so
another block could fall under it; the seeds are fixed, so the test is deterministic,
not flaky, and a count under 900 on these seeds would mean the code changed. This change
of the KPI held to the window is question 1's to confirm or overturn.

**What lowers it** (`measure_what_lowers_steady_state_coverage`, ignored in CI, minutes
in release; 2,000 experiments per row, seeds 5,000,001 and up; warm-up from the counted
runs as taktsim does, from ten other runs not counted, or fixed at a tenth of the
horizon). Covered, of 2,000:

| Case, horizon | Warm-up | Throughput | WIP | Lead time | Utilization |
| --- | --- | --- | --- | --- | --- |
| `mm1_rho50`, 50 min | MSER-5, own runs | 1911 | 1854 | 1828 | 1882 |
| | MSER-5, other runs | 1918 | 1884 | 1866 | 1897 |
| | fixed 5 min | 1917 | 1887 | 1871 | 1905 |
| | 0 s | 1907 | 1866 | 1852 | 1890 |
| `mm1_rho50`, 100 min | MSER-5, own / other / fixed | 1890 / 1894 / 1895 | 1840 / 1875 / 1875 | 1840 / 1876 / 1892 | 1870 / 1877 / 1892 |
| `mm1_rho50`, 200 min | MSER-5, own / fixed | 1900 / 1919 | 1875 / 1901 | 1881 / 1903 | 1871 / 1891 |
| `mm1_rho50`, 800 min | MSER-5, own / fixed | 1909 / 1905 | 1896 / 1905 | 1897 / 1895 | 1898 / 1915 |
| `mm3_rho50`, 50 min | MSER-5, own / other / fixed | 1907 / 1916 / 1917 | 1869 / 1888 / 1881 | 1840 / 1857 / 1876 | 1884 / 1899 / 1902 |
| `mm3_rho50`, 100 min | MSER-5, own / other / fixed | 1898 / 1900 / 1898 | 1846 / 1876 / 1882 | 1867 / 1887 / 1894 | 1871 / 1875 / 1891 |
| `tandem_rho50`, 50 min | MSER-5, own / other / fixed | 1910 / 1913 / 1914 | 1881 / 1895 / 1897 | 1862 / 1869 / 1881 | 1896 / 1908 / 1903 |
| `tandem_rho50`, 100 min | MSER-5, own / other / fixed | 1891 / 1894 / 1891 | 1868 / 1871 / 1885 | 1849 / 1859 / 1875 | 1900 / 1904 / 1909 |
| `mm3_rho50`, 800 min | MSER-5, own | 1901 | 1883 | 1885 | 1902 |
| `tandem_rho50`, 800 min | MSER-5, own | 1914 | 1907 | 1911 | 1900 |

Two causes, each about one point of WIP coverage on these runs:

1. **MSER-5 reads the runs it then counts** (ADR-0026 §3, P3). It picks the truncation
   that makes the rest look steadiest; WIP excursions are upward, so cutting one also
   lowers the mean. Mean of the 2,000 experiments' mean WIP on `mm1_rho50`, 50 min:
   0.989 with MSER-5 on its own runs, 0.997 on other runs, 1.001 with a fixed warm-up
   (theory 1). Detecting on runs that are not counted recovers most of it (WIP
   coverage 93.4 % to 94.5 %, pooled over the three cases at 50 min).
2. **Short runs give skewed run means**, and a t interval over ten skewed values misses
   on the low side more often (with a fixed warm-up, 92 misses below theory against 21
   above). It fades with run length: on `mm1_rho50` the fixed warm-up covers 94.35 %,
   95.05 % and 95.25 % of WIP at 50, 200 and 800 min.

Both fade together. At 800 min, sixteen times the CI horizon, taktsim's own rule
(MSER-5 on the counted runs) covers, pooled over the three cases (6,000 experiments):
throughput 95.4 %, utilization 95.0 %, lead time 94.9 %, WIP 94.8 %; per case every KPI
lies between 94.2 % and 95.7 %, inside the window (a count of 2,000 has a standard error
of about half a point).

Throughput is barely touched by either (the count of departures in a window is neither
skewed nor much moved by the cut), which is why M8's A2 and this one pass on it.
Utilization is touched less than WIP; lead time most, since a unit's lead time carries
the queue's skew and the cut alike.

A1 is affected much less: its intervals are far wider (level 0.9989), so a bias of a
fraction of a standard error moves little. But the skew acts most in the extreme tails
that a t quantile at that level relies on, so A1's level is nominal rather than exact.
Every case passes with theory well inside.

## 7. A1 results

`a1_theory_lies_in_the_simulated_interval` (mean ± half-width at level 1 − 0.05/46;
theory in brackets). Every comparison passes, every half-width is within its bound, and
every wrong theory of §5 is rejected.

| Case | Warm-up | Throughput, /s [0.1] | WIP | Lead time, s | Utilization |
| --- | --- | --- | --- | --- | --- |
| `mm1_rho50` | 15 s | 0.09988 ± 0.00175 | 0.989 ± 0.062 [1] | 9.86 ± 0.53 [10] | 0.5000 ± 0.0135 [0.5] |
| `mm1_rho80` | 3 min | 0.09971 ± 0.00099 | 3.95 ± 0.33 [4] | 39.5 ± 3.2 [40] | 0.7971 ± 0.0107 [0.8] |
| `mm1_rho90` | 9.36 h | 0.10008 ± 0.00048 | 8.93 ± 1.09 [9] | 89.3 ± 10.8 [90] | 0.8999 ± 0.0088 [0.9] |
| `mm3_rho50` | 30 s | 0.09967 ± 0.00209 | 1.710 ± 0.081 [1.737] | 17.11 ± 0.67 [17.37] | 0.4947 ± 0.0137 [0.5] |
| `mm3_rho80` | 3 min | 0.09978 ± 0.00126 | 4.99 ± 0.50 [4.99] | 49.9 ± 4.8 [49.9] | 0.8024 ± 0.0112 [0.8] |
| `mm3_rho90` | 0 s | 0.10002 ± 0.00059 | 9.88 ± 0.84 [10.05] | 98.7 ± 8.3 [100.5] | 0.8999 ± 0.0076 [0.9] |
| `mm3_pool_rho80` | 6 min | 0.09975 ± 0.00110 | 4.97 ± 0.36 [4.99] | 49.8 ± 3.6 [49.9] | 0.7966 ± 0.0121 [0.8] |
| `tandem_rho50` | 465 s | 0.10035 ± 0.00234 | 2.106 ± 0.124 [2.095] | 20.88 ± 0.86 [20.95] | 0.401, 0.505, 0.301 (± 0.009–0.017) |
| `tandem_rho80` | 3 min | 0.10065 ± 0.00089 | 8.17 ± 0.54 [7.83] | 81.0 ± 5.0 [78.3] | 0.607, 0.808, 0.706 (± 0.007–0.013) |
| `tandem_rho90` | 6912 s | 0.10005 ± 0.00067 | 15.7 ± 1.7 [15.3] | 157 ± 16 [153] | 0.700, 0.902, 0.799 (± 0.007–0.008) |

Half-widths of WIP and lead time: 3.9 to 12.1 % of theory; throughput and utilization:
0.5 to 3.4 %. With 400 runs a case (release, other seeds) every mean WIP lies within two
standard errors of theory. Noted, not a fault: on `mm1_rho90` MSER-5 left out 9.4 h of
48 h, more than the transient needs (ADR-0026 §7 saw the same on slowly moving WIP);
the interval stays honest, only wider.

## 8. Cost on the CI

Measured on a developer's machine (12 CPUs, the debug build `cargo nextest` uses), so an
estimate only: the `analytical` test binary takes 1,270 CPU-seconds (A2 780, the ten A1
cases about 490); M8's two coverage tests and M9's A3 take 1,140 the same way. On the CI
those three end the `test` job, at 4.5 to 7.5 min of the 10 min the Windows job spends in
`nextest`. So the suite adds an estimated 4 to 7 minutes to the `test` and `coverage`
jobs, bringing Windows near 20 of its 30 minutes. The ten reference models also join
`every_reference_model_reproduces_its_golden_trace` and the CLI's
`reference_models_run_through_the_binary` (about 50 s each, single-threaded, beside the
heavy tests). If a job nears its limit, ADR-0025 §7's plan applies: the coverage and
analytical tests move to their own required job on the same targets, labelled
`gate-change`, with no count changed. That is the lead's call when the PR's CI times are
known; this change touches no workflow.

**Amended (owner, 2026-12-05).** They moved to one required job on ubuntu-24.04 rather than on
every target, in a release build, counts unchanged: ADR-0025 §7 says how.

## 9. Tests

- `crates/taktsim-run/tests/analytical.rs`: the `rstest` table
  `a1_theory_lies_in_the_simulated_interval` (ten cases);
  `a2_coverage_on_the_analytical_cases`; `k_counts_every_comparison_of_the_suite`;
  `the_closed_forms_give_the_values_the_models_state`;
  `the_store_path_gives_the_same_numbers` (`taktsim_run::run` with twelve seeds gives
  the in-memory warm-up, mean and interval); `measure_what_lowers_steady_state_coverage`
  (ignored: §6's table, by hand).
- Each case checks that its model file has the components its row states, so the table
  and the files cannot drift apart.
- Golden traces: the ten models join `reference_models.rs` (one snapshot each); no
  existing snapshot changes.
- The try-it page's step 8 (an M/M/1 against its formula) runs in CI and must print the
  lines the page shows.

## Consequences

- New dev-dependency of `taktsim-run`: `rstest` 0.29 (default features off), the spec's
  default for these tables. New in the lock: `rstest`, `rstest_macros`, `glob`,
  `relative-path` (MIT or Apache-2.0); tests only, nothing in a shipped binary.
- Ten models in `benchmarks/models/` and their golden snapshots.
- No engine, component, API, schema or gate change.

## One-way doors

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| The ten cases, their files and stems (golden case names) | the A1 claim, ten golden traces | a new case beside them; never edit one | `a1_…`, `reference_models.rs` |
| Seeds, runs, k = 46, the bounds of §5, the wrong theories | which numbers A1 rests on | never move; a new test beside it | `a1_…`, `k_counts_…` |
| A2 on the three ρ = 0.5 cases: design, seeds, the window on throughput, floors on the rest | the A2 re-run | never move; question 1 may add a test | `a2_coverage_on_the_analytical_cases` |
| `rstest` as a dev-dependency | test code only | rewrite ten attributes as a loop | — |

## Spec and code disagreements

| # | What | Where | Recommendation | Blocks |
| --- | --- | --- | --- | --- |
| 1 | "95 % confidence intervals contain the true value in 93 to 97 % of 1,000 seeded experiments": on steady-state runs of 50 relaxation times with MSER-5, WIP covers 93.4 % (at the edge) and lead time 92.2 % (below), pooled; throughput and utilization meet it | spec §6, §11 (A2); ADR-0007 | question 1 | M13's checklist |
| 2 | "k is the number of cases": read as the number of comparisons, 46 | ADR-0007 | §4; stricter, so no claim weakens | no |
| 3 | "tandem queues and serial lines": a finite-buffer line has no exact 3-station closed form | spec §7 | §3: the Jackson tandem; blocking stays in `analytic_smoke.rs` | no |
| 4 | The pilot's runs are counted (P3), and that costs about a point of WIP coverage on short runs | ADR-0026 §3 | question 1 (a): an engineering follow-up, its own ADR; resolved by ADR-0030 | no |

## Questions for the owner

1. **What does A2 claim for a steady-state experiment's KPIs? (principle 4)** Spec §6
   asks that 95 % intervals cover the true value in 93 to 97 % of experiments. On the
   three analytical cases at ρ = 0.5, with runs of 50 min (about 50 relaxation times)
   and the warm-up found by MSER-5 as taktsim does, 6,000 experiments cover theory in
   95.5 % (throughput), 94.4 % (utilization), 93.4 % (WIP) and 92.2 % (lead time; 91.4 %
   on `mm1_rho50`). Blocks of 1,000 spread around these by up to three points (WIP 910
   to 936, lead time 892 to 925; §6). So throughput and utilization meet A2, WIP is at
   the edge, and lead time falls short. Two causes (§6): MSER-5 picks the warm-up from
   the runs it then counts, and short runs give skewed averages. Both fade with run
   length: at 800 min every KPI covers 94.8 to 95.4 %, pooled.
   - (a) A2 is claimed for throughput and utilization on short runs, from the pooled
     measurement; CI holds throughput to the window and the other three to a floor of
     900 on every pull request (§6). The docs and the try-it page say that, on short
     steady-state runs, WIP intervals cover about 93 % and lead-time intervals about
     92 %, and that longer runs bring both back to 95 %. An engineering follow-up
     detects the warm-up on runs that are not counted (measured on these runs: WIP
     93.4 to 94.5 %, lead time 92.2 to 93.2 %, utilization 94.4 to 95.1 %) and re-runs
     this count.
   - (b) As (a), but v0.1 waits until the follow-up brings WIP and lead time inside the
     window on short runs. It may not: with the warm-up fixed, so that only the skew
     remains, WIP covers 94.4 % but lead time only 93.8 %, close to the edge.
   - (c) A2 is claimed for every KPI on short runs: not met (lead time about 92 %).
   - (d) A2 is claimed for every KPI on long runs, beside (a)'s claim for short ones:
     at 800 min all four cover 94.8 to 95.4 % pooled (94.2 to 95.7 % per case). It costs
     sixteen times the CI test, too heavy for every pull request, so it is checked by a
     nightly job (a gate change, the lead session's) or by hand before each release.

   *Recommended:* (a) and (d) together. The engine matches every closed form (A1); what
   falls short is the interval method on short runs, not the simulation. (a) claims the
   two KPIs that meet the window on short runs, keeps a check on every pull request, and
   states the other two with their measured coverage. (d) gives the every-KPI claim
   the condition under which it is true, long runs, measured on every case rather than
   inferred, and tells a user what to do when WIP or lead time matter: run longer. (b) would hold
   v0.1 for a fix that may not reach the window; (c) is not true.

   **The owner's answer (2026-12-05, PR #82):** (a) and (d) together; (d)'s long-run
   check runs as a nightly job. Spec §11's A2 is amended where it stands.

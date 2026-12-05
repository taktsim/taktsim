# ADR-0030: Warm-up detected on runs that are not counted

- Status: accepted (2026-12-05, PR #88). Questions 1 and 2 by the owner, explicitly,
  with the recommendations, on merging the pull request; the rest by review
- Date: 2026-12-05
- Blocks: nothing; the engineering follow-up of ADR-0027 question 1 (a)
- Spec: §2 principles 1, 3 and 4, §6 Output analysis, §11 (A2, A3); ADR-0007 (A3 as
  amended by ADR-0026), ADR-0013 (Philox keys on the seed), ADR-0024 §2, §5, §6,
  ADR-0025 §4, §5, §8 to §10, ADR-0026 §3, §5, §7, ADR-0027 §5, §6 and question 1

## Why explicit acceptance

Everything here is an engineering decision except two sentences that say what taktsim
claims (principle 4), which are the owner's:

1. ADR-0007's A3, as ADR-0026 amended it, reads a "run" as "one experiment's detection
   over the mean WIP of its first ten replications". After this change an experiment's
   ten are not its first replications: they are ten runs it does not count. The test,
   its seeds, window and count do not change (still 100 of 100); the wording does.
2. ADR-0027 (a) has the docs say that on short steady-state runs WIP intervals cover
   about 93 % and lead-time intervals about 92 %. Measured again here, they cover about
   94 % and 93 %. The claim itself, which KPIs A2 is claimed for, does not change.

## Context

ADR-0026 §3 (P3) finds an experiment's warm-up with MSER-5 on the mean WIP of its first
ten counted runs, and then counts those same runs. ADR-0027 §6 measured what that costs:
MSER-5 picks the cut that makes the rest of the series look steadiest, WIP excursions
are upward, so cutting one also lowers the mean of the runs it read. On the three
ρ = 0.5 cases at 50 min (6,000 experiments) the 95 % intervals then cover theory in
93.4 % (WIP) and 92.2 % (lead time); detecting on ten other runs lifted that to 94.5 %
and 93.2 %. The owner chose (2026-12-05, ADR-0027 question 1 (a)) to make that change as
an engineering follow-up with its own ADR, and to re-run the count. This is that ADR.

All counts below are seeded, the same on every target. Times are from a developer's
machine (12 CPUs) and only estimate the cost; no performance claim is made (ADR-0010).

## 1. Which runs detect

| | U1. Ten extra runs, seeds `first + 2^52 + j` | U2. Ten extra runs after the counted seeds | U3. The first ten seeds detect, the rest count | U4. Two halves, each detects for the other | U5. Ten extra runs, seeds hashed from `(first, j)` |
| --- | --- | --- | --- | --- | --- |
| `--seed 1..20` still counts seeds 1 to 20 | yes | yes | no: it counts 11 to 20 | yes | yes |
| Independent of the stop point and the budget | yes | no: a sequence's last seed is known only when it stops | yes | yes | yes |
| Never meets a counted seed of a sequence | yes: at most 100,000 seeds, 2^52 away | yes | yes | yes | not by construction |
| One window for the experiment (ADR-0025 §5) | yes | yes | yes | no: two warm-ups | yes |
| A person can read and rerun the pilot | yes: `--seed 4503599627370497` | yes | yes | yes | no |
| Experiments from one first seed share the pilot through the store | yes | no | yes | no | yes |

**U1.** An experiment whose first seed is s (the smallest of a list, or a sequence's
first) detects its warm-up on its **pilot**: the ten runs with seeds s + 2^52 + j for
j = 0, 1, …, taken modulo 2^53 so each is a seed (0 to 2^53 − 1, ADR-0024 §5), skipping
any seed the experiment counts, until there are ten. 2^52 is half the seed space:

- A sequence counts at most 100,000 seeds from s (ADR-0025 §4), so its pilot never
  meets them and nothing is skipped; the pilot does not depend on `--max-runs`.
- A list meets its pilot only if it names seeds near s + 2^52 (or s − 2^52); those are
  skipped and later candidates taken, so no run is both read for the warm-up and
  counted. `a_pilot_skips_the_seeds_a_list_counts` tests it.
- Philox keys on the seed (ADR-0013), so seed s + 2^52 is as independent of seed s as
  seed s + 1 is.

**What `--seed 1..20` means.** The same counted seeds as before: `provenance.seeds` and
`runs` are 1 to 20. On top, the pilot runs seeds 4,503,599,627,370,497 to
4,503,599,627,370,506, and the document names them (§4). Every experiment with first seed 1 has that
pilot, so `--seed 1..12` and `--seed 1..20` state the same warm-up, and the second reuses
the first's pilot runs from the store. Experiments from nearby first seeds share nine of
ten pilot runs, as their counted seeds overlap (ADR-0025 §4, S1); that matters only for
`compare`.

**Ten, always.** ADR-0026 read the first min(n, 10) counted runs, so a list of three
read three. The pilot is ten runs whatever the list's length: the mean of ten is the
detection A3 measured (§6), and a short list no longer gets a weaker warm-up. The cost
is ten runs per experiment (§5).

**Order.** The pilot runs first, as a list, through the same coordinator as any
experiment (ADR-0025 §8): its runs are committed in seed order, stored as ordinary runs
under their own run ids, and its series are summed in that order and divided once
(ADR-0026 §6). Then the experiment's own seeds run, a list or a sequence, and each run's
KPIs are moved to the pilot's warm-up as it arrives (a second fold of its trace from
that time, unless its own warm-up is the same), before the stop rule reads a value. A
list now moves its runs as they arrive too, as a precision target already did; the
numbers are the same as moving them after the list.

## 2. A run on its own

One seed has no spare runs. It keeps ADR-0026 §3: MSER-5 reads its own WIP, the result
says `replications: 1` and has no `pilot_seeds`, and the text says "found by MSER-5 in
the WIP of this run". Giving one run a pilot would make every steady-state run cost
eleven, and make a run's stored result depend on other runs, so the result of one run
would no longer be the same document alone and in the store. The docs already say that a
single run's warm-up is less sure (85 of 100 on A3's model, ADR-0026 §7) and that a
steady-state answer wants a list of seeds; the try-it page says so in step 7.

## 3. Precision targets, budgets, the clock and signals

- **Precision.** The pilot used to be the sequence's first ten seeds, taken as counted;
  now it is the ten extra runs, and the sequence then runs from its first seed with every
  run moved as it arrives. The stop rule still needs n₀ = 10 counted runs, so a
  precision target now runs at least twenty. The stop decision is still a function of
  the value matrix and the counted prefix (ADR-0025 §8).
- **`--max-runs`** still bounds the counted replications, as ADR-0025 §4 says ("the most
  replications"); the pilot's ten are on top, like the second fold of a run. Counting
  them would make `--max-runs 20` count ten seeds in steady state and twenty otherwise.
- **`--max-seconds`** covers the whole experiment, the pilot included: one deadline.
- **An experiment that ends inside its pilot** (the clock, a signal, `--max-events`, a
  failed run) has counted none of its own seeds. A failure is the experiment's failure,
  as before. Otherwise its document is what the pilot finished, as ADR-0026 had it for a
  pilot cut early: the pilot's finished runs, the warm-up found on them (without
  `pilot_seeds`, since they are the counted runs), `complete: false`, never stored; or,
  if none finished, the pilot's lowest run's partial document (ADR-0025 §5). The seeds
  it states are the pilot's, so it says which runs it is.
  `an_experiment_cut_inside_its_pilot_says_so` and
  `a_signal_inside_the_pilot_keeps_what_the_pilot_finished` test it.
- **A signal set before the call** starts only the lowest seed, cut at once (ADR-0025
  §9): for a steady-state experiment with MSER-5 that is the pilot's first seed. The doc
  comment of `RunRequest::cancel` says so.
- A clock stop at 14 counted runs still gives the bytes of `--max-runs 14`: both run the
  same pilot.

## 4. What the result reports

One new optional key, `pilot_seeds`, in `warm_up.mser5`, present exactly when MSER-5
read runs the experiment does not count:

```json
"warm_up": {
  "rule": "mser5",
  "length": "17712s",
  "mser5": {"series": "wip()", "interval": "86.4s", "replications": 10,
            "pilot_seeds": [4503599627370497, "…", 4503599627370506],
            "observations": 1000, "batches": 200, "deleted_batches": 41,
            "at_search_limit": false}
}
```

| | R1. Add `pilot_seeds` | R2. Add `counted: false` | R3. Rename `replications` to `pilot` |
| --- | --- | --- | --- |
| Additive: `taktsim-result/1` stays, readers ignore unknown keys (ADR-0024 §2) | yes | yes | no |
| A person can rerun the runs MSER-5 read | yes | no | no |
| Tells a pilot from a run's own detection | yes: absent for one run | yes | no |

**R1.** `replications` keeps its name and now means how many runs the series is the mean
of (no longer "the first ones in seed order"). The text view says
`Warm-up    4 h 55 min, found by MSER-5 in the mean WIP of 10 extra runs, not counted;
left out below`; one run's line is unchanged. `describe`'s result schema gains the key;
the Rust struct `Mser5Report` gains the public field `pilot_seeds: Option<Vec<u64>>`.

## 5. Cost

By count: an experiment of n seeds with `{detect: mser5}` simulates n + 10 runs and
stores n + 10 traces, where it simulated n; each pilot run is folded once for its own
result and once more for the series, as the first ten counted runs were. A run on its
own, a fixed warm-up and a terminating experiment cost what they did.

| Experiment | Runs before | Runs now |
| --- | --- | --- |
| `--seed 1..20` | 20 | 30 |
| `--seed 1..3` | 3 | 13 |
| precision target stopping at k ≥ 10 | k | k + 10 |
| A2's experiments of ten | 10 | 20 |

On the CI, measured as ADR-0027 §8 did (developer's machine, the debug build `cargo
nextest` uses; an estimate only): the per-PR A2 test simulates twice the runs (its folds
are the same) and takes 1,150 CPU-seconds, against 780; the ten A1 cases, ten runs more
each (30 → 40, 20 → 30, 100 → 110), take 460, against about 490 (their warm-ups moved,
and a shorter warm-up refolds less). About 340 CPU-seconds more in all, an estimated
1.5 to 3 minutes more in the `test` and `coverage` jobs on a 4-vCPU runner; ADR-0027
§8's plan (the heavy tests in their own job) still applies if a job nears its limit.
The nightly long-run check took 1,875 CPU-seconds in release (6 threads, 5.5 min),
against about 1,390 before, so an estimated 8 to 16 min on its 4-vCPU runner, under the
step's 50.

## 6. Re-measured: A3, A2, A1

**A3** (`a3_mser5_recovers_the_end_of_a_known_transient`, seeds 10i + 1 to 10i + 10,
window [216 min, 8 h], unchanged): **100 of 100** before and after; min 3.96 h, median
4.2 h, max 6.48 h, none at the search limit. The test calls `detect_warm_up` on ten runs
per experiment, which is what a pilot is; nothing in it changed.

**A2 per pull request** (`a2_coverage_on_the_analytical_cases`, seeds from 1,000,001,
window and floors unchanged), covered of 1,000:

| KPI | Before (ADR-0027 §6) | After | Per case after (`mm1_rho50` / `mm3_rho50` / `tandem_rho50`) | Holds |
| --- | --- | --- | --- | --- |
| throughput | 934 | **943** | 311 / 314 / 318 | [930, 970], each case ≥ 90 % |
| WIP | 924 | **939** | 311 / 315 / 313 | ≥ 900 |
| lead time | 925 | **936** | 309 / 314 / 313 | ≥ 900 |
| utilization, first station | 923 | **940** | 311 / 318 / 311 | ≥ 900 |

**A2 on long runs** (`a2_every_kpi_on_long_runs`, the nightly check, seeds from
20,000,001, window [2,790, 2,910] of 3,000, unchanged), one release run:

| KPI | Before | After | Per case after |
| --- | --- | --- | --- |
| throughput | 2,844 | **2,847** (94.9 %) | 950 / 947 / 950 |
| WIP | 2,857 | **2,860** (95.3 %) | 941 / 962 / 957 |
| lead time | 2,839 | **2,850** (95.0 %) | 946 / 955 / 949 |
| utilization | 2,863 | **2,860** (95.3 %) | 952 / 957 / 951 |

On long runs the cut is a small share of the run, so the bias it causes is small, and
the counts barely move, as ADR-0027 §6 expected.

**A1** (`a1_theory_lies_in_the_simulated_interval`): every comparison passes, every
half-width stays within its bound (WIP and lead time 3.5 to 13.0 % of theory, against
20 %; throughput and utilization 0.6 to 3.1 %, against 5 %), and every wrong theory is
rejected. The warm-ups move with the pilot: for example `mm1_rho90` 9.36 h before, 0 s
now; `tandem_rho90` 6,912 s before, 864 s now; `mm3_rho90` 0 s before, 864 s now.

## 7. The measured improvement

`measure_warm_up_on_uncounted_runs` (ignored, minutes in release): taktsim's rule now, on
the counted seeds of ADR-0027 §6's measurement (2,000 experiments of ten runs a case,
seeds 5,000,000 + 10·i + 1 to + 10), which are apart from every test's seeds (A1 below
10,100, A2 from 1,000,001, the long-run check from 20,000,001). Each row pairs with
ADR-0027's row for MSER-5 on the counted runs: the same counted runs, only the warm-up's
source differs. Covered, of 2,000:

| Case, horizon | Warm-up from | Throughput | WIP | Lead time | Utilization |
| --- | --- | --- | --- | --- | --- |
| `mm1_rho50`, 50 min | counted runs (before) | 1911 | 1854 | 1828 | 1882 |
| | the pilot (now) | 1911 | 1874 | 1858 | 1891 |
| `mm3_rho50`, 50 min | counted runs / pilot | 1907 / 1918 | 1869 / 1889 | 1840 / 1859 | 1884 / 1902 |
| `tandem_rho50`, 50 min | counted runs / pilot | 1910 / 1911 | 1881 / 1891 | 1862 / 1867 | 1896 / 1915 |
| `mm1_rho50`, 100 min | counted runs / pilot | 1890 / 1895 | 1840 / 1871 | 1840 / 1878 | 1870 / 1876 |
| `mm3_rho50`, 100 min | counted runs / pilot | 1898 / 1900 | 1846 / 1871 | 1867 / 1887 | 1871 / 1878 |
| `tandem_rho50`, 100 min | counted runs / pilot | 1891 / 1892 | 1868 / 1872 | 1849 / 1864 | 1900 / 1903 |

Pooled over the three cases (6,000 experiments a row; a count of 6,000 near 94 % has a
standard error of about 0.3 points, and the paired difference less):

| Horizon | Warm-up from | Throughput | WIP | Lead time | Utilization |
| --- | --- | --- | --- | --- | --- |
| 50 min | counted runs (ADR-0027) | 95.5 % | 93.4 % | 92.2 % | 94.4 % |
| | ten other runs (ADR-0027's arm) | 95.8 % | 94.5 % | 93.2 % | 95.1 % |
| | **the pilot (now)** | **95.7 %** | **94.2 %** | **93.1 %** | **95.1 %** |
| 100 min | counted runs (ADR-0027) | 94.7 % | 92.6 % | 92.6 % | 94.0 % |
| | **the pilot (now)** | **94.8 %** | **93.6 %** | **93.8 %** | **94.3 %** |

So the pilot gives what ADR-0027's "other runs" arm promised: about one point more
coverage on WIP and lead time and 0.3 to 0.8 points on utilization, on the same runs.
What is left is ADR-0027's second cause, skewed run means on short runs, which only
longer runs remove: WIP at 94.2 % now sits inside [93, 97] %, lead time at 93.1 % at its
edge. The A2 claim does not change (question 2).

## 8. Tests

- `taktsim-run` unit tests: `a_pilot_lies_half_the_seed_space_away` (the derivation,
  and that a sequence of 100,000 seeds never meets its pilot);
  `a_pilot_wraps_at_the_largest_seed_and_skips_counted_ones`.
- `steady_state.rs`: `a_list_reads_the_mean_of_its_pilot` (the pilot's seeds, worked out
  apart from the library; only the list counted; the warm-up equals `detect_warm_up` on
  the pilot's stored traces; the numbers equal the same list with a fixed warm-up of
  that length; a list of three reads the same ten); `a_pilot_skips_the_seeds_a_list_counts`;
  `a_precision_target_runs_a_pilot_first` (its warm-up is a list's from the same first
  seed); `an_experiment_cut_inside_its_pilot_says_so` (an event limit);
  `a_signal_inside_the_pilot_keeps_what_the_pilot_finished` (the pilot's stored first
  run is the document, not filed under its id); `a_run_leaves_out_its_own_warm_up`
  now also requires `pilot_seeds` absent for one run (the single-seed rule).
- `analytical.rs`: the in-memory experiment follows the new rule (`Rule::Detect` reads
  the pilot; `Rule::DetectOnCounted` keeps the old rule for ADR-0027's measurement, whose
  table it still reproduces); `the_store_path_gives_the_same_numbers` requires the store
  path to agree; the new ignored `measure_warm_up_on_uncounted_runs` (§7). No seed,
  window, floor or count of a test changed.
- Golden results: `fill_steady_state_list` and `fill_steady_state_sequential` change,
  intended: their warm-up is now the pilot's (288 min before, 17,712 s now) and their
  documents name the pilot; `the_cases_state_how_they_stopped` requires `pilot_seeds`.
  The CLI snapshot `run_steady_list_text` changes for the same reason. No golden trace
  changes: a run's records do not depend on the warm-up.
- CLI: `the_warm_up_line_says_how_it_was_chosen` covers the new line. The try-it page's
  step 7 shows the new warm-up line and output, which `examples.rs` checks; step 8's
  output does not change.
- Thread counts: the reference experiments still run on three threads and must give
  the same bytes.

## Consequences

- `taktsim-run`: `warm_up::pilot_seeds` and `PILOT_OFFSET` (crate-private); the pilot
  runs first in `experiment::steady_state`; the coordinator loses its `known` runs, which
  only the old pilot used; `Replications::in_pilot` keeps a pilot cut early from being
  stored or labelled sequential; `Mser5Report::pilot_seeds`; doc comments of
  `detect_warm_up` and `RunRequest::cancel`. `taktsim-cli`: the warm-up line.
- `schemas/cli/describe.json` regenerates (the new key).
- No new dependency, no gate change, no engine or component change, no run id change.
- **Stores of earlier builds.** The experiment id is still over the counted run ids
  (ADR-0025 §10), and the pilot follows from them by a fixed rule, so the model and the
  run set still determine the document. A store written by a build before this change
  holds steady-state experiment documents with the old warm-up under the same ids:
  reusing returns them, and `--no-reuse` reports `run.store_differs`, which says the
  engine changed. Nothing has been released, so no store needs migrating; delete
  `.taktsim/experiments` of a development store.

## Amendments, written with the acceptance

Written where they stand, in the records of #88.

- **ADR-0026 §3**, P3 and "A run on its own": *Amended by ADR-0030:* an experiment's
  MSER-5 reads the mean WIP of its pilot, ten runs with seeds from its first seed +
  2^52 that it does not count; the pilot runs first, for a list and a precision target
  alike; one run keeps its own detection. Its one-way-doors row "Pilot" points here.
- **ADR-0026 §5**: the `warm_up.mser5` key gains `pilot_seeds`; the text line for an
  experiment reads "in the mean WIP of 10 extra runs, not counted".
- **ADR-0007, A3** (question 1): the amended sentence reads "a 'run' is one
  experiment's detection over the mean WIP of ten replications, its pilot, which since
  ADR-0030 it does not count".
- **ADR-0027 §5** "Warm-up" and disagreement 4: resolved by ADR-0030; §6's numbers stay
  as measured then, with a pointer to §6 and §7 here.
- **ADR-0025 §4**: a steady-state experiment with MSER-5 runs ten more runs, its pilot,
  outside `--max-runs` and inside `--max-seconds`.
- **The try-it page** (question 2, written in this change since step 7's output changes
  anyway): step 8's coverage sentence says about 94 (WIP) and 93 (lead time).

## One-way doors

Before v0.1 ships each costs regenerated files; the cost below is after that.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| The pilot: ten runs, seeds `first + 2^52 + j` modulo 2^53, skipping counted seeds; always ten | every steady-state experiment's warm-up, so every number of it | every steady-state golden result; stored experiments of older builds differ | `a_pilot_lies_half_the_seed_space_away`, `a_pilot_wraps_…`, `a_list_reads_the_mean_of_its_pilot`, golden results |
| The pilot is not counted, runs first, stored as ordinary runs; outside `--max-runs`, inside `--max-seconds` | what `--seed` and the budget flags mean in steady state | a changed meaning of a flag | `a_list_reads_the_mean_of_its_pilot`, `a_precision_target_runs_a_pilot_first` |
| One run keeps its own detection | what a single steady-state run says | every single-run steady-state result | `a_run_leaves_out_its_own_warm_up` |
| A pilot cut early: its finished runs are the document | what an interrupted experiment states | a different partial document | `an_experiment_cut_inside_its_pilot_says_so` |
| Result key `warm_up.mser5.pilot_seeds`; `replications` = the runs the series is the mean of | every reader, `compare` in v0.2 | a deprecation | golden results, `describe.json` |
| Public field `Mser5Report::pilot_seeds` | Rust clients that build the struct | every such client | doc test of `Mser5Report` |
| The experiment id stays over the counted runs only | the store | a store change | `check_experiment_filed_under`, `experiment_store.rs` |

## Spec and code disagreements

| # | What | Where | Recommendation | Blocks |
| --- | --- | --- | --- | --- |
| 1 | "The pilot's runs are taken as counted"; "the first min(n, 10) counted runs" | ADR-0026 §3 | replaced by §1; amendment above | no |
| 2 | "A run" in A3 is "one experiment's detection over the mean WIP of its first ten replications" | ADR-0007 (amended by ADR-0026) | question 1 | no |
| 3 | The docs state WIP about 93 % and lead time about 92 % on short runs | ADR-0027 (a), try-it page | question 2 | no |
| 4 | `--max-runs` is "the most replications"; the pilot is on top | ADR-0025 §4 | §3: the pilot is not a replication of the experiment; amendment above | no |
| 5 | `RunRequest::cancel`: "only the lowest seed starts" | `taktsim-run` doc comment | fixed here: for an MSER-5 experiment the pilot's lowest seed | no |
| 6 | The nightly workflow's sizing comment says about 1,390 CPU-seconds; it is now about 1,875 | `.github/workflows/nightly.yml` (a gate file) | the lead session's, with `gate-change`; the step's 50-minute limit still holds | no |

No disagreement with the spec: §6 asks that the detected length be reported and
statistics exclude it, which still holds.

## Questions for the owner

1. **A3's wording (what taktsim claims, principle 4).** A3 reads a "run" as "one
   experiment's detection over the mean WIP of its first ten replications". Now an
   experiment's detection reads ten replications it does not count (its pilot), and
   always ten, also for lists shorter than ten. The A3 test is unchanged and still
   finds 100 of 100. *Recommended:* reword to "one experiment's detection over the mean
   WIP of ten replications, its pilot, which it does not count"; keep the window, the
   count, the model and the seeds. The alternative, keeping the old words, would describe
   a rule taktsim no longer follows.
2. **The coverage the docs state for short runs (principle 4).** ADR-0027 (a) has the
   try-it page say that, on short steady-state runs, WIP intervals cover about 93 % and
   lead-time intervals about 92 %. With the pilot they cover 94.2 % and 93.1 % (6,000
   experiments, §7); per-PR blocks: 939 and 936 of 1,000. *Recommended:* state the new
   numbers ("about 94" and "about 93", written in this change) and keep the claim as the
   owner set it: A2 claimed for throughput and utilization on short runs, every KPI on
   long runs. WIP now lies inside [93, 97] % pooled, but 1.2 points from its edge, with
   blocks of 1,000 spreading over about three points, so claiming A2 for WIP on short runs too
   would need its own test and decision. The alternative is to keep the old numbers,
   which would understate the coverage taktsim now gives.

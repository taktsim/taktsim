# ADR-0026: Steady-state experiments and warm-up

- Status: accepted (2026-12-05, PR #80). Questions 1 (principle 4, narrows ADR-0007's
  A3) and 2 by the owner, explicitly, with the recommendations; the rest by review; §4
  amended by ADR-0033; §2 amended by ADR-0037 (MSER-5 with a calendar)
- Date: 2026-12-05
- Blocks: M9; used by M10 (analytical cases in steady state), and by `compare` in v0.2
  (it reads experiments)
- Spec: §2 principles 2 to 4, §4 Model document (`steady_state, which requires a warm-up
  rule`), §6 Output analysis, §11 (A3); ADR-0007 (A3 window), ADR-0013, ADR-0014 §5
  (MSER-5) and answer 3, ADR-0020 §10, ADR-0024 §3, ADR-0025 §5, §8 and "What this leaves
  ready for M9"

## Context

Spec §6: every experiment declares its type; the loader rejects a steady-state experiment
without a warm-up rule; the warm-up is a fixed period or detected (default MSER-5); the
detected length is reported and statistics exclude it. A3 (spec §11, ADR-0007): warm-up
detection recovers a known transient, "MSER-5 must detect a truncation point between 0.9 L
and 2 L in at least 95 % of 100 seeded runs. Validated with a prototype in M9".

What exists: `taktsim_stats::mser5` and `mser5_timed` (ADR-0014 §5), a KPI fold whose
window can start late (`KpiFold::new(places, start)`, ADR-0025 §1), and an experiment
whose stop decision is a function of a value matrix (ADR-0025 §8). The loader rejects
`type: steady_state` outright (ADR-0020 §10, `model.steady_state_unsupported`).

What is open: the model syntax of a warm-up rule; which series MSER-5 reads and how
replications combine (ADR-0014 leaves it to M9, and the owner's answer 3 says to try the
mean over several replications first); how a precision target meets a warm-up that is
only known after some runs; what the result reports; which errors the loader gives; and
whether the A3 number holds on a real model. This ADR settles them. Measured numbers are
seeded counts, the same on every target; no time is cited, since none was measured on the
reference hardware.

## 1. The model syntax

| | S1. `warm_up: 2h` or `warm_up: {detect: mser5}` | S2. `warm_up: {fixed: 2h}` or `{detect: mser5}` | S3. `warm_up: mser5` as a word |
| --- | --- | --- | --- |
| Reads like the rest of the format (a duration is a duration) | yes | no | yes |
| A detection can gain keys later (`series`, `interval`) | yes | yes | only by a second spelling |
| One spelling per rule | yes | yes | yes |

**S1.** `experiment: {type: steady_state, horizon: 24h, warm_up: {detect: mser5}}`, or
`warm_up: 2h`. `0s` is allowed: it states that the model starts in its steady state, and
it is the rule under which a steady-state run gives the terminating numbers (§8).
`detect` takes only `mser5`; the mapping takes no other key, so the series and its
interval (§3) are fixed in v0.1, and adding an optional key later breaks no model.

The rule is part of the model, so of the model hash and every run id, and not of the
system hash (ADR-0020 §8). Its canonical form is the duration, or `{"detect": "mser5"}`.

## 2. Load-time rules and errors

All at `experiment.warm_up`, each with what was found, what is allowed and an example
(principle 2):

| Case | Error |
| --- | --- |
| `type: steady_state` without `warm_up` | `model.warm_up_required`, at the experiment mapping; example `warm_up: {detect: mser5}`. Replaces `model.steady_state_unsupported` |
| `warm_up` in a terminating experiment | `model.not_allowed`: its start is part of what it asks; example `type: steady_state` |
| a fixed warm-up not shorter than the horizon | `model.not_allowed`; example a tenth of the horizon |
| `{detect: mser5}` with a horizon under 1 µs | `model.not_allowed`: MSER-5 reads 1,000 observations of the horizon (§3) |
| `{detect: mser5}` in a model with a shift calendar (*amended by ADR-0037 §9*) | `model.not_allowed`: a series that stops every night does not settle as MSER-5 assumes; example a fixed warm-up of whole weeks |
| `{detect: welch}`, an unknown key, a bare number, a list | `model.unknown_value`, `model.unknown_field`, `model.wrong_type` as elsewhere |

`--horizon` makes a new version of the model (ADR-0022 §2), and the same rules hold for
it; a horizon that breaks them is refused at `--horizon`, the flag to change. The model
schema states both type rules with `if`/`then`, so a schema validator refuses them too.

## 3. The series MSER-5 reads, and how replications combine

**Series.** The system WIP, `wip()`, averaged over each of 1,000 equal intervals of the
horizon (interval = ⌊horizon / 1000⌋ ns, 86.4 s for 24 h). Each observation is an exact
integer integral in item-nanoseconds divided once by the interval, so the series has the
same bits on every target. An interval cut by the run's end is not an observation.

| | W1. System WIP over equal time intervals | W2. Lead time per delivered unit | W3. The observable a model names |
| --- | --- | --- | --- |
| Every replication has the same grid, so a mean over runs is elementwise | yes | no: unit *i* is at a different time in each run | depends |
| Sees a line filling | yes, directly | late: a unit's lead time is known only when it leaves | depends |
| Defined for every v0.1 model with a Source | yes | no unit delivered, no series | needs a rule per KPI |
| Model syntax needed now | none | none | `series:` |

**W1.** W3 can come later as an optional `series` key with `wip()` as its default.
1,000 observations give 200 batches of five and a search over the first 100 (ADR-0014
§5): a resolution of a two-hundredth of the horizon, and a warm-up of up to half of it.

**Replications.** ADR-0014 answer 3: try the mean over several replications first.

| | P1. Each run's own warm-up | P2. The mean of all counted runs | P3. The mean of the first ten in seed order |
| --- | --- | --- | --- |
| One window for the experiment (ADR-0025 §5 keeps `over` single) | no: windows differ | yes | yes |
| A3 on the test model (§7), in [0.9 L, 2 L] | 85 of 100 (single runs) | — | 100 of 100 |
| Known before a precision target's stop rule reads a value | yes | no: moves with every run | yes, after a pilot |
| Same document whatever the stop point past ten | — | no | yes |

*Amended by ADR-0030 (owner, 2026-12-05):* an experiment's MSER-5 reads the mean WIP of its pilot, ten
runs with seeds from its first seed + 2^52 that it does not count; the pilot runs first,
for a list and a precision target alike; one run keeps its own detection (ADR-0030 §1–3).

**P3**, with n₀ = 10 (ADR-0014 §3) as the pilot: the first min(n, 10) counted runs in
seed order, their series summed in that order and divided by their count. A list runs
as before, then every counted run's KPIs move to the warm-up found (a second fold of its
stored trace from that time). A precision target needs the warm-up before its stop rule
reads a value, so the first ten seeds run as a list (the pilot), and then the sequence
runs from the first seed again: the pilot's runs are taken as counted, and each further
run's KPIs are moved as it arrives, before the sequencer sees them. A pilot that ends early
(the clock, a signal, an event limit) ends the experiment with what it counted, the
warm-up from those runs. The stop decision is still a function of the value matrix and the
counted prefix (ADR-0025 §8), and no thread count reaches a byte.

**A run on its own** (one seed) has a pilot of one: its own WIP. Its stored result is
that answer, so the result of one run is the same document whether it is read alone or
from the store.

## 4. What the statistics exclude

| | E1. KPIs after the warm-up, M7's counters over the whole run | E2. Everything after the warm-up |
| --- | --- | --- |
| `items_alive = created − disposed` still holds on the document | yes | no |
| `run.metrics_differ` (fold against the engine's counters) unchanged | yes | needs a second set |
| A count over the whole run can be mistaken for a steady-state count | yes, `over` says which | no |

**E1.** Every KPI row (`throughput`, `wip`, `held`, `state_shares`, `utilization`,
`lead_time`) is folded over `[w, end]`: a unit counts if it is delivered at or after w,
whenever it was released; a level and a state are integrated from w. `created`,
`delivered`, `scrapped`, `consumed` stay over `[0, end]`, and `items_alive` at the end.
Each metric's `over` states its window (ADR-0024 §3 has one `over` per metric). The text
view leaves the whole-run count off the output line when the rate is over another window.

**A run's stored result for a steady-state model is over its own warm-up.** ADR-0025
expected a run's document to stay over `[0, end]` as a cache for w = 0 (disagreement 2).
A steady-state run is a different run (its model hash differs), and a stored result over
`[0, end]` would state numbers its model says to leave out. An experiment refolds a run's
stored trace only when its warm-up is not the run's own. (*Amended by ADR-0033 §7:* a run
of a model whose warm-up MSER-5 detects is never stored without its trace, since `run
--no-traces` refuses such a model, so this refold always finds it.)

**Too short.** A run whose series has fewer than 15 observations (a run cut early) has a
warm-up of the whole run: no KPI row has a value, a declared observable is `unreported`
as `undefined`, and the result says why (§5). Nothing is guessed.

## 5. What the result document reports

*Amended by ADR-0030 (owner, 2026-12-05):* `warm_up.mser5` gains `pilot_seeds`, and
`replications` is how many runs the series is the mean of; an experiment's text line
reads "in the mean WIP of 10 extra runs, not counted" (ADR-0030 §4).

A new optional key, present exactly for a steady-state result; nothing else changes in
`--format json` but the KPIs' `over.from`:

```json
"warm_up": {
  "rule": "mser5",
  "length": "288min",
  "mser5": {"series": "wip()", "interval": "86.4s", "replications": 10,
            "observations": 1000, "batches": 200, "deleted_batches": 40,
            "at_search_limit": false}
}
```

`rule` is an open word (`fixed`, `mser5`). `length` is where every KPI window starts.
`deleted_batches` and `at_search_limit` are left out when the series was too short to
search. `at_search_limit: true` means the minimum lay at half the run: the warm-up may be
longer than the run can show, and the text says to try a longer horizon. The result format
stays `taktsim-result/1`: readers ignore unknown keys (ADR-0024 §2).

The text view adds one line, first among the facts:
`Warm-up    4 h 48 min, found by MSER-5 in the mean WIP of the first 10 runs; left out
below`, or `5 h, as the model says; left out below`, or `the whole run: 12 observations
are too few for MSER-5, which needs 15`.

## 6. Determinism

The series are integer integrals over a fixed grid; the mean is summed in seed order and
divided once; MSER-5 is ADR-0014's, with IEEE operations only and no fused multiply-add;
the pilot is fixed by seed order; no `HashMap` is iterated. The reference experiments
(§8) run each case on the default thread count and on three threads and require the same
bytes; the `test` job runs them on every tier-1 target, so one snapshot proves the bytes
equal across targets.

## 7. A3 on a real model: the measurement

Model `benchmarks/models/fill_steady_state.yaml`: a Source every minute, a buffer of 120,
a press at 2 min (lognormal, σ = 0.3), a queue, `pack` at 1 min (exponential, 50 % busy),
a Sink, 24 h. The buffer fills at one part per two minutes, so L = 120 / (1/min − 1/2 min)
= 240 min; after it the WIP moves only with the small queue at `pack`. Experiment i reads
the mean WIP of seeds 10i + 1 to 10i + 10, i = 0..99, through `detect_warm_up`. Fixed here,
never changed.

| Case (seeded counts, the same on every target) | In [0.9 L, 2 L] of 100 | Detected |
| --- | --- | --- |
| Test model, mean of 10 (the A3 test) | **100** | min 3.96 h, median 4.2 h, max 6.48 h; none at the search limit |
| Test model, single runs | 85 | late ones up to the search limit, 12 h |
| `pack` at 80 % (mean 1.6 min), mean of 10 | 92 | one at the search limit |
| `pack` at 80 %, single runs | 80 | |

The mean of ten passes ADR-0007's window with room. The limit is the one ADR-0014
measured on synthetic data: once the transient is over, MSER-5's choice among later
truncation points depends only on the shape of the noise, not its size, so averaging runs
does not help there, and strongly autocorrelated WIP (a busy station downstream) makes a
late truncation win more often. Such a result is still honest: it leaves out more than
needed, and states its length; at the limit it says so. Question 1 asks how A3 should
read. The A3 test is stricter than "95 of 100": it also fails if any one experiment ends
at the search limit, since on this model none does, and one that did would mean
detection changed.

## 8. Tests

- **Stats:** `a_hand_computed_series_with_spread_inside_its_batches` (MSER-5 by hand, with
  the timed warm-up end); the level series by hand (`series.rs`); property
  `wip_series_adds_up_to_the_wip_integral` (the series' integrals sum to the fold's
  integral over whole intervals, and sampling changes no other number).
- **Model:** the malformed corpus gains `experiment-warm-up-*.yaml` and
  `experiment-steady-state.yaml` now expects `model.warm_up_required` at
  `experiment.warm_up`; `steady_state.rs` (normalized form, hashes, `--horizon`, messages);
  the schema states the type rules (`the_schema_states_which_experiments_take_a_warm_up`).
- **Run:** `warm_up_recovery.rs` (A3, §7); `steady_state.rs`: a run's own warm-up equals
  `metrics_of_trace` and `detect_warm_up` on its trace; a fixed warm-up starts every KPI
  window; a list reads the mean of its first ten; a precision target's pilot gives the
  warm-up of the list of those ten seeds; a cut run reports no KPI; properties
  `a_zero_warm_up_gives_the_terminating_numbers` and
  `a_detected_warm_up_stays_in_the_first_half`.
- **Golden results:** two new reference experiments, `fill_steady_state_list` (seeds 1..12)
  and `fill_steady_state_sequential` (precision 1 %), and the reference model
  `fill_steady_state`. No existing golden result changes.
- **CLI:** snapshots of a steady-state run, a list with MSER-5, a list with a fixed
  warm-up, and the JSON; the try-it page's step 7 runs in CI and must show the warm-up
  line the run prints.

## Consequences

- `taktsim-model`: `ExperimentKind::SteadyState`, `WarmUp`, `WARM_UP_OBSERVATIONS`,
  `Experiment::warm_up`; `LoadErrorKind::WarmUpRequired` replaces `SteadyStateUnsupported`;
  the model schema regenerates.
- `taktsim-stats`: `KpiFold::sample_wip`, `KpiReport::wip_series`, `LevelSeries`.
- `taktsim-run`: the `warm_up` module; `WarmUpReport`, `Mser5Report`, `detect_warm_up`;
  `ResultDocument::warm_up`; `metrics_of_trace` takes `R: Read + Clone`, since MSER-5
  reads a trace twice. `describe` regenerates for the result schema.
- No new dependency, no gate change.
- Cost, by count, not time: a steady-state run with MSER-5 folds its trace up to twice; an
  experiment folds each of its first ten runs once more for the series, and each run
  whose own warm-up differs once more, on the coordinator's thread. Measuring it on the
  reference hardware belongs to M13's baseline.
- Not done, by intent: batch means with the autocorrelation check (spec §6 allows, the
  roadmap defers; question 2); a `series` key; per-replication windows.

## One-way doors

Before v0.1 ships each costs regenerated files; the cost below is after that.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| Model syntax: `type: steady_state`, `warm_up: <duration>` or `{detect: mser5}`; `0s` allowed | every steady-state model | semver major for a renamed key; new optional keys are free | `steady_state.rs` (model), corpus |
| Load rules of §2 and the error `model.warm_up_required` (replacing `model.steady_state_unsupported`) | scripts reading error types | a deprecation; relaxing a rule later is free | malformed corpus, `errors_say_what_to_write` |
| Series: system WIP over 1,000 equal intervals of the horizon; MSER-5 as in ADR-0014 | every detected warm-up, so every steady-state number | every steady-state golden result | `a_run_leaves_out_its_own_warm_up`, golden results |
| Pilot (since ADR-0030: ten uncounted runs, ADR-0030 §1): the first min(n, 10) runs in seed order; a precision target runs it first | which runs decide the warm-up | every steady-state experiment's numbers | `a_list_reads_the_mean_of_its_first_ten_runs`, `a_precision_target_runs_a_pilot_first` |
| KPIs over `[w, end]`, M7's counters over `[0, end]`; a steady-state run's stored result over its own warm-up | every reader of a steady-state document | a format and store change | `windows_start_at` in `steady_state.rs` |
| `warm_up` key and its fields; `length` = the whole run when too short | every reader, `compare` in v0.2 | a deprecation | CLI JSON snapshot, `a_run_too_short_for_mser5_reports_no_kpi` |
| Public API: `WarmUp`, `WARM_UP_OBSERVATIONS`, `LevelSeries`, `sample_wip`, `wip_series`, `WarmUpReport`, `Mser5Report`, `detect_warm_up`, `metrics_of_trace` bound | every client of the crates | every client | doc tests |
| A3 model, seeds, window, count | the v0.1 claim | never move; a new test beside it | `a3_mser5_recovers_the_end_of_a_known_transient` |

## Spec and code disagreements

| # | What | Where | Recommendation | Blocks |
| --- | --- | --- | --- | --- |
| 1 | "In at least 95 % of 100 seeded runs": the test reads a run as an experiment whose MSER-5 reads the mean of ten replications, as the owner's answer 3 to ADR-0014 directed; on single runs the count is 85 | ADR-0007, A3 | question 1 | no |
| 2 | "A run's document stays immutable, and over `[0, end]`. It is a cache for w = 0 only" | ADR-0025, "What this leaves ready for M9" | §4: a steady-state run's stored result is over its own warm-up; a terminating run's is unchanged. Amendment to that paragraph, written with the acceptance | no |
| 3 | "Statistics exclude it" could cover M7's counters | spec §6 | §4, E1: the KPIs exclude it; the counters describe the run and say so in `over` | no |
| 4 | ADR-0014's Consequences leave the series and the combination to M9 | ADR-0014 | §3 settles them | no |
| 5 | `type: steady_state` "rejected until M9" | ADR-0020 §10, answer 7 | resolved here; ADR-0020's text stays as history | no |
| 6 | The warm-up rule is in the model hash, so changing a fixed warm-up reruns every run although the traces are the same | ADR-0024 §6, ADR-0025 disagreement 9 | the same question as ADR-0025 question 8 (a run id without the experiment section); nothing new here | no |
| 7 | Batch means "allowed for single long steady-state runs only after an autocorrelation check passes" | spec §6, roadmap M9 | deferred, as the roadmap says; question 2 | no |

## Questions for the owner

The owner answered both with the recommendation (2026-12-05, PR #80). ADR-0007's A3
and ADR-0025's "What this leaves ready for M9" are amended where they stand.

1. **How should A3 read? (what taktsim claims, principle 4)** On the test model, MSER-5 on
   the mean of ten runs finds the end of the transient in 100 of 100 experiments. On single
   runs it is 85 of 100, and with a busier station downstream 92 (mean of ten) and 80
   (single runs): MSER-5 is weaker when the work in progress moves slowly. *Recommended:*
   keep ADR-0007's window and count, read "run" as "an experiment's detection over the mean
   of its first ten replications", which is what taktsim does, and say in the docs that a
   single run's warm-up is less sure and that a steady-state answer wants a list of seeds.
   The alternative, requiring 95 of 100 on single runs, fails with the method, not the code.
2. **Batch means with an autocorrelation check: after v0.1?** The spec allows them for one
   long run; the roadmap defers them unless you want them. *Recommended:* after v0.1.
   Independent replications already give every steady-state number its interval.

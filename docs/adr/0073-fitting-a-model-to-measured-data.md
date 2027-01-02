# ADR-0073: Fitting a model to measured data

- Status: accepted (2027-01-02, PR #373); §1, §4 completed
- Blocks: M49 to M51
- Amends: spec §4 to §7, §10, §15; ADR-0019 §3, §7; ADR-0020 §8; ADR-0036 §3, §8, §9
- Evidence: `benchmarks/statistics/adr-0073/`

## Context

`compare` says that a model is off; `calibrate` changes its numbers until it is not. M51 needs it.

```sh
taktsim calibrate line.yaml weeks.csv --checks line.checks.yaml --seed 1..20 \
  --max-runs 5000 --max-seconds 600 --out line.fitted.yaml
```

## Decision

### 1. What is fitted: the key `fit` in the checks file

```yaml
fit:
  held_out: 20    # the last 20 periods are judged, not fitted
  values:
    - {value: components.weld.cycle_time, within: [0.5, 2]}
    - {value: components.weld.stops.jam.duration.sigma, within: [0.5, 2]}
```

- `value` is a path as in `--set`, or several that move together: of cycle and setup times, a stop's
  `every` and `duration`, `mtbf`, `mttr`, and shares of scrap and rework, up to 100 %.
- **One factor is fitted for each,** `within` the limits. A distribution keeps its shape.
- **A shape** (`sigma`, `cv`, `shape`) is fitted for a stop's `duration` only, by maximum likelihood
  from the rows of its `stop_length` check. A stop that waits for people is refused: its rows include
  the wait.
- `held_out` counts after `periods.except`. At least two periods are fitted and two held out.
- **`compare` then judges the held-out periods only.** Its document says so in `held_out`; other rows
  are unused, `fitted_period`.
- **Poor data are refused before any run:** `calibrate.data_quality`, exit 1, if `check-data` scores the
  file below `fit.quality` (0.98, ADR-0075 §3). What it cannot tell stands beside the verdict.

### 2. The search: Gauss-Newton steps, in our own Rust

- **The score** of a value is its gap in standard errors of both sides (ADR-0036 §7); that of a model is
  the root of their mean square. To steer, a standard error is at least 1e-4 of the value, and a value
  without spread counts as 0; the report shows `compare`'s score.
- Each round tries each factor a tenth up and solves for the step with the smallest score, a shorter one
  if that fails. The seeds stay.
- **It stops when a step changes the gaps by less than a tenth of a standard error,** not once within
  the thresholds.
- **The model judged has the fitted values rounded to four significant digits.** The same inputs give
  the same model, byte for byte, on every platform, unless `--max-seconds` ends the search.
- `--max-runs` and `--max-seconds` are required (ADR-0019 §4). The search stores no runs.
  `precision` and `mser5` are refused: seeds and warm-up must stay.

### 3. How sure a fitted value is

- **Each has a 95 % interval:** each fitted period's and run's distance from the mean, carried through
  the last step's equations; Student's t with the fitted periods in which its main check has a value,
  less one. It held 694 of 720 true values.
- **Each value is also run at both limits of `within`.** If the equations read the change of the gaps
  there as no more than the half-width, or as less than a quarter of the way towards it, or if the model
  gives no value there, the interval reaches to that limit, in logarithms of the factor: slopes
  claim too much where a station stops limiting the line.
- **A value's growth** is how many times wider its interval is because the others are free too: |Jᵢ|
  over the length of what other columns leave of it, with J the change of each gap per factor. In trials
  it was at most 2.7 where the checks suffice, else at least 24.
- **No model is written if a growth is above 10, or an interval covers the whole of `within`.** The
  answer names the values, and the metric of their components that in the runs already made brings the
  growth below 10, if one does.
- **An imprecise value is still written.**
- In 180 trials with a fast station beside a bottleneck and only the latter's checks, 129 gave no model
  and none could be `calibrated`. With about 8 stops a day, 57 of 60 gave one.
- **Where an interval reaches a limit, document, certificate and text say that the others may be too
  narrow too:** in those 180 the bottleneck's held its true time in only 139.

### 4. The verdict

The fitted model is run with 200 new seeds, those after the highest of `--seed`. 200 of `--max-runs` are
kept for them, and a smaller budget is refused. More runs do not reject a right model more often: at
most 5 % of cases, on the held-out part. `compare`'s unchanged rule judges it on the fitted and on the
held-out periods. The first row that applies holds:

| `reason` | When | `verdict` | Exit |
| --- | --- | --- | --- |
| `not_told_apart` | §3; nothing was judged | `cannot_tell_yet` | 5 |
| `budget`, `cancelled` | it ended before the verdict; likewise | `cannot_tell_yet` | 3, 4 |
| `not_settled` | 50 rounds and still moving; likewise | `cannot_tell_yet` | 5 |
| `differs` | a value differs, on either part | `rejected` | 5 |
| `not_judged`, `too_few_readings`, `readings_fall_short` | as in `compare` | `cannot_tell_yet` | 5 |
| `at_bound` | an interval reaches a limit of `within` | `partially_calibrated` | 0 |
| `not_shown_within` | as in `compare` | `partially_calibrated` | 0 |
| | every value is shown within, on both | `calibrated` | 0 |

- **`partially_calibrated`, exit 0, can hide a model that is off.** With a station 10 % slower after the
  fit and 20 held-out days, 37 of 60 were `rejected`, 23 `partially_calibrated`, none `calibrated`.
- A right model was `calibrated` in 34 of 60 cases with 20 held-out days, 54 with 40 and 55 with 80.

### 5. What comes out

- `taktsim-calibration/1`: verdict and reason; each fitted value before and after, as `--set` takes it,
  its interval and the check that says most about it; each check's gap before and after; both
  comparisons; seeds, runs, hashes.
- `--out` writes the input's text with only the fitted numbers replaced, or, where that cannot be done,
  the whole model in one file. It refuses a file that exists. A `rejected` model is written without a
  certificate; where nothing was judged, nothing is written.

### 6. The certificate

- `line.fitted.certificate.json`, `taktsim-certificate/1`, beside the model: verdict, system hash,
  versions, hashes of data and checks file, periods, values with intervals, gaps with thresholds, the
  judged experiment's id, and the date, which alone differs between equal calls.
- **It is stale when the system hash or a version in the run id (ADR-0024 §6) is another,** so every
  release ends every certificate.
- **What holds for one date stays out of it:** the exceptions of M46 and the fill of M47 get top-level
  sections.
- `run` says on stderr which verdict the model has and whether `--set` changed it; that it has no
  certificate only with `--details` or as JSON. A stale certificate is the warning
  `run.certificate_stale`, not exit 5.
- **Drift:** a value more than `fit.drift` (10 %) beyond both its interval and that of the input's
  certificate gives the warning `calibrate.drifted`.

### 7. The crates

**`taktsim-calibrate`, new, is the search in pure numbers,** with no new external crate.
`taktsim_run::calibrate` does the rest. Order: units ← stats ← calibrate ← run ← cli.

### 8. What a fit has to reach

Fixed before the code:

- **On the first 20 of the 200 lines in `lines.csv`** (two to five stations; seeds in `simulate.py`), 20
  days fitted and 80 held out: on at least 16, cycle times within 2 % and times of stops within 30 % of
  the true ones, and `calibrated`, in 5,000 runs.
- **On all 200:** the intervals hold at least 90 % of the true values, for each kind of value.
- **On the fitted weeks of the two public logs:** no value further off than its threshold, and a score
  no higher than with the v0.5 reality check's hand-fitted values.
- **No model** where two values cannot be told apart (`poor`, `same`), and never `calibrated` for the
  fast station above (`idle`).

## Rejected

- `fit` in the model: it would change every run id.
- The three searches of spec §6, each slower; Python optimizers.
- Keeping a value that is not told at its start.

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The command, flags, codes and names | scripts and agents |
| `fit`, and what `compare` then judges | every checks file with it |
| Both formats, verdicts and reasons | new versions |
| What makes a certificate stale | every certificate |
| The search and its rounding | other values from the same data |
| The crate's name | cannot be taken back |

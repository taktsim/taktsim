# The v0.2 reality check: a heavy-clay brick line

Until now `compare` had only seen data that taktsim made itself. This is the
first real factory: an agent took public measured data, built a model of the
station they describe with what `main` offers (with `compare` over shift
calendars from PR #123), fitted it on seven weeks and compared it with six
other weeks. The roadmap asks for this check after M15a to M15c ("Reality check
after M15a to M15c"). The model and the data are in
[`benchmarks/reality-check/`](https://github.com/taktsim/taktsim/tree/main/benchmarks/reality-check).

## In short

- **The data.** A real brick plant in Cyprus. The data cover one station of the
  line, 105 working days in two campaigns, one shift a day, and every stop with
  its reason. They are
  under CC BY 4.0, so the derived files are committed with credit to the
  authors.
- **How far off.** On the stop pattern (the share of time running, down and in
  changeover) the model is within about 3.5 percentage points of the plant, on
  the weeks it was fitted on and on the held-out weeks. On good pieces a day
  it is 6 % high on the fitted weeks, 1 % high on the held-out weeks and 6 % high
  after the plant's improvement cycle.
- **What that is worth.** Less than those numbers suggest. The plant's output
  swings far more from day to day than the model's (about 40 % against 11 %),
  because its products run at very different speeds and the data do not say
  which product ran when. `compare` judges the gap against the model's own
  spread, so its ± understates the real uncertainty by about three times.
- **`compare` says "failed"** (exit code 5) on every stretch. No value differs;
  the failure comes from one value that cannot be judged: planned time off,
  which the model can only hold fixed (as a break), so it has no spread.
- **Missing before M18 and the tutorial.** Planned stops at varying times;
  time off decided on the day; scrap as a metric `compare` can check; and
  fixes to `compare` itself (issues 3 to 7). All of them are engineering. One of them may touch
  scope: the owner's question is at the end.

## 1. The data and their licence

**Source.** Panos Ntoas and Andreas Kyprianou (University of Cyprus), *Overall
Equipment Effectiveness and Downtime datasets in Heavy Clay production line*,
Zenodo, version 2,
[doi:10.5281/zenodo.24553268](https://doi.org/10.5281/zenodo.24553268).

**Licence.** Zenodo's record gives CC BY 4.0 (its metadata, read on
2026-12-07). That licence allows copying and changing the data, for any use,
with credit and a note of what changed.
[`benchmarks/reality-check/README.md`](https://github.com/taktsim/taktsim/tree/main/benchmarks/reality-check/README.md)
gives both.

**The second candidate** was a University of Trier event log on figshare
([doi:10.6084/m9.figshare.20130794](https://doi.org/10.6084/m9.figshare.20130794)).
Its licence file is also CC BY 4.0, but it is not used here. It comes from a
model factory built from construction-kit parts, not a real plant, and it is a
1.1 GB XES log. It stays the candidate for a line of several stations.

**What the data hold.** The plant extrudes clay into a column and cuts it into
bricks. This station is the line's bottleneck, and every measurement is taken
there.

- One shift a day, 07:15 to 15:30, Monday to Friday.
- Per day: good pieces, total pieces, run time, planned and unplanned stop
  time, and OEE with its three factors.
- Per stop: start, end, reason, type (unplanned, planned and counted in OEE,
  planned and not counted), where the cause came from, and the product
  running.
- Two campaigns:
  - **baseline:** 22 September to 18 December 2025, 62 days, 635 stops;
  - **after an improvement cycle** (Lean Six Sigma): 30 January to 3 April
    2026, 43 days, 540 stops.

**Handling.** The files were downloaded into a folder of their own, outside the
repository. They were read only as data, by a standard-library Python script
run with `python3 -I`.

## 2. The model

```text
clay (Source) → extruder (Machine) → quality (Inspection) → packed (Sink)
                  └ one-shift (ShiftCalendar): 07:15–15:30, Mon–Fri, holidays
```

**Fit and comparison.** The model was fitted on the first seven weeks (22
September to 7 November 2025, 33 days). It was compared on the next six weeks
(10 November to 18 December, 29 days), which the fit never saw. It was also
compared, unchanged, on the 43 days after the improvement cycle.

**Fitted parameters.** `make_observations.py fit` computed each one from the
fit weeks.

| Part of the model | Value | From |
| --- | --- | --- |
| cycle time | 657 ms | the stop log's running time ÷ total pieces |
| time between failures | exponential, mean 58.4 min of up time | up time ÷ 211 unplanned stops |
| repair time | lognormal, mean 14.4 min, σ 0.80 | the 211 unplanned stops |
| changeover | lognormal, mean 16.6 min, σ 0.48 | the 42 material changeovers |
| when changeovers happen | every 24,116 pieces: two variants alternating (`sequence`) | total pieces ÷ changeovers |
| scrap | 1.28 % | 1 − good ÷ total |
| cleaning and quality control | a 25-minute break, 14:50–15:15 | their 25.1 minutes a day |

**Shifts and dates.**

- Holidays: 1 and 28 October 2025, and 23 February, 25 March and 1 April 2026.
- Clock changes: Cyprus left summer time on 26 October 2025 and entered it on
  29 March 2026, each one an `offset_changes` entry.
- The plant's timestamps carry no offset, so the checks read them in the run's
  local time (`naive_offset: run`).

**What `compare` checks.** Over each day's shift:

- good pieces per second, within 5 %;
- the station's share of time in each state (running, down, planned time off,
  changeover), within 3 percentage points.

A stop for "no production scheduled" is left out of the shares
(`ignore_codes`), because the model cannot stop for it.

## 3. How far the model was from the data

Each stretch ran 30 replications (seeds 1 to 30) and was compared over every
shift in it. For each value, `compare` gives a 95 % interval for the gap
between model and plant, corrected for judging four values at once (98.75 % per
value).

**Good pieces per second** (the plant's mean over the stretch):

| Stretch | Shifts | Model | Plant | Gap | 95 % interval of the gap |
| --- | --- | --- | --- | --- | --- |
| fitted weeks | 33 | 1.082 | 1.020 | +6.1 % | +0.6 % to +11.6 % |
| held-out weeks | 29 | 1.084 | 1.076 | +0.8 % | −4.4 % to +6.0 % |
| after the improvement cycle | 43 | 1.080 | 1.018 | +6.1 % | +0.7 % to +11.5 % |

**Share of time in each state** (model / plant, in % of shift time):

| Stretch | Running | Down | Planned time off | Changeover |
| --- | --- | --- | --- | --- |
| fitted weeks | 72.0 / 71.9 | 18.5 / 18.7 | 5.1 / 5.1 | 4.4 / 4.3 |
| held-out weeks | 72.2 / 68.7 | 18.4 / 21.9 | 5.1 / 5.7 | 4.4 / 3.7 |
| after the improvement cycle | 71.9 / 71.2 | 18.7 / 20.1 | 5.1 / 2.2 | 4.4 / 6.4 |

**How to read these numbers.**

- **The stop pattern holds up.** On the held-out weeks the model runs 3.4
  points more and is down 3.5 points less than the plant: the plant had more
  stops in those weeks (one every 44 minutes of up time against one every 58).
  `compare` cannot show these gaps are within 3 points, but nor can it show they
  are beyond. Only the changeover share is shown within its threshold, in all
  three stretches.
- **The model is 6 % high on good pieces, even on the weeks it was fitted on.**
  The cause is clear: in the fitted weeks, 25 minutes a day (5 % of the shift)
  had no production scheduled. The model cannot stop for that, and the plant's
  daily count includes those minutes.
- **The 1 % gap on the held-out weeks is luck.** Two errors cancel there. The
  model still cannot stop for the 18 minutes a day with no production
  scheduled, which makes it high. The plant ran faster products, 606 ms a piece
  of running time against 657 ms in the fitted weeks, which makes the model
  low. The fit cannot know that.
- **The improvement cycle did not change the plant's output** (30,225 good
  pieces a day after it, against 30,301 before). It changed where the time
  went:
  - no production scheduled rose to 66 minutes a day;
  - cleaning and quality control fell from 25 to 11 minutes a day;
  - changeovers became more frequent and longer (1.56 a day of 19 minutes);
  - scrap rose from 1.3 % to 3.2 %.

  The old model gets the total about as right as before (6 % high) and the
  pieces wrong: it overstates planned time off by 2.8 points and understates
  changeovers by 2.1. `compare` judges the changeover share "agrees (shown
  within 0.03 share)": the gap is real, but smaller than the threshold.

**The accuracy statement, and its limit.** `compare` builds its interval from
the spread of the model's replications. It assumes that the plant's shifts
vary the way the model's do (ADR-0036 §7). For the stop shares that is close:
the plant's day-to-day spread is 1 to 2.3 times the model's. For good pieces it
is not:

| Stretch | Plant, spread of one shift | Model, spread of one shift |
| --- | --- | --- |
| fitted weeks | 0.50 pieces/s (49 % of the mean) | 0.12 pieces/s |
| held-out weeks | 0.41 (38 %) | 0.11 |
| after the improvement cycle | 0.42 (41 %) | 0.13 |

The plant's days run from 9,170 to 64,020 good pieces. Its products run at very
different speeds: on the few days with a single product, one made 2.4 pieces a
second of run time and another 1.0. The model has one cycle time for all of
them.

Measured with the plant's own spread, the mean of the 29 held-out days is only
known to about ±14 %, not the ±5 % that `compare` shows. So the honest
statement on good pieces is this: **the model is not shown to be wrong, and
these six weeks cannot tell a model 10 % off from a right one.**

**Why the verdict is "failed".** Each stretch exits with code 5: "failed: 0 of
5 values differ, 1 not judged". The planned time off is a fixed break in the
model, so all 30 replications give exactly 5.05 %. A value without spread
cannot be judged (`no_spread`), and a value not judged fails the comparison
(ADR-0036 §7). The comparison is right to refuse a claim it cannot support.
But any model with a fixed break, compared on a state that includes "off",
fails the same way (see issue 4 below).

## 4. What the model could not say

Each gap is marked:

- **engineering**: M16 to M18 can take it in;
- **scope**: it needs something from "Moved out of v0.2" or a later tier, so it
  is the owner's call;
- **data**: the data do not hold it, and nothing in taktsim would change that.

| # | Gap | Effect here | Mark |
| --- | --- | --- | --- |
| G1 | **Planned stops at varying times.** Cleaning and quality control happen at a different time every day (from 07:15 to 15:23); a Machine has one kind of failure, and a break is fixed. | Cleaning is a fixed break. Its share cannot vary, so `compare` cannot judge it and fails. | engineering: a second kind of stop on a Machine, or planned stops drawn from a distribution. It feeds M18's availability. If the owner counts cleaning as *maintenance* (v0.5), it is scope: question 1 below. |
| G2 | **Time off decided on the day.** "No production scheduled" (23 stops, about an hour each) and overtime (31 March 2026, stops logged after 15:30) are known only afterwards; a calendar holds whole-day holidays only. | Most of the model's 6 % excess of good pieces in the fitted weeks. The six overtime rows are unused (`outside_shifts`). | engineering: dated exceptions to a calendar for part of a day, closed or extra, as an M16 follow-up. M18 needs them too: the plant's OEE leaves this time out of planned time. |
| G3 | **Products of different speed.** taktsim can do this: `cycle_time_by_variant` with a `sequence`. The data give no pieces or run time per product; only 9 of 62 days ran one product. | One cycle time. The model's daily spread is about a quarter of the plant's. | data |
| G4 | **Scrap.** The model scraps at the fitted rate, and the scrapped pieces are in the observations. `compare` cannot check `scrapped(quality)`: its error `checks.not_comparable` lists lead time, state shares, throughput and WIP. | Scrap tripled after the improvement cycle, and nothing caught it. | engineering: scrap and inspection outcomes as metrics for `compare`. M18's quality factor needs them. |
| G5 | **OEE.** The plant reports OEE and its three factors every day. | Not compared. | engineering: M18, as planned. This is the first check to add once M18 lands. |
| G6 | **The rest of the line.** The dryer, kiln, hacking station and racks appear only as causes of this station's stops (the hacking station caused 181 of 635). | One station is modelled. Its stops stand for the whole line's. | data first (no per-station events). A model of the line would then need a batch process for the kiln and conveyors and stores: Line vocabulary, scope. |
| G7 | **Order lists.** The plant's production plan (which product, how many, when) is not in the data. | Two variants alternate after the mean number of pieces between changeovers. | data; order lists are also in "Moved out of v0.2" (scope), but these data could not use them. |
| G8 | **Assembly.** This line has none. | — | — |
| G9 | **The what-if** ("how much more would the plant make with half the unplanned stops?") needs `--set` and the run-against-run comparison of M15b (PR #120, still open). | Not run. | engineering, already in v0.2: run it once #120 merges. |

## 5. What was confusing as an agent user

The agent read `describe`, `schema` and the errors, as the tutorial's agent
will. What worked well:

- Every refusal named the field, what it found and a valid example: a count
  without its unit, two codes for one state, a metric that `compare` cannot
  check.
- `naive_offset: run` handled a plant clock without offsets.
- The unused rows were listed with their reasons, which made the converter's
  overtime bug visible at once.

The rest, each a proposed issue:

1. **`taktsim schema Machine` prints the whole model schema, titled
   "Machine".** The agent had to find `Machine` among the variants of
   `$defs.Component.oneOf` itself. Proposed: give the component's own schema.
2. **The metric names are not in `schema checks`.** `metric` is a free string
   there. The agent learned the names from a run's `metrics` and the comparable
   ones from an error. Proposed: list them in the checks schema, or in
   `describe`.
3. **Exit code 5 is unexplained in `describe`.** Its `error_types` list is
   empty, so an agent cannot tell from `describe` that 5 means "the comparison
   failed". The headline "failed: 0 of 5 values differ, 1 not judged" also does
   not say that the one value not judged is why. Proposed: describe exit 5, and
   name the reason in the headline.
4. **A fixed break makes every comparison with "off" fail.** A value that the
   model holds constant is `not_judged` (`no_spread`), even when the plant
   measured it over 29 shifts with a spread of its own. Proposed (ADR-0036
   amendment): judge it against the plant's spread (a one-sample interval), or
   say how to leave a calendar state out.
5. **Ignoring a code changes the measured total but not the simulated one.**
   Moving code 6 to `ignore_codes` makes the comparison pass (exit 0). But the
   measured shares are then shares of the time without code 6, while the
   model's shares still include its 5 % off. The plant's running share rose
   from 68.7 % to 73.0 % and the model's stayed at 72.2 %: a pass on unequal
   totals. The same happens to a model state that no code maps (here idle,
   blocked, starved: `no_code`). Proposed: compare shares over the same states
   on both sides, or warn.
6. **The ± assumes that the plant varies like the model.** Nothing warns when
   the plant's per-shift spread (in the `per_shift` rows) is several times the
   model's, as it is here for good pieces. Proposed: a warning, with the ratio.
7. **"agrees" for a gap that is shown to exist.** On the fitted weeks the
   interval of the gap is +0.6 % to +11.6 %, so the model is surely high. The
   text says "agrees, but these data cannot show it is within 5 %". That is
   correct by ADR-0036's rule, but a reader takes "agrees" as "fine". Proposed:
   print the interval's ends ("+0.6 % to +11.6 %") beside the verdict.
8. **Two codes cannot name one state.** The converter first marked the end of
   the shift with its own code, 8, which also meant "off". The error
   (`checks.duplicate`) was clear, but real data often have several codes for
   one state. Its example shows the opposite case (one code, several states).
   Proposed: allow a list of codes per state, or say how to merge them.
9. **A first run of six weeks wrote 666 MB of trace without warning.** The
   line makes 33,000 pieces a day; `--no-traces` brought 30 replications down
   to a few MB. Proposed: say the expected trace size before writing, or warn
   above a size.
10. **"over 1 shifts".** Plural for one.

Two more points cost time but are decisions already taken: the date and hour
of each clock change had to be looked up by hand (zone names wait for the
owner's word on a dependency, ADR-0037), and the holidays had to be found as
the weekdays missing from the data.

## 6. What is still missing before M18 and the tutorial

**For M18 (OEE and setup share).** These data are a ready test of M18: the
plant reports OEE, availability, performance and quality every day. M18 can
only match them with:

- G2: time off that is decided on the day, left out of planned time as the
  plant does;
- G4: scrap as a comparable metric;
- G1: planned stops at varying times, counted as availability losses (the
  plant counts cleaning and changeovers in OEE).

**For the tutorial (M19).** The tutorial must end with a model that `compare`
passes, and a what-if.

- **It needs a passing comparison.** On these data the pass is blocked by
  issue 4, unless the tutorial leaves planned time off out of its checks. That
  workaround is unsound today (issue 5).
- **It needs the what-if**, which waits for #120.
- **It needs a converter, or a way to map columns.** A plant's files never
  come in taktsim's layout: here a 170-line script turned a daily table and a
  stop log into observations. The tutorial should show that step, or the CSV
  adapter could map columns (engineering).
- **Fitting is by hand.** Parameters come from the logs through a script, as
  the roadmap expects until `calibrate` in v0.3. The tutorial should say so.
- **It should state the limit of the accuracy statement.** If the tutorial
  uses data like these, it should say that the ± holds only when the model
  varies as much as the plant (issue 6).

These data could serve the tutorial: they are licensed for it, they have
shifts, stops, changeovers and scrap, and the fit-then-compare split works.
Their weakness is the plant's unexplained day-to-day spread (G3).

## Questions for the owner

1. **Is a planned stop at a varying time (cleaning) engineering in v0.2, or
   maintenance (v0.5)?** It is what blocks a passing comparison on this plant
   (G1, issue 4), and M18's availability needs it. The engineering team reads
   it as a small addition to Machine, and would build it before M18 unless you
   place it in v0.5.

Nothing else here needs a scope decision. Line vocabulary and order lists
(G6, G7) would not help with these data.

## Reproduce

[`benchmarks/reality-check/README.md`](https://github.com/taktsim/taktsim/tree/main/benchmarks/reality-check/README.md)
gives the commands. The numbers above come from `taktsim run <model> --seed
1..30 --no-traces`, then `taktsim compare` with `heavy_clay.checks.yaml`,
built from PR #123. The runs took about a minute per stretch on six threads of
a development machine; that is not a performance measurement (ADR-0010).
`crates/taktsim-cli/tests/reality_check.rs` checks on every pull request that
the models validate and that `compare` reads all three stretches.

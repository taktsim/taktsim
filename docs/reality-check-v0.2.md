# The v0.2 reality check: a heavy-clay brick line

Until now `compare` had only seen data that taktsim made itself. This is the
first real factory: an agent took public measured data, built a model of the
station they describe with what `main` offers (with `compare` over shift
calendars from PR #123), fitted it on seven weeks and compared it with six
other weeks. The roadmap asks for this check after M15a to M15c ("Reality check
after M15a to M15c"). The model and the data are in
[`benchmarks/reality-check/`](https://github.com/taktsim/taktsim/tree/main/benchmarks/reality-check).

*Amended by ADR-0050 (2026-12-20, 2026-12-22 and 2026-12-24):* the version numbers after v0.2 on this page are
the new ones (Calibrate is v0.6, Plant v0.8; each was three lower when the page was
written), and G2 and G7 say where the owner has since placed them. What other kinds
of line need is on [the coverage page](coverage-2026-12.md).

*Since then (2026-12-24):* `compare` now judges with the plant's own spread too (ADR-0042), so
the verdict "failed" below is the one of its day. On the held-out weeks it now says that nothing
in the data contradicts the model, that the changeover share matches, and that the data are too
few to tell for the other four values.

## In short

- **The data.** A real brick plant in Cyprus. The data cover one station of the
  line, 105 working days in two campaigns, one shift a day, and every stop with
  its reason. They are under CC BY 4.0, so the derived files are committed
  with credit to the authors.
- **How far off.** On the share of time running, down and in changeover, the
  model is within 4 percentage points of the plant on every stretch. `compare`
  could not show those gaps are within its 3-point threshold, except for
  changeovers. On good pieces a day the model is 7 % high on the fitted weeks,
  2 % high on the held-out weeks and 7 % high after the plant's improvement
  cycle.
- **What that is worth.** Less than those numbers suggest. The plant's output
  swings far more from day to day than the model's (about 40 % against 11 %),
  because its products run at very different speeds and the data do not say
  which product ran when. `compare` judges the gap against the model's own
  spread, so its ± understates the real uncertainty by more than three times.
- **`compare` says "failed"** (exit code 5) on every stretch. No value differs;
  the failure comes from one value that cannot be judged: planned time off,
  which the model can only hold fixed (as a break), so it has no spread.
- **Missing before M18 and the tutorial.** Planned stops at varying times,
  which the owner has placed in v0.2 (2026-12-07); time off decided on the day;
  scrap as a metric `compare` can check; and fixes to `compare` itself (issues 3
  to 7). All of them are engineering.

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
                  └ one-shift (ShiftCalendar): 07:15 to 15:30 (Wed 15:15, Fri 15:00), holidays
```

**Fit and comparison.** The model was fitted on the first seven weeks (22
September to 7 November 2025, 33 days). It was compared on the next six weeks
(10 November to 18 December, 29 days), which the fit never saw. It was also
compared, unchanged, on the 43 days after the improvement cycle.

**Fitted parameters.** `make_observations.py fit` computed each one from the
fit weeks.

| Part of the model | Value | From |
| --- | --- | --- |
| cycle time | 639 ms | the stop log's running time ÷ total pieces; the authors' run time gives the same |
| time between failures | exponential, mean 58.4 min of up time | up time ÷ 211 unplanned stops |
| repair time | lognormal, mean 14.4 min, σ 0.80 | the 211 unplanned stops |
| changeover | lognormal, mean 16.6 min, σ 0.48 | the 42 material changeovers |
| when changeovers happen | every 24,116 pieces: two variants alternating (`sequence`) | total pieces ÷ changeovers |
| scrap | 1.28 % | 1 − good ÷ total |
| cleaning and quality control | a 25-minute break before the shift's last 15 minutes | their 25.1 minutes a day |

**Shifts and dates.**

- The shift runs from 07:15 to 15:30, but to 15:15 on Wednesdays and to 15:00 on
  Fridays: the plant's stop log ends there on every such day, and the authors'
  run time agrees. That is three `pattern` entries with one shift name.
- Holidays: 1 and 28 October 2025, and 23 February, 25 March and 1 April 2026.
- Clock changes: Cyprus left summer time on 26 October 2025 and entered it on
  29 March 2026, each one an `offset_changes` entry.
- The plant's timestamps carry no offset, so the checks read them in the run's
  local time (`naive_offset: run`).

**What `compare` checks.** Over each day's shift:

- good pieces per second, within 5 %. The good pieces are a counter read at each
  shift's start and end, since the shifts are not all equally long;
- the station's share of time in each state (running, down, planned time off,
  changeover), within 3 percentage points.

A stop for "no production scheduled" is left out of the shares
(`ignore_codes`), because the model cannot stop for it.

## 3. How far the model was from the data

Each stretch ran 30 replications (seeds 1 to 30) and was compared over every
shift in it. For each value, `compare` gives an interval for the gap between
model and plant: 95 % in all, corrected for judging four values at once, so
98.75 % for each value.

**Good pieces per second** (the plant's mean over the stretch):

| Stretch | Shifts | Model | Plant | Gap | Interval of the gap (98.75 %) |
| --- | --- | --- | --- | --- | --- |
| fitted weeks | 33 | 1.109 | 1.035 | +7.2 % | +1.6 % to +12.7 % |
| held-out weeks | 29 | 1.113 | 1.092 | +2.0 % | −3.1 % to +7.0 % |
| after the improvement cycle | 43 | 1.107 | 1.032 | +7.3 % | +1.6 % to +12.9 % |

**Share of time in each state** (model / plant, in % of shift time):

| Stretch | Running | Down | Planned time off | Changeover |
| --- | --- | --- | --- | --- |
| fitted weeks | 71.8 / 71.2 | 18.5 / 19.2 | 5.1 / 5.1 | 4.5 / 4.4 |
| held-out weeks | 72.0 / 68.2 | 18.3 / 22.3 | 5.1 / 5.8 | 4.5 / 3.8 |
| after the improvement cycle | 71.6 / 70.6 | 18.7 / 20.5 | 5.2 / 2.3 | 4.5 / 6.6 |

**How to read these numbers.**

- **What `compare` showed on the stop shares.** It found no share beyond its
  threshold. It showed the changeover share within 3 points on every stretch,
  and nothing more. Running and down "agree, but these data cannot show" they
  are within 3 points: with these data a gap of up to 7 points would not show.
  On the held-out weeks the model runs 3.8 points more and is down 4.0 points
  less than the plant. The plant had more stops in those weeks: one every 44
  minutes of up time, against one every 58.
- **The model is 7 % high on good pieces, even on the weeks it was fitted on.**
  Most of it has one cause. In the fitted weeks 25 minutes a day, about 5 % of
  the shift, had no production scheduled. The model cannot stop for that, and
  the plant's daily count includes those minutes. The other 2 points or so are
  within the interval.
- **The 2 % gap on the held-out weeks is partly luck.** Two errors cancel
  there. The model still cannot stop for the 18 minutes a day with no
  production scheduled, which makes it high. The plant ran faster products,
  591 ms a piece of running time against 639 ms in the fitted weeks, which
  makes the model low. The fit cannot know that.
- **The improvement cycle did not change the plant's output beyond the
  noise.** It made 30,225 good pieces a day after it. That is 0.3 % fewer than
  in the fitted weeks (30,301), and 2.7 % fewer than over the whole baseline
  campaign (31,071). The cycle changed where the time went:
  - no production scheduled rose to 66 minutes a day;
  - cleaning and quality control fell from 25 to 11 minutes a day;
  - changeovers became more frequent and longer (1.56 a day of 19 minutes);
  - scrap rose from 1.3 % to 3.2 %.

  The old model gets the total about as right as before (7 % high) and the
  parts wrong: it overstates planned time off by 2.9 points and understates
  changeovers by 2.2. `compare` judges the changeover share "agrees (shown
  within 0.03 share)": the gap is real, but smaller than the threshold.

**The accuracy statement, and its limit.** Over shift calendars, `compare`
takes the plant's mean over the compared shifts as one value. It builds the
interval from the spread of the model's replications alone (ADR-0037 §10, with
ADR-0036 §7's rule). So it assumes that the plant's shifts vary the way the
model's do. For the stop shares that is roughly so: the plant's day-to-day
spread is 0.9 to 2.3 times the model's. For good pieces it is not:

| Stretch | Plant, spread of one shift | Model, spread of one shift |
| --- | --- | --- |
| fitted weeks | 0.49 pieces/s (48 % of the mean) | 0.12 pieces/s |
| held-out weeks | 0.41 (38 %) | 0.11 |
| after the improvement cycle | 0.41 (39 %) | 0.14 |

The plant's days run from 9,170 to 64,020 good pieces. Its products run at very
different speeds: on the few days with a single product, one made 2.4 pieces a
second of run time and another 1.0. The model has one cycle time for all of
them.

Take the plant's own spread instead, and the mean of the 29 held-out days is
known only to about ±14 % at 95 %, or ±18 % at `compare`'s 98.75 %. That is 3.4
times the ±5.1 % that `compare` shows at the same level. So the honest statement
on good pieces is this: **the model is not shown to be wrong, and these six
weeks cannot tell a model 10 % off from a right one.**

**Why the verdict is "failed".** Each stretch exits with code 5: "failed: 0 of
5 values differ, 1 not judged". The planned time off is a fixed break in the
model, so all 30 replications give the same share (5.1 % to 5.4 % of a shift,
by its length). Over shift calendars the rule judges the plant's one mean
against the model's spread (ADR-0037 §10). With no spread the value cannot be
judged (`no_spread`), and a value not judged fails the comparison (ADR-0036
§7). The plant's own spread over 29 shifts is never used. The comparison is
right to refuse a claim it cannot support. But any model with a fixed break,
compared on a state that includes "off", fails the same way (see issue 4
below).

## 4. What the model could not say

Each gap is marked:

- **engineering**: M16 to M18 can take it in;
- **scope**: it needs something from "Moved out of v0.2" or a later tier, so it
  is the owner's call;
- **data**: the data do not hold it, and nothing in taktsim would change that.

| # | Gap | Effect here | Mark |
| --- | --- | --- | --- |
| G1 | **Planned stops at varying times.** Cleaning and quality control happen at a different time every day (from 07:15 to 15:23); a Machine has one kind of failure, and a break is fixed. | Cleaning is a fixed break. Its share cannot vary, so `compare` cannot judge it and fails. | engineering, placed in v0.2 by the owner on 2026-12-07: a minimal planned stop per shift with a random start and duration, part of the shift calendar (ADR-0041, code in PR #131). A stop on a Machine by operating hours comes in v0.5. It feeds M18's availability. |
| G2 | **Time off decided on the day.** "No production scheduled" (23 stops, about an hour each) and overtime (31 March 2026, stops logged after 15:30) are known only afterwards; a calendar holds whole-day holidays only. | Most of the model's 7 % excess of good pieces in the fitted weeks. The six overtime rows are unused (`outside_shifts`). | engineering: dated exceptions to a calendar for part of a day, closed or extra, as an M16 follow-up. M18 needs them too: the plant's OEE leaves this time out of planned time. Placed in v0.6 Calibrate by the owner on 2026-12-20 (ADR-0050). |
| G3 | **Products of different speed.** taktsim can do this: `cycle_time_by_variant` with a `sequence`. The data give no pieces or run time per product; only 9 of 62 days ran one product. | One cycle time. The model's daily spread is about a quarter of the plant's. | data |
| G4 | **Scrap.** The model scraps at the fitted rate, and the scrapped pieces are in the observations. `compare` cannot check `scrapped(quality)`: its error `checks.not_comparable` lists lead time, state shares, throughput and WIP. | Scrap tripled after the improvement cycle, and nothing caught it. | engineering: scrap and inspection outcomes as metrics for `compare`. M18's quality factor needs them. |
| G5 | **OEE.** The plant reports OEE and its three factors every day. | Not compared. | engineering: M18, as planned. This is the first check to add once M18 lands. |
| G6 | **The rest of the line.** The dryer, kiln, hacking station and racks appear only as causes of this station's stops (the hacking station caused 181 of 635). | One station is modelled. Its stops stand for the whole line's. | data first (no per-station events). A model of the line would then need a batch process for the kiln and conveyors and stores: Line vocabulary, scope (conveyors are since placed in v0.5 and stores in v0.8, ADR-0050). |
| G7 | **Order lists.** The plant's production plan (which product, how many, when) is not in the data. | Two variants alternate after the mean number of pieces between changeovers. | data; order lists are also in "Moved out of v0.2" (scope; placed in v0.3 Lines by the owner on 2026-12-20, ADR-0050), but these data could not use them. |
| G8 | **Assembly.** This line has none. | — | — |
| G9 | **The what-if** ("how much more would the plant make with half the unplanned stops?") needs `--set` and the run-against-run comparison of M15b (PR #120). | Not run: #120 merged on 2026-12-07, after these runs, and this branch is built on #123. | engineering, already in v0.2: a follow-up once this branch is on `main`. |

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

1. **`taktsim schema Machine` carries every `$defs` of the model.** Its own
   keys are at the top, but it also holds every other component's definitions
   through `$defs.Component.oneOf`: 41 KB, more than `schema model`. An agent
   that reads it whole spends its context on the other components. Proposed:
   keep only the `$defs` that Machine's keys use.
2. **The metric names are not in `schema checks`.** `metric` is a free string
   there. The agent learned the names from a run's `metrics` and the comparable
   ones from an error. Proposed: list them in the checks schema, or in
   `describe`.
3. **The failed line does not say why it failed.** `describe` defines exit 5
   ("check not passed; the result itself is complete and valid"). But the
   comparison's first line, "failed: 0 of 5 values differ, 1 not judged", does
   not say that the one value not judged is the reason. Proposed: name the
   reason in that line.
4. **A fixed break makes every comparison with "off" fail.** A value that the
   model holds constant is `not_judged` (`no_spread`), even when the plant
   measured it over 29 shifts with a spread of its own. Over shift calendars
   the plant's mean is one value and only the model's spread is used
   (ADR-0037 §10). Proposed, one ADR-0037 §10 amendment for this and issue 6:
   judge with both sides' spreads over the shifts.
5. **Ignoring a code changes the measured total but not the simulated one.**
   Moving code 6 to `ignore_codes` makes the comparison pass (exit 0). But the
   measured shares are then shares of the time without code 6, while the
   model's shares still include its 5 % off. On the held-out weeks the
   plant's running share rose from 68.2 % to 72.5 % and the model's stayed at
   72.0 %: a pass on unequal totals. The same happens to a model state that no code maps (here idle,
   blocked, starved: `no_code`). Proposed: compare shares over the same states
   on both sides, or warn.
6. **The ± assumes that the plant varies like the model.** Nothing warns when
   the plant's per-shift spread (in the `per_shift` rows) is several times the
   model's, as it is here for good pieces. `compare` holds those rows, so it
   can check the assumption it states. Proposed: a warning with the ratio, or
   both sides' spreads as in issue 4.
7. **"agrees" for a gap that is shown to exist.** On the fitted weeks the
   interval of the gap is +1.6 % to +12.7 %, so the model is surely high. The
   text says "agrees, but these data cannot show it is within 5 %". That is
   correct by ADR-0036's rule, but a reader takes "agrees" as "fine". Proposed:
   print the interval's ends ("+1.6 % to +12.7 %") beside the verdict.
   *Done:* `--details` prints them, and since v0.3 the document has them as
   `lower` and `upper` and says `cannot_tell_yet`, not `agrees`.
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
11. **"More seeds" after 30 seeds.** After a run of 30 seeds, the warning
    `compare.not_shown_within` still suggests "more seeds (--seed 1..30)".
    Here more seeds would not help: the interval is wide because of the model's
    spread over the shifts compared. Proposed: suggest more seeds only when they
    would narrow the interval, and say how many.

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
- G1: planned stops at varying times, which ADR-0041 adds (code in PR #131).
  The plant counts cleaning as an availability loss in its OEE; a stop with
  `counts_as: loss` counts the same way.

**For the tutorial (M19).** The tutorial must end with a model that `compare`
passes, and a what-if.

- **It needs a passing comparison.** On these data the pass is blocked by
  issue 4, unless the tutorial leaves planned time off out of its checks. That
  workaround is unsound today (issue 5).
- **It needs the what-if**, which #120 brought to `main` after these runs.
- **It needs a converter, or a way to map columns.** A plant's files never
  come in taktsim's layout: here a 170-line script turned a daily table and a
  stop log into observations. The tutorial should show that step, or the CSV
  adapter could map columns (engineering).
- **Fitting is by hand.** Parameters come from the logs through a script, as
  the roadmap expects until `calibrate` in v0.6. The tutorial should say so.
- **It should state the limit of the accuracy statement.** If the tutorial
  uses data like these, it should say that the ± holds only when the model
  varies as much as the plant (issue 6).

These data could serve the tutorial: they are licensed for it, they have
shifts, stops, changeovers and scrap, and the fit-then-compare split works.
Their weakness is the plant's unexplained day-to-day spread (G3).

## The owner's decision

This report asked whether a planned stop at a varying time, such as cleaning, is
engineering in v0.2 or maintenance in v0.8. **The owner answered on 2026-12-07:
minimal in v0.2.** A planned stop per shift with a random start and/or duration
comes in as part of the shift calendar (M16/M18). Full maintenance, by machine
counters, crews and spare parts, stays in the Plant version, v0.8 (stops by
operating hours or cycles are since placed in v0.5: owner, 2026-12-24). ADR-0041 (accepted) adds it,
with its code in PR #131. The reference model
`benchmarks/models/brick_line_calendar.yaml` writes this plant's calendar with
its four planned stops. The runs in this report came before it, so their models
still write cleaning as a fixed break.

Nothing else here needs a scope decision. Line vocabulary and order lists
(G6, G7) would not help with these data.

## Reproduce

[`benchmarks/reality-check/README.md`](https://github.com/taktsim/taktsim/tree/main/benchmarks/reality-check/README.md)
gives the commands. The numbers above come from `taktsim run <model> --seed
1..30 --no-traces`, then `taktsim compare` with `heavy_clay.checks.yaml`,
built from PR #123. Rerun on `main` after PRs #125, #131 and #123 had merged,
all three comparisons gave the same output, byte for byte. The runs took about a minute per stretch on six threads of
a development machine; that is not a performance measurement (ADR-0010).
`crates/taktsim-cli/tests/reality_check.rs` checks on every pull request that
the models validate and that `compare` reads all three stretches.

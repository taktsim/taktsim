# The v0.6 reality check: two plants fitted by `calibrate`

New in v0.6, `taktsim calibrate` finds the numbers of a model in measured data and judges the
result on weeks that it did not see. This page does that with two public logs of stops, those of
[the v0.5 check](reality-check-v0.5.md), whose models an agent had fitted by hand. Each fit starts
from a guess that is wrong on purpose: every kind of stop comes once an hour and lasts 5 minutes.
The models, the data and the commands are in
[`benchmarks/reality-check/fit/`](https://github.com/taktsim/taktsim/tree/main/benchmarks/reality-check/fit).

## In short

- **The packaging machine: a model that can be used, with care.** `partially_calibrated`. All 12
  numbers are found. Nothing in the ten later stretches contradicts the model, but they are too few to
  show that it is right, and one alarm came more often than the model says.
- **The brick plant: it doesn't fit.** `rejected`. The model meets the weeks it was fitted to. In the
  five weeks after them, a mechanical failure lasted 10 minutes on average, and the model says 19.
- **That is not the search's fault.** On the seeds of the search, the fitted numbers of both are
  closer to the fitted weeks than those fitted by hand. Rates and lengths of stops change over the weeks, and no single number can
  follow that.

## 1. The packaging machine

20 stretches of 40 hours, 10 fitted and 10 held out. The search took 1,800 runs and half a minute.

| Alarm | One in … of work | Length | By hand (v0.5) |
| --- | --- | --- | --- |
| `A_001` | 95 min (81 to 111) | 342 s (247 to 473) | 82 min, 359 s |
| `A_101` | 18.5 min (15.7 to 21.7) | 71 s (62 to 81) | 18.8 min, 71 s |
| `A_006` | 47 min (39 to 58) | 147 s (125 to 173) | 49 min, 158 s |
| `A_010` | 23.7 min (17.3 to 32.5) | 37 s (23 to 59) | 23.8 min, 31 s |

In brackets, the 95 % interval. The gaps to the fitted stretches were 0.8 standard errors on average
with the numbers fitted by hand, and are 0.01 now. That says only that the search works: numbers
fitted to data are always close to them.

What counts is the stretches held out:

| Alarm | Stops in 40 h, model / plant | Length, model / plant |
| --- | --- | --- |
| `A_001` | 20 / 23 | 6 min 10 s / 5 min 40 s |
| `A_101` | 103 / 144 | 1 min 11 s / 1 min 11 s |
| `A_006` | 41 / 39 | 2 min 29 s / 2 min 40 s |
| `A_010` | 81 / 74 | 37 s / 33 s |

`calibrate` says "can't tell yet" for all eight. `A_101` came 40 % more often than the model says.
Its interval, 9 to 72 stops, reaches below the 20 % that the checks allow, so chance cannot be ruled
out. Whoever needs that number should fit it again on the later weeks.

## 2. The brick plant

Ten weeks, 5 fitted and 5 held out; the two with a holiday are left out. 15 numbers for five kinds of
stop, 2,200 runs, 13 minutes.

| Kind | Stops a week, model / plant | Length, model / plant |
| --- | --- | --- |
| Mechanical failure | 7 / 8 | 19 min 9 s / 9 min 31 s, **doesn't match** |
| Automation failure | 10 / 10 | 10 min 8 s / 13 min 24 s |
| Bricks handled by hand | 8 / 15 | 10 min 11 s / 12 min 48 s |
| Cleaning (planned) | 8 / 6 | 14 min 59 s / 21 min 30 s |
| Everything else | 6 / 6 | 12 min 16 s / 23 min 38 s |

- **It is the finding of v0.5 again,** now without anyone choosing numbers: the mechanical failures of
  the later weeks were half as long. Whether the plant repairs faster or had luck, the log doesn't say.
- **Five weeks say little about a length.** A mechanical failure came six times a week, and one week's
  average differs much from the next. The interval of its length goes from 15 seconds, the smallest
  that the fit could try, to 80 minutes.
- **20 runs are few for rare, long stops.** On the seeds of the search the model meets that length to
  the second: 26 minutes. On 200 new seeds it makes 19, because the 20 runs had long stops by
  chance. This is why new seeds judge a model, and not those that fitted it.
- **With 100 seeds there is no model at all.** To afford them, a cycle stood for 16 pieces, which
  changes nothing for stops that count working time. Then the interval of the same length covers
  everything that the fit could try. `calibrate` answers that the data do not tell it, and writes no file.

So the two settings disagree about the word, `rejected` or `cannot_tell_yet`, and agree about what to
do: don't plan with this model.

## 3. What was asked beforehand

[ADR-0073](adr/0073-fitting-a-model-to-measured-data.md) said, before the code, what a fit has to
reach on the fitted weeks of these logs:

| | Packaging | Brick |
| --- | --- | --- |
| No value further off than its threshold, on the seeds of the search | yes | yes |
| The same on 200 new seeds | yes | no: 9 of 10 values, not the length of a mechanical failure |
| A score no higher than with the numbers fitted by hand, on the seeds of the search | yes, 0.01 against 0.8 | yes, 0.0 against 0.8 |
| The same on 200 new seeds | no: 0.88 against 0.46 | yes, 0.61 against 0.97 |

Chance alone makes a score of about 1, so on new seeds all four are as close as the data allow to
tell. The brick plant's numbers by hand come from seven weeks, with the two that have a holiday;
`calibrate` had five.

## 4. What follows for a fit of your own

- **Hold weeks back and believe them,** not the fitted ones.
- **Take more seeds where stops are rare,** such as `--seed 1..100`.
- **A few weeks are enough for how often something common happens,** not for how long something rare
  takes.
- **Fit again after some months.** `calibrate` then warns when a number has drifted from the fit before.

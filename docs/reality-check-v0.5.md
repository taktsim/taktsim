# The v0.5 reality check: stops by reason

New in v0.5, a station can have several kinds of stop, each with its own name, times and
count, and `compare` checks them against the plant's list of stops. This page does that with
two public logs. An agent fitted each model on some weeks and compared it with later ones.
The models, the lists and the script are in
[`benchmarks/reality-check/stops/`](https://github.com/taktsim/taktsim/tree/main/benchmarks/reality-check/stops).

## In short

- **The data.** A packaging machine, with 3,706 stops in ten weeks (the comparison reads the first
  400 of their 419 hours), and the extruder of the brick plant of
  [the v0.2 check](reality-check-v0.2.md), with 277 rows in five. Both logs are under CC BY 4.0:
  the [PIADE dataset](https://doi.org/10.5281/zenodo.7071747) by Tosato, Convento, Masiero, Susto
  and Beghi, and the [heavy clay dataset](https://doi.org/10.5281/zenodo.24553268) by Ntoas and
  Kyprianou. The lists here are changed from them, as the folder's README says.
- **What went well.** On three of the four alarms checked, the packaging model has the number of
  stops within 13 % of the plant's, and the length within 14 % on all four.
- **What went wrong.** The fourth alarm came more often than the model says, by more than chance.
  The brick plant's mechanical failures lasted 22 minutes on average in the
  weeks fitted and 9 in the weeks after. The model says 21, and `compare` says that this
  doesn't match.
- **The limit.** The rate of a stop changes from week to week by more than chance. The model
  has one rate for all weeks, so it says too little about how much a week can differ.

## 1. The packaging machine

Weeks 43 to 52 of the log gave the times, and weeks 53 to 62 are compared. The machine was
chosen because the number of its stops in a week follows its running hours best among the five
in the log, before the model was fitted. Each kind counts running time. The list leaves out the
hours in which the machine waited or was off, so a period here is 40 hours of work and stops.

| Alarm | Stops in 40 h, model / plant | Length, model / plant |
| --- | --- | --- |
| `A_001` | 24 / 22 | 6 min 22 s / 5 min 37 s |
| `A_101` | 100 / 157 | 1 min 12 s / 1 min 11 s |
| `A_006` | 40 / 38 | 2 min 44 s / 2 min 43 s |
| `A_010` | 81 / 72 | 32 s / 33 s |

`compare` asks for 20 % and says "can't tell yet" for all eight values: ten periods with such a
spread are too few to show that a value is that close. It marks the number of
`A_101`, which came more than half as often again in the later weeks: the model has 57 too few in
40 hours. The interval for it, chosen so that all eight hold together at 95 %, goes from 14 to 100.
The other 26 alarms of the list are named under `unused`; in the model they are one kind, `other`.

## 2. The brick plant

The model is that of the v0.2 check. Its one kind of breakdown, with an average of 14 minutes,
is now four kinds, and the plant's cleaning, which was a break at a fixed time, is a planned stop.
Fitted on 22 September to 7 November 2025, compared with the five weeks after:

| Kind | Stops a week, model / plant | Length, model / plant |
| --- | --- | --- |
| Mechanical failure | 8 / 8 | 20 min 41 s / 9 min 31 s, **doesn't match** |
| Automation failure | 11 / 10 | 13 min 17 s / 13 min 24 s |
| Bricks handled by hand | 8 / 15 | 11 min 59 s / 12 min 48 s |
| Cleaning (planned) | 8 / 6 | 16 min 10 s / 21 min 30 s |
| Everything else | 6 / 6 | 11 min 37 s / 23 min 38 s |

- **The name says what changed.** With one kind of breakdown the v0.2 check could only say that
  the station was down for longer or shorter than the model says. Here the shorter mechanical
  failures and the more frequent handling by hand are seen one by one.
- **The lengths are averages of five weeks,** each week counting the same.
- **Changeovers, days without a schedule and quality checks are in the plant's list too.** They
  are no breakdowns of the extruder, so no check names them, and `compare` lists them.

## 3. What the logs say about the way stops are counted

`make_stops.py survey` prints these numbers from the whole packaging log, which is not in the
repository.

- **Running time is the right clock for most stops.** Of about 91,800 stops of the five
  packaging machines, 10 began while the machine was idle, in about 10,300 idle hours.
  Stops that follow one another directly count as one here.
- **A constant rate is a simplification.** The stops of a week follow the running hours well on
  two of the five machines (correlation 0.76 and 0.57), and hardly or not on the other three.
- **The same word can mean two things.** The brick plant has `CLEANING` as a planned stop and,
  twice, as an unplanned one, both after the weeks used here. A model of those weeks needs two
  words for them.

What this check does not show: a stop counted in cycles, such as a tool change. Neither log has
cycles. That count rests on hand-computed cases.

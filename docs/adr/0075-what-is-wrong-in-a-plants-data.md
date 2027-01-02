# ADR-0075: What is wrong in a plant's data

- Status: accepted (2027-01-02, PR #375)
- Blocks: M48, M49
- Amends: spec §5, §8 and §10; ADR-0017 ("Not now"); ADR-0019 (one more command)

## Context

A model that is compared with faulty data, or fitted to them, takes over their faults: three quarters
of an hour without a counter looks like a slower machine. `compare` names the rows it does not use, but only for a model that ran,
and it does not see that rows are missing (ADR-0036 §8).

```sh
taktsim check-data line.yaml week.csv --checks line.checks.yaml
```

## Decision

### 1. A command of its own, `check-data`

It takes what `calibrate` will take: model, data and checks file. It **runs nothing and writes
nothing**. The model gives the periods, its working time and its components; a fixed warm-up is left
out, and one that only a run can find (`mser5`) is not. Judged are the rows that a check names, in the
periods compared.

### 2. What is a fault

The guiding line: **a good file passes.** What is unusual is named, and costs nothing where it can be
true, unless `compare` gets no value from it. The words are those of `compare` where it has them.

**Certain** means that the data contradict themselves or lack what a check needs:

| Kind | When |
| --- | --- |
| `missing_value`, `implausible`, `ambiguous_local_time` | as the reader flags the row (ADR-0017, ADR-0037) |
| `overlapping_interval` | two rows for the same time. `compare` refuses two figures for one span; here they are a fault among others |
| `counter_decreased` | a counter falls inside a period. Set back on purpose or not, `compare` has no count then. Between two periods it does no harm |
| `no_rows` | a period in which no check has a usable row: `compare` leaves it out, so it has no value. Or a check without any |
| `gap`, `no_reading_at_bound`, `no_reported_value`, `unknown_at_start` | what leaves a period of a check without a value in `compare` |

**Not certain** is what can be how the plant was. Only somebody who knows it can say:

| Kind | When |
| --- | --- |
| `quiet_period` | a period without a row, where the checks read only stops, of a station with other rows, or values that hold from before |
| `silence` | a time without an event, or without a reading of a level or a state, that stands out |
| `unchanged` | the same value in ten readings or more, in a time that stands out or all the time; of lead times, lengths of stops and reported figures, ten in a row |
| `repeated_row` | a reading there twice in one instant; a stop that starts twice; of other events, rows that follow each other in the file, are all there already, and span three instants or more |
| `order_without_rows`, `order_not_in_model` | an order that only one side has (ADR-0036 §5) |
| `order_not_finished` | an order whose rows lie before or after the run, or finish no part |

A state or an empty buffer that holds all day, a quality of 0 or 100 %, and a signal so coarse that more
than one in ten neighbours are equal are ordinary, and not named as `unchanged`.

**What stands out:** of at least 20 such times of a signal, the one, two or three longest that are all
more than four times as long as the next one. Only working time counts, if the model has a calendar;
without one, the report says that nights need one. Each code of a state is judged by itself. A
station whose states are checked explains a time without events or changes if one unbroken standstill
fills more than half of it, or if it worked in it for no longer than four times the median; many short
standstills do not. The rule needs no number from the user, because
nobody knows one for each signal. It misses a hole shorter than four times the longest ordinary
standstill, and a log with many holes. A logger that stops while the last state is "down" hides its
own hole.

**A list of finished orders** (`order_completion()`) is judged as one check. It has no silence: nobody
knows when the next order is due. Several rows of an order are parts of it. `no_rows` is a list of
which no order was finished in the run.

### 3. The score

For each check, the share that is left: **(1 − time lost / time) × (1 − faulty rows / rows)**. Time is
working time in the periods. Lost is:

- each whole period that is left without a value. For a check of one order that was not finished in
  the run, that is all of it;
- a silence of events, or a counter that stands still, while the states of a station before it say that
  it worked on. All its parts must come there (behind a fork they can go to the other Sink), and no
  more than half of the time may be without a row of it: its logger may have stopped too. So a
  station that logs only changes, and runs without one, is no witness. Without one both cost nothing,
  and the first line of the text names the time.

Faulty rows are those of the first line of the first table, unless they lie in time that is lost
already: rows without a value cost no more than rows that are not there. The file has the score of its
worst check, because a fit needs every value it was given.

The witness can be wrong: behind a large buffer, a station works on while the line after it stands
still. Checking the states of the last station too settles it.

It passes from **0.9** on. A hole of a tenth of the time shifts a count by about a tenth, twice the
5 % that most checks allow. It is an initial target: M49's second pull request tries it on data with
holes and writes the result here. `calibrate` takes another one from `fit.quality`. Here there is no
flag for it: whoever wants another limit reads `score`.

### 4. The document `taktsim-data-quality/1`

An open record: `passed`, `score`, `wanted`, the hashes of the three files, per check its rows, times
and score, `counts` per kind, and `faults`. Each fault has `kind`, `certain`, the checks it concerns,
its place (`row` and `other_row` in the file, the header being row 1, `from`, `to`, `seconds` and
`period`), the station that `worked_on`, a sentence and what to do. At most 100 of a kind are listed;
`counts` has them all.

### 5. Exit codes and errors

0 when enough can be used, also with faults; **5** when not, as in `compare`; 1, 7 and 101 as there. A
file that cannot be read at all (header, unit, number, a code no check names) is refused with the
errors of `compare`, since its rows have no meaning yet. New: `check_data.no_start`, for a model
without `experiment.start`.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 a command | a part of `compare`, or only of `calibrate` | both need a run or start one; the question comes first, and the answer is to correct a file |
| §1 with model and checks | the CSV alone | without them nobody knows what is a counter, when the shift ends, or which rows matter |
| §2 a rule for what stands out | a limit per signal in the checks file | one more number to ask for, which the person does not know |
| §2 | a test against a distribution of the gaps | real gaps follow none; on the logs in `benchmarks/` the longest is up to 2.2 times the next |
| §2 what can be true costs nothing | silences, equal rows and unchanged values lower the score | a line does stand still, and a good file with one breakdown would fail |
| §3 the worst check | the mean over the checks | a good signal would hide a dead one |
| repair the data | | never silently (principle 5); the fix is a sentence |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `check-data`, its arguments and its exit 5 | scripts and agents that call it |
| `taktsim-data-quality/1`, the kinds and `check_data.no_start` | a new version of the document; scripts that read them |
| The score and its limit | data that pass today are refused tomorrow, or the other way round, also by `calibrate` |

The rule for what stands out can change in any release: it only says where to look. It changes scores,
so the release notes say so.

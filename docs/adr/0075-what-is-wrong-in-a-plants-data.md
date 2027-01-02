# ADR-0075: What is wrong in a plant's data

- Status: accepted (2027-01-02, PR #375); limits of §3 and stops without a length from M49
- Blocks: M48, M49
- Amends: spec §5, §8 and §10; ADR-0017 ("Not now"); ADR-0019 (one more command)

## Context

A model fitted to faulty data takes over their faults: three quarters of an hour without a counter
looks like a slower machine. `compare` names the rows it does not use, but only for a model that ran,
and does not see that rows are missing (ADR-0036 §8).

```sh
taktsim check-data line.yaml week.csv --checks line.checks.yaml
```

## Decision

### 1. A command of its own, `check-data`

It takes what `calibrate` takes. It **runs nothing and writes
nothing**. The model gives the periods, its working time and its components; a fixed warm-up is left
out, and one that only a run can find (`mser5`) is not. Judged are the rows that a check names, in the
periods compared.

### 2. What is a fault

The guiding line: **a good file passes.** What is unusual is named, and costs nothing where it can be
true, unless `compare` gets no value from it. The words are those of `compare` where it has them.

**Certain** means that the data contradict themselves or lack what a check needs:

| Kind | When |
| --- | --- |
| `missing_value`, `implausible`, `ambiguous_local_time` | as the reader flags the row (ADR-0017, ADR-0037); not a stop without a length |
| `overlapping_interval` | two rows for the same time. `compare` refuses two figures for one span; here they are a fault among others |
| `counter_decreased` | a counter falls inside a period. Set back on purpose or not, `compare` has no count then. Between two periods it does no harm |
| `no_rows` | a period in which no check has a usable row: `compare` leaves it out, so it has no value. Or a check without any |
| `gap`, `no_reading_at_bound`, `no_reported_value`, `unknown_at_start` | what leaves a period of a check without a value in `compare` |

**Not certain** is what can be how the plant was. Only somebody who knows it can say:

| Kind | When |
| --- | --- |
| `lengths_missing` | stops without a length: they count as stops, and the average length leaves them out. Often they are the longest |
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
standstills do not. It misses a hole shorter than four times the longest ordinary
standstill, and a log with many holes: 48 minutes daily made cycle times 6 % longer. A logger that stops while the last state is "down" hides its
own hole.

**A list of finished orders** (`order_completion()`) is judged as one check. It has no silence: nobody
knows when the next order is due. Several rows of an order are parts of it. `no_rows` is a list of
which no order was finished in the run.

### 3. The score

For each check, the share that is left: **(1 − time lost / time) × (1 − faulty rows / rows)**. Time is
working time in the periods. Lost is:

- each whole period that is left without a value. For a check of an order not finished in the
  run, all of it;
- a silence of events, or a counter that stands still, while the states of a station before it say that
  it worked on. All its parts must come there (behind a fork they can go to the other Sink), and no
  more than half of the time may be without a row of it: its logger may have stopped too. So a
  station that logs only changes, and runs without one, is no witness. Without one both cost nothing,
  and the first line of the text names the time.

Faulty rows are those of the first line of the first table, unless they lie in time that is lost
already: rows without a value cost no more than rows that are not there. The file passes if
every check does: a fit needs every value.

The witness can be wrong: a station before a large buffer works on while the line after it stands. Checking
the last station's states too settles it.

**What is counted passes from 0.98 on:** parts as `events`, `stops`, `state_shares`. A missing row is a
missing part there: fits of three generated lines made cycle times 2, 5 and 11 % too long without 2, 5 and
10 % of the parts, and no check noticed. **Every other check passes from 0.9 on:** it has fewer values, each
still right. `calibrate` takes one limit for all from `fit.quality`.

**Only empty or impossible values cost something.** Rows missing altogether cost nothing for parts, stops and
lead times, unless they leave a silence with a witness: the score cannot see them.

### 4. The document `taktsim-data-quality/1`

An open record: `passed`, the hashes of the three files, per check its rows, times, `score` and
`wanted`, at the top those of the check that lacks the most, `counts` per kind, and `faults`. Each fault has `kind`, `certain`, the checks it concerns,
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
| §1 a command | a part of `compare` or `calibrate` | both need a run |
| §1 with model and checks | the CSV alone | it does not say what is a counter or when the shift ends |
| §2 a rule for what stands out | a limit per signal in the checks file | nobody knows that number |
| §2 | a test against a distribution of the gaps | real gaps follow none |
| §2 what can be true costs nothing | silences, equal rows and unchanged values lower the score | a line does stand still |
| §3 every check | the mean over the checks | a good signal would hide a dead one |
| repair the data | | never silently (principle 5) |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `check-data`, its arguments and its exit 5 | scripts and agents that call it |
| `taktsim-data-quality/1`, the kinds and `check_data.no_start` | a new version of the document; scripts that read them |
| The score and its limits | data that pass today are refused tomorrow, or the other way round, also by `calibrate` |

The rule for what stands out can change in any release: it only says where to look. It changes scores,
so the release notes say so.

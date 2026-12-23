# The agent tutorial

From a description of a line and a CSV of its measurements to a model that
`taktsim compare` passes, using the `taktsim` command and nothing else. It is
written for an agent and for a person alike: each step gives the command, the
file it needs and what to read in what comes back.

You need `taktsim` and the three files of
[`benchmarks/tutorial/`](https://github.com/taktsim/taktsim/tree/main/benchmarks/tutorial):
`line.md`, the line as its engineer describes it, and two CSV files of
measurements. Work in an empty directory with those files in it.

The steps:

1. What the commands are
2. The line
3. What a model looks like
4. The first model
5. Is it my line?
6. Run it, and look inside
7. Fit it, on the first two weeks
8. Check it, on the next two weeks
9. A what-if
10. What this did not check

A test runs this page on every pull request
(`crates/taktsim-cli/tests/tutorial.rs`). It writes each file below from the
block that names it on its first line, runs the steps, finds every command and
flag in what `taktsim describe` prints, and checks that the output shown here
is what the commands print. If the page and the product drift apart, the test
fails.

## 1. What the commands are

```sh
taktsim describe
```

lists every command with its `purpose` and one `example`, and what each exit code
means. Then ask for the one you need:

```sh
taktsim describe run
```

Read its `arguments` (each flag with its `type`, `help` and `allowed` values),
`input_schemas` (which `taktsim schema` describes its input file),
`result_schemas` (which one describes what it prints), `exit_codes` (with the
error types each can carry), `warning_types` and `progress_types`. `taktsim
describe all` prints every command at once, which is long.

Every command also takes `--format json`, which prints one JSON document on
stdout and one JSON line per progress report, warning or error on stderr: read
those, not the text, when a program reads the output. The document of a run
lists every seed. `--format json-summary` prints the part that answers the
question, each value with its unit and its interval, and stays short however
many seeds there are; `run`, `compare` and `what-if` have one. Read stdout and stderr
apart: a shell that merges the two (`2>&1`) gets text that no JSON parser
accepts.

The [CLI reference](cli-reference.md) is all of it, made readable.

## 2. The line

Read `line.md`. It describes a press that breaks down, a rack of 8 parts and a
packing station, on one day shift with a break. It also says what the CSV
files hold and what the codes of the state signals mean.

## 3. What a model looks like

```sh
taktsim schema model
taktsim schema Machine
```

The first prints the JSON Schema of a model file; the second, of one component
type. `line.md` needs a `Source` (the feeder), two `Machine`s, a `Buffer`
(the rack), a `Sink` (where packed parts leave) and a `ShiftCalendar`. Each
property has a description and an example.

## 4. The first model

Written from `line.md`, with the datasheet's 40 s for the packing station:

```yaml
# line.yaml
format: "1.0"
model: {name: packing-line}
experiment: {type: terminating, start: "2026-03-02T06:00:00+01:00", horizon: 272h}
components:
  - id: day-shift
    type: ShiftCalendar
    pattern:
      - {shift: day, days: [mon, tue, wed, thu, fri], from: "06:00", to: "14:00", breaks: [{from: "10:00", to: "10:30"}]}
  - {id: supply, type: Source, interarrival: {dist: exponential, mean: 45s}}
  - {id: press, type: Machine, cycle_time: 38s, mtbf: {dist: exponential, mean: 4h}, mttr: {dist: exponential, mean: 10min}}
  - {id: buffer, type: Buffer, capacity: 8 parts}
  - {id: pack, type: Machine, cycle_time: {dist: normal, mean: 40s, sd: 3s}}
  - {id: packed, type: Sink}
flow:
  - [supply, press, buffer, pack, packed]
shifts:
  - {calendar: day-shift, applies_to: [press, pack], work: pause, repairs: pause, failures: pause}
```

The experiment starts on Monday 2 March at 06:00 and runs 272 hours, to the end
of the second Friday's shift. `shifts` stops both machines for the break and
outside the shift, and a repair waits too. The `Source` is the feeder of
`line.md`: while the press is busy it holds its blank, and its next 45 s count
from when the press takes it, so there is no queue in front of the press.

```sh
taktsim validate line.yaml
```

A model with a mistake is refused before it runs, with the place and a fix.
Write the rack as `capacity: 8`, and `validate` says:

```text
error[model.wrong_type] components[3].capacity: expected a count with a unit, such as `20 parts`, found the number 8
  example: 20 parts
```

With `--format json` the same error is a JSON line with `path`, `found`,
`allowed` and `example`. The example, written at `path`, removes the error; where
only a change elsewhere does, such as a misspelt key, the error has `fix`
instead: steps to set or remove. Put the unit back: `capacity: 8 parts`.

## 5. Is it my line?

```sh
taktsim render line.yaml
```

prints a Mermaid diagram of the flow (`flowchart LR`), each box with its
parameters. Paste it into any Mermaid viewer, or a GitHub comment, and ask the
line's engineer whether it is their line.

## 6. Run it, and look inside

```sh
taktsim run line.yaml --seed 1..10
```

Ten runs, one per seed. The first line is the answer, with its 95 % interval over
them; the other values are rounded to the digits ten runs can tell, and
`--details` prints each with its interval:

```text
In 272 h, packing-line made 4500 ± 40 parts, 16.56 ± 0.14 parts per hour. That is the average of 10 runs, 95 % sure to within the ±.
  pack       working 18 % · waiting for parts 9 % · planned time off 72 %
```

The runs are kept in the run store (`.taktsim/` here), and the last line
prints the experiment's id. With `--format json-summary` it is `experiment_id`, at the
top level of the document; it is there only when every run has its `run_id`,
which a run stopped early, by `--max-events` for one, does not. To see one
breakdown happen, take a run's id from the result (`--format json`,
`runs[0].run_id`) and read its trace:

```sh
taktsim trace query <run id> --filter "component == 'press' and state == 'down'" --limit 2
```

```text
#1316 3142.574444487s note press, message machine_state, state down
#1934 5608.347818892s note press, message machine_state, state down
```

The first breakdown came 3,142 s after the start, at 06:52. `--cursor` with the
printed `next page` reads on.

## 7. Fit it, on the first two weeks

The measurements: `taktsim schema observations` describes the CSV format. A
**checks file** says which signal of which entity is which value of the model,
the periods to compare and how close is close enough; `taktsim schema checks`
describes it. The values `compare` can check are KPIs of the model's
components: the `metrics` of `taktsim describe compare` list every kind, with its forms, the
component types it takes and its unit, and `comparable: true` on those
`compare` can check. Here: `throughput(<id>)` of the `Sink`, and
`state_shares(<id>)` of each `Machine`.

```yaml
# line.checks.yaml
format: taktsim-checks/1
periods: {calendar: day-shift}
checks:
  - metric: throughput(packed)
    data: {entity: Line, signal: good, kind: events}
    threshold: {relative: 5%}
  - metric: state_shares(press)
    data: {entity: Press, signal: state, kind: held}
    states: {"1": busy, "2": idle, "3": starved, "4": blocked, "5": down, "6": "off"}
    threshold: {absolute: 5%}
  - metric: state_shares(pack)
    data: {entity: Pack, signal: state, kind: held}
    states: {"1": busy, "2": idle, "3": starved, "4": blocked, "5": down, "6": "off"}
    threshold: {absolute: 5%}
```

Each good part is one event; a state code holds until the next row
(`kind: held`). `periods: {calendar: day-shift}` compares shift by shift, over
the shifts of the model's own calendar, so the night and the weekend are left
out on both sides. Then compare the stored experiment with the first two weeks:

```sh
taktsim compare <experiment id> fit-weeks.csv --checks line.checks.yaml
```

It exits with 5, a model that does not match:

```text
The model does not match the data on 2 of 13 values.

Doesn't match
  pack     working                    model 63 %   measured 79 %
  pack     waiting for parts          model 31 %   measured 15 %

Matches
  packed   parts per hour             model 56.3   measured 56.6
4525 of 36316 rows of the data were not used.
```

The text is for a person: plain words, rounded. The JSON document
(`--format json`) has every value as the checks name it, in the result's units:
`state_shares(pack)` with code 1, `busy`, and `differs`.
The line packs as many parts as the model, but its packing station is busy
79 % of the shift where the model's is busy 63 %. The feeder and the press set
the pace, so a slower station packs the same parts and waits less for them. How slow?
Busy time over parts packed, both per second of the shift, read from the
measured side of the JSON document: 0.786742 / 0.015712 = 50.1 s a part, not the
datasheet's 40 s. That is a number from the data, not a value tried until the
comparison passed. (The lead times are not checked here, so their 4,525 rows are
not used; the document's `unused` lists them.)

The fitted model is a new version, not an edit of the old one.
`taktsim validate line.yaml --set components.pack.cycle_time.mean=50s --format json`
returns it under `model`; or write it out:

```yaml
# fitted.yaml
format: "1.0"
model: {name: packing-line}
experiment: {type: terminating, start: "2026-03-02T06:00:00+01:00", horizon: 272h}
components:
  - id: day-shift
    type: ShiftCalendar
    pattern:
      - {shift: day, days: [mon, tue, wed, thu, fri], from: "06:00", to: "14:00", breaks: [{from: "10:00", to: "10:30"}]}
  - {id: supply, type: Source, interarrival: {dist: exponential, mean: 45s}}
  - {id: press, type: Machine, cycle_time: 38s, mtbf: {dist: exponential, mean: 4h}, mttr: {dist: exponential, mean: 10min}}
  - {id: buffer, type: Buffer, capacity: 8 parts}
  - {id: pack, type: Machine, cycle_time: {dist: normal, mean: 50s, sd: 3s}}
  - {id: packed, type: Sink}
flow:
  - [supply, press, buffer, pack, packed]
shifts:
  - {calendar: day-shift, applies_to: [press, pack], work: pause, repairs: pause, failures: pause}
```

```sh
taktsim run fitted.yaml --seed 1..10
taktsim compare <experiment id> fit-weeks.csv --checks line.checks.yaml
```

```text
Nothing in the data contradicts the model, but the data are too few to tell for 1 of 13 values.
  pack     working                    model 78 %   measured 79 %
```

It passes on the weeks it was fitted on. That alone proves little: the next
step checks it on weeks it has not seen.

## 8. Check it, on the next two weeks

The same model, started two weeks later. `--set` changes a value for one run
and keeps the file as it is. Unquoted, the date is refused:

```text
error[set.syntax] --set[0]: `2026-03-16T06:00:00+01:00` is not an override: the value is not one YAML node: `2026-03-16T06:00:00+01:00` is read as a date by some YAML parsers and as text by others; quote it for text, or write a JSON string: "2026-03-16T06:00:00+01:00"
```

Quoted, it runs:

```sh
taktsim run fitted.yaml --set 'experiment.start="2026-03-16T06:00:00+01:00"' --seed 1..10
taktsim compare <experiment id> check-weeks.csv --checks line.checks.yaml
```

```text
Nothing in the data contradicts the model, but the data are too few to tell for 4 of 13 values.

Can't tell yet: too little data to decide
  packed   parts per hour             model 56.3   measured 54.9
  press    broken down                model 4 %    measured 6 %
  pack     working                    model 78 %   measured 76 %
  pack     waiting for parts          model 16 %   measured 18 %
```

It passes on data it was not fitted on: exit 0. Read the "but" too. For four
values the gap fits the threshold, yet so would a larger one, so these data
cannot show that the model is that close: a pass is a statement with its
accuracy, not a certificate. In the JSON document each such value has
`verdict: cannot_tell_yet`, and its `next_step` says as fields what would
decide it (as text, `--details` says it in words): for the packing station's
busy share it `needs` `more_seeds`, `seeds` is 18 and `seeds_are` is `at_least`,
if the gap and the spreads stay where they are, and `run_arguments` is what to
give `taktsim run`, `--seed 1..18`. More weeks of data narrow the measured side.
(The interval is wider than 95 %: the comparison spreads its 5 % error rate
over the values it judges, so that the verdict holds for all of them
together.)

A file that holds almost nothing does not pass. When the readings stop in the
middle of every shift they reach, or are fewer than ten, `compare` exits with
code 5, `failed_because` says why, and `next_step` says what to add: where the
file does not cover the time compared, its `readings` gives the dates it should.

## 9. A what-if

`line.md` asks: would a rack of 16 instead of 8 pack more parts? Run the
fitted model with the change, on the same seeds, and compare the two runs
pair by pair:

```sh
taktsim run fitted.yaml --set 'experiment.start="2026-03-16T06:00:00+01:00"' --set "components.buffer.capacity=16 parts" --seed 1..10
taktsim what-if <base experiment id> <other experiment id> --metric "throughput(packed)"
```

```text
No significant difference: packed parts per hour, 16.55 → 16.55; the difference lies between -0.004 and +0.009.

The change: buffer capacity, 8 parts → 16 parts.

The range is 95 % sure, for this one comparison of two runs.

Each value with its ±, the ids, the pairing and what the verdicts assume: --details
```

The answer is a difference with its accuracy: at most 0.009 parts an hour more,
and possibly none. The rack is not what limits this line: the feeder and the
press set its pace, and the packing station keeps up with them. Without
`--metric`, `what-if` judges every value at once, at a stricter level so that
all hold together. Comparing many designs at once, a rack of 4, 8, 16 and 32,
is not in taktsim yet.

Each experiment of ten runs keeps its traces in the run store, about 7 MB here.
`taktsim store list` shows what each would free, and `taktsim store remove`
frees it. `run` does not yet warn when a trace grows large.

## 10. What this did not check

- **The data are made by taktsim.** The two CSV files are runs of the fitted
  model, so a model that matches exists by construction. A real plant adds
  what no model has: shifts that differ from day to day, codes that mean two
  things, a value the model holds constant. The
  [reality check](reality-check-v0.2.md) takes the same steps on a real
  brick line, and shows what they look like then.
- **Only what was checked.** The lead times were not compared; nor were the
  shares in any single shift (each value's `per_shift` lists them, shown and
  not judged).
- **One cause found.** The packing station was the one thing wrong here.
  When several are, change one at a time, from the data, and check each
  change on data the model was not fitted on.

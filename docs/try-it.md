# Try it

<!-- Where a new feature goes: a milestone adds its step to this main tour only if a
user meets it on the way from a first model to a decision about a real line; otherwise
it goes to try-it-more.md. Every step keeps the same shape: one sentence on what you
will see, the complete files (also in benchmarks/try-it/<folder>/), the commands, the
output trimmed to what matters, and one "Look for". The files, commands and output on
both pages are run by crates/taktsim-cli/tests/try_it.rs. -->

New to this? Read [what taktsim can do](what-it-can-do.md) first.

A short tour of taktsim, the way you would meet it on a line of your own: describe a
line in a text file, run it, watch it in the browser, see how sure the answer is, check the model against data
from the plant, ask whether a change helps, add shifts, read the OEE, and hand the
work to an AI agent. It takes about 35 minutes, and needs only the `taktsim` program and a browser.

**How the steps work.** Each step says where it runs: in a new, empty folder, or
(steps 3, 4 and 6) in the folder of step 2. Save the files it shows in that folder, or
copy them from the step's folder in
[`benchmarks/try-it/`](https://github.com/taktsim/taktsim/tree/main/benchmarks/try-it).
A file too long to show, such as the week of data in step 5, comes with a link to
download it instead; where the page shows its first lines, they end with `…` and
are not the file. Then run its commands there, in a terminal. Where a command shows `<experiment-id>`,
put the id that the run just before it printed on its last line
(`Experiment id: exp-…`), all of it. The output on this page is trimmed to the lines
that matter; yours has the same numbers.

When you have done the tour, [Explore more](try-it-more.md) has the rest: a week of
orders and which finish late, parts joined into a product, a panel cut into boards, a
repair bench, a car line whose stations move on together, and more.

**Did the tour with an earlier version?** New in 0.6 are steps 25 to 32 of
[Explore more](try-it-more.md): days that are different, people who are missing, a line that
starts with parts in it, mistakes in your data, when orders were finished, a model fitted to
your data, how well it fits, shown on the line, and what each stop of a day cost. The viewer also shows more at the end of
step 7 here, and of steps 7, 15 and 19 there: warnings, date and time, late orders, and the results
of the run. New in 0.5 were steps 19 to 24 there: kinds of stop, people, pallets, what to change first,
and a run as one web page. New in 0.4 were step 3 here, the line running in your browser, and step 18
there, machines that look like yours.

## 1. Install

You'll have the `taktsim` program on your computer.

[Install](install.md) says how to download it for Windows or Linux, check the
download, and get past the warning Windows shows the first time, and what to do on a
Mac. Then:

```sh
taktsim --version
```

It prints `taktsim` and its version. To try the newest version before it is released,
build it from a copy of the repository instead, with [Rust](https://rustup.rs):
`cargo install --path crates/taktsim-cli`.

**Look for:** Was anything in the install unclear, or did your computer refuse the
program?

## 2. Model a small line and run it

You'll see what one shift of a small line delivers, and where each machine spends its
time.

In a new, empty folder, save this as `line.yaml` (or copy
`benchmarks/try-it/first-line/line.yaml`):

```yaml
format: "1.0"
model: {name: first-line, seed: 1}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}}
  - {id: cut, type: Machine, cycle_time: 40s}
  - {id: buffer, type: Buffer, capacity: 5 parts}
  - {id: weld, type: Machine, cycle_time: {dist: normal, mean: 45s, sd: 5s}, mtbf: {dist: exponential, mean: 2h}, mttr: 10min}
  - {id: sink, type: Sink}
flow:
  - [source, cut, buffer, weld, sink]
```

Parts arrive about every 50 seconds. `cut` takes 40 seconds. Up to five parts wait in
`buffer`. `weld` takes about 45 seconds, and breaks down about every two hours
(`mtbf`) for ten minutes (`mttr`). `sink` counts the finished parts. The run lasts one
shift of eight hours.

```sh
taktsim validate line.yaml
taktsim run line.yaml
```

`validate` checks the file and answers `valid`. `run` prints:

```text
In 8 h, first-line made 438 parts, 54.8 parts per hour. This is one run: to see how much it varies, run more seeds, such as --seed 1..20.

Time from start to finish  average 2 min 30 s · median 1 min 35 s · 90 % of parts within 5 min 14 s
Parts inside               2.3 on average (buffer 0.9)

Where the time went
  source  stuck: next station full 23 %
  cut     working 61 % · idle 35 % · stuck: next station full 4 %
  weld    working 69 % · waiting for parts 23 % · broken down 8 %
```

The first line is the answer. "Where the time went" shares out each machine's eight
hours: `cut` is idle when no part has arrived, and stuck when `buffer` is full, so it
cannot pass its part on; `source` is stuck when `cut` is still busy.

Now a mistake. Save this as `mistake.yaml` (or copy
`benchmarks/try-it/first-line/mistake.yaml`): the same line, with `cycle_time`
misspelt on `cut`.

```yaml
format: "1.0"
model: {name: first-line, seed: 1}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}}
  - {id: cut, type: Machine, cycle_tme: 40s}
  - {id: buffer, type: Buffer, capacity: 5 parts}
  - {id: weld, type: Machine, cycle_time: {dist: normal, mean: 45s, sd: 5s}, mtbf: {dist: exponential, mean: 2h}, mttr: 10min}
  - {id: sink, type: Sink}
flow:
  - [source, cut, buffer, weld, sink]
```

```sh
taktsim validate mistake.yaml   # refused: exit code 1
```

```text
error[model.unknown_field] components[1].cycle_tme: unknown key `cycle_tme` (did you mean `cycle_time`?); allowed: …
  at: mistake.yaml:6:30
  fix: set components[1].cycle_time to "40s", then remove components[1].cycle_tme
```

**Look for:** `weld` is waiting for parts 23 % of the time, although parts wait
upstream. Can you see why? ([Starving and
blocking](concepts/06-starving-blocking.md) explains it.)

## 3. Watch the line run

You'll see the shift of step 2 play in your browser, stop at a breakdown, and change
when you change the file.

Stay in the folder of step 2 (`benchmarks/try-it/first-line/`), and run:

<!-- `taktsim view` goes on until Ctrl+C, so the test follows this step by itself
instead of running it with the others. -->

```sh
taktsim view line.yaml
```

```text
line.yaml is shown at http://127.0.0.1:8300/
The page follows the file. Ctrl+C ends it.
```

Your browser opens the page and starts to play: one minute of the shift each second.
If no browser opens, open the address yourself. The page comes from your own computer,
and only your computer can open it. With the Docker image this step does not work: it
needs [the program itself](install.md).

- **Go to the first breakdown:** press Space to stop, then Shift and the right arrow.
  The clock shows 00:38:01, and `weld` is broken down.
- **Watch what it does to the line:** press Space again. `buffer` fills up, and once it
  holds 5 of 5, `cut` is stuck as well, although nothing is wrong with it.
- **Move around:** drag to move, turn the wheel to zoom, double-click a station to go
  to it, and press F to see the whole line again. The strip below shows every station's day; click
  it to jump to a moment. `?` lists all the keys.

Now change the line while you watch. Open `line.yaml` in an editor, change `capacity: 5
parts` to `capacity: 40 parts`, and save. The page redraws the line and stays at the
moment it showed: go to the same breakdown again, and `cut` keeps working through it. Then type a
mistake, such as `cycle_tme`, and save: the page says what is wrong and in which line,
and keeps the last drawing that worked. Put both back as they were, since the next steps
use the file, and press Ctrl+C in the terminal to end.

What you watch is one run, one possible day. It shows how the line behaves; how much it
makes on average is the next step's question.

Why: [Starving and blocking](concepts/06-starving-blocking.md).

**Look for:** How long after `weld` broke down did `cut` get stuck? Could you tell from
the picture alone, without reading the words, which station had the problem?

## 4. Twenty runs and an error bar

You'll see every number with a ± range, from twenty shifts that differ only in their
luck.

Stay in the folder of step 2 (`benchmarks/try-it/first-line/`), and run:

```sh
taktsim run line.yaml --seed 1..20
```

```text
In 8 h, first-line made 437 ± 7 parts, 54.6 ± 0.9 parts per hour. That is the average of 20 runs, 95 % sure to within the ±.

Time from start to finish  average 2 min 20 s · median 1 min 35 s · 90 % of parts within 4 min 20 s
…
Each value with its ±, the seeds and the notes on accuracy: --details
Experiment id: exp-…
```

Each seed is one more shift with other random arrival times, weld times and
breakdowns. "437 ± 7" means: over many shifts, the average per shift is between 430
and 444 parts, and twenty shifts make that 95 % sure; single shifts vary more than
that. The other values are rounded to the digits the
twenty shifts can tell. Run the same command again: the answer comes at once, because
taktsim keeps every run it made. Add `--details` to see every value with its ±;
`--format json` gives every number, each seed's own included, for a program or an
agent to read.

Why: one run is one sample, like one day at the plant; [Simulation you can
trust](concepts/13-trustworthy-results.md) shows how many runs are enough.

**Look for:** How far was step 2's single shift (438 parts) from the average of twenty?

## 5. Compare the model with a week measured on the line

You'll see the model checked against a week of plant data, the value that doesn't
match, and the check passing once the model is fixed.

Pretend the line of step 2 is real, and you logged it for a week: five shifts from
Monday 2 March 2026 at 6:00, every finished part with its lead time, and every change
of the welder's state. The week in the repository was made from a "real" line that
differs from your model in one value; finding it is the exercise. In a new, empty
folder, you need three files.

`line.yaml` (or copy `benchmarks/try-it/measured-week/line.yaml`) is step 2's line
with one addition, `start`: the date and time the shift begins, so that the model's
clock matches the data's.

```yaml
format: "1.0"
model: {name: first-line, seed: 1}
experiment: {type: terminating, horizon: 8h, start: "2026-03-02T06:00:00+01:00"}
components:
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}}
  - {id: cut, type: Machine, cycle_time: 40s}
  - {id: buffer, type: Buffer, capacity: 5 parts}
  - {id: weld, type: Machine, cycle_time: {dist: normal, mean: 45s, sd: 5s}, mtbf: {dist: exponential, mean: 2h}, mttr: 10min}
  - {id: sink, type: Sink}
flow:
  - [source, cut, buffer, weld, sink]
```

`line.checks.yaml` (or copy `benchmarks/try-it/measured-week/line.checks.yaml`) says
what to compare, how close is close enough, and which code in the data stands for
which state of the welder:

```yaml
# What to compare between the model and week.csv, and how close is close enough.
format: taktsim-checks/1
periods: {every: 24h, count: 5}
checks:
  - metric: throughput(sink)
    data: {entity: Line 1, signal: good, kind: events}
    threshold: {relative: 5%}
  - metric: state_shares(weld)
    data: {entity: Weld, signal: state, kind: held}
    states: {"1": busy, "2": idle, "3": starved, "4": blocked, "5": down}
    threshold: {absolute: 5%}
  - metric: lead_time(sink)
    data: {entity: Line 1, signal: lead_time, kind: events}
    threshold: {relative: 20%}
```

`week.csv` is the data, one reading per row: 10,746 rows, too long to show here.
Download it into the folder: right-click [this link to
`week.csv`](https://raw.githubusercontent.com/taktsim/taktsim/main/benchmarks/try-it/measured-week/week.csv),
choose the item that asks where to save ("Save Link As…", or "Download Linked File
As…" in Safari), pick the folder, and keep the name `week.csv`. If it went to your
Downloads folder instead, move it into the folder. Or copy `benchmarks/try-it/measured-week/week.csv` from a copy of the
repository. Do not save the lines below as the file: they are only its first rows, to
show what a reading looks like, and `…` stands for the 10,743 rows after them.

```csv
timestamp,entity,signal,value,unit
2026-03-02T06:00:00+01:00,Weld,state,3,1
2026-03-02T06:01:27.662385568+01:00,Weld,state,1,1
2026-03-02T06:02:23.656955302+01:00,Line 1,good,1,parts
…
```

Run ten shifts of the model and compare them with the week:

```sh
taktsim run line.yaml --seed 1..10
taktsim compare <experiment-id> week.csv --checks line.checks.yaml   # fails: exit code 5
```

```text
The model does not match the data on 1 of 7 values.

Doesn't match
  weld   waiting for parts           model 24 %         measured 9 %

Can't tell yet: too little data to decide
  sink   parts per hour              model 54           measured 53
  weld   working                     model 68 %         measured 82 %         gap over the threshold
  weld   broken down                 model 8 %          measured 10 %
  sink   time from start to finish   model 2 min 20 s   measured 4 min 10 s   gap over the threshold

Matches
  weld   idle                        model 0 %          measured 0 %
  weld   stuck: next station full    model 0 %          measured 0 %

More data would decide the "can't tell yet" lines.
```

In the model the welder waits for parts 24 % of the time; on the line, 9 %. The real
welder is slower. Try 55 seconds instead of 45. `--set` changes one value for one
command, without touching the file:

```sh
taktsim run line.yaml --seed 1..10 --set "components.weld.cycle_time={dist: normal, mean: 55s, sd: 5s}"
taktsim compare <experiment-id> week.csv --checks line.checks.yaml
```

```text
Nothing in the data contradicts the model, but the data are too few to tell for 5 of 7 values.

Can't tell yet: too little data to decide
  sink   parts per hour              model 53           measured 53
  weld   working                     model 81 %         measured 82 %
  weld   waiting for parts           model 11 %         measured 9 %
  weld   broken down                 model 8 %          measured 10 %
  sink   time from start to finish   model 3 min 40 s   measured 4 min 10 s
```

The 7 values are the parts per hour, the share of time the welder spends in each of
its 5 states, and the average time from start to finish. "Doesn't match" means the gap
between model and line is larger than your threshold, by more than chance explains.
"Can't tell yet" means one week is too little data to decide either way; "gap over the
threshold" marks a value whose gap is already larger than the threshold, which more
data could show not to match. Nothing contradicts the model now, but the data cannot
prove it right either. Add `--details` to see, for each value, how much more data
would decide it, and a score of how far the model is off: with 45 seconds it is 5.9,
with 55 seconds 1. About 1 is what chance alone makes.

Here you tried the 55 seconds by hand. In [Explore more](try-it-more.md), step 28 looks for mistakes in
such data first, step 30 lets taktsim find the time, and step 31 shows the gaps on the line.

Why: [From model to reality](concepts/14-model-to-reality.md).

**Look for:** Did the "Doesn't match" line point you to the right value to change? Was
`line.checks.yaml` clear to read?

## 6. A bigger buffer: does it help, or is it noise?

You'll see what a buffer of 40 places instead of 5 changes, with its own error bar.

Go back to the folder of step 2 (`benchmarks/try-it/first-line/`). Run the line as it
is, then with the bigger buffer, and compare the two:

```sh
taktsim run line.yaml --seed 1..20
taktsim run line.yaml --seed 1..20 --set "components.buffer.capacity=40 parts"
taktsim what-if <first-id> <second-id> --metric "throughput(sink)" --target "delivered(sink) >= 450 parts"
```

`<first-id>` and `<second-id>` are the experiment ids the two runs print last.

```text
Higher with the change: sink parts per hour, 54.6 → 56.8, by 2.2 ± 0.5.

The change: buffer capacity, 5 parts → 40 parts.

delivered(sink) >= 450 parts: in 2 of 20 base runs (10 %; 95 % sure between 1 % and 32 %), and in 13 of 20 other runs (65 %; 95 % sure between 40 % and 85 %).

The ± is 95 % sure, for this one comparison of two runs.

Each value with its ±, the ids, the pairing and what the verdicts assume: --details
```

"Higher" means the difference is more than chance explains: it is not noise. The base
is the first run, the other the second. Both used seeds 1 to 20, so each pair of shifts
had the same arrivals and breakdowns, and the difference is measured more sharply
(± 0.5) than either run alone (± 0.9 and ± 0.7; `--details` shows them). The line on
`delivered(sink)` says how often a shift delivers 450 parts, with what twenty shifts
can tell: between 40 % and 85 % of shifts, not exactly 65 %. "One comparison" is a
warning: ask twenty what-ifs and keep the best, and one of them may look better by
chance alone.

Why: [Buffers](concepts/07-buffers.md).

**Look for:** Is 2.2 parts an hour worth 35 more places? Did the range "between 40 %
and 85 %" change how you read "65 %"?

## 7. Two shifts, breaks and a planned stop

You'll see a week on two shifts, with breaks, nights and the weekend off, and a
cleaning stop that comes at a different time each morning.

In a new, empty folder, save this as `shifts.yaml` (or copy
`benchmarks/try-it/shifts/shifts.yaml`):

```yaml
format: "1.0"
model: {name: two-shifts, seed: 42}
experiment: {type: terminating, horizon: 7d, start: "2026-03-23T06:00:00+01:00"}
components:
  - id: two-shift
    type: ShiftCalendar
    pattern:
      - shift: early
        days: [mon, tue, wed, thu, fri]
        from: "06:00"
        to: "14:00"
        breaks: [{from: "09:00", to: "09:15"}, {from: "11:45", to: "12:15"}]
        planned_stops:
          - {stop: clean, window: {from: "12:30", to: "14:00"}, duration: {dist: uniform, min: 20min, max: 40min}, chance: 80%, counts_as: loss}
      - shift: late
        days: [mon, tue, wed, thu, fri]
        from: "14:00"
        to: "22:00"
        breaks: [{from: "18:00", to: "18:30"}]
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 40s}}
  - {id: cut, type: Machine, cycle_time: 42s, mtbf: {dist: exponential, mean: 6h}, mttr: 12min}
  - {id: buf1, type: Buffer, capacity: 20 parts}
  - {id: weld, type: Machine, cycle_time: 45s}
  - {id: sink, type: Sink}
flow:
  - [source, cut, buf1, weld, sink]
shifts:
  - {calendar: two-shift, applies_to: [cut, weld], work: pause, repairs: pause, failures: pause}
```

The week starts on Monday 23 March 2026 at 6:00. The calendar `two-shift` has an early
and a late shift, Monday to Friday, with their breaks. On four mornings in five, the
early shift stops to clean, for 20 to 40 minutes, sometime between 12:30 and 14:00;
`counts_as: loss` counts that time against the machines, as a breakdown is. The
`shifts:` line says that `cut` and `weld` follow the calendar, and that a cycle, a
repair and the time to the next breakdown all pause while the line is off. If you forget
that line, the model runs around the clock, and both `taktsim validate` and `taktsim run`
warn that no component follows `two-shift`.

```sh
taktsim run shifts.yaml
```

```text
Where the time went
  two-shift  working time 43 % · on a break 4 % · in a planned stop <1 % · planned time off 52 %
  source     stuck: next station full 70 %
  cut        working 32 % · idle 11 % · broken down <1 % · in a planned stop <1 % · planned time off 56 %
  weld       working 34 % · waiting for parts 9 % · in a planned stop <1 % · planned time off 56 %

Shifts of two-shift
#  shift  date        sink parts per hour
0  early  2026-03-23                 54.9
1  late   2026-03-23                 58.5
2  early  2026-03-24                 54.5
3  late   2026-03-24                   61
```

"Planned time off" is the breaks, nights and the weekend; "in a planned stop" is the
cleaning. Below the machines, one row per shift; its parts per hour are per hour of
the shift, breaks included.

Now see that warning in the picture too: run `taktsim view shifts.yaml`, delete the last two
lines of the file, from `shifts:` on, and save. Above the line the page says that no
component follows `two-shift`, and in which line that calendar is, and the two machines now
work through the night. A click on "1 warning about the model" folds it up. Put the two lines
back and save, and the warning is gone. The panel on the right has the results at the end of
the run: the OEE of each station, and the shifts with the same numbers as above. Ctrl+C in the
terminal ends it.

**Look for:** The early shifts deliver less than the late ones on most days. Can you
tell why from the model? Is a row per shift what you would want from a week?

## 8. The OEE, and the plant's own figure

You'll see each machine's OEE, and check the welder's against the OEE the plant
reports.

OEE is availability × performance × quality: the share of planned time that made good
parts at full speed. taktsim reports it for every machine. In a new, empty folder, you
need three files.
`line.yaml` (or copy `benchmarks/try-it/oee/line.yaml`) is the line of step 5:

```yaml
format: "1.0"
model: {name: first-line, seed: 1}
experiment: {type: terminating, horizon: 8h, start: "2026-03-02T06:00:00+01:00"}
components:
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}}
  - {id: cut, type: Machine, cycle_time: 40s}
  - {id: buffer, type: Buffer, capacity: 5 parts}
  - {id: weld, type: Machine, cycle_time: {dist: normal, mean: 45s, sd: 5s}, mtbf: {dist: exponential, mean: 2h}, mttr: 10min}
  - {id: sink, type: Sink}
flow:
  - [source, cut, buffer, weld, sink]
```

`oee.csv` (or copy `benchmarks/try-it/oee/oee.csv`) is the welder's OEE and
availability for five shifts, as the plant's own system reports them:

```csv
timestamp,entity,signal,value,unit
2026-03-02T14:00:00+01:00,Weld,oee,64.6,%
2026-03-02T14:00:00+01:00,Weld,availability,72.8,%
2026-03-03T14:00:00+01:00,Weld,oee,57.1,%
2026-03-03T14:00:00+01:00,Weld,availability,64.8,%
2026-03-04T14:00:00+01:00,Weld,oee,61.8,%
2026-03-04T14:00:00+01:00,Weld,availability,68.8,%
2026-03-05T14:00:00+01:00,Weld,oee,61.8,%
2026-03-05T14:00:00+01:00,Weld,availability,70.3,%
2026-03-06T14:00:00+01:00,Weld,oee,57.9,%
2026-03-06T14:00:00+01:00,Weld,availability,65.1,%
```

`oee.checks.yaml` (or copy `benchmarks/try-it/oee/oee.checks.yaml`) says how to read
those figures:

```yaml
# The welder's OEE and availability as the plant reports them: one figure per
# 8-hour shift, stamped at the shift's end, compared within 2 points.
format: taktsim-checks/1
periods: {every: 24h, count: 5}
checks:
  - metric: oee(weld)
    data: {entity: Weld, signal: oee, kind: reported, interval: 8h, stamped: end}
    threshold: {absolute: 2%}
  - metric: oee(weld)[factor=availability]
    data: {entity: Weld, signal: availability, kind: reported, interval: 8h, stamped: end}
    threshold: {absolute: 2%}
```

```sh
taktsim run line.yaml --seed 1..20
```

```text
Where the time went
  source  stuck: next station full 23 %
  cut     working 61 % · idle 35 % · stuck: next station full 5 %
  weld    working 68 % · waiting for parts 23 % · broken down 8 %

Machine  availability  performance  quality   OEE
cut              61 %        >99 %    100 %  61 %
weld             68 %        >99 %    100 %  68 %
```

Availability is the time a machine is working, over the planned time. `cut` is idle
35 % of the time, waiting for parts to arrive, so its availability is only 61 %,
though it never breaks down. A low factor shows where a machine's OEE loses, which is
not necessarily where the line loses output: `cut` is idle because parts arrive more
slowly than it cuts them. Performance is about 100 %: the model does not know how fast
the machines should be, and the notes below the table say so. Now compare with the
plant:

```sh
taktsim compare <experiment-id> oee.csv --checks oee.checks.yaml   # fails: exit code 5
```

```text
The model does not match the data on 1 of 2 values.

Doesn't match
  weld   OEE            model 68 %   measured 61 %

Can't tell yet: too little data to decide
  weld   availability   model 68 %   measured 68 %

No ideal cycle time is stated for weld, so its performance is measured against its own average time: about 100 % by construction, with no speed losses counted. State `ideal_cycle_time` to count them.
```

The welder's OEE does not match: 68 % in the model against 61 % at the plant, while
its availability is the same on both sides. The plant counts the welder's speed
against its rated 40 seconds. The model, told no rated time, counts it against its own
average, and `compare` says so in its note: "No ideal cycle time is stated for weld".
Give it the rated time:

```sh
taktsim run line.yaml --seed 1..20 --set "components.weld.ideal_cycle_time=40s"
taktsim compare <experiment-id> oee.csv --checks oee.checks.yaml
```

```text
weld             68 %         89 %    100 %  61 %
Nothing in the data contradicts the model, but the data are too few to tell for 2 of 2 values.
  weld   OEE            model 61 %   measured 61 %
```

Why: [Availability (OEE)](concepts/glossary.md#availability-oee) in the glossary.

**Look for:** Does counting the time `cut` is idle against its availability match how
your plant counts it?

## 9. Hand the task to an AI agent

You'll see where an AI agent that has never seen taktsim gets stuck, with only the
program and a task.

[The agent tutorial](tutorial.md) takes a packing line from a description and two files
of measurements to a model that matches them, and ends with a what-if. Give the same
task to an agent that has not seen the tutorial. Copy the four files of
[`benchmarks/tutorial/`](https://github.com/taktsim/taktsim/tree/main/benchmarks/tutorial)
into an empty folder: `line.md`, `fit-weeks.csv`, `check-weeks.csv` and `task.md`.
Start an agent there with `taktsim` on its path (for example, run `claude` in that
folder), and give it everything in `task.md` below the `---` line. Then read the
tutorial yourself and compare. The [CLI reference](cli-reference.md) lists every command.

**Look for:** Where did the agent get stuck: a name it had to guess, an error it could
not act on, an output it misread? Did it find the packing time from the data, or try
values until the comparison passed?

## 10. Tell us

What confused you, what was wrong, what was missing, what you wanted to ask that
taktsim could not answer: open an issue on
[GitHub](https://github.com/taktsim/taktsim/issues/new/choose) with the **"I tried
it"** form. Nothing has to be a bug.

- Were the numbers readable? Did you look for something that was not there?
- Did anything surprise you, in this tour or in [Explore more](try-it-more.md)?
- What would you ask next about a line of your own?

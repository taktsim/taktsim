# Explore more

<!-- The steps that are not part of the main tour (try-it.md), in the same shape:
one sentence, the complete files (also in benchmarks/try-it/<folder>/), the commands,
the trimmed output, one "Look for". crates/taktsim-cli/tests/try_it.rs runs them. -->

More of taktsim, after [the main tour](try-it.md). The steps work the same way. Each
says where it runs: in a new, empty folder, or in the folder of a step of the tour.
Save the files it shows there (or copy them from its folder in
[`benchmarks/try-it/`](https://github.com/taktsim/taktsim/tree/main/benchmarks/try-it));
a file too long to show comes with a link to download it instead. Then run its
commands. Where a command shows `<experiment-id>` or `<run-id>`, put the
id that the run just before it printed on its last line. Take the steps in any order.

**To describe a line of your own,** start with the step that looks most like it: a repair
bench (6), parts joined (13) or cut (14), a week of orders (15), stations that all move on
together (16), a line that changes over as one (17), a machine that stops for several
reasons (19), one that waits for people (20), people who load machines or work by hand
(21), pallets that go round (22), a week in which some days are different (25), people who are
missing now and then (26), or a shift that starts with parts in the line (27). In step 18 its
machines get their own look. Step 23 asks what to change first, and works with any of them.

**If you have measurements from your line,** start with step 5 of the tour. Then step 28 looks for
mistakes in what was measured, step 29 checks when orders were finished against the plant's list,
step 30 fits a model to the data, step 31 shows at which station a model doesn't match the plant,
and step 32 says what each stop of yesterday cost.

## 1. Run until the answer is precise enough

You'll see taktsim decide how many runs it needs for the precision you ask.

In a new, empty folder, save this as `line.yaml` (or copy
`benchmarks/try-it/precision/line.yaml`): the tour's
first line, with a target in `precision`, the throughput to within 2 %.

```yaml
format: "1.0"
model: {name: first-line, seed: 1}
experiment:
  type: terminating
  horizon: 8h
  precision: { throughput(sink): 2% }
components:
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}}
  - {id: cut, type: Machine, cycle_time: 40s}
  - {id: buffer, type: Buffer, capacity: 5 parts}
  - {id: weld, type: Machine, cycle_time: {dist: normal, mean: 45s, sd: 5s}, mtbf: {dist: exponential, mean: 2h}, mttr: 10min}
  - {id: sink, type: Sink}
flow:
  - [source, cut, buffer, weld, sink]
```

Without limits on runs and time, taktsim refuses, and says which it needs:

```sh
taktsim run line.yaml   # refused: exit code 1
```

```text
error[run.no_budget] --max-runs: `experiment.precision` runs until a target is reached, which needs --max-runs
```

With the limits:

```sh
taktsim run line.yaml --max-runs 200 --max-seconds 120
```

```text
In 8 h, first-line made 434 ± 8 parts, 54.2 ± 1.0 parts per hour. That is the average of 10 runs, about 95 % sure to within the ±.
…
The precision asked for, sink parts per hour to ± 2 %, was reached with 10 runs.
```

"About" 95 %: the runs stopped when the answer was precise enough, so the 95 % may be
a little less sure than with a number of runs fixed beforehand.

**Look for:** Add `--set "experiment.precision={throughput(sink): 1%}"` to the second
command. How many runs does it need for 1 %?

## 2. Leave out the hours a line takes to fill

You'll see taktsim find how long a line takes to fill, and leave that time out of its
averages.

A shift starts empty, and that is part of what you ask about it. A line that runs day
and night is different: the hours while it fills are not how it usually runs. Save this
as `fill.yaml` in a new, empty folder (or copy `benchmarks/try-it/warm-up/fill.yaml`):

```yaml
format: "1.0"
model: {name: fill-line, seed: 1}
experiment: {type: steady_state, horizon: 24h, warm_up: {detect: mser5}}
components:
  - {id: source, type: Source, interarrival: 1min}
  - {id: buffer, type: Buffer, capacity: 120 parts}
  - {id: press, type: Machine, cycle_time: {dist: lognormal, mean: 2min, sigma: 0.3}}
  - {id: queue, type: Buffer, capacity: 1000 parts}
  - {id: pack, type: Machine, cycle_time: {dist: exponential, mean: 1min}}
  - {id: sink, type: Sink}
flow:
  - [source, buffer, press, queue, pack, sink]
```

A part arrives every minute and the press needs two, so the buffer of 120 fills by one
part every two minutes: it is full after about four hours. `steady_state` asks for the
line as it usually runs, and `warm_up: {detect: mser5}` lets taktsim find where that
starts, from ten extra runs that it does not count.

```sh
taktsim run fill.yaml --seed 1..20
```

```text
From 4 h 55 min to 24 h, fill-line made 30.04 ± 0.19 parts per hour. That is the average of 20 runs, 95 % sure to within the ±.

Warm-up                    the first 4 h 55 min left out, found in 10 extra runs
Time from start to finish  average 3 h 55 min · median 4 h 2 min · 90 % of parts within 4 h 10 min
Parts inside               122 on average (buffer 120 · queue 0.16)
```

You can choose the length yourself:

```sh
taktsim run fill.yaml --seed 1..20 --set "experiment.warm_up=4h"
```

```text
Warm-up                    the first 4 h left out, as the model says
```

Or count the empty start in, as for a shift, with a terminating experiment:

```sh
taktsim run fill.yaml --seed 1..20 --set "experiment={type: terminating, horizon: 24h}"
```

```text
Parts inside               112 on average (buffer 110 · queue 0.16)
```

A steady-state experiment with no warm-up at all is refused:

```sh
taktsim validate fill.yaml --set "experiment={type: steady_state, horizon: 24h}"   # refused: exit code 1
```

```text
error[model.warm_up_required] experiment.warm_up: a steady-state experiment needs a warm-up rule, since its statistics leave the warm-up out: a fixed length such as `warm_up: 2h`, or `warm_up: {detect: mser5}`
```

Why: [Simulation you can trust](concepts/13-trustworthy-results.md), on warm-up.

**Look for:** Does a warm-up near four hours fit a buffer that fills by one part every
two minutes? How many fewer parts are inside with the empty start counted in?

## 3. Check taktsim against a textbook formula

You'll see taktsim match a queue whose answer is known, so you can check it yourself.

In a new, empty folder, save this as `queue.yaml` (or copy
`benchmarks/try-it/formula/queue.yaml`):

```yaml
format: "1.0"
model: {name: queue, seed: 1}
experiment: {type: steady_state, horizon: 10h, warm_up: {detect: mser5}}
components:
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 10s}}
  - {id: queue, type: Buffer, capacity: 1000 parts}
  - {id: server, type: Machine, cycle_time: {dist: exponential, mean: 8s}}
  - {id: sink, type: Sink}
flow:
  - [source, queue, server, sink]
```

Parts arrive at random, every 10 seconds on average, at one machine that takes 8
seconds on average: it is busy 8/10 = 80 % of the time. For this queue the textbook
says there are 0.8/(1 − 0.8) = 4 parts in it on average, and by Little's Law each spends
4 × 10 s = 40 s in it.

```sh
taktsim run queue.yaml --seed 1..20
```

```text
From 6 min to 10 h, queue made 360 ± 3 parts per hour. That is the average of 20 runs, 95 % sure to within the ±.

Warm-up                    the first 6 min left out, found in 10 extra runs
Time from start to finish  average 40 s · median 28 s · 90 % of parts within 1 min 31 s
Parts inside               4.0 on average (queue 3.2)

Where the time went
  server  working 80 % · idle 20 %
```

The first line has its ± range; the other values are rounded to the digits the twenty
runs can tell. Add `--details` to see each with its own range:

```sh
taktsim run queue.yaml --seed 1..20 --details
```

```text
Lead time  mean 40 s ± 3 s · median 28 s ± 2 s · 90 % within 1 min 31 s ± 7 s
WIP        4.0 ± 0.3 items in the system on average (queue 3.2 ± 0.3)
server   19.8 ± 1.1 %  80.2 ± 1.1 %
```

At 9 seconds the machine is busy 90 % of the time, and the formula says 9 parts and 90
s. Near full load the queue takes hours to settle, so run 48 hours:

```sh
taktsim run queue.yaml --seed 1..20 --set "components.server.cycle_time={dist: exponential, mean: 9s}" --horizon 48h
```

```text
Time from start to finish  average 1 min 29 s · median 1 min 2 s · 90 % of parts within 3 min 30 s
Parts inside               8.9 on average (queue 8.0)
```

How far to trust the ranges: on short runs like these, the ranges of parts per hour and
working time hold the true value about 95 times in 100, as they claim, but the range of
parts inside only about 94 times and that of the time from start to finish about 93. Longer runs bring all four back
to 95. When WIP or lead time matter, run longer.

Why: [Little's Law](concepts/03-littles-law.md) and [Utilization and
waiting](concepts/05-utilization.md).

**Look for:** Are 4 parts, 40 s, 80 % and 360 parts an hour inside the ± ranges?

## 4. Send parts different ways

You'll see two welders share the work, premium parts go to paint, and some parts come
back for rework.

In a new, empty folder, save this as `routed.yaml` (or copy
`benchmarks/try-it/routing/routed.yaml`):

```yaml
format: "1.0"
model: {name: routed-line, seed: 1}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}, variants: {basic: 80%, premium: 20%}}
  - {id: cut, type: Machine, cycle_time: 40s}
  - {id: weld-1, type: Machine, cycle_time: 70s}
  - {id: weld-2, type: Machine, cycle_time: 70s}
  - {id: qc, type: Machine, cycle_time: 20s}
  - {id: paint, type: Machine, cycle_time: 3min}
  - {id: pack, type: Machine, cycle_time: 30s}
  - {id: sink, type: Sink}
flow:
  - [source, cut]
  - {from: cut, to: [weld-1, weld-2], choose: shortest_queue}
  - {from: [weld-1, weld-2], to: qc}
  - {from: qc, to: paint, when: "variant == 'premium'"}
  - {from: qc, split: {cut: 5%, pack: 95%}}
  - [paint, pack, sink]
```

Each part goes to the welder with the shorter queue. Premium parts leave `qc` for
`paint`; of the others, 5 % go back to `cut` for rework.

```sh
taktsim run routed.yaml
```

```text
Parts per hour by variant  basic 42.9 · premium 10.8
…
  weld-1  working 61 % · waiting for parts 30 % · stuck: next station full 8 %
  weld-2  working 47 % · waiting for parts 43 % · stuck: next station full 10 %
```

Now forget to say how many parts come back. Save this as `mistake.yaml` (or copy
`benchmarks/try-it/routing/mistake.yaml`): the same line, with `to: [cut, pack]` in
place of the last `split`.

```yaml
format: "1.0"
model: {name: routed-line, seed: 1}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}, variants: {basic: 80%, premium: 20%}}
  - {id: cut, type: Machine, cycle_time: 40s}
  - {id: weld-1, type: Machine, cycle_time: 70s}
  - {id: weld-2, type: Machine, cycle_time: 70s}
  - {id: qc, type: Machine, cycle_time: 20s}
  - {id: paint, type: Machine, cycle_time: 3min}
  - {id: pack, type: Machine, cycle_time: 30s}
  - {id: sink, type: Sink}
flow:
  - [source, cut]
  - {from: cut, to: [weld-1, weld-2], choose: shortest_queue}
  - {from: [weld-1, weld-2], to: qc}
  - {from: qc, to: paint, when: "variant == 'premium'"}
  - {from: qc, to: [cut, pack]}
  - [paint, pack, sink]
```

```sh
taktsim validate mistake.yaml   # refused: exit code 1
```

```text
error[model.not_allowed] flow[4]: a loop without an exit: cut -> weld-1 -> qc -> cut is not allowed; …
  fix: set flow[4].split to {"cut":"5%","pack":"95%"}, then remove flow[4].to
```

A part would go to `cut` or `pack`, whichever is free first, so a finished part could go
round for ever. The message suggests a split, with the names from your own model.

**Look for:** `weld-1` works more than `weld-2`: a tie in queue length goes to the first
in the list. Is that what you expected? Would you have known what to change from the
message alone?

## 5. Variants in a planned order

You'll see three orders of the same mix of parts give very different times in
changeover.

A real line often runs to a plan, such as "3 large in every 10, evenly spaced", and
with changeovers the order decides how many there are. Here the welder needs 30
seconds (`setup: {per_variant: 30s}`) whenever the variant changes. In a new, empty
folder, save these three files: the same line, with the same 30 % of large parts in
three orders.

`even.yaml` (or copy `benchmarks/try-it/variants/even.yaml`): 3 large in every 10,
spread out, written in order:

```yaml
format: "1.0"
model: {name: first-line, seed: 1}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}, sequence: [large, small, small, large, small, small, large, small, small, small]}
  - {id: cut, type: Machine, cycle_time: 40s}
  - {id: buffer, type: Buffer, capacity: 5 parts}
  - {id: weld, type: Machine, cycle_time: {dist: normal, mean: 45s, sd: 5s}, mtbf: {dist: exponential, mean: 2h}, mttr: 10min, setup: {per_variant: 30s}}
  - {id: sink, type: Sink}
flow:
  - [source, cut, buffer, weld, sink]
```

`shares.yaml` (or copy `benchmarks/try-it/variants/shares.yaml`): each part drawn at
random, 30 % large:

```yaml
format: "1.0"
model: {name: first-line, seed: 1}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}, variants: {large: 30%, small: 70%}}
  - {id: cut, type: Machine, cycle_time: 40s}
  - {id: buffer, type: Buffer, capacity: 5 parts}
  - {id: weld, type: Machine, cycle_time: {dist: normal, mean: 45s, sd: 5s}, mtbf: {dist: exponential, mean: 2h}, mttr: 10min, setup: {per_variant: 30s}}
  - {id: sink, type: Sink}
flow:
  - [source, cut, buffer, weld, sink]
```

`campaign.yaml` (or copy `benchmarks/try-it/variants/campaign.yaml`): 30 large, then
70 small:

```yaml
format: "1.0"
model: {name: first-line, seed: 1}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}, sequence: [{variant: large, count: 30 parts}, {variant: small, count: 70 parts}]}
  - {id: cut, type: Machine, cycle_time: 40s}
  - {id: buffer, type: Buffer, capacity: 5 parts}
  - {id: weld, type: Machine, cycle_time: {dist: normal, mean: 45s, sd: 5s}, mtbf: {dist: exponential, mean: 2h}, mttr: 10min, setup: {per_variant: 30s}}
  - {id: sink, type: Sink}
flow:
  - [source, cut, buffer, weld, sink]
```

A `sequence` releases parts in exactly the order written, starting again after the
last entry. Run each, and look at how much of its time `weld` spends changing over:

```sh
taktsim run even.yaml --seed 1..20
```

```text
In 8 h, first-line made 404 ± 10 parts, 50.5 ± 1.3 parts per hour. That is the average of 20 runs, 95 % sure to within the ±.
  weld    working 63 % · waiting for parts 3 % · broken down 8 % · changing over 25 %
```

```sh
taktsim run shares.yaml --seed 1..20
```

```text
In 8 h, first-line made 420 ± 10 parts, 52.5 ± 1.2 parts per hour. That is the average of 20 runs, 95 % sure to within the ±.
  weld    working 66 % · waiting for parts 8 % · broken down 8 % · changing over 18 %
```

```sh
taktsim run campaign.yaml --seed 1..20
```

```text
In 8 h, first-line made 436 ± 7 parts, 54.6 ± 0.9 parts per hour. That is the average of 20 runs, 95 % sure to within the ±.
  weld    working 68 % · waiting for parts 22 % · broken down 8 % · changing over <1 %
```

Evenly spaced is the worst here: the variant changes after 6 parts in every 10. Drawn
at random it changes about 4 times in 10, and the campaign only twice in 100. Is the gap
between `even` and `shares` more than noise? Compare the first two runs:

```sh
taktsim what-if <first-id> <second-id> --metric "state_shares(weld)[state=setup]"
```

```text
Lower with the changes: weld changing over, 25 % → 18 %, by 6.9 ± 0.4 percentage points.

2 changes, and a difference may come from any of them: source sequence, only in the base; source variants, only in the other.

The ± is 95 % sure, for this one comparison of two runs.

Each value with its ±, the ids, the pairing and what the verdicts assume: --details
```

Counts in place of an order are refused, since taktsim does not spread them for you:

```sh
taktsim validate even.yaml --set "components.source.sequence={large: 3, small: 7}"   # refused: exit code 1
```

```text
  example: [large, small, small]
```

Why: [Batching and setups](concepts/11-batching-setups.md).

**Look for:** Does the order of the time spent changing over match the changes you
count by hand?

## 6. Scrap and rework

You'll see an inspection that scraps some parts and sends others back, and the good
output a formula predicts.

In a new, empty folder, save this as `inspected.yaml` (or copy
`benchmarks/try-it/scrap-rework/inspected.yaml`): welding, then a 40-second
inspection that scraps 2 % of the parts and sends 5 % back to welding.

```yaml
format: "1.0"
model: {name: line-c, seed: 42}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: source, type: Source}
  - {id: weld, type: Machine, cycle_time: 45s}
  - {id: qc, type: Inspection, inspection_time: 40s, scrap_rate: 2%, rework_rate: 5%, rework_to: weld}
  - {id: sink, type: Sink}
flow:
  - [source, weld, qc, sink]
```

```sh
taktsim run inspected.yaml
```

```text
In 8 h, line-c made 596 parts, 74.5 parts per hour. This is one run: to see how much it varies, run more seeds, such as --seed 1..20.

Scrapped                   qc 12 parts
Inspected                  qc 639 outcomes: passed 93 % · rework 5 % · scrap 2 %
```

Welding could make 640 parts in 8 hours, one every 45 seconds. A reworked part takes a
second weld and a scrapped one wastes its first, so the formula predicts
640 × (1 − 2 % − 5 %) = 595 good parts. A part inspected twice counts twice in
`Inspected`. A scrapped or reworked part also counts against the OEE of each machine
that worked on it since the last inspection. With `--format json`, the same numbers are
the metrics `scrapped(qc)`, `inspected(qc)` and `outcome_shares(qc)`.

A repaired part that always passes its second inspection:

```sh
taktsim run inspected.yaml --set "components.qc.retest={scrap_rate: 0%, rework_rate: 0%}"
```

```text
In 8 h, line-c made 598 parts, 74.8 parts per hour. This is one run: to see how much it varies, run more seeds, such as --seed 1..20.
```

A way back to the sink is refused, since a sink takes no parts back; the error suggests
`weld`:

```sh
taktsim validate inspected.yaml --set "components.qc.rework_to=sink"   # refused: exit code 1
```

```text
  example: weld
```

The line as a diagram, with a dotted arrow for `rework_to` (step 10 says how to view it):

```sh
taktsim render inspected.yaml
```

```text
    c2["qc<br/>Inspection<br/>inspection_time: 40s<br/>scrap_rate: 2%<br/>rework_rate: 5%<br/>rework_to: weld"]
…
    c2 -.->|"rework_to"| c1
```

Often faulty parts go to a repair bench beside the line instead, and then back to the
inspection. Save this as `repair.yaml` (or copy
`benchmarks/try-it/scrap-rework/repair.yaml`): a bench that takes 8 minutes a part, and
premium parts that fail three times as often.

```yaml
format: "1.0"
model: {name: line-with-bench, seed: 42}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: source, type: Source, variants: {basic: 80%, premium: 20%}}
  - {id: weld, type: Machine, cycle_time: 45s}
  - {id: qc, type: Inspection, inspection_time: 40s, scrap_rate: 2%, rework_rate: 5%, rework_rate_by_variant: {premium: 15%}, rework_to: repair}
  - {id: repair, type: Machine, cycle_time: 8min}
  - {id: sink, type: Sink}
flow:
  - [source, weld, qc, sink]
  - [repair, qc]
```

```sh
taktsim run repair.yaml --seed 1..20
```

```text
In 8 h, line-with-bench made 591 ± 3 parts, 73.9 ± 0.4 parts per hour. That is the average of 20 runs, 95 % sure to within the ±.
…
Inspected                  qc 648 outcomes: passed 91 % · rework 7 % · scrap 2 %
…
  weld    working 95 % · stuck: next station full 5 %
  repair  working 69 % · waiting for parts 30 % · stuck: next station full 1 %
  qc      working 90 % · waiting for parts 10 %
```

Welding no longer does the repairs. The bench does, and works 69 % of the 8 hours: about
41 parts of 8 minutes each. The line never waits for the bench. If you make the bench
slower, say 15 minutes, faulty parts pile up in front of it and the line goes on.

Why: [Scrap and rework](concepts/12-scrap-rework.md).

**Look for:** Does the formula hold within a few parts? Can you tell from the result
whether the bench keeps up?

## 7. Summer time and holidays on a shift calendar

You'll see the week of shifts of the tour's step 7 change with summer time and with a
holiday.

Go back to the folder of the tour's step 7 (`benchmarks/try-it/shifts/`). The model's
times are local; `offset_changes` lists the moments the local clock's offset from UTC
changes, such as the start of summer time. Summer time begins on Sunday 29 March, so
the seven days now end at 7:00 summer time on Monday 30 March, and the table gains the
first hour of that shift:

```sh
taktsim run shifts.yaml --set "experiment.offset_changes=['2026-03-29T03:00:00+02:00']"
```

```text
10  early  2026-03-30 (part)                   70
```

A holiday on Wednesday 25 March takes its two shifts out of the table:

```sh
taktsim run shifts.yaml --set "components.two-shift.holidays=['2026-03-25']"
```

```text
3  late   2026-03-24                   61
4  early  2026-03-26                 55.5
```

A warm-up found from the run is refused, since a line that stops every night never
settles; the error suggests a fixed warm-up that fits this run:

```sh
taktsim validate shifts.yaml --set experiment.type=steady_state --set "experiment.warm_up={detect: mser5}"   # refused: exit code 1
```

```text
  example: 3.5d
```

The commands put double quotes around a whole `--set` and single quotes inside it.
This quoting works in Linux and macOS terminals, and should work as written in
PowerShell and in Windows' Command Prompt; if your shell complains, tell us (step 10 of
[the tour](try-it.md)).

Now watch the night in which summer time begins. In `shifts.yaml`, add
`offset_changes: ["2026-03-29T03:00:00+02:00"]` inside the braces of `experiment`, after a comma.
Then open the page at 1:30 that Sunday, 139.5 hours after the start:
`taktsim view shifts.yaml --at 139.5h`.

The clock shows "Sun 29 Mar 2026" and 01:30:00, and beside it the time since the start. Point at
that time to see it as `--at` takes it. The strip below has a date at each midnight. Press Play, and the clock goes from
01:59:59 to 03:00:00. Click `weld`: under "Stops and waits" each time stands below its date. Ctrl+C
in the terminal ends it; then take `offset_changes` out again.

**Look for:** Would you rather read a rate per hour of working time than per hour of
the shift? Can you find a moment of your shift plan, or of the plant's log, on the page?

## 8. Two ways to count a planned stop

You'll see the same cleaning stop counted as a loss and as planned downtime, and what
that does to availability.

A plant counts a planned stop one of two ways. `loss` counts it against availability,
as a breakdown is. `planned_downtime` takes it out of planned time, as a break is. In
the folder of the tour's step 7 (`benchmarks/try-it/shifts/`), beside `shifts.yaml`
(which counts the cleaning as a loss), save this as `shifts-downtime.yaml` (or copy
`benchmarks/try-it/shifts/shifts-downtime.yaml`): the same line, with
`counts_as: planned_downtime`.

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
          - {stop: clean, window: {from: "12:30", to: "14:00"}, duration: {dist: uniform, min: 20min, max: 40min}, chance: 80%, counts_as: planned_downtime}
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

```sh
taktsim run shifts.yaml --seed 1..20
taktsim run shifts-downtime.yaml --seed 1..20
taktsim what-if <first-id> <second-id> --metric "oee(weld)[factor=availability]"
```

```text
Higher with the change: weld availability, 76.3 % → 78.0 %, by 1.6 ± 0.2 percentage points.

The change: two-shift pattern, changed (--details shows how).

The ± is 95 % sure, for this one comparison of two runs.

Each value with its ±, the ids, the pairing and what the verdicts assume: --details
```

The line runs the same in both, with the same stops at the same times; only the
counting differs. As a loss, the cleaning costs `weld` 1.6 points of availability. The
what-if names the calendar's whole `pattern` as its one change, since a list is
compared whole; for the same reason, `--set` can change a stop only by setting the
whole `pattern`.

**Look for:** Does `counts_as` match the two ways your plant counts its planned stops?

## 9. More from a what-if

You'll see a what-if judge every value at once, and what happens when two runs share
no seeds.

Go back to the folder of the tour's step 2 (`benchmarks/try-it/first-line/`). Without
`--metric`, a what-if judges every main value of the two runs:

```sh
taktsim run line.yaml --seed 1..20
taktsim run line.yaml --seed 1..20 --set "components.buffer.capacity=40 parts"
taktsim what-if <first-id> <second-id>
```

```text
Of 23 values: 8 higher with the change, 5 lower, 3 with no significant difference and 7 the same in every pair of runs.
…
No significant difference: line parts inside, 2.2 → 4; the difference lies between -0.2 and +3.6.
…
The same in every pair of runs: cut changing over, weld changing over, cut waiting for parts, cut broken down, weld idle, weld stuck: next station full, weld broken down.

Each ± is 95 % sure on its own. With several values judged at once, each verdict, and each range, is stricter, so that all hold together 95 % sure, for this one comparison of two runs: ask about one with --metric for a sharper verdict.
…
```

Judged at 95 % each, about one value in twenty would look different by chance alone.
So each verdict reads a wider range, for all of them to hold together at 95 %: the
parts inside the line may have gone up by up to 3.6, or down by up to 0.2. The values
that are the same in every pair of runs are not judged: the change does not move them.
`--details` gives each verdict's own level, 99.7222 %, and how many values it judged
at once. Now run the bigger buffer on other seeds, and compare it with the first run;
`<third-id>` is the id this third run prints:

```sh
taktsim run line.yaml --seed 21..40 --set "components.buffer.capacity=40 parts"
taktsim what-if <first-id> <third-id> --metric "throughput(sink)"
```

```text
Higher with the change: sink parts per hour, 54.6 → 56.9, by 2.3 ± 1.1.

The change: buffer capacity, 5 parts → 40 parts.

The ± is 95 % sure, for this one comparison of two runs.
The two have no seed in common, so their runs could not be paired, and each difference is less sure than a paired one: run both with the same --seed list.

Each value with its ±, the ids, the pairing and what the verdicts assume: --details
```

Without shared seeds, the two runs do not meet the same arrivals and breakdowns, and
the difference's range doubles, from ± 0.5 to ± 1.1. To keep the bigger buffer as a
file, this prints the changed model under `model`:

```sh
taktsim validate line.yaml --set "components.buffer.capacity=40 parts" --format json
```

Why: [Common random numbers](concepts/glossary.md#common-random-numbers) in the
glossary.

**Look for:** Was "the difference lies between -0.2 and +3.6" clearer than one number
with a ±, or more confusing?

## 10. Ask a run what happened inside it

You'll see the parts that waited longest, read from the record of everything that
happened in a run, and the line drawn as a diagram.

Every run keeps its trace: each part made, each arrival, each breakdown, in order. Go
back to the folder of the tour's step 2 (`benchmarks/try-it/first-line/`):

```sh
taktsim run line.yaml
taktsim trace query <run-id> --filter "kind == 'item_disposed' and age > 10min" --limit 3
```

`<run-id>` is the id `run` prints on its last line, `Run id: taktsim-core-…`, all of
it. `age` is how long a part had been in the line; times are seconds since the start
of the shift.

```text
#1125 2925.08232538s item_disposed sink, item 37, age 661.920117689s, how delivered
#1152 2968.905340993s item_disposed sink, item 38, age 694.869035378s, how delivered
#1175 3011.028035895s item_disposed sink, item 39, age 694.035445673s, how delivered
3 records matched in records 0 to before 1176 of 11846
next page: --cursor …
```

Add the `--cursor` it prints for the next three. To follow one part, filter on its
number (`--filter "item == 37"`); to see when `weld` broke down,
`--filter "component == 'weld' and state == 'down'"`. Misspell a word in a filter, and
the error points at it, as for a model:

```sh
taktsim trace query <run-id> --filter "knd == 'item_disposed'"   # refused: exit code 1
```

```text
error[trace.filter] --filter: unknown name `knd`; known names: …; did you mean `kind`?
  knd == 'item_disposed'
  ^^^
```

Then draw the line:

```sh
taktsim render line.yaml
```

```text
flowchart LR
    c0(["source<br/>Source<br/>interarrival: {dist: exponential, mean: 50s}"])
```

It prints the flow as a [Mermaid](https://mermaid.js.org) diagram: paste it into
<https://mermaid.live> to see boxes and arrows, with each machine's times in its box.

**Look for:** Do the parts that waited longest pass `weld` just after it broke down?
Can you tell from the diagram alone that it is your line?

## 11. See what is stored, and free the space

You'll see the runs taktsim keeps, how much space they take, and how to remove them.

In a new, empty folder, save the `line.yaml` of the tour's step 2 (or copy
`benchmarks/try-it/store/line.yaml`). Every run goes into `.taktsim/` beside it, which
is why a second `run` is instant. Run twenty seeds with their traces, twenty without,
and list what is stored:

```sh
taktsim run line.yaml --seed 1..20
taktsim run line.yaml --seed 21..40 --no-traces
taktsim store list
```

```text
exp-… · first-line · 20 runs · 0 traces kept · seeds_finished · … KiB · engine …
exp-… · first-line · 20 runs · 20 traces kept · seeds_finished · … KiB · engine …
2 experiments, 0 runs outside experiments; tmp/ holds 0 entries, 0 bytes; the store …
```

Without traces, twenty runs take less than half the space, with the same numbers.
Such a run cannot answer `trace query`; the error gives the command that brings its
trace back, by running it again:

```sh
taktsim run line.yaml --seed 21
taktsim trace query <run-id>   # refused: exit code 1
```

```text
error[trace.not_kept] <run-id>: run taktsim-core-… is in the store without its trace; running its stored model again with `--no-reuse` gives the trace back, once the new run compares equal to the stored one
```

When the traces of a command may take 1 GiB or more, `run` says so after its first run,
before it starts the others.

To free the space, remove the experiment without traces. Run it again first: it answers
at once from the store, and prints its id.

```sh
taktsim run line.yaml --seed 21..40 --no-traces
taktsim store remove <experiment-id>
```

```text
… KiB freed in the store …
```

Single runs, and what an experiment you stopped with Ctrl-C left behind, belong to no
experiment. `--loose` selects them all, and `--dry-run` says what would go before
anything does:

```sh
taktsim run line.yaml --seed 50
taktsim store remove --loose --dry-run
taktsim store remove --loose
```

```text
would remove run taktsim-core-…
would free … KiB in the store …; nothing is removed
```

Removing a single run of an experiment is refused, naming the experiment, so no stored
experiment ever loses a run. Nothing is lost for good: the same command computes the
same runs again.

**Look for:** Is the listing enough to decide what to remove? Did `--loose` name only runs
you can do without?

## 12. A line of 1,000 machines

You'll see how long your computer takes for a line far longer than any real one.

`big.yaml` (98 KB) is too long to show here. Download it into a new, empty folder:
right-click [this link to
`big.yaml`](https://raw.githubusercontent.com/taktsim/taktsim/main/benchmarks/try-it/big-line/big.yaml),
choose the item that asks where to save ("Save Link As…", or "Download Linked File
As…" in Safari), pick the folder, and keep the name `big.yaml`. If it went to your
Downloads folder instead, move it into the folder. Or copy
`benchmarks/try-it/big-line/big.yaml` from a copy of the repository. It is a source,
499 machines each with a buffer before it, and a sink: 1,000 components, running for
50 hours. It plays out over ten million events; `--no-traces` keeps it from writing
half a gigabyte of trace.

```sh
taktsim run big.yaml --no-traces
```

**Look for:** How long did it take? In the machine table, is the busiest machine one of
the slowest on paper (44 s), or one that also breaks down? ([Longer
lines](concepts/09-longer-lines.md) and [Unreliable
machines](concepts/08-unreliable-machines.md).)

## 13. Join parts into a product

You'll see a station that joins a frame and some bolts into a vehicle, and what happens
when the bolts come too slowly.

In a new, empty folder, save this as `frames.yaml` (or copy
`benchmarks/try-it/assembly/frames.yaml`). It names two materials and a product with its
parts list, its `bom` (bill of materials): one frame, and 6 bolts, or 8 for a heavy
vehicle. Each source says which material it brings, and the station `join` which product
it makes.

```yaml
format: "1.0"
model: {name: frame-line, seed: 1}
experiment: {type: terminating, horizon: 8h}
materials:
  - {id: frame, unit: parts}
  - {id: bolt, unit: parts}
products:
  - id: vehicle
    bom:
      - {material: frame, qty: 1 parts}
      - {material: bolt, qty: 6 parts, qty_by_variant: {heavy: 8 parts}}
components:
  - {id: frames, type: Source, material: frame, interarrival: {dist: exponential, mean: 4min}, variants: {light: 70%, heavy: 30%}}
  - {id: bolts, type: Source, material: bolt, interarrival: 30s}
  - {id: join, type: Assembly, produces: vehicle, cycle_time: {dist: lognormal, mean: 3min, sigma: 0.2}}
  - {id: sink, type: Sink}
flow:
  - [frames, join, sink]
  - [bolts, join]
```

```sh
taktsim run frames.yaml --seed 1..20
```

```text
In 8 h, frame-line made 105 ± 4 parts, 13.1 ± 0.4 parts per hour. That is the average of 20 runs, 95 % sure to within the ±.

Consumed                   join 800 parts: bolt 690 · frame 105
…
Parts per hour by variant  heavy 3.8 · light 9.3
…
  join    working 66 % · idle 34 %
```

`join` starts once a frame and all its bolts are there. The vehicle takes over the
frame's variant, since the frame is the first line of the parts list; that is how the
result knows heavy vehicles from light ones. `Consumed` is what `join` used up, by
material. Each number is an average rounded by its own ±, so the parts need not add up to
the sum exactly.

Now let a bolt arrive every 45 seconds instead of every 30:

```sh
taktsim run frames.yaml --seed 1..20 --set components.bolts.interarrival=45s
```

```text
In 8 h, frame-line made 88.1 ± 1.9 parts, 11.0 ± 0.2 parts per hour. That is the average of 20 runs, 95 % sure to within the ±.
…
  frames  stuck: next station full 24 %
…
  join    working 55 % · idle 45 %
```

A vehicle takes 6.6 bolts on average, so 80 bolts an hour are enough for 12 vehicles, and
frames now wait for bolts.

Every material on the parts list has to come from somewhere. If the second source brings
frames too, nothing brings bolts, and taktsim says so before it runs anything:

```sh
taktsim validate frames.yaml --set components.bolts.material=frame   # refused: exit code 1
```

```text
  found: no edge entering `join` that brings `bolt`
```

Why: [When a station needs several parts](concepts/06-starving-blocking.md#when-a-station-needs-several-parts).

**Look for:** Could you write the parts list of something you make? What would be missing?

## 14. Cut a panel into boards

You'll see a saw that cuts panels into boards, and why it has to wait for
a station that is much faster than itself.

In a new, empty folder, save this as `panels.yaml` (or copy
`benchmarks/try-it/split/panels.yaml`). The station `saw` takes a panel and gives eight
boards, seven from one panel in twenty, and two offcuts. The boards go on to be sanded, the
offcuts into a bin.

```yaml
format: "1.0"
model: {name: panel-saw, seed: 1}
experiment: {type: terminating, horizon: 8h}
materials:
  - {id: panel, unit: parts}
  - {id: board, unit: parts}
  - {id: offcut, unit: parts}
components:
  - {id: panels, type: Source, material: panel, interarrival: {dist: exponential, mean: 5min}}
  - id: saw
    type: Split
    takes: panel
    gives:
      - {material: board, qty_mix: [{qty: 8 parts, share: 95%}, {qty: 7 parts, share: 5%}]}
      - {material: offcut, qty: 2 parts}
    cycle_time: {dist: lognormal, mean: 3min, sigma: 0.2}
  - {id: sand, type: Machine, cycle_time: 25s}
  - {id: boards, type: Sink}
  - {id: bin, type: Sink}
flow:
  - [panels, saw]
  - {from: saw, when: "material == 'offcut'", to: bin}
  - {from: saw, to: sand}
  - [sand, boards]
```

```sh
taktsim run panels.yaml --seed 1..20
```

```text
In 8 h, panel-saw made 502 ± 15 parts, 62.8 ± 1.8 parts per hour at boards; 127 ± 4 parts, 15.9 ± 0.5 parts per hour at bin. That is the average of 20 runs, 95 % sure to within the ±.

Taken apart                          saw 63 parts into board 500 · offcut 127
…
  saw     working 40 % · idle 22 % · stuck: next station full 38 %
  sand    working 44 % · waiting for parts 56 %
```

Sanding takes 25 seconds and sawing 3 minutes, but every panel brings eight boards to
sand. A cut panel occupies the saw until its last board has been taken, so the saw is
`stuck` for more than a third of the time.

Now sand a board in 15 seconds:

```sh
taktsim run panels.yaml --seed 1..20 --set components.sand.cycle_time=15s
```

```text
In 8 h, panel-saw made 560 ± 20 parts, 70 ± 2 parts per hour at boards; 141 ± 5 parts, 17.6 ± 0.6 parts per hour at bin. That is the average of 20 runs, 95 % sure to within the ±.

Taken apart                          saw 71 parts into board 560 · offcut 141
…
  saw     working 45 % · idle 30 % · stuck: next station full 26 %
  sand    working 29 % · waiting for parts 71 %
```

Every edge into a station that cuts has to bring what it `takes`. If the source brings boards
instead of panels, taktsim says so before it runs anything:

```sh
taktsim validate panels.yaml --set components.panels.material=board   # refused: exit code 1
```

```text
  found: an edge from `panels` that brings `board` to `saw`
```

Pieces can also be grouped into a load, such as 480 bricks on a kiln car, and taken apart
again. Why, and how: [When one part becomes
many](concepts/06-starving-blocking.md#when-one-part-becomes-many).

**Look for:** Would you have expected the saw to wait? Is there a cut like this in a line you
know, and can you say how many pieces it gives?

## 15. A week of orders

You'll see which of this week's orders finish late, and whether a second welder would help.

In a new, empty folder, save the orders as `week.csv` (or copy
`benchmarks/try-it/orders/week.csv`). A release date is the day an order may start, a
due date the day by whose end it has to be finished; both can also have a time, as in
`2026-03-02T14:00`.

```csv
id,variant,quantity,release,due,priority
W10-01,small,200,2026-03-02,2026-03-02,
W10-02,large,160,2026-03-02,2026-03-02,1
W10-03,small,140,2026-03-02,2026-03-03,
W10-04,small,170,2026-03-03,2026-03-03,
W10-05,large,150,2026-03-03,2026-03-04,
W10-06,small,220,2026-03-03,2026-03-04,
W10-07,large,170,2026-03-04,2026-03-05,
W10-08,small,160,2026-03-04,2026-03-05,
W10-09,small,130,2026-03-05,2026-03-06,
W10-10,large,110,2026-03-05,2026-03-06,
```

Save the line beside it as `line.yaml` (or copy `benchmarks/try-it/orders/line.yaml`). It
works one shift a day. The source has no arrival times: `releases: orders` makes it give
out the parts of the list, order by order.

```yaml
format: "1.0"
model: {name: order-line, seed: 1}
experiment: {type: terminating, start: "2026-03-02T06:00:00+01:00", horizon: 5d}
orders: {from: week.csv}
components:
  - id: early
    type: ShiftCalendar
    pattern: [{shift: early, days: [mon, tue, wed, thu, fri], from: "06:00", to: "14:00"}]
  - {id: source, type: Source, releases: orders}
  - {id: cut, type: Machine, cycle_time: 40s}
  - {id: buffer, type: Buffer, capacity: 20 parts}
  - id: weld
    type: Machine
    cycle_time: {dist: normal, mean: 60s, sd: 6s}
    cycle_time_by_variant: {large: {dist: normal, mean: 90s, sd: 9s}}
    setup: {per_variant: 15min}
    mtbf: {dist: exponential, mean: 4h}
    mttr: {dist: exponential, mean: 30min}
  - {id: sink, type: Sink}
flow:
  - [source, cut, buffer, weld, sink]
shifts:
  - {calendar: early, applies_to: [cut, weld], work: pause, repairs: pause, failures: pause}
```

```sh
taktsim run line.yaml --seed 1..20
```

```text
In 120 h, order-line made 1597 ± 19 parts, 13.31 ± 0.16 parts per hour. That is the average of 20 runs, 95 % sure to within the ±.

Orders on time                78 ± 10 % of the 10 due
Order from release to finish  average 31 h 40 min
Last order finished           after 101 h 40 min, in the 17 runs that finished every order

Late order  late in        then late by
W10-02      14 of 20 runs  6 h 56 min
W10-08      11 of 20 runs  7 h 40 min
W10-06      8 of 20 runs   7 h 40 min
…
W10-05      1 of 20 runs   6 h 6 min
W10-09      1 of 20 runs   6 h so far, not finished
…
```

The twenty runs are the same week with twenty different sets of breakdowns. `W10-02` is late
in most of them, so its date is too early for this line. `W10-05` is late in only one: that
is bad luck. Now the same week with a second welder beside the first:

```sh
taktsim run line.yaml --seed 1..20 --set "components.weld.capacity=2 parts"
taktsim what-if <first-id> <second-id> --metric "order_on_time()"
```

```text
Higher with the change: orders on time, 78 % → 100 %, by 22 ± 10 percentage points.
…
```

Or no second welder, and only the urgent order first. `W10-02` has priority 1 in the list,
which changes nothing until you say that the source goes by it:

```sh
taktsim run line.yaml --seed 1..20 --set "components.source.release_rule=priority"
```

```text
Orders on time                82 ± 9 % of the 10 due
…
Late order  late in        then late by
W10-01      14 of 20 runs  6 h 56 min
…
```

`W10-02` starts first on Monday and is on time in every run; now `W10-01` waits and is late
instead. A priority moves the wait to another order, a second welder takes it away. An order
that has started is finished first, however urgent the next one is. If a station scraps
parts, the run also says how many orders were on time and in full.

To ask about one order, name it: `--metric "order_lateness()[order=W10-02]"`. A run with
`--details` lists every order. Step 29 checks such times against a plant's own list.

Then watch the week: `taktsim view line.yaml`. Click `weld`: under "Cycle time" the panel names
the time of a `large` part as well.

Click the empty floor to see the whole line again, and look at "Orders at the end of the run". In
this one run, with seed 1, 9 of 10 orders are on time. `W10-02` is late, by 6 h 58 min. Click it:
the clock goes to Tuesday 3 March, 06:58:17, when its last part left the line. Under "On time" are
the other nine, each with its own click. The list is about the whole week, whatever moment you
are watching, and a page written with `--save` has it too.

**Look for:** Could you plan with this list of late orders, and what is missing in it that
you would want to know on a Monday morning?

## 16. A line where all stations move together

You'll see which station stops a car line most, and how far a shorter takt helps.

On the final line of a car plant all cars move one station on at the same moment, once per
takt: here every 60 seconds. If one station breaks down, or its work takes longer than the
takt, the whole line waits. In a new, empty folder, save this as `line.yaml` (or copy
`benchmarks/try-it/paced-line/line.yaml`):

```yaml
format: "1.0"
model: {name: final-assembly, seed: 1}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: bodies, type: Source}
  - {id: trim, type: Machine, cycle_time: 52s}
  - {id: wiring, type: Machine, cycle_time: {dist: triangular, min: 42s, mode: 50s, max: 64s}}
  - {id: cockpit, type: Machine, cycle_time: 55s, mtbf: {dist: exponential, mean: 6h}, mttr: {dist: exponential, mean: 5min}}
  - {id: marriage, type: Machine, cycle_time: 53s, mtbf: {dist: exponential, mean: 3h}, mttr: {dist: exponential, mean: 6min}}
  - {id: glass, type: Machine, cycle_time: 48s, mtbf: {dist: exponential, mean: 8h}, mttr: {dist: exponential, mean: 4min}}
  - {id: seats, type: Machine, cycle_time: 50s}
  - {id: doors, type: Machine, cycle_time: {dist: triangular, min: 40s, mode: 48s, max: 70s}}
  - {id: fluids, type: Machine, cycle_time: 54s, mtbf: {dist: exponential, mean: 5h}, mttr: {dist: exponential, mean: 3min}}
  - {id: final, type: Line, stations: [trim, wiring, cockpit, marriage, glass, seats, doors, fluids], takt: 60s}
  - {id: finished, type: Sink}
flow:
  - [bodies, trim, wiring, cockpit, marriage, glass, seats, doors, fluids, finished]
```

Each station has its real work time, which is shorter than the takt. The entry of
`type: Line` names the stations in the order of the flow, and their takt.

```sh
taktsim run line.yaml --seed 1..20
```

```text
In 8 h, final-assembly made 433 ± 9 parts, 54.2 ± 1.1 parts per hour. That is the average of 20 runs, 95 % sure to within the ±.
…
Line stopped               final 8 % of planned time: marriage 4 % · cockpit 1 % · glass 1 % · fluids <1 % · doors <1 % · wiring <1 %

Where the time went
  trim      working 80 % · waiting for the line to move 20 %
…
  final     running 92 % · waiting for a late station <1 % · broken down 7 %
…
```

One car a minute would be 60 an hour. The line makes 54, mostly because a breakdown at any
station stops all eight; `marriage`, where the body meets the drive train, stops it most.
Would a takt of 55 seconds make more cars? And one of 52?

```sh
taktsim run line.yaml --seed 1..20 --set "components.final.takt=55s"
taktsim what-if <first-id> <second-id> --metric "throughput(finished)"
taktsim run line.yaml --seed 1..20 --set "components.final.takt=52s"
taktsim what-if <second-id> <third-id> --metric "throughput(finished)"
```

```text
Higher with the change: finished parts per hour, 54.2 → 57.4, by 3.20 ± 0.08.
…
Line stopped               final 16 % of planned time: cockpit 6 % · marriage 5 % · doors 5 % · fluids 4 % · wiring 3 % · glass 1 %
…
Higher with the change: finished parts per hour, 57.36 → 57.41, by 0.05 ± 0.03.
…
```

At 55 seconds the line makes three cars an hour more. A takt of 52 seconds adds almost
nothing to that: `cockpit` needs 55 seconds for its work, so the line waits for it at every car. To go
faster, some of its work has to move to a station with time to spare, such as `glass`.

Two stations can hold the line at the same time, and that time counts for both, so the
stations can add up to more than the line's own share.

**Look for:** Does the list of stations that stopped the line tell you what you would work on
first, and does your line behave like this one when a station is late?

## 17. A line that changes over as one

You'll see what a changeover of a whole line costs, and compare larger lots with a quicker
changeover.

A line that solders circuit boards makes 60 control boards, then 40 sensor boards, and so
on. Before the other board can start, the line runs empty, and then the printer, the placer
and the oven are all changed over, which takes 15 minutes. In a new, empty folder, save this
as `line.yaml` (or copy `benchmarks/try-it/joint-changeover/line.yaml`):

```yaml
format: "1.0"
model: {name: board-line, seed: 1}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: panels, type: Source, sequence: [{variant: control, count: 60 parts}, {variant: sensor, count: 40 parts}]}
  - {id: printer, type: Machine, cycle_time: 24s}
  - {id: gap, type: Buffer, capacity: 4 parts}
  - {id: placer, type: Machine, cycle_time: 32s, mtbf: {dist: exponential, mean: 2h}, mttr: {dist: exponential, mean: 5min}}
  - {id: conveyor, type: Buffer, capacity: 6 parts}
  - {id: oven, type: Machine, cycle_time: 5min, capacity: 12 parts}
  - {id: smt, type: Line, stations: [printer, gap, placer, conveyor, oven], setup: {per_variant: 15min}}
  - {id: finished, type: Sink}
flow:
  - [panels, printer, gap, placer, conveyor, oven, finished]
```

The entry of `type: Line` names the stations, and here the buffers between them, in the
order of the flow. It has a `setup`, so the stations have none of their own.

```sh
taktsim run line.yaml --seed 1..20
```

```text
In 8 h, board-line made 495 ± 5 parts, 61.8 ± 0.7 parts per hour. That is the average of 20 runs, 95 % sure to within the ±.
…
Where the time went
  printer  working 42 % · stuck: next station full 28 % · changing over 30 %
…
  smt      running 69 % · changing over 31 %
…
```

The time the printer is "stuck" is not only for want of room: it also holds the first board
of the other kind while the line runs empty.

The line spends almost a third of its time on changeovers, and more is lost while it runs
empty before each one. Would lots of twice the size help more, or a changeover of 7
minutes? For the lots, copy `benchmarks/try-it/joint-changeover/big-lots.yaml`: the same
line, with 120 and 80 boards in place of 60 and 40.

```sh
taktsim run big-lots.yaml --seed 1..20
taktsim run line.yaml --seed 1..20 --set "components.smt.setup.per_variant=7min"
```

```text
In 8 h, board-line made 629 ± 10 parts, 78.6 ± 1.2 parts per hour. That is the average of 20 runs, 95 % sure to within the ±.
…
In 8 h, board-line made 591 ± 7 parts, 73.9 ± 0.9 parts per hour. That is the average of 20 runs, 95 % sure to within the ±.
…
```

Here doubling the lots gives more than halving the changeover time, because the line then also
runs empty half as often. But the other board then waits twice as long for its turn.

**Look for:** Does your line run empty before a changeover, as this one does, or do its first
stations change over while the last ones still work?

## 18. Machines that look like yours

You'll see a line in the browser whose machines and products look like what they are, and
give a machine of your own a shape. The file format for this is a trial: a later version
of taktsim may change it.

A line makes toasters through two shifts of a day. Housings are pressed, washed, coated in
black, white or red, and cured; heating elements are wound beside them. People build the
chassis, wire it and put it into its housing. Every toaster then passes a high-voltage check
and a run with bread; a few that fail are scrapped, the others go to a repair bench. Two
fitters look after all of it: they repair the machines, clean the booth between two colours and
mend the toasters at the bench. The line is invented: its steps follow how toasters are commonly
made, but its times are plausible estimates, not measurements.

To see it first without installing anything, [play one run of it in your browser](https://taktsim.github.io/taktsim/play/toaster-line.html).
That page plays a recording; to change the line, you need its files and taktsim.

Its two files are too long to show here. Download both into a new,
empty folder, as in step 12, and keep their names:
[`toaster-line.yaml`](https://raw.githubusercontent.com/taktsim/taktsim/main/benchmarks/try-it/toasters/toaster-line.yaml),
the model, and
[`toaster-line.shapes.yaml`](https://raw.githubusercontent.com/taktsim/taktsim/main/benchmarks/try-it/toasters/toaster-line.shapes.yaml),
what its machines and products look like. Or copy
`benchmarks/try-it/toasters/toaster-line.yaml` and
`benchmarks/try-it/toasters/toaster-line.shapes.yaml` from a copy of the repository.

taktsim finds the shapes by the name of the file, beside the model. No run reads them, so
they never change a result. Check them:

```sh
taktsim shapes toaster-line.yaml
```

```text
toaster-line.shapes.yaml: valid; a trial format, which any version may change
stations with a shape: press, wash (washer), booth, cure (oven), wind (winder), build (workbench), wire (crimper), assemble (bench), hipot (hipot-tester), heat_run (toast-test), repair (workbench), pack (packer)
units with a shape: board, carriage, carton, cord, element, frame, housing, insert, trim, boxed_toaster, chassis, toaster, wired_chassis
```

Then run `taktsim view toaster-line.yaml`, which opens the line in your browser. Choose 10
as the speed and zoom in on a machine. Each part moves at its own time in the cycle: the
press waits, strikes and lifts, the robot takes a screw and drives it in, and the toast
jumps out of the toaster. The plate in front of the machine shows its state, as the
light on the usual symbols does. Leave the page open and change a number in the file of
shapes, such as the `width` of the press's `bed`. The page follows when you save. If the
file has a mistake, the page names the line, and keeps the last shapes that loaded.

To see a fitter at work, open the page a little over two hours into the day, with
`taktsim view toaster-line.yaml --at 135min`. Zoom in on the winder, `wind`, choose the speed 10×
and press play. The winder stops almost at once. It waits for people until a small figure has walked up to
it, and goes on once it is repaired. Steps 20 and 21 are about such people. Would one fitter do,
or does the line need three?

```sh
taktsim sweep toaster-line.yaml --vary components.fitters.people=1..3 --seed 1..20
```

```text
Fitters people at 3 settings, 20 runs each.

  fitters people  dock parts per hour  dock time from start to finish
  1               94 ± 8               1 h 42 min ± 6 min 40 s
  2               127 ± 5              1 h 14 min 20 s ± 2 min 10 s
  3               131 ± 5              1 h 12 min 10 s ± 2 min
```

The second fitter brings a third more toasters, the third hardly any.

For a line of your own, let an AI agent write the file. Describe each machine as you would
to a new colleague, and say what happens in a cycle, for example:

> Read `taktsim schema shapes`. Then write `line.shapes.yaml` for my `line.yaml`. The saw
> is a long table with a glass hood. The blade comes up from below, cuts from left to
> right, and goes down again. The oven is a tunnel, open at both ends, with a chimney. Each
> has a signal lamp. Check the file with `taktsim shapes line.yaml`.

**Look for:** Do you recognise each machine without its name, and do you see what it does?
Does a colleague recognise the machine that the agent drew for you?

## 19. Several kinds of stop

You'll see what each kind of stop costs a press, and find in the plant's list of stops which
one the model has wrong.

A machine rarely stops for one reason. This press jams, needs a new tool after 400 parts, and
now and then the compressed air fails. In a new, empty folder, save this as `line.yaml` (or
copy `benchmarks/try-it/stops/line.yaml`):

```yaml
format: "1.0"
model: {name: press-stops, seed: 1}
experiment: {type: terminating, start: "2026-03-02T06:00:00Z", horizon: 8h}
components:
  - {id: coil, type: Source}
  - id: press
    type: Machine
    cycle_time: 20s
    stops:
      - {stop: jam, every: {running_time: {dist: exponential, mean: 25min}}, duration: {dist: lognormal, mean: 2min, sigma: 0.6}}
      - {stop: tool-change, every: {cycles: 400}, duration: 12min, planned: true}
      - {stop: compressed-air, every: {calendar_time: {dist: exponential, mean: 12h}}, duration: {dist: lognormal, mean: 15min, sigma: 0.5}}
  - {id: boxes, type: Buffer, capacity: 30 parts}
  - {id: pack, type: Machine, cycle_time: 18s}
  - {id: sink, type: Sink}
flow:
  - [coil, press, boxes, pack, sink]
```

Each entry of `stops` is one kind, with a name. `every` says what counts towards the next stop
of that kind: `running_time` only passes while the press works, `cycles` counts its cycles, and
`calendar_time` always passes. `duration` is how long the stop takes. The new tool is
`planned`, the other two are breakdowns.

```sh
taktsim run line.yaml --seed 1..100
```

```text
Stopped                    press 16 % of planned time: jam 7 % (16.4 stops, average 2 min) · tool-change 7 % (2.80 stops, average 12 min) · compressed-air 2 % (0.7 stops, average 16 min 40 s)
```

The plant keeps a list of its stops: when each one began, why, and how many seconds it took.
The list of two weeks, invented here, has 342 stops, too many to show. Download
[`stops.csv`](https://raw.githubusercontent.com/taktsim/taktsim/main/benchmarks/try-it/stops/stops.csv)
into the folder and keep its name, or copy `benchmarks/try-it/stops/stops.csv` from a copy of the
repository. These are its first lines, and `…` stands for the others:

```csv
timestamp,entity,signal,value,unit
2026-03-02T06:10:21,Press 3,jam,145,s
2026-03-02T06:56:33,Press 3,jam,72,s
2026-03-02T07:15:39,Press 3,double sheet,161,s
…
```

The plant has words of its own for the reasons, and two for a jam. Save this as
`stops.checks.yaml` (or copy `benchmarks/try-it/stops/stops.checks.yaml`), which says what each
word means in the model:

```yaml
format: taktsim-checks/1
observations: {naive_offset: "Z"}
periods: {every: 24h, count: 12, except: [5, 6]}
checks:
  - metric: stops(press)[stop=jam]
    data: {entity: Press 3, signal: [jam, double sheet], kind: events}
    threshold: {relative: 25%}
  - metric: stop_length(press)[stop=jam]
    data: {entity: Press 3, signal: [jam, double sheet], kind: events}
    threshold: {relative: 25%}
  - metric: stops(press)[stop=tool-change]
    data: {entity: Press 3, signal: new tool, kind: events}
    threshold: {absolute: 1 stop}
  - metric: stop_length(press)[stop=tool-change]
    data: {entity: Press 3, signal: new tool, kind: events}
    threshold: {relative: 25%}
```

```sh
taktsim compare <experiment-id> stops.csv --checks stops.checks.yaml   # fails: exit code 5
```

```text
The model does not match the data on 1 of 4 values.

Doesn't match
  press   stops: jam                              model 16 stops     measured 32 stops

Matches
  press   average length of a stop: jam           model 2 min        measured 2 min 10 s
  press   stops: tool-change                      model 2.80 stops   measured 2 stops
  press   average length of a stop: tool-change   model 12 min       measured 11 min 50 s

6 of 342 rows of the data were not used.
```

The press jams twice as often as the model says, for as long each time. The rows that were not
used are the failures of the compressed air, which nothing here checks. Try a jam every 12
minutes of work instead of 25:

```sh
taktsim run line.yaml --seed 1..100 --set components.press.stops.jam.every.running_time.mean=12min
taktsim compare <experiment-id> stops.csv --checks stops.checks.yaml
```

```text
The model matches the data on all 4 values.
```

Now run `taktsim view line.yaml` and click the press. The panel says which stop holds it up and
for how long. A jam is red with a cross; the new tool is dark with two bars. Hold Shift and
press → to go to the next stop.

Further down, under "Results at the end of the run", is what the stops cost in the whole run: 21 of
them, 14 % of planned time. The compressed air never failed in this one run, so its average length
has no value, and the page says that it never came. Click the empty floor to see the OEE of each
station, and how long a part takes from start to finish.

**Look for:** Does your plant write down why a machine stops? Could you say for each of its
words whether it is a kind of stop here, and what counts towards it?

## 20. Who comes when a machine stops

You'll see machines wait for the one person who can help them, and what a second person
would bring.

Two presses jam now and then, and one fitter clears both. In a new, empty folder, save this as
`line.yaml` (or copy `benchmarks/try-it/people/line.yaml`):

```yaml
format: "1.0"
model: {name: two-presses, seed: 1}
experiment: {type: terminating, start: "2026-03-02T06:00:00Z", horizon: 8h}
components:
  - {id: fitters, type: Operator, people: 1, walking_time: 1min}
  - {id: coil-a, type: Source}
  - {id: coil-b, type: Source}
  - id: press-a
    type: Machine
    cycle_time: 30s
    stops:
      - {stop: jam, every: {running_time: {dist: exponential, mean: 15min}}, duration: {dist: lognormal, mean: 4min, sigma: 0.6}, by: fitters}
  - id: press-b
    type: Machine
    cycle_time: 30s
    stops:
      - {stop: jam, every: {running_time: {dist: exponential, mean: 15min}}, duration: {dist: lognormal, mean: 4min, sigma: 0.6}, by: fitters}
  - {id: boxes, type: Sink}
flow:
  - [coil-a, press-a, boxes]
  - [coil-b, press-b, boxes]
```

`fitters` is a group of `people` who can stand in for each other, here just one. `by` says who
clears a jam. A group can also change a machine over (`by` in `setup`) or repair it
(`repair_by` beside `mttr`). The `duration` begins when the fitter is there. If your plant's
repair times start when the machine stops, they already hold the way and the wait: take those out
before you write them here, or the model counts them twice.

```sh
taktsim run line.yaml --seed 1..100
```

```text
In 8 h, two-presses made 1381 ± 15 parts, 172.7 ± 1.9 parts per hour. That is the average of 100 runs, 95 % sure to within the ±.

Where the time went
  fitters  working 38 % · walking 9 % · free 53 %
  press-a  working 72 % · waiting for people 9 % · broken down 19 %
  press-b  working 72 % · waiting for people 9 % · broken down 19 %
```

The fitter is free more than half of the time, and each press still waits for them 9 % of the
shift: half of that is the way, the other half is the time they are busy at the other press.
Now with two fitters:

```sh
taktsim run line.yaml --seed 1..100 --set components.fitters.people=2
taktsim what-if <first-id> <second-id>
```

```text
Higher with the change: boxes parts per hour, 172.7 → 180.5, by 7.8 ± 0.6.
Lower with the change: press-a waiting for people, 9 % → 5 %, by 4.3 ± 0.5 percentage points.
```

What is left of the wait is the way there, which a second person does not shorten.

The presses have a state of their own for this wait, `unattended`. If you compare with your
plant's records (`observe`, `compare`) and these have one code for the whole stop, from when the
machine stops until it runs again, give that code both states: `states: {"5": [down, unattended]}`.

Then watch the shift: `taktsim view line.yaml`. A small figure walks to the press that
jammed. Click the other press while it waits: the panel says what for, and what the fitter
is doing.

**Look for:** Who comes when one of your machines stops, and what else are they doing at that
moment? Could you say it for each kind of stop with `people`, `walking_time` and `by`?

## 21. One person for several machines

You'll see how many machines one person can keep running, and what a second person would bring.

Three lathes cut on their own, but somebody has to put each part in and take it out. The same
person deburrs the parts by hand. In a new, empty folder, save this as `line.yaml` (or copy
`benchmarks/try-it/hands/line.yaml`):

```yaml
format: "1.0"
model: {name: turning-shop, seed: 1}
experiment: {type: terminating, start: "2026-03-02T06:00:00Z", horizon: 8h}
components:
  - {id: workers, type: Operator, people: 1, walking_time: 10s}
  - {id: blanks, type: Source}
  - {id: lathe-a, type: Machine, cycle_time: 4min, load: {time: 40s, by: workers}, unload: {time: 20s, by: workers}}
  - {id: lathe-b, type: Machine, cycle_time: 4min, load: {time: 40s, by: workers}, unload: {time: 20s, by: workers}}
  - {id: lathe-c, type: Machine, cycle_time: 4min, load: {time: 40s, by: workers}, unload: {time: 20s, by: workers}}
  - {id: tray, type: Buffer, capacity: 12 parts}
  - {id: deburr, type: Machine, cycle_time: {dist: triangular, min: 30s, mode: 40s, max: 65s}, cycle_by: workers}
  - {id: boxes, type: Sink}
flow:
  - {from: blanks, to: [lathe-a, lathe-b, lathe-c]}
  - [lathe-a, tray]
  - [lathe-b, tray]
  - [lathe-c, tray]
  - [tray, deburr, boxes]
```

`load` and `unload` come on top of `cycle_time`: 40 s with somebody there, 4 min in which the
lathe runs alone, 20 s with somebody there again. `cycle_by` says who does a whole cycle by
hand. At an Inspection it is `inspect_by`. If loading takes two people, write
`by: {people: 2, of: workers}`.

```sh
taktsim run line.yaml --seed 1..100
```

```text
In 8 h, turning-shop made 227.33 ± 0.18 parts, 28.42 ± 0.02 parts per hour. That is the average of 100 runs, 95 % sure to within the ±.

Where the time went
  workers  working 83 % · walking 16 % · free <1 %
  lathe-a  working 80 % · waiting for people 20 %
  lathe-b  working 80 % · waiting for people 20 %
  lathe-c  working 79 % · waiting for people 21 %
  deburr   working 36 % · waiting for parts 25 % · waiting for people 40 %
```

The person never rests, and still each lathe stands with a part in it a fifth of the shift.
Here the person is the bottleneck, not a machine. Now with two:

```sh
taktsim run line.yaml --seed 1..100 --set components.workers.people=2
taktsim what-if <first-id> <second-id>
```

```text
The change: workers people, 1 → 2.

Higher with the change: boxes parts per hour, 28.4 → 34.5, by 6.08 ± 0.02.
Lower with the change: lathe-a waiting for people, 19.86 % → 3.23 %, by 16.63 ± 0.06 percentage points.
```

A fifth more parts, from the same three lathes. But now each is free 43 % of the time on
average: a fourth lathe would find somebody to load it. In real life you'd try that next.

Then watch the shift: `taktsim view line.yaml`. Click a lathe: the panel says who is there and
whether they load or unload it.

**Look for:** Which of your machines run alone, and for how long? Who loads them, and what
else do they do in the meantime?

## 22. How many pallets?

You'll see how many pallets a line needs, tried at seven numbers with one command.

A part is put on a pallet at the first station and stays on it through both presses. The last
station takes it off, and the empty pallet needs a minute to get back. One gripper serves the
first and the last station. In a new, empty folder, save this as `line.yaml` (or copy
`benchmarks/try-it/equipment/line.yaml`):

```yaml
format: "1.0"
model: {name: round-trip, seed: 1}
experiment: {type: terminating, horizon: 24h}
components:
  - {id: pallets, type: Equipment, count: 4, return_time: 60s}
  - {id: gripper, type: Equipment, count: 1}
  - {id: blanks, type: Source}
  - {id: load, type: Machine, cycle_time: 20s, attaches: pallets, uses: gripper}
  - {id: press-a, type: Machine, cycle_time: {dist: lognormal, mean: 55s, sigma: 0.3}}
  - {id: between, type: Buffer, capacity: 2 parts}
  - {id: press-b, type: Machine, cycle_time: {dist: lognormal, mean: 55s, sigma: 0.3}}
  - {id: unload, type: Machine, cycle_time: 20s, releases: pallets, uses: gripper}
  - {id: done, type: Sink}
flow:
  - [blanks, load, press-a, between, press-b, unload, done]
```

`attaches` gives the part a pallet, `releases` gives it back, and `return_time` is its way home.
A station that `uses` the gripper has it for its cycle. Without a free one, the station waits.

```sh
taktsim sweep line.yaml --vary components.pallets.count=2..8 --seed 1..20
```

```text
Pallets count at 7 settings, 20 runs each.

  pallets count  done parts per hour  done time from start to finish
  2              32.95 ± 0.06         4 min 2.9 s ± 0.6 s
  3              47.10 ± 0.12         3 min 35.4 s ± 0.6 s
  4              57.43 ± 0.17         3 min 32.4 s ± 0.7 s
  5              61.55 ± 0.17         3 min 49.5 s ± 1.1 s
  6              62.8 ± 0.2           4 min 8.7 s ± 1.6 s
  7              62.8 ± 0.2           4 min 13.6 s ± 1.8 s
  8              62.8 ± 0.2           4 min 13.8 s ± 1.9 s

Done parts per hour is highest at 7; at 6 and 8 it is not significantly lower, at the others it is lower.
Done time from start to finish is lowest at 4, and at every other setting it is higher.
```

Each line is an experiment of its own, 20 runs with that many pallets, kept like any other. Up
to five pallets, each one brings more parts. The sixth adds 2 %, and from there on nothing shows:
parts only wait longer. `sweep` compares every two of the settings and is stricter the more there
are, so you may pick the best one after looking.

Then watch it: `taktsim view line.yaml`. Free pallets lie at the first station. Click one: the
panel says where each of them is and who waits.

With some lines and too few pallets, everything waits for everything in the end. taktsim then
stops the run and says who has the pallets and who waits for them, instead of giving you an
average.

**Look for:** What goes round in your plant: pallets, racks, trolleys, fixtures? Does anyone know
how many there are, and whether one more or one fewer would show?

## 23. What to change first

You'll have taktsim try a small improvement of each thing in the line and say which one brings most.

Stay in the folder of step 22 (or go to a copy of `benchmarks/try-it/equipment/`). Before you read
on, look at the line again: two presses that take 55 seconds a part, two short jobs of 20 seconds,
four pallets, one gripper. What would you improve first?

```sh
taktsim run line.yaml --seed 1..20
taktsim explain <experiment-id>
```

```text
What to change first, for more done parts per hour: 8 changes tried, 20 runs each.

     today                             57.43 ± 0.17
  1  pallets: pieces 4 → 5             +4.12 ± 0.11
  2  press-a: cycle time 10 % shorter  +1.94 ± 0.05
  3  press-b: cycle time 10 % shorter  +1.86 ± 0.06
  4  gripper: pieces 1 → 2             +0.90 ± 0.04
  5  pallets: way back 1 min → 54 s    +0.63 ± 0.04
  and 3 others that gain less: --details

This brings most of what was tried: pallets: pieces 4 → 5.

What the run shows of pallets:
  Pallets in use              73.62 ± 0.08 %
  Load waiting for equipment  44.9 ± 0.3 %

Each change is one small step: a tenth less time or scrap, or a tenth more people, pieces or places, by one at least. What it costs is not counted.
The answer and the gains hold together 95 % sure. Each ± is 95 % sure on its own.
```

Each line is an experiment of its own, kept like any other: the model with that one change, in the
same 20 shifts. A step is a tenth less time or scrap, or a tenth more pieces, people or places,
and at least one more. Your file stays as it is. What a change costs, only you know: one pallet
may be cheaper than a press that is a tenth faster, or not.

Reading the times of the run would have led you astray: the presses work most of the time, so
they look like what holds the line back.

To see it on the line, add `--view`: the pallets carry a 1, the presses a 2 and a 3, and a click on
one shows what was tried there and what the runs show of it. Ctrl+C ends the page.

If the best ones are too close to tell apart, `explain` says so. More runs then tell more. For
something else than parts per hour, name it:

```sh
taktsim explain <experiment-id> --metric "lead_time(done)"
```

**Look for:** Was it what you had in mind? Try it with the model of your own line, if you have one: does the answer
match what the people at the line would say?

## 24. Take a run with you

You'll have the running line in one file that opens on your phone, or for a colleague who doesn't
have taktsim.

Stay in the folder of step 23 (or go to a copy of `benchmarks/try-it/equipment/`), and run:

```sh
taktsim view line.yaml --at 2h --save line.html
```

```text
The run of line.yaml is saved as a web page: line.html
It opens in any browser, also without taktsim. It holds the whole model and this run, for everybody who gets the file.
```

Open `line.html` in your browser: the line stands as it was after two hours, and Space plays on. Then
send the file to your phone and open it there. If the phone shows only a preview in which nothing
moves, open the file with the browser. You can zoom with two fingers, tap a station, and tap the
strip below to go to another moment.

The page doesn't follow the file. After a change, save it again under another name: taktsim
replaces no file.

**Look for:** Does it open on your phone, and is the line large enough there? Who would you send such a
page to, and would you mind that the whole model is in it?

## 25. A Friday that ends at noon

You'll see what a week brings in which some days are different: a shift that ends early, one that
doesn't take place, and a person who is missing.

The two presses of step 20 work in two shifts now, with two fitters. In this week one fitter is
missing on Wednesday morning, and on Friday the plant closes at twelve. In a new, empty folder, save
this as `line.yaml` (or copy `benchmarks/try-it/exceptions/line.yaml`):

```yaml
format: "1.0"
model: {name: two-presses-week, seed: 1}
experiment: {type: terminating, start: "2026-03-02T06:00:00+01:00", horizon: 5d}
components:
  - id: two-shift
    type: ShiftCalendar
    pattern:
      - {shift: early, days: [mon, tue, wed, thu, fri], from: "06:00", to: "14:00", breaks: [{from: "09:00", to: "09:30"}]}
      - {shift: late, days: [mon, tue, wed, thu, fri], from: "14:00", to: "22:00", breaks: [{from: "18:00", to: "18:30"}]}
  - {id: fitters, type: Operator, people: 2, walking_time: 1min}
  - {id: coil-a, type: Source}
  - {id: coil-b, type: Source}
  - id: press-a
    type: Machine
    cycle_time: 30s
    stops:
      - {stop: jam, every: {running_time: {dist: exponential, mean: 15min}}, duration: {dist: lognormal, mean: 4min, sigma: 0.6}, by: fitters}
  - id: press-b
    type: Machine
    cycle_time: 30s
    stops:
      - {stop: jam, every: {running_time: {dist: exponential, mean: 15min}}, duration: {dist: lognormal, mean: 4min, sigma: 0.6}, by: fitters}
  - {id: boxes, type: Sink}
flow:
  - [coil-a, press-a, boxes]
  - [coil-b, press-b, boxes]
shifts:
  - {calendar: two-shift, applies_to: [press-a, press-b, fitters], work: pause, repairs: pause}
exceptions:
  - {date: "2026-03-04", group: fitters, shift: early, missing: 1}
  - {date: "2026-03-06", calendar: two-shift, shift: early, to: "12:00"}
  - {date: "2026-03-06", calendar: two-shift, shift: late, closed: true}
```

The calendar says how every week goes. `exceptions` say what is different on a date: `from`, `to` and
`breaks` are other hours of a shift, `closed: true` takes it out, and `extra: true` adds it on a day
without it, such as a Saturday. What you don't write stays as usual. `missing` is how many people
of a group are not there, from the start of that shift to the start of the next.

```sh
taktsim run line.yaml --seed 1..100
```

```text
In 120 h, two-presses-week made 11720 ± 30 parts, 97.6 ± 0.3 parts per hour. That is the average of 100 runs, 95 % sure to within the ±.

Where the time went
  fitters    working 11 % · walking 3 % · free 38 % · missing 3 % · planned time off 45 %

Shifts of two-shift
#  shift  date        boxes parts per hour
3  late   2026-03-03                   168
4  early  2026-03-04                   160
5  late   2026-03-04                   168
6  early  2026-03-05                   168
7  late   2026-03-05                   169
8  early  2026-03-06                   165
```

The early shift on Wednesday is the slowest of the week: one fitter alone for two presses. Friday
has one shift, and the hours it lacks are planned time off, so the OEE doesn't suffer from them.

Then see it: `taktsim view line.yaml --at 50h`. That is Wednesday morning. Click the fitters: the
panel says how many are there and how many are missing. On the strip below, Friday ends at noon.

**Look for:** How often is a week at your plant like the plan? Could you write down what was different
in the last one?

## 26. When somebody is ill

You'll see what it costs a line that people are missing on days that nobody knows beforehand.

Step 25 said on which date a fitter is missing. For the weeks to come you know only how often: say
15 % of the shifts in a bad winter. Stay in the folder of step 25 (or go to a copy of
`benchmarks/try-it/exceptions/`), and run:

```sh
taktsim sweep line.yaml --vary components.fitters.missing=0%,15% --seed 1..100
```

```text
Fitters missing at 2 settings, 100 runs each.

  fitters missing  boxes parts per hour  boxes time from start to finish
  0%               97.6 ± 0.3            1 min 2.68 s ± 0.16 s
  15%              95.5 ± 0.8            1 min 4.2 s ± 0.6 s

Boxes parts per hour is highest at 0%, and at every other setting it is lower.
```

One fitter can do for two presses, and that costs little. But there are shifts in which both are
missing, and then every jam waits for the next shift. Each fitter is drawn as a shift
begins. Wednesday morning stays as the file says, one fitter missing: a date you state goes before the
draw.

Somebody who is ill is rarely back after one shift. Say how many shifts of the calendar they stay away
on average:

```sh
taktsim run line.yaml --seed 1..100 --set "components.fitters.missing={share: 15%, shifts: 5}"
```

```text
In 120 h, two-presses-week made 11400 ± 200 parts, 95.3 ± 1.6 parts per hour. That is the average of 100 runs, 95 % sure to within the ±.
```

The average week is like the one at 15 % before, as just as many are missing. But its ± is twice as
wide with as many runs, because the weeks differ more from one another: in most of them nearly everybody
is there, and in a few both fitters are ill for days. In your own file, write it with the group: `{id: fitters, type: Operator, people: 2, missing: {share: 6%, shifts: 5}}`.

**Look for:** Do you know the share for your plant, and how long somebody is away? How many people would
you need so that a winter like that costs you nothing?

## 27. A Monday that starts with parts in the line

You'll see how much a shift makes when the line isn't empty at its start.

On Monday at six there are 20 painted parts in the buffer before packing, one in the paint shop with
90 s left, and one at the packer. How many parts go on the truck by ten? In a new, empty folder, save
this as `line.yaml` (or copy `benchmarks/try-it/monday/line.yaml`):

```yaml
format: "1.0"
model: {name: monday-morning, seed: 1}
experiment: {type: terminating, horizon: 4h}
fill:
  - {at: painted, variant: light, quantity: 14 parts}
  - {at: painted, variant: heavy, quantity: 6 parts}
  - {at: paint, variant: heavy, left: 90s}
  - {at: pack, variant: light}
components:
  - {id: parts, type: Source, variants: {light: 60%, heavy: 40%}}
  - {id: cut, type: Machine, cycle_time: {dist: lognormal, mean: 2min, sigma: 0.3}}
  - {id: cut-parts, type: Buffer, capacity: 10 parts}
  - {id: paint, type: Machine, cycle_time: 2min, mtbf: {dist: exponential, mean: 1h}, mttr: {dist: exponential, mean: 12min}}
  - {id: painted, type: Buffer, capacity: 30 parts}
  - {id: pack, type: Machine, cycle_time: 90s}
  - {id: truck, type: Sink}
flow:
  - [parts, cut, cut-parts, paint, painted, pack, truck]
```

`fill` says which units are where when the run starts. The entries of a buffer are in the order in
which the parts came, so the 14 light ones go first. `left` is how much of its cycle a part at a
station still needs; without it, as for the packer here, a whole cycle begins with the run.

Save the same model without its `fill` as `empty.yaml` (or copy `benchmarks/try-it/monday/empty.yaml`),
and run both:

```yaml
format: "1.0"
model: {name: empty-line, seed: 1}
experiment: {type: terminating, horizon: 4h}
components:
  - {id: parts, type: Source, variants: {light: 60%, heavy: 40%}}
  - {id: cut, type: Machine, cycle_time: {dist: lognormal, mean: 2min, sigma: 0.3}}
  - {id: cut-parts, type: Buffer, capacity: 10 parts}
  - {id: paint, type: Machine, cycle_time: 2min, mtbf: {dist: exponential, mean: 1h}, mttr: {dist: exponential, mean: 12min}}
  - {id: painted, type: Buffer, capacity: 30 parts}
  - {id: pack, type: Machine, cycle_time: 90s}
  - {id: truck, type: Sink}
flow:
  - [parts, cut, cut-parts, paint, painted, pack, truck]
```

```sh
taktsim run empty.yaml --seed 1..100
taktsim run line.yaml --seed 1..100
```

```text
In 4 h, monday-morning made 118 ± 2 parts, 29.6 ± 0.6 parts per hour. That is the average of 100 runs, 95 % sure to within the ±.

At the start               22 parts in the line, as the model says; the time from start to finish leaves them out
…
```

The empty line makes 96. The difference is the 22 parts that were there: the packer is faster than
the paint shop, so it works them off during the morning. Nobody knows when they came, so the time
from start to finish is that of the others.

Then see it: `taktsim view line.yaml --at 0s`. Before you press play, the 20 parts are already there.
Next Monday, change only the `fill`: the line stays the same one.

**Look for:** Would somebody at your plant count what is in the line on a Monday at six? How long
would it take, and what would they leave out?

## 28. What is wrong with the data

You'll have taktsim look through a day measured on a line and name the rows that are wrong.

Before you compare a model with your line, it is worth knowing whether the data are good. This is the
Monday of the week in step 5 of the tour, with the mistakes that loggers make. In a new, empty folder,
you need three files.

`line.yaml` (or copy `benchmarks/try-it/check-data/line.yaml`) is the line of that step. It says when
the shift begins and how long it is:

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

`line.checks.yaml` (or copy `benchmarks/try-it/check-data/line.checks.yaml`) is that step's file for
one day. It says which rows count as what:

```yaml
# What to compare between the model and monday.csv, and how close is close enough.
format: taktsim-checks/1
periods: {every: 24h, count: 1}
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

`monday.csv` is the data: 2,206 rows, too long to show here. Download it into the folder: right-click
[this link to
`monday.csv`](https://raw.githubusercontent.com/taktsim/taktsim/main/benchmarks/try-it/check-data/monday.csv),
choose the item that asks where to save ("Save Link As…", or "Download Linked File As…" in Safari),
and keep the name `monday.csv`. Or copy `benchmarks/try-it/check-data/monday.csv` from a copy of the
repository.

```sh
taktsim check-data line.yaml monday.csv --checks line.checks.yaml   # fails: exit code 5
```

```text
Too little of the data can be used: of one value only 87 %, and 98 % is needed. The checks read 2206 rows.
  throughput(sink): 87 % can be used, 98 % is needed (13 % of the time cannot be used)
  lead_time(sink): 87 % can be used, 90 % is needed (13 % of the time cannot be used, 2 of 407 rows cannot be used)

Wrong, or missing for a check:
  row 205: Line 1 lead_time has no value
    write the value, or take the row out
  row 1035: Line 1 lead_time is -12 s, which cannot be
    correct the value, or take the row out

Look at these; they can be how the plant was:
  row 1341: Line 1 good has no usable row from 2026-03-02T09:59:59+01:00 to 2026-03-02T11:00:00+01:00, for 1 h; the next longest such time is 2 min 24 s, and Weld worked on
  row 1342: Line 1 lead_time has no usable row from 2026-03-02T09:59:59+01:00 to 2026-03-02T11:00:00+01:00, for 1 h; the next longest such time is 2 min 24 s, and Weld worked on
    if nobody worked then, such as at night, give the model a ShiftCalendar; if rows are missing, add them, or leave the period out with `periods.except`
  row 707: Line 1 good says the same as row 681
  row 708: Line 1 lead_time says the same as row 682
  row 709: Weld state says the same as row 683
  row 710: Weld state says the same as row 684
  row 711: Weld state says the same as row 685
  and 21 more like these; `--format json` lists up to 100
    if something was written twice, take one of the two rows out
```

Nothing was simulated: taktsim only read the files. Row 1 is the header, so the numbers are those your
spreadsheet or editor shows.

The first list is wrong for sure. The second could be true, and only somebody who knows the plant can
say. Two equal rows can be two parts, so they cost nothing. The hour from 10:00 to 11:00 does: the
welder went on reporting work in that time, so the line ran and its counter failed.

The percentages say how much of the data is left for each value. Parts, stops and the time in each
state need 98 %, since a missing row is a missing part there; the other values need 90 %. Below that
the day is too poor to judge a model by. What to do stands under each kind: correct the file, or leave
the day out.

Read the second list also when the data pass. A time without rows lowers the percentage only if the
states of a station show that it worked on, so check the states of a station too.

**Look for:** Try it with a file from your own line, if you have one: does it find what you knew was wrong, and
does it complain about something that was right?

## 29. When was each order finished?

You'll see the times at which the model finishes its orders checked against the plant's own list,
and the two orders that the plant made in another sequence.

In a new, empty folder, save the line as `line.yaml` (or copy
`benchmarks/try-it/order-times/line.yaml`):

```yaml
format: "1.0"
model: {name: day-line, seed: 1}
experiment: {type: terminating, start: "2026-03-02T06:00:00+01:00", horizon: 8h}
orders: {from: jobs.csv}
components:
  - {id: source, type: Source, releases: orders}
  - {id: cut, type: Machine, cycle_time: 40s}
  - {id: buffer, type: Buffer, capacity: 20 parts}
  - id: weld
    type: Machine
    cycle_time: {dist: normal, mean: 70s, sd: 15s}
    cycle_time_by_variant: {large: {dist: normal, mean: 100s, sd: 20s}}
    setup: {per_variant: {dist: uniform, min: 8min, max: 14min}}
  - {id: sink, type: Sink}
flow:
  - [source, cut, buffer, weld, sink]
```

Save the orders of the day beside it as `jobs.csv` (or copy
`benchmarks/try-it/order-times/jobs.csv`):

```csv
id,variant,quantity,release,due
J-01,small,40,2026-03-02T06:00,2026-03-02
J-02,large,30,2026-03-02T06:00,2026-03-02
J-03,small,60,2026-03-02T07:00,2026-03-02
J-04,large,50,2026-03-02T08:00,2026-03-02
J-05,small,30,2026-03-02T09:00,2026-03-02
J-06,small,45,2026-03-02T10:00,2026-03-02
```

At the end of the day the plant has a list of its own: when each order was finished. Save it as
`finished.csv` (or copy `benchmarks/try-it/order-times/finished.csv`). The `entity` is the
number of the order:

```csv
timestamp,entity,signal,value,unit
2026-03-02T06:45:00+01:00,J-01,finished,40,parts
2026-03-02T07:52:00+01:00,J-02,finished,30,parts
2026-03-02T09:05:00+01:00,J-03,finished,60,parts
2026-03-02T09:46:00+01:00,J-05,finished,30,parts
2026-03-02T11:24:00+01:00,J-04,finished,50,parts
2026-03-02T12:55:00+01:00,J-07,finished,25,parts
```

And what to check, as `finished.checks.yaml` (or copy
`benchmarks/try-it/order-times/finished.checks.yaml`). One check covers every order of the model,
here to within a quarter of an hour:

```yaml
format: taktsim-checks/1
checks:
  - metric: order_completion()
    data: {signal: finished, kind: events}
    threshold: {absolute: 15min}
```

```sh
taktsim run line.yaml --seed 1..100
taktsim compare <experiment-id> finished.csv --checks finished.checks.yaml   # fails: exit code 5
```

```text
The model does not match the data on 2 of 5 values.

Doesn't match
  line   order J-04 finished after   model 4 h 43 min        measured 5 h 24 min
  line   order J-05 finished after   model 5 h 30 min        measured 3 h 46 min

Matches
…
1 of the 6 orders has no row in the data and is not compared: J-06; most runs of the model finish it before they end, so if the plant did not, the model may be too fast.
1 name in the data is no order of the model and is not compared: J-07.
…
```

`J-05` was finished before `J-04`: the plant made the small order first, and the large one had to
wait. The model makes them in the order of the list. `J-06` is in the model alone and `J-07` in the
plant's list alone, a rush job perhaps; they are named, and fail nothing.

An order is finished only once, so it is the runs that say how far one day may be from another. That
takes at least 19 of them, and 100 are better. To check one order, name it:
`metric: order_completion()[order=J-04]`.

**Look for:** Does your plant write down when an order is finished, and would you have found the
swapped orders from this answer?

## 30. Let the data set the time

You'll have taktsim find the welder's cycle time in a week of measurements, instead of trying numbers
yourself.

In step 5 of the tour you corrected that time by hand. Go back to its folder
(`benchmarks/try-it/measured-week/`), with `line.yaml` and `week.csv` as they were: the welder takes
45 seconds. Add `fit.checks.yaml` (or copy `benchmarks/try-it/measured-week/fit.checks.yaml`). It is
the checks file of that step with `fit` at the end, which says what may change, how far, and how many
days are kept back:

```yaml
# The checks of step 5, and what may change so that the model meets them.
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
fit:
  held_out: 2    # the last two days judge the fit
  values:
    - {value: components.weld.cycle_time, within: [0.5, 2]}
```

```sh
taktsim calibrate line.yaml week.csv --checks fit.checks.yaml --seed 1..20 --max-runs 2000 --max-seconds 300 --out line.fitted.yaml
```

```text
Nothing in the data contradicts the fitted model, but the data are too few to show that it matches on every value, so it can still be off.

  weld: cycle time  45 s → 55.82 s  between 52.63 s and 59.2 s

On the 2 periods held out: Nothing in the data contradicts the model, but the data are too few to tell for 5 of 7 values.

The fitted model is in line.fitted.yaml, and its certificate beside it in line.fitted.certificate.json.
```

The time was fitted to Monday, Tuesday and Wednesday. Thursday and Friday judge it: a model that fits
only the days it was made from is worth little. Three days leave seven seconds of doubt, and
two cannot prove a model right. With four weeks, both would be better.

`line.fitted.yaml` is your file with the welder's time changed: its average, and its spread in the same
proportion. `line.yaml` stays as it was. Run the new one:

```sh
taktsim run line.fitted.yaml
```

```text
progress[run.certificate]: the model is partially calibrated: nothing in the data kept back to check it speaks against it, but that does not prove it right (fitted on …)
```

The certificate says how the model was fitted, on which day, and how far it is from the data. Change
the time of another station in `line.fitted.yaml`, such as the 40 seconds of `cut`, and run it again:
taktsim warns that the certificate no longer holds.

**Look for:** Would you trust this model more than one with a stopwatch's number in it? Which time of
your own line would you have fitted first?

## 31. See where the model and the plant differ

You'll see at each station what the model says beside what was measured, and a sign where the two
don't match.

Step 5 of [the main tour](try-it.md) compares a line with a week of plant data and prints a list. Here
you see the same values in the line. Go to the folder of that step (or to a copy of
`benchmarks/try-it/measured-week/`), and run:

```sh
taktsim run line.yaml --seed 1..10
taktsim compare <experiment-id> week.csv --checks line.checks.yaml --format json > gap.json  # fails: exit code 5
taktsim view line.yaml --fit gap.json
```

`gap.json` keeps what `compare` found. In the page, `≠` stands beside `weld`, and the panel lists all
seven values, the one that doesn't match first. Click `weld: waiting for parts`: the model waits 24 %
of the time, the plant 9 %, and a gap of 5 % would be allowed. `=` is a match, and `?` means that one week
is too little data to tell. Click `cut`: nothing was measured there, and the page says so.

The real welder is slower. Press Ctrl+C in the terminal, and look at the line with 55 seconds:

```sh
taktsim run line.yaml --seed 1..10 --set "components.weld.cycle_time={dist: normal, mean: 55s, sd: 5s}"
taktsim compare <experiment-id> week.csv --checks line.checks.yaml --format json > again.json
taktsim view line.yaml --fit again.json --set "components.weld.cycle_time={dist: normal, mean: 55s, sd: 5s}"
```

The `≠` is gone. Now change something in `line.yaml` while the page is open, such as the cycle time of
`cut`: the page no longer shows the values, as they were those of another line.

It works the same way after `taktsim calibrate`, which finds such a number for you: keep its answer with
`--format json > fit.json`, and show the file that `--out` wrote.

**Look for:** Did you find the station that is wrong faster than in the list? Is it clear which numbers
are the model's and which are the plant's?

## 32. What each stop of yesterday cost

You'll see how many parts each stop of a day cost, and find a stop that nobody had counted.

On Tuesday the line made 373 parts, when it often makes 400. The list has six stops. Which one hurt,
and was that all? In a new, empty folder, you need three files.

`line.yaml` (or copy `benchmarks/try-it/yesterday/line.yaml`) is the model of the line, whose times
fit it: a saw and a welder with one fitter for both.

```yaml
format: "1.0"
model: {name: two-stations, seed: 1}
experiment: {type: terminating, start: "2026-03-02T06:00:00+01:00", horizon: 8h}
components:
  - id: early
    type: ShiftCalendar
    pattern:
      - {shift: early, days: [mon, tue, wed, thu, fri], from: "06:00", to: "14:00", breaks: [{from: "09:00", to: "09:30"}]}
  - {id: fitter, type: Operator, people: 1}
  - {id: source, type: Source}
  - id: saw
    type: Machine
    cycle_time: {dist: lognormal, mean: 50s, sigma: 0.1}
    stops:
      - {stop: jam, every: {running_time: {dist: exponential, mean: 2h}}, duration: {dist: lognormal, mean: 8min, sigma: 0.6}, by: fitter}
      - {stop: blade, every: {running_time: {dist: exponential, mean: 8h}}, duration: {dist: lognormal, mean: 20min, sigma: 0.3}, by: fitter}
  - {id: sawn, type: Buffer, capacity: 10 parts}
  - id: weld
    type: Machine
    cycle_time: {dist: lognormal, mean: 60s, sigma: 0.1}
    stops:
      - {stop: jam, every: {running_time: {dist: exponential, mean: 3h}}, duration: {dist: lognormal, mean: 10min, sigma: 0.6}, by: fitter}
  - {id: sink, type: Sink}
flow:
  - [source, saw, sawn, weld, sink]
shifts:
  - {calendar: early, applies_to: [fitter, saw, weld], work: pause, repairs: pause}
```

`march.csv` has the count of each day and every stop with its reason and its length, from 2 to
17 March: [download it](https://raw.githubusercontent.com/taktsim/taktsim/main/benchmarks/try-it/yesterday/march.csv)
(or copy `benchmarks/try-it/yesterday/march.csv`). It begins like this:

```csv
timestamp,entity,signal,value,unit
2026-03-02T06:58:42+01:00,Saw 2,jam,2.5,min
2026-03-02T07:09:59+01:00,Saw 2,jam,6.3,min
2026-03-02T07:18:56+01:00,Saw 2,jam,6.1,min
2026-03-02T07:41:04+01:00,Weld 1,jam,11.9,min
…
```

`line.checks.yaml` (or copy `benchmarks/try-it/yesterday/line.checks.yaml`) says which reason is which
stop of the model:

```yaml
# The count, and which reasons are stops of which station. A day is a shift of `early`.
format: taktsim-checks/1
periods: {calendar: early}
checks:
  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}
  - {metric: "stops(saw)[stop=jam]", data: {entity: Saw 2, signal: jam, kind: events}, threshold: {relative: 50%}}
  - {metric: "stops(saw)[stop=blade]", data: {entity: Saw 2, signal: blade, kind: events}, threshold: {relative: 50%}}
  - {metric: "stops(weld)[stop=jam]", data: {entity: Weld 1, signal: jam, kind: events}, threshold: {relative: 50%}}
```

```sh
taktsim stop-costs line.yaml march.csv --checks line.checks.yaml --day 2026-03-17
```

```text
On 2026-03-17 the line made 373 parts, and 6 stops are recorded. With the same stops the model makes 401.2.

25.4 parts are missing beside these stops, more than usual (95 %: 19.4 to 31.3); usually it makes 2.9 less than the model. Look first for a stop that nobody wrote down, then for slower cycles and missing people.

No.  Station  Reason  From   Lasted  Cost in parts          95 %
4    saw      blade   10:15  22 min            0.0
5    weld     jam     10:22  26 min           13.8  12.3 to 15.4
2    weld     jam     07:05  14 min            5.9    4.4 to 7.4
6    weld     jam     12:40  9 min             8.8    7.7 to 9.9
3    saw      jam     07:10  17 min            0.0
1    saw      jam     06:40  6 min             0.0

Stop 4: 0 parts, or 14.8 if stop 5 was waiting for its people (95 %: 13.6 to 15.9).
Stop 2: 5.9 parts, or 13.8 if stop 3 was waiting for its people (95 %: 12.7 to 14.9).
All 6 stops together cost 48.6 parts (95 %: 47.2 to 50.1). One by one they add up to 28.6: one stop hid behind another.

A stop's cost is what the day makes more without it, with all others as recorded. It is too high: without the stop the line would have run longer and stopped more often.
Each 95 % range is for this one day, not for an average day.
The data of the day also have `no wire` of `Weld 1`, which no check uses. If one is a reason for a stop, add it to the checks.
```

taktsim runs the model with exactly the stops of the list, day after day. On the ten days before, that
made about 3 parts a day more than the line did. On Tuesday it made 28 more, so 25 are missing that no
stop in the list explains. And the last line has the hint: the data have a reason, `no wire`, that the
checks file does not name.

Save the file with one line more as `wire.checks.yaml` (or copy
`benchmarks/try-it/yesterday/wire.checks.yaml`). `stops(weld)` is every stop of the welder, so a reason
that only stands there needs no kind in the model:

```yaml
# The count, and which reasons are stops of which station. A day is a shift of `early`.
format: taktsim-checks/1
periods: {calendar: early}
checks:
  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}
  - {metric: "stops(saw)[stop=jam]", data: {entity: Saw 2, signal: jam, kind: events}, threshold: {relative: 50%}}
  - {metric: "stops(saw)[stop=blade]", data: {entity: Saw 2, signal: blade, kind: events}, threshold: {relative: 50%}}
  - {metric: "stops(weld)[stop=jam]", data: {entity: Weld 1, signal: jam, kind: events}, threshold: {relative: 50%}}
  - {metric: stops(weld), data: {entity: Weld 1, signal: [jam, no wire], kind: events}, threshold: {relative: 50%}}
```

```sh
taktsim stop-costs line.yaml march.csv --checks wire.checks.yaml --day 2026-03-17
```

```text
On 2026-03-17 the line made 373 parts, and 7 stops are recorded. With the same stops the model makes 377.4.

These stops explain the day. Beside them the line made 1.5 parts less than usual, which may be chance (95 %: -4.5 to 7.4); usually it makes 2.9 less than the model.

No.  Station  Reason   From   Lasted  Cost in parts          95 %
6    weld     no wire  11:30  24 min           23.9  22.5 to 25.3
4    saw      blade    10:15  22 min            0.0
5    weld     jam      10:22  26 min           13.9  12.4 to 15.4
2    weld     jam      07:05  14 min            6.0    3.9 to 8.0
7    weld     jam      12:40  9 min             8.9    8.2 to 9.6
3    saw      jam      07:10  17 min            0.0
1    saw      jam      06:40  6 min             0.0

Stop 4: 0 parts, or 14.9 if stop 5 was waiting for its people (95 %: 13.5 to 16.3).
Stop 2: 6 parts, or 13.8 if stop 3 was waiting for its people (95 %: 12.6 to 15.1).
All 7 stops together cost 72.5 parts (95 %: 70.9 to 74.2). One by one they add up to 52.6: one stop hid behind another.

A stop's cost is what the day makes more without it, with all others as recorded. It is too high: without the stop the line would have run longer and stopped more often.
Each 95 % range is for this one day, not for an average day.
```

Now the day is explained, and the missing wire was the worst stop of it. The long blade change at the
saw cost nothing by itself: the welder stood at the same time. But its jam may only have taken so long
because the fitter was still at the saw, and nobody wrote that down. So stop 4 has two answers, and you know which is right.

What would the day have been without both? Add `--without 4,5`.

To see the day on the line, add `--view`. The page plays this Tuesday alone, and each station carries the
number of its worst stop. Click stop 6 in the list on the right: it is 11:30, the welder stands, and nobody
is there. Then take its tick away. The day is played again without it, the gap in the welder's row at the
bottom is gone, and a few seconds later you read that the day makes 23.9 parts more. Ctrl+C ends the page.

**Look for:** Which stops does your plant write down, and which does it not? Would you have guessed
the worst one of yesterday from how long it took?

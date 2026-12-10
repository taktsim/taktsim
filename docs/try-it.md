# Try it

taktsim used the way someone who just found it would. This page follows the current
version: each new feature updates a step here or adds one. Each step says what to run
and what to look for. It takes 20 to 30 minutes. Nothing here needs the code, only the
`taktsim` command.

What you can do afterwards: describe a line in a text file, check it, run it, run it
twenty times and get an error bar, send parts different ways depending on what
they are, leave out the hours a line takes to fill, check a run against a
formula, run variants in a planned order, ask a run what happened inside it,
draw the line as a diagram, inspect parts, scrapping some and sending others back
for rework, see what is stored, free its space, run without keeping traces,
compare a run with a week of measured data, run a line on two shifts with breaks,
holidays and planned stops that come at a different time each day, ask whether a
change helps or is noise with a what-if, read each machine's OEE and
its lowest factor, check it against the OEE a plant reports, and give an agent the
tutorial's task to see where it gets stuck.

## 1. Install

From v0.2.0, a release comes with the program ready to run, for Windows, macOS and
Linux, with no Rust needed: [Install](install.md) says how to download it, check it,
and get past the warning macOS and Windows show the first time, since it is not
signed yet. To try what is on `main` before it is released, you need Rust
(`rustup`). From a checkout of the repository:

```sh
cargo install --path crates/taktsim-cli
taktsim --version
```

## 2. A first line

Save this as `line.yaml` in an empty folder:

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

Parts arrive about every 50 seconds, are cut in 40 seconds, wait in a buffer of five,
and are welded in about 45 seconds by a machine that breaks down about every two hours
and takes ten minutes to repair. One shift of eight hours.

Check it, then run it:

```sh
taktsim validate line.yaml
taktsim run line.yaml
```

`validate` says `valid` and prints two shortened fingerprints of the model. `run`
prints what happened over the shift, for example:

```text
first-line · 1 run · seed 1 · 8 h · complete

Output     438 items delivered · 54.8 items/h
Lead time  mean 2 min 30 s · median 1 min 35 s · 90 % within 5 min 14 s

Machine  idle  busy  blocked  starved  down
cut      35 %  61 %      4 %        –     –
weld        –  69 %        –     23 %   8 %

One run, so no error bar. For one: --seed 1..20
```

One run is one sample, and taktsim will not pretend it knows more. Every digit is in
`taktsim run line.yaml --format json`, the form for programs and agents.

**Look for:** Does `weld` being down about 8 % of the time fit "every two hours, ten
minutes"? Why is `weld` starved a quarter of the time when parts are waiting
upstream? (Concept pages 6 and 8.)

## 3. Make a mistake

In `line.yaml`, change `cycle_time` of `cut` to `cycle_tme` and run
`taktsim validate line.yaml` again. Among its errors, for example:

```text
error[model.unknown_field] components[1].cycle_tme: unknown key `cycle_tme` (did you mean `cycle_time`?); allowed: id, type, cycle_time, cycle_time_by_variant, mtbf, mttr, setup, capacity
  at: line.yaml:6:30
```

**Look for:** Would you know how to fix it from the message alone? Try other mistakes:
a capacity of `0 parts`, a `flow` naming a component that does not exist.

## 4. Twenty runs and an error bar (M8)

Put `cycle_time` back, then:

```sh
taktsim run line.yaml --seed 1..20
```

Twenty runs with different random numbers, at the same time on all your cores. Every
number now has an error bar, for example:

```text
first-line · 20 runs · seeds 1..20 · 8 h · complete

Output     437 ± 7 items delivered · 54.6 ± 0.9 items/h
Lead time  mean 2 min 25 s ± 14 s · median 1 min 35 s ± 3 s · 90 % within 4 min 20 s ± 1 min

± is the 95 % confidence interval over 20 runs.
```

Run the same command again: it answers at once from its store, with the same bytes.

**Look for:** How much did one run (step 2) differ from the average of twenty?

## 5. Run until it is precise enough (M8)

Replace the `experiment` line of `line.yaml` with a precision target, so taktsim
decides how many runs it needs:

```yaml
experiment:
  type: terminating
  horizon: 8h
  precision: { throughput(sink): 2% }
```

Without limits it refuses, and tells you which ones it needs:

```sh
taktsim run line.yaml                                 # error: needs --max-runs and --max-seconds
taktsim run line.yaml --max-runs 200 --max-seconds 120
```

For example:

```text
first-line · 10 runs · seeds 1..10 · 8 h · complete

Output     434 ± 8 items delivered · 54.2 ± 1.0 items/h

Target: throughput(sink) to ± 2 %, reached with 10 runs.
```

**Look for:** It stopped after 10 runs. Try `1%`: how many does it need then?

## 6. Send parts different ways (M6)

Save this as `routed.yaml`:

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

Two welders share the work (each part goes to the one with the shorter queue),
premium parts leave `qc` for paint, and 5 % of the basic parts go back to `cut` for
rework. Run it (`taktsim run routed.yaml`), for example:

```text
By variant  basic 42.9 items/h · premium 10.8 items/h

Machine  idle  busy  blocked  starved
weld-1      –  61 %      8 %     30 %
weld-2      –  47 %     10 %     43 %
```

**Look for:** `weld-1` works more than `weld-2`. A tie in queue length goes to the
first in the list. Is that what you would expect?

Now change the rework to go back to `weld-1` instead of `cut`
(`split: {weld-1: 5%, pack: 95%}`). taktsim refuses it: new parts may enter a rework
loop only where reworked parts come back, and `weld-2` feeds the loop at `qc`. The
rule exists so that a loop can never jam (ADR-0023, question 6). The message names
the edge that feeds the loop at the wrong place and suggests a fix from your own
model, for example:

```text
error[model.not_allowed] flow[4].split["weld-1"]: new parts entering the loop of `weld-1` and `qc` at `qc` (`weld-2` -> `qc`, flow[2]), rather than at its return target `weld-1` is not allowed; [...] Every new part passes `cut`: send the way back to `cut` instead of `weld-1`
  example: cut
```

**Look for:** Would you have known what to change from the message alone?

## 7. Leave out the start (M9)

Every run so far started with an empty line, and that was right: a shift starts
empty. A line that runs day and night is different. Its first hours, while it
fills, are not how it usually runs, and they pull every average away from it. Save
this as `fill.yaml`:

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

A part arrives every minute and the press needs two, so the buffer of 120 fills
by one part every two minutes: it is full after about four hours. `steady_state`
asks for the numbers of the line once it runs as it usually does, and
`warm_up: {detect: mser5}` lets taktsim find where that starts, from the work in
progress over the run. Run it twenty times:

```sh
taktsim run fill.yaml --seed 1..20
```

For example:

```text
fill-line · 20 runs · seeds 1..20 · 24 h · complete

Warm-up    4 h 55 min, found by MSER-5 in the mean WIP of 10 extra runs, not counted; left out below
Output     30.04 ± 0.19 items/h
WIP        121.66 ± 0.03 items in the system on average (buffer 119.99920 ± 0.00015 · queue 0.16 ± 0.02)
```

Every number after the `Warm-up` line leaves those hours out. With one seed, MSER-5
reads the work in progress of one run and is less sure. With a list it reads the mean
of ten extra runs, which it does not count, so the warm-up is not chosen on the runs
it then averages; twenty seeds cost thirty runs (ADR-0030).

**Look for:** Does a warm-up near four hours fit a buffer of 120 that fills by one
part every two minutes? Replace `type: steady_state` by `type: terminating` and
remove `warm_up`, to see what the empty start does to the WIP. Try `warm_up: 4h`, a
length you choose yourself, and then no `warm_up` at all: is the message clear?

## 8. Check it against a formula (M10)

A queue whose answer is known from a textbook, so you can check taktsim yourself.
Save this as `queue.yaml`:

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

Random arrivals every 10 seconds on average, one machine taking 8 seconds on
average: busy ρ = 8/10 = 80 % of the time. For this queue (M/M/1) the average work
in progress is ρ/(1 − ρ) = 4 parts, and by Little's law each part spends
4 × 10 s = 40 s in it. Run it:

```sh
taktsim run queue.yaml --seed 1..20
```

For example:

```text
Output     360 ± 3 items/h
Lead time  mean 40 s ± 3 s · median 28 s ± 2 s · 90 % within 1 min 31 s ± 7 s
WIP        4.0 ± 0.3 items in the system on average (queue 3.2 ± 0.3)

Machine          idle          busy
server   19.8 ± 1.1 %  80.2 ± 1.1 %
```

**Look for:** Are 4 parts, 40 s, 80 % and 360 items/h inside the ± ranges? Change
the machine to `mean: 9s` (ρ = 90 %) and the horizon to `48h`: the formula now says
9 parts and 90 s. Near full load the queue drifts for hours, so 10 h runs are too short
to settle; the CI's `mm1_rho90` runs 48 h. How much wider do the ranges get? The CI runs ten such queues, lines and machines with
several places against their formulas (ADR-0027).

How far to trust the ranges: on short steady-state runs like these, the throughput and
utilization ranges hold the true value about 95 times in 100, as they claim, but the
WIP range only about 94 times and the lead-time range about 93. Longer runs bring
all four back to 95 (ADR-0027, ADR-0030). When WIP or lead time matter, run longer.

## 9. The README in 30 seconds, and a line of 1,000 machines (M13)

v0.1 is ready to release; the release itself waits for a decision. Two things to
try. First, the [README](https://github.com/taktsim/taktsim#readme)'s example,
exactly as a newcomer meets it: save its model as `line-a.yaml` and run its two
commands.

```sh
taktsim validate line-a.yaml
taktsim run line-a.yaml
```

**Look for:** Does the README's output match yours, number for number? Does
`run` answer before you can blink? CI checks both on Windows, Linux and macOS
on every change: both commands together in under a second, or the change
fails.

Second, a line far longer than any real one: a source, 499 machines with a
buffer before each, and a sink, 1,000 components in all, running for 50 hours.
From the checkout:

```sh
cargo run --release -p taktsim-bench --example measure -- line 1000 50h big.yaml
taktsim run big.yaml
```

It plays out over ten million events and writes a trace of about half a
gigabyte into `.taktsim/` (delete that folder afterwards). Your machine's time
is yours to judge; the numbers CI measured on a 2-CPU, 4 GB budget are in
[ADR-0031](adr/0031-the-v0.1-release.md).

**Look for:** How long did it take on your PC? In the machine table, is the
busiest machine one of the slowest on paper (44 s), or one that also breaks
down? (Concept pages 8 and 9.) Then read the
[acceptance checklist](v0.1-acceptance.md): each promise of v0.1 next to the test
that proves it. Is any promise missing that you would want before telling
someone about taktsim?

## 10. Variants in a planned order (M15c)

So far a Source picks each part's variant at random from its shares. A real line
often runs to a plan instead, such as "3 large in every 10, evenly spaced", and
with changeovers the order decides how many there are. Now you can write the order
down.

Copy `line.yaml` from step 2 three times, as `even.yaml`, `campaign.yaml` and
`shares.yaml`. In each, replace two lines of `line.yaml`, the `weld` line and the
`source` line, with the lines below. The `weld` line is the same in all three: it
adds `setup: {per_variant: 30s}`, a changeover of 30 seconds whenever the variant
changes. The `source` line differs: each Source has the same shares, 30 % large,
given in a different way.

```yaml
# all three files: weld with a changeover, in place of its line
  - {id: weld, type: Machine, cycle_time: {dist: normal, mean: 45s, sd: 5s}, mtbf: {dist: exponential, mean: 2h}, mttr: 10min, setup: {per_variant: 30s}}
# even.yaml: 3 large in every 10, evenly spaced, written out
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}, sequence: [large, small, small, large, small, small, large, small, small, small]}
# campaign.yaml: 30 large, then 70 small
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}, sequence: [{variant: large, count: 30 parts}, {variant: small, count: 70 parts}]}
# shares.yaml: drawn at random, as before
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}, variants: {large: 30%, small: 70%}}
```

The Source releases its parts in exactly the order you wrote, starting again
after the last entry. Every run starts at the first entry, and nothing about the
order is random. Run each with twenty seeds:

```sh
taktsim run even.yaml --seed 1..20
taktsim run campaign.yaml --seed 1..20
taktsim run shares.yaml --seed 1..20
```

Look at the output and at the `setup` column of `weld`. If all three give about the
same numbers, with no `setup` column, `weld` has no `setup`: replace its line too.
For `even.yaml`:

```text
Output       404 ± 10 items delivered · 50.5 ± 1.3 items/h
Machine          idle          busy   blocked      starved     down         setup
weld                –  63.2 ± 1.6 %         –  3.1 ± 0.7 %  8 ± 2 %  25.3 ± 0.6 %
```

For `shares.yaml`:

```text
Output       420 ± 10 items delivered · 52.5 ± 1.2 items/h
Machine          idle          busy  blocked      starved     down         setup
weld                –  65.6 ± 1.5 %        –  7.5 ± 0.8 %  8 ± 2 %  18.4 ± 0.6 %
```

For `campaign.yaml`:

```text
Output       436 ± 7 items delivered · 54.6 ± 0.9 items/h
Machine          idle          busy      blocked       starved     down          setup
weld                –  68.2 ± 1.1 %            –  22.4 ± 1.4 %  8 ± 2 %  0.91 ± 0.02 %
```

Same shares, three orders, very different times in setup. Evenly spaced is the
worst here: a change after more than half the parts, 6 in every 10. Random shares change
about 4.2 times in 10, and the campaign only twice in 100. A mistake is caught
with the fix, for example `sequence: {large: 3, small: 7}` is refused: counts are
not spread for you, so write the order out.

Is the gap between `even` and `shares` more than noise? Each run prints its
experiment id on its last line (`Experiment id: exp-…`). Give the two to `what-if`:

```sh
taktsim what-if <even-id> <shares-id> --metric "state_shares(weld)[state=setup]"
```

```text
what-if · base exp-19e191d7… (20 runs) · other exp-52960619… (20 runs) · paired on seeds 1..20
2 changes; the differences below may come from any of them
  components.source.sequence only in base
  components.source.variants only in other
                                                base           other          other − base (95 %)
state_shares(weld)[resource=weld,state=setup]   25.3 ± 0.6 %   18.4 ± 0.6 %   -6.9 ± 0.4 points     lower
```

(The ids are shortened here; yours are printed in full.) The two Sources share their
arrival times, and `weld` its cycle times and breakdowns, because their ids are the
same in both files; only `shares` draws variants. So each seed's two runs move
together, and the difference's interval, ±0.4 points, is narrower than the two
intervals side by side suggest.

**Look for:** Does the order of the setup shares match the changes you count by
hand? Is the difference's interval narrower than you would have guessed from the two
intervals?

## 11. Ask a run what happened inside it (M14a)

Every run keeps its trace: each part created, each arrival, each breakdown, in the
order it happened. `trace query` reads it a page at a time, picking the records a
filter matches. Which parts of the shift in step 2 waited longest? Step 5 left a
precision target in `line.yaml`: first put back step 2's line,
`experiment: {type: terminating, horizon: 8h}`. Then the run's id:
`taktsim run line.yaml` prints it in full on its last line, as
`Run id: taktsim-core-…` (the run is reused, not repeated). Copy it, and run this
with your id in place of `<id>`:

```sh
taktsim trace query <id> --filter "kind == 'item_disposed' and age > 10min" --limit 3
```

`age` is how long a part had been in the line. For example:

```text
#1043 2925.08232538s item_disposed sink, item 37, age 661.920117689s, how delivered
#1068 2968.905340993s item_disposed sink, item 38, age 694.869035378s, how delivered
#1089 3011.028035895s item_disposed sink, item 39, age 694.035445673s, how delivered
3 records matched in records 0 to before 1090 of 10970
next page: --cursor 1.1090.f64cd37ebb3b5015
```

Run it again with the `--cursor` it printed for the next three. To follow one part
from start to end, filter on its number (`--filter "item == 37"`); to see when
`weld` broke down, `--filter "component == 'weld' and state == 'down'"`. Misspell a
word in the filter and the error points at it, as for a model. `--format json` gives
each page as one document, for programs and agents.

Then look at the line itself:

```sh
taktsim render line.yaml
```

It prints the flow as a [Mermaid](https://mermaid.js.org) diagram: paste the text
into <https://mermaid.live>, or into a Markdown file on GitHub between
` ```mermaid ` fences, to see boxes and arrows, with each machine's cycle time and
breakdowns written in its box. `render routed.yaml` (step 6) shows the routing
words on its arrows.

A run of several seeds also lists each seed's own number now, beside the mean and
its error bar: in `taktsim run line.yaml --seed 1..20 --format json`, every value
has a `per_replication` list, in the order of `runs`.

**Look for:** Do the parts that waited longest pass `weld` just after it broke
down? Can you tell from the diagram alone that it is your line? Are the times
(seconds since the start of the shift) readable enough, and was copying the run's
id in the way?

## 12. Scrap and rework (M17)

Not every part comes out right. Save this as `inspected.yaml`, line C of concept
page 12: welding, then a 40-second inspection that scraps 2 % of the parts and
sends 5 % back to welding.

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

The flow has no edge back: `rework_to` is the way back. Run it
(`taktsim run inspected.yaml`):

```text
Output     596 items delivered · 74.5 items/h
Scrapped   qc 12 items
Inspected  qc 639 outcomes: passed 93 % · rework 5 % · scrap 2 %
```

Welding could make 640 parts in 8 hours (one every 45 s). A reworked part takes a
second weld and a scrapped one wastes its first, so page 12's formula predicts
640 × (1 − 2 % − 5 %) = 595 good parts. A part inspected twice counts twice in
`Inspected`, so the outcomes add up to more than the parts.

Two changes to try. Add `retest: {scrap_rate: 0%, rework_rate: 0%}` to `qc`: a
repaired part now always passes its second inspection. Then write `rework_to: sink`
instead: taktsim refuses it, since a Sink takes no parts back, and names `weld` as
the fix.

Each outcome is a record in the run's trace (step 11). With the id from the last
line of the run:

```sh
taktsim trace query <id> --filter "message == 'inspection_decision'" --limit 3
```

`render inspected.yaml` writes the rates and `rework_to` in the box of `qc`.

**Look for:** Does the formula hold within a few parts? With `--format json`, the
same numbers are the metrics `scrapped(qc)`, `inspected(qc)` and
`outcome_shares(qc)`: are their names what you would look for?

## 13. See what is stored, and free the space (M14b)

Every run you made is in `.taktsim/` beside `line.yaml`, which is how a second
`run` is instant. If `line.yaml` still has step 5's precision target, put back step
2's line, `experiment: {type: terminating, horizon: 8h}`, as in step 11. To see what
is there:

```sh
taktsim store list
```

One line per experiment and per run that belongs to none, with the space removing it
would free; among them, for the twenty seeds of step 4:

```text
exp-d0926cdf…4b0c · first-line · 20 runs · 20 traces kept · seeds_finished · 7818 KiB · engine 0.2.0
1 experiments, 0 runs outside experiments; tmp/ holds 0 entries, 0 bytes
```

(the ids are printed whole). The single run of step 2 is not listed on its own:
it is seed 1 of the `--seed 1..20` experiment, so it belongs to it. `taktsim store
show <id>` prints any stored result again from its id alone, without the model file.

Most of those 7.6 MiB are traces. Run twenty more seeds without keeping them:

```sh
taktsim run line.yaml --seed 21..40 --no-traces
taktsim store list
```

The new experiment takes about 517 KiB instead, and its numbers are the same, to the
byte, as with traces. Its runs cannot answer `trace query` now: try it on one (copy
the id from the last line of `taktsim run line.yaml --seed 21`, `Run id: …`), and
the error gives the command that puts the trace back, by running the stored model
again and checking it gives the same run.

To free space, remove by id:

```sh
taktsim store remove <experiment-id>
```

It removes the experiment and its runs, and says how much it freed. Removing one run
of an experiment is refused, naming the experiment, so no stored experiment ever
loses a run. Nothing is lost for good: running the same command again computes the
same runs again, byte for byte.

**Look for:** Is the listing enough to decide what to remove? Did the refusal to
remove a single run of an experiment make sense, or get in the way? Would you rather
the ids were shorter in the text listing?

## 14. Compare with a measured week (M15a)

A model is only as good as its match with the line it stands for. Pretend the line of
step 2 is real and you measured it for a week: five shifts, each starting at 6:00, every
delivery with its lead time and every change of the welder's state, in a table. The
repository has that week, made from the real line, which differs from your model in
one parameter. Copy `week.csv` and `line.checks.yaml` from
`benchmarks/compare/try-it/` in your checkout into the folder of `line.yaml`.

`week.csv` is the data, one row per reading (`timestamp,entity,signal,value,unit`).
`line.checks.yaml` says what to compare and how close is close enough: throughput
within 5 %, each of the welder's state shares within 5 points, the mean lead time
within 20 %. It also says which code in the data stands for which state, and that
the week is five periods of 24 hours.

To match the data's clock with the model's, the model needs to know when its time 0
is. Add a start to `line.yaml`'s experiment, and run ten seeds:

```yaml
experiment: {type: terminating, horizon: 8h, start: "2026-03-02T06:00:00+01:00"}
```

```sh
taktsim run line.yaml --seed 1..10
taktsim compare <experiment-id> week.csv --checks line.checks.yaml
```

(the experiment id is the last line `run` prints). `compare` fails, with exit code 5:

```text
failed: 1 of 7 values differ, 0 not judged
compared exp-33ec0a3c…c2c1 (10 replications) with 10746 rows over 5 periods
  throughput(sink): simulated 0.015059, measured 0.014847 items/s, gap 0.000212 ± 0.001868: agrees, but these data cannot show it is within 5 % (0.000742 items/s): the gap's 99 % interval is -0.001656 to 0.002080 items/s; a gap up to 0.00261 items/s would not show
  state_shares(weld) code 1 (busy): simulated 0.678920, measured 0.817521 share, gap -0.138600 ± 0.099640: agrees, but these data cannot show it is within 0.05 share: the gap's 99 % interval is -0.238241 to -0.038960 share, below zero: the model is lower than the plant; a gap up to 0.14964 share would not show
  ...
  state_shares(weld) code 3 (starved): simulated 0.241913, measured 0.086646 share, gap 0.155267 ± 0.044754: differs
  ...
rows: 10746 used, 0 unused of 10746
```

The welder is starved 24 % of the time in the model and 9 % on the line, and busy
more on the line too: the real welder is slower. Try `mean: 55s` for `weld`'s
cycle time, run the ten seeds again (the model changed, so the id does too) and
compare again. Now it passes:

```text
passed, but 5 of 7 values could not be shown within their thresholds
```

"Agrees" means the gap is within what chance and your threshold explain; it does not
mean the data prove the model right. Where a week is not enough to show a value
within its threshold, `compare` says so, on each line and as a warning, with the
gap's interval and the largest gap that could have hidden; the warning also says
whether more seeds could show it within, and how many, or only more periods. An
interval that lies wholly on one side of zero, as the busy share's does, says the
model is surely off in that direction, but not shown to be off by more than the
threshold. **How much data you need:** on the benchmark line
of ADR-0036 §14 (two machines that break down, nine values judged at once, no
tolerance), one week of data finds a bottleneck 20 % slower than the model says about
two times in three; four weeks find it nearly always. More seeds narrow the model's
side; only more periods narrow the line's.

Every row of `week.csv` is either used or listed with its reason (outside the
periods, a name the checks file does not mention, an empty value), so nothing is
dropped without a word. `--format json` gives the whole comparison, values per
period included.

**Look for:** Did the failing line point you to the right parameter, or would you
have needed more? Were the "cannot show" lines helpful or noise? Was writing
`line.checks.yaml` (or reading it) clear?

## 15. Run it on two shifts (M16)

A real line does not run around the clock. Save this as `shifts.yaml`: a cutting
machine that breaks down, a buffer and a welder, on two shifts of eight hours with
breaks, Monday to Friday, over one week that starts on Monday 23 March 2026 at 6:00.

```yaml
format: "1.0"
model: {name: two-shifts, seed: 42}
experiment: {type: terminating, horizon: 7d, start: "2026-03-23T06:00:00+01:00"}
components:
  - id: two-shift
    type: ShiftCalendar
    pattern:
      - {shift: early, days: [mon, tue, wed, thu, fri], from: "06:00", to: "14:00", breaks: [{from: "09:00", to: "09:15"}, {from: "11:45", to: "12:15"}]}
      - {shift: late, days: [mon, tue, wed, thu, fri], from: "14:00", to: "22:00", breaks: [{from: "18:00", to: "18:30"}]}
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

The calendar is a component with no edges; `shifts:` says who follows it and what
happens when working time ends: `work: pause` stops a cycle under way and finishes
it when work begins again (`finish` would run it on into the night), and `repairs`
and `failures` say whether a repair and the time to the next failure go on while
the line is off. Times are local: `start` gives the offset, and
`experiment.offset_changes` the instants it changes, such as summer time. Run it
(`taktsim run shifts.yaml`):

```text
Machine  idle  busy  starved  down   off
cut      11 %  32 %        –  <1 %  56 %
weld        –  35 %      9 %     –  56 %
```

`off` is planned time off: breaks, nights and the weekend. Below it, one row per
shift:

```text
Shifts of two-shift
#  shift  date        throughput(sink)
0  early  2026-03-23      57.9 items/h
1  late   2026-03-23      59.1 items/h
```

Throughput is per hour of the shift, breaks included. The Source is on no calendar:
at night it makes one part and holds it until `cut` takes it in the morning, and the
parts left in the machines at 22:00 wait there until 6:00, which is why the mean lead
time is longer than the time 90 % of the parts take.

Three changes to try. Add `offset_changes: ["2026-03-29T03:00:00+02:00"]` beside
`start`, for the summer time that begins that Sunday: seven days of simulation time
now end at 7:00 summer time on Monday 30 March, so the table gains a row
`10  early  2026-03-30 (part)`, the first hour of that shift. Add
`holidays: ["2026-03-25"]` to the calendar (beside `pattern`): Wednesday's shifts are
gone from the table. Then add `warm_up: {detect: mser5}` with `type: steady_state`:
taktsim refuses it, since a line that stops every night never settles into one
level, and suggests a fixed warm-up of whole weeks.

Last, a planned stop that comes at a different time each day. Start again from
`shifts.yaml` as above, and add this to the early shift's entry, after its `breaks`:
`planned_stops: [{stop: clean, window: {from: "12:30", to: "14:00"}, duration: {dist: uniform, min: 20min, max: 40min}, chance: 80%, counts_as: loss}]`.
At the start of each early shift the calendar draws whether the cleaning happens (on
four days in five), when in its window it starts, and how long it lasts. A plant counts
such a stop one of two ways, and `counts_as` says which. `loss` counts it against
availability, as a failure is: `cut` and `weld` are `stopped` during it, a new column of
the machine table. `planned_downtime`, the default, leaves them `off`, outside planned
time, as a break does. Save a copy with `planned_downtime` in place of `loss` as
`shifts-downtime.yaml`, and compare the two:

```sh
taktsim run shifts.yaml --seed 1..20
taktsim run shifts-downtime.yaml --seed 1..20
taktsim what-if <first-id> <second-id> --metric "oee(weld)[factor=availability]"
```

```text
                                               base           other          other − base (95 %)
oee(weld)[factor=availability,resource=weld]   76.3 ± 0.5 %   78.0 ± 0.5 %   +1.6 ± 0.2 points     higher
```

The line runs the same in both, with the same stops at the same times: add `--metric
"throughput(sink)"` and the throughput is the same in every pair. Only the counting
differs. As a loss, the cleaning costs `weld` 1.6 points of availability; as planned
downtime it leaves planned time, and availability is about what it was without the
stop. The what-if lists the whole `pattern` as its one change, since a list is compared
whole. A `--set` path (step 16) names keys, not places in a list, so it cannot reach
one stop either: to change a stop with `--set`, set the calendar's whole `pattern`.

**Look for:** Are the per-shift rows what you would want from a week of shifts, or
would you rather read a rate per hour of working time? With `--format json`, each
shift is an entry of `shifts` with every metric of the run: is that easy to use? Does
`counts_as` match the two ways your plant counts its planned stops?

## 16. A bigger buffer: does it help, or is it noise? (M15b)

Does a buffer of 40 instead of 5 help the line of step 2? You need no second file:
`--set` changes one value for one command, and the run is of a new version of the
model, with its own id, exactly as if you had edited the file (the file itself is
never written). Use `line.yaml` as step 2 has it, then:

```sh
taktsim run line.yaml --seed 1..20
taktsim run line.yaml --seed 1..20 --set "components.buffer.capacity=40 parts"
taktsim what-if <first-id> <second-id> --metric "throughput(sink)" --target "delivered(sink) >= 450 parts"
```

```text
what-if · base exp-d0926cdf… (20 runs) · other exp-968c23e0… (20 runs) · paired on seeds 1..20
1 change: components.buffer.capacity 5 parts → 40 parts
                   base                 other                other − base (95 %)
throughput(sink)   54.6 ± 0.9 items/h   56.8 ± 0.7 items/h   +2.2 ± 0.5 items/h    higher
target delivered(sink) >= 450 parts:
  base   2 of 20 replications reach it (10 %; 95 % from 1.2 to 31.7 %)
  other  13 of 20 replications reach it (65 %; 95 % from 40.8 to 84.6 %)
The two shares are not compared: each is stated with its own interval.
One comparison of two runs, 1 value judged. Comparing many designs at once waits for experiment (v0.4).
```

The change is read from the two stored models, however the second came about.
Every difference is other − base, and "higher" means its interval leaves out zero.
Both runs used seeds 1 to 20, so each seed's two runs had the same arrivals and the
same breakdowns: the difference's interval, ±0.5 items/h, is narrower than either
run's own. The target line says how often a shift delivers 450 parts, with what
twenty shifts can tell: somewhere between 41 and 85 %, not "65 %".

Then try two things. Without `--metric`, every main value of both runs is judged at
once: 18 here, each verdict read at 99.7222 % so that all of them hold together at
95 %, a wider interval for each. And run the bigger buffer with `--seed 21..40`
instead: the what-if says `not paired: no seed in common`, and the throughput's
interval doubles, to ±1.1 items/h.

To keep the bigger buffer as a file, `taktsim validate line.yaml --set
"components.buffer.capacity=40 parts" --format json` returns the new version under
`model`, itself a valid model with the same hash.

**Look for:** Were the one change and the verdict clear? Did the target's interval
change how you read "65 %"? Did `--set` feel safe to use?

## 17. The OEE of the line (M18)

OEE is the number a plant reports for each machine: availability × performance ×
quality, the share of planned time that made good parts at full speed. taktsim now
reports it for every Machine and Inspection, with no change to the model.

A store keeps what the taktsim that made it computed, and an older one had no OEE,
so start from a fresh store: delete `.taktsim/` beside `line.yaml` (or add
`--store` with a new folder). Then, with step 2's `line.yaml`:

```sh
taktsim run line.yaml --seed 1..20
```

Below the machine states there is a new table:

```text
OEE   availability     performance  quality           oee
cut   60.9 ± 1.0 %  99.91 ± 0.04 %    100 %  60.8 ± 1.0 %
weld  68.3 ± 1.1 %    99.9 ± 0.3 %    100 %  68.2 ± 1.1 %
Lowest factor: availability of cut, 60.9 ± 1.0 %
```

Availability is the time `busy` over the planned time (here the whole shift, since
nothing in the model is off). Every other moment is a loss, whatever the reason, and
the machine table above says which: `cut` is `idle` 35 % of the time, waiting for a
part to arrive, so the lowest factor on this line is `cut`'s availability, though
`cut` never breaks down. The lowest factor is where a machine's OEE loses most, not
the bottleneck: `cut` is idle because parts arrive more slowly than it cuts them.
Performance compares the parts made with the time `busy`, against an ideal time;
with none stated it is the mean cycle time, so performance is about 100 % by
construction, and the notes say so. `cut`, with a constant 40 s, falls short only by
the cycle under way when the shift ends; `weld`'s cycle times are random, so its
performance moves around 100 % from run to run. Quality is 100 %: no Inspection, so
no part is ever found bad.

Now say what `weld` should take at its rated speed: add `ideal_cycle_time: 40s` to its
line (beside `mttr: 10min`) and run the twenty seeds again. Its row becomes

```text
weld  68.3 ± 1.1 %    88.8 ± 0.3 %    100 %  60.7 ± 1.0 %
```

since it takes about 45 s for a part it should make in 40. An ideal time above the
mean cycle time is refused: performance would exceed 100 % on average. With step 12's
Inspection in the line, a part it scraps or sends back counts against every machine
that worked on it since the last inspection. With step 15's calendar, the planned
time leaves out breaks and nights, and each shift has its own OEE in
`--format json`. A machine with setups also reports `setup_share` and the number of
changeovers, by change of variant: try it on step 10's `even.yaml`.

**Look for:** Is "Lowest factor" the question you would ask first? Does counting the
time `cut` is `idle` against its availability match how your plant counts it?

## 18. Check it against the plant's OEE (M18)

A plant already reports OEE, per machine and per shift, from its own system. That figure
is the first thing to check a model against. Copy `oee.csv` and `oee.checks.yaml` from
`benchmarks/compare/try-it/` into the folder of `line.yaml`, and copy `line.yaml` from
there too: it is step 2's line with step 14's start, so the data's clock and the
model's agree.

`oee.csv` is the welder's OEE and availability for five shifts, as the plant reports them:
one row per figure, stamped at 14:00, the end of the 8-hour shift it covers.
`oee.checks.yaml` reads each row as `kind: reported` over `interval: 8h`, `stamped: end`,
so each figure is compared with the shift it covers, within 2 points. The check of
`oee(weld)[factor=availability]` compares that factor; the other compares the OEE itself.

```sh
taktsim run line.yaml --seed 1..20
taktsim compare <experiment-id> oee.csv --checks oee.checks.yaml
```

`compare` fails, with exit code 5:

```text
failed: 1 of 2 values differ, 0 not judged
  oee(weld) oee: simulated 0.682344, measured 0.606400 share, gap 0.075944 ± 0.046772: differs
```

The welder's availability agrees: it is `busy` as much on the line as in the model.
Its OEE does not: 68 % in the model, 61 % at the plant. Availability matches, quality
is 100 % with no Inspection, so the gap is in performance. The plant counts the welder's
speed against its rated 40 s; the model, with no ideal time stated, counts it against
its own mean, so its performance is about 100 % by construction. The comparison says so
under `assumes:`, after the rows (and with `--format json` under `error_rate.assumes`):
"the ideal time of weld is its mean cycle time, so performance is about 1 by
construction".

Add `ideal_cycle_time: 40s` to `weld`'s line (beside `mttr: 10min`), as in step 17, run
the twenty seeds again and compare again. Now it passes:

```text
passed, but 2 of 2 values could not be shown within their thresholds
```

Five shifts cannot show a gap of 2 points; "agrees" says only that none showed. A figure
must cover exactly a compared shift: a row whose span is another (a daily figure against
a shift of 8 hours, say) is listed as `span_mismatch`, and two figures for one span are
refused.

**Look for:** Is reading a plant's figure as `reported` over its span clear? Did the
failing line, with availability agreeing, point you to performance?

## 19. Give an agent the tutorial's task (M19)

[The agent tutorial](tutorial.md) takes a model of a packing line from a description and
two CSV files of measurements to a comparison that passes, and ends with a what-if. A
test runs it on every pull request, reading every command from `taktsim describe`. Now
give the same task to an agent that has not seen the page.

Copy the four files of `benchmarks/tutorial/` into an empty folder: `line.md`, the two
CSV files, and `task.md`. Start a new agent session there (for example `claude` in that
folder), with `taktsim` on its path, and give it the text of `task.md` below the line.
Do not show it the tutorial.

Then read the tutorial yourself and compare. The [CLI reference](cli-reference.md) is
what `describe` prints, made readable.

**Look for:** Where did the agent get stuck, and on what: a name it had to guess, an
error it could not act on, an output it misread? Did it fit on the first two weeks and
check on the other two, or fit on everything? Did it find the packing time from the data,
or try values until the comparison passed? Was its answer to the rack question a
difference with its accuracy?

## 20. Tell us

What confused you, what was missing, what you wanted to ask that taktsim could not
answer: open an issue with the **"I tried it"** form. Nothing has to be a bug.

Questions worth an answer:

- Were the numbers readable? Was anything missing that you looked for?
- Did anything surprise you in steps 2, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18 or 19?
- What would you ask next about a line of your own?

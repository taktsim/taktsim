# Try it

taktsim used the way someone who just found it would. This page follows the current
version: each new feature updates a step here or adds one. Each step says what to run
and what to look for. It takes 20 to 30 minutes. Nothing here needs the code, only the
`taktsim` command.

What you can do afterwards: describe a line in a text file, check it, run it, run it
twenty times and get an error bar, and send parts different ways depending on what
they are.

## 1. Install

You need Rust (`rustup`). From a checkout of the repository:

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
rule exists so that a loop can never jam (ADR-0023, question 6), but it is easy to
hit. **Look for:** Is the message clear? Its suggested fix names `weld`, which is not
in your model.

## 7. From Python

taktsim has no Python package yet; it comes when people ask for it. Until then, call
the command and read its JSON, which holds every number with all its digits:

```python
import json
import subprocess

out = subprocess.run(
    ["taktsim", "run", "line.yaml", "--seed", "1..20", "--format", "json"],
    capture_output=True, text=True, check=True,
).stdout
result = json.loads(out)

for metric in result["metrics"]:
    for row in metric["values"]:
        print(metric["name"], row.get("labels", {}), row["value"], metric["unit"])
```

For example:

```text
delivered(sink) {} 436.70000000000005 items
lead_time(sink) {'statistic': 'mean'} 144.95353824541607 s
```

Each row also has `accuracy`, with the error bar. With pandas, the same rows make a
table: `pandas.DataFrame([{"metric": m["name"], **r.get("labels", {}), "value": r["value"]} for m in result["metrics"] for r in m["values"]])`.

**Look for:** Would you use taktsim from a notebook? If so, tell us (step 8): that is
what decides whether a Python package comes next.

## 8. Tell us

What confused you, what was missing, what you wanted to ask that taktsim could not
answer: open an issue with the **"I tried it"** form. Nothing has to be a bug.

Questions worth an answer:

- Were the numbers readable? Was anything missing that you looked for?
- Did anything surprise you in steps 2, 4 or 6?
- What would you ask next about a line of your own?

# ADR-0038: Comparing two runs: the what-if

- Status: accepted (2026-12-06, PR #112), by review; condensed 2026-12-21
- Changed since by PR #120 (§3, one window per pair), ADR-0039 (§6, default rows),
  ADR-0047 (§5, §12), ADR-0049 (text output), ADR-0056 (§5) and ADR-0067 (§7, a kind of stop); the text below is what holds now
- Full text, with every measurement and option weighed:
  `git show c6c70f4:docs/adr/0038-comparing-two-runs-the-what-if.md`

Code and other records cite the section numbers, so they stay as they were.

## Context

A run can be compared with measured data (ADR-0036). The next question is "what if we
change this?": does a second run differ from the first by more than noise? Runs with the
same seed already share their random numbers (ADR-0013), and an experiment stores each
replication's value (ADR-0033), so nothing has to be run again to answer it.

## Decision

### §1 A command of its own

`taktsim what-if <BASE> [<OTHER>] [--metric …] [--target …]`. Every difference is
other − base. It is not a form of `compare`, because `compare` can fail (exit 5) and a
what-if has only an answer. With one id it needs a `--target`.

### §2 Where the logic lives

In the libraries: `taktsim-run` (`what_if`), `taktsim-stats` (differences, verdict,
share), `taktsim-model` (`Override`, `changes`). `what_if` reads the store; it runs and
writes nothing.

### §3 Pairing by seed, over one window

- With two or more common seeds, the runs are paired over those seeds, and the other
  seeds are left out and listed. Otherwise the difference is unpaired (Welch), over the
  seeds only one side ran.
- A paired difference of two steady-state experiments is over one window for both sides.
  It starts at the latest of the two warm-up cuts and a tenth of the shorter horizon.
  Without that floor, a difference of zero was called real too often on long runs (217 of
  3,000 against a limit of 185; 68 with it).
- A side whose own cut is earlier than that is folded again from its traces. If it kept
  none, the differences stand but their level is nominal, with a warning.
- A renamed component shares no random numbers, and the document lists it.

### §4 The difference and its interval

Each difference states a 95 % interval: Student t over the pairs, or Welch with the
degrees of freedom rounded down. When no interval can be given, the document says why, and
the value is not judged. Two exceptions need no interval: a value that is the same in every
run has no significant difference, and two models that draw nothing differ exactly.

### §5 The verdict

- The verdict is `higher`, `lower`, `no_significant_difference` or `not_judged`. It reads
  a stricter interval, at 1 − 5 %/k for k values judged (Bonferroni, spec §6), so asking
  many questions at once does not produce chance findings.
- The claim: the chance that any covered value is wrongly called higher or lower is at
  most 5 %. It covers every value of a terminating experiment, and throughput and
  utilization of a steady-state one, but not `order_status()`, `order_on_time()` and
  `order_on_time_in_full()`, which are not judged where the runs are unpaired (ADR-0056 §5). Everything else is marked `nominal`, as is any
  value under sequential stopping. This is the scope the owner gave single intervals in
  ADR-0027; widening it is the owner's decision.
- It holds for one comparison, not for a series of what-ifs. `no_significant_difference`
  does not mean "the same": the interval says how large a difference could hide.

### §6 Which values

By default, every target row (ADR-0025 §5) that both results have, including OEE (the
product, not its factors) and setup share. `--metric name[label=value,…]` narrows it to
the values named, which gives a sharper verdict.

### §7 One change without a second file: `--set <PATH>=<VALUE>`

- On `validate`, `render` and `run`. The path names a component by its id
  (`components.buffer.capacity`) and a kind of stop by its name
  (`components.cut.stops.jam.duration`, ADR-0067), and the value is one YAML value in flow style.
- It is applied before the file is decoded, so every model rule applies. The result has
  the same hash and run id as the same edit made in the file.
- `--horizon` and `--set experiment.horizon=…` give the same model and run id. Giving both, or two
  overrides where one path lies in the other, is `set.overlap`.
- The input file is never written. The run store keeps the new version, and
  `validate --set` returns it.
- The model's shape cannot be set: `format`, `include`, `flow`, `control`, `observe`, or a
  component's `id` or `type`. Neither can a key be removed. Those changes need a second
  file.

### §8 What changed

The document lists every difference between the two stored models, in §7's path form, and
between the versions of the code that ran them.

### §9 Targets

`--target "delivered(sink) >= 450 parts"` gives the share of replications that reach a
value, with a 95 % Clopper–Pearson interval. That interval is wider than the usual
alternatives, but it is the one whose 95 % holds for every true share. Equality reaches
the target. Replications where the value is undefined are left out and counted. The
shares of two runs are not compared with each other.

### §10 The document

`taktsim-what-if/1`, a format of its own, because it has no `passed` and other verdict
words than `taktsim-comparison/1`. Its fields are in its schema (`taktsim schema what-if`).

### §11 Stored results

A result without provenance, or an experiment stored without its replications' values, is
refused with the fix.

### §12 Exit codes and errors

0 whenever the document was made, whatever the verdicts; never 5. 1 for bad arguments
(`args.*`, `what_if.*`, `store.unknown_id`; `set.*` on `validate`, `render` and `run`), 2 for a
stored run that contradicts itself or cannot be folded again (`run.stored_run_differs`,
`run.kpi_*`), 7 for reading and writing, 101 for a bug in taktsim. `taktsim describe` has the
full list, and states which arguments are `repeatable`.

### §13 Try it

The commands to try are in `docs/try-it.md` and `docs/try-it-more.md`.

### §14 Tests that hold it

Seeds, models and limits are fixed in `crates/taktsim-run/tests/what_if_coverage.rs` and
are never changed to make a test pass. A count outside its limits is a finding, and this
record is then revised. The table of true differences, the estimate blocks and the known
Clopper–Pearson bounds are in the tests and in the full text's §14.

| Claim | Limit | Measured |
| --- | --- | --- |
| The 95 % interval covers the true difference (B11), 1,000 short experiments | 930 to 970 | 950 and 951 |
| The same, 3,000 long ones, nightly (estimated at 25 to 50 minutes) | 2,790 to 2,910 | 2,822 to 2,859 |
| Wrong calls where the true difference is 0, short and long | 70 and 185 | 30 and 68 |
| The interval of a share covers the true share (B12), of 1,000 | at least 930 | 981 and 987 |
| A model against itself is called different, of 400 | at most 33 | 5 |

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 a command | a second run in `compare` | two meanings for one command and its exit 5 |
| §3 pairing over common seeds | Welch whenever the seed lists differ | samples that share seeds are not independent |
| §3 a tenth of the horizon | the later warm-up cut alone, or a cut detected on the difference | both missed the limit on long runs |
| §5 two intervals | one corrected interval for both uses | the stated ± would no longer be 95 %, as everywhere else |
| §7 `--set` | named scenarios in the model, or an overlay file | a larger feature; a second file and a merge format |
| §9 a flag of `what-if` | a target in the model | each new target would need a new run |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The command, its flags, exit codes and error names | every script and agent (semver major) |
| `taktsim-what-if/1`, the direction other − base, the verdict words | a new format |
| The 5 % claim and its scope, pairing, the window, Clopper–Pearson | a public claim, and every interval stated |
| The `--set` path form and its equality with an edit in the file | every script that uses it |
| `name[label=value,…]` and the target's form | every `--metric` and `--target` written |
| `repeatable` in `describe`; `model` in what `validate --set` returns | every reader of either |

# ADR-0070: One value at several settings

- Status: accepted (2026-12-27, PR #330); §7 names the chart planned for v0.8 (owner, 2026-12-27)
- Blocks: M37
- Amends: spec §5; ADR-0019 (one more command)

## Context

"How many pallets do we need?" takes several runs. `what-if` compares two of them. Comparing six
settings pair by pair with it finds a difference by chance far more often than its 5 %, and the
person has to keep the ids and the count.

```sh
taktsim sweep line.yaml --vary components.pallets.count=2..6 --seed 1..20
```

## Decision

### 1. A command of its own, `sweep`

`run` makes one result, `what-if` reads two that exist. `sweep` runs one model at several settings of
one value and says which is best and which cannot be told from the best. `experiment` (v0.7) will vary
several values at once by a plan; `sweep` stays the short way for one.

### 2. What is run

- **`--vary <PATH>=<VALUE>,<VALUE>,…`,** or `<PATH>=<FIRST>..<LAST>` for whole numbers. The path and
  the values are those of `--set`; a comma inside brackets or quotes does not end a value. A range
  has no step, so it is refused for anything else, such as `40s..60s`. 2 to 20 settings, one `--vary`.
- **Each setting is exactly the run or the experiment that `run --set <PATH>=<VALUE>` makes:** the same
  id, stored, and reused if it is there. The other flags are those of `run`, and a budget holds for
  each setting.
- The model is loaded with every setting before anything runs. One that is refused, or two that make
  the same model (`sweep.same_model`), refuses the sweep.
- **A setting whose run fails is part of the answer,** such as a line that stands still for good with
  two pallets (ADR-0069 §5). The others go on. Only if all fail does the command, with the first error.

### 3. What is compared

- Without `--metric`, the parts per hour and the mean lead time of each Sink; with it, what it selects,
  as in `what-if`. A name that no run of the model can have is refused after the first setting. One
  that needs something to happen first, such as a finished part, has no value where it did not;
  if no setting has it, the warning `sweep.no_value` says that it did not come about or its label is
  wrong, since a run cannot tell which.
- **Every two settings are compared,** paired by seed as `what-if` pairs them (ADR-0038 §3).
- **All these differences share one error rate of 5 %** (Bonferroni, over every two settings and every
  value). So any two may be read, also the best and the next, chosen after seeing them: that choice is
  what makes comparisons only with the first setting unsafe.
- In steady state all settings that draw random numbers are counted from one time on: the latest of
  their warm-ups, and no earlier than a tenth of the horizon (ADR-0038 §3, for two). Without traces to
  do so, the claim is `nominal`. A setting that draws nothing is compared as `what-if` compares it, and
  changes nothing for the others.
- **`highest` and `lowest` follow the verdicts, not the means:** of the settings that no other is
  significantly beyond, the one with the farthest mean. The two can disagree, because a difference is
  over the seeds and the time that both settings have. If each has another beyond it, there is none.
- Beside it stand those whose difference to it is not significant (`level_with`) and those of which
  nothing is known against it (`not_judged`: no verdict, failed or cut short). Every other setting is
  significantly lower than the highest, or higher than the lowest. Not significant does not mean equal,
  and the text says so.
- With one run for each setting nothing is judged, and the text says how to.

### 4. The document `taktsim-sweep/1`

An open record: `path`, `settings` (value, id, replications, or why it failed), `rows` (per value: one
entry per setting with its accuracy, the differences, `highest`, `lowest`) and `error_rate`.
`json-summary` prints the same document: it is short, and the full results are in the store.

### 5. The text

One line per setting with its values and their `±`; one sentence per value on the best setting; what
the verdicts hold for. `--details` adds the ids and each difference.

### 6. Errors and exit codes

Those of `run`. 0 also when some settings failed; 2 when all did; 3 and 4 when a setting was cut
short, which is then compared with no other. New: `sweep.syntax`, `sweep.settings`,
`sweep.same_model`, the warnings `sweep.not_judged` and `sweep.no_value`, and the progress line
`sweep.setting`. An error in a value names the file `--vary[<setting>]`.

### 7. Not in the viewer

The viewer shows one run and moves through it. A sweep is a table, and `view --run <id>` opens any of
its settings. A curve over the settings is one of the result charts of v0.8 (spec §4).

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 a new command | several `--set` of one path in `run` | `run` would have two kinds of result |
| §1 `sweep` | `experiment`, `vary`, `compare` | `experiment` is planned for more than one value, and the store already calls several seeds so; `compare` is with measured data |
| §3 every two | each with the first | the first is any setting, and the question is about the best |
| §3 Bonferroni | Tukey, or the best against the rest | they need equal spread or fix the question beforehand; the gain is small with 2 to 20 settings |
| §2 a failed setting is a row | the sweep fails | that two pallets are too few is what was asked |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `sweep`, `--vary` and how it is written | scripts and agents that call it |
| `taktsim-sweep/1` | a new version of the document |
| The error and warning names of §6 | scripts and agents that read them |
| One error rate over all differences | verdicts that change for the same runs |

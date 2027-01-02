# ADR-0052: An agent reads less and guesses less

- Status: accepted (2026-12-21, PR #193), by review; question 1 by the owner, explicitly,
  on 2026-12-21: yes
- Date: 2026-12-21
- Blocks: M21. Issue #181; measurements in PR #193
- Amends: spec §5, §11; ADR-0019 items 1 to 3; ADR-0024 §9, §10;
  ADR-0036 §5, §7, §8 and question 1; ADR-0037 §10; ADR-0047 §1; ADR-0049 §4, §10;
  ADR-0051 (what its warning says was assumed); the roadmap, M21
- Amended: 2026-12-22 (M21c), §3: how the loader finds what it offers, and its names;
  §4: what `validate` accepts, and the store; §1: a what-if's order lists (#228).
  2026-12-23 (#181), §1: when `next_step` advises more seeds, and its two `matching_` words.
  2027-01-01 (M45), §2: its two words for the time of an order

## Why

Agents using 0.2.0 met three problems. `describe` prints 162 KB and a run of 200 seeds
412 KB, where their shells cut at 30,000 characters. A comparison says `agrees` in JSON
where its text says "can't tell yet", and refuses a *correct* model when the file stops
well before the end of the only shift compared: in 40 of 40 trials with six of eight
hours and 1,000 readings. And 85 of 345 error examples of the model loader are refused when
followed.

## Decision

### 1. Short output on request

- **`--format json-summary`** prints a fixed part of the full document: same keys, same
  values, nothing extra, and nothing listed per seed or shift, so its size does not grow
  with the seeds (about 9 KB for the Try it run); of an order list, only the 20 worst of the
  orders not on time in every run, and how many more there are (amended by ADR-0056 §5); of
  two order lists that differ, only the first 20 orders that do, matched by id, and
  `more_changed_orders` counts the others; `what: order` there, which the full document
  leaves to its two whole lists, says that the shared orders stand in another sequence.
  `replications` of `run` counts the runs that the full document lists (issue #181). It has its own `format` name, such as
  `taktsim-result-summary/1`. `run`, `compare` and `what-if` have one; the other
  commands print their usual JSON. `store show` keeps printing the stored document; `run`
  again gives a stored result's summary without computing it anew.
- It holds: whether the result is complete or passed, and why not; the ids of what was
  run or compared (for an experiment its id, not each run's); every value with unit,
  period and interval, or its verdict, both sides, gap, threshold and next step; the
  counts and the document's warnings.
- With it, stderr carries only errors and warnings the full document does not hold, and
  no progress.
- **`describe` alone prints an index**: each command's purpose and example, and the exit
  codes (about 4 KB). `describe <command>` prints one command (3 to 10 KB), `describe all`
  everything. Result schemas are named, not copied in. The progress lines a
  command prints are in its `progress_types`. The format is
  `taktsim-describe/2`, and its field `describes` says `index`, `command` or `all`.
- `--format json` stays complete, and `--help` lists each exit code with its meaning.

Settled when it was built (M21a):

- The formats are `taktsim-result-summary/1` and `taktsim-what-if-summary/1`; `taktsim
  schema result-summary` and `what-if-summary` print their schemas, which list the keys.
  A run of one seed keeps its `run_id` and `seed`. In a what-if, each side's value comes
  without its own interval, which is in that side's summary; the difference has its own.
  A stopping rule's outcome stays, the list of its steps does not.
- In `describe`, `result_schemas` (`format`, `document`, `schema_command`) replaces
  `result_schema`. `metrics` is in `compare`, `what-if` and `all`; the schema of an error
  line and `describe`'s own are in `all` and in `taktsim schema`. `describe trace` and
  `describe store` print each command of the group.
- `schemas/cli/describe.json` holds the index. `describe all` and every result schema are
  committed beside the CLI's tests, and a required test keeps them fresh.

### 2. "Can't tell yet" is a verdict

`verdict: cannot_tell_yet` is written wherever the text says so, with a `reason`:

| `reason` | When | Passes? |
| --- | --- | --- |
| `not_shown_within` | enough data, but the range is too wide for the threshold | yes, as the owner decided on 2026-12-06 |
| `readings_fall_short` | rule 1 leaves no period to compare | no |
| `too_few_readings` | rule 2 | no |

`agrees` then always means shown within the threshold, so `shown_within_threshold` goes.
`counts` has one key per verdict and adds up to the number of values. `failed_because`
lists what made a comparison fail, and `gap_beyond_threshold` marks a value whose gap is
already over its threshold. The format is `taktsim-comparison/2`.

Two rules decide when data are too few, for the kinds `events` and `held`, which read
silence as a fact:

1. **A period the file stops in the middle of is left out**: when the compared time after
   the last reading, or before the first, is more than twice the longest silence between
   two readings. The test runs once, on the whole file, before anything is left out.
2. **Fewer than 10 readings are too few**, counted over all these checks' signals in the
   periods left. Such a value shows its gap without an interval and does not count
   towards the error rate.

A value that cannot be judged today (no row of its signal, one seed) stays `not_judged`;
that is tested first.

Settled when it was built (M21b):

- `failed_because` holds `differs`, `not_judged`, `readings_fall_short` and
  `too_few_readings`, each once.
- **`next_step`**, on a value that is `cannot_tell_yet` or `not_judged`, where data would
  help: `needs` lists what would, of `more_seeds`, `more_periods`, `more_readings`,
  `matching_entity` (the data have no row of the check's entity and signal),
  `matching_start` (all its rows lie outside the run's time) and, for the time of an order,
  `longer_run` and `varying_times` (ADR-0036 §7); `seeds` how many, at least a
  quarter more than ran, so that following it comes to an end; `seeds_are` whether that is
  `about` or `at_least`; `run_arguments` what `taktsim run` accepts for them; `readings`
  (`from`, `to`) the time the data should cover.
- Also new: `gap.lower` and `gap.upper`; `over`, the value's window; `against.observations.readings`,
  what rule 2 counts; `periods_left_out` in a warning's `coverage`; and `check` in an error
  line, the value a warning is about (`index`, `metric`, `row`, `data`). A relative
  threshold without a measured value has no `threshold.value`, where it said 0.
- Rule 1 names the periods it leaves out one by one: each that a too long silence at an
  end of the file covers in part. A period it leaves out is undefined with the reason
  `readings_fall_short`.
- `taktsim-comparison-summary/1` (`taktsim schema comparison-summary`) leaves out the
  `compare.not_shown_within` warnings, whose facts are in their value's fields, and the
  `found`, `allowed` and `example` of the others. A warning's `coverage` stays whole, so its
  lists of periods grow with the periods compared, not with the seeds.
- In `describe`, a metric's `observable` says that `observe` and `experiment.precision`
  take it. In Rust, `RunResponse.more_seeds` holds the arguments `run`'s text suggests.

**What it costs.** A line that really stopped early reads "can't tell yet", not "doesn't
match", until the file has a reading at the end of the shift. On a slow line, chance
sets aside a complete shift now and then (3 of 200 measured, and up to 9 with rule 2 when
only finished units are checked). A cut hidden by a
long silence still misleads (12 of 200, for a slow line cut two hours early). Five daily
totals sent as `events` are too few; as `interval_counts` they are judged. With other
periods left, a comparison can pass although one was left out: the warning says so. And as
the whole file is tested at once, one signal that stops while another goes on is not seen.

### 3. An error's example works where it points

Writing `example` at `path` removes the error and causes no new one. The loader
builds it from the model at hand: its ids, variants and limits. Where no value there can
help, such as an entry to delete, the error has `fix` instead of `example`: a list of
`{action: set | remove, path, value}`, applied in order. Where nothing valid or safe
exists, such as an id from an empty store or one to remove, it has neither, and `allowed`
says why.

What M21c settled:

- **The loader tries** each candidate on the model as read and keeps the first that works.
  Counts limit the trials, never time, so the same file gives the same errors everywhere;
  of hundreds of errors only the first get an example or a fix.
- **An example is the value alone**, in YAML (`14d`, no longer `warm_up: 14d`). It is one
  that loads, not advice.
- **What the modeller wrote stays.** One value may give way to another, and a parameter in
  the wrong shape to one in the right shape; all else goes only by a step that says
  `remove`. A misspelt key keeps its content under the right name, and so does a misspelt
  variant in a map by variant, if one declared variant is the closest. An entry of such a map
  is never only removed: the model would load and say something else.
- **"No new one"** means none the change causes, as far as the loader can check while
  other errors stand. Once a parameter is right or a key has its
  name, errors that were there but could not be checked before may come to light.
- **Names.** In Rust `LoadError::example()` and `LoadError::fix()`, with `FixStep` and
  `FixAction`; `LoadErrorKind::example()` stays, as the rule's own sample, untried. In
  the error line `fix`, a list of `FixLine`; a removal has no `value`.

### 4. What is left

M21a builds §1 for `describe`, `run` and `what-if`; M21b builds §2 and the summary of
`compare`, and settles the fields of the next step; M21c builds §3. The remaining
findings of #181 are settled in those pull requests; one that settles a public name or
field adds it to this record.

Settled by the second part of M21c:

- `taktsim-validation/1` has `warnings`, which `run` gives too: `model.unused_calendar`
  (ADR-0037 §1), `model.stop_at_start` (ADR-0041 §3) and
  `model.source_without_orders` (ADR-0056 §2).
- A Machine may leave out `cycle_time` where every variant has its own (ADR-0023 §1).
- The store's outputs name their store, say what is missing and remove by selection
  (ADR-0033 §6, §7).
- `run.store` has `runs_reused` and `runs_kept`: how many of the runs counted came from the
  store, and how many it holds, 0 for a run a limit cut short.
- An id from an empty store has no example, and `allowed` says that the store holds none.
- In Rust `show_stored` returns a `ShowResponse`, the document's text and its warnings;
  this one breaks callers, the others are additions.

Order lists (M24) come before
stations that act together (M25): ADR-0050 has the note.

## Rejected

- **Short JSON by default:** breaks every script that reads `--format json`.
- **A field selector (`--fields`):** a third small language, and useless until one knows
  the document.
- **A second field beside `agrees`:** keeps the format, but leaves two fields that
  contradict each other.
- **Counting readings only:** 1,000 readings misled as surely as five.
- **ADR-0051's warning condition as rule 1** (longer than the longest silence, not
  twice): right for a warning, but it set aside 12 to 39 of 200 complete shifts of a
  slow line.

## What reversing costs

| Decision | Cost |
| --- | --- |
| `json-summary` and its keys; `describe`'s index | a deprecation; an agent's first call breaks again |
| The verdict, its reasons, `counts`, `failed_because` | `taktsim-comparison/3` |
| The two rules, the factor 2 and the number 10 | verdicts and exit codes change again for the same files |
| `fix`, and what `example` promises | agents that repair models by it break |

0.3.0 breaks, for its changelog: `describe`'s output, the comparison document, some
verdicts and exit codes, and in Rust `show_stored` and the types of a comparison, a
diagnostic, a run's response, a validation report, a store listing and a removal. No
model, trace, run id or stored result changes.

## Acceptance criteria (spec §11, v0.3 Lines)

- **C13** A summary is exactly the stated part of the full document, and its size does
  not depend on the number of seeds.
- **C14** `describe`, each `describe <command>` and each summary of the tutorial's
  results stay under 30,000 characters.
- **C15** JSON and text give every value the same verdict. Over cut and complete files,
  of a busy and a slow line, a correct model is refused no more often than measured in
  PR #193, and a wrong one is still found.
- **C16** Every `example`, `fix` and advice on more data is accepted when followed.

## Question for the owner

1. **Should a check with too little data fail?** **Answered by the owner, 2026-12-21:
   yes** (exit code 5).
   Otherwise three minutes of data can pass a model. It is the owner's because it adds to
   their answer to ADR-0036's question 1 ("Warning is enough"), which stays for values
   with enough data.

The two rules for "too little", short output on request, and the one change of
`compare`'s JSON were also put to the owner on 2026-12-21, who asked for the agents'
recommendation. They are engineering decisions and stand as recommended; the owner may
reopen them.

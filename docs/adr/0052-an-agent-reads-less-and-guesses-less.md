# ADR-0052: An agent reads less and guesses less

- Status: proposed (needs the owner's explicit acceptance of questions 1 to 4; the rest
  accepted by review when its pull request merges)
- Date: 2026-12-21
- Blocks: M21 (its three pull requests, M21a to M21c)
- Amends, with its acceptance: spec §5 and §11; ADR-0019 items 1 to 3; ADR-0024 §9 and
  §10; ADR-0036 §5, §7, §8 and the owner's answer to its question 1; ADR-0037 §10;
  ADR-0047 §1; ADR-0049 §4 and §10; ADR-0051 §4, §5 and §7 (PR #186, which merges
  first); the roadmap (M21). ADR-0050 gets its dated note in this pull request
- Spec: §2 principles 1 (one interface), 2 (typed end to end) and 4 (a result without an
  accuracy statement is not a result); §5; §11
- Issue: #181 (findings by number below)

## Why the owner's acceptance

Most of this is engineering. Four points are also about what the product says to its
user: when a check fails, when data are too few to judge, what a command prints when
nobody asked for less, and one deliberate break of what 0.2 prints. They are the
questions at the end.

## Context

Six agents worked with 0.2.0, knowing only the program (issue #181). Three things cost
them most, and this record settles them for all of M21:

1. **Output too large to read.** Measured with the 0.2.1 build on the Try it line of the
   measured week (bytes as printed):

   | Command, `--format json` | Today | Of it, what an agent used |
   | --- | --- | --- |
   | `describe` | 162,223 | one command's entry |
   | `run`, 10 seeds | 62,130 | the id and the values with their intervals |
   | `run`, 20 seeds | 80,493 | the same |
   | `run`, 200 seeds | 412,644 | the same |
   | `compare`, 7 values | 17,728 | the verdicts and the next step |
   | `what-if`, 20 seeds | 93,580 | the differences |

   About half is indentation. The agents' shells cut output at 30,000 characters.
2. **The JSON says `agrees` where the text says "can't tell yet"** (finding 6), and
   almost no data can read "doesn't match". Four readings in three minutes of a week
   give `differs` on 3 of 7 values (ADR-0051, Context). The owner decided on 2026-12-21
   that such a value reads "can't tell yet", in JSON as in text.
3. **Advice that is refused when followed.** 85 of 345 examples in the model loader's
   errors are not accepted where the error points (finding 36, after PR #189).

### How little data misleads

ADR-0036 §5 reads silence as a fact: no event means none happened, and a state holds
until the next row. If the file ends inside a period, the rest of the period is read as
a line that stands still.

Measured: 40 weeks of five shifts, taken from the traces of the *correct* model of the
Try it line (weld 55 s, seeds 1001 to 1200), each cut after some hours and compared with
ten other runs of the same model, with the page's checks file. Every "doesn't match" is
then wrong, and at most 5 % of weeks should have one. "Wrong model" is the page's first
model (weld 45 s), which should be caught.

| Hours of the week in the file | Readings (median) | Correct model refused, today | with §2 | Wrong model caught, today | with §2 |
| --- | --- | --- | --- | --- | --- |
| 0.05 | 5 | 40 of 40 | 0 | 40 | 0 |
| 1 | 162 | 40 | 0 | 40 | 0 |
| 4 | 685 | 40 | 0 | 40 | 0 |
| 6 | 1,033 | 40 | 0 | 40 | 0 |
| 7 | 1,197 | 7 | 0 | 37 | 0 |
| 7.5 | 1,279 | 0 | 0 | 39 | 0 |
| 8 (one whole shift) | 1,372 | 0 | 0 | 11 | 11 |
| 12 | 2,040 | 1 | 0 | 11 | 40 |
| 20 | 3,370 | 0 | 0 | 11 | 22 |
| 38 | 6,439 | 0 | 0 | 35 | 40 |
| 40 (the whole week) | 6,786 | 0 | 0 | 40 | 40 |

Two things follow. **Counting readings is not enough:** with 1,033 readings, a file that
ends two hours early still refuses the correct model every time. And **a cut shift hides
as well as it accuses:** after 12 hours, leaving the cut shift out catches the wrong
model in 40 weeks instead of 11, because the cut shift only widened the interval.

What the table does not show: one line, one checks file, and cuts at the end only. The
zeros in 40 weeks do not prove a rate of zero.

## Decision

### 1. Shorter output

**Options.**

| | O1. A short document on request | O2. The short document as the default of `--format json` | O3. A field selector, `--fields a.b[*].c` |
| --- | --- | --- | --- |
| Breaks what 0.2 prints | no | every script that reads `--format json` | no |
| An agent finds it | in `describe` and in `--format`'s help | without looking | must know the document's shape first |
| New language to learn and to report errors in | no | no | yes, a third beside filters and metric selectors |

**O1**, and one change of default, for `describe` alone.

**`--format json-summary`** is a third value of the flag every command has. It prints one
JSON document on stdout: a fixed part of the full document.

- **A summary is a part, never a variation.** Every key has the full document's name,
  place and value, except `format`. Nothing is only in a summary, so an agent that needs
  more finds it at the same place in the full one.
- **Its size does not grow with the seeds.** It leaves out whatever is listed per
  replication, per shift or per stored file.
- Each entry of `metrics`, `checks` or `values` is on one line of its own. The document
  is still ordinary JSON, without the indentation, and a cut output keeps whole entries.

| Document | `format` | What it holds |
| --- | --- | --- |
| `run`, `store show` | `taktsim-result-summary/1` | `complete`, `stop_reason`, `experiment_id`, `unreported`; per metric `name`, `unit`, `over`; per value `labels`, `value`, and `accuracy` with `kind`, `reason` and the interval's `half_width` and `level`. A single run also has its `runs[0].run_id` and `seed` |
| `compare` | `taktsim-comparison-summary/1` | `passed`, `failed_because`, `counts`; `compared.id`, `complete` and `replications`; per value `metric`, `row`, `unit`, `verdict`, `reason`, both sides' `value`, the gap with its interval's ends, the threshold's `value`, `gap_beyond_threshold`, and the next step |
| `what-if` | `taktsim-what-if-summary/1` | both ids, `changes`, `counts`, `pairing.paired`; per value `metric`, `labels`, `unit`, `verdict`, both sides' `value`, the difference and `verdict_interval`; the targets |

On the measured week a summary of `run` is about 9 KB with 10, 20 or 200 seeds, and one
of `compare` about 3.3 KB (a prototype over today's documents; the code's own numbers go
in M21a's pull request).

The runs' own ids are left out of an experiment's summary on purpose, since a list per
seed grows without limit. `taktsim run <model> --seed 7 --format json-summary` gives one,
from the store, without running again.

`validate`, `render`, `trace query`, `store list` and `store remove` have nothing to
shorten: they print their usual document under either JSON value, as `describe` and
`schema` do (ADR-0047 §5). `trace query` keeps its `--limit`, which its help states
(finding 38).

**`--metric`**, which `what-if` has, comes to `run`, `store show` and `compare` with the
same grammar (ADR-0038 §6). It chooses rows, as the summary chooses keys. The two
combine, so M23 to M25 can add results per material, order and group without making
anyone read them all. It changes what is printed only: not the run, its id, the stored
bytes, or `passed` and the error rate of a comparison, which always cover every check.

**`describe` prints an index.** This is the one default that changes, because it is the
command an agent runs before it can know any option:

- `taktsim describe`: every command's name, purpose and example, the exit codes with
  their meaning, and how to ask for more. About 4 KB.
- `taktsim describe <command>`, such as `describe compare` or `describe trace query`:
  that command's arguments, exit codes, error and warning types and examples. Between 1
  and 8 KB. Result schemas are named, not copied in: `taktsim schema comparison`.
- `taktsim describe all`: everything in one document, each schema once. It is what
  `schemas/cli/describe.json` holds and what the CLI reference is made from.

The format becomes `taktsim-describe/2`. The keys of a command's entry stay, except that
`result_schema` is a name. Every example in `describe` that prints a result uses
`--format json-summary`, so an agent meets the short form first.

**stderr.** With `json-summary`, stderr carries only what the document does not: an
error when there is no document. No progress lines, and no warning or error that the
document already holds (findings 33 and 34). A shell that merges both streams then gets
one JSON document, or JSON Lines of errors. `--format json` stays as it is.

**Exit codes** are listed with their meaning in every command's `--help` (finding 4).

### 2. "Can't tell yet" in JSON

**The word.** A comparison's `verdict` gains `cannot_tell_yet`. It is written for exactly
the values whose text reads "can't tell yet", with a `reason`:

| `reason` | When | Does the comparison pass? |
| --- | --- | --- |
| `not_shown_within` | the gap's interval reaches beyond the threshold but does not lie wholly beyond it; today `agrees` with `shown_within_threshold: false` | yes, as the owner decided on 2026-12-06 ("Warning is enough") |
| `readings_fall_short` | no period is left once those the readings do not cover are left out (below) | no |
| `too_few_readings` | fewer than 10 readings are left (below) | no |

So `agrees` now always means shown within the threshold, and `shown_within_threshold`
goes, since the verdict says it. `counts` has one key per verdict word, `agrees`,
`cannot_tell_yet`, `differs` and `not_judged`; they no longer overlap and add up to the
number of values (finding 8). Two keys are new:

- `failed_because`: which of `differs`, `not_judged`, `readings_fall_short` and
  `too_few_readings` occur; empty when the comparison passed.
- `gap_beyond_threshold` on each value with a gap, for the text's "gap over the
  threshold" (finding 7).

Why the last two reasons fail: ADR-0036 §7 says that a declared check that could not be
judged never passes. A week with three minutes of data must not exit 0.

The document becomes **`taktsim-comparison/2`**, since a verdict word changes its meaning.

*Alternatives.* (a) A field beside `agrees`, such as `reads: cannot_tell_yet`: it keeps
format 1, and keeps two fields that contradict each other for an agent that reads only
one of them. (b) The new word only for almost no data: it does what the owner asked and
leaves `agrees` for the other values whose text says "can't tell yet". (c) `not_judged` with a new reason:
no new word, but the JSON and the text would then still differ. The break is cheapest in
0.3.0, before anyone outside the project reads these documents, and the version number
makes a reader of format 1 notice.

**When there is almost no data.** Two rules, for checks of the kinds `events` and `held`.
The other kinds already need their readings (ADR-0051, Options).

1. **A period the readings do not cover is left out.** ADR-0051 already finds the case:
   the compared time before the first reading, or after the last, is longer than the
   longest time between two readings. The period with that edge is then undefined, with
   the reason `readings_fall_short`, as a day without rows is (`no_rows`), for each of
   these checks. The other periods are judged as before. The test is made once, on the
   whole file; it is not repeated on what is left.
2. **Fewer than 10 readings are too few.** If the periods left hold fewer than 10
   readings of all checked signals together, none of these values is judged. This is for
   what rule 1 cannot see: a week with two readings, one at each end, or one a day.

Rule 1 needs no chosen number: the file shows how long it is silent while it is
recorded. The 10 in rule 2 is a choice, not a measurement. It counts all checked signals
together so that a line that makes few units but logs its states is still judged.

*Rejected:* a count alone (1,033 readings mislead, above); a share of covered time, such
as half (6 of 8 hours mislead); reading the missing time as the model's own value, which
would pull every verdict towards "matches".

**What it costs.** A line that really stopped before the end of the file is no longer
told from an export that ended: its last period is left out, and with only one period
compared, the check fails with "can't tell yet" instead of "doesn't match". The fix is a
reading at or after the end of the period, or periods by day or shift, and the message
says so. A slow line whose file holds only finished units needs ten of them. A
breakdown longer than the missing end still hides it (ADR-0051 §7).

**The text** keeps its words. Values without enough data stand under "Can't tell yet",
and the sentence of ADR-0051 §4 says which periods were left out instead of what was
assumed in them.

### 3. An error's example is accepted where the error points

**The rule**, for every error of exit code 1, the model loader's included: writing
`example` at `path` removes the error and causes no new one at or beside it. That is
what `error_examples.rs` already checks for the commands' own errors.

An example is therefore built from the model at hand: its own ids, its variants, a key
the entry does not have yet, a value within the limits the model states. The loader
knows the model where it reports the error, so the example is made there. In Rust,
`LoadError` carries it, and the fixed text in `LoadErrorKind` is only the fallback for a
place that takes any value of its type. That avoids a new field in each of its variants.

**Where no value at that place can help**, the error says what does, in a new optional
field of the diagnostic line, `fix`:

```json
{"action": "remove", "path": "observe[2]"}
{"action": "set", "path": "components[1].cycle_time", "value": "42s"}
```

`action` is `set` or `remove`, and paths are written as in `path`. `fix` is there exactly
when the remedy is not "write `example` at `path`": a repeated entry to delete, two
edges to merge (one `set`, with a `remove` in a list of two), a key that belongs in
another section. `fix` is a list in every case, applied in order.

By kind (85 today): 38 rule texts, 13 unknown keys, 18 fixed texts of the loader, 4
component references and 3 ambiguous values get an example from the model; 1 edge from a
component to itself, 6 repeated entries and the merges get a `fix`; 2 overrides (`--set`)
get a real path of the model. The loader does not know component types, so for a
reference the registry passes in which ids fit; if none does, the example is the entry
to add, as a `fix`.

The ignored test `every_model_error_example_is_accepted_where_it_points` applies `fix`
too, and is no longer ignored. Its by-hand list may not hold a loader error.

### 4. What the later records settle

This record fixes the forms. M21b and M21c each get a short record for the rest:

| Pull request | Settled here | Left to its own record |
| --- | --- | --- |
| M21a: findings 1 to 5, 33, 34, 38, 39 | §1 | none needed; it follows this one |
| M21b: findings 6 to 21, half of 14 | §2 | the fields of the next step (seeds, flags, dates), a warning's row, several what-ifs at once, `observe`'s names |
| M21c: findings 22 to 24, 26 to 29, 31, 32; the loader's examples | §3 | warnings for a model that cannot be meant, `render`, the store |

One rule binds M21b now: advice names a command's arguments as a list, and the program
accepts them when they are followed.

### 5. The order of v0.3 (note on ADR-0050)

Order lists (M24) come before stations that act together (M25), and the agent interface
(M21) before both. The owner decided it on 2026-12-21 (PR #187); ADR-0050, Decision 3,
gets the dated note in this pull request.

## Acceptance criteria (spec §11, row "v0.3 Lines")

| # | Criterion | Proven in |
| --- | --- | --- |
| C13 | A summary holds exactly the stated keys of the full document, with the same values, and its size does not depend on the number of seeds | M21a |
| C14 | `describe`, `describe <command>` for every command, and the summaries of the tutorial's results each print fewer than 30,000 characters; `describe <command>` is exactly that command's entry in `describe all` | M21a |
| C15 | With `json-summary`, stdout and stderr merged parse as one JSON document, or as JSON Lines when there is no document | M21a |
| C16 | Every value of a comparison has the same verdict in JSON and text. On files cut at the end, a correct model is refused in no more than the stated share of comparisons, and a wrong one is still found on the periods left | M21b |
| C17 | Advice on more data, followed as given, is accepted by the command it names | M21b |
| C18 | Every error example of exit code 1, or its `fix`, removes the error where it points | M21c |

C16's test uses the 40 weeks above with their seeds fixed in the test.

## Consequences

- An agent's first call returns about 4 KB instead of 162 KB, and a run of any number of
  seeds fits on its screen.
- **Breaking in 0.3.0**, for the changelog: `describe` without an argument prints the
  index; `taktsim-describe/2`; `taktsim-comparison/2` with the verdict word, `counts`
  and without `shown_within_threshold`; a comparison whose readings fall short changes
  its verdicts and may change its exit code between 0 and 5, in either direction; in
  Rust, `LoadError`, `Diagnostic`, `Counts` and `CheckEntry` change fields.
- `error_rate.assumes` says that periods the readings do not cover are left out.
- Existing tests with files of one to nine rows meet rule 2. Where such a test is about
  something else, its file gets more rows; where it is about few data, it expects the
  new verdict. The pull request lists each. ADR-0051's tests of its first two blind
  spots now expect "can't tell yet"; the third stays.
- No engine, model format, trace, run id or stored result changes. A comparison is not
  stored, so no old document has to be read.

## One-way doors

| Decision | Who it touches | Reversing costs |
| --- | --- | --- |
| `--format json-summary`, the three summary formats and their keys | agents and scripts | a deprecation; keys can be added, not removed |
| `describe`'s index as the default, `describe <command>`, `describe all`, `taktsim-describe/2` | every agent's first call | another break of the first call |
| `cannot_tell_yet`, its three reasons, `failed_because`, `gap_beyond_threshold`, `counts` without overlap | every reader of a comparison | `taktsim-comparison/3` |
| The two rules on few data, the number 10, and that they fail the check | everyone who relies on exit code 5 | verdicts change again for the same files |
| `fix` on a diagnostic line, and the rule for `example` | agents that repair models | a promise withdrawn |
| `--metric` on `run`, `store show` and `compare` | scripts | a deprecation |

## Questions for the owner

1. **Should a check with too little data fail?** Recommended: yes, exit code 5, with
   "can't tell yet" as its reason. Otherwise three minutes of data could pass a model.
   Values that have enough data but too wide a range keep passing with a warning, as
   you decided on 2026-12-06.
2. **When is it too little?** Recommended: a shift or day the file stops in the middle of
   is left out, and fewer than 10 readings in all are too few. The cost: a line that
   really stopped early reads "can't tell yet" instead of "doesn't match" until the file
   has a reading at the end of the shift.
3. **Is the short output asked for, or the default?** Recommended: asked for, with
   `--format json-summary`; only `describe` becomes short by itself. The alternative,
   short by default, saves an agent one step and breaks every script that reads the JSON.
4. **May 0.3 change the JSON of `compare`, once?** Recommended: yes, so that every value
   that reads "can't tell yet" in the text says so in the JSON. The alternative is to use
   the word only for too little data, and leave `agrees` for the others.

## Evidence

The table in "How little data misleads" comes from a script over the 0.2.1 release
build. It joins this pull request as `benchmarks/statistics/adr-0052/` with its output
in the last commit before merging, because files there start the full CI, which waits for
the 0.2.1 release.

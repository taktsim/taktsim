# ADR-0044: The agent tutorial, its walk-through and the CLI reference

- Status: accepted (2026-12-08, PR #149), by review; Context, §1 step 7, §3, §4,
  "Issues the tutorial meets" and Consequences brought in line with ADR-0045 (the
  metrics in `describe`), 2026-12-08, PR #157;
  version numbers after v0.2 amended by ADR-0050 (Calibrate is v0.4, Optimize v0.5,
  Plant v0.6; each was one lower when this was written)
- Date: 2026-12-08
- Blocks: M19's code (the tutorial, the walk-through, the CLI reference); M20's release
  notes point to the tutorial
- Amends: ADR-0019 §1 (where the CLI reference lives and how it is made fresh)
- Spec: §2 principles 1 and 2, §5 (the agent contract), §9 (documentation: "the CLI
  reference generated from `describe`"), §11 (v0.2, B1); ADR-0019 answer 6 and its
  amendment of 2026-12-05; ADR-0036, ADR-0037 §10, ADR-0038, ADR-0042, ADR-0043

## Why acceptance by review

Every decision here is an engineering one (CLAUDE.md, "Roles"): where pages and data
live, how a test reads them, what the agent is given. None touches scope, money or a
design principle. The nightly run with a real language model, which needs a key and a
budget, stays the owner's (ADR-0019, amendment of 2026-12-05): this ADR builds only the
hook it will use.

## Context

v0.2's criterion B1 reads: "An agent completes the tutorial from the CLI alone, starting
from `describe`, in an automated test; the tutorial ends with a model that `compare`
passes against a CSV of measured data and with a what-if answered by a difference and its
accuracy." The roadmap's M19 adds three things:

- the tutorial: from a description of a line and a CSV of measurements to a model that
  `compare` passes, through `describe`, `schema`, `validate`, `render`, `run`,
  `trace query` and `compare`, fitted on one part of the data and checked on another, and
  ending with a what-if;
- a scripted walk-through on every pull request that uses only the commands, flags and
  schemas it reads from `describe`, and fails when one is missing;
- the CLI reference in the docs, generated from `describe`.

What exists: `crates/taktsim-cli/tests/walkthrough.rs` (M7, extended in M14) already
walks `validate`, `run`, `trace query`, `render` and `store` while reading every word
from `describe`. It knows nothing of `compare`, `what-if` or measured data, and no page
of the docs tells its story. `docs/try-it.md` steps 14 to 16 show `compare` and
`what-if` to the owner, one feature per step, on data made from a known model
(`benchmarks/compare/try-it/week.csv`, recorded by `the_try_it_week_is_recorded`;
corrected 2026-12-10, PR #171: the page is now tour steps 4 and 5, and the data
`benchmarks/try-it/measured-week/week.csv`).

The v0.2 reality check (PR #126) is the one run of an agent on real data so far. Its
points 1 to 11 are issues #132 to #139 and #140 (fixed by ADR-0042). Another session
fixes #132 to #139; this ADR does not. One of them, #133 (the metric names are not in
`taktsim schema checks`), would stop a walk-through that may read only `describe` and
the schemas. Until it is fixed, the walk-through learns the names where an agent can
today: from the error `checks.not_comparable`, whose `allowed` lists them (§3).
*Since ADR-0045 (PR #147), `describe` lists the metrics, and the walk-through reads them
there.*

## Decisions

### 1. The tutorial is one page, `docs/tutorial.md`

A new part "Tutorial" in `docs/SUMMARY.md`, after the welcome page, holds one page:
"The agent tutorial". It is written for an agent and for a person alike: plain steps,
each with the command, the files it needs and what to read in the output. It uses the
CLI only. The tutorial of spec §9 in Rust and Python waits for the bindings (moved out of
v0.2 by the owner, 2026-12-05) and is not this page.

Its steps:

1. **What the commands are:** `taktsim describe`, and what to read in it (purpose,
   arguments, input schemas, exit codes, warnings, example).
2. **The line:** the description in `benchmarks/tutorial/line.md` (§2), read as a person
   would hand it over.
3. **What a model looks like:** `taktsim schema model`, then the schema of each
   component type the description needs.
4. **The first model:** written from the description's datasheet values, checked with
   `validate`; a mistake made on purpose and fixed from the error's path and example.
5. **Is it my line?** `render`, the Mermaid diagram a person checks.
6. **Run it:** ten seeds, the result with its accuracy, and `trace query` to see one
   breakdown happen.
7. **Fit, on the first two weeks:** a checks file written from `schema checks`, its
   metric names read from `describe`'s `metrics` (ADR-0045); `compare` fails and
   names the values that differ; the model is fixed from what the comparison and the
   data say, not by trying values.
8. **Check, on the next two weeks:** the same model, its start moved with `--set`,
   compared with data it was not fitted on. It passes, with what the data cannot show
   stated.
9. **A what-if:** one change (a bigger buffer), two runs paired by seed, the difference
   with its 95 % interval and its verdict. Comparing many designs at once waits for
   `experiment` in v0.5.
10. **What it did not check:** what the model leaves out and the data cannot show, and
    a pointer to the brick line of the reality check as the same path on real data.

Every file the tutorial writes is a fenced block on the page whose first line is a
comment naming it (`# line.yaml`, `# line.checks.yaml`). The page is the one source of
those files: the walk-through (§3) reads them from it, so a page that drifts from the
product fails a test.

### 2. The line and its data: synthetic, from a known plant

The data are made by taktsim, not taken from a plant, so the walk-through is fast,
offline and exact. The real brick line (`benchmarks/reality-check/`) is the tutorial's
last step, in prose: the same commands on real data, with what a real plant adds (shifts
that vary, codes that mean two things, a model value held constant).

- **The line** (`benchmarks/tutorial/line.md`): a feeder that fetches one blank at a
  time (a Source in front of the press, which holds its blank while the press is busy,
  ADR-0022 S2), a press that breaks down, a buffer of 8 parts and a packing station, on
  one day shift (06:00 to 14:00, Monday to Friday, a break from 10:00 to 10:30), with
  each machine's datasheet values. It is as small as a line can be and still need a
  calendar, a breakdown and a buffer. `line.md` describes the feeder as the model
  behaves, so an agent given only `task.md` builds the same line.
- **The plant** differs from the datasheet in one value: the packing station takes about
  50 s a part, not the datasheet's 40 s. The fit step finds it from the data (the
  station's busy share of the shift times the shift length, over the parts packed), not
  by trying values.
- **The data:** two CSV files in `benchmarks/tutorial/`, in ADR-0017's observation format
  with a known offset (+01:00): `fit-weeks.csv` (2 to 13 March 2026) and
  `check-weeks.csv` (16 to 27 March 2026). Each holds the good parts with their lead
  times and the state codes of the press and the packing station. Each is one run of the
  plant over its two weeks, with its own seed.
- **How they are made:** a test, `the_tutorial_data_is_recorded`, runs the page's fixed
  model (the plant) and writes the rows with the helper that made the Try it week
  (`crates/taktsim-run/tests/support/observations.rs`). It fails when a committed file
  differs from what it writes, and `TAKTSIM_RECORD=1` writes them again after an
  intended engine change, as for `week.csv`.

### 3. The walk-through follows the page, reading only `describe`

`crates/taktsim-cli/tests/tutorial.rs` runs in the ordinary test job on every target.
It is the scripted walk-through of ADR-0019 answer 6 for the whole tutorial:

- **It starts from `describe`, and nothing else.** Every command, flag and schema type it
  uses is found in `describe`'s output by the words of its purpose or help, as
  `walkthrough.rs` does. A word that is missing fails the test with that word. The
  helpers move from `walkthrough.rs` into `tests/support/manual.rs`, shared by both.
- **It writes the page's files** (§1) and runs the page's steps in order: `schema`,
  `validate` (the page's mistake refused with exit 1 at its path, and fixed from the
  error's example), `render`, `run`, `trace query`, `compare` on the fit weeks (exit 5,
  and the packing station's busy and starved shares the values that differ), the fixed
  model, `compare` on the fit weeks and on the check weeks (exit 0), and the what-if.
- **It derives the fix, not only replays it.** From the failing comparison's JSON it
  reads the measured busy share and throughput of the packing station and computes the
  packing time (50 s); `fitted.yaml` must be `line.yaml` with that one value changed,
  and `validate line.yaml --set components.pack.cycle_time.mean=50s` must return the
  same model.
- **It learns the metric names from `describe`** (ADR-0045): the checks schema's
  `metric` points to `describe`, and each metric of the page's checks file must be a
  comparable kind of `describe`'s `metrics`, in a listed form, of a component whose type
  the kind takes. (Before ADR-0045 it read them from the error `checks.not_comparable`.)
- **Every `taktsim` line on the page** names a command of `describe` and only flags that
  command lists. A rename in the CLI that the page does not follow fails the test.
- **The output lines the page shows** are among the lines printed, as in the Try it test
  of step 14.
- It takes about 26 s in a debug build: four experiments of ten seeds of two weeks of
  a four-station line, each run once as text and once as JSON.

`walkthrough.rs` stays: it covers the store and trace paging, which the tutorial needs
only once.

### 4. The CLI reference is a committed page, `docs/cli-reference.md`, made by a test

ADR-0019 §1 says "a CLI reference in the docs is generated from it". It is:

- **One page,** `docs/cli-reference.md`, in the "Reference" part of `docs/SUMMARY.md`.
  It opens with the exit codes and their meanings, then the metrics (`describe`'s
  `metrics`, ADR-0045: forms, the types each takes, unit, comparable), then has one
  section per command in
  `describe`'s order: its purpose, what it writes, whether it is long-running and its
  budget, its arguments (a table of name, type, required, default, allowed values,
  help), its input schemas, its exit codes with their error types, its warning types, and
  its example. A first line says that the page is generated and from what.
- **Made by a test,** `the_cli_reference_is_fresh` in `crates/taktsim-cli/tests/`, which
  runs `taktsim describe`, renders the page and compares it with the committed file;
  `TAKTSIM_RECORD=1` writes it. The rendering is test code, not part of the binary:
  `describe` stays the one interface (it always prints JSON, ADR-0019 answer 2), and no
  command or flag is added.
- **No new gate file.** The freshness check is a cargo test in the ordinary job, like
  `the_try_it_week_is_recorded`; `.github/` is untouched.

One gate file must still learn of the two pages. `ci/changes.sh` skips the Rust gates
for a pull request that changes only files under `docs/`, except the pages that tests
read. `docs/tutorial.md` and `docs/cli-reference.md` join that list, so that a pull
request editing only the tutorial still runs its walk-through. That is a tightening, but
`ci/` is the owner's to approve (CODEOWNERS), so it is its own small pull request; until
it merges, a docs-only change to either page can leave `main` failing for the next pull
request.

### 5. The hook for the nightly run: the task, as a file

`benchmarks/tutorial/task.md` is what an agent is given: that it has the `taktsim`
command and nothing else, the line's description, the two CSV files, what to build, what
to check, and the what-if to answer, with what its report must hold. The owner's try-it
session gives this file to a new agent session; a nightly run with a real model, when the
owner sets a key and a budget, will give it the same file and keep the transcript. No
workflow is added now.

### 6. Try it

`docs/try-it.md` gains step 19, "Give an agent the tutorial's task": the four files of
`benchmarks/tutorial/`, a new agent session given `task.md`, and what to watch for
(where the agent got stuck, which error or warning it misread, whether it fitted on one
part and checked on the other). "Tell us" becomes step 20.

## Issues the tutorial meets

Issues #132 to #139 are fixed by another session. The page names each where it bites,
and the tutorial's pull request rebases onto their fixes as they land, rewriting the
output lines they change:

- **#132** (each component's schema carries every component's definitions, about
  44 kB) and **#133** (the metric names are not in `schema checks`): fixed by ADR-0045
  (PR #147). The page's notes on them are gone; step 7 and the walk-through read the
  names from `describe`.
- **#137** (large traces written without warning): step 9 says each experiment keeps
  about 40 MB, and how to free it.
- **#138** ("over 1 shifts") shows only with one shift, which the tutorial does not
  compare. **#134**, **#135**, **#136** and **#139** do not show in its output: its
  checks need no code shared by two states, and it runs ten seeds.

Three findings from writing it, filed as #150, #151 and #152: `compare`'s text output
prints every state code that is zero on both sides and every shift's row, about 150 lines
for the page's three checks, where the page shows four; the `set.syntax` error for an
unquoted date offers `'2026-10-26'`, a date without a time, as the example for a
date-time (fixed by PR #154); and the `assumes` of a comparison is only in its JSON.

## Tests

| Test | Kind | What it shows |
| --- | --- | --- |
| `the_tutorial_uses_only_describe` | walk-through | §3, the whole tutorial from `describe`: every word looked up, the page's files and commands, its output lines |
| `every_tutorial_command_is_in_describe` | contract | every `taktsim` line on the page names a command and flags of `describe` |
| `the_tutorial_data_is_recorded` | recorded data | §2: the committed CSV files are those the plant writes |
| `the_cli_reference_is_fresh` | freshness | §4: the committed page is the one `describe` gives |
| `the_cli_reference_names_every_command_and_flag` | contract | §4: every command of `describe` has its section, every flag its row |
| `walkthrough_uses_only_describe` | walk-through | unchanged, on the shared helpers |

## Consequences

- B1 is proven by a test on every pull request, on every target.
- The tutorial cannot drift from the product: its files, commands and output lines are
  read by the test.
- The CLI reference is fresh by construction, at the cost of one more recorded file to
  write again when `describe` changes (`TAKTSIM_RECORD=1`).
- The tutorial's numbers depend on the engine and on `compare`'s rule over shifts. An
  intended change to either rewrites the data or the page's output lines, through the
  recorded tests, in the same pull request.
- The walk-through reads the metric names from `describe` (ADR-0045), as an agent
  does; a metric renamed there fails it.

## Amendments

- **ADR-0019 §1:** the CLI reference is `docs/cli-reference.md`, rendered from
  `describe`'s output by a test and kept fresh by it (§4).

## One-way doors

None of these is hard to reverse: no format, hash, public interface or error name
changes, and nothing ships before the v0.2 release. Pages, data and test files are cheap
to move; the lasting commitment is the page's form, which the data and the tests read.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| The tutorial's files are the page's named blocks; the data are recorded from the page's plant | the page's form, and every engine change that alters a trace (rewrites the data) | cheap: a test and a page | `the_tutorial_uses_only_describe`, `the_tutorial_data_is_recorded` |
| `docs/cli-reference.md`, generated by a test | links into the docs | cheap: a page | `the_cli_reference_is_fresh` |
| `benchmarks/tutorial/task.md` as the task of the owner's session and the future nightly | the nightly run's input | cheap: a file | none; read by a person |

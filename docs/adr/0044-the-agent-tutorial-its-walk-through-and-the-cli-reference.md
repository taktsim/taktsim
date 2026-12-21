# ADR-0044: The agent tutorial, its walk-through and the CLI reference

- Status: accepted (2026-12-08, PR #149), by review; condensed 2026-12-21
- Changed since by ADR-0045 (the metric names are in `describe`) and ADR-0050 (version numbers);
  the text below is what holds now
- Full text: `git show c6c70f4:docs/adr/0044-the-agent-tutorial-its-walk-through-and-the-cli-reference.md`

Code and other records cite the section numbers, so they stay as they were.

## Context

Criterion B1: an agent completes the tutorial from the CLI alone, starting from `describe`, in an
automated test, ending with a model that `compare` passes and a what-if.

## Decision

### 1. The tutorial is one page, `docs/tutorial.md`

For an agent and a person alike, CLI only: `describe`, schemas, a first model with a mistake fixed
from its error, `render`, `run`, a fit on two weeks of data, a check on two other weeks, a
what-if, and what was not checked.

**The page is the one source of its files.** Each is a fenced block whose first line is a comment
naming it, and the test reads them from there.

### 2. The line and its data are synthetic

Real plant data are only pointed to (`benchmarks/reality-check/`), so the test is fast, offline and
exact. `benchmarks/tutorial/` holds the line's description and two CSV files, written from a known
plant that differs from the datasheet in one value, the packing time. The test
`the_tutorial_data_is_recorded` fails when they differ from what the plant writes;
`TAKTSIM_RECORD=1` writes them again after an intended engine change.

### 3. The walk-through follows the page, reading only `describe`

`crates/taktsim-cli/tests/tutorial.rs`, in the ordinary test job on every target:

- it finds every command, flag, schema and metric in `describe`, and fails naming the word that is
  missing;
- it runs the page's steps and checks the exit codes and the output lines the page shows;
- it **computes** the corrected packing time from the failed comparison instead of replaying it;
- every `taktsim` line on the page must name a command and flags of `describe`.

### 4. The CLI reference is a committed page, `docs/cli-reference.md`, made by a test

`the_cli_reference_is_fresh` renders it from `describe` and compares; `TAKTSIM_RECORD=1` writes it.
The rendering is test code, so no command was added. `ci/changes.sh` runs the Rust gates when
either page changes.

### 5. The task, as a file

`benchmarks/tutorial/task.md` is what an agent is given, by the owner or by a later nightly run
with a real model. That run needs a key and a budget, so it is the owner's (ADR-0019).

### 6. Try it

The Try it pages offer the task to the owner.

## Hard to reverse

Nothing: pages, data and tests are cheap to change. The page's form is what the tests rely on.

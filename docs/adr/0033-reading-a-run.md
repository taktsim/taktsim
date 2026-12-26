# ADR-0033: Reading a run

- Status: accepted (2026-12-06, PR #105), by review; condensed 2026-12-21
- Changed since by PR #108 (details of §6 and §7), ADR-0035, ADR-0037, ADR-0039 and ADR-0041
  (message and state names), ADR-0047 (exit codes), ADR-0053 (§5, the dotted arrow) and
  issues #137 (§7, disk space) and #181 (§6, the id over one run; from v0.3 also §5, §6 and §7: calendars and times per
  variant in the diagram, the store's place, selection, dry run, what is missing), and in
  v0.4 §2 (what a record says), ADR-0068 (§2, `person` and `station`) and ADR-0069 (§2, `piece`); the text below is what holds now
- Full text, with the measurements and tests: `git show c6c70f4:docs/adr/0033-reading-a-run.md`

Code and other records cite the section numbers and labels, so they stay as they were.

## Context

v0.1 ran a model and printed a result. To read one replication's value, look into a trace
or clean up a store, an agent had to open files itself.

## Decision

### 1. Where the logic lives

Every command is a function of `taktsim-run`. A domain names its messages
(`Domain::MESSAGES`, `message_name`), and a type names the parameters a diagram shows
(`SUMMARY`). `describe` lists nested commands by their full name, such as `trace query`.

### 2. `trace query`: what a filter can name

- A filter is a condition in the expression language over one record's fields: `index`,
  `kind`, `time`, `component`, `from`, `seq`, `item`, `age`, `how`, `message`, `state`,
  `variant`, `order`, `person`, `station`, `piece`.
- It is checked against the run's stored model before the trace is opened.
- **Only what the record itself says.** `item` is the unit it moves or its message names, if
  it names one: `dispatch_decision` and the `pieces` of a Split name several. `variant`
  stands where a unit arrives and at a changeover, `order` where a unit is released.
  Repeating them later would read every page from the start of the trace. Both also stand
  in the notes at the start that list the names. The variants in `offer_of`,
  `setup_wanted`, `setup_together` and `machine_state` are not given. `person` and `station` stand where a
  person of a group begins to walk, work or rest (ADR-0068 §6), and `piece` where one of an Equipment is
  held, on its way back or free (ADR-0069 §6), with the unit that has it as `item`. Both count from 1. A model without variants, orders, people or equipment has
  no such field, and a refusal lists only the fields the model has.
- `age` counts from the item's creation, so it is not `lead_time`.
- **U2.** A field a record lacks is unknown, in three-valued logic, so
  `kind == 'note' or item == 5` finds every note too.
- An error gives line, column and an example that type-checks.

### 3. The page and the cursor

- `--limit` is 1 to 10,000, default 100. `taktsim-trace-page/1` holds matching records in
  trace order. Read one after another, the pages hold every match exactly once.
- The cursor is opaque and bound to the run, the filter and its position; the limit may
  change between pages. `next_cursor` is there exactly when the scan stopped early.
- `age` is printed only when the filter names it, because it makes a page read from the
  start of the trace. On the largest reference trace the deepest such page took 50 ms, so
  there is no index. Measure again with
  `cargo run --release -p taktsim-run --example paging -- <model>`.
- A trace in another format than this build's is refused, not guessed at.

### 4. Each replication's value

Every value of an experiment carries `per_replication.values`, one entry per counted run in
the order of `runs`, `null` where undefined, and its accuracy. The mean and interval can be
recomputed from them. A single run has none. **O3:** a stored experiment from before this
is compared, then replaced with the same numbers; no other document is ever overwritten.

### 5. `render`

A Mermaid flowchart, `taktsim-diagram/1`: a node per component with the parameters its
type names, the shape from its ports, and edges with their condition, rule or share. Where
several edges leave a component they are numbered. A list of mappings, such as a
calendar's shifts, has one line per entry. A component that a parameter names, such as
`rework_to`, gets a dotted arrow (ADR-0053's repair bench). It depends on the system
alone, not on the seed or horizon. SVG would need a layout engine and can come later as a
flag.

### 6. Listing, showing and removing

- An experiment's runs are those it counts and its warm-up pilot's.
- `store list` (`taktsim-store-listing/1`) shows experiments, and only the runs that belong
  to none. It is sorted by model name, model hash, seed (runs) and id, and states no
  time, so two copies of a store list the same but for `store`, the absolute path of
  each. `exists` is false where there is no store, with the warning `store.none_here`;
  the exit code stays 0. `runs_missing` counts an experiment's runs whose directory is
  gone. An entry that does not read is listed as `unreadable`.
- `store show` prints the stored bytes.
- **R1.** `store remove` removes what is named. A run that belongs to an experiment is
  refused unless the experiment is named too. An experiment takes the runs it shares with
  no other. It is all or nothing for the whole call: check, move into `tmp/` with documents
  first, delete; a failed move is rolled back.
- **By selection**: `--loose` takes every run that belongs to no experiment, `--model-hash`
  every experiment and run of one model, both together that model's loose runs. They take
  what `store list` shows, beside any id named. Nothing selected is no error. While an
  experiment's document does not read, a selection is refused
  (`store.unreadable_experiment`, exit 7): its runs would look loose. `--dry-run` prints
  the same document, `dry_run: true`, and removes nothing.
- Nothing is ever removed on its own. A removed run is computed again with the same bytes.
- An experiment id over one stored run, for which no document can ever exist, is taken as
  that run by `store show`, `store remove`, `compare` and `what-if`. `trace query` refuses
  it and names the run.
- The store has no lock: a removal beside a running experiment can leave a document whose
  run is gone. It still reads. The runs of an experiment still running are loose, so
  `--loose` is not for a store in use; its help says so.

### 7. Runs without traces

- `run --no-traces` keeps the result and drops the trace. The result is the same byte for
  byte, and its stream hash proves a regenerated trace. The flag never removes a trace
  that is already stored.
- **W1.** It is refused when the warm-up is detected (`{detect: mser5}`), because those runs
  are folded again from their traces; the fix is a fixed warm-up. A run that delivered
  nothing and ended with parts inside keeps its trace, because its result needs it.
- The result names a trace file either way, so `store show` warns when the store lacks it
  (`store.traces_missing`), and `run` says so in the progress line `run.traces_missing`.
- The metrics are read from the trace, so a run without traces still writes one to `tmp/` and
  deletes it once it is folded, before the run waits to be committed. About 4 GiB of them exist
  at once at most, by the size of the first run's (ADR-0025 §8), or one trace if it alone is
  larger.
- A call that keeps its traces says `run.large_traces` once, when they may take 1 GiB or more in
  the store. No model states its trace's size beforehand, so the first run a call computes gives
  it, and the warning comes before the others start (for one run, after it). It names
  `--no-traces`, or a fixed warm-up where W1 refuses that. It stops nothing. In Rust,
  `run_with_early_warnings` hands it over while the call runs; `run` returns it at the end.
- `--no-reuse` gives a trace back after comparing the run. Nothing else does, and
  `trace query` names that command.

### 8. Errors and exit codes

- `trace.filter`, `trace.cursor`, `trace.not_kept`, `store.unknown_id`,
  `store.run_in_experiment` and `run.no_traces_with_detected_warm_up` exit 1.
- `trace.format` and `trace.read` exit 7, since nothing ran and a file could not be read.
- `store.unknown_id` serves every command that takes an id.

### 9. Tests that hold it

`pages_hold_every_match_once_in_order`, `a_missing_field_is_unknown`,
`per_replication_gives_the_value_and_interval`, `no_traces_gives_the_same_result_bytes`,
`a_failed_move_is_rolled_back`, `a_removed_run_runs_again_to_the_same_bytes`, and a
snapshot of every reference model's page and diagram.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §2 unknown fields | skipping a record that lacks a field | `or` would miss records a reader expects |
| §3 an opaque cursor | a plain index | an edited or misused one would silently give another set |
| §4 values in the document | reading them from each run | wrong after a warm-up, whose window is the experiment's |
| §6 R1 | removing an experiment with its run | an agent could lose what it did not name |
| §6 `exists: false` | exit 1 for a store that is not there | a script that lists before the first run would break |
| §6 a selection | a filter language | two flags cover what users met; more can come |
| §7 `--no-traces` | removing traces afterwards | the disk fills during the run |
| §7 | asking the system how much disk is free | needs a new dependency; the warning comes early enough to act on |
| §7 W1 | extra files that keep the folds | a store format before anyone needs it; it can still come |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The commands, flags, error names and exit codes | semver major |
| The filter's fields, message names and the unknown rule | every saved filter, silently |
| `taktsim-trace-page/1`, `-diagram/1`, `-store-listing/1`, `-removal/1` | new formats |
| `per_replication` and its order | a result format change |
| The removal rules, and a result that does not depend on whether its trace is kept | what an agent may lose; a store rule |
| `Domain::MESSAGES`, `message_name`, `SUMMARY` | every package |

# ADR-0024: CLI `validate` and `run`, the result document and the run store

- Status: accepted (2026-11-30), by the owner; condensed 2026-12-21
- Changed since by ADR-0025 (§3, `observables`), ADR-0028 (§3, §9), ADR-0033 (§3, §8, §10),
  ADR-0034 (§5), ADR-0036 (§3), ADR-0037 (§3), ADR-0038 (§3, §9, §10), ADR-0045 (§10),
  ADR-0047 (§1, §9), ADR-0049 (§8), issue #181 (§8) and, from v0.3, ADR-0052 (§9, §10) and
  ADR-0056 (§3), ADR-0069 (§3), and the removal of `python/` (§1; owner, 2026-12-23); the text
  below is what holds now
- Full text, with the options, questions, disagreements and tests:
  `git show 33f4d47:docs/adr/0024-cli-validate-run-and-result-format.md`

Code and other records cite the section numbers and a few labels (questions 16 and 17,
disagreement 15), so they stay as they were.

## Context

`validate` and `run` are where people and agents first run a real line and get a typed result.
The result document is the expensive decision: every later command reads it. Nothing in it is
shaped around a machine or a confidence interval, so another domain or another kind of error
fits.

## Decision

### 1. Where the logic lives

In the library crate `taktsim-run`, generic over `Domain`, so that every client calls
the same code. Only parsing arguments and rendering stay in the binary. The crates depend in
the order units, core, model and trace, components, run, then cli; `taktsim-run`
also uses `taktsim-stats` and, with only its `csv` feature, `taktsim-adapters` (ADR-0036 §2).

A failure has a class: `Invalid` (exit 1), `RunFailed` (2), `Io` (7) or `Internal` (101,
ADR-0047 §4).

`replay_stored` replays a stored run and also checks what replay itself does not: the stored
model against the header's hashes, the running package's version against `provenance`, the
result against the id it is filed under, and the stream hash, records and events against what
the result states. There is no `replay` command.

### 2. Parser and how result types get a schema

`clap` with derive, default features off. No `serde` or `schemars` in the shipped binary:
result types use `taktsim_model`'s own `Record` and `Encode`, so reader and schema have one
definition (ADR-0020 §11). `Record::OPEN` marks a type whose reader ignores unknown keys:
result documents are open, model files stay closed.

### 3. The result document

One document for every run, `taktsim-result/1`, stored and printed byte for byte the same.
Keys sort, line ends are `\n`, and it holds no time of day, host name or absolute path.
`provenance.platform` is the only field that differs across targets. **Reader rule: ignore
unknown keys.**

| Field | Rule |
| --- | --- |
| `format` | a new major number only for a breaking change |
| `metrics[].name`, `unit` | open strings; `unit` is required |
| `metrics[].over` | `{from, to}` for a window, `{at}` for a reading at one time |
| `metrics[].observables` | every declared text this metric answers, sorted; left out when empty |
| `metrics[].values` | a list, each value with its own `accuracy` (§4); rows are told apart by `labels`. A value is a number or a boolean, since ADR-0015 lets an observable be yes or no. In an experiment's document it carries `per_replication` (ADR-0033 §4) |
| `runs` | at least one. `seed` is absent if the run has none; `run_id` and `trace` if it was not kept (§8). `trace` describes the trace whether or not the store holds its file (ADR-0033 §7) |
| `experiment_id` | present exactly when every entry of `runs` has a `run_id` |
| `complete`, `runs[].complete` | **the only field a reader uses to decide.** `false`: cut short; the numbers hold only for the stated `over` and must not be compared with a complete result |
| `stop_reason`, `runs[].stop_reason` | an open word that says why; `complete` says what follows |
| `provenance` | engine, package, both versions, `model_hash`, `system_hash`, platform and `seeds` (empty allowed). `compare` refuses a result without it (ADR-0036 §10) |
| `unreported` | what the model declares and this result does not hold, with a reason. Required, empty allowed: each declared observable is in some metric's `observables` or here |
| `shifts` | only for a model with a calendar (ADR-0037 §8) |

**How a run ends.** Core's `Idle` says only that no events are left, so `taktsim-run` reads it
together with the items alive and with whether a wait that never ends is pending:

| Core's outcome | Items alive | `stop_reason` | `complete` | Exit |
| --- | --- | --- | --- | --- |
| `Horizon` | any | `horizon` | `true` | 0 |
| `Idle`, with a wait past the end of the clock | any | `horizon` | `true` | 0 |
| `Idle`, without one | 0 | `drained` | `true` | 0 |
| `Idle`, without one, in a model with orders (ADR-0056 §2) | above 0 | `standstill` | `true` | 0 |
| `Idle`, without one, otherwise | above 0 | error `run.stalled` | | 2 |
| any, once part of the line waits for ever for equipment (ADR-0069 §5); not the `standstill` above, which is a result | above 0 | error `run.standstill` | | 2 |
| `EventLimit` | any | `event_limit` | `false` | 3 |
| `Cancelled` | any | `cancelled` | `false` | 4 |
| `RunFailure::ClockStopped` | any | error `run.clock_stopped` | | 2 |
| `RunFailure::TooManyItems` (ADR-0028) | above 1,000,000 | error `run.too_many_items` | | 2 |

- **A wait past the end of the clock is not a stall** (question 17). ADR-0022 §6 lets a wait
  that would end after about 584 years never end, so that whether a model runs does not depend
  on its seed. Such a run reached its horizon. The component that drops the wait says so on
  `ClockEnd` (`Wiring::clock_end`), and `RunReport::wait_never_ends` carries it out; a type
  added with `Registry::with` must do the same. Limit: in such a run a lost wake-up elsewhere
  reads as the horizon.
- **A stall is a failure** in a model without orders: in the standard catalog items left with no
  event then mean a lost wake-up or a broken type. A line with orders may come to rest, so there a
  lost wake-up reads as a result; the text says how many units are left. The word `stalled` is reserved for stalls that belong to a model,
  such as an Assembly that waits for an empty Store; the ADR of those components decides.
- **A clock that stops moving** (one component addressed more than 1,000,000 events to itself
  at one instant) and **too many items alive** are errors of their own, with an example at the
  component's entry.
- `idle` is not a word of the result, because it is a machine's state.

**The horizon.** `run --horizon` goes through `Model::with_horizon` before hashing, so the
stored model, its hash and the trace header all describe the run. `--set <path>=<value>`
follows the same rule (ADR-0038 §7): an override and the same edit in the file give one run
id.

**The counts.** `created(<id>)`, `delivered(<id>)`, `scrapped(<id>)`, `consumed(<id>)` and
`items_alive`, unit `items`, come from one fold over the trace's records. Each sum must equal
the engine's own counter (exit 2 otherwise). A component with only an outlet (`Ports::Outlet`, a
Source) always has a `created` row, and one with only an inlet (`Ports::Inlet`, a Sink) a
`delivered` row, so a zero is stated; any component that creates or disposes of an item is
counted. `items_alive` is not WIP: it includes parts a blocked
Source holds.

### 4. Accuracy

Every value has a required `accuracy` list with at least one entry, tagged by `kind`:

- `sampling`: an `interval` over independent replications (`mean`, `half_width`, `std_dev`,
  `replications`, `level`);
- `none`: a `reason` and a `detail`, such as `single_replication`, or `no_random_draws` for a
  model whose number is exact;
- any other kind reads as no statement, never as an error.

`target` and `reached` are optional beside every kind. Principle 4 holds in this reading: a
value may state that it has no error bound, and why.

### 5. Seeds

1. A model that draws nothing has no seed: `seeds: []`, and a given seed is unused, with a
   warning. So it cannot be replicated into an interval of zero width.
2. Otherwise `--seed` if given, else `model.seed`. The seed that ran is in the result, the
   header and the run id; the stored model keeps what the file said.
3. Otherwise refused: `run.no_seed` at `model.seed`, exit 1. Never entropy, never an unstated
   default.

A seed is at most 2^53 − 1. Which models draw is declared by `ComponentType::draws_random`
(default `true`) and `Domain::draws_random` (no default). Taking a stream is not drawing. A
false claim would call one sample path exact, so it has three guards:

1. Each `draws_random` destructures its parameters without `..`, so a new key does not compile
   until it is answered for.
2. A property test runs generated models that claim to draw nothing under two seeds.
3. **The check run:** such a run is replayed under another internal seed before it is stored.
   A difference is `run.no_draw_claim_false`, exit 2, and nothing is kept.

### 6. Run id and experiment id

```text
run_id        = <engine> "-" hex(SHA-256(JCS({
                  "engine", "engine_version", "message_format",
                  "model_hash", "package", "package_version",
                  "record_format", "run_id_format": 1,
                  "seed": <integer or null> })))
experiment_id = "exp-" hex(SHA-256(JCS({
                  "experiment_id_format": 1, "runs": [sorted run ids] })))
```

The horizon is inside the model hash. The domain package (`Domain::PACKAGE`,
`PACKAGE_VERSION`) is included because it decides behaviour as much as the engine does. A type
added with `Registry::with` is not named; `--no-reuse` is how to check it. **An id is opaque:
compare it whole and do not parse it.**

### 7. The trace header's seed

`has seed u8` and `seed u64` (0 if none), in file format 3, so a run without a seed says so. A
byte other than 0 or 1, or 0 with a non-zero seed, is a corrupt header. Replay compares only a
stated seed. The end marker keeps core's words; only the result maps them.

### 8. The run store

```text
.taktsim/
  store.json             {"store_format": 1}
  .gitignore             "*"; runs are not models
  runs/<run_id>/
    model.json           the canonical model: its SHA-256 is the model hash
    result.json          the result document, same bytes as `run --format json`
    trace.takt           the trace; absent for a run kept with `run --no-traces`
  experiments/           documents over several runs (ADR-0025)
  tmp/<pid>-<n>/         a run in progress
```

- **Place:** the nearest `.taktsim/` upward, else here; `--store` names the store's directory
  itself. A store is made only in a new or empty directory, or one with only the `runs/` and
  `tmp/` an interrupted first write left. Any other directory without `store.json` is
  `store.not_a_store`, exit 7, and nothing is written. An unknown `store_format` is exit 7.
- **Atomic:** everything is written in `tmp/`, closed, then renamed into place. If another
  process did the same run meanwhile, the temporary one is dropped. A run folder with a model
  or a trace but no result, because someone deleted it, is completed, the result last; one
  that holds anything else is `store.write`, exit 7.
- **Reuse:** a stored result is returned as the bytes in the file, without running, also with
  `--max-events` (exit 0). One that does not compute to the id it is filed under, states other
  hashes than its model's, names another trace, or holds more than its one run is
  `run.stored_run_differs`, exit 2.
- **`--no-reuse`** runs anyway and, if the new run reached its end, compares it with the stored
  one: the stream hash, then every field but `provenance.platform`. A difference is
  `run.store_differs`, exit 2. A stored run is never overwritten; a trace the store lacks is
  put back unless `--no-traces` is given too. The one replacement is an experiment document
  from before `per_replication` (ADR-0033 §4).
- `--no-traces` is refused for a model whose warm-up MSER-5 detects; and a run that delivered
  nothing with items alive keeps its trace.
- **Partial and failed runs are not kept and have no id**, since an id must name a document
  that later commands can find. A partial result is still printed, exit 3. An experiment cut
  short has an id over its finished runs and `complete: false`.
- `trace.path` is relative to the store and uses `/` everywhere. A progress line says where the
  store is and whether the run was reused: with `--format json`, and as text only with
  `run --details` (ADR-0049 §5).

### 9. Errors and exit codes

The exit codes are ADR-0019's. `describe` lists per command only those it can give; adding one
is not a breaking change.

| Code | When |
| --- | --- |
| 0 | success |
| 1 | a bad flag or value, a model that fails to load, `run.no_seed`, a zero horizon |
| 2 | an invariant or conservation violation, an engine error, a stored run that differs, and the errors of §3 and §5 |
| 3 | `--max-events` or the budget reached, with the partial result on stdout |
| 4 | interrupted, with the partial result |
| 7 | the model, an included file or the store cannot be read or written, or stdout cannot be written (`io.stdout`) |
| 101 | every `internal.*` error (ADR-0047 §4); a panic hook writes it as one JSON line with `--format json` |

An error line has `kind`, `type`, `message`, `path`, `found`, `allowed`, `example`, and for a
file `file`, `line` and `column`.

- `type` is a stable word in a namespace: `args.*`, `model.*`, `run.*`, `store.*`, `io.*`,
  `internal.*` and those of later commands.
- `path` is a model path, or the flag or argument. A value that came from a flag is reported at
  the flag, since the file is not wrong. Parser errors take the same type and exit 1, not
  clap's 2.
- Exit 1 has `found` and `allowed`, and `example` belongs to it. The schema requires `example` for `args.*`
  only; a `model.*` error has one where the loader has one. **Exit 2 and 7 have no `example`:**
  exit 2 carries the component's `path` where known, the simulation `time` and `recent`, the
  last events. Where it compares two values, such as a stored and a computed hash, it also has
  `found` and `allowed` (question 16); not every such error does so yet, for example
  `run.metrics_differ` and `run.replay_differs`. Two exit-2 errors have a fix in the model, so they carry `found`, `allowed` and
  an `example`, and no `recent`: `run.clock_stopped`, and `run.too_many_items`, which also has
  `items_alive`, and no example where no component could take one.
- Text mode renders the same typed `Diagnostic`.

*Amended by ADR-0052 §3, from v0.3:* an error has `fix`, a list of `{action, path, value}`,
instead of `example` where no value at its path can help, and neither where nothing valid or
safe exists.

**`validate`** prints a report, `taktsim-validation/1`: `valid`, `errors`, and the hashes when
valid (with `--set` also `model`, the normalized form). On an invalid model the report is on
stdout, each error also on stderr, exit 1. Other commands that fail print nothing on stdout.

### 10. `describe` and `schema`

`describe` walks the parser for commands, arguments, types, defaults, allowed values and
`repeatable`. What the parser does not hold comes from one exhaustive `match`, so a new command
does not compile until it has its purpose, what it writes, schemas, exit codes and example. The
document, `taktsim-describe/1`, also carries the exit code table, the schema of an error line,
its own schema and the metrics a run may report (ADR-0045 §1). Result schemas are inside it,
input schemas by reference. Commands in groups are listed by their full name, such as
`trace query`.

*Amended by ADR-0052 §1, from v0.3:* the format is `taktsim-describe/2`: an index by
default, one command on request, and `describe all` for this document, with result schemas
by reference too. `schemas/cli/describe.json` holds the index; the CLI's tests hold the
rest. `--format` gains `json-summary`, and `schema` the names of the two summaries.

`taktsim schema`: `all` and `model` print the bytes of `schemas/model/1.0.json`; a component
type prints its entry with only the `$defs` it reaches (ADR-0045 §4); each document has its
name, such as `result`, `validation`, `error`, `describe`. An unknown name is exit 1 with the
list in `allowed`.

`--format text|json` is a global flag, default `text`. `--version` stands alone: beside
anything else it is `args.unknown_argument`, exit 1. `--help` keeps clap's text, exit 0.
Disagreement 15: beside `--format json` that text is not the one JSON document ADR-0019 item 2
promises. The accepted answer is to refuse it with a typed error that names `describe`; the
program does not do so yet.

### 11. Reference models and the harness

`benchmarks/models/*.yaml`, one case per file, each with its seed and horizon.
`crates/taktsim-run/tests/reference_models.rs` lists the directory and has no list of its own:
each model runs into a temporary store, must match its golden trace on every target, replays,
and has its claim to draw nothing checked. A new file without a snapshot fails.
`chain_failures.yaml` has failures and a capacity-limited buffer that does fill.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 a crate of its own | the logic in `taktsim-components`, or in the CLI's library | file I/O in the engine's package; or Python would pull in the parser |
| §2 own schema code | `serde`, `serde_json`, `schemars` | at least five more crates in the shipped program |
| §4 a tagged list | one optional interval, or one tagged object | a missing statement could be overlooked; two errors on one value would not fit |
| §5 recording `--seed` over `model.seed` | refusing it, or writing it into the model | no replication of a model with a seed; or every replication would have another model hash |
| §7 `has seed` | a 0 for no seed | two runs that are one would look different |
| §8 a directory per run | flat files by hash, or an index | nobody could look inside; or it would need locking |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| Commands, flags, exit codes, error lines and types | semver major (ADR-0019) |
| `taktsim-result/1`, the required `accuracy` list, `complete` as the reader's only test | a new format, and every stored result |
| How a run ends (§3) | an exit code's use and a stored `stop_reason` |
| The metric names and the unit `items` | a deprecation |
| The ids | every stored run goes stale |
| The store's layout and the reuse rule | a store migration |
| The trace header, file format 3 | a format version |
| The seed rules | different ids and refusals |
| `draws_random`, `PACKAGE`, `ClockEnd` and the other public items | every later package |
| No `serde` in the shipped binary | adding is easy, removing is not |

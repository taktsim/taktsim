# ADR-0033: Reading a run

- Status: accepted (2026-12-06, PR #105), by review; M14a in that pull request, M14b
  in PR #108; §1 and §5 amended by ADR-0035 (Inspection); §1, §2 and §5 amended by
  ADR-0037 (shift calendars); §1 and §2 amended by ADR-0041 (planned stops: message
  names, states); §8 amended by ADR-0047 (`internal.*` at 101 only)
- Date: 2026-12-06, revised the same day after the review of PR #105
- Blocks: M14 (M14a and M14b); used by M15a and M15b (each replication's value),
  M19 (the tutorial reads runs with these commands)
- Amends: spec §5 (command table, run store contract) and §10 (the CLI's commands);
  ADR-0019 items 5 and 6; ADR-0024 §3 (`runs[].trace`, `metrics[].values`), §8 (a run
  kept without its trace, an experiment document from before this ADR)
  and §10 (nested commands in `describe`, `schema` names, `render`); ADR-0025 §5 (each
  replication's value) and §10 (an older document compared, then replaced); ADR-0026 §4
  (a refold always finds its trace)
- Spec: §2 principles 1 to 4 and 7, §4 (routing), §5, §11 (v0.2: B2, B3); ADR-0009,
  ADR-0015, ADR-0019, ADR-0021, ADR-0022, ADR-0023, ADR-0024, ADR-0025, ADR-0026,
  ADR-0028, ADR-0030

## Context

v0.1 runs a model and prints a result. Everything else about a run is in files in the
store that an agent can open but no command reads: the trace is binary, an experiment's
replications are in one `result.json` each, and a store only grows. On 2026-12-06 agents
answered what-if questions with v0.1.0 and had to script around the tool to read each
replication's value and to keep a large experiment's traces from filling the disk (the
roadmap's "Eight limits of v0.1.0"). M14 is the part of ADR-0019's contract that needs no
new modelling:

- `taktsim trace query <run-id>` with a filter, a limit and a cursor (ADR-0019 item 6);
- `taktsim render <model>`: the flow as a Mermaid diagram;
- listing the runs in the store and removing one, as an explicit write (ADR-0019 item 5);
- each replication's value for a metric when reading an experiment (owner, 2026-12-06);
- traces at the scale of an experiment: removing them while results stay, or running
  without keeping them; this ADR picks one (owner, 2026-12-06).

Every decision here is an engineering decision (CLAUDE.md, "Roles"): commands, flags,
result documents, store files, error names, and additions to the public traits of
`taktsim-components` and to `taktsim-model`'s evaluator. None changes a principle, the
scope or anything public beyond the CLI's own contract; none adds a dependency or touches
a locked file. This ADR has no questions for the owner.

**Delivery.** One ADR for all of M14; the code comes in two pull requests:

| Pull request | Sections | Commands and changes |
| --- | --- | --- |
| **M14a** | §1 to §5, §8, §9 | `trace query`, each replication's value in an experiment's result, `render`, nested commands in `describe` |
| **M14b** | §6, §7, and their rows of §8 and §9 | `store list`, `store show`, `store remove`, `run --no-traces` |

M14a merges first and ends with its step on the Try it page ("ask a run which parts
waited longest, and look at the line as a diagram"); M14b follows, based on `main` after
M14a, with its own step.

## 1. Where the logic lives

ADR-0024 §1: nothing but argument parsing and rendering stays in the binary, so the Python
bindings, when they come, call the same code. Every new command is a function of
`taktsim-run`, generic over `Domain`:

```rust
pub struct TraceQuery<'a> { pub filter: Option<&'a str>, pub limit: NonZeroU32,
                            pub cursor: Option<&'a str> }
pub fn query_trace<D: Domain>(registry: &Registry<D>, store: &Store, run: &RunId,
                              query: &TraceQuery<'_>) -> Result<TracePage, Failure>;
pub fn render<D: Domain>(registry: &Registry<D>, source: ModelSource<'_>)
                         -> Result<Diagram, Failure>;
// M14b
pub enum StoredId { Run(RunId), Experiment(ExperimentId) }
pub fn list_store(store: &Store) -> Result<StoreListing, Failure>;
pub fn show_stored(store: &Store, id: &StoredId) -> Result<String, Failure>;  // stored bytes
pub fn remove_stored(store: &Store, ids: &[StoredId]) -> Result<Removal, Failure>;
// RunRequest gains `keep_traces: bool`, true in RunRequest::new()
```

`taktsim-components` gains three items, so `taktsim-run` names no message and no
component type:

| Item | Kind | Why |
| --- | --- | --- |
| `Domain::MESSAGES: &'static [&'static str]` | required | the names a filter may compare `message` with, known before any trace is read (§2) |
| `Domain::message_name(&Self::Message) -> &'static str` | required | a message's name in a page and a filter; `Flow` matches every message without `_`, so a new message does not compile until it is named |
| `ComponentType::SUMMARY: &'static [&'static str]` | default `&[]` | the parameters `render` shows on a component (§5); an empty list shows less, never something wrong |

`Flow`'s names are the variants in snake case: `failure`, `repaired`, `cycle_done`,
`setup_done`, `next_arrival`, `arrive`, `accept`, `decline`, `offer`, `withdraw`,
`machine_state`, `source_state`, `variant_name`, `status`, `offer_of`, `return`,
`route_decision`, `dispatch_decision`, `edge_condition`, `pick` (*amended by ADR-0035:*
and `inspection_decision`; *amended by ADR-0037 §6:* and `calendar_tick`, `off_begins`,
`off_ends`, `calendar_state`, `shift_name`; *amended by ADR-0041 §6:* and `stop_begins`,
`stop_ends`, `planned_stop_edge`, `planned_stop_name`). A test requires every
name `message_name` returns to be in `MESSAGES`, and every entry to be distinct.
`taktsim-components` 0.1.0 is published, so the two required items are a breaking change of
that crate; v0.2 releases it as 0.2.0 (ADR-0031 §7).

`taktsim-model` gains `Condition::eval_known(&self, values) -> Result<Option<bool>,
EvalError>`: the same checked condition evaluated in three-valued logic, where an input
`values` does not hold is unknown (§2). Like `eval`, it reads every input on every
evaluation, with no short-circuit (ADR-0015 §4), so a value of the wrong type is still
always reported. `eval` and every rule of ADR-0015 for models stay as they are.

**Nested commands.** `trace query`, `store list`, `store show` and `store remove` are
subcommands of a group (`trace`, `store`), as ADR-0019 item 6 already writes `trace
query`. A group has no facts and is not a command. `describe` lists each leaf with its full
name, words separated by one space (`"name": "trace query"`), and the exhaustive `match`
of ADR-0024 §10 matches the nested enums, so a new leaf still does not compile without its
facts. The walk-through test (ADR-0019 answer 6) splits a name on spaces and takes each word
from `describe`. The document's format stays `taktsim-describe/1`: `name` was always a
string, and a reader that knew only one word per command reads a two-word name as an
unknown command, which it can skip.

## 2. `trace query`: what a filter can name

The filter is a condition in the expression language (ADR-0009, ADR-0015), with
`Expected::Bool`, over the fields of one trace record. It is parsed and type-checked
before the trace is opened: the type environment comes from the registry and from the
run's stored `model.json`, which gives the component ids in model order, so a filter that
does not type-check is refused with its position whether or not the trace is kept (§7).

| | F1. The record's own fields, as the trace stores them (`target`, `by`, raw ids) | F2. One word per idea, the domain's names for messages | F3. F2 and every field of every message |
| --- | --- | --- | --- |
| An agent can ask "what happened at `cut`" in one condition | no: events say `target`, items say `by` | yes: `component` | yes |
| Domain-free (principle 7) | yes | yes: names come from `Domain` | partly: every field of every message becomes CLI vocabulary |
| Vocabulary to keep stable | small | small, and fields can be added later without breaking a filter | every message of every package |

**F2.** The type environment holds exactly these paths:

| Field | Type | On which records | Value |
| --- | --- | --- | --- |
| `index` | int | all | the record's position in the trace, from 0 |
| `kind` | enum: `event`, `item_created`, `item_disposed`, `note`, `decision` | all | the record kind (ADR-0021, ADR-0022 §9, ADR-0023 §9) |
| `time` | duration | all | the simulation time |
| `component` | enum of the model's component ids | all | an event's target; the `by` of every other record |
| `from` | enum of the component ids | events | the sender; the component itself for a timer |
| `seq` | int | events | the event's sequence number |
| `item` | int | events that carry an item, `item_created`, `item_disposed` | the item's number |
| `age` | duration | the same records as `item` | `time` minus the time the item was created: 0 s on `item_created` |
| `how` | enum: `delivered`, `scrapped`, `consumed` | `item_disposed` | how the item left |
| `message` | enum of `Domain::MESSAGES` | events, notes, decisions | `Domain::message_name` |
| `state` | enum of every `STATES` entry of the registry's types, sorted, without duplicates | records whose message states one (`MessageFact::State`, ADR-0025 §1) | the state the component is in from now. *Amended by ADR-0037 §4:* `Flow`'s gain `off`, `working` and `break`. *Amended by ADR-0041 §5, §6:* and `planned_stop` and `stopped` |

So `kind == 'item_disposed' and age > 20min` finds the parts that took longer than 20
minutes from creation to leaving, and `component == 'cut' and state == 'down'` when `cut`
failed. `age` counts from creation, so it includes time a blocked Source held the part; it
is not `lead_time` (ADR-0025 §2), which counts from release. Component ids, kinds, states
and messages are string literals checked against their enumeration, with ADR-0015's "did
you mean"; a component id with a hyphen is a plain string here (`component == 'weld-1'`).
The trace header lists the same ids in the same order (ADR-0021); a trace whose header
differs from its model is damaged, `trace.read`.

**A field a record lacks is unknown, and the filter is evaluated in three-valued logic**
(Kleene's, as SQL's `NULL`): an unknown passes through arithmetic (`+`, `-`, `*`, `/`),
unary `-`, every comparison and `in`, whose result is then unknown; `not` of unknown is
unknown; `and` is false if either side is false, `or` is true if either side is true, and
otherwise unknown. A record matches when the filter is true. ADR-0015's only evaluation
errors concern inputs, and a divisor is always a literal, so "missing becomes unknown" is
the whole change, and the outcome does not depend on the order of evaluation.

| | U1. Skip a record that lacks a named field | U2. Three-valued logic |
| --- | --- | --- |
| `kind == 'note' or item == 5` | matches no note: every note lacks `item` | every note, and the records of item 5 |
| `component == 'cut' or item == 5` | skips `cut`'s notes | `cut`'s notes too |
| `not (item == 5)` | records with an item other than 5 | the same |
| Cost | none | `eval_known` beside `eval` in `taktsim-model` |

**U2.** ADR-0015 §4 makes a missing input an evaluation error, which is right for a model,
where every input is always supplied. A trace query is not a model: a note has no `item`,
and that is no error. The two rules give different answers for `or`, so whichever is chosen
is a one-way door, listed below: changing it later changes what saved filters match. U2 is
the one a reader expects. `describe` states the rule in the help of `--filter`, with the
`or` and the `not` cases above.

**Not in M14**, each a later field that breaks no filter: a class dimension such as
`variant` (its names come from the trace's own notes, which the type check would have to
read first), `in_progress`, and the fields inside a message.

**A filter that does not type-check** is exit 1, type `trace.filter`, nothing read:

```json
{"column":9,"example":"kind == 'item_disposed'","found":"`item_dispsoed`, not a record kind",
 "allowed":"`event`, `item_created`, `item_disposed`, `note` or `decision`","kind":"error",
 "line":1,"message":"…, with the filter and a caret under the column","path":"--filter",
 "type":"trace.filter"}
```

`path` is the flag. `line` and `column` come from the error's byte span (ADR-0015 §6),
counted from 1, the column in characters, as the model loader counts them. `message` holds
`ExprError::render`, the source line with a caret. `example` is the filter with the span
replaced by `ExprError::replacement()` when there is one (ADR-0015 §6 tests that it never
gives the same error again), and otherwise `kind == 'event'`, which always type-checks.

## 3. `trace query`: the page and the cursor

`taktsim trace query <RUN_ID> [--filter <expr>] [--limit <n>] [--cursor <c>] [--store
<dir>]`. `--limit` is 1 to 10,000, default 100, so no call ever returns a whole trace, as
ADR-0019 item 6 asks. Without `--filter` every record matches.

**The page**, format `taktsim-trace-page/1`, an open record (ADR-0024 §2):

```json
{
  "filter": "kind == 'item_disposed' and age > 20min",
  "format": "taktsim-trace-page/1",
  "limit": 2,
  "next_cursor": "1.48113.3ac90e2b51f7d604",
  "records": [
    {"age": "1410s", "component": "sink", "how": "delivered", "index": 40210,
     "item": 611, "kind": "item_disposed", "time": "26100s"},
    {"age": "21min", "component": "sink", "how": "delivered", "index": 48112,
     "item": 702, "kind": "item_disposed", "time": "27900s"}
  ],
  "run_id": "taktsim-core-9a…",
  "scanned": {"from": 31877, "to": 48113},
  "trace_records": 52004
}
```

| Field | Rule |
| --- | --- |
| `filter` | the filter's canonical text (ADR-0015 §5), absent without one, so a reader sees how it was read |
| `records` | at most `limit`, in trace order; each holds `index`, `kind`, `time` and `component`, and every other field of §2 that the record has, under the same name; `age` only when the filter names it (below) |
| `next_cursor` | present exactly when the scan stopped before the end of the trace |
| `scanned` | the record indices the page tested against the filter: from the cursor's index (0 without one), inclusive, to where it stopped, exclusive; the next cursor starts at `to` |
| `trace_records` | the trace's record count, from the run's result (`runs[].records`) |

Times and ages are duration strings, as everywhere in a result (ADR-0024 §3): the
largest unit that gives a whole number, else seconds with a fraction (`21min`, `1410s`,
`0.25s`), and they parse back exactly. A page holds no time of day and no absolute path,
so the same store, run and arguments give the same bytes on every target.

**Rules of a page.** It returns the matching records with index ≥ the cursor's (0 without
one), in order, until it holds `limit` or the trace ends. Read one after another, the pages
of a query hold every matching record exactly once, in trace order, whatever the limit and
whether or not it changes between pages: that is the property test of the roadmap. A page
may be empty with no cursor, when the last match ended the page before; finding out
earlier would cost a scan to the end.

**The cursor.**

| | K1. A record index in plain text | K2. Opaque: index plus a check of run, filter and index | K3. Opaque, state included (live items, position in bytes) |
| --- | --- | --- | --- |
| A cursor used with another run or filter, or edited | silently returns a different set | refused | refused |
| Size | a number | about 30 characters | unbounded: up to 1,000,000 items alive (ADR-0028) |
| Readers depend on its content | yes | no | no |
| Lets a page with `age` start mid-file | no | no | yes |

**K2.** The cursor is `1.<next index>.<check>`, where `1` is the cursor's format and
`check` the first 16 hex digits of SHA-256 over JCS of `{"cursor_format": 1, "filter":
<canonical text or null>, "index": <next index>, "run_id": <id>}`. It is **opaque**:
`describe` says to pass back `next_cursor` as given, and its content is not part of the
contract; only its validity is. The limit is not in it, so a reader can change the page
size. A cursor is valid for the run and the filter it was issued for, by any build that
reads its format. It does not depend on the engine version: the run id fixes the trace,
whose bytes never change, and a change in a filter's canonical text only makes old cursors
fail safe. A cursor that does not read, carries another format, does not match its run,
filter and index, or points past the trace's end is exit 1, type `trace.cursor`, path
`--cursor`, with the fix to start again without it.

**How a page reads, and what it costs.** A page that does not ask for `age` starts at the
cursor: chunk headers carry the index of their first record (ADR-0021), so it skips whole
chunks before the cursor's without reading their payload, and then reads forward. Its cost
is the chunk headers before the cursor plus the records it tests. `age` needs every item's
creation time, including items created before the cursor, so a page whose filter names
`age` reads from the trace's first record, holding one chunk and a map of the items alive
at the scan point (bounded by ADR-0028's 1,000,000; tens of MiB at worst, an estimate).
That is why `age` is printed only when the filter names it: printed always, it would make
every page read from the start, and paging through a whole trace would cost time quadratic
in its length. A reader that wants each item record's age writes `age >= 0s` into its filter.

The bound, which M14a measures: a page costs at most one read of the trace from its start
to where the page stops, and paging through a whole trace costs at most one such read per
page with `age` and about one read in all without it. The M14a pull request measures, on the
CI proxy runner (ADR-0010), paging at the default limit through the trace of the largest
reference model in `benchmarks/models/`, with and without `age` in the filter, and states
the time of the first page, the deepest page and the whole walk. If paging with `age` proves
too slow there, a later reader can carry creation times in a side index; the cursor and the
page do not change.

**Measured (M14a).** `crates/taktsim-run/examples/paging.rs`, run once on the CI proxy
runner (Linux x86-64, 4 CPUs, 15.3 GiB; Actions run 47674506153, from a workflow that the
pull request carried only for this measurement). One run of each walk, so these are single
readings, not the median of ten. Pages of 100 records; "`age` named" is the filter `age >= 0s or index >= 0`,
which matches every record and makes every page read from the start:

| Trace | Filter | Pages | First page | Deepest page | Slowest page | Whole walk |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `tandem_rho90`, the largest: 665,441 records, 22.4 MiB | no `age` | 6,655 | 0.59 ms | 0.67 ms | 1.01 ms | 3.6 s |
| | `age` named | 6,655 | 0.43 ms | 49 ms | 50 ms | 165 s |
| `line_20`, the reference line: 55,001 records, 1.9 MiB | no `age` | 551 | 0.87 ms | 0.66 ms | 0.87 ms | 0.40 s |
| | `age` named | 551 | 0.74 ms | 4.4 ms | 4.4 ms | 1.4 s |

The bound holds. Without `age`, the deepest page costs what the first does, and the whole
walk is about one read of the trace. With `age`, a page costs one read from the start to
where it stops, so the whole walk grows with the square of the trace's length. Still, the
deepest page of the largest reference trace takes 50 ms, well within what one call of an
agent or a person may take. So no side index now; a trace a hundred times longer would make
the deepest page with `age` take seconds, and is the case for one.

To measure again, on the CI proxy runner or a machine like it, from a checkout:

```sh
cargo run --release -p taktsim-run --example paging -- benchmarks/models/tandem_rho90.yaml
cargo run --release -p taktsim-run --example paging -- benchmarks/models/line_20.yaml
```

Each prints the table above for one trace (an optional second argument sets the records a
page). There is no standing CI job; one would be its own pull request, as a gate change.

Every record returned comes from a chunk whose CRC was checked. The stream hash covers
every record, so only a page that read from the first record to the end checks it, with
the end marker; a page that skipped chunks checks the end marker's record and chunk counts
when it reaches the end (it did not decode the skipped events, so it takes their count from
the marker), and not the hash.

**Which runs can be read.** The query decodes records with the registry's domain, because
`message` and `state` need the message. A trace whose record format or message format is
not this build's is exit 7, `trace.format`, with both formats; its run id names another
package version, so this build never reuses it either. ADR-0021 lets "a reader that only
frames, such as `trace query`" skip unknown record kinds; with the record format required
to match, there are none.

**Accuracy.** A page states the records of one stored run: facts of that sample path, as
`runs[].events` and `end_time` are in a result, which carry no accuracy statement since
ADR-0024. Nothing in a page estimates the system, so it carries none; principle 4 applies to
the metrics, and to §4 below.

## 4. Each replication's value

ADR-0025 §5 computes each row of an experiment from one column of values, one per counted
run, in seed order: after a warm-up (ADR-0026 §3), each run's KPIs moved to the
experiment's window. The column is what an agent needs, and it is gone once the document is
written.

| | V1. In the experiment's result, beside each value | V2. A separate read that recomputes it from each run's `result.json` | V3. A separate file `experiments/<id>/replications.json` and a command |
| --- | --- | --- | --- |
| Right for a steady-state experiment | yes: the column after the window moved | no: a run's own result is over its own warm-up (ADR-0026 §4); right only by refolding its trace | yes |
| Works when a run kept no trace (§7) | yes | for a terminating experiment only | yes |
| Readable where the mean and its interval are | yes | no | no |
| Size of the document | grows by one number per row and run | unchanged | unchanged |
| New command | none | one | one |

**V1.** Every value of an experiment's document gains `per_replication`:

```json
{
  "accuracy": [{"interval": {"half_width": 0.00041, "level": 0.95, "mean": 0.01234,
                "replications": 20, "std_dev": 0.00088}, "kind": "sampling"}],
  "per_replication": {
    "accuracy": [{"detail": "each value is one run's; the interval beside it is over these",
                  "kind": "none", "reason": "single_replication"}],
    "values": [0.01201, 0.01266, null, 0.01190]
  },
  "value": 0.01234
}
```

- `values` has one entry per entry of the document's `runs`, in the same order (seed
  order, ADR-0025 §5), so `values[i]` is the run `runs[i]` names. An entry is a number or
  a boolean, as a `value` is (ADR-0024 §3), or `null` where the row is undefined in that
  run (a lead time with no delivery); a count missing from a run is its true 0, as in the
  mean. A pilot's runs (ADR-0030) are not counted, so they have no entry.
- `per_replication.accuracy` says what each entry is: first one replication's value, with
  no interval; then every entry of the value's own `accuracy` after its first, so a lead
  time's `censored` (ADR-0025 §3) and a `partly_undefined` hold for the list too. So the
  numbers state their accuracy, as spec §5 and principle 4 require, without an entry per
  number.
- **Present on every value of a document asked for as an experiment** (a seed list or a
  precision target), whatever the number of counted runs, including a partial one
  (`budget_exhausted`, 14 of 20). Absent on one run's document and on a model that draws
  nothing (ADR-0025 §4's "M7's path"), where the value is the run's own.
- The values are the column the row was computed from, so its mean and interval follow
  from them: a test recomputes `value` and the interval from `values` with
  `taktsim_stats`, bit for bit. For a terminating experiment each entry equals that run's
  own `result.json`; for a steady-state experiment, its refold over the experiment's window.
- The format stays `taktsim-result/1`: results are open records (ADR-0024 §2), and a new
  optional key breaks no reader.

**A stored document from before this ADR.** The workspace stays at version 0.1.0 until the
v0.2 release, so a development build computes the same run and experiment ids as v0.1.0,
and finds experiment documents v0.1.0 stored, which lack `per_replication`. Bumping to a
pre-release version would avoid that, but the version is in the root `Cargo.toml`, a
locked file, and the bump belongs to the release (ADR-0031 §7). Instead:

| | O1. Return it as stored | O2. Bump the version in M14a | O3. Treat it as written by an older build: compare, then replace |
| --- | --- | --- | --- |
| "Present on every experiment value" holds | no | yes | yes |
| `--no-reuse` on it | exit 2, "determinism broke", falsely | | compares what both compute |
| Locked file | no | yes, the owner approves | no |

**O3.** Every experiment invocation already rebuilds its document from its runs before it
looks in the store (ADR-0025 §10). A stored document that lacks `per_replication` on a
value is compared with the one this build computed, apart from that key and
`provenance.platform`. On a match, the stored one is renamed into `tmp/` and the new one
renamed into its place, and the new bytes are printed; on a difference, exit 2,
`run.store_differs`, as for any document that is not what its runs give. If the first
rename fails (on Windows, while another process has the document open), the call is exit 7,
`store.write`, and nothing has changed; if the second fails, the old document is renamed
back, and it is exit 7 too. This is the one
case where an experiment document is replaced, and it replaces it with the same numbers.
Between the two renames a reader finds no document, which ADR-0025 §10 already reads as "run
it again". `store show` prints an old document as stored, without the key. After the 0.2.0
release the ids differ and the rule is never used; it stays, since it costs nothing.

The document grows with rows times runs. It already grows with runs, one `runs` entry
each; at 20 seeds and 60 rows that adds 1,200 numbers. The text view does not print the
values; it says that `--format json` has them.

M15b uses the same column for the share of replications that reach a value (B12) and for
paired differences; neither needs another key.

## 5. `render`: the flow as a diagram

`taktsim render <MODEL>`: reads a model, writes nothing. An invalid model is exit 1 with
`model.*` errors, as `validate`. With `--format text` stdout carries the Mermaid text
alone, so `taktsim render line.yaml > line.mmd` works; with `--format json`, a document
`taktsim-diagram/1`: `{format, language: "mermaid", system_hash, text}`. SVG, which spec
§5 also names, would need a layout engine; it is left out, and a later `--diagram svg`
flag breaks nothing.

| | D1. Components and edges only | D2. D1 plus every parameter | D3. D1 plus the parameters each type names (`SUMMARY`), and the routing words |
| --- | --- | --- | --- |
| A person can say "that is my line" | partly: no capacities or times | yes, but a large table becomes unreadable | yes |
| Domain-free (principle 7) | yes | yes | yes: the type names its keys |
| Readable for a line of 20 stations | yes | no | yes |

**D3.** The diagram is a Mermaid `flowchart LR`:

- **Nodes**, one per component, in model order, with ids `c0`, `c1`, … (a component id
  may contain characters Mermaid reads as syntax). The label is the component's id, its
  type, then one line `key: value` per key of its type's `SUMMARY` that the normalized
  document holds, and `dispatch: <rule>` when `control.dispatch` names one. A value is its
  normalized form in YAML flow style with sorted keys (`{dist: lognormal, mean: 42s, sigma:
  0.08}`). `Flow` names: Source `interarrival`, `variants`, `sequence` (ADR-0034), `batch`; Machine `cycle_time`,
  `capacity`, `mtbf`, `mttr`, `setup`; Buffer `capacity`, `discipline`; Sink none
  (*amended by ADR-0035 §10:* Inspection `inspection_time`, `scrap_rate`, `rework_rate`,
  `rework_to`, `retest`, `max_reworks`, `capacity`, `mtbf`, `mttr`).
- **Shapes** come from the type's `Ports` (ADR-0022 §3), not its name: a stadium `([…])`
  for a type with only an outlet or only an inlet, where units enter or leave; a rectangle
  for both; a hexagon for `Ports::None`, which is in no edge. (*Amended by ADR-0037 §12:* a
  `ShiftCalendar` is such a hexagon, with no `SUMMARY` lines, and each component that
  follows it gains a line `calendar: <id>`.)
- **Edges**, one arrow per pair of `from` and `to` of each `flow` entry, in written order.
  The label holds, as the entry states them: `when <condition>` in canonical text
  (ADR-0015 §5), the `choose` rule, and a split's share (`40%`). Where a component has two
  or more leaving entries, each label starts with its position, `1.`, `2.`, …, because the
  first entry whose condition holds is the part's way (ADR-0023 §3).
- **Escaping.** Labels are quoted; `"`, `#`, `<`, `>`, `&` and the backtick are written
  as Mermaid entities (`#quot;`, `#35;`, `#lt;`, `#gt;`, `#amp;`, `#96;`), and line breaks as
  `<br/>`. Only this subset of Mermaid's flowchart syntax is used, which renders in GitHub's
  Markdown.

The diagram is a function of the system alone: neither the horizon nor the seed is in it,
so the document carries `system_hash` (ADR-0020), and the same model in YAML and in JSON
gives the same bytes. Every reference model's diagram is an `insta` snapshot.

## 6. Listing, showing and removing (M14b)

ADR-0019 item 5: nothing is evicted on its own; listing and removing are commands, and
removing is an explicit write.

| Command | Reads | Writes |
| --- | --- | --- |
| `store list [--store <dir>]` | the store | nothing |
| `store show <ID> [--store <dir>]` | one stored result | nothing |
| `store remove <ID>… [--store <dir>]` | the store | removes runs and experiment documents |

`<ID>` is a run id or an experiment id; both have a form that tells them apart (ADR-0024
§6). A store that does not exist lists as empty and is not made.

**An experiment's runs** are the runs its document counts (`runs[].run_id`) and, for an
MSER-5 warm-up, the ten runs of its pilot (`warm_up.mser5.pilot_seeds`, ADR-0030), whose ids
follow from the document's provenance and those seeds (ADR-0024 §6). A run **belongs to** an
experiment when it is one of these. Listing, removal and `bytes` below use this.

**`store show`** prints the stored `result.json` of a run or an experiment byte for byte,
as `run` prints a reused one (ADR-0024 §8). It is how an agent reads an earlier result,
each replication's value included (§4), from an id alone, without the model file and the
flags it ran with (ADR-0019 item 5: "later commands take an id"). An experiment id without a
document, one cut short (ADR-0025 §10), is `store.unknown_id` with that reason.
*Amended 2026-12-21 (0.2.1, issue #181 finding 25):* an experiment id with no document that is
the id over one stored run names that run when no document can ever be filed under it (the run's
model states no `experiment.precision`, or draws nothing): `store show`, `store remove`, `compare`
and `what-if` take it as the run; under a precision target it stays `store.unknown_id`, naming the
run, since a clock-cut sequence stores its document there (ADR-0025 §5, §10); `trace query` refuses
either with the run's id as its example.

**The listing**, format `taktsim-store-listing/1`:

```json
{
  "experiments": [
    {"bytes": 10412991, "complete": true, "engine_version": "0.1.0",
     "experiment_id": "exp-1f…", "model_hash": "56d6…", "model_name": "line-a",
     "pilot_runs": 0, "runs": 20, "stop_reason": "seeds_finished", "traces_kept": 20}
  ],
  "format": "taktsim-store-listing/1",
  "runs": [
    {"bytes": 498001, "end_time": "8h", "engine_version": "0.1.0", "events": 9585,
     "model_hash": "56d6…", "model_name": "line-a", "run_id": "taktsim-core-9a…",
     "seed": 42, "stop_reason": "horizon", "trace_kept": true}
  ],
  "store_format": 1,
  "tmp": {"bytes": 0, "entries": 0},
  "unreadable": []
}
```

- `experiments` lists every experiment document. `runs` lists the runs that **belong to no
  experiment**; an experiment's own runs, its pilot's included, are counted on its entry
  (`runs`, `pilot_runs`), and `store show <exp-id>` lists those it counts. So a store with
  one experiment of 100,000 seeds lists in one line, not 100,000.
- `bytes` is the size of the files an entry would free if removed: a run's directory; an
  experiment's document and the runs that belong to it and to no other experiment.
  `trace_kept` and `traces_kept` say which traces are in the store (§7); `traces_kept`
  counts those of the runs the experiment counts, its pilot's left out.
- `engine_version` is the result's `provenance.engine_version`, so an agent can find and
  remove what an older engine computed.
- Order: by `model_name`, then `model_hash`, then seed (runs), then id, which is unique, so
  no two entries tie. No time of any kind: the store keeps none, and a file's modification
  time would make the listing differ between two copies of one store.
- `model_name` is `model.name` from the run's `model.json`; an experiment's from its first
  counted run's, or the next one's if that does not read, and empty if none does.
- `unreadable` lists, with `path` and `reason`, an entry whose files do not read, without
  failing the listing. `store remove` takes its id like any other; an unreadable experiment
  document names no runs, so removing it removes only the document, and it keeps no run
  from being removed.
- `tmp` counts what interrupted runs and removals left (ADR-0025 §9). M14 does not remove
  it: a `tmp/` entry may belong to a process still running, and the store has no lock to
  tell (ADR-0024 §8, B1).

**Removing.**

| | R1. Remove what is named; refuse a run that belongs to an experiment | R2. Remove what is named; leave experiments pointing at nothing | R3. Remove what is named and every experiment that refers to it |
| --- | --- | --- | --- |
| A stored experiment always has its runs | yes | no | yes |
| An agent can lose an experiment it did not name | no | no | yes |
| Frees an experiment's space in one call | yes, by its id | no | yes |

**R1.** `store remove <run-id>` removes `runs/<id>/`. A run that belongs to a stored
experiment is refused, exit 1, `store.run_in_experiment`, naming the experiments, with the
example `taktsim store remove <experiment-id>`, unless the same call names every
experiment it belongs to, which removes it with them. `store remove <exp-id>` removes
`experiments/<id>/` and each run that belongs to it and to no other stored experiment; the
result says which stayed and why. Experiments that share runs (ADR-0025 §4, S1) or a pilot
(the same first seed) keep them.

**In three steps, all or nothing for the whole call:**

1. **Check.** Every id is resolved and every refusal decided, from the store as it is,
   before anything moves. If any id is unknown or refused, nothing is removed.
2. **Move.** Every entry is renamed into one new directory `tmp/<pid>-<n>/`, **experiment
   documents first, then runs**, so at no moment does a document in `experiments/` refer to
   a run that is gone. A rename within the store is atomic, also on NTFS. If one fails (on
   Windows, while another process holds a file of that entry open), the entries already
   moved are renamed back in the reverse order, runs first, and the call is exit 7,
   `store.write`, with nothing removed. If a rename back fails too, which needs the store to
   change under the call, the error line lists, in `found`, exactly which entries are now
   below `tmp/` and where, and nothing is deleted.
3. **Delete** the directory below `tmp/`. A failure here removes nothing more from the
   store's view, since every entry has left `runs/` and `experiments/`; the debris is counted
   in `tmp` and a `warning` line, `store.tmp_left`, says so. The call is exit 0.

- It removes nothing outside `runs/` and `experiments/`, takes ids only, never paths, and
  never touches a model: runs are a cache (ADR-0024 §8's `.gitignore`).
- The result, format `taktsim-removal/1`: `{format, removed: {experiments, runs}, kept:
  [{run_id, reason: "belongs_to_experiment", experiments}], bytes}`.
- An unknown id is exit 1, `store.unknown_id` (ADR-0019 item 3: an unknown run id is
  invalid input). Removing twice is therefore exit 1 the second time.
- Limit: the store has no lock (ADR-0024 §8). An experiment written while one of its runs is
  being removed can refer to a run that is gone. Reading it still works, since its values
  are in its own document (§4); running it again recomputes the run.

**Reproducibility.** A removed run is computed again by the same `run`, with the same
bytes: its id is a function of the model, the seed and the versions (ADR-0024 §6), and the
store only caches. A test removes a run and requires the same `result.json` and
`trace.takt` from the next `run`.

## 7. Traces at the scale of an experiment (M14b)

An experiment of 1,000 seeds over an 8 h line keeps 1,000 traces; at the half MiB of
ADR-0024 §3's illustrative example (not a measurement) that is half a GiB, and a longer
horizon or a larger line multiplies it. The owner gave two ways out:

| | T1. Remove an experiment's traces afterwards, results stay | T2. Run without keeping traces |
| --- | --- | --- |
| Peak disk use | every trace, until removed | one trace per thread in `tmp/` |
| Works on a store that is already full | yes | no: remove whole runs (§6) |
| Second deletion path beside `store remove` | yes | no |
| Steps for an agent | two | one flag |

**T2,** because the disk fills during the run, before any command could remove what it
wrote, and because T1 would add a second way to delete. A store that is already full is
handled by `store remove` of whole runs or experiments, which §6 provides anyway.

**Where an experiment reads stored traces.** "Reuse never opens a trace" (ADR-0024 §8)
holds for one run, not for an experiment: every invocation rebuilds the experiment from its
runs (ADR-0025 §5, §10), and four paths in `taktsim-run`'s `experiment.rs` fold a stored
`runs/<id>/trace.takt`:

| Path | What it reads from a trace | When |
| --- | --- | --- |
| `pilot_warm_up` | each pilot run's WIP series on the model's grid, for MSER-5 (ADR-0026 §3, ADR-0030) | an MSER-5 experiment, after its pilot is committed |
| `detected` | the same series of the runs a pilot finished, then each of them refolded over the warm-up found | an MSER-5 experiment that ended inside its pilot |
| the rewindow of a counted run (`Rewindow`) | the run's KPIs over the experiment's window when its own warm-up differs (ADR-0026 §4) | an MSER-5 experiment, for every counted run, fresh or reused |
| `units_inside` | the units in the line at the end, for the `censored` entry (ADR-0025 §3) | a run of a model with a lead-time KPI that has no lead-time row (it delivered nothing) and items alive at its end |

Three of the four exist only for a warm-up that MSER-5 detects. So:

| | W1. Restrict: `--no-traces` refused for an MSER-5 warm-up; a run whose result cannot state its units inside keeps its trace | W2. Fold files: a run without its trace keeps `fold-<from>.json`, its metrics over each window it was folded over and its units inside; a pilot keeps its traces |
| --- | --- | --- |
| A new store file and format | none | `fold-<from>.json`, `taktsim-fold/1`, from day one |
| An MSER-5 experiment without traces | one more step: set `warm_up` to the length a first run detected | works |
| Running the same experiment again reruns nothing | yes | yes |
| A stored run reruns when another experiment needs it | never | when another first seed gives a window it was not folded over |
| Lifting it later | free: refusing less breaks nothing, and W2 can follow | removing fold files is a store migration |

**W1.** The fold files of W2 were checked correct by the second pass of the review of PR
#105, but they commit
the store to a file format before anyone needs it, against one extra step for an agent, and
only for experiments that detect their warm-up. W2 stays the way to lift the restriction if
that step proves a burden; nothing in W1 stands in its way.

- **An MSER-5 warm-up is refused.** `run --no-traces` on a model whose
  `experiment.warm_up` is `{detect: mser5}` is exit 1, `run.no_traces_with_detected_warm_up`,
  at `--no-traces`, nothing run, for one run and for an experiment alike, so no run of such a
  model is ever stored without its trace. `found` names the rule, `allowed` says "a
  terminating experiment, or a fixed warm-up such as `warm_up: 2h`", and the message says how
  to get the length: run the experiment once with its traces, and copy its `warm_up.length`
  (ADR-0026 §5) into the model, `warm_up: 288min`. `example` is `warm_up: 2h`. A fixed warm-up
  is a different model, with its own hash and runs (ADR-0026 §1); that is the step's price.
- **Terminating and fixed-warm-up experiments work.** Neither has a rewindow (a fixed
  warm-up is every run's own window, ADR-0026 §3) nor a pilot, so the only path left is
  `units_inside`.
- **A run whose result cannot state its units inside keeps its trace.** A result states the
  units inside at its end on every lead-time row (`censored`, ADR-0025 §3). A run of a model
  with a lead-time KPI that has no such row, because it delivered nothing, and ended with
  items alive is the one case where `units_inside` reads the trace. The worker knows it from
  its own fold, before commit, and keeps that run's trace even under `--no-traces`; a
  `progress` line, `run.traces_kept`, counts such runs (`RunResponse::traces_kept_anyway`
  in the API). It is rare: a run that delivered nothing in its horizon.
- **Running the same experiment again never reruns a replication**, with or without
  `--no-traces`: every run stored without its trace is of a model with no detected warm-up,
  and has a lead-time row or nothing for `units_inside` to read. A test runs a terminating
  and a fixed-warm-up experiment with `--no-traces`, then again, and requires that the
  second runs nothing, and that the first kept the trace of a run that delivered nothing.

**The rest of T2.**

- **`run --no-traces`**: each run this invocation computes is folded from its trace in
  `tmp/` as today (ADR-0024 §3), checked as today (the no-draw check run, ADR-0024 §5), and
  then committed without `trace.takt`, except as above. `--no-traces` never removes a trace
  already in the store; only `store remove` removes.
- **The result does not depend on it.** `runs[].trace` describes the run's trace, its bytes,
  formats and stream hash, whether or not the store holds the file; whether
  `runs/<id>/trace.takt` exists is a fact of the store, not of the result. So the run id, the
  experiment id and every byte of `result.json` are the same with and without the flag, and
  ADR-0025 §10's "the same id, the same bytes" holds. This amends ADR-0024 §3, which made
  `trace` absent only for a run that was not kept at all.
- **Getting a trace back** is `--no-reuse`, which already reruns and compares, never
  overwriting (ADR-0024 §8): the new trace's stream hash must equal the stored result's
  `trace.stream_hash`, and the rest of the result must match, or exit 2, `run.store_differs`.
  On a match the trace is put in place by rename, unless `--no-traces` is given too and the
  run is not one that keeps its trace anyway (above). Nothing
  else restores a trace, so a reused experiment of 1,000 runs never reruns 1,000
  replications without being asked.
- **`trace query` on a run without its trace** is exit 1, `trace.not_kept`, after the
  filter is checked (§2). Its example is the command that gives the trace back from the store
  alone: `taktsim run <store>/runs/<id>/model.json --seed <seed> --no-reuse --store <store>`
  (no `--seed` for a run without one; `--store`, so that it runs into the store the query
  read, wherever it is run from). The stored model hashes to the model hash, so it runs to the same id
  (`the_stored_model_reproduces_the_run` already pins it). `trace query` itself never runs
  anything: it is a read (spec §5, "idempotent reads, explicit writes"). From M14b,
  `replay_stored` gives the same error.
- **In M14a**, before `--no-reuse` puts a trace back, a run lacks its trace only when
  someone removed the file by hand, and `trace.not_kept` gives the fix that holds then:
  `taktsim run <store>/runs/<id>/model.json --seed <seed> --store fresh-store`, which
  runs the stored model into a fresh store, to the same id, with its trace; the message
  says to query it there with `--store fresh-store`. M14b changes the example to the
  `--no-reuse` command above, and its tests run that example and check that the trace is
  back. `replay_stored` keeps its existing error for a missing trace until M14b.
- `store_format` stays 1, and no file is added to a run's directory. A build that does not
  know `--no-traces` reuses a single run without opening its trace (ADR-0024 §8), and from
  the 0.2.0 release on its run ids differ. One case remains, between M14b and that release:
  the v0.1.0 binary, on a store where a development build kept a run without its trace (same
  ids), fails an experiment that needs that run's trace with `store.read`, exit 7, and stores
  nothing wrong. That is a developer's store, and `--no-reuse` repairs it; a new
  `store_format` would instead lock v0.1.0 out of every such store.

What the owner asked for holds: a result stays reproducible from model, seed and engine
version, and the stream hash in the result proves that a regenerated trace is the one the
numbers came from.

## 8. Errors, exit codes and `describe`

New error types, each with `path`, `found`, `allowed` and, for exit 1, `example`
(ADR-0024 §9):

| Type | Exit | Command | When |
| --- | --- | --- | --- |
| `trace.filter` | 1 | `trace query` | the filter does not parse or type-check (§2); with `line` and `column` |
| `trace.cursor` | 1 | `trace query` | a cursor that does not read, of another format, run, filter or index, or past the end (§3) |
| `trace.not_kept` | 1 | `trace query`; `replay_stored` from M14b | the run is stored without its trace (§7); in M14a only for a store edited by hand, with the fix of §7's M14a note |
| `run.no_traces_with_detected_warm_up` | 1 | `run` (M14b) | `--no-traces` on a model whose warm-up MSER-5 detects (§7) |
| `trace.format` | 7 | `trace query` | the stored trace's record or message format is not this build's (§3) |
| `trace.read` | 7 | `trace query` | the stored trace is damaged: the block, the byte offset, what was found (ADR-0021), or a header whose component ids differ from its model's |
| `store.unknown_id` | 1 | `trace query`, `store show`, `store remove` | no run or experiment document with this id; for `trace query`, also an experiment id, with the fix to take one of its `runs[].run_id` |
| `store.run_in_experiment` | 1 | `store remove` | the run belongs to a stored experiment (§6) |

One type for an unknown id serves every command that takes one, so an agent handles it
once. `trace.read` and `trace.format` are exit 7, not 2: nothing ran, and the stored file
cannot be read (ADR-0019 item 3). A malformed id is `args.invalid_value` at `<run-id>` or
`<id>`. A stored `model.json` that does not load is `store.read`, as for `replay_stored`
(ADR-0024). Existing `store.*` types keep their meaning: `store.format` (an unknown
`store_format`), `store.read`, `store.result` (a stored result that does not read),
`store.write`, `store.not_a_store` (ADR-0024 §8).

| Command | Writes | Exit codes and error types |
| --- | --- | --- |
| `render <MODEL>` | nothing | 0; 1 `args.*`, `model.*`; 2 `internal.render` (*amended by ADR-0047 §4:* no exit 2, `internal.render` is 101); 7 `io.stdout`, `model.io`; 101 `internal.*` |
| `trace query <RUN_ID>` | nothing | 0; 1 `args.*`, `trace.filter`, `trace.cursor`, `trace.not_kept`, `store.unknown_id`; 2 `run.stored_run_differs`, `internal.trace_query` (*amended by ADR-0047 §4:* at 101); 7 `io.stdout`, `store.format`, `store.read`, `store.result`, `trace.format`, `trace.read`; 101 `internal.*` |
| `store list` | nothing | 0; 1 `args.*`; 7 `io.stdout`, `store.format`, `store.read`; 101 `internal.*` |
| `store show <ID>` | nothing | 0; 1 `args.*`, `store.unknown_id`; 7 `io.stdout`, `store.format`, `store.read`, `store.result`; 101 `internal.*` |
| `store remove <ID>…` | removes runs and experiment documents from the run store | 0; 1 `args.*`, `store.unknown_id`, `store.run_in_experiment`; 7 `io.stdout`, `store.format`, `store.read`, `store.write`, `store.not_a_store`; 101 `internal.*` |
| `run` | unchanged, plus `--no-traces` | 1 gains `run.no_traces_with_detected_warm_up`; a trace given back that differs, and an old experiment document that differs (§4), are the existing `run.store_differs`; a replacement that cannot rename is the existing `store.write` |

`store.result`, a stored result that does not read, is given where a command needs that
one result: `trace query` (the run's `result.json` gives its record count and stream
hash) and `store show`. `store list` and `store remove` give it nowhere: the listing reports
such an entry under `unreadable` (§6), and removal takes it by id, an unreadable experiment
document naming no runs. `store.not_a_store` is given by `store remove` when `--store`
names a directory that is not a store, since moving entries needs the store's `tmp/`
(ADR-0024 §8).

None is long-running: a trace query reads at most one trace, a listing one store. None
needs a person. Each has one example in `describe`, such as `taktsim trace query
taktsim-core-… --filter "kind == 'item_disposed' and age > 20min" --format json`.

**`describe` (B3).** The leaves of §1, with the arguments and flags the parser holds. New
value names join ADR-0024 §10's closed table: `RUN_ID` (a run id), `ID` (a run or
experiment id), `FILTER` (a condition over the fields of §2, which the help text lists,
with the three-valued rule and its `or` and `not` cases), `LIMIT` (1 to 10,000), `CURSOR`
(the page's `next_cursor`, as given). The result schemas of the new documents sit in
`describe`, as `result` does, and `taktsim schema` gains the names `trace-page`, `diagram`,
`store-listing` and `removal`. `describe.json` is regenerated and committed in each pull
request.

**B2.** Each new command has a table of malformed invocations in
`crates/taktsim-cli/tests/`, each with a path-level JSON error and its documented exit
code: a filter with a syntax error, a type error, an unknown field, an unknown component and
a wrong case keyword; a limit of 0 and of 10,001; a cursor that is garbage, for another
filter, for another run, with an edited index, and past the end; an unknown and a malformed
id; an invalid model for `render`.

## 9. Tests

From the roadmap, with where each runs:

| Test | Where |
| --- | --- |
| `pages_hold_every_match_once_in_order`: proptest over generated filters and limits on stored reference runs, the limit varying between pages, with and without `age` | `taktsim-run/tests/trace_query.rs` |
| `a_filter_that_does_not_type_check_gives_its_position`, `the_example_of_a_filter_error_type_checks`, `a_filter_is_checked_before_the_trace_is_opened` (also on a run without its trace) | the same |
| `a_missing_field_is_unknown`: the `or`, `and` and `not` cases of §2; `eval_known_agrees_with_eval_when_every_input_is_given` (proptest) | the same; `taktsim-model/tests/expr_eval.rs` |
| `a_cursor_is_bound_to_its_run_filter_and_index`, `the_limit_may_change_between_pages`, `a_cursor_past_the_end_is_refused` | `trace_query.rs` |
| `age_is_the_time_since_creation`, against a fold of item records written by hand; `age_is_printed_only_when_named`; `a_page_without_age_skips_chunks` | the same |
| `every_message_name_is_listed`, over every `FlowMessage` | `taktsim-components` |
| a page of each reference model, as an `insta` snapshot | `taktsim-run/tests/reference_models.rs` |
| `every_reference_diagram_is_a_snapshot`, `the_diagram_is_a_function_of_the_system`, `yaml_and_json_give_one_diagram`, `labels_are_escaped` (proptest over ids and conditions with `"`, `#`, `<`, backtick) | `taktsim-run/tests/render.rs` |
| `per_replication_follows_runs`, `per_replication_gives_the_value_and_interval` (bit for bit), `per_replication_keeps_censored`, `each_replication_equals_its_run` (terminating), `each_replication_equals_its_refold` (steady state), `one_run_has_no_per_replication`, `an_older_experiment_document_is_compared_then_replaced`, `an_older_document_that_differs_is_refused` | `taktsim-run/tests/experiments.rs`, `steady_state.rs` |
| `a_removed_run_runs_again_to_the_same_bytes`, `a_run_in_an_experiment_is_not_removed`, `a_pilot_run_belongs_to_its_experiment`, `removing_an_experiment_keeps_shared_runs`, `nothing_is_removed_if_one_id_is_refused`, `a_listing_has_no_time`, `listing_order_ends_with_the_id` (M14b) | `taktsim-run/tests/store.rs` |
| `a_failed_move_is_rolled_back`, `a_failed_removal_leaves_the_store_as_it_was` (a rename made to fail midway), `a_failed_rollback_says_where_each_entry_is`, `documents_move_before_their_runs` (M14b): they replace the rename, which only the crate can | unit tests in `taktsim-run/src/admin.rs` |
| `no_traces_gives_the_same_result_bytes` (one run, a terminating and a fixed-warm-up experiment), `no_reuse_gives_the_trace_back`, `a_trace_given_back_has_the_same_file_hash`, `no_traces_never_removes_a_kept_trace`, `no_traces_with_a_detected_warm_up_is_refused`, `an_experiment_without_traces_runs_again_without_rerunning`, `a_run_that_delivered_nothing_keeps_its_trace` (M14b) | the same, `steady_state.rs` |
| every documented example accepted, every malformed invocation refused with its exit code (B2); `describe_is_fresh` and the walk-through over two-word commands (B3) | `taktsim-cli/tests/` |

## Consequences

- An agent reads a run without opening its files: one page of records at a time, the line
  as a picture, each replication's value beside the mean, and a store it can list and
  clean.
- `taktsim-components` gains `Domain::MESSAGES`, `Domain::message_name` and
  `ComponentType::SUMMARY`, and becomes 0.2.0 at the v0.2 release. A message that M15c or
  M17 adds needs a name: `message_name` matches without `_`, so the branch that merges
  second does not compile until it adds one. Their new types get `SUMMARY` entries in the
  same way; without them the diagram shows the id and type only.
- `taktsim-model` gains `Condition::eval_known`; the language and its rules for models do
  not change.
- `taktsim-run` gains §1's functions; `RunRequest` gains `keep_traces` in M14b. Its fields
  are public, so a caller that builds it without `..RunRequest::new()` must add the field.
  M14b changes none of the four paths of §7: it refuses `--no-traces` where three of them
  would need a trace, and keeps the trace where the fourth would.
- The CLI gains five commands, four of them in two groups; `describe.json` and the error
  table grow. No existing flag, field or exit code changes meaning.
- The golden experiment results gain `per_replication` in M14a; the commit says why (CLAUDE.md:
  a golden output changes only with an intended change).
- No new dependency: SHA-256 for the cursor is the `sha2` already in the tree (ADR-0021). No
  locked file changes.
- The Try it page gains a step in each pull request (CLAUDE.md, "The owner as user").

## Amendments

Written where they belong, marked "Amended by ADR-0033", in this pull request:

1. **Spec §5**, command table: `render` gives Mermaid now, SVG later; `trace query` names
   its record fields and its opaque cursor; `store list`, `store show` and `store remove`
   join the table. The run store bullet: listing, showing and removing are commands, and a
   run may be kept without its trace.
2. **Spec §10**: the CLI's command list gains `store`.
3. **ADR-0019 item 5**: "listing and removing runs are commands (v0.2)" names them; item 6:
   the page and the cursor of §3.
4. **ADR-0024 §3**: the `runs` row: `trace` describes the trace whether or not the store
   holds its file; the `metrics[].values` row: `per_replication` on an experiment's values.
   **§8**: `trace.takt` may be absent for a run kept with `--no-traces`, which is refused
   for a detected warm-up, and a run that delivered nothing with items alive keeps its
   trace; `--no-reuse` puts a trace back; an experiment document
   from before this ADR is compared, then replaced. **§10**: two-word command names in
   `describe`, the new `schema` names, and `render`, which no longer waits.
5. **ADR-0025 §5**: each replication's value is kept in the document (§4).
6. **ADR-0026 §4**: a run of a model with a detected warm-up is never stored without its
   trace, so its refold always finds it (§7).
7. **ADR-0025 §10**: an experiment document stored before this ADR is compared, then
   replaced (§4, O3); every other document is still never overwritten.

## One-way doors

None ships before the v0.2 release; the cost below is after it.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| Commands `render`, `trace query`, `store list`, `store show`, `store remove`; flags `--filter`, `--limit` (default 100, at most 10,000), `--cursor`, `--no-traces` | every script and agent | semver major (ADR-0019) | `describe_is_fresh`, the walk-through, CLI snapshots |
| Two-word command names in `describe` | every reader of `describe` | a format change of `taktsim-describe/1` | `every_command_has_its_facts`, the walk-through |
| The filter's fields, their types and the records each is on (§2), including `component` and `age` | every saved filter | semver major; adding a field is free | `pages_hold_every_match_once_in_order`, `age_is_the_time_since_creation` |
| A missing field is unknown, in three-valued logic | what every saved filter matches | semver major: either change alters matches silently | `a_missing_field_is_unknown`, `eval_known_agrees_with_eval_when_every_input_is_given` |
| `Flow`'s message names and the `kind` and `how` words | every saved filter on `Flow` | a package major version | `every_message_name_is_listed`, page snapshots |
| `taktsim-trace-page/1`: fields, records in trace order, `age` only when named, `next_cursor` present exactly when the scan stopped early | every reader of a page | a new format | `pages_hold_every_match_once_in_order`, `age_is_printed_only_when_named`, page snapshots, schema freshness |
| The cursor is opaque and bound to run, filter and index, not to the limit or the engine version | every reader that pages | only loosening is free | `a_cursor_is_bound_to_its_run_filter_and_index`, `the_limit_may_change_between_pages` |
| `per_replication`: `values` aligned with `runs`, `null` for undefined, its accuracy entries, present on every experiment value and absent on one run; an older document compared, then replaced | M15b, every reader of experiments | a format change; every stored experiment | `per_replication_follows_runs`, `per_replication_gives_the_value_and_interval`, `per_replication_keeps_censored`, `one_run_has_no_per_replication`, `an_older_experiment_document_is_compared_then_replaced` |
| `taktsim-diagram/1` and the diagram's shape: nodes `c<i>` in model order, shapes from `Ports`, `SUMMARY` lines, numbered leaving edges, the escaping | every saved diagram, the reference snapshots | a new format; snapshots change | `every_reference_diagram_is_a_snapshot`, `labels_are_escaped` |
| `taktsim-store-listing/1` and `taktsim-removal/1`; an experiment's runs, its pilot's included, folded into its entry; the order; no time in a listing | scripts that clean stores | a new format | `a_listing_has_no_time`, `listing_order_ends_with_the_id`, schema freshness |
| Removal rules R1: a run that belongs to an experiment is refused, an experiment removes its unshared runs, check-move-delete with documents first and rollback | what an agent may lose | semver major | `a_run_in_an_experiment_is_not_removed`, `a_pilot_run_belongs_to_its_experiment`, `removing_an_experiment_keeps_shared_runs`, `nothing_is_removed_if_one_id_is_refused`, `a_failed_move_is_rolled_back`, `documents_move_before_their_runs` |
| T2: a run kept without its trace; `runs[].trace` independent of it; `--no-reuse` gives a trace back; `store_format` stays 1 and no file is added | every store and reader of `trace` | a store rule; a result rule | `no_traces_gives_the_same_result_bytes`, `an_experiment_without_traces_runs_again_without_rerunning`, `no_reuse_gives_the_trace_back`, `a_trace_given_back_has_the_same_file_hash` |
| W1: `--no-traces` refused for a detected warm-up; a run that delivered nothing with items alive keeps its trace | what an agent can run without traces | none to loosen: refusing less is free, W2 can follow | `no_traces_with_a_detected_warm_up_is_refused`, `a_run_that_delivered_nothing_keeps_its_trace` |
| Error types of §8 and their exit codes, `store.unknown_id` for every unknown id | every agent's error handling | semver major | B2 tables, `documented_exit_codes` |
| `Domain::MESSAGES`, `Domain::message_name`, `ComponentType::SUMMARY`, `Condition::eval_known`, and §1's `taktsim-run` API | every package, every client | every package and client | doc tests, `every_message_name_is_listed` |

## Spec and code disagreements

| # | What | Where | Resolution |
| --- | --- | --- | --- |
| 1 | "One page of events"; a trace also holds item, note and decision records, which "which parts waited longest" needs | roadmap M14, spec §5 | a page holds records of every kind; `kind == 'event'` gives events alone (§2) |
| 2 | `render` gives "Mermaid or SVG", and ADR-0024 §10 says it "waits for the owner" | spec §5, ADR-0024 §10 | Mermaid now; SVG needs a layout engine and can come as a flag (§5); amendments 1 and 4 |
| 3 | `trace` is absent "if the run was not kept"; a run kept without its trace had no place | ADR-0024 §3 | §7: `trace` describes the trace either way; amendment 4 |
| 4 | ADR-0015 §4 makes a missing input an evaluation error; a note has no `item` | ADR-0015 §4 | a query evaluates in three-valued logic with `eval_known` (§2); models keep ADR-0015's rule, and the language does not change |
| 5 | ADR-0021: "a reader that only frames, such as `trace query`, can skip" unknown kinds; the query decodes, since `message` and `state` need the message | ADR-0021 | the record format must match, so there are no unknown kinds (§3) |
| 6 | `describe` walks one level of subcommands; ADR-0019 item 6 names `trace query` | `crates/taktsim-cli/src/describe.rs`, ADR-0024 §10 | leaves with two-word names (§1); amendment 4 |
| 7 | ADR-0025 §5 reads each counted run's metrics back from its `result.json`; for a steady-state experiment that is not the value the row uses | ADR-0025 §5, ADR-0026 §4 | each replication's value is the column after the window moved, kept in the document (§4); amendment 5 |
| 8 | ADR-0024 §8: reuse "returns it without running"; an experiment rebuilds from its runs and four paths read their traces (§7) | ADR-0024 §8, ADR-0025 §5, ADR-0026 §3 and §4, `crates/taktsim-run/src/experiment.rs` | `--no-traces` refused for a detected warm-up, and a run that delivered nothing keeps its trace (§7, W1); amendments 4 and 6 |
| 9 | An experiment document is never overwritten (ADR-0025 §10); one stored by v0.1.0 lacks `per_replication`, and development builds compute v0.1.0's ids | ADR-0025 §10, ADR-0031 §7 | compared, then replaced on a match (§4, O3); no locked file; amendments 4 and 7 |

## Questions for the owner

None. The owner asked that the ADR pick one of the two ways for an experiment's traces;
§7 picks running without keeping them, and the rest is engineering under "Roles". The
version bump that would have avoided §4's older documents touches a locked file and is the
release's, so this ADR does without it.

## Review of PR #105, and what changed

The thorough review (CHANGES NEEDED) found, and this revision answers:

1. Four paths read stored traces in an experiment (§7): named. The first revision kept a
   pilot's traces and fold files for other runs; the second pass passed it and suggested
   the simpler W1, which the lead chose: `--no-traces` refused for a detected warm-up, and a
   run that delivered nothing keeps its trace. Fold files stay as W2, deferred. The same
   experiment never reruns, and under W1 no stored run reruns at all.
2. Older experiment documents (§4): compared, then replaced (O3), with no locked file.
3. Removal across entries (§6): check, move with documents first and rollback, delete.
4. Pilot runs belong to their experiment (§6).
5. Component ids come from `model.json`, so the filter is checked before the trace opens (§2).
6. The third truth value: now chosen (U2), with the `or` case shown in `describe` (§2).
7. The cursor's check covers the index (§3).
8. `age` printed only when named, so pages without it skip chunks; the cost bound M14a
   measures (§3).
9. Exit tables completed: `store.result` where a command reads one result (`trace query`,
   `store show`; the listing and removal report or take an unreadable entry instead, so
   they do not give it), `store.not_a_store` for `store remove`; `trace.unknown_run` merged
   into `store.unknown_id`; `replay_stored` gives `trace.not_kept` (§8).
10. The listing's order ends with the id; `engine_version` per entry (§6).
11. `per_replication.accuracy` keeps the value's further entries, `censored` included (§4).
12. ADR-0024 §10's `render` line amended.

The second pass (PASS) added notes, answered here: `eval_known` reads every input, and an
unknown passes through `in` and unary `-` (§1, §2); the stream hash is checked only by a
page that read from the first record (§3); ADR-0025 §10 is marked amended (amendment 7);
a replacement whose first rename fails is exit 7 with nothing changed (§4).

## M14b: where the code differs from the text above

The pull request that builds M14b changed this ADR in these places, each written where it
belongs above:

1. `trace.not_kept`'s example ends with `--store <store>` (§7), so it runs into the store the
   query read from any directory; without it, the run went to the nearest store upward.
2. A run named together with every experiment it belongs to is removed with them, not
   refused (§6, R1): nothing an agent did not name is lost either way.
3. `traces_kept` counts the counted runs only; an experiment's `model_name` falls back to
   its next counted run, then to empty (§6).
4. The warning of a failed delete is `store.tmp_left`; the progress line of runs that kept
   their trace is `run.traces_kept` (§6, §7).
5. Under `--no-traces --no-reuse`, a run that keeps its trace anyway (it delivered nothing
   with units inside) gets it back too (§7): the same rule as when it is first stored.
6. The tests of the move and its rollback replace the rename with one that fails, so they
   are unit tests in `taktsim-run/src/admin.rs` (§9).

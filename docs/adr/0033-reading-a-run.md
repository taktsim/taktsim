# ADR-0033: Reading a run

- Status: proposed (accepted by review when its pull request merges)
- Date: 2026-12-06
- Blocks: M14 (M14a and M14b); used by M15a and M15b (each replication's value),
  M19 (the tutorial reads runs with these commands)
- Amends: spec §5 (command table, run store contract) and §10 (the CLI's commands);
  ADR-0019 items 5 and 6; ADR-0024 §3 (`runs[].trace`, `metrics[].values`), §8 (a run
  kept without its trace) and §10 (nested commands in `describe`, `schema` names);
  ADR-0025 §5 (each replication's value)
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
result documents, error names, and three additions to `taktsim-components`' public traits.
None changes a principle, the scope or anything public beyond the CLI's own contract, and
none adds a dependency. This ADR has no questions for the owner.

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
`route_decision`, `dispatch_decision`, `edge_condition`, `pick`. A test requires every
name `message_name` returns to be in `MESSAGES`, and every entry to be distinct.
`taktsim-components` 0.1.0 is published, so the two required items are a breaking change of
that crate; v0.2 releases it as 0.2.0 (ADR-0031 §7).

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
before the trace is opened, so a filter that does not type-check is refused with its
position and nothing is read.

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
| `component` | enum of the trace header's component ids | all | an event's target; the `by` of every other record |
| `from` | enum of the component ids | events | the sender; the component itself for a timer |
| `seq` | int | events | the event's sequence number |
| `item` | int | events that carry an item, `item_created`, `item_disposed` | the item's number |
| `age` | duration | the same records as `item` | `time` minus the time the item was created: 0 s on `item_created` |
| `how` | enum: `delivered`, `scrapped`, `consumed` | `item_disposed` | how the item left |
| `message` | enum of `Domain::MESSAGES` | events, notes, decisions | `Domain::message_name` |
| `state` | enum of every `STATES` entry of the registry's types, sorted, without duplicates | records whose message states one (`MessageFact::State`, ADR-0025 §1) | the state the component is in from now |

So `kind == 'item_disposed' and age > 20min` finds the parts that took longer than 20
minutes from creation to leaving, and `component == 'cut' and state == 'down'` when `cut`
failed. `age` counts from creation, so it includes time a blocked Source held the part; it
is not `lead_time` (ADR-0025 §2), which counts from release. Component ids, kinds, states
and messages are string literals checked against their enumeration, with ADR-0015's "did
you mean"; a component id with a hyphen is a plain string here (`component == 'weld-1'`).

**A record that lacks a field the filter names does not match.** ADR-0015 §4 reads every
input on every evaluation and makes a missing one an evaluation error. A trace query is not
a model: a note has no `item`, and that is no error. So the query evaluates the filter only
on a record that has every field it names, and every other record is skipped. The price is
one surprise, stated in the field's description in `describe`: `not (item == 5)` does not
match a note either, because a note has no `item` at all. A third truth value would explain
this better and costs a change to the evaluator; skipping costs nothing and can become that
later, since it only ever matches fewer records.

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
  "next_cursor": "1.48113.9f2c4e1ab0d377e5",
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
| `records` | at most `limit`, in trace order; each holds `index`, `kind`, `time` and `component`, and the fields of §2 that the record has, under the same names, present exactly when the filter could name them |
| `next_cursor` | present exactly when the scan stopped before the end of the trace |
| `scanned` | the record indices the page tested against the filter: from the cursor's index (0 without one), inclusive, to where it stopped, exclusive; the next cursor starts at `to` |
| `trace_records` | the trace's record count, from the run's result (`runs[].records`) |

Times and ages are duration strings, as everywhere in a result (ADR-0024 §3): the
largest unit that gives a whole number, else seconds with a fraction (`21min`, `1410s`,
`0.25s`), and they parse back exactly. A page holds no time of day and no absolute path, so the same store, run and
arguments give the same bytes on every target.

**Rules of a page.** It returns the matching records with index ≥ the cursor's (0 without
one), in order, until it holds `limit` or the trace ends. Read one after another, the pages
of a query hold every matching record exactly once, in trace order, whatever the limit and
whether or not it changes between pages: that is the property test of the roadmap. A page
may be empty with no cursor, when the last match ended the page before; finding out
earlier would cost a scan to the end.

**The cursor.**

| | K1. A record index in plain text | K2. Opaque: index plus a check of run and filter | K3. Opaque, state included (live items, position in bytes) |
| --- | --- | --- | --- |
| A cursor used with another run or filter | silently returns a different set | refused | refused |
| Size | a number | about 30 characters | unbounded: up to 1,000,000 items alive (ADR-0028) |
| Readers depend on its content | yes | no | no |
| Lets a page start mid-file | no | no | yes |

**K2.** The cursor is `1.<next index>.<check>`, where `1` is the cursor's format and
`check` the first 16 hex digits of SHA-256 over JCS of `{"cursor_format": 1, "filter":
<canonical text or null>, "run_id": <id>}`. It is **opaque**: `describe` says to pass back
`next_cursor` as given, and its content is not part of the contract; only its validity is.
The limit is not in it, so a reader can change the page size. A cursor is valid for the run
and the filter it was issued for, by any build that reads its format. It does not depend on
the engine version: it points into a stored trace, whose bytes never change. A cursor that
does not read, carries another format, does not match the run and filter, or points past the
trace's end is exit 1, type `trace.cursor`, path `--cursor`, with the fix to start again
without it.

**How a page reads.** `age` needs each item's creation time, and items created before the
cursor matter, so every page reads the trace from its first record, holding only one chunk
and a map of the items alive at the scan point (bounded by ADR-0028's 1,000,000; tens of
MiB at worst, an estimate). A page costs time linear in how far it reads, not in what it
returns. That is the price of K2's small cursor; skipping chunks by their header (ADR-0021)
when nothing before the cursor is needed is an optimization the cursor already allows. Every
record returned comes from a chunk whose CRC was checked; a page that reaches the end also
checks the end marker and the stream hash. The measurements go in the M14a pull request,
from the CI proxy runner (ADR-0010).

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
  mean.
- `per_replication.accuracy` says once what each entry is: one replication's value, with
  no interval. So the numbers state their accuracy, as spec §5 and principle 4 require,
  without an entry per number.
- **Present on every value of a document asked for as an experiment** (a seed list or a
  precision target), whatever the number of counted runs, including a partial one
  (`budget_exhausted`, 14 of 20). Absent on one run's document and on a model that draws
  nothing (ADR-0025 §4's "M7's path"), where the value is the run's own.
- The values are the column the row was computed from, so its mean and interval follow
  from them: a test recomputes `value` and the interval from `values` with
  `taktsim_stats`, bit for bit. For a terminating experiment each entry equals that run's
  own `result.json`; for a steady-state experiment, its refold over the experiment's window.
- The format stays `taktsim-result/1`: results are open records (ADR-0024 §2), and a new
  optional key breaks no reader. An experiment document stored by v0.1.0 has none; its runs'
  ids carry the 0.1.0 package version, so the 0.2.0 release never reuses it. Until that
  version bump, a development build can reuse such a document without the key; the
  golden experiment results gain it in M14a, and the commit says why.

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
  0.08}`). `Flow` names: Source `interarrival`, `variants`, `batch`; Machine `cycle_time`, `capacity`,
  `mtbf`, `mttr`, `setup`; Buffer `capacity`, `discipline`; Sink none.
- **Shapes** come from the type's `Ports` (ADR-0022 §3), not its name: a stadium `([…])`
  for a type with only an outlet or only an inlet, where units enter or leave; a rectangle
  for both; a hexagon for `Ports::None`, which is in no edge.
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

**`store show`** prints the stored `result.json` of a run or an experiment byte for byte,
as `run` prints a reused one (ADR-0024 §8). It is how an agent reads an earlier result,
each replication's value included (§4), from an id alone, without the model file and the
flags it ran with (ADR-0019 item 5: "later commands take an id"). An experiment id without a
document, one cut short (ADR-0025 §10), is `store.unknown_id` with that reason.

**The listing**, format `taktsim-store-listing/1`:

```json
{
  "experiments": [
    {"bytes": 10412991, "complete": true, "experiment_id": "exp-1f…", "model_hash": "56d6…",
     "model_name": "line-a", "runs": 20, "stop_reason": "seeds_finished", "traces_kept": 20}
  ],
  "format": "taktsim-store-listing/1",
  "runs": [
    {"bytes": 498001, "end_time": "8h", "events": 9585, "model_hash": "56d6…",
     "model_name": "line-a", "run_id": "taktsim-core-9a…", "seed": 42, "stop_reason": "horizon",
     "trace_kept": true}
  ],
  "store_format": 1,
  "tmp": {"bytes": 0, "entries": 0},
  "unreadable": []
}
```

- `experiments` lists every experiment document. `runs` lists the runs **no experiment
  refers to**; an experiment's own runs are counted on its entry, and `store show <exp-id>`
  lists them. So a store with one experiment of 100,000 seeds lists in one line, not
  100,000.
- `bytes` is the size of the files an entry would free if removed (an experiment: its
  document and the runs no other experiment refers to). `trace_kept` and `traces_kept`
  say which traces are in the store (§7).
- Order: by `model_name`, then `model_hash`, then seed or id. No time of any kind: the
  store keeps none, and a file's modification time would make the listing differ between
  two copies of one store.
- `model_name` is `model.name` from the run's `model.json`; an experiment's from its first
  run's.
- `unreadable` lists, with `path` and `reason`, an entry whose files do not read, without
  failing the listing. `store remove` takes its id like any other; an unreadable experiment
  document names no runs, so removing it removes only the document, and it refuses no run.
- `tmp` counts what interrupted runs left (ADR-0025 §9). M14 does not remove it: a `tmp/`
  entry may belong to a process still running, and the store has no lock to tell
  (ADR-0024 §8, B1).

**Removing.**

| | R1. Remove what is named; refuse a run an experiment refers to | R2. Remove what is named; leave experiments pointing at nothing | R3. Remove what is named and every experiment that refers to it |
| --- | --- | --- | --- |
| A stored experiment always has its runs | yes | no | yes |
| An agent can lose an experiment it did not name | no | no | yes |
| Frees an experiment's space in one call | yes, by its id | no | yes |

**R1.** `store remove <run-id>` removes `runs/<id>/`. A run that a stored experiment
document refers to is refused, exit 1, `store.run_in_experiment`, naming the experiments,
with the example `taktsim store remove <experiment-id>`. `store remove <exp-id>` removes
`experiments/<id>/` and each of its runs that no other stored experiment refers to; the
result says which stayed and why. Experiments that share runs (ADR-0025 §4, S1) keep them.

- Several ids in one call are checked first; if any is unknown or refused, nothing is
  removed.
- **All or nothing per entry.** An entry is renamed into `tmp/` first, then deleted, so no
  reader sees half a run, and a removal that fails leaves the entry in place. On Windows a
  rename fails while another process holds a file of the entry open: exit 7, `store.write`,
  nothing removed.
- It removes nothing outside `runs/` and `experiments/`, takes ids only, never paths, and
  never touches a model: runs are a cache (ADR-0024 §8's `.gitignore`).
- The result, format `taktsim-removal/1`: `{format, removed: {experiments, runs}, kept:
  [{run_id, reason: "in_experiment", experiments}], bytes}`.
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

- **`run --no-traces`**: each run this invocation computes is folded from its trace in
  `tmp/` as today (ADR-0024 §3), checked as today (the no-draw check run, ADR-0024 §5), and
  then committed without `trace.takt`. A steady-state experiment knows its window before
  its counted runs, since its pilot runs first (ADR-0030), so it folds each run over its own
  warm-up and over the experiment's window while the trace is still in `tmp/` (ADR-0026 §3).
  `--no-traces` never removes a trace already in the store; only `store remove` removes.
- **The result does not depend on it.** `runs[].trace` describes the run's trace, its bytes,
  formats and stream hash, whether or not the store holds the file; whether
  `runs/<id>/trace.takt` exists is a fact of the store, not of the result. So the run id, the
  experiment id and every byte of `result.json` are the same with and without the flag, and
  ADR-0025 §10's "the same id, the same bytes" holds. This amends ADR-0024 §3, which made
  `trace` absent only for a run that was not kept at all.
- **Reuse (ADR-0024 §8)** returns a stored result as before, whether or not its trace is
  kept, and runs nothing. One exception: a steady-state experiment that needs to refold a
  stored run over a window other than its own (ADR-0026 §4) and finds no trace runs that
  replication again, compares it as `--no-reuse` does, and uses the new trace.
- **Getting a trace back** is `--no-reuse`, which already reruns and compares, never
  overwriting (ADR-0024 §8): the new trace's stream hash must equal the stored result's
  `trace.stream_hash`, and the rest of the result must match, or exit 2, `run.store_differs`.
  On a match the trace is put in place by rename, unless `--no-traces` is given too. Nothing
  else restores a trace on its own, so a reused experiment of 1,000 runs never reruns 1,000
  replications without being asked.
- **`trace query` on a run without its trace** is exit 1, `trace.not_kept`. Its example is
  the command that gives the trace back from the store alone: `taktsim run <store>/runs/<id>/
  model.json --seed <seed> --no-reuse` (no `--seed` for a run without one). The stored model
  hashes to the model hash, so it runs to the same id (`the_stored_model_reproduces_the_run`
  already pins it). `trace query` itself never runs anything: it is a read (spec §5,
  "idempotent reads, explicit writes").
- `store_format` stays 1. Reuse never opens a trace (ADR-0024 §8), so a run without one
  harms no earlier build that reads the store, and the layout needs no new number.

What the owner asked for holds: a result stays reproducible from model, seed and
engine version, and the stream hash in the result proves that a regenerated trace is the
one the numbers came from.

## 8. Errors, exit codes and `describe`

New error types, each with `path`, `found`, `allowed` and, for exit 1, `example`
(ADR-0024 §9):

| Type | Exit | Command | When |
| --- | --- | --- | --- |
| `trace.filter` | 1 | `trace query` | the filter does not parse or type-check (§2); with `line` and `column` |
| `trace.cursor` | 1 | `trace query` | a cursor that does not read, of another format, run or filter, or past the end (§3) |
| `trace.unknown_run` | 1 | `trace query` | no run with this id in the store; an experiment id says to take one of its `runs[].run_id` |
| `trace.not_kept` | 1 | `trace query` | the run is stored without its trace (§7); from M14a for a store edited by hand |
| `trace.format` | 7 | `trace query` | the stored trace's record or message format is not this build's (§3) |
| `trace.read` | 7 | `trace query` | the stored trace is damaged: the block, the byte offset, what was found (ADR-0021) |
| `store.unknown_id` | 1 | `store show`, `store remove` | no run or experiment document with this id |
| `store.run_in_experiment` | 1 | `store remove` | the run belongs to a stored experiment (§6) |

`trace.read` and `trace.format` are exit 7, not 2: nothing ran, and the stored file cannot
be read (ADR-0019 item 3). A malformed id is `args.invalid_value` at `<run-id>` or `<id>`.
A trace query also gives `store.format` and `store.read` (exit 7) as `run` does.

| Command | Writes | Exit codes and error types |
| --- | --- | --- |
| `render <MODEL>` | nothing | 0; 1 `args.*`, `model.*`; 7 `io.stdout`, `model.io`; 101 `internal.*` |
| `trace query <RUN_ID>` | nothing | 0; 1 `args.*`, `trace.filter`, `trace.cursor`, `trace.unknown_run`, `trace.not_kept`; 7 `io.stdout`, `store.format`, `store.read`, `trace.format`, `trace.read`; 101 `internal.*` |
| `store list` | nothing | 0; 1 `args.*`; 7 `io.stdout`, `store.format`, `store.read`; 101 |
| `store show <ID>` | nothing | 0; 1 `args.*`, `store.unknown_id`; 7 `io.stdout`, `store.format`, `store.read`; 101 |
| `store remove <ID>…` | removes runs and experiment documents from the run store | 0; 1 `args.*`, `store.unknown_id`, `store.run_in_experiment`; 7 `io.stdout`, `store.format`, `store.read`, `store.write`; 101 |
| `run` | unchanged, plus `--no-traces` | unchanged: getting a trace back that differs is the existing `run.store_differs` |

None is long-running: a trace query reads at most one trace, a listing one store. None
needs a person. Each has one example in `describe`, such as `taktsim trace query
taktsim-core-… --filter "kind == 'item_disposed' and age > 20min" --format json`.

**`describe` (B3).** The leaves of §1, with the arguments and flags the parser holds. New
value names join ADR-0024 §10's closed table: `RUN_ID` (a run id), `ID` (a run or
experiment id), `FILTER` (a condition over the fields of §2, which the help text lists),
`LIMIT` (1 to 10,000), `CURSOR` (the page's `next_cursor`, as given). The result schemas of
the new documents sit in `describe`, as `result` does, and `taktsim schema` gains the names
`trace-page`, `diagram`, `store-listing` and `removal`. `describe.json` is regenerated and
committed in each pull request.

**B2.** Each new command has a table of malformed invocations in
`crates/taktsim-cli/tests/`, each with a path-level JSON error and its documented exit
code: a filter with a syntax error, a type error, an unknown field, an unknown component and
a wrong case keyword; a limit of 0 and of 10,001; a cursor that is garbage, for another
filter, for another run, and past the end; an unknown and a malformed id; an invalid model
for `render`.

## 9. Tests

From the roadmap, with where each runs:

| Test | Where |
| --- | --- |
| `pages_hold_every_match_once_in_order`: proptest over generated filters and limits on stored reference runs, the limit varying between pages | `taktsim-run/tests/trace_query.rs` |
| `a_filter_that_does_not_type_check_gives_its_position`, `the_example_of_a_filter_error_type_checks` | the same |
| `a_record_without_a_named_field_does_not_match` | the same |
| `a_cursor_is_bound_to_its_run_and_filter`, `the_limit_may_change_between_pages`, `a_cursor_past_the_end_is_refused` | the same |
| `age_is_the_time_since_creation`, against a fold of item records written by hand | the same |
| `every_message_name_is_listed`, over every `FlowMessage` | `taktsim-components` |
| a page of each reference model, as an `insta` snapshot | `taktsim-run/tests/reference_models.rs` |
| `every_reference_diagram_is_a_snapshot`, `the_diagram_is_a_function_of_the_system`, `yaml_and_json_give_one_diagram`, `labels_are_escaped` (proptest over ids and conditions with `"`, `#`, `<`, backtick) | `taktsim-run/tests/render.rs` |
| `per_replication_follows_runs`, `per_replication_gives_the_value_and_interval` (bit for bit), `each_replication_equals_its_run` (terminating), `each_replication_equals_its_refold` (steady state), `one_run_has_no_per_replication` | `taktsim-run/tests/experiments.rs`, `steady_state.rs` |
| `a_removed_run_runs_again_to_the_same_bytes`, `a_run_in_an_experiment_is_not_removed`, `removing_an_experiment_keeps_shared_runs`, `nothing_is_removed_if_one_id_is_refused`, `a_listing_has_no_time` (M14b) | `taktsim-run/tests/store.rs` |
| `no_traces_gives_the_same_result_bytes`, `no_reuse_gives_the_trace_back`, `a_trace_given_back_has_the_same_file_hash`, `no_traces_never_removes_a_kept_trace`, `a_steady_state_refold_without_a_trace_reruns` (M14b) | the same |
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
- `taktsim-run` gains §1's functions; `RunRequest` gains `keep_traces` in M14b. Its fields
  are public, so a caller that builds it without `..RunRequest::new()` must add the field.
- The CLI gains five commands, four of them in two groups; `describe.json` and the error table grow. No
  existing flag, field or exit code changes meaning.
- No new dependency: SHA-256 for the cursor is the `sha2` already in the tree (ADR-0021).
- A trace query on a long trace costs a scan from the start per page (§3). If that matters,
  skipping chunks is open, and the cursor need not change.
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
   **§8**: `trace.takt` may be absent for a run kept with `--no-traces`, and `--no-reuse`
   puts it back. **§10**: two-word command names in `describe`, and the new `schema` names.
5. **ADR-0025 §5**: each replication's value is kept in the document (§4).

## One-way doors

None ships before the v0.2 release; the cost below is after it.

| Door | Commits to | Cost to reverse | Test that proves it |
| --- | --- | --- | --- |
| Commands `render`, `trace query`, `store list`, `store show`, `store remove`; flags `--filter`, `--limit` (default 100, at most 10,000), `--cursor`, `--no-traces` | every script and agent | semver major (ADR-0019) | `describe_is_fresh`, the walk-through, CLI snapshots |
| Two-word command names in `describe` | every reader of `describe` | a format change of `taktsim-describe/1` | `every_command_has_its_facts`, the walk-through |
| The filter's fields, their types and the records each is on (§2), including `component` and `age`; a record without a named field does not match | every saved filter | semver major; adding a field is free | `pages_hold_every_match_once_in_order`, `a_record_without_a_named_field_does_not_match`, `age_is_the_time_since_creation` |
| `Flow`'s message names and the `kind` and `how` words | every saved filter on `Flow` | a package major version | `every_message_name_is_listed`, page snapshots |
| `taktsim-trace-page/1`: fields, records in trace order, `next_cursor` present exactly when the scan stopped early | every reader of a page | a new format | `pages_hold_every_match_once_in_order`, page snapshots, schema freshness |
| The cursor is opaque and bound to run and filter, not to the limit or the engine version | every reader that pages | only loosening is free | `a_cursor_is_bound_to_its_run_and_filter`, `the_limit_may_change_between_pages` |
| `per_replication`: `values` aligned with `runs`, `null` for undefined, one accuracy entry for the list, present on every experiment value and absent on one run | M15b, every reader of experiments | a format change; every stored experiment | `per_replication_follows_runs`, `per_replication_gives_the_value_and_interval`, `one_run_has_no_per_replication` |
| `taktsim-diagram/1` and the diagram's shape: nodes `c<i>` in model order, shapes from `Ports`, `SUMMARY` lines, numbered leaving edges, the escaping | every saved diagram, the reference snapshots | a new format; snapshots change | `every_reference_diagram_is_a_snapshot`, `labels_are_escaped` |
| `taktsim-store-listing/1` and `taktsim-removal/1`; experiments' runs folded into their entry; no time in a listing | scripts that clean stores | a new format | `a_listing_has_no_time`, schema freshness |
| Removal rules R1: a run in an experiment is refused, an experiment removes its unshared runs, all or nothing | what an agent may lose | semver major | `a_run_in_an_experiment_is_not_removed`, `removing_an_experiment_keeps_shared_runs`, `nothing_is_removed_if_one_id_is_refused` |
| T2: a run kept without its trace; `runs[].trace` independent of it; `--no-reuse` gives it back; `store_format` stays 1 | every store and reader of `trace` | a store rule; a result rule | `no_traces_gives_the_same_result_bytes`, `no_reuse_gives_the_trace_back`, `a_trace_given_back_has_the_same_file_hash` |
| Error types of §8 and their exit codes | every agent's error handling | semver major | B2 tables, `documented_exit_codes` |
| `Domain::MESSAGES`, `Domain::message_name`, `ComponentType::SUMMARY`, and §1's `taktsim-run` API | every package, every client | every package and client | doc tests, `every_message_name_is_listed` |

## Spec and code disagreements

| # | What | Where | Resolution |
| --- | --- | --- | --- |
| 1 | "One page of events"; a trace also holds item, note and decision records, which "which parts waited longest" needs | roadmap M14, spec §5 | a page holds records of every kind; `kind == 'event'` gives events alone (§2) |
| 2 | `render` gives "Mermaid or SVG" | spec §5 | Mermaid now; SVG needs a layout engine and can come as a flag (§5); amendment 1 |
| 3 | `trace` is absent "if the run was not kept"; a run kept without its trace had no place | ADR-0024 §3 | §7: `trace` describes the trace either way; amendment 4 |
| 4 | ADR-0015 §4 makes a missing input an evaluation error; a note has no `item` | ADR-0015 §4 | the query evaluates only records that have every named field (§2); the expression language does not change |
| 5 | ADR-0021: "a reader that only frames, such as `trace query`, can skip" unknown kinds; the query decodes, since `message` and `state` need the message | ADR-0021 | the record format must match, so there are no unknown kinds (§3) |
| 6 | `describe` walks one level of subcommands; ADR-0019 item 6 names `trace query` | `crates/taktsim-cli/src/describe.rs`, ADR-0024 §10 | leaves with two-word names (§1); amendment 4 |
| 7 | ADR-0025 §5 reads each counted run's metrics back from its `result.json`; for a steady-state experiment that is not the value the row uses | ADR-0025 §5, ADR-0026 §4 | each replication's value is the column after the window moved, kept in the document (§4); amendment 5 |

## Questions for the owner

None. The owner asked that the ADR pick one of the two ways for an experiment's traces;
§7 picks running without keeping them, and the rest is engineering under "Roles".

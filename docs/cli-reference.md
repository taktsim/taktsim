# CLI reference

<!-- Generated from `taktsim describe all` by `the_cli_reference_is_fresh` (crates/taktsim-cli/tests/cli_reference.rs); do not edit. -->

Every command of `taktsim` 0.5.0, as `taktsim describe all` prints it (format `taktsim-describe/2`). An agent reads the same in JSON; `taktsim schema <name>` prints the schemas named below. The tutorial uses them in order: [the agent tutorial](tutorial.md).

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | success |
| 1 | invalid input: arguments, model, data, unknown run id; nothing ran |
| 2 | run failed: invariant or conservation violation, engine error |
| 3 | budget exhausted: partial result printed, with the stop reason |
| 4 | interrupted: partial result printed, with the stop reason |
| 5 | check not passed; the result itself is complete and valid |
| 6 | a person's confirmation is required |
| 7 | I/O failure: a file or the run store cannot be read or written, or stdout cannot be written |
| 101 | internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault |

With `--format json`, an error is one JSON line on stderr, with its `type`, `path`, `found`, `allowed` and `example` or `fix` (`taktsim schema error`). As text, the default, it is a line `error[<type>] <path>: <message>` followed by `found`, `allowed` and `example` or `fix`, one per line.

## Metrics

What a run reports, by kind: its forms, the component types it takes, its unit, whether `compare` can check it, and what its name does not say. A check names one form, such as `throughput(sink)`.

| Metric | Forms | Takes | Unit | Comparable | Meaning |
| --- | --- | --- | --- | --- | --- |
| `created` | `created(<id>)` | any | items | no |  |
| `delivered` | `delivered(<id>)` | any | items | no |  |
| `scrapped` | `scrapped(<id>)` | any | items | no |  |
| `consumed` | `consumed(<id>)` | any | items | no |  |
| `items_at_start` | `items_at_start` | any | items | no |  |
| `items_alive` | `items_alive` | any | items | no |  |
| `held` | `held(<id>)` | `Source` | items | no | Units created that nothing has room for yet; not in `wip()` nor `lead_time`. |
| `inspected` | `inspected(<id>)` | `Inspection` | outcomes | no |  |
| `lead_time` | `lead_time(<id>)` | `Sink` | s | yes | From when the first station or buffer takes a unit to its delivery, nights included. A trace's `age` also has the wait in the Source. |
| `oee` | `oee(<id>)` | `Assembly`, `Inspection`, `Machine`, `Split` | share | yes | Of planned time, without `off`. Waiting and `setup` lower it. |
| `order_completion` | `order_completion()` | any | s | yes | From the start of the run to when the last unit of an order has left. `compare` checks it against the plant's list, order by order. |
| `order_lateness` | `order_lateness()` | any | s | no |  |
| `order_lead_time` | `order_lead_time()` | any | s | no | From the release date, not the first unit's start. |
| `order_on_time` | `order_on_time()` | any | share | no |  |
| `order_on_time_in_full` | `order_on_time_in_full()` | any | share | no |  |
| `order_scrapped` | `order_scrapped()` | any | items | no |  |
| `order_status` | `order_status()` | any | orders | no |  |
| `outcome_shares` | `outcome_shares(<id>)` | `Inspection` | share | no |  |
| `setup_share` | `setup_share(<id>)` | `Assembly`, `Line`, `Machine`, `Split` | share | yes | Of planned time, without `off`. |
| `setups` | `setups(<id>)` | `Assembly`, `Line`, `Machine`, `Split` | setups | no |  |
| `state_shares` | `state_shares(<id>)` | `Assembly`, `Equipment`, `Inspection`, `Line`, `Machine`, `Operator`, `ShiftCalendar`, `Source`, `Split` | share | yes | Nights count, as `off`. `starved` waits for another station, `idle` for a Source with no station between. Of an Operator: of the time of all its people. |
| `stop_length` | `stop_length(<id>)` | `Assembly`, `Inspection`, `Machine`, `Split` | s | yes | How long each stop that ended took, without `off` and planned stops of the calendar; one still under way has none. |
| `stop_share` | `stop_share(<id>)` | `Assembly`, `Inspection`, `Line`, `Machine`, `Split` | share | no | Of planned time, without `off`. |
| `stops` | `stops(<id>)` | `Assembly`, `Inspection`, `Machine`, `Split` | stops | yes | Stops that began, one still under way at the end included. |
| `throughput` | `throughput(<id>)` | `Sink` | items/s | yes |  |
| `utilization` | `utilization(<id>)` | `Assembly`, `Inspection`, `Machine`, `Split` | share | no | Of the whole time, nights too; units in a cycle over places. |
| `wip` | `wip(<id>)`, `wip()` | `Assembly`, `Buffer`, `Inspection`, `Machine`, `Split` | items | yes |  |

## Commands

- [`describe`](#taktsim-describe): Print the commands and the exit codes, or all about one command, as one JSON document
- [`schema`](#taktsim-schema): Print the JSON Schema of a model file, a part of one, or a document that a command reads or prints
- [`validate`](#taktsim-validate): Check a model without running it
- [`run`](#taktsim-run): Run a model and keep the run in the run store
- [`render`](#taktsim-render): Draw a model's flow as a Mermaid diagram, for a person to check
- [`shapes`](#taktsim-shapes): Check the shapes that `view` draws of stations and units, in `line.shapes.yaml` beside `line.yaml`; a trial that any version may change
- [`view`](#taktsim-view): Show a model in the browser, moving, and follow its files while they are edited, until Ctrl+C
- [`view focus`](#taktsim-view-focus): Point a person to a component at a moment, in the page of a `taktsim view` that is running on this machine
- [`check-data`](#taktsim-check-data): Find gaps and impossible values in a plant's data, each with its row
- [`compare`](#taktsim-compare): Compare a stored run or experiment with measured data, check by check
- [`calibrate`](#taktsim-calibrate): Fit values of a model to measured data, and judge it by data kept back
- [`stop-costs`](#taktsim-stop-costs): Say what each recorded stop of a day cost in parts, and how many parts are missing beside them
- [`sweep`](#taktsim-sweep): Run a model with one value at several settings, and say which is best or cannot be told from the best
- [`explain`](#taktsim-explain): Say which change brings most in a model that was run: try a small improvement of each part of it and rank them by what each gains
- [`what-if`](#taktsim-what-if): Compare two stored runs or experiments, paired by seed: each value's difference with its interval and verdict, and the share of replications that reach a target
- [`trace query`](#taktsim-trace-query): Print one page of the records of a stored run's trace that a filter matches, and the cursor of the next page
- [`store list`](#taktsim-store-list): List the experiments, and the runs outside them, with what removing each would free
- [`store show`](#taktsim-store-show): Print the stored result of a run or an experiment, byte for byte
- [`store remove`](#taktsim-store-remove): Remove runs and experiments, with their runs that no other experiment needs; all or nothing

## `taktsim describe`

Print the commands and the exit codes, or all about one command, as one JSON document.

- Writes: nothing.
- Long-running: no.
- With `--format json`: `taktsim-describe/2` (`taktsim schema describe`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<command> …` | string | no |  | `describe`, `schema`, `validate`, `run`, `render`, `shapes`, `view`, `view focus`, `check-data`, `compare`, `calibrate`, `stop-costs`, `sweep`, `explain`, `what-if`, `trace`, `trace query`, `store`, `store list`, `store show`, `store remove`, `all` | The command to describe, such as `run` or `trace query`; `trace` or `store` for each of its commands, or `all` for every command and metric. Without it, the list |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print errors and warnings on stderr: `json` and `json-summary` are JSON Lines. The result on stdout is the same JSON under every value |

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: none.

```sh
taktsim describe run
```

## `taktsim schema`

Print the JSON Schema of a model file, a part of one, or a document that a command reads or prints.

- Writes: nothing.
- Long-running: no.
- With `--format json`: `https://json-schema.org/draft/2020-12/schema`.

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<type>` | string | yes |  | `all`, `model`, `result`, `validation`, `error`, `trace-page`, `diagram`, `store-listing`, `removal`, `checks`, `observations`, `layout`, `shapes`, `shapes-check`, `data-quality`, `comparison`, `what-if`, `sweep`, `explain`, `calibration`, `certificate`, `stop-costs`, `result-summary`, `comparison-summary`, `what-if-summary`, `view-focus`, `describe`, `Assembly`, `Buffer`, `Equipment`, `Inspection`, `Line`, `Machine`, `Operator`, `ShiftCalendar`, `Sink`, `Source`, `Split`, `components`, `control`, `exceptions`, `experiment`, `fill`, `flow`, `include`, `materials`, `observe`, `orders`, `products`, `recorded`, `shifts` | What to print the schema of: `all` or `model`, a section of a model file such as `orders`, a component type, or a document: `result`, `validation`, `error`, `trace-page`, `diagram`, `store-listing`, `removal`, `checks`, `observations`, `layout`, `shapes`, `shapes-check`, `data-quality`, `comparison`, `calibration`, `certificate`, `what-if`, `sweep`, `explain`, `stop-costs`, `result-summary`, `comparison-summary`, `what-if-summary`, `view-focus` or `describe` |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print errors and warnings on stderr: `json` and `json-summary` are JSON Lines. The result on stdout is the same JSON under every value |

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: none.

```sh
taktsim schema Machine
```

## `taktsim validate`

Check a model without running it.

- Writes: nothing.
- Long-running: no.
- With `--format json`: `taktsim-validation/1` (`taktsim schema validation`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<model>` | path | yes |  |  | The model file, `.yaml`, `.yml` or `.json` |
| `--set …` | override | no |  |  | A value changed before the model is checked, `<PATH>=<VALUE>`, such as `components.buffer.capacity=40 parts`: a new version of the model, with its own hash. Repeat it for more. `format`, `include`, `flow`, `control`, `observe`, and a component's `id` and `type`, cannot be set: edit the file |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Input schemas:

- `<model>`: `taktsim schema model`

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `model.*`, `set.*`.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `model.io`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: `model.unused_calendar`, `model.stop_at_start`, `model.source_without_orders`, `model.exceptions_outside_run`, `model.stops_not_drawn`, `model.recorded_outside_run`.

```sh
taktsim validate line.yaml --format json
```

## `taktsim run`

Run a model and keep the run in the run store.

- Writes: a run in the run store.
- Long-running: yes.
- Budget: `--max-runs`, `--max-seconds` (both, with `experiment.precision`, and for a list of more than 1000 seeds; a shorter list is its own budget); at most 100000 seeds.
- With `--format json`: `taktsim-result/1` (`taktsim schema result`).
- With `--format json-summary`: `taktsim-result-summary/1` (`taktsim schema result-summary`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<model>` | path | yes |  |  | The model file, `.yaml`, `.yml` or `.json` |
| `--seed …` | seeds | no |  |  | The seed, over `model.seed`; a model that draws nothing has none. Repeat it, or give a range such as `1..20`, for an experiment over several seeds; with `experiment.precision`, one seed is the first of a sequence |
| `--horizon` | duration | no |  |  | Another horizon: a new version of the model, with its own hash |
| `--set …` | override | no |  |  | A value changed before the model is checked, `<PATH>=<VALUE>`, such as `components.buffer.capacity=40 parts`: a new version of the model, with its own hash, the same as the file edited the same way. Repeat it for more. `format`, `include`, `flow`, `control`, `observe`, and a component's `id` and `type`, cannot be set: edit the file |
| `--store` | path | no |  |  | The run store; otherwise the nearest `.taktsim/` upward, else one here |
| `--max-events` | integer | no |  |  | The most events to process; a run stopped by it is partial and exits 3 |
| `--max-runs` | integer | no |  |  | The most replications of an experiment; required with `experiment.precision` and for more than 1000 seeds |
| `--max-seconds` | integer | no |  |  | The most wall-clock seconds of an experiment; required with `experiment.precision` and for more than 1000 seeds. Only how many replications count depends on it |
| `--threads` | integer | no |  |  | The most replications at once; otherwise as many as the cores. Fewer run if `--max-memory-mib` holds fewer, or if with `--no-traces` their temporary files would take more than 4 GiB. No byte of a result depends on it |
| `--max-memory-mib` | integer | no |  |  | The memory replications at once may take, in MiB; 2048 otherwise. The first replication that runs goes alone and gives the estimate per replication |
| `--no-reuse` | boolean | no |  |  | Run even if the store has this run, and compare; it is never overwritten. A stored run without its trace gets it back |
| `--no-traces` | boolean | no |  |  | Keep the runs this computes without their trace; the result is the same bytes. Refused for a warm-up MSER-5 detects. A trace already stored stays |
| `--details` | boolean | no |  |  | As text, also the technical lines: the seeds, each value with its error bar in the JSON document's units and names, every note on accuracy, and the progress lines on stderr. `--format json` holds all of it either way |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Input schemas:

- `<model>`: `taktsim schema model`

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `model.*`, `run.no_seed`, `run.seed_out_of_range`, `run.duplicate_seed`, `run.no_budget`, `run.budget_too_small`, `run.budget_too_large`, `run.seed_list_with_precision`, `run.no_traces_with_detected_warm_up`, `run.build`, `set.*`.
- **2**: run failed: invariant or conservation violation, engine error. Errors: `run.component_failed`, `run.invariant_violated`, `run.conservation_violated`, `run.item_not_received`, `run.engine`, `run.failed`, `run.metrics_differ`, `run.stalled`, `run.standstill`, `run.clock_stopped`, `run.too_many_items`, `run.no_draw_claim_false`, `run.store_differs`, `run.stored_run_differs`, `run.trace_format`, `run.replay_differs`, `run.kpi_conservation`, `run.kpi_undeclared_state`, `run.kpi_no_end`, `run.windows_differ`, `run.thread_pool`.
- **3**: budget exhausted: partial result printed, with the stop reason.
- **4**: interrupted: partial result printed, with the stop reason.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `model.io`, `store.format`, `store.not_a_store`, `store.read`, `store.result`, `store.write`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: `model.unused_calendar`, `model.stop_at_start`, `model.source_without_orders`, `model.exceptions_outside_run`, `model.stops_not_drawn`, `model.recorded_outside_run`, `run.flag_unused`, `run.large_traces`, `run.seed_unused`, `run.no_signal_handler`, `run.certificate_stale`, `run.certificate_unreadable`.

Progress lines: `run.store`, `run.traces_missing`, `run.traces_kept`, `run.threads`, `run.ended`, `run.certificate`, `run.no_certificate`.

```sh
taktsim run line.yaml --seed 1..10 --format json-summary
```

## `taktsim render`

Draw a model's flow as a Mermaid diagram, for a person to check.

- Writes: nothing.
- Long-running: no.
- With `--format json`: `taktsim-diagram/1` (`taktsim schema diagram`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<model>` | path | yes |  |  | The model file, `.yaml`, `.yml` or `.json` |
| `--set …` | override | no |  |  | A value changed before the model is checked, `<PATH>=<VALUE>`, such as `components.buffer.capacity=40 parts`: a new version of the model, with its own hash. Repeat it for more. `format`, `include`, `flow`, `control`, `observe`, and a component's `id` and `type`, cannot be set: edit the file |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Input schemas:

- `<model>`: `taktsim schema model`

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `model.*`, `set.*`.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `model.io`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: none.

```sh
taktsim render line.yaml --format json
```

## `taktsim shapes`

Check the shapes that `view` draws of stations and units, in `line.shapes.yaml` beside `line.yaml`; a trial that any version may change.

- Writes: nothing.
- Long-running: no.
- With `--format json`: `taktsim-shapes-check/0` (`taktsim schema shapes-check`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<model>` | path | yes |  |  | The model file, `.yaml`, `.yml` or `.json` |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Input schemas:

- `<model>`: `taktsim schema model`
- `the file beside it`: `taktsim schema shapes`

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `model.*`.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `model.io`, `shapes.no_file`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: `shapes.keeps_symbol`, `shapes.unknown_station`, `shapes.unknown_unit`, `shapes.unused`.

```sh
taktsim shapes line.yaml --format json
```

## `taktsim view`

Show a model in the browser, moving, and follow its files while they are edited, until Ctrl+C.

- Writes: the layout file beside the model, when a person moves a component in the viewer (`taktsim schema layout`); with `--save`, only the web page it names.
- Long-running: yes.

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<model>` | path | no |  |  | The model file, `.yaml`, `.yml` or `.json`; it must be given, or else `--run`. The files it includes and the file of its orders are followed too |
| `--run` | run_id | no |  |  | Show a run of the store as it was, and follow no file: a result's `runs[].run_id`. It must have been kept with its trace |
| `--at` | duration | no |  |  | The moment at which the page opens, as the time since the start of the run; without it, the start |
| `--store` | path | no |  |  | The run store of `--run`; otherwise the nearest `.taktsim/` upward, else one here |
| `--set …` | override | no |  |  | A value changed each time before the model is checked, `<PATH>=<VALUE>`, such as `components.buffer.capacity=40 parts`; the file stays as it is. Repeat it for more. `format`, `include`, `flow`, `control`, `observe`, and a component's `id` and `type`, cannot be set: edit the file |
| `--port` | integer | no |  |  | The port of this machine that the page is on; without it 8300, or any free one if that is taken |
| `--no-open` | boolean | no |  |  | Only say the page's address, and open no browser |
| `--fit` | path | no |  |  | Also show how well this line fits measured data: a file with what `calibrate` or `compare` printed with `--format json`. It must be about this line; of a model that was fitted, that is the file `calibrate --out` wrote |
| `--save` | path | no |  |  | Serve no page, but save the run once as one web page in this new file, such as `line.html`. It opens in any browser, also on a phone and without taktsim, and holds the whole model with this run |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Input schemas:

- `<model>`: `taktsim schema model`
- `--fit`: `taktsim schema calibration, or taktsim schema comparison`

Exit codes:

- **0**: success. Errors: `model.*`, `run.*`, `set.*`, `trace.read`, `view.recording_too_long`.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `model.*`, `run.build`, `run.no_seed`, `set.*`, `store.unknown_id`, `trace.not_kept`, `view.fit_format`, `view.fit_not_judged`, `view.fit_of_another_model`, `view.page_exists`, `view.past_the_end`.
- **2**: run failed: invariant or conservation violation, engine error. Errors: `run.*`, `view.recording_too_long`.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `model.io`, `store.*`, `trace.format`, `trace.read`, `view.fit_io`, `view.page_not_written`, `view.port`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: `model.unused_calendar`, `model.stop_at_start`, `model.source_without_orders`, `model.exceptions_outside_run`, `model.stops_not_drawn`, `model.recorded_outside_run`, `run.no_signal_handler`, `view.lines_left_out`.

Progress lines: `view.ready`, `view.saved`.

```sh
taktsim view line.yaml
```

## `taktsim view focus`

Point a person to a component at a moment, in the page of a `taktsim view` that is running on this machine.

- Writes: nothing.
- Long-running: no.
- With `--format json`: `taktsim-view-focus/1` (`taktsim schema view-focus`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<component>` | string | yes |  |  | The `id` of a component in the model that is shown |
| `--at` | duration | no |  |  | The moment, as the time since the start of the run; the page stops there. Without it, the page stays at the moment it shows |
| `--port` | integer | no | `8300` |  | The port that `taktsim view` said, if it is not 8300 |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `view.nothing_shown`, `view.past_the_end`, `view.unknown_component`.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `view.not_running`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: none.

```sh
taktsim view focus weld --at 2h
```

## `taktsim check-data`

Find gaps and impossible values in a plant's data, each with its row.

- Writes: nothing.
- Long-running: no.
- With `--format json`: `taktsim-data-quality/1` (`taktsim schema data-quality`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<model>` | path | yes |  |  | The model file, `.yaml`, `.yml` or `.json`, which states the periods and the working time. It is not run |
| `<observations>` | path | yes |  |  | The measured data: an observation CSV (`taktsim schema observations`) |
| `--checks` | path | yes |  |  | The checks file: which data are which metric, and the periods (`taktsim schema checks`) |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Input schemas:

- `<model>`: `taktsim schema model`
- `<observations>`: `taktsim schema observations`
- `--checks`: `taktsim schema checks`

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `model.*`, `checks.*`, `observations.*`, `check_data.no_start`, `compare.unit_mismatch`, `compare.unmapped_state`.
- **5**: check not passed; the result itself is complete and valid.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `model.io`, `checks.io`, `observations.io`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: none.

```sh
taktsim check-data line.yaml measured.csv --checks line.checks.yaml --format json
```

## `taktsim compare`

Compare a stored run or experiment with measured data, check by check.

- Writes: nothing.
- Long-running: no.
- With `--format json`: `taktsim-comparison/2` (`taktsim schema comparison`).
- With `--format json-summary`: `taktsim-comparison-summary/1` (`taktsim schema comparison-summary`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<id>` | id | yes |  |  | The run or experiment in the store: a result's `runs[].run_id` or its `experiment_id` |
| `<observations>` | path | yes |  |  | The measured data: an observation CSV (`taktsim schema observations`) |
| `--checks` | path | yes |  |  | The checks file: which data are which metric, the periods and the thresholds (`taktsim schema checks`) |
| `--store` | path | no |  |  | The run store; otherwise the nearest `.taktsim/` upward, else one here |
| `--details` | boolean | no |  |  | As text, also the technical lines: each metric's name and unit as in the JSON document, each gap with its interval, what more data would do, the rows not used and what the comparison assumes. `--format json` holds all of it either way |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Input schemas:

- `<observations>`: `taktsim schema observations`
- `--checks`: `taktsim schema checks`

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `store.unknown_id`, `checks.*`, `observations.*`, `compare.no_order_in_data`, `compare.no_start`, `compare.provenance`, `compare.repeated_report`, `compare.unit_mismatch`, `compare.unmapped_state`.
- **2**: run failed: invariant or conservation violation, engine error. Errors: `run.stored_run_differs`.
- **5**: check not passed; the result itself is complete and valid.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `store.format`, `store.read`, `store.result`, `checks.io`, `observations.io`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: `compare.not_shown_within`, `compare.measured_varies_more`, `compare.unequal_totals`, `compare.reason_without_rows`, `compare.orders_without_rows`, `compare.orders_not_in_model`, `compare.beyond_readings`.

```sh
taktsim compare exp-0000000000000000000000000000000000000000000000000000000000000000 measured.csv --checks line.checks.yaml --format json-summary
```

## `taktsim calibrate`

Fit values of a model to measured data, and judge it by data kept back.

- Writes: the fitted model to `--out` with its certificate beside it, and the runs that judge it to the run store.
- Long-running: yes.
- Budget: `--max-runs`, `--max-seconds` (both; 200 of `--max-runs` judge the fitted model).
- With `--format json`: `taktsim-calibration/1` (`taktsim schema calibration`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<model>` | path | yes |  |  | The model file, `.yaml`, `.yml` or `.json`. It is never changed |
| `<observations>` | path | yes |  |  | The measured data: an observation CSV (`taktsim schema observations`) |
| `--checks` | path | yes |  |  | The checks file (`taktsim schema checks`); its key `fit` says which values may change, how far, and how many periods are kept back to judge the result |
| `--seed …` | seeds | no |  |  | The seeds of every model tried: two or more, at best `1..20`. New ones judge the result |
| `--max-runs` | integer | no |  |  | The most runs in all. 200 of them are kept to judge the fitted model |
| `--max-seconds` | integer | no |  |  | The most seconds of wall-clock time in all |
| `--out` | path | no |  |  | A new file for the fitted model, `.yaml`, `.yml` or `.json`: the model as it is written, with other numbers. Its certificate goes beside it. Without it the model is only described |
| `--threads` | integer | no |  |  | The most replications at once; otherwise as many as there are cores |
| `--max-memory-mib` | integer | no |  |  | The memory replications at once may take, in MiB; 2048 otherwise |
| `--store` | path | no |  |  | The run store, which gets the runs that judge the fitted model; otherwise the nearest `.taktsim/` upward, else one here |
| `--details` | boolean | no |  |  | As text, also how the search went, every check before and after, and what each value rests on. `--format json` holds all of it either way |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Input schemas:

- `<model>`: `taktsim schema model`
- `<observations>`: `taktsim schema observations`
- `--checks`: `taktsim schema checks`

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `model.*`, `checks.*`, `observations.*`, `calibrate.*`, `check_data.no_start`, `compare.unit_mismatch`, `compare.unmapped_state`, `run.build`, `run.budget_too_large`, `run.budget_too_small`, `run.duplicate_seed`, `run.no_budget`, `run.no_seed`, `run.seed_out_of_range`.
- **2**: run failed: invariant or conservation violation, engine error. Errors: `run.component_failed`, `run.invariant_violated`, `run.conservation_violated`, `run.item_not_received`, `run.engine`, `run.failed`, `run.metrics_differ`, `run.stalled`, `run.standstill`, `run.clock_stopped`, `run.too_many_items`, `run.no_draw_claim_false`, `run.store_differs`, `run.stored_run_differs`, `run.trace_format`, `run.replay_differs`, `run.kpi_conservation`, `run.kpi_undeclared_state`, `run.kpi_no_end`, `run.windows_differ`, `run.thread_pool`.
- **3**: budget exhausted: partial result printed, with the stop reason.
- **4**: interrupted: partial result printed, with the stop reason.
- **5**: check not passed; the result itself is complete and valid.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `model.io`, `checks.io`, `observations.io`, `calibrate.read`, `calibrate.write`, `store.*`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: `model.unused_calendar`, `model.stop_at_start`, `model.source_without_orders`, `model.exceptions_outside_run`, `model.stops_not_drawn`, `model.recorded_outside_run`, `run.no_signal_handler`, `calibrate.written_anew`, `calibrate.drifted`.

Progress lines: `calibrate.runs`.

```sh
taktsim calibrate line.yaml measured.csv --checks line.checks.yaml --seed 1..20 --max-runs 5000 --max-seconds 600 --out line.fitted.yaml --format json
```

## `taktsim stop-costs`

Say what each recorded stop of a day cost in parts, and how many parts are missing beside them.

- Writes: nothing; with `--view` the file `<model>.layout.json`, when a person moves a station in the page.
- Long-running: yes.
- Budget: `--max-stops`, `--max-seconds` (never: without them the 20 longest stops are tried).
- With `--format json`: `taktsim-stop-costs/1` (`taktsim schema stop-costs`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<model>` | path | yes |  |  | The model file, `.yaml`, `.yml` or `.json`, fitted to the line, with `experiment.start` where the data begin |
| `<observations>` | path | yes |  |  | The measured data with the count and the stops, of at least ten days before the day asked about: an observation CSV (`taktsim schema observations`) |
| `--checks` | path | yes |  |  | The checks file: which data are the count and the stops, and what a day is (`taktsim schema checks`) |
| `--day` | string | no |  |  | The day: its date, or a time in it. Without it, the last day with data |
| `--metric` | metric | no |  |  | The check that counts the parts, such as `throughput(sink)`; needed if several do |
| `--drawn …` | string | no |  |  | A kind of stop that the data never list, `<STATION>.<STOP>`, such as `weld.short`: it stays drawn by chance. Repeat it for more |
| `--seed …` | seeds | no |  |  | The seeds, such as `1..20`, which is the default; a model that draws nothing has none. Repeat it for more |
| `--max-stops` | integer | no | `20` |  | The most stops to try, the longest first; the others are named |
| `--max-seconds` | integer | no |  |  | The most seconds of wall-clock time; then the answer is of the stops that were tried. A run that has started is finished |
| `--without …` | string | no |  |  | Also play the day without these stops together: their numbers in an earlier answer, such as `3,5` |
| `--view` | boolean | no |  |  | Then show the day in the browser with what each stop cost, until Ctrl+C. There stops can be struck out, as with `--without` |
| `--port` | integer | no |  |  | The port of this machine that the page of `--view` is on; without it 8300, or any free one if that is taken |
| `--no-open` | boolean | no |  |  | With `--view`, only say the page's address, and open no browser |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Input schemas:

- `<model>`: `taktsim schema model`
- `<observations>`: `taktsim schema observations`
- `--checks`: `taktsim schema checks`

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `model.*`, `checks.*`, `observations.*`, `compare.unit_mismatch`, `compare.unmapped_state`, `run.seed_out_of_range`, `run.duplicate_seed`, `run.build`, `stop_costs.*`.
- **2**: run failed: invariant or conservation violation, engine error. Errors: `run.component_failed`, `run.invariant_violated`, `run.conservation_violated`, `run.item_not_received`, `run.engine`, `run.failed`, `run.metrics_differ`, `run.stalled`, `run.standstill`, `run.clock_stopped`, `run.too_many_items`, `run.no_draw_claim_false`, `run.store_differs`, `run.stored_run_differs`, `run.trace_format`, `run.replay_differs`, `run.kpi_conservation`, `run.kpi_undeclared_state`, `run.kpi_no_end`, `run.windows_differ`, `run.thread_pool`.
- **3**: budget exhausted: partial result printed, with the stop reason.
- **5**: check not passed; the result itself is complete and valid.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `model.io`, `checks.io`, `observations.io`, `view.port`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: `stop_costs.no_length`, `stop_costs.orders_done`, `stop_costs.outside_day`, `stop_costs.uneven_days`, `stop_costs.uneven_hours`.

Progress lines: `view.ready`.

```sh
taktsim stop-costs line.yaml measured.csv --checks line.checks.yaml --day 2026-03-17 --format json
```

## `taktsim sweep`

Run a model with one value at several settings, and say which is best or cannot be told from the best.

- Writes: a run or an experiment per setting in the run store.
- Long-running: yes.
- Budget: `--max-runs`, `--max-seconds` (both, with `experiment.precision`, and for a list of more than 1000 seeds; a shorter list is its own budget); at most 100000 seeds.
- With `--format json`: `taktsim-sweep/1` (`taktsim schema sweep`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `--vary` | settings | yes |  |  | The value to vary and its settings: `<PATH>=<VALUE>,<VALUE>,…` or, for whole numbers, `<PATH>=<FIRST>..<LAST>`, such as `components.pallets.count=2..6`; 2 to 20 settings. The path is one `--set` takes, and each setting is the run that `run` makes with it |
| `--metric …` | metric | no |  |  | A value to compare: a metric's name, with labels in brackets for some of its rows, such as `state_shares(weld)[state=setup]`; `taktsim describe what-if` lists the metrics. Repeat it for more; without it, the parts per hour and the mean lead time of each Sink |
| `<model>` | path | yes |  |  | The model file, `.yaml`, `.yml` or `.json` |
| `--seed …` | seeds | no |  |  | The seed, over `model.seed`; a model that draws nothing has none. Repeat it, or give a range such as `1..20`, for an experiment over several seeds; with `experiment.precision`, one seed is the first of a sequence |
| `--horizon` | duration | no |  |  | Another horizon: a new version of the model, with its own hash |
| `--set …` | override | no |  |  | A value changed before the model is checked, `<PATH>=<VALUE>`, such as `components.buffer.capacity=40 parts`: a new version of the model, with its own hash, the same as the file edited the same way. Repeat it for more. `format`, `include`, `flow`, `control`, `observe`, and a component's `id` and `type`, cannot be set: edit the file |
| `--store` | path | no |  |  | The run store; otherwise the nearest `.taktsim/` upward, else one here |
| `--max-events` | integer | no |  |  | The most events to process; a run stopped by it is partial and exits 3 |
| `--max-runs` | integer | no |  |  | The most replications of an experiment; required with `experiment.precision` and for more than 1000 seeds |
| `--max-seconds` | integer | no |  |  | The most wall-clock seconds of an experiment; required with `experiment.precision` and for more than 1000 seeds. Only how many replications count depends on it |
| `--threads` | integer | no |  |  | The most replications at once; otherwise as many as the cores. Fewer run if `--max-memory-mib` holds fewer, or if with `--no-traces` their temporary files would take more than 4 GiB. No byte of a result depends on it |
| `--max-memory-mib` | integer | no |  |  | The memory replications at once may take, in MiB; 2048 otherwise. The first replication that runs goes alone and gives the estimate per replication |
| `--no-reuse` | boolean | no |  |  | Run even if the store has this run, and compare; it is never overwritten. A stored run without its trace gets it back |
| `--no-traces` | boolean | no |  |  | Keep the runs this computes without their trace; the result is the same bytes. Refused for a warm-up MSER-5 detects. A trace already stored stays |
| `--details` | boolean | no |  |  | As text, also the technical lines: the seeds, each value with its error bar in the JSON document's units and names, every note on accuracy, and the progress lines on stderr. `--format json` holds all of it either way |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Input schemas:

- `<model>`: `taktsim schema model`

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `model.*`, `run.no_seed`, `run.seed_out_of_range`, `run.duplicate_seed`, `run.no_budget`, `run.budget_too_small`, `run.budget_too_large`, `run.seed_list_with_precision`, `run.no_traces_with_detected_warm_up`, `run.build`, `set.*`, `sweep.*`, `what_if.metric_syntax`, `what_if.not_numeric`, `what_if.unknown_metric`.
- **2**: run failed: invariant or conservation violation, engine error. Errors: `run.component_failed`, `run.invariant_violated`, `run.conservation_violated`, `run.item_not_received`, `run.engine`, `run.failed`, `run.metrics_differ`, `run.stalled`, `run.standstill`, `run.clock_stopped`, `run.too_many_items`, `run.no_draw_claim_false`, `run.store_differs`, `run.stored_run_differs`, `run.trace_format`, `run.replay_differs`, `run.kpi_conservation`, `run.kpi_undeclared_state`, `run.kpi_no_end`, `run.windows_differ`, `run.thread_pool`.
- **3**: budget exhausted: partial result printed, with the stop reason.
- **4**: interrupted: partial result printed, with the stop reason.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `model.io`, `store.format`, `store.not_a_store`, `store.read`, `store.result`, `store.write`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: `model.unused_calendar`, `model.stop_at_start`, `model.source_without_orders`, `model.exceptions_outside_run`, `model.stops_not_drawn`, `model.recorded_outside_run`, `run.flag_unused`, `run.large_traces`, `run.seed_unused`, `run.no_signal_handler`, `sweep.not_judged`, `sweep.no_value`.

Progress lines: `sweep.setting`.

```sh
taktsim sweep line.yaml --vary components.cut.cycle_time=40s,45s,50s --seed 1..20 --format json
```

## `taktsim explain`

Say which change brings most in a model that was run: try a small improvement of each part of it and rank them by what each gains.

- Writes: a run or an experiment per change in the run store.
- Long-running: yes.
- Budget: `--max-changes`, `--max-seconds` (`--max-seconds`, for a run with `experiment.precision`; `--max-changes` is 20 without it).
- With `--format json`: `taktsim-explain/1` (`taktsim schema explain`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<id>` | id | yes |  |  | The run or experiment to improve on: a result's `experiment_id`, or `runs[].run_id`. With several seeds, at best 20, the changes can be told apart |
| `--metric` | metric | no |  |  | The value that is to get better: a metric's name, such as `lead_time(sink)` or `oee(weld)`; `taktsim describe what-if` lists the metrics. Without it, the parts per hour of the only Sink |
| `--max-changes` | integer | no | `20` |  | The most changes to try, each with every seed of the run; those first where the run shows the largest share of time |
| `--max-seconds` | integer | no |  |  | The most seconds of wall-clock time for all changes together; then the answer is of those that were tried. A change of one run that has started is finished |
| `--threads` | integer | no |  |  | The most replications at once; otherwise as many as there are cores |
| `--max-memory-mib` | integer | no |  |  | The memory replications at once may take, in MiB; 2048 otherwise |
| `--no-traces` | boolean | no |  |  | Keep the runs of the changes without their trace; the answer is the same, but `view` cannot show them. Refused for a warm-up MSER-5 detects |
| `--view` | boolean | no |  |  | Then show the run in the browser, the first one of an experiment, with the first changes marked in the line, until Ctrl+C. It must have been kept with its trace |
| `--port` | integer | no |  |  | The port of this machine that the page of `--view` is on; without it 8300, or any free one if that is taken |
| `--no-open` | boolean | no |  |  | With `--view`, only say the page's address, and open no browser |
| `--store` | path | no |  |  | The run store; otherwise the nearest `.taktsim/` upward, else one here |
| `--details` | boolean | no |  |  | As text, also every change with its values and its run, what was not tried, and what the answer assumes. `--format json` holds all of it either way |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Exit codes:

- **0**: success. Errors: `trace.read`, `view.recording_too_long`.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `store.unknown_id`, `run.no_budget`, `run.no_traces_with_detected_warm_up`, `explain.*`, `trace.not_kept`, `what_if.metric_syntax`, `what_if.no_replication_values`, `what_if.not_numeric`, `what_if.unknown_metric`.
- **2**: run failed: invariant or conservation violation, engine error. Errors: `run.stored_run_differs`, `run.kpi_conservation`, `run.kpi_undeclared_state`, `run.kpi_no_end`.
- **3**: budget exhausted: partial result printed, with the stop reason.
- **4**: interrupted: partial result printed, with the stop reason.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `store.*`, `trace.format`, `trace.read`, `view.port`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: `model.unused_calendar`, `model.stop_at_start`, `model.source_without_orders`, `model.exceptions_outside_run`, `model.stops_not_drawn`, `model.recorded_outside_run`, `explain.not_judged`, `run.flag_unused`, `run.large_traces`, `run.seed_unused`, `run.no_signal_handler`, `view.lines_left_out`.

Progress lines: `explain.change`, `view.ready`.

```sh
taktsim explain exp-0000000000000000000000000000000000000000000000000000000000000000 --metric "throughput(sink)" --format json
```

## `taktsim what-if`

Compare two stored runs or experiments, paired by seed: each value's difference with its interval and verdict, and the share of replications that reach a target.

- Writes: nothing.
- Long-running: no.
- With `--format json`: `taktsim-what-if/1` (`taktsim schema what-if`).
- With `--format json-summary`: `taktsim-what-if-summary/1` (`taktsim schema what-if-summary`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<base>` | id | yes |  |  | The base run or experiment: a result's `runs[].run_id` or its `experiment_id`. Every difference is other − base |
| `<other>` | id | no |  |  | The other run or experiment; without it, only the targets are reported |
| `--metric …` | metric | no |  |  | A value to judge: a metric's name, with labels in brackets for some of its rows, such as `state_shares(weld)[state=setup]`. Repeat it for more; without it, every target row in both results |
| `--target …` | target | no |  |  | A target: `<METRIC> >= <quantity>` or `<METRIC> <= <quantity>`, such as `delivered(sink) >= 450 parts`; the share of replications that reach it, with its interval. Repeat it for more |
| `--store` | path | no |  |  | The run store; otherwise the nearest `.taktsim/` upward, else one here |
| `--details` | boolean | no |  |  | As text, also the technical lines: the ids and how the runs pair, each value with its error bar as the JSON document names it, the interval each verdict reads and what the verdicts assume. `--format json` holds all of it either way |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `store.unknown_id`, `what_if.*`.
- **2**: run failed: invariant or conservation violation, engine error. Errors: `run.stored_run_differs`, `run.kpi_conservation`, `run.kpi_undeclared_state`, `run.kpi_no_end`.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `store.format`, `store.read`, `store.result`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: `what_if.not_judged`, `what_if.windows_differ`, `what_if.floor_not_applied`.

```sh
taktsim what-if exp-0000000000000000000000000000000000000000000000000000000000000000 exp-1111111111111111111111111111111111111111111111111111111111111111 --metric "throughput(sink)" --format json-summary
```

## `taktsim trace query`

Print one page of the records of a stored run's trace that a filter matches, and the cursor of the next page.

- Writes: nothing.
- Long-running: no.
- With `--format json`: `taktsim-trace-page/1` (`taktsim schema trace-page`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<run-id>` | run_id | yes |  |  | The run, a `runs[].run_id` of its result with `--format json`. For one run of a list of seeds, `run` with that one `--seed` and `--format json-summary` prints its id without running again; not for a model with `experiment.precision`, where one seed starts another experiment |
| `--filter` | filter | no |  |  | Which records: a condition over index, kind, time, component, from, seq, item, age, how, message, state, variant, order, person, station and piece, such as `kind == 'item_disposed' and age > 20min`. A field a record lacks is unknown: `kind == 'note' or item == 5` holds for every note, `not (item == 5)` for no record without an item. Without a filter, the page holds every record |
| `--limit` | integer | no | `100` |  | The most records on the page, from 1 to 10000 |
| `--cursor` | cursor | no |  |  | The previous page's `next_cursor`, passed back as given, for the next page |
| `--store` | path | no |  |  | The run store; otherwise the nearest `.taktsim/` upward, else one here |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `trace.filter`, `trace.cursor`, `trace.not_kept`, `store.unknown_id`.
- **2**: run failed: invariant or conservation violation, engine error. Errors: `run.stored_run_differs`.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `store.format`, `store.read`, `store.result`, `trace.format`, `trace.read`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: none.

```sh
taktsim trace query taktsim-core-0000000000000000000000000000000000000000000000000000000000000000 --filter "kind == 'item_disposed' and age > 20min" --format json
```

## `taktsim store list`

List the experiments, and the runs outside them, with what removing each would free.

- Writes: nothing.
- Long-running: no.
- With `--format json`: `taktsim-store-listing/1` (`taktsim schema store-listing`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `--store` | path | no |  |  | The run store; otherwise the nearest `.taktsim/` upward, else one here |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `store.format`, `store.read`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: `store.none_here`.

```sh
taktsim store list --format json
```

## `taktsim store show`

Print the stored result of a run or an experiment, byte for byte.

- Writes: nothing.
- Long-running: no.
- With `--format json`: `taktsim-result/1` (`taktsim schema result`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<id>` | id | yes |  |  | The run or the experiment: a `run_id` or an `experiment_id` of a result |
| `--store` | path | no |  |  | The run store; otherwise the nearest `.taktsim/` upward, else one here |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print errors and warnings on stderr: `json` and `json-summary` are JSON Lines. The result on stdout is the same JSON under every value |

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `store.unknown_id`.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `store.format`, `store.read`, `store.result`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: `store.traces_missing`.

```sh
taktsim store show exp-0000000000000000000000000000000000000000000000000000000000000000 --format json
```

## `taktsim store remove`

Remove runs and experiments, with their runs that no other experiment needs; all or nothing.

- Writes: removes runs and experiment documents from the run store.
- Long-running: no.
- With `--format json`: `taktsim-removal/1` (`taktsim schema removal`).

| Argument | Type | Required | Default | Allowed | Help |
| --- | --- | --- | --- | --- | --- |
| `<id> …` | id | no |  |  | The runs and experiments: each a `run_id` or an `experiment_id`. A run that a stored experiment counts or ran in its pilot is refused; remove the experiment |
| `--loose` | boolean | no |  |  | Also every run that belongs to no experiment: single runs, and what an experiment cut short left. A run that does not read stays: remove it by its id. Not while another command runs into this store: its runs belong to no experiment until it ends |
| `--model-hash` | model_hash | no |  |  | Also every experiment and run of the model with this hash, `model_hash` in `taktsim store list --format json`; with `--loose`, only its runs that belong to no experiment |
| `--dry-run` | boolean | no |  |  | Say what would be removed, and remove nothing |
| `--store` | path | no |  |  | The run store; otherwise the nearest `.taktsim/` upward, else one here |
| `--format` | enum | no | `text` | `text`, `json`, `json-summary` | How to print the result: `text` is for people and may change in any release; `json` is one document on stdout and JSON Lines on stderr, what scripts read; `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the same document for the other commands, and on stderr only what the document does not say |

Exit codes:

- **0**: success.
- **1**: invalid input: arguments, model, data, unknown run id; nothing ran. Errors: `args.*`, `store.unknown_id`, `store.run_in_experiment`.
- **7**: I/O failure: a file or the run store cannot be read or written, or stdout cannot be written. Errors: `io.stdout`, `store.format`, `store.read`, `store.write`, `store.not_a_store`, `store.unreadable_experiment`.
- **101**: internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault. Errors: `internal.*`.

Warnings: `store.none_here`, `store.tmp_left`.

```sh
taktsim store remove exp-0000000000000000000000000000000000000000000000000000000000000000 --format json
```

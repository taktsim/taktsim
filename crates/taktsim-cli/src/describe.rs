//! The CLI's self-description (ADR-0019 item 1, ADR-0024 §10). It walks the parser
//! for commands, arguments, types, defaults and allowed values; what the parser
//! does not hold comes from one exhaustive `match` on [`Command`], so a new command
//! does not compile until it has its facts.

use std::fmt::Write as _;

use clap::CommandFactory;
use taktsim_components::{Flow, Registry};
use taktsim_model::{
    Decode, Decoder, Encode, Fields, Json, Node, Record, Schemas, model_schema, record_schema,
};
use taktsim_run::{
    CALIBRATION_FORMAT, COMPARISON_FORMAT, COMPARISON_SUMMARY_FORMAT, DATA_QUALITY_FORMAT,
    DIAGRAM_FORMAT, Diagnostic, EXPLAIN_FORMAT, MetricKind, REMOVAL_FORMAT, RESULT_FORMAT,
    RESULT_SUMMARY_FORMAT, SCHEMA_NAMES, SHAPES_CHECK_FORMAT, STOP_COSTS_FORMAT,
    STORE_LISTING_FORMAT, SWEEP_FORMAT, TRACE_PAGE_FORMAT, VALIDATION_FORMAT, WHAT_IF_FORMAT,
    WHAT_IF_SUMMARY_FORMAT, diagnostic_schema, metric_kinds, schema_names,
};

use crate::args::{Cli, Command, StoreCommand, TraceCommand, ViewArgs, ViewCommand};
use crate::view::VIEW_FOCUS_FORMAT;

/// The format of the document, whichever of its three forms it takes.
pub(crate) const DESCRIBE_FORMAT: &str = "taktsim-describe/2";

/// The type a value of this `value_name` has: a closed table, so an argument with a
/// new name fails `every_value_name_has_a_type`.
pub(crate) const fn value_type(value_name: &str) -> Option<ValueType> {
    match value_name.as_bytes() {
        b"DURATION" => Some(ValueType {
            word: "duration",
            allowed: "a duration such as `42s`, `12min`, `0.5h` or `8h`",
            example: "8h",
        }),
        b"SEEDS" => Some(ValueType {
            word: "seeds",
            allowed: "a whole number from 0 to 9007199254740991, or a range such as `1..20`; repeat the flag for more",
            example: "42",
        }),
        b"RUNS" => Some(ValueType {
            word: "integer",
            allowed: "a whole number from 1 to 100000",
            example: "100",
        }),
        b"SECONDS" => Some(ValueType {
            word: "integer",
            allowed: "a whole number of seconds from 1",
            example: "600",
        }),
        b"THREADS" => Some(ValueType {
            word: "integer",
            allowed: "a whole number from 1; more than the cores runs as many as the cores",
            example: "4",
        }),
        b"MIB" => Some(ValueType {
            word: "integer",
            allowed: "a whole number of MiB from 1",
            example: "2048",
        }),
        b"COUNT" => Some(ValueType {
            word: "integer",
            allowed: "a whole number from 0",
            example: "1000",
        }),
        b"PATH" => Some(ValueType {
            word: "path",
            allowed: "a path: the run store's directory for `--store`, a file for `--checks`",
            example: ".taktsim",
        }),
        b"OBSERVATIONS" => Some(ValueType {
            word: "path",
            allowed: "an observation CSV: the columns timestamp, entity, signal, value and unit (`taktsim schema observations`)",
            example: "measured.csv",
        }),
        b"MODEL" => Some(ValueType {
            word: "path",
            allowed: "a model file, `.yaml`, `.yml` or `.json`",
            example: "line.yaml",
        }),
        b"FILE" => Some(ValueType {
            word: "path",
            allowed: "the name of a new file",
            example: "line.html",
        }),
        b"FORMAT" => Some(ValueType {
            word: "enum",
            allowed: "`text`, `json` or `json-summary`",
            example: "json",
        }),
        b"COMMAND" => Some(ValueType {
            word: "string",
            allowed: "a command's name as `taktsim describe` lists it, such as `run` or `trace query`; `trace` or `store`, for each of its commands; or `all`",
            example: "run",
        }),
        b"RUN_ID" => Some(ValueType {
            word: "run_id",
            allowed: "a run id, as a result's `runs[].run_id` gives it: a name, `-` and 64 lowercase hex digits",
            example: "taktsim-core-0000000000000000000000000000000000000000000000000000000000000000",
        }),
        b"ID" | b"BASE" | b"OTHER" => Some(ValueType {
            word: "id",
            allowed: "a run id or an experiment id, as a result's `runs[].run_id` or `experiment_id`, or `taktsim store list`, gives it: a name, `-` and 64 lowercase hex digits; an experiment's name is `exp`",
            example: "exp-0000000000000000000000000000000000000000000000000000000000000000",
        }),
        _ => more_value_types(value_name),
    }
}

/// The rest of [`value_type`]'s table.
const fn more_value_types(value_name: &str) -> Option<ValueType> {
    match value_name.as_bytes() {
        b"FILTER" => Some(ValueType {
            word: "filter",
            allowed: "a condition in the expression language over the fields of a trace record: index (int), kind (event, item_created, item_disposed, note, decision), time (duration), component and from (component ids), seq (int), item (int), age (duration since the item was created), how (delivered, scrapped, consumed), message (the domain's message names) and state (a state of a component type); a field a record lacks is unknown, in three-valued logic: `kind == 'note' or item == 5` holds for every note, `not (item == 5)` for no note",
            example: "kind == 'item_disposed' and age > 20min",
        }),
        b"MODEL_HASH" => Some(ValueType {
            word: "model_hash",
            allowed: "a model hash, as `taktsim store list --format json` or `taktsim validate --format json` gives it: 64 lowercase hex digits",
            example: "0000000000000000000000000000000000000000000000000000000000000000",
        }),
        b"COMPONENT" => Some(ValueType {
            word: "string",
            allowed: "the `id` of a component in the model",
            example: "weld",
        }),
        b"PORT" => Some(ValueType {
            word: "integer",
            allowed: "a whole number from 1 to 65535: a port of this machine, for `view` a free one",
            example: "8300",
        }),
        b"LIMIT" => Some(ValueType {
            word: "integer",
            allowed: "a whole number from 1 to 10000",
            example: "100",
        }),
        b"CURSOR" => Some(ValueType {
            word: "cursor",
            allowed: "the `next_cursor` of the previous page of the same run and filter, passed back as given; its content is not part of the contract",
            example: "1.48113.3ac90e2b51f7d604",
        }),
        b"SETTINGS" => Some(ValueType {
            word: "settings",
            allowed: "`<PATH>=<VALUE>,<VALUE>,…` or, for whole numbers, `<PATH>=<FIRST>..<LAST>`: 2 to 20 values of one path as `--set` takes it; a comma in brackets or quotes does not end a value",
            example: "components.pallets.count=2..6",
        }),
        b"METRIC" => Some(ValueType {
            word: "metric",
            allowed: "a metric's name as a result gives it, optionally with labels in brackets that every row it selects holds: `<metric name>` or `<metric name>[<label>=<value>,…]`",
            example: "state_shares(weld)[state=setup]",
        }),
        b"TARGET" => Some(ValueType {
            word: "target",
            allowed: "`<METRIC> >= <quantity>` or `<METRIC> <= <quantity>`, the quantity in the row's dimension: a count of parts, a rate, a share in `%` or a duration",
            example: "delivered(sink) >= 450 parts",
        }),
        b"OVERRIDE" => Some(ValueType {
            word: "override",
            allowed: "`<PATH>=<VALUE>`: the path starts with `model`, `experiment` or `components.<id>`, its segments separated by `.`, a key that is not an identifier in brackets and quotes (`experiment.precision[\"throughput(sink)\"]`); the value is one YAML node in flow style",
            example: "components.buffer.capacity=40 parts",
        }),
        b"CHANGES" => Some(ValueType {
            word: "integer",
            allowed: "a whole number from 1 to 1000",
            example: "20",
        }),
        b"STOPS" => Some(ValueType {
            word: "integer",
            allowed: "a whole number, 0 for none",
            example: "20",
        }),
        b"NUMBERS" => Some(ValueType {
            word: "string",
            allowed: "numbers of stops of the day from an earlier answer, with commas between",
            example: "3,5",
        }),
        b"DAY" => Some(ValueType {
            word: "string",
            allowed: "a date, or a date and time with its offset",
            example: "2026-03-17",
        }),
        b"STOP" => Some(ValueType {
            word: "string",
            allowed: "a station, a point and one of its `stops`",
            example: "weld.short",
        }),
        b"TYPE" => Some(ValueType {
            word: "string",
            allowed: "`all`, `model`, a section of a model file (`experiment`, `flow`, `orders` and the other top-level keys), a component type, `result`, `validation`, `error`, `trace-page`, `diagram`, `store-listing`, `removal`, `checks`, `observations`, `layout`, `shapes`, `shapes-check`, `data-quality`, `comparison`, `calibration`, `certificate`, `what-if`, `sweep`, `explain`, `stop-costs`, `result-summary`, `comparison-summary`, `what-if-summary`, `view-focus` or `describe`",
            example: "Machine",
        }),
        _ => None,
    }
}

/// What a value's type promises.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ValueType {
    pub(crate) word: &'static str,
    pub(crate) allowed: &'static str,
    pub(crate) example: &'static str,
}

/// The exit codes of ADR-0019 item 3.
const EXIT_CODES: [(u8, &str); 9] = [
    (0, "success"),
    (
        1,
        "invalid input: arguments, model, data, unknown run id; nothing ran",
    ),
    (
        2,
        "run failed: invariant or conservation violation, engine error",
    ),
    (
        3,
        "budget exhausted: partial result printed, with the stop reason",
    ),
    (
        4,
        "interrupted: partial result printed, with the stop reason",
    ),
    (
        5,
        "check not passed; the result itself is complete and valid",
    ),
    (6, "a person's confirmation is required"),
    (
        7,
        "I/O failure: a file or the run store cannot be read or written, or stdout cannot be written",
    ),
    (
        101,
        "internal bug: every `internal.*` error, and the invariant-violation path; never the input's fault",
    ),
];

/// One code a command can give, with the error types of that code.
#[derive(Debug, Clone, PartialEq)]
struct CommandExit {
    code: u32,
    error_types: Vec<String>,
}

impl Encode for CommandExit {
    fn encode(&self) -> Json {
        Json::object([])
            .with("code", &self.code)
            .with("error_types", &self.error_types)
    }
}

impl Record for CommandExit {
    const EXPECTED: &'static str = "an exit code with its error types";
    const EXAMPLE: &'static str = "{code: 1, error_types: [args.*]}";
    const SCHEMA_NAME: Option<&'static str> = Some("CommandExit");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let code = fields.required("code");
        let error_types = fields.required("error_types");
        Some(Self {
            code: code?,
            error_types: error_types?,
        })
    }
}

/// A document a command prints on stdout: under which `--format`, its format word, and
/// the command that prints its schema.
type ResultFacts = (&'static str, &'static str, Option<&'static str>);

/// The one document of a command that has no summary.
const fn json(document: &'static str, schema_command: &'static str) -> ResultFacts {
    ("json", document, Some(schema_command))
}

/// The short document of a command that has one (ADR-0052 §1).
const fn summary(document: &'static str, schema_command: &'static str) -> ResultFacts {
    ("json-summary", document, Some(schema_command))
}

/// What the parser does not hold about a command.
struct Facts {
    writes: &'static str,
    long_running: bool,
    budget: Option<Json>,
    needs_person: bool,
    input_schemas: &'static [(&'static str, &'static str)],
    results: Vec<ResultFacts>,
    exits: &'static [(u32, &'static [&'static str])],
    example: &'static str,
}

/// The codes every command can give.
const COMMON_ARGS: &[&str] = &["args.*"];
const WRITE_ERROR: &[&str] = &["io.stdout"];
/// A bug in taktsim, which every command can reach: the panic hook's
/// `internal.panic` (ADR-0007), a catalog the binary cannot build
/// (`internal.catalog`), and every other `internal.*` error (ADR-0047 §4).
const INTERNAL: (u32, &[&str]) = (101, &["internal.*"]);

/// The error types of a run that fails.
const RUN_FAILED: &[&str] = &[
    "run.component_failed",
    "run.invariant_violated",
    "run.conservation_violated",
    "run.item_not_received",
    "run.engine",
    "run.failed",
    "run.metrics_differ",
    "run.stalled",
    "run.standstill",
    "run.clock_stopped",
    "run.too_many_items",
    "run.no_draw_claim_false",
    "run.store_differs",
    "run.stored_run_differs",
    "run.trace_format",
    "run.replay_differs",
    "run.kpi_conservation",
    "run.kpi_undeclared_state",
    "run.kpi_no_end",
    "run.windows_differ",
    "run.thread_pool",
];

/// Those of a run whose store, model file or output does not work.
const RUN_IO: &[&str] = &[
    "io.stdout",
    "model.io",
    "store.format",
    "store.not_a_store",
    "store.read",
    "store.result",
    "store.write",
];

/// The exit codes of `run`, with the error types of each.
const RUN_EXITS: &[(u32, &[&str])] = &[
    (0, &[]),
    (
        1,
        &[
            "args.*",
            "model.*",
            "run.no_seed",
            "run.seed_out_of_range",
            "run.duplicate_seed",
            "run.no_budget",
            "run.budget_too_small",
            "run.budget_too_large",
            "run.seed_list_with_precision",
            "run.no_traces_with_detected_warm_up",
            "run.build",
            "set.*",
        ],
    ),
    (2, RUN_FAILED),
    (3, &[]),
    (4, &[]),
    (7, RUN_IO),
    INTERNAL,
];

/// The exit codes of `sweep`, with the error types of each (ADR-0070 §6): those of `run`.
/// A setting whose run fails is part of the answer; 2 says that every one failed.
const SWEEP_EXITS: &[(u32, &[&str])] = &[
    (0, &[]),
    (
        1,
        &[
            "args.*",
            "model.*",
            "run.no_seed",
            "run.seed_out_of_range",
            "run.duplicate_seed",
            "run.no_budget",
            "run.budget_too_small",
            "run.budget_too_large",
            "run.seed_list_with_precision",
            "run.no_traces_with_detected_warm_up",
            "run.build",
            "set.*",
            "sweep.*",
            "what_if.metric_syntax",
            "what_if.not_numeric",
            "what_if.unknown_metric",
        ],
    ),
    (2, RUN_FAILED),
    (3, &[]),
    (4, &[]),
    (7, RUN_IO),
    INTERNAL,
];

/// The exit codes of `explain`, with the error types of each (ADR-0071 §6). A change whose
/// run fails is part of the answer. With `--view` come those of `view --run`.
const EXPLAIN_EXITS: &[(u32, &[&str])] = &[
    (0, &["trace.read", "view.recording_too_long"]),
    (
        1,
        &[
            "args.*",
            "store.unknown_id",
            "run.no_budget",
            "run.no_traces_with_detected_warm_up",
            "explain.*",
            "trace.not_kept",
            "what_if.metric_syntax",
            "what_if.no_replication_values",
            "what_if.not_numeric",
            "what_if.unknown_metric",
        ],
    ),
    (
        2,
        &[
            "run.stored_run_differs",
            "run.kpi_conservation",
            "run.kpi_undeclared_state",
            "run.kpi_no_end",
        ],
    ),
    (3, &[]),
    (4, &[]),
    (
        7,
        &[
            "io.stdout",
            "store.*",
            "trace.format",
            "trace.read",
            "view.port",
        ],
    ),
    INTERNAL,
];

/// The exit codes of `check-data`, with the error types of each (ADR-0075 §5).
const CHECK_DATA_EXITS: &[(u32, &[&str])] = &[
    (0, &[]),
    (
        1,
        &[
            "args.*",
            "model.*",
            "checks.*",
            "observations.*",
            "check_data.no_start",
            "compare.unit_mismatch",
            "compare.unmapped_state",
        ],
    ),
    (5, &[]),
    (
        7,
        &["io.stdout", "model.io", "checks.io", "observations.io"],
    ),
    INTERNAL,
];

/// The exit codes of `calibrate`, with the error types of each (ADR-0073 §4). 5 without an
/// error says that the fitted model differs, or that the data do not tell.
const CALIBRATE_EXITS: &[(u32, &[&str])] = &[
    (0, &[]),
    (
        1,
        &[
            "args.*",
            "model.*",
            "checks.*",
            "observations.*",
            "calibrate.*",
            "check_data.no_start",
            "compare.unit_mismatch",
            "compare.unmapped_state",
            "run.build",
            "run.budget_too_large",
            "run.budget_too_small",
            "run.duplicate_seed",
            "run.no_budget",
            "run.no_seed",
            "run.seed_out_of_range",
        ],
    ),
    (2, RUN_FAILED),
    (3, &[]),
    (4, &[]),
    (5, &[]),
    (
        7,
        &[
            "io.stdout",
            "model.io",
            "checks.io",
            "observations.io",
            "calibrate.read",
            "calibrate.write",
            "store.*",
        ],
    ),
    INTERNAL,
];

/// The exit codes of `stop-costs`, with the error types of each (ADR-0077 §2).
const STOP_COSTS_EXITS: &[(u32, &[&str])] = &[
    (0, &[]),
    (
        1,
        &[
            "args.*",
            "model.*",
            "checks.*",
            "observations.*",
            "compare.unit_mismatch",
            "compare.unmapped_state",
            "run.seed_out_of_range",
            "run.duplicate_seed",
            "run.build",
            "stop_costs.*",
        ],
    ),
    (2, RUN_FAILED),
    (3, &[]),
    (5, &[]),
    (
        7,
        &[
            "io.stdout",
            "model.io",
            "checks.io",
            "observations.io",
            "view.port",
        ],
    ),
    INTERNAL,
];

/// The exit codes of `compare`, with the error types of each (ADR-0036 §11).
const COMPARE_EXITS: &[(u32, &[&str])] = &[
    (0, &[]),
    (
        1,
        &[
            "args.*",
            "store.unknown_id",
            "checks.*",
            "observations.*",
            "compare.no_order_in_data",
            "compare.no_start",
            "compare.provenance",
            "compare.repeated_report",
            "compare.unit_mismatch",
            "compare.unmapped_state",
        ],
    ),
    (2, &["run.stored_run_differs"]),
    (5, &[]),
    (
        7,
        &[
            "io.stdout",
            "store.format",
            "store.read",
            "store.result",
            "checks.io",
            "observations.io",
        ],
    ),
    INTERNAL,
];

/// The exit codes of `what-if`, with the error types of each (ADR-0038 §12). Nothing
/// passes or fails: no 5.
const WHAT_IF_EXITS: &[(u32, &[&str])] = &[
    (0, &[]),
    (1, &["args.*", "store.unknown_id", "what_if.*"]),
    // A side folded again over the pair's one window reads its stored traces (PR #120).
    (
        2,
        &[
            "run.stored_run_differs",
            "run.kpi_conservation",
            "run.kpi_undeclared_state",
            "run.kpi_no_end",
        ],
    ),
    (
        7,
        &["io.stdout", "store.format", "store.read", "store.result"],
    ),
    INTERNAL,
];

/// The exit codes of `view`, with the error types of each. It ends with 0 when a signal
/// comes; a model that does not load, or a run that fails, is said on stderr and does not
/// end it. With `--save` it ends with 0 once the page is written, and either one ends it.
const VIEW_EXITS: &[(u32, &[&str])] = &[
    (
        0,
        &[
            "model.*",
            "run.*",
            "set.*",
            "trace.read",
            "view.recording_too_long",
        ],
    ),
    (
        1,
        &[
            "args.*",
            "model.*",
            "run.build",
            "run.no_seed",
            "set.*",
            "store.unknown_id",
            "trace.not_kept",
            "view.fit_format",
            "view.fit_not_judged",
            "view.fit_of_another_model",
            "view.page_exists",
            "view.past_the_end",
        ],
    ),
    (2, &["run.*", "view.recording_too_long"]),
    (
        7,
        &[
            "io.stdout",
            "model.io",
            "store.*",
            "trace.format",
            "trace.read",
            "view.fit_io",
            "view.page_not_written",
            "view.port",
        ],
    ),
    INTERNAL,
];

/// The exit codes of `view focus`, with the error types of each.
const VIEW_FOCUS_EXITS: &[(u32, &[&str])] = &[
    (0, &[]),
    (
        1,
        &[
            "args.*",
            "view.nothing_shown",
            "view.past_the_end",
            "view.unknown_component",
        ],
    ),
    (7, &["io.stdout", "view.not_running"]),
    INTERNAL,
];

/// The exit codes of `trace query`, with the error types of each.
const TRACE_QUERY_EXITS: &[(u32, &[&str])] = &[
    (0, &[]),
    (
        1,
        &[
            "args.*",
            "trace.filter",
            "trace.cursor",
            "trace.not_kept",
            "store.unknown_id",
        ],
    ),
    (2, &["run.stored_run_differs"]),
    (
        7,
        &[
            "io.stdout",
            "store.format",
            "store.read",
            "store.result",
            "trace.format",
            "trace.read",
        ],
    ),
    INTERNAL,
];

/// The exit codes of `store list`, with the error types of each.
const STORE_LIST_EXITS: &[(u32, &[&str])] = &[
    (0, &[]),
    (1, COMMON_ARGS),
    (7, &["io.stdout", "store.format", "store.read"]),
    INTERNAL,
];

/// The exit codes of `store show`, with the error types of each.
const STORE_SHOW_EXITS: &[(u32, &[&str])] = &[
    (0, &[]),
    (1, &["args.*", "store.unknown_id"]),
    (
        7,
        &["io.stdout", "store.format", "store.read", "store.result"],
    ),
    INTERNAL,
];

/// The exit codes of `store remove`, with the error types of each.
const STORE_REMOVE_EXITS: &[(u32, &[&str])] = &[
    (0, &[]),
    (
        1,
        &["args.*", "store.unknown_id", "store.run_in_experiment"],
    ),
    (
        7,
        &[
            "io.stdout",
            "store.format",
            "store.read",
            "store.write",
            "store.not_a_store",
            "store.unreadable_experiment",
        ],
    ),
    INTERNAL,
];

/// The facts of a command. Exhaustive, so adding a command does not compile until
/// it has them.
fn facts(command: &Command) -> Facts {
    match command {
        Command::Render { .. } => Facts {
            writes: "nothing",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[("<model>", "taktsim schema model")],
            results: vec![json(DIAGRAM_FORMAT, "taktsim schema diagram")],
            exits: &[
                (0, &[]),
                (1, &["args.*", "model.*", "set.*"]),
                (7, &["io.stdout", "model.io"]),
                INTERNAL,
            ],
            example: "taktsim render line.yaml --format json",
        },
        Command::Shapes { .. } => shapes_facts(),
        Command::Trace {
            command: TraceCommand::Query(_),
        } => Facts {
            writes: "nothing",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[],
            results: vec![json(TRACE_PAGE_FORMAT, "taktsim schema trace-page")],
            exits: TRACE_QUERY_EXITS,
            example: "taktsim trace query taktsim-core-0000000000000000000000000000000000000000000000000000000000000000 --filter \"kind == 'item_disposed' and age > 20min\" --format json",
        },
        Command::Store { command } => store_facts(command),
        Command::View(args) => view_facts(args),
        Command::CheckData(_) => check_data_facts(),
        Command::Compare(_) => compare_facts(),
        Command::StopCosts(_) => stop_costs_facts(),
        Command::Sweep(_) => sweep_facts(),
        Command::Calibrate(_) => calibrate_facts(),
        Command::Explain(_) => explain_facts(),
        Command::WhatIf(_) => what_if_facts(),
        Command::Describe { .. } => Facts {
            writes: "nothing",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[],
            results: vec![json(DESCRIBE_FORMAT, "taktsim schema describe")],
            exits: &[(0, &[]), (1, COMMON_ARGS), (7, WRITE_ERROR), INTERNAL],
            example: "taktsim describe run",
        },
        Command::Schema { .. } => Facts {
            writes: "nothing",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[],
            results: vec![("json", "https://json-schema.org/draft/2020-12/schema", None)],
            exits: &[(0, &[]), (1, COMMON_ARGS), (7, WRITE_ERROR), INTERNAL],
            example: "taktsim schema Machine",
        },
        Command::Validate { .. } => Facts {
            writes: "nothing",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[("<model>", "taktsim schema model")],
            results: vec![json(VALIDATION_FORMAT, "taktsim schema validation")],
            exits: &[
                (0, &[]),
                (1, &["args.*", "model.*", "set.*"]),
                (7, &["io.stdout", "model.io"]),
                INTERNAL,
            ],
            example: "taktsim validate line.yaml --format json",
        },
        Command::Run(_) => Facts {
            writes: "a run in the run store",
            long_running: true,
            budget: Some(run_budget()),
            needs_person: false,
            input_schemas: &[("<model>", "taktsim schema model")],
            results: vec![
                json(RESULT_FORMAT, "taktsim schema result"),
                summary(RESULT_SUMMARY_FORMAT, "taktsim schema result-summary"),
            ],
            exits: RUN_EXITS,
            example: "taktsim run line.yaml --seed 1..10 --format json-summary",
        },
    }
}

/// The facts of `shapes`, which is a trial (ADR-0066 §2, §6).
fn shapes_facts() -> Facts {
    Facts {
        writes: "nothing",
        long_running: false,
        budget: None,
        needs_person: false,
        input_schemas: &[
            ("<model>", "taktsim schema model"),
            ("the file beside it", "taktsim schema shapes"),
        ],
        results: vec![json(SHAPES_CHECK_FORMAT, "taktsim schema shapes-check")],
        exits: &[
            (0, &[]),
            (1, &["args.*", "model.*"]),
            (7, &["io.stdout", "model.io", "shapes.no_file"]),
            INTERNAL,
        ],
        example: "taktsim shapes line.yaml --format json",
    }
}

/// The facts of `view` and of its command (ADR-0063 §6, ADR-0064).
fn view_facts(args: &ViewArgs) -> Facts {
    match &args.command {
        None => Facts {
            writes: "the layout file beside the model, when a person moves a component in the viewer (`taktsim schema layout`); with `--save`, only the web page it names",
            long_running: true,
            budget: None,
            needs_person: false,
            input_schemas: &[
                ("<model>", "taktsim schema model"),
                (
                    "--fit",
                    "taktsim schema calibration, or taktsim schema comparison",
                ),
            ],
            results: Vec::new(),
            exits: VIEW_EXITS,
            example: "taktsim view line.yaml",
        },
        Some(ViewCommand::Focus(_)) => Facts {
            writes: "nothing",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[],
            results: vec![json(VIEW_FOCUS_FORMAT, "taktsim schema view-focus")],
            exits: VIEW_FOCUS_EXITS,
            example: "taktsim view focus weld --at 2h",
        },
    }
}

/// The facts of `check-data` (ADR-0075 §5).
fn check_data_facts() -> Facts {
    Facts {
        writes: "nothing",
        long_running: false,
        budget: None,
        needs_person: false,
        input_schemas: &[
            ("<model>", "taktsim schema model"),
            ("<observations>", "taktsim schema observations"),
            ("--checks", "taktsim schema checks"),
        ],
        results: vec![json(DATA_QUALITY_FORMAT, "taktsim schema data-quality")],
        exits: CHECK_DATA_EXITS,
        example: "taktsim check-data line.yaml measured.csv --checks line.checks.yaml --format json",
    }
}

/// The facts of `compare` (ADR-0036 §11).
fn compare_facts() -> Facts {
    Facts {
        writes: "nothing",
        long_running: false,
        budget: None,
        needs_person: false,
        input_schemas: &[
            ("<observations>", "taktsim schema observations"),
            ("--checks", "taktsim schema checks"),
        ],
        results: vec![
            json(COMPARISON_FORMAT, "taktsim schema comparison"),
            summary(
                COMPARISON_SUMMARY_FORMAT,
                "taktsim schema comparison-summary",
            ),
        ],
        exits: COMPARE_EXITS,
        example: "taktsim compare exp-0000000000000000000000000000000000000000000000000000000000000000 measured.csv --checks line.checks.yaml --format json-summary",
    }
}

/// The facts of `stop-costs` (ADR-0077 §2).
fn stop_costs_facts() -> Facts {
    Facts {
        writes: "nothing; with `--view` the file `<model>.layout.json`, when a person moves a station in the page",
        long_running: true,
        budget: Some(Json::object([
            (
                "flags",
                Json::Array(vec![Json::from("--max-stops"), Json::from("--max-seconds")]),
            ),
            (
                "required",
                Json::from(format!(
                    "never: without them the {} longest stops are tried",
                    taktsim_run::DEFAULT_STOPS
                )),
            ),
        ])),
        needs_person: false,
        input_schemas: &[
            ("<model>", "taktsim schema model"),
            ("<observations>", "taktsim schema observations"),
            ("--checks", "taktsim schema checks"),
        ],
        results: vec![json(STOP_COSTS_FORMAT, "taktsim schema stop-costs")],
        exits: STOP_COSTS_EXITS,
        example: "taktsim stop-costs line.yaml measured.csv --checks line.checks.yaml --day 2026-03-17 --format json",
    }
}

/// The facts of `sweep` (ADR-0070 §6).
fn sweep_facts() -> Facts {
    Facts {
        writes: "a run or an experiment per setting in the run store",
        long_running: true,
        budget: Some(run_budget()),
        needs_person: false,
        input_schemas: &[("<model>", "taktsim schema model")],
        results: vec![json(SWEEP_FORMAT, "taktsim schema sweep")],
        exits: SWEEP_EXITS,
        example: "taktsim sweep line.yaml --vary components.cut.cycle_time=40s,45s,50s --seed 1..20 --format json",
    }
}

/// The facts of `calibrate` (ADR-0073).
fn calibrate_facts() -> Facts {
    Facts {
        writes: "the fitted model to `--out` with its certificate beside it, and the runs that judge it to the run store",
        long_running: true,
        budget: Some(Json::object([
            (
                "flags",
                Json::Array(vec![Json::from("--max-runs"), Json::from("--max-seconds")]),
            ),
            (
                "required",
                Json::from(format!(
                    "both; {} of `--max-runs` judge the fitted model",
                    taktsim_run::JUDGING_SEEDS
                )),
            ),
        ])),
        needs_person: false,
        input_schemas: &[
            ("<model>", "taktsim schema model"),
            ("<observations>", "taktsim schema observations"),
            ("--checks", "taktsim schema checks"),
        ],
        results: vec![json(CALIBRATION_FORMAT, "taktsim schema calibration")],
        exits: CALIBRATE_EXITS,
        example: "taktsim calibrate line.yaml measured.csv --checks line.checks.yaml --seed 1..20 --max-runs 5000 --max-seconds 600 --out line.fitted.yaml --format json",
    }
}

/// The facts of `explain` (ADR-0071 §6).
fn explain_facts() -> Facts {
    Facts {
        writes: "a run or an experiment per change in the run store",
        long_running: true,
        budget: Some(Json::object([
            (
                "flags",
                Json::Array(vec![
                    Json::from("--max-changes"),
                    Json::from("--max-seconds"),
                ]),
            ),
            (
                "required",
                Json::from(format!(
                    "`--max-seconds`, for a run with `experiment.precision`; `--max-changes` is {} without it",
                    taktsim_run::DEFAULT_CHANGES
                )),
            ),
        ])),
        needs_person: false,
        input_schemas: &[],
        results: vec![json(EXPLAIN_FORMAT, "taktsim schema explain")],
        exits: EXPLAIN_EXITS,
        example: "taktsim explain exp-0000000000000000000000000000000000000000000000000000000000000000 --metric \"throughput(sink)\" --format json",
    }
}

/// The facts of `what-if` (ADR-0038 §12).
fn what_if_facts() -> Facts {
    Facts {
        writes: "nothing",
        long_running: false,
        budget: None,
        needs_person: false,
        input_schemas: &[],
        results: vec![
            json(WHAT_IF_FORMAT, "taktsim schema what-if"),
            summary(WHAT_IF_SUMMARY_FORMAT, "taktsim schema what-if-summary"),
        ],
        exits: WHAT_IF_EXITS,
        example: "taktsim what-if exp-0000000000000000000000000000000000000000000000000000000000000000 exp-1111111111111111111111111111111111111111111111111111111111111111 --metric \"throughput(sink)\" --format json-summary",
    }
}

/// The warning types a command can print; it goes on after each. Exhaustive, so a new
/// command states its own.
/// The help of `--format` on a command whose result is JSON whatever the format
/// (ADR-0047 §5): the flag sets only how errors and warnings are written on stderr.
const JSON_ONLY_FORMAT_HELP: &str = "How to print errors and warnings on stderr: `json` and `json-summary` are JSON Lines. The result on stdout is the same JSON under every value";

/// Whether a command prints its result as JSON whatever `--format` says (ADR-0047 §5):
/// a JSON Schema, `describe`'s own document and a stored document byte for byte.
/// Exhaustive, as `facts`.
pub(crate) const fn result_always_json(command: &Command) -> bool {
    match command {
        Command::Describe { .. }
        | Command::Schema { .. }
        | Command::Store {
            command: StoreCommand::Show(_),
        } => true,
        Command::Validate { .. }
        | Command::Run(_)
        | Command::Render { .. }
        | Command::Shapes { .. }
        | Command::View(_)
        | Command::CheckData(_)
        | Command::Compare(_)
        | Command::StopCosts(_)
        | Command::Sweep(_)
        | Command::Explain(_)
        | Command::Calibrate(_)
        | Command::WhatIf(_)
        | Command::Trace { .. }
        | Command::Store {
            command: StoreCommand::List(_) | StoreCommand::Remove(_),
        } => false,
    }
}

/// The warnings about a model that is valid.
const MODEL_WARNINGS: &[&str] = &[
    "model.unused_calendar",
    "model.stop_at_start",
    "model.source_without_orders",
    "model.exceptions_outside_run",
    "model.stops_not_drawn",
    "model.recorded_outside_run",
];

/// The warnings of `calibrate`.
const CALIBRATE_WARNINGS: &[&str] = &[
    "model.unused_calendar",
    "model.stop_at_start",
    "model.source_without_orders",
    "model.exceptions_outside_run",
    "model.stops_not_drawn",
    "model.recorded_outside_run",
    "run.no_signal_handler",
    "calibrate.written_anew",
    "calibrate.drifted",
];

/// The warnings of `stop-costs`, which are about the data and the day.
const STOP_COSTS_WARNINGS: &[&str] = &[
    "stop_costs.no_length",
    "stop_costs.orders_done",
    "stop_costs.outside_day",
    "stop_costs.uneven_days",
    "stop_costs.uneven_hours",
];

const fn warnings(command: &Command) -> &'static [&'static str] {
    match command {
        Command::Compare(_) => &[
            "compare.not_shown_within",
            "compare.measured_varies_more",
            "compare.unequal_totals",
            "compare.reason_without_rows",
            "compare.orders_without_rows",
            "compare.orders_not_in_model",
            "compare.beyond_readings",
        ],
        Command::StopCosts(_) => STOP_COSTS_WARNINGS,
        Command::Run(_) => &[
            "model.unused_calendar",
            "model.stop_at_start",
            "model.source_without_orders",
            "model.exceptions_outside_run",
            "model.stops_not_drawn",
            "model.recorded_outside_run",
            "run.flag_unused",
            "run.large_traces",
            "run.seed_unused",
            "run.no_signal_handler",
            "run.certificate_stale",
            "run.certificate_unreadable",
        ],
        Command::View(ViewArgs { command: None, .. }) => &[
            "model.unused_calendar",
            "model.stop_at_start",
            "model.source_without_orders",
            "model.exceptions_outside_run",
            "model.stops_not_drawn",
            "model.recorded_outside_run",
            "run.no_signal_handler",
            "view.lines_left_out",
        ],
        Command::Sweep(_) => &[
            "model.unused_calendar",
            "model.stop_at_start",
            "model.source_without_orders",
            "model.exceptions_outside_run",
            "model.stops_not_drawn",
            "model.recorded_outside_run",
            "run.flag_unused",
            "run.large_traces",
            "run.seed_unused",
            "run.no_signal_handler",
            "sweep.not_judged",
            "sweep.no_value",
        ],
        Command::Calibrate(_) => CALIBRATE_WARNINGS,
        Command::Explain(_) => &[
            "model.unused_calendar",
            "model.stop_at_start",
            "model.source_without_orders",
            "model.exceptions_outside_run",
            "model.stops_not_drawn",
            "model.recorded_outside_run",
            "explain.not_judged",
            "run.flag_unused",
            "run.large_traces",
            "run.seed_unused",
            "run.no_signal_handler",
            "view.lines_left_out",
        ],
        Command::WhatIf(_) => &[
            "what_if.not_judged",
            "what_if.windows_differ",
            "what_if.floor_not_applied",
        ],
        Command::Store {
            command: StoreCommand::Remove(_),
        } => &["store.none_here", "store.tmp_left"],
        Command::Store {
            command: StoreCommand::List(_),
        } => &["store.none_here"],
        Command::Store {
            command: StoreCommand::Show(_),
        } => &["store.traces_missing"],
        Command::Validate { .. } => MODEL_WARNINGS,
        Command::Shapes { .. } => &[
            "shapes.keeps_symbol",
            "shapes.unknown_station",
            "shapes.unknown_unit",
            "shapes.unused",
        ],
        Command::View(ViewArgs {
            command: Some(ViewCommand::Focus(_)),
            ..
        })
        | Command::CheckData(_)
        | Command::Render { .. }
        | Command::Trace { .. }
        | Command::Describe { .. }
        | Command::Schema { .. } => &[],
    }
}

/// The progress lines a command can print on stderr.
const fn progress_lines(command: &Command) -> &'static [&'static str] {
    match command {
        Command::Run(_) => &[
            "run.store",
            "run.traces_missing",
            "run.traces_kept",
            "run.threads",
            "run.ended",
            "run.certificate",
            "run.no_certificate",
        ],
        Command::Sweep(_) => &["sweep.setting"],
        Command::Calibrate(_) => &["calibrate.runs"],
        Command::Explain(_) => &["explain.change", "view.ready"],
        Command::StopCosts(_) => &["view.ready"],
        Command::View(ViewArgs { command: None, .. }) => &["view.ready", "view.saved"],
        Command::View(ViewArgs {
            command: Some(ViewCommand::Focus(_)),
            ..
        })
        | Command::CheckData(_)
        | Command::Compare(_)
        | Command::WhatIf(_)
        | Command::Store { .. }
        | Command::Validate { .. }
        | Command::Shapes { .. }
        | Command::Render { .. }
        | Command::Trace { .. }
        | Command::Describe { .. }
        | Command::Schema { .. } => &[],
    }
}

/// The facts of the commands of `store` (ADR-0033 §6, §8).
fn store_facts(command: &StoreCommand) -> Facts {
    match command {
        StoreCommand::List(_) => Facts {
            writes: "nothing",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[],
            results: vec![json(STORE_LISTING_FORMAT, "taktsim schema store-listing")],
            exits: STORE_LIST_EXITS,
            example: "taktsim store list --format json",
        },
        StoreCommand::Show(_) => Facts {
            writes: "nothing",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[],
            results: vec![json(RESULT_FORMAT, "taktsim schema result")],
            exits: STORE_SHOW_EXITS,
            example: "taktsim store show exp-0000000000000000000000000000000000000000000000000000000000000000 --format json",
        },
        StoreCommand::Remove(_) => Facts {
            writes: "removes runs and experiment documents from the run store",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[],
            results: vec![json(REMOVAL_FORMAT, "taktsim schema removal")],
            exits: STORE_REMOVE_EXITS,
            example: "taktsim store remove exp-0000000000000000000000000000000000000000000000000000000000000000 --format json",
        },
    }
}

/// What `run` may spend, and when each flag is required (ADR-0025 §4).
fn run_budget() -> Json {
    Json::object([
        (
            "flags",
            Json::Array(vec![Json::from("--max-runs"), Json::from("--max-seconds")]),
        ),
        (
            "required",
            Json::from(format!(
                "both, with `experiment.precision`, and for a list of more than {} seeds; a shorter list is its own budget",
                taktsim_run::MAX_SHORT_LIST
            )),
        ),
        ("short_list", Json::from(taktsim_run::MAX_SHORT_LIST)),
        ("max_seeds", Json::from(taktsim_run::MAX_SEEDS)),
    ])
}

fn calibrate_args() -> crate::args::CalibrateArgs {
    crate::args::CalibrateArgs {
        model: std::path::PathBuf::new(),
        observations: std::path::PathBuf::new(),
        checks: std::path::PathBuf::new(),
        seed: Vec::new(),
        max_runs: None,
        max_seconds: None,
        out: None,
        threads: None,
        max_memory_mib: None,
        store: None,
        details: false,
    }
}

fn run_args() -> crate::args::RunArgs {
    crate::args::RunArgs {
        model: std::path::PathBuf::new(),
        seed: Vec::new(),
        horizon: None,
        set: Vec::new(),
        store: None,
        max_events: None,
        max_runs: None,
        max_seconds: None,
        threads: None,
        max_memory_mib: None,
        no_reuse: false,
        no_traces: false,
        details: false,
    }
}

/// A `stop-costs`, for [`every_command`].
fn stop_costs_command() -> Command {
    Command::StopCosts(crate::args::StopCostsArgs {
        model: std::path::PathBuf::new(),
        observations: std::path::PathBuf::new(),
        checks: std::path::PathBuf::new(),
        day: None,
        metric: None,
        drawn: Vec::new(),
        seed: Vec::new(),
        max_stops: taktsim_run::DEFAULT_STOPS,
        max_seconds: None,
        without: Vec::new(),
        page: crate::args::StopCostsPage {
            view: false,
            port: None,
            no_open: false,
        },
    })
}

/// One value of each command, to take the facts of each. A command the parser has
/// and this list does not fails `every_command_has_its_facts`.
pub(crate) fn every_command() -> Vec<Command> {
    let mut commands = vec![
        Command::Describe {
            command: Vec::new(),
        },
        Command::Schema {
            name: String::new(),
        },
        Command::Validate {
            model: std::path::PathBuf::new(),
            set: Vec::new(),
        },
        Command::Run(run_args()),
        Command::Sweep(crate::args::SweepArgs {
            vary: String::new(),
            metric: Vec::new(),
            run: run_args(),
        }),
        Command::Render {
            model: std::path::PathBuf::new(),
            set: Vec::new(),
        },
        Command::Shapes {
            model: std::path::PathBuf::new(),
        },
    ];
    let focus = ViewCommand::Focus(crate::args::ViewFocusArgs {
        component: String::new(),
        at: None,
        port: 1,
    });
    for command in [None, Some(focus)] {
        commands.push(Command::View(ViewArgs {
            command,
            model: None,
            run: None,
            at: None,
            store: None,
            set: Vec::new(),
            port: None,
            no_open: false,
            fit: None,
            save: None,
        }));
    }
    commands.push(Command::CheckData(crate::args::CheckDataArgs {
        model: std::path::PathBuf::new(),
        observations: std::path::PathBuf::new(),
        checks: std::path::PathBuf::new(),
    }));
    commands.extend([Command::Calibrate(calibrate_args()), stop_costs_command()]);
    if let Ok(id) = <taktsim_run::ExperimentId as Decode>::EXAMPLE.parse() {
        commands.push(Command::Compare(crate::args::CompareArgs {
            id,
            observations: std::path::PathBuf::new(),
            checks: std::path::PathBuf::new(),
            store: None,
            details: false,
        }));
    }
    if let Ok(id) = <taktsim_run::ExperimentId as Decode>::EXAMPLE.parse() {
        commands.push(Command::Explain(crate::args::ExplainArgs {
            id,
            metric: None,
            max_changes: taktsim_run::DEFAULT_CHANGES,
            max_seconds: None,
            threads: None,
            max_memory_mib: None,
            no_traces: false,
            store: None,
            details: false,
            page: crate::args::ExplainPage {
                view: false,
                port: None,
                no_open: false,
            },
        }));
    }
    if let Ok(base) = <taktsim_run::ExperimentId as Decode>::EXAMPLE.parse() {
        commands.push(Command::WhatIf(crate::args::WhatIfArgs {
            base,
            other: None,
            metric: Vec::new(),
            target: Vec::new(),
            store: None,
            details: false,
        }));
    }
    // The example id parses; if it did not, `every_command_has_its_facts` would say so.
    if let Ok(run_id) = <taktsim_run::RunId as Decode>::EXAMPLE.parse() {
        commands.push(Command::Trace {
            command: TraceCommand::Query(crate::args::TraceQueryArgs {
                run_id,
                filter: None,
                limit: 100,
                cursor: None,
                store: None,
            }),
        });
    }
    commands.extend(every_store_command());
    commands
}

/// One value of each command of `store`.
fn every_store_command() -> Vec<Command> {
    let mut commands = vec![Command::Store {
        command: StoreCommand::List(crate::args::StoreListArgs { store: None }),
    }];
    if let Ok(id) = <taktsim_run::ExperimentId as Decode>::EXAMPLE.parse::<taktsim_run::StoredId>()
    {
        commands.push(Command::Store {
            command: StoreCommand::Show(crate::args::StoreShowArgs {
                id: id.clone(),
                store: None,
            }),
        });
        commands.push(Command::Store {
            command: StoreCommand::Remove(crate::args::StoreRemoveArgs {
                ids: vec![id],
                loose: false,
                model_hash: None,
                dry_run: false,
                store: None,
            }),
        });
    }
    commands
}

/// The words the parser knows a command by, separated by one space: `trace query`
/// (ADR-0033 §1). Exhaustive, as `facts`.
pub(crate) const fn command_name(command: &Command) -> &'static str {
    match command {
        Command::Describe { .. } => "describe",
        Command::Schema { .. } => "schema",
        Command::Validate { .. } => "validate",
        Command::Run(_) => "run",
        Command::Render { .. } => "render",
        Command::Shapes { .. } => "shapes",
        Command::View(ViewArgs { command: None, .. }) => "view",
        Command::View(ViewArgs {
            command: Some(ViewCommand::Focus(_)),
            ..
        }) => "view focus",
        Command::CheckData(_) => "check-data",
        Command::Compare(_) => "compare",
        Command::StopCosts(_) => "stop-costs",
        Command::Sweep(_) => "sweep",
        Command::Calibrate(_) => "calibrate",
        Command::Explain(_) => "explain",
        Command::WhatIf(_) => "what-if",
        Command::Trace {
            command: TraceCommand::Query(_),
        } => "trace query",
        Command::Store {
            command: StoreCommand::List(_),
        } => "store list",
        Command::Store {
            command: StoreCommand::Show(_),
        } => "store show",
        Command::Store {
            command: StoreCommand::Remove(_),
        } => "store remove",
    }
}

/// Every command the parser holds, by its full name. A group that does nothing by itself
/// has no facts and is not a command (ADR-0033 §1); `view` is both.
pub(crate) fn leaves(parser: &clap::Command) -> Vec<(String, &clap::Command)> {
    let mut leaves = Vec::new();
    for sub in parser.get_subcommands() {
        if !sub.is_subcommand_required_set() {
            leaves.push((sub.get_name().to_owned(), sub));
        }
        for leaf in sub.get_subcommands() {
            leaves.push((format!("{} {}", sub.get_name(), leaf.get_name()), leaf));
        }
    }
    leaves
}

/// Any JSON value.
#[derive(Debug, Clone, PartialEq)]
struct AnyJson(Json);

impl Encode for AnyJson {
    fn encode(&self) -> Json {
        self.0.clone()
    }
}

impl Decode for AnyJson {
    const EXPECTED: &'static str = "any JSON value";
    const EXAMPLE: &'static str = "{}";

    fn decode(node: &Node, _: &mut Decoder) -> Option<Self> {
        Some(Self(node.to_json()))
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([("description", Json::from("Any JSON value."))])
    }
}

/// Whether an argument may be given more than once: `repeatable` in the document
/// (ADR-0038 §12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Repeat {
    Once,
    Repeatable,
}

/// One argument or flag of a command.
#[derive(Debug, Clone, PartialEq)]
struct ArgumentInfo {
    name: String,
    help: String,
    value_type: String,
    required: bool,
    positional: bool,
    takes_value: bool,
    repeatable: Repeat,
    default: Option<String>,
    allowed: Vec<String>,
}

impl Encode for ArgumentInfo {
    fn encode(&self) -> Json {
        Json::object([])
            .with("name", &self.name)
            .with("help", &self.help)
            .with("type", &self.value_type)
            .with("required", &self.required)
            .with("positional", &self.positional)
            .with("takes_value", &self.takes_value)
            .with("repeatable", &(self.repeatable == Repeat::Repeatable))
            .with_optional("default", self.default.as_ref())
            .with("allowed", &self.allowed)
    }
}

impl Record for ArgumentInfo {
    const EXPECTED: &'static str = "an argument of a command";
    const EXAMPLE: &'static str = "{name: --seed, type: seed, required: false}";
    const SCHEMA_NAME: Option<&'static str> = Some("Argument");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let name = fields.required("name");
        let help = fields.required("help");
        let value_type = fields.required("type");
        let required = fields.required("required");
        let positional = fields.required("positional");
        let takes_value = fields.required("takes_value");
        let repeatable = fields.required::<bool>("repeatable");
        let default = fields.optional("default");
        let allowed = fields.required("allowed");
        Some(Self {
            name: name?,
            help: help?,
            value_type: value_type?,
            required: required?,
            positional: positional?,
            takes_value: takes_value?,
            repeatable: if repeatable? {
                Repeat::Repeatable
            } else {
                Repeat::Once
            },
            default: default?,
            allowed: allowed?,
        })
    }
}

/// An input document of a command, by reference.
#[derive(Debug, Clone, PartialEq)]
struct InputSchema {
    argument: String,
    schema_command: String,
}

impl Encode for InputSchema {
    fn encode(&self) -> Json {
        Json::object([])
            .with("argument", &self.argument)
            .with("schema_command", &self.schema_command)
    }
}

impl Record for InputSchema {
    const EXPECTED: &'static str = "an input document by reference";
    const EXAMPLE: &'static str = "{argument: <model>, schema_command: taktsim schema model}";
    const SCHEMA_NAME: Option<&'static str> = Some("InputSchema");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let argument = fields.required("argument");
        let schema_command = fields.required("schema_command");
        Some(Self {
            argument: argument?,
            schema_command: schema_command?,
        })
    }
}

/// A document a command prints, by reference.
#[derive(Debug, Clone, PartialEq)]
struct ResultSchema {
    format: String,
    document: String,
    schema_command: Option<String>,
}

impl Encode for ResultSchema {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &self.format)
            .with("document", &self.document)
            .with_optional("schema_command", self.schema_command.as_ref())
    }
}

impl Record for ResultSchema {
    const EXPECTED: &'static str = "a document a command prints, by reference";
    const EXAMPLE: &'static str =
        "{format: json, document: taktsim-result/1, schema_command: taktsim schema result}";
    const SCHEMA_NAME: Option<&'static str> = Some("ResultSchema");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required("format");
        fields.describe_key("format", "The value of `--format` that prints it.");
        let document = fields.required("document");
        fields.describe_key("document", "The document's own `format`.");
        let schema_command = fields.optional("schema_command");
        fields.describe_key("schema_command", "The command that prints its JSON Schema.");
        Some(Self {
            format: format?,
            document: document?,
            schema_command: schema_command?,
        })
    }
}

/// One command: in the index its name, purpose and example, else also its detail.
#[derive(Debug, Clone, PartialEq)]
struct CommandInfo {
    name: String,
    purpose: String,
    example: String,
    detail: Option<CommandDetail>,
}

/// What `describe <command>` says of a command and the index leaves out.
#[derive(Debug, Clone, PartialEq)]
struct CommandDetail {
    writes: String,
    long_running: bool,
    budget: Option<AnyJson>,
    needs_person: bool,
    arguments: Vec<ArgumentInfo>,
    input_schemas: Vec<InputSchema>,
    result_schemas: Vec<ResultSchema>,
    exit_codes: Vec<CommandExit>,
    warning_types: Vec<String>,
    /// Left out when empty.
    progress_types: Vec<String>,
}

impl Encode for CommandInfo {
    fn encode(&self) -> Json {
        let brief = Json::object([])
            .with("name", &self.name)
            .with("purpose", &self.purpose)
            .with("example", &self.example);
        let Some(detail) = &self.detail else {
            return brief;
        };
        brief
            .with("writes", &detail.writes)
            .with("long_running", &detail.long_running)
            .with_optional("budget", detail.budget.as_ref())
            .with("needs_person", &detail.needs_person)
            .with("arguments", &detail.arguments)
            .with("input_schemas", &detail.input_schemas)
            .with("result_schemas", &detail.result_schemas)
            .with("exit_codes", &detail.exit_codes)
            .with("warning_types", &detail.warning_types)
            .with_optional(
                "progress_types",
                (!detail.progress_types.is_empty()).then_some(&detail.progress_types),
            )
    }
}

impl Record for CommandInfo {
    const EXPECTED: &'static str = "a command";
    const EXAMPLE: &'static str = "{name: run, purpose: Run a model.}";
    const SCHEMA_NAME: Option<&'static str> = Some("Command");
    const DESCRIPTION: Option<&'static str> = Some(
        "A command. The index has its `name`, `purpose` and `example`; the other keys come with `describe <command>` and `describe all`.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let name = fields.required("name");
        let purpose = fields.required("purpose");
        let example = fields.required("example");
        let writes = fields.optional::<String>("writes");
        let long_running = fields.optional::<bool>("long_running");
        let budget = fields.optional("budget");
        let needs_person = fields.optional::<bool>("needs_person");
        let arguments = fields.optional::<Vec<ArgumentInfo>>("arguments");
        let input_schemas = fields.optional::<Vec<InputSchema>>("input_schemas");
        let result_schemas = fields.optional::<Vec<ResultSchema>>("result_schemas");
        let exit_codes = fields.optional::<Vec<CommandExit>>("exit_codes");
        let warning_types = fields.optional::<Vec<String>>("warning_types");
        let progress_types = fields.optional::<Vec<String>>("progress_types");
        fields.describe_key(
            "progress_types",
            "The progress lines it can print on stderr; `run` prints none with `--format json-summary`. Absent if there are none.",
        );
        let (long_running, budget, needs_person) = (long_running?, budget?, needs_person?);
        let (arguments, input_schemas) = (arguments?, input_schemas?);
        let (result_schemas, exit_codes) = (result_schemas?, exit_codes?);
        let (warning_types, progress_types) = (warning_types?, progress_types?);
        Some(Self {
            name: name?,
            purpose: purpose?,
            example: example?,
            detail: writes?.map(|writes| CommandDetail {
                writes,
                long_running: long_running.unwrap_or_default(),
                budget,
                needs_person: needs_person.unwrap_or_default(),
                arguments: arguments.unwrap_or_default(),
                input_schemas: input_schemas.unwrap_or_default(),
                result_schemas: result_schemas.unwrap_or_default(),
                exit_codes: exit_codes.unwrap_or_default(),
                warning_types: warning_types.unwrap_or_default(),
                progress_types: progress_types.unwrap_or_default(),
            }),
        })
    }
}

/// One line of the table of exit codes.
#[derive(Debug, Clone, PartialEq)]
struct ExitCodeInfo {
    code: u32,
    meaning: String,
}

impl Encode for ExitCodeInfo {
    fn encode(&self) -> Json {
        Json::object([])
            .with("code", &self.code)
            .with("meaning", &self.meaning)
    }
}

impl Record for ExitCodeInfo {
    const EXPECTED: &'static str = "an exit code and its meaning";
    const EXAMPLE: &'static str = "{code: 0, meaning: success}";
    const SCHEMA_NAME: Option<&'static str> = Some("ExitCode");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let code = fields.required("code");
        let meaning = fields.required("meaning");
        Some(Self {
            code: code?,
            meaning: meaning?,
        })
    }
}

/// The value of the document's `format`.
struct DescribeFormat;

impl Decode for DescribeFormat {
    const EXPECTED: &'static str = DESCRIBE_FORMAT;
    const EXAMPLE: &'static str = DESCRIBE_FORMAT;

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        if String::decode(node, cx)? == DESCRIBE_FORMAT {
            return Some(Self);
        }
        cx.wrong_type::<Self>(node);
        None
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([("const", Json::from(DESCRIBE_FORMAT))])
    }
}

/// What `taktsim describe` is asked for (ADR-0052 §1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Topic {
    /// Nothing: the index.
    Index,
    /// These commands: one, or each command of a group.
    Commands(Vec<String>),
    /// Everything.
    All,
}

impl Topic {
    /// What the words after `describe` ask for, `trace query` as one word or two; the
    /// error line of a name there is no command of.
    pub(crate) fn of(words: &[String]) -> Result<Self, Box<Diagnostic>> {
        let name = words
            .iter()
            .flat_map(|word| word.split_whitespace())
            .collect::<Vec<_>>()
            .join(" ");
        if words.is_empty() {
            return Ok(Self::Index);
        }
        if name == "all" {
            return Ok(Self::All);
        }
        let parser = built_parser();
        let names: Vec<String> = leaves(&parser).into_iter().map(|(name, _)| name).collect();
        let group = format!("{name} ");
        let asked: Vec<String> = names
            .iter()
            .filter(|known| !name.is_empty() && known.starts_with(&group))
            .cloned()
            .collect();
        // `view` is a command itself: its name asks for that one alone.
        let asked = if names.contains(&name) {
            vec![name.clone()]
        } else {
            asked
        };
        if asked.is_empty() {
            let line = Diagnostic::error("args.unknown_command", format!("no command `{name}`"))
                .at("<command>")
                .found(name)
                .allowed(topic_names(&names).join(", "))
                .example("taktsim describe run");
            return Err(Box::new(line));
        }
        Ok(Self::Commands(asked))
    }

    /// The word of the document's `describes`.
    const fn word(&self) -> &'static str {
        match self {
            Self::Index => "index",
            Self::Commands(_) => "command",
            Self::All => "all",
        }
    }

    /// Whether the document holds the command `name`.
    fn holds(&self, name: &str) -> bool {
        match self {
            Self::Index | Self::All => true,
            Self::Commands(asked) => asked.iter().any(|a| a == name),
        }
    }
}

/// What `describe` takes: every command, each group once before its commands, and `all`.
fn topic_names(commands: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for command in commands {
        if let Some((group, _)) = command.split_once(' ')
            && !names.iter().any(|name| name == group)
        {
            names.push(group.to_owned());
        }
        names.push(command.clone());
    }
    names.push("all".to_owned());
    names
}

/// The document `taktsim describe` prints, in one of three forms that `describes`
/// tells apart (ADR-0052 §1).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Describe {
    describes: String,
    package_version: String,
    exit_codes: Vec<ExitCodeInfo>,
    /// With `all` only.
    error_schema: Option<AnyJson>,
    /// With `all` only.
    schema: Option<AnyJson>,
    commands: Vec<CommandInfo>,
    /// The kinds of metric a run reports, for a checks file (issue #133): with `all`,
    /// and with a command that takes their names.
    metrics: Option<Vec<MetricKind>>,
}

impl Encode for Describe {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &DESCRIBE_FORMAT)
            .with("describes", &self.describes)
            .with("package_version", &self.package_version)
            .with("exit_codes", &self.exit_codes)
            .with_optional("error_schema", self.error_schema.as_ref())
            .with_optional("schema", self.schema.as_ref())
            .with("commands", &self.commands)
            .with_optional("metrics", self.metrics.as_ref())
    }
}

impl Record for Describe {
    const EXPECTED: &'static str = "the description of the CLI";
    const EXAMPLE: &'static str = "{format: taktsim-describe/2, describes: index}";
    const DESCRIPTION: Option<&'static str> = Some(
        "The commands of the CLI, their inputs, outputs and errors. Generated from its types; do not edit.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<DescribeFormat>("format");
        let describes = fields.required("describes");
        fields.describe_key(
            "describes",
            "`index`: every command's name, purpose and example, from `describe`. `command`: one command in full, or each of a group, from `describe <command>`. `all`: every command in full with the metrics and the schemas of this document and of an error, from `describe all`.",
        );
        let package_version = fields.required("package_version");
        let exit_codes = fields.required("exit_codes");
        let error_schema = fields.optional("error_schema");
        fields.describe_key(
            "error_schema",
            "The JSON Schema of an error line on stderr, with `describe all`; `taktsim schema error` prints it too.",
        );
        let schema = fields.optional("schema");
        fields.describe_key(
            "schema",
            "The JSON Schema of this document, with `describe all`; `taktsim schema describe` prints it too.",
        );
        let commands = fields.required("commands");
        let metrics = fields.optional("metrics");
        fields.describe_key(
            "metrics",
            "The kinds of metric a run reports, with `describe all` and with the commands that take a metric's name: `compare` and `what-if`.",
        );
        format?;
        Some(Self {
            describes: describes?,
            package_version: package_version?,
            exit_codes: exit_codes?,
            error_schema: error_schema?,
            schema: schema?,
            commands: commands?,
            metrics: metrics?,
        })
    }
}

/// The schema of the document itself.
pub(crate) fn describe_schema() -> Json {
    record_schema::<Describe>().with("title", &DESCRIBE_FORMAT)
}

/// The type word of one argument of the parser.
fn argument_info(arg: &clap::Arg) -> ArgumentInfo {
    let takes_value = arg.get_action().takes_values();
    let value_name = arg
        .get_value_names()
        .and_then(|names| names.first())
        .map(ToString::to_string);
    let positional = arg.is_positional();
    let name = match (arg.get_long(), &value_name, positional) {
        (Some(long), _, _) => format!("--{long}"),
        (None, Some(value), _) => format!("<{}>", value.to_lowercase().replace('_', "-")),
        (None, None, _) => arg.get_id().to_string(),
    };
    let value_type = if takes_value {
        value_name
            .as_deref()
            .and_then(value_type)
            .map_or("unknown", |t| t.word)
    } else {
        "boolean"
    };
    let default = arg
        .get_default_values()
        .first()
        .map(|d| d.to_string_lossy().into_owned())
        .filter(|_| takes_value);
    ArgumentInfo {
        name,
        help: arg.get_help().map_or_else(String::new, ToString::to_string),
        value_type: value_type.to_owned(),
        required: arg.is_required_set(),
        positional,
        takes_value,
        repeatable: if matches!(arg.get_action(), clap::ArgAction::Append) {
            Repeat::Repeatable
        } else {
            Repeat::Once
        },
        default,
        allowed: arg
            .get_possible_values()
            .iter()
            .filter(|_| takes_value)
            .map(|value| value.get_name().to_owned())
            .collect(),
    }
}

/// The parser, built, so global flags are on every command.
pub(crate) fn built_parser() -> clap::Command {
    let mut parser = Cli::command();
    parser.build();
    parser
}

/// The parser the command line is read with: [`built_parser`]'s, and `--help` ends with
/// the exit codes, of all commands or of the one asked about (ADR-0052 §1).
pub(crate) fn parser_with_exit_codes() -> clap::Command {
    let mut parser = Cli::command().after_help(exit_code_help(EXIT_CODES.iter().copied()));
    for command in every_command() {
        let codes = facts(&command).exits.iter().filter_map(|(code, _)| {
            EXIT_CODES
                .iter()
                .copied()
                .find(|(known, _)| u32::from(*known) == *code)
        });
        let help = exit_code_help(codes);
        parser = match command_name(&command).split_once(' ') {
            Some((group, leaf)) => parser.mut_subcommand(group, |sub| {
                sub.mut_subcommand(leaf, |sub| sub.after_help(help))
            }),
            None => parser.mut_subcommand(command_name(&command), |sub| sub.after_help(help)),
        };
    }
    parser
}

/// The end of a `--help`: each code with its meaning.
fn exit_code_help(codes: impl Iterator<Item = (u8, &'static str)>) -> String {
    let mut text = "Exit codes:".to_owned();
    for (code, meaning) in codes {
        let _ = write!(text, "\n  {code:<4} {meaning}");
    }
    text
}

/// The names `taktsim schema` takes, as its error for another name lists them: the
/// documents `taktsim-run` has a schema of, `describe`, then the component types and
/// the sections of `model`, a model schema. `describe` lists them as the allowed values of `<type>`
/// from here too, so the two cannot drift apart.
pub(crate) fn schema_type_names(model: &Json) -> Vec<&str> {
    let mut names = schema_names(model);
    names.splice(
        SCHEMA_NAMES.len()..SCHEMA_NAMES.len(),
        ["view-focus", "describe"],
    );
    names
}

/// Whether a command takes a metric's name, in an argument or an input file, so that
/// its description lists the metrics. Exhaustive, as `facts`.
const fn takes_metrics(command: &Command) -> bool {
    match command {
        Command::Compare(_) | Command::WhatIf(_) => true,
        // It names `describe what-if`, so that its own description stays short.
        Command::StopCosts(_)
        | Command::Sweep(_)
        | Command::Explain(_)
        | Command::Calibrate(_)
        | Command::Describe { .. }
        | Command::Schema { .. }
        | Command::Validate { .. }
        | Command::Run(_)
        | Command::Render { .. }
        | Command::Shapes { .. }
        | Command::View(_)
        | Command::CheckData(_)
        | Command::Trace { .. }
        | Command::Store { .. } => false,
    }
}

/// The arguments of `command`, with what the parser does not hold of them.
fn arguments(
    sub: &clap::Command,
    command: &Command,
    schema_types: &[String],
    topics: &[String],
) -> Vec<ArgumentInfo> {
    sub.get_arguments()
        .filter(|arg| !matches!(arg.get_id().as_str(), "help" | "version"))
        .map(argument_info)
        .map(|mut info| {
            if info.name == "--format" && result_always_json(command) {
                JSON_ONLY_FORMAT_HELP.clone_into(&mut info.help);
            }
            // `schema` and `describe` check their name themselves, so the parser holds
            // no list.
            if info.name == "<type>" && matches!(command, Command::Schema { .. }) {
                info.allowed = schema_types.to_vec();
            }
            if info.name == "<command>" && matches!(command, Command::Describe { .. }) {
                info.allowed = topics.to_vec();
            }
            info
        })
        .collect()
}

/// What `describe <command>` adds to the index.
fn detail(facts: Facts, command: &Command, arguments: Vec<ArgumentInfo>) -> CommandDetail {
    CommandDetail {
        writes: facts.writes.to_owned(),
        long_running: facts.long_running,
        budget: facts.budget.map(AnyJson),
        needs_person: facts.needs_person,
        arguments,
        input_schemas: facts
            .input_schemas
            .iter()
            .map(|(argument, schema_command)| InputSchema {
                argument: (*argument).to_owned(),
                schema_command: (*schema_command).to_owned(),
            })
            .collect(),
        result_schemas: facts
            .results
            .iter()
            .map(|(format, document, schema_command)| ResultSchema {
                format: (*format).to_owned(),
                document: (*document).to_owned(),
                schema_command: schema_command.map(str::to_owned),
            })
            .collect(),
        exit_codes: facts
            .exits
            .iter()
            .map(|(code, types)| CommandExit {
                code: *code,
                error_types: types.iter().map(|t| (*t).to_owned()).collect(),
            })
            .collect(),
        warning_types: warnings(command).iter().map(|t| (*t).to_owned()).collect(),
        progress_types: progress_lines(command)
            .iter()
            .map(|t| (*t).to_owned())
            .collect(),
    }
}

/// The description of this CLI, as far as `topic` asks for it.
pub(crate) fn describe(registry: &Registry<Flow>, topic: &Topic) -> Describe {
    let parser = built_parser();
    let known = every_command();
    let all = *topic == Topic::All;
    let model = model_schema(registry.catalog());
    let schema_types: Vec<String> = schema_type_names(&model)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let subs = leaves(&parser);
    let names: Vec<String> = subs.iter().map(|(name, _)| name.clone()).collect();
    let topics = topic_names(&names);
    let mut metrics = all;
    let commands = subs
        .into_iter()
        .filter(|(name, _)| topic.holds(name))
        .filter_map(|(name, sub)| {
            let command = known.iter().find(|c| command_name(c) == name)?;
            let facts = facts(command);
            let example = facts.example.to_owned();
            metrics |= *topic != Topic::Index && takes_metrics(command);
            Some(CommandInfo {
                name,
                purpose: sub
                    .get_about()
                    .map_or_else(String::new, ToString::to_string),
                example,
                detail: (*topic != Topic::Index).then(|| {
                    let arguments = arguments(sub, command, &schema_types, &topics);
                    detail(facts, command, arguments)
                }),
            })
        })
        .collect();
    Describe {
        describes: topic.word().to_owned(),
        package_version: env!("CARGO_PKG_VERSION").to_owned(),
        exit_codes: EXIT_CODES
            .iter()
            .map(|(code, meaning)| ExitCodeInfo {
                code: u32::from(*code),
                meaning: (*meaning).to_owned(),
            })
            .collect(),
        error_schema: all.then(|| AnyJson(diagnostic_schema())),
        schema: all.then(|| AnyJson(describe_schema())),
        commands,
        metrics: metrics.then(|| metric_kinds(registry)),
    }
}

/// The document as printed; the index is the one committed.
pub(crate) fn describe_text(registry: &Registry<Flow>, topic: &Topic) -> String {
    let document = describe(registry, topic).encode();
    let mut text = match topic {
        Topic::Index | Topic::All => document.to_pretty(),
        // An argument, an error list or a metric's lists on one line: an agent's shell cuts
        // a long text, and this is one a third shorter.
        Topic::Commands(_) => document.to_outline(4),
    };
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use taktsim_model::{Format, decode_str};

    use super::*;

    #[test]
    fn every_command_has_its_facts() {
        let parser = built_parser();
        let known: BTreeSet<String> = every_command()
            .iter()
            .map(|c| command_name(c).to_owned())
            .collect();
        let parsed: BTreeSet<String> = leaves(&parser).into_iter().map(|(n, _)| n).collect();
        assert_eq!(known, parsed);
        assert_eq!(
            describe(&taktsim_components::standard().unwrap(), &Topic::All)
                .commands
                .len(),
            parsed.len()
        );
    }

    #[test]
    fn every_value_name_has_a_type() {
        let parser = built_parser();
        for (name, sub) in leaves(&parser) {
            for arg in sub.get_arguments() {
                if !arg.get_action().takes_values() {
                    continue;
                }
                for value_name in arg.get_value_names().into_iter().flatten() {
                    assert!(
                        value_type(value_name.as_str()).is_some(),
                        "{name} {value_name}: add it to the table"
                    );
                }
            }
        }
        assert_eq!(value_type("NO SUCH NAME"), None);
        for info in describe(&taktsim_components::standard().unwrap(), &Topic::All)
            .commands
            .iter()
            .flat_map(|c| &c.detail.as_ref().unwrap().arguments)
        {
            assert_ne!(info.value_type, "unknown", "{}", info.name);
        }
    }

    #[test]
    fn it_reads_back_as_itself() {
        let registry = taktsim_components::standard().unwrap();
        let one = Topic::of(&["trace".to_owned(), "query".to_owned()]).unwrap();
        for topic in [Topic::Index, one, Topic::All] {
            let text = describe_text(&registry, &topic);
            let read: Describe = decode_str(&text, Format::Json).unwrap();
            assert_eq!(read, describe(&registry, &topic));
        }
    }

    /// `run` is long-running from M8 on, and states its budget (ADR-0025 §9); `view` goes on
    /// until it is ended, so it has none (ADR-0063 §6); nothing needs a person.
    #[test]
    fn what_runs_a_model_is_long_running_and_nothing_needs_a_person() {
        for command in describe(&taktsim_components::standard().unwrap(), &Topic::All).commands {
            let detail = command.detail.unwrap();
            assert_eq!(
                detail.long_running,
                matches!(
                    command.name.as_str(),
                    "run" | "stop-costs" | "sweep" | "calibrate" | "explain" | "view"
                ),
                "{}",
                command.name
            );
            assert_eq!(
                detail.budget.is_some(),
                matches!(
                    command.name.as_str(),
                    "run" | "stop-costs" | "sweep" | "calibrate" | "explain"
                ),
                "{}",
                command.name
            );
            assert!(!detail.needs_person, "{}", command.name);
            assert!(!command.purpose.is_empty(), "{}", command.name);
            assert!(command.example.starts_with("taktsim "), "{}", command.name);
        }
    }
}

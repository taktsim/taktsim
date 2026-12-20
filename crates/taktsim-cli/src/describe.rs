//! The CLI's self-description (ADR-0019 item 1, ADR-0024 §10). It walks the parser
//! for commands, arguments, types, defaults and allowed values; what the parser
//! does not hold comes from one exhaustive `match` on [`Command`], so a new command
//! does not compile until it has its facts.

use clap::CommandFactory;
use taktsim_components::{Flow, Registry};
use taktsim_model::{
    Decode, Decoder, Encode, Fields, Json, Node, Record, Schemas, model_schema, record_schema,
};
use taktsim_run::{
    MetricKind, SCHEMA_NAMES, comparison_schema, diagnostic_schema, diagram_schema, metric_kinds,
    removal_schema, result_schema, schema_names, store_listing_schema, trace_page_schema,
    validation_schema, what_if_schema,
};

use crate::args::{Cli, Command, StoreCommand, TraceCommand};

/// The format of the document.
pub(crate) const DESCRIBE_FORMAT: &str = "taktsim-describe/1";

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
        b"FORMAT" => Some(ValueType {
            word: "enum",
            allowed: "`text` or `json`",
            example: "json",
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
        b"TYPE" => Some(ValueType {
            word: "string",
            allowed: "`all`, `model`, a component type, `result`, `validation`, `error`, `trace-page`, `diagram`, `store-listing`, `removal`, `checks`, `observations`, `comparison`, `what-if` or `describe`",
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

/// What the parser does not hold about a command.
struct Facts {
    writes: &'static str,
    long_running: bool,
    budget: Option<Json>,
    needs_person: bool,
    input_schemas: &'static [(&'static str, &'static str)],
    result_schema: Json,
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
    (
        2,
        &[
            "run.component_failed",
            "run.invariant_violated",
            "run.conservation_violated",
            "run.item_not_received",
            "run.engine",
            "run.failed",
            "run.metrics_differ",
            "run.stalled",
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
        ],
    ),
    (3, &[]),
    (4, &[]),
    (
        7,
        &[
            "io.stdout",
            "model.io",
            "store.format",
            "store.not_a_store",
            "store.read",
            "store.result",
            "store.write",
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
            result_schema: diagram_schema(),
            exits: &[
                (0, &[]),
                (1, &["args.*", "model.*", "set.*"]),
                (7, &["io.stdout", "model.io"]),
                INTERNAL,
            ],
            example: "taktsim render line.yaml --format json",
        },
        Command::Trace {
            command: TraceCommand::Query(_),
        } => Facts {
            writes: "nothing",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[],
            result_schema: trace_page_schema(),
            exits: TRACE_QUERY_EXITS,
            example: "taktsim trace query taktsim-core-0000000000000000000000000000000000000000000000000000000000000000 --filter \"kind == 'item_disposed' and age > 20min\" --format json",
        },
        Command::Store { command } => store_facts(command),
        Command::Compare(_) => compare_facts(),
        Command::WhatIf(_) => what_if_facts(),
        Command::Describe => Facts {
            writes: "nothing",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[],
            result_schema: Json::object([
                (
                    "description",
                    Json::from("This document; its schema is its key `schema`."),
                ),
                ("type", Json::from("object")),
            ]),
            exits: &[(0, &[]), (1, COMMON_ARGS), (7, WRITE_ERROR), INTERNAL],
            example: "taktsim describe",
        },
        Command::Schema { .. } => Facts {
            writes: "nothing",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[],
            result_schema: Json::object([
                ("description", Json::from("A JSON Schema, draft 2020-12.")),
                ("type", Json::from("object")),
            ]),
            exits: &[(0, &[]), (1, COMMON_ARGS), (7, WRITE_ERROR), INTERNAL],
            example: "taktsim schema Machine",
        },
        Command::Validate { .. } => Facts {
            writes: "nothing",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[("<model>", "taktsim schema model")],
            result_schema: validation_schema(),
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
            result_schema: result_schema(),
            exits: RUN_EXITS,
            example: "taktsim run line.yaml --seed 42 --horizon 8h --format json",
        },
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
        result_schema: comparison_schema(),
        exits: COMPARE_EXITS,
        example: "taktsim compare exp-0000000000000000000000000000000000000000000000000000000000000000 measured.csv --checks line.checks.yaml --format json",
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
        result_schema: what_if_schema(),
        exits: WHAT_IF_EXITS,
        example: "taktsim what-if exp-0000000000000000000000000000000000000000000000000000000000000000 exp-1111111111111111111111111111111111111111111111111111111111111111 --metric \"throughput(sink)\" --format json",
    }
}

/// The warning types a command can print; it goes on after each. Exhaustive, so a new
/// command states its own.
/// The help of `--format` on a command whose result is JSON whatever the format
/// (ADR-0047 §5): the flag sets only how errors and warnings are written on stderr.
const JSON_ONLY_FORMAT_HELP: &str = "How to print errors and warnings on stderr: `json` is JSON Lines. The result on stdout is JSON under either value";

/// Whether a command prints its result as JSON whatever `--format` says (ADR-0047 §5):
/// a JSON Schema, `describe`'s own document and a stored document byte for byte.
/// Exhaustive, as `facts`.
pub(crate) const fn result_always_json(command: &Command) -> bool {
    match command {
        Command::Describe
        | Command::Schema { .. }
        | Command::Store {
            command: StoreCommand::Show(_),
        } => true,
        Command::Validate { .. }
        | Command::Run(_)
        | Command::Render { .. }
        | Command::Compare(_)
        | Command::WhatIf(_)
        | Command::Trace { .. }
        | Command::Store {
            command: StoreCommand::List(_) | StoreCommand::Remove(_),
        } => false,
    }
}

const fn warnings(command: &Command) -> &'static [&'static str] {
    match command {
        Command::Compare(_) => &[
            "compare.not_shown_within",
            "compare.measured_varies_more",
            "compare.unequal_totals",
            "compare.beyond_readings",
        ],
        Command::Run(_) => &[
            "run.flag_unused",
            "run.seed_unused",
            "run.no_signal_handler",
        ],
        Command::WhatIf(_) => &[
            "what_if.not_judged",
            "what_if.windows_differ",
            "what_if.floor_not_applied",
        ],
        Command::Store {
            command: StoreCommand::Remove(_),
        } => &["store.tmp_left"],
        Command::Store {
            command: StoreCommand::List(_) | StoreCommand::Show(_),
        }
        | Command::Render { .. }
        | Command::Trace { .. }
        | Command::Describe
        | Command::Schema { .. }
        | Command::Validate { .. } => &[],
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
            result_schema: store_listing_schema(),
            exits: STORE_LIST_EXITS,
            example: "taktsim store list --format json",
        },
        StoreCommand::Show(_) => Facts {
            writes: "nothing",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[],
            result_schema: result_schema(),
            exits: STORE_SHOW_EXITS,
            example: "taktsim store show exp-0000000000000000000000000000000000000000000000000000000000000000 --format json",
        },
        StoreCommand::Remove(_) => Facts {
            writes: "removes runs and experiment documents from the run store",
            long_running: false,
            budget: None,
            needs_person: false,
            input_schemas: &[],
            result_schema: removal_schema(),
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

/// One value of each command, to take the facts of each. A command the parser has
/// and this list does not fails `every_command_has_its_facts`.
pub(crate) fn every_command() -> Vec<Command> {
    let mut commands = vec![
        Command::Describe,
        Command::Schema {
            name: String::new(),
        },
        Command::Validate {
            model: std::path::PathBuf::new(),
            set: Vec::new(),
        },
        Command::Run(crate::args::RunArgs {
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
        }),
        Command::Render {
            model: std::path::PathBuf::new(),
            set: Vec::new(),
        },
    ];
    if let Ok(id) = <taktsim_run::ExperimentId as Decode>::EXAMPLE.parse() {
        commands.push(Command::Compare(crate::args::CompareArgs {
            id,
            observations: std::path::PathBuf::new(),
            checks: std::path::PathBuf::new(),
            store: None,
            details: false,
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
    commands.push(Command::Store {
        command: StoreCommand::List(crate::args::StoreListArgs { store: None }),
    });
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
        Command::Describe => "describe",
        Command::Schema { .. } => "schema",
        Command::Validate { .. } => "validate",
        Command::Run(_) => "run",
        Command::Render { .. } => "render",
        Command::Compare(_) => "compare",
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

/// Every command the parser holds, by its full name, groups left out: a group has
/// no facts and is not a command (ADR-0033 §1).
pub(crate) fn leaves(parser: &clap::Command) -> Vec<(String, &clap::Command)> {
    let mut leaves = Vec::new();
    for sub in parser.get_subcommands() {
        if sub.has_subcommands() {
            for leaf in sub.get_subcommands() {
                leaves.push((format!("{} {}", sub.get_name(), leaf.get_name()), leaf));
            }
        } else {
            leaves.push((sub.get_name().to_owned(), sub));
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

/// One command.
#[derive(Debug, Clone, PartialEq)]
struct CommandInfo {
    name: String,
    purpose: String,
    writes: String,
    long_running: bool,
    budget: Option<AnyJson>,
    needs_person: bool,
    arguments: Vec<ArgumentInfo>,
    input_schemas: Vec<InputSchema>,
    result_schema: AnyJson,
    exit_codes: Vec<CommandExit>,
    warning_types: Vec<String>,
    example: String,
}

impl Encode for CommandInfo {
    fn encode(&self) -> Json {
        Json::object([])
            .with("name", &self.name)
            .with("purpose", &self.purpose)
            .with("writes", &self.writes)
            .with("long_running", &self.long_running)
            .with_optional("budget", self.budget.as_ref())
            .with("needs_person", &self.needs_person)
            .with("arguments", &self.arguments)
            .with("input_schemas", &self.input_schemas)
            .with("result_schema", &self.result_schema)
            .with("exit_codes", &self.exit_codes)
            .with("warning_types", &self.warning_types)
            .with("example", &self.example)
    }
}

impl Record for CommandInfo {
    const EXPECTED: &'static str = "a command";
    const EXAMPLE: &'static str = "{name: run, purpose: Run a model.}";
    const SCHEMA_NAME: Option<&'static str> = Some("Command");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let name = fields.required("name");
        let purpose = fields.required("purpose");
        let writes = fields.required("writes");
        let long_running = fields.required("long_running");
        let budget = fields.optional("budget");
        let needs_person = fields.required("needs_person");
        let arguments = fields.required("arguments");
        let input_schemas = fields.required("input_schemas");
        let result_schema = fields.required("result_schema");
        let exit_codes = fields.required("exit_codes");
        let warning_types = fields.optional::<Vec<String>>("warning_types");
        let example = fields.required("example");
        Some(Self {
            name: name?,
            purpose: purpose?,
            writes: writes?,
            long_running: long_running?,
            budget: budget?,
            needs_person: needs_person?,
            arguments: arguments?,
            input_schemas: input_schemas?,
            result_schema: result_schema?,
            exit_codes: exit_codes?,
            warning_types: warning_types?.unwrap_or_default(),
            example: example?,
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

/// The document `taktsim describe` prints.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Describe {
    package_version: String,
    exit_codes: Vec<ExitCodeInfo>,
    error_schema: AnyJson,
    schema: AnyJson,
    commands: Vec<CommandInfo>,
    /// The kinds of metric a run reports, for a checks file (issue #133).
    metrics: Vec<MetricKind>,
}

impl Encode for Describe {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &DESCRIBE_FORMAT)
            .with("package_version", &self.package_version)
            .with("exit_codes", &self.exit_codes)
            .with("error_schema", &self.error_schema)
            .with("schema", &self.schema)
            .with("commands", &self.commands)
            .with("metrics", &self.metrics)
    }
}

impl Record for Describe {
    const EXPECTED: &'static str = "the description of the CLI";
    const EXAMPLE: &'static str = "{format: taktsim-describe/1}";
    const DESCRIPTION: Option<&'static str> = Some(
        "Every command of the CLI, its inputs, outputs and errors. Generated from its types; do not edit.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<String>("format");
        let package_version = fields.required("package_version");
        let exit_codes = fields.required("exit_codes");
        let error_schema = fields.required("error_schema");
        let schema = fields.required("schema");
        let commands = fields.required("commands");
        let metrics = fields.required("metrics");
        format?;
        Some(Self {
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

/// The names `taktsim schema` takes, as its error for another name lists them: the
/// documents `taktsim-run` has a schema of, `describe`, then the component types of
/// `model`, a model schema. `describe` lists them as the allowed values of `<type>`
/// from here too, so the two cannot drift apart.
pub(crate) fn schema_type_names(model: &Json) -> Vec<&str> {
    let mut names = schema_names(model);
    names.insert(SCHEMA_NAMES.len(), "describe");
    names
}

/// The description of this CLI.
pub(crate) fn describe(registry: &Registry<Flow>) -> Describe {
    let parser = built_parser();
    let known = every_command();
    let model = model_schema(registry.catalog());
    let schema_types: Vec<String> = schema_type_names(&model)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let commands = leaves(&parser)
        .into_iter()
        .filter_map(|(name, sub)| {
            let command = known.iter().find(|c| command_name(c) == name)?;
            let facts = facts(command);
            Some(CommandInfo {
                name,
                purpose: sub
                    .get_about()
                    .map_or_else(String::new, ToString::to_string),
                writes: facts.writes.to_owned(),
                long_running: facts.long_running,
                budget: facts.budget.map(AnyJson),
                needs_person: facts.needs_person,
                arguments: sub
                    .get_arguments()
                    .filter(|arg| !matches!(arg.get_id().as_str(), "help" | "version"))
                    .map(argument_info)
                    .map(|mut info| {
                        if info.name == "--format" && result_always_json(command) {
                            JSON_ONLY_FORMAT_HELP.clone_into(&mut info.help);
                        }
                        // `schema` checks its name itself, so the parser holds no list.
                        if info.name == "<type>" && matches!(command, Command::Schema { .. }) {
                            info.allowed.clone_from(&schema_types);
                        }
                        info
                    })
                    .collect(),
                input_schemas: facts
                    .input_schemas
                    .iter()
                    .map(|(argument, schema_command)| InputSchema {
                        argument: (*argument).to_owned(),
                        schema_command: (*schema_command).to_owned(),
                    })
                    .collect(),
                result_schema: AnyJson(facts.result_schema),
                exit_codes: facts
                    .exits
                    .iter()
                    .map(|(code, types)| CommandExit {
                        code: *code,
                        error_types: types.iter().map(|t| (*t).to_owned()).collect(),
                    })
                    .collect(),
                warning_types: warnings(command).iter().map(|t| (*t).to_owned()).collect(),
                example: facts.example.to_owned(),
            })
        })
        .collect();
    Describe {
        package_version: env!("CARGO_PKG_VERSION").to_owned(),
        exit_codes: EXIT_CODES
            .iter()
            .map(|(code, meaning)| ExitCodeInfo {
                code: u32::from(*code),
                meaning: (*meaning).to_owned(),
            })
            .collect(),
        error_schema: AnyJson(diagnostic_schema()),
        schema: AnyJson(describe_schema()),
        commands,
        metrics: metric_kinds(registry),
    }
}

/// The document as printed and committed.
pub(crate) fn describe_text(registry: &Registry<Flow>) -> String {
    let mut text = describe(registry).encode().to_pretty();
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
            describe(&taktsim_components::standard().unwrap())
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
        for info in describe(&taktsim_components::standard().unwrap())
            .commands
            .iter()
            .flat_map(|c| &c.arguments)
        {
            assert_ne!(info.value_type, "unknown", "{}", info.name);
        }
    }

    #[test]
    fn it_reads_back_as_itself() {
        let text = describe_text(&taktsim_components::standard().unwrap());
        let read: Describe = decode_str(&text, Format::Json).unwrap();
        assert_eq!(read, describe(&taktsim_components::standard().unwrap()));
    }

    /// `run` is long-running from M8 on, and states its budget (ADR-0025 §9); nothing
    /// needs a person.
    #[test]
    fn only_run_is_long_running_and_nothing_needs_a_person() {
        for command in describe(&taktsim_components::standard().unwrap()).commands {
            assert_eq!(
                command.long_running,
                command.name == "run",
                "{}",
                command.name
            );
            assert_eq!(
                command.budget.is_some(),
                command.long_running,
                "{}",
                command.name
            );
            assert!(!command.needs_person, "{}", command.name);
            assert!(!command.purpose.is_empty(), "{}", command.name);
            assert!(command.example.starts_with("taktsim "), "{}", command.name);
        }
    }
}

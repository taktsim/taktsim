//! The command line's arguments: the parser's types, which `describe` walks.

use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use taktsim_model::ModelHash;
use taktsim_run::{RunId, SeedSpec, StoredId};
use taktsim_units::SimDuration;

/// Simulate production systems from models in text files.
#[derive(Debug, Parser)]
#[command(
    name = "taktsim",
    version,
    subcommand_required = true,
    disable_help_subcommand = true,
    help_template = "usage: {usage}\n\n{about}\n\n{all-args}{after-help}\n"
)]
pub(crate) struct Cli {
    /// What to do.
    #[command(subcommand)]
    pub(crate) command: Command,
    /// How to print the result: `text` is for people and may change in any release;
    /// `json` is one document on stdout and JSON Lines on stderr, what scripts read;
    /// `json-summary` is a short part of that document for `run`, `compare` and `what-if`, the
    /// same document for the other commands, and on stderr only what the document does not say.
    #[arg(
        long,
        global = true,
        value_enum,
        default_value = "text",
        value_name = "FORMAT"
    )]
    pub(crate) format: Format,
}

/// The commands.
#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Print the commands and the exit codes, or all about one command, as one JSON document.
    Describe {
        /// The command to describe, such as `run` or `trace query`; `trace` or `store` for
        /// each of its commands, or `all` for every command and metric. Without it, the list.
        #[arg(value_name = "COMMAND")]
        command: Vec<String>,
    },
    /// Print the JSON Schema of a model file, a part of one, or a document that a command reads or prints.
    Schema {
        /// What to print the schema of: `all` or `model`, a section of a model file such as
        /// `orders`, a component type, or a document: `result`, `validation`, `error`,
        /// `trace-page`, `diagram`, `store-listing`, `removal`, `checks`, `observations`,
        /// `layout`, `shapes`, `shapes-check`, `data-quality`, `comparison`, `calibration`,
        /// `certificate`, `what-if`, `sweep`, `explain`, `stop-costs`, `result-summary`,
        /// `comparison-summary`, `what-if-summary`, `view-focus` or `describe`.
        #[arg(value_name = "TYPE")]
        name: String,
    },
    /// Check a model without running it.
    Validate {
        /// The model file, `.yaml`, `.yml` or `.json`.
        #[arg(value_name = "MODEL")]
        model: PathBuf,
        /// A value changed before the model is checked, `<PATH>=<VALUE>`, such as
        /// `components.buffer.capacity=40 parts`: a new version of the model, with its own
        /// hash. Repeat it for more. `format`, `include`, `flow`, `control`, `observe`, and a
        /// component's `id` and `type`, cannot be set: edit the file.
        #[arg(long = "set", value_name = "OVERRIDE")]
        set: Vec<String>,
    },
    /// Run a model and keep the run in the run store.
    Run(RunArgs),
    /// Draw a model's flow as a Mermaid diagram, for a person to check.
    Render {
        /// The model file, `.yaml`, `.yml` or `.json`.
        #[arg(value_name = "MODEL")]
        model: PathBuf,
        /// A value changed before the model is checked, `<PATH>=<VALUE>`, such as
        /// `components.buffer.capacity=40 parts`: a new version of the model, with its own
        /// hash. Repeat it for more. `format`, `include`, `flow`, `control`, `observe`, and a
        /// component's `id` and `type`, cannot be set: edit the file.
        #[arg(long = "set", value_name = "OVERRIDE")]
        set: Vec<String>,
    },
    /// Check the shapes that `view` draws of stations and units, in `line.shapes.yaml` beside `line.yaml`; a trial that any version may change.
    Shapes {
        /// The model file, `.yaml`, `.yml` or `.json`.
        #[arg(value_name = "MODEL")]
        model: PathBuf,
    },
    /// Show a model in the browser, moving, and follow its files while they are edited, until Ctrl+C.
    View(ViewArgs),
    /// Find gaps and impossible values in a plant's data, each with its row.
    CheckData(CheckDataArgs),
    /// Compare a stored run or experiment with measured data, check by check.
    Compare(CompareArgs),
    /// Fit values of a model to measured data, and judge it by data kept back.
    Calibrate(CalibrateArgs),
    /// Say what each recorded stop of a day cost in parts, and how many parts are missing beside them.
    StopCosts(StopCostsArgs),
    /// Run a model with one value at several settings, and say which is best or cannot be told from the best.
    Sweep(SweepArgs),
    /// Say which change brings most in a model that was run: try a small improvement of each part of it and rank them by what each gains.
    Explain(ExplainArgs),
    /// Compare two stored runs or experiments, paired by seed: each value's difference with its interval and verdict, and the share of replications that reach a target.
    WhatIf(WhatIfArgs),
    /// Read a stored run's trace.
    #[command(subcommand_required = true)]
    Trace {
        /// What to do with it.
        #[command(subcommand)]
        command: TraceCommand,
    },
    /// List, show and remove what the run store holds.
    #[command(subcommand_required = true)]
    Store {
        /// What to do with it.
        #[command(subcommand)]
        command: StoreCommand,
    },
}

/// The commands of `store`.
#[derive(Debug, Subcommand)]
pub(crate) enum StoreCommand {
    /// List the experiments, and the runs outside them, with what removing each would free.
    List(StoreListArgs),
    /// Print the stored result of a run or an experiment, byte for byte.
    Show(StoreShowArgs),
    /// Remove runs and experiments, with their runs that no other experiment needs; all or nothing.
    Remove(StoreRemoveArgs),
}

/// The arguments of `store list`.
#[derive(Debug, Args)]
pub(crate) struct StoreListArgs {
    /// The run store; otherwise the nearest `.taktsim/` upward, else one here.
    #[arg(long, value_name = "PATH")]
    pub(crate) store: Option<PathBuf>,
}

/// The arguments of `store show`.
#[derive(Debug, Args)]
pub(crate) struct StoreShowArgs {
    /// The run or the experiment: a `run_id` or an `experiment_id` of a result.
    #[arg(value_name = "ID")]
    pub(crate) id: StoredId,
    /// The run store; otherwise the nearest `.taktsim/` upward, else one here.
    #[arg(long, value_name = "PATH")]
    pub(crate) store: Option<PathBuf>,
}

/// The arguments of `store remove`.
#[derive(Debug, Args)]
pub(crate) struct StoreRemoveArgs {
    /// The runs and experiments: each a `run_id` or an `experiment_id`. A run that a
    /// stored experiment counts or ran in its pilot is refused; remove the experiment.
    #[arg(value_name = "ID", required_unless_present_any = ["loose", "model_hash"])]
    pub(crate) ids: Vec<StoredId>,
    /// Also every run that belongs to no experiment: single runs, and what an experiment
    /// cut short left. A run that does not read stays: remove it by its id. Not while
    /// another command runs into this store: its runs belong to no experiment until it
    /// ends.
    #[arg(long)]
    pub(crate) loose: bool,
    /// Also every experiment and run of the model with this hash, `model_hash` in
    /// `taktsim store list --format json`; with `--loose`, only its runs that belong to no
    /// experiment.
    #[arg(long, value_name = "MODEL_HASH")]
    pub(crate) model_hash: Option<ModelHash>,
    /// Say what would be removed, and remove nothing.
    #[arg(long)]
    pub(crate) dry_run: bool,
    /// The run store; otherwise the nearest `.taktsim/` upward, else one here.
    #[arg(long, value_name = "PATH")]
    pub(crate) store: Option<PathBuf>,
}

/// The commands of `trace`.
#[derive(Debug, Subcommand)]
pub(crate) enum TraceCommand {
    /// Print one page of the records of a stored run's trace that a filter matches, and the cursor of the next page.
    Query(TraceQueryArgs),
}

/// The arguments of `trace query`.
#[derive(Debug, Args)]
pub(crate) struct TraceQueryArgs {
    /// The run, a `runs[].run_id` of its result with `--format json`. For one run of a
    /// list of seeds, `run` with that one `--seed` and `--format json-summary` prints its
    /// id without running again; not for a model with `experiment.precision`, where one
    /// seed starts another experiment.
    #[arg(value_name = "RUN_ID")]
    pub(crate) run_id: RunId,
    /// Which records: a condition over index, kind, time, component, from, seq, item,
    /// age, how, message, state, variant, order, person, station and piece, such as `kind == 'item_disposed' and age > 20min`.
    /// A field a record lacks is unknown: `kind == 'note' or item == 5` holds for every
    /// note, `not (item == 5)` for no record without an item. Without a filter, the page
    /// holds every record.
    #[arg(long, value_name = "FILTER")]
    pub(crate) filter: Option<String>,
    /// The most records on the page, from 1 to 10000.
    #[arg(
        long,
        value_name = "LIMIT",
        default_value = "100",
        value_parser = clap::value_parser!(u32).range(1..=10_000)
    )]
    pub(crate) limit: u32,
    /// The previous page's `next_cursor`, passed back as given, for the next page.
    #[arg(long, value_name = "CURSOR")]
    pub(crate) cursor: Option<String>,
    /// The run store; otherwise the nearest `.taktsim/` upward, else one here.
    #[arg(long, value_name = "PATH")]
    pub(crate) store: Option<PathBuf>,
}

/// The arguments of `view`.
#[derive(Debug, Args)]
#[command(subcommand_negates_reqs = true)]
pub(crate) struct ViewArgs {
    /// What to do with a page that is open already.
    #[command(subcommand)]
    pub(crate) command: Option<ViewCommand>,
    /// The model file, `.yaml`, `.yml` or `.json`; it must be given, or else `--run`. The
    /// files it includes and the file of its orders are followed too.
    #[arg(value_name = "MODEL", required_unless_present = "run")]
    pub(crate) model: Option<PathBuf>,
    /// Show a run of the store as it was, and follow no file: a result's `runs[].run_id`. It
    /// must have been kept with its trace.
    #[arg(long, value_name = "RUN_ID", conflicts_with_all = ["model", "set"])]
    pub(crate) run: Option<RunId>,
    /// The moment at which the page opens, as the time since the start of the run; without
    /// it, the start.
    #[arg(long, value_name = "DURATION")]
    pub(crate) at: Option<SimDuration>,
    /// The run store of `--run`; otherwise the nearest `.taktsim/` upward, else one here.
    #[arg(long, value_name = "PATH", conflicts_with_all = ["model", "set"])]
    pub(crate) store: Option<PathBuf>,
    /// A value changed each time before the model is checked, `<PATH>=<VALUE>`, such as
    /// `components.buffer.capacity=40 parts`; the file stays as it is. Repeat it for more.
    /// `format`, `include`, `flow`, `control`, `observe`, and a component's `id` and `type`,
    /// cannot be set: edit the file.
    #[arg(long = "set", value_name = "OVERRIDE")]
    pub(crate) set: Vec<String>,
    /// The port of this machine that the page is on; without it 8300, or any free one if
    /// that is taken.
    #[arg(long, value_name = "PORT", value_parser = clap::value_parser!(u16).range(1..))]
    pub(crate) port: Option<u16>,
    /// Only say the page's address, and open no browser.
    #[arg(long)]
    pub(crate) no_open: bool,
    /// Also show how well this line fits measured data: a file with what `calibrate` or
    /// `compare` printed with `--format json`. It must be about this line; of a model that was
    /// fitted, that is the file `calibrate --out` wrote.
    #[arg(long, value_name = "FILE")]
    pub(crate) fit: Option<PathBuf>,
    /// Serve no page, but save the run once as one web page in this new file, such as
    /// `line.html`. It opens in any browser, also on a phone and without taktsim, and holds
    /// the whole model with this run.
    #[arg(long, value_name = "FILE", conflicts_with_all = ["port", "no_open"])]
    pub(crate) save: Option<PathBuf>,
}

impl ViewArgs {
    /// Whether nothing is given that only `view` itself takes, so that its command can
    /// stand here. The parser would refuse `--format` before the command too.
    pub(crate) fn is_bare(&self) -> bool {
        let Self {
            command: _,
            model,
            run,
            at,
            store,
            set,
            port,
            no_open,
            fit,
            save,
        } = self;
        let given = at.is_some() || store.is_some() || fit.is_some();
        let shows = model.is_some() || run.is_some() || given;
        !shows && set.is_empty() && port.is_none() && !no_open && save.is_none()
    }
}

/// The commands of `view`.
#[derive(Debug, Subcommand)]
pub(crate) enum ViewCommand {
    /// Point a person to a component at a moment, in the page of a `taktsim view` that is running on this machine.
    Focus(ViewFocusArgs),
}

/// The arguments of `view focus`.
#[derive(Debug, Args)]
pub(crate) struct ViewFocusArgs {
    /// The `id` of a component in the model that is shown.
    #[arg(value_name = "COMPONENT")]
    pub(crate) component: String,
    /// The moment, as the time since the start of the run; the page stops there. Without it,
    /// the page stays at the moment it shows.
    #[arg(long, value_name = "DURATION")]
    pub(crate) at: Option<SimDuration>,
    /// The port that `taktsim view` said, if it is not 8300.
    #[arg(
        long,
        value_name = "PORT",
        default_value_t = crate::view::USUAL_PORT,
        value_parser = clap::value_parser!(u16).range(1..)
    )]
    pub(crate) port: u16,
}

/// The arguments of `check-data`.
#[derive(Debug, Args)]
pub(crate) struct CheckDataArgs {
    /// The model file, `.yaml`, `.yml` or `.json`, which states the periods and the
    /// working time. It is not run.
    #[arg(value_name = "MODEL")]
    pub(crate) model: PathBuf,
    /// The measured data: an observation CSV (`taktsim schema observations`).
    #[arg(value_name = "OBSERVATIONS")]
    pub(crate) observations: PathBuf,
    /// The checks file: which data are which metric, and the periods
    /// (`taktsim schema checks`).
    #[arg(long, value_name = "PATH")]
    pub(crate) checks: PathBuf,
}

/// The arguments of `calibrate`.
#[derive(Debug, Args)]
pub(crate) struct CalibrateArgs {
    /// The model file, `.yaml`, `.yml` or `.json`. It is never changed.
    #[arg(value_name = "MODEL")]
    pub(crate) model: PathBuf,
    /// The measured data: an observation CSV (`taktsim schema observations`).
    #[arg(value_name = "OBSERVATIONS")]
    pub(crate) observations: PathBuf,
    /// The checks file (`taktsim schema checks`); its key `fit` says which values may change,
    /// how far, and how many periods are kept back to judge the result.
    #[arg(long, value_name = "PATH")]
    pub(crate) checks: PathBuf,
    /// The seeds of every model tried: two or more, at best `1..20`. New ones judge the result.
    #[arg(long, value_name = "SEEDS")]
    pub(crate) seed: Vec<SeedSpec>,
    /// The most runs in all. 200 of them are kept to judge the fitted model.
    #[arg(long, value_name = "RUNS")]
    pub(crate) max_runs: Option<NonZeroU32>,
    /// The most seconds of wall-clock time in all.
    #[arg(long, value_name = "SECONDS")]
    pub(crate) max_seconds: Option<NonZeroU64>,
    /// A new file for the fitted model, `.yaml`, `.yml` or `.json`: the model as it is written,
    /// with other numbers. Its certificate goes beside it. Without it the model is only described.
    #[arg(long, value_name = "PATH")]
    pub(crate) out: Option<PathBuf>,
    /// The most replications at once; otherwise as many as there are cores.
    #[arg(long, value_name = "THREADS")]
    pub(crate) threads: Option<NonZeroUsize>,
    /// The memory replications at once may take, in MiB; 2048 otherwise.
    #[arg(long, value_name = "MIB")]
    pub(crate) max_memory_mib: Option<NonZeroU64>,
    /// The run store, which gets the runs that judge the fitted model; otherwise the nearest
    /// `.taktsim/` upward, else one here.
    #[arg(long, value_name = "PATH")]
    pub(crate) store: Option<PathBuf>,
    /// As text, also how the search went, every check before and after, and what each value
    /// rests on. `--format json` holds all of it either way.
    #[arg(long)]
    pub(crate) details: bool,
}

/// The arguments of `compare`.
#[derive(Debug, Args)]
pub(crate) struct CompareArgs {
    /// The run or experiment in the store: a result's `runs[].run_id` or its
    /// `experiment_id`.
    #[arg(value_name = "ID")]
    pub(crate) id: StoredId,
    /// The measured data: an observation CSV (`taktsim schema observations`).
    #[arg(value_name = "OBSERVATIONS")]
    pub(crate) observations: PathBuf,
    /// The checks file: which data are which metric, the periods and the thresholds
    /// (`taktsim schema checks`).
    #[arg(long, value_name = "PATH")]
    pub(crate) checks: PathBuf,
    /// The run store; otherwise the nearest `.taktsim/` upward, else one here.
    #[arg(long, value_name = "PATH")]
    pub(crate) store: Option<PathBuf>,
    /// As text, also the technical lines: each metric's name and unit as in the JSON
    /// document, each gap with its interval, what more data would do, the rows not used
    /// and what the comparison assumes. `--format json` holds all of it either way.
    #[arg(long)]
    pub(crate) details: bool,
}

/// The arguments of `stop-costs`.
#[derive(Debug, Args)]
pub(crate) struct StopCostsArgs {
    /// The model file, `.yaml`, `.yml` or `.json`, fitted to the line, with
    /// `experiment.start` where the data begin.
    #[arg(value_name = "MODEL")]
    pub(crate) model: PathBuf,
    /// The measured data with the count and the stops, of at least ten days before the day
    /// asked about: an observation CSV (`taktsim schema observations`).
    #[arg(value_name = "OBSERVATIONS")]
    pub(crate) observations: PathBuf,
    /// The checks file: which data are the count and the stops, and what a day is
    /// (`taktsim schema checks`).
    #[arg(long, value_name = "PATH")]
    pub(crate) checks: PathBuf,
    /// The day: its date, or a time in it. Without it, the last day with data.
    #[arg(long, value_name = "DAY")]
    pub(crate) day: Option<String>,
    /// The check that counts the parts, such as `throughput(sink)`; needed if several do.
    #[arg(long, value_name = "METRIC")]
    pub(crate) metric: Option<String>,
    /// A kind of stop that the data never list, `<STATION>.<STOP>`, such as `weld.short`: it
    /// stays drawn by chance. Repeat it for more.
    #[arg(long, value_name = "STOP")]
    pub(crate) drawn: Vec<String>,
    /// The seeds, such as `1..20`, which is the default; a model that draws nothing has none.
    /// Repeat it for more.
    #[arg(long, value_name = "SEEDS")]
    pub(crate) seed: Vec<SeedSpec>,
    /// The most stops to try, the longest first; the others are named.
    #[arg(long, value_name = "STOPS", default_value_t = taktsim_run::DEFAULT_STOPS)]
    pub(crate) max_stops: usize,
    /// The most seconds of wall-clock time; then the answer is of the stops that were tried.
    /// A run that has started is finished.
    #[arg(long, value_name = "SECONDS")]
    pub(crate) max_seconds: Option<NonZeroU64>,
    /// Also play the day without these stops together: their numbers in an earlier answer,
    /// such as `3,5`.
    #[arg(long, value_name = "NUMBERS", value_delimiter = ',')]
    pub(crate) without: Vec<u32>,
    #[command(flatten)]
    pub(crate) page: StopCostsPage,
}

/// The page that `stop-costs` can show its answer on.
#[derive(Debug, Args)]
pub(crate) struct StopCostsPage {
    /// Then show the day in the browser with what each stop cost, until Ctrl+C. There stops can
    /// be struck out, as with `--without`.
    #[arg(long)]
    pub(crate) view: bool,
    /// The port of this machine that the page of `--view` is on; without it 8300, or any free
    /// one if that is taken.
    #[arg(long, value_name = "PORT", requires = "view", value_parser = clap::value_parser!(u16).range(1..))]
    pub(crate) port: Option<u16>,
    /// With `--view`, only say the page's address, and open no browser.
    #[arg(long, requires = "view")]
    pub(crate) no_open: bool,
}

/// The arguments of `what-if`.
#[derive(Debug, Args)]
pub(crate) struct WhatIfArgs {
    /// The base run or experiment: a result's `runs[].run_id` or its `experiment_id`.
    /// Every difference is other − base.
    #[arg(value_name = "BASE")]
    pub(crate) base: StoredId,
    /// The other run or experiment; without it, only the targets are reported.
    #[arg(value_name = "OTHER")]
    pub(crate) other: Option<StoredId>,
    /// A value to judge: a metric's name, with labels in brackets for some of its rows,
    /// such as `state_shares(weld)[state=setup]`. Repeat it for more; without it, every
    /// target row in both results.
    #[arg(long, value_name = "METRIC")]
    pub(crate) metric: Vec<String>,
    /// A target: `<METRIC> >= <quantity>` or `<METRIC> <= <quantity>`, such as
    /// `delivered(sink) >= 450 parts`; the share of replications that reach it, with
    /// its interval. Repeat it for more.
    #[arg(long, value_name = "TARGET")]
    pub(crate) target: Vec<String>,
    /// The run store; otherwise the nearest `.taktsim/` upward, else one here.
    #[arg(long, value_name = "PATH")]
    pub(crate) store: Option<PathBuf>,
    /// As text, also the technical lines: the ids and how the runs pair, each value
    /// with its error bar as the JSON document names it, the interval each verdict
    /// reads and what the verdicts assume. `--format json` holds all of it either way.
    #[arg(long)]
    pub(crate) details: bool,
}

/// The arguments of `run`.
#[derive(Debug, Args)]
pub(crate) struct RunArgs {
    /// The model file, `.yaml`, `.yml` or `.json`.
    #[arg(value_name = "MODEL")]
    pub(crate) model: PathBuf,
    /// The seed, over `model.seed`; a model that draws nothing has none. Repeat it, or
    /// give a range such as `1..20`, for an experiment over several seeds; with
    /// `experiment.precision`, one seed is the first of a sequence.
    #[arg(long, value_name = "SEEDS")]
    pub(crate) seed: Vec<SeedSpec>,
    /// Another horizon: a new version of the model, with its own hash.
    #[arg(long, value_name = "DURATION")]
    pub(crate) horizon: Option<SimDuration>,
    /// A value changed before the model is checked, `<PATH>=<VALUE>`, such as
    /// `components.buffer.capacity=40 parts`: a new version of the model, with its own
    /// hash, the same as the file edited the same way. Repeat it for more. `format`,
    /// `include`, `flow`, `control`, `observe`, and a component's `id` and `type`, cannot
    /// be set: edit the file.
    #[arg(long = "set", value_name = "OVERRIDE")]
    pub(crate) set: Vec<String>,
    /// The run store; otherwise the nearest `.taktsim/` upward, else one here.
    #[arg(long, value_name = "PATH")]
    pub(crate) store: Option<PathBuf>,
    /// The most events to process; a run stopped by it is partial and exits 3.
    #[arg(long, value_name = "COUNT")]
    pub(crate) max_events: Option<u64>,
    /// The most replications of an experiment; required with `experiment.precision`
    /// and for more than 1000 seeds.
    #[arg(long, value_name = "RUNS")]
    pub(crate) max_runs: Option<NonZeroU32>,
    /// The most wall-clock seconds of an experiment; required with
    /// `experiment.precision` and for more than 1000 seeds. Only how many replications
    /// count depends on it.
    #[arg(long, value_name = "SECONDS")]
    pub(crate) max_seconds: Option<NonZeroU64>,
    /// The most replications at once; otherwise as many as the cores. Fewer run if
    /// `--max-memory-mib` holds fewer, or if with `--no-traces` their temporary files
    /// would take more than 4 GiB. No byte of a result depends on it.
    #[arg(long, value_name = "THREADS")]
    pub(crate) threads: Option<NonZeroUsize>,
    /// The memory replications at once may take, in MiB; 2048 otherwise. The first
    /// replication that runs goes alone and gives the estimate per replication.
    #[arg(long, value_name = "MIB")]
    pub(crate) max_memory_mib: Option<NonZeroU64>,
    /// Run even if the store has this run, and compare; it is never overwritten. A
    /// stored run without its trace gets it back.
    #[arg(long)]
    pub(crate) no_reuse: bool,
    /// Keep the runs this computes without their trace; the result is the same bytes.
    /// Refused for a warm-up MSER-5 detects. A trace already stored stays.
    #[arg(long)]
    pub(crate) no_traces: bool,
    /// As text, also the technical lines: the seeds, each value with its error bar in
    /// the JSON document's units and names, every note on accuracy, and the progress
    /// lines on stderr. `--format json` holds all of it either way.
    #[arg(long)]
    pub(crate) details: bool,
}

/// The arguments of `sweep`: those of `run`, for every setting, and the value to vary.
#[derive(Debug, Args)]
pub(crate) struct SweepArgs {
    /// The value to vary and its settings: `<PATH>=<VALUE>,<VALUE>,…` or, for whole
    /// numbers, `<PATH>=<FIRST>..<LAST>`, such as `components.pallets.count=2..6`; 2 to 20
    /// settings. The path is one `--set` takes, and each setting is the run that `run`
    /// makes with it.
    #[arg(long, value_name = "SETTINGS")]
    pub(crate) vary: String,
    /// A value to compare: a metric's name, with labels in brackets for some of its rows,
    /// such as `state_shares(weld)[state=setup]`; `taktsim describe what-if` lists the
    /// metrics. Repeat it for more; without it, the parts per hour and the mean lead time of
    /// each Sink.
    #[arg(long, value_name = "METRIC")]
    pub(crate) metric: Vec<String>,
    /// How each setting is run.
    #[command(flatten)]
    pub(crate) run: RunArgs,
}

/// The arguments of `explain`.
#[derive(Debug, Args)]
pub(crate) struct ExplainArgs {
    /// The run or experiment to improve on: a result's `experiment_id`, or `runs[].run_id`.
    /// With several seeds, at best 20, the changes can be told apart.
    #[arg(value_name = "ID")]
    pub(crate) id: StoredId,
    /// The value that is to get better: a metric's name, such as `lead_time(sink)` or
    /// `oee(weld)`; `taktsim describe what-if` lists the metrics. Without it, the parts per
    /// hour of the only Sink.
    #[arg(long, value_name = "METRIC")]
    pub(crate) metric: Option<String>,
    /// The most changes to try, each with every seed of the run; those first where the run
    /// shows the largest share of time.
    #[arg(long, value_name = "CHANGES", default_value_t = taktsim_run::DEFAULT_CHANGES, value_parser = clap::value_parser!(u32).range(1..=1000))]
    pub(crate) max_changes: u32,
    /// The most seconds of wall-clock time for all changes together; then the answer is of
    /// those that were tried. A change of one run that has started is finished.
    #[arg(long, value_name = "SECONDS")]
    pub(crate) max_seconds: Option<NonZeroU64>,
    /// The most replications at once; otherwise as many as there are cores.
    #[arg(long, value_name = "THREADS")]
    pub(crate) threads: Option<NonZeroUsize>,
    /// The memory replications at once may take, in MiB; 2048 otherwise.
    #[arg(long, value_name = "MIB")]
    pub(crate) max_memory_mib: Option<NonZeroU64>,
    /// Keep the runs of the changes without their trace; the answer is the same, but `view`
    /// cannot show them. Refused for a warm-up MSER-5 detects.
    #[arg(long)]
    pub(crate) no_traces: bool,
    #[command(flatten)]
    pub(crate) page: ExplainPage,
    /// The run store; otherwise the nearest `.taktsim/` upward, else one here.
    #[arg(long, value_name = "PATH")]
    pub(crate) store: Option<PathBuf>,
    /// As text, also every change with its values and its run, what was not tried, and what
    /// the answer assumes. `--format json` holds all of it either way.
    #[arg(long)]
    pub(crate) details: bool,
}

/// The page that `explain` can show its answer on.
#[derive(Debug, Args)]
pub(crate) struct ExplainPage {
    /// Then show the run in the browser, the first one of an experiment, with the first changes
    /// marked in the line, until Ctrl+C. It must have been kept with its trace.
    #[arg(long)]
    pub(crate) view: bool,
    /// The port of this machine that the page of `--view` is on; without it 8300, or any free
    /// one if that is taken.
    #[arg(long, value_name = "PORT", requires = "view", value_parser = clap::value_parser!(u16).range(1..))]
    pub(crate) port: Option<u16>,
    /// With `--view`, only say the page's address, and open no browser.
    #[arg(long, requires = "view")]
    pub(crate) no_open: bool,
}

/// How to print.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum Format {
    /// For people. The text may change in any release; scripts read `--format json`.
    Text,
    /// One JSON document on stdout, JSON Lines on stderr.
    Json,
    /// The short part of that document, where the command has one.
    JsonSummary,
}

impl Format {
    /// Whether stdout holds a JSON document and stderr JSON Lines.
    pub(crate) const fn is_json(self) -> bool {
        match self {
            Self::Text => false,
            Self::Json | Self::JsonSummary => true,
        }
    }
}

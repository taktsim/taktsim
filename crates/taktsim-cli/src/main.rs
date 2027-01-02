//! The `taktsim` command line: a thin layer over `taktsim-run` (ADR-0019,
//! ADR-0024). Argument parsing and rendering live here, and no other logic.
//! `describe` lists every command, its inputs, outputs and errors; an agent that
//! knows only this binary's name starts there.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod args;
mod describe;
mod parse_error;
mod render;
mod signal;
mod view;

use std::cell::RefCell;
use std::ffi::OsString;
use std::io::Write;
use std::num::NonZeroU32;
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use clap::FromArgMatches;
use taktsim_components::{Flow, Registry, standard, standard_schema};
use taktsim_model::Json;
use taktsim_run::{
    Budget, Diagnostic, Ended, Failure, ModelSource, RunId, RunRequest, Store, TraceQuery,
    schema_named,
};
use taktsim_units::instant::Date;

use crate::args::{
    CalibrateArgs, CheckDataArgs, Cli, Command, CompareArgs, ExplainArgs, Format, RunArgs,
    StopCostsArgs, StoreCommand, StoreListArgs, StoreRemoveArgs, StoreShowArgs, SweepArgs,
    TraceCommand, TraceQueryArgs, ViewArgs, ViewCommand, WhatIfArgs,
};
use crate::render::{exit_for_failure, exit_for_result};

/// The exit code of an internal bug: Rust's panic code (ADR-0007, ADR-0019).
const INTERNAL: u8 = 101;
/// The exit code of a check that did not pass, its document complete (ADR-0019).
const CHECK_NOT_PASSED: u8 = 5;
/// The exit code of an I/O failure.
const IO_FAILURE: u8 = 7;

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().collect();
    let format = parse_error::format_in(&args);
    install_panic_hook(format);
    #[cfg(feature = "__test-panic")]
    panic_if_asked();
    let code = match parse(&parse_error::attach_hyphen_values(&args)) {
        Ok(cli) => run_command(&cli),
        Err(error) => parse_error::handle(&error, &args, format),
    };
    ExitCode::from(code)
}

/// The arguments as [`Cli`], by the parser whose `--help` lists the exit codes.
fn parse(args: &[OsString]) -> Result<Cli, clap::Error> {
    let mut parser = describe::parser_with_exit_codes();
    let mut matches = parser.try_get_matches_from_mut(args)?;
    Cli::from_arg_matches_mut(&mut matches).map_err(|error| error.format(&mut parser))
}

/// The invariant-violation path: with `--format json`, a panic is one more line of
/// JSON on stderr; the exit code is 101 either way (ADR-0024 §9).
fn install_panic_hook(format: Format) {
    if format.is_json() {
        std::panic::set_hook(Box::new(move |info| {
            let line = Diagnostic::error("internal.panic", info.to_string());
            write_stderr(&render::line(&line, format));
        }));
    }
}

/// With the `__test-panic` feature only: no input reaches a panic, so the test of the
/// hook asks for one.
#[cfg(feature = "__test-panic")]
fn panic_if_asked() {
    assert!(
        std::env::var_os("TAKTSIM_TEST_PANIC").is_none(),
        "a panic asked for by TAKTSIM_TEST_PANIC"
    );
}

/// Writes to stderr. If stderr itself is gone there is nowhere to say so.
pub(crate) fn write_stderr(text: &str) {
    let _ = std::io::stderr().write_all(text.as_bytes());
}

/// Writes to stdout: the exit code of a failure if it cannot be written, after an
/// `io.stdout` line on stderr.
pub(crate) fn print(text: &str, format: Format) -> u8 {
    let mut out = std::io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => 0,
        Err(error) => {
            let line = Diagnostic::error("io.stdout", format!("stdout: {error}"))
                .at("<stdout>")
                .found(error.kind().to_string())
                .allowed("a stdout that can be written");
            write_stderr(&render::line(&line, format));
            IO_FAILURE
        }
    }
}

/// The standard catalog; a catalog rule broken here is a bug, not bad input.
fn registry(format: Format) -> Result<Registry<Flow>, u8> {
    standard().map_err(|error| {
        let line = Diagnostic::error("internal.catalog", error.to_string());
        write_stderr(&render::line(&line, format));
        INTERNAL
    })
}

fn run_command(cli: &Cli) -> u8 {
    match &cli.command {
        Command::Describe { command } => describe(command, cli.format),
        Command::Schema { name } => schema(name, cli.format),
        Command::Validate { model, set } => validate(model, set, cli.format),
        Command::Run(args) => run(args, cli.format),
        Command::Render { model, set } => render(model, set, cli.format),
        Command::Shapes { model } => shapes(model, cli.format),
        Command::View(args) => match (&args.command, &args.model, &args.run) {
            (Some(ViewCommand::Focus(focus)), _, _) if args.is_bare() => {
                view::focus(focus, cli.format)
            }
            (Some(ViewCommand::Focus(_)), _, _) => {
                let line = parse_error::stands_apart("focus", "taktsim view focus weld --at 2h");
                write_stderr(&render::line(&line, cli.format));
                1
            }
            (None, Some(model), _) => view::view(model, args, cli.format),
            (None, None, Some(run)) => view::view_stored(run, args, cli.format),
            // The parser asks for one of the three.
            (None, None, None) => INTERNAL,
        },
        Command::CheckData(args) => check_data(args, cli.format),
        Command::Compare(args) => compare(args, cli.format),
        Command::StopCosts(args) => stop_costs(args, cli.format),
        Command::Sweep(args) => sweep(args, cli.format),
        Command::Calibrate(args) => calibrate(args, cli.format),
        Command::Explain(args) => explain(args, cli.format),
        Command::WhatIf(args) => what_if(args, cli.format),
        Command::Trace {
            command: TraceCommand::Query(args),
        } => trace_query(args, cli.format),
        Command::Store {
            command: StoreCommand::List(args),
        } => store_list(args, cli.format),
        Command::Store {
            command: StoreCommand::Show(args),
        } => store_show(args, cli.format),
        Command::Store {
            command: StoreCommand::Remove(args),
        } => store_remove(args, cli.format),
    }
}

/// Prints the index of the commands, one command, or all of them (ADR-0052 §1).
fn describe(command: &[String], format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => registry,
        Err(code) => return code,
    };
    match describe::Topic::of(command) {
        Ok(topic) => print(&describe::describe_text(&registry, &topic), format),
        Err(line) => {
            write_stderr(&render::line(&line, format));
            1
        }
    }
}

/// Lists what the run store holds (ADR-0033 §6).
fn store_list(args: &StoreListArgs, format: Format) -> u8 {
    let listed =
        open_store(args.store.as_deref()).and_then(|store| taktsim_run::list_store(&store));
    match listed {
        Ok(listing) => {
            // The document and the text both say that there is no store.
            if format == Format::Json {
                warn(&listing.warnings(), format);
            }
            print(
                &match format {
                    Format::Json | Format::JsonSummary => listing.to_text(),
                    Format::Text => taktsim_run::text::store_listing(&listing),
                },
                format,
            )
        }
        Err(failure) => fail(&failure, format),
    }
}

/// Prints a stored result byte for byte, as `run` prints a reused one (ADR-0033 §6).
fn store_show(args: &StoreShowArgs, format: Format) -> u8 {
    let shown = open_store(args.store.as_deref())
        .and_then(|store| taktsim_run::show_stored(&store, &args.id));
    match shown {
        Ok(response) => {
            warn(&response.warnings, format);
            print(&response.text, format)
        }
        Err(failure) => fail(&failure, format),
    }
}

/// Removes runs and experiments from the run store, all or nothing (ADR-0033 §6).
fn store_remove(args: &StoreRemoveArgs, format: Format) -> u8 {
    let request = taktsim_run::RemoveRequest {
        ids: &args.ids,
        loose: args.loose,
        model_hash: args.model_hash,
        dry_run: args.dry_run,
    };
    let removed = open_store(args.store.as_deref())
        .and_then(|store| taktsim_run::remove_selected(&store, &request));
    match removed {
        Ok(response) => {
            warn(&response.warnings, format);
            print(
                &match format {
                    Format::Json | Format::JsonSummary => response.removal.to_text(),
                    Format::Text => taktsim_run::text::removal(&response.removal),
                },
                format,
            )
        }
        Err(failure) => fail(&failure, format),
    }
}

/// Prints the flow of `model` as a Mermaid diagram: the text alone, or the document
/// with `--format json` (ADR-0033 §5).
fn render(model: &Path, set: &[String], format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => registry,
        Err(code) => return code,
    };
    let overrides = match taktsim_run::parse_sets(set) {
        Ok(overrides) => overrides,
        Err(failure) => return fail(&failure, format),
    };
    match taktsim_run::render_with(&registry, ModelSource::Path(model), &overrides) {
        Ok(diagram) => print(
            &match format {
                Format::Json | Format::JsonSummary => diagram.to_text(),
                Format::Text => diagram.text,
            },
            format,
        ),
        Err(failure) => fail(&failure, format),
    }
}

/// Says what is wrong with measured data (ADR-0075): exit 0 when enough of them can be
/// used, 5 when not, with the document on stdout either way.
fn check_data(args: &CheckDataArgs, format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => registry,
        Err(code) => return code,
    };
    let request = taktsim_run::CheckDataRequest {
        model: ModelSource::Path(&args.model),
        observations: taktsim_run::ObservationSource::Path(&args.observations),
        checks: ModelSource::Path(&args.checks),
    };
    let report = match taktsim_run::check_data(&registry, &request) {
        Ok(report) => report,
        Err(failure) => return fail(&failure, format),
    };
    let text = match format {
        Format::Json | Format::JsonSummary => report.to_text(),
        Format::Text => taktsim_run::text::data_quality(&report),
    };
    match print(&text, format) {
        0 if report.passed => 0,
        0 => CHECK_NOT_PASSED,
        code => code,
    }
}

/// Says what each stop of a day cost (ADR-0077): exit 5 when the ordinary days do not let it
/// say anything, 3 when time ran out, with the document on stdout either way.
fn stop_costs(args: &StopCostsArgs, format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => registry,
        Err(code) => return code,
    };
    let request = taktsim_run::StopCostsRequest {
        day: args.day.as_deref(),
        metric: args.metric.as_deref(),
        drawn: &args.drawn,
        seeds: &args.seed,
        max_stops: args.max_stops,
        max_seconds: args.max_seconds.map(|s| Duration::from_secs(s.get())),
        without: &args.without,
        ..taktsim_run::StopCostsRequest::new(
            ModelSource::Path(&args.model),
            taktsim_run::ObservationSource::Path(&args.observations),
            ModelSource::Path(&args.checks),
        )
    };
    // Before anything is played: where the page will be.
    let place = args.page.view.then(|| view::Place::find(args.page.port));
    let place = match place.transpose() {
        Ok(place) => place,
        Err(failure) => return fail(&failure, format),
    };
    let day = match taktsim_run::DayOfStops::play(&registry, &request) {
        Ok(day) => day,
        Err(failure) => return fail(&failure, format),
    };
    let document = day.document();
    // `json-summary` prints the same document, which has them (ADR-0052 §1).
    if format != Format::JsonSummary {
        for warning in &document.warnings {
            write_stderr(&render::line(warning, format));
        }
    }
    let text = match format {
        Format::Json | Format::JsonSummary => document.to_text(),
        Format::Text => taktsim_run::text::stop_costs(document),
    };
    let code = match print(&text, format) {
        0 if !document.complete => exit_for_result(Ended::BudgetExhausted),
        0 if !document.has_an_answer() => CHECK_NOT_PASSED,
        0 => 0,
        code => return code,
    };
    let Some(place) = place else {
        return code;
    };
    let shown = ViewArgs {
        port: args.page.port,
        no_open: args.page.no_open,
        ..plain_view()
    };
    let what = (args.model.as_path(), args.without.as_slice());
    match view::show_day((registry, day), what, place, &shown, format) {
        0 => code,
        other => other,
    }
}

/// Compares a stored run or experiment with measured data (ADR-0036 §11): exit 0 when
/// it passed, 5 when a value differs or was not judged, with the document on stdout
/// either way.
fn compare(args: &CompareArgs, format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => registry,
        Err(code) => return code,
    };
    let store = match open_store(args.store.as_deref()) {
        Ok(store) => store,
        Err(failure) => return fail(&failure, format),
    };
    let request = taktsim_run::CompareRequest {
        id: &args.id,
        observations: taktsim_run::ObservationSource::Path(&args.observations),
        checks: ModelSource::Path(&args.checks),
    };
    let response = match taktsim_run::compare(&registry, &store, &request) {
        Ok(response) => response,
        Err(failure) => return fail(&failure, format),
    };
    // As text, the view says every warning itself (ADR-0049 §5); with `json-summary`,
    // the document does (ADR-0052 §1).
    for warning in &response.warnings {
        let said = match format {
            Format::Text => taktsim_run::text::comparison_says(warning),
            Format::Json => false,
            Format::JsonSummary => taktsim_run::document_says(warning),
        };
        if !said {
            write_stderr(&render::line(warning, format));
        }
    }
    let text = match format {
        Format::Json => response.text.clone(),
        Format::JsonSummary => taktsim_run::ComparisonSummary::of(&response.result).to_text(),
        Format::Text => taktsim_run::text::comparison(
            &response.result,
            taktsim_run::text::Detail::from_flag(args.details),
        ),
    };
    match print(&text, format) {
        0 if response.passed => 0,
        0 => CHECK_NOT_PASSED,
        code => code,
    }
}

/// Compares two stored runs or experiments (ADR-0038): exit 0 whenever the document
/// was made, whatever its verdicts; one warning per value not judged.
fn what_if(args: &WhatIfArgs, format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => registry,
        Err(code) => return code,
    };
    let (metrics, targets) = match taktsim_run::parse_what_if_args(&args.metric, &args.target) {
        Ok(parsed) => parsed,
        Err(failure) => return fail(&failure, format),
    };
    let store = match open_store(args.store.as_deref()) {
        Ok(store) => store,
        Err(failure) => return fail(&failure, format),
    };
    let request = taktsim_run::WhatIfRequest {
        base: &args.base,
        other: args.other.as_ref(),
        metrics: &metrics,
        targets: &targets,
    };
    let response = match taktsim_run::what_if(&registry, &store, &request) {
        Ok(response) => response,
        Err(failure) => return fail(&failure, format),
    };
    // As text, the view says each warning it names itself (ADR-0049 §5).
    for warning in &response.warnings {
        let said = match format {
            Format::Text => taktsim_run::text::what_if_says(warning),
            Format::Json => false,
            Format::JsonSummary => taktsim_run::document_says(warning),
        };
        if !said {
            write_stderr(&render::line(warning, format));
        }
    }
    let text = match format {
        Format::Json => response.text.clone(),
        Format::JsonSummary => taktsim_run::WhatIfSummary::of(&response.result).to_text(),
        Format::Text => taktsim_run::text::what_if(
            &response,
            taktsim_run::text::Detail::from_flag(args.details),
        ),
    };
    print(&text, format)
}

/// Prints one page of a stored run's trace (ADR-0033 §3).
fn trace_query(args: &TraceQueryArgs, format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => registry,
        Err(code) => return code,
    };
    let store = match open_store(args.store.as_deref()) {
        Ok(store) => store,
        Err(failure) => return fail(&failure, format),
    };
    // The parser holds the limit to 1..=10000.
    let limit = NonZeroU32::new(args.limit).unwrap_or(taktsim_run::DEFAULT_PAGE_LIMIT);
    let query = TraceQuery {
        filter: args.filter.as_deref(),
        limit,
        cursor: args.cursor.as_deref(),
    };
    match taktsim_run::query_trace(&registry, &store, &args.run_id, &query) {
        Ok(page) => print(
            &match format {
                Format::Json | Format::JsonSummary => page.to_text(),
                Format::Text => taktsim_run::text::trace_page(&page),
            },
            format,
        ),
        Err(failure) => fail(&failure, format),
    }
}

/// Each of `lines` as a line on stderr.
fn warn(lines: &[Diagnostic], format: Format) {
    for line in lines {
        write_stderr(&render::line(line, format));
    }
}

/// Each error line of `failure`, then its exit code.
fn fail(failure: &Failure, format: Format) -> u8 {
    for line in &failure.diagnostics {
        write_stderr(&render::line(line, format));
    }
    exit_for_failure(failure.class)
}

/// A schema as it is printed: keys sorted, its definitions last, `\n` line ends.
fn schema_text(schema: &Json) -> String {
    let mut text = schema.to_schema_text();
    text.push('\n');
    text
}

/// Prints the schema called `name`; `taktsim-run` picks every one but `describe`,
/// which is this binary's own (ADR-0024 §10).
fn schema(name: &str, format: Format) -> u8 {
    let model = match standard_schema() {
        Ok(model) => model,
        Err(error) => {
            let line = Diagnostic::error("internal.catalog", error.to_string());
            write_stderr(&render::line(&line, format));
            return INTERNAL;
        }
    };
    let schema = match name {
        "describe" => Some(describe::describe_schema()),
        "view-focus" => Some(view::view_focus_schema()),
        _ => schema_named(&model, name),
    };
    if let Some(schema) = schema {
        return print(&schema_text(&schema), format);
    }
    let names = describe::schema_type_names(&model);
    let line = Diagnostic::error("args.unknown_schema", format!("no schema of `{name}`"))
        .at("<type>")
        .found(name)
        .allowed(names.join(", "))
        .example("Machine");
    write_stderr(&render::line(&line, format));
    1
}

fn validate(model: &Path, set: &[String], format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => registry,
        Err(code) => return code,
    };
    let report = match taktsim_run::parse_sets(set) {
        Ok(overrides) => {
            taktsim_run::validate_with(&registry, ModelSource::Path(model), &overrides)
        }
        Err(failure) => taktsim_run::ValidationReport {
            valid: false,
            errors: failure.diagnostics,
            warnings: Vec::new(),
            model_hash: None,
            system_hash: None,
            model: None,
        },
    };
    let text = match format {
        Format::Json | Format::JsonSummary => report.to_text(),
        Format::Text => taktsim_run::text::validation(&report),
    };
    let printed = print(&text, format);
    say_findings(&report.errors, &report.warnings, printed, format);
    // Exit 1 says the report is on stdout; if it is not, that comes first.
    if printed != 0 {
        return printed;
    }
    report.failure_class().map_or(0, exit_for_failure)
}

/// Checks the file of shapes beside a model (ADR-0066 §6).
fn shapes(model: &Path, format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => registry,
        Err(code) => return code,
    };
    let check = taktsim_run::check_shapes(&registry, model);
    let text = match format {
        Format::Json | Format::JsonSummary => check.to_text(),
        Format::Text => taktsim_run::text::shapes_check(&check),
    };
    let printed = print(&text, format);
    say_findings(&check.errors, &check.warnings, printed, format);
    if printed != 0 {
        return printed;
    }
    check.failure_class().map_or(0, exit_for_failure)
}

/// Says the errors and the warnings of a report on stderr. With `json-summary` they are in
/// the report and not said twice, unless it could not be `printed` (ADR-0052 §1).
fn say_findings(errors: &[Diagnostic], warnings: &[Diagnostic], printed: u8, format: Format) {
    if format != Format::JsonSummary || printed != 0 {
        warn(warnings, format);
        warn(errors, format);
    }
}

/// From here on a signal asks for a partial result.
fn cancel_flag(format: Format) -> Option<&'static AtomicBool> {
    match signal::install() {
        Ok(flag) => Some(flag),
        Err(error) => {
            let line = Diagnostic::warning(
                "run.no_signal_handler",
                format!("a signal will stop the process without a result: {error}"),
            );
            write_stderr(&render::line(&line, format));
            None
        }
    }
}

/// What `run` and `sweep` ask of each run, without the changes of `--set`. From here on a
/// signal asks for a partial result.
fn run_request(args: &RunArgs, format: Format) -> RunRequest<'_> {
    RunRequest {
        // As parsed: the library checks and expands them once it knows the model
        // (ADR-0025 §4), so this binary answers as every other client does.
        seeds: &[],
        seed_specs: &args.seed,
        budget: Budget {
            max_runs: args.max_runs,
            max_seconds: args.max_seconds,
        },
        threads: args.threads,
        max_memory_mib: args.max_memory_mib,
        horizon: args.horizon,
        overrides: &[],
        max_events: args.max_events,
        reuse: !args.no_reuse,
        no_traces: args.no_traces,
        cancel: cancel_flag(format),
    }
}

/// Runs a model with one value at several settings and compares them (ADR-0070).
fn sweep(args: &SweepArgs, format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => registry,
        Err(code) => return code,
    };
    let parsed = taktsim_run::Vary::parse(&args.vary).and_then(|vary| {
        let (metrics, _) = taktsim_run::parse_what_if_args::<_, String>(&args.metric, &[])?;
        Ok((vary, metrics))
    });
    let (vary, metrics) = match parsed {
        Ok(parsed) => parsed,
        Err(failure) => return fail(&failure, format),
    };
    let store = match open_store(args.run.store.as_deref()) {
        Ok(store) => store,
        Err(failure) => return fail(&failure, format),
    };
    let request = taktsim_run::SweepRequest {
        vary: &vary,
        sets: &args.run.set,
        metrics: &metrics,
        run: run_request(&args.run, format),
    };
    let early = RefCell::new(Vec::new());
    let say = |line: &Diagnostic| {
        // `json-summary` has no progress lines (ADR-0052 §1).
        if format != Format::JsonSummary || line.type_name != "sweep.setting" {
            write_stderr(&render::line(line, format));
        }
        early.borrow_mut().push(line.clone());
    };
    let source = ModelSource::Path(&args.run.model);
    let response = match taktsim_run::sweep(&registry, source, &request, &store, &say) {
        Ok(response) => response,
        Err(failure) => return fail(&failure, format),
    };
    let early = early.into_inner();
    for warning in response.warnings.iter().filter(|w| !early.contains(w)) {
        let said = match format {
            Format::Text => taktsim_run::text::sweep_says(warning),
            Format::Json | Format::JsonSummary => false,
        };
        if !said {
            write_stderr(&render::line(warning, format));
        }
    }
    let text = match format {
        Format::Json | Format::JsonSummary => response.text.clone(),
        Format::Text => taktsim_run::text::sweep(
            &response,
            taktsim_run::text::Detail::from_flag(args.run.details),
        ),
    };
    match print(&text, format) {
        0 => exit_for_result(response.ended),
        code => code,
    }
}

/// Fits a model to measured data and judges the result (ADR-0073).
fn calibrate(args: &CalibrateArgs, format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => registry,
        Err(code) => return code,
    };
    let store = match open_store(args.store.as_deref()) {
        Ok(store) => store,
        Err(failure) => return fail(&failure, format),
    };
    let request = taktsim_run::CalibrateRequest {
        model: ModelSource::Path(&args.model),
        observations: taktsim_run::ObservationSource::Path(&args.observations),
        checks: ModelSource::Path(&args.checks),
        out: args.out.as_deref(),
        date: today(),
        run: RunRequest {
            seed_specs: &args.seed,
            budget: Budget {
                max_runs: args.max_runs,
                max_seconds: args.max_seconds,
            },
            threads: args.threads,
            max_memory_mib: args.max_memory_mib,
            cancel: cancel_flag(format),
            ..RunRequest::new()
        },
    };
    let say = |line: &Diagnostic| {
        // `json-summary` has no progress lines (ADR-0052 §1).
        if format != Format::JsonSummary || line.type_name != "calibrate.runs" {
            write_stderr(&render::line(line, format));
        }
    };
    let response = match taktsim_run::calibrate(&registry, &request, &store, &say) {
        Ok(response) => response,
        Err(failure) => return fail(&failure, format),
    };
    let text = match format {
        Format::Json | Format::JsonSummary => response.text.clone(),
        Format::Text => taktsim_run::text::calibrate(
            &response,
            taktsim_run::text::Detail::from_flag(args.details),
        ),
    };
    let printed = print(&text, format);
    for warning in &response.warnings {
        // The text says them itself.
        if format != Format::Text {
            write_stderr(&render::line(warning, format));
        }
    }
    // The fit is not lost with its file: the answer is printed, and then why there is no file.
    if let Some(failure) = &response.not_written {
        return fail(failure, format);
    }
    match (printed, exit_for_result(response.ended)) {
        (0, 0) if !response.result.passed() => CHECK_NOT_PASSED,
        (0, code) | (code, _) => code,
    }
}

/// The day it is, in UTC.
fn today() -> Date {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let days = since.map_or(0, |since| since.as_secs() / 86_400);
    Date::from_days_since_epoch(i64::try_from(days).unwrap_or(0))
}

/// Tries small improvements of a model that was run and ranks them (ADR-0071).
fn explain(args: &ExplainArgs, format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => registry,
        Err(code) => return code,
    };
    let metrics = taktsim_run::parse_what_if_args::<_, String>(args.metric.as_slice(), &[]);
    let metrics = match metrics {
        Ok((metrics, _)) => metrics,
        Err(failure) => return fail(&failure, format),
    };
    let store = match open_store(args.store.as_deref()) {
        Ok(store) => store,
        Err(failure) => return fail(&failure, format),
    };
    // Before anything is tried: whether the run can be shown afterwards, and where.
    let shown = match args
        .page
        .view
        .then(|| to_view(args, &store, format))
        .transpose()
    {
        Ok(shown) => shown,
        Err(code) => return code,
    };
    let request = taktsim_run::ExplainRequest {
        base: &args.id,
        metric: metrics.first(),
        max_changes: NonZeroU32::new(args.max_changes),
        run: RunRequest {
            budget: Budget {
                max_runs: None,
                max_seconds: args.max_seconds,
            },
            threads: args.threads,
            max_memory_mib: args.max_memory_mib,
            no_traces: args.no_traces,
            cancel: cancel_flag(format),
            ..RunRequest::new()
        },
    };
    let early = RefCell::new(Vec::new());
    let say = |line: &Diagnostic| {
        // `json-summary` has no progress lines (ADR-0052 §1).
        if format != Format::JsonSummary || line.type_name != "explain.change" {
            write_stderr(&render::line(line, format));
        }
        early.borrow_mut().push(line.clone());
    };
    let response = match taktsim_run::explain(&registry, &request, &store, &say) {
        Ok(response) => response,
        Err(failure) => return fail(&failure, format),
    };
    let early = early.into_inner();
    for warning in response.warnings.iter().filter(|w| !early.contains(w)) {
        if format != Format::Text || !taktsim_run::text::explain_says(warning) {
            write_stderr(&render::line(warning, format));
        }
    }
    let text = match format {
        Format::Json | Format::JsonSummary => response.text.clone(),
        Format::Text => taktsim_run::text::explain(
            &response,
            taktsim_run::text::Detail::from_flag(args.details),
        ),
    };
    let printed = print(&text, format);
    if printed != 0 {
        return printed;
    }
    // A signal has ended it already.
    if response.ended != Ended::Cancelled
        && let Some((run, shown, place)) = shown
    {
        let code = shown.show(place, Some(&response.text), &view_of(args, run), format);
        if code != 0 {
            return code;
        }
    }
    exit_for_result(response.ended)
}

/// The run that `explain --view` shows, the one explained or the first of the experiment, and
/// where its page will be.
fn to_view(
    args: &ExplainArgs,
    store: &Store,
    format: Format,
) -> Result<(RunId, view::Stored, view::Place), u8> {
    let registry = registry(format)?;
    taktsim_run::first_run(store, &args.id)
        .and_then(|run| {
            let shown = view::Stored::open(registry, store, &run)?;
            Ok((run, shown, view::Place::find(args.page.port)?))
        })
        .map_err(|mut failure| {
            for line in &mut failure.diagnostics {
                if line.path.as_deref() == Some("<run-id>") {
                    line.path = Some("<id>".to_owned());
                }
            }
            fail(&failure, format)
        })
}

/// `view --run` with what `explain --view` was given.
fn view_of(args: &ExplainArgs, run: RunId) -> ViewArgs {
    ViewArgs {
        run: Some(run),
        store: args.store.clone(),
        port: args.page.port,
        no_open: args.page.no_open,
        ..plain_view()
    }
}

/// `view` with nothing said.
const fn plain_view() -> ViewArgs {
    ViewArgs {
        command: None,
        model: None,
        run: None,
        at: None,
        store: None,
        set: Vec::new(),
        port: None,
        no_open: false,
        fit: None,
        save: None,
    }
}

/// The store `--store` names, or the nearest one upward from here.
fn open_store(store: Option<&Path>) -> Result<Store, Failure> {
    if let Some(dir) = store {
        return Store::open(dir);
    }
    let here = std::env::current_dir().map_err(|e| {
        Failure::new(
            taktsim_run::FailureClass::Io,
            vec![
                Diagnostic::error("store.read", format!("the current directory: {e}"))
                    .at("--store")
                    .found(e.kind().to_string())
                    .allowed("a readable current directory"),
            ],
        )
    })?;
    Store::discover(&here)
}

fn run(args: &RunArgs, format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => registry,
        Err(code) => return code,
    };
    let store = match open_store(args.store.as_deref()) {
        Ok(store) => store,
        Err(failure) => return fail(&failure, format),
    };
    let overrides = match taktsim_run::parse_sets(&args.set) {
        Ok(overrides) => overrides,
        Err(failure) => return fail(&failure, format),
    };
    let request = RunRequest {
        overrides: &overrides,
        ..run_request(args, format)
    };
    // Said while the run goes on, so that a person can still stop it (ADR-0033 §7).
    let early = RefCell::new(Vec::new());
    let say = |warning: &Diagnostic| {
        write_stderr(&render::line(warning, format));
        early.borrow_mut().push(warning.clone());
    };
    let source = ModelSource::Path(&args.model);
    let certified = taktsim_run::certificate_says(&registry, source, &overrides);
    let response =
        match taktsim_run::run_with_early_warnings(&registry, source, &request, &store, &say) {
            Ok(response) => response,
            Err(failure) => return fail(&failure, format),
        };
    let early = early.into_inner();
    // As text, a warning the view says is not printed again (ADR-0049 §5).
    for warning in response.warnings.iter().filter(|w| !early.contains(w)) {
        let said = match format {
            Format::Text => taktsim_run::text::run_says(warning),
            Format::Json => false,
            Format::JsonSummary => taktsim_run::document_says(warning),
        };
        if !said {
            write_stderr(&render::line(warning, format));
        }
    }
    // As text, the progress lines are technical lines: only with `--details`
    // (ADR-0049 §5). With `--format json`, stderr keeps them all; with `json-summary`,
    // none (ADR-0052 §1).
    let progress = match format {
        Format::Text => args.details,
        Format::Json => true,
        Format::JsonSummary => false,
    };
    if progress {
        write_progress(&response, &store, format);
    }
    if let Some(line) = certified.filter(|line| is_said(line, format, args.details)) {
        write_stderr(&render::line(&line, format));
    }
    let text = match format {
        Format::Json => response.text.clone(),
        Format::JsonSummary => taktsim_run::ResultSummary::of(&response.result).to_text(),
        Format::Text => taktsim_run::text::run(
            &response,
            &registry,
            taktsim_run::text::Detail::from_flag(args.details),
        ),
    };
    match print(&text, format) {
        0 => exit_for_result(response.ended),
        code => code,
    }
}

/// Whether `run` prints what it knows of the model's certificate (ADR-0073 §6): a warning
/// always, its verdict but in the short form, and that there is none only with `--details`,
/// which changes the text alone: an agent sees it by the missing line.
fn is_said(line: &Diagnostic, format: Format, details: bool) -> bool {
    match (line.type_name.as_str(), format) {
        ("run.certificate_stale" | "run.certificate_unreadable", _) => true,
        (_, Format::JsonSummary) | ("run.no_certificate", Format::Json) => false,
        ("run.no_certificate", Format::Text) => details,
        (_, Format::Text | Format::Json) => true,
    }
}

/// The progress lines of a run (ADR-0024 §8, ADR-0025 §5): which store it ran or was
/// reused in, the runs whose trace is not there and those that kept theirs anyway, how
/// many ran at once, and how it ended.
fn write_progress(response: &taktsim_run::RunResponse, store: &Store, format: Format) {
    let mut progress = Diagnostic::progress(
        "run.store",
        taktsim_run::text::run_store(response, &store.root().display().to_string()),
    );
    progress.store = Some(store.root().display().to_string());
    progress.reused = Some(response.reused);
    progress.runs_reused = Some(response.runs_reused);
    progress.runs_kept = Some(response.runs_kept);
    write_stderr(&render::line(&progress, format));
    if response.traces_missing > 0 {
        let missing = Diagnostic::progress(
            "run.traces_missing",
            taktsim_run::traces_missing_text(response.traces_missing, response.result.runs.len()),
        );
        write_stderr(&render::line(&missing, format));
    }
    if response.traces_kept_anyway > 0 {
        let kept = Diagnostic::progress(
            "run.traces_kept",
            format!(
                "{} runs kept their trace despite `--no-traces`: each delivered nothing and ended with units inside, which an experiment reads from the trace",
                response.traces_kept_anyway
            ),
        );
        write_stderr(&render::line(&kept, format));
    }
    if let Some(at_once) = response.progress.and_then(|p| p.at_once) {
        let threads =
            Diagnostic::progress("run.threads", format!("{at_once} replications ran at once"));
        write_stderr(&render::line(&threads, format));
    }
    if response.progress.is_some() || response.ended != Ended::Complete {
        let ended = Diagnostic::progress("run.ended", taktsim_run::text::run_ended(response));
        write_stderr(&render::line(&ended, format));
    }
}

#[cfg(test)]
mod tests {
    use taktsim_model::Encode;

    use super::*;

    /// The line a panic writes: `internal.panic`, which `error` allows.
    #[test]
    fn a_panic_line_is_one_line_of_the_error_format() {
        let line = render::line(
            &Diagnostic::error("internal.panic", "at engine.rs: violated"),
            Format::Json,
        );
        assert_eq!(line.lines().count(), 1);
        assert!(line.contains("\"type\":\"internal.panic\""), "{line}");
        let schema = taktsim_run::diagnostic_schema();
        assert_eq!(schema["properties"]["type"]["type"], Json::from("string"));
        let _ = Diagnostic::error("internal.panic", "x").encode();
    }
}

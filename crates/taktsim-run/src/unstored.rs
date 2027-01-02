//! A run without a store (ADR-0061 §4): its result comes back, and its records go to a
//! trace sink of the caller while it goes on. Nothing is written to disk.

use std::io::{Sink, sink};
use std::sync::atomic::AtomicBool;

use taktsim_components::{Domain, Registry, RunOptions, RunReport};
use taktsim_core::{NoTrace, TraceRecord, TraceSink};
use taktsim_model::{Document, Model};
use taktsim_trace::{TraceHash, TraceWriter};
use taktsim_units::SimTime;

use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::facts::{BridgeError, Places};
use crate::metrics::{Fold, FoldError, Folding, Window, no_fold};
use crate::result::ResultDocument;
use crate::seeds::check_seed;
use crate::waiting::standstill::Watch;
use crate::{
    Finished, checked_ending, from_fold_error, from_run_failure, has_come_to_rest,
    no_draw_claim_false, result_document, warm_up,
};

/// How a run without a store is asked for.
///
/// ```
/// use taktsim_run::UnstoredRequest;
///
/// let request = UnstoredRequest { seed: Some(7), ..UnstoredRequest::default() };
/// assert_eq!(request.max_events, None);
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct UnstoredRequest<'a> {
    /// The seed, at most 2^53 − 1; `None` takes the model's. A model that draws nothing
    /// runs without one, whatever this says.
    pub seed: Option<u64>,
    /// The most events the run processes. A run stopped by it is partial.
    pub max_events: Option<u64>,
    /// Once set, the run stops and is partial. It does not stop a second run made for the
    /// result, which only repeats what the first did and can take as long.
    pub cancel: Option<&'a AtomicBool>,
}

/// Runs `model` once and returns its result, with every record given to `trace` as it is
/// made. The result is the one [`run`](crate::run) gives, but for what only a run that is
/// kept has: `experiment_id`, `run_id` and `trace`.
///
/// `trace` gets one run from its start to its end. A model whose warm-up MSER-5 finds, and
/// one that draws nothing, are then run again for the result alone: the first is folded
/// from the end of its warm-up, the second shows that another seed changes nothing
/// (ADR-0024 §5, ADR-0026 §4). A model that is both is run three times.
///
/// Three more differences: the model is run once even if it asks for a precision target,
/// what `run` warns of beside its result is not said, and a [`Failure`] does not have the
/// records before it (`recent`), which `trace` got.
///
/// # Errors
///
/// A [`Failure`]: `Invalid` if the model has no seed it needs, or the request's is above
/// 2^53 − 1 (`run.seed_out_of_range`); `RunFailed` if the run breaks an invariant, stalls
/// or its claim of drawing nothing is false.
///
/// ```
/// use taktsim_components::FlowMessage;
/// use taktsim_core::{TraceRecord, TraceSink};
/// use taktsim_model::{Format, Loader};
/// use taktsim_run::{UnstoredRequest, run_unstored};
///
/// struct Count(u64);
/// impl TraceSink<FlowMessage> for Count {
///     fn record(&mut self, _: &TraceRecord<'_, FlowMessage>) {
///         self.0 += 1;
///     }
/// }
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 1h}\n\
///      components: [{id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}, {id: sink, type: Sink}]\n\
///      flow: [[source, sink]]\n",
///     Format::Yaml,
/// )?;
/// let mut count = Count(0);
/// let result = run_unstored(&registry, &model, &UnstoredRequest::default(), &mut count)?;
/// assert!(result.complete);
/// assert_eq!(result.runs[0].records, count.0);
/// assert_eq!(result.runs[0].run_id, None);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn run_unstored<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    request: &UnstoredRequest<'_>,
    trace: &mut dyn TraceSink<D::Message>,
) -> Result<ResultDocument, Failure> {
    if let Some(seed) = request.seed {
        check_seed(seed)?;
    }
    let document = model.document();
    let draws = registry.draws_random(document);
    let seed = if draws {
        request.seed.or_else(|| document.model().seed())
    } else {
        None
    };
    let options = match seed {
        Some(seed) => RunOptions::new().seed(seed),
        // One that draws and has no seed is refused as it is prepared.
        None if draws => RunOptions::new(),
        None => RunOptions::new().no_seed(),
    };
    let places = Places::of(registry, document);
    let rule = warm_up::Rule::of(document);
    // A fixed warm-up past the end of the run takes the whole run: only a second fold
    // knows, since the end is not known yet.
    let horizon = SimTime::from_nanos(document.experiment().horizon().as_nanos());
    let window = warm_up::first_window(rule, horizon);
    let mut limited = options;
    if let Some(max_events) = request.max_events {
        limited = limited.max_events(max_events);
    }
    if let Some(cancel) = request.cancel {
        limited = limited.cancel_on(cancel);
    }
    let One {
        report,
        fold,
        records,
        hash,
    } = once(
        registry,
        model,
        (limited, window, &places),
        None,
        trace,
        !draws,
    )?;
    // The same run again, whatever stopped it, folded over another window. It has the same
    // events, but its clock may go on to the horizon where a cancelled one stopped.
    let again = |window| -> Result<Fold, Failure> {
        let options = options.max_events(report.summary.events);
        let again = once(
            registry,
            model,
            (options, window, &places),
            Some(report.summary.now),
            &mut NoTrace,
            false,
        )?;
        again.fold.map_err(from_fold)
    };
    let known = warm_up::first_window(rule, report.summary.now);
    let fold = if known == window {
        fold.map_err(from_fold)?
    } else {
        again(known)?
    };
    let (fold, warm_up) = warm_up::own_warm_up(rule, fold, |start| again(Window::from(start)))?;
    let (stop_reason, complete) = checked_ending(document, &report, &fold)?;
    if complete && !draws {
        let other = registry
            .prepare(model, RunOptions::new().no_seed_check())
            .and_then(|prepared| prepared.run_traced(sink()))
            .map_err(|e| from_run_failure(e, document))?;
        if other.1.trace.map(|trace| trace.hash) != hash {
            return Err(no_draw_claim_false(&"its records differ", &fold));
        }
    }
    result_document(
        registry,
        model,
        &Finished {
            id: None,
            seed,
            stop_reason,
            complete,
            report: &report,
            counted: (report.summary.events, records),
            written: None,
            fold: &fold,
            warm_up: warm_up.as_ref(),
        },
    )
}

/// One run, folded as it went on.
pub(crate) struct One {
    pub(crate) report: RunReport,
    /// Its fold, or why it has none: such as a window that starts after its end.
    pub(crate) fold: Result<Fold, FoldError>,
    pub(crate) records: u64,
    /// The hash of its records, if asked for.
    hash: Option<TraceHash>,
}

/// Runs `model` once with these options, its KPIs over the window up to `end`, or to the
/// run's own end, `trace` listening.
pub(crate) fn once<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    (options, window, places): (RunOptions<'_>, Window, &Places),
    end: Option<SimTime>,
    trace: &mut dyn TraceSink<D::Message>,
    hashed: bool,
) -> Result<One, Failure> {
    let folding = Folding::new(places, window).map_err(|e| from_fold(no_fold(&e)))?;
    let prepared = registry
        .prepare(model, options)
        .map_err(|e| from_run_failure(e, model.document()))?;
    let seed = prepared.header().seed;
    let writer = if hashed {
        let writer = TraceWriter::new(sink(), prepared.header()).map_err(|e| unwritten(&e))?;
        Some(writer)
    } else {
        None
    };
    let mut listening = Listening::<D> {
        folding,
        watch: Watch::of(registry, model.document(), seed),
        document: model.document(),
        trace,
        writer,
        records: 0,
        failed: None,
    };
    let report = prepared
        .run(&mut listening)
        .map_err(|e| from_run_failure(e, model.document()))?;
    let Listening {
        folding,
        watch,
        writer,
        records,
        failed,
        ..
    } = listening;
    if let Some(error) = failed {
        let error = folding.failed(&error, Vec::new());
        return Err(from_fold(error));
    }
    let nothing_happens = has_come_to_rest(&report);
    let standstill = watch.and_then(|w| w.finish(nothing_happens, model.document()));
    if let Some(failure) = standstill {
        return Err(failure);
    }
    let hash = writer
        .map(|mut writer| {
            writer.run_ended(&report.summary);
            writer.finish().map(|(_, summary)| summary.hash)
        })
        .transpose()
        .map_err(|e| unwritten(&e))?;
    let fold = folding.finish(end.unwrap_or(report.summary.now), Vec::new());
    Ok(One {
        report,
        fold,
        records,
        hash,
    })
}

/// Gives each record to the caller's sink, then folds it.
struct Listening<'a, D: Domain> {
    folding: Folding<'a>,
    /// Looks for a standstill, in a model whose units keep equipment.
    watch: Option<Watch<D>>,
    document: &'a Document,
    trace: &'a mut dyn TraceSink<D::Message>,
    writer: Option<TraceWriter<Sink, D::Message>>,
    records: u64,
    /// The first record the fold refused, after which it takes no more: a sink cannot
    /// stop a run.
    failed: Option<BridgeError>,
}

impl<D: Domain> TraceSink<D::Message> for Listening<'_, D> {
    fn record(&mut self, record: &TraceRecord<'_, D::Message>) {
        self.records += 1;
        self.trace.record(record);
        if let Some(writer) = &mut self.writer {
            writer.record(record);
        }
        if let Some(watch) = &mut self.watch {
            watch.push(record, self.document);
        }
        if self.failed.is_none() {
            self.failed = self.folding.push::<D>(record).err();
        }
    }
}

/// A fold's failure, which has no trace to read.
pub(crate) fn from_fold(error: FoldError) -> Failure {
    from_fold_error(error, |error| unwritten(error))
}

/// A trace that goes nowhere could not be written: a bug, or a record too long for its
/// format, as for a stored run.
fn unwritten(error: &dyn std::fmt::Display) -> Failure {
    Failure::one(
        FailureClass::RunFailed,
        Diagnostic::error("run.trace_format", error.to_string()),
    )
}

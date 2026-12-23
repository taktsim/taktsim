//! A stored run played again: its records go to a trace sink of the caller, as those of
//! [`run_unstored`](crate::run_unstored) do. Nothing is run and nothing is written.

use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use taktsim_components::{Domain, Registry};
use taktsim_core::TraceSink;
use taktsim_model::Model;
use taktsim_trace::TraceReader;
use taktsim_units::SimDuration;

use crate::diagnostic::Failure;
use crate::id::RunId;
use crate::query::{all_read, not_kept, read_failure, stored_run};
use crate::result::ResultDocument;
use crate::shell;
use crate::store::{MODEL_FILE, Store, TRACE_FILE, io_failure};

/// A run of the store whose trace can be read: its model, its result and its records.
#[derive(Debug)]
pub struct StoredRun<D: Domain> {
    model: Model,
    result: ResultDocument,
    path: PathBuf,
    trace: TraceReader<BufReader<File>, D::Message>,
}

/// Opens the run `id` of the store, and checks that its model, its result and its trace
/// belong together.
///
/// # Errors
///
/// A [`Failure`]: `Invalid` for an id not in the store (`store.unknown_id`, also for an
/// experiment id) or a run kept without its trace (`trace.not_kept`); `Io` for a stored file
/// that does not read (`store.*`, `trace.format`, `trace.read`); `RunFailed` if the files
/// are not of the same run (`run.stored_run_differs`).
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{ModelSource, Recorder, RecordingRequest, RunRequest, Store, open_stored_run, run};
///
/// let registry = taktsim_components::standard()?;
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-stored-{}", std::process::id()));
/// let store = Store::open(&dir)?;
/// let model = "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 1h}\n\
///              components: [{id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}, {id: sink, type: Sink}]\n\
///              flow: [[source, sink]]\n";
/// let response = run(&registry, ModelSource::Text(model, Format::Yaml), &RunRequest::new(), &store)?;
/// let id = response.result.runs[0].run_id.clone().ok_or("kept")?;
///
/// let stored = open_stored_run(&registry, &store, &id)?;
/// let mut blocks = 0;
/// let request = RecordingRequest { seed: stored.seed(), ..RecordingRequest::default() };
/// let model = stored.model().clone();
/// let mut recorder = Recorder::new(&registry, &model, &request, Box::new(|_| blocks += 1));
/// let result = stored.play(&mut recorder, None);
/// recorder.finish(result.as_ref());
/// assert_eq!(blocks, 1);
/// # std::fs::remove_dir_all(&dir)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn open_stored_run<D: Domain>(
    registry: &Registry<D>,
    store: &Store,
    id: &RunId,
) -> Result<StoredRun<D>, Failure> {
    let result = stored_run(store, id)?;
    let model = crate::stored_model(registry, store, id)?;
    crate::check_filed_under(&result, id, &model)?;
    let seed = seed_of(&result);
    let path = store.run_file(id, TRACE_FILE);
    if !path.is_file() {
        return Err(not_kept(store, id, seed));
    }
    let file = File::open(&path).map_err(|e| io_failure("store.read", &path, &e))?;
    let trace = TraceReader::new(BufReader::new(file))
        .map_err(|e| with_a_way_out(read_failure(&path, &e), store, id, seed))?;
    crate::header_of_the_run(trace.header(), &model, seed, id)?;
    Ok(StoredRun {
        model,
        result,
        path,
        trace,
    })
}

/// A trace of another version stays unreadable, but its model is there to run again.
fn with_a_way_out(mut failure: Failure, store: &Store, id: &RunId, seed: Option<u64>) -> Failure {
    let seed = seed.map_or_else(String::new, |seed| format!(" --seed {seed}"));
    let model = store.run_file(id, MODEL_FILE);
    for line in &mut failure.diagnostics {
        if line.type_name == "trace.format" {
            line.message += "; or run its stored model again, which gives a new run with a later version of taktsim than the one that ran it";
            line.example = Some(format!(
                "taktsim run {}{seed} --store {}",
                shell::word(&model),
                shell::word(store.root())
            ));
        }
    }
    failure
}

fn seed_of(result: &ResultDocument) -> Option<u64> {
    result.runs.first().and_then(|run| run.seed)
}

impl<D: Domain> StoredRun<D> {
    /// The model it ran, as the store keeps it.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_run::StoredRun;
    ///
    /// fn name(run: &StoredRun<Flow>) -> &str {
    ///     run.model().document().model().name()
    /// }
    /// ```
    #[must_use]
    pub const fn model(&self) -> &Model {
        &self.model
    }

    /// The seed it ran with; `None` for a model that draws nothing.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_run::{RecordingRequest, StoredRun};
    ///
    /// fn request(run: &StoredRun<Flow>) -> RecordingRequest<'static> {
    ///     RecordingRequest { seed: run.seed(), ..RecordingRequest::default() }
    /// }
    /// ```
    #[must_use]
    pub fn seed(&self) -> Option<u64> {
        seed_of(&self.result)
    }

    /// How long it lasted; a run that was stopped early is never stored.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_run::StoredRun;
    /// use taktsim_units::SimDuration;
    ///
    /// fn has(run: &StoredRun<Flow>, at: SimDuration) -> bool {
    ///     at <= run.lasted()
    /// }
    /// ```
    #[must_use]
    pub fn lasted(&self) -> SimDuration {
        let run = self.result.runs.first();
        run.map_or(SimDuration::ZERO, |run| run.end_time)
    }

    /// Gives every record to `sink`, and returns the stored result. Setting `cancel` ends it
    /// early, with the result all the same.
    ///
    /// # Errors
    ///
    /// A [`Failure`] of the class `Io` if the trace is damaged further on (`trace.read`); the
    /// records before it were given.
    ///
    /// ```
    /// use taktsim_components::Flow;
    /// use taktsim_run::{Failure, Recorder, StoredRun};
    ///
    /// fn record(run: StoredRun<Flow>, mut recorder: Recorder<'_, Flow>) -> Vec<u8> {
    ///     let result = run.play(&mut recorder, None);
    ///     recorder.finish(result.as_ref())
    /// }
    /// ```
    pub fn play(
        self,
        sink: &mut dyn TraceSink<D::Message>,
        cancel: Option<&AtomicBool>,
    ) -> Result<ResultDocument, Failure> {
        let Self {
            model: _,
            result,
            path,
            mut trace,
        } = self;
        while !cancel.is_some_and(|cancel| cancel.load(Ordering::Relaxed)) {
            let Some(record) = trace.next_record().map_err(|e| read_failure(&path, &e))? else {
                let records = result.runs.first().map_or(0, |run| run.records);
                all_read(&path, trace.next_index(), records)?;
                break;
            };
            sink.record(&record.as_trace());
        }
        Ok(result)
    }
}

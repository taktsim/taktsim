//! Listing, showing and removing what a run store holds (ADR-0033 §6). Nothing is
//! evicted on its own: listing reads, and removing is an explicit write of whole runs
//! and experiment documents, all or nothing for one call.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use taktsim_model::{Encode, Fields, Format, Json, ModelHash, Record, decode_str, record_schema};
use taktsim_units::SimDuration;

use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::id::{ExperimentId, RunId, RunIdInputs, StoredId};
use crate::result::{ResultDocument, Sha256, format_word};
use crate::store::{MODEL_FILE, RESULT_FILE, STORE_FORMAT, Store, TRACE_FILE, io_failure};

/// The format of [`StoreListing`].
pub const STORE_LISTING_FORMAT: &str = "taktsim-store-listing/1";
/// The format of [`Removal`].
pub const REMOVAL_FORMAT: &str = "taktsim-removal/1";
/// Why [`Removal::kept`] holds a run.
const BELONGS: &str = "belongs_to_experiment";

format_word!(ListingFormat, STORE_LISTING_FORMAT);
format_word!(RemovalFormat, REMOVAL_FORMAT);
format_word!(KeptReason, BELONGS);

/// One experiment document in a [`StoreListing`].
///
/// ```
/// use taktsim_model::{Encode, ModelHash};
/// use taktsim_run::ListedExperiment;
///
/// let entry = ListedExperiment {
///     bytes: 1, complete: true, engine_version: "0.1.0".into(),
///     experiment_id: format!("exp-{}", "0".repeat(64)).parse()?,
///     model_hash: ModelHash::of(b"m"), model_name: "line".into(), pilot_runs: 0,
///     runs: 20, runs_missing: 0, stop_reason: "seeds_finished".into(), traces_kept: 20,
/// };
/// assert_eq!(entry.encode()["runs"], taktsim_model::Json::from(20));
/// # Ok::<(), taktsim_run::ParseIdError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedExperiment {
    /// What removing it would free: its document and the runs that belong to it and to
    /// no other experiment.
    pub bytes: u64,
    /// Its document's `complete`.
    pub complete: bool,
    /// The engine version that computed it.
    pub engine_version: String,
    /// Its id.
    pub experiment_id: ExperimentId,
    /// Its model's hash.
    pub model_hash: ModelHash,
    /// `model.name` of its first counted run's stored model; empty if none reads.
    pub model_name: String,
    /// How many runs its MSER-5 pilot ran (ADR-0030); 0 without one.
    pub pilot_runs: u32,
    /// How many runs it counts.
    pub runs: u32,
    /// How many of the runs it counts are not in the store, such as one whose directory
    /// was deleted by hand; the same command runs them again.
    pub runs_missing: u32,
    /// Its document's `stop_reason`.
    pub stop_reason: String,
    /// How many of the runs it counts have their trace in the store.
    pub traces_kept: u32,
}

impl Encode for ListedExperiment {
    fn encode(&self) -> Json {
        Json::object([])
            .with("bytes", &self.bytes)
            .with("complete", &self.complete)
            .with("engine_version", &self.engine_version)
            .with("experiment_id", &self.experiment_id)
            .with("model_hash", &self.model_hash.to_string())
            .with("model_name", &self.model_name)
            .with("pilot_runs", &self.pilot_runs)
            .with("runs", &self.runs)
            .with("runs_missing", &self.runs_missing)
            .with("stop_reason", &self.stop_reason)
            .with("traces_kept", &self.traces_kept)
    }
}

impl Record for ListedExperiment {
    const EXPECTED: &'static str = "an experiment in a store listing";
    const EXAMPLE: &'static str = "{experiment_id: exp-…, runs: 20}";
    const SCHEMA_NAME: Option<&'static str> = Some("ListedExperiment");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let bytes = fields.required("bytes");
        let complete = fields.required("complete");
        let engine_version = fields.required("engine_version");
        let experiment_id = fields.required("experiment_id");
        let model_hash = fields.required::<Sha256<ModelHash>>("model_hash");
        let model_name = fields.required("model_name");
        let pilot_runs = fields.required("pilot_runs");
        let runs = fields.required("runs");
        let runs_missing = fields.optional("runs_missing");
        fields.describe_key(
            "runs_missing",
            "How many of the runs it counts are not in the store, such as one whose directory was deleted by hand.",
        );
        let stop_reason = fields.required("stop_reason");
        let traces_kept = fields.required("traces_kept");
        Some(Self {
            bytes: bytes?,
            complete: complete?,
            engine_version: engine_version?,
            experiment_id: experiment_id?,
            model_hash: model_hash?.0,
            model_name: model_name?,
            pilot_runs: pilot_runs?,
            runs: runs?,
            runs_missing: runs_missing?.unwrap_or_default(),
            stop_reason: stop_reason?,
            traces_kept: traces_kept?,
        })
    }
}

/// One run in a [`StoreListing`] that belongs to no experiment.
///
/// ```
/// use taktsim_model::{Encode, ModelHash};
/// use taktsim_run::ListedRun;
///
/// let entry = ListedRun {
///     bytes: 1, end_time: "8h".parse()?, engine_version: "0.1.0".into(), events: 9,
///     model_hash: ModelHash::of(b"m"), model_name: "line".into(),
///     run_id: format!("taktsim-core-{}", "0".repeat(64)).parse()?, seed: Some(42),
///     stop_reason: "horizon".into(), trace_kept: true,
/// };
/// assert_eq!(entry.encode()["seed"], taktsim_model::Json::from(42));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedRun {
    /// What removing it would free: its directory.
    pub bytes: u64,
    /// The simulation time at its end.
    pub end_time: SimDuration,
    /// The engine version that computed it.
    pub engine_version: String,
    /// Events delivered.
    pub events: u64,
    /// Its model's hash.
    pub model_hash: ModelHash,
    /// `model.name` of its stored model.
    pub model_name: String,
    /// Its id.
    pub run_id: RunId,
    /// Its seed; absent if it has none.
    pub seed: Option<u64>,
    /// Why it stopped.
    pub stop_reason: String,
    /// Whether its trace is in the store (ADR-0033 §7).
    pub trace_kept: bool,
}

impl Encode for ListedRun {
    fn encode(&self) -> Json {
        Json::object([])
            .with("bytes", &self.bytes)
            .with("end_time", &self.end_time)
            .with("engine_version", &self.engine_version)
            .with("events", &self.events)
            .with("model_hash", &self.model_hash.to_string())
            .with("model_name", &self.model_name)
            .with("run_id", &self.run_id)
            .with_optional("seed", self.seed.as_ref())
            .with("stop_reason", &self.stop_reason)
            .with("trace_kept", &self.trace_kept)
    }
}

impl Record for ListedRun {
    const EXPECTED: &'static str = "a run in a store listing";
    const EXAMPLE: &'static str = "{run_id: taktsim-core-…, seed: 42}";
    const SCHEMA_NAME: Option<&'static str> = Some("ListedRun");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let bytes = fields.required("bytes");
        let end_time = fields.required("end_time");
        let engine_version = fields.required("engine_version");
        let events = fields.required("events");
        let model_hash = fields.required::<Sha256<ModelHash>>("model_hash");
        let model_name = fields.required("model_name");
        let run_id = fields.required("run_id");
        let seed = fields.optional("seed");
        let stop_reason = fields.required("stop_reason");
        let trace_kept = fields.required("trace_kept");
        Some(Self {
            bytes: bytes?,
            end_time: end_time?,
            engine_version: engine_version?,
            events: events?,
            model_hash: model_hash?.0,
            model_name: model_name?,
            run_id: run_id?,
            seed: seed?,
            stop_reason: stop_reason?,
            trace_kept: trace_kept?,
        })
    }
}

/// What interrupted runs and removals left below `tmp/` (ADR-0025 §9).
///
/// ```
/// use taktsim_model::Encode;
///
/// let tmp = taktsim_run::TmpUse { bytes: 0, entries: 0 };
/// assert_eq!(tmp.encode()["entries"], taktsim_model::Json::from(0));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TmpUse {
    /// The size of its files.
    pub bytes: u64,
    /// Its entries.
    pub entries: u64,
}

impl Encode for TmpUse {
    fn encode(&self) -> Json {
        Json::object([])
            .with("bytes", &self.bytes)
            .with("entries", &self.entries)
    }
}

impl Record for TmpUse {
    const EXPECTED: &'static str = "what `tmp/` holds";
    const EXAMPLE: &'static str = "{bytes: 0, entries: 0}";
    const SCHEMA_NAME: Option<&'static str> = Some("TmpUse");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let bytes = fields.required("bytes");
        let entries = fields.required("entries");
        Some(Self {
            bytes: bytes?,
            entries: entries?,
        })
    }
}

/// An entry of the store whose files do not read; the listing goes on without it.
///
/// ```
/// use taktsim_model::Encode;
///
/// let entry = taktsim_run::Unreadable { path: "runs/x".into(), reason: "not a run id".into() };
/// assert_eq!(entry.encode()["path"], "runs/x");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    /// Where it is, below the store, with `/`.
    pub path: String,
    /// What is wrong with it.
    pub reason: String,
}

impl Encode for Unreadable {
    fn encode(&self) -> Json {
        Json::object([])
            .with("path", &self.path)
            .with("reason", &self.reason)
    }
}

impl Record for Unreadable {
    const EXPECTED: &'static str = "an unreadable store entry";
    const EXAMPLE: &'static str = "{path: runs/x, reason: not a run id}";
    const SCHEMA_NAME: Option<&'static str> = Some("Unreadable");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let path = fields.required("path");
        let reason = fields.required("reason");
        Some(Self {
            path: path?,
            reason: reason?,
        })
    }
}

/// What a run store holds, `taktsim-store-listing/1` (ADR-0033 §6). No time of any
/// kind, so two copies of one store list the same but for `store`, where each is.
///
/// ```
/// let listing = taktsim_run::StoreListing::default();
/// assert!(listing.to_text().contains("\"format\": \"taktsim-store-listing/1\""));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreListing {
    /// Whether there is a store at `store`: without one, everything else is empty.
    pub exists: bool,
    /// Every experiment document, in order.
    pub experiments: Vec<ListedExperiment>,
    /// Every run that belongs to no experiment, in order.
    pub runs: Vec<ListedRun>,
    /// Where the store is, an absolute path.
    pub store: String,
    /// The store's layout.
    pub store_format: u64,
    /// What `tmp/` holds.
    pub tmp: TmpUse,
    /// The entries whose files do not read, by path.
    pub unreadable: Vec<Unreadable>,
}

impl Default for StoreListing {
    fn default() -> Self {
        Self {
            exists: false,
            experiments: Vec::new(),
            runs: Vec::new(),
            store: String::new(),
            store_format: STORE_FORMAT,
            tmp: TmpUse::default(),
            unreadable: Vec::new(),
        }
    }
}

/// `store.none_here`: there is no run store at `store`, so nothing is in it: a mistyped
/// `--store`, or another directory than the runs were made in (issue #181, finding 26).
fn none_here(store: &str) -> Diagnostic {
    let mut line = Diagnostic::warning("store.none_here", format!("no run store at {store}"))
        .at("--store")
        .found(store)
        .allowed("the directory of a run store; without `--store`, the nearest `.taktsim/` upward");
    line.store = Some(store.to_owned());
    line
}

impl StoreListing {
    /// What a caller should know of it: `store.none_here` if there is no store.
    ///
    /// ```
    /// use taktsim_run::StoreListing;
    ///
    /// let nowhere = StoreListing { store: "/no/such/store".into(), ..StoreListing::default() };
    /// assert_eq!(nowhere.warnings()[0].type_name, "store.none_here");
    /// assert!(StoreListing { exists: true, ..nowhere }.warnings().is_empty());
    /// ```
    #[must_use]
    pub fn warnings(&self) -> Vec<Diagnostic> {
        if self.exists {
            Vec::new()
        } else {
            vec![none_here(&self.store)]
        }
    }

    /// The listing as printed: keys sorted, one line per key.
    ///
    /// ```
    /// assert!(taktsim_run::StoreListing::default().to_text().ends_with("}\n"));
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }
}

impl Encode for StoreListing {
    fn encode(&self) -> Json {
        Json::object([])
            .with("exists", &self.exists)
            .with("experiments", &self.experiments)
            .with("format", &STORE_LISTING_FORMAT)
            .with("runs", &self.runs)
            .with("store", &self.store)
            .with("store_format", &self.store_format)
            .with("tmp", &self.tmp)
            .with("unreadable", &self.unreadable)
    }
}

impl Record for StoreListing {
    const EXPECTED: &'static str = "a store listing";
    const EXAMPLE: &'static str = "{format: taktsim-store-listing/1}";
    const DESCRIPTION: Option<&'static str> = Some(
        "What `taktsim store list` prints: every experiment document, and every run that belongs to no experiment, ordered by model name, model hash, seed (runs) and id. `bytes` is what removing an entry frees. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let exists = fields.optional("exists");
        let experiments = fields.required("experiments");
        let format = fields.required::<ListingFormat>("format");
        let runs = fields.required("runs");
        let store = fields.optional("store");
        fields.describe_key(
            "exists",
            "Whether there is a run store at `store`: without one, everything else is empty.",
        );
        fields.describe_key("store", "Where the store is, an absolute path.");
        let store_format = fields.required("store_format");
        let tmp = fields.required("tmp");
        let unreadable = fields.required("unreadable");
        format?;
        Some(Self {
            exists: exists?.unwrap_or(true),
            experiments: experiments?,
            runs: runs?,
            store: store?.unwrap_or_default(),
            store_format: store_format?,
            tmp: tmp?,
            unreadable: unreadable?,
        })
    }
}

/// The JSON Schema of a [`StoreListing`].
///
/// ```
/// let schema = taktsim_run::store_listing_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-store-listing/1");
/// ```
#[must_use]
pub fn store_listing_schema() -> Json {
    record_schema::<StoreListing>().with("title", &STORE_LISTING_FORMAT)
}

/// What a removal removed, by id.
///
/// ```
/// use taktsim_model::Encode;
///
/// let removed = taktsim_run::Removed { experiments: vec![], runs: vec![] };
/// assert_eq!(removed.encode()["runs"], taktsim_model::Json::Array(vec![]));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Removed {
    /// The experiment documents, in id order.
    pub experiments: Vec<ExperimentId>,
    /// The runs, in id order.
    pub runs: Vec<RunId>,
}

impl Encode for Removed {
    fn encode(&self) -> Json {
        Json::object([])
            .with("experiments", &self.experiments)
            .with("runs", &self.runs)
    }
}

impl Record for Removed {
    const EXPECTED: &'static str = "what a removal removed";
    const EXAMPLE: &'static str = "{experiments: [], runs: []}";
    const SCHEMA_NAME: Option<&'static str> = Some("Removed");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let experiments = fields.required("experiments");
        let runs = fields.required("runs");
        Some(Self {
            experiments: experiments?,
            runs: runs?,
        })
    }
}

/// A run of a removed experiment that stayed, because another stored experiment
/// counts it or ran it in its pilot.
///
/// ```
/// use taktsim_model::Encode;
///
/// let kept = taktsim_run::KeptRun {
///     run_id: format!("taktsim-core-{}", "0".repeat(64)).parse()?,
///     experiments: vec![format!("exp-{}", "1".repeat(64)).parse()?],
/// };
/// assert_eq!(kept.encode()["reason"], "belongs_to_experiment");
/// # Ok::<(), taktsim_run::ParseIdError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptRun {
    /// The run.
    pub run_id: RunId,
    /// The stored experiments it belongs to, in id order.
    pub experiments: Vec<ExperimentId>,
}

impl Encode for KeptRun {
    fn encode(&self) -> Json {
        Json::object([])
            .with("experiments", &self.experiments)
            .with("reason", &BELONGS)
            .with("run_id", &self.run_id)
    }
}

impl Record for KeptRun {
    const EXPECTED: &'static str = "a run a removal kept";
    const EXAMPLE: &'static str = "{run_id: taktsim-core-…, reason: belongs_to_experiment}";
    const SCHEMA_NAME: Option<&'static str> = Some("KeptRun");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let experiments = fields.required("experiments");
        let reason = fields.required::<KeptReason>("reason");
        let run_id = fields.required("run_id");
        reason?;
        Some(Self {
            run_id: run_id?,
            experiments: experiments?,
        })
    }
}

/// What `store remove` did, or with a dry run would do, `taktsim-removal/1` (ADR-0033
/// §6).
///
/// ```
/// let removal = taktsim_run::Removal::default();
/// assert!(removal.to_text().contains("\"format\": \"taktsim-removal/1\""));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Removal {
    /// What it removed.
    pub removed: Removed,
    /// The runs of removed experiments that stayed, in id order.
    pub kept: Vec<KeptRun>,
    /// The size of the files it removed.
    pub bytes: u64,
    /// Whether it only said what it would remove, and removed nothing.
    pub dry_run: bool,
    /// Where the store is, an absolute path.
    pub store: String,
}

impl Removal {
    /// The document as printed: keys sorted, one line per key.
    ///
    /// ```
    /// assert!(taktsim_run::Removal::default().to_text().ends_with("}\n"));
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }
}

impl Encode for Removal {
    fn encode(&self) -> Json {
        Json::object([])
            .with("bytes", &self.bytes)
            .with("dry_run", &self.dry_run)
            .with("format", &REMOVAL_FORMAT)
            .with("kept", &self.kept)
            .with("removed", &self.removed)
            .with("store", &self.store)
    }
}

impl Record for Removal {
    const EXPECTED: &'static str = "a removal";
    const EXAMPLE: &'static str = "{format: taktsim-removal/1}";
    const DESCRIPTION: Option<&'static str> = Some(
        "What `taktsim store remove` prints: the experiment documents and runs it removed, the runs of removed experiments that another stored experiment keeps, and the bytes freed; with `dry_run: true`, what it would remove, with nothing removed. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let bytes = fields.required("bytes");
        let dry_run = fields.optional("dry_run");
        let format = fields.required::<RemovalFormat>("format");
        let kept = fields.required("kept");
        let removed = fields.required("removed");
        let store = fields.optional("store");
        fields.describe_key(
            "dry_run",
            "Whether it only says what it would remove, and removed nothing.",
        );
        fields.describe_key("store", "Where the store is, an absolute path.");
        format?;
        Some(Self {
            removed: removed?,
            kept: kept?,
            bytes: bytes?,
            dry_run: dry_run?.unwrap_or_default(),
            store: store?.unwrap_or_default(),
        })
    }
}

/// The JSON Schema of a [`Removal`].
///
/// ```
/// let schema = taktsim_run::removal_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-removal/1");
/// ```
#[must_use]
pub fn removal_schema() -> Json {
    record_schema::<Removal>().with("title", &REMOVAL_FORMAT)
}

/// Which entries of a store [`remove_selected`] removes: each it names, and each it
/// selects.
///
/// ```
/// use taktsim_run::RemoveRequest;
///
/// let left_over = RemoveRequest { loose: true, dry_run: true, ..RemoveRequest::default() };
/// assert!(left_over.ids.is_empty());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RemoveRequest<'a> {
    /// Runs and experiments by id.
    pub ids: &'a [StoredId],
    /// Every run that belongs to no experiment, as [`list_store`] lists them: single
    /// runs, and what an experiment cut short left. With `model_hash`, only those of
    /// that model.
    pub loose: bool,
    /// Every experiment and every run of the model with this hash; with `loose`, only its
    /// runs that belong to no experiment.
    pub model_hash: Option<ModelHash>,
    /// Only say what would be removed.
    pub dry_run: bool,
}

/// What [`show_stored`] returns: the stored document, and what the caller should know.
#[derive(Debug, Clone, PartialEq)]
pub struct ShowResponse {
    /// The stored `result.json`, byte for byte.
    pub text: String,
    /// `store.traces_missing`, if it names traces that are not in the store.
    pub warnings: Vec<Diagnostic>,
}

/// What [`remove_from_store`] and [`remove_selected`] return: the document, and what the
/// caller should know, such as files that stayed below `tmp/`.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoveResponse {
    /// The document.
    pub removal: Removal,
    /// Warnings.
    pub warnings: Vec<Diagnostic>,
}

/// The head of a stored model: only its name is read.
struct ModelHead {
    name: String,
}

impl Record for ModelHead {
    const EXPECTED: &'static str = "a model section";
    const EXAMPLE: &'static str = "{name: line}";
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        Some(Self {
            name: fields.required("name")?,
        })
    }
}

/// A stored model, of which only `model.name` is read.
struct StoredModelHead {
    model: ModelHead,
}

impl Record for StoredModelHead {
    const EXPECTED: &'static str = "a stored model";
    const EXAMPLE: &'static str = "{model: {name: line}}";
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        Some(Self {
            model: fields.required("model")?,
        })
    }
}

/// An experiment document as the store holds it: the runs it counts, the runs its
/// pilot ran, and the document, if it reads.
struct ExperimentEntry {
    document: Option<ResultDocument>,
    counted: Vec<RunId>,
    pilot: Vec<RunId>,
}

impl ExperimentEntry {
    /// The runs that belong to it (ADR-0033 §6): those it counts and those of its pilot.
    fn members(&self) -> impl Iterator<Item = &RunId> {
        self.counted.iter().chain(&self.pilot)
    }
}

/// The ids of the pilot runs of `document`: its provenance and the formats of its runs'
/// traces, with each pilot seed (ADR-0024 §6, ADR-0030).
fn pilot_runs(document: &ResultDocument) -> Vec<RunId> {
    let Some(seeds) = document
        .warm_up
        .as_ref()
        .and_then(|w| w.mser5.as_ref())
        .and_then(|m| m.pilot_seeds.as_ref())
    else {
        return Vec::new();
    };
    let Some(trace) = document.runs.iter().find_map(|run| run.trace.as_ref()) else {
        return Vec::new();
    };
    let provenance = &document.provenance;
    seeds
        .iter()
        .filter_map(|seed| {
            RunId::of(&RunIdInputs {
                engine: &provenance.engine,
                engine_version: &provenance.engine_version,
                record_format: &trace.record_format,
                package: &provenance.package,
                package_version: &provenance.package_version,
                message_format: &trace.message_format,
                model_hash: provenance.model_hash,
                seed: Some(*seed),
            })
            .ok()
        })
        .collect()
}

/// The names in `dir`, sorted; none if it does not exist.
fn names(dir: &Path) -> Result<Vec<String>, Failure> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_failure("store.read", dir, &e)),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| io_failure("store.read", dir, &e))?;
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

/// The size of the files at `path`, a file or a directory.
fn size_of(path: &Path) -> io::Result<u64> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() {
        return Ok(meta.len());
    }
    let mut total = 0_u64;
    for entry in fs::read_dir(path)? {
        total = total.saturating_add(size_of(&entry?.path())?);
    }
    Ok(total)
}

/// The text of a failure, for an `unreadable` entry.
fn reason(failure: &Failure) -> String {
    failure
        .diagnostics
        .first()
        .map_or_else(String::new, |line| {
            line.found.clone().unwrap_or_else(|| line.message.clone())
        })
}

/// Every experiment document in `store`, by id; those whose files do not read are
/// in `unreadable` too, naming no runs.
fn experiments(
    store: &Store,
    unreadable: &mut Vec<Unreadable>,
) -> Result<BTreeMap<ExperimentId, ExperimentEntry>, Failure> {
    let mut found = BTreeMap::new();
    for name in names(&store.root().join("experiments"))? {
        let path = format!("experiments/{name}");
        let Ok(id) = name.parse::<ExperimentId>() else {
            unreadable.push(Unreadable {
                path,
                reason: "not an experiment id".to_owned(),
            });
            continue;
        };
        let document = match store.read_experiment(&id) {
            Ok(Some(stored)) => Some(stored.document),
            Ok(None) => {
                unreadable.push(Unreadable {
                    path,
                    reason: format!("no {RESULT_FILE}"),
                });
                None
            }
            Err(failure) => {
                unreadable.push(Unreadable {
                    path,
                    reason: reason(&failure),
                });
                None
            }
        };
        let (counted, pilot) = document.as_ref().map_or_else(
            || (Vec::new(), Vec::new()),
            |document| {
                let counted = document
                    .runs
                    .iter()
                    .filter_map(|run| run.run_id.clone())
                    .collect();
                (counted, pilot_runs(document))
            },
        );
        found.insert(
            id,
            ExperimentEntry {
                document,
                counted,
                pilot,
            },
        );
    }
    Ok(found)
}

/// Which stored experiments each run belongs to.
fn owners(
    experiments: &BTreeMap<ExperimentId, ExperimentEntry>,
) -> BTreeMap<&RunId, BTreeSet<&ExperimentId>> {
    let mut owners: BTreeMap<&RunId, BTreeSet<&ExperimentId>> = BTreeMap::new();
    for (id, entry) in experiments {
        for run in entry.members() {
            owners.entry(run).or_default().insert(id);
        }
    }
    owners
}

/// A run directory's listing, or why it does not read.
fn list_run(store: &Store, id: &RunId) -> Result<ListedRun, String> {
    let bytes = size_of(&store.run_dir(id)).map_err(|e| e.to_string())?;
    let result = match store.read_result(id) {
        Ok(Some(stored)) => stored.document,
        Ok(None) => return Err(format!("no {RESULT_FILE}")),
        Err(failure) => return Err(reason(&failure)),
    };
    let model_name = model_name(store, id)?;
    let [run] = result.runs.as_slice() else {
        return Err(format!("its {RESULT_FILE} does not state one run"));
    };
    Ok(ListedRun {
        bytes,
        end_time: run.end_time,
        engine_version: result.provenance.engine_version.clone(),
        events: run.events,
        model_hash: result.provenance.model_hash,
        model_name,
        run_id: id.clone(),
        seed: run.seed,
        stop_reason: run.stop_reason.clone(),
        trace_kept: store.run_file(id, TRACE_FILE).is_file(),
    })
}

/// `model.name` of the stored model of the run `id`.
fn model_name(store: &Store, id: &RunId) -> Result<String, String> {
    let path = store.run_file(id, MODEL_FILE);
    let text = fs::read_to_string(&path).map_err(|e| format!("{MODEL_FILE}: {e}"))?;
    decode_str::<StoredModelHead>(&text, Format::Json)
        .map(|head| head.model.name)
        .map_err(|errors| format!("{MODEL_FILE}: {}", errors.first()))
}

/// The size of a run's directory, 0 if it is not in the store.
fn run_bytes(store: &Store, id: &RunId) -> u64 {
    size_of(&store.run_dir(id)).unwrap_or(0)
}

/// What `store` holds (ADR-0033 §6). A store that does not exist lists as empty, and
/// is not made. Reads only.
///
/// # Errors
///
/// A [`Failure`] of class `Io`: `store.read` if a directory of the store does not
/// read. An entry whose files do not read is listed under `unreadable` instead.
///
/// ```
/// use taktsim_run::{Store, list_store};
///
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-list-{}", std::process::id()));
/// let listing = list_store(&Store::open(&dir)?)?;
/// assert!(listing.runs.is_empty() && listing.experiments.is_empty());
/// assert!(!dir.exists());
/// # Ok::<(), taktsim_run::Failure>(())
/// ```
pub fn list_store(store: &Store) -> Result<StoreListing, Failure> {
    if !store.is_there() {
        return Ok(StoreListing {
            store: store.shown(),
            ..StoreListing::default()
        });
    }
    let mut unreadable = Vec::new();
    let experiments = experiments(store, &mut unreadable)?;
    let owners = owners(&experiments);
    let mut runs = Vec::new();
    for name in names(&store.root().join("runs"))? {
        let path = format!("runs/{name}");
        let Ok(id) = name.parse::<RunId>() else {
            unreadable.push(Unreadable {
                path,
                reason: "not a run id".to_owned(),
            });
            continue;
        };
        if owners.contains_key(&id) {
            continue;
        }
        match list_run(store, &id) {
            Ok(run) => runs.push(run),
            Err(reason) => unreadable.push(Unreadable { path, reason }),
        }
    }
    let mut listed = Vec::new();
    for (id, entry) in &experiments {
        let Some(document) = &entry.document else {
            continue;
        };
        let own: BTreeSet<&RunId> = entry
            .members()
            .filter(|run| owners.get(run).is_some_and(|set| set.len() == 1))
            .collect();
        let bytes = own.iter().fold(
            size_of(&store.experiment_dir(id)).unwrap_or(0),
            |sum, run| sum.saturating_add(run_bytes(store, run)),
        );
        let traces_kept = entry
            .counted
            .iter()
            .filter(|run| store.run_file(run, TRACE_FILE).is_file())
            .count();
        let runs_missing = entry
            .counted
            .iter()
            .filter(|run| !store.run_dir(run).is_dir())
            .count();
        let model_name = entry
            .counted
            .iter()
            .find_map(|run| model_name(store, run).ok())
            .unwrap_or_default();
        listed.push(ListedExperiment {
            bytes,
            complete: document.complete,
            engine_version: document.provenance.engine_version.clone(),
            experiment_id: id.clone(),
            model_hash: document.provenance.model_hash,
            model_name,
            pilot_runs: u32::try_from(entry.pilot.len()).unwrap_or(u32::MAX),
            runs: u32::try_from(entry.counted.len()).unwrap_or(u32::MAX),
            runs_missing: u32::try_from(runs_missing).unwrap_or(u32::MAX),
            stop_reason: document.stop_reason.clone(),
            traces_kept: u32::try_from(traces_kept).unwrap_or(u32::MAX),
        });
    }
    listed.sort_by(|a, b| {
        (&a.model_name, a.model_hash.to_string(), &a.experiment_id).cmp(&(
            &b.model_name,
            b.model_hash.to_string(),
            &b.experiment_id,
        ))
    });
    runs.sort_by(|a, b| {
        (&a.model_name, a.model_hash.to_string(), a.seed, &a.run_id).cmp(&(
            &b.model_name,
            b.model_hash.to_string(),
            b.seed,
            &b.run_id,
        ))
    });
    unreadable.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(StoreListing {
        exists: true,
        experiments: listed,
        runs,
        store: store.shown(),
        store_format: STORE_FORMAT,
        tmp: tmp_use(store)?,
        unreadable,
    })
}

/// What `tmp/` of `store` holds.
fn tmp_use(store: &Store) -> Result<TmpUse, Failure> {
    let dir = store.root().join("tmp");
    let names = names(&dir)?;
    Ok(TmpUse {
        bytes: names.iter().fold(0, |sum, name| {
            sum.saturating_add(size_of(&dir.join(name)).unwrap_or(0))
        }),
        entries: u64::try_from(names.len()).unwrap_or(u64::MAX),
    })
}

/// The line of an id `store` does not hold: the experiment id of one stored run under
/// a precision target says so and gives the run id as its example (issue #181,
/// finding 25). With `offer_held`, its example is an id the store holds (finding 36);
/// `store remove` does not offer one, since following that example would remove a run
/// nobody named.
fn not_held(store: &Store, id: &StoredId, offer_held: bool) -> Result<Diagnostic, Failure> {
    if let Some(run) = store.one_run_under_precision(id)? {
        let message = format!(
            "no experiment {id} in the store: {}",
            crate::store::under_precision_reason(&run)
        );
        return Ok(unknown_line(store, id, message, Some(run.to_string())));
    }
    let held = store.held_like(id).filter(|_| offer_held);
    Ok(unknown_line(store, id, not_there(id), held))
}

fn unknown_line(
    store: &Store,
    id: &StoredId,
    message: String,
    example: Option<String>,
) -> Diagnostic {
    let allowed = "the id of a run or an experiment in the store, as `taktsim store list` gives it";
    store.unknown_id("<id>", &id.to_string(), message, allowed, example)
}

/// The message of an id the store does not hold.
fn not_there(id: &StoredId) -> String {
    match id {
        StoredId::Run(id) => format!("no run {id} in the store"),
        StoredId::Experiment(id) => format!(
            "no experiment {id} in the store: an experiment cut short by a signal, a clock or an event limit has no document"
        ),
    }
}

/// How many runs of `result` name a trace that is not in `store`: they ran with
/// `--no-traces`, or the file was deleted. A run that is not in the store at all names
/// one too.
pub(crate) fn traces_missing(store: &Store, result: &ResultDocument) -> u32 {
    let missing = result.runs.iter().filter(|run| {
        run.trace.is_some()
            && run
                .run_id
                .as_ref()
                .is_some_and(|id| !store.run_file(id, TRACE_FILE).is_file())
    });
    u32::try_from(missing.count()).unwrap_or(u32::MAX)
}

/// The stored `result.json` of a run or an experiment, byte for byte, as `run` prints
/// a reused one (ADR-0033 §6). The `experiment_id` of a one-seed run's result names
/// that run, unless the run's model states a precision target (then it names an
/// experiment, which may be stored later). A result names each run's trace whether the
/// store has it or not, so one that names traces that are not there comes with
/// `store.traces_missing` (issue #181, finding 28). Reads only.
///
/// # Errors
///
/// A [`Failure`]: `Invalid`, `store.unknown_id`, for an id the store does not hold;
/// `Io`, `store.read` or `store.result`, for a result that does not read.
///
/// ```
/// use taktsim_run::{FailureClass, Store, show_stored};
///
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-show-{}", std::process::id()));
/// let id = format!("exp-{}", "0".repeat(64)).parse()?;
/// let failure = show_stored(&Store::open(&dir)?, &id).unwrap_err();
/// assert_eq!(failure.class, FailureClass::Invalid);
/// assert_eq!(failure.diagnostics[0].type_name, "store.unknown_id");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn show_stored(store: &Store, id: &StoredId) -> Result<ShowResponse, Failure> {
    let stored = match &store.resolve(id)? {
        StoredId::Run(run) => store.read_result(run)?,
        StoredId::Experiment(experiment) => store.read_experiment(experiment)?,
    };
    let Some(stored) = stored else {
        return Err(Failure::one(
            FailureClass::Invalid,
            not_held(store, id, true)?,
        ));
    };
    let missing = traces_missing(store, &stored.document);
    let warnings = if missing == 0 {
        Vec::new()
    } else {
        let mut line = Diagnostic::warning(
            "store.traces_missing",
            format!(
                "{}; `taktsim run` with the same model and seeds and `--no-reuse` puts them back",
                traces_missing_text(missing, stored.document.runs.len())
            ),
        )
        .at("runs[].trace");
        line.store = Some(store.shown());
        vec![line]
    };
    Ok(ShowResponse {
        text: stored.text,
        warnings,
    })
}

/// The run that stands for `id` where one run is shown: that run, or the first of an
/// experiment.
///
/// # Errors
///
/// Those of [`show_stored`] for an id the store does not hold, or cannot read.
///
/// ```
/// use taktsim_run::{Store, first_run};
///
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-first-{}", std::process::id()));
/// let id = format!("run-{}", "0".repeat(64)).parse()?;
/// let failure = first_run(&Store::open(&dir)?, &id).unwrap_err();
/// assert_eq!(failure.diagnostics[0].type_name, "store.unknown_id");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn first_run(store: &Store, id: &StoredId) -> Result<RunId, Failure> {
    let stored = match &store.resolve(id)? {
        StoredId::Run(run) => store.read_result(run)?,
        StoredId::Experiment(experiment) => store.read_experiment(experiment)?,
    };
    let runs = stored.map(|stored| stored.document.runs);
    match runs.into_iter().flatten().find_map(|run| run.run_id) {
        Some(run) => Ok(run),
        None => Err(Failure::one(
            FailureClass::Invalid,
            not_held(store, id, true)?,
        )),
    }
}

/// How many of the runs of a result name a trace the store does not hold, in words.
///
/// ```
/// use taktsim_run::traces_missing_text;
///
/// assert_eq!(
///     traces_missing_text(3, 10),
///     "the traces of 3 of the 10 runs are not in the store, though the result names their files"
/// );
/// ```
#[must_use]
pub fn traces_missing_text(missing: u32, runs: usize) -> String {
    if runs == 1 {
        "the run's trace is not in the store, though the result names its file".to_owned()
    } else {
        format!(
            "the traces of {missing} of the {runs} runs are not in the store, though the result names their files"
        )
    }
}

/// One entry a removal moves: where it is, and where below the removal's directory
/// it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Move {
    pub(crate) from: PathBuf,
    pub(crate) to: PathBuf,
}

/// Renames each of `moves` in order with `rename`. If one fails, renames back those
/// already moved, in the reverse order, and returns the failure with what could not
/// be renamed back (ADR-0033 §6, step 2).
pub(crate) fn move_all(
    moves: &[Move],
    rename: &mut dyn FnMut(&Path, &Path) -> io::Result<()>,
) -> Result<(), (usize, io::Error, Vec<Move>)> {
    for (index, step) in moves.iter().enumerate() {
        if let Err(error) = rename(&step.from, &step.to) {
            let stuck = moves[..index]
                .iter()
                .rev()
                .filter(|done| rename(&done.to, &done.from).is_err())
                .cloned()
                .collect();
            return Err((index, error, stuck));
        }
    }
    Ok(())
}

/// The ids `request` names and selects, in the store's order after those named.
///
/// An experiment whose document does not read may own any run that looks loose, so
/// nothing is selected while the store holds one.
fn selected(store: &Store, request: &RemoveRequest<'_>) -> Result<Vec<StoredId>, Failure> {
    let mut ids = request.ids.to_vec();
    if !request.loose && request.model_hash.is_none() {
        return Ok(ids);
    }
    let listing = list_store(store)?;
    if let Some(broken) = listing
        .unreadable
        .iter()
        .find(|entry| is_experiment_entry(&entry.path))
    {
        let mut line = Diagnostic::error(
            "store.unreadable_experiment",
            format!(
                "{} does not read, so the runs that belong to it look like runs of no experiment: {}; nothing is removed",
                broken.path, broken.reason
            ),
        )
        .at(if request.loose { "--loose" } else { "--model-hash" })
        .found(broken.path.clone())
        .allowed("a store whose every experiment reads, as `taktsim store list` shows under `unreadable`: remove that experiment by its id first, after which its runs belong to no experiment and go with `--loose`, or name the runs to remove");
        line.store = Some(store.shown());
        return Err(Failure::one(FailureClass::Io, line));
    }
    let of_model = |hash: &ModelHash| request.model_hash.is_none_or(|wanted| wanted == *hash);
    if !request.loose {
        ids.extend(
            listing
                .experiments
                .iter()
                .filter(|e| of_model(&e.model_hash))
                .map(|e| StoredId::Experiment(e.experiment_id.clone())),
        );
    }
    ids.extend(
        listing
            .runs
            .iter()
            .filter(|run| of_model(&run.model_hash))
            .map(|run| StoredId::Run(run.run_id.clone())),
    );
    Ok(ids)
}

/// Whether a path of a listing's `unreadable` is an experiment's, not a stray file's.
fn is_experiment_entry(path: &str) -> bool {
    path.strip_prefix("experiments/")
        .is_some_and(|name| name.parse::<ExperimentId>().is_ok())
}

/// What one call removes, once every id is checked.
struct Plan {
    experiments: Vec<ExperimentId>,
    runs: Vec<RunId>,
    kept: Vec<KeptRun>,
}

/// `store.run_in_experiment`: the run `run`, named as `given`, belongs to the stored
/// experiments `others`, which are not removed with it. A one-seed experiment id names
/// its run, and the line says so (issue #181, finding 25).
fn run_in_experiment(run: &RunId, given: &StoredId, others: &[&ExperimentId]) -> Diagnostic {
    let list = others
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let (named_as, allowed) = if matches!(given, StoredId::Run(r) if r == run) {
        (
            String::new(),
            "a run that belongs to no stored experiment, or an experiment id",
        )
    } else {
        (
            format!(", which {given} names,"),
            "a run that belongs to no stored experiment, or the id of a stored experiment",
        )
    };
    let first = others.first().map_or_else(String::new, ToString::to_string);
    Diagnostic::error(
        "store.run_in_experiment",
        format!(
            "run {run}{named_as} belongs to the stored experiment {list}; remove the experiment, which removes its runs that no other experiment needs"
        ),
    )
    .at("<id>")
    .found(given.to_string())
    .allowed(allowed)
    .example(format!("taktsim store remove {first}"))
}

/// Step 1: every id resolved and every refusal decided from the store as it is,
/// before anything moves (ADR-0033 §6, R1).
fn plan(store: &Store, ids: &[StoredId]) -> Result<Plan, Failure> {
    let mut unreadable = Vec::new();
    let experiments = experiments(store, &mut unreadable)?;
    let owners = owners(&experiments);
    // The experiment id of a one-seed run names that run (ADR-0024 §8).
    let resolved = ids
        .iter()
        .map(|id| store.resolve(id))
        .collect::<Result<Vec<_>, _>>()?;
    // The id as typed, for a refusal: a one-seed experiment id names its run.
    let typed: BTreeMap<&StoredId, &StoredId> = resolved.iter().zip(ids).collect();
    let named: BTreeSet<&StoredId> = resolved.iter().collect();
    let removed: BTreeSet<&ExperimentId> = named
        .iter()
        .filter_map(|id| match id {
            StoredId::Experiment(id) => Some(id),
            StoredId::Run(_) => None,
        })
        .collect();
    let mut errors = Vec::new();
    let mut runs = BTreeSet::new();
    let mut kept = BTreeMap::new();
    for id in &named {
        match id {
            StoredId::Run(run) => {
                if !store.run_dir(run).is_dir() {
                    errors.push(not_held(store, id, false)?);
                    continue;
                }
                let others: Vec<&ExperimentId> = owners
                    .get(run)
                    .into_iter()
                    .flatten()
                    .filter(|owner| !removed.contains(*owner))
                    .copied()
                    .collect();
                if !others.is_empty() {
                    let given = typed.get(id).copied().unwrap_or(id);
                    errors.push(run_in_experiment(run, given, &others));
                    continue;
                }
                runs.insert(run.clone());
            }
            StoredId::Experiment(experiment) => {
                let Some(entry) = experiments.get(experiment) else {
                    errors.push(not_held(store, id, false)?);
                    continue;
                };
                for run in entry.members() {
                    if !store.run_dir(run).is_dir() {
                        continue;
                    }
                    let others: Vec<ExperimentId> = owners
                        .get(run)
                        .into_iter()
                        .flatten()
                        .filter(|owner| !removed.contains(*owner))
                        .map(|owner| (*owner).clone())
                        .collect();
                    if others.is_empty() {
                        runs.insert(run.clone());
                    } else {
                        kept.insert(run.clone(), others);
                    }
                }
            }
        }
    }
    if !errors.is_empty() {
        return Err(Failure::new(FailureClass::Invalid, errors));
    }
    Ok(Plan {
        experiments: removed.into_iter().cloned().collect(),
        runs: runs.into_iter().collect(),
        kept: kept
            .into_iter()
            .map(|(run_id, experiments)| KeptRun {
                run_id,
                experiments,
            })
            .collect(),
    })
}

/// Removes the runs and experiment documents `ids` name from `store`, all or nothing
/// (ADR-0033 §6); the `experiment_id` of a one-seed run's result names that run, as
/// in [`show_stored`]. A run that belongs to a stored experiment not named too is refused;
/// an experiment takes with it each run that belongs to no other stored
/// experiment. Every id is checked first; then everything is renamed into one
/// directory below `tmp/`, experiment documents first, and deleted from there.
///
/// # Errors
///
/// A [`Failure`]: `Invalid` for an id the store does not hold (`store.unknown_id`) or
/// a run that belongs to an experiment (`store.run_in_experiment`), one line each,
/// nothing removed; `Io` for a directory that is not a store (`store.not_a_store`),
/// a store that does not read, or a rename that fails (`store.write`), which renames
/// back what it moved, so nothing is removed.
///
/// ```
/// use taktsim_run::{FailureClass, Store, remove_from_store};
///
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-remove-{}", std::process::id()));
/// let id = format!("taktsim-core-{}", "0".repeat(64)).parse()?;
/// let failure = remove_from_store(&Store::open(&dir)?, &[id]).unwrap_err();
/// assert_eq!(failure.class, FailureClass::Invalid);
/// assert_eq!(failure.diagnostics[0].type_name, "store.unknown_id");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn remove_from_store(store: &Store, ids: &[StoredId]) -> Result<RemoveResponse, Failure> {
    let request = RemoveRequest {
        ids,
        ..RemoveRequest::default()
    };
    remove_selected(store, &request)
}

/// Removes what `request` names and selects from `store`, as [`remove_from_store`] does,
/// or only says what that would be. A selection that finds nothing removes nothing,
/// which is no error; `store.none_here` warns if there is no store at all.
///
/// A run of an experiment that is still running belongs to no experiment yet, so
/// `loose` is not for a store another command is writing to.
///
/// # Errors
///
/// As [`remove_from_store`]; and, for a selection, `Io`, `store.unreadable_experiment`,
/// while the store holds an experiment whose document does not read, since its runs
/// would look like runs of no experiment.
///
/// ```
/// use taktsim_run::{RemoveRequest, Store, remove_selected};
///
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-select-{}", std::process::id()));
/// let request = RemoveRequest { loose: true, ..RemoveRequest::default() };
/// let response = remove_selected(&Store::open(&dir)?, &request)?;
/// assert!(response.removal.removed.runs.is_empty());
/// assert_eq!(response.warnings[0].type_name, "store.none_here");
/// # Ok::<(), taktsim_run::Failure>(())
/// ```
pub fn remove_selected(
    store: &Store,
    request: &RemoveRequest<'_>,
) -> Result<RemoveResponse, Failure> {
    remove_with(store, request, &mut |from, to| fs::rename(from, to))
}

/// [`remove_selected`], renaming with `rename`, so a test can make one fail.
pub(crate) fn remove_with(
    store: &Store,
    request: &RemoveRequest<'_>,
    rename: &mut dyn FnMut(&Path, &Path) -> io::Result<()>,
) -> Result<RemoveResponse, Failure> {
    if store.root().is_dir() && !store.root().join("store.json").is_file() {
        store.check_new()?;
    }
    let plan = plan(store, &selected(store, request)?)?;
    let bytes = plan
        .experiments
        .iter()
        .map(|id| size_of(&store.experiment_dir(id)).unwrap_or(0))
        .chain(plan.runs.iter().map(|id| run_bytes(store, id)))
        .fold(0_u64, u64::saturating_add);
    let mut warnings = Vec::new();
    if !store.is_there() {
        warnings.push(none_here(&store.shown()));
    }
    let empty = plan.experiments.is_empty() && plan.runs.is_empty();
    if !request.dry_run && !empty {
        warnings.extend(move_out(store, &plan, rename)?);
    }
    Ok(RemoveResponse {
        removal: Removal {
            removed: Removed {
                experiments: plan.experiments,
                runs: plan.runs,
            },
            kept: plan.kept,
            bytes,
            dry_run: request.dry_run,
            store: store.shown(),
        },
        warnings,
    })
}

/// Moves what `plan` removes below `tmp/`, all or nothing, and deletes it there: a
/// warning if some of it could not be deleted.
fn move_out(
    store: &Store,
    plan: &Plan,
    rename: &mut dyn FnMut(&Path, &Path) -> io::Result<()>,
) -> Result<Option<Diagnostic>, Failure> {
    store.ensure()?;
    let temp = store.temp_dir()?;
    for part in ["experiments", "runs"] {
        let dir = temp.dir().join(part);
        fs::create_dir(&dir).map_err(|e| io_failure("store.write", &dir, &e))?;
    }
    let moves: Vec<Move> = plan
        .experiments
        .iter()
        .map(|id| Move {
            from: store.experiment_dir(id),
            to: temp.dir().join("experiments").join(id.as_str()),
        })
        .chain(plan.runs.iter().map(|id| Move {
            from: store.run_dir(id),
            to: temp.dir().join("runs").join(id.as_str()),
        }))
        .collect();
    if let Err((index, error, stuck)) = move_all(&moves, rename) {
        let mut line = io_failure("store.write", &moves[index].from, &error)
            .diagnostics
            .remove(0);
        line.message = format!(
            "{} cannot be moved out of the store: {error}; nothing is removed",
            moves[index].from.display()
        );
        if !stuck.is_empty() {
            let _ = temp.keep();
            line.message = format!(
                "{} cannot be moved out of the store: {error}; moving back what was moved failed too, so some entries are below `tmp/`",
                moves[index].from.display()
            );
            line.found = Some(
                stuck
                    .iter()
                    .map(|m| format!("{} is at {}", m.from.display(), m.to.display()))
                    .collect::<Vec<_>>()
                    .join("; "),
            );
        }
        return Err(Failure::one(FailureClass::Io, line));
    }
    let dir = temp.keep();
    if let Err(e) = fs::remove_dir_all(&dir) {
        let mut line = Diagnostic::warning(
            "store.tmp_left",
            format!(
                "everything named is out of the store, but {} could not be deleted: {e}; `taktsim store list` counts it under `tmp`",
                dir.display()
            ),
        );
        line.file = Some(dir.display().to_string());
        return Ok(Some(line));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory removed when dropped.
    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("taktsim-admin-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("b")).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn named(ids: &[StoredId]) -> RemoveRequest<'_> {
        RemoveRequest {
            ids,
            ..RemoveRequest::default()
        }
    }

    fn moves(dir: &Path, names: &[&str]) -> Vec<Move> {
        names
            .iter()
            .map(|name| {
                let from = dir.join("a").join(name);
                fs::create_dir_all(&from).unwrap();
                Move {
                    from,
                    to: dir.join("b").join(name),
                }
            })
            .collect()
    }

    /// A rename made to fail midway: what moved is renamed back, in the reverse order.
    #[test]
    fn a_failed_move_is_rolled_back() {
        let dir = Temp::new("rolled-back");
        let moves = moves(dir.path(), &["x", "y", "z"]);
        let mut calls = Vec::new();
        let mut rename = |from: &Path, to: &Path| {
            calls.push((from.to_path_buf(), to.to_path_buf()));
            if from.ends_with("z") {
                return Err(io::Error::other("held open"));
            }
            fs::rename(from, to)
        };
        let (index, _, stuck) = move_all(&moves, &mut rename).unwrap_err();
        assert_eq!(index, 2);
        assert_eq!(stuck, []);
        for step in &moves {
            assert!(step.from.is_dir(), "{}", step.from.display());
            assert!(!step.to.exists());
        }
        // x, y, z (failed), then y back, then x back.
        let back: Vec<&Path> = calls[3..].iter().map(|(from, _)| from.as_path()).collect();
        assert_eq!(back, [moves[1].to.as_path(), moves[0].to.as_path()]);
    }

    /// If a rename back fails too, the failure says which entries are where.
    #[test]
    fn a_failed_rename_back_says_where_things_are() {
        let dir = Temp::new("rename-back");
        let moves = moves(dir.path(), &["x", "y"]);
        let mut rename = |from: &Path, to: &Path| {
            if from.ends_with("y") || from.starts_with(dir.path().join("b")) {
                return Err(io::Error::other("held open"));
            }
            fs::rename(from, to)
        };
        let (index, _, stuck) = move_all(&moves, &mut rename).unwrap_err();
        assert_eq!(index, 1);
        assert_eq!(stuck, [moves[0].clone()]);
        assert!(moves[0].to.is_dir());
    }

    /// A store holding one experiment of two seeds, and its id.
    fn experiment_store(dir: &Temp) -> (Store, StoredId) {
        let store = Store::open(&dir.path().join("store")).unwrap();
        let yaml = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
                    components: [{id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}, {id: sink, type: Sink}]\n\
                    flow: [[source, sink]]\n";
        let request = crate::RunRequest {
            seeds: &[1, 2],
            ..crate::RunRequest::new()
        };
        let registry = taktsim_components::standard().unwrap();
        let response = crate::run(
            &registry,
            crate::ModelSource::Text(yaml, Format::Yaml),
            &request,
            &store,
        )
        .unwrap();
        let id = StoredId::Experiment(response.result.experiment_id.unwrap());
        (store, id)
    }

    /// Experiment documents leave first, so no document in `experiments/` ever names
    /// a run that is gone (ADR-0033 §6, step 2).
    #[test]
    fn documents_move_before_their_runs() {
        let dir = Temp::new("documents-first");
        let (store, id) = experiment_store(&dir);
        let mut order = Vec::new();
        let mut rename = |from: &Path, to: &Path| {
            order.push(from.parent().unwrap().file_name().unwrap().to_owned());
            fs::rename(from, to)
        };
        let removed = remove_with(&store, &named(&[id]), &mut rename).unwrap();
        assert_eq!(removed.removal.removed.runs.len(), 2);
        assert_eq!(order, ["experiments", "runs", "runs"]);
        assert_eq!(names(&store.root().join("tmp")).unwrap(), [] as [String; 0]);
    }

    /// A rename made to fail midway in a real store: what moved goes back, the store
    /// lists as before, the call is `store.write`, and `tmp/` is left empty.
    #[test]
    fn a_failed_removal_leaves_the_store_as_it_was() {
        let dir = Temp::new("removal-rolled-back");
        let (store, id) = experiment_store(&dir);
        let before = list_store(&store).unwrap();
        let mut calls = 0;
        let mut rename = |from: &Path, to: &Path| {
            calls += 1;
            if calls == 3 {
                return Err(io::Error::other("held open"));
            }
            fs::rename(from, to)
        };
        let failure = remove_with(&store, &named(&[id]), &mut rename).unwrap_err();
        assert_eq!(failure.class, FailureClass::Io);
        assert_eq!(failure.diagnostics[0].type_name, "store.write");
        assert_eq!(failure.diagnostics[0].found.as_deref(), Some("other error"));
        assert_eq!(list_store(&store).unwrap(), before);
        assert_eq!(names(&store.root().join("tmp")).unwrap(), [] as [String; 0]);
    }

    /// A rename back that fails too leaves the entry below `tmp/`, and `found` says
    /// where; nothing is deleted.
    #[test]
    fn a_failed_rollback_says_where_each_entry_is() {
        let dir = Temp::new("rollback-failed");
        let (store, id) = experiment_store(&dir);
        let tmp = store.root().join("tmp");
        let mut calls = 0;
        let mut rename = |from: &Path, to: &Path| {
            calls += 1;
            if calls == 2 || from.starts_with(&tmp) {
                return Err(io::Error::other("held open"));
            }
            fs::rename(from, to)
        };
        let failure =
            remove_with(&store, &named(std::slice::from_ref(&id)), &mut rename).unwrap_err();
        let found = failure.diagnostics[0].found.clone().unwrap();
        assert!(found.contains(" is at "), "{found}");
        assert!(found.contains(&id.to_string()), "{found}");
        assert_eq!(names(&tmp).unwrap().len(), 1);
        assert_eq!(list_store(&store).unwrap().tmp.entries, 1);
    }
}

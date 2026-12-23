//! The run store (ADR-0019 item 5, ADR-0024 §8): `runs/<id>/` directories, written
//! in `tmp/` and renamed into place, so no half-written run is ever visible.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use taktsim_model::{Fields, Format, Record, Value, decode_str, parse};

use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::id::{ExperimentId, RunId, StoredId};
use crate::metrics::renamed;
use crate::result::ResultDocument;

/// The stored run an experiment id over that one run names, or does not name
/// (issue #181, finding 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OneRun {
    /// Every experiment of its model over one seed is this run: the id names it.
    Only(RunId),
    /// Its model states a precision target: the id names an experiment of this one
    /// run, cut short, which may be stored later, so it is never read as the run.
    UnderPrecision(RunId),
}

impl OneRun {
    /// The run, either way.
    pub(crate) const fn run(&self) -> &RunId {
        match self {
            Self::Only(run) | Self::UnderPrecision(run) => run,
        }
    }
}

/// Why an experiment id names nothing when it is the id of the one run `run` under a
/// precision target, after "no experiment {id} in the store: ".
pub(crate) fn under_precision_reason(run: &RunId) -> String {
    format!(
        "it is the experiment id of the one run {run}, whose model states `experiment.precision`, so it names an experiment of that one run cut short, which has no document; to read the run, give its run id"
    )
}

/// The value at `key` of the map `value`, if it is one.
fn entry<'v>(value: &'v Value, key: &str) -> Option<&'v Value> {
    match value {
        Value::Map(entries) => entries
            .iter()
            .find(|e| e.key() == key)
            .map(|e| e.value().value()),
        Value::Null
        | Value::Bool(_)
        | Value::Int(_)
        | Value::Float(_)
        | Value::Str(_)
        | Value::List(_) => None,
    }
}

/// The name of a store's directory.
const STORE_DIR: &str = ".taktsim";
/// The layout this build reads and writes.
pub(crate) const STORE_FORMAT: u64 = 1;
/// The result of a run.
pub(crate) const RESULT_FILE: &str = "result.json";

/// The names in `dir`, sorted; none if the directory does not read.
fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
        .collect();
    names.sort();
    names
}
/// The canonical normalized model of a run.
pub(crate) const MODEL_FILE: &str = "model.json";
/// The trace of a run.
pub(crate) const TRACE_FILE: &str = "trace.takt";

/// What `path` failing means, as a failure of exit code 7. There is no valid value
/// to offer as an example (ADR-0024 §9).
pub(crate) fn io_failure(type_name: &str, path: &Path, error: &io::Error) -> Failure {
    let mut line = Diagnostic::error(type_name, format!("{}: {error}", path.display()))
        .at("--store")
        .found(error.kind().to_string())
        .allowed("a readable and writable directory");
    line.file = Some(path.display().to_string());
    Failure::one(FailureClass::Io, line)
}

/// A store's own file.
struct StoreFile {
    store_format: u64,
}

impl Record for StoreFile {
    const EXPECTED: &'static str = "`{\"store_format\": 1}`";
    const EXAMPLE: &'static str = "{\"store_format\": 1}";
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        Some(Self {
            store_format: fields.required("store_format")?,
        })
    }
}

/// A run store: a directory of finished runs by id. Opening one does not create
/// it; the first write does.
///
/// ```
/// use taktsim_run::Store;
///
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-store-{}", std::process::id()));
/// let store = Store::open(&dir)?;
/// assert_eq!(store.root(), dir);
/// assert!(!dir.exists());
/// # Ok::<(), taktsim_run::Failure>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    /// The store in `root`.
    ///
    /// # Errors
    ///
    /// A [`Failure`] of class `Io` if `root` holds a `store.json` that cannot be
    /// read, or of a layout this build does not know.
    ///
    /// ```
    /// use taktsim_run::{FailureClass, Store};
    ///
    /// let dir = std::env::temp_dir().join(format!("taktsim-doc-open-{}", std::process::id()));
    /// std::fs::create_dir_all(&dir)?;
    /// std::fs::write(dir.join("store.json"), r#"{"store_format": 99}"#)?;
    /// assert_eq!(Store::open(&dir).unwrap_err().class, FailureClass::Io);
    /// std::fs::remove_dir_all(&dir)?;
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn open(root: &Path) -> Result<Self, Failure> {
        let store = Self {
            root: root.to_path_buf(),
        };
        store.check_format()?;
        Ok(store)
    }

    /// The nearest `.taktsim/` upward from `start`, like `.git`; if none exists,
    /// `.taktsim/` in `start`.
    ///
    /// # Errors
    ///
    /// As [`open`](Self::open).
    ///
    /// ```
    /// use taktsim_run::Store;
    ///
    /// let top = std::env::temp_dir().join(format!("taktsim-doc-discover-{}", std::process::id()));
    /// let below = top.join("a").join("b");
    /// std::fs::create_dir_all(&below)?;
    /// // No store from `below` up to `top`. What lies above the temporary directory
    /// // is the machine's, and may hold one; if none, the store is the one in `below`.
    /// let above = top.ancestors().map(|d| d.join(".taktsim")).find(|d| d.is_dir());
    /// let nearest = above.unwrap_or_else(|| below.join(".taktsim"));
    /// assert_eq!(Store::discover(&below)?.root(), nearest);
    /// std::fs::create_dir_all(top.join(".taktsim"))?;
    /// assert_eq!(Store::discover(&below)?.root(), top.join(".taktsim"));
    /// std::fs::remove_dir_all(&top)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn discover(start: &Path) -> Result<Self, Failure> {
        let found = start
            .ancestors()
            .map(|dir| dir.join(STORE_DIR))
            .find(|dir| dir.is_dir());
        Self::open(&found.unwrap_or_else(|| start.join(STORE_DIR)))
    }

    /// Where the store is.
    ///
    /// ```
    /// use std::path::Path;
    ///
    /// let store = taktsim_run::Store::open(Path::new("no/such/store"))?;
    /// assert_eq!(store.root(), Path::new("no/such/store"));
    /// # Ok::<(), taktsim_run::Failure>(())
    /// ```
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where the store is, as an absolute path: what a document or an error names, since
    /// its reader need not be where the command ran.
    pub(crate) fn shown(&self) -> String {
        std::path::absolute(&self.root)
            .unwrap_or_else(|_| self.root.clone())
            .display()
            .to_string()
    }

    fn check_format(&self) -> Result<(), Failure> {
        let path = self.root.join("store.json");
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(io_failure("store.read", &path, &e)),
        };
        let found = decode_str::<StoreFile>(&text, Format::Json)
            .map(|file| file.store_format)
            .ok();
        if found == Some(STORE_FORMAT) {
            return Ok(());
        }
        let mut line = Diagnostic::error(
            "store.format",
            format!(
                "{} is of a store layout this build does not read",
                path.display()
            ),
        )
        .at("--store")
        .found(text.trim().to_owned())
        .allowed(format!("`store_format` {STORE_FORMAT}"));
        line.file = Some(path.display().to_string());
        Err(Failure::one(FailureClass::Io, line))
    }

    /// Whether there is a store here: its `store.json`, or runs that say so without it.
    /// Another directory, or one a first write was interrupted in, holds none.
    pub(crate) fn is_there(&self) -> bool {
        let runs = || fs::read_dir(self.root.join("runs"));
        let holds_runs = || runs().is_ok_and(|mut all| all.next().is_some());
        self.root.join("store.json").is_file() || (holds_runs() && self.check_new().is_ok())
    }

    /// Creates the store's own files on the first write. Each is written beside its
    /// place and renamed in, so a process starting on the same new store reads the
    /// whole file or none (ADR-0024 §8).
    pub(crate) fn ensure(&self) -> Result<(), Failure> {
        if !self.root.join("store.json").exists() {
            self.check_new()?;
        }
        for dir in [self.root.join("runs"), self.root.join("tmp")] {
            fs::create_dir_all(&dir).map_err(|e| io_failure("store.write", &dir, &e))?;
        }
        let write_new = |name: &str, text: &str| {
            let path = self.root.join(name);
            if path.exists() {
                return Ok(());
            }
            let temp = self.temp_dir()?;
            let written = temp.file(name);
            fs::write(&written, text).map_err(|e| io_failure("store.write", &written, &e))?;
            match fs::rename(&written, &path) {
                Ok(()) => Ok(()),
                // Another process put the same bytes there first.
                Err(_) if path.is_file() => Ok(()),
                Err(e) => Err(io_failure("store.write", &path, &e)),
            }
        };
        write_new("store.json", "{\"store_format\": 1}\n")?;
        write_new(".gitignore", "*\n")
    }

    /// A store is created only in a new or empty directory, or one that holds only
    /// what an interrupted first write left (`runs/`, `tmp/`). Anywhere else its
    /// `.gitignore` of `*` would hide the directory's own files from version control
    /// (principle 1), or, beside a `.gitignore` already there, its runs would not be
    /// ignored.
    pub(crate) fn check_new(&self) -> Result<(), Failure> {
        if !self.root.is_dir() {
            // Missing: created below. Not a directory: creating it below says so.
            return Ok(());
        }
        let entries =
            fs::read_dir(&self.root).map_err(|e| io_failure("store.read", &self.root, &e))?;
        let mut foreign = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| io_failure("store.read", &self.root, &e))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name != "runs" && name != "tmp" {
                foreign.push(name);
            }
        }
        foreign.sort();
        let Some(first) = foreign.first() else {
            return Ok(());
        };
        // Another process made it a store since `ensure` looked: `store.json` is
        // renamed in before `.gitignore`, so a listing that holds either is that.
        if self.root.join("store.json").exists() {
            return Ok(());
        }
        let mut line = Diagnostic::error(
            "store.not_a_store",
            format!(
                "{} is not a run store and not empty: a store's `.gitignore` of `*` would hide its files from version control",
                self.root.display()
            ),
        )
        .at("--store")
        .found(format!("`{first}` and no `store.json`"))
        .allowed("a new or empty directory, or a run store, such as `.taktsim`");
        line.file = Some(self.root.display().to_string());
        Err(Failure::one(FailureClass::Io, line))
    }

    pub(crate) fn run_dir(&self, id: &RunId) -> PathBuf {
        self.root.join("runs").join(id.as_str())
    }

    /// The stored file `name` of the run `id`.
    pub(crate) fn run_file(&self, id: &RunId, name: &str) -> PathBuf {
        self.run_dir(id).join(name)
    }

    /// The stored result of the run `id`, if it is in the store.
    pub(crate) fn read_result(&self, id: &RunId) -> Result<Option<StoredResult>, Failure> {
        read_document(&self.run_file(id, RESULT_FILE))
    }

    pub(crate) fn experiment_dir(&self, id: &ExperimentId) -> PathBuf {
        self.root.join("experiments").join(id.as_str())
    }

    /// The stored file `name` of the experiment `id`.
    pub(crate) fn experiment_file(&self, id: &ExperimentId, name: &str) -> PathBuf {
        self.experiment_dir(id).join(name)
    }

    /// The stored document of the experiment `id`, if it is in the store.
    pub(crate) fn read_experiment(
        &self,
        id: &ExperimentId,
    ) -> Result<Option<StoredResult>, Failure> {
        read_document(&self.experiment_dir(id).join(RESULT_FILE))
    }

    /// The runs whose results the store holds, in name order.
    fn held_runs(&self) -> Vec<RunId> {
        names_in(&self.root.join("runs"))
            .iter()
            .filter_map(|name| name.parse::<RunId>().ok())
            .filter(|id| self.run_file(id, RESULT_FILE).is_file())
            .collect()
    }

    /// The experiments whose documents the store holds, in name order.
    fn held_experiments(&self) -> Vec<ExperimentId> {
        names_in(&self.root.join("experiments"))
            .iter()
            .filter_map(|name| name.parse::<ExperimentId>().ok())
            .filter(|id| self.experiment_file(id, RESULT_FILE).is_file())
            .collect()
    }

    /// Every id the store holds, those of the kind of `like` first, each kind in name
    /// order: the candidates for the example of an id it does not hold (issue #181,
    /// finding 36). Each command offers the first it would take.
    pub(crate) fn held_ids(&self, like: &StoredId) -> Vec<StoredId> {
        let runs = self.held_runs().into_iter().map(StoredId::Run);
        let experiments = self
            .held_experiments()
            .into_iter()
            .map(StoredId::Experiment);
        match like {
            StoredId::Run(_) => runs.chain(experiments).collect(),
            StoredId::Experiment(_) => experiments.chain(runs).collect(),
        }
    }

    /// `store.unknown_id` at `at`: `id` is not in this store, which the line names. With
    /// no example to give, `allowed` says why where the store holds nothing (ADR-0052
    /// §3).
    pub(crate) fn unknown_id(
        &self,
        at: &str,
        id: &str,
        message: String,
        allowed: &str,
        example: Option<String>,
    ) -> Diagnostic {
        let empty = self.held_runs().is_empty() && self.held_experiments().is_empty();
        let mut line = Diagnostic::error("store.unknown_id", message)
            .at(at)
            .found(id)
            .allowed(if empty {
                format!("{allowed}; this store holds none, so run a model first")
            } else {
                allowed.to_owned()
            })
            .example_if(example);
        line.store = Some(self.shown());
        line
    }

    /// The first id the store holds, of the kind of `id` if it holds one: the example
    /// of an id it does not hold for `store show`, which takes any. `None` for an empty
    /// store.
    pub(crate) fn held_like(&self, id: &StoredId) -> Option<String> {
        self.held_ids(id).first().map(ToString::to_string)
    }

    /// The first run, in name order, that the store holds with its trace: the example
    /// of a run id it does not hold for `trace query` and replay, which read the trace.
    /// `None` if it holds none.
    pub(crate) fn first_traced_run(&self) -> Option<RunId> {
        self.held_runs()
            .into_iter()
            .find(|id| self.run_file(id, TRACE_FILE).is_file())
    }

    /// The stored run whose one-run experiment id is `id` (ADR-0024 §6, §8), and
    /// whether that id names the run alone. `None` if no stored run computes to `id`.
    pub(crate) fn run_of_one(&self, id: &ExperimentId) -> Result<Option<OneRun>, Failure> {
        let dir = self.root.join("runs");
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io_failure("store.read", &dir, &e)),
        };
        for entry in entries {
            let entry = entry.map_err(|e| io_failure("store.read", &dir, &e))?;
            let Ok(run) = entry.file_name().to_string_lossy().parse::<RunId>() else {
                continue;
            };
            if ExperimentId::over([run.clone()]).is_ok_and(|over| over == *id) {
                return Ok(Some(if self.one_seed_is_one_run(&run)? {
                    OneRun::Only(run)
                } else {
                    OneRun::UnderPrecision(run)
                }));
            }
        }
        Ok(None)
    }

    /// Whether every experiment of the run `run`'s model over one seed is that one run,
    /// so no experiment document can ever be filed under the run's one-run experiment
    /// id (ADR-0025 §4): its model states no `experiment.precision`, or it draws
    /// nothing. Under a precision target, one seed is a sequence, and a sequence cut by
    /// the clock after one counted run is stored as an experiment under that very id
    /// (ADR-0025 §5, §10). Anything that does not read answers `false`, so an id is
    /// never read as something it may not name.
    fn one_seed_is_one_run(&self, run: &RunId) -> Result<bool, Failure> {
        let Some(result) = self.read_result(run)? else {
            return Ok(false);
        };
        if result.document.provenance.seeds.is_empty() {
            return Ok(true);
        }
        let Ok(text) = fs::read_to_string(self.run_file(run, MODEL_FILE)) else {
            return Ok(false);
        };
        let Ok(node) = parse(&text, Format::Json) else {
            return Ok(false);
        };
        let Some(experiment) = entry(node.value(), "experiment") else {
            return Ok(false);
        };
        Ok(match entry(experiment, "precision") {
            None => true,
            Some(Value::Map(targets)) => targets.is_empty(),
            Some(
                Value::Null
                | Value::Bool(_)
                | Value::Int(_)
                | Value::Float(_)
                | Value::Str(_)
                | Value::List(_),
            ) => false,
        })
    }

    /// `id` as the store holds it: an experiment id that no experiment document is
    /// filed under, but that is the experiment id of one stored run's result and can
    /// name nothing else ([`OneRun::Only`]), names that run (ADR-0024 §8: an id a
    /// result carries names a document later commands can find). Every other id is
    /// itself.
    pub(crate) fn resolve(&self, id: &StoredId) -> Result<StoredId, Failure> {
        if let StoredId::Experiment(experiment) = id
            && !self.experiment_dir(experiment).exists()
            && let Some(OneRun::Only(run)) = self.run_of_one(experiment)?
        {
            return Ok(StoredId::Run(run));
        }
        Ok(id.clone())
    }

    /// For an id the store does not hold: the stored run whose one-run experiment id
    /// it is, if that run's model states a precision target, for the error to name.
    pub(crate) fn one_run_under_precision(&self, id: &StoredId) -> Result<Option<RunId>, Failure> {
        let StoredId::Experiment(experiment) = id else {
            return Ok(None);
        };
        Ok(match self.run_of_one(experiment)? {
            Some(OneRun::UnderPrecision(run)) => Some(run),
            Some(OneRun::Only(_)) | None => None,
        })
    }

    /// Keeps `document` as the experiment `id`, written in `tmp/` and renamed. If it is
    /// there already it is never overwritten, and that one is returned, with its bytes:
    /// an id names one document. A stored one must first pass `filed_under`, as a run's
    /// stored result does (ADR-0024 §8). With `compare`, it must have the same bytes
    /// apart from `provenance.platform` (ADR-0025 §10).
    pub(crate) fn keep_experiment(
        &self,
        id: &ExperimentId,
        document: &ResultDocument,
        compare: bool,
        filed_under: impl Fn(&ResultDocument) -> Result<(), Failure>,
    ) -> Result<StoredResult, Failure> {
        let target = self.experiment_dir(id);
        let path = target.join(RESULT_FILE);
        let kept = if let Some(stored) = read_document(&path)? {
            stored
        } else {
            let text = document.to_text();
            let temp = self.begin()?;
            let file = temp.file(RESULT_FILE);
            fs::write(&file, &text).map_err(|e| io_failure("store.write", &file, &e))?;
            let parent = self.root.join("experiments");
            fs::create_dir_all(&parent).map_err(|e| io_failure("store.write", &parent, &e))?;
            match fs::rename(&temp.dir, &target) {
                Ok(()) => {
                    return Ok(StoredResult {
                        document: document.clone(),
                        text,
                    });
                }
                // Another process kept it just now.
                Err(_) if path.is_file() => {}
                Err(e) => return Err(io_failure("store.write", &target, &e)),
            }
            read_document(&path)?.unwrap_or(StoredResult {
                document: document.clone(),
                text,
            })
        };
        filed_under(&kept.document)?;
        if lacks_per_replication(&kept.document) && !lacks_per_replication(document) {
            return self.replace_older(id, &kept, document);
        }
        if compare {
            let mut same_platform = kept.document.clone();
            same_platform
                .provenance
                .platform
                .clone_from(&document.provenance.platform);
            if same_platform.to_text() != document.to_text() {
                return Err(Failure::one(
                    FailureClass::RunFailed,
                    Diagnostic::error(
                        "run.store_differs",
                        format!(
                            "experiment {id} is in the store with another document: the engine changed or determinism broke"
                        ),
                    )
                    .at("--no-reuse"),
                ));
            }
        }
        Ok(kept)
    }

    /// An experiment document stored by a build before ADR-0033, which lacks
    /// `per_replication`, is compared with `document` apart from that key and
    /// `provenance.platform`, and replaced by it on a match (ADR-0033 §4, O3): the
    /// stored one is renamed into `tmp/`, then the new one into its place. A first
    /// rename that fails changes nothing; a second that fails puts the old one back.
    fn replace_older(
        &self,
        id: &ExperimentId,
        stored: &StoredResult,
        document: &ResultDocument,
    ) -> Result<StoredResult, Failure> {
        let mut older = document.clone();
        for value in older.metrics.iter_mut().flat_map(|m| m.values.iter_mut()) {
            value.per_replication = None;
        }
        let mut same_platform = stored.document.clone();
        same_platform
            .provenance
            .platform
            .clone_from(&document.provenance.platform);
        if same_platform.to_text() != older.to_text() {
            return Err(Failure::one(
                FailureClass::RunFailed,
                Diagnostic::error(
                    "run.store_differs",
                    format!(
                        "experiment {id} is in the store, written by an older build, with other numbers than its runs give: the engine changed or determinism broke"
                    ),
                )
                .at("--store"),
            ));
        }
        let text = document.to_text();
        let path = self.experiment_dir(id).join(RESULT_FILE);
        let new = self.begin()?;
        let written = new.file(RESULT_FILE);
        fs::write(&written, &text).map_err(|e| io_failure("store.write", &written, &e))?;
        let old = self.temp_dir()?;
        let moved = old.file(RESULT_FILE);
        fs::rename(&path, &moved).map_err(|e| io_failure("store.write", &path, &e))?;
        if let Err(e) = fs::rename(&written, &path) {
            // Put the old one back; if that fails too, a reader finds no document,
            // which reads as "run it again" (ADR-0025 §10).
            let _ = fs::rename(&moved, &path);
            return Err(io_failure("store.write", &path, &e));
        }
        Ok(StoredResult {
            document: document.clone(),
            text,
        })
    }

    /// A new directory for a run in progress.
    pub(crate) fn begin(&self) -> Result<TempRun, Failure> {
        self.ensure()?;
        self.temp_dir()
    }

    /// A new directory below `tmp/`, which exists.
    pub(crate) fn temp_dir(&self) -> Result<TempRun, Failure> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = self
                .root
                .join("tmp")
                .join(format!("{}-{n}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(TempRun { dir }),
                // Left by an earlier process with the same number.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(io_failure("store.write", &dir, &e)),
            }
        }
    }

    /// Renames `temp` into place as the run `id`, or says that it is there already:
    /// a stored run is never overwritten. A folder that lost its result would block its
    /// seed (issue #181), so it is completed.
    pub(crate) fn commit(&self, temp: &TempRun, id: &RunId) -> Result<Commit, Failure> {
        let target = self.run_dir(id);
        let Err(error) = fs::rename(&temp.dir, &target) else {
            return Ok(Commit::Stored);
        };
        let there = || target.join(RESULT_FILE).is_file();
        if there() {
            return Ok(Commit::AlreadyThere);
        }
        if is_leftover(&target) {
            complete(temp, &target)?;
            return Ok(Commit::Stored);
        }
        // Another process may have completed it since the first look.
        if there() {
            return Ok(Commit::AlreadyThere);
        }
        Err(io_failure("store.write", &target, &error))
    }

    /// Puts `trace`, a trace that compared equal to the stored run `id`'s, in place if
    /// the store lacks it (ADR-0033 §7). A trace already there stays: a stored file is
    /// never overwritten.
    pub(crate) fn give_back_trace(&self, trace: &Path, id: &RunId) -> Result<(), Failure> {
        let target = self.run_file(id, TRACE_FILE);
        if target.is_file() {
            return Ok(());
        }
        match fs::rename(trace, &target) {
            Ok(()) => Ok(()),
            // Another process gave it back first.
            Err(_) if target.is_file() => Ok(()),
            Err(e) => Err(io_failure("store.write", &target, &e)),
        }
    }
}

/// Whether the run folder `dir` holds nothing but a run's model and trace: its result was
/// deleted.
fn is_leftover(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|entries| {
        entries.into_iter().all(|entry| {
            entry.is_ok_and(|entry| {
                entry.file_name() == MODEL_FILE || entry.file_name() == TRACE_FILE
            })
        })
    })
}

/// Moves the files of `temp` into the run folder `target`, which lacks its result, the
/// result last: until then the folder reads as "run it again". Nothing is deleted, and
/// other processes that do the same at the same time move files of the same bytes.
fn complete(temp: &TempRun, target: &Path) -> Result<(), Failure> {
    for name in [TRACE_FILE, MODEL_FILE, RESULT_FILE] {
        let (from, to) = (temp.file(name), target.join(name));
        // `--no-traces` has no trace.
        if !from.is_file() {
            continue;
        }
        match fs::rename(&from, &to) {
            Ok(()) => {}
            // Open in another process, where that keeps it from being replaced.
            Err(_) if to.is_file() => {}
            Err(e) => return Err(io_failure("store.write", &to, &e)),
        }
    }
    Ok(())
}

/// A stored result: its value, and its bytes as they are in the store. A reader
/// ignores keys it does not know, so only the bytes are sure to hold all of them.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StoredResult {
    pub(crate) document: ResultDocument,
    pub(crate) text: String,
}

/// Whether an experiment document has a value without `per_replication`: one a build
/// before ADR-0033 wrote.
fn lacks_per_replication(document: &ResultDocument) -> bool {
    document
        .metrics
        .iter()
        .flat_map(|m| &m.values)
        .any(|v| v.per_replication.is_none())
}

/// A result of a build before 0.4 under the names its metrics have now, so that it reads
/// and compares like a new one (ADR-0056 §5). Its text stays as it is stored.
fn with_current_names(mut document: ResultDocument) -> ResultDocument {
    for metric in &mut document.metrics {
        if let Some(name) = renamed(&metric.name) {
            metric.name = name;
        }
    }
    document
}

/// The result document at `path`, if there is one.
fn read_document(path: &Path) -> Result<Option<StoredResult>, Failure> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        // Windows reports a file standing where a directory of the path should be
        // as not found, Unix as not a directory. Both get the Unix answer, so the
        // CLI answers the same on every target (ADR-0019).
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let blocked = path
                .ancestors()
                .skip(1)
                .any(|dir| dir.exists() && !dir.is_dir());
            if blocked {
                let error = io::Error::from(io::ErrorKind::NotADirectory);
                return Err(io_failure("store.read", path, &error));
            }
            return Ok(None);
        }
        Err(e) => return Err(io_failure("store.read", path, &e)),
    };
    match decode_str(&text, Format::Json) {
        Ok(document) => Ok(Some(StoredResult {
            document: with_current_names(document),
            text,
        })),
        Err(errors) => {
            let mut line = Diagnostic::error(
                "store.result",
                format!("{} is not a result this build reads", path.display()),
            )
            .at("--store")
            .found(errors.first().to_string())
            .allowed(crate::RESULT_FORMAT);
            line.file = Some(path.display().to_string());
            Err(Failure::one(FailureClass::Io, line))
        }
    }
}

/// What [`Store::commit`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Commit {
    Stored,
    AlreadyThere,
}

/// A run in progress; dropped, it leaves nothing behind.
#[derive(Debug)]
pub(crate) struct TempRun {
    dir: PathBuf,
}

impl TempRun {
    /// The file `name` of this run.
    pub(crate) fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Where it is.
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// Leaves it in place when dropped, and says where it is.
    pub(crate) fn keep(mut self) -> PathBuf {
        std::mem::take(&mut self.dir)
    }
}

impl Drop for TempRun {
    fn drop(&mut self) {
        if self.dir.as_os_str().is_empty() {
            return;
        }
        // Gone after a commit; nothing to do about a failure here.
        let _ = fs::remove_dir_all(&self.dir);
    }
}

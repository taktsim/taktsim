//! What goes wrong, in one typed value: every client renders it, as a line of
//! JSON or as text (ADR-0019 item 3, ADR-0024 §9).

use taktsim_core::{RecentEvent, RunError};
use taktsim_model::{
    Decode, Decoder, Document, Encode, Fields, FixAction, FixStep, Json, LoadError, LoadErrors,
    Node, Record, Schemas, Value,
};
use taktsim_units::{SimDuration, SimTime};

use crate::comparison::{CheckRef, Coverage};
use crate::result::AnyJson;

/// What a [`Diagnostic`] line is.
///
/// ```
/// use taktsim_run::DiagnosticKind;
///
/// assert_eq!(DiagnosticKind::Warning.as_str(), "warning");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticKind {
    /// Something failed; the command's exit code says what follows.
    Error,
    /// Something the caller should know; the command goes on.
    Warning,
    /// How the command is doing.
    Progress,
}

impl DiagnosticKind {
    /// The word on the line.
    ///
    /// ```
    /// assert_eq!(taktsim_run::DiagnosticKind::Error.as_str(), "error");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Progress => "progress",
        }
    }
}

impl Encode for DiagnosticKind {
    fn encode(&self) -> Json {
        self.as_str().into()
    }
}

impl Decode for DiagnosticKind {
    const EXPECTED: &'static str = "`error`, `warning` or `progress`";
    const EXAMPLE: &'static str = "error";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(text) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        match text.as_str() {
            "error" => Some(Self::Error),
            "warning" => Some(Self::Warning),
            "progress" => Some(Self::Progress),
            other => {
                cx.not_allowed(node, other, Self::EXPECTED, Self::EXAMPLE);
                None
            }
        }
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([(
            "enum",
            Json::Array(vec![
                Json::from("error"),
                Json::from("warning"),
                Json::from("progress"),
            ]),
        )])
    }
}

/// One step of a [`Diagnostic::fix`]: what to do at a path of the error's file.
///
/// ```
/// use taktsim_model::{Encode, FixAction, Json};
/// use taktsim_run::FixLine;
///
/// let step = FixLine { action: FixAction::Set, path: "model.seed".into(), value: Some(Json::from(1)) };
/// assert_eq!(step.encode().to_string(), r#"{"action":"set","path":"model.seed","value":1}"#);
/// assert_eq!(step.to_string(), "set model.seed to 1");
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct FixLine {
    /// Write a value there, or take what is there out.
    pub action: FixAction,
    /// Where, once the steps before it are done.
    pub path: String,
    /// The value to write; none to remove.
    pub value: Option<Json>,
}

impl std::fmt::Display for FixLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.action.as_str(), self.path)?;
        self.value.as_ref().map_or(Ok(()), |v| write!(f, " to {v}"))
    }
}

impl From<&FixStep> for FixLine {
    fn from(step: &FixStep) -> Self {
        Self {
            action: step.action(),
            path: step.path().to_string(),
            value: step.value().cloned(),
        }
    }
}

/// The word of a step.
struct Action(FixAction);

impl Encode for Action {
    fn encode(&self) -> Json {
        self.0.as_str().into()
    }
}

impl Decode for Action {
    const EXPECTED: &'static str = "`set` or `remove`";
    const EXAMPLE: &'static str = "remove";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(text) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        match text.as_str() {
            "set" => Some(Self(FixAction::Set)),
            "remove" => Some(Self(FixAction::Remove)),
            other => {
                cx.not_allowed(node, other, Self::EXPECTED, Self::EXAMPLE);
                None
            }
        }
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([(
            "enum",
            Json::Array(vec![Json::from("set"), Json::from("remove")]),
        )])
    }
}

impl Encode for FixLine {
    fn encode(&self) -> Json {
        Json::object([])
            .with("action", &Action(self.action))
            .with("path", &self.path)
            .with_optional("value", self.value.clone().map(AnyJson).as_ref())
    }
}

impl Record for FixLine {
    const EXPECTED: &'static str = "a step such as `{action: remove, path: model.sed}`";
    const EXAMPLE: &'static str = "{action: remove, path: model.sed}";
    const SCHEMA_NAME: Option<&'static str> = Some("FixLine");
    const DESCRIPTION: Option<&'static str> = Some(
        "One step of a fix. `set` writes `value` at `path`: over the value there, as a new key of its mapping, or as the next item of its list. `remove` takes the key or item at `path` out; later items move up.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let action = fields.required::<Action>("action");
        let path = fields.required("path");
        let value = fields.optional::<AnyJson>("value");
        crate::result::describe_all(
            fields,
            &[
                (
                    "action",
                    "`set`: write `value` at `path`, over what is there, as a new key or as the next item of a list. `remove`: take out what is there.",
                ),
                ("path", "Where, in the model."),
                ("value", "What to write; absent with `remove`."),
            ],
        );
        Some(Self {
            action: action?.0,
            path: path?,
            value: value?.map(|v| v.0),
        })
    }
}

/// Describes the keys of a [`Diagnostic`] that most lines share.
fn describe_line(fields: &mut Fields<'_, '_>) {
    crate::result::describe_all(
        fields,
        &[
            ("kind", "`error`, `warning` or `progress`."),
            (
                "type",
                "The stable word for this kind of line, such as `model.missing_field`; `taktsim describe <command>` lists those a command can print.",
            ),
            (
                "message",
                "One sentence for a person; its words may change in any release.",
            ),
            (
                "path",
                "Where it is: a path in the model, the checks file or the data file, or the argument it is about.",
            ),
            (
                "file",
                "The file it is in; `--set[0]` for the first `--set`. `path` is then the place in the model, by position; `--set` itself names a component by its id.",
            ),
            ("line", "The line in that file, from 1."),
            ("column", "The column in that file, from 1."),
            ("found", "What stands there."),
            ("allowed", "What may stand there."),
            ("time", "For a run that failed: the simulation time."),
            (
                "items_alive",
                "For some runs that failed, such as one that stalled: the units in the line at that time.",
            ),
            (
                "recent",
                "For a run that failed: the last events, oldest first.",
            ),
            ("store", "Where the run store is."),
            (
                "reused",
                "For run.store: whether every run counted came from the store. The runs that find a warm-up may still have been computed.",
            ),
            (
                "runs_reused",
                "For run.store: how many of the runs counted came from the store.",
            ),
            (
                "runs_kept",
                "For run.store: how many of the runs counted the store now holds.",
            ),
        ],
    );
}

/// One line of what goes to stderr: an error, a warning or a progress report.
///
/// `type_name` is a stable word in a namespace: `args.*`, `model.*`, `run.*`,
/// `store.*`, `io.*`, `internal.*`. An error of exit code 1 says what was found, what is
/// allowed and, where the loader has one, one valid example; an error of exit
/// code 2 says when and what happened last instead (ADR-0024 §9).
///
/// ```
/// use taktsim_model::{Encode, Format, decode_str};
/// use taktsim_run::Diagnostic;
///
/// let error = Diagnostic::error("run.no_seed", "this model draws random numbers and has no seed")
///     .at("model.seed")
///     .found("no seed")
///     .allowed("a seed from 0 to 9007199254740991")
///     .example("--seed 42");
/// assert_eq!(error.encode()["type"], "run.no_seed");
/// let back: Diagnostic = decode_str(&error.encode().to_string(), Format::Json)?;
/// assert_eq!(back, error);
/// # Ok::<(), taktsim_model::LoadErrors>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    /// Error, warning or progress.
    pub kind: DiagnosticKind,
    /// The stable word for this kind of line.
    pub type_name: String,
    /// One sentence for a person.
    pub message: String,
    /// A model path, or the flag or argument it concerns.
    pub path: Option<String>,
    /// The file it was found in; for the progress line of `taktsim view --save`, the page.
    pub file: Option<String>,
    /// The line in that file, from 1.
    pub line: Option<u64>,
    /// The column in that file, from 1.
    pub column: Option<u64>,
    /// What was found.
    pub found: Option<String>,
    /// What is allowed.
    pub allowed: Option<String>,
    /// A value that works at the path.
    pub example: Option<String>,
    /// The steps that remove the error where no value at its path does, applied in
    /// order; empty if it has none.
    pub fix: Vec<FixLine>,
    /// The simulation time, for a failed run.
    pub time: Option<SimDuration>,
    /// Items in the system, for a run that stalled.
    pub items_alive: Option<u64>,
    /// The last events, oldest first, for a failed run.
    pub recent: Vec<String>,
    /// Where the run store is, for a progress line or an error about what it holds.
    pub store: Option<String>,
    /// Where the page of `taktsim view` is, for its progress line.
    pub url: Option<String>,
    /// Whether every run was reused, for a progress line.
    pub reused: Option<bool>,
    /// How many of the runs counted came from the store without running, for a progress
    /// line.
    pub runs_reused: Option<u32>,
    /// How many of the runs counted the store holds, for a progress line: every one, or 0
    /// if none reached its end.
    pub runs_kept: Option<u32>,
    /// How far the readings reach across the time compared, for a
    /// `compare.beyond_readings` warning (ADR-0051).
    pub coverage: Option<Coverage>,
    /// Which value of a comparison it is about, for a `compare.*` warning of one.
    pub check: Option<CheckRef>,
}

impl Diagnostic {
    fn new(kind: DiagnosticKind, type_name: &str, message: impl Into<String>) -> Self {
        Self {
            kind,
            type_name: type_name.to_owned(),
            message: message.into(),
            path: None,
            file: None,
            line: None,
            column: None,
            found: None,
            allowed: None,
            example: None,
            fix: Vec::new(),
            time: None,
            items_alive: None,
            recent: Vec::new(),
            store: None,
            url: None,
            reused: None,
            runs_reused: None,
            runs_kept: None,
            coverage: None,
            check: None,
        }
    }

    /// An error of this type.
    ///
    /// ```
    /// let e = taktsim_run::Diagnostic::error("run.stalled", "items are left and no event");
    /// assert_eq!(e.type_name, "run.stalled");
    /// ```
    #[must_use]
    pub fn error(type_name: &str, message: impl Into<String>) -> Self {
        Self::new(DiagnosticKind::Error, type_name, message)
    }

    /// A warning of this type.
    ///
    /// ```
    /// use taktsim_run::{Diagnostic, DiagnosticKind};
    ///
    /// let w = Diagnostic::warning("run.seed_unused", "the seed is not used");
    /// assert_eq!(w.kind, DiagnosticKind::Warning);
    /// ```
    #[must_use]
    pub fn warning(type_name: &str, message: impl Into<String>) -> Self {
        Self::new(DiagnosticKind::Warning, type_name, message)
    }

    /// A progress line of this type.
    ///
    /// ```
    /// use taktsim_run::{Diagnostic, DiagnosticKind};
    ///
    /// let p = Diagnostic::progress("run.store", "using the store");
    /// assert_eq!(p.kind, DiagnosticKind::Progress);
    /// ```
    #[must_use]
    pub fn progress(type_name: &str, message: impl Into<String>) -> Self {
        Self::new(DiagnosticKind::Progress, type_name, message)
    }

    /// With the path it concerns.
    ///
    /// ```
    /// let e = taktsim_run::Diagnostic::error("run.x", "m").at("--seed");
    /// assert_eq!(e.path.as_deref(), Some("--seed"));
    /// ```
    #[must_use]
    pub fn at(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// With what was found.
    ///
    /// ```
    /// let e = taktsim_run::Diagnostic::error("run.x", "m").found("7");
    /// assert_eq!(e.found.as_deref(), Some("7"));
    /// ```
    #[must_use]
    pub fn found(mut self, found: impl Into<String>) -> Self {
        self.found = Some(found.into());
        self
    }

    /// With what is allowed.
    ///
    /// ```
    /// let e = taktsim_run::Diagnostic::error("run.x", "m").allowed("0 or 1");
    /// assert_eq!(e.allowed.as_deref(), Some("0 or 1"));
    /// ```
    #[must_use]
    pub fn allowed(mut self, allowed: impl Into<String>) -> Self {
        self.allowed = Some(allowed.into());
        self
    }

    /// With one valid value.
    ///
    /// ```
    /// let e = taktsim_run::Diagnostic::error("run.x", "m").example("1");
    /// assert_eq!(e.example.as_deref(), Some("1"));
    /// ```
    #[must_use]
    pub fn example(mut self, example: impl Into<String>) -> Self {
        self.example = Some(example.into());
        self
    }

    /// With one valid value, where there is one.
    pub(crate) fn example_if(self, example: Option<String>) -> Self {
        match example {
            Some(example) => self.example(example),
            None => self,
        }
    }

    /// With the simulation time.
    ///
    /// ```
    /// let e = taktsim_run::Diagnostic::error("run.x", "m").at_time("1h".parse()?);
    /// assert_eq!(e.time.map(|t| t.to_string()).as_deref(), Some("1h"));
    /// # Ok::<(), taktsim_units::UnitError>(())
    /// ```
    #[must_use]
    pub const fn at_time(mut self, time: SimTime) -> Self {
        self.time = Some(SimDuration::from_nanos(time.as_nanos()));
        self
    }
}

impl Encode for Diagnostic {
    fn encode(&self) -> Json {
        let recent = (!self.recent.is_empty()).then_some(&self.recent);
        Json::object([])
            .with("kind", &self.kind)
            .with("type", &self.type_name)
            .with("message", &self.message)
            .with_optional("path", self.path.as_ref())
            .with_optional("file", self.file.as_ref())
            .with_optional("line", self.line.as_ref())
            .with_optional("column", self.column.as_ref())
            .with_optional("found", self.found.as_ref())
            .with_optional("allowed", self.allowed.as_ref())
            .with_optional("example", self.example.as_ref())
            .with_optional("fix", (!self.fix.is_empty()).then_some(&self.fix))
            .with_optional("time", self.time.as_ref())
            .with_optional("items_alive", self.items_alive.as_ref())
            .with_optional("recent", recent)
            .with_optional("store", self.store.as_ref())
            .with_optional("url", self.url.as_ref())
            .with_optional("reused", self.reused.as_ref())
            .with_optional("runs_reused", self.runs_reused.as_ref())
            .with_optional("runs_kept", self.runs_kept.as_ref())
            .with_optional("coverage", self.coverage.as_ref())
            .with_optional("check", self.check.as_ref())
    }
}

impl Record for Diagnostic {
    const EXPECTED: &'static str = "a line such as `{kind: error, type: run.no_seed, message: …}`";
    const EXAMPLE: &'static str = "{kind: error, type: run.no_seed, message: no seed}";
    const SCHEMA_NAME: Option<&'static str> = Some("Diagnostic");
    const DESCRIPTION: Option<&'static str> =
        Some("One line of stderr with `--format json`: an error, a warning or a progress report.");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let kind = fields.required("kind");
        let type_name = fields.required("type");
        let message = fields.required("message");
        let path = fields.optional("path");
        let file = fields.optional("file");
        let line = fields.optional("line");
        let column = fields.optional("column");
        let found = fields.optional("found");
        let allowed = fields.optional("allowed");
        let example = fields.optional("example");
        let fix = fields.optional("fix");
        fields.describe_key(
            "example",
            "For a model's errors, a value in YAML, as in a model file (in a JSON file, text such as 42s needs quotes): written at `path`, it removes the error and causes no new one, though errors that could not be checked before may come to light.",
        );
        fields.describe_key(
            "fix",
            "Steps that remove the error, in order, where no value at `path` does. An error with neither `example` nor `fix` says in `allowed` what is needed.",
        );
        let time = fields.optional("time");
        let items_alive = fields.optional("items_alive");
        let recent = fields.optional("recent");
        let store = fields.optional("store");
        let url = fields.optional("url");
        fields.describe_key(
            "url",
            "For view.ready: the address of the page, on this machine only.",
        );
        let reused = fields.optional("reused");
        let runs_reused = fields.optional("runs_reused");
        let runs_kept = fields.optional("runs_kept");
        let coverage = fields.optional("coverage");
        fields.describe_key(
            "coverage",
            "For compare.beyond_readings: how far the readings reach across the time compared, and what to do next.",
        );
        describe_line(fields);
        let check = fields.optional("check");
        fields.describe_key(
            "check",
            "For a warning of `compare` about one value: its check, its row and its data.",
        );
        Some(Self {
            kind: kind?,
            type_name: type_name?,
            message: message?,
            path: path?,
            file: file?,
            line: line?,
            column: column?,
            found: found?,
            allowed: allowed?,
            example: example?,
            fix: fix?.unwrap_or_default(),
            time: time?,
            items_alive: items_alive?,
            recent: recent?.unwrap_or_default(),
            store: store?,
            url: url?,
            reused: reused?,
            runs_reused: runs_reused?,
            runs_kept: runs_kept?,
            coverage: coverage?,
            check: check?,
        })
    }
}

impl From<&LoadError> for Diagnostic {
    fn from(error: &LoadError) -> Self {
        let kind = error.kind();
        // The model file itself that cannot be read has no path inside it; an
        // included one is at its `include` entry.
        let path = if let Some(index) = error.override_index() {
            format!("--set[{index}]")
        } else if kind.is_io() && error.path().segments().is_empty() {
            "<model>".to_owned()
        } else {
            error.path().to_string()
        };
        let mut line = Self::error(kind.name(), kind.to_string()).at(path);
        line.file = error.file().map(str::to_owned);
        if let Some(at) = error.location() {
            line.line = Some(at.line() as u64);
            line.column = Some(at.column() as u64);
        }
        line.found = kind.found();
        line.allowed = kind.allowed();
        line.example = error.example();
        line.fix = error
            .fix()
            .map(|steps| steps.iter().map(FixLine::from).collect())
            .unwrap_or_default();
        line
    }
}

/// Why a failed command failed: one of the three things a caller acts on.
///
/// ```
/// use taktsim_run::FailureClass;
///
/// assert_ne!(FailureClass::Invalid, FailureClass::Io);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureClass {
    /// Invalid input: nothing ran (exit code 1).
    Invalid,
    /// The run failed: a broken invariant, an engine error, a differing trace
    /// (exit code 2).
    RunFailed,
    /// A file or the store cannot be read or written (exit code 7).
    Io,
    /// A bug in taktsim: an `internal.*` error (exit code 101, as the panic path of
    /// ADR-0007; ADR-0047 §4).
    Internal,
}

/// A failed command: what kind of failure, and every error found.
///
/// ```
/// use taktsim_run::{Diagnostic, Failure, FailureClass};
///
/// let failure = Failure::new(FailureClass::Invalid, vec![Diagnostic::error("run.no_seed", "no seed")]);
/// assert_eq!(failure.to_string(), "no seed");
/// ```
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{}", self.diagnostics.first().map_or("the command failed", |d| d.message.as_str()))]
pub struct Failure {
    /// What kind of failure.
    pub class: FailureClass,
    /// Every error found, in reading order.
    pub diagnostics: Vec<Diagnostic>,
}

impl Failure {
    /// A failure with these errors.
    ///
    /// ```
    /// use taktsim_run::{Failure, FailureClass};
    ///
    /// assert_eq!(Failure::new(FailureClass::Io, vec![]).class, FailureClass::Io);
    /// ```
    #[must_use]
    pub const fn new(class: FailureClass, diagnostics: Vec<Diagnostic>) -> Self {
        Self { class, diagnostics }
    }

    pub(crate) fn one(class: FailureClass, diagnostic: Diagnostic) -> Self {
        Self::new(class, vec![diagnostic])
    }

    /// Every error of a model that did not load. A file that cannot be read is
    /// an I/O failure; everything else is invalid input.
    pub(crate) fn from_load(errors: &LoadErrors) -> Self {
        let class = if errors.iter().any(|e| e.kind().is_io()) {
            FailureClass::Io
        } else {
            FailureClass::Invalid
        };
        Self::new(class, errors.iter().map(Diagnostic::from).collect())
    }
}

/// The path of the component called `id`, if `document` has one.
pub(crate) fn component_path(document: &Document, id: &str) -> Option<String> {
    document
        .components()
        .iter()
        .find(|c| c.id() == id)
        .map(|c| c.path().to_string())
}

/// The line of a run error: its type, the component's path, the time and the last
/// events. There is no example of a valid value for a broken invariant
/// (ADR-0024 §9).
pub(crate) fn from_run_error(error: &RunError, document: &Document) -> Diagnostic {
    let (type_name, component, time, recent): (&str, &str, SimTime, &[RecentEvent]) = match error {
        RunError::Component {
            component,
            time,
            recent,
            ..
        } => ("run.component_failed", component, *time, recent),
        RunError::Invariant {
            component,
            time,
            recent,
            ..
        } => ("run.invariant_violated", component, *time, recent),
        RunError::Conservation {
            component,
            time,
            recent,
            ..
        } => ("run.conservation_violated", component, *time, recent),
        RunError::NotReceived {
            component,
            time,
            recent,
            ..
        } => ("run.item_not_received", component, *time, recent),
        RunError::AlreadyFailed | RunError::HorizonInPast { .. } => {
            return Diagnostic::error("run.engine", error.to_string());
        }
        // A variant of a later engine.
        _ => return Diagnostic::error("run.failed", error.to_string()),
    };
    let mut line = Diagnostic::error(type_name, error.to_string()).at_time(time);
    line.path = component_path(document, component);
    line.recent = recent.iter().map(ToString::to_string).collect();
    line
}

//! `taktsim view`: shows a model in the browser and follows its files (ADR-0063). It
//! joins what `taktsim-run` does (read a model, run it, record the run) with a small
//! server for one page; nothing is calculated here.
//!
//! Three kinds of thread: this one looks at the files and loads the model, one runs it,
//! and one answers each connection. They meet in [`Shown`].

mod day;
mod fit;
mod focus;
mod focused;
mod http;
mod layout;
mod page;
mod saved;
mod say;
mod server;
mod shapes;
mod shown;
mod watch;

use std::collections::{BTreeMap, BTreeSet};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use taktsim_components::{Flow, Registry};
use taktsim_model::{Encode, Json, Model, ModelHash};
use taktsim_run::{
    Diagnostic, Failure, FailureClass, OpenedModel, Recorder, RecordingRequest, ResultDocument,
    RunId, Store, StoredRun, UnstoredRequest, model_warnings, open_stored_run, read_model,
    run_unstored,
};
use taktsim_units::SimDuration;

use self::fit::Fit;
use self::focus::past_the_end;
use self::layout::LayoutFile;
use self::say::Voice;
use self::shapes::ShapesFile;
use self::shown::{Aside, Contents, Kind, Shown, Source};
use self::watch::Watch;
use crate::args::{Format, ViewArgs};
use crate::{INTERNAL, fail, open_store, print, registry, signal};

pub(crate) use self::day::show_day;
pub(crate) use self::focus::focus;
pub(crate) use self::focused::{VIEW_FOCUS_FORMAT, view_focus_schema};
pub(crate) use self::server::USUAL_PORT;

/// How often the files are looked at. A change is read after two looks alike, so within
/// 0.2 s of the 1 s that the page has to show it (D3).
const LOOK: Duration = Duration::from_millis(100);
/// The largest recording kept in memory. Six weeks of the brick line take 104 MB.
const MAX_RECORDING: usize = 512 * MIB;
const MIB: usize = 1024 * 1024;
/// The metrics of a result that the page shows, by the word before their parenthesis
/// (`viewer/src/result.ts` reads them).
const SHOWN: [&str; 10] = [
    "order_on_time",
    "order_on_time_in_full",
    "order_lateness",
    "order_completion",
    "order_scrapped",
    "oee",
    "stop_share",
    "stops",
    "stop_length",
    "lead_time",
];
/// What a row per shift shows if the model declares nothing to observe, as the text of `run`.
const PER_SHIFT: &str = "throughput";

/// Shows the model until a signal comes. A model with errors is shown as its errors; only
/// one that cannot be read at all ends the command.
pub(crate) fn view(model: &Path, args: &ViewArgs, format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => Arc::new(registry),
        Err(code) => return code,
    };
    let overrides = match taktsim_run::parse_sets(&args.set) {
        Ok(overrides) => overrides,
        Err(failure) => return fail(&failure, format),
    };
    let fit = match Fit::read(args.fit.as_deref()) {
        Ok(fit) => fit.map(Arc::new),
        Err(failure) => return fail(&failure, format),
    };
    let mut watch = Watch::default();
    let began = watch.before_reading();
    let opened = read_model(&registry, model, &overrides);
    if let Err(failure) = &opened.model
        && (args.save.is_some() || !can_load_later(model))
    {
        return fail(failure, format);
    }
    if let Ok(loaded) = &opened.model
        && let Err(failure) = within(args.at, loaded.document().experiment().horizon())
    {
        return fail(&failure, format);
    }
    if let (Some(fit), Ok(loaded)) = (&fit, &opened.model)
        && let Err(failure) = fit.check(loaded, &file_name(model))
    {
        return fail(&failure, format);
    }
    if let (Some(page), Ok(loaded)) = (&args.save, &opened.model) {
        return saved::of_model(page, model, loaded, (registry, fit), args.at, format)
            .unwrap_or_else(|failure| fail(&failure, format));
    }
    let file = file_name(model);
    let layout = Arc::new(LayoutFile::beside(model));
    let serving = match Place::find(args.port) {
        Ok(place) => Serving::start(
            &file,
            place,
            Side::of(&layout),
            (args, Purpose::Follows),
            format,
        ),
        Err(failure) => return fail(&failure, format),
    };
    let mut follower = Follower {
        registry,
        fit,
        file,
        shown: Arc::clone(&serving.shown),
        voice: serving.voice.clone(),
        limit: MAX_RECORDING,
        newest: None,
        threads: Vec::new(),
        number: 0,
        broken: false,
        said: Vec::new(),
        warned: None,
    };
    let mut shapes = ShapesFile::beside(model);
    shapes.look(&serving.shown, &serving.voice);
    layout.look(&serving.shown, &serving.voice);
    follower.take(&mut watch, opened, began);
    serving.go_on(args, format, || {
        shapes.look(&serving.shown, &serving.voice);
        layout.look(&serving.shown, &serving.voice);
        if watch.changed() {
            let began = watch.before_reading();
            let opened = read_model(&follower.registry, model, &overrides);
            follower.take(&mut watch, opened, began);
        }
        !have_panicked(&mut follower.threads)
    })
}

/// Shows the stored run `id` until a signal comes.
pub(crate) fn view_stored(id: &RunId, args: &ViewArgs, format: Format) -> u8 {
    let registry = match registry(format) {
        Ok(registry) => registry,
        Err(code) => return code,
    };
    let opened = open_store(args.store.as_deref())
        .and_then(|store| Stored::open(registry, &store, id))
        .map_err(at_run)
        .and_then(|stored| within(args.at, stored.run.lasted()).map(|()| stored))
        .and_then(|stored| stored.fitted(args.fit.as_deref()));
    let shown = opened.and_then(|stored| match &args.save {
        Some(page) => saved::of_run(page, stored, args.at, format),
        None => Ok(stored.show(Place::find(args.port)?, None, args, format)),
    });
    shown.unwrap_or_else(|failure| fail(&failure, format))
}

/// A stored run that can be shown.
pub(crate) struct Stored {
    registry: Arc<Registry<Flow>>,
    name: String,
    run: StoredRun<Flow>,
    /// How well its line fits measured data, if that was asked for.
    fit: Option<Arc<Fit>>,
}

impl Stored {
    /// Opens the run `id`, or says why it cannot be shown, such as that it has no trace.
    pub(crate) fn open(
        registry: Registry<Flow>,
        store: &Store,
        id: &RunId,
    ) -> Result<Self, Failure> {
        let registry = Arc::new(registry);
        let run = open_stored_run(&registry, store, id)?;
        Ok(Self {
            registry,
            name: id.to_string(),
            run,
            fit: None,
        })
    }

    /// With the document on its fit at `path`, if there is one.
    fn fitted(mut self, path: Option<&Path>) -> Result<Self, Failure> {
        if let Some(fit) = Fit::read(path)? {
            fit.check(self.run.model(), &self.name)?;
            self.fit = Some(Arc::new(fit));
        }
        Ok(self)
    }

    /// Shows it until a signal comes; with the document of `explain` if there is one, which
    /// is about this run.
    pub(crate) fn show(
        self,
        place: Place,
        explained: Option<&str>,
        args: &ViewArgs,
        format: Format,
    ) -> u8 {
        let Self {
            registry,
            name,
            run,
            fit,
        } = self;
        let serving = Serving::start(
            &name,
            place,
            Side::default(),
            (args, Purpose::Stored),
            format,
        );
        let warnings = placeless(model_warnings(run.model()));
        if let Some(document) = explained {
            serving.shown.says(Aside::Explained, document.as_bytes());
        } else {
            serving.voice.say(&warnings);
        }
        let payload = said_of(&name, "warnings", &warnings);
        serving.shown.says(Aside::Warnings, &payload);
        let cancel = Arc::new(AtomicBool::new(false));
        serving.shown.loaded(1, Arc::clone(&cancel));
        let recording = Recording {
            registry,
            number: 1,
            name,
            fit,
            day: None,
            purpose: Purpose::Stored,
            shown: Arc::clone(&serving.shown),
            cancel,
            refused: Arc::new(AtomicBool::new(false)),
            voice: serving.voice.clone(),
            limit: MAX_RECORDING,
        };
        // Whoever looks at the page hears there why a run failed.
        let mut threads = vec![std::thread::spawn(move || {
            let _ = recording.play(run);
        })];
        serving.go_on(args, format, || !have_panicked(&mut threads))
    }
}

/// Warnings without the file, the line and the column they are in: of a page that names no
/// file, as that of a stored run, whose model is kept in another form than it was written.
fn placeless(mut warnings: Vec<Diagnostic>) -> Vec<Diagnostic> {
    for line in &mut warnings {
        (line.file, line.line, line.column) = (None, None, None);
    }
    warnings
}

/// The errors of a stored run, at the argument that named it here.
fn at_run(mut failure: Failure) -> Failure {
    for line in &mut failure.diagnostics {
        if line.path.as_deref() == Some("<run-id>") {
            line.path = Some("--run".to_owned());
        }
    }
    failure
}

/// The page can open only at a moment that the run has.
fn within(at: Option<SimDuration>, lasts: SimDuration) -> Result<(), Failure> {
    match at {
        Some(at) if at > lasts => Err(past_the_end(at, lasts)),
        Some(_) | None => Ok(()),
    }
}

/// Where a page will be: a port of this machine, which nobody else can take any more.
pub(crate) struct Place {
    listener: TcpListener,
    port: u16,
}

impl Place {
    /// Takes `port`, or without one the usual or any free one.
    pub(crate) fn find(port: Option<u16>) -> Result<Self, Failure> {
        let (listener, port) = server::listen(port).map_err(|error| no_port(port, &error))?;
        Ok(Self { listener, port })
    }
}

/// The server of one `taktsim view`, which goes on until the process ends.
struct Serving {
    /// What is shown, for a person.
    name: String,
    url: String,
    shown: Arc<Shown>,
    voice: Voice,
    /// What the page is for.
    purpose: Purpose,
    stop: Option<&'static AtomicBool>,
}

/// What the page may ask for beside the recording.
#[derive(Default)]
struct Side {
    layout: Option<Arc<LayoutFile>>,
    without: Option<Arc<day::Wishes>>,
}

impl Side {
    /// Only the layout file.
    fn of(layout: &Arc<LayoutFile>) -> Self {
        Self {
            layout: Some(Arc::clone(layout)),
            without: None,
        }
    }
}

impl Serving {
    /// Starts it. The first page opens at the moment that `args` name.
    fn start(
        name: &str,
        place: Place,
        side: Side,
        (args, purpose): (&ViewArgs, Purpose),
        format: Format,
    ) -> Self {
        let Place { listener, port } = place;
        let voice = Voice::new(std::io::stderr(), format);
        let stop = heed_signals(&voice);
        let shown = Arc::new(Shown::new(&errors(name, &[])));
        if let Some(at) = args.at {
            shown.open_at(at.as_secs_f64(), focus::wish(None, Some(at)).as_bytes());
        }
        let pages = Arc::clone(&shown);
        let desk = server::Desk {
            layout: side.layout.map(|layout| (layout, voice.clone())),
            without: side.without,
        };
        std::thread::spawn(move || server::serve(&listener, port, &pages, &desk));
        Self {
            name: name.to_owned(),
            url: format!("http://127.0.0.1:{port}/"),
            shown,
            voice,
            purpose,
            stop,
        }
    }

    /// Says where the page is and opens it; then `look`s again and again, until a signal
    /// comes or that finds a bug and says `false`. The exit code.
    fn go_on(&self, args: &ViewArgs, format: Format, mut look: impl FnMut() -> bool) -> u8 {
        let said = self.say_where(format);
        if said != 0 {
            self.voice.finish();
            return said;
        }
        if !args.no_open {
            open_browser(&self.url);
        }
        let mut code = 0;
        while code == 0 && !self.stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
            std::thread::sleep(LOOK);
            if !look() {
                code = INTERNAL;
            }
        }
        self.voice.finish();
        code
    }

    /// Says where the page is: on stdout for a person, as a progress line for a program.
    fn say_where(&self, format: Format) -> u8 {
        let (what, follows) = match self.purpose {
            Purpose::Follows => ("", "The page follows the file. "),
            Purpose::Stored | Purpose::Saved => ("Run ", ""),
            Purpose::Day => ("", ""),
        };
        let where_it_is = format!("{what}{} is shown at {}", self.name, self.url);
        if format.is_json() {
            let mut line = Diagnostic::progress("view.ready", where_it_is);
            line.url = Some(self.url.clone());
            self.voice.say_surely(&line);
            return 0;
        }
        print(
            &format!("{where_it_is}\n{follows}Ctrl+C ends it.\n"),
            format,
        )
    }
}

/// From now on a signal only sets this flag; `None`, with a warning, if that cannot be done.
fn heed_signals(voice: &Voice) -> Option<&'static AtomicBool> {
    match signal::install() {
        Ok(flag) => Some(flag),
        Err(error) => {
            let line = Diagnostic::warning(
                "run.no_signal_handler",
                format!("a signal will stop the process at once: {error}"),
            );
            voice.say(&[line]);
            None
        }
    }
}

/// Whether a thread that is over hit a bug: it ended by the invariant-violation path
/// (ADR-0007).
fn have_panicked(threads: &mut Vec<JoinHandle<()>>) -> bool {
    let over = threads.extract_if(.., |thread| thread.is_finished());
    over.map(JoinHandle::join).any(|end| end.is_err())
}

/// Whether an edit can make the file at `path` load: it is there, and named as a model.
fn can_load_later(path: &Path) -> bool {
    path.is_file() && taktsim_model::Format::from_path(path).is_some()
}

/// The name to show: the file's, without its directory.
fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn no_port(port: Option<u16>, error: &std::io::Error) -> Failure {
    let asked = port.map_or_else(|| "any port".to_owned(), |port| format!("port {port}"));
    let mut line = Diagnostic::error("view.port", format!("cannot listen on {asked}: {error}"))
        .at("--port")
        .found(error.kind().to_string())
        .allowed("a free port of this machine, or no `--port` for any");
    if let Some(port) = port {
        line = line.example(if port == 8301 { "8302" } else { "8301" });
    }
    Failure::new(FailureClass::Io, vec![line])
}

/// Asks the system to open `url` in the person's browser. If it cannot, the address is on
/// the terminal.
fn open_browser(url: &str) {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        // Without a desktop, `xdg-open` would start a browser in this terminal.
        if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
            return;
        }
        Command::new("xdg-open")
    };
    // Ctrl+C in a terminal reaches the whole group of the program: the person's browser is
    // not to end with this one.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let started = command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(mut browser) = started {
        std::thread::spawn(move || browser.wait());
    }
}

/// Turns each version of the model into what the pages show.
struct Follower {
    registry: Arc<Registry<Flow>>,
    /// How well the line fits measured data, if that was asked for.
    fit: Option<Arc<Fit>>,
    file: String,
    shown: Arc<Shown>,
    voice: Voice,
    /// The largest recording kept in memory.
    limit: usize,
    newest: Option<Newest>,
    /// The runs that may still go on.
    threads: Vec<JoinHandle<()>>,
    /// The number of the newest recording.
    number: u32,
    /// Whether the last version did not load.
    broken: bool,
    /// The errors of the last version, if it did not load.
    said: Vec<Diagnostic>,
    /// The warnings the pages were told of last; `None` before the first version.
    warned: Option<Vec<Diagnostic>>,
}

/// The last version that loaded.
struct Newest {
    model: ModelHash,
    /// Whether it turned out to be one that cannot be run.
    refused: Arc<AtomicBool>,
}

impl Follower {
    /// Takes a version of the model that was read from `began` on: a new recording if it
    /// loads and says something else, its errors if it does not load.
    fn take(&mut self, watch: &mut Watch, opened: OpenedModel, began: SystemTime) {
        watch.after_reading(&opened.files, began);
        match opened.model {
            Ok(model) => {
                self.warn(model_warnings(&model));
                // One that cannot be run says so again: nothing of it is shown.
                let same = self.newest.as_ref().is_some_and(|newest| {
                    newest.model == model.hash() && !newest.refused.load(Ordering::Relaxed)
                });
                if !same {
                    self.record(model);
                } else if self.broken {
                    self.shown.mended();
                }
                self.broken = false;
                self.said.clear();
            }
            Err(failure) => {
                if !watch.repeats() || failure.diagnostics != self.said {
                    self.voice.say(&failure.diagnostics);
                    self.shown.broken(&errors(&self.file, &failure.diagnostics));
                    self.said = failure.diagnostics;
                }
                self.warn(Vec::new());
                self.broken = true;
            }
        }
    }

    /// Says what the file warns of as it is now, if that is new: an edit can move a warning
    /// to another line and change nothing else. One that does not load warns of nothing, as
    /// for `validate`.
    fn warn(&mut self, warnings: Vec<Diagnostic>) {
        if self.warned.as_ref() == Some(&warnings) {
            return;
        }
        self.voice.say(&warnings);
        let payload = said_of(&self.file, "warnings", &warnings);
        self.shown.says(Aside::Warnings, &payload);
        self.warned = Some(warnings);
    }

    /// Starts a run of `model`, on a thread of its own. The one that is shown is cut once
    /// the new recording begins.
    fn record(&mut self, model: Model) {
        self.number += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let refused = Arc::new(AtomicBool::new(false));
        let recording = Recording {
            registry: Arc::clone(&self.registry),
            number: self.number,
            name: self.file.clone(),
            fit: self.fit.clone(),
            day: None,
            purpose: Purpose::Follows,
            shown: Arc::clone(&self.shown),
            cancel: Arc::clone(&cancel),
            refused: Arc::clone(&refused),
            voice: self.voice.clone(),
            limit: self.limit,
        };
        self.shown.loaded(self.number, cancel);
        self.newest = Some(Newest {
            model: model.hash(),
            refused,
        });
        // Whoever looks at the page hears there why a run failed.
        self.threads.push(std::thread::spawn(move || {
            let _ = recording.make(&model);
        }));
    }
}

/// The payload of an errors frame.
fn errors(file: &str, errors: &[Diagnostic]) -> Vec<u8> {
    said_of(file, "errors", errors)
}

/// The payload of a frame that says these `lines` of `file`, under the name `what`.
fn said_of(file: &str, what: &'static str, lines: &[Diagnostic]) -> Vec<u8> {
    let lines = lines.iter().map(Encode::encode).collect();
    Json::object([])
        .with("file", &file)
        .with(what, &Encoded(Json::Array(lines)))
        .to_string()
        .into_bytes()
}

/// JSON that is encoded already.
struct Encoded(Json);

impl Encode for Encoded {
    fn encode(&self) -> Json {
        self.0.clone()
    }
}

/// What a recording is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Purpose {
    /// A page that follows the file of the recording's name.
    Follows,
    /// A page that shows a stored run.
    Stored,
    /// A page that is saved once the run is over.
    Saved,
    /// A page that shows a day with its stops.
    Day,
}

/// A run to record.
struct Recording {
    registry: Arc<Registry<Flow>>,
    number: u32,
    /// What is shown, for a person: the file's name, or the run's id.
    name: String,
    /// How well a line fits measured data, if that was asked for.
    fit: Option<Arc<Fit>>,
    /// What each stop of the day cost that it shows.
    day: Option<Vec<u8>>,
    purpose: Purpose,
    shown: Arc<Shown>,
    cancel: Arc<AtomicBool>,
    refused: Arc<AtomicBool>,
    voice: Voice,
    limit: usize,
}

impl Recording {
    /// Runs `model` and records it.
    fn make(&self, model: &Model) -> Result<(), FailureClass> {
        self.make_with(model, None)
    }

    /// The same with a seed that is not the model's.
    fn make_with(&self, model: &Model, seed: Option<u64>) -> Result<(), FailureClass> {
        let horizon = model.document().experiment().horizon();
        self.record(model, (seed, horizon), |recorder| {
            let request = UnstoredRequest {
                seed,
                cancel: Some(&self.cancel),
                ..UnstoredRequest::default()
            };
            run_unstored(&self.registry, model, &request, recorder)
        })
    }

    /// Records a run of the store.
    fn play(&self, run: StoredRun<Flow>) -> Result<(), FailureClass> {
        let (model, about) = (run.model().clone(), (run.seed(), run.lasted()));
        self.record(&model, about, |recorder| {
            let played = run.play(recorder, Some(&self.cancel));
            played.map_err(at_run)
        })
    }

    /// Hands each part of the recording of a run to the pages as it is done. It begins with
    /// its first block, so that a model that cannot be run at all leaves the last one in
    /// place. `about` is the seed if not the model's, and how long the run lasts. Why a run
    /// failed is said here; its class is returned.
    fn record(
        &self,
        model: &Model,
        about: (Option<u64>, SimDuration),
        run: impl FnOnce(&mut Recorder<'_, Flow>) -> Result<ResultDocument, Failure>,
    ) -> Result<(), FailureClass> {
        let file = (self.purpose == Purpose::Follows).then_some(&*self.name);
        let (seed, lasts) = about;
        let too_long = AtomicBool::new(false);
        let header = OnceLock::<Vec<u8>>::new();
        let begin = || {
            if let Some(header) = header.get() {
                let document = model.document();
                let ids = document.components().iter().map(|c| c.id().to_owned());
                let contents = Contents {
                    components: ids.collect(),
                    lasts: lasts.as_secs_f64(),
                    source: match self.purpose {
                        Purpose::Follows | Purpose::Day => Source {
                            file: Some(self.name.clone()),
                            run: None,
                        },
                        Purpose::Stored | Purpose::Saved => Source {
                            file: None,
                            run: Some(self.name.clone()),
                        },
                    },
                };
                self.shown.begin(self.number, header, contents);
                if let Some(fit) = &self.fit {
                    self.shown.add(self.number, Kind::Fit, &fit.beside(model));
                }
                if let Some(day) = &self.day {
                    self.shown.add(self.number, Kind::Stops, day);
                }
            }
        };
        let first = Once::new();
        let give = Box::new(|block: Vec<u8>| {
            first.call_once(begin);
            let size = self.shown.add(self.number, Kind::Block, &block);
            if size.is_some_and(|size| size > self.limit) {
                too_long.store(true, Ordering::Relaxed);
                self.cancel.store(true, Ordering::Relaxed);
            }
        });
        let request = RecordingRequest {
            number: self.number,
            file,
            seed,
        };
        let mut recorder = Recorder::new(&self.registry, model, &request, give);
        let _ = header.set(recorder.header().to_vec());
        let mut outcome = run(&mut recorder);
        if too_long.load(Ordering::Relaxed) {
            outcome = Err(recording_too_long(self.purpose, self.limit));
        } else if self.cancel.load(Ordering::Relaxed) {
            // A newer version is shown.
            return Ok(());
        }
        if let Err(failure) = &outcome
            && failure.class == FailureClass::Invalid
        {
            self.refused.store(true, Ordering::Relaxed);
            self.voice.say(&failure.diagnostics);
            self.shown
                .refused(self.number, &errors(&self.name, &failure.diagnostics));
            return Err(failure.class);
        }
        let mut end = recorder.finish(outcome.as_ref());
        first.call_once(begin);
        let said = std::str::from_utf8(&end).ok().and_then(focus::json);
        let lasted = said.as_ref().and_then(|end| end["time"].as_f64());
        if self.purpose == Purpose::Saved
            && let Some(Json::Object(mut said)) = said
        {
            // The whole result can be many times as large as the run.
            if let Some(result) = said.get_mut("result") {
                *result = shown_part(result);
            }
            end = Json::Object(said).to_string().into_bytes();
        }
        self.shown.end(self.number, &end, lasted.unwrap_or(0.0));
        if let Err(failure) = &outcome {
            self.voice.say(&failure.diagnostics);
            self.shown
                .failed(self.number, &errors(&self.name, &failure.diagnostics));
        }
        outcome.map(drop).map_err(|failure| failure.class)
    }
}

/// What of a result the page shows, and a saved page keeps, each part as it is: the metrics
/// named in [`SHOWN`]; of each shift only what its row shows, which is what the model
/// declares or else [`PER_SHIFT`]; and what says what the numbers are about.
fn shown_part(result: &Json) -> Json {
    fn listed(of: &Json) -> &[Json] {
        of.as_array().unwrap_or_default()
    }
    let name = |metric: &Json| metric["name"].as_str().unwrap_or_default().to_owned();
    let word = |metric: &Json| {
        let name = name(metric);
        name.split('(').next().unwrap_or_default().to_owned()
    };
    let metrics = listed(&result["metrics"]);
    let shifts = listed(&result["shifts"]);
    // No shift has the orders, so a model that declares only them shows `PER_SHIFT` too.
    let declared = |metric: &Json| {
        !listed(&metric["observables"]).is_empty() && !word(metric).starts_with("order_")
    };
    let any_declared = metrics.iter().any(declared);
    let in_rows = |metric: &&Json| {
        if any_declared {
            declared(metric)
        } else {
            !shifts.is_empty() && word(metric) == PER_SHIFT
        }
    };
    let rows: BTreeSet<String> = metrics.iter().filter(in_rows).map(name).collect();
    let shown = metrics
        .iter()
        .filter(|metric| SHOWN.contains(&&*word(metric)) || rows.contains(&name(metric)));
    let of_shifts = shifts.iter().map(|shift| {
        let of_rows = listed(&shift["metrics"])
            .iter()
            .filter(|metric| rows.contains(&name(metric)));
        let mut kept = shift.as_object().cloned().unwrap_or_default();
        kept.insert(
            "metrics".to_owned(),
            Json::Array(of_rows.cloned().collect()),
        );
        Json::Object(kept)
    });
    let shown = Json::Array(shown.cloned().collect());
    let mut kept = BTreeMap::from([("metrics".to_owned(), shown)]);
    if !shifts.is_empty() {
        kept.insert("shifts".to_owned(), Json::Array(of_shifts.collect()));
    }
    for key in ["unreported", "warm_up"] {
        if result[key] != Json::Null {
            kept.insert(key.to_owned(), result[key].clone());
        }
    }
    Json::Object(kept)
}

fn recording_too_long(purpose: Purpose, limit: usize) -> Failure {
    let shorter = (
        "experiment.horizon",
        "a run whose recording fits, such as one with a shorter horizon",
    );
    let (what, (at, allowed)) = match purpose {
        Purpose::Follows | Purpose::Stored => ("the run is shown up to here", shorter),
        Purpose::Saved => ("no page is saved", shorter),
        // The horizon is not the model's: the run goes on to the end of the day.
        Purpose::Day => (
            "the run to the day is shown up to here",
            (
                "experiment.start",
                "a run whose recording fits, such as one with a later `experiment.start`, nearer to the day",
            ),
        ),
    };
    let line = Diagnostic::error(
        "view.recording_too_long",
        format!(
            "{what}: the run's recording has reached {} MiB",
            limit / MIB
        ),
    )
    .at(at)
    .allowed(allowed);
    Failure::new(FailureClass::RunFailed, vec![line])
}

#[cfg(test)]
mod tests {
    use taktsim_model::Loader;

    use super::*;

    /// A recording that reaches the limit is cut there and says so, after its end.
    #[test]
    fn a_recording_that_grows_too_long_is_cut() {
        let registry = Arc::new(taktsim_components::standard().unwrap());
        let text = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 9000d}\n\
            components: [{id: in, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: out, type: Sink}]\n\
            flow: [[in, cut, out]]\n";
        let model = Loader::new(registry.catalog())
            .load_str(text, taktsim_model::Format::Yaml)
            .unwrap();
        let shown = Arc::new(Shown::new(b""));
        let recording = Recording {
            registry,
            number: 1,
            name: "line.yaml".to_owned(),
            fit: None,
            day: None,
            purpose: Purpose::Follows,
            shown: Arc::clone(&shown),
            cancel: Arc::new(AtomicBool::new(false)),
            refused: Arc::new(AtomicBool::new(false)),
            voice: Voice::new(std::io::sink(), Format::Text),
            limit: MIB,
        };
        shown.loaded(1, Arc::clone(&recording.cancel));
        assert_eq!(recording.make(&model), Err(FailureClass::RunFailed));
        let mut page = shown.open();
        let frames: Vec<_> = std::iter::from_fn(|| page.next(Duration::ZERO)).collect();
        let size: usize = frames.iter().map(|frame| frame.len()).sum();
        assert!((MIB..2 * MIB).contains(&size), "{size}");
        let [.., end, errors] = frames.as_slice() else {
            panic!("{} frames", frames.len())
        };
        assert_eq!((end[4], errors[4]), (2, 3));
        let said = String::from_utf8(errors[5..].to_vec()).unwrap();
        assert!(said.contains("view.recording_too_long"), "{said}");
        // The horizon of a day is not the model's to change.
        let of = |purpose| recording_too_long(purpose, MIB).diagnostics[0].path.clone();
        assert_eq!(of(Purpose::Follows).as_deref(), Some("experiment.horizon"));
        assert_eq!(of(Purpose::Day).as_deref(), Some("experiment.start"));
    }
}

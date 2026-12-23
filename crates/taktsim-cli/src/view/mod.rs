//! `taktsim view`: shows a model in the browser and follows its files (ADR-0063). It
//! joins what `taktsim-run` does (read a model, run it, record the run) with a small
//! server for one page; nothing is calculated here.
//!
//! Three kinds of thread: this one looks at the files and loads the model, one runs it,
//! and one answers each connection. They meet in [`Shown`].

mod focus;
mod focused;
mod http;
mod page;
mod say;
mod server;
mod shown;
mod watch;

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use taktsim_components::{Flow, Registry};
use taktsim_model::{Encode, Json, Model, ModelHash};
use taktsim_run::{
    Diagnostic, Failure, FailureClass, OpenedModel, Recorder, RecordingRequest, UnstoredRequest,
    read_model, run_unstored,
};

use self::say::Voice;
use self::shown::{Contents, Kind, Shown};
use self::watch::Watch;
use crate::args::{Format, ViewArgs};
use crate::{INTERNAL, fail, print, registry, signal};

pub(crate) use self::focus::focus;
pub(crate) use self::focused::{VIEW_FOCUS_FORMAT, view_focus_schema};
pub(crate) use self::server::USUAL_PORT;

/// How often the files are looked at. A change is read after two looks alike, so within
/// 0.2 s of the 1 s that the page has to show it (D3).
const LOOK: Duration = Duration::from_millis(100);
/// The largest recording kept in memory. Six weeks of the brick line take 104 MB.
const MAX_RECORDING: usize = 512 * MIB;
const MIB: usize = 1024 * 1024;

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
    let mut watch = Watch::default();
    let began = watch.before_reading();
    let opened = read_model(&registry, model, &overrides);
    if let Err(failure) = &opened.model
        && !can_load_later(model)
    {
        return fail(failure, format);
    }
    let (listener, port) = match server::listen(args.port) {
        Ok(listening) => listening,
        Err(error) => return fail(&no_port(args.port, &error), format),
    };
    let voice = Voice::new(std::io::stderr(), format);
    let stop = match signal::install() {
        Ok(flag) => Some(flag),
        Err(error) => {
            let line = Diagnostic::warning(
                "run.no_signal_handler",
                format!("a signal will stop the process at once: {error}"),
            );
            voice.say(&[line]);
            None
        }
    };
    let shown = Arc::new(Shown::new(&errors(&file_name(model), &[])));
    let pages = Arc::clone(&shown);
    std::thread::spawn(move || server::serve(&listener, port, &pages));
    let mut follower = Follower {
        registry,
        file: file_name(model),
        shown,
        voice,
        limit: MAX_RECORDING,
        newest: None,
        threads: Vec::new(),
        number: 0,
        broken: false,
        said: Vec::new(),
    };
    follower.take(&mut watch, opened, began);
    let url = format!("http://127.0.0.1:{port}/");
    let said = say_where(&follower.file, &url, &follower.voice, format);
    if said != 0 {
        follower.voice.finish();
        return said;
    }
    if !args.no_open {
        open_browser(&url);
    }
    while !stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
        std::thread::sleep(LOOK);
        if watch.changed() {
            let began = watch.before_reading();
            let opened = read_model(&follower.registry, model, &overrides);
            follower.take(&mut watch, opened, began);
        }
        if follower.has_panicked() {
            follower.voice.finish();
            return INTERNAL;
        }
    }
    follower.voice.finish();
    0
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

/// Says where the page is: on stdout for a person, as a progress line for a program.
fn say_where(file: &str, url: &str, voice: &Voice, format: Format) -> u8 {
    if format.is_json() {
        let mut line = Diagnostic::progress("view.ready", format!("{file} is shown at {url}"));
        line.url = Some(url.to_owned());
        voice.say_surely(&line);
        return 0;
    }
    print(
        &format!("{file} is shown at {url}\nThe page follows the file. Ctrl+C ends it.\n"),
        format,
    )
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
                self.broken = true;
            }
        }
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
            file: self.file.clone(),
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
        self.threads
            .push(std::thread::spawn(move || recording.make(&model)));
    }

    /// Whether a run hit a bug: its thread ended by the invariant-violation path
    /// (ADR-0007).
    fn has_panicked(&mut self) -> bool {
        let over = self.threads.extract_if(.., |thread| thread.is_finished());
        over.map(JoinHandle::join).any(|end| end.is_err())
    }
}

/// The payload of an errors frame.
fn errors(file: &str, errors: &[Diagnostic]) -> Vec<u8> {
    let errors = errors.iter().map(Encode::encode).collect();
    Json::object([])
        .with("file", &file)
        .with("errors", &Encoded(Json::Array(errors)))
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

/// A run to record.
struct Recording {
    registry: Arc<Registry<Flow>>,
    number: u32,
    file: String,
    shown: Arc<Shown>,
    cancel: Arc<AtomicBool>,
    refused: Arc<AtomicBool>,
    voice: Voice,
    limit: usize,
}

impl Recording {
    /// Runs `model` and hands each part of its recording to the pages as it is done. The
    /// recording begins with its first block, so that a model that cannot be run at all
    /// leaves the last one in place.
    fn make(&self, model: &Model) {
        let too_long = AtomicBool::new(false);
        let header = OnceLock::<Vec<u8>>::new();
        let begin = || {
            if let Some(header) = header.get() {
                let document = model.document();
                let ids = document.components().iter().map(|c| c.id().to_owned());
                let contents = Contents {
                    components: ids.collect(),
                    lasts: document.experiment().horizon().as_secs_f64(),
                    file: Some(self.file.clone()),
                };
                self.shown.begin(self.number, header, contents);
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
            file: Some(&self.file),
            seed: None,
        };
        let mut recorder = Recorder::new(&self.registry, model, &request, give);
        let _ = header.set(recorder.header().to_vec());
        let request = UnstoredRequest {
            cancel: Some(&self.cancel),
            ..UnstoredRequest::default()
        };
        let mut outcome = run_unstored(&self.registry, model, &request, &mut recorder);
        if too_long.load(Ordering::Relaxed) {
            outcome = Err(recording_too_long());
        } else if self.cancel.load(Ordering::Relaxed) {
            // A newer version is shown.
            return;
        }
        if let Err(failure) = &outcome
            && failure.class == FailureClass::Invalid
        {
            self.refused.store(true, Ordering::Relaxed);
            self.voice.say(&failure.diagnostics);
            self.shown
                .refused(self.number, &errors(&self.file, &failure.diagnostics));
            return;
        }
        let end = recorder.finish(outcome.as_ref());
        first.call_once(begin);
        let said = std::str::from_utf8(&end).ok().and_then(focus::json);
        let lasted = said.and_then(|end| end["time"].as_f64());
        self.shown.end(self.number, &end, lasted.unwrap_or(0.0));
        if let Err(failure) = &outcome {
            self.voice.say(&failure.diagnostics);
            self.shown
                .failed(self.number, &errors(&self.file, &failure.diagnostics));
        }
    }
}

fn recording_too_long() -> Failure {
    let line = Diagnostic::error(
        "view.recording_too_long",
        "the run is shown up to here: its recording has reached 512 MiB",
    )
    .at("experiment.horizon")
    .allowed("a run whose recording fits, such as one with a shorter horizon");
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
            file: "line.yaml".to_owned(),
            shown: Arc::clone(&shown),
            cancel: Arc::new(AtomicBool::new(false)),
            refused: Arc::new(AtomicBool::new(false)),
            voice: Voice::new(std::io::sink(), Format::Text),
            limit: MIB,
        };
        shown.loaded(1, Arc::clone(&recording.cancel));
        recording.make(&model);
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
    }
}

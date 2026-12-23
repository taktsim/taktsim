//! `taktsim view`: shows a model in the browser and follows its files (ADR-0063). It
//! joins what `taktsim-run` does (read a model, run it, record the run) with a small
//! server for one page; nothing is calculated here.
//!
//! Three kinds of thread: this one looks at the files and loads the model, one runs it,
//! and one answers each connection. They meet in [`Shown`].

mod http;
mod page;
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

use self::shown::{Kind, Shown};
use self::watch::Watch;
use crate::args::{Format, ViewArgs};
use crate::{INTERNAL, fail, print, registry, render, signal, warn, write_stderr};

/// How often the files are looked at. A change is read after two looks alike, so within
/// 0.2 s of the 1 s that the page has to show it (D3).
const LOOK: Duration = Duration::from_millis(100);
/// The largest recording kept in memory. Six weeks of the brick line take 104 MB.
const MAX_RECORDING: usize = 512 * 1024 * 1024;

/// Shows the model until a signal comes. A model with errors is shown as its errors; only
/// one that cannot be read at all ends the command.
pub(crate) fn view(args: &ViewArgs, format: Format) -> u8 {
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
    let opened = read_model(&registry, &args.model, &overrides);
    if let Err(failure) = &opened.model
        && !can_load_later(&args.model)
    {
        return fail(failure, format);
    }
    let (listener, port) = match server::listen(args.port) {
        Ok(listening) => listening,
        Err(error) => return fail(&no_port(args.port, &error), format),
    };
    let stop = match signal::install() {
        Ok(flag) => Some(flag),
        Err(error) => {
            let line = Diagnostic::warning(
                "run.no_signal_handler",
                format!("a signal will stop the process at once: {error}"),
            );
            warn(&[line], format);
            None
        }
    };
    let shown = Arc::new(Shown::default());
    let pages = Arc::clone(&shown);
    std::thread::spawn(move || server::serve(&listener, port, &pages));
    let mut follower = Follower {
        registry,
        file: file_name(&args.model),
        shown,
        format,
        running: None,
        number: 0,
        broken: false,
    };
    follower.take(&mut watch, opened, began);
    let url = format!("http://127.0.0.1:{port}/");
    let said = say_where(&follower.file, &url, format);
    if said != 0 {
        return said;
    }
    if !args.no_open {
        open_browser(&url);
    }
    while !stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
        std::thread::sleep(LOOK);
        if watch.changed() {
            let began = watch.before_reading();
            let opened = read_model(&follower.registry, &args.model, &overrides);
            follower.take(&mut watch, opened, began);
        }
        if follower.has_panicked() {
            return INTERNAL;
        }
    }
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
    if port.is_some() {
        line = line.example("8300");
    }
    Failure::new(FailureClass::Io, vec![line])
}

/// Says where the page is: on stdout for a person, as a progress line for a program.
fn say_where(file: &str, url: &str, format: Format) -> u8 {
    if format.is_json() {
        let mut line = Diagnostic::progress("view.ready", format!("{file} is shown at {url}"));
        line.url = Some(url.to_owned());
        write_stderr(&render::line(&line, format));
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
    let _ = command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Turns each version of the model into what the pages show.
struct Follower {
    registry: Arc<Registry<Flow>>,
    file: String,
    shown: Arc<Shown>,
    format: Format,
    running: Option<Running>,
    /// The number of the newest recording.
    number: u32,
    /// Whether the last version did not load.
    broken: bool,
}

/// The newest run.
struct Running {
    model: ModelHash,
    cancel: Arc<AtomicBool>,
    /// Whether the model turned out to be one that cannot be run.
    refused: Arc<AtomicBool>,
    /// Until it is over.
    thread: Option<JoinHandle<()>>,
}

impl Follower {
    /// Takes a version of the model that was read from `began` on: a new recording if it
    /// loads and says something else, its errors if it does not load.
    fn take(&mut self, watch: &mut Watch, opened: OpenedModel, began: SystemTime) {
        watch.after_reading(&opened.files, began);
        match opened.model {
            Ok(model) => {
                // One that cannot be run says so again: nothing of it is shown.
                let same = self.running.as_ref().is_some_and(|run| {
                    run.model == model.hash() && !run.refused.load(Ordering::Relaxed)
                });
                if !same {
                    self.shown.loaded();
                    self.record(model);
                } else if self.broken {
                    self.shown.mended(&errors(&self.file, &[]));
                }
                self.broken = false;
            }
            Err(failure) => {
                warn(&failure.diagnostics, self.format);
                self.shown.broken(&errors(&self.file, &failure.diagnostics));
                self.broken = true;
            }
        }
    }

    /// Cuts the run under way and starts one of `model`, on a thread of its own.
    fn record(&mut self, model: Model) {
        if let Some(run) = &self.running {
            run.cancel.store(true, Ordering::Relaxed);
        }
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
            format: self.format,
        };
        self.running = Some(Running {
            model: model.hash(),
            cancel,
            refused,
            thread: Some(std::thread::spawn(move || recording.make(&model))),
        });
    }

    /// Whether the run hit a bug: its thread ended by the invariant-violation path
    /// (ADR-0007).
    fn has_panicked(&mut self) -> bool {
        let run = self.running.as_mut();
        run.and_then(|run| run.thread.take_if(|thread| thread.is_finished()))
            .is_some_and(|thread| thread.join().is_err())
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
    format: Format,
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
                self.shown.begin(self.number, header);
            }
        };
        let first = Once::new();
        let give = Box::new(|block: Vec<u8>| {
            first.call_once(begin);
            let size = self.shown.add(self.number, Kind::Block, &block);
            if size.is_some_and(|size| size > MAX_RECORDING) {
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
            warn(&failure.diagnostics, self.format);
            self.shown
                .refused(&errors(&self.file, &failure.diagnostics));
            return;
        }
        let end = recorder.finish(outcome.as_ref());
        first.call_once(begin);
        self.shown.add(self.number, Kind::End, &end);
        if let Err(failure) = &outcome {
            warn(&failure.diagnostics, self.format);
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

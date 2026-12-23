//! Runs the real `taktsim` binary in a temporary directory, for the tests of the
//! CLI, with what differs between targets masked in what it prints.

#![allow(dead_code, clippy::unwrap_used, clippy::panic)] // Each test crate uses a part.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use regex::Regex;
use taktsim_model::{Decode, Decoder, Format, Json, Node, Schemas, decode_str};

pub mod manual;
pub mod pages;

/// A directory removed when dropped, the binary's current directory.
pub struct Dir(PathBuf);

impl Dir {
    /// A new directory below the system's temporary directory.
    pub fn new() -> Self {
        Self::new_in(&std::env::temp_dir())
    }

    /// A new directory below `base`, with an empty `.taktsim/` of its own. `run`
    /// without `--store` takes the nearest `.taktsim/` upward, like `.git`, and what
    /// sits above the temporary directory is the machine's, not the test's: without
    /// this, a store in a home directory would be read and written by the tests.
    pub fn new_in(base: &Path) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = base.join(format!(
            "taktsim-cli-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(dir.join(".taktsim")).unwrap();
        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Whether this directory's store holds nothing: no command wrote to it.
    pub fn store_is_empty(&self) -> bool {
        std::fs::read_dir(self.0.join(".taktsim"))
            .unwrap()
            .next()
            .is_none()
    }

    /// Writes a file below the directory.
    pub fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).unwrap();
    }

    /// Writes the model `line.yaml` the examples in `describe` name, and its shapes.
    pub fn with_line(self) -> Self {
        self.write("line.yaml", LINE);
        self.write("line.shapes.yaml", SHAPES);
        self
    }

    /// The binary, run here with these arguments.
    pub fn taktsim(&self, args: &[&str]) -> Outcome {
        let output = Command::new(env!("CARGO_BIN_EXE_taktsim"))
            .args(args)
            .current_dir(&self.0)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        Outcome {
            code: output.status.code().unwrap(),
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        }
    }

    /// What is printed, with the temporary directory and everything that differs
    /// by target or version masked, and backslashes in paths normalized.
    pub fn masked(&self, outcome: &Outcome) -> String {
        let mut text = format!(
            "exit: {}\n--- stdout ---\n{}--- stderr ---\n{}",
            outcome.code, outcome.stdout, outcome.stderr
        );
        let canonical = std::fs::canonicalize(&self.0).unwrap();
        let verbatim = canonical.display().to_string();
        let plain = verbatim.trim_start_matches(r"\\?\").to_owned();
        for form in [
            verbatim.clone(),
            plain.clone(),
            self.0.display().to_string(),
        ] {
            text = text.replace(&form.replace('\\', r"\\"), "<tmp>");
            text = text.replace(&form, "<tmp>");
        }
        let store = Regex::new(r"<tmp>(\\\\|\\)\.taktsim").unwrap();
        let text = store.replace_all(&text, "<tmp>/.taktsim").into_owned();
        let platform = format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS);
        let version = env!("CARGO_PKG_VERSION");
        let text = text
            .replace(&platform, "<platform>")
            .replace(
                &format!("\"engine_version\": \"{version}\""),
                "\"engine_version\": \"<version>\"",
            )
            .replace(
                &format!("\"package_version\": \"{version}\""),
                "\"package_version\": \"<version>\"",
            )
            .replace(
                &format!("engine: taktsim-core {version}"),
                "engine: taktsim-core <version>",
            )
            .replace(
                &format!("package: taktsim-components {version}"),
                "package: taktsim-components <version>",
            );
        // The ids cover the versions, and their definition is pinned elsewhere.
        let run_id = Regex::new(r"taktsim-core-[0-9a-f]{64}").unwrap();
        let text = run_id.replace_all(&text, "<run id>");
        let experiment = Regex::new(r"exp-[0-9a-f]{64}").unwrap();
        experiment
            .replace_all(&text, "<experiment id>")
            .into_owned()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What a run of the binary did.
#[derive(Debug)]
pub struct Outcome {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Outcome {
    /// Stdout as JSON.
    pub fn json(&self) -> Json {
        parse(&self.stdout)
    }

    /// Each line of stderr as JSON.
    pub fn lines(&self) -> Vec<Json> {
        self.stderr.lines().map(parse).collect()
    }
}

/// Any JSON, as read.
struct Raw(Json);

impl Decode for Raw {
    const EXPECTED: &'static str = "anything";
    const EXAMPLE: &'static str = "{}";

    fn decode(node: &Node, _: &mut Decoder) -> Option<Self> {
        Some(Self(node.to_json()))
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([])
    }
}

/// Parses `text` as JSON.
pub fn parse(text: &str) -> Json {
    match decode_str::<Raw>(text, Format::Json) {
        Ok(raw) => raw.0,
        Err(errors) => panic!("not JSON: {errors}\n{text}"),
    }
}

/// Parses `text` as YAML, into the same JSON values.
pub fn parse_yaml(text: &str) -> Json {
    match decode_str::<Raw>(text, Format::Yaml) {
        Ok(raw) => raw.0,
        Err(errors) => panic!("not YAML: {errors}\n{text}"),
    }
}

/// A path below the repository.
pub fn repo(parts: &[&str]) -> PathBuf {
    parts.iter().fold(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
        |p, q| p.join(q),
    )
}

/// The model the examples in `describe` run: it draws, and states a seed.
pub const LINE: &str = "format: \"1.0\"\n\
model: {name: line-a, seed: 42}\n\
experiment: {type: terminating, horizon: 8h}\n\
components:\n\
  - {id: source, type: Source}\n\
  - {id: cut, type: Machine, cycle_time: {dist: lognormal, mean: 42s, sigma: 0.08}}\n\
  - {id: buf1, type: Buffer, capacity: 5 parts}\n\
  - {id: weld, type: Machine, cycle_time: 45s}\n\
  - {id: sink, type: Sink}\n\
flow:\n\
  - [source, cut, buf1, weld, sink]\n";

/// The shapes of [`LINE`]: one station has its own.
pub const SHAPES: &str = "format: \"0.1\"\n\
shapes:\n  \
  saw:\n    \
    size: {width: 2.4, depth: 2, height: 1.4}\n    \
    work: {up: 0.5}\n    \
    parts:\n      \
      table: {box: {width: 2.4, depth: 1.2, height: 0.5}}\n      \
      blade: {cylinder: {width: 0.8, depth: 0.1, height: 0.8, axis: front}, at: {front: -0.7, up: 0.5}, lit: true}\n\
stations: {cut: saw}\n\
other_units: {parts: {body: {box: {width: 0.6, depth: 0.4, height: 0.3}}}}\n";

/// A model that draws, with a precision target: a sequential experiment.
pub const PRECISE: &str = "format: \"1.0\"\n\
model: {name: precise, seed: 1}\n\
experiment: {type: terminating, horizon: 1h, precision: {\"throughput(sink)\": 0.1%}}\n\
components:\n\
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}\n\
  - {id: sink, type: Sink}\n\
flow:\n\
  - [source, sink]\n";

/// A model that draws, with a precision target it reaches in a few runs.
pub const TARGET: &str = "format: \"1.0\"\n\
model: {name: target-line, seed: 1}\n\
experiment: {type: terminating, horizon: 8h, precision: {\"throughput(sink)\": 2%}}\n\
components:\n\
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}}\n\
  - {id: cut, type: Machine, cycle_time: 40s}\n\
  - {id: buffer, type: Buffer, capacity: 5 parts}\n\
  - {id: weld, type: Machine, cycle_time: {dist: normal, mean: 45s, sd: 5s}, mtbf: {dist: exponential, mean: 2h}, mttr: 10min}\n\
  - {id: sink, type: Sink}\n\
flow:\n\
  - [source, cut, buffer, weld, sink]\n";

/// A model with variants, routing and rework.
pub const ROUTED: &str = "format: \"1.0\"\n\
model: {name: routed-line, seed: 1}\n\
experiment: {type: terminating, horizon: 8h}\n\
components:\n\
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 50s}, variants: {basic: 80%, premium: 20%}}\n\
  - {id: cut, type: Machine, cycle_time: 40s}\n\
  - {id: weld-1, type: Machine, cycle_time: 70s}\n\
  - {id: weld-2, type: Machine, cycle_time: 70s}\n\
  - {id: qc, type: Machine, cycle_time: 20s}\n\
  - {id: paint, type: Machine, cycle_time: 3min}\n\
  - {id: pack, type: Machine, cycle_time: 30s}\n\
  - {id: sink, type: Sink}\n\
flow:\n\
  - [source, cut]\n\
  - {from: cut, to: [weld-1, weld-2], choose: shortest_queue}\n\
  - {from: [weld-1, weld-2], to: qc}\n\
  - {from: qc, to: paint, when: \"variant == 'premium'\"}\n\
  - {from: qc, split: {cut: 5%, pack: 95%}}\n\
  - [paint, pack, sink]\n";

/// A steady-state model whose buffer fills in 4 h: the line of
/// `benchmarks/models/fill_steady_state.yaml`, with MSER-5 (ADR-0026).
pub const STEADY: &str = "format: \"1.0\"\n\
model: {name: fill-line, seed: 1}\n\
experiment: {type: steady_state, horizon: 24h, warm_up: {detect: mser5}}\n\
components:\n\
  - {id: source, type: Source, interarrival: 1min}\n\
  - {id: buffer, type: Buffer, capacity: 120 parts}\n\
  - {id: press, type: Machine, cycle_time: {dist: lognormal, mean: 2min, sigma: 0.3}}\n\
  - {id: queue, type: Buffer, capacity: 1000 parts}\n\
  - {id: pack, type: Machine, cycle_time: {dist: exponential, mean: 1min}}\n\
  - {id: sink, type: Sink}\n\
flow:\n\
  - [source, buffer, press, queue, pack, sink]\n";

/// A model that draws and states no seed.
pub const UNSEEDED: &str = "format: \"1.0\"\n\
model: {name: unseeded}\n\
experiment: {type: terminating, horizon: 1h}\n\
components:\n\
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}\n\
  - {id: sink, type: Sink}\n\
flow:\n\
  - [source, sink]\n";

/// A model that draws nothing.
/// Page 12's line C (ADR-0035): an Inspection that scraps 2 % and sends 5 % back to
/// welding, for the `Inspected` line of a result.
pub const INSPECTED: &str = "format: \"1.0\"\n\
    model: {name: line-c, seed: 42}\n\
    experiment: {type: terminating, horizon: 8h}\n\
    components:\n  - {id: source, type: Source}\n  \
    - {id: weld, type: Machine, cycle_time: 45s}\n  \
    - {id: qc, type: Inspection, inspection_time: 40s, scrap_rate: 2%, rework_rate: 5%, rework_to: weld}\n  \
    - {id: sink, type: Sink}\nflow:\n  - [source, weld, qc, sink]\n";

pub const EXACT: &str = "format: \"1.0\"\n\
model: {name: exact}\n\
experiment: {type: terminating, horizon: 1h}\n\
components:\n\
  - {id: source, type: Source}\n\
  - {id: cut, type: Machine, cycle_time: 1min}\n\
  - {id: sink, type: Sink}\n\
flow:\n\
  - [source, cut, sink]\n";

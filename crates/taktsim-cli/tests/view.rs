//! `taktsim view` as a process (ADR-0063): what a page gets while its model is edited,
//! what everyone else gets, and when the command does not start.

mod support;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Child, ChildStderr, Command, Stdio};
use std::time::{Duration, Instant};

use support::pages::shell_words;
use support::{Dir, repo};
use taktsim_model::{Format, Json, parse};

const LINE: &str = "format: \"1.0\"\nmodel: {name: line, seed: 7}\n\
    experiment: {type: terminating, horizon: 1h, start: \"2026-03-02T06:00:00+01:00\"}\n\
    include: [cut.yaml]\norders: {from: orders.csv}\n\
    components:\n  - {id: source, type: Source, releases: orders}\n  - {id: sink, type: Sink}\n\
    flow: [[source, cut, sink]]\n";
const CUT: &str = "components: [{id: cut, type: Machine, cycle_time: 1min}]\n";
const ORDERS: &str = "id,quantity,release,due\nA,4 parts,2026-03-02T06:00,2026-03-02T10:00\n";

/// A run whose clock stops: a cycle time whose draws almost all round to 0 ns.
const CLOCK_STOPS: &str = "format: \"1.0\"\nmodel: {name: line, seed: 1}\n\
    experiment: {type: terminating, horizon: 1h}\n\
    components:\n  - {id: source, type: Source}\n\
    \x20 - {id: cut, type: Machine, cycle_time: {dist: gamma, mean: 1s, cv: 1000000}}\n\
    \x20 - {id: sink, type: Sink}\nflow: [[source, cut, sink]]\n";

/// Longer than any answer takes, so that a test that would hang fails.
const PATIENCE: Duration = Duration::from_secs(60);

/// Writes a file as an editor that is careful does: whole or not at all, however slow
/// the machine is.
#[allow(clippy::unwrap_used)] // test helper
fn save(dir: &Dir, name: &str, text: &str) {
    dir.write("being-written", text);
    std::fs::rename(dir.path().join("being-written"), dir.path().join(name)).unwrap();
}

fn dir() -> Dir {
    let dir = Dir::new();
    dir.write("line.yaml", LINE);
    dir.write("cut.yaml", CUT);
    dir.write("orders.csv", ORDERS);
    dir
}

/// A running `taktsim view`, stopped when dropped.
struct View {
    process: Child,
    port: u16,
    /// Kept open, so that what it says later has somewhere to go.
    said: BufReader<ChildStderr>,
}

#[allow(clippy::unwrap_used)] // test helper
impl View {
    /// Starts it and waits until it says where the page is; what it said before, by type.
    fn start(dir: &Dir) -> (Self, Vec<String>) {
        Self::start_with(dir, &[])
    }

    fn start_with(dir: &Dir, sets: &[&str]) -> (Self, Vec<String>) {
        Self::start_late(dir, sets, Duration::ZERO)
    }

    /// Reads what it says only after `late`.
    fn start_late(dir: &Dir, sets: &[&str], late: Duration) -> (Self, Vec<String>) {
        let sets = sets.iter().flat_map(|set| ["--set", set]);
        let args = std::iter::once("line.yaml").chain(sets).collect::<Vec<_>>();
        Self::showing(dir, &args, late)
    }

    fn showing(dir: &Dir, args: &[&str], late: Duration) -> (Self, Vec<String>) {
        Self::of(dir, &[&["view"], args].concat(), late)
    }

    /// The page of `view`, or of `explain --view`.
    fn of(dir: &Dir, args: &[&str], late: Duration) -> (Self, Vec<String>) {
        let mut process = Command::new(env!("CARGO_BIN_EXE_taktsim"))
            .args(["--format", "json"])
            .args(args)
            .arg("--no-open")
            .current_dir(dir.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        std::thread::sleep(late);
        let said = BufReader::new(process.stderr.take().unwrap());
        let mut view = Self {
            process,
            port: 0,
            said,
        };
        let mut before = Vec::new();
        while view.port == 0 {
            let line = view.line();
            if line["type"] == "view.ready" {
                let url = line["url"].as_str().unwrap();
                let port = url.strip_prefix("http://127.0.0.1:").unwrap();
                view.port = port.strip_suffix('/').unwrap().parse().unwrap();
            } else {
                before.push(line["type"].as_str().unwrap().to_owned());
            }
        }
        (view, before)
    }

    /// The next line on stderr.
    fn line(&mut self) -> Json {
        let mut line = String::new();
        assert_ne!(self.said.read_line(&mut line).unwrap(), 0, "it ended");
        json(line.as_bytes())
    }

    /// The type of the next line on stderr.
    fn says(&mut self) -> String {
        self.line()["type"].as_str().unwrap().to_owned()
    }

    fn ask(&self, path: &str, headers: &str) -> TcpStream {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        let request = format!("GET {path} HTTP/1.1\r\n{headers}\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        stream
    }

    /// The status, the head and the body of a whole answer.
    fn get(&self, path: &str, headers: &str) -> (u16, String, Vec<u8>) {
        let mut answer = Vec::new();
        self.ask(path, headers).read_to_end(&mut answer).unwrap();
        let end = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8(answer[..end].to_vec()).unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, head, answer[end + 4..].to_vec())
    }

    fn own(&self) -> String {
        format!("Host: 127.0.0.1:{}\r\n", self.port)
    }

    /// A page that has asked for the recording.
    fn page(&self) -> Page {
        let mut stream = BufReader::new(self.ask("/recording", &self.own()));
        let mut status = String::new();
        stream.read_line(&mut status).unwrap();
        assert_eq!(status, "HTTP/1.1 200 OK\r\n");
        let mut line = status;
        while line != "\r\n" {
            line.clear();
            stream.read_line(&mut line).unwrap();
        }
        Page {
            answer: stream,
            at_first: Vec::new(),
            layout: Json::Null,
            shapes: Json::Null,
            warnings: Json::Null,
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

struct Page {
    answer: BufReader<TcpStream>,
    /// The errors it was told of right after the last header.
    at_first: Vec<String>,
    /// What it was told of the layout file and of the file of shapes since; null for a
    /// stored run.
    layout: Json,
    shapes: Json,
    /// What it was told last that the model warns of.
    warnings: Json,
}

#[allow(clippy::unwrap_used)] // test helper
impl Page {
    /// The next frame that says something, but for what the model warns of, which is kept: its
    /// kind and its payload.
    fn next(&mut self) -> (u8, Vec<u8>) {
        loop {
            let (kind, payload) = self.any();
            if kind != 9 {
                return (kind, payload);
            }
            self.warnings = json(&payload)["warnings"].clone();
        }
    }

    /// What the model warns of, once the page is told of that again.
    fn warned(&mut self) -> Json {
        loop {
            let (kind, payload) = self.any();
            if kind == 9 {
                self.warnings = json(&payload)["warnings"].clone();
                return self.warnings.clone();
            }
        }
    }

    /// The next frame that says something.
    fn any(&mut self) -> (u8, Vec<u8>) {
        loop {
            let mut length = [0; 4];
            self.answer.read_exact(&mut length).unwrap();
            let mut frame = vec![0; u32::from_le_bytes(length) as usize];
            self.answer.read_exact(&mut frame).unwrap();
            let payload = frame.split_off(1);
            if frame != [4] {
                return (frame[0], payload);
            }
        }
    }

    /// A whole recording that starts here: its header and its end. What is wrong with the
    /// last edit comes between them, an empty list if nothing is.
    fn recording(&mut self) -> (Json, Json) {
        let (kind, header) = self.next();
        assert_eq!(kind, 0);
        self.at_first = self.errors();
        self.layout = Json::Null;
        self.shapes = Json::Null;
        let mut blocks = 0;
        let end = loop {
            let (kind, payload) = self.next();
            if kind == 2 {
                break json(&payload);
            }
            if kind == 7 && blocks == 0 {
                self.shapes = json(&payload);
                continue;
            }
            if kind == 5 && blocks == 0 {
                self.layout = json(&payload);
                continue;
            }
            assert_eq!(kind, 1, "only blocks come between a header and an end");
            blocks += 1;
        };
        assert_eq!(end["blocks"], Json::from(blocks));
        (json(&header), end)
    }

    /// The types of the errors it is told of.
    fn errors(&mut self) -> Vec<String> {
        let (kind, payload) = self.next();
        assert_eq!(kind, 3);
        let said = json(&payload);
        assert_eq!(said["file"], "line.yaml");
        let errors = said["errors"].as_array().unwrap();
        errors
            .iter()
            .map(|e| e["type"].as_str().unwrap().to_owned())
            .collect()
    }
}

#[allow(clippy::unwrap_used)] // test helper
fn json(bytes: &[u8]) -> Json {
    let text = std::str::from_utf8(bytes).unwrap();
    parse(text, Format::Json).unwrap().to_json()
}

/// Every file the model is made of is followed. A file that does not load leaves the
/// recording in place, and taking the mistake back starts no new one.
#[test]
fn a_page_follows_the_model_while_it_is_edited() {
    let dir = dir();
    let (mut view, before) = View::start(&dir);
    assert_eq!(before, [""; 0]);
    let mut page = view.page();
    let (header, end) = page.recording();
    assert_eq!(header["run"], Json::from(1));
    assert_eq!(header["file"], "line.yaml");
    assert_eq!(end["complete"], true);

    // An included file, then the orders: each a new recording on the same connection.
    save(&dir, "cut.yaml", &CUT.replace("1min", "2min"));
    let (header, _) = page.recording();
    assert_eq!(header["run"], Json::from(2));
    save(&dir, "orders.csv", &ORDERS.replace("4 parts", "5 parts"));
    let (header, _) = page.recording();
    assert_eq!(header["run"], Json::from(3));

    save(&dir, "line.yaml", &LINE.replace("type: Sink", "type: Sinc"));
    assert_eq!(page.errors(), ["model.unknown_value"]);
    assert_eq!(view.says(), "model.unknown_value");
    // A page opened now gets the last recording and what is wrong since.
    let mut late = view.page();
    assert_eq!(late.recording().0["run"], Json::from(3));
    assert_eq!(late.at_first, ["model.unknown_value"]);

    save(&dir, "line.yaml", LINE);
    assert_eq!(page.errors(), [""; 0]);
    save(
        &dir,
        "line.yaml",
        &LINE.replace("horizon: 1h", "horizon: 2h"),
    );
    assert_eq!(page.recording().0["run"], Json::from(4));
}

/// The status and the body of the answer to a wish to write the layout file.
#[allow(clippy::unwrap_used)] // test helper
fn put(view: &View, headers: &str, body: &str) -> (u16, Json) {
    put_to("/layout", view, headers, body)
}

#[allow(clippy::unwrap_used)] // test helper
fn put_to(path: &str, view: &View, headers: &str, body: &str) -> (u16, Json) {
    let mut stream = TcpStream::connect(("127.0.0.1", view.port)).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    let request = format!(
        "PUT {path} HTTP/1.1\r\n{}Content-Type: application/json\r\nContent-Length: {}\r\n{headers}\r\n{body}",
        view.own(),
        body.len()
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    let body = if body.is_empty() {
        Json::Null
    } else {
        json(body.as_bytes())
    };
    (status, body)
}

/// A person moves a station (ADR-0065): the file is written, every page hears of it, the
/// run goes on, and it stands there the next time. An editor can change the file too, and
/// a page that has not heard of that does not write over it.
#[test]
fn a_station_that_is_moved_stays_there() {
    let dir = dir();
    let file = dir.path().join("line.layout.json");
    let (mut view, _) = View::start(&dir);
    let mut pages = [view.page(), view.page()];
    for page in &mut pages {
        page.recording();
        assert_eq!(page.layout["file"], "line.layout.json");
        assert_eq!(page.layout["positions"], Json::object([]));
        assert_eq!(page.layout["errors"], Json::Array(Vec::new()));
    }
    assert!(
        !file.exists(),
        "nothing is written before anything is moved"
    );
    let own = format!("Origin: http://127.0.0.1:{}\r\n", view.port);
    let ask = |version: &Json| {
        format!(
            "{{\"positions\": {{\"cut\": {{\"x\": 12.5, \"y\": -3}}}}, \"version\": {version}}}"
        )
    };
    let first = ask(&pages[0].layout["version"]);
    // Not the page: nothing is written.
    let elsewhere = "Origin: http://evil.example\r\n";
    for headers in ["", elsewhere] {
        assert_eq!(put(&view, headers, &first), (403, Json::Null));
    }
    assert!(!file.exists());

    let (status, said) = put(&view, &own, &first);
    assert_eq!(status, 200, "{said}");
    let mut text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"cut\""), "{text}");
    for page in &mut pages {
        let (kind, payload) = page.next();
        assert_eq!((kind, &json(&payload)["version"]), (5, &said["version"]));
    }
    let (status, late) = put(&view, &own, &first);
    assert_eq!(status, 409);
    assert!(late["message"].as_str().is_some());

    // A mistake in an editor, and a page that has not heard of it: the terminal says it,
    // whoever read the file first.
    std::fs::write(&file, "{").unwrap();
    assert_eq!(put(&view, &own, &first).0, 409);
    assert_eq!(pages[0].next().0, 5);
    assert_eq!(view.says(), "model.json");
    let long = first.replace("cut", &"c".repeat(1 << 21));
    let (status, why) = put(&view, &own, &long);
    assert_eq!(status, 413);
    assert!(why["message"].as_str().unwrap().contains("1 MiB"));

    // Another mistake.
    text = text.replace("12.5", "99999");
    save(&dir, "line.layout.json", &text);
    let (kind, payload) = pages[0].next();
    let told = json(&payload);
    assert_eq!(kind, 5);
    assert_eq!(told["errors"][0]["path"], "positions.cut.x");
    assert_eq!(told["errors"][0]["file"], "line.layout.json");
    assert_eq!(view.says(), "model.not_allowed");
    let (status, why) = put(&view, &own, &ask(&told["version"]));
    assert_eq!(status, 500);
    assert!(why["message"].as_str().unwrap().contains("does not load"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    save(&dir, "line.layout.json", &text.replace("99999", "7"));
    let (_, payload) = pages[0].next();
    assert_eq!(json(&payload)["positions"]["cut"]["x"], Json::from(7.0));

    drop(view);
    let (view, _) = View::start(&dir);
    let mut page = view.page();
    assert_eq!(page.recording().0["run"], Json::from(1));
    assert_eq!(page.layout["positions"]["cut"]["x"], Json::from(7.0));
}

/// The shapes beside the model (ADR-0066): a page has them before anything is drawn, and
/// hears of a change without a new run. While the file does not load, the last ones stay.
#[test]
fn the_shapes_beside_the_model_are_followed() {
    let dir = dir();
    let (mut view, _) = View::start(&dir);
    let mut page = view.page();
    page.recording();
    assert_eq!(page.shapes["file"], "line.shapes.yaml");
    assert_eq!(page.shapes["shapes"], Json::object([]));

    let text = "format: \"0.1\"
shapes:
  saw:
    size: {width: 2, depth: 2, height: 1}
    work: {up: 0.5}
    parts: {table: {box: {width: 2, depth: 2, height: 0.5}}}
stations: {cut: saw}
";
    save(&dir, "line.shapes.yaml", text);
    let (kind, payload) = page.next();
    let told = json(&payload);
    assert_eq!((kind, &told["stations"]["cut"]), (7, &Json::from("saw")));
    assert_eq!(told["errors"], Json::Array(Vec::new()));

    save(
        &dir,
        "line.shapes.yaml",
        &text.replace("height: 0.5", "height: 1.5"),
    );
    let (kind, payload) = page.next();
    let told = json(&payload);
    assert_eq!((kind, &told["stations"]["cut"]), (7, &Json::from("saw")));
    assert_eq!(told["errors"][0]["path"], "shapes.saw.parts.table");
    assert_eq!(told["errors"][0]["file"], "line.shapes.yaml");
    assert_eq!(view.says(), "model.not_allowed");

    // A page that opens later has them at once.
    let mut late = view.page();
    assert_eq!(late.recording().0["run"], Json::from(1));
    assert_eq!(late.shapes, told);
}

/// The first version may be broken: the page shows why, and then the line.
#[test]
fn a_model_that_does_not_load_yet_is_waited_for() {
    let dir = dir();
    std::fs::remove_file(dir.path().join("cut.yaml")).unwrap();
    let (view, before) = View::start(&dir);
    assert_eq!(before, ["model.io"]);
    let mut page = view.page();
    assert_eq!(page.errors(), ["model.io"]);
    save(&dir, "cut.yaml", CUT);
    assert_eq!(page.recording().0["run"], Json::from(1));
}

/// A model with `count` components of a type there is not.
#[allow(clippy::unwrap_used)] // test helper
fn wrong(count: usize) -> String {
    let head = LINE.split_once("components:\n").unwrap().0;
    let wrong = (0..count).map(|n| format!("  - {{id: c{n}, type: Sinc}}\n"));
    let wrong = wrong.collect::<Vec<_>>().concat();
    format!("{head}components:\n{wrong}flow: [[c0, c1]]\n")
}

/// Every error is said, however many there are, once although the file was read twice as it
/// was just written, and then the address, also to a program that reads late.
#[test]
fn a_thousand_errors_are_said_and_the_address() {
    for late in [Duration::ZERO, Duration::from_secs(1)] {
        let dir = dir();
        dir.write("line.yaml", &wrong(1000));
        let (mut view, before) = View::start_late(&dir, &[], late);
        // Not the whole list if it fails.
        assert_eq!(before.len(), 1000);
        assert!(before.iter().all(|said| said == "model.unknown_value"));
        std::thread::sleep(Duration::from_millis(500));
        save(&dir, "line.yaml", "format: [");
        assert_eq!(view.says(), "model.yaml");
    }
}

/// A value set on the command line holds for each version of the file.
#[test]
fn a_value_that_is_set_stays_set() {
    let dir = dir();
    let (view, _) = View::start_with(&dir, &["experiment.horizon=3h"]);
    let mut page = view.page();
    assert_eq!(page.recording().0["doc"]["experiment"]["horizon"], "3h");
    save(&dir, "cut.yaml", &CUT.replace("1min", "2min"));
    let (header, _) = page.recording();
    assert_eq!(header["doc"]["experiment"]["horizon"], "3h");
}

/// A run that stops is shown up to there and says why: first in its end, then as errors.
/// By that order, and by their being the same, the page tells it from a file that does
/// not load.
#[test]
fn a_run_that_stops_says_why_after_its_end() {
    let dir = Dir::new();
    save(&dir, "line.yaml", CLOCK_STOPS);
    let (view, _) = View::start(&dir);
    for mut page in [view.page(), view.page()] {
        let (_, end) = page.recording();
        assert_eq!(end["complete"], false);
        let (kind, payload) = page.next();
        assert_eq!(kind, 3);
        assert_eq!(json(&payload)["errors"], end["errors"]);
    }
}

/// A model that cannot be run at all leaves the last recording: here one without a seed.
#[test]
fn a_model_that_cannot_be_run_leaves_the_last_one() {
    let dir = dir();
    let random = "cycle_time: {dist: exponential, mean: 1min}";
    save(&dir, "cut.yaml", &CUT.replace("cycle_time: 1min", random));
    let (view, _) = View::start(&dir);
    let mut page = view.page();
    let (first, _) = page.recording();
    save(&dir, "line.yaml", &LINE.replace(", seed: 7", ""));
    assert_eq!(page.errors(), ["run.no_seed"]);
    save(&dir, "line.yaml", "format: [");
    assert_eq!(page.errors().len(), 1);
    save(&dir, "line.yaml", &LINE.replace(", seed: 7", ""));
    assert_eq!(page.errors(), ["run.no_seed"]);
    let mut late = view.page();
    assert_eq!(late.recording().0, first);
    assert_eq!(late.at_first, ["run.no_seed"]);
    save(&dir, "line.yaml", LINE);
    page.recording();
}

/// The program holds every file its page names, and forbids it every other address.
#[test]
fn the_page_is_whole_and_asks_nobody_else() {
    let (view, _) = View::start(&dir());
    let (status, head, index) = view.get("/", &view.own());
    assert_eq!(status, 200);
    assert!(head.contains("Content-Security-Policy: default-src 'none';"));
    assert!(head.contains("connect-src 'self'"));
    assert!(!head.contains("Access-Control"));
    // An old page would take a recording of another build for its own.
    assert!(head.contains("Cache-Control: no-store"));
    let (_, _, style) = view.get("/viewer.css", &view.own());
    let text = String::from_utf8([index, style].concat()).unwrap();
    let named = regex::Regex::new(r#"(?:src=|href=|url\()["']?(?:\./)?([^"')]+)"#).unwrap();
    let mut files = 0;
    for name in named.captures_iter(&text).map(|c| c[1].to_owned()) {
        if name.starts_with("data:") {
            continue;
        }
        let (status, _, body) = view.get(&format!("/{name}"), &view.own());
        assert_eq!((status, body.is_empty()), (200, false), "{name}");
        files += 1;
    }
    assert!(files >= 2, "{text}");
}

/// Another machine cannot reach the port, and another page on this one gets nothing.
#[test]
fn nobody_else_is_answered() {
    let (view, _) = View::start(&dir());
    // Another address, though of this machine: it listens on 127.0.0.1 alone.
    let other = SocketAddr::from(([127, 0, 0, 2], view.port));
    assert!(TcpStream::connect_timeout(&other, Duration::from_secs(1)).is_err());
    let own = view.own();
    for (path, headers, status) in [
        ("/recording", "Host: evil.example\r\n".to_owned(), 403),
        ("/recording", String::new(), 403),
        (
            "/recording",
            format!("{own}Origin: http://evil.example\r\n"),
            403,
        ),
        (
            "/viewer.js",
            format!("{own}Sec-Fetch-Site: same-site\r\n"),
            403,
        ),
        ("/line.yaml", own.clone(), 404),
        ("/../line.yaml", own.clone(), 404),
        ("/", own, 200),
    ] {
        let (got, _, body) = view.get(path, &headers);
        assert_eq!(got, status, "{path} {headers}");
        assert_eq!(body.is_empty(), status != 200);
    }
}

#[test]
fn it_does_not_start_without_a_model_or_a_port() {
    let dir = dir();
    let (view, _) = View::start(&dir);
    let port = view.port.to_string();
    for (args, code, error) in [
        (vec!["view", "none.yaml"], 7, "model.io"),
        (vec!["view", "orders.csv"], 1, "model.not_allowed"),
        (vec!["view", "line.yaml", "--port", &port], 7, "view.port"),
        (vec!["view", "line.yaml", "--port", "0"], 1, "args."),
        (vec!["view", "line.yaml", "--set", "x"], 1, "set."),
    ] {
        let mut args = args;
        args.extend(["--no-open", "--format", "json"]);
        let outcome = dir.taktsim(&args);
        assert_eq!(outcome.code, code, "{args:?}: {}", outcome.stderr);
        assert!(
            outcome.stderr.contains(error),
            "{args:?}: {}",
            outcome.stderr
        );
        assert_eq!(outcome.stdout, "");
    }
}

/// Ctrl+C is how it ends, so that is no failure.
#[cfg(unix)]
#[test]
fn it_ends_with_0_when_a_signal_comes() {
    let (mut view, _) = View::start(&dir());
    let pid = view.process.id().to_string();
    let sent = Command::new("kill").args(["-INT", &pid]).status().unwrap();
    assert!(sent.success());
    assert_eq!(view.process.wait().unwrap().code(), Some(0));
}

/// An edit that cannot be run leaves the run that is shown going, not only what it has
/// recorded so far.
#[test]
fn an_edit_that_cannot_be_run_does_not_cut_the_run_shown() {
    let dir = Dir::new();
    let model = "format: \"1.0\"\nmodel: {name: line, seed: 7}\n\
        experiment: {type: terminating, horizon: 9000d}\ncomponents:\n\
        \x20 - {id: source, type: Source, interarrival: {dist: exponential, mean: 2min}}\n\
        \x20 - {id: cut, type: Machine, cycle_time: 1min}\n\
        \x20 - {id: sink, type: Sink}\nflow: [[source, cut, sink]]\n";
    dir.write("line.yaml", model);
    let (view, _) = View::start(&dir);
    let mut page = view.page();
    assert_eq!([(); 5].map(|()| page.next().0), [0, 3, 7, 5, 1]);
    save(&dir, "line.yaml", &model.replace(", seed: 7", ""));
    let refused = loop {
        let (kind, payload) = page.next();
        if kind != 1 {
            break (kind, payload);
        }
    };
    assert_eq!(refused.0, 3);
    assert!(
        String::from_utf8(refused.1)
            .unwrap()
            .contains("run.no_seed")
    );
    assert_eq!(page.next().0, 1, "the run goes on");
    // Another edit during that run: now it is replaced.
    save(&dir, "line.yaml", &model.replace("9000d", "1h"));
    let header = loop {
        let (kind, payload) = page.next();
        assert_ne!(kind, 2, "the old run is cut without an end");
        if kind == 0 {
            break json(&payload);
        }
    };
    assert_eq!(header["run"], Json::from(3));
}

/// Ctrl+C reaches every program of the terminal's group. The browser is not one of them.
#[cfg(unix)]
#[test]
fn ending_it_leaves_the_browser_open() {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::CommandExt;

    let dir = dir();
    let stand_in = dir.path().join("xdg-open");
    dir.write(
        "xdg-open",
        "#!/bin/sh\necho \"$$ $1\" > opening\nmv opening opened\nexec sleep 60\n",
    );
    std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:/usr/bin:/bin", dir.path().display());
    let mut process = Command::new(env!("CARGO_BIN_EXE_taktsim"))
        .args(["view", "line.yaml"])
        .current_dir(dir.path())
        .env("PATH", path)
        .env("DISPLAY", ":0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    let since = std::time::Instant::now();
    let opened = loop {
        if let Ok(text) = std::fs::read_to_string(dir.path().join("opened")) {
            break text;
        }
        assert!(since.elapsed() < PATIENCE, "no browser was opened");
        std::thread::sleep(Duration::from_millis(20));
    };
    let (browser, url) = opened.trim().split_once(' ').unwrap();
    assert!(url.starts_with("http://127.0.0.1:"), "{url}");
    let kill = |args: &[&str]| Command::new("kill").args(args).status().unwrap().success();
    assert!(kill(&["-INT", "--", &format!("-{}", process.id())]));
    assert_eq!(process.wait().unwrap().code(), Some(0));
    assert!(kill(&["-0", browser]), "the browser ended with it");
    assert!(kill(&[browser]));
}

/// The frame that says where a page is to go, once it comes.
#[allow(clippy::unwrap_used)] // test helper
fn sent(page: &mut Page) -> (String, Option<f64>) {
    loop {
        let (kind, payload) = page.next();
        if kind == 6 {
            let there = json(&payload);
            let component = there["component"].as_str().unwrap().to_owned();
            break (component, there["time"].as_f64());
        }
    }
}

/// An agent points to a station: an open page goes there, or the next one opens there.
#[test]
fn a_page_goes_where_it_is_sent() {
    let dir = dir();
    let (view, _) = View::start(&dir);
    let port = view.port.to_string();
    let focus = |args: &[&str]| {
        let said = dir.taktsim(&[&["view", "focus"], args, &["--port", &port]].concat());
        (said.code, said.stdout, said.stderr)
    };
    let (code, text, _) = focus(&["cut", "--at", "30min"]);
    let waits = "No page of line.yaml is open: the next one opens at `cut` at 30min.\n";
    assert_eq!((code, text.as_str()), (0, waits));
    let mut page = view.page();
    assert_eq!(sent(&mut page), ("cut".to_owned(), Some(1800.0)));

    let (code, text, _) = focus(&["sink"]);
    let goes = "The page of line.yaml goes to `sink`.\n";
    assert_eq!((code, text.as_str()), (0, goes));
    assert_eq!(sent(&mut page), ("sink".to_owned(), None));

    // Just added, and pointed to before the page can show it. A slow machine may take
    // longer over the edit than the program waits.
    save(&dir, "cut.yaml", &CUT.replace("cut", "drill"));
    let line = LINE.replace("source, cut", "source, drill");
    save(&dir, "line.yaml", &line);
    let since = std::time::Instant::now();
    let (text, said) = loop {
        let (code, text, said) = focus(&["drill", "--at", "15min", "--format", "json"]);
        if code == 0 {
            break (text, said);
        }
        assert!(since.elapsed() < PATIENCE, "{said}");
    };
    assert_eq!(said, "");
    let document = json(text.as_bytes());
    assert_eq!(document["format"], "taktsim-view-focus/1");
    assert_eq!(document["file"], "line.yaml");
    assert_eq!(document["component"], "drill");
    assert_eq!(document["at"], "15min");
    assert_eq!(document["pages"], Json::from(1));
    assert_eq!(sent(&mut page), ("drill".to_owned(), Some(900.0)));

    for (args, kind, found) in [
        (vec!["weld"], "view.unknown_component", "weld"),
        (vec!["drill", "--at", "2h"], "view.past_the_end", "2h"),
    ] {
        let (code, _, said) = focus(&[args, vec!["--format", "json"]].concat());
        let error = json(said.as_bytes());
        assert_eq!((code, error["type"].as_str()), (1, Some(kind)));
        assert_eq!(error["found"], found);
    }
}

/// A page that was just closed, or let go as nobody sees it, does not count: whoever looks
/// next goes there.
#[test]
fn a_page_that_is_closed_is_not_sent_anywhere() {
    let dir = dir();
    let (view, _) = View::start(&dir);
    let port = view.port.to_string();
    for _ in 0..3 {
        let mut page = view.page();
        page.recording();
        drop(page);
        let args = ["view", "focus", "sink", "--port", &port, "--format", "json"];
        let said = dir.taktsim(&args);
        assert_eq!(said.code, 0, "{}", said.stderr);
        assert_eq!(said.json()["pages"], Json::from(0));
        assert_eq!(sent(&mut view.page()), ("sink".to_owned(), None));
    }
}

/// A run that stopped has no moment after that.
#[test]
fn a_run_that_stopped_ends_there() {
    let dir = Dir::new();
    save(&dir, "line.yaml", CLOCK_STOPS);
    let (view, _) = View::start(&dir);
    view.page().recording();
    let port = view.port.to_string();
    let args = ["view", "focus", "cut", "--at", "30min", "--port", &port];
    let said = dir.taktsim(&[&args[..], &["--format", "json"]].concat());
    let error = json(said.stderr.as_bytes());
    assert_eq!(
        (said.code, error["type"].as_str()),
        (1, Some("view.past_the_end"))
    );
}

/// With nothing on the port, or something else, there is no page to move.
#[test]
fn focus_needs_a_running_view() {
    let dir = dir();
    let other = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = other.local_addr().unwrap().port().to_string();
    let head = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n";
    let answers = [
        format!("{head}{{\"pages\": 12, \"file\": \"line.yaml\"}}"),
        "HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n".to_owned(),
        String::new(),
    ];
    let answering = std::thread::spawn(move || {
        for answer in answers {
            let (mut stream, _) = other.accept().unwrap();
            // All of the request, or closing would cut the answer off.
            let mut request = Vec::new();
            while !request.ends_with(b"}") {
                let mut some = [0; 1024];
                let count = stream.read(&mut some).unwrap();
                request.extend_from_slice(&some[..count]);
            }
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    let ask = |found: &str| {
        let args = ["view", "focus", "cut", "--port", &port, "--format", "json"];
        let said = dir.taktsim(&args);
        let error = json(said.stderr.as_bytes());
        assert_eq!(
            (said.code, error["type"].as_str()),
            (7, Some("view.not_running"))
        );
        assert_eq!(error["found"], found);
    };
    ask("another program, or another version");
    ask("another program, or another version");
    ask("no answer");
    // Until the thread is over, its port still takes connections.
    answering.join().unwrap();
    ask("connection refused");
}

/// `focus` is a command of `view`, not the name of a model.
#[test]
fn view_and_its_command_are_told_apart() {
    let dir = dir();
    for (args, kind, at) in [
        (vec!["view"], "args.missing_argument", "<model>"),
        (
            vec!["view", "focus"],
            "args.missing_argument",
            "<component>",
        ),
        (
            vec!["view", "focus", "cut", "--at", "soon"],
            "args.invalid_value",
            "--at",
        ),
        (
            vec!["view", "focus", "cut", "--set", "x=1"],
            "args.unknown_argument",
            "--set",
        ),
    ] {
        let said = dir.taktsim(&[args.clone(), vec!["--format", "json"]].concat());
        let error = json(said.stderr.as_bytes());
        assert_eq!(said.code, 1, "{args:?}");
        assert_eq!(
            (error["type"].as_str(), error["path"].as_str()),
            (Some(kind), Some(at)),
            "{args:?}"
        );
    }
    let said = dir.taktsim(&["view", "line.yaml", "focus", "cut", "--format", "json"]);
    let error = json(said.stderr.as_bytes());
    assert_eq!(
        (said.code, error["type"].as_str()),
        (1, Some("args.unknown_argument"))
    );
    assert_eq!(error["found"], "focus");
    // `--format` stands before a command, as with every group.
    let said = dir.taktsim(&["view", "--format", "json", "focus", "cut", "--port", "1"]);
    let error = json(said.stderr.as_bytes());
    assert_eq!(error["type"], "view.not_running");
}

/// `explain --view` shows the run it explained with its answer, the same bytes as printed; and
/// whether the run can be shown is known before anything is tried.
#[test]
fn an_explained_run_is_shown_with_the_answer() {
    let dir = dir();
    let ran = |more: &[&str]| {
        let run = ["run", "line.yaml", "--seed", "1..2", "--format", "json"];
        let ran = dir.taktsim(&[&run[..], more].concat());
        let id = json(ran.stdout.as_bytes())["experiment_id"].clone();
        id.as_str().unwrap().to_owned()
    };
    let id = ran(&["--store", "runs"]);
    let asked = ["explain", &id, "--store", "runs", "--max-changes", "1"];
    let printed = dir.taktsim(&[&asked[..], &["--format", "json"]].concat());

    let (view, before) = View::of(&dir, &[&asked[..], &["--view"]].concat(), Duration::ZERO);
    assert_eq!(before[0], "explain.change", "{before:?}");
    // A page that comes later is told as well.
    for _ in 0..2 {
        let mut page = view.page();
        let (kind, header) = page.next();
        assert_eq!((kind, &json(&header)["file"]), (0, &Json::Null));
        // Nothing in this line is random, so its header names no seed.
        assert_eq!(json(&header)["seed"], Json::Null);
        assert_eq!(page.next().0, 3);
        let (kind, answer) = page.next();
        assert_eq!(kind, 8);
        assert_eq!(json(&answer), json(printed.stdout.as_bytes()));
        assert_eq!([page.next().0, page.next().0], [1, 2]);
    }

    let refused = |args: &[&str]| {
        let said = dir.taktsim(&[&["explain", "--format", "json"], args].concat());
        assert_eq!(said.stdout, "");
        let error = json(said.stderr.as_bytes());
        let part = |name: &str| error[name].as_str().unwrap_or_default().to_owned();
        (said.code, part("type"), part("path"))
    };
    let bare = ran(&["--store", "bare", "--no-traces"]);
    assert_eq!(
        refused(&[&bare, "--store", "bare", "--view"]),
        (1, "trace.not_kept".to_owned(), "<id>".to_owned())
    );
    for alone in [&["--no-open"][..], &["--port", "8300"]] {
        let said = refused(&[&[&*id, "--store", "runs"], alone].concat());
        assert_eq!(said.0, 1, "{said:?}");
    }
}

/// What the step about yesterday asks ("Explore more", step 32).
const YESTERDAY: [&str; 7] = [
    "stop-costs",
    "line.yaml",
    "march.csv",
    "--checks",
    "wire.checks.yaml",
    "--day",
    "2026-03-17",
];

#[allow(clippy::unwrap_used)] // test helper
fn yesterday() -> Dir {
    let dir = Dir::new();
    for name in ["line.yaml", "march.csv", "wire.checks.yaml"] {
        let file = repo(&["benchmarks", "try-it", "yesterday", name]);
        dir.write(name, &std::fs::read_to_string(file).unwrap());
    }
    dir
}

/// The next recording of a day: what the page is told of its stops before the first block,
/// and the last it is told of them.
fn a_day(page: &mut Page, last: impl Fn(&Json) -> bool) -> (Json, Json) {
    let (mut began, mut first) = (false, Json::Null);
    loop {
        let (kind, payload) = page.next();
        match kind {
            0 => began = true,
            // Of the recording before this one.
            _ if !began => {}
            11 => {
                let said = json(&payload);
                if first == Json::Null {
                    first = said.clone();
                }
                if last(&said) {
                    return (first, said);
                }
            }
            1 => assert_ne!(first, Json::Null, "the stops come before the blocks"),
            2 => assert_eq!(json(&payload)["complete"], true),
            _ => {}
        }
    }
}

/// `stop-costs --view` shows the day with the document that is printed. A page strikes stops
/// out and brings them back, and each time the day is played again: first without what it
/// makes more, which is then the number that `--without` gives.
#[test]
fn the_stops_of_a_day_are_struck_out_in_the_page() {
    let dir = yesterday();
    let printed = |more: &[&str]| {
        let said = dir.taktsim(&[&YESTERDAY[..], more, &["--format", "json"]].concat());
        json(said.stdout.as_bytes())
    };
    let (view, _) = View::of(
        &dir,
        &[&YESTERDAY[..], &["--view"]].concat(),
        Duration::ZERO,
    );
    let mut page = view.page();
    let (_, said) = a_day(&mut page, |_| true);
    assert_eq!(said["document"], printed(&[]));
    assert_eq!(said["struck"], Json::Array(vec![]));
    assert_eq!(said["waits"], false);
    // From Monday 2 March at six to Tuesday 17 March at six.
    assert_eq!(said["begins"], Json::from(15.0 * 86_400.0));

    let own = format!("Origin: http://127.0.0.1:{}\r\n", view.port);
    let strike = |headers: &str, body: &str| put_to("/without", &view, headers, body).0;
    assert_eq!(
        strike(
            "Origin: http://evil.example\r\n",
            r#"{"out":[2],"back":[]}"#
        ),
        403
    );
    assert_eq!(strike(&own, r#"{"out":[8],"back":[]}"#), 400);
    assert_eq!(strike(&own, r#"{"out":[6],"back":[]}"#), 200);
    let struck = Json::Array(vec![Json::from(6)]);
    let (first, known) = a_day(&mut page, |said| {
        said["waits"] == false && said["struck"] == struck
    });
    assert_eq!(
        (&first["waits"], &first["together"]),
        (&Json::Bool(true), &Json::Null)
    );
    assert_eq!(known["together"], printed(&["--without", "6"])["without"]);

    assert_eq!(strike(&own, r#"{"out":[],"back":[6]}"#), 200);
    let (back, _) = a_day(&mut page, |said| said["struck"] == Json::Array(vec![]));
    assert_eq!(back, said);
}

/// The page opens without the stops that `--without` names, and a port that is taken is said
/// before the day is played. Nothing but a day has stops to strike out.
#[test]
fn a_day_is_shown_without_the_stops_that_the_command_names() {
    let dir = yesterday();
    let asked = [&YESTERDAY[..], &["--without", "4", "--view"]].concat();
    let (view, _) = View::of(&dir, &asked, Duration::ZERO);
    let (_, said) = a_day(&mut view.page(), |_| true);
    assert_eq!(said["struck"], Json::Array(vec![Json::from(4)]));
    assert_eq!(said["together"], said["document"]["without"]);

    let port = view.port.to_string();
    let taken = dir.taktsim(&[&asked[..], &["--port", &port, "--format", "json"]].concat());
    let error = json(taken.stderr.as_bytes());
    assert_eq!((taken.code, &error["type"]), (7, &Json::from("view.port")));
    assert_eq!(taken.stdout, "");

    let line = self::dir();
    let (view, _) = View::start(&line);
    let own = format!("Origin: http://127.0.0.1:{}\r\n", view.port);
    let (status, _) = put_to("/without", &view, &own, r#"{"out":[1],"back":[]}"#);
    assert_eq!(status, 404);
}

/// A port that is taken is said before anything is tried.
#[test]
fn an_explained_run_needs_a_free_port() {
    let dir = dir();
    let ran = dir.taktsim(&["run", "line.yaml", "--format", "json"]);
    let id = json(ran.stdout.as_bytes())["experiment_id"].clone();
    let taken = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let args = ["explain", id.as_str().unwrap(), "--view", "--port", &port];
    let said = dir.taktsim(&[&args[..], &["--format", "json"]].concat());
    // One line: nothing was tried.
    let error = json(said.stderr.as_bytes());
    assert_eq!((said.code, &error["type"]), (7, &Json::from("view.port")));
    assert_eq!(said.stdout, "");
}

/// Ctrl+C ends the page, and the exit code is that of the answer: 0, or 3 where the budget
/// cut it. While it still tries, Ctrl+C ends all, and no page is shown.
#[cfg(unix)]
#[test]
fn ctrl_c_ends_an_explanation_and_its_page() {
    let dir = Dir::new();
    let model = "format: \"1.0\"\nmodel: {name: line, seed: 7}\n\
        experiment: {type: terminating, horizon: 20d}\ncomponents:\n\
        \x20 - {id: source, type: Source, interarrival: {dist: exponential, mean: 2min}}\n\
        \x20 - {id: cut, type: Machine, cycle_time: 1min}\n\
        \x20 - {id: sink, type: Sink}\nflow: [[source, cut, sink]]\n";
    dir.write("line.yaml", model);
    let ran = dir.taktsim(&["run", "line.yaml", "--seed", "1..2", "--format", "json"]);
    let id = json(ran.stdout.as_bytes())["experiment_id"].clone();
    let id = id.as_str().unwrap();
    let interrupt = |process: &Child| {
        let pid = process.id().to_string();
        let sent = Command::new("kill").args(["-INT", &pid]).status().unwrap();
        assert!(sent.success());
    };
    let asked = ["explain", id, "--view"];
    let (mut view, before) = View::of(&dir, &asked, Duration::ZERO);
    assert!(!before.contains(&"run.no_signal_handler".to_owned()));
    interrupt(&view.process);
    assert_eq!(view.process.wait().unwrap().code(), Some(0));

    // The base of so many seeds is not needed twice, but every change is.
    let ran = dir.taktsim(&["run", "line.yaml", "--seed", "1..100", "--format", "json"]);
    let id = json(ran.stdout.as_bytes())["experiment_id"].clone();
    let asked = ["explain", id.as_str().unwrap(), "--view", "--threads", "1"];
    let cut = [&asked[..], &["--max-seconds", "1"]].concat();
    let (mut view, _) = View::of(&dir, &cut, Duration::ZERO);
    interrupt(&view.process);
    assert_eq!(view.process.wait().unwrap().code(), Some(3));

    let mut process = Command::new(env!("CARGO_BIN_EXE_taktsim"))
        .args(asked)
        .args(["--no-open", "--format", "json"])
        .current_dir(dir.path())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stderr = BufReader::new(process.stderr.take().unwrap());
    let mut said = String::new();
    stderr.read_line(&mut said).unwrap();
    assert!(said.contains("explain.change"), "{said}");
    interrupt(&process);
    stderr.read_to_string(&mut said).unwrap();
    assert!(!said.contains("view.ready"), "{said}");
    assert_eq!(process.wait().unwrap().code(), Some(4), "{said}");
}

/// A stored run is shown as it was, whatever became of its file, and the page opens at the
/// moment that was named.
#[test]
fn a_stored_run_opens_at_a_moment() {
    let dir = dir();
    let ran = dir.taktsim(&["run", "line.yaml", "--store", "runs", "--format", "json"]);
    let id = json(ran.stdout.as_bytes())["runs"][0]["run_id"].clone();
    let id = id.as_str().unwrap();
    std::fs::remove_file(dir.path().join("line.yaml")).unwrap();

    let args = ["--run", id, "--store", "runs", "--at", "30min"];
    let (view, before) = View::showing(&dir, &args, Duration::ZERO);
    assert_eq!(before, [""; 0]);
    let mut page = view.page();
    let (kind, header) = page.next();
    assert_eq!((kind, &json(&header)["file"]), (0, &Json::Null));
    let mut kinds = Vec::new();
    while kinds.last() != Some(&2) {
        let (kind, payload) = page.next();
        if kind == 6 {
            let there = json(&payload);
            assert_eq!(there["component"], Json::Null);
            assert_eq!(there["time"], Json::from(1800.0));
        }
        kinds.push(kind);
    }
    assert_eq!(kinds, [3, 6, 1, 2]);
    // A second page opens at the start.
    let mut second = view.page();
    assert_eq!([(); 4].map(|()| second.next().0), [0, 3, 1, 2]);

    // It has no layout file: nothing can be written.
    let own = format!("Origin: http://127.0.0.1:{}\r\n", view.port);
    let wish = "{\"positions\": {}, \"version\": \"none\"}";
    assert_eq!(put(&view, &own, wish).0, 404);

    let refused = |args: &[&str]| {
        let said = dir.taktsim(&[&["view", "--format", "json"], args].concat());
        let error = json(said.stderr.as_bytes());
        let part = |name: &str| error[name].as_str().unwrap().to_owned();
        (said.code, part("type"), part("path"))
    };
    let is = |code, kind: &str, path: &str| (code, kind.to_owned(), path.to_owned());
    let stored = ["--run", id, "--store", "runs"];
    assert_eq!(
        refused(&[&stored[..], &["--at", "2h"]].concat()),
        is(1, "view.past_the_end", "--at")
    );
    assert_eq!(
        refused(&["--run", id, "--store", "none"]),
        is(1, "store.unknown_id", "--run")
    );
    assert_eq!(
        refused(&[&stored[..], &["--set", "a=1"]].concat()).1,
        "args.conflict"
    );
    assert_eq!(
        refused(&[&["line.yaml"], &stored[..]].concat()).1,
        "args.conflict"
    );
    assert_eq!(
        refused(&["line.yaml", "--store", "runs"]).1,
        "args.conflict"
    );
}

/// A file that is shown can open at a moment too, if its run has it.
#[test]
fn a_model_opens_at_a_moment() {
    let dir = dir();
    let (view, _) = View::showing(&dir, &["line.yaml", "--at", "1h"], Duration::ZERO);
    let mut page = view.page();
    assert_eq!([(); 5].map(|()| page.next().0), [0, 3, 7, 5, 6]);
    let said = dir.taktsim(&["view", "line.yaml", "--at", "2h", "--format", "json"]);
    let error = json(said.stderr.as_bytes());
    assert_eq!(
        (said.code, &error["type"]),
        (1, &Json::from("view.past_the_end"))
    );
}

/// The command that an error offers runs as it is pasted, also where a path has a space.
#[test]
fn a_command_that_is_offered_runs_in_a_folder_with_a_space() {
    let dir = dir();
    let store = "old stores/it";
    let ran = dir.taktsim(&["run", "line.yaml", "--store", store, "--format", "json"]);
    let id = json(ran.stdout.as_bytes())["runs"][0]["run_id"].clone();
    let id = id.as_str().unwrap();
    let trace = dir
        .path()
        .join(store)
        .join("runs")
        .join(id)
        .join("trace.takt");
    let whole = std::fs::read(&trace).unwrap();
    let offered = |kind: &str| {
        let said = dir.taktsim(&["view", "--run", id, "--store", store, "--format", "json"]);
        let error = json(said.stderr.as_bytes());
        assert_eq!(
            (&error["type"], &error["path"]),
            (&Json::from(kind), &Json::from("--run"))
        );
        let words = shell_words(error["example"].as_str().unwrap());
        assert_eq!(words[0], "taktsim");
        let words: Vec<&str> = words[1..].iter().map(String::as_str).collect();
        let again = dir.taktsim(&words);
        assert_eq!(again.code, 0, "{words:?}: {}", again.stderr);
    };
    let mut old = whole.clone();
    old[8..10].copy_from_slice(&3_u16.to_le_bytes());
    std::fs::write(&trace, old).unwrap();
    offered("trace.format");
    std::fs::remove_file(&trace).unwrap();
    offered("trace.not_kept");
    assert_eq!(std::fs::read(&trace).unwrap(), whole);
}

/// Damage that is found while it plays is said at `--run` too, and `view focus` says which
/// run it moved.
#[test]
fn a_stored_run_is_named_in_its_errors_and_by_focus() {
    let dir = dir();
    let ran = dir.taktsim(&["run", "line.yaml", "--store", "runs", "--format", "json"]);
    let id = json(ran.stdout.as_bytes())["runs"][0]["run_id"].clone();
    let args = ["--run", id.as_str().unwrap(), "--store", "runs"];
    let (view, _) = View::showing(&dir, &args, Duration::ZERO);
    let port = view.port.to_string();
    let moved = dir.taktsim(&["view", "focus", "cut", "--port", &port, "--format", "json"]);
    let moved = json(moved.stdout.as_bytes());
    assert_eq!((&moved["run"], &moved["file"]), (&id, &Json::Null));

    let trace = dir
        .path()
        .join("runs/runs")
        .join(args[1])
        .join("trace.takt");
    let mut bytes = std::fs::read(&trace).unwrap();
    let place = bytes.len() * 2 / 3;
    bytes[place] ^= 0xff;
    std::fs::write(&trace, bytes).unwrap();
    let (mut view, before) = View::showing(&dir, &args, Duration::ZERO);
    // It plays on a thread of its own, so the damage may be said before the address is.
    if before.is_empty() {
        let line = view.line();
        assert_eq!(
            (&line["type"], &line["path"]),
            (&Json::from("trace.read"), &Json::from("--run"))
        );
    } else {
        assert_eq!(before, ["trace.read"]);
    }
}

/// The bytes that a text in base64 stands for.
#[allow(clippy::unwrap_used)] // test helper
fn from_base64(text: &str) -> Vec<u8> {
    let letters = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = Vec::new();
    let (mut bits, mut have) = (0_u32, 0);
    for letter in text.trim_end_matches('=').bytes() {
        let six = letters.iter().position(|one| *one == letter).unwrap();
        bits = bits << 6 | u32::try_from(six).unwrap();
        have += 6;
        if have >= 8 {
            have -= 8;
            bytes.push(u8::try_from(bits >> have & 255).unwrap());
        }
    }
    bytes
}

/// The frames in the page that was saved as `name`: their kinds and payloads.
#[allow(clippy::unwrap_used)] // test helper
fn saved_frames(dir: &Dir, name: &str) -> Vec<(u8, Vec<u8>)> {
    let page = std::fs::read_to_string(dir.path().join(name)).unwrap();
    let (_, recording) = page.split_once("id=\"recording\">").unwrap();
    let bytes = from_base64(recording.split_once('<').unwrap().0);
    let mut rest = &bytes[..];
    let mut frames = Vec::new();
    while let Some((length, after)) = rest.split_first_chunk() {
        let length = usize::try_from(u32::from_le_bytes(*length)).unwrap();
        let (frame, after) = after.split_at(length);
        frames.push((frame[0], frame[1..].to_vec()));
        rest = after;
    }
    frames
}

/// The metrics that a page shows of a line with orders, a Machine `cut` and a Sink `sink`.
const OF_ORDERS: [&str; 7] = [
    "lead_time(sink)",
    "oee(cut)",
    "order_completion()",
    "order_lateness()",
    "order_on_time()",
    "order_on_time_in_full()",
    "order_scrapped()",
];

/// The result with only what a saved page keeps of it: the metrics with these names, of the
/// run and of each shift, and what says what the numbers are about.
#[allow(clippy::unwrap_used)] // test helper
fn kept(result: &Json, of_run: &[&str], of_shifts: &[&str]) -> Json {
    let only = |metrics: &Json, names: &[&str]| {
        let metrics = metrics.as_array().unwrap().iter();
        let some: Vec<Json> = metrics
            .filter(|m| names.contains(&m["name"].as_str().unwrap()))
            .cloned()
            .collect();
        Json::Array(some)
    };
    let mut kept = result.as_object().unwrap().clone();
    kept.retain(|key, _| ["shifts", "unreported", "warm_up"].contains(&key.as_str()));
    let metrics = only(&result["metrics"], of_run);
    assert_eq!(
        metrics.as_array().unwrap().len(),
        of_run.len(),
        "{of_run:?}"
    );
    kept.insert("metrics".to_owned(), metrics);
    if let Some(shifts) = kept.get_mut("shifts") {
        let shifts_of_run = shifts.as_array().unwrap().iter().map(|shift| {
            let mut shift = shift.as_object().unwrap().clone();
            let metrics = only(&shift["metrics"], of_shifts);
            shift.insert("metrics".to_owned(), metrics);
            Json::Object(shift)
        });
        *shifts = Json::Array(shifts_of_run.collect());
    }
    Json::Object(kept)
}

/// What the result of a saved page is.
#[allow(clippy::unwrap_used)] // test helper
fn saved_result(dir: &Dir, name: &str) -> Json {
    let (kind, end) = saved_frames(dir, name).pop().unwrap();
    assert_eq!(kind, 2);
    json(&end)["result"].clone()
}

/// A saved page holds what the server would send, but names no file to follow and keeps of the
/// result document only what the page shows.
#[test]
fn a_saved_page_holds_what_the_server_sends() {
    let dir = dir();
    dir.write(
        "line.shapes.yaml",
        "format: \"0.1\"\nshapes:\n  saw:\n    size: {width: 2, depth: 2, height: 1}\n    \
        work: {up: 0.5}\n    parts: {table: {box: {width: 2, depth: 2, height: 0.5}}}\n\
        stations: {cut: saw}\n",
    );
    dir.write(
        "line.layout.json",
        "{\"format\": \"1.0\", \"positions\": {\"cut\": {\"x\": 5, \"y\": 2}}}",
    );
    let shown = ["line.yaml", "--set", "model.seed=3", "--at", "30min"];
    let args = [&["view"], &shown[..], &["--save", "line.html"]].concat();
    let said = dir.taktsim(&args);
    assert_eq!((said.code, said.stderr.as_str()), (0, ""));
    assert!(said.stdout.contains("line.html"), "{}", said.stdout);

    let (view, _) = View::showing(&dir, &shown, Duration::ZERO);
    let mut page = view.page();
    let saved = saved_frames(&dir, "line.html");
    let kinds: Vec<_> = saved.iter().map(|(kind, _)| *kind).collect();
    assert_eq!(kinds, [0, 3, 7, 5, 9, 6, 1, 2]);
    for (kind, payload) in saved.iter().filter(|(kind, _)| *kind != 9) {
        let (sent, bytes) = page.next();
        assert_eq!(*kind, sent);
        if *kind == 0 {
            let (here, there) = (json(payload), json(&bytes));
            assert_eq!(here["file"], Json::Null);
            assert_eq!(there["file"], Json::from("line.yaml"));
            assert_eq!(
                (&here["seed"], &here["doc"]),
                (&there["seed"], &there["doc"])
            );
        } else if *kind == 5 {
            assert_eq!(json(payload)["positions"], json(&bytes)["positions"]);
        } else if *kind == 2 {
            let mut there = json(&bytes).as_object().unwrap().clone();
            let result = there.remove("result").unwrap();
            // Its order is due after the end of the run, so nothing says yet if it is on time.
            let of_line = [
                "lead_time(sink)",
                "oee(cut)",
                "order_completion()",
                "order_scrapped()",
            ];
            let result = kept(&result, &of_line, &[]);
            let mut here = json(payload).as_object().unwrap().clone();
            assert_eq!(here.remove("result").unwrap(), result);
            assert_eq!(here, there);
        } else {
            assert_eq!(*payload, bytes, "kind {kind}");
        }
    }
}

/// A saved page keeps of the result what the page shows, as `run` says it, and of a shift only
/// what its row shows: what the model declares, or else the parts that each Sink got.
#[test]
fn a_saved_page_keeps_the_results() {
    let dir = dir();
    let model = repo(&["viewer", "test", "results-by-hand.yaml"]);
    let declared = std::fs::read_to_string(model).unwrap();
    let observe = "observe: [lead_time(out), stops(press)]\n";
    assert!(declared.contains(observe));
    dir.write("declared.yaml", &declared);
    dir.write("nothing.yaml", &declared.replace(observe, ""));
    let orders = "format: \"1.0\"\nmodel: {name: m}\n\
        experiment: {type: terminating, horizon: 2h, start: \"2026-03-02T06:00:00Z\"}\n\
        orders:\n  - {id: a, quantity: 10 parts, release: \"2026-03-02\", due: \"2026-03-02T07:00\"}\n  \
        - {id: b, quantity: 200 parts, release: \"2026-03-02\", due: \"2026-03-02T07:30\"}\n\
        components: [{id: in, type: Source, releases: orders}, {id: cut, type: Machine, cycle_time: 1min}, \
        {id: sink, type: Sink}]\nflow: [[in, cut, sink]]\n";
    dir.write("orders.yaml", orders);
    // No shift has the orders, so this one shows the parts too.
    let shifts = "observe: [order_on_time()]\ncomponents: [{id: crew, type: ShiftCalendar, \
        pattern: [{shift: early, days: [mon], from: \"06:00\", to: \"14:00\"}]}, ";
    dir.write("only_orders.yaml", &orders.replace("components: [", shifts));
    let press = [
        "lead_time(out)",
        "oee(press)",
        "stop_length(press)",
        "stop_share(press)",
        "stops(press)",
    ];
    let mut with_parts = press.to_vec();
    with_parts.push("throughput(out)");
    let mut with_orders = OF_ORDERS.to_vec();
    with_orders.push("throughput(sink)");
    let cases: [(&str, &[&str], &[&str]); 4] = [
        ("declared", &press, &["lead_time(out)", "stops(press)"]),
        ("nothing", &with_parts, &["throughput(out)"]),
        ("orders", &OF_ORDERS, &[]),
        ("only_orders", &with_orders, &["throughput(sink)"]),
    ];
    for (name, of_run, of_shifts) in cases {
        let (model, page) = (format!("{name}.yaml"), format!("{name}.html"));
        let said = dir.taktsim(&["view", &model, "--save", &page]);
        assert_eq!(said.code, 0, "{}", said.stderr);
        let ran = dir.taktsim(&["run", &model, "--store", "runs", "--format", "json"]);
        let run = json(ran.stdout.as_bytes());
        assert_eq!(
            saved_result(&dir, &page),
            kept(&run, of_run, of_shifts),
            "{name}"
        );
    }
}

/// A run of the store is saved as it was; a program reads which file it is in.
#[test]
fn a_stored_run_is_saved() {
    let dir = dir();
    let ran = dir.taktsim(&["run", "line.yaml", "--store", "runs", "--format", "json"]);
    let id = json(ran.stdout.as_bytes())["runs"][0]["run_id"].clone();
    let stored = ["view", "--run", id.as_str().unwrap(), "--store", "runs"];
    let save = ["--save", "run.html", "--format", "json"];
    let said = dir.taktsim(&[&stored[..], &save].concat());
    assert_eq!((said.code, said.stdout.as_str()), (0, ""));
    let line = json(said.stderr.as_bytes());
    assert_eq!(line["type"], Json::from("view.saved"));
    assert_eq!(line["file"], Json::from("run.html"));
    let message = line["message"].as_str().unwrap();
    assert!(message.contains("the whole model"), "{message}");
    let kinds: Vec<_> = saved_frames(&dir, "run.html")
        .iter()
        .map(|(kind, _)| *kind)
        .collect();
    assert_eq!(kinds, [0, 3, 9, 1, 2]);
    let run = json(ran.stdout.as_bytes());
    let oee = |result: &Json| {
        let metrics = result["metrics"].as_array().unwrap_or_default();
        metrics.iter().find(|m| m["name"] == "oee(cut)").cloned()
    };
    assert!(oee(&run).is_some());
    assert_eq!(oee(&saved_result(&dir, "run.html")), oee(&run));
}

/// Without a run that went well there is no page, and what is there is never replaced.
#[test]
fn a_page_that_cannot_be_saved_leaves_nothing_behind() {
    let dir = dir();
    dir.write("stops.yaml", CLOCK_STOPS);
    dir.write("broken.yaml", "format: \"1.0\"\nmodel: {name: m\n");
    dir.write("drawn.yaml", &CLOCK_STOPS.replace("1000000", "0.1"));
    dir.write("drawn.shapes.yaml", "format: \"0.1\"\nshapes: 3\n");
    dir.write("there.html", "mine");
    let refused = |args: &[&str]| {
        let said = dir.taktsim(&[&["view", "--format", "json"], args].concat());
        let line = said.stderr.lines().next().unwrap_or_default();
        let kind = json(line.as_bytes())["type"].as_str().unwrap().to_owned();
        (said.code, kind)
    };
    let (code, kind) = refused(&["stops.yaml", "--save", "new.html"]);
    assert_eq!((code, kind.starts_with("run.")), (2, true), "{kind}");
    dir.write("placed.yaml", &CLOCK_STOPS.replace("1000000", "0.1"));
    dir.write("placed.layout.json", "{\"format\": ");
    dir.write("seedless.yaml", &LINE.replace(", seed: 7", ""));
    dir.write(
        "cut.yaml",
        &CUT.replace("1min", "{dist: exponential, mean: 1min}"),
    );
    assert_eq!(
        refused(&["seedless.yaml", "--save", "new.html"]),
        (1, "run.no_seed".to_owned())
    );
    for model in ["broken.yaml", "drawn.yaml", "placed.yaml"] {
        assert_eq!(refused(&[model, "--save", "new.html"]).0, 1, "{model}");
    }
    let is = |code, kind: &str| (code, kind.to_owned());
    assert_eq!(
        refused(&["line.yaml", "--save", "there.html"]),
        is(1, "view.page_exists")
    );
    assert_eq!(
        // It is seen before the run, which would fail.
        refused(&["stops.yaml", "--save", "none/new.html"]),
        is(7, "view.page_not_written")
    );
    assert_eq!(
        refused(&["line.yaml", "--save", "new.html", "--at", "2h"]),
        is(1, "view.past_the_end")
    );
    for flag in [&["--no-open"][..], &["--port", "8300"]] {
        let args = [&["line.yaml", "--save", "new.html"], flag].concat();
        assert_eq!(refused(&args), is(1, "args.conflict"));
    }
    assert!(!dir.path().join("new.html").exists());
    let mine = std::fs::read_to_string(dir.path().join("there.html")).unwrap();
    assert_eq!(mine, "mine");
}

/// The warnings of `validate` about `model`, or nothing but the errors.
#[allow(clippy::unwrap_used)] // test helper
fn validated(dir: &Dir, model: &str) -> Vec<Json> {
    let said = dir.taktsim(&["validate", model, "--format", "json"]);
    let warnings = &json(said.stdout.as_bytes())["warnings"];
    warnings.as_array().unwrap().to_vec()
}

/// Warnings as a page has them that names no file.
#[allow(clippy::unwrap_used)] // test helper
fn without_a_place(warnings: &[Json]) -> Json {
    let bare = warnings.iter().map(|warning| {
        let mut warning = warning.as_object().unwrap().clone();
        for place in ["file", "line", "column"] {
            warning.remove(place);
        }
        Json::Object(warning)
    });
    Json::Array(bare.collect())
}

/// Each warning that `validate` can give about a model is on the page, in the same words and at
/// the same place, until an edit removes its cause; also for a stored run and in a saved page,
/// which name no file. `view` prints it as `run` does. A warning without a pair of models in
/// `warnings/` fails here.
#[test]
fn a_page_has_every_warning_about_the_model() {
    let described = dir().taktsim(&["describe", "validate"]);
    let types = json(described.stdout.as_bytes())["commands"][0]["warning_types"].clone();
    let types = types.as_array().unwrap();
    assert!(types.len() >= 3, "{types:?}");
    for name in types {
        let name = name.as_str().unwrap();
        let read = |end: &str| {
            let file = repo(&["crates", "taktsim-cli", "tests", "warnings"]);
            std::fs::read_to_string(file.join(format!("{name}{end}.yaml"))).unwrap()
        };
        let (causes, mended) = (read(""), read(".mended"));
        let dir = Dir::new();
        dir.write("line.yaml", &causes);
        let warnings = validated(&dir, "line.yaml");
        assert_eq!(warnings.len(), 1, "{name}");
        assert_eq!(warnings[0]["type"], name);
        assert_ne!(warnings[0]["line"], Json::Null);
        let all = Json::Array(warnings.clone());

        let (mut view, before) = View::start(&dir);
        assert_eq!(before, [name]);
        let mut page = view.page();
        page.recording();
        assert_eq!(page.warnings, all);
        // It moves, and nothing in the model changes: no new run.
        save(&dir, "line.yaml", &format!("# A line more.\n{causes}"));
        let moved = page.warned();
        assert_eq!(moved, Json::Array(validated(&dir, "line.yaml")));
        assert_ne!(moved, all);
        assert_eq!(view.says(), name);
        // While the file does not load, `validate` warns of nothing either.
        save(
            &dir,
            "line.yaml",
            &causes.replace("type: Sink", "type: Sinc"),
        );
        assert_eq!(page.errors(), ["model.unknown_value"]);
        assert_eq!(page.warned(), Json::Array(Vec::new()));
        assert_eq!(view.says(), "model.unknown_value");
        save(&dir, "line.yaml", &causes);
        assert_eq!(page.warned(), all);
        assert_eq!(view.says(), name);
        save(&dir, "line.yaml", &mended);
        assert_eq!(page.warned(), Json::Array(Vec::new()), "{name}");
        assert_eq!(validated(&dir, "line.yaml"), Vec::<Json>::new());
        // Until the new run is there, a page that comes gets the one before, cut short. Its header
        // can come before the warnings, its end cannot.
        while page.next().0 != 2 {}
        // A page that comes now hears of none, so one that comes back forgets those it had.
        let mut late = view.page();
        late.recording();
        assert_eq!(late.warnings, Json::Array(Vec::new()));

        dir.write("line.yaml", &causes);
        let bare = without_a_place(&warnings);
        let in_page = |file: &str| {
            let frames = saved_frames(&dir, file);
            let (_, payload) = frames.iter().find(|(kind, _)| *kind == 9).unwrap();
            json(payload)["warnings"].clone()
        };
        let said = dir.taktsim(&["view", "line.yaml", "--save", "a.html", "--format", "json"]);
        assert_eq!(said.lines()[0], warnings[0]);
        assert_eq!(in_page("a.html"), bare);

        let run = ["run", "line.yaml", "--store", "runs", "--format", "json"];
        let ran = dir.taktsim(&run);
        let id = json(ran.stdout.as_bytes())["runs"][0]["run_id"].clone();
        let stored = ["--run", id.as_str().unwrap(), "--store", "runs"];
        let save = ["--save", "b.html", "--format", "json"];
        let said = dir.taktsim(&[&["view"], &stored[..], &save].concat());
        assert_eq!(Json::Array(vec![said.lines()[0].clone()]), bare);
        assert_eq!(in_page("b.html"), bare);
        let (view, before) = View::showing(&dir, &stored, Duration::ZERO);
        assert_eq!(before, [name]);
        let mut page = view.page();
        assert_eq!(page.warned(), bare);
    }
}

/// A model that loads and cannot be run, here one without a seed, warns as well, although no
/// recording ever began.
#[test]
fn a_model_that_cannot_be_run_warns_too() {
    let dir = dir();
    let calendar = "  - {id: day, type: ShiftCalendar, pattern: [{shift: early, days: [mon], from: \"06:00\", to: \"14:00\"}]}\n";
    let random = "  - {id: cut, type: Machine, cycle_time: {dist: exponential, mean: 1min}}\n";
    dir.write("cut.yaml", &format!("components:\n{random}{calendar}"));
    dir.write("line.yaml", &LINE.replace(", seed: 7", ""));
    let warnings = validated(&dir, "line.yaml");
    assert_eq!(warnings[0]["type"], "model.unused_calendar");
    let (view, _) = View::start(&dir);
    let mut page = view.page();
    assert_eq!(page.warned(), Json::Array(warnings));
    assert_eq!(page.errors(), ["run.no_seed"]);
}

/// A warning about an included file names that file and the line there, as `validate` does.
#[test]
fn a_warning_about_an_included_file_names_it() {
    let dir = dir();
    let calendar = "  - {id: day, type: ShiftCalendar, pattern: [{shift: early, days: [mon], from: \"06:00\", to: \"14:00\"}]}\n";
    let cut = CUT
        .replace("components: [", "components:\n  - ")
        .replace("]\n", "\n");
    dir.write("cut.yaml", &format!("{cut}{calendar}"));
    let warnings = validated(&dir, "line.yaml");
    assert_eq!(warnings[0]["line"], Json::from(3));
    assert!(warnings[0]["file"].as_str().unwrap().ends_with("cut.yaml"));
    let (view, before) = View::start(&dir);
    assert_eq!(before, ["model.unused_calendar"]);
    assert_eq!(view.page().warned(), Json::Array(warnings));
}

/// A line with ten measured days, of which the last four went worse than the others. What it
/// prints goes into `fit.json`, as a shell does it.
#[allow(clippy::unwrap_used)] // test helper
fn measured() -> Dir {
    let dir = Dir::new();
    for file in ["line.yaml", "later.csv", "line.checks.yaml"] {
        let from = repo(&["crates", "taktsim-cli", "tests", "fit", file]);
        std::fs::copy(from, dir.path().join(file)).unwrap();
    }
    dir
}

/// Runs the line of [`measured`] and compares it with the days: its run, and the document.
#[allow(clippy::unwrap_used)] // test helper
fn compared(dir: &Dir) -> (String, Json) {
    let text = |json: &Json| json.as_str().unwrap().to_owned();
    let ran = dir.taktsim(&["run", "line.yaml", "--seed", "1..3", "--format", "json"]);
    let experiment = text(&ran.json()["experiment_id"]);
    let args = [
        "compare",
        &experiment,
        "later.csv",
        "--checks",
        "line.checks.yaml",
        "--format",
        "json",
    ];
    let compared = dir.taktsim(&args);
    // A gap fails it, and too little data to tell does not.
    assert!([0, 5].contains(&compared.code), "{}", compared.stderr);
    dir.write("fit.json", &compared.stdout);
    let one = dir.taktsim(&["run", "line.yaml", "--format", "json"]);
    (text(&one.json()["runs"][0]["run_id"]), compared.json())
}

/// What a page gets of a comparison with some periods: each value as the document has it, but
/// for its numbers of single runs and periods.
#[allow(clippy::unwrap_used)] // test helper
fn shown_part(document: &Json) -> Json {
    let checks = document["checks"].as_array().unwrap().iter().map(|check| {
        let mut check = check.as_object().unwrap().clone();
        for side in ["simulated", "measured"] {
            let side = check.get_mut(side).unwrap();
            let mut values = side.as_object().unwrap().clone();
            values.retain(|key, _| !["values", "undefined", "ignored"].contains(&key.as_str()));
            *side = Json::Object(values);
        }
        check.remove("per_shift");
        Json::Object(check)
    });
    let checks = Json::Array(checks.collect());
    let of_fit = document["fit_periods"].as_object();
    let which = of_fit.map_or_else(
        || Json::from("compared"),
        |periods| periods["judged"].clone(),
    );
    let periods = document["periods"].as_array().unwrap();
    let last = periods.last().unwrap();
    let last = Json::Array(vec![last["from"].clone(), last["to"].clone()]);
    Json::object([
        ("which", which),
        ("periods", Json::from(u32::try_from(periods.len()).unwrap())),
        ("first", periods[0]["from"].clone()),
        ("last", last),
        ("shifts", Json::from(false)),
        ("runs", document["compared"]["replications"].clone()),
        ("checks", checks),
        ("notes", Json::Array(Vec::new())),
    ])
}

/// What a page is told beside its next recording of how well the line fits.
fn told_of_fit(page: &mut Page) -> Json {
    let mut after_header = false;
    // The signs of life that come all the time would keep it waiting for ever.
    let started = Instant::now();
    loop {
        assert!(started.elapsed() < PATIENCE, "nothing was told of the fit");
        match page.any() {
            (0, _) => after_header = true,
            (10, fit) => {
                assert!(after_header, "it belongs to a recording");
                return json(&fit);
            }
            (1 | 2, _) => assert!(!after_header, "nothing was told before the first block"),
            _ => {}
        }
    }
}

/// A rejected calibration: the values, gaps and verdicts of its document, those of the periods
/// that the fit did not see first. An edit of the line makes them another line's, until it is
/// taken back; another seed does not.
#[test]
fn a_page_shows_how_well_the_line_fits() {
    let dir = measured();
    let fit = dir.taktsim(&[
        "calibrate",
        "line.yaml",
        "later.csv",
        "--checks",
        "line.checks.yaml",
        "--seed",
        "1..5",
        "--max-runs",
        "400",
        "--max-seconds",
        "600",
        "--out",
        "fitted.yaml",
        "--format",
        "json-summary",
    ]);
    assert_eq!(fit.code, 5, "{}", fit.stderr);
    dir.write("fit.json", &fit.stdout);
    let document = fit.json();
    let shown = ["fitted.yaml", "--fit", "fit.json"];
    let (view, _) = View::showing(&dir, &shown, Duration::ZERO);
    let mut page = view.page();
    let told = told_of_fit(&mut page);
    let expected = Json::object([
        (
            "parts",
            Json::Array(vec![
                shown_part(&document["held_out_periods"]),
                shown_part(&document["fitted_periods"]),
            ]),
        ),
        ("verdict", Json::from("rejected")),
        ("reason", Json::from("differs")),
        ("doubts", Json::from(0)),
    ]);
    assert_eq!(told, expected);
    assert_ne!(told["parts"][0]["checks"][0]["gap"], Json::Null);

    let text = std::fs::read_to_string(dir.path().join("fitted.yaml")).unwrap();
    save(&dir, "fitted.yaml", &text.replace("35s", "36s"));
    let other = Json::object([("other_line", Json::from(true))]);
    assert_eq!(told_of_fit(&mut page), other);
    save(&dir, "fitted.yaml", &text.replace("seed: 1", "seed: 2"));
    assert_eq!(told_of_fit(&mut page), expected);
}

/// What a page hears of a calibration beside its values: what in the data may be wrong, what the
/// program warns of, another version that judged it, and where a value stopped at its limit, in a
/// rejected fit alone. A part that a later version names is shown as any comparison.
#[test]
fn a_page_hears_what_a_calibration_doubts() {
    let dir = measured();
    let args = "calibrate line.yaml later.csv --checks line.checks.yaml --seed 1..5 --max-runs 400 \
                --max-seconds 600 --out fitted.yaml --format json";
    let fit = dir.taktsim(&args.split_whitespace().collect::<Vec<&str>>());
    assert_eq!(fit.code, 5, "{}", fit.stderr);
    let mut document = fit.json().as_object().unwrap().clone();
    let set = |within: &mut Json, key: &str, to: Json| {
        let mut all = within.as_object().unwrap().clone();
        all.insert(key.to_owned(), to);
        *within = Json::Object(all);
    };
    let faults = json(
        br#"[{"kind": "gap", "certain": false, "checks": [0], "message": "no rows", "fix": "look"}]"#,
    );
    set(document.get_mut("data").unwrap(), "perhaps_wrong", faults);
    let warning = |name: &str| {
        let text = format!(r#"{{"kind": "warning", "type": "{name}", "message": "of {name}"}}"#);
        json(text.as_bytes())
    };
    let warnings = ["compare.not_shown_within", "compare.another"].map(warning);
    let held_out = document.get_mut("held_out_periods").unwrap();
    set(held_out, "warnings", Json::Array(warnings.to_vec()));
    let mut periods = held_out["fit_periods"].clone();
    set(&mut periods, "judged", Json::from("some_new_part"));
    set(held_out, "fit_periods", periods);
    document.insert("taktsim_version".to_owned(), Json::from("9.9.9"));
    let mut value = document["values"][0].clone();
    let path = value["places"][0]["path"].clone();
    set(&mut value, "factor", Json::from(2.0));
    set(
        &mut value,
        "within",
        Json::Array(vec![Json::from(0.5), Json::from(2.0)]),
    );
    document.insert("values".to_owned(), Json::Array(vec![value]));

    let mut heard = |reason: &str| {
        document.insert("reason".to_owned(), Json::from(reason));
        dir.write("fit.json", &Json::Object(document.clone()).to_string());
        let shown = ["fitted.yaml", "--fit", "fit.json"];
        let (view, _) = View::showing(&dir, &shown, Duration::ZERO);
        told_of_fit(&mut view.page())
    };
    let told = heard("differs");
    assert_eq!(told["doubts"], Json::from(1));
    assert_eq!(told["made_with"], "9.9.9");
    assert_eq!(told["at_limit"], Json::Array(vec![path]));
    let note = Json::object([("message", Json::from("of compare.another"))]);
    assert_eq!(told["parts"][0]["notes"], Json::Array(vec![note]));
    assert_eq!(told["parts"][0]["which"], "compared");
    assert_eq!(told["parts"][1]["which"], "fitted");
    assert_eq!(heard("reaches_limit")["at_limit"], Json::Null);
}

/// A comparison alone, beside a stored run and in a saved page, which says which periods it is
/// of only if the checks file fits a model to some. Windows PowerShell writes what a
/// program prints as UTF-16, which is read too.
#[test]
fn a_comparison_is_shown_beside_a_run_and_saved() {
    let dir = measured();
    let (_, document) = compared(&dir);
    assert_eq!(shown_part(&document)["which"], "held_out");
    let checks = std::fs::read_to_string(dir.path().join("line.checks.yaml")).unwrap();
    dir.write("line.checks.yaml", checks.split_once("fit:").unwrap().0);
    let (run, document) = compared(&dir);
    assert_eq!(shown_part(&document)["which"], "compared");
    let parts = Json::Array(vec![shown_part(&document)]);
    let expected = Json::object([("parts", parts)]);
    let (view, _) = View::showing(&dir, &["--run", &run, "--fit", "fit.json"], Duration::ZERO);
    assert_eq!(told_of_fit(&mut view.page()), expected);
    drop(view);

    let text = std::fs::read_to_string(dir.path().join("fit.json")).unwrap();
    let wide = format!("\u{feff}{}", text.replace('\n', "\r\n"));
    let bytes: Vec<u8> = wide.encode_utf16().flat_map(u16::to_le_bytes).collect();
    std::fs::write(dir.path().join("wide.json"), bytes).unwrap();
    for (from, page) in [("fit.json", "one.html"), ("wide.json", "other.html")] {
        let said = dir.taktsim(&["view", "line.yaml", "--fit", from, "--save", page]);
        assert_eq!((said.code, said.stderr.as_str()), (0, ""));
        assert!(said.stdout.contains("what was measured"), "{}", said.stdout);
        let frames = saved_frames(&dir, page);
        let at = |kind| frames.iter().position(|(one, _)| *one == kind).unwrap();
        assert!(at(0) < at(10) && at(10) < at(1), "before its first block");
        assert_eq!(json(&frames[at(10)].1), expected);
    }
}

/// A file that says nothing of how well this line fits is refused before a page opens.
#[test]
fn a_document_that_is_not_about_this_line_is_refused() {
    let dir = measured();
    let (_, document) = compared(&dir);
    let mut ended = document.as_object().unwrap().clone();
    ended.insert("checks".to_owned(), Json::from("none"));
    dir.write("wrong.json", &Json::Object(ended).to_string());
    dir.write("run.json", "{\"format\": \"taktsim-run/1\"}");
    let other = ["--set", "components.saw.cycle_time=36s"];
    for (fit, more, code, error, found) in [
        ("none.json", &[][..], 7, "view.fit_io", ""),
        ("later.csv", &[], 1, "view.fit_format", "no JSON"),
        ("run.json", &[], 1, "view.fit_format", "`taktsim-run/1`"),
        ("wrong.json", &[], 1, "view.fit_format", "checks: "),
        (
            "fit.json",
            &other,
            1,
            "view.fit_of_another_model",
            "the system hash ",
        ),
    ] {
        let shown = ["view", "line.yaml", "--no-open", "--format", "json"];
        let args = [&shown[..], &["--fit", fit], more].concat();
        let outcome = dir.taktsim(&args);
        assert_eq!(outcome.code, code, "{args:?}: {}", outcome.stderr);
        let said = json(outcome.stderr.trim().as_bytes());
        assert_eq!(said["type"], error);
        assert_eq!(said["path"], "--fit");
        let example = said["example"].as_str().unwrap();
        assert!(example.starts_with("taktsim "), "{example}");
        let was = said["found"].as_str().unwrap();
        assert!(was.contains(found), "{was}");
        assert_eq!(outcome.stdout, "");
    }
}

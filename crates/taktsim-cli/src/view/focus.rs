//! `taktsim view focus`: asks a running `taktsim view` to take a person to a component at a
//! moment, and that program's answer (ADR-0064). Both ends are here.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use taktsim_model::{Format as ModelFormat, Json, parse};
use taktsim_run::{Diagnostic, Failure, FailureClass};
use taktsim_units::SimDuration;

use super::focused::Focused;
use super::http::Hurried;
use super::shown::{Moved, Shown, Source};
use crate::args::{Format, ViewFocusArgs};
use crate::{fail, print};

/// How long an edit that brings the component may take to be shown.
const EDIT: Duration = Duration::from_secs(2);
/// How long the running program may take to answer.
const PATIENCE: Duration = Duration::from_secs(5);
/// The longest answer: the ids of a very large model.
const MAX_ANSWER: u64 = 16 * 1024 * 1024;

/// Takes the open pages to a component, and says how many there are.
pub(crate) fn focus(args: &ViewFocusArgs, format: Format) -> u8 {
    let moved = match ask(args.port, &wish(Some(&args.component), args.at)) {
        Ok(Some(moved)) => moved,
        Ok(None) => {
            return fail(
                &not_running(args.port, "another program, or another version"),
                format,
            );
        }
        Err(error) => {
            let found = if error.kind() == io::ErrorKind::TimedOut {
                "no answer within 5 s".to_owned()
            } else if error.kind() == io::ErrorKind::UnexpectedEof {
                "no answer".to_owned()
            } else {
                error.kind().to_string()
            };
            return fail(&not_running(args.port, &found), format);
        }
    };
    match moved {
        Moved::Pages(pages, source) => {
            let focused = Focused {
                source,
                component: args.component.clone(),
                at: args.at,
                pages,
            };
            let text = if format.is_json() {
                focused.to_text()
            } else {
                focused.sentence()
            };
            print(&text, format)
        }
        Moved::Nothing => fail(&nothing_shown(), format),
        Moved::Unknown(ids) => fail(&unknown(&args.component, &ids), format),
        Moved::Beyond(lasts) => {
            let lasts = SimDuration::from_secs_f64(lasts).unwrap_or(SimDuration::ZERO);
            fail(&past_the_end(args.at.unwrap_or(lasts), lasts), format)
        }
    }
}

/// Where a page is to go, as the payload of its frame: a component, a moment, or both.
pub(super) fn wish(component: Option<&str>, at: Option<SimDuration>) -> String {
    let time = at.map(SimDuration::as_secs_f64);
    Json::object([("component", component.map_or(Json::Null, Json::from))])
        .with("time", &time.map_or(Json::Null, Json::from))
        .to_string()
}

fn not_running(port: u16, found: &str) -> Failure {
    let line = Diagnostic::error(
        "view.not_running",
        format!("no `taktsim view` answers on port {port} of this machine"),
    )
    .at("--port")
    .found(found)
    .allowed("the port that a running `taktsim view` said")
    .example("taktsim view line.yaml");
    Failure::new(FailureClass::Io, vec![line])
}

fn nothing_shown() -> Failure {
    let line = Diagnostic::error(
        "view.nothing_shown",
        "the running `taktsim view` shows no line yet: its model does not load, or cannot be run",
    )
    .at("<component>")
    .allowed("a component of a model that is shown")
    .example("taktsim validate line.yaml");
    Failure::new(FailureClass::Invalid, vec![line])
}

fn unknown(component: &str, ids: &[String]) -> Failure {
    let mut line = Diagnostic::error(
        "view.unknown_component",
        format!("the model that is shown has no component `{component}`"),
    )
    .at("<component>")
    .found(component)
    .allowed(ids.join(", "));
    if let Some(id) = ids.first() {
        line = line.example(id);
    }
    Failure::new(FailureClass::Invalid, vec![line])
}

pub(super) fn past_the_end(at: SimDuration, lasts: SimDuration) -> Failure {
    let line = Diagnostic::error(
        "view.past_the_end",
        format!("the run that is shown lasts {lasts}"),
    )
    .at("--at")
    .found(at.to_string())
    .allowed(format!("a time from 0s to {lasts}"))
    .example(lasts.to_string());
    Failure::new(FailureClass::Invalid, vec![line])
}

/// Asks the program on `port`; `None` if what answers is no `taktsim view`.
fn ask(port: u16, wish: &str) -> io::Result<Option<Moved>> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, PATIENCE)?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let request = format!(
        "POST /focus HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{wish}",
        wish.len()
    );
    stream.write_all(request.as_bytes())?;
    let mut answer = Vec::new();
    let until = Instant::now() + PATIENCE;
    let hurried = Hurried {
        stream: &stream,
        until,
    };
    hurried.take(MAX_ANSWER).read_to_end(&mut answer)?;
    if answer.is_empty() {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let text = String::from_utf8_lossy(&answer);
    let body = text
        .strip_prefix("HTTP/1.1 200 OK\r\n")
        .and_then(|rest| rest.split_once("\r\n\r\n"));
    Ok(body.and_then(|(_, body)| read_answer(body)))
}

pub(super) fn json(text: &str) -> Option<Json> {
    Some(parse(text, ModelFormat::Json).ok()?.to_json())
}

/// The running program's side: the answer to a wish; `None` if it is not one.
pub(super) fn answer(wish: &[u8], shown: &Shown) -> Option<String> {
    let wish = json(std::str::from_utf8(wish).ok()?)?;
    let wish = wish.as_object()?;
    let component = wish.get("component")?.as_str()?;
    // It is there, and may be null.
    let time = wish.get("time")?;
    let at = time.as_f64().filter(|time| *time >= 0.0);
    if at.is_none() && *time != Json::Null {
        return None;
    }
    let payload = Json::object([("component", Json::from(component))])
        .with("time", &at.map_or(Json::Null, Json::from))
        .to_string();
    let moved = shown.focus(component, at, payload.as_bytes(), EDIT);
    Some(write_answer(&moved))
}

/// What an answer calls itself, so that no other program's is taken for one.
const ANSWER: &str = "taktsim-view";

fn write_answer(moved: &Moved) -> String {
    let answer = Json::object([("answer", Json::from(ANSWER))]);
    match moved {
        Moved::Pages(pages, source) => answer
            .with("pages", pages)
            .with_optional("file", source.file.as_ref())
            .with_optional("run", source.run.as_ref()),
        Moved::Nothing => answer.with("nothing", &true),
        Moved::Unknown(ids) => answer.with("components", ids),
        Moved::Beyond(lasts) => answer.with("lasts", &Json::from(*lasts)),
    }
    .to_string()
}

/// What another program answered; `None` if it is no `taktsim view`, or one that says
/// something this one does not know.
fn read_answer(text: &str) -> Option<Moved> {
    let answer = json(text)?;
    if answer["answer"] != ANSWER {
        return None;
    }
    let answer = answer.as_object()?;
    if let Some(pages) = answer.get("pages") {
        let Json::Integer(pages) = pages else {
            return None;
        };
        let named = |key| answer.get(key).and_then(Json::as_str).map(str::to_owned);
        let source = Source {
            file: named("file"),
            run: named("run"),
        };
        if source == Source::default() {
            return None;
        }
        return Some(Moved::Pages(u64::try_from(*pages).ok()?, source));
    }
    if let Some(ids) = answer.get("components") {
        let ids = ids.as_array()?.iter();
        let ids = ids.map(|id| id.as_str().map(str::to_owned));
        return Some(Moved::Unknown(ids.collect::<Option<_>>()?));
    }
    if let Some(lasts) = answer.get("lasts") {
        return Some(Moved::Beyond(lasts.as_f64()?));
    }
    answer.get("nothing").map(|_| Moved::Nothing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_read_as_it_was_written() {
        for moved in [
            Moved::Pages(
                0,
                Source {
                    file: None,
                    run: Some("core-1".to_owned()),
                },
            ),
            Moved::Pages(
                12,
                Source {
                    file: Some("line.yaml".to_owned()),
                    run: None,
                },
            ),
            Moved::Nothing,
            Moved::Unknown(vec!["cut".to_owned(), "weld \"2\"".to_owned()]),
            Moved::Beyond(28_800.5),
        ] {
            assert_eq!(read_answer(&write_answer(&moved)), Some(moved));
        }
        for text in [
            "",
            "{}",
            "[]",
            "<html>",
            "{\"answer\": \"taktsim-view\"}",
            "{\"answer\": \"taktsim-view\", \"later\": 1}",
            "{\"pages\": 12, \"file\": \"line.yaml\"}",
            "{\"answer\": \"taktsim-view\", \"pages\": 12}",
            "{\"other\": 1}",
        ] {
            assert_eq!(read_answer(text), None, "{text}");
        }
    }

    #[test]
    fn what_is_no_wish_is_refused() {
        let shown = Shown::new(b"");
        for wish in [
            "",
            "{}",
            "[]",
            "{\"component\": \"cut\"}",
            "{\"component\": null, \"time\": null}",
            "{\"component\": 1, \"time\": null}",
            "{\"component\": \"cut\", \"time\": -1}",
            "{\"component\": \"cut\", \"time\": \"1h\"}",
        ] {
            assert_eq!(answer(wish.as_bytes(), &shown), None, "{wish}");
        }
    }
}

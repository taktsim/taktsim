//! The local server (ADR-0063 §1, §3): it listens on this machine only, and gives this
//! server's own page the page's files and the recording. A thread for each connection.

use std::io;
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use taktsim_model::Json;

use super::day::Wishes;
use super::focus;
use super::http::{self, Asked, Refusal};
use super::layout::{LayoutFile, Written};
use super::page;
use super::say::Voice;
use super::shown::{Kind, Page, Shown, frame};

/// How long a connection may take to say what it wants, from its first byte to its last.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long one write may wait for a page that takes nothing: long enough for one that is
/// busy drawing. A write that got a part through is tried once more, so an answer that
/// nobody takes ends within a few minutes.
const STUCK: Duration = Duration::from_mins(1);
/// How often a page hears from the program when there is nothing new.
const ALIVE: Duration = Duration::from_secs(5);
/// How long the end of a connection may take to be noticed.
const SETTLE: Duration = Duration::from_millis(100);
/// The most connections at once: each open page keeps one.
const CONNECTIONS: usize = 64;

/// The port to try first, so that the address stays the same from one start to the next: a
/// browser keeps what a page stores per address, port included.
pub(crate) const USUAL_PORT: u16 = 8300;

/// Listens on `port` of this machine, or else on the usual one, or on any free one if
/// that is taken.
pub(super) fn listen(port: Option<u16>) -> io::Result<(TcpListener, u16)> {
    match port {
        Some(port) => listen_on(port),
        None => listen_near(USUAL_PORT),
    }
}

fn listen_near(usual: u16) -> io::Result<(TcpListener, u16)> {
    listen_on(usual).or_else(|_| listen_on(0))
}

/// 127.0.0.1 cannot be reached from another machine.
fn listen_on(port: u16) -> io::Result<(TcpListener, u16)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let port = listener.local_addr()?.port();
    Ok((listener, port))
}

/// What the page may ask to have done.
#[derive(Clone, Default)]
pub(super) struct Desk {
    /// The layout file to write, if the page shows a model that has one.
    pub(super) layout: Option<(Arc<LayoutFile>, Voice)>,
    /// The stops to strike out, if it shows a day with stops.
    pub(super) without: Option<Arc<Wishes>>,
}

/// Answers whoever connects, until the process ends.
pub(super) fn serve(listener: &TcpListener, port: u16, shown: &Arc<Shown>, desk: &Desk) {
    let open = Arc::new(AtomicUsize::new(0));
    loop {
        let Ok((stream, _)) = listener.accept() else {
            // Out of handles, say: one may be free again soon.
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if open.fetch_add(1, Ordering::Relaxed) >= CONNECTIONS {
            open.fetch_sub(1, Ordering::Relaxed);
            continue;
        }
        let (shown, count) = (Arc::clone(shown), Arc::clone(&open));
        let desk = desk.clone();
        let answering = std::thread::Builder::new().spawn(move || {
            // An error means that whoever asked is gone.
            let _ = answer(stream, port, &shown, &desk);
            count.fetch_sub(1, Ordering::Relaxed);
        });
        if answering.is_err() {
            open.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

fn answer(mut stream: TcpStream, port: u16, shown: &Shown, desk: &Desk) -> io::Result<()> {
    stream.set_write_timeout(Some(STUCK))?;
    let request = http::read_request(&mut http::Hurried {
        stream: &stream,
        until: Instant::now() + PATIENCE,
    });
    let asked = request
        .as_ref()
        .ok_or(Refusal::Malformed)
        .and_then(|request| request.allowed(port));
    match asked {
        Ok(Asked::Recording) => {
            http::begin_stream(&mut stream)?;
            show(&stream, shown)
        }
        Ok(Asked::Focus(body)) => {
            // The threads of pages that were just closed get time to notice.
            std::thread::sleep(SETTLE);
            match focus::answer(body, shown) {
                Some(answer) => http::send(&mut stream, "application/json", answer.as_bytes()),
                None => http::refuse(&mut stream, Refusal::Malformed),
            }
        }
        Ok(Asked::Without(body)) => match &desk.without {
            Some(wishes) => say_written(&mut stream, wishes.take_down(body)),
            None => http::refuse(&mut stream, Refusal::NotFound),
        },
        Ok(Asked::Layout(body)) => match &desk.layout {
            Some((layout, voice)) => say_written(&mut stream, layout.write(body, shown, voice)),
            None => http::refuse(&mut stream, Refusal::NotFound),
        },
        Ok(Asked::File(path)) => match page::file(path) {
            Some((kind, bytes)) => http::send(&mut stream, kind, bytes),
            None => http::refuse(&mut stream, Refusal::NotFound),
        },
        // The page shows a person why.
        Err(Refusal::TooLong) => say_written(&mut stream, Written::TooLong),
        Err(refusal) => http::refuse(&mut stream, refusal),
    }
}

/// Tells the page what came of its wish to have something written, or stops struck out.
fn say_written(stream: &mut impl io::Write, written: Written) -> io::Result<()> {
    let (status, key, said) = match written {
        Written::Done(version) => ("200 OK", "version", version),
        Written::Malformed(why) => ("400 Bad Request", "message", why),
        Written::TooLong => (
            "413 Content Too Large",
            "message",
            "the positions would take over 1 MiB".to_owned(),
        ),
        Written::Changed => (
            "409 Conflict",
            "message",
            "the file was changed in the meantime".to_owned(),
        ),
        Written::Failed(why) => ("500 Internal Server Error", "message", why),
    };
    let body = Json::object([(key, Json::from(said))]).to_string();
    http::answer(stream, status, "application/json", body.as_bytes())
}

/// Sends what is shown, and all that follows, until the page is gone. A thread of its own
/// notices that at once: a page says no more after its request, so there is nothing to
/// read but the end. Writing alone would notice it only seconds later.
fn show(stream: &TcpStream, shown: &Shown) -> io::Result<()> {
    let mut page = shown.open();
    let id = page.id();
    stream.set_read_timeout(None)?;
    std::thread::scope(|scope| {
        std::thread::Builder::new().spawn_scoped(scope, || {
            let _ = io::copy(&mut &*stream, &mut io::sink());
            shown.close(id);
            let _ = stream.shutdown(Shutdown::Both);
        })?;
        let sent = send_recordings(&mut &*stream, &mut page);
        let _ = stream.shutdown(Shutdown::Both);
        sent
    })
}

fn send_recordings(stream: &mut impl io::Write, page: &mut Page<'_>) -> io::Result<()> {
    let alive = frame(Kind::Alive, &[]);
    loop {
        let next = page.next(ALIVE);
        stream.write_all(next.as_ref().unwrap_or(&alive))?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A byte now and then does not keep a connection.
    #[test]
    fn a_request_has_a_time_to_be_said_in() {
        let (listener, port) = listen_on(0).unwrap();
        let _silent = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let (stream, _) = listener.accept().unwrap();
        let read = |until| {
            let stream = &stream;
            io::Read::read(&mut http::Hurried { stream, until }, &mut [0]).unwrap_err()
        };
        assert_eq!(read(Instant::now()).kind(), io::ErrorKind::TimedOut);
        let soon = Instant::now() + Duration::from_millis(20);
        assert_eq!(read(soon).kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn the_usual_port_comes_first_and_a_free_one_when_it_is_taken() {
        let (taken, usual) = listen_on(0).unwrap();
        let (_other, port) = listen_near(usual).unwrap();
        assert_ne!(port, usual);
        assert!(
            listen(Some(usual)).is_err(),
            "one that is asked for is not replaced"
        );
        drop(taken);
        // Another program may take a port just when it is free, but not each time.
        assert!((0..10).any(|_| {
            let usual = listen_on(0).unwrap().1;
            listen_near(usual).unwrap().1 == usual
        }));
    }
}

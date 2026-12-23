//! The local server (ADR-0063 §1, §3): it listens on this machine only, and gives this
//! server's own page the page's files and the recording. A thread for each connection.

use std::io;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::http::{self, Refusal};
use super::page;
use super::shown::{Kind, Place, Shown, frame};

/// How long a connection may take to say what it wants.
const PATIENCE: Duration = Duration::from_secs(5);
/// How often a page hears from the program when there is nothing new.
const ALIVE: Duration = Duration::from_secs(5);
/// The most connections at once: each open page keeps one.
const CONNECTIONS: usize = 64;

/// Listens on `port` of this machine, or on any free one: 127.0.0.1 cannot be reached
/// from another machine.
pub(super) fn listen(port: Option<u16>) -> io::Result<(TcpListener, u16)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port.unwrap_or(0)))?;
    let port = listener.local_addr()?.port();
    Ok((listener, port))
}

/// Answers whoever connects, until the process ends.
pub(super) fn serve(listener: &TcpListener, port: u16, shown: &Arc<Shown>) {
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
        let answering = std::thread::Builder::new().spawn(move || {
            // An error means that whoever asked is gone.
            let _ = answer(stream, port, &shown);
            count.fetch_sub(1, Ordering::Relaxed);
        });
        if answering.is_err() {
            open.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

fn answer(mut stream: TcpStream, port: u16, shown: &Shown) -> io::Result<()> {
    stream.set_read_timeout(Some(PATIENCE))?;
    let request = http::read_head(&mut stream);
    let path = request
        .as_ref()
        .ok_or(Refusal::Malformed)
        .and_then(|request| request.allowed(port));
    match path {
        Ok("/recording") => {
            http::begin_stream(&mut stream)?;
            send_recordings(&mut stream, shown)
        }
        Ok(path) => match page::file(path) {
            Some((kind, bytes)) => http::send(&mut stream, kind, bytes),
            None => http::refuse(&mut stream, Refusal::NotFound),
        },
        Err(refusal) => http::refuse(&mut stream, refusal),
    }
}

/// Sends what is shown, and all that follows, until the page is gone.
fn send_recordings(stream: &mut impl io::Write, shown: &Shown) -> io::Result<()> {
    let alive = frame(Kind::Alive, &[]);
    let mut place = Place::default();
    loop {
        let next = shown.next(&mut place, ALIVE);
        stream.write_all(next.as_ref().unwrap_or(&alive))?;
    }
}

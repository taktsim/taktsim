//! The local server (ADR-0063 §1, §3): it listens on this machine only, and gives this
//! server's own page the page's files and the recording. A thread for each connection.

use std::io;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::http::{self, Refusal};
use super::page;
use super::shown::{Kind, Place, Shown, frame};

/// How long a connection may take to say what it wants, from its first byte to its last.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long one write may wait for a page that takes nothing: long enough for one that is
/// busy drawing. A write that got a part through is tried once more, so an answer that
/// nobody takes ends within about two minutes.
const STUCK: Duration = Duration::from_mins(1);
/// How often a page hears from the program when there is nothing new.
const ALIVE: Duration = Duration::from_secs(5);
/// The most connections at once: each open page keeps one.
const CONNECTIONS: usize = 64;

/// The port to try first, so that the address stays the same from one start to the next: a
/// browser keeps what a page stores per address, port included.
const USUAL_PORT: u16 = 8300;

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
    stream.set_write_timeout(Some(STUCK))?;
    let request = http::read_head(&mut Hurried {
        stream: &stream,
        until: Instant::now() + PATIENCE,
    });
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

/// Reads until a moment, however slowly the bytes come.
struct Hurried<'a> {
    stream: &'a TcpStream,
    until: Instant,
}

impl io::Read for Hurried<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(buffer)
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
            io::Read::read(&mut Hurried { stream, until }, &mut [0]).unwrap_err()
        };
        assert_eq!(read(Instant::now()).kind(), io::ErrorKind::TimedOut);
        // How a system calls it while it waits differs.
        read(Instant::now() + Duration::from_millis(20));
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

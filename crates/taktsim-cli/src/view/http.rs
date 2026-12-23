//! The little of HTTP that one page on this machine needs (ADR-0063 §3): a request's
//! head, who may ask, and an answer. Written here instead of a server library, so that
//! what is accepted can be read in one place.

use std::io::{self, Read, Write};
use std::net::TcpStream;

/// The longest head of a request, in bytes. A browser's is under 2 KiB.
const MAX_HEAD: usize = 16 * 1024;

/// What the page may do: ask its own address, and nothing else (D6). A browser refuses
/// everything not named here, so a mistake in the page cannot send anything away.
const PAGE_RULE: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
     font-src 'self'; connect-src 'self'; img-src 'self' data: blob:; base-uri 'none'; \
     form-action 'none'; frame-ancestors 'none'";

/// The head of a request: what is asked for, and the headers, names in lower case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Request {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
}

/// Why a request is not answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refusal {
    /// Not a request this server reads.
    Malformed,
    /// It names another host, so its sender was led here by a name of its own.
    OtherHost,
    /// It comes from a page that is not this server's.
    OtherPage,
    /// It asks for something else than reading.
    Method,
    /// There is nothing at its address.
    NotFound,
}

impl Refusal {
    /// The status line's code and words.
    const fn status(self) -> &'static str {
        match self {
            Self::Malformed => "400 Bad Request",
            Self::OtherHost | Self::OtherPage => "403 Forbidden",
            Self::Method => "405 Method Not Allowed",
            Self::NotFound => "404 Not Found",
        }
    }
}

/// Reads the head of a request; `None` if it is cut short, too long or no request.
pub(super) fn read_head(stream: &mut impl Read) -> Option<Request> {
    let mut head = Vec::new();
    let mut part = [0_u8; 1024];
    loop {
        let read = stream.read(&mut part).ok().filter(|read| *read > 0)?;
        head.extend_from_slice(part.get(..read)?);
        if let Some(end) = head.windows(4).position(|four| four == b"\r\n\r\n") {
            head.truncate(end);
            return parse(std::str::from_utf8(&head).ok()?);
        }
        if head.len() > MAX_HEAD {
            return None;
        }
    }
}

/// The request in `head`, its lines without the empty one that ends it.
fn parse(head: &str) -> Option<Request> {
    let mut lines = head.split("\r\n");
    let mut words = lines.next()?.split(' ');
    let (method, target, version) = (words.next()?, words.next()?, words.next()?);
    if words.next().is_some() || !version.starts_with("HTTP/1.") {
        return None;
    }
    let headers = lines
        .map(|line| {
            let (name, value) = line.split_once(':')?;
            // A space before the colon, or a line continued: no browser sends either.
            let plain = !name.is_empty() && !name.contains(char::is_whitespace);
            plain.then(|| (name.to_ascii_lowercase(), value.trim().to_owned()))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Request {
        method: method.to_owned(),
        target: target.to_owned(),
        headers,
    })
}

impl Request {
    /// The value of header `name`, if it has one; a request that says it twice is refused.
    fn header(&self, name: &str) -> Result<Option<&str>, Refusal> {
        let mut values = self.headers.iter().filter(|(n, _)| n == name);
        let first = values.next().map(|(_, value)| value.as_str());
        match values.next() {
            None => Ok(first),
            Some(_) => Err(Refusal::Malformed),
        }
    }

    /// The path asked for, if this server's own page asks, or a person opens the page
    /// (ADR-0063 §3).
    ///
    /// - `Host` must be this server's address. A page elsewhere can point a name of its
    ///   own at 127.0.0.1; its requests then still carry that name.
    /// - A browser says where a request comes from, in `Sec-Fetch-Site` and `Origin`.
    ///   Another page gets nothing, but may link to this one.
    pub(super) fn allowed(&self, port: u16) -> Result<&str, Refusal> {
        let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
        let ours = |host: &str| {
            hosts.iter().any(|own| {
                host.eq_ignore_ascii_case(own)
                    || (port == 80 && own.strip_suffix(":80") == Some(host))
            })
        };
        let host = self.header("host")?;
        if !host.is_some_and(ours) {
            return Err(Refusal::OtherHost);
        }
        let path = self.target.split('?').next().unwrap_or_default();
        let origin = self.header("origin")?;
        if !origin.is_none_or(|origin| origin.strip_prefix("http://").is_some_and(ours)) {
            return Err(Refusal::OtherPage);
        }
        let site = self.header("sec-fetch-site")?;
        let opens_the_page = path == "/"
            && self.header("sec-fetch-mode") == Ok(Some("navigate"))
            && self.header("sec-fetch-dest") == Ok(Some("document"));
        // `none`: the person typed the address, or a program opened it.
        if !matches!(site, None | Some("same-origin" | "none")) && !opens_the_page {
            return Err(Refusal::OtherPage);
        }
        if self.method != "GET" {
            return Err(Refusal::Method);
        }
        Ok(path)
    }
}

/// The head of an answer. Without a length, it ends when the connection does.
fn head(status: &str, kind: &str, length: Option<usize>) -> String {
    let length = length.map_or_else(String::new, |n| format!("Content-Length: {n}\r\n"));
    let allow = if status.starts_with("405") {
        "Allow: GET\r\n"
    } else {
        ""
    };
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\n{length}{allow}Connection: close\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Cross-Origin-Resource-Policy: same-origin\r\nReferrer-Policy: no-referrer\r\n\
         Content-Security-Policy: {PAGE_RULE}\r\n\r\n"
    )
}

/// Sends a whole file.
pub(super) fn send(stream: &mut impl Write, kind: &str, body: &[u8]) -> io::Result<()> {
    stream.write_all(head("200 OK", kind, Some(body.len())).as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

/// Begins an answer that goes on until the connection ends.
pub(super) fn begin_stream(stream: &mut TcpStream) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.write_all(head("200 OK", "application/octet-stream", None).as_bytes())
}

/// Says no, with no reason: whoever is refused needs none.
pub(super) fn refuse(stream: &mut impl Write, refusal: Refusal) -> io::Result<()> {
    stream.write_all(head(refusal.status(), "text/plain", Some(0)).as_bytes())?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(lines: &str) -> Result<String, Refusal> {
        let text = format!("{}\r\n\r\n", lines.replace('\n', "\r\n"));
        let request = read_head(&mut text.as_bytes()).ok_or(Refusal::Malformed)?;
        request.allowed(8300).map(str::to_owned)
    }

    #[test]
    fn the_page_and_a_person_are_answered() {
        for (request, path) in [
            ("GET / HTTP/1.1\nHost: 127.0.0.1:8300", "/"),
            ("GET /?x=1 HTTP/1.1\nHost: LOCALHOST:8300", "/"),
            (
                "GET / HTTP/1.1\nHost: 127.0.0.1:8300\nSec-Fetch-Site: none\nSec-Fetch-Mode: navigate\nSec-Fetch-Dest: document",
                "/",
            ),
            (
                "GET /recording HTTP/1.1\nhost: 127.0.0.1:8300\nSec-Fetch-Site: same-origin\nSec-Fetch-Mode: cors",
                "/recording",
            ),
            (
                "GET /viewer.js HTTP/1.1\nHost: 127.0.0.1:8300\nOrigin: http://127.0.0.1:8300\nSec-Fetch-Site: same-origin",
                "/viewer.js",
            ),
            // A link on another page opens the page, and shows that page nothing.
            (
                "GET / HTTP/1.1\nHost: 127.0.0.1:8300\nSec-Fetch-Site: cross-site\nSec-Fetch-Mode: navigate\nSec-Fetch-Dest: document",
                "/",
            ),
        ] {
            assert_eq!(asked(request).as_deref(), Ok(path), "{request}");
        }
    }

    #[test]
    fn everyone_else_is_refused() {
        for (request, refusal) in [
            // A name of someone else's that leads here (DNS rebinding).
            (
                "GET /recording HTTP/1.1\nHost: evil.example:8300",
                Refusal::OtherHost,
            ),
            (
                "GET /recording HTTP/1.1\nHost: 127.0.0.1",
                Refusal::OtherHost,
            ),
            (
                "GET /recording HTTP/1.1\nHost: 127.0.0.1:8301",
                Refusal::OtherHost,
            ),
            ("GET /recording HTTP/1.1", Refusal::OtherHost),
            (
                "GET /recording HTTP/1.1\nHost: 127.0.0.1:8300\nHost: evil.example",
                Refusal::Malformed,
            ),
            // Another page, also one that a program on this machine serves.
            (
                "GET /recording HTTP/1.1\nHost: 127.0.0.1:8300\nSec-Fetch-Site: cross-site\nSec-Fetch-Mode: no-cors",
                Refusal::OtherPage,
            ),
            (
                "GET /viewer.js HTTP/1.1\nHost: localhost:8300\nSec-Fetch-Site: same-site\nSec-Fetch-Mode: no-cors\nSec-Fetch-Dest: script",
                Refusal::OtherPage,
            ),
            (
                "GET /recording HTTP/1.1\nHost: 127.0.0.1:8300\nOrigin: http://127.0.0.1:3000",
                Refusal::OtherPage,
            ),
            (
                "GET /recording HTTP/1.1\nHost: 127.0.0.1:8300\nOrigin: null",
                Refusal::OtherPage,
            ),
            // In a frame, and the recording itself as a page.
            (
                "GET / HTTP/1.1\nHost: 127.0.0.1:8300\nSec-Fetch-Site: cross-site\nSec-Fetch-Mode: navigate\nSec-Fetch-Dest: iframe",
                Refusal::OtherPage,
            ),
            (
                "GET /recording HTTP/1.1\nHost: 127.0.0.1:8300\nSec-Fetch-Site: cross-site\nSec-Fetch-Mode: navigate\nSec-Fetch-Dest: document",
                Refusal::OtherPage,
            ),
            ("POST / HTTP/1.1\nHost: 127.0.0.1:8300", Refusal::Method),
            ("GET / HTTP/2\nHost: 127.0.0.1:8300", Refusal::Malformed),
            ("GET /", Refusal::Malformed),
            ("GET / HTTP/1.1\nHost : 127.0.0.1:8300", Refusal::Malformed),
            (
                "GET / HTTP/1.1\nHost: 127.0.0.1:8300\n folded",
                Refusal::Malformed,
            ),
        ] {
            assert_eq!(asked(request), Err(refusal), "{request}");
        }
    }

    #[test]
    fn a_head_without_an_end_is_refused() {
        assert_eq!(read_head(&mut "GET / HTTP/1.1\r\n".as_bytes()), None);
        let long = format!("GET / HTTP/1.1\r\nX: {}", "a".repeat(2 * MAX_HEAD));
        assert_eq!(read_head(&mut long.as_bytes()), None);
    }

    #[test]
    fn port_80_is_left_out_of_an_address() {
        let request = parse("GET / HTTP/1.1\r\nHost: localhost").unwrap();
        assert_eq!(request.allowed(80), Ok("/"));
        assert_eq!(request.allowed(8300), Err(Refusal::OtherHost));
    }

    #[test]
    fn an_answer_says_its_length_and_what_the_page_may_do() {
        let mut sent = Vec::new();
        send(&mut sent, "text/css", b"a{}").unwrap();
        let text = String::from_utf8(sent).unwrap();
        assert!(
            text.starts_with("HTTP/1.1 200 OK\r\nContent-Type: text/css\r\nContent-Length: 3\r\n")
        );
        assert!(text.contains("default-src 'none'"));
        assert!(text.ends_with("\r\n\r\na{}"));
        let mut sent = Vec::new();
        refuse(&mut sent, Refusal::Method).unwrap();
        assert!(String::from_utf8(sent).unwrap().contains("Allow: GET"));
    }
}

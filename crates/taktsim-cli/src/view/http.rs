//! The little of HTTP that one page on this machine needs (ADR-0063 §3): a request's
//! head, who may ask, and an answer. Written here instead of a server library, so that
//! what is accepted can be read in one place.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Instant;

use super::layout::MAX_LAYOUT;

/// The longest head of a request, in bytes. A browser's is under 2 KiB.
const MAX_HEAD: usize = 16 * 1024;

/// The longest body: what `view focus` says is under 1 KiB.
const MAX_BODY: usize = 16 * 1024;

/// The longest one that asks to write the layout file, a little more than the file.
const MAX_LAYOUT_BODY: usize = MAX_LAYOUT + 1024;

/// Where the layout file is written.
const LAYOUT: &str = "/layout";

/// Which stops of a day are struck out.
const WITHOUT: &str = "/without";

/// What the page may do: ask its own address, and nothing else (D6). A browser refuses
/// everything not named here, so a mistake in the page cannot send anything away.
const PAGE_RULE: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
     font-src 'self'; connect-src 'self'; img-src 'self' data: blob:; base-uri 'none'; \
     form-action 'none'; frame-ancestors 'none'";

/// A request: what is asked for, the headers, names in lower case, and the body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Request {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// The body was longer than one may be, and is not kept.
    too_long: bool,
}

/// What a request that is answered asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Asked<'a> {
    /// A file of the page, by its path.
    File(&'a str),
    /// The recording, and all that follows.
    Recording,
    /// That the page moves: `taktsim view focus`, with this body.
    Focus(&'a [u8]),
    /// That the layout file is written, as this body says.
    Layout(&'a [u8]),
    /// That the day is played without some of its stops, as this body says.
    Without(&'a [u8]),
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
    /// Not what one does at its address, with what one does.
    Method(&'static str),
    /// There is nothing at its address.
    NotFound,
    /// It asks for a layout file that is larger than one may be.
    TooLong,
}

impl Refusal {
    /// The status line's code and words.
    const fn status(self) -> &'static str {
        match self {
            Self::Malformed => "400 Bad Request",
            Self::OtherHost | Self::OtherPage => "403 Forbidden",
            Self::Method(_) => "405 Method Not Allowed",
            Self::NotFound => "404 Not Found",
            Self::TooLong => "413 Content Too Large",
        }
    }
}

/// Reads a request; `None` if it is cut short, too long or no request.
pub(super) fn read_request(stream: &mut impl Read) -> Option<Request> {
    let mut head = Vec::new();
    let mut part = [0_u8; 1024];
    loop {
        let read = stream.read(&mut part).ok().filter(|read| *read > 0)?;
        head.extend_from_slice(part.get(..read)?);
        if let Some(end) = head.windows(4).position(|four| four == b"\r\n\r\n") {
            let mut request = parse(std::str::from_utf8(head.get(..end)?).ok()?)?;
            request.body = head.split_off(end + 4);
            return request.with_body(stream);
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
        body: Vec::new(),
        too_long: false,
    })
}

impl Request {
    /// With the rest of its body, as long as it says it is.
    fn with_body(mut self, stream: &mut impl Read) -> Option<Self> {
        // Another way to say how long it is: nobody who is answered uses it.
        if self.header("transfer-encoding") != Ok(None) {
            return None;
        }
        let length = self.header("content-length").ok()?.unwrap_or("0");
        let length: usize = length.parse().ok()?;
        let missing = length.checked_sub(self.body.len())?;
        if self.path() == LAYOUT && length > MAX_LAYOUT_BODY {
            // A browser hears an answer only once all it sends is taken.
            let rest = u64::try_from(missing).ok()?;
            io::copy(&mut stream.take(rest), &mut io::sink()).ok()?;
            self.body.clear();
            self.too_long = true;
            return Some(self);
        }
        if self.path() != LAYOUT && length > MAX_BODY {
            return None;
        }
        let read = stream
            .take(u64::try_from(missing).ok()?)
            .read_to_end(&mut self.body)
            .ok()?;
        (read == missing).then_some(self)
    }

    /// What it asks for, without what follows a question mark.
    fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or_default()
    }

    /// The value of header `name`, if it has one; a request that says it twice is refused.
    fn header(&self, name: &str) -> Result<Option<&str>, Refusal> {
        let mut values = self.headers.iter().filter(|(n, _)| n == name);
        let first = values.next().map(|(_, value)| value.as_str());
        match values.next() {
            None => Ok(first),
            Some(_) => Err(Refusal::Malformed),
        }
    }

    /// What is asked for, if this server's own page asks, a person opens the page, or
    /// `taktsim view focus` asks to move it (ADR-0063 §3, ADR-0064 §3).
    ///
    /// - `Host` must be this server's address. A page elsewhere can point a name of its
    ///   own at 127.0.0.1; its requests then still carry that name.
    /// - A browser says where a request comes from, in `Sec-Fetch-Site` and `Origin`.
    ///   Another page gets nothing, but may link to this one.
    /// - No page may move it, not even its own: a browser cannot leave out `Origin` where
    ///   something is sent, nor send JSON to another address without asking first.
    pub(super) fn allowed(&self, port: u16) -> Result<Asked<'_>, Refusal> {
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
        let path = self.path();
        if path == "/focus" {
            return self.focus();
        }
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
        if path == LAYOUT || path == WITHOUT {
            return self.of_the_page(origin.is_some());
        }
        if self.method != "GET" {
            return Err(Refusal::Method("GET"));
        }
        Ok(match path {
            "/recording" => Asked::Recording,
            file => Asked::File(file),
        })
    }

    /// Only the page itself may have the layout file written or stops struck out: a browser says `Origin` where
    /// something is sent, so a request without one is not the page's. That it is this
    /// server's was looked at before.
    fn of_the_page(&self, has_origin: bool) -> Result<Asked<'_>, Refusal> {
        if self.method != "PUT" {
            return Err(Refusal::Method("PUT"));
        }
        if !has_origin {
            return Err(Refusal::OtherPage);
        }
        if self.header("content-type")? != Some("application/json") {
            return Err(Refusal::Malformed);
        }
        if self.too_long {
            return Err(Refusal::TooLong);
        }
        Ok(if self.path() == WITHOUT {
            Asked::Without(&self.body)
        } else {
            Asked::Layout(&self.body)
        })
    }

    fn focus(&self) -> Result<Asked<'_>, Refusal> {
        let of_a_browser = |name: &str| name == "origin" || name.starts_with("sec-fetch-");
        if self.headers.iter().any(|(name, _)| of_a_browser(name)) {
            return Err(Refusal::OtherPage);
        }
        if self.method != "POST" {
            return Err(Refusal::Method("POST"));
        }
        if self.header("content-type")? != Some("application/json") {
            return Err(Refusal::Malformed);
        }
        Ok(Asked::Focus(&self.body))
    }
}

/// The head of an answer. Without a length, it ends when the connection does.
fn head(status: &str, kind: &str, length: Option<usize>, allow: Option<&str>) -> String {
    let length = length.map_or_else(String::new, |n| format!("Content-Length: {n}\r\n"));
    let allow = allow.map_or_else(String::new, |method| format!("Allow: {method}\r\n"));
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\n{length}{allow}Connection: close\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Cross-Origin-Resource-Policy: same-origin\r\nReferrer-Policy: no-referrer\r\n\
         Content-Security-Policy: {PAGE_RULE}\r\n\r\n"
    )
}

/// Sends a whole file.
pub(super) fn send(stream: &mut impl Write, kind: &str, body: &[u8]) -> io::Result<()> {
    answer(stream, "200 OK", kind, body)
}

/// Answers with `status`, its code and words.
pub(super) fn answer(
    stream: &mut impl Write,
    status: &str,
    kind: &str,
    body: &[u8],
) -> io::Result<()> {
    stream.write_all(head(status, kind, Some(body.len()), None).as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

/// Begins an answer that goes on until the connection ends.
pub(super) fn begin_stream(stream: &mut TcpStream) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.write_all(head("200 OK", "application/octet-stream", None, None).as_bytes())
}

/// Says no, with no reason: whoever is refused needs none.
pub(super) fn refuse(stream: &mut impl Write, refusal: Refusal) -> io::Result<()> {
    let allow = match refusal {
        Refusal::Method(allow) => Some(allow),
        Refusal::Malformed
        | Refusal::OtherHost
        | Refusal::OtherPage
        | Refusal::NotFound
        | Refusal::TooLong => None,
    };
    stream.write_all(head(refusal.status(), "text/plain", Some(0), allow).as_bytes())?;
    stream.flush()
}

/// Reads until a moment, however slowly the bytes come.
pub(super) struct Hurried<'a> {
    pub(super) stream: &'a TcpStream,
    pub(super) until: Instant,
}

impl Read for Hurried<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(buffer).map_err(|error| {
            // How a system calls it while it waits differs.
            if error.kind() == io::ErrorKind::WouldBlock {
                io::ErrorKind::TimedOut.into()
            } else {
                error
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(lines: &str) -> Result<String, Refusal> {
        let text = format!("{}\r\n\r\n", lines.replace('\n', "\r\n"));
        let request = read_request(&mut text.as_bytes()).ok_or(Refusal::Malformed)?;
        request.allowed(8300).map(|asked| match asked {
            Asked::File(path) => path.to_owned(),
            Asked::Recording => "/recording".to_owned(),
            Asked::Focus(body) => format!("focus {}", body.len()),
            Asked::Layout(body) => format!("layout {}", body.len()),
            Asked::Without(body) => format!("without {}", body.len()),
        })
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
            (
                "POST / HTTP/1.1\nHost: 127.0.0.1:8300",
                Refusal::Method("GET"),
            ),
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

    /// `taktsim view focus` moves the page; no page in a browser can.
    #[test]
    fn only_a_program_of_this_machine_moves_the_page() {
        let head =
            "POST /focus HTTP/1.1\r\nHost: 127.0.0.1:8300\r\nContent-Type: application/json\r\n";
        let ask = |text: String| {
            let request = read_request(&mut text.as_bytes()).ok_or(Refusal::Malformed)?;
            request.allowed(8300).map(|asked| match asked {
                Asked::Focus(body) => body.to_vec(),
                Asked::File(_) | Asked::Recording | Asked::Layout(_) | Asked::Without(_) => {
                    Vec::new()
                }
            })
        };
        let focus = |more: &str| ask(format!("{head}{more}Content-Length: 2\r\n\r\n{{}}"));
        assert_eq!(focus(""), Ok(b"{}".to_vec()));
        for more in [
            "Origin: http://127.0.0.1:8300\r\n",
            "Origin: null\r\n",
            "Sec-Fetch-Site: same-origin\r\n",
            "Sec-Fetch-Site: none\r\n",
        ] {
            assert_eq!(focus(more), Err(Refusal::OtherPage), "{more}");
        }
        assert_eq!(focus("Host: 127.0.0.1:8300\r\n"), Err(Refusal::Malformed));
        assert_eq!(
            focus("Content-Type: text/plain\r\n"),
            Err(Refusal::Malformed)
        );
        assert_eq!(
            focus("Transfer-Encoding: chunked\r\n"),
            Err(Refusal::Malformed)
        );
        let elsewhere = focus("").and(ask(format!("{head}\r\n").replace("127.0.0.1", "evil")));
        assert_eq!(elsewhere, Err(Refusal::OtherHost));
        assert_eq!(
            ask(format!("{head}\r\n").replace("POST", "GET")),
            Err(Refusal::Method("POST"))
        );
        // As a form would send it, cut short, longer than it says, and too long.
        assert_eq!(
            ask(format!("{head}\r\n").replace("application/json", "text/plain")),
            Err(Refusal::Malformed)
        );
        for (length, body) in [("3", "{}"), ("1", "{}"), ("-1", ""), ("99999999", "{}")] {
            let text = format!("{head}Content-Length: {length}\r\n\r\n{body}");
            assert_eq!(ask(text), Err(Refusal::Malformed), "{length}");
        }
    }

    /// The page has the layout file written; no other page can, nor who says nothing of
    /// where it comes from.
    #[test]
    fn only_the_page_itself_writes_the_layout() {
        const OWN: &str = "Origin: http://127.0.0.1:8300";
        const JSON: &str = "Content-Type: application/json";
        let put = |more: &[&str]| {
            let more = more.join("\n");
            asked(&format!(
                "PUT /layout HTTP/1.1\nHost: 127.0.0.1:8300\n{more}"
            ))
        };
        let own = put(&[OWN, "Sec-Fetch-Site: same-origin", JSON]);
        assert_eq!(own.as_deref(), Ok("layout 0"));
        for (more, refusal) in [
            (&[JSON][..], Refusal::OtherPage),
            (&["Origin: null", JSON], Refusal::OtherPage),
            (&["Origin: http://evil.example", JSON], Refusal::OtherPage),
            (&["Origin: http://127.0.0.1:3000", JSON], Refusal::OtherPage),
            (
                &[OWN, "Sec-Fetch-Site: same-site", JSON],
                Refusal::OtherPage,
            ),
            (&[OWN], Refusal::Malformed),
            (&[OWN, "Content-Type: text/plain"], Refusal::Malformed),
            (&[OWN, JSON, "Host: evil.example"], Refusal::Malformed),
        ] {
            assert_eq!(put(more), Err(refusal), "{more:?}");
        }
        // The stops of a day are struck out under the same rules (ADR-0077).
        let strike = |origin: &str| {
            asked(&format!(
                "PUT /without HTTP/1.1\nHost: 127.0.0.1:8300\n{origin}\n{JSON}"
            ))
        };
        assert_eq!(strike(OWN).as_deref(), Ok("without 0"));
        assert_eq!(strike("Origin: null"), Err(Refusal::OtherPage));
        for method in ["GET", "POST", "DELETE"] {
            let request = format!("{method} /layout HTTP/1.1\nHost: 127.0.0.1:8300\n{OWN}\n{JSON}");
            assert_eq!(asked(&request), Err(Refusal::Method("PUT")), "{method}");
        }
        // Too long: taken whole, so that the page hears why.
        for (length, answer) in [
            (MAX_LAYOUT_BODY, Ok(MAX_LAYOUT_BODY)),
            (MAX_LAYOUT_BODY + 1, Err(Refusal::TooLong)),
        ] {
            let head = format!("Host: 127.0.0.1:8300\r\n{OWN}\r\n{JSON}\r\n");
            let body = " ".repeat(length);
            let text =
                format!("PUT /layout HTTP/1.1\r\n{head}Content-Length: {length}\r\n\r\n{body}");
            let mut rest = text.as_bytes();
            let request = read_request(&mut rest).unwrap();
            let asked = request.allowed(8300);
            let said = answer.map(|n| Asked::Layout(&body.as_bytes()[..n]));
            assert_eq!(asked, said);
            assert_eq!(rest, b"");
        }
        let elsewhere = "PUT /line.yaml HTTP/1.1\nHost: 127.0.0.1:8300\n";
        let refused = asked(&format!("{elsewhere}{OWN}\n{JSON}"));
        assert_eq!(refused, Err(Refusal::Method("GET")));
    }

    #[test]
    fn a_head_without_an_end_is_refused() {
        assert_eq!(read_request(&mut "GET / HTTP/1.1\r\n".as_bytes()), None);
        let long = format!("GET / HTTP/1.1\r\nX: {}", "a".repeat(2 * MAX_HEAD));
        assert_eq!(read_request(&mut long.as_bytes()), None);
    }

    #[test]
    fn port_80_is_left_out_of_an_address() {
        let request = parse("GET / HTTP/1.1\r\nHost: localhost").unwrap();
        assert_eq!(request.allowed(80), Ok(Asked::File("/")));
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
        refuse(&mut sent, Refusal::Method("GET")).unwrap();
        assert!(String::from_utf8(sent).unwrap().contains("Allow: GET"));
    }
}

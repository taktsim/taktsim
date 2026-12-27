//! The viewer's page, built from `viewer/` and committed as built, so that the program is
//! one file and building it needs no Node (ADR-0063 §5).

/// A file of the page: its address, its type and its bytes.
type File = (&'static str, &'static str, &'static [u8]);

pub(super) const HTML: &str = include_str!("../../viewer/index.html");
pub(super) const SCRIPT: &str = include_str!("../../viewer/viewer.js");
pub(super) const STYLE: &str = include_str!("../../viewer/viewer.css");

const FILES: [File; 5] = [
    ("/", "text/html; charset=utf-8", HTML.as_bytes()),
    (
        "/viewer.js",
        "text/javascript; charset=utf-8",
        SCRIPT.as_bytes(),
    ),
    ("/viewer.css", "text/css; charset=utf-8", STYLE.as_bytes()),
    (
        "/inter-latin-wght-normal.woff2",
        "font/woff2",
        include_bytes!("../../viewer/inter-latin-wght-normal.woff2"),
    ),
    (
        "/jetbrains-mono-latin-wght-normal.woff2",
        "font/woff2",
        include_bytes!("../../viewer/jetbrains-mono-latin-wght-normal.woff2"),
    ),
];

/// The type and the bytes of the file at `path`.
pub(super) fn file(path: &str) -> Option<(&'static str, &'static [u8])> {
    let (_, kind, bytes) = FILES.iter().find(|(address, _, _)| *address == path)?;
    Some((kind, bytes))
}

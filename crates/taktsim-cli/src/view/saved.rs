//! `taktsim view --save`: a run as one web page (ADR-0072). It is the page that the server
//! sends, with its files and the frames of the recording inside, so that it opens where no
//! server can be reached: on a phone, or for somebody without taktsim.

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use taktsim_components::{Flow, Registry};
use taktsim_model::Model;
use taktsim_run::{Diagnostic, Failure, FailureClass};
use taktsim_units::SimDuration;

use super::layout::LayoutFile;
use super::say::Voice;
use super::shapes::ShapesFile;
use super::shown::Shown;
use super::{MIB, Recording, Stored, errors, file_name, focus, page};
use crate::args::Format;
use crate::{exit_for_failure, print};

/// The largest recording in a saved page. As text it is a third larger, and a browser takes
/// no text above 512 MiB.
const MAX_SAVED: usize = 128 * MIB;

/// What the page needs besides its script and its style: the licences of all that is in it.
const LICENCES: [&str; 4] = [
    include_str!("../../LICENSE-MIT"),
    include_str!("../../viewer/LICENSE-three.txt"),
    include_str!("../../viewer/LICENSE-inter.txt"),
    include_str!("../../viewer/LICENSE-jetbrains-mono.txt"),
];

/// How the built page asks for its script and its style.
const SCRIPT: &str = r#"<script type="module" crossorigin src="./viewer.js"></script>"#;
const STYLE: &str = r#"<link rel="stylesheet" crossorigin href="./viewer.css">"#;
const FONTS: [&str; 2] = [
    "/inter-latin-wght-normal.woff2",
    "/jetbrains-mono-latin-wght-normal.woff2",
];

/// Runs the `model` read from `path`, and saves that with its shapes and positions.
pub(super) fn of_model(
    target: &Path,
    path: &Path,
    model: &Model,
    registry: Arc<Registry<Flow>>,
    at: Option<SimDuration>,
    format: Format,
) -> Result<u8, Failure> {
    let saving = Saving::start(target, file_name(path), registry, at, format)?;
    let Recording { shown, voice, .. } = &saving.recording;
    let mut shapes = ShapesFile::beside(path);
    let layout = LayoutFile::beside(path);
    shapes.look(shown, voice);
    layout.look(shown, voice);
    // Nobody could mend them in the page.
    let ran = if shapes.loads() && layout.loads() {
        saving.recording.make(model)
    } else {
        Err(FailureClass::Invalid)
    };
    saving.finish(ran)
}

/// Saves a run of the store.
pub(super) fn of_run(
    target: &Path,
    stored: Stored,
    at: Option<SimDuration>,
    format: Format,
) -> Result<u8, Failure> {
    let Stored {
        registry,
        name,
        run,
    } = stored;
    let saving = Saving::start(target, name, registry, at, format)?;
    let ran = saving.recording.play(run);
    saving.finish(ran)
}

/// A page that is being saved.
struct Saving<'a> {
    target: &'a Path,
    recording: Recording,
    format: Format,
}

impl<'a> Saving<'a> {
    /// Nothing is written before the run is over; a file that is there is never replaced.
    fn start(
        target: &'a Path,
        name: String,
        registry: Arc<Registry<Flow>>,
        at: Option<SimDuration>,
        format: Format,
    ) -> Result<Self, Failure> {
        if target.symlink_metadata().is_ok() {
            return Err(exists(target));
        }
        let shown = Shown::new(&errors(&name, &[]));
        if let Some(at) = at {
            shown.open_at(at.as_secs_f64(), focus::wish(None, Some(at)).as_bytes());
        }
        let recording = Recording {
            registry,
            number: 1,
            name,
            followed: false,
            shown: Arc::new(shown),
            cancel: Arc::new(AtomicBool::new(false)),
            refused: Arc::new(AtomicBool::new(false)),
            voice: Voice::new(io::stderr(), format),
            limit: MAX_SAVED,
        };
        recording.shown.loaded(1, Arc::clone(&recording.cancel));
        Ok(Self {
            target,
            recording,
            format,
        })
    }

    /// Writes the page if the run went well, and says so. The exit code.
    fn finish(self, ran: Result<(), FailureClass>) -> Result<u8, Failure> {
        let Recording {
            name, shown, voice, ..
        } = &self.recording;
        if let Err(class) = ran {
            voice.finish();
            return Ok(exit_for_failure(class));
        }
        write_new(self.target, shown)?;
        let file = self.target.display();
        let saved = format!("The run of {name} is saved as a web page: {file}");
        if self.format.is_json() {
            let mut line = Diagnostic::progress("view.saved", saved);
            line.file = Some(file.to_string());
            voice.say_surely(&line);
            voice.finish();
            return Ok(0);
        }
        let about = "It opens in any browser, also without taktsim. It holds the whole model \
            and this run, for everybody who gets the file.";
        Ok(print(&format!("{saved}\n{about}\n"), self.format))
    }
}

/// Writes the page to a new file. What could not be written whole does not stay.
fn write_new(target: &Path, shown: &Shown) -> Result<(), Failure> {
    let file = match File::options().write(true).create_new(true).open(target) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Err(exists(target)),
        Err(error) => return Err(not_written(target, &error)),
    };
    let mut out = BufWriter::new(file);
    let done = write_page(&mut out, shown).and_then(|()| out.flush());
    drop(out);
    done.map_err(|error| {
        // Only the one made here.
        let _ = fs::remove_file(target);
        not_written(target, &error)
    })
}

/// The page of the program with everything it would ask the server for inside.
fn write_page(out: &mut impl Write, shown: &Shown) -> io::Result<()> {
    let mut style = page::STYLE.to_owned();
    for font in FONTS {
        if let Some((kind, bytes)) = page::file(font) {
            let mut text = Vec::new();
            write_base64(&mut text, [bytes])?;
            let inside = format!("url(data:{kind};base64,{})", String::from_utf8_lossy(&text));
            style = style.replace(&format!("url(.{font})"), &inside);
        }
    }
    let html =
        page::HTML
            .replacen(SCRIPT, "", 1)
            .replacen(STYLE, &format!("<style>\n{style}</style>"), 1);
    let (before, after) = html.rsplit_once("</body>").unwrap_or((&html, ""));
    writeln!(out, "{before}<script type=\"text/plain\" id=\"licences\">")?;
    for licence in LICENCES {
        writeln!(out, "{licence}")?;
    }
    write!(
        out,
        "</script>\n<script type=\"text/plain\" id=\"recording\">"
    )?;
    let mut reader = shown.open();
    write_base64(out, std::iter::from_fn(|| reader.next(Duration::ZERO)))?;
    let script = page::SCRIPT;
    write!(
        out,
        "</script>\n<script type=\"module\">\n{script}</script>\n</body>{after}"
    )
}

/// Writes `parts`, one after the other, as one text in base64 (RFC 4648 §4).
fn write_base64<P: AsRef<[u8]>>(
    out: &mut impl Write,
    parts: impl IntoIterator<Item = P>,
) -> io::Result<()> {
    let mut rest = Vec::new();
    for part in parts {
        rest.extend_from_slice(part.as_ref());
        let whole = rest.len() / 3 * 3;
        encode(out, &rest[..whole])?;
        rest.drain(..whole);
    }
    encode(out, &rest)
}

/// Writes `bytes` in base64; only the end of a text may not be a multiple of three.
fn encode(out: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let letter = |bits: u8| LETTERS[usize::from(bits & 63)];
    for three in bytes.chunks(3) {
        let at = |i: usize| three.get(i).copied().unwrap_or(0);
        let (a, b, c) = (at(0), at(1), at(2));
        let mut four = [
            letter(a >> 2),
            letter(a << 4 | b >> 4),
            letter(b << 2 | c >> 6),
            letter(c),
        ];
        four[three.len() + 1..].fill(b'=');
        out.write_all(&four)?;
    }
    Ok(())
}

fn exists(target: &Path) -> Failure {
    let line = Diagnostic::error(
        "view.page_exists",
        "the file is there already, and is not replaced",
    )
    .at("--save")
    .found(target.display().to_string())
    .allowed("the name of a new file")
    .example("line-2.html");
    Failure::new(FailureClass::Invalid, vec![line])
}

fn not_written(target: &Path, error: &io::Error) -> Failure {
    let line = Diagnostic::error(
        "view.page_not_written",
        format!("cannot write the page: {error}"),
    )
    .at("--save")
    .found(target.display().to_string())
    .allowed("a new file in a folder that is there and can be written to")
    .example("line.html");
    Failure::new(FailureClass::Io, vec![line])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::shown::{Contents, Kind};

    fn base64(parts: &[&[u8]]) -> String {
        let mut text = Vec::new();
        write_base64(&mut text, parts).unwrap();
        String::from_utf8(text).unwrap()
    }

    /// The examples of RFC 4648 §10, and all 64 letters.
    #[test]
    fn base64_is_the_one_of_the_rfc() {
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(&[bytes.as_bytes()]), text);
            let (a, b) = bytes.as_bytes().split_at(bytes.len() / 2);
            assert_eq!(base64(&[a, b]), text, "in two parts");
        }
        assert_eq!(base64(&[&[0x00, 0x10, 0x83, 0xfb, 0xef, 0xff]]), "ABCD++//");
    }

    /// Whatever the viewer is built into, nothing in it ends its element early, and the page
    /// names no file of the server any more.
    #[test]
    fn everything_is_inside() {
        let shown = Shown::new(b"{}");
        shown.loaded(1, Arc::new(AtomicBool::new(false)));
        shown.begin(1, b"h", Contents::default());
        shown.add(1, Kind::Block, b"b").unwrap();
        let mut bytes = Vec::new();
        write_page(&mut bytes, &shown).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        for (what, count) in [
            ("<script", 3),
            ("</script", 3),
            ("<style", 1),
            ("</style", 1),
            ("<!--", 0),
            ("url(data:font/woff2;base64,", 2),
            ("url(", 2),
            ("crossorigin", page::SCRIPT.matches("crossorigin").count()),
            ("</body>", 1),
        ] {
            assert_eq!(text.matches(what).count(), count, "{what}");
        }
        // The frames, as the server would send them.
        let frames = [
            &b"\x02\0\0\0\0h"[..],
            b"\x03\0\0\0\x03{}",
            b"\x02\0\0\0\x01b",
        ];
        let recording = format!("id=\"recording\">{}</script>", base64(&frames));
        assert!(text.contains(&recording));
        for licence in ["SIL OPEN FONT LICENSE", "three.js authors", "MIT License"] {
            assert!(text.contains(licence), "{licence}");
        }
    }
}

//! The layout file beside the model (ADR-0065): the pages get what it says, and may have
//! it written, whole. It is the only file `taktsim view` writes, and nothing that is asked
//! names it.

use std::fs::{self, File};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use taktsim_model::{Encode, Format, Json, parse};
use taktsim_run::{Diagnostic, Layout, layout_file};

use super::say::Voice;
use super::shown::{Aside, Shown};
use super::watch::Watch;
use super::{Encoded, file_name};

/// The largest file, and the largest request to write it, in bytes: some 20000 stations.
pub(super) const MAX_LAYOUT: usize = 1024 * 1024;

/// How many names are tried for a new file: one may be left from a program that was
/// stopped while it wrote.
const NAMES: u32 = 100;

/// What the file said when it was read.
#[derive(Debug, Clone, PartialEq)]
struct Version {
    /// Changes with what the file says.
    version: String,
    /// Why it does not load.
    said: Result<Layout, Vec<Diagnostic>>,
}

/// What came of a wish to write the file.
#[derive(Debug, PartialEq)]
pub(super) enum Written {
    /// It says that now, and this is its version.
    Done(String),
    /// Not what this server is asked.
    Malformed(String),
    /// The request is longer than the file may be.
    TooLong,
    /// Somebody else changed it since the version that was named.
    Changed,
    /// It could not be written, or must not be.
    Failed(String),
}

#[derive(Default)]
struct State {
    watch: Watch,
    /// What the pages were told last.
    told: Option<Version>,
}

/// The layout file of the model that is shown.
pub(super) struct LayoutFile {
    path: PathBuf,
    /// Its name, for a person.
    name: String,
    /// Makes the versions of this program unlike those of any other: a page that was left
    /// open may still have one from another model.
    versions: RandomState,
    /// Held while the file is read or written, so that one write is over before the next.
    state: Mutex<State>,
}

impl LayoutFile {
    /// The one beside `model`, whether or not it is there.
    pub(super) fn beside(model: &Path) -> Self {
        let path = layout_file(model);
        Self {
            name: file_name(&path),
            path,
            versions: RandomState::new(),
            state: Mutex::default(),
        }
    }

    /// Whether the file was fine when it was last looked at; one that is not there is.
    pub(super) fn loads(&self) -> bool {
        self.lock()
            .told
            .as_ref()
            .is_none_or(|told| told.said.is_ok())
    }

    /// The state. No code panics while it holds the lock, so a poisoned one is whole.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells the pages what the file says, if that is new.
    pub(super) fn look(&self, shown: &Shown, voice: &Voice) {
        let mut state = self.lock();
        if state.told.is_some() && !state.watch.changed() {
            return;
        }
        let began = state.watch.before_reading();
        let read = self.read();
        let files = std::slice::from_ref(&self.path);
        state.watch.after_reading(files, began);
        self.tell(&mut state, read, shown, voice);
    }

    /// Tells the pages of `read`, and the terminal of its errors, unless they know it.
    fn tell(&self, state: &mut State, read: Version, shown: &Shown, voice: &Voice) {
        if state.told.as_ref() == Some(&read) {
            return;
        }
        shown.says(Aside::Layout, &self.payload(&read));
        if let Err(errors) = &read.said {
            voice.say(errors);
        }
        state.told = Some(read);
    }

    /// Changes with what is in the file; `None` if it is not there. Only this program
    /// compares it.
    fn version_of(&self, bytes: Option<&[u8]>) -> String {
        let mut hasher = self.versions.build_hasher();
        hasher.write_u8(u8::from(bytes.is_some()));
        hasher.write(bytes.unwrap_or_default());
        format!("{:016x}", hasher.finish())
    }

    /// The payload of a layout frame.
    fn payload(&self, read: &Version) -> Vec<u8> {
        let nothing = Layout::default();
        let (layout, errors) = match &read.said {
            Ok(layout) => (layout, Vec::new()),
            Err(errors) => (&nothing, errors.iter().map(Encode::encode).collect()),
        };
        Json::object([])
            .with("file", &self.name)
            .with("positions", &Encoded(layout.encoded_positions()))
            .with("version", &read.version)
            .with("errors", &Encoded(Json::Array(errors)))
            .to_string()
            .into_bytes()
    }

    /// Reads the file. One that is not there puts no component anywhere.
    fn read(&self) -> Version {
        let bytes = match read_bytes(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Version {
                    version: self.version_of(None),
                    said: Ok(Layout::default()),
                };
            }
            Err(error) => {
                let line = Diagnostic::error("model.io", format!("cannot read the file: {error}"));
                return Version {
                    version: format!("unread: {error}"),
                    said: Err(vec![self.of_the_file(line)]),
                };
            }
        };
        let said = match std::str::from_utf8(&bytes) {
            Ok(text) => Layout::read(text).map_err(|failure| failure.diagnostics),
            Err(_) => Err(vec![Diagnostic::error(
                "model.not_utf8",
                "the file is not UTF-8 text",
            )]),
        };
        let of_the_file = |errors: Vec<_>| {
            let errors = errors.into_iter();
            errors.map(|line| self.of_the_file(line)).collect()
        };
        Version {
            version: self.version_of(Some(&bytes)),
            said: said.map_err(of_the_file),
        }
    }

    fn of_the_file(&self, mut line: Diagnostic) -> Diagnostic {
        line.file = Some(self.name.clone());
        line
    }

    /// Writes the positions that `body` names, if the file is still the version it names,
    /// and tells every page.
    pub(super) fn write(&self, body: &[u8], shown: &Shown, voice: &Voice) -> Written {
        let (layout, version) = match wanted(body) {
            Ok(wanted) => wanted,
            Err(why) => return Written::Malformed(why),
        };
        let text = layout.to_text();
        let mut state = self.lock();
        let there = self.read();
        if there.version != version {
            self.tell(&mut state, there, shown, voice);
            return Written::Changed;
        }
        // What is in it would be lost, and may be one missing comma away from right.
        if there.said.is_err() {
            return Written::Failed(format!(
                "{} does not load, so it is not written over",
                self.name
            ));
        }
        if text.len() > MAX_LAYOUT {
            return Written::TooLong;
        }
        if let Err(error) = replace(&self.path, text.as_bytes()) {
            return Written::Failed(format!("{} cannot be written: {error}", self.name));
        }
        let version = self.version_of(Some(text.as_bytes()));
        let now = Version {
            version: version.clone(),
            said: Ok(layout),
        };
        self.tell(&mut state, now, shown, voice);
        Written::Done(version)
    }
}

/// The layout that `body` asks for, and the version of the file it is based on.
fn wanted(body: &[u8]) -> Result<(Layout, String), String> {
    let not_that = || "the request is not `{\"positions\": {…}, \"version\": \"…\"}`".to_owned();
    let text = std::str::from_utf8(body).map_err(|_| not_that())?;
    let body = parse(text, Format::Json).map_err(|_| not_that())?.to_json();
    let version = body["version"].as_str().ok_or_else(not_that)?.to_owned();
    let layout = Layout::from_positions(&body["positions"]).map_err(|failure| {
        let first = failure.diagnostics.first();
        first.map_or_else(not_that, |line| {
            let path = line.path.as_deref().unwrap_or("positions");
            format!("{path}: {}", line.message)
        })
    })?;
    Ok((layout, version))
}

/// The bytes of the file at `path`, if it is a file and not too large.
fn read_bytes(path: &Path) -> io::Result<Vec<u8>> {
    // Opening something else, such as a pipe, could wait for ever.
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("it is not a file"));
    }
    let mut bytes = Vec::new();
    let most = MAX_LAYOUT as u64 + 1;
    File::open(path)?.take(most).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_LAYOUT {
        return Err(io::Error::other("it is over 1 MiB"));
    }
    Ok(bytes)
}

/// Puts a new file with `bytes` in the place of the one at `path`, so that nobody reads
/// half of it and a full disk costs nothing.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let before = match fs::metadata(path) {
        Ok(meta) => Some(meta.permissions()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    // A new file could take its place all the same: whoever protected it does not want that.
    if before.as_ref().is_some_and(fs::Permissions::readonly) {
        return Err(io::Error::other("it is write-protected"));
    }
    // The same for one that this person may not write, by whatever rule: the system says so.
    if before.is_some() {
        File::options().write(true).open(path)?;
    }
    let (new, mut file) = create_beside(path)?;
    let written = file
        .write_all(bytes)
        .and_then(|()| before.map_or(Ok(()), |before| file.set_permissions(before)))
        .and_then(|()| file.sync_all());
    drop(file);
    let done = written.and_then(|()| fs::rename(&new, path));
    if done.is_err() {
        // Only the one made here.
        let _ = fs::remove_file(&new);
    }
    done
}

/// A new file beside `path`: never one that is there, nor through a link.
fn create_beside(path: &Path) -> io::Result<(PathBuf, File)> {
    let mut number = 1;
    loop {
        let mut name = path.file_name().unwrap_or_default().to_owned();
        name.push(format!(".{}-{number}.new", std::process::id()));
        let new = path.with_file_name(name);
        match File::options().write(true).create_new(true).open(&new) {
            Ok(file) => return Ok((new, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && number < NAMES => {
                number += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::Format as Output;

    struct Beside {
        dir: PathBuf,
        file: LayoutFile,
        shown: Shown,
        voice: Voice,
    }

    impl Beside {
        fn new(name: &str) -> Self {
            let name = format!("taktsim-layout-{}-{name}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            fs::create_dir_all(&dir).unwrap();
            Self {
                file: LayoutFile::beside(&dir.join("line.yaml")),
                dir,
                shown: Shown::new(b""),
                voice: Voice::new(io::sink(), Output::Text),
            }
        }

        fn write(&self, x: u32, version: &str) -> Written {
            let body = format!(
                "{{\"positions\": {{\"weld\": {{\"x\": {x}, \"y\": 1}}}}, \"version\": \"{version}\"}}"
            );
            self.file.write(body.as_bytes(), &self.shown, &self.voice)
        }

        fn done(&self, x: u32, version: &str) -> String {
            let written = self.write(x, version);
            let Written::Done(version) = written else {
                panic!("{written:?}")
            };
            version
        }

        /// The version of a file that is not there.
        fn none(&self) -> String {
            self.file.version_of(None)
        }

        fn told(&self) -> Version {
            self.file.lock().told.clone().unwrap()
        }

        fn names(&self) -> Vec<String> {
            let entries = fs::read_dir(&self.dir).unwrap();
            let names = entries.map(|e| e.unwrap().file_name().into_string().unwrap());
            names.collect()
        }
    }

    impl Drop for Beside {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn it_is_written_whole_and_only_over_the_version_that_is_named() {
        let beside = Beside::new("version");
        beside.file.look(&beside.shown, &beside.voice);
        assert_eq!(beside.told().version, beside.none());
        assert_eq!(beside.write(1, "other"), Written::Changed);
        assert_eq!(beside.names(), [""; 0]);

        let first = beside.done(1, &beside.none());
        assert_eq!(beside.told().version, first);
        assert_eq!(beside.write(2, &beside.none()), Written::Changed);
        let second = beside.done(2, &first);
        assert_ne!(first, second);
        assert_eq!(beside.names(), ["line.layout.json"]);

        // Somebody else writes, and the page has not heard of it.
        fs::write(&beside.file.path, Layout::default().to_text()).unwrap();
        assert_eq!(beside.write(3, &second), Written::Changed);
        assert_eq!(beside.told().said, Ok(Layout::default()));
    }

    /// A tab left from another model, or from the program before, has a version that no
    /// other one gives, also for a file that is not there.
    #[test]
    fn a_version_of_another_program_is_none_here() {
        let (one, other) = (Beside::new("one"), Beside::new("other"));
        assert_eq!(other.write(1, &one.none()), Written::Changed);
        let version = one.done(1, &one.none());
        other.done(1, &other.none());
        assert_eq!(other.write(2, &version), Written::Changed);
    }

    /// A program that was stopped while it wrote may have had the same number.
    #[test]
    fn a_new_file_that_was_left_behind_stops_nobody() {
        let beside = Beside::new("left");
        let left = create_beside(&beside.file.path).unwrap().0;
        beside.done(1, &beside.none());
        assert!(left.exists(), "it is not ours to remove");
        assert_eq!(beside.names().len(), 2);
    }

    /// Others may write it, but not the person this program runs as.
    #[cfg(unix)]
    #[test]
    fn a_file_of_which_the_system_says_no_stays() {
        use std::os::unix::fs::PermissionsExt;

        let beside = Beside::new("others");
        let version = beside.done(1, &beside.none());
        let path = &beside.file.path;
        fs::set_permissions(path, fs::Permissions::from_mode(0o464)).unwrap();
        // Root may write everything.
        let may = File::options().write(true).open(path).is_ok();
        let before = fs::read(path).unwrap();
        let answer = beside.write(2, &version);
        assert_eq!(matches!(answer, Written::Done(_)), may, "{answer:?}");
        assert_eq!(fs::read(path).unwrap() == before, !may);
        assert_eq!(beside.names(), ["line.layout.json"]);
    }

    /// One missing comma must not cost the positions of a whole hall.
    #[test]
    fn a_file_that_does_not_load_is_not_written_over() {
        let beside = Beside::new("broken");
        for broken in ["{\"format\": \"1.0\" \"positions\": {}}", "", "\u{feff}["] {
            fs::write(&beside.file.path, broken).unwrap();
            let there = beside.file.read();
            assert!(there.said.is_err());
            let answer = beside.write(1, &there.version);
            assert!(matches!(answer, Written::Failed(_)), "{answer:?}");
            assert_eq!(fs::read_to_string(&beside.file.path).unwrap(), broken);
        }
        fs::write(&beside.file.path, [0xff]).unwrap();
        let errors = beside.file.read().said.unwrap_err();
        assert_eq!(errors[0].type_name, "model.not_utf8");
        assert_eq!(errors[0].file.as_deref(), Some("line.layout.json"));
        fs::write(&beside.file.path, " ".repeat(MAX_LAYOUT + 1)).unwrap();
        assert!(beside.file.read().said.is_err());
        fs::remove_file(&beside.file.path).unwrap();
        fs::create_dir(&beside.file.path).unwrap();
        assert!(beside.file.read().said.is_err());
    }

    #[test]
    fn a_protected_file_stays_and_nothing_is_left_behind() {
        let beside = Beside::new("protected");
        let version = beside.done(1, &beside.none());
        let protect = |on: bool| {
            let mut mode = fs::metadata(&beside.file.path).unwrap().permissions();
            #[allow(clippy::permissions_set_readonly_false)] // The folder is this test's own.
            mode.set_readonly(on);
            fs::set_permissions(&beside.file.path, mode).unwrap();
        };
        protect(true);
        let answer = beside.write(2, &version);
        let why = "line.layout.json cannot be written: it is write-protected".to_owned();
        assert_eq!(answer, Written::Failed(why));
        assert_eq!(beside.names(), ["line.layout.json"]);
        protect(false);
        // The folder is gone.
        fs::remove_dir_all(&beside.dir).unwrap();
        assert!(matches!(
            beside.write(2, &beside.none()),
            Written::Failed(_)
        ));
    }

    #[test]
    fn a_request_that_is_not_one_says_what_is_wrong() {
        let beside = Beside::new("request");
        let far = br#"{"positions": {"weld": {"x": 1e9, "y": 1}}, "version": "none"}"#;
        let Written::Malformed(why) = beside.file.write(far, &beside.shown, &beside.voice) else {
            panic!("it was taken");
        };
        assert!(why.starts_with("positions.weld.x: "), "{why}");
        for body in [
            &b"{"[..],
            b"[]",
            b"\xff",
            br#"{"positions": {}}"#,
            br#"{"version": "none"}"#,
            br#"{"positions": {}, "version": 1}"#,
        ] {
            let answer = beside.file.write(body, &beside.shown, &beside.voice);
            assert!(matches!(answer, Written::Malformed(_)), "{answer:?}");
        }
        assert_eq!(beside.names(), [""; 0]);
    }
}

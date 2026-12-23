//! Whether the files of a model changed (ADR-0063 §4). It looks at them, ten times a
//! second: that needs no library, and holds for a network drive and for editors that
//! replace a file instead of writing into it.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How long after it was written a file may still carry an older time.
const CLOCK_GRAIN: Duration = Duration::from_millis(50);

/// What tells one version of a file from the next; `None` if it cannot be read.
type Stamp = Option<(Option<SystemTime>, u64)>;

fn stamp(file: &Path) -> Stamp {
    let meta = fs::metadata(file).ok()?;
    Some((meta.modified().ok(), meta.len()))
}

/// The files of a model, as they were when it was read.
#[derive(Debug, Default)]
pub(super) struct Watch {
    /// Each file with its stamp as the model was read.
    read: Vec<(PathBuf, Stamp)>,
    /// The stamps of the last look, if they were not those.
    changing: Option<Vec<Stamp>>,
    /// Whether a file changed while the model was being read.
    again: bool,
    /// Whether the model was read again for that alone: no file has changed since.
    repeats: bool,
}

impl Watch {
    /// Notes what is there before the model is read: when, and the files known so far.
    pub(super) fn before_reading(&mut self) -> SystemTime {
        self.repeats = self.again;
        for (file, seen) in &mut self.read {
            let now = stamp(file);
            self.repeats &= *seen == now;
            *seen = now;
        }
        self.changing = None;
        self.again = false;
        SystemTime::now()
    }

    /// Takes the files the model turned out to be made of, read from `began` on. One that
    /// was not known has no stamp from before, so if it was written since, what was read
    /// may be older: then the model is read again.
    pub(super) fn after_reading(&mut self, files: &[PathBuf], began: SystemTime) {
        let since = began.checked_sub(CLOCK_GRAIN).unwrap_or(began);
        let mut again = false;
        let read = files
            .iter()
            .map(|file| {
                let known = self.read.iter().find(|(known, _)| known == file);
                let seen = known.map_or_else(
                    || {
                        let now = stamp(file);
                        let written = now.and_then(|(modified, _)| modified);
                        again |= written.is_some_and(|at| at >= since);
                        now
                    },
                    |(_, seen)| *seen,
                );
                (file.clone(), seen)
            })
            .collect();
        self.read = read;
        self.again = again;
    }

    /// Whether what was read last is most likely what was read before.
    pub(super) const fn repeats(&self) -> bool {
        self.repeats
    }

    /// Looks at the files: whether one changed, and none since the last look, so that a
    /// file is not read while it is being written.
    pub(super) fn changed(&mut self) -> bool {
        let now: Vec<Stamp> = self.read.iter().map(|(file, _)| stamp(file)).collect();
        let as_read = now.iter().eq(self.read.iter().map(|(_, seen)| seen));
        if as_read && !self.again {
            self.changing = None;
            return false;
        }
        let quiet = self.changing.as_ref() == Some(&now);
        self.changing = Some(now);
        quiet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let name = format!("taktsim-watch-{}-{name}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        /// Writes `text` with a time long past, plus `age`.
        fn write(&self, name: &str, text: &str, age: u64) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, text).unwrap();
            let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000 + age);
            let file = fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(at).unwrap();
            path
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn read(watch: &mut Watch, files: &[PathBuf]) {
        let began = watch.before_reading();
        watch.after_reading(files, began);
    }

    #[test]
    fn a_change_is_told_once_it_is_over() {
        let dir = Dir::new("over");
        let files = [dir.write("a", "1", 0), dir.write("b", "1", 0)];
        let mut watch = Watch::default();
        read(&mut watch, &files);
        assert!(!watch.changed() && !watch.changed());
        dir.write("b", "", 1);
        assert!(!watch.changed(), "it may still be written");
        dir.write("b", "22", 2);
        assert!(!watch.changed(), "it was");
        assert!(watch.changed());
        read(&mut watch, &files);
        assert!(!watch.changed() && !watch.changed());
    }

    /// The same length and another time, a file that goes, and one that comes.
    #[test]
    fn every_kind_of_change_is_seen() {
        let dir = Dir::new("kinds");
        let files = [dir.write("a", "1", 0), dir.0.join("missing")];
        let mut watch = Watch::default();
        read(&mut watch, &files);
        dir.write("a", "2", 1);
        assert!(!watch.changed() && watch.changed());
        read(&mut watch, &files);
        dir.write("missing", "here", 0);
        assert!(!watch.changed() && watch.changed());
        read(&mut watch, &files);
        fs::remove_file(&files[0]).unwrap();
        assert!(!watch.changed() && watch.changed());
        read(&mut watch, &files);
        assert!(!watch.changed());
        // Back as it was read: nothing to do.
        dir.write("a", "2", 1);
        assert!(!watch.changed());
        fs::remove_file(&files[0]).unwrap();
        assert!(!watch.changed() && !watch.changed());
    }

    /// A file that is new to the model and was written while it was read is read again,
    /// once.
    #[test]
    fn a_file_written_while_the_model_was_read_is_read_again() {
        let dir = Dir::new("while");
        let main = dir.write("a", "1", 0);
        let mut watch = Watch::default();
        read(&mut watch, std::slice::from_ref(&main));
        let began = watch.before_reading();
        let new = dir.0.join("new");
        fs::write(&new, "1").unwrap();
        let files = [main, new];
        watch.after_reading(&files, began);
        assert!(!watch.changed() && watch.changed());
        read(&mut watch, &files);
        assert!(!watch.changed() && !watch.changed());
    }
}

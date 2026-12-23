//! What `view` says on stderr while it goes on. Whoever started it may never read that:
//! then lines are lost, and the page still follows the file.

use std::io::Write;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Duration;

use taktsim_run::Diagnostic;

use crate::args::Format;
use crate::render;

/// How many lines wait for a reader.
const WAITING: usize = 256;
/// How long the last lines get to be written as the command ends.
const LAST: Duration = Duration::from_millis(500);

enum Said {
    Line(String),
    /// Everything before it is written.
    All(SyncSender<()>),
}

/// A thread that writes, so that no other one waits for a reader.
#[derive(Clone)]
pub(super) struct Voice {
    lines: SyncSender<Said>,
    format: Format,
}

impl Voice {
    /// Writes to `out`, which is stderr but in a test.
    pub(super) fn new(mut out: impl Write + Send + 'static, format: Format) -> Self {
        let (lines, said) = sync_channel(WAITING);
        std::thread::spawn(move || {
            for line in said {
                match line {
                    // If it cannot be written there is nowhere to say so.
                    Said::Line(line) => drop(out.write_all(line.as_bytes())),
                    Said::All(done) => drop(done.send(())),
                }
            }
        });
        Self { lines, format }
    }

    /// Says each line, or drops it if too many wait already.
    pub(super) fn say(&self, lines: &[Diagnostic]) {
        for line in lines {
            let _ = self
                .lines
                .try_send(Said::Line(render::line(line, self.format)));
        }
    }

    /// Waits until all is written that was said, but not for long.
    pub(super) fn finish(&self) {
        let (done, wait) = sync_channel(1);
        if self.lines.try_send(Said::All(done)).is_ok() {
            let _ = wait.recv_timeout(LAST);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone, Default)]
    struct Kept(Arc<Mutex<Vec<u8>>>);

    impl Write for Kept {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn what_was_said_is_written_before_the_end() {
        let kept = Kept::default();
        let voice = Voice::new(kept.clone(), Format::Text);
        voice.say(&[
            Diagnostic::error("a.b", "one"),
            Diagnostic::error("a.b", "two"),
        ]);
        voice.finish();
        let text = String::from_utf8(kept.0.lock().unwrap().clone()).unwrap();
        assert!(text.contains("one") && text.contains("two"), "{text}");
    }

    /// A pipe that is full and that nobody reads.
    #[test]
    fn a_reader_that_does_not_read_stops_nobody() {
        let kept = Kept::default();
        let full = kept.0.lock().unwrap();
        let voice = Voice::new(kept.clone(), Format::Text);
        let line = Diagnostic::error("a.b", "one");
        for _ in 0..3 * WAITING {
            voice.say(std::slice::from_ref(&line));
        }
        voice.finish();
        drop(full);
    }
}

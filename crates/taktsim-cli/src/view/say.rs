//! What `view` says on stderr while it goes on. Whoever started it may never read that:
//! then lines are left out, and the page still follows the file.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use taktsim_run::Diagnostic;

use crate::args::Format;
use crate::render;

/// How many lines wait for a reader before more are left out.
const WAITING: usize = 256;
/// How long the last lines get to be written as the command ends.
const LAST: Duration = Duration::from_millis(500);

/// The lines that wait to be written.
#[derive(Default)]
struct Queue {
    lines: VecDeque<String>,
    /// How many were left out after them.
    left_out: usize,
    /// A line is being written.
    writing: bool,
}

impl Queue {
    /// Puts a line behind the others, and before it how many are missing there.
    fn push(&mut self, line: String, format: Format) {
        let gap = self.gap(format);
        self.lines.extend(gap);
        self.lines.push_back(line);
    }

    /// How many lines were left out, as a line; `None` if none were.
    fn gap(&mut self, format: Format) -> Option<String> {
        let count = std::mem::take(&mut self.left_out);
        (count > 0).then(|| {
            let line = Diagnostic::warning(
                "view.lines_left_out",
                "lines are left out here, as nobody read those before them in time",
            )
            .found(format!("{count} lines"));
            render::line(&line, format)
        })
    }
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
}

impl Shared {
    /// The queue. No code panics while it holds the lock, so a poisoned one is whole.
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The next line to write, once there is one.
    fn next(&self, format: Format) -> String {
        let mut queue = self.lock();
        queue.writing = false;
        loop {
            let line = queue.lines.pop_front().or_else(|| queue.gap(format));
            if let Some(line) = line {
                queue.writing = true;
                return line;
            }
            self.changed.notify_all();
            queue = self
                .changed
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// A thread that writes, so that no other one waits for a reader.
#[derive(Clone)]
pub(super) struct Voice {
    shared: Arc<Shared>,
    format: Format,
}

impl Voice {
    /// Writes to `out`, which is stderr but in a test.
    pub(super) fn new(mut out: impl Write + Send + 'static, format: Format) -> Self {
        let shared = Arc::new(Shared::default());
        let said = Arc::clone(&shared);
        std::thread::spawn(move || {
            loop {
                // If it cannot be written there is nowhere to say so.
                let _ = out.write_all(said.next(format).as_bytes());
            }
        });
        Self { shared, format }
    }

    /// Says each line, or leaves them all out if too many wait already. What one version of
    /// the model has to say is never cut: nobody could have read it any faster.
    pub(super) fn say(&self, lines: &[Diagnostic]) {
        let mut queue = self.shared.lock();
        if queue.lines.len() < WAITING {
            for line in lines {
                queue.push(render::line(line, self.format), self.format);
            }
        } else {
            queue.left_out += lines.len();
        }
        drop(queue);
        self.shared.changed.notify_all();
    }

    /// Says a line that somebody waits for, however many wait already.
    pub(super) fn say_surely(&self, line: &Diagnostic) {
        let line = render::line(line, self.format);
        self.shared.lock().push(line, self.format);
        self.shared.changed.notify_all();
    }

    /// Waits until all is written that was said, but not for long.
    pub(super) fn finish(&self) {
        let _ = self
            .shared
            .changed
            .wait_timeout_while(self.shared.lock(), LAST, |queue| {
                queue.writing || queue.left_out > 0 || !queue.lines.is_empty()
            });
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
    fn a_reader_that_does_not_read_stops_nobody_and_loses_a_part() {
        let kept = Kept::default();
        let full = kept.0.lock().unwrap();
        let voice = Voice::new(kept.clone(), Format::Text);
        let line = Diagnostic::error("a.b", "one");
        voice.say(std::slice::from_ref(&line));
        // The first one is on its way out, and stays there.
        while !voice.shared.lock().writing {
            std::thread::yield_now();
        }
        for _ in 1..3 * WAITING {
            voice.say(std::slice::from_ref(&line));
        }
        voice.say_surely(&Diagnostic::progress("a.c", "last"));
        voice.finish();
        drop(full);
        voice.finish();
        voice.say(&[Diagnostic::error("a.b", "two")]);
        voice.finish();
        let text = String::from_utf8(kept.0.lock().unwrap().clone()).unwrap();
        let count = |what: &str| text.matches(what).count();
        assert_eq!(count("one"), WAITING + 1);
        let gap = format!("{} lines", 2 * WAITING - 1);
        let place = |what: &str| text.find(what).unwrap();
        assert!(place(&gap) < place("last"), "{text}");
        assert!(place("last") < place("two"), "{text}");
    }
}

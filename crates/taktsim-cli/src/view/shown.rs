//! What the open pages show: the recording of the newest model that loaded, and the
//! errors of the last edit, as the frames of ADR-0063 §2. One thread writes, and each
//! page reads at its own pace.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// What a frame holds: its second part, after its length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Kind {
    /// A run starts: the recording's header.
    Header = 0,
    /// A block of the recording.
    Block = 1,
    /// The run has ended: the recording's end.
    End = 2,
    /// The errors of the last edit; none if the file loads as shown.
    Errors = 3,
    /// Nothing: whoever writes notices that the page is gone.
    Alive = 4,
}

/// A frame: the length of what follows as a little-endian `u32`, the kind, the payload.
pub(super) fn frame(kind: Kind, payload: &[u8]) -> Arc<[u8]> {
    // A payload is a block or a document, far below 4 GiB; a run ends before it.
    let length = u32::try_from(payload.len() + 1).unwrap_or(u32::MAX);
    let mut bytes = Vec::with_capacity(payload.len() + 5);
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.push(kind as u8);
    bytes.extend_from_slice(payload);
    bytes.into()
}

#[derive(Debug, Default)]
struct State {
    /// The number of the recording shown, from 1; 0 before the first.
    recording: u32,
    /// Its frames so far.
    frames: Vec<Arc<[u8]>>,
    /// The size of `frames`.
    bytes: usize,
    /// How often `errors` was said during this recording.
    edits: u32,
    /// What the pages are to know of errors: an empty list if there are none.
    errors: Option<Arc<[u8]>>,
    /// Whether the last edit does not load, or cannot be run.
    broken: bool,
    /// Why the run failed, if it did.
    failed: Option<Arc<[u8]>>,
    /// The number of the last version that loaded, whether or not its recording began.
    newest: u32,
    /// The flag that cuts each run which may still go on, by the number of its recording.
    runs: Vec<(u32, Arc<AtomicBool>)>,
}

impl State {
    /// Cuts every run but those that `stay` names.
    fn cut(&mut self, stay: impl Fn(u32) -> bool) {
        self.runs.retain(|(number, cancel)| {
            let stays = stay(*number);
            if !stays {
                cancel.store(true, Ordering::Relaxed);
            }
            stays
        });
    }
}

/// The frames, shared by the run that makes them and the pages that show them.
#[derive(Debug)]
pub(super) struct Shown {
    state: Mutex<State>,
    changed: Condvar,
    /// The frame with no errors.
    well: Arc<[u8]>,
}

/// How far a page has read.
#[derive(Debug, Default)]
pub(super) struct Place {
    recording: u32,
    frames: usize,
    edits: u32,
    /// It has heard of errors, or of none, since the header.
    told: bool,
}

impl Shown {
    /// Nothing is shown yet. `none` is the payload of an empty list of errors.
    pub(super) fn new(none: &[u8]) -> Self {
        Self {
            state: Mutex::default(),
            changed: Condvar::new(),
            well: frame(Kind::Errors, none),
        }
    }

    /// The state. No code panics while it holds the lock, so a poisoned one is whole.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Begins the recording of a version that was [`loaded`](Self::loaded), unless its run is
    /// cut already: what was shown before is gone, and its run is cut. The errors of an edit
    /// made since this one loaded stay.
    pub(super) fn begin(&self, recording: u32, header: &[u8]) {
        let header = frame(Kind::Header, header);
        let mut state = self.lock();
        if !state.runs.iter().any(|(number, _)| *number == recording) {
            return;
        }
        state.cut(|number| number >= recording);
        // A page keeps the errors it was told until it hears of new ones, or of none.
        let errors = state.errors.take().filter(|_| state.broken);
        let broken = errors.is_some();
        *state = State {
            recording,
            bytes: header.len(),
            frames: vec![header],
            edits: 1,
            broken,
            errors: Some(errors.unwrap_or_else(|| Arc::clone(&self.well))),
            failed: None,
            newest: state.newest,
            runs: std::mem::take(&mut state.runs),
        };
        drop(state);
        self.changed.notify_all();
    }

    /// Notes that the last edit loads and is run as `recording`, which `cancel` cuts. The
    /// pages hear of it once the recording begins. Until then the one shown goes on, as
    /// this one may turn out not to run; any other is not needed any more.
    pub(super) fn loaded(&self, recording: u32, cancel: Arc<AtomicBool>) {
        let mut state = self.lock();
        let shown = state.recording;
        state.cut(|number| number == shown);
        state.runs.push((recording, cancel));
        state.newest = recording;
        state.broken = false;
    }

    /// Says why the last edit, which loaded as `recording`, cannot be run, unless there
    /// was another edit since: what is shown stays.
    pub(super) fn refused(&self, recording: u32, errors: &[u8]) {
        let mut state = self.lock();
        if state.newest == recording && !state.broken {
            state.broken = true;
            self.say(state, frame(Kind::Errors, errors));
        }
    }

    /// Adds a frame to `recording`: its size so far, or `None` once a newer one is shown.
    pub(super) fn add(&self, recording: u32, kind: Kind, payload: &[u8]) -> Option<usize> {
        let frame = frame(kind, payload);
        let mut state = self.lock();
        if state.recording != recording {
            return None;
        }
        state.bytes += frame.len();
        state.frames.push(frame);
        let bytes = state.bytes;
        drop(state);
        self.changed.notify_all();
        Some(bytes)
    }

    /// Says what is wrong with the last edit.
    pub(super) fn broken(&self, errors: &[u8]) {
        let mut state = self.lock();
        state.broken = true;
        self.say(state, frame(Kind::Errors, errors));
    }

    /// Says that the last edit loads and is what is shown: with an empty list of errors, or
    /// with why its run failed.
    pub(super) fn mended(&self) {
        let mut state = self.lock();
        state.broken = false;
        let errors = state.failed.clone();
        self.say(state, errors.unwrap_or_else(|| Arc::clone(&self.well)));
    }

    /// Says why the run of `recording` failed, once the last edit has no errors.
    pub(super) fn failed(&self, recording: u32, errors: &[u8]) {
        let frame = frame(Kind::Errors, errors);
        let mut state = self.lock();
        if state.recording != recording {
            return;
        }
        state.failed = Some(Arc::clone(&frame));
        if !state.broken {
            self.say(state, frame);
        }
    }

    fn say(&self, mut state: MutexGuard<'_, State>, errors: Arc<[u8]>) {
        state.edits += 1;
        state.errors = Some(errors);
        drop(state);
        self.changed.notify_all();
    }

    /// The next frame for a page that has read up to `place`; `None` if there is none
    /// within `patience`. Right after the header comes what is wrong with the last edit, an
    /// empty list if nothing is: a page that comes back need not wait for a long recording
    /// to know it. Why the run failed comes after its end.
    pub(super) fn next(&self, place: &mut Place, patience: Duration) -> Option<Arc<[u8]>> {
        let nothing_new = |state: &mut State| {
            state.recording == place.recording
                && state.frames.len() == place.frames
                && state.edits == place.edits
        };
        let (state, _) = self
            .changed
            .wait_timeout_while(self.lock(), patience, nothing_new)
            .unwrap_or_else(PoisonError::into_inner);
        if state.recording != place.recording {
            *place = Place {
                recording: state.recording,
                ..Place::default()
            };
        }
        let of_the_run = state.failed.is_some() && state.errors == state.failed;
        if place.frames > 0 && state.edits != place.edits && !of_the_run {
            place.told = true;
            place.edits = state.edits;
            return state.errors.clone();
        }
        if place.frames > 0 && !place.told {
            place.told = true;
            return Some(Arc::clone(&self.well));
        }
        if let Some(frame) = state.frames.get(place.frames) {
            place.frames += 1;
            return Some(Arc::clone(frame));
        }
        if state.edits == place.edits {
            return None;
        }
        place.edits = state.edits;
        state.errors.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Duration = Duration::ZERO;

    /// The kinds and payloads a page gets that has read up to `place`.
    fn read(shown: &Shown, place: &mut Place) -> Vec<(u8, String)> {
        std::iter::from_fn(|| shown.next(place, NOW))
            .map(|frame| {
                let length = u32::from_le_bytes(frame[..4].try_into().unwrap());
                assert_eq!(length as usize, frame.len() - 4);
                (frame[4], String::from_utf8(frame[5..].to_vec()).unwrap())
            })
            .collect()
    }

    /// A version loads: the flag that cuts its run.
    fn load(shown: &Shown, recording: u32) -> Arc<AtomicBool> {
        let cancel = Arc::new(AtomicBool::new(false));
        shown.loaded(recording, Arc::clone(&cancel));
        cancel
    }

    /// A version loads, and its recording begins.
    fn begin(shown: &Shown, recording: u32, header: &[u8]) {
        load(shown, recording);
        shown.begin(recording, header);
    }

    fn text(frames: &[(u8, &str)]) -> Vec<(u8, String)> {
        frames.iter().map(|(k, t)| (*k, (*t).to_owned())).collect()
    }

    #[test]
    fn a_page_gets_each_frame_once_and_a_new_one_gets_them_all() {
        let shown = Shown::new(b"well");
        let mut early = Place::default();
        assert_eq!(read(&shown, &mut early), []);
        begin(&shown, 1, b"h");
        assert_eq!(shown.add(1, Kind::Block, b"b0"), Some(6 + 7));
        assert_eq!(
            read(&shown, &mut early),
            text(&[(0, "h"), (3, "well"), (1, "b0")])
        );
        shown.add(1, Kind::End, b"e").unwrap();
        assert_eq!(read(&shown, &mut early), text(&[(2, "e")]));
        let mut late = Place::default();
        assert_eq!(
            read(&shown, &mut late),
            text(&[(0, "h"), (3, "well"), (1, "b0"), (2, "e")])
        );
    }

    #[test]
    fn a_new_recording_takes_over_and_the_old_one_adds_nothing() {
        let shown = Shown::new(b"well");
        let mut place = Place::default();
        begin(&shown, 1, b"h1");
        shown.add(1, Kind::Block, b"old").unwrap();
        assert_eq!(shown.next(&mut place, NOW).unwrap()[4], 0);
        begin(&shown, 2, b"h2");
        assert_eq!(shown.add(1, Kind::Block, b"late"), None);
        shown.add(2, Kind::Block, b"new").unwrap();
        assert_eq!(
            read(&shown, &mut place),
            text(&[(0, "h2"), (3, "well"), (1, "new")])
        );
    }

    #[test]
    fn the_errors_of_an_edit_come_after_the_header_and_end_with_the_recording() {
        let shown = Shown::new(b"well");
        let mut first = Place::default();
        shown.broken(b"not yet");
        assert_eq!(read(&shown, &mut first), text(&[(3, "not yet")]));
        load(&shown, 1);
        shown.begin(1, b"h");
        assert_eq!(read(&shown, &mut first), text(&[(0, "h"), (3, "well")]));
        shown.broken(b"broken");
        assert_eq!(read(&shown, &mut first), text(&[(3, "broken")]));
        shown.add(1, Kind::Block, b"b").unwrap();
        let mut second = Place::default();
        let broken = text(&[(0, "h"), (3, "broken"), (1, "b")]);
        assert_eq!(read(&shown, &mut second), broken);
        shown.mended();
        assert_eq!(read(&shown, &mut first), text(&[(3, "well"), (1, "b")]));
        begin(&shown, 2, b"h2");
        assert_eq!(read(&shown, &mut second), text(&[(0, "h2"), (3, "well")]));
    }

    /// The run of an edit begins after the next edit is there already, and is broken.
    #[test]
    fn a_recording_that_begins_late_keeps_the_errors_of_the_next_edit() {
        let shown = Shown::new(b"well");
        let mut place = Place::default();
        load(&shown, 2);
        shown.broken(b"broken");
        shown.begin(2, b"h2");
        assert_eq!(read(&shown, &mut place), text(&[(0, "h2"), (3, "broken")]));
        shown.begin(1, b"h1");
        assert_eq!(read(&shown, &mut place), []);
    }

    /// What cannot be run leaves the last recording, and says nothing over a newer edit.
    #[test]
    fn a_model_that_cannot_be_run_leaves_what_is_shown() {
        let shown = Shown::new(b"well");
        let mut place = Place::default();
        begin(&shown, 1, b"h");
        load(&shown, 2);
        shown.refused(2, b"no seed");
        assert_eq!(read(&shown, &mut place), text(&[(0, "h"), (3, "no seed")]));
        shown.broken(b"broken");
        shown.refused(2, b"no seed");
        assert_eq!(read(&shown, &mut place), text(&[(3, "broken")]));
        load(&shown, 3);
        shown.refused(2, b"no seed");
        assert_eq!(read(&shown, &mut place), []);
    }

    /// The run that is shown goes on until the next recording begins, which cuts all
    /// before it: one that cannot be run cuts none.
    #[test]
    fn a_run_is_cut_once_a_newer_recording_begins() {
        let shown = Shown::new(b"well");
        let is_cut = |run: &Arc<AtomicBool>| run.load(Ordering::Relaxed);
        let first = load(&shown, 1);
        shown.begin(1, b"h1");
        let second = load(&shown, 2);
        shown.refused(2, b"no seed");
        assert!(!is_cut(&first));
        let third = load(&shown, 3);
        assert_eq!([&first, &second, &third].map(is_cut), [false, true, false]);
        // Its first block was on the way already.
        shown.begin(2, b"h2");
        assert!(!is_cut(&first));
        assert_eq!(shown.add(1, Kind::Block, b"b"), Some(6 + 6 + 1));
        shown.begin(3, b"h3");
        assert_eq!([&first, &third].map(is_cut), [true, false]);
    }

    /// The errors of an edit go before those of the run it did not replace, which are
    /// said again once the edit is taken back.
    #[test]
    fn a_failed_run_says_why() {
        let shown = Shown::new(b"well");
        let mut place = Place::default();
        begin(&shown, 1, b"h");
        shown.add(1, Kind::End, b"e").unwrap();
        shown.failed(1, b"stalled");
        // The page tells a failed run from a broken file by the end that came before.
        let whole = text(&[(0, "h"), (3, "well"), (2, "e"), (3, "stalled")]);
        assert_eq!(read(&shown, &mut place), whole);
        assert_eq!(read(&shown, &mut Place::default()), whole);
        shown.broken(b"broken");
        shown.failed(1, b"stalled");
        assert_eq!(read(&shown, &mut place), text(&[(3, "broken")]));
        shown.mended();
        assert_eq!(read(&shown, &mut place), text(&[(3, "stalled")]));
        begin(&shown, 2, b"h2");
        shown.failed(1, b"stalled");
        assert_eq!(read(&shown, &mut place), text(&[(0, "h2"), (3, "well")]));
    }

    #[test]
    fn a_waiting_page_wakes() {
        let shown = Shown::new(b"well");
        std::thread::scope(|scope| {
            let page = scope.spawn(|| shown.next(&mut Place::default(), Duration::from_mins(1)));
            begin(&shown, 1, b"h");
            assert_eq!(page.join().unwrap().unwrap()[5..], *b"h");
        });
    }
}

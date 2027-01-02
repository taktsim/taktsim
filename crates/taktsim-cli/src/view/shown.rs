//! What the open pages show: the recording of the newest model that loaded, and the
//! errors of the last edit, as the frames of ADR-0063 §2. One thread writes, and each
//! page reads at its own pace.

use std::collections::BTreeSet;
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
    /// Where a person put the components: what the layout file says (ADR-0065).
    Layout = 5,
    /// Where the page is to go: to a component, and to a moment unless it stays at its own.
    Focus = 6,
    /// The shapes that stations and units have of their own (ADR-0066).
    Shapes = 7,
    /// What to change first in the stored run that is shown (ADR-0071 §7).
    Explained = 8,
    /// What the model says and may not mean: the warnings of `validate`.
    Warnings = 9,
    /// How well this line fits measured data (ADR-0078): part of each recording, after its header.
    Fit = 10,
    /// What each stop of a day cost, and which are struck out (ADR-0077 §8): part of each
    /// recording, and once more when it is known what the day makes without them.
    Stops = 11,
}

/// What is said beside the recording, for every page, also one that opens later.
#[derive(Debug, Default)]
struct Beside {
    said: Option<Arc<[u8]>>,
    /// How often that was new.
    news: u32,
}

/// What is beside the recording: the files beside the model, the answer of `explain`, and
/// what the model warns of; in the order in which a page hears of them. The shapes say how much room a station needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Aside {
    Shapes = 0,
    Layout = 1,
    Explained = 2,
    Warnings = 3,
}

impl Aside {
    /// How many there are.
    const COUNT: usize = 4;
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

/// What is shown: a model's file, or a stored run.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Source {
    /// The file's name.
    pub(super) file: Option<String>,
    /// The run's id.
    pub(super) run: Option<String>,
}

/// What `view focus` may name of the recording shown.
#[derive(Debug, Default)]
pub(super) struct Contents {
    pub(super) source: Source,
    /// The ids of the components.
    pub(super) components: Vec<String>,
    /// How long the run lasts, in seconds: up to its horizon, until it ends earlier.
    pub(super) lasts: f64,
}

impl Contents {
    fn has(&self, component: &str) -> bool {
        self.components.iter().any(|known| known == component)
    }

    fn holds(&self, component: Option<&str>, time: Option<f64>) -> bool {
        component.is_none_or(|id| self.has(id)) && time.is_none_or(|time| time <= self.lasts)
    }
}

/// Where the pages were sent.
#[derive(Debug)]
struct Goal {
    component: Option<String>,
    time: Option<f64>,
    frame: Arc<[u8]>,
}

/// What came of a wish to go somewhere.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Moved {
    /// This many pages of what is shown go there; with none open, the next one does.
    Pages(u64, Source),
    /// No recording is shown yet.
    Nothing,
    /// The model has no such component, but these.
    Unknown(Vec<String>),
    /// The run lasts so many seconds.
    Beyond(f64),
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
    contents: Contents,
    /// The pages that are open, by number, and how many there ever were.
    pages: BTreeSet<u64>,
    opened: u64,
    /// What is said beside the recording, by [`Aside`].
    beside: [Beside; Aside::COUNT],
    /// Where the pages were last sent, and how often they were sent anywhere.
    focus: Option<Goal>,
    focuses: u32,
    /// No page was there to go: the next one does.
    waits: bool,
}

impl State {
    /// How often each of what is beside the recording was new.
    fn news(&self) -> [u32; Aside::COUNT] {
        self.beside.each_ref().map(|beside| beside.news)
    }

    /// The next page is not sent to what is gone.
    fn drop_what_is_gone(&mut self) {
        let contents = &self.contents;
        let fits = |goal: &Goal| contents.holds(goal.component.as_deref(), goal.time);
        self.focus = self.focus.take().filter(fits);
        self.waits &= self.focus.is_some();
    }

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
    /// The page's number; `None` in a test without one.
    page: Option<u64>,
    focuses: u32,
    /// How often each of what is beside the recording was new as this page heard of it, during this
    /// recording.
    beside: [u32; Aside::COUNT],
}

/// An open page.
pub(super) struct Page<'a> {
    shown: &'a Shown,
    id: u64,
    place: Place,
}

impl Page<'_> {
    /// Its next frame; `None` if there is none within `patience`.
    pub(super) fn next(&mut self, patience: Duration) -> Option<Arc<[u8]>> {
        self.shown.next(&mut self.place, patience)
    }

    /// Its number, for [`Shown::close`].
    pub(super) const fn id(&self) -> u64 {
        self.id
    }
}

impl Drop for Page<'_> {
    fn drop(&mut self) {
        self.shown.close(self.id);
    }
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
    pub(super) fn begin(&self, recording: u32, header: &[u8], contents: Contents) {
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
            contents,
            pages: std::mem::take(&mut state.pages),
            opened: state.opened,
            waits: state.waits,
            focus: state.focus.take(),
            beside: std::mem::take(&mut state.beside),
            focuses: state.focuses,
        };
        state.drop_what_is_gone();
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

    /// Ends `recording` with its last frame: the run lasted so many seconds.
    pub(super) fn end(&self, recording: u32, payload: &[u8], lasts: f64) {
        let mut state = self.lock();
        if state.recording == recording {
            state.contents.lasts = lasts;
            state.drop_what_is_gone();
        }
        drop(state);
        self.add(recording, Kind::End, payload);
    }

    /// Says what is beside the recording now.
    pub(super) fn says(&self, aside: Aside, payload: &[u8]) {
        let kind = match aside {
            Aside::Shapes => Kind::Shapes,
            Aside::Layout => Kind::Layout,
            Aside::Explained => Kind::Explained,
            Aside::Warnings => Kind::Warnings,
        };
        let mut state = self.lock();
        let beside = &mut state.beside[aside as usize];
        beside.news += 1;
        beside.said = Some(frame(kind, payload));
        drop(state);
        self.changed.notify_all();
    }

    /// Sends the first page that opens to `time`.
    pub(super) fn open_at(&self, time: f64, payload: &[u8]) {
        let mut state = self.lock();
        state.focuses += 1;
        state.focus = Some(Goal {
            component: None,
            time: Some(time),
            frame: frame(Kind::Focus, payload),
        });
        state.waits = true;
    }

    /// A page opens. It gets everything from its start, and goes where one was sent when
    /// none was open.
    pub(super) fn open(&self) -> Page<'_> {
        let mut state = self.lock();
        state.opened += 1;
        let id = state.opened;
        state.pages.insert(id);
        let focuses = state.focuses - u32::from(state.waits);
        state.waits = false;
        Page {
            shown: self,
            id,
            place: Place {
                focuses,
                page: Some(id),
                ..Place::default()
            },
        }
    }

    /// The page with this number is gone: it wakes, and is not counted any more.
    pub(super) fn close(&self, page: u64) {
        self.lock().pages.remove(&page);
        self.changed.notify_all();
    }

    /// Sends the pages to `component` at `time`, in seconds of the run, with `payload`. An
    /// edit that brings the component or a longer run may still be on its way: that is
    /// waited for, for as long as `patience`.
    pub(super) fn focus(
        &self,
        component: &str,
        time: Option<f64>,
        payload: &[u8],
        patience: Duration,
    ) -> Moved {
        let not_there = |state: &mut State| {
            state.recording == 0 || !state.contents.holds(Some(component), time)
        };
        let (mut state, _) = self
            .changed
            .wait_timeout_while(self.lock(), patience, not_there)
            .unwrap_or_else(PoisonError::into_inner);
        if state.recording == 0 {
            return Moved::Nothing;
        }
        if !state.contents.has(component) {
            return Moved::Unknown(state.contents.components.clone());
        }
        if !state.contents.holds(Some(component), time) {
            return Moved::Beyond(state.contents.lasts);
        }
        state.focuses += 1;
        state.focus = Some(Goal {
            component: Some(component.to_owned()),
            time,
            frame: frame(Kind::Focus, payload),
        });
        state.waits = state.pages.is_empty();
        let pages = u64::try_from(state.pages.len()).unwrap_or(u64::MAX);
        let source = state.contents.source.clone();
        drop(state);
        self.changed.notify_all();
        Moved::Pages(pages, source)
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
    /// to know it. Why the run failed comes after its end, and no empty list before it: a
    /// page that comes back keeps the reason it knows. Next, after each header, come the
    /// shapes and where the components stand, before anything is drawn, and then where to go,
    /// as the page waits for the moment by itself. What the model warns of is said before the
    /// first recording too.
    fn next(&self, place: &mut Place, patience: Duration) -> Option<Arc<[u8]>> {
        const WARNINGS: usize = Aside::Warnings as usize;
        let nothing_new = |state: &mut State| {
            place.page.is_none_or(|page| state.pages.contains(&page))
                && state.recording == place.recording
                && state.frames.len() == place.frames
                && state.edits == place.edits
                && state.news()[WARNINGS] == place.beside[WARNINGS]
                && (state.recording == 0
                    || state.focuses == place.focuses && state.news() == place.beside)
        };
        let (state, _) = self
            .changed
            .wait_timeout_while(self.lock(), patience, nothing_new)
            .unwrap_or_else(PoisonError::into_inner);
        if state.recording != place.recording {
            *place = Place {
                recording: state.recording,
                focuses: place.focuses,
                page: place.page,
                ..Place::default()
            };
        }
        let of_the_run = state.failed.is_some() && state.errors == state.failed;
        if place.frames > 0 && state.edits != place.edits && !of_the_run {
            place.edits = state.edits;
            return state.errors.clone();
        }
        // Before the first recording only the warnings are said: its model may be one that cannot
        // be run, and they are about the file.
        let sayable = |one: &usize| place.frames > 0 || state.recording == 0 && *one == WARNINGS;
        if let Some(one) = (0..Aside::COUNT)
            .filter(sayable)
            .find(|one| state.news()[*one] != place.beside[*one])
        {
            place.beside[one] = state.news()[one];
            return state.beside[one].said.clone();
        }
        if place.frames > 0 && state.focuses != place.focuses {
            place.focuses = state.focuses;
            if let Some(goal) = &state.focus {
                return Some(Arc::clone(&goal.frame));
            }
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

    fn file() -> Source {
        Source {
            file: Some("line.yaml".to_owned()),
            run: None,
        }
    }

    fn line() -> Contents {
        Contents {
            components: vec!["cut".to_owned(), "weld".to_owned()],
            lasts: 60.0,
            source: file(),
        }
    }

    fn to(pages: u64) -> Moved {
        Moved::Pages(pages, file())
    }

    /// Where to go comes right after the header, once to each page, and to the next one if
    /// none is open.
    #[test]
    fn every_open_page_goes_there_once() {
        let shown = Shown::new(b"well");
        let go = |id: &str, time| shown.focus(id, time, id.as_bytes(), NOW);
        assert_eq!(go("cut", None), Moved::Nothing);
        begin(&shown, 1, b"h");
        shown.add(1, Kind::Block, b"b").unwrap();
        assert_eq!(go("cut", None), to(0));
        assert_eq!(go("weld", Some(60.0)), to(0));
        let all = |page: &mut Page<'_>| read(&shown, &mut page.place);
        let mut first = shown.open();
        assert_eq!(
            all(&mut first),
            text(&[(0, "h"), (3, "well"), (6, "weld"), (1, "b")])
        );
        let mut second = shown.open();
        assert_eq!(all(&mut second), text(&[(0, "h"), (3, "well"), (1, "b")]));
        assert_eq!(go("cut", None), to(2));
        for page in [&mut first, &mut second] {
            assert_eq!(all(page), text(&[(6, "cut")]));
        }
        begin(&shown, 2, b"h2");
        assert_eq!(all(&mut first), text(&[(0, "h2"), (3, "well")]));
        drop((first, second));
        assert_eq!(go("cut", None), to(0));
        assert_eq!(go("drill", None), Moved::Unknown(line().components));
        assert_eq!(go("cut", Some(60.5)), Moved::Beyond(60.0));
        // It stops early: what waits for a page is dropped, as that moment never comes.
        assert_eq!(go("cut", Some(50.0)), to(0));
        shown.end(2, b"e", 10.0);
        assert!(!all(&mut shown.open()).iter().any(|(kind, _)| *kind == 6));
        assert_eq!(go("cut", Some(10.5)), Moved::Beyond(10.0));
    }

    /// The shapes and where the components stand come after each header, and when a file
    /// changed.
    #[test]
    fn the_files_beside_the_model_come_with_each_recording() {
        let shown = Shown::new(b"well");
        shown.says(Aside::Layout, b"l1");
        shown.says(Aside::Shapes, b"s1");
        let mut place = Place::default();
        assert_eq!(read(&shown, &mut place), []);
        begin(&shown, 1, b"h");
        shown.add(1, Kind::Block, b"b").unwrap();
        let whole = text(&[(0, "h"), (3, "well"), (7, "s1"), (5, "l1"), (1, "b")]);
        assert_eq!(read(&shown, &mut place), whole);
        shown.says(Aside::Layout, b"l2");
        assert_eq!(read(&shown, &mut place), text(&[(5, "l2")]));
        shown.says(Aside::Shapes, b"s2");
        assert_eq!(read(&shown, &mut place), text(&[(7, "s2")]));
        begin(&shown, 2, b"h2");
        let whole = text(&[(0, "h2"), (3, "well"), (7, "s2"), (5, "l2")]);
        assert_eq!(read(&shown, &mut place), whole);
    }

    /// The answer of `explain` comes with the recording, to a page that comes later too.
    #[test]
    fn what_to_change_first_comes_with_the_recording() {
        let shown = Shown::new(b"well");
        shown.says(Aside::Explained, b"e");
        begin(&shown, 1, b"h");
        shown.add(1, Kind::Block, b"b").unwrap();
        for _ in 0..2 {
            let whole = text(&[(0, "h"), (3, "well"), (8, "e"), (1, "b")]);
            assert_eq!(read(&shown, &mut Place::default()), whole);
        }
    }

    /// What the model warns of comes after each header, last of what is beside the recording,
    /// and when an edit changes it.
    #[test]
    fn the_warnings_come_with_each_recording() {
        let shown = Shown::new(b"well");
        shown.says(Aside::Warnings, b"w1");
        shown.says(Aside::Layout, b"l");
        begin(&shown, 1, b"h");
        shown.add(1, Kind::Block, b"b").unwrap();
        let mut place = Place::default();
        let whole = text(&[(0, "h"), (3, "well"), (5, "l"), (9, "w1"), (1, "b")]);
        assert_eq!(read(&shown, &mut place), whole);
        shown.says(Aside::Warnings, b"w2");
        assert_eq!(read(&shown, &mut place), text(&[(9, "w2")]));
        begin(&shown, 2, b"h2");
        let whole = text(&[(0, "h2"), (3, "well"), (5, "l"), (9, "w2")]);
        assert_eq!(read(&shown, &mut place), whole);
    }

    /// Without a recording, as of a model that cannot be run, the warnings are said, once to
    /// each page, and again with the first recording.
    #[test]
    fn the_warnings_do_not_wait_for_a_recording() {
        let shown = Shown::new(b"well");
        shown.says(Aside::Layout, b"l");
        shown.says(Aside::Warnings, b"w1");
        load(&shown, 1);
        shown.refused(1, b"no seed");
        let mut place = Place::default();
        let both = text(&[(9, "w1"), (3, "no seed")]);
        assert_eq!(read(&shown, &mut place), both);
        assert_eq!(read(&shown, &mut Place::default()), both);
        shown.says(Aside::Warnings, b"w2");
        assert_eq!(read(&shown, &mut place), text(&[(9, "w2")]));
        begin(&shown, 2, b"h");
        let whole = text(&[(0, "h"), (3, "well"), (5, "l"), (9, "w2")]);
        assert_eq!(read(&shown, &mut place), whole);
    }

    /// What waits for a page is dropped when an edit takes the station or the moment away.
    #[test]
    fn nobody_is_sent_to_what_is_gone() {
        let shown = Shown::new(b"well");
        begin(&shown, 1, b"h");
        for (id, time) in [("cut", None), ("weld", Some(60.0))] {
            assert_eq!(shown.focus(id, time, b"f", NOW), to(0));
            load(&shown, 2);
            let shorter = Contents {
                components: vec!["weld".to_owned()],
                lasts: 30.0,
                ..line()
            };
            shown.begin(2, b"h2", shorter);
            let mut page = shown.open();
            let whole = text(&[(0, "h2"), (3, "well")]);
            assert_eq!(read(&shown, &mut page.place), whole);
            drop(page);
            begin(&shown, 3, b"h");
        }
    }

    /// One that is gone wakes, so that its connection ends, and is not counted.
    #[test]
    fn a_page_that_is_gone_is_not_waited_for() {
        let shown = Shown::new(b"well");
        begin(&shown, 1, b"h");
        let mut page = shown.open();
        read(&shown, &mut page.place);
        let id = page.id();
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| page.next(Duration::from_mins(1)));
            shown.close(id);
            assert_eq!(waiting.join().unwrap(), None);
        });
        assert_eq!(shown.focus("cut", None, b"f", NOW), to(0));
    }

    /// An agent adds a station and points to it at once.
    #[test]
    fn a_component_of_the_last_edit_is_waited_for() {
        let shown = Shown::new(b"well");
        load(&shown, 1);
        shown.begin(1, b"h", Contents::default());
        std::thread::scope(|scope| {
            let moved = scope.spawn(|| shown.focus("cut", None, b"f", Duration::from_mins(1)));
            begin(&shown, 2, b"h2");
            assert_eq!(moved.join().unwrap(), to(0));
        });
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
        shown.begin(recording, header, line());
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
        shown.begin(1, b"h", line());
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
        shown.begin(2, b"h2", line());
        assert_eq!(read(&shown, &mut place), text(&[(0, "h2"), (3, "broken")]));
        shown.begin(1, b"h1", line());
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
        shown.begin(1, b"h1", line());
        let second = load(&shown, 2);
        shown.refused(2, b"no seed");
        assert!(!is_cut(&first));
        let third = load(&shown, 3);
        assert_eq!([&first, &second, &third].map(is_cut), [false, true, false]);
        // Its first block was on the way already.
        shown.begin(2, b"h2", line());
        assert!(!is_cut(&first));
        assert_eq!(shown.add(1, Kind::Block, b"b"), Some(6 + 6 + 1));
        shown.begin(3, b"h3", line());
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
        let whole = text(&[(0, "h"), (2, "e"), (3, "stalled")]);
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

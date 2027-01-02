//! `taktsim stop-costs --view`: a day with its stops, what each cost, and the day again
//! without those that a person strikes out (ADR-0077 §8). The costs are those of
//! [`taktsim_run::DayOfStops`]; nothing is calculated here.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use taktsim_components::{Flow, Registry};
use taktsim_model::{Encode, Json};
use taktsim_run::{DayOfStops, Failure, StopsTogether};

use super::layout::{LayoutFile, Written};
use super::say::Voice;
use super::shapes::ShapesFile;
use super::shown::{Kind, Shown};
use super::{
    Encoded, MAX_RECORDING, Place, Purpose, Recording, Serving, Side, file_name, focus,
    have_panicked,
};
use crate::args::{Format, ViewArgs};
use crate::fail;

/// The stops that the pages want struck out. Each change adds to the last, so that two quick
/// clicks, or two open pages, do not undo each other.
pub(super) struct Wishes {
    /// How many stops the day has: their numbers are 1 to this.
    most: u32,
    struck: Mutex<BTreeSet<u32>>,
}

impl Wishes {
    fn new(most: u32, struck: &[u32]) -> Self {
        Self {
            most,
            struck: Mutex::new(struck.iter().copied().collect()),
        }
    }

    /// The set. No code panics while it holds the lock, so a poisoned one is whole.
    fn lock(&self) -> MutexGuard<'_, BTreeSet<u32>> {
        self.struck.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes down what a page asks for: `{"out": [3, 5], "back": [2]}`, the stops to strike out
    /// and those to bring back.
    pub(super) fn take_down(&self, body: &[u8]) -> Written {
        let wanted = read(body);
        let numbers = |key: &str| {
            let numbers = wanted.as_ref()?[key].as_array()?.iter().map(|number| {
                let Json::Integer(number) = number else {
                    return None;
                };
                let number = u32::try_from(*number).ok()?;
                (1..=self.most).contains(&number).then_some(number)
            });
            numbers.collect::<Option<Vec<u32>>>()
        };
        let (Some(out), Some(back)) = (numbers("out"), numbers("back")) else {
            return Written::Malformed(format!(
                "the request is not `{{\"out\": […], \"back\": […]}}` with numbers from 1 to {}",
                self.most
            ));
        };
        let mut struck = self.lock();
        struck.extend(out);
        struck.retain(|number| !back.contains(number));
        Written::Done(String::new())
    }

    /// What is to be struck out now, by number.
    fn now(&self) -> Vec<u32> {
        self.lock().iter().copied().collect()
    }
}

fn read(body: &[u8]) -> Option<Json> {
    focus::json(std::str::from_utf8(body).ok()?)
}

/// What the page reads of the day: its document, when it begins in the run in seconds, and
/// the stops struck out with what the day makes more without them. That is `waits` until it
/// has been tried.
fn said(
    day: &DayOfStops,
    struck: &[u32],
    together: Option<&StopsTogether>,
    waits: bool,
) -> Vec<u8> {
    Json::object([])
        .with("document", &Encoded(day.document().encode()))
        .with("begins", &Json::from(day.begins().as_secs_f64()))
        .with("struck", &struck.to_vec())
        .with_optional("together", together)
        .with("waits", &waits)
        .to_string()
        .into_bytes()
}

/// Plays the day for the pages, again with each change of what is struck out.
struct Player {
    registry: Arc<Registry<Flow>>,
    day: Arc<DayOfStops>,
    name: String,
    shown: Arc<Shown>,
    voice: Voice,
    number: u32,
    struck: Option<Vec<u32>>,
    /// Set once the day is played with other stops. The recording has a flag of its own, which
    /// its limit sets too, and the costs do not depend on that.
    replaced: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Player {
    /// Plays it without `struck`, unless that is what is shown.
    fn play(&mut self, struck: Vec<u32>) -> Result<(), Failure> {
        if self.struck.as_ref() == Some(&struck) {
            return Ok(());
        }
        let model = self.day.model(&self.registry, &struck)?;
        // The command has tried the ones it was given.
        let known = self.day.document().without.as_ref();
        let known = known.filter(|known| known.stops == struck).cloned();
        let waits = known.is_none() && !struck.is_empty() && self.day.document().has_an_answer();
        self.number += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        self.replaced.store(true, Ordering::Relaxed);
        self.replaced = Arc::new(AtomicBool::new(false));
        let replaced = Arc::clone(&self.replaced);
        let shown = Arc::clone(&self.shown);
        shown.loaded(self.number, Arc::clone(&cancel));
        let recording = Recording {
            registry: Arc::clone(&self.registry),
            number: self.number,
            name: self.name.clone(),
            fit: None,
            day: Some(said(&self.day, &struck, known.as_ref(), waits)),
            purpose: Purpose::Day,
            shown,
            cancel,
            refused: Arc::new(AtomicBool::new(false)),
            voice: self.voice.clone(),
            limit: MAX_RECORDING,
        };
        let day = Arc::clone(&self.day);
        self.struck = Some(struck.clone());
        // Whoever looks at the page hears there why a run failed.
        self.threads.push(std::thread::spawn(move || {
            let _ = recording.make_with(&model, day.first_seed());
            if !waits || replaced.load(Ordering::Relaxed) {
                return;
            }
            // The day is seen first, and what it makes more a moment later.
            let together = match day.without(&recording.registry, &struck, Some(&replaced)) {
                Ok(together) => together,
                Err(failure) => {
                    recording.voice.say(&failure.diagnostics);
                    None
                }
            };
            if replaced.load(Ordering::Relaxed) {
                return;
            }
            let said = said(&day, &struck, together.as_ref(), false);
            recording.shown.add(recording.number, Kind::Stops, &said);
        }));
        Ok(())
    }
}

/// Shows the `day` of the model at `path` until a signal comes, first without the stops that
/// the command was to leave out. Only this command knows the data, so the page follows no file
/// but those of the stations' places and shapes.
pub(crate) fn show_day(
    (registry, day): (Registry<Flow>, DayOfStops),
    (path, without): (&Path, &[u32]),
    place: Place,
    args: &ViewArgs,
    format: Format,
) -> u8 {
    let name = format!("{} on {}", file_name(path), day.document().day);
    let layout = Arc::new(LayoutFile::beside(path));
    let numbers = day.document().stops.iter().map(|stop| stop.number);
    let wishes = Arc::new(Wishes::new(numbers.max().unwrap_or(0), without));
    let side = Side {
        without: Some(Arc::clone(&wishes)),
        ..Side::of(&layout)
    };
    let serving = Serving::start(&name, place, side, (args, Purpose::Day), format);
    let mut shapes = ShapesFile::beside(path);
    shapes.look(&serving.shown, &serving.voice);
    layout.look(&serving.shown, &serving.voice);
    let mut player = Player {
        registry: Arc::new(registry),
        day: Arc::new(day),
        name,
        shown: Arc::clone(&serving.shown),
        voice: serving.voice.clone(),
        number: 0,
        struck: None,
        replaced: Arc::default(),
        threads: Vec::new(),
    };
    if let Err(failure) = player.play(wishes.now()) {
        return fail(&failure, format);
    }
    serving.go_on(args, format, || {
        shapes.look(&serving.shown, &serving.voice);
        layout.look(&serving.shown, &serving.voice);
        // The numbers were checked when they were taken down.
        player.play(wishes.now()).is_ok() && !have_panicked(&mut player.threads)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_struck_out_adds_up_and_has_only_stops_of_the_day() {
        let wishes = Wishes::new(7, &[4]);
        let take = |body: &str| wishes.take_down(body.as_bytes());
        let done = Written::Done(String::new());
        assert_eq!(take(r#"{"out": [6], "back": []}"#), done);
        assert_eq!(take(r#"{"out": [1, 6], "back": []}"#), done);
        assert_eq!(wishes.now(), [1, 4, 6]);
        assert_eq!(take(r#"{"out": [], "back": [4, 1, 2]}"#), done);
        assert_eq!(wishes.now(), [6]);
        for body in [
            "",
            "[6]",
            r#"{"out": [1]}"#,
            r#"{"out": [0], "back": []}"#,
            r#"{"out": [8], "back": []}"#,
            r#"{"out": [1.5], "back": []}"#,
            r#"{"out": ["1"], "back": []}"#,
        ] {
            assert!(matches!(take(body), Written::Malformed(_)), "{body}");
        }
        assert_eq!(wishes.now(), [6]);
    }
}

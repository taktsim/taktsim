//! The KPI fold (ADR-0025 §1): one pass over neutral facts about items and places,
//! in integer nanoseconds, so a hand-checked number is the exact number.
//!
//! The fold has no factory word and no engine in it. A bridge in a higher crate turns
//! records into [`Fact`]s, and the numbers a report gives are for that crate to name.
//! It learns its end last: a stored trace states its end in its last record, and a
//! live sink does not know it until the run stops.
//!
//! Levels are integrated as integer item-nanoseconds in a `u128`, which cannot
//! overflow, since a `u64` level times a `u64` span fits. Only reading a mean turns
//! them into `f64`, with IEEE operations alone (ADR-0014).

use std::collections::BTreeMap;

use taktsim_units::{SimDuration, SimTime};

use crate::StatsError;
use crate::series::{LevelSeries, SeriesBuilder};

/// One thing that happened, in plain ids. Records of a run become these in order.
///
/// ```
/// use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec};
/// use taktsim_units::SimTime;
///
/// let places = [PlaceSpec::new(0, Creation::HeldUntilFirstMove, 0)];
/// let mut fold = KpiFold::new(&places, SimTime::START);
/// fold.push(Fact::Created { time: "1s".parse()?, item: 7, by: 0 })?;
/// assert!(matches!(fold.push(Fact::Created { time: "2s".parse()?, item: 7, by: 0 }), Err(_)));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fact {
    /// `by` created `item`, at its place.
    Created {
        /// When.
        time: SimTime,
        /// The item.
        item: u64,
        /// The place that created it.
        by: u32,
    },
    /// `item` is at a place when the run starts: nobody made it in the run, and since when it
    /// is in the system is not known, so it has no lead time, nor has what is made of it.
    ///
    /// ```
    /// use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec};
    /// use taktsim_units::SimTime;
    ///
    /// let mut fold = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START);
    /// fold.push(Fact::AtStart { time: SimTime::START, item: 1, at: 0 })?;
    /// fold.push(Fact::Delivered { time: "4s".parse()?, item: 1, by: 0 })?;
    /// let report = fold.finish("8s".parse()?)?;
    /// assert_eq!(report.mean_wip(), Some(0.5));
    /// let place = report.place(0).ok_or("the place")?;
    /// assert_eq!((place.created(), place.delivered()), (0, 1));
    /// assert_eq!(place.lead_times().len(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    AtStart {
        /// The start of the run.
        time: SimTime,
        /// The item.
        item: u64,
        /// Where it is.
        at: u32,
    },
    /// `item` moved from one place to another.
    Moved {
        /// When.
        time: SimTime,
        /// The item.
        item: u64,
        /// Where it was.
        from: u32,
        /// Where it is now.
        to: u32,
    },
    /// `by` delivered `item`: it left the model as a good unit.
    Delivered {
        /// When.
        time: SimTime,
        /// The item.
        item: u64,
        /// The place that delivered it.
        by: u32,
    },
    /// `by` removed `item` from the model in another way, such as scrap.
    Removed {
        /// When.
        time: SimTime,
        /// The item.
        item: u64,
        /// The place that removed it.
        by: u32,
    },
    /// `resource` is in `state` from now on, with this many units in progress.
    State {
        /// When.
        time: SimTime,
        /// The resource.
        resource: u32,
        /// A position in what its type declares.
        state: u16,
        /// Units in progress.
        in_progress: u32,
    },
    /// `resource` decided `outcome` for `item`, which is there (ADR-0035 §8).
    Outcome {
        /// When.
        time: SimTime,
        /// The item.
        item: u64,
        /// The resource that decided it.
        resource: u32,
        /// A position in what its type declares.
        outcome: u16,
    },
    /// `by` consumed `item` into another item, such as an assembly's: it leaves the
    /// model, and no inspection found it bad (ADR-0039 §4).
    Consumed {
        /// When.
        time: SimTime,
        /// The item.
        item: u64,
        /// The place that consumed it.
        by: u32,
    },
    /// `resource` ended a cycle of `item`, which is there (ADR-0039 §8).
    Finished {
        /// When.
        time: SimTime,
        /// The item.
        item: u64,
        /// The resource.
        resource: u32,
    },
    /// `resource` begins a change of what it is set up for in `dimension`, from class
    /// `from` to class `to` (ADR-0039 §7).
    Change {
        /// When.
        time: SimTime,
        /// The resource.
        resource: u32,
        /// The dimension.
        dimension: u16,
        /// The class it was set up for.
        from: u16,
        /// The class it is set up for next.
        to: u16,
    },
    /// `item` is of `class` in `dimension`. The last one stated counts.
    Class {
        /// The item.
        item: u64,
        /// The dimension, such as a variant or a material.
        dimension: u16,
        /// The class.
        class: u16,
    },
    /// `item`, just created, takes over from `main`, which is still alive: its release
    /// time and its classes, but for `dimension`, in which it is of `class` (ADR-0054
    /// §7).
    Assembled {
        /// When.
        time: SimTime,
        /// The new item.
        item: u64,
        /// The item it takes over from.
        main: u64,
        /// The dimension in which it differs, such as a material.
        dimension: u16,
        /// Its class there.
        class: u16,
    },
    /// `resource` begins, or ceases, to be held up by its member `by`, such as a line by
    /// a station (ADR-0057 §6).
    HeldUp {
        /// When.
        time: SimTime,
        /// The resource.
        resource: u32,
        /// The member, a place too.
        by: u32,
        /// Whether it begins (`true`) or ceases.
        begins: bool,
    },
    /// A stop of `resource` itself, of its kind `stop`, takes this step (ADR-0067 §6). One
    /// is under way at a time.
    Stop {
        /// When.
        time: SimTime,
        /// The resource.
        resource: u32,
        /// The kind, by its position at the resource.
        stop: u16,
        /// What it does.
        step: StopStep,
    },
    /// One person of `resource`, a group of people, is in `state` from now on (ADR-0068
    /// §7).
    Person {
        /// When.
        time: SimTime,
        /// The group.
        resource: u32,
        /// Which one, from 0.
        person: u16,
        /// A position in what the group's type declares.
        state: u16,
    },
}

/// What a stop does (ADR-0067 §6): it holds its resource up from `Begins` or `GoesOn` to the
/// next `Pauses` or `Ends`.
///
/// ```
/// use taktsim_stats::StopStep;
///
/// assert_ne!(StopStep::Pauses, StopStep::Ends);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopStep {
    /// It begins.
    Begins,
    /// It costs no planned time from here on, though it is not over.
    Pauses,
    /// It costs planned time again.
    GoesOn,
    /// It is over.
    Ends,
}

impl Fact {
    /// When it happened; `None` for a class, which has no time of its own.
    const fn time(&self) -> Option<SimTime> {
        match *self {
            Self::Created { time, .. }
            | Self::AtStart { time, .. }
            | Self::Moved { time, .. }
            | Self::Delivered { time, .. }
            | Self::Removed { time, .. }
            | Self::State { time, .. }
            | Self::Outcome { time, .. }
            | Self::Consumed { time, .. }
            | Self::Finished { time, .. }
            | Self::Assembled { time, .. }
            | Self::Change { time, .. }
            | Self::HeldUp { time, .. }
            | Self::Stop { time, .. }
            | Self::Person { time, .. } => Some(time),
            Self::Class { .. } => None,
        }
    }
}

/// When an item a place creates counts as work in progress (ADR-0025 §1).
///
/// ```
/// use taktsim_stats::Creation;
///
/// assert_ne!(Creation::Never, Creation::InSystem);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Creation {
    /// The place never creates an item; creating one breaks conservation.
    Never,
    /// The item waits at its creator and is released at its first move.
    HeldUntilFirstMove,
    /// The item is released as it is created.
    InSystem,
}

/// Which of a place's states count for OEE and setup share, by position (ADR-0039
/// §8): the one in which it works, the one in which it changes over, and the one in
/// which it is planned off.
///
/// ```
/// use taktsim_stats::StateRoles;
///
/// assert_eq!(StateRoles::NONE.productive, None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateRoles {
    /// The productive state.
    pub productive: Option<u16>,
    /// The state of a changeover.
    pub changeover: Option<u16>,
    /// The state of planned time off.
    pub off: Option<u16>,
}

impl StateRoles {
    /// No roles: a place that does no work.
    ///
    /// ```
    /// assert_eq!(taktsim_stats::StateRoles::NONE.off, None);
    /// ```
    pub const NONE: Self = Self {
        productive: None,
        changeover: None,
        off: None,
    };
}

/// A place's ideal time per cycle, in integer nanoseconds, by an item's class in one
/// dimension (ADR-0039 §3).
///
/// ```
/// use taktsim_stats::Ideal;
///
/// let ideal = Ideal { dimension: 0, default: 45, by_class: vec![(1, 60)] };
/// assert_eq!(ideal.of(Some(1)), 60);
/// assert_eq!(ideal.of(Some(2)), 45);
/// assert_eq!(ideal.of(None), 45);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ideal {
    /// The dimension whose class decides the time.
    pub dimension: u16,
    /// For a class not listed, or an item of no class.
    pub default: u64,
    /// By class.
    pub by_class: Vec<(u16, u64)>,
}

impl Ideal {
    /// The ideal time of an item of `class`.
    ///
    /// ```
    /// let ideal = taktsim_stats::Ideal { dimension: 0, default: 7, by_class: vec![] };
    /// assert_eq!(ideal.of(Some(3)), 7);
    /// ```
    #[must_use]
    pub fn of(&self, class: Option<u16>) -> u64 {
        class
            .and_then(|class| self.by_class.iter().find(|(c, _)| *c == class))
            .map_or(self.default, |(_, nanos)| *nanos)
    }
}

/// What the fold knows about one place.
///
/// ```
/// use taktsim_stats::{Creation, PlaceSpec};
///
/// let machine = PlaceSpec::new(6, Creation::Never, 0);
/// assert_eq!(machine.states, 6);
/// assert!(!machine.decides && !machine.judged_later && machine.ideal.is_none());
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceSpec {
    /// How many states it declares. With none it writes no [`Fact::State`].
    pub states: u16,
    /// How many people it has, for a group of people: each of them is in one of its states
    /// ([`Fact::Person`]), and it has none itself.
    pub people: Option<u16>,
    /// What creating an item here means.
    pub creation: Creation,
    /// How many outcomes it declares. With none it writes no [`Fact::Outcome`].
    pub outcomes: u16,
    /// Which states count for OEE and setup share.
    pub roles: StateRoles,
    /// Its ideal time per cycle; `None` for a place that ends no cycle.
    pub ideal: Option<Ideal>,
    /// Whether it decides outcomes: its outcome on an item is the verdict on the
    /// cycles the item had since its last one, the first outcome it declares passing
    /// them, any other failing them (ADR-0039 §4). Its own cycles await no verdict.
    pub decides: bool,
    /// Whether a place that decides outcomes may still judge its cycles, so they await
    /// a verdict; else each is good when it ends (ADR-0039 §4).
    pub judged_later: bool,
    /// Whether it makes and consumes items as its cycle ends, as a station that takes a
    /// unit apart does, and not as it begins, as one that puts units together does.
    pub makes_at_end: bool,
}

impl PlaceSpec {
    /// A place with these states, creation and outcomes, no roles, no ideal time, that
    /// decides nothing, whose cycles nothing judges later, and that makes items, if any, as
    /// its cycle begins.
    ///
    /// ```
    /// use taktsim_stats::{Creation, PlaceSpec, StateRoles};
    ///
    /// assert_eq!(PlaceSpec::new(0, Creation::InSystem, 0).roles, StateRoles::NONE);
    /// ```
    #[must_use]
    pub const fn new(states: u16, creation: Creation, outcomes: u16) -> Self {
        Self {
            states,
            people: None,
            creation,
            outcomes,
            roles: StateRoles::NONE,
            ideal: None,
            decides: false,
            judged_later: false,
            makes_at_end: false,
        }
    }
}

/// What the fold counts of the cycles a place ended in a window and their verdicts
/// (ADR-0039 §4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Verdicts {
    judged: u64,
    good: u64,
    censored_cycles: u64,
    censored_units: u64,
}

/// A piecewise-constant whole number and its exact integral.
#[derive(Debug, Clone, Copy)]
struct Level {
    value: u64,
    since: SimTime,
    integral: u128,
}

impl Level {
    const fn new(start: SimTime) -> Self {
        Self {
            value: 0,
            since: start,
            integral: 0,
        }
    }

    /// The integral up to `to`, not counting any time before the window's `since`.
    fn advance(&mut self, to: SimTime) {
        if to > self.since {
            let span = to.as_nanos() - self.since.as_nanos();
            self.integral += u128::from(self.value) * u128::from(span);
            self.since = to;
        }
    }

    fn set(&mut self, to: SimTime, value: u64) {
        self.advance(to);
        self.value = value;
    }

    fn up(&mut self, to: SimTime) {
        let value = self.value + 1;
        self.set(to, value);
    }

    /// One down; the fold's item table proves the level is above zero.
    fn down(&mut self, to: SimTime) {
        let value = self.value.saturating_sub(1);
        self.set(to, value);
    }
}

/// What the fold keeps per place.
#[derive(Debug, Clone)]
struct PlaceFold {
    spec: PlaceSpec,
    level: Level,
    held: Level,
    in_progress: Level,
    /// The current state, and the time from which it is counted.
    state: Option<(u16, SimTime)>,
    state_nanos: Vec<u64>,
    /// When the state known at the start of the window first applied; of a group, those of
    /// all its people.
    first_state: Option<SimTime>,
    /// The state of each of its people, once stated.
    people: Vec<Option<u16>>,
    /// How many of them are in each state.
    people_in: Vec<Level>,
    delivered: u64,
    removed: u64,
    created: u64,
    by_class: BTreeMap<(u16, u16), u64>,
    lead_times: Vec<u64>,
    /// Outcomes decided in the window, by position.
    outcomes: Vec<u64>,
    /// Cycles ended in the window, and the sum of their ideal times.
    cycles: u64,
    ideal_nanos: u128,
    /// The verdicts on the cycles ended in the window.
    verdicts: Verdicts,
    /// Changes begun in the window, by dimension, from and to.
    changes: BTreeMap<(u16, u16, u16), u64>,
    /// Items here, by class of the dimension of [`KpiFold::by_class`].
    level_by_class: BTreeMap<u16, Level>,
    /// Items consumed since the fold began, before its window too, by class of that
    /// dimension.
    consumed: BTreeMap<u16, u64>,
    /// Items made here from others in that time, by class.
    made: BTreeMap<u16, u64>,
    /// 1 while some member holds it up, and per member that ever did.
    held_up: Level,
    held_up_by: BTreeMap<u32, Level>,
    /// Its own stops, by kind.
    stops: BTreeMap<u16, StopFold>,
    /// The one under way, with what it has cost so far, before the window too.
    stopping: Option<Stopping>,
    /// Whether what it finishes at a window's bound counts in the window before it
    /// ([`KpiFold::with_ends_of`]).
    by_calendar: bool,
}

impl PlaceFold {
    fn new(spec: &PlaceSpec, start: SimTime) -> Self {
        Self {
            spec: spec.clone(),
            level: Level::new(start),
            held: Level::new(start),
            in_progress: Level::new(start),
            state: None,
            state_nanos: vec![0; usize::from(spec.states)],
            first_state: None,
            people: vec![None; usize::from(spec.people.unwrap_or(0))],
            people_in: match spec.people {
                Some(_) => vec![Level::new(start); usize::from(spec.states)],
                None => Vec::new(),
            },
            delivered: 0,
            removed: 0,
            created: 0,
            by_class: BTreeMap::new(),
            lead_times: Vec::new(),
            outcomes: vec![0; usize::from(spec.outcomes)],
            cycles: 0,
            ideal_nanos: 0,
            verdicts: Verdicts::default(),
            changes: BTreeMap::new(),
            level_by_class: BTreeMap::new(),
            consumed: BTreeMap::new(),
            made: BTreeMap::new(),
            held_up: Level::new(start),
            held_up_by: BTreeMap::new(),
            stops: BTreeMap::new(),
            stopping: None,
            by_calendar: false,
        }
    }

    /// Every level up to `end`.
    fn advance(&mut self, end: SimTime) {
        let levels = [
            &mut self.level,
            &mut self.held,
            &mut self.in_progress,
            &mut self.held_up,
        ];
        for level in levels
            .into_iter()
            .chain(self.level_by_class.values_mut())
            .chain(self.held_up_by.values_mut())
            .chain(&mut self.people_in)
            .chain(self.stops.values_mut().map(|stop| &mut stop.time))
        {
            level.advance(end);
        }
    }
}

/// What the fold keeps per kind of stop of a place.
#[derive(Debug, Clone)]
struct StopFold {
    /// Begun in the window.
    begun: u64,
    /// How long each one took that ended in the window.
    lasted: Vec<u64>,
    /// 1 while one costs planned time.
    time: Level,
}

/// The stop under way at a place.
#[derive(Debug, Clone, Copy)]
struct Stopping {
    /// The nanoseconds of planned time it has cost up to `since`.
    so_far: u64,
    /// Since when it costs more, if it does now.
    since: Option<SimTime>,
}

impl Stopping {
    /// With what it has cost up to `time`.
    fn up_to(self, time: SimTime) -> Self {
        let more = self
            .since
            .map_or(0, |since| time.as_nanos().saturating_sub(since.as_nanos()));
        Self {
            so_far: self.so_far + more,
            since: self.since.map(|_| time),
        }
    }
}

/// What the fold keeps per item alive.
#[derive(Debug, Clone)]
struct ItemFold {
    at: u32,
    released: Option<SimTime>,
    /// Whether it, or what it was made of, was there when the run started: then `released` is
    /// not when it entered the system.
    since_before: bool,
    /// By dimension, one entry per dimension.
    classes: Vec<(u16, u16)>,
    /// The cycles awaiting a verdict: where, and when each ended (ADR-0039 §4).
    pending: Vec<(u32, SimTime)>,
}

impl ItemFold {
    fn class_in(&self, dimension: Option<u16>) -> Option<u16> {
        self.classes
            .iter()
            .find(|(of, _)| Some(*of) == dimension)
            .map(|(_, class)| *class)
    }
}

/// What a report says of one kind of stop.
fn stop_kpis((kind, fold): (u16, StopFold)) -> (u16, StopKpis) {
    let kpis = StopKpis {
        begun: fold.begun,
        lasted: LeadTimes::new(fold.lasted),
        nanos: fold.time.integral,
    };
    (kind, kpis)
}

/// The integral of each level, by class or member.
fn integrals<K: Ord>(levels: BTreeMap<K, Level>) -> BTreeMap<K, u128> {
    levels
        .into_iter()
        .map(|(class, level)| (class, level.integral))
        .collect()
}

/// One item more or one fewer.
#[derive(Debug, Clone, Copy)]
enum Step {
    Up,
    Down,
}

/// Moves the level of `class` in `levels`, whose window starts at `start`.
fn step(
    levels: &mut BTreeMap<u16, Level>,
    class: u16,
    (start, time): (SimTime, SimTime),
    by: Step,
) {
    let level = levels.entry(class).or_insert_with(|| Level::new(start));
    match by {
        Step::Up => level.up(time),
        Step::Down => level.down(time),
    }
}

/// The KPI fold: push facts in order, and say where the window ended last.
///
/// `start` is the start of the window. Items and states before it are known, and no
/// time before it is counted, so a warm-up is a later `start` over the same facts.
///
/// ```
/// use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec};
/// use taktsim_units::SimTime;
///
/// // A source that holds a part, and a sink.
/// let places = [
///     PlaceSpec::new(0, Creation::HeldUntilFirstMove, 0),
///     PlaceSpec::new(0, Creation::Never, 0),
/// ];
/// let mut fold = KpiFold::new(&places, SimTime::START);
/// fold.push(Fact::Created { time: "0s".parse()?, item: 1, by: 0 })?;
/// fold.push(Fact::Moved { time: "2s".parse()?, item: 1, from: 0, to: 1 })?;
/// fold.push(Fact::Delivered { time: "5s".parse()?, item: 1, by: 1 })?;
/// let report = fold.finish("10s".parse()?)?;
///
/// // 2 s held, then 3 s in the system, over 10 s.
/// assert_eq!(report.place(0).and_then(|p| p.mean_held(&report)), Some(0.2));
/// assert_eq!(report.mean_wip(), Some(0.3));
/// assert_eq!(report.place(1).map(|p| p.delivered()), Some(1));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct KpiFold {
    start: SimTime,
    now: SimTime,
    places: Vec<PlaceFold>,
    wip: Level,
    /// The dimension whose classes also have levels of their own, if one was asked for.
    leveled: Option<u16>,
    /// Items released, by class of that dimension.
    wip_by_class: BTreeMap<u16, Level>,
    items: BTreeMap<u64, ItemFold>,
    peak_alive: u64,
    /// System WIP over intervals from time zero, if asked for.
    wip_series: Option<SeriesBuilder>,
    /// The windows also reported, sorted and apart (ADR-0037 §8).
    windows: Vec<(SimTime, SimTime)>,
    /// The first window not yet opened.
    next_window: usize,
    /// The window being folded, and its end.
    open: Option<(Box<KpiFold>, SimTime)>,
    /// The last window that ended, until time has passed the start of the next: it takes in
    /// only what the places of [`KpiFold::with_ends_of`] finish at its end and at that
    /// start.
    closing: Option<(Box<KpiFold>, SimTime)>,
    /// The reports of the windows closed, in order.
    window_reports: Vec<KpiReport>,
    /// Per window and place, the verdicts on the cycles ended in it, which may come
    /// after it closed (ADR-0039 §8).
    window_verdicts: Vec<Vec<Verdicts>>,
    /// Whether it is the fold of one window of another: what a place of
    /// [`KpiFold::with_ends_of`] finishes at its start is the window's before.
    is_window: bool,
}

impl KpiFold {
    /// A fold over these places, with its window starting at `start`.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// let report = KpiFold::new(&[], SimTime::START).finish("1s".parse()?)?;
    /// assert_eq!(report.mean_wip(), Some(0.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn new(places: &[PlaceSpec], start: SimTime) -> Self {
        Self {
            start,
            now: SimTime::START,
            places: places
                .iter()
                .map(|spec| PlaceFold::new(spec, start))
                .collect(),
            wip: Level::new(start),
            leveled: None,
            wip_by_class: BTreeMap::new(),
            items: BTreeMap::new(),
            peak_alive: 0,
            wip_series: None,
            windows: Vec::new(),
            next_window: 0,
            open: None,
            closing: None,
            window_reports: Vec::new(),
            window_verdicts: Vec::new(),
            is_window: false,
        }
    }

    /// The same fold, which also keeps the items in the system and at each place, and
    /// what each place consumed and made of others, per class of `dimension`. Call it before the first
    /// fact.
    ///
    /// ```
    /// use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec};
    /// use taktsim_units::SimTime;
    ///
    /// let places = [PlaceSpec::new(0, Creation::InSystem, 0)];
    /// let mut fold = KpiFold::new(&places, SimTime::START).by_class(0);
    /// fold.push(Fact::Created { time: "1s".parse()?, item: 1, by: 0 })?;
    /// fold.push(Fact::Class { item: 1, dimension: 0, class: 7 })?;
    /// let report = fold.finish("4s".parse()?)?;
    /// assert_eq!(report.mean_wip_of(7), Some(0.75));
    /// assert_eq!(report.mean_wip_of(8), Some(0.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn by_class(mut self, dimension: u16) -> Self {
        self.leveled = Some(dimension);
        self
    }

    /// The same fold, which also reports each of `windows`, `[from, to)`, in the same
    /// pass: the shifts of a calendar (ADR-0037 §8). The windows are sorted, apart, each
    /// with time in it, and none starts before the fold's own window. A fact at a
    /// window's end belongs to the next one, so windows that touch share nothing; for the
    /// stations of a calendar, see [`with_ends_of`](Self::with_ends_of). The
    /// last report of a window cut by the end is over `[from, end]`. Each report reads
    /// as a run's: the items and states known at its start, and only the time in it;
    /// its peak of items alive is the peak inside it. Call it before the first fact.
    ///
    /// # Errors
    ///
    /// [`StatsError::EmptyWindow`] for a window that does not end after it starts, and
    /// [`StatsError::TimesOutOfOrder`] for one that starts before the window before it
    /// ends, or the first before the fold's start.
    ///
    /// ```
    /// use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec};
    /// use taktsim_units::SimTime;
    ///
    /// let t = |s: &str| s.parse::<SimTime>();
    /// let places = [
    ///     PlaceSpec::new(0, Creation::InSystem, 0),
    ///     PlaceSpec::new(0, Creation::Never, 0),
    /// ];
    /// // Two shifts of 8 h; a part made at 1 h is delivered at 9 h, in the second.
    /// let mut fold = KpiFold::new(&places, SimTime::START)
    ///     .with_windows(&[(t("0h")?, t("8h")?), (t("8h")?, t("16h")?)])?;
    /// fold.push(Fact::Created { time: t("1h")?, item: 1, by: 0 })?;
    /// fold.push(Fact::Moved { time: t("9h")?, item: 1, from: 0, to: 1 })?;
    /// fold.push(Fact::Delivered { time: t("9h")?, item: 1, by: 1 })?;
    /// let report = fold.finish(t("24h")?)?;
    ///
    /// let [first, second] = report.windows() else { panic!() };
    /// assert_eq!((first.start(), first.end()), (t("0h")?, t("8h")?));
    /// assert_eq!(first.mean_wip(), Some(7.0 / 8.0));
    /// assert_eq!(second.place(1).map(|p| p.delivered()), Some(1));
    /// assert_eq!(second.mean_wip(), Some(1.0 / 8.0));
    /// assert!(KpiFold::new(&places, SimTime::START).with_windows(&[(t("8h")?, t("8h")?)]).is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn with_windows(mut self, windows: &[(SimTime, SimTime)]) -> Result<Self, StatsError> {
        let mut previous = self.start;
        for (index, &(from, to)) in windows.iter().enumerate() {
            if to <= from {
                return Err(StatsError::EmptyWindow {
                    start: from,
                    end: to,
                });
            }
            if from < previous {
                return Err(StatsError::TimesOutOfOrder {
                    what: "KPI windows",
                    index,
                    previous,
                    found: from,
                });
            }
            previous = to;
        }
        self.windows = windows.to_vec();
        self.window_verdicts = vec![vec![Verdicts::default(); self.places.len()]; windows.len()];
        Ok(self)
    }

    /// The same fold, in which what these places finish at a bound of a window counts in the
    /// window before that bound: the stations that follow the calendar, whose work ended
    /// there was done in that shift (ADR-0037 §8). So each of their windows is
    /// `(from, to]`, and the one before a gap also has what is finished as the next one
    /// starts: a cycle with no time left, which had to wait for the station. What is
    /// finished as the first window starts counts in none.
    ///
    /// Finished are cycles, outcomes, and items that leave the model; items made or consumed
    /// only at a place with [`makes_at_end`](PlaceSpec::makes_at_end). All else begins
    /// something, and counts in the window that starts. Call it before the first fact; a
    /// place the fold does not have is passed over.
    ///
    /// ```
    /// use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec};
    /// use taktsim_units::SimTime;
    ///
    /// let t = |s: &str| s.parse::<SimTime>();
    /// let places = [PlaceSpec::new(0, Creation::InSystem, 0)];
    /// let scrapped = |ends_of: &[u32]| {
    ///     let mut fold = KpiFold::new(&places, SimTime::START)
    ///         .with_windows(&[(t("0h")?, t("8h")?), (t("8h")?, t("16h")?)])?
    ///         .with_ends_of(ends_of);
    ///     fold.push(Fact::Created { time: t("1h")?, item: 1, by: 0 })?;
    ///     fold.push(Fact::Removed { time: t("8h")?, item: 1, by: 0 })?;
    ///     let report = fold.finish(t("24h")?)?;
    ///     let removed = report.windows().iter().filter_map(|w| Some(w.place(0)?.removed()));
    ///     Ok::<_, Box<dyn std::error::Error>>(removed.collect::<Vec<u64>>())
    /// };
    /// assert_eq!(scrapped(&[0])?, [1, 0]);
    /// assert_eq!(scrapped(&[])?, [0, 1]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn with_ends_of(mut self, places: &[u32]) -> Self {
        for place in places {
            if let Some(place) = self.places.get_mut(*place as usize) {
                place.by_calendar = true;
            }
        }
        self
    }

    /// A fold of the window from `from`, knowing what this one knows now: no time
    /// before `from` is counted, and nothing that happened before it.
    fn window_from(&self, from: SimTime) -> Self {
        let rebase = |level: &Level| Level {
            value: level.value,
            since: from,
            integral: 0,
        };
        let places = self
            .places
            .iter()
            .map(|place| PlaceFold {
                level: rebase(&place.level),
                held: rebase(&place.held),
                in_progress: rebase(&place.in_progress),
                state: place.state.map(|(state, _)| (state, from)),
                first_state: place.first_state.map(|_| from),
                people: place.people.clone(),
                people_in: place.people_in.iter().map(rebase).collect(),
                level_by_class: place
                    .level_by_class
                    .iter()
                    .map(|(class, level)| (*class, rebase(level)))
                    .collect(),
                held_up: rebase(&place.held_up),
                held_up_by: place
                    .held_up_by
                    .iter()
                    .map(|(by, level)| (*by, rebase(level)))
                    .collect(),
                stops: place
                    .stops
                    .iter()
                    .map(|(kind, stop)| {
                        let fresh = StopFold {
                            begun: 0,
                            lasted: Vec::new(),
                            time: rebase(&stop.time),
                        };
                        (*kind, fresh)
                    })
                    .collect(),
                stopping: place.stopping,
                by_calendar: place.by_calendar,
                ..PlaceFold::new(&place.spec, from)
            })
            .collect();
        Self {
            start: from,
            now: self.now,
            places,
            wip: rebase(&self.wip),
            leveled: self.leveled,
            wip_by_class: self
                .wip_by_class
                .iter()
                .map(|(class, level)| (*class, rebase(level)))
                .collect(),
            items: self.items.clone(),
            peak_alive: u64::try_from(self.items.len()).unwrap_or(u64::MAX),
            wip_series: None,
            windows: Vec::new(),
            next_window: 0,
            open: None,
            closing: None,
            window_reports: Vec::new(),
            window_verdicts: Vec::new(),
            is_window: true,
        }
    }

    /// Time has come to `time`: the windows that end by it end, and those that start by it
    /// open, before any fact at `time` is added. The last one that ended is `closing` until
    /// time has passed the start of the next.
    fn roll_windows(&mut self, time: SimTime) -> Result<(), StatsError> {
        loop {
            if let Some((window, to)) = &self.open {
                let to = *to;
                if time > window.start {
                    self.close_window()?;
                }
                if time < to {
                    return Ok(());
                }
                self.closing = self.open.take();
            } else if let Some(&(from, to)) = self.windows.get(self.next_window) {
                if time < from {
                    return Ok(());
                }
                self.next_window += 1;
                self.open = Some((Box::new(self.window_from(from)), to));
            } else {
                return Ok(());
            }
        }
    }

    /// The window that is closing ends: its report is made.
    fn close_window(&mut self) -> Result<(), StatsError> {
        if let Some((fold, end)) = self.closing.take() {
            self.window_reports.push(fold.finish(end)?);
        }
        Ok(())
    }

    /// Counts with `add` what a place does at a time: in the fold's own window, unless it
    /// belongs to the one before, and in the one that is closing, if it belongs there. An
    /// open window has the fact.
    fn count(&mut self, what: (SimTime, u32, Act), add: impl Fn(&mut PlaceFold)) {
        let (time, place, _) = what;
        if time >= self.start && !self.is_before(what) {
            self.places.get_mut(place as usize).map(&add);
        }
        if let Some((window, _)) = self.ending(what) {
            window.places.get_mut(place as usize).map(&add);
        }
    }

    /// Counts an item of `class`, made or consumed at a place and time, in the map that `of`
    /// picks: as [`count`](Self::count), but over the whole fold also before its window.
    fn count_class(
        &mut self,
        (time, place): (SimTime, u32),
        class: u16,
        of: impl Fn(&mut PlaceFold) -> &mut BTreeMap<u16, u64>,
    ) {
        let what = (time, place, Act::Makes);
        let add = |place: &mut PlaceFold| *of(place).entry(class).or_insert(0) += 1;
        if !self.is_before(what) {
            self.places.get_mut(place as usize).map(add);
        }
        if let Some((window, _)) = self.ending(what) {
            window.places.get_mut(place as usize).map(add);
        }
    }

    /// Whether what a place does at a bound of a window belongs to the window before it.
    fn is_finished_work(&self, place: u32, act: Act) -> bool {
        self.places.get(place as usize).is_some_and(|place| {
            place.by_calendar
                && match act {
                    Act::Finishes => true,
                    Act::Makes => place.spec.makes_at_end,
                }
        })
    }

    /// Whether this fold is a window, and what a place does at its start belongs to the one
    /// before it.
    fn is_before(&self, (time, place, act): (SimTime, u32, Act)) -> bool {
        self.is_window && time == self.start && self.is_finished_work(place, act)
    }

    /// The window that is closing, and its end, if what a place does counts there: at its
    /// end, or as the next window starts. It has no time after its end.
    fn ending(&mut self, (time, place, act): (SimTime, u32, Act)) -> Option<(&mut Self, SimTime)> {
        if !self.is_finished_work(place, act) {
            return None;
        }
        let next = self.open.as_ref().map(|(window, _)| window.start);
        let (window, to) = self.closing.as_mut()?;
        (time == *to || next == Some(time)).then_some((window, *to))
    }

    /// The same fold, which also averages system WIP over each `interval` from time
    /// zero, whatever its window's start: the series MSER-5 reads (ADR-0026 §3). Call it
    /// before the first fact.
    ///
    /// # Errors
    ///
    /// [`StatsError::Zero`] for an interval of zero.
    ///
    /// ```
    /// use taktsim_stats::{KpiFold, StatsError};
    /// use taktsim_units::{SimDuration, SimTime};
    ///
    /// let report = KpiFold::new(&[], SimTime::START).sample_wip("1min".parse()?)?.finish("1h".parse()?)?;
    /// assert_eq!(report.wip_series().map(|s| s.len()), Some(60));
    /// assert!(matches!(KpiFold::new(&[], SimTime::START).sample_wip(SimDuration::ZERO), Err(StatsError::Zero { .. })));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn sample_wip(mut self, interval: SimDuration) -> Result<Self, StatsError> {
        self.wip_series = Some(SeriesBuilder::new(interval)?);
        Ok(self)
    }

    /// The system level changed at `time`: the series hears of it.
    fn wip_changed(&mut self, time: SimTime) {
        if let Some(series) = &mut self.wip_series {
            series.set(time, self.wip.value);
        }
    }

    /// Adds the next fact.
    ///
    /// # Errors
    ///
    /// A [`StatsError`] if the fact breaks conservation or the order of time:
    /// [`CreatedAtNoCreator`](StatsError::CreatedAtNoCreator),
    /// [`ItemAlreadyAlive`](StatsError::ItemAlreadyAlive),
    /// [`ItemNotAlive`](StatsError::ItemNotAlive),
    /// [`ItemElsewhere`](StatsError::ItemElsewhere),
    /// [`UnknownPlace`](StatsError::UnknownPlace),
    /// [`UnknownState`](StatsError::UnknownState),
    /// [`UnknownOutcome`](StatsError::UnknownOutcome) or
    /// [`TimesOutOfOrder`](StatsError::TimesOutOfOrder). The fold cannot be used after
    /// one, since it no longer describes a run.
    ///
    /// ```
    /// use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec, StatsError};
    /// use taktsim_units::SimTime;
    ///
    /// let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// let mut fold = KpiFold::new(&places, SimTime::START);
    /// let refused = fold.push(Fact::Created { time: SimTime::START, item: 1, by: 0 });
    /// assert!(matches!(refused, Err(StatsError::CreatedAtNoCreator { item: 1, by: 0, .. })));
    /// ```
    pub fn push(&mut self, fact: Fact) -> Result<(), StatsError> {
        if let Some(time) = fact.time() {
            self.roll_windows(time)?;
        }
        if let Some((window, _)) = &mut self.open {
            window.push(fact)?;
        }
        match fact {
            Fact::Created { time, item, by } => self.created(time, item, by),
            Fact::AtStart { time, item, at } => self.at_start(time, item, at),
            Fact::Moved {
                time,
                item,
                from,
                to,
            } => self.moved(time, item, from, to),
            Fact::Delivered { time, item, by } => self.disposed(time, item, by, Gone::Delivered),
            Fact::Removed { time, item, by } => self.disposed(time, item, by, Gone::Removed),
            Fact::Consumed { time, item, by } => self.disposed(time, item, by, Gone::Consumed),
            Fact::Finished {
                time,
                item,
                resource,
            } => self.finished(time, item, resource),
            Fact::Change {
                time,
                resource,
                dimension,
                from,
                to,
            } => self.change(time, resource, (dimension, from, to)),
            Fact::State {
                time,
                resource,
                state,
                in_progress,
            } => self.state(time, resource, state, in_progress),
            Fact::Outcome {
                time,
                item,
                resource,
                outcome,
            } => self.outcome(time, item, resource, outcome),
            Fact::Class {
                item,
                dimension,
                class,
            } => self.class(item, dimension, class),
            Fact::Assembled {
                time,
                item,
                main,
                dimension,
                class,
            } => self.assembled(time, (item, main), (dimension, class)),
            Fact::HeldUp {
                time,
                resource,
                by,
                begins,
            } => self.held_up(time, resource, by, begins),
            Fact::Stop {
                time,
                resource,
                stop,
                step,
            } => self.stop(time, resource, stop, step),
            Fact::Person {
                time,
                resource,
                person,
                state,
            } => self.person(time, resource, (person, state)),
        }
    }

    /// The window has ended at `end`: the report over `[start, end]`.
    ///
    /// # Errors
    ///
    /// [`StatsError::EmptyWindow`] if `end` is before the start,
    /// [`StatsError::TimesOutOfOrder`] if it is before the last fact, and
    /// [`StatsError::NoValueAtStart`] if the window has time in it and a place that
    /// declares states stated none by its start.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// // A window with no time in it has no time-weighted value.
    /// let report = KpiFold::new(&[], SimTime::START).finish(SimTime::START)?;
    /// assert_eq!(report.mean_wip(), None);
    /// # Ok::<(), taktsim_stats::StatsError>(())
    /// ```
    pub fn finish(mut self, end: SimTime) -> Result<KpiReport, StatsError> {
        if end < self.start {
            return Err(StatsError::EmptyWindow {
                start: self.start,
                end,
            });
        }
        if end < self.now {
            return Err(StatsError::TimesOutOfOrder {
                what: "the end of the KPI window",
                index: 0,
                previous: self.now,
                found: end,
            });
        }
        // The windows that met the run, each cut at its end.
        self.close_window()?;
        if let Some((window, to)) = self.open.take() {
            self.closing = Some((window, to.min(end)));
            self.close_window()?;
        }
        while let Some(&(from, to)) = self.windows.get(self.next_window) {
            self.next_window += 1;
            let from = from.min(end);
            self.closing = Some((Box::new(self.window_from(from)), to.min(end)));
            self.close_window()?;
        }
        self.censor();
        self.settle_windows();
        let has_time = end > self.start;
        for place in &mut self.places {
            if has_time && place.spec.states > 0 {
                match place.first_state {
                    Some(first) if first <= self.start => {}
                    first => {
                        return Err(StatsError::NoValueAtStart {
                            start: self.start,
                            first,
                        });
                    }
                }
            }
            place.advance(end);
            if let Some((state, since)) = place.state {
                add_state_nanos(&mut place.state_nanos, state, since, end);
            }
        }
        self.wip.advance(end);
        for level in self.wip_by_class.values_mut() {
            level.advance(end);
        }
        let wip_series = self.wip_series.map(|series| series.finish(end));
        let start = self.start;
        let span = end.as_nanos() - start.as_nanos();
        let items_alive = u64::try_from(self.items.len()).unwrap_or(u64::MAX);
        Ok(KpiReport {
            start,
            end,
            span,
            wip_integral: self.wip.integral,
            wip_end: self.wip.value,
            wip_by_class: integrals(self.wip_by_class),
            items_alive,
            peak_alive: self.peak_alive,
            wip_series,
            windows: self.window_reports,
            places: self
                .places
                .into_iter()
                .map(|place| PlaceKpis {
                    level_integral: place.level.integral,
                    level_end: place.level.value,
                    held_integral: place.held.integral,
                    held_end: place.held.value,
                    in_progress_integral: place.in_progress.integral,
                    state_nanos: place.state_nanos,
                    people: place.spec.people,
                    people_nanos: place.people_in.iter().map(|level| level.integral).collect(),
                    delivered: place.delivered,
                    removed: place.removed,
                    created: place.created,
                    by_class: place.by_class,
                    lead_times: LeadTimes::new(place.lead_times),
                    outcomes: place.outcomes,
                    roles: place.spec.roles,
                    cycles: place.cycles,
                    ideal_nanos: place.ideal_nanos,
                    verdicts: place.verdicts,
                    changes: place.changes,
                    level_by_class: integrals(place.level_by_class),
                    consumed: place.consumed,
                    made: place.made,
                    held_up: place.held_up.integral,
                    held_up_by: integrals(place.held_up_by),
                    stops: place.stops.into_iter().map(stop_kpis).collect(),
                })
                .collect(),
        })
    }

    /// Time must not go back.
    fn clock(&mut self, time: SimTime) -> Result<(), StatsError> {
        if time < self.now {
            return Err(StatsError::TimesOutOfOrder {
                what: "KPI facts",
                index: 0,
                previous: self.now,
                found: time,
            });
        }
        self.now = time;
        Ok(())
    }

    fn place_mut(&mut self, place: u32) -> Result<&mut PlaceFold, StatsError> {
        let found = self.places.len();
        self.places
            .get_mut(place as usize)
            .ok_or(StatsError::UnknownPlace {
                place,
                places: found,
            })
    }

    fn created(&mut self, time: SimTime, item: u64, by: u32) -> Result<(), StatsError> {
        self.clock(time)?;
        let place = self.place_mut(by)?;
        let released = match place.spec.creation {
            Creation::Never => {
                return Err(StatsError::CreatedAtNoCreator { item, by, time });
            }
            Creation::HeldUntilFirstMove => {
                place.held.up(time);
                None
            }
            Creation::InSystem => Some(time),
        };
        place.level.up(time);
        if released.is_some() {
            self.wip.up(time);
            self.wip_changed(time);
        }
        let new = ItemFold {
            at: by,
            released,
            since_before: false,
            classes: Vec::new(),
            pending: Vec::new(),
        };
        if let Some((window, to)) = self.ending((time, by, Act::Makes)) {
            if released.is_some() {
                window.wip.up(to);
            }
            window.items.insert(item, new.clone());
        }
        self.count((time, by, Act::Makes), |place| place.created += 1);
        if self.items.insert(item, new).is_some() {
            return Err(StatsError::ItemAlreadyAlive { item, by, time });
        }
        let alive = u64::try_from(self.items.len()).unwrap_or(u64::MAX);
        self.peak_alive = self.peak_alive.max(alive);
        Ok(())
    }

    /// As [`Self::created`], but by nobody.
    fn at_start(&mut self, time: SimTime, item: u64, at: u32) -> Result<(), StatsError> {
        self.clock(time)?;
        self.place_mut(at)?.level.up(time);
        self.wip.up(time);
        self.wip_changed(time);
        let new = ItemFold {
            at,
            released: Some(time),
            since_before: true,
            classes: Vec::new(),
            pending: Vec::new(),
        };
        if self.items.insert(item, new).is_some() {
            return Err(StatsError::ItemAlreadyAlive { item, by: at, time });
        }
        let alive = u64::try_from(self.items.len()).unwrap_or(u64::MAX);
        self.peak_alive = self.peak_alive.max(alive);
        Ok(())
    }

    fn moved(&mut self, time: SimTime, item: u64, from: u32, to: u32) -> Result<(), StatsError> {
        self.clock(time)?;
        let Some(state) = self.items.get_mut(&item) else {
            return Err(StatsError::ItemNotAlive {
                item,
                at: from,
                time,
            });
        };
        if state.at != from {
            return Err(StatsError::ItemElsewhere {
                item,
                stated: from,
                found: state.at,
                time,
            });
        }
        state.at = to;
        let first_move = state.released.is_none();
        if first_move {
            state.released = Some(time);
        }
        let class = state.class_in(self.leveled);
        let place = self.place_mut(from)?;
        place.level.down(time);
        if first_move {
            place.held.down(time);
        }
        self.place_mut(to)?.level.up(time);
        if let Some(class) = class {
            let at = (self.start, time);
            step(
                &mut self.place_mut(from)?.level_by_class,
                class,
                at,
                Step::Down,
            );
            step(&mut self.place_mut(to)?.level_by_class, class, at, Step::Up);
            if first_move {
                step(&mut self.wip_by_class, class, at, Step::Up);
            }
        }
        if first_move {
            self.wip.up(time);
            self.wip_changed(time);
        }
        Ok(())
    }

    fn disposed(&mut self, time: SimTime, item: u64, by: u32, how: Gone) -> Result<(), StatsError> {
        let delivered = how == Gone::Delivered;
        self.clock(time)?;
        let Some(state) = self.items.remove(&item) else {
            return Err(StatsError::ItemNotAlive { item, at: by, time });
        };
        if state.at != by {
            return Err(StatsError::ItemElsewhere {
                item,
                stated: by,
                found: state.at,
                time,
            });
        }
        let class = state.class_in(self.leveled);
        let at = (self.start, time);
        let place = self.place_mut(by)?;
        place.level.down(time);
        if let Some(class) = class {
            step(&mut place.level_by_class, class, at, Step::Down);
        }
        if state.released.is_none() {
            place.held.down(time);
        }
        if how == Gone::Consumed
            && let Some(class) = class
        {
            self.count_class((time, by), class, |place| &mut place.consumed);
        }
        let done = match how {
            Gone::Consumed => (time, by, Act::Makes),
            Gone::Delivered | Gone::Removed => (time, by, Act::Finishes),
        };
        self.count(done, |place| {
            if !delivered {
                place.removed += 1;
                return;
            }
            place.delivered += 1;
            for entry in &state.classes {
                *place.by_class.entry(*entry).or_insert(0) += 1;
            }
            if let Some(released) = state.released.filter(|_| !state.since_before) {
                place
                    .lead_times
                    .push(time.as_nanos().saturating_sub(released.as_nanos()));
            }
        });
        // An item that came at this very instant may be unknown to the window that ends.
        if let Some((window, to)) = self.ending(done)
            && let Some(known) = window.items.remove(&item)
            && known.released.is_some()
        {
            window.wip.down(to);
        }
        if state.released.is_some() {
            if let Some(class) = class {
                step(&mut self.wip_by_class, class, at, Step::Down);
            }
            self.wip.down(time);
            self.wip_changed(time);
        }
        // Leaving without another inspection: no inspection found it bad, unless it
        // was scrapped without one (ADR-0039 §4).
        let good = match how {
            Gone::Delivered | Gone::Consumed => true,
            Gone::Removed => false,
        };
        for (resource, ended) in state.pending {
            self.credit(resource, ended, good);
        }
        Ok(())
    }

    /// `resource` ended a cycle of `item`: its ideal time counts, and the cycle awaits
    /// its verdict, or is good at once where nothing can judge it (ADR-0039 §3, §4).
    fn finished(&mut self, time: SimTime, item: u64, resource: u32) -> Result<(), StatsError> {
        self.clock(time)?;
        let Some(state) = self.items.get(&item) else {
            return Err(StatsError::ItemNotAlive {
                item,
                at: resource,
                time,
            });
        };
        if state.at != resource {
            return Err(StatsError::ItemElsewhere {
                item,
                stated: resource,
                found: state.at,
                time,
            });
        }
        let classes = state.classes.clone();
        self.count((time, resource, Act::Finishes), |place| {
            place.cycles += 1;
            if let Some(ideal) = &place.spec.ideal {
                let class = classes
                    .iter()
                    .find(|(dimension, _)| *dimension == ideal.dimension)
                    .map(|(_, class)| *class);
                place.ideal_nanos += u128::from(ideal.of(class));
            }
        });
        let place = self.place_mut(resource)?;
        let (decides, judged_later) = (place.spec.decides, place.spec.judged_later);
        if decides {
            return Ok(());
        }
        if judged_later {
            if let Some(state) = self.items.get_mut(&item) {
                state.pending.push((resource, time));
            }
        } else {
            self.credit(resource, time, true);
        }
        Ok(())
    }

    /// `resource` begins a change of class.
    fn change(
        &mut self,
        time: SimTime,
        resource: u32,
        change: (u16, u16, u16),
    ) -> Result<(), StatsError> {
        self.clock(time)?;
        let in_window = time >= self.start;
        let place = self.place_mut(resource)?;
        if in_window {
            *place.changes.entry(change).or_insert(0) += 1;
        }
        Ok(())
    }

    /// Its member `by` begins or ceases to hold `resource` up.
    fn held_up(
        &mut self,
        time: SimTime,
        resource: u32,
        by: u32,
        begins: bool,
    ) -> Result<(), StatsError> {
        self.clock(time)?;
        let start = self.start;
        self.place_mut(by)?;
        let place = self.place_mut(resource)?;
        place
            .held_up_by
            .entry(by)
            .or_insert_with(|| Level::new(start))
            .set(time, u64::from(begins));
        let any = place.held_up_by.values().any(|level| level.value > 0);
        place.held_up.set(time, u64::from(any));
        Ok(())
    }

    /// A stop of `resource` of the kind `kind` takes `step`. Its end counts as finished work
    /// does, in the shift it ended with.
    fn stop(
        &mut self,
        time: SimTime,
        resource: u32,
        kind: u16,
        step: StopStep,
    ) -> Result<(), StatsError> {
        self.clock(time)?;
        let start = self.start;
        let place = self.place_mut(resource)?;
        let fold = place.stops.entry(kind).or_insert_with(|| StopFold {
            begun: 0,
            lasted: Vec::new(),
            time: Level::new(start),
        });
        let under_way = place.stopping.map(|stop| stop.up_to(time));
        let holds = match step {
            StopStep::Begins => {
                fold.begun += u64::from(time >= start);
                place.stopping = Some(Stopping {
                    so_far: 0,
                    since: Some(time),
                });
                true
            }
            StopStep::GoesOn => {
                place.stopping = under_way.map(|stop| Stopping {
                    since: Some(time),
                    ..stop
                });
                true
            }
            StopStep::Pauses => {
                place.stopping = under_way.map(|stop| Stopping {
                    since: None,
                    ..stop
                });
                false
            }
            StopStep::Ends => {
                place.stopping = None;
                false
            }
        };
        fold.time.set(time, u64::from(holds));
        if let (StopStep::Ends, Some(ended)) = (step, under_way) {
            self.count((time, resource, Act::Finishes), |place| {
                if let Some(stop) = place.stops.get_mut(&kind) {
                    stop.lasted.push(ended.so_far);
                }
            });
        }
        Ok(())
    }

    /// A verdict on a cycle `resource` ended at `ended`: it counts in the window and in
    /// the shift window it ended in, whenever the verdict comes.
    fn credit(&mut self, resource: u32, ended: SimTime, good: bool) {
        let add = |verdicts: &mut Verdicts| {
            verdicts.judged += 1;
            if good {
                verdicts.good += 1;
            }
        };
        if ended >= self.start
            && let Some(place) = self.places.get_mut(resource as usize)
        {
            add(&mut place.verdicts);
        }
        if let Some(window) = self.window_of(ended, resource)
            && let Some(verdicts) = self
                .window_verdicts
                .get_mut(window)
                .and_then(|places| places.get_mut(resource as usize))
        {
            add(verdicts);
        }
    }

    /// The position of the window in which a cycle that `place` ended at `time` counts, if
    /// one does.
    fn window_of(&self, time: SimTime, place: u32) -> Option<usize> {
        window_at(
            &self.windows,
            time,
            self.is_finished_work(place, Act::Finishes),
        )
    }

    /// At the end: each cycle still awaiting a verdict is censored, in the window and
    /// in its shift window, with the units that carry such cycles (ADR-0039 §4).
    fn censor(&mut self) {
        let mut units: BTreeMap<(Option<usize>, u32), u64> = BTreeMap::new();
        let mut cycles: Vec<(u32, SimTime)> = Vec::new();
        for state in self.items.values() {
            let mut seen: Vec<(Option<usize>, u32)> = Vec::new();
            for &(resource, ended) in &state.pending {
                cycles.push((resource, ended));
                if ended >= self.start {
                    seen.push((None, resource));
                }
                if let Some(window) = self.window_of(ended, resource) {
                    seen.push((Some(window), resource));
                }
            }
            seen.sort_unstable();
            seen.dedup();
            for key in seen {
                *units.entry(key).or_insert(0) += 1;
            }
        }
        for (resource, ended) in cycles {
            if ended >= self.start
                && let Some(place) = self.places.get_mut(resource as usize)
            {
                place.verdicts.censored_cycles += 1;
            }
            if let Some(window) = self.window_of(ended, resource)
                && let Some(verdicts) = self
                    .window_verdicts
                    .get_mut(window)
                    .and_then(|places| places.get_mut(resource as usize))
            {
                verdicts.censored_cycles += 1;
            }
        }
        for ((window, resource), count) in units {
            let verdicts = match window {
                None => self
                    .places
                    .get_mut(resource as usize)
                    .map(|place| &mut place.verdicts),
                Some(window) => self
                    .window_verdicts
                    .get_mut(window)
                    .and_then(|places| places.get_mut(resource as usize)),
            };
            if let Some(verdicts) = verdicts {
                verdicts.censored_units += count;
            }
        }
    }

    /// Each window's report takes the verdicts on its cycles, which came in until the
    /// end.
    fn settle_windows(&mut self) {
        for (report, verdicts) in self.window_reports.iter_mut().zip(&self.window_verdicts) {
            for (place, verdicts) in report.places.iter_mut().zip(verdicts) {
                place.verdicts = *verdicts;
            }
        }
    }

    fn state(
        &mut self,
        time: SimTime,
        resource: u32,
        state: u16,
        in_progress: u32,
    ) -> Result<(), StatsError> {
        self.clock(time)?;
        let start = self.start;
        let place = self.place_mut(resource)?;
        if state >= place.spec.states {
            return Err(StatsError::UnknownState {
                place: resource,
                state,
                states: place.spec.states,
            });
        }
        if let Some((previous, since)) = place.state {
            add_state_nanos(&mut place.state_nanos, previous, since, time);
        }
        let since = time.max(start);
        place.state = Some((state, since));
        place.first_state.get_or_insert(since);
        place.in_progress.set(time, u64::from(in_progress));
        Ok(())
    }

    /// One of a group's people changes state.
    fn person(
        &mut self,
        time: SimTime,
        resource: u32,
        (person, state): (u16, u16),
    ) -> Result<(), StatsError> {
        self.clock(time)?;
        let start = self.start;
        let place = self.place_mut(resource)?;
        if state >= place.spec.states {
            return Err(StatsError::UnknownState {
                place: resource,
                state,
                states: place.spec.states,
            });
        }
        let Some(known) = place.people.get_mut(usize::from(person)) else {
            return Err(StatsError::UnknownPerson {
                place: resource,
                person,
                people: place.spec.people.unwrap_or(0),
            });
        };
        let before = known.replace(state);
        if let Some(level) = before.and_then(|state| place.people_in.get_mut(usize::from(state))) {
            level.down(time);
        }
        if let Some(level) = place.people_in.get_mut(usize::from(state)) {
            level.up(time);
        }
        // Asked only until all are stated: there can be thousands.
        if place.first_state.is_none() && place.people.iter().all(Option::is_some) {
            place.first_state = Some(time.max(start));
        }
        Ok(())
    }

    fn outcome(
        &mut self,
        time: SimTime,
        item: u64,
        resource: u32,
        outcome: u16,
    ) -> Result<(), StatsError> {
        self.clock(time)?;
        match self.items.get(&item) {
            Some(state) if state.at == resource => {}
            Some(state) => {
                return Err(StatsError::ItemElsewhere {
                    item,
                    stated: resource,
                    found: state.at,
                    time,
                });
            }
            None => {
                return Err(StatsError::ItemNotAlive {
                    item,
                    at: resource,
                    time,
                });
            }
        }
        let declared = self.place_mut(resource)?.spec.outcomes;
        if outcome >= declared {
            return Err(StatsError::UnknownOutcome {
                place: resource,
                outcome,
                outcomes: declared,
            });
        }
        self.count((time, resource, Act::Finishes), |place| {
            if let Some(count) = place.outcomes.get_mut(usize::from(outcome)) {
                *count += 1;
            }
        });
        // The verdict on the cycles the item had since its last outcome (ADR-0039 §4).
        let good = outcome == 0;
        let pending = self
            .items
            .get_mut(&item)
            .map(|state| std::mem::take(&mut state.pending))
            .unwrap_or_default();
        for (resource, ended) in pending {
            self.credit(resource, ended, good);
        }
        Ok(())
    }

    fn class(&mut self, item: u64, dimension: u16, class: u16) -> Result<(), StatsError> {
        let Some(state) = self.items.get_mut(&item) else {
            return Err(StatsError::ItemNotAlive {
                item,
                at: u32::MAX,
                time: self.now,
            });
        };
        let before = state.class_in(Some(dimension));
        match state.classes.iter_mut().find(|(d, _)| *d == dimension) {
            Some(entry) => entry.1 = class,
            None => state.classes.push((dimension, class)),
        }
        if self.leveled != Some(dimension) || before == Some(class) {
            return Ok(());
        }
        // Its levels follow it to its new class.
        let (at, released) = (state.at, state.released.is_some());
        let when = (self.start, self.now);
        for (of, by) in [(before, Step::Down), (Some(class), Step::Up)] {
            let Some(of) = of else {
                continue;
            };
            step(&mut self.place_mut(at)?.level_by_class, of, when, by);
            if released {
                step(&mut self.wip_by_class, of, when, by);
            }
        }
        Ok(())
    }

    /// `item` takes over from `main`: it entered the system when `main` did.
    fn assembled(
        &mut self,
        time: SimTime,
        (item, main): (u64, u64),
        (dimension, class): (u16, u16),
    ) -> Result<(), StatsError> {
        self.clock(time)?;
        let gone = |item: u64| StatsError::ItemNotAlive {
            item,
            at: u32::MAX,
            time,
        };
        let from = self.items.get(&main).ok_or_else(|| gone(main))?;
        let (released, classes) = (from.released, from.classes.clone());
        let since_before = from.since_before;
        let new = self.items.get_mut(&item).ok_or_else(|| gone(item))?;
        // It counts as in the system from its creation; only its lead time is longer.
        if new.released.is_some() && released.is_some() {
            new.released = released;
            new.since_before = since_before;
        }
        let at = new.at;
        if self.leveled == Some(dimension) {
            self.count_class((time, at), class, |place| &mut place.made);
        }
        for (of, value) in classes {
            if of != dimension {
                self.class(item, of, value)?;
            }
        }
        self.class(item, dimension, class)
    }
}

/// What a place does at a time, for the window it counts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    /// Ends a cycle, decides, or lets an item leave the model.
    Finishes,
    /// Makes or consumes an item.
    Makes,
}

/// The position in `windows`, sorted and apart, of the one that counts what happens at
/// `time`, if one does: the one `[from, to)` that holds it. For what a station that follows
/// the calendar has `finished`, the one it worked in: `(from, to]`, or the one before `time`
/// if the next starts then (ADR-0037 §8).
///
/// ```
/// use taktsim_stats::window_at;
/// use taktsim_units::SimTime;
///
/// let t = |s: &str| s.parse::<SimTime>();
/// // Two shifts that touch, and one after a gap.
/// let shifts = [(t("0h")?, t("8h")?), (t("8h")?, t("16h")?), (t("24h")?, t("32h")?)];
/// let at = |time: &str| Ok::<_, Box<dyn std::error::Error>>((
///     window_at(&shifts, t(time)?, false),
///     window_at(&shifts, t(time)?, true),
/// ));
/// assert_eq!(at("8h")?, (Some(1), Some(0)));
/// assert_eq!(at("16h")?, (None, Some(1)));
/// assert_eq!(at("20h")?, (None, None));
/// assert_eq!(at("24h")?, (Some(2), Some(1)));
/// assert_eq!(at("0h")?, (Some(0), None));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn window_at(windows: &[(SimTime, SimTime)], time: SimTime, finished: bool) -> Option<usize> {
    let begun = windows.partition_point(|(from, _)| *from < time || (*from == time && !finished));
    let index = begun.checked_sub(1)?;
    let (_, to) = windows.get(index)?;
    let next = windows.get(begun).map(|(from, _)| *from);
    let holds = time < *to || (finished && (time == *to || next == Some(time)));
    holds.then_some(index)
}

/// How an item left the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gone {
    Delivered,
    Removed,
    Consumed,
}

/// Adds the span from `since` to `to` to a state, if it is later.
fn add_state_nanos(nanos: &mut [u64], state: u16, since: SimTime, to: SimTime) {
    if to > since
        && let Some(total) = nanos.get_mut(usize::from(state))
    {
        *total += to.as_nanos() - since.as_nanos();
    }
}

/// The number as `f64`. Rounds above 2^53: a mean loses no more than an `f64` mean
/// would, and IEEE rounding gives the same bits on every target.
#[allow(clippy::cast_precision_loss)] // The rounding is the documented conversion.
pub(crate) const fn to_f64(n: u128) -> f64 {
    n as f64
}

/// `numerator ÷ denominator` as one IEEE division of the two integers; `None` for a
/// denominator of zero.
pub(crate) fn ratio(numerator: u128, denominator: u128) -> Option<f64> {
    (denominator > 0).then(|| to_f64(numerator) / to_f64(denominator))
}

/// What the fold found over its window.
///
/// ```
/// use taktsim_stats::KpiFold;
/// use taktsim_units::SimTime;
///
/// let report = KpiFold::new(&[], SimTime::START).finish("1h".parse()?)?;
/// assert_eq!(report.end(), "1h".parse::<SimTime>()?);
/// assert_eq!(report.items_alive(), 0);
/// assert_eq!(report.place(0), None);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KpiReport {
    start: SimTime,
    end: SimTime,
    span: u64,
    wip_integral: u128,
    wip_end: u64,
    /// By class of the dimension of [`KpiFold::by_class`].
    wip_by_class: BTreeMap<u16, u128>,
    items_alive: u64,
    peak_alive: u64,
    wip_series: Option<LevelSeries>,
    windows: Vec<KpiReport>,
    places: Vec<PlaceKpis>,
}

impl KpiReport {
    /// The start of the window.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// assert_eq!(KpiFold::new(&[], SimTime::START).finish("1s".parse()?)?.start(), SimTime::START);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn start(&self) -> SimTime {
        self.start
    }

    /// The end of the window.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// assert_eq!(KpiFold::new(&[], SimTime::START).finish("1s".parse()?)?.end().to_string(), "1s");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn end(&self) -> SimTime {
        self.end
    }

    /// The report of each window that [`KpiFold::with_windows`] was given, in order;
    /// empty without.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// let fold = KpiFold::new(&[], SimTime::START).with_windows(&[("1h".parse()?, "3h".parse()?)])?;
    /// let report = fold.finish("2h".parse()?)?;
    /// // The window cut by the end of the run.
    /// assert_eq!(report.windows()[0].end().to_string(), "2h");
    /// assert!(KpiFold::new(&[], SimTime::START).finish("1s".parse()?)?.windows().is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn windows(&self) -> &[KpiReport] {
        &self.windows
    }

    /// The window's length.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// assert_eq!(KpiFold::new(&[], SimTime::START).finish("1s".parse()?)?.span().to_string(), "1s");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn span(&self) -> SimDuration {
        SimDuration::from_nanos(self.span)
    }

    /// The share of `integral` per unit of window: `None` for a window with no time
    /// in it.
    fn mean(&self, integral: u128) -> Option<f64> {
        (self.span > 0).then(|| to_f64(integral) / to_f64(u128::from(self.span)))
    }

    /// The time-weighted mean of items released and not yet disposed of. `None` for a
    /// window with no time in it.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// assert_eq!(KpiFold::new(&[], SimTime::START).finish("1s".parse()?)?.mean_wip(), Some(0.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn mean_wip(&self) -> Option<f64> {
        self.mean(self.wip_integral)
    }

    /// [`mean_wip`](Self::mean_wip) of the items of `class`, in the dimension given to
    /// [`KpiFold::by_class`]; 0 for a class not seen. `None` for a window with no time in
    /// it.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// let report = KpiFold::new(&[], SimTime::START).by_class(0).finish("1s".parse()?)?;
    /// assert_eq!(report.mean_wip_of(3), Some(0.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn mean_wip_of(&self, class: u16) -> Option<f64> {
        self.mean(self.wip_by_class.get(&class).copied().unwrap_or(0))
    }

    /// The time-weighted mean of items created and not yet released, over all places.
    /// `None` for a window with no time in it.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// assert_eq!(KpiFold::new(&[], SimTime::START).finish("1s".parse()?)?.mean_held(), Some(0.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn mean_held(&self) -> Option<f64> {
        self.mean(self.places.iter().map(|place| place.held_integral).sum())
    }

    /// The exact integral of system WIP, in item-nanoseconds.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// assert_eq!(KpiFold::new(&[], SimTime::START).finish("1s".parse()?)?.wip_integral(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn wip_integral(&self) -> u128 {
        self.wip_integral
    }

    /// Items released and not yet disposed of at the end: the units a lead time has
    /// not seen.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// assert_eq!(KpiFold::new(&[], SimTime::START).finish("1s".parse()?)?.wip_end(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn wip_end(&self) -> u64 {
        self.wip_end
    }

    /// Items alive at the end, held ones included.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// assert_eq!(KpiFold::new(&[], SimTime::START).finish("1s".parse()?)?.items_alive(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn items_alive(&self) -> u64 {
        self.items_alive
    }

    /// The most items alive at once.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// assert_eq!(KpiFold::new(&[], SimTime::START).finish("1s".parse()?)?.peak_alive(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn peak_alive(&self) -> u64 {
        self.peak_alive
    }

    /// System WIP averaged over each interval from time zero, if the fold was asked
    /// for it with [`KpiFold::sample_wip`].
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// assert!(KpiFold::new(&[], SimTime::START).finish("1s".parse()?)?.wip_series().is_none());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn wip_series(&self) -> Option<&LevelSeries> {
        self.wip_series.as_ref()
    }

    /// What the fold found for the place at `index`.
    ///
    /// ```
    /// use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// use taktsim_units::SimTime;
    ///
    /// let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// let report = KpiFold::new(&places, SimTime::START).finish("1s".parse()?)?;
    /// assert!(report.place(0).is_some());
    /// assert!(report.place(1).is_none());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn place(&self, index: usize) -> Option<&PlaceKpis> {
        self.places.get(index)
    }

    /// Every place, in the order given.
    ///
    /// ```
    /// use taktsim_stats::KpiFold;
    /// use taktsim_units::SimTime;
    ///
    /// assert!(KpiFold::new(&[], SimTime::START).finish("1s".parse()?)?.places().is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn places(&self) -> &[PlaceKpis] {
        &self.places
    }
}

/// What the fold found for one place.
///
/// ```
/// use taktsim_stats::{Creation, KpiFold, PlaceSpec};
/// use taktsim_units::SimTime;
///
/// let places = [PlaceSpec::new(2, Creation::Never, 0)];
/// let mut fold = KpiFold::new(&places, SimTime::START);
/// fold.push(taktsim_stats::Fact::State { time: SimTime::START, resource: 0, state: 1, in_progress: 2 })?;
/// let report = fold.finish("10s".parse()?)?;
/// let place = report.place(0).ok_or("the place")?;
/// assert_eq!(place.state_nanos(), [0, 10_000_000_000]);
/// assert_eq!(place.mean_in_progress(&report), Some(2.0));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceKpis {
    level_integral: u128,
    level_end: u64,
    held_integral: u128,
    held_end: u64,
    in_progress_integral: u128,
    state_nanos: Vec<u64>,
    /// How many people a group has.
    people: Option<u16>,
    /// The time of all of them in each state, added up.
    people_nanos: Vec<u128>,
    delivered: u64,
    removed: u64,
    created: u64,
    by_class: BTreeMap<(u16, u16), u64>,
    lead_times: LeadTimes,
    outcomes: Vec<u64>,
    roles: StateRoles,
    cycles: u64,
    ideal_nanos: u128,
    verdicts: Verdicts,
    changes: BTreeMap<(u16, u16, u16), u64>,
    level_by_class: BTreeMap<u16, u128>,
    consumed: BTreeMap<u16, u64>,
    made: BTreeMap<u16, u64>,
    held_up: u128,
    held_up_by: BTreeMap<u32, u128>,
    stops: BTreeMap<u16, StopKpis>,
}

/// What the stops of one kind came to at a place (ADR-0067 §6).
///
/// ```
/// use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec, StopStep};
/// use taktsim_units::SimTime;
///
/// // A stop of kind 0 from 2 s to 9 s, of which 3 s to 5 s are outside working time.
/// let mut fold = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START);
/// for (time, step) in [
///     ("2s", StopStep::Begins),
///     ("3s", StopStep::Pauses),
///     ("5s", StopStep::GoesOn),
///     ("9s", StopStep::Ends),
/// ] {
///     fold.push(Fact::Stop { time: time.parse()?, resource: 0, stop: 0, step })?;
/// }
/// let report = fold.finish("10s".parse()?)?;
/// let place = report.place(0).ok_or("the place")?;
/// let stop = place.stops().get(&0).ok_or("the kind")?;
/// assert_eq!(stop.begun(), 1);
/// assert_eq!(stop.lasted().mean_secs(), Some(5.0));
/// assert_eq!(place.stop_share(&report, Some(0)), Some(0.5));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopKpis {
    begun: u64,
    lasted: LeadTimes,
    nanos: u128,
}

impl StopKpis {
    /// How many began in the window.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec, StopStep};
    /// # use taktsim_units::SimTime;
    /// # let mut fold = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START);
    /// fold.push(Fact::Stop { time: "1s".parse()?, resource: 0, stop: 4, step: StopStep::Begins })?;
    /// let report = fold.finish("3s".parse()?)?;
    /// let stops = report.place(0).and_then(|p| p.stops().get(&4));
    /// assert_eq!(stops.map(|s| s.begun()), Some(1));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn begun(&self) -> u64 {
        self.begun
    }

    /// The planned time each one took that ended in the window, also what it took before the
    /// window. One still under way at the end is not among them.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec, StopStep};
    /// # use taktsim_units::SimTime;
    /// # let mut fold = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START);
    /// fold.push(Fact::Stop { time: "1s".parse()?, resource: 0, stop: 4, step: StopStep::Begins })?;
    /// let report = fold.finish("3s".parse()?)?;
    /// let stops = report.place(0).and_then(|p| p.stops().get(&4));
    /// assert_eq!(stops.map(|s| s.lasted().is_empty()), Some(true));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn lasted(&self) -> &LeadTimes {
        &self.lasted
    }
}

impl PlaceKpis {
    /// [`mean_level`](Self::mean_level) of the items of `class`, in the dimension given
    /// to [`KpiFold::by_class`]; 0 for a class not seen. `None` for a window with no time.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let report = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START).by_class(0).finish("1s".parse()?)?;
    /// assert_eq!(report.place(0).and_then(|p| p.mean_level_of(&report, 3)), Some(0.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn mean_level_of(&self, report: &KpiReport, class: u16) -> Option<f64> {
        report.mean(self.level_by_class.get(&class).copied().unwrap_or(0))
    }

    /// What it consumed, by class of the dimension given to [`KpiFold::by_class`]: since
    /// the fold began, a warm-up included, as the counts of a whole run are.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let report = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START).by_class(0).finish("1s".parse()?)?;
    /// assert!(report.place(0).is_some_and(|p| p.consumed_by_class().is_empty()));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn consumed_by_class(&self) -> &BTreeMap<u16, u64> {
        &self.consumed
    }

    /// What it made of other items, by class of that dimension, counted as
    /// [`consumed_by_class`](Self::consumed_by_class) is.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let report = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START).by_class(0).finish("1s".parse()?)?;
    /// assert!(report.place(0).is_some_and(|p| p.made_by_class().is_empty()));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn made_by_class(&self) -> &BTreeMap<u16, u64> {
        &self.made
    }

    /// The share of its planned time in which its member `by` held it up, or any of them
    /// for `None`; `None` for a window without planned time. Where two members hold it up
    /// at once the time counts for both, so theirs can sum to more than the whole
    /// (ADR-0057 §6).
    ///
    /// ```
    /// use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec};
    /// use taktsim_units::SimTime;
    ///
    /// // Place 0 has the members 1 and 2: held up for 4 s and for 2 of those.
    /// let mut fold = KpiFold::new(&vec![PlaceSpec::new(0, Creation::Never, 0); 3], SimTime::START);
    /// for (time, by, begins) in [("1s", 1, true), ("2s", 2, true), ("4s", 2, false), ("5s", 1, false)] {
    ///     fold.push(Fact::HeldUp { time: time.parse()?, resource: 0, by, begins })?;
    /// }
    /// let report = fold.finish("10s".parse()?)?;
    /// let place = report.place(0).ok_or("the place")?;
    /// assert_eq!(place.held_up_share(&report, None), Some(0.4));
    /// assert_eq!(place.held_up_share(&report, Some(1)), Some(0.4));
    /// assert_eq!(place.held_up_share(&report, Some(2)), Some(0.2));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn held_up_share(&self, report: &KpiReport, by: Option<u32>) -> Option<f64> {
        let nanos = match by {
            Some(by) => self.held_up_by.get(&by).copied().unwrap_or(0),
            None => self.held_up,
        };
        let planned = self.planned_nanos(report);
        ratio(nanos, u128::from(planned))
    }

    /// Its own stops, by kind; empty if it had none by the end of the window.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let report = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START).finish("1s".parse()?)?;
    /// assert!(report.place(0).is_some_and(|p| p.stops().is_empty()));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn stops(&self) -> &BTreeMap<u16, StopKpis> {
        &self.stops
    }

    /// The share of its planned time that its stops of `kind` cost it, or all of them for
    /// `None`; `None` for a window without planned time. One stop is under way at a time, so
    /// the kinds add up to the whole (ADR-0067 §6).
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let report = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START).finish("1s".parse()?)?;
    /// assert_eq!(report.place(0).and_then(|p| p.stop_share(&report, None)), Some(0.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn stop_share(&self, report: &KpiReport, kind: Option<u16>) -> Option<f64> {
        let nanos = match kind {
            Some(kind) => self.stops.get(&kind).map_or(0, |stop| stop.nanos),
            None => self.stops.values().map(|stop| stop.nanos).sum(),
        };
        let planned = self.planned_nanos(report);
        ratio(nanos, u128::from(planned))
    }

    /// The nanoseconds of the window in the state at `position`; 0 for none.
    fn nanos_in(&self, position: Option<u16>) -> u64 {
        position
            .and_then(|state| self.state_nanos.get(usize::from(state)))
            .copied()
            .unwrap_or(0)
    }

    /// Planned time: the window less the time in the place's own state of planned time
    /// off (ADR-0039 §1).
    ///
    /// ```
    /// use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec, StateRoles};
    /// use taktsim_units::SimTime;
    ///
    /// let spec = PlaceSpec {
    ///     roles: StateRoles { productive: Some(0), changeover: None, off: Some(1) },
    ///     ..PlaceSpec::new(2, Creation::Never, 0)
    /// };
    /// let mut fold = KpiFold::new(&[spec], SimTime::START);
    /// fold.push(Fact::State { time: SimTime::START, resource: 0, state: 0, in_progress: 1 })?;
    /// fold.push(Fact::State { time: "6s".parse()?, resource: 0, state: 1, in_progress: 0 })?;
    /// let report = fold.finish("10s".parse()?)?;
    /// let place = report.place(0).ok_or("the place")?;
    /// assert_eq!(place.planned_nanos(&report), 6_000_000_000);
    /// assert_eq!(place.productive_nanos(), 6_000_000_000);
    /// assert_eq!(place.changeover_nanos(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn planned_nanos(&self, report: &KpiReport) -> u64 {
        report.span.saturating_sub(self.nanos_in(self.roles.off))
    }

    /// The nanoseconds of the window in its productive state.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let report = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START).finish("1s".parse()?)?;
    /// assert_eq!(report.place(0).map(|p| p.productive_nanos()), Some(0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn productive_nanos(&self) -> u64 {
        self.nanos_in(self.roles.productive)
    }

    /// The nanoseconds of the window in its state of a changeover.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let report = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START).finish("1s".parse()?)?;
    /// assert_eq!(report.place(0).map(|p| p.changeover_nanos()), Some(0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn changeover_nanos(&self) -> u64 {
        self.nanos_in(self.roles.changeover)
    }

    /// The cycles it ended in the window.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let report = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START).finish("1s".parse()?)?;
    /// assert_eq!(report.place(0).map(|p| p.cycles()), Some(0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn cycles(&self) -> u64 {
        self.cycles
    }

    /// The sum of the ideal times of the cycles it ended in the window, in nanoseconds:
    /// ISO 22400's planned run time per item times the quantity (ADR-0039 §3).
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let report = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START).finish("1s".parse()?)?;
    /// assert_eq!(report.place(0).map(|p| p.ideal_nanos()), Some(0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn ideal_nanos(&self) -> u128 {
        self.ideal_nanos
    }

    /// Of the cycles it ended in the window, how many were judged by the end, and how
    /// many of those were good (ADR-0039 §4).
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let report = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START).finish("1s".parse()?)?;
    /// assert_eq!(report.place(0).map(|p| p.judged()), Some((0, 0)));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn judged(&self) -> (u64, u64) {
        (self.verdicts.judged, self.verdicts.good)
    }

    /// Of the cycles it ended in the window, those awaiting a verdict at the end, and
    /// the units still inside that carry them (ADR-0039 §4).
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let report = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START).finish("1s".parse()?)?;
    /// assert_eq!(report.place(0).map(|p| p.censored()), Some((0, 0)));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn censored(&self) -> (u64, u64) {
        (self.verdicts.censored_cycles, self.verdicts.censored_units)
    }

    /// The changes it began in the window, by `(dimension, from, to)`.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let report = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], SimTime::START).finish("1s".parse()?)?;
    /// assert!(report.place(0).is_some_and(|p| p.changes().is_empty()));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn changes(&self) -> &BTreeMap<(u16, u16, u16), u64> {
        &self.changes
    }

    /// The outcomes it decided in the window, by position in what its type declares
    /// (ADR-0035 §8).
    ///
    /// ```
    /// use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec};
    /// use taktsim_units::SimTime;
    ///
    /// let places = [
    ///     PlaceSpec::new(0, Creation::InSystem, 0),
    ///     PlaceSpec::new(0, Creation::Never, 3),
    /// ];
    /// let mut fold = KpiFold::new(&places, SimTime::START);
    /// fold.push(Fact::Created { time: SimTime::START, item: 1, by: 0 })?;
    /// fold.push(Fact::Moved { time: "1s".parse()?, item: 1, from: 0, to: 1 })?;
    /// let mut refused = fold.clone();
    /// fold.push(Fact::Outcome { time: "2s".parse()?, item: 1, resource: 1, outcome: 1 })?;
    /// // A position past what the place declares.
    /// assert!(refused.push(Fact::Outcome { time: "2s".parse()?, item: 1, resource: 1, outcome: 3 }).is_err());
    /// let report = fold.finish("3s".parse()?)?;
    /// assert_eq!(report.place(1).map(|p| p.outcomes().to_vec()), Some(vec![0, 1, 0]));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn outcomes(&self) -> &[u64] {
        &self.outcomes
    }

    /// The time-weighted mean of the items here. `None` for a window with no time.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// # let report = KpiFold::new(&places, SimTime::START).finish("1s".parse()?)?;
    /// # let place = report.place(0).ok_or("the place")?;
    /// assert_eq!(place.mean_level(&report), Some(0.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn mean_level(&self, report: &KpiReport) -> Option<f64> {
        report.mean(self.level_integral)
    }

    /// The exact integral of the items here, in item-nanoseconds.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// # let report = KpiFold::new(&places, SimTime::START).finish("1s".parse()?)?;
    /// # let place = report.place(0).ok_or("the place")?;
    /// assert_eq!(place.level_integral(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn level_integral(&self) -> u128 {
        self.level_integral
    }

    /// The items here at the end.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// # let report = KpiFold::new(&places, SimTime::START).finish("1s".parse()?)?;
    /// # let place = report.place(0).ok_or("the place")?;
    /// assert_eq!(place.level_end(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn level_end(&self) -> u64 {
        self.level_end
    }

    /// The time-weighted mean of items created here and not yet released. `None` for
    /// a window with no time.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// # let report = KpiFold::new(&places, SimTime::START).finish("1s".parse()?)?;
    /// # let place = report.place(0).ok_or("the place")?;
    /// assert_eq!(place.mean_held(&report), Some(0.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn mean_held(&self, report: &KpiReport) -> Option<f64> {
        report.mean(self.held_integral)
    }

    /// The exact integral of items held here, in item-nanoseconds.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// # let report = KpiFold::new(&places, SimTime::START).finish("1s".parse()?)?;
    /// # let place = report.place(0).ok_or("the place")?;
    /// assert_eq!(place.held_integral(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn held_integral(&self) -> u128 {
        self.held_integral
    }

    /// The items held here at the end.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// # let report = KpiFold::new(&places, SimTime::START).finish("1s".parse()?)?;
    /// # let place = report.place(0).ok_or("the place")?;
    /// assert_eq!(place.held_end(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn held_end(&self) -> u64 {
        self.held_end
    }

    /// The time-weighted mean of units in progress. `None` for a window with no time.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// # let report = KpiFold::new(&places, SimTime::START).finish("1s".parse()?)?;
    /// # let place = report.place(0).ok_or("the place")?;
    /// assert_eq!(place.mean_in_progress(&report), Some(0.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn mean_in_progress(&self, report: &KpiReport) -> Option<f64> {
        report.mean(self.in_progress_integral)
    }

    /// The nanoseconds of the window in each state, by position. They sum to the
    /// window for a place that declares states, and are all zero for a group of people, who
    /// have a state each.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// # let report = KpiFold::new(&places, SimTime::START).finish("1s".parse()?)?;
    /// # let place = report.place(0).ok_or("the place")?;
    /// assert!(place.state_nanos().is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn state_nanos(&self) -> &[u64] {
        &self.state_nanos
    }

    /// The share of the window in state `state`; for a group of people, of the time of all
    /// of them (ADR-0068 §7). `None` for a window with no time, or a state that is not
    /// declared.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, Fact, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let places = [PlaceSpec::new(1, Creation::Never, 0)];
    /// # let mut fold = KpiFold::new(&places, SimTime::START);
    /// # fold.push(Fact::State { time: SimTime::START, resource: 0, state: 0, in_progress: 0 })?;
    /// # let report = fold.finish("1s".parse()?)?;
    /// # let place = report.place(0).ok_or("the place")?;
    /// assert_eq!(place.state_share(&report, 0), Some(1.0));
    /// assert_eq!(place.state_share(&report, 1), None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn state_share(&self, report: &KpiReport, state: u16) -> Option<f64> {
        if let Some(people) = self.people {
            let nanos = *self.people_nanos.get(usize::from(state))?;
            return Some(report.mean(nanos)? / f64::from(people));
        }
        let nanos = *self.state_nanos.get(usize::from(state))?;
        report.mean(u128::from(nanos))
    }

    /// Items it delivered in the window.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// # let report = KpiFold::new(&places, SimTime::START).finish("1s".parse()?)?;
    /// # let place = report.place(0).ok_or("the place")?;
    /// assert_eq!(place.delivered(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn delivered(&self) -> u64 {
        self.delivered
    }

    /// Items it removed in another way in the window.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// # let report = KpiFold::new(&places, SimTime::START).finish("1s".parse()?)?;
    /// # let place = report.place(0).ok_or("the place")?;
    /// assert_eq!(place.removed(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn removed(&self) -> u64 {
        self.removed
    }

    /// Items it created in the window.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// # let report = KpiFold::new(&places, SimTime::START).finish("1s".parse()?)?;
    /// # let place = report.place(0).ok_or("the place")?;
    /// assert_eq!(place.created(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn created(&self) -> u64 {
        self.created
    }

    /// Items it delivered in the window, by `(dimension, class)`.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// # let report = KpiFold::new(&places, SimTime::START).finish("1s".parse()?)?;
    /// # let place = report.place(0).ok_or("the place")?;
    /// assert!(place.delivered_by_class().is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn delivered_by_class(&self) -> &BTreeMap<(u16, u16), u64> {
        &self.by_class
    }

    /// The lead times of what it delivered in the window, release to delivery.
    ///
    /// ```
    /// # use taktsim_stats::{Creation, KpiFold, PlaceSpec};
    /// # use taktsim_units::SimTime;
    /// # let places = [PlaceSpec::new(0, Creation::Never, 0)];
    /// # let report = KpiFold::new(&places, SimTime::START).finish("1s".parse()?)?;
    /// # let place = report.place(0).ok_or("the place")?;
    /// assert!(place.lead_times().is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn lead_times(&self) -> &LeadTimes {
        &self.lead_times
    }
}

/// Lead times of delivered units, kept exactly as integer nanoseconds (ADR-0025 §3).
/// A quantile is a value that occurred: nearest rank, `sorted[⌈p·n⌉ − 1]`, in integer
/// arithmetic.
///
/// ```
/// use taktsim_stats::LeadTimes;
///
/// let times = LeadTimes::new(vec![30, 10, 20, 40]);
/// assert_eq!(times.len(), 4);
/// assert_eq!(times.percentile(50).map(|d| d.as_nanos()), Some(20));
/// assert_eq!(times.percentile(51).map(|d| d.as_nanos()), Some(30));
/// assert_eq!(times.percentile(100).map(|d| d.as_nanos()), Some(40));
/// assert_eq!(times.sum_nanos(), 100);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeadTimes {
    sorted: Vec<u64>,
    sum: u128,
}

impl LeadTimes {
    /// The lead times `nanos`, in any order.
    ///
    /// ```
    /// assert!(taktsim_stats::LeadTimes::new(vec![]).is_empty());
    /// ```
    #[must_use]
    pub fn new(mut nanos: Vec<u64>) -> Self {
        nanos.sort_unstable();
        let sum = nanos.iter().map(|n| u128::from(*n)).sum();
        Self { sorted: nanos, sum }
    }

    /// How many.
    ///
    /// ```
    /// assert_eq!(taktsim_stats::LeadTimes::new(vec![1, 2]).len(), 2);
    /// ```
    #[must_use]
    pub const fn len(&self) -> usize {
        self.sorted.len()
    }

    /// Whether there are none: no delivered unit has a lead time.
    ///
    /// ```
    /// assert!(!taktsim_stats::LeadTimes::new(vec![1]).is_empty());
    /// ```
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.sorted.is_empty()
    }

    /// Their sum, exact.
    ///
    /// ```
    /// assert_eq!(taktsim_stats::LeadTimes::new(vec![1, 2]).sum_nanos(), 3);
    /// ```
    #[must_use]
    pub const fn sum_nanos(&self) -> u128 {
        self.sum
    }

    /// The mean in seconds, as the first of ADR-0014's bare numbers. `None` if empty.
    ///
    /// ```
    /// assert_eq!(taktsim_stats::LeadTimes::new(vec![1_000_000_000, 3_000_000_000]).mean_secs(), Some(2.0));
    /// assert_eq!(taktsim_stats::LeadTimes::new(vec![]).mean_secs(), None);
    /// ```
    #[must_use]
    pub fn mean_secs(&self) -> Option<f64> {
        let n = u128::try_from(self.sorted.len()).unwrap_or(u128::MAX);
        (n > 0).then(|| to_f64(self.sum) / to_f64(n) / 1e9)
    }

    /// The shortest.
    ///
    /// ```
    /// assert_eq!(taktsim_stats::LeadTimes::new(vec![5, 3]).min().map(|d| d.as_nanos()), Some(3));
    /// ```
    #[must_use]
    pub fn min(&self) -> Option<SimDuration> {
        self.sorted.first().map(|n| SimDuration::from_nanos(*n))
    }

    /// The longest.
    ///
    /// ```
    /// assert_eq!(taktsim_stats::LeadTimes::new(vec![5, 3]).max().map(|d| d.as_nanos()), Some(5));
    /// ```
    #[must_use]
    pub fn max(&self) -> Option<SimDuration> {
        self.sorted.last().map(|n| SimDuration::from_nanos(*n))
    }

    /// The nearest-rank quantile at `percent` of 100: `None` if empty, or if `percent`
    /// is 0 or above 100.
    ///
    /// ```
    /// let times = taktsim_stats::LeadTimes::new((1..=100).collect());
    /// assert_eq!(times.percentile(95).map(|d| d.as_nanos()), Some(95));
    /// assert_eq!(times.percentile(0), None);
    /// assert_eq!(times.percentile(101), None);
    /// ```
    #[must_use]
    pub fn percentile(&self, percent: u8) -> Option<SimDuration> {
        if percent == 0 || percent > 100 {
            return None;
        }
        let rank = (usize::from(percent) * self.sorted.len()).div_ceil(100);
        let index = rank.checked_sub(1)?;
        self.sorted.get(index).map(|n| SimDuration::from_nanos(*n))
    }
}

//! The kinds of stop of a station: what the model says of each, and when each falls due
//! (ADR-0067).
//!
//! A station has one stop at a time. Each kind counts from the end of its own last stop,
//! in calendar time, in running time or in cycles; what falls due during another stop
//! follows it. The station counts each clock once for all its kinds, so only the kind that
//! is due first has a timer.
//!
//! A station that `recorded` names plays the stops listed there instead (ADR-0077 §1): each
//! falls due at its time and ends when the list says, whoever comes to it.

use std::collections::{BTreeSet, VecDeque};

use taktsim_core::random::{DurationDistribution, Stream};
use taktsim_core::{ComponentError, Context};
use taktsim_model::{
    ClockRule, ComponentRef, Decode, Decoder, Distribution, Encode, FieldPath, Fields, Json,
    LoadErrorKind, Node, Record, Schemas, Segment, Value,
};
use taktsim_units::{SimDuration, SimTime};

use crate::clock::{self, Timer};
use crate::machine::sampler;
use crate::message::{FlowMessage, StopStep};
use crate::params::{MAX_NAME, draws, duration_parameter, is_variant_name, not_zero, text};
use crate::people::By;
use crate::run::{BuildError, ClockEnd};
use crate::shifts::Follow;

/// The most kinds of stop of one station: a kind's position is a `u16` in the trace.
const MAX_KINDS: usize = 65_535;

/// The name of a kind of stop, of the component-id form.
struct KindName(String);

impl Decode for KindName {
    const EXPECTED: &'static str = "a name for the stop, such as `tool-change`";
    const EXAMPLE: &'static str = "tool-change";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let name = text(node, cx, Self::EXAMPLE)?;
        if !is_variant_name(&name) {
            cx.not_allowed(
                node,
                name,
                "a name like a component id, such as `tool-change`, of at most 255 bytes",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(name))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas
            .of::<taktsim_model::ComponentRef>()
            .with("maxLength", &Json::from(MAX_NAME as u64))
            .with(
                "description",
                &"The name of this kind of stop, as a component id; once per station. Results, \
                  comparisons and the viewer call it by this name.",
            )
    }
}

duration_parameter!(
    /// The time between two stops of a kind, on either clock.
    Between,
    "{dist: exponential, mean: 20min}",
    "The time from the end of one stop of this kind (or time zero) to the next. A bare \
     duration is a constant; not a constant 0s."
);
duration_parameter!(
    /// How long a stop lasts.
    Lasts,
    "{dist: lognormal, mean: 3min, sigma: 0.8}",
    "How long each stop of this kind lasts, drawn as it begins. A bare duration is a \
     constant; not a constant 0s."
);

/// The ended cycles from one stop of a kind to the next: at least one.
#[derive(Debug, Clone, Copy)]
struct Cycles(u64);

impl Decode for Cycles {
    const EXPECTED: &'static str = "a whole number of cycles of at least 1, such as `500`";
    const EXAMPLE: &'static str = "500";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        if let Value::Int(cycles @ ..=0) = node.value() {
            cx.not_allowed(
                node,
                cycles.to_string(),
                "at least 1 cycle between two stops",
                Self::EXAMPLE,
            );
            return None;
        }
        let cycles = u64::decode(node, cx)?;
        Some(Self(cycles))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<u64>().with("minimum", &1_u32).with(
            "description",
            &"The cycles the station ends from one stop of this kind (or time zero) to the \
              next, over all its work places. The part of the last cycle may leave and the next \
              one may be put in before the stop begins.",
        )
    }
}

/// What counts towards the next stop of a kind, and how much of it.
#[derive(Debug, Clone, Copy)]
enum Every {
    /// All the time that passes.
    CalendarTime(Distribution),
    /// The time the station is `busy`.
    RunningTime(Distribution),
    /// Its ended cycles.
    Cycles(u64),
}

impl Record for Every {
    const EXPECTED: &'static str =
        "one of `calendar_time`, `running_time` and `cycles`, such as `{cycles: 500}`";
    const EXAMPLE: &'static str = "{running_time: {dist: exponential, mean: 20min}}";
    const SCHEMA_NAME: Option<&'static str> = Some("StopEvery");
    const DESCRIPTION: Option<&'static str> = Some(
        "What counts towards the next stop, exactly one of three: `calendar_time` passes \
         always, whatever the station does; `running_time` only while a unit is in its cycle; \
         `cycles` counts the cycles that ended.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let calendar = fields.optional::<Between>("calendar_time");
        let running = fields.optional::<Between>("running_time");
        let cycles = fields.optional::<Cycles>("cycles");
        let alone = |key: &str| Json::object([("required", Json::Array(vec![Json::from(key)]))]);
        let one = ["calendar_time", "running_time", "cycles"].map(alone);
        fields.rule(Json::object([("oneOf", Json::Array(one.into()))]));
        match (calendar?, running?, cycles?) {
            (Some(time), None, None) => Some(Self::CalendarTime(time.0)),
            (None, Some(time), None) => Some(Self::RunningTime(time.0)),
            (None, None, Some(cycles)) => Some(Self::Cycles(cycles.0)),
            (calendar, running, cycles) => {
                let written = [
                    ("calendar_time", calendar.is_some()),
                    ("running_time", running.is_some()),
                    ("cycles", cycles.is_some()),
                ];
                let written: Vec<String> = written
                    .iter()
                    .filter(|(_, is_written)| *is_written)
                    .map(|(key, _)| format!("`{key}`"))
                    .collect();
                let node = fields.node()?;
                // With other keys in it, they are reported as unknown instead.
                let empty = matches!(node.value(), Value::Map(entries) if entries.is_empty());
                if empty || !written.is_empty() {
                    let found = if written.is_empty() {
                        "nothing to count".to_owned()
                    } else {
                        written.join(" and ")
                    };
                    fields.decoder().not_allowed(
                        node,
                        found,
                        "exactly one of `calendar_time`, `running_time` and `cycles`; a stop \
                         with two causes is two kinds of stop",
                        <Self as Record>::EXAMPLE,
                    );
                }
                None
            }
        }
    }
}

impl Encode for Every {
    fn encode(&self) -> Json {
        match self {
            Self::CalendarTime(time) => Json::object([]).with("calendar_time", time),
            Self::RunningTime(time) => Json::object([]).with("running_time", time),
            Self::Cycles(cycles) => Json::object([("cycles", Json::from(*cycles))]),
        }
    }
}

/// One kind of stop, as the model says it.
#[derive(Debug, Clone)]
pub(crate) struct StopKind {
    name: String,
    every: Every,
    duration: Distribution,
    /// As written; absent is a breakdown.
    planned: Option<bool>,
    /// Who ends it; nobody has to if absent (ADR-0068 §1).
    by: Option<By>,
}

impl StopKind {
    /// Its name.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Whether it is planned, as a tool change is: the station is `stopped`, not `down`.
    pub(crate) fn is_planned(&self) -> bool {
        self.planned == Some(true)
    }

    /// Who ends it, if somebody has to.
    pub(crate) const fn by(&self) -> Option<&By> {
        self.by.as_ref()
    }
}

impl Record for StopKind {
    const EXPECTED: &'static str =
        "a kind of stop with `stop`, `every` and `duration`, and optionally `planned` and `by`";
    const EXAMPLE: &'static str = "{stop: jam, every: {running_time: 20min}, duration: 3min}";
    const SCHEMA_NAME: Option<&'static str> = Some("StationStop");
    const DESCRIPTION: Option<&'static str> = Some(
        "A kind of stop of one station: after `every`, counted from the end of its last stop, \
         the station stops for `duration`. The units inside pause and then go on with the time \
         they had left. A stop that falls due during another follows it; of several due at one \
         instant, the one written first goes first.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let name = fields.required::<KindName>("stop");
        let every = fields.required::<Every>("every");
        let duration = fields.required::<Lasts>("duration");
        let planned = fields.optional::<bool>("planned");
        let by = fields.optional::<By>("by");
        fields.describe_key(
            "planned",
            "Whether the stop is planned, as a tool change is: the station is then `stopped` \
             and not `down`. Absent: no, it is a breakdown. Both cost availability.",
        );
        Some(Self {
            name: name?.0,
            every: every?,
            duration: duration?.0,
            planned: planned?,
            by: by?,
        })
    }
}

impl Encode for StopKind {
    fn encode(&self) -> Json {
        Json::object([])
            .with("stop", &Json::from(self.name.as_str()))
            .with("every", &self.every)
            .with("duration", &self.duration)
            .with_optional("planned", self.planned.map(Json::from).as_ref())
            .with_optional("by", self.by.as_ref())
    }
}

/// The key `stops`: at least one kind, each name once, in the written order, which is a
/// kind's place in the trace and in `--set` paths.
#[derive(Debug, Clone)]
pub(crate) struct StopKinds(Vec<StopKind>);

impl StopKinds {
    /// The kinds, in the written order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &StopKind> {
        self.0.iter()
    }

    /// The groups of people its kinds name.
    pub(crate) fn groups_named(&self) -> impl Iterator<Item = &ComponentRef> {
        self.0.iter().filter_map(StopKind::by).flat_map(By::groups)
    }

    /// Whether any of its times is drawn.
    pub(crate) fn draws_random(&self) -> bool {
        self.0.iter().any(|kind| {
            let StopKind {
                name: _,
                every,
                duration,
                planned: _,
                by: _,
            } = kind;
            draws(duration)
                || match every {
                    Every::CalendarTime(time) | Every::RunningTime(time) => draws(time),
                    Every::Cycles(_) => false,
                }
        })
    }

    /// Whether a kind counts calendar time, which `shifts[i].failures` can stand still.
    pub(crate) fn counts_calendar_time(&self) -> bool {
        self.0.iter().any(|kind| match kind.every {
            Every::CalendarTime(_) => true,
            Every::RunningTime(_) | Every::Cycles(_) => false,
        })
    }

    /// Whether a kind is planned, so its station can be `stopped`.
    pub(crate) fn any_planned(&self) -> bool {
        self.0.iter().any(StopKind::is_planned)
    }

    /// The kinds at run time.
    pub(crate) fn at_run_time(
        &self,
        path: &FieldPath,
        clock_end: &ClockEnd,
    ) -> Result<Stops, BuildError> {
        let kinds = self
            .0
            .iter()
            .map(|kind| {
                Ok(Kind {
                    name: kind.name.clone(),
                    planned: kind.is_planned(),
                    counts: match &kind.every {
                        Every::CalendarTime(time) => Counts::Time {
                            clock: Clock::Calendar,
                            between: sampler(time, path)?,
                        },
                        Every::RunningTime(time) => Counts::Time {
                            clock: Clock::Running,
                            between: sampler(time, path)?,
                        },
                        Every::Cycles(cycles) => Counts::Cycles(*cycles),
                    },
                    duration: sampler(&kind.duration, path)?,
                    needs_people: kind.by.is_some(),
                    draws: true,
                    streams: None,
                    mark: None,
                })
            })
            .collect::<Result<_, BuildError>>()?;
        Ok(Stops::of(kinds, clock_end))
    }
}

/// A stop that `recorded` lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ListedStop {
    /// When it begins, in the run.
    pub(crate) at: SimTime,
    /// How long it takes, without the station's time off.
    pub(crate) lasts: SimDuration,
    /// Its kind, by its place among the station's; `None` for a stop of no kind.
    pub(crate) kind: Option<u16>,
}

/// The stops that `recorded` lists for a station, in the order of their times.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Listed {
    pub(crate) stops: Vec<ListedStop>,
    /// The kinds that are drawn all the same, by their places.
    pub(crate) drawn: BTreeSet<u16>,
}

/// The place of a stop of no kind in the trace: no kind has it, as there are at most
/// [`MAX_KINDS`].
pub(crate) const NO_KIND: u16 = u16::MAX;

/// The name of a stop of no kind in the results, which no kind can have (ADR-0077 §7).
///
/// ```
/// assert_eq!(taktsim_components::NO_KIND_NAME, "(none)");
/// ```
pub const NO_KIND_NAME: &str = "(none)";

impl Decode for StopKinds {
    const EXPECTED: &'static str = "a list of kinds of stop";
    const EXAMPLE: &'static str = "[{stop: jam, every: {running_time: 20min}, duration: 3min}]";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::List(items) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if items.is_empty() {
            let kind = LoadErrorKind::TooFew {
                what: "a station's stops",
                min: 1,
                found: 0,
                example: Self::EXAMPLE,
            };
            cx.error(node.start(), kind);
            return None;
        }
        if items.len() > MAX_KINDS {
            cx.not_allowed(
                node,
                format!("{} kinds of stop", items.len()),
                format!("at most {MAX_KINDS} kinds of stop at one station"),
                Self::EXAMPLE,
            );
            return None;
        }
        let kinds = Vec::<StopKind>::decode(node, cx)?;
        let mut ok = true;
        let mut seen = std::collections::BTreeSet::new();
        for (i, kind) in kinds.iter().enumerate() {
            if !seen.insert(kind.name.as_str()) {
                cx.within(Segment::Index(i), |cx| {
                    let error = LoadErrorKind::Repeated {
                        id: kind.name.clone(),
                    };
                    cx.error(items[i].start(), error);
                });
                ok = false;
            }
        }
        ok.then_some(Self(kinds))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<StopKind>()),
            ("minItems", Json::from(1)),
            ("maxItems", Json::from(MAX_KINDS as u64)),
            (
                "description",
                Json::from(
                    "The kinds of stop of this station, each with its own name, count and \
                     length. Instead of `mtbf` and `mttr`, which are one kind without a name, \
                     counted in calendar time. One stop at a time: another that falls due \
                     meanwhile follows it.",
                ),
            ),
        ])
    }
}

impl Encode for StopKinds {
    fn encode(&self) -> Json {
        Json::Array(self.0.iter().map(Encode::encode).collect())
    }
}

/// Refuses `repair_by` without the repair it is about, in the schema too; `whole` is an
/// entry of the type with both. Returns whether it has one.
pub(crate) fn repair_by_has_a_repair(fields: &mut Fields<'_, '_>, whole: &'static str) -> bool {
    fields.needs("repair_by", &["mttr"]);
    if let (Some(_), None, Some(node)) = (
        fields.entry("repair_by"),
        fields.entry("mttr"),
        fields.node(),
    ) {
        fields.decoder().not_allowed(
            node,
            "`repair_by` without `mttr`",
            "`repair_by` beside `mtbf` and `mttr`; each kind of `stops` has a `by` of its own",
            whole,
        );
        return false;
    }
    true
}

/// Refuses `stops` beside `mtbf` or `mttr`, in the schema too; `both` is an entry of the
/// type with `stops` alone. Returns whether the keys go together.
pub(crate) fn refuse_beside_mtbf(fields: &mut Fields<'_, '_>, example: &'static str) -> bool {
    let required = |key: &str| Json::object([("required", Json::Array(vec![Json::from(key)]))]);
    fields.rule(Json::object([
        ("if", required("stops")),
        (
            "then",
            Json::object([(
                "not",
                Json::object([(
                    "anyOf",
                    Json::Array(vec![required("mtbf"), required("mttr")]),
                )]),
            )]),
        ),
    ]));
    let other = ["mtbf", "mttr"]
        .into_iter()
        .find(|key| fields.entry(key).is_some());
    if let (Some(_), Some(other), Some(node)) = (fields.entry("stops"), other, fields.node()) {
        fields.decoder().not_allowed(
            node,
            format!("`stops` and `{other}`"),
            "`stops` alone, with the breakdowns of `mtbf` and `mttr` as one of its kinds, \
             counted in `calendar_time`",
            example,
        );
        return false;
    }
    true
}

/// A clock of the station that counts towards stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clock {
    Calendar,
    Running,
}

/// What a kind counts, at run time.
#[derive(Debug)]
enum Counts {
    Time {
        clock: Clock,
        between: DurationDistribution,
    },
    Cycles(u64),
}

/// When a kind falls due next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// When its clock has counted this much.
    Time(Clock, SimDuration),
    /// When this many cycles have ended.
    Cycles(u64),
}

/// A kind of stop at run time.
struct Kind {
    name: String,
    planned: bool,
    counts: Counts,
    duration: DurationDistribution,
    /// Whether it waits for people, who end it.
    needs_people: bool,
    /// Whether its stops are drawn: not those of a station that `recorded` names, unless it
    /// says so of this kind.
    draws: bool,
    /// The streams `stop/<name>/after` and `stop/<name>/duration`, once started.
    streams: Option<(Stream, Stream)>,
    /// `None` from when it falls due to the end of its stop, and past the clock's end.
    mark: Option<Mark>,
}

/// How much a clock has counted, and the one timer for the first of its marks.
#[derive(Debug, Default)]
struct Counter {
    counted: SimDuration,
    /// Up to when `counted` says, while it runs.
    since: Option<SimTime>,
    timer: Option<(SimDuration, Timer)>,
}

impl Counter {
    /// Brings the count up to `now`.
    fn count(&mut self, now: SimTime) -> Result<(), ComponentError> {
        if let Some(since) = &mut self.since {
            let passed = now.checked_duration_since(*since)?;
            self.counted = self.counted.checked_add(passed)?;
            *since = now;
        }
        Ok(())
    }

    /// Lets it run or stand from now on, with its timer on `first`, its first mark. A
    /// timer that ends now is left to come: its stop is due.
    fn set(
        &mut self,
        runs: bool,
        first: Option<SimDuration>,
        clock_end: &ClockEnd,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        self.count(ctx.now())?;
        self.since = runs.then_some(ctx.now());
        if self.timer.map(|(mark, _)| mark) != first {
            if let Some((_, mut timer)) = self.timer.take() {
                timer.pause(ctx)?;
            }
            self.timer = match first {
                Some(mark) => Some((
                    mark,
                    Timer::Paused {
                        remaining: mark.checked_sub(self.counted)?,
                    },
                )),
                None => None,
            };
        }
        match &mut self.timer {
            Some((_, timer)) if runs => timer.resume(FlowMessage::StopDue, clock_end, ctx),
            Some((_, timer)) => timer.pause_unless_due(ctx),
            None => Ok(()),
        }
    }
}

/// A stop that is due.
#[derive(Debug, Clone, Copy)]
enum Due {
    /// One of this kind, to be drawn as it begins.
    Drawn(usize),
    /// A listed one, of this place, which ends when the time worked has counted this much.
    Listed(u16, SimDuration),
}

/// The stop under way.
struct Current {
    /// The place of its kind.
    kind: u16,
    /// Whether `recorded` lists it: then it ends when the list says, with its people or
    /// without them.
    is_listed: bool,
    /// Its end; standing still while the station is off, where `repairs` says so.
    timer: Timer,
    /// Whether a note says that it began, and then whether it counts now: not while the
    /// station is off.
    noted: Option<bool>,
}

/// The stops of a station at run time.
pub(crate) struct Stops {
    kinds: Vec<Kind>,
    calendar: Counter,
    running: Counter,
    /// Cycles ended so far.
    cycles: u64,
    /// The time so far without the station's time off, which a listed stop ends by.
    planned: Counter,
    /// The listed stops still to come, and whether the first has its message.
    listed: VecDeque<ListedStop>,
    /// Fallen due and not begun, in the order they fell due.
    due: VecDeque<Due>,
    current: Option<Current>,
    clock_end: ClockEnd,
}

/// A kind's place in the trace: at most 65,535 kinds (`MAX_KINDS`).
fn place(kind: usize) -> u16 {
    u16::try_from(kind).unwrap_or(NO_KIND)
}

impl Stops {
    fn of(kinds: Vec<Kind>, clock_end: &ClockEnd) -> Self {
        Self {
            kinds,
            calendar: Counter::default(),
            running: Counter::default(),
            cycles: 0,
            planned: Counter::default(),
            listed: VecDeque::new(),
            due: VecDeque::new(),
            current: None,
            clock_end: clock_end.clone(),
        }
    }

    /// The stops of a station that `recorded` names; `kinds` are those of its `stops`.
    pub(crate) fn listed(
        kinds: Option<&StopKinds>,
        listed: &Listed,
        path: &FieldPath,
        clock_end: &ClockEnd,
    ) -> Result<Self, BuildError> {
        let mut stops = match kinds {
            Some(kinds) => kinds.at_run_time(path, clock_end)?,
            None => Self::of(Vec::new(), clock_end),
        };
        for (i, kind) in stops.kinds.iter_mut().enumerate() {
            kind.draws = listed.drawn.contains(&place(i));
        }
        stops.listed = listed.stops.iter().copied().collect();
        Ok(stops)
    }

    /// Asks for a message when the next listed stop begins.
    fn await_listed(&self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        if let Some(next) = self.listed.front() {
            let after = next.at.checked_duration_since(ctx.now())?;
            ctx.schedule(after, FlowMessage::StopDue)?;
        }
        Ok(())
    }

    /// Takes the streams, writes the names and draws when each kind falls due first.
    pub(crate) fn start(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        for (i, kind) in self.kinds.iter_mut().enumerate() {
            if kind.draws {
                kind.streams = Some((
                    ctx.stream(&format!("stop/{}/after", kind.name))?,
                    ctx.stream(&format!("stop/{}/duration", kind.name))?,
                ));
            }
            ctx.note(&FlowMessage::StationStopName {
                stop: place(i),
                planned: kind.planned,
                name: kind.name.clone(),
            });
        }
        for i in 0..self.kinds.len() {
            self.count_anew(i)?;
        }
        self.await_listed(ctx)
    }

    /// Draws when the kind at `i` falls due next, from now on. Past the clock's end, never.
    fn count_anew(&mut self, i: usize) -> Result<(), ComponentError> {
        let Some(kind) = self.kinds.get_mut(i).filter(|kind| kind.draws) else {
            return Ok(());
        };
        kind.mark = match (&kind.counts, &mut kind.streams) {
            (Counts::Cycles(cycles), _) => self.cycles.checked_add(*cycles).map(Mark::Cycles),
            (Counts::Time { clock, between }, Some((after, _))) => {
                let counted = match clock {
                    Clock::Calendar => self.calendar.counted,
                    Clock::Running => self.running.counted,
                };
                let mark = clock::draw(between, after)?
                    .and_then(|between| counted.checked_add(between).ok());
                if mark.is_none() {
                    self.clock_end.wait_never_ends();
                }
                mark.map(|mark| Mark::Time(*clock, mark))
            }
            (Counts::Time { .. }, None) => None,
        };
        Ok(())
    }

    /// The first mark of `clock`.
    fn first(&self, clock: Clock) -> Option<SimDuration> {
        self.kinds
            .iter()
            .filter_map(|kind| match kind.mark {
                Some(Mark::Time(of, mark)) if of == clock => Some(mark),
                Some(Mark::Time(..) | Mark::Cycles(_)) | None => None,
            })
            .min()
    }

    /// Lets each clock run or stand still, as the station now is: `busy`, or `off`; and
    /// `attended`, whether the people of the stop under way are there, if it needs any.
    pub(crate) fn sync(
        &mut self,
        (busy, off, attended): (bool, bool, bool),
        follow: Option<Follow>,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let stands = |rule: Option<ClockRule>| off && rule == Some(ClockRule::Pause);
        let (first_calendar, first_running) =
            (self.first(Clock::Calendar), self.first(Clock::Running));
        let calendar_runs = !stands(follow.and_then(|f| f.failures));
        self.calendar
            .set(calendar_runs, first_calendar, &self.clock_end, ctx)?;
        self.running
            .set(busy, first_running, &self.clock_end, ctx)?;
        self.planned.set(!off, None, &self.clock_end, ctx)?;
        if let Some(current) = &mut self.current {
            if current.is_listed && off {
                // One that ends with the working time ends all the same.
                current.timer.pause_unless_due(ctx)?;
            } else if !current.is_listed && (!attended || stands(follow.and_then(|f| f.repairs))) {
                current.timer.pause(ctx)?;
            } else {
                current
                    .timer
                    .resume(FlowMessage::StopOver, &self.clock_end, ctx)?;
            }
        }
        Ok(())
    }

    /// A cycle ended: asks for a stop at the end of this instant if one falls due with it.
    pub(crate) fn cycle_ended(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        self.cycles += 1;
        let falls_due = Some(Mark::Cycles(self.cycles));
        if self.kinds.iter().any(|kind| kind.mark == falls_due) {
            ctx.schedule(SimDuration::ZERO, FlowMessage::StopDue)?;
        }
        Ok(())
    }

    /// Something fell due: every kind whose mark is reached waits its turn, and the first
    /// begins if no stop is under way. Another `StopDue` of this instant may have come
    /// first; then nothing is left to do.
    pub(crate) fn fall_due(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        for counter in [&mut self.calendar, &mut self.running] {
            counter.count(ctx.now())?;
            // Its message is this one, or comes at this instant and finds nothing left.
            if counter
                .timer
                .is_some_and(|(mark, _)| mark <= counter.counted)
            {
                counter.timer = None;
            }
        }
        for (i, kind) in self.kinds.iter_mut().enumerate() {
            let reached = kind.mark.is_some_and(|mark| match mark {
                Mark::Time(Clock::Calendar, mark) => mark <= self.calendar.counted,
                Mark::Time(Clock::Running, mark) => mark <= self.running.counted,
                Mark::Cycles(mark) => mark <= self.cycles,
            });
            if reached {
                kind.mark = None;
                self.due.push_back(Due::Drawn(i));
            }
        }
        self.listed_fall_due(ctx)?;
        if self.current.is_none() {
            self.begin_next(ctx)?;
        }
        Ok(())
    }

    /// The listed stops that begin now are due, each with the end that it has.
    fn listed_fall_due(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        self.planned.count(ctx.now())?;
        let mut came = false;
        while let Some(stop) = self.listed.pop_front_if(|stop| stop.at <= ctx.now()) {
            let ends = self.planned.counted.checked_add(stop.lasts)?;
            let kind = stop.kind.unwrap_or(NO_KIND);
            self.due.push_back(Due::Listed(kind, ends));
            came = true;
        }
        if came {
            self.await_listed(ctx)?;
        }
        Ok(())
    }

    /// Begins the stop whose turn it is, if any is due. A listed one that is over by now,
    /// as another went on for longer, is left out.
    fn begin_next(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.planned.count(ctx.now())?;
        let i = loop {
            match self.due.pop_front() {
                None => return Ok(()),
                Some(Due::Drawn(i)) => break i,
                Some(Due::Listed(_, ends)) if ends <= self.planned.counted => {}
                Some(Due::Listed(kind, ends)) => {
                    let left = ends.checked_sub(self.planned.counted)?;
                    self.current = Some(Current {
                        kind,
                        is_listed: true,
                        timer: Timer::standing(Some(left), &self.clock_end),
                        noted: None,
                    });
                    return Ok(());
                }
            }
        };
        if let Some(Kind {
            duration,
            needs_people,
            streams: Some((_, stream)),
            ..
        }) = self.kinds.get_mut(i)
        {
            let lasts = clock::draw(duration, stream)?;
            self.current = Some(Current {
                kind: place(i),
                is_listed: false,
                timer: if *needs_people {
                    Timer::standing(lasts, &self.clock_end)
                } else {
                    Timer::start(lasts, FlowMessage::StopOver, &self.clock_end, ctx)?
                },
                noted: None,
            });
        }
        Ok(())
    }

    /// The stop under way is over: its kind counts anew, and the next one that is due
    /// begins. Returns whether there was one.
    pub(crate) fn end(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<bool, ComponentError> {
        let Some(current) = self.current.take() else {
            return Ok(false);
        };
        if current.noted.is_some() {
            ctx.note(&FlowMessage::StationStop {
                stop: current.kind,
                step: StopStep::Ends,
            });
        }
        self.calendar.count(ctx.now())?;
        self.running.count(ctx.now())?;
        if !current.is_listed {
            self.count_anew(usize::from(current.kind))?;
        }
        self.begin_next(ctx)?;
        Ok(true)
    }

    /// Writes what changed for the stop under way: that it began, that it stops counting
    /// as working time ends, and that it goes on. One that begins and ends outside working
    /// time is not written.
    pub(crate) fn write_note(&mut self, off: bool, ctx: &mut Context<'_, FlowMessage>) {
        let Some(current) = &mut self.current else {
            return;
        };
        let step = match (current.noted, off) {
            (None, false) => StopStep::Begins,
            (Some(true), true) => StopStep::Pauses,
            (Some(false), false) => StopStep::GoesOn,
            (None | Some(false), true) | (Some(true), false) => return,
        };
        current.noted = Some(!off);
        ctx.note(&FlowMessage::StationStop {
            stop: current.kind,
            step,
        });
    }

    /// The kind of the stop under way, by its place.
    pub(crate) fn current(&self) -> Option<u16> {
        self.current.as_ref().map(|current| current.kind)
    }

    /// Whether `recorded` lists the stop under way, which then waits for nobody.
    pub(crate) fn is_listed(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|current| current.is_listed)
    }

    /// Whether the timer of the stop under way runs.
    pub(crate) fn runs_down(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|current| current.timer.is_running())
    }

    /// Whether a stop is under way.
    pub(crate) const fn is_under_way(&self) -> bool {
        self.current.is_some()
    }

    /// Whether the stop under way is a planned one.
    pub(crate) fn is_planned(&self) -> bool {
        self.current
            .as_ref()
            .and_then(|current| self.kinds.get(usize::from(current.kind)))
            .is_some_and(|kind| kind.planned)
    }

    /// Whether nothing waits for its turn while no stop is under way.
    pub(crate) fn takes_turns(&self) -> bool {
        self.current.is_some() || self.due.is_empty()
    }
}

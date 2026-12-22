//! Line: stations that work to one takt and pass their units on together (spec §4,
//! ADR-0057). The Line decides when; what a station does about it is a [`Pace`].

use std::collections::BTreeMap;

use taktsim_core::{Component, ComponentError, ComponentId, Context, Delivery, Violation};
use taktsim_model::{
    ComponentParams, ComponentRef, Decode, Decoder, Encode, Fields, Json, LoadErrorKind, Location,
    Node, Schemas, Value,
};
use taktsim_units::{SimDuration, SimTime};

use crate::clock::Timer;
use crate::flow::{Flow, FlowShared};
use crate::message::{FlowMessage, Rest, StationReport, StationUnit};
use crate::run::{BuildError, ClockEnd, ComponentType, Creation, Ports, TimeRoles, Wiring};
use crate::state::LineState;

/// The stations of a Line: at least two, in the order of the flow, each once.
#[derive(Debug, Clone)]
struct Stations {
    ids: Vec<ComponentRef>,
    /// Where the list starts.
    start: Location,
}

impl Decode for Stations {
    const EXPECTED: &'static str = "a list of stations, such as `[trim, doors, final]`";
    const EXAMPLE: &'static str = "[trim, doors]";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::List(items) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if items.len() < 2 {
            let kind = LoadErrorKind::TooFew {
                what: "the stations of a Line",
                min: 2,
                found: items.len(),
                example: Self::EXAMPLE,
            };
            cx.error(node.start(), kind);
            return None;
        }
        let stations = Vec::<ComponentRef>::decode(node, cx)?;
        let mut once: Vec<&str> = Vec::with_capacity(stations.len());
        let mut twice = None;
        for station in &stations {
            if once.contains(&station.id()) {
                twice = twice.or(Some(station.id()));
            } else {
                once.push(station.id());
            }
        }
        if let Some(id) = twice {
            let example = if once.len() < 2 {
                Self::EXAMPLE.to_owned()
            } else {
                format!("[{}]", once.join(", "))
            };
            cx.not_allowed(
                node,
                format!("`{id}` twice"),
                "at least two stations, each once, in the order of the flow",
                example,
            );
            return None;
        }
        Some(Self {
            ids: stations,
            start: node.start(),
        })
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<ComponentRef>()),
            ("minItems", Json::from(2)),
            (
                "description",
                Json::from(
                    "Its stations, at least two, in the order of the flow: Machines and \
                     Assemblies with room for one unit, each with one edge to the next. They pass \
                     their units on together.",
                ),
            ),
        ])
    }
}

/// `takt`: a constant duration above zero.
#[derive(Debug, Clone, Copy)]
struct Takt(SimDuration);

impl Decode for Takt {
    const EXPECTED: &'static str = "a duration above zero, such as `60s`";
    const EXAMPLE: &'static str = "60s";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let takt = SimDuration::decode(node, cx)?;
        if takt == SimDuration::ZERO {
            cx.not_allowed(
                node,
                "0s",
                "a duration above zero: the time from one advance of the line to the next",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(takt))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<SimDuration>().with(
            "description",
            &"The time from one advance of the line to the next, a constant duration above zero. \
              It stands still while a station is down or outside its working time. A station that \
              is not finished when it is over makes the line wait, and the next takt counts from \
              then: lost time is not caught up.",
        )
    }
}

/// `type: Line`: `stations` that work to one `takt`. A component with no edges: when the
/// takt is over, every station is up and finished and the component behind has room, all
/// units go one station on at one instant.
///
/// ```
/// use taktsim_components::{Line, RunOptions};
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     r#"
/// format: "1.0"
/// model: {name: final-assembly, seed: 1}
/// experiment: {type: terminating, horizon: 1h}
/// components:
///   - {id: bodies, type: Source}
///   - {id: trim, type: Machine, cycle_time: 52s}
///   - {id: doors, type: Machine, cycle_time: 47s}
///   - {id: final, type: Line, stations: [trim, doors], takt: 60s}
///   - {id: sink, type: Sink}
/// flow: [[bodies, trim, doors, sink]]
/// "#,
///     Format::Yaml,
/// )?;
/// assert!(model.document().components()[3].params::<Line>().is_some());
/// let report = registry
///     .prepare(&model, RunOptions::new())?
///     .run(&mut taktsim_core::NoTrace)?;
/// // The first car comes off after two takts, then one every takt.
/// assert_eq!(report.items.delivered.get(), 59);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct Line {
    stations: Stations,
    takt: Takt,
}

impl Line {
    /// Its stations, in the order of the flow.
    pub(crate) fn stations(&self) -> &[ComponentRef] {
        &self.stations.ids
    }

    /// Where the list of its stations starts.
    pub(crate) const fn stations_start(&self) -> Location {
        self.stations.start
    }

    /// An entry of a Line of these stations with its takt.
    pub(crate) fn entry(&self, id: &str, stations: &[&str]) -> String {
        format!(
            "{{id: {id}, type: Line, stations: [{}], takt: {}}}",
            stations.join(", "),
            self.takt.0
        )
    }
}

impl Encode for Line {
    fn encode(&self) -> Json {
        Json::object([])
            .with("stations", &self.stations.ids)
            .with("takt", &self.takt.0)
    }
}

impl ComponentParams for Line {
    const TYPE: &'static str = "Line";
    const EXAMPLE: &'static str = "{id: final, type: Line, stations: [trim, doors], takt: 60s}";

    fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let stations = fields.required::<Stations>("stations");
        let takt = fields.required::<Takt>("takt");
        Some(Self {
            stations: stations?,
            takt: takt?,
        })
    }

    fn references(&self) -> Vec<&ComponentRef> {
        self.stations.ids.iter().collect()
    }
}

impl ComponentType<Flow> for Line {
    const PORTS: Ports = Ports::None;
    const STATES: &'static [&'static str] = &LineState::NAMES;
    const CREATION: Creation = Creation::Never;
    const SUMMARY: &'static [&'static str] = &["stations", "takt"];
    const TIME_ROLES: TimeRoles = TimeRoles {
        productive: None,
        changeover: None,
        off: Some(LineState::Off.as_str()),
    };

    fn places(&self) -> u32 {
        1
    }

    fn draws_random(&self) -> bool {
        let Self {
            stations: _,
            takt: _,
        } = self;
        false
    }

    fn build(
        &self,
        wiring: &Wiring<'_, FlowShared>,
    ) -> Result<Box<dyn Component<FlowMessage>>, BuildError> {
        let members = self
            .stations()
            .iter()
            .map(|station| Member {
                name: station.id().to_owned(),
                id: None,
                report: first_report(wiring.shared(), station.id()),
                due: Due::Nothing,
                stops: false,
            })
            .collect();
        Ok(Box::new(LineBehaviour::new(
            members,
            self.takt.0,
            wiring.clock_end().clone(),
        )))
    }
}

/// What the Line of `station` takes it to have reported before the run begins.
fn first_report(shared: &FlowShared, station: &str) -> StationReport {
    StationReport {
        unit: StationUnit::None,
        down: false,
        rest: if shared.follow(station).is_some_and(|f| f.starts_off) {
            Rest::Off
        } else {
            Rest::Working
        },
        entry: false,
    }
}

/// What a station reports next in an advance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Due {
    /// Nothing: its last report holds.
    Nothing,
    /// That its unit has left, and `then` that the next one came.
    Leaves { then: bool },
    /// That a unit came.
    Comes,
}

/// One station, as its Line sees it.
struct Member {
    name: String,
    id: Option<ComponentId>,
    report: StationReport,
    due: Due,
    /// It stops the line, as last noted.
    stops: bool,
}

impl Member {
    /// Up and in its working time.
    fn works(&self) -> bool {
        !self.report.down && self.report.rest == Rest::Working
    }
}

/// The takt.
#[derive(Debug, Clone, Copy)]
enum Takted {
    /// It runs, or stands still.
    Running(Timer),
    /// It is over, or none has begun.
    Over,
}

/// The last advance, for the check that a takt runs in full.
#[derive(Debug, Clone, Copy)]
struct Advanced {
    at: SimTime,
    /// Nanoseconds the line has stood still since, but for a stop under way.
    stood: u64,
}

/// A Line at run time.
struct LineBehaviour {
    /// In the order of the flow.
    members: Vec<Member>,
    positions: BTreeMap<ComponentId, usize>,
    takt: SimDuration,
    clock: Takted,
    clock_end: ClockEnd,
    /// A `TaktOver` is on its way at this instant that no takt sent.
    deciding: bool,
    /// The last station may offer its unit.
    exit_open: bool,
    /// When the first station was last told to take a unit.
    opened_at: Option<SimTime>,
    advanced: Option<Advanced>,
    /// Since when a station has been down or outside its working time.
    standing: Option<SimTime>,
    noted: Option<LineState>,
    /// What a report said that no station of a Line may do (ADR-0057 §8).
    broken: Option<(&'static str, String)>,
}

const TOGETHER: &str = "units leave and enter the stations of a line only at an advance";
const FULL_TAKT: &str = "between two advances of a line its takt runs in full";

impl LineBehaviour {
    fn new(members: Vec<Member>, takt: SimDuration, clock_end: ClockEnd) -> Self {
        let mut line = Self {
            members,
            positions: BTreeMap::new(),
            takt,
            clock: Takted::Over,
            clock_end,
            deciding: false,
            exit_open: false,
            opened_at: None,
            advanced: None,
            standing: None,
            noted: None,
            broken: None,
        };
        if !line.all_work() {
            line.standing = Some(SimTime::START);
        }
        line
    }

    fn all_work(&self) -> bool {
        self.members.iter().all(Member::works)
    }

    fn any_unit(&self) -> bool {
        self.members
            .iter()
            .any(|m| m.report.unit != StationUnit::None)
    }

    const fn takt_is_over(&self) -> bool {
        matches!(self.clock, Takted::Over)
    }

    fn last_unit(&self) -> StationUnit {
        self.members
            .last()
            .map_or(StationUnit::None, |m| m.report.unit)
    }

    /// Whether the reports say what the stations hold: no unit is between two of them,
    /// and no decision is still to come at this instant.
    fn is_settled(&self) -> bool {
        !self.deciding && self.members.iter().all(|m| m.due == Due::Nothing)
    }

    /// The state the reports give; the first that holds wins (ADR-0057 §5).
    fn state(&self) -> LineState {
        let rests = |rest| self.members.iter().any(|m| m.report.rest == rest);
        if rests(Rest::Off) {
            LineState::Off
        } else if rests(Rest::Stopped) {
            LineState::Stopped
        } else if self.members.iter().any(|m| m.report.down) {
            LineState::Down
        } else if !self.any_unit() {
            LineState::Empty
        } else if !self.takt_is_over() {
            LineState::Running
        } else if self
            .members
            .iter()
            .any(|m| m.report.unit == StationUnit::Unfinished)
        {
            LineState::Overrun
        } else {
            LineState::Blocked
        }
    }

    /// Whether a station stops the line, which is in `state` (ADR-0057 §6).
    fn stops(&self, member: &Member, state: LineState) -> bool {
        state != LineState::Off
            && (member.report.down
                || member.report.rest == Rest::Stopped
                || (self.takt_is_over() && member.report.unit == StationUnit::Unfinished))
    }

    /// What the Line would do now, if anything: every decision but that on the exit
    /// taking a unit is made on the reports as they stand at a `TaktOver` (ADR-0057
    /// §3, §7).
    fn step(&self, now: SimTime) -> Option<Step> {
        let ready = self.takt_is_over()
            && self.all_work()
            && self
                .members
                .iter()
                .all(|m| m.report.unit != StationUnit::Unfinished);
        if !ready {
            return None;
        }
        if self.last_unit() == StationUnit::Finished {
            (!self.exit_open).then_some(Step::OpenExit)
        } else if self.any_unit() {
            Some(Step::Advance)
        } else {
            let waits = self.members.first().is_some_and(|m| m.report.entry);
            (waits && self.opened_at != Some(now)).then_some(Step::Open)
        }
    }

    fn send(
        &self,
        position: usize,
        message: FlowMessage,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let to = self
            .members
            .get(position)
            .and_then(|m| m.id)
            .ok_or_else(|| ComponentError::Unexpected {
                state: "a line that has not started",
                event: format!("{message:?}"),
            })?;
        ctx.send(to, message)?;
        Ok(())
    }

    fn open_exit(
        &mut self,
        open: bool,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        self.exit_open = open;
        let last = self.members.len().saturating_sub(1);
        self.send(last, FlowMessage::ExitOpen { open }, ctx)
    }

    /// Tells every station but the last to pass its unit on, from the last to the first,
    /// so that each has let go of its unit before the next one lands. The first is open
    /// for the rest of this instant.
    fn tell(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.opened_at = Some(ctx.now());
        for position in (0..self.members.len().saturating_sub(1)).rev() {
            self.send(position, FlowMessage::Advance, ctx)?;
        }
        Ok(())
    }

    /// The line moves on; its last station is empty.
    fn advance(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.exit_open = false;
        let mut before = false;
        for member in &mut self.members {
            let holds = member.report.unit != StationUnit::None;
            member.due = match (holds, before) {
                (true, then) => Due::Leaves { then },
                (false, true) => Due::Comes,
                (false, false) => Due::Nothing,
            };
            before = holds;
        }
        self.start_takt(ctx)?;
        self.tell(ctx)
    }

    /// A takt starts with an advance that moves a unit.
    fn start_takt(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        let now = ctx.now();
        if let Some(last) = self.advanced {
            let elapsed = now.checked_duration_since(last.at)?.as_nanos();
            let ran = elapsed.saturating_sub(last.stood);
            if ran < self.takt.as_nanos() || self.standing.is_some() {
                self.breaks(FULL_TAKT, format!("{ran} ns of {}", self.takt));
            }
        }
        self.advanced = Some(Advanced { at: now, stood: 0 });
        self.clock = Takted::Running(Timer::start(
            Some(self.takt),
            FlowMessage::TaktOver,
            &self.clock_end,
            ctx,
        )?);
        Ok(())
    }

    fn breaks(&mut self, invariant: &'static str, detail: String) {
        self.broken.get_or_insert((invariant, detail));
    }

    /// Takes in a report, and says whether the exit has just taken the last unit of a
    /// line that waited for that: its advance.
    fn reported(
        &mut self,
        position: usize,
        report: StationReport,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<bool, ComponentError> {
        let now = ctx.now();
        let last = position + 1 == self.members.len();
        let Some(member) = self.members.get_mut(position) else {
            return Ok(false);
        };
        let before = std::mem::replace(&mut member.report, report).unit;
        let after = report.unit;
        match member.due {
            Due::Leaves { then } => {
                // A new unit of the first station can take the old one's place at once.
                if after != StationUnit::Finished {
                    member.due = if then && after == StationUnit::None {
                        Due::Comes
                    } else {
                        Due::Nothing
                    };
                }
                return Ok(false);
            }
            Due::Comes => {
                if after != StationUnit::None {
                    member.due = Due::Nothing;
                }
                return Ok(false);
            }
            Due::Nothing => {}
        }
        match (before, after) {
            (StationUnit::None, StationUnit::None)
            | (StationUnit::Unfinished, StationUnit::Unfinished | StationUnit::Finished)
            | (StationUnit::Finished, StationUnit::Finished) => Ok(false),
            (StationUnit::None, StationUnit::Unfinished)
                if position == 0 && self.opened_at == Some(now) =>
            {
                // A unit that enters an empty line starts its takt.
                if self.takt_is_over() {
                    self.start_takt(ctx)?;
                }
                Ok(false)
            }
            (StationUnit::Finished, StationUnit::None) if last && self.exit_open => Ok(true),
            (StationUnit::None, StationUnit::Unfinished | StationUnit::Finished)
            | (StationUnit::Unfinished, StationUnit::None)
            | (StationUnit::Finished, StationUnit::None | StationUnit::Unfinished) => {
                let detail = format!("station {position}: {before:?}, then {after:?}");
                self.breaks(TOGETHER, detail);
                Ok(false)
            }
        }
    }

    /// The takt stands still exactly while a station is down or outside its working time.
    fn sync_takt(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        let now = ctx.now();
        match (self.all_work(), self.standing) {
            (true, Some(since)) => {
                self.standing = None;
                if let Some(advanced) = &mut self.advanced {
                    // The stop may be older than the advance only at the start of a run,
                    // where there is none.
                    advanced.stood += now.checked_duration_since(since)?.as_nanos();
                }
                if let Takted::Running(timer) = &mut self.clock {
                    timer.resume(FlowMessage::TaktOver, &self.clock_end, ctx)?;
                }
            }
            (false, None) => {
                self.standing = Some(now);
                if let Takted::Running(timer) = &mut self.clock {
                    timer.pause(ctx)?;
                }
            }
            (true, None) | (false, Some(_)) => {}
        }
        Ok(())
    }

    /// Writes a changed state, then each station that begins or ends to stop the line.
    fn write_notes(&mut self, ctx: &mut Context<'_, FlowMessage>) {
        let state = self.state();
        if self.noted != Some(state) {
            self.noted = Some(state);
            ctx.note(&FlowMessage::LineState(state));
        }
        for position in 0..self.members.len() {
            let member = &self.members[position];
            let stops = self.stops(member, state);
            if stops != member.stops
                && let Some(station) = member.id
            {
                self.members[position].stops = stops;
                ctx.note(&FlowMessage::LineStop {
                    station,
                    begins: stops,
                });
            }
        }
    }

    /// Ends an event: closes the exit of a line that stands, asks for a decision if
    /// there is one to make, and writes what changed once the reports hold.
    fn settle(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.sync_takt(ctx)?;
        if self.exit_open && !self.all_work() {
            self.open_exit(false, ctx)?;
        }
        if self.is_settled() {
            if self.step(ctx.now()).is_some() {
                self.deciding = true;
                ctx.schedule(SimDuration::ZERO, FlowMessage::TaktOver)?;
            } else {
                self.write_notes(ctx);
            }
        }
        Ok(())
    }

    fn unexpected(&self, message: &FlowMessage) -> ComponentError {
        ComponentError::Unexpected {
            state: self.state().as_str(),
            event: format!("{message:?}"),
        }
    }
}

/// What a Line does at a `TaktOver`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Lets the last station offer its unit: the line advances when it is taken.
    OpenExit,
    /// Advances: the last station is empty.
    Advance,
    /// Lets a unit into an empty line.
    Open,
}

impl Component<FlowMessage> for LineBehaviour {
    fn start(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        for (position, member) in self.members.iter_mut().enumerate() {
            let id = ctx.lookup(&member.name)?;
            member.id = Some(id);
            self.positions.insert(id, position);
        }
        self.write_notes(ctx);
        Ok(())
    }

    fn handle(
        &mut self,
        d: Delivery<'_, FlowMessage>,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        match d.message {
            FlowMessage::StationReport(report) => {
                let Some(&position) = self.positions.get(&d.from) else {
                    return Err(self.unexpected(d.message));
                };
                if self.reported(position, *report, ctx)? {
                    self.advance(ctx)?;
                }
            }
            FlowMessage::TaktOver => {
                if !std::mem::take(&mut self.deciding) {
                    self.clock = Takted::Over;
                }
                match self.step(ctx.now()) {
                    Some(Step::OpenExit) => self.open_exit(true, ctx)?,
                    Some(Step::Advance) => self.advance(ctx)?,
                    Some(Step::Open) => self.tell(ctx)?,
                    None => {}
                }
            }
            message @ (FlowMessage::Failure
            | FlowMessage::Repaired
            | FlowMessage::CycleDone { .. }
            | FlowMessage::SetupDone
            | FlowMessage::NextArrival
            | FlowMessage::Arrive(_)
            | FlowMessage::Accept
            | FlowMessage::Decline
            | FlowMessage::Offer
            | FlowMessage::Withdraw
            | FlowMessage::MachineState(_)
            | FlowMessage::SourceState(_)
            | FlowMessage::VariantName { .. }
            | FlowMessage::Status(_)
            | FlowMessage::OfferOf(_)
            | FlowMessage::Return(_)
            | FlowMessage::RouteDecision(_)
            | FlowMessage::DispatchDecision(_)
            | FlowMessage::EdgeCondition { .. }
            | FlowMessage::Pick
            | FlowMessage::InspectionDecision(_)
            | FlowMessage::CalendarTick
            | FlowMessage::OffBegins
            | FlowMessage::OffEnds
            | FlowMessage::CalendarState(_)
            | FlowMessage::ShiftName { .. }
            | FlowMessage::Changeover { .. }
            | FlowMessage::StopBegins
            | FlowMessage::StopEnds
            | FlowMessage::PlannedStopEdge { .. }
            | FlowMessage::PlannedStopName { .. }
            | FlowMessage::MaterialName { .. }
            | FlowMessage::Assembled { .. }
            | FlowMessage::Pieces { .. }
            | FlowMessage::OrderName { .. }
            | FlowMessage::Released { .. }
            | FlowMessage::ExitOpen { .. }
            | FlowMessage::Advance
            | FlowMessage::LineState(_)
            | FlowMessage::LineStop { .. }) => return Err(self.unexpected(message)),
        }
        self.settle(ctx)
    }

    fn check_invariants(&self) -> Result<(), Violation> {
        if let Some((invariant, detail)) = &self.broken {
            return Err(Violation {
                invariant,
                detail: detail.clone(),
            });
        }
        if self.is_settled() {
            let state = self.state();
            if self.noted != Some(state) {
                return Err(Violation {
                    invariant: "the noted state of a line is what its stations report",
                    detail: format!("{} from what they report", state.as_str()),
                });
            }
            if let Some(member) = self
                .members
                .iter()
                .find(|m| m.stops != self.stops(m, state))
            {
                return Err(Violation {
                    invariant: "a station is noted to stop its line exactly while it does",
                    detail: format!("`{}`, {:?}", member.name, member.report),
                });
            }
        }
        Ok(())
    }
}

/// Where a station stands in its Line, worked out by `Flow::prepare`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PacePlan {
    pub(crate) line: String,
    /// The station before it; `None` for the first.
    pub(crate) previous: Option<String>,
    /// The station after it; `None` for the last.
    pub(crate) next: Option<String>,
}

/// What a station of a Line keeps beside what every station does: it lets go of a unit
/// and takes one only when its Line says so (ADR-0057 §3, §7).
pub(crate) struct Pace {
    plan: PacePlan,
    line: Option<ComponentId>,
    previous: Option<ComponentId>,
    next: Option<ComponentId>,
    /// When the first station was last told to take a unit: it may for that instant.
    opened_at: Option<SimTime>,
    /// Whether that instant is now, as of its last event.
    open: bool,
    /// The last station may offer its unit.
    exit_open: bool,
    /// What it last reported, or its Line knows from the start.
    reported: StationReport,
}

impl Pace {
    /// The pace of the station `id`, if it is in a Line.
    pub(crate) fn of(shared: &FlowShared, id: &str) -> Option<Box<Self>> {
        shared.pace(id).map(|plan| {
            Box::new(Self {
                plan: plan.clone(),
                line: None,
                previous: None,
                next: None,
                opened_at: None,
                open: false,
                exit_open: false,
                reported: first_report(shared, id),
            })
        })
    }

    /// Looks up its Line and its neighbours in it.
    pub(crate) fn connect(&mut self, ctx: &Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        let id = |name: &Option<String>| name.as_deref().map(|n| ctx.lookup(n)).transpose();
        self.line = Some(ctx.lookup(&self.plan.line)?);
        self.previous = id(&self.plan.previous)?;
        self.next = id(&self.plan.next)?;
        Ok(())
    }

    const fn is_first(&self) -> bool {
        self.plan.previous.is_none()
    }

    const fn is_last(&self) -> bool {
        self.plan.next.is_none()
    }

    /// Whether `from` is the station before it, whose units come without an offer.
    pub(crate) fn comes_after(&self, from: ComponentId) -> bool {
        self.previous == Some(from)
    }

    /// The line advances: the station its unit goes to; an error at the last, which is
    /// never told.
    pub(crate) fn advances(
        &mut self,
        now: SimTime,
        message: &FlowMessage,
    ) -> Result<ComponentId, ComponentError> {
        if self.is_first() {
            self.opened_at = Some(now);
        }
        self.next.ok_or_else(|| ComponentError::Unexpected {
            state: "the last station of a line",
            event: format!("{message:?}"),
        })
    }

    /// Its Line opens or closes the exit; an error at a station that has none.
    pub(crate) fn open_exit(
        &mut self,
        open: bool,
        message: &FlowMessage,
    ) -> Result<(), ComponentError> {
        if !self.is_last() {
            return Err(ComponentError::Unexpected {
                state: "a station of a line with another behind it",
                event: format!("{message:?}"),
            });
        }
        self.exit_open = open;
        Ok(())
    }

    /// Its unit has been taken: the exit is closed again.
    pub(crate) const fn exit_taken(&mut self) {
        self.exit_open = false;
    }

    /// Whether it may offer a finished unit.
    pub(crate) const fn may_offer(&self) -> bool {
        self.exit_open
    }

    /// Whether it may take a unit: the first, for the instant of an advance.
    pub(crate) const fn may_accept(&self) -> bool {
        self.open
    }

    /// An event at `now` begins.
    pub(crate) fn at(&mut self, now: SimTime) {
        self.open = self.opened_at == Some(now);
    }

    /// Tells its Line what changed; `waits` is whether a unit waits to come in.
    pub(crate) fn report(
        &mut self,
        (unit, down, rest): (StationUnit, bool, Rest),
        waits: bool,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let report = StationReport {
            unit,
            down,
            rest,
            entry: self.is_first() && waits,
        };
        if report == self.reported {
            return Ok(());
        }
        self.reported = report;
        if let Some(line) = self.line {
            ctx.send(line, FlowMessage::StationReport(report))?;
        }
        Ok(())
    }
}

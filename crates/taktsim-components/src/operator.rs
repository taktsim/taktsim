//! Operator: a group of people who can stand in for each other (spec §4, ADR-0068), and
//! who gives them out.
//!
//! The first group of a model gives out the people of all groups: a task may take one
//! person or another, or several at once, and only one place that knows who is free
//! everywhere can say who gets them. The same place will give out shared equipment
//! (ADR-0068 §5).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Debug;
use std::sync::Arc;

use taktsim_core::random::{DurationDistribution, Stream};
use taktsim_core::{Component, ComponentError, ComponentId, Context, Delivery, EventId, Violation};
use taktsim_model::{
    ComponentParams, Decode, Decoder, Distribution, Encode, Fields, Json, Node, Schemas, WorkRule,
};
use taktsim_units::{SimDuration, SimTime};

use crate::clock;
use crate::dated::HowMany;
use crate::flow::{Flow, FlowShared, StationFacts, StatusFact};
use crate::machine::sampler;
use crate::message::{FlowMessage, PersonStateNote, StationTask};
use crate::missing::{Draws, Missing};
use crate::params::draws;
use crate::people::{Crew, People, PeoplePlan};
use crate::run::{BuildError, ClockEnd, ComponentType, Creation, Ports, Wiring};
use crate::state::PersonState;

/// The time to the next task.
struct WalkingTime(Distribution);

impl Decode for WalkingTime {
    const EXPECTED: &'static str = Distribution::EXPECTED;
    const EXAMPLE: &'static str = "1min";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        Distribution::decode(node, cx).map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<Distribution>().with(
            "description",
            &"The time one of them takes to the station of the next task, drawn for each way, \
              also from one task to the next. The task begins as they arrive. A bare duration \
              is a constant. Absent: no time.",
        )
    }
}

/// `type: Operator`: a group of people who can stand in for each other. `people`, how
/// many they are, `walking_time`, their way to a task, default none, and `missing`, the share
/// of them who are missing by chance. What they do is
/// written at the task: `by` in a kind of stop and in `setup`, and `repair_by`.
///
/// ```
/// use taktsim_components::Operator;
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///      components:\n\
///      - {id: source, type: Source}\n\
///      - {id: fitters, type: Operator, people: 2, walking_time: 1min}\n\
///      - {id: cut, type: Machine, cycle_time: 1min, mtbf: 6h, mttr: 12min, repair_by: fitters}\n\
///      - {id: sink, type: Sink}\n\
///      flow: [[source, cut, sink]]\n",
///     Format::Yaml,
/// )?;
/// let fitters = model.document().components()[1].params::<Operator>();
/// assert_eq!(fitters.map(Operator::people), Some(2));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Operator {
    people: u16,
    walking_time: Option<Distribution>,
    missing: Option<Missing>,
}

impl Operator {
    /// How many they are.
    ///
    /// ```
    /// # use taktsim_components::Operator;
    /// # use taktsim_model::{Format, Loader};
    /// # let registry = taktsim_components::standard()?;
    /// # let model = Loader::new(registry.catalog()).load_str(
    /// #     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    /// #      components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink},\n\
    /// #      {id: fitters, type: Operator, people: 3}]\nflow: [[source, sink]]\n",
    /// #     Format::Yaml,
    /// # )?;
    /// let fitters = model.document().components()[2].params::<Operator>();
    /// assert_eq!(fitters.map(Operator::people), Some(3));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn people(&self) -> u16 {
        self.people
    }

    /// The entry of the group `id` with everybody there.
    pub(crate) fn without_missing(&self, id: &str) -> String {
        Json::object([("id", Json::from(id)), ("type", Json::from(Self::TYPE))])
            .with("people", &Json::from(u64::from(self.people)))
            .with_optional("walking_time", self.walking_time.as_ref())
            .to_string()
    }

    /// Whether some of them are missing by chance.
    pub(crate) fn misses_by_chance(&self) -> bool {
        self.missing.is_some_and(Missing::happens)
    }

    /// Whether the way to a task takes them any time.
    pub(crate) fn walks(&self) -> bool {
        self.walking_time
            .is_some_and(|time| time != Distribution::Constant(SimDuration::ZERO))
    }
}

impl Encode for Operator {
    fn encode(&self) -> Json {
        Json::object([("people", Json::from(u64::from(self.people)))])
            .with_optional("walking_time", self.walking_time.as_ref())
            .with_optional("missing", self.missing.as_ref())
    }
}

impl ComponentParams for Operator {
    const TYPE: &'static str = "Operator";
    const EXAMPLE: &'static str = "{id: fitters, type: Operator, people: 2, walking_time: 1min}";

    fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let people = fields.required::<People>("people");
        let walking_time = fields.optional::<WalkingTime>("walking_time");
        let missing = fields.optional::<Missing>("missing");
        fields.describe_key(
            "people",
            "How many people the group has. Each does one task at a time, and any of them can \
             do what the group does. A group is on no edge of `flow`: the tasks name it, in \
             `by`, `cycle_by`, `inspect_by` and `repair_by`.",
        );
        Some(Self {
            people: people?.0,
            walking_time: walking_time?.map(|time| time.0),
            missing: missing?,
        })
    }
}

impl ComponentType<Flow> for Operator {
    const PORTS: Ports = Ports::None;
    const STATES: &'static [&'static str] = &PersonState::NAMES;
    const CREATION: Creation = Creation::Never;
    const FOLLOWS_CALENDAR: bool = true;
    const SUMMARY: &'static [&'static str] = &["people", "walking_time", "missing"];

    /// It holds no parts.
    fn places(&self) -> u32 {
        0
    }

    fn draws_random(&self) -> bool {
        let Self {
            people: _,
            walking_time,
            missing,
        } = self;
        walking_time.as_ref().is_some_and(draws) || missing.is_some_and(Missing::happens)
    }

    fn facts(&self) -> StationFacts {
        StationFacts {
            status: StatusFact::None,
            ..StationFacts::default()
        }
    }

    fn build(
        &self,
        wiring: &Wiring<'_, FlowShared>,
    ) -> Result<Box<dyn Component<FlowMessage>>, BuildError> {
        let shared = wiring.shared();
        let follow = shared.follow(wiring.id());
        let plan = shared.people().cloned().unwrap_or_default();
        let gives_out = plan.groups.first().is_some_and(|g| g.id == wiring.id());
        let walk = self.walking_time.as_ref();
        Ok(Box::new(Group {
            first: (
                plan.groups
                    .first()
                    .map_or_else(String::new, |g| g.id.clone()),
                None,
            ),
            people: vec![Person::default(); usize::from(self.people)],
            absences: shared.absences(wiring.id()).iter().copied().collect(),
            missing: 0,
            by_chance: self.missing.filter(|m| m.happens()).map(Draws::new),
            asked: Vec::new(),
            works: !follow.is_some_and(|f| f.starts_off),
            leave: follow.is_some_and(|f| f.work == Some(WorkRule::Pause)),
            walk: walk
                .map(|time| sampler(time, wiring.path()))
                .transpose()?
                .map(|time| (time, None)),
            dispatcher: gives_out.then(|| Dispatcher::new(plan)),
            clock_end: wiring.clock_end().clone(),
        }))
    }
}

/// The way of a person to the station of their task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Under way; `None` if they arrive after the end of the clock.
    Walks(Option<EventId>),
    /// They are there.
    There,
}

/// What a person is on: a call of a station.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Job {
    station: ComponentId,
    call: u32,
    task: StationTask,
    way: Way,
}

/// One of a group.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Person {
    job: Option<Job>,
    /// What the last note said, and of which station and task.
    noted: Option<(PersonState, Option<(ComponentId, StationTask)>)>,
    /// The station where they last worked, and when they were done there.
    was_at: Option<(ComponentId, SimTime)>,
    /// Whether they are missing: nobody on a task is.
    missing: bool,
}

impl Person {
    fn state(&self, works: bool) -> PersonState {
        match self.job.map(|job| job.way) {
            Some(Way::There) => PersonState::Busy,
            Some(Way::Walks(_)) => PersonState::Walking,
            None if !works => PersonState::Off,
            None if self.missing => PersonState::Missing,
            None => PersonState::Free,
        }
    }

    /// Whether they can go to a task, in working time.
    const fn is_free(&self) -> bool {
        self.job.is_none() && !self.missing
    }
}

/// An Operator at run time.
struct Group {
    /// The first group of the model, by name and once started.
    first: (String, Option<ComponentId>),
    people: Vec<Person>,
    /// From when how many of them are missing, for the times to come.
    absences: VecDeque<(u64, HowMany)>,
    /// How many are missing now. While more are on a task than are there, some of them only
    /// finish it: each of those is missing as soon as they are done.
    missing: u16,
    /// Who is missing by chance.
    by_chance: Option<Draws>,
    /// The tasks they are asked for at this instant, until all of them are known.
    asked: Vec<(ComponentId, u32, StationTask)>,
    /// Whether it is working time.
    works: bool,
    /// Whether those on a task leave it as working time ends.
    leave: bool,
    /// How long they walk, with the stream `walking_time` once started.
    walk: Option<(DurationDistribution, Option<Stream>)>,
    /// Exactly the first group of the model has it.
    dispatcher: Option<Dispatcher>,
    clock_end: ClockEnd,
}

impl Group {
    /// Who gives people out, if this group does; `message` is for them alone.
    fn dispatcher(&mut self, message: &FlowMessage) -> Result<&mut Dispatcher, ComponentError> {
        self.dispatcher.as_mut().ok_or_else(|| unexpected(message))
    }

    /// They are asked for `ask`, and once no `more` follow, they go: first who was at one of
    /// these stations until this very instant stays there, and then the first who are free
    /// walk to the others.
    fn go(
        &mut self,
        ask: (ComponentId, u32, StationTask),
        more: bool,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        self.asked.push(ask);
        if more {
            return Ok(());
        }
        let mut walk = Vec::new();
        for ask in std::mem::take(&mut self.asked) {
            let here = Some((ask.0, ctx.now()));
            let mut people = self.people.iter();
            match people.position(|person| person.is_free() && person.was_at == here) {
                Some(person) => self.send(person, ask, Some(SimDuration::ZERO), ctx)?,
                None => walk.push(ask),
            }
        }
        for ask in walk {
            let free = self.people.iter().position(Person::is_free);
            let Some(person) = free.filter(|_| self.works) else {
                let (station, call, task) = ask;
                return Err(unexpected(&FlowMessage::PersonGoes {
                    station,
                    call,
                    task,
                    more,
                }));
            };
            let after = match &mut self.walk {
                Some((time, Some(stream))) => clock::draw(time, stream)?,
                Some((_, None)) | None => Some(SimDuration::ZERO),
            };
            self.send(person, ask, after, ctx)?;
        }
        Ok(())
    }

    /// `person` is at the station `after` this time; `None` is longer than the clock.
    fn send(
        &mut self,
        person: usize,
        (station, call, task): (ComponentId, u32, StationTask),
        after: Option<SimDuration>,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let way = if after == Some(SimDuration::ZERO) {
            ctx.send(station, FlowMessage::PersonArrived { call })?;
            Way::There
        } else {
            let arrives = FlowMessage::WalkOver {
                person: u16::try_from(person).unwrap_or(u16::MAX),
            };
            let walk = clock::schedule(after, arrives, &self.clock_end, ctx)?;
            Way::Walks(walk.map(|(event, _)| event))
        };
        if let Some(person) = self.people.get_mut(person) {
            person.job = Some(Job {
                station,
                call,
                task,
                way,
            });
        }
        Ok(())
    }

    /// One of them has reached the station.
    fn arrive(
        &mut self,
        person: u16,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let job = self
            .people
            .get_mut(usize::from(person))
            .and_then(|person| person.job.as_mut())
            .filter(|job| job.way != Way::There);
        let Some(job) = job else {
            return Err(unexpected(&FlowMessage::WalkOver { person }));
        };
        job.way = Way::There;
        ctx.send(job.station, FlowMessage::PersonArrived { call: job.call })?;
        Ok(())
    }

    /// All of them on this call are free.
    fn come_back(
        &mut self,
        station: ComponentId,
        call: u32,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        for person in &mut self.people {
            let Some(job) = person
                .job
                .filter(|job| job.station == station && job.call == call)
            else {
                continue;
            };
            match job.way {
                Way::Walks(Some(event)) => ctx.cancel(event)?,
                Way::Walks(None) => {}
                Way::There => person.was_at = Some((station, ctx.now())),
            }
            person.job = None;
        }
        self.settle();
        Ok(())
    }

    /// As many are marked as missing as are, of those on no task: the last ones, as the first
    /// go to a task.
    fn settle(&mut self) {
        let marked = self.people.iter().filter(|person| person.missing).count();
        let missing = usize::from(self.missing);
        let people = self.people.iter_mut();
        if marked > missing {
            let back = people.filter(|person| person.missing);
            back.take(marked - missing)
                .for_each(|person| person.missing = false);
        } else {
            let gone = people.rev().filter(|person| person.is_free());
            gone.take(missing - marked)
                .for_each(|person| person.missing = true);
        }
    }

    /// Takes over how many are missing from now on, if that changes now.
    fn count_missing(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        let now = ctx.now().as_nanos();
        let before = self.missing;
        while let Some((_, missing)) = self.absences.pop_front_if(|(from, _)| *from <= now) {
            self.missing = match (missing, &mut self.by_chance) {
                (HowMany::Stated(people), _) => people,
                (HowMany::Drawn(shift), Some(draws)) => draws.of(shift),
                (HowMany::Drawn(_), None) => 0,
            };
        }
        if self.missing == before {
            return Ok(());
        }
        self.settle();
        let all = u16::try_from(self.people.len()).unwrap_or(u16::MAX);
        let people = all.saturating_sub(self.missing);
        let busy = self.people.iter().filter(|person| person.job.is_some());
        let leave = self.leave && busy.count() > usize::from(people);
        let first = self.first()?;
        ctx.send(first, FlowMessage::PeopleThere { people, leave })?;
        Ok(())
    }

    /// Schedules the next change of how many are missing, if one comes.
    fn schedule_presence(&self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        if let Some((from, _)) = self.absences.front() {
            let after = SimTime::from_nanos(*from).checked_duration_since(ctx.now());
            clock::schedule(after.ok(), FlowMessage::PresenceDue, &self.clock_end, ctx)?;
        } else if self.missing > 0 {
            // A run knows the shifts up to its end. Whoever is missing in the last one, which can
            // begin just there, comes back in a later one: work that waits for them waits past
            // the horizon and does not stall.
            self.clock_end.wait_never_ends();
        }
        Ok(())
    }

    /// The first group of the model, once started.
    fn first(&self) -> Result<ComponentId, ComponentError> {
        self.first.1.ok_or_else(|| ComponentError::Unexpected {
            state: "not started",
            event: "working time, or who is there".to_owned(),
        })
    }

    /// Working time begins or ends for them.
    fn work(
        &mut self,
        works: bool,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        if self.works == works {
            return Ok(());
        }
        self.works = works;
        // Before the timer of this instant, so that nobody is free and then missing.
        self.count_missing(ctx)?;
        let first = self.first()?;
        let leave = !works && self.leave;
        ctx.send(first, FlowMessage::GroupWorks { works, leave })?;
        Ok(())
    }

    /// Writes what changed for each of them.
    fn write_notes(&mut self, ctx: &mut Context<'_, FlowMessage>) {
        for (number, person) in (0..).zip(&mut self.people) {
            let state = person.state(self.works);
            let at = person.job.map(|job| (job.station, job.task));
            if person.noted == Some((state, at)) {
                continue;
            }
            person.noted = Some((state, at));
            ctx.note(&FlowMessage::PersonState(PersonStateNote {
                person: number,
                state,
                at,
            }));
        }
    }
}

impl Component<FlowMessage> for Group {
    fn start(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.first.1 = Some(ctx.lookup(&self.first.0)?);
        if let Some((_, stream)) = &mut self.walk {
            *stream = Some(ctx.stream("walking_time")?);
        }
        if let Some(dispatcher) = &mut self.dispatcher {
            dispatcher.start(ctx)?;
        }
        if let Some(draws) = &mut self.by_chance {
            draws.start(self.people.len(), ctx)?;
        }
        self.count_missing(ctx)?;
        self.write_notes(ctx);
        self.schedule_presence(ctx)
    }

    fn handle(
        &mut self,
        d: Delivery<'_, FlowMessage>,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        match d.message {
            FlowMessage::PersonGoes {
                station,
                call,
                task,
                more,
            } => self.go((*station, *call, *task), *more, ctx)?,
            FlowMessage::WalkOver { person } => self.arrive(*person, ctx)?,
            FlowMessage::PeopleReturn { station, call } => {
                self.come_back(*station, *call, ctx)?;
            }
            // A planned stop is time off for people, whichever way it counts.
            FlowMessage::OffBegins | FlowMessage::StopBegins => self.work(false, ctx)?,
            FlowMessage::OffEnds | FlowMessage::StopEnds => self.work(true, ctx)?,
            FlowMessage::PeopleWanted { call, task } => {
                self.dispatcher(d.message)?
                    .wanted((d.from, *call), *task, ctx)?;
            }
            FlowMessage::PeopleReleased { call } => {
                self.dispatcher(d.message)?.released((d.from, *call), ctx)?;
            }
            FlowMessage::GroupWorks { works, leave } => {
                self.dispatcher(d.message)?
                    .group_works(d.from, (*works, *leave), ctx)?;
            }
            FlowMessage::PresenceDue => {
                self.count_missing(ctx)?;
                self.schedule_presence(ctx)?;
            }
            FlowMessage::PeopleThere { people, leave } => {
                self.dispatcher(d.message)?
                    .there(d.from, (*people, *leave), ctx)?;
            }
            FlowMessage::PeopleDue => self.dispatcher(d.message)?.give_out(ctx)?,
            message @ (FlowMessage::Failure
            | FlowMessage::Repaired
            | FlowMessage::CycleDone { .. }
            | FlowMessage::SetupDone
            | FlowMessage::StepDone
            | FlowMessage::Equipment(_)
            | FlowMessage::NextArrival
            | FlowMessage::Accept
            | FlowMessage::MachineState(_)
            | FlowMessage::SourceState(_)
            | FlowMessage::VariantName { .. }
            | FlowMessage::Status(_)
            | FlowMessage::OfferOf(_)
            | FlowMessage::Return(_)
            | FlowMessage::RouteDecision(_)
            | FlowMessage::DispatchDecision(_)
            | FlowMessage::InspectionDecision(_)
            | FlowMessage::EdgeCondition { .. }
            | FlowMessage::Pick
            | FlowMessage::CalendarTick
            | FlowMessage::CalendarState(_)
            | FlowMessage::ShiftName { .. }
            | FlowMessage::Changeover { .. }
            | FlowMessage::PlannedStopEdge { .. }
            | FlowMessage::PlannedStopName { .. }
            | FlowMessage::MaterialName { .. }
            | FlowMessage::Assembled { .. }
            | FlowMessage::Pieces { .. }
            | FlowMessage::OrderName { .. }
            | FlowMessage::Released { .. }
            | FlowMessage::CycleStarted { .. }
            | FlowMessage::TaktStarted
            | FlowMessage::StationReport(_)
            | FlowMessage::TaktOver
            | FlowMessage::ExitOpen { .. }
            | FlowMessage::Advance
            | FlowMessage::LineState(_)
            | FlowMessage::LineStop { .. }
            | FlowMessage::StopDue
            | FlowMessage::StopOver
            | FlowMessage::StationStopName { .. }
            | FlowMessage::StationStop { .. }
            | FlowMessage::PersonArrived { .. }
            | FlowMessage::PeopleLeft { .. }
            | FlowMessage::PersonState(_)
            | FlowMessage::AtStart { .. }
            | FlowMessage::SetupWanted { .. }
            | FlowMessage::SetupTogether(_)
            | FlowMessage::SetupOver
            | FlowMessage::StartWork
            | FlowMessage::Offer
            | FlowMessage::Withdraw
            | FlowMessage::Decline
            | FlowMessage::Arrive(_)) => return Err(unexpected(message)),
        }
        self.write_notes(ctx);
        Ok(())
    }

    fn check_invariants(&self) -> Result<(), Violation> {
        if let Some(on_a_task) = self
            .people
            .iter()
            .find(|person| person.noted != Some(person_note(person, self.works)))
        {
            return Err(Violation {
                invariant: "the trace says what each person does",
                detail: format!("{on_a_task:?}"),
            });
        }
        let marked = self.people.iter().filter(|person| person.missing).count();
        let missing = usize::from(self.missing);
        let others = self.people.iter().any(Person::is_free);
        if marked > missing || (marked < missing && others) {
            return Err(Violation {
                invariant: "as many people are missing as the model says, but for those who \
                            finish a task",
                detail: format!("{marked} of {missing}"),
            });
        }
        match &self.dispatcher {
            Some(dispatcher) => dispatcher.check_invariants(),
            None => Ok(()),
        }
    }
}

/// What a note says of `person`.
fn person_note(person: &Person, works: bool) -> (PersonState, Option<(ComponentId, StationTask)>) {
    (
        person.state(works),
        person.job.map(|job| (job.station, job.task)),
    )
}

/// A group, as the one who gives people out knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pool {
    group: Option<ComponentId>,
    people: u16,
    /// How many of them are there, in working time: the others are missing.
    there: u16,
    /// Those on a call.
    busy: u16,
    /// Whether it is their working time.
    works: bool,
}

impl Pool {
    /// How many can go to a task now.
    const fn free(&self) -> u16 {
        if self.works {
            self.there.saturating_sub(self.busy)
        } else {
            0
        }
    }

    /// How many are at work, free or not.
    const fn at_work(&self) -> u16 {
        if self.works { self.there } else { 0 }
    }
}

/// What a station has asked for. It has one task at a time, so one call.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Call {
    number: u32,
    task: StationTask,
    /// Since when it waits. A call whose people left keeps it.
    since: SimTime,
    /// How many of which group are on it; empty while it waits.
    given: Vec<(usize, u16)>,
}

/// How many of which group go to the call of a station.
type Gift = (ComponentId, Vec<(usize, u16)>);

/// Who gives out the people of all groups (ADR-0068 §2).
struct Dispatcher {
    plan: Arc<PeoplePlan>,
    pools: Vec<Pool>,
    /// The crews of each station, once started.
    crews: BTreeMap<ComponentId, BTreeMap<StationTask, Crew>>,
    calls: BTreeMap<ComponentId, Call>,
    /// Whether people are given out at the end of this instant.
    is_due: bool,
}

impl Dispatcher {
    fn new(plan: Arc<PeoplePlan>) -> Self {
        let pools = plan
            .groups
            .iter()
            .map(|group| Pool {
                group: None,
                people: group.people,
                there: group.people,
                busy: 0,
                works: !group.starts_off,
            })
            .collect();
        Self {
            plan,
            pools,
            crews: BTreeMap::new(),
            calls: BTreeMap::new(),
            is_due: false,
        }
    }

    fn start(&mut self, ctx: &Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        for (pool, group) in self.pools.iter_mut().zip(&self.plan.groups) {
            pool.group = Some(ctx.lookup(&group.id)?);
        }
        for (station, crews) in &self.plan.crews {
            self.crews.insert(ctx.lookup(station)?, crews.clone());
        }
        Ok(())
    }

    /// Something changed: people are given out once everything else of this instant is done.
    fn fall_due(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        if !self.is_due {
            self.is_due = true;
            ctx.schedule(SimDuration::ZERO, FlowMessage::PeopleDue)?;
        }
        Ok(())
    }

    fn wanted(
        &mut self,
        (station, number): (ComponentId, u32),
        task: StationTask,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let known = self
            .crews
            .get(&station)
            .is_some_and(|c| c.contains_key(&task));
        if !known || self.calls.contains_key(&station) {
            return Err(unexpected(&FlowMessage::PeopleWanted {
                call: number,
                task,
            }));
        }
        let call = Call {
            number,
            task,
            since: ctx.now(),
            given: Vec::new(),
        };
        self.calls.insert(station, call);
        self.fall_due(ctx)
    }

    fn released(
        &mut self,
        (station, number): (ComponentId, u32),
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let call = self.calls.remove(&station);
        let Some(call) = call.filter(|call| call.number == number) else {
            return Err(unexpected(&FlowMessage::PeopleReleased { call: number }));
        };
        self.take_back((station, number), &call.given, ctx)?;
        self.fall_due(ctx)
    }

    /// Those `given` to a call are free again.
    fn take_back(
        &mut self,
        (station, call): (ComponentId, u32),
        given: &[(usize, u16)],
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        for (place, people) in given {
            if let Some(pool) = self.pools.get_mut(*place) {
                pool.busy = pool.busy.saturating_sub(*people);
                if let Some(group) = pool.group {
                    ctx.send(group, FlowMessage::PeopleReturn { station, call })?;
                }
            }
        }
        Ok(())
    }

    /// Working time begins or ends for a group. If its people leave their tasks, those of
    /// other groups on the same task are free too, and the task waits for all it needs.
    fn group_works(
        &mut self,
        group: ComponentId,
        (works, leave): (bool, bool),
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let place = self.pools.iter().position(|pool| pool.group == Some(group));
        let Some((place, pool)) = place.and_then(|i| Some((i, self.pools.get_mut(i)?))) else {
            return Err(unexpected(&FlowMessage::GroupWorks { works, leave }));
        };
        pool.works = works;
        if leave {
            let mut left = Vec::new();
            for (station, call) in &mut self.calls {
                if call.given.iter().any(|(of, _)| *of == place) {
                    left.push((*station, call.number, std::mem::take(&mut call.given)));
                }
            }
            for (station, number, given) in left {
                ctx.send(station, FlowMessage::PeopleLeft { call: number })?;
                self.take_back((station, number), &given, ctx)?;
            }
        }
        self.fall_due(ctx)
    }

    /// How many of a group are there from now on. If those on a task beyond that number leave
    /// it, the task that came last loses its people first.
    fn there(
        &mut self,
        group: ComponentId,
        (people, leave): (u16, bool),
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let place = self.pools.iter().position(|pool| pool.group == Some(group));
        let Some((place, pool)) = place.and_then(|i| Some((i, self.pools.get_mut(i)?))) else {
            return Err(unexpected(&FlowMessage::PeopleThere { people, leave }));
        };
        pool.there = people;
        let mut too_many = if leave {
            pool.busy.saturating_sub(people)
        } else {
            0
        };
        let mut on_it: Vec<(SimTime, ComponentId, u16)> = Vec::new();
        for (station, call) in &self.calls {
            let of_group = call.given.iter().filter(|(of, _)| *of == place);
            let given = of_group.map(|(_, people)| *people).sum();
            if given > 0 {
                on_it.push((call.since, *station, given));
            }
        }
        on_it.sort_unstable();
        while too_many > 0
            && let Some((_, station, people)) = on_it.pop()
            && let Some(call) = self.calls.get_mut(&station)
        {
            let (number, given) = (call.number, std::mem::take(&mut call.given));
            ctx.send(station, FlowMessage::PeopleLeft { call: number })?;
            self.take_back((station, number), &given, ctx)?;
            too_many = too_many.saturating_sub(people);
        }
        self.fall_due(ctx)
    }

    /// Who goes where now: the call that has waited longest first, and of one instant the
    /// station written first. One that needs several and cannot have them yet keeps those
    /// who are free, if enough people are at work for it.
    fn choose(&self) -> Vec<Gift> {
        let mut waiting: Vec<(SimTime, ComponentId, &Crew)> = self
            .calls
            .iter()
            .filter(|(_, call)| call.given.is_empty())
            .filter_map(|(station, call)| {
                let crew = self.crews.get(station)?.get(&call.task)?;
                Some((call.since, *station, crew))
            })
            .collect();
        waiting.sort_by_key(|(since, station, _)| (*since, *station));
        let mut free: Vec<u16> = self.pools.iter().map(Pool::free).collect();
        let mut kept = BTreeSet::new();
        let mut gifts = Vec::new();
        for (_, station, crew) in waiting {
            let mut needs = crew.people;
            let mut given = Vec::new();
            for place in crew.groups.iter().filter(|place| !kept.contains(*place)) {
                let there = free.get(*place).copied().unwrap_or(0).min(needs);
                if there > 0 {
                    given.push((*place, there));
                    needs -= there;
                }
            }
            if needs == 0 {
                for (place, people) in &given {
                    if let Some(free) = free.get_mut(*place) {
                        *free -= people;
                    }
                }
                gifts.push((station, given));
                continue;
            }
            let at_work = |place: &usize| self.pools.get(*place).map_or(0, Pool::at_work);
            let enough: u32 = crew.groups.iter().map(|g| u32::from(at_work(g))).sum();
            if enough >= u32::from(crew.people) {
                kept.extend(crew.groups.iter().copied());
            }
        }
        gifts
    }

    /// Gives out the people who are free.
    fn give_out(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.is_due = false;
        let mut goes: Vec<(ComponentId, (ComponentId, u32, StationTask))> = Vec::new();
        for (station, given) in self.choose() {
            let Some(call) = self.calls.get_mut(&station) else {
                continue;
            };
            for (place, people) in &given {
                let Some(pool) = self.pools.get_mut(*place) else {
                    continue;
                };
                pool.busy += people;
                let Some(group) = pool.group else {
                    continue;
                };
                let ask = (station, call.number, call.task);
                goes.extend((0..*people).map(|_| (group, ask)));
            }
            call.given = given;
        }
        let mut goes = goes.into_iter();
        while let Some((group, (station, call, task))) = goes.next() {
            let one = FlowMessage::PersonGoes {
                station,
                call,
                task,
                more: goes.as_slice().iter().any(|(of, _)| *of == group),
            };
            ctx.send(group, one)?;
        }
        Ok(())
    }

    fn check_invariants(&self) -> Result<(), Violation> {
        // Counted in one go: it is done after each message, and there can be many calls.
        let mut given = vec![0_u32; self.pools.len()];
        for (of, people) in self.calls.values().flat_map(|call| &call.given) {
            if let Some(on_calls) = given.get_mut(*of) {
                *on_calls += u32::from(*people);
            }
        }
        for (place, (pool, on_calls)) in self.pools.iter().zip(given).enumerate() {
            if on_calls != u32::from(pool.busy) || pool.busy > pool.people {
                return Err(Violation {
                    invariant: "a person does one task at a time, and never more work than the \
                                group has",
                    detail: format!(
                        "group {place}: {on_calls} on tasks, {} counted, of {}",
                        pool.busy, pool.people
                    ),
                });
            }
        }
        if !self.is_due && !self.choose().is_empty() {
            return Err(Violation {
                invariant: "nobody is free while a task waits that they can do",
                detail: format!("{:?}", self.choose()),
            });
        }
        Ok(())
    }
}

fn unexpected(message: &FlowMessage) -> ComponentError {
    ComponentError::Unexpected {
        state: "a group of people",
        event: format!("{message:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::GroupPlan;

    /// Only a bug of the engine can bring it about, so no model does.
    #[test]
    fn a_person_on_two_tasks_is_a_violation() {
        let group = |id: &str| GroupPlan {
            id: id.to_owned(),
            people: 2,
            starts_off: false,
        };
        let mut gives = Dispatcher::new(Arc::new(PeoplePlan {
            groups: vec![group("setters"), group("fitters")],
            crews: BTreeMap::new(),
        }));
        for station in 0..2 {
            let call = Call {
                number: 0,
                task: StationTask::Cycle,
                since: SimTime::START,
                given: vec![(1, 1)],
            };
            gives.calls.insert(ComponentId::from_index(station), call);
        }
        gives.pools[1].busy = 1;
        let violation = gives.check_invariants().unwrap_err();
        assert_eq!(violation.detail, "group 1: 2 on tasks, 1 counted, of 2");
        gives.pools[1].busy = 2;
        assert_eq!(gives.check_invariants(), Ok(()));
        gives.pools[1].people = 1;
        gives.check_invariants().unwrap_err();
    }
}

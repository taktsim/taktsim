//! Equipment: things in limited number that stations share, such as pallets, fixtures or a
//! gripper (ADR-0069), and who gives them out.
//!
//! The first Equipment of a model gives out the pieces of all of them: a station may need
//! two kinds at once, and only one place that knows what is free everywhere can give both
//! or neither. How a station asks is in `kit`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use taktsim_core::random::{DurationDistribution, Stream};
use taktsim_core::{Component, ComponentError, ComponentId, Context, Delivery, ItemId, Violation};
use taktsim_model::{
    ComponentParams, Decode, Decoder, Distribution, Encode, Fields, Json, Node, Schemas, Value,
};
use taktsim_units::{SimDuration, SimTime};

use crate::clock;
use crate::equipment_message::{EquipmentMessage, PieceStateNote};
use crate::flow::{Flow, FlowShared, StationFacts, StatusFact};
use crate::kit::{EquipmentPlan, StationKit};
use crate::machine::sampler;
use crate::message::FlowMessage;
use crate::params::draws;
use crate::run::{BuildError, ClockEnd, ComponentType, Creation, Ports, Wiring};
use crate::state::PieceState;

/// The most pieces of one Equipment.
const MAX_PIECES: u16 = Equipment::MAX_COUNT;

/// How many pieces there are: from 1 to [`MAX_PIECES`].
struct Pieces(u16);

impl Decode for Pieces {
    const EXPECTED: &'static str = "a whole number of pieces from 1 to 10000, such as `4`";
    const EXAMPLE: &'static str = "4";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Int(number) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if let Ok(pieces @ 1..=MAX_PIECES) = u16::try_from(*number) {
            return Some(Self(pieces));
        }
        cx.not_allowed(
            node,
            number.to_string(),
            "from 1 to 10000 pieces",
            Self::EXAMPLE,
        );
        None
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas
            .of::<u64>()
            .with("minimum", &1_u32)
            .with("maximum", &u32::from(MAX_PIECES))
    }
}

/// The time until a piece can be used again.
struct ReturnTime(Distribution);

impl Decode for ReturnTime {
    const EXPECTED: &'static str = Distribution::EXPECTED;
    const EXAMPLE: &'static str = "2min";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        Distribution::decode(node, cx).map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<Distribution>().with(
            "description",
            &"The time from when a piece is given back until a station can have it again: its \
              way back, or being cleaned. Drawn for each time. A bare duration is a constant. \
              Absent: no time.",
        )
    }
}

/// `type: Equipment`: things in limited number that stations share, such as pallets,
/// fixtures or a gripper. `count`, how many there are, and `return_time`, how long a piece is
/// away once it is given back, default none. Who needs them is written at the station:
/// `uses` for the time of a cycle, `attaches` and `releases` for a unit that keeps a piece
/// over several stations.
///
/// ```
/// use taktsim_components::Equipment;
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///      components:\n\
///      - {id: source, type: Source}\n\
///      - {id: pallets, type: Equipment, count: 4, return_time: 1min}\n\
///      - {id: load, type: Machine, cycle_time: 1min, attaches: pallets}\n\
///      - {id: mill, type: Machine, cycle_time: 3min, releases: pallets}\n\
///      - {id: sink, type: Sink}\n\
///      flow: [[source, load, mill, sink]]\n",
///     Format::Yaml,
/// )?;
/// let pallets = model.document().components()[1].params::<Equipment>();
/// assert_eq!(pallets.map(Equipment::count), Some(4));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Equipment {
    count: u16,
    return_time: Option<Distribution>,
}

impl Equipment {
    /// The most pieces that a `count` can say.
    ///
    /// ```
    /// assert_eq!(taktsim_components::Equipment::MAX_COUNT, 10_000);
    /// ```
    pub const MAX_COUNT: u16 = 10_000;

    /// How many pieces there are.
    ///
    /// ```
    /// # use taktsim_components::Equipment;
    /// # use taktsim_model::{Format, Loader};
    /// # let registry = taktsim_components::standard()?;
    /// # let model = Loader::new(registry.catalog()).load_str(
    /// #     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
    /// #      components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink},\n\
    /// #      {id: gripper, type: Equipment, count: 1}]\nflow: [[source, sink]]\n",
    /// #     Format::Yaml,
    /// # )?;
    /// let gripper = model.document().components()[2].params::<Equipment>();
    /// assert_eq!(gripper.map(Equipment::count), Some(1));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn count(&self) -> u16 {
        self.count
    }

    /// Whether a piece that is given back is away for any time.
    pub(crate) fn is_ever_away(&self) -> bool {
        self.return_time
            .is_some_and(|time| time != Distribution::Constant(SimDuration::ZERO))
    }
}

impl Encode for Equipment {
    fn encode(&self) -> Json {
        Json::object([("count", Json::from(u64::from(self.count)))])
            .with_optional("return_time", self.return_time.as_ref())
    }
}

impl ComponentParams for Equipment {
    const TYPE: &'static str = "Equipment";
    const EXAMPLE: &'static str = "{id: pallets, type: Equipment, count: 4, return_time: 1min}";

    fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let count = fields.required::<Pieces>("count");
        let return_time = fields.optional::<ReturnTime>("return_time");
        fields.describe_key(
            "count",
            "How many pieces there are, all alike. It is on no edge of `flow`: the stations \
             name it, in `uses`, `attaches` and `releases`.",
        );
        Some(Self {
            count: count?.0,
            return_time: return_time?.map(|time| time.0),
        })
    }
}

impl ComponentType<Flow> for Equipment {
    const PORTS: Ports = Ports::None;
    const STATES: &'static [&'static str] = &PieceState::NAMES;
    const CREATION: Creation = Creation::Never;
    const SUMMARY: &'static [&'static str] = &["count", "return_time"];

    /// It holds no parts: they hold it.
    fn places(&self) -> u32 {
        0
    }

    fn draws_random(&self) -> bool {
        let Self {
            count: _,
            return_time,
        } = self;
        return_time.as_ref().is_some_and(draws)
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
        let plan = wiring.shared().equipment().cloned().unwrap_or_default();
        let first = plan.kinds.first().map_or("", |kind| kind.id.as_str());
        let away = self.return_time.as_ref();
        Ok(Box::new(Pool {
            first: (first.to_owned(), None),
            count: self.count,
            free: (0..self.count).collect(),
            held: BTreeMap::new(),
            back: BTreeSet::new(),
            away: away
                .map(|time| sampler(time, wiring.path()))
                .transpose()?
                .map(|time| (time, None)),
            dispatcher: (first == wiring.id()).then(|| Dispatcher::new(plan)),
            clock_end: wiring.clock_end().clone(),
        }))
    }
}

/// An Equipment at run time.
struct Pool {
    /// The first Equipment of the model, by name and once started.
    first: (String, Option<ComponentId>),
    count: u16,
    /// The pieces a station can have, by number.
    free: BTreeSet<u16>,
    /// The pieces of each unit that has some: never none.
    held: BTreeMap<ItemId, Vec<u16>>,
    /// The pieces on their way back.
    back: BTreeSet<u16>,
    /// How long that takes, with the stream `return_time` once started.
    away: Option<(DurationDistribution, Option<Stream>)>,
    /// Exactly the first Equipment of the model has it.
    dispatcher: Option<Dispatcher>,
    clock_end: ClockEnd,
}

impl Pool {
    /// Who gives the pieces out, if this one does; `message` is for them alone.
    fn dispatcher(&mut self, message: &FlowMessage) -> Result<&mut Dispatcher, ComponentError> {
        self.dispatcher.as_mut().ok_or_else(|| unexpected(message))
    }

    /// A free piece, the first by number, goes to `unit`.
    fn go(
        &mut self,
        unit: ItemId,
        message: &FlowMessage,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let piece = self.free.pop_first().ok_or_else(|| unexpected(message))?;
        self.held.entry(unit).or_default().push(piece);
        note(piece, PieceState::Held, Some(unit), ctx);
        Ok(())
    }

    /// `unit` gives one of its pieces back.
    fn give_back(
        &mut self,
        unit: ItemId,
        message: &FlowMessage,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let pieces = self.held.get_mut(&unit);
        let Some(piece) = pieces.and_then(Vec::pop) else {
            return Err(unexpected(message));
        };
        if self.held.get(&unit).is_some_and(Vec::is_empty) {
            self.held.remove(&unit);
        }
        let after = match &mut self.away {
            Some((time, Some(stream))) => clock::draw(time, stream)?,
            Some((_, None)) | None => Some(SimDuration::ZERO),
        };
        if after == Some(SimDuration::ZERO) {
            return self.is_free(piece, ctx);
        }
        self.back.insert(piece);
        note(piece, PieceState::Returning, None, ctx);
        clock::schedule(
            after,
            FlowMessage::Equipment(EquipmentMessage::ReturnOver { piece }),
            &self.clock_end,
            ctx,
        )?;
        Ok(())
    }

    /// `piece` can be given out again.
    fn is_free(
        &mut self,
        piece: u16,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        self.free.insert(piece);
        note(piece, PieceState::Free, None, ctx);
        let Some(first) = self.first.1 else {
            return Err(ComponentError::Unexpected {
                state: "not started",
                event: "a piece that is free again".to_owned(),
            });
        };
        ctx.send(first, FlowMessage::Equipment(EquipmentMessage::Freed))?;
        Ok(())
    }

    /// What `from` had, `to` has now.
    fn pass_on(&mut self, from: ItemId, to: ItemId, ctx: &mut Context<'_, FlowMessage>) {
        for piece in self.held.remove(&from).unwrap_or_default() {
            self.held.entry(to).or_default().push(piece);
            note(piece, PieceState::Held, Some(to), ctx);
        }
    }

    /// What a station or another Equipment tells this one.
    fn equipment(
        &mut self,
        d: &Delivery<'_, FlowMessage>,
        message: &EquipmentMessage,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        match message {
            EquipmentMessage::Goes { unit } => self.go(*unit, d.message, ctx)?,
            EquipmentMessage::Comes { unit } => self.give_back(*unit, d.message, ctx)?,
            EquipmentMessage::Move { from, to } => self.pass_on(*from, *to, ctx),
            EquipmentMessage::ReturnOver { piece } => {
                if !self.back.remove(piece) {
                    return Err(unexpected(d.message));
                }
                self.is_free(*piece, ctx)?;
            }
            EquipmentMessage::Wanted { call, unit } => {
                self.dispatcher(d.message)?
                    .wanted((d.from, *call), *unit, ctx)?;
            }
            EquipmentMessage::NotWanted { call } => {
                self.dispatcher(d.message)?
                    .not_wanted((d.from, *call), ctx)?;
            }
            EquipmentMessage::WorkOver { unit, gone } => {
                self.dispatcher(d.message)?
                    .work_over(d.from, (*unit, *gone), ctx)?;
            }
            EquipmentMessage::PartOf { part, unit } => {
                self.dispatcher(d.message)?.part_of(*part, *unit, ctx)?;
            }
            EquipmentMessage::HasAtStart {
                unit,
                kind,
                only_here,
            } => {
                let holds = Holds {
                    kind: usize::from(*kind),
                    only_at: only_here.then_some(d.from),
                };
                self.dispatcher(d.message)?
                    .has_at_start(*unit, holds, d.message, ctx)?;
            }
            EquipmentMessage::Freed => self.dispatcher(d.message)?.one_free(d.from, ctx)?,
            EquipmentMessage::Due => self.dispatcher(d.message)?.give_out(ctx)?,
            EquipmentMessage::Given { .. } | EquipmentMessage::State(_) => {
                return Err(unexpected(d.message));
            }
        }
        Ok(())
    }
}

/// Writes what `piece` does now, and which unit has it.
fn note(piece: u16, state: PieceState, unit: Option<ItemId>, ctx: &mut Context<'_, FlowMessage>) {
    ctx.note(&FlowMessage::Equipment(EquipmentMessage::State(
        PieceStateNote { piece, state, unit },
    )));
}

impl Component<FlowMessage> for Pool {
    fn start(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.first.1 = Some(ctx.lookup(&self.first.0)?);
        if let Some((_, stream)) = &mut self.away {
            *stream = Some(ctx.stream("return_time")?);
        }
        if let Some(dispatcher) = &mut self.dispatcher {
            dispatcher.start(ctx)?;
        }
        for piece in &self.free {
            note(*piece, PieceState::Free, None, ctx);
        }
        Ok(())
    }

    fn handle(
        &mut self,
        d: Delivery<'_, FlowMessage>,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        match d.message {
            FlowMessage::Equipment(message) => self.equipment(&d, message, ctx),
            message @ (FlowMessage::Failure
            | FlowMessage::Repaired
            | FlowMessage::CycleDone { .. }
            | FlowMessage::SetupDone
            | FlowMessage::StepDone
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
            | FlowMessage::SetupWanted { .. }
            | FlowMessage::SetupTogether(_)
            | FlowMessage::SetupOver
            | FlowMessage::StartWork
            | FlowMessage::Offer
            | FlowMessage::Withdraw
            | FlowMessage::Decline
            | FlowMessage::Arrive(_)
            | FlowMessage::PeopleWanted { .. }
            | FlowMessage::PeopleReleased { .. }
            | FlowMessage::PeopleDue
            | FlowMessage::PersonGoes { .. }
            | FlowMessage::PeopleReturn { .. }
            | FlowMessage::WalkOver { .. }
            | FlowMessage::GroupWorks { .. }
            | FlowMessage::PresenceDue
            | FlowMessage::PeopleThere { .. }
            | FlowMessage::AtStart { .. }
            | FlowMessage::OffBegins
            | FlowMessage::OffEnds
            | FlowMessage::StopBegins
            | FlowMessage::StopEnds) => Err(unexpected(message)),
        }
    }

    fn check_invariants(&self) -> Result<(), Violation> {
        let held: usize = self.held.values().map(Vec::len).sum();
        let all = held + self.free.len() + self.back.len();
        if all != usize::from(self.count) {
            return Err(Violation {
                invariant: "pieces held + free + on their way back = `count`",
                detail: format!(
                    "{held} held, {} free, {} on their way back, of {}",
                    self.free.len(),
                    self.back.len(),
                    self.count
                ),
            });
        }
        match &self.dispatcher {
            Some(dispatcher) => dispatcher.check_invariants(),
            None => Ok(()),
        }
    }
}

/// What a station has asked for, for the unit in its cycle.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Call {
    number: u32,
    unit: ItemId,
    since: SimTime,
    /// What the unit was given by this call; `None` while it waits.
    given: Option<Vec<usize>>,
}

/// A piece that a unit has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Holds {
    /// Of which kind, by its place in [`EquipmentPlan::kinds`].
    kind: usize,
    /// The station that uses it for this cycle alone; `None` for one that stays with the
    /// unit.
    only_at: Option<ComponentId>,
}

/// What the one that gives out knows of a kind.
#[derive(Debug, Clone, Copy)]
struct Stock {
    /// Its Equipment, once started.
    pool: Option<ComponentId>,
    /// How many of its pieces are free.
    free: u16,
    /// How many were given back and are not free yet.
    back: u16,
}

/// Who gives out the pieces of all Equipment (ADR-0069 §2).
struct Dispatcher {
    plan: Arc<EquipmentPlan>,
    /// Each kind.
    kinds: Vec<Stock>,
    /// What each station needs and gives back, once started.
    stations: BTreeMap<ComponentId, StationKit>,
    calls: BTreeMap<ComponentId, Call>,
    /// What each unit has: never nothing.
    held: BTreeMap<ItemId, Vec<Holds>>,
    /// Whether pieces are given out at the end of this instant.
    is_due: bool,
}

impl Dispatcher {
    fn new(plan: Arc<EquipmentPlan>) -> Self {
        Self {
            kinds: plan
                .kinds
                .iter()
                .map(|kind| Stock {
                    pool: None,
                    free: kind.count,
                    back: 0,
                })
                .collect(),
            plan,
            stations: BTreeMap::new(),
            calls: BTreeMap::new(),
            held: BTreeMap::new(),
            is_due: false,
        }
    }

    fn start(&mut self, ctx: &Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        for (kind, planned) in self.kinds.iter_mut().zip(&self.plan.kinds) {
            kind.pool = Some(ctx.lookup(&planned.id)?);
        }
        for (station, kit) in &self.plan.stations {
            self.stations.insert(ctx.lookup(station)?, *kit);
        }
        Ok(())
    }

    /// Something changed: pieces are given out once everything else of this instant is
    /// done.
    fn fall_due(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        if !self.is_due {
            self.is_due = true;
            ctx.schedule(
                SimDuration::ZERO,
                FlowMessage::Equipment(EquipmentMessage::Due),
            )?;
        }
        Ok(())
    }

    /// Tells the pool of `kind`.
    fn tell(
        &self,
        kind: usize,
        message: EquipmentMessage,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        if let Some(pool) = self.kinds.get(kind).and_then(|kind| kind.pool) {
            ctx.send(pool, FlowMessage::Equipment(message))?;
        }
        Ok(())
    }

    /// `unit` has a piece as the run starts: one of those that are free then.
    fn has_at_start(
        &mut self,
        unit: ItemId,
        holds: Holds,
        message: &FlowMessage,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let stock = self.kinds.get_mut(holds.kind);
        let Some(stock) = stock.filter(|stock| stock.free > 0) else {
            return Err(unexpected(message));
        };
        stock.free -= 1;
        self.held.entry(unit).or_default().push(holds);
        self.tell(holds.kind, EquipmentMessage::Goes { unit }, ctx)
    }

    fn wanted(
        &mut self,
        (station, number): (ComponentId, u32),
        unit: ItemId,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let waits = self
            .calls
            .get(&station)
            .is_some_and(|call| call.given.is_none());
        if waits || !self.stations.contains_key(&station) {
            return Err(unexpected(&FlowMessage::Equipment(
                EquipmentMessage::Wanted { call: number, unit },
            )));
        }
        let call = Call {
            number,
            unit,
            since: ctx.now(),
            given: None,
        };
        self.calls.insert(station, call);
        self.fall_due(ctx)
    }

    /// The station cannot go on with its cycle now and asks anew later. What it was given at
    /// this very instant, before it could say so, comes back.
    fn not_wanted(
        &mut self,
        (station, number): (ComponentId, u32),
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let call = self.calls.remove(&station);
        let Some(call) = call.filter(|call| call.number == number) else {
            return Err(unexpected(&FlowMessage::Equipment(
                EquipmentMessage::NotWanted { call: number },
            )));
        };
        let mut given = call.given.unwrap_or_default();
        self.take_back(
            call.unit,
            |holds| {
                let place = given.iter().position(|kind| *kind == holds.kind);
                place.map(|place| given.remove(place)).is_some()
            },
            ctx,
        )
    }

    /// The cycle of `unit` at `station` is over: what the station used for it is given
    /// back, and what it releases; all, if the unit is `gone`.
    fn work_over(
        &mut self,
        station: ComponentId,
        (unit, gone): (ItemId, bool),
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        self.calls.remove(&station);
        let releases = self.stations.get(&station).and_then(|kit| kit.releases);
        self.take_back(
            unit,
            |holds| gone || holds.only_at == Some(station) || Some(holds.kind) == releases,
            ctx,
        )
    }

    /// `unit` gives back what `which` says of what it has.
    fn take_back(
        &mut self,
        unit: ItemId,
        mut which: impl FnMut(&Holds) -> bool,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let (back, kept): (Vec<Holds>, Vec<Holds>) = self
            .held
            .remove(&unit)
            .unwrap_or_default()
            .into_iter()
            .partition(|holds| which(holds));
        if !kept.is_empty() {
            self.held.insert(unit, kept);
        }
        for holds in back {
            if let Some(kind) = self.kinds.get_mut(holds.kind) {
                kind.back = kind.back.saturating_add(1);
            }
            self.tell(holds.kind, EquipmentMessage::Comes { unit }, ctx)?;
        }
        Ok(())
    }

    /// An Assembly has made `unit` of `part`, among others: it has now what the part had.
    fn part_of(
        &mut self,
        part: ItemId,
        unit: ItemId,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let Some(held) = self.held.remove(&part) else {
            return Ok(());
        };
        let kinds: BTreeSet<usize> = held.iter().map(|holds| holds.kind).collect();
        self.held.entry(unit).or_default().extend(held);
        for kind in kinds {
            let moves = EquipmentMessage::Move {
                from: part,
                to: unit,
            };
            self.tell(kind, moves, ctx)?;
        }
        Ok(())
    }

    /// One more piece of `pool` can be given out.
    fn one_free(
        &mut self,
        pool: ComponentId,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let kind = self
            .kinds
            .iter_mut()
            .find(|kind| kind.pool == Some(pool) && kind.back > 0);
        let Some(kind) = kind else {
            return Err(unexpected(&FlowMessage::Equipment(EquipmentMessage::Freed)));
        };
        kind.back -= 1;
        kind.free += 1;
        self.fall_due(ctx)
    }

    /// What `station` still needs for `unit`: a unit that has a piece of a kind needs no
    /// second one.
    fn missing(&self, station: ComponentId, unit: ItemId) -> Vec<Holds> {
        let Some(kit) = self.stations.get(&station) else {
            return Vec::new();
        };
        let has = self.held.get(&unit).map_or(&[][..], Vec::as_slice);
        kit.needs(station)
            .into_iter()
            .flatten()
            .map(|(kind, only_at)| Holds { kind, only_at })
            .filter(|needs| has.iter().all(|holds| holds.kind != needs.kind))
            .collect()
    }

    /// Who gets what now: the call that has waited longest first, and of one instant the
    /// station written first. One that cannot have all it needs gets nothing and keeps
    /// nothing from the others: what it waits for may come back only once they go on.
    fn choose(&self) -> Vec<(ComponentId, Vec<Holds>)> {
        let mut waiting: Vec<(SimTime, ComponentId, ItemId)> = self
            .calls
            .iter()
            .filter(|(_, call)| call.given.is_none())
            .map(|(station, call)| (call.since, *station, call.unit))
            .collect();
        waiting.sort_unstable();
        let mut free: Vec<u16> = self.kinds.iter().map(|kind| kind.free).collect();
        let mut gifts = Vec::new();
        for (_, station, unit) in waiting {
            let needs = self.missing(station, unit);
            // The kinds a station needs differ, so one of each is enough.
            let all_there = needs
                .iter()
                .all(|needs| free.get(needs.kind).is_some_and(|free| *free > 0));
            if !all_there {
                continue;
            }
            for needs in &needs {
                if let Some(free) = free.get_mut(needs.kind) {
                    *free -= 1;
                }
            }
            gifts.push((station, needs));
        }
        gifts
    }

    /// Gives out what is free.
    fn give_out(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.is_due = false;
        for (station, gift) in self.choose() {
            let Some(call) = self.calls.get_mut(&station) else {
                continue;
            };
            call.given = Some(gift.iter().map(|holds| holds.kind).collect());
            let (unit, number) = (call.unit, call.number);
            for holds in gift {
                if let Some(kind) = self.kinds.get_mut(holds.kind) {
                    kind.free = kind.free.saturating_sub(1);
                }
                self.held.entry(unit).or_default().push(holds);
                self.tell(holds.kind, EquipmentMessage::Goes { unit }, ctx)?;
            }
            ctx.send(
                station,
                FlowMessage::Equipment(EquipmentMessage::Given { call: number }),
            )?;
        }
        Ok(())
    }

    fn check_invariants(&self) -> Result<(), Violation> {
        // Counted in one go: it is done after each message, and there can be many pieces.
        let mut given_out = vec![0_usize; self.kinds.len()];
        for holds in self.held.values().flatten() {
            if let Some(held) = given_out.get_mut(holds.kind) {
                *held += 1;
            }
        }
        for ((stock, kind), held) in self.kinds.iter().zip(&self.plan.kinds).zip(given_out) {
            let (free, back) = (stock.free, stock.back);
            if held + usize::from(free) + usize::from(back) != usize::from(kind.count) {
                return Err(Violation {
                    invariant: "pieces given out + free + given back = `count`",
                    detail: format!(
                        "`{}`: {held} given out, {free} free, {back} given back, of {}",
                        kind.id, kind.count
                    ),
                });
            }
        }
        if !self.is_due && !self.choose().is_empty() {
            return Err(Violation {
                invariant: "no station waits for equipment that is free",
                detail: format!("{:?}", self.choose()),
            });
        }
        Ok(())
    }
}

fn unexpected(message: &FlowMessage) -> ComponentError {
    ComponentError::Unexpected {
        state: "equipment",
        event: format!("{message:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::KindPlan;

    /// Only a bug of the engine can bring it about, so no model does.
    #[test]
    fn a_piece_too_many_or_too_few_is_a_violation() {
        let kind = |id: &str| KindPlan {
            id: id.to_owned(),
            count: 3,
        };
        let mut gives = Dispatcher::new(Arc::new(EquipmentPlan {
            kinds: vec![kind("pallets"), kind("grippers")],
            stations: BTreeMap::new(),
        }));
        let gripper = Holds {
            kind: 1,
            only_at: None,
        };
        gives.held.insert(ItemId::from_raw(7), vec![gripper]);
        let violation = gives.check_invariants().unwrap_err();
        assert_eq!(
            violation.detail,
            "`grippers`: 1 given out, 3 free, 0 given back, of 3"
        );
        gives.kinds[1].free = 2;
        assert_eq!(gives.check_invariants(), Ok(()));
        gives.kinds[1].free = 1;
        gives.check_invariants().unwrap_err();
    }
}

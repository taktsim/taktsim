//! Buffer: places between stations, with a discipline (spec §4, ADR-0022 §7).

use std::collections::BTreeMap;
use std::sync::Arc;

use taktsim_core::{
    Component, ComponentError, ComponentId, Context, Delivery, ItemId, Ledger, Violation,
};
use taktsim_model::{
    ComponentParams, Decode, Decoder, Encode, Fields, Json, LoadErrorKind, Location, Node, Schemas,
};
use taktsim_units::{Count, SimTime};

use crate::dispatch::MAX_LISTED;
use crate::fill::{Placed, Stated};
use crate::flow::{Flow, FlowShared, StationFacts, StatusFact};
use crate::kept::{Entry, KeptMap};
use crate::line::InLine;
use crate::message::{
    DispatchCandidate, DispatchDecision, FlowMessage, ItemAttrs, Rest, StationUnit,
};
use crate::params::Places;
use crate::port::{Asking, Inlet, Outlet, TargetView};
use crate::route::Part;
use crate::run::{BuildError, ComponentType, Creation, Wiring};

/// Which part a Buffer gives when a place opens downstream. It chooses when an
/// `Accept` arrives, not when it offers. The order is entry into this buffer,
/// never `ItemId`: an id follows creation, and parts overtake.
///
/// ```
/// use taktsim_components::Discipline;
///
/// assert_eq!(Discipline::Priority.as_str(), "priority");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Discipline {
    /// First into this buffer.
    Fifo,
    /// Last into this buffer.
    Lifo,
    /// Highest priority, then first into this buffer.
    Priority,
}

impl Discipline {
    /// The word in a model.
    ///
    /// ```
    /// assert_eq!(taktsim_components::Discipline::Fifo.as_str(), "fifo");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fifo => "fifo",
            Self::Lifo => "lifo",
            Self::Priority => "priority",
        }
    }
}

impl Encode for Discipline {
    fn encode(&self) -> Json {
        self.as_str().into()
    }
}

impl Decode for Discipline {
    const EXPECTED: &'static str = "fifo, lifo or priority";
    const EXAMPLE: &'static str = "fifo";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let text = crate::params::text(node, cx, Self::EXAMPLE)?;
        let words = [Self::Fifo, Self::Lifo, Self::Priority];
        if let Some(discipline) = words.into_iter().find(|d| d.as_str() == text) {
            return Some(discipline);
        }
        let kind = LoadErrorKind::UnknownValue {
            what: "discipline",
            suggestion: None,
            found: text,
            allowed: words.iter().map(|d| d.as_str().to_owned()).collect(),
        };
        cx.error(node.start(), kind);
        None
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            (
                "enum",
                Json::Array(vec!["fifo".into(), "lifo".into(), "priority".into()]),
            ),
            (
                "description",
                Json::from(
                    "Which part leaves first: first into the buffer, last into it, or highest \
                     priority, then first into it. Default fifo.",
                ),
            ),
        ])
    }
}

/// `type: Buffer`: `capacity`, required and above zero, and `discipline`,
/// default `fifo`.
///
/// ```
/// use taktsim_components::Buffer;
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
///      components:\n\
///      - {id: source, type: Source, interarrival: 1min}\n\
///      - {id: buf1, type: Buffer, capacity: 20 parts, discipline: lifo}\n\
///      - {id: sink, type: Sink}\n\
///      flow: [[source, buf1, sink]]\n",
///     Format::Yaml,
/// )?;
/// assert!(model.document().components()[1].params::<Buffer>().is_some());
/// assert!(model.canonical_json().contains(r#""discipline":"lifo""#));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Buffer {
    capacity: Count,
    /// Where `capacity` is written; not part of the model.
    capacity_at: Location,
    discipline: Option<Discipline>,
}

impl Buffer {
    /// Its places, and where `capacity` is written.
    pub(crate) const fn capacity(&self) -> (Count, Location) {
        (self.capacity, self.capacity_at)
    }
}

impl Encode for Buffer {
    fn encode(&self) -> Json {
        Json::object([])
            .with("capacity", &self.capacity)
            .with_optional("discipline", self.discipline.as_ref())
    }
}

impl ComponentParams for Buffer {
    const TYPE: &'static str = "Buffer";
    const EXAMPLE: &'static str = "{id: buf1, type: Buffer, capacity: 20 parts}";

    fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let capacity = fields.required::<Places>("capacity");
        let discipline = fields.optional("discipline");
        let Places(capacity, capacity_at) = capacity?;
        Some(Self {
            capacity,
            capacity_at,
            discipline: discipline?,
        })
    }
}

impl ComponentType<Flow> for Buffer {
    /// A Buffer has no state; its fill says everything (ADR-0022 §5).
    const STATES: &'static [&'static str] = &[];
    const CREATION: Creation = Creation::Never;
    const HOLD_FEWER: Option<&'static str> = Some("capacity: 100 parts");
    const SUMMARY: &'static [&'static str] = &["capacity", "discipline"];

    /// It does no work.
    fn places(&self) -> u32 {
        1
    }

    fn draws_random(&self) -> bool {
        let Self {
            capacity: _,
            capacity_at: _,
            discipline: _,
        } = self;
        false
    }

    fn facts(&self) -> StationFacts {
        StationFacts {
            routes: true,
            status: StatusFact::Reports,
            places: Some(self.capacity.get()),
            ..StationFacts::default()
        }
    }

    fn build(
        &self,
        wiring: &Wiring<'_, FlowShared>,
    ) -> Result<Box<dyn Component<FlowMessage>>, BuildError> {
        let shared = wiring.shared();
        Ok(Box::new(BufferBehaviour {
            capacity: self.capacity.get(),
            discipline: self.discipline.unwrap_or(Discipline::Fifo),
            downstream: wiring.downstream().to_vec(),
            inlet: Inlet::new(None, shared.subscribers(wiring.id())),
            outlet: Outlet::new(shared.route_table(wiring.id())),
            parts: KeptMap::default(),
            entered: 0,
            ledger: Ledger::new(),
            line: InLine::of(shared, wiring.id()),
            fill: shared.fill(wiring.id()).cloned(),
        }))
    }
}

/// A Buffer at run time.
#[derive(Debug)]
struct BufferBehaviour {
    capacity: u64,
    discipline: Discipline,
    downstream: Vec<String>,
    inlet: Inlet,
    outlet: Outlet,
    /// The parts, in the order they leave, each with its number in entry order.
    parts: KeptMap<(u16, u64), (Part, u64)>,
    /// How many parts entered: the entry order.
    entered: u64,
    /// What `parts` took in and let go of, for the engine's check (ADR-0029).
    ledger: Ledger,
    /// What it tells its Line, inside one that changes over together (ADR-0058 §2).
    line: Option<Box<InLine>>,
    /// The units that are there when the run starts, until it does (ADR-0076).
    fill: Option<Arc<Stated>>,
}

impl Entry<(u16, u64)> for (Part, u64) {
    fn item(_: &(u16, u64), (part, _): &Self) -> ItemId {
        part.item
    }
}

impl BufferBehaviour {
    /// The place in the leaving order of the part entering as number `entry`.
    fn order(&self, attrs: ItemAttrs, entry: u64) -> (u16, u64) {
        match self.discipline {
            Discipline::Fifo => (0, entry),
            Discipline::Lifo => (0, u64::MAX - entry),
            Discipline::Priority => (u16::from(u8::MAX - attrs.priority), entry),
        }
    }

    /// Free places.
    fn free(&self) -> u64 {
        self.capacity
            .saturating_sub(self.fill() + self.inlet.reserved())
    }

    fn fill(&self) -> u64 {
        self.parts.len() as u64
    }

    /// `item` takes its place, or goes back into a loop at once.
    fn enters(
        &mut self,
        item: ItemId,
        attrs: ItemAttrs,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let route = self.outlet.route(attrs)?;
        if let Some((position, to)) = self.outlet.returns_to(route) {
            // A way back into a loop never waits (ADR-0023 §8).
            self.outlet.leaving(route, position, item, ctx);
            ctx.transfer(item, to, FlowMessage::Return(attrs))?;
            return Ok(());
        }
        let order = self.order(attrs, self.entered);
        let part = Part {
            item,
            attrs,
            since: ctx.now(),
            route,
        };
        self.parts
            .insert(order, (part, self.entered), &mut self.ledger);
        self.entered += 1;
        Ok(())
    }

    /// Takes what is waiting and offers what it has, or withdraws.
    fn settle(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.inlet.accept(self.free(), ctx)?;
        if self.outlet.is_routed() {
            let (outlet, parts) = (&mut self.outlet, &self.parts);
            outlet.settle_routed(ctx, |asking| {
                best_unit(parts, asking).map(|part| (part.offered(), part.item.as_u64()))
            })?;
        } else if self.parts.is_empty() {
            self.outlet.withdraw(ctx)?;
        } else {
            self.outlet.offer(ctx)?;
        }
        if let Some(line) = &mut self.line {
            let unit = if self.parts.is_empty() {
                StationUnit::None
            } else {
                StationUnit::Unfinished
            };
            line.report((unit, false, Rest::Working), false, ctx)?;
        }
        if self.inlet.is_plain() {
            return Ok(());
        }
        let view = TargetView {
            room: self.free() > 0,
            units: self.fill(),
            running: 0,
            worked: 0,
            follows: None,
        };
        self.inlet.end_event(view, ctx)
    }

    /// What an `Accept` from the target at `position` gets: the first part, or the
    /// first meant for that target when routed, or the best by that target's rule,
    /// which replaces this buffer's discipline while it is declared (ADR-0023 §6).
    /// Nothing if the unit it was told of has gone. A rule's choice with two or more
    /// candidates goes on record at once: the part is leaving (ADR-0023 §9).
    fn give(
        &mut self,
        position: usize,
        taker: ComponentId,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Option<Part> {
        if !self.outlet.is_routed() {
            return self
                .parts
                .pop_first(&mut self.ledger)
                .map(|(_, (part, _))| part);
        }
        let parts = &self.parts;
        let gone = self.outlet.answers_a_unit_gone(position, |token| {
            parts.values().any(|(p, _)| p.item.as_u64() == token)
        });
        if gone {
            return None;
        }
        let now = ctx.now();
        let meant = |part: &Part| self.outlet.meant_for(part.route, position, now);
        let key = if let Some((plan, follows)) = self.outlet.taker(position) {
            let mut ranked: Vec<Ranked> = parts
                .iter()
                .filter(|(_, (part, _))| meant(part))
                .map(|(key, (part, entry))| Ranked {
                    key: plan.key(part.attrs, part.since, follows),
                    since: part.since,
                    entry: *entry,
                    place: *key,
                })
                .collect();
            let total = ranked.len();
            if total > MAX_LISTED {
                // A total order, so the list is the same everywhere (ADR-0023 §9).
                ranked.select_nth_unstable(MAX_LISTED - 1);
                ranked.truncate(MAX_LISTED);
            }
            ranked.sort_unstable();
            if total > 1 {
                let me = ctx.me();
                let candidates = ranked
                    .iter()
                    .filter_map(|r| parts.get(&r.place).map(|(part, _)| (r, part)))
                    .map(|(r, part)| DispatchCandidate {
                        from: me,
                        item: Some(part.item),
                        key: r.key,
                        since: r.since,
                    })
                    .collect();
                ctx.decide(&FlowMessage::DispatchDecision(Box::new(DispatchDecision {
                    rule: plan.rule,
                    taker,
                    total: total as u64,
                    candidates,
                })));
            }
            ranked.first().map(|r| r.place)
        } else {
            parts
                .iter()
                .find(|(_, (part, _))| meant(part))
                .map(|(key, _)| *key)
        };
        key.and_then(|key| self.parts.remove(&key, &mut self.ledger))
            .map(|(part, _)| part)
    }
}

/// A part by a station's rule: lower wins, ties to the first into the buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Ranked {
    key: u64,
    since: SimTime,
    entry: u64,
    place: (u16, u64),
}

/// The unit that would win now for the station asking (ADR-0023 §6).
fn best_unit<'a>(
    parts: &'a BTreeMap<(u16, u64), (Part, u64)>,
    asking: &Asking<'_>,
) -> Option<&'a Part> {
    parts
        .values()
        .filter(|(part, _)| asking.wants(part.route))
        .min_by_key(|(part, entry)| {
            (
                asking.plan.key(part.attrs, part.since, asking.follows),
                part.since,
                *entry,
            )
        })
        .map(|(part, _)| part)
}

impl Component<FlowMessage> for BufferBehaviour {
    fn start(&mut self, ctx: &mut Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.outlet.connect(&self.downstream, ctx)?;
        if let Some(line) = &mut self.line {
            line.connect(ctx)?;
        }
        self.inlet.connect(ctx)?;
        let Some(fill) = self.fill.take() else {
            return Ok(());
        };
        for Placed { item, of } in fill.create(ctx)? {
            self.enters(item, of.attrs, ctx)?;
        }
        self.settle(ctx)
    }

    fn handle(
        &mut self,
        d: Delivery<'_, FlowMessage>,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        match d.message {
            FlowMessage::Offer => self.inlet.offered(d.from),
            FlowMessage::Withdraw => self.inlet.withdrawn(d.from),
            FlowMessage::Decline => self.inlet.release("Decline")?,
            FlowMessage::Status(status) => self.outlet.status(d.from, status, ctx.now()),
            FlowMessage::Arrive(attrs) => {
                self.inlet.release("Arrive")?;
                let Some(item) = d.item else {
                    return Err(unexpected(d.message));
                };
                ctx.receive(item)?;
                self.enters(item, *attrs, ctx)?;
            }
            FlowMessage::Accept => {
                let position = self.outlet.accepted(d.from, ctx)?;
                match self.give(position, d.from, ctx) {
                    Some(part) => {
                        self.outlet.leaving(part.route, position, part.item, ctx);
                        ctx.transfer(part.item, d.from, FlowMessage::Arrive(part.attrs))?;
                    }
                    None => ctx.send(d.from, FlowMessage::Decline)?,
                }
            }
            message @ (FlowMessage::Failure
            | FlowMessage::Repaired
            | FlowMessage::CycleDone { .. }
            | FlowMessage::SetupDone
            | FlowMessage::StepDone
            | FlowMessage::Equipment(_)
            | FlowMessage::NextArrival
            | FlowMessage::MachineState(_)
            | FlowMessage::SourceState(_)
            | FlowMessage::VariantName { .. }
            | FlowMessage::OfferOf(_)
            | FlowMessage::Return(_)
            | FlowMessage::RouteDecision(_)
            | FlowMessage::DispatchDecision(_)
            | FlowMessage::InspectionDecision(_)
            | FlowMessage::EdgeCondition { .. }
            | FlowMessage::Pick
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
            | FlowMessage::PeopleWanted { .. }
            | FlowMessage::PeopleReleased { .. }
            | FlowMessage::PeopleDue
            | FlowMessage::PersonGoes { .. }
            | FlowMessage::PeopleReturn { .. }
            | FlowMessage::WalkOver { .. }
            | FlowMessage::PersonArrived { .. }
            | FlowMessage::PeopleLeft { .. }
            | FlowMessage::GroupWorks { .. }
            | FlowMessage::PresenceDue
            | FlowMessage::PeopleThere { .. }
            | FlowMessage::AtStart { .. }
            | FlowMessage::PersonState(_)
            | FlowMessage::SetupWanted { .. }
            | FlowMessage::SetupTogether(_)
            | FlowMessage::SetupOver
            | FlowMessage::StartWork) => return Err(unexpected(message)),
        }
        self.settle(ctx)
    }

    fn held_items(&self, visit: &mut dyn FnMut(ItemId)) {
        for (part, _) in self.parts.values() {
            visit(part.item);
        }
    }

    fn ledger(&mut self) -> Option<&mut Ledger> {
        Some(&mut self.ledger)
    }

    fn check_invariants(&self) -> Result<(), Violation> {
        let (fill, reserved) = (self.fill(), self.inlet.reserved());
        if fill + reserved > self.capacity {
            return Err(Violation {
                invariant: "fill + reserved <= capacity",
                detail: format!(
                    "fill {fill}, reserved {reserved}, capacity {}",
                    self.capacity
                ),
            });
        }
        if fill + reserved < self.capacity && self.inlet.has_waiting() {
            return Err(Violation {
                invariant: "a free place and a waiting offer never coexist",
                detail: format!(
                    "fill {fill}, reserved {reserved}, capacity {}",
                    self.capacity
                ),
            });
        }
        if fill > 0 && !self.outlet.parts_offered() {
            return Err(Violation {
                invariant: "a unit to give and no outstanding offer never coexist",
                detail: format!("fill {fill}"),
            });
        }
        self.outlet.check_standing_offers()
    }
}

fn unexpected(message: &FlowMessage) -> ComponentError {
    ComponentError::Unexpected {
        state: "buffer",
        event: format!("{message:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::VariantId;

    fn buffer(capacity: u64) -> BufferBehaviour {
        BufferBehaviour {
            capacity,
            discipline: Discipline::Fifo,
            downstream: Vec::new(),
            inlet: Inlet::default(),
            outlet: Outlet::default(),
            parts: KeptMap::default(),
            entered: 0,
            ledger: Ledger::new(),
            line: None,
            fill: None,
        }
    }

    fn add(buffer: &mut BufferBehaviour, n: u64) {
        let attrs = ItemAttrs::new(VariantId::new(0), 0);
        let part = Part {
            item: ItemId::from_raw(n),
            attrs,
            since: SimTime::START,
            route: crate::route::Route::default(),
        };
        buffer.parts.insert((0, n), (part, n), &mut buffer.ledger);
    }

    #[test]
    fn its_invariants_catch_what_they_say() {
        let mut b = buffer(1);
        assert!(b.check_invariants().is_ok());
        add(&mut b, 0);
        add(&mut b, 1);
        let v = b.check_invariants().unwrap_err();
        assert_eq!(v.invariant, "fill + reserved <= capacity");

        let mut b = buffer(1);
        b.inlet.offered(ComponentId::from_index(0));
        let v = b.check_invariants().unwrap_err();
        assert_eq!(
            v.invariant,
            "a free place and a waiting offer never coexist"
        );

        let mut b = buffer(1);
        add(&mut b, 0);
        b.outlet = Outlet::with_unoffered_target();
        let v = b.check_invariants().unwrap_err();
        assert_eq!(
            v.invariant,
            "a unit to give and no outstanding offer never coexist"
        );
    }

    #[test]
    fn the_leaving_order_is_entry_order_never_the_id() {
        let attrs = |priority| ItemAttrs::new(VariantId::new(0), priority);
        let mut b = buffer(9);
        assert!(b.order(attrs(9), 5) < b.order(attrs(0), 6));
        b.discipline = Discipline::Lifo;
        assert!(b.order(attrs(0), 6) < b.order(attrs(9), 5));
        b.discipline = Discipline::Priority;
        // Higher goes first, then earliest into the buffer.
        assert!(b.order(attrs(1), 6) < b.order(attrs(0), 5));
        assert!(b.order(attrs(1), 5) < b.order(attrs(1), 6));
        assert!(b.order(attrs(255), 0) < b.order(attrs(0), 0));
    }
}

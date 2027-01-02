//! The messages of a flow model: what components say to each other, and what
//! they write in the trace (ADR-0022 §4, §8, §9; ADR-0023 §9, §10).

use std::fmt;

use taktsim_core::{ComponentId, ItemId, Message};
use taktsim_model::DispatchRule;
use taktsim_trace::{DecodeError, Decoder, Encoder, TraceMessage};
use taktsim_units::{SimDuration, SimTime};

use crate::equipment_message::EquipmentMessage;
use crate::quality::{Outcome, OutcomeBounds, Quality, QualityState};
use crate::state::{CalendarState, LineState, MachineState, PersonState, SourceState};

/// An index into a model's sorted variant names, `default` included if some
/// Source declares no variants. A `VariantName` note gives each id its name
/// in the trace.
///
/// ```
/// use taktsim_components::VariantId;
///
/// assert_eq!(VariantId::new(3).get(), 3);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VariantId(u16);

impl VariantId {
    /// The variant at position `index` of the sorted names.
    ///
    /// ```
    /// use taktsim_components::VariantId;
    ///
    /// assert_eq!(VariantId::new(0), VariantId::new(0));
    /// ```
    #[must_use]
    pub const fn new(index: u16) -> Self {
        Self(index)
    }

    /// The position in the sorted names.
    ///
    /// ```
    /// use taktsim_components::VariantId;
    ///
    /// assert_eq!(VariantId::new(7).get(), 7);
    /// ```
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// An index into the sorted ids of a model's `materials` and `products` together
/// (ADR-0054 §6). A `MaterialName` note gives each id its name in the trace.
///
/// ```
/// use taktsim_components::MaterialId;
///
/// assert_eq!(MaterialId::new(3).get(), 3);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MaterialId(u16);

impl MaterialId {
    /// The material at position `index` of the sorted ids.
    ///
    /// ```
    /// use taktsim_components::MaterialId;
    ///
    /// assert_eq!(MaterialId::new(0), MaterialId::new(0));
    /// ```
    #[must_use]
    pub const fn new(index: u16) -> Self {
        Self(index)
    }

    /// The position in the sorted ids.
    ///
    /// ```
    /// use taktsim_components::MaterialId;
    ///
    /// assert_eq!(MaterialId::new(7).get(), 7);
    /// ```
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// What travels with an item on [`FlowMessage::Arrive`]: holders keep it beside
/// the `ItemId`, and the trace carries it (ADR-0022 §7). `#[non_exhaustive]`,
/// so a new attribute breaks no caller; each new one changes `Arrive`'s bytes,
/// so it is a new [`FlowMessage::FORMAT`](TraceMessage::FORMAT).
///
/// ```
/// use taktsim_components::{ItemAttrs, VariantId};
///
/// let attrs = ItemAttrs::new(VariantId::new(1), 5);
/// assert_eq!((attrs.variant.get(), attrs.priority, attrs.due()), (1, 5, None));
/// assert_eq!(attrs.quality, taktsim_components::Quality::UNCHECKED);
/// // A part never inspected reads as it did before the quality state existed.
/// assert_eq!(format!("{attrs:?}"), "ItemAttrs { variant: VariantId(1), priority: 5, due: None }");
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ItemAttrs {
    /// The variant.
    pub variant: VariantId,
    /// The priority: higher goes first, absent in the model is 0. Unrelated to
    /// a message's priority, where lower goes first.
    pub priority: u8,
    /// The due date, or [`NO_DUE`]: in eight bytes, so that a unit with a material still
    /// fits a message of 32 (ADR-0054 §6).
    due: u64,
    /// The quality state and the reworks of its life: only an Inspection changes it
    /// (ADR-0035 §2).
    pub quality: Quality,
    /// What it is: `None` in a model without `materials` and `products`. Only an
    /// Assembly gives out another material than it takes in (ADR-0054 §2).
    pub material: Option<MaterialId>,
}

impl fmt::Debug for ItemAttrs {
    /// As derived, without the quality of a part never inspected and without a material
    /// where there is none, so a record of a model without an Inspection or without
    /// materials reads as it did (ADR-0035 §6).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = f.debug_struct("ItemAttrs");
        out.field("variant", &self.variant)
            .field("priority", &self.priority)
            .field("due", &self.due());
        if self.quality != Quality::UNCHECKED {
            out.field("quality", &self.quality);
        }
        if let Some(material) = &self.material {
            out.field("material", material);
        }
        out.finish()
    }
}

/// No due date: the end of the clock, which a date is never taken to.
const NO_DUE: u64 = u64::MAX;

impl ItemAttrs {
    /// A unit of `variant` with `priority` and no due date.
    ///
    /// ```
    /// use taktsim_components::{ItemAttrs, VariantId};
    ///
    /// assert_eq!(ItemAttrs::new(VariantId::new(0), 0).priority, 0);
    /// ```
    #[must_use]
    pub const fn new(variant: VariantId, priority: u8) -> Self {
        Self {
            variant,
            priority,
            due: NO_DUE,
            quality: Quality::UNCHECKED,
            material: None,
        }
    }

    /// The due date: when a Source with `due_in` says so, and the date is before the end
    /// of the clock.
    ///
    /// ```
    /// use taktsim_components::{ItemAttrs, VariantId};
    /// use taktsim_units::SimTime;
    ///
    /// let mut attrs = ItemAttrs::new(VariantId::new(0), 0);
    /// attrs.set_due(Some(SimTime::from_nanos(5)));
    /// assert_eq!(attrs.due(), Some(SimTime::from_nanos(5)));
    /// ```
    #[must_use]
    pub const fn due(&self) -> Option<SimTime> {
        if self.due == NO_DUE {
            None
        } else {
            Some(SimTime::from_nanos(self.due))
        }
    }

    /// Gives it a due date, or none: the end of the clock is none.
    ///
    /// ```
    /// use taktsim_components::{ItemAttrs, VariantId};
    /// use taktsim_units::SimTime;
    ///
    /// let mut attrs = ItemAttrs::new(VariantId::new(0), 0);
    /// attrs.set_due(Some(SimTime::from_nanos(u64::MAX)));
    /// assert_eq!(attrs.due(), None);
    /// ```
    pub const fn set_due(&mut self, due: Option<SimTime>) {
        self.due = match due {
            Some(due) => due.as_nanos(),
            None => NO_DUE,
        };
    }
}

/// A machine's state as its note states it (ADR-0022 §9).
///
/// ```
/// use taktsim_components::{MachineState, MachineStateNote};
///
/// let note = MachineStateNote { state: MachineState::Busy, units_in_cycle: 2, setup_variant: None };
/// assert_eq!(note.units_in_cycle, 2);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MachineStateNote {
    /// The state.
    pub state: MachineState,
    /// Units in their cycle: 0 while down, since a paused cycle is not
    /// running.
    pub units_in_cycle: u32,
    /// In `setup`, the variant being set up for.
    pub setup_variant: Option<VariantId>,
}

/// A Source's state as its note states it (ADR-0022 §7).
///
/// ```
/// use taktsim_components::{SourceState, SourceStateNote};
///
/// let note = SourceStateNote { state: SourceState::Blocked, held: 2 };
/// assert_eq!(note.held, 2);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceStateNote {
    /// The state.
    pub state: SourceState,
    /// Parts created and not yet released.
    pub held: u32,
}

/// A shift in a calendar's note: its entry in `pattern` and its number in the run
/// (ADR-0037 §6, §8).
///
/// ```
/// use taktsim_components::ShiftRef;
///
/// let shift = ShiftRef { entry: 1, number: 4 };
/// assert_eq!((shift.entry, shift.number), (1, 4));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShiftRef {
    /// Its entry in the calendar's `pattern`.
    pub entry: u16,
    /// Its number in the run, per calendar, from 0 in time order.
    pub number: u32,
}

/// A calendar's state as its note states it (ADR-0037 §6): `working`, `break` and
/// `planned_stop` belong to a shift, `off` to none (ADR-0041 §6).
///
/// ```
/// use taktsim_components::{CalendarState, CalendarStateNote, ShiftRef};
///
/// let note = CalendarStateNote::new(CalendarState::Break, Some(ShiftRef { entry: 0, number: 2 }));
/// assert!(note.is_some());
/// assert!(CalendarStateNote::new(CalendarState::Off, Some(ShiftRef { entry: 0, number: 2 })).is_none());
/// assert!(CalendarStateNote::new(CalendarState::Working, None).is_none());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarStateNote {
    state: CalendarState,
    shift: Option<ShiftRef>,
}

impl CalendarStateNote {
    /// The note of `state` in `shift`; `None` if they disagree: `working`, `break`
    /// and `planned_stop` need a shift, `off` has none.
    ///
    /// ```
    /// use taktsim_components::{CalendarState, CalendarStateNote};
    ///
    /// assert!(CalendarStateNote::new(CalendarState::Off, None).is_some());
    /// ```
    #[must_use]
    pub const fn new(state: CalendarState, shift: Option<ShiftRef>) -> Option<Self> {
        match (state, shift) {
            (
                CalendarState::Working | CalendarState::Break | CalendarState::PlannedStop,
                Some(_),
            )
            | (CalendarState::Off, None) => Some(Self { state, shift }),
            (CalendarState::Working | CalendarState::Break | CalendarState::PlannedStop, None)
            | (CalendarState::Off, Some(_)) => None,
        }
    }

    /// The state.
    ///
    /// ```
    /// use taktsim_components::{CalendarState, CalendarStateNote};
    ///
    /// let note = CalendarStateNote::new(CalendarState::Off, None).unwrap();
    /// assert_eq!(note.state(), CalendarState::Off);
    /// ```
    #[must_use]
    pub const fn state(self) -> CalendarState {
        self.state
    }

    /// The shift it is in; `None` while off.
    ///
    /// ```
    /// use taktsim_components::{CalendarState, CalendarStateNote};
    ///
    /// assert!(CalendarStateNote::new(CalendarState::Off, None).unwrap().shift().is_none());
    /// ```
    #[must_use]
    pub const fn shift(self) -> Option<ShiftRef> {
        self.shift
    }
}

/// The unit at a station of a Line, as its report states it (ADR-0057 §7).
///
/// ```
/// use taktsim_components::StationUnit;
///
/// assert_ne!(StationUnit::Unfinished, StationUnit::Finished);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StationUnit {
    /// It holds none.
    None,
    /// It holds one that is not finished: in its cycle, or waiting for a part, a
    /// changeover or a repair.
    Unfinished,
    /// It holds a finished one.
    Finished,
}

/// Whether a station of a Line is in its working time (ADR-0057 §5, §7).
///
/// ```
/// assert_ne!(taktsim_components::Rest::Off, taktsim_components::Rest::Stopped);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rest {
    /// In working time, or on no calendar.
    Working,
    /// Outside working time, but for a planned stop that counts as a loss.
    Off,
    /// In a planned stop that counts as a loss.
    Stopped,
}

impl Rest {
    const fn code(self) -> u8 {
        match self {
            Self::Working => 0,
            Self::Off => 1,
            Self::Stopped => 2,
        }
    }
}

/// What a station tells its Line, when it changed (ADR-0057 §7).
///
/// ```
/// use taktsim_components::{Rest, StationReport, StationUnit};
///
/// let report = StationReport {
///     unit: StationUnit::Finished,
///     down: false,
///     rest: Rest::Working,
///     entry: false,
/// };
/// assert_eq!(report.unit, StationUnit::Finished);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StationReport {
    /// The unit here.
    pub unit: StationUnit,
    /// It is down.
    pub down: bool,
    /// Whether it is in its working time.
    pub rest: Rest,
    /// A unit waits to enter the line here: only at the first station.
    pub entry: bool,
}

/// What a Line tells its stations when they change over together (ADR-0058 §6).
///
/// ```
/// use taktsim_components::{JointSetup, VariantId};
///
/// let setup = JointSetup {
///     from: VariantId::new(0),
///     to: VariantId::new(1),
///     duration: "40min".parse()?,
/// };
/// assert_ne!(setup.from, setup.to);
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JointSetup {
    /// The variant the line was set up for.
    pub from: VariantId,
    /// The variant it is set up for next.
    pub to: VariantId,
    /// How long each station takes, the same for all of them.
    pub duration: SimDuration,
}

/// What a target tells an upstream that uses a rule on it, at the end of any event
/// that changed it (ADR-0023 §5). Each receiver gets its own value.
///
/// ```
/// use taktsim_components::TargetStatus;
///
/// let status = TargetStatus { room: false, accept_follows: true, queue: 3, running: 1, worked: 90, follows: None };
/// assert_eq!(status.queue, 3);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetStatus {
    /// A place is free, the target is not down and its return lane is empty.
    pub room: bool,
    /// The receiver's own offer has just taken a place here, and the `Accept`
    /// follows this message at this instant. So the part is on its way, and a
    /// loss of room here is no reason to move it. See `docs/adr/0023`, the
    /// implementation notes.
    pub accept_follows: bool,
    /// Units at the target, reserved places and waiting offers, other than an
    /// offer from the receiver.
    pub queue: u64,
    /// Units now in their cycle.
    pub running: u32,
    /// Unit-nanoseconds worked up to the time of this message.
    pub worked: u128,
    /// The variant the next accepted unit follows; `None` before the first, and
    /// always unless the target's rule is `minimum_setup`.
    pub follows: Option<VariantId>,
}

/// What an offer to a station with a rule says about the unit it stands for
/// (ADR-0023 §6).
///
/// ```
/// use taktsim_components::{OfferedUnit, VariantId};
/// use taktsim_units::SimTime;
///
/// let unit = OfferedUnit { item: None, variant: VariantId::new(1), priority: 0, due: None, since: SimTime::START };
/// assert_eq!(unit.variant.get(), 1);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfferedUnit {
    /// The item; `None` at an on-demand Source, which creates it when accepted.
    pub item: Option<ItemId>,
    /// The variant.
    pub variant: VariantId,
    /// The priority.
    pub priority: u8,
    /// The due date, if it has one.
    pub due: Option<SimTime>,
    /// When it became ready in its holder.
    pub since: SimTime,
}

/// The rule a [`RouteDecision`] states. Codes 128 to 255 stay reserved for package
/// rules (ADR-0023 §2).
///
/// ```
/// use taktsim_components::RouteRule;
///
/// assert_eq!(RouteRule::Split.code(), 1);
/// assert_eq!(RouteRule::from_code(5), Some(RouteRule::Preferred));
/// assert_eq!(RouteRule::from_code(128), None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RouteRule {
    /// A condition chose the edge.
    When,
    /// A draw chose the target.
    Split,
    /// The first `Accept` took the part: event order chose.
    FirstFree,
    /// Has room, then the fewest units, then list order.
    ShortestQueue,
    /// Has room, then the least work per place, then list order.
    LowestUtilization,
    /// Has room, then list order.
    Preferred,
}

impl RouteRule {
    /// The rule's code in the trace (ADR-0023 §9).
    ///
    /// ```
    /// assert_eq!(taktsim_components::RouteRule::When.code(), 0);
    /// ```
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::When => 0,
            Self::Split => 1,
            Self::FirstFree => 2,
            Self::ShortestQueue => 3,
            Self::LowestUtilization => 4,
            Self::Preferred => 5,
        }
    }

    /// The rule with `code`, if there is one.
    ///
    /// ```
    /// use taktsim_components::RouteRule;
    ///
    /// assert_eq!(RouteRule::from_code(2), Some(RouteRule::FirstFree));
    /// assert_eq!(RouteRule::from_code(6), None);
    /// ```
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => Self::When,
            1 => Self::Split,
            2 => Self::FirstFree,
            3 => Self::ShortestQueue,
            4 => Self::LowestUtilization,
            5 => Self::Preferred,
            _ => return None,
        })
    }
}

/// One candidate of a [`RouteDecision`]. For `when`, `id` is a leaving edge and
/// `key` 1 if it matched. Otherwise `id` is the target's component number, in list
/// order or sorted for `split`, and `key` is the rule's: the share's `f64` bits, 0,
/// the queue, the ns worked per place or the position (ADR-0023 §9).
///
/// ```
/// use taktsim_components::RouteCandidate;
///
/// let c = RouteCandidate { id: 3, room: Some(true), key: 2 };
/// assert_eq!(c.room, Some(true));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteCandidate {
    /// The edge or the target.
    pub id: u32,
    /// Whether the target had room; `None` if the rule does not know.
    pub room: Option<bool>,
    /// The rule's key.
    pub key: u64,
}

/// A routing choice, written when the part leaves (ADR-0023 §9).
///
/// ```
/// use taktsim_components::{RouteCandidate, RouteDecision, RouteRule};
/// use taktsim_core::ItemId;
///
/// let record = RouteDecision {
///     rule: RouteRule::Preferred,
///     item: ItemId::from_raw(4),
///     edge: 0,
///     chosen: 1,
///     crossed: false,
///     detail: 0,
///     candidates: vec![
///         RouteCandidate { id: 2, room: Some(false), key: 0 },
///         RouteCandidate { id: 3, room: Some(true), key: 1 },
///     ],
/// };
/// assert_eq!(record.candidates[usize::from(record.chosen)].id, 3);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteDecision {
    /// The rule.
    pub rule: RouteRule,
    /// The part.
    pub item: ItemId,
    /// Which of the holder's leaving edges, in written order.
    pub edge: u32,
    /// The position of the chosen candidate.
    pub chosen: u16,
    /// An `Accept` from the earlier target crossed a move, so the part went to
    /// `chosen` although the ranking favoured the target it had just moved to.
    pub crossed: bool,
    /// For `split` the draw's `f64` bits, for a status rule the time of the
    /// ranking, otherwise 0.
    pub detail: u64,
    /// What it chose from.
    pub candidates: Vec<RouteCandidate>,
}

/// One candidate of a [`DispatchDecision`].
///
/// ```
/// use taktsim_components::DispatchCandidate;
/// use taktsim_core::ComponentId;
/// use taktsim_units::SimTime;
///
/// let c = DispatchCandidate { from: ComponentId::from_index(1), item: None, key: 9, since: SimTime::START };
/// assert_eq!(c.key, 9);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DispatchCandidate {
    /// Who holds it.
    pub from: ComponentId,
    /// The item; `None` at an on-demand Source.
    pub item: Option<ItemId>,
    /// The rule's key: lower wins.
    pub key: u64,
    /// When it became ready in its holder.
    pub since: SimTime,
}

/// A declared dispatching rule's choice, written when it took effect
/// (ADR-0023 §9). Best first, so the chosen unit comes first; at most 1,024 are
/// listed, and every unit left out ranks after the last one listed.
///
/// ```
/// use taktsim_components::{DispatchCandidate, DispatchDecision};
/// use taktsim_core::ComponentId;
/// use taktsim_model::DispatchRule;
///
/// let record = DispatchDecision {
///     rule: DispatchRule::Fifo,
///     taker: ComponentId::from_index(2),
///     total: 2000,
///     candidates: Vec::new(),
/// };
/// assert_eq!(record.total, 2000);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispatchDecision {
    /// The rule of the station taking the unit.
    pub rule: DispatchRule,
    /// The station taking the unit.
    pub taker: ComponentId,
    /// How many candidates there were.
    pub total: u64,
    /// The best of them, best first.
    pub candidates: Vec<DispatchCandidate>,
}

/// An inspection's outcome, written when it is decided, before the part leaves or is
/// scrapped (ADR-0035 §6). It explains itself: with `draw` the outcome is the bounds'
/// outcome of it, without one their certain outcome, then scrap if `limited`.
///
/// ```
/// use taktsim_components::{InspectionDecision, Outcome, OutcomeBounds};
/// use taktsim_core::ItemId;
///
/// let record = InspectionDecision {
///     item: ItemId::from_raw(3),
///     outcome: Outcome::Rework,
///     retest: false,
///     limited: false,
///     reworks: 0,
///     bounds: OutcomeBounds::new(0.02, 0.07).ok_or("bounds")?,
///     draw: Some(0.05),
/// };
/// assert_eq!(record.recomputed(), Some(Outcome::Rework));
/// # Ok::<(), &str>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct InspectionDecision {
    /// The part.
    pub item: ItemId,
    /// What was decided.
    pub outcome: Outcome,
    /// `retest`'s rates applied: the part came back from rework.
    pub retest: bool,
    /// `max_reworks` turned a rework into scrap.
    pub limited: bool,
    /// The part's reworks before this inspection.
    pub reworks: u32,
    /// The bounds of the rates that applied.
    pub bounds: OutcomeBounds,
    /// The draw from the `outcome` stream; `None` if the bounds left no doubt.
    pub draw: Option<f64>,
}

impl PartialEq for InspectionDecision {
    /// Field by field, the draw by its bits, as the trace holds it.
    fn eq(&self, other: &Self) -> bool {
        self.item == other.item
            && self.outcome == other.outcome
            && self.retest == other.retest
            && self.limited == other.limited
            && self.reworks == other.reworks
            && self.bounds == other.bounds
            && self.draw.map(f64::to_bits) == other.draw.map(f64::to_bits)
    }
}

impl Eq for InspectionDecision {}

impl InspectionDecision {
    /// The outcome its own fields give, if they agree with each other: from the draw
    /// if one was made and the bounds leave doubt, otherwise the certain one; then
    /// scrap if `limited`, which needs a rework to turn.
    ///
    /// ```
    /// use taktsim_components::{InspectionDecision, Outcome, OutcomeBounds};
    /// use taktsim_core::ItemId;
    ///
    /// // `max_reworks` turns a certain rework into scrap.
    /// let record = InspectionDecision {
    ///     item: ItemId::from_raw(0),
    ///     outcome: Outcome::Scrap,
    ///     retest: false,
    ///     limited: true,
    ///     reworks: 2,
    ///     bounds: OutcomeBounds::new(0.0, 1.0).ok_or("bounds")?,
    ///     draw: None,
    /// };
    /// assert_eq!(record.recomputed(), Some(Outcome::Scrap));
    /// # Ok::<(), &str>(())
    /// ```
    #[must_use]
    pub fn recomputed(&self) -> Option<Outcome> {
        let drawn = match (self.draw, self.bounds.certain()) {
            (Some(u), None) if u > 0.0 && u < 1.0 => self.bounds.of(u),
            (None, Some(certain)) => certain,
            (Some(_), Some(_) | None) | (None, None) => return None,
        };
        match (self.limited, drawn) {
            (false, outcome) => Some(outcome),
            (true, Outcome::Rework) => Some(Outcome::Scrap),
            (true, Outcome::Pass | Outcome::Scrap) => None,
        }
    }
}

/// The messages of a flow model. Timers and protocol messages are delivered;
/// the notes only go to the trace. The enum is closed: a new one changes this
/// crate and its [`FORMAT`](TraceMessage::FORMAT) (ADR-0022 §11).
///
/// ```
/// use taktsim_components::FlowMessage;
/// use taktsim_core::Message;
///
/// // Finishing and landing come before asking.
/// assert!(FlowMessage::Failure.priority() < FlowMessage::Repaired.priority());
/// // A calendar's boundary comes after failures and before completions (ADR-0037 §5).
/// assert!(FlowMessage::Repaired.priority() < FlowMessage::OffBegins.priority());
/// assert!(FlowMessage::OffEnds.priority() < FlowMessage::SetupDone.priority());
/// assert!(FlowMessage::SetupDone.priority() < FlowMessage::NextArrival.priority());
/// assert!(FlowMessage::Accept.priority() < FlowMessage::Offer.priority());
/// // A station with a rule picks once the offers of the instant are in.
/// assert!(FlowMessage::Withdraw.priority() < FlowMessage::Pick.priority());
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowMessage {
    /// Timer: a machine fails.
    Failure,
    /// Timer: a repair ends.
    Repaired,
    /// Timer: `item`'s cycle ends.
    CycleDone {
        /// The unit.
        item: ItemId,
    },
    /// Timer: a changeover ends. One delivered per finished changeover.
    SetupDone,
    /// Timer: a Source's interval ends.
    NextArrival,
    /// Upstream → downstream, with the item: the part moves, and the
    /// reservation becomes the part.
    Arrive(ItemAttrs),
    /// Downstream → upstream: a place is reserved for you.
    Accept,
    /// Upstream → downstream: I have nothing for you any more. The answer to
    /// an `Accept`; the reservation is released.
    Decline,
    /// Upstream → downstream: I have a part for you.
    Offer,
    /// Upstream → downstream: forget my offer. No entry, no effect.
    Withdraw,
    /// Note: a machine's state or its count of units in a cycle changed.
    MachineState(MachineStateNote),
    /// Note: a Source's state or the parts it holds changed.
    SourceState(SourceStateNote),
    /// Note: the name of a variant, so a trace names its variants on its own.
    VariantName {
        /// The id.
        id: VariantId,
        /// The name.
        name: String,
    },
    /// Target → upstream: what a rule needs to know. In a box, like the other
    /// messages larger than the rest, so a model without rules moves no larger
    /// message than it did.
    Status(Box<TargetStatus>),
    /// Upstream → downstream: I have a part for you, and this is the unit. Only to
    /// a station with a rule; sent again when the unit changes, and then the offer
    /// keeps its place.
    OfferOf(Box<OfferedUnit>),
    /// Upstream → its loop's return target, with the item: a part coming back. It
    /// never waits (ADR-0023 §8).
    Return(ItemAttrs),
    /// Decision: a routing choice.
    RouteDecision(Box<RouteDecision>),
    /// Decision: a declared dispatching rule's choice.
    DispatchDecision(Box<DispatchDecision>),
    /// Note: the canonical text of a holder's leaving edge's condition, so a trace
    /// reads on its own.
    EdgeCondition {
        /// Which of the holder's leaving edges, in written order.
        edge: u32,
        /// The condition.
        text: String,
    },
    /// Timer, after no time: a station with a declared rule picks among the offers
    /// of this instant. It comes after every `Offer`, `OfferOf` and `Withdraw` of
    /// the instant, so the rule, not the order of delivery, decides between units
    /// offered together (ADR-0023 §6).
    Pick,
    /// Decision: an inspection's outcome (ADR-0035 §6).
    InspectionDecision(Box<InspectionDecision>),
    /// Timer: a calendar reaches its next boundary (ADR-0037 §6).
    CalendarTick,
    /// Calendar → resource: working time ends.
    OffBegins,
    /// Calendar → resource: working time begins.
    OffEnds,
    /// Note: a calendar's state, and the shift it is in.
    CalendarState(CalendarStateNote),
    /// Note: the name of an entry of a calendar's `pattern`, one per entry at start.
    ShiftName {
        /// The entry.
        entry: u16,
        /// Its shift's name.
        name: String,
    },
    /// Note: a machine begins a changeover from one variant to another, written before
    /// that instant's `setup` note (ADR-0039 §7). Never from a variant to itself.
    Changeover {
        /// The variant it was set up for.
        from: VariantId,
        /// The variant it is set up for next.
        to: VariantId,
    },
    /// Calendar → resource: a planned stop that counts as a loss begins, from working
    /// time or from time off: the resource is `stopped` (ADR-0041 §4).
    StopBegins,
    /// Calendar → resource: such a stop ends, and working time begins.
    StopEnds,
    /// Note: a planned stop the calendar took begins or ends (ADR-0041 §6).
    PlannedStopEdge {
        /// Its entry in the calendar's `pattern`.
        entry: u16,
        /// Its position in that entry's `planned_stops`.
        stop: u16,
        /// Whether it begins (`true`) or ends.
        begins: bool,
    },
    /// Note: the name of a planned stop, one per stop at start, after the `ShiftName`
    /// notes.
    PlannedStopName {
        /// Its entry in the calendar's `pattern`.
        entry: u16,
        /// Its position in that entry's `planned_stops`.
        stop: u16,
        /// Its name.
        name: String,
    },
    /// Note: the name of a material or product, at the start: each Source notes its
    /// material, each Assembly its product, each Split what it gives (ADR-0054 §6).
    MaterialName {
        /// The id.
        id: MaterialId,
        /// The name.
        name: String,
    },
    /// Note: an Assembly begins a new unit, after the item is created and before the
    /// parts are consumed (ADR-0054 §6).
    Assembled {
        /// The new unit.
        item: ItemId,
        /// The oldest main part, whose variant, priority, due date and release it takes
        /// over.
        main: ItemId,
        /// The product.
        material: MaterialId,
    },
    /// Note: a Split has created the pieces of one line of what a unit gives, before
    /// the unit is consumed (ADR-0055 §5).
    Pieces {
        /// The first piece; the rest are numbered after it, in a row.
        first: ItemId,
        /// How many there are.
        count: u32,
        /// The unit they came from, whose variant, priority, due date and release they
        /// take over.
        from: ItemId,
        /// What they are.
        material: MaterialId,
    },
    /// Note: the id of an order, written at the start by the Source that releases it
    /// (ADR-0056 §6).
    OrderName {
        /// Its place in the model's list, from 0.
        order: u32,
        /// Its id.
        id: String,
    },
    /// Note: a Source has created a unit for an order (ADR-0056 §6).
    Released {
        /// The unit.
        item: ItemId,
        /// The order's place in the model's list, from 0.
        order: u32,
    },
    /// Note: a unit's cycle begins, with the working time drawn for it (ADR-0061 §7).
    CycleStarted {
        /// The unit.
        item: ItemId,
        /// The time its cycle takes without its pauses; `None` past the end of the
        /// clock.
        work: Option<SimDuration>,
    },
    /// Note: a Line with a takt begins one, as its units move on, a unit enters it empty or
    /// its changeover ends (ADR-0061 §7).
    TaktStarted,
    /// Station → its Line: what changed there (ADR-0057 §7).
    StationReport(StationReport),
    /// Timer: a Line decides whether to advance, as its takt ends or when something
    /// changed after that. It comes before every `Pick`, so a station with a rule still
    /// picks among all offers of the instant.
    TaktOver,
    /// Line → its last station: it may offer its unit, or no longer.
    ExitOpen {
        /// Whether it may.
        open: bool,
    },
    /// Line → each other station, from the last to the first: pass your unit on; the
    /// first takes a new one.
    Advance,
    /// Note: a Line's state, at the start and when it changed.
    LineState(LineState),
    /// Note: a station begins or ends to stop its Line (ADR-0057 §6).
    LineStop {
        /// The station.
        station: ComponentId,
        /// Whether it begins (`true`) or ends.
        begins: bool,
    },
    /// First station → its Line: its next unit needs a changeover, which the line makes
    /// once it has run empty (ADR-0058 §6).
    SetupWanted {
        /// The variant the line is set up for.
        from: VariantId,
        /// The variant of the unit.
        to: VariantId,
    },
    /// Line → each Machine and Assembly of it: change over now.
    SetupTogether(JointSetup),
    /// Station → its Line: its part of the changeover is over.
    SetupOver,
    /// Line → its first station: every station has changed over, work may start.
    StartWork,
    /// Timer: a kind of stop falls due. It comes last at its instant, so the unit that has
    /// just ended its cycle may leave first (ADR-0067 §3).
    StopDue,
    /// Timer: the stop under way is over (ADR-0067 §3).
    StopOver,
    /// Note: the name of a kind of stop of a station, one per kind at the start (ADR-0067
    /// §5).
    StationStopName {
        /// Its position in the station's `stops`.
        stop: u16,
        /// Whether it is planned.
        planned: bool,
        /// Its name.
        name: String,
    },
    /// Note: what a station's stop does, written before that instant's state (ADR-0067
    /// §5).
    StationStop {
        /// Its kind: the position in the station's `stops`.
        stop: u16,
        /// What it does.
        step: StopStep,
    },
    /// Station → the first group of people of the model, which gives out those of all
    /// groups: this task needs its people now (ADR-0068 §6).
    PeopleWanted {
        /// The number of the call at the station.
        call: u32,
        /// What for.
        task: StationTask,
    },
    /// The same way: the task of this call is over or stands still, its people are free.
    PeopleReleased {
        /// The call.
        call: u32,
    },
    /// Timer: people are given out, after everything else of the instant (ADR-0068 §2).
    PeopleDue,
    /// First group → a group: one of its people goes to this station.
    PersonGoes {
        /// The station.
        station: ComponentId,
        /// Its call.
        call: u32,
        /// What for.
        task: StationTask,
        /// Whether another such message to this group follows at this instant. It sends its
        /// people once it knows all of them.
        more: bool,
    },
    /// First group → a group: all its people of this call are free.
    PeopleReturn {
        /// The station.
        station: ComponentId,
        /// Its call.
        call: u32,
    },
    /// Timer: one of a group's people has reached the station.
    WalkOver {
        /// Which one, by the place in the group.
        person: u16,
    },
    /// Group → station: one more person is there.
    PersonArrived {
        /// The call.
        call: u32,
    },
    /// First group → station: the shift of its people is over, and the call waits again.
    PeopleLeft {
        /// The call.
        call: u32,
    },
    /// Group → the first group: working time begins or ends for its people (ADR-0068 §3).
    GroupWorks {
        /// Whether it begins (`true`) or ends.
        works: bool,
        /// As it ends: whether those on a task leave it now. Otherwise they finish it.
        leave: bool,
    },
    /// Note: what one person of a group does, at the start and at each change.
    PersonState(PersonStateNote),
    /// Timer: from now on another number of a group's people is missing (ADR-0074 §5).
    PresenceDue,
    /// Group → the first group: how many of its people are there from now on.
    PeopleThere {
        /// So many.
        people: u16,
        /// Whether those on a task beyond that number leave it now. Otherwise they finish it.
        leave: bool,
    },
    /// Timer: a step of a cycle is over, and another one follows: loading, or the work
    /// before the unit is unloaded (ADR-0068 §8). The last step ends with
    /// [`FlowMessage::CycleDone`].
    StepDone,
    /// What the stations and the equipment of a model tell each other, and what each piece
    /// does (ADR-0069 §6).
    Equipment(EquipmentMessage),
    /// Note: this unit, just created, is here because the model's `fill` says so, and what it
    /// is (ADR-0076 §5).
    AtStart {
        /// The unit.
        item: ItemId,
        /// Its variant, priority and material; it has no due date and was never inspected.
        attrs: Box<ItemAttrs>,
    },
}

/// A task of a station that people do (ADR-0068 §1).
///
/// ```
/// use taktsim_components::StationTask;
///
/// assert_eq!(StationTask::Stop(2).code(), (1, 2));
/// assert_eq!(StationTask::from_code(1, 2), Some(StationTask::Stop(2)));
/// // Only a stop has a number.
/// assert_eq!(StationTask::from_code(0, 2), None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StationTask {
    /// The repair of a breakdown of `mtbf`.
    Repair,
    /// A stop, by its place in the station's `stops`.
    Stop(u16),
    /// A changeover.
    Setup,
    /// Loading the unit of a cycle.
    Load,
    /// The whole work of a cycle, by hand.
    Cycle,
    /// Unloading the unit of a cycle.
    Unload,
}

impl StationTask {
    /// Its code in the trace: its kind, and the number of its stop.
    ///
    /// ```
    /// assert_eq!(taktsim_components::StationTask::Setup.code(), (2, 0));
    /// ```
    #[must_use]
    pub const fn code(self) -> (u8, u16) {
        match self {
            Self::Repair => (0, 0),
            Self::Stop(stop) => (1, stop),
            Self::Setup => (2, 0),
            Self::Load => (3, 0),
            Self::Cycle => (4, 0),
            Self::Unload => (5, 0),
        }
    }

    /// The task with this code, if there is one.
    ///
    /// ```
    /// use taktsim_components::StationTask;
    ///
    /// assert_eq!(StationTask::from_code(0, 0), Some(StationTask::Repair));
    /// ```
    #[must_use]
    pub const fn from_code(kind: u8, number: u16) -> Option<Self> {
        match (kind, number) {
            (0, 0) => Some(Self::Repair),
            (1, stop) => Some(Self::Stop(stop)),
            (2, 0) => Some(Self::Setup),
            (3, 0) => Some(Self::Load),
            (4, 0) => Some(Self::Cycle),
            (5, 0) => Some(Self::Unload),
            _ => None,
        }
    }
}

/// What one person of a group does (ADR-0068 §6).
///
/// ```
/// use taktsim_components::{PersonState, PersonStateNote};
///
/// let note = PersonStateNote { person: 0, state: PersonState::Free, at: None };
/// assert_eq!(note.state.as_str(), "free");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PersonStateNote {
    /// Which one, by the place in the group, from 0.
    pub person: u16,
    /// What they do.
    pub state: PersonState,
    /// Where they walk to or work, and at what: exactly while they do.
    pub at: Option<(ComponentId, StationTask)>,
}

/// What a stop of a station does, as its note says (ADR-0067 §5). A stop costs working time
/// between `Begins` or `GoesOn` and the next `Pauses` or `Ends`.
///
/// ```
/// use taktsim_components::StopStep;
///
/// assert_eq!(StopStep::from_code(1), Some(StopStep::Pauses));
/// assert_eq!(StopStep::Pauses.code(), 1);
/// assert_eq!(StopStep::from_code(4), None);
/// assert!(StopStep::GoesOn.holds() && !StopStep::Ends.holds());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StopStep {
    /// It begins to hold up the station, in working time.
    Begins,
    /// Working time ends while it is under way.
    Pauses,
    /// Working time begins again, and it is still under way.
    GoesOn,
    /// It is over.
    Ends,
}

impl StopStep {
    /// The step's code in the trace.
    ///
    /// ```
    /// assert_eq!(taktsim_components::StopStep::Ends.code(), 3);
    /// ```
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Begins => 0,
            Self::Pauses => 1,
            Self::GoesOn => 2,
            Self::Ends => 3,
        }
    }

    /// The step with `code`, if there is one.
    ///
    /// ```
    /// use taktsim_components::StopStep;
    ///
    /// assert_eq!(StopStep::from_code(0), Some(StopStep::Begins));
    /// ```
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => Self::Begins,
            1 => Self::Pauses,
            2 => Self::GoesOn,
            3 => Self::Ends,
            _ => return None,
        })
    }

    /// Whether the stop holds the station up from here on.
    ///
    /// ```
    /// assert!(taktsim_components::StopStep::Begins.holds());
    /// ```
    #[must_use]
    pub const fn holds(self) -> bool {
        match self {
            Self::Begins | Self::GoesOn => true,
            Self::Pauses | Self::Ends => false,
        }
    }
}

impl Message for FlowMessage {
    /// ADR-0022 §8 and ADR-0037 §5. Lower goes first. Part of the trace contract; a
    /// priority is in no record, so raising the others by one moved no trace.
    fn priority(&self) -> u8 {
        match self {
            Self::Failure => 0,
            Self::Repaired
            | Self::StopOver
            | Self::WalkOver { .. }
            | Self::PersonArrived { .. } => 1,
            Self::CalendarTick
            | Self::OffBegins
            | Self::OffEnds
            | Self::StopBegins
            | Self::StopEnds
            | Self::PeopleLeft { .. }
            | Self::GroupWorks { .. }
            | Self::PresenceDue
            | Self::PeopleThere { .. } => 2,
            Self::CycleDone { .. } | Self::SetupDone | Self::StepDone => 3,
            Self::NextArrival => 4,
            Self::Arrive(_)
            | Self::Status(_)
            | Self::Return(_)
            | Self::StationReport(_)
            | Self::ExitOpen { .. }
            | Self::Advance
            | Self::SetupWanted { .. }
            | Self::SetupTogether(_)
            | Self::SetupOver
            | Self::StartWork
            | Self::PeopleWanted { .. }
            | Self::PeopleReleased { .. }
            | Self::PersonGoes { .. }
            | Self::PeopleReturn { .. } => 5,
            Self::Accept => 6,
            Self::Decline => 7,
            Self::Offer | Self::Withdraw | Self::OfferOf(_) | Self::TaktOver => 8,
            // `Pick` is the only one of these that is delivered: the notes and decisions
            // never enter the queue, so it comes after every offer of its instant.
            Self::Pick
            | Self::MachineState(_)
            | Self::SourceState(_)
            | Self::VariantName { .. }
            | Self::RouteDecision(_)
            | Self::DispatchDecision(_)
            | Self::InspectionDecision(_)
            | Self::EdgeCondition { .. }
            | Self::CalendarState(_)
            | Self::ShiftName { .. }
            | Self::Changeover { .. }
            | Self::PlannedStopEdge { .. }
            | Self::PlannedStopName { .. }
            | Self::MaterialName { .. }
            | Self::Assembled { .. }
            | Self::Pieces { .. }
            | Self::OrderName { .. }
            | Self::Released { .. }
            | Self::CycleStarted { .. }
            | Self::TaktStarted
            | Self::LineState(_)
            | Self::LineStop { .. }
            | Self::StationStopName { .. }
            | Self::StationStop { .. }
            | Self::AtStart { .. }
            | Self::PersonState(_) => 9,
            Self::StopDue => 10,
            Self::PeopleDue => 12,
            Self::Equipment(message) => message.priority(),
        }
    }
}

const FAILURE: u8 = 0;
const REPAIRED: u8 = 1;
const CYCLE_DONE: u8 = 2;
const SETUP_DONE: u8 = 3;
const NEXT_ARRIVAL: u8 = 4;
const ARRIVE: u8 = 5;
const ACCEPT: u8 = 6;
const DECLINE: u8 = 7;
const OFFER: u8 = 8;
const MACHINE_STATE: u8 = 9;
const SOURCE_STATE: u8 = 10;
const VARIANT_NAME: u8 = 11;
const WITHDRAW: u8 = 12;
const STATUS: u8 = 13;
const OFFER_OF: u8 = 14;
const RETURN: u8 = 15;
const ROUTE_DECISION: u8 = 16;
const DISPATCH_DECISION: u8 = 17;
const EDGE_CONDITION: u8 = 18;
const PICK: u8 = 19;
const ARRIVE_QUALITY: u8 = 20;
const RETURN_QUALITY: u8 = 21;
const INSPECTION_DECISION: u8 = 22;
const CALENDAR_TICK: u8 = 23;
const OFF_BEGINS: u8 = 24;
const OFF_ENDS: u8 = 25;
const CALENDAR_STATE: u8 = 26;
const SHIFT_NAME: u8 = 27;
const CHANGEOVER: u8 = 28;
const STOP_BEGINS: u8 = 29;
const STOP_ENDS: u8 = 30;
const PLANNED_STOP_EDGE: u8 = 31;
const PLANNED_STOP_NAME: u8 = 32;
const ARRIVE_MATERIAL: u8 = 33;
const RETURN_MATERIAL: u8 = 34;
const MATERIAL_NAME: u8 = 35;
const ASSEMBLED: u8 = 36;
const PIECES: u8 = 37;
const ORDER_NAME: u8 = 38;
const RELEASED: u8 = 39;
const STATION_REPORT: u8 = 40;
const TAKT_OVER: u8 = 41;
const EXIT_OPEN: u8 = 42;
const ADVANCE: u8 = 43;
const LINE_STATE: u8 = 44;
const LINE_STOP: u8 = 45;
const SETUP_WANTED: u8 = 46;
const SETUP_TOGETHER: u8 = 47;
const SETUP_OVER: u8 = 48;
const START_WORK: u8 = 49;
const CYCLE_STARTED: u8 = 50;
const TAKT_STARTED: u8 = 51;
const STOP_DUE: u8 = 52;
const STOP_OVER: u8 = 53;
const STATION_STOP_NAME: u8 = 54;
const STATION_STOP: u8 = 55;
const PEOPLE_WANTED: u8 = 56;
const PEOPLE_RELEASED: u8 = 57;
const PEOPLE_DUE: u8 = 58;
const PERSON_GOES: u8 = 59;
const PEOPLE_RETURN: u8 = 60;
const WALK_OVER: u8 = 61;
const PERSON_ARRIVED: u8 = 62;
const PEOPLE_LEFT: u8 = 63;
const GROUP_WORKS: u8 = 64;
const PERSON_STATE: u8 = 65;
const STEP_DONE: u8 = 66;
// 67 to 78 are those of `EquipmentMessage`.
const PRESENCE_DUE: u8 = 79;
const PEOPLE_THERE: u8 = 80;
const AT_START: u8 = 81;
// 82 is one of `EquipmentMessage`.

/// A tag with one byte: a state's code or a flag.
fn encode_code(tag: u8, code: u8, out: &mut Encoder<'_>) {
    out.u8(tag);
    out.u8(code);
}

fn encode_cycle_done(item: ItemId, out: &mut Encoder<'_>) {
    out.u8(CYCLE_DONE);
    out.item(item);
}

fn encode_machine_state(note: MachineStateNote, out: &mut Encoder<'_>) {
    encode_code(MACHINE_STATE, note.state.code(), out);
    out.u32(note.units_in_cycle);
    out.bool(note.setup_variant.is_some());
    out.u16(note.setup_variant.map_or(0, VariantId::get));
}

fn decode_source_state(input: &mut Decoder<'_>) -> Result<SourceStateNote, DecodeError> {
    let code = input.u8()?;
    let Some(state) = SourceState::from_code(code) else {
        return Err(input.invalid("source state", code.into(), "0 to 3"));
    };
    Ok(SourceStateNote {
        state,
        held: input.u32()?,
    })
}

fn decode_line_state(input: &mut Decoder<'_>) -> Result<LineState, DecodeError> {
    let code = input.u8()?;
    LineState::from_code(code).ok_or_else(|| input.invalid("line state", code.into(), "0 to 7"))
}

fn encode_line_stop(station: ComponentId, begins: bool, out: &mut Encoder<'_>) {
    out.u8(LINE_STOP);
    out.component(station);
    out.u8(u8::from(begins));
}

fn encode_report(report: StationReport, out: &mut Encoder<'_>) {
    out.u8(STATION_REPORT);
    out.u8(u8::from(report.unit != StationUnit::None));
    out.u8(u8::from(report.unit == StationUnit::Finished));
    out.u8(u8::from(report.down));
    out.u8(report.rest.code());
    out.u8(u8::from(report.entry));
}

/// Tag 40: a finished unit is one it holds (ADR-0057 §7).
fn decode_report(input: &mut Decoder<'_>) -> Result<StationReport, DecodeError> {
    let holds = flag(input, "flag of a unit held")?;
    let finished = flag(input, "finished flag")?;
    let unit = match (holds, finished) {
        (false, false) => StationUnit::None,
        (true, false) => StationUnit::Unfinished,
        (true, true) => StationUnit::Finished,
        (false, true) => {
            return Err(input.invalid("finished flag of a station that holds no unit", 1, 0));
        }
    };
    let down = flag(input, "down flag")?;
    let rest = match input.u8()? {
        0 => Rest::Working,
        1 => Rest::Off,
        2 => Rest::Stopped,
        other => return Err(input.invalid("rest of a station", other.into(), "0 to 2")),
    };
    Ok(StationReport {
        unit,
        down,
        rest,
        entry: flag(input, "entry flag")?,
    })
}

/// Tags 28, 46 and 47: from one variant to another.
fn encode_change(tag: u8, from: VariantId, to: VariantId, out: &mut Encoder<'_>) {
    out.u8(tag);
    out.u16(from.get());
    out.u16(to.get());
}

/// Tags 28, 46 and 47: a changeover between two variants, never from one to itself
/// (ADR-0039 §7).
fn decode_change(input: &mut Decoder<'_>) -> Result<(VariantId, VariantId), DecodeError> {
    let from = input.u16()?;
    let to = input.u16()?;
    if from == to {
        return Err(input.invalid(
            "changeover to the variant it is from",
            to.into(),
            "another variant than `from`",
        ));
    }
    Ok((VariantId::new(from), VariantId::new(to)))
}

/// Tag 9: a known state, a setup variant only with its flag, and neither units in
/// cycle nor a setup variant while off or stopped (ADR-0037 §6, ADR-0041 §4).
fn decode_machine_state(input: &mut Decoder<'_>) -> Result<MachineStateNote, DecodeError> {
    let code = input.u8()?;
    let Some(state) = MachineState::from_code(code) else {
        return Err(input.invalid("machine state", code.into(), "0 to 9"));
    };
    let units_in_cycle = input.u32()?;
    let has_variant = input.bool()?;
    let raw = input.u16()?;
    let setup_variant = if has_variant {
        Some(VariantId::new(raw))
    } else if raw == 0 {
        None
    } else {
        return Err(input.invalid("setup variant of a note without one", raw.into(), 0));
    };
    let resting = matches!(state, MachineState::Off | MachineState::Stopped);
    if resting && units_in_cycle != 0 {
        return Err(input.invalid(
            "units in cycle of a machine off or stopped",
            units_in_cycle.into(),
            0,
        ));
    }
    if resting && setup_variant.is_some() {
        return Err(input.invalid(
            "setup variant of a machine off or stopped",
            raw.into(),
            "no setup variant",
        ));
    }
    Ok(MachineStateNote {
        state,
        units_in_cycle,
        setup_variant,
    })
}

/// Tag 26: a state that agrees with its shift, and no shift fields without a shift
/// (ADR-0037 §6).
fn decode_calendar_state(input: &mut Decoder<'_>) -> Result<CalendarStateNote, DecodeError> {
    let code = input.u8()?;
    let Some(state) = CalendarState::from_code(code) else {
        return Err(input.invalid("calendar state", code.into(), "0 to 3"));
    };
    let has_shift = flag(input, "shift flag")?;
    let entry = input.u16()?;
    let number = input.u32()?;
    let shift = if has_shift {
        Some(ShiftRef { entry, number })
    } else if entry == 0 && number == 0 {
        None
    } else {
        return Err(input.invalid(
            "shift of a calendar note without one",
            u64::from(entry).max(u64::from(number)),
            0,
        ));
    };
    CalendarStateNote::new(state, shift).ok_or_else(|| {
        input.invalid(
            "shift flag of this calendar state",
            u64::from(has_shift),
            if has_shift {
                "0: time off belongs to no shift"
            } else {
                "1: working time, breaks and planned stops belong to a shift"
            },
        )
    })
}

/// The code of a dispatching rule in the trace (ADR-0023 §9). Codes 128 to 255 stay
/// reserved for package rules.
const fn dispatch_code(rule: DispatchRule) -> u8 {
    match rule {
        DispatchRule::Fifo => 0,
        DispatchRule::EarliestDueDate => 1,
        DispatchRule::ShortestProcessingTime => 2,
        DispatchRule::MinimumSetup => 3,
        DispatchRule::PriorityClass => 4,
    }
}

const fn dispatch_rule(code: u8) -> Option<DispatchRule> {
    Some(match code {
        0 => DispatchRule::Fifo,
        1 => DispatchRule::EarliestDueDate,
        2 => DispatchRule::ShortestProcessingTime,
        3 => DispatchRule::MinimumSetup,
        4 => DispatchRule::PriorityClass,
        _ => return None,
    })
}

/// A list's length: every list here is at most 1,024 long (ADR-0023 §1, §9).
fn count(len: usize) -> u16 {
    u16::try_from(len).unwrap_or(u16::MAX)
}

fn encode_attrs(attrs: &ItemAttrs, out: &mut Encoder<'_>) {
    out.u16(attrs.variant.get());
    out.u8(attrs.priority);
    out.bool(attrs.due().is_some());
    out.time(attrs.due().unwrap_or(SimTime::START));
}

fn decode_attrs(input: &mut Decoder<'_>) -> Result<ItemAttrs, DecodeError> {
    let variant = VariantId::new(input.u16()?);
    let priority = input.u8()?;
    let has_due = input.bool()?;
    let raw = input.time()?;
    let mut attrs = ItemAttrs::new(variant, priority);
    if has_due {
        attrs.set_due(Some(raw));
        if attrs.due().is_none() {
            return Err(input.invalid(
                "due date at the end of the clock",
                raw.as_nanos(),
                "an earlier time",
            ));
        }
    } else if raw != SimTime::START {
        return Err(input.invalid("due date of a part without one", raw.as_nanos(), 0));
    }
    Ok(attrs)
}

/// The note of a new unit of an Assembly and its main part (ADR-0054 §6).
fn encode_assembled((item, main): (ItemId, ItemId), material: MaterialId, out: &mut Encoder<'_>) {
    out.u8(ASSEMBLED);
    out.item(item);
    out.item(main);
    out.u16(material.get());
}

/// The note of the pieces of one line of what a unit gave (ADR-0055 §5).
fn encode_pieces(
    (first, count): (ItemId, u32),
    (from, material): (ItemId, MaterialId),
    out: &mut Encoder<'_>,
) {
    out.u8(PIECES);
    out.item(first);
    out.u32(count);
    out.item(from);
    out.u16(material.get());
}

fn encode_calendar_state(note: CalendarStateNote, out: &mut Encoder<'_>) {
    out.u8(CALENDAR_STATE);
    out.u8(note.state.code());
    out.u8(u8::from(note.shift.is_some()));
    out.u16(note.shift.map_or(0, |s| s.entry));
    out.u32(note.shift.map_or(0, |s| s.number));
}

/// The name of number `id`: a tag, the number, the text.
fn encode_name(tag: u8, id: u16, name: &str, out: &mut Encoder<'_>) {
    out.u8(tag);
    out.u16(id);
    out.str(name);
}

/// The tag of an `Arrive` or a `Return`: the plain one for a part never inspected, so
/// its bytes stay, the one with the quality otherwise (ADR-0035 §6), and the one with
/// quality and material wherever a part has a material (ADR-0054 §6).
fn encode_carried(
    (plain, with_quality, with_material): (u8, u8, u8),
    attrs: &ItemAttrs,
    out: &mut Encoder<'_>,
) {
    if let Some(material) = attrs.material {
        out.u8(with_material);
        encode_attrs(attrs, out);
        out.u8(attrs.quality.state().code());
        out.u32(attrs.quality.reworks());
        out.u16(material.get());
    } else if attrs.quality == Quality::UNCHECKED {
        out.u8(plain);
        encode_attrs(attrs, out);
    } else {
        out.u8(with_quality);
        encode_attrs(attrs, out);
        out.u8(attrs.quality.state().code());
        out.u32(attrs.quality.reworks());
    }
}

/// The attributes of tag 20 or 21: the plain tag's, then a quality that is not the
/// initial one and that a part can have.
fn decode_with_quality(input: &mut Decoder<'_>) -> Result<ItemAttrs, DecodeError> {
    let attrs = decode_any_quality(input)?;
    if attrs.quality == Quality::UNCHECKED {
        return Err(input.invalid(
            "quality of a part never inspected, under the tag with a quality",
            0,
            "a part inspected at least once; tags 5 and 15 carry the initial quality",
        ));
    }
    Ok(attrs)
}

/// The attributes of tag 33 or 34: any quality that a part can have, then its material.
fn decode_with_material(input: &mut Decoder<'_>) -> Result<ItemAttrs, DecodeError> {
    let mut attrs = decode_any_quality(input)?;
    attrs.material = Some(MaterialId::new(input.u16()?));
    Ok(attrs)
}

/// The plain tag's attributes, then a quality.
fn decode_any_quality(input: &mut Decoder<'_>) -> Result<ItemAttrs, DecodeError> {
    let mut attrs = decode_attrs(input)?;
    let code = input.u8()?;
    let Some(state) = QualityState::from_code(code) else {
        return Err(input.invalid("quality state", code.into(), "0 to 2"));
    };
    let reworks = input.u32()?;
    let Some(quality) = Quality::new(state, reworks) else {
        return Err(input.invalid(
            "reworks of this quality state",
            reworks.into(),
            "0 if unchecked, at least 1 if rework, at most 2^30 - 1",
        ));
    };
    attrs.quality = quality;
    Ok(attrs)
}

fn encode_inspection(record: &InspectionDecision, out: &mut Encoder<'_>) {
    out.u8(INSPECTION_DECISION);
    out.item(record.item);
    out.u8(record.outcome.code());
    out.u8(u8::from(record.retest));
    out.u8(u8::from(record.limited));
    out.u8(u8::from(record.draw.is_some()));
    out.u32(record.reworks);
    out.f64(record.bounds.scrap());
    out.f64(record.bounds.rework());
    out.f64(record.draw.unwrap_or(0.0));
}

/// A flag of tag 22: 0 or 1.
fn flag(input: &mut Decoder<'_>, what: &'static str) -> Result<bool, DecodeError> {
    match input.u8()? {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(input.invalid(what, other.into(), "0 or 1")),
    }
}

/// Tag 22, refusing every combination of fields that disagree, so each meaning has
/// one encoding (ADR-0035 §6).
fn decode_inspection(input: &mut Decoder<'_>) -> Result<InspectionDecision, DecodeError> {
    let item = input.item()?;
    let code = input.u8()?;
    let Some(outcome) = Outcome::from_code(code) else {
        return Err(input.invalid("inspection outcome", code.into(), "0 to 2"));
    };
    let retest = flag(input, "retest flag")?;
    let limited = flag(input, "limited flag")?;
    let drawn = flag(input, "drawn flag")?;
    let reworks = input.u32()?;
    if retest && reworks == 0 {
        return Err(input.invalid(
            "reworks of a retest",
            0,
            "at least 1: a retest is of a part back from rework",
        ));
    }
    if reworks > Quality::MAX_REWORKS {
        return Err(input.invalid("reworks", reworks.into(), "at most 2^30 - 1"));
    }
    let (c1, c2) = (input.f64()?, input.f64()?);
    let Some(bounds) = OutcomeBounds::new(c1, c2) else {
        return Err(input.invalid("outcome bounds", c2.to_bits(), "0 <= c1 <= c2 <= 1"));
    };
    let raw = input.f64()?;
    let draw = match (drawn, bounds.certain()) {
        (false, Some(_)) if raw.to_bits() == 0 => None,
        (false, Some(_)) => {
            return Err(input.invalid("draw of an outcome not drawn", raw.to_bits(), 0));
        }
        (false, None) => {
            return Err(input.invalid(
                "drawn flag of uncertain bounds",
                0,
                "1: bounds that leave doubt are drawn against",
            ));
        }
        (true, Some(_)) => {
            return Err(input.invalid(
                "drawn flag of certain bounds",
                1,
                "0: bounds that leave no doubt draw nothing",
            ));
        }
        (true, None) if raw > 0.0 && raw < 1.0 => Some(raw),
        (true, None) => {
            return Err(input.invalid("draw", raw.to_bits(), "a number in (0, 1)"));
        }
    };
    let record = InspectionDecision {
        item,
        outcome,
        retest,
        limited,
        reworks,
        bounds,
        draw,
    };
    match record.recomputed() {
        Some(recomputed) if recomputed == outcome => Ok(record),
        Some(recomputed) => Err(input.invalid(
            "inspection outcome its fields do not give",
            outcome.code().into(),
            recomputed.code(),
        )),
        None => Err(input.invalid(
            "limited flag of an outcome that was no rework",
            1,
            "0: `max_reworks` turns only a rework into scrap",
        )),
    }
}

fn encode_status(status: &TargetStatus, out: &mut Encoder<'_>) {
    out.u8(STATUS);
    out.u8(u8::from(status.room) | u8::from(status.accept_follows) << 1);
    out.u64(status.queue);
    out.u32(status.running);
    // The low and the high half of the 128 bits.
    let worked = status.worked.to_le_bytes();
    let (low, high) = worked.split_at(8);
    let half = |bytes: &[u8]| {
        let mut word = [0; 8];
        word.copy_from_slice(bytes);
        u64::from_le_bytes(word)
    };
    out.u64(half(low));
    out.u64(half(high));
    out.bool(status.follows.is_some());
    out.u16(status.follows.map_or(0, VariantId::get));
}

fn decode_status(input: &mut Decoder<'_>) -> Result<TargetStatus, DecodeError> {
    let room = input.u8()?;
    if room > 3 {
        return Err(input.invalid("room", room.into(), "0 to 3"));
    }
    let queue = input.u64()?;
    let running = input.u32()?;
    let low = u128::from(input.u64()?);
    let high = u128::from(input.u64()?);
    let has_follows = input.bool()?;
    let raw = input.u16()?;
    let follows = if has_follows {
        Some(VariantId::new(raw))
    } else if raw == 0 {
        None
    } else {
        return Err(input.invalid("variant of a status that follows none", raw.into(), 0));
    };
    Ok(TargetStatus {
        room: room & 1 == 1,
        accept_follows: room & 2 == 2,
        queue,
        running,
        worked: high << 64 | low,
        follows,
    })
}

fn encode_offered(unit: &OfferedUnit, out: &mut Encoder<'_>) {
    out.u8(OFFER_OF);
    out.bool(unit.item.is_some());
    out.u64(unit.item.map_or(0, ItemId::as_u64));
    out.u16(unit.variant.get());
    out.u8(unit.priority);
    out.bool(unit.due.is_some());
    out.time(unit.due.unwrap_or(SimTime::START));
    out.time(unit.since);
}

fn decode_offered(input: &mut Decoder<'_>) -> Result<OfferedUnit, DecodeError> {
    let item = optional_item(input)?;
    let variant = VariantId::new(input.u16()?);
    let priority = input.u8()?;
    let has_due = input.bool()?;
    let raw = input.time()?;
    let due = if has_due {
        Some(raw)
    } else if raw == SimTime::START {
        None
    } else {
        return Err(input.invalid("due date of a part without one", raw.as_nanos(), 0));
    };
    Ok(OfferedUnit {
        item,
        variant,
        priority,
        due,
        since: input.time()?,
    })
}

fn optional_item(input: &mut Decoder<'_>) -> Result<Option<ItemId>, DecodeError> {
    let has_item = input.bool()?;
    let raw = input.u64()?;
    if has_item {
        Ok(Some(ItemId::from_raw(raw)))
    } else if raw == 0 {
        Ok(None)
    } else {
        Err(input.invalid("item of a unit without one", raw, 0))
    }
}

fn encode_route(record: &RouteDecision, out: &mut Encoder<'_>) {
    out.u8(ROUTE_DECISION);
    out.u8(record.rule.code());
    out.item(record.item);
    out.u32(record.edge);
    out.u16(record.chosen);
    out.bool(record.crossed);
    out.u64(record.detail);
    out.u16(count(record.candidates.len()));
    for candidate in &record.candidates {
        out.u32(candidate.id);
        out.u8(match candidate.room {
            Some(false) => 0,
            Some(true) => 1,
            None => 2,
        });
        out.u64(candidate.key);
    }
}

fn decode_route(input: &mut Decoder<'_>) -> Result<RouteDecision, DecodeError> {
    let code = input.u8()?;
    let Some(rule) = RouteRule::from_code(code) else {
        return Err(input.invalid("route rule", code.into(), "0 to 5"));
    };
    let item = input.item()?;
    let edge = input.u32()?;
    let chosen = input.u16()?;
    let crossed = input.bool()?;
    let detail = input.u64()?;
    let mut candidates = Vec::new();
    for _ in 0..input.u16()? {
        let id = input.u32()?;
        let room = match input.u8()? {
            0 => Some(false),
            1 => Some(true),
            2 => None,
            other => return Err(input.invalid("room of a candidate", other.into(), "0 to 2")),
        };
        let key = input.u64()?;
        candidates.push(RouteCandidate { id, room, key });
    }
    Ok(RouteDecision {
        rule,
        item,
        edge,
        chosen,
        crossed,
        detail,
        candidates,
    })
}

fn encode_dispatch(record: &DispatchDecision, out: &mut Encoder<'_>) {
    out.u8(DISPATCH_DECISION);
    out.u8(dispatch_code(record.rule));
    out.component(record.taker);
    out.u64(record.total);
    out.u16(count(record.candidates.len()));
    for candidate in &record.candidates {
        out.component(candidate.from);
        out.bool(candidate.item.is_some());
        out.u64(candidate.item.map_or(0, ItemId::as_u64));
        out.u64(candidate.key);
        out.time(candidate.since);
    }
}

fn decode_dispatch(input: &mut Decoder<'_>) -> Result<DispatchDecision, DecodeError> {
    let code = input.u8()?;
    let Some(rule) = dispatch_rule(code) else {
        return Err(input.invalid("dispatching rule", code.into(), "0 to 4"));
    };
    let taker = input.component()?;
    let total = input.u64()?;
    let mut candidates = Vec::new();
    for _ in 0..input.u16()? {
        let from = input.component()?;
        let item = optional_item(input)?;
        let key = input.u64()?;
        let since = input.time()?;
        candidates.push(DispatchCandidate {
            from,
            item,
            key,
            since,
        });
    }
    Ok(DispatchDecision {
        rule,
        taker,
        total,
        candidates,
    })
}

fn encode_order_name(order: u32, id: &str, out: &mut Encoder<'_>) {
    out.u8(ORDER_NAME);
    out.u32(order);
    out.str(id);
}

fn encode_released(item: ItemId, order: u32, out: &mut Encoder<'_>) {
    out.u8(RELEASED);
    out.item(item);
    out.u32(order);
}

fn encode_cycle_started(item: ItemId, work: Option<SimDuration>, out: &mut Encoder<'_>) {
    out.u8(CYCLE_STARTED);
    out.item(item);
    out.bool(work.is_some());
    out.u64(work.map_or(0, SimDuration::as_nanos));
}

fn optional_work(input: &mut Decoder<'_>) -> Result<Option<SimDuration>, DecodeError> {
    let has_work = input.bool()?;
    let raw = input.u64()?;
    if has_work {
        Ok(Some(SimDuration::from_nanos(raw)))
    } else if raw == 0 {
        Ok(None)
    } else {
        Err(input.invalid("working time of a cycle without one", raw, 0))
    }
}

fn encode_stop_edge((entry, stop): (u16, u16), begins: bool, out: &mut Encoder<'_>) {
    out.u8(PLANNED_STOP_EDGE);
    out.u16(entry);
    out.u16(stop);
    out.u8(u8::from(begins));
}

fn encode_stop_name((entry, stop): (u16, u16), name: &str, out: &mut Encoder<'_>) {
    out.u8(PLANNED_STOP_NAME);
    out.u16(entry);
    out.u16(stop);
    out.str(name);
}

fn encode_edge_condition(edge: u32, text: &str, out: &mut Encoder<'_>) {
    out.u8(EDGE_CONDITION);
    out.u32(edge);
    out.str(text);
}

fn encode_setup_together(setup: JointSetup, out: &mut Encoder<'_>) {
    encode_change(SETUP_TOGETHER, setup.from, setup.to, out);
    out.u64(setup.duration.as_nanos());
}

/// The messages of a station's stops (ADR-0067): tag, position of the kind, then the rest.
fn encode_station_stop_name((stop, planned): (u16, bool), name: &str, out: &mut Encoder<'_>) {
    out.u8(STATION_STOP_NAME);
    out.u16(stop);
    out.u8(u8::from(planned));
    out.str(name);
}

fn encode_station_stop(kind: u16, step: StopStep, out: &mut Encoder<'_>) {
    out.u8(STATION_STOP);
    out.u16(kind);
    out.u8(step.code());
}

/// The messages of a station's stops, by their tag (ADR-0067).
fn decode_stop_message(tag: u8, input: &mut Decoder<'_>) -> Result<FlowMessage, DecodeError> {
    Ok(match tag {
        STOP_DUE => FlowMessage::StopDue,
        STOP_OVER => FlowMessage::StopOver,
        STATION_STOP_NAME => FlowMessage::StationStopName {
            stop: input.u16()?,
            planned: flag(input, "planned flag")?,
            name: input.str()?.to_owned(),
        },
        STATION_STOP => {
            let kind = input.u16()?;
            let code = input.u8()?;
            let step = StopStep::from_code(code)
                .ok_or_else(|| input.invalid("step of a stop", code.into(), "0 to 3"))?;
            FlowMessage::StationStop { stop: kind, step }
        }
        _ => return decode_people_message(tag, input),
    })
}

fn encode_task(task: StationTask, out: &mut Encoder<'_>) {
    let (kind, number) = task.code();
    out.u8(kind);
    out.u16(number);
}

fn decode_task(input: &mut Decoder<'_>) -> Result<StationTask, DecodeError> {
    let kind = input.u8()?;
    let number = input.u16()?;
    if kind > 5 {
        return Err(input.invalid("task of a station", kind.into(), "0 to 5"));
    }
    StationTask::from_code(kind, number)
        .ok_or_else(|| input.invalid("number of a task that is no stop", number.into(), 0))
}

fn encode_walk_over(person: u16, out: &mut Encoder<'_>) {
    out.u8(WALK_OVER);
    out.u16(person);
}

/// A tag with a call of a station (ADR-0068 §6).
pub(crate) fn encode_call(tag: u8, call: u32, out: &mut Encoder<'_>) {
    out.u8(tag);
    out.u32(call);
}

fn encode_people_wanted(call: u32, task: StationTask, out: &mut Encoder<'_>) {
    encode_call(PEOPLE_WANTED, call, out);
    encode_task(task, out);
}

fn encode_person_goes(
    (station, call): (ComponentId, u32),
    task: StationTask,
    more: bool,
    out: &mut Encoder<'_>,
) {
    out.u8(PERSON_GOES);
    out.component(station);
    out.u32(call);
    encode_task(task, out);
    out.bool(more);
}

fn encode_people_return(station: ComponentId, call: u32, out: &mut Encoder<'_>) {
    out.u8(PEOPLE_RETURN);
    out.component(station);
    out.u32(call);
}

fn encode_group_works(works: bool, leave: bool, out: &mut Encoder<'_>) {
    out.u8(GROUP_WORKS);
    out.u8(u8::from(works));
    out.u8(u8::from(leave));
}

fn encode_people_there(people: u16, leave: bool, out: &mut Encoder<'_>) {
    out.u8(PEOPLE_THERE);
    out.u16(people);
    out.u8(u8::from(leave));
}

fn encode_person_state(note: PersonStateNote, out: &mut Encoder<'_>) {
    out.u8(PERSON_STATE);
    out.u16(note.person);
    out.u8(note.state.code());
    if let Some((station, task)) = note.at {
        out.component(station);
        encode_task(task, out);
    }
}

/// Tag 65: a station and a task exactly for one who walks or works.
fn decode_person_state(input: &mut Decoder<'_>) -> Result<PersonStateNote, DecodeError> {
    let person = input.u16()?;
    let code = input.u8()?;
    let state = PersonState::from_code(code)
        .ok_or_else(|| input.invalid("state of a person", code.into(), "0 to 4"))?;
    let at = if state.is_on_a_task() {
        Some((input.component()?, decode_task(input)?))
    } else {
        None
    };
    Ok(PersonStateNote { person, state, at })
}

/// Tag 81: what a unit at the start is; such a unit has no due date and no quality.
fn encode_at_start(item: ItemId, attrs: &ItemAttrs, out: &mut Encoder<'_>) {
    out.u8(AT_START);
    out.item(item);
    out.u16(attrs.variant.get());
    out.u8(attrs.priority);
    out.bool(attrs.material.is_some());
    out.u16(attrs.material.map_or(0, MaterialId::get));
}

fn decode_at_start(input: &mut Decoder<'_>) -> Result<FlowMessage, DecodeError> {
    let item = input.item()?;
    let variant = VariantId::new(input.u16()?);
    let mut attrs = ItemAttrs::new(variant, input.u8()?);
    let has_material = input.bool()?;
    let material = input.u16()?;
    if has_material {
        attrs.material = Some(MaterialId::new(material));
    } else if material != 0 {
        return Err(input.invalid("material of a unit without one", material.into(), 0));
    }
    Ok(FlowMessage::AtStart {
        item,
        attrs: Box::new(attrs),
    })
}

/// The messages about people, by their tag (ADR-0068 §6).
fn decode_people_message(tag: u8, input: &mut Decoder<'_>) -> Result<FlowMessage, DecodeError> {
    Ok(match tag {
        PEOPLE_WANTED => FlowMessage::PeopleWanted {
            call: input.u32()?,
            task: decode_task(input)?,
        },
        PEOPLE_RELEASED => FlowMessage::PeopleReleased { call: input.u32()? },
        PEOPLE_DUE => FlowMessage::PeopleDue,
        PERSON_GOES => FlowMessage::PersonGoes {
            station: input.component()?,
            call: input.u32()?,
            task: decode_task(input)?,
            more: input.bool()?,
        },
        PEOPLE_RETURN => FlowMessage::PeopleReturn {
            station: input.component()?,
            call: input.u32()?,
        },
        WALK_OVER => FlowMessage::WalkOver {
            person: input.u16()?,
        },
        PERSON_ARRIVED => FlowMessage::PersonArrived { call: input.u32()? },
        PEOPLE_LEFT => FlowMessage::PeopleLeft { call: input.u32()? },
        GROUP_WORKS => {
            let works = flag(input, "works flag")?;
            let leave = flag(input, "leave flag")?;
            if works && leave {
                return Err(input.invalid("leave flag of a group that begins to work", 1, 0));
            }
            FlowMessage::GroupWorks { works, leave }
        }
        PERSON_STATE => FlowMessage::PersonState(decode_person_state(input)?),
        STEP_DONE => FlowMessage::StepDone,
        PRESENCE_DUE => FlowMessage::PresenceDue,
        PEOPLE_THERE => FlowMessage::PeopleThere {
            people: input.u16()?,
            leave: flag(input, "leave flag")?,
        },
        AT_START => decode_at_start(input)?,
        _ => FlowMessage::Equipment(EquipmentMessage::decode(tag, input)?),
    })
}

impl TraceMessage for FlowMessage {
    /// The encoding of ADR-0022 §9 and ADR-0023 §10: a tag `u8`, then its fields.
    const FORMAT: &'static str = "taktsim-components/4";

    fn encode(&self, out: &mut Encoder<'_>) {
        match self {
            Self::Failure => out.u8(FAILURE),
            Self::Repaired => out.u8(REPAIRED),
            Self::CycleDone { item } => encode_cycle_done(*item, out),
            Self::SetupDone => out.u8(SETUP_DONE),
            Self::NextArrival => out.u8(NEXT_ARRIVAL),
            Self::Arrive(attrs) => {
                encode_carried((ARRIVE, ARRIVE_QUALITY, ARRIVE_MATERIAL), attrs, out);
            }
            Self::Accept => out.u8(ACCEPT),
            Self::Decline => out.u8(DECLINE),
            Self::Offer => out.u8(OFFER),
            Self::Withdraw => out.u8(WITHDRAW),
            Self::MachineState(note) => encode_machine_state(*note, out),
            Self::SourceState(note) => {
                encode_code(SOURCE_STATE, note.state.code(), out);
                out.u32(note.held);
            }
            Self::VariantName { id, name } => encode_name(VARIANT_NAME, id.get(), name, out),
            Self::Status(status) => encode_status(status, out),
            Self::OfferOf(unit) => encode_offered(unit, out),
            Self::Return(attrs) => {
                encode_carried((RETURN, RETURN_QUALITY, RETURN_MATERIAL), attrs, out);
            }
            Self::RouteDecision(record) => encode_route(record, out),
            Self::DispatchDecision(record) => encode_dispatch(record, out),
            Self::EdgeCondition { edge, text } => encode_edge_condition(*edge, text, out),
            Self::Pick => out.u8(PICK),
            Self::InspectionDecision(record) => encode_inspection(record, out),
            Self::CalendarTick => out.u8(CALENDAR_TICK),
            Self::OffBegins => out.u8(OFF_BEGINS),
            Self::OffEnds => out.u8(OFF_ENDS),
            Self::CalendarState(note) => encode_calendar_state(*note, out),
            Self::ShiftName { entry, name } => encode_name(SHIFT_NAME, *entry, name, out),
            Self::Changeover { from, to } => encode_change(CHANGEOVER, *from, *to, out),
            Self::StopBegins => out.u8(STOP_BEGINS),
            Self::StopEnds => out.u8(STOP_ENDS),
            Self::PlannedStopEdge {
                entry,
                stop,
                begins,
            } => encode_stop_edge((*entry, *stop), *begins, out),
            Self::PlannedStopName { entry, stop, name } => {
                encode_stop_name((*entry, *stop), name, out);
            }
            Self::MaterialName { id, name } => encode_name(MATERIAL_NAME, id.get(), name, out),
            Self::Assembled {
                item,
                main,
                material,
            } => encode_assembled((*item, *main), *material, out),
            Self::Pieces {
                first,
                count,
                from,
                material,
            } => encode_pieces((*first, *count), (*from, *material), out),
            Self::OrderName { order, id } => encode_order_name(*order, id, out),
            Self::Released { item, order } => encode_released(*item, *order, out),
            Self::StationReport(report) => encode_report(*report, out),
            Self::TaktOver => out.u8(TAKT_OVER),
            Self::ExitOpen { open } => encode_code(EXIT_OPEN, u8::from(*open), out),
            Self::Advance => out.u8(ADVANCE),
            Self::LineState(state) => encode_code(LINE_STATE, state.code(), out),
            Self::LineStop { station, begins } => encode_line_stop(*station, *begins, out),
            Self::SetupWanted { from, to } => encode_change(SETUP_WANTED, *from, *to, out),
            Self::SetupTogether(setup) => encode_setup_together(*setup, out),
            Self::SetupOver => out.u8(SETUP_OVER),
            Self::StartWork => out.u8(START_WORK),
            Self::CycleStarted { item, work } => encode_cycle_started(*item, *work, out),
            Self::TaktStarted => out.u8(TAKT_STARTED),
            Self::StopDue => out.u8(STOP_DUE),
            Self::StopOver => out.u8(STOP_OVER),
            Self::StationStopName {
                stop,
                planned,
                name,
            } => encode_station_stop_name((*stop, *planned), name, out),
            Self::StationStop { stop, step } => encode_station_stop(*stop, *step, out),
            Self::PeopleWanted { call, task } => encode_people_wanted(*call, *task, out),
            Self::PeopleReleased { call } => encode_call(PEOPLE_RELEASED, *call, out),
            Self::PeopleDue => out.u8(PEOPLE_DUE),
            Self::PersonGoes {
                station,
                call,
                task,
                more,
            } => encode_person_goes((*station, *call), *task, *more, out),
            Self::PeopleReturn { station, call } => encode_people_return(*station, *call, out),
            Self::WalkOver { person } => encode_walk_over(*person, out),
            Self::PersonArrived { call } => encode_call(PERSON_ARRIVED, *call, out),
            Self::PeopleLeft { call } => encode_call(PEOPLE_LEFT, *call, out),
            Self::GroupWorks { works, leave } => encode_group_works(*works, *leave, out),
            Self::PersonState(note) => encode_person_state(*note, out),
            Self::PresenceDue => out.u8(PRESENCE_DUE),
            Self::PeopleThere { people, leave } => encode_people_there(*people, *leave, out),
            Self::StepDone => out.u8(STEP_DONE),
            Self::Equipment(message) => message.encode(out),
            Self::AtStart { item, attrs } => encode_at_start(*item, attrs, out),
        }
    }

    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag = input.u8()?;
        Ok(match tag {
            FAILURE => Self::Failure,
            REPAIRED => Self::Repaired,
            CYCLE_DONE => Self::CycleDone {
                item: input.item()?,
            },
            SETUP_DONE => Self::SetupDone,
            NEXT_ARRIVAL => Self::NextArrival,
            ARRIVE => Self::Arrive(decode_attrs(input)?),
            ACCEPT => Self::Accept,
            DECLINE => Self::Decline,
            OFFER => Self::Offer,
            WITHDRAW => Self::Withdraw,
            MACHINE_STATE => Self::MachineState(decode_machine_state(input)?),
            SOURCE_STATE => Self::SourceState(decode_source_state(input)?),
            VARIANT_NAME => Self::VariantName {
                id: VariantId::new(input.u16()?),
                name: input.str()?.to_owned(),
            },
            STATUS => Self::Status(Box::new(decode_status(input)?)),
            OFFER_OF => Self::OfferOf(Box::new(decode_offered(input)?)),
            RETURN => Self::Return(decode_attrs(input)?),
            ROUTE_DECISION => Self::RouteDecision(Box::new(decode_route(input)?)),
            DISPATCH_DECISION => Self::DispatchDecision(Box::new(decode_dispatch(input)?)),
            EDGE_CONDITION => Self::EdgeCondition {
                edge: input.u32()?,
                text: input.str()?.to_owned(),
            },
            PICK => Self::Pick,
            ARRIVE_QUALITY => Self::Arrive(decode_with_quality(input)?),
            RETURN_QUALITY => Self::Return(decode_with_quality(input)?),
            INSPECTION_DECISION => Self::InspectionDecision(Box::new(decode_inspection(input)?)),
            CALENDAR_TICK => Self::CalendarTick,
            OFF_BEGINS => Self::OffBegins,
            OFF_ENDS => Self::OffEnds,
            CALENDAR_STATE => Self::CalendarState(decode_calendar_state(input)?),
            SHIFT_NAME => Self::ShiftName {
                entry: input.u16()?,
                name: input.str()?.to_owned(),
            },
            CHANGEOVER => {
                let (from, to) = decode_change(input)?;
                Self::Changeover { from, to }
            }
            STOP_BEGINS => Self::StopBegins,
            STOP_ENDS => Self::StopEnds,
            PLANNED_STOP_EDGE => Self::PlannedStopEdge {
                entry: input.u16()?,
                stop: input.u16()?,
                begins: flag(input, "begins flag")?,
            },
            PLANNED_STOP_NAME => Self::PlannedStopName {
                entry: input.u16()?,
                stop: input.u16()?,
                name: input.str()?.to_owned(),
            },
            ARRIVE_MATERIAL => Self::Arrive(decode_with_material(input)?),
            RETURN_MATERIAL => Self::Return(decode_with_material(input)?),
            MATERIAL_NAME => Self::MaterialName {
                id: MaterialId::new(input.u16()?),
                name: input.str()?.to_owned(),
            },
            ASSEMBLED => Self::Assembled {
                item: input.item()?,
                main: input.item()?,
                material: MaterialId::new(input.u16()?),
            },
            PIECES => Self::Pieces {
                first: input.item()?,
                count: input.u32()?,
                from: input.item()?,
                material: MaterialId::new(input.u16()?),
            },
            ORDER_NAME => Self::OrderName {
                order: input.u32()?,
                id: input.str()?.to_owned(),
            },
            RELEASED => Self::Released {
                item: input.item()?,
                order: input.u32()?,
            },
            line => decode_line_message(line, input)?,
        })
    }
}

/// The messages between a Line and its stations, by their tag (ADR-0057, ADR-0058).
fn decode_line_message(tag: u8, input: &mut Decoder<'_>) -> Result<FlowMessage, DecodeError> {
    Ok(match tag {
        STATION_REPORT => FlowMessage::StationReport(decode_report(input)?),
        TAKT_OVER => FlowMessage::TaktOver,
        EXIT_OPEN => FlowMessage::ExitOpen {
            open: flag(input, "open flag")?,
        },
        ADVANCE => FlowMessage::Advance,
        LINE_STATE => FlowMessage::LineState(decode_line_state(input)?),
        LINE_STOP => FlowMessage::LineStop {
            station: input.component()?,
            begins: flag(input, "begins flag")?,
        },
        SETUP_WANTED => {
            let (from, to) = decode_change(input)?;
            FlowMessage::SetupWanted { from, to }
        }
        SETUP_TOGETHER => {
            let (from, to) = decode_change(input)?;
            FlowMessage::SetupTogether(JointSetup {
                from,
                to,
                duration: SimDuration::from_nanos(input.u64()?),
            })
        }
        SETUP_OVER => FlowMessage::SetupOver,
        START_WORK => FlowMessage::StartWork,
        CYCLE_STARTED => FlowMessage::CycleStarted {
            item: input.item()?,
            work: optional_work(input)?,
        },
        TAKT_STARTED => FlowMessage::TaktStarted,
        stop => decode_stop_message(stop, input)?,
    })
}

//! What stations and equipment tell each other (ADR-0069 §6): tags 67 to 78 and 82 of the
//! messages of this package.

use taktsim_core::ItemId;
use taktsim_trace::{DecodeError, Decoder, Encoder};

use crate::message::encode_call;
use crate::state::PieceState;

/// What stations and equipment tell each other, in [`FlowMessage`](crate::FlowMessage).
///
/// ```
/// use taktsim_components::{EquipmentMessage, FlowMessage};
/// use taktsim_core::Message;
///
/// // Equipment is given out after everything else of an instant but people.
/// let due = FlowMessage::Equipment(EquipmentMessage::Due);
/// assert!(due.priority() < FlowMessage::PeopleDue.priority());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EquipmentMessage {
    /// Station → the first Equipment of the model, which gives out the pieces of all of them:
    /// the cycle of this unit needs its equipment now.
    Wanted {
        /// The number of the call at the station.
        call: u32,
        /// The unit.
        unit: ItemId,
    },
    /// The same way: the station stands still and does not wait for it any more.
    NotWanted {
        /// The call.
        call: u32,
    },
    /// Timer: equipment is given out, after everything else of the instant but people
    /// (ADR-0069 §2).
    Due,
    /// First Equipment → an Equipment: this unit has one of its pieces from now on.
    Goes {
        /// The unit.
        unit: ItemId,
    },
    /// First Equipment → station: the unit has all that its cycle needs.
    Given {
        /// The call.
        call: u32,
    },
    /// Station → the first Equipment: the cycle of this unit is over, and with it the use of
    /// what the station needed for it alone.
    WorkOver {
        /// The unit.
        unit: ItemId,
        /// Whether it was scrapped or taken apart, and gives back all it has.
        gone: bool,
    },
    /// Assembly → the first Equipment: a part is in a new unit, which has now what the part
    /// had.
    PartOf {
        /// The part.
        part: ItemId,
        /// The unit made of it.
        unit: ItemId,
    },
    /// First Equipment → an Equipment: the pieces of one unit are another's now.
    Move {
        /// Who had them.
        from: ItemId,
        /// Who has them.
        to: ItemId,
    },
    /// First Equipment → an Equipment: this unit gives back one of its pieces.
    Comes {
        /// The unit.
        unit: ItemId,
    },
    /// Timer: a piece that was given back can be used again.
    ReturnOver {
        /// Which one, by its number.
        piece: u16,
    },
    /// Equipment → the first Equipment: one more piece can be given out.
    Freed,
    /// Note: what one piece of an Equipment does, at the start and at each change.
    State(PieceStateNote),
    /// Buffer or station → the first Equipment: a unit that is there when the run starts has
    /// a piece (ADR-0076 §4).
    HasAtStart {
        /// The unit.
        unit: ItemId,
        /// The Equipment, by its place among those of the model, from 0.
        kind: u16,
        /// Whether the station needs the piece for the cycle under way alone.
        only_here: bool,
    },
}

/// What one piece of an Equipment does (ADR-0069 §6).
///
/// ```
/// use taktsim_components::{PieceState, PieceStateNote};
///
/// let note = PieceStateNote { piece: 0, state: PieceState::Free, unit: None };
/// assert_eq!(note.state.as_str(), "free");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PieceStateNote {
    /// Which one, by its number, from 0.
    pub piece: u16,
    /// What it does.
    pub state: PieceState,
    /// The unit that has it: exactly while it is held.
    pub unit: Option<ItemId>,
}

const WANTED: u8 = 67;
const NOT_WANTED: u8 = 68;
const DUE: u8 = 69;
const GOES: u8 = 70;
const GIVEN: u8 = 71;
const WORK_OVER: u8 = 72;
const PART_OF: u8 = 73;
const MOVE: u8 = 74;
const COMES: u8 = 75;
const RETURN_OVER: u8 = 76;
const FREED: u8 = 77;
const STATE: u8 = 78;
const HAS_AT_START: u8 = 82;

impl EquipmentMessage {
    /// Its name in a trace query, as those of [`FlowMessage`](crate::FlowMessage).
    pub(crate) const fn name(&self) -> &'static str {
        match self {
            Self::Wanted { .. } => "equipment_wanted",
            Self::NotWanted { .. } => "equipment_not_wanted",
            Self::Due => "equipment_due",
            Self::Goes { .. } => "piece_goes",
            Self::Given { .. } => "equipment_given",
            Self::WorkOver { .. } => "work_over",
            Self::PartOf { .. } => "part_of",
            Self::Move { .. } => "pieces_move",
            Self::Comes { .. } => "piece_comes",
            Self::ReturnOver { .. } => "return_over",
            Self::Freed => "piece_free",
            Self::State(_) => "piece_state",
            Self::HasAtStart { .. } => "has_at_start",
        }
    }

    /// Among what is due at one instant, as `FlowMessage` lists them.
    pub(crate) const fn priority(&self) -> u8 {
        match self {
            Self::ReturnOver { .. } => 1,
            Self::Wanted { .. }
            | Self::NotWanted { .. }
            | Self::Goes { .. }
            | Self::Given { .. }
            | Self::WorkOver { .. }
            | Self::PartOf { .. }
            | Self::Move { .. }
            | Self::Comes { .. }
            | Self::HasAtStart { .. }
            | Self::Freed => 5,
            Self::State(_) => 9,
            Self::Due => 11,
        }
    }

    pub(crate) fn encode(&self, out: &mut Encoder<'_>) {
        let units = |tag: u8, units: &[ItemId], out: &mut Encoder<'_>| {
            out.u8(tag);
            for unit in units {
                out.item(*unit);
            }
        };
        match self {
            Self::Wanted { call, unit } => {
                encode_call(WANTED, *call, out);
                out.item(*unit);
            }
            Self::NotWanted { call } => encode_call(NOT_WANTED, *call, out),
            Self::Due => out.u8(DUE),
            Self::Goes { unit } => units(GOES, &[*unit], out),
            Self::Given { call } => encode_call(GIVEN, *call, out),
            Self::WorkOver { unit, gone } => {
                units(WORK_OVER, &[*unit], out);
                out.bool(*gone);
            }
            Self::PartOf { part, unit } => units(PART_OF, &[*part, *unit], out),
            Self::Move { from, to } => units(MOVE, &[*from, *to], out),
            Self::Comes { unit } => units(COMES, &[*unit], out),
            Self::ReturnOver { piece } => {
                out.u8(RETURN_OVER);
                out.u16(*piece);
            }
            Self::Freed => out.u8(FREED),
            Self::State(note) => {
                out.u8(STATE);
                out.u16(note.piece);
                out.u8(note.state.code());
                if let Some(unit) = note.unit {
                    out.item(unit);
                }
            }
            Self::HasAtStart {
                unit,
                kind,
                only_here,
            } => {
                units(HAS_AT_START, &[*unit], out);
                out.u16(*kind);
                out.bool(*only_here);
            }
        }
    }

    /// The message with `tag`, the last ones of this package.
    pub(crate) fn decode(tag: u8, input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(match tag {
            WANTED => Self::Wanted {
                call: input.u32()?,
                unit: input.item()?,
            },
            NOT_WANTED => Self::NotWanted { call: input.u32()? },
            DUE => Self::Due,
            GOES => Self::Goes {
                unit: input.item()?,
            },
            GIVEN => Self::Given { call: input.u32()? },
            WORK_OVER => Self::WorkOver {
                unit: input.item()?,
                gone: input.bool()?,
            },
            PART_OF => Self::PartOf {
                part: input.item()?,
                unit: input.item()?,
            },
            MOVE => Self::Move {
                from: input.item()?,
                to: input.item()?,
            },
            COMES => Self::Comes {
                unit: input.item()?,
            },
            RETURN_OVER => Self::ReturnOver {
                piece: input.u16()?,
            },
            FREED => Self::Freed,
            STATE => Self::State(decode_state(input)?),
            HAS_AT_START => Self::HasAtStart {
                unit: input.item()?,
                kind: input.u16()?,
                only_here: input.bool()?,
            },
            other => return Err(input.invalid("FlowMessage tag", other.into(), "0 to 82")),
        })
    }
}

/// Tag 78: a unit exactly for a piece that is held.
fn decode_state(input: &mut Decoder<'_>) -> Result<PieceStateNote, DecodeError> {
    let piece = input.u16()?;
    let code = input.u8()?;
    let state = PieceState::from_code(code)
        .ok_or_else(|| input.invalid("state of a piece", code.into(), "0 to 2"))?;
    let unit = match state {
        PieceState::Held => Some(input.item()?),
        PieceState::Returning | PieceState::Free => None,
    };
    Ok(PieceStateNote { piece, state, unit })
}

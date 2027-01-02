//! The states of a machine and a Source, and which changes are allowed
//! (ADR-0022 §5, §7).

/// What a machine is doing. Computed from what it holds, never set by hand,
/// so it cannot disagree with it; the states partition time, so shares sum to
/// one (ADR-0022 §5).
///
/// ```
/// use taktsim_components::MachineState;
///
/// assert_eq!(MachineState::Down.code(), 4);
/// assert_eq!(MachineState::from_code(4), Some(MachineState::Down));
/// assert_eq!(MachineState::from_code(6), Some(MachineState::Off));
/// assert_eq!(MachineState::from_code(7), Some(MachineState::Stopped));
/// assert_eq!(MachineState::from_code(8), Some(MachineState::Unattended));
/// assert_eq!(MachineState::from_code(9), Some(MachineState::Unequipped));
/// assert_eq!(MachineState::from_code(10), None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MachineState {
    /// Waits for a part, and a Source reaches it through non-stations only: no
    /// demand.
    Idle,
    /// At least one unit is in its cycle.
    Busy,
    /// No unit in a cycle, at least one finished unit waiting: no room
    /// downstream.
    Blocked,
    /// Waits for a part, and every path from a Source passes a station: the
    /// line let it down.
    Starved,
    /// Failed, repair running. Nothing moves in or out.
    Down,
    /// A changeover is running.
    Setup,
    /// Its calendar says it is not working, and no work under way is finishing
    /// (ADR-0037 §4). First in the rule; only a machine on a calendar enters it.
    Off,
    /// Its calendar is in a planned stop that counts as a loss, and no work under way
    /// is finishing (ADR-0041 §5). It behaves as `off`, but the time is inside planned
    /// time. First in the rule, with `off`; only a machine whose calendar has such a
    /// stop enters it.
    Stopped,
    /// Its stop, repair or changeover waits for people, or for them to arrive (ADR-0068
    /// §4). Only a machine with a task that needs people enters it.
    Unattended,
    /// The cycle of its unit waits for equipment that others have (ADR-0069 §4). Only a
    /// machine that needs some enters it.
    Unequipped,
}

impl MachineState {
    /// Every state, in the order of its `state_shares` rows: `stopped`, then `off`,
    /// last (ADR-0041 §5).
    ///
    /// ```
    /// use taktsim_components::MachineState;
    ///
    /// assert_eq!(MachineState::ALL.len(), 10);
    /// assert_eq!(MachineState::ALL[0], MachineState::Idle);
    /// assert_eq!(MachineState::ALL[8], MachineState::Stopped);
    /// assert_eq!(MachineState::ALL[9], MachineState::Off);
    /// ```
    pub const ALL: [Self; 10] = [
        Self::Idle,
        Self::Busy,
        Self::Blocked,
        Self::Starved,
        Self::Down,
        Self::Setup,
        Self::Unattended,
        Self::Unequipped,
        Self::Stopped,
        Self::Off,
    ];

    /// The name of each state, in that order: `off` last, `stopped` before it; a
    /// machine lists only those it can enter (ADR-0037 §4, ADR-0041 §5).
    pub(crate) const NAMES: [&'static str; 10] = [
        Self::Idle.as_str(),
        Self::Busy.as_str(),
        Self::Blocked.as_str(),
        Self::Starved.as_str(),
        Self::Down.as_str(),
        Self::Setup.as_str(),
        Self::Unattended.as_str(),
        Self::Unequipped.as_str(),
        Self::Stopped.as_str(),
        Self::Off.as_str(),
    ];

    /// The state's code in the trace (ADR-0022 §9).
    ///
    /// ```
    /// use taktsim_components::MachineState;
    ///
    /// let codes = [MachineState::Idle, MachineState::Busy, MachineState::Blocked,
    ///     MachineState::Starved, MachineState::Down, MachineState::Setup, MachineState::Off,
    ///     MachineState::Stopped, MachineState::Unattended, MachineState::Unequipped]
    ///     .map(MachineState::code);
    /// assert_eq!(codes, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    /// ```
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Idle => 0,
            Self::Busy => 1,
            Self::Blocked => 2,
            Self::Starved => 3,
            Self::Down => 4,
            Self::Setup => 5,
            Self::Off => 6,
            Self::Stopped => 7,
            Self::Unattended => 8,
            Self::Unequipped => 9,
        }
    }

    /// The state with `code`, if there is one.
    ///
    /// ```
    /// use taktsim_components::MachineState;
    ///
    /// assert_eq!(MachineState::from_code(0), Some(MachineState::Idle));
    /// assert_eq!(MachineState::from_code(255), None);
    /// ```
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => Self::Idle,
            1 => Self::Busy,
            2 => Self::Blocked,
            3 => Self::Starved,
            4 => Self::Down,
            5 => Self::Setup,
            6 => Self::Off,
            7 => Self::Stopped,
            8 => Self::Unattended,
            9 => Self::Unequipped,
            _ => return None,
        })
    }

    /// The states this one may change to (ADR-0022 §5). `busy` never goes
    /// straight to `idle` or `starved`: a finished part always passes through
    /// `blocked`, for zero time if there is room. `idle` and `starved` never
    /// turn into each other. Every state may go to `off`, and `off` to every other,
    /// since what the machine holds when working time begins decides which (ADR-0037
    /// §4); so with `stopped`, and `off` and `stopped` go to each other (ADR-0041 §5).
    /// `unattended` ends as its people arrive or its task stands still (ADR-0068 §4),
    /// and `unequipped` as the station gets its equipment or stands still (ADR-0069 §4).
    ///
    /// ```
    /// use taktsim_components::MachineState::{Blocked, Busy, Down, Idle, Off, Setup, Stopped, Unattended};
    ///
    /// assert_eq!(Busy.successors(), [Blocked, Setup, Down, Off, Stopped, Unattended]);
    /// assert!(!Busy.successors().contains(&Idle));
    /// assert!(Off.successors().contains(&Busy) && !Off.successors().contains(&Off));
    /// assert!(Stopped.successors().contains(&Off) && !Stopped.successors().contains(&Stopped));
    /// ```
    #[must_use]
    pub const fn successors(self) -> &'static [Self] {
        match self {
            Self::Idle | Self::Starved => &[
                Self::Busy,
                Self::Setup,
                Self::Down,
                Self::Off,
                Self::Stopped,
                Self::Unattended,
                Self::Unequipped,
            ],
            Self::Setup => &[
                Self::Busy,
                Self::Down,
                Self::Off,
                Self::Stopped,
                Self::Unattended,
                Self::Unequipped,
            ],
            Self::Unattended => &[
                Self::Busy,
                Self::Down,
                Self::Setup,
                Self::Off,
                Self::Stopped,
                Self::Unequipped,
            ],
            Self::Unequipped => &[
                Self::Busy,
                Self::Down,
                Self::Off,
                Self::Stopped,
                Self::Unattended,
            ],
            Self::Busy => &[
                Self::Blocked,
                Self::Setup,
                Self::Down,
                Self::Off,
                Self::Stopped,
                Self::Unattended,
            ],
            Self::Blocked => &[
                Self::Busy,
                Self::Setup,
                Self::Idle,
                Self::Starved,
                Self::Down,
                Self::Off,
                Self::Stopped,
                Self::Unattended,
                Self::Unequipped,
            ],
            Self::Down => &[
                Self::Idle,
                Self::Starved,
                Self::Busy,
                Self::Blocked,
                Self::Setup,
                Self::Off,
                Self::Stopped,
                Self::Unattended,
                Self::Unequipped,
            ],
            Self::Off => &[
                Self::Idle,
                Self::Busy,
                Self::Blocked,
                Self::Starved,
                Self::Down,
                Self::Setup,
                Self::Stopped,
                Self::Unattended,
                Self::Unequipped,
            ],
            Self::Stopped => &[
                Self::Idle,
                Self::Busy,
                Self::Blocked,
                Self::Starved,
                Self::Down,
                Self::Setup,
                Self::Off,
                Self::Unattended,
                Self::Unequipped,
            ],
        }
    }

    /// The state's name, as in the model's documents.
    ///
    /// ```
    /// assert_eq!(taktsim_components::MachineState::Starved.as_str(), "starved");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Busy => "busy",
            Self::Blocked => "blocked",
            Self::Starved => "starved",
            Self::Down => "down",
            Self::Setup => "setup",
            Self::Off => "off",
            Self::Stopped => "stopped",
            Self::Unattended => "unattended",
            Self::Unequipped => "unequipped",
        }
    }
}

/// What one piece of an Equipment does (ADR-0069 §7).
///
/// ```
/// use taktsim_components::PieceState;
///
/// assert_eq!(PieceState::from_code(1), Some(PieceState::Returning));
/// assert_eq!(PieceState::from_code(3), None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PieceState {
    /// A unit has it, at a station or on its way.
    Held,
    /// It was given back and cannot be used yet.
    Returning,
    /// A station can have it.
    Free,
}

impl PieceState {
    /// The name of each state, in the order of an Equipment's `state_shares` rows.
    pub(crate) const NAMES: [&'static str; 3] = [
        Self::Held.as_str(),
        Self::Returning.as_str(),
        Self::Free.as_str(),
    ];

    /// The state's code in the trace.
    ///
    /// ```
    /// assert_eq!(taktsim_components::PieceState::Free.code(), 2);
    /// ```
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Held => 0,
            Self::Returning => 1,
            Self::Free => 2,
        }
    }

    /// The state with `code`, if there is one.
    ///
    /// ```
    /// use taktsim_components::PieceState;
    ///
    /// assert_eq!(PieceState::from_code(0), Some(PieceState::Held));
    /// ```
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Held),
            1 => Some(Self::Returning),
            2 => Some(Self::Free),
            _ => None,
        }
    }

    /// The state's name.
    ///
    /// ```
    /// assert_eq!(taktsim_components::PieceState::Held.as_str(), "held");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Held => "held",
            Self::Returning => "returning",
            Self::Free => "free",
        }
    }
}

/// What one person of a group does (ADR-0068 §7).
///
/// ```
/// use taktsim_components::PersonState;
///
/// assert_eq!(PersonState::from_code(1), Some(PersonState::Walking));
/// assert!(PersonState::Walking.is_on_a_task() && !PersonState::Free.is_on_a_task());
/// assert_eq!(PersonState::from_code(5), None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PersonState {
    /// At a station: works, or waits there for a second person the task needs.
    Busy,
    /// On the way to a station.
    Walking,
    /// At work, with nothing to do.
    Free,
    /// Out of working time.
    Off,
    /// Working time, but they are not there (ADR-0074 §5).
    Missing,
}

impl PersonState {
    /// The name of each state, in the order of a group's `state_shares` rows.
    pub(crate) const NAMES: [&'static str; 5] = [
        Self::Busy.as_str(),
        Self::Walking.as_str(),
        Self::Free.as_str(),
        Self::Missing.as_str(),
        Self::Off.as_str(),
    ];

    /// The state's code in the trace.
    ///
    /// ```
    /// assert_eq!(taktsim_components::PersonState::Off.code(), 3);
    /// ```
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Busy => 0,
            Self::Walking => 1,
            Self::Free => 2,
            Self::Off => 3,
            Self::Missing => 4,
        }
    }

    /// The state with `code`, if there is one.
    ///
    /// ```
    /// use taktsim_components::PersonState;
    ///
    /// assert_eq!(PersonState::from_code(0), Some(PersonState::Busy));
    /// ```
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Busy),
            1 => Some(Self::Walking),
            2 => Some(Self::Free),
            3 => Some(Self::Off),
            4 => Some(Self::Missing),
            _ => None,
        }
    }

    /// The state's name.
    ///
    /// ```
    /// assert_eq!(taktsim_components::PersonState::Walking.as_str(), "walking");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Busy => "busy",
            Self::Walking => "walking",
            Self::Free => "free",
            Self::Off => "off",
            Self::Missing => "missing",
        }
    }

    /// Whether they walk to a station or are there.
    ///
    /// ```
    /// assert!(taktsim_components::PersonState::Busy.is_on_a_task());
    /// ```
    #[must_use]
    pub const fn is_on_a_task(self) -> bool {
        match self {
            Self::Busy | Self::Walking => true,
            Self::Free | Self::Off | Self::Missing => false,
        }
    }
}

/// What a Source is doing. A Buffer has no state; its fill says everything.
///
/// ```
/// use taktsim_components::SourceState;
///
/// assert_eq!(SourceState::from_code(1), Some(SourceState::Blocked));
/// assert_eq!(SourceState::Blocked.code(), 1);
/// assert_eq!(SourceState::from_code(2), Some(SourceState::Off));
/// assert_eq!(SourceState::from_code(3), Some(SourceState::Stopped));
/// assert_eq!(SourceState::from_code(4), None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourceState {
    /// Its interval runs, or it makes parts on demand. It holds nothing.
    Waiting,
    /// It holds parts that have not left.
    Blocked,
    /// Its calendar says it is not working: its interval stands still and it
    /// creates nothing (ADR-0037 §4, §5).
    Off,
    /// Its calendar is in a planned stop that counts as a loss: it behaves as `off`
    /// (ADR-0041 §5).
    Stopped,
}

impl SourceState {
    /// Every state, in the order of its `state_shares` rows.
    ///
    /// ```
    /// use taktsim_components::SourceState;
    ///
    /// assert_eq!(
    ///     SourceState::ALL,
    ///     [SourceState::Waiting, SourceState::Blocked, SourceState::Stopped, SourceState::Off]
    /// );
    /// ```
    pub const ALL: [Self; 4] = [Self::Waiting, Self::Blocked, Self::Stopped, Self::Off];

    /// The name of each state, in that order: `off` last, `stopped` before it
    /// (ADR-0037 §4, ADR-0041 §5).
    pub(crate) const NAMES: [&'static str; 4] = [
        Self::Waiting.as_str(),
        Self::Blocked.as_str(),
        Self::Stopped.as_str(),
        Self::Off.as_str(),
    ];

    /// The state's code in the trace (ADR-0022 §9).
    ///
    /// ```
    /// assert_eq!(taktsim_components::SourceState::Waiting.code(), 0);
    /// ```
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Waiting => 0,
            Self::Blocked => 1,
            Self::Off => 2,
            Self::Stopped => 3,
        }
    }

    /// The state with `code`, if there is one.
    ///
    /// ```
    /// use taktsim_components::SourceState;
    ///
    /// assert_eq!(SourceState::from_code(0), Some(SourceState::Waiting));
    /// ```
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Waiting),
            1 => Some(Self::Blocked),
            2 => Some(Self::Off),
            3 => Some(Self::Stopped),
            _ => None,
        }
    }

    /// The state's name.
    ///
    /// ```
    /// assert_eq!(taktsim_components::SourceState::Blocked.as_str(), "blocked");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Blocked => "blocked",
            Self::Off => "off",
            Self::Stopped => "stopped",
        }
    }
}

/// What a shift calendar says: working time, a break inside a shift, a planned stop
/// inside a shift, or time off (ADR-0037 §4, ADR-0041 §4).
///
/// ```
/// use taktsim_components::CalendarState;
///
/// assert_eq!(CalendarState::Break.code(), 1);
/// assert_eq!(CalendarState::from_code(2), Some(CalendarState::Off));
/// assert_eq!(CalendarState::from_code(3), Some(CalendarState::PlannedStop));
/// assert_eq!(CalendarState::from_code(4), None);
/// assert_eq!(CalendarState::Working.as_str(), "working");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CalendarState {
    /// Inside a shift, outside its breaks.
    Working,
    /// A break inside a shift.
    Break,
    /// No shift: between shifts, or a holiday.
    Off,
    /// Inside a shift, outside its breaks, in a planned stop that was taken
    /// (ADR-0041 §4).
    PlannedStop,
}

impl CalendarState {
    /// Every state, in the order of its `state_shares` rows: `planned_stop` after
    /// `break`, `off` last (ADR-0041 §5).
    ///
    /// ```
    /// use taktsim_components::CalendarState;
    ///
    /// assert_eq!(CalendarState::ALL.len(), 4);
    /// assert_eq!(CalendarState::ALL[2], CalendarState::PlannedStop);
    /// ```
    pub const ALL: [Self; 4] = [Self::Working, Self::Break, Self::PlannedStop, Self::Off];

    /// The name of each state, in that order; a calendar lists only those it can
    /// enter.
    pub(crate) const NAMES: [&'static str; 4] = [
        Self::Working.as_str(),
        Self::Break.as_str(),
        Self::PlannedStop.as_str(),
        Self::Off.as_str(),
    ];

    /// The state's code in the trace (ADR-0037 §6).
    ///
    /// ```
    /// assert_eq!(taktsim_components::CalendarState::Off.code(), 2);
    /// ```
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Working => 0,
            Self::Break => 1,
            Self::Off => 2,
            Self::PlannedStop => 3,
        }
    }

    /// The state with `code`, if there is one.
    ///
    /// ```
    /// use taktsim_components::CalendarState;
    ///
    /// assert_eq!(CalendarState::from_code(0), Some(CalendarState::Working));
    /// ```
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Working),
            1 => Some(Self::Break),
            2 => Some(Self::Off),
            3 => Some(Self::PlannedStop),
            _ => None,
        }
    }

    /// The state's name.
    ///
    /// ```
    /// assert_eq!(taktsim_components::CalendarState::Break.as_str(), "break");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Break => "break",
            Self::Off => "off",
            Self::PlannedStop => "planned_stop",
        }
    }
}

/// What a Line is doing (ADR-0057 §5): worked out from what its stations report.
///
/// ```
/// use taktsim_components::LineState;
///
/// assert_eq!(LineState::Overrun.code(), 2);
/// assert_eq!(LineState::from_code(6), Some(LineState::Stopped));
/// assert_eq!(LineState::from_code(8), None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LineState {
    /// No unit is on the line.
    Empty,
    /// The takt is not over.
    Running,
    /// The takt is over and a station is not finished.
    Overrun,
    /// Every station is finished and the component behind has no room.
    Blocked,
    /// A station is down.
    Down,
    /// A station is outside its working time, but for a planned stop that counts as a
    /// loss.
    Off,
    /// A station is in a planned stop that counts as a loss.
    Stopped,
    /// Its stations change over together (ADR-0058 §5).
    Setup,
}

impl LineState {
    /// Every state, in the order of its `state_shares` rows.
    ///
    /// ```
    /// use taktsim_components::LineState;
    ///
    /// assert_eq!(LineState::ALL[0], LineState::Running);
    /// assert_eq!(LineState::ALL[7], LineState::Off);
    /// ```
    pub const ALL: [Self; 8] = [
        Self::Running,
        Self::Overrun,
        Self::Blocked,
        Self::Empty,
        Self::Setup,
        Self::Down,
        Self::Stopped,
        Self::Off,
    ];

    /// The name of each state, in that order; a line lists only those it can enter.
    pub(crate) const NAMES: [&'static str; 8] = [
        Self::Running.as_str(),
        Self::Overrun.as_str(),
        Self::Blocked.as_str(),
        Self::Empty.as_str(),
        Self::Setup.as_str(),
        Self::Down.as_str(),
        Self::Stopped.as_str(),
        Self::Off.as_str(),
    ];

    /// The state's code in the trace.
    ///
    /// ```
    /// assert_eq!(taktsim_components::LineState::Empty.code(), 0);
    /// ```
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Empty => 0,
            Self::Running => 1,
            Self::Overrun => 2,
            Self::Blocked => 3,
            Self::Down => 4,
            Self::Off => 5,
            Self::Stopped => 6,
            Self::Setup => 7,
        }
    }

    /// The state with `code`, if there is one.
    ///
    /// ```
    /// use taktsim_components::LineState;
    ///
    /// assert_eq!(LineState::from_code(1), Some(LineState::Running));
    /// ```
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Empty),
            1 => Some(Self::Running),
            2 => Some(Self::Overrun),
            3 => Some(Self::Blocked),
            4 => Some(Self::Down),
            5 => Some(Self::Off),
            6 => Some(Self::Stopped),
            7 => Some(Self::Setup),
            _ => None,
        }
    }

    /// The state's name.
    ///
    /// ```
    /// assert_eq!(taktsim_components::LineState::Overrun.as_str(), "overrun");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Running => "running",
            Self::Overrun => "overrun",
            Self::Blocked => "blocked",
            Self::Down => "down",
            Self::Off => "off",
            Self::Stopped => "stopped",
            Self::Setup => "setup",
        }
    }
}

//! The quality state a part carries, and how an inspection decides its outcome
//! (ADR-0035 §2, §3).

use std::fmt;

use taktsim_units::Ratio;

/// How far shares may be from 100 %, in percentage points, since `Ratio` holds a
/// percentage as an `f64`: the shares of `variants`, `priority_mix` and `split`, which
/// sum to 100 %, and a scrap rate and a rework rate, which sum to at most 100 %.
pub(crate) const SHARE_TOLERANCE: f64 = 1e-9;

/// The state of a part's quality: what its last inspection decided (ADR-0035 §2).
///
/// ```
/// use taktsim_components::QualityState;
///
/// assert_eq!(QualityState::Rework.as_str(), "rework");
/// assert_eq!(QualityState::from_code(1), Some(QualityState::Passed));
/// assert_eq!(QualityState::from_code(3), None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum QualityState {
    /// Never inspected: every part is created so, and nothing else makes it so.
    Unchecked,
    /// Its last inspection passed it.
    Passed,
    /// Its last inspection sent it to rework, and it has not been inspected since.
    Rework,
}

impl QualityState {
    /// Every state, in the order of its code.
    ///
    /// ```
    /// assert_eq!(taktsim_components::QualityState::ALL.len(), 3);
    /// ```
    pub const ALL: [Self; 3] = [Self::Unchecked, Self::Passed, Self::Rework];

    /// The names a condition compares `quality` with, in that order.
    pub(crate) const NAMES: [&'static str; 3] = [
        Self::Unchecked.as_str(),
        Self::Passed.as_str(),
        Self::Rework.as_str(),
    ];

    /// The state's name, as a condition reads it.
    ///
    /// ```
    /// assert_eq!(taktsim_components::QualityState::Unchecked.as_str(), "unchecked");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unchecked => "unchecked",
            Self::Passed => "passed",
            Self::Rework => "rework",
        }
    }

    /// The state's code in the trace (ADR-0035 §6).
    ///
    /// ```
    /// use taktsim_components::QualityState;
    ///
    /// assert_eq!(QualityState::ALL.map(QualityState::code), [0, 1, 2]);
    /// ```
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Unchecked => 0,
            Self::Passed => 1,
            Self::Rework => 2,
        }
    }

    /// The state with `code`, if there is one.
    ///
    /// ```
    /// use taktsim_components::QualityState;
    ///
    /// assert_eq!(QualityState::from_code(2), Some(QualityState::Rework));
    /// ```
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => Self::Unchecked,
            1 => Self::Passed,
            2 => Self::Rework,
            _ => return None,
        })
    }
}

/// A part's quality: its state and how many times it has been sent to rework in its
/// life (ADR-0035 §2). It cannot hold `unchecked` with a rework, or `rework` with
/// none. Four bytes: the state in the top two bits, the count in the others, which
/// stops at 2^30 − 1.
///
/// ```
/// use taktsim_components::{Quality, QualityState};
///
/// let quality = Quality::new(QualityState::Passed, 2).ok_or("impossible")?;
/// assert_eq!((quality.state(), quality.reworks()), (QualityState::Passed, 2));
/// assert_eq!(Quality::new(QualityState::Rework, 0), None);
/// assert_eq!(Quality::new(QualityState::Unchecked, 1), None);
/// assert_eq!(Quality::default(), Quality::UNCHECKED);
/// # Ok::<(), &str>(())
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Quality(u32);

/// The bits of the count.
const COUNT: u32 = (1 << 30) - 1;

impl Quality {
    /// A part never inspected.
    ///
    /// ```
    /// use taktsim_components::{Quality, QualityState};
    ///
    /// assert_eq!(Quality::UNCHECKED.state(), QualityState::Unchecked);
    /// assert_eq!(Quality::UNCHECKED.reworks(), 0);
    /// ```
    pub const UNCHECKED: Self = Self(0);

    /// The most reworks it counts: at this number it stays.
    ///
    /// ```
    /// assert_eq!(taktsim_components::Quality::MAX_REWORKS, 1_073_741_823);
    /// ```
    pub const MAX_REWORKS: u32 = COUNT;

    /// The quality `state` with `reworks`, if a part can have it.
    ///
    /// ```
    /// use taktsim_components::{Quality, QualityState};
    ///
    /// assert!(Quality::new(QualityState::Rework, 1).is_some());
    /// assert!(Quality::new(QualityState::Passed, Quality::MAX_REWORKS + 1).is_none());
    /// ```
    #[must_use]
    pub const fn new(state: QualityState, reworks: u32) -> Option<Self> {
        let (possible, bits) = match state {
            QualityState::Unchecked => (reworks == 0, 0),
            QualityState::Passed => (reworks <= COUNT, 1 << 30),
            QualityState::Rework => (reworks >= 1 && reworks <= COUNT, 2 << 30),
        };
        if possible {
            Some(Self(bits | reworks))
        } else {
            None
        }
    }

    /// Its state.
    ///
    /// ```
    /// use taktsim_components::{Quality, QualityState};
    ///
    /// assert_eq!(Quality::UNCHECKED.state(), QualityState::Unchecked);
    /// ```
    #[must_use]
    pub const fn state(self) -> QualityState {
        match self.0 >> 30 {
            1 => QualityState::Passed,
            2 => QualityState::Rework,
            // Only `new` and the two steps below make one, so 3 never occurs.
            _ => QualityState::Unchecked,
        }
    }

    /// How many times the part has been sent to rework, by any Inspection.
    ///
    /// ```
    /// assert_eq!(taktsim_components::Quality::UNCHECKED.reworks(), 0);
    /// ```
    #[must_use]
    pub const fn reworks(self) -> u32 {
        self.0 & COUNT
    }

    /// Passed by an inspection: the count stays.
    pub(crate) const fn passed(self) -> Self {
        Self(1 << 30 | self.reworks())
    }

    /// Sent to rework by an inspection: one more, up to the most it counts.
    pub(crate) const fn sent_to_rework(self) -> Self {
        let reworks = self.reworks();
        let more = if reworks < COUNT { reworks + 1 } else { COUNT };
        Self(2 << 30 | more)
    }
}

impl fmt::Debug for Quality {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Quality")
            .field("state", &self.state())
            .field("reworks", &self.reworks())
            .finish()
    }
}

/// What one inspection decides for a part (ADR-0035 §3).
///
/// ```
/// use taktsim_components::Outcome;
///
/// assert_eq!(Outcome::Scrap.as_str(), "scrap");
/// assert_eq!(Outcome::from_code(1), Some(Outcome::Rework));
/// assert_eq!(Outcome::ALL.map(Outcome::code), [0, 1, 2]);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Outcome {
    /// The part passes and leaves on the Inspection's edges.
    Pass,
    /// The part goes back to `rework_to`.
    Rework,
    /// The part leaves the line as scrap.
    Scrap,
}

impl Outcome {
    /// Every outcome, in the order of its code.
    pub const ALL: [Self; 3] = [Self::Pass, Self::Rework, Self::Scrap];

    /// The names of the outcomes, in that order: an Inspection's
    /// [`OUTCOMES`](crate::ComponentType::OUTCOMES).
    pub(crate) const NAMES: [&'static str; 3] = [
        Self::Pass.as_str(),
        Self::Rework.as_str(),
        Self::Scrap.as_str(),
    ];

    /// The outcome's name in a result: `passed`, `rework` or `scrap`.
    ///
    /// ```
    /// assert_eq!(taktsim_components::Outcome::Pass.as_str(), "passed");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "passed",
            Self::Rework => "rework",
            Self::Scrap => "scrap",
        }
    }

    /// The outcome's code in the trace (ADR-0035 §6).
    ///
    /// ```
    /// assert_eq!(taktsim_components::Outcome::Scrap.code(), 2);
    /// ```
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Pass => 0,
            Self::Rework => 1,
            Self::Scrap => 2,
        }
    }

    /// The outcome with `code`, if there is one.
    ///
    /// ```
    /// assert_eq!(taktsim_components::Outcome::from_code(3), None);
    /// ```
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => Self::Pass,
            1 => Self::Rework,
            2 => Self::Scrap,
            _ => return None,
        })
    }
}

/// The two bounds an outcome is drawn against: scrap below c₁, rework below c₂,
/// pass otherwise, with 0 ≤ c₁ ≤ c₂ ≤ 1 (ADR-0035 §3).
///
/// ```
/// use taktsim_components::{OutcomeBounds, Outcome};
///
/// let bounds = OutcomeBounds::from_rates("2%".parse()?, "5%".parse()?);
/// assert_eq!((bounds.scrap(), bounds.rework()), (0.02, 0.02 + 0.05));
/// assert_eq!(bounds.certain(), None);
/// assert_eq!(bounds.of(0.01), Outcome::Scrap);
/// assert_eq!(bounds.of(0.05), Outcome::Rework);
/// assert_eq!(bounds.of(0.5), Outcome::Pass);
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct OutcomeBounds {
    scrap: f64,
    rework: f64,
}

impl PartialEq for OutcomeBounds {
    fn eq(&self, other: &Self) -> bool {
        self.scrap.to_bits() == other.scrap.to_bits()
            && self.rework.to_bits() == other.rework.to_bits()
    }
}

impl Eq for OutcomeBounds {}

impl OutcomeBounds {
    /// The bounds of a scrap rate and a rework rate, in binary64: c₁ = s/100 and
    /// c₂ = c₁ + rr/100. When the two sum to 100 % within 10⁻⁹ percentage points,
    /// nothing passes, and the last outcome that can happen takes what rounding
    /// leaves: rework, so c₂ = 1, with a rework rate above 0 %; otherwise scrap, so
    /// c₁ = c₂ = 1.
    ///
    /// ```
    /// use taktsim_components::{Outcome, OutcomeBounds};
    ///
    /// let bounds = OutcomeBounds::from_rates("30%".parse()?, "70%".parse()?);
    /// assert_eq!(bounds.rework(), 1.0);
    /// let bounds = OutcomeBounds::from_rates("99.9999999995%".parse()?, "0%".parse()?);
    /// assert_eq!(bounds.certain(), Some(Outcome::Scrap));
    /// # Ok::<(), taktsim_units::UnitError>(())
    /// ```
    #[must_use]
    pub fn from_rates(scrap: Ratio, rework: Ratio) -> Self {
        let c1 = scrap.as_fraction();
        let c2 = c1 + rework.as_fraction();
        let full = scrap.as_percent() + rework.as_percent() >= 100.0 - SHARE_TOLERANCE;
        if !full {
            Self {
                scrap: c1,
                rework: c2,
            }
        } else if rework.as_percent() > 0.0 {
            Self {
                scrap: c1.min(1.0),
                rework: 1.0,
            }
        } else {
            Self {
                scrap: 1.0,
                rework: 1.0,
            }
        }
    }

    /// The bounds c₁ and c₂, if 0 ≤ c₁ ≤ c₂ ≤ 1.
    ///
    /// ```
    /// use taktsim_components::OutcomeBounds;
    ///
    /// assert!(OutcomeBounds::new(0.02, 0.07).is_some());
    /// assert!(OutcomeBounds::new(0.5, 0.2).is_none());
    /// assert!(OutcomeBounds::new(0.0, f64::NAN).is_none());
    /// ```
    #[must_use]
    pub fn new(scrap: f64, rework: f64) -> Option<Self> {
        // `-0.0` would be a second encoding of `0.0`.
        let ordered = (0.0..=rework).contains(&scrap) && rework <= 1.0;
        (ordered && !scrap.is_sign_negative() && !rework.is_sign_negative())
            .then_some(Self { scrap, rework })
    }

    /// c₁: a draw below it scraps.
    ///
    /// ```
    /// assert_eq!(taktsim_components::OutcomeBounds::new(0.1, 0.3).map(|b| b.scrap()), Some(0.1));
    /// ```
    #[must_use]
    pub const fn scrap(self) -> f64 {
        self.scrap
    }

    /// c₂: a draw below it and not below c₁ reworks.
    ///
    /// ```
    /// assert_eq!(taktsim_components::OutcomeBounds::new(0.1, 0.3).map(|b| b.rework()), Some(0.3));
    /// ```
    #[must_use]
    pub const fn rework(self) -> f64 {
        self.rework
    }

    /// The outcome if the bounds leave no doubt, so nothing is drawn: scrap if
    /// c₁ = 1, rework if c₁ = 0 and c₂ = 1, pass if c₂ = 0.
    ///
    /// ```
    /// use taktsim_components::{Outcome, OutcomeBounds};
    ///
    /// assert_eq!(OutcomeBounds::new(0.0, 1.0).and_then(OutcomeBounds::certain), Some(Outcome::Rework));
    /// assert_eq!(OutcomeBounds::new(0.0, 0.0).and_then(OutcomeBounds::certain), Some(Outcome::Pass));
    /// assert_eq!(OutcomeBounds::new(0.1, 1.0).and_then(OutcomeBounds::certain), None);
    /// ```
    #[must_use]
    pub fn certain(self) -> Option<Outcome> {
        let is = |x: f64, value: f64| x.to_bits() == value.to_bits();
        if is(self.scrap, 1.0) {
            Some(Outcome::Scrap)
        } else if is(self.scrap, 0.0) && is(self.rework, 1.0) {
            Some(Outcome::Rework)
        } else if is(self.rework, 0.0) {
            Some(Outcome::Pass)
        } else {
            None
        }
    }

    /// The outcome of the draw `u`: scrap if u < c₁, rework if u < c₂, pass
    /// otherwise.
    ///
    /// ```
    /// use taktsim_components::{Outcome, OutcomeBounds};
    ///
    /// let bounds = OutcomeBounds::new(0.25, 0.5).ok_or("bounds")?;
    /// assert_eq!(bounds.of(0.25), Outcome::Rework);
    /// assert_eq!(bounds.of(0.5), Outcome::Pass);
    /// # Ok::<(), &str>(())
    /// ```
    #[must_use]
    pub fn of(self, draw: f64) -> Outcome {
        if draw < self.scrap {
            Outcome::Scrap
        } else if draw < self.rework {
            Outcome::Rework
        } else {
            Outcome::Pass
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_stops_at_its_most() {
        let most = Quality::new(QualityState::Rework, Quality::MAX_REWORKS).unwrap();
        assert_eq!(most.sent_to_rework().reworks(), Quality::MAX_REWORKS);
        assert_eq!(most.passed().state(), QualityState::Passed);
        assert_eq!(Quality::UNCHECKED.sent_to_rework().reworks(), 1);
        assert_eq!(
            Quality::UNCHECKED.passed(),
            Quality::new(QualityState::Passed, 0).unwrap()
        );
    }

    #[test]
    fn its_debug_names_both_parts() {
        assert_eq!(
            format!("{:?}", Quality::UNCHECKED.sent_to_rework()),
            "Quality { state: Rework, reworks: 1 }"
        );
    }
}

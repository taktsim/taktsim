//! Local dates, weekdays and times of day, and the local time of a place whose offset
//! changes at stated instants (ADR-0037 §3).
//!
//! No time-zone database and no platform call: a [`LocalTime`] is an offset at a start
//! and the list of instants at which it changes, each written with its new offset, so a
//! model's meaning stays in its own text. A local time skipped by a change happens at
//! the change; a repeated one happens at its first occurrence (G1).

use std::fmt;

use super::{Timestamp, UtcOffset, civil_from_days, days_from_civil, days_in_month};
use crate::SimDuration;

const NANOS_PER_MINUTE: i64 = 60_000_000_000;
const NANOS_PER_DAY: i64 = 86_400_000_000_000;

/// A day of the week.
///
/// ```
/// use taktsim_units::instant::Weekday;
///
/// assert_eq!(Weekday::from_name("mon"), Some(Weekday::Monday));
/// assert_eq!(Weekday::Sunday.name(), "sun");
/// assert_eq!(Weekday::Wednesday.index(), 2);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Weekday {
    /// Monday, `mon`.
    Monday,
    /// Tuesday, `tue`.
    Tuesday,
    /// Wednesday, `wed`.
    Wednesday,
    /// Thursday, `thu`.
    Thursday,
    /// Friday, `fri`.
    Friday,
    /// Saturday, `sat`.
    Saturday,
    /// Sunday, `sun`.
    Sunday,
}

impl Weekday {
    /// The seven days, Monday first.
    ///
    /// ```
    /// use taktsim_units::instant::Weekday;
    ///
    /// assert_eq!(Weekday::ALL.len(), 7);
    /// assert_eq!(Weekday::ALL[6], Weekday::Sunday);
    /// ```
    pub const ALL: [Self; 7] = [
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
    ];

    /// The three-letter name a model writes: `mon` to `sun`.
    ///
    /// ```
    /// assert_eq!(taktsim_units::instant::Weekday::Friday.name(), "fri");
    /// ```
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Monday => "mon",
            Self::Tuesday => "tue",
            Self::Wednesday => "wed",
            Self::Thursday => "thu",
            Self::Friday => "fri",
            Self::Saturday => "sat",
            Self::Sunday => "sun",
        }
    }

    /// The day a three-letter name gives, or `None`.
    ///
    /// ```
    /// use taktsim_units::instant::Weekday;
    ///
    /// assert_eq!(Weekday::from_name("sat"), Some(Weekday::Saturday));
    /// assert_eq!(Weekday::from_name("Sat"), None);
    /// ```
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|day| day.name() == name)
    }

    /// Its place in the week, Monday 0 to Sunday 6.
    ///
    /// ```
    /// assert_eq!(taktsim_units::instant::Weekday::Monday.index(), 0);
    /// ```
    #[must_use]
    pub const fn index(self) -> u8 {
        match self {
            Self::Monday => 0,
            Self::Tuesday => 1,
            Self::Wednesday => 2,
            Self::Thursday => 3,
            Self::Friday => 4,
            Self::Saturday => 5,
            Self::Sunday => 6,
        }
    }
}

impl fmt::Display for Weekday {
    /// The three-letter name.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A local date of the proleptic Gregorian calendar, from 0000-01-01 to 9999-12-31.
///
/// ```
/// use taktsim_units::instant::{Date, Weekday};
///
/// let good_friday = Date::parse("2026-04-03").unwrap();
/// assert_eq!(good_friday.weekday(), Weekday::Friday);
/// assert_eq!(good_friday.next().to_string(), "2026-04-04");
/// assert!(Date::parse("2026-02-30").is_none());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    /// Days since 1970-01-01.
    days: i64,
}

impl Date {
    /// The date of this year, month and day, or `None` if there is no such date.
    ///
    /// ```
    /// use taktsim_units::instant::Date;
    ///
    /// assert_eq!(Date::from_ymd(2024, 2, 29).unwrap().to_string(), "2024-02-29");
    /// assert!(Date::from_ymd(2026, 2, 29).is_none());
    /// ```
    #[must_use]
    pub fn from_ymd(year: u32, month: u32, day: u32) -> Option<Self> {
        if year > 9999 || !(1..=12).contains(&month) || day == 0 {
            return None;
        }
        if day > days_in_month(year, month) {
            return None;
        }
        Some(Self {
            days: days_from_civil(i64::from(year), month, day),
        })
    }

    /// Reads `YYYY-MM-DD`, a real date, or `None`.
    ///
    /// ```
    /// use taktsim_units::instant::Date;
    ///
    /// assert_eq!(Date::parse("2026-03-23").unwrap().to_string(), "2026-03-23");
    /// assert!(Date::parse("2026-3-23").is_none());
    /// ```
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
            return None;
        }
        let number = |range: std::ops::Range<usize>| -> Option<u32> {
            let part = &text[range];
            part.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| part.parse().ok())
                .flatten()
        };
        Self::from_ymd(number(0..4)?, number(5..7)?, number(8..10)?)
    }

    /// The day after.
    ///
    /// ```
    /// use taktsim_units::instant::Date;
    ///
    /// assert_eq!(Date::parse("2026-12-31").unwrap().next().to_string(), "2027-01-01");
    /// ```
    #[must_use]
    pub const fn next(self) -> Self {
        Self {
            days: self.days + 1,
        }
    }

    /// The day before.
    ///
    /// ```
    /// use taktsim_units::instant::Date;
    ///
    /// assert_eq!(Date::parse("2026-03-01").unwrap().previous().to_string(), "2026-02-28");
    /// ```
    #[must_use]
    pub const fn previous(self) -> Self {
        Self {
            days: self.days - 1,
        }
    }

    /// Its day of the week.
    ///
    /// ```
    /// use taktsim_units::instant::{Date, Weekday};
    ///
    /// assert_eq!(Date::parse("1970-01-01").unwrap().weekday(), Weekday::Thursday);
    /// ```
    #[must_use]
    pub fn weekday(self) -> Weekday {
        // 1970-01-01 was a Thursday, index 3.
        let index = (self.days + 3).rem_euclid(7);
        Weekday::ALL[usize::try_from(index).unwrap_or(0)]
    }

    /// Days since 1970-01-01, negative before it.
    ///
    /// ```
    /// use taktsim_units::instant::Date;
    ///
    /// assert_eq!(Date::parse("1970-01-02").unwrap().days_since_epoch(), 1);
    /// ```
    #[must_use]
    pub const fn days_since_epoch(self) -> i64 {
        self.days
    }

    /// The date `days` days after 1970-01-01.
    ///
    /// ```
    /// use taktsim_units::instant::Date;
    ///
    /// assert_eq!(Date::from_days_since_epoch(0).to_string(), "1970-01-01");
    /// ```
    #[must_use]
    pub const fn from_days_since_epoch(days: i64) -> Self {
        Self { days }
    }
}

impl fmt::Display for Date {
    /// `YYYY-MM-DD`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (year, month, day) = civil_from_days(self.days);
        write!(f, "{year:04}-{month:02}-{day:02}")
    }
}

/// A local time of day, in whole minutes, from 00:00 to 23:59.
///
/// ```
/// use taktsim_units::instant::TimeOfDay;
///
/// let six = TimeOfDay::parse("06:00").unwrap();
/// assert_eq!(six.minutes(), 360);
/// assert_eq!(six.to_string(), "06:00");
/// assert!(TimeOfDay::parse("24:00").is_none());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TimeOfDay(u16);

impl TimeOfDay {
    /// Midnight, `00:00`.
    ///
    /// ```
    /// assert_eq!(taktsim_units::instant::TimeOfDay::MIDNIGHT.minutes(), 0);
    /// ```
    pub const MIDNIGHT: Self = Self(0);

    /// The time `minutes` after midnight, or `None` from 24:00 on.
    ///
    /// ```
    /// use taktsim_units::instant::TimeOfDay;
    ///
    /// assert_eq!(TimeOfDay::from_minutes(90).unwrap().to_string(), "01:30");
    /// assert!(TimeOfDay::from_minutes(1440).is_none());
    /// ```
    #[must_use]
    pub const fn from_minutes(minutes: u16) -> Option<Self> {
        if minutes < 24 * 60 {
            Some(Self(minutes))
        } else {
            None
        }
    }

    /// Reads `HH:MM`, 00:00 to 23:59, or `None`; `24:00` is not a time of day.
    ///
    /// ```
    /// use taktsim_units::instant::TimeOfDay;
    ///
    /// assert_eq!(TimeOfDay::parse("23:59").unwrap().minutes(), 1439);
    /// assert!(TimeOfDay::parse("6:00").is_none());
    /// ```
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        if bytes.len() != 5 || bytes[2] != b':' {
            return None;
        }
        let digits = |a: u8, b: u8| -> Option<u16> {
            (a.is_ascii_digit() && b.is_ascii_digit())
                .then(|| u16::from(a - b'0') * 10 + u16::from(b - b'0'))
        };
        let hour = digits(bytes[0], bytes[1])?;
        let minute = digits(bytes[3], bytes[4])?;
        if hour > 23 || minute > 59 {
            return None;
        }
        Self::from_minutes(hour * 60 + minute)
    }

    /// Minutes since midnight.
    ///
    /// ```
    /// assert_eq!(taktsim_units::instant::TimeOfDay::parse("00:15").unwrap().minutes(), 15);
    /// ```
    #[must_use]
    pub const fn minutes(self) -> u16 {
        self.0
    }
}

impl fmt::Display for TimeOfDay {
    /// `HH:MM`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.0 / 60, self.0 % 60)
    }
}

/// How a local date and time without an offset reads in a [`LocalTime`]: data are
/// readings, not a plan, so a reading in a skipped or repeated stretch has no instant
/// (ADR-0037 §10).
///
/// ```
/// use taktsim_units::instant::{LocalReading, Timestamp};
///
/// let first = Timestamp::UNIX_EPOCH;
/// assert_ne!(LocalReading::Skipped, LocalReading::Repeated { first });
/// assert_eq!(LocalReading::At(Timestamp::UNIX_EPOCH), LocalReading::At(Timestamp::UNIX_EPOCH));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalReading {
    /// It happened at this instant, the only one it names.
    At(Timestamp),
    /// The clock never showed it: a change skipped it.
    Skipped,
    /// The clock showed it twice: a change repeated it.
    Repeated {
        /// The first of the instants it names.
        first: Timestamp,
    },
}

/// Why a list of offset changes was refused.
///
/// ```
/// use taktsim_units::instant::LocalTimeError;
///
/// let err = LocalTimeError::SameOffset { index: 0 };
/// assert_eq!(err.to_string(), "change 0 keeps the offset already in force");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum LocalTimeError {
    /// The change is at or before the start, or at or before the change before it.
    #[error("change {index} is not after the start and the change before it")]
    NotAfter {
        /// Its position in the list.
        index: usize,
    },
    /// The change keeps the offset already in force.
    #[error("change {index} keeps the offset already in force")]
    SameOffset {
        /// Its position in the list.
        index: usize,
    },
    /// The stretch of local time it skips or repeats begins before the previous
    /// change's ends, so local time would run backwards across the two.
    #[error(
        "change {index} skips or repeats local time from {begins} on, before change {} ends its stretch at {previous_ends}",
        index - 1
    )]
    Overlaps {
        /// Its position in the list.
        index: usize,
        /// Where its stretch begins, as local `YYYY-MM-DDThh:mm`.
        begins: String,
        /// Where the previous change's stretch ends, as local `YYYY-MM-DDThh:mm`.
        previous_ends: String,
    },
    /// More than [`LocalTime::MAX_CHANGES`] changes.
    #[error("{count} offset changes, more than {}", LocalTime::MAX_CHANGES)]
    TooMany {
        /// How many there are.
        count: usize,
    },
}

/// The local time of a place: the offset at a start, then each change of offset at the
/// instant it takes effect (ADR-0037 §3, Z3). The start's offset also holds before the
/// start.
///
/// ```
/// use taktsim_units::instant::{Date, LocalTime, TimeOfDay, Timestamp, UtcOffset};
///
/// let (start, _) = Timestamp::parse_rfc3339("2026-03-23T06:00:00+01:00")?;
/// let (summer, _) = Timestamp::parse_rfc3339("2026-03-29T03:00:00+02:00")?;
/// let cet = UtcOffset::from_minutes(60).unwrap();
/// let cest = UtcOffset::from_minutes(120).unwrap();
/// let local = LocalTime::new(start, cet, &[(summer, cest)]).unwrap();
///
/// let tuesday = Date::parse("2026-03-31").unwrap();
/// let six = TimeOfDay::parse("06:00").unwrap();
/// assert_eq!(local.instant_of(tuesday, six).to_string(), "2026-03-31T04:00:00Z");
/// // 02:30 on the change night was skipped: it happens at the change.
/// let skipped = local.instant_of(Date::parse("2026-03-29").unwrap(), TimeOfDay::parse("02:30").unwrap());
/// assert_eq!(skipped, summer);
/// # Ok::<(), taktsim_units::instant::TimestampError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalTime {
    first: UtcOffset,
    changes: Vec<(Timestamp, UtcOffset)>,
}

impl LocalTime {
    /// The most offset changes one local time takes.
    ///
    /// ```
    /// assert_eq!(taktsim_units::instant::LocalTime::MAX_CHANGES, 1000);
    /// ```
    pub const MAX_CHANGES: usize = 1000;

    /// A fixed offset, with no change.
    ///
    /// ```
    /// use taktsim_units::instant::{LocalTime, Timestamp, UtcOffset};
    ///
    /// let utc = LocalTime::fixed(UtcOffset::UTC);
    /// assert_eq!(utc.offset_at(Timestamp::UNIX_EPOCH), UtcOffset::UTC);
    /// ```
    #[must_use]
    pub const fn fixed(offset: UtcOffset) -> Self {
        Self {
            first: offset,
            changes: Vec::new(),
        }
    }

    /// The local time that has `offset` at `start` and changes at each instant of
    /// `changes` to the offset written with it.
    ///
    /// # Errors
    ///
    /// A [`LocalTimeError`]: a change at or before the start or the change before it,
    /// one that keeps the offset in force, one whose skipped or repeated stretch of
    /// local time begins before the previous change's ends, or too many changes.
    ///
    /// ```
    /// use taktsim_units::instant::{LocalTime, LocalTimeError, Timestamp, UtcOffset};
    ///
    /// let (start, _) = Timestamp::parse_rfc3339("2026-03-23T06:00:00+01:00")?;
    /// let (spring, _) = Timestamp::parse_rfc3339("2026-03-29T03:00:00+02:00")?;
    /// let (back, _) = Timestamp::parse_rfc3339("2026-03-29T01:30:00+00:00")?;
    /// let at = |m| UtcOffset::from_minutes(m).unwrap();
    /// let err = LocalTime::new(start, at(60), &[(spring, at(120)), (back, at(0))]).unwrap_err();
    /// assert!(matches!(err, LocalTimeError::Overlaps { index: 1, .. }));
    /// # Ok::<(), taktsim_units::instant::TimestampError>(())
    /// ```
    pub fn new(
        start: Timestamp,
        offset: UtcOffset,
        changes: &[(Timestamp, UtcOffset)],
    ) -> Result<Self, LocalTimeError> {
        if changes.len() > Self::MAX_CHANGES {
            return Err(LocalTimeError::TooMany {
                count: changes.len(),
            });
        }
        let mut before = (start, offset);
        let mut previous_end: Option<i128> = None;
        for (index, &(at, new)) in changes.iter().enumerate() {
            if at <= before.0 {
                return Err(LocalTimeError::NotAfter { index });
            }
            if new == before.1 {
                return Err(LocalTimeError::SameOffset { index });
            }
            let old_local = local(at, before.1);
            let new_local = local(at, new);
            let (begins, ends) = (old_local.min(new_local), old_local.max(new_local));
            if let Some(previous) = previous_end
                && begins < previous
            {
                return Err(LocalTimeError::Overlaps {
                    index,
                    begins: show_local(begins),
                    previous_ends: show_local(previous),
                });
            }
            previous_end = Some(ends);
            before = (at, new);
        }
        Ok(Self {
            first: offset,
            changes: changes.to_vec(),
        })
    }

    /// The offset in force at `instant`: the start's before the first change.
    ///
    /// ```
    /// use taktsim_units::instant::{LocalTime, Timestamp, UtcOffset};
    ///
    /// let cet = UtcOffset::from_minutes(60).unwrap();
    /// assert_eq!(LocalTime::fixed(cet).offset_at(Timestamp::MAX), cet);
    /// ```
    #[must_use]
    pub fn offset_at(&self, instant: Timestamp) -> UtcOffset {
        let after = self.changes.partition_point(|(at, _)| *at <= instant);
        match after.checked_sub(1) {
            Some(last) => self.changes[last].1,
            None => self.first,
        }
    }

    /// The local date of `instant` and the local time of day, in nanoseconds since
    /// local midnight.
    ///
    /// ```
    /// use taktsim_units::instant::{LocalTime, Timestamp, UtcOffset};
    ///
    /// // A Sunday evening in Denver is a Monday in UTC (ADR-0036 §13).
    /// let (t, _) = Timestamp::parse_rfc3339("2026-03-01T23:30:00-07:00")?;
    /// let denver = LocalTime::fixed(UtcOffset::from_minutes(-420).unwrap());
    /// let (date, nanos) = denver.date_of(t);
    /// assert_eq!(date.to_string(), "2026-03-01");
    /// assert_eq!(date.weekday().name(), "sun");
    /// assert_eq!(nanos, (23 * 60 + 30) * 60_000_000_000);
    /// # Ok::<(), taktsim_units::instant::TimestampError>(())
    /// ```
    #[must_use]
    pub fn date_of(&self, instant: Timestamp) -> (Date, i64) {
        let at = local(instant, self.offset_at(instant));
        let day = at.div_euclid(i128::from(NANOS_PER_DAY));
        let nanos = at.rem_euclid(i128::from(NANOS_PER_DAY));
        (
            Date::from_days_since_epoch(i64::try_from(day).unwrap_or(i64::MAX)),
            i64::try_from(nanos).unwrap_or(0),
        )
    }

    /// The instant a calendar's local `date` and `time` stand for, by G1: a time a change
    /// skipped happens at the change, a repeated one at its first occurrence. Clamped to
    /// [`Timestamp::MIN`] and [`Timestamp::MAX`].
    ///
    /// ```
    /// use taktsim_units::instant::{Date, LocalTime, TimeOfDay, Timestamp, UtcOffset};
    ///
    /// let (start, _) = Timestamp::parse_rfc3339("2026-10-20T06:00:00+02:00")?;
    /// let (back, _) = Timestamp::parse_rfc3339("2026-10-25T02:00:00+01:00")?;
    /// let at = |m| UtcOffset::from_minutes(m).unwrap();
    /// let local = LocalTime::new(start, at(120), &[(back, at(60))]).unwrap();
    /// let twice = local.instant_of(Date::parse("2026-10-25").unwrap(), TimeOfDay::parse("02:30").unwrap());
    /// assert_eq!(twice.to_string(), "2026-10-25T00:30:00Z");
    /// # Ok::<(), taktsim_units::instant::TimestampError>(())
    /// ```
    #[must_use]
    pub fn instant_of(&self, date: Date, time: TimeOfDay) -> Timestamp {
        let wanted = i128::from(date.days_since_epoch()) * i128::from(NANOS_PER_DAY)
            + i128::from(time.minutes()) * i128::from(NANOS_PER_MINUTE);
        self.instant_of_local(wanted)
    }

    /// The instant the local reading `after` past a calendar's local `date` and `time`
    /// stands for, by G1 as [`instant_of`](Self::instant_of), to the nanosecond: a
    /// planned stop begins at its window's local start plus a drawn duration, read on
    /// the local clock (ADR-0041 §2). The sum is exact; the instant is clamped to
    /// [`Timestamp::MIN`] and [`Timestamp::MAX`], as `instant_of`'s.
    ///
    /// ```
    /// use taktsim_units::SimDuration;
    /// use taktsim_units::instant::{Date, LocalTime, TimeOfDay, Timestamp, UtcOffset};
    ///
    /// let (start, _) = Timestamp::parse_rfc3339("2026-03-23T06:00:00+01:00")?;
    /// let (spring, _) = Timestamp::parse_rfc3339("2026-03-29T03:00:00+02:00")?;
    /// let at = |m| UtcOffset::from_minutes(m).unwrap();
    /// let local = LocalTime::new(start, at(60), &[(spring, at(120))]).unwrap();
    /// let day = Date::parse("2026-03-29").unwrap();
    /// let one = TimeOfDay::parse("01:00").unwrap();
    /// let after = |text: &str| text.parse::<SimDuration>().unwrap();
    /// // 01:00 and 5,410 s reads 02:30:10, which the change skipped: it happens at
    /// // the change.
    /// assert_eq!(local.instant_after(day, one, after("5410s")), spring);
    /// // 01:00 and 1,810 s reads 01:30:10, an ordinary reading.
    /// let early = local.instant_after(day, one, after("1810s"));
    /// assert_eq!(early.to_string(), "2026-03-29T00:30:10Z");
    /// // Past midnight, the reading is on the next day.
    /// let late = local.instant_after(day, TimeOfDay::parse("23:00").unwrap(), after("2h"));
    /// assert_eq!(late.to_string(), "2026-03-29T23:00:00Z");
    /// # Ok::<(), taktsim_units::instant::TimestampError>(())
    /// ```
    #[must_use]
    pub fn instant_after(&self, date: Date, time: TimeOfDay, after: SimDuration) -> Timestamp {
        let wanted = i128::from(date.days_since_epoch()) * i128::from(NANOS_PER_DAY)
            + i128::from(time.minutes()) * i128::from(NANOS_PER_MINUTE)
            + i128::from(after.as_nanos());
        self.instant_of_local(wanted)
    }

    /// G1 for a local reading in nanoseconds.
    fn instant_of_local(&self, wanted: i128) -> Timestamp {
        let mut offset = self.first;
        let mut begins: Option<Timestamp> = None;
        for &(at, next) in &self.changes {
            if wanted < local(at, offset) {
                return match begins {
                    Some(change) if wanted < local(change, offset) => change,
                    Some(_) | None => clamp(wanted - offset_nanos(offset)),
                };
            }
            begins = Some(at);
            offset = next;
        }
        match begins {
            Some(change) if wanted < local(change, offset) => change,
            Some(_) | None => clamp(wanted - offset_nanos(offset)),
        }
    }

    /// How a reading of local nanoseconds since 1970-01-01 00:00, local, reads: at one
    /// instant, or skipped, or repeated.
    ///
    /// ```
    /// use taktsim_units::instant::{LocalReading, LocalTime, Timestamp, UtcOffset};
    ///
    /// let utc = LocalTime::fixed(UtcOffset::UTC);
    /// assert_eq!(utc.read(0), LocalReading::At(Timestamp::UNIX_EPOCH));
    /// ```
    #[must_use]
    pub fn read(&self, local_nanos: i64) -> LocalReading {
        let wanted = i128::from(local_nanos);
        let mut found: Option<Timestamp> = None;
        let mut count = 0;
        let mut offset = self.first;
        let mut begins: Option<Timestamp> = None;
        let ends = self
            .changes
            .iter()
            .map(|(at, _)| Some(*at))
            .chain(std::iter::once(None));
        for (index, end) in ends.enumerate() {
            let candidate = wanted - offset_nanos(offset);
            let after_begin = begins.is_none_or(|b| candidate >= i128::from(b.as_unix_nanos()));
            let before_end = end.is_none_or(|e| candidate < i128::from(e.as_unix_nanos()));
            if after_begin && before_end {
                count += 1;
                found.get_or_insert(clamp(candidate));
            }
            if let Some(&(at, next)) = self.changes.get(index) {
                begins = Some(at);
                offset = next;
            }
        }
        match (count, found) {
            (1, Some(at)) => LocalReading::At(at),
            (_, Some(first)) if count > 1 => LocalReading::Repeated { first },
            _ => LocalReading::Skipped,
        }
    }
}

/// Local nanoseconds since 1970-01-01 00:00 of `instant` at `offset`.
fn local(instant: Timestamp, offset: UtcOffset) -> i128 {
    i128::from(instant.as_unix_nanos()) + offset_nanos(offset)
}

fn offset_nanos(offset: UtcOffset) -> i128 {
    i128::from(offset.minutes()) * i128::from(NANOS_PER_MINUTE)
}

fn clamp(nanos: i128) -> Timestamp {
    Timestamp::from_unix_nanos(i64::try_from(nanos).unwrap_or(if nanos < 0 {
        i64::MIN
    } else {
        i64::MAX
    }))
}

/// Local nanoseconds as `YYYY-MM-DDThh:mm`, for a message.
fn show_local(nanos: i128) -> String {
    let day = nanos.div_euclid(i128::from(NANOS_PER_DAY));
    let minutes = nanos.rem_euclid(i128::from(NANOS_PER_DAY)) / i128::from(NANOS_PER_MINUTE);
    let date = Date::from_days_since_epoch(i64::try_from(day).unwrap_or(0));
    format!("{date}T{:02}:{:02}", minutes / 60, minutes % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        Timestamp::parse_rfc3339(text).unwrap().0
    }

    fn off(minutes: i16) -> UtcOffset {
        UtcOffset::from_minutes(minutes).unwrap()
    }

    fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    fn time(text: &str) -> TimeOfDay {
        TimeOfDay::parse(text).unwrap()
    }

    /// Central Europe in 2026: summer time from 29 March to 25 October.
    fn europe() -> LocalTime {
        LocalTime::new(
            at("2026-01-01T00:00:00+01:00"),
            off(60),
            &[
                (at("2026-03-29T03:00:00+02:00"), off(120)),
                (at("2026-10-25T02:00:00+01:00"), off(60)),
            ],
        )
        .unwrap()
    }

    #[test]
    fn the_spring_night_shift_lasts_seven_hours() {
        let local = europe();
        let from = local.instant_of(day("2026-03-28"), time("22:00"));
        let to = local.instant_of(day("2026-03-29"), time("06:00"));
        assert_eq!(
            to.as_unix_nanos() - from.as_unix_nanos(),
            7 * 3_600_000_000_000
        );
    }

    #[test]
    fn the_autumn_one_nine() {
        let local = europe();
        let from = local.instant_of(day("2026-10-24"), time("22:00"));
        let to = local.instant_of(day("2026-10-25"), time("06:00"));
        assert_eq!(
            to.as_unix_nanos() - from.as_unix_nanos(),
            9 * 3_600_000_000_000
        );
    }

    #[test]
    fn a_break_in_the_missing_hour_vanishes() {
        let local = europe();
        let from = local.instant_of(day("2026-03-29"), time("02:15"));
        let to = local.instant_of(day("2026-03-29"), time("02:45"));
        assert_eq!(from, to);
        assert_eq!(from, at("2026-03-29T01:00:00Z"));
    }

    #[test]
    fn the_repeated_hour_takes_the_first() {
        let local = europe();
        let t = local.instant_of(day("2026-10-25"), time("02:30"));
        assert_eq!(t, at("2026-10-25T00:30:00Z"));
        let after = local.instant_of(day("2026-10-25"), time("03:00"));
        assert_eq!(after, at("2026-10-25T02:00:00Z"));
    }

    #[test]
    fn the_weekday_is_local() {
        for (text, offset, weekday) in [
            ("2026-03-01T23:30:00-07:00", -420, Weekday::Sunday),
            ("2026-03-02T06:00:00+01:00", 60, Weekday::Monday),
            ("2026-03-02T00:30:00+05:30", 330, Weekday::Monday),
        ] {
            let local = LocalTime::fixed(off(offset));
            assert_eq!(local.date_of(at(text)).0.weekday(), weekday, "{text}");
        }
    }

    #[test]
    fn close_offset_changes_are_refused() {
        let err = LocalTime::new(
            at("2026-03-23T06:00:00+01:00"),
            off(60),
            &[
                (at("2026-03-29T03:00:00+02:00"), off(120)),
                (at("2026-03-29T01:30:00+00:00"), off(0)),
            ],
        )
        .unwrap_err();
        assert_eq!(
            err,
            LocalTimeError::Overlaps {
                index: 1,
                begins: "2026-03-29T01:30".to_owned(),
                previous_ends: "2026-03-29T03:00".to_owned(),
            }
        );
        let start = at("2026-01-01T00:00:00+01:00");
        assert_eq!(
            LocalTime::new(start, off(60), &[(start, off(120))]),
            Err(LocalTimeError::NotAfter { index: 0 })
        );
        assert_eq!(
            LocalTime::new(
                start,
                off(60),
                &[(at("2026-02-01T00:00:00+01:00"), off(60))]
            ),
            Err(LocalTimeError::SameOffset { index: 0 })
        );
    }

    /// The last Sunday of `month` in `year`.
    fn last_sunday(year: u32, month: u32) -> Date {
        let mut date = Date::from_ymd(year, month, days_in_month(year, month)).unwrap();
        while date.weekday() != Weekday::Sunday {
            date = date.previous();
        }
        date
    }

    /// The `n`-th Sunday of `month` in `year`.
    fn nth_sunday(year: u32, month: u32, n: u32) -> Date {
        let mut date = Date::from_ymd(year, month, 1).unwrap();
        while date.weekday() != Weekday::Sunday {
            date = date.next();
        }
        Date::from_days_since_epoch(date.days_since_epoch() + 7 * i64::from(n - 1))
    }

    fn utc_at(date: Date, hour: i64) -> Timestamp {
        Timestamp::from_unix_nanos(
            date.days_since_epoch() * NANOS_PER_DAY + hour * 3_600 * 1_000_000_000,
        )
    }

    #[test]
    fn every_real_schedule_loads() {
        // The EU rule since 1996: 01:00 UTC on the last Sundays of March and October.
        let mut eu = Vec::new();
        for year in 1996..=2040 {
            eu.push((utc_at(last_sunday(year, 3), 1), off(120)));
            eu.push((utc_at(last_sunday(year, 10), 1), off(60)));
        }
        assert!(LocalTime::new(at("1996-01-01T00:00:00+01:00"), off(60), &eu).is_ok());
        // The US rule since 2007 (New York): 02:00 local on the second Sunday of March
        // and the first Sunday of November.
        let mut us = Vec::new();
        for year in 2007..=2040 {
            us.push((utc_at(nth_sunday(year, 3, 2), 7), off(-240)));
            us.push((utc_at(nth_sunday(year, 11, 1), 6), off(-300)));
        }
        assert!(LocalTime::new(at("2007-01-01T00:00:00-05:00"), off(-300), &us).is_ok());
        // Samoa skipped 30 December 2011, then summer time ended on 1 April 2012.
        let samoa = [
            (at("2011-12-30T00:00:00+14:00"), off(14 * 60)),
            (at("2012-04-01T03:00:00+13:00"), off(13 * 60)),
        ];
        assert!(LocalTime::new(at("2011-12-01T00:00:00-10:00"), off(-10 * 60), &samoa).is_ok());
    }

    #[test]
    fn readings_in_a_change_have_no_instant() {
        let local = europe();
        let minute = |date: &str, hh: i64, mm: i64| {
            day(date).days_since_epoch() * NANOS_PER_DAY + (hh * 60 + mm) * NANOS_PER_MINUTE
        };
        assert_eq!(
            local.read(minute("2026-03-29", 2, 30)),
            LocalReading::Skipped
        );
        assert_eq!(
            local.read(minute("2026-10-25", 2, 30)),
            LocalReading::Repeated {
                first: at("2026-10-25T00:30:00Z")
            }
        );
        assert_eq!(
            local.read(minute("2026-06-01", 12, 0)),
            LocalReading::At(at("2026-06-01T10:00:00Z"))
        );
        assert_eq!(
            local.read(minute("2026-12-01", 12, 0)),
            LocalReading::At(at("2026-12-01T11:00:00Z"))
        );
    }

    #[test]
    fn too_many_changes_are_refused() {
        let start = at("2026-01-01T00:00:00Z");
        let changes: Vec<_> = (0..=1000_i64)
            .map(|i| {
                let t = Timestamp::from_unix_nanos(
                    start.as_unix_nanos() + (i + 1) * 10 * NANOS_PER_DAY,
                );
                (t, off(if i % 2 == 0 { 60 } else { 0 }))
            })
            .collect();
        assert_eq!(
            LocalTime::new(start, off(0), &changes),
            Err(LocalTimeError::TooMany { count: 1001 })
        );
    }

    #[test]
    fn dates_and_times_read_back() {
        assert_eq!(day("2026-03-23").weekday(), Weekday::Monday);
        assert!(Date::parse("10000-01-01").is_none());
        assert!(Date::parse("2026-13-01").is_none());
        assert!(Date::parse("2026-01-00").is_none());
        assert!(Date::parse("2026/01/01").is_none());
        assert!(Date::parse("2026-0a-01").is_none());
        assert!(TimeOfDay::parse("12:60").is_none());
        assert!(TimeOfDay::parse("12-00").is_none());
        assert!(TimeOfDay::parse("1a:00").is_none());
        assert_eq!(Weekday::Thursday.to_string(), "thu");
        assert_eq!(Weekday::ALL.map(Weekday::index), [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(TimeOfDay::MIDNIGHT.to_string(), "00:00");
    }
}

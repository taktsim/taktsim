//! The days of `stop-costs` (ADR-0077 §2): each period or shift of the checks file, and the
//! one asked for.

use std::collections::BTreeSet;

use taktsim_components::{CalendarShifts, Domain, ShiftWindow};
use taktsim_model::Document;
use taktsim_units::instant::{Date, Timestamp};

use super::hours::Hours;
use super::invalid;
use crate::Failure;
use crate::checks::Periods;
use crate::compare::{Days, instant_text, no_whole_shift};
use crate::diagnostic::Diagnostic;

/// The days of a checks file, in the run of a model.
pub(super) struct AllDays {
    /// Each whole period or compared shift.
    pub(super) calendar: CalendarShifts,
    /// Those left out by `periods.except`.
    pub(super) except: BTreeSet<u32>,
    /// When the shifts are that `periods.shifts` leaves out, as start and end.
    pub(super) left_out: Vec<(i128, i128)>,
    /// Whether they are periods, which hold what happens at their end.
    pub(super) of_periods: bool,
}

/// More than any shift lasts.
const NINE_DAYS: u64 = 9 * 86_400_000_000_000;

/// The horizon of a run through all periods of `periods`, or through every shift that
/// begins before the `last` row of the data, in nanoseconds.
pub(super) fn whole_horizon(document: &Document, periods: &Periods, last: u64) -> u64 {
    let horizon = document.experiment().horizon().as_nanos();
    match periods {
        Periods::Every { every, count, .. } => {
            let before = every.saturating_mul(u64::from(count.saturating_sub(1)));
            before.saturating_add(horizon)
        }
        Periods::Calendar { .. } => horizon.max(last.saturating_add(NINE_DAYS)),
    }
}

impl AllDays {
    /// The days of `periods`; `length` is the horizon of the model as given, which is one
    /// period, and `document` its run through all of them. The shifts of a calendar go on to
    /// the one of the `last` row of the data.
    pub(super) fn of<D: Domain>(
        document: &Document,
        periods: &Periods,
        length: u64,
        last: u64,
    ) -> Result<Self, Failure> {
        match periods {
            Periods::Every {
                every,
                count,
                except,
            } => {
                let shifts = (0..*count).filter_map(|number| {
                    let start = every.checked_mul(u64::from(number))?;
                    period(document, number, (start, start.checked_add(length)?))
                });
                let days = Self {
                    calendar: CalendarShifts {
                        calendar: String::new(),
                        names: vec![String::new()],
                        shifts: shifts.collect(),
                    },
                    except: except.clone(),
                    left_out: Vec::new(),
                    of_periods: true,
                };
                days.check_between(document)?;
                Ok(days)
            }
            Periods::Calendar {
                calendar,
                shifts,
                except,
            } => {
                let (length, last) = (i128::from(length), i128::from(last));
                let found = D::calendars(document).into_iter();
                let mut found = found.filter(|c| c.calendar == *calendar);
                let mut found = found.next().unwrap_or_else(|| CalendarShifts {
                    calendar: calendar.clone(),
                    names: Vec::new(),
                    shifts: Vec::new(),
                });
                let named = found.shifts.len();
                let others = found.shifts.iter().filter(|s| !shifts.contains(&s.name));
                let left_out = others.map(|shift| (shift.start, shift.end)).collect();
                found.shifts.retain(|shift| {
                    shifts.contains(&shift.name)
                        && shift.start >= 0
                        && (shift.end <= length || shift.start <= last)
                });
                if found.shifts.is_empty() {
                    return Err(no_whole_shift(calendar, named));
                }
                Ok(Self {
                    calendar: found,
                    except: except.clone(),
                    left_out,
                    of_periods: false,
                })
            }
        }
    }

    /// The replay goes through the nights too, so a model that works between two periods
    /// makes parts that the plant does not.
    fn check_between(&self, document: &Document) -> Result<(), Failure> {
        let days = &self.calendar.shifts;
        let hours = Hours::of(document);
        let works = days.iter().zip(days.iter().skip(1)).find(|(day, next)| {
            let bound = |time: i128| u64::try_from(time).unwrap_or(0);
            day.end < next.start && hours.planned((bound(day.end), bound(next.start))) > 0
        });
        let Some((day, next)) = works else {
            return Ok(());
        };
        Err(invalid(
            Diagnostic::error(
                "stop_costs.time_between_days",
                "the model works between two days of `periods`, and the replay goes through them without a break",
            )
            .at("periods.every")
            .found(format!("working time from {} to {}", text(day.to), text(next.from)))
            .allowed("a model whose ShiftCalendar stops the line outside its days; then `periods` can name the calendar")
            .example("periods: {calendar: day}"),
        ))
    }

    /// As the comparison reads them, in a run from `start` over `horizon`.
    pub(super) fn read(&self, document: &Document, horizon: u64) -> Option<Days<'_>> {
        let start = document.experiment().start()?;
        Some(Days {
            calendar: &self.calendar,
            holds_its_end: self.of_periods,
            start: i128::from(start.instant().as_unix_nanos()),
            horizon: i128::from(horizon),
            offset: start.offset(),
        })
    }

    /// The position of the day asked for: that of the date, or the one that the time lies
    /// in; without either, the last of those in `with_rows`.
    pub(super) fn find(
        &self,
        day: Option<&str>,
        with_rows: &BTreeSet<u32>,
    ) -> Result<usize, Failure> {
        let days = &self.calendar.shifts;
        let Some(asked) = day else {
            let used = |day: &ShiftWindow| {
                with_rows.contains(&day.number) && !self.except.contains(&day.number)
            };
            let last = days.iter().rposition(used);
            return last.ok_or_else(|| {
                invalid(
                    Diagnostic::error(
                        "stop_costs.no_day",
                        "no day of `periods` has a row that a check names",
                    )
                    .at("<observations>")
                    .found("no rows in any day")
                    .allowed(self.all())
                    .example(self.example()),
                )
            });
        };
        let found: Vec<usize> = if let Some(date) = Date::parse(asked) {
            let on = days.iter().enumerate().filter(|(_, day)| day.date == date);
            on.map(|(at, _)| at).collect()
        } else if let Ok((time, _)) = Timestamp::parse_rfc3339(asked) {
            let holds = |day: &ShiftWindow| day.from.0 <= time && time < day.to.0;
            days.iter().position(holds).into_iter().collect()
        } else {
            return Err(invalid(
                Diagnostic::error("stop_costs.day", format!("`{asked}` is not a day"))
                    .at("--day")
                    .found(asked)
                    .allowed("a date, or a time in the day with its offset")
                    .example(self.example()),
            ));
        };
        match found.as_slice() {
            [one] => Ok(*one),
            [] => Err(invalid(
                Diagnostic::error(
                    "stop_costs.no_day",
                    format!("no day of `periods` in the run is at {asked}"),
                )
                .at("--day")
                .found(asked)
                .allowed(self.all())
                .example(self.example()),
            )),
            [first, ..] => {
                let times: Vec<String> = found.iter().map(|at| self.text(*at)).collect();
                Err(invalid(
                    Diagnostic::error(
                        "stop_costs.several_days",
                        format!("{} shifts start on {asked}", times.len()),
                    )
                    .at("--day")
                    .found(asked)
                    .allowed(format!("a time in one of them: {}", times.join("; ")))
                    .example(format!("--day {}", text(days[*first].from))),
                ))
            }
        }
    }

    /// The day at `at` in words: its name, if it has one, its start and its end.
    fn text(&self, at: usize) -> String {
        self.calendar
            .shifts
            .get(at)
            .map_or_else(String::new, |day| {
                let name = if day.name.is_empty() {
                    String::new()
                } else {
                    format!("{} ", day.name)
                };
                format!("{name}{} to {}", text(day.from), text(day.to))
            })
    }

    /// The last day as `--day` takes it: its date, or its start if the date has several.
    fn example(&self) -> String {
        let days = &self.calendar.shifts;
        days.last().map_or_else(String::new, |last| {
            if days.iter().filter(|day| day.date == last.date).count() > 1 {
                format!("--day {}", text(last.from))
            } else {
                format!("--day {}", last.date)
            }
        })
    }

    /// From when to when the days go, for an error.
    fn all(&self) -> String {
        let days = &self.calendar.shifts;
        match (days.first(), days.last()) {
            (Some(first), Some(last)) => format!(
                "a day from {} to {}{}",
                first.date,
                last.date,
                if self.of_periods {
                    "; for a later one, a higher `periods.count`"
                } else {
                    ""
                }
            ),
            _ => "a day of the run".to_owned(),
        }
    }
}

/// A bound of a day as RFC 3339, in its own offset.
pub(super) fn text((time, offset): (Timestamp, taktsim_units::instant::UtcOffset)) -> String {
    instant_text(i128::from(time.as_unix_nanos()), offset)
}

/// A period of `every` as a shift.
fn period(document: &Document, number: u32, (from, to): (u64, u64)) -> Option<ShiftWindow> {
    let start = document.experiment().start()?.instant().as_unix_nanos();
    let local = document.experiment().local_time()?;
    let at = |time: u64| {
        let unix = start.checked_add(i64::try_from(time).ok()?)?;
        let time = Timestamp::from_unix_nanos(unix);
        Some((time, local.offset_at(time)))
    };
    let begins = at(from)?;
    Some(ShiftWindow {
        name: String::new(),
        number,
        date: local.date_of(begins.0).0,
        from: begins,
        to: at(to)?,
        start: i128::from(from),
        end: i128::from(to),
    })
}

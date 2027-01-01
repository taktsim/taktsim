//! Shift calendars on generated models (ADR-0037 §12): the calendar against an
//! expansion written here with no shared code, and lines of Machines, Inspections and
//! Sources that follow it, checked from the trace alone (B7).
//!
//! A generated calendar has 1 to 4 entries, each on some days of the week, on a
//! 5-minute grid, with 0 to 2 breaks; the last may run past midnight. Entries never
//! overlap on the week by construction; some touch, the next starting as one ends, so
//! the two-entry form of a day-long shift is drawn too. Up to two holidays, a start on any weekday at
//! any time of day with one of six offsets, up to two offset changes drawn only as
//! §3's order rule admits, and a horizon of 1 to 21 days. For the lines, each entry
//! also has 0 to 3 planned stops (ADR-0041): windows on the grid, from the shift's
//! start or later, overlapping each other and the breaks as they fall; constant,
//! uniform, triangular or absent starts; constant or exponential durations; chances of
//! 30 to 100 %; each stop counting as a loss or as planned downtime.

mod support;

use proptest::prelude::*;
use support::{Run, load, run_model};
use taktsim_components::{CalendarState, Domain, Flow, FlowMessage, MachineState, SourceState};
use taktsim_core::RunOutcome;
use taktsim_trace::Record;
use taktsim_units::{Count, SimTime};

/// Minutes in a day, and 5-minute slots in one.
const DAY: i64 = 1440;
const SLOTS: u32 = 288;
/// Nanoseconds in a minute.
const MINUTE: u64 = 60_000_000_000;

/// One entry of a generated pattern, in minutes.
#[derive(Debug, Clone)]
struct Entry {
    /// Monday 0 to Sunday 6, in order.
    days: Vec<u8>,
    /// Its start, from midnight.
    from: i64,
    /// Its length; past midnight for a night shift.
    len: i64,
    /// Its breaks, from the shift's start, in order.
    breaks: Vec<(i64, i64)>,
    /// Its planned stops, in the order written.
    stops: Vec<Stop>,
}

/// A generated planned stop, in minutes.
#[derive(Debug, Clone)]
struct Stop {
    /// Its window's start, from the shift's start, and its length.
    from: i64,
    len: i64,
    after: After,
    /// Its duration, and whether that is an exponential's mean.
    duration: u32,
    exponential: bool,
    /// Its chance in percent, if written.
    chance: Option<u32>,
    loss: bool,
}

/// How a generated stop's start in its window is written.
#[derive(Debug, Clone, Copy)]
enum After {
    Absent,
    /// A constant below the window's length, in minutes.
    Constant(i64),
    Uniform,
    Triangular,
}

impl Stop {
    fn yaml(&self, k: usize, shift_from: i64, hhmm: &dyn Fn(i64) -> String) -> String {
        let after = match self.after {
            After::Absent => String::new(),
            After::Constant(m) => format!(", after: {m}min"),
            After::Uniform => format!(", after: {{dist: uniform, min: 0s, max: {}min}}", self.len),
            After::Triangular => format!(
                ", after: {{dist: triangular, min: 0s, mode: {}min, max: {}min}}",
                self.len / 2,
                self.len
            ),
        };
        let duration = if self.exponential {
            format!("{{dist: exponential, mean: {}min}}", self.duration)
        } else {
            format!("{}min", self.duration)
        };
        let chance = self
            .chance
            .map_or(String::new(), |c| format!(", chance: {c}%"));
        let counts = if self.loss {
            "loss"
        } else {
            "planned_downtime"
        };
        format!(
            "{{stop: p{k}, window: {{from: {}, to: {}}}{after}, duration: {duration}{chance}, \
             counts_as: {counts}}}",
            hhmm(shift_from + self.from),
            hhmm(shift_from + self.from + self.len)
        )
    }
}

/// A generated calendar and the run's local time.
#[derive(Debug, Clone)]
struct Cal {
    entries: Vec<Entry>,
    /// Local dates, as days after the start's date.
    holidays: Vec<i64>,
    /// The start's date, as days after Monday 2 March 2026.
    start_day: i64,
    /// The start's local time of day and offset, in minutes.
    start_minute: i64,
    offset: i64,
    /// Each change: when, in minutes after the start, and the new offset.
    changes: Vec<(i64, i64)>,
    /// The horizon in hours.
    hours: i64,
    /// What is different on single dates (ADR-0074).
    exceptions: Vec<Different>,
}

/// A shift's start, end and breaks, in minutes from the midnight of its date.
type Day = (i64, i64, Vec<(i64, i64)>);

/// The shift of one entry on one date, other than usual.
#[derive(Debug, Clone)]
struct Different {
    /// The date, as days after the start's date, and the entry.
    date: i64,
    entry: usize,
    /// Its start and end in minutes from that date's midnight; `None` is closed.
    hours: Option<(i64, i64)>,
    /// All its breaks, in minutes from that date's midnight; `None`: the usual ones, cut.
    breaks: Option<(i64, i64)>,
}

impl Cal {
    /// Whether the pattern has a shift of `entry` on `date`.
    fn usual(&self, date: i64, entry: usize) -> bool {
        let weekday = (self.start_day + date).rem_euclid(7);
        !self.holidays.contains(&date)
            && self.entries[entry]
                .days
                .iter()
                .any(|d| i64::from(*d) == weekday)
    }

    /// The shift of `entry` on `date`: its start, end and breaks, in minutes from that
    /// date's midnight.
    fn on(&self, date: i64, entry: usize) -> Option<Day> {
        let e = &self.entries[entry];
        let breaks = || e.breaks.iter().map(|(b, f)| (e.from + b, e.from + f));
        let different = self
            .exceptions
            .iter()
            .find(|x| (x.date, x.entry) == (date, entry));
        let Some(x) = different else {
            return self
                .usual(date, entry)
                .then(|| (e.from, e.from + e.len, breaks().collect()));
        };
        let (from, to) = x.hours?;
        let breaks = x.breaks.map_or_else(
            || {
                breaks()
                    .map(|(b, f)| (b.max(from), f.min(to)))
                    .filter(|(b, f)| b < f)
                    .collect()
            },
            |b| vec![b],
        );
        Some((from, to, breaks))
    }

    /// Whether the shift of `entry` on `date` overlaps another on the local clock.
    fn overlaps(&self, date: i64, entry: usize) -> bool {
        let Some((from, to, _)) = self.on(date, entry) else {
            return false;
        };
        (-2..=2).any(|days| {
            (0..self.entries.len()).any(|other| {
                (days, other) != (0, entry)
                    && self
                        .on(date + days, other)
                        .is_some_and(|(a, b, _)| days * DAY + a < to && from < days * DAY + b)
            })
        })
    }

    /// The `exceptions` section, with each key that differs from the usual written.
    fn exceptions(&self) -> String {
        if self.exceptions.is_empty() {
            return String::new();
        }
        let hhmm = |m: i64| format!("\"{:02}:{:02}\"", m.rem_euclid(DAY) / 60, m.rem_euclid(60));
        let entries: Vec<String> = self
            .exceptions
            .iter()
            .map(|x| {
                let e = &self.entries[x.entry];
                let mut keys = vec![
                    format!("date: \"{}\"", date(self.start_day + x.date)),
                    format!("calendar: cal, shift: s{}", x.entry),
                ];
                match x.hours {
                    None => keys.push("closed: true".to_owned()),
                    Some((from, to)) => {
                        if !self.usual(x.date, x.entry) {
                            keys.push("extra: true".to_owned());
                        }
                        if from != e.from {
                            keys.push(format!("from: {}", hhmm(from)));
                        }
                        if to != e.from + e.len {
                            keys.push(format!("to: {}", hhmm(to)));
                        }
                        if let Some((b, f)) = x.breaks {
                            keys.push(format!("breaks: [{{from: {}, to: {}}}]", hhmm(b), hhmm(f)));
                        }
                    }
                }
                format!("  - {{{}}}\n", keys.join(", "))
            })
            .collect();
        format!("exceptions:\n{}", entries.concat())
    }

    fn horizon(&self) -> i64 {
        self.hours * 60
    }

    /// The offset in force `u` minutes after the start.
    fn offset_at(&self, u: i64) -> i64 {
        self.changes
            .iter()
            .take_while(|(at, _)| *at <= u)
            .last()
            .map_or(self.offset, |(_, o)| *o)
    }

    /// Local time `u` minutes after the start, as minutes from the start's local
    /// midnight.
    fn local(&self, u: i64) -> i64 {
        self.start_minute + u + self.offset_at(u) - self.offset
    }

    /// The instant of local time `l` (minutes from the start's local midnight), in
    /// minutes after the start: the first if it comes twice, the change if it is
    /// skipped (G1).
    fn instant(&self, l: i64) -> Option<i64> {
        let mut bounds = vec![(i64::MIN, self.offset)];
        bounds.extend(self.changes.iter().copied());
        let mut first = None;
        for (i, &(lo, o)) in bounds.iter().enumerate() {
            let hi = bounds.get(i + 1).map_or(i64::MAX, |(at, _)| *at);
            let u = l - self.start_minute + self.offset - o;
            if lo <= u && u < hi {
                first = Some(first.map_or(u, |f: i64| f.min(u)));
            }
        }
        if first.is_some() {
            return first;
        }
        for i in 1..bounds.len() {
            let (at, after) = bounds[i];
            let before = bounds[i - 1].1;
            let shift = self.start_minute - self.offset + at;
            if before < after && shift + before <= l && l < shift + after {
                return Some(at);
            }
        }
        // Neither met nor skipped: the expansion here is wrong.
        None
    }

    /// The shifts that meet the run, in time order: entry, start, end and breaks, in
    /// minutes after the start.
    fn shifts(&self) -> Option<Vec<Occurrence>> {
        let last = self.local(self.horizon()).div_euclid(DAY) + 2;
        let mut out = Vec::new();
        for date in -2..=last {
            for (j, e) in (0_u16..).zip(&self.entries) {
                let Some((begin, end, pauses)) = self.on(date, usize::from(j)) else {
                    continue;
                };
                let midnight = date * DAY;
                let base = midnight + e.from;
                let (from, to) = (
                    self.instant(midnight + begin)?,
                    self.instant(midnight + end)?,
                );
                if from >= to || from >= self.horizon() || to <= 0 {
                    continue;
                }
                let mut breaks = Vec::new();
                for (b, f) in pauses {
                    let (b, f) = (self.instant(midnight + b)?, self.instant(midnight + f)?);
                    if b < f {
                        breaks.push((b, f));
                    }
                }
                out.push(Occurrence {
                    entry: j,
                    base,
                    from,
                    to,
                    breaks,
                });
            }
        }
        out.sort_by_key(|o| o.from);
        Some(out)
    }

    /// The calendar's state from each time it changes, read from [`Self::shifts`].
    fn expected(&self) -> Option<Vec<Note>> {
        let shifts = self.shifts()?;
        let mut times = vec![0];
        for o in &shifts {
            times.extend([o.from, o.to]);
            times.extend(o.breaks.iter().flat_map(|(b, f)| [*b, *f]));
        }
        times.retain(|t| (0..self.horizon()).contains(t));
        times.sort_unstable();
        times.dedup();
        let mut notes: Vec<Note> = Vec::new();
        for t in times {
            let inside: Vec<(u32, &Occurrence)> = (0_u32..)
                .zip(&shifts)
                .filter(|(_, o)| o.from <= t && t < o.to)
                .collect();
            if inside.len() > 1 {
                // Shifts never overlap (§2): the expansion here is wrong.
                return None;
            }
            let note = inside.first().map_or((CalendarState::Off, None), |(n, o)| {
                let state = if o.breaks.iter().any(|(b, f)| *b <= t && t < *f) {
                    CalendarState::Break
                } else {
                    CalendarState::Working
                };
                (state, Some((o.entry, *n)))
            });
            if notes.last().is_none_or(|last| (last.1, last.2) != note) {
                notes.push((minutes(t), note.0, note.1));
            }
        }
        Some(notes)
    }

    /// The calendar component, `cal`.
    fn component(&self) -> String {
        let hhmm = |m: i64| format!("\"{:02}:{:02}\"", m.rem_euclid(DAY) / 60, m.rem_euclid(60));
        let names = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
        let entries: Vec<String> = self
            .entries
            .iter()
            .enumerate()
            .map(|(j, e)| {
                let days: Vec<&str> = e.days.iter().map(|d| names[usize::from(*d)]).collect();
                let breaks = if e.breaks.is_empty() {
                    String::new()
                } else {
                    let list: Vec<String> = e
                        .breaks
                        .iter()
                        .map(|(b, f)| {
                            format!("{{from: {}, to: {}}}", hhmm(e.from + b), hhmm(e.from + f))
                        })
                        .collect();
                    format!(", breaks: [{}]", list.join(", "))
                };
                let stops = if e.stops.is_empty() {
                    String::new()
                } else {
                    let list: Vec<String> = e
                        .stops
                        .iter()
                        .enumerate()
                        .map(|(k, s)| s.yaml(k, e.from, &hhmm))
                        .collect();
                    format!(", planned_stops: [{}]", list.join(", "))
                };
                format!(
                    "{{shift: s{j}, days: [{}], from: {}, to: {}{breaks}{stops}}}",
                    days.join(", "),
                    hhmm(e.from),
                    hhmm(e.from + e.len)
                )
            })
            .collect();
        let holidays = if self.holidays.is_empty() {
            String::new()
        } else {
            let list: Vec<String> = self
                .holidays
                .iter()
                .map(|d| format!("\"{}\"", date(self.start_day + d)))
                .collect();
            format!(", holidays: [{}]", list.join(", "))
        };
        format!(
            "  - {{id: cal, type: ShiftCalendar, pattern: [{}]{holidays}}}",
            entries.join(", ")
        )
    }

    /// The experiment: `start`, `offset_changes` and the horizon.
    fn experiment(&self) -> String {
        let start = stamp(self.start_day * DAY + self.start_minute, self.offset);
        let changes = if self.changes.is_empty() {
            String::new()
        } else {
            let list: Vec<String> = self
                .changes
                .iter()
                .map(|&(at, o)| {
                    let local = self.start_day * DAY + self.start_minute + at + o - self.offset;
                    format!("\"{}\"", stamp(local, o))
                })
                .collect();
            format!(", offset_changes: [{}]", list.join(", "))
        };
        format!(
            "experiment: {{type: terminating, start: \"{start}\"{changes}, horizon: {}h}}",
            self.hours
        )
    }
}

/// A shift of the expansion, in minutes after the start.
#[derive(Debug, Clone)]
struct Occurrence {
    entry: u16,
    /// Its usual start in local time, in minutes from the start's local midnight.
    base: i64,
    from: i64,
    to: i64,
    breaks: Vec<(i64, i64)>,
}

/// A calendar's note: when, its state, and its shift as (entry, number).
type Note = (SimTime, CalendarState, Option<(u16, u32)>);

fn minutes(m: i64) -> SimTime {
    SimTime::from_nanos(m.unsigned_abs() * MINUTE)
}

/// The date `days` after Monday 2 March 2026, by the civil-from-days algorithm
/// (H. Hinnant), with no date code of the crate.
fn date(days: i64) -> String {
    let z = 20_514 + days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year}-{month:02}-{day:02}")
}

/// The RFC 3339 text of local time `local` (minutes after Monday 2 March 2026,
/// 00:00) at `offset`.
fn stamp(local: i64, offset: i64) -> String {
    let sign = if offset < 0 { '-' } else { '+' };
    let (day, minute) = (local.div_euclid(DAY), local.rem_euclid(DAY));
    format!(
        "{}T{:02}:{:02}:00{sign}{:02}:{:02}",
        date(day),
        minute / 60,
        minute % 60,
        offset.abs() / 60,
        offset.abs() % 60
    )
}

/// An entry from its days, its start and end slots, and its break slots inside it.
fn entry(days: Vec<u8>, from: u32, to: u32, breaks: &[u32]) -> Entry {
    let breaks = breaks
        .chunks(2)
        .map(|b| (i64::from(b[0] - from) * 5, i64::from(b[1] - from) * 5))
        .collect();
    Entry {
        days,
        from: i64::from(from) * 5,
        len: i64::from(to - from) * 5,
        breaks,
        stops: Vec::new(),
    }
}

/// 0 to 3 planned stops in a shift of `len` minutes.
fn stops_in(len: i64) -> impl Strategy<Value = Vec<Stop>> {
    let slots = len / 5;
    let one = (0..slots)
        .prop_flat_map(move |from| (Just(from), 1..=slots - from))
        .prop_flat_map(|(from, window)| {
            (
                Just(from),
                Just(window),
                prop_oneof![
                    Just(After::Absent),
                    (0..window).prop_map(|m| After::Constant(m * 5)),
                    Just(After::Uniform),
                    Just(After::Triangular),
                ],
                (5..=120_u32, any::<bool>()),
                proptest::option::of(30..=100_u32),
                any::<bool>(),
            )
        })
        .prop_map(
            |(from, window, after, (duration, exponential), chance, loss)| Stop {
                from: from * 5,
                len: window * 5,
                after,
                duration,
                exponential,
                chance,
                loss,
            },
        );
    proptest::collection::vec(one, 0..=3)
}

/// `cal` with planned stops in its entries.
fn with_stops(cal: Cal) -> impl Strategy<Value = Cal> {
    let lists: Vec<_> = cal.entries.iter().map(|e| stops_in(e.len)).collect();
    lists.prop_map(move |lists| {
        let mut cal = cal.clone();
        for (e, stops) in cal.entries.iter_mut().zip(lists) {
            e.stops = stops;
        }
        cal
    })
}

/// Breaks inside the slots `from` to `to`: none, one or two, starting after the shift
/// and ending before it.
fn breaks_in(from: u32, to: u32) -> impl Strategy<Value = Vec<u32>> {
    let inside: Vec<u32> = (from + 1..to).collect();
    let most = (inside.len() / 2).min(2);
    (0..=most).prop_flat_map(move |n| proptest::sample::subsequence(inside.clone(), 2 * n))
}

fn days() -> impl Strategy<Value = Vec<u8>> {
    proptest::sample::subsequence((0..7_u8).collect::<Vec<_>>(), 1..=7)
}

/// Each entry's start and end slots, from `2k` points in order: past midnight for the
/// last if `night`, up to `end` or the first start the next day; and always shorter
/// than a day. A whole day (from midnight to midnight) ends at 23:55 instead, as the
/// loader refuses a shift with the same start and end (#158). An entry after the first
/// starts where the one before ends if `touch` says so for it (ADR-0037 §2: touching
/// shifts make one stretch of working time); with two entries from midnight to
/// midnight, that is the two-entry form of a day-long shift (#160).
fn spans(points: &[u32], night: bool, end: u32, touch: &[bool]) -> Vec<(u32, u32)> {
    let k = points.len() / 2;
    (0..k)
        .map(|i| {
            let from = if i > 0 && touch.get(i).copied().unwrap_or(false) {
                points[2 * i - 1]
            } else {
                points[2 * i]
            };
            let to = points[2 * i + 1];
            let past = SLOTS + end.min(points[0]);
            if night && i == k - 1 && past - from < SLOTS {
                (from, past)
            } else if to - from == SLOTS {
                (from, to - 1)
            } else {
                (from, to)
            }
        })
        .collect()
}

/// 1 to 4 entries on stretches of the day that may touch but not overlap; the last may
/// run past midnight, up to the first one's start.
fn entries() -> impl Strategy<Value = Vec<Entry>> {
    (1..=4_usize)
        .prop_flat_map(|k| {
            (
                proptest::sample::subsequence((0..=SLOTS).collect::<Vec<_>>(), 2 * k),
                any::<bool>(),
                0..=SLOTS,
                proptest::collection::vec(proptest::bool::weighted(0.3), k),
            )
        })
        .prop_flat_map(|(points, night, end, touch)| {
            spans(&points, night, end, &touch)
                .into_iter()
                .map(|(from, to)| {
                    (days(), breaks_in(from, to))
                        .prop_map(move |(days, breaks)| entry(days, from, to, &breaks))
                })
                .collect::<Vec<_>>()
        })
}

/// Up to two changes, each of half an hour to two hours either way, the second's
/// stretch of local time beginning at or after the end of the first's (§3).
fn changes(offset: i64) -> impl Strategy<Value = Vec<(i64, i64)>> {
    let delta = proptest::sample::select(vec![-120_i64, -60, -30, 30, 60, 120]);
    (
        0..=2_usize,
        1..=23 * i64::from(SLOTS),
        1..=10 * i64::from(SLOTS),
        delta.clone(),
        delta,
    )
        .prop_map(move |(n, first, gap, d1, d2)| {
            let (o1, o2) = (offset + d1, offset + d1 + d2);
            let c1 = first * 5;
            let needed = offset.max(o1) - o1.min(o2);
            let c2 = c1 + (gap * 5).max(needed).max(5);
            [(c1, o1), (c2, o2)].into_iter().take(n).collect()
        })
}

fn calendar() -> impl Strategy<Value = Cal> {
    (
        proptest::sample::select(vec![-420_i64, -300, 0, 60, 120, 330]),
        0..7_i64,
        0..i64::from(SLOTS),
        24..=21 * 24_i64,
    )
        .prop_flat_map(|(offset, start_day, slot, hours)| {
            (
                entries(),
                proptest::collection::btree_set(-1..=22_i64, 0..=2),
                changes(offset),
            )
                .prop_map(move |(entries, holidays, changes)| Cal {
                    entries,
                    holidays: holidays.into_iter().collect(),
                    start_day,
                    start_minute: slot * 5,
                    offset,
                    changes,
                    hours,
                    exceptions: vec![],
                })
        })
        .prop_flat_map(with_exceptions)
}

/// `cal` with up to five exceptions: closed shifts, other hours, other breaks and extra
/// shifts. One that the loader refuses, as it overlaps another shift or its time would be
/// read as on another day, is left out.
fn with_exceptions(cal: Cal) -> impl Strategy<Value = Cal> {
    let one = (
        -1..=21_i64,
        0..cal.entries.len(),
        proptest::bool::weighted(0.2),
        (-40..=40_i64, -40..=40_i64),
        proptest::option::weighted(0.3, (1..SLOTS, 1..SLOTS)),
    );
    proptest::collection::vec(one, 0..=5).prop_map(move |list| {
        let mut cal = cal.clone();
        for (date, entry, closed, (earlier, later), pause) in list {
            let e = &cal.entries[entry];
            let usual = cal.usual(date, entry);
            let end = e.from + e.len;
            let (from, to) = (e.from + earlier * 5, end + later * 5);
            // As the loader reads a time of day: before the usual end if it can be.
            let read = if from.rem_euclid(DAY) + DAY < end {
                from.rem_euclid(DAY) + DAY
            } else {
                from.rem_euclid(DAY)
            };
            let breaks = pause.map(|(a, b)| {
                let (a, b) = (i64::from(a.min(b)) * 5, i64::from(a.max(b)) * 5);
                (from + a, from + b)
            });
            let fits = closed
                || (read == from
                    && 0 < to - from
                    && to - from < DAY
                    && breaks.is_none_or(|(a, b)| a < b && b < to)
                    && !(usual && from == e.from && to == end && breaks.is_none()));
            let again = cal
                .exceptions
                .iter()
                .any(|x| (x.date, x.entry) == (date, entry));
            if !fits || again || (closed && !usual) {
                continue;
            }
            cal.exceptions.push(Different {
                date,
                entry,
                hours: (!closed).then_some((from, to)),
                breaks: breaks.filter(|_| !closed),
            });
            if cal.overlaps(date, entry) {
                cal.exceptions.pop();
            }
        }
        cal
    })
}

/// The time of a record.
fn time_of(record: &Record<FlowMessage>) -> SimTime {
    match record {
        Record::Event { time, .. }
        | Record::ItemCreated { time, .. }
        | Record::ItemDisposed { time, .. }
        | Record::Note { time, .. }
        | Record::Decision { time, .. } => *time,
    }
}

/// The notes of the calendar `cal`, the last of each instant, each different from the
/// one before.
fn calendar_notes(r: &Run) -> Vec<Note> {
    let id = r.id("cal");
    let notes = r.records.iter().filter_map(|record| match record {
        Record::Note {
            time,
            by,
            message: FlowMessage::CalendarState(note),
        } if *by == id => Some((
            *time,
            (note.state(), note.shift().map(|s| (s.entry, s.number))),
        )),
        Record::Event { .. }
        | Record::ItemCreated { .. }
        | Record::ItemDisposed { .. }
        | Record::Note { .. }
        | Record::Decision { .. } => None,
    });
    at_ends(notes)
        .into_iter()
        .map(|(time, (state, shift))| (time, state, shift))
        .collect()
}

/// The state at the end of each instant, from notes in order; a state that goes on is
/// left out.
fn at_ends<S: PartialEq + Copy>(notes: impl Iterator<Item = (SimTime, S)>) -> Vec<(SimTime, S)> {
    let mut ends: Vec<(SimTime, S)> = Vec::new();
    for (time, state) in notes {
        match ends.last_mut() {
            Some(last) if last.0 == time => last.1 = state,
            Some(_) | None => ends.push((time, state)),
        }
    }
    let mut states: Vec<(SimTime, S)> = Vec::new();
    for (time, state) in ends {
        if states.last().is_none_or(|(_, last)| *last != state) {
            states.push((time, state));
        }
    }
    states
}

/// The stretches `[from, to)` in which `is` holds, from states at the ends of instants,
/// up to `end`.
fn stretches<S: Copy>(
    states: &[(SimTime, S)],
    end: SimTime,
    is: impl Fn(S) -> bool,
) -> Vec<(SimTime, SimTime)> {
    let mut out: Vec<(SimTime, SimTime)> = Vec::new();
    for (i, &(from, state)) in states.iter().enumerate() {
        if from >= end || !is(state) {
            continue;
        }
        let to = states.get(i + 1).map_or(end, |(t, _)| (*t).min(end));
        match out.last_mut() {
            Some(last) if last.1 == from => last.1 = to,
            Some(_) | None => out.push((from, to)),
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// The calendar's notes give the pattern's shifts, breaks and holidays on local
    /// dates and weekdays, with G1 on change days, as an expansion written here reads
    /// them.
    #[test]
    fn the_calendar_follows_its_pattern(cal in calendar()) {
        let (got, expected, yaml) = pattern_notes(&cal);
        prop_assert_eq!(Some(got), expected, "{}", yaml);
    }
}

/// The generated calendars have exceptions of every kind, so that the properties say
/// something about each.
#[test]
fn the_generator_writes_every_kind_of_exception() {
    use proptest::strategy::ValueTree;
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let calendars = calendar();
    let (mut closed, mut extra, mut other, mut breaks) = (0, 0, 0, 0);
    for _ in 0..200 {
        let cal = calendars.new_tree(&mut runner).unwrap().current();
        for x in &cal.exceptions {
            match x.hours {
                None => closed += 1,
                Some(_) if cal.usual(x.date, x.entry) => other += 1,
                Some(_) => extra += 1,
            }
            breaks += usize::from(x.breaks.is_some());
        }
    }
    let found = [closed, extra, other, breaks];
    assert!(found.iter().all(|n| *n >= 10), "{found:?}");
}

/// A calendar's notes within the horizon, those its expansion gives, and its model.
fn pattern_notes(cal: &Cal) -> (Vec<Note>, Option<Vec<Note>>, String) {
    let yaml = format!(
        "format: \"1.0\"\nmodel: {{name: test}}\n{}\ncomponents:\n{}\n  \
         - {{id: source, type: Source, interarrival: 1d}}\n  - {{id: sink, type: Sink}}\n\
         flow:\n  - [source, sink]\n{}",
        cal.experiment(),
        cal.component(),
        cal.exceptions()
    );
    let r = run_model(&load(&yaml), 1);
    let end = minutes(cal.horizon());
    let got: Vec<Note> = calendar_notes(&r)
        .into_iter()
        .filter(|n| n.0 < end)
        .collect();
    (got, cal.expected(), yaml)
}

/// Saturday's shift starts at 00:55, ten minutes before the clock goes back from 01:05
/// to 23:05 on Friday, and the run ends at 23:25, on Friday's date: the shift has begun
/// all the same.
#[test]
fn a_shift_that_began_before_the_clock_went_back_over_midnight_is_in_the_run() {
    let cal = Cal {
        entries: vec![entry(vec![5], 11, 22, &[])],
        holidays: vec![],
        start_day: 2,
        start_minute: 625,
        offset: 330,
        changes: vec![(23_920, 210)],
        hours: 399,
        exceptions: vec![],
    };
    let (got, expected, yaml) = pattern_notes(&cal);
    assert_eq!(
        got.last(),
        Some(&(minutes(23_910), CalendarState::Working, Some((0, 2)))),
        "{yaml}"
    );
    assert_eq!(Some(got), expected, "{yaml}");
}

/// The clock goes back 25 hours, from 00:30 on Sunday over two midnights to 23:30 on
/// Friday, and the run ends 15 minutes later: Sunday's shift, from 00:10, has begun.
#[test]
fn a_shift_that_began_before_the_clock_went_back_over_two_midnights_is_in_the_run() {
    let cal = Cal {
        entries: vec![entry(vec![6], 2, 60, &[])],
        holidays: vec![],
        start_day: 5,
        start_minute: 705,
        offset: 780,
        changes: vec![(765, -720)],
        hours: 13,
        exceptions: vec![],
    };
    let (got, expected, yaml) = pattern_notes(&cal);
    assert_eq!(
        got.last(),
        Some(&(minutes(745), CalendarState::Working, Some((0, 0)))),
        "{yaml}"
    );
    assert_eq!(Some(got), expected, "{yaml}");
}

/// A line that works one hour a week ends at its horizon with a unit in the machine, not
/// at a standstill, however far away its next shift is.
#[test]
fn the_next_shift_is_found_past_a_holiday_and_a_change_of_offset() {
    for (case, experiment, calendar) in [
        (
            "the next Sunday is a holiday",
            r#"start: "2026-03-29T01:00:00+01:00", horizon: 12h"#,
            r#"pattern: [{shift: s, days: [sun], from: "02:00", to: "03:00"}], holidays: ["2026-04-05"]"#,
        ),
        (
            "the clock skips the next Sunday's shift",
            r#"start: "2026-03-22T01:00:00+01:00", offset_changes: ["2026-03-29T03:00:00+02:00"], horizon: 12h"#,
            r#"pattern: [{shift: s, days: [sun], from: "02:00", to: "03:00"}]"#,
        ),
        (
            "Saturday's shift is over before the clock goes back to Friday",
            r#"start: "2026-03-06T12:00:00+05:30", offset_changes: ["2026-03-06T23:05:00+03:30"], horizon: 805min"#,
            r#"pattern: [{shift: s, days: [sat], from: "00:55", to: "01:00"}]"#,
        ),
    ] {
        let model = load(&format!(
            "format: \"1.0\"\nmodel: {{name: test}}\n\
             experiment: {{type: terminating, {experiment}}}\ncomponents:\n  \
             - {{id: cal, type: ShiftCalendar, {calendar}}}\n  \
             - {{id: source, type: Source, interarrival: 1min}}\n  \
             - {{id: machine, type: Machine, cycle_time: 5h}}\n  - {{id: sink, type: Sink}}\n\
             shifts:\n  - {{calendar: cal, applies_to: [source, machine], work: pause}}\n\
             flow:\n  - [source, machine, sink]\n"
        ));
        let report = run_model(&model, 1).report;
        assert!(report.items.held > Count::ZERO, "{case}");
        assert_eq!(report.summary.outcome, RunOutcome::Horizon, "{case}");
    }
}

/// #158: the points 0 and 288 drew a shift from 00:00 to 00:00, which the loader
/// refuses. It is drawn from 00:00 to 23:55, and that calendar (the failing case's
/// days, Wednesday, Saturday and Sunday) follows its pattern.
#[test]
fn a_whole_day_is_drawn_ending_at_23_55() {
    assert_eq!(spans(&[0, SLOTS], false, 0, &[false]), vec![(0, SLOTS - 1)]);
    assert_eq!(spans(&[0, SLOTS], true, 0, &[false]), vec![(0, SLOTS - 1)]);
    // A shift that ends at midnight, but not from it, keeps its end.
    assert_eq!(spans(&[1, SLOTS], false, 0, &[false]), vec![(1, SLOTS)]);
    let cal = Cal {
        entries: vec![entry(vec![2, 5, 6], 0, SLOTS - 1, &[])],
        holidays: vec![],
        start_day: 0,
        start_minute: 0,
        offset: 60,
        changes: vec![],
        hours: 7 * 24,
        exceptions: vec![],
    };
    let (got, expected, yaml) = pattern_notes(&cal);
    assert!(yaml.contains("from: \"00:00\", to: \"23:55\""), "{yaml}");
    assert_eq!(Some(got), expected, "{yaml}");
}

/// #160: the two-entry form of a day-long shift (ADR-0037 §2), `00:00` to `12:00` and
/// `12:00` to `00:00`, is drawn by touching spans and follows its pattern: one stretch
/// of working time with a note at each boundary. On every day, and on Wednesday only
/// with a break in each half, an offset change and a holiday.
#[test]
fn a_day_long_shift_in_two_entries_follows_its_pattern() {
    let half = SLOTS / 2;
    assert_eq!(
        spans(&[0, 1, half, SLOTS], false, 0, &[false, true]),
        vec![(0, 1), (1, SLOTS)]
    );
    assert_eq!(
        spans(&[0, half, half + 1, SLOTS], true, 0, &[false, true]),
        vec![(0, half), (half, SLOTS)]
    );
    let every_day = Cal {
        entries: vec![
            entry((0..7).collect(), 0, half, &[]),
            entry((0..7).collect(), half, SLOTS, &[]),
        ],
        holidays: vec![],
        start_day: 0,
        start_minute: 600,
        offset: 60,
        changes: vec![],
        hours: 3 * 24,
        exceptions: vec![],
    };
    let wednesday = Cal {
        entries: vec![
            entry(vec![2], 0, half, &[12, 24]),
            entry(vec![2], half, SLOTS, &[200, 212]),
        ],
        holidays: vec![9],
        start_day: 0,
        start_minute: 0,
        offset: 60,
        changes: vec![(2 * 1440 + 600, 120)],
        hours: 14 * 24,
        exceptions: vec![],
    };
    for cal in [every_day, wednesday] {
        let (got, expected, yaml) = pattern_notes(&cal);
        assert!(
            yaml.contains("from: \"00:00\", to: \"12:00\"")
                && yaml.contains("from: \"12:00\", to: \"00:00\""),
            "{yaml}"
        );
        assert!(
            got.windows(2).any(|w| w[0].1 == CalendarState::Working
                && w[1].1 == CalendarState::Working
                && w[0].2.map(|s| s.0) != w[1].2.map(|s| s.0)),
            "the halves meet with no time off between: {got:?}"
        );
        assert_eq!(Some(got), expected, "{yaml}");
    }
}

/// How a follower's work, repairs or failures go while off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    Pause,
    Other,
}

/// A station of a generated line.
#[derive(Debug, Clone)]
struct Station {
    /// A constant cycle (or inspection) time, in minutes.
    cycle: u32,
    capacity: u32,
    /// `mtbf` in hours and `mttr` in minutes.
    failures: Option<(u32, u32)>,
    /// `work`, `repairs` and `failures` if it follows the calendar.
    follows: Option<(Rule, Rule, Rule)>,
}

/// A line: a Source, `a`, a buffer, the Inspection `qc`, `b`, a Sink.
#[derive(Debug, Clone)]
struct Line {
    cal: Cal,
    interarrival: u32,
    exponential: bool,
    source_follows: bool,
    a: Station,
    buffer: u32,
    qc: Station,
    scrap: u32,
    b: Station,
    seed: u64,
}

impl Line {
    fn stations(&self) -> [(&'static str, &Station); 3] {
        [("a", &self.a), ("qc", &self.qc), ("b", &self.b)]
    }

    fn yaml(&self) -> String {
        let failures = |s: &Station| {
            s.failures.map_or(String::new(), |(mtbf, mttr)| {
                format!(", mtbf: {mtbf}h, mttr: {mttr}min")
            })
        };
        let interarrival = if self.exponential {
            format!("{{dist: exponential, mean: {}min}}", self.interarrival)
        } else {
            format!("{}min", self.interarrival)
        };
        let word = |rule: Rule, other: &str| match rule {
            Rule::Pause => "pause".to_owned(),
            Rule::Other => other.to_owned(),
        };
        let mut shifts = Vec::new();
        if self.source_follows {
            shifts.push("  - {calendar: cal, applies_to: [source]}".to_owned());
        }
        for (name, s) in self.stations() {
            if let Some((work, repairs, fails)) = s.follows {
                let clocks = if s.failures.is_some() {
                    format!(
                        ", repairs: {}, failures: {}",
                        word(repairs, "continue"),
                        word(fails, "continue")
                    )
                } else {
                    String::new()
                };
                shifts.push(format!(
                    "  - {{calendar: cal, applies_to: [{name}], work: {}{clocks}}}",
                    word(work, "finish")
                ));
            }
        }
        let shifts = if shifts.is_empty() {
            String::new()
        } else {
            format!("shifts:\n{}\n", shifts.join("\n"))
        };
        format!(
            "format: \"1.0\"\nmodel: {{name: test}}\n{}\ncomponents:\n{}\n  \
             - {{id: source, type: Source, interarrival: {interarrival}}}\n  \
             - {{id: a, type: Machine, cycle_time: {}min, capacity: {} parts{}}}\n  \
             - {{id: buf, type: Buffer, capacity: {} parts}}\n  \
             - {{id: qc, type: Inspection, inspection_time: {}min, scrap_rate: {}%{}}}\n  \
             - {{id: b, type: Machine, cycle_time: {}min{}}}\n  \
             - {{id: sink, type: Sink}}\n\
             flow:\n  - [source, a, buf, qc, b, sink]\n{shifts}{}",
            self.cal.experiment(),
            self.cal.component(),
            self.a.cycle,
            self.a.capacity,
            failures(&self.a),
            self.buffer,
            self.qc.cycle,
            self.scrap,
            failures(&self.qc),
            self.b.cycle,
            failures(&self.b),
            self.cal.exceptions(),
        )
    }

    /// The components that follow the calendar.
    fn followers(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.source_follows {
            out.push("source");
        }
        for (name, s) in self.stations() {
            if s.follows.is_some() {
                out.push(name);
            }
        }
        out
    }
}

fn rule() -> impl Strategy<Value = Rule> {
    prop_oneof![Just(Rule::Pause), Just(Rule::Other)]
}

fn station(capacities: std::ops::RangeInclusive<u32>) -> impl Strategy<Value = Station> {
    (
        1..=90_u32,
        capacities,
        proptest::option::of((2..=30_u32, 5..=180_u32)),
        proptest::option::weighted(0.8, (rule(), rule(), rule())),
    )
        .prop_map(|(cycle, capacity, failures, follows)| Station {
            cycle,
            capacity,
            failures,
            follows,
        })
}

fn line() -> impl Strategy<Value = Line> {
    (
        calendar().prop_flat_map(with_stops),
        (1..=60_u32, any::<bool>(), any::<bool>()),
        station(1..=2),
        1..=3_u32,
        station(1..=1),
        0..=30_u32,
        station(1..=1),
        any::<u64>(),
    )
        .prop_map(
            |(cal, (interarrival, exponential, source_follows), a, buffer, qc, scrap, b, seed)| {
                Line {
                    cal,
                    interarrival,
                    exponential,
                    source_follows,
                    a,
                    buffer,
                    qc,
                    scrap,
                    b,
                    seed,
                }
            },
        )
}

/// The calendar's stretches outside working time (`break` and `off`), up to `end`.
fn time_off(r: &Run, end: SimTime) -> Vec<(SimTime, SimTime)> {
    let states: Vec<(SimTime, CalendarState)> = calendar_notes(r)
        .into_iter()
        .map(|(t, s, _)| (t, s))
        .collect();
    stretches(&states, end, |s| s != CalendarState::Working)
}

fn machine_states(r: &Run, name: &str) -> Vec<(SimTime, MachineState)> {
    at_ends(r.machine_notes(name).into_iter().map(|(t, n)| (t, n.state)))
}

fn source_states(r: &Run) -> Vec<(SimTime, SourceState)> {
    at_ends(
        r.source_notes("source")
            .into_iter()
            .map(|(t, n)| (t, n.state)),
    )
}

/// What a calendar tells its followers they are (ADR-0041 §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    Working,
    Off,
    Stopped,
}

/// The condition §4's table gives at the end of each instant, read from the calendar's
/// notes alone: its state, and the stops whose begin note came and end note did not.
fn conditions(line: &Line, r: &Run) -> Vec<(SimTime, Told)> {
    let id = r.id("cal");
    let mut state = CalendarState::Off;
    let mut under: Vec<(u16, u16)> = Vec::new();
    let mut out = Vec::new();
    for (i, record) in r.records.iter().enumerate() {
        match record {
            Record::Note {
                by,
                message: FlowMessage::CalendarState(note),
                ..
            } if *by == id => state = note.state(),
            Record::Note {
                by,
                message:
                    FlowMessage::PlannedStopEdge {
                        entry,
                        stop,
                        begins,
                    },
                ..
            } if *by == id => {
                if *begins {
                    under.push((*entry, *stop));
                } else {
                    under.retain(|s| *s != (*entry, *stop));
                }
            }
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => {}
        }
        let now = time_of(record);
        if r.records
            .get(i + 1)
            .is_some_and(|next| time_of(next) == now)
        {
            continue;
        }
        let loss = |&(entry, stop): &(u16, u16)| {
            line.cal.entries[usize::from(entry)].stops[usize::from(stop)].loss
        };
        let told = match state {
            CalendarState::Working => Told::Working,
            CalendarState::PlannedStop if under.iter().all(loss) => Told::Stopped,
            CalendarState::Break | CalendarState::Off | CalendarState::PlannedStop => Told::Off,
        };
        out.push((now, told));
    }
    at_ends(out.into_iter())
}

/// Each taken stop's notes lie inside its window and its shift (ADR-0041 §7): its begin
/// note inside the window as G1 places it, its end note after it and by the shift's end.
fn check_stop_edges(line: &Line, r: &Run) -> Result<(), TestCaseError> {
    let id = r.id("cal");
    let Some(shifts) = line.cal.shifts() else {
        return Ok(());
    };
    let mut begun: Vec<(u16, u16, SimTime, SimTime)> = Vec::new();
    for record in &r.records {
        let Record::Note {
            time,
            by,
            message:
                FlowMessage::PlannedStopEdge {
                    entry,
                    stop,
                    begins,
                },
        } = record
        else {
            continue;
        };
        if *by != id {
            continue;
        }
        if *begins {
            let shift = shifts.iter().find(|o| {
                o.entry == *entry && minutes(o.from.max(0)) <= *time && *time < minutes(o.to)
            });
            prop_assert!(
                shift.is_some(),
                "stop {}/{} at {:?} in no shift",
                entry,
                stop,
                time
            );
            let Some(o) = shift else { continue };
            let s = &line.cal.entries[usize::from(*entry)].stops[usize::from(*stop)];
            let (Some(from), Some(to)) = (
                line.cal.instant(o.base + s.from),
                line.cal.instant(o.base + s.from + s.len),
            ) else {
                continue;
            };
            prop_assert!(
                minutes(from.max(0)) <= *time && *time <= minutes(to.max(0)) && time.as_nanos() > 0,
                "stop {}/{} begins at {:?} outside {}..{}",
                entry,
                stop,
                time,
                from,
                to
            );
            begun.push((*entry, *stop, *time, minutes(o.to)));
        } else {
            let at = begun.iter().position(|b| (b.0, b.1) == (*entry, *stop));
            prop_assert!(
                at.is_some(),
                "stop {}/{} ends unbegun at {:?}",
                entry,
                stop,
                time
            );
            let Some(at) = at else { continue };
            let (_, _, start, shift_end) = begun.remove(at);
            prop_assert!(
                start < *time && *time <= shift_end,
                "stop {}/{} ends at {:?}",
                entry,
                stop,
                time
            );
        }
    }
    Ok(())
}

/// B7 from the trace: each follower's `off` and `stopped` against the calendar, and
/// what moves while the calendar is outside working time.
fn check_b7(line: &Line, r: &Run) -> Result<(), TestCaseError> {
    let end = r.end;
    let off = time_off(r, end);
    let told = conditions(line, r);
    let told_at = |t: SimTime| {
        told.iter()
            .rev()
            .find(|(at, _)| *at <= t)
            .map_or(Told::Off, |(_, c)| *c)
    };
    let expected_off = stretches(&told, end, |c| c == Told::Off);
    let expected_stopped = stretches(&told, end, |c| c == Told::Stopped);
    check_stop_edges(line, r)?;
    // Under `pause`, and for a Source, `off` and `stopped` together are the calendar's
    // time off, instant for instant, each where §4's table says; under `finish` each
    // stretch of either lies in one, from its start or later, to its end.
    if line.source_follows {
        let states = source_states(r);
        let own = stretches(&states, end, |s| {
            matches!(s, SourceState::Off | SourceState::Stopped)
        });
        prop_assert_eq!(&own, &off, "source");
        let own = stretches(&states, end, |s| s == SourceState::Off);
        prop_assert_eq!(&own, &expected_off, "source off");
        let own = stretches(&states, end, |s| s == SourceState::Stopped);
        prop_assert_eq!(&own, &expected_stopped, "source stopped");
    }
    for (name, s) in line.stations() {
        let Some((work, _, _)) = s.follows else {
            continue;
        };
        let states = machine_states(r, name);
        let resting = |s: MachineState| matches!(s, MachineState::Off | MachineState::Stopped);
        let own = stretches(&states, end, resting);
        // Whenever it rests, it rests as told.
        for &(at, state) in states.iter().filter(|(at, s)| resting(*s) && *at < end) {
            let expected = if state == MachineState::Off {
                Told::Off
            } else {
                Told::Stopped
            };
            prop_assert_eq!(told_at(at), expected, "{} {:?} at {:?}", name, state, at);
        }
        match work {
            Rule::Pause => {
                prop_assert_eq!(&own, &off, "{}", name);
                let own_off = stretches(&states, end, |s| s == MachineState::Off);
                prop_assert_eq!(&own_off, &expected_off, "{} off", name);
                let own_stopped = stretches(&states, end, |s| s == MachineState::Stopped);
                prop_assert_eq!(&own_stopped, &expected_stopped, "{} stopped", name);
            }
            Rule::Other => {
                for &(from, to) in &own {
                    let within = off.iter().find(|(f, t)| *f <= from && to == *t);
                    prop_assert!(
                        within.is_some(),
                        "{} off {:?}..{:?} in {:?}",
                        name,
                        from,
                        to,
                        off
                    );
                    if within.is_some_and(|(f, _)| *f < from) {
                        // Overtime: the last work under way ended then.
                        let before = states
                            .iter()
                            .rev()
                            .find(|(t, _)| *t < from)
                            .map(|(_, s)| *s);
                        prop_assert!(
                            matches!(before, Some(MachineState::Busy | MachineState::Down)),
                            "{} off at {:?} after {:?}",
                            name,
                            from,
                            before
                        );
                    }
                }
            }
        }
    }
    let starts_off = calendar_notes(r)
        .first()
        .is_none_or(|n| n.1 != CalendarState::Working);
    for name in line.followers() {
        check_told(r, name, starts_off)?;
    }
    Ok(())
}

/// From the messages to follower `name`, by §4's table: `OffEnds` only while told
/// `off`, `StopEnds` only while told `stopped`, and no message to what it already is;
/// while it is outside working time it sends no `Accept`, takes a part only on an
/// `Accept` sent before (or a return), sends none on, and a Source creates none.
fn check_told(r: &Run, name: &str, starts_off: bool) -> Result<(), TestCaseError> {
    let id = r.id(name);
    // What it was last told, and the sequence number of the message that ended its
    // working time: what it schedules later is sent while off (none from build).
    let mut condition = if starts_off { Told::Off } else { Told::Working };
    let (mut since, mut promised) = (None::<u64>, 0_u32);
    for record in &r.records {
        match record {
            Record::Event {
                seq,
                target,
                from,
                message,
                ..
            } => {
                let (to_it, by_it) = (*target == id, *from == id);
                let is_off = condition != Told::Working;
                let sent_off = is_off && since.is_none_or(|s| *seq > s);
                let arrive = matches!(message, FlowMessage::Arrive(_));
                let next = match (to_it, <Flow as Domain>::message_name(message)) {
                    (true, "off_begins") => Some(Told::Off),
                    (true, "stop_begins") => Some(Told::Stopped),
                    (true, "off_ends") => {
                        prop_assert_eq!(condition, Told::Off, "{} OffEnds at {}", name, seq);
                        Some(Told::Working)
                    }
                    (true, "stop_ends") => {
                        prop_assert_eq!(condition, Told::Stopped, "{} StopEnds at {}", name, seq);
                        Some(Told::Working)
                    }
                    _ => None,
                };
                if let Some(next) = next {
                    prop_assert_ne!(next, condition, "{} told twice at {}", name, seq);
                    if condition == Told::Working {
                        since = Some(*seq);
                    }
                    condition = next;
                } else if by_it && matches!(message, FlowMessage::Accept) {
                    // An `Accept` sent before working time ended may arrive after it,
                    // to be declined (§5).
                    prop_assert!(!sent_off, "{} accepts while off at {}", name, seq);
                    promised += 1;
                } else if to_it && matches!(message, FlowMessage::Decline) {
                    promised = promised.saturating_sub(1);
                } else if to_it && arrive {
                    prop_assert!(
                        !is_off || promised > 0,
                        "{} takes an unpromised part while off at {}",
                        name,
                        seq
                    );
                    promised = promised.saturating_sub(1);
                } else if by_it && arrive {
                    prop_assert!(!sent_off, "{} sends a part on while off at {}", name, seq);
                }
            }
            Record::ItemCreated { by, .. } if *by == id => {
                prop_assert!(
                    condition == Told::Working,
                    "{} creates a part while off",
                    name
                );
            }
            Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => {}
        }
    }
    Ok(())
}

/// No work lost: at a station of capacity 1 with a constant time, each finished cycle
/// was `busy` for exactly that time, summed over its pieces between pauses.
fn check_work(line: &Line, r: &Run) -> Result<(), TestCaseError> {
    for (name, s) in line.stations() {
        if s.capacity != 1 {
            continue;
        }
        let id = r.id(name);
        let cycle = u64::from(s.cycle) * MINUTE;
        let (mut busy, mut last, mut state, mut cycles) = (0_u64, 0_u64, None, 0_u32);
        for record in &r.records {
            let now = time_of(record).as_nanos();
            match record {
                Record::Note {
                    by,
                    message: FlowMessage::MachineState(note),
                    ..
                } if *by == id => {
                    if state == Some(MachineState::Busy) {
                        busy += now - last;
                    }
                    (last, state) = (now, Some(note.state));
                }
                Record::Event {
                    target,
                    message: FlowMessage::CycleDone { .. },
                    ..
                } if *target == id => {
                    if state == Some(MachineState::Busy) {
                        busy += now - last;
                    }
                    last = now;
                    prop_assert_eq!(busy, cycle, "{} cycle {} at {}", name, cycles, now);
                    busy = 0;
                    cycles += 1;
                }
                Record::Event { .. }
                | Record::ItemCreated { .. }
                | Record::ItemDisposed { .. }
                | Record::Note { .. }
                | Record::Decision { .. } => {}
            }
        }
    }
    Ok(())
}

/// No follower sleeps: at the end of each instant before the horizon, no part that could
/// move sits beside a neighbour with room.
fn check_awake(line: &Line, r: &Run) -> Result<(), TestCaseError> {
    let ids = ["source", "a", "buf", "qc", "b"].map(|n| r.id(n));
    let (mut source, mut a, mut qc, mut b) = (None, None, None, None);
    let mut level = 0_u32;
    let room =
        |s: Option<MachineState>| matches!(s, Some(MachineState::Idle | MachineState::Starved));
    let blocked = |s: Option<MachineState>| s == Some(MachineState::Blocked);
    for (i, record) in r.records.iter().enumerate() {
        match record {
            Record::Note {
                by,
                message: FlowMessage::SourceState(n),
                ..
            } if *by == ids[0] => {
                source = Some(n.state);
            }
            Record::Note {
                by,
                message: FlowMessage::MachineState(n),
                ..
            } => {
                if *by == ids[1] {
                    a = Some(n.state);
                } else if *by == ids[3] {
                    qc = Some(n.state);
                } else if *by == ids[4] {
                    b = Some(n.state);
                }
            }
            Record::Event {
                target,
                from,
                message: FlowMessage::Arrive(_),
                ..
            } => {
                if *target == ids[2] {
                    level += 1;
                }
                if *from == ids[2] {
                    level -= 1;
                }
            }
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Note { .. }
            | Record::Decision { .. } => {}
        }
        let now = time_of(record);
        let instant_ends = r.records.get(i + 1).is_none_or(|next| time_of(next) != now);
        if !instant_ends || now >= r.end {
            continue;
        }
        let asleep = [
            (
                source == Some(SourceState::Blocked) && room(a),
                "source beside a",
            ),
            (blocked(a) && level < line.buffer, "a beside buf"),
            (level > 0 && room(qc), "buf beside qc"),
            (blocked(qc) && room(b), "qc beside b"),
        ];
        for (stuck, what) in asleep {
            prop_assert!(!stuck, "{} at {:?}", what, now);
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// B7: a resource is off exactly when its calendar says, and nothing moves outside
    /// working time but what may.
    #[test]
    fn a_resource_is_off_exactly_when_its_calendar_says(line in line()) {
        let r = run_model(&load(&line.yaml()), line.seed);
        check_b7(&line, &r)?;
    }

    /// Each finished cycle ran for its time, summed over its pieces between pauses.
    #[test]
    fn no_work_is_lost_inside_working_time(line in line()) {
        let r = run_model(&load(&line.yaml()), line.seed);
        check_work(&line, &r)?;
    }

    /// §5's stall argument: at the end of each instant in working time, nothing that
    /// could move waits beside room for it.
    #[test]
    fn no_follower_sleeps_through_working_time(line in line()) {
        let r = run_model(&load(&line.yaml()), line.seed);
        check_awake(&line, &r)?;
    }
}

/// A line's run through the three line checks.
fn check_line(line: &Line) {
    let r = run_model(&load(&line.yaml()), line.seed);
    for (name, checked) in [
        ("B7", check_b7(line, &r)),
        ("work", check_work(line, &r)),
        ("awake", check_awake(line, &r)),
    ] {
        assert!(checked.is_ok(), "{name}: {checked:?}\n{}", line.yaml());
    }
}

/// An entry of a pinned case, in minutes as `Entry` holds them.
fn pinned_entry(days: &[u8], from: i64, len: i64, breaks: &[(i64, i64)]) -> Entry {
    Entry {
        days: days.to_vec(),
        from,
        len,
        breaks: breaks.to_vec(),
        stops: Vec::new(),
    }
}

/// A station of a pinned case.
const fn pinned_station(
    cycle: u32,
    capacity: u32,
    failures: Option<(u32, u32)>,
    follows: (Rule, Rule, Rule),
) -> Station {
    Station {
        cycle,
        capacity,
        failures,
        follows: Some(follows),
    }
}

/// The first case saved in `calendar_properties.proptest-regressions`, pinned since a
/// change to the generator no longer replays it (#161): the B7 bug, an `Accept` sent
/// before an off period ends and delivered after it, told apart by its sequence number.
#[test]
fn the_saved_b7_case_holds() {
    use Rule::{Other, Pause};
    check_line(&Line {
        cal: Cal {
            entries: vec![
                pinned_entry(&[6], 240, 700, &[]),
                pinned_entry(&[2], 950, 75, &[]),
                pinned_entry(&[1], 1090, 20, &[(5, 15)]),
                pinned_entry(&[0, 1, 2, 3, 4, 5, 6], 1140, 195, &[(90, 125), (130, 170)]),
            ],
            holidays: vec![7, 16],
            start_day: 3,
            start_minute: 300,
            offset: 330,
            changes: vec![(18260, 300), (22370, 270)],
            hours: 172,
            exceptions: vec![],
        },
        interarrival: 9,
        exponential: false,
        source_follows: true,
        a: pinned_station(38, 1, Some((4, 95)), (Other, Pause, Other)),
        buffer: 3,
        qc: pinned_station(2, 1, None, (Other, Other, Other)),
        scrap: 5,
        b: pinned_station(82, 1, Some((18, 58)), (Other, Pause, Pause)),
        seed: 16_102_255_912_037_603_443,
    });
}

/// The second saved case, with its one planned stop (ADR-0041), pinned as the first.
#[test]
fn the_saved_planned_stop_case_holds() {
    use Rule::{Other, Pause};
    let mut last = pinned_entry(&[0, 1, 2, 3, 4, 5, 6], 1185, 130, &[(20, 25)]);
    last.stops = vec![Stop {
        from: 0,
        len: 10,
        after: After::Absent,
        duration: 12,
        exponential: false,
        chance: Some(47),
        loss: true,
    }];
    check_line(&Line {
        cal: Cal {
            entries: vec![
                pinned_entry(&[0, 1, 2, 3, 4, 5, 6], 5, 50, &[(20, 30), (40, 45)]),
                pinned_entry(&[2, 3], 560, 115, &[(10, 20), (25, 50)]),
                pinned_entry(&[2, 3, 5], 1050, 115, &[]),
                last,
            ],
            holidays: vec![],
            start_day: 0,
            start_minute: 325,
            offset: -420,
            changes: vec![],
            hours: 136,
            exceptions: vec![],
        },
        interarrival: 49,
        exponential: false,
        source_follows: false,
        a: pinned_station(22, 2, Some((15, 84)), (Pause, Other, Other)),
        buffer: 1,
        qc: pinned_station(65, 1, Some((7, 112)), (Other, Pause, Pause)),
        scrap: 29,
        b: pinned_station(27, 1, None, (Other, Pause, Other)),
        seed: 6_460_432_272_610_236_808,
    });
}

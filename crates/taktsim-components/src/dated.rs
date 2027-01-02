//! What `exceptions` change on single dates (ADR-0074): the shifts of a calendar, and how
//! many people of a group are there.

use std::collections::BTreeMap;

use taktsim_model::{
    Break, Difference, Document, Encode, Exception, FieldPath, Findings, Json, LoadErrorKind,
    Place, suggest,
};
use taktsim_units::instant::{Date, LocalTime, TimeOfDay, Timestamp};

use crate::calendar::{Expansion, Occurrence, ShiftCalendar, break_spans, broken_break, forward};
use crate::operator::Operator;

const MINUTES_PER_DAY: u32 = 24 * 60;

/// One shift of a date: its hours and breaks, in minutes from that date's midnight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DayShift {
    pub(crate) from: u32,
    pub(crate) to: u32,
    pub(crate) breaks: Vec<(u32, u32)>,
}

impl DayShift {
    /// The shift of an entry of a pattern as usual.
    fn usual((from, to): (TimeOfDay, TimeOfDay), breaks: &[Break]) -> Self {
        let begin = u32::from(from.minutes());
        Self {
            from: begin,
            to: begin + forward(from, to),
            breaks: break_spans(from, breaks)
                .map(|(a, b)| (begin + a, begin + b))
                .collect(),
        }
    }
}

/// What the exceptions of one calendar change, by date: the places of the pattern's entries
/// whose shift is another one on that date; `None` is closed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Dated(BTreeMap<Date, BTreeMap<usize, Option<DayShift>>>);

/// What of an exception is wrong.
enum At {
    /// The entry as a whole.
    Entry,
    /// One of its keys.
    Key(&'static str),
    /// One of its `breaks`.
    Break(usize),
}

impl At {
    fn of(&self, exception: &Exception) -> (Place, FieldPath) {
        match self {
            Self::Entry => (exception.place().clone(), exception.path().clone()),
            Self::Key(key) => exception.value(key, None),
            Self::Break(place) => exception.value("breaks", Some(*place)),
        }
    }
}

/// Why an exception cannot be.
struct Refusal {
    at: At,
    kind: Box<LoadErrorKind>,
}

fn refused(at: At, kind: LoadErrorKind) -> Refusal {
    Refusal {
        at,
        kind: Box::new(kind),
    }
}

impl Dated {
    /// What the exceptions of `document` for the calendar `id` change. One that [`check`]
    /// refuses changes nothing.
    pub(crate) fn of(document: &Document, id: &str, calendar: &ShiftCalendar) -> Self {
        let mut dated = Self::default();
        for exception in document.exceptions().iter().filter(|e| e.of().id() == id) {
            if let Ok(changed) = resolve(exception, calendar) {
                dated.0.entry(exception.date()).or_default().extend(changed);
            }
        }
        dated
    }

    /// On how many dates something is different.
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    /// The shifts of `date`, by their place in the pattern of `calendar`.
    pub(crate) fn on(&self, date: Date, calendar: &ShiftCalendar) -> BTreeMap<usize, DayShift> {
        let usual = calendar.usual(date).filter_map(|place| {
            let (_, hours, breaks) = calendar.entry(place)?;
            Some((place, Some(DayShift::usual(hours, breaks))))
        });
        let changed = self.0.get(&date).into_iter().flatten();
        let shifts: BTreeMap<usize, Option<DayShift>> = usual
            .chain(changed.map(|(place, shift)| (*place, shift.clone())))
            .collect();
        shifts
            .into_iter()
            .filter_map(|(place, shift)| Some((place, shift?)))
            .collect()
    }
}

/// The name of the shift at `place` of the pattern.
fn name_of(calendar: &ShiftCalendar, place: usize) -> &str {
    calendar.entry(place).map_or("", |(name, _, _)| name)
}

/// The entries of the pattern that `exception` changes, with their shift on its date.
fn resolve(
    exception: &Exception,
    calendar: &ShiftCalendar,
) -> Result<Vec<(usize, Option<DayShift>)>, Refusal> {
    let date = exception.date();
    let named = |place: &usize| {
        exception
            .shift()
            .is_none_or(|shift| shift == name_of(calendar, *place))
    };
    if let Some(shift) = exception.shift()
        && !calendar.names().any(|name| name == shift)
    {
        return Err(refused(At::Key("shift"), unknown_shift(shift, calendar)));
    }
    let today: Vec<usize> = calendar.usual(date).filter(named).collect();
    let (from, to, breaks, extra) = match exception.difference() {
        Difference::Closed | Difference::Missing(_) => {
            return if today.is_empty() {
                Err(refused(At::Key("date"), no_shift_on(exception, calendar)))
            } else {
                Ok(today.into_iter().map(|place| (place, None)).collect())
            };
        }
        Difference::Hours {
            from,
            to,
            breaks,
            extra,
        } => (*from, *to, breaks.as_deref(), *extra),
    };
    let place = match (today.as_slice(), extra) {
        ([place], false) => *place,
        ([], true) => (0..)
            .zip(calendar.names())
            .find(|(place, _)| named(place))
            .map_or(0, |(place, _)| place),
        ([], false) => return Err(refused(At::Key("date"), no_shift_on(exception, calendar))),
        ([_, ..], true) => {
            let kind = LoadErrorKind::NotAllowed {
                found: format!("`extra` on {}", day(date)),
                allowed: format!(
                    "`extra` on a day without the shift `{}`: on this one it takes place as \
                     usual; for other hours, `from`, `to` or `breaks` without `extra`",
                    exception.shift().unwrap_or_default()
                ),
                example: example_with(exception, "breaks: []"),
            };
            return Err(refused(At::Entry, kind));
        }
        ([_, _, ..], false) => {
            let shift = exception.shift().unwrap_or_default();
            let kind = LoadErrorKind::NotAllowed {
                found: format!(
                    "the shift `{shift}`, which starts {} times on {}",
                    today.len(),
                    day(date)
                ),
                allowed: "a shift that starts once on that date, so that it is clear which one \
                          has other hours: give the entries of the pattern names of their own"
                    .to_owned(),
                example: example_with(exception, "closed: true"),
            };
            return Err(refused(At::Key("shift"), kind));
        }
    };
    let Some((_, hours, usual_breaks)) = calendar.entry(place) else {
        return Ok(Vec::new());
    };
    let shift = other_hours(hours, usual_breaks, (from, to, breaks))?;
    Ok(vec![(place, Some(shift))])
}

/// A shift with the usual `hours` and breaks, where an exception writes others.
fn other_hours(
    (usual_from, usual_to): (TimeOfDay, TimeOfDay),
    usual_breaks: &[Break],
    (from, to, breaks): (Option<TimeOfDay>, Option<TimeOfDay>, Option<&[Break]>),
) -> Result<DayShift, Refusal> {
    let usual = DayShift::usual((usual_from, usual_to), usual_breaks);
    // In a shift over midnight, a time before its usual end is on the day after.
    let begin = from.map_or(usual.from, |from| {
        let minute = u32::from(from.minutes());
        if minute + MINUTES_PER_DAY < usual.to {
            minute + MINUTES_PER_DAY
        } else {
            minute
        }
    });
    let first = from.unwrap_or(usual_from);
    let last = to.unwrap_or(usual_to);
    if first == last || (to.is_none() && begin >= usual.to) {
        let kind = LoadErrorKind::NotAllowed {
            found: format!("a shift from {first} to {last}"),
            allowed: format!(
                "a shift that ends after it begins; usually it goes from {usual_from} to \
                 {usual_to}"
            ),
            example: if to.is_none() {
                quoted(usual_from)
            } else {
                quoted(usual_to)
            },
        };
        return Err(refused(
            At::Key(if to.is_some() { "to" } else { "from" }),
            kind,
        ));
    }
    let end = to.map_or(usual.to, |to| begin + forward(first, to));
    let breaks = match breaks {
        Some(breaks) => {
            if let Some((place, kind)) = broken_break((first, last), breaks) {
                return Err(refused(At::Break(place), kind));
            }
            let mut spans: Vec<(u32, u32)> = break_spans(first, breaks)
                .map(|(a, b)| (begin + a, begin + b))
                .collect();
            spans.sort_unstable();
            spans
        }
        None => usual
            .breaks
            .iter()
            .map(|&(a, b)| (a.max(begin), b.min(end)))
            .filter(|(a, b)| a < b)
            .collect(),
    };
    Ok(DayShift {
        from: begin,
        to: end,
        breaks,
    })
}

fn quoted(time: TimeOfDay) -> String {
    format!("\"{time}\"")
}

/// A date with its day of the week, as the errors name it.
fn day(date: Date) -> String {
    format!("{date}, a {}", date.weekday())
}

/// The entry with its shift and `what` is different.
fn example_with(exception: &Exception, what: &str) -> String {
    format!(
        "{{date: \"{}\", calendar: {}, shift: {}, {what}}}",
        exception.date(),
        exception.of().id(),
        exception.shift().unwrap_or("early")
    )
}

fn unknown_shift(shift: &str, calendar: &ShiftCalendar) -> LoadErrorKind {
    let mut allowed: Vec<String> = Vec::new();
    for name in calendar.names() {
        if !allowed.iter().any(|known| known == name) {
            allowed.push(name.to_owned());
        }
    }
    LoadErrorKind::UnknownValue {
        what: "shift",
        found: shift.to_owned(),
        suggestion: suggest(shift, calendar.names()),
        allowed,
    }
}

/// No shift that `exception` can be about starts on its date: the example is the next date
/// on which one does.
fn no_shift_on(exception: &Exception, calendar: &ShiftCalendar) -> LoadErrorKind {
    let date = exception.date();
    let about = |place: usize| {
        exception
            .shift()
            .is_none_or(|shift| shift == name_of(calendar, place))
    };
    let next = std::iter::successors(Some(date.next()), |date| Some(date.next()))
        .take(366)
        .find(|date| calendar.usual(*date).any(about))
        .unwrap_or_else(|| date.next());
    let what = exception.shift().map_or_else(
        || "no shift".to_owned(),
        |shift| format!("no shift `{shift}`"),
    );
    let holiday = if calendar.is_holiday(date) {
        " and a holiday"
    } else {
        ""
    };
    let extra = match exception.difference() {
        Difference::Hours { .. } => "; with `extra: true` it takes place on another day too",
        Difference::Closed | Difference::Missing(_) => "",
    };
    LoadErrorKind::NotAllowed {
        found: format!("{}{holiday}: {what} starts on it", day(date)),
        allowed: format!("a date on which the shift starts by the pattern{extra}"),
        example: format!("\"{next}\""),
    }
}

/// Checks the exceptions of `document` against its calendars and groups of people.
pub(crate) fn check(document: &Document, findings: &mut Findings) {
    if document.exceptions().is_empty() {
        return;
    }
    let components: BTreeMap<&str, &taktsim_model::Component> =
        document.components().iter().map(|c| (c.id(), c)).collect();
    let calendars: BTreeMap<&str, (&ShiftCalendar, Dated)> = document
        .components()
        .iter()
        .filter_map(|c| Some((c.id(), c.params::<ShiftCalendar>()?)))
        .map(|(id, calendar)| (id, (calendar, Dated::of(document, id, calendar))))
        .collect();
    let first_of = |is: &dyn Fn(&taktsim_model::Component) -> bool, other: &str| {
        let found = document.components().iter().find(|c| is(c));
        found.map_or(other, |c| c.id()).to_owned()
    };
    for exception in document.exceptions() {
        let of = exception.of();
        // An id that no component has is reported as such.
        let Some(entry) = components.get(of.id()) else {
            continue;
        };
        let is_group = matches!(exception.difference(), Difference::Missing(_));
        let fits = if is_group {
            entry.params::<Operator>().is_some()
        } else {
            entry.params::<ShiftCalendar>().is_some()
        };
        if !fits {
            let (allowed, example) = if is_group {
                (
                    "the id of an Operator, a group of people",
                    first_of(&|c| c.params::<Operator>().is_some(), "fitters"),
                )
            } else {
                (
                    "the id of a ShiftCalendar",
                    first_of(&|c| c.params::<ShiftCalendar>().is_some(), "two-shift"),
                )
            };
            let kind = LoadErrorKind::NotAllowed {
                found: format!("`{}`, a {}", of.id(), entry.type_name()),
                allowed: allowed.to_owned(),
                example,
            };
            findings.error(of.place(), of.path(), kind);
            continue;
        }
        let refusal = if let Some(calendar) = entry.params::<ShiftCalendar>() {
            resolve(exception, calendar).err()
        } else if let Some(group) = entry.params::<Operator>() {
            check_missing((document, &calendars), exception, group)
        } else {
            None
        };
        if let Some(Refusal { at, kind }) = refusal {
            let (place, path) = at.of(exception);
            findings.error(&place, &path, *kind);
        }
    }
    for (id, (calendar, dated)) in &calendars {
        check_overlaps(document, (id, calendar), dated, findings);
    }
}

/// `missing` of a group: not more than it has, and in a shift of its calendar on that date.
fn check_missing(
    (document, calendars): (&Document, &BTreeMap<&str, (&ShiftCalendar, Dated)>),
    exception: &Exception,
    group: &Operator,
) -> Option<Refusal> {
    if let Difference::Missing(missing) = exception.difference()
        && *missing > group.people()
    {
        let kind = LoadErrorKind::NotAllowed {
            found: format!("{missing} people missing"),
            allowed: format!(
                "at most as many as `{}` has, which is {}",
                exception.of().id(),
                group.people()
            ),
            example: group.people().to_string(),
        };
        return Some(refused(At::Key("missing"), kind));
    }
    let Some((id, calendar)) = crate::shifts::followed(document, exception.of().id()) else {
        let shift = exception.shift()?;
        let kind = LoadErrorKind::NotAllowed {
            found: format!("the shift `{shift}`"),
            allowed: format!(
                "no `shift`: `{}` follows no calendar, so its people are missing from midnight to \
                 midnight; or a calendar for it in `shifts`",
                exception.of().id()
            ),
            example: format!(
                "{{date: \"{}\", group: {}, missing: 1}}",
                exception.date(),
                exception.of().id()
            ),
        };
        return Some(refused(At::Entry, kind));
    };
    if let Some(shift) = exception.shift()
        && !calendar.names().any(|name| name == shift)
    {
        return Some(refused(At::Key("shift"), unknown_shift(shift, calendar)));
    }
    // With the exceptions of the calendar: people can be missing in an extra shift.
    let shifts = calendars.get(id)?.1.on(exception.date(), calendar);
    let about = |place: &usize| {
        exception
            .shift()
            .is_none_or(|shift| shift == name_of(calendar, *place))
    };
    (!shifts.keys().any(about)).then(|| refused(At::Key("date"), no_shift_on(exception, calendar)))
}

/// A shift with other hours, or an extra one, overlaps no other.
fn check_overlaps(
    document: &Document,
    (id, calendar): (&str, &ShiftCalendar),
    dated: &Dated,
    findings: &mut Findings,
) {
    for exception in document.exceptions().iter().filter(|e| e.of().id() == id) {
        let Ok(changed) = resolve(exception, calendar) else {
            continue;
        };
        for (place, shift) in changed {
            let Some(shift) = shift else { continue };
            let date = exception.date();
            let span = |shift: &DayShift, days: i64| {
                let day = days * i64::from(MINUTES_PER_DAY);
                (day + i64::from(shift.from), day + i64::from(shift.to))
            };
            let (begin, end) = span(&shift, 0);
            // A shift begins at most a day after its date and lasts at most a day.
            let other = (-2..=2).find_map(|days| {
                let on = Date::from_days_since_epoch(date.days_since_epoch() + days);
                let shifts = dated.on(on, calendar);
                shifts.into_iter().find_map(|(other, shift)| {
                    let (from, to) = span(&shift, days);
                    ((days, other) != (0, place) && from < end && begin < to).then_some((
                        on,
                        other,
                        (from, to),
                    ))
                })
            });
            let Some((on, other, (from, to))) = other else {
                continue;
            };
            let time = |minutes: i64| {
                let minute = minutes.rem_euclid(i64::from(MINUTES_PER_DAY));
                let minute = u16::try_from(minute).unwrap_or(0);
                TimeOfDay::from_minutes(minute).unwrap_or(TimeOfDay::MIDNIGHT)
            };
            // Cut where the other one begins or ends.
            let (example_from, example_to) = if begin < from {
                (begin, from)
            } else {
                (to, end.max(to + 60))
            };
            let extra = matches!(
                exception.difference(),
                Difference::Hours { extra: true, .. }
            );
            let example = Json::object([])
                .with("date", &date)
                .with("calendar", &Json::from(id))
                .with("shift", &Json::from(name_of(calendar, place)))
                .with("from", &time(example_from))
                .with("to", &time(example_to))
                .with_optional("extra", extra.then(|| Json::from(true)).as_ref());
            let kind = LoadErrorKind::Overlap {
                found: format!(
                    "`{}` on {date}, from {} to {}",
                    name_of(calendar, place),
                    time(begin),
                    time(end)
                ),
                other: format!(
                    "`{}` on {on}, from {} to {}",
                    name_of(calendar, other),
                    time(from),
                    time(to)
                ),
                example: example.encode().to_string(),
            };
            findings.error(exception.place(), exception.path(), kind);
        }
    }
}

/// The first and the last date of the run of `document`, if it has exceptions and none of them is
/// about a date in the run: they change nothing then, as when the year is mistyped. A model may
/// mean that, as one list serves many runs (ADR-0074 §1), so it loads. A shift of one of the two
/// dates before the run may reach into it, so an exception on those counts as one in the run.
///
/// ```
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\n\
///      experiment: {type: terminating, horizon: 1d, start: \"2026-03-02T06:00:00+01:00\"}\n\
///      components:\n\
///      - {id: source, type: Source, interarrival: 1min}\n\
///      - {id: sink, type: Sink}\n\
///      - {id: day, type: ShiftCalendar, pattern: [{shift: early, days: [mon], from: \"06:00\", to: \"14:00\"}]}\n\
///      flow: [[source, sink]]\n\
///      exceptions: [{date: \"2027-03-01\", calendar: day, closed: true}]\n",
///     Format::Yaml,
/// )?;
/// let (first, last) = taktsim_components::exceptions_outside_the_run(model.document())
///     .ok_or("none is in the run")?;
/// assert_eq!((first.to_string(), last.to_string()), ("2026-03-02".into(), "2026-03-03".into()));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn exceptions_outside_the_run(document: &Document) -> Option<(Date, Date)> {
    let experiment = document.experiment();
    let (start, local) = (experiment.start()?.instant(), experiment.local_time()?);
    let horizon = i64::try_from(experiment.horizon().as_nanos()).unwrap_or(i64::MAX);
    // The run ends before its last instant, so midnight is of the date before.
    let end = start.as_unix_nanos().saturating_add(horizon - 1);
    let (first, _) = local.date_of(start);
    let (last, _) = local.date_of(Timestamp::from_unix_nanos(end));
    let reached = first.previous().previous()..=last;
    let exceptions = document.exceptions();
    let outside = exceptions.iter().all(|e| !reached.contains(&e.date()));
    (outside && !exceptions.is_empty()).then_some((first, last))
}

/// Whether an exception of `document` is about the group or calendar `id`.
pub(crate) fn names(document: &Document, id: &str) -> bool {
    document.exceptions().iter().any(|e| e.of().id() == id)
}

/// How many people of a group are missing from some time on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HowMany {
    /// As the model says for a date, or nobody.
    Stated(u16),
    /// As the draw for the usual shift with this number says, from 0.
    Drawn(usize),
}

/// From when how many people of a group are missing: nanoseconds from time zero, rising, each
/// other than the one before; before the first, nobody is.
pub(crate) type Absences = Vec<(u64, HowMany)>;

/// The shifts of a calendar as they usually are, without its exceptions: each has one draw of
/// who is missing. So an exception never changes who is missing in another shift.
pub(crate) struct Usual {
    numbers: BTreeMap<(Date, u16), usize>,
    starts: Vec<Timestamp>,
}

impl Usual {
    pub(crate) fn of(expansion: &Expansion) -> Self {
        let shifts = || expansion.shifts.iter().chain(&expansion.after);
        Self {
            numbers: shifts().map(|o| (o.date, o.entry)).zip(0..).collect(),
            starts: shifts().map(|o| o.from).collect(),
        }
    }

    /// The draw for the shift `o` of the run: its own, whatever its hours are on that date. An
    /// extra one has none, and who was missing in the shift before it still is; before the
    /// first one, that of the first.
    fn draw(&self, o: &Occurrence) -> usize {
        let own = self.numbers.get(&(o.date, o.entry)).copied();
        own.unwrap_or_else(|| {
            let before = self.starts.partition_point(|from| *from <= o.from);
            before.saturating_sub(1)
        })
    }
}

/// The people of the group `id` who are missing by the exceptions of `document`. With a
/// calendar, whose shifts in the run are `expansion`: from the start of a shift to that of
/// the next one. Without: from midnight to midnight. If others are missing by chance, they are
/// drawn for the `usual` shifts.
pub(crate) fn absences(
    document: &Document,
    id: &str,
    calendar: Option<(&ShiftCalendar, &Expansion)>,
    usual: Option<&Usual>,
) -> Absences {
    let experiment = document.experiment();
    let (Some(start), Some(local)) = (experiment.start(), experiment.local_time()) else {
        return Vec::new();
    };
    let exceptions: Vec<(&Exception, u16)> = document
        .exceptions()
        .iter()
        .filter(|e| e.of().id() == id)
        .filter_map(|e| match e.difference() {
            Difference::Missing(people) => Some((e, *people)),
            Difference::Closed | Difference::Hours { .. } => None,
        })
        .collect();
    if exceptions.is_empty() && usual.is_none() {
        return Vec::new();
    }
    let on = |date: Date, shift: Option<&str>| {
        let first = exceptions.partition_point(|(e, _)| e.date() < date);
        exceptions
            .iter()
            .skip(first)
            .take_while(|(e, _)| e.date() == date)
            .find(|(e, _)| e.shift().is_none() || e.shift() == shift)
            .map(|(_, people)| HowMany::Stated(*people))
    };
    let origin = i128::from(start.instant().as_unix_nanos());
    let at = |t: Timestamp| i128::from(t.as_unix_nanos()) - origin;
    let nobody = HowMany::Stated(0);
    let changes: Vec<(i128, HowMany)> = match calendar {
        Some((calendar, expansion)) => expansion
            .shifts
            .iter()
            // One that starts exactly at the run's end still begins in it.
            .chain(&expansion.after)
            .map(|o| {
                let name = name_of(calendar, usize::from(o.entry));
                let drawn = || usual.map_or(nobody, |usual| HowMany::Drawn(usual.draw(o)));
                (at(o.from), on(o.date, Some(name)).unwrap_or_else(drawn))
            })
            .collect(),
        None => by_day(&exceptions, &local)
            .map(|(date, from)| (at(from), on(date, None).unwrap_or(nobody)))
            .collect(),
    };
    let mut absences: Absences = Vec::new();
    for (from, missing) in changes {
        let from = u64::try_from(from.max(0)).unwrap_or(u64::MAX);
        // What began before the run has begun when it starts.
        if absences.last().is_some_and(|(at, _)| *at == from) {
            absences.pop();
        }
        if absences.last().map_or(nobody, |(_, before)| *before) != missing {
            absences.push((from, missing));
        }
    }
    absences
}

/// Each date of `exceptions` and the one after it, with when they begin.
fn by_day<'e>(
    exceptions: &'e [(&Exception, u16)],
    local: &'e LocalTime,
) -> impl Iterator<Item = (Date, Timestamp)> + 'e {
    let dates: std::collections::BTreeSet<Date> = exceptions
        .iter()
        .flat_map(|(e, _)| [e.date(), e.date().next()])
        .collect();
    dates
        .into_iter()
        .map(|date| (date, local.instant_of(date, TimeOfDay::MIDNIGHT)))
}

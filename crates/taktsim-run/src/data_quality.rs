//! `check-data`: what is wrong with a plant's data, each fault with its place in the
//! file, and how much of them the checks can use (ADR-0075). Reads the model for its
//! periods, one checks file and one CSV; runs nothing and writes nothing.

use std::collections::{BTreeMap, BTreeSet};

use taktsim_adapters::observation::{Dimension, Name, UtcOffset};
use taktsim_components::{Domain, Kpi, Registry};
use taktsim_model::{Document, Model, WarmUp};
use taktsim_units::SimDuration;

use crate::checks::{Check, Checks, DataKind, Periods, selector};
use crate::compare::{
    ObservationSource, Row, Rows, instant_text, no_whole_shift, read_checks, read_csv, secs,
};
use crate::comparison::ChecksFileHash;
use crate::coverage::Compared;
use crate::data_quality_document::{
    CheckQuality, DataFault, DataFile, DataQualityDocument, FaultCount,
};
use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::id::sha256_bytes_hex;
use crate::text::numbers::duration_plain;
use crate::{ModelSource, text::numbers::number_plain};

/// The least score of a check whose every row counts or divides the time: without 2 % of
/// them, a fitted value is 2 % off or more (ADR-0075 §3).
const WANTED_OF_COUNTED: f64 = 0.98;
/// The least score of any other check: its value is a mean, or the rows that are left still
/// say how much there was.
const WANTED_OF_OTHERS: f64 = 0.9;

/// A stretch without a reading, or without a change, stands out when it is more than this
/// many times as long as the next shorter one.
const STANDS_OUT: i128 = 4;
/// How many stretches can stand out at most: more of them are how the signal is.
const MOST_STANDING_OUT: usize = 3;
/// With fewer stretches than this nothing is known of how long one can be.
const LEAST_STRETCHES: usize = 20;
/// This many readings in a row with the same value make a value that does not change.
const UNCHANGED: usize = 10;
/// Rows of events that are there twice count as a repeated part of the file from this many
/// different instants in a row: two parts can be finished in one instant.
const REPEATED_INSTANTS: usize = 3;
/// The most faults of one kind that the document lists.
const MOST_LISTED: usize = 100;

/// What to check: the data, for the checks of a checks file about a model.
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{CheckDataRequest, ModelSource, ObservationSource};
///
/// let request = CheckDataRequest {
///     model: ModelSource::Text("format: \"1.0\"\n", Format::Yaml),
///     observations: ObservationSource::Text("timestamp,entity,signal,value,unit\n"),
///     checks: ModelSource::Text("format: taktsim-checks/1\n", Format::Yaml),
/// };
/// assert!(matches!(request.observations, ObservationSource::Text(_)));
/// ```
#[derive(Debug, Clone, Copy)]
pub struct CheckDataRequest<'a> {
    /// The model, for its periods, its working time and its components.
    pub model: ModelSource<'a>,
    /// The measured data.
    pub observations: ObservationSource<'a>,
    /// The checks file, YAML or JSON.
    pub checks: ModelSource<'a>,
}

/// Checks a plant's data before anything is compared with them or fitted to them
/// (ADR-0075). Nothing is run and nothing is written.
///
/// # Errors
///
/// A [`Failure`], with every error of the first stage that has any: `Invalid` (exit 1) for
/// a model that does not load (`model.*`) or states no `experiment.start`
/// (`check_data.no_start`), a checks file that does not load (`checks.*`), a malformed CSV
/// (`observations.*`), a row in the wrong unit (`compare.unit_mismatch`) or with a code no
/// check names (`compare.unmapped_state`); `Io` (exit 7) for a file that cannot be read.
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{CheckDataRequest, ModelSource, ObservationSource, check_data};
///
/// let registry = taktsim_components::standard()?;
/// let model = "format: \"1.0\"\nmodel: {name: m}\n\
///              experiment: {type: terminating, horizon: 2h, start: \"2026-03-02T06:00:00Z\"}\n\
///              components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
///              flow: [[source, sink]]\n";
/// // The counter falls at 07:00.
/// let csv = "timestamp,entity,signal,value,unit\n\
///            2026-03-02T06:00:00Z,Line,total,500,parts\n\
///            2026-03-02T07:00:00Z,Line,total,20,parts\n\
///            2026-03-02T08:00:00Z,Line,total,75,parts\n";
/// let checks = "format: taktsim-checks/1\n\
///               checks: [{metric: throughput(sink), data: {entity: Line, signal: total, kind: counter}, threshold: {relative: 5%}}]\n";
/// let report = check_data(&registry, &CheckDataRequest {
///     model: ModelSource::Text(model, Format::Yaml),
///     observations: ObservationSource::Text(csv),
///     checks: ModelSource::Text(checks, Format::Yaml),
/// })?;
/// assert_eq!(report.faults[0].kind, "counter_decreased");
/// assert_eq!(report.faults[0].row, Some(3));
/// assert!(!report.passed);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn check_data<D: Domain>(
    registry: &Registry<D>,
    request: &CheckDataRequest<'_>,
) -> Result<DataQualityDocument, Failure> {
    let model = request
        .model
        .load(registry, &[])
        .map_err(|errors| Failure::from_load(&errors))?;
    let document = model.document();
    let Some(start) = document.experiment().start() else {
        return Err(no_start(request.model));
    };
    let checks = read_checks(registry, &model, request.checks)?;
    let (bytes, file, import) = read_csv(request.observations, &checks)?;
    let rows = Rows::of(&import, &checks);
    rows.fit_the_checks(&checks, file.as_deref())?;
    let time = Time::of::<D>(
        document,
        &checks.periods,
        i128::from(start.instant().as_unix_nanos()),
        start.offset(),
    )?;
    let mut found = Found::of(&rows, &checks, &time);
    found.stations = stations(registry, document, &checks, &rows, &time);
    for c in 0..checks.list.len() {
        found.check(c);
    }
    found.orders();
    Ok(found.document(&model, sha256_bytes_hex(&bytes), D::PACKAGE_VERSION))
}

fn no_start(model: ModelSource<'_>) -> Failure {
    let mut diagnostic = Diagnostic::error(
        "check_data.no_start",
        "the model states no `experiment.start`, so its times cannot be matched with the data's",
    )
    .at("experiment.start")
    .found("nothing")
    .allowed("the date and time at which the run starts, with its offset")
    .example("\"2026-03-02T06:00:00+01:00\"");
    diagnostic.file = match model {
        ModelSource::Path(path) => Some(path.display().to_string()),
        ModelSource::Text(..) => None,
    };
    Failure::one(FailureClass::Invalid, diagnostic)
}

/// A period the checks compare: its number and its window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Period {
    number: u32,
    from: i128,
    to: i128,
}

impl Period {
    fn holds(&self, t: i128) -> bool {
        (self.from..=self.to).contains(&t)
    }
}

/// The time the data have to cover.
struct Time {
    periods: Vec<Period>,
    /// The working time of any calendar in the periods, or all of them without one.
    working: Compared,
    offset: UtcOffset,
    /// Whether the model has a shift calendar.
    calendar: bool,
}

impl Time {
    /// The periods of a checks file over the run of `document`, as `compare` has them
    /// (ADR-0036 §5, ADR-0037 §10), without a stated warm-up.
    fn of<D: Domain>(
        document: &Document,
        periods: &Periods,
        start: i128,
        offset: UtcOffset,
    ) -> Result<Self, Failure> {
        let horizon = i128::from(document.experiment().horizon().as_nanos());
        let warm_up = match document.experiment().warm_up() {
            Some(WarmUp::Fixed(length)) => i128::from(length.as_nanos()),
            // Only a run finds it.
            Some(WarmUp::Mser5) | None => 0,
        };
        let calendars = D::calendars(document);
        // The run is laid over each of its periods, with its shifts.
        let starts: Vec<i128> = match periods {
            Periods::Every { every, count, .. } => (0..*count)
                .map(|number| start + i128::from(number) * i128::from(*every))
                .collect(),
            Periods::Calendar { .. } => vec![start],
        };
        let periods: Vec<Period> = match periods {
            Periods::Every {
                every,
                count,
                except,
            } => (0..*count)
                .filter(|number| !except.contains(number))
                .map(|number| {
                    let from = start + i128::from(number) * i128::from(*every);
                    Period {
                        number,
                        from: from + warm_up,
                        to: from + horizon,
                    }
                })
                .collect(),
            Periods::Calendar {
                calendar,
                shifts,
                except,
            } => {
                let named: Vec<_> = calendars
                    .iter()
                    .filter(|c| &c.calendar == calendar)
                    .flat_map(|c| &c.shifts)
                    .filter(|shift| shifts.contains(&shift.name))
                    .collect();
                let whole: Vec<Period> = named
                    .iter()
                    .filter(|s| s.start >= warm_up && s.end <= horizon)
                    .filter(|s| !except.contains(&s.number))
                    .map(|s| Period {
                        number: s.number,
                        from: start + s.start,
                        to: start + s.end,
                    })
                    .collect();
                if whole.is_empty() {
                    return Err(no_whole_shift(calendar, named.len()));
                }
                whole
            }
        };
        let all = Compared::of(periods.iter().map(|p| (p.from, p.to)));
        let shifts = Compared::of(starts.iter().flat_map(|from| {
            let shifts = calendars.iter().flat_map(|c| &c.shifts);
            shifts.map(move |s| (from + s.start, from + s.end))
        }));
        let working = all.both(&shifts);
        let working = if working.total() > 0 { working } else { all };
        Ok(Self {
            periods,
            working,
            offset,
            calendar: !calendars.is_empty(),
        })
    }

    fn holds(&self, t: i128) -> bool {
        self.periods.iter().any(|period| period.holds(t))
    }

    fn text(&self, t: i128) -> String {
        instant_text(t, self.offset)
    }

    /// `t` to the second, for a sentence; the document has it whole.
    fn said(&self, t: i128) -> String {
        const SECOND: i128 = 1_000_000_000;
        self.text(t.div_euclid(SECOND) * SECOND)
    }

    /// Whether an interval from `lo` to `hi` has time in a period.
    fn meets(&self, (lo, hi): (i128, i128)) -> bool {
        self.periods.iter().any(|p| lo < p.to && hi > p.from)
    }
}

/// What can be wrong, those that are certain first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    MissingValue,
    Implausible,
    AmbiguousLocalTime,
    OverlappingInterval,
    CounterDecreased,
    NoRows,
    Gap,
    NoReadingAtBound,
    NoReportedValue,
    UnknownAtStart,
    LengthsMissing,
    QuietPeriod,
    Silence,
    Unchanged,
    RepeatedRow,
    OrderWithoutRows,
    OrderNotFinished,
    OrderNotInModel,
}

impl Kind {
    /// Its word: that of `compare` where `compare` has one.
    const fn word(self) -> &'static str {
        match self {
            Self::MissingValue => "missing_value",
            Self::Implausible => "implausible",
            Self::AmbiguousLocalTime => "ambiguous_local_time",
            Self::RepeatedRow => "repeated_row",
            Self::OverlappingInterval => "overlapping_interval",
            Self::CounterDecreased => "counter_decreased",
            Self::NoRows => "no_rows",
            Self::Gap => "gap",
            Self::NoReadingAtBound => "no_reading_at_bound",
            Self::NoReportedValue => "no_reported_value",
            Self::UnknownAtStart => "unknown_at_start",
            Self::LengthsMissing => "lengths_missing",
            Self::QuietPeriod => "quiet_period",
            Self::Silence => "silence",
            Self::Unchanged => "unchanged",
            Self::OrderWithoutRows => "order_without_rows",
            Self::OrderNotFinished => "order_not_finished",
            Self::OrderNotInModel => "order_not_in_model",
        }
    }

    /// Whether the data are wrong, or miss what a check needs, for sure; otherwise only the
    /// plant can say.
    const fn certain(self) -> bool {
        match self {
            Self::MissingValue
            | Self::Implausible
            | Self::AmbiguousLocalTime
            | Self::OverlappingInterval
            | Self::CounterDecreased
            | Self::NoRows
            | Self::Gap
            | Self::NoReadingAtBound
            | Self::NoReportedValue
            | Self::UnknownAtStart => true,
            Self::LengthsMissing
            | Self::QuietPeriod
            | Self::Silence
            | Self::Unchanged
            | Self::RepeatedRow
            | Self::OrderWithoutRows
            | Self::OrderNotFinished
            | Self::OrderNotInModel => false,
        }
    }

    /// What to do. `calendar`: whether the model has one.
    const fn fix(self, calendar: bool) -> &'static str {
        match self {
            Self::MissingValue => "write the value, or take the row out",
            Self::Implausible => "correct the value, or take the row out",
            Self::AmbiguousLocalTime => "write the time with its offset, such as 02:30:00+01:00",
            Self::RepeatedRow => "if something was written twice, take one of the two rows out",
            Self::OverlappingInterval => {
                "keep one row for each stretch of time, or correct `interval` or `stamped` in the checks file"
            }
            Self::CounterDecreased => {
                "correct the reading; if the counter was set back there, give the counts per hour as `interval_counts`, or choose periods that start where it is set back"
            }
            Self::NoRows => {
                "add the rows, correct the names in the checks file, or leave a period in which nobody worked out with `periods.except`"
            }
            Self::Gap | Self::NoReadingAtBound | Self::NoReportedValue => {
                "add the row, or leave the period out with `periods.except`"
            }
            Self::UnknownAtStart => {
                "add a row with the value that held when the period started, or leave the period out with `periods.except`"
            }
            Self::LengthsMissing => {
                "write them in: if those were the long stops, the average is too short"
            }
            Self::QuietPeriod => {
                "if nobody worked then, leave the period out with `periods.except`; if the line ran without a stop, add its count of parts and a check of it; if rows are missing, add them"
            }
            Self::Silence if calendar => {
                "find out whether the line stood still then; if rows are missing, add them, or leave the period out with `periods.except`"
            }
            Self::Silence => {
                "if nobody worked then, such as at night, give the model a ShiftCalendar; if rows are missing, add them, or leave the period out with `periods.except`"
            }
            Self::Unchanged => {
                "find out whether the signal was stuck; if it was, leave the period out with `periods.except`"
            }
            Self::OrderNotFinished => {
                "if it was finished in this time, correct its rows; a check of this order has no value otherwise"
            }
            Self::OrderWithoutRows => {
                "if it was finished in this time, add its row, or write its id as the model does; `compare` leaves it out"
            }
            Self::OrderNotInModel => {
                "write its id as the model does, or add the order to the model; `compare` leaves it out"
            }
        }
    }
}

/// Where a fault is: what makes two faults the same one, when two checks read its data.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    kind: Kind,
    /// Of a stretch of time.
    from: Option<i128>,
    to: Option<i128>,
    row: Option<u64>,
    other_row: Option<u64>,
    period: Option<u32>,
    entity: Option<String>,
    signal: Option<String>,
    /// The station that says that the line ran in this time, which costs the time.
    worked_on: Option<String>,
}

impl Place {
    const fn new(kind: Kind) -> Self {
        Self {
            kind,
            from: None,
            to: None,
            row: None,
            other_row: None,
            period: None,
            entity: None,
            signal: None,
            worked_on: None,
        }
    }

    const fn rows(mut self, row: u64, other: Option<u64>) -> Self {
        self.row = Some(row);
        self.other_row = other;
        self
    }

    const fn span(mut self, (from, to): (i128, i128)) -> Self {
        self.from = Some(from);
        self.to = Some(to);
        self
    }

    const fn in_period(mut self, period: u32) -> Self {
        self.period = Some(period);
        self
    }

    fn of(mut self, check: &Check) -> Self {
        self.entity = Some(check.entity.as_str().to_owned());
        self.signal = Some(signals(check));
        self
    }

    fn of_row(mut self, row: &Row) -> Self {
        self.entity = Some(row.entity.as_str().to_owned());
        self.signal = Some(row.signal.as_str().to_owned());
        self
    }
}

/// The signals of a check, as one name.
fn signals(check: &Check) -> String {
    let names: Vec<&str> = check.signals.iter().map(Name::as_str).collect();
    names.join(", ")
}

/// What the faults of one check cost it.
#[derive(Debug, Clone, Default)]
struct Cost {
    rows: BTreeSet<usize>,
    faulty: BTreeSet<usize>,
    lost: Vec<(i128, i128)>,
}

struct Found<'a> {
    rows: &'a Rows,
    checks: &'a Checks,
    time: &'a Time,
    /// The stations whose states a check reads.
    stations: Vec<Station>,
    /// The periods without a row of any check.
    empty: Vec<Period>,
    /// Those of them that can be true: none of the checks needs a row in each period.
    quiet: Vec<Period>,
    faults: BTreeMap<Place, (String, Vec<usize>)>,
    costs: Vec<Cost>,
}

/// What the states of a checked station say.
struct Station {
    name: Name,
    /// The unbroken stretches of time in which it was in another state than its productive
    /// one.
    still: Vec<(i128, i128)>,
    /// When its rows were written.
    written: Vec<i128>,
    /// The components that each of its parts comes to.
    after: BTreeSet<String>,
}

impl Station {
    /// Whether it explains that nothing came in the stretch: one unbroken standstill fills
    /// more than half of it, or the station worked no longer than an `ordinary` time between
    /// two rows, such as between two breakdowns. Many short standstills are how it works.
    fn explains(&self, stretch: &Stretch, ordinary: i128, working: &Compared) -> bool {
        let (mut longest, mut all) = (0, 0);
        for &(from, to) in &self.still {
            let (from, to) = (from.max(stretch.from), to.min(stretch.to));
            if to > from {
                let length = working.between(from, to);
                longest = longest.max(length);
                all += length;
            }
        }
        2 * longest > stretch.length || stretch.length - all <= ordinary
    }

    /// Whether its rows went on in the stretch: no time between two of them fills more than
    /// half of it. Its last state before such a time is old, and its logger may have stopped.
    fn wrote_on(&self, stretch: &Stretch, working: &Compared) -> bool {
        let inside = |t: &&i128| (stretch.from..stretch.to).contains(*t);
        let mut from = stretch.from;
        let ends = self.written.iter().filter(inside).chain([&stretch.to]);
        ends.into_iter().all(|&to| {
            let length = working.between(from, to);
            from = to;
            2 * length <= stretch.length
        })
    }
}

/// The ids of the components that every part from `id` comes to: without them, its parts
/// reach no end of the flow. Behind a fork, a part comes to one Sink or to the other.
fn all_come_to(document: &Document, id: &str) -> BTreeSet<String> {
    let reached = reached_from(document, id, None);
    let ends = |id: &String| {
        let mut edges = document.flow().iter();
        !edges.any(|edge| edge.from().iter().any(|one| one.id() == id))
    };
    let each = |one: &&String| !reached_from(document, id, Some(*one)).iter().any(ends);
    reached.iter().filter(each).cloned().collect()
}

/// The ids of the components that parts reach from `id`, without passing `closed`.
fn reached_from(document: &Document, id: &str, closed: Option<&String>) -> BTreeSet<String> {
    let mut reached = BTreeSet::new();
    let mut next = vec![id.to_owned()];
    while let Some(from) = next.pop() {
        let edges = document.flow().iter();
        let on = edges.filter(|edge| edge.from().iter().any(|one| one.id() == from));
        for to in on.flat_map(taktsim_model::Edge::to) {
            if closed.is_none_or(|closed| closed != to.id()) && reached.insert(to.id().to_owned()) {
                next.push(to.id().to_owned());
            }
        }
    }
    reached
}

/// The stations whose states a check reads, and when each stood still.
fn stations<D: Domain>(
    registry: &Registry<D>,
    document: &Document,
    checks: &Checks,
    rows: &Rows,
    time: &Time,
) -> Vec<Station> {
    let Some(end) = time.periods.last().map(|period| period.to) else {
        return Vec::new();
    };
    let mut stations = Vec::new();
    for (c, check) in checks.list.iter().enumerate() {
        let component = document
            .components()
            .iter()
            .find(|component| check.metric == format!("state_shares({})", component.id()));
        let (Some(component), false) = (component, rows.series[c].is_empty()) else {
            continue;
        };
        let roles = registry.roles().time_roles(component.type_name());
        let productive = roles.productive;
        let works = |value: f64| {
            check
                .codes
                .iter()
                .filter(|code| {
                    is_code(value, code.code) || code.also.iter().any(|a| is_code(value, *a))
                })
                .any(|code| productive.is_some_and(|state| code.states.iter().any(|s| s == state)))
        };
        let series = &rows.series[c];
        let mut still: Vec<(i128, i128)> = Vec::new();
        for (at, &r) in series.iter().enumerate() {
            let until = series.get(at + 1).map_or(end, |&next| rows.all[next].t);
            if works(rows.value(r)) {
                continue;
            }
            match still.last_mut() {
                Some(last) if last.1 == rows.all[r].t => last.1 = until,
                Some(_) | None => still.push((rows.all[r].t, until)),
            }
        }
        stations.push(Station {
            name: check.entity.clone(),
            still,
            written: series.iter().map(|&r| rows.all[r].t).collect(),
            after: all_come_to(document, component.id()),
        });
    }
    stations
}

/// Whether the check reads a list of stops, in which a day without a row is a good day.
fn is_of_stops(check: &Check) -> bool {
    [Kpi::Stops, Kpi::StopLengths].contains(&check.kpi)
}

/// The least score of a check, by what a row that is missing does to its value.
fn wanted_of(check: &Check) -> f64 {
    let counted = match check.kind {
        DataKind::Events => {
            ![Kpi::Transit, Kpi::StopLengths, Kpi::GroupCompletion].contains(&check.kpi)
        }
        DataKind::Held => check.kpi == Kpi::StateShares,
        DataKind::IntervalCounts { .. } | DataKind::Counter | DataKind::Reported { .. } => false,
    };
    if counted {
        WANTED_OF_COUNTED
    } else {
        WANTED_OF_OTHERS
    }
}

/// Whether a value is this state code.
#[allow(clippy::cast_precision_loss, clippy::float_cmp)] // Codes are small whole numbers.
fn is_code(value: f64, code: u64) -> bool {
    value == code as f64
}

/// Which of `lengths` stand out: how many of the longest are far longer than the next
/// one, and how long that one is.
fn standing_out(lengths: &[i128]) -> Option<(usize, i128)> {
    if lengths.len() < LEAST_STRETCHES {
        return None;
    }
    let mut longest = lengths.to_vec();
    longest.sort_unstable_by(|a, b| b.cmp(a));
    (1..=MOST_STANDING_OUT)
        .rev()
        .find(|&k| longest[k - 1] > STANDS_OUT * longest[k])
        .map(|k| (k, longest[k]))
}

/// A stretch of a series between two of its rows, by their place in the series; `None`
/// for the start or the end of the time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stretch {
    from: i128,
    to: i128,
    length: i128,
    before: Option<usize>,
    after: Option<usize>,
}

impl<'a> Found<'a> {
    fn of(rows: &'a Rows, checks: &'a Checks, time: &'a Time) -> Self {
        let empty: Vec<Period> = time
            .periods
            .iter()
            .filter(|period| {
                !checks.list.iter().zip(&rows.series).any(|(check, series)| {
                    // `list_of_orders` says it of an order that was finished before or after.
                    let elsewhere = check.order().is_some() && !check.of_every_order;
                    (elsewhere && !series.is_empty())
                        || series.iter().any(|&r| {
                            let t = rows.all[r].t;
                            match check.kind.span(t) {
                                Some((lo, hi)) => lo < period.to && hi > period.from,
                                // A reading at its start can end the period before.
                                None => period.from < t && t <= period.to,
                            }
                        })
                })
            })
            .copied()
            .collect();
        let quiet = empty.iter().filter(|period| {
            checks.list.iter().zip(&rows.series).all(|(check, series)| {
                if is_of_stops(check) {
                    rows.all.iter().any(|row| row.entity == check.entity)
                } else {
                    let first = series.first().map(|&r| rows.all[r].t);
                    check.kind == DataKind::Held && first.is_some_and(|t| t <= period.from)
                }
            })
        });
        let quiet = quiet.copied().collect();
        Self {
            rows,
            checks,
            time,
            stations: Vec::new(),
            empty,
            quiet,
            faults: BTreeMap::new(),
            costs: vec![Cost::default(); checks.list.len()],
        }
    }

    fn line(&self, r: usize) -> u64 {
        self.rows.all[r].line
    }

    fn fault(&mut self, c: usize, place: Place, message: impl FnOnce() -> String) {
        let (_, checks) = self
            .faults
            .entry(place)
            .or_insert_with(|| (message(), Vec::new()));
        if checks.last() != Some(&c) {
            checks.push(c);
        }
    }

    /// The periods with rows, for the faults that leave one of them without a value.
    fn read_periods(&self) -> Vec<Period> {
        let periods = self.time.periods.iter();
        periods
            .filter(|period| !self.empty.contains(period))
            .copied()
            .collect()
    }

    fn check(&mut self, c: usize) {
        let check = &self.checks.list[c];
        self.faulty_rows(c, check);
        for period in self.empty.clone() {
            let kind = if self.quiet.contains(&period) {
                Kind::QuietPeriod
            } else {
                self.costs[c].lost.push((period.from, period.to));
                Kind::NoRows
            };
            let place = Place::new(kind)
                .span((period.from, period.to))
                .in_period(period.number);
            let (from, to) = (self.time.said(period.from), self.time.said(period.to));
            self.fault(c, place, || {
                format!("no usable row of any check from {from} to {to}")
            });
        }
        // `orders` looks at them, all of a list together.
        if check.order().is_some() || self.without_rows(c, check) {
            return;
        }
        match check.kind {
            DataKind::Events => {
                self.repeated_events(c, self.rows.series[c].clone(), is_of_stops(check));
                self.silences(c, check);
                if [Kpi::Transit, Kpi::StopLengths].contains(&check.kpi) {
                    self.same_every_time(c, check);
                }
            }
            DataKind::Held => {
                self.repeated_readings(c);
                self.unknown_at_start(c, check);
                self.values_that_stay(c, check);
            }
            DataKind::Counter => {
                self.repeated_readings(c);
                self.counter(c, check);
                self.values_that_stay(c, check);
            }
            DataKind::IntervalCounts { .. } => self.intervals(c, check),
            DataKind::Reported { .. } => {
                self.reported(c, check);
                self.same_every_time(c, check);
            }
        }
    }

    /// The rows of a check in the periods, and those that hold no value it can use.
    fn faulty_rows(&mut self, c: usize, check: &Check) {
        let mut without_length = 0;
        for r in 0..self.rows.all.len() {
            let row = &self.rows.all[r];
            let inside = match check.kind.span(row.t) {
                Some(span) => self.time.meets(span),
                None => self.time.holds(row.t),
            };
            if !self.rows.named_by[r].contains(&c) || !inside {
                continue;
            }
            self.costs[c].rows.insert(r);
            if row.serves(check) {
                continue;
            }
            let subject = format!("{} {}", row.entity.as_str(), row.signal.as_str());
            let (kind, message) = match row.value {
                _ if row.ambiguous => (
                    Kind::AmbiguousLocalTime,
                    format!("the local time of {subject} came twice, when the clocks went back"),
                ),
                None => {
                    without_length += usize::from(check.kpi == Kpi::StopLengths);
                    (Kind::MissingValue, format!("{subject} has no value"))
                }
                Some(measured) => (
                    Kind::Implausible,
                    format!(
                        "{subject} is {} {}, which cannot be",
                        measured.value(),
                        measured.unit().as_str().trim_start_matches('1')
                    ),
                ),
            };
            let place = Place::new(kind).rows(row.line, None).of_row(row);
            self.costs[c].faulty.insert(r);
            self.fault(c, place, || message);
        }
        if without_length > 0 {
            let stops = self.costs[c].rows.len();
            let place = Place::new(Kind::LengthsMissing).of(check);
            self.fault(c, place, || {
                format!(
                    "{without_length} of {stops} stops of {} {} have no length",
                    check.entity.as_str(),
                    signals(check)
                )
            });
        }
    }

    /// Whether the check has nothing to read at all. Of stops it can have: none came.
    fn without_rows(&mut self, c: usize, check: &Check) -> bool {
        let series = &self.rows.series[c];
        let Some((first, last)) = self.whole() else {
            return true;
        };
        let before = matches!(check.kind, DataKind::Held);
        if series.iter().any(|&r| {
            let t = self.rows.all[r].t;
            t <= last && (before || t >= first)
        }) {
            return false;
        }
        let known = || self.rows.all.iter().any(|row| row.entity == check.entity);
        if self.empty.len() == self.time.periods.len() || (is_of_stops(check) && known()) {
            return true;
        }
        self.costs[c].lost.push((first, last));
        let place = Place::new(Kind::NoRows).span((first, last)).of(check);
        let (from, to) = (self.time.said(first), self.time.said(last));
        self.fault(c, place, || {
            format!(
                "no usable row of {} {} from {from} to {to}",
                check.entity.as_str(),
                signals(check)
            )
        });
        true
    }

    /// From the start of the first period to the end of the last.
    fn whole(&self) -> Option<(i128, i128)> {
        let periods = &self.time.periods;
        Some((periods.first()?.from, periods.last()?.to))
    }

    /// Readings of one instant that are there twice: one reading, or all of them, such as a
    /// state that ended in the instant in which it began, and the next one.
    fn repeated_readings(&mut self, c: usize) {
        let series = &self.rows.series[c];
        let at_once = |a: &usize, b: &usize| self.rows.all[*a].t == self.rows.all[*b].t;
        let mut twice = Vec::new();
        for readings in series.chunk_by(at_once) {
            if !self.time.holds(self.rows.all[readings[0]].t) {
                continue;
            }
            let (once, again) = readings.split_at(readings.len() / 2);
            let mut pairs = once.iter().zip(again);
            if once.len() == again.len() && pairs.all(|(a, b)| self.same_value(*a, *b)) {
                twice.extend(once.iter().zip(again).map(|(a, b)| (*b, *a)));
            } else {
                let pairs = readings.windows(2).map(|pair| (pair[1], pair[0]));
                twice.extend(pairs.filter(|(b, a)| self.same_value(*a, *b)));
            }
        }
        for (r, first) in twice {
            self.repeated(c, r, first);
        }
    }

    fn same_value(&self, a: usize, b: usize) -> bool {
        self.rows.value(a).to_bits() == self.rows.value(b).to_bits()
    }

    /// Row `r` says again what `first` says.
    fn repeated(&mut self, c: usize, r: usize, first: usize) {
        let (earlier, row) = (self.line(r.min(first)), &self.rows.all[r]);
        let (other, line) = (
            earlier.min(row.line).min(self.line(first)),
            row.line.max(self.line(first)),
        );
        let place = Place::new(Kind::RepeatedRow)
            .rows(line, Some(other))
            .of_row(row);
        let message = format!(
            "{} {} says the same as row {other}",
            row.entity.as_str(),
            row.signal.as_str()
        );
        self.fault(c, place, || message);
    }

    /// Lists of when orders were finished: all orders of a check together (ADR-0075 §2).
    fn orders(&mut self) {
        let checks = self.checks;
        let mut next = 0;
        for list in checks.list.chunk_by(|a, b| a.index == b.index) {
            let first = next;
            next += list.len();
            if list[0].order().is_some() {
                self.list_of_orders(first, list);
            }
        }
    }

    /// The check whose orders are `list`, from place `c` on. An order is finished once, and
    /// there is no telling when the next one is, so no time without a row is a fault.
    fn list_of_orders(&mut self, c: usize, list: &[Check]) {
        let (Some((from, to)), rows) = (self.whole(), self.rows) else {
            return;
        };
        let every = list[0].of_every_order;
        let signal = signals(&list[0]);
        // As `compare` reads it: an order is finished at its last row with parts.
        let finished = |at: usize| {
            let mut series = rows.series[c + at].iter().rev();
            series
                .find(|&&r| rows.value(r) > 0.0)
                .map(|&r| rows.all[r].t)
        };
        let in_time = |at: usize| finished(at).is_some_and(|t| (from..=to).contains(&t));
        let there = |at: usize| !rows.series[c + at].is_empty();
        let none = !(0..list.len()).any(in_time);
        if none && (every || !there(0)) {
            if self.empty.len() < self.time.periods.len() {
                self.costs[c].lost.push((from, to));
                let mut place = Place::new(Kind::NoRows).span((from, to)).of(&list[0]);
                let order = if every {
                    place.entity = None;
                    "no order of the model is".to_owned()
                } else {
                    format!("order {} is not", list[0].entity.as_str())
                };
                let (from, to) = (self.time.said(from), self.time.said(to));
                self.fault(c, place, || {
                    format!("{order} finished, with the signal {signal}, from {from} to {to}")
                });
            }
            return;
        }
        self.repeated_events(c, rows.series[c..c + list.len()].concat(), false);
        for (at, check) in list.iter().enumerate() {
            if in_time(at) || !there(at) {
                continue;
            }
            let id = check.entity.as_str();
            let message = match finished(at) {
                Some(t) if t > to => format!("order {id} was finished after the run ends"),
                Some(_) => format!("order {id} was finished before the run starts"),
                None => format!("order {id} has no row with parts finished"),
            };
            let final_row = rows.series[c + at].last().map(|&r| self.line(r));
            let mut place = Place::new(Kind::OrderNotFinished).of(check);
            place.row = final_row;
            if !every {
                self.costs[c].lost.push((from, to));
            }
            self.fault(c, place, || message);
        }
        if !every {
            return;
        }
        let named: BTreeSet<usize> = rows.named_by.iter().flatten().copied().collect();
        for (at, check) in list.iter().enumerate() {
            if !named.contains(&(c + at)) {
                let id = check.entity.as_str();
                self.fault(c, Place::new(Kind::OrderWithoutRows).of(check), || {
                    format!("no row says when order {id} was finished")
                });
            }
        }
        let mut said = BTreeSet::new();
        for (row, named_by) in rows.all.iter().zip(&rows.named_by) {
            let id = row.entity.as_str();
            if named_by.is_empty()
                && list[0].signals.contains(&row.signal)
                && self.time.holds(row.t)
                && said.insert(id)
            {
                let place = Place::new(Kind::OrderNotInModel).rows(row.line, None);
                self.fault(c, place.of_row(row), || {
                    format!("{id} is no order of the model")
                });
            }
        }
    }

    /// Events that are in the file twice, among `in_file`, the rows of a check. One station
    /// has one stop at a time, so a stop that starts twice is one; but several parts can be
    /// finished in one instant, so of other events only a part of the file that is there
    /// twice is one: rows that follow each other in the file and all stand in it already.
    fn repeated_events(&mut self, c: usize, mut in_file: Vec<usize>, stops: bool) {
        in_file.sort_by_key(|&r| self.line(r));
        let mut first: BTreeMap<(i128, u64, &str, &str), usize> = BTreeMap::new();
        let mut twice: Vec<Vec<(usize, usize)>> = vec![Vec::new()];
        for r in in_file {
            let row = &self.rows.all[r];
            let key = (
                row.t,
                self.rows.value(r).to_bits(),
                row.entity.as_str(),
                row.signal.as_str(),
            );
            if let Some(&earlier) = first.get(&key) {
                twice
                    .last_mut()
                    .into_iter()
                    .for_each(|run| run.push((r, earlier)));
            } else {
                first.insert(key, r);
                twice.push(Vec::new());
            }
        }
        for run in twice {
            let instants: BTreeSet<i128> = run.iter().map(|(r, _)| self.rows.all[*r].t).collect();
            if !stops && instants.len() < REPEATED_INSTANTS {
                continue;
            }
            for (r, earlier) in run {
                if self.time.holds(self.rows.all[r].t) {
                    self.repeated(c, r, earlier);
                }
            }
        }
    }

    /// The period has no value, because of a fault at `place`.
    fn lose(&mut self, c: usize, period: Period, place: Place, message: String) {
        self.costs[c].lost.push((period.from, period.to));
        self.fault(c, place.in_period(period.number), || message);
    }

    fn unknown_at_start(&mut self, c: usize, check: &Check) {
        let first = self.rows.series[c].first().copied();
        for period in self.read_periods() {
            if first.is_some_and(|r| self.rows.all[r].t <= period.from) {
                continue;
            }
            let mut place = Place::new(Kind::UnknownAtStart).of(check);
            if let Some(r) = first {
                place = place.rows(self.line(r), None);
            }
            let message = format!(
                "{} {} is not known at {}, the start of period {}: its first row is later",
                check.entity.as_str(),
                signals(check),
                self.time.said(period.from),
                period.number
            );
            self.lose(c, period, place, message);
        }
    }

    fn counter(&mut self, c: usize, check: &Check) {
        let subject = format!("{} {}", check.entity.as_str(), signals(check));
        for period in self.read_periods() {
            let inside: Vec<usize> = self.rows.series[c]
                .iter()
                .copied()
                .filter(|&r| period.holds(self.rows.all[r].t))
                .collect();
            for (bound, edge) in [(period.from, "start"), (period.to, "end")] {
                if inside.iter().any(|&r| self.rows.all[r].t == bound) {
                    continue;
                }
                let place = Place::new(Kind::NoReadingAtBound)
                    .span((bound, bound))
                    .of(check);
                let message = format!(
                    "{subject} has no reading at {}, the {edge} of period {}",
                    self.time.said(bound),
                    period.number
                );
                self.lose(c, period, place, message);
            }
            // As `compare` reads it: from the last reading at the start of the period.
            let from = inside
                .iter()
                .rposition(|&r| self.rows.all[r].t == period.from)
                .unwrap_or(0);
            let to = inside
                .iter()
                .rposition(|&r| self.rows.all[r].t < period.to)
                .map_or(0, |at| (at + 2).min(inside.len()));
            for pair in inside.get(from..to).unwrap_or_default().windows(2) {
                let (before, after) = (self.rows.value(pair[0]), self.rows.value(pair[1]));
                if after >= before {
                    continue;
                }
                let (row, other) = (self.line(pair[1]), self.line(pair[0]));
                let place = Place::new(Kind::CounterDecreased)
                    .rows(row, Some(other))
                    .of(check);
                let message = format!(
                    "the counter {subject} falls from {before} to {after}, in row {other} and here"
                );
                self.lose(c, period, place, message);
            }
        }
    }

    fn intervals(&mut self, c: usize, check: &Check) {
        let subject = format!("{} {}", check.entity.as_str(), signals(check));
        let spans: Vec<(i128, i128, usize)> = self.rows.series[c]
            .iter()
            .filter_map(|&r| {
                let (lo, hi) = check.kind.span(self.rows.all[r].t)?;
                Some((lo, hi, r))
            })
            .collect();
        for period in self.read_periods() {
            let mut covered = (period.from, None::<usize>);
            let inside = spans
                .iter()
                .filter(|(lo, hi, _)| *lo >= period.from && *hi <= period.to);
            for &(lo, hi, r) in inside {
                match covered.1 {
                    Some(before) if lo < covered.0 => {
                        self.overlap(c, period, (before, r));
                        continue;
                    }
                    Some(_) | None => {}
                }
                if lo > covered.0 {
                    self.gap(c, period, &subject, (covered.0, lo), (Some(r), covered.1));
                }
                covered = (hi, Some(r));
            }
            if covered.0 < period.to {
                let after = (covered.0, period.to);
                self.gap(c, period, &subject, after, (None, covered.1));
            }
        }
    }

    /// Two rows for one stretch of time, or for two that overlap.
    fn overlap(&mut self, c: usize, period: Period, (a, b): (usize, usize)) {
        let (a, b) = if self.line(a) < self.line(b) {
            (a, b)
        } else {
            (b, a)
        };
        let row = &self.rows.all[b];
        let place = Place::new(Kind::OverlappingInterval)
            .rows(row.line, Some(self.line(a)))
            .of_row(row);
        let message = format!(
            "{} {} is about time that row {} is about too",
            row.entity.as_str(),
            row.signal.as_str(),
            self.line(a)
        );
        self.lose(c, period, place, message);
    }

    fn gap(
        &mut self,
        c: usize,
        period: Period,
        subject: &str,
        span: (i128, i128),
        (row, before): (Option<usize>, Option<usize>),
    ) {
        let mut place = Place::new(Kind::Gap).span(span).of(&self.checks.list[c]);
        place.row = row.map(|r| self.line(r));
        place.other_row = before.map(|r| self.line(r));
        let message = format!(
            "no row of {subject} for the time from {} to {}",
            self.time.said(span.0),
            self.time.said(span.1)
        );
        self.lose(c, period, place, message);
    }

    fn reported(&mut self, c: usize, check: &Check) {
        for period in self.read_periods() {
            let spanning: Vec<usize> = self.rows.series[c]
                .iter()
                .copied()
                .filter(|&r| check.kind.span(self.rows.all[r].t) == Some((period.from, period.to)))
                .collect();
            let Some((&first, more)) = spanning.split_first() else {
                let place = Place::new(Kind::NoReportedValue)
                    .span((period.from, period.to))
                    .of(check);
                let message = format!(
                    "no value of {} {} for the time from {} to {}",
                    check.entity.as_str(),
                    signals(check),
                    self.time.said(period.from),
                    self.time.said(period.to)
                );
                self.lose(c, period, place, message);
                continue;
            };
            for &r in more {
                self.overlap(c, period, (first, r));
            }
        }
    }

    /// The stretches of the time to cover between instants of the series: `marks` are
    /// places in it, in time order.
    fn stretches(&self, c: usize, marks: &[usize]) -> Vec<Stretch> {
        let Some((first, last)) = self.whole() else {
            return Vec::new();
        };
        let time = |at: &usize| self.rows.all[self.rows.series[c][*at]].t;
        let starts =
            std::iter::once((first, None)).chain(marks.iter().map(|at| (time(at), Some(*at))));
        let ends = marks
            .iter()
            .map(|at| (time(at), Some(*at)))
            .chain([(last, None)]);
        let working = &self.time.working;
        let empty = Compared::of(self.empty.iter().map(|p| (p.from, p.to))).both(working);
        starts
            .zip(ends)
            .map(|((from, before), (to, after))| Stretch {
                from: from.max(first),
                to: to.min(last),
                length: working.between(from, to) - empty.between(from, to),
                before,
                after,
            })
            .filter(|stretch| stretch.length > 0)
            .collect()
    }

    /// Whether a station that stood still explains a stretch in which nothing came.
    fn explained(&self, stretch: &Stretch, ordinary: i128) -> bool {
        let working = &self.time.working;
        let mut stations = self.stations.iter();
        stations.any(|station| station.explains(stretch, ordinary, working))
    }

    /// The station that worked on in a stretch in which nothing of `check` came, although
    /// all its parts come there. Of one class of parts, or of stops, none need have come, and a
    /// value that holds can hold on.
    fn worked_on(&self, check: &Check, stretch: &Stretch, ordinary: i128) -> Option<Name> {
        let free = check.class.is_some() || is_of_stops(check) || check.kind == DataKind::Held;
        if free || self.explained(stretch, ordinary) {
            return None;
        }
        let subject = check.metric.split_once('(')?.1.strip_suffix(')')?;
        let working = &self.time.working;
        let witness = |s: &&Station| s.after.contains(subject) && s.wrote_on(stretch, working);
        let station = self.stations.iter().find(witness)?;
        Some(station.name.clone())
    }

    /// Takes the long stretches that a station explains out of `stretches`, so that they
    /// don't hide another. The ordinary ones stay, whatever the stations did: they say how
    /// long a stretch usually is. Returns how long an ordinary one is at most.
    fn leave_out_explained<T>(&self, stretches: &mut Vec<T>, of: impl Fn(&T) -> &Stretch) -> i128 {
        let mut lengths: Vec<i128> = stretches.iter().map(|s| of(s).length).collect();
        lengths.sort_unstable();
        let ordinary = STANDS_OUT * lengths.get(lengths.len() / 2).copied().unwrap_or(0);
        stretches.retain(|s| of(s).length <= ordinary || !self.explained(of(s), ordinary));
        ordinary
    }

    /// Long times without an event that no station standing still explains.
    fn silences(&mut self, c: usize, check: &Check) {
        let every: Vec<usize> = (0..self.rows.series[c].len()).collect();
        let mut stretches = self.stretches(c, &every);
        let ordinary = self.leave_out_explained(&mut stretches, |stretch| stretch);
        let lengths: Vec<i128> = stretches.iter().map(|s| s.length).collect();
        let Some((_, usual)) = standing_out(&lengths) else {
            return;
        };
        for stretch in stretches.into_iter().filter(|s| s.length > usual) {
            let worked = self.worked_on(check, &stretch, ordinary);
            self.silence(c, check, &stretch, usual, worked.as_ref());
        }
    }

    /// The silence costs its time only if a station `worked` on: otherwise it can be true.
    fn silence(
        &mut self,
        c: usize,
        check: &Check,
        stretch: &Stretch,
        usual: i128,
        worked: Option<&Name>,
    ) {
        let row_at = |at: Option<usize>| at.map(|at| self.line(self.rows.series[c][at]));
        let mut place = Place::new(Kind::Silence)
            .span((stretch.from, stretch.to))
            .of(check);
        (place.row, place.other_row) = (row_at(stretch.after), row_at(stretch.before));
        place.worked_on = worked.map(|station| station.as_str().to_owned());
        let (from, to) = (self.time.said(stretch.from), self.time.said(stretch.to));
        let message = format!(
            "{} {} has no usable row from {from} to {to}, for {}; the next longest such time is {}{}",
            check.entity.as_str(),
            signals(check),
            length_text(stretch.length),
            length_text(usual),
            self.cost_if(c, (stretch.from, stretch.to), worked)
        );
        self.fault(c, place, || message);
    }

    /// Counts a time as lost if a station `worked` on in it, and says so.
    fn cost_if(&mut self, c: usize, span: (i128, i128), worked: Option<&Name>) -> String {
        worked.map_or_else(String::new, |station| {
            self.costs[c].lost.push(span);
            format!(", and {} worked on", station.as_str())
        })
    }

    /// A held value or a counter that keeps one value far longer than it usually does:
    /// while rows go on, it does not change; without, they are missing.
    fn values_that_stay(&mut self, c: usize, check: &Check) {
        let series = &self.rows.series[c];
        let by_code = check.kpi == Kpi::StateShares;
        let mut changes: Vec<usize> = Vec::new();
        for at in 0..series.len() {
            let same = at > 0 && self.same_value(series[at - 1], series[at]);
            if !same {
                changes.push(at);
            }
        }
        if changes.len() == 1 && series.len() >= UNCHANGED {
            // A station busy all day and an empty buffer are nothing unusual.
            if !by_code && self.rows.value(series[0]) != 0.0 {
                let last = series.len() - 1;
                let span = (self.rows.all[series[0]].t, self.rows.all[series[last]].t);
                self.unchanged(c, check, span, (0, last), None);
            }
            return;
        }
        let mut of: BTreeMap<u64, Vec<(Stretch, usize)>> = BTreeMap::new();
        for stretch in self.stretches(c, &changes) {
            // Before its first row the value is not known.
            let Some(first) = stretch.before else {
                continue;
            };
            let value = self.rows.value(series[first]);
            let ignored = check.ignored.keys().any(|code| is_code(value, *code));
            if !(by_code && ignored) {
                let group = if by_code { value.to_bits() } else { 0 };
                let last = stretch.after.unwrap_or(series.len()) - 1;
                of.entry(group).or_default().push((stretch, last));
            }
        }
        for mut stretches in of.into_values() {
            let ordinary = if by_code {
                0
            } else {
                self.leave_out_explained(&mut stretches, |(stretch, _)| stretch)
            };
            let lengths: Vec<i128> = stretches.iter().map(|(s, _)| s.length).collect();
            let Some((_, usual)) = standing_out(&lengths) else {
                continue;
            };
            for (stretch, last) in stretches.into_iter().filter(|(s, _)| s.length > usual) {
                let first = stretch.before.unwrap_or(0);
                if last - first >= UNCHANGED {
                    let span = (stretch.from, stretch.to);
                    let worked = self.worked_on(check, &stretch, ordinary);
                    let beside = Some((stretch.length, usual, worked.as_ref()));
                    self.unchanged(c, check, span, (first, last), beside);
                } else if check.kind == DataKind::Held {
                    let inside: Vec<usize> = (first..=last).collect();
                    let holes = self.stretches(c, &inside).into_iter();
                    let longest = holes
                        .filter(|hole| hole.before.is_some())
                        .map(|hole| {
                            // The last one ends with the value, not with the time.
                            let to = hole.to.min(stretch.to);
                            Stretch {
                                to,
                                length: self.time.working.between(hole.from, to),
                                after: hole.after.or(stretch.after),
                                ..hole
                            }
                        })
                        .max_by_key(|hole| hole.length);
                    if let Some(hole) = longest {
                        self.silence(c, check, &hole, usual, None);
                    }
                }
            }
        }
    }

    fn unchanged(
        &mut self,
        c: usize,
        check: &Check,
        (from, to): (i128, i128),
        (first, last): (usize, usize),
        beside: Option<(i128, i128, Option<&Name>)>,
    ) {
        let series = &self.rows.series[c];
        let mut place = Place::new(Kind::Unchanged)
            .rows(self.line(series[last]), Some(self.line(series[first])))
            .span((from, to))
            .of(check);
        place.worked_on = beside.and_then(|(_, _, worked)| Some(worked?.as_str().to_owned()));
        let usual = beside.map_or_else(String::new, |(length, usual, worked)| {
            format!(
                ", for {}; the next longest such time is {}{}",
                length_text(length),
                length_text(usual),
                self.cost_if(c, (from, to), worked)
            )
        });
        let message = format!(
            "{} {} is {} in all {} rows from {} to {}{usual}",
            check.entity.as_str(),
            signals(check),
            number_plain(self.rows.value(series[first])),
            last - first + 1,
            self.time.said(from),
            self.time.said(to)
        );
        self.fault(c, place, || message);
    }

    /// Durations and reported values that are measured anew each time, and are the same
    /// to the last digit many times in a row.
    fn same_every_time(&mut self, c: usize, check: &Check) {
        let series = &self.rows.series[c];
        let in_time: Vec<usize> = (0..series.len())
            .filter(|&at| {
                let t = self.rows.all[series[at]].t;
                match check.kind.span(t) {
                    Some(span) => self.time.meets(span),
                    None => self.time.holds(t),
                }
            })
            .collect();
        let same = |a: &usize, b: &usize| self.same_value(series[*a], series[*b]);
        // A batch is finished in one instant, and its parts can have one lead time: it is
        // one reading.
        let mut readings = in_time;
        readings.dedup_by(|a, b| {
            same(a, b) && self.rows.all[series[*a]].t == self.rows.all[series[*b]].t
        });
        let (long, short): (Vec<&[usize]>, Vec<&[usize]>) = readings
            .chunk_by(same)
            .partition(|run| run.len() >= UNCHANGED);
        // Where equal neighbours are usual, such as in a log kept to the minute, ten of them
        // are nothing unusual.
        let equal: usize = short.iter().map(|run| run.len() - 1).sum();
        if 10 * equal > short.iter().map(|run| run.len()).sum() {
            return;
        }
        let natural = |r: usize| {
            let value = self.rows.value(r);
            value == 0.0 || (value - 1.0).abs() < f64::EPSILON && check.takes(Dimension::Ratio)
        };
        let runs: Vec<(usize, usize)> = long
            .into_iter()
            .filter_map(|run| Some((*run.first()?, *run.last()?)))
            .filter(|(first, _)| !natural(series[*first]))
            .collect();
        for (first, last) in runs {
            let t = |at: usize| self.rows.all[self.rows.series[c][at]].t;
            let span = |at: usize| check.kind.span(t(at)).unwrap_or((t(at), t(at)));
            let whole = (span(first).0, span(last).1);
            self.unchanged(c, check, whole, (first, last), None);
        }
    }

    /// What is left of the data of each check.
    fn qualities(&self) -> Vec<CheckQuality> {
        let working = &self.time.working;
        let mut costs = self.costs.iter();
        self.checks
            .list
            .chunk_by(|a, b| a.index == b.index)
            .map(|list| {
                let mut cost = Cost::default();
                for part in costs.by_ref().take(list.len()) {
                    cost.rows.extend(&part.rows);
                    cost.faulty.extend(&part.faulty);
                    cost.lost.extend(&part.lost);
                }
                let check = &list[0];
                let gone = Compared::of(cost.lost);
                // A row in a time that is lost already is not lost again.
                cost.faulty.retain(|&r| {
                    let t = self.rows.all[r].t;
                    !gone.meets(check.kind.span(t).unwrap_or((t, t)))
                });
                let lost = gone.both(working).total();
                let (rows, faulty) = (cost.rows.len() as u64, cost.faulty.len() as u64);
                let (share, wanted) = (
                    share_left(lost, working.total())
                        * share_left(i128::from(faulty), i128::from(rows)),
                    wanted_of(check),
                );
                CheckQuality {
                    index: check.index as u64,
                    metric: selector(check),
                    entity: (!check.of_every_order).then(|| check.entity.as_str().to_owned()),
                    signals: check
                        .signals
                        .iter()
                        .map(|s| s.as_str().to_owned())
                        .collect(),
                    kind: check.kind.word().to_owned(),
                    rows,
                    faulty_rows: faulty,
                    seconds: secs(working.total()),
                    seconds_lost: secs(lost),
                    score: share,
                    wanted,
                }
            })
            .collect()
    }

    fn document(self, model: &Model, sha256: String, version: &str) -> DataQualityDocument {
        let working = &self.time.working;
        let rows_checked: BTreeSet<usize> = self
            .costs
            .iter()
            .flat_map(|cost| cost.rows.iter().copied())
            .collect();
        let checks = self.qualities();
        // A checks file has at least one check.
        let (score, wanted) = worst(&checks, None).map_or((1.0, WANTED_OF_COUNTED), |check| {
            (check.score, check.wanted)
        });
        let mut counts: BTreeMap<Kind, usize> = BTreeMap::new();
        let mut faults = Vec::new();
        for (place, (message, named)) in self.faults {
            let count = counts.entry(place.kind).or_default();
            *count += 1;
            if *count > MOST_LISTED {
                continue;
            }
            let mut names = named.iter().map(|&c| &self.checks.list[c]);
            let of_stops = names.all(|check| check.kpi == Kpi::StopLengths);
            let fix = if place.kind == Kind::MissingValue && of_stops {
                "write how long it took, or leave the row: it still counts as a stop"
            } else {
                place.kind.fix(self.time.calendar)
            };
            faults.push(DataFault {
                kind: place.kind.word().to_owned(),
                certain: place.kind.certain(),
                checks: indexes(named.iter().map(|&c| &self.checks.list[c])),
                entity: place.entity,
                signal: place.signal,
                row: place.row,
                other_row: place.other_row,
                from: place.from.map(|t| self.time.text(t)),
                to: place.to.map(|t| self.time.text(t)),
                seconds: place
                    .from
                    .zip(place.to)
                    .map(|(from, to)| secs(working.between(from, to))),
                worked_on: place.worked_on,
                period: place.period,
                message,
                fix: fix.to_owned(),
            });
        }
        DataQualityDocument {
            passed: score >= wanted,
            score,
            wanted,
            model_hash: model.hash(),
            checks_file: ChecksFileHash {
                sha256: sha256_bytes_hex(&self.checks.bytes),
            },
            observations: DataFile {
                rows: self.rows.all.len() as u64,
                rows_checked: rows_checked.len() as u64,
                sha256,
            },
            checks,
            counts: counts
                .into_iter()
                .map(|(kind, count)| FaultCount {
                    kind: kind.word().to_owned(),
                    count: count as u64,
                })
                .collect(),
            faults,
            taktsim_version: version.to_owned(),
        }
    }
}

/// The check whose data lack the most, or have the least to spare: the first of those with
/// the smallest score above what is wanted, which is `quality` where a fit says it.
pub(crate) fn worst(checks: &[CheckQuality], quality: Option<f64>) -> Option<&CheckQuality> {
    let spare = |check: &CheckQuality| check.score - quality.unwrap_or(check.wanted);
    checks.iter().reduce(|least, check| {
        if spare(check) < spare(least) {
            check
        } else {
            least
        }
    })
}

/// The positions of `checks` in the checks file, each once.
fn indexes<'a>(checks: impl Iterator<Item = &'a Check>) -> Vec<u64> {
    let mut indexes: Vec<u64> = checks.map(|check| check.index as u64).collect();
    indexes.dedup();
    indexes
}

/// What is left of `of` without `lost`, as a share; all of nothing.
#[allow(clippy::cast_precision_loss)] // The rounding is the documented conversion.
fn share_left(lost: i128, of: i128) -> f64 {
    if of == 0 {
        return 1.0;
    }
    (of - lost) as f64 / of as f64
}

/// A length of time in words.
fn length_text(nanos: i128) -> String {
    duration_plain(SimDuration::from_nanos(
        u64::try_from(nanos).unwrap_or(u64::MAX),
    ))
}

//! `stop-costs`: what each stop of a day cost in parts, and how many parts are missing
//! beside them (ADR-0077). Reads the model, a checks file and a CSV; runs the model with the
//! stops of the data and without one of them, and writes nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use taktsim_adapters::csv::Import;
use taktsim_adapters::observation::Observation;
use taktsim_components::{
    CalendarShifts, Domain, Kpi, NO_KIND_NAME, Registry, RunOptions, StationTask, stations,
    stops_drawn,
};
use taktsim_core::NoTrace;
use taktsim_model::{Document, Format, Json, Loader, Model, RecordedStop};
use taktsim_stats::{
    ConfidenceLevel, Probability, StudentT, chi_squared_upper_quantile, mean, variance,
};
use taktsim_units::SimDuration;
use taktsim_units::instant::Timestamp;

use self::days::{AllDays, text, whole_horizon};
use self::hours::{Hours, Span};
use self::queue::{Turn, queue_of, without};
use crate::checks::{Check, Checks, Periods};
use crate::compare::{
    DayRead, Days, ObservationSource, Rows, instant_text, internal, judge_days, read_checks,
    read_csv, read_days, value_in,
};
use crate::comparison::CheckEntry;
use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::experiment::{Budget, shifts_of_runs};
use crate::facts::Places;
use crate::id::sha256_bytes_hex;
use crate::metrics::{KpiSpec, ORDER, Window, kpi_specs};
use crate::result::ResultDocument;
use crate::seeds::{SeedSpec, expand_seeds};
use crate::stop_costs_document::{
    CarriedStop, CostIfWaiting, CountedParts, DayParts, LineDay, OrdinaryDays, ReplayedDay,
    StillDrawn, StopCost, StopCostsDocument, StopsNotTried, StopsTogether, UnusedName, UsualGap,
};
use crate::unstored::{One, from_fold, once};
use crate::{Finished, ModelSource, checked_ending, result_over, run_accuracy};

mod days;
mod hours;
mod queue;

/// How many seeds `stop-costs` runs without `--seed`: 1 to this.
///
/// ```
/// assert_eq!(taktsim_run::STOP_COSTS_SEEDS, 20);
/// ```
pub const STOP_COSTS_SEEDS: u64 = 20;

/// The most stops that `stop-costs` tries without `--max-stops`.
///
/// ```
/// assert_eq!(taktsim_run::DEFAULT_STOPS, 20);
/// ```
pub const DEFAULT_STOPS: usize = 20;

/// The fewest ordinary days that say how far a model is from its line.
const FEWEST_DAYS: usize = 10;

/// How far beyond the horizon a shift in `periods.except` may be, in nanoseconds.
const TWO_YEARS: u64 = 731 * 86_400_000_000_000;

/// The level of every interval.
const LEVEL: ConfidenceLevel = ConfidenceLevel::DEFAULT;

/// What is asked about the stops of a day.
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{ModelSource, ObservationSource, StopCostsRequest};
///
/// let request = StopCostsRequest::new(
///     ModelSource::Text("format: \"1.0\"\n", Format::Yaml),
///     ObservationSource::Text("timestamp,entity,signal,value,unit\n"),
///     ModelSource::Text("format: taktsim-checks/1\n", Format::Yaml),
/// );
/// assert_eq!(request.max_stops, 20);
/// ```
#[derive(Debug, Clone, Copy)]
pub struct StopCostsRequest<'a> {
    /// The model, fitted to the line.
    pub model: ModelSource<'a>,
    /// The data: the count, the stops and what else the checks read.
    pub observations: ObservationSource<'a>,
    /// The checks file, whose `periods` say what a day is.
    pub checks: ModelSource<'a>,
    /// The date of the day, or a time in it; without it, the last day with rows.
    pub day: Option<&'a str>,
    /// The check that counts the parts, such as `throughput(sink)`; needed with several.
    pub metric: Option<&'a str>,
    /// Kinds of stop that the plant does not list, as `station.kind`: the runs draw them.
    pub drawn: &'a [String],
    /// The seeds; 1 to 20 if empty.
    pub seeds: &'a [SeedSpec],
    /// The most stops to try, the longest first.
    pub max_stops: usize,
    /// No run starts after this time.
    pub max_seconds: Option<Duration>,
    /// Stops of the day, by their numbers in an earlier answer, to leave out together.
    pub without: &'a [u32],
}

impl<'a> StopCostsRequest<'a> {
    /// The last day with rows, with the defaults.
    ///
    /// ```
    /// use taktsim_run::{ModelSource, ObservationSource, StopCostsRequest};
    ///
    /// fn of_monday<'a>(model: ModelSource<'a>, csv: &'a str, checks: ModelSource<'a>) -> StopCostsRequest<'a> {
    ///     StopCostsRequest {
    ///         day: Some("2026-03-16"),
    ///         ..StopCostsRequest::new(model, ObservationSource::Text(csv), checks)
    ///     }
    /// }
    /// ```
    #[must_use]
    pub const fn new(
        model: ModelSource<'a>,
        observations: ObservationSource<'a>,
        checks: ModelSource<'a>,
    ) -> Self {
        Self {
            model,
            observations,
            checks,
            day: None,
            metric: None,
            drawn: &[],
            seeds: &[],
            max_stops: DEFAULT_STOPS,
            max_seconds: None,
            without: &[],
        }
    }
}

/// What each stop of a day cost, and what is missing beside them (ADR-0077). The model is
/// run from its start to the end of the day with the stops of the data, and once more without
/// each of them. Nothing is written.
///
/// # Errors
///
/// A [`Failure`]: `Invalid` for a model, checks or data that do not load or do not fit
/// together, and for a day, a check or a kind of stop that is not there (`stop_costs.*`);
/// `RunFailed` if a run fails; `Io` for a file that cannot be read.
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{ModelSource, ObservationSource, StopCostsRequest, stop_costs};
///
/// let registry = taktsim_components::standard()?;
/// let model = "format: \"1.0\"\nmodel: {name: m}\n\
///              experiment: {type: terminating, horizon: 1h, start: \"2026-03-02T06:00:00Z\"}\n\
///              components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
///              flow: [[source, cut, sink]]\n";
/// let csv = "timestamp,entity,signal,value,unit\n\
///            2026-03-02T06:20:00Z,Cut,jam,10,min\n\
///            2026-03-02T06:59:00Z,Line,good,50,parts\n";
/// let checks = "format: taktsim-checks/1\n\
///               checks:\n\
///               - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}\n\
///               - {metric: stops(cut), data: {entity: Cut, signal: jam, kind: events}, threshold: {relative: 50%}}\n";
/// let document = stop_costs(&registry, &StopCostsRequest::new(
///     ModelSource::Text(model, Format::Yaml),
///     ObservationSource::Text(csv),
///     ModelSource::Text(checks, Format::Yaml),
/// ))?;
/// // One day says nothing of how far this model usually is from its line.
/// assert_eq!(document.reason.as_deref(), Some("too_few_days"));
/// assert_eq!((document.stops.len(), document.replayed.parts), (1, Some(50.0)));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn stop_costs<D: Domain>(
    registry: &Registry<D>,
    request: &StopCostsRequest<'_>,
) -> Result<StopCostsDocument, Failure> {
    DayOfStops::play(registry, request).map(|day| day.document)
}

/// A day whose stops were tried, kept to play it again without some of them (ADR-0077 §8).
///
/// ```
/// use taktsim_components::{Flow, Registry};
/// use taktsim_run::{DayOfStops, Failure, StopCostsRequest};
///
/// /// What the day makes more without the first stop and the one that cost the most.
/// fn without_two(registry: &Registry<Flow>, request: &StopCostsRequest<'_>) -> Result<Option<f64>, Failure> {
///     let day = DayOfStops::play(registry, request)?;
///     let worst = day.document().stops.first().map_or(1, |stop| stop.number);
///     Ok(day.without(registry, &[1, worst], None)?.map(|both| both.parts.value))
/// }
/// ```
pub struct DayOfStops {
    line: Line,
    seeds: Vec<Option<u64>>,
    /// What each run made on the day; empty if time ran out before.
    made: Vec<f64>,
    document: StopCostsDocument,
}

impl DayOfStops {
    /// Plays the day and tries its stops, as [`stop_costs`] does.
    ///
    /// # Errors
    ///
    /// Those of [`stop_costs`].
    ///
    /// ```
    /// use taktsim_components::{Flow, Registry};
    /// use taktsim_run::{DayOfStops, Failure, StopCostsRequest};
    ///
    /// fn played(registry: &Registry<Flow>, request: &StopCostsRequest<'_>) -> Result<DayOfStops, Failure> {
    ///     DayOfStops::play(registry, request)
    /// }
    /// ```
    pub fn play<D: Domain>(
        registry: &Registry<D>,
        request: &StopCostsRequest<'_>,
    ) -> Result<Self, Failure> {
        let deadline = request.max_seconds.map(|time| Instant::now() + time);
        let asked = Asked::read(registry, request)?;
        let line = asked.line(registry, request)?;
        let draws = registry.draws_random(line.base.document());
        let seeds = seeds_of(draws, request.seeds)?;
        let (document, made) = line.answer(registry, request, &seeds, deadline)?;
        Ok(Self {
            line,
            seeds,
            made,
            document,
        })
    }

    /// What was found.
    ///
    /// ```
    /// fn answer(day: &taktsim_run::DayOfStops) -> &str { &day.document().answer }
    /// ```
    #[must_use]
    pub const fn document(&self) -> &StopCostsDocument {
        &self.document
    }

    /// When the day begins, counted from the start of the run.
    ///
    /// ```
    /// fn hours_before(day: &taktsim_run::DayOfStops) -> f64 { day.begins().as_secs_f64() / 3600.0 }
    /// ```
    #[must_use]
    pub fn begins(&self) -> SimDuration {
        SimDuration::from_nanos(self.line.window(self.line.day).0)
    }

    /// The seed of its first run; `None` for a model that draws nothing.
    ///
    /// ```
    /// fn is_exact(day: &taktsim_run::DayOfStops) -> bool { day.first_seed().is_none() }
    /// ```
    #[must_use]
    pub fn first_seed(&self) -> Option<u64> {
        self.seeds.first().copied().flatten()
    }

    /// The model that was run, up to the end of the day, without the stops of these numbers.
    ///
    /// # Errors
    ///
    /// `Invalid` for a number that no stop of the day has (`stop_costs.without`).
    ///
    /// ```
    /// use taktsim_components::{Flow, Registry};
    /// use taktsim_run::{DayOfStops, Failure};
    ///
    /// fn undisturbed(registry: &Registry<Flow>, day: &DayOfStops) -> Result<taktsim_model::Model, Failure> {
    ///     let all: Vec<u32> = day.document().stops.iter().map(|stop| stop.number).collect();
    ///     day.model(registry, &all)
    /// }
    /// ```
    pub fn model<D: Domain>(
        &self,
        registry: &Registry<D>,
        without: &[u32],
    ) -> Result<Model, Failure> {
        self.line.check_without(without)?;
        let (stops, end) = (self.line.left_out(without), self.line.end);
        self.line.asked.replay(registry, end, &stops)
    }

    /// What the day makes more without the stops of these numbers, all together; `None` where
    /// the day has no costs, because the model was not shown to fit its line or time ran out, and
    /// where `cancel` was set meanwhile: no run starts after that.
    ///
    /// # Errors
    ///
    /// `Invalid` for a number that no stop of the day has (`stop_costs.without`); `RunFailed`
    /// if a run fails.
    ///
    /// ```
    /// use taktsim_components::{Flow, Registry};
    /// use taktsim_run::{DayOfStops, Failure};
    ///
    /// fn more(registry: &Registry<Flow>, day: &DayOfStops) -> Result<Option<f64>, Failure> {
    ///     Ok(day.without(registry, &[3, 5], None)?.map(|both| both.parts.value))
    /// }
    /// ```
    pub fn without<D: Domain>(
        &self,
        registry: &Registry<D>,
        numbers: &[u32],
        cancel: Option<&AtomicBool>,
    ) -> Result<Option<StopsTogether>, Failure> {
        self.line.check_without(numbers)?;
        let stops: Vec<u32> = BTreeSet::from_iter(numbers.iter().copied())
            .into_iter()
            .collect();
        if stops.is_empty() || self.made.is_empty() || !self.document.has_an_answer() {
            return Ok(None);
        }
        let runs = Runs {
            registry,
            seeds: &self.seeds,
            check: self.line.check(),
            until: Until {
                deadline: None,
                cancel,
            },
        };
        let variant = [self.line.left_out(&stops)];
        let parts = self.line.parts_without(&runs, &variant, &self.made)?;
        Ok(parts
            .into_iter()
            .flatten()
            .next()
            .map(|parts| StopsTogether {
                one_by_one: one_by_one(&self.document.stops, &stops),
                stops,
                parts,
            }))
    }
}

fn invalid(diagnostic: Diagnostic) -> Failure {
    Failure::one(FailureClass::Invalid, diagnostic)
}

/// A stop of the data at a station that a check names.
#[derive(Debug, Clone)]
struct Stop {
    station: String,
    /// `None` for one of no kind.
    kind: Option<String>,
    reason: String,
    /// When it began, as the data say: Unix nanoseconds.
    at: i128,
    /// When it is first played, which is later for one in the station's time off, and how
    /// long it took, in nanoseconds of the run.
    from: u64,
    lasts: u64,
    row: u64,
}

/// The model, the checks and the data, read and checked against each other.
struct Asked {
    model: Model,
    /// The model as JSON, to write the stops into.
    json: Json,
    checks: Checks,
    bytes: Vec<u8>,
    import: Import,
    /// The position of the check that counts.
    count: usize,
    /// Per entity and signal, the station whose stops its rows are, and their kind.
    reasons: BTreeMap<(String, String), (String, Option<String>)>,
    /// The stations whose stops the data list.
    recorded: BTreeSet<String>,
    /// Kinds of them that are drawn all the same.
    drawn: BTreeSet<(String, String)>,
    /// The run through all periods, without stops.
    whole: Model,
    /// When the last row of the data is, in the run.
    last: u64,
}

impl Asked {
    fn read<D: Domain>(
        registry: &Registry<D>,
        request: &StopCostsRequest<'_>,
    ) -> Result<Self, Failure> {
        let model = request
            .model
            .load(registry, &[])
            .map_err(|errors| Failure::from_load(&errors))?;
        let document = model.document();
        if document.experiment().start().is_none() {
            return Err(no_start(request.model));
        }
        if let Some(entry) = document.recorded().first() {
            let line = Diagnostic::error(
                    "stop_costs.recorded",
                    "the model has `recorded` stops, and this command writes that section from the data",
                )
                .at("recorded")
                .found(format!("an entry for `{}`", entry.at().id()))
                .allowed("a model without `recorded`, or an empty one")
                .example("[]");
            return Err(in_file(invalid(line), request.model));
        }
        let json = model.normalized_json();
        // A check of stops needs a station that says what stops it has: here the data do.
        let all: BTreeSet<String> = stations(document)
            .iter()
            .map(|station| station.id().to_owned())
            .collect();
        let horizon = document.experiment().horizon().as_nanos();
        let empty = recorded(document, &all, &BTreeSet::new(), &[]);
        let named = replay_model(registry, &json, horizon, empty.clone())?;
        let checks = read_checks(registry, &named, request.checks).or_else(|failure| {
            // `periods.except` may name a shift after the horizon: the data go on beyond it.
            let longer = horizon.saturating_add(TWO_YEARS);
            let longer = replay_model(registry, &json, longer, empty.clone())?;
            let found = read_checks(registry, &longer, request.checks).ok();
            let found = found.filter(|found| matches!(found.periods, Periods::Calendar { .. }));
            found.ok_or(failure)
        })?;
        let (bytes, file, import) = read_csv(request.observations, &checks)?;
        Rows::of(&import, &checks).check_against(&checks, file.as_deref())?;
        let in_checks = |failure| in_file(failure, request.checks);
        let count = count_of(&checks, request.metric).map_err(in_checks)?;
        let reasons = reasons(&checks).map_err(in_checks)?;
        let recorded: BTreeSet<String> = reasons.values().map(|(at, _)| at.clone()).collect();
        let rows = first_rows(&Rows::of(&import, &checks), &reasons);
        let drawn = drawn(document, &recorded, &rows, request.drawn)?;
        let (last, row) = last_row(document, &import, &checks.periods, request.day)?;
        let whole = whole_horizon(document, &checks.periods, last);
        let whole = replay_model(registry, &json, whole, empty)
            .map_err(|failure| too_far(failure, row, document))?;
        Ok(Self {
            model,
            json,
            checks,
            bytes,
            import,
            count,
            reasons,
            recorded,
            drawn,
            whole,
            last,
        })
    }

    /// The stops of the data that are played in the run before `end`, by when they began; and
    /// the rows of stops there that say no length.
    fn stops(&self, hours: &Hours, start: i128, day: &Within<'_>) -> Recorded {
        let rows = Rows::of(&self.import, &self.checks);
        let (mut stops, mut without_length) = (Vec::new(), Vec::new());
        let mut outside = Vec::new();
        for (r, row) in rows.all.iter().enumerate() {
            let name = (
                row.entity.as_str().to_owned(),
                row.signal.as_str().to_owned(),
            );
            let Some((station, kind)) = self.reasons.get(&name) else {
                continue;
            };
            let began = row.t - start;
            let mut leave_out = |why: Outside| {
                outside.push((why, format!("`{}` of `{station}`", name.1), row.line));
            };
            let Ok(at) = u64::try_from(began) else {
                if day.after.is_none() {
                    leave_out(Outside::BeforeTheRun);
                }
                continue;
            };
            let next = hours.first(station, at);
            let Some(from) = next.filter(|from| *from < day.end) else {
                if let Some(why) = day.never(at, next) {
                    leave_out(why);
                }
                continue;
            };
            let lasts = rows.nanos(r);
            if row.value.is_none() || row.implausible || lasts == 0 {
                without_length.push(row.line);
                continue;
            }
            if day.is_between(from) && hours.end(station, from, lasts) <= day.from {
                leave_out(Outside::OverBefore);
            }
            stops.push(Stop {
                station: station.clone(),
                kind: kind.clone(),
                reason: name.1,
                at: row.t,
                from,
                lasts,
                row: row.line,
            });
        }
        stops.sort_by_key(|stop| (stop.at, stop.row));
        Recorded {
            stops,
            without_length,
            outside,
        }
    }

    /// The day asked for, and the run to its end with the stops of the data.
    fn line<D: Domain>(
        self,
        registry: &Registry<D>,
        request: &StopCostsRequest<'_>,
    ) -> Result<Line, Failure> {
        let length = self.model.document().experiment().horizon().as_nanos();
        let all = AllDays::of::<D>(
            self.whole.document(),
            &self.checks.periods,
            length,
            self.last,
        )?;
        let whole = self.whole.document().experiment().horizon().as_nanos();
        let days = all.read(self.whole.document(), whole).ok_or_else(no_days)?;
        let start = days.start;
        let read = read_days(&self.import, &self.checks, self.count, &days);
        let with_rows = read.iter().filter(|day| day.has_rows);
        let with_rows: BTreeSet<u32> = with_rows.map(|day| day.number).collect();
        let day = all.find(request.day, &with_rows)?;
        let end = all.calendar.shifts.get(day).map(|day| day.end);
        let end = end.and_then(|end| u64::try_from(end).ok());
        let end = end.ok_or_else(no_days)?;
        let hours = Hours::of(self.whole.document());
        let shifts = &all.calendar.shifts;
        let of_day = shifts.get(day).map_or(0, |day| day.start);
        let of_day = u64::try_from(of_day).unwrap_or(0);
        let before = day.checked_sub(1).and_then(|before| shifts.get(before));
        let within = Within {
            after: before.map(|before| before.end),
            from: of_day,
            end,
            last: shifts.last().map_or(0, |last| last.end),
            left_out: &all.left_out,
        };
        let Recorded {
            stops,
            without_length,
            outside,
        } = self.stops(&hours, start, &within);
        let places = |is: &dyn Fn(&Stop) -> bool| -> Vec<usize> {
            let stops = stops.iter().enumerate();
            stops
                .filter(|(_, stop)| is(stop))
                .map(|(at, _)| at)
                .collect()
        };
        let on_the_day = places(&|stop| stop.from >= of_day);
        let carried = places(&|stop| {
            stop.from < of_day && hours.end(&stop.station, stop.from, stop.lasts) > of_day
        });
        let line = Line {
            day,
            end,
            start,
            on_the_day,
            carried,
            without_length,
            outside,
            read,
            all,
            base: self.replay(registry, end, &stops)?,
            stops,
            asked: self,
        };
        line.check_without(request.without)?;
        Ok(line)
    }

    /// The model with `stops`, to `end`.
    fn replay<D: Domain>(
        &self,
        registry: &Registry<D>,
        end: u64,
        stops: &[Stop],
    ) -> Result<Model, Failure> {
        let document = self.model.document();
        let section = recorded(document, &self.recorded, &self.drawn, stops);
        replay_model(registry, &self.json, end, section)
    }
}

/// The warning of stops that are of no day, and so have no cost.
pub(crate) const OUTSIDE_DAY: &str = "stop_costs.outside_day";

/// The last row of the data that the shifts of a calendar go on to, in nanoseconds from the
/// start of the run, 0 before it, and the row.
///
/// Rows over 180 days after the row before them are most often a mistyped date. They
/// are refused, unless the day asked for lies before them, or is one of theirs.
fn last_row<'i>(
    document: &Document,
    import: &'i Import,
    periods: &Periods,
    day: Option<&str>,
) -> Result<(u64, Option<RowTime<'i>>), Failure> {
    let start = document.experiment().start();
    let start = start.map_or(0, |start| start.instant().as_unix_nanos());
    let table = import.table.iter().zip(&import.rows);
    let mut rows: Vec<RowTime<'i>> = table.map(|(row, line)| (row, *line)).collect();
    rows.sort_by_key(|(row, _)| row.timestamp);
    let time = |(row, _): &RowTime<'i>| row.timestamp.as_unix_nanos();
    let is_far = |pair: &[RowTime<'i>]| time(&pair[1]).saturating_sub(time(&pair[0])) > LONGEST_GAP;
    let gap = match periods {
        Periods::Calendar { .. } => rows.windows(2).position(is_far),
        // The file says how many periods there are.
        Periods::Every { .. } => None,
    };
    if let Some(before) = gap {
        let (last, next) = (rows[before], rows[before + 1]);
        match day.and_then(time_of_day) {
            None => return Err(far_row(last, next)),
            // What is asked for lies among the rows before the gap, or soon after them.
            Some(asked) if asked <= time(&last).saturating_add(LONGEST_GAP) => {
                rows.truncate(before + 1);
            }
            Some(_) => {}
        }
    }
    let last = rows.last().copied();
    let after = last.and_then(|last| u64::try_from(time(&last).checked_sub(start)?).ok());
    Ok((after.unwrap_or(0), last))
}

/// A row of the data, and its line.
type RowTime<'i> = (Observation<'i>, u64);

/// The longest time without a row: a year typed wrong by one is beyond it.
const LONGEST_GAP: i64 = 180 * 86_400_000_000_000;

/// What `--day` names, in Unix nanoseconds, to a day or two; `None` if it is no day.
fn time_of_day(asked: &str) -> Option<i64> {
    let time = Timestamp::parse_rfc3339(asked).map(|(time, _)| time);
    let noon = || Timestamp::parse_rfc3339(&format!("{asked}T12:00:00Z")).map(|(time, _)| time);
    time.or_else(|_| noon()).ok().map(Timestamp::as_unix_nanos)
}

fn far_row((last, before): RowTime<'_>, (next, line): RowTime<'_>) -> Failure {
    invalid(
        Diagnostic::error(
            "stop_costs.far_row",
            format!("row {line} of the data is more than 180 days after row {before}, the last one before it in time, so the year of one of them may be mistyped"),
        )
        .at(format!("observations[{line}].timestamp"))
        .found(format!("{}, after {}", next.timestamp, last.timestamp))
        .allowed("rows without a gap of 180 days; or `--day`, which says the day that is meant")
        .example(format!("--day {}", last.timestamp)),
    )
}

/// A calendar that has too many shifts up to the last row: the row is too far from the start,
/// not the horizon, which this command chose.
fn too_far(mut failure: Failure, row: Option<RowTime<'_>>, document: &Document) -> Failure {
    let (Some((row, line)), Some(start)) = (row, document.experiment().start()) else {
        return failure;
    };
    let horizon = document.experiment().horizon();
    for one in &mut failure.diagnostics {
        if one.type_name == "model.too_many_shifts" {
            *one = Diagnostic::error(
                "stop_costs.far_row",
                format!(
                    "up to row {line} of the data the calendar has more shifts than a run can have"
                ),
            )
            .at(format!("observations[{line}].timestamp"))
            .found(format!(
                "{}, and a model whose run is {} long",
                row.timestamp, horizon
            ))
            .allowed("rows nearer to `experiment.start`: check the year of both")
            .example(start.to_string());
        }
    }
    failure
}

/// Without a day there is no `experiment.start`, which was checked: a bug.
fn no_days() -> Failure {
    Failure::one(
        FailureClass::Internal,
        Diagnostic::error("internal.stop_costs", "a model with a start has no days"),
    )
}

fn no_start(model: ModelSource<'_>) -> Failure {
    let diagnostic = Diagnostic::error(
        "stop_costs.no_start",
        "the model states no `experiment.start`, so its times cannot be matched with the data's",
    )
    .at("experiment.start")
    .found("nothing")
    .allowed("the date and time at which the run starts, with its offset")
    .example("\"2026-03-02T06:00:00+01:00\"");
    in_file(invalid(diagnostic), model)
}

/// An error about the file of `source`, which is not one about an argument.
fn in_file(mut failure: Failure, source: ModelSource<'_>) -> Failure {
    let ModelSource::Path(path) = source else {
        return failure;
    };
    for line in &mut failure.diagnostics {
        if line.path.as_deref().is_some_and(|at| !at.starts_with("--")) {
            line.file = Some(path.display().to_string());
        }
    }
    failure
}

/// A check's name as `--metric` takes it: the metric and its row.
fn name_of(check: &Check) -> String {
    match &check.class {
        Some((dimension, class)) => format!("{}[{dimension}={class}]", check.metric),
        None => check.metric.clone(),
    }
}

/// The position of the check that counts the parts of the line.
fn count_of(checks: &Checks, metric: Option<&str>) -> Result<usize, Failure> {
    let counts = checks.list.iter().enumerate();
    let counts: Vec<(usize, String)> = counts
        .filter(|(_, check)| check.kpi == Kpi::Deliveries)
        .map(|(at, check)| (at, name_of(check)))
        .collect();
    let names: Vec<&str> = counts.iter().map(|(_, name)| name.as_str()).collect();
    let error = |message: String, at: &str| {
        let line = Diagnostic::error("stop_costs.metric", message).at(at);
        line.example(names.first().map_or_else(
            || "- {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 3%}}".to_owned(),
            |first| format!("--metric \"{first}\""),
        ))
    };
    let found: Vec<usize> = counts
        .iter()
        .filter(|(_, name)| metric.is_none_or(|metric| metric == name))
        .map(|(at, _)| *at)
        .collect();
    match (found.as_slice(), metric) {
        ([one], _) => Ok(*one),
        (_, _) if names.is_empty() => Err(invalid(
            error("no check counts the parts of the line".to_owned(), "checks")
                .found("no check of `throughput`")
                .allowed("a check of the `throughput` of a Sink"),
        )),
        ([], Some(metric)) => Err(invalid(
            error(format!("no check counts `{metric}`"), "--metric")
                .found(metric)
                .allowed(names.join(", ")),
        )),
        (_, _) => Err(invalid(
            error("several checks count parts".to_owned(), "--metric")
                .found(names.join(", "))
                .allowed("the one that a stop costs"),
        )),
    }
}

/// The station of a metric, `weld` of `stops(weld)`.
fn station_of(metric: &str) -> &str {
    let inside = metric.split_once('(').map_or("", |(_, rest)| rest);
    inside.strip_suffix(')').unwrap_or(inside)
}

/// What each reason of the data is: a stop of which station, and of which kind, by the
/// checks of stops. One that only the check of all stops names is of no kind.
#[allow(clippy::type_complexity)] // `Asked::reasons`, which says what it is.
fn reasons(
    checks: &Checks,
) -> Result<BTreeMap<(String, String), (String, Option<String>)>, Failure> {
    let mut found: BTreeMap<(String, String), (String, Option<String>)> = BTreeMap::new();
    for check in &checks.list {
        if ![Kpi::Stops, Kpi::StopLengths].contains(&check.kpi) {
            continue;
        }
        let station = station_of(&check.metric).to_owned();
        let kind = check.class.as_ref().map(|(_, kind)| kind.clone());
        let kind = kind.filter(|kind| kind != NO_KIND_NAME);
        for signal in &check.signals {
            let name = (check.entity.as_str().to_owned(), signal.as_str().to_owned());
            let is = (station.clone(), kind.clone());
            let Some(other) = found.get_mut(&name) else {
                found.insert(name, is);
                continue;
            };
            if other.0 == is.0 && (other.1.is_none() || is.1.is_none() || other.1 == is.1) {
                other.1 = other.1.take().or(is.1);
                continue;
            }
            let words = |(station, kind): &(String, Option<String>)| match kind {
                Some(kind) => format!("`{kind}` of `{station}`"),
                None => format!("a stop of `{station}`"),
            };
            return Err(invalid(
                Diagnostic::error(
                    "stop_costs.reason_twice",
                    format!("the reason `{}` of `{}` is two things", name.1, name.0),
                )
                .at(format!("checks[{}].data.signal", check.index))
                .found(format!("{} and {}", words(other), words(&is)))
                .allowed("each reason for one kind of stop at one station")
                .example("{metric: \"stops(weld)[stop=jam]\", data: {entity: weld, signal: jam, kind: events}, threshold: {relative: 30%}}"),
            ));
        }
    }
    if found.is_empty() {
        return Err(invalid(
            Diagnostic::error("stop_costs.no_stops", "no check names the stops of a station")
                .at("checks")
                .found("no check of `stops` or `stop_length`")
                .allowed("a check of the stops of each station whose stops the data list")
                .example("{metric: stops(weld), data: {entity: weld, signal: [jam, tool-change], kind: events}, threshold: {relative: 30%}}"),
        ));
    }
    Ok(found)
}

/// Per station and kind of stop, the first row that lists one.
fn first_rows(
    rows: &Rows,
    reasons: &BTreeMap<(String, String), (String, Option<String>)>,
) -> BTreeMap<(String, String), u64> {
    let mut first = BTreeMap::new();
    for row in &rows.all {
        let name = (
            row.entity.as_str().to_owned(),
            row.signal.as_str().to_owned(),
        );
        if let Some((station, Some(kind))) = reasons.get(&name) {
            first
                .entry((station.clone(), kind.clone()))
                .or_insert(row.line);
        }
    }
    first
}

/// The kinds of `--drawn`, each at a station whose stops the data list, and without a row.
fn drawn(
    document: &Document,
    recorded: &BTreeSet<String>,
    rows: &BTreeMap<(String, String), u64>,
    asked: &[String],
) -> Result<BTreeSet<(String, String)>, Failure> {
    let kinds: BTreeSet<(String, String)> = stops_drawn(document)
        .into_iter()
        .filter(|(station, _)| recorded.contains(station.id()))
        .flat_map(|(station, kinds)| {
            let named = kinds.into_iter().map(str::to_owned);
            named
                .map(|kind| (station.id().to_owned(), kind))
                .collect::<Vec<_>>()
        })
        .collect();
    let mut found = BTreeSet::new();
    for name in asked {
        let split = name.split_once('.');
        let kind = split.map(|(station, kind)| (station.to_owned(), kind.to_owned()));
        let kind = kind.filter(|kind| kinds.contains(kind));
        let row = kind.as_ref().and_then(|kind| rows.get(kind));
        let (message, seen) = match (kind, row) {
            (Some(kind), None) => {
                found.insert(kind);
                continue;
            }
            (Some(_), Some(row)) => (
                format!("the data list stops of `{name}`, so the runs cannot draw them too"),
                format!("{name}, and row {row} of the data"),
            ),
            (None, _) => (
                format!("`{name}` is no kind of stop at a station whose stops the data list"),
                name.clone(),
            ),
        };
        let free = kinds.iter().filter(|kind| !rows.contains_key(kind));
        let free: Vec<String> = free.map(|(at, kind)| format!("{at}.{kind}")).collect();
        let line = Diagnostic::error("stop_costs.drawn", message)
            .at("--drawn")
            .found(seen);
        return Err(invalid(match free.first() {
            Some(first) => line
                .allowed(format!(
                    "a kind without a row in the data: {}",
                    free.join(", ")
                ))
                .example(format!("--drawn {first}")),
            None => line.allowed("no `--drawn`: each kind of stop has a row in the data"),
        }));
    }
    Ok(found)
}

/// The section `recorded` for `stations`, with these stops (ADR-0077 §1).
fn recorded(
    document: &Document,
    stations: &BTreeSet<String>,
    drawn: &BTreeSet<(String, String)>,
    stops: &[Stop],
) -> Json {
    let offset = document
        .experiment()
        .start()
        .map(taktsim_model::Start::offset);
    let times = |station: &str, kind: Option<&str>| {
        let of = stops.iter();
        let of = of.filter(|stop| stop.station == station && stop.kind.as_deref() == kind);
        let times = of.filter_map(|stop| {
            // A longer one is past the end of the run, and the model refuses it.
            let lasts = SimDuration::from_nanos(stop.lasts).min(RecordedStop::LONGEST);
            Some(Json::object([
                ("from", Json::from(instant_text(stop.at, offset?))),
                ("lasts", Json::from(lasts.to_string())),
            ]))
        });
        Json::Array(times.collect())
    };
    let mut entries = Vec::new();
    for (station, kinds) in stops_drawn(document) {
        if !stations.contains(station.id()) {
            continue;
        }
        for kind in kinds {
            let entry =
                Json::object([("at", Json::from(station.id())), ("stop", Json::from(kind))]);
            let is_drawn = drawn.contains(&(station.id().to_owned(), kind.to_owned()));
            entries.push(if is_drawn {
                entry.with("drawn", &true)
            } else {
                entry.with("times", &times(station.id(), Some(kind)))
            });
        }
    }
    for station in stations {
        let of_no_kind = times(station, None);
        entries.push(Json::object([
            ("at", Json::from(station.as_str())),
            ("times", of_no_kind),
        ]));
    }
    Json::Array(entries)
}

/// The model of `json` over `horizon`, without a warm-up or a target, with `recorded`.
fn replay_model<D: Domain>(
    registry: &Registry<D>,
    json: &Json,
    horizon: u64,
    recorded: Json,
) -> Result<Model, Failure> {
    let mut top = json.as_object().cloned().unwrap_or_default();
    if let Some(Json::Object(experiment)) = top.get_mut("experiment") {
        experiment.remove("warm_up");
        experiment.remove("precision");
        experiment.insert("type".to_owned(), Json::from("terminating"));
        let horizon = SimDuration::from_nanos(horizon).to_string();
        experiment.insert("horizon".to_owned(), Json::from(horizon));
    }
    top.insert("recorded".to_owned(), recorded);
    Loader::new(registry.catalog())
        .load_str(&Json::Object(top).to_pretty(), Format::Json)
        .map_err(|errors| Failure::from_load(&errors))
}

/// The day asked for and where it lies among the others, in nanoseconds of the run.
struct Within<'a> {
    /// The end of the day before, if there is one.
    after: Option<i128>,
    from: u64,
    end: u64,
    /// The end of the last day.
    last: i128,
    /// The shifts that `periods` leaves out.
    left_out: &'a [(i128, i128)],
}

impl Within<'_> {
    fn is_after_the_day_before(&self, time: u64) -> bool {
        self.after.is_none_or(|after| i128::from(time) >= after)
    }

    /// Whether somebody left out the shift at `time` on purpose.
    fn is_left_out(&self, time: u64) -> bool {
        let time = i128::from(time);
        let mut shifts = self.left_out.iter();
        shifts.any(|&(from, to)| from <= time && time < to)
    }

    /// Whether `from` is time between the day before and this one, in no shift left out.
    fn is_between(&self, from: u64) -> bool {
        from < self.from && self.is_after_the_day_before(from) && !self.is_left_out(from)
    }

    /// Why a stop that began `at`, which its station first plays at `next`, is of no day, if
    /// it is for this day to say so: the one in which or after which it began.
    fn never(&self, at: u64, next: Option<u64>) -> Option<Outside> {
        let is_later = i128::from(at) >= self.last;
        let is_of_this = self.is_after_the_day_before(at)
            && (at < self.end || is_later && i128::from(self.end) == self.last);
        let is_of_none =
            next.is_none_or(|next| i128::from(next) >= self.last && !self.is_left_out(next));
        (is_of_this && is_of_none).then_some(if is_later {
            Outside::AfterTheDays
        } else {
            Outside::NoMoreWork
        })
    }
}

/// The stops in the data up to the end of a day.
struct Recorded {
    stops: Vec<Stop>,
    without_length: Vec<u64>,
    outside: Vec<LeftOut>,
}

/// A stop of no day that is looked for on this one: why, its name and its row.
type LeftOut = (Outside, String, u64);

/// Why a stop is of no day.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Outside {
    BeforeTheRun,
    /// At a station that works through the time off of the others.
    OverBefore,
    NoMoreWork,
    AfterTheDays,
}

impl Outside {
    const ALL: [Self; 4] = [
        Self::BeforeTheRun,
        Self::OverBefore,
        Self::NoMoreWork,
        Self::AfterTheDays,
    ];

    const fn text(self) -> &'static str {
        match self {
            Self::BeforeTheRun => "logged before `experiment.start`",
            Self::OverBefore => "over before the working time of the day",
            Self::NoMoreWork => "whose station does not work again up to the last day of `periods`",
            Self::AfterTheDays => "after the last day of `periods`",
        }
    }
}

/// The line on the day asked for.
struct Line {
    asked: Asked,
    all: AllDays,
    /// The position of the day among all.
    day: usize,
    /// The end of the day, and the start of the run as Unix time.
    end: u64,
    start: i128,
    /// What the data say of each day.
    read: Vec<DayRead>,
    /// The stops up to the end of the day.
    stops: Vec<Stop>,
    /// The places among them of those of the day: first played on it.
    on_the_day: Vec<usize>,
    /// The places of those that began in the working time before it and go on into it.
    carried: Vec<usize>,
    without_length: Vec<u64>,
    outside: Vec<LeftOut>,
    /// The model with all of them.
    base: Model,
}

/// The runs of the model with the stops as recorded.
struct Base {
    /// With the metrics of each day.
    result: ResultDocument,
    /// Per day, by its position, the parts of each run.
    parts: Vec<Vec<f64>>,
    /// The model's orders.
    orders: Vec<OrderEnd>,
}

/// An order, in nanoseconds of the run.
struct OrderEnd {
    name: String,
    release: i128,
    /// When it was complete in the run that took longest; `None` if one left it open.
    done: Option<u64>,
}

/// From when on a model has no order to work on.
struct Idle<'a> {
    /// When the last one was complete; `None` if none was released yet.
    since: Option<u64>,
    /// The next one and its release, if there is one.
    next: Option<(&'a str, i128)>,
}

impl Base {
    /// Whether all orders released before `at` are complete before it, so that the line has
    /// none at that time; `None` if it has one, or the model has no orders.
    fn idle(&self, at: u64) -> Option<Idle<'_>> {
        let is_later = |order: &&OrderEnd| order.release >= i128::from(at);
        let released = self.orders.iter().filter(|order| !is_later(order));
        let done: Vec<u64> = released.map(|order| order.done).collect::<Option<_>>()?;
        let since = done.into_iter().max();
        let later = self.orders.iter().filter(is_later);
        let next = later.min_by_key(|order| order.release);
        let is_idle = !self.orders.is_empty() && since.is_none_or(|since| since < at);
        is_idle.then(|| Idle {
            since,
            next: next.map(|order| (order.name.as_str(), order.release)),
        })
    }
}

/// What the ordinary days say.
struct Usual {
    gap: UsualGap,
    /// How far one more day strays from it: half of the 95 % interval.
    half: f64,
}

impl Line {
    /// The document, and what each run made on the day.
    fn answer<D: Domain>(
        &self,
        registry: &Registry<D>,
        request: &StopCostsRequest<'_>,
        seeds: &[Option<u64>],
        deadline: Option<Instant>,
    ) -> Result<(StopCostsDocument, Vec<f64>), Failure> {
        let hours = Hours::of(self.base.document());
        let runs = Runs {
            registry,
            seeds,
            check: self.check(),
            until: Until {
                deadline,
                cancel: None,
            },
        };
        let mut document = self.document::<D>(&hours, seeds);
        let Some(base) = self.base(&runs)? else {
            Self::out_of_time(&mut document);
            return Ok((document, Vec::new()));
        };
        let of_day = base.parts.get(self.day).cloned().unwrap_or_default();
        document.replayed.parts = mean(&of_day);
        let ordinary = self.ordinary(&hours);
        document.ordinary_days.days = self.line_days(&base, &hours, &ordinary);
        let reason = self.judge(&base, &ordinary, &mut document)?;
        let (begins, ends) = self.window(self.day);
        let idle = base.idle(ends);
        let nothing = of_day.iter().all(|parts| *parts <= 0.0);
        let reason = match &idle {
            Some(idle) if nothing && idle.since.is_none_or(|done| done <= begins) => {
                Some("no_orders")
            }
            Some(_) | None => reason,
        };
        if let Some(reason) = reason {
            let less = nothing && document.counted.parts != Some(0.0);
            let warning = idle.map(|idle| self.orders_done(&idle, less));
            document.warnings.extend(warning);
            reason.clone_into(document.reason.get_or_insert_default());
            let stops = document.stops.iter().map(|stop| stop.number).collect();
            document.not_tried.push(StopsNotTried {
                reason: "cannot_tell_yet".to_owned(),
                stops,
            });
            return Ok((document, of_day));
        }
        self.missing(&base, &hours, &ordinary, &mut document)?;
        let less = document.answer == "more_than_explained";
        let warning = idle.map(|idle| self.orders_done(&idle, less));
        document.warnings.extend(warning);
        self.costs(&runs, &of_day, &hours, request, &mut document)?;
        Ok((document, of_day))
    }

    fn check(&self) -> &Check {
        &self.asked.checks.list[self.asked.count]
    }

    /// The window of the day at `at` in the run.
    fn window(&self, at: usize) -> Span {
        let bound = |time: i128| u64::try_from(time).unwrap_or(0);
        let day = self.all.calendar.shifts.get(at);
        day.map_or((0, 0), |day| (bound(day.start), bound(day.end)))
    }

    /// The stops at these places of the list.
    fn at_places<'l>(&'l self, places: &'l [usize]) -> impl Iterator<Item = &'l Stop> {
        places.iter().filter_map(|at| self.stops.get(*at))
    }

    fn check_without(&self, numbers: &[u32]) -> Result<(), Failure> {
        let most = self.on_the_day.len();
        let is_there = |number: &&u32| usize::try_from(**number).is_ok_and(|n| n >= 1 && n <= most);
        let Some(wrong) = numbers.iter().find(|number| !is_there(number)) else {
            return Ok(());
        };
        let line = Diagnostic::error(
            "stop_costs.without",
            format!("the day has no stop number {wrong}"),
        )
        .at("--without")
        .found(wrong.to_string());
        Err(invalid(match most {
            0 => line.allowed("no `--without`: the day has no stop"),
            most => line
                .allowed(match most {
                    1 => "1".to_owned(),
                    most => format!(
                        "numbers from 1 to {most}, as an answer without `--without` shows them"
                    ),
                })
                .example("--without 1"),
        }))
    }

    /// A time, in Unix nanoseconds, as the clocks at the line show it then: they may change
    /// during the run.
    fn local(&self, at: i128) -> String {
        let local = self.asked.model.document().experiment().local_time();
        let unix = i64::try_from(at).ok().map(Timestamp::from_unix_nanos);
        let offset = local.as_ref().zip(unix).map(|(l, t)| l.offset_at(t));
        offset.map_or_else(String::new, |offset| instant_text(at, offset))
    }

    /// The document before anything is run.
    fn document<D: Domain>(&self, hours: &Hours, seeds: &[Option<u64>]) -> StopCostsDocument {
        let asked = &self.asked;
        let day = self.all.calendar.shifts.get(self.day);
        let bounds = day.map(|day| (text(day.from), text(day.to)));
        let (from, to) = bounds.unwrap_or_default();
        let number = day.map_or(0, |day| day.number);
        let read = self.read.iter().find(|read| read.number == number);
        let value = read.map_or_else(|| Err(String::new()), |read| read.value.clone());
        let start = asked.model.document().experiment().start();
        let mut stops: Vec<StopCost> = self
            .at_places(&self.on_the_day)
            .zip(1..)
            .map(|(stop, number)| StopCost {
                number,
                row: stop.row,
                station: stop.station.clone(),
                stop: stop.kind.clone(),
                reason: stop.reason.clone(),
                from: self.local(stop.at),
                lasts: SimDuration::from_nanos(stop.lasts).as_secs_f64(),
                cost: None,
                if_waiting: None,
                no_if_waiting: None,
            })
            .collect();
        stops.sort_by(|a, b| b.lasts.total_cmp(&a.lasts));
        let carried = self.at_places(&self.carried).map(|stop| CarriedStop {
            row: stop.row,
            station: stop.station.clone(),
            stop: stop.kind.clone(),
            reason: stop.reason.clone(),
            from: self.local(stop.at),
            lasts: SimDuration::from_nanos(stop.lasts).as_secs_f64(),
        });
        let still_drawn = stops_drawn(self.base.document()).into_iter();
        StopCostsDocument {
            day: day.map_or_else(String::new, |day| day.date.to_string()),
            from,
            to: to.clone(),
            complete: true,
            stop_reason: "all_tried".to_owned(),
            answer: "cannot_tell_yet".to_owned(),
            reason: None,
            counted: CountedParts {
                metric: name_of(self.check()),
                parts: value
                    .as_ref()
                    .ok()
                    .map(|rate| parts(*rate, self.window(self.day))),
                undefined: value.err(),
            },
            replayed: ReplayedDay {
                from: start.map_or_else(String::new, |start| start.to_string()),
                to,
                seeds: seeds.iter().copied().flatten().collect(),
                parts: None,
            },
            planned_hours: in_hours(hours.planned(self.window(self.day))),
            missing: None,
            usual_gap: None,
            ordinary_days: OrdinaryDays {
                days: Vec::new(),
                checks: Vec::new(),
            },
            stops,
            from_before: carried.collect(),
            all_together: None,
            without: None,
            still_drawn: still_drawn
                .map(|(station, kinds)| StillDrawn {
                    station: station.id().to_owned(),
                    stops: kinds.into_iter().map(str::to_owned).collect(),
                })
                .collect(),
            not_tried: Vec::new(),
            unused_names: self.unused_names(),
            assumes: Vec::new(),
            warnings: self
                .without_length()
                .into_iter()
                .chain(self.outside())
                .collect(),
            model_hash: asked.model.hash().to_string(),
            system_hash: asked.model.system_hash().to_string(),
            checks_sha256: sha256_bytes_hex(&asked.checks.bytes),
            observations_sha256: sha256_bytes_hex(&asked.bytes),
            taktsim_version: D::PACKAGE_VERSION.to_owned(),
        }
    }

    /// The names in the rows of the day that no check has.
    fn unused_names(&self) -> Vec<UnusedName> {
        let rows = Rows::of(&self.asked.import, &self.asked.checks);
        let (from, to) = self.window(self.day);
        let bounds = (self.start + i128::from(from), self.start + i128::from(to));
        let mut names: BTreeMap<(String, String), u64> = BTreeMap::new();
        for (row, named) in rows.all.iter().zip(&rows.named_by) {
            if named.is_empty() && row.t >= bounds.0 && row.t < bounds.1 {
                let name = (
                    row.entity.as_str().to_owned(),
                    row.signal.as_str().to_owned(),
                );
                *names.entry(name).or_default() += 1;
            }
        }
        let names = names.into_iter();
        names
            .map(|((entity, signal), rows)| UnusedName {
                entity,
                signal,
                rows,
            })
            .collect()
    }

    /// The stops of no day that one looks for on this one, by the reason.
    fn outside(&self) -> impl Iterator<Item = Diagnostic> {
        Outside::ALL.into_iter().filter_map(|why| {
            let of_it = self.outside.iter().filter(|(is, ..)| *is == why);
            let rows: Vec<u64> = of_it.clone().map(|(.., row)| *row).collect();
            let named: Vec<String> = of_it
                .map(|(_, name, row)| format!("{name} (row {row})"))
                .collect();
            let first = rows.first()?;
            let line = Diagnostic::warning(
                OUTSIDE_DAY,
                format!(
                    "no cost is given for {} {}: {}",
                    crate::text::words::count(rows.len(), "stop", "stops"),
                    why.text(),
                    crate::checks::first_names(&named)
                ),
            );
            Some(
                line.at(format!("observations[{first}].timestamp"))
                    .found(why.text())
                    .allowed("a stop in the working time of its station on the day"),
            )
        })
    }

    fn without_length(&self) -> Option<Diagnostic> {
        let rows: Vec<String> = self.without_length.iter().map(u64::to_string).collect();
        let first = rows.first()?;
        let line = Diagnostic::warning(
            "stop_costs.no_length",
            format!(
                "the runs leave out {} without a usable length: {} {}",
                crate::text::words::count(rows.len(), "stop", "stops"),
                if rows.len() == 1 { "row" } else { "rows" },
                crate::checks::first_names(&rows)
            ),
        );
        Some(
            line.at(format!("observations[{first}].value"))
                .found("no usable length")
                .allowed("how long the stop took"),
        )
    }

    /// From when to the end of the day the model had no order: no more than that where the
    /// orders are planned day by day, and that it `made_less` than the line where it did.
    fn orders_done(&self, idle: &Idle<'_>, made_less: bool) -> Diagnostic {
        let at = |nanos: i128| self.local(self.start + nanos);
        let since = idle.since.map(|since| at(i128::from(since)));
        let from = since.as_ref().map_or_else(
            || "up to the end of the day the model had no order".to_owned(),
            |since| format!("from {since} to the end of the day the model had no order"),
        );
        let less = if made_less {
            ", and what it makes without one is not what the line made"
        } else {
            ""
        };
        let next = idle.next.map_or_else(String::new, |(name, release)| {
            format!("; the next, `{name}`, is released at {}", at(release))
        });
        let warning = Diagnostic::warning("stop_costs.orders_done", format!("{from}{less}{next}"));
        warning
            .at("orders")
            .found(since.map_or_else(
                || "none released".to_owned(),
                |since| format!("the last one complete at {since}"),
            ))
            .allowed("orders that last to the end of the day, if the line had them")
    }

    fn out_of_time(document: &mut StopCostsDocument) {
        document.complete = false;
        "budget_exhausted".clone_into(&mut document.stop_reason);
        document.reason = Some("max_seconds".to_owned());
        let stops = document.stops.iter().map(|stop| stop.number).collect();
        document.not_tried.push(StopsNotTried {
            reason: "max_seconds".to_owned(),
            stops,
        });
    }

    /// The runs with all stops, with the metrics of each day; `None` if time ran out.
    fn base<D: Domain>(&self, runs: &Runs<'_, D>) -> Result<Option<Base>, Failure> {
        let mut calendar = self.all.calendar.clone();
        calendar.shifts.truncate(self.day + 1);
        let days = calendar.shifts.len();
        let places = Places::of(runs.registry, self.base.document())
            .over_days(calendar, self.all.of_periods);
        let found = in_parallel(runs.seeds.len(), &runs.until, |at| {
            runs.whole(&self.base, &places, runs.seeds[at])
        });
        let found: Option<Vec<ResultDocument>> = found
            .into_iter()
            .collect::<Option<Result<_, _>>>()
            .transpose()?;
        let Some(found) = found else {
            return Ok(None);
        };
        let per_run = |run: &ResultDocument, day: usize| {
            let shift = run.shifts.as_ref().and_then(|shifts| shifts.get(day));
            let value = shift.and_then(|shift| value_in(&shift.metrics, runs.check));
            value.map_or(0.0, |rate| parts(rate, self.window(day)))
        };
        let parts = (0..days)
            .map(|day| found.iter().map(|run| per_run(run, day)).collect())
            .collect();
        let orders = self.orders(&found);
        let Some(mut result) = found.first().cloned() else {
            return Ok(None);
        };
        if found.len() > 1 {
            result.provenance.seeds = runs.seeds.iter().copied().flatten().collect();
            result.shifts = Some(shifts_of_runs(runs.registry, self.base.document(), found)?);
        }
        Ok(Some(Base {
            result,
            parts,
            orders,
        }))
    }

    /// The orders of the model, and when `runs` completed them.
    fn orders(&self, runs: &[ResultDocument]) -> Vec<OrderEnd> {
        let document = self.base.document();
        let Some(local) = document.experiment().local_time() else {
            return Vec::new();
        };
        let orders = document.orders().iter().map(|order| {
            let name = order.id().id();
            let done = runs.iter().map(|run| order_done(run, name));
            let release = order.release().as_release(&local).as_unix_nanos();
            OrderEnd {
                name: name.to_owned(),
                release: i128::from(release) - self.start,
                done: done
                    .collect::<Option<Vec<u64>>>()
                    .and_then(|done| done.into_iter().max()),
            }
        });
        orders.collect()
    }

    /// The positions of the ordinary days (ADR-0077 §3): before the day asked for, not left
    /// out, with rows, a count and working time; not the first, which starts empty.
    fn ordinary(&self, hours: &Hours) -> Vec<usize> {
        let first = usize::from(self.asked.model.document().fill().is_empty());
        (first..self.day)
            .filter(|&at| {
                let number = self.all.calendar.shifts.get(at).map(|day| day.number);
                let read = self.read.iter().find(|read| Some(read.number) == number);
                read.is_some_and(|read| {
                    read.has_rows && read.value.is_ok() && !self.all.except.contains(&read.number)
                }) && hours.planned(self.window(at)) > 0
            })
            .collect()
    }

    /// What the data count on the day at `at`.
    fn counted(&self, at: usize) -> Option<f64> {
        let number = self.all.calendar.shifts.get(at)?.number;
        let read = self.read.iter().find(|read| read.number == number)?;
        let rate = read.value.as_ref().ok()?;
        Some(parts(*rate, self.window(at)))
    }

    fn line_days(&self, base: &Base, hours: &Hours, days: &[usize]) -> Vec<LineDay> {
        let days = days.iter().filter_map(|&at| {
            let day = self.all.calendar.shifts.get(at)?;
            let (counted, replayed) = (self.counted(at)?, mean(base.parts.get(at)?)?);
            Some(LineDay {
                number: day.number,
                date: day.date.to_string(),
                from: text(day.from),
                to: text(day.to),
                planned_hours: in_hours(hours.planned(self.window(at))),
                counted,
                replayed,
                gap: replayed - counted,
            })
        });
        days.collect()
    }

    /// Judges the model on the ordinary days (ADR-0077 §3): the word for why nothing can be
    /// said of the day, if nothing can.
    fn judge(
        &self,
        base: &Base,
        ordinary: &[usize],
        document: &mut StopCostsDocument,
    ) -> Result<Option<&'static str>, Failure> {
        if ordinary.len() < FEWEST_DAYS {
            return Ok(Some("too_few_days"));
        }
        let shifts = &self.all.calendar.shifts;
        let number = |at: usize| shifts.get(at).map(|day| day.number);
        let kept: BTreeSet<u32> = ordinary.iter().filter_map(|at| number(*at)).collect();
        let mut calendar = self.all.calendar.clone();
        calendar.shifts.truncate(self.day + 1);
        let except: BTreeSet<u32> = calendar
            .shifts
            .iter()
            .map(|day| day.number)
            .filter(|number| !kept.contains(number))
            .collect();
        let checks = self.asked.judged();
        let days = Days {
            calendar: &calendar,
            holds_its_end: self.all.of_periods,
            start: self.start,
            horizon: i128::from(self.end),
            offset: self.offset(),
        };
        document.ordinary_days.checks = judge_days(
            &self.asked.import,
            &checks,
            (&days, &except),
            (&self.base, &base.result),
        )?;
        let entries = &document.ordinary_days.checks;
        if entries.iter().any(|entry| entry.verdict == "differs") {
            return Ok(Some("differs"));
        }
        let is_shown = |entry: &CheckEntry| entry.verdict == "agrees";
        if !entries.iter().all(is_shown) {
            return Ok(Some("not_shown_within"));
        }
        Ok(self.counted(self.day).is_none().then_some("no_count"))
    }

    fn offset(&self) -> taktsim_units::instant::UtcOffset {
        let start = self.asked.model.document().experiment().start();
        start.map_or(taktsim_units::instant::UtcOffset::UTC, |start| {
            start.offset()
        })
    }

    /// The parts missing beside the stops (ADR-0077 §4).
    fn missing(
        &self,
        base: &Base,
        hours: &Hours,
        ordinary: &[usize],
        document: &mut StopCostsDocument,
    ) -> Result<(), Failure> {
        let usual = self.usual(base, hours, ordinary, document.planned_hours)?;
        let (Some(counted), Some(replayed)) = (document.counted.parts, document.replayed.parts)
        else {
            return Ok(());
        };
        let value = replayed - counted - usual.gap.parts;
        let (lower, upper) = (value - usual.half, value + usual.half);
        let answer = if lower > 0.0 {
            "missing"
        } else if upper < 0.0 {
            "more_than_explained"
        } else {
            "explained"
        };
        answer.clone_into(&mut document.answer);
        document.missing = Some(DayParts {
            value,
            lower: Some(lower),
            upper: Some(upper),
            reason: None,
        });
        if usual
            .gap
            .varies
            .is_some_and(|varies| varies > usual.gap.varies_above)
        {
            document.warnings.push(uneven_days(&usual.gap));
        }
        let windows: Vec<Span> = ordinary.iter().map(|at| self.window(*at)).collect();
        let uneven = hours.uneven(self.window(self.day), &windows);
        if !uneven.is_empty() {
            document.warnings.push(uneven_hours(&uneven));
        }
        document.usual_gap = Some(usual.gap);
        Ok(())
    }

    /// The gap of the ordinary days, for a day of `planned` hours.
    fn usual(
        &self,
        base: &Base,
        hours: &Hours,
        ordinary: &[usize],
        planned: f64,
    ) -> Result<Usual, Failure> {
        let days = self.line_days(base, hours, ordinary);
        let all: f64 = days.iter().map(|day| day.planned_hours).sum();
        let rate = days.iter().map(|day| day.gap).sum::<f64>() / all;
        let strays = |day: &LineDay| day.gap - rate * day.planned_hours;
        let free = u32::try_from(days.len().saturating_sub(1)).unwrap_or(u32::MAX);
        // Each day's stray counts as it would in a day of `planned` hours: by the hours, or
        // by their root, whichever is more.
        let spread: f64 = days
            .iter()
            .map(|day| {
                let longer = planned / day.planned_hours;
                let stray = strays(day) * longer.max(longer.sqrt());
                stray * stray
            })
            .sum::<f64>()
            / f64::from(free);
        let t = StudentT::new(free).map_err(|e| internal(&e))?;
        let of_mean = 1.0 + 1.0 / f64::from(free + 1);
        let per_run: Vec<f64> = ordinary
            .iter()
            .filter_map(|at| variance(base.parts.get(*at)?))
            .collect();
        let runs = base.parts.first().map_or(1, Vec::len);
        let of_runs = 1.0 + 1.0 / f64::from(u32::try_from(runs).unwrap_or(u32::MAX));
        let observed = days
            .iter()
            .map(|day| strays(day) * strays(day))
            .sum::<f64>();
        let observed = observed / f64::from(free);
        let varies = mean(&per_run).filter(|variance| *variance > 0.0);
        let tail = Probability::new(LEVEL.alpha()).map_err(|e| internal(&e))?;
        let above = chi_squared_upper_quantile(free, tail).map_err(|e| internal(&e))?;
        Ok(Usual {
            gap: UsualGap {
                per_planned_hour: rate,
                parts: rate * planned,
                varies: varies.map(|variance| observed / variance / of_runs),
                varies_above: above / f64::from(free),
            },
            half: t.critical_value(LEVEL) * (spread * of_mean).sqrt(),
        })
    }

    /// The runs without one stop each, and without several (ADR-0077 §5, §6).
    fn costs<D: Domain>(
        &self,
        runs: &Runs<'_, D>,
        with_all: &[f64],
        hours: &Hours,
        request: &StopCostsRequest<'_>,
        document: &mut StopCostsDocument,
    ) -> Result<(), Failure> {
        // The document has the longest first.
        let numbers: Vec<u32> = document.stops.iter().map(|stop| stop.number).collect();
        let (tried, rest) = numbers.split_at(request.max_stops.min(numbers.len()));
        let mut without: Vec<u32> = request.without.to_vec();
        without.sort_unstable();
        without.dedup();
        let mut variants = Vec::new();
        if !numbers.is_empty() {
            variants.push(self.left_out(&numbers));
        }
        if !without.is_empty() {
            variants.push(self.left_out(&without));
        }
        let queues = Queues::of::<D>(self, hours);
        let mut waiting = Vec::new();
        for &number in tried {
            variants.push(self.left_out(&[number]));
            let found = queues.without(self.at(number));
            if let Ok(shorter) = &found {
                variants.push(self.shortened(number, shorter));
            }
            waiting.push(found);
        }
        let mut costs = self.parts_without(runs, &variants, with_all)?.into_iter();
        let mut next = || costs.next().flatten();
        let together = |stops: Vec<u32>, parts: Option<DayParts>| {
            Some(StopsTogether {
                stops,
                parts: parts?,
                one_by_one: None,
            })
        };
        if !numbers.is_empty() {
            let mut all = numbers.clone();
            all.sort_unstable();
            document.all_together = together(all, next());
        }
        if !without.is_empty() {
            document.without = together(without, next());
        }
        let mut out_of_time = Vec::new();
        for (&number, found) in tried.iter().zip(waiting) {
            let cost = next();
            let mut if_waiting = None;
            let mut why_not = None;
            match found {
                Ok(shorter) => {
                    let waited = shorter.iter().map(|(stop, _)| self.number(*stop)).collect();
                    if_waiting = next().map(|parts| CostIfWaiting { parts, waited });
                }
                Err(word) => why_not = Some(word.to_owned()),
            }
            if cost.is_none() {
                out_of_time.push(number);
            }
            if let Some(stop) = document.stops.iter_mut().find(|stop| stop.number == number) {
                stop.no_if_waiting = why_not.filter(|_| cost.is_some());
                stop.cost = cost;
                stop.if_waiting = if_waiting;
            }
        }
        let cut = document.all_together.is_none() && !numbers.is_empty()
            || document.without.is_none() && !request.without.is_empty();
        if cut || !out_of_time.is_empty() {
            document.complete = false;
            "budget_exhausted".clone_into(&mut document.stop_reason);
        }
        for (reason, stops) in [("max_stops", rest.to_vec()), ("max_seconds", out_of_time)] {
            if !stops.is_empty() {
                document.not_tried.push(StopsNotTried {
                    reason: reason.to_owned(),
                    stops,
                });
            }
        }
        add_up(document);
        document.stops.sort_by(|a, b| {
            let (a, b) = (larger(a), larger(b));
            b.unwrap_or(f64::MIN).total_cmp(&a.unwrap_or(f64::MIN))
        });
        document.assumes = assumes(document);
        Ok(())
    }

    /// The position in the list of the stop with this number, and back.
    fn at(&self, number: u32) -> usize {
        let place = usize::try_from(number).ok().and_then(|n| n.checked_sub(1));
        let at = place.and_then(|place| self.on_the_day.get(place));
        at.copied().unwrap_or(usize::MAX)
    }

    fn number(&self, at: usize) -> u32 {
        let place = self.on_the_day.iter().position(|one| *one == at);
        place
            .and_then(|place| u32::try_from(place + 1).ok())
            .unwrap_or(u32::MAX)
    }

    /// The list without the stops of these numbers.
    fn left_out(&self, numbers: &[u32]) -> Vec<Stop> {
        let out: BTreeSet<usize> = numbers.iter().map(|number| self.at(*number)).collect();
        let stops = self.stops.iter().enumerate();
        let kept = stops.filter(|(at, _)| !out.contains(at));
        kept.map(|(_, stop)| stop.clone()).collect()
    }

    /// The list without one stop, where those that waited end sooner.
    fn shortened(&self, number: u32, sooner: &[(usize, u64)]) -> Vec<Stop> {
        let out = self.at(number);
        let stops = self.stops.iter().enumerate().filter(|(at, _)| *at != out);
        stops
            .map(|(at, stop)| {
                let by = sooner.iter().find(|(stop, _)| *stop == at);
                let by = by.map_or(0, |(_, by)| *by);
                Stop {
                    lasts: stop.lasts.saturating_sub(by),
                    ..stop.clone()
                }
            })
            .collect()
    }

    /// What the day makes more with each of `variants` in place of the list, paired by seed;
    /// `None` where time ran out.
    fn parts_without<D: Domain>(
        &self,
        runs: &Runs<'_, D>,
        variants: &[Vec<Stop>],
        with_all: &[f64],
    ) -> Result<Vec<Option<DayParts>>, Failure> {
        let models = variants
            .iter()
            .map(|stops| self.asked.replay(runs.registry, self.end, stops))
            .collect::<Result<Vec<Model>, Failure>>()?;
        let day = CalendarShifts {
            shifts: self
                .all
                .calendar
                .shifts
                .get(self.day)
                .cloned()
                .into_iter()
                .collect(),
            ..self.all.calendar.clone()
        };
        let places =
            Places::of(runs.registry, self.base.document()).over_days(day, self.all.of_periods);
        let mut specs = kpi_specs(runs.registry, self.base.document());
        specs.retain(|spec| spec.metric == runs.check.metric);
        let each = runs.seeds.len();
        let window = self.window(self.day);
        let made = in_parallel(models.len() * each, &runs.until, |job| {
            let (model, seed) = (&models[job / each], runs.seeds[job % each]);
            let rate = runs.only_the_count(model, &places, &specs, seed)?;
            Ok(parts(rate, window))
        });
        let level = made.chunks(each).map(|runs_of_one| {
            let made: Option<Result<Vec<f64>, Failure>> = runs_of_one.iter().cloned().collect();
            made.map(|made| {
                let more: Vec<f64> = made?.iter().zip(with_all).map(|(a, b)| a - b).collect();
                for_this_day(&more)
            })
            .transpose()
        });
        level.collect()
    }
}

/// The parts that a rate per second makes over `window`.
fn parts(rate: f64, window: Span) -> f64 {
    let made = rate * SimDuration::from_nanos(window.1 - window.0).as_secs_f64();
    // A count: what is left of the division is rounding.
    let whole = made.round();
    if (made - whole).abs() < 1e-6 {
        whole
    } else {
        made
    }
}

fn in_hours(nanos: u64) -> f64 {
    SimDuration::from_nanos(nanos).as_secs_f64() / 3600.0
}

/// The mean of the differences of one day, with the 95 % interval of this day's own: that of
/// one more run.
fn for_this_day(more: &[f64]) -> Result<DayParts, Failure> {
    let value = mean(more).unwrap_or(0.0);
    let plain = |reason: &str| DayParts {
        value,
        lower: None,
        upper: None,
        reason: Some(reason.to_owned()),
    };
    let Some(variance) = variance(more) else {
        return Ok(plain("no_random_draws"));
    };
    if variance == 0.0 {
        return Ok(plain("no_variation_observed"));
    }
    let runs = u32::try_from(more.len()).unwrap_or(u32::MAX);
    let t = StudentT::new(runs - 1).map_err(|e| internal(&e))?;
    let half = t.critical_value(LEVEL) * (variance * (1.0 + 1.0 / f64::from(runs))).sqrt();
    Ok(DayParts {
        value,
        lower: Some(value - half),
        upper: Some(value + half),
        reason: None,
    })
}

/// The larger of the two costs of a stop: what the list goes by.
fn larger(stop: &StopCost) -> Option<f64> {
    let cost = stop.cost.as_ref()?.value;
    let waiting = stop.if_waiting.as_ref().map(|waiting| waiting.parts.value);
    Some(waiting.map_or(cost, |waiting| waiting.max(cost)))
}

/// The sum of the costs of the stops with these `numbers`, each by itself; `None` if one of
/// them was not tried.
fn one_by_one(stops: &[StopCost], numbers: &[u32]) -> Option<f64> {
    let costs = numbers.iter().map(|number| {
        let stop = stops.iter().find(|stop| stop.number == *number)?;
        stop.cost.as_ref().map(|cost| cost.value)
    });
    costs.sum()
}

/// The sums of the single costs, beside what the stops cost together.
fn add_up(document: &mut StopCostsDocument) {
    let sum = |together: &StopsTogether| one_by_one(&document.stops, &together.stops);
    let all = document.all_together.as_ref().and_then(sum);
    let some = document.without.as_ref().and_then(sum);
    if let Some(together) = &mut document.all_together {
        together.one_by_one = all;
    }
    if let Some(together) = &mut document.without {
        together.one_by_one = some;
    }
}

/// What the costs rest on, in words (ADR-0077 §5).
fn assumes(document: &StopCostsDocument) -> Vec<String> {
    let mut assumes = Vec::new();
    if document.stops.iter().any(|stop| stop.cost.is_some()) {
        assumes.push("the costs are too high: without a stop the line would have run longer and would have had more of the other stops, which stay at their times here".to_owned());
        assumes.push("the model is right for this day too, and no other stop waited for the same people, but where the cost if it did is beside it".to_owned());
    }
    if !document.still_drawn.is_empty() {
        assumes.push(
            "the stops that are still drawn came as often on this day as the model has them"
                .to_owned(),
        );
    }
    assumes
}

/// When `run` completed the order `name`, in nanoseconds; `None` if it did not.
fn order_done(run: &ResultDocument, name: &str) -> Option<u64> {
    let mut metrics = run.metrics.iter();
    let metric = metrics.find(|metric| metric.name == "order_completion()")?;
    let is_it = |labels: &BTreeMap<String, String>| labels.get(ORDER).is_some_and(|o| o == name);
    let mut values = metric.values.iter();
    let value = values.find(|value| value.labels.as_ref().is_some_and(is_it))?;
    let seconds = value.value.as_f64()?;
    Some(SimDuration::from_secs_f64(seconds).ok()?.as_nanos())
}

fn uneven_days(gap: &UsualGap) -> Diagnostic {
    Diagnostic::warning(
        "stop_costs.uneven_days",
        "how far the model is from the line changes more from day to day than its own runs do, so something that happens on some days is not in it",
    )
    .at("ordinary_days")
    .found(format!("{:.1} times as much", gap.varies.unwrap_or_default()))
    .allowed(format!(
        "up to {:.1} times. Most often stops are missing in the data: look for days with a large gap, and for reasons that no check names",
        gap.varies_above
    ))
}

/// The usual gap goes by the hours of the line: of no use for a station with others.
fn uneven_hours(stations: &[(&str, f64, f64)]) -> Diagnostic {
    let percent = |share: f64| format!("{:.0} %", share * 100.0);
    let named: Vec<String> = stations
        .iter()
        .map(|(id, here, before)| {
            format!("`{id}` {} instead of {}", percent(*here), percent(*before))
        })
        .collect();
    Diagnostic::warning(
        "stop_costs.uneven_hours",
        "a station worked another share of the planned hours than on the ordinary days, so the usual gap may be too large or too small for this day",
    )
    .at("planned_hours")
    .found(named.join(", "))
    .allowed("the same share as usual. If the line's slowest station is not among them, nothing changes")
}

/// The stops of a group of people, if it does nothing else.
struct Group<'l> {
    people: usize,
    turns: Vec<Turn>,
    /// The same, each to the latest end that it can have, with the planned stops of calendars.
    latest: Vec<Turn>,
    /// The word for why its queue says nothing.
    why_not: Option<&'static str>,
    id: &'l str,
}

/// Who does which stops.
struct Queues<'l> {
    line: &'l Line,
    hours: &'l Hours,
    /// Per station and kind of stop, the group that does it, or why none can be named.
    who: BTreeMap<(&'l str, Option<&'l str>), Result<&'l str, &'static str>>,
    groups: BTreeMap<&'l str, Group<'l>>,
}

impl<'l> Queues<'l> {
    fn of<D: Domain>(line: &'l Line, hours: &'l Hours) -> Self {
        let document = line.base.document();
        let id_of = |id: &str| {
            let mut components = document.components().iter();
            components.find(|c| c.id() == id)
        };
        let mut who = BTreeMap::new();
        let mut groups: BTreeMap<&str, Group<'_>> = BTreeMap::new();
        for station in document.components() {
            let recorded = line.asked.recorded.contains(station.id());
            let kinds = D::own_stops(document, station);
            for task in D::tasks(document, station) {
                // Which recorded stop the task is, if it is one.
                let kind = match task.task {
                    StationTask::Stop(place) => {
                        let kind = kinds.iter().find(|kind| kind.place == place);
                        let id = id_of(station.id()).map(taktsim_model::Component::id);
                        id.zip(kind).and_then(|(id, kind)| {
                            let drawn = (id.to_owned(), kind.name.clone());
                            let named = line.stops.iter().find_map(|stop| {
                                let same = stop.station == id
                                    && stop.kind.as_deref() == Some(kind.name.as_str());
                                stop.kind.as_deref().filter(|_| same)
                            });
                            (!line.asked.drawn.contains(&drawn)).then_some(named)
                        })
                    }
                    StationTask::Repair => Some(None),
                    StationTask::Setup
                    | StationTask::Load
                    | StationTask::Cycle
                    | StationTask::Unload => None,
                };
                let is_stop = recorded && kind.is_some();
                let several = task.people != 1 || task.groups.len() != 1;
                for id in &task.groups {
                    let Some(entry) = id_of(id) else { continue };
                    let group = groups.entry(entry.id()).or_insert_with(|| Group {
                        people: D::people(entry)
                            .and_then(|people| usize::try_from(people).ok())
                            .unwrap_or(1),
                        turns: Vec::new(),
                        latest: Vec::new(),
                        why_not: None,
                        id: entry.id(),
                    });
                    let why_not = match (is_stop, several) {
                        (false, _) => Some("other_tasks"),
                        (true, true) => Some("more_people"),
                        (true, false) => None,
                    };
                    group.why_not = group.why_not.or(why_not);
                    if is_stop {
                        let doer = if several {
                            Err("more_people")
                        } else {
                            Ok(entry.id())
                        };
                        // A kind without a stop in the list has no turn.
                        let is_repair = matches!(task.task, StationTask::Repair);
                        if is_repair || kind.flatten().is_some() {
                            who.insert((station.id(), kind.flatten()), doer);
                        }
                    }
                }
            }
        }
        for (at, stop) in line.stops.iter().enumerate() {
            let key = (stop.station.as_str(), stop.kind.as_deref());
            if let Some(Ok(id)) = who.get(&key)
                && let Some(group) = groups.get_mut(id)
            {
                let turn = |end| Turn {
                    stop: at,
                    from: stop.from,
                    end,
                };
                let (from, lasts) = (stop.from, stop.lasts);
                group
                    .turns
                    .push(turn(hours.end(&stop.station, from, lasts)));
                let latest = hours.latest_end(&stop.station, from, lasts);
                group.latest.push(turn(latest));
            }
        }
        for group in groups.values_mut() {
            // One in time off is played later than it was listed.
            group.turns.sort_by_key(|turn| turn.from);
            group.latest.sort_by_key(|turn| turn.from);
        }
        Self {
            line,
            hours,
            who,
            groups,
        }
    }

    /// Those that waited for the people of the stop at `at`, each with how much sooner it
    /// ends without it; or the word for why that is not said.
    fn without(&self, at: usize) -> Result<Vec<(usize, u64)>, &'static str> {
        let stop = self.line.stops.get(at).ok_or("no_people")?;
        let key = (stop.station.as_str(), stop.kind.as_deref());
        let id = (*self.who.get(&key).ok_or("no_people")?)?;
        let group = self.groups.get(id).ok_or("no_people")?;
        if let Some(why_not) = group.why_not {
            return Err(why_not);
        }
        let queue = queue_of(&group.latest, at);
        if queue.len() <= group.people {
            return Err("nobody_waited");
        }
        let from = queue.iter().map(|turn| turn.from).min().unwrap_or(0);
        let end = queue.iter().map(|turn| turn.end).max().unwrap_or(0);
        let window = (from, end.min(self.line.end));
        let is_there =
            |id: &str| self.hours.is_there(id, window) && !self.hours.may_stop(id, window);
        let station = |turn: &Turn| {
            let stop = self.line.stops.get(turn.stop);
            stop.is_some_and(|stop| is_there(&stop.station))
        };
        if !is_there(group.id) || !queue.iter().all(station) {
            return Err("time_off");
        }
        // Without a planned stop, the latest ends are the ends.
        let found = without(&group.turns, group.people, at);
        let pairs = queue.windows(2);
        if pairs.into_iter().any(|pair| pair[0].from == pair[1].from) {
            return Err("same_start");
        }
        if found.sooner.is_empty() {
            return Err("nobody_waited");
        }
        Ok(found.sooner)
    }
}

/// The seeds of the runs; one run without a seed for a model that draws nothing.
fn seeds_of(draws: bool, asked: &[SeedSpec]) -> Result<Vec<Option<u64>>, Failure> {
    if !draws {
        return Ok(vec![None]);
    }
    let all = [SeedSpec::Range {
        first: 1,
        last: STOP_COSTS_SEEDS,
    }];
    let asked = if asked.is_empty() { &all[..] } else { asked };
    let seeds = expand_seeds(asked, Budget::none())?;
    if seeds.len() < 2 {
        return Err(invalid(
            Diagnostic::error(
                "stop_costs.one_seed",
                "one run says nothing of how much chance there is in a cost",
            )
            .at("--seed")
            .found("one seed")
            .allowed("at least 2 seeds, better 20")
            .example("--seed 1..20"),
        ));
    }
    Ok(seeds.into_iter().map(Some).collect())
}

/// How the runs are made.
struct Runs<'a, D: Domain> {
    registry: &'a Registry<D>,
    seeds: &'a [Option<u64>],
    /// The check that counts.
    check: &'a Check,
    until: Until<'a>,
}

impl<D: Domain> Runs<'_, D> {
    /// One run, folded over the days of `places`.
    fn one(&self, model: &Model, places: &Places, seed: Option<u64>) -> Result<One, Failure> {
        let options = match seed {
            Some(seed) => RunOptions::new().seed(seed),
            None => RunOptions::new().no_seed(),
        };
        let parts = (options, Window::WHOLE, places);
        once(self.registry, model, parts, None, &mut NoTrace, false)
    }

    /// The result of one run, with every metric of each day.
    fn whole(
        &self,
        model: &Model,
        places: &Places,
        seed: Option<u64>,
    ) -> Result<ResultDocument, Failure> {
        let run = self.one(model, places, seed)?;
        let fold = run.fold.map_err(from_fold)?;
        let (stop_reason, complete) = checked_ending(model.document(), &run.report, &fold)?;
        let finished = Finished {
            id: None,
            seed,
            stop_reason,
            complete,
            report: &run.report,
            counted: (run.report.summary.events, run.records),
            written: None,
            fold: &fold,
            warm_up: None,
        };
        result_over(self.registry, model, &finished, places)
    }

    /// The count of one run on the one day of `places`, per second.
    fn only_the_count(
        &self,
        model: &Model,
        places: &Places,
        specs: &[KpiSpec],
        seed: Option<u64>,
    ) -> Result<f64, Failure> {
        let run = self.one(model, places, seed)?;
        let fold = run.fold.map_err(from_fold)?;
        checked_ending(model.document(), &run.report, &fold)?;
        let document = (model.document(), self.registry.roles());
        let end = SimDuration::from_nanos(run.report.summary.now.as_nanos());
        let shifts = fold.shifts(places, document, specs, end, &run_accuracy(seed));
        let metrics = shifts.as_ref().and_then(|shifts| shifts.first());
        // A material that did not come has no row: none of it came.
        Ok(metrics
            .and_then(|shift| value_in(&shift.metrics, self.check))
            .unwrap_or(0.0))
    }
}

/// Until when runs may start.
#[derive(Clone, Copy)]
struct Until<'a> {
    deadline: Option<Instant>,
    /// Nobody wants the answer any more.
    cancel: Option<&'a AtomicBool>,
}

impl Until<'_> {
    fn is_over(&self) -> bool {
        self.deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
            || self
                .cancel
                .is_some_and(|cancel| cancel.load(Ordering::Relaxed))
    }
}

/// `job` for each number below `jobs`, on all processors, each started only before the
/// deadline: its answer, or `None` for one not started.
fn in_parallel<T: Send>(
    jobs: usize,
    until: &Until<'_>,
    job: impl Fn(usize) -> Result<T, Failure> + Sync,
) -> Vec<Option<Result<T, Failure>>> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let work = || {
        let mut done = Vec::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            if at >= jobs || until.is_over() {
                return done;
            }
            done.push((at, job(at)));
        }
    };
    let done: Vec<(usize, Result<T, Failure>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.min(jobs)).map(|_| scope.spawn(work)).collect();
        workers
            .into_iter()
            .flat_map(|worker| match worker.join() {
                Ok(done) => done,
                Err(panic) => std::panic::resume_unwind(panic),
            })
            .collect()
    });
    let mut found: Vec<Option<Result<T, Failure>>> = (0..jobs).map(|_| None).collect();
    for (at, answer) in done {
        if let Some(place) = found.get_mut(at) {
            *place = Some(answer);
        }
    }
    found
}

impl Asked {
    /// The checks that say whether the model is right (ADR-0077 §3): not those of stops, nor
    /// the states that the recorded stops give.
    fn judged(&self) -> Checks {
        let given = |state: &String| ["down", "stopped", "unattended"].contains(&state.as_str());
        let mut list = self.checks.list.clone();
        list.retain_mut(|check| {
            let at = station_of(&check.metric);
            if check.kpi == Kpi::StateShares && self.recorded.contains(at) {
                check.codes.retain(|code| !code.states.iter().all(given));
                return !check.codes.is_empty();
            }
            ![Kpi::Stops, Kpi::StopLengths].contains(&check.kpi)
        });
        Checks {
            list,
            fit: None,
            periods: Periods::clone(&self.checks.periods),
            naive: self.checks.naive.clone(),
            bytes: Vec::new(),
        }
    }
}

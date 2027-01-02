//! The document of `stop-costs`, `taktsim-stop-costs/1` (ADR-0077 §7): an open record, keys
//! sorted, no time of day, host or path.

use taktsim_model::{Encode, Fields, Json, Record, record_schema};

use crate::Diagnostic;
use crate::comparison::{CheckEntry, record};
use crate::result::format_word;

/// The format of a [`StopCostsDocument`].
///
/// ```
/// assert_eq!(taktsim_run::STOP_COSTS_FORMAT, "taktsim-stop-costs/1");
/// ```
pub const STOP_COSTS_FORMAT: &str = "taktsim-stop-costs/1";

format_word!(StopCostsFormat, STOP_COSTS_FORMAT);

record! {
    /// A number of parts of one day, with its 95 % interval.
    ///
    /// ```
    /// use taktsim_run::DayParts;
    ///
    /// let cost = DayParts { value: 12.0, lower: Some(9.0), upper: Some(15.0), reason: None };
    /// assert!(cost.lower < cost.upper);
    /// ```
    pub struct DayParts ("a number of parts", "{value: 12.0, lower: 9.0, upper: 15.0}") {
        req value: f64 => "How many, on average over the runs.",
        opt lower: Option<f64> => "The lower end of the 95 % interval for this day, not for an average of days; absent without one.",
        opt upper: Option<f64> => "Its upper end.",
        opt reason: Option<String> => "Why there is no interval: `no_random_draws`, the model draws nothing, so the number is exact for it; or `no_variation_observed`, every run gave the same.",
    }
}

record! {
    /// What was counted on the day, by the data.
    ///
    /// ```
    /// fn made(counted: &taktsim_run::CountedParts) -> Option<f64> { counted.parts }
    /// ```
    pub struct CountedParts ("what was counted", "{metric: throughput(sink), parts: 401.0}") {
        req metric: String => "The check that counts, as `--metric` names it.",
        opt parts: Option<f64> => "How many parts the data count on the day; absent where they give no number.",
        opt undefined: Option<String> => "Why they give none, as in a comparison.",
    }
}

record! {
    /// The runs of the model with the recorded stops.
    ///
    /// ```
    /// fn runs(replayed: &taktsim_run::ReplayedDay) -> usize { replayed.seeds.len() }
    /// ```
    pub struct ReplayedDay ("the runs with the recorded stops", "{from: \"2026-03-02T06:00:00+01:00\", to: \"2026-03-17T14:00:00+01:00\", seeds: [1, 2]}") {
        req from: String => "The start of each run: that of the model.",
        req to: String => "Its end: that of the day.",
        req seeds: Vec<u64> => "The seeds; empty for a model that draws nothing, which runs once.",
        opt parts: Option<f64> => "What the model makes on the day with these stops, on average over the runs; absent if time ran out before.",
    }
}

record! {
    /// A day of the line.
    ///
    /// ```
    /// fn strays(day: &taktsim_run::LineDay) -> f64 { day.replayed - day.counted }
    /// ```
    pub struct LineDay ("a day", "{number: 3, date: 2026-03-05, from: \"2026-03-05T06:00:00+01:00\", to: \"2026-03-05T14:00:00+01:00\", planned_hours: 7.5, counted: 430.0, replayed: 433.1, gap: 3.1}") {
        req number: u32 => "Its number: that of the period or the shift, as in a comparison.",
        req date: String => "The local date that it starts on.",
        req from: String => "Its start.",
        req to: String => "Its end.",
        req planned_hours: f64 => "The hours in which any station has working time.",
        req counted: f64 => "What the data count.",
        req replayed: f64 => "What the model makes with the stops of the day, on average over the runs.",
        req gap: f64 => "What the model makes and the data do not count.",
    }
}

record! {
    /// The days before, which say how far the model usually is from the line.
    ///
    /// ```
    /// fn enough(days: &taktsim_run::OrdinaryDays) -> bool { days.days.len() >= 10 }
    /// ```
    pub struct OrdinaryDays ("the ordinary days", "{days: [], checks: []}") {
        req days: Vec<LineDay> => "Each of them. Not among them: the first, if the model has no `fill`, those in `periods.except`, those without a row and those without a count.",
        req checks: Vec<CheckEntry> => "The checks over these days, judged as `compare` does: all but those of stops, and of the states that the recorded stops give. `per_shift` has each day. Empty with fewer than 10 days.",
    }
}

record! {
    /// How many parts the line usually makes less than the model.
    ///
    /// ```
    /// fn a_day(usual: &taktsim_run::UsualGap) -> f64 { usual.parts }
    /// ```
    pub struct UsualGap ("the usual gap", "{per_planned_hour: 0.4, parts: 3.0, varies: 1.1, varies_above: 1.88}") {
        req per_planned_hour: f64 => "The gap of the ordinary days per planned hour.",
        req parts: f64 => "As much for the planned hours of this day.",
        opt varies: Option<f64> => "How much the gaps vary from day to day against the runs of the model, as a ratio of variances; absent for a model that draws nothing.",
        req varies_above: f64 => "Above this, `varies` is more than chance explains, at 5 %: then something is not in the model or the lists.",
    }
}

record! {
    /// What a stop cost if others had to wait for its people.
    ///
    /// ```
    /// fn is_more(one: &taktsim_run::CostIfWaiting, other: f64) -> bool { one.parts.value > other }
    /// ```
    pub struct CostIfWaiting ("the cost if others waited", "{parts: {value: 7.0}, waited: [4]}") {
        req parts: DayParts => "What the day makes more without it, if those that waited for its people end sooner.",
        req waited: Vec<u32> => "The stops that may have waited for its people, by their numbers.",
    }
}

record! {
    /// A stop of the day and what it cost.
    ///
    /// ```
    /// fn worst(stops: &[taktsim_run::StopCost]) -> Option<u32> { Some(stops.first()?.number) }
    /// ```
    pub struct StopCost ("a stop and its cost", "{number: 3, row: 211, station: weld, reason: jam, from: \"2026-03-17T07:12:00+01:00\", lasts: 840.0}") {
        req number: u32 => "Its number among the stops of the day, by time from 1: what `--without` takes.",
        req row: u64 => "Its row in the data.",
        req station: String => "The station.",
        opt stop: Option<String> => "The kind of stop in the model; absent for a stop of no kind, whose reason only the check of all stops names.",
        req reason: String => "The reason, as the data name it.",
        req from: String => "When it began.",
        req lasts: f64 => "How long it took in seconds, without the station's time off.",
        opt cost: Option<DayParts> => "The parts that the day makes more without it, all others as recorded; absent if it was not tried.",
        opt if_waiting: Option<CostIfWaiting> => "The same if others waited for its people; absent for the reason in `no_if_waiting`.",
        opt no_if_waiting: Option<String> => "`no_people`: nobody does it. `nobody_waited`: no other stop began while its people were all busy. `other_tasks`: they also do work that is not recorded. `more_people`: a stop needs several, or people of another group could come. `time_off`: a station or the people have time off in that queue, or some of them are missing at times. `same_start`: two stops in it begin at once, so nothing says which came first.",
    }
}

record! {
    /// A stop that began in the working time before the day and goes on into it.
    ///
    /// ```
    /// fn named(stop: &taktsim_run::CarriedStop) -> String { format!("row {}", stop.row) }
    /// ```
    pub struct CarriedStop ("a stop from before the day", "{row: 198, station: weld, reason: jam, from: \"2026-03-16T13:50:00+01:00\", lasts: 2400.0}") {
        req row: u64 => "Its row in the data.",
        req station: String => "The station.",
        opt stop: Option<String> => "The kind of stop in the model; absent for a stop of no kind.",
        req reason: String => "The reason, as the data name it.",
        req from: String => "When it began.",
        req lasts: f64 => "How long it took in seconds, without the station's time off: all of it, also what was before the day.",
    }
}

record! {
    /// What several stops cost together.
    ///
    /// ```
    /// fn hide(all: &taktsim_run::StopsTogether) -> bool { all.one_by_one.is_some_and(|sum| all.parts.value > sum) }
    /// ```
    pub struct StopsTogether ("stops together", "{stops: [3, 5], parts: {value: 20.0}}") {
        req stops: Vec<u32> => "Their numbers.",
        req parts: DayParts => "What the day makes more without any of them.",
        opt one_by_one: Option<f64> => "The sum of their costs, each by itself. Less than `parts`: one stop hid behind another. More: the same parts are won twice. Absent if one was not tried.",
    }
}

record! {
    /// A station whose stops the runs still draw.
    ///
    /// ```
    /// let weld = taktsim_run::StillDrawn { station: "weld".into(), stops: vec!["short".into()] };
    /// assert_eq!(weld.stops.len(), 1);
    /// ```
    pub struct StillDrawn ("stops still drawn", "{station: weld, stops: [short]}") {
        req station: String => "The station.",
        req stops: Vec<String> => "The kinds of its `stops`; empty for those of its `mtbf`, which have no kind.",
    }
}

record! {
    /// Stops without a cost, for one reason.
    ///
    /// ```
    /// let left = taktsim_run::StopsNotTried { reason: "max_stops".into(), stops: vec![4, 7] };
    /// assert_eq!(left.stops.len(), 2);
    /// ```
    pub struct StopsNotTried ("stops not tried", "{reason: max_stops, stops: [4, 7]}") {
        req reason: String => "`max_stops`: `--max-stops` longer ones were tried. `max_seconds`: time ran out. `cannot_tell_yet`: the ordinary days do not show that the model is right.",
        req stops: Vec<u32> => "Their numbers.",
    }
}

record! {
    /// A name in the data that no check uses.
    ///
    /// ```
    /// let name = taktsim_run::UnusedName { entity: "weld".into(), signal: "no-material".into(), rows: 3 };
    /// assert_eq!(name.rows, 3);
    /// ```
    pub struct UnusedName ("a name that no check uses", "{entity: weld, signal: no-material, rows: 3}") {
        req entity: String => "The entity.",
        req signal: String => "The signal, such as a reason for a stop.",
        req rows: u64 => "How many rows of the day have it.",
    }
}

/// What each stop of a day cost, and what is missing beside them (ADR-0077 §7).
///
/// ```
/// use taktsim_run::StopCostsDocument;
///
/// fn worst(document: &StopCostsDocument) -> Option<&str> {
///     Some(document.stops.first()?.station.as_str())
/// }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct StopCostsDocument {
    /// The local date that the day starts on.
    pub day: String,
    /// The day's start.
    pub from: String,
    /// The day's end.
    pub to: String,
    /// Whether all that was to be run was; false when `--max-seconds` ran out.
    pub complete: bool,
    /// `all_tried` or `budget_exhausted`. An open word that only explains: decide by `complete`.
    pub stop_reason: String,
    /// `missing`: more parts are missing than usual, beside the stops. `explained`: the recorded
    /// stops and the usual gap explain the day. `more_than_explained`: it made more than that.
    /// `cannot_tell_yet`: nothing is said of the day, for the `reason`.
    pub answer: String,
    /// For `cannot_tell_yet`: `too_few_days`, fewer than 10 ordinary days; `differs`, a check is
    /// beyond its threshold on them; `not_shown_within`, one is not shown to be within;
    /// `no_count`, the data do not count the day; `no_orders`, the model's orders were all complete before it; or `max_seconds`.
    pub reason: Option<String>,
    /// What the line made.
    pub counted: CountedParts,
    /// What the model makes with the stops of the day.
    pub replayed: ReplayedDay,
    /// The hours of the day in which any station has working time.
    pub planned_hours: f64,
    /// The parts missing beside the stops, more than usual; below zero, it made more. The
    /// interval is that of one more day.
    pub missing: Option<DayParts>,
    /// How far the model usually is from the line.
    pub usual_gap: Option<UsualGap>,
    /// The days before, which show whether the model is right.
    pub ordinary_days: OrdinaryDays,
    /// The stops of the day, the most costly first by the larger of `cost` and `if_waiting`;
    /// then those that were not tried, the longest first. One that began in its station's time
    /// off is of the day on which the station next works.
    pub stops: Vec<StopCost>,
    /// Stops that began in the working time before the day and go on into it: they are played,
    /// and are in none of the costs.
    pub from_before: Vec<CarriedStop>,
    /// What all stops of the day cost together.
    pub all_together: Option<StopsTogether>,
    /// What those of `--without` cost together.
    pub without: Option<StopsTogether>,
    /// The stops that the runs still draw, since no check names them or `--drawn` does. They are
    /// not known for the day.
    pub still_drawn: Vec<StillDrawn>,
    /// The stops without a cost, by reason.
    pub not_tried: Vec<StopsNotTried>,
    /// What the data of the day name and no check uses: reasons for stops among them are not
    /// replayed.
    pub unused_names: Vec<UnusedName>,
    /// What the numbers rest on, in words.
    pub assumes: Vec<String>,
    /// What the caller should know, as the command prints it.
    pub warnings: Vec<Diagnostic>,
    /// The hash of the model as given, without the stops.
    pub model_hash: String,
    /// The hash of its system.
    pub system_hash: String,
    /// The hash of the checks file.
    pub checks_sha256: String,
    /// The hash of the data.
    pub observations_sha256: String,
    /// The version that ran it.
    pub taktsim_version: String,
}

impl StopCostsDocument {
    /// The document as printed: keys sorted, `\n` line ends.
    ///
    /// ```
    /// use taktsim_run::StopCostsDocument;
    ///
    /// fn print(document: &StopCostsDocument) -> String { document.to_text() }
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }

    /// Whether the ordinary days let it say anything of the day.
    ///
    /// ```
    /// use taktsim_run::StopCostsDocument;
    ///
    /// fn can_be_used(document: &StopCostsDocument) -> bool { document.has_an_answer() }
    /// ```
    #[must_use]
    pub fn has_an_answer(&self) -> bool {
        self.answer != "cannot_tell_yet"
    }
}

impl Encode for StopCostsDocument {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &STOP_COSTS_FORMAT)
            .with("day", &self.day)
            .with("from", &self.from)
            .with("to", &self.to)
            .with("complete", &self.complete)
            .with("stop_reason", &self.stop_reason)
            .with("answer", &self.answer)
            .with_optional("reason", self.reason.as_ref())
            .with("counted", &self.counted)
            .with("replayed", &self.replayed)
            .with("planned_hours", &self.planned_hours)
            .with_optional("missing", self.missing.as_ref())
            .with_optional("usual_gap", self.usual_gap.as_ref())
            .with("ordinary_days", &self.ordinary_days)
            .with("stops", &self.stops)
            .with("from_before", &self.from_before)
            .with_optional("all_together", self.all_together.as_ref())
            .with_optional("without", self.without.as_ref())
            .with("still_drawn", &self.still_drawn)
            .with("not_tried", &self.not_tried)
            .with("unused_names", &self.unused_names)
            .with("assumes", &self.assumes)
            .with("warnings", &self.warnings)
            .with("model_hash", &self.model_hash)
            .with("system_hash", &self.system_hash)
            .with("checks_sha256", &self.checks_sha256)
            .with("observations_sha256", &self.observations_sha256)
            .with("taktsim_version", &self.taktsim_version)
    }
}

impl Record for StopCostsDocument {
    const EXPECTED: &'static str = "what each stop of a day cost";
    const EXAMPLE: &'static str = "{format: taktsim-stop-costs/1}";
    const SCHEMA_NAME: Option<&'static str> = Some("StopCosts");
    const DESCRIPTION: Option<&'static str> = Some(
        "What each stop of a day cost in parts, from runs of the model with the stops of the data and without one of them, and how many parts are missing beside them, more than on ordinary days. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<StopCostsFormat>("format");
        let day = fields.required("day");
        let from = fields.required("from");
        let to = fields.required("to");
        let complete = fields.required("complete");
        let stop_reason = fields.required("stop_reason");
        let answer = fields.required("answer");
        let reason = fields.optional("reason");
        let counted = fields.required("counted");
        let replayed = fields.required("replayed");
        let planned_hours = fields.required("planned_hours");
        let missing = fields.optional("missing");
        let usual_gap = fields.optional("usual_gap");
        let ordinary_days = fields.required("ordinary_days");
        let stops = fields.required("stops");
        let from_before = fields.required("from_before");
        let all_together = fields.optional("all_together");
        let without = fields.optional("without");
        let still_drawn = fields.required("still_drawn");
        let not_tried = fields.required("not_tried");
        let unused_names = fields.required("unused_names");
        let assumes = fields.required("assumes");
        let warnings = fields.required("warnings");
        let model_hash = fields.required("model_hash");
        let system_hash = fields.required("system_hash");
        let checks_sha256 = fields.required("checks_sha256");
        let observations_sha256 = fields.required("observations_sha256");
        let taktsim_version = fields.required("taktsim_version");
        for (key, words) in DESCRIBED {
            fields.describe_key(key, words);
        }
        format?;
        Some(Self {
            day: day?,
            from: from?,
            to: to?,
            complete: complete?,
            stop_reason: stop_reason?,
            answer: answer?,
            reason: reason?,
            counted: counted?,
            replayed: replayed?,
            planned_hours: planned_hours?,
            missing: missing?,
            usual_gap: usual_gap?,
            ordinary_days: ordinary_days?,
            stops: stops?,
            from_before: from_before?,
            all_together: all_together?,
            without: without?,
            still_drawn: still_drawn?,
            not_tried: not_tried?,
            unused_names: unused_names?,
            assumes: assumes?,
            warnings: warnings?,
            model_hash: model_hash?,
            system_hash: system_hash?,
            checks_sha256: checks_sha256?,
            observations_sha256: observations_sha256?,
            taktsim_version: taktsim_version?,
        })
    }
}

const DESCRIBED: [(&str, &str); 27] = [
    ("day", "The local date that the day starts on."),
    ("from", "The day's start."),
    ("to", "The day's end."),
    (
        "complete",
        "Whether all that was to be run was; false when `--max-seconds` ran out.",
    ),
    (
        "stop_reason",
        "`all_tried` or `budget_exhausted`. An open word that only explains: decide by `complete`.",
    ),
    (
        "answer",
        "`missing`: more parts are missing than usual, beside the stops. `explained`: the recorded stops and the usual gap explain the day. `more_than_explained`: it made more than that. `cannot_tell_yet`: nothing is said of the day, for the `reason`.",
    ),
    (
        "reason",
        "For `cannot_tell_yet`: `too_few_days`, fewer than 10 ordinary days; `differs`, a check is beyond its threshold on them; `not_shown_within`, one is not shown to be within; `no_count`, the data do not count the day; `no_orders`, the model's orders were all complete before it; or `max_seconds`.",
    ),
    ("counted", "What the line made."),
    (
        "replayed",
        "What the model makes with the stops of the day.",
    ),
    (
        "planned_hours",
        "The hours of the day in which any station has working time.",
    ),
    (
        "missing",
        "The parts missing beside the stops, more than usual; below zero, it made more. The interval is that of one more day.",
    ),
    ("usual_gap", "How far the model usually is from the line."),
    (
        "ordinary_days",
        "The days before, which show whether the model is right.",
    ),
    (
        "stops",
        "The stops of the day, the most costly first by the larger of `cost` and `if_waiting`; then those that were not tried, the longest first. One that began in its station's time off is of the day on which the station next works.",
    ),
    (
        "from_before",
        "Stops that began in the working time before the day and go on into it: they are played, and are in none of the costs.",
    ),
    ("all_together", "What all stops of the day cost together."),
    ("without", "What those of `--without` cost together."),
    (
        "still_drawn",
        "The stops that the runs still draw, since no check names them or `--drawn` does. They are not known for the day.",
    ),
    ("not_tried", "The stops without a cost, by reason."),
    (
        "unused_names",
        "What the data of the day name and no check uses: reasons for stops among them are not replayed.",
    ),
    ("assumes", "What the numbers rest on, in words."),
    (
        "warnings",
        "What the caller should know, as the command prints it.",
    ),
    (
        "model_hash",
        "The hash of the model as given, without the stops.",
    ),
    ("system_hash", "The hash of its system."),
    ("checks_sha256", "The hash of the checks file."),
    ("observations_sha256", "The hash of the data."),
    ("taktsim_version", "The version that ran it."),
];

/// The JSON Schema of a [`StopCostsDocument`].
///
/// ```
/// let schema = taktsim_run::stop_costs_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-stop-costs/1");
/// ```
#[must_use]
pub fn stop_costs_schema() -> Json {
    record_schema::<StopCostsDocument>().with("title", &STOP_COSTS_FORMAT)
}

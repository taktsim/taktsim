//! The text view of a comparison (ADR-0049, ADR-0036 §8): the answer first, then one
//! row per value in plain words, grouped by what the comparison says of it, and the
//! notes a person needs to read them. `--details` adds the technical lines: the
//! metrics' names and units as in the document, each gap with its interval, what more
//! data would do, the rows not used and what the verdicts assume.

use std::fmt::Write as _;

use taktsim_units::SimDuration;

use super::Detail;
use super::numbers::{
    MAX_DECIMALS, Reads, duration_places, duration_plain, duration_rounded, first_digit,
    fixed as to_places, half_width, number_plain, percent_places, percent_rounded, places_kept,
    reads, rounded, scale,
};
use super::words::{self, Verdict, count, without_references};
use crate::checks::first_names;
use crate::compare::{
    FEWEST_READINGS, FOUND_CONSTANT, FOUND_FLAT, FOUND_RATIO, FOUND_RUNS,
    NOT_SHOWN_WITHIN as NOT_SHOWN, TOO_FEW_READINGS, fixed, row_text, threshold_text,
};
use crate::compare_advice::{self, SeedsRun};
use crate::comparison::{CheckEntry, ComparisonDocument, Coverage, SideEntry};
use crate::diagnostic::Diagnostic;
use crate::result::AccuracyKind;
use crate::vocabulary::MetricUnit;

/// The warning of a value under "can't tell yet" whose interval is too wide.
const NOT_SHOWN_WITHIN: &str = "compare.not_shown_within";
/// A warning of a value whose measured shifts vary more than the model's.
const VARIES_MORE: &str = "compare.measured_varies_more";
/// A warning of a check whose shares compare over unequal totals.
const UNEQUAL_TOTALS: &str = "compare.unequal_totals";
/// A warning of a reason of a stop that the data do not have.
const REASON_WITHOUT_ROWS: &str = "compare.reason_without_rows";
/// The warnings of orders that only one side has, each a sentence but for its full stop.
const ONE_SIDE_ONLY: [&str; 2] = ["compare.orders_without_rows", "compare.orders_not_in_model"];
/// The warning of readings that fall short of the compared time, said near the top.
const BEYOND_READINGS: &str = "compare.beyond_readings";
/// What a value with no number shows.
const NONE: &str = "–";

/// The text view of a comparison, for a person (ADR-0049): the answer in one
/// sentence; when the readings fall short of the time compared, what they cover and
/// what was read beyond them (ADR-0051); the values grouped under "Doesn't match", "Couldn't check", "Can't tell
/// yet" and "Matches", each with the model's and the measured value in the units
/// people use; the notes that change what a value means; and, with
/// [`Detail::Full`], the technical lines. Every warning of the document is said here,
/// so a client prints none of them again (ADR-0049 §5).
///
/// ```
/// use taktsim_model::{Format, decode_str};
/// use taktsim_run::ComparisonDocument;
/// use taktsim_run::text::{Detail, comparison};
///
/// # let json = r#"{"format": "taktsim-comparison/2", "passed": false, "failed_because": ["differs"],
/// #   "compared": {"id": "exp-1", "complete": true, "stop_reason": "horizon", "replications": 10,
/// #     "start": "2026-03-02T06:00:00Z", "horizon": "8h",
/// #     "provenance": {"engine": "taktsim-core", "engine_version": "0.1.0",
/// #       "package": "taktsim-components", "package_version": "0.1.0",
/// #       "model_hash": "HASH", "system_hash": "HASH", "platform": "x86_64-linux", "seeds": [1]}},
/// #   "against": {"observations": {"rows": 40, "used": 40, "unused": 0, "sha256": "HASH",
/// #     "source_offsets": []}},
/// #   "checks_file": {"sha256": "HASH"}, "periods": [],
/// #   "error_rate": {"stated": 0.05, "judged": 1, "correction": "none", "assumes": []},
/// #   "checks": [{"metric": "throughput(sink)",
/// #     "data": {"entity": "Line", "signal": "good", "kind": "counter"}, "row": {},
/// #     "unit": "items/s", "simulated": {"value": 0.015, "values": [0.015], "accuracy": []},
/// #     "measured": {"value": 0.0133, "values": [0.0133], "accuracy": []},
/// #     "threshold": {"relative": 0.05, "value": 0.00075}, "verdict": "differs"}],
/// #   "counts": {"agrees": 0, "cannot_tell_yet": 0, "differs": 1, "not_judged": 0},
/// #   "not_compared": [], "unused": [], "taktsim_version": "0.1.0"}"#
/// #     .replace("HASH", &"0".repeat(64));
/// // The comparison document, as `taktsim compare --format json` prints it.
/// let document: ComparisonDocument = decode_str(&json, Format::Json)?;
/// let text = comparison(&document, Detail::Plain);
/// assert!(text.starts_with("The model does not match the data on 1 of 1 value.\n"));
/// assert!(text.contains("\nDoesn't match\n  sink   parts per hour   model 54   measured 47.9\n"));
/// assert!(text.ends_with("what the comparison assumes: --details\n"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn comparison(document: &ComparisonDocument, detail: Detail) -> String {
    let mut text = answer(document);
    if let Some(parts) = &document.fit_periods {
        let _ = writeln!(
            text,
            "Compared with the last {} {} only: the checks file keeps them back from a fit to the other {}.",
            parts.held_out,
            compare_advice::periods_word(document),
            parts.fitted
        );
    }
    if let Some(statement) = beyond_readings(document) {
        let _ = write!(text, "\n{statement}\n");
    }
    text.push_str(&sections(document, &Verdict::ALL));
    let notes = notes(document);
    if !notes.is_empty() {
        text.push('\n');
        for note in notes {
            let _ = writeln!(text, "{note}");
        }
    }
    match detail {
        Detail::Plain => {
            text.push_str(
                "\nEvery interval, what more data would do, and what the comparison assumes: --details\n",
            );
        }
        Detail::Full => {
            text.push_str("\nDetails\n");
            text.push_str(&details(document));
        }
    }
    text
}

/// The values with each of these verdicts, under its heading.
pub(super) fn sections(document: &ComparisonDocument, verdicts: &[Verdict]) -> String {
    let mut text = String::new();
    let lines: Vec<(Verdict, [String; 5])> = document
        .checks
        .iter()
        .map(|e| (verdict(e), cells(e, &document.checks)))
        .collect();
    let widths = widths(lines.iter().map(|(_, cells)| cells));
    for wanted in verdicts.iter().copied() {
        let mut section = lines.iter().filter(|(v, _)| *v == wanted).peekable();
        if section.peek().is_none() {
            continue;
        }
        let cause = match wanted {
            Verdict::CannotTellYet => cannot_tell_cause(document),
            Verdict::DoesNotMatch | Verdict::CouldNotCheck | Verdict::Matches => "",
        };
        let _ = write!(text, "\n{}{cause}\n", wanted.heading());
        for (_, cells) in section {
            text.push_str(&row(cells, &widths));
        }
    }
    text
}

/// Whether the comparison view says `warning` itself: every warning a comparison
/// gives, so a client prints none of them again as text (ADR-0049 §5). With
/// `--format json`, stderr keeps them all.
///
/// ```
/// use taktsim_run::Diagnostic;
/// use taktsim_run::text::comparison_says;
///
/// assert!(comparison_says(&Diagnostic::warning("compare.not_shown_within", "…")));
/// assert!(!comparison_says(&Diagnostic::warning("run.seed_unused", "…")));
/// ```
#[must_use]
pub fn comparison_says(warning: &Diagnostic) -> bool {
    warning.type_name.starts_with("compare.")
}

/// What the comparison says of `entry`.
fn verdict(entry: &CheckEntry) -> Verdict {
    Verdict::of(&entry.verdict)
}

/// How many values cannot be told yet because the data are too few to compare at all,
/// which makes the comparison fail (ADR-0052 §2).
fn too_little(document: &ComparisonDocument) -> usize {
    document
        .checks
        .iter()
        .filter(|e| verdict(e) == Verdict::CannotTellYet && !not_shown(e))
        .count()
}

/// Whether `entry` cannot be told only because its interval is too wide.
fn not_shown(entry: &CheckEntry) -> bool {
    entry.reason.as_deref() == Some(NOT_SHOWN)
}

/// The values that cannot be told yet.
fn untold(document: &ComparisonDocument) -> impl Iterator<Item = &CheckEntry> {
    let checks = document.checks.iter();
    checks.filter(|e| verdict(e) == Verdict::CannotTellYet)
}

/// Why the values under "can't tell yet" are there, where one reason holds for all of
/// them: an order is finished once, so more data of it cannot come.
fn cannot_tell_cause(document: &ComparisonDocument) -> &'static str {
    if !untold(document).any(compare_advice::is_of_an_order) {
        ": too little data to decide"
    } else if untold(document).all(|e| compare_advice::is_of_an_order(e) && e.next_step.is_none()) {
        ": the model's own times vary too much for the threshold"
    } else {
        ""
    }
}

/// The answer, from the document's verdicts: one sentence, then a blank line.
pub(super) fn answer(document: &ComparisonDocument) -> String {
    let c = &document.counts;
    let total = to_usize(c.agrees + c.cannot_tell_yet + c.differs + c.not_judged);
    let (differs, not_judged, cannot_tell) = (
        to_usize(c.differs),
        to_usize(c.not_judged),
        to_usize(c.cannot_tell_yet),
    );
    let little = too_little(document);
    let of = |n: usize| format!("{n} of {}", count(total, "value", "values"));
    let sentence = match (differs > 0, not_judged > 0, little > 0) {
        (true, false, false) => format!("The model does not match the data on {}.", of(differs)),
        (true, true, false) => format!(
            "The model does not match the data on {}, and {not_judged} could not be checked.",
            of(differs)
        ),
        (true, false, true) => format!(
            "The model does not match the data on {}, and the data are too few to check {little}.",
            of(differs)
        ),
        (true, true, true) => format!(
            "The model does not match the data on {}, {not_judged} could not be checked, and the data are too few to check {little}.",
            of(differs)
        ),
        (false, true, false) => format!(
            "{} could not be checked, so the comparison does not pass.",
            of(not_judged)
        ),
        (false, true, true) => format!(
            "{} could not be checked, and the data are too few to check {little}, so the comparison does not pass.",
            of(not_judged)
        ),
        (false, false, true) => format!(
            "The data are too few to check the model on {}, so the comparison does not pass.",
            of(little)
        ),
        (false, false, false)
            if cannot_tell > 0 && untold(document).any(compare_advice::is_of_an_order) =>
        {
            format!(
                "Nothing in the data contradicts the model, but {} can't be told.",
                of(cannot_tell)
            )
        }
        (false, false, false) if cannot_tell > 0 => format!(
            "Nothing in the data contradicts the model, but the data are too few to tell for {}.",
            of(cannot_tell)
        ),
        (false, false, false) if total == 1 => {
            "The model matches the data on the one value checked.".to_owned()
        }
        (false, false, false) => format!("The model matches the data on all {total} values."),
    };
    format!("{sentence}\n")
}

/// The statement of a `compare.beyond_readings`, said once after the answer: where the
/// readings run, the time compared, the periods without readings, how much of the rest
/// lies beyond the readings, and either the periods left out for it (ADR-0052 §2) or
/// that it was read there as no parts and each state as last read.
fn beyond_readings(document: &ComparisonDocument) -> Option<String> {
    let c = document
        .warnings
        .iter()
        .find(|w| w.type_name == BEYOND_READINGS)?
        .coverage
        .as_ref()?;
    let periods = if document.periods.iter().any(|p| p.shift.is_some()) {
        ("shift", "shifts")
    } else {
        ("period", "periods")
    };
    let single = c.first == c.last;
    let mut text = if single {
        format!(
            "The data cover only part of the time compared: their only reading is at {}; the comparison runs from {}.",
            instant(&c.first),
            span(&c.wanted.from, &c.wanted.to),
        )
    } else {
        format!(
            "The data cover only part of the time compared: their readings run from {}, the comparison from {}.",
            span(&c.first, &c.last),
            span(&c.wanted.from, &c.wanted.to),
        )
    };
    let without = c.periods_without_readings.len();
    if without > 0 {
        let total = usize::try_from(c.periods_compared).unwrap_or(usize::MAX);
        let (has, is) = if without == 1 {
            ("has", "is")
        } else {
            ("have", "are")
        };
        let _ = write!(
            text,
            " {without} of the {} {has} no readings and {is} left out.",
            count(total, periods.0, periods.1)
        );
    }
    let duration = |secs: f64| {
        SimDuration::from_secs_f64(secs).map_or_else(|_| format!("{secs} s"), duration_plain)
    };
    let (first, last, last_alone) = if single {
        ("it", "it", "it")
    } else {
        ("the first reading", "the last", "the last reading")
    };
    let edges = match (c.before_first > 0.0, c.after_last > 0.0) {
        (true, true) => format!(
            "{} come before {first} and {} after {last}",
            duration(c.before_first),
            duration(c.after_last)
        ),
        (true, false) => format!("{} come before {first}", duration(c.before_first)),
        (false, _) => format!("{} come after {last_alone}", duration(c.after_last)),
    };
    let mut read: Vec<String> = Vec::new();
    for check in &c.checks_affected {
        // Two rows of one metric are read alike.
        let text = read_as(&check.metric);
        if !read.contains(&text) {
            read.push(text);
        }
    }
    let with = if read.is_empty() {
        String::new()
    } else {
        format!("with {}", and_list(&read))
    };
    let whole = duration(c.time_compared);
    let left = if without > 0 { "left" } else { "compared" };
    let _ = if c.periods_left_out.is_empty() {
        let with = if with.is_empty() {
            with
        } else {
            format!(", {with}")
        };
        write!(text, " Of the {whole} {left}, {edges}{with}.")
    } else {
        // One reading has no time between two.
        let than = if single {
            ",".to_owned()
        } else {
            format!(
                ". That is more than twice the longest time between two readings, {},",
                duration(c.longest_between)
            )
        };
        write!(
            text,
            " Of the {whole} {left}, {edges}{than} so {}.{}",
            left_out(document, c, periods),
            still_read(document, c, &with, &duration),
        )
    };
    Some(text)
}

/// The periods left out because the file stops, or starts, in the middle of them.
fn left_out(document: &ComparisonDocument, c: &Coverage, periods: (&str, &str)) -> String {
    let n = c.periods_left_out.len();
    let total = to_usize(c.periods_compared);
    let is = if n == 1 { "is" } else { "are" };
    let which = if total == 1 {
        format!("the {}", periods.0)
    } else if c.periods_without_readings.is_empty() {
        format!("{n} of the {}", count(total, periods.0, periods.1))
    } else {
        format!("{} more", count(n, periods.0, periods.1))
    };
    // Counters and reported figures have their own rule, and keep the period.
    let whose = if document
        .checks
        .iter()
        .all(|e| matches!(e.data.kind.as_str(), "events" | "held"))
    {
        ""
    } else {
        " for the values read from single events and states"
    };
    format!("{which} {is} left out{whose}")
}

/// When one end of the readings leaves a period out and the other end is short but by
/// less, the sentence about the other end: that time is still read.
fn still_read(
    document: &ComparisonDocument,
    c: &Coverage,
    with: &str,
    duration: &dyn Fn(f64) -> String,
) -> String {
    let short = |edge: f64| edge > c.longest_between && edge <= 2.0 * c.longest_between;
    let mut having = document
        .periods
        .iter()
        .map(|p| p.index)
        .filter(|i| !c.periods_without_readings.contains(i));
    let kept = |period: Option<u32>| period.is_some_and(|i| !c.periods_left_out.contains(&i));
    let (first, last) = (having.next(), having.next_back());
    if short(c.before_first) && kept(first) {
        format!(
            " The {} before the first reading are compared {with}.",
            duration(c.before_first)
        )
    } else if short(c.after_last) && kept(last) {
        format!(
            " The {} after the last reading are compared {with}.",
            duration(c.after_last)
        )
    } else {
        String::new()
    }
}

/// What a value reads where there is no reading, in plain words.
fn read_as(metric: &str) -> String {
    let (kind, place) = kind_and_place(metric);
    match kind {
        "throughput" => format!("no parts counted at {place}"),
        "lead_time" => format!("no parts timed at {place}"),
        "state_shares" => format!("{place}'s state kept as last read"),
        "wip" => format!("the parts inside {place} kept as last read"),
        "stops" | "stop_length" => format!("no stops counted at {place}"),
        _ => format!("{metric} read as no change"),
    }
}

/// `a`, `a and b`, `a, b and c`.
fn and_list(items: &[String]) -> String {
    match items.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        Some((last, _)) => last.clone(),
        None => String::new(),
    }
}

/// An instant, RFC 3339, as `2026-03-02 06:00`: to the minute.
fn instant(t: &str) -> String {
    match (t.get(..10), t.get(11..16)) {
        (Some(date), Some(time)) => format!("{date} {time}"),
        _ => t.to_owned(),
    }
}

/// Two instants, RFC 3339, as `2026-03-02 06:00 to 06:02`: to the minute, the date of
/// the second left out when it is the first's, and seconds kept when both are in one
/// minute, so the two never print the same unless they are.
fn span(from: &str, to: &str) -> String {
    let parts = |t: &str| -> Option<(String, String, String)> {
        Some((
            t.get(..10)?.to_owned(),
            t.get(11..16)?.to_owned(),
            t.get(11..19)?.to_owned(),
        ))
    };
    let (Some(a), Some(b)) = (parts(from), parts(to)) else {
        return format!("{from} to {to}");
    };
    let (a_time, b_time) = if a.1 == b.1 && a.0 == b.0 {
        (a.2, b.2)
    } else {
        (a.1, b.1)
    };
    if a.0 == b.0 {
        format!("{} {a_time} to {b_time}", a.0)
    } else {
        format!("{} {a_time} to {} {b_time}", a.0, b.0)
    }
}

/// A count of the document as a count of values.
fn to_usize(n: u32) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// The kind of a metric and what it is of: `throughput(sink)` is (`throughput`,
/// `sink`), `wip()` (`wip`, `line`).
fn kind_and_place(metric: &str) -> (&str, &str) {
    match metric.split_once('(') {
        Some((kind, rest)) => {
            let place = rest.trim_end_matches(')');
            (kind, if place.is_empty() { "line" } else { place })
        }
        None => (metric, "line"),
    }
}

/// What a value is, in plain words: a state share's states, or the metric's words; a
/// metric without words is named as the document names it.
fn what(entry: &CheckEntry) -> String {
    let (kind, _) = kind_and_place(&entry.metric);
    if kind == "state_shares" {
        return match &entry.row.states {
            Some(states) => states
                .iter()
                .map(|s| words::state(s))
                .collect::<Vec<_>>()
                .join(" or "),
            None => row_text(&entry.row).trim_start().to_owned(),
        };
    }
    let row = entry
        .row
        .statistic
        .as_deref()
        .or(entry.row.factor.as_deref());
    let order = entry.row.label.as_deref();
    let order = order.and_then(|label| label.strip_prefix("order="));
    if let Some(words) = words::orders(kind, order, row) {
        return words;
    }
    let class = entry.row.label.as_ref();
    let class = class.map_or_else(String::new, |label| match label.strip_prefix("stop=") {
        Some(stop) => format!(": {stop}"),
        None => format!(" [{label}]"),
    });
    words::metric(kind, row).map_or_else(
        || {
            let named = format!("{}{}", entry.metric, row_text(&entry.row));
            if entry.unit.per_second().is_some() {
                format!("{named}, per hour")
            } else {
                named
            }
        },
        |words| format!("{words}{class}"),
    )
}

/// What a value is, as [`what`] says it, and, when another check asks for the same
/// value of other data, what in its data differs: `parts per hour (data: Line 2)`.
fn named(entry: &CheckEntry, checks: &[CheckEntry]) -> String {
    let what = what(entry);
    match data_apart(entry, checks) {
        Some(data) => format!("{what} (data: {data})"),
        None => what,
    }
}

/// The parts of `entry`'s data (entity, signal, kind) in which another check of the
/// same metric and row differs; `None` when no other check asks for that value.
fn data_apart(entry: &CheckEntry, checks: &[CheckEntry]) -> Option<String> {
    let d = &entry.data;
    let others: Vec<_> = checks
        .iter()
        .filter(|o| o.metric == entry.metric && o.row == entry.row && o.data != *d)
        .map(|o| &o.data)
        .collect();
    if others.is_empty() {
        return None;
    }
    let parts: Vec<&str> = [
        (
            others.iter().any(|o| o.entity != d.entity),
            d.entity.as_str(),
        ),
        (
            others
                .iter()
                .any(|o| (&o.signal, &o.signals) != (&d.signal, &d.signals)),
            d.signal.as_str(),
        ),
        (others.iter().any(|o| o.kind != d.kind), d.kind.as_str()),
    ]
    .into_iter()
    .filter_map(|(differs, part)| differs.then_some(part))
    .collect();
    Some(parts.join(" "))
}

/// Whether the gap itself is at or beyond the threshold, where more data could never
/// show the value within it, only that it does not match: the same boundary as the
/// advice of `--details` ([`compare_advice::more_data`]).
fn gap_at_threshold(entry: &CheckEntry) -> bool {
    entry
        .gap
        .as_ref()
        .zip(entry.threshold.value)
        .is_some_and(|(g, threshold)| threshold - g.value.abs() <= 0.0)
}

/// Whether only more periods would give `entry` a spread to judge by, since the model
/// draws no random numbers.
fn only_periods(entry: &CheckEntry) -> bool {
    entry.reason.as_deref() == Some("no_spread")
        && entry
            .next_step
            .as_ref()
            .is_some_and(|step| step.needs == ["more_periods"])
}

/// What the next step of `entry` says better than its reason: what does not match between
/// the data and the check, or, of an order, that the run ends too early or never varies.
fn mismatch(entry: &CheckEntry) -> Option<&str> {
    let needs = &entry.next_step.as_ref()?.needs;
    needs.iter().map(String::as_str).find(|need| {
        need.starts_with("matching_")
            || [compare_advice::LONGER_RUN, compare_advice::VARYING_TIMES].contains(need)
    })
}

/// The cells of a value's row: where, what, the model's value, the measured value,
/// and a remark: why it was not checked, or, for a value that cannot tell yet, which
/// data are too few, or that its gap is at or over the threshold. On a row that does not match, the two values
/// keep the digits that tell them apart.
fn cells(entry: &CheckEntry, checks: &[CheckEntry]) -> [String; 5] {
    let (_, place) = kind_and_place(&entry.metric);
    let verdict = verdict(entry);
    let why = match verdict {
        // Every seed gives the same answer there.
        Verdict::CouldNotCheck if only_periods(entry) => {
            "no spread to judge by: compare more periods".to_owned()
        }
        Verdict::CouldNotCheck
            if entry.measured.value.is_some()
                && let Some((finished @ 1.., runs)) = compare_advice::runs_that_finish(entry)
                && entry.reason.as_deref() == Some("undefined_in_run") =>
        {
            format!("finished in only {finished} of {runs} runs before the end")
        }
        Verdict::CouldNotCheck if let Some(need) = mismatch(entry) => {
            words::not_checked(need).to_owned()
        }
        Verdict::CouldNotCheck
            if compare_advice::is_of_an_order(entry)
                && entry.reason.as_deref() == Some("no_spread") =>
        {
            "no spread to judge by: run more seeds".to_owned()
        }
        Verdict::CouldNotCheck => {
            words::not_checked(entry.reason.as_deref().unwrap_or("no interval")).to_owned()
        }
        Verdict::CannotTellYet if !not_shown(entry) => {
            words::not_checked(entry.reason.as_deref().unwrap_or_default()).to_owned()
        }
        Verdict::CannotTellYet if gap_at_threshold(entry) => "gap over the threshold".to_owned(),
        Verdict::CannotTellYet | Verdict::DoesNotMatch | Verdict::Matches => String::new(),
    };
    let (model, measured) = match verdict {
        Verdict::DoesNotMatch => apart(entry),
        Verdict::CouldNotCheck | Verdict::CannotTellYet | Verdict::Matches => sides(entry),
    };
    [
        place.to_owned(),
        named(entry, checks),
        format!("model {model}"),
        format!("measured {measured}"),
        why,
    ]
}

/// The model's and the measured value, rounded for a person (ADR-0049 §3). The measured
/// one is a fact its reader knows, such as 15 stops a week, so it keeps two digits at least,
/// however much it varies. The model's has the same places, so that the two can be compared,
/// or its own where the data have no interval or are zero; of it, too, two digits are kept.
fn sides(entry: &CheckEntry) -> (String, String) {
    let unit = &entry.unit;
    let (simulated, measured) = (&entry.simulated, &entry.measured);
    // A share is in whole percent, whatever its interval.
    if reads(unit) == Reads::Share {
        return (value(unit, simulated, None), value(unit, measured, None));
    }
    let by_error = |side: &SideEntry| first_digit(half_width(&side.accuracy)? * scale(unit));
    let kept =
        |side: &SideEntry, places: Option<i32>| places_kept(side.value? * scale(unit), places?);
    let of_data = kept(measured, by_error(measured));
    let of_model = kept(simulated, of_data.or_else(|| by_error(simulated)));
    (
        value(unit, simulated, of_model),
        value(unit, measured, of_data),
    )
}

/// The model's and the measured value of a value that does not match: as rounded for a
/// person, or, where that prints them the same (a threshold under the rounding, such
/// as a fraction of a percent), with the places that first tell them apart.
fn apart(entry: &CheckEntry) -> (String, String) {
    let unit = &entry.unit;
    let print = |places| {
        (
            value(unit, &entry.simulated, Some(places)),
            value(unit, &entry.measured, Some(places)),
        )
    };
    let plain = sides(entry);
    if plain.0 != plain.1 {
        return plain;
    }
    let (Some(a), Some(b)) = (entry.simulated.value, entry.measured.value) else {
        return plain;
    };
    let Some(first) = first_digit((a - b) * scale(unit)) else {
        return plain;
    };
    (first..=MAX_DECIMALS)
        .map(print)
        .find(|(model, measured)| model != measured)
        .unwrap_or(plain)
}

/// A side's value in the units people use, rounded to the digits its interval allows
/// (ADR-0049 §3): a share in percent, a time in minutes and seconds, a rate per hour.
/// With `places`, to that many decimal places of the unit printed instead.
fn value(unit: &MetricUnit, side: &SideEntry, places: Option<i32>) -> String {
    let Some(x) = side.value else {
        return NONE.to_owned();
    };
    let hw = half_width(&side.accuracy);
    let number =
        |x: f64, hw: Option<f64>| places.map_or_else(|| rounded(x, hw), |p| to_places(x, p));
    match reads(unit) {
        Reads::Share => places.map_or_else(|| percent_rounded(x), |p| percent_places(x, p)),
        Reads::Time => match SimDuration::from_secs_f64(x) {
            Ok(time) => places.map_or_else(
                || duration_rounded(time, hw.and_then(|h| SimDuration::from_secs_f64(h).ok())),
                |p| duration_places(time, p),
            ),
            Err(_) => format!("{} s", number(x, hw)),
        },
        Reads::Number => number(x, hw),
        Reads::Rate => number(x * 3600.0, hw.map(|h| h * 3600.0)),
        Reads::Named(unit) => format!("{} {unit}", number(x, hw)),
    }
}

/// The width of each column but the last, over every row.
fn widths<'a>(rows: impl Iterator<Item = &'a [String; 5]>) -> [usize; 4] {
    let mut widths = [0; 4];
    for cells in rows {
        for (width, cell) in widths.iter_mut().zip(cells) {
            *width = (*width).max(cell.chars().count());
        }
    }
    widths
}

/// One row, its columns aligned, without trailing spaces.
fn row(cells: &[String; 5], widths: &[usize; 4]) -> String {
    let mut line = String::from("  ");
    for (cell, width) in cells.iter().zip(widths) {
        line.push_str(cell);
        for _ in cell.chars().count()..*width {
            line.push(' ');
        }
        line.push_str("   ");
    }
    line.push_str(&cells[4]);
    let mut line = line.trim_end().to_owned();
    line.push('\n');
    line
}

/// The notes a person needs to read the values: an ideal time taken from the model's
/// own mean, each warning of the comparison in plain words, how much data was not
/// used, and what more data would do for the values that cannot tell yet.
pub(super) fn notes(document: &ComparisonDocument) -> Vec<String> {
    let mut notes = Vec::new();
    let mut ideal: Vec<&str> = Vec::new();
    for entry in &document.checks {
        let stated = entry
            .simulated
            .accuracy
            .iter()
            .any(|a| matches!(a.kind, AccuracyKind::IdealTimeNotStated { .. }));
        let (_, place) = kind_and_place(&entry.metric);
        if stated && !ideal.contains(&place) {
            ideal.push(place);
        }
    }
    for place in ideal {
        notes.push(format!(
            "No ideal cycle time is stated for {place}, so its performance is measured against its own average time: about 100 % by construction, with no speed losses counted. State `ideal_cycle_time` to count them."
        ));
    }
    for warning in &document.warnings {
        if let Some(note) = warning_note(&document.checks, warning) {
            push_new(&mut notes, note);
        }
    }
    let o = &document.against.observations;
    // The rows of the periods that a fit leaves out are no surprise.
    let other_part = ["fitted_period", "held_out_period"];
    let other_part = document
        .unused
        .iter()
        .filter(|group| other_part.contains(&group.reason.as_str()));
    let unused = o.unused - other_part.map(|group| group.count).sum::<u64>();
    if unused > 0 {
        notes.push(format!(
            "{unused} of {} rows of the data were not used.",
            o.rows
        ));
    }
    let few = document
        .checks
        .iter()
        .filter(|e| e.reason.as_deref() == Some(TOO_FEW_READINGS))
        .count();
    if few > 0 {
        notes.push(format!(
            "The periods compared hold only {} of events and states, too few to judge the values read from them: at least {FEWEST_READINGS} are needed.",
            count(
                usize::try_from(o.readings.unwrap_or_default()).unwrap_or(usize::MAX),
                "reading",
                "readings"
            )
        ));
    }
    notes.extend(finished_in_part(document));
    let few_runs = document.checks.iter().filter(|e| {
        e.measured.value.is_some()
            && e.reason.as_deref() == Some("undefined_in_run")
            && compare_advice::runs_that_finish(e).is_some()
    });
    if few_runs.count() > 0 {
        notes.push("To check the orders that few runs finish, let the model run longer (`experiment.horizon`).".to_owned());
    }
    // More data cannot decide the time of an order, which is finished once.
    let (orders, others): (Vec<&CheckEntry>, Vec<&CheckEntry>) =
        untold(document).partition(|e| compare_advice::is_of_an_order(e));
    let (more_runs, own_spread): (Vec<&CheckEntry>, Vec<&CheckEntry>) =
        orders.into_iter().partition(|e| e.next_step.is_some());
    if !more_runs.is_empty() {
        notes.push(format!(
            "More seeds would say better how much the model's times of {} vary; they may not decide {}.",
            count(more_runs.len(), "order", "orders"),
            if more_runs.len() == 1 { "it" } else { "them" },
        ));
    }
    if !own_spread.is_empty() {
        notes.push(format!(
            "More data would not decide {} under \"can't tell yet\": the model's own time varies from run to run by more than the threshold allows.",
            count(own_spread.len(), "order", "orders")
        ));
    }
    let cannot_tell = others.len();
    if cannot_tell > 0 {
        notes.push(format!(
            "More data would decide the \"can't tell yet\" {}.",
            if cannot_tell == 1 { "line" } else { "lines" }
        ));
    }
    notes
}

/// The judged orders that some runs do not finish, whose times are those of the others.
fn finished_in_part(document: &ComparisonDocument) -> Option<String> {
    let checks = document.checks.iter();
    let judged = checks.filter(|e| verdict(e) != Verdict::CouldNotCheck);
    let part: Vec<String> = judged
        .filter_map(|e| {
            let (finished, runs) = compare_advice::runs_that_finish(e)?;
            let order = e.row.label.as_deref()?.split_once('=')?.1;
            (finished < runs).then(|| format!("{order} ({finished} of {runs})"))
        })
        .collect();
    (!part.is_empty()).then(|| {
        format!(
            "Not every run finishes {} before the end; the model's time is that of the runs that do: {}.",
            count(part.len(), "order", "orders"),
            first_names(&part)
        )
    })
}

fn push_new(list: &mut Vec<String>, note: String) {
    if !list.contains(&note) {
        list.push(note);
    }
}

/// A warning in plain words; none for `compare.not_shown_within`, whose values the
/// view prints under "can't tell yet". A warning this build does not know, or whose
/// value it cannot tell, is its message, without references.
fn warning_note(checks: &[CheckEntry], warning: &Diagnostic) -> Option<String> {
    let note = match warning.type_name.as_str() {
        NOT_SHOWN_WITHIN => return None,
        BEYOND_READINGS if warning.coverage.is_some() => return None,
        VARIES_MORE => named_check(checks, warning, true)
            .zip(warning.found.as_deref().and_then(varies_cause))
            .map(|(e, cause)| {
                let (_, place) = kind_and_place(&e.metric);
                format!("{place}, {}: {cause}.", named(e, checks))
            }),
        UNEQUAL_TOTALS => named_check(checks, warning, false).map(|e| unequal_totals(e, warning)),
        REASON_WITHOUT_ROWS => Some(sentence(&warning.message)),
        kind if ONE_SIDE_ONLY.contains(&kind) => Some(sentence(&warning.message)),
        _ => None,
    };
    Some(note.unwrap_or_else(|| without_references(&warning.message)))
}

/// `message` with a capital letter and a full stop.
fn sentence(message: &str) -> String {
    let mut chars = message.chars();
    let first = chars.next().map(char::to_uppercase);
    let start: String = first.into_iter().flatten().collect();
    format!("{start}{}.", chars.as_str())
}

/// The value `warning` names in its `check`: by metric and data, and by `row` too when
/// the warning is about one row.
fn named_check<'a>(
    checks: &'a [CheckEntry],
    warning: &Diagnostic,
    row: bool,
) -> Option<&'a CheckEntry> {
    let of = warning.check.as_ref()?;
    checks
        .iter()
        .find(|e| e.metric == of.metric && e.data == of.data && (!row || e.row == of.row))
}

/// What a `compare.measured_varies_more` says, in plain words, from what fired (its
/// `found`): the model holds the value constant; its shifts do not vary; the plant's
/// shifts vary more; they run in longer stretches; or the last two together.
fn varies_cause(found: &str) -> Option<String> {
    const MISSING: &str =
        "the model may be missing something that varies, such as a product mix or a stop";
    if found.starts_with(FOUND_CONSTANT) {
        return Some(format!(
            "the model holds this value the same in every run while the plant's shifts vary, so it is judged on the plant's spread alone; {MISSING}"
        ));
    }
    if found.ends_with(FOUND_FLAT) {
        return Some(format!(
            "the model's shifts do not vary within a run while the plant's do; {MISSING}"
        ));
    }
    let mut causes = Vec::new();
    if found.contains(FOUND_RATIO) {
        causes.push(format!(
            "the plant's shifts vary more than the model's, so {MISSING}"
        ));
    }
    if found.contains(FOUND_RUNS) {
        causes.push(
            "the plant's shifts run in longer stretches than the model's, as in campaigns, so the interval may be too narrow and the verdict surer than the data allow"
                .to_owned(),
        );
    }
    (!causes.is_empty()).then(|| causes.join("; also, "))
}

/// A `compare.unequal_totals` in plain words: what differs, that the stated error rate
/// does not cover it, and the fix.
fn unequal_totals(entry: &CheckEntry, warning: &Diagnostic) -> String {
    let (_, place) = kind_and_place(&entry.metric);
    // `found` names the model's states first: "`off` (12 %) named by no code".
    let fix = match warning.found.as_deref().and_then(|f| f.split('`').nth(1)) {
        Some(state) => format!(
            "If an ignored code is the plant's record of `{state}` ({}), map it under `states` instead.",
            words::state(state)
        ),
        None => "If an ignored code is the plant's record of a model state, map it under `states` instead.".to_owned(),
    };
    format!(
        "{place}: the data leave out the time of the codes under `ignore_codes`, while the model counts it, so its shares are compared over different totals, which the stated error rate does not cover. {fix}"
    )
}

/// The technical lines (`--details`): what was compared, each value with its metric's
/// name, the values in the document's units, the gap with its interval, the verdict
/// and, for a value that cannot tell yet, what more data would do; the codes zero on
/// both sides; the rows used and not used; the warnings the plain notes reword; and
/// what the verdicts assume.
fn details(document: &ComparisonDocument) -> String {
    let mut text = String::new();
    let periods = compare_advice::periods_word(document);
    let _ = writeln!(
        text,
        "compared {} ({}) with {} rows over {} {periods}",
        document.compared.id,
        count(to_usize(document.compared.replications), "run", "runs"),
        document.against.observations.rows,
        document.periods.len()
    );
    if let Some(score) = document.score {
        let _ = writeln!(
            text,
            "score {}: how large the gaps are on the whole, in standard errors of both sides; about 1 is what chance alone makes",
            number_plain(score)
        );
    }
    let mut zeros: Vec<(String, usize)> = Vec::new();
    let seeds = SeedsRun::of_document(document);
    for (i, entry) in document.checks.iter().enumerate() {
        if zero_on_both_sides(entry) {
            // `3 (down)`, or `6, 8 (off)` for a row of several codes (ADR-0046).
            let row = row_text(&entry.row);
            let row = row.trim_start();
            let codes = entry.row.codes.as_ref().map_or(1, Vec::len);
            zeros.push((
                row.strip_prefix("codes ")
                    .or_else(|| row.strip_prefix("code "))
                    .unwrap_or(row)
                    .to_owned(),
                codes,
            ));
            flush_zeros(&mut text, &mut zeros, document.checks.get(i + 1), entry);
            continue;
        }
        let readings = document.against.observations.readings;
        text.push_str(&detail_line(entry, &document.checks, seeds, readings));
        flush_zeros(&mut text, &mut zeros, document.checks.get(i + 1), entry);
    }
    let o = &document.against.observations;
    let _ = writeln!(
        text,
        "rows: {} used, {} unused of {}",
        o.used, o.unused, o.rows
    );
    for group in &document.unused {
        let _ = writeln!(
            text,
            "  {} rows {}: {} {} (rows {} to {}){}",
            group.count,
            group.reason,
            group.entity,
            group.signal,
            group.first_row,
            group.last_row,
            group
                .label
                .as_ref()
                .map_or_else(String::new, |l| format!(", {l}"))
        );
    }
    let reworded: Vec<&Diagnostic> = document
        .warnings
        .iter()
        .filter(|w| w.type_name != NOT_SHOWN_WITHIN)
        .collect();
    if !reworded.is_empty() {
        let _ = writeln!(text, "warnings:");
        for warning in reworded {
            let _ = writeln!(text, "  - {}", without_references(&warning.message));
        }
    }
    if !document.error_rate.assumes.is_empty() {
        let _ = writeln!(text, "assumes:");
        for assumption in &document.error_rate.assumes {
            let _ = writeln!(text, "  - {}", without_references(assumption));
        }
    }
    // Shown, not judged (ADR-0037 §10): in the JSON document, not here.
    if document.checks.iter().any(|e| e.per_shift.is_some()) {
        let _ = writeln!(
            text,
            "each value per shift: with --format json, in checks[].per_shift"
        );
    }
    text
}

/// One value's technical line: its metric's name and row, both values in the
/// document's unit, the gap with its interval, and the verdict with its reason;
/// `seeds` is how the compared result ran them, `readings` what the data hold.
fn detail_line(
    entry: &CheckEntry,
    checks: &[CheckEntry],
    seeds: SeedsRun,
    readings: Option<u64>,
) -> String {
    let number = |v: Option<f64>| v.map_or_else(|| "undefined".to_owned(), fixed);
    let threshold = threshold_text(&entry.threshold, &entry.unit);
    let said = match verdict(entry) {
        Verdict::Matches => format!("matches: shown within {threshold}"),
        Verdict::CannotTellYet if !not_shown(entry) => format!(
            "can't tell yet: {}",
            compare_advice::too_little(entry, readings)
        ),
        Verdict::CannotTellYet => format!(
            "can't tell yet: {}; {}",
            compare_advice::not_shown(entry, &threshold),
            compare_advice::more_data(entry, seeds).text
        ),
        Verdict::DoesNotMatch => format!("doesn't match: beyond {threshold}"),
        Verdict::CouldNotCheck => format!(
            "couldn't check: {}",
            entry.reason.as_deref().unwrap_or("no interval")
        ),
    };
    let gap = entry.gap.as_ref().map_or_else(String::new, |g| {
        g.half_width.map_or_else(
            || format!(", gap {}", fixed(g.value)),
            |h| format!(", gap {} ± {}", fixed(g.value), fixed(h)),
        )
    });
    let score = entry
        .score
        .map_or_else(String::new, |s| format!(", score {}", number_plain(s)));
    let data = data_apart(entry, checks).map_or_else(String::new, |d| format!(" (data: {d})"));
    format!(
        "  {}{}{data}: model {}, measured {} {}{gap}{score}: {said}\n",
        entry.metric,
        row_text(&entry.row),
        number(entry.simulated.value),
        number(entry.measured.value),
        entry.unit
    )
}

/// Whether `entry` is a share whose simulated and measured values are both exactly
/// zero, and which agrees: a state neither side was ever in.
fn zero_on_both_sides(entry: &CheckEntry) -> bool {
    entry.row.code.is_some()
        && entry.verdict == "agrees"
        && entry.simulated.value == Some(0.0)
        && entry.measured.value == Some(0.0)
}

/// Whether `next`, the value after `entry`, belongs to the same check: the same metric
/// and data, and a later code. Two checks of one metric each get their own line.
fn same_check(entry: &CheckEntry, next: &CheckEntry) -> bool {
    next.metric == entry.metric
        && next.data == entry.data
        && matches!((entry.row.code, next.row.code), (Some(a), Some(b)) if b > a)
}

/// Writes the codes collected in `zeros` as one line, once `entry` is the last value
/// of its check (`next` is of another check, or there is none).
fn flush_zeros(
    text: &mut String,
    zeros: &mut Vec<(String, usize)>,
    next: Option<&CheckEntry>,
    entry: &CheckEntry,
) {
    if zeros.is_empty() || next.is_some_and(|n| same_check(entry, n)) {
        return;
    }
    let codes: usize = zeros.iter().map(|(_, n)| n).sum();
    let (word, verb) = if codes == 1 {
        ("code", "is")
    } else {
        ("codes", "are")
    };
    // A row of several codes has commas of its own: then rows are kept apart by `; `.
    let several = zeros.iter().any(|(_, n)| *n > 1);
    let rows: Vec<&str> = zeros.iter().map(|(row, _)| row.as_str()).collect();
    let _ = writeln!(
        text,
        "  {}: {word} {} {verb} 0 on both sides",
        entry.metric,
        rows.join(if several { "; " } else { ", " })
    );
    zeros.clear();
}

#[cfg(test)]
mod tests {
    use super::{
        and_list, apart, beyond_readings, cells, comparison, detail_line, kind_and_place, read_as,
        row, sides, span, warning_note,
    };
    use crate::compare::{FOUND_CONSTANT, FOUND_FLAT, FOUND_RATIO, FOUND_RUNS};
    use crate::compare_advice::{self, SeedsRun};
    use crate::comparison::{CheckEntry, DataEntry, Gap, RowEntry, SideEntry, ThresholdEntry};
    use crate::comparison::{
        CheckRef, ComparisonDocument, Coverage, CoverageCheck, CoverageWanted,
    };
    use crate::diagnostic::Diagnostic;
    use crate::result::{Accuracy, AccuracyKind, SamplingInterval};
    use crate::text::Detail;

    fn side(value: f64) -> SideEntry {
        SideEntry {
            value: Some(value),
            values: vec![Some(value)],
            accuracy: vec![],
            undefined: None,
            ignored: None,
        }
    }

    /// A value of `metric` in `unit`, judged `verdict` against a threshold of
    /// `threshold`, its gap's interval ± 0.01 in the unit.
    fn entry(
        metric: &str,
        unit: &str,
        (model, measured): (f64, f64),
        threshold: f64,
        verdict: &str,
    ) -> CheckEntry {
        CheckEntry {
            metric: metric.into(),
            data: DataEntry {
                entity: "Line".into(),
                signal: "good".into(),
                signals: None,
                kind: "counter".into(),
            },
            row: RowEntry {
                statistic: None,
                factor: None,
                label: None,
                code: None,
                codes: None,
                states: None,
            },
            unit: unit.into(),
            simulated: side(model),
            measured: side(measured),
            gap: Some(Gap {
                value: model - measured,
                lower: Some(model - measured - 0.01),
                upper: Some(model - measured + 0.01),
                half_width: Some(0.01),
                level: Some(0.99),
                degrees_of_freedom: Some(9),
                method: Some("welch".into()),
                spread_ratio: None,
            }),
            threshold: ThresholdEntry {
                relative: None,
                absolute: Some(threshold),
                value: Some(threshold),
            },
            over: None,
            verdict: verdict.into(),
            reason: (verdict == "cannot_tell_yet").then(|| "not_shown_within".into()),
            score: None,
            gap_beyond_threshold: Some((model - measured).abs() > threshold),
            differs_beyond: None,
            next_step: None,
            per_shift: None,
        }
    }

    /// `warning`, about the value `e` of the first check.
    fn about(e: &CheckEntry, mut warning: Diagnostic) -> Diagnostic {
        warning.check = Some(CheckRef {
            index: 0,
            metric: e.metric.clone(),
            row: e.row.clone(),
            data: e.data.clone(),
        });
        warning
    }

    fn rate() -> CheckEntry {
        entry(
            "throughput(sink)",
            "items/s",
            (0.0148, 0.0149),
            0.001,
            "agrees",
        )
    }

    #[test]
    fn a_metric_names_its_place() {
        assert_eq!(kind_and_place("throughput(sink)"), ("throughput", "sink"));
        assert_eq!(kind_and_place("wip()"), ("wip", "line"));
        assert_eq!(kind_and_place("items_alive"), ("items_alive", "line"));
    }

    #[test]
    fn a_row_has_no_trailing_spaces() {
        let cells = [
            "weld".to_owned(),
            "working".to_owned(),
            "model 68 %".to_owned(),
            "measured 82 %".to_owned(),
            String::new(),
        ];
        assert_eq!(
            row(&cells, &[4, 17, 10, 13]),
            "  weld   working             model 68 %   measured 82 %\n"
        );
    }

    /// `compare.measured_varies_more` fires for one of four causes, or for two at once;
    /// its plain note names the ones that fired (review of #174).
    #[test]
    fn the_varies_more_note_names_what_fired() {
        let checks = [rate()];
        let note = |found: String| {
            let warning = Diagnostic::warning(
                "compare.measured_varies_more",
                "throughput(sink): the measured shifts … (ADR-0042 §3)",
            )
            .found(found);
            warning_note(&checks, &about(&checks[0], warning)).unwrap()
        };
        let missing =
            "the model may be missing something that varies, such as a product mix or a stop";
        let longer = "the plant's shifts run in longer stretches than the model's, as in campaigns, so the interval may be too narrow and the verdict surer than the data allow";
        assert_eq!(
            note(format!("{FOUND_RATIO} 3.20")),
            format!(
                "sink, parts per hour: the plant's shifts vary more than the model's, so {missing}."
            )
        );
        assert_eq!(
            note(format!("{FOUND_RUNS} 0.62 against 0.05")),
            format!("sink, parts per hour: {longer}.")
        );
        assert_eq!(
            note(format!(
                "{FOUND_RATIO} 3.20; {FOUND_RUNS} 0.62 against 0.05"
            )),
            format!(
                "sink, parts per hour: the plant's shifts vary more than the model's, so {missing}; also, {longer}."
            )
        );
        assert_eq!(
            note(format!(
                "{FOUND_CONSTANT} against a measured spread of 0.001 items/s per shift"
            )),
            format!(
                "sink, parts per hour: the model holds this value the same in every run while the plant's shifts vary, so it is judged on the plant's spread alone; {missing}."
            )
        );
        assert_eq!(
            note(format!(
                "a measured spread of 0.001 items/s per shift, {FOUND_FLAT}"
            )),
            format!(
                "sink, parts per hour: the model's shifts do not vary within a run while the plant's do; {missing}."
            )
        );
        // A cause this build does not know: the message, without its reference.
        assert_eq!(
            note("something new".to_owned()),
            "throughput(sink): the measured shifts …"
        );
    }

    /// `compare.unequal_totals` says that the stated error rate does not cover the
    /// shares, and the fix.
    #[test]
    fn the_unequal_totals_note_says_what_it_costs_and_the_fix() {
        let mut shares = entry(
            "state_shares(weld)",
            "share",
            (0.68, 0.82),
            0.05,
            "cannot_tell_yet",
        );
        shares.row.code = Some(1);
        shares.row.states = Some(vec!["busy".into()]);
        let warning = Diagnostic::warning(
            "compare.unequal_totals",
            "state_shares(weld): the measured shares of weld leave out …",
        )
        .found("`off` (12 %) named by no code");
        assert_eq!(
            warning_note(std::slice::from_ref(&shares), &about(&shares, warning)).unwrap(),
            "weld: the data leave out the time of the codes under `ignore_codes`, while the model counts it, so its shares are compared over different totals, which the stated error rate does not cover. If an ignored code is the plant's record of `off` (planned time off), map it under `states` instead."
        );
    }

    /// A `compare.*` warning this build has no words for is said as its message,
    /// without references; `compare.not_shown_within` is said by the rows.
    #[test]
    fn an_unknown_comparison_warning_is_its_message() {
        let checks = [rate()];
        let unknown = Diagnostic::warning(
            "compare.something_new",
            "throughput(sink): something new (ADR-0099 §1)",
        );
        assert_eq!(
            warning_note(&checks, &unknown).as_deref(),
            Some("throughput(sink): something new")
        );
        let shown = Diagnostic::warning("compare.not_shown_within", "throughput(sink) agrees");
        assert_eq!(warning_note(&checks, &shown), None);
    }

    /// A value that does not match never prints the same on both sides: a threshold
    /// under the rounding gets the digits that tell the values apart (review of #174).
    #[test]
    fn a_row_that_does_not_match_never_prints_equal_values() {
        let differs = "differs";
        let share = entry(
            "state_shares(weld)",
            "share",
            (0.0904, 0.0886),
            0.001,
            differs,
        );
        assert_eq!(apart(&share), ("9.0 %".to_owned(), "8.9 %".to_owned()));
        let rate = entry(
            "throughput(sink)",
            "items/s",
            (0.014_76, 0.014_761),
            1e-7,
            differs,
        );
        assert_eq!(apart(&rate), ("53.136".to_owned(), "53.140".to_owned()));
        let time = entry("lead_time(sink)", "s", (220.41, 220.44), 0.001, differs);
        assert_eq!(
            apart(&time),
            ("3 min 40.41 s".to_owned(), "3 min 40.44 s".to_owned())
        );
        // Values that print apart keep the plain rounding.
        let wide = entry("state_shares(weld)", "share", (0.24, 0.09), 0.05, differs);
        assert_eq!(apart(&wide), ("24 %".to_owned(), "9 %".to_owned()));
        let cells = cells(&share, std::slice::from_ref(&share));
        assert_eq!(
            (cells[2].as_str(), cells[3].as_str()),
            ("model 9.0 %", "measured 8.9 %")
        );
    }

    /// What was measured keeps two digits however much it varies, since a planner knows it,
    /// and the model's value has the same places.
    #[test]
    fn a_measured_value_is_not_rounded_past_what_a_planner_knows() {
        let printed = |unit: &str, model: (f64, f64), measured: (f64, f64)| {
            let mut e = entry("stops(press)", unit, (model.0, measured.0), 0.1, "agrees");
            for (side, (mean, half_width)) in
                [(&mut e.simulated, model), (&mut e.measured, measured)]
            {
                if half_width > 0.0 {
                    side.accuracy = vec![Accuracy {
                        kind: AccuracyKind::Sampling(SamplingInterval {
                            mean,
                            half_width,
                            std_dev: half_width,
                            replications: 5,
                            level: 0.95,
                            stopping: None,
                        }),
                        target: None,
                        reached: None,
                    }];
                }
            }
            sides(&e)
        };
        for (unit, model, measured, said) in [
            // 15 stops a week, though weeks vary by ten and more, are not 20.
            ("stops", (16.4, 0.3), (15.0, 12.0), ("16 stops", "15 stops")),
            (
                "stops",
                (118.2, 40.0),
                (123.0, 110.0),
                ("120 stops", "120 stops"),
            ),
            (
                "stops",
                (16.4, 0.3),
                (1.5, 2.0),
                ("16.4 stops", "1.5 stops"),
            ),
            // Digits of the model are not lost beside a much larger number.
            (
                "stops",
                (3.2, 0.1),
                (250.0, 120.0),
                ("3.2 stops", "250 stops"),
            ),
            // One reading has no interval: it is as it was counted.
            ("stops", (23.4, 12.0), (15.0, 0.0), ("23 stops", "15 stops")),
            ("items/s", (0.0148, 0.0001), (0.0042, 0.004), ("53", "15")),
            (
                "s",
                (101.0, 2.0),
                (95.0, 31.0),
                ("1 min 41 s", "1 min 35 s"),
            ),
            ("share", (0.151, 0.001), (0.149, 0.2), ("15 %", "15 %")),
        ] {
            let (model, measured) = printed(unit, model, measured);
            assert_eq!((model.as_str(), measured.as_str()), said);
        }
    }

    /// The remark "gap over the threshold" and the advice of `--details` share one
    /// boundary: a gap equal to the threshold is at it, so more data could not show the
    /// value within it.
    #[test]
    fn the_remark_and_the_advice_agree_at_the_threshold() {
        let not_shown = "cannot_tell_yet";
        let at = entry("state_shares(weld)", "share", (0.75, 0.5), 0.25, not_shown);
        assert_eq!(at.gap.as_ref().map(|g| g.value.abs()), at.threshold.value);
        assert_eq!(
            cells(&at, std::slice::from_ref(&at))[4],
            "gap over the threshold"
        );
        assert!(
            compare_advice::more_data(&at, SeedsRun::List)
                .text
                .starts_with("more data would not show it within"),
        );
        let under = entry("state_shares(weld)", "share", (0.75, 0.51), 0.25, not_shown);
        assert_eq!(cells(&under, std::slice::from_ref(&under))[4], "");
        assert!(
            !compare_advice::more_data(&under, SeedsRun::List)
                .text
                .starts_with("more data would not show it within"),
        );
    }

    /// Two checks of one metric against other data are told apart by what differs in
    /// their data, in the rows and in the technical lines; a metric checked once is not.
    #[test]
    fn two_checks_of_one_metric_are_told_apart_by_their_data() {
        let mut other = rate();
        other.data.entity = "Line 2".into();
        let wip = entry("wip()", "items", (2.1, 2.3), 0.5, "agrees");
        let checks = [rate(), other, wip];
        let what: Vec<String> = checks
            .iter()
            .map(|e| cells(e, &checks)[1].clone())
            .collect();
        assert_eq!(
            what,
            [
                "parts per hour (data: Line)",
                "parts per hour (data: Line 2)",
                "parts inside"
            ]
        );
        assert!(
            detail_line(&checks[1], &checks, SeedsRun::List, None)
                .starts_with("  throughput(sink) (data: Line 2): "),
            "{}",
            detail_line(&checks[1], &checks, SeedsRun::List, None)
        );
        assert!(detail_line(&checks[2], &checks, SeedsRun::List, None).starts_with("  wip(): "));
    }

    /// The document of `rate()` alone, with `warnings` and `periods` periods of 8 h,
    /// a shift each if `shifts`.
    fn document(warnings: Vec<Diagnostic>, periods: u32, shifts: bool) -> ComparisonDocument {
        use taktsim_model::{Format, decode_str};
        let periods: Vec<String> = (0..periods)
            .map(|i| {
                let shift = if shifts { r#", "shift": "day""# } else { "" };
                format!(
                    r#"{{"index": {i}, "from": "2026-03-0{d}T06:00:00+01:00", "to": "2026-03-0{d}T14:00:00+01:00", "rows": 1{shift}}}"#,
                    d = i + 2
                )
            })
            .collect();
        let json = format!(
            r#"{{"format": "taktsim-comparison/2", "passed": true, "failed_because": [],
              "compared": {{"id": "exp-1", "complete": true, "stop_reason": "horizon", "replications": 10,
                "start": "2026-03-02T06:00:00+01:00", "horizon": "8h",
                "provenance": {{"engine": "taktsim-core", "engine_version": "0.1.0",
                  "package": "taktsim-components", "package_version": "0.1.0",
                  "model_hash": "H", "system_hash": "H", "platform": "x86_64-linux", "seeds": [1]}}}},
              "against": {{"observations": {{"rows": 3, "used": 3, "unused": 0, "sha256": "H",
                "source_offsets": []}}}},
              "checks_file": {{"sha256": "H"}}, "periods": [{}],
              "error_rate": {{"stated": 0.05, "judged": 1, "correction": "none", "assumes": []}},
              "checks": [],
              "counts": {{"agrees": 1, "cannot_tell_yet": 0, "differs": 0, "not_judged": 0}},
              "not_compared": [], "unused": [], "taktsim_version": "0.1.0"}}"#,
            periods.join(", ")
        )
        .replace("\"H\"", &format!("\"{}\"", "0".repeat(64)));
        let mut document: ComparisonDocument = decode_str(&json, Format::Json).unwrap();
        document.checks = vec![rate()];
        document.warnings = warnings;
        document
    }

    fn coverage(before: f64, after: f64, without: Vec<u32>, metrics: &[&str]) -> Coverage {
        Coverage {
            readings: 3,
            first: "2026-03-02T06:00:00+01:00".into(),
            last: "2026-03-02T06:02:23.656955302+01:00".into(),
            time_compared: 28_800.0,
            before_first: before,
            after_last: after,
            longest_between: 87.662_385_568,
            periods_compared: 5,
            periods_without_readings: without,
            periods_left_out: vec![],
            checks_affected: metrics
                .iter()
                .enumerate()
                .map(|(i, m)| CoverageCheck {
                    index: i as u64,
                    metric: (*m).into(),
                    data: DataEntry {
                        entity: "Line".into(),
                        signal: "good".into(),
                        signals: None,
                        kind: "events".into(),
                    },
                })
                .collect(),
            wanted: CoverageWanted {
                from: "2026-03-02T06:00:00+01:00".into(),
                to: "2026-03-06T14:00:00+01:00".into(),
            },
        }
    }

    fn warning(coverage: Coverage) -> Diagnostic {
        let mut w = Diagnostic::warning("compare.beyond_readings", "the readings run from …");
        w.coverage = Some(coverage);
        w
    }

    /// The four lines of the week (ADR-0051 §4): said once, after the answer and before
    /// the table, in plain words and rounded times; not again among the notes.
    #[test]
    fn readings_that_fall_short_are_said_once_after_the_answer() {
        let c = coverage(
            0.0,
            28_656.343_044_698,
            vec![1, 2, 3, 4],
            &["throughput(sink)", "state_shares(weld)"],
        );
        let statement = "The data cover only part of the time compared: their readings run from 2026-03-02 06:00 to 06:02, the comparison from 2026-03-02 06:00 to 2026-03-06 14:00. 4 of the 5 periods have no readings and are left out. Of the 8 h left, 7 h 58 min come after the last reading, with no parts counted at sink and weld's state kept as last read.";
        let document = document(vec![warning(c)], 5, false);
        assert_eq!(beyond_readings(&document).as_deref(), Some(statement));
        let text = comparison(&document, Detail::Plain);
        assert!(
            text.starts_with(&format!(
                "The model matches the data on the one value checked.\n\n{statement}\n\nMatches\n"
            )),
            "{text}"
        );
        assert_eq!(text.matches("cover only part").count(), 1, "{text}");
        assert_eq!(warning_note(&document.checks, &document.warnings[0]), None);
        // `--details` keeps the warning's own message among its technical lines.
        let full = comparison(&document, Detail::Full);
        assert!(
            full.contains("warnings:\n  - the readings run from …\n"),
            "{full}"
        );
        // Without the warning, nothing is said.
        assert_eq!(beyond_readings(&self::document(vec![], 5, false)), None);
    }

    /// Time before the first reading, both edges, every period with readings, and shifts.
    #[test]
    fn the_statement_says_each_edge_and_the_shifts() {
        let both = document(
            vec![warning(coverage(
                7_200.0,
                600.0,
                vec![],
                &["lead_time(sink)"],
            ))],
            5,
            true,
        );
        let text = beyond_readings(&both).unwrap();
        assert!(
            text.ends_with(" Of the 8 h compared, 2 h come before the first reading and 10 min after the last, with no parts timed at sink."),
            "{text}"
        );
        let before = document(
            vec![warning(coverage(
                7_200.0,
                0.0,
                vec![3],
                &["wip()", "oee(weld)"],
            ))],
            5,
            true,
        );
        let text = beyond_readings(&before).unwrap();
        assert!(
            text.contains(" 1 of the 5 shifts has no readings and is left out. Of the 8 h left, 2 h come before the first reading, with the parts inside line kept as last read and oee(weld) read as no change."),
            "{text}"
        );
    }

    /// One reading is said as one, not as a span from it to itself.
    #[test]
    fn a_single_reading_is_said_as_one() {
        let mut c = coverage(21_600.0, 7_200.0, vec![], &["throughput(sink)"]);
        c.last.clone_from(&c.first);
        let text = beyond_readings(&document(vec![warning(c)], 1, false)).unwrap();
        assert_eq!(
            text,
            "The data cover only part of the time compared: their only reading is at 2026-03-02 06:00; the comparison runs from 2026-03-02 06:00 to 2026-03-06 14:00. Of the 8 h compared, 6 h come before it and 2 h after it, with no parts counted at sink."
        );
    }

    /// A period the file stops in the middle of is said to be left out, not to be read as
    /// silence (ADR-0052 §2); the other end of the readings, short by less, is still read.
    #[test]
    fn a_period_left_out_is_said_as_left_out() {
        let mut c = coverage(
            0.0,
            28_656.0,
            vec![1, 2, 3, 4],
            &["throughput(sink)", "state_shares(weld)"],
        );
        c.periods_left_out = vec![0];
        let text = beyond_readings(&document(vec![warning(c.clone())], 5, false)).unwrap();
        assert!(
            text.ends_with(" 4 of the 5 periods have no readings and are left out. Of the 8 h left, 7 h 58 min come after the last reading. That is more than twice the longest time between two readings, 1 min 28 s, so 1 period more is left out for the values read from single events and states."),
            "{text}"
        );
        assert!(!text.contains("no parts counted"), "{text}");

        // One shift compared, and only events: without the counter of `rate()`, which
        // keeps the shift, there is no value it is not left out of.
        c.periods_compared = 1;
        c.periods_without_readings = vec![];
        let mut events = document(vec![warning(c.clone())], 1, true);
        events.checks[0].data.kind = "events".into();
        let text = beyond_readings(&events).unwrap();
        assert!(text.ends_with(", so the shift is left out."), "{text}");

        // Two hours before the first reading, over the longest silence but not twice it.
        c.periods_compared = 5;
        c.periods_left_out = vec![4];
        c.longest_between = 5_400.0;
        c.before_first = 7_200.0;
        let text = beyond_readings(&document(vec![warning(c)], 5, true)).unwrap();
        assert!(
            text.contains(", 2 h come before the first reading and 7 h 58 min after the last. That is more than twice the longest time between two readings, 1 h 30 min, so 1 of the 5 shifts is left out"),
            "{text}"
        );
        assert!(
            text.ends_with(" The 2 h before the first reading are compared with no parts counted at sink and weld's state kept as last read."),
            "{text}"
        );
    }

    /// The first sentence says what fails a comparison, for every mix of verdicts.
    #[test]
    fn the_answer_names_everything_that_fails_it() {
        let few = |mut e: CheckEntry| {
            e.verdict = "cannot_tell_yet".into();
            e.reason = Some("too_few_readings".into());
            e
        };
        let of = |verdict: &str| {
            let mut e = rate();
            e.verdict = verdict.into();
            e.reason = (verdict == "cannot_tell_yet").then(|| "not_shown_within".into());
            e
        };
        let said = |checks: Vec<CheckEntry>| {
            let mut d = document(vec![], 1, false);
            let n = |verdict: &str| {
                u32::try_from(checks.iter().filter(|e| e.verdict == verdict).count()).unwrap()
            };
            d.counts.agrees = n("agrees");
            d.counts.cannot_tell_yet = n("cannot_tell_yet");
            d.counts.differs = n("differs");
            d.counts.not_judged = n("not_judged");
            d.against.observations.readings = Some(4);
            d.checks = checks;
            let text = comparison(&d, Detail::Plain);
            (text.lines().next().unwrap().to_owned(), text)
        };
        let (first, text) = said(vec![few(rate())]);
        assert_eq!(
            first,
            "The data are too few to check the model on 1 of 1 value, so the comparison does not pass."
        );
        assert!(
            text.contains("\nThe periods compared hold only 4 readings of events and states, too few to judge the values read from them: at least 10 are needed.\n"),
            "{text}"
        );
        assert!(text.contains("   too few readings\n"), "{text}");
        assert_eq!(
            said(vec![few(rate()), of("differs"), of("agrees")]).0,
            "The model does not match the data on 1 of 3 values, and the data are too few to check 1."
        );
        assert_eq!(
            said(vec![few(rate()), of("differs"), of("not_judged")]).0,
            "The model does not match the data on 1 of 3 values, 1 could not be checked, and the data are too few to check 1."
        );
        assert_eq!(
            said(vec![few(rate()), of("not_judged")]).0,
            "1 of 2 values could not be checked, and the data are too few to check 1, so the comparison does not pass."
        );
        assert_eq!(
            said(vec![of("cannot_tell_yet"), of("agrees")]).0,
            "Nothing in the data contradicts the model, but the data are too few to tell for 1 of 2 values."
        );
    }

    #[test]
    fn two_instants_print_to_the_minute_and_apart() {
        assert_eq!(
            span("2026-03-02T06:00:00+01:00", "2026-03-02T06:02:23.6+01:00"),
            "2026-03-02 06:00 to 06:02"
        );
        assert_eq!(
            span("2026-03-02T06:00:00+01:00", "2026-03-06T14:00:00+01:00"),
            "2026-03-02 06:00 to 2026-03-06 14:00"
        );
        // In one minute, the seconds tell them apart.
        assert_eq!(
            span("2026-03-02T06:00:10Z", "2026-03-02T06:00:50Z"),
            "2026-03-02 06:00:10 to 06:00:50"
        );
        assert_eq!(span("06:00", "07:00"), "06:00 to 07:00");
        assert_eq!(and_list(&[]), "");
        assert_eq!(
            and_list(&["a".to_owned(), "b".to_owned(), "c".to_owned()]),
            "a, b and c"
        );
        assert_eq!(read_as("throughput(sink)"), "no parts counted at sink");
        assert_eq!(read_as("stops(cut)"), "no stops counted at cut");
        assert_eq!(
            read_as("state_shares(weld)"),
            "weld's state kept as last read"
        );
    }
}

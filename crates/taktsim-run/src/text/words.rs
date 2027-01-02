//! The words a text view uses for a person (ADR-0049 §2): one shared vocabulary for
//! every command. Each internal name a document holds (a state, a metric, a lead
//! time's statistic, a verdict) is mapped here, once; a name this build does not know
//! is printed as it is, so nothing is hidden.

use crate::experiment::{Ended, Spent};

/// The plain words for a component's state, as a state share names it: `starved` is
/// "waiting for parts". An unknown state is its own word.
///
/// ```
/// use taktsim_run::text::words::state;
///
/// assert_eq!(state("starved"), "waiting for parts");
/// assert_eq!(state("blocked"), "stuck: next station full");
/// assert_eq!(state("warming"), "warming");
/// ```
#[must_use]
pub fn state(word: &str) -> &str {
    known_state(word).unwrap_or(word)
}

/// The words for a state a component of this build declares; `None` for another. A test
/// checks that every registered type's states are here.
fn known_state(word: &str) -> Option<&'static str> {
    Some(match word {
        "busy" => "working",
        "idle" => "idle",
        "starved" => "waiting for parts",
        "blocked" => "stuck: next station full",
        "down" => "broken down",
        "setup" => "changing over",
        "off" => "planned time off",
        "stopped" | "planned_stop" => "in a planned stop",
        "waiting" => "releasing parts",
        "working" => "working time",
        "break" => "on a break",
        // A Line's own: it runs, or no unit is on it.
        "running" => "running",
        "empty" => "empty",
        "overrun" => "waiting for a late station",
        "unattended" => "waiting for people",
        "unequipped" => "waiting for equipment",
        // What the people of a group do, beside `busy`.
        "walking" => "walking",
        "free" => "free",
        "missing" => "missing",
        // What the pieces of an Equipment do, beside `free`.
        "held" => "in use",
        "returning" => "on the way back",
        _ => return None,
    })
}

/// The labels a value's words already say: its place, its state, its statistic, its
/// OEE factor, its station.
pub(super) const SAID_LABELS: [&str; 5] = ["resource", "state", "statistic", "factor", "station"];

/// What a station of a line is while it is `blocked`: its finished unit waits until all of
/// them can move on (ADR-0057 §3).
pub(super) const WAITS_FOR_ITS_LINE: &str = "waiting for the line to move";

/// The plain words for a lead time's statistic: `mean` is the average, `p90` the time
/// 90 % of parts are within. An unknown statistic is its own word.
///
/// ```
/// use taktsim_run::text::words::statistic;
///
/// assert_eq!(statistic("mean"), "average");
/// assert_eq!(statistic("p90"), "90 % of parts within");
/// assert_eq!(statistic("max"), "max");
/// ```
#[must_use]
pub fn statistic(word: &str) -> String {
    match word {
        "mean" => "average".to_owned(),
        "p50" | "median" => "median".to_owned(),
        other => match other.strip_prefix('p').filter(|n| n.parse::<u8>().is_ok()) {
            Some(n) => format!("{n} % of parts within"),
            None => other.to_owned(),
        },
    }
}

/// What a metric's value is, in plain words, by the metric's kind and its row: a
/// throughput is "parts per hour", a lead time "time from start to finish". `None`
/// for a kind this build has no words for.
///
/// ```
/// use taktsim_run::text::words::metric;
///
/// assert_eq!(metric("throughput", None).as_deref(), Some("parts per hour"));
/// assert_eq!(metric("lead_time", Some("mean")).as_deref(), Some("time from start to finish"));
/// assert_eq!(metric("oee", Some("availability")).as_deref(), Some("availability"));
/// assert_eq!(metric("utilization", None), None);
/// ```
#[must_use]
pub fn metric(kind: &str, row: Option<&str>) -> Option<String> {
    Some(match (kind, row) {
        ("throughput", _) => "parts per hour".to_owned(),
        ("lead_time", None | Some("mean")) => "time from start to finish".to_owned(),
        ("lead_time", Some(statistic_word)) => {
            format!("time from start to finish, {}", statistic(statistic_word))
        }
        ("wip", _) => "parts inside".to_owned(),
        ("setup_share", _) => "changing over".to_owned(),
        ("stop_share", None) => "stopped".to_owned(),
        ("stop_share", Some(station)) => format!("line stopped by {station}"),
        ("stops", _) => "stops".to_owned(),
        ("stop_length", Some("max")) => "longest stop".to_owned(),
        ("stop_length", _) => "average length of a stop".to_owned(),
        ("oee", None | Some("oee")) => "OEE".to_owned(),
        ("oee", Some(factor)) => factor.to_owned(),
        _ => return None,
    })
}

/// What a value about the orders is, in plain words, by its metric's kind, the order it
/// is about, if it is about one, and its row otherwise. `None` for a kind that is not
/// about orders.
///
/// ```
/// use taktsim_run::text::words::orders;
///
/// assert_eq!(orders("order_on_time", None, None).as_deref(), Some("orders on time"));
/// assert_eq!(orders("order_on_time", Some("W10-2"), None).as_deref(), Some("order W10-2 on time"));
/// assert_eq!(orders("order_lateness", None, Some("mean")).as_deref(), Some("average lateness of an order"));
/// assert_eq!(orders("throughput", None, None), None);
/// ```
#[must_use]
pub fn orders(kind: &str, order: Option<&str>, row: Option<&str>) -> Option<String> {
    let of_one = |what: &str| order.map(|order| format!("order {order} {what}"));
    let statistic = |what: &str| match row {
        None | Some("mean") => format!("average {what} of an order"),
        Some("max") => format!("longest {what} of an order"),
        Some(other) => format!("{what} of an order, {other}"),
    };
    Some(match kind {
        "order_on_time" => of_one("on time").unwrap_or_else(|| "orders on time".to_owned()),
        "order_on_time_in_full" => {
            of_one("on time and in full").unwrap_or_else(|| "orders on time and in full".to_owned())
        }
        "order_lateness" => of_one("lateness").unwrap_or_else(|| statistic("lateness")),
        "order_completion" => {
            of_one("finished after").unwrap_or_else(|| "last order finished after".to_owned())
        }
        "order_lead_time" => of_one("from release to finish")
            .unwrap_or_else(|| statistic("time from release to finish")),
        "order_scrapped" => {
            of_one("parts scrapped").unwrap_or_else(|| "parts of orders scrapped".to_owned())
        }
        "order_status" => match row {
            Some("on_time") => "number of orders on time".to_owned(),
            Some("late") => "number of orders finished late".to_owned(),
            Some("open") => "number of orders due and not finished".to_owned(),
            Some("not_due") => "number of orders due after the end".to_owned(),
            Some(other) => format!("number of orders {other}"),
            None => "number of orders".to_owned(),
        },
        _ => return None,
    })
}

/// What a comparison says of one value, in words for a person (ADR-0049 §4). Each maps
/// exactly to the comparison document's `verdict` (ADR-0052 §2).
///
/// ```
/// use taktsim_run::text::words::Verdict;
///
/// assert_eq!(Verdict::of("cannot_tell_yet"), Verdict::CannotTellYet);
/// assert_eq!(Verdict::of("cannot_tell_yet").as_str(), "can't tell yet");
/// assert_eq!(Verdict::of("differs"), Verdict::DoesNotMatch);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// `differs`: the gap is beyond the threshold by more than chance explains.
    DoesNotMatch,
    /// `not_judged`: no interval could be formed.
    CouldNotCheck,
    /// `cannot_tell_yet`: the data are too few to show the gap within the threshold, or
    /// beyond it.
    CannotTellYet,
    /// `agrees`: the data show the gap within the threshold.
    Matches,
}

impl Verdict {
    /// Every verdict, in the order a view prints them: what needs work first.
    pub const ALL: [Self; 4] = [
        Self::DoesNotMatch,
        Self::CouldNotCheck,
        Self::CannotTellYet,
        Self::Matches,
    ];

    /// The verdict for a value whose document says `verdict`. An unknown word is
    /// [`Verdict::CouldNotCheck`], as the document counts it.
    ///
    /// ```
    /// use taktsim_run::text::words::Verdict;
    ///
    /// assert_eq!(Verdict::of("agrees"), Verdict::Matches);
    /// assert_eq!(Verdict::of("not_judged"), Verdict::CouldNotCheck);
    /// ```
    #[must_use]
    pub fn of(verdict: &str) -> Self {
        match verdict {
            "differs" => Self::DoesNotMatch,
            "cannot_tell_yet" => Self::CannotTellYet,
            "agrees" => Self::Matches,
            _ => Self::CouldNotCheck,
        }
    }

    /// The verdict in words: `matches`, `doesn't match`, `can't tell yet` or
    /// `couldn't check`.
    ///
    /// ```
    /// assert_eq!(taktsim_run::text::words::Verdict::Matches.as_str(), "matches");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DoesNotMatch => "doesn't match",
            Self::CouldNotCheck => "couldn't check",
            Self::CannotTellYet => "can't tell yet",
            Self::Matches => "matches",
        }
    }

    /// The heading of a view's section of values with this verdict.
    ///
    /// ```
    /// use taktsim_run::text::words::Verdict;
    ///
    /// assert_eq!(Verdict::DoesNotMatch.heading(), "Doesn't match");
    /// ```
    #[must_use]
    pub const fn heading(self) -> &'static str {
        match self {
            Self::DoesNotMatch => "Doesn't match",
            Self::CouldNotCheck => "Couldn't check",
            Self::CannotTellYet => "Can't tell yet",
            Self::Matches => "Matches",
        }
    }
}

/// Why a comparison could not check a value, or has too little data for it, in plain
/// words, from the document's `reason`, or from its `next_step.needs` where that says more
/// (`matching_entity`, `matching_start`, `longer_run`, `varying_times`). An unknown reason is its own word.
///
/// ```
/// use taktsim_run::text::words::not_checked;
///
/// assert_eq!(not_checked("no_measured_value"), "the data have no value in any period");
/// ```
#[must_use]
pub fn not_checked(reason: &str) -> &str {
    match reason {
        "no_spread" => "no spread to judge by: run more seeds, or compare more periods",
        "undefined_in_run" => "the model has no value in some runs",
        "no_measured_value" => "the data have no value in any period",
        "readings_fall_short" => "the data stop too early or start too late",
        "too_few_readings" => "too few readings",
        "too_few_runs" => "too few runs of the model to judge by: run more seeds",
        "matching_entity" => "the data have no row of its entity and signal",
        "matching_start" => "the data are of another time than the run",
        "longer_run" => "not finished before the run ends",
        "varying_times" => "no spread to judge by: the model's times never vary",
        other => other,
    }
}

/// The plain word for a unit a document names: `items` are "parts". Any other unit is
/// its own word.
///
/// ```
/// use taktsim_run::text::words::unit;
///
/// assert_eq!(unit("items"), "parts");
/// assert_eq!(unit("beds"), "beds");
/// ```
#[must_use]
pub fn unit(word: &str) -> &str {
    match word {
        "items" => "parts",
        "item" => "part",
        other => other,
    }
}

/// How a run or an experiment ended, in words: `complete`, or what stopped it.
/// `spent` says which budget ran out, where one did.
#[must_use]
pub(crate) const fn ended(ended: Ended, spent: Option<Spent>) -> &'static str {
    match ended {
        Ended::Complete => "complete",
        Ended::BudgetExhausted => match spent {
            Some(Spent::MaxRuns) => "--max-runs ended it before every target was reached",
            Some(Spent::MaxSeconds) => "--max-seconds ended it",
            None => "a budget ended it",
        },
        Ended::EventLimit => "a run reached --max-events",
        Ended::Cancelled => "interrupted; only finished runs count",
    }
}

/// The seeds, as a person would type them: `seed 7`, `seeds 1..20`, `seeds 1, 5, 9`, and
/// for a longer list how many there are.
pub(crate) fn seeds(seeds: &[u64]) -> String {
    let contiguous = seeds
        .windows(2)
        .all(|pair| pair[0].checked_add(1) == Some(pair[1]));
    match seeds {
        [] => "no random numbers".to_owned(),
        [one] => format!("seed {one}"),
        [first, .., last] if contiguous => format!("seeds {first}..{last}"),
        few if few.len() <= 6 => {
            let list: Vec<String> = few.iter().map(u64::to_string).collect();
            format!("seeds {}", list.join(", "))
        }
        [first, .., last] => format!("{} seeds from {first} to {last}", seeds.len()),
    }
}

/// `n` and the noun, singular or plural: `1 value`, `7 values`.
///
/// ```
/// use taktsim_run::text::words::count;
///
/// assert_eq!(count(1, "value", "values"), "1 value");
/// assert_eq!(count(7, "value", "values"), "7 values");
/// ```
#[must_use]
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `text` without the references to decision records, issues and versions that a
/// document may keep for a reader of its JSON: `(ADR-0039 §3)`, `(issue #135)`,
/// `(v0.4)`. A text view says the reason itself (ADR-0049 §6).
///
/// ```
/// use taktsim_run::text::words::without_references;
///
/// assert_eq!(
///     without_references("performance is about 1 by construction (ADR-0039 §3)"),
///     "performance is about 1 by construction"
/// );
/// assert_eq!(
///     without_references("the run starts empty (ADR-0027), so the first shifts"),
///     "the run starts empty, so the first shifts"
/// );
/// assert_eq!(without_references("waits for experiment (v0.4)"), "waits for experiment");
/// assert_eq!(without_references("a (plain) aside"), "a (plain) aside");
/// ```
#[must_use]
pub fn without_references(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        let after = &rest[open + 1..];
        let Some(close) = after.find(')') else {
            break;
        };
        let inside = &after[..close];
        out.push_str(&rest[..open]);
        if is_reference(inside) {
            // The space before the reference goes with it.
            if out.ends_with(' ') {
                out.pop();
            }
        } else {
            out.push('(');
            out.push_str(inside);
            out.push(')');
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// Whether the text inside brackets is a reference: `ADR-…`, `issue #…`, `#…`, or a
/// roadmap version such as `v0.4`.
fn is_reference(inside: &str) -> bool {
    let version = inside.strip_prefix('v').is_some_and(|v| {
        v.split('.').count() >= 2
            && v.split('.')
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    });
    inside.starts_with("ADR-")
        || inside.starts_with("issue #")
        || inside.starts_with('#')
        || version
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_are_said_as_a_person_types_them() {
        assert_eq!(seeds(&[]), "no random numbers");
        assert_eq!(seeds(&[7]), "seed 7");
        assert_eq!(seeds(&[1, 2, 3]), "seeds 1..3");
        assert_eq!(seeds(&[1, 5, 9]), "seeds 1, 5, 9");
        assert_eq!(seeds(&[1, 3, 5, 7, 9, 11, 13]), "7 seeds from 1 to 13");
        assert_eq!(
            seeds(&[u64::MAX - 1, u64::MAX]),
            format!("seeds {}..{}", u64::MAX - 1, u64::MAX)
        );
    }

    /// A state added to a type gets its words here, not its internal name.
    #[test]
    fn every_state_of_a_registered_type_has_words() {
        let registry = taktsim_components::standard().unwrap();
        for state in registry.roles().all_states() {
            assert!(known_state(state).is_some(), "`{state}` has no words");
        }
        assert_eq!(state("warming"), "warming");
    }

    #[test]
    fn how_a_run_ended_in_words() {
        for (how, spent, said) in [
            (Ended::Complete, None, "complete"),
            (Ended::EventLimit, None, "a run reached --max-events"),
            (
                Ended::Cancelled,
                None,
                "interrupted; only finished runs count",
            ),
            (
                Ended::BudgetExhausted,
                Some(Spent::MaxRuns),
                "--max-runs ended it before every target was reached",
            ),
            (
                Ended::BudgetExhausted,
                Some(Spent::MaxSeconds),
                "--max-seconds ended it",
            ),
            (Ended::BudgetExhausted, None, "a budget ended it"),
        ] {
            assert_eq!(ended(how, spent), said);
        }
    }

    /// Each verdict maps to exactly one of the document's words (ADR-0049 §4).
    #[test]
    fn the_verdict_words_map_to_the_documents() {
        let cases = [
            ("agrees", Verdict::Matches),
            ("cannot_tell_yet", Verdict::CannotTellYet),
            ("differs", Verdict::DoesNotMatch),
            ("not_judged", Verdict::CouldNotCheck),
            ("unknown", Verdict::CouldNotCheck),
        ];
        for (word, verdict) in cases {
            assert_eq!(Verdict::of(word), verdict, "{word}");
        }
        let words: Vec<&str> = Verdict::ALL.iter().map(|v| v.as_str()).collect();
        assert_eq!(
            words,
            [
                "doesn't match",
                "couldn't check",
                "can't tell yet",
                "matches"
            ]
        );
    }

    /// The states of every standard component type have plain words.
    #[test]
    fn every_standard_state_has_words() {
        for word in [
            "busy",
            "starved",
            "blocked",
            "down",
            "setup",
            "off",
            "stopped",
            "planned_stop",
            "waiting",
            "working",
            "break",
            "overrun",
            "unattended",
            "unequipped",
        ] {
            assert_ne!(state(word), word, "{word}");
        }
        for word in ["idle", "running", "empty", "walking", "free", "missing"] {
            assert_eq!(state(word), word);
        }
        assert_eq!(statistic("p50"), "median");
        assert_eq!(statistic("p95"), "95 % of parts within");
        assert_eq!(statistic("pxx"), "pxx");
        assert_eq!(
            metric("lead_time", Some("p90")).as_deref(),
            Some("time from start to finish, 90 % of parts within")
        );
        assert_eq!(metric("oee", None).as_deref(), Some("OEE"));
        assert_eq!(metric("stop_share", None).as_deref(), Some("stopped"));
        assert_eq!(metric("stops", None).as_deref(), Some("stops"));
        assert_eq!(
            metric("stop_length", Some("mean")).as_deref(),
            Some("average length of a stop")
        );
        assert_eq!(
            metric("stop_length", Some("max")).as_deref(),
            Some("longest stop")
        );
        assert_eq!(
            metric("stop_share", Some("doors")).as_deref(),
            Some("line stopped by doors")
        );
    }

    #[test]
    fn references_are_left_out_and_asides_kept() {
        assert_eq!(without_references("a (issue #172) b"), "a b");
        assert_eq!(without_references("a (#172)"), "a");
        assert_eq!(without_references("a (v0.4.1)"), "a");
        assert_eq!(without_references("a (version 2)"), "a (version 2)");
        assert_eq!(without_references("unclosed (ADR-1"), "unclosed (ADR-1");
        assert_eq!(without_references("(ADR-0001) first"), " first");
    }
}

//! What the flow domain checks and prepares for `shifts:` and its calendars
//! (ADR-0037 §1, §3, §5, §8, §9, §11).

use std::collections::BTreeMap;

use taktsim_model::{
    ClockRule, ComponentParams, ComponentRef, Document, FieldPath, Findings, LoadErrorKind,
    Segment, WarmUp, WorkRule,
};

use crate::calendar::{self, Plan, PlannedStopTime, ShiftCalendar, StopAtStart};
use crate::dated::{self, Absences, Dated, Usual};
use crate::equipment::Equipment;
use crate::flow::kit_keys;
use crate::flow::{StationFacts, stop_kinds};
use crate::kit::KitKeys;
use crate::line::Line;
use crate::operator::Operator;
use crate::run::{CalendarShifts, Roles, ShiftWindow};
use crate::state::CalendarState;
use crate::stops::StopKinds;

/// What a component that follows a calendar does when working time ends, and whether
/// it starts off (ADR-0037 §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Follow {
    /// What work under way does; `None` where it has no work.
    pub(crate) work: Option<WorkRule>,
    /// What a repair does while off; `None` where it cannot fail.
    pub(crate) repairs: Option<ClockRule>,
    /// What the up-time clock does while off; `None` where it cannot fail.
    pub(crate) failures: Option<ClockRule>,
    /// Whether working time has not begun at time zero.
    pub(crate) starts_off: bool,
}

/// The `experiment` path of `key`.
fn experiment_path(key: &str) -> FieldPath {
    FieldPath::from(vec![
        Segment::Key("experiment".to_owned()),
        Segment::Key(key.to_owned()),
    ])
}

/// The calendars of `document`, with their entries.
fn calendars(
    document: &Document,
) -> impl Iterator<Item = (&taktsim_model::Component, &ShiftCalendar)> {
    document
        .components()
        .iter()
        .filter_map(|c| c.params::<ShiftCalendar>().map(|p| (c, p)))
}

/// The calendars of `document` that no entry of `shifts` names: they stop nothing, so the
/// line runs as if they were not there (issue #181, finding 22). A model may mean that,
/// so it loads.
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
///      flow: [[source, sink]]\n",
///     Format::Yaml,
/// )?;
/// let unused = taktsim_components::unused_calendars(model.document());
/// assert_eq!(unused[0].id(), "day");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn unused_calendars(document: &Document) -> Vec<&taktsim_model::Component> {
    calendars(document)
        .map(|(component, _)| component)
        .filter(|c| {
            let id = c.id();
            document.shifts().iter().all(|r| r.calendar().id() != id)
        })
        .collect()
}

/// The planned stops of `document` that are due exactly when its run starts, each with its
/// calendar. A run leaves such a stop out, as a component knows whether it is working
/// before anything happens (ADR-0041 §3). A model may mean that, so it loads.
///
/// ```
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\n\
///      experiment: {type: terminating, horizon: 8h, start: \"2026-03-02T06:00:00+01:00\"}\n\
///      components:\n\
///      - {id: source, type: Source, interarrival: 1min}\n\
///      - {id: sink, type: Sink}\n\
///      - {id: day, type: ShiftCalendar, pattern: [{shift: early, days: [mon], from: \"06:00\", to: \"14:00\", planned_stops: [{stop: handover, window: {from: \"06:00\", to: \"06:10\"}, after: 0s, duration: 5min}]}]}\n\
///      flow: [[source, sink]]\n\
///      shifts: [{calendar: day, applies_to: [source]}]\n",
///     Format::Yaml,
/// )?;
/// let skipped = taktsim_components::stops_due_at_the_start(model.document());
/// let [(calendar, stop)] = skipped.as_slice() else { panic!("one stop") };
/// assert_eq!((calendar.id(), stop.stop), ("day", "handover"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn stops_due_at_the_start(
    document: &Document,
) -> Vec<(&taktsim_model::Component, StopAtStart<'_>)> {
    let experiment = document.experiment();
    let (Some(start), Some(local)) = (experiment.start(), experiment.local_time()) else {
        return Vec::new();
    };
    calendars(document)
        .flat_map(|(component, calendar)| {
            let dated = Dated::of(document, component.id(), calendar);
            calendar
                .stops_at_start(&local, start.instant(), experiment.horizon(), &dated)
                .into_iter()
                .map(move |stop| (component, stop))
        })
        .collect()
}

/// Checks `shifts` and what a calendar needs of the experiment.
pub(crate) fn check(
    document: &Document,
    roles: &Roles<StationFacts>,
    facts: &BTreeMap<&str, (&str, StationFacts)>,
    findings: &mut Findings,
) {
    let types: BTreeMap<&str, &str> = document
        .components()
        .iter()
        .map(|c| (c.id(), c.type_name()))
        .collect();
    let calendar_ids: Vec<&str> = document
        .components()
        .iter()
        .filter(|c| roles.is_calendar(c.type_name()))
        .map(taktsim_model::Component::id)
        .collect();
    let cx = Context {
        document,
        roles,
        types,
        calendar_ids,
        facts,
    };
    let mut following: Vec<&str> = Vec::new();
    for rule in document.shifts() {
        check_rule(&cx, rule, &mut following, findings);
    }
    dated::check(document, findings);
    let Some(first) = document
        .components()
        .iter()
        .find(|c| roles.is_calendar(c.type_name()))
    else {
        // People can be missing on a date without any calendar.
        if let (Some(exception), None) =
            (document.exceptions().first(), document.experiment().start())
        {
            let kind = LoadErrorKind::MissingField {
                field: "start",
                expected: "the calendar instant simulation time zero stands for, from which the \
                           dates of `exceptions` are counted",
                example: "start: \"2026-03-02T06:00:00+01:00\"",
            };
            findings.error(exception.place(), &experiment_path("start"), kind);
        }
        return;
    };
    let experiment = document.experiment();
    if experiment.start().is_none() {
        findings.error(
            first.place(),
            &experiment_path("start"),
            calendar::missing_start(),
        );
        return;
    }
    if experiment.warm_up() == Some(WarmUp::Mser5) {
        let kind = LoadErrorKind::NotAllowed {
            found: "warm_up: {detect: mser5}".to_owned(),
            allowed: "a fixed warm-up with a shift calendar: MSER-5 reads the run as one \
                      series that settles, and one that stops every night does not"
                .to_owned(),
            example: "warm_up: 14d".to_owned(),
        };
        let place = experiment.place_of("warm_up").unwrap_or(first.place());
        findings.error(place, &experiment_path("warm_up"), kind);
    }
    let Some(local) = experiment.local_time() else {
        return;
    };
    let Some(start) = experiment.start() else {
        return;
    };
    for (component, params) in calendars(document) {
        let dated = Dated::of(document, component.id(), params);
        let expanded = params.expand(&local, start.instant(), experiment.horizon(), &dated);
        if let Err(too_many) = expanded {
            let kind = LoadErrorKind::TooManyShifts {
                calendar: component.id().to_owned(),
                horizon: experiment.horizon().to_string(),
                count: too_many.count,
                limit: calendar::MAX_SHIFTS,
                longest: too_many.longest.to_string(),
            };
            let place = experiment.place_of("horizon").unwrap_or(component.place());
            findings.error(place, &experiment_path("horizon"), kind);
        }
    }
}

/// An error at `reference`.
fn at(findings: &mut Findings, reference: &ComponentRef, kind: LoadErrorKind) {
    findings.error(reference.place(), reference.path(), kind);
}

/// The `calendar` of an entry of `shifts` names a calendar.
fn check_calendar_ref(
    rule: &taktsim_model::ShiftRule,
    roles: &Roles<StationFacts>,
    types: &BTreeMap<&str, &str>,
    calendar_ids: &[&str],
    findings: &mut Findings,
) {
    if let Some(type_name) = types.get(rule.calendar().id())
        && !roles.is_calendar(type_name)
    {
        let kind = LoadErrorKind::NotAllowed {
            found: format!("`{}`, a {type_name}", rule.calendar().id()),
            allowed: if calendar_ids.is_empty() {
                "a calendar: this model has none; add a `ShiftCalendar` component".to_owned()
            } else {
                format!("a calendar of this model: {}", calendar_ids.join(", "))
            },
            example: calendar_ids
                .first()
                .map_or_else(|| "two-shift".to_owned(), |id| (*id).to_owned()),
        };
        at(findings, rule.calendar(), kind);
    }
}

/// What each entry of `shifts` is checked against: the document, its components'
/// types and calendars, and what each station states.
struct Context<'d> {
    document: &'d Document,
    roles: &'d Roles<StationFacts>,
    types: BTreeMap<&'d str, &'d str>,
    calendar_ids: Vec<&'d str>,
    facts: &'d BTreeMap<&'d str, (&'d str, StationFacts)>,
}

/// Why `id`, of type `type_name`, may not follow the calendar of `rule`, if that
/// calendar has a planned stop that counts as a loss and the type has no state
/// `stopped` for it (ADR-0041 §5, §11).
fn loss_refusal(
    cx: &Context<'_>,
    rule: &taktsim_model::ShiftRule,
    id: &str,
    type_name: &str,
) -> Option<LoadErrorKind> {
    let loss = calendar_of(cx.document, id).is_some_and(ShiftCalendar::has_loss_stops);
    // For people a planned stop is time off, whichever way it counts (ADR-0068 §3).
    if !loss || type_name == Operator::TYPE || cx.roles.states(type_name).contains(&"stopped") {
        return None;
    }
    Some(LoadErrorKind::NotAllowed {
        found: format!("`{id}`: type `{type_name}` has no state `stopped`"),
        allowed: format!(
            "a type with the state `stopped`, as calendar `{}` has a planned stop that \
             counts as a loss, which puts its followers in `stopped` (of type {}); or \
             that stop counted as planned downtime",
            rule.calendar().id(),
            cx.roles
                .followers()
                .iter()
                .filter(|t| cx.roles.states(t).contains(&"stopped"))
                .copied()
                .collect::<Vec<_>>()
                .join(", ")
        ),
        example: "counts_as: planned_downtime".to_owned(),
    })
}

/// What a rule may name instead of a component of `type_name`.
fn can_follow(type_name: &str, followers: &[&str]) -> String {
    let more = if type_name == Line::TYPE {
        "; a Line follows those of its stations"
    } else {
        ""
    };
    format!(
        "a component that can follow a calendar: of type {}{more}",
        followers.join(", ")
    )
}

/// Checks one entry of `shifts`.
fn check_rule<'a>(
    cx: &Context<'_>,
    rule: &'a taktsim_model::ShiftRule,
    following: &mut Vec<&'a str>,
    findings: &mut Findings,
) {
    let (roles, types, facts) = (cx.roles, &cx.types, cx.facts);
    check_calendar_ref(rule, roles, types, &cx.calendar_ids, findings);
    let followers = roles.followers();
    let (mut station, mut stops, mut counts) = (false, false, false);
    for reference in rule.applies_to() {
        let Some(type_name) = types.get(reference.id()) else {
            continue;
        };
        if !roles.follows_calendar(type_name) {
            let kind = LoadErrorKind::NotAllowed {
                found: format!("`{}`, a {type_name}", reference.id()),
                allowed: can_follow(type_name, &followers),
                example: types
                    .iter()
                    .find(|(_, t)| roles.follows_calendar(t))
                    .map_or_else(|| "cut".to_owned(), |(id, _)| (*id).to_owned()),
            };
            at(findings, reference, kind);
            continue;
        }
        if following.contains(&reference.id()) {
            let kind = LoadErrorKind::Repeated {
                id: reference.id().to_owned(),
            };
            at(findings, reference, kind);
            continue;
        }
        following.push(reference.id());
        if let Some(kind) = loss_refusal(cx, rule, reference.id(), type_name) {
            at(findings, reference, kind);
            continue;
        }
        station |= roles.is_station(type_name) || type_name == &Operator::TYPE;
        if let Some((_, stated)) = facts.get(reference.id()) {
            stops |= stated.stops;
            counts |= stated.counts_calendar_time;
        }
    }
    for (path, kind) in key_errors(rule, (station, stops, counts)) {
        findings.error(rule.place(), &path, kind);
    }
}

/// The keys of an entry of `shifts` that what it applies to needs, or has no use for: whether
/// one is a station or an Operator, has stops, and has a clock that counts calendar time.
fn key_errors(
    rule: &taktsim_model::ShiftRule,
    (station, stops, counts): (bool, bool, bool),
) -> Vec<(FieldPath, LoadErrorKind)> {
    let missing = |key: &'static str, expected: &'static str, example: &'static str| {
        (
            rule.key_path(key),
            LoadErrorKind::MissingField {
                field: key,
                expected,
                example,
            },
        )
    };
    let refused = |key: &str, what: &str| {
        (
            rule.key_path(key),
            LoadErrorKind::NotAllowed {
                found: format!("`{key}`"),
                allowed: format!("no `{key}`: `applies_to` names no {what}"),
                example: format!(
                    "{{calendar: {}, applies_to: [{}]}}",
                    rule.calendar().id(),
                    rule.applies_to()
                        .iter()
                        .map(ComponentRef::id)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            },
        )
    };
    let mut errors = Vec::new();
    match (station, rule.work()) {
        (true, None) => errors.push(missing(
            "work",
            "pause or finish: `applies_to` names a station or an Operator, whose work under \
             way stops or runs on when working time ends",
            "work: pause",
        )),
        (false, Some(_)) => errors.push(refused("work", "station and no Operator")),
        (true, Some(_)) | (false, None) => {}
    }
    match (stops, rule.repairs()) {
        (true, None) => errors.push(missing(
            "repairs",
            "pause or continue: `applies_to` names a component with `mtbf` or `stops`, and a \
             stop under way stands still or runs on while off",
            "repairs: pause",
        )),
        (false, Some(_)) => errors.push(refused("repairs", "component with `mtbf` or `stops`")),
        (true, Some(_)) | (false, None) => {}
    }
    match (counts, rule.failures()) {
        (true, None) => errors.push(missing(
            "failures",
            "pause or continue: `applies_to` names a component with `mtbf`, or with a stop \
             counted in `calendar_time`, whose clock stands still or runs on while off",
            "failures: pause",
        )),
        (false, Some(_)) => errors.push(refused(
            "failures",
            "component with `mtbf` or a stop counted in `calendar_time`",
        )),
        (true, Some(_)) | (false, None) => {}
    }
    errors
}

/// What `shifts` and `exceptions` mean for a run.
#[derive(Debug, Default)]
pub(crate) struct Prepared {
    /// Each calendar's plan.
    pub(crate) plans: BTreeMap<String, Plan>,
    /// What each component that follows a calendar does.
    pub(crate) follows: BTreeMap<String, Follow>,
    /// From when how many people of a group are missing, for those of whom some ever are.
    pub(crate) absences: BTreeMap<String, Absences>,
}

/// What `shifts` and `exceptions` mean for a run of `document`.
pub(crate) fn prepare(document: &Document) -> Prepared {
    let mut plans = BTreeMap::new();
    let mut follows = BTreeMap::new();
    let mut absences = BTreeMap::new();
    let experiment = document.experiment();
    let (Some(start), Some(local)) = (experiment.start(), experiment.local_time()) else {
        return Prepared::default();
    };
    let group = |id: &str| {
        let mut components = document.components().iter();
        components.find(|c| c.id() == id)?.params::<Operator>()
    };
    for (component, params) in calendars(document) {
        let dated = Dated::of(document, component.id(), params);
        let Ok(expansion) = params.expand(&local, start.instant(), experiment.horizon(), &dated)
        else {
            continue;
        };
        let followers: Vec<String> = document
            .shifts()
            .iter()
            .filter(|rule| rule.calendar().id() == component.id())
            .flat_map(|rule| rule.applies_to().iter().map(|r| r.id().to_owned()))
            .collect();
        // As many shifts as with the exceptions, or a few more: past the most a run may have, the
        // draws go by those with them.
        let usual = params
            .expand(
                &local,
                start.instant(),
                experiment.horizon(),
                &Dated::default(),
            )
            .map_or_else(|_| Usual::of(&expansion), |usual| Usual::of(&usual));
        let plan = Plan::new(&expansion, start.instant(), &local, followers);
        for rule in document
            .shifts()
            .iter()
            .filter(|rule| rule.calendar().id() == component.id())
        {
            for reference in rule.applies_to() {
                if let Some(group) = group(reference.id()) {
                    let missing = dated::absences(
                        document,
                        reference.id(),
                        Some((params, &expansion)),
                        group.misses_by_chance().then_some(&usual),
                    );
                    absences.insert(reference.id().to_owned(), missing);
                }
                follows.insert(
                    reference.id().to_owned(),
                    Follow {
                        work: rule.work(),
                        repairs: rule.repairs(),
                        failures: rule.failures(),
                        starts_off: plan.starts_off(),
                    },
                );
            }
        }
        plans.insert(component.id().to_owned(), plan);
    }
    for group in document
        .components()
        .iter()
        .filter(|c| c.params::<Operator>().is_some() && !follows.contains_key(c.id()))
    {
        let missing = dated::absences(document, group.id(), None, None);
        absences.insert(group.id().to_owned(), missing);
    }
    absences.retain(|_, missing| !missing.is_empty());
    Prepared {
        plans,
        follows,
        absences,
    }
}

/// When a station or a group of people works in a run, by its calendar: its shifts without
/// their breaks. The planned stops of a calendar, which a run draws, are not left out of them
/// but beside them.
///
/// ```
/// use taktsim_components::WorkingTime;
///
/// let early = WorkingTime { id: "cut".into(), spans: vec![(0, 60)], planned_stops: vec![], people_missing: false };
/// assert_eq!(early.spans.len(), 1);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkingTime {
    /// The id of the component.
    pub id: String,
    /// The stretches of it, as start and end in nanoseconds of simulation time, in order.
    pub spans: Vec<(u64, u64)>,
    /// When each planned stop of its calendar may come, shift by shift.
    pub planned_stops: Vec<PlannedStopTime>,
    /// Whether some of a group are missing at times.
    pub people_missing: bool,
}

/// The working time of each station and each group of people of `document`, in the order of
/// its components; the whole run for one that follows no calendar.
///
/// ```
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     "format: \"1.0\"\nmodel: {name: m}\n\
///      experiment: {type: terminating, horizon: 1h}\n\
///      components: [{id: source, type: Source}, {id: cut, type: Machine, cycle_time: 1min}, {id: sink, type: Sink}]\n\
///      flow: [[source, cut, sink]]\n",
///     Format::Yaml,
/// )?;
/// let times = taktsim_components::working_times(model.document());
/// assert_eq!((times.len(), &times[0].spans[..]), (1, &[(0, 3_600_000_000_000)][..]));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn working_times(document: &Document) -> Vec<WorkingTime> {
    let prepared = prepare(document);
    let end = document.experiment().horizon().as_nanos();
    let of = |id: &str| -> Vec<(u64, u64)> {
        let mut plans = prepared.plans.values();
        let Some(plan) = plans.find(|plan| plan.followers.iter().any(|f| f == id)) else {
            return vec![(0, end)];
        };
        let ends = plan.segments.iter().skip(1).map(|next| next.at);
        let stretches = plan.segments.iter().zip(ends.chain([end]));
        stretches
            .filter(|(stretch, _)| stretch.note.state() == CalendarState::Working)
            .map(|(stretch, until)| (stretch.at, until.min(end)))
            .filter(|(from, to)| from < to)
            .collect()
    };
    let stops_of = |id: &str| {
        let calendars = calendars(document);
        let mut plans =
            calendars.filter_map(|(c, params)| Some((prepared.plans.get(c.id())?, params)));
        plans
            .find(|(plan, _)| plan.followers.iter().any(|f| f == id))
            .map_or_else(Vec::new, |(plan, params)| plan.planned_stops(params))
    };
    let stations = crate::flow::stations(document);
    let works = |c: &&taktsim_model::Component| {
        c.params::<Operator>().is_some() || stations.iter().any(|s| s.id() == c.id())
    };
    let components = document.components().iter().filter(works);
    components
        .map(|c| WorkingTime {
            id: c.id().to_owned(),
            spans: of(c.id()),
            planned_stops: stops_of(c.id()),
            people_missing: prepared.absences.contains_key(c.id()),
        })
        .collect()
}

/// Whether a station has a planned stop of its own (ADR-0067 §4).
fn has_planned_stop(component: &taktsim_model::Component) -> bool {
    stop_kinds(component).is_some_and(StopKinds::any_planned)
}

/// The states of `component` no run of `document` reaches (ADR-0041 §5, §8): a calendar's
/// `planned_stop` when it declares no planned stop; anyone else's `stopped` unless the
/// calendar it follows has a stop that counts as a loss, or it has a planned stop itself;
/// a station's `unattended` when people do none of its tasks (ADR-0068 §4), and its
/// `unequipped` when it needs no equipment (ADR-0069 §4).
pub(crate) fn unreachable_states(
    document: &Document,
    component: &taktsim_model::Component,
) -> Vec<&'static str> {
    if let Some(calendar) = component.params::<ShiftCalendar>() {
        return if calendar.has_planned_stops() {
            Vec::new()
        } else {
            vec!["planned_stop"]
        };
    }
    // A Line follows no calendar itself: its stations' take it along (ADR-0057 §5).
    if let Some(line) = component.params::<crate::line::Line>() {
        let on = |id: &str| calendar_of(document, id);
        let ids = || line.stations().iter().map(ComponentRef::id);
        let mut never = Vec::new();
        if line.setup().is_none() {
            never.push("setup");
        }
        if line.is_paced() {
            let has_planned = |id: &str| {
                let mut components = document.components().iter();
                components.any(|c| c.id() == id && has_planned_stop(c))
            };
            if !ids().filter_map(on).any(ShiftCalendar::has_loss_stops) && !ids().any(has_planned) {
                never.push("stopped");
            }
            if ids().find_map(on).is_none() {
                never.push("off");
            }
        } else {
            // A breakdown or a stop is its station's alone, and the line is off only when
            // all that work in it are (ADR-0058 §5).
            never.extend(["overrun", "blocked", "down", "stopped"]);
            let holds_only = |id: &str| {
                let entry = document.components().iter().find(|c| c.id() == id);
                entry.is_some_and(|c| c.params::<crate::buffer::Buffer>().is_some())
            };
            if ids().any(|id| !holds_only(id) && on(id).is_none()) {
                never.push("off");
            }
        }
        return never;
    }
    if let Some(operator) = component.params::<Operator>() {
        let mut never = Vec::new();
        if !operator.walks() {
            never.push("walking");
        }
        if !operator.misses_by_chance() && !dated::names(document, component.id()) {
            never.push("missing");
        }
        return never;
    }
    if let Some(equipment) = component.params::<Equipment>() {
        return if equipment.is_ever_away() {
            Vec::new()
        } else {
            vec!["returning"]
        };
    }
    let mut never = Vec::new();
    if crate::people::tasks(document, component).is_empty() {
        never.push("unattended");
    }
    if !kit_keys(component).is_some_and(KitKeys::needs_any) {
        never.push("unequipped");
    }
    if !has_planned_stop(component)
        && !calendar_of(document, component.id()).is_some_and(ShiftCalendar::has_loss_stops)
    {
        never.push("stopped");
    }
    never
}

/// The names of the planned stops that count as a loss on the calendar `component`
/// follows, each once, in the calendar's order; `None` when it follows no calendar
/// with planned stops (ADR-0041 §9).
pub(crate) fn loss_stops(
    document: &Document,
    component: &taktsim_model::Component,
) -> Option<Vec<String>> {
    let calendar = calendar_of(document, component.id())?;
    let mut any = false;
    let mut names: Vec<String> = Vec::new();
    for (name, loss) in calendar.stop_names() {
        any = true;
        if loss && !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
        }
    }
    any.then_some(names)
}

/// The calendar that `shifts` makes `id` follow, if any.
fn calendar_of<'d>(document: &'d Document, id: &str) -> Option<&'d ShiftCalendar> {
    followed(document, id).map(|(_, calendar)| calendar)
}

/// The calendar that `shifts` makes `id` follow, if any, with its id.
pub(crate) fn followed<'d>(
    document: &'d Document,
    id: &str,
) -> Option<(&'d str, &'d ShiftCalendar)> {
    let rule = document
        .shifts()
        .iter()
        .find(|rule| rule.applies_to().iter().any(|r| r.id() == id))?;
    calendars(document)
        .find(|(c, _)| c.id() == rule.calendar().id())
        .map(|(c, params)| (c.id(), params))
}

/// The shifts of every calendar of `document` that meet its run, in model order.
pub(crate) fn shifts(document: &Document) -> Vec<CalendarShifts> {
    let experiment = document.experiment();
    let (Some(start), Some(local)) = (experiment.start(), experiment.local_time()) else {
        return Vec::new();
    };
    let origin = i128::from(start.instant().as_unix_nanos());
    calendars(document)
        .filter_map(|(component, params)| {
            let dated = Dated::of(document, component.id(), params);
            let expansion = params
                .expand(&local, start.instant(), experiment.horizon(), &dated)
                .ok()?;
            let names: Vec<&str> = params.names().collect();
            let shifts = expansion
                .shifts
                .iter()
                .enumerate()
                .map(|(number, o)| ShiftWindow {
                    name: names
                        .get(usize::from(o.entry))
                        .copied()
                        .unwrap_or_default()
                        .to_owned(),
                    number: u32::try_from(number).unwrap_or(u32::MAX),
                    date: o.date,
                    from: (o.from, local.offset_at(o.from)),
                    to: (o.to, local.offset_at(o.to)),
                    start: i128::from(o.from.as_unix_nanos()) - origin,
                    end: i128::from(o.to.as_unix_nanos()) - origin,
                })
                .collect();
            let mut unique: Vec<String> = Vec::new();
            for name in names {
                if !unique.iter().any(|n| n == name) {
                    unique.push(name.to_owned());
                }
            }
            Some(CalendarShifts {
                calendar: component.id().to_owned(),
                names: unique,
                shifts,
            })
        })
        .collect()
}

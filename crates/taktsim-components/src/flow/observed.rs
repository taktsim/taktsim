//! The observables that say something of a component only if it has a key: of a Line
//! (ADR-0058 §5), and of a station's own stops (ADR-0067 §6).

use taktsim_model::expr::ExprKind;
use taktsim_model::{Component as Entry, Document, FieldPath, Findings, Observable, Segment};

use super::{can_stop, lines, not_allowed, recorded, stop_kinds};
use crate::line::Line;
use crate::run::Kpi;

/// The observables that need a key, with what computes them.
const OBSERVABLES: [(&str, Kpi); 5] = [
    ("setup_share", Kpi::ChangeoverShare),
    ("setups", Kpi::Changeovers),
    ("stop_length", Kpi::StopLengths),
    ("stop_share", Kpi::HeldUpShare),
    ("stops", Kpi::Stops),
];

/// The key a component that is no Line lacks for `kpi` to say anything of it: the figures
/// of its stops need `stops`, or an entry of `recorded`.
pub(super) fn station_needs(
    document: &Document,
    component: &Entry,
    kpi: Kpi,
) -> Option<&'static str> {
    match kpi {
        Kpi::HeldUpShare | Kpi::Stops | Kpi::StopLengths => {
            let has_any =
                stop_kinds(component).is_some() || recorded::names(document, component.id());
            (!has_any).then_some("stops")
        }
        Kpi::Deliveries
        | Kpi::Occupancy
        | Kpi::StateShares
        | Kpi::InProgress
        | Kpi::Transit
        | Kpi::AwaitingRelease
        | Kpi::Outcomes
        | Kpi::OutcomeShares
        | Kpi::Oee
        | Kpi::ChangeoverShare
        | Kpi::Changeovers
        | Kpi::GroupStatuses
        | Kpi::GroupsOnTime
        | Kpi::GroupsOnTimeInFull
        | Kpi::GroupLateness
        | Kpi::GroupCompletion
        | Kpi::GroupLeadTime
        | Kpi::GroupLosses => None,
    }
}

/// What an observable lacks: the component, the key, and what is allowed.
fn lacks(document: &Document, observable: &Observable) -> Option<(String, String, String)> {
    let ExprKind::Call(call) = observable.expr().clone().into_kind() else {
        return None;
    };
    let name = call.name.value.as_str();
    let (_, kpi) = OBSERVABLES.into_iter().find(|(known, _)| *known == name)?;
    let [id] = &call.args[..] else {
        return None;
    };
    let id = id.value.as_str();
    let component = document.components().iter().find(|c| c.id() == id)?;
    let (found, allowed) = if let Some(line) = component.params::<Line>() {
        let missing = lines::needs_key(line, kpi)?;
        (
            format!("`{}` of a Line without a `{missing}`", observable.text()),
            format!(
                "`stop_share` of a Line with a `takt`, `setup_share` and `setups` of one with \
                     a `setup`: give the Line a `{missing}`, or leave this out"
            ),
        )
    } else {
        // The signature refuses any other type.
        let missing = station_needs(document, component, kpi).filter(|_| can_stop(component))?;
        (
            format!("`{}` of a station without `{missing}`", observable.text()),
            format!(
                "`stops`, `stop_length` and `stop_share` of a station with `{missing}`: write \
                     its `mtbf` and `mttr` as a kind of stop in `{missing}`, or leave this out"
            ),
        )
    };
    Some((id.to_owned(), found, allowed))
}

/// An observable needs the key it is about.
pub(super) fn check(document: &Document, findings: &mut Findings) {
    let key = |key: &str| Segment::Key(key.to_owned());
    let observed = document.observe().iter().enumerate().map(|(i, o)| {
        let path = FieldPath::default().child(key("observe"));
        (o, path.child(Segment::Index(i)))
    });
    let precise = document.experiment().precision().iter().map(|p| {
        let path = FieldPath::default().child(key("experiment"));
        let path = path.child(key("precision"));
        (p.observable(), path.child(key(p.observable().text())))
    });
    for (observable, path) in observed.chain(precise) {
        if let Some((id, found, allowed)) = lacks(document, observable) {
            not_allowed(
                findings,
                (observable.place(), &path),
                found,
                &allowed,
                &format!("state_shares({id})"),
            );
        }
    }
}

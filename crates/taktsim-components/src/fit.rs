//! Which values of a component `calibrate` may fit, and the numbers in each of them that
//! change (ADR-0073 §1): cycle and setup times, when a stop comes and how long it lasts, and
//! the shares of scrap and rework.
//!
//! Like [`improve`](crate::improve) it reads a component's parameters as the model writes
//! them, since the same key means the same in every type of station.

use taktsim_model::{Distribution, Format, Json, decode_str};
use taktsim_units::{Ratio, SimDuration};

use crate::run::{FitNumber, FitPart, FitShape, FitStep, FitValue};

type Entry = taktsim_model::Component;

/// The values of `component` that may be fitted, in the order of a station's cycle.
pub(crate) fn values(component: &Entry) -> Vec<FitValue> {
    let params = component.params_json();
    let mut all = Vec::new();
    for key in ["cycle_time", "inspection_time"] {
        all.extend(at(&params, &[key], time));
        all.extend(each_variant(&params, key, time));
    }
    all.extend(at(&params, &["setup", "per_variant"], time));
    all.extend(at(&params, &["setup", "matrix"], matrix));
    all.extend(at(&params, &["mtbf"], time));
    all.extend(at(&params, &["mttr"], time));
    all.extend(stops(&params));
    for key in ["scrap_rate", "rework_rate"] {
        all.extend(at(&params, &[key], share));
        all.extend(each_variant(&params, key, share));
        all.extend(at(&params, &["retest", key], share));
    }
    all
}

/// The numbers in a value that change, or none where nothing in it can.
type Parts = fn(&Json) -> Vec<FitPart>;

/// The value at `path`, unless it is absent or all its numbers are 0: no factor changes a 0.
fn at(params: &Json, path: &[&str], parts: Parts) -> Option<FitValue> {
    let mut from = params;
    for key in path {
        from = from.as_object()?.get(*key)?;
    }
    value(path, from, parts(from))
}

fn value(path: &[&str], from: &Json, parts: Vec<FitPart>) -> Option<FitValue> {
    let changes = parts.iter().any(|part| match part.number {
        FitNumber::Time(time) => time > SimDuration::ZERO,
        FitNumber::Count(count) => count > 0,
        FitNumber::Share(share) => share.as_percent() > 0.0,
        FitNumber::Plain(number) => number > 0.0,
    });
    changes.then(|| FitValue {
        path: path.iter().map(|&key| key.to_owned()).collect(),
        from: from.clone(),
        parts,
        shape: None,
    })
}

/// The values of single variants.
fn each_variant(params: &Json, key: &str, parts: Parts) -> Vec<FitValue> {
    let key = format!("{key}_by_variant");
    let variants = params.as_object().and_then(|of| of.get(&key)?.as_object());
    variants
        .into_iter()
        .flatten()
        .filter_map(|(variant, from)| value(&[&key, variant], from, parts(from)))
        .collect()
}

/// When each kind of stop comes, how long it lasts, and the shape of that time.
fn stops(params: &Json) -> Vec<FitValue> {
    let stops = params
        .as_object()
        .and_then(|of| of.get("stops")?.as_array());
    let mut all = Vec::new();
    for stop in stops.unwrap_or_default() {
        let Some(of) = stop.as_object() else { continue };
        let Some(name) = of.get("stop").and_then(Json::as_str) else {
            continue;
        };
        if let Some(from) = of.get("every") {
            all.extend(value(&["stops", name, "every"], from, every(from)));
        }
        if let Some(from) = of.get("duration") {
            all.extend(value(&["stops", name, "duration"], from, time(from)));
            all.extend(shape(name, from, of.contains_key("by")));
        }
    }
    all
}

/// The number that gives the distribution of a stop's length its shape, if it has one.
fn shape(stop: &str, duration: &Json, waits_for_people: bool) -> Option<FitValue> {
    let (key, number, family) = match read(duration)? {
        Distribution::LogNormal { sigma, .. } => ("sigma", sigma, FitShape::LogNormal),
        Distribution::Gamma { cv, .. } => ("cv", cv, FitShape::Gamma),
        Distribution::Weibull { shape, .. } => ("shape", shape, FitShape::Weibull),
        Distribution::Constant(_)
        | Distribution::Exponential { .. }
        | Distribution::Normal { .. }
        | Distribution::Uniform { .. }
        | Distribution::Triangular { .. }
        | Distribution::Erlang { .. } => return None,
    };
    let part = FitPart {
        path: Vec::new(),
        number: FitNumber::Plain(number),
    };
    let path = ["stops", stop, "duration", key];
    let found = value(&path, &Json::from(number), vec![part])?;
    Some(FitValue {
        shape: Some((family, waits_for_people)),
        ..found
    })
}

fn read(time: &Json) -> Option<Distribution> {
    decode_str(&time.to_string(), Format::Json).ok()
}

/// The times of a distribution, which keeps its shape when all of them change alike.
fn time(of: &Json) -> Vec<FitPart> {
    let Some(distribution) = read(of) else {
        return Vec::new();
    };
    let times: Vec<(Option<&str>, SimDuration)> = match distribution {
        Distribution::Constant(time) => vec![(None, time)],
        Distribution::Exponential { mean }
        | Distribution::LogNormal { mean, .. }
        | Distribution::Gamma { mean, .. }
        | Distribution::Erlang { mean, .. } => vec![(Some("mean"), mean)],
        Distribution::Normal { mean, sd } => vec![(Some("mean"), mean), (Some("sd"), sd)],
        Distribution::Uniform { min, max } => vec![(Some("min"), min), (Some("max"), max)],
        Distribution::Triangular { min, mode, max } => {
            vec![(Some("min"), min), (Some("mode"), mode), (Some("max"), max)]
        }
        Distribution::Weibull { scale, .. } => vec![(Some("scale"), scale)],
    };
    times
        .into_iter()
        .map(|(key, time)| FitPart {
            path: key
                .map(|key| FitStep::Key(key.to_owned()))
                .into_iter()
                .collect(),
            number: FitNumber::Time(time),
        })
        .collect()
}

/// The parts of what lies one step below.
fn below(step: &FitStep, mut parts: Vec<FitPart>) -> Vec<FitPart> {
    for part in &mut parts {
        part.path.insert(0, step.clone());
    }
    parts
}

/// The time or the number of cycles between two stops.
fn every(of: &Json) -> Vec<FitPart> {
    let entries = of.as_object().into_iter().flatten();
    entries
        .flat_map(|(key, value)| {
            let parts = match value.to_string().parse() {
                Ok(count) => vec![FitPart {
                    path: Vec::new(),
                    number: FitNumber::Count(count),
                }],
                Err(_) => time(value),
            };
            below(&FitStep::Key(key.clone()), parts)
        })
        .collect()
}

/// Every time of a changeover matrix.
fn matrix(of: &Json) -> Vec<FitPart> {
    let changes = of.as_array().unwrap_or_default().iter().enumerate();
    changes
        .filter_map(|(at, change)| {
            let parts = time(change.as_object()?.get("time")?);
            let parts = below(&FitStep::Key("time".to_owned()), parts);
            Some(below(&FitStep::Index(at), parts))
        })
        .flatten()
        .collect()
}

fn share(of: &Json) -> Vec<FitPart> {
    let share: Option<Ratio> = of.as_str().and_then(|text| text.parse().ok());
    let number = share.map(FitNumber::Share);
    let part = |number| FitPart {
        path: Vec::new(),
        number,
    };
    number.map(part).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use taktsim_model::{Format, Loader};

    use super::*;
    use crate::{Domain as _, Flow};

    const LINE: &str = r#"
format: "1.0"
model: {name: all, seed: 1}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: fitter, type: Operator, people: 1}
  - {id: source, type: Source, variants: {a: 50%, b: 50%}}
  - id: cut
    type: Machine
    cycle_time: {dist: normal, mean: 60s, sd: 5s}
    cycle_time_by_variant: {b: 50s}
    setup: {matrix: [{from: a, to: b, time: 10min}, {from: b, to: a, time: 0s}]}
    stops:
      - {stop: jam, every: {cycles: 9}, duration: {dist: gamma, mean: 1min, cv: 1}}
      - {stop: tool, every: {running_time: {dist: erlang, mean: 1h, k: 2}}, duration: {dist: weibull, scale: 2min, shape: 1.5}, by: fitter}
  - {id: weld, type: Machine, cycle_time: 45s, mtbf: {dist: exponential, mean: 2h}, mttr: 10min}
  - {id: check, type: Inspection, inspection_time: 20s, scrap_rate: 2%, rework_rate: 0%, rework_to: weld}
  - {id: sink, type: Sink}
flow: [[source, cut, weld, check, sink]]
"#;

    /// Each value with the numbers that change; what is 0 is left out.
    #[test]
    fn the_values_of_a_line() {
        let registry = crate::standard().unwrap();
        let model = Loader::new(registry.catalog())
            .load_str(LINE, Format::Yaml)
            .unwrap();
        let document = model.document();
        let mut found = Vec::new();
        for component in document.components() {
            for value in Flow::fit_values(component) {
                let parts: Vec<String> = value.parts.iter().map(|p| p.number.to_string()).collect();
                found.push(format!(
                    "{}.{}: {}{}",
                    component.id(),
                    value.path.join("."),
                    parts.join(" "),
                    match value.shape {
                        Some((_, true)) => " waits",
                        Some((_, false)) => " shape",
                        None => "",
                    }
                ));
            }
        }
        assert_eq!(
            found,
            [
                "cut.cycle_time: 1min 5s",
                "cut.cycle_time_by_variant.b: 50s",
                "cut.setup.matrix: 10min 0s",
                "cut.stops.jam.every: 9",
                "cut.stops.jam.duration: 1min",
                "cut.stops.jam.duration.cv: 1 shape",
                "cut.stops.tool.every: 1h",
                "cut.stops.tool.duration: 2min",
                "cut.stops.tool.duration.shape: 1.5 waits",
                "weld.cycle_time: 45s",
                "weld.mtbf: 2h",
                "weld.mttr: 10min",
                "check.inspection_time: 20s",
                "check.scrap_rate: 2%",
            ]
        );
    }

    /// The path of a number leads to it.
    #[test]
    fn a_path_leads_to_its_number() {
        let matrix = Json::Array(vec![Json::object([
            ("from", Json::from("a")),
            ("time", Json::from("3min")),
        ])]);
        let parts = super::matrix(&matrix);
        assert_eq!(parts.len(), 1);
        assert_eq!(
            parts[0].path,
            [FitStep::Index(0), FitStep::Key("time".into())]
        );
        assert!(read(&Json::from("no time")).is_none());
    }
}

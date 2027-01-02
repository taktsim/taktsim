//! What of a component could be made a little better, for `explain` (ADR-0071 §2): each value
//! of the model that a plant can work on, one step better, and the rows of a run that show
//! how much time it takes there today.
//!
//! It reads a component's parameters as the model writes them, since the same key means the
//! same in every type of station. A test holds the list against the keys of every type, so a
//! new key does not go by unseen.

use taktsim_model::{Distribution, Document, Encode, Format, Json, decode_str};
use taktsim_units::{Count, Ratio, SimDuration};

use crate::people;
use crate::run::{Evidence, ImprovedValue, Improvement};
use crate::state::{LineState, MachineState, PersonState, PieceState, SourceState};
use crate::{Buffer, Domain as _, Flow, Line, Source};

type Entry = taktsim_model::Component;

/// The improvements of `component`, in the order of a station's cycle.
pub(crate) fn improvements(document: &Document, component: &Entry) -> Vec<Improvement> {
    let params = component.params_json();
    let of = Component {
        document,
        id: component.id(),
        params: &params,
    };
    let mut all = Vec::new();
    all.extend(of.work("cycle_time"));
    all.extend(of.work("inspection_time"));
    all.extend(of.by_hand("load"));
    all.extend(of.by_hand("unload"));
    all.extend(of.setup());
    all.extend(of.repair());
    all.extend(of.stops());
    all.extend(of.rate("scrap_rate", "scrap"));
    all.extend(of.rate("rework_rate", "rework"));
    all.extend(of.time("takt", |of| {
        vec![
            of.share(of.id, LineState::Running.as_str(), true),
            of.share(of.id, LineState::Overrun.as_str(), false),
        ]
    }));
    all.extend(of.capacity(component));
    all.extend(of.people());
    all.extend(of.time("walking_time", |of| {
        vec![of.share(of.id, PersonState::Walking.as_str(), true)]
    }));
    all.extend(of.pieces());
    all.extend(of.time("return_time", |of| {
        vec![of.share(of.id, PieceState::Returning.as_str(), true)]
    }));
    all.extend(of.time("interarrival", Component::waits_for_arrivals));
    all
}

/// One component and its parameters.
struct Component<'a> {
    document: &'a Document,
    id: &'a str,
    params: &'a Json,
}

impl Component<'_> {
    fn param(&self, key: &str) -> Option<&Json> {
        self.params.as_object()?.get(key)
    }

    fn state(&self, state: MachineState, limits: bool) -> Evidence {
        self.share(self.id, state.as_str(), limits)
    }

    /// The share of its time that `id` is in `state`.
    fn share(&self, id: &str, state: &str, limits: bool) -> Evidence {
        let _ = self;
        evidence("state_shares", id, &[("state", state)], limits)
    }

    /// The working time of a cycle, with those of single variants.
    fn work(&self, key: &'static str) -> Option<Improvement> {
        let mut values = Vec::new();
        values.extend(self.value(&[key], &shorter_time));
        let by_variant = format!("{key}_by_variant");
        values.extend(self.value(&[&by_variant], &shorter_times));
        improvement(
            key,
            None,
            values,
            vec![self.state(MachineState::Busy, true)],
        )
    }

    /// Loading or unloading by people.
    fn by_hand(&self, key: &'static str) -> Option<Improvement> {
        improvement(
            key,
            None,
            self.value(&[key, "time"], &shorter_time),
            vec![
                self.state(MachineState::Busy, true),
                self.state(MachineState::Unattended, true),
            ],
        )
    }

    /// Changeovers, of a station or of a whole Line. Their matrix is one value to set, as a
    /// path goes through mappings only.
    fn setup(&self) -> Option<Improvement> {
        let better = |changes: &Json| {
            let changes = changes.as_array()?.iter().map(|change| {
                let time = change.as_object()?.get("time")?;
                Some(change.clone().with("time", &shorter_time(time)?))
            });
            Some(Json::Array(changes.collect::<Option<_>>()?))
        };
        let mut values = Vec::new();
        values.extend(self.value(&["setup", "per_variant"], &shorter_time));
        values.extend(self.value(&["setup", "matrix"], &better));
        improvement(
            "setup",
            None,
            values,
            vec![
                evidence("setup_share", self.id, &[], true),
                evidence("setups", self.id, &[], true),
            ],
        )
    }

    fn repair(&self) -> Option<Improvement> {
        improvement(
            "mttr",
            None,
            self.value(&["mttr"], &shorter_time),
            vec![self.state(MachineState::Down, true)],
        )
    }

    /// Each kind of stop, shorter: rarer stops would save much the same time, and the two
    /// could not be told apart.
    fn stops(&self) -> Vec<Improvement> {
        let stops = self.param("stops").and_then(Json::as_array);
        let names = stops.unwrap_or_default().iter().filter_map(|stop| {
            let name = stop.as_object()?.get("stop")?.as_str()?;
            let time = stop.as_object()?.get("duration")?;
            Some((name, time))
        });
        names
            .filter_map(|(name, time)| {
                let value = improved(&["stops", name, "duration"], time, &shorter_time);
                let of_stop = |kpi| evidence(kpi, self.id, &[("stop", name)], true);
                improvement(
                    "stops",
                    Some(name.to_owned()),
                    value,
                    vec![of_stop("stop_share"), of_stop("stops")],
                )
            })
            .collect()
    }

    /// The share of units that an inspection scraps or sends to rework.
    fn rate(&self, key: &'static str, outcome: &str) -> Option<Improvement> {
        let by_variant = format!("{key}_by_variant");
        let mut values = Vec::new();
        values.extend(self.value(&[key], &lower_rate));
        values.extend(self.value(&[&by_variant], &|rates| each(rates, &lower_rate)));
        values.extend(self.value(&["retest", key], &lower_rate));
        let shown = evidence("outcome_shares", self.id, &[("outcome", outcome)], true);
        improvement(key, None, values, vec![shown])
    }

    /// A time that is one key, with what shows it.
    fn time(
        &self,
        key: &'static str,
        shown: impl Fn(&Self) -> Vec<Evidence>,
    ) -> Option<Improvement> {
        improvement(key, None, self.value(&[key], &shorter_time), shown(self))
    }

    /// More places in a buffer, or in a station that has more than one: a second place in a
    /// station of one is a second machine, which is no small step.
    fn capacity(&self, component: &Entry) -> Option<Improvement> {
        let is_buffer = component.params::<Buffer>().is_some();
        let places: Count = self.param("capacity")?.as_str()?.parse().ok()?;
        if !is_buffer && places.get() < 2 {
            return None;
        }
        let value = self.value(&["capacity"], &|_| {
            Some(Json::from(Count::new(more(places.get())).to_string()))
        });
        let shown = if is_buffer {
            // Whoever gives to it stands blocked when it is full. That shows it for certain
            // only if each of them has such a state.
            let before: Vec<(&Entry, Option<&str>)> = self
                .before(self.id)
                .into_iter()
                .map(|entry| (entry, blocked_state(entry)))
                .collect();
            let all = before.iter().all(|(_, state)| state.is_some());
            before
                .into_iter()
                .filter_map(|(entry, state)| Some(self.share(entry.id(), state?, all)))
                .collect()
        } else {
            vec![self.state(MachineState::Busy, true)]
        };
        improvement("capacity", None, value, shown)
    }

    /// One more person in a group, or a tenth more: what stations wait for shows whether
    /// there are too few.
    fn people(&self) -> Option<Improvement> {
        let mut shown = vec![
            self.share(self.id, PersonState::Busy.as_str(), false),
            self.share(self.id, PersonState::Walking.as_str(), false),
        ];
        for entry in self.document.components() {
            let tasks = people::tasks(self.document, entry);
            let served = tasks
                .iter()
                .any(|(_, by)| by.groups().iter().any(|group| group.id() == self.id));
            if served {
                shown.push(self.share(entry.id(), MachineState::Unattended.as_str(), true));
            }
        }
        improvement("people", None, self.value(&["people"], &more_of), shown)
    }

    /// One more piece of an equipment, or a tenth more.
    fn pieces(&self) -> Option<Improvement> {
        let mut shown = vec![self.share(self.id, PieceState::Held.as_str(), false)];
        for entry in self.document.components() {
            if Flow::equipment(entry)
                .iter()
                .any(|need| need.equipment == self.id)
            {
                shown.push(self.share(entry.id(), MachineState::Unequipped.as_str(), true));
            }
        }
        improvement("count", None, self.value(&["count"], &more_of), shown)
    }

    /// The stations that a Source reaches at once or through buffers: how long they wait for
    /// it. One that has several before it waits for the others too.
    fn waits_for_arrivals(&self) -> Vec<Evidence> {
        let mut first: Vec<&str> = Vec::new();
        let mut open = vec![self.id];
        let mut seen: Vec<&str> = Vec::new();
        while let Some(id) = open.pop() {
            for entry in self.after(id) {
                if seen.contains(&entry.id()) {
                    continue;
                }
                seen.push(entry.id());
                if entry.params::<Buffer>().is_some() {
                    open.push(entry.id());
                } else if crate::flow::is_station(entry) {
                    first.push(entry.id());
                }
            }
        }
        let states = [MachineState::Idle, MachineState::Starved];
        first
            .into_iter()
            .flat_map(|id| states.map(|state| self.share(id, state.as_str(), true)))
            .collect()
    }

    /// The components that give to `id`, an inspection that sends rework there included, in
    /// model order.
    fn before(&self, id: &str) -> Vec<&Entry> {
        let gives = |entry: &&Entry| {
            self.document.flow().iter().any(|edge| {
                edge.to().iter().any(|to| to.id() == id)
                    && edge.from().iter().any(|from| from.id() == entry.id())
            }) || Flow::sends_back_to(entry).as_deref() == Some(id)
        };
        self.document.components().iter().filter(gives).collect()
    }

    /// The components that `id` has an edge to, in model order.
    fn after(&self, id: &str) -> Vec<&Entry> {
        let takes = |entry: &&Entry| {
            self.document.flow().iter().any(|edge| {
                edge.from().iter().any(|from| from.id() == id)
                    && edge.to().iter().any(|to| to.id() == entry.id())
            })
        };
        self.document.components().iter().filter(takes).collect()
    }

    /// The value at `path` below the component, one step better.
    fn value(
        &self,
        path: &[&str],
        better: &dyn Fn(&Json) -> Option<Json>,
    ) -> Option<ImprovedValue> {
        let (first, rest) = path.split_first()?;
        let mut value = self.param(first)?;
        for key in rest {
            value = value.as_object()?.get(*key)?;
        }
        improved(path, value, better)
    }
}

/// `None` where nothing gets better, such as a time of zero.
fn improved(
    path: &[&str],
    from: &Json,
    better: &dyn Fn(&Json) -> Option<Json>,
) -> Option<ImprovedValue> {
    let to = better(from)?;
    (to != *from).then(|| ImprovedValue {
        path: path.iter().map(|&key| key.to_owned()).collect(),
        from: from.clone(),
        to,
    })
}

fn improvement(
    what: &'static str,
    of: Option<String>,
    values: impl IntoIterator<Item = ImprovedValue>,
    evidence: Vec<Evidence>,
) -> Option<Improvement> {
    let values: Vec<ImprovedValue> = values.into_iter().collect();
    (!values.is_empty()).then_some(Improvement {
        what,
        of,
        values,
        evidence,
    })
}

fn evidence(kpi: &str, id: &str, labels: &[(&str, &str)], limits: bool) -> Evidence {
    // A row with a label names its component too.
    let resource = (!labels.is_empty()).then_some(("resource", id));
    Evidence {
        metric: format!("{kpi}({id})"),
        labels: labels
            .iter()
            .copied()
            .chain(resource)
            .map(|(label, value)| (label.to_owned(), value.to_owned()))
            .collect(),
        limits,
    }
}

/// The state in which a component waits for room behind it, if it has states.
fn blocked_state(entry: &Entry) -> Option<&'static str> {
    if crate::flow::is_station(entry) {
        Some(MachineState::Blocked.as_str())
    } else if entry.params::<Source>().is_some() {
        Some(SourceState::Blocked.as_str())
    } else if entry.params::<Line>().is_some() {
        Some(LineState::Blocked.as_str())
    } else {
        None
    }
}

/// Each value of a mapping, better.
fn each(of: &Json, better: &dyn Fn(&Json) -> Option<Json>) -> Option<Json> {
    let entries = of.as_object()?.iter();
    let entries = entries.map(|(key, value)| Some((key.clone(), better(value)?)));
    Some(Json::Object(entries.collect::<Option<_>>()?))
}

fn shorter_times(times: &Json) -> Option<Json> {
    each(times, &shorter_time)
}

/// A time a tenth shorter; a distribution keeps its shape.
fn shorter_time(time: &Json) -> Option<Json> {
    let time: Distribution = decode_str(&time.to_string(), Format::Json).ok()?;
    let cut = |time: SimDuration| {
        let nanos = time.as_nanos();
        SimDuration::from_nanos(nanos - nanos / 10)
    };
    let shorter = match time {
        Distribution::Constant(time) => Distribution::Constant(cut(time)),
        Distribution::Exponential { mean } => Distribution::Exponential { mean: cut(mean) },
        Distribution::Normal { mean, sd } => Distribution::Normal {
            mean: cut(mean),
            sd: cut(sd),
        },
        Distribution::LogNormal { mean, sigma } => Distribution::LogNormal {
            mean: cut(mean),
            sigma,
        },
        Distribution::Uniform { min, max } => Distribution::Uniform {
            min: cut(min),
            max: cut(max),
        },
        Distribution::Triangular { min, mode, max } => Distribution::Triangular {
            min: cut(min),
            mode: cut(mode),
            max: cut(max),
        },
        Distribution::Gamma { mean, cv } => Distribution::Gamma {
            mean: cut(mean),
            cv,
        },
        Distribution::Erlang { mean, k } => Distribution::Erlang { mean: cut(mean), k },
        Distribution::Weibull { scale, shape } => Distribution::Weibull {
            scale: cut(scale),
            shape,
        },
    };
    Some(shorter.encode())
}

/// A share a tenth lower: 2 % becomes 1.8 %.
fn lower_rate(rate: &Json) -> Option<Json> {
    let rate: Ratio = rate.as_str()?.parse().ok()?;
    // To a millionth of a percent, so that no digits of the binary number show.
    let percent = (rate.as_percent() * 900_000.0).round() / 1e6;
    Some(Ratio::from_percent(percent).ok()?.encode())
}

/// A number a tenth higher, and by one at least.
const fn more(count: u64) -> u64 {
    let tenth = count / 10;
    count.saturating_add(if tenth == 0 { 1 } else { tenth })
}

fn more_of(count: &Json) -> Option<Json> {
    let count: u64 = count.to_string().parse().ok()?;
    Some(Json::from(more(count)))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use taktsim_model::Loader;

    use super::*;

    /// Keys that stand for no improvement, each with the reason.
    const NOT_IMPROVED: [(&str, &str); 36] = [
        ("id", "a name"),
        ("type", "a name"),
        ("attaches", "which equipment"),
        ("releases", "which equipment"),
        ("uses", "which equipment"),
        ("cycle_by", "who does it"),
        ("inspect_by", "who does it"),
        ("repair_by", "who does it"),
        ("mtbf", "`mttr` stands for the time lost"),
        ("ideal_cycle_time", "what the time is measured against"),
        (
            "ideal_cycle_time_by_variant",
            "what the time is measured against",
        ),
        ("ideal_inspection_time", "what the time is measured against"),
        (
            "ideal_inspection_time_by_variant",
            "what the time is measured against",
        ),
        ("produces", "what is made"),
        ("gives", "what is made"),
        ("takes", "what is made"),
        ("rework_to", "the way of the units"),
        ("max_reworks", "a rule"),
        ("discipline", "a rule"),
        ("release_rule", "a rule"),
        ("stations", "the shape of the line"),
        ("batch", "how orders come"),
        ("due_in", "how orders come"),
        ("material", "how orders come"),
        ("priority", "how orders come"),
        ("priority_mix", "how orders come"),
        ("sequence", "how orders come"),
        ("variants", "how orders come"),
        ("missing", "the people, not the line"),
        ("holidays", "the working time"),
        ("pattern", "the working time"),
        // Parts of an improvement under another key.
        ("cycle_time_by_variant", "with `cycle_time`"),
        ("inspection_time_by_variant", "with `inspection_time`"),
        ("scrap_rate_by_variant", "with `scrap_rate`"),
        ("rework_rate_by_variant", "with `rework_rate`"),
        ("retest", "with `scrap_rate` and `rework_rate`"),
    ];

    /// A line in which each value that can be improved stands once at least.
    const ALL: &str = r#"
format: "1.0"
model: {name: all, seed: 1}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: people, type: Operator, people: 2, walking_time: 10s}
  - {id: pallets, type: Equipment, count: 25, return_time: {dist: uniform, min: 10s, max: 20s}}
  - {id: source, type: Source, interarrival: {dist: exponential, mean: 100s}, variants: {a: 50%, b: 50%}}
  - {id: in, type: Buffer, capacity: 5 parts}
  - id: cut
    type: Machine
    cycle_time: {dist: normal, mean: 60s, sd: 5s}
    cycle_time_by_variant: {b: {dist: weibull, scale: 50s, shape: 2}}
    load: {time: 10s, by: people}
    unload: {time: 20s, by: people}
    setup: {per_variant: 4min, matrix: [{from: a, to: b, time: 10min}]}
    attaches: pallets
    mtbf: 1h
    mttr: {dist: erlang, mean: 10min, k: 2}
  - id: oven
    type: Machine
    cycle_time: {dist: triangular, min: 40s, mode: 50s, max: 60s}
    capacity: 40 parts
    stops: [{stop: jam, every: {cycles: 9}, duration: {dist: gamma, mean: 1min, cv: 1}}]
  - {id: buffer, type: Buffer, capacity: 30 parts}
  - {id: press, type: Machine, cycle_time: {dist: lognormal, mean: 50s, sigma: 0.2}}
  - {id: glue, type: Machine, cycle_time: 7s}
  - {id: pair, type: Line, stations: [press, glue], takt: 70s}
  - id: check
    type: Inspection
    inspection_time: 20s
    scrap_rate: 2%
    scrap_rate_by_variant: {b: 7%}
    rework_rate: 5%
    rework_to: oven
    retest: {scrap_rate: 1%, rework_rate: 0%}
    releases: pallets
  - {id: sink, type: Sink}
flow: [[source, in, cut, oven, buffer, press, glue, check, sink]]
"#;

    fn said() -> Vec<String> {
        let registry = crate::standard().unwrap();
        let loader = Loader::new(registry.catalog());
        let model = loader.load_str(ALL, Format::Yaml).unwrap();
        let document = model.document();
        let mut said = Vec::new();
        for entry in document.components() {
            for one in improvements(document, entry) {
                let of = one.of.map_or_else(String::new, |of| format!(" {of}"));
                let values: Vec<String> = one
                    .values
                    .iter()
                    .map(|v| format!("{}: {} -> {}", v.path.join("."), v.from, v.to))
                    .collect();
                let rows: Vec<String> = one
                    .evidence
                    .iter()
                    .map(|row| {
                        let labels: Vec<&str> = row
                            .labels
                            .iter()
                            .filter(|(label, _)| *label != "resource")
                            .map(|(_, value)| value.as_str())
                            .collect();
                        let mark = if row.limits { "!" } else { "" };
                        format!("{}[{}]{mark}", row.metric, labels.join(","))
                    })
                    .collect();
                said.push(format!(
                    "{}.{}{of} | {} | {}",
                    entry.id(),
                    one.what,
                    values.join("; "),
                    rows.join(" ")
                ));
            }
        }
        said
    }

    #[test]
    fn each_value_gets_one_step_better() {
        insta::assert_snapshot!(said().join("\n"));
    }

    /// Each key of a component is improved or is listed with why not, so that a new one is
    /// not forgotten.
    #[test]
    fn no_key_goes_by_unseen() {
        let improved: BTreeSet<String> = said()
            .iter()
            .filter_map(|line| Some(line.split_once('.')?.1.split(' ').next()?.to_owned()))
            .collect();
        let schema = crate::standard_schema().unwrap();
        for entry in schema["$defs"]["Component"]["oneOf"].as_array().unwrap() {
            let keys = &entry["properties"];
            let name = keys["type"]["const"].as_str().unwrap();
            for key in keys.as_object().unwrap().keys() {
                assert!(
                    improved.contains(key) || NOT_IMPROVED.iter().any(|(not, _)| not == key),
                    "`{key}` of {name}: can a plant improve it?"
                );
            }
        }
    }
}

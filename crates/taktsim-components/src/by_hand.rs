//! The work people do in a cycle: a whole cycle by hand, and loading and unloading while
//! the station runs alone in between (ADR-0068 §8).

use taktsim_core::random::{DurationDistribution, Stream};
use taktsim_core::{ComponentError, Context};
use taktsim_model::{
    ComponentRef, Decode, Decoder, Distribution, Encode, Fields, Json, Node, Record, Schemas,
    Segment,
};
use taktsim_units::{Count, SimDuration};

use crate::clock;
use crate::flow::FlowShared;
use crate::machine::{mean_of, sampler};
use crate::message::{FlowMessage, StationTask};
use crate::params::{draws, not_zero};
use crate::people::By;
use crate::run::{BuildError, Wiring};

/// The time of a [`Handling`].
#[derive(Debug, Clone, Copy)]
struct HandlingTime(Distribution);

impl Decode for HandlingTime {
    const EXPECTED: &'static str = Distribution::EXPECTED;
    const EXAMPLE: &'static str = "10s";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        not_zero::<Self>(node, cx).map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<Distribution>().with(
            "description",
            &"The time it takes for one unit, from when its people are there, drawn when the \
              cycle starts. Not in `cycle_time`: it comes on top.",
        )
    }
}

/// `load` or `unload`: how long it takes, and who does it.
#[derive(Debug, Clone)]
struct Handling {
    time: Distribution,
    by: By,
}

impl Record for Handling {
    const EXPECTED: &'static str = "a time and who does it, such as `{time: 10s, by: workers}`";
    const EXAMPLE: &'static str = "{time: 10s, by: workers}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let time = fields.required::<HandlingTime>("time");
        let by = fields.required::<By>("by");
        Some(Self {
            time: time?.0,
            by: by?,
        })
    }
}

impl Encode for Handling {
    fn encode(&self) -> Json {
        Json::object([])
            .with("by", &self.by)
            .with("time", &self.time)
    }
}

/// The key `load`.
#[derive(Debug)]
struct Load(Handling);

impl Decode for Load {
    const EXPECTED: &'static str = <Handling as Record>::EXPECTED;
    const EXAMPLE: &'static str = <Handling as Record>::EXAMPLE;

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        Handling::decode(node, cx).map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<Handling>().with(
            "description",
            &"People put each unit in before the station works on it, which it then does alone. \
              Needs a `capacity` of 1. Absent: loading takes no time, or is part of the time of \
              the cycle.",
        )
    }
}

/// The key `unload`.
#[derive(Debug)]
struct Unload(Handling);

impl Decode for Unload {
    const EXPECTED: &'static str = <Handling as Record>::EXPECTED;
    const EXAMPLE: &'static str = <Handling as Record>::EXAMPLE;

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        Handling::decode(node, cx).map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<Handling>().with(
            "description",
            &"People take each unit out once the station is done with it, and only then is it \
              finished. The station waits for them with the unit in it. Needs a `capacity` of 1. \
              Absent: unloading takes no time, or is part of the time of the cycle.",
        )
    }
}

/// The keys of a station for what people do in each cycle.
#[derive(Debug, Clone)]
pub(crate) struct ByHand {
    /// Who does the whole cycle: `cycle_by`, or `inspect_by` of an Inspection.
    cycle: Option<By>,
    load: Option<Handling>,
    unload: Option<Handling>,
}

impl ByHand {
    /// Reads the keys; `cycle_by` is the one for the cycle, beside `cycle_time`.
    pub(crate) fn read(
        fields: &mut Fields<'_, '_>,
        (cycle_by, cycle_time): (&'static str, &'static str),
    ) -> Option<Self> {
        let cycle = fields.optional::<By>(cycle_by);
        let load = fields.optional::<Load>("load");
        let unload = fields.optional::<Unload>("unload");
        fields.describe_key(
            cycle_by,
            &format!(
                "Who does the work of `{cycle_time}` by hand: it goes on only while they are \
                 there. With a `load` or `unload`, each step is a task of its own, and in \
                 between its people may go to a station that has waited longer; for one visit \
                 without a break, put the times of both into `{cycle_time}`. Needs a \
                 `capacity` of 1. Absent: the station works alone."
            ),
        );
        Some(Self {
            cycle: cycle?,
            load: load?.map(|load| load.0),
            unload: unload?.map(|unload| unload.0),
        })
    }

    /// Whether people do nothing in a cycle.
    pub(crate) const fn is_none(&self) -> bool {
        self.cycle.is_none() && self.load.is_none() && self.unload.is_none()
    }

    /// Refuses a `capacity` above one: who is where, and for which of several units, is not
    /// said. Returns whether it fits.
    pub(crate) fn fits(&self, capacity: Option<Count>, fields: &mut Fields<'_, '_>) -> bool {
        let capacity = capacity.map_or(1, Count::get);
        if self.is_none() || capacity == 1 {
            return true;
        }
        let Some(node) = fields.entry("capacity").map(|entry| entry.value().clone()) else {
            return true;
        };
        fields
            .decoder()
            .within(Segment::Key("capacity".to_owned()), |cx| {
                cx.not_allowed(
                    &node,
                    format!("{capacity} parts at a station where people work in each cycle"),
                    "1 part, or no `capacity`: for several places that people serve, write as many \
                 stations",
                    "1 part",
                );
            });
        false
    }

    /// The tasks and who does them.
    pub(crate) fn tasks(&self) -> impl Iterator<Item = (StationTask, &By)> {
        let load = self.load.as_ref().map(|load| (StationTask::Load, &load.by));
        let cycle = self.cycle.as_ref().map(|by| (StationTask::Cycle, by));
        let unload = self.unload.as_ref();
        let unload = unload.map(|unload| (StationTask::Unload, &unload.by));
        [load, cycle, unload].into_iter().flatten()
    }

    /// The groups of people its keys name.
    pub(crate) fn groups_named(&self) -> impl Iterator<Item = &ComponentRef> {
        self.tasks().flat_map(|(_, by)| by.groups())
    }

    /// Whether any of its times is drawn.
    pub(crate) fn draws_random(&self) -> bool {
        let Self {
            cycle: _,
            load,
            unload,
        } = self;
        [load, unload]
            .into_iter()
            .flatten()
            .any(|handling| draws(&handling.time))
    }

    /// The mean time a unit takes, whose cycle takes `mean`: loading and unloading come on
    /// top.
    pub(crate) fn mean_with(&self, mean: SimDuration) -> SimDuration {
        [&self.load, &self.unload]
            .into_iter()
            .flatten()
            .fold(mean, |sum, handling| {
                sum.checked_add(mean_of(&handling.time))
                    .unwrap_or(SimDuration::MAX)
            })
    }

    /// `station` with its keys.
    pub(crate) fn encode_into(&self, cycle_by: &str, station: Json) -> Json {
        station
            .with_optional(cycle_by, self.cycle.as_ref())
            .with_optional("load", self.load.as_ref())
            .with_optional("unload", self.unload.as_ref())
    }

    /// The steps of its cycles, if people do any of them, or if they `can_wait` for
    /// something else.
    pub(crate) fn at_run_time(
        &self,
        can_wait: bool,
        wiring: &Wiring<'_, FlowShared>,
    ) -> Result<Option<Box<Steps>>, BuildError> {
        if self.is_none() && !can_wait {
            return Ok(None);
        }
        let time = |handling: &Option<Handling>| {
            handling
                .as_ref()
                .map(|handling| sampler(&handling.time, wiring.path()))
                .transpose()
        };
        Ok(Some(Box::new(Steps {
            load: time(&self.load)?,
            unload: time(&self.unload)?,
            streams: (None, None),
            now: StationTask::Cycle,
            to_come: Vec::new(),
        })))
    }
}

/// A step of a cycle, and its time: `None` is longer than the clock.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Step {
    task: StationTask,
    pub(crate) time: Option<SimDuration>,
}

/// The time of a step from its own stream.
fn draw_step(
    time: &DurationDistribution,
    stream: &mut Option<Stream>,
) -> Result<Option<SimDuration>, ComponentError> {
    let Some(stream) = stream else {
        return Err(ComponentError::Unexpected {
            state: "a cycle before the station started",
            event: "start".to_owned(),
        });
    };
    clock::draw(time, stream)
}

/// The steps of a cycle, one after the other: loading, the work, unloading.
pub(crate) struct Steps {
    load: Option<DurationDistribution>,
    unload: Option<DurationDistribution>,
    /// The `loading_time` and `unloading_time` streams, once started, for each step it has.
    streams: (Option<Stream>, Option<Stream>),
    /// The step that the unit in its cycle is in.
    now: StationTask,
    /// The steps after it, the next one last.
    to_come: Vec<Step>,
}

impl Steps {
    /// Takes the streams.
    pub(crate) fn start(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        if self.load.is_some() {
            self.streams.0 = Some(ctx.stream("loading_time")?);
        }
        if self.unload.is_some() {
            self.streams.1 = Some(ctx.stream("unloading_time")?);
        }
        Ok(())
    }

    /// A cycle starts whose work takes `work`. Returns what all its steps take together,
    /// and the first one.
    pub(crate) fn begin(
        &mut self,
        work: Option<SimDuration>,
    ) -> Result<(Option<SimDuration>, Option<SimDuration>), ComponentError> {
        self.to_come.clear();
        if let Some(time) = &self.unload {
            let time = draw_step(time, &mut self.streams.1)?;
            self.to_come.push(Step {
                task: StationTask::Unload,
                time,
            });
        }
        self.to_come.push(Step {
            task: StationTask::Cycle,
            time: work,
        });
        if let Some(time) = &self.load {
            let time = draw_step(time, &mut self.streams.0)?;
            self.to_come.push(Step {
                task: StationTask::Load,
                time,
            });
        }
        let all = self
            .to_come
            .iter()
            .try_fold(SimDuration::ZERO, |sum, step| {
                sum.checked_add(step.time?).ok()
            });
        Ok((all, self.next().map_or(work, |step| step.time)))
    }

    /// The cycle of a unit goes on that was under way when the run started: `left` of its
    /// work, then its unloading. Loading is over (ADR-0076 §2).
    pub(crate) fn go_on(
        &mut self,
        left: SimDuration,
    ) -> Result<(Option<SimDuration>, Option<SimDuration>), ComponentError> {
        self.to_come.clear();
        self.now = StationTask::Cycle;
        let Some(time) = &self.unload else {
            return Ok((Some(left), Some(left)));
        };
        let time = draw_step(time, &mut self.streams.1)?;
        if left == SimDuration::ZERO {
            self.now = StationTask::Unload;
            return Ok((time, time));
        }
        self.to_come.push(Step {
            task: StationTask::Unload,
            time,
        });
        let all = time.and_then(|time| left.checked_add(time).ok());
        Ok((all, Some(left)))
    }

    /// The next step begins, if there is one.
    pub(crate) fn next(&mut self) -> Option<Step> {
        let step = self.to_come.pop()?;
        self.now = step.task;
        Some(step)
    }

    /// The step under way.
    pub(crate) const fn now(&self) -> StationTask {
        self.now
    }

    /// Whether the cycle ends with this step.
    pub(crate) const fn is_last(&self) -> bool {
        self.to_come.is_empty()
    }
}

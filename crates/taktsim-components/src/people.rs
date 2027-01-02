//! Who does a task of a station, as the model says it, and how the station asks for them
//! (ADR-0068 §1 to §3). The people themselves are in `operator`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use taktsim_core::{ComponentError, ComponentId, Context};
use taktsim_model::{
    Component as Entry, ComponentRef, Decode, Decoder, Document, Encode, FieldPath, Fields,
    Findings, Json, LoadErrorKind, Location, Node, Place, Record, Schemas, Segment, Value,
};

use crate::flow::{FlowShared, stop_kinds, tasks_beside_stops};
use crate::message::{FlowMessage, StationTask};
use crate::operator::Operator;

/// The most people of one group, and the most that one task needs.
pub(crate) const MAX_PEOPLE: u16 = 1_000;

/// A number of people: from 1 to [`MAX_PEOPLE`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct People(pub(crate) u16);

impl Decode for People {
    const EXPECTED: &'static str = "a whole number of people from 1 to 1000, such as `2`";
    const EXAMPLE: &'static str = "2";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Int(number) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if let Ok(people @ 1..=MAX_PEOPLE) = u16::try_from(*number) {
            return Some(Self(people));
        }
        cx.not_allowed(
            node,
            number.to_string(),
            "from 1 to 1000 people",
            Self::EXAMPLE,
        );
        None
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas
            .of::<u64>()
            .with("minimum", &1_u32)
            .with("maximum", &u32::from(MAX_PEOPLE))
    }
}

/// The groups that can do a task: one id, or a list of at least one, each once.
#[derive(Debug, Clone)]
struct Groups(Vec<ComponentRef>);

impl Groups {
    fn encoded(&self) -> Json {
        match self.0.as_slice() {
            [only] => only.encode(),
            several => Json::Array(several.iter().map(Encode::encode).collect()),
        }
    }
}

impl Decode for Groups {
    const EXPECTED: &'static str = "an Operator, or a list of them such as `[setter, fitters]`";
    const EXAMPLE: &'static str = "fitters";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        match node.value() {
            Value::Str(_) => ComponentRef::decode(node, cx).map(|group| Self(vec![group])),
            Value::List(items) => {
                if items.is_empty() {
                    let kind = LoadErrorKind::TooFew {
                        what: "the groups that can do a task",
                        min: 1,
                        found: 0,
                        example: "[fitters]",
                    };
                    cx.error(node.start(), kind);
                    return None;
                }
                let groups = Vec::<ComponentRef>::decode(node, cx)?;
                let mut seen = BTreeSet::new();
                for (i, (item, group)) in items.iter().zip(&groups).enumerate() {
                    if !seen.insert(group.id()) {
                        let id = group.id().to_owned();
                        cx.within(Segment::Index(i), |cx| {
                            cx.error(item.start(), LoadErrorKind::Repeated { id });
                        });
                        return None;
                    }
                }
                Some(Self(groups))
            }
            Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Map(_) => {
                cx.wrong_type::<Self>(node);
                None
            }
        }
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([("anyOf", Json::Array(one_or_a_list(schemas).into()))])
    }
}

/// The schemas of one group, and of a list of groups.
fn one_or_a_list(schemas: &mut Schemas) -> [Json; 2] {
    let id = schemas.of::<ComponentRef>();
    let list = Json::object([
        ("type", Json::from("array")),
        ("items", id.clone()),
        ("minItems", Json::from(1)),
        ("uniqueItems", Json::from(true)),
    ]);
    [id, list]
}

/// Several people for one task, written out.
struct Several {
    people: People,
    /// Where `people` is written.
    at: Location,
    of: Groups,
}

impl Record for Several {
    const EXPECTED: &'static str = "people for a task such as `{people: 2, of: fitters}`";
    const EXAMPLE: &'static str = "{people: 2, of: fitters}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let people = fields.required::<People>("people");
        let of = fields.required::<Groups>("of");
        fields.describe_key(
            "people",
            "How many people the task needs, all at once: it starts when the last one is there.",
        );
        let at = fields.entry("people").map(|entry| entry.value().start());
        Some(Self {
            people: people?,
            at: at?,
            of: of?,
        })
    }
}

/// Who does a task: `by`, and `repair_by` beside `mttr`.
#[derive(Debug, Clone)]
pub(crate) struct By {
    people: u16,
    /// Where that number is written; not part of the model.
    people_at: Option<Location>,
    of: Groups,
}

impl By {
    /// How many people it needs at once.
    pub(crate) const fn people(&self) -> u16 {
        self.people
    }

    /// The groups that can do it, the preferred one first.
    pub(crate) fn groups(&self) -> &[ComponentRef] {
        &self.of.0
    }
}

impl Decode for By {
    const EXPECTED: &'static str =
        "who does it: an Operator, a list of them, or `{people: 2, of: fitters}`";
    const EXAMPLE: &'static str = "fitters";
    const SCHEMA_NAME: Option<&'static str> = Some("By");

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        match node.value() {
            Value::Map(_) => Several::decode(node, cx).map(|several| Self {
                people: several.people.0,
                people_at: Some(several.at),
                of: several.of,
            }),
            Value::Str(_) | Value::List(_) => Groups::decode(node, cx).map(|of| Self {
                people: 1,
                people_at: None,
                of,
            }),
            Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) => {
                cx.wrong_type::<Self>(node);
                None
            }
        }
    }

    fn schema(schemas: &mut Schemas) -> Json {
        let [id, list] = one_or_a_list(schemas);
        let several = schemas.of::<Several>();
        Json::object([
            ("anyOf", Json::Array(vec![id, list, several])),
            (
                "description",
                Json::from(
                    "Who does it: an Operator; several, of which the first that can go goes; or \
                     `{people: 2, of: fitters}` for a task that needs more than one person. The \
                     time of the task begins when they are there, and until then the station is \
                     `unattended`. So leave their way and the wait for them out of that time: a \
                     plant's records often have both in it, and they would count twice. Absent: \
                     the task needs nobody.",
                ),
            ),
        ])
    }
}

impl Encode for By {
    /// One spelling for each meaning.
    fn encode(&self) -> Json {
        if self.people == 1 {
            return self.of.encoded();
        }
        Json::object([
            ("of", self.of.encoded()),
            ("people", Json::from(u64::from(self.people))),
        ])
    }
}

/// The tasks of `component` that people do, with who does them.
pub(crate) fn tasks<'d>(
    document: &'d Document,
    component: &'d Entry,
) -> BTreeMap<StationTask, &'d By> {
    let mut tasks = tasks_beside_stops(document, component);
    let kinds = stop_kinds(component)
        .into_iter()
        .flat_map(super::stops::StopKinds::iter);
    tasks.extend(kinds.enumerate().filter_map(|(place, kind)| {
        let place = u16::try_from(place).ok()?;
        Some((StationTask::Stop(place), kind.by()?))
    }));
    tasks
}

/// Checks that who does a task is an `Operator`, and that there are enough of them.
pub(crate) fn check(document: &Document, findings: &mut Findings) {
    let components: BTreeMap<&str, &Entry> =
        document.components().iter().map(|c| (c.id(), c)).collect();
    let example = document
        .components()
        .iter()
        .find(|c| c.params::<Operator>().is_some())
        .map_or("fitters", Entry::id);
    for component in document.components() {
        if let Some(group) = component.params::<Operator>()
            && group.misses_by_chance()
            && crate::shifts::followed(document, component.id()).is_none()
        {
            let id = component.id();
            let kind = LoadErrorKind::NotAllowed {
                found: format!("`missing` of `{id}`, which follows no calendar"),
                allowed: format!(
                    "`missing` with a calendar for `{id}` in `shifts`, as who is missing is \
                     drawn for each shift; or without `missing`"
                ),
                example: group.without_missing(id),
            };
            findings.error(component.place(), component.path(), kind);
        }
    }
    // The `setup` of a Line is a task of each of its stations: one mistake, one error.
    let mut checked = BTreeSet::new();
    for component in document.components() {
        for by in tasks(document, component).into_values() {
            let Some(first) = by.groups().first() else {
                continue;
            };
            if checked.insert(first.path().to_string()) {
                check_one(&components, by, example, findings);
            }
        }
    }
}

fn check_one(components: &BTreeMap<&str, &Entry>, by: &By, example: &str, findings: &mut Findings) {
    let mut there = 0_u64;
    for group in by.groups() {
        // An id that no component has is reported as such.
        let Some(entry) = components.get(group.id()) else {
            return;
        };
        let Some(operator) = entry.params::<Operator>() else {
            let kind = LoadErrorKind::NotAllowed {
                found: format!("`{}`, a {}", group.id(), entry.type_name()),
                allowed: "the id of an Operator, a group of people".to_owned(),
                example: example.to_owned(),
            };
            findings.error(group.place(), group.path(), kind);
            return;
        };
        there += u64::from(operator.people());
    }
    if u64::from(by.people) > there
        && let Some(first) = by.groups().first()
    {
        let kind = LoadErrorKind::NotAllowed {
            found: format!("a task that needs {} people", by.people),
            allowed: format!(
                "at most as many as its groups have together, which is {there}: a task that \
                 needs more would wait for ever"
            ),
            example: there.to_string(),
        };
        let place = by.people_at.map_or_else(
            || first.place().clone(),
            |at| Place::new(first.place().file().map(str::to_owned), at),
        );
        findings.error(&place, &path_of_people(first), kind);
    }
}

/// The path of `people`, from that of the first group in the `of` beside it.
fn path_of_people(first: &ComponentRef) -> FieldPath {
    let mut segments: Vec<Segment> = first.path().segments().to_vec();
    if matches!(segments.last(), Some(Segment::Index(_))) {
        segments.pop();
    }
    segments.pop();
    segments.push(Segment::Key("people".to_owned()));
    segments.into()
}

/// Who does a task, at run time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Crew {
    /// The groups that can do it, by position in [`PeoplePlan::groups`], the preferred one
    /// first.
    pub(crate) groups: Vec<usize>,
    /// How many it needs at once.
    pub(crate) people: u16,
}

/// A group, as the one that gives out people knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GroupPlan {
    pub(crate) id: String,
    pub(crate) people: u16,
    /// Whether working time has not begun for it at time zero.
    pub(crate) starts_off: bool,
}

/// All groups of people of a model, in its order, and what each station needs them for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PeoplePlan {
    pub(crate) groups: Vec<GroupPlan>,
    pub(crate) crews: BTreeMap<String, BTreeMap<StationTask, Crew>>,
}

impl PeoplePlan {
    /// The plan of `document`; `None` for a model without people.
    pub(crate) fn of(document: &Document, starts_off: impl Fn(&str) -> bool) -> Option<Arc<Self>> {
        let groups: Vec<GroupPlan> = document
            .components()
            .iter()
            .filter_map(|c| {
                Some(GroupPlan {
                    id: c.id().to_owned(),
                    people: c.params::<Operator>()?.people(),
                    starts_off: starts_off(c.id()),
                })
            })
            .collect();
        if groups.is_empty() {
            return None;
        }
        let position = |id: &str| groups.iter().position(|group| group.id == id);
        let mut crews = BTreeMap::new();
        for component in document.components() {
            let tasks: BTreeMap<StationTask, Crew> = tasks(document, component)
                .into_iter()
                .map(|(task, by)| {
                    let groups = by.groups().iter();
                    let crew = Crew {
                        groups: groups.filter_map(|group| position(group.id())).collect(),
                        people: by.people,
                    };
                    (task, crew)
                })
                .collect();
            if !tasks.is_empty() {
                crews.insert(component.id().to_owned(), tasks);
            }
        }
        Some(Arc::new(Self { groups, crews }))
    }
}

/// What a station has asked for.
#[derive(Debug, Clone, Copy)]
struct Call {
    number: u32,
    task: StationTask,
    needs: u16,
    /// How many are there.
    there: u16,
}

/// How a station asks for the people of its tasks: one task at a time.
#[derive(Debug)]
pub(crate) struct Caller {
    /// How many people each task needs, for those that need any.
    needs: BTreeMap<StationTask, u16>,
    /// The first group, which gives out the people of all, by name and once started.
    first: (String, Option<ComponentId>),
    call: Option<Call>,
    /// Calls so far, which numbers the next one.
    calls: u32,
}

impl Caller {
    /// Of the station `id`; `None` if people do none of its tasks.
    pub(crate) fn of(shared: &FlowShared, id: &str) -> Option<Box<Self>> {
        let plan = shared.people()?;
        let crews = plan.crews.get(id)?;
        Some(Box::new(Self {
            needs: crews
                .iter()
                .map(|(task, crew)| (*task, crew.people))
                .collect(),
            first: (plan.groups.first()?.id.clone(), None),
            call: None,
            calls: 0,
        }))
    }

    /// Finds whom to ask.
    pub(crate) fn connect(&mut self, ctx: &Context<'_, FlowMessage>) -> Result<(), ComponentError> {
        self.first.1 = Some(ctx.lookup(&self.first.0)?);
        Ok(())
    }

    /// Whether people do `task`.
    pub(crate) fn does(&self, task: StationTask) -> bool {
        self.needs.contains_key(&task)
    }

    /// Whether the work on `task` can go on: nobody is needed for it, or all are there.
    pub(crate) fn attends(&self, task: StationTask) -> bool {
        !self.does(task)
            || self
                .call
                .is_some_and(|call| call.task == task && call.there == call.needs)
    }

    /// Asks for the people of `task`, the one that needs some now, unless they have been
    /// asked for already, and lets those of any other go.
    pub(crate) fn want(
        &mut self,
        task: Option<StationTask>,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let wanted = task.and_then(|task| Some((task, *self.needs.get(&task)?)));
        if self.call.map(|call| call.task) == wanted.map(|(task, _)| task) {
            return Ok(());
        }
        self.let_go(ctx)?;
        if let Some((task, needs)) = wanted {
            let number = self.calls;
            self.calls = self.calls.wrapping_add(1);
            self.call = Some(Call {
                number,
                task,
                needs,
                there: 0,
            });
            self.tell(FlowMessage::PeopleWanted { call: number, task }, ctx)?;
        }
        Ok(())
    }

    /// Its task is over or stands still: its people are free, and it asks for no more.
    pub(crate) fn let_go(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        match self.call.take() {
            Some(call) => self.tell(FlowMessage::PeopleReleased { call: call.number }, ctx),
            None => Ok(()),
        }
    }

    fn tell(
        &self,
        message: FlowMessage,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        let Some(first) = self.first.1 else {
            return Err(ComponentError::Unexpected {
                state: "a task for people before the station started",
                event: format!("{message:?}"),
            });
        };
        ctx.send(first, message)?;
        Ok(())
    }

    /// One more of its people is there, unless the call was over by then.
    pub(crate) fn arrived(&mut self, number: u32) {
        if let Some(call) = self.call.as_mut().filter(|call| call.number == number) {
            call.there += 1;
        }
    }

    /// Its people have left, and it waits for others.
    pub(crate) fn left(&mut self, number: u32) {
        if let Some(call) = self.call.as_mut().filter(|call| call.number == number) {
            call.there = 0;
        }
    }

    /// Whether more have come than it asked for.
    pub(crate) fn has_too_many(&self) -> bool {
        self.call.is_some_and(|call| call.there > call.needs)
    }

    /// The task it has asked for people for.
    pub(crate) fn asks_for(&self) -> Option<StationTask> {
        self.call.map(|call| call.task)
    }
}

//! Why a component waits (ADR-0061 §4): what for, and on which others, with the state each
//! of them is in. It reads the [`Moment`](crate::Moment) and the flow of the model, and
//! names only what holds now; what caused it over a run is another question.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use taktsim_components::{Domain, Need, Registry, StationTask, WaitRoles};
use taktsim_core::ComponentId;
use taktsim_model::Document;

use crate::facts::Places;
use crate::moment::{ComponentNow, UnitNow};

pub(crate) mod standstill;

/// What a waiting component waits for.
///
/// ```
/// use taktsim_run::WaitReason;
///
/// assert_ne!(WaitReason::Room, WaitReason::LineEmpty);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WaitReason {
    /// A unit, or a part it needs beside the one it has: nothing that comes before it has
    /// one to give.
    Units,
    /// Room for the unit it has finished: what comes after it is full.
    Room,
    /// The next advance of its Line: its unit, or the one it is to get, moves on only with
    /// those of the other stations. It waits on the Line alone, and what keeps that is in
    /// the Line's own state and reason.
    ///
    /// The first station can say this and get nothing, where units also have another way past
    /// the Line: the machine with its unit is down or out of working time, and what another
    /// has finished is meant for the other way.
    Advance,
    /// A Line: one of its stations. Either it is not done though the takt is over, or it is
    /// the first, down or out of working time, so that nothing can come into an empty Line.
    LateStation,
    /// The first station of a Line that changes over as one: its next unit is of another
    /// variant, and those ahead of it must leave the Line first.
    LineEmpty,
    /// As [`LineEmpty`](Self::LineEmpty), but the Line is empty: its stations change over.
    LineChangeover,
    /// People: its task needs more of them than are there (ADR-0068 §4). It waits on the
    /// groups that can do the task, the preferred one first.
    People,
    /// Equipment: its unit has not all it needs, and others have it (ADR-0069 §4). It waits on
    /// the equipment that is missing.
    Equipment,
}

impl WaitReason {
    /// Its number in a recording, from 1.
    pub(crate) const fn code(self) -> u64 {
        match self {
            Self::Units => 1,
            Self::Room => 2,
            Self::Advance => 3,
            Self::LateStation => 4,
            Self::LineEmpty => 5,
            Self::LineChangeover => 6,
            Self::People => 7,
            Self::Equipment => 8,
        }
    }
}

/// Why a component waits.
///
/// A component that is down, out of working time or stopped waits for nothing and has no
/// `Waiting`; its state says why it stands still. That holds for a Line too: which of its
/// stations stops it shows in the states of its stations.
///
/// ```
/// use taktsim_components::Flow;
/// use taktsim_core::ComponentId;
/// use taktsim_run::Moment;
///
/// /// Which of the components that `id` waits on are down.
/// fn down(moment: &Moment<Flow>, id: ComponentId) -> Vec<ComponentId> {
///     let on = moment.waiting(id).map(|waiting| waiting.on).unwrap_or_default();
///     on.iter().filter(|other| other.state == Some("down")).map(|other| other.component).collect()
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    /// The state it is in, one of those its type declares.
    pub state: &'static str,
    /// What it waits for.
    pub reason: WaitReason,
    /// The components it waits on, the nearest first. Past a Buffer that is empty, or full,
    /// those behind it follow. For what a Line does with its stations, the Line is the
    /// first.
    ///
    /// What could serve it now is left out if something else could not. That is judged by
    /// the places and the parts of each, not by its rules: a station with a free place that
    /// takes no unit of this variant now is left out too. And an inspection that may send a
    /// unit back is named only where nothing else comes before the component: whether a
    /// unit fails is not known until it has.
    pub on: Vec<WaitsOn>,
}

/// A component that another one waits on.
///
/// ```
/// use taktsim_run::WaitsOn;
///
/// fn is_full(other: &WaitsOn) -> bool {
///     other.capacity.is_some_and(|capacity| other.units >= capacity)
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitsOn {
    /// The component.
    pub component: ComponentId,
    /// The state it is in; `None` for a type without states, such as a Buffer.
    pub state: Option<&'static str>,
    /// What it waits for itself, if it does.
    pub reason: Option<WaitReason>,
    /// The units it holds.
    pub units: u64,
    /// How many it can hold, for one that only stores them.
    pub capacity: Option<u64>,
}

/// What the model says about who can wait for whom, by position.
#[derive(Debug)]
pub(crate) struct Links(Vec<Link>);

#[derive(Debug)]
struct Link {
    before: Vec<usize>,
    after: Vec<usize>,
    /// Those that send units back to it, whatever comes before it.
    back: Vec<usize>,
    /// Whether a condition on the way out reads more than the unit, such as a level.
    by_state: bool,
    roles: WaitRoles,
    /// The states in which it works or changes over.
    working: [Option<&'static str>; 2],
    capacity: Option<u64>,
    /// The units it can have in work.
    places: u64,
    needs: Vec<Need>,
    /// Its tasks that need people, with the groups that can do each.
    tasks: Vec<(StationTask, Vec<usize>)>,
    /// The equipment it needs for each cycle.
    equipment: Vec<usize>,
    /// The classes that can be there, in the dimension of the needs of what is after it.
    brings: Vec<u16>,
    /// The Line it is in.
    line: Option<usize>,
    /// For a Line, its stations in their order.
    members: Vec<usize>,
    /// For a Line, whether its stations move their units on together.
    together: bool,
    /// For a Line, whether its stations change over as one.
    joint: bool,
}

impl Links {
    pub(crate) fn of<D: Domain>(
        registry: &Registry<D>,
        document: &Document,
        places: &Places,
    ) -> Self {
        let components = document.components();
        let position: BTreeMap<&str, usize> = components
            .iter()
            .enumerate()
            .map(|(index, component)| (component.id(), index))
            .collect();
        let mut links: Vec<Link> = components
            .iter()
            .enumerate()
            .map(|(index, component)| {
                let roles = registry.roles().wait_roles(component.type_name());
                let times = registry.roles().time_roles(component.type_name());
                let can_be = |state: Option<&str>| {
                    state.is_some_and(|state| places.states(index).contains(&state))
                };
                Link {
                    before: Vec::new(),
                    after: Vec::new(),
                    back: Vec::new(),
                    by_state: false,
                    working: [times.productive, times.changeover],
                    capacity: D::capacity(component),
                    places: registry.places(component).into(),
                    needs: D::needs(document, component),
                    tasks: places
                        .tasks(index)
                        .iter()
                        .map(|task| {
                            let groups = task.groups.iter();
                            let groups = groups.filter_map(|id| position.get(id.as_str()).copied());
                            (task.task, groups.collect())
                        })
                        .collect(),
                    equipment: places
                        .equipment(index)
                        .iter()
                        .filter_map(|need| position.get(need.equipment.as_str()).copied())
                        .collect(),
                    brings: Vec::new(),
                    line: None,
                    members: D::members(document, component)
                        .iter()
                        .filter_map(|id| position.get(id.as_str()).copied())
                        .collect(),
                    together: can_be(roles.members),
                    joint: places.changeover(index).is_some(),
                    roles,
                }
            })
            .collect();
        for edge in document.flow() {
            // What it reads of the line, it reads by a call.
            let by_state = edge
                .when()
                .is_some_and(|when| when.to_string().contains('('));
            for from in edge.from() {
                let from_link = position.get(from.id()).and_then(|at| links.get_mut(*at));
                if let Some(link) = from_link {
                    link.by_state |= by_state;
                }
                for to in edge.to() {
                    let ends = (position.get(from.id()), position.get(to.id()));
                    if let (Some(&from), Some(&to)) = ends {
                        if let Some(link) = links.get_mut(from) {
                            push_new(&mut link.after, to);
                        }
                        if let Some(link) = links.get_mut(to) {
                            push_new(&mut link.before, from);
                        }
                    }
                }
            }
        }
        // A way back never waits, and brings what the station has had before: it says why a
        // station waits only where nothing else comes (ADR-0053 §1).
        let only_back: Vec<bool> = links.iter().map(|link| link.before.is_empty()).collect();
        for (from, component) in components.iter().enumerate() {
            let to = D::sends_back_to(component).and_then(|to| position.get(to.as_str()).copied());
            if let Some(link) = to.and_then(|to| links.get_mut(to)) {
                push_new(&mut link.back, from);
            }
            let to = to.filter(|to| only_back.get(*to) == Some(&true));
            if let Some(link) = to.and_then(|to| links.get_mut(to)) {
                push_new(&mut link.before, from);
            }
        }
        for line in 0..links.len() {
            let members = links.get(line).map_or_else(Vec::new, |l| l.members.clone());
            for member in members {
                if let Some(link) = links.get_mut(member) {
                    link.line = Some(line);
                }
            }
        }
        let dimension = links.iter().flat_map(|link| &link.needs).next();
        if let Some(dimension) = dimension.map(|need| need.dimension) {
            for (index, link) in links.iter_mut().enumerate() {
                link.brings = places.classes_there(index, dimension).to_vec();
            }
        }
        Self(links)
    }
}

impl Links {
    /// Per component those whose waiting can change when it does, itself among them. Few
    /// for a station of a Line, so that the work of an instant grows with what happens in it
    /// and not with the length of the Line.
    pub(crate) fn readers(&self) -> Vec<Vec<usize>> {
        let mut readers = vec![Vec::new(); self.0.len()];
        for index in 0..self.0.len() {
            for other in self.read_by(index) {
                if let Some(list) = readers.get_mut(other) {
                    list.push(index);
                }
            }
        }
        readers
    }

    /// Whose changes can change what [`View::waits`] says of the component at `index`: its
    /// own, those of its Line and of the equipment it needs, and those of its neighbours along
    /// the flow, past Buffers. A Line looks at all its stations, and so does the first of
    /// those that change over as one. Of a neighbour only its state and units count, not what it waits for in turn.
    fn read_by(&self, index: usize) -> BTreeSet<usize> {
        let mut read = BTreeSet::from([index]);
        let Some(own) = self.0.get(index) else {
            return read;
        };
        read.extend(&own.members);
        read.extend(&own.equipment);
        if let Some((at, line)) = own.line.and_then(|at| Some((at, self.0.get(at)?))) {
            read.insert(at);
            if line.joint && line.members.first() == Some(&index) {
                read.extend(&line.members);
            }
        }
        for (way, end) in [
            (Way::Back, own.members.first()),
            (Way::On, own.members.last()),
        ] {
            let mut from = vec![*end.unwrap_or(&index)];
            let mut seen: BTreeSet<usize> = from.iter().copied().collect();
            while let Some(link) = from.pop().and_then(|at| self.0.get(at)) {
                let next = match way {
                    Way::Back => &link.before,
                    Way::On => &link.after,
                };
                for other in next {
                    let stores = self.0.get(*other).is_some_and(|l| l.capacity.is_some());
                    if seen.insert(*other) && stores {
                        from.push(*other);
                    }
                }
            }
            read.extend(seen);
        }
        read
    }
}

fn push_new(list: &mut Vec<usize>, index: usize) {
    if !list.contains(&index) {
        list.push(index);
    }
}

/// A moment, as the reasons read it.
#[derive(Clone, Copy)]
pub(crate) struct View<'a> {
    pub(crate) links: &'a Links,
    pub(crate) components: &'a [ComponentNow],
    pub(crate) units: &'a BTreeMap<u64, UnitNow>,
    pub(crate) here: &'a [BTreeMap<u64, u64>],
    pub(crate) dimensions: &'a [&'static str],
}

/// Which way along the flow.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Against it, to where units come from.
    Back,
    /// With it, to where they go.
    On,
}

impl<'a> View<'a> {
    pub(crate) fn waiting(self, index: usize) -> Option<Waiting> {
        let (reason, on) = self.waits(index)?;
        Some(Waiting {
            state: self.state(index)?,
            reason,
            on: on
                .into_iter()
                .map(|other| WaitsOn {
                    component: ComponentId::from_index(other),
                    state: self.state(other),
                    reason: self.reason(other),
                    units: self.count(other),
                    capacity: self.link(other).and_then(|link| link.capacity),
                })
                .collect(),
        })
    }

    /// What the component at `index` waits for, and on which others.
    pub(crate) fn waits(self, index: usize) -> Option<(WaitReason, Vec<usize>)> {
        let reason = self.reason(index)?;
        let on = match reason {
            WaitReason::Units => self.along(self.entrance(index), Way::Back),
            WaitReason::Room => self.along(self.exit(index), Way::On),
            WaitReason::Advance => self.with_line(index, |_| Vec::new()),
            WaitReason::LateStation if self.is_stuck_at_the_entrance(index) => {
                self.entrance(index).into_iter().collect()
            }
            WaitReason::LateStation => self.late(index),
            WaitReason::LineEmpty => self.with_line(index, |line| {
                let mut later = self.others(line, index);
                later.retain(|member| self.is_occupied(*member));
                later
            }),
            WaitReason::LineChangeover => self.with_line(index, |line| {
                let mut others = self.others(line, index);
                others.retain(|member| self.changes_over(*member) || self.is_out(*member));
                others
            }),
            WaitReason::People => self.groups_wanted(index),
            WaitReason::Equipment => self.equipment_missing(index),
        };
        Some((reason, on))
    }

    /// What the component at `index` waits for, if it does.
    fn reason(self, index: usize) -> Option<WaitReason> {
        let (state, link) = (self.state(index)?, self.link(index)?);
        if link.roles.room == Some(state) {
            Some(self.held(index, link))
        } else if link.roles.items.contains(&state) {
            Some(if self.is_stuck_at_the_entrance(index) {
                WaitReason::LateStation
            } else if self.next_comes_with_the_line(index, link) {
                WaitReason::Advance
            } else {
                WaitReason::Units
            })
        } else if link.roles.members == Some(state) {
            Some(WaitReason::LateStation)
        } else if link.roles.people == Some(state) {
            Some(WaitReason::People)
        } else if link.roles.equipment == Some(state) {
            Some(WaitReason::Equipment)
        } else {
            None
        }
    }

    /// The groups of people that can do the task of the station at `index`.
    fn groups_wanted(self, index: usize) -> Vec<usize> {
        let wants = self.components.get(index).and_then(ComponentNow::wants);
        let tasks = self.link(index).map_or(&[][..], |link| &link.tasks);
        let task = tasks.iter().find(|(task, _)| Some(*task) == wants);
        task.map_or_else(Vec::new, |(_, groups)| groups.clone())
    }

    /// The equipment that the station at `index` needs and that its unit has not.
    fn equipment_missing(self, index: usize) -> Vec<usize> {
        let needs = self.link(index).map_or(&[][..], |link| &link.equipment);
        let units = self.units_with_ids(index);
        let mut in_work = units.filter(|(_, unit)| unit.is_in_a_cycle());
        let unit = in_work.next().map(|(item, _)| item);
        let of = |kind: usize| {
            self.components
                .get(kind)
                .map_or(&[][..], ComponentNow::people)
        };
        let mut missing = needs.to_vec();
        missing.retain(|kind| unit.is_none() || of(*kind).iter().all(|piece| piece.unit != unit));
        // One that is there does not keep it waiting, but it is not given without the other.
        let is_free = |kind: &usize| of(*kind).iter().any(|piece| piece.state == Some("free"));
        if !missing.iter().all(is_free) {
            missing.retain(|kind| !is_free(kind));
        }
        missing
    }

    /// Why a component that holds a unit does not pass it on, or does not begin it.
    fn held(self, index: usize, own: &Link) -> WaitReason {
        let Some((at, line)) = own.line.and_then(|at| Some((at, self.link(at)?))) else {
            return WaitReason::Room;
        };
        if line.joint
            && line.members.first() == Some(&index)
            && !self.units_of(index).any(UnitNow::is_done)
        {
            // From the start of the changeover to its end no unit is past the first
            // station (ADR-0058 §7).
            let mut later = self.others(at, index).into_iter();
            return if later.any(|member| self.is_occupied(member)) {
                WaitReason::LineEmpty
            } else {
                WaitReason::LineChangeover
            };
        }
        if line.together && !(line.members.last() == Some(&index) && self.is_stuck(at)) {
            WaitReason::Advance
        } else {
            WaitReason::Room
        }
    }

    /// Whether an empty station of a Line only waits for the advance that brings it the unit
    /// which is ready before it.
    fn next_comes_with_the_line(self, index: usize, own: &Link) -> bool {
        let Some(line) = own.line.and_then(|line| self.link(line)) else {
            return false;
        };
        let missing = self.missing(index);
        if !line.together || missing.iter().any(|need| !need.main) {
            return false;
        }
        if line.members.first() == Some(&index) {
            // What stands before the Line can be meant for another way, so the station
            // itself says whether a unit waits to come in. One that was sent back waits in the
            // station already, and comes in whatever happens before it.
            let now = self.components.get(index);
            return now.is_some_and(ComponentNow::has_entry_waiting)
                && (self.is_occupied(index)
                    || self
                        .bring(index, &missing)
                        .into_iter()
                        .any(|b| self.is_ready(b)));
        }
        self.bring(index, &missing)
            .into_iter()
            .any(|before| self.gives(before))
    }

    /// Whether `index` gives a unit when the Line behind it moves on: not while it is down or
    /// out of working time.
    fn is_ready(self, index: usize) -> bool {
        // One with several places can go on working beside the unit it has finished.
        let has = self.units_of(index).any(UnitNow::is_done);
        self.gives(index) || (has && !self.is_out(index))
    }

    /// Whether it has a unit that it cannot get rid of.
    fn gives(self, index: usize) -> bool {
        match (self.state(index), self.link(index)) {
            (Some(state), Some(link)) if link.roles.room == Some(state) => {
                matches!(
                    self.held(index, link),
                    WaitReason::Room | WaitReason::Advance
                )
            }
            (None, Some(_)) => self.count(index) > 0,
            _ => false,
        }
    }

    /// Whether `index` has room for what `giver` holds: a Buffer or a station with a free
    /// place, a Sink, or an Assembly without all the parts it keeps of that kind.
    fn takes(self, index: usize, giver: usize) -> bool {
        let Some(link) = self.link(index) else {
            return true;
        };
        let its_line = link.line.and_then(|line| self.link(line));
        if self.state(index).is_none() {
            link.capacity.is_none_or(|most| self.count(index) < most)
        } else if self.is_out(index) {
            false
        } else if !link.needs.is_empty() {
            let stores = self.link(giver).is_some_and(|link| link.capacity.is_some());
            let mut units = self
                .units_of(giver)
                .filter(|unit| stores || unit.is_done())
                .peekable();
            units.peek().is_some() && units.all(|unit| self.has_room_for(index, link, unit))
        } else if its_line.is_some_and(|line| line.together) {
            self.reason(index) == Some(WaitReason::Units)
        } else {
            self.count(index) < link.places
        }
    }

    /// Whether an Assembly has a place beside its work places for `unit`.
    fn has_room_for(self, index: usize, link: &Link, unit: &UnitNow) -> bool {
        link.needs.iter().any(|need| {
            let have = self.units_of(index).filter(|held| self.is_a(held, need));
            self.is_a(unit, need) && (have.count() as u64) < need.places
        })
    }

    /// Those along the flow from `start` that keep it waiting: its neighbours, and past a
    /// Buffer that is empty, or full, the neighbours of that. Of several, those that could
    /// serve it now are left out: what waits is not meant for them.
    fn along(self, start: Option<usize>, way: Way) -> Vec<usize> {
        let Some(start) = start else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let mut seen = BTreeSet::from([start]);
        let mut from = VecDeque::from([start]);
        while let Some(index) = from.pop_front() {
            let next = match way {
                Way::Back => self.bring(index, &self.missing(index)),
                Way::On => self.link(index).map_or(&[][..], |l| &l.after).to_vec(),
            };
            let serves = |other: &usize| match way {
                Way::Back => self.state(*other).is_none() && self.gives(*other),
                Way::On => self.takes(*other, index),
            };
            let all_serve = next.iter().all(&serves);
            for other in next {
                let serves = serves(&other);
                if (serves && !all_serve) || !seen.insert(other) {
                    continue;
                }
                found.push(other);
                let stores = self.link(other).is_some_and(|link| link.capacity.is_some());
                if stores && !serves {
                    from.push_back(other);
                }
            }
        }
        found
    }

    /// What the component at `index` needs and has not beside it; empty if it takes any
    /// unit.
    fn missing(self, index: usize) -> Vec<&'a Need> {
        let needs = self.link(index).map_or(&[][..], |link| &link.needs);
        let variant = needs.iter().find(|need| need.main).and_then(|main| {
            let mut mains = self.units_of(index).filter(|unit| self.is_a(unit, main));
            mains.next()?.class_at(self.dimension("variant")?)
        });
        needs
            .iter()
            .filter(|need| {
                let have = self.units_of(index).filter(|unit| self.is_a(unit, need));
                (have.count() as u64) < need.of(variant)
            })
            .collect()
    }

    /// Those before `index` that can bring one of `missing`, or all of them if none is
    /// known to.
    fn bring(self, index: usize, missing: &[&Need]) -> Vec<usize> {
        let before = self.link(index).map_or(&[][..], |link| &link.before);
        let brings = |other: &usize| {
            self.link(*other)
                .is_some_and(|link| missing.iter().any(|need| link.brings.contains(&need.class)))
        };
        if before.iter().any(&brings) {
            before.iter().copied().filter(brings).collect()
        } else {
            before.to_vec()
        }
    }

    /// The Line that `index` is in, then what `rest` finds of it.
    fn with_line(self, index: usize, rest: impl FnOnce(usize) -> Vec<usize>) -> Vec<usize> {
        let line = self.link(index).and_then(|link| link.line);
        line.map_or_else(Vec::new, |line| {
            let mut on = vec![line];
            on.extend(rest(line));
            on
        })
    }

    /// The stations of `line`, whose takt is over, that its units wait for: those that are
    /// down or out of working time, and those with a unit that is not done.
    fn late(self, line: usize) -> Vec<usize> {
        let mut members = self.link(line).map_or_else(Vec::new, |l| l.members.clone());
        members.retain(|at| self.is_out(*at) || (!self.is_stuck(*at) && self.is_occupied(*at)));
        members
    }

    /// Whether `index` is an empty Line whose first station is down or out of working time.
    fn is_stuck_at_the_entrance(self, index: usize) -> bool {
        self.link(index).is_some_and(|link| {
            let empty = self.state(index);
            let first = link.members.first();
            empty.is_some_and(|state| link.roles.items.contains(&state))
                && first.is_some_and(|first| self.is_out(*first))
        })
    }

    fn others(self, line: usize, index: usize) -> Vec<usize> {
        let mut members = self.link(line).map_or_else(Vec::new, |l| l.members.clone());
        members.retain(|member| *member != index);
        members
    }

    /// Where units come into it: for a Line, its first station.
    fn entrance(self, index: usize) -> Option<usize> {
        let link = self.link(index)?;
        Some(link.members.first().copied().unwrap_or(index))
    }

    /// Where units leave it: for a Line, its last station.
    fn exit(self, index: usize) -> Option<usize> {
        let link = self.link(index)?;
        Some(link.members.last().copied().unwrap_or(index))
    }

    /// Whether what it has cannot go on.
    fn is_stuck(self, index: usize) -> bool {
        let room = self.link(index).and_then(|link| link.roles.room);
        room.is_some() && room == self.state(index)
    }

    fn changes_over(self, index: usize) -> bool {
        let [_, changeover] = self.link(index).map_or([None; 2], |link| link.working);
        changeover.is_some() && changeover == self.state(index)
    }

    /// Whether it neither works nor waits for others along the flow: it is down, out of
    /// working time, or without the people it needs.
    fn is_out(self, index: usize) -> bool {
        self.link(index)
            .zip(self.state(index))
            .is_some_and(|(link, state)| {
                let roles = &link.roles;
                let waits = roles.items.contains(&state)
                    || [roles.room, roles.members].contains(&Some(state));
                !waits && !link.working.contains(&Some(state))
            })
    }

    /// Whether a unit on its way along the flow is there: the parts that wait beside one do
    /// not count.
    fn is_occupied(self, index: usize) -> bool {
        let needs = self.link(index).map_or(&[][..], |link| &link.needs);
        self.units_of(index)
            .any(|unit| !needs.iter().any(|need| !need.main && self.is_a(unit, need)))
    }

    /// The units there, in the order they came.
    fn units_of(self, index: usize) -> impl Iterator<Item = &'a UnitNow> {
        self.units_with_ids(index).map(|(_, unit)| unit)
    }

    /// The units there with their numbers, in the order they came.
    fn units_with_ids(self, index: usize) -> impl Iterator<Item = (u64, &'a UnitNow)> {
        let here = self.here.get(index).into_iter().flat_map(BTreeMap::values);
        here.filter_map(move |item| Some((*item, self.units.get(item)?)))
    }

    fn is_a(self, unit: &UnitNow, need: &Need) -> bool {
        self.dimension(need.dimension)
            .and_then(|dimension| unit.class_at(dimension))
            == Some(need.class)
    }

    fn dimension(self, name: &str) -> Option<u16> {
        let position = self.dimensions.iter().position(|known| *known == name)?;
        u16::try_from(position).ok()
    }

    fn count(self, index: usize) -> u64 {
        self.here.get(index).map_or(0, |here| here.len() as u64)
    }

    fn state(self, index: usize) -> Option<&'static str> {
        let now = self.components.get(index)?;
        now.state().map(|state| state.name)
    }

    fn link(self, index: usize) -> Option<&'a Link> {
        self.links.0.get(index)
    }
}

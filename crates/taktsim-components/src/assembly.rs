//! Assembly: a station that makes one unit of a product from the parts of its list
//! (spec §4, ADR-0054). Its work is a Machine's; what it adds is here: the parts kept
//! beside its work places, and the start of a new unit.

use std::collections::BTreeMap;

use taktsim_core::{
    Component, ComponentError, ComponentId, Context, Disposal, ItemId, Ledger, Violation,
};
use taktsim_model::{ComponentParams, ComponentRef, Encode, Fields, Json};

use crate::flow::{Flow, FlowShared, IdealTime, StationFacts, StatusFact};
use crate::kept::KeptQueue;
use crate::machine::Machine;
use crate::message::{FlowMessage, ItemAttrs, MaterialId, VariantId};
use crate::params::ProductRef;
use crate::port::Inlet;
use crate::quality::Quality;
use crate::run::{BuildError, ComponentType, Creation, TimeRoles, WaitRoles, Wiring};
use crate::state::MachineState;

/// `type: Assembly`: `produces`, the product it makes, and the keys of a
/// [`Machine`]. It keeps the parts for one unit beside its work places, takes them the
/// moment every quantity is there and a work place is free, and gives out a new unit.
///
/// ```
/// use taktsim_components::{Assembly, RunOptions};
/// use taktsim_model::{Format, Loader};
///
/// let registry = taktsim_components::standard()?;
/// let model = Loader::new(registry.catalog()).load_str(
///     r#"
/// format: "1.0"
/// model: {name: frames, seed: 1}
/// experiment: {type: terminating, horizon: 1h}
/// materials:
///   - {id: frame, unit: parts}
///   - {id: bolt, unit: parts}
/// products:
///   - id: frame-assembly
///     bom:
///       - {material: frame, qty: 1 parts}
///       - {material: bolt, qty: 6 parts}
/// components:
///   - {id: frames, type: Source, material: frame}
///   - {id: bolts, type: Source, material: bolt}
///   - {id: asm, type: Assembly, produces: frame-assembly, cycle_time: 3min}
///   - {id: sink, type: Sink}
/// flow:
///   - [frames, asm, sink]
///   - [bolts, asm]
/// "#,
///     Format::Yaml,
/// )?;
/// let report = registry
///     .prepare(&model, RunOptions::new())?
///     .run(&mut taktsim_core::NoTrace)?;
/// // One unit every 3 minutes; 21 were started, each from a frame and six bolts.
/// assert_eq!(report.items.delivered.get(), 20);
/// assert_eq!(report.items.consumed.get(), 21 * 7);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct Assembly {
    produces: ComponentRef,
    machine: Machine,
}

impl Assembly {
    /// The product it makes, as written.
    pub(crate) const fn produces(&self) -> &ComponentRef {
        &self.produces
    }

    /// The keys it shares with a Machine.
    pub(crate) const fn machine(&self) -> &Machine {
        &self.machine
    }
}

impl Encode for Assembly {
    fn encode(&self) -> Json {
        self.machine.encode().with("produces", &self.produces)
    }
}

impl ComponentParams for Assembly {
    const TYPE: &'static str = "Assembly";
    const EXAMPLE: &'static str =
        "{id: asm, type: Assembly, produces: frame-assembly, cycle_time: 3min}";

    fn decode(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let produces = fields.required::<ProductRef>("produces");
        let machine = Machine::read(
            fields,
            (
                "{id: asm, type: Assembly, produces: frame-assembly, cycle_time: 3min, mtbf: \
                 {dist: exponential, mean: 6h}, mttr: 12min}",
                "{id: asm, type: Assembly, produces: frame-assembly, cycle_time: 3min, stops: \
                 [{stop: breakdown, every: {calendar_time: {dist: exponential, mean: 6h}}, \
                 duration: 12min}]}",
            ),
        );
        Some(Self {
            produces: produces?.0,
            machine: machine?,
        })
    }

    fn references(&self) -> Vec<&ComponentRef> {
        self.machine.others_named().collect()
    }
}

impl ComponentType<Flow> for Assembly {
    const STATION: bool = true;
    const STATES: &'static [&'static str] = &MachineState::NAMES;
    const FOLLOWS_CALENDAR: bool = true;
    const SUMMARY: &'static [&'static str] = &[
        "produces",
        "cycle_time",
        "cycle_time_by_variant",
        "load",
        "unload",
        "uses",
        "attaches",
        "releases",
        "capacity",
        "mtbf",
        "mttr",
        "stops",
        "setup",
    ];
    const TIME_ROLES: TimeRoles = <Machine as ComponentType<Flow>>::TIME_ROLES;
    const WAIT_ROLES: WaitRoles = <Machine as ComponentType<Flow>>::WAIT_ROLES;
    /// A new unit takes over the release time of its main part (ADR-0054 §2).
    const CREATION: Creation = Creation::InSystem;

    fn places(&self) -> u32 {
        self.machine.places()
    }

    fn draws_random(&self) -> bool {
        let Self {
            produces: _,
            machine,
        } = self;
        machine.draws_random()
    }

    fn ideal_time(&self) -> Option<IdealTime> {
        self.machine.ideal_time()
    }

    /// A Machine's, but it says nothing to an upstream's rule and takes no rule: its
    /// offers are of several materials (ADR-0054 §3).
    fn facts(&self) -> StationFacts {
        StationFacts {
            status: StatusFact::None,
            work: false,
            takes_rule: false,
            ..self.machine.facts()
        }
    }

    fn build(
        &self,
        wiring: &Wiring<'_, FlowShared>,
    ) -> Result<Box<dyn Component<FlowMessage>>, BuildError> {
        let mut behaviour = self.machine.behaviour(wiring)?;
        let plan =
            wiring
                .shared()
                .assembly(wiring.id())
                .ok_or_else(|| BuildError::UnknownProduct {
                    path: wiring.path().clone(),
                    name: self.produces.id().to_owned(),
                })?;
        behaviour.assembler = Some(Box::new(Assembler::new(plan)));
        Ok(Box::new(behaviour))
    }
}

/// What an Assembly is built from: its product and its parts list, with who supplies
/// each line, worked out by `Flow::prepare`.
#[derive(Debug, Clone)]
pub(crate) struct AssemblyPlan {
    pub(crate) product: MaterialId,
    pub(crate) name: String,
    /// The main part first.
    pub(crate) lines: Vec<LinePlan>,
}

/// One line of a parts list, as an Assembly reads it.
#[derive(Debug, Clone)]
pub(crate) struct LinePlan {
    pub(crate) material: MaterialId,
    /// How many a unit takes, of a variant without its own number.
    pub(crate) qty: u64,
    pub(crate) by_variant: BTreeMap<VariantId, u64>,
    /// The most that any variant takes: how many it keeps beside its work places.
    pub(crate) places: u64,
    pub(crate) suppliers: Vec<String>,
}

impl LinePlan {
    /// How many a unit of `variant` takes.
    pub(crate) fn qty_of(&self, variant: VariantId) -> u64 {
        self.by_variant.get(&variant).copied().unwrap_or(self.qty)
    }
}

/// The parts of one line beside the work places, and the offers of more.
struct Staged {
    plan: LinePlan,
    inlet: Inlet,
    /// In the order they arrived.
    parts: KeptQueue<(ItemId, ItemAttrs)>,
}

/// An Assembly at run time, beside what it shares with a Machine.
pub(crate) struct Assembler {
    product: MaterialId,
    name: String,
    lines: Vec<Staged>,
    /// The line each supplier brings to.
    suppliers: BTreeMap<ComponentId, usize>,
    /// The changeover of a new unit has begun and the unit has not started: it keeps
    /// its work place, also when working time ends in between.
    claimed: bool,
}

impl Assembler {
    fn new(plan: &AssemblyPlan) -> Self {
        Self {
            product: plan.product,
            name: plan.name.clone(),
            lines: plan
                .lines
                .iter()
                .map(|line| Staged {
                    plan: line.clone(),
                    inlet: Inlet::new(None, &[]),
                    parts: KeptQueue::default(),
                })
                .collect(),
            suppliers: BTreeMap::new(),
            claimed: false,
        }
    }

    /// Looks up its suppliers and names its product.
    pub(crate) fn start(
        &mut self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        for (index, line) in self.lines.iter().enumerate() {
            for supplier in &line.plan.suppliers {
                self.suppliers.insert(ctx.lookup(supplier)?, index);
            }
        }
        ctx.note(&FlowMessage::MaterialName {
            id: self.product,
            name: self.name.clone(),
        });
        Ok(())
    }

    /// Where the offers of `from` wait; `None` if it supplies nothing.
    pub(crate) fn inlet_of(&mut self, from: ComponentId) -> Option<&mut Inlet> {
        let line = *self.suppliers.get(&from)?;
        self.lines.get_mut(line).map(|line| &mut line.inlet)
    }

    /// Puts a part that `from` brought beside the work places.
    pub(crate) fn stage(
        &mut self,
        from: ComponentId,
        item: ItemId,
        attrs: ItemAttrs,
        ledger: &mut Ledger,
    ) -> Result<(), ComponentError> {
        let line = self
            .suppliers
            .get(&from)
            .and_then(|line| self.lines.get_mut(*line))
            .filter(|line| attrs.material == Some(line.plan.material))
            .ok_or_else(|| ComponentError::Unexpected {
                state: "an assembly that does not take this material from there",
                event: format!("{attrs:?}"),
            })?;
        line.parts.push_back((item, attrs), ledger);
        Ok(())
    }

    /// Puts a part beside the work places that is there when the run starts.
    pub(crate) fn place(
        &mut self,
        item: ItemId,
        attrs: ItemAttrs,
        ledger: &mut Ledger,
    ) -> Result<(), ComponentError> {
        let line = self
            .lines
            .iter_mut()
            .find(|line| attrs.material == Some(line.plan.material))
            .ok_or_else(|| ComponentError::Unexpected {
                state: "an assembly that does not take this material",
                event: format!("{attrs:?}"),
            })?;
        line.parts.push_back((item, attrs), ledger);
        Ok(())
    }

    /// Places beside the work places for one more part of `line`, the main part's as far
    /// as `main` goes: in a Line that part is the unit of the line (ADR-0057 §2).
    fn free(index: usize, line: &Staged, main: Option<u64>) -> u64 {
        let taken = line.parts.len() as u64 + line.inlet.reserved();
        let free = line.plan.places.saturating_sub(taken);
        match main {
            Some(main) if index == 0 => free.min(main),
            Some(_) | None => free,
        }
    }

    /// Accepts the oldest offers of each material, as far as its places go, and of the
    /// main part at most `main`, if given.
    pub(crate) fn accept(
        &mut self,
        main: Option<u64>,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        for (index, line) in self.lines.iter_mut().enumerate() {
            let free = Self::free(index, line, main);
            line.inlet.accept(free, ctx)?;
        }
        Ok(())
    }

    /// Whether a main part is beside the work places.
    pub(crate) fn holds_main(&self) -> bool {
        self.lines
            .first()
            .is_some_and(|line| !line.parts.is_empty())
    }

    /// Places promised to main parts.
    pub(crate) fn main_reserved(&self) -> u64 {
        self.lines.first().map_or(0, |line| line.inlet.reserved())
    }

    /// Main parts beside the work places, and places promised to more.
    pub(crate) fn main_taken(&self) -> u64 {
        self.main_reserved() + self.lines.first().map_or(0, |line| line.parts.len() as u64)
    }

    /// Whether a main part is offered and not accepted.
    pub(crate) fn main_offered(&self) -> bool {
        self.lines
            .first()
            .is_some_and(|line| line.inlet.has_waiting())
    }

    /// The variant of the next unit, if every quantity of it is there: the oldest main
    /// part's.
    pub(crate) fn ready(&self) -> Option<VariantId> {
        let (_, main) = self.lines.first()?.parts.front()?;
        self.lines
            .iter()
            .all(|line| line.parts.len() as u64 >= line.plan.qty_of(main.variant))
            .then_some(main.variant)
    }

    /// Whether the unit its changeover began for has not started.
    pub(crate) const fn claimed(&self) -> bool {
        self.claimed
    }

    /// The changeover of a new unit begins.
    pub(crate) const fn claim(&mut self) {
        self.claimed = true;
    }

    /// Creates the new unit and takes its parts, the oldest of each material: in the
    /// trace the item, the note, then the parts (ADR-0054 §6).
    pub(crate) fn assemble(
        &mut self,
        ledger: &mut Ledger,
        mut used: impl FnMut(ItemId),
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(ItemId, ItemAttrs), ComponentError> {
        let too_few = || ComponentError::Unexpected {
            state: "an assembly short of a part",
            event: "start".to_owned(),
        };
        let (main, of_main) = self
            .lines
            .first()
            .and_then(|line| line.parts.front())
            .copied()
            .ok_or_else(too_few)?;
        self.claimed = false;
        let item = ctx.create_item();
        ctx.note(&FlowMessage::Assembled {
            item,
            main,
            material: self.product,
        });
        for line in &mut self.lines {
            for _ in 0..line.plan.qty_of(of_main.variant) {
                let (part, _) = line.parts.pop_front(ledger).ok_or_else(too_few)?;
                ctx.dispose(part, Disposal::Consumed)?;
                used(part);
            }
        }
        let mut attrs = of_main;
        attrs.quality = Quality::UNCHECKED;
        attrs.material = Some(self.product);
        Ok((item, attrs))
    }

    /// Reservations of the places beside its work places.
    pub(crate) fn reserved(&self) -> u64 {
        self.lines.iter().map(|line| line.inlet.reserved()).sum()
    }

    pub(crate) fn held_items(&self, visit: &mut dyn FnMut(ItemId)) {
        for (item, _) in self.lines.iter().flat_map(|line| line.parts.iter()) {
            visit(*item);
        }
    }

    /// It never keeps or reserves more of a material than one unit takes.
    pub(crate) fn check_places(&self) -> Result<(), Violation> {
        for line in &self.lines {
            let taken = line.parts.len() as u64 + line.inlet.reserved();
            if taken > line.plan.places {
                return Err(Violation {
                    invariant: "parts beside the work places + reserved places <= the most one \
                                unit takes, per material",
                    detail: format!(
                        "{taken} of material {}, at most {}",
                        line.plan.material.get(),
                        line.plan.places
                    ),
                });
            }
        }
        Ok(())
    }

    /// Up and in working time, no offer waits beside a free place for its material.
    pub(crate) fn check_offers(&self, main: Option<u64>) -> Result<(), Violation> {
        for (index, line) in self.lines.iter().enumerate() {
            let taken = line.parts.len() as u64 + line.inlet.reserved();
            if Self::free(index, line, main) > 0 && line.inlet.has_waiting() {
                return Err(Violation {
                    invariant: "unless down, a free place for a material and a waiting offer of \
                                it never coexist",
                    detail: format!(
                        "{taken} of material {}, at most {}",
                        line.plan.material.get(),
                        line.plan.places
                    ),
                });
            }
        }
        Ok(())
    }
}

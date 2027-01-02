//! The units that are in the line when the run starts, as components put them there
//! (ADR-0076), and the account of them. What the model states is read in `flow::fill`.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use taktsim_core::{ComponentError, ComponentId, Context, ItemId, TraceRecord, Violation};
use taktsim_model::Document;
use taktsim_units::SimDuration;

use crate::equipment_message::EquipmentMessage;
use crate::message::{FlowMessage, ItemAttrs, VariantId};
use crate::run::Audit;

/// A piece of equipment that a unit has at the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StatedPiece {
    /// Its kind, by its place among the equipment of the model.
    pub(crate) kind: u16,
    /// Whether the station where the unit is uses it for this cycle alone.
    pub(crate) only_here: bool,
}

/// Units that are alike, at one component at the start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StatedUnits {
    pub(crate) count: u32,
    pub(crate) attrs: ItemAttrs,
    /// The work that its cycle still needs; `None` for a whole cycle.
    pub(crate) left: Option<SimDuration>,
    /// Whether they lie beside an Assembly as parts of a unit to come.
    pub(crate) beside: bool,
    /// What each of them has.
    pub(crate) pieces: Vec<StatedPiece>,
}

/// What is at one component at the start.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Stated {
    /// In the order in which the units came there.
    pub(crate) units: Vec<StatedUnits>,
    /// The Equipment that gives out the pieces of all, if any unit has one.
    pub(crate) equipment: Option<String>,
}

/// What the units of a run are at its start.
#[derive(Debug, Clone, Default)]
pub(crate) struct FillPlan {
    /// By component.
    pub(crate) places: BTreeMap<String, Arc<Stated>>,
    /// The stations of a Line that hold a unit of it.
    pub(crate) in_line: std::collections::BTreeSet<String>,
    /// What the first station of a Line that changes over together is set up for.
    pub(crate) set_up: BTreeMap<String, VariantId>,
}

/// A unit just put in its place.
pub(crate) struct Placed<'a> {
    pub(crate) item: ItemId,
    pub(crate) of: &'a StatedUnits,
}

impl Stated {
    /// Creates the units: for each the item, the note of what it is, and word to the
    /// equipment of the pieces it has.
    pub(crate) fn create(
        &self,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<Vec<Placed<'_>>, ComponentError> {
        let equipment = self
            .equipment
            .as_deref()
            .map(|id| ctx.lookup(id))
            .transpose()?;
        let mut placed = Vec::new();
        for of in &self.units {
            for _ in 0..of.count {
                let item = ctx.create_item();
                ctx.note(&FlowMessage::AtStart {
                    item,
                    attrs: Box::new(of.attrs),
                });
                for piece in &of.pieces {
                    let Some(equipment) = equipment else {
                        continue;
                    };
                    let has = EquipmentMessage::HasAtStart {
                        unit: item,
                        kind: piece.kind,
                        only_here: piece.only_here,
                    };
                    ctx.send(equipment, FlowMessage::Equipment(has))?;
                }
                placed.push(Placed { item, of });
            }
        }
        Ok(placed)
    }
}

/// The account of the units at the start: exactly those the model states, where it states
/// them, before the first event.
pub(crate) struct AtStart {
    /// What is still to be created, by component: how many, and as what.
    owed: BTreeMap<usize, VecDeque<(u32, ItemAttrs)>>,
    /// A unit created whose note has not come.
    unnamed: Option<(ComponentId, ItemId)>,
}

type Checked = Result<(), (ComponentId, Violation)>;

const AS_STATED: &str = "the run starts with exactly the units that `fill` states";

fn broken(by: ComponentId, detail: String) -> Checked {
    Err((
        by,
        Violation {
            invariant: AS_STATED,
            detail,
        },
    ))
}

impl AtStart {
    /// The account of a run of `document`; `None` for a model without a `fill`.
    pub(crate) fn of(document: &Document) -> Option<Self> {
        if document.fill().is_empty() {
            return None;
        }
        let names = crate::flow::variant_names(document);
        let materials: Vec<String> = document
            .material_ids()
            .into_iter()
            .map(str::to_owned)
            .collect();
        let mut owed: BTreeMap<usize, VecDeque<_>> = BTreeMap::new();
        // From the model itself, not from the plan that the components go by.
        for entry in document.fill() {
            let mut components = document.components().iter();
            let at = components.position(|c| c.id() == entry.at().id())?;
            let attrs = crate::flow::stated_attrs(document, entry, (&names, &materials))?;
            owed.entry(at)
                .or_default()
                .push_back((entry.quantity(), attrs));
        }
        Some(Self {
            owed,
            unnamed: None,
        })
    }

    fn stated(&mut self, by: ComponentId, item: ItemId, attrs: &ItemAttrs) -> Checked {
        if self.unnamed.take() != Some((by, item)) {
            return broken(by, format!("{item} was not just created there"));
        }
        let Some(next) = self
            .owed
            .get_mut(&by.index())
            .and_then(VecDeque::front_mut)
            .filter(|(_, of)| of == attrs)
        else {
            return broken(by, format!("{item}, as {attrs:?}, is not the next one"));
        };
        next.0 -= 1;
        if next.0 == 0 {
            self.owed.get_mut(&by.index()).map(VecDeque::pop_front);
            self.owed.retain(|_, left| !left.is_empty());
        }
        Ok(())
    }

    /// Nothing that the model states is missing.
    fn all_there(&mut self) -> Checked {
        if let Some((by, item)) = self.unnamed.take() {
            return broken(by, format!("{item} has no note of what it is"));
        }
        let Some((at, left)) = self.owed.pop_first() else {
            return Ok(());
        };
        self.owed.clear();
        let missing: u64 = left.iter().map(|(count, _)| u64::from(*count)).sum();
        broken(
            ComponentId::from_index(at),
            format!("{missing} units are missing there"),
        )
    }
}

impl Audit<FlowMessage> for AtStart {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) -> Checked {
        match record {
            TraceRecord::ItemCreated { item, by, .. } if self.owed.contains_key(&by.index()) => {
                if let Some((by, item)) = self.unnamed.replace((*by, *item)) {
                    return broken(by, format!("{item} has no note of what it is"));
                }
                Ok(())
            }
            TraceRecord::Note {
                by,
                message: FlowMessage::AtStart { item, attrs },
                ..
            } => self.stated(*by, *item, attrs),
            TraceRecord::Event { .. }
            | TraceRecord::ItemCreated { .. }
            | TraceRecord::ItemDisposed { .. }
            | TraceRecord::Note { .. }
            | TraceRecord::Decision { .. } => Ok(()),
        }
    }

    /// Also called once before the first event.
    fn event_ended(&mut self) -> Checked {
        self.all_there()
    }
}

#[cfg(test)]
mod tests {
    use taktsim_model::{Format, Loader};
    use taktsim_units::SimTime;

    use super::*;

    /// Two light units and a heavy one are in the Buffer, the component at 1.
    #[allow(clippy::unwrap_used)] // Test helper.
    fn account() -> AtStart {
        let registry = crate::standard().unwrap();
        let model = Loader::new(registry.catalog())
            .load_str(
                "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
                 fill:\n- {at: buf, variant: light, quantity: 2 parts}\n- {at: buf, variant: heavy}\n\
                 components:\n- {id: source, type: Source, sequence: [heavy, light], interarrival: 1min}\n\
                 - {id: buf, type: Buffer, capacity: 5 parts}\n- {id: sink, type: Sink}\n\
                 flow: [[source, buf, sink]]\n",
                Format::Yaml,
            )
            .unwrap();
        AtStart::of(model.document()).unwrap()
    }

    const BUFFER: usize = 1;
    const HEAVY: u16 = 0;
    const LIGHT: u16 = 1;

    fn create(a: &mut AtStart, at: usize, item: u64) -> Checked {
        a.record(&TraceRecord::ItemCreated {
            time: SimTime::START,
            item: ItemId::from_raw(item),
            by: ComponentId::from_index(at),
        })
    }

    fn note(a: &mut AtStart, at: usize, item: u64, variant: u16) -> Checked {
        a.record(&TraceRecord::Note {
            time: SimTime::START,
            by: ComponentId::from_index(at),
            message: &FlowMessage::AtStart {
                item: ItemId::from_raw(item),
                attrs: Box::new(ItemAttrs::new(VariantId::new(variant), 0)),
            },
        })
    }

    #[allow(clippy::unwrap_used)] // Test helper.
    fn there(a: &mut AtStart, item: u64, variant: u16) {
        create(a, BUFFER, item).unwrap();
        note(a, BUFFER, item, variant).unwrap();
    }

    /// The component and the detail of what is broken.
    #[allow(clippy::unwrap_used)] // Test helper.
    fn what(checked: Checked) -> (usize, String) {
        let (by, violation) = checked.unwrap_err();
        assert_eq!(violation.invariant, AS_STATED);
        (by.index(), violation.detail)
    }

    #[test]
    fn exactly_the_stated_units_are_right() {
        let mut a = account();
        for (item, variant) in [(0, LIGHT), (1, LIGHT), (2, HEAVY)] {
            there(&mut a, item, variant);
        }
        a.event_ended().unwrap();
        // Later units are not its business.
        create(&mut a, BUFFER, 3).unwrap();
        create(&mut a, 0, 4).unwrap();
        a.event_ended().unwrap();
    }

    #[test]
    fn a_unit_that_is_missing_or_another_is_found() {
        let mut a = account();
        there(&mut a, 0, LIGHT);
        let (at, detail) = what(a.event_ended());
        assert_eq!(at, BUFFER);
        assert!(detail.contains("2 units"), "{detail}");
        // It is said once.
        a.event_ended().unwrap();

        let mut a = account();
        create(&mut a, BUFFER, 0).unwrap();
        let (_, detail) = what(note(&mut a, BUFFER, 0, HEAVY));
        assert!(detail.contains("not the next one"), "{detail}");

        // At the Sink, where the model states none.
        let mut a = account();
        create(&mut a, 2, 0).unwrap();
        assert_eq!(what(note(&mut a, 2, 0, LIGHT)).0, 2);
    }

    #[test]
    fn a_unit_without_its_note_is_found() {
        let mut a = account();
        create(&mut a, BUFFER, 0).unwrap();
        assert!(what(create(&mut a, BUFFER, 1)).1.contains("no note"));
        let mut a = account();
        create(&mut a, BUFFER, 0).unwrap();
        assert!(what(a.event_ended()).1.contains("no note"));
        // A note of a unit that was not created.
        let mut a = account();
        create(&mut a, BUFFER, 0).unwrap();
        assert!(what(note(&mut a, BUFFER, 7, LIGHT)).1.contains("created"));
    }

    #[test]
    fn a_model_without_a_fill_has_no_account() {
        let registry = crate::standard().unwrap();
        let text = "format: \"1.0\"\nmodel: {name: m}\n\
                    experiment: {type: terminating, horizon: 1h}\n\
                    components: [{id: source, type: Source, interarrival: 1min}, {id: sink, type: Sink}]\n\
                    flow: [[source, sink]]\n";
        let model = Loader::new(registry.catalog())
            .load_str(text, Format::Yaml)
            .unwrap();
        assert!(AtStart::of(model.document()).is_none());
    }
}

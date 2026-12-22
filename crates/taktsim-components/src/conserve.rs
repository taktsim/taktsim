//! Conservation per material (ADR-0054 §5). The engine counts items and knows no
//! material; this reads what the trace states and keeps its own account: what each item
//! was made as, what its messages say it is, and what each new unit took.

use std::collections::BTreeMap;

use taktsim_core::{ComponentId, Disposal, ItemId, TraceRecord, Violation};
use taktsim_model::{Component as Entry, Document};

use crate::assembly::Assembly;
use crate::message::{FlowMessage, ItemAttrs, MaterialId, VariantId};
use crate::run::Audit;
use crate::source::Source;

/// What a component of the model creates.
#[derive(Debug, Clone)]
enum Makes {
    /// Nothing.
    Nothing,
    /// A Source: parts of this material.
    Parts(MaterialId),
    /// An Assembly: units of this product, each from its list.
    Units(MaterialId, Vec<Line>),
}

/// A line of a parts list, by variant.
#[derive(Debug, Clone)]
struct Line {
    material: MaterialId,
    /// By variant, in the order of their ids.
    quantities: Vec<u64>,
}

/// An item alive.
#[derive(Debug, Clone, Copy)]
struct Alive {
    /// What it was created as.
    created: MaterialId,
    /// What the last message that carried it said it is.
    stated: Option<MaterialId>,
    /// The variant that message gave it; none before its first move.
    variant: Option<VariantId>,
}

/// How many items of a material there have been.
#[derive(Debug, Clone, Copy, Default)]
struct Count {
    created: u64,
    alive: u64,
    consumed: u64,
    scrapped: u64,
    delivered: u64,
}

/// The unit an Assembly is making, until its last part is taken.
struct Making {
    by: ComponentId,
    item: ItemId,
    main: Option<ItemId>,
    /// What it still takes, by material.
    owed: BTreeMap<MaterialId, u64>,
}

/// The account of one run.
pub(crate) struct Conservation {
    makes: Vec<Makes>,
    /// The ids of materials and products, sorted, for what is reported.
    names: Vec<String>,
    counts: Vec<Count>,
    alive: BTreeMap<ItemId, Alive>,
    making: Option<Making>,
}

type Checked = Result<(), (ComponentId, Violation)>;

const RECIPE: &str = "each unit an Assembly makes takes exactly the quantities of its parts list";
const KEEPS: &str = "a unit's material is the one it was created with";
const BALANCE: &str = "per material, created = alive + consumed + scrapped + delivered";

impl Conservation {
    /// The account of a run of `document`; `None` for a model without materials.
    pub(crate) fn of(document: &Document) -> Option<Self> {
        let names: Vec<String> = document
            .material_ids()
            .into_iter()
            .map(str::to_owned)
            .collect();
        if names.is_empty() {
            return None;
        }
        let variants: Vec<String> = crate::flow::variant_names(document);
        let id = |name: &str| crate::flow::material_id(&names, name);
        let makes = |c: &Entry| -> Option<Makes> {
            if let Some(source) = c.params::<Source>() {
                return Some(Makes::Parts(id(source.material()?.id())?));
            }
            let product = c.params::<Assembly>()?.produces().id();
            let lines = document
                .products()
                .iter()
                .find(|p| p.id() == product)?
                .bom()
                .iter()
                .filter_map(|line| {
                    Some(Line {
                        material: id(line.material().id())?,
                        quantities: variants.iter().map(|v| line.qty_of(v).get()).collect(),
                    })
                })
                .collect();
            Some(Makes::Units(id(product)?, lines))
        };
        Some(Self {
            makes: document
                .components()
                .iter()
                .map(|c| makes(c).unwrap_or(Makes::Nothing))
                .collect(),
            counts: vec![Count::default(); names.len()],
            names,
            alive: BTreeMap::new(),
            making: None,
        })
    }

    fn name(&self, material: MaterialId) -> &str {
        self.names
            .get(usize::from(material.get()))
            .map_or("?", String::as_str)
    }

    /// The account of `material` after `change`.
    fn count(&mut self, by: ComponentId, material: MaterialId, change: fn(&mut Count)) -> Checked {
        let Some(count) = self.counts.get_mut(usize::from(material.get())) else {
            return Err((
                by,
                Violation {
                    invariant: KEEPS,
                    detail: format!("material {}, which the model does not have", material.get()),
                },
            ));
        };
        change(count);
        let Count {
            created,
            alive,
            consumed,
            scrapped,
            delivered,
        } = *count;
        if created == alive + consumed + scrapped + delivered {
            return Ok(());
        }
        let detail = format!(
            "`{}`: {created} created, {alive} alive, {consumed} consumed, {scrapped} scrapped, \
             {delivered} delivered",
            self.name(material)
        );
        Err((
            by,
            Violation {
                invariant: BALANCE,
                detail,
            },
        ))
    }

    /// A component created `item`.
    fn created(&mut self, by: ComponentId, item: ItemId) -> Checked {
        self.made()?;
        let material = match self.makes.get(by.index()) {
            Some(Makes::Parts(material)) => *material,
            Some(Makes::Units(material, _)) => {
                self.making = Some(Making {
                    by,
                    item,
                    main: None,
                    owed: BTreeMap::new(),
                });
                *material
            }
            Some(Makes::Nothing) | None => {
                return Err((
                    by,
                    Violation {
                        invariant: "only a Source and an Assembly create items",
                        detail: format!("{item}"),
                    },
                ));
            }
        };
        self.alive.insert(
            item,
            Alive {
                created: material,
                stated: None,
                variant: None,
            },
        );
        self.count(by, material, |count| {
            count.created += 1;
            count.alive += 1;
        })
    }

    /// `item` left the model at `by`: counted as what its messages said it was.
    fn disposed(&mut self, by: ComponentId, item: ItemId, how: Disposal) -> Checked {
        let Some(gone) = self.alive.remove(&item) else {
            return Err((
                by,
                Violation {
                    invariant: BALANCE,
                    detail: format!("{item} left the model and was not in it"),
                },
            ));
        };
        let material = gone.stated.unwrap_or(gone.created);
        match how {
            Disposal::Delivered => self.count(by, material, |count| {
                count.alive -= count.alive.min(1);
                count.delivered += 1;
            }),
            Disposal::Scrapped => self.count(by, material, |count| {
                count.alive -= count.alive.min(1);
                count.scrapped += 1;
            }),
            Disposal::Consumed => {
                self.took(by, material)?;
                self.count(by, material, |count| {
                    count.alive -= count.alive.min(1);
                    count.consumed += 1;
                })
            }
        }
    }

    /// An Assembly took one part of `material` for the unit it is making.
    fn took(&mut self, by: ComponentId, material: MaterialId) -> Checked {
        let owed = self
            .making
            .as_mut()
            .filter(|making| making.by == by)
            .and_then(|making| making.owed.get_mut(&material))
            .filter(|owed| **owed > 0);
        if let Some(owed) = owed {
            *owed -= 1;
            return Ok(());
        }
        let detail = format!("one `{}` more than its list says", self.name(material));
        Err((
            by,
            Violation {
                invariant: RECIPE,
                detail,
            },
        ))
    }

    /// The note of a new unit: from here on, its parts leave.
    fn assembled(
        &mut self,
        by: ComponentId,
        (item, main, product): (ItemId, ItemId, MaterialId),
    ) -> Checked {
        let broken = |detail: String| {
            Err((
                by,
                Violation {
                    invariant: RECIPE,
                    detail,
                },
            ))
        };
        let Some(Makes::Units(makes, lines)) = self.makes.get(by.index()) else {
            return broken(format!("{item} at a component that is no Assembly"));
        };
        let Some(making) = self
            .making
            .as_mut()
            .filter(|making| making.by == by && making.item == item && making.main.is_none())
        else {
            return broken(format!("{item}, which it did not just create"));
        };
        let from = self.alive.get(&main).copied();
        let of_main = lines.first().map(|line| line.material);
        let Some(variant) = from
            .filter(|from| *makes == product && of_main == Some(from.created))
            .and_then(|from| from.variant)
        else {
            return broken(format!("{item} from {main}, which is no main part here"));
        };
        making.main = Some(main);
        making.owed = lines
            .iter()
            .map(|line| {
                let quantity = line.quantities.get(usize::from(variant.get()));
                (line.material, quantity.copied().unwrap_or_default())
            })
            .collect();
        if let Some(unit) = self.alive.get_mut(&item) {
            unit.variant = Some(variant);
        }
        Ok(())
    }

    /// A message carried `item`: its material never changes, nor does its variant.
    fn carried(&mut self, by: ComponentId, item: ItemId, attrs: &ItemAttrs) -> Checked {
        let Some(alive) = self.alive.get_mut(&item) else {
            return Err((
                by,
                Violation {
                    invariant: BALANCE,
                    detail: format!("{item} arrives and was never created"),
                },
            ));
        };
        alive.stated = attrs.material;
        let changed = alive.variant.replace(attrs.variant);
        let created = alive.created;
        if attrs.material != Some(created) || changed.is_some_and(|v| v != attrs.variant) {
            let is = attrs.material.map_or("nothing", |m| self.name(m));
            let detail = format!(
                "{item} was created as `{}` and arrives as `{is}`, variant {}",
                self.name(created),
                attrs.variant.get()
            );
            return Err((
                by,
                Violation {
                    invariant: KEEPS,
                    detail,
                },
            ));
        }
        Ok(())
    }

    /// The unit being made, if any, has all its parts.
    fn made(&mut self) -> Checked {
        let Some(making) = self.making.take() else {
            return Ok(());
        };
        let short = making.owed.iter().find(|(_, owed)| **owed > 0);
        let detail = match (making.main, short) {
            (Some(_), None) => return Ok(()),
            (None, _) => format!("{} was made without a note of its parts", making.item),
            (Some(_), Some((material, owed))) => format!(
                "{} is {owed} of `{}` short",
                making.item,
                self.name(*material)
            ),
        };
        Err((
            making.by,
            Violation {
                invariant: RECIPE,
                detail,
            },
        ))
    }
}

impl Audit<FlowMessage> for Conservation {
    fn record(&mut self, record: &TraceRecord<'_, FlowMessage>) -> Checked {
        match record {
            TraceRecord::Event {
                target,
                message: FlowMessage::Arrive(attrs) | FlowMessage::Return(attrs),
                item: Some(item),
                ..
            } => self.carried(*target, *item, attrs),
            TraceRecord::ItemCreated { item, by, .. } => self.created(*by, *item),
            TraceRecord::ItemDisposed { item, by, how, .. } => self.disposed(*by, *item, *how),
            TraceRecord::Note {
                by,
                message:
                    FlowMessage::Assembled {
                        item,
                        main,
                        material,
                    },
                ..
            } => self.assembled(*by, (*item, *main, *material)),
            TraceRecord::Event { .. } | TraceRecord::Note { .. } | TraceRecord::Decision { .. } => {
                Ok(())
            }
        }
    }

    fn event_ended(&mut self) -> Checked {
        self.made()
    }
}

#[cfg(test)]
mod tests {
    use taktsim_model::{Format, Loader};
    use taktsim_units::SimTime;

    use super::*;

    const FRAME: MaterialId = MaterialId::new(1);
    const BOLT: MaterialId = MaterialId::new(0);
    const DONE: MaterialId = MaterialId::new(2);

    /// Components by their place: frames 0, bolts 1, asm 2, sink 3.
    #[allow(clippy::unwrap_used)] // Test helper.
    fn account() -> Conservation {
        let registry = crate::standard().unwrap();
        let model = Loader::new(registry.catalog())
            .load_str(
                "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
                 materials: [{id: frame, unit: parts}, {id: bolt, unit: parts}]\n\
                 products:\n- id: unit\n  bom: [{material: frame, qty: 1 parts}, {material: bolt, qty: 2 parts}]\n\
                 components:\n- {id: frames, type: Source, material: frame}\n\
                 - {id: bolts, type: Source, material: bolt}\n\
                 - {id: asm, type: Assembly, produces: unit, cycle_time: 1min}\n\
                 - {id: sink, type: Sink}\nflow: [[frames, asm, sink], [bolts, asm]]\n",
                Format::Yaml,
            )
            .unwrap();
        Conservation::of(model.document()).unwrap()
    }

    fn by(index: usize) -> ComponentId {
        ComponentId::from_index(index)
    }

    fn i(n: u64) -> ItemId {
        ItemId::from_raw(n)
    }

    fn create(a: &mut Conservation, at: usize, item: u64) -> Checked {
        a.record(&TraceRecord::ItemCreated {
            time: SimTime::START,
            item: i(item),
            by: by(at),
        })
    }

    fn arrive(a: &mut Conservation, at: usize, item: u64, material: MaterialId) -> Checked {
        let mut attrs = ItemAttrs::new(VariantId::new(0), 0);
        attrs.material = Some(material);
        a.record(&TraceRecord::Event {
            seq: 0,
            time: SimTime::START,
            target: by(at),
            from: by(0),
            message: &FlowMessage::Arrive(attrs),
            item: Some(i(item)),
        })
    }

    fn dispose(a: &mut Conservation, at: usize, item: u64, how: Disposal) -> Checked {
        a.record(&TraceRecord::ItemDisposed {
            time: SimTime::START,
            item: i(item),
            by: by(at),
            how,
        })
    }

    fn note(a: &mut Conservation, at: usize, item: u64, main: u64) -> Checked {
        a.record(&TraceRecord::Note {
            time: SimTime::START,
            by: by(at),
            message: &FlowMessage::Assembled {
                item: i(item),
                main: i(main),
                material: DONE,
            },
        })
    }

    /// A frame 0 and bolts 1 to 3 at the Assembly.
    #[allow(clippy::unwrap_used)] // Test helper.
    fn stocked() -> Conservation {
        let mut a = account();
        create(&mut a, 0, 0).unwrap();
        arrive(&mut a, 2, 0, FRAME).unwrap();
        for bolt in 1..=3 {
            create(&mut a, 1, bolt).unwrap();
            arrive(&mut a, 2, bolt, BOLT).unwrap();
        }
        a.event_ended().unwrap();
        a
    }

    fn broken(checked: Checked) -> &'static str {
        checked.map_or_else(|(_, violation)| violation.invariant, |()| "nothing")
    }

    #[test]
    fn a_unit_from_exactly_its_list_balances() {
        let mut a = stocked();
        create(&mut a, 2, 9).unwrap();
        note(&mut a, 2, 9, 0).unwrap();
        for part in 0..=2 {
            dispose(&mut a, 2, part, Disposal::Consumed).unwrap();
        }
        a.event_ended().unwrap();
        arrive(&mut a, 3, 9, DONE).unwrap();
        dispose(&mut a, 3, 9, Disposal::Delivered).unwrap();
        let of = |material: MaterialId| a.counts[usize::from(material.get())];
        assert_eq!((of(FRAME).consumed, of(FRAME).alive), (1, 0));
        assert_eq!((of(BOLT).consumed, of(BOLT).alive), (2, 1));
        assert_eq!((of(DONE).delivered, of(DONE).created), (1, 1));
    }

    #[test]
    fn a_unit_short_of_a_part_is_caught_at_the_end_of_the_event() {
        let mut a = stocked();
        create(&mut a, 2, 9).unwrap();
        note(&mut a, 2, 9, 0).unwrap();
        for part in 0..=1 {
            dispose(&mut a, 2, part, Disposal::Consumed).unwrap();
        }
        let (at, violation) = a.event_ended().unwrap_err();
        assert_eq!((at, violation.invariant), (by(2), RECIPE));
        assert!(
            violation.detail.contains("1 of `bolt` short"),
            "{violation}"
        );
    }

    #[test]
    fn a_part_too_many_is_caught() {
        let mut a = stocked();
        create(&mut a, 2, 9).unwrap();
        note(&mut a, 2, 9, 0).unwrap();
        for part in 0..=2 {
            dispose(&mut a, 2, part, Disposal::Consumed).unwrap();
        }
        assert_eq!(broken(dispose(&mut a, 2, 3, Disposal::Consumed)), RECIPE);
    }

    #[test]
    fn a_unit_without_a_note_or_from_no_main_part_is_caught() {
        let mut a = stocked();
        create(&mut a, 2, 9).unwrap();
        assert_eq!(broken(a.event_ended()), RECIPE);

        let mut a = stocked();
        create(&mut a, 2, 9).unwrap();
        assert_eq!(broken(note(&mut a, 2, 9, 1)), RECIPE);

        let mut a = stocked();
        assert_eq!(broken(note(&mut a, 2, 9, 0)), RECIPE);
        assert_eq!(broken(note(&mut a, 0, 9, 0)), RECIPE);
        // A second unit before the first has its parts.
        create(&mut a, 2, 9).unwrap();
        note(&mut a, 2, 9, 0).unwrap();
        assert_eq!(broken(create(&mut a, 2, 10)), RECIPE);
    }

    #[test]
    fn a_change_of_material_or_variant_is_caught() {
        let mut a = stocked();
        assert_eq!(broken(arrive(&mut a, 3, 0, BOLT)), KEEPS);

        let mut a = stocked();
        let mut attrs = ItemAttrs::new(VariantId::new(1), 0);
        attrs.material = Some(FRAME);
        assert_eq!(broken(a.carried(by(3), i(0), &attrs)), KEEPS);
        let none = ItemAttrs::new(VariantId::new(1), 0);
        assert_eq!(broken(a.carried(by(3), i(0), &none)), KEEPS);
        assert_eq!(broken(a.carried(by(3), i(77), &attrs)), BALANCE);
    }

    #[test]
    fn what_leaves_was_there_and_only_two_types_create() {
        let mut a = stocked();
        dispose(&mut a, 3, 0, Disposal::Scrapped).unwrap();
        assert_eq!(broken(dispose(&mut a, 3, 0, Disposal::Delivered)), BALANCE);
        assert_eq!(
            broken(create(&mut a, 3, 50)),
            "only a Source and an Assembly create items"
        );
    }

    /// The balance is counted by what messages said an item is, so an item that left as
    /// something else shows up twice: too few of one, too many of the other.
    #[test]
    fn an_item_that_leaves_as_another_material_breaks_the_balance() {
        let mut a = stocked();
        if let Some(frame) = a.alive.get_mut(&i(0)) {
            frame.stated = Some(DONE);
        }
        assert_eq!(broken(dispose(&mut a, 3, 0, Disposal::Delivered)), BALANCE);
    }
}

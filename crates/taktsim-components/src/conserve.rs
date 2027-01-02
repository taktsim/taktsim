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
use crate::split::{Split, SplitPlan};

/// What a component of the model creates.
#[derive(Debug, Clone)]
enum Makes {
    /// Nothing.
    Nothing,
    /// A Source: parts of this material.
    Parts(MaterialId),
    /// An Assembly: units of this product, each from its list.
    Units(MaterialId, Vec<Line>),
    /// A Split: pieces of the unit it takes.
    Pieces(SplitPlan),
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

/// The unit a Split is taking apart, until it is consumed.
#[derive(Default)]
struct Parting {
    /// Pieces created whose note has not come: the first, and how many in a row.
    unnamed: Option<(ItemId, u64)>,
    /// The unit, once a note names it, and its pieces by material.
    from: Option<ItemId>,
    pieces: BTreeMap<MaterialId, u64>,
}

/// The account of one run.
pub(crate) struct Conservation {
    makes: Vec<Makes>,
    /// How many units of the start each component still puts in its place (ADR-0076).
    at_start: BTreeMap<usize, u64>,
    /// The ids of materials and products, sorted, for what is reported.
    names: Vec<String>,
    counts: Vec<Count>,
    alive: BTreeMap<ItemId, Alive>,
    making: Option<Making>,
    parting: Option<(ComponentId, Parting)>,
}

type Checked = Result<(), (ComponentId, Violation)>;

const RECIPE: &str = "each unit an Assembly makes takes exactly the quantities of its parts list";
const YIELD: &str = "each unit a Split consumes comes with the pieces its list says";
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
            if let Some(split) = c.params::<Split>() {
                return Some(Makes::Pieces(split.plan(document, &variants, id)?));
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
            at_start: at_start(document),
            counts: vec![Count::default(); names.len()],
            names,
            alive: BTreeMap::new(),
            making: None,
            parting: None,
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
        if let Some(left) = self.at_start.get_mut(&by.index()).filter(|left| **left > 0) {
            // What it is, its note says.
            *left -= 1;
            return Ok(());
        }
        let material = match self.makes.get(by.index()) {
            // What a piece is, its note says.
            Some(Makes::Pieces(_)) => return self.piece_created(by, item),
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
                        invariant: "only a Source, an Assembly and a Split create items",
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

    /// A unit that is there when the run starts.
    fn is_at_start(&mut self, by: ComponentId, item: ItemId, attrs: &ItemAttrs) -> Checked {
        let Some(material) = attrs.material else {
            let detail = format!("{item} is of no material");
            return Err((
                by,
                Violation {
                    invariant: KEEPS,
                    detail,
                },
            ));
        };
        let unit = Alive {
            created: material,
            stated: Some(material),
            variant: Some(attrs.variant),
        };
        self.alive.insert(item, unit);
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
                if matches!(self.makes.get(by.index()), Some(Makes::Pieces(_))) {
                    self.parted(by, item, gone)?;
                } else {
                    self.took(by, material)?;
                }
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

    /// A Split created a piece: numbered after the one before, until their note.
    fn piece_created(&mut self, by: ComponentId, item: ItemId) -> Checked {
        let (at, parting) = self.parting.get_or_insert_with(|| (by, Parting::default()));
        let next = match parting.unnamed {
            None => Some((item, 1)),
            Some((first, count)) if first.as_u64() + count == item.as_u64() => {
                Some((first, count + 1))
            }
            Some(_) => None,
        };
        if *at == by && next.is_some() {
            parting.unnamed = next;
            return Ok(());
        }
        broken_yield(by, format!("{item}, not numbered after the piece before"))
    }

    /// The note of the pieces of one line: what those just created are.
    fn pieces(
        &mut self,
        by: ComponentId,
        (first, count): (ItemId, u32),
        (from, material): (ItemId, MaterialId),
    ) -> Checked {
        let unit = self.alive.get(&from).copied();
        let plan = match self.makes.get(by.index()) {
            Some(Makes::Pieces(plan)) => Some(plan),
            Some(Makes::Nothing | Makes::Parts(_) | Makes::Units(..)) | None => None,
        };
        let known = plan.is_some_and(|plan| {
            unit.is_some_and(|unit| unit.created == plan.takes)
                && plan.lines.iter().any(|line| line.material == material)
        });
        let Some((_, parting)) = self.parting.as_mut().filter(|(at, parting)| {
            *at == by
                && known
                && parting.unnamed == Some((first, u64::from(count)))
                && parting.from.is_none_or(|unit| unit == from)
                && !parting.pieces.contains_key(&material)
        }) else {
            return broken_yield(
                by,
                format!(
                    "a note of {count} pieces from {first}, of {from}, that fits no pieces just created"
                ),
            );
        };
        parting.unnamed = None;
        parting.from = Some(from);
        parting.pieces.insert(material, u64::from(count));
        for nth in 0..u64::from(count) {
            let piece = Alive {
                created: material,
                stated: None,
                variant: unit.and_then(|unit| unit.variant),
            };
            let item = ItemId::from_raw(first.as_u64() + nth);
            self.alive.insert(item, piece);
            self.count(by, material, |count| {
                count.created += 1;
                count.alive += 1;
            })?;
        }
        Ok(())
    }

    /// A Split consumed `unit`: its pieces are there, as many of each as its list says.
    fn parted(&mut self, by: ComponentId, item: ItemId, unit: Alive) -> Checked {
        let (at, parting) = self
            .parting
            .take()
            .unwrap_or_else(|| (by, Parting::default()));
        let Some(Makes::Pieces(plan)) = self.makes.get(by.index()) else {
            return broken_yield(by, format!("{item} at a component that is no Split"));
        };
        let of_it = at == by
            && unit.created == plan.takes
            && parting.unnamed.is_none()
            && parting.from.is_none_or(|from| from == item);
        let Some(variant) = unit.variant.filter(|_| of_it) else {
            return broken_yield(by, format!("{item}, which its pieces did not come from"));
        };
        for line in &plan.lines {
            let count = parting.pieces.get(&line.material).copied();
            let count = count.unwrap_or_default();
            if !line.amount.allows(variant, count) {
                let detail = format!("{count} of `{}` from {item}", self.name(line.material));
                return broken_yield(by, detail);
            }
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

    /// Every unit taken apart has been consumed.
    fn all_parted(&mut self) -> Checked {
        match self.parting.take() {
            None => Ok(()),
            Some((by, _)) => broken_yield(by, "pieces of a unit not consumed".to_owned()),
        }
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

/// How many units are at each component when the run starts, by its place in the model.
fn at_start(document: &Document) -> BTreeMap<usize, u64> {
    let mut units: BTreeMap<usize, u64> = BTreeMap::new();
    for entry in document.fill() {
        let mut components = document.components().iter();
        if let Some(at) = components.position(|c| c.id() == entry.at().id()) {
            *units.entry(at).or_default() += u64::from(entry.quantity());
        }
    }
    units
}

fn broken_yield(by: ComponentId, detail: String) -> Checked {
    let violation = Violation {
        invariant: YIELD,
        detail,
    };
    Err((by, violation))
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
            TraceRecord::Note {
                by,
                message:
                    FlowMessage::Pieces {
                        first,
                        count,
                        from,
                        material,
                    },
                ..
            } => self.pieces(*by, (*first, *count), (*from, *material)),
            TraceRecord::Note {
                by,
                message: FlowMessage::AtStart { item, attrs },
                ..
            } => self.is_at_start(*by, *item, attrs),
            TraceRecord::Event { .. } | TraceRecord::Note { .. } | TraceRecord::Decision { .. } => {
                Ok(())
            }
        }
    }

    fn event_ended(&mut self) -> Checked {
        self.made()?;
        self.all_parted()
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
    fn what_leaves_was_there_and_only_three_types_create() {
        let mut a = stocked();
        dispose(&mut a, 3, 0, Disposal::Scrapped).unwrap();
        assert_eq!(broken(dispose(&mut a, 3, 0, Disposal::Delivered)), BALANCE);
        assert_eq!(
            broken(create(&mut a, 3, 50)),
            "only a Source, an Assembly and a Split create items"
        );
    }

    /// Components by their place: panels 0, cut 1, sink 2; a panel gives two boards, and a
    /// frame or none. Ids by name: board 0, frame 1, panel 2.
    #[allow(clippy::unwrap_used)] // Test helper.
    fn cutting() -> Conservation {
        let registry = crate::standard().unwrap();
        let model = Loader::new(registry.catalog())
            .load_str(
                "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 1h}\n\
                 materials: [{id: panel, unit: parts}, {id: board, unit: parts}, {id: frame, unit: parts}]\n\
                 components:\n- {id: panels, type: Source, material: panel}\n\
                 - {id: cut, type: Split, takes: panel, cycle_time: 1min, gives: [{material: board, qty: 2 parts}, \
                 {material: frame, qty_mix: [{qty: 1 parts, share: 50%}, {qty: 0 parts, share: 50%}]}]}\n\
                 - {id: sink, type: Sink}\nflow: [[panels, cut, sink]]\n",
                Format::Yaml,
            )
            .unwrap();
        let mut a = Conservation::of(model.document()).unwrap();
        for panel in [0, 1] {
            create(&mut a, 0, panel).unwrap();
            arrive(&mut a, 1, panel, MaterialId::new(2)).unwrap();
        }
        a.event_ended().unwrap();
        a
    }

    /// `count` pieces from `first`, created and noted as `material` from `from`.
    fn pieces(
        a: &mut Conservation,
        (first, count): (u64, u32),
        from: u64,
        material: u16,
    ) -> Checked {
        for nth in 0..u64::from(count) {
            create(a, 1, first + nth)?;
        }
        note_pieces(a, (first, count), from, material)
    }

    fn note_pieces(
        a: &mut Conservation,
        (first, count): (u64, u32),
        from: u64,
        material: u16,
    ) -> Checked {
        a.record(&TraceRecord::Note {
            time: SimTime::START,
            by: by(1),
            message: &FlowMessage::Pieces {
                first: i(first),
                count,
                from: i(from),
                material: MaterialId::new(material),
            },
        })
    }

    #[test]
    fn a_unit_taken_apart_as_its_list_says_balances() {
        let mut a = cutting();
        pieces(&mut a, (10, 2), 0, 0).unwrap();
        pieces(&mut a, (12, 1), 0, 1).unwrap();
        dispose(&mut a, 1, 0, Disposal::Consumed).unwrap();
        a.event_ended().unwrap();
        // The next gives no frame.
        pieces(&mut a, (13, 2), 1, 0).unwrap();
        dispose(&mut a, 1, 1, Disposal::Consumed).unwrap();
        a.event_ended().unwrap();
        arrive(&mut a, 2, 10, MaterialId::new(0)).unwrap();
        dispose(&mut a, 2, 10, Disposal::Delivered).unwrap();
        assert_eq!((a.counts[0].created, a.counts[0].alive), (4, 3));
        assert_eq!((a.counts[1].created, a.counts[2].consumed), (1, 2));
        assert_eq!(broken(arrive(&mut a, 2, 11, MaterialId::new(1))), KEEPS);
    }

    #[test]
    fn a_unit_taken_apart_otherwise_is_caught() {
        // One board short, one too many, two frames, and none at all.
        for (boards, frames) in [(1, 0), (3, 1), (2, 2), (0, 0)] {
            let mut a = cutting();
            if boards > 0 {
                pieces(&mut a, (10, boards), 0, 0).unwrap();
            }
            if frames > 0 {
                pieces(&mut a, (10 + u64::from(boards), frames), 0, 1).unwrap();
            }
            let checked = dispose(&mut a, 1, 0, Disposal::Consumed);
            assert_eq!(broken(checked), YIELD, "{boards} {frames}");
        }
        // Another unit leaves than the one they came from.
        let mut a = cutting();
        pieces(&mut a, (10, 2), 0, 0).unwrap();
        assert_eq!(broken(dispose(&mut a, 1, 1, Disposal::Consumed)), YIELD);
        // The unit stays, and its pieces have no note.
        let mut a = cutting();
        pieces(&mut a, (10, 2), 0, 0).unwrap();
        assert_eq!(broken(a.event_ended()), YIELD);
        let mut a = cutting();
        create(&mut a, 1, 10).unwrap();
        assert_eq!(broken(dispose(&mut a, 1, 0, Disposal::Consumed)), YIELD);
    }

    #[test]
    fn a_note_that_fits_no_pieces_just_created_is_caught() {
        // Of a material it does not give, of more than were created, of a unit that is
        // not there, twice for one material, and a gap in the numbers.
        let mut a = cutting();
        assert_eq!(broken(pieces(&mut a, (10, 2), 0, 2)), YIELD);
        let mut a = cutting();
        create(&mut a, 1, 10).unwrap();
        assert_eq!(broken(note_pieces(&mut a, (10, 2), 0, 0)), YIELD);
        let mut a = cutting();
        assert_eq!(broken(pieces(&mut a, (10, 2), 7, 0)), YIELD);
        let mut a = cutting();
        pieces(&mut a, (10, 1), 0, 0).unwrap();
        assert_eq!(broken(pieces(&mut a, (11, 1), 0, 0)), YIELD);
        let mut a = cutting();
        create(&mut a, 1, 10).unwrap();
        assert_eq!(broken(create(&mut a, 1, 12)), YIELD);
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

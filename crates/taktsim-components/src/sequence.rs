//! A Source's `sequence`: the order it releases its variants in, repeating
//! (ADR-0034). Nothing here draws.

use std::collections::BTreeSet;

use taktsim_core::Violation;
use taktsim_model::{
    ComponentRef, Decode, Decoder, Encode, Fields, Json, LoadErrorKind, Location, Node, Record,
    Schemas, Value,
};
use taktsim_units::Count;

use crate::message::VariantId;
use crate::params::{MAX_NAME, VARIANT_NAME_RULE, is_variant_name};

/// The most entries a `sequence` may have as written (ADR-0034 §7).
const MAX_ENTRIES: usize = 65_535;

/// The most parts in one pass of a `sequence`, and so in one run: a merged run
/// must load again (ADR-0034 §1 and §8, ADR-0020 §7).
const MAX_PASS: u64 = 4_294_967_295;

/// A name in a `sequence`: a variant the Source makes, so a declaration, not a
/// reference.
#[derive(Debug, Clone)]
struct SequenceName(String);

impl Decode for SequenceName {
    const EXPECTED: &'static str = "a variant name such as `large`";
    const EXAMPLE: &'static str = "large";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let name = crate::params::text(node, cx, Self::EXAMPLE)?;
        if !is_variant_name(&name) {
            cx.not_allowed(node, name, VARIANT_NAME_RULE, Self::EXAMPLE);
            return None;
        }
        Some(Self(name))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas
            .of::<ComponentRef>()
            .with("maxLength", &Json::from(MAX_NAME as u64))
            .with("description", &"One part of this variant.")
    }
}

/// A run's `count`: from 1 part up to the most parts of a pass, not `batch`'s
/// limit, so that two runs merged into one still load (ADR-0034 §1).
#[derive(Debug, Clone, Copy)]
struct RunCount(u64);

impl Decode for RunCount {
    const EXPECTED: &'static str = "a count from 1 to 4294967295 parts, such as `4 parts`";
    const EXAMPLE: &'static str = "4 parts";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let count = Count::decode(node, cx)?;
        if !(1..=MAX_PASS).contains(&count.get()) {
            cx.not_allowed(
                node,
                count.to_string(),
                "from 1 to 4294967295 parts: at least one part, and at most a whole pass of \
                 the sequence",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(count.get()))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas
            .of::<Count>()
            .with("description", &"From 1 to 4294967295 parts.")
    }
}

/// A run of a `sequence`: `count` parts of one variant in a row.
#[derive(Debug, Clone)]
struct SequenceRun {
    variant: SequenceName,
    count: RunCount,
}

impl Record for SequenceRun {
    const EXPECTED: &'static str =
        "a run of one variant, such as `{variant: large, count: 4 parts}`";
    const EXAMPLE: &'static str = "{variant: large, count: 4 parts}";
    const DESCRIPTION: Option<&'static str> = Some("`count` parts of `variant` in a row.");

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let variant = fields.required("variant");
        let count = fields.required("count");
        Some(Self {
            variant: variant?,
            count: count?,
        })
    }
}

/// One entry of a `sequence` as written: a name, one part, or a run.
#[derive(Debug, Clone)]
struct SequenceEntry {
    variant: String,
    count: u64,
}

impl Decode for SequenceEntry {
    const EXPECTED: &'static str =
        "a variant name, or a run such as `{variant: large, count: 4 parts}`";
    const EXAMPLE: &'static str = "{variant: large, count: 4 parts}";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        match node.value() {
            Value::Str(_) => SequenceName::decode(node, cx).map(|name| Self {
                variant: name.0,
                count: 1,
            }),
            Value::Map(_) => SequenceRun::decode(node, cx).map(|run| Self {
                variant: run.variant.0,
                count: run.count.0,
            }),
            Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::List(_) => {
                cx.wrong_type::<Self>(node);
                None
            }
        }
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([(
            "oneOf",
            Json::Array(vec![
                schemas.of::<SequenceName>(),
                schemas.of::<SequenceRun>(),
            ]),
        )])
    }
}

/// A Source's `sequence` (ADR-0034): kept as runs, adjacent entries of one
/// variant merged, which is also its normalized form (§8); with its names,
/// sorted, and where it is written.
#[derive(Debug, Clone)]
pub(crate) struct VariantSequence {
    runs: Vec<(String, u64)>,
    names: BTreeSet<String>,
    at: Location,
}

impl VariantSequence {
    /// The names of the variants it makes, sorted.
    pub(crate) fn names(&self) -> impl Iterator<Item = &String> {
        self.names.iter()
    }

    /// Where it is written.
    pub(crate) const fn at(&self) -> Location {
        self.at
    }

    /// Its runs: each name with its parts, in order.
    pub(crate) fn runs(&self) -> impl Iterator<Item = (&str, u64)> {
        self.runs
            .iter()
            .map(|(name, count)| (name.as_str(), *count))
    }
}

impl Decode for VariantSequence {
    const EXPECTED: &'static str =
        "a list of variants in the order of release, such as `[large, small, small]`";
    const EXAMPLE: &'static str = "[large, small, small]";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let items = match node.value() {
            Value::List(items) => items,
            Value::Map(_) => {
                // Most likely counts, `{large: 3, small: 7}`: say why a list.
                let kind = LoadErrorKind::WrongType {
                    expected: "a list in the order of release, such as `[large, small, small]`; \
                               counts are not spread for you, so write the order out",
                    example: Self::EXAMPLE,
                    found: node.found(),
                };
                cx.error(node.start(), kind);
                return None;
            }
            Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Str(_) => {
                cx.wrong_type::<Self>(node);
                return None;
            }
        };
        if items.is_empty() {
            let kind = LoadErrorKind::TooFew {
                what: "a Source's sequence",
                min: 1,
                found: 0,
                example: Self::EXAMPLE,
            };
            cx.error(node.start(), kind);
            return None;
        }
        if items.len() > MAX_ENTRIES {
            cx.not_allowed(
                node,
                format!("{} entries", items.len()),
                "at most 65535 written entries; a longer plan is an order list",
                Self::EXAMPLE,
            );
            return None;
        }
        let entries = Vec::<SequenceEntry>::decode(node, cx)?;
        let mut runs: Vec<(String, u64)> = Vec::new();
        let mut pass = 0_u64;
        for entry in entries {
            // At most 65,535 entries of at most 2^32 - 1 parts each: no overflow.
            pass += entry.count;
            if let Some(last) = runs.last_mut().filter(|(name, _)| *name == entry.variant) {
                last.1 += entry.count;
            } else {
                runs.push((entry.variant, entry.count));
            }
        }
        if pass > MAX_PASS {
            cx.not_allowed(
                node,
                format!("a pass of {pass} parts"),
                "at most 4294967295 parts in one pass of the sequence",
                "[{variant: large, count: 30 parts}, {variant: small, count: 70 parts}]",
            );
            return None;
        }
        let names = runs.iter().map(|(name, _)| name.clone()).collect();
        Some(Self {
            runs,
            names,
            at: node.start(),
        })
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<SequenceEntry>()),
            ("minItems", Json::from(1)),
            (
                "description",
                Json::from(
                    "The order the Source releases its variants in, instead of `variants`: one \
                     part per name, `count` parts per run, from the first entry in every \
                     replication, starting again after the last. Nothing is drawn: the order is \
                     written out, not spread from counts. Not with `batch`; at most 65535 \
                     entries and 4294967295 parts in one pass.",
                ),
            ),
        ])
    }
}

impl Encode for VariantSequence {
    /// A run of one part as its bare name, a longer one as `{count, variant}`.
    fn encode(&self) -> Json {
        Json::Array(
            self.runs
                .iter()
                .map(|(name, count)| {
                    if *count == 1 {
                        name.encode()
                    } else {
                        Json::object([])
                            .with("count", &Count::new(*count))
                            .with("variant", name)
                    }
                })
                .collect(),
        )
    }
}

/// Where a Source is in its `sequence` at run time (ADR-0034 §5): the run and
/// how many of its parts were taken, and how many parts were taken in all.
#[derive(Debug, Clone)]
pub(crate) struct Cursor {
    /// Each run: its variant and its parts.
    runs: Vec<(VariantId, u64)>,
    /// Where each run starts in a pass.
    starts: Vec<u64>,
    /// The parts of one pass.
    pass: u64,
    index: usize,
    used: u64,
    taken: u64,
}

impl Cursor {
    /// A cursor at the first entry of `runs`.
    pub(crate) fn new(runs: Vec<(VariantId, u64)>) -> Self {
        let mut starts = Vec::with_capacity(runs.len());
        let mut pass = 0;
        for (_, count) in &runs {
            starts.push(pass);
            pass += count;
        }
        Self {
            runs,
            starts,
            pass,
            index: 0,
            used: 0,
            taken: 0,
        }
    }

    /// The variant of the next part, and a step forward; `None` only for an empty
    /// list, which does not load.
    pub(crate) fn next_variant(&mut self) -> Option<VariantId> {
        let &(variant, count) = self.runs.get(self.index)?;
        self.taken += 1;
        self.used += 1;
        if self.used >= count {
            self.used = 0;
            self.index += 1;
            if self.index == self.runs.len() {
                self.index = 0;
            }
        }
        Some(variant)
    }

    /// The cursor lies inside the list, and its position in the pass is the parts
    /// taken modulo the length of a pass (ADR-0022 §10 as amended by ADR-0034).
    pub(crate) fn check(&self) -> Result<(), Violation> {
        let (Some(&(_, count)), Some(&start)) =
            (self.runs.get(self.index), self.starts.get(self.index))
        else {
            return Err(Violation {
                invariant: "the sequence cursor lies inside the list",
                detail: format!("run {} of {}", self.index, self.runs.len()),
            });
        };
        if self.used >= count {
            return Err(Violation {
                invariant: "the sequence cursor lies inside the list",
                detail: format!("{} of {count} parts of run {} taken", self.used, self.index),
            });
        }
        if self.taken.checked_rem(self.pass) != Some(start + self.used) {
            return Err(Violation {
                invariant: "position in the pass = parts taken mod pass",
                detail: format!(
                    "position {} in a pass of {}, {} taken",
                    start + self.used,
                    self.pass,
                    self.taken
                ),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cursor() -> Cursor {
        Cursor::new(vec![(VariantId::new(1), 1), (VariantId::new(0), 2)])
    }

    #[test]
    fn it_walks_the_runs_and_starts_again() {
        let mut c = cursor();
        let walked: Vec<u16> = (0..7)
            .map(|_| {
                let v = c.next_variant().unwrap().get();
                assert!(c.check().is_ok());
                v
            })
            .collect();
        assert_eq!(walked, [1, 0, 0, 1, 0, 0, 1]);
    }

    #[test]
    fn an_empty_list_gives_nothing() {
        let mut c = Cursor::new(Vec::new());
        assert_eq!(c.next_variant(), None);
        let v = c.check().unwrap_err();
        assert_eq!(v.invariant, "the sequence cursor lies inside the list");
    }

    #[test]
    fn its_invariant_catches_what_it_says() {
        let mut c = cursor();
        c.index = 2;
        assert_eq!(
            c.check().unwrap_err().invariant,
            "the sequence cursor lies inside the list"
        );
        let mut c = cursor();
        c.index = 1;
        c.used = 2;
        assert_eq!(
            c.check().unwrap_err().invariant,
            "the sequence cursor lies inside the list"
        );
        let mut c = cursor();
        c.next_variant();
        c.taken = 5;
        assert_eq!(
            c.check().unwrap_err().invariant,
            "position in the pass = parts taken mod pass"
        );
    }
}

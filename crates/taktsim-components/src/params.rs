//! Value types of the factory vocabulary shared by several component types,
//! with the rules each adds to its base type (ADR-0022, "The vocabulary").

use taktsim_model::expr::ComponentId;
use taktsim_model::{
    ComponentRef, Decode, Decoder, Distribution, Encode, Fields, Json, LoadErrorKind, Location,
    Node, Schemas, Segment, Value,
};
use taktsim_units::{Count, SimDuration};

/// The most parts of a batch, the highest capacity of a machine, and the most
/// places an on-demand Source reaches through buffers alone: a batch is created
/// in one instant and an on-demand Source fills those buffers at time zero, so
/// more could exhaust memory on one PC and not on another, and a model that
/// loads must run the same everywhere.
pub(crate) const MAX_UNITS: u64 = 65_535;

/// The longest variant name in bytes, so its note always fits a record.
pub(crate) const MAX_NAME: usize = 255;

/// `batch` and a machine's `capacity`: above zero, at most 65,535 parts.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Units(pub(crate) Count);

impl Decode for Units {
    const EXPECTED: &'static str = "a count from 1 to 65535 parts, such as `2 parts`";
    const EXAMPLE: &'static str = "2 parts";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let count = Count::decode(node, cx)?;
        if !(1..=MAX_UNITS).contains(&count.get()) {
            cx.not_allowed(
                node,
                count.to_string(),
                "from 1 to 65535 parts: all of them are created or hold a place in one instant",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(count))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas
            .of::<Count>()
            .with("description", &"From 1 to 65535 parts.")
    }
}

/// A Buffer's `capacity`: above zero. A buffer of zero places is a direct edge.
/// With where it is written, for the check of what an on-demand Source fills
/// (ADR-0022, "The vocabulary").
#[derive(Debug, Clone, Copy)]
pub(crate) struct Places(pub(crate) Count, pub(crate) Location);

impl Decode for Places {
    const EXPECTED: &'static str = "a count of at least 1 parts, such as `20 parts`";
    const EXAMPLE: &'static str = "20 parts";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let count = Count::decode(node, cx)?;
        if count.get() == 0 {
            cx.not_allowed(
                node,
                count.to_string(),
                "at least 1 parts; a buffer of no places is a direct edge",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(count, node.start()))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<Count>().with(
            "description",
            &"The places of the buffer, at least 1. A buffer of no places is a direct edge. The \
              buffers an on-demand Source reaches through buffers alone hold at most 65535 \
              places together.",
        )
    }
}

/// A distribution that is not a constant `0s`: a repeating zero-length timer
/// never lets time advance, and a constant zero cycle is not a machine.
fn not_zero<T: Decode>(node: &Node, cx: &mut Decoder) -> Option<Distribution> {
    let distribution = Distribution::decode(node, cx)?;
    if distribution == Distribution::Constant(SimDuration::ZERO) {
        cx.not_allowed(
            node,
            distribution.to_string(),
            "a duration longer than 0s, or a distribution",
            T::EXAMPLE,
        );
        return None;
    }
    Some(distribution)
}

/// A distribution with a description in the schema; `$not_zero` also refuses a
/// constant `0s`.
macro_rules! duration_parameter {
    ($(#[$doc:meta])* $name:ident, $example:literal, $description:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy)]
        pub(crate) struct $name(pub(crate) Distribution);

        impl Decode for $name {
            const EXPECTED: &'static str = Distribution::EXPECTED;
            const EXAMPLE: &'static str = $example;

            fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
                not_zero::<Self>(node, cx).map(Self)
            }

            fn schema(schemas: &mut Schemas) -> Json {
                schemas.of::<Distribution>().with("description", &$description)
            }
        }
    };
}

duration_parameter!(
    /// A Source's `interarrival`.
    Interarrival,
    "{dist: exponential, mean: 40s}",
    "The time between batches, counted from the last part of the batch leaving. Absent: the \
     Source makes a part whenever the next component takes one. A bare duration is a constant."
);
duration_parameter!(
    /// A Machine's `cycle_time`.
    CycleTime,
    "{dist: lognormal, mean: 42s, sigma: 0.08}",
    "The time one unit takes, drawn when its cycle starts. A bare duration is a constant."
);
duration_parameter!(
    /// An Inspection's `inspection_time`.
    InspectionTime,
    "40s",
    "The time one inspection takes, per part, drawn when it starts. A bare duration is a \
     constant; not a constant 0s."
);
duration_parameter!(
    /// A Machine's `mtbf`.
    Mtbf,
    "{dist: exponential, mean: 6h}",
    "The up time from the end of a repair (or time zero) to the next failure, in calendar time: \
     it counts all the time the machine is up, whatever it does, so a failure can strike while \
     it works, waits, is blocked or changes over, and it never counts the time it is down. A bare \
     duration is a constant: the machine fails on a fixed schedule, so name a distribution \
     unless regular failures are meant. Comes with `mttr`."
);
duration_parameter!(
    /// A Machine's `mttr`.
    Mttr,
    "{dist: exponential, mean: 12min}",
    "The time a repair takes, drawn at each failure. While down the machine starts nothing, \
     takes nothing in and passes nothing on; each unit in its cycle pauses and, once repaired, resumes with the time \
     it had left, so nothing is lost or restarted. A bare duration is a constant. Comes with \
     `mtbf`."
);
duration_parameter!(
    /// A setup's `per_variant`.
    PerVariant,
    "4min",
    "The changeover time of any change of variant the `matrix` does not list."
);

/// A variant name in a value position: of the component-id form (ADR-0015), at
/// most 255 bytes, with its place for the check across the document.
#[derive(Debug, Clone)]
pub(crate) struct VariantRef(pub(crate) ComponentRef);

/// Reads text, as `String::decode` does, but a value that is not text gets
/// `example`, one valid value of its field, rather than text of any kind (issue #181,
/// finding 36).
pub(crate) fn text(node: &Node, cx: &mut Decoder, example: &'static str) -> Option<String> {
    if let Value::Str(s) = node.value() {
        return Some(s.clone());
    }
    cx.error(
        node.start(),
        LoadErrorKind::WrongType {
            expected: String::EXPECTED,
            example,
            found: node.found(),
        },
    );
    None
}

impl Decode for VariantRef {
    const EXPECTED: &'static str = "a variant name such as `premium`";
    const EXAMPLE: &'static str = "premium";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let name = text(node, cx, Self::EXAMPLE)?;
        if !is_variant_name(&name) {
            cx.not_allowed(node, name, VARIANT_NAME_RULE, Self::EXAMPLE);
            return None;
        }
        ComponentRef::decode(node, cx).map(Self)
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas
            .of::<ComponentRef>()
            .with("description", &"A variant name, declared by some Source.")
    }
}

impl Encode for VariantRef {
    fn encode(&self) -> Json {
        self.0.encode()
    }
}

/// What a variant name may be.
pub(crate) const VARIANT_NAME_RULE: &str =
    "a name like a component id, such as `premium`, of at most 255 bytes";

/// Whether `name` may name a variant.
pub(crate) fn is_variant_name(name: &str) -> bool {
    name.len() <= MAX_NAME && ComponentId::new(name).is_some()
}

/// Whether sampling `distribution` draws from a stream. A constant returns before
/// touching it (ADR-0024 §5).
pub(crate) const fn draws(distribution: &Distribution) -> bool {
    distribution.name().is_some()
}

/// An ideal time per unit, ISO 22400's planned run time per item: a constant duration
/// above zero (ADR-0039 §9). A distribution is the wrong type: the rated time of a
/// unit is one number.
#[derive(Debug, Clone, Copy)]
pub(crate) struct IdealDuration(pub(crate) SimDuration);

impl IdealDuration {
    /// What the schema says it is.
    const DESCRIPTION: &'static str = "The time one unit takes at the rated speed, a constant \
        duration above zero: ISO 22400's planned run time per item, what performance is \
        measured against. Absent: the mean time. Not above the mean time.";
}

impl Decode for IdealDuration {
    const EXPECTED: &'static str = "a duration above zero, such as `42s`";
    const EXAMPLE: &'static str = "42s";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let time = SimDuration::decode(node, cx)?;
        if time == SimDuration::ZERO {
            cx.not_allowed(
                node,
                "0s",
                "a duration above zero: the time one unit takes at the rated speed",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(time))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas
            .of::<SimDuration>()
            .with("description", &Self::DESCRIPTION)
    }
}

/// `ideal_cycle_time_by_variant`: a mapping from variant to an ideal time, sorted by
/// name, as `cycle_time_by_variant` is (ADR-0039 §9).
#[derive(Debug, Clone)]
pub(crate) struct IdealTimes(pub(crate) Vec<(ComponentRef, SimDuration)>);

impl Decode for IdealTimes {
    const EXPECTED: &'static str =
        "a mapping from variant to a duration above zero, such as `{premium: 55s}`";
    const EXAMPLE: &'static str = "{premium: 55s}";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Map(entries) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        let mut times = Vec::with_capacity(entries.len());
        let mut ok = true;
        for entry in entries {
            let read = cx.within(Segment::Key(entry.key().to_owned()), |cx| {
                let time = IdealDuration::decode(entry.value(), cx);
                if !is_variant_name(entry.key()) {
                    let kind = LoadErrorKind::NotAllowed {
                        found: entry.key().to_owned(),
                        allowed: VARIANT_NAME_RULE.to_owned(),
                        example: Self::EXAMPLE.to_owned(),
                    };
                    cx.error(entry.key_start(), kind);
                    return None;
                }
                Some((ComponentRef::from_key(entry, cx)?, time?.0))
            });
            match read {
                Some(time) => times.push(time),
                None => ok = false,
            }
        }
        times.sort_by(|a, b| a.0.id().cmp(b.0.id()));
        ok.then_some(Self(times))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("object")),
            ("propertyNames", schemas.of::<ComponentRef>()),
            ("additionalProperties", schemas.of::<IdealDuration>()),
            (
                "description",
                Json::from(
                    "The ideal time of one unit of a variant, instead of `ideal_cycle_time`. Each \
                     is a variant some Source declares; a variant not listed takes \
                     `ideal_cycle_time`, or else its own mean cycle time. Not above the \
                     variant's mean cycle time.",
                ),
            ),
        ])
    }
}

impl Encode for IdealTimes {
    fn encode(&self) -> Json {
        Json::Object(
            self.0
                .iter()
                .map(|(name, time)| (name.id().to_owned(), time.encode()))
                .collect(),
        )
    }
}

/// Refuses an ideal time above the mean time it applies to, since performance would
/// exceed 100 % in expectation (ADR-0039 §9): reported at `key` of the component, or
/// at its entry `variant`. Whether it was within the mean.
pub(crate) fn ideal_within_mean(
    fields: &mut Fields<'_, '_>,
    (key, variant): (&str, Option<&str>),
    ideal: SimDuration,
    mean: SimDuration,
) -> bool {
    if ideal <= mean {
        return true;
    }
    let Some(node) = fields.entry(key).map(|entry| entry.value().clone()) else {
        return true;
    };
    let value = match (variant, node.value()) {
        (Some(name), Value::Map(entries)) => entries
            .iter()
            .find(|entry| entry.key() == name)
            .map(|entry| entry.value().clone()),
        (Some(_), _) => None,
        (None, _) => Some(node.clone()),
    };
    let Some(value) = value else {
        return true;
    };
    let mean_text = mean.to_string();
    let report = |cx: &mut Decoder| {
        cx.not_allowed(
            &value,
            format!("{ideal}, above the mean time {mean_text}"),
            format!(
                "at most the mean time, {mean_text}: performance would exceed 100 % in \
                 expectation, which means the ideal time is wrong"
            ),
            mean_text.clone(),
        );
    };
    fields
        .decoder()
        .within(Segment::Key(key.to_owned()), |cx| match variant {
            Some(name) => cx.within(Segment::Key(name.to_owned()), report),
            None => report(cx),
        });
    false
}

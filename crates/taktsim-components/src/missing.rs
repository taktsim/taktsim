//! People who are missing by chance (ADR-0074 §6): how the share is written, and the draw
//! that says for each shift who is missing.

use taktsim_core::random::Stream;
use taktsim_core::{ComponentError, Context};
use taktsim_model::{Decode, Decoder, Encode, Fields, Json, Node, Record, Schemas, Value};
use taktsim_units::Ratio;

use crate::message::FlowMessage;

/// The most shifts in a row that somebody stays away on average: two years of work.
const MAX_SHIFTS: f64 = 500.0;

/// The share of a group's people who are missing: from 0 % to 90 %.
struct Share(Ratio);

impl Decode for Share {
    const EXPECTED: &'static str = "a percentage from 0% to 90%, such as `6%`";
    const EXAMPLE: &'static str = "6%";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let share = Ratio::decode(node, cx)?;
        if share.as_percent() < 0.0 || share.as_percent() > 90.0 {
            cx.not_allowed(
                node,
                share.to_string(),
                "a percentage from 0% to 90%: the share of the people who are missing, \
                 over many shifts",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(share))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<Ratio>().with(
            "description",
            &"The share of the people who are missing, over many shifts, from 0% to 90%, \
              written with its unit.",
        )
    }
}

/// How many shifts in a row somebody stays away, on average: 1 to [`MAX_SHIFTS`].
struct Shifts(f64);

impl Decode for Shifts {
    const EXPECTED: &'static str = "a number of shifts from 1 to 500, such as `3`";
    const EXAMPLE: &'static str = "3";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let shifts = match node.value() {
            Value::Int(_) | Value::Float(_) => f64::decode(node, cx)?,
            Value::Null | Value::Bool(_) | Value::Str(_) | Value::List(_) | Value::Map(_) => {
                cx.wrong_type::<Self>(node);
                return None;
            }
        };
        if (1.0..=MAX_SHIFTS).contains(&shifts) {
            return Some(Self(shifts));
        }
        cx.not_allowed(
            node,
            shifts.to_string(),
            "from 1 to 500 shifts",
            Self::EXAMPLE,
        );
        None
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("number")),
            ("minimum", Json::from(1)),
            ("maximum", Json::from(500)),
            (
                "description",
                Json::from(
                    "How many shifts in a row somebody who is missing stays away, on average. \
                     Absent: each shift is drawn on its own, whoever was missing in the last one.",
                ),
            ),
        ])
    }
}

/// `missing` of an Operator: a share, and how long somebody stays away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Missing {
    share: Ratio,
    shifts: Option<f64>,
}

impl Missing {
    /// Whether anybody is ever missing.
    pub(crate) fn happens(self) -> bool {
        self.share.as_fraction() > 0.0
    }

    /// The chances that the draws decide by.
    fn chances(self) -> Chances {
        let share = self.share.as_fraction();
        // Somebody away for `shifts` on average comes back after each with one in `shifts`; as
        // many leave as come back, so that the share stays: s·(1/L) = (1 − s)·leave.
        let (stays, leaves) = match self.shifts {
            Some(shifts) => (1.0 - 1.0 / shifts, share / (shifts * (1.0 - share))),
            None => (share, share),
        };
        Chances {
            first: share,
            stays,
            leaves,
        }
    }
}

/// The fewest shifts in a row at `share`: with fewer, those who are there would have to leave
/// with a chance above 1.
fn fewest(share: Ratio) -> f64 {
    // In percent, as people write it: 80 / 20 is 4, and 0.8 / (1 − 0.8) is a little more.
    let percent = share.as_percent();
    percent / (100.0 - percent)
}

/// The two written out.
struct Written(Missing);

impl Record for Written {
    const EXPECTED: &'static str = "who is missing by chance, such as `{share: 6%, shifts: 3}`";
    const EXAMPLE: &'static str = "{share: 6%, shifts: 3}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let share = fields.required::<Share>("share");
        let shifts = fields.optional::<Shifts>("shifts");
        let (Share(share), shifts) = (share?, shifts?.map(|shifts| shifts.0));
        if let Some(short) = shifts.filter(|shifts| *shifts < fewest(share))
            && let Some(entry) = fields.entry("shifts")
        {
            let node = entry.value().clone();
            // Two decimals, rounded up, so that what is said fits.
            let least = (fewest(share) * 100.0).ceil() / 100.0;
            fields
                .decoder()
                .within(taktsim_model::Segment::Key("shifts".to_owned()), |cx| {
                    cx.not_allowed(
                        &node,
                        format!("{short} shifts at {share}"),
                        format!(
                            "at least {least} shifts at {share}: with shorter stays, more people \
                             would have to leave than are there"
                        ),
                        least.to_string(),
                    );
                });
            return None;
        }
        Some(Self(Missing { share, shifts }))
    }
}

impl Decode for Missing {
    const EXPECTED: &'static str = "the share of the people who are missing by chance, such as \
                                    `6%`, or with how long they stay away, `{share: 6%, shifts: 3}`";
    const EXAMPLE: &'static str = "6%";
    const SCHEMA_NAME: Option<&'static str> = Some("Missing");

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        match node.value() {
            Value::Map(_) => Written::decode(node, cx).map(|written| written.0),
            Value::Str(_) => Share::decode(node, cx).map(|share| Self {
                share: share.0,
                shifts: None,
            }),
            Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::List(_) => {
                cx.wrong_type::<Self>(node);
                None
            }
        }
    }

    fn schema(schemas: &mut Schemas) -> Json {
        let share = schemas.of::<Share>();
        let written = schemas.of::<Written>();
        Json::object([
            ("anyOf", Json::Array(vec![share, written])),
            (
                "description",
                Json::from(
                    "Who is missing by chance, such as people who are ill: the share of the \
                     group's people, or `{share: 6%, shifts: 3}` with how many shifts in a row \
                     somebody stays away on average. Drawn for each person as a shift of the \
                     group's calendar begins, until the next one begins. An entry of `exceptions` \
                     says how many are missing on its date in place of the draw. Absent: nobody.",
                ),
            ),
        ])
    }
}

impl Encode for Missing {
    /// One spelling for each meaning.
    fn encode(&self) -> Json {
        match self.shifts {
            None => self.share.encode(),
            Some(shifts) => Json::object([
                ("share", self.share.encode()),
                ("shifts", Json::from(shifts)),
            ]),
        }
    }
}

/// With what chance somebody is missing.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Chances {
    /// In the first shift of the run.
    first: f64,
    /// In a shift after one in which they were missing.
    stays: f64,
    /// In a shift after one in which they were there.
    leaves: f64,
}

/// The draws of a group: each person has a stream of their own, so that one person more
/// changes nothing for the others, and draws once for each shift that the calendar usually has.
pub(crate) struct Draws {
    chances: Chances,
    /// Whether each was missing in the last shift; empty before the first.
    away: Vec<bool>,
    streams: Vec<Stream>,
    /// How many are missing in each shift drawn so far.
    missing: Vec<u16>,
}

impl Draws {
    pub(crate) fn new(missing: Missing) -> Self {
        Self {
            chances: missing.chances(),
            away: Vec::new(),
            streams: Vec::new(),
            missing: Vec::new(),
        }
    }

    /// Opens the streams of `people`, by number from 1 as results and traces give it.
    pub(crate) fn start(
        &mut self,
        people: usize,
        ctx: &mut Context<'_, FlowMessage>,
    ) -> Result<(), ComponentError> {
        self.streams = (1..=people)
            .map(|person| ctx.stream(&format!("missing/{person}")))
            .collect::<Result<_, _>>()?;
        Ok(())
    }

    /// How many are missing in the usual shift with the number `shift`, from 0. Those before it
    /// are drawn first, also if an exception took them away.
    pub(crate) fn of(&mut self, shift: usize) -> u16 {
        loop {
            if let Some(missing) = self.missing.get(shift) {
                return *missing;
            }
            let next = self.next();
            self.missing.push(next);
        }
    }

    /// Draws for the next shift how many are missing.
    fn next(&mut self) -> u16 {
        let Chances {
            first,
            stays,
            leaves,
        } = self.chances;
        let was = std::mem::take(&mut self.away);
        self.away = self
            .streams
            .iter_mut()
            .enumerate()
            .map(|(person, stream)| {
                let chance = match was.get(person) {
                    None => first,
                    Some(true) => stays,
                    Some(false) => leaves,
                };
                stream.next_open01() < chance
            })
            .collect();
        u16::try_from(self.away.iter().filter(|away| **away).count()).unwrap_or(u16::MAX)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // A failed unwrap is a failed test.
mod tests {
    use taktsim_core::random::StreamKey;

    use super::*;

    fn missing(percent: f64, shifts: Option<f64>) -> Missing {
        Missing {
            share: Ratio::from_percent(percent).unwrap(),
            shifts,
        }
    }

    /// 20 % for 4 shifts: after each, one in four comes back, and of the others
    /// 0.2 / (4 × 0.8) = 1/16 leaves, so that 0.2 × 1/4 = 0.8 × 1/16. Drawn each shift on its
    /// own, both chances are the share.
    #[test]
    fn the_chances_by_hand() {
        let close = |found: f64, by_hand: f64| assert!((found - by_hand).abs() < 1e-12, "{found}");
        let chances = missing(20.0, Some(4.0)).chances();
        close(chances.first, 0.2);
        close(chances.stays, 0.75);
        close(chances.leaves, 0.0625);
        let alone = missing(20.0, None).chances();
        close(alone.stays, 0.2);
        close(alone.leaves, 0.2);
        // At 75 %, nobody can be away for fewer than 3 shifts: then all others leave.
        for (percent, shifts) in [(50.0, 1.0), (75.0, 3.0), (80.0, 4.0), (90.0, 9.0)] {
            let least = fewest(Ratio::from_percent(percent).unwrap());
            assert!(
                least <= shifts && least > shifts - 1e-9,
                "{percent}: {least}"
            );
        }
        close(missing(75.0, Some(3.0)).chances().leaves, 1.0);
    }

    /// One person more changes nothing for the others.
    #[test]
    fn each_person_has_draws_of_their_own() {
        let drawn = |people: u32| -> Vec<Vec<bool>> {
            let mut draws = Draws::new(missing(30.0, Some(2.0)));
            draws.streams = (1..=people)
                .map(|n| Stream::new(7, StreamKey::new("fitters", &format!("missing/{n}"))))
                .collect();
            (0..50)
                .map(|_| {
                    draws.next();
                    draws.away.clone()
                })
                .collect()
        };
        for (two, three) in drawn(2).iter().zip(drawn(3)) {
            assert_eq!(two[..], three[..2]);
        }
    }
}

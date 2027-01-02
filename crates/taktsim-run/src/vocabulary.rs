//! The words of the result documents that the program itself decides by: the units of a
//! value and the reasons for no interval. Each is a type that names the words of this
//! build and keeps any other as it stands, so that a document of another domain or of a
//! later build reads back unchanged.

use taktsim_model::{Decode, Decoder, Encode, Json, Node, Schemas};
use taktsim_stats::NoInterval;

/// An enum of words with `Other` for the rest. In a document it is a string.
macro_rules! open_words {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $( $(#[$vmeta:meta])* $variant:ident = $word:literal ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $( $(#[$vmeta])* $variant, )*
            /// A word that this build does not name.
            Other(String),
        }

        impl $name {
            #[doc = concat!("The word, as in the documents.\n\n```\nassert_eq!(taktsim_run::", stringify!($name), "::from(\"new\").as_str(), \"new\");\n```")]
            #[must_use]
            pub fn as_str(&self) -> &str {
                match self {
                    $( Self::$variant => $word, )*
                    Self::Other(word) => word,
                }
            }
        }

        impl From<&str> for $name {
            fn from(word: &str) -> Self {
                match word {
                    $( $word => Self::$variant, )*
                    other => Self::Other(other.to_owned()),
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl PartialEq<str> for $name {
            fn eq(&self, other: &str) -> bool {
                self.as_str() == other
            }
        }

        impl PartialEq<&str> for $name {
            fn eq(&self, other: &&str) -> bool {
                self.as_str() == *other
            }
        }

        impl Encode for $name {
            fn encode(&self) -> Json {
                self.as_str().into()
            }
        }

        /// As text: a document's reader and its schema see a string.
        impl Decode for $name {
            const EXPECTED: &'static str = String::EXPECTED;
            const EXAMPLE: &'static str = String::EXAMPLE;

            fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
                String::decode(node, cx).map(|word| word.as_str().into())
            }

            fn schema(schemas: &mut Schemas) -> Json {
                String::schema(schemas)
            }
        }

        #[cfg(test)]
        impl $name {
            /// Every word of this build.
            const NAMED: &'static [Self] = &[$( Self::$variant ),*];
        }
    };
}

open_words! {
    /// The unit of a metric's values: always a base unit, so a rate is per second and a
    /// share is a fraction.
    ///
    /// ```
    /// use taktsim_run::MetricUnit;
    ///
    /// assert_eq!(MetricUnit::from("items/s"), MetricUnit::ItemsPerSecond);
    /// assert_eq!(MetricUnit::Seconds.to_string(), "s");
    /// // Another domain can count in its own words.
    /// assert_eq!(MetricUnit::from("beds"), MetricUnit::Other("beds".into()));
    /// ```
    pub enum MetricUnit {
        /// The engine's items: parts, or lots of a continuous material.
        Items = "items",
        /// A rate of delivery.
        ItemsPerSecond = "items/s",
        /// A share of time, parts or orders, as a fraction.
        Share = "share",
        /// A time.
        Seconds = "s",
        /// A count of outcomes: a part inspected twice counts twice (ADR-0035 §8).
        Outcomes = "outcomes",
        /// A count of changeovers (ADR-0039 §7).
        Setups = "setups",
        /// A count of stops (ADR-0067 §6).
        Stops = "stops",
        /// A count of orders (ADR-0056 §5).
        Orders = "orders",
    }
}

impl MetricUnit {
    /// Of a rate, what it counts per second: `items` of `items/s`.
    pub(crate) fn per_second(&self) -> Option<&str> {
        self.as_str().strip_suffix("/s")
    }
}

open_words! {
    /// Why a value or a difference has no interval.
    ///
    /// ```
    /// use taktsim_run::NoIntervalReason;
    ///
    /// let reason = NoIntervalReason::from("no_random_draws");
    /// assert_eq!(reason, NoIntervalReason::NoRandomDraws);
    /// assert_eq!(reason, "no_random_draws");
    /// // The reason of a later build stays as it is.
    /// assert_eq!(NoIntervalReason::from("too_cold").as_str(), "too_cold");
    /// ```
    pub enum NoIntervalReason {
        /// One run has no spread.
        SingleReplication = "single_replication",
        /// The model draws nothing, so the number is exact for it.
        NoRandomDraws = "no_random_draws",
        /// Every value is the same, which an interval of width zero would call certain.
        NoVariationObserved = "no_variation_observed",
        /// Of several runs, one defines the value.
        OneDefinedValue = "one_defined_value",
        /// No value is defined.
        Undefined = "undefined",
        /// The interval could not be computed.
        NoInterval = "no_interval",
        /// The measured data have one period.
        SinglePeriod = "single_period",
        /// The measured value is one course of events: the shifts of one plant, or an order,
        /// which is finished once.
        SingleRealization = "single_realization",
        /// Every pair differs by the same number other than 0.
        NoSpread = "no_spread",
        /// Fewer than two pairs of runs are defined on both sides.
        TooFewPairs = "too_few_pairs",
        /// The value is defined in no run of one side.
        UndefinedInRun = "undefined_in_run",
        /// A share of a few yes-or-no answers per run, over runs that are not paired.
        UnpairedShare = "unpaired_share",
    }
}

impl From<NoInterval> for NoIntervalReason {
    fn from(reason: NoInterval) -> Self {
        match reason {
            NoInterval::NoVariationObserved => Self::NoVariationObserved,
            NoInterval::NoSpread => Self::NoSpread,
            NoInterval::TooFewPairs => Self::TooFewPairs,
            NoInterval::SingleReplication => Self::SingleReplication,
            NoInterval::UndefinedInRun => Self::UndefinedInRun,
            NoInterval::NoRandomDraws => Self::NoRandomDraws,
            NoInterval::UnpairedShare => Self::UnpairedShare,
        }
    }
}

#[cfg(test)]
mod tests {
    use taktsim_model::{Format, decode_str};

    use super::*;

    #[test]
    fn every_word_reads_back_as_itself() {
        for unit in MetricUnit::NAMED {
            assert_eq!(&MetricUnit::from(unit.as_str()), unit);
            assert_eq!(unit.encode(), Json::from(unit.as_str()));
        }
        for reason in NoIntervalReason::NAMED {
            assert_eq!(&NoIntervalReason::from(reason.as_str()), reason);
        }
        let other: MetricUnit = decode_str("Beds/s", Format::Yaml).unwrap();
        assert_eq!(other, MetricUnit::Other("Beds/s".to_owned()));
        assert_eq!(other.encode(), Json::from("Beds/s"));
        assert_eq!(other.per_second(), Some("Beds"));
    }

    /// The words are a public format, so they are written here a second time.
    #[test]
    fn the_words_are_these() {
        let units: Vec<&str> = MetricUnit::NAMED.iter().map(MetricUnit::as_str).collect();
        assert_eq!(
            units.join(" "),
            "items items/s share s outcomes setups stops orders"
        );
        let reasons = NoIntervalReason::NAMED.iter();
        let reasons: Vec<&str> = reasons.map(NoIntervalReason::as_str).collect();
        assert_eq!(
            reasons.join(" "),
            "single_replication no_random_draws no_variation_observed one_defined_value undefined \
             no_interval single_period single_realization no_spread too_few_pairs undefined_in_run \
             unpaired_share"
        );
    }

    #[test]
    fn a_reason_has_the_word_of_the_statistics() {
        for reason in [
            NoInterval::NoVariationObserved,
            NoInterval::NoSpread,
            NoInterval::TooFewPairs,
            NoInterval::SingleReplication,
            NoInterval::UndefinedInRun,
            NoInterval::NoRandomDraws,
            NoInterval::UnpairedShare,
        ] {
            assert_eq!(NoIntervalReason::from(reason), reason.as_str());
        }
    }
}

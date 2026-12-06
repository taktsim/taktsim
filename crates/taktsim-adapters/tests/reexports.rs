//! The time types moved to `taktsim-units` (ADR-0036 §2) and are re-exported here at
//! their old path: the same types, not copies, so a value of one is a value of the other.

#![cfg(feature = "csv")]

use std::any::TypeId;

use taktsim_adapters::observation as adapters;
use taktsim_units::instant as units;

#[test]
fn adapters_reexports_the_time_types_of_units() {
    assert_eq!(
        TypeId::of::<adapters::Timestamp>(),
        TypeId::of::<units::Timestamp>()
    );
    assert_eq!(
        TypeId::of::<adapters::UtcOffset>(),
        TypeId::of::<units::UtcOffset>()
    );
    assert_eq!(
        TypeId::of::<adapters::SourceOffset>(),
        TypeId::of::<units::SourceOffset>()
    );
    assert_eq!(
        TypeId::of::<adapters::NaiveTimestamps>(),
        TypeId::of::<units::NaiveTimestamps>()
    );
    assert_eq!(
        TypeId::of::<adapters::Rfc3339>(),
        TypeId::of::<units::Rfc3339>()
    );
    assert_eq!(
        TypeId::of::<adapters::TimestampError>(),
        TypeId::of::<units::TimestampError>()
    );

    // One parser: a value read through either path is the same value.
    let text = "2026-03-02T06:00:00+01:00";
    let through_units: (units::Timestamp, units::SourceOffset) =
        units::Timestamp::parse_rfc3339(text).expect("a valid timestamp");
    let through_adapters = adapters::Timestamp::parse_rfc3339(text).expect("a valid timestamp");
    assert_eq!(through_units, through_adapters);
}

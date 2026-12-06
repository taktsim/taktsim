//! `experiment.start` (ADR-0036 §1): read with ADR-0017's parser, written in one
//! canonical text that keeps the offset, in the model hash and not the system hash, and
//! absent without a trace. The malformed spellings are in the corpus
//! (`data/malformed/experiment-start-*.yaml`).

mod support;

use proptest::prelude::*;
use support::catalog;
use taktsim_model::{Format, LoadErrorKind, Loader, Model, Start, StartError};
use taktsim_units::SimDuration;
use taktsim_units::instant::{Timestamp, TimestampError};

fn model(experiment: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: m}}\nexperiment: {experiment}\n\
         components: [{{id: source, type: Source, interarrival: 1min}}, {{id: cut, type: Machine, cycle_time: 42s}}, {{id: sink, type: Sink}}]\n\
         flow: [[source, cut, sink]]\n"
    )
}

#[allow(clippy::unwrap_used)] // Test helper: the text is a valid model.
fn load(experiment: &str) -> Model {
    Loader::new(&catalog())
        .load_str(&model(experiment), Format::Yaml)
        .unwrap()
}

#[allow(clippy::expect_used)] // Test helper: the text is a refused model.
fn load_err(experiment: &str) -> LoadErrorKind {
    Loader::new(&catalog())
        .load_str(&model(experiment), Format::Yaml)
        .expect_err("refused")
        .first()
        .kind()
        .clone()
}

#[test]
fn a_start_is_read_and_written_canonically() {
    let model = load(r#"{type: terminating, horizon: 8h, start: "2026-03-02 06:00:00.5+01:00"}"#);
    let start = model.document().experiment().start().expect("a start");
    assert_eq!(start.to_string(), "2026-03-02T06:00:00.500+01:00");
    assert_eq!(start.instant().to_string(), "2026-03-02T05:00:00.500Z");
    assert!(
        model.canonical_json().contains(
            r#""experiment":{"horizon":"8h","start":"2026-03-02T06:00:00.500+01:00","type":"terminating"}"#
        ),
        "{}",
        model.canonical_json()
    );
    // The canonical JSON is itself a model with the same start and hash.
    let again = Loader::new(&catalog())
        .load_str(model.canonical_json(), Format::Json)
        .expect("canonical JSON loads");
    assert_eq!(again.hash(), model.hash());
    assert_eq!(again.document().experiment().start(), Some(start));
}

#[test]
fn a_model_without_start_keeps_its_bytes() {
    let without = load("{type: terminating, horizon: 8h}");
    assert_eq!(without.document().experiment().start(), None);
    assert!(
        !without.canonical_json().contains("start"),
        "{}",
        without.canonical_json()
    );
    // The canonical text of a model without a start is the one the same model had
    // before ADR-0036: its experiment is exactly `{horizon, type}`.
    assert!(
        without
            .canonical_json()
            .contains(r#""experiment":{"horizon":"8h","type":"terminating"}"#)
    );
    // Adding a start and taking it away again gives the same bytes and hashes.
    let with = load(r#"{type: terminating, horizon: 8h, start: "2026-03-02T06:00:00+01:00"}"#);
    let stripped = with
        .canonical_json()
        .replace(r#","start":"2026-03-02T06:00:00+01:00""#, "");
    assert_eq!(stripped, without.canonical_json());
}

#[test]
fn start_is_not_in_the_system_hash() {
    let without = load("{type: terminating, horizon: 8h}");
    let berlin = load(r#"{type: terminating, horizon: 8h, start: "2026-03-02T06:00:00+01:00"}"#);
    let utc = load(r#"{type: terminating, horizon: 8h, start: "2026-03-02T05:00:00Z"}"#);
    assert_eq!(berlin.system_hash(), without.system_hash());
    assert_eq!(utc.system_hash(), without.system_hash());
    assert_ne!(berlin.hash(), without.hash());
    // The same instant in another offset is another model: its local time differs,
    // and a plant's calendar reads local time.
    assert_eq!(
        berlin.document().experiment().start().map(Start::instant),
        utc.document().experiment().start().map(Start::instant)
    );
    assert_ne!(berlin.hash(), utc.hash());
}

#[test]
fn the_refusals_say_why() {
    let cases = [
        (
            "2026-03-02T06:00:00",
            StartError::Timestamp(TimestampError::MissingOffset),
        ),
        ("2026-03-02T06:00:00-00:00", StartError::UnknownOffset),
        (
            "2016-12-31T23:59:60Z",
            StartError::Timestamp(TimestampError::LeapSecond),
        ),
    ];
    for (text, reason) in cases {
        let kind = load_err(&format!(
            "{{type: terminating, horizon: 8h, start: \"{text}\"}}"
        ));
        assert_eq!(
            kind,
            LoadErrorKind::InvalidStart {
                found: text.to_owned(),
                reason
            },
            "{text}"
        );
        assert_eq!(kind.name(), "model.invalid_start");
        assert_eq!(kind.found().as_deref(), Some(text));
        assert!(kind.allowed().is_some_and(|a| a.contains("RFC 3339")));
        assert_eq!(
            kind.example().as_deref(),
            Some("start: \"2026-03-02T06:00:00+01:00\"")
        );
    }
}

#[test]
fn a_run_that_ends_after_2262_is_refused() {
    let kind = load_err(r#"{type: terminating, horizon: 30d, start: "2262-04-01T00:00:00Z"}"#);
    assert_eq!(kind.name(), "model.start_out_of_range");
    assert!(kind.allowed().is_some_and(|a| a.contains("30d")), "{kind}");
    // The last horizon that fits loads.
    let model = load(r#"{type: terminating, horizon: 10d, start: "2262-04-01T00:00:00Z"}"#);
    // A longer horizon given later is refused with the same error.
    let error = model
        .with_horizon("30d".parse::<SimDuration>().expect("a duration"))
        .expect_err("refused");
    assert_eq!(error.first().kind().name(), "model.start_out_of_range");
    assert_eq!(error.first().path().to_string(), "experiment.horizon");
    assert!(
        model
            .with_horizon("1d".parse::<SimDuration>().expect("a duration"))
            .is_ok()
    );
}

#[test]
fn the_end_of_a_run_is_start_plus_horizon_exactly() {
    let start: Start = "2026-03-29T00:30:00.000000001+01:00"
        .parse()
        .expect("start");
    let end = start
        .end_after(SimDuration::from_nanos(8 * 3_600_000_000_000))
        .expect("in range");
    assert_eq!(
        end.as_unix_nanos() - start.instant().as_unix_nanos(),
        8 * 3_600_000_000_000
    );
    assert_eq!(start.end_after(SimDuration::from_nanos(u64::MAX)), None);
}

/// One spelling of a start: the instant, its offset in minutes, the separator between
/// date and time, how many fraction digits are written, and how UTC is spelled.
fn spelling() -> impl Strategy<Value = (String, Timestamp, i16)> {
    (
        // Whole seconds and nanos within the range a timestamp holds, with room for
        // the offset.
        -9_000_000_000_i64..9_000_000_000,
        0_u32..1_000_000_000,
        -1439_i16..=1439,
        prop_oneof![Just('T'), Just('t'), Just(' ')],
        0_usize..=9,
        prop_oneof![Just("Z"), Just("z"), Just("+00:00")],
    )
        .prop_map(|(secs, nanos, minutes, separator, digits, utc)| {
            let instant = Timestamp::from_unix_nanos(secs * 1_000_000_000);
            // Keep only the digits written, so the instant is what the text says.
            let scale = 10_u32.pow(9 - u32::try_from(digits).unwrap_or(9));
            let nanos = nanos / scale * scale;
            let instant = Timestamp::from_unix_nanos(instant.as_unix_nanos() + i64::from(nanos));
            let local = instant.as_unix_nanos() + i64::from(minutes) * 60_000_000_000;
            let local = Timestamp::from_unix_nanos(local).to_string();
            // `YYYY-MM-DDTHH:MM:SS[.fff…]Z` in local time; rewrite separator,
            // fraction and offset.
            let (date, rest) = local.split_at(10);
            let clock = &rest[1..9];
            let fraction = if digits == 0 {
                String::new()
            } else {
                format!(".{nanos:09}")[..=digits].to_owned()
            };
            let offset = if minutes == 0 {
                utc.to_owned()
            } else {
                let sign = if minutes < 0 { '-' } else { '+' };
                let m = minutes.unsigned_abs();
                format!("{sign}{:02}:{:02}", m / 60, m % 60)
            };
            (
                format!("{date}{separator}{clock}{fraction}{offset}"),
                instant,
                minutes,
            )
        })
}

proptest! {
    /// Every accepted spelling normalizes to one canonical text, which reads back to
    /// the same start and writes itself again.
    #[test]
    fn start_is_canonical((text, instant, minutes) in spelling()) {
        let start: Start = text.parse().map_err(|e| TestCaseError::fail(format!("{text}: {e}")))?;
        prop_assert_eq!(start.instant(), instant);
        prop_assert_eq!(start.offset().minutes(), minutes);
        let canonical = start.to_string();
        let again: Start = canonical.parse().map_err(|e| TestCaseError::fail(format!("{canonical}: {e}")))?;
        prop_assert_eq!(again, start);
        prop_assert_eq!(again.to_string(), canonical.clone());
        // `T`, a fraction of 0, 3, 6 or 9 digits, and `Z` or `±hh:mm`.
        prop_assert_eq!(&canonical[10..11], "T");
        let fraction = canonical[19..].split(['Z', '+', '-']).next().unwrap_or_default();
        prop_assert!([0, 4, 7, 10].contains(&fraction.len()), "{}", canonical);
        prop_assert_eq!(canonical.ends_with('Z'), minutes == 0);
    }
}

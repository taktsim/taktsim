//! Golden traces of reference models (spec §7 Layer 2, ADR-0021): each run must
//! reproduce its committed snapshot, stream hash included, on every tier-1
//! target, and each replays. A snapshot changes only with an intended engine
//! change, and the commit says why (CLAUDE.md).

mod support;

use support::{
    check_inspections, check_materials, check_records, document, load, registry, run_model, t,
    with_lists,
};
use taktsim_components::FlowMessage;
use taktsim_core::{EngineConfig, TraceSink};
use taktsim_trace::golden::{self, Case, Golden};
use taktsim_trace::{Header, ModelHash, Record, SystemHash, TraceHash, TraceWriter};

/// The SHA-256 of every record's line of case `name`, by the code of M5
/// (ADR-0022), before any decision was written. A record of M5 keeps its line for
/// ever under this format, and no event moves (ADR-0023 §10).
const M5_EVENT_LINES: [(&str, &str); 6] = [
    (
        "m5_same_instant_chain",
        "3cd18211597ec93ac1effc46cacfc1daa6d9ddbd1f353a690123d366e7379d32",
    ),
    (
        "m5_chain",
        "2eaaed55391579195db144cd5e7028e9d0119007bfe20b479255c155fb3bb87a",
    ),
    (
        "m5_setup_mix",
        "f537f473597ad399fb628ddf75389e197b0889fa1546d0c798570631585ceb0c",
    ),
    (
        "m5_capacity2",
        "a0328ce33add50b8099e13ace9a0eb6f84ff761a6a291db18d7ca18bcb42d5d6",
    ),
    (
        "m5_branch_merge",
        "fc3c2befdab4046b877e7d5d1b527d25c7a8b821fcac0e43cdcfd8ebb5ed7156",
    ),
    (
        "m5_failures",
        "9b8bbbc6e4eeb04fe4273b1a3395c572aa3187af81337e6a44e11b1c96ed97f3",
    ),
];

/// The SHA-256 of every record's line and the stream hash of each case, as written
/// under `taktsim-components/2`, before ADR-0035 added the Inspection. A model
/// without one keeps its records under `taktsim-components/3`: only the header names
/// the new format (ADR-0035 §6). `taktsim-components/4` adds the notes of [`is_start`]
/// and changes nothing else, so without them every hash still holds (ADR-0061 §7).
const KEPT_RECORDS: [(&str, &str, &str); 9] = [
    (
        "m5_branch_merge",
        "f2932a7d1a420f91fcb41b8e49f464f82a86ee485f7179d5677ec20942531236",
        "1c97ac22537507598df1dbddee4dba7a15b615da1df942c20db4c0930c33b413",
    ),
    (
        "m5_capacity2",
        "a0328ce33add50b8099e13ace9a0eb6f84ff761a6a291db18d7ca18bcb42d5d6",
        "50fa9348ac7f6f0ab9afed9132d734547b694f0609b8e2c87b929d3ee439aa58",
    ),
    (
        "m5_chain",
        "2eaaed55391579195db144cd5e7028e9d0119007bfe20b479255c155fb3bb87a",
        "6fd7c4e7ae10063df7cb551fcdd3f7a83e0f793877315a31c8ee3759b7c6b0bf",
    ),
    (
        "m5_failures",
        "9b8bbbc6e4eeb04fe4273b1a3395c572aa3187af81337e6a44e11b1c96ed97f3",
        "86c0d1681a4d6cf35cb027ca876aa929464b30ebe7818898d5cceaf02f01afbf",
    ),
    (
        "m5_same_instant_chain",
        "b94d47114b91c0cf719b16ed977319b1582ec59ccb1378e95495e6a99de1bf32",
        "7dd2f591cb3df10f747e5492ad69d7529f6ec5f0635d8935d6331803ef7de7d8",
    ),
    (
        "m5_setup_mix",
        "f537f473597ad399fb628ddf75389e197b0889fa1546d0c798570631585ceb0c",
        // ADR-0039 §7: a model with setups gains a tag-28 note per changeover, so its
        // stream changed once; its other records did not (the line hash above).
        "abc3999c87979cd49101982e94b64d594d04dce2f95d3b2a4fbc8ff8560db7b9",
    ),
    (
        "m6_branch_merge",
        "3c51aa03797b82872441065642bc2bebeeabc36e2ea4108393961b7d08c99609",
        // A model with setups: see `m5_setup_mix`.
        "7400339bb4b78f4833e724107c3593119844ff594fefd58779280d5c598ffb76",
    ),
    (
        "m6_pool",
        "46bb57c598dd0a045ec11257cfd4421641d170e32b2ccb4cf1247837411b2a67",
        "078d637214a9a803cae5a2e3f23ee5e2e6e4596094f183ba60b2ba0c7b7c2fb9",
    ),
    (
        "m6_rework",
        "860acc80331293c26b005203222ec0a96cb15ee291d6f176c7e66dae4279a3c8",
        "43a64da5a0276e39907ebb410d8d583b591f559471e53931ccf1751b62bc3b2a",
    ),
];

/// The stream hash of every other case as written under `taktsim-components/3`, before
/// ADR-0061 §7 added the notes of [`is_start`]: without them it still holds.
const KEPT_STREAMS: [(&str, &str); 8] = [
    (
        "m15c_sequence",
        "94993ada31067198681887f5a415b0775befda6e8232be92328d52c8e7966bf5",
    ),
    (
        "m17_rework",
        "7b22c8e18727d4f256d7dcf8851d2ead793fabe13bbbbe1cb528339502e5b0a4",
    ),
    (
        "m17_retest",
        "9a4b5988c44628294389992edbc708868979d5514fd0cf6dc21ec0490f22f82e",
    ),
    (
        "m22_repair_bench",
        "de7025cc5a3d0b4a7fe1573b860c3b0773d89cff98dd0d0c9db033eca409e14e",
    ),
    (
        "m23_assembly",
        "d1ecc435c10324d06122a9b3ce39f7396316b14b6509585043aa8b351e03b30e",
    ),
    (
        "m23_split",
        "e04a1267465419bf13f7d6acc71c9ea23ca359bb0b4437eacab125a835752044",
    ),
    (
        "m25_paced_line",
        "795cf5949fddba25a39934a80494cb1537abf8e637e1f3782980f04e348c6a5b",
    ),
    (
        "m25_joint_changeover",
        "370585f0afa090e3905b9dea000d47701fd852544444bffa110d5ac6cba1c7af",
    ),
];

/// Whether `record` is the note of a changeover's start (ADR-0039 §7).
fn is_changeover(record: &Record<FlowMessage>) -> bool {
    matches!(
        record,
        Record::Note {
            message: FlowMessage::Changeover { .. },
            ..
        }
    )
}

/// Whether `record` is a note that ADR-0061 §7 added under `taktsim-components/4`: the
/// start of a cycle or of a takt.
fn is_start(record: &Record<FlowMessage>) -> bool {
    matches!(
        record,
        Record::Note {
            message: FlowMessage::CycleStarted { .. } | FlowMessage::TaktStarted,
            ..
        }
    )
}

/// The stream hash of `records`, written again.
#[allow(clippy::unwrap_used)] // Test helper.
fn stream_hash<'a>(
    header: &Header,
    records: impl Iterator<Item = &'a Record<FlowMessage>>,
) -> String {
    let mut writer = TraceWriter::new(std::io::sink(), header).unwrap();
    for record in records {
        writer.record(&record.as_trace());
    }
    writer.finish().unwrap().1.hash.to_string()
}

/// Records case `name` from `yaml` with `seed`, compares its snapshot and checks that every
/// record explains itself (ADR-0023 §9).
#[allow(clippy::unwrap_used)] // Test helper.
fn snapshot<'a>(
    name: &'a str,
    seed: u64,
    horizon: &str,
    yaml: &str,
) -> (Case<'a>, Golden, support::Run) {
    let model = load(yaml);
    let registry = registry();
    let case = Case {
        name,
        model_hash: ModelHash::from_bytes(*model.hash().as_bytes()),
        system_hash: SystemHash::from_bytes(*model.system_hash().as_bytes()),
        until: t(horizon),
    };
    let golden = golden::record(&case, || {
        Ok(registry
            .build(model.document(), EngineConfig::new(seed))
            .unwrap())
    })
    .unwrap();
    insta::assert_snapshot!(name, golden.snapshot());
    let run = run_model(&model, seed);
    check_records(&run);
    (case, golden, run)
}

/// [`snapshot`] of a case that is older than the notes of [`is_start`]: without them its
/// records are what they were.
fn case(name: &str, seed: u64, horizon: &str, yaml: &str) {
    let (case, golden, run) = snapshot(name, seed, horizon, yaml);
    // Every record but a changeover's note, which ADR-0039 §7 adds to a model with
    // setups: the rest keeps its lines.
    let mut all = String::new();
    let mut starts = 0;
    for record in &run.records {
        if is_start(record) {
            starts += 1;
        }
        if is_changeover(record) || is_start(record) {
            continue;
        }
        all.push_str(&record.display(&run.names).to_string());
        all.push('\n');
    }
    let lines = TraceHash::sha256(all.as_bytes()).to_string();
    assert!(starts > 0, "{name}: no cycle starts");
    // The stream without the notes of `taktsim-components/4`, and that they are all that
    // is left out: with them it is the golden one.
    let header = Header::new::<FlowMessage>(
        case.model_hash,
        case.system_hash,
        Some(seed),
        run.names.clone(),
    );
    let whole = stream_hash(&header, run.records.iter());
    assert_eq!(whole, golden.summary().hash.to_string(), "{name}");
    let stream = stream_hash(&header, run.records.iter().filter(|r| !is_start(r)));
    let kept = KEPT_RECORDS.iter().find(|(case, _, _)| *case == name);
    if let Some((_, pinned_lines, pinned_stream)) = kept {
        assert_eq!(lines, *pinned_lines, "{name}: a record's line changed");
        assert_eq!(stream, *pinned_stream, "{name}: the stream hash changed");
    }
    let since = KEPT_STREAMS.iter().find(|(case, _)| *case == name);
    // Each case has its stream from before in one of the two lists.
    assert!(kept.is_some() != since.is_some(), "{name}");
    if let Some((_, pinned)) = since {
        assert_eq!(stream, *pinned, "{name}: the stream hash changed");
    }
    if let Some((_, pinned)) = M5_EVENT_LINES.iter().find(|(case, _)| *case == name) {
        let mut lines = String::new();
        for record in &run.records {
            // A decision is what M6 adds; everything else stays as it was.
            if !matches!(record, Record::Decision { .. })
                && !is_changeover(record)
                && !is_start(record)
            {
                lines.push_str(&record.display(&run.names).to_string());
                lines.push('\n');
            }
        }
        assert_eq!(
            TraceHash::sha256(lines.as_bytes()).to_string(),
            *pinned,
            "{name}: an event line of M5 changed"
        );
    }
}

/// Every case written before ADR-0035 keeps its records and its stream hash: the move
/// to `taktsim-components/3` changes only the header's format (ADR-0035 §6).
#[test]
fn models_without_inspection_keep_their_records() {
    m5_event_lines_are_unchanged();
    m6_branch_merge();
    m6_pool();
    m6_rework();
    assert_eq!(KEPT_RECORDS.len(), 9);
}

/// ADR-0039 §7: a model without setups keeps its trace bytes, its stream hash pinned in
/// `KEPT_RECORDS`; a model with setups gains the changeover's note and nothing else,
/// since [`case`] pins the hash of every other line, unchanged since before ADR-0039.
#[test]
fn models_keep_their_dynamics() {
    let with_setups = ["m5_setup_mix", "m6_branch_merge"];
    let kept_bytes = KEPT_RECORDS
        .iter()
        .filter(|(name, _, _)| !with_setups.contains(name))
        .count();
    assert_eq!(kept_bytes, 7);
    models_without_inspection_keep_their_records();
    m15c_sequence();
}

/// Every case of M5 passes through [`case`], which compares its lines.
#[test]
fn m5_event_lines_are_unchanged() {
    assert_eq!(M5_EVENT_LINES.len(), 6);
    chain();
    failures();
    setup_mix();
    capacity2();
    branch_merge();
    same_instant_chain();
}

#[test]
fn chain() {
    let yaml = document(
        "1h",
        "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 40s}}\n  \
         - {id: cut, type: Machine, cycle_time: {dist: lognormal, mean: 42s, sigma: 0.08}}\n  \
         - {id: buf1, type: Buffer, capacity: 5 parts}\n  \
         - {id: weld, type: Machine, cycle_time: 45s}\n  - {id: sink, type: Sink}",
        "  - [source, cut, buf1, weld, sink]",
    );
    case("m5_chain", 42, "1h", &yaml);
}

#[test]
fn failures() {
    let yaml = document(
        "8h",
        "  - {id: source, type: Source}\n  \
         - {id: cut, type: Machine, cycle_time: {dist: lognormal, mean: 42s, sigma: 0.5}, mtbf: {dist: exponential, mean: 1h}, mttr: {dist: exponential, mean: 3min}}\n  \
         - {id: buf1, type: Buffer, capacity: 5 parts}\n  \
         - {id: weld, type: Machine, cycle_time: {dist: lognormal, mean: 45s, sigma: 0.5}, mtbf: 2h, mttr: 2min}\n  \
         - {id: sink, type: Sink}",
        "  - [source, cut, buf1, weld, sink]",
    );
    case("m5_failures", 7, "8h", &yaml);
}

#[test]
fn setup_mix() {
    let yaml = document(
        "4h",
        "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 5min}, batch: 4 parts, variants: {basic: 60%, premium: 30%, special: 10%}, priority: 2}\n  \
         - {id: buf, type: Buffer, capacity: 12 parts, discipline: priority}\n  \
         - id: weld\n    type: Machine\n    cycle_time: {dist: uniform, min: 40s, max: 50s}\n    \
         setup:\n      per_variant: {dist: triangular, min: 2min, mode: 4min, max: 6min}\n      \
         matrix:\n        - {from: basic, to: premium, time: 6min}\n        \
         - {from: premium, to: basic, time: 0s}\n  - {id: sink, type: Sink}",
        "  - [source, buf, weld, sink]",
    );
    case("m5_setup_mix", 2026, "4h", &yaml);
}

#[test]
fn capacity2() {
    let yaml = document(
        "4h",
        "  - {id: source, type: Source}\n  \
         - {id: m, type: Machine, cycle_time: {dist: exponential, mean: 1min}, capacity: 2 parts, mtbf: {dist: gamma, mean: 40min, cv: 0.5}, mttr: {dist: erlang, mean: 2min, k: 3}}\n  \
         - {id: buf, type: Buffer, capacity: 3 parts, discipline: lifo}\n  \
         - {id: press, type: Machine, cycle_time: {dist: weibull, scale: 40s, shape: 1.5}}\n  \
         - {id: sink, type: Sink}",
        "  - [source, m, buf, press, sink]",
    );
    case("m5_capacity2", 11, "4h", &yaml);
}

#[test]
fn branch_merge() {
    let yaml = document(
        "2h",
        "  - {id: s1, type: Source, interarrival: {dist: exponential, mean: 15s}, variants: {red: 50%, blue: 50%}}\n  \
         - {id: s2, type: Source, interarrival: {dist: normal, mean: 40s, sd: 5s}}\n  \
         - {id: a, type: Machine, cycle_time: {dist: exponential, mean: 25s}}\n  \
         - {id: b, type: Machine, cycle_time: {dist: exponential, mean: 35s}, mtbf: {dist: exponential, mean: 20min}, mttr: 1min}\n  \
         - {id: buf, type: Buffer, capacity: 2 parts}\n  \
         - {id: c, type: Machine, cycle_time: {dist: exponential, mean: 15s}}\n  \
         - {id: sink1, type: Sink}\n  - {id: sink2, type: Sink}",
        "  - {from: s1, to: [a, b]}\n  - {from: s2, to: b}\n  - {from: [a, b], to: buf}\n  \
         - {from: buf, to: c}\n  - {from: c, to: [sink1, sink2]}",
    );
    case("m5_branch_merge", 3, "2h", &yaml);
}

/// Constant times tie often: room freed through a chain at one instant, room
/// opening at two targets at one instant, and a merge served at that instant.
/// Event order decides (ADR-0022 §3, §8), and this pins it.
#[test]
fn same_instant_chain() {
    let yaml = document(
        "4min",
        "  - {id: source, type: Source, interarrival: 4s}\n  \
         - {id: a, type: Machine, cycle_time: 13s}\n  \
         - {id: b, type: Machine, cycle_time: 22s}\n  \
         - {id: buf, type: Buffer, capacity: 1 parts}\n  \
         - {id: c, type: Machine, cycle_time: 26s}\n  \
         - {id: d, type: Machine, cycle_time: 26s}\n  - {id: sink, type: Sink}",
        "  - {from: source, to: [a, b]}\n  - {from: [a, b], to: buf}\n  - [buf, c, d, sink]",
    );
    case("m5_same_instant_chain", 1, "4min", &yaml);
}

/// Every word at once, with constant times that tie often: conditions, a split, a
/// pool, a rule on a Buffer's taker, due dates and priorities.
#[test]
fn m6_branch_merge() {
    let yaml = format!(
        "{}control:\n  dispatch: {{a: earliest_due_date, b: priority_class, c: minimum_setup}}\n",
        document(
            "1h",
            "  - {id: s1, type: Source, interarrival: {dist: exponential, mean: 20s}, variants: {red: 50%, blue: 50%}, due_in: {dist: uniform, min: 1h, max: 2h}, priority_mix: [{priority: 2, share: 25%}, {priority: 0, share: 75%}]}\n  \
             - {id: s2, type: Source, interarrival: 30s, variants: {green: 100%}, priority: 1}\n  \
             - {id: buf, type: Buffer, capacity: 6 parts, discipline: lifo}\n  \
             - {id: a, type: Machine, cycle_time: {dist: exponential, mean: 25s}, cycle_time_by_variant: {red: 20s}}\n  \
             - {id: b, type: Machine, cycle_time: 30s, mtbf: {dist: exponential, mean: 15min}, mttr: 1min}\n  \
             - {id: c, type: Machine, cycle_time: {dist: uniform, min: 10s, max: 20s}, setup: {per_variant: 30s, matrix: [{from: red, to: blue, time: 0s}]}}\n  \
             - {id: sink1, type: Sink}\n  - {id: sink2, type: Sink}",
            "  - {from: [s1, s2], to: buf}\n  \
             - {from: buf, to: a, when: \"variant == 'red'\"}\n  \
             - {from: buf, split: {a: 40%, b: 60%}}\n  \
             - {from: [a, b], to: c}\n  - {from: c, to: [sink1, sink2], choose: preferred}",
        )
    );
    case("m6_branch_merge", 61, "1h", &yaml);
}

/// A pool of each rule, with failures and a merge, so offers move and `Accept`s cross.
#[test]
fn m6_pool() {
    let yaml = document(
        "1h",
        "  - {id: source, type: Source, interarrival: 4s}\n  \
         - {id: other, type: Source, interarrival: {dist: exponential, mean: 9s}}\n  \
         - {id: a, type: Machine, cycle_time: 13s}\n  \
         - {id: b, type: Machine, cycle_time: 22s, mtbf: {dist: exponential, mean: 10min}, mttr: 30s}\n  \
         - {id: c, type: Machine, cycle_time: 7s, capacity: 2 parts}\n  \
         - {id: buf, type: Buffer, capacity: 3 parts}\n  \
         - {id: d, type: Machine, cycle_time: 5s}\n  \
         - {id: e, type: Machine, cycle_time: 6s}\n  - {id: sink, type: Sink}",
        "  - {from: source, to: [a, b], choose: preferred}\n  \
         - {from: other, to: [c, b], choose: shortest_queue}\n  \
         - {from: [a, b, c], to: buf}\n  \
         - {from: buf, to: [d, e], choose: lowest_utilization}\n  - {from: [d, e], to: sink}",
    );
    case("m6_pool", 62, "1h", &yaml);
}

/// A rework loop with a return target that fails, and a rule on it.
#[test]
fn m6_rework() {
    let yaml = format!(
        "{}control:\n  dispatch: {{weld: fifo}}\n",
        document(
            "1h",
            "  - {id: source, type: Source}\n  \
             - {id: other, type: Source, interarrival: 12s}\n  \
             - {id: weld, type: Machine, cycle_time: {dist: exponential, mean: 6s}, mtbf: {dist: exponential, mean: 10min}, mttr: 40s}\n  \
             - {id: buf, type: Buffer, capacity: 2 parts}\n  \
             - {id: qc, type: Machine, cycle_time: 3s, capacity: 2 parts}\n  - {id: sink, type: Sink}",
            "  - {from: [source, other], to: weld}\n  - [weld, buf, qc]\n  \
             - {from: qc, split: {weld: 30%, sink: 70%}}",
        )
    );
    case("m6_rework", 63, "1h", &yaml);
}

/// A planned order of variants (ADR-0034): an even order with a run in it, a
/// priority drawn per part, a route on the variant and changeovers behind it.
#[test]
fn m15c_sequence() {
    let yaml = document(
        "2h",
        "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 90s}, \
         sequence: [large, small, small, large, {variant: small, count: 2 parts}, large, small, small, small, medium], \
         priority_mix: [{priority: 1, share: 20%}, {priority: 0, share: 80%}]}\n  \
         - {id: buf, type: Buffer, capacity: 8 parts}\n  \
         - {id: weld, type: Machine, cycle_time: {dist: uniform, min: 30s, max: 50s}, setup: {per_variant: 1min, matrix: [{from: small, to: medium, time: 0s}]}}\n  \
         - {id: paint, type: Machine, cycle_time: 40s}\n  - {id: sink, type: Sink}",
        "  - [source, buf, weld]\n  - {from: weld, to: paint, when: \"variant == 'large'\"}\n  \
         - {from: weld, to: sink}\n  - [paint, sink]",
    );
    case("m15c_sequence", 34, "2h", &yaml);
}

/// Page 12's line C: line A of page 7, variable, with five places on each side of
/// welding and a 40-second inspection after it, 2 % scrap and 5 % rework back to welding
/// (ADR-0035 Tests).
#[test]
fn m17_rework() {
    let yaml = document(
        "1h",
        "  - {id: source, type: Source}\n  \
         - {id: cut, type: Machine, cycle_time: {dist: lognormal, mean: 42s, sigma: 0.5}}\n  \
         - {id: buf1, type: Buffer, capacity: 5 parts}\n  \
         - {id: weld, type: Machine, cycle_time: {dist: lognormal, mean: 45s, sigma: 0.5}}\n  \
         - {id: buf2, type: Buffer, capacity: 5 parts}\n  \
         - {id: qc, type: Inspection, inspection_time: {dist: lognormal, mean: 40s, sigma: 0.3}, scrap_rate: 2%, rework_rate: 5%, rework_to: weld}\n  \
         - {id: sink, type: Sink}",
        "  - [source, cut, buf1, weld, buf2, qc, sink]",
    );
    case("m17_rework", 42, "1h", &yaml);
    let r = run_model(&load(&yaml), 42);
    assert!(check_inspections(&r) > 50);
    assert!(r.outcomes("qc")[1] > 0 && r.outcomes("qc")[2] > 0);
}

/// The owner's leak test (ADR-0035 §3): about 1 in 8 goes back to sealing and is tested
/// again, and a resealed part always passes; a condition at the leak test sends the
/// resealed parts on their own way.
#[test]
fn m17_retest() {
    let yaml = document(
        "2h",
        "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 70s}}\n  \
         - {id: seal, type: Machine, cycle_time: {dist: uniform, min: 40s, max: 50s}, mtbf: {dist: exponential, mean: 40min}, mttr: 3min}\n  \
         - {id: leak, type: Inspection, inspection_time: 52s, rework_rate: 12.5%, rework_to: seal, retest: {scrap_rate: 0%, rework_rate: 0%}}\n  \
         - {id: resealed, type: Sink}\n  - {id: sink, type: Sink}",
        "  - [source, seal, leak]\n  \
         - {from: leak, to: resealed, when: \"reworks > 0\"}\n  - [leak, sink]",
    );
    case("m17_retest", 35, "2h", &yaml);
    let r = run_model(&load(&yaml), 35);
    check_inspections(&r);
    let [passed, reworked, scrapped] = r.outcomes("leak");
    assert!(
        reworked > 3 && passed > 50 && scrapped == 0,
        "{passed} {reworked}"
    );
}

/// Two tests that share a bench beside the line, one with a time and rates per variant
/// (ADR-0053): repaired units come back to the first test by a Buffer, and a second
/// Source feeds the middle of the loop.
#[test]
fn m22_repair_bench() {
    let yaml = document(
        "2h",
        "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 100s}, variants: {basic: 70%, premium: 30%}}\n  \
         - {id: other, type: Source, interarrival: 5min, variants: {basic: 100%}}\n  \
         - {id: shelf, type: Buffer, capacity: 2 parts}\n  \
         - {id: test, type: Inspection, inspection_time: {dist: lognormal, mean: 40s, sigma: 0.3}, inspection_time_by_variant: {premium: 65s}, \
         scrap_rate: 1%, rework_rate: 6%, rework_rate_by_variant: {premium: 25%}, rework_to: repair}\n  \
         - {id: pack, type: Machine, cycle_time: {dist: uniform, min: 30s, max: 50s}}\n  \
         - {id: final, type: Inspection, inspection_time: 20s, rework_rate: 5%, rework_to: repair, max_reworks: 2}\n  \
         - {id: repair, type: Machine, cycle_time: {dist: exponential, mean: 4min}, mtbf: {dist: exponential, mean: 30min}, mttr: 3min}\n  \
         - {id: sink, type: Sink}",
        "  - [source, shelf, test, pack, final, sink]\n  - [other, pack]\n  - [repair, shelf]",
    );
    case("m22_repair_bench", 53, "2h", &yaml);
    let r = run_model(&load(&yaml), 53);
    assert!(check_inspections(&r) > 100);
    assert!(r.outcomes("test")[1] > 3 && r.outcomes("final")[1] > 0);
}

/// Two Assemblies in a row with everything an Assembly can do (ADR-0054): a supply on
/// demand, one of single parts and one in batches, a quantity per variant, changeovers,
/// failures, room for two, one product as a part of the other, scrap and rework.
#[test]
fn m23_assembly() {
    let yaml = with_lists(
        &document(
            "2h",
            "  - {id: frames, type: Source, material: frame, interarrival: {dist: exponential, mean: 100s}, variants: {light: 70%, heavy: 30%}}\n  \
             - {id: bolts, type: Source, material: bolt, interarrival: 5min, batch: 30 parts}\n  \
             - {id: doors, type: Source, material: door}\n  \
             - {id: asm, type: Assembly, produces: body, cycle_time: {dist: lognormal, mean: 2min, sigma: 0.2}, capacity: 2 parts, setup: {per_variant: 30s}}\n  \
             - {id: buf, type: Buffer, capacity: 3 parts}\n  \
             - {id: marry, type: Assembly, produces: vehicle, cycle_time: 70s, mtbf: {dist: exponential, mean: 30min}, mttr: 3min}\n  \
             - {id: qc, type: Inspection, inspection_time: 20s, scrap_rate: 3%, rework_rate: 15%, rework_to: marry}\n  \
             - {id: sink, type: Sink}",
            "  - [frames, asm, buf, marry, qc, sink]\n  - [bolts, asm]\n  - [doors, marry]",
        ),
        "materials:\n  \
         - {id: frame, unit: parts}\n  \
         - {id: bolt, unit: parts}\n  \
         - {id: door, unit: parts}\n\
         products:\n  \
         - {id: body, bom: [{material: frame, qty: 1 parts}, {material: bolt, qty: 6 parts, qty_by_variant: {heavy: 9 parts}}]}\n  \
         - {id: vehicle, bom: [{material: body, qty: 1 parts}, {material: door, qty: 2 parts}]}",
    );
    case("m23_assembly", 54, "2h", &yaml);
    let model = load(&yaml);
    let r = run_model(&model, 54);
    let made = check_materials(&r, &model);
    assert!(made["body"] > 40 && made["vehicle"] > 40, "{made:?}");
    assert!(check_inspections(&r) > 40);
}

/// Splits with everything a Split can do (ADR-0055): a load made by an Assembly, fired
/// and taken apart by its parts list; panels cut into two materials with a sampled yield
/// and a count per variant; changeovers, failures, room for two, pieces that wait and
/// hold their place, and bricks that go back for a second firing.
#[test]
fn m23_split() {
    let yaml = with_lists(
        &document(
            "3h",
            "  - {id: green, type: Source, material: brick, interarrival: {dist: exponential, mean: 40s}, variants: {red: 60%, blue: 40%}}\n  \
             - {id: press, type: Machine, cycle_time: 10s}\n  \
             - {id: set, type: Assembly, produces: load, cycle_time: 1min}\n  \
             - {id: kiln, type: Machine, cycle_time: 20min, capacity: 3 parts}\n  \
             - {id: unload, type: Split, takes: load, cycle_time: {dist: lognormal, mean: 2min, sigma: 0.2}, mtbf: {dist: exponential, mean: 40min}, mttr: 3min}\n  \
             - {id: check, type: Inspection, inspection_time: 5s, scrap_rate: 3%, rework_rate: 15%, rework_to: press}\n  \
             - {id: panels, type: Source, material: panel, interarrival: {dist: exponential, mean: 90s}, variants: {red: 50%, blue: 50%}}\n  \
             - {id: cut, type: Split, takes: panel, gives: [{material: board, qty_mix: [{qty: 4 parts, share: 80%}, {qty: 3 parts, share: 15%}, {qty: 0 parts, share: 5%}]}, {material: rest, qty: 1 parts, qty_by_variant: {blue: 0 parts}}], cycle_time: {dist: lognormal, mean: 1min, sigma: 0.3}, capacity: 2 parts, setup: {per_variant: 20s}}\n  \
             - {id: sand, type: Machine, cycle_time: 20s}\n  \
             - {id: sink, type: Sink}\n  \
             - {id: bin, type: Sink}",
            "  - [green, press, set, kiln, unload, check, sink]\n  \
             - [panels, cut]\n  \
             - {from: cut, when: \"material == 'rest'\", to: bin}\n  \
             - {from: cut, to: sand}\n  \
             - [sand, sink]",
        ),
        "materials:\n  \
         - {id: brick, unit: parts}\n  \
         - {id: panel, unit: parts}\n  \
         - {id: board, unit: parts}\n  \
         - {id: rest, unit: parts}\n\
         products:\n  \
         - {id: load, bom: [{material: brick, qty: 12 parts}]}",
    );
    case("m23_split", 55, "3h", &yaml);
    let model = load(&yaml);
    let r = run_model(&model, 55);
    let made = check_materials(&r, &model);
    assert!(made["load"] > 10 && made["brick"] > 100, "{made:?}");
    assert!(made["board"] > 200 && made["rest"] > 20, "{made:?}");
    assert!(check_inspections(&r) > 100);
}

/// A paced line with late work, breakdowns and an Assembly, before a station
/// that is sometimes full (ADR-0057).
#[test]
fn m25_paced_line() {
    let yaml = with_lists(
        &document(
            "1h",
            "  - {id: bodies, type: Source, material: body, interarrival: {dist: exponential, mean: 50s}}\n  \
             - {id: stock, type: Source, material: wheel, interarrival: 14s}\n  \
             - {id: trim, type: Machine, cycle_time: {dist: triangular, min: 40s, mode: 50s, max: 70s}}\n  \
             - {id: wheels, type: Assembly, produces: car, cycle_time: 45s}\n  \
             - {id: glass, type: Machine, cycle_time: 50s, mtbf: {dist: exponential, mean: 15min}, mttr: 90s}\n  \
             - {id: line, type: Line, stations: [trim, wheels, glass], takt: 60s}\n  \
             - {id: test, type: Machine, cycle_time: {dist: exponential, mean: 45s}}\n  \
             - {id: end, type: Sink}",
            "  - [bodies, trim, wheels, glass, test, end]\n  - [stock, wheels]",
        ),
        "materials:\n  - {id: body, unit: parts}\n  - {id: wheel, unit: parts}\nproducts:\n  \
         - {id: car, bom: [{material: body, qty: 1 parts}, {material: wheel, qty: 4 parts}]}",
    );
    case("m25_paced_line", 57, "1h", &yaml);
}

/// A line without a takt that changes over together: a Buffer, an Inspection that sends
/// back, a station with several places, breakdowns, and a matrix of times that are drawn
/// (ADR-0058).
#[test]
fn m25_joint_changeover() {
    let yaml = document(
        "2h",
        "  - {id: panels, type: Source, interarrival: {dist: exponential, mean: 50s}, sequence: [{variant: control, count: 3 parts}, {variant: sensor, count: 2 parts}]}\n  \
         - {id: printer, type: Machine, cycle_time: 24s}\n  \
         - {id: gap, type: Buffer, capacity: 3 parts}\n  \
         - {id: placer, type: Machine, cycle_time: {dist: triangular, min: 28s, mode: 32s, max: 45s}, mtbf: {dist: exponential, mean: 20min}, mttr: 2min}\n  \
         - {id: check, type: Inspection, inspection_time: 5s, scrap_rate: 5%, rework_rate: 10%, rework_to: printer}\n  \
         - {id: oven, type: Machine, cycle_time: 5min, capacity: 12 parts}\n  \
         - {id: smt, type: Line, stations: [printer, gap, placer, check, oven], setup: {matrix: [{from: control, to: sensor, time: 4min}, {from: sensor, to: control, time: {dist: triangular, min: 5min, mode: 6min, max: 9min}}]}}\n  \
         - {id: end, type: Sink}",
        "  - [panels, printer, gap, placer, check, oven, end]",
    );
    case("m25_joint_changeover", 58, "2h", &yaml);
}

/// Four kinds of stop on one station, one of each count and one planned, with drawn times,
/// and an Inspection with one of its own (ADR-0067).
#[test]
fn m35_stops() {
    let yaml = document(
        "3h",
        "  - {id: source, type: Source, interarrival: {dist: exponential, mean: 70s}}\n  \
         - {id: cut, type: Machine, cycle_time: 1min, stops: [{stop: jam, every: {running_time: {dist: exponential, mean: 15min}}, duration: {dist: lognormal, mean: 2min, sigma: 0.8}}, {stop: tool-change, every: {cycles: 40}, duration: 6min, planned: true}, {stop: power, every: {calendar_time: {dist: exponential, mean: 1h}}, duration: 4min}]}\n  \
         - {id: check, type: Inspection, inspection_time: 20s, scrap_rate: 5%, stops: [{stop: camera, every: {cycles: 25}, duration: {dist: uniform, min: 30s, max: 90s}}]}\n  \
         - {id: sink, type: Sink}",
        "  - [source, cut, check, sink]",
    );
    snapshot("m35_stops", 35, "3h", &yaml);
}

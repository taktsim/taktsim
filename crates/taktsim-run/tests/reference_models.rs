//! Reference models (ADR-0024 §11): every file in `benchmarks/models/` runs through
//! `taktsim_run::run`, gives the same stream as the golden harness, matches its
//! committed snapshot, replays from the store and answers for its claim of drawing
//! nothing. This test has no list of its own: a new file with no committed snapshot
//! fails, so a model joins with a snapshot and no code.
//!
//! The snapshots also feed `TAKTSIM_TRACE_HASHES`, and so `ci/trace-hashes.sh` (A4).

mod support;

use std::collections::BTreeSet;
use std::fs::File;
use std::io::BufReader;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use support::TempDir;
use taktsim_components::{Flow, FlowMessage, MachineState, Registry, standard};
use taktsim_core::{ComponentId, EngineConfig};
use taktsim_model::{Format, Loader, Model};
use taktsim_run::{ModelSource, RunRequest, Store, TraceQuery, query_trace, replay_stored, run};
use taktsim_trace::golden::{self, Case, Golden};
use taktsim_trace::{ModelHash, Record, SystemHash, TraceReader};
use taktsim_units::SimTime;

fn repo(parts: &[&str]) -> PathBuf {
    parts.iter().fold(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
        |p, q| p.join(q),
    )
}

/// The YAML files of the directory, sorted.
#[allow(clippy::unwrap_used)] // Test helper.
fn models() -> Vec<(String, PathBuf)> {
    let mut models: Vec<(String, PathBuf)> = std::fs::read_dir(repo(&["benchmarks", "models"]))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "yaml"))
        .map(|p| (p.file_stem().unwrap().to_str().unwrap().to_owned(), p))
        .collect();
    models.sort();
    models
}

#[allow(clippy::unwrap_used)] // Test helper.
fn load(registry: &Registry<Flow>, path: &Path) -> Model {
    Loader::new(registry.catalog()).load_file(path).unwrap()
}

/// The golden case of `model`, under this name.
fn case<'a>(name: &'a str, model: &Model) -> Case<'a> {
    Case {
        name,
        model_hash: ModelHash::from_bytes(*model.hash().as_bytes()),
        system_hash: SystemHash::from_bytes(*model.system_hash().as_bytes()),
        until: SimTime::from_nanos(model.document().experiment().horizon().as_nanos()),
    }
}

#[test]
fn the_directory_holds_the_reference_models() {
    let stems: Vec<String> = models().into_iter().map(|(stem, _)| stem).collect();
    assert!(stems.contains(&"chain".to_owned()), "{stems:?}");
    assert!(stems.contains(&"chain_failures".to_owned()), "{stems:?}");
    for stem in &stems {
        assert!(
            stem.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
            "{stem}: a stem is a golden case name"
        );
    }
}

#[test]
fn every_reference_model_reproduces_its_golden_trace() {
    let registry = standard().unwrap();
    for (stem, path) in models() {
        let dir = TempDir::new();
        let store = dir.store();
        let response = run(
            &registry,
            ModelSource::Path(&path),
            &RunRequest::new(),
            &store,
        )
        .unwrap();
        let result = &response.result;
        assert!(result.complete, "{stem}");
        assert_eq!(result.stop_reason, "horizon", "{stem}");

        let model = load(&registry, &path);
        let seed = result.runs[0].seed;
        let name = format!("reference_{stem}");
        let case = case(&name, &model);
        let build = |seed| {
            let engine = registry
                .build(model.document(), EngineConfig::new(seed))
                .unwrap();
            Ok(engine)
        };
        let golden: Golden = match seed {
            Some(seed) => golden::record(&case, || build(seed)).unwrap(),
            None => golden::record_without_seed(&case, || build(0)).unwrap(),
        };
        let trace = result.runs[0].trace.as_ref().unwrap();
        assert_eq!(golden.summary().hash, trace.stream_hash, "{stem}");
        assert_eq!(golden.summary().records, result.runs[0].records, "{stem}");
        assert_eq!(golden.summary().events, result.runs[0].events, "{stem}");
        insta::assert_snapshot!(name.clone(), golden.snapshot());

        // The stored file is the golden run, byte for byte.
        let id = result.runs[0].run_id.as_ref().unwrap();
        let stored = store.root().join(&trace.path);
        let bytes = std::fs::read(&stored).unwrap();
        assert_eq!(
            taktsim_trace::TraceHash::sha256(&bytes),
            golden.file_hash(),
            "{stem}"
        );

        let replayed = replay_stored(&registry, &store, id).unwrap();
        assert_eq!(replayed.stream_hash, trace.stream_hash, "{stem}");

        // A page of its trace (ADR-0033 §9): its first deliveries, with their ages.
        let query = TraceQuery {
            filter: Some("kind == 'item_disposed' and age >= 0s"),
            limit: NonZeroU32::new(5).unwrap(),
            cursor: None,
        };
        let page = query_trace(&registry, &store, id, &query).unwrap();
        insta::assert_snapshot!(format!("page_{stem}"), page.to_text());
    }
}

/// The SHA-256 of each reference model's metrics, as reported under
/// `taktsim-components/2`, before ADR-0035 added the Inspection. A model without one
/// keeps every metric, value, row and accuracy (ADR-0035 §6, §8).
const KEPT_METRICS: [(&str, &str); 15] = [
    (
        "chain",
        "d41cef48c3d4b296c65194b6f4916530e16d3497e6ab54334a80242779df5eb3",
    ),
    (
        "chain_failures",
        "b71a038e073ec529b008a8fe1db3f92ff38bf5b0bdd12f9dfdb982ce29c0a1cd",
    ),
    (
        "fill_steady_state",
        "6ecd4f9381a614eb34f93e9f99853755e879225134c2034c90a818dbdf59da0e",
    ),
    (
        "line_20",
        "3372a38ad775efbd2538d9874cade58cf5a2521b41efdcc3fb721b5093c58beb",
    ),
    (
        "mm1",
        "67dcd043adcc7500170d237fac61e9f01bc8fa4c830eef1caa6a725e2fd37bb2",
    ),
    (
        "mm1_rho50",
        "f20ec6f8c6cf88ecd0161e8baeace7f5209d91256ec82c4aa270a48c9b42a51e",
    ),
    (
        "mm1_rho80",
        "95b58cc2c3cb21a10af85a8df55565724de446e7992d20554441677fc1dafa38",
    ),
    (
        "mm1_rho90",
        "194d7e0da12f2c8a9f2d98568ca9141de23b02fdf34053727569fdaa59b3f9a9",
    ),
    (
        "mm3_pool_rho80",
        "5ba747f5641a12b5cafb561b2bfb01e07a4fdc82fcfda2899b32ebcb5e0ab460",
    ),
    (
        "mm3_rho50",
        "510a209ab3e4b519ee63f558cac6604965a8e5d6d39b5bbf3a276e8881615080",
    ),
    (
        "mm3_rho80",
        "0715b3054d8d41ab15650382e552c82bf9f68c2a31e3b315f6dcd588e5c7ce82",
    ),
    (
        "mm3_rho90",
        "af4c34636a97b6e0def69338fd6b549fe7d9ae09e8f2a2cc9e2cf9a2d9bda3d2",
    ),
    (
        "tandem_rho50",
        "9b7929b2744f2c8c1a7e77f882003fb2afadf2d4ac702fa6e198d332ea35c391",
    ),
    (
        "tandem_rho80",
        "753ca1338c0d3ac832b7e28f69516ddf3248695cbababa5fd203cbea7aab9a88",
    ),
    (
        "tandem_rho90",
        "d79d728e4cced1496eefdd3663156585462cf4f57d47eaca59891e18c2ff96dd",
    ),
];

#[test]
fn models_without_inspection_keep_their_metrics() {
    let registry = standard().unwrap();
    let mut checked = 0;
    for (stem, path) in models() {
        let dir = TempDir::new();
        let store = dir.store();
        let response = run(
            &registry,
            ModelSource::Path(&path),
            &RunRequest::new(),
            &store,
        )
        .unwrap();
        // The metrics of ADR-0039 are new in every result with a Machine; every other
        // metric keeps its value.
        let new_in_m18 = |name: &str| {
            ["oee(", "setup_share(", "setups("]
                .iter()
                .any(|word| name.starts_with(word))
        };
        let metrics = taktsim_model::Json::Array(
            response
                .result
                .metrics
                .iter()
                .filter(|metric| !new_in_m18(&metric.name))
                .map(taktsim_model::Encode::encode)
                .collect(),
        );
        let hash = taktsim_trace::TraceHash::sha256(metrics.to_pretty().as_bytes()).to_string();
        if let Some((_, pinned)) = KEPT_METRICS.iter().find(|(name, _)| *name == stem) {
            assert_eq!(hash, *pinned, "{stem}: a metric changed");
            checked += 1;
        }
    }
    assert_eq!(checked, KEPT_METRICS.len());
    assert_eq!(checked, 15);
}

/// Where a model claims to draw nothing, two seeds give one trace. Over the
/// reference models and the fixture, whose `seed:` must make no difference.
#[test]
fn no_draw_claim_is_true() {
    let registry = standard().unwrap();
    let fixture = fixture();
    let mut claims = 0;
    for path in models().into_iter().map(|(_, p)| p).chain([fixture]) {
        let model = load(&registry, &path);
        if registry.draws_random(model.document()) {
            continue;
        }
        claims += 1;
        let hash = |seed| {
            let options = taktsim_components::RunOptions::new().seed(seed);
            let (_, report) = registry
                .prepare(&model, options)
                .unwrap()
                .run_traced(Vec::new())
                .unwrap();
            report.trace.unwrap().hash
        };
        assert_eq!(hash(1), hash(987_654_321), "{}", path.display());
    }
    assert!(claims > 0, "the fixture claims it");
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("no_draw_chain.yaml")
}

/// A run with no seed through the library and the golden harness: the header says
/// none, the seed in the file is unused, and the check run passes.
#[test]
fn the_fixture_runs_with_no_seed() {
    let registry = standard().unwrap();
    let dir = TempDir::new();
    let store = dir.store();
    let path = fixture();
    let response = run(
        &registry,
        ModelSource::Path(&path),
        &RunRequest::new(),
        &store,
    )
    .unwrap();
    let result = &response.result;
    assert_eq!(result.provenance.seeds.len(), 0);
    assert_eq!(result.runs[0].seed, None);
    let warning = &response.warnings[0];
    assert_eq!(warning.type_name, "run.seed_unused");
    assert_eq!(warning.path.as_deref(), Some("model.seed"));

    let model = load(&registry, &path);
    let case = case("no_draw_chain", &model);
    let golden = golden::record_without_seed(&case, || {
        Ok(registry
            .build(model.document(), EngineConfig::new(0))
            .unwrap())
    })
    .unwrap();
    assert_eq!(
        golden.summary().hash,
        result.runs[0].trace.as_ref().unwrap().stream_hash
    );
    insta::assert_snapshot!("no_draw_chain", golden.snapshot());
    assert_eq!(golden.header().seed, None);

    let id = result.runs[0].run_id.as_ref().unwrap();
    assert!(replay_stored(&registry, &store, id).unwrap().events > 0);
}

/// `chain_failures` shows what it is for: within its horizon a machine fails, the
/// buffer reaches its capacity, and the machine before it is blocked.
#[test]
fn the_failures_model_fills_its_buffer_and_fails() {
    let registry = standard().unwrap();
    let dir = TempDir::new();
    let store = Store::open(&dir.path().join("store")).unwrap();
    let path = repo(&["benchmarks", "models", "chain_failures.yaml"]);
    let response = run(
        &registry,
        ModelSource::Path(&path),
        &RunRequest::new(),
        &store,
    )
    .unwrap();
    let trace = response.result.runs[0].trace.as_ref().unwrap();
    let file = File::open(store.root().join(&trace.path)).unwrap();
    let mut reader = TraceReader::<_, FlowMessage>::new(BufReader::new(file)).unwrap();
    let names = reader.header().components.clone();
    let id = |name: &str| ComponentId::from_index(names.iter().position(|n| n == name).unwrap());
    let (cut, buffer, weld) = (id("cut"), id("buf1"), id("weld"));

    let mut level: i64 = 0;
    let mut highest = 0;
    let mut states: BTreeSet<(usize, String)> = BTreeSet::new();
    while let Some(record) = reader.next_record().unwrap() {
        match record {
            Record::Event {
                target, from, item, ..
            } if item.is_some() => {
                if target == buffer {
                    level += 1;
                }
                if from == buffer {
                    level -= 1;
                }
                highest = highest.max(level);
            }
            Record::Note { by, message, .. } => {
                if let FlowMessage::MachineState(note) = message {
                    states.insert((by.index(), format!("{:?}", note.state)));
                }
            }
            Record::Event { .. }
            | Record::ItemCreated { .. }
            | Record::ItemDisposed { .. }
            | Record::Decision { .. } => {}
        }
    }
    assert_eq!(highest, 3, "the buffer reaches its capacity");
    let down = format!("{:?}", MachineState::Down);
    let blocked = format!("{:?}", MachineState::Blocked);
    assert!(states.contains(&(weld.index(), down.clone())), "{states:?}");
    assert!(states.contains(&(cut.index(), down)), "{states:?}");
    assert!(states.contains(&(cut.index(), blocked)), "{states:?}");
}

/// A model written only for a test does not reach the directory: it is what CI
/// compares across targets.
#[test]
fn a_reference_model_is_valid_with_its_own_seed_and_horizon() {
    let registry = standard().unwrap();
    for (stem, path) in models() {
        let model = load(&registry, &path);
        assert!(model.document().model().seed().is_some(), "{stem}");
        let text = std::fs::read_to_string(&path).unwrap();
        let again = Loader::new(registry.catalog())
            .load_str(&text, Format::Yaml)
            .unwrap();
        assert_eq!(again.hash(), model.hash(), "{stem}");
    }
}

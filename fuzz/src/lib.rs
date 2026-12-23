//! What the fuzz targets check (spec §7 Layer 2): random model files never
//! crash the loader or the engine; they are rejected at load, or their run
//! ends or aborts with a report. Nor do random bytes crash the trace reader.
//! A panic here is a finding, and so is an input that exceeds libFuzzer's
//! limits on time or memory.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::sync::LazyLock;

use taktsim_components::{Flow, FlowMessage, Registry, RunFailure, RunOptions};
use taktsim_core::{NoTrace, RunError, TraceSink};
use taktsim_model::{Format, LoadErrors, Loader, Model, expr};
use taktsim_trace::{Header, ModelHash, Record, SystemHash, TraceReader, TraceWriter};

/// The events a run may process: enough for every component of a small line to
/// act many times, few enough for hundreds of runs a second.
const MAX_EVENTS: u64 = 5_000;

static REGISTRY: LazyLock<Registry<Flow>> =
    LazyLock::new(|| taktsim_components::standard().expect("the standard catalog is valid"));

fn load(text: &str, format: Format) -> Result<Model, LoadErrors> {
    Loader::new(REGISTRY.catalog()).load_str(text, format)
}

/// Any bytes as a model file, read as YAML and as JSON: it loads, or every
/// error can be written out in full: its place, what was found, what is allowed
/// and the example or fix, which the loader has tried. A model that loads has a
/// canonical form that loads to the same hash (ADR-0002).
///
/// Bytes that are not UTF-8 are refused before the parser, by
/// `Loader::load_file`; they are skipped here.
///
/// # Panics
///
/// On a finding.
pub fn loader(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    for format in [Format::Yaml, Format::Json] {
        match load(text, format) {
            Ok(model) => {
                let again = load(model.canonical_json(), Format::Json)
                    .expect("the canonical form of a model that loads also loads");
                assert_eq!(again.hash(), model.hash(), "the canonical form's hash");
            }
            Err(errors) => {
                for error in errors.iter() {
                    let kind = error.kind();
                    let _ = (
                        error.to_string(),
                        error.path().pointer(),
                        kind.found(),
                        kind.allowed(),
                        kind.example(),
                        error.example(),
                        error.fix(),
                    );
                }
            }
        }
    }
}

/// Any text as an expression (ADR-0009, ADR-0015 §7): it parses, and what it
/// prints parses back to the same text, or the error can be written out.
///
/// # Panics
///
/// On a finding.
pub fn expression(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    match expr::parse(text) {
        Ok(parsed) => {
            let printed = parsed.to_string();
            let again = expr::parse(&printed).expect("a printed expression parses");
            assert_eq!(again.to_string(), printed, "printing parses back");
        }
        Err(error) => {
            let _ = error.to_string();
        }
    }
}

/// Any model that loads, run with every runtime check on and a limit on
/// events: it is built, and its run ends, stops at a documented limit
/// (ADR-0022 §6, ADR-0028) or aborts with an invariant report.
///
/// # Panics
///
/// On a finding, such as a model that loads but cannot be built.
pub fn engine(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(model) = load(text, Format::Yaml) else {
        return;
    };
    let failure = REGISTRY
        .prepare(&model, RunOptions::new().seed(1).max_events(MAX_EVENTS))
        .expect("a model that loads can be built")
        .run(&mut NoTrace);
    match failure {
        Ok(_) | Err(RunFailure::ClockStopped { .. } | RunFailure::TooManyItems { .. }) => {}
        Err(RunFailure::Run(error))
            if matches!(
                *error,
                RunError::Invariant { .. } | RunError::Conservation { .. }
            ) => {}
        Err(other) => panic!("a run that neither ended nor gave an invariant report: {other}"),
    }
}

/// Any bytes read as a trace (ADR-0060). The first byte says where they go: as
/// the whole file, after a correct header, or into a chunk whose checksum is
/// right, as what LZ4 unpacks or as the differences it holds. Without the last
/// two, the checksum would keep nearly every input away from the unpacking.
/// What can be read is written again and reads as the same.
///
/// # Panics
///
/// On a finding.
pub fn trace(data: &[u8]) {
    let Some((place, data)) = data.split_first() else {
        return;
    };
    let after_header = |block: &[u8]| {
        let mut bytes = new_trace().abandon().expect("a header is written");
        bytes.extend_from_slice(block);
        bytes
    };
    let bytes = match place % 4 {
        0 => data.to_vec(),
        1 => after_header(data),
        2 => {
            let Some((length, packed)) = data.split_first_chunk() else {
                return;
            };
            after_header(&chunk(packed, u32::from(u16::from_le_bytes(*length))))
        }
        _ => {
            let length = u32::try_from(data.len()).expect("an input is short");
            after_header(&chunk(&literals(data), length))
        }
    };
    let Ok(reader) = TraceReader::<_, FlowMessage>::new(bytes.as_slice()) else {
        return;
    };
    if reader.header().components.len() > COMPONENTS {
        return;
    }
    let mut records: Vec<Record<FlowMessage>> = Vec::new();
    for record in reader {
        match record {
            Ok(record) => records.push(record),
            Err(error) => {
                let _ = error.to_string();
            }
        }
    }
    let mut writer = new_trace();
    for record in &records {
        writer.record(&record.as_trace());
    }
    let (bytes, _) = writer.finish().expect("what was read can be written");
    let again: Vec<Record<FlowMessage>> = TraceReader::new(bytes.as_slice())
        .expect("what was written has a header")
        .collect::<Result<_, _>>()
        .expect("what was written reads");
    // As text, so that NaN equals NaN.
    assert_eq!(format!("{again:?}"), format!("{records:?}"));
}

/// The components a fuzzed record may name.
const COMPONENTS: usize = 8;

/// A trace with a header and nothing else yet.
fn new_trace() -> TraceWriter<Vec<u8>, FlowMessage> {
    let header = Header::new::<FlowMessage>(
        ModelHash::default(),
        SystemHash::default(),
        Some(1),
        (0..COMPONENTS).map(|i| format!("c{i}")).collect(),
    );
    TraceWriter::new(Vec::new(), &header).expect("the header fits")
}

/// A chunk around `packed` with a correct checksum, of one record at time 0.
fn chunk(packed: &[u8], differences: u32) -> Vec<u8> {
    let length = u32::try_from(packed.len()).expect("an input is short");
    let mut bytes = vec![b'C'];
    for number in [length, differences, 1] {
        bytes.extend_from_slice(&number.to_le_bytes());
    }
    // The first record's index and time.
    bytes.extend_from_slice(&[0; 16]);
    let mut crc = crc32fast::Hasher::new();
    crc.update(&bytes);
    crc.update(packed);
    bytes.extend_from_slice(&crc.finalize().to_le_bytes());
    bytes.extend_from_slice(packed);
    bytes
}

/// `data` as an LZ4 block of literals.
fn literals(data: &[u8]) -> Vec<u8> {
    let mut block = Vec::new();
    let short = u8::try_from(data.len()).ok().filter(|n| *n < 15);
    block.push(short.unwrap_or(15) << 4);
    if short.is_none() {
        let mut left = data.len() - 15;
        while left >= 255 {
            block.push(255);
            left -= 255;
        }
        block.push(left.to_le_bytes()[0]);
    }
    block.extend_from_slice(data);
    block
}

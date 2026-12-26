//! The small text views (ADR-0049 §8): a validation report, a page of a trace, the
//! store's listing and a removal. Each is a few lines from the same typed value as the
//! JSON (ADR-0019 item 2), so every client prints the same.

use std::fmt::Write as _;

use crate::admin::{Removal, StoreListing};
use crate::query::{PageRecord, TracePage};
use crate::{ShapesCheck, ValidationReport};

/// A validation report for a person: `valid`, with the model's and the system's hash
/// shortened, or how many errors there are. The errors and the warnings themselves are
/// lines of their own, on stderr.
///
/// ```
/// use taktsim_run::ValidationReport;
/// use taktsim_run::text::validation;
///
/// let report = ValidationReport { valid: true, errors: vec![], warnings: vec![], model_hash: None, system_hash: None, model: None };
/// assert_eq!(validation(&report), "valid\n");
/// ```
#[must_use]
pub fn validation(report: &ValidationReport) -> String {
    match (report.valid, report.model_hash, report.system_hash) {
        (true, Some(model), Some(system)) => format!(
            "valid · model hash {} · system hash {}\n",
            short(&model.to_string()),
            short(&system.to_string())
        ),
        (true, _, _) => "valid\n".to_owned(),
        (false, _, _) => format!("invalid; errors: {}\n", report.errors.len()),
    }
}

/// What the file of shapes beside a model draws, for a person: which stations and units
/// have a shape and which keep the viewer's own. The errors and the warnings are lines of
/// their own, on stderr.
///
/// ```
/// use taktsim_run::ShapesCheck;
/// use taktsim_run::text::shapes_check;
///
/// let check = ShapesCheck { file: "line.shapes.yaml".into(), valid: true, ..ShapesCheck::default() };
/// assert_eq!(
///     shapes_check(&check),
///     "line.shapes.yaml: valid; a trial format, which any version may change\n\
///      stations with a shape: none\nunits with a shape: none\n"
/// );
/// ```
#[must_use]
pub fn shapes_check(check: &ShapesCheck) -> String {
    if !check.valid {
        return format!("{}: invalid; errors: {}\n", check.file, check.errors.len());
    }
    let stations = check.stations.iter();
    let stations = stations.map(|station| {
        let shape = station.shape.as_ref();
        let named = shape.map(|shape| {
            if *shape == station.id {
                shape.clone()
            } else {
                format!("{} ({shape})", station.id)
            }
        });
        named.ok_or(station.id.as_str())
    });
    let units = check.units.iter();
    let units = units.map(|unit| {
        let named = unit.has_shape.then(|| unit.id.clone());
        named.ok_or(unit.id.as_str())
    });
    let units = if check.units.is_empty() && check.other_units {
        "units with a shape: all\n".to_owned()
    } else {
        with_and_without("units", units)
    };
    format!(
        "{}: valid; a trial format, which any version may change\n{}{units}",
        check.file,
        with_and_without("stations", stations)
    )
}

/// Which of some things have a shape, and which do not if there are any.
fn with_and_without<'a>(
    what: &str,
    things: impl Iterator<Item = Result<String, &'a str>>,
) -> String {
    let (mut with, mut without) = (Vec::new(), Vec::new());
    for thing in things {
        match thing {
            Ok(named) => with.push(named),
            Err(plain) => without.push(plain),
        }
    }
    let with = match with.as_slice() {
        [] => "none".to_owned(),
        some => some.join(", "),
    };
    let without = match without.as_slice() {
        [] => String::new(),
        some => format!("; without: {}", some.join(", ")),
    };
    format!("{what} with a shape: {with}{without}\n")
}

/// A hash with its first eight hex digits and `…`; a prefix such as `exp-` is kept.
/// For a fingerprint the reader compares, never for an id they pass on: those are
/// printed in full.
fn short(id: &str) -> String {
    let start = id.rfind('-').map_or(0, |dash| dash + 1);
    match id.get(..start + 8) {
        Some(head) if head.len() < id.len() => format!("{head}…"),
        Some(_) | None => id.to_owned(),
    }
}

/// One record of a page as a line for a person: index, time, kind, component, then
/// every other field it has.
fn record_line(record: &PageRecord) -> String {
    let mut line = format!(
        "#{} {} {} {}",
        record.index, record.time, record.kind, record.component
    );
    let fields: [(&str, Option<String>); 12] = [
        ("from", record.from.clone()),
        ("seq", record.seq.map(|n| n.to_string())),
        ("item", record.item.map(|n| n.to_string())),
        ("age", record.age.map(|d| d.to_string())),
        ("how", record.how.clone()),
        ("message", record.message.clone()),
        ("state", record.state.clone()),
        ("variant", record.variant.clone()),
        ("order", record.order.clone()),
        ("person", record.person.map(|n| n.to_string())),
        ("station", record.station.clone()),
        ("piece", record.piece.map(|n| n.to_string())),
    ];
    for (name, value) in fields {
        if let Some(value) = value {
            let _ = write!(line, ", {name} {value}");
        }
    }
    line
}

/// A page of a trace for a person: one line per record, then what was scanned and
/// how to get the next page.
///
/// ```
/// use taktsim_run::text::trace_page;
/// use taktsim_run::{Scanned, TracePage};
///
/// let run_id = format!("taktsim-core-{}", "0".repeat(64)).parse()?;
/// let page = TracePage { run_id, filter: None, limit: 100, records: vec![],
///     next_cursor: None, scanned: Scanned { from: 0, to: 3 }, trace_records: 3 };
/// assert!(trace_page(&page).ends_with("0 records matched in records 0 to before 3 of 3\nthe end of the trace\n"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn trace_page(page: &TracePage) -> String {
    let mut text = format!("run {}", page.run_id);
    if let Some(filter) = &page.filter {
        let _ = write!(text, ", records where {filter}");
    }
    text.push('\n');
    for record in &page.records {
        text.push_str(&record_line(record));
        text.push('\n');
    }
    let _ = writeln!(
        text,
        "{} records matched in records {} to before {} of {}",
        page.records.len(),
        page.scanned.from,
        page.scanned.to,
        page.trace_records
    );
    match &page.next_cursor {
        Some(cursor) => {
            let _ = writeln!(text, "next page: --cursor {cursor}");
        }
        None => text.push_str("the end of the trace\n"),
    }
    text
}

/// A size for a person, in whole KiB, MiB or GiB below 10,000 of the unit.
pub(crate) fn size_text(bytes: u64) -> String {
    let mut value = bytes;
    for unit in ["bytes", "KiB", "MiB", "GiB"] {
        if value < 10_000 {
            return format!("{value} {unit}");
        }
        value /= 1024;
    }
    format!("{value} TiB")
}

/// The run store's listing for a person: one line per experiment and per run, in the
/// listing's order, then the counts and what `tmp/` holds.
///
/// ```
/// use taktsim_run::StoreListing;
/// use taktsim_run::text::store_listing;
///
/// assert_eq!(
///     store_listing(&StoreListing { store: "/line/.taktsim".into(), ..StoreListing::default() }),
///     "no run store at /line/.taktsim\n"
/// );
/// ```
#[must_use]
pub fn store_listing(listing: &StoreListing) -> String {
    if !listing.exists {
        return format!("no run store at {}\n", listing.store);
    }
    let mut text = String::new();
    for e in &listing.experiments {
        let pilot = if e.pilot_runs > 0 {
            format!(" + {} pilot runs", e.pilot_runs)
        } else {
            String::new()
        };
        let missing = if e.runs_missing > 0 {
            format!(", {} not in the store", e.runs_missing)
        } else {
            String::new()
        };
        let _ = writeln!(
            text,
            "{} · {} · {} runs{missing}{pilot} · {} traces kept · {} · {} · engine {}",
            e.experiment_id,
            e.model_name,
            e.runs,
            e.traces_kept,
            e.stop_reason,
            size_text(e.bytes),
            e.engine_version
        );
    }
    for r in &listing.runs {
        let seed = r
            .seed
            .map_or_else(|| "no seed".to_owned(), |s| format!("seed {s}"));
        let trace = if r.trace_kept {
            "trace kept"
        } else {
            "no trace"
        };
        let _ = writeln!(
            text,
            "{} · {} · {seed} · {} · {trace} · {} · engine {}",
            r.run_id,
            r.model_name,
            r.stop_reason,
            size_text(r.bytes),
            r.engine_version
        );
    }
    for u in &listing.unreadable {
        let _ = writeln!(text, "unreadable: {}: {}", u.path, u.reason);
    }
    let _ = writeln!(
        text,
        "{} experiments, {} runs outside experiments; tmp/ holds {} entries, {}; the store {}",
        listing.experiments.len(),
        listing.runs.len(),
        listing.tmp.entries,
        size_text(listing.tmp.bytes),
        listing.store
    );
    text
}

/// A removal from the run store for a person: what went, what stayed and why, and
/// the bytes freed, from which store; for a dry run, what would go.
///
/// ```
/// use taktsim_run::Removal;
/// use taktsim_run::text::removal;
///
/// let freed = Removal { bytes: 20_480, store: "/line/.taktsim".into(), ..Removal::default() };
/// assert_eq!(removal(&freed), "20 KiB freed in the store /line/.taktsim\n");
/// let asked = Removal { dry_run: true, ..freed };
/// assert_eq!(removal(&asked), "would free 20 KiB in the store /line/.taktsim; nothing is removed\n");
/// ```
#[must_use]
pub fn removal(removal: &Removal) -> String {
    let mut text = String::new();
    let (removed, kept_word) = if removal.dry_run {
        ("would remove", "would keep")
    } else {
        ("removed", "kept")
    };
    for id in &removal.removed.experiments {
        let _ = writeln!(text, "{removed} experiment {id}");
    }
    for id in &removal.removed.runs {
        let _ = writeln!(text, "{removed} run {id}");
    }
    for kept in &removal.kept {
        let owners = kept
            .experiments
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            text,
            "{kept_word} run {}: it belongs to {owners}",
            kept.run_id
        );
    }
    let size = size_text(removal.bytes);
    let store = &removal.store;
    let _ = if removal.dry_run {
        writeln!(
            text,
            "would free {size} in the store {store}; nothing is removed"
        )
    } else {
        writeln!(text, "{size} freed in the store {store}")
    };
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_short() {
        let run = format!("taktsim-core-{}", "ab".repeat(32));
        assert_eq!(short(&run), "taktsim-core-abababab…");
        assert_eq!(short(&"0f".repeat(32)), "0f0f0f0f…");
        assert_eq!(short("exp-12"), "exp-12");
    }

    #[test]
    fn a_report_says_valid_or_how_many_errors() {
        let mut report = ValidationReport {
            valid: true,
            errors: vec![],
            warnings: vec![],
            model_hash: None,
            system_hash: None,
            model: None,
        };
        assert_eq!(validation(&report), "valid\n");
        let hash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        report.model_hash = Some(hash.parse().unwrap());
        report.system_hash = Some(hash.parse().unwrap());
        assert_eq!(
            validation(&report),
            "valid · model hash e3b0c442… · system hash e3b0c442…\n"
        );
        report.valid = false;
        assert!(validation(&report).starts_with("invalid"));
    }

    #[test]
    fn sizes_are_in_the_largest_unit_under_ten_thousand() {
        assert_eq!(size_text(9_999), "9999 bytes");
        assert_eq!(size_text(10_240), "10 KiB");
        assert_eq!(size_text(20 * 1024 * 1024), "20 MiB");
    }
}

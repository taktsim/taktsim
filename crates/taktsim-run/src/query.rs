//! `trace query`: one page of a stored run's trace, the records a filter
//! matches, and the cursor of the next page (ADR-0033 §2, §3).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::BufReader;
use std::num::NonZeroU32;

use sha2::{Digest, Sha256};
use taktsim_components::{Domain, MessageFact, Registry};
use taktsim_core::Disposal;
use taktsim_model::expr::{Condition, Dimension, ExprError, Input, Type, TypeEnv, Value, Values};
use taktsim_model::jcs::canonicalize;
use taktsim_model::{
    Decode, Decoder, Encode, Fields, Json, Model, Node, Record, Schemas, record_schema,
};
use taktsim_trace::{ReadError, Record as TraceRecord, TraceReader};
use taktsim_units::{SimDuration, SimTime};

use crate::diagnostic::{Diagnostic, Failure, FailureClass};
use crate::id::{ExperimentId, RunId};
use crate::result::format_word;
use crate::shell;
use crate::store::{Store, TRACE_FILE, io_failure};

/// The format of a [`TracePage`].
///
/// ```
/// assert_eq!(taktsim_run::TRACE_PAGE_FORMAT, "taktsim-trace-page/1");
/// ```
pub const TRACE_PAGE_FORMAT: &str = "taktsim-trace-page/1";

format_word!(PageFormat, TRACE_PAGE_FORMAT);

/// The most records a page holds (ADR-0033 §3).
///
/// ```
/// assert_eq!(taktsim_run::MAX_PAGE_LIMIT, 10_000);
/// ```
pub const MAX_PAGE_LIMIT: u32 = 10_000;

/// The records of a page when no limit is given.
///
/// ```
/// assert_eq!(taktsim_run::DEFAULT_PAGE_LIMIT.get(), 100);
/// ```
pub const DEFAULT_PAGE_LIMIT: NonZeroU32 = NonZeroU32::MIN.saturating_add(99);

/// The version of the cursor's own layout, its first field.
const CURSOR_FORMAT: u32 = 1;

/// The fields a filter may name, with the help `describe` gives them.
///
/// ```
/// assert_eq!(taktsim_run::TRACE_FIELDS[0], "index");
/// ```
pub const TRACE_FIELDS: [&str; 16] = [
    "index",
    "kind",
    "time",
    "component",
    "from",
    "seq",
    "item",
    "age",
    "how",
    "message",
    "state",
    "variant",
    "order",
    "person",
    "station",
    "piece",
];

/// The record kinds a filter's `kind` takes.
const KINDS: [&str; 5] = ["event", "item_created", "item_disposed", "note", "decision"];

/// The ways an item leaves, for `how`.
const HOWS: [&str; 3] = ["delivered", "scrapped", "consumed"];

/// What a page is asked for: a filter, a page size and where to start.
///
/// ```
/// use taktsim_run::{DEFAULT_PAGE_LIMIT, TraceQuery};
///
/// let first = TraceQuery { filter: Some("kind == 'item_disposed'"), limit: DEFAULT_PAGE_LIMIT, cursor: None };
/// assert!(first.cursor.is_none());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraceQuery<'a> {
    /// A condition over the fields of one record (ADR-0033 §2); every record
    /// matches without one.
    pub filter: Option<&'a str>,
    /// The most records the page holds, 1 to [`MAX_PAGE_LIMIT`].
    pub limit: NonZeroU32,
    /// The previous page's `next_cursor`, as given; the first page has none.
    pub cursor: Option<&'a str>,
}

/// One record of a page: its index, kind, time and component, and every other
/// field of ADR-0033 §2 that it has; `age` only when the filter names it.
///
/// ```
/// use taktsim_model::Encode;
/// use taktsim_run::PageRecord;
///
/// let record = PageRecord { index: 3, kind: "item_created".into(), time: "1min".parse()?,
///     component: "source".into(), item: Some(0), ..PageRecord::default() };
/// assert_eq!(record.encode()["time"], "1min");
/// assert!(record.encode().as_object().is_some_and(|o| !o.contains_key("age")));
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageRecord {
    /// Its position in the trace, from 0.
    pub index: u64,
    /// `event`, `item_created`, `item_disposed`, `note` or `decision`.
    pub kind: String,
    /// The simulation time.
    pub time: SimDuration,
    /// An event's target; the component that wrote any other record.
    pub component: String,
    /// An event's sender.
    pub from: Option<String>,
    /// An event's sequence number.
    pub seq: Option<u64>,
    /// The item it carries, or the one its message names.
    pub item: Option<u64>,
    /// The time since the item was created, when the filter names `age`.
    pub age: Option<SimDuration>,
    /// How the item left: `delivered`, `scrapped` or `consumed`.
    pub how: Option<String>,
    /// The message's name in its domain.
    pub message: Option<String>,
    /// The state the component is in from now, if the message states one.
    pub state: Option<String>,
    /// The variant its message states, by name.
    pub variant: Option<String>,
    /// The order its message states, by name.
    pub order: Option<String>,
    /// Which person of the group it is about, from 1.
    pub person: Option<u64>,
    /// The station that person walks to or is at.
    pub station: Option<String>,
    /// Which piece of the Equipment it is about, from 1.
    pub piece: Option<u64>,
}

/// Which person of a group, or piece of an Equipment, a record is about, as
/// [`PageRecord::person`] and [`PageRecord::piece`] count them.
struct FromOne(u64);

impl Decode for FromOne {
    const EXPECTED: &'static str = "a whole number from 1";
    const EXAMPLE: &'static str = "2";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let number = u64::decode(node, cx)?;
        if number == 0 {
            cx.not_allowed(node, number.to_string(), Self::EXPECTED, Self::EXAMPLE);
            return None;
        }
        Some(Self(number))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        u64::schema(schemas).with("minimum", &1_u64)
    }
}

impl Encode for PageRecord {
    fn encode(&self) -> Json {
        Json::object([])
            .with("index", &self.index)
            .with("kind", &self.kind)
            .with("time", &self.time)
            .with("component", &self.component)
            .with_optional("from", self.from.as_ref())
            .with_optional("seq", self.seq.as_ref())
            .with_optional("item", self.item.as_ref())
            .with_optional("age", self.age.as_ref())
            .with_optional("how", self.how.as_ref())
            .with_optional("message", self.message.as_ref())
            .with_optional("state", self.state.as_ref())
            .with_optional("variant", self.variant.as_ref())
            .with_optional("order", self.order.as_ref())
            .with_optional("person", self.person.as_ref())
            .with_optional("station", self.station.as_ref())
            .with_optional("piece", self.piece.as_ref())
    }
}

impl Record for PageRecord {
    const EXPECTED: &'static str = "a record of a trace";
    const EXAMPLE: &'static str = "{index: 0, kind: item_created, time: 0s, component: source}";
    const SCHEMA_NAME: Option<&'static str> = Some("PageRecord");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let index = fields.required("index");
        let kind = fields.required("kind");
        let time = fields.required("time");
        let component = fields.required("component");
        let from = fields.optional("from");
        let seq = fields.optional("seq");
        let item = fields.optional("item");
        let age = fields.optional("age");
        let how = fields.optional("how");
        let message = fields.optional("message");
        let state = fields.optional("state");
        let variant = fields.optional("variant");
        let order = fields.optional("order");
        let person = fields.optional::<FromOne>("person");
        let station = fields.optional("station");
        let piece = fields.optional::<FromOne>("piece");
        fields.describe_key("index", "Its position in the trace, from 0.");
        fields.describe_key(
            "kind",
            "`event`, `item_created`, `item_disposed`, `note` or `decision`.",
        );
        fields.describe_key("time", "The simulation time, from the run's start.");
        fields.describe_key("component", "For an event, the component that receives it; for any other record, the one that wrote it.");
        fields.describe_key("from", "For an event, the component that sent it. An event with an `item` says that the unit left `from` and is now in `component`. The trace has no record of a buffer's level: it is the units that such events brought to the buffer, less those they took from it.");
        fields.describe_key(
            "seq",
            "For an event, its number in the order in which events were scheduled.",
        );
        fields.describe_key(
            "item",
            "The unit it is about, by number: the one an event moves, or the one its message names, such as `cycle_started` or `route_decision`. A message that names several has none: `dispatch_decision`, and `pieces` unless it is one piece. Nor has an `offer` or an `accept`.",
        );
        fields.describe_key("age", "The time since the unit was created. Only there when the filter names `age`; `and age >= 0s` adds it with no limit, but keeps only the records that have an `item`.");
        fields.describe_key(
            "how",
            "For `item_disposed`: `delivered`, `scrapped` or `consumed`.",
        );
        fields.describe_key(
            "message",
            "What an event, a note or a decision says, such as `arrive`.",
        );
        fields.describe_key(
            "state",
            "The state `component` is in from now on, where the record states one. It lasts until the next record of `component` with a `state`, which can have the same `time`: a `blocked` or `idle` between two steps then took no time.",
        );
        fields.describe_key(
            "variant",
            "The variant the record states: of the unit that arrives or, for a `changeover`, the one it changes to. And in the `variant_name` notes at the start, which list all. `offer_of`, `setup_wanted`, `setup_together` and `machine_state` name variants too, which are not given here. Only in a model with variants.",
        );
        fields.describe_key(
            "order",
            "The order the record states: of the unit that is `released`. A unit keeps it, and what is made of units is of the orders of all of them; their other records do not repeat it. And in the `order_name` notes at the start, which list all.",
        );
        fields.describe_key(
            "person",
            "For a `person_state`: which person of `component`, a group of people, from 1. The `state` is then that of this person.",
        );
        fields.describe_key(
            "station",
            "For a `person_state`: the station that the person walks to or is at.",
        );
        fields.describe_key(
            "piece",
            "For a `piece_state`: which piece of `component`, an Equipment, from 1. The `state` is then that of this piece, and `item` the unit that has it, if one does.",
        );
        Some(Self {
            index: index?,
            kind: kind?,
            time: time?,
            component: component?,
            from: from?,
            seq: seq?,
            item: item?,
            age: age?,
            how: how?,
            message: message?,
            state: state?,
            variant: variant?,
            order: order?,
            person: person?.map(|person| person.0),
            station: station?,
            piece: piece?.map(|piece| piece.0),
        })
    }
}

/// The record indices a page tested: from, inclusive, to, exclusive.
///
/// ```
/// use taktsim_model::Encode;
///
/// let scanned = taktsim_run::Scanned { from: 0, to: 120 };
/// assert_eq!(scanned.encode()["to"], taktsim_model::Json::from(120));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scanned {
    /// The first index tested.
    pub from: u64,
    /// The index after the last one tested, where the next page starts.
    pub to: u64,
}

impl Encode for Scanned {
    fn encode(&self) -> Json {
        Json::object([])
            .with("from", &self.from)
            .with("to", &self.to)
    }
}

impl Record for Scanned {
    const EXPECTED: &'static str = "the indices a page tested";
    const EXAMPLE: &'static str = "{from: 0, to: 120}";
    const SCHEMA_NAME: Option<&'static str> = Some("Scanned");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let from = fields.required("from");
        let to = fields.required("to");
        fields.describe_key("from", "The first index tested.");
        fields.describe_key(
            "to",
            "The index after the last one tested, where the next page starts.",
        );
        Some(Self {
            from: from?,
            to: to?,
        })
    }
}

/// One page of a trace query, `taktsim-trace-page/1` (ADR-0033 §3).
///
/// ```
/// use taktsim_model::Encode;
/// use taktsim_run::{Scanned, TracePage};
///
/// let id = format!("taktsim-core-{}", "0".repeat(64)).parse()?;
/// let page = TracePage { run_id: id, filter: None, limit: 100, records: vec![],
///     next_cursor: None, scanned: Scanned { from: 0, to: 0 }, trace_records: 0 };
/// assert_eq!(page.encode()["format"], "taktsim-trace-page/1");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TracePage {
    /// The run whose trace this is.
    pub run_id: RunId,
    /// The filter's canonical text, if there is one.
    pub filter: Option<String>,
    /// The most records the page could hold.
    pub limit: u32,
    /// The matching records, in trace order.
    pub records: Vec<PageRecord>,
    /// The cursor of the next page, exactly when the scan stopped before the end.
    pub next_cursor: Option<String>,
    /// The record indices this page tested.
    pub scanned: Scanned,
    /// The trace's record count, from the run's result.
    pub trace_records: u64,
}

impl TracePage {
    /// The page as printed and committed: keys sorted, one line per key.
    ///
    /// ```
    /// use taktsim_run::{Scanned, TracePage};
    ///
    /// let id = format!("taktsim-core-{}", "0".repeat(64)).parse()?;
    /// let page = TracePage { run_id: id, filter: None, limit: 1, records: vec![],
    ///     next_cursor: None, scanned: Scanned { from: 0, to: 0 }, trace_records: 0 };
    /// assert!(page.to_text().ends_with("}\n"));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }
}

impl Encode for TracePage {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &TRACE_PAGE_FORMAT)
            .with("run_id", &self.run_id)
            .with_optional("filter", self.filter.as_ref())
            .with("limit", &self.limit)
            .with("records", &self.records)
            .with_optional("next_cursor", self.next_cursor.as_ref())
            .with("scanned", &self.scanned)
            .with("trace_records", &self.trace_records)
    }
}

impl Record for TracePage {
    const EXPECTED: &'static str = "a page of a trace";
    const EXAMPLE: &'static str = "{format: taktsim-trace-page/1}";
    const DESCRIPTION: Option<&'static str> = Some(
        "One page of `taktsim trace query`: the records the filter matched, in trace order. Pass `next_cursor` back as given. Readers ignore unknown keys.",
    );
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<PageFormat>("format");
        let run_id = fields.required("run_id");
        let filter = fields.optional("filter");
        let limit = fields.required("limit");
        let records = fields.required("records");
        let next_cursor = fields.optional("next_cursor");
        let scanned = fields.required("scanned");
        let trace_records = fields.required("trace_records");
        fields.describe_key("run_id", "The run whose trace this is.");
        fields.describe_key("filter", "The filter as read; absent without one.");
        fields.describe_key("limit", "The most records the page could hold.");
        fields.describe_key("records", "The matching records, in trace order.");
        fields.describe_key(
            "next_cursor",
            "What to give `--cursor` for the next page; absent when the trace was read to its end.",
        );
        fields.describe_key("scanned", "The records this page tested, by index.");
        fields.describe_key("trace_records", "How many records the whole trace has.");
        format?;
        Some(Self {
            run_id: run_id?,
            filter: filter?,
            limit: limit?,
            records: records?,
            next_cursor: next_cursor?,
            scanned: scanned?,
            trace_records: trace_records?,
        })
    }
}

/// The JSON Schema of a [`TracePage`].
///
/// ```
/// let schema = taktsim_run::trace_page_schema();
/// assert_eq!(schema["properties"]["format"]["const"], "taktsim-trace-page/1");
/// ```
#[must_use]
pub fn trace_page_schema() -> Json {
    record_schema::<TracePage>().with("title", &TRACE_PAGE_FORMAT)
}

/// The type environment of a filter over the records of a run of `model`.
fn filter_env<D: Domain>(
    registry: &Registry<D>,
    model: &Model,
    names: &Names,
) -> Result<TypeEnv, Failure> {
    let ids: Vec<&str> = model
        .document()
        .components()
        .iter()
        .map(taktsim_model::Component::id)
        .collect();
    let states = registry.roles().all_states();
    let env = || -> Result<TypeEnv, taktsim_model::expr::EnvError> {
        let duration = || Type::Quantity(Dimension::Time);
        let mut env = TypeEnv::new()
            .with_enum("kind", KINDS)?
            .with_enum("component", ids.iter().copied())?
            .with_enum("how", HOWS)?
            .with_enum("message", D::MESSAGES.iter().copied())?
            .with_path("index", Type::Int)?
            .with_path("kind", Type::Enum("kind".into()))?
            .with_path("time", duration())?
            .with_path("component", Type::Enum("component".into()))?
            .with_path("from", Type::Enum("component".into()))?
            .with_path("seq", Type::Int)?
            .with_path("item", Type::Int)?
            .with_path("age", duration())?
            .with_path("how", Type::Enum("how".into()))?
            .with_path("message", Type::Enum("message".into()))?;
        // A registry whose types state nothing has no `state` to name.
        if !states.is_empty() {
            env = env
                .with_enum("state", states.iter().copied())?
                .with_path("state", Type::Enum("state".into()))?;
        }
        if names.people {
            env = env
                .with_path("person", Type::Int)?
                .with_path("station", Type::Enum("component".into()))?;
        }
        if names.pieces {
            env = env.with_path("piece", Type::Int)?;
        }
        // Nor has a model without variants or orders one of these.
        for (field, known) in [("variant", &names.variants), ("order", &names.orders)] {
            if !known.is_empty() {
                env = env
                    .with_enum(field, known.iter().map(String::as_str))?
                    .with_path(field, Type::Enum(field.into()))?;
            }
        }
        Ok(env)
    };
    env().map_err(|e| internal(&format!("the filter's fields: {e}")))
}

fn internal(message: &str) -> Failure {
    Failure::one(
        FailureClass::Internal,
        Diagnostic::error("internal.trace_query", message.to_owned()),
    )
}

/// The most mistakes of a filter that its example repairs.
const MOST_REPAIRS: usize = 8;

/// `source` with each mistake replaced as its error says, once it is a condition;
/// `None` if one says no replacement, or if they are too many.
fn repaired(source: &str, env: &TypeEnv) -> Option<String> {
    let mut fixed = source.to_owned();
    for _ in 0..MOST_REPAIRS {
        let Err(error) = taktsim_model::expr::condition(&fixed, env) else {
            return Some(fixed);
        };
        let range = error.span().range();
        fixed.get(range.clone())?;
        fixed.replace_range(range, &error.replacement()?);
    }
    taktsim_model::expr::condition(&fixed, env)
        .is_ok()
        .then_some(fixed)
}

/// The `trace.filter` failure of `error` in `source`, with its line and column,
/// counted from 1, the column in characters.
fn filter_failure(source: &str, error: &ExprError, env: &TypeEnv, fields: &[&str]) -> Failure {
    let start = error.span().start.min(source.len());
    let before = source.get(..start).unwrap_or(source);
    let line = before.matches('\n').count() + 1;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let column = before.get(line_start..).map_or(0, |s| s.chars().count()) + 1;
    let example = repaired(source, env).unwrap_or_else(|| "kind == 'event'".to_owned());
    let mut diagnostic = Diagnostic::error("trace.filter", error.render(source))
        .at("--filter")
        .found(error.to_string())
        .allowed(format!(
            "a condition over the fields of a trace record: {}",
            fields.join(", ")
        ))
        .example(example);
    diagnostic.line = Some(line as u64);
    diagnostic.column = Some(column as u64);
    Failure::one(FailureClass::Invalid, diagnostic)
}

/// The check of a cursor: the first 16 hex digits of SHA-256 over the canonical
/// JSON of its format, filter, index and run (ADR-0033 §3).
fn cursor_check(run: &RunId, filter: Option<&str>, index: u64) -> Result<String, Failure> {
    let canonical = canonicalize(&Json::object([
        ("cursor_format", Json::from(CURSOR_FORMAT)),
        ("filter", filter.map_or(Json::Null, Json::from)),
        ("index", Json::from(index)),
        ("run_id", Json::from(run.as_str())),
    ]))
    .map_err(|e| internal(&format!("the cursor: {e}")))?;
    let digest = Sha256::digest(canonical.as_bytes());
    Ok(digest[..8].iter().fold(String::new(), |mut hex, b| {
        // Writing to a String cannot fail.
        let _ = write!(hex, "{b:02x}");
        hex
    }))
}

/// The cursor that starts at record `index`.
fn cursor(run: &RunId, filter: Option<&str>, index: u64) -> Result<String, Failure> {
    Ok(format!(
        "{CURSOR_FORMAT}.{index}.{}",
        cursor_check(run, filter, index)?
    ))
}

/// The index a cursor starts at, once it is checked against its run, filter and
/// index and the trace's length.
fn read_cursor(
    text: &str,
    run: &RunId,
    filter: Option<&str>,
    trace_records: u64,
) -> Result<u64, Failure> {
    let refused = |found: String| -> Failure {
        let example = cursor(run, filter, 0).unwrap_or_default();
        Failure::one(
            FailureClass::Invalid,
            Diagnostic::error(
                "trace.cursor",
                format!(
                    "the cursor `{text}` {found}; start again without `--cursor`, or pass the `next_cursor` of the previous page as given"
                ),
            )
            .at("--cursor")
            .found(text.to_owned())
            .allowed("the `next_cursor` of a page of this run and this filter, as given")
            .example(example),
        )
    };
    let mut parts = text.split('.');
    let (Some(format), Some(index), Some(check), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(refused("does not read as a cursor".to_owned()));
    };
    if format != CURSOR_FORMAT.to_string() {
        return Err(refused(format!(
            "is of cursor format `{format}`; this build reads format {CURSOR_FORMAT}"
        )));
    }
    let Ok(index) = index.parse::<u64>() else {
        return Err(refused("does not read as a cursor".to_owned()));
    };
    if check != cursor_check(run, filter, index)? {
        return Err(refused(
            "was issued for another run, another filter or another index".to_owned(),
        ));
    }
    if index >= trace_records {
        return Err(refused(format!(
            "points at record {index}, past the end of a trace of {trace_records} records"
        )));
    }
    Ok(index)
}

/// The fields of one record, as a filter reads them.
struct RecordFields<'a> {
    index: u64,
    kind: &'static str,
    time: SimDuration,
    component: &'a str,
    from: Option<&'a str>,
    seq: Option<u64>,
    item: Option<u64>,
    age: Option<SimDuration>,
    how: Option<&'static str>,
    message: Option<&'static str>,
    state: Option<&'static str>,
    variant: Option<&'a str>,
    order: Option<&'a str>,
    person: Option<u64>,
    station: Option<&'a str>,
    piece: Option<u64>,
}

/// A whole number as a filter's `int`; no trace holds 2^63 records or items.
fn int(n: u64) -> Value<'static> {
    Value::Int(i64::try_from(n).unwrap_or(i64::MAX))
}

impl Values for RecordFields<'_> {
    fn value(&self, input: &Input) -> Option<Value<'_>> {
        match input.as_str() {
            "index" => Some(int(self.index)),
            "kind" => Some(Value::Text(self.kind)),
            "time" => Some(Value::Time(self.time)),
            "component" => Some(Value::Text(self.component)),
            "from" => self.from.map(Value::Text),
            "seq" => self.seq.map(int),
            "item" => self.item.map(int),
            "age" => self.age.map(Value::Time),
            "how" => self.how.map(Value::Text),
            "message" => self.message.map(Value::Text),
            "state" => self.state.map(Value::Text),
            "variant" => self.variant.map(Value::Text),
            "order" => self.order.map(Value::Text),
            "person" => self.person.map(int),
            "station" => self.station.map(Value::Text),
            "piece" => self.piece.map(int),
            _ => None,
        }
    }
}

impl RecordFields<'_> {
    fn to_record(&self, with_age: bool) -> PageRecord {
        PageRecord {
            index: self.index,
            kind: self.kind.to_owned(),
            time: self.time,
            component: self.component.to_owned(),
            from: self.from.map(str::to_owned),
            seq: self.seq,
            item: self.item,
            age: self.age.filter(|_| with_age),
            how: self.how.map(str::to_owned),
            message: self.message.map(str::to_owned),
            state: self.state.map(str::to_owned),
            variant: self.variant.map(str::to_owned),
            order: self.order.map(str::to_owned),
            person: self.person,
            station: self.station.map(str::to_owned),
            piece: self.piece,
        }
    }
}

const fn how_name(how: Disposal) -> &'static str {
    match how {
        Disposal::Delivered => "delivered",
        Disposal::Scrapped => "scrapped",
        Disposal::Consumed => "consumed",
    }
}

fn since_zero(time: SimTime) -> SimDuration {
    SimDuration::from_nanos(time.as_nanos())
}

/// The dimension of the field `variant`.
const VARIANT: &str = "variant";

/// The variant of the units of a Source that names none. A model that knows no other has
/// no variants to tell apart, and its records do not repeat it.
const UNNAMED: &str = "default";

/// Adds what a message states (ADR-0025 §1): a state, a variant, an order, a person with
/// their station, a piece of equipment, and the item it names, if it names one and not several.
fn say<'a, D: Domain>(fields: &mut RecordFields<'a>, message: &D::Message, names: &'a Names) {
    fields.message = Some(D::message_name(message));
    let (mut item, mut others) = (None, false);
    let mut about = |named: u64| {
        others |= item.is_some_and(|known| known != named);
        item = Some(named);
    };
    D::read_message(message, &mut |fact| match fact {
        MessageFact::State { name, .. } => fields.state = Some(name),
        MessageFact::Person { person, state, at } => {
            fields.state = Some(state);
            fields.person = Some(u64::from(person) + 1);
            fields.station = at.and_then(|(station, _)| name_of(&names.components, station));
        }
        MessageFact::Piece { piece, state, item } => {
            fields.state = Some(state);
            fields.piece = Some(u64::from(piece) + 1);
            if let Some(item) = item {
                about(item);
            }
        }
        MessageFact::Class {
            dimension: VARIANT,
            value,
        }
        | MessageFact::ClassName {
            dimension: VARIANT,
            value,
            ..
        }
        | MessageFact::Change {
            dimension: VARIANT,
            to: value,
            ..
        } => fields.variant = names.variants.get(usize::from(value)).map(String::as_str),
        MessageFact::ClassOf {
            item,
            dimension,
            value,
        } => {
            about(item);
            if dimension == VARIANT {
                fields.variant = names.variants.get(usize::from(value)).map(String::as_str);
            }
        }
        MessageFact::Grouped { item, group } => {
            about(item);
            fields.order = name_of(&names.orders, group);
        }
        MessageFact::GroupName { group, .. } => fields.order = name_of(&names.orders, group),
        MessageFact::Assembled { item, .. }
        | MessageFact::Outcome { item, .. }
        | MessageFact::Started { item, .. }
        | MessageFact::Finished { item }
        | MessageFact::About { item } => about(item),
        MessageFact::Class { .. }
        | MessageFact::ClassName { .. }
        | MessageFact::Change { .. }
        | MessageFact::TaktStarted
        | MessageFact::Shift { .. }
        | MessageFact::Entry { .. }
        | MessageFact::HeldUp { .. }
        | MessageFact::Stop { .. }
        | MessageFact::Wants { .. } => {}
    });
    fields.item = fields.item.or(item.filter(|_| !others));
}

fn name_of(names: &[String], number: u32) -> Option<&str> {
    let name = names.get(usize::try_from(number).ok()?)?;
    Some(name)
}

/// The names a record's numbers stand for: those of the model's components, and of its
/// variants and orders if it has any.
struct Names {
    components: Vec<String>,
    variants: Vec<String>,
    orders: Vec<String>,
    /// Whether any type of the registry states states.
    states: bool,
    /// Whether the model has people.
    people: bool,
    /// Whether it has equipment.
    pieces: bool,
}

impl Names {
    /// The fields a filter on this model can name.
    fn fields(&self) -> Vec<&'static str> {
        let known = |field: &&str| match *field {
            "state" => self.states,
            "variant" => !self.variants.is_empty(),
            "order" => !self.orders.is_empty(),
            "person" | "station" => self.people,
            "piece" => self.pieces,
            _ => true,
        };
        TRACE_FIELDS.into_iter().filter(known).collect()
    }

    fn of<D: Domain>(registry: &Registry<D>, model: &Model) -> Self {
        let document = model.document();
        let components = document.components().iter();
        let mut classes = D::classes(document).into_iter();
        Self {
            components: components.map(|c| c.id().to_owned()).collect(),
            variants: classes
                .find(|(dimension, _)| *dimension == VARIANT)
                .map(|(_, names)| names)
                .filter(|names| names.iter().any(|name| name != UNNAMED))
                .unwrap_or_default(),
            orders: D::groups(document).into_iter().map(|g| g.name).collect(),
            states: !registry.roles().all_states().is_empty(),
            people: document.components().iter().any(|c| D::people(c).is_some()),
            pieces: document.components().iter().any(|c| D::pieces(c).is_some()),
        }
    }
}

/// The fields of `record` at `index`; `born` holds each living item's creation
/// time, when ages are asked for.
fn fields_of<'a, D: Domain>(
    record: &'a TraceRecord<D::Message>,
    index: u64,
    names: &'a Names,
    born: Option<&BTreeMap<u64, SimTime>>,
) -> RecordFields<'a> {
    let name =
        |id: taktsim_core::ComponentId| names.components.get(id.index()).map_or("", String::as_str);
    let age = |item: u64, time: SimTime| {
        born.and_then(|born| born.get(&item)).map(|created| {
            SimDuration::from_nanos(time.as_nanos().saturating_sub(created.as_nanos()))
        })
    };
    let mut fields = RecordFields {
        index,
        kind: "event",
        time: since_zero(record.time()),
        component: "",
        from: None,
        seq: None,
        item: None,
        age: None,
        how: None,
        message: None,
        state: None,
        variant: None,
        order: None,
        person: None,
        station: None,
        piece: None,
    };
    match record {
        TraceRecord::Event {
            seq,
            target,
            from,
            message,
            item,
            ..
        } => {
            fields.component = name(*target);
            fields.from = Some(name(*from));
            fields.seq = Some(*seq);
            fields.item = item.map(taktsim_core::ItemId::as_u64);
            say::<D>(&mut fields, message, names);
        }
        TraceRecord::ItemCreated { item, by, .. } => {
            fields.kind = "item_created";
            fields.component = name(*by);
            fields.item = Some(item.as_u64());
        }
        TraceRecord::ItemDisposed { item, by, how, .. } => {
            fields.kind = "item_disposed";
            fields.component = name(*by);
            fields.item = Some(item.as_u64());
            fields.how = Some(how_name(*how));
        }
        TraceRecord::Note { by, message, .. } => {
            fields.kind = "note";
            fields.component = name(*by);
            say::<D>(&mut fields, message, names);
        }
        TraceRecord::Decision { by, message, .. } => {
            fields.kind = "decision";
            fields.component = name(*by);
            say::<D>(&mut fields, message, names);
        }
    }
    fields.age = fields.item.and_then(|item| age(item, record.time()));
    fields
}

/// The failure of a stored trace that does not read: `trace.format` for another
/// build's trace format, records or messages, `trace.read` for damage (exit 7).
pub(crate) fn read_failure(path: &std::path::Path, error: &ReadError) -> Failure {
    let other_build = matches!(
        error,
        ReadError::UnsupportedVersion { .. }
            | ReadError::RecordFormat { .. }
            | ReadError::MessageFormat { .. }
    );
    let type_name = if other_build {
        "trace.format"
    } else {
        "trace.read"
    };
    let mut line = Diagnostic::error(type_name, format!("{}: {error}", path.display()))
        .at("<run-id>")
        .found(error.to_string())
        .allowed(if other_build {
            "a trace this build wrote: its trace, record and message formats"
        } else {
            "an undamaged trace"
        });
    line.file = Some(path.display().to_string());
    Failure::one(FailureClass::Io, line)
}

/// The stored result of the run `run`; an id that names no run, or names an
/// experiment, is `store.unknown_id`.
pub(crate) fn stored_run(
    store: &Store,
    run: &RunId,
) -> Result<crate::result::ResultDocument, Failure> {
    if let Some(stored) = store.read_result(run)? {
        return Ok(stored.document);
    }
    if let Ok(experiment) = run.as_str().parse::<ExperimentId>()
        && let Some(document) = store.read_experiment(&experiment)?
    {
        let example = document
            .document
            .runs
            .iter()
            .find_map(|r| r.run_id.as_ref())
            .map(ToString::to_string);
        return Err(unknown_id(
            store,
            run,
            format!(
                "{run} is an experiment, not a run: its trace is the traces of its runs; name one of its `runs[].run_id`"
            ),
            example,
        ));
    }
    // The experiment id of a one-seed run names that run (ADR-0024 §8): its trace is
    // that run's, under the run id.
    if let Ok(experiment) = run.as_str().parse::<ExperimentId>()
        && let Some(one) = store.run_of_one(&experiment)?
    {
        let one = one.run();
        return Err(unknown_id(
            store,
            run,
            format!("{run} is the experiment id of the one run {one}, not a run id: name that run"),
            Some(one.to_string()),
        ));
    }
    Err(unknown_id(
        store,
        run,
        format!("no run {run} in the store"),
        store.first_traced_run().map(|held| held.to_string()),
    ))
}

/// The run `run` is in the store without its trace (ADR-0033 §7). Its stored model,
/// run again with `--no-reuse` into the same store, gives the trace back once the
/// new run compares equal to the stored one.
pub(crate) fn not_kept(store: &Store, run: &RunId, seed: Option<u64>) -> Failure {
    let seed = seed.map_or_else(String::new, |seed| format!(" --seed {seed}"));
    let model_path = store.run_file(run, crate::store::MODEL_FILE);
    Failure::one(
        FailureClass::Invalid,
        Diagnostic::error(
            "trace.not_kept",
            format!(
                "run {run} is in the store without its trace; running its stored model again with `--no-reuse` gives the trace back, once the new run compares equal to the stored one"
            ),
        )
        .at("<run-id>")
        .found(run.to_string())
        .allowed("a run whose trace is in the store")
        .example(format!(
            "taktsim run {}{seed} --no-reuse --store {}",
            shell::word(&model_path),
            shell::word(store.root())
        )),
    )
}

fn unknown_id(store: &Store, id: &RunId, message: String, example: Option<String>) -> Failure {
    let allowed = "the id of a run in the store, kept with its trace";
    Failure::one(
        FailureClass::Invalid,
        store.unknown_id("<run-id>", id.as_str(), message, allowed, example),
    )
}

/// One page of the stored run `run`'s trace: the records `query.filter` matches,
/// from `query.cursor` on, at most `query.limit` of them, and the cursor of the
/// next page (ADR-0033 §2, §3). The filter is checked against the run's stored
/// model before the trace is opened. Nothing is written.
///
/// # Errors
///
/// A [`Failure`]: `Invalid` (exit 1) for an id not in the store
/// (`store.unknown_id`, also for an experiment id), a filter that does not
/// type-check (`trace.filter`, with its line and column), a cursor of another
/// run, filter or index or past the end (`trace.cursor`), a limit above
/// [`MAX_PAGE_LIMIT`], or a run kept without its trace (`trace.not_kept`); `Io`
/// (exit 7) for a stored file that does not read (`store.*`, `trace.format`,
/// `trace.read`).
///
/// ```
/// use taktsim_model::Format;
/// use taktsim_run::{DEFAULT_PAGE_LIMIT, ModelSource, RunRequest, Store, TraceQuery, query_trace, run};
///
/// let registry = taktsim_components::standard()?;
/// let dir = std::env::temp_dir().join(format!("taktsim-doc-query-{}", std::process::id()));
/// let store = Store::open(&dir)?;
/// let model = "format: \"1.0\"\nmodel: {name: m, seed: 1}\nexperiment: {type: terminating, horizon: 1h}\n\
///              components: [{id: source, type: Source, interarrival: {dist: exponential, mean: 1min}}, {id: sink, type: Sink}]\n\
///              flow: [[source, sink]]\n";
/// let response = run(&registry, ModelSource::Text(model, Format::Yaml), &RunRequest::new(), &store)?;
/// let id = response.result.runs[0].run_id.clone().ok_or("kept")?;
/// let query = TraceQuery { filter: Some("kind == 'item_disposed'"), limit: DEFAULT_PAGE_LIMIT, cursor: None };
/// let page = query_trace(&registry, &store, &id, &query)?;
/// assert!(page.records.iter().all(|r| r.kind == "item_disposed" && r.component == "sink"));
/// # std::fs::remove_dir_all(&dir)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn query_trace<D: Domain>(
    registry: &Registry<D>,
    store: &Store,
    run: &RunId,
    query: &TraceQuery<'_>,
) -> Result<TracePage, Failure> {
    let result = stored_run(store, run)?;
    let model = crate::stored_model(registry, store, run)?;
    crate::check_filed_under(&result, run, &model)?;
    let names = Names::of(registry, &model);
    let env = filter_env(registry, &model, &names)?;
    let condition: Option<Condition> = query
        .filter
        .map(|text| {
            taktsim_model::expr::condition(text, &env)
                .map_err(|e| filter_failure(text, &e, &env, &names.fields()))
        })
        .transpose()?;
    let canonical = condition.as_ref().map(|c| c.expr().to_string());
    let limit = query.limit.get();
    if limit > MAX_PAGE_LIMIT {
        return Err(Failure::one(
            FailureClass::Invalid,
            Diagnostic::error(
                "args.invalid_value",
                format!("a page holds at most {MAX_PAGE_LIMIT} records"),
            )
            .at("--limit")
            .found(limit.to_string())
            .allowed(format!("a whole number from 1 to {MAX_PAGE_LIMIT}"))
            .example(DEFAULT_PAGE_LIMIT.to_string()),
        ));
    }
    let entry = result
        .runs
        .first()
        .ok_or_else(|| internal("a stored run's result names no run"))?;
    let trace_records = entry.records;
    let start = query
        .cursor
        .map(|text| read_cursor(text, run, canonical.as_deref(), trace_records))
        .transpose()?
        .unwrap_or(0);
    let path = store.run_file(run, TRACE_FILE);
    if !path.is_file() {
        return Err(not_kept(store, run, entry.seed));
    }
    let with_age = condition
        .as_ref()
        .is_some_and(|c| c.inputs().keys().any(|input| input.as_str() == "age"));
    let page = scan::<D>(
        &path,
        &names,
        condition.as_ref(),
        (start, limit, with_age),
        trace_records,
    )?;
    let next_cursor = page
        .next
        .map(|index| cursor(run, canonical.as_deref(), index))
        .transpose()?;
    Ok(TracePage {
        run_id: run.clone(),
        filter: canonical,
        limit,
        records: page.records,
        next_cursor,
        scanned: Scanned {
            from: start,
            to: page.to,
        },
        trace_records,
    })
}

/// What a scan found.
struct Scan {
    records: Vec<PageRecord>,
    to: u64,
    next: Option<u64>,
}

/// Scans the trace at `path` from record `start` until `limit` records match or it
/// ends. With ages it reads from the first record, keeping the creation time of each
/// living item; without, it skips the chunks before `start` unread.
fn scan<D: Domain>(
    path: &std::path::Path,
    names: &Names,
    condition: Option<&Condition>,
    (start, limit, with_age): (u64, u32, bool),
    trace_records: u64,
) -> Result<Scan, Failure> {
    let file = File::open(path).map_err(|e| io_failure("store.read", path, &e))?;
    let mut reader = TraceReader::<_, D::Message>::new(BufReader::new(file))
        .map_err(|e| read_failure(path, &e))?;
    if reader.header().components != names.components {
        let mut line = Diagnostic::error(
            "trace.read",
            format!(
                "{}: the trace names other components than its model",
                path.display()
            ),
        )
        .at("<run-id>")
        .found(reader.header().components.join(", "))
        .allowed(names.components.join(", "));
        line.file = Some(path.display().to_string());
        return Err(Failure::one(FailureClass::Io, line));
    }
    if !with_age {
        reader.skip_to(start).map_err(|e| read_failure(path, &e))?;
    }
    let mut born: Option<BTreeMap<u64, SimTime>> = with_age.then(BTreeMap::new);
    let mut records = Vec::new();
    loop {
        let index = reader.next_index();
        let Some(record) = reader.next_record().map_err(|e| read_failure(path, &e))? else {
            break;
        };
        if let (Some(born), TraceRecord::ItemCreated { time, item, .. }) = (&mut born, &record) {
            born.insert(item.as_u64(), *time);
        }
        if index >= start {
            let fields = fields_of::<D>(&record, index, names, born.as_ref());
            let matched = match condition {
                None => true,
                Some(condition) => {
                    condition
                        .eval_known(&fields)
                        .map_err(|e| internal(&format!("record {index}: {e}")))?
                        == Some(true)
                }
            };
            if matched {
                records.push(fields.to_record(with_age));
            }
        }
        if let (Some(born), TraceRecord::ItemDisposed { item, .. }) = (&mut born, &record) {
            born.remove(&item.as_u64());
        }
        if records.len() == limit as usize {
            let to = index + 1;
            return Ok(Scan {
                records,
                to,
                next: (to < trace_records).then_some(to),
            });
        }
    }
    let to = reader.next_index();
    all_read(path, to, trace_records)?;
    Ok(Scan {
        records,
        to: to.max(start),
        next: None,
    })
}

/// The trace at `path` ended after `to` records: as many as its result states.
pub(crate) fn all_read(path: &std::path::Path, to: u64, trace_records: u64) -> Result<(), Failure> {
    if to != trace_records {
        let mut line = Diagnostic::error(
            "trace.read",
            format!(
                "{}: the trace holds {to} records, its result states {trace_records}",
                path.display()
            ),
        )
        .at("<run-id>")
        .found(to.to_string())
        .allowed(trace_records.to_string());
        line.file = Some(path.display().to_string());
        return Err(Failure::one(FailureClass::Io, line));
    }
    Ok(())
}

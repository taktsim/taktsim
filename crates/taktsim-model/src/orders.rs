//! The `orders` section: what is ordered, how many, from when and until when (ADR-0056 §1).
//!
//! The list is written in the model or read from a CSV file it names; both become the same
//! tree of values, so one reader checks both. Which component releases an order, and which
//! variants there are, is the domain's
//! ([`Catalog::with_orders`](crate::Catalog::with_orders)).

use std::collections::BTreeMap;
use std::fmt;

use taktsim_units::Count;
use taktsim_units::instant::{Date, LocalTime, TimeOfDay, Timestamp};

use crate::component::ComponentRef;
use crate::decode::{Decode, Decoder, Fields, Record, Schemas};
use crate::document::{Experiment, ExperimentKind};
use crate::error::{FieldPath, LoadErrorKind, Location, Place, Segment, suggest};
use crate::include::{Sha256, check_file_name};
use crate::json::{Encode, Json};
use crate::materials::Broken;
use crate::syntax::{Entry, Node, Value};

/// The most orders of a list.
const MAX_ORDERS: usize = 65_535;

/// The longest id of an order, so its name always fits a trace record.
const MAX_ID_BYTES: usize = 255;

/// The most parts of one order.
const MAX_QUANTITY: u64 = u32::MAX as u64;

/// The keys of an order, in the order a file's header usually has them.
const KEYS: [&str; 7] = [
    "id", "product", "variant", "quantity", "release", "due", "priority",
];

/// The key of the section.
const SECTION: &str = "orders";

/// A list of one order.
pub(crate) const LIST_EXAMPLE: &str =
    "[{id: W10-1, quantity: 40 parts, release: \"2026-03-02\", due: \"2026-03-03\"}]";

/// The keys every order has.
const REQUIRED: [&str; 4] = ["id", "quantity", "release", "due"];

/// The id of an order, as written.
#[derive(Debug, Clone)]
struct OrderId(ComponentRef);

impl Decode for OrderId {
    const EXPECTED: &'static str = "an order's id; in YAML, quoted if it is a number";
    const EXAMPLE: &'static str = "W10-1";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Str(id) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        if id.len() > MAX_ID_BYTES {
            cx.not_allowed(
                node,
                format!("an id of {} bytes", id.len()),
                "an id of at most 255 bytes",
                Self::EXAMPLE,
            );
            return None;
        }
        let word = |part: &str| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        };
        if !id.split('-').all(word) {
            cx.not_allowed(
                node,
                format!("the id `{id}`"),
                "letters, digits and `_`, optionally joined by single `-`",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(ComponentRef::at(id.clone(), node, cx)))
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("string")),
            ("pattern", Json::from("^[A-Za-z0-9_]+(-[A-Za-z0-9_]+)*$")),
            // An id is ASCII, so its bytes are its code points.
            ("maxLength", Json::from(MAX_ID_BYTES as u64)),
            (
                "description",
                Json::from(
                    "The id of an order: letters, digits and `_`, optionally joined by single `-`. \
                     Each once, ignoring case.",
                ),
            ),
        ])
    }
}

/// How many are ordered: 1 to 4,294,967,295 parts.
#[derive(Debug, Clone, Copy)]
struct Ordered(Count);

impl Decode for Ordered {
    const EXPECTED: &'static str = "a count of at least 1 part, such as `40 parts`";
    const EXAMPLE: &'static str = "40 parts";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let count = Count::decode(node, cx)?;
        if !(1..=MAX_QUANTITY).contains(&count.get()) {
            cx.not_allowed(
                node,
                count.to_string(),
                "from 1 to 4294967295 parts",
                Self::EXAMPLE,
            );
            return None;
        }
        Some(Self(count))
    }

    fn schema(schemas: &mut Schemas) -> Json {
        schemas.of::<Count>().with(
            "description",
            &"How many are ordered, from 1 to 4294967295 parts: of the `product`, where the model \
              has products.",
        )
    }
}

/// An order's priority: 0 to 255.
#[derive(Debug, Clone, Copy, Default)]
struct Priority(u8);

impl Decode for Priority {
    const EXPECTED: &'static str = "a whole number from 0 to 255";
    const EXAMPLE: &'static str = "1";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let Value::Int(number) = node.value() else {
            cx.wrong_type::<Self>(node);
            return None;
        };
        let Ok(priority) = u8::try_from(*number) else {
            cx.not_allowed(node, number.to_string(), Self::EXPECTED, Self::EXAMPLE);
            return None;
        };
        Some(Self(priority))
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("integer")),
            ("minimum", Json::from(0)),
            ("maximum", Json::from(255)),
            (
                "description",
                Json::from(
                    "Higher goes first: the order where the Source says `release_rule: priority`, \
                     and its parts where a station or a buffer goes by priority. Default 0.",
                ),
            ),
        ])
    }
}

/// A local date of an order, with or without a time of day (ADR-0056 §1): the day alone
/// stands for its start as a release and for its end as a due date.
///
/// ```
/// use taktsim_model::{Format, OrderDate, decode_str};
/// use taktsim_units::instant::{LocalTime, Timestamp, UtcOffset};
///
/// let local = LocalTime::fixed(UtcOffset::from_minutes(60).ok_or("an hour")?);
/// let day: OrderDate = decode_str("\"2026-03-03\"", Format::Yaml)?;
/// assert_eq!(day.as_release(&local).to_string(), "2026-03-02T23:00:00Z");
/// assert_eq!(day.as_due(&local).to_string(), "2026-03-03T23:00:00Z");
/// let two: OrderDate = decode_str("\"2026-03-03T14:00\"", Format::Yaml)?;
/// assert_eq!(two.as_due(&local), two.as_release(&local));
/// assert_eq!(two.to_string(), "2026-03-03T14:00");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrderDate {
    day: Date,
    time: Option<TimeOfDay>,
}

impl OrderDate {
    fn parse(text: &str) -> Option<Self> {
        let (day, time) = match text.split_once('T') {
            Some((day, time)) => (day, Some(TimeOfDay::parse(time)?)),
            None => (text, None),
        };
        Some(Self {
            day: Date::parse(day)?,
            time,
        })
    }

    /// The instant it stands for as a release date: the start of a day without a time.
    ///
    /// ```
    /// use taktsim_units::instant::{LocalTime, Timestamp};
    ///
    /// fn from(order: &taktsim_model::Order, local: &LocalTime) -> Timestamp {
    ///     order.release().as_release(local)
    /// }
    /// ```
    #[must_use]
    pub fn as_release(&self, local: &LocalTime) -> Timestamp {
        local.instant_of(self.day, self.time.unwrap_or(MIDNIGHT))
    }

    /// The instant it stands for as a due date: the end of a day without a time.
    ///
    /// ```
    /// use taktsim_units::instant::{LocalTime, Timestamp};
    ///
    /// fn until(order: &taktsim_model::Order, local: &LocalTime) -> Timestamp {
    ///     order.due().as_due(local)
    /// }
    /// ```
    #[must_use]
    pub fn as_due(&self, local: &LocalTime) -> Timestamp {
        match self.time {
            Some(time) => local.instant_of(self.day, time),
            None => local.instant_of(self.day.next(), MIDNIGHT),
        }
    }
}

/// The start of a day.
const MIDNIGHT: TimeOfDay = TimeOfDay::MIDNIGHT;

impl fmt::Display for OrderDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.time {
            Some(time) => write!(f, "{}T{time}", self.day),
            None => self.day.fmt(f),
        }
    }
}

impl Encode for OrderDate {
    fn encode(&self) -> Json {
        Json::from(self.to_string())
    }
}

impl Decode for OrderDate {
    const EXPECTED: &'static str =
        "a local date `\"YYYY-MM-DD\"` or `\"YYYY-MM-DDTHH:MM\"`, quoted";
    const EXAMPLE: &'static str = "\"2026-03-03T14:00\"";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let text = crate::decode::text(node, cx, Self::EXAMPLE)?;
        let date = Self::parse(&text);
        if date.is_none() {
            cx.not_allowed(
                node,
                format!("`{text}`"),
                "a real local date, `\"YYYY-MM-DD\"` or `\"YYYY-MM-DDTHH:MM\"`, without an \
                 offset: `experiment.start` has it",
                Self::EXAMPLE,
            );
        }
        date
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("string")),
            (
                "pattern",
                Json::from(
                    "^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])\
                     (T([01][0-9]|2[0-3]):[0-5][0-9])?$",
                ),
            ),
            (
                "examples",
                Json::Array(vec![
                    Json::from("2026-03-03T14:00"),
                    Json::from("2026-03-03"),
                ]),
            ),
        ])
    }
}

/// One entry of `orders`.
///
/// ```
/// fn parts(doc: &taktsim_model::Document) -> u64 {
///     doc.orders().iter().map(|order| order.quantity().get()).sum()
/// }
/// ```
#[derive(Debug, Clone)]
pub struct Order {
    id: ComponentRef,
    product: Option<ComponentRef>,
    variant: Option<ComponentRef>,
    quantity: Count,
    release: OrderDate,
    due: OrderDate,
    priority: u8,
    /// Where `release` and `due` are written.
    dates: [Place; 2],
}

impl Order {
    /// The id, with where it is written.
    ///
    /// ```
    /// fn id(order: &taktsim_model::Order) -> &str {
    ///     order.id().id()
    /// }
    /// ```
    #[must_use]
    pub const fn id(&self) -> &ComponentRef {
        &self.id
    }

    /// What is ordered: present exactly in a model with materials.
    ///
    /// ```
    /// fn product(order: &taktsim_model::Order) -> Option<&str> {
    ///     order.product().map(|product| product.id())
    /// }
    /// ```
    #[must_use]
    pub const fn product(&self) -> Option<&ComponentRef> {
        self.product.as_ref()
    }

    /// The variant of its parts, if it names one.
    ///
    /// ```
    /// fn variant(order: &taktsim_model::Order) -> Option<&str> {
    ///     order.variant().map(|variant| variant.id())
    /// }
    /// ```
    #[must_use]
    pub const fn variant(&self) -> Option<&ComponentRef> {
        self.variant.as_ref()
    }

    /// How many are ordered, 1 to 4,294,967,295.
    ///
    /// ```
    /// fn quantity(order: &taktsim_model::Order) -> u64 {
    ///     order.quantity().get()
    /// }
    /// ```
    #[must_use]
    pub const fn quantity(&self) -> Count {
        self.quantity
    }

    /// The date before which none of its parts is released.
    ///
    /// ```
    /// fn release(order: &taktsim_model::Order) -> String {
    ///     order.release().to_string()
    /// }
    /// ```
    #[must_use]
    pub const fn release(&self) -> OrderDate {
        self.release
    }

    /// The date by which it is to be complete.
    ///
    /// ```
    /// fn due(order: &taktsim_model::Order) -> String {
    ///     order.due().to_string()
    /// }
    /// ```
    #[must_use]
    pub const fn due(&self) -> OrderDate {
        self.due
    }

    /// The priority of its parts, 0 where none is written.
    ///
    /// ```
    /// fn urgent(order: &taktsim_model::Order) -> bool {
    ///     order.priority() > 0
    /// }
    /// ```
    #[must_use]
    pub const fn priority(&self) -> u8 {
        self.priority
    }

    /// The path of one of its keys, `orders[i].<key>`.
    ///
    /// ```
    /// fn path(order: &taktsim_model::Order) -> String {
    ///     order.key_path("quantity").to_string()
    /// }
    /// ```
    #[must_use]
    pub fn key_path(&self, key: &str) -> FieldPath {
        let mut segments = self.id.path().segments().to_vec();
        segments.pop();
        segments.push(Segment::Key(key.to_owned()));
        FieldPath::from(segments)
    }
}

impl Encode for Order {
    /// `{id, product?, variant?, quantity, release, due, priority?}`; a priority of 0 is
    /// the default and left out.
    fn encode(&self) -> Json {
        let priority = (self.priority > 0).then(|| u64::from(self.priority));
        Json::object([])
            .with("id", &self.id)
            .with_optional("product", self.product.as_ref())
            .with_optional("variant", self.variant.as_ref())
            .with("quantity", &self.quantity)
            .with("release", &self.release)
            .with("due", &self.due)
            .with_optional("priority", priority.as_ref())
    }
}

impl Record for Order {
    const EXPECTED: &'static str = "an order: a mapping with `id`, `quantity`, `release` and `due`";
    const EXAMPLE: &'static str =
        "{id: W10-1, quantity: 40 parts, release: \"2026-03-02\", due: \"2026-03-03T14:00\"}";
    const SCHEMA_NAME: Option<&'static str> = Some("Order");
    const DESCRIPTION: Option<&'static str> = Some(
        "How many of what is ordered, from when it may start and when it is due. Exactly that \
         many are released; a scrapped one is not replaced.",
    );

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let dates = ["release", "due"].map(|key| fields.place_of(key));
        let id = fields.required::<OrderId>("id");
        let product = fields.optional::<ComponentRef>("product");
        let variant = fields.optional::<ComponentRef>("variant");
        let quantity = fields.required::<Ordered>("quantity");
        let release = fields.required::<OrderDate>("release");
        let due = fields.required::<OrderDate>("due");
        let priority = fields.optional::<Priority>("priority");
        fields.describe_key(
            "product",
            "What is ordered: a product, or a material that a Source with `releases: orders` \
             gives. Needed in a model with `materials` or `products`, and only there.",
        );
        fields.describe_key(
            "variant",
            "The variant of its parts. Default: the variant `default`.",
        );
        fields.describe_key(
            "release",
            "The local date before which none of it is released, `YYYY-MM-DD` for the start of \
             the day or `YYYY-MM-DDTHH:MM`.",
        );
        fields.describe_key(
            "due",
            "The local date by which it is to be complete, `YYYY-MM-DD` for the end of the day \
             or `YYYY-MM-DDTHH:MM`. Not before `release`.",
        );
        let [Some(release_place), Some(due_place)] = dates else {
            return None;
        };
        Some(Self {
            id: id?.0,
            product: product?,
            variant: variant?,
            quantity: quantity?.0,
            release: release?,
            due: due?,
            priority: priority?.unwrap_or_default().0,
            dates: [release_place, due_place],
        })
    }
}

/// A list of orders: at least one, at most [`MAX_ORDERS`], each id once.
fn decode_list(node: &Node, cx: &mut Decoder) -> Option<Vec<Order>> {
    let orders = Vec::<Order>::decode(node, cx)?;
    if orders.is_empty() {
        let kind = LoadErrorKind::TooFew {
            what: "`orders`",
            min: 1,
            found: 0,
            example: LIST_EXAMPLE,
        };
        cx.error(node.start(), kind);
        return None;
    }
    if orders.len() > MAX_ORDERS {
        cx.not_allowed(
            node,
            format!("{} orders", orders.len()),
            "at most 65535 orders",
            "a list for a shorter time",
        );
        return None;
    }
    let mut seen: BTreeMap<String, &Order> = BTreeMap::new();
    let mut ok = true;
    for (i, order) in orders.iter().enumerate() {
        let id = &order.id;
        if let Some(first) = seen.get(&id.id().to_ascii_lowercase()) {
            let kind = LoadErrorKind::NotAllowed {
                found: format!(
                    "the id `{}`, after `{}` at {}",
                    id.id(),
                    first.id.id(),
                    first.id.place()
                ),
                allowed: "each order's id once, ignoring case".to_owned(),
                example: format!("{}-2", id.id()),
            };
            cx.within(Segment::Index(i), |cx| {
                cx.within(Segment::Key("id".to_owned()), |cx| {
                    cx.error(id.place().location(), kind);
                });
            });
            ok = false;
        } else {
            seen.insert(id.id().to_ascii_lowercase(), order);
        }
    }
    ok.then_some(orders)
}

/// The file an order list is read from.
#[derive(Debug, Clone)]
pub(crate) struct OrderFile {
    pub(crate) path: String,
    /// The hash it must have, and where that is written.
    pub(crate) sha256: Option<(String, Place)>,
    /// Where `from` is written.
    pub(crate) place: Place,
    pub(crate) field: FieldPath,
    /// The path of the section.
    pub(crate) section: FieldPath,
}

/// `from`: a path of the rules of `include:`, to a CSV file.
struct CsvPath(String);

impl Decode for CsvPath {
    const EXPECTED: &'static str = "a relative path to a .csv file";
    const EXAMPLE: &'static str = "orders/week-10.csv";

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        let path = crate::decode::text(node, cx, Self::EXAMPLE)?;
        let problem = match check_file_name(&path) {
            Err(problem) => problem.to_string(),
            Ok(()) if path.to_ascii_lowercase().ends_with(".csv") => return Some(Self(path)),
            Ok(()) => "it does not end in `.csv`".to_owned(),
        };
        cx.not_allowed(
            node,
            format!("the path `{path}`"),
            format!(
                "a path relative to the model file, with `/`, in its directory or below, to a \
                 .csv file; {problem}"
            ),
            Self::EXAMPLE,
        );
        None
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([
            ("type", Json::from("string")),
            (
                "description",
                Json::from(
                    "A path relative to the model file, with `/` separators, in its directory or \
                     below, to a CSV file with commas, whose first line names the columns: `id`, \
                     `quantity`, `release` and `due`, and any of `product`, `variant` and \
                     `priority`. A whole number in `quantity` counts parts.",
                ),
            ),
            (
                "pattern",
                Json::from(format!(
                    r"^(?:{0}/)*[A-Za-z0-9._-]*\.[Cc][Ss][Vv]$",
                    crate::include::SEGMENT
                )),
            ),
            ("examples", Json::Array(vec![Json::from(Self::EXAMPLE)])),
        ])
    }
}

impl Record for OrderFile {
    const EXPECTED: &'static str = Orders::EXPECTED;
    const EXAMPLE: &'static str = "{from: orders/week-10.csv}";

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let place = fields.entry("from").map(|entry| {
            Place::new(
                fields.decoder().file().map(str::to_owned),
                entry.value().start(),
            )
        });
        let pinned = fields.entry("sha256").map(|entry| {
            Place::new(
                fields.decoder().file().map(str::to_owned),
                entry.value().start(),
            )
        });
        let section = fields.decoder().path().clone();
        let path = fields.required::<CsvPath>("from");
        let sha256 = fields.optional::<Sha256>("sha256");
        Some(Self {
            path: path?.0,
            sha256: sha256?.map(|hash| hash.0).zip(pinned),
            place: place?,
            field: section.child(Segment::Key("from".to_owned())),
            section,
        })
    }
}

/// The `orders` section as written: a list, or the file that holds it.
#[derive(Debug, Clone)]
pub(crate) enum Orders {
    /// The list, in the order written; empty where there is no section.
    List(Vec<Order>),
    /// The file to read it from.
    File(OrderFile),
}

impl Decode for Orders {
    const EXPECTED: &'static str = "a list of orders, or a mapping with `from`, a CSV file";
    const EXAMPLE: &'static str = "{from: orders/week-10.csv}";
    const SCHEMA_NAME: Option<&'static str> = Some("Orders");

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        match node.value() {
            Value::List(_) => decode_list(node, cx).map(Self::List),
            Value::Map(_) => OrderFile::decode(node, cx).map(Self::File),
            Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Str(_) => {
                cx.wrong_type::<Self>(node);
                None
            }
        }
    }

    fn schema(schemas: &mut Schemas) -> Json {
        let list = Json::object([
            ("type", Json::from("array")),
            ("items", schemas.of::<Order>()),
            ("minItems", Json::from(1)),
        ]);
        Json::object([
            (
                "description",
                Json::from(
                    "What is ordered, released by a Source with `releases: orders`: by release \
                     date, then in the order of this list. At most 65,535. Needs \
                     `experiment.start`, and a terminating experiment.",
                ),
            ),
            ("oneOf", Json::Array(vec![list, schemas.of::<OrderFile>()])),
        ])
    }
}

/// Reads the list in `text`, the CSV file named by the decoder, with every error at its
/// line and column.
pub(crate) fn read_csv(text: &str, cx: &mut Decoder) -> Option<Vec<Order>> {
    cx.within(Segment::Key(SECTION.to_owned()), |cx| {
        let rows = csv_rows(text, cx)?;
        let node = csv_node(&rows, cx)?;
        decode_list(&node, cx)
    })
}

/// The list in the CSV file `text` as the section a model would hold, `orders: [...]`, so
/// that what an error offers can be tried in it; `None` if it is no table of orders.
pub(crate) fn csv_tree(text: &str) -> Option<Node> {
    let mut cx = Decoder::new(None);
    let rows = csv_rows(text, &mut cx)?;
    let list = csv_node(&rows, &mut cx)?;
    let at = Location::new(1, 1);
    let entry = Entry::new(SECTION.to_owned(), at, list);
    Some(Node::new(Value::Map(vec![entry]), at, at))
}

/// Reads the list in a tree of [`csv_tree`].
pub(crate) fn read_tree(root: &Node, cx: &mut Decoder) -> Option<Vec<Order>> {
    let list = match root.value() {
        Value::Map(entries) => entries.iter().find(|entry| entry.key() == SECTION),
        Value::Null
        | Value::Bool(_)
        | Value::Int(_)
        | Value::Float(_)
        | Value::Str(_)
        | Value::List(_) => None,
    };
    cx.within(Segment::Key(SECTION.to_owned()), |cx| {
        let Some(list) = list else {
            // A change tried took the list away, which no file of orders can.
            let kind = LoadErrorKind::MissingField {
                field: SECTION,
                expected: "a line per order",
                example: LIST_EXAMPLE,
            };
            cx.error(root.start(), kind);
            return None;
        };
        decode_list(list.value(), cx)
    })
}

/// A cell of a CSV file: its text, and where it starts and ends.
#[derive(Debug, PartialEq)]
struct Cell {
    text: String,
    start: Location,
    end: Location,
}

/// The characters of a text with their places.
struct Reader<'t> {
    rest: std::iter::Peekable<std::str::Chars<'t>>,
    line: usize,
    column: usize,
}

impl Reader<'_> {
    const fn at(&self) -> Location {
        Location::new(self.line, self.column)
    }

    /// The next character; a line break of either kind is `\n`.
    fn next(&mut self) -> Option<char> {
        let mut c = self.rest.next()?;
        if c == '\r' && self.rest.next_if_eq(&'\n').is_some() {
            c = '\n';
        }
        if c == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(c)
    }
}

/// How a cell ended.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CellEnd {
    Comma,
    Line,
    File,
}

/// The rows of a CSV file (RFC 4180), without its empty lines.
fn csv_rows(text: &str, cx: &mut Decoder) -> Option<Vec<Vec<Cell>>> {
    // A byte order mark is what spreadsheets put before UTF-8.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut reader = Reader {
        rest: text.chars().peekable(),
        line: 1,
        column: 1,
    };
    let mut rows = Vec::new();
    let mut row: Vec<Cell> = Vec::new();
    loop {
        let (cell, end) = csv_cell(&mut reader, cx)?;
        row.push(cell);
        if end == CellEnd::Comma {
            continue;
        }
        let full = std::mem::take(&mut row);
        let empty = full.len() == 1 && full[0].start == full[0].end;
        if !empty {
            rows.push(full);
        }
        if end == CellEnd::File {
            return Some(rows);
        }
    }
}

/// One cell, up to and including what ends it.
fn csv_cell(reader: &mut Reader<'_>, cx: &mut Decoder) -> Option<(Cell, CellEnd)> {
    let start = reader.at();
    let mut text = String::new();
    let mut quoted = false;
    if reader.rest.peek() == Some(&'"') {
        quoted = true;
        reader.next();
        loop {
            match reader.next() {
                Some('"') if reader.rest.peek() == Some(&'"') => {
                    reader.next();
                    text.push('"');
                }
                Some('"') => break,
                Some(c) => text.push(c),
                None => {
                    broken_csv(
                        cx,
                        start,
                        "a quoted cell that does not end",
                        "a closing `\"`",
                    );
                    return None;
                }
            }
        }
    }
    loop {
        let end = reader.at();
        let closed = match reader.next() {
            None => CellEnd::File,
            Some('\n') => CellEnd::Line,
            Some(',') => CellEnd::Comma,
            Some(c) if quoted || c == '"' => {
                broken_csv(
                    cx,
                    end,
                    &format!("{c:?} beside a quoted cell"),
                    "quotes around the whole cell, and `\"\"` for a quote inside it",
                );
                return None;
            }
            Some(c) => {
                text.push(c);
                continue;
            }
        };
        return Some((Cell { text, start, end }, closed));
    }
}

/// The least a file holds.
const CSV_EXAMPLE: &str = "id,quantity,release,due\nW10-1,40,2026-03-02,2026-03-03T14:00";

fn broken_csv(cx: &mut Decoder, at: Location, found: &str, allowed: &str) {
    let kind = LoadErrorKind::NotAllowed {
        found: found.to_owned(),
        allowed: allowed.to_owned(),
        example: "W10-1,40,2026-03-02,2026-03-03T14:00".to_owned(),
    };
    cx.error(at, kind);
}

/// The rows as the list of mappings the model file would hold: the header gives the keys,
/// an empty cell is an absent key.
fn csv_node(rows: &[Vec<Cell>], cx: &mut Decoder) -> Option<Node> {
    let origin = Location::new(1, 1);
    let Some((header, rows)) = rows.split_first() else {
        broken_csv(
            cx,
            origin,
            "an empty file",
            "a first line that names the columns, `id,quantity,release,due`, then a line per order",
        );
        return None;
    };
    if !check_header(header, cx) {
        return None;
    }
    let mut items = Vec::with_capacity(rows.len());
    let mut ok = true;
    if rows.is_empty() {
        let kind = LoadErrorKind::NotAllowed {
            found: "a first line without an order after it".to_owned(),
            allowed: "a line per order after the first line".to_owned(),
            example: CSV_EXAMPLE.to_owned(),
        };
        cx.error(origin, kind);
        return None;
    }
    for (i, row) in rows.iter().enumerate() {
        let (start, end) = (row[0].start, row[row.len() - 1].end);
        if row.len() != header.len() {
            cx.within(Segment::Index(i), |cx| {
                broken_csv(
                    cx,
                    start,
                    &format!("a line of {} cells", row.len()),
                    &format!("{} cells, one for each column", header.len()),
                );
            });
            ok = false;
            continue;
        }
        let entries = header
            .iter()
            .zip(row)
            .filter(|(_, cell)| !cell.text.is_empty())
            .map(|(name, cell)| {
                let value = Node::new(csv_value(&name.text, &cell.text), cell.start, cell.end);
                Entry::new(name.text.clone(), cell.start, value)
            })
            .collect();
        items.push(Node::new(Value::Map(entries), start, end));
    }
    ok.then(|| Node::new(Value::List(items), origin, origin))
}

/// The columns: each a key of an order, once, and the required ones all there.
fn check_header(header: &[Cell], cx: &mut Decoder) -> bool {
    if let [only] = header
        && only.text.contains([';', '\t'])
    {
        broken_csv(
            cx,
            only.start,
            "columns separated by another character than a comma",
            "columns separated by `,`",
        );
        return false;
    }
    let mut ok = true;
    let mut seen: BTreeMap<&str, Location> = BTreeMap::new();
    for cell in header {
        let name = cell.text.as_str();
        let kind = if !KEYS.contains(&name) {
            LoadErrorKind::UnknownField {
                field: name.to_owned(),
                allowed: KEYS.map(str::to_owned).to_vec(),
                suggestion: suggest(name, KEYS),
            }
        } else if let Some(first) = seen.insert(name, cell.start) {
            LoadErrorKind::DuplicateKey {
                key: name.to_owned(),
                first,
            }
        } else {
            continue;
        };
        ok = false;
        cx.within(Segment::Key(name.to_owned()), |cx| {
            cx.error(cell.start, kind);
        });
    }
    if !ok {
        return false;
    }
    for field in REQUIRED {
        if !seen.contains_key(field) {
            let kind = LoadErrorKind::MissingField {
                field,
                expected: "a column of the file, named in its first line",
                example: "id,quantity,release,due",
            };
            cx.within(Segment::Key(field.to_owned()), |cx| {
                cx.error(header[0].start, kind);
            });
            ok = false;
        }
    }
    ok
}

/// A cell's value: text, but a whole number of parts in `quantity`, and a number in
/// `priority`.
fn csv_value(column: &str, text: &str) -> Value {
    let whole = text.bytes().all(|b| b.is_ascii_digit());
    match column {
        "quantity" if whole => Value::Str(format!("{text} parts")),
        "priority" if whole => match text.parse() {
            Ok(number) => Value::Int(number),
            Err(_) => Value::Str(text.to_owned()),
        },
        _ => Value::Str(text.to_owned()),
    }
}

/// What the list needs of the rest of the document: a terminating experiment with a
/// start, dates a timestamp holds, `due` not before `release`, and a `product` exactly
/// where there are `materials`, which it names.
pub(crate) fn check(
    orders: &[Order],
    experiment: &Experiment,
    main: &Place,
    materials: &[&str],
) -> Vec<Broken> {
    let Some(first) = orders.first() else {
        return Vec::new();
    };
    // At the list that needs it, unless that is in a file of its own.
    let listed = first.id.place();
    let main = if listed.file() == main.file() {
        listed
    } else {
        main
    };
    let mut broken = Vec::new();
    let key = |key: &str| {
        FieldPath::from(vec![
            Segment::Key("experiment".to_owned()),
            Segment::Key(key.to_owned()),
        ])
    };
    if experiment.kind() != ExperimentKind::Terminating {
        let kind = LoadErrorKind::NotAllowed {
            found: format!("orders in a {} experiment", experiment.kind().as_str()),
            allowed: "`orders` in a terminating experiment: a list has a beginning and an end"
                .to_owned(),
            example: "terminating".to_owned(),
        };
        broken.push((main.clone(), key("type"), kind));
    }
    if let Some(local) = experiment.local_time() {
        for order in orders {
            broken.extend(check_dates(order, &local));
        }
    } else {
        let kind = LoadErrorKind::MissingField {
            field: "start",
            expected: "the instant simulation time zero stands for, which the dates of the \
                       orders are counted from",
            example: "start: \"2026-03-02T06:00:00+01:00\"",
        };
        broken.push((main.clone(), key("start"), kind));
    }
    // One error for the whole list where it lacks products, not one per line.
    let lacking = orders.iter().find(|order| order.product.is_none());
    if materials.is_empty() {
        if let Some(product) = orders.iter().find_map(Order::product) {
            let kind = LoadErrorKind::NotAllowed {
                found: format!("the product `{}`", product.id()),
                allowed: "no `product` in a model without `materials` and `products`: every \
                          part is the same kind of thing"
                    .to_owned(),
                example: format!("{{id: {}, quantity: {}}}", first.id, first.quantity),
            };
            broken.push((product.place().clone(), product.path().clone(), kind));
        }
    } else if let Some(order) = lacking {
        let kind = LoadErrorKind::MissingField {
            field: "product",
            expected: "what is ordered, in every order of a model with `materials` or `products`",
            example: "product: frame-assembly",
        };
        broken.push((order.id.place().clone(), order.key_path("product"), kind));
    }
    if !materials.is_empty() {
        for product in orders.iter().filter_map(Order::product) {
            if !materials.contains(&product.id()) {
                let kind = LoadErrorKind::UnknownValue {
                    what: "product",
                    found: product.id().to_owned(),
                    allowed: materials.iter().map(|id| (*id).to_owned()).collect(),
                    suggestion: suggest(product.id(), materials.iter().copied()),
                };
                broken.push((product.place().clone(), product.path().clone(), kind));
            }
        }
    }
    broken
}

fn check_dates(order: &Order, local: &LocalTime) -> Option<Broken> {
    let (release, due) = (order.release.as_release(local), order.due.as_due(local));
    let holds = |at: Timestamp| at.as_unix_nanos() > i64::MIN && at.as_unix_nanos() < i64::MAX;
    for (key, date, at, place) in [
        ("release", order.release, release, &order.dates[0]),
        ("due", order.due, due, &order.dates[1]),
    ] {
        if !holds(at) {
            let kind = LoadErrorKind::NotAllowed {
                found: format!("`{date}`"),
                allowed: "a date from 1677-09-22 to 2262-04-10".to_owned(),
                example: "\"2026-03-03\"".to_owned(),
            };
            return Some((place.clone(), order.key_path(key), kind));
        }
    }
    // A day as a due date is its end, which is the start of the next day: the 2nd is still
    // before the 3rd.
    let before = due < release || order.due.day < order.release.day;
    before.then(|| {
        let kind = LoadErrorKind::NotAllowed {
            found: format!(
                "order `{}` due `{}`, before its release `{}`",
                order.id, order.due, order.release
            ),
            allowed: "a due date that is not before `release`".to_owned(),
            example: format!("\"{}\"", order.release.day.next()),
        };
        (order.dates[1].clone(), order.key_path("due"), kind)
    })
}

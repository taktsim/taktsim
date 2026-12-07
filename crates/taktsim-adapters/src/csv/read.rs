//! CSV import into the observation table.

use std::fmt;
use std::io::{self, BufRead};
use std::num::NonZeroUsize;

use super::record::{Next, Record, RecordReader, Syntax};
use crate::observation::{
    Implausibility, Measurement, NaiveTimestamps, Name, NameError, ObservationTable, SourceOffset,
    TableBuilder, Timestamp, TimestampError, Unit, UnknownUnit, ValueError, parse_value,
    validate_name,
};

/// What a header accepts, for header errors.
const HEADER_ALLOWED: &str = "a first row naming exactly the columns timestamp, entity, signal, value and unit, \
     each once, in any order, separated by `,`";
const HEADER_EXAMPLE: &str = "timestamp,entity,signal,value,unit";
const ROW_ALLOWED: &str = "one field for each column of the header";
const LENGTH_ALLOWED: &str = "rows no longer than `ReadOptions::max_row_bytes` (default 65536 bytes), \
     with every quoted field closed";
const ROW_EXAMPLE: &str = "2026-03-02T06:00:00+01:00,M1,good_count,1520,parts";
const QUOTING_ALLOWED: &str = "an unquoted field without `\"`, or a field enclosed in `\"` with each inner `\"` doubled (RFC 4180)";
const QUOTING_EXAMPLE: &str = "\"Press \"\"A\"\", left\"";
/// Longest `found` text kept in an error, in characters.
const FOUND_LIMIT: usize = 100;

/// A column of the observation CSV.
///
/// ```
/// use taktsim_adapters::csv::Column;
///
/// let names: Vec<&str> = Column::ALL.iter().map(|c| c.name()).collect();
/// assert_eq!(names, ["timestamp", "entity", "signal", "value", "unit"]);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Column {
    /// `timestamp`: RFC 3339 with a UTC offset.
    Timestamp,
    /// `entity`: what was observed, e.g. a machine.
    Entity,
    /// `signal`: which of its signals.
    Signal,
    /// `value`: the number; empty if missing.
    Value,
    /// `unit`: the unit of the value.
    Unit,
}

impl Column {
    /// The five columns, in the order the writer uses.
    ///
    /// ```
    /// use taktsim_adapters::csv::Column;
    ///
    /// assert_eq!(Column::ALL.len(), 5);
    /// ```
    pub const ALL: [Self; 5] = [
        Self::Timestamp,
        Self::Entity,
        Self::Signal,
        Self::Value,
        Self::Unit,
    ];

    /// The column's name in the header.
    ///
    /// ```
    /// use taktsim_adapters::csv::Column;
    ///
    /// assert_eq!(Column::Signal.name(), "signal");
    /// ```
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Timestamp => "timestamp",
            Self::Entity => "entity",
            Self::Signal => "signal",
            Self::Value => "value",
            Self::Unit => "unit",
        }
    }

    /// What a field of this column may contain.
    ///
    /// ```
    /// use taktsim_adapters::csv::Column;
    ///
    /// assert!(Column::Unit.allowed().contains("parts/h"));
    /// ```
    #[must_use]
    pub const fn allowed(self) -> &'static str {
        match self {
            Self::Timestamp => TimestampError::ALLOWED,
            Self::Entity | Self::Signal => NameError::ALLOWED,
            Self::Value => ValueError::ALLOWED,
            Self::Unit => UnknownUnit::ALLOWED,
        }
    }

    /// One valid field of this column.
    ///
    /// ```
    /// use taktsim_adapters::csv::Column;
    ///
    /// assert_eq!(Column::Timestamp.example(), "2026-03-02T06:00:00+01:00");
    /// ```
    #[must_use]
    pub const fn example(self) -> &'static str {
        match self {
            Self::Timestamp => TimestampError::EXAMPLE,
            Self::Entity => NameError::EXAMPLE,
            Self::Signal => "good_count",
            Self::Value => ValueError::EXAMPLE,
            Self::Unit => UnknownUnit::EXAMPLE,
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|column| column.name() == name)
    }
}
/// Which field of a row an error is about.
///
/// ```
/// use taktsim_adapters::csv::{Column, FieldRef};
///
/// assert_ne!(FieldRef::Column(Column::Value), FieldRef::Position(4));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldRef {
    /// A field of one of the five columns.
    Column(Column),
    /// A field that is not one of them, by its 1-based position in the row:
    /// a header field, or a field beyond the last column.
    Position(usize),
    /// The row as a whole.
    Row,
}

/// What is wrong with a field, a row or the header of an observation CSV.
///
/// ```
/// use taktsim_adapters::csv::Problem;
/// use taktsim_adapters::observation::UnknownUnit;
///
/// assert_eq!(Problem::from(UnknownUnit).to_string(), "unknown unit");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Problem {
    /// The input is empty or has only blank lines.
    #[error("the input has no header row")]
    MissingHeader,
    /// The header is one field containing another separator, as written
    /// by spreadsheets in some locales.
    #[error("the header is one field containing `{delimiter}`; columns must be separated by `,`")]
    Delimiter {
        /// The separator found, e.g. `;`.
        delimiter: char,
    },
    /// A header field that is not one of the five columns.
    #[error("unknown column")]
    UnknownColumn,
    /// A column named twice in the header.
    #[error("the column appears more than once in the header")]
    DuplicateColumn,
    /// A column the header does not name.
    #[error("the column is missing from the header")]
    MissingColumn,
    /// A row with more or fewer fields than the header has columns.
    #[error("the row has {fields} fields, but the header has {columns}")]
    FieldCount {
        /// Fields in the row.
        fields: usize,
        /// Columns in the header.
        columns: usize,
    },
    /// A row longer than [`ReadOptions::max_row_bytes`]. Reading stops
    /// there.
    #[error(
        "the row is longer than {limit} bytes; a quote that is never closed makes the rest of \
         the input one row"
    )]
    RowTooLong {
        /// The limit, in bytes as written, line breaks included.
        limit: usize,
    },
    /// A `"` inside an unquoted field.
    #[error("a `\"` inside an unquoted field")]
    StrayQuote,
    /// Text after the closing `"` of a quoted field, e.g. `"3"4`.
    #[error("text after the closing `\"` of a quoted field")]
    TextAfterQuote,
    /// The input ends inside a quoted field.
    #[error("a quoted field is not closed before the end of the input")]
    UnterminatedQuote,
    /// The field is not valid UTF-8.
    #[error("the field is not valid UTF-8; save the file as UTF-8")]
    InvalidUtf8,
    /// The field starts or ends with whitespace.
    #[error("the field starts or ends with whitespace")]
    Whitespace,
    /// A `timestamp` field that is not a valid timestamp.
    #[error(transparent)]
    Timestamp(#[from] TimestampError),
    /// An `entity` or `signal` field that is not a valid name.
    #[error(transparent)]
    Name(#[from] NameError),
    /// A `value` field that is not a finite number.
    #[error(transparent)]
    Value(#[from] ValueError),
    /// A `unit` field that is not a known unit.
    #[error(transparent)]
    Unit(#[from] UnknownUnit),
}

fn syntax_problem(syntax: Syntax) -> Problem {
    match syntax {
        Syntax::Stray => Problem::StrayQuote,
        Syntax::TextAfterClosing => Problem::TextAfterQuote,
        Syntax::Unclosed => Problem::UnterminatedQuote,
    }
}

/// One problem in an observation CSV: where (row and field), what was
/// found, what is wrong, what is allowed and one valid example (spec §5).
///
/// Rows are 1-based line numbers of the input. The header is the first
/// line that is not blank, normally row 1. Rows are also the record
/// numbers, since no valid field can contain a line break; blank lines are
/// skipped but still counted, so the row is the line an editor shows.
///
/// ```
/// use taktsim_adapters::csv::{Column, FieldRef, Problem, ReadError, ReadOptions, read_observations};
///
/// let csv = "timestamp,entity,signal,value,unit\n2026-03-02T06:00:00+01:00,M1,good_count,12,pcs\n";
/// let Err(ReadError::Invalid { errors, .. }) = read_observations(csv.as_bytes(), &ReadOptions::default()) else {
///     unreachable!()
/// };
/// let error = &errors[0];
/// assert_eq!((error.row, error.field), (2, FieldRef::Column(Column::Unit)));
/// assert_eq!(error.found, "pcs");
/// assert_eq!(error.example(), "parts");
/// assert_eq!(
///     error.to_string(),
///     "row 2, column `unit`: unknown unit; found `pcs`; allowed: ms, s, min, h, d, parts, \
///      parts/s, parts/min, parts/h, %, 1 (dimensionless), case-sensitive; example: parts"
/// );
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FieldError {
    /// The 1-based row (line) of the input.
    pub row: u64,
    /// The field in the row.
    pub field: FieldRef,
    /// The text found, cut after 100 characters, with control and invisible
    /// characters and `\` escaped as in Rust (`\n`, `\u{1b}`, `\u{feff}`,
    /// `\\`), invalid UTF-8 replaced by `�`; empty if there was none. A
    /// header problem shows the header as written.
    pub found: String,
    /// What is wrong.
    pub problem: Problem,
}

/// What kind of thing an error is about, for [`FieldError::allowed`] and
/// [`FieldError::example`].
enum Subject {
    Header,
    Row,
    RowLength,
    Quoting,
    Field(Column),
}

impl FieldError {
    fn subject(&self) -> Subject {
        match self.problem {
            Problem::MissingHeader
            | Problem::Delimiter { .. }
            | Problem::UnknownColumn
            | Problem::DuplicateColumn
            | Problem::MissingColumn => Subject::Header,
            Problem::FieldCount { .. } => Subject::Row,
            Problem::RowTooLong { .. } => Subject::RowLength,
            Problem::StrayQuote | Problem::TextAfterQuote | Problem::UnterminatedQuote => {
                Subject::Quoting
            }
            Problem::InvalidUtf8
            | Problem::Whitespace
            | Problem::Timestamp(_)
            | Problem::Name(_)
            | Problem::Value(_)
            | Problem::Unit(_) => match self.field {
                FieldRef::Column(column) => Subject::Field(column),
                // Only header fields are not one of the columns.
                FieldRef::Position(_) | FieldRef::Row => Subject::Header,
            },
        }
    }

    /// What the field, row or header may contain.
    ///
    /// ```
    /// use taktsim_adapters::csv::{ReadError, ReadOptions, read_observations};
    ///
    /// let Err(ReadError::Invalid { errors, .. }) = read_observations(&b""[..], &ReadOptions::default()) else {
    ///     unreachable!()
    /// };
    /// assert!(errors[0].allowed().contains("timestamp, entity, signal, value and unit"));
    /// ```
    #[must_use]
    pub fn allowed(&self) -> &'static str {
        match self.subject() {
            Subject::Header => HEADER_ALLOWED,
            Subject::Row => ROW_ALLOWED,
            Subject::RowLength => LENGTH_ALLOWED,
            Subject::Quoting => QUOTING_ALLOWED,
            Subject::Field(column) => column.allowed(),
        }
    }

    /// One valid field, row or header.
    ///
    /// ```
    /// use taktsim_adapters::csv::{ReadError, ReadOptions, read_observations};
    ///
    /// let Err(ReadError::Invalid { errors, .. }) = read_observations(&b""[..], &ReadOptions::default()) else {
    ///     unreachable!()
    /// };
    /// assert_eq!(errors[0].example(), "timestamp,entity,signal,value,unit");
    /// ```
    #[must_use]
    pub fn example(&self) -> &'static str {
        match self.subject() {
            Subject::Header => HEADER_EXAMPLE,
            Subject::Row | Subject::RowLength => ROW_EXAMPLE,
            Subject::Quoting => QUOTING_EXAMPLE,
            Subject::Field(column) => column.example(),
        }
    }
}

impl fmt::Display for FieldError {
    /// `row R, column `C`: problem; found `F`; allowed: …; example: …`, on
    /// one line.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "row {}", self.row)?;
        match self.field {
            FieldRef::Column(column) => write!(f, ", column `{}`", column.name())?,
            FieldRef::Position(position) => write!(f, ", field {position}")?,
            FieldRef::Row => {}
        }
        write!(f, ": {}; found ", self.problem)?;
        if self.found.is_empty() {
            f.write_str("nothing")?;
        } else {
            write!(f, "`{}`", self.found)?;
        }
        write!(
            f,
            "; allowed: {}; example: {}",
            self.allowed(),
            self.example()
        )
    }
}

impl std::error::Error for FieldError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.problem)
    }
}

/// Why an observation CSV could not be read.
///
/// ```
/// use taktsim_adapters::csv::{ReadError, ReadOptions, Stopped, read_observations};
///
/// let err = read_observations(&b"timestamp,entity\n"[..], &ReadOptions::default()).unwrap_err();
/// assert!(matches!(err, ReadError::Invalid { stopped: Some(Stopped::InvalidHeader), .. }));
/// let text = err.to_string();
/// assert!(text.starts_with("3 errors in the observation CSV:\n"));
/// assert!(text.contains("row 1, column `signal`: the column is missing from the header"));
/// ```
#[derive(Debug)]
#[non_exhaustive]
pub enum ReadError {
    /// The input could not be read.
    Io(io::Error),
    /// The CSV has problems; nothing was imported.
    Invalid {
        /// Every problem found, in row order, up to
        /// [`ReadOptions::max_errors`].
        errors: Vec<FieldError>,
        /// Why reading stopped before the end, if it did: then rows after
        /// the last error were not checked.
        stopped: Option<Stopped>,
    },
}

/// Why reading an invalid CSV stopped before the end of the input.
///
/// ```
/// use taktsim_adapters::csv::Stopped;
///
/// assert_eq!(
///     Stopped::UnclosedQuote.to_string(),
///     "a quoted field is not closed, so the rest of the input could not be split into rows"
/// );
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Stopped {
    /// The header is invalid, so no data row was checked.
    #[error("the header is invalid, so no data row was checked")]
    InvalidHeader,
    /// [`ReadOptions::max_errors`] errors were found.
    #[error("stopped at the error limit; the rest of the input was not checked")]
    ErrorLimit,
    /// A quoted field is never closed, so everything after its quote is one
    /// field.
    #[error("a quoted field is not closed, so the rest of the input could not be split into rows")]
    UnclosedQuote,
    /// A row is longer than [`ReadOptions::max_row_bytes`].
    #[error("stopped at a row longer than the limit; the rest of the input was not checked")]
    RowTooLong,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "cannot read the observation CSV: {err}"),
            Self::Invalid { errors, stopped } => {
                let plural = if errors.len() == 1 { "" } else { "s" };
                write!(f, "{} error{plural} in the observation CSV:", errors.len())?;
                for error in errors {
                    write!(f, "\n  {error}")?;
                }
                if let Some(stopped) = stopped {
                    write!(f, "\n  ({stopped})")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Invalid { errors, .. } => errors.first().map(|e| e as _),
        }
    }
}

impl From<io::Error> for ReadError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

/// How to read an observation CSV.
///
/// ```
/// use std::num::NonZeroUsize;
///
/// use taktsim_adapters::csv::ReadOptions;
/// use taktsim_adapters::observation::{NaiveTimestamps, UtcOffset};
///
/// let mut options = ReadOptions::default();
/// options.naive_timestamps = NaiveTimestamps::AtOffset(UtcOffset::UTC);
/// options.max_errors = NonZeroUsize::MIN;
/// assert_eq!(ReadOptions::default().max_errors.get(), 100);
/// assert_eq!(ReadOptions::default().max_row_bytes.get(), 65_536);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReadOptions {
    /// Timestamps without an offset: rejected (the default), read at a
    /// declared fixed offset, or read in a local time with its offset changes.
    /// See [`NaiveTimestamps`] for when that is safe.
    pub naive_timestamps: NaiveTimestamps,
    /// Stop after this many errors (default 100).
    pub max_errors: NonZeroUsize,
    /// The longest row, in bytes as written, line breaks included (default
    /// 64 KiB; a valid row is rarely above 1 KiB). A longer row stops
    /// reading with [`Problem::RowTooLong`], so an input without line breaks
    /// or with a quote that is never closed is not read into memory whole.
    pub max_row_bytes: NonZeroUsize,
}

impl Default for ReadOptions {
    fn default() -> Self {
        Self {
            naive_timestamps: NaiveTimestamps::Reject,
            max_errors: NonZeroUsize::new(100).unwrap_or(NonZeroUsize::MIN),
            max_row_bytes: NonZeroUsize::new(64 * 1024).unwrap_or(NonZeroUsize::MIN),
        }
    }
}

/// A successful import: the table and the data-quality flags raised on the
/// way.
///
/// ```
/// use taktsim_adapters::csv::{QualityIssue, ReadOptions, read_observations};
///
/// let csv = "timestamp,entity,signal,value,unit\n\
///            2026-03-02T06:00:00Z,M1,good_count,,parts\n\
///            2026-03-02T06:01:00Z,M1,good_count,-3,parts\n";
/// let import = read_observations(csv.as_bytes(), &ReadOptions::default())?;
/// assert_eq!(import.table.len(), 1);
/// assert_eq!(import.flags.len(), 2);
/// assert_eq!((import.flags[0].row, import.flags[0].issue), (2, QualityIssue::MissingValue));
/// assert_eq!(import.flags[0].table_index, None);
/// assert_eq!(import.flags[1].table_index, Some(0));
/// assert_eq!(import.rows, [3]);
/// # Ok::<(), taktsim_adapters::csv::ReadError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Import {
    /// The observations.
    pub table: ObservationTable,
    /// Missing and implausible values, in row order. These rows are not
    /// errors: the data-quality report (v0.3) weighs them.
    pub flags: Vec<QualityFlag>,
    /// The 1-based row (line) of the input each row of [`Import::table`] came
    /// from, by its index in the table: a comparison names the rows it did not
    /// use by their lines (ADR-0036 §9).
    pub rows: Vec<u64>,
}

/// A data-quality flag on one row of the CSV (spec §8): which row, the
/// observation's timestamp, entity and signal, where it is in the table (if
/// it is), and what is flagged.
///
/// ```
/// use taktsim_adapters::csv::{ReadOptions, read_observations};
///
/// let csv = "timestamp,entity,signal,value,unit\n2026-03-02T06:00:00Z,M1,cycle_time,-4.5,s\n";
/// let import = read_observations(csv.as_bytes(), &ReadOptions::default())?;
/// let flag = &import.flags[0];
/// assert_eq!((flag.entity.as_str(), flag.signal.as_str()), ("M1", "cycle_time"));
/// assert_eq!(import.table.get(flag.table_index.unwrap()).unwrap().signal, &flag.signal);
/// assert_eq!(
///     flag.to_string(),
///     "row 2, column `value` (M1 cycle_time at 2026-03-02T06:00:00Z): implausible -4.5 s: \
///      negative, but the unit measures a quantity that cannot be"
/// );
/// # Ok::<(), taktsim_adapters::csv::ReadError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct QualityFlag {
    /// The 1-based row (line) of the input.
    pub row: u64,
    /// The row's timestamp.
    pub timestamp: Timestamp,
    /// The UTC offset the source wrote the timestamp in.
    pub source_offset: SourceOffset,
    /// The row's entity.
    pub entity: Name,
    /// The row's signal.
    pub signal: Name,
    /// The index of the row in [`Import::table`]; `None` for a missing
    /// value, whose row is not in the table.
    pub table_index: Option<usize>,
    /// What is flagged.
    pub issue: QualityIssue,
}

impl fmt::Display for QualityFlag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "row {}, column `value` ({} {} at {}): {}",
            self.row,
            visible(self.entity.as_str()),
            visible(self.signal.as_str()),
            self.timestamp.rfc3339(self.source_offset),
            self.issue
        )
    }
}

/// What a [`QualityFlag`] reports.
///
/// ```
/// use taktsim_adapters::csv::QualityIssue;
///
/// assert_eq!(QualityIssue::MissingValue.to_string(), "missing value; the row is not in the table");
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum QualityIssue {
    /// The `value` field is empty. A row needs a value, so it is not in the
    /// table; the flag keeps its row, timestamp, entity and signal.
    MissingValue,
    /// The value is implausible for its unit. The row is in the table.
    Implausible {
        /// The value and unit, as in the table.
        measurement: Measurement,
        /// Why it is implausible.
        implausibility: Implausibility,
    },
    /// A timestamp without an offset, read in a local time
    /// ([`NaiveTimestamps::Local`]), that falls in an hour a change of offset
    /// repeated: it names two instants, so the row is not in the table. The
    /// flag's timestamp is the first of them (ADR-0037 §10).
    AmbiguousLocalTime,
}

impl fmt::Display for QualityIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingValue => f.write_str("missing value; the row is not in the table"),
            Self::Implausible {
                measurement,
                implausibility,
            } => write!(f, "implausible {measurement}: {implausibility}"),
            Self::AmbiguousLocalTime => f.write_str(
                "its local time happened twice, as an offset change repeated it; the row is \
                 not in the table",
            ),
        }
    }
}

/// Reads an observation CSV into an [`ObservationTable`].
///
/// The input is UTF-8 CSV (RFC 4180, `,` between fields, `\n` or `\r\n`
/// between rows, an optional byte-order mark) whose first line that is not
/// blank is a header naming exactly the columns `timestamp`, `entity`,
/// `signal`, `value` and `unit`, in any order. Each field is read as its
/// column says:
///
/// - `timestamp`: RFC 3339 with `Z` or `±hh:mm`
///   ([`Timestamp::parse`]); without an offset only if
///   [`ReadOptions::naive_timestamps`] declares one.
/// - `entity`, `signal`: a [`Name`].
/// - `value`: a finite decimal number, or empty for a missing value.
/// - `unit`: a [`Unit`].
///
/// No field may start or end with whitespace. Every problem is collected,
/// up to [`ReadOptions::max_errors`], each with its row, field, what was
/// found, what is allowed and an example. Missing and implausible values are
/// not errors but [`QualityFlag`]s.
///
/// The input is any [`BufRead`]: a byte slice, or a file wrapped in a
/// [`BufReader`](std::io::BufReader). The function reads only from it; it
/// opens no files and no network connections, and holds at most one row of
/// [`ReadOptions::max_row_bytes`] in memory besides the table.
///
/// # Errors
///
/// [`ReadError::Io`] if `input` fails, [`ReadError::Invalid`] with every
/// problem if any field, row or the header is invalid.
///
/// ```
/// use taktsim_adapters::csv::{ReadOptions, read_observations};
///
/// let csv = "unit,value,signal,entity,timestamp\n\
///            parts,1520,good_count,M1,2026-03-02T06:00:00+01:00\n";
/// let table = read_observations(csv.as_bytes(), &ReadOptions::default())?.table;
/// let row = table.get(0).unwrap();
/// assert_eq!(row.timestamp.to_string(), "2026-03-02T05:00:00Z");
/// assert_eq!(row.measurement.value(), 1520.0);
/// # Ok::<(), taktsim_adapters::csv::ReadError>(())
/// ```
pub fn read_observations<R: BufRead>(input: R, options: &ReadOptions) -> Result<Import, ReadError> {
    let limit = options.max_errors.get();
    let max_row_bytes = options.max_row_bytes.get();
    let mut reader = RecordReader::new(input, max_row_bytes);
    let mut record = Record::default();
    let invalid = |mut errors: Vec<FieldError>, stopped| {
        errors.truncate(limit);
        ReadError::Invalid { errors, stopped }
    };
    match reader.read(&mut record)? {
        Next::Record => {}
        Next::End => {
            let missing = FieldError {
                row: 1,
                field: FieldRef::Row,
                found: String::new(),
                problem: Problem::MissingHeader,
            };
            return Err(invalid(vec![missing], None));
        }
        Next::TooLong => {
            let error = too_long(&record, max_row_bytes);
            return Err(invalid(vec![error], Some(Stopped::RowTooLong)));
        }
    }
    let columns =
        header(&record).map_err(|errors| invalid(errors, Some(Stopped::InvalidHeader)))?;
    let mut rows = Rows {
        columns,
        naive: options.naive_timestamps.clone(),
        builder: TableBuilder::default(),
        flags: Vec::new(),
        lines: Vec::new(),
        errors: Vec::new(),
    };
    let mut stopped = None;
    loop {
        match reader.read(&mut record)? {
            Next::End => break,
            Next::TooLong => {
                rows.errors.push(too_long(&record, max_row_bytes));
                stopped = Some(Stopped::RowTooLong);
                break;
            }
            Next::Record => {
                rows.add(&record);
                if record.unclosed() {
                    stopped = Some(Stopped::UnclosedQuote);
                    break;
                }
                if rows.errors.len() >= limit {
                    // Whether anything is left is checked without reading
                    // it, so no error found so far can be lost.
                    if rows.errors.len() > limit || reader.has_more() {
                        stopped = Some(Stopped::ErrorLimit);
                    }
                    break;
                }
            }
        }
    }
    if !rows.errors.is_empty() {
        return Err(invalid(rows.errors, stopped));
    }
    let (table, order) = rows.builder.finish();
    let mut flags = rows.flags;
    let lines = order
        .iter()
        .map(|&added| rows.lines.get(added).copied().unwrap_or_default())
        .collect();
    if flags.iter().any(|flag| flag.table_index.is_some()) {
        // Flags hold the order rows were added in; the table is sorted.
        let mut position = vec![0; order.len()];
        for (sorted, &added) in order.iter().enumerate() {
            position[added] = sorted;
        }
        for flag in &mut flags {
            flag.table_index = flag.table_index.map(|added| position[added]);
        }
    }
    Ok(Import {
        table,
        flags,
        rows: lines,
    })
}

fn too_long(record: &Record, limit: usize) -> FieldError {
    FieldError {
        row: record.row(),
        field: FieldRef::Row,
        found: found(record.raw()),
        problem: Problem::RowTooLong { limit },
    }
}

/// The header's column for each position, or every header problem.
fn header(record: &Record) -> Result<Vec<Column>, Vec<FieldError>> {
    let error = |field, found, problem| FieldError {
        row: record.row(),
        field,
        found,
        problem,
    };
    if let (1, Some(only)) = (record.len(), record.field(0))
        && let Some(&delimiter) = b";\t|".iter().find(|d| only.contains(d))
    {
        let problem = Problem::Delimiter {
            delimiter: char::from(delimiter),
        };
        return Err(vec![error(FieldRef::Row, found(record.raw()), problem)]);
    }
    let mut columns = Vec::with_capacity(record.len());
    let mut errors = Vec::new();
    for (index, bytes) in record.fields().enumerate() {
        let field = FieldRef::Position(index + 1);
        let parsed = match record.syntax(index) {
            Some(syntax) => Err(syntax_problem(syntax)),
            None => {
                text(bytes).and_then(|name| Column::from_name(name).ok_or(Problem::UnknownColumn))
            }
        };
        match parsed {
            Ok(column) if columns.contains(&column) => {
                errors.push(error(field, found(bytes), Problem::DuplicateColumn));
            }
            Ok(column) => columns.push(column),
            Err(problem) => errors.push(error(field, found(bytes), problem)),
        }
    }
    for column in Column::ALL {
        if !columns.contains(&column) {
            errors.push(error(
                FieldRef::Column(column),
                found(record.raw()),
                Problem::MissingColumn,
            ));
        }
    }
    if errors.is_empty() {
        Ok(columns)
    } else {
        Err(errors)
    }
}

/// A field as UTF-8 text without surrounding whitespace.
fn text(bytes: &[u8]) -> Result<&str, Problem> {
    let text = std::str::from_utf8(bytes).map_err(|_| Problem::InvalidUtf8)?;
    if text.trim() == text {
        Ok(text)
    } else {
        Err(Problem::Whitespace)
    }
}

/// Text as found, for an error message: cut after 100 characters, and
/// [`visible`].
fn found(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    match text.char_indices().nth(FOUND_LIMIT) {
        Some((cut, _)) => format!("{}…", visible(&text[..cut])),
        None => visible(&text),
    }
}

/// `text` with control and invisible characters and `\` escaped, so a
/// message is one line and shows what is there: `\\`, `\n`, `\r`, `\t`,
/// and `\u{…}` for every other control character (Unicode category Cc), the
/// format characters (Cf: byte-order mark, zero-width and bidirectional
/// marks, soft hyphen, …) and the line and paragraph separators. The set is
/// fixed here rather than taken from `str::escape_debug`, whose tables
/// change between Rust releases, so messages are the same with every
/// toolchain.
pub(crate) fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() || is_format(c) => out.extend(c.escape_unicode()),
            c => out.push(c),
        }
    }
    out
}

/// Unicode 16.0 general category Cf (format), plus U+2028 and U+2029 (Zl,
/// Zp): characters that are invisible or change how text around them is
/// shown.
fn is_format(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x2028..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    )
}

/// One parsed field.
enum Parsed<'a> {
    Timestamp(Timestamp, SourceOffset),
    Name(&'a str),
    /// `None` for an empty field: a missing value.
    Value(Option<f64>),
    Unit(Unit),
}

/// The data rows read so far.
struct Rows {
    /// The header's column at each position.
    columns: Vec<Column>,
    naive: NaiveTimestamps,
    builder: TableBuilder,
    /// Flags, with the index each row was added to the builder at.
    flags: Vec<QualityFlag>,
    /// The line of each row, in the order rows were added.
    lines: Vec<u64>,
    errors: Vec<FieldError>,
}

impl Rows {
    /// Adds one row to the table, or its problems to the errors.
    fn add(&mut self, record: &Record) {
        let row = record.row();
        let errors_before = self.errors.len();
        let (mut timestamp, mut entity, mut signal, mut value, mut unit) =
            (None, None, None, None, None);
        // A local time an offset change repeated: kept as a flag, not an error.
        let mut ambiguous = false;
        for (index, &column) in self.columns.iter().enumerate() {
            let Some(bytes) = record.field(index) else {
                break;
            };
            match parse(column, bytes, record.syntax(index), &self.naive) {
                Ok(Parsed::Timestamp(t, offset)) => timestamp = Some((t, offset)),
                Err(Problem::Timestamp(TimestampError::AmbiguousLocalTime {
                    first,
                    offset,
                    ..
                })) => {
                    timestamp = Some((first, SourceOffset::Known(offset)));
                    ambiguous = true;
                }
                Ok(Parsed::Name(name)) if column == Column::Entity => entity = Some(name),
                Ok(Parsed::Name(name)) => signal = Some(name),
                Ok(Parsed::Value(v)) => value = Some(v),
                Ok(Parsed::Unit(u)) => unit = Some(u),
                Err(problem) => self.errors.push(FieldError {
                    row,
                    field: FieldRef::Column(column),
                    found: found(bytes),
                    problem,
                }),
            }
        }
        // After the field errors, so a row's errors are in field order.
        let (fields, columns) = (record.len(), self.columns.len());
        if fields < columns {
            let field = self
                .columns
                .get(fields)
                .map_or(FieldRef::Row, |&c| FieldRef::Column(c));
            self.errors.push(FieldError {
                row,
                field,
                found: String::new(),
                problem: Problem::FieldCount { fields, columns },
            });
        } else if fields > columns {
            self.errors.push(FieldError {
                row,
                field: FieldRef::Position(columns + 1),
                found: record.field(columns).map(found).unwrap_or_default(),
                problem: Problem::FieldCount { fields, columns },
            });
            // Syntax problems in the extra fields are reported too.
            for index in columns..fields {
                if let (Some(syntax), Some(bytes)) = (record.syntax(index), record.field(index)) {
                    self.errors.push(FieldError {
                        row,
                        field: FieldRef::Position(index + 1),
                        found: found(bytes),
                        problem: syntax_problem(syntax),
                    });
                }
            }
        }
        if self.errors.len() > errors_before {
            return;
        }
        let (Some((timestamp, source_offset)), Some(entity), Some(signal), Some(value), Some(unit)) =
            (timestamp, entity, signal, value, unit)
        else {
            return;
        };
        let flag = |table_index, issue| QualityFlag {
            row,
            timestamp,
            source_offset,
            entity: Name::new_unchecked(entity),
            signal: Name::new_unchecked(signal),
            table_index,
            issue,
        };
        let Some(value) = value else {
            self.flags.push(flag(None, QualityIssue::MissingValue));
            return;
        };
        if ambiguous {
            self.flags
                .push(flag(None, QualityIssue::AmbiguousLocalTime));
            return;
        }
        let measurement = Measurement::from_finite(value, unit);
        let added = self
            .builder
            .push(timestamp, source_offset, entity, signal, measurement);
        self.lines.push(row);
        if let Some(implausibility) = measurement.implausibility() {
            let issue = QualityIssue::Implausible {
                measurement,
                implausibility,
            };
            self.flags.push(flag(Some(added), issue));
        }
    }
}

/// Parses one field of `column`.
fn parse<'a>(
    column: Column,
    bytes: &'a [u8],
    syntax: Option<Syntax>,
    naive: &NaiveTimestamps,
) -> Result<Parsed<'a>, Problem> {
    if let Some(syntax) = syntax {
        return Err(syntax_problem(syntax));
    }
    let text = text(bytes)?;
    match column {
        Column::Timestamp => {
            let (timestamp, offset) = Timestamp::parse(text, naive)?;
            Ok(Parsed::Timestamp(timestamp, offset))
        }
        Column::Entity | Column::Signal => {
            validate_name(text)?;
            Ok(Parsed::Name(text))
        }
        Column::Value if text.is_empty() => Ok(Parsed::Value(None)),
        Column::Value => Ok(Parsed::Value(Some(parse_value(text)?))),
        Column::Unit => Ok(Parsed::Unit(text.parse::<Unit>()?)),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufReader, Read};

    use super::*;

    const HEADER: &str = "timestamp,entity,signal,value,unit\n";

    fn read(csv: &str) -> Result<Import, ReadError> {
        read_observations(csv.as_bytes(), &ReadOptions::default())
    }

    fn invalid(csv: &str) -> (Vec<FieldError>, Option<Stopped>) {
        match read(csv) {
            Err(ReadError::Invalid { errors, stopped }) => (errors, stopped),
            other => panic!("{other:?}"),
        }
    }

    fn errors(csv: &str) -> Vec<FieldError> {
        invalid(csv).0
    }

    fn field_error(row: u64, field: FieldRef, found: &str, problem: Problem) -> FieldError {
        FieldError {
            row,
            field,
            found: found.to_owned(),
            problem,
        }
    }

    #[test]
    fn header_problems() {
        let missing = |line: &str, column| {
            field_error(1, FieldRef::Column(column), line, Problem::MissingColumn)
        };
        assert_eq!(
            invalid("timestamp,entity,signal,value,unit,unit,extra\n"),
            (
                vec![
                    field_error(1, FieldRef::Position(6), "unit", Problem::DuplicateColumn),
                    field_error(1, FieldRef::Position(7), "extra", Problem::UnknownColumn),
                ],
                Some(Stopped::InvalidHeader)
            )
        );
        assert_eq!(
            errors("Timestamp,entity, signal,value\n"),
            [
                field_error(
                    1,
                    FieldRef::Position(1),
                    "Timestamp",
                    Problem::UnknownColumn
                ),
                field_error(1, FieldRef::Position(3), " signal", Problem::Whitespace),
                missing("Timestamp,entity, signal,value", Column::Timestamp),
                missing("Timestamp,entity, signal,value", Column::Signal),
                missing("Timestamp,entity, signal,value", Column::Unit),
            ]
        );
        assert_eq!(
            errors("timestamp\tentity\tsignal\tvalue\tunit\n"),
            [field_error(
                1,
                FieldRef::Row,
                "timestamp\\tentity\\tsignal\\tvalue\\tunit",
                Problem::Delimiter { delimiter: '\t' }
            )]
        );
        let latin1 = read_observations(&b"timestamp,entit\xe9\n"[..], &ReadOptions::default());
        let Err(ReadError::Invalid { errors: latin1, .. }) = latin1 else {
            panic!()
        };
        assert_eq!(
            latin1[0],
            field_error(
                1,
                FieldRef::Position(2),
                "entit\u{fffd}",
                Problem::InvalidUtf8
            )
        );
        assert_eq!(latin1[0].allowed(), HEADER_ALLOWED);
        assert_eq!(latin1[0].example(), HEADER_EXAMPLE);
        assert_eq!(
            errors("timestamp,\"entity\"x,signal,value,unit\n")[0],
            field_error(1, FieldRef::Position(2), "entityx", Problem::TextAfterQuote)
        );
    }

    #[test]
    fn missing_columns_show_the_header_as_written() {
        // Quoting is kept, so a quoted `"value,unit"` does not look like two
        // valid columns.
        let quoted = "timestamp,entity,signal,\"value,unit\"";
        let errs = errors(&format!("{quoted}\n"));
        assert_eq!(
            errs[1..],
            [
                field_error(
                    1,
                    FieldRef::Column(Column::Value),
                    quoted,
                    Problem::MissingColumn
                ),
                field_error(
                    1,
                    FieldRef::Column(Column::Unit),
                    quoted,
                    Problem::MissingColumn
                ),
            ]
        );
        // A long header is cut like any other text.
        let long = format!("timestamp,entity,signal,value,{}", "x".repeat(200));
        let errs = errors(&format!("{long}\n"));
        let missing = errs.last().unwrap();
        assert_eq!(missing.problem, Problem::MissingColumn);
        assert_eq!(missing.found, format!("{}…", &long[..100]));
    }

    #[test]
    fn found_text_is_escaped() {
        let csv = format!(
            "{HEADER}2026-03-02T06:00:00Z,\"M1\u{1b}[2J\r\nX\",\u{feff}sig\u{200b}\u{7},1,\"pa\"\"rts\"\n"
        );
        let errs = errors(&csv);
        let texts: Vec<&str> = errs.iter().map(|e| e.found.as_str()).collect();
        assert_eq!(
            texts,
            [
                "M1\\u{1b}[2J\\r\\nX",
                "\\u{feff}sig\\u{200b}\\u{7}",
                "pa\"rts",
            ]
        );
        // Each error is one line, so the report has one line per error.
        let err = read(&csv).unwrap_err();
        assert_eq!(err.to_string().lines().count(), 1 + errs.len());
        // Quotes, accents and other scripts stay; control and format
        // characters do not, whatever the toolchain's Unicode tables.
        assert_eq!(
            visible("a\\b 'q' \"x\u{301} Fräse 工位 \u{2028}\u{2029}"),
            "a\\\\b 'q' \"x\u{301} Fräse 工位 \\u{2028}\\u{2029}"
        );
        assert_eq!(
            visible("\0\u{7f}\u{85}\u{ad}\u{202e}\u{2066}\u{e0041}"),
            "\\u{0}\\u{7f}\\u{85}\\u{ad}\\u{202e}\\u{2066}\\u{e0041}"
        );
        assert_eq!(
            found(&"é".repeat(150).into_bytes()),
            format!("{}…", "é".repeat(100))
        );
        assert_eq!(found(b"short"), "short");
    }

    #[test]
    fn blank_lines_before_the_header_are_skipped() {
        let csv = format!("\n\r\n{HEADER}2026-03-02T06:00:00Z,M1,state,1,1\n\n");
        assert_eq!(read(&csv).unwrap().table.len(), 1);
        // Rows still count every line.
        let csv = format!("\n{HEADER}2026-03-02T06:00:00Z,M1,state,1,pcs\n");
        assert_eq!(errors(&csv)[0].row, 3);
        let csv = "\n\ntimestamp,entity\n";
        assert_eq!(errors(csv)[0].row, 3);
    }

    #[test]
    fn missing_header() {
        let expected = (
            vec![field_error(1, FieldRef::Row, "", Problem::MissingHeader)],
            None,
        );
        assert_eq!(invalid(""), expected);
        assert_eq!(invalid("\n\r\n\n"), expected);
        assert_eq!(
            expected.0[0].to_string(),
            "row 1: the input has no header row; found nothing; allowed: a first row naming \
             exactly the columns timestamp, entity, signal, value and unit, each once, in any \
             order, separated by `,`; example: timestamp,entity,signal,value,unit"
        );
    }

    #[test]
    fn field_count() {
        let short = format!("{HEADER}2026-03-02T06:00:00Z,M1,state\n");
        assert_eq!(
            errors(&short),
            [field_error(
                2,
                FieldRef::Column(Column::Value),
                "",
                Problem::FieldCount {
                    fields: 3,
                    columns: 5
                }
            )]
        );
        let long = format!("{HEADER}2026-03-02T06:00:00Z,M1,state,1,1,,\n");
        let errs = errors(&long);
        assert_eq!(
            errs,
            [field_error(
                2,
                FieldRef::Position(6),
                "",
                Problem::FieldCount {
                    fields: 7,
                    columns: 5
                }
            )]
        );
        assert_eq!(errs[0].allowed(), ROW_ALLOWED);
        assert_eq!(errs[0].example(), ROW_EXAMPLE);
        assert_eq!(
            errs[0].to_string(),
            "row 2, field 6: the row has 7 fields, but the header has 5; found nothing; \
             allowed: one field for each column of the header; \
             example: 2026-03-02T06:00:00+01:00,M1,good_count,1520,parts"
        );
    }

    #[test]
    fn syntax_problems_in_extra_fields_are_reported() {
        let csv = format!("{HEADER}2026-03-02T06:00:00Z,M1,state,1,1,x\"y,\"a\"b\n");
        let count = Problem::FieldCount {
            fields: 7,
            columns: 5,
        };
        assert_eq!(
            invalid(&csv),
            (
                vec![
                    field_error(2, FieldRef::Position(6), "x\"y", count.clone()),
                    field_error(2, FieldRef::Position(6), "x\"y", Problem::StrayQuote),
                    field_error(2, FieldRef::Position(7), "ab", Problem::TextAfterQuote),
                ],
                None
            )
        );
    }

    #[test]
    fn an_unclosed_quote_stops_reading_and_says_so() {
        // In an extra field: before, only the field count was reported.
        let csv = format!(
            "{HEADER}2026-03-02T06:00:00Z,M1,state,1,1,\"open\n\
             2026-03-02T07:00:00Z,M1,state,bad,1\n"
        );
        let (errs, stopped) = invalid(&csv);
        assert_eq!(stopped, Some(Stopped::UnclosedQuote));
        assert_eq!(
            errs[1],
            field_error(
                2,
                FieldRef::Position(6),
                "open\\n2026-03-02T07:00:00Z,M1,state,bad,1\\n",
                Problem::UnterminatedQuote
            )
        );
        assert!(read(&csv).unwrap_err().to_string().ends_with(
            "(a quoted field is not closed, so the rest of the input could not be split into rows)"
        ));
        // In a column.
        let csv = format!("{HEADER}2026-03-02T06:00:00Z,\"M1,state,1,1\n");
        assert_eq!(invalid(&csv).1, Some(Stopped::UnclosedQuote));
        // In the header.
        assert_eq!(
            invalid("timestamp,\"entity\n").1,
            Some(Stopped::InvalidHeader)
        );
    }

    #[test]
    fn rows_longer_than_the_limit_stop_reading() {
        let options = ReadOptions {
            max_row_bytes: NonZeroUsize::new(64).unwrap(),
            ..ReadOptions::default()
        };
        let read = |csv: &[u8]| match read_observations(csv, &options) {
            Err(ReadError::Invalid { errors, stopped }) => (errors, stopped),
            other => panic!("{other:?}"),
        };
        let long = [b'x'; 1000];
        let mut csv = HEADER.as_bytes().to_vec();
        csv.extend_from_slice(&long);
        let (errs, stopped) = read(&csv);
        assert_eq!(stopped, Some(Stopped::RowTooLong));
        // Only the limit was read; the error shows the start of the row.
        assert_eq!(
            errs,
            [field_error(
                2,
                FieldRef::Row,
                &"x".repeat(64),
                Problem::RowTooLong { limit: 64 }
            )]
        );
        assert_eq!(errs[0].allowed(), LENGTH_ALLOWED);
        assert_eq!(errs[0].example(), ROW_EXAMPLE);
        // An unclosed quote in a large input stops at the limit too.
        let mut csv = format!("{HEADER}2026-03-02T06:00:00Z,\"M1,state,1,1\n").into_bytes();
        for _ in 0..100 {
            csv.extend_from_slice(b"2026-03-02T07:00:00Z,M1,state,2,1\n");
        }
        let (errs, stopped) = read(&csv);
        assert_eq!(stopped, Some(Stopped::RowTooLong));
        assert_eq!(errs[0].row, 2);
        // A header longer than the limit.
        let (errs, stopped) = read(&long);
        assert_eq!((errs[0].row, stopped), (1, Some(Stopped::RowTooLong)));
    }

    #[test]
    fn every_field_problem_is_reported() {
        let csv = format!(
            "{HEADER}2026-13-02T06:00:00Z, M1,a\tb,\"12,5\",pcs\n\
             2026-03-02T06:00:00Z,\"M\"1\",state,1,1\n"
        );
        let errs = errors(&csv);
        assert_eq!(
            errs,
            [
                field_error(
                    2,
                    FieldRef::Column(Column::Timestamp),
                    "2026-13-02T06:00:00Z",
                    Problem::Timestamp(TimestampError::OutOfRange {
                        field: "month",
                        value: 13,
                        min: 1,
                        max: 12
                    })
                ),
                field_error(
                    2,
                    FieldRef::Column(Column::Entity),
                    " M1",
                    Problem::Whitespace
                ),
                field_error(
                    2,
                    FieldRef::Column(Column::Signal),
                    "a\\tb",
                    Problem::Name(NameError::ControlCharacter { position: 2 })
                ),
                field_error(
                    2,
                    FieldRef::Column(Column::Value),
                    "12,5",
                    Problem::Value(ValueError::DecimalComma)
                ),
                field_error(
                    2,
                    FieldRef::Column(Column::Unit),
                    "pcs",
                    Problem::Unit(UnknownUnit)
                ),
                field_error(
                    3,
                    FieldRef::Column(Column::Entity),
                    "M1\"",
                    Problem::TextAfterQuote
                ),
            ]
        );
        assert_eq!(errs[5].allowed(), QUOTING_ALLOWED);
        assert_eq!(errs[5].example(), QUOTING_EXAMPLE);
        assert_eq!(errs[1].allowed(), NameError::ALLOWED);
        assert_eq!(errs[2].example(), "good_count");
    }

    #[test]
    fn error_limit() {
        let mut csv = HEADER.to_owned();
        for _ in 0..5 {
            csv.push_str("x,M1,state,1,1\n");
        }
        let options = ReadOptions {
            max_errors: NonZeroUsize::new(3).unwrap(),
            ..ReadOptions::default()
        };
        let read = |csv: &str| match read_observations(csv.as_bytes(), &options) {
            Err(ReadError::Invalid { errors, stopped }) => (errors.len(), stopped),
            other => panic!("{other:?}"),
        };
        let limit = Some(Stopped::ErrorLimit);
        assert_eq!(read(&csv), (3, limit));
        // Exactly at the limit with nothing left: nothing unchecked.
        let three = format!("{HEADER}{}", "x,M1,state,1,1\n".repeat(3));
        assert_eq!(read(&three), (3, None));
        // One row with more problems than the limit.
        assert_eq!(read(&format!("{HEADER}x,,,x,x\n")), (3, limit));
        // The limit holds for the header, too: 4 unknown, 5 missing columns.
        assert_eq!(read("a,b,c,d\n"), (3, Some(Stopped::InvalidHeader)));
        let err = read_observations(csv.as_bytes(), &options).unwrap_err();
        assert!(
            err.to_string()
                .ends_with("(stopped at the error limit; the rest of the input was not checked)")
        );
        assert!(std::error::Error::source(&err).is_some());
    }

    /// Reads `data`, then fails.
    struct FailsAfter<'a> {
        data: &'a [u8],
    }

    impl Read for FailsAfter<'_> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if self.data.is_empty() {
                return Err(io::Error::other("disk on fire"));
            }
            self.data.read(out)
        }
    }

    #[test]
    fn errors_at_the_limit_survive_a_failing_input() {
        // Before, one more row was read to see whether there was more, and
        // the I/O error replaced the errors found.
        let csv = format!("{HEADER}x,M1,state,1,1\n");
        let options = ReadOptions {
            max_errors: NonZeroUsize::MIN,
            ..ReadOptions::default()
        };
        let input = BufReader::with_capacity(
            4096,
            FailsAfter {
                data: csv.as_bytes(),
            },
        );
        match read_observations(input, &options) {
            Err(ReadError::Invalid { errors, stopped }) => {
                assert_eq!(errors.len(), 1);
                assert_eq!(stopped, Some(Stopped::ErrorLimit));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn io_errors_are_passed_on() {
        let input = BufReader::new(FailsAfter { data: &[] });
        let err = read_observations(input, &ReadOptions::default()).unwrap_err();
        assert!(matches!(err, ReadError::Io(_)));
        assert_eq!(
            err.to_string(),
            "cannot read the observation CSV: disk on fire"
        );
        assert!(std::error::Error::source(&err).is_some());
    }

    #[test]
    fn display_of_one_error_and_its_source() {
        let err = read("").unwrap_err();
        assert!(
            err.to_string()
                .starts_with("1 error in the observation CSV:\n  row 1: ")
        );
        let first = errors("")[0].clone();
        assert!(std::error::Error::source(&first).is_some());
    }

    #[test]
    fn flags_carry_the_row_and_link_to_the_table() {
        let csv = format!(
            "{HEADER}1970-01-01T01:00:00+01:00,M1,c,,parts\n\
             1970-01-01T00:00:01Z,M2,c,-1e300,parts\n\
             1970-01-01T00:00:00Z,M1,c,0.5,parts\n"
        );
        let import = read(&csv).unwrap();
        let text: Vec<String> = import.flags.iter().map(ToString::to_string).collect();
        assert_eq!(
            text,
            [
                "row 2, column `value` (M1 c at 1970-01-01T01:00:00+01:00): missing value; \
                 the row is not in the table",
                "row 3, column `value` (M2 c at 1970-01-01T00:00:01Z): implausible -1e300 parts: \
                 negative, but the unit measures a quantity that cannot be",
                "row 4, column `value` (M1 c at 1970-01-01T00:00:00Z): implausible 0.5 parts: \
                 a count that is not a whole number",
            ]
        );
        let missing = &import.flags[0];
        assert_eq!(missing.table_index, None);
        assert_eq!(missing.timestamp, Timestamp::UNIX_EPOCH);
        // The table is sorted, so row 4 comes first.
        let index: Vec<Option<usize>> = import.flags.iter().map(|f| f.table_index).collect();
        assert_eq!(index, [None, Some(1), Some(0)]);
        // Each table row keeps its line: row 4 sorts first, the missing row 2 is not in it.
        assert_eq!(import.rows, [4, 3]);
        for flag in &import.flags[1..] {
            let row = import.table.get(flag.table_index.unwrap()).unwrap();
            assert_eq!((row.entity, row.timestamp), (&flag.entity, flag.timestamp));
        }
        // Too large for taktsim-units: flagged like the other implausible values.
        let csv = format!("{HEADER}1970-01-01T00:00:00Z,M1,c,1e20,parts\n");
        let flags = read(&csv).unwrap().flags;
        assert!(matches!(
            flags[0].issue,
            QualityIssue::Implausible {
                implausibility: Implausibility::TooLarge,
                ..
            }
        ));
    }

    #[test]
    fn naive_timestamps_with_a_declared_offset() {
        let csv = format!("{HEADER}2026-03-02T06:00:00,M1,state,1,1\n");
        assert_eq!(
            errors(&csv),
            [field_error(
                2,
                FieldRef::Column(Column::Timestamp),
                "2026-03-02T06:00:00",
                Problem::Timestamp(TimestampError::MissingOffset)
            )]
        );
        let options = ReadOptions {
            naive_timestamps: NaiveTimestamps::AtOffset(crate::observation::UtcOffset::UTC),
            ..ReadOptions::default()
        };
        let table = read_observations(csv.as_bytes(), &options).unwrap().table;
        assert_eq!(
            table.get(0).unwrap().timestamp.to_string(),
            "2026-03-02T06:00:00Z"
        );
    }

    /// Read in Europe's local time of autumn 2026 (ADR-0037 §10): the repeated hour is
    /// a flag and not in the table; a missing value there is a missing value; a time
    /// the spring change skipped is an error with its row and column.
    #[test]
    fn naive_timestamps_in_a_local_time() {
        use crate::observation::UtcOffset;
        use taktsim_units::instant::LocalTime;
        let at = |text: &str| Timestamp::parse_rfc3339(text).unwrap().0;
        let (winter, summer) = (
            UtcOffset::from_minutes(60).unwrap(),
            UtcOffset::from_minutes(120).unwrap(),
        );
        let local = LocalTime::new(
            at("2026-03-02T06:00:00+01:00"),
            winter,
            &[
                (at("2026-03-29T03:00:00+02:00"), summer),
                (at("2026-10-25T02:00:00+01:00"), winter),
            ],
        )
        .unwrap();
        let options = ReadOptions {
            naive_timestamps: NaiveTimestamps::Local(local),
            ..ReadOptions::default()
        };
        let csv = format!(
            "{HEADER}2026-10-25T01:30:00,M1,state,1,1\n2026-10-25T02:30:00,M1,state,2,1\n\
             2026-10-25T02:40:00,M1,state,,1\n2026-10-25T03:30:00,M1,state,3,1\n"
        );
        let import = read_observations(csv.as_bytes(), &options).unwrap();
        let times: Vec<String> = import
            .table
            .iter()
            .map(|o| o.timestamp.rfc3339(o.source_offset).to_string())
            .collect();
        assert_eq!(
            times,
            ["2026-10-25T01:30:00+02:00", "2026-10-25T03:30:00+01:00"]
        );
        let flags: Vec<(u64, QualityIssue, Option<usize>, String)> = import
            .flags
            .iter()
            .map(|f| (f.row, f.issue, f.table_index, f.timestamp.to_string()))
            .collect();
        assert_eq!(
            flags,
            [
                (
                    3,
                    QualityIssue::AmbiguousLocalTime,
                    None,
                    "2026-10-25T00:30:00Z".to_owned()
                ),
                (
                    4,
                    QualityIssue::MissingValue,
                    None,
                    "2026-10-25T00:40:00Z".to_owned()
                ),
            ]
        );
        assert!(import.flags[0].to_string().contains("happened twice"));
        let skipped = format!("{HEADER}2026-03-29T02:30:00,M1,state,1,1\n");
        let Err(ReadError::Invalid { errors, .. }) =
            read_observations(skipped.as_bytes(), &options)
        else {
            panic!("a skipped local time is read");
        };
        assert_eq!(
            errors,
            [field_error(
                2,
                FieldRef::Column(Column::Timestamp),
                "2026-03-29T02:30:00",
                Problem::Timestamp(TimestampError::MissingLocalTime {
                    local: "2026-03-29T02:30:00".to_owned()
                })
            )]
        );
    }
}

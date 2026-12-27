//! `pietto import compare-results`: two local result files as bags of rows under Pietto's
//! equality. NULL matches NULL, `-0.0` is `0.0`, numbers compare by value and texts by code
//! point. A value that Pietto does not have, such as NaN, is refused. No message holds a value.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};

use arrow_array::cast::AsArray;
use arrow_array::types::{
    Date32Type, Decimal32Type, Decimal64Type, Decimal128Type, Decimal256Type,
    DurationMicrosecondType, DurationMillisecondType, DurationNanosecondType, DurationSecondType,
    Float32Type, Float64Type, Int8Type, Int16Type, Int32Type, Int64Type, TimestampMicrosecondType,
    TimestampMillisecondType, TimestampNanosecondType, TimestampSecondType, UInt8Type, UInt16Type,
    UInt32Type, UInt64Type,
};
use arrow_array::{Array, RecordBatch};
use arrow_buffer::Buffer;
use arrow_ipc::reader::StreamDecoder;
use arrow_schema::{DataType, Field, TimeUnit};
use pietto_semantic::semantic::times::MAX_DURATION;
use pyvalue::PyStr;
use pyvalue::datetime::{Date, Datetime, Timespec};
use pyvalue::decimal::PyDecimal;

/// The most bytes of an Arrow or CSV file, which is read whole.
pub const MAX_FILE: u64 = 512 * 1024 * 1024;
/// The most bytes that the rows held at one time may take.
const MAX_HELD: usize = 1024 * 1024 * 1024;
/// The most bytes of all rows of two Arrow or Parquet files: a small file can state any number of
/// NULLs, or repeat one long text of a dictionary.
const MAX_READ: usize = 32 * MAX_HELD;
/// What a held row takes beside its bytes.
const ROW_COST: usize = 48;
/// The rows, and the bytes of rows, between two questions whether to stop.
const ASK_ROWS: u64 = 4096;
const ASK_BYTES: usize = 64 << 20;
/// The most digits before or after the point of a CSV number.
const MAX_DIGITS: usize = 1000;
/// The ordinal of 1970-01-01.
const EPOCH: i64 = 719_163;
/// The member of a field that names its extension type.
const EXTENSION: &str = "ARROW:extension:name";
const FILE_MAGIC: &[u8; 8] = b"ARROW1\0\0";

/// The kind of a refusal and its text.
pub type Refused = (&'static str, String);
type R<T> = Result<T, Refused>;

fn unread<T>(message: impl Into<String>) -> R<T> {
    Err(("file_read", message.into()))
}

/// What the values of a column are. Two columns compare only when they have one kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An Arrow or Parquet column that can hold only NULL; it compares with every kind.
    Null,
    Bool,
    /// `Int` and `Decimal`, by value.
    Number,
    Float,
    /// `Text`, and a `UUID` as its lower-case text.
    Text,
    Bytes,
    Date,
    Timestamp,
    /// A time with a time zone, whichever: the values are UTC.
    Instant,
    Duration,
}

impl Kind {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Null => "Null",
            Self::Bool => "Bool",
            Self::Number => "Number",
            Self::Float => "Float",
            Self::Text => "Text",
            Self::Bytes => "Bytes",
            Self::Date => "Date",
            Self::Timestamp => "Timestamp",
            Self::Instant => "Instant",
            Self::Duration => "Duration",
        }
    }

    fn of_arrow(field: &Field) -> Option<Self> {
        if let Some(name) = field.metadata().get(EXTENSION) {
            return (name == "arrow.uuid" && *field.data_type() == DataType::FixedSizeBinary(16))
                .then_some(Self::Text);
        }
        Self::of_type(field.data_type())
    }

    fn of_type(data_type: &DataType) -> Option<Self> {
        Some(match data_type {
            DataType::Null => Self::Null,
            DataType::Boolean => Self::Bool,
            t if t.is_integer() || t.is_decimal() => Self::Number,
            DataType::Float32 | DataType::Float64 => Self::Float,
            DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View => Self::Text,
            DataType::Binary | DataType::LargeBinary | DataType::BinaryView => Self::Bytes,
            DataType::Date32 => Self::Date,
            DataType::Timestamp(_, None) => Self::Timestamp,
            DataType::Timestamp(_, Some(_)) => Self::Instant,
            DataType::Duration(_) => Self::Duration,
            DataType::Dictionary(_, values) => Self::of_type(values)?,
            _ => return None,
        })
    }

    /// The kind of a DuckDB type, as `parquet_rows` names it.
    fn of_duckdb(name: &str) -> Option<Self> {
        Some(match name {
            "\"NULL\"" => Self::Null,
            "BOOLEAN" => Self::Bool,
            "TINYINT" | "SMALLINT" | "INTEGER" | "BIGINT" | "UTINYINT" | "USMALLINT"
            | "UINTEGER" | "UBIGINT" => Self::Number,
            name if name.starts_with("DECIMAL(") && name.ends_with(')') => Self::Number,
            "FLOAT" | "DOUBLE" => Self::Float,
            "VARCHAR" | "UUID" => Self::Text,
            "BLOB" => Self::Bytes,
            "DATE" => Self::Date,
            "TIMESTAMP" | "TIMESTAMP_S" | "TIMESTAMP_MS" | "TIMESTAMP_NS" => Self::Timestamp,
            "TIMESTAMP WITH TIME ZONE" | "TIMESTAMPTZ_NS" => Self::Instant,
            _ => return None,
        })
    }
}

/// The type of a CSV column: the `kind` of its field's domain in the emission contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cell {
    Bool,
    Int,
    Decimal,
    Float,
    Text,
    Uuid,
    Date,
    Timestamp,
    Instant,
}

impl Cell {
    fn of_domain(domain: &str) -> Option<Self> {
        Some(match domain {
            "bool01" => Self::Bool,
            "int_range" => Self::Int,
            "decimal" => Self::Decimal,
            "finite_float" => Self::Float,
            "text" => Self::Text,
            "uuid" => Self::Uuid,
            "date" => Self::Date,
            "timestamp" => Self::Timestamp,
            "instant" => Self::Instant,
            _ => return None,
        })
    }

    fn kind(self) -> Kind {
        match self {
            Self::Bool => Kind::Bool,
            Self::Int | Self::Decimal => Kind::Number,
            Self::Float => Kind::Float,
            Self::Text | Self::Uuid => Kind::Text,
            Self::Date => Kind::Date,
            Self::Timestamp => Kind::Timestamp,
            Self::Instant => Kind::Instant,
        }
    }
}

/// A row that one file has more often than the other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Whether the first file has it.
    pub first: bool,
    pub count: u64,
    pub values: Vec<Option<String>>,
}

/// What the comparison found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compared {
    /// Each column's name in the first file and in the second, and its kind.
    pub columns: Vec<(String, String, &'static str)>,
    pub rows: [u64; 2],
    /// How many rows only the first file has, and only the second.
    pub only: [u64; 2],
    pub samples: Vec<Sample>,
}

/// The first file's rows, less those of the second.
#[derive(Default)]
pub struct Comparison<'a> {
    names: [Vec<String>; 2],
    kinds: Vec<Kind>,
    second: bool,
    rows: [u64; 2],
    held: usize,
    read: usize,
    /// The columns to round, by their name in the first file, and the places of each.
    rounded: Vec<(String, usize)>,
    /// The places of each column, once the first file's names are known.
    places: Vec<Option<usize>>,
    bag: HashMap<Box<[u8]>, i64>,
    /// Whether to stop, such as after Ctrl-C.
    interrupted: Option<&'a dyn Fn() -> bool>,
}

impl<'a> Comparison<'a> {
    /// A comparison that rounds the numbers of these columns, named as in the first file, to
    /// their decimal places in both files, a tie away from zero. It asks `interrupted` as it
    /// reads, and is refused once that says true.
    #[must_use]
    pub fn new(rounded: Vec<(String, usize)>, interrupted: &'a dyn Fn() -> bool) -> Self {
        Self {
            rounded,
            interrupted: Some(interrupted),
            ..Self::default()
        }
    }

    /// The columns of the next file: the first one's, then the second one's.
    fn columns(&mut self, columns: Vec<(String, Kind)>) -> R<()> {
        let refuse = |message| Err(("result_columns", message));
        if columns.is_empty() {
            return refuse("The file has no columns.".to_owned());
        }
        let (names, kinds): (Vec<_>, Vec<_>) = columns.into_iter().unzip();
        let side = usize::from(self.second);
        if !self.second {
            self.kinds = kinds;
            self.places = vec![None; names.len()];
            for (name, places) in &self.rounded {
                let mut found = (names.iter().zip(&mut self.places)).filter(|(n, _)| *n == name);
                match (found.next(), found.next()) {
                    (Some((_, column)), None) => *column = Some(*places),
                    (None, _) => {
                        return refuse(format!("The first file has no column {name} to round."));
                    }
                    _ => {
                        return refuse(format!(
                            "The first file has two columns named {name}: name the one to round differently."
                        ));
                    }
                }
            }
        } else if kinds.len() != self.kinds.len() {
            return refuse(format!(
                "The first file has {} columns and the second {}.",
                self.kinds.len(),
                kinds.len()
            ));
        } else {
            for (at, (mine, kind)) in self.kinds.iter_mut().zip(kinds).enumerate() {
                if *mine == Kind::Null {
                    *mine = kind;
                } else if kind != Kind::Null && kind != *mine {
                    let name = self.names[0].get(at).map_or("", String::as_str);
                    return refuse(format!(
                        "Column {}, {name}, is {} in the first file and {} in the second. Cast it in one of the two statements.",
                        at + 1,
                        mine.name(),
                        kind.name()
                    ));
                }
            }
        }
        self.names[side] = names;
        let columns = self.names[0].iter().zip(&self.kinds).zip(&self.places);
        for ((name, kind), places) in columns {
            if places.is_some() && !matches!(kind, Kind::Number | Kind::Null) {
                let kind = kind.name();
                return refuse(format!(
                    "Column {name} is {kind}, and only an Int or a Decimal is rounded."
                ));
            }
        }
        Ok(())
    }

    fn row(&mut self, row: &[u8]) -> R<()> {
        let step = if self.second { -1 } else { 1 };
        let rows = &mut self.rows[usize::from(self.second)];
        *rows += 1;
        if rows.is_multiple_of(ASK_ROWS) {
            self.ask()?;
        }
        let cost = row.len() + ROW_COST;
        if let Some(count) = self.bag.get_mut(row) {
            *count += step;
            if *count == 0 {
                self.bag.remove(row);
                self.held -= cost;
            }
            return Ok(());
        }
        self.held += cost;
        if self.held > MAX_HELD {
            return unread("The rows that the comparison has to hold take more than 1 GiB.");
        }
        self.bag.insert(row.into(), step);
        Ok(())
    }

    /// Rounds the value of `column` that stands in `row` from `start` on, if the column is one to
    /// round.
    fn round(&self, row: &mut Vec<u8>, start: usize, column: usize) {
        let Some(places) = self.places.get(column).copied().flatten() else {
            return;
        };
        // A NULL has no text.
        let text = row.get(start + VALUE_START..);
        let value = text.and_then(|text| rounded(std::str::from_utf8(text).ok()?, places));
        if let Some(value) = value {
            row.truncate(start);
            put_number(row, &value);
        }
    }

    fn reads(&mut self, bytes: usize) -> R<()> {
        let asked = self.read / ASK_BYTES;
        self.read = self.read.saturating_add(bytes);
        if self.read > MAX_READ {
            return unread("The files hold more than 32 GiB of rows.");
        }
        if self.read / ASK_BYTES > asked {
            self.ask()?;
        }
        Ok(())
    }

    fn ask(&self) -> R<()> {
        if self.interrupted.is_some_and(|asked| asked()) {
            return Err(("interrupted", "The comparison was interrupted.".to_owned()));
        }
        Ok(())
    }

    fn batch(&mut self, batch: &RecordBatch) -> R<()> {
        self.reads(batch.num_rows().saturating_mul(ROW_COST))?;
        let before = self.rows[usize::from(self.second)];
        let mut row = Vec::new();
        for at in 0..batch.num_rows() {
            row.clear();
            for (column, array) in batch.columns().iter().enumerate() {
                let held = row.len();
                put(&mut row, array.as_ref(), at).map_err(|what| {
                    let name = self.names[usize::from(self.second)].get(column);
                    let name = name.map_or("", String::as_str);
                    let message = format!(
                        "Column {name} holds {what} in row {}.",
                        before + at as u64 + 1
                    );
                    ("result_value", message)
                })?;
                self.round(&mut row, held, column);
                self.reads(row.len() - held)?;
            }
            self.row(&row)?;
        }
        Ok(())
    }

    /// The rows of an Arrow IPC file or stream. A file is the stream between its magic bytes.
    ///
    /// # Errors
    /// A damaged or compressed file, a column that does not compare, a value that Pietto lacks.
    pub fn arrow(&mut self, mut data: Vec<u8>) -> R<()> {
        if data.starts_with(FILE_MAGIC) {
            // The schema message follows the padding.
            let start = (8..data.len().min(72)).step_by(8);
            let start = start
                .into_iter()
                .find(|at| data[*at..].starts_with(&[0xff; 4]));
            let Some(start) = start else {
                return unread("The Arrow file has no readable schema message.");
            };
            // The stream's end mark, the footer, its length and the magic.
            let footer = data
                .len()
                .checked_sub(10)
                .filter(|end| data.ends_with(b"ARROW1") && *end > start)
                .and_then(|end| {
                    let length = u32::from_le_bytes(*data.get(end..)?.first_chunk()?);
                    end.checked_sub(usize::try_from(length).ok()?)
                });
            let Some(footer) = footer.filter(|end| *end >= start) else {
                return unread("The Arrow file does not end as an Arrow IPC file does.");
            };
            data.truncate(footer);
            data.drain(..start);
        }
        // The schema message alone first: a type that is not compared is refused before a batch.
        let head = data.get(4..).and_then(|rest| rest.first_chunk());
        let head = head.map_or(0, |size| {
            (u32::from_le_bytes(*size) as usize).saturating_add(8)
        });
        let mut buffer = Buffer::from_vec(data);
        let mut message = buffer.slice_with_length(0, head.min(buffer.len()));
        buffer.advance(message.len());
        let mut decoder = StreamDecoder::new();
        decoded(&mut decoder, &mut message)?;
        let Some(schema) = decoder.schema() else {
            return unread("The Arrow file has no readable schema message.");
        };
        let columns = schema.fields().iter().map(|field| {
            let kind = Kind::of_arrow(field).ok_or_else(|| other(field.name()))?;
            Ok((field.name().clone(), kind))
        });
        self.columns(columns.collect::<R<_>>()?)?;
        while let Some(batch) = decoded(&mut decoder, &mut buffer)? {
            self.batch(&batch)?;
        }
        if decoder.finish().is_err() {
            return unread("The Arrow file ends before its last batch.");
        }
        self.second = true;
        Ok(())
    }

    /// The rows of a Parquet file: its columns as DuckDB names their types, or why DuckDB does
    /// not read what a column holds, the Arrow schema that the file's writer had, then its batches.
    /// Parquet has no durations: only that schema tells one from an integer.
    ///
    /// # Errors
    /// As for [`Self::arrow`], such a column, and what `batches` answers.
    pub fn parquet(
        &mut self,
        columns: Vec<(String, Result<String, &'static str>)>,
        schema: Option<Vec<u8>>,
        batches: impl Iterator<Item = Result<RecordBatch, String>>,
    ) -> R<()> {
        let schema = schema.and_then(|schema| {
            let mut decoder = StreamDecoder::new();
            decoded(&mut decoder, &mut Buffer::from_vec(schema)).ok()?;
            decoder.schema()
        });
        let columns = columns.into_iter().enumerate().map(|(at, (name, duckdb))| {
            // Parquet has only the storage of such a column: 1000 for a second and for a
            // millisecond, 648 for a month and for a day.
            let field = schema.as_ref().and_then(|s| s.fields().get(at));
            let duckdb = match field.map(|field| Kind::of_arrow(field)) {
                Some(Some(Kind::Duration)) => Err(
                    "is a duration, which Parquet holds as an integer without its unit: write Arrow, or select its seconds",
                ),
                Some(None) if field.is_some_and(|f| f.metadata().contains_key(EXTENSION)) => {
                    return Err(other(&name));
                }
                _ => duckdb,
            };
            let duckdb =
                duckdb.map_err(|why| ("result_columns", format!("Column {name} {why}.")))?;
            let kind = Kind::of_duckdb(&duckdb).ok_or_else(|| other(&name))?;
            Ok((name, kind))
        });
        let columns = columns.collect::<R<Vec<_>>>()?;
        let kinds: Vec<_> = columns.iter().map(|(_, kind)| Some(*kind)).collect();
        self.columns(columns)?;
        for batch in batches {
            let batch = batch.map_err(|message| ("file_read", message))?;
            let found = batch.schema();
            let found = found
                .fields()
                .iter()
                .map(|field| Kind::of_type(field.data_type()));
            if !found.eq(kinds.iter().copied()) {
                return unread("The Parquet file has columns of other types than its footer says.");
            }
            self.batch(&batch)?;
        }
        self.second = true;
        Ok(())
    }

    /// The rows of a CSV file with a header, each column with the domain that the emission
    /// contract gives it. An empty value without quotes is NULL, one in quotes the empty text.
    ///
    /// # Errors
    /// What makes the file no such CSV, a column without a domain, a value of another type.
    pub fn csv(&mut self, data: Vec<u8>, domains: &[(String, String)]) -> R<()> {
        let Ok(text) = String::from_utf8(data) else {
            return unread("The CSV file is not UTF-8 text.");
        };
        let mut rows = Csv(text.strip_prefix('\u{feff}').unwrap_or(&text));
        let Some(header) = rows.next().map_err(|what| at_row(0, what))? else {
            return unread("The CSV file has no header.");
        };
        let mut cells = Vec::new();
        let mut columns = Vec::new();
        for (at, (name, _)) in header.into_iter().enumerate() {
            let domain = domains.iter().find(|(column, _)| *column == name);
            let Some((_, domain)) = domain else {
                // A file without a header has its first row here, so the text is not shown.
                let message = format!(
                    "Column {} of the header is no column of the contract's source. The first row of a CSV file has to be its header.",
                    at + 1
                );
                return Err(("result_columns", message));
            };
            let cell = Cell::of_domain(domain).ok_or_else(|| {
                let way = if domain == "bytes" {
                    "write Arrow or Parquet"
                } else {
                    "cast it to a text in the statement, and give it the domain text in the contract"
                };
                let message = format!("Column {name} is not read from CSV as {domain}: {way}.");
                ("result_columns", message)
            })?;
            columns.push((name, cell.kind()));
            cells.push(cell);
        }
        self.columns(columns)?;
        let mut row = Vec::new();
        let mut number = 0;
        while let Some(values) = rows.next().map_err(|what| at_row(number + 1, what))? {
            number += 1;
            if values.len() != cells.len() {
                return Err(at_row(
                    number,
                    "has another number of values than the header",
                ));
            }
            row.clear();
            for (at, ((value, quoted), cell)) in values.iter().zip(&cells).enumerate() {
                if value.is_empty() && !quoted {
                    row.push(0);
                    continue;
                }
                let start = row.len();
                parsed(&mut row, value, *cell).ok_or_else(|| {
                    let name = self.names[usize::from(self.second)].get(at);
                    let name = name.map_or("", String::as_str);
                    let message = format!("Column {name} holds no {cell:?} in row {number}.");
                    ("result_value", message)
                })?;
                self.round(&mut row, start, at);
            }
            self.row(&row)?;
        }
        self.second = true;
        Ok(())
    }

    /// The counts, and at most `samples` of the rows that differ. The rows come in the order of
    /// their encoding, so that two rows that share their first columns stand together.
    #[must_use]
    pub fn finish(self, samples: usize) -> Compared {
        let mut only = [0; 2];
        for count in self.bag.values() {
            only[usize::from(*count < 0)] += count.unsigned_abs();
        }
        let mut rows: Vec<_> = if samples == 0 {
            Vec::new()
        } else {
            self.bag.iter().collect()
        };
        // Sorting every row would take longer than reading them, and Ctrl-C waits meanwhile.
        if samples < rows.len() {
            rows.select_nth_unstable(samples);
            rows.truncate(samples);
        }
        rows.sort_unstable();
        let samples = rows
            .into_iter()
            .map(|(row, count)| Sample {
                first: *count > 0,
                count: count.unsigned_abs(),
                values: shown(row, &self.kinds),
            })
            .collect();
        let [first, second] = self.names;
        let names = first.into_iter().zip(second);
        Compared {
            columns: names
                .zip(&self.kinds)
                .map(|((a, b), kind)| (a, b, kind.name()))
                .collect(),
            rows: self.rows,
            only,
            samples,
        }
    }
}

/// The next batch in `buffer`; None at its end. A panic of arrow-ipc on a damaged file is a
/// refusal of that file.
fn decoded(decoder: &mut StreamDecoder, buffer: &mut Buffer) -> R<Option<RecordBatch>> {
    match catch_unwind(AssertUnwindSafe(|| decoder.decode(buffer))) {
        Ok(Ok(batch)) => Ok(batch),
        _ => unread(
            "The Arrow file is damaged or has a form that is not read, such as compressed batches: write it without compression.",
        ),
    }
}

fn other(name: &str) -> Refused {
    let message = format!(
        "Column {name} has a type that is not compared. Bool, Int, Float, Decimal, Text, Date, Timestamp, Instant, Duration, UUID and Bytes are."
    );
    ("result_columns", message)
}

fn at_row(row: u64, what: &str) -> Refused {
    let place = if row == 0 {
        "The header".to_owned()
    } else {
        format!("Row {row}")
    };
    ("file_read", format!("{place} of the CSV file {what}."))
}

/// The bytes of an Arrow or CSV file.
///
/// # Errors
/// A path that is no regular file, or one of more than [`MAX_FILE`] bytes.
pub fn whole(path: &std::path::Path) -> R<Vec<u8>> {
    let file = match std::fs::File::open(path) {
        Ok(file) if file.metadata().is_ok_and(|data| data.is_file()) => file,
        _ => return unread("The file could not be opened, or it is no regular file."),
    };
    let mut data = Vec::new();
    match file.take(MAX_FILE + 1).read_to_end(&mut data) {
        Ok(_) if data.len() as u64 <= MAX_FILE => Ok(data),
        Ok(_) => unread("The file is larger than 512 MiB."),
        Err(_) => unread("The file could not be read."),
    }
}

// ---- a value as its one text: 0 for NULL, else 1, the text's length and the text

/// Where the text of a value begins: after the 1 and the length.
const VALUE_START: usize = 9;

fn put_bytes(row: &mut Vec<u8>, value: &[u8]) {
    row.push(1);
    row.extend((value.len() as u64).to_be_bytes());
    row.extend(value);
}

fn put_text(row: &mut Vec<u8>, value: &str) {
    put_bytes(row, value.as_bytes());
}

/// A number by its value: no zeros at the end of its decimals, no `-0`.
fn put_number(row: &mut Vec<u8>, plain: &str) {
    let value = if plain.contains('.') {
        plain.trim_end_matches('0').trim_end_matches('.')
    } else {
        plain
    };
    put_text(row, if value == "-0" { "0" } else { value });
}

/// A plain number rounded to `places` decimals, a tie away from zero; None where it has no more.
fn rounded(plain: &str, places: usize) -> Option<String> {
    let (whole, decimals) = plain.split_once('.')?;
    let (kept, cut) = decimals.split_at_checked(places)?;
    let up = *cut.as_bytes().first()? >= b'5';
    let (sign, whole) = whole.strip_prefix('-').map_or(("", whole), |w| ("-", w));
    let mut digits: Vec<u8> = [b"0", whole.as_bytes(), kept.as_bytes()].concat();
    if up {
        for digit in digits.iter_mut().rev() {
            if *digit != b'9' {
                *digit += 1;
                break;
            }
            *digit = b'0';
        }
    }
    let digits = String::from_utf8(digits).ok()?;
    let (whole, kept) = digits.split_at_checked(digits.len() - places)?;
    let whole = whole
        .strip_prefix('0')
        .filter(|whole| !whole.is_empty())
        .unwrap_or(whole);
    Some(format!("{sign}{whole}.{kept}"))
}

fn put_float(row: &mut Vec<u8>, value: f64) -> Result<(), &'static str> {
    if !value.is_finite() {
        return Err("a Float that is NaN or an infinity, which Pietto does not have,");
    }
    // Either zero is 0.0, and every other text is the shortest that reads as its value.
    put_text(row, &pyvalue::float::repr(value + 0.0));
    Ok(())
}

/// The day `days` after 1970-01-01.
fn day(days: i64) -> Result<String, &'static str> {
    Date::from_ordinal(days.saturating_add(EPOCH))
        .map(|date| date.isoformat())
        .ok_or("a day outside the years 1 to 9999, which Pietto does not have,")
}

fn put_micros(row: &mut Vec<u8>, micros: i64) -> Result<(), &'static str> {
    let (seconds, micro) = (micros.div_euclid(1_000_000), micros.rem_euclid(1_000_000));
    let (days, second) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let (hour, minute, second) = (second / 3600, second / 60 % 60, second % 60);
    let day = day(days)?;
    put_text(
        row,
        &format!("{day} {hour:02}:{minute:02}:{second:02}.{micro:06}"),
    );
    Ok(())
}

/// A `Duration` as its seconds.
fn put_duration(row: &mut Vec<u8>, micros: i64) -> Result<(), &'static str> {
    if !(-MAX_DURATION..=MAX_DURATION).contains(&i128::from(micros)) {
        return Err("a Duration of 1000000000000 seconds or more, which Pietto does not have,");
    }
    let sign = if micros < 0 { "-" } else { "" };
    let (seconds, micro) = (micros.abs() / 1_000_000, micros.abs() % 1_000_000);
    put_text(row, &format!("{sign}{seconds}.{micro:06} s"));
    Ok(())
}

fn put(row: &mut Vec<u8>, array: &dyn Array, at: usize) -> Result<(), &'static str> {
    if array.is_null(at) || *array.data_type() == DataType::Null {
        row.push(0);
        return Ok(());
    }
    macro_rules! value {
        ($t:ty) => {
            array.as_primitive::<$t>().value(at)
        };
    }
    macro_rules! decimal {
        ($t:ty) => {
            put_number(row, &array.as_primitive::<$t>().value_as_string(at))
        };
    }
    // A saturated value is far outside what Pietto has.
    macro_rules! micros {
        ($unit:expr, $second:ty, $milli:ty, $micro:ty, $nano:ty, $finer:literal) => {
            match $unit {
                TimeUnit::Second => value!($second).saturating_mul(1_000_000),
                TimeUnit::Millisecond => value!($milli).saturating_mul(1000),
                TimeUnit::Microsecond => value!($micro),
                TimeUnit::Nanosecond if value!($nano) % 1000 != 0 => return Err($finer),
                TimeUnit::Nanosecond => value!($nano) / 1000,
            }
        };
    }
    match array.data_type() {
        DataType::Boolean => put_bool(row, array.as_boolean().value(at)),
        DataType::Int8 => put_number(row, &value!(Int8Type).to_string()),
        DataType::Int16 => put_number(row, &value!(Int16Type).to_string()),
        DataType::Int32 => put_number(row, &value!(Int32Type).to_string()),
        DataType::Int64 => put_number(row, &value!(Int64Type).to_string()),
        DataType::UInt8 => put_number(row, &value!(UInt8Type).to_string()),
        DataType::UInt16 => put_number(row, &value!(UInt16Type).to_string()),
        DataType::UInt32 => put_number(row, &value!(UInt32Type).to_string()),
        DataType::UInt64 => put_number(row, &value!(UInt64Type).to_string()),
        DataType::Decimal32(..) => decimal!(Decimal32Type),
        DataType::Decimal64(..) => decimal!(Decimal64Type),
        DataType::Decimal128(..) => decimal!(Decimal128Type),
        DataType::Decimal256(..) => decimal!(Decimal256Type),
        DataType::Float32 => put_float(row, f64::from(value!(Float32Type)))?,
        DataType::Float64 => put_float(row, value!(Float64Type))?,
        DataType::Utf8 => put_text(row, array.as_string::<i32>().value(at)),
        DataType::LargeUtf8 => put_text(row, array.as_string::<i64>().value(at)),
        DataType::Utf8View => put_text(row, array.as_string_view().value(at)),
        DataType::Binary => put_bytes(row, array.as_binary::<i32>().value(at)),
        DataType::LargeBinary => put_bytes(row, array.as_binary::<i64>().value(at)),
        DataType::BinaryView => put_bytes(row, array.as_binary_view().value(at)),
        DataType::FixedSizeBinary(16) => {
            let value = array.as_fixed_size_binary().value(at);
            let value = value.try_into().map_err(|_| "no UUID")?;
            put_text(row, &pyvalue::uuid::to_text(u128::from_be_bytes(value)));
        }
        DataType::Date32 => put_text(row, &day(i64::from(value!(Date32Type)))?),
        DataType::Timestamp(unit, _) => {
            let micros = micros!(
                unit,
                TimestampSecondType,
                TimestampMillisecondType,
                TimestampMicrosecondType,
                TimestampNanosecondType,
                "a time finer than a microsecond, which Pietto does not have,"
            );
            put_micros(row, micros)?;
        }
        DataType::Duration(unit) => {
            let micros = micros!(
                unit,
                DurationSecondType,
                DurationMillisecondType,
                DurationMicrosecondType,
                DurationNanosecondType,
                "a Duration finer than a microsecond, which Pietto does not have,"
            );
            put_duration(row, micros)?;
        }
        DataType::Dictionary(..) => {
            let dictionary = array.as_any_dictionary();
            let mut key = Vec::new();
            put(&mut key, dictionary.keys(), at)?;
            let key = key
                .get(VALUE_START..)
                .and_then(|key| std::str::from_utf8(key).ok());
            let key = key.and_then(|key| key.parse().ok());
            let key = key.filter(|key| *key < dictionary.values().len());
            put(
                row,
                dictionary.values().as_ref(),
                key.ok_or("a value without its dictionary")?,
            )?;
        }
        _ => return Err("a value of an unknown type"),
    }
    Ok(())
}

fn put_bool(row: &mut Vec<u8>, value: bool) {
    put_text(row, if value { "true" } else { "false" });
}

/// The value of a CSV cell; None where the text is none of the type.
fn parsed(row: &mut Vec<u8>, text: &str, cell: Cell) -> Option<()> {
    match cell {
        Cell::Bool => match text.to_ascii_lowercase().as_str() {
            "t" | "true" | "1" => put_bool(row, true),
            "f" | "false" | "0" => put_bool(row, false),
            _ => return None,
        },
        Cell::Int => put_number(row, &text.parse::<i64>().ok()?.to_string()),
        Cell::Decimal => {
            let value = PyDecimal::from_literal(text)?;
            let (_, digits, exponent) = value.as_tuple();
            if digits.len() > MAX_DIGITS || exponent.unsigned_abs() > MAX_DIGITS as u64 {
                return None;
            }
            put_number(row, &value.format_f());
        }
        Cell::Float => {
            // The grammar of a number, without Rust's `inf` and `nan`.
            PyDecimal::from_literal(text)?;
            put_float(row, text.parse().ok()?).ok()?;
        }
        Cell::Text => put_text(row, text),
        Cell::Uuid => {
            let value = pyvalue::uuid::to_text(pyvalue::uuid::parse(&PyStr::from(text)).ok()?);
            if !value.eq_ignore_ascii_case(text) {
                return None;
            }
            put_text(row, &value);
        }
        Cell::Date => put_text(row, &date(text)?),
        Cell::Timestamp => {
            let value = time(text)?.isoformat(' ', Timespec::Microseconds);
            put_text(row, &value);
        }
        // Without its offset from UTC a time is no point in time.
        Cell::Instant => {
            let zone = text.rfind(['+', '-', 'Z']).filter(|at| *at > 10)?;
            let (value, zone) = (time(text.get(..zone)?)?, text.get(zone..)?);
            // No database writes a part of a second here, and Python drops one below a second.
            if zone.contains(['.', ',']) {
                return None;
            }
            let offset =
                Datetime::fromisoformat(&PyStr::from(format!("2000-01-01T00:00:00{zone}")));
            let days = value.date.to_ordinal() - EPOCH;
            let minutes = (days * 24 + i64::from(value.hour)) * 60 + i64::from(value.minute);
            let seconds = minutes * 60 + i64::from(value.second);
            let micros = seconds * 1_000_000 + i64::from(value.microsecond);
            put_micros(row, micros - offset.ok()?.utcoffset?).ok()?;
        }
    }
    Some(())
}

/// A `YYYY-MM-DD HH:MM:SS` time that exists, with up to six decimals.
fn time(text: &str) -> Option<Datetime> {
    let (day, time) = (date(text.get(..10)?)?, text.get(10..)?);
    let time = time.strip_prefix([' ', 'T'])?;
    let shape = |(at, byte): (usize, u8)| match at {
        2 | 5 => byte == b':',
        8 => byte == b'.',
        _ => byte.is_ascii_digit(),
    };
    if !matches!(time.len(), 8 | 10..=15) || !time.bytes().enumerate().all(shape) {
        return None;
    }
    Datetime::fromisoformat(&PyStr::from(format!("{day}T{time}"))).ok()
}

/// A `YYYY-MM-DD` date that exists.
fn date(text: &str) -> Option<String> {
    let date = Date::fromisoformat(&PyStr::from(text)).ok()?.isoformat();
    (date == text).then_some(date)
}

/// The values of an encoded row, Bytes in hexadecimal digits.
fn shown(mut row: &[u8], kinds: &[Kind]) -> Vec<Option<String>> {
    let mut values = Vec::with_capacity(kinds.len());
    for kind in kinds {
        let Some((1, rest)) = row.split_first() else {
            row = row.get(1..).unwrap_or_default();
            values.push(None);
            continue;
        };
        let (length, rest) = rest.split_first_chunk().unwrap_or((&[0; 8], &[]));
        let length = u64::from_be_bytes(*length) as usize;
        let (value, rest) = rest.split_at_checked(length).unwrap_or_default();
        values.push(Some(if *kind == Kind::Bytes {
            value.iter().map(|byte| format!("{byte:02x}")).collect()
        } else {
            String::from_utf8_lossy(value).into_owned()
        }));
        row = rest;
    }
    values
}

/// The text of a CSV file from its next record on.
struct Csv<'t>(&'t str);

impl Csv<'_> {
    /// The next record: each value and whether it stood in quotes. None at the end.
    fn next(&mut self) -> Result<Option<Vec<(String, bool)>>, &'static str> {
        if self.0.is_empty() {
            return Ok(None);
        }
        let mut values = Vec::new();
        loop {
            let mut quoted = false;
            let mut value = String::new();
            while let Some(rest) = self.0.strip_prefix('"') {
                // A quote right after the end of a quoted part stands for one quote.
                if quoted {
                    value.push('"');
                }
                quoted = true;
                let end = rest
                    .find('"')
                    .ok_or("has a quoted value that does not end")?;
                value.push_str(&rest[..end]);
                self.0 = &rest[end + 1..];
            }
            if !quoted {
                let end = self.0.find([',', '\n', '\r', '"']).unwrap_or(self.0.len());
                value.push_str(&self.0[..end]);
                self.0 = &self.0[end..];
            }
            values.push((value, quoted));
            if let Some(rest) = self.0.strip_prefix(',') {
                self.0 = rest;
                continue;
            }
            let end = ["\r\n", "\n"]
                .iter()
                .find_map(|end| self.0.strip_prefix(end));
            match end {
                Some(rest) => self.0 = rest,
                None if self.0.is_empty() => {}
                None => {
                    return Err("has a quote or a carriage return inside a value without quotes");
                }
            }
            return Ok(Some(values));
        }
    }
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)] // tests
mod tests {
    use std::sync::Arc;

    use arrow_array::types::Int8Type;
    use arrow_array::{
        ArrayRef, BooleanArray, Date32Array, Decimal128Array, DictionaryArray,
        DurationMicrosecondArray, DurationNanosecondArray, DurationSecondArray, Float64Array,
        Int64Array, NullArray, StringArray, Time64MicrosecondArray, TimestampMicrosecondArray,
        TimestampNanosecondArray,
    };
    use arrow_ipc::writer::{FileWriter, StreamWriter};

    use super::*;

    fn batch(columns: Vec<(&str, ArrayRef)>) -> RecordBatch {
        RecordBatch::try_from_iter_with_nullable(columns.into_iter().map(|(n, c)| (n, c, true)))
            .unwrap()
    }

    fn file(batch: &RecordBatch) -> Vec<u8> {
        let mut writer = FileWriter::try_new(Vec::new(), &batch.schema()).unwrap();
        writer.write(batch).unwrap();
        writer.finish().unwrap();
        writer.into_inner().unwrap()
    }

    fn stream(batch: &RecordBatch) -> Vec<u8> {
        let mut writer = StreamWriter::try_new(Vec::new(), &batch.schema()).unwrap();
        writer.write(batch).unwrap();
        writer.finish().unwrap();
        writer.into_inner().unwrap()
    }

    fn compared(first: &RecordBatch, second: &RecordBatch, samples: usize) -> R<Compared> {
        let mut comparison = Comparison::default();
        comparison.arrow(file(first))?;
        comparison.arrow(stream(second))?;
        Ok(comparison.finish(samples))
    }

    fn floats(values: &[Option<f64>]) -> RecordBatch {
        batch(vec![("x", Arc::new(Float64Array::from(values.to_vec())))])
    }

    fn decimals(values: Vec<Option<i128>>, scale: i8) -> RecordBatch {
        let array = Decimal128Array::from(values);
        let array = array.with_precision_and_scale(38, scale).unwrap();
        batch(vec![("x", Arc::new(array))])
    }

    #[test]
    fn rows_compare_as_a_bag_under_pietto_equality() {
        let equal = |a: &RecordBatch, b: &RecordBatch| compared(a, b, 0).unwrap().only == [0, 0];
        // The order of the rows does not count, how often one appears does; NULL matches NULL.
        let first = floats(&[Some(-0.0), None, Some(1.5), None]);
        assert!(equal(&first, &floats(&[None, Some(1.5), None, Some(0.0)])));
        assert!(!equal(&first, &floats(&[None, Some(1.5), Some(0.0)])));
        // Decimals of two scales and an Int compare by value.
        let first = decimals(vec![Some(150), Some(-1000), Some(0), None], 2);
        assert!(equal(
            &first,
            &decimals(vec![None, Some(0), Some(-100_000), Some(15_000)], 4)
        ));
        assert!(!equal(
            &first,
            &decimals(vec![None, Some(0), Some(-100_000), Some(15_001)], 4)
        ));
        let whole = decimals(vec![Some(i128::from(i64::MAX) * 100), Some(1000)], 2);
        let ints: ArrayRef = Arc::new(Int64Array::from(vec![10, i64::MAX]));
        assert!(equal(&whole, &batch(vec![("y", ints)])));
        // Texts compare by code point: letter case, accents and spaces at the end count.
        let texts = |values: &[&str]| -> RecordBatch {
            batch(vec![("t", Arc::new(StringArray::from(values.to_vec())))])
        };
        for (a, b) in [("a", "A"), ("a", "a "), ("\u{e9}", "e\u{301}"), ("", " ")] {
            assert!(!equal(&texts(&[a]), &texts(&[b])), "{a:?} {b:?}");
        }
        let coded: DictionaryArray<Int8Type> = vec!["b", "a", "b"].into_iter().collect();
        assert!(equal(
            &texts(&["a", "b", "b"]),
            &batch(vec![("t", Arc::new(coded))])
        ));
        // A column that holds only NULL has no type of its own.
        let empty: ArrayRef = Arc::new(NullArray::new(2));
        assert!(equal(&batch(vec![("x", empty)]), &floats(&[None, None])));
        // Two units of one time.
        let micros: ArrayRef = Arc::new(TimestampMicrosecondArray::from(vec![-1, 1_000_001]));
        let nanos: ArrayRef = Arc::new(TimestampNanosecondArray::from(vec![1_000_001_000, -1000]));
        assert!(equal(
            &batch(vec![("x", micros)]),
            &batch(vec![("x", nanos)])
        ));
        // One time in two time zones.
        let times = TimestampMicrosecondArray::from(vec![-1, 1_000_001]);
        let [utc, tokyo]: [ArrayRef; 2] =
            ["UTC", "Asia/Tokyo"].map(|zone| Arc::new(times.clone().with_timezone(zone)) as _);
        assert!(equal(&batch(vec![("x", utc)]), &batch(vec![("x", tokyo)])));
        for (name, zoned) in [("TIMESTAMP_NS", false), ("TIMESTAMPTZ_NS", true)] {
            let kind = if zoned {
                Kind::Instant
            } else {
                Kind::Timestamp
            };
            assert_eq!(Kind::of_duckdb(name), Some(kind));
        }
    }

    #[test]
    fn a_difference_is_counted_and_shown_only_on_request() {
        let table = |ids: Vec<i64>, names: Vec<Option<&str>>, days: Vec<i32>| {
            batch(vec![
                ("id", Arc::new(Int64Array::from(ids))),
                ("name", Arc::new(StringArray::from(names))),
                ("day", Arc::new(Date32Array::from(days))),
            ])
        };
        let first = table(
            vec![1, 1, 1, 2],
            vec![Some("a"), Some("a"), Some("a"), None],
            vec![0; 4],
        );
        let second = table(
            vec![1, 2, 3],
            vec![Some("a"), Some("b"), None],
            vec![0, 0, -719_162],
        );
        let found = compared(&first, &second, 0).unwrap();
        assert_eq!(
            (found.rows, found.only, found.samples.len()),
            ([4, 3], [3, 2], 0)
        );
        let found = compared(&first, &second, 9).unwrap();
        let text = |t: &str| Some(t.to_owned());
        let sample = |first, count, values: [Option<String>; 3]| Sample {
            first,
            count,
            values: values.to_vec(),
        };
        assert_eq!(
            found.samples,
            [
                sample(true, 2, [text("1"), text("a"), text("1970-01-01")]),
                sample(true, 1, [text("2"), None, text("1970-01-01")]),
                sample(false, 1, [text("2"), text("b"), text("1970-01-01")]),
                sample(false, 1, [text("3"), None, text("0001-01-01")]),
            ]
        );
        assert_eq!(
            compared(&first, &second, 2).unwrap().samples,
            found.samples[..2]
        );
    }

    #[test]
    fn durations_compare_by_their_length() {
        let column = |array: ArrayRef| batch(vec![("x", array)]);
        let micros =
            |values: &[i64]| column(Arc::new(DurationMicrosecondArray::from(values.to_vec())));
        let nanos = |value: i64| column(Arc::new(DurationNanosecondArray::from(vec![value])));
        let seconds = column(Arc::new(DurationSecondArray::from(vec![-90, 60])));
        let same = compared(&micros(&[60_000_000, -90_000_000]), &seconds, 0).unwrap();
        assert_eq!((same.only, same.columns[0].2), ([0, 0], "Duration"));
        let most = i64::try_from(MAX_DURATION).unwrap();
        let longest = micros(&[most, -most]);
        assert_eq!(compared(&longest, &longest, 0).unwrap().only, [0, 0]);
        let found = compared(&micros(&[-1]), &nanos(1_500_000_000), 2).unwrap();
        let shown: Vec<_> = found
            .samples
            .iter()
            .map(|s| s.values[0].as_deref())
            .collect();
        assert_eq!(shown, [Some("1.500000 s"), Some("-0.000001 s")]);
        let refused = |b: &RecordBatch| compared(&micros(&[1]), b, 0).unwrap_err().0;
        assert_eq!(refused(&nanos(1)), "result_value");
        for value in [most + 1, i64::MIN] {
            assert_eq!(refused(&micros(&[value])), "result_value");
        }
        // Not with the number of its microseconds.
        let ints = column(Arc::new(Int64Array::from(vec![1])));
        assert_eq!(refused(&ints), "result_columns");
    }

    #[test]
    fn a_value_that_pietto_lacks_and_columns_that_do_not_match_are_refused() {
        let kind = |a: &RecordBatch, b: &RecordBatch| compared(a, b, 0).unwrap_err().0;
        let one = floats(&[Some(1.0)]);
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(kind(&one, &floats(&[None, Some(value)])), "result_value");
        }
        let nanos: ArrayRef = Arc::new(TimestampNanosecondArray::from(vec![1]));
        assert_eq!(kind(&batch(vec![("x", nanos)]), &one), "result_value");
        let far: ArrayRef = Arc::new(Date32Array::from(vec![i32::MAX]));
        assert_eq!(kind(&batch(vec![("x", far)]), &one), "result_value");
        let ints: ArrayRef = Arc::new(Int64Array::from(vec![1]));
        assert_eq!(
            kind(&one, &batch(vec![("x", ints.clone())])),
            "result_columns"
        );
        let two = batch(vec![("x", ints.clone()), ("y", ints)]);
        assert_eq!(kind(&two, &one), "result_columns");
        let plain = TimestampMicrosecondArray::from(vec![1]);
        let zoned = batch(vec![("x", Arc::new(plain.clone().with_timezone("UTC")))]);
        let plain = batch(vec![("x", Arc::new(plain))]);
        assert_eq!(kind(&zoned, &plain), "result_columns");
        // The type is refused before a batch is read.
        let time = Time64MicrosecondArray::from(vec![1]);
        let mut cut = stream(&batch(vec![("x", Arc::new(time))]));
        cut.truncate(cut.len() - 100);
        let refused = Comparison::default().arrow(cut).unwrap_err();
        assert_eq!(refused.0, "result_columns");
    }

    #[test]
    fn named_columns_are_rounded_in_both_files() {
        for (plain, places, value) in [
            ("0.5", 0, "1."),
            ("-0.4", 0, "-0."),
            ("99.995", 2, "100.00"),
            ("-9.95", 1, "-10.0"),
            ("0.0449", 2, "0.04"),
            ("12.345", 2, "12.35"),
        ] {
            assert_eq!(rounded(plain, places).as_deref(), Some(value), "{plain}");
        }
        assert_eq!(rounded("12.34", 2), None);
        assert_eq!(rounded("12", 0), None);
        let read = |names: &[(&str, usize)], a: Vec<Option<i128>>, b: Vec<Option<i128>>| {
            let names = names.iter().map(|(name, n)| ((*name).to_owned(), *n));
            let mut comparison = Comparison::new(names.collect(), &|| false);
            comparison.arrow(stream(&decimals(a, 6)))?;
            comparison.arrow(file(&decimals(b, 3)))?;
            Ok::<_, Refused>(comparison.finish(9))
        };
        let (a, b) = (
            vec![Some(1_234_500), None, Some(-400)],
            vec![Some(1235), None, Some(0)],
        );
        let found = read(&[("x", 3)], a.clone(), b.clone()).unwrap();
        assert_eq!(found.only, [0, 0], "{found:?}");
        assert_eq!(read(&[], a.clone(), b.clone()).unwrap().only, [2, 2]);
        assert_eq!(
            read(&[("x", 4)], a.clone(), b.clone()).unwrap().only,
            [2, 2]
        );
        assert_eq!(read(&[("y", 3)], a, b).unwrap_err().0, "result_columns");
        // A Float is not rounded, a name that two columns have names neither, and a CSV file rounds.
        let kind = |names: &str, data: RecordBatch| {
            let mut comparison = Comparison::new(vec![(names.to_owned(), 1)], &|| false);
            comparison.arrow(stream(&data)).unwrap_err().0
        };
        assert_eq!(kind("x", floats(&[Some(1.0)])), "result_columns");
        let int: ArrayRef = Arc::new(Int64Array::from(vec![1]));
        let schema = arrow_schema::Schema::new(vec![Field::new("x", DataType::Int64, true); 2]);
        let two = RecordBatch::try_new(Arc::new(schema), vec![int.clone(), int]).unwrap();
        assert_eq!(kind("x", two), "result_columns");
        let mut comparison = Comparison::new(vec![("d".to_owned(), 1)], &|| false);
        for text in ["i,d\n1,0.25\n,\n", "i,d\n,\n1,3e-1\n"] {
            let read = comparison.csv(text.as_bytes().to_vec(), &domains());
            read.unwrap();
        }
        assert_eq!(comparison.finish(0).only, [0, 0]);
    }

    fn domains() -> Vec<(String, String)> {
        [
            ("i", "int_range"),
            ("d", "decimal"),
            ("f", "finite_float"),
            ("t", "text"),
            ("b", "bool01"),
            ("day", "date"),
            ("at", "timestamp"),
            ("z", "instant"),
            ("u", "uuid"),
            ("j", "json"),
            ("raw", "bytes"),
        ]
        .map(|(name, domain)| (name.to_owned(), domain.to_owned()))
        .to_vec()
    }

    fn csv(text: &str) -> R<Comparison<'static>> {
        let mut comparison = Comparison::default();
        comparison.csv(text.as_bytes().to_vec(), &domains())?;
        Ok(comparison)
    }

    #[test]
    fn a_csv_file_reads_as_its_contract_types_it() {
        let mut one = csv("t,i,d,f,b,day,at,u\r\n\
             \"a\"\"b,\nc\",+7,1.50,-0.0,t,2024-02-29,2024-02-29 01:02:03,0000000A-0000-0000-0000-000000000000\r\n\
             ,,,,,,,\n\"\",0,0E-10,1e3,FALSE,0001-01-01,9999-12-31T23:59:59.5,\n")
        .unwrap();
        let two = "\u{feff}t,i,d,f,b,day,at,u\n\"\",0,-0.00,1000,0,0001-01-01,9999-12-31 23:59:59.500000,\n,,,,,,,\n\
             \"a\"\"b,\nc\",7,15e-1,0,True,2024-02-29,2024-02-29 01:02:03.000,0000000a-0000-0000-0000-000000000000";
        one.csv(two.as_bytes().to_vec(), &domains()).unwrap();
        let found = one.finish(9);
        assert_eq!((found.rows, found.only), ([3, 3], [0, 0]), "{found:?}");
        // One point in time by any offset, as PostgreSQL, DuckDB and Python write it, and as Arrow.
        let mut zoned = csv("z\n2024-03-10 07:00:00.5+00\n1969-12-31T19:59:59-04:00\n").unwrap();
        let offsets = "z\n1970-01-01 05:29:59+05:30\n2024-03-10 07:00:00.500000Z\n";
        zoned.csv(offsets.as_bytes().to_vec(), &domains()).unwrap();
        assert_eq!(zoned.finish(0).only, [0, 0]);
        let mut zoned = csv("z\n0001-01-01 00:00:00-04:56:02\n").unwrap();
        let micros = TimestampMicrosecondArray::from(vec![-62_135_579_038_000_000]);
        let column: ArrayRef = Arc::new(micros.with_timezone("UTC"));
        zoned.arrow(file(&batch(vec![("z", column)]))).unwrap();
        assert_eq!(zoned.finish(0).only, [0, 0]);
        // An empty line of a file with one column is one NULL; the empty text is no NULL.
        let mut one = csv("t\n\n\"\"\n").unwrap();
        let mut writer = Vec::new();
        writer.extend(file(&batch(vec![(
            "t",
            Arc::new(StringArray::from(vec![Some(""), None])),
        )])));
        one.arrow(writer).unwrap();
        assert_eq!(one.finish(0).only, [0, 0]);
    }

    #[test]
    fn a_csv_file_that_does_not_read_is_refused_without_its_values() {
        for (text, kind) in [
            ("", "file_read"),
            ("t\n\"a", "file_read"),
            ("t\na\"b\n", "file_read"),
            ("t\n\"a\"b\n", "file_read"),
            ("t\na\rb\n", "file_read"),
            ("t,i\nsecret\n", "file_read"),
            ("t\nsecret,1\n", "file_read"),
            ("t,unknown\n", "result_columns"),
            // No header: its first row is not shown.
            ("secret,1\n2,3\n", "result_columns"),
            ("t,\"secret\"\n", "result_columns"),
            ("j\n", "result_columns"),
            ("raw\n", "result_columns"),
            ("i\nsecret\n", "result_value"),
            ("i\n1.0\n", "result_value"),
            ("i\n9223372036854775808\n", "result_value"),
            ("i\n\"\"\n", "result_value"),
            ("d\nNaN\n", "result_value"),
            ("d\n1_000\n", "result_value"),
            ("d\n1e1001\n", "result_value"),
            ("f\nnan\n", "result_value"),
            ("f\n1e999\n", "result_value"),
            ("b\nyes\n", "result_value"),
            // No offset, no such offset, no such time, and a time of the year 0.
            ("z\n2024-01-01 00:00:00\n", "result_value"),
            ("z\n2024-01-01\n", "result_value"),
            ("z\n2024-01-01 00:00:00+24\n", "result_value"),
            ("z\n2024-01-01 00:00:00 +00\n", "result_value"),
            ("z\n2024-02-30 00:00:00+00\n", "result_value"),
            ("z\n0001-01-01 00:00:00+01\n", "result_value"),
            ("day\n2023-02-29\n", "result_value"),
            ("day\n20240101\n", "result_value"),
            ("at\n2024-01-01 00:00\n", "result_value"),
            ("at\n2024-01-01 00:00:00+00\n", "result_value"),
            ("at\n2024-01-01 00:00:00.1234567\n", "result_value"),
            ("at\n2024-01-01 24:00:00\n", "result_value"),
            (
                "u\n{00000000-0000-0000-0000-000000000000}\n",
                "result_value",
            ),
        ] {
            let refused = csv(text).map(|_| ()).expect_err(text);
            assert_eq!(refused.0, kind, "{text:?}: {}", refused.1);
            assert!(!refused.1.contains("secret"), "{}", refused.1);
        }
        // The message names a way that works: no format brings a Json to a comparison.
        for (text, way) in [
            ("t,secret\n", "Column 2 of the header"),
            ("j\n", "domain text"),
            ("raw\n", "Arrow"),
        ] {
            let message = csv(text).map(|_| ()).expect_err(text).1;
            assert!(message.contains(way), "{message}");
        }
    }

    /// What the reader of a Parquet file says of a column reaches the user under its name, and a
    /// column that holds only NULL compares with every kind.
    #[test]
    fn the_columns_of_a_parquet_file() {
        let nulls: ArrayRef = Arc::new(NullArray::new(2));
        let nulls = batch(vec![("x", nulls)]);
        let mut comparison = Comparison::default();
        let columns = vec![("x".to_owned(), Ok("\"NULL\"".to_owned()))];
        let nothing = Some(vec![1, 2, 3]); // no Arrow schema: it says nothing
        comparison
            .parquet(columns, nothing, [Ok(nulls)].into_iter())
            .unwrap();
        comparison.arrow(file(&floats(&[None, None]))).unwrap();
        assert_eq!(comparison.finish(0).only, [0, 0]);
        let columns = vec![("x".to_owned(), Err("is not what it says"))];
        let refused = Comparison::default().parquet(columns, None, std::iter::empty());
        let message = "Column x is not what it says.".to_owned();
        assert_eq!(refused, Err(("result_columns", message)));
        // Only the Arrow schema of its writer tells a duration from an integer.
        let whole = batch(vec![("x", Arc::new(DurationSecondArray::from(vec![1])))]);
        let columns = vec![("x".to_owned(), Ok("BIGINT".to_owned()))];
        let read = |schema: Option<Vec<u8>>| {
            Comparison::default().parquet(columns.clone(), schema, std::iter::empty())
        };
        assert_eq!(read(None), Ok(()));
        let refused = read(Some(stream(&whole))).unwrap_err();
        assert!(refused.1.contains("is a duration"), "{}", refused.1);
    }

    #[test]
    fn a_comparison_stops_when_it_is_interrupted() {
        let rows = |n: usize| stream(&floats(&vec![None; n]));
        let text = |n: usize| format!("i\n{}", "1\n".repeat(n)).into_bytes();
        let ask = usize::try_from(ASK_ROWS).unwrap();
        let mut asked = Comparison::new(Vec::new(), &|| true);
        assert_eq!(asked.arrow(rows(ask - 1)), Ok(()));
        assert_eq!(asked.arrow(rows(ask)).unwrap_err().0, "interrupted");
        let mut asked = Comparison::new(Vec::new(), &|| true);
        assert_eq!(
            asked.csv(text(ask), &domains()).unwrap_err().0,
            "interrupted"
        );
        // A few rows can take as long.
        let mut asked = Comparison::new(Vec::new(), &|| true);
        assert_eq!(asked.reads(ASK_BYTES - 1), Ok(()));
        assert_eq!(asked.reads(1).unwrap_err().0, "interrupted");
        let mut asked = Comparison::new(Vec::new(), &|| false);
        assert_eq!(asked.arrow(rows(ask)), Ok(()));
    }

    /// No cut and no changed byte brings the reader down.
    #[test]
    fn a_damaged_arrow_file_is_read_or_refused() {
        let coded: DictionaryArray<Int8Type> = vec!["b", "a", "b"].into_iter().collect();
        let whole = batch(vec![
            (
                "i",
                Arc::new(Int64Array::from(vec![Some(1), None, Some(3)])),
            ),
            ("t", Arc::new(StringArray::from(vec!["x", "yy", ""]))),
            ("b", Arc::new(BooleanArray::from(vec![true, false, true]))),
            ("c", Arc::new(coded)),
        ]);
        let read = |data: &[u8]| Comparison::default().arrow(data.to_vec());
        for data in [file(&whole), stream(&whole)] {
            read(&data).unwrap();
            for at in 0..data.len() {
                let _ = read(&data[..at]);
                for byte in [0, 1, 0x7f, 0x80, 0xff] {
                    let mut changed = data.clone();
                    changed[at] = byte;
                    let _ = read(&changed);
                }
            }
        }
        assert_eq!(read(&file(&whole)[..200]).unwrap_err().0, "file_read");
    }

    /// The time and the memory that a file takes do not follow from its size.
    #[test]
    fn a_small_file_with_too_many_rows_is_refused() {
        let nulls: ArrayRef = Arc::new(NullArray::new(1 << 40));
        let many = stream(&batch(vec![("x", nulls)]));
        assert!(many.len() < 1000);
        let refused = Comparison::default().arrow(many).unwrap_err();
        assert_eq!(refused.0, "file_read");
        let mut comparison = Comparison::default();
        assert_eq!(comparison.reads(MAX_READ), Ok(()));
        assert_eq!(comparison.reads(1).unwrap_err().0, "file_read");
    }
}

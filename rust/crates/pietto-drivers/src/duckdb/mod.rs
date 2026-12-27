//! `duckdb_arrow`: the duckdb 2.0.1 Python package as
//! `pietto.execution._duckdb` drives it: `duckdb.connect(":memory:")`,
//! `connection.sql(text).fetchall()`, `connection.execute(text)`,
//! `connection.register(name, table)` / `unregister(name)`,
//! `connection.sql(text, params=...).to_arrow_reader(batch_rows)` with its
//! `read_next_batch()` and `close()`, `connection.interrupt()` from another
//! thread, and `connection.close()`, with the package's exception class names.
//!
//! The session lives on its own thread, which owns the engine connection and
//! the open reader's statement (a statement borrows its connection), so a
//! [`Connection`] and its open reader are one plain value the caller keeps
//! between batches; every call is a request to that thread and waits for its
//! reply. An interrupt goes straight to the engine and is recorded for the
//! open reader.

mod parquet;
mod session;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

pub use duckdb::arrow;
use duckdb::arrow::array::{Array, AsArray};
use duckdb::arrow::datatypes::{
    DataType, Date32Type, Decimal128Type, Float32Type, Float64Type, Int8Type, Int16Type, Int32Type,
    Int64Type, TimeUnit, TimestampMicrosecondType, UInt8Type, UInt16Type, UInt32Type, UInt64Type,
};
use duckdb::arrow::record_batch::RecordBatch;
use pyvalue::datetime::Datetime;
use pyvalue::decimal::DecimalValue;
use pyvalue::{PyInt, PyStr};

use crate::value::{Tz, Value, from_ordinal};
pub use parquet::{
    ParquetColumn, ParquetRows, ParquetValues, confined, parquet_columns, parquet_rows,
};
use session::{Reply, Request};

/// An error as the Python package raises it: `type(error).__name__` and its
/// text (Pietto reads only the class).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuckError {
    /// The exception class name.
    pub class: &'static str,
    /// The message.
    pub message: String,
}

impl DuckError {
    fn new(class: &'static str, message: impl Into<String>) -> Self {
        Self {
            class,
            message: message.into(),
        }
    }

    /// An engine error by its `<type> Error: ` prefix, as
    /// `duckdb-python` 2.0.1 `PyThrowException` maps the engine's exception
    /// type (`src/common/exceptions.cpp`); a type it does not map is `Error`.
    fn engine(error: &duckdb::Error) -> Self {
        let message = match error {
            duckdb::Error::DuckDBFailure(_, Some(text)) => text.clone(),
            // The package checks the count itself (`Values were not provided ...`).
            duckdb::Error::InvalidParameterCount(..) => {
                return Self::new("InvalidInputException", error.to_string());
            }
            other => other.to_string(),
        };
        let class = message
            .split_once(" Error: ")
            .and_then(|(kind, _)| ENGINE_CLASSES.iter().find(|(k, _)| *k == kind))
            .map_or("Error", |(_, class)| class);
        Self::new(class, message)
    }
}

/// `Exception::ExceptionTypeToString` of DuckDB v2.0 to the Python class.
const ENGINE_CLASSES: &[(&str, &str)] = &[
    ("HTTP", "HTTPException"),
    ("Catalog", "CatalogException"),
    ("FATAL", "FatalException"),
    ("INTERRUPT", "InterruptException"),
    ("Permission", "PermissionException"),
    ("Sequence", "SequenceException"),
    ("Dependency", "DependencyException"),
    ("Out of Range", "OutOfRangeException"),
    ("Conversion", "ConversionException"),
    ("Mismatch Type", "TypeMismatchException"),
    ("TransactionContext", "TransactionException"),
    ("Out of Memory", "OutOfMemoryException"),
    ("Connection", "ConnectionException"),
    ("Resource In Use", "ResourceInUseException"),
    ("Serialization", "SerializationException"),
    ("Constraint", "ConstraintException"),
    ("INTERNAL", "InternalException"),
    ("Parser", "ParserException"),
    ("Syntax", "SyntaxException"),
    ("IO", "IOException"),
    ("Binder", "BinderException"),
    ("Invalid Input", "InvalidInputException"),
    ("Invalid type", "InvalidTypeException"),
    ("Not implemented", "NotImplementedException"),
];

/// `connection.interrupt()`, usable from any thread: the engine's interrupt,
/// recorded for the open reader, which hands out the rows it holds without
/// asking the engine.
pub struct InterruptHandle {
    engine: Arc<duckdb::InterruptHandle>,
    requested: AtomicBool,
}

impl InterruptHandle {
    /// Interrupts the running statement.
    pub fn interrupt(&self) {
        self.requested.store(true, Ordering::SeqCst);
        self.engine.interrupt();
    }
}

/// A statement parameter as Pietto passes it (a `Decimal` goes as its text).
#[derive(Clone, Debug, PartialEq)]
pub enum Param {
    /// `None`.
    None,
    /// `bool`.
    Bool(bool),
    /// `int` within int64.
    Int(i64),
    /// `float`.
    Float(f64),
    /// `str`.
    Text(String),
    /// UUID in network byte order.
    Uuid([u8; 16]),
    /// `datetime.date`, days from 1970-01-01.
    Date(i32),
    /// A naive `datetime.datetime`, microseconds from 1970-01-01.
    Timestamp(i64),
}

/// `duckdb.DuckDBPyConnection` with at most one open Arrow reader.
pub struct Connection {
    requests: Sender<Request>,
    replies: Receiver<Reply>,
    interrupt: Arc<InterruptHandle>,
    thread: Option<JoinHandle<()>>,
}

impl Connection {
    /// `duckdb.connect(database)`.
    pub fn connect(database: &str) -> Result<Self, DuckError> {
        let (requests, inbox) = channel();
        let (outbox, replies) = channel();
        let database = database.to_owned();
        let thread = std::thread::Builder::new()
            .name("pietto-duckdb".into())
            .spawn(move || session::serve(&database, &inbox, &outbox))
            .map_err(|e| DuckError::new("RuntimeError", e.to_string()))?;
        match replies.recv() {
            Ok(Reply::Opened(Ok(interrupt))) => Ok(Self {
                requests,
                replies,
                interrupt,
                thread: Some(thread),
            }),
            Ok(Reply::Opened(Err(error))) => {
                let _ = thread.join();
                Err(error)
            }
            _ => Err(DuckError::new("RuntimeError", "the session thread ended")),
        }
    }

    fn call(&self, request: Request) -> Reply {
        if self.requests.send(request).is_err() {
            return Reply::Done(Err(closed()));
        }
        self.replies
            .recv()
            .unwrap_or_else(|_| Reply::Done(Err(closed())))
    }

    fn done(&self, request: Request) -> Result<(), DuckError> {
        match self.call(request) {
            Reply::Done(result) => result,
            _ => unreachable!("a request answered out of turn"),
        }
    }

    /// `connection.sql(text).fetchall()`.
    pub fn fetchall(&self, sql: &str) -> Result<Vec<Vec<Value>>, DuckError> {
        match self.call(Request::Fetchall(sql.to_owned())) {
            Reply::Rows(result) => result,
            Reply::Done(Err(error)) => Err(error),
            _ => unreachable!("a request answered out of turn"),
        }
    }

    /// `connection.execute(text)`, its result not read.
    pub fn execute(&self, sql: &str) -> Result<(), DuckError> {
        self.done(Request::Execute(sql.to_owned()))
    }

    /// `connection.register(name, table)` for a table of one record batch,
    /// which may have rows and no column:
    /// a temporary view `name` over a scan of the batch, which the session
    /// keeps until `unregister(name)` or `close()`.
    pub fn register(&self, name: &str, batch: RecordBatch) -> Result<(), DuckError> {
        self.done(Request::Register(name.to_owned(), batch))
    }

    /// `connection.unregister(name)`: the view is dropped and its batch
    /// released; an unknown name is no error.
    pub fn unregister(&self, name: &str) -> Result<(), DuckError> {
        self.done(Request::Unregister(name.to_owned()))
    }

    /// `connection.sql(text, params=...).to_arrow_reader(batch_rows)`: the
    /// statement runs until its first rows are ready; batches then have up to
    /// `batch_rows` rows each, cut as the package cuts them per run of the
    /// engine's chunks, their bit-packed buffers as DuckDB's Arrow export
    /// writes them.
    pub fn open_reader(
        &self,
        sql: &str,
        params: &[Param],
        batch_rows: usize,
    ) -> Result<(), DuckError> {
        self.done(Request::OpenReader(
            sql.to_owned(),
            params.to_vec(),
            batch_rows,
        ))
    }

    /// `reader.read_next_batch()`: `None` where it raises `StopIteration`.
    pub fn read_next_batch(&self) -> Result<Option<RecordBatch>, DuckError> {
        match self.call(Request::ReadNext) {
            Reply::Batch(result) => result,
            Reply::Done(Err(error)) => Err(error),
            _ => unreachable!("a request answered out of turn"),
        }
    }

    /// `reader.close()`.
    pub fn close_reader(&self) -> Result<(), DuckError> {
        self.done(Request::CloseReader)
    }

    /// The handle of `connection.interrupt()`, usable from any thread.
    #[must_use]
    pub fn interrupt_handle(&self) -> Arc<InterruptHandle> {
        Arc::clone(&self.interrupt)
    }

    /// `connection.close()`; calls after it raise `ConnectionException`.
    pub fn close(&mut self) -> Result<(), DuckError> {
        if self.thread.is_none() {
            return Ok(());
        }
        let result = self.done(Request::Close);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        result
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if self.thread.is_some() {
            let _ = self.close();
        }
    }
}

fn closed() -> DuckError {
    DuckError::new(
        "ConnectionException",
        "Connection Error: Connection already closed!",
    )
}

/// `array[row].as_py()` as PyArrow 26.0.1 returns it for the types DuckDB
/// exports; the `Err` is the Python exception class.
pub fn cell(array: &dyn Array, row: usize) -> Result<Value, &'static str> {
    if array.is_null(row) || array.data_type() == &DataType::Null {
        return Ok(Value::None);
    }
    let int = |v: i64| Ok(Value::Int(PyInt::from(v)));
    match array.data_type() {
        DataType::Boolean => Ok(Value::Bool(array.as_boolean().value(row))),
        DataType::Int8 => int(i64::from(array.as_primitive::<Int8Type>().value(row))),
        DataType::Int16 => int(i64::from(array.as_primitive::<Int16Type>().value(row))),
        DataType::Int32 => int(i64::from(array.as_primitive::<Int32Type>().value(row))),
        DataType::Int64 => int(array.as_primitive::<Int64Type>().value(row)),
        DataType::UInt8 => int(i64::from(array.as_primitive::<UInt8Type>().value(row))),
        DataType::UInt16 => int(i64::from(array.as_primitive::<UInt16Type>().value(row))),
        DataType::UInt32 => int(i64::from(array.as_primitive::<UInt32Type>().value(row))),
        DataType::UInt64 => Ok(Value::Int(PyInt::from(i128::from(
            array.as_primitive::<UInt64Type>().value(row),
        )))),
        DataType::Float32 => Ok(Value::Float(f64::from(
            array.as_primitive::<Float32Type>().value(row),
        ))),
        DataType::Float64 => Ok(Value::Float(array.as_primitive::<Float64Type>().value(row))),
        DataType::Utf8 => Ok(Value::Str(PyStr::from(array.as_string::<i32>().value(row)))),
        DataType::LargeUtf8 => Ok(Value::Str(PyStr::from(array.as_string::<i64>().value(row)))),
        DataType::Binary => Ok(Value::Bytes(array.as_binary::<i32>().value(row).to_vec())),
        DataType::Date32 => {
            // date(1970, 1, 1) + timedelta(days=v)
            let days = i64::from(array.as_primitive::<Date32Type>().value(row));
            Ok(Value::Date(
                from_ordinal(UNIX_EPOCH_ORDINAL + days).ok_or("OverflowError")?,
            ))
        }
        DataType::Timestamp(TimeUnit::Microsecond, tz) => {
            let us = array.as_primitive::<TimestampMicrosecondType>().value(row);
            let utc = match tz.as_deref() {
                None => false,
                Some("UTC") => true,
                // shortcut: other zones need their offsets; DuckDB exports TIMESTAMPTZ as UTC.
                Some(_) => return Err("NotImplementedError"),
            };
            let days = us.div_euclid(86_400_000_000);
            let rest = us.rem_euclid(86_400_000_000);
            let date = from_ordinal(UNIX_EPOCH_ORDINAL + days).ok_or("OverflowError")?;
            let secs = rest / 1_000_000;
            let t = Datetime {
                date,
                hour: (secs / 3600) as u32,
                minute: (secs / 60 % 60) as u32,
                second: (secs % 60) as u32,
                microsecond: (rest % 1_000_000) as u32,
                utcoffset: utc.then_some(0),
            };
            // PyArrow 26 attaches zoneinfo.ZoneInfo('UTC'), as for postgres_adbc.
            Ok(Value::Datetime(t, utc.then(|| Tz::Zone("UTC".to_owned()))))
        }
        DataType::Decimal128(_, scale) => {
            // Decimal(text), the text with exactly `scale` fraction digits
            let v = array.as_primitive::<Decimal128Type>().value(row);
            let digits = format!("{:0>width$}", v.unsigned_abs(), width = *scale as usize + 1);
            let (whole, fraction) = digits.split_at(digits.len() - *scale as usize);
            let sign = if v < 0 { "-" } else { "" };
            let point = if fraction.is_empty() { "" } else { "." };
            DecimalValue::parse(&PyStr::from(format!("{sign}{whole}{point}{fraction}")))
                .map(Value::Decimal)
                .map_err(|_| "ValueError")
        }
        // shortcut: other Arrow types (times, intervals, nested) have no Value
        // yet; Pietto's DuckDB result types never include them.
        _ => Err("NotImplementedError"),
    }
}

const UNIX_EPOCH_ORDINAL: i64 = 719_162; // date(1970, 1, 1).toordinal() - 1

/// The rows of `batches` as `fetchall()` returns them.
fn rows(batches: &[RecordBatch]) -> Result<Vec<Vec<Value>>, DuckError> {
    let mut out = Vec::new();
    for batch in batches {
        for row in 0..batch.num_rows() {
            out.push(
                batch
                    .columns()
                    .iter()
                    .map(|column| cell(column.as_ref(), row))
                    .collect::<Result<_, _>>()
                    .map_err(|class| DuckError::new(class, "a value the port cannot convert"))?,
            );
        }
    }
    Ok(out)
}

//! The `postgres_adbc` route's driver: the user's installed
//! adbc-driver-postgresql 1.13.0 C++ library (its own libpq), loaded through
//! the ADBC C API by `pietto-adbc` (lead ruling R-W9-40, owner decision U4),
//! with adbc-driver-manager 1.13.0's errors and pyarrow 26.0.1's view of the
//! results, as Pietto drives it (`project_execution_postgres_adbc_native`): a
//! database (the driver's init connection reads the server's type catalog),
//! one connection, statements with `adbc.postgresql.use_copy` and
//! `adbc.postgresql.batch_size_hint_bytes`, an optional one-row parameter
//! batch, and a result stream of Arrow batches. The wire traffic is the
//! driver's own. [`Batch`] keeps each column's values and pyarrow's byte
//! accounting; [`Field`] is what pyarrow shows of the schema.

mod array;
pub mod types;

use std::path::Path;
use std::sync::Arc;

use arrow_array::cast::AsArray;
use arrow_array::{ArrayRef, BooleanArray, Float64Array, Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType as ArrowType, Field as ArrowField, Schema};

pub use array::{Batch, Column};
pub use types::{DataType, Extension, Field};

/// An `AdbcStatusCode` (its Python enum name).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Status {
    Unknown,
    NotImplemented,
    NotFound,
    AlreadyExists,
    InvalidArgument,
    InvalidState,
    InvalidData,
    Integrity,
    Internal,
    Io,
    Cancelled,
    Timeout,
    Unauthenticated,
    Unauthorized,
}

impl Status {
    /// `AdbcStatusCode(...).name`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Status::Unknown => "UNKNOWN",
            Status::NotImplemented => "NOT_IMPLEMENTED",
            Status::NotFound => "NOT_FOUND",
            Status::AlreadyExists => "ALREADY_EXISTS",
            Status::InvalidArgument => "INVALID_ARGUMENT",
            Status::InvalidState => "INVALID_STATE",
            Status::InvalidData => "INVALID_DATA",
            Status::Integrity => "INTEGRITY",
            Status::Internal => "INTERNAL",
            Status::Io => "IO",
            Status::Cancelled => "CANCELLED",
            Status::Timeout => "TIMEOUT",
            Status::Unauthenticated => "UNAUTHENTICATED",
            Status::Unauthorized => "UNAUTHORIZED",
        }
    }

    /// `adbc_driver_manager._lib.convert_error`'s exception class.
    #[must_use]
    pub fn class(self) -> &'static str {
        match self {
            Status::InvalidData => "DataError",
            Status::Io | Status::Cancelled | Status::Timeout | Status::Unknown => {
                "OperationalError"
            }
            Status::Integrity => "IntegrityError",
            Status::Internal => "InternalError",
            Status::AlreadyExists
            | Status::InvalidArgument
            | Status::InvalidState
            | Status::NotFound
            | Status::Unauthenticated
            | Status::Unauthorized => "ProgrammingError",
            Status::NotImplemented => "NotSupportedError",
        }
    }
}

/// An `adbc_driver_manager` exception: Pietto reads `type(error).__name__`,
/// `error.sqlstate` and, for a cancel, the message text (`vendor_code` is
/// always `None` with this driver).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdbcError {
    /// `error.status_code`.
    pub status: Status,
    /// `error.sqlstate`.
    pub sqlstate: Option<String>,
    /// `str(error)` (approximate: the driver's message and the server's).
    pub message: String,
}

impl Status {
    /// The status of an `AdbcStatusCode`.
    // shortcut: a code past UNAUTHORIZED (no driver returns one) reads as UNKNOWN; Python names
    // it "(invalid code)" with the base Error class.
    fn from_code(code: u8) -> Self {
        [
            Status::Unknown,
            Status::NotImplemented,
            Status::NotFound,
            Status::AlreadyExists,
            Status::InvalidArgument,
            Status::InvalidState,
            Status::InvalidData,
            Status::Integrity,
            Status::Internal,
            Status::Io,
            Status::Cancelled,
            Status::Timeout,
            Status::Unauthenticated,
            Status::Unauthorized,
        ]
        .get(usize::from(code).wrapping_sub(1))
        .copied()
        .unwrap_or(Status::Unknown)
    }
}

impl AdbcError {
    /// `type(error).__name__`.
    #[must_use]
    pub fn class(&self) -> &'static str {
        self.status.class()
    }
}

impl From<pietto_adbc::Error> for AdbcError {
    /// `adbc_driver_manager._lib.convert_error`: the status name, then the driver's message,
    /// vendor code and SQLSTATE.
    fn from(error: pietto_adbc::Error) -> Self {
        let status = Status::from_code(error.status);
        let mut message = status.name().to_owned();
        if let Some(text) = &error.message {
            message.push_str(": ");
            message.push_str(text);
        }
        if error.vendor_code != 0 && error.vendor_code != i32::MIN {
            message.push_str(&format!(". Vendor code: {}", error.vendor_code));
        }
        if let Some(state) = &error.sqlstate {
            message.push_str(&format!(". SQLSTATE: {state}"));
        }
        Self {
            status,
            sqlstate: error.sqlstate,
            message,
        }
    }
}

impl std::fmt::Display for AdbcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AdbcError {}

/// `adbc_driver_manager.AdbcDatabase(driver=library, uri=uri)`.
#[derive(Debug)]
pub struct Database {
    inner: pietto_adbc::Database,
}

impl Database {
    /// Loads the driver library and initializes the database (the driver's init connection).
    ///
    /// # Errors
    /// The manager's or the driver's.
    pub fn new(library: &Path, uri: &str) -> Result<Self, AdbcError> {
        let inner = pietto_adbc::Database::new(library, &[("uri", uri)])?;
        Ok(Self { inner })
    }
}

/// `adbc_driver_manager.AdbcConnection(database)` (autocommit).
#[derive(Debug)]
pub struct Connection {
    inner: pietto_adbc::Connection,
}

impl Connection {
    /// Opens the connection.
    ///
    /// # Errors
    /// The driver's.
    pub fn new(database: &Database) -> Result<Self, AdbcError> {
        let inner = pietto_adbc::Connection::new(&database.inner)?;
        Ok(Self { inner })
    }

    /// `get_option("adbc.postgresql.transaction_status")`.
    ///
    /// # Errors
    /// The driver's.
    pub fn transaction_status(&mut self) -> Result<&'static str, AdbcError> {
        let status = self
            .inner
            .get_option("adbc.postgresql.transaction_status")?;
        Ok(["idle", "active", "intrans", "inerror"]
            .into_iter()
            .find(|s| *s == status)
            .unwrap_or("unknown"))
    }

    /// The handle `statement.cancel()` uses (the driver's StatementCancel is its connection's).
    #[must_use]
    pub fn cancel_handle(&self) -> Arc<CancelHandle> {
        Arc::new(CancelHandle(self.inner.cancel_handle()))
    }

    /// `connection.close()`.
    pub fn close(self) {}
}

/// [`Connection::cancel_handle`].
#[derive(Debug)]
pub struct CancelHandle(pietto_adbc::CancelHandle);

impl CancelHandle {
    /// `statement.cancel()`.
    ///
    /// # Errors
    /// The driver's (`PQcancel` could not send the request).
    pub fn cancel(&self) -> Result<(), AdbcError> {
        Ok(self.0.cancel()?)
    }
}

/// A parameter value of Pietto's one-row batch (`pa.array([v], type=...)`).
#[derive(Clone, Debug, PartialEq)]
pub enum Param {
    /// `pa.int64()`.
    Int(Option<i64>),
    /// `pa.bool_()`.
    Bool(Option<bool>),
    /// `pa.float64()`.
    Float(Option<f64>),
    /// `pa.string()` (Text, and canonical Decimal/Date/Timestamp/UUID text).
    Text(Option<String>),
}

impl Param {
    /// `pa.array([v], type=...)` and its type.
    fn array(&self) -> (ArrayRef, ArrowType) {
        match self {
            Param::Int(v) => (Arc::new(Int64Array::from(vec![*v])), ArrowType::Int64),
            Param::Bool(v) => (Arc::new(BooleanArray::from(vec![*v])), ArrowType::Boolean),
            Param::Float(v) => (Arc::new(Float64Array::from(vec![*v])), ArrowType::Float64),
            Param::Text(v) => (
                Arc::new(StringArray::from(vec![v.as_deref()])),
                ArrowType::Utf8,
            ),
        }
    }
}

/// `adbc_driver_manager.AdbcStatement(connection)`.
#[derive(Debug)]
pub struct Statement {
    inner: pietto_adbc::Statement,
}

impl Statement {
    /// `AdbcStatement(connection)`.
    ///
    /// # Errors
    /// The driver's.
    pub fn new(connection: &mut Connection) -> Result<Self, AdbcError> {
        let inner = pietto_adbc::Statement::new(&mut connection.inner)?;
        Ok(Self { inner })
    }

    /// `set_options(**{"adbc.postgresql.use_copy": value})` (a bool is "true"/"false").
    ///
    /// # Errors
    /// The driver's.
    pub fn set_use_copy(&mut self, value: bool) -> Result<(), AdbcError> {
        let value = if value { "true" } else { "false" };
        Ok(self.inner.set_option("adbc.postgresql.use_copy", value)?)
    }

    /// `set_options(**{"adbc.postgresql.batch_size_hint_bytes": value})` (an int option).
    ///
    /// # Errors
    /// The driver's.
    pub fn set_batch_size_hint_bytes(&mut self, value: i64) -> Result<(), AdbcError> {
        let key = "adbc.postgresql.batch_size_hint_bytes";
        Ok(self.inner.set_option_int(key, value)?)
    }

    /// `set_sql_query(sql)`.
    ///
    /// # Errors
    /// The driver's.
    pub fn set_sql_query(&mut self, sql: &str) -> Result<(), AdbcError> {
        Ok(self.inner.set_sql_query(sql)?)
    }

    /// `prepare()`.
    ///
    /// # Errors
    /// The driver's.
    pub fn prepare(&mut self) -> Result<(), AdbcError> {
        Ok(self.inner.prepare()?)
    }

    /// `bind(pa.record_batch([...], names=["p1", ...]))`.
    ///
    /// # Errors
    /// The driver's.
    pub fn bind(&mut self, params: Vec<Param>) -> Result<(), AdbcError> {
        let (columns, fields): (Vec<_>, Vec<_>) = (params.iter().enumerate())
            .map(|(i, p)| {
                let (array, data_type) = p.array();
                (
                    array,
                    ArrowField::new(format!("p{}", i + 1), data_type, true),
                )
            })
            .unzip();
        let batch = RecordBatch::try_new(Arc::new(Schema::new(fields)), columns)
            .expect("one-row columns of their own types");
        Ok(self.inner.bind(batch)?)
    }

    /// `execute_query()` and the manager's stream reader over its handle.
    ///
    /// # Errors
    /// The driver's.
    pub fn execute_query(&mut self) -> Result<Reader<'_>, AdbcError> {
        let stream = self.inner.execute_query()?;
        let schema = stream.schema();
        let fields = schema.children.iter().map(Field::from_c).collect();
        Ok(Reader { stream, fields })
    }

    /// `statement.close()`.
    pub fn close(self) {}
}

/// `adbc_driver_manager._reader.AdbcRecordBatchReader`.
#[derive(Debug)]
pub struct Reader<'s> {
    stream: pietto_adbc::Stream<'s>,
    fields: Vec<Field>,
}

impl Reader<'_> {
    /// `reader.schema` (pyarrow imports every driver field as nullable).
    #[must_use]
    pub fn schema(&self) -> &[Field] {
        &self.fields
    }

    /// `reader.read_next_batch()` (`None`: StopIteration).
    ///
    /// # Errors
    /// The driver's error for the stream, with its SQLSTATE.
    pub fn next_batch(&mut self) -> Result<Option<Batch>, AdbcError> {
        let Some(array) = self.stream.next_batch()? else {
            return Ok(None);
        };
        let batch = array.as_struct();
        Ok(Some(Batch {
            columns: (self.fields.iter().zip(batch.columns()))
                .map(|(f, c)| Column::from_arrow(f, c))
                .collect(),
            num_rows: array.len(),
        }))
    }

    /// `reader.close()` (releases the stream).
    pub fn close(self) {}
}

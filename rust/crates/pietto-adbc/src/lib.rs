//! The ADBC C API (`adbc.h`, version 1.1.0) over a driver library loaded at
//! run time, as adbc-driver-manager 1.13.0 drives it for Pietto's
//! `postgres_adbc` route (lead ruling R-W9-40, owner decision U4): the driver
//! is the user's installed `adbc-driver-postgresql` C++ library, and no Python
//! or PyArrow is on the data path.
//!
//! What the Python manager adds is kept: the entrypoint derived from the file
//! name (then `AdbcDriverInit`), `dlopen` (`RTLD_NOW | RTLD_LOCAL`) once and
//! never closed, the database and connection options applied between `New`
//! and `Init`, a failed `Init` released, and a stream error read back through
//! the driver's `ErrorFromArrayStream` (`adbc_driver_manager._reader`), so a
//! server error raised while a result is read keeps its status and SQLSTATE.
//!
//! The crate denies `unsafe_code`; every site allows it with a `// SAFETY:`
//! argument (R-W9-31's rule).
#![deny(unsafe_code)]

use std::cell::UnsafeCell;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::marker::PhantomData;
use std::path::Path;
use std::ptr::null;
use std::sync::{Arc, Weak};

use adbc_core::constants::ADBC_VERSION_1_1_0;
use adbc_ffi::{
    FFI_AdbcConnection, FFI_AdbcDatabase, FFI_AdbcDriver, FFI_AdbcDriverInitFunc, FFI_AdbcError,
    FFI_AdbcStatement,
};
use arrow_array::ffi::{FFI_ArrowArray, FFI_ArrowSchema, from_ffi, to_ffi};
use arrow_array::ffi_stream::FFI_ArrowArrayStream;
use arrow_array::{Array, ArrayRef, RecordBatch, StructArray, make_array};
#[cfg(unix)]
use libloading::os::unix;

/// `ADBC_STATUS_NOT_IMPLEMENTED`.
pub const NOT_IMPLEMENTED: u8 = 2;
/// `ADBC_STATUS_NOT_FOUND`.
pub const NOT_FOUND: u8 = 3;
/// `ADBC_STATUS_INVALID_STATE`.
pub const INVALID_STATE: u8 = 6;
/// `ADBC_STATUS_INTERNAL`.
pub const INTERNAL: u8 = 9;
/// `ADBC_STATUS_IO`.
pub const IO: u8 = 10;

/// An `AdbcError` with its status code, as `adbc_driver_manager._lib.convert_error`
/// reads it (details are not kept: Pietto never reads them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    /// The `AdbcStatusCode`.
    pub status: u8,
    /// `error.message` (`decode("utf-8", "replace")`), `None` when NULL.
    pub message: Option<String>,
    /// `error.vendor_code`.
    pub vendor_code: i32,
    /// `error.sqlstate`, when its first byte is not 0.
    pub sqlstate: Option<String>,
}

impl Error {
    /// An error the manager itself raises.
    fn manager(status: u8, message: impl Into<String>) -> Self {
        Self {
            status,
            message: Some(message.into()),
            vendor_code: 0,
            sqlstate: None,
        }
    }

    /// Copies a driver's error (the caller releases it, or its stream owns it).
    fn copy(status: u8, error: &FFI_AdbcError) -> Self {
        let message = (!error.message.is_null()).then(|| {
            #[allow(unsafe_code)]
            // SAFETY: adbc.h: a non-NULL `message` is a NUL-terminated string the error owns
            // until its release, which only runs after this copy.
            let text = unsafe { CStr::from_ptr(error.message) };
            String::from_utf8_lossy(text.to_bytes()).into_owned()
        });
        #[allow(clippy::unnecessary_cast)] // c_char is i8 or u8 by target
        let sqlstate = (error.sqlstate[0] != 0).then(|| {
            (error.sqlstate.iter())
                .map(|&c| match c as u8 {
                    b if b.is_ascii() => char::from(b),
                    _ => '\u{FFFD}',
                })
                .collect()
        });
        Self {
            status,
            message,
            vendor_code: error.vendor_code,
            sqlstate,
        }
    }
}

/// A status and the error it filled; the error is released when dropped here.
fn check(status: u8, error: FFI_AdbcError) -> Result<(), Error> {
    if status == 0 {
        Ok(())
    } else {
        Err(Error::copy(status, &error))
    }
}

/// A C string as the C side sees a Python `bytes` value: cut at the first NUL.
fn c_string(text: &str) -> CString {
    let head = text.split('\0').next().unwrap_or_default();
    CString::new(head).expect("no NUL left")
}

macro_rules! method {
    ($driver:expr, $name:ident) => {
        $driver.$name.ok_or_else(|| {
            Error::manager(
                NOT_IMPLEMENTED,
                concat!(stringify!($name), " not implemented"),
            )
        })?
    };
}

/// An initialized driver struct; its library stays loaded for the process.
struct Driver {
    ffi: FFI_AdbcDriver,
}

#[allow(unsafe_code)]
// SAFETY: the driver struct is function pointers plus the driver's own state, which adbc.h
// lets any thread use; it is never written after its init.
unsafe impl Send for Driver {}
#[allow(unsafe_code)]
// SAFETY: as for Send; shared access only reads the function pointers.
unsafe impl Sync for Driver {}

/// `AdbcDriverManagerDefaultEntrypoint`: `libadbc_driver_postgresql.so` is
/// `AdbcDriverPostgresqlInit`.
fn entrypoint(library: &Path) -> String {
    let stem = library
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned());
    let stem = stem.unwrap_or_default();
    let stem = stem.strip_prefix("lib").unwrap_or(&stem);
    let mut name: String = (stem.split(['-', '_']))
        .map(|token| {
            let mut chars = token.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect();
    if !name.starts_with("Adbc") {
        name.insert_str(0, "Adbc");
    }
    name + "Init"
}

fn load(library: &Path) -> Result<Arc<Driver>, Error> {
    #[allow(unsafe_code)]
    // SAFETY: loading runs the library's initialisers. The library is the pinned
    // adbc-driver-postgresql's own (the caller has passed Python's pin and file checks and the
    // RECORD check), and, as with the C++ manager's handle, it is never closed while a driver
    // from it may live. `RTLD_NOW | RTLD_LOCAL` as the C++ manager (R-W9-42): a library with a
    // missing symbol fails here, not at its first call.
    #[cfg(unix)]
    let opened = unsafe { unix::Library::open(Some(library), unix::RTLD_NOW | unix::RTLD_LOCAL) }
        .map(libloading::Library::from);
    #[allow(unsafe_code)]
    // SAFETY: as above; Windows resolves a library's imports when it loads.
    #[cfg(not(unix))]
    let opened = unsafe { libloading::Library::new(library) };
    let opened = opened.map_err(|e| {
        let path = library.display();
        Error::manager(
            NOT_FOUND,
            format!("Could not load `{path}`: dlopen() failed: {e}"),
        )
    })?;
    let opened: &'static libloading::Library = Box::leak(Box::new(opened));
    let lookup = |name: &str| {
        #[allow(unsafe_code)]
        // SAFETY: an ADBC entrypoint has the `AdbcDriverInitFunc` signature (adbc.h); the
        // pointer is copied out and the library is never unloaded.
        let symbol = unsafe { opened.get::<FFI_AdbcDriverInitFunc>(name.as_bytes()) };
        symbol.map(|s| *s)
    };
    let init = lookup(&entrypoint(library))
        .or_else(|_| lookup("AdbcDriverInit"))
        .map_err(|e| Error::manager(INTERNAL, format!("dlsym() failed: {e}")))?;
    let mut driver = Arc::new(Driver {
        ffi: FFI_AdbcDriver::default(),
    });
    let ffi = &mut Arc::get_mut(&mut driver).expect("fresh").ffi;
    let mut error = FFI_AdbcError::default();
    #[allow(unsafe_code)]
    // SAFETY: the init function fills a zeroed 1.1.0 driver struct, which lives at a fixed
    // address inside the Arc from here on.
    let status = unsafe {
        init(
            ADBC_VERSION_1_1_0,
            std::ptr::from_mut(ffi).cast(),
            &mut error,
        )
    };
    check(status, error)?;
    Ok(driver)
}

struct DatabaseInner {
    ffi: UnsafeCell<FFI_AdbcDatabase>,
    driver: Arc<Driver>,
}

impl Drop for DatabaseInner {
    fn drop(&mut self) {
        let raw = self.ffi.get_mut();
        if let (false, Some(release)) =
            (raw.private_data.is_null(), self.driver.ffi.DatabaseRelease)
        {
            let mut error = FFI_AdbcError::with_driver(&self.driver.ffi);
            #[allow(unsafe_code)]
            // SAFETY: the last reference to a database the driver created (connections hold
            // their own reference, so none is open).
            let _ = unsafe { release(raw, &mut error) };
        }
    }
}

#[allow(unsafe_code)]
// SAFETY: the handle is only written by `new` and `drop`, each with sole access; connections
// pass it to ConnectionInit, which adbc.h lets run on any thread.
unsafe impl Send for DatabaseInner {}
#[allow(unsafe_code)]
// SAFETY: as for Send.
unsafe impl Sync for DatabaseInner {}

/// An `AdbcDatabase` (`adbc_driver_manager.AdbcDatabase(driver=..., **options)`).
pub struct Database {
    inner: Arc<DatabaseInner>,
}

impl std::fmt::Debug for Database {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Database")
    }
}

impl Database {
    /// Loads `library`, then `DatabaseNew`, each option, `DatabaseInit`.
    ///
    /// # Errors
    /// The manager's (NOT_FOUND for a library that does not load) or the driver's.
    pub fn new(library: &Path, options: &[(&str, &str)]) -> Result<Self, Error> {
        let driver = load(library)?;
        let inner = Arc::new(DatabaseInner {
            ffi: UnsafeCell::new(FFI_AdbcDatabase {
                private_driver: &driver.ffi,
                ..FFI_AdbcDatabase::default()
            }),
            driver,
        });
        let (raw, d) = (inner.ffi.get(), &inner.driver.ffi);
        let new = method!(d, DatabaseNew);
        let mut error = FFI_AdbcError::with_driver(d);
        #[allow(unsafe_code)]
        // SAFETY: a zeroed database struct, owned here, at a fixed address in the Arc.
        check(unsafe { new(raw, &mut error) }, error)?;
        for (key, value) in options {
            let (key, value) = (c_string(key), c_string(value));
            let set = method!(d, DatabaseSetOption);
            let mut error = FFI_AdbcError::with_driver(d);
            #[allow(unsafe_code)]
            // SAFETY: a new database, owned here; both strings outlive the call.
            let status = unsafe { set(raw, key.as_ptr(), value.as_ptr(), &mut error) };
            check(status, error)?;
        }
        let init = method!(d, DatabaseInit);
        let mut error = FFI_AdbcError::with_driver(d);
        #[allow(unsafe_code)]
        // SAFETY: as above; a failure releases the database when `inner` drops.
        check(unsafe { init(raw, &mut error) }, error)?;
        Ok(Self { inner })
    }
}

struct ConnectionInner {
    ffi: UnsafeCell<FFI_AdbcConnection>,
    database: Arc<DatabaseInner>,
}

impl ConnectionInner {
    fn driver(&self) -> &FFI_AdbcDriver {
        &self.database.driver.ffi
    }
}

impl Drop for ConnectionInner {
    fn drop(&mut self) {
        let release = self.database.driver.ffi.ConnectionRelease;
        let raw = self.ffi.get_mut();
        if let (false, Some(release)) = (raw.private_data.is_null(), release) {
            let mut error = FFI_AdbcError::with_driver(&self.database.driver.ffi);
            #[allow(unsafe_code)]
            // SAFETY: the last reference (statements and cancel calls hold their own), so no
            // call on this connection is running.
            let _ = unsafe { release(raw, &mut error) };
        }
    }
}

#[allow(unsafe_code)]
// SAFETY: ordinary calls go through `&mut Connection` or a statement, one at a time; the only
// overlapping call is ConnectionCancel, which adbc.h makes thread-safe. Calls use raw pointers
// from the UnsafeCell, never Rust references.
unsafe impl Send for ConnectionInner {}
#[allow(unsafe_code)]
// SAFETY: as for Send.
unsafe impl Sync for ConnectionInner {}

/// An `AdbcConnection`.
pub struct Connection {
    inner: Arc<ConnectionInner>,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Connection")
    }
}

impl Connection {
    /// `ConnectionNew` then `ConnectionInit` on `database`.
    ///
    /// # Errors
    /// The driver's.
    pub fn new(database: &Database) -> Result<Self, Error> {
        let inner = Arc::new(ConnectionInner {
            ffi: UnsafeCell::new(FFI_AdbcConnection {
                private_driver: &database.inner.driver.ffi,
                ..FFI_AdbcConnection::default()
            }),
            database: Arc::clone(&database.inner),
        });
        let (raw, d) = (inner.ffi.get(), inner.driver());
        let new = method!(d, ConnectionNew);
        let mut error = FFI_AdbcError::with_driver(d);
        #[allow(unsafe_code)]
        // SAFETY: a zeroed connection struct, owned here, at a fixed address in the Arc.
        check(unsafe { new(raw, &mut error) }, error)?;
        let init = method!(d, ConnectionInit);
        let mut error = FFI_AdbcError::with_driver(d);
        #[allow(unsafe_code)]
        // SAFETY: the new connection and its initialized database, both alive for the call.
        let status = unsafe { init(raw, database.inner.ffi.get(), &mut error) };
        check(status, error)?;
        Ok(Self { inner })
    }

    /// `connection.get_option(key)` (a string option).
    ///
    /// # Errors
    /// The driver's.
    pub fn get_option(&mut self, key: &str) -> Result<String, Error> {
        let (raw, d) = (self.inner.ffi.get(), self.inner.driver());
        let get = method!(d, ConnectionGetOption);
        let key = c_string(key);
        let mut buffer = vec![0_u8; 1024];
        loop {
            let mut length = buffer.len();
            let mut error = FFI_AdbcError::with_driver(d);
            #[allow(unsafe_code)]
            // SAFETY: `&mut self` serializes this call; the buffer is `length` bytes and the
            // driver writes at most that, reporting the full length (with the NUL) back.
            let status = unsafe {
                get(
                    raw,
                    key.as_ptr(),
                    buffer.as_mut_ptr().cast(),
                    &mut length,
                    &mut error,
                )
            };
            check(status, error)?;
            if length <= buffer.len() {
                buffer.truncate(length.saturating_sub(1));
                return Ok(String::from_utf8_lossy(&buffer).into_owned());
            }
            buffer.resize(length, 0);
        }
    }

    /// A handle that cancels this connection's running statement from any thread
    /// (`statement.cancel()`: the driver's StatementCancel is its connection's cancel).
    #[must_use]
    pub fn cancel_handle(&self) -> CancelHandle {
        CancelHandle {
            inner: Arc::downgrade(&self.inner),
        }
    }
}

/// [`Connection::cancel_handle`].
#[derive(Clone, Debug)]
pub struct CancelHandle {
    inner: Weak<ConnectionInner>,
}

impl std::fmt::Debug for ConnectionInner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ConnectionInner")
    }
}

impl CancelHandle {
    /// `ConnectionCancel`; nothing once the connection is released.
    ///
    /// # Errors
    /// The driver's.
    pub fn cancel(&self) -> Result<(), Error> {
        let Some(inner) = self.inner.upgrade() else {
            return Ok(());
        };
        let d = inner.driver();
        let cancel = method!(d, ConnectionCancel);
        let mut error = FFI_AdbcError::with_driver(d);
        #[allow(unsafe_code)]
        // SAFETY: the upgraded Arc keeps the connection alive; adbc.h makes cancel thread-safe,
        // including while another call on the connection runs.
        check(unsafe { cancel(inner.ffi.get(), &mut error) }, error)
    }
}

/// An `AdbcStatement`.
pub struct Statement {
    ffi: Box<FFI_AdbcStatement>,
    connection: Arc<ConnectionInner>,
}

impl std::fmt::Debug for Statement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Statement")
    }
}

#[allow(unsafe_code)]
// SAFETY: a statement is used through `&mut self` only, one call at a time, from any thread
// (adbc.h); its connection is Send and Sync.
unsafe impl Send for Statement {}

impl Drop for Statement {
    fn drop(&mut self) {
        let release = self.connection.driver().StatementRelease;
        if let (false, Some(release)) = (self.ffi.private_data.is_null(), release) {
            let mut error = FFI_AdbcError::with_driver(self.connection.driver());
            #[allow(unsafe_code)]
            // SAFETY: sole access; a stream borrows the statement, so none is open.
            let _ = unsafe { release(&mut *self.ffi, &mut error) };
        }
    }
}

impl Statement {
    /// `StatementNew` on `connection`.
    ///
    /// # Errors
    /// The driver's.
    pub fn new(connection: &mut Connection) -> Result<Self, Error> {
        let inner = Arc::clone(&connection.inner);
        let mut statement = Self {
            ffi: Box::new(FFI_AdbcStatement {
                private_driver: inner.driver(),
                ..FFI_AdbcStatement::default()
            }),
            connection: inner,
        };
        let d = statement.connection.driver();
        let new = method!(d, StatementNew);
        let mut error = FFI_AdbcError::with_driver(d);
        #[allow(unsafe_code)]
        // SAFETY: `&mut Connection` serializes the call; the zeroed statement is boxed.
        let status = unsafe {
            new(
                statement.connection.ffi.get(),
                &mut *statement.ffi,
                &mut error,
            )
        };
        check(status, error)?;
        Ok(statement)
    }

    /// `StatementSetOption` with a string value.
    ///
    /// # Errors
    /// The driver's.
    pub fn set_option(&mut self, key: &str, value: &str) -> Result<(), Error> {
        let d = self.connection.driver();
        let set = method!(d, StatementSetOption);
        let (key, value) = (c_string(key), c_string(value));
        let mut error = FFI_AdbcError::with_driver(d);
        #[allow(unsafe_code)]
        // SAFETY: sole access; both strings outlive the call.
        let status = unsafe { set(&mut *self.ffi, key.as_ptr(), value.as_ptr(), &mut error) };
        check(status, error)
    }

    /// `StatementSetOptionInt`.
    ///
    /// # Errors
    /// The driver's.
    pub fn set_option_int(&mut self, key: &str, value: i64) -> Result<(), Error> {
        let d = self.connection.driver();
        let set = method!(d, StatementSetOptionInt);
        let key = c_string(key);
        let mut error = FFI_AdbcError::with_driver(d);
        #[allow(unsafe_code)]
        // SAFETY: sole access; the key outlives the call.
        let status = unsafe { set(&mut *self.ffi, key.as_ptr(), value, &mut error) };
        check(status, error)
    }

    /// `StatementSetSqlQuery`.
    ///
    /// # Errors
    /// The driver's.
    pub fn set_sql_query(&mut self, sql: &str) -> Result<(), Error> {
        let d = self.connection.driver();
        let set = method!(d, StatementSetSqlQuery);
        let sql = c_string(sql);
        let mut error = FFI_AdbcError::with_driver(d);
        #[allow(unsafe_code)]
        // SAFETY: sole access; the query outlives the call.
        let status = unsafe { set(&mut *self.ffi, sql.as_ptr(), &mut error) };
        check(status, error)
    }

    /// `StatementPrepare`.
    ///
    /// # Errors
    /// The driver's.
    pub fn prepare(&mut self) -> Result<(), Error> {
        let d = self.connection.driver();
        let prepare = method!(d, StatementPrepare);
        let mut error = FFI_AdbcError::with_driver(d);
        #[allow(unsafe_code)]
        // SAFETY: sole access.
        check(unsafe { prepare(&mut *self.ffi, &mut error) }, error)
    }

    /// `StatementBind` with one record batch (exported as a struct array).
    ///
    /// # Errors
    /// The export's (INTERNAL) or the driver's.
    pub fn bind(&mut self, batch: RecordBatch) -> Result<(), Error> {
        let d = self.connection.driver();
        let bind = method!(d, StatementBind);
        let array: StructArray = batch.into();
        let (mut array, mut schema) =
            to_ffi(&array.to_data()).map_err(|e| Error::manager(INTERNAL, e.to_string()))?;
        let mut error = FFI_AdbcError::with_driver(d);
        #[allow(unsafe_code)]
        // SAFETY: sole access; Bind takes ownership of both structs (adbc.h), leaving their
        // release NULL, so dropping them afterwards releases nothing twice.
        let status = unsafe { bind(&mut *self.ffi, &mut array, &mut schema, &mut error) };
        check(status, error)
    }

    /// `StatementExecuteQuery`, then the stream's schema (`pyarrow.RecordBatchReader._import_from_c`).
    ///
    /// # Errors
    /// The driver's, or the stream's ([`Stream::next_batch`]).
    pub fn execute_query(&mut self) -> Result<Stream<'_>, Error> {
        let d = self.connection.driver();
        let execute = method!(d, StatementExecuteQuery);
        let mut stream = Stream {
            ffi: Box::new(RawStream::default()),
            schema: FFI_ArrowSchema::empty(),
            error_from_stream: d.ErrorFromArrayStream,
            statement: PhantomData,
        };
        let mut rows = -1_i64;
        let mut error = FFI_AdbcError::with_driver(d);
        #[allow(unsafe_code)]
        // SAFETY: sole access; `RawStream` is the C ArrowArrayStream layout, which the
        // driver fills (the stream then borrows the statement until it is released).
        let status = unsafe {
            execute(
                &mut *self.ffi,
                std::ptr::from_mut(&mut *stream.ffi).cast(),
                &mut rows,
                &mut error,
            )
        };
        check(status, error)?;
        let get_schema = stream.ffi.get_schema.ok_or_else(|| stream.error(0))?;
        #[allow(unsafe_code)]
        // SAFETY: a live stream the driver produced; get_schema fills an empty schema struct.
        let code = unsafe { get_schema(&mut *stream.ffi, &mut stream.schema) };
        if code != 0 {
            return Err(stream.error(code));
        }
        Ok(stream)
    }
}

/// The C `ArrowArrayStream` (the C stream interface's ABI).
#[repr(C)]
struct RawStream {
    get_schema: Option<unsafe extern "C" fn(*mut RawStream, *mut FFI_ArrowSchema) -> c_int>,
    get_next: Option<unsafe extern "C" fn(*mut RawStream, *mut FFI_ArrowArray) -> c_int>,
    get_last_error: Option<unsafe extern "C" fn(*mut RawStream) -> *const c_char>,
    release: Option<unsafe extern "C" fn(*mut RawStream)>,
    private_data: *mut c_void,
}

impl Default for RawStream {
    fn default() -> Self {
        Self {
            get_schema: None,
            get_next: None,
            get_last_error: None,
            release: None,
            private_data: std::ptr::null_mut(),
        }
    }
}

impl Drop for RawStream {
    fn drop(&mut self) {
        if let Some(release) = self.release {
            #[allow(unsafe_code)]
            // SAFETY: the producer's release callback on its own live stream, called once.
            unsafe {
                release(self)
            };
        }
    }
}

/// `AdbcDriver.ErrorFromArrayStream`.
type ErrorFromArrayStream =
    unsafe extern "C" fn(*mut FFI_ArrowArrayStream, *mut u8) -> *const FFI_AdbcError;

/// A result stream (`adbc_driver_manager._reader.AdbcRecordBatchReader`); dropping it
/// releases the stream (`reader.close()`).
pub struct Stream<'s> {
    ffi: Box<RawStream>,
    schema: FFI_ArrowSchema,
    error_from_stream: Option<ErrorFromArrayStream>,
    statement: PhantomData<&'s mut Statement>,
}

impl std::fmt::Debug for Stream<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Stream")
    }
}

impl Stream<'_> {
    /// The stream's schema (a struct of the result fields).
    #[must_use]
    pub fn schema(&self) -> SchemaField {
        SchemaField::of(&self.schema)
    }

    /// `read_next_batch()`: the next batch as a struct array, `None` at the end.
    ///
    /// # Errors
    /// The driver's error for the stream (`ErrorFromArrayStream`).
    pub fn next_batch(&mut self) -> Result<Option<ArrayRef>, Error> {
        let get_next = self.ffi.get_next.ok_or_else(|| self.error(0))?;
        let mut array = FFI_ArrowArray::empty();
        #[allow(unsafe_code)]
        // SAFETY: a live stream; get_next fills an empty array struct.
        let code = unsafe { get_next(&mut *self.ffi, &mut array) };
        if code != 0 {
            return Err(self.error(code));
        }
        if array.is_released() {
            return Ok(None);
        }
        #[allow(unsafe_code)]
        // SAFETY: the array and the schema come from the same stream (the C data interface).
        let data = unsafe { from_ffi(array, &self.schema) };
        let data = data.map_err(|e| Error::manager(IO, e.to_string()))?;
        Ok(Some(make_array(data)))
    }

    /// `_AdbcErrorHelper.check_error`: the driver's error for this stream.
    fn error(&mut self, code: c_int) -> Error {
        if let Some(from_stream) = self.error_from_stream {
            let mut status = 0_u8;
            #[allow(unsafe_code)]
            // SAFETY: the driver's own live stream; the returned error belongs to the stream.
            let error =
                unsafe { from_stream(std::ptr::from_mut(&mut *self.ffi).cast(), &mut status) };
            if status != 0 && !error.is_null() {
                #[allow(unsafe_code)]
                // SAFETY: a non-NULL error lives in the stream's private data until release.
                return Error::copy(status, unsafe { &*error });
            }
        }
        // shortcut: without an ADBC error Python re-raises PyArrow's own exception (an Arrow
        // class); this reports it as IO with the stream's text. TupleReader always has one.
        let text = self.ffi.get_last_error.map_or(null(), |last| {
            #[allow(unsafe_code)]
            // SAFETY: a live stream; the text (or NULL) is valid until the next call on it.
            unsafe {
                last(&mut *self.ffi)
            }
        });
        let message = if text.is_null() {
            format!("stream error {code}")
        } else {
            #[allow(unsafe_code)]
            // SAFETY: a non-NULL get_last_error result is a NUL-terminated string.
            let text = unsafe { CStr::from_ptr(text) };
            String::from_utf8_lossy(text.to_bytes()).into_owned()
        };
        Error::manager(IO, message)
    }
}

/// One field of a C schema as pyarrow imports it: name, format, nullability, the metadata
/// items in their order (the C data interface's encoding), and the children.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaField {
    /// `field.name`.
    pub name: String,
    /// The format string.
    pub format: String,
    /// `ARROW_FLAG_NULLABLE`.
    pub nullable: bool,
    /// The metadata items, in order.
    pub metadata: Vec<(Vec<u8>, Vec<u8>)>,
    /// The children (struct fields, list item).
    pub children: Vec<SchemaField>,
}

/// The C `ArrowSchema` layout, to read the metadata pointer arrow-rs keeps private.
#[repr(C)]
struct RawSchema {
    format: *const c_char,
    name: *const c_char,
    metadata: *const c_char,
}

impl SchemaField {
    fn of(schema: &FFI_ArrowSchema) -> Self {
        // `FFI_ArrowSchema` is `#[repr(C)]` with the C ArrowSchema layout, whose third field
        // is `metadata`.
        let raw = std::ptr::from_ref(schema).cast::<RawSchema>();
        #[allow(unsafe_code)]
        // SAFETY: `raw` points to a live schema whose leading fields `RawSchema` mirrors;
        // the metadata (or NULL) is the C data interface's encoding, valid while the schema is.
        let metadata = unsafe { read_metadata((*raw).metadata.cast()) };
        Self {
            name: schema.name().unwrap_or_default().to_owned(),
            format: schema.format().to_owned(),
            nullable: schema.nullable(),
            metadata,
            children: schema.children().map(SchemaField::of).collect(),
        }
    }
}

/// Reads C data interface metadata: an int32 count, then per item an int32 length and the key
/// bytes, an int32 length and the value bytes (native endian).
///
/// # Safety
/// `ptr` is NULL or points to such an encoding.
#[allow(unsafe_code)]
unsafe fn read_metadata(mut ptr: *const u8) -> Vec<(Vec<u8>, Vec<u8>)> {
    if ptr.is_null() {
        return Vec::new();
    }
    // SAFETY: the caller's contract.
    let count = unsafe { next_i32(&mut ptr) };
    let mut items = Vec::with_capacity(count);
    for _ in 0..count {
        let mut pair = [Vec::new(), Vec::new()];
        for part in &mut pair {
            // SAFETY: the caller's contract.
            let length = unsafe { next_i32(&mut ptr) };
            // SAFETY: `length` bytes follow the length (the caller's contract).
            *part = unsafe { std::slice::from_raw_parts(ptr, length) }.to_vec();
            // SAFETY: within the encoding.
            ptr = unsafe { ptr.add(length) };
        }
        let [key, value] = pair;
        items.push((key, value));
    }
    items
}

/// The int32 at `*ptr`, as a length (negative is 0); advances past it.
///
/// # Safety
/// Four readable bytes at `*ptr`.
#[allow(unsafe_code)]
unsafe fn next_i32(ptr: &mut *const u8) -> usize {
    // SAFETY: the caller's contract.
    let value = unsafe { ptr.cast::<i32>().read_unaligned() };
    // SAFETY: within the same encoding.
    *ptr = unsafe { ptr.add(4) };
    usize::try_from(value).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entrypoints() {
        let path = Path::new("/x/libadbc_driver_postgresql.so");
        assert_eq!(entrypoint(path), "AdbcDriverPostgresqlInit");
        assert_eq!(entrypoint(Path::new("my-driver.dll")), "AdbcMyDriverInit");
    }

    #[test]
    fn metadata_in_order() {
        let mut blob = Vec::new();
        blob.extend_from_slice(&2_i32.to_ne_bytes());
        for (k, v) in [("b", "1"), ("a", "22")] {
            blob.extend_from_slice(&(k.len() as i32).to_ne_bytes());
            blob.extend_from_slice(k.as_bytes());
            blob.extend_from_slice(&(v.len() as i32).to_ne_bytes());
            blob.extend_from_slice(v.as_bytes());
        }
        #[allow(unsafe_code)]
        // SAFETY: a well-formed encoding built above.
        let items = unsafe { read_metadata(blob.as_ptr()) };
        assert_eq!(
            items,
            vec![
                (b"b".to_vec(), b"1".to_vec()),
                (b"a".to_vec(), b"22".to_vec())
            ]
        );
        assert_eq!(c_string("a\0b").as_bytes(), b"a");
    }
}

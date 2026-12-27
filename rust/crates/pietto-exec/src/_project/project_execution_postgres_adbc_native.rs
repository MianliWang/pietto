//! Mirror of `pietto._project.project_execution_postgres_adbc_native` (`src/pietto/_project/project_execution_postgres_adbc_native.py`, 346 lines; Pietto 191f0eed).
//!
//! Explicit pinned ADBC handles and bounded Arrow storage over pietto-drivers' `postgres_adbc`
//! (the installed adbc-driver-postgresql 1.13.0 C++ library through the ADBC C API, with
//! adbc-driver-manager 1.13.0's errors and pyarrow 26.0.1's view; R-W9-40). A statement reads its whole result stream inside `execute`, as Python does, so the
//! reader (which borrows the connection) never outlives that call: Python's `reader`,
//! `stream_handle` and the handle-transfer check are structural here.
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use pietto_drivers::Value as Native;
use pietto_drivers::postgres::errors::PgError;
use pietto_drivers::postgres_adbc::{AdbcError, Batch, Connection, Database, Param, Statement};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;

use crate::_project::project_execution::{
    ExecutionError, ExecutionFailure, PostgresAccess, refuse_ambient,
};
use crate::_project::project_execution_interrupt::connecting;
use crate::_project::project_execution_postgres::{
    OwnerError, failure as owner_failure, int, null_device,
};
use crate::_project::project_execution_postgres_adbc::{Fact, PostgresADBCExecution};
use crate::_project::project_execution_reader::AdbcColumnMeta;
use crate::py::PostgresAccessOrMySQLAccess as Access;

/// py: `_project/project_execution_postgres_adbc_native.py:23`
/// The pins the route checks (`pietto._extras.ADBC_DRIVERS`): the driver distribution whose
/// library it loads, found and never imported, and PyArrow. The manager is pietto-adbc, so no
/// adbc-driver-manager distribution is checked or imported (ALPHA-COMPAT 5, lane l5depsdrop).
pub const DRIVERS: &[(&str, &str, Option<&str>)] = &[
    ("adbc-driver-postgresql", "1.13.0", None),
    ("pyarrow", "27.0.0", Some("pyarrow")),
];

/// py: `_project/project_execution_postgres_adbc_native.py:29`
/// It sets the style of dates to ISO for the transaction. The order of day and month stays the
/// server's: a view that casts a text to a date follows it, and no text that Pietto writes does.
pub const CONTEXT_SQL: &str = "SELECT current_setting('server_version_num')::integer,current_database()::text,current_user::text,session_user::text,(SELECT oid::bigint FROM pg_catalog.pg_roles WHERE rolname=current_user),(SELECT oid::bigint FROM pg_catalog.pg_database WHERE datname=current_database()),pg_backend_pid(),pg_current_xact_id()::text,current_setting('transaction_isolation'),current_setting('transaction_read_only'),current_setting('client_encoding'),current_setting('search_path'),current_setting('TimeZone'),current_setting('extra_float_digits'),set_config('DateStyle','ISO',true),current_setting('standard_conforming_strings'),inet_server_addr()::text,inet_server_port(),pg_postmaster_start_time()::text";

/// What [`CONTEXT_SQL`] finds from `transaction_read_only` on, any of each.
pub const SETTINGS: [&[&str]; 7] = [
    &["on"],
    &["UTF8"],
    &["pg_catalog"],
    &["UTC"],
    &["1"],
    &["ISO, MDY", "ISO, DMY", "ISO, YMD"],
    &["on"],
];

/// py: `_project/project_execution_postgres_adbc_native.py:31`
/// Generated refinement pages, and the statements that `outgrows_jit` names, run with JIT off for
/// the rest of their transaction.
pub const JIT_OFF_SQL: &str = "SELECT pg_catalog.set_config('jit','off',true)";

/// An `adbc_driver_manager` error as the owner raises it: its class, SQLSTATE and text (the
/// status code is CANCELLED exactly for SQLSTATE 57014, which the owner reads instead).
#[must_use]
pub fn adbc_error(error: AdbcError) -> OwnerError {
    OwnerError::Driver(PgError {
        class: error.class(),
        sqlstate: error.sqlstate,
        message: error.message,
    })
}

/// py: `_project/project_execution_postgres_adbc_native.py:34`
#[must_use]
pub fn failure(error: &OwnerError, phase: &str) -> ExecutionFailure {
    owner_failure(error, phase)
}

/// The shell's answer to `drivers()`: Python's own `adbc_drivers()` in this interpreter (the pin
/// check of [`DRIVERS`], then the driver's library next to the found `adbc_driver_postgresql`
/// package), as the library's path, or its exception.
pub type DriverLibrary = fn() -> Result<PathBuf, Raised>;
/// The installed [`DriverLibrary`] (process-wide, like the interpreter it asks).
pub static DRIVER_LIBRARY: OnceLock<DriverLibrary> = OnceLock::new();

/// py: `_project/project_execution_postgres_adbc_native.py:41`
/// The pinned Arrow module and the driver's own library.
///
/// # Errors
/// `pinned_modules`'s (POSTGRES_ADBC_DRIVER_PROFILE), `POSTGRES_ADBC_DRIVER_LIBRARY`; without a
/// shell there is no installed distribution (`EXECUTION_DEPENDENCY_MISSING`).
pub fn drivers() -> Result<PathBuf, Raised> {
    match DRIVER_LIBRARY.get() {
        Some(find) => find(),
        None => Err(ExecutionError::new("EXECUTION_DEPENDENCY_MISSING").into()),
    }
}

/// `urllib.parse.quote(text, safe="")`.
fn quote(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"_.-~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `math.ceil(x)` of a finite float.
fn ceil(x: f64) -> i64 {
    x.ceil() as i64
}

/// The driver URI of `connect`: every libpq option explicit, the TLS files a caller CA or a child
/// of the null device.
#[must_use]
pub fn connection_uri(a: &PostgresAccess, timeout: &str) -> String {
    let settings = [
        ("host", a.host.as_str()),
        ("port", &a.port.to_string()),
        ("dbname", &a.database),
        ("user", &a.user),
        ("password", &a.password),
        ("sslmode", a.ca_file.as_ref().map_or(a.sslmode.as_str(), |_| "verify-full")),
        ("channel_binding", if a.sslmode == "require" { "require" } else { "disable" }),
        ("require_auth", "scram-sha-256"),
        ("gssencmode", "disable"),
        ("sslcertmode", "disable"),
        ("sslrootcert", a.ca_file.as_deref().unwrap_or("/dev/null/pietto-ca")),
        ("sslcrl", "/dev/null/pietto-crl"),
        ("sslcert", "/dev/null/pietto-cert"),
        ("sslkey", "/dev/null/pietto-key"),
        ("passfile", "/dev/null"),
        ("connect_timeout", timeout),
        ("application_name", "pietto_postgres_adbc"),
        ("options", "-c statement_timeout=10000 -c client_encoding=UTF8 -c search_path=pg_catalog -c timezone=UTC -c extra_float_digits=1 -c standard_conforming_strings=on"),
    ]
    .map(|(k, v)| format!("{}={}", quote(k), quote(v)));
    format!("postgresql:///?{}", settings.join("&"))
}

/// py: `_project/project_execution_postgres_adbc_native.py:56`
///
/// # Errors
/// `refuse_ambient`'s, `EXECUTION_AMBIENT_CONNECTION_PROFILE`, `EXECUTION_TARGET`, the owner's
/// `_checkpoint`/`_remaining`, the driver's, `POSTGRES_ADBC_INITIAL_TRANSACTION`.
pub fn connect(owner: &mut PostgresADBCExecution) -> Result<(), OwnerError> {
    refuse_ambient(&["PG"])?;
    let library = drivers()?;
    let Access::PostgresAccess(a) = &owner.request.access else {
        return Err(ExecutionError::new("EXECUTION_TARGET").into());
    };
    // The pinned Linux driver supports require (encryption), verify-full against a caller CA
    // file, or explicit loopback disable. A child of the null character device cannot name a
    // CA/CRL/key, unlike an empty option, which re-enables libpq's home-directory defaults.
    if !null_device() {
        return Err(ExecutionError::new("EXECUTION_AMBIENT_CONNECTION_PROFILE").into());
    }
    let uri = connection_uri(a, &ceil(owner._remaining()?).clamp(2, 10).to_string());
    owner._checkpoint()?;
    let control = owner.control();
    let opened = connecting(
        || control.is_set(),
        move || {
            Database::new(&library, &uri).map(|database| {
                let connection = Connection::new(&database);
                (database, connection)
            })
        },
    )?;
    let (database, connection) = opened.map_err(adbc_error)?;
    owner._database = Some(database);
    owner.event("database_registered", Fact::Str(owner.attempt.clone()));
    owner._checkpoint()?;
    owner.register_connection(connection.map_err(adbc_error)?);
    owner.event("connection_registered", Fact::Str(owner.attempt.clone()));
    let status = owner.transaction_status().unwrap_or("unknown");
    owner.event("initial_transaction_status", Fact::Str(status.to_owned()));
    if status != "idle" {
        return Err(ExecutionError::new("POSTGRES_ADBC_INITIAL_TRANSACTION").into());
    }
    owner._checkpoint()?;
    Ok(())
}

/// py: `_project/project_execution_postgres_adbc_native.py:107`
#[derive(Debug)]
pub struct NativeReply {
    pub sql: Vec<u8>,
    pub arguments: Vec<PyValue>,
    pub rows: Vec<Vec<PyValue>>,
    pub terminal: String,
}
impl PartialEq for NativeReply {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for NativeReply {}
impl std::hash::Hash for NativeReply {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// A driver cell as the carrier value a reply keeps (Python keeps the `as_py()` object).
#[must_use]
pub fn py_value(value: &Native) -> PyValue {
    use crate::_project::project_execution_postgres::result_value;
    use pietto_results::_project::project_arrow_result::Value;
    match result_value(value.clone()) {
        Value::None => PyValue::None,
        Value::Bool(b) => PyValue::Bool(b),
        Value::Int(n) => PyValue::Int(n),
        Value::Float(x) => PyValue::Float(x),
        Value::Str(s) => PyValue::Str(s),
        Value::Decimal(d) => PyValue::Decimal(d),
        Value::Date(d) => PyValue::Date(d),
        Value::Datetime { value, .. } => PyValue::Datetime(value),
        Value::Uuid(u) => PyValue::Uuid(u),
        _ => PyValue::Other,
    }
}

/// `pa.array([v], type=types[t])` of one argument (the canonical text of a Decimal, Date,
/// Timestamp or UUID is a string).
fn param(value: &PyValue, tag: &str) -> Result<Param, OwnerError> {
    // shortcut: pyarrow's conversion errors for a value of another type keep only the class
    // (`ArrowInvalid`/`ArrowTypeError`); every argument here comes from the verified binding,
    // whose values already have the tag's type. Upgrade when a caller can pass another.
    let invalid = || OwnerError::from(Raised::new("ArrowInvalid", "Could not convert"));
    let wrong = || OwnerError::from(Raised::new("ArrowTypeError", "Expected bytes"));
    let overflow = || OwnerError::from(Raised::new("OverflowError", ""));
    Ok(match (tag, value) {
        (_, PyValue::None) => match tag {
            "Int" => Param::Int(None),
            "Bool" => Param::Bool(None),
            "Float" => Param::Float(None),
            _ => Param::Text(None),
        },
        ("Int", PyValue::Int(n)) => Param::Int(Some(int(n).ok_or_else(overflow)?)),
        ("Int", PyValue::Bool(b)) => Param::Int(Some(i64::from(*b))),
        ("Bool", PyValue::Bool(b)) => Param::Bool(Some(*b)),
        ("Float", PyValue::Float(x)) => Param::Float(Some(*x)),
        ("Float", PyValue::Int(n)) => Param::Float(Some(int(n).ok_or_else(overflow)? as f64)),
        ("Int" | "Bool" | "Float", _) => return Err(invalid()),
        (_, PyValue::Str(s)) => Param::Text(Some(
            s.as_str()
                .ok_or_else(|| {
                    OwnerError::from(Raised::new(
                        "UnicodeEncodeError",
                        "'utf-8' codec can't encode",
                    ))
                })?
                .to_owned(),
        )),
        _ => return Err(wrong()),
    })
}

/// The schema dict Python builds per result field: ordinal, name, `str(type)`, nullable and the
/// metadata items hex-encoded.
fn schema_of(fields: &[pietto_drivers::postgres_adbc::Field]) -> Vec<AdbcColumnMeta> {
    let hex = |s: &[u8]| s.iter().map(|b| format!("{b:02x}")).collect::<String>();
    (fields.iter().enumerate())
        .map(|(i, f)| AdbcColumnMeta {
            ordinal: i as i64,
            name: f.name.clone(),
            r#type: f.type_string(),
            metadata: (f.metadata.iter()).map(|(k, v)| (hex(k), hex(v))).collect(),
            nullable: Some(f.nullable),
        })
        .collect()
}

/// py: `_project/project_execution_postgres_adbc_native.py:114`
/// COPY results are retained as bounded Arrow batches before context SQL.
///
/// This avoids concurrent commands on a libpq result stream. The total raw referenced buffers
/// are capped before retention; driver prefetch before a returned batch is outside this cap.
/// No hard native RSS claim is made. Python registers each statement in `owner._statements`;
/// here the caller holds it (a control read closes its own; the owner keeps its submission).
#[derive(Debug)]
pub struct NativeStatement {
    pub sql: Vec<u8>,
    pub arguments: Vec<PyValue>,
    pub tags: Vec<String>,
    pub purpose: &'static str,
    pub copy: bool,
    pub native: Option<Statement>,
    /// Python's `reader is not None`: a result stream is open (only inside `execute`).
    pub reader: bool,
    pub schema: Vec<AdbcColumnMeta>,
    pub batches: VecDeque<Batch>,
    pub offset: usize,
    pub rows: i64,
    pub bytes: i64,
    pub delivered: i64,
    pub pulls: Vec<(i64, i64, i64)>,
    pub terminal: Option<&'static str>,
    pub reader_close: &'static str,
    pub statement_close: &'static str,
    pub closed: bool,
}
impl PartialEq for NativeStatement {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for NativeStatement {}
impl std::hash::Hash for NativeStatement {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl NativeStatement {
    /// py: line 122
    #[must_use]
    pub fn new(
        sql: &[u8],
        arguments: Vec<PyValue>,
        tags: Vec<String>,
        purpose: &'static str,
        copy: bool,
    ) -> Self {
        Self {
            sql: sql.to_vec(),
            arguments,
            tags,
            purpose,
            copy,
            native: None,
            reader: false,
            schema: Vec::new(),
            batches: VecDeque::new(),
            offset: 0,
            rows: 0,
            bytes: 0,
            delivered: 0,
            pulls: Vec::new(),
            terminal: None,
            reader_close: "NOT_STARTED",
            statement_close: "NOT_STARTED",
            closed: false,
        }
    }

    /// py: line 143
    /// `current`: this is the owner's `_statement` (Python's `statement is owner._statement`).
    ///
    /// # Errors
    /// `_execute`'s; a failure after the native statement exists marks the protocol unsafe.
    pub fn execute(
        &mut self,
        owner: &PostgresADBCExecution,
        maximum: i64,
        current: bool,
    ) -> Result<Vec<AdbcColumnMeta>, OwnerError> {
        let result = self._execute(owner, maximum, current);
        if result.is_err() && self.native.is_some() {
            owner._unsafe_protocol.set(true);
            if self.terminal.is_none() {
                self.terminal = Some("ERROR");
            }
        }
        result
    }

    /// py: line 153
    ///
    /// # Errors
    /// The owner's `_checkpoint`, `POSTGRES_ADBC_PARAMETER_TYPES`, the driver's,
    /// `_verify_submission`'s, `EXECUTION_RESOURCE_LIMIT`, `_check_total`'s.
    pub fn _execute(
        &mut self,
        owner: &PostgresADBCExecution,
        maximum: i64,
        current: bool,
    ) -> Result<Vec<AdbcColumnMeta>, OwnerError> {
        owner._checkpoint()?;
        if self.arguments.len() != self.tags.len() {
            return Err(ExecutionError::new("POSTGRES_ADBC_PARAMETER_TYPES").into());
        }
        self.native = Some(Statement::new(&mut *owner.connection_mut()?).map_err(adbc_error)?);
        owner.activate(self.purpose);
        let native = self.native.as_mut().expect("set");
        native.set_use_copy(self.copy).map_err(adbc_error)?;
        native
            .set_batch_size_hint_bytes(owner.request.limits.batch_bytes.min(65536))
            .map_err(adbc_error)?;
        let sql = String::from_utf8(self.sql.clone())
            .map_err(|_| Raised::new("UnicodeDecodeError", "'utf-8' codec can't decode bytes"))?;
        native.set_sql_query(&sql).map_err(adbc_error)?;
        if ["query", "guard", "page"].contains(&self.purpose) {
            owner._verify_submission(self, current)?;
        }
        owner._checkpoint()?;
        let native = self.native.as_mut().expect("set");
        native.prepare().map_err(adbc_error)?;
        if !self.arguments.is_empty() {
            const TYPES: &[&str] = &[
                "Int",
                "Bool",
                "Float",
                "Text",
                "Decimal",
                "Date",
                "Timestamp",
                "UUID",
            ];
            if self.tags.iter().any(|t| !TYPES.contains(&t.as_str())) {
                return Err(ExecutionError::new("POSTGRES_ADBC_PARAMETER_TYPES").into());
            }
            let bound = (self.arguments.iter().zip(&self.tags))
                .map(|(v, t)| param(v, t))
                .collect::<Result<Vec<_>, _>>()?;
            // A one-row batch by construction (POSTGRES_ADBC_PARAMETER_BATCH cannot arise).
            native.bind(bound).map_err(adbc_error)?;
        }
        owner._checkpoint()?;
        let native = self.native.as_mut().expect("set");
        let mut reader = native.execute_query().map_err(adbc_error)?;
        self.reader = true;
        self.schema = schema_of(reader.schema());
        let mut read = || {
            loop {
                owner._checkpoint()?;
                let Some(batch) = reader.next_batch().map_err(adbc_error)? else {
                    self.terminal = Some("NORMAL");
                    break;
                };
                let (nbytes, total) = (batch.nbytes() as i64, batch.total_buffer_size() as i64);
                let charge = nbytes.max(total).max(32);
                self.pulls.push((batch.num_rows as i64, nbytes, total));
                if self.rows + batch.num_rows as i64 > maximum {
                    return Err(ExecutionError::new("EXECUTION_RESOURCE_LIMIT").into());
                }
                owner._check_total(self.bytes + charge, current)?;
                self.rows += batch.num_rows as i64;
                self.bytes += charge;
                if batch.num_rows != 0 {
                    self.batches.push_back(batch);
                }
                owner._checkpoint()?;
            }
            Ok::<_, OwnerError>(())
        };
        let read = read();
        // `_close_reader`: the reader's close cannot fail.
        reader.close();
        self.reader = false;
        self.reader_close = "RETURNED";
        owner.deactivate();
        read?;
        Ok(self.schema.clone())
    }

    /// py: line 246
    /// The reader is closed inside `execute` (see the module doc); nothing is left to close.
    pub fn _close_reader(&mut self) {
        self.reader = false;
    }

    /// py: line 260
    ///
    /// # Errors
    /// The owner's `_checkpoint`; the Python exception of a cell `as_py()` cannot convert.
    pub fn fetch(
        &mut self,
        owner: &PostgresADBCExecution,
        count: usize,
    ) -> Result<Vec<Vec<Native>>, OwnerError> {
        self.fetch_rows(owner, count, Batch::row)
    }

    fn fetch_stored(
        &mut self,
        owner: &PostgresADBCExecution,
        count: usize,
    ) -> Result<Vec<Vec<Native>>, OwnerError> {
        self.fetch_rows(owner, count, Batch::stored_row)
    }

    fn fetch_rows(
        &mut self,
        owner: &PostgresADBCExecution,
        count: usize,
        row: fn(&Batch, usize) -> Result<Vec<Native>, &'static str>,
    ) -> Result<Vec<Vec<Native>>, OwnerError> {
        owner._checkpoint()?;
        let mut rows = Vec::new();
        while let Some(batch) = self.batches.front() {
            if rows.len() >= count {
                break;
            }
            let length = (count - rows.len()).min(batch.num_rows - self.offset);
            for j in self.offset..self.offset + length {
                rows.push(row(batch, j).map_err(|class| Raised::new(class, ""))?);
            }
            self.offset += length;
            self.delivered += length as i64;
            if self.offset == batch.num_rows {
                self.batches.pop_front();
                self.offset = 0;
            }
        }
        owner._checkpoint()?;
        Ok(rows)
    }

    /// The whole result of an unsent statement, at most `maximum` rows.
    fn read(
        &mut self,
        owner: &PostgresADBCExecution,
        maximum: i64,
        fetch: fn(&mut Self, &PostgresADBCExecution, usize) -> Result<Vec<Vec<Native>>, OwnerError>,
    ) -> Result<(Vec<AdbcColumnMeta>, Vec<Vec<Native>>), OwnerError> {
        let schema = self.execute(owner, maximum, false)?;
        let rows = fetch(self, owner, usize::try_from(maximum + 1).unwrap_or(0))?;
        if !self.exhausted() || rows.len() as i64 > maximum {
            return Err(ExecutionError::new("POSTGRES_ADBC_CONTROL_TERMINAL").into());
        }
        Ok((schema, rows))
    }

    /// py: line 279
    #[must_use]
    pub fn exhausted(&self) -> bool {
        self.terminal == Some("NORMAL") && self.batches.is_empty()
    }

    /// py: line 282
    /// The stream handle is released and the native statement closed (neither can fail here).
    pub fn close(&mut self, owner: &PostgresADBCExecution) {
        if self.closed {
            return;
        }
        self.closed = true;
        self._close_reader();
        if self.native.take().is_some() {
            self.statement_close = "RETURNED";
        }
        owner.deactivate();
        self.batches.clear();
    }
}

/// One control read: the result's schema, its rows (`as_py()` objects) and the owned reply.
pub type ControlRead = (Vec<AdbcColumnMeta>, Vec<Vec<Native>>, Arc<NativeReply>);

/// py: `_project/project_execution_postgres_adbc_native.py:321`
///
/// # Errors
/// The statement's, `POSTGRES_ADBC_CONTROL_TERMINAL`, `_charge_internal`'s.
pub fn read_control(
    owner: &PostgresADBCExecution,
    sql: &str,
    arguments: &[PyValue],
    tags: &[&str],
    maximum: i64,
    finalizing: bool,
) -> Result<ControlRead, OwnerError> {
    let mut statement = NativeStatement::new(
        sql.as_bytes(),
        arguments.to_vec(),
        tags.iter().map(|t| (*t).to_owned()).collect(),
        "control",
        false,
    );
    let old = owner.set_finalizing(finalizing);
    let read = (|| {
        let (schema, rows) = statement.read(owner, maximum, NativeStatement::fetch)?;
        if !finalizing {
            owner._charge_internal(&rows, statement.bytes)?;
        }
        let reply = Arc::new(NativeReply {
            sql: statement.sql.clone(),
            arguments: arguments.to_vec(),
            rows: (rows.iter())
                .map(|row| row.iter().map(py_value).collect())
                .collect(),
            terminal: "NORMAL".to_owned(),
        });
        Ok((schema, rows, reply))
    })();
    statement.close(owner);
    owner.set_finalizing(old);
    read
}

/// The rows of a rule's statement, at most `maximum`, each value as [`Batch::stored_row`]
/// gives it. They come through COPY, batch by batch under `max_bytes`: libpq holds any other
/// result whole.
///
/// # Errors
/// As [`read_control`]'s.
pub fn read_stored(
    owner: &PostgresADBCExecution,
    sql: &str,
    maximum: i64,
) -> Result<Vec<Vec<Native>>, OwnerError> {
    let mut statement =
        NativeStatement::new(sql.as_bytes(), Vec::new(), Vec::new(), "control", true);
    let read = statement.read(owner, maximum, NativeStatement::fetch_stored);
    statement.close(owner);
    let (_, rows) = read?;
    owner._charge_internal(&rows, statement.bytes)?;
    Ok(rows)
}

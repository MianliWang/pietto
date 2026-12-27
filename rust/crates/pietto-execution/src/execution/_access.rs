//! Mirror of `pietto.execution._access` (`src/pietto/execution/_access.py`, 205 lines; Pietto 191f0eed).
//!
//! Caller-supplied inputs of one execute() call: constructing them checks nothing (every field is
//! any caller value), execute() checks them. `__reduce_ex__` always raises `TypeError`: its `Err`
//! is that error's text.
#![allow(clippy::upper_case_acronyms)] // Python names kept (RS-6)

use std::convert::Infallible;

use pietto_exec::_project::project_execution::Verify;

use crate::py::Value;

/// `@dataclass(eq=False)`: equality and hash are identity.
macro_rules! identity {
    ($($name:ident),*) => {$(
        impl PartialEq for $name {
            fn eq(&self, other: &Self) -> bool {
                std::ptr::eq(self, other)
            }
        }
        impl Eq for $name {}
        impl std::hash::Hash for $name {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                std::ptr::hash(self, state)
            }
        }
    )*};
}
identity!(
    PostgresAccess,
    PostgresDeploymentPremise,
    MySQLAccess,
    MySQLDeploymentPremise,
    DuckDBArrowInput,
    SQLiteFileInput
);

/// py: `execution/_access.py:21`
#[derive(Debug)]
pub struct PostgresAccess {
    pub host: Value,
    pub port: Value,
    pub database: Value,
    pub user: Value,
    pub password: Value,
    /// Default `"require"`.
    pub sslmode: Value,
    /// Default `None`.
    pub ca_file: Value,
}
impl PostgresAccess {
    /// py: line 47
    ///
    /// # Errors
    /// What `repr()` of a field raises.
    pub fn __repr__(&self) -> Result<String, pyvalue::PyError> {
        // Without a CA the text stays what it was before ca_file existed.
        let ca = match &self.ca_file {
            Value::None => String::new(),
            ca_file => format!(", ca_file={}", ca_file.repr()?),
        };
        Ok(format!(
            "PostgresAccess(host={}, port={}, database={}, user={}, password=<redacted>, sslmode={}{ca})",
            self.host.repr()?,
            self.port.repr()?,
            self.database.repr()?,
            self.user.repr()?,
            self.sslmode.repr()?,
        ))
    }
    /// py: line 56
    pub fn __reduce_ex__(&self, _protocol: &Value) -> Result<Infallible, String> {
        Err("PostgresAccess holds a credential; it cannot be pickled or copied".to_owned())
    }
    /// `ex.PostgresAccess(host, port, database, user, password, sslmode, ca_file)` of the
    /// caller's fields, unchecked (`_verify_caller_inputs` checks them in its request's order): see
    /// `private_text` and `private_port`; a `ca_file` that is neither `None` nor a `str` becomes
    /// `""`, refused as the same EXECUTION_ACCESS_PROFILE.
    pub fn private(&self) -> pietto_exec::_project::project_execution::PostgresAccess {
        pietto_exec::_project::project_execution::PostgresAccess {
            host: private_text(&self.host),
            port: private_port(&self.port),
            database: private_text(&self.database),
            user: private_text(&self.user),
            password: private_text(&self.password),
            sslmode: private_text(&self.sslmode),
            ca_file: match &self.ca_file {
                Value::None => None,
                ca_file => Some(private_text(ca_file)),
            },
        }
    }
}

/// A caller's field as the private access's `str`: a `str`'s text, or `""` for any other value.
/// Every check that refuses a non-`str` field refuses `""` with the same code at the same step
/// (`_verify_caller_inputs`, the deployment premises' schemas). shortcut: a lone surrogate
/// becomes U+FFFD, which no check before the connection tells apart (Python's connection then
/// fails to encode it); keep a `PyStr` in the private access if that ever matters.
pub(crate) fn private_text(value: &Value) -> String {
    match value {
        Value::Str(text) => (text.code_points())
            .map(|c| char::from_u32(c).unwrap_or('\u{FFFD}'))
            .collect(),
        _ => String::new(),
    }
}

/// A deployment premise's `schemas` as the execute path hands them on unchanged (py
/// `_handle.py:596`): a `tuple`'s items as [`private_text`]; any other value is empty, which the
/// private verifier refuses with the same `*_DEPLOYMENT_PREMISE_SCOPE` at the same step as
/// Python's `type(premise.schemas) is not tuple`.
pub(crate) fn private_schemas(value: &Value) -> Vec<String> {
    match value {
        Value::Tuple(items) => items.iter().map(private_text).collect(),
        _ => Vec::new(),
    }
}

/// A caller's `port`: an exact `int` in `i64`, else 0; `_verify_caller_inputs` refuses both
/// (`type(port) is not int or not 1 <= port <= 65535`) with EXECUTION_ACCESS.
fn private_port(value: &Value) -> i64 {
    value.small_int().unwrap_or(0)
}

/// py: `execution/_access.py:63`
#[derive(Debug)]
pub struct PostgresDeploymentPremise {
    pub schemas: Value,
    /// Keyword-only, default `"catalog"`.
    pub verify: Value,
}
/// A deployment premise's dataclass `repr()`, which leaves `verify` out at its default.
fn premise_repr(class: &str, schemas: &Value, verify: &Value) -> Result<String, pyvalue::PyError> {
    let shown = match verify_value(verify) {
        Some(Verify::Catalog) => String::new(),
        _ => format!(", verify={}", verify.repr()?),
    };
    Ok(format!("{class}(schemas={}{shown})", schemas.repr()?))
}

/// The meaning of a `verify` that is exactly one of its three texts.
pub(crate) fn verify_value(verify: &Value) -> Option<Verify> {
    match verify {
        Value::Str(text) => Verify::of(text.as_str()?),
        _ => None,
    }
}

/// A deployment premise as the execute path hands it on: [`private_schemas`] and `verify`. A
/// `verify` that is not one of its three texts gives no schemas, which the private verifier
/// refuses with the route's `*_DEPLOYMENT_PREMISE_SCOPE` (PIE-R1002) at the premise's step,
/// before any connection (P87-6: the premise's existing input word).
fn premise_private(schemas: &Value, verify: &Value) -> (Vec<String>, Verify) {
    match verify_value(verify) {
        Some(verify) => (private_schemas(schemas), verify),
        None => (Vec::new(), Verify::Catalog),
    }
}

impl PostgresDeploymentPremise {
    /// The dataclass `repr()` ([`premise_repr`]).
    ///
    /// # Errors
    /// What `repr()` of a field raises.
    pub fn __repr__(&self) -> Result<String, pyvalue::PyError> {
        premise_repr("PostgresDeploymentPremise", &self.schemas, &self.verify)
    }
    /// [`premise_private`].
    pub(crate) fn private(&self) -> (Vec<String>, Verify) {
        premise_private(&self.schemas, &self.verify)
    }
    /// py: line 81
    pub fn __reduce_ex__(&self, _protocol: &Value) -> Result<Infallible, String> {
        Err(
            "PostgresDeploymentPremise is a per-call commitment; it cannot be pickled or copied"
                .to_owned(),
        )
    }
}

/// py: `execution/_access.py:89`
#[derive(Debug)]
pub struct MySQLAccess {
    pub host: Value,
    pub port: Value,
    pub database: Value,
    pub user: Value,
    pub password: Value,
    pub ca_file: Value,
    pub account: Value,
    /// Default `"NONE"`.
    pub roles: Value,
}
impl MySQLAccess {
    /// py: line 108
    ///
    /// # Errors
    /// What `repr()` of a field raises.
    pub fn __repr__(&self) -> Result<String, pyvalue::PyError> {
        Ok(format!(
            "MySQLAccess(host={}, port={}, database={}, user={}, password=<redacted>, ca_file={}, account={}, roles={})",
            self.host.repr()?,
            self.port.repr()?,
            self.database.repr()?,
            self.user.repr()?,
            self.ca_file.repr()?,
            self.account.repr()?,
            self.roles.repr()?,
        ))
    }
    /// py: line 116
    pub fn __reduce_ex__(&self, _protocol: &Value) -> Result<Infallible, String> {
        Err("MySQLAccess holds a credential; it cannot be pickled or copied".to_owned())
    }
    /// `ex.MySQLAccess(host, port, database, user, password, ca_file, account, roles,
    /// verify_identity=True, loopback_tls_exception=False)` of the caller's fields, unchecked, as
    /// `PostgresAccess::private` (a non-`str` `ca_file`, `account` or `roles` becomes `""`, refused
    /// as the same EXECUTION_ACCESS_PROFILE).
    pub fn private(&self) -> pietto_exec::_project::project_execution::MySQLAccess {
        pietto_exec::_project::project_execution::MySQLAccess {
            host: private_text(&self.host),
            port: private_port(&self.port),
            database: private_text(&self.database),
            user: private_text(&self.user),
            password: private_text(&self.password),
            ca_file: private_text(&self.ca_file),
            account: private_text(&self.account),
            roles: private_text(&self.roles),
            verify_identity: true,
            loopback_tls_exception: false,
            transaction_observation: "performance_schema_own_transaction".to_owned(),
        }
    }
}

/// py: `execution/_access.py:123`
#[derive(Debug)]
pub struct MySQLDeploymentPremise {
    pub schemas: Value,
    /// Keyword-only, default `"catalog"`.
    pub verify: Value,
}
impl MySQLDeploymentPremise {
    /// The dataclass `repr()` ([`premise_repr`]).
    ///
    /// # Errors
    /// What `repr()` of a field raises.
    pub fn __repr__(&self) -> Result<String, pyvalue::PyError> {
        premise_repr("MySQLDeploymentPremise", &self.schemas, &self.verify)
    }
    /// [`premise_private`].
    pub(crate) fn private(&self) -> (Vec<String>, Verify) {
        premise_private(&self.schemas, &self.verify)
    }
    /// py: line 137
    pub fn __reduce_ex__(&self, _protocol: &Value) -> Result<Infallible, String> {
        Err(
            "MySQLDeploymentPremise is a per-call commitment; it cannot be pickled or copied"
                .to_owned(),
        )
    }
}

/// A limit count: an exact `int` (never `bool`). shortcut: an int past i64 saturates; Python
/// compares it exactly, which no row or byte count reaches. Upgrade if a limit is ever echoed back.
fn limit_count(value: &Value) -> Option<i64> {
    match value {
        Value::Int(n) => Some(n.decimal_unlimited().parse::<i64>().unwrap_or(
            if n.decimal_unlimited().starts_with('-') {
                i64::MIN
            } else {
                i64::MAX
            },
        )),
        _ => None,
    }
}

/// py: `execution/_access.py:145`
#[derive(Debug)]
pub struct DuckDBArrowInput {
    pub name: Value,
    pub table: Value,
}
impl DuckDBArrowInput {
    /// py: line 160
    ///
    /// # Errors
    /// What `repr()` of the name raises.
    pub fn __repr__(&self) -> Result<String, pyvalue::PyError> {
        Ok(format!(
            "DuckDBArrowInput(name={}, table=<{}>)",
            self.name.repr()?,
            self.table.type_name()
        ))
    }
    /// py: line 165
    pub fn __reduce_ex__(&self, _protocol: &Value) -> Result<Infallible, String> {
        Err(
            "DuckDBArrowInput holds a caller-owned table; it cannot be pickled or copied"
                .to_owned(),
        )
    }
}

/// A caller's table as the shell reads it: an object whose type is exactly `pyarrow.lib.Table`
/// (with `pyarrow.lib` loaded), its columns imported through the Arrow C data interface only when
/// the `duckdb_arrow` route's checks before its capture pass (`_duckdb.prepare`).
pub trait CallerTable: Send + Sync {
    /// `repr(table)`.
    fn repr(&self) -> String;
    /// `table.num_rows`.
    fn num_rows(&self) -> i64;
    /// The schema's fields in order: each name (`None` when it is not UTF-8, which equals no
    /// column, as PyArrow's lookup by a `str` never finds it), and its type when it is a plain
    /// Arrow type (`None` for an extension type or one arrow-rs cannot import, which equals no
    /// type the route expects).
    fn fields(&self) -> Vec<(Option<String>, Option<arrow_schema::DataType>)>;
    /// `str(table.schema.field(index).type)`, for the message about a column of another type.
    fn type_name(&self, index: usize) -> String;
    /// `table.column(index).nbytes` as the caller's PyArrow counts it (the capture's byte limit).
    fn nbytes(&self, index: usize) -> i64;
    /// `table.column(index).chunks`, imported as they are: no validation beyond the import's own.
    fn chunks(&self, index: usize) -> Vec<arrow_array::ArrayRef>;
}

/// A `CallerTable` as a `Value`: equal only to itself (Python identity).
#[derive(Clone)]
pub struct ArrowTable(pub std::sync::Arc<dyn CallerTable>);
impl PartialEq for ArrowTable {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}
impl std::fmt::Debug for ArrowTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ArrowTable")
    }
}

/// py: `execution/_access.py:173`
#[derive(Debug)]
pub struct SQLiteFileInput {
    pub path: Value,
}
impl SQLiteFileInput {
    /// py: line 184
    pub fn __reduce_ex__(&self, _protocol: &Value) -> Result<Infallible, String> {
        Err("SQLiteFileInput names a caller-owned file; it cannot be pickled or copied".to_owned())
    }
}

/// The explicit limits of one `duckdb_arrow` call; a `None` field keeps its default.
#[derive(Debug, Clone, PartialEq)]
pub struct DuckDBArrowResources {
    pub input_bytes: Value,
    pub memory_bytes: Value,
    pub threads: Value,
}
impl DuckDBArrowResources {
    /// The dataclass `repr()`.
    ///
    /// # Errors
    /// What `repr()` of a field raises.
    pub fn __repr__(&self) -> Result<String, pyvalue::PyError> {
        Ok(format!(
            "DuckDBArrowResources(input_bytes={}, memory_bytes={}, threads={})",
            self.input_bytes.repr()?,
            self.memory_bytes.repr()?,
            self.threads.repr()?,
        ))
    }
}

/// py: `execution/_access.py:191` (a frozen dataclass with value equality).
#[derive(Debug, Clone, PartialEq)]
pub struct ExecutionLimits {
    pub batch_rows: Value,
    pub batch_bytes: Value,
    pub max_rows: Value,
    pub max_bytes: Value,
    pub seconds: Value,
    pub second_run: Value,
}
impl Default for ExecutionLimits {
    fn default() -> Self {
        let int = |n: i64| Value::Int(pyvalue::PyInt::from(n));
        Self {
            batch_rows: int(256),
            batch_bytes: int(1024 * 1024),
            max_rows: int(1_048_576),
            max_bytes: int(64 * 1024 * 1024),
            seconds: Value::Float(20.0),
            second_run: Value::Bool(true),
        }
    }
}
impl ExecutionLimits {
    /// The dataclass `repr()`.
    ///
    /// # Errors
    /// What `repr()` of a field raises.
    pub fn __repr__(&self) -> Result<String, pyvalue::PyError> {
        Ok(format!(
            "ExecutionLimits(batch_rows={}, batch_bytes={}, max_rows={}, max_bytes={}, seconds={}, second_run={})",
            self.batch_rows.repr()?,
            self.batch_bytes.repr()?,
            self.max_rows.repr()?,
            self.max_bytes.repr()?,
            self.seconds.repr()?,
            self.second_run.repr()?,
        ))
    }

    /// `ex.ExecutionLimits(*fields)` of the caller's values, unchecked (a live request checks them
    /// last, in `verify_execution_limits`): a count that is not an exact `int` becomes 0, as
    /// `max_bytes` does beside a `second_run` that is no `bool`, and a `seconds` that is not an
    /// `int` or `float` NaN, which that check refuses with the same EXECUTION_LIMITS. The flag:
    /// `seconds` is an `int` past the float range (inf here), where Python's check raises
    /// `math.isfinite`'s OverflowError once the counts pass.
    pub fn private(
        &self,
    ) -> (
        pietto_exec::_project::project_execution::ExecutionLimits,
        bool,
    ) {
        let count = |value| limit_count(value).unwrap_or(0);
        let (seconds, overflow) = match &self.seconds {
            Value::Int(_) | Value::Float(_) => match self.seconds.float() {
                Some(Ok(seconds)) => (seconds, false),
                _ => (f64::INFINITY, true),
            },
            _ => (f64::NAN, false),
        };
        let limits = pietto_exec::_project::project_execution::ExecutionLimits {
            batch_rows: count(&self.batch_rows),
            batch_bytes: count(&self.batch_bytes),
            max_rows: count(&self.max_rows),
            max_bytes: if matches!(self.second_run, Value::Bool(_)) {
                count(&self.max_bytes)
            } else {
                0
            },
            seconds,
            second_run: matches!(self.second_run, Value::Bool(true)),
        };
        (limits, overflow)
    }

    /// `ex.verify_execution_limits(ex.ExecutionLimits(*fields))` (py `project_execution.py:537`)
    /// over the caller's values: the private limits, or what the check raises.
    ///
    /// # Errors
    /// `ExecutionError("EXECUTION_LIMITS")`, or the `OverflowError` of `math.isfinite` on an
    /// `int` seconds past the float range.
    pub fn verified(
        &self,
    ) -> Result<
        pietto_exec::_project::project_execution::ExecutionLimits,
        Box<crate::execution::_errors::Raised>,
    > {
        use crate::execution::_errors::Raised;
        use pietto_exec::_project::project_execution::{ExecutionError, verify_execution_limits};
        let refused = || {
            Box::new(Raised::from(
                &pietto_plan::_project::project_sql_plan::Raised::from(ExecutionError::new(
                    "EXECUTION_LIMITS",
                )),
            ))
        };
        let counts = [
            &self.batch_rows,
            &self.batch_bytes,
            &self.max_rows,
            &self.max_bytes,
        ]
        .map(limit_count);
        let [
            Some(batch_rows),
            Some(batch_bytes),
            Some(max_rows),
            Some(max_bytes),
        ] = counts
        else {
            return Err(refused());
        };
        let Value::Bool(second_run) = self.second_run else {
            return Err(refused());
        };
        if [batch_rows, batch_bytes, max_rows, max_bytes]
            .iter()
            .any(|&v| v <= 0)
            || batch_rows > 4096
            || batch_bytes > 8 * 1024 * 1024
        {
            return Err(refused());
        }
        let seconds = match &self.seconds {
            Value::Int(_) | Value::Float(_) => match self.seconds.float() {
                Some(Ok(seconds)) => seconds,
                _ => {
                    return Err(Box::new(Raised::new(
                        ("builtins", "OverflowError"),
                        "int too large to convert to float",
                    )));
                }
            },
            _ => return Err(refused()),
        };
        let limits = pietto_exec::_project::project_execution::ExecutionLimits {
            batch_rows,
            batch_bytes,
            max_rows,
            max_bytes,
            seconds,
            second_run,
        };
        verify_execution_limits(&limits).map_err(|error| {
            Box::new(Raised::from(
                &pietto_plan::_project::project_sql_plan::Raised::from(error),
            ))
        })?;
        Ok(limits)
    }
}

/// `tuple(value)` of a premise's `schemas`: a `tuple`'s items, a `str`'s characters, a `bytes`'
/// ints, a `dict`'s keys; `TypeError` otherwise. shortcut: another iterable (a `list`, a `set`,
/// a `pyarrow.Table`) reaches this crate as an opaque value and is refused as not iterable where
/// Python copies it; the shell would have to pass its items.
pub(crate) fn _tuple(
    value: &Value,
) -> Result<Vec<Value>, pietto_plan::_project::project_sql_plan::Raised> {
    Ok(match value {
        Value::Tuple(items) => items.clone(),
        Value::Str(text) => (text.code_points())
            .filter_map(|c| pyvalue::PyStr::from_code_points([c]).ok())
            .map(Value::Str)
            .collect(),
        Value::Bytes(bytes) => (bytes.iter())
            .map(|b| Value::Int(pyvalue::PyInt::from(i64::from(*b))))
            .collect(),
        Value::Dict(pairs) => pairs.iter().map(|(key, _)| key.clone()).collect(),
        other => {
            return Err(pietto_plan::_project::project_sql_plan::Raised::new(
                "TypeError",
                &format!("'{}' object is not iterable", other.type_name()),
            ));
        }
    })
}

/// Python's `verify_execution_limits` raises `math.isfinite`'s OverflowError where an `int`
/// seconds past the float range (inf in the private limits) is refused, once the counts pass.
pub(crate) fn _overflowed(
    error: pietto_plan::_project::project_sql_plan::Raised,
    limits: &pietto_exec::_project::project_execution::ExecutionLimits,
    overflow: bool,
) -> pietto_plan::_project::project_sql_plan::Raised {
    let counts = pietto_exec::_project::project_execution::ExecutionLimits {
        seconds: 1.0,
        ..limits.clone()
    };
    if overflow
        && error.class == "ExecutionError"
        && error.message == "EXECUTION_LIMITS"
        && pietto_exec::_project::project_execution::verify_execution_limits(&counts).is_ok()
    {
        return pietto_plan::_project::project_sql_plan::Raised::new(
            "OverflowError",
            "int too large to convert to float",
        );
    }
    error
}

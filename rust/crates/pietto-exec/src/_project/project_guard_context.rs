//! Mirror of `pietto._project.project_guard_context` (`src/pietto/_project/project_guard_context.py`, 452 lines; Pietto 191f0eed).
//!
//! Python's guard runtime reads its owner and context by duck typing; here the owner is the
//! [`GuardOwner`] face (the observed test owner now, the three route owners when they are typed)
//! and a context is a [`GuardContextFace`] (its Python class name, program, route and
//! `verify_owned`). Python's frozen dataclasses are immutable `Arc`s here, so the snapshots
//! Python keeps against attribute mutation (`_context_state`) have nothing left to catch.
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

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_emit::_project::project_sql_emission_rows::field_realization;
use pietto_plan::_project::project_sql_emission_parameters::{PyValue, same_value};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_results::_project::project_result_output::source_read_columns;
use pyvalue::PyStr;

use pietto_drivers::Value as Native;
use pietto_drivers::postgres::adapt::Param;
use pietto_drivers::postgres::conn::{Cursor, TransactionStatus};

use crate::_project::project_execution::results_raised;
use crate::_project::project_execution_postgres::{Fact, OwnerError, PostgresExecution};
use crate::_project::project_execution_reader::{NativeMeta, PgColumnMeta, check_native_column};
use crate::_project::project_execution_source::{ConnectionIdentity, SourceAdmissions};
use crate::_project::project_guard_program::{GuardProgram, value_error};
use crate::_project::project_guard_runtime::{GuardRequest, GuardRun, ObservedGuardRequest};
use crate::_project::project_guard_verification::verify_program;
use crate::py::ArtifactFields;

/// The owner a guard run charges and checks (Python's duck-typed `owner`: `_remaining()`,
/// `_cancel.is_set()`, `request.limits.max_bytes` and `_guard_bytes`). `as_any` is
/// `type(owner) is ...` for a context's `verify_owned`.
pub trait GuardOwner {
    /// `owner._remaining()`: the seconds left, or the owner's lifetime/deadline refusal.
    ///
    /// # Errors
    /// The owner's refusal (`TimeoutError` `EXECUTION_DEADLINE` once the deadline passed).
    fn _remaining(&self) -> Result<f64, Raised>;
    /// `owner._cancel.is_set()`.
    fn cancelled(&self) -> bool;
    /// `owner.request.limits.max_bytes`.
    fn max_bytes(&self) -> i64;
    /// `owner._guard_bytes`.
    fn guard_bytes(&self) -> &AtomicI64;
    fn as_any(&self) -> &dyn std::any::Any;
}

/// The methods of [`GuardContextFace`], apart from its auto traits: `EmissionArtifactMethods` says why.
pub trait GuardContextFaceMethods {
    fn class(&self) -> &'static str;
    fn program(&self) -> &Arc<GuardProgram>;
    fn route(&self) -> &str;
    /// `separate_allowed`: only a refined program has a separate guard statement.
    fn separate_allowed(&self) -> bool {
        self.program().refinement.is_some()
    }
    /// # Errors
    /// The context's lifetime refusal.
    fn verify_owned(&self, owner: &dyn GuardOwner) -> Result<(), Raised>;
}
/// A guard context as `GuardRun` reads it: `type(context).__name__`, `program`, `route`,
/// `separate_allowed` and `verify_owned(owner)`.
pub trait GuardContextFace: GuardContextFaceMethods + Send + Sync {}

/// py: `_project/project_guard_context.py:10`
pub struct GuardContext {
    pub program: Arc<GuardProgram>,
    pub route: String,
    pub session_id: i64,
    pub role: String,
    pub isolation: String,
    pub environment: Vec<PyValue>,
    /// `(source, descriptor)` of each admitted source.
    pub sources: Vec<(Arc<BoundSource>, Vec<PyValue>)>,
    /// The owner that admitted it (`PostgresExecution::id`).
    pub owner: u64,
    pub connection: ConnectionIdentity,
    pub transaction: Arc<crate::py::Object>,
    pub native_transaction: String,
}
impl PartialEq for GuardContext {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for GuardContext {}
impl std::hash::Hash for GuardContext {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl GuardContextFace for GuardContext {}
impl GuardContextFaceMethods for GuardContext {
    fn class(&self) -> &'static str {
        "GuardContext"
    }
    fn program(&self) -> &Arc<GuardProgram> {
        &self.program
    }
    fn route(&self) -> &str {
        &self.route
    }
    /// py: line 27
    fn verify_owned(&self, owner: &dyn GuardOwner) -> Result<(), Raised> {
        let lifetime = || value_error("GUARD_CONTEXT_LIFETIME");
        let Some(owner) = owner.as_any().downcast_ref::<PostgresExecution>() else {
            return Err(lifetime());
        };
        let (Some(guarded), Some(context)) = (&owner.guarded_request, &owner.context) else {
            return Err(lifetime());
        };
        let connection = owner.connection();
        let Some(connection) = connection.as_ref() else {
            return Err(lifetime());
        };
        let own =
            (owner._guard_context.as_ref()).is_some_and(|c| std::ptr::eq(Arc::as_ptr(c), self));
        let transaction =
            (owner._guard_transaction.as_ref()).is_some_and(|t| Arc::ptr_eq(t, &self.transaction));
        if !Arc::ptr_eq(&guarded.program, &self.program)
            || self.route != "postgres_rows"
            || self.owner != owner.id()
            || !own
            || !transaction
            || !self.connection.is(connection)
            || connection.closed()
            || owner.closed()
            || owner.transaction() != "OPEN"
            || connection.transaction_status() != TransactionStatus::InTrans
            || self.session_id != i64::from(connection.backend_pid())
            || Some(self.session_id) != owner.session_id
            || self.role != owner.access().user
            || context.len() < 4
            || context[0] != self.role
            || context[1] != self.isolation
            || context[2] != "on"
            || context[3] != "UTF8"
        {
            return Err(lifetime());
        }
        if let Some(query) = &self.program.refinement {
            let Some(admissions) = &owner.source_admissions else {
                return Err(value_error("GUARD_SOURCE_VECTOR"));
            };
            let read = source_read_columns(&query.output).map_err(results_raised)?;
            admissions.verify(Some(connection), &query.sources, &read)?;
        }
        Ok(())
    }
}

/// py: `_project/project_guard_context.py:66`
///
/// # Errors
/// `verify_program`'s, `GUARD_CONTEXT_OWNER`, `EXECUTION_CANCELED` (a ValueError here), the
/// owner's `_remaining`, `charge_guard`'s, `GUARD_SOURCE_CONTEXT`, `GUARD_SOURCE_SCHEMA_ROWS`,
/// `verify_guard_source_columns`', `_postgres_context`'s, `verify_owned`'s, the driver's.
pub fn admit_postgres_guard_context(
    owner: &mut PostgresExecution,
    program: &Arc<GuardProgram>,
) -> Result<Arc<GuardContext>, OwnerError> {
    verify_program(program)?;
    if owner.connection().is_none()
        || owner.transaction() != "OPEN"
        || owner.context.is_none()
        || owner.session_id.is_none()
    {
        return Err(value_error("GUARD_CONTEXT_OWNER").into());
    }
    let sources = program.preparation.artifact.fields().sources().to_vec();
    let mut observations = Vec::new();
    for source in &sources {
        checkpoint(owner)?;
        owner
            .guard_events
            .push(("context_statement_open", Fact::Int(source.position)));
        // The statement's cursor is local: closing it cannot fail, so the event below always
        // follows (Python's `else` of the close).
        let observed = admit_source(owner, program, source);
        owner
            .guard_events
            .push(("context_statement_closed", Fact::Int(source.position)));
        observations.push((source.clone(), observed?));
    }
    let native = _postgres_context(owner)?;
    let transaction = Arc::new(crate::py::Object);
    owner._guard_transaction = Some(transaction.clone());
    let release = match owner.request.artifact.fields() {
        ArtifactFields::Project(a) => a.request.release.clone(),
        ArtifactFields::Compiled(a) => a.request.release.clone(),
    };
    let row = owner.context.clone().unwrap_or_default();
    let context = Arc::new(GuardContext {
        program: program.clone(),
        route: "postgres_rows".to_owned(),
        session_id: owner.session_id.unwrap_or_default(),
        role: row[0].clone(),
        isolation: row[1].clone(),
        environment: [release.as_str(), "UTF8", "pg_catalog"]
            .map(|s| PyValue::Str(PyStr::from(s)))
            .to_vec(),
        sources: observations,
        owner: owner.id(),
        connection: match owner.connection().as_ref() {
            Some(connection) => ConnectionIdentity::of(connection),
            None => return Err(value_error("GUARD_CONTEXT_OWNER").into()),
        },
        transaction,
        native_transaction: native_text(&native[2]),
    });
    owner._guard_context = Some(context.clone());
    context.verify_owned(owner)?;
    Ok(context)
}

/// `owner._remaining(); if owner._cancel.is_set(): raise ValueError("EXECUTION_CANCELED")`.
fn checkpoint(owner: &PostgresExecution) -> Result<(), Raised> {
    owner._remaining()?;
    if owner.cancelled() {
        return Err(value_error("EXECUTION_CANCELED"));
    }
    Ok(())
}

/// `len(str(value).encode("utf-8")) + 8` of a fetched value.
fn charge_of(value: &Native) -> i64 {
    let text = match value {
        Native::None => "None".to_owned(),
        Native::Bool(true) => "True".to_owned(),
        Native::Bool(false) => "False".to_owned(),
        Native::Int(n) => n.decimal_unlimited(),
        Native::Str(s) => s.as_str().unwrap_or_default().to_owned(),
        other => other.repr(),
    };
    text.len() as i64 + 8
}

/// A fetched text value (`str`), or "" for any other.
fn native_text(value: &Native) -> String {
    match value {
        Native::Str(s) => s.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

/// One statement on a fresh local cursor of the owner's connection, all rows fetched; the
/// description is the cursor's.
fn fetch(
    owner: &PostgresExecution,
    sql: &str,
    arguments: Option<&[Param]>,
) -> Result<(Vec<NativeMeta>, Vec<Vec<Native>>), OwnerError> {
    let mut cursor = Cursor::new();
    cursor.execute(&mut *owner.connection_mut()?, sql, arguments, None)?;
    let metadata = (cursor.description().unwrap_or_default().iter())
        .map(|c| {
            NativeMeta::Postgres(PgColumnMeta {
                name: c.name.clone(),
                type_code: i64::from(c.type_code),
                null_ok: c.null_ok(),
                precision: c.precision.map(i64::from),
                scale: c.scale.map(i64::from),
                display_size: c.display_size.map(i64::from),
                internal_size: c.internal_size.map(i64::from),
            })
        })
        .collect();
    let rows = cursor.fetchall()?;
    cursor.close();
    Ok((metadata, rows))
}

/// One source's descriptor and column checks (the body of Python's per-source `try`).
fn admit_source(
    owner: &PostgresExecution,
    program: &GuardProgram,
    source: &Arc<BoundSource>,
) -> Result<Vec<PyValue>, OwnerError> {
    let sql = "SELECT c.oid::bigint,c.relkind::text,c.relrowsecurity,pg_catalog.pg_get_userbyid(c.relowner),COALESCE('security_invoker=true'=ANY(c.reloptions),false) FROM pg_catalog.pg_class AS c JOIN pg_catalog.pg_namespace AS n ON n.oid=c.relnamespace WHERE n.nspname=$1 AND c.relname=$2";
    charge_guard(
        owner,
        (sql.len() + source.namespace.len() + source.name.len()) as i64,
    )?;
    let (_, rows) = fetch(
        owner,
        sql,
        Some(&[
            Param::Str(PyStr::from(source.namespace.as_str())),
            Param::Str(PyStr::from(source.name.as_str())),
        ]),
    )?;
    if rows.len() != 1 || rows[0].len() != 5 || !matches!(rows[0][0], Native::Int(_)) {
        return Err(value_error("GUARD_SOURCE_CONTEXT").into());
    }
    let descriptor = rows.into_iter().next().unwrap_or_default();
    charge_guard(owner, descriptor.iter().map(charge_of).sum())?;
    let Some(names) = usize::try_from(source.position)
        .ok()
        .and_then(|p| program.source_reads.get(p))
    else {
        return Err(Raised::new("IndexError", "tuple index out of range").into());
    };
    let schema = guard_source_schema_sql(source, names, "postgres")
        .map_err(|e| Raised::new("SourceAdmissionError", &e.0))?;
    let mut metadata = Vec::new();
    if let Some(schema) = schema {
        checkpoint(owner)?;
        charge_guard(owner, schema.len() as i64)?;
        let (described, rows) = fetch(owner, &schema, None)?;
        metadata = described;
        if !rows.is_empty() {
            return Err(value_error("GUARD_SOURCE_SCHEMA_ROWS").into());
        }
    }
    let sql = "SELECT a.attname,c.collname FROM pg_catalog.pg_attribute AS a JOIN pg_catalog.pg_collation AS c ON c.oid=a.attcollation WHERE a.attrelid=$1::oid AND a.attnum>0 AND NOT a.attisdropped ORDER BY a.attnum";
    charge_guard(owner, sql.len() as i64 + 8)?;
    checkpoint(owner)?;
    let oid = match &descriptor[0] {
        Native::Int(n) => Param::Int(n.clone()),
        _ => Param::None,
    };
    let (_, collations) = fetch(owner, sql, Some(&[oid]))?;
    let metadata_charge: i64 = (metadata.iter())
        .map(|meta| match meta {
            NativeMeta::Postgres(m) => {
                m.name.len() as i64 + 8 + m.type_code.to_string().len() as i64 + 8 + 4 + 8
            }
            _ => 0,
        })
        .sum();
    let collation_charge: i64 = collations.iter().flatten().map(charge_of).sum();
    charge_guard(owner, metadata_charge + collation_charge)?;
    let collations: Vec<(String, String)> = (collations.iter())
        .map(|row| {
            (
                row.first().map(native_text).unwrap_or_default(),
                row.get(1).map(native_text).unwrap_or_default(),
            )
        })
        .collect();
    verify_guard_source_columns(source, names, &metadata, &collations, "postgres_rows")?;
    checkpoint(owner)?;
    let plain = |v: &Native| match v {
        Native::None => PyValue::None,
        Native::Bool(b) => PyValue::Bool(*b),
        Native::Int(n) => PyValue::Int(n.clone()),
        Native::Str(s) => PyValue::Str(s.clone()),
        _ => PyValue::Other,
    };
    Ok(descriptor.iter().map(plain).collect())
}

/// py: `_project/project_guard_context.py:184`
/// Test-transport observation lifetime; never a PG execution capability. Python's `owner` field
/// is the owner whose `context` this is (`verify_owned` checks `owner.context is self`).
pub struct ObservedGuardContext {
    pub program: Arc<GuardProgram>,
    pub route: String,
    pub session_id: i64,
    pub role: String,
    pub environment: Vec<PyValue>,
    /// `(source, observation)`; an empty observation is Python's falsy one.
    pub sources: Vec<(Arc<BoundSource>, Vec<PyValue>)>,
    pub admissions: Option<Arc<SourceAdmissions>>,
    pub transaction: Arc<crate::py::Object>,
}
impl PartialEq for ObservedGuardContext {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ObservedGuardContext {}
impl std::hash::Hash for ObservedGuardContext {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// Python `==` of two tuples of session facts.
fn values_eq(left: &[PyValue], right: &[PyValue]) -> bool {
    left.len() == right.len()
        && (left.iter().zip(right)).all(|(l, r)| same_value(l, r).unwrap_or(false))
}

/// `artifact.request.release`.
fn release(fields: ArtifactFields<'_>) -> &str {
    match fields {
        ArtifactFields::Project(a) => &a.request.release,
        ArtifactFields::Compiled(a) => &a.request.release,
    }
}

impl GuardContextFace for ObservedGuardContext {}
impl GuardContextFaceMethods for ObservedGuardContext {
    fn class(&self) -> &'static str {
        "ObservedGuardContext"
    }
    fn program(&self) -> &Arc<GuardProgram> {
        &self.program
    }
    fn route(&self) -> &str {
        &self.route
    }
    /// py: line 201
    fn verify_owned(&self, owner: &dyn GuardOwner) -> Result<(), Raised> {
        let Some(owner) = owner.as_any().downcast_ref::<ObservedGuardOwner>() else {
            return Err(value_error("GUARD_OBSERVED_LIFETIME"));
        };
        if !std::ptr::eq(Arc::as_ptr(&owner.context), self)
            || owner.closed()
            || !Arc::ptr_eq(&owner.transaction, &self.transaction)
            || !Arc::ptr_eq(&owner.request.program, &self.program)
        {
            return Err(value_error("GUARD_OBSERVED_LIFETIME"));
        }
        let fields = self.program.preparation.artifact.fields();
        let family = fields.family();
        let mysql = self.route == "mysql_rows";
        if !["postgres_rows", "mysql_rows", "postgres_adbc"].contains(&self.route.as_str())
            || family != if mysql { "mysql" } else { "postgres" }
        {
            return Err(value_error("GUARD_OBSERVED_ROUTE"));
        }
        let text = |value: &str| PyValue::Str(PyStr::from(value));
        let expected = [
            text(release(fields)),
            text(&owner.request.isolation),
            PyValue::Bool(true),
            text(if family == "mysql" { "utf8mb4" } else { "UTF8" }),
        ];
        if self.session_id <= 0
            || self.role.is_empty()
            || !values_eq(
                &self.environment[..self.environment.len().min(4)],
                &expected,
            )
        {
            return Err(value_error("GUARD_OBSERVED_ENVIRONMENT"));
        }
        let expected = fields.sources();
        if self.sources.len() != expected.len()
            || (self.sources.iter().zip(expected)).any(|((item, observation), source)| {
                !Arc::ptr_eq(item, source) || observation.is_empty()
            })
        {
            return Err(value_error("GUARD_OBSERVED_SOURCES"));
        }
        if let Some(q) = &self.program.refinement {
            let Some(admissions) = self.admissions.as_ref().filter(|a| {
                a.route == self.route
                    && a.session_id == self.session_id
                    && a.role == self.role
                    && values_eq(&a.environment, &self.environment)
            }) else {
                return Err(value_error("GUARD_OBSERVED_SOURCE_VECTOR"));
            };
            let columns = source_read_columns(&q.output).map_err(results_raised)?;
            admissions.verify(None, &q.sources, &columns)?;
        }
        Ok(())
    }
}

/// py: `_project/project_guard_context.py:260`
/// Closed consumer of explicit test observations, with no native submit API.
pub struct ObservedGuardOwner {
    pub request: Arc<ObservedGuardRequest>,
    pub transaction: Arc<crate::py::Object>,
    closed: AtomicBool,
    _cancel: AtomicBool,
    _guard_bytes: AtomicI64,
    /// None: a deadline past `Instant`'s range (the run's limit check refuses it first).
    pub deadline: Option<Instant>,
    pub context: Arc<ObservedGuardContext>,
    guards: OnceLock<GuardRun>,
}
impl PartialEq for ObservedGuardOwner {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ObservedGuardOwner {}
impl std::hash::Hash for ObservedGuardOwner {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ObservedGuardOwner {
    /// py: line 263
    ///
    /// # Errors
    /// `GuardRun`'s request, context and lifetime refusals.
    pub fn new(
        request: Arc<ObservedGuardRequest>,
        route: &str,
        session_id: i64,
        role: &str,
        environment: Vec<PyValue>,
        sources: Vec<(Arc<BoundSource>, Vec<PyValue>)>,
        admissions: Option<Arc<SourceAdmissions>>,
    ) -> Result<Self, Raised> {
        let transaction = Arc::new(crate::py::Object);
        let deadline = Duration::try_from_secs_f64(request.limits.seconds)
            .ok()
            .and_then(|seconds| Instant::now().checked_add(seconds));
        let context = Arc::new(ObservedGuardContext {
            program: request.program.clone(),
            route: route.to_owned(),
            session_id,
            role: role.to_owned(),
            environment,
            sources,
            admissions,
            transaction: transaction.clone(),
        });
        let owner = Self {
            request: request.clone(),
            transaction,
            closed: AtomicBool::new(false),
            _cancel: AtomicBool::new(false),
            _guard_bytes: AtomicI64::new(0),
            deadline,
            context: context.clone(),
            guards: OnceLock::new(),
        };
        let run = GuardRun::new(GuardRequest::Observed(request), context, &owner)?;
        let _ = owner.guards.set(run);
        Ok(owner)
    }
    /// `owner.guards`.
    pub fn guards(&self) -> &GuardRun {
        self.guards.get().expect("set by new")
    }
    /// `owner._cancel.set()`.
    pub fn cancel(&self) {
        self._cancel.store(true, Ordering::SeqCst);
    }
    /// `owner.closed`.
    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }
    /// py: line 321
    pub fn close(&self) {
        self.guards().close();
        self.closed.store(true, Ordering::SeqCst);
    }
}
impl GuardOwner for ObservedGuardOwner {
    /// py: line 301
    fn _remaining(&self) -> Result<f64, Raised> {
        if self.closed() {
            return Err(value_error("GUARD_OBSERVED_LIFETIME"));
        }
        let remaining = self.deadline.map_or(f64::INFINITY, |deadline| {
            deadline
                .checked_duration_since(Instant::now())
                .map_or(0.0, |left| left.as_secs_f64())
        });
        if remaining <= 0.0 {
            return Err(Raised::new("TimeoutError", "EXECUTION_DEADLINE"));
        }
        Ok(remaining)
    }
    fn cancelled(&self) -> bool {
        self._cancel.load(Ordering::SeqCst)
    }
    fn max_bytes(&self) -> i64 {
        self.request.limits.max_bytes
    }
    fn guard_bytes(&self) -> &AtomicI64 {
        &self._guard_bytes
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// py: `_project/project_guard_context.py:326`
/// Check each original read through the existing native field checker. `collations` are the
/// catalog's `(attname, collname)` rows.
///
/// # Errors
/// `GUARD_SOURCE_*` ValueErrors, or `check_native_column`'s ResultError.
pub fn verify_guard_source_columns(
    source: &BoundSource,
    names: &[String],
    metadata: &[NativeMeta],
    collations: &[(String, String)],
    route: &str,
) -> Result<(), Raised> {
    if names.len() != metadata.len() {
        return Err(value_error("GUARD_SOURCE_METADATA"));
    }
    for (i, (name, meta)) in names.iter().zip(metadata).enumerate() {
        let fields: Vec<_> = (source.fields.iter())
            .filter(|f| &f.column == name)
            .collect();
        if fields.is_empty() {
            return Err(value_error("GUARD_SOURCE_FIELD"));
        }
        for source_field in fields {
            let Some(real) = field_realization(source_field) else {
                return Err(value_error("GUARD_SOURCE_REALIZATION"));
            };
            check_native_column(
                &real,
                route,
                meta,
                &format!("__pietto_source_{i}"),
                i as i64,
                Some(source_field),
                None,
            )
            .map_err(results_raised)?;
            if real.tag == "Text" && route != "mysql_rows" {
                let Some(collation) = real.domain.get("collation") else {
                    return Err(Raised::new("KeyError", "'collation'"));
                };
                let found: Vec<_> = collations.iter().filter(|c| &c.0 == name).collect();
                let same = match (&found[..], collation) {
                    ([(_, found)], pyvalue::json::Value::Str(collation)) => {
                        collation.as_str() == Some(found.as_str())
                    }
                    _ => false,
                };
                if !same {
                    return Err(value_error("GUARD_SOURCE_COLLATION"));
                }
            }
        }
    }
    Ok(())
}

/// py: `_project/project_guard_context.py:358`
/// The zero-row probe of a source's read columns, or None when it reads none.
///
/// # Errors
/// `identifier`'s refusal, raised in Python's order (the read names first).
pub fn guard_source_schema_sql(
    source: &pietto_emit::_project::project_sql_emission_contract::BoundSource,
    names: &[String],
    family: &str,
) -> Result<Option<String>, crate::_project::project_execution_source::SourceAdmissionError> {
    use crate::_project::project_execution_source::identifier;
    let selected = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            Ok(identifier(name, family)?
                + " AS "
                + &identifier(&format!("__pietto_source_{i}"), family)?)
        })
        .collect::<Result<Vec<_>, _>>()?
        .join(",");
    if selected.is_empty() {
        return Ok(None);
    }
    Ok(Some(
        "SELECT ".to_owned()
            + &selected
            + " FROM "
            + &identifier(&source.namespace, family)?
            + "."
            + &identifier(&source.name, family)?
            + " LIMIT 0",
    ))
}

/// py: `_project/project_guard_context.py:380`
/// Fresh server context and transaction identity, not an equal snapshot label.
///
/// # Errors
/// `EXECUTION_CANCELED` (a ValueError), the owner's `_remaining`, `charge_guard`'s,
/// `GUARD_LIVE_CONTEXT`, the driver's.
pub fn _postgres_context(owner: &mut PostgresExecution) -> Result<Vec<Native>, OwnerError> {
    checkpoint(owner)?;
    let session = owner.session_id.unwrap_or_default();
    owner
        .guard_events
        .push(("live_context_open", Fact::Int(session)));
    let read = (|| {
        let sql = "SELECT current_user,pg_catalog.pg_backend_pid(),pg_catalog.pg_current_xact_id()::text,current_setting('transaction_isolation'),current_setting('transaction_read_only'),current_setting('client_encoding'),current_setting('search_path')";
        charge_guard(owner, sql.len() as i64)?;
        let (_, rows) = fetch(owner, sql, None)?;
        if rows.len() != 1 || rows[0].len() != 7 {
            return Err(value_error("GUARD_LIVE_CONTEXT").into());
        }
        let row = rows.into_iter().next().unwrap_or_default();
        charge_guard(owner, row.iter().map(charge_of).sum())?;
        let text = |v: &Native, e: &str| matches!(v, Native::Str(s) if *s == e);
        let isolation = if owner.request.isolation == "stable" {
            "repeatable read"
        } else {
            "serializable"
        };
        let digits = matches!(&row[2], Native::Str(s) if s.as_str().is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())));
        if !text(&row[0], &owner.access().user)
            || !matches!((&row[1], owner.session_id), (Native::Int(n), Some(id)) if crate::_project::project_execution_postgres::int(n) == Some(id))
            || !digits
            || !(row[3..].iter().zip([isolation, "on", "UTF8", "pg_catalog"]))
                .all(|(v, e)| text(v, e))
        {
            return Err(value_error("GUARD_LIVE_CONTEXT").into());
        }
        checkpoint(owner)?;
        Ok::<_, OwnerError>(row)
    })();
    // The control cursor is local and closing it cannot fail: the closing event always follows.
    owner
        .guard_events
        .push(("live_context_closed", Fact::Int(session)));
    read
}

/// py: `_project/project_guard_context.py:436`
///
/// # Errors
/// `GUARD_CONTEXT_OWNER`, `verify_owned`'s, `_postgres_context`'s, `GUARD_TRANSACTION_CHANGED`.
pub fn refresh_postgres_guard_context(owner: &mut PostgresExecution) -> Result<(), OwnerError> {
    let Some(context) = owner._guard_context.clone() else {
        return Err(value_error("GUARD_CONTEXT_OWNER").into());
    };
    context.verify_owned(owner)?;
    let native = _postgres_context(owner)?;
    if native_text(&native[2]) != context.native_transaction {
        return Err(value_error("GUARD_TRANSACTION_CHANGED").into());
    }
    Ok(())
}

/// py: `_project/project_guard_context.py:446`
/// Python's `type(amount) is not int` refusal is the parameter's type here.
///
/// # Errors
/// `GUARD_RESOURCE_ACCOUNTING` for a negative amount, `GUARD_RESOURCE_LIMIT` past the owner's
/// `max_bytes` (nothing charged).
pub fn charge_guard(owner: &dyn GuardOwner, amount: i64) -> Result<(), Raised> {
    if amount < 0 {
        return Err(value_error("GUARD_RESOURCE_ACCOUNTING"));
    }
    let charged = owner.guard_bytes().load(Ordering::SeqCst) + amount;
    if charged > owner.max_bytes() {
        return Err(value_error("GUARD_RESOURCE_LIMIT"));
    }
    owner.guard_bytes().store(charged, Ordering::SeqCst);
    Ok(())
}

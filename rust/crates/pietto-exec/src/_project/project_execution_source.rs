//! Mirror of `pietto._project.project_execution_source` (`src/pietto/_project/project_execution_source.py`, 561 lines; Pietto 191f0eed).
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

use std::sync::Arc;

use pietto_drivers::Value as Native;
use pietto_drivers::postgres::adapt::Param;
use pietto_drivers::postgres::conn::{Connection, Cursor};
use pietto_drivers::postgres::errors::PgError;
use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_emit::_project::project_sql_emission_rows::field_realization;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;
use pyvalue::PyStr;

use crate::_project::project_execution_reader::{NativeMeta, PgColumnMeta};

/// py: `_project/project_execution_source.py:13` (a `ValueError` subclass: the category)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceAdmissionError(pub String);
impl SourceAdmissionError {
    pub fn new(code: &str) -> Self {
        Self(code.to_owned())
    }
}
impl From<SourceAdmissionError> for crate::py::ValueError {
    fn from(error: SourceAdmissionError) -> Self {
        Self(error.0)
    }
}

/// py: `_project/project_execution_source.py:17`
/// Whether this source has a Q3 physical type that cursor metadata cannot prove.
pub fn requires_temporal_uuid_catalog(source: &BoundSource) -> bool {
    source
        .fields
        .iter()
        .any(|f| field_realization(f).is_some_and(|r| r.tag == "Timestamp" || r.tag == "UUID"))
}

/// `observed == expected` for a catalog row's tail (Python `==`: `True == 1`).
fn same_catalog(observed: &[PyValue], expected: &[PyValue]) -> bool {
    let int = |v: &PyValue| match v {
        PyValue::Int(i) => i.decimal_unlimited().parse::<i128>().ok(),
        PyValue::Bool(b) => Some(i128::from(*b)),
        _ => None,
    };
    observed.len() == expected.len()
        && observed.iter().zip(expected).all(|(o, e)| match (o, e) {
            (PyValue::Str(a), PyValue::Str(b)) => a == b,
            _ => int(e).is_some() && int(o) == int(e),
        })
}

/// The catalog type a Timestamp (else UUID) column must have: PostgreSQL's `(type oid, type
/// modifier)` and MySQL's `COLUMN_TYPE` (`pietto contract`'s type table is tested against it).
#[must_use]
pub const fn temporal_uuid_catalog(timestamp: bool) -> ((i64, i64), &'static str) {
    if timestamp {
        ((1114, 6), "datetime(6)")
    } else {
        ((2950, -1), "binary(16)")
    }
}

/// py: `_project/project_execution_source.py:28`
/// Require actual catalog types for every Timestamp/UUID source occurrence: each row is
/// `(column, type oid, type modifier)` on PostgreSQL and `(column, COLUMN_TYPE)` on MySQL.
pub fn verify_temporal_uuid_catalog(
    source: &BoundSource,
    rows: &[Vec<PyValue>],
    family: &str,
) -> Result<(), SourceAdmissionError> {
    let refuse = || SourceAdmissionError::new("SOURCE_TEMPORAL_UUID_CATALOG");
    if family != "postgres" && family != "mysql" {
        return Err(refuse());
    }
    let mut catalog: indexmap::IndexMap<&PyStr, &[PyValue]> = indexmap::IndexMap::new();
    for row in rows {
        let width = if family == "postgres" { 3 } else { 2 };
        match row.first() {
            Some(PyValue::Str(column)) if row.len() == width && !catalog.contains_key(column) => {
                catalog.insert(column, &row[1..]);
            }
            _ => return Err(refuse()),
        }
    }
    for source_field in &source.fields {
        let Some(realization) = field_realization(source_field) else {
            continue;
        };
        let timestamp = realization.tag == "Timestamp";
        if !timestamp && realization.tag != "UUID" {
            continue;
        }
        let ((oid, typmod), column_type) = temporal_uuid_catalog(timestamp);
        let expected = if family == "postgres" {
            vec![PyValue::Int(oid.into()), PyValue::Int(typmod.into())]
        } else {
            vec![PyValue::Str(PyStr::from(column_type))]
        };
        let column = PyStr::from(source_field.column.as_str());
        if !catalog
            .get(&column)
            .is_some_and(|o| same_catalog(o, &expected))
        {
            return Err(refuse());
        }
    }
    Ok(())
}

/// py: `_project/project_execution_source.py:66`
#[derive(Debug)]
pub struct RetainedSourceRequirement {
    pub source: Arc<BoundSource>,
    pub provider: String,
    pub version: String,
    pub revision: String,
    pub registry_namespace: String,
    pub registry_name: String,
    pub definition: String,
    pub token_columns: Vec<String>,
    pub role: String,
    pub provider_guarantee: String,
}
impl PartialEq for RetainedSourceRequirement {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RetainedSourceRequirement {}
impl std::hash::Hash for RetainedSourceRequirement {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_execution_source.py:79`
pub fn identifier(value: &str, family: &str) -> Result<String, SourceAdmissionError> {
    if (family != "postgres" && family != "mysql")
        || value.is_empty()
        || value.contains('\0')
        || value.len() > if family == "postgres" { 63 } else { 64 }
    {
        return Err(SourceAdmissionError::new("SOURCE_IDENTIFIER"));
    }
    let quote = if family == "postgres" { "\"" } else { "`" };
    Ok(format!(
        "{quote}{}{quote}",
        value.replace(quote, &quote.repeat(2))
    ))
}

/// The snapshot `requirement_state` takes: the requirement and every field, in order.
pub type RequirementState = (
    Arc<RetainedSourceRequirement>,
    Arc<BoundSource>,
    [String; 6],
    Vec<String>,
    [String; 2],
);

/// py: `_project/project_execution_source.py:92`
pub fn requirement_state(
    value: Option<&Arc<RetainedSourceRequirement>>,
) -> Option<RequirementState> {
    let v = value?;
    Some((
        v.clone(),
        v.source.clone(),
        [
            v.provider.clone(),
            v.version.clone(),
            v.revision.clone(),
            v.registry_namespace.clone(),
            v.registry_name.clone(),
            v.definition.clone(),
        ],
        v.token_columns.clone(),
        [v.role.clone(), v.provider_guarantee.clone()],
    ))
}

/// py: `_project/project_execution_source.py:111`
pub fn verify_requirement(
    value: Option<&Arc<RetainedSourceRequirement>>,
    sources: &[Arc<BoundSource>],
    family: &str,
) -> Result<(), SourceAdmissionError> {
    let Some(value) = value else {
        return Ok(());
    };
    if !sources.iter().any(|s| Arc::ptr_eq(&value.source, s)) {
        return Err(SourceAdmissionError::new("SOURCE_ROOT"));
    }
    let tokens = &value.token_columns;
    let distinct: std::collections::BTreeSet<&String> = tokens.iter().collect();
    if tokens.is_empty() || tokens.len() > 16 || distinct.len() != tokens.len() {
        return Err(SourceAdmissionError::new("SOURCE_TOKENS"));
    }
    for name in tokens.iter().chain([
        &value.registry_namespace,
        &value.registry_name,
        &value.source.namespace,
        &value.source.name,
    ]) {
        identifier(name, family)?;
    }
    if [
        &value.provider,
        &value.version,
        &value.revision,
        &value.definition,
        &value.role,
        &value.provider_guarantee,
    ]
    .iter()
    .any(|item| item.is_empty() || item.contains('\0'))
    {
        return Err(SourceAdmissionError::new("SOURCE_DECLARATION"));
    }
    Ok(())
}

/// A connection's Python identity (`is`): a PostgreSQL connection's own cancel handle, which no
/// other connection shares and which lives as long as anything holds it, or the token another
/// route's owner mints for its connection (`ConnectionIdentity::fresh`).
#[derive(Debug, Clone)]
pub struct ConnectionIdentity(Arc<dyn std::any::Any + Send + Sync>);
impl ConnectionIdentity {
    pub fn of(connection: &Connection) -> Self {
        Self(connection.cancel_handle())
    }

    /// A new identity no other connection shares (a MySQL connection's).
    #[must_use]
    pub fn fresh() -> Self {
        Self(Arc::new(()))
    }

    /// `self is connection`.
    pub fn is(&self, connection: &Connection) -> bool {
        std::ptr::addr_eq(
            Arc::as_ptr(&self.0),
            Arc::as_ptr(&connection.cancel_handle()),
        )
    }

    /// `a is b` of two recorded identities.
    pub fn same(&self, other: &ConnectionIdentity) -> bool {
        std::ptr::addr_eq(Arc::as_ptr(&self.0), Arc::as_ptr(&other.0))
    }
}

/// The connection an admission vector is verified against (Python passes the connection object;
/// a MySQL admission also reads its owner).
#[derive(Clone, Copy)]
pub enum LiveConnection<'a> {
    Postgres(&'a Connection),
    Owner(&'a dyn AdmissionOwner),
}
impl<'a> From<&'a Connection> for LiveConnection<'a> {
    fn from(connection: &'a Connection) -> Self {
        Self::Postgres(connection)
    }
}
impl LiveConnection<'_> {
    fn is(&self, identity: &ConnectionIdentity) -> bool {
        match self {
            Self::Postgres(connection) => identity.is(connection),
            Self::Owner(owner) => owner
                .connection_identity()
                .is_some_and(|i| i.same(identity)),
        }
    }
}

/// A route owner whose own admission type verifies against the owner (`MySQLSourceAdmission`).
pub trait AdmissionOwner {
    /// The owner's connection (Python's `connection` argument).
    fn connection_identity(&self) -> Option<ConnectionIdentity>;
    /// `admission.verify(connection, requirement)` of one of the owner's own admissions.
    ///
    /// # Errors
    /// The admission's refusal.
    fn verify_admission(
        &self,
        admission: &(dyn std::any::Any + Send + Sync),
        requirement: &Arc<RetainedSourceRequirement>,
    ) -> Result<(), Raised>;
}

/// One element of `SourceAdmissions._admissions`: a postgres_rows `SourceAdmission`, or another
/// route's own admission (its route, session id and the value its owner verifies).
#[derive(Debug, Clone)]
pub enum Admission {
    Postgres(Arc<SourceAdmission>),
    Route {
        route: &'static str,
        session_id: i64,
        admission: Arc<dyn std::any::Any + Send + Sync>,
    },
}

/// What an admission over a live connection raises: Pietto's own exception, or the driver's
/// unchanged (the owner's `failure(error, "admission")` keeps its class and SQLSTATE).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmissionRaise {
    Raised(Raised),
    Driver(PgError),
}
impl From<Raised> for AdmissionRaise {
    fn from(raised: Raised) -> Self {
        Self::Raised(raised)
    }
}
impl From<PgError> for AdmissionRaise {
    fn from(error: PgError) -> Self {
        Self::Driver(error)
    }
}
impl From<SourceAdmissionError> for AdmissionRaise {
    fn from(error: SourceAdmissionError) -> Self {
        Self::Raised(Raised::new("SourceAdmissionError", &error.0))
    }
}

/// py: `_project/project_execution_source.py:146`
#[derive(Debug)]
pub struct SourceAdmission {
    pub requirement: Arc<RetainedSourceRequirement>,
    pub source: Arc<BoundSource>,
    pub session_id: i64,
    pub definition: String,
    pub token_type_oids: Vec<i64>,
    pub _connection: ConnectionIdentity,
    pub _state: RequirementState,
    pub registry: Vec<Vec<PyValue>>,
}
impl PartialEq for SourceAdmission {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SourceAdmission {}
impl std::hash::Hash for SourceAdmission {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl SourceAdmission {
    /// py: line 156
    ///
    /// # Errors
    /// `SourceAdmissionError` SOURCE_ADMISSION_IDENTITY.
    pub fn verify(
        &self,
        connection: &Connection,
        requirement: &Arc<RetainedSourceRequirement>,
    ) -> Result<(), Raised> {
        if !self._connection.is(connection)
            || !Arc::ptr_eq(&self.requirement, requirement)
            || !Arc::ptr_eq(&self.source, &requirement.source)
            || requirement_state(Some(requirement)).as_ref() != Some(&self._state)
        {
            return refused("SOURCE_ADMISSION_IDENTITY");
        }
        Ok(())
    }
}

/// A psycopg row value that is exactly the `str` `expected`.
fn native_text(value: &Native, expected: &str) -> bool {
    matches!(value, Native::Str(s) if *s == expected)
}

/// A `str` cell of a catalog row (the server's text is UTF-8).
fn native_string(value: &Native) -> Result<String, Raised> {
    match value {
        Native::Str(s) => (s.as_str().map(str::to_owned))
            .ok_or_else(|| Raised::new("UnicodeEncodeError", "surrogates not allowed")),
        _ => Err(Raised::new("TypeError", "not a str")),
    }
}

/// `identifier(namespace) + "." + identifier(name)`.
fn relation_name(namespace: &str, name: &str) -> Result<String, SourceAdmissionError> {
    Ok(identifier(namespace, "postgres")? + "." + &identifier(name, "postgres")?)
}

/// py: `_project/project_execution_source.py:166`
/// Check actual full-domain key/metadata evidence in the owned read-only view, in the explicit
/// pg_catalog deparse context the owner's connection sets.
///
/// # Errors
/// `SourceAdmissionError` SOURCE_* (`verify_requirement`'s, ROLE, VERSION_OR_RETENTION, DOMAIN,
/// TOKEN_PROFILE_NOT_DELIVERED, TOKEN_NOT_INJECTIVE), or the driver's exception unchanged.
pub fn admit_postgres_source(
    connection: &mut Connection,
    requirement: &Arc<RetainedSourceRequirement>,
    role: &str,
    session_id: i64,
) -> Result<Arc<SourceAdmission>, AdmissionRaise> {
    let source = &requirement.source;
    verify_requirement(Some(requirement), std::slice::from_ref(source), "postgres")?;
    if role != requirement.role {
        return Err(SourceAdmissionError::new("SOURCE_ROLE").into());
    }
    let relation = relation_name(&source.namespace, &source.name)?;
    let registry = relation_name(&requirement.registry_namespace, &requirement.registry_name)?;
    let mut cursor = Cursor::new();
    cursor.execute(
        connection,
        &format!("SELECT provider,version_tag,active,revision FROM {registry} LIMIT 2"),
        None,
        None,
    )?;
    let rows = cursor.fetchall()?;
    // `rows == [(provider, version, 1, revision)]` with the types (str, str, int, str).
    let registered = matches!(rows.as_slice(), [row] if matches!(row.as_slice(),
        [provider, version, Native::Int(active), revision]
            if native_text(provider, &requirement.provider)
                && native_text(version, &requirement.version)
                && active.decimal_unlimited() == "1"
                && native_text(revision, &requirement.revision)));
    if !registered {
        return Err(SourceAdmissionError::new("SOURCE_VERSION_OR_RETENTION").into());
    }
    cursor.execute(
        connection,
        "SELECT pg_catalog.pg_get_viewdef($1::regclass,true)",
        Some(&[Param::Str(PyStr::from(relation.as_str()))]),
        None,
    )?;
    let actual = cursor.fetchone()?;
    if !matches!(actual.as_deref(), Some([d]) if native_text(d, &requirement.definition)) {
        return Err(SourceAdmissionError::new("SOURCE_DOMAIN").into());
    }
    let tokens = (requirement.token_columns.iter())
        .map(|n| identifier(n, "postgres"))
        .collect::<Result<Vec<_>, _>>()?;
    let columns = tokens.join(",");
    cursor.execute(
        connection,
        &format!("SELECT {columns} FROM {relation} LIMIT 0"),
        None,
        None,
    )?;
    let oids: Vec<i64> = (cursor.description().unwrap_or_default().iter())
        .map(|c| i64::from(c.type_code))
        .collect();
    // S03's qualified provider profile is a composite native signed integer key. This is one
    // admission method, not a universal R2 token restriction.
    if oids.iter().any(|oid| ![20, 21, 23].contains(oid)) {
        return Err(SourceAdmissionError::new("SOURCE_TOKEN_PROFILE_NOT_DELIVERED").into());
    }
    let nulls = (tokens.iter().map(|n| n.clone() + " IS NULL")).collect::<Vec<_>>();
    cursor.execute(
        connection,
        &format!(
            "SELECT {columns} FROM {relation} GROUP BY {columns} HAVING {} OR COUNT(*)<>1 LIMIT 1",
            nulls.join(" OR ")
        ),
        None,
        None,
    )?;
    if cursor.fetchone()?.is_some() {
        return Err(SourceAdmissionError::new("SOURCE_TOKEN_NOT_INJECTIVE").into());
    }
    let Some(state) = requirement_state(Some(requirement)) else {
        unreachable!("a requirement has a state")
    };
    let row = [&requirement.provider, &requirement.version]
        .map(|t| PyValue::Str(PyStr::from(t.as_str())));
    Ok(Arc::new(SourceAdmission {
        requirement: requirement.clone(),
        source: source.clone(),
        session_id,
        definition: requirement.definition.clone(),
        token_type_oids: oids,
        _connection: ConnectionIdentity::of(connection),
        _state: state,
        // The registry row just compared equal to these values.
        registry: vec![
            row.into_iter()
                .chain([
                    PyValue::Int(pyvalue::PyInt::from(1)),
                    PyValue::Str(PyStr::from(requirement.revision.as_str())),
                ])
                .collect(),
        ],
    }))
}

/// One token column's native type as each route's observer reports it: psycopg's `type_code`
/// (an OID), the ADBC schema's `type`, or MySQL's `(type_code, flags)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenType {
    Postgres(i64),
    Adbc(String),
    MySQL(i64, i64),
}

/// py: `_project/project_execution_source.py:242`
/// Data supplied by an explicitly owned native observer, not authentication. `schema` holds each
/// read column's native description (the PostgreSQL route's 7-tuple as its `PgColumnMeta`).
#[derive(Debug)]
pub struct ObservedSource {
    pub requirement: Arc<RetainedSourceRequirement>,
    pub route: String,
    pub session_id: i64,
    pub role: String,
    pub registry: Vec<Vec<PyValue>>,
    pub definition: String,
    pub token_types: Vec<TokenType>,
    pub collision_rows: Vec<Vec<PyValue>>,
    pub schema: Vec<NativeMeta>,
    pub collations: Vec<(String, String)>,
    pub terminals: Vec<String>,
}
impl PartialEq for ObservedSource {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ObservedSource {}
impl std::hash::Hash for ObservedSource {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_execution_source.py:258`
/// The observation's snapshot: the requirement's identity and every field's exact text (Python
/// JSON-dumps the schema, whose ADBC dicts are mutable; Rust's owned fields are not).
pub fn _observation_state(observation: &ObservedSource) -> String {
    let o = observation;
    format!(
        "{:p}{:?}",
        Arc::as_ptr(&o.requirement),
        (
            &o.route,
            o.session_id,
            &o.role,
            &o.registry,
            &o.definition,
            &o.token_types,
            &o.collision_rows,
            &o.schema,
            &o.collations,
            &o.terminals,
        )
    )
}

/// `SourceAdmissionError(code)` as the raised exception.
fn refused<T>(code: &str) -> Result<T, Raised> {
    Err(Raised::new("SourceAdmissionError", code))
}

/// py: `_project/project_execution_source.py:276`
/// Complete per-source checks; declarations and native observations stay separate.
///
/// # Errors
/// `SourceAdmissionError` SOURCE_*, or `check_native_column`'s refusal unchanged.
pub fn verify_source_observations(
    requirements: &[Arc<RetainedSourceRequirement>],
    read_columns: &[Vec<String>],
    observations: &[Arc<ObservedSource>],
    route: &str,
    session_id: i64,
    role: &str,
) -> Result<(), Raised> {
    use crate::_project::project_execution::results_raised;
    use crate::_project::project_execution_reader::check_native_column;

    if !["postgres_rows", "postgres_adbc", "mysql_rows"].contains(&route) || session_id <= 0 {
        return refused("SOURCE_CONTEXT");
    }
    if requirements.len() != observations.len() || read_columns.len() != requirements.len() {
        return refused("SOURCE_VECTOR");
    }
    for ((req, names), observed) in requirements.iter().zip(read_columns).zip(observations) {
        if !Arc::ptr_eq(&observed.requirement, req)
            || observed.route != route
            || observed.session_id != session_id
            || observed.role != role
            || req.role != role
        {
            return refused("SOURCE_OBSERVATION_IDENTITY");
        }
        let text =
            |value: &PyValue, expected: &str| matches!(value, PyValue::Str(s) if *s == expected);
        let registered = match observed.registry.as_slice() {
            [row] => match row.as_slice() {
                [provider, version, PyValue::Int(active), revision] => {
                    text(provider, &req.provider)
                        && text(version, &req.version)
                        && active.decimal_unlimited() == "1"
                        && text(revision, &req.revision)
                }
                _ => false,
            },
            _ => false,
        };
        if !registered {
            return refused("SOURCE_VERSION_OR_RETENTION");
        }
        if observed.definition != req.definition || !observed.collision_rows.is_empty() {
            return refused("SOURCE_DOMAIN_OR_TOKEN");
        }
        if observed.token_types.len() != req.token_columns.len() {
            return refused("SOURCE_TOKEN_TYPES");
        }
        for native in &observed.token_types {
            let valid = match (route, native) {
                ("postgres_rows", TokenType::Postgres(oid)) => [20, 21, 23].contains(oid),
                ("postgres_adbc", TokenType::Adbc(name)) => {
                    ["int16", "int32", "int64"].contains(&name.as_str())
                }
                ("mysql_rows", TokenType::MySQL(code, flags)) => {
                    [2, 3, 8].contains(code) && flags & 32 == 0
                }
                _ => false,
            };
            if !valid {
                return refused("SOURCE_TOKEN_PROFILE_NOT_DELIVERED");
            }
        }
        let read = if names.is_empty() {
            "NOT_REQUIRED"
        } else {
            "NORMAL"
        };
        let expected = ["NORMAL", "NORMAL", "NORMAL", "NORMAL", read, "NORMAL"];
        if observed.schema.len() != names.len() || observed.terminals != expected {
            return refused("SOURCE_OBSERVATION_TERMINAL");
        }
        for (i, (name, meta)) in names.iter().zip(&observed.schema).enumerate() {
            let matches: Vec<_> = (req.source.fields.iter())
                .filter(|f| f.column == *name)
                .collect();
            if matches.is_empty() {
                return refused("SOURCE_SCHEMA_FIELD");
            }
            // Python requires the PostgreSQL route's 7-tuple; another route's description is not.
            if route == "postgres_rows" && !matches!(meta, NativeMeta::Postgres(_)) {
                return refused("SOURCE_SCHEMA");
            }
            for source_field in matches {
                let Some(real) = field_realization(source_field) else {
                    return refused("SOURCE_SCHEMA");
                };
                let label = format!("__pietto_source_{i}");
                check_native_column(
                    &real,
                    route,
                    meta,
                    &label,
                    i as i64,
                    Some(source_field),
                    None,
                )
                .map_err(results_raised)?;
                if real.tag == "Text" && route != "mysql_rows" {
                    let collation = match real.domain.get("collation") {
                        Some(pyvalue::json::Value::Str(c)) => c.as_str().map(str::to_owned),
                        Some(_) => None,
                        None => return Err(Raised::new("KeyError", "collation")),
                    };
                    let selected: Vec<_> = (observed.collations.iter())
                        .filter(|c| c.0 == *name)
                        .collect();
                    if !matches!(selected.as_slice(), [(n, c)] if n == name && Some(c) == collation.as_ref())
                    {
                        return refused("SOURCE_COLLATION");
                    }
                }
            }
        }
        if route == "mysql_rows" && !observed.collations.is_empty() {
            return refused("SOURCE_COLLATION_OBSERVATION");
        }
    }
    Ok(())
}

/// py: `_project/project_execution_source.py:381`
/// `environment` is the route's tuple of session facts (version, isolation, read-only, encoding,
/// ...). `_connection` and `_admissions` are the postgres_rows route's (MySQL's and ADBC's admission
/// types join with their owners).
#[derive(Debug)]
pub struct SourceAdmissions {
    pub requirements: Vec<Arc<RetainedSourceRequirement>>,
    pub read_columns: Vec<Vec<String>>,
    pub observations: Vec<Arc<ObservedSource>>,
    pub route: String,
    pub session_id: i64,
    pub role: String,
    pub environment: Vec<PyValue>,
    pub _connection: Option<ConnectionIdentity>,
    pub _admissions: Vec<Admission>,
    pub _states: (Vec<Option<RequirementState>>, Vec<PyValue>),
    pub _observed_states: Vec<String>,
}
impl PartialEq for SourceAdmissions {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SourceAdmissions {}
impl std::hash::Hash for SourceAdmissions {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl SourceAdmissions {
    /// py: line 394
    ///
    /// # Errors
    /// `SourceAdmissionError` SOURCE_VECTOR_*/SOURCE_OBSERVATION_CHANGED, or
    /// `verify_source_observations`' refusal.
    pub fn verify(
        &self,
        connection: Option<&Connection>,
        requirements: &[Arc<RetainedSourceRequirement>],
        read_columns: &[Vec<String>],
    ) -> Result<(), Raised> {
        self.verify_live(connection.map(Into::into), requirements, read_columns)
    }

    /// `verify` against any route's live connection.
    ///
    /// # Errors
    /// As `verify`.
    pub fn verify_live(
        &self,
        connection: Option<LiveConnection<'_>>,
        requirements: &[Arc<RetainedSourceRequirement>],
        read_columns: &[Vec<String>],
    ) -> Result<(), Raised> {
        // shortcut: Python requires the very tuple it admitted; Rust compares its requirements
        // by identity, element by element (every caller passes the refinement's own vector).
        let same = self.requirements.len() == requirements.len()
            && (self.requirements.iter().zip(requirements)).all(|(a, b)| Arc::ptr_eq(a, b));
        let states: Vec<_> = requirements
            .iter()
            .map(|r| requirement_state(Some(r)))
            .collect();
        let connected = match (&self._connection, connection) {
            (None, None) => true,
            (Some(identity), Some(connection)) => connection.is(identity),
            _ => false,
        };
        if !connected
            || !same
            || self.read_columns != read_columns
            || self._states.0 != states
            || !crate::_project::project_execution_binding_verification::atoms_eq(
                &self._states.1,
                &self.environment,
            )
        {
            return refused("SOURCE_VECTOR_IDENTITY");
        }
        let observed: Vec<_> = (self.observations.iter())
            .map(|o| _observation_state(o))
            .collect();
        if self._observed_states != observed {
            return refused("SOURCE_OBSERVATION_CHANGED");
        }
        if let Some(connection) = connection {
            // A MySQL connection has no `closed` attribute.
            if matches!(connection, LiveConnection::Postgres(c) if c.closed()) {
                return refused("SOURCE_VECTOR_CLOSED");
            }
            if !["postgres_rows", "mysql_rows", "postgres_adbc"].contains(&self.route.as_str())
                || self._admissions.len() != requirements.len()
            {
                return refused("SOURCE_VECTOR_CONNECTION");
            }
            for (admission, requirement) in self._admissions.iter().zip(requirements) {
                // Each route admits through its own admission type.
                let (route, session_id) = match admission {
                    Admission::Postgres(a) => ("postgres_rows", a.session_id),
                    Admission::Route {
                        route, session_id, ..
                    } => (*route, *session_id),
                };
                if route != self.route || session_id != self.session_id {
                    return refused("SOURCE_VECTOR_CONNECTION");
                }
                match (admission, connection) {
                    (Admission::Postgres(a), LiveConnection::Postgres(c)) => {
                        a.verify(c, requirement)?;
                    }
                    (Admission::Route { admission, .. }, LiveConnection::Owner(owner)) => {
                        owner.verify_admission(&**admission, requirement)?;
                    }
                    _ => return refused("SOURCE_VECTOR_CONNECTION"),
                }
            }
        } else if !self._admissions.is_empty() {
            return refused("SOURCE_VECTOR_CONNECTION");
        }
        verify_source_observations(
            requirements,
            read_columns,
            &self.observations,
            &self.route,
            self.session_id,
            &self.role,
        )
    }
}

/// py: `_project/project_execution_source.py:450`
/// Explicit test-transport observations; not a MySQL/ADBC product executor.
///
/// # Errors
/// `verify_source_observations`' refusal.
pub fn admit_observed_sources(
    requirements: &[Arc<RetainedSourceRequirement>],
    read_columns: &[Vec<String>],
    observations: &[Arc<ObservedSource>],
    route: &str,
    session_id: i64,
    role: &str,
    environment: Vec<PyValue>,
) -> Result<Arc<SourceAdmissions>, Raised> {
    verify_source_observations(
        requirements,
        read_columns,
        observations,
        route,
        session_id,
        role,
    )?;
    Ok(Arc::new(SourceAdmissions {
        requirements: requirements.to_vec(),
        read_columns: read_columns.to_vec(),
        observations: observations.to_vec(),
        route: route.to_owned(),
        session_id,
        role: role.to_owned(),
        environment: environment.clone(),
        _connection: None,
        _admissions: Vec::new(),
        _states: (
            requirements
                .iter()
                .map(|r| requirement_state(Some(r)))
                .collect(),
            environment,
        ),
        _observed_states: observations.iter().map(|o| _observation_state(o)).collect(),
    }))
}

/// py: `_project/project_execution_source.py:477`
/// One exact source vector in the same owned stable read-only transaction.
///
/// # Errors
/// `admit_postgres_source`'s, SOURCE_SCHEMA_ROWS, `verify_source_observations`' refusal, the strict
/// `zip`'s `ValueError` (after the common prefix was admitted), or the driver's exception.
pub fn admit_postgres_sources(
    connection: &mut Connection,
    requirements: &[Arc<RetainedSourceRequirement>],
    read_columns: &[Vec<String>],
    role: &str,
    session_id: i64,
) -> Result<Arc<SourceAdmissions>, AdmissionRaise> {
    let mut context = Cursor::new();
    context.execute(
        connection,
        "SELECT current_setting('server_version_num'),current_setting('transaction_isolation'),current_setting('transaction_read_only'),current_setting('client_encoding')",
        None,
        None,
    )?;
    let row = context.fetchone()?.unwrap_or_default();
    let [
        Native::Str(version),
        Native::Str(isolation),
        readonly,
        Native::Str(encoding),
    ] = row.as_slice()
    else {
        return Err(Raised::new("TypeError", "cannot unpack the session facts").into());
    };
    let number: i64 = (version.as_str().and_then(|v| v.parse().ok())).ok_or_else(|| {
        Raised::value_error(&format!(
            "invalid literal for int() with base 10: {:?}",
            version.as_str()
        ))
    })?;
    let environment = vec![
        PyValue::Str(PyStr::from(
            format!("{}.{}", number.div_euclid(10000), number.rem_euclid(10000)).as_str(),
        )),
        PyValue::Str(isolation.clone()),
        PyValue::Bool(native_text(readonly, "on")),
        PyValue::Str(encoding.clone()),
    ];
    let (mut admissions, mut observations) = (Vec::new(), Vec::new());
    for (req, names) in requirements.iter().zip(read_columns) {
        let admission = admit_postgres_source(connection, req, role, session_id)?;
        let relation = relation_name(&req.source.namespace, &req.source.name)?;
        let mut cursor = Cursor::new();
        let mut schema = Vec::new();
        if !names.is_empty() {
            let selected = (names.iter().enumerate())
                .map(|(i, n)| {
                    Ok(identifier(n, "postgres")?
                        + " AS "
                        + &identifier(&format!("__pietto_source_{i}"), "postgres")?)
                })
                .collect::<Result<Vec<_>, SourceAdmissionError>>()?;
            cursor.execute(
                connection,
                &format!("SELECT {} FROM {relation} LIMIT 0", selected.join(",")),
                None,
                None,
            )?;
            schema = (cursor.description().unwrap_or_default().into_iter())
                .map(|c| {
                    NativeMeta::Postgres(PgColumnMeta {
                        null_ok: c.null_ok(),
                        name: c.name,
                        type_code: i64::from(c.type_code),
                        precision: c.precision.map(i64::from),
                        scale: c.scale.map(i64::from),
                        display_size: c.display_size.map(i64::from),
                        internal_size: c.internal_size.map(i64::from),
                    })
                })
                .collect();
            if !cursor.fetchall()?.is_empty() {
                return Err(SourceAdmissionError::new("SOURCE_SCHEMA_ROWS").into());
            }
        }
        cursor.execute(
            connection,
            "SELECT a.attname,c.collname FROM pg_catalog.pg_attribute AS a JOIN pg_catalog.pg_collation AS c ON c.oid=a.attcollation WHERE a.attrelid=$1::regclass AND a.attnum>0 AND NOT a.attisdropped ORDER BY a.attnum",
            Some(&[Param::Str(PyStr::from(relation.as_str()))]),
            None,
        )?;
        let collations = (cursor.fetchall()?.iter())
            .map(|row| match row.as_slice() {
                [name, collation] => Ok((native_string(name)?, native_string(collation)?)),
                _ => Err(Raised::new("ValueError", "a collation row")),
            })
            .collect::<Result<Vec<_>, Raised>>()?;
        let read = if names.is_empty() {
            "NOT_REQUIRED"
        } else {
            "NORMAL"
        };
        observations.push(Arc::new(ObservedSource {
            requirement: req.clone(),
            route: "postgres_rows".to_owned(),
            session_id,
            role: role.to_owned(),
            registry: admission.registry.clone(),
            definition: admission.definition.clone(),
            token_types: (admission.token_type_oids.iter())
                .map(|oid| TokenType::Postgres(*oid))
                .collect(),
            collision_rows: Vec::new(),
            schema,
            collations,
            terminals: ["NORMAL", "NORMAL", "NORMAL", "NORMAL", read, "NORMAL"]
                .map(str::to_owned)
                .to_vec(),
        }));
        admissions.push(admission);
    }
    if requirements.len() != read_columns.len() {
        let side = if requirements.len() < read_columns.len() {
            "longer"
        } else {
            "shorter"
        };
        return Err(
            Raised::value_error(&format!("zip() argument 2 is {side} than argument 1")).into(),
        );
    }
    verify_source_observations(
        requirements,
        read_columns,
        &observations,
        "postgres_rows",
        session_id,
        role,
    )?;
    Ok(Arc::new(SourceAdmissions {
        requirements: requirements.to_vec(),
        read_columns: read_columns.to_vec(),
        _observed_states: observations.iter().map(|o| _observation_state(o)).collect(),
        observations,
        route: "postgres_rows".to_owned(),
        session_id,
        role: role.to_owned(),
        environment: environment.clone(),
        _connection: Some(ConnectionIdentity::of(connection)),
        _admissions: admissions.into_iter().map(Admission::Postgres).collect(),
        _states: (
            requirements
                .iter()
                .map(|r| requirement_state(Some(r)))
                .collect(),
            environment,
        ),
    }))
}

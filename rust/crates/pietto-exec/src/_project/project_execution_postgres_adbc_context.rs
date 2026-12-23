//! Mirror of `pietto._project.project_execution_postgres_adbc_context` (`src/pietto/_project/project_execution_postgres_adbc_context.py`, 260 lines; Pietto 191f0eed).
//!
//! Actual ADBC context and retained-source/guard binding after qualification.

use std::sync::Arc;

use pietto_drivers::Value as Native;
use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_results::_project::project_result_output::source_read_columns;
use pyvalue::PyStr;

use crate::_project::project_execution::{ExecutionError, results_raised};
use crate::_project::project_execution_postgres::{OwnerError, int};
use crate::_project::project_execution_postgres_adbc::{PostgresADBCExecution, release};
use crate::_project::project_execution_postgres_adbc_native::{
    CONTEXT_SQL, NativeReply, py_value, read_control,
};
use crate::_project::project_execution_reader::{AdbcColumnMeta, NativeMeta};
use crate::_project::project_execution_source::{
    _observation_state, Admission, ConnectionIdentity, ObservedSource, RequirementState,
    RetainedSourceRequirement, SourceAdmissionError, SourceAdmissions, TokenType, identifier,
    requirement_state, verify_requirement, verify_source_observations,
};
use crate::_project::project_guard_context::{
    GuardContextFace, GuardContextFaceMethods, GuardOwner, guard_source_schema_sql,
    verify_guard_source_columns,
};
use crate::_project::project_guard_program::GuardProgram;
use crate::_project::project_postgres_source_assurance::SourceQualification;
use crate::py::PostgresAccessOrMySQLAccess as Access;

fn exec(code: &str) -> OwnerError {
    ExecutionError::new(code).into()
}

/// `str` cell text (None for any other type).
fn text(value: &Native) -> Option<&str> {
    match value {
        Native::Str(s) => s.as_str(),
        _ => None,
    }
}

/// `type(v) is int` and its value.
fn integer(value: &Native) -> Option<i64> {
    match value {
        Native::Int(n) => int(n),
        _ => None,
    }
}

/// `map(int, release.split("."))` unpacked into two names.
fn release_version(release: &str) -> Result<(i64, i64), OwnerError> {
    let parts: Vec<&str> = release.split('.').collect();
    let number = |p: &str| {
        p.trim().parse::<i64>().map_err(|_| {
            OwnerError::from(Raised::new(
                "ValueError",
                &format!("invalid literal for int() with base 10: '{p}'"),
            ))
        })
    };
    let numbers = parts
        .iter()
        .map(|p| number(p))
        .collect::<Result<Vec<_>, _>>()?;
    match numbers[..] {
        [major, minor] => Ok((major, minor)),
        [_] => Err(Raised::new(
            "ValueError",
            "not enough values to unpack (expected 2, got 1)",
        )
        .into()),
        _ => Err(Raised::new("ValueError", "too many values to unpack (expected 2)").into()),
    }
}

/// py: `_project/project_execution_postgres_adbc_context.py:29`
/// The 19-value context row of the open transaction and its reply.
///
/// # Errors
/// `read_control`'s, `ValueError` for a release that is not `major.minor`,
/// `POSTGRES_ADBC_SERVER_VERSION`, `POSTGRES_ADBC_NATIVE_CONTEXT`.
pub fn native_context(
    owner: &PostgresADBCExecution,
) -> Result<(Vec<Native>, Arc<NativeReply>), OwnerError> {
    let (_, rows, reply) = read_control(owner, CONTEXT_SQL, &[], &[], 1, false)?;
    let Access::PostgresAccess(a) = &owner.request.access else {
        return Err(exec("EXECUTION_TARGET"));
    };
    let isolation = if owner.request.isolation == "stable" {
        "repeatable read"
    } else {
        "serializable"
    };
    let (major, minor) = release_version(&release(&owner.request))?;
    let refused = || exec("POSTGRES_ADBC_NATIVE_CONTEXT");
    let [row] = &rows[..] else {
        return Err(refused());
    };
    if row.len() != 19 {
        return Err(refused());
    }
    match integer(&row[0]) {
        Some(version) if version == major * 10000 + minor => {}
        Some(_) => return Err(exec("POSTGRES_ADBC_SERVER_VERSION")),
        // The driver does not know the server's types under `quote_all_identifiers=on`.
        None => return Err(refused()),
    }
    let expected = [
        isolation,
        "on",
        "UTF8",
        "pg_catalog",
        "UTC",
        "1",
        "ISO, MDY",
        "on",
    ];
    let ok = text(&row[1]) == Some(a.database.as_str())
        && text(&row[2]) == Some(a.user.as_str())
        && text(&row[3]) == Some(a.user.as_str())
        && row[4..7].iter().all(|v| integer(v).is_some_and(|v| v > 0))
        && text(&row[7]).is_some_and(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
        && (row[8..16].iter().zip(expected)).all(|(v, e)| text(v) == Some(e))
        && matches!(row[16], Native::Str(_))
        && matches!(row[17], Native::Int(_))
        && !matches!(&row[18], Native::None)
        && !matches!(&row[18], Native::Str(s) if s.is_empty());
    if !ok {
        return Err(refused());
    }
    Ok((row.clone(), reply))
}

/// py: `_project/project_execution_postgres_adbc_context.py:57`
#[derive(Debug)]
pub struct ADBCSourceAdmission {
    /// The owner that admitted (`PostgresADBCExecution::id`; Python's `owner`).
    pub owner: u64,
    pub connection: ConnectionIdentity,
    pub requirement: Arc<RetainedSourceRequirement>,
    pub session_id: i64,
    pub state: RequirementState,
}
impl PartialEq for ADBCSourceAdmission {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ADBCSourceAdmission {}
impl std::hash::Hash for ADBCSourceAdmission {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ADBCSourceAdmission {
    /// py: line 64
    /// `owner` is the admitting owner, verified against its own connection (the admission
    /// vector's `LiveConnection::Owner`).
    ///
    /// # Errors
    /// `SOURCE_ADMISSION_IDENTITY`, the owner's qualification `verify`.
    pub fn verify(
        &self,
        owner: &PostgresADBCExecution,
        requirement: &Arc<RetainedSourceRequirement>,
    ) -> Result<(), OwnerError> {
        if self.owner != owner.id()
            || !(owner.identity()).is_some_and(|c| c.same(&self.connection))
            || !Arc::ptr_eq(&self.requirement, requirement)
            || requirement_state(Some(requirement)).as_ref() != Some(&self.state)
            || owner.session_id != Some(self.session_id)
        {
            return Err(exec("SOURCE_ADMISSION_IDENTITY"));
        }
        let Some(qualification) = owner._qualification.clone() else {
            return Err(Raised::new(
                "AttributeError",
                "'NoneType' object has no attribute 'verify'",
            )
            .into());
        };
        qualification.verify(owner)
    }
}

/// `SourceAdmissionError(code)` as the owner raises it.
fn admission(error: SourceAdmissionError) -> OwnerError {
    Raised::new("SourceAdmissionError", &error.0).into()
}

/// py: `_project/project_execution_postgres_adbc_context.py:76`
///
/// # Errors
/// The qualification's `verify`, `verify_requirement`'s, `SOURCE_ROLE`, the control reads',
/// `SOURCE_DOMAIN`, `source_schema`'s, `SOURCE_REQUIREMENT`, `verify_source_observations`'.
pub fn admit_sources(
    owner: &mut PostgresADBCExecution,
    requirements: &[Arc<RetainedSourceRequirement>],
) -> Result<Arc<SourceAdmissions>, OwnerError> {
    let attribute = |name: &str| {
        OwnerError::from(Raised::new(
            "AttributeError",
            &format!("'NoneType' object has no attribute '{name}'"),
        ))
    };
    let qualification = owner
        ._qualification
        .clone()
        .ok_or_else(|| attribute("verify"))?;
    qualification.verify(&*owner)?;
    let output = owner
        .request
        .output
        .clone()
        .ok_or_else(|| attribute("guarded"))?;
    let all_reads = source_read_columns(&output).map_err(results_raised)?;
    let read_columns: Vec<Vec<String>> = (requirements.iter())
        .map(|r| {
            (usize::try_from(r.source.position).ok())
                .and_then(|p| all_reads.get(p).cloned())
                .ok_or_else(|| {
                    OwnerError::from(Raised::new("IndexError", "tuple index out of range"))
                })
        })
        .collect::<Result<_, _>>()?;
    let (Some(context), Some(session_id), Some(environment), Some(identity)) = (
        owner.context.clone(),
        owner.session_id,
        owner.environment.clone(),
        owner.identity().cloned(),
    ) else {
        return Err(attribute("context"));
    };
    let role = text(&context[2]).unwrap_or_default().to_owned();
    let sources = owner.request.artifact.fields().sources().to_vec();
    let quote = |name: &str| identifier(name, "postgres").map_err(admission);
    let (mut observations, mut admissions) = (Vec::new(), Vec::new());
    for (req, names) in requirements.iter().zip(&read_columns) {
        verify_requirement(Some(req), &sources, "postgres").map_err(admission)?;
        if text(&context[2]) != Some(req.role.as_str()) {
            return Err(exec("SOURCE_ROLE"));
        }
        let source = &req.source;
        let relation = quote(&source.namespace)? + "." + &quote(&source.name)?;
        let registry = quote(&req.registry_namespace)? + "." + &quote(&req.registry_name)?;
        let (_, registry_rows, _) = read_control(
            owner,
            &format!("SELECT provider,version_tag,active,revision FROM {registry} LIMIT 2"),
            &[],
            &[],
            2,
            false,
        )?;
        let (_, definition, _) = read_control(
            owner,
            "SELECT pg_catalog.pg_get_viewdef($1::regclass,true)",
            &[PyValue::Str(PyStr::from(relation.as_str()))],
            &["Text"],
            1,
            false,
        )?;
        let [definition] = &definition[..] else {
            return Err(exec("SOURCE_DOMAIN"));
        };
        let [definition] = &definition[..] else {
            return Err(exec("SOURCE_DOMAIN"));
        };
        let columns = (req.token_columns.iter())
            .map(|n| quote(n))
            .collect::<Result<Vec<_>, _>>()?
            .join(",");
        let (token_meta, _, _) = read_control(
            owner,
            &format!("SELECT {columns} FROM {relation} LIMIT 0"),
            &[],
            &[],
            0,
            false,
        )?;
        let nulls = (req.token_columns.iter())
            .map(|n| quote(n).map(|q| q + " IS NULL"))
            .collect::<Result<Vec<_>, _>>()?
            .join(" OR ");
        let (_, collision, _) = read_control(
            owner,
            &format!(
                "SELECT {columns} FROM {relation} GROUP BY {columns} HAVING {nulls} OR COUNT(*)<>1 LIMIT 1"
            ),
            &[],
            &[],
            1,
            false,
        )?;
        let (metadata, collations) = source_schema(owner, source, names)?;
        let rows = |rows: &[Vec<Native>]| -> Vec<Vec<PyValue>> {
            rows.iter()
                .map(|r| r.iter().map(py_value).collect())
                .collect()
        };
        let mut terminals = vec!["NORMAL".to_owned(); 4];
        terminals.push(
            (if names.is_empty() {
                "NOT_REQUIRED"
            } else {
                "NORMAL"
            })
            .to_owned(),
        );
        terminals.push("NORMAL".to_owned());
        observations.push(Arc::new(ObservedSource {
            requirement: req.clone(),
            route: "postgres_adbc".to_owned(),
            session_id,
            role: role.clone(),
            registry: rows(&registry_rows),
            // shortcut: a NULL definition (Python's None) is "" here; both differ from every
            // requirement's definition, which verify_source_observations refuses alike.
            definition: text(definition).unwrap_or_default().to_owned(),
            token_types: (token_meta.iter())
                .map(|m| TokenType::Adbc(m.r#type.clone()))
                .collect(),
            collision_rows: rows(&collision),
            schema: metadata.into_iter().map(NativeMeta::Adbc).collect(),
            collations,
            terminals,
        }));
        let Some(state) = requirement_state(Some(req)) else {
            return Err(exec("SOURCE_REQUIREMENT"));
        };
        admissions.push(Admission::Route {
            route: "postgres_adbc",
            session_id,
            admission: Arc::new(ADBCSourceAdmission {
                owner: owner.id(),
                connection: identity.clone(),
                requirement: req.clone(),
                session_id,
                state,
            }),
        });
    }
    verify_source_observations(
        requirements,
        &read_columns,
        &observations,
        "postgres_adbc",
        session_id,
        &role,
    )?;
    Ok(Arc::new(SourceAdmissions {
        requirements: requirements.to_vec(),
        read_columns,
        _observed_states: observations.iter().map(|o| _observation_state(o)).collect(),
        observations,
        route: "postgres_adbc".to_owned(),
        session_id,
        role,
        environment: environment.clone(),
        _connection: Some(identity),
        _admissions: admissions,
        _states: (
            (requirements.iter())
                .map(|r| requirement_state(Some(r)))
                .collect(),
            environment,
        ),
    }))
}

/// The collation catalog read of one relation's columns.
const COLLATION_SQL: &str = "SELECT a.attname::text,c.collname::text FROM pg_catalog.pg_attribute a JOIN pg_catalog.pg_collation c ON c.oid=a.attcollation WHERE a.attrelid=$1::regclass AND a.attnum>0 AND NOT a.attisdropped ORDER BY a.attnum";

/// A source's selected-column metadata and its `(column, collation)` pairs.
pub type SourceSchema = (Vec<AdbcColumnMeta>, Vec<(String, String)>);

/// py: `_project/project_execution_postgres_adbc_context.py:169`
/// The selected columns' result metadata and the relation's column collations.
///
/// # Errors
/// The qualification's `verify`, `guard_source_schema_sql`'s, the control reads',
/// `SOURCE_SCHEMA_ROWS`, `verify_guard_source_columns`'.
pub fn source_schema(
    owner: &PostgresADBCExecution,
    source: &BoundSource,
    names: &[String],
) -> Result<SourceSchema, OwnerError> {
    let Some(qualification) = owner._qualification.clone() else {
        return Err(Raised::new(
            "AttributeError",
            "'NoneType' object has no attribute 'verify'",
        )
        .into());
    };
    qualification.verify(owner)?;
    let sql = guard_source_schema_sql(source, names, "postgres").map_err(admission)?;
    let mut metadata = Vec::new();
    if let Some(sql) = sql {
        let (schema, rows, _) = read_control(owner, &sql, &[], &[], 0, false)?;
        if !rows.is_empty() {
            return Err(exec("SOURCE_SCHEMA_ROWS"));
        }
        metadata = schema;
    }
    let relation = identifier(&source.namespace, "postgres").map_err(admission)?
        + "."
        + &identifier(&source.name, "postgres").map_err(admission)?;
    let (_, rows, _) = read_control(
        owner,
        COLLATION_SQL,
        &[PyValue::Str(PyStr::from(relation.as_str()))],
        &["Text"],
        1024,
        false,
    )?;
    let collations = (rows.iter())
        .map(|row| match &row[..] {
            [Native::Str(a), Native::Str(b)] => Ok((
                a.as_str().unwrap_or_default().to_owned(),
                b.as_str().unwrap_or_default().to_owned(),
            )),
            _ => Err(OwnerError::from(Raised::value_error(
                "GUARD_SOURCE_COLLATION",
            ))),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let native: Vec<NativeMeta> = metadata.iter().cloned().map(NativeMeta::Adbc).collect();
    verify_guard_source_columns(source, names, &native, &collations, "postgres_adbc")?;
    Ok((metadata, collations))
}

/// The guard context's per-source observations (Python's `_guard_sources` tuple): each source
/// with the qualification it was read under.
pub type GuardSources = Arc<Vec<(Arc<BoundSource>, Arc<SourceQualification>)>>;

/// py: `_project/project_execution_postgres_adbc_context.py:191`
pub struct ADBCGuardContext {
    pub program: Arc<GuardProgram>,
    /// The owner that admitted (`PostgresADBCExecution::id`; Python's `owner`).
    pub owner: u64,
    pub connection: ConnectionIdentity,
    pub transaction: Arc<crate::py::Object>,
    pub native_transaction: String,
    pub session_id: i64,
    pub role: String,
    pub environment: Vec<PyValue>,
    pub sources: GuardSources,
    pub route: String,
}
impl PartialEq for ADBCGuardContext {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ADBCGuardContext {}
impl std::hash::Hash for ADBCGuardContext {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// An owner error where the guard face raises Pietto's `Raised` (a driver error keeps its class).
fn raised(error: OwnerError) -> Raised {
    match error {
        OwnerError::Raised(raised) => raised,
        OwnerError::Driver(error) => Raised::new(error.class, &error.message),
    }
}

impl ADBCGuardContext {
    /// py: line 207
    ///
    /// # Errors
    /// `GUARD_CONTEXT_LIFETIME`, the qualification's `verify`, the admissions' `verify`.
    pub fn verify_owned_by(&self, owner: &PostgresADBCExecution) -> Result<(), OwnerError> {
        let lifetime = || exec("GUARD_CONTEXT_LIFETIME");
        let own =
            (owner._guard_context.as_ref()).is_some_and(|c| std::ptr::eq(Arc::as_ptr(c), self));
        let transaction =
            (owner._guard_transaction.as_ref()).is_some_and(|t| Arc::ptr_eq(t, &self.transaction));
        let sources =
            (owner._guard_sources.as_ref()).is_some_and(|s| Arc::ptr_eq(s, &self.sources));
        let program = (owner.guarded_request.as_ref())
            .is_some_and(|g| Arc::ptr_eq(&g.program, &self.program));
        let context = owner.context.as_ref();
        let native_transaction = context.and_then(|c| text(&c[7]));
        let role = context.and_then(|c| text(&c[2]));
        let environment = owner.environment.as_ref().is_some_and(|e| {
            crate::_project::project_execution_binding_verification::atoms_eq(e, &self.environment)
        });
        if self.owner != owner.id()
            || owner.closed()
            || !(owner.identity()).is_some_and(|c| c.same(&self.connection))
            || !own
            || !transaction
            || owner.transaction() != "OPEN"
            || !program
            || native_transaction != Some(self.native_transaction.as_str())
            || owner.session_id != Some(self.session_id)
            || role != Some(self.role.as_str())
            || !environment
            || self.route != "postgres_adbc"
            || !sources
        {
            return Err(lifetime());
        }
        let Some(qualification) = owner._qualification.clone() else {
            return Err(lifetime());
        };
        qualification.verify(owner)?;
        if let Some(refinement) = &self.program.refinement {
            let Some(admissions) = &owner.source_admissions else {
                return Err(Raised::new(
                    "AttributeError",
                    "'NoneType' object has no attribute 'verify'",
                )
                .into());
            };
            let read = source_read_columns(&refinement.output).map_err(results_raised)?;
            admissions.verify_live(owner.admission_connection(), &refinement.sources, &read)?;
        }
        Ok(())
    }
}

impl GuardContextFace for ADBCGuardContext {}
impl GuardContextFaceMethods for ADBCGuardContext {
    fn class(&self) -> &'static str {
        "ADBCGuardContext"
    }
    fn program(&self) -> &Arc<GuardProgram> {
        &self.program
    }
    fn route(&self) -> &str {
        &self.route
    }
    /// py: line 207
    fn verify_owned(&self, owner: &dyn GuardOwner) -> Result<(), Raised> {
        let Some(owner) = owner.as_any().downcast_ref::<PostgresADBCExecution>() else {
            return Err(ExecutionError::new("GUARD_CONTEXT_LIFETIME").into());
        };
        self.verify_owned_by(owner).map_err(raised)
    }
}

/// py: `_project/project_execution_postgres_adbc_context.py:240`
///
/// # Errors
/// `source_schema`'s, `IndexError` for a source without its reads, `AttributeError` without a
/// guarded request, context or identity.
pub fn guard_context(
    owner: &mut PostgresADBCExecution,
) -> Result<Arc<ADBCGuardContext>, OwnerError> {
    let attribute = || {
        OwnerError::from(Raised::new(
            "AttributeError",
            "'NoneType' object has no attribute 'program'",
        ))
    };
    let program = (owner.guarded_request.as_ref())
        .map(|g| g.program.clone())
        .ok_or_else(attribute)?;
    let mut observations = Vec::new();
    for source in program.preparation.artifact.fields().sources() {
        let names = (usize::try_from(source.position).ok())
            .and_then(|p| program.source_reads.get(p))
            .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
        source_schema(owner, source, names)?;
        let qualification = owner._qualification.clone().ok_or_else(attribute)?;
        observations.push((source.clone(), qualification));
    }
    let sources: GuardSources = Arc::new(observations);
    let transaction = Arc::new(crate::py::Object);
    owner._guard_sources = Some(sources.clone());
    owner._guard_transaction = Some(transaction.clone());
    let (Some(context), Some(connection), Some(session_id), Some(environment)) = (
        owner.context.as_ref(),
        owner.identity(),
        owner.session_id,
        owner.environment.as_ref(),
    ) else {
        return Err(attribute());
    };
    let result = Arc::new(ADBCGuardContext {
        program,
        owner: owner.id(),
        connection: connection.clone(),
        transaction,
        native_transaction: text(&context[7]).unwrap_or_default().to_owned(),
        session_id,
        role: text(&context[2]).unwrap_or_default().to_owned(),
        environment: environment.clone(),
        sources,
        route: "postgres_adbc".to_owned(),
    });
    owner._guard_context = Some(result.clone());
    Ok(result)
}

//! Mirror of `pietto._project.project_public_execution` (`src/pietto/_project/project_public_execution.py`, 287 lines; Pietto 191f0eed).
//!
//! `supported_compatibility()` is the composition root's context value (crate-dag 4.2): the
//! compile and bundle functions take it as `supported`.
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

use pyvalue::PyStr;
use std::sync::Arc;

use pietto_emit::_project::project_duckdb_emission::TemplateFacts;
use pietto_emit::_project::project_sql_emission_cli::{POLICIES, emit_project_as_main};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::{
    Address, MAX_BYTES, VERSIONS, Value as CompiledValue, encode,
};
use pietto_project_core::_project::model::CompiledProjectInput;

use crate::_project::project_execution::{
    CompiledOwner, ExecutionLimits, ExecutionOutcome, ExecutionRequest, MySQLAccess,
    MySQLDeploymentPremise, PostgresADBCDeploymentPremise, PostgresAccess,
    PostgresDeploymentPremise, pinned, prepare_compiled_execution, refuse_ambient, results_raised,
};
use crate::_project::project_execution_binding_verification::{binding_error, verify_template};
use crate::_project::project_execution_mysql::MySQLExecution;
use crate::_project::project_execution_mysql_native::MySQLError;
use crate::_project::project_execution_postgres::{OwnerError, PostgresExecution};
use crate::_project::project_execution_postgres_adbc::PostgresADBCExecution;
use crate::_project::project_execution_reader::bind_stored_output;
use crate::_project::project_execution_template::{
    ExecutionTemplate, bind_values, named_values, prepare_compiled_template, prepare_live_template,
    schema_raised,
};
use crate::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PostgresAccessOrMySQLAccess,
};
use arrow_schema::SchemaRef;
use pietto_plan::_project::project_sql_emission_parameters::{PyValue, Slot};
use pietto_results::_project::project_arrow_interop::ManagedBatch;
use pietto_results::_project::project_arrow_result::bind_arrow;

fn compiled_error(word: &str) -> Raised {
    Raised::new("CompiledError", word)
}

/// `root.records[address]`.
fn record<'a>(
    root: &'a CompiledProjectInput,
    address: &Address,
) -> Result<&'a pietto_project_base::_project::project_compiled_schema::Record, Raised> {
    (root.records.get(address).map(|record| &**record))
        .ok_or_else(|| Raised::new("KeyError", "a record address"))
}

/// A record field that is a `str`.
fn text(value: &CompiledValue) -> Result<String, Raised> {
    match value {
        CompiledValue::Str(text) => Ok(text.clone()),
        _ => Err(Raised::new("TypeError", "not a str")),
    }
}

/// `template.artifact.request.verification.completed.root` and the request's family and
/// release (a live, uncompiled artifact has no `root`: AttributeError).
fn compiled_root(
    template: &ExecutionTemplate,
) -> Result<(&Arc<CompiledProjectInput>, &str, &str), Raised> {
    let ArtifactFields::Compiled(artifact) = template.artifact.fields() else {
        return Err(Raised::new(
            "AttributeError",
            "'ProjectCompletedSemanticResult' object has no attribute 'root'",
        ));
    };
    let request = &artifact.request;
    Ok((
        &request.verification.completed.root,
        &request.family,
        &request.release,
    ))
}

/// py: `_project/project_public_execution.py:21`
/// The shared emission outcome, over the contract's sources the query reads, and whether
/// `main` emits it too (None unless the statement is a VERIFIED MySQL one), which R2 reads; native
/// only (PC6), whether the project is a package root, whose queries the routes that export or
/// save a record refuse (PC2.02).
///
/// # Errors
/// `KeyError` for a literal policy that is not a `POLICIES` name.
pub fn emit_live(
    project: &PyStr,
    module: &PyStr,
    kind: &str,
    name: &PyStr,
    dialect: &str,
    contract: &PyStr,
    policy: &str,
) -> Result<(Outcome, Option<bool>, bool), Raised> {
    let policy = (POLICIES.iter().find(|(key, _)| *key == policy))
        .ok_or_else(|| Raised::new("KeyError", &format!("'{policy}'")))?
        .1;
    Ok(emit_project_as_main(
        project, module, kind, name, dialect, contract, policy,
    ))
}

/// py: `_project/project_public_execution.py:35`
/// The live template of a VERIFIED emission outcome, else None (its own failure stage).
///
/// # Errors
/// `prepare_live_template`'s.
pub fn live_template(
    outcome: &Outcome,
    supported: &[CompiledValue],
) -> Result<Option<Arc<ExecutionTemplate>>, Raised> {
    #[cfg(feature = "fault-seam")]
    if let Some(class) = seam::LIVE_TEMPLATE_RAISES.get() {
        return Err(Raised::new(class, ""));
    }
    let artifact = match outcome {
        Outcome::EmissionOutcome(outcome) => {
            if outcome.status != "VERIFIED" {
                return Ok(None);
            }
            match &outcome.artifact {
                None => return Ok(None),
                Some(artifact) => Artifact::EmissionArtifact(artifact.clone()),
            }
        }
        Outcome::DuckDBEmission(outcome, _) if outcome.status != "VERIFIED" => return Ok(None),
        Outcome::SQLiteEmission(outcome) if outcome.status != "VERIFIED" => return Ok(None),
        // build_compiled reads a project request these targets' artifacts do not have.
        _ => return Err(Raised::new("AttributeError", "plan")),
    };
    prepare_live_template(&artifact, None, None, supported).map(Some)
}

/// py: `_project/project_public_execution.py:45`
/// The original loader under the caller's three records. The installed code identity is
/// compared with the accepted one and the payload's size is checked before the bytes are read;
/// only the shapes compile_query produces are accepted.
///
/// # Errors
/// `PUBLIC_BUNDLE_CODE_IDENTITY`, `PUBLIC_BUNDLE_SIZE`, `load_compiled`'s errors or
/// `PUBLIC_BUNDLE_UNSUPPORTED` (as `CompiledError`).
pub fn accept_bundle(
    payload: &[u8],
    pin: &str,
    producer: &str,
    compatibility: &str,
    supported: &[CompiledValue],
) -> Result<Arc<CompiledProjectInput>, Raised> {
    use pietto_compiled::_project::project_compiled_loading::load_compiled;
    use pietto_compiled::ports::DescriptionCheckImpl;

    let mut accepted: Vec<CompiledValue> =
        VERSIONS.iter().map(|v| CompiledValue::Int(*v)).collect();
    accepted.push(CompiledValue::Str(compatibility.to_owned()));
    if accepted != supported {
        return Err(compiled_error("PUBLIC_BUNDLE_CODE_IDENTITY"));
    }
    if payload.is_empty() || payload.len() > MAX_BYTES {
        return Err(compiled_error("PUBLIC_BUNDLE_SIZE"));
    }
    let check = Arc::new(DescriptionCheckImpl(crate::ports::ExecArtifactPortImpl));
    let exec = &crate::ports::ExecArtifactPortImpl;
    let root = load_compiled(payload, pin, producer, &accepted, supported, check, exec)
        .map_err(schema_raised)?;
    let policy = record(&root, &Address::new("policy", 0))?;
    let guarded = match policy.get("guarded").map_err(schema_raised)? {
        CompiledValue::None => false,
        CompiledValue::Bool(b) => *b,
        CompiledValue::Int(i) => *i != 0,
        CompiledValue::Str(s) => !s.is_empty(),
        CompiledValue::Path(p) => !p.is_empty(),
        CompiledValue::Tuple(t) => !t.is_empty(),
        CompiledValue::Address(_) | CompiledValue::Scalar(_) => true,
    };
    if guarded || *policy.get("refinement").map_err(schema_raised)? != CompiledValue::None {
        return Err(compiled_error("PUBLIC_BUNDLE_UNSUPPORTED"));
    }
    Ok(root)
}

/// py: `_project/project_public_execution.py:78`
/// The compiled template of an accepted root (its own failure stage).
///
/// # Errors
/// `prepare_compiled_template`'s.
pub fn bundle_template(
    root: &Arc<CompiledProjectInput>,
    supported: &[CompiledValue],
) -> Result<Arc<ExecutionTemplate>, Raised> {
    prepare_compiled_template(root, supported)
}

/// py: `_project/project_public_execution.py:85`
/// Module, kind, name, family, release, literal policy, slot tags and header parameters of a
/// compiled template, read from its root's own records.
///
/// # Errors
/// A missing record or field, or a field of another type.
pub fn query_facts(template: &ExecutionTemplate) -> Result<TemplateFacts, Raised> {
    let (root, family, release) = compiled_root(template)?;
    let query = record(root, &root.description.query)?;
    let CompiledValue::Address(declaration) = query.get("declaration").map_err(schema_raised)?
    else {
        return Err(Raised::new("KeyError", "a record address"));
    };
    let declaration = record(root, declaration)?;
    let field = |name: &str| declaration.get(name).map_err(schema_raised).and_then(text);
    let policy = text(
        record(root, &Address::new("policy", 0))?
            .get("literal_policy")
            .map_err(schema_raised)?,
    )?;
    let policy = (POLICIES.iter().find(|(_, value)| value.value() == policy))
        .ok_or_else(|| Raised::new("KeyError", &format!("'{policy}'")))?
        .0;
    Ok((
        match declaration.get("module").map_err(schema_raised)? {
            CompiledValue::Path(path) => path.clone(),
            other => PyStr::from(text(other)?),
        },
        field("kind")?,
        field("label")?,
        family.to_owned(),
        release.to_owned(),
        policy.to_owned(),
        template.slots.iter().map(|slot| slot.tag.clone()).collect(),
        (template.parameters.iter())
            .map(|p| (p.name.clone(), p.tag.clone(), p.nullable))
            .collect(),
    ))
}

/// py: `_project/project_public_execution.py:108`
/// The verified compiled root's exact bytes and its own pin, producer and code identity; no I/O.
///
/// # Errors
/// `root.verify()`'s and `encode`'s.
pub fn export_facts(
    template: &ExecutionTemplate,
) -> Result<(Vec<u8>, String, String, String), Raised> {
    let (root, _, _) = compiled_root(template)?;
    root.verify().map_err(schema_raised)?;
    let payload = encode(&root.description).map_err(|error| compiled_error(&error.0))?;
    let compatibility = (root.accepted_compatibility.last())
        .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))
        .and_then(text)?;
    Ok((
        payload,
        root.expected_pin.clone(),
        root.accepted_producer.clone(),
        compatibility,
    ))
}

/// `tuple(slot.original.site.position.literal.value for slot in template.slots)`.
fn literal_values(template: &ExecutionTemplate) -> Result<Vec<PyValue>, Raised> {
    (template.slots.iter())
        .map(|slot| match (&slot.original, template.artifact.fields()) {
            (Slot::Compiled(s), _) => Ok(s.site.position.literal.value.clone()),
            (Slot::Project(s), ArtifactFields::Project(a)) => {
                Ok((&a.arena.get(s.site.position.literal).value).into())
            }
            (Slot::Project(_), ArtifactFields::Compiled(_)) => {
                Err(Raised::new("AttributeError", "site"))
            }
        })
        .collect()
}

/// py: `_project/project_public_execution.py:124`
/// One fresh, unopened PostgreSQL rows owner; no I/O. One scope verifies the template's compiled
/// root once for the binding and the request. `values` None binds the template's own literals; a
/// vector of another length is refused as the binder refuses it. `parameters` names a value for
/// every header parameter (None: no header); every route binds them the same way. `supported` is
/// `supported_compatibility()`. `schemas` and `verify_keys` are the caller's premise.
///
/// # Errors
/// `named_values`', `bind_values`', `prepare_compiled_execution`'s, the owner's construction.
pub fn prepare_attempt(
    template: &Arc<ExecutionTemplate>,
    access: Arc<PostgresAccess>,
    route: &str,
    schemas: Vec<String>,
    verify_keys: bool,
    limits: Arc<ExecutionLimits>,
    isolation: &str,
    values: Option<Vec<PyValue>>,
    parameters: Option<&indexmap::IndexMap<String, PyValue>>,
    supported: &[CompiledValue],
) -> Result<PostgresExecution, OwnerError> {
    pietto_project_base::_project::project_verification_scope::entry(|| {
        let values = match values {
            Some(values) => values,
            None => literal_values(template)?,
        };
        let named = named_values(template, parameters)?;
        if values.len() != template.slots.len() {
            // Python hands the values whole to the binder, which refuses their length.
            verify_template(template)?;
            return Err(binding_error("BINDING_SLOTS").into());
        }
        let supplied: Vec<_> = template.slots.iter().cloned().zip(values).collect();
        let binding = bind_values(template, &supplied, Some(&named))?;
        let premise = Arc::new(PostgresDeploymentPremise {
            access: access.clone(),
            sources: binding.artifact.fields().sources().to_vec(),
            schemas,
            route: route.to_owned(),
            profile: "finite_pg_v1".to_owned(),
            basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
            verify_keys,
        });
        let request = prepare_compiled_execution(
            &binding,
            PostgresAccessOrMySQLAccess::PostgresAccess(access),
            route,
            limits,
            isolation,
            Some(premise),
            None,
            None,
            false,
            supported,
        )?;
        PostgresExecution::new(request)
    })
}

/// py: `_project/project_public_execution.py:171`
/// One fresh, unopened MySQL rows owner; no I/O. The ambient TLS refusal precedes the owner; the
/// public access shape is the private one here. `values`, `parameters`, `supported`, `schemas`
/// and `verify_keys` are as `prepare_attempt`'s.
///
/// # Errors
/// `refuse_ambient`'s, `named_values`', `bind_values`', `prepare_compiled_execution`'s, the
/// owner's construction.
pub fn prepare_mysql_attempt(
    template: &Arc<ExecutionTemplate>,
    access: Arc<MySQLAccess>,
    schemas: Vec<String>,
    verify_keys: bool,
    limits: Arc<ExecutionLimits>,
    isolation: &str,
    values: Option<Vec<PyValue>>,
    parameters: Option<&indexmap::IndexMap<String, PyValue>>,
    supported: &[CompiledValue],
) -> Result<MySQLExecution, MySQLError> {
    pietto_project_base::_project::project_verification_scope::entry(|| {
        refuse_ambient(&[])?;
        let values = match values {
            Some(values) => values,
            None => literal_values(template)?,
        };
        let named = named_values(template, parameters)?;
        if values.len() != template.slots.len() {
            // Python hands the values whole to the binder, which refuses their length.
            verify_template(template)?;
            return Err(binding_error("BINDING_SLOTS").into());
        }
        let supplied: Vec<_> = template.slots.iter().cloned().zip(values).collect();
        let binding = bind_values(template, &supplied, Some(&named))?;
        let premise = Arc::new(MySQLDeploymentPremise {
            access: access.clone(),
            sources: binding.artifact.fields().sources().to_vec(),
            schemas,
            basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
            verify_keys,
        });
        let request = prepare_compiled_execution(
            &binding,
            PostgresAccessOrMySQLAccess::MySQLAccess(access),
            "mysql_rows",
            limits,
            isolation,
            None,
            None,
            Some(premise),
            false,
            supported,
        )?;
        MySQLExecution::new(request)
    })
}

/// py: `_project/project_public_execution.py:212`
/// One fresh, unopened PostgreSQL ADBC rows owner; no I/O. The shared PostgreSQL/OpenSSL
/// ambient inputs are refused first; then the binding, output and result carrier are retained
/// as on the other public routes (`prepare_attempt`'s `values`, `parameters` and premise).
///
/// # Errors
/// `refuse_ambient`'s, `named_values`', `bind_values`', `prepare_compiled_execution`'s, the
/// owner's construction.
pub fn prepare_postgres_adbc_attempt(
    template: &Arc<ExecutionTemplate>,
    access: Arc<PostgresAccess>,
    schemas: Vec<String>,
    verify_keys: bool,
    limits: Arc<ExecutionLimits>,
    isolation: &str,
    values: Option<Vec<PyValue>>,
    parameters: Option<&indexmap::IndexMap<String, PyValue>>,
    supported: &[CompiledValue],
) -> Result<PostgresADBCExecution, OwnerError> {
    refuse_ambient(&["PG"])?;
    pietto_project_base::_project::project_verification_scope::entry(|| {
        let values = match values {
            Some(values) => values,
            None => literal_values(template)?,
        };
        let named = named_values(template, parameters)?;
        if values.len() != template.slots.len() {
            // Python hands the values whole to the binder, which refuses their length.
            verify_template(template)?;
            return Err(binding_error("BINDING_SLOTS").into());
        }
        let supplied: Vec<_> = template.slots.iter().cloned().zip(values).collect();
        let binding = bind_values(template, &supplied, Some(&named))?;
        let premise = Arc::new(PostgresADBCDeploymentPremise {
            access: access.clone(),
            sources: binding.artifact.fields().sources().to_vec(),
            schemas,
            route: "postgres_adbc".to_owned(),
            basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
            verify_keys,
        });
        let request = prepare_compiled_execution(
            &binding,
            PostgresAccessOrMySQLAccess::PostgresAccess(access),
            "postgres_adbc",
            limits,
            isolation,
            None,
            Some(premise),
            None,
            false,
            supported,
        )?;
        PostgresADBCExecution::new(request)
    })
}

/// The owner state `attempt_facts` reads beyond `CompiledOwner`'s (Python reads the same
/// attributes of any route owner).
pub trait AttemptOwner: CompiledOwner {
    /// `owner.deadline_expired`, `owner.session_id is not None`, `owner._terminal`.
    fn attempt_state(&self) -> (bool, bool, Option<&'static str>);
}

impl AttemptOwner for PostgresExecution {
    fn attempt_state(&self) -> (bool, bool, Option<&'static str>) {
        let control = self.control();
        let state = control.lock();
        (
            state.deadline_expired,
            self.session_id.is_some(),
            state.terminal,
        )
    }
}

impl AttemptOwner for PostgresADBCExecution {
    fn attempt_state(&self) -> (bool, bool, Option<&'static str>) {
        let control = self.control();
        let state = control.lock();
        (
            state.deadline_expired,
            self.session_id.is_some(),
            state.terminal,
        )
    }
}

impl AttemptOwner for MySQLExecution {
    fn attempt_state(&self) -> (bool, bool, Option<&'static str>) {
        (
            self.deadline_expired(),
            self.session_id.is_some(),
            self.terminal(),
        )
    }
}

/// py: `_project/project_public_execution.py:251`
/// The owner's closed flag, deadline, established session, layered outcome and terminal winner,
/// read without I/O (a dropped handle's finalizer uses it).
#[must_use]
pub fn attempt_facts(
    owner: &dyn AttemptOwner,
) -> (bool, bool, bool, ExecutionOutcome, Option<&'static str>) {
    let (deadline, connected, terminal) = owner.attempt_state();
    (
        owner.closed(),
        deadline,
        connected,
        owner.outcome(),
        terminal,
    )
}

/// py: `_project/project_public_execution.py:263`
/// Whether the route's driver raised an error whose class's `__module__` is `module` (its
/// message is never read).
#[must_use]
pub fn driver_error(module: &str) -> bool {
    let package = module.split('.').next().unwrap_or_default();
    [
        "adbc_driver_manager",
        "adbc_driver_postgresql",
        "mysql",
        "psycopg",
        "sqlite3",
    ]
    .contains(&package)
}

/// py: `_project/project_public_execution.py:274`
/// Rows of a checked batch the owner just returned.
///
/// # Errors
/// `AttributeError` for a closed batch (Python's `None.num_rows`).
pub fn batch_rows(batch: &ManagedBatch) -> Result<i64, Raised> {
    (batch._batch.as_ref())
        .map(|b| b.num_rows() as i64)
        .ok_or_else(|| {
            Raised::new(
                "AttributeError",
                "'NoneType' object has no attribute 'num_rows'",
            )
        })
}

/// py: `_project/project_public_execution.py:280`
/// The schema every batch of one prepared owner has, without I/O. It reads only the owner's
/// request (`owner.request.output`, `owner.request.route`), so any route's owner passes its own.
///
/// # Errors
/// `bind_stored_output`'s and `bind_arrow`'s (`AttributeError` for a request without an output,
/// as Python's `None.guarded`).
pub fn result_schema(request: &ExecutionRequest) -> Result<SchemaRef, Raised> {
    pinned()?;
    let Some(output) = &request.output else {
        return Err(Raised::new(
            "AttributeError",
            "'NoneType' object has no attribute 'guarded'",
        ));
    };
    let producer = bind_stored_output(output, &request.route).map_err(results_raised)?;
    let binding = bind_arrow(&producer, None, None, None, None, None).map_err(results_raised)?;
    Ok(binding.schema.clone())
}

/// Test seam (feature `fault-seam`, dev-dependencies only): the class `live_template` raises on
/// this thread, as Python's tests replace it (`test_sql_compile_api.py`'s `overflow`).
#[cfg(feature = "fault-seam")]
pub mod seam {
    thread_local! {
        pub static LIVE_TEMPLATE_RAISES: std::cell::Cell<Option<&'static str>> =
            const { std::cell::Cell::new(None) };
    }
}

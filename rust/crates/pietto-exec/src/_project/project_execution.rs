//! Mirror of `pietto._project.project_execution` (`src/pietto/_project/project_execution.py`, 1043 lines; Pietto 191f0eed).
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

use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_emit::py::ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_verification_scope::Proven;
use pietto_results::_project::project_result_contract::{
    PiettoResultContract, Raise, verify_result_contract,
};
use pietto_results::_project::project_result_output::{GeneralOutput, Upward};
use pyvalue::json::Value as Json;

use crate::_project::project_execution_postgres::OwnerError;

use crate::_project::project_execution_binding_verification::State;
use crate::_project::project_execution_projection::ExecutionProjection;
use crate::_project::project_execution_source::RetainedSourceRequirement;
use crate::_project::project_execution_template::ExecutionBinding;
use crate::_project::project_guard_preparation::GuardedPreparation;
use crate::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PreparedEmissionOrCompiledPreparedEmission as R,
};

/// The sources that an attempt of `request` assures: its premise's.
#[must_use]
pub fn assured_sources(request: &ExecutionRequest) -> &[Arc<BoundSource>] {
    if let Some(premise) = &request.postgres_deployment {
        return &premise.sources;
    }
    if let Some(premise) = &request.postgres_adbc_deployment {
        return &premise.sources;
    }
    if let Some(premise) = &request.mysql_deployment {
        return &premise.sources;
    }
    artifact_sources(&request.artifact)
}

/// `request.artifact.request.sources`.
pub fn artifact_sources(
    artifact: &crate::py::EmissionArtifactOrCompiledEmissionArtifact,
) -> &[Arc<BoundSource>] {
    artifact.fields().sources()
}

/// py: `_project/project_execution.py:35` (a `ValueError` subclass: the category)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionError(pub String);
impl ExecutionError {
    pub fn new(code: &str) -> Self {
        Self(code.to_owned())
    }
}
impl From<ExecutionError> for crate::py::ValueError {
    fn from(error: ExecutionError) -> Self {
        Self(error.0)
    }
}
impl From<crate::_project::project_execution_source::SourceAdmissionError> for ExecutionError {
    /// The caller sees the `ValueError` category either way.
    fn from(error: crate::_project::project_execution_source::SourceAdmissionError) -> Self {
        Self(error.0)
    }
}

/// One pin: (distribution, version, module or None).
pub type Pin<'a> = (&'a str, &'a str, Option<&'a str>);
/// One required origin: (distribution, version, module).
pub type Origin<'a> = (&'a str, &'a str, &'a str);
/// The shell's answer to [`pinned_modules`] (lead ruling R-W9-36): the installed distributions
/// and module files are the interpreter's, so the native shell installs this once at module init
/// and answers through pyo3 exactly as Python checks them.
pub type PinCheck = fn(&[Pin<'_>], &str, &[Origin<'_>]) -> Result<(), Raised>;
/// The installed [`PinCheck`]; the interpreter and its installed distributions are process-wide.
pub static PIN_CHECK: std::sync::OnceLock<PinCheck> = std::sync::OnceLock::new();

/// py: `_project/project_execution.py:39`
/// One selected route's own pinned drivers, checked by the shell's [`PIN_CHECK`] (no import here:
/// the drivers are compiled in, yet an absent or other installed distribution is still refused).
///
/// # Errors
/// `EXECUTION_DEPENDENCY_MISSING`, `version_error`, or the import failure the shell propagates
/// unchanged. Without a shell there is no interpreter and so no installed distribution:
/// `EXECUTION_DEPENDENCY_MISSING`.
pub fn pinned_modules(
    pins: &[Pin<'_>],
    version_error: &str,
    required_origins: &[Origin<'_>],
) -> Result<(), Raised> {
    match PIN_CHECK.get() {
        Some(check) => check(pins, version_error, required_origins),
        None => Err(ExecutionError::new("EXECUTION_DEPENDENCY_MISSING").into()),
    }
}

/// py: `_project/project_arrow_result.py:102` (`pinned`): the PyArrow of a public use boundary.
/// It lives here because results reaches `pinned_modules` only through an object's port.
///
/// # Errors
/// [`pinned_modules`]'s, `ARROW_DEPENDENCY_VERSION` for another version.
pub fn pinned() -> Result<(), Raised> {
    pinned_modules(
        &[pietto_results::_project::project_arrow_result::PYARROW],
        "ARROW_DEPENDENCY_VERSION",
        &[],
    )
}

/// py: `_project/project_execution.py:85`
pub const AMBIENT_TLS: &[&str] = &["SSLKEYLOGFILE", "OPENSSL_CONF", "OPENSSL_MODULES"];

/// py: `_project/project_execution.py:88`
/// Refuse a route's ambient connection inputs by name: variables starting with one of the
/// route's `prefixes` and the shared TLS inputs. Values are never read.
pub fn refuse_ambient(prefixes: &[&str]) -> Result<(), ExecutionError> {
    let refused = std::env::vars_os().any(|(name, _)| {
        let name = name.to_string_lossy();
        prefixes.iter().any(|p| name.starts_with(p)) || AMBIENT_TLS.contains(&name.as_ref())
    });
    if refused {
        return Err(ExecutionError::new("EXECUTION_AMBIENT_CONNECTION_PROFILE"));
    }
    Ok(())
}

/// py: `_project/project_execution.py:97`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PostgresAccess {
    pub host: String,
    pub port: i64,
    pub database: String,
    pub user: String,
    pub password: String,
    pub sslmode: String,
    pub ca_file: Option<String>,
}

/// py: `_project/project_execution.py:109`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MySQLAccess {
    pub host: String,
    pub port: i64,
    pub database: String,
    pub user: String,
    pub password: String,
    pub ca_file: String,
    pub account: String,
    pub roles: String,
    pub verify_identity: bool,
    pub loopback_tls_exception: bool,
    pub transaction_observation: String,
}

/// How an attempt verifies the declared facts of the data that its statement relies on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verify {
    /// The database's catalog proves each, or the attempt is refused.
    Catalog,
    /// A scan tests each that the catalog does not prove.
    Data,
    /// None is verified.
    Trust,
}
impl Verify {
    /// The public value's meaning; `None` for any other text.
    #[must_use]
    pub fn of(value: &str) -> Option<Self> {
        Some(match value {
            "catalog" => Self::Catalog,
            "data" => Self::Data,
            "trust" => Self::Trust,
            _ => return None,
        })
    }
}

/// py: `_project/project_execution.py:124`
#[derive(Debug)]
pub struct MySQLDeploymentPremise {
    pub access: std::sync::Arc<crate::_project::project_execution::MySQLAccess>,
    /// The statement's sources, then those that only other statements of the attempt read.
    pub sources: Vec<Arc<BoundSource>>,
    pub schemas: Vec<String>,
    pub basis: String,
    /// How the statement's premises are verified as it opens.
    pub verify: Verify,
}
impl PartialEq for MySQLDeploymentPremise {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for MySQLDeploymentPremise {}
impl std::hash::Hash for MySQLDeploymentPremise {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_execution.py:139`
#[derive(Debug)]
pub struct PostgresDeploymentPremise {
    pub access: std::sync::Arc<crate::_project::project_execution::PostgresAccess>,
    /// The statement's sources, then those that only other statements of the attempt read.
    pub sources: Vec<Arc<BoundSource>>,
    pub schemas: Vec<String>,
    pub route: String,
    pub profile: String,
    pub basis: String,
    /// How the statement's premises are verified as it opens.
    pub verify: Verify,
}
impl PartialEq for PostgresDeploymentPremise {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for PostgresDeploymentPremise {}
impl std::hash::Hash for PostgresDeploymentPremise {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_execution.py:156`
/// The premise snapshot: an immutable `Arc` is its own state (Python's tuple of the premise and
/// every field compares equal exactly when the premise is the same object).
pub fn postgres_deployment_state(
    premise: Option<&Arc<PostgresDeploymentPremise>>,
) -> Option<Arc<PostgresDeploymentPremise>> {
    premise.cloned()
}

/// The checks every deployment premise shares: the statement's sources, in order, before any other,
/// and 1-128 distinct non-empty schemas without NUL that cover the namespace of every one.
fn premise_scope(
    premise_sources: &[Arc<BoundSource>],
    sources: &[Arc<BoundSource>],
    schemas: &[String],
) -> bool {
    let distinct: std::collections::BTreeSet<&String> = schemas.iter().collect();
    premise_sources.len() >= sources.len()
        && premise_sources
            .iter()
            .zip(sources)
            .all(|(a, b)| Arc::ptr_eq(a, b))
        && !schemas.is_empty()
        && schemas.len() <= 128
        && !schemas.iter().any(|s| s.is_empty() || s.contains('\0'))
        && distinct.len() == schemas.len()
        && (premise_sources.iter()).all(|s| schemas.contains(&s.namespace))
}

/// `s.startswith("pg_") and s != "pg_catalog" or s == "information_schema"`.
fn postgres_system_schema(schema: &str) -> bool {
    (schema.starts_with("pg_") && schema != "pg_catalog") || schema == "information_schema"
}

fn postgres_access(request: &ExecutionRequest) -> Option<&Arc<PostgresAccess>> {
    match &request.access {
        crate::py::PostgresAccessOrMySQLAccess::PostgresAccess(a) => Some(a),
        crate::py::PostgresAccessOrMySQLAccess::MySQLAccess(_) => None,
    }
}

/// py: `_project/project_execution.py:172`
pub fn verify_postgres_deployment(request: &ExecutionRequest) -> Result<(), ExecutionError> {
    let Some(premise) = &request.postgres_deployment else {
        return Err(ExecutionError::new("POSTGRES_DEPLOYMENT_PREMISE_REQUIRED"));
    };
    let sources = artifact_sources(&request.artifact);
    let valid = postgres_access(request).is_some_and(|a| Arc::ptr_eq(&premise.access, a))
        && premise.route == request.route
        && ["postgres_rows", "postgres_adbc"].contains(&premise.route.as_str())
        && premise.profile == "finite_pg_v1"
        && premise.basis == "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE"
        && premise_scope(&premise.sources, sources, &premise.schemas)
        && premise.schemas.iter().any(|s| s == "pg_catalog")
        && !premise.schemas.iter().any(|s| postgres_system_schema(s))
        && request.postgres_adbc_deployment.is_none()
        && request.mysql_deployment.is_none();
    if !valid {
        return Err(ExecutionError::new("POSTGRES_DEPLOYMENT_PREMISE_SCOPE"));
    }
    Ok(())
}

/// A request's checked PostgreSQL acceptance: the rows route's or the ADBC route's premise.
#[derive(Debug, Clone)]
pub enum PostgresPremise {
    Postgres(Arc<PostgresDeploymentPremise>),
    Adbc(Arc<PostgresADBCDeploymentPremise>),
}

/// The request's own deployment premise's `verify`; a request without one verifies nothing (its
/// deployment check refuses it first).
#[must_use]
pub fn verify_mode(request: &ExecutionRequest) -> Verify {
    (request.postgres_deployment.as_ref().map(|p| p.verify))
        .or_else(|| request.postgres_adbc_deployment.as_ref().map(|p| p.verify))
        .or_else(|| request.mysql_deployment.as_ref().map(|p| p.verify))
        .unwrap_or(Verify::Trust)
}

/// py: `_project/project_execution.py:204`
/// Return only the request's actually checked route-specific acceptance.
pub fn postgres_source_premise(
    request: &ExecutionRequest,
) -> Result<Option<PostgresPremise>, ExecutionError> {
    if let Some(premise) = &request.postgres_deployment {
        verify_postgres_deployment(request)?;
        return Ok(Some(PostgresPremise::Postgres(premise.clone())));
    }
    verify_postgres_adbc_deployment(request)?;
    Ok(request
        .postgres_adbc_deployment
        .clone()
        .map(PostgresPremise::Adbc))
}

/// py: `_project/project_execution.py:214`
#[derive(Debug)]
pub struct PostgresADBCDeploymentPremise {
    pub access: std::sync::Arc<crate::_project::project_execution::PostgresAccess>,
    /// The statement's sources, then those that only other statements of the attempt read.
    pub sources: Vec<Arc<BoundSource>>,
    pub schemas: Vec<String>,
    pub route: String,
    pub basis: String,
    /// How the statement's premises are verified as it opens.
    pub verify: Verify,
}
impl PartialEq for PostgresADBCDeploymentPremise {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for PostgresADBCDeploymentPremise {}
impl std::hash::Hash for PostgresADBCDeploymentPremise {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_execution.py:228` (see `postgres_deployment_state`)
pub fn postgres_adbc_deployment_state(
    premise: Option<&Arc<PostgresADBCDeploymentPremise>>,
) -> Option<Arc<PostgresADBCDeploymentPremise>> {
    premise.cloned()
}

/// py: `_project/project_execution.py:243`
pub fn verify_postgres_adbc_deployment(request: &ExecutionRequest) -> Result<(), ExecutionError> {
    if request.postgres_deployment.is_some() {
        return verify_postgres_deployment(request);
    }
    let premise = &request.postgres_adbc_deployment;
    if request.route != "postgres_adbc" {
        if premise.is_some() {
            return Err(ExecutionError::new(
                "POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE",
            ));
        }
        return Ok(());
    }
    let Some(premise) = premise else {
        return Err(ExecutionError::new(
            "POSTGRES_ADBC_DEPLOYMENT_PREMISE_REQUIRED",
        ));
    };
    let sources = artifact_sources(&request.artifact);
    let valid = postgres_access(request).is_some_and(|a| Arc::ptr_eq(&premise.access, a))
        && premise.route == "postgres_adbc"
        && premise.basis == "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE"
        && premise_scope(&premise.sources, sources, &premise.schemas)
        && !premise.schemas.iter().any(|s| postgres_system_schema(s))
        // A statement with no relation root is qualified by its session context
        // alone; its premise must still name the catalog its CASTs resolve in.
        && (!sources.is_empty() || premise.schemas.iter().any(|s| s == "pg_catalog"));
    if !valid {
        return Err(ExecutionError::new(
            "POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE",
        ));
    }
    Ok(())
}

/// py: `_project/project_execution.py:280` (see `postgres_deployment_state`)
pub fn deployment_state(
    premise: Option<&Arc<MySQLDeploymentPremise>>,
) -> Option<Arc<MySQLDeploymentPremise>> {
    premise.cloned()
}

/// py: `_project/project_execution.py:288`
pub fn verify_deployment(request: &ExecutionRequest, required: bool) -> Result<(), ExecutionError> {
    let Some(premise) = &request.mysql_deployment else {
        if required {
            return Err(ExecutionError::new("MYSQL_DEPLOYMENT_PREMISE_REQUIRED"));
        }
        return Ok(());
    };
    let sources = artifact_sources(&request.artifact);
    let access = match &request.access {
        crate::py::PostgresAccessOrMySQLAccess::MySQLAccess(a) => Some(a),
        crate::py::PostgresAccessOrMySQLAccess::PostgresAccess(_) => None,
    };
    let valid = access.is_some_and(|a| Arc::ptr_eq(&premise.access, a))
        && premise_scope(&premise.sources, sources, &premise.schemas)
        && premise.basis == "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE"
        && !premise.schemas.iter().any(|s| {
            ["mysql", "sys", "information_schema", "performance_schema"].contains(&s.as_str())
        });
    if !valid {
        return Err(ExecutionError::new("MYSQL_DEPLOYMENT_PREMISE_SCOPE"));
    }
    Ok(())
}

/// py: `_project/project_execution.py:318`
#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub struct ExecutionLimits {
    pub batch_rows: i64,
    pub batch_bytes: i64,
    pub max_rows: i64,
    pub max_bytes: i64,
    pub seconds: f64,
    /// Whether a `mysql_rows` attempt may run its statement once more ([`SECOND_RUN`]).
    pub second_run: bool,
}
impl Default for ExecutionLimits {
    fn default() -> Self {
        Self {
            batch_rows: 256,
            batch_bytes: 1024 * 1024,
            max_rows: 1_048_576,
            max_bytes: 64 * 1024 * 1024,
            seconds: 20.0,
            second_run: true,
        }
    }
}

/// py: `_project/project_execution.py:327`
pub struct ExecutionRequest {
    pub artifact: crate::py::EmissionArtifactOrCompiledEmissionArtifact,
    /// `None` only in `verify_unbound_request`'s request, which reads none (`contract()`).
    pub contract: Option<Arc<PiettoResultContract>>,
    pub access: crate::py::PostgresAccessOrMySQLAccess,
    pub limits: std::sync::Arc<crate::_project::project_execution::ExecutionLimits>,
    pub isolation: String,
    pub source_requirement: Option<
        std::sync::Arc<crate::_project::project_execution_source::RetainedSourceRequirement>,
    >,
    pub binding: Option<Arc<ExecutionBinding>>,
    pub projection: Option<Arc<ExecutionProjection>>,
    pub output: Option<Arc<GeneralOutput>>,
    pub mysql_deployment:
        Option<std::sync::Arc<crate::_project::project_execution::MySQLDeploymentPremise>>,
    pub route: String,
    pub postgres_adbc_deployment:
        Option<std::sync::Arc<crate::_project::project_execution::PostgresADBCDeploymentPremise>>,
    pub postgres_deployment:
        Option<std::sync::Arc<crate::_project::project_execution::PostgresDeploymentPremise>>,
    /// Its structure passed the complete check (without a guard).
    pub proven: Proven,
}
impl ExecutionRequest {
    /// The result contract of a prepared request (every request but `verify_unbound_request`'s).
    pub fn contract(&self) -> &Arc<PiettoResultContract> {
        self.contract
            .as_ref()
            .expect("a prepared request has a contract")
    }
}
impl PartialEq for ExecutionRequest {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ExecutionRequest {}
impl std::hash::Hash for ExecutionRequest {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// A results function's exception as raised (`ResultError`, `ScalarMeaningError`, or the
/// upstream class unchanged).
pub fn results_raised(error: Raise) -> Raised {
    match error {
        Raise::Result(error) => Raised {
            column: error.column,
            ..Raised::new("ResultError", &error.category)
        },
        Raise::Meaning(error) => Raised::new("ScalarMeaningError", &error.category),
        Raise::Other(raised) => raised,
    }
}

impl From<ExecutionError> for Raised {
    fn from(error: ExecutionError) -> Self {
        Raised::new("ExecutionError", &error.0)
    }
}

/// py: `_project/project_execution.py:349`
pub fn verify_execution_request(request: &ExecutionRequest) -> Result<(), Raised> {
    (request.proven).once("project_execution._verify_execution_structure", || {
        _verify_execution_structure(request, None)
    })
}

/// py: `_project/project_execution.py:353`
pub fn _verify_execution_structure(
    request: &ExecutionRequest,
    guarded: Option<&Arc<GuardedPreparation>>,
) -> Result<(), Raised> {
    use crate::py::PendingGuardScopeOrCompiledPendingGuardScope as Scope;
    use pietto_emit::_project::project_sql_emission_inspection::{
        InspectionRequest, inspect_project_sql_emission,
    };
    let artifact = &request.artifact;
    let allowed = match artifact {
        Artifact::EmissionArtifact(a) => a.base().is_some(),
        Artifact::CompiledEmissionArtifact(_) => true,
        Artifact::GuardedArtifact(a) => guarded.is_some_and(|g| {
            matches!(&g.scope, Scope::PendingGuardScope(s) if Arc::ptr_eq(s, &a.guard_scope))
        }),
        Artifact::CompiledGuardedArtifact(a) => guarded.is_some_and(|g| {
            matches!(&g.scope, Scope::CompiledPendingGuardScope(s) if Arc::ptr_eq(s, &a.guard_scope))
        }),
    };
    if !allowed {
        return Err(ExecutionError::new("EXECUTION_REQUEST").into());
    }
    let held = artifact.held();
    match guarded {
        None => {
            let held = held.clone();
            let view_request = match artifact.request() {
                R::PreparedEmission(r) => InspectionRequest::Project(r),
                R::CompiledPreparedEmission(r) => InspectionRequest::Compiled(r),
            };
            inspect_project_sql_emission(
                &held,
                &view_request,
                &pietto_compiled::ports::CompiledEmissionCheckImpl,
            )
            .map_err(|message| {
                let class = if message.starts_with("KeyError") {
                    "KeyError"
                } else {
                    "ValueError"
                };
                Raised::new(class, &message)
            })?;
        }
        Some(guarded) => {
            crate::_project::project_guard_preparation::inspect_pending(guarded, artifact)?;
            let same = request.output.as_ref().is_some_and(|output| {
                output
                    .guarded
                    .as_ref()
                    .is_some_and(|g| std::ptr::addr_eq(Arc::as_ptr(g), Arc::as_ptr(guarded)))
            });
            if !same {
                return Err(ExecutionError::new("GUARD_EXECUTION_OUTPUT").into());
            }
        }
    }
    // `view.request` is the artifact's own request on both inspection paths.
    let family = match &request.access {
        crate::py::PostgresAccessOrMySQLAccess::MySQLAccess(_) => "mysql",
        crate::py::PostgresAccessOrMySQLAccess::PostgresAccess(_) => "postgres",
    };
    let fields = artifact.fields();
    match fields {
        ArtifactFields::Compiled(_) => {
            let routes: &[&str] = if family == "postgres" {
                &["postgres_rows", "postgres_adbc"]
            } else {
                &["mysql_rows"]
            };
            if !routes.contains(&request.route.as_str()) {
                return Err(ExecutionError::new("COMPILED_FRESH_PROFILE_REQUIRED").into());
            }
            if request.binding.is_none() || request.output.is_none() {
                return Err(ExecutionError::new("COMPILED_BINDING_REQUIRED").into());
            }
            _verify_compiled_premise(request)?;
        }
        ArtifactFields::Project(a) => {
            if request.postgres_deployment.is_some()
                || !["", "postgres_adbc"].contains(&request.route.as_str())
                || (request.route == "postgres_adbc" && family != "postgres")
            {
                return Err(ExecutionError::new("EXECUTION_TARGET").into());
            }
            verify_postgres_adbc_deployment(request)?;
            if !a.request.plan()?.parameters.is_empty() {
                // A header-parameter template has no live binding yet; refuse it before any
                // route opens a connection.
                return Err(ExecutionError::new("EXECUTION_PRODUCER_NOT_DELIVERED").into());
            }
        }
    }
    if fields.family() != family {
        return Err(ExecutionError::new("EXECUTION_TARGET").into());
    }
    let (ast, checked) = match fields {
        ArtifactFields::Project(a) => (
            a.arena.clone(),
            Verification::ProjectSQLPlanVerification(a.request.verification.clone()),
        ),
        ArtifactFields::Compiled(a) => (
            Arc::new(pietto_ast::ast_nodes::Ast::default()),
            Verification::CompiledSQLPlanVerification(a.request.verification.clone()),
        ),
    };
    verify_result_contract(&ast, request.contract(), &checked).map_err(results_raised)?;
    crate::_project::project_execution_nested::admit_nested_shape(request.contract())?;
    // Inspect the entire verified inventory before restricting the S03 producer shape. No
    // winning obligation or hidden/filter-based exemption is allowed.
    let obligated = match fields {
        ArtifactFields::Project(a) => (a.request.plan()?.single_matches.iter())
            .any(|item| item.downstream_enforcement_required),
        ArtifactFields::Compiled(a) => (a.request.plan().single_matches.iter())
            .any(|item| item.downstream_enforcement_required),
    };
    if guarded.is_none() && obligated {
        return Err(ExecutionError::new("UNFULFILLED_RUNTIME_OBLIGATION").into());
    }
    if let Some(binding) = &request.binding {
        crate::_project::project_execution_binding_verification::verify_binding(binding)?;
        if !binding.artifact.same(artifact) {
            return Err(ExecutionError::new("EXECUTION_BINDING_ROOT").into());
        }
    } else if request.projection.is_some() {
        return Err(ExecutionError::new("EXECUTION_BINDING_ROOT").into());
    }
    let projection = request.projection.clone().map(|p| p as Upward);
    let columns = pietto_results::_project::project_result_binding::_columns(
        request.contract(),
        &held,
        projection.as_ref(),
        request.output.as_ref(),
    )
    .map_err(results_raised)?;
    if let Some(output) = &request.output {
        // _columns already verified the complete output and its exact roots.
        let same = match (&output.binding, &request.binding) {
            (None, None) => true,
            (Some(a), Some(b)) => std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b)),
            _ => false,
        };
        if !same {
            return Err(ExecutionError::new("EXECUTION_BINDING_ROOT").into());
        }
    } else {
        let delivered = columns.iter().all(|c| {
            c.source_field().is_some_and(|source| {
                pietto_emit::_project::project_sql_emission_rows::field_realization(source)
                    .is_some_and(|value| value.tag == "Int")
            })
        });
        if !delivered {
            return Err(ExecutionError::new("EXECUTION_REALIZATION_NOT_DELIVERED").into());
        }
    }
    if request.output.is_none()
        && request.binding.is_none()
        && (!fields.parameter_uses().is_empty() || fields.fixed_values_len() != 0)
    {
        // The existing lawful producer path is field-only. Nonempty native literal uses
        // currently require an unsupported producer shape, not SQL interpolation or a
        // speculative S04 rebinding implementation.
        return Err(ExecutionError::new("EXECUTION_PRODUCER_NOT_DELIVERED").into());
    }
    _verify_caller_inputs(request)?;
    crate::_project::project_execution_source::verify_requirement(
        request.source_requirement.as_ref(),
        fields.sources(),
        family,
    )
    .map_err(|error| Raised::new("SourceAdmissionError", &error.0))?;
    Ok(())
}

/// After compiled-plan verification a closed VALUES query is the only
/// MySQL plan that may qualify with no physical inputs.
pub(super) fn mysql_values_only(request: &ExecutionRequest) -> bool {
    let ArtifactFields::Compiled(artifact) = request.artifact.fields() else {
        return false;
    };
    let plan = &artifact.request;
    if request.route != "mysql_rows"
        || plan.family != "mysql"
        || !plan.sources.is_empty()
        || request.source_requirement.is_some()
    {
        return false;
    }
    let mut values = false;
    for address in plan.verification.completed.root.records.keys() {
        match address.kind.as_str() {
            "values" => values = true,
            "source" | "table_function" => return false,
            _ => {}
        }
    }
    values
}

/// py: `_project/project_execution.py:458`
/// The route's own deployment premise of a compiled request.
pub fn _verify_compiled_premise(request: &ExecutionRequest) -> Result<(), ExecutionError> {
    crate::_project::project_execution_nested::admit_collection_route(request)?;
    match &request.access {
        crate::py::PostgresAccessOrMySQLAccess::MySQLAccess(_) => {
            if request.postgres_deployment.is_some() || request.postgres_adbc_deployment.is_some() {
                return Err(ExecutionError::new("MYSQL_DEPLOYMENT_PREMISE_SCOPE"));
            }
            let ArtifactFields::Compiled(a) = request.artifact.fields() else {
                unreachable!("a compiled request")
            };
            let root = &a.request.verification.completed.root;
            if root
                .records
                .keys()
                .any(|address| address.kind == "table_function")
            {
                // D70.05: generate_series is PostgreSQL only, joined or not.
                return Err(ExecutionError::new("MYSQL_TABLE_FUNCTION_ROUTE"));
            }
            if a.request.sources.is_empty() && !mysql_values_only(request) {
                return Err(ExecutionError::new("MYSQL_ZERO_SOURCE_ROUTE"));
            }
            verify_deployment(request, true)
        }
        _ if request.route == "postgres_adbc" => verify_postgres_adbc_deployment(request),
        _ => verify_postgres_deployment(request),
    }
}

/// py: `_project/project_execution.py:484`
/// Access, isolation and limits: the request's caller-given values.
pub fn _verify_caller_inputs(request: &ExecutionRequest) -> Result<(), ExecutionError> {
    let bad = |v: &str| v.is_empty() || v.contains('\0');
    let loopback = |host: &str| host == "127.0.0.1" || host == "::1";
    let (host, port, database, user, password) = match &request.access {
        crate::py::PostgresAccessOrMySQLAccess::PostgresAccess(a) => {
            (&a.host, a.port, &a.database, &a.user, &a.password)
        }
        crate::py::PostgresAccessOrMySQLAccess::MySQLAccess(a) => {
            (&a.host, a.port, &a.database, &a.user, &a.password)
        }
    };
    if [host, database, user, password].iter().any(|v| bad(v)) || !(1..=65535).contains(&port) {
        return Err(ExecutionError::new("EXECUTION_ACCESS"));
    }
    let profile = match &request.access {
        crate::py::PostgresAccessOrMySQLAccess::PostgresAccess(a) => {
            ["require", "disable"].contains(&a.sslmode.as_str())
                // libpq reads sslrootcert "system" as the system's default CAs,
                // and a CA verifies nothing without TLS.
                && a.ca_file.as_ref().is_none_or(|ca| {
                    !ca.is_empty() && ca != "system" && !ca.contains('\0') && a.sslmode == "require"
                })
                && !(a.sslmode == "disable" && !loopback(&a.host))
                // libpq reads a leading "/" (a socket directory) or "@" (an abstract
                // socket) as a Unix-domain socket, which bypasses TLS and may use peer
                // authentication, and a comma as a list of hosts.
                && !a.host.starts_with(['/', '@'])
                && !a.host.contains(',')
        }
        crate::py::PostgresAccessOrMySQLAccess::MySQLAccess(a) => {
            ![&a.ca_file, &a.account, &a.roles].iter().any(|v| bad(v))
                && (a.verify_identity || (a.loopback_tls_exception && loopback(&a.host)))
                && a.transaction_observation == "performance_schema_own_transaction"
        }
    };
    if !profile {
        return Err(ExecutionError::new("EXECUTION_ACCESS_PROFILE"));
    }
    if request.isolation != "stable" && request.isolation != "serializable" {
        return Err(ExecutionError::new("EXECUTION_ISOLATION"));
    }
    verify_deployment(request, false)?;
    verify_execution_limits(&request.limits)
}

/// The most that `batch_bytes` can be.
pub const MAX_BATCH_BYTES: i64 = 8 * 1024 * 1024;

/// `threading.TIMEOUT_MAX` on CPython 3.13 (64-bit Linux).
pub const TIMEOUT_MAX: f64 = 9_223_372_036.0;

/// py: `_project/project_execution.py:537`
pub fn verify_execution_limits(limits: &ExecutionLimits) -> Result<(), ExecutionError> {
    let counts = [
        limits.batch_rows,
        limits.batch_bytes,
        limits.max_rows,
        limits.max_bytes,
    ];
    if counts.iter().any(|&v| v <= 0)
        || limits.batch_rows > 4096
        || limits.batch_bytes > MAX_BATCH_BYTES
        || !limits.seconds.is_finite()
        || limits.seconds <= 0.0
        || limits.seconds > TIMEOUT_MAX
    {
        return Err(ExecutionError::new("EXECUTION_LIMITS"));
    }
    Ok(())
}

/// py: `_project/project_execution.py:560`
pub fn prepare_execution(
    artifact: &Artifact,
    access: crate::py::PostgresAccessOrMySQLAccess,
    limits: Arc<ExecutionLimits>,
    isolation: &str,
    source_requirement: Option<Arc<RetainedSourceRequirement>>,
    binding: Option<Arc<ExecutionBinding>>,
    output: Option<Arc<GeneralOutput>>,
    mysql_deployment: Option<Arc<MySQLDeploymentPremise>>,
    route: &str,
    postgres_adbc_deployment: Option<Arc<PostgresADBCDeploymentPremise>>,
    postgres_deployment: Option<Arc<PostgresDeploymentPremise>>,
) -> Result<Arc<ExecutionRequest>, Raised> {
    use pietto_results::_project::project_result_contract::build_result_contract;
    let exact = match artifact {
        Artifact::EmissionArtifact(a) => a.base().is_some(),
        Artifact::CompiledEmissionArtifact(_) => true,
        _ => false,
    };
    if !exact {
        return Err(ExecutionError::new("EXECUTION_ARTIFACT").into());
    }
    let held = artifact.held();
    let mysql = matches!(
        access,
        crate::py::PostgresAccessOrMySQLAccess::MySQLAccess(_)
    );
    let output = match output {
        None if mysql || route == "postgres_adbc" => Some(
            pietto_results::_project::project_result_output::prepare_output(
                &held,
                binding.clone().map(|b| b as Upward),
            )
            .map_err(results_raised)?,
        ),
        output => output,
    };
    let contract = match (&output, artifact.fields()) {
        (Some(output), _) => output.contract.clone(),
        (None, ArtifactFields::Project(a)) => build_result_contract(
            &a.arena,
            &Verification::ProjectSQLPlanVerification(a.request.verification.clone()),
            a.request.scalar_meaning.as_ref(),
        )
        .map_err(results_raised)?,
        (None, ArtifactFields::Compiled(a)) => build_result_contract(
            &pietto_ast::ast_nodes::Ast::default(),
            &Verification::CompiledSQLPlanVerification(a.request.verification.clone()),
            a.request.scalar_meaning.as_ref(),
        )
        .map_err(results_raised)?,
    };
    let projection = match (&binding, &output, artifact.fields()) {
        (Some(_), None, ArtifactFields::Project(a))
            if matches!(
                a.ast,
                pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLRowQuery(_)
            ) =>
        {
            Some(
                crate::_project::project_execution_projection::prepare_projection(artifact)
                    .map_err(results_raised)?,
            )
        }
        _ => None,
    };
    let request = Arc::new(ExecutionRequest {
        artifact: artifact.clone(),
        contract: Some(contract),
        access,
        limits,
        isolation: isolation.to_owned(),
        source_requirement,
        binding,
        projection,
        output,
        mysql_deployment,
        route: route.to_owned(),
        postgres_adbc_deployment,
        postgres_deployment,
        proven: Default::default(),
    });
    verify_execution_request(&request)?;
    Ok(request)
}

/// py: `_project/project_execution.py:614`
/// `prepare_execution(binding.artifact, access, binding=binding, **options)` after the binding's
/// own check; `options` are `prepare_execution`'s other keywords (its `binding` is this one).
pub fn prepare_bound_execution(
    binding: &Arc<ExecutionBinding>,
    access: crate::py::PostgresAccessOrMySQLAccess,
    limits: Arc<ExecutionLimits>,
    isolation: &str,
    source_requirement: Option<Arc<RetainedSourceRequirement>>,
    output: Option<Arc<GeneralOutput>>,
    mysql_deployment: Option<Arc<MySQLDeploymentPremise>>,
    route: &str,
    postgres_adbc_deployment: Option<Arc<PostgresADBCDeploymentPremise>>,
    postgres_deployment: Option<Arc<PostgresDeploymentPremise>>,
) -> Result<Arc<ExecutionRequest>, Raised> {
    crate::_project::project_execution_binding_verification::verify_binding(binding)?;
    prepare_execution(
        &binding.artifact,
        access,
        limits,
        isolation,
        source_requirement,
        Some(binding.clone()),
        output,
        mysql_deployment,
        route,
        postgres_adbc_deployment,
        postgres_deployment,
    )
}

/// py: `_project/project_execution.py:621`
pub fn execution_arguments(request: &ExecutionRequest) -> Result<Vec<PyValue>, Raised> {
    verify_execution_request(request)?;
    if let Some(binding) = &request.binding {
        return Ok(binding.arguments.clone());
    }
    if request.output.is_some() {
        return crate::_project::project_execution_binding_verification::artifact_arguments(
            &request.artifact,
        );
    }
    Ok(Vec::new())
}

/// py: `_project/project_execution.py:634`
/// The request's captured parts: each held object's identity, the binding's own state, and the
/// caller's access, limits, isolation, route and premises (Rust fields are immutable, so a
/// state equals its recomputation unless a holder was rebuilt around other parts).
pub fn request_state(request: &ExecutionRequest) -> State {
    use crate::_project::project_execution_binding_verification::{artifact_addr, binding_state};
    fn addr<T: ?Sized>(value: Option<&Arc<T>>) -> usize {
        value.map_or(0, |value| Arc::as_ptr(value) as *const () as usize)
    }
    let mut state = request
        .binding
        .as_deref()
        .map(binding_state)
        .unwrap_or_default();
    let fields = request.artifact.fields();
    let access = match &request.access {
        crate::py::PostgresAccessOrMySQLAccess::PostgresAccess(a) => {
            (addr(Some(a)), format!("{a:?}"))
        }
        crate::py::PostgresAccessOrMySQLAccess::MySQLAccess(a) => (addr(Some(a)), format!("{a:?}")),
    };
    let artifact_request = match fields {
        ArtifactFields::Project(a) => addr(Some(&a.request)),
        ArtifactFields::Compiled(a) => addr(Some(&a.request)),
    };
    state.identities.extend([
        addr(request.binding.as_ref()),
        addr(request.projection.as_ref()),
        addr(request.output.as_ref()),
        artifact_addr(&request.artifact),
        artifact_request,
        addr(Some(fields.rendered())),
        addr(request.contract.as_ref()),
        access.0,
        addr(Some(&request.limits)),
        addr(request.mysql_deployment.as_ref()),
        addr(request.postgres_adbc_deployment.as_ref()),
        addr(request.postgres_deployment.as_ref()),
        addr(request.source_requirement.as_ref()),
    ]);
    state.texts.extend([
        access.1,
        format!("{:?}", request.limits),
        request.isolation.clone(),
        request.route.clone(),
        format!(
            "{:?}",
            crate::_project::project_execution_source::requirement_state(
                request.source_requirement.as_ref()
            )
            .map(|state| state.2)
        ),
    ]);
    state
}

/// py: `_project/project_execution.py:682`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ExecutionFailure {
    MySQLFailure(std::sync::Arc<crate::_project::project_execution_mysql_native::MySQLFailure>),
    ExecutionFailureBase(std::sync::Arc<ExecutionFailureBase>),
}
impl ExecutionFailure {
    /// The record's `detail`.
    #[must_use]
    pub fn detail(&self) -> Option<&'static str> {
        match self {
            Self::MySQLFailure(f) => f.detail,
            Self::ExecutionFailureBase(f) => f.detail,
        }
    }
}
/// The base class's own instances.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExecutionFailureBase {
    pub phase: String,
    pub kind: String,
    pub sqlstate: Option<String>,
    /// `EXECUTION_RESOURCE_LIMIT` for a read past `max_rows` or `max_bytes`, the budget's refusal
    /// (PIE-R3004) in any phase; no other failure has a word here.
    pub detail: Option<&'static str>,
}

/// The word in [`ExecutionOutcome::notes`] of a `mysql_rows` attempt that ran its statement a second
/// time, with `big_tables` on: its rows are those of the moment of that run.
pub const SECOND_RUN: &str = "second_run_with_big_tables";

/// py: `_project/project_execution.py:689`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExecutionOutcome {
    pub attempt: String,
    pub source: String,
    pub transaction: String,
    pub delivery: String,
    pub cleanup: String,
    pub rows: i64,
    pub batches: i64,
    pub bytes: i64,
    pub primary: Option<crate::_project::project_execution::ExecutionFailure>,
    pub cleanup_failures: Vec<crate::_project::project_execution::ExecutionFailure>,
    pub cancel_requested: bool,
    pub cancel_sent: bool,
    pub cancel_observed: bool,
    /// What a reader of the rows should know of how the attempt went, a word for each.
    pub notes: Vec<&'static str>,
}

/// The request `prepare_compiled_execution` gives: plain, guarded or refined.
pub enum CompiledExecution {
    Plain(Arc<ExecutionRequest>),
    Guarded(Arc<crate::_project::project_guard_runtime::GuardedExecutionRequest>),
    Refined(Arc<crate::_project::project_refinement_enumeration::RefinedExecutionRequest>),
}

/// Test seam (feature `fault-seam`, as S09's): the deployment keywords each
/// `prepare_compiled_execution` call of this thread received, in call order (Python tests patch
/// `prepare_compiled_execution` to record its options).
#[cfg(feature = "fault-seam")]
pub mod prepared {
    use std::cell::RefCell;

    thread_local! {
        /// One entry per call: the names of the deployment premises it was given.
        pub static DEPLOYMENTS: RefCell<Vec<Vec<&'static str>>> = const { RefCell::new(Vec::new()) };
    }
}

/// py: `_project/project_execution.py:706`
/// One common three-route entry over a freshly bound resolved template. `supported` is the
/// composition root's `supported_compatibility()` (crate-dag 4.2 context value); Python's
/// `type(allow_guard_sql) is not bool` refusal is the parameter's type here.
///
/// # Errors
/// `compiled_output`'s, then `verify_execution_request`'s.
pub fn prepare_compiled_execution(
    binding: &Arc<ExecutionBinding>,
    access: crate::py::PostgresAccessOrMySQLAccess,
    route: &str,
    limits: Arc<ExecutionLimits>,
    isolation: &str,
    postgres_deployment: Option<Arc<PostgresDeploymentPremise>>,
    postgres_adbc_deployment: Option<Arc<PostgresADBCDeploymentPremise>>,
    mysql_deployment: Option<Arc<MySQLDeploymentPremise>>,
    allow_guard_sql: bool,
    supported: &[pietto_project_base::_project::project_compiled_schema::Value],
) -> Result<CompiledExecution, Raised> {
    #[cfg(feature = "fault-seam")]
    prepared::DEPLOYMENTS.with(|seen| {
        let given = [
            ("postgres_deployment", postgres_deployment.is_some()),
            (
                "postgres_adbc_deployment",
                postgres_adbc_deployment.is_some(),
            ),
            ("mysql_deployment", mysql_deployment.is_some()),
        ];
        let names = given.iter().filter(|(_, g)| *g).map(|(name, _)| *name);
        seen.borrow_mut().push(names.collect());
    });
    pietto_project_base::_project::project_verification_scope::entry(|| {
        let (output, refinement, program) = compiled_output(binding, supported)?;
        let request = Arc::new(ExecutionRequest {
            artifact: binding.artifact.clone(),
            contract: Some(output.contract.clone()),
            access,
            limits,
            isolation: isolation.to_owned(),
            source_requirement: None,
            binding: Some(binding.clone()),
            projection: None,
            output: Some(output),
            mysql_deployment,
            route: route.to_owned(),
            postgres_adbc_deployment,
            postgres_deployment,
            proven: Default::default(),
        });
        if let Some(program) = program {
            use crate::_project::project_guard_runtime::{
                GuardRequest, GuardedExecutionRequest, verify_guarded_execution,
            };
            let guarded = Arc::new(GuardedExecutionRequest {
                execution: request,
                program,
                allow_guard_sql,
                live_r2: None,
                proven: Default::default(),
            });
            verify_guarded_execution(&GuardRequest::Guarded(guarded.clone()))?;
            return Ok(CompiledExecution::Guarded(guarded));
        }
        if let Some(refinement) = refinement {
            use crate::_project::project_refinement_enumeration::{
                RefinedExecutionRequest, verify_refined_execution,
            };
            let refined = Arc::new(RefinedExecutionRequest {
                execution: request,
                refinement,
                live_r2: None,
                clock: None,
                proven: Default::default(),
            });
            verify_refined_execution(&refined, None)?;
            return Ok(CompiledExecution::Refined(refined));
        }
        verify_execution_request(&request)?;
        Ok(CompiledExecution::Plain(request))
    })
}

/// py: `_project/project_execution.py:757`
/// The checks of `prepare_compiled_execution` that read no bound value (premise, access,
/// isolation, limits), in its order, for a compiled template whose restated values have no
/// binding yet (recover).
///
/// # Errors
/// `_verify_compiled_premise`'s and `_verify_caller_inputs`' refusals.
pub fn verify_unbound_request(
    template: &crate::_project::project_execution_template::ExecutionTemplate,
    access: crate::py::PostgresAccessOrMySQLAccess,
    route: &str,
    limits: Arc<ExecutionLimits>,
    isolation: &str,
    postgres_deployment: Option<Arc<PostgresDeploymentPremise>>,
    postgres_adbc_deployment: Option<Arc<PostgresADBCDeploymentPremise>>,
    mysql_deployment: Option<Arc<MySQLDeploymentPremise>>,
) -> Result<(), Raised> {
    if !matches!(template.artifact.fields(), ArtifactFields::Compiled(_)) {
        return Err(Raised::new(
            "AttributeError",
            "'ProjectCompletedSemanticResult' object has no attribute 'root'",
        ));
    }
    // No result contract, as in Python: building one refuses a header parameter read as an
    // output (MEANING_OUTPUT), which only a binding may meet.
    let request = ExecutionRequest {
        artifact: template.artifact.clone(),
        contract: None,
        access,
        limits,
        isolation: isolation.to_owned(),
        source_requirement: None,
        binding: None,
        projection: None,
        output: None,
        mysql_deployment,
        route: route.to_owned(),
        postgres_adbc_deployment,
        postgres_deployment,
        proven: Default::default(),
    };
    _verify_compiled_premise(&request)?;
    _verify_caller_inputs(&request)?;
    Ok(())
}

/// py: `_project/project_execution.py:787`
/// Output, refinement and guard program of a fresh binding; no access or IO. `supported` as for
/// `prepare_compiled_execution`.
///
/// # Errors
/// `verify_binding`'s; `ExecutionError` COMPILED_EXECUTION_ROOT, COMPILED_COMPATIBILITY; the
/// guard program's and the output's refusals; a result wider than one batch.
pub fn compiled_output(
    binding: &Arc<ExecutionBinding>,
    supported: &[pietto_project_base::_project::project_compiled_schema::Value],
) -> Result<
    (
        Arc<GeneralOutput>,
        Option<Arc<crate::_project::project_refinement::RefinedQuery>>,
        Option<Arc<crate::_project::project_guard_program::GuardProgram>>,
    ),
    Raised,
> {
    use pietto_project_base::_project::project_compiled_schema::{Address, Value};
    use pietto_results::_project::project_arrow_result::{_dimensions, BatchLimits};
    use pietto_results::_project::project_result_output::Column;

    pietto_project_base::_project::project_verification_scope::entry(|| {
        crate::_project::project_execution_binding_verification::verify_binding(binding)?;
        let ArtifactFields::Compiled(artifact) = binding.artifact.fields() else {
            return Err(ExecutionError::new("COMPILED_EXECUTION_ROOT").into());
        };
        let root = &artifact.request.verification.completed.root;
        if root.description.compatibility != supported {
            return Err(ExecutionError::new("COMPILED_COMPATIBILITY").into());
        }
        let policy = (root.records.get(&Address::new("policy", 0)))
            .ok_or_else(|| Raised::new("KeyError", "Address(kind='policy', position=0)"))?;
        let refinement = policy
            .get("refinement")
            .map_err(crate::_project::project_execution_template::schema_raised)?;
        let refinement: Option<Arc<crate::_project::project_refinement::RefinedQuery>> =
            if *refinement != Value::None {
                Some(
                    crate::_project::project_refinement::prepare_compiled_refinement(
                        &binding.artifact,
                        Some(binding.clone()),
                        binding.guarded.as_ref(),
                    )?,
                )
            } else {
                None
            };
        let program = match &binding.guarded {
            Some(guarded) => Some(crate::_project::project_guard_program::prepare_program(
                guarded,
                Some(binding.clone()),
                refinement.clone(),
            )?),
            None => None,
        };
        let output = match (&program, &refinement) {
            (Some(program), _) => program.output.clone(),
            (None, Some(refinement)) => refinement.output.clone(),
            (None, None) => pietto_results::_project::project_result_output::prepare_output(
                &binding.artifact.held(),
                Some(binding.clone() as Upward),
            )
            .map_err(results_raised)?,
        };
        // Every batch carries all of these fields, a collected one's children included: a
        // result wider than one batch is refused before any I/O.
        let width = (output.columns.iter())
            .map(|c| match c {
                Column::Nested(nested) => 1 + nested.children.len() as i64,
                _ => 1,
            })
            .sum();
        _dimensions(width, 0, &BatchLimits::default()).map_err(results_raised)?;
        Ok((output, refinement, program))
    })
}

/// py: `_project/project_execution.py:840`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CompiledAttemptOutcome {
    pub binding_reference: String,
    pub route: String,
    pub structure: String,
    pub deployment_acceptance: String,
    pub source_qualification: String,
    pub transaction_opened: bool,
    pub guard_states: Vec<String>,
    pub source: String,
    pub transaction: String,
    pub delivery: String,
    pub cancel: (bool, bool, bool),
    pub cleanup: String,
    pub remote_source_use_end: String,
    pub premise_compliance: String,
    pub native_definition_lifetime_exclusion: String,
    pub local_durable_result: String,
    /// [`ExecutionOutcome::notes`].
    pub notes: Vec<&'static str>,
    pub row_security: Vec<RowSecurity>,
}

/// Whose rows an attempt saw of a relation whose rows depend on the role.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RowSecurity {
    /// A table with row security, or a view that tests `current_user` itself.
    pub relation: (String, String),
    /// The role of the connection.
    pub role: String,
    /// The role whose policies the server applies to the table: the connection's, or the owner of
    /// the view that reads the table. `None` for a view that tests `current_user`.
    pub policies_of: Option<String>,
    /// Whether the policies hold for that role, which may be allowed to bypass them.
    pub active: bool,
}

/// The route owner the compiled attempt facts read (`compiled_attempt_outcome`,
/// `compiled_closing_facts`, `verify_compiled_owner`): Python duck-types its three owner classes
/// (`PostgresExecution`, `PostgresADBCExecution`, `MySQLExecution`), each of which implements
/// this. An owner changes while it runs (another thread may cancel it), so every method returns
/// an owned snapshot of the attribute it names.
pub trait CompiledOwner {
    /// The owner class's own route (`{PostgresExecution: "postgres_rows", PostgresADBCExecution:
    /// "postgres_adbc", MySQLExecution: "mysql_rows"}[type(owner)]`).
    fn owner_route(&self) -> &'static str;
    /// `owner.request`.
    fn request(&self) -> Arc<ExecutionRequest>;
    /// `owner._captured`: `request_state(owner.request)` when the owner was built.
    fn captured(&self) -> State;
    /// `owner.outcome`.
    fn outcome(&self) -> ExecutionOutcome;
    /// `owner._qualification is not None`.
    fn qualified(&self) -> bool;
    /// Whose rows the attempt sees, once its sources are qualified; empty where no row depends on
    /// the role.
    fn row_security(&self) -> Vec<RowSecurity> {
        Vec::new()
    }
    /// `owner.context is not None`.
    fn context_open(&self) -> bool;
    /// `tuple(owner.guards.states)`, None when `owner.guards is None`.
    fn guard_states(&self) -> Option<Vec<String>>;
    /// `owner._closed is True`.
    fn closed(&self) -> bool;
    /// `owner._transaction` (`"OPEN"` while the attempt's transaction is open).
    fn transaction(&self) -> String;
    /// `owner.guarded_request`.
    fn guarded_request(
        &self,
    ) -> Option<Arc<crate::_project::project_guard_runtime::GuardedExecutionRequest>>;
    /// `owner.refined_request`.
    fn refined_request(
        &self,
    ) -> Option<Arc<crate::_project::project_refinement_enumeration::RefinedExecutionRequest>>;
    /// `owner.source_admissions`.
    fn source_admissions(
        &self,
    ) -> Option<Arc<crate::_project::project_execution_source::SourceAdmissions>>;
    /// The owner object itself, for the functions that read one route owner's own state
    /// (Python's `type(owner)` dispatch); None for any other implementor.
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        None
    }
}

/// py: `_project/project_execution.py:861`
/// The layered facts of one compiled attempt from its own checked owner (the owner's class is
/// the trait's implementor, so COMPILED_ATTEMPT_OWNER cannot arise).
///
/// # Errors
/// `ExecutionError` COMPILED_EXECUTION_ROOT, EXECUTION_REQUEST_CHANGED.
pub fn compiled_attempt_outcome(
    owner: &dyn CompiledOwner,
) -> Result<CompiledAttemptOutcome, Raised> {
    let request = owner.request();
    let (ArtifactFields::Compiled(_), Some(binding)) =
        (request.artifact.fields(), &request.binding)
    else {
        return Err(ExecutionError::new("COMPILED_EXECUTION_ROOT").into());
    };
    if request_state(&request) != owner.captured() {
        return Err(ExecutionError::new("EXECUTION_REQUEST_CHANGED").into());
    }
    let outcome = owner.outcome();
    let qualification = if owner.qualified() {
        "QUALIFIED"
    } else {
        "NOT_QUALIFIED"
    };
    Ok(CompiledAttemptOutcome {
        binding_reference: binding.instance_reference.clone(),
        route: request.route.clone(),
        structure: "ACCEPTED".to_owned(),
        deployment_acceptance: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
        source_qualification: qualification.to_owned(),
        transaction_opened: owner.context_open(),
        guard_states: owner.guard_states().unwrap_or_default(),
        source: outcome.source.clone(),
        remote_source_use_end: remote_source_use_end(&outcome.transaction).to_owned(),
        transaction: outcome.transaction,
        delivery: outcome.delivery,
        cancel: (
            outcome.cancel_requested,
            outcome.cancel_sent,
            outcome.cancel_observed,
        ),
        cleanup: outcome.cleanup,
        premise_compliance: "NOT_INDEPENDENTLY_VERIFIED".to_owned(),
        native_definition_lifetime_exclusion: "NOT_DEMONSTRATED".to_owned(),
        local_durable_result: "NOT_IMPLEMENTED".to_owned(),
        notes: outcome.notes,
        row_security: owner.row_security(),
    })
}

/// py: `_project/project_execution.py:896`
/// Remote source use is known to have ended only when the server acknowledged COMMIT or
/// ROLLBACK; every other state, a never-opened attempt included, leaves it unconfirmed.
#[must_use]
pub fn remote_source_use_end(transaction: &str) -> &'static str {
    if matches!(transaction, "COMMIT_ACK" | "ROLLBACK_ACK") {
        return "TRANSACTION_ACK";
    }
    "REMOTE_QUIESCENCE_UNCONFIRMED"
}

/// py: `_project/project_execution.py:906`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CompiledClosingFacts {
    pub closed: bool,
    pub rows: i64,
    pub failure: Option<(String, String)>,
    pub cleanup: Vec<(String, String)>,
}

/// py: `_project/project_execution.py:915`
/// The same checked owner as `compiled_attempt_outcome`: its own closed state, checked delivered
/// rows and the phase/kind of its primary and cleanup failures.
///
/// # Errors
/// `compiled_attempt_outcome`'s.
pub fn compiled_closing_facts(owner: &dyn CompiledOwner) -> Result<CompiledClosingFacts, Raised> {
    compiled_attempt_outcome(owner)?;
    let outcome = owner.outcome();
    let phase_kind = |failure: &ExecutionFailure| match failure {
        ExecutionFailure::MySQLFailure(f) => (f.phase.clone(), f.kind.clone()),
        ExecutionFailure::ExecutionFailureBase(f) => (f.phase.clone(), f.kind.clone()),
    };
    Ok(CompiledClosingFacts {
        closed: owner.closed(),
        rows: outcome.rows,
        failure: outcome.primary.as_ref().map(phase_kind),
        cleanup: outcome.cleanup_failures.iter().map(phase_kind).collect(),
    })
}

/// py: `_project/project_execution.py:929`
/// The real route must carry every mode required by this compiled template.
///
/// # Errors
/// `ExecutionError` COMPILED_EXECUTION_ROUTE, COMPILED_GUARD_MODE_REQUIRED,
/// COMPILED_REFINEMENT_MODE_REQUIRED; a missing policy record or field;
/// `verify_refined_execution`'s.
pub fn verify_compiled_owner(owner: &dyn CompiledOwner) -> Result<(), Raised> {
    use crate::_project::project_execution_template::schema_raised;
    use pietto_project_base::_project::project_compiled_schema::{Address, Value};
    let request = owner.request();
    let ArtifactFields::Compiled(artifact) = request.artifact.fields() else {
        return Ok(());
    };
    if request.route != owner.owner_route() {
        return Err(ExecutionError::new("COMPILED_EXECUTION_ROUTE").into());
    }
    let root = &artifact.request.verification.completed.root;
    let policy = (root.records.get(&Address::new("policy", 0)))
        .ok_or_else(|| Raised::new("KeyError", "Address(kind='policy', position=0)"))?;
    let guarded_request = owner.guarded_request();
    // Python's `is not`: only the bool singleton equal to the mode passes.
    if *policy.get("guarded").map_err(schema_raised)? != Value::Bool(guarded_request.is_some()) {
        return Err(ExecutionError::new("COMPILED_GUARD_MODE_REQUIRED").into());
    }
    let policy_refinement = *policy.get("refinement").map_err(schema_raised)? != Value::None;
    let refined = owner.refined_request();
    let live_r2 = refined.as_ref().is_some_and(|r| r.live_r2.is_some());
    if (policy_refinement && (refined.is_none() || live_r2))
        || (!policy_refinement && refined.is_some() && !live_r2)
    {
        return Err(ExecutionError::new("COMPILED_REFINEMENT_MODE_REQUIRED").into());
    }
    if let Some(refined) = &refined {
        crate::_project::project_refinement_enumeration::verify_refined_execution(
            refined,
            guarded_request.as_ref(),
        )?;
    }
    Ok(())
}

/// py: `_project/project_execution.py:970`
pub const _FRESH_CONTEXT: &[(&str, &[i64])] = &[
    ("postgres_rows", &[6, 7, 16, 17, 18]),
    ("postgres_adbc", &[6, 7, 16, 17, 18]),
    ("mysql_rows", &[3]),
];

/// A carrier value as `json.dumps` writes it; Python's dumps raises `TypeError` for the rest.
fn description_value(value: &PyValue) -> Result<Json, Raised> {
    Ok(match value {
        PyValue::None => Json::Null,
        PyValue::Bool(b) => Json::Bool(*b),
        PyValue::Int(n) => Json::Int(n.clone()),
        PyValue::Float(f) => Json::Float(*f),
        PyValue::Str(s) => Json::Str(s.clone()),
        other => {
            let name = match other {
                PyValue::Decimal(_) => "Decimal",
                PyValue::Date(_) => "date",
                PyValue::Datetime(_) => "datetime",
                PyValue::Uuid(_) => "UUID",
                _ => "object",
            };
            return Err(Raised::new(
                "TypeError",
                &format!("Object of type {name} is not JSON serializable"),
            ));
        }
    })
}

fn description_values(values: &[PyValue]) -> Result<Json, Raised> {
    Ok(Json::Array(
        values
            .iter()
            .map(description_value)
            .collect::<Result<_, _>>()?,
    ))
}

fn description_rows(rows: &[Vec<PyValue>]) -> Result<Json, Raised> {
    Ok(Json::Array(
        rows.iter()
            .map(|r| description_values(r))
            .collect::<Result<_, _>>()?,
    ))
}

fn description_text(text: &str) -> Json {
    Json::Str(pyvalue::PyStr::from(text))
}

fn description_int(value: Option<i64>) -> Json {
    value.map_or(Json::Null, |v| Json::Int(pyvalue::PyInt::from(v)))
}

/// py: `_project/project_execution.py:1029`
/// The description's context row: the owner's initial context without its route's fresh
/// fields (`_FRESH_CONTEXT`); no context raises Python's `TypeError`.
///
/// # Errors
/// That `TypeError`, and the one `json.dumps` raises for a value it cannot write.
pub fn _description_context(
    route: &str,
    context: Option<&[pietto_drivers::Value]>,
) -> Result<Vec<Json>, Raised> {
    use crate::_project::project_execution_postgres::catalog_value;
    let fresh: &[i64] = (_FRESH_CONTEXT.iter())
        .find(|(r, _)| *r == route)
        .map_or(&[], |(_, f)| f);
    let context =
        context.ok_or_else(|| Raised::new("TypeError", "'NoneType' object is not iterable"))?;
    (context.iter().enumerate())
        .filter(|(i, _)| !fresh.contains(&(*i as i64)))
        .map(|(_, v)| description_value(&catalog_value(v)))
        .collect()
}

/// py: `_project/project_execution.py:977`
/// Stable source/environment observations of an open, qualified refined attempt.
///
/// It copies only this owner's own checked qualification and admissions; no query,
/// session/transaction identity or live object. It is a description to compare with a later
/// fresh attempt, never source authority. Python returns a tuple its one caller (jobs'
/// `describe`) dumps as JSON; this returns that JSON value (tuples are arrays).
///
/// # Errors
/// `COMPILED_ATTEMPT_OWNER` (an owner with no branch here, as Python's `verify_compiled_owner`
/// refuses a foreign class), `verify_compiled_owner`'s, `COMPILED_SOURCE_DESCRIPTION`,
/// the qualification's and admissions' `verify`, `source_read_columns`', and the `TypeError`
/// Python's `json.dumps` raises for a value it cannot write.
pub fn compiled_source_description(owner: &dyn CompiledOwner) -> Result<Json, OwnerError> {
    use crate::_project::project_execution_postgres::PostgresExecution;
    use crate::_project::project_execution_reader::NativeMeta;
    use crate::_project::project_execution_source::TokenType;
    use pietto_results::_project::project_result_output::source_read_columns;

    use crate::_project::project_execution_mysql::MySQLExecution;
    use crate::_project::project_execution_postgres_adbc::PostgresADBCExecution;
    use crate::_project::project_execution_source::LiveConnection;

    let any = owner.as_any();
    let pg = any.and_then(|o| o.downcast_ref::<PostgresExecution>());
    let adbc = any.and_then(|o| o.downcast_ref::<PostgresADBCExecution>());
    let my = any.and_then(|o| o.downcast_ref::<MySQLExecution>());
    if pg.is_none() && adbc.is_none() && my.is_none() {
        return Err(ExecutionError::new("COMPILED_ATTEMPT_OWNER").into());
    }
    verify_compiled_owner(owner)?;
    let refuse = || {
        OwnerError::from(Raised::from(ExecutionError::new(
            "COMPILED_SOURCE_DESCRIPTION",
        )))
    };
    let (Some(refined), Some(admissions)) = (owner.refined_request(), owner.source_admissions())
    else {
        return Err(refuse());
    };
    if !owner.qualified() || owner.closed() || owner.transaction() != "OPEN" {
        return Err(refuse());
    }
    let read_columns = source_read_columns(&refined.refinement.output).map_err(results_raised)?;
    let sources = &refined.refinement.sources;
    let pair = |a: &str, b: &str| Json::Array(vec![description_text(a), description_text(b)]);
    let request = owner.request();
    let (context, closure) = match (pg, adbc, my) {
        (_, _, Some(my)) => {
            let qualification = my.qualification().ok_or_else(refuse)?;
            qualification.verify(my)?;
            admissions.verify_live(Some(LiveConnection::Owner(my)), sources, &read_columns)?;
            // Python branches on `owner.request.route`: a project artifact's MySQL route ""
            // takes the PostgreSQL branch, whose `_initial_context` this owner lacks.
            if request.route != "mysql_rows" {
                return Err(Raised::new(
                    "AttributeError",
                    "'MySQLExecution' object has no attribute '_initial_context'",
                )
                .into());
            }
            let int = |n: i64| Json::Int(pyvalue::PyInt::from(n));
            let objects = (qualification.objects.iter())
                .map(|o| {
                    Ok(Json::Array(vec![
                        pair(&o.key.0, &o.key.1),
                        description_text(&o.kind),
                        o.engine.as_deref().map_or(Json::Null, description_text),
                        description_rows(&o.columns)?,
                        description_text(&o.native_definition),
                    ]))
                })
                .collect::<Result<_, Raised>>()?;
            let edges = (qualification.edges.iter())
                .map(|(a, site, b)| {
                    Json::Array(vec![pair(&a.0, &a.1), int(*site), pair(&b.0, &b.1)])
                })
                .collect();
            let security = (qualification.security.iter())
                .map(|(path, key, security, effective, roles)| {
                    Json::Array(vec![
                        Json::Array(path.iter().map(|p| int(*p)).collect()),
                        pair(&key.0, &key.1),
                        description_text(security),
                        description_text(effective),
                        description_text(roles),
                    ])
                })
                .collect();
            let closure = Json::Array(vec![
                Json::Array(objects),
                Json::Array(edges),
                Json::Array(security),
            ]);
            (my.context.clone(), closure)
        }
        (pg, adbc, None) => {
            let (qualification, context) = match (pg, adbc) {
                (Some(pg), _) => {
                    let qualification = pg.qualification().cloned().ok_or_else(refuse)?;
                    qualification.verify(pg)?;
                    admissions.verify(pg.connection().as_ref(), sources, &read_columns)?;
                    (qualification, pg._initial_profile_context.clone())
                }
                (None, Some(adbc)) => {
                    let qualification = adbc.qualification().cloned().ok_or_else(refuse)?;
                    qualification.verify(adbc)?;
                    admissions.verify_live(adbc.admission_connection(), sources, &read_columns)?;
                    (qualification, adbc._initial_context.clone())
                }
                (None, None) => return Err(ExecutionError::new("COMPILED_ATTEMPT_OWNER").into()),
            };
            let closure = Json::Array(vec![
                Json::Array(
                    (qualification.roots.iter())
                        .map(|(a, b)| pair(a, b))
                        .collect(),
                ),
                Json::Array(
                    (qualification.replies.iter())
                        .map(|r| {
                            Ok(Json::Array(vec![
                                description_text(&r.kind),
                                description_values(&r.arguments)?,
                                description_rows(&r.rows)?,
                            ]))
                        })
                        .collect::<Result<_, Raised>>()?,
                ),
            ]);
            (context, closure)
        }
    };
    let route = &request.route;
    let context = _description_context(route, context.as_deref())?;
    let meta = |m: &NativeMeta| match m {
        NativeMeta::Postgres(c) => Ok(Json::Array(vec![
            description_text(&c.name),
            Json::Int(pyvalue::PyInt::from(c.type_code)),
            description_int(c.display_size),
            description_int(c.internal_size),
            description_int(c.precision),
            description_int(c.scale),
            c.null_ok.map_or(Json::Null, Json::Bool),
        ])),
        // The ADBC schema dict, in Python's insertion order.
        NativeMeta::Adbc(c) => {
            let key = |k: &str| pyvalue::json::Key::Str(pyvalue::PyStr::from(k));
            Ok(Json::Object(vec![
                (key("ordinal"), Json::Int(pyvalue::PyInt::from(c.ordinal))),
                (key("name"), description_text(&c.name)),
                (key("type"), description_text(&c.r#type)),
                (key("nullable"), c.nullable.map_or(Json::Null, Json::Bool)),
                (
                    key("metadata"),
                    Json::Object(
                        (c.metadata.iter())
                            .map(|(k, v)| (key(k), description_text(v)))
                            .collect(),
                    ),
                ),
            ]))
        }
        // The driver's 9-tuple: display and internal size, precision and scale are None.
        NativeMeta::MySQL(c) => Ok(Json::Array(vec![
            description_text(&c.name),
            Json::Int(pyvalue::PyInt::from(c.type_code)),
            Json::Null,
            Json::Null,
            Json::Null,
            Json::Null,
            description_int(c.null_ok),
            Json::Int(pyvalue::PyInt::from(c.flags)),
            Json::Int(pyvalue::PyInt::from(c.charset)),
        ])),
    };
    let token = |t: &TokenType| match t {
        TokenType::Postgres(oid) => Json::Int(pyvalue::PyInt::from(*oid)),
        TokenType::Adbc(name) => description_text(name),
        TokenType::MySQL(a, b) => Json::Array(vec![
            Json::Int(pyvalue::PyInt::from(*a)),
            Json::Int(pyvalue::PyInt::from(*b)),
        ]),
    };
    let observations = (admissions.observations.iter())
        .map(|o| {
            Ok(Json::Array(vec![
                description_rows(&o.registry)?,
                description_text(&o.definition),
                Json::Array(o.token_types.iter().map(token).collect()),
                description_rows(&o.collision_rows)?,
                Json::Array(o.schema.iter().map(meta).collect::<Result<_, Raised>>()?),
                Json::Array(o.collations.iter().map(|(a, b)| pair(a, b)).collect()),
                Json::Array(o.terminals.iter().map(|t| description_text(t)).collect()),
            ]))
        })
        .collect::<Result<_, Raised>>()?;
    Ok(Json::Array(vec![
        description_text(route),
        description_text(&request.isolation),
        description_text(&admissions.role),
        description_values(&admissions.environment)?,
        Json::Array(context),
        closure,
        Json::Array(observations),
    ]))
}

//! Mirror of `pietto.execution._saved` (`src/pietto/execution/_saved.py`, 434 lines; Pietto 191f0eed).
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

use std::ops::ControlFlow;
use std::sync::{Arc, PoisonError};

use crate::execution::_access::{private_text, verify_value};
use crate::execution::_errors::{
    Failure, Raised, RequestRejected, failure, request_failure, workspace_failure,
};
use crate::execution::_query::{CompiledQuery, Template};
use crate::execution::_reason;
use crate::execution::_workspace::{_reply, WorkspaceRef};
use crate::py::{Instance, Value};
use pietto_exec::_project::project_execution as ex;
use pietto_exec::_project::project_execution::{ExecutionLimits as JobLimits, Verify};
use pietto_exec::_project::project_execution_binding_verification::{
    binding_error, verify_template,
};
use pietto_exec::_project::project_execution_nested::collection_operations;
use pietto_exec::_project::project_execution_template::{
    ExecutionBinding, ExecutionTemplate, bind_values, named_values,
};
use pietto_exec::_project::project_public_execution::bundle_of;
use pietto_exec::py::{ArtifactFields, PostgresAccessOrMySQLAccess as Access};
use pietto_jobs::_project::project_job_runtime::{Trust, UnitState};
use pietto_jobs::_project::project_job_store as store;
use pietto_jobs::_project::project_job_workspace::{self as private_workspace, JobResult, Number};
use pietto_jobs::_project::project_public_jobs::{self as jobs, PendingClose};
use pietto_plan::_project::project_sql_emission_parameters::{PyValue, Slot};
use pietto_plan::_project::project_sql_plan::Raised as PlanRaised;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;

/// py: `execution/_saved.py:37`
#[derive(Debug)]
pub struct SaveCloseHandle {
    _pending: PendingClose,
    _closed: std::sync::Mutex<bool>,
}
impl PartialEq for SaveCloseHandle {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SaveCloseHandle {}
impl std::hash::Hash for SaveCloseHandle {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl SaveCloseHandle {
    /// py: line 42
    pub fn new(pending: PendingClose) -> Self {
        Self {
            _pending: pending,
            _closed: std::sync::Mutex::new(false),
        }
    }
    /// py: line 46
    pub fn closed(&self) -> bool {
        *self._closed.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// py: line 49
    ///
    /// # Errors
    /// The pending runtime's refusal, as `workspace_failure`.
    pub fn close(&self) -> Result<(), RequestRejected> {
        if self.closed() {
            return Ok(());
        }
        match self._pending.close() {
            Ok(_) => {
                *self._closed.lock().unwrap_or_else(PoisonError::into_inner) = true;
                Ok(())
            }
            Err(error) => Err(RequestRejected::new(workspace_failure(&Raised::from(
                &error,
            )))),
        }
    }
    /// py: line 63 (an associated function: the `TypeError` text needs no handle)
    pub fn __reduce_ex__(_protocol: &crate::py::Value) -> Result<std::convert::Infallible, String> {
        Err("SaveCloseHandle cannot be pickled or copied".to_owned())
    }
}

/// py: `execution/_saved.py:68`
#[derive(Debug, Clone, PartialEq)]
pub struct SaveReply {
    pub workspace: String,
    pub operation: Option<std::sync::Arc<crate::execution::_workspace::OperationReply>>,
    pub job: Option<String>,
    pub generation: Option<String>,
    pub admission: Option<String>,
    pub terminal: String,
    pub settlement: Option<String>,
    pub cleanup: Option<std::sync::Arc<crate::execution::_saved::SaveCloseHandle>>,
    /// What `execute()` gives for the same cause; `None` where nothing failed.
    pub failure: Option<Failure>,
}

/// py: `execution/_saved.py:81`
pub fn _refuse(code: &str, detail: &str) -> RequestRejected {
    RequestRejected::new(failure(code, Some(detail), None, None, None))
}

/// py: `execution/_saved.py:85`: the caller's `values` (`None` or a `tuple`, checked before),
/// else each slot's own literal value (`slot.original.site.position.literal.value`).
pub fn _values(template: &ExecutionTemplate, values: &Value) -> Vec<PyValue> {
    if let Value::Tuple(items) = values {
        return items.iter().map(Value::py_value).collect();
    }
    (template.slots.iter())
        .map(|slot| match (&slot.original, template.artifact.fields()) {
            (Slot::Compiled(s), _) => s.site.position.literal.value.clone(),
            (Slot::Project(s), ArtifactFields::Project(a)) => {
                (&a.arena.get(s.site.position.literal).value).into()
            }
            // template_state keeps a project slot in its project artifact.
            (Slot::Project(_), ArtifactFields::Compiled(_)) => PyValue::Other,
        })
        .collect()
}

/// The caller's checked `parameters` as binding reads them (`_parameters`' private copy).
pub fn _named(named: Option<&[(Value, Value)]>) -> Option<indexmap::IndexMap<String, PyValue>> {
    named.map(|pairs| {
        (pairs.iter())
            .map(|(k, v)| (private_text(k), v.py_value()))
            .collect()
    })
}

/// `bind_values(template, tuple(zip(template.slots, supplied)) if len(supplied) ==
/// len(template.slots) else supplied, named_values(template, named))`, in Python's order:
/// `named_values` first, and a tuple of another length handed whole (verified, then
/// BINDING_SLOTS).
fn _bind(
    template: &Arc<ExecutionTemplate>,
    supplied: &[PyValue],
    named: Option<&indexmap::IndexMap<String, PyValue>>,
) -> Result<Arc<ExecutionBinding>, PlanRaised> {
    let named = named_values(template, named)?;
    if supplied.len() != template.slots.len() {
        verify_template(template)?;
        return Err(binding_error("BINDING_SLOTS"));
    }
    let pairs: Vec<_> = (template.slots.iter().cloned())
        .zip(supplied.iter().cloned())
        .collect();
    bind_values(template, &pairs, Some(&named))
}

/// py: `execution/_saved.py:93`: a private copy of a caller's `parameters`, `None` or a dict
/// with `str` keys (PIE-R1002 otherwise); names and values are checked by binding.
pub fn _parameters(parameters: &Value) -> Result<Option<Vec<(Value, Value)>>, RequestRejected> {
    match parameters {
        Value::None => Ok(None),
        Value::Dict(pairs) if pairs.iter().all(|(key, _)| matches!(key, Value::Str(_))) => {
            Ok(Some(pairs.clone()))
        }
        _ => Err(_refuse("PIE-R1002", "PUBLIC_PARAMETERS_TYPE")),
    }
}

/// `_checked_request`'s result: the binding (`None` when restated values do not bind), the
/// supplied values, the private access and limits, `tuple(premise.schemas)` and the named
/// parameters.
pub type CheckedRequest = (
    Option<Arc<ExecutionBinding>>,
    Vec<PyValue>,
    Access,
    Arc<ex::ExecutionLimits>,
    Vec<Value>,
    Option<Vec<(Value, Value)>>,
);

/// py: `execution/_saved.py:103`: check one request before the workspace opens and bind its
/// values. `restating` (recover): once parameters take part, values that do not bind are not
/// refused here (the result has no binding), and every other check still runs in order.
/// `supported` is the composition root's `supported_compatibility()`.
pub fn _checked_request(
    workspace: &Value,
    query: &Value,
    operation: &Value,
    route: &Value,
    access: &Value,
    premise: &Value,
    limits: &Value,
    isolation: &Value,
    values: &Value,
    job: &Value,
    allow_guard_sql: bool,
    parameters: &Value,
    restating: bool,
    supported: &[CompiledValue],
) -> Result<CheckedRequest, RequestRejected> {
    if !matches!(workspace, Value::Object(Instance::WorkspaceRef(_))) {
        return Err(_refuse("PIE-R1002", "PUBLIC_WORKSPACE_REFERENCE"));
    }
    let query = match query {
        Value::None => return Err(_refuse("PIE-R1001", "PUBLIC_QUERY_REQUIRED")),
        Value::Object(Instance::CompiledQuery(query)) => query,
        _ => return Err(_refuse("PIE-R1002", "PUBLIC_QUERY_TYPE")),
    };
    match operation {
        Value::None => return Err(_refuse("PIE-R1001", "PUBLIC_OPERATION_REQUIRED")),
        Value::Str(_) => {}
        _ => return Err(_refuse("PIE-R1002", "PUBLIC_OPERATION_TYPE")),
    }
    if !operation.valid_identity("op") {
        return Err(_refuse("PIE-R1010", "PUBLIC_OPERATION_IDENTITY"));
    }
    let route = match route {
        Value::None => return Err(_refuse("PIE-R1001", "PUBLIC_ROUTE_REQUIRED")),
        Value::Str(route) => route.as_str().unwrap_or_default(),
        _ => return Err(_refuse("PIE-R1002", "PUBLIC_ROUTE_TYPE")),
    };
    let dialect = match route {
        "postgres_rows" | "postgres_adbc" => "postgres",
        "mysql_rows" => "mysql",
        _ => return Err(_refuse("PIE-R1003", "PUBLIC_ROUTE_UNAVAILABLE")),
    };
    // A postgres or mysql query always has a live template (compile_query, load_bundle).
    let Template::Live(template) = &query._template else {
        return Err(_refuse("PIE-R1003", "EXECUTION_TARGET"));
    };
    if query._dialect != dialect {
        return Err(_refuse("PIE-R1003", "EXECUTION_TARGET"));
    }
    let postgres = route.starts_with("postgres_");
    // The private access is built here, unchecked (Python builds it in the try below; building
    // it raises nothing).
    let private_access = match access {
        Value::None => return Err(_refuse("PIE-R1001", "PUBLIC_ACCESS_REQUIRED")),
        Value::Object(Instance::PostgresAccess(a)) if postgres => {
            Access::PostgresAccess(Arc::new(a.private()))
        }
        Value::Object(Instance::MySQLAccess(a)) if !postgres => {
            Access::MySQLAccess(Arc::new(a.private()))
        }
        _ => return Err(_refuse("PIE-R1002", "PUBLIC_ACCESS_TYPE")),
    };
    let (schemas, verify) = match premise {
        Value::None => return Err(_refuse("PIE-R1001", "PUBLIC_PREMISE_REQUIRED")),
        Value::Object(Instance::PostgresDeploymentPremise(p)) if postgres => {
            (&p.schemas, &p.verify)
        }
        Value::Object(Instance::MySQLDeploymentPremise(p)) if !postgres => (&p.schemas, &p.verify),
        _ => return Err(_refuse("PIE-R1002", "PUBLIC_PREMISE_TYPE")),
    };
    // PL.161 (5): no saved, relay or R2 record carries a scan of the data, so these calls take no
    // premise that asks for one. The catalog is read again in each attempt.
    let verify = verify_value(verify);
    if verify == Some(Verify::Data) {
        return Err(_refuse("PIE-R1002", "PREMISE_VERIFY"));
    }
    let limits = match limits {
        Value::None => return Err(_refuse("PIE-R1001", "PUBLIC_LIMITS_REQUIRED")),
        Value::Object(Instance::ExecutionLimits(limits)) => limits,
        _ => return Err(_refuse("PIE-R1002", "PUBLIC_LIMITS_TYPE")),
    };
    if *isolation == Value::None {
        return Err(_refuse("PIE-R1001", "PUBLIC_ISOLATION_REQUIRED"));
    }
    if !matches!(values, Value::None | Value::Tuple(_)) {
        return Err(_refuse("PIE-R1002", "PUBLIC_VALUES_TYPE"));
    }
    let named = _parameters(parameters)?;
    if !matches!(job, Value::None | Value::Str(_)) {
        return Err(_refuse("PIE-R1002", "PUBLIC_JOB_TYPE"));
    }
    if route == "mysql_rows" && crate::execution::_handle::_socket_host(access) {
        return Err(_refuse("PIE-R1002", "EXECUTION_ACCESS_PROFILE"));
    }
    // PC2.02: save, relay, save_recoverable and recover persist records that carry no package
    // identity, so a package root's query stops here, before any effect.
    if query._package_root {
        return Err(_refuse("PIE-R1004", "PACKAGE_ROOT_ENTRY"));
    }
    let supplied = _values(template, values);
    let (private_limits, overflow) = limits.private();
    let private_limits = Arc::new(private_limits);
    // Anything other than "stable" or "serializable" is refused as EXECUTION_ISOLATION.
    let isolation = isolation.text().unwrap_or_default();
    let checked = || -> Result<(Option<Arc<ExecutionBinding>>, Vec<Value>), PlanRaised> {
        let ArtifactFields::Compiled(artifact) = template.artifact.fields() else {
            return Err(PlanRaised::new(
                "AttributeError",
                "'ProjectCompletedSemanticResult' object has no attribute 'root'",
            ));
        };
        let root = &artifact.request.verification.completed.root;
        if root.description.compatibility != supported {
            return Err(ex::ExecutionError::new("COMPILED_COMPATIBILITY").into());
        }
        // Q17: a job holds the query's bundle, so the request binds the template it gives.
        let template = query.bundled()?;
        let named_map = _named(named.as_deref());
        let binding = match _bind(template, &supplied, named_map.as_ref()) {
            Ok(binding) => Some(binding),
            Err(error)
                if error.class == "BindingError"
                    && restating
                    && (named.as_ref().is_some_and(|n| !n.is_empty())
                        || !template.parameters.is_empty()) =>
            {
                None
            }
            Err(error) => return Err(error),
        };
        let sources = (binding.as_ref())
            .map_or(&template.artifact, |b| &b.artifact)
            .fields()
            .sources()
            .to_vec();
        let schemas = crate::execution::_access::_tuple(schemas)?;
        let mut names: Vec<String> = schemas.iter().map(private_text).collect();
        if verify.is_none() {
            // Refused as on execute(): see `premise_private`.
            names.clear();
        }
        let verify = verify.unwrap_or(Verify::Catalog);
        let basis = "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned();
        let (postgres_deployment, postgres_adbc_deployment, mysql_deployment) =
            match &private_access {
                Access::MySQLAccess(a) => (
                    None,
                    None,
                    Some(Arc::new(ex::MySQLDeploymentPremise {
                        access: a.clone(),
                        sources,
                        schemas: names,
                        basis,
                        verify,
                    })),
                ),
                Access::PostgresAccess(a) if route == "postgres_adbc" => (
                    None,
                    Some(Arc::new(ex::PostgresADBCDeploymentPremise {
                        access: a.clone(),
                        sources,
                        schemas: names,
                        route: route.to_owned(),
                        basis,
                        verify,
                    })),
                    None,
                ),
                Access::PostgresAccess(a) => (
                    Some(Arc::new(ex::PostgresDeploymentPremise {
                        access: a.clone(),
                        sources,
                        schemas: names,
                        route: route.to_owned(),
                        profile: "finite_pg_v1".to_owned(),
                        basis,
                        verify,
                    })),
                    None,
                    None,
                ),
            };
        let verified = match &binding {
            None => ex::verify_unbound_request(
                template,
                private_access.clone(),
                route,
                private_limits.clone(),
                isolation,
                postgres_deployment,
                postgres_adbc_deployment,
                mysql_deployment,
            ),
            Some(binding) => ex::prepare_compiled_execution(
                binding,
                private_access.clone(),
                route,
                private_limits.clone(),
                isolation,
                postgres_deployment,
                postgres_adbc_deployment,
                mysql_deployment,
                allow_guard_sql,
                supported,
            )
            .map(drop),
        };
        verified.map_err(|error| {
            crate::execution::_access::_overflowed(error, &private_limits, overflow)
        })?;
        Ok((binding, schemas))
    };
    match checked() {
        Ok((binding, schemas)) => Ok((
            binding,
            supplied,
            private_access,
            private_limits,
            schemas,
            named,
        )),
        Err(error) => Err(RequestRejected::new(request_failure(
            &Raised::from(&error),
            true,
        ))),
    }
}

/// py: `execution/_saved.py:286`: refuse the collection routes S18 does not open, before their
/// effects. The query is one `_checked_request` accepted (its template has a compiled root).
pub fn _collection_entry(query: &Value) -> Result<(), RequestRejected> {
    let Value::Object(Instance::CompiledQuery(query)) = query else {
        return Ok(());
    };
    let Template::Live(template) = &query._template else {
        return Ok(());
    };
    let ArtifactFields::Compiled(artifact) = template.artifact.fields() else {
        return Ok(());
    };
    let records = &artifact.request.verification.completed.root.records;
    if collection_operations(records).is_empty() {
        Ok(())
    } else {
        Err(_refuse("PIE-R1004", "COLLECTION_ENTRY"))
    }
}

/// py: `execution/_saved.py:295`. The shell passes the Python defaults
/// (`limits=ExecutionLimits()`, `isolation="stable"`, `values`, `job` and `parameters` `None`)
/// and the composition root's `supported_compatibility()`.
pub fn save(
    workspace: &Value,
    query: &Value,
    operation: &Value,
    route: &Value,
    access: &Value,
    premise: &Value,
    limits: &Value,
    isolation: &Value,
    values: &Value,
    job: &Value,
    parameters: &Value,
    supported: &[CompiledValue],
) -> Result<std::sync::Arc<crate::execution::_saved::SaveReply>, RequestRejected> {
    let (binding, supplied, private_access, private_limits, schemas, named) = _checked_request(
        workspace, query, operation, route, access, premise, limits, isolation, values, job, false,
        parameters, false, supported,
    )?;
    let binding = binding.expect("a request that is not restated binds");
    let (ws, template, job) = _request_parts(workspace, query, job);
    let (actual_job, generation) = match _registered(
        ws,
        template,
        operation.text().unwrap_or_default(),
        route.text().unwrap_or_default(),
        isolation.text().unwrap_or_default(),
        job,
        &binding,
        supported,
    )? {
        ControlFlow::Break(reply) => return Ok(Arc::new(reply)),
        ControlFlow::Continue(capture) => capture,
    };
    let ran = jobs::capture(
        &ws.root,
        &ws.identity,
        &actual_job,
        &generation,
        Some(template.clone()),
        route.text().unwrap_or_default(),
        private_access,
        _schemas(&schemas),
        _verify(premise),
        _limits(&private_limits),
        isolation.text().unwrap_or_default(),
        supplied,
        _named(named.as_deref()),
        supported.to_vec(),
        operation.text().map(str::to_owned),
        Some(_reason::_classify),
    );
    _ran(workspace, operation, template, actual_job, generation, ran)
}

/// `tuple(premise.schemas)` as the job unit's `NativeSource` holds it.
pub fn _schemas(schemas: &[Value]) -> Vec<String> {
    schemas.iter().map(private_text).collect()
}

/// A checked premise's `verify` as the job unit's `NativeSource` holds it.
pub fn _verify(premise: &Value) -> Verify {
    let verify = match premise {
        Value::Object(Instance::PostgresDeploymentPremise(p)) => verify_value(&p.verify),
        Value::Object(Instance::MySQLDeploymentPremise(p)) => verify_value(&p.verify),
        _ => None,
    };
    verify.unwrap_or(Verify::Catalog)
}

/// The private limits as pietto-jobs' copy of `ExecutionLimits`.
pub fn _limits(limits: &ex::ExecutionLimits) -> JobLimits {
    JobLimits {
        batch_rows: limits.batch_rows,
        batch_bytes: limits.batch_bytes,
        max_rows: limits.max_rows,
        max_bytes: limits.max_bytes,
        seconds: limits.seconds,
        second_run: limits.second_run,
    }
}

/// The reply of one run unit (`save`, `save_recoverable`, `recover`), after it: an exception of
/// the run is `workspace_failure`; the operation's result is read after the run.
pub fn _ran(
    workspace: &Value,
    operation: &Value,
    template: &ExecutionTemplate,
    job: String,
    generation: String,
    ran: JobResult<(UnitState, Option<PendingClose>)>,
) -> Result<Arc<SaveReply>, RequestRejected> {
    let (state, pending) =
        ran.map_err(|error| RequestRejected::new(workspace_failure(&Raised::from(&error))))?;
    let Value::Object(Instance::WorkspaceRef(ws)) = workspace else {
        unreachable!("_checked_request accepted a WorkspaceRef")
    };
    Ok(Arc::new(SaveReply {
        workspace: ws.identity.clone(),
        operation: operation_result(workspace, operation)?,
        job: Some(job),
        generation: Some(generation),
        admission: Some(state.handle),
        // `state.terminal or "FAILED_REMOTE_UNOBSERVED"`
        terminal: (state.terminal.filter(|t| !t.is_empty()))
            .unwrap_or_else(|| "FAILED_REMOTE_UNOBSERVED".to_owned()),
        settlement: Some(state.settlement),
        cleanup: pending.map(|pending| Arc::new(SaveCloseHandle::new(pending))),
        failure: (state.reason).and_then(|record| _reason::_read(&record, template)),
    }))
}

/// The template of the bundle that a checked request's job holds.
pub fn _bundled(query: &CompiledQuery) -> &Arc<ExecutionTemplate> {
    let Ok(template) = query.bundled() else {
        unreachable!("_checked_request compiled the query's bundle")
    };
    template
}

/// The query's records as a job run's trust.
pub fn _trust(template: &ExecutionTemplate, supported: &[CompiledValue]) -> Trust {
    let Some(bundle) = bundle_of(template) else {
        unreachable!("a bundled template holds its bundle")
    };
    Trust {
        pin: bundle.pin.clone(),
        producer: bundle.producer.clone(),
        compatibility: supported.to_vec(),
        supported: supported.to_vec(),
    }
}

/// The checked request's workspace, bundled template and job: `_checked_request` accepted a
/// `WorkspaceRef`, a `CompiledQuery` that gave its bundle, and a `str` or `None` job.
/// A job with a lone surrogate names no job (`""`, as the store reads it).
pub fn _request_parts<'a>(
    workspace: &'a Value,
    query: &'a Value,
    job: &'a Value,
) -> (
    &'a WorkspaceRef,
    &'a Arc<ExecutionTemplate>,
    Option<&'a str>,
) {
    let (
        Value::Object(Instance::WorkspaceRef(workspace)),
        Value::Object(Instance::CompiledQuery(query)),
    ) = (workspace, query)
    else {
        unreachable!("_checked_request accepted a WorkspaceRef and a CompiledQuery")
    };
    let template = _bundled(query);
    let job = match job {
        Value::Str(job) => Some(job.as_str().unwrap_or_default()),
        _ => None,
    };
    (workspace, template, job)
}

/// py: `execution/_saved.py:337-392`, the workspace half `save` and `save_recoverable` share
/// (`_r2._generation` is `register_generation`): a replayed first step answers with its
/// recorded reply (Break); otherwise the job is registered, or the named job is checked to be the
/// caller's query, then its binding and a new generation, and the capture runs on the job and
/// generation returned (Continue). Every refusal is `workspace_failure`'s.
pub fn _registered(
    workspace: &WorkspaceRef,
    template: &Arc<ExecutionTemplate>,
    operation: &str,
    route: &str,
    isolation: &str,
    job: Option<&str>,
    binding: &Arc<ExecutionBinding>,
    supported: &[CompiledValue],
) -> Result<ControlFlow<SaveReply, (String, String)>, RequestRejected> {
    let lost = |opened: &private_workspace::Workspace,
                recorded: &store::OperationResult,
                job: String|
     -> Result<_, Box<Raised>> {
        Ok(ControlFlow::Break(SaveReply {
            workspace: workspace.identity.clone(),
            operation: Some(Arc::new(_reply(recorded))),
            job: Some(job),
            generation: None,
            admission: None,
            terminal: "REPLY_LOST_OR_PARTIAL".to_owned(),
            settlement: None,
            cleanup: None,
            failure: _reason::_recorded(opened, operation, template)?,
        }))
    };
    let registered = || -> Result<_, Box<Raised>> {
        let opened = Arc::new(private_workspace::open_workspace(
            &workspace.root,
            &workspace.identity,
            Number::Float(5.0),
        )?);
        let body = || -> Result<_, Box<Raised>> {
            let (kind, request) = match job {
                None => ("register_job", store::register_job_request(template)?),
                Some(job) => (
                    "register_binding",
                    store::register_binding_request(job, binding)?,
                ),
            };
            let previous = store::query_operation(&opened, operation, Some(kind), Some(&request))?;
            if let Some(previous) = previous {
                return lost(&opened, &previous, previous.job.clone());
            }
            if let Some(job) = job {
                // The job's query is the caller's own by its pin. The run takes the caller's
                // template: a recoverable run is prepared for that one.
                let trust = _trust(template, supported);
                store::load_job(
                    &opened,
                    job,
                    &trust.pin,
                    &trust.producer,
                    &trust.compatibility,
                    supported,
                )?;
            }
            let (registered, actual_job, generation) = jobs::register_generation(
                &opened, template, binding, route, isolation, operation, job,
            )?;
            if registered.observation != "COMMITTED_THIS_CALL" {
                return lost(&opened, &registered, actual_job);
            }
            Ok(ControlFlow::Continue((actual_job, generation)))
        };
        let result = body();
        // `finally: opened.close()`: its failure replaces the body's outcome.
        opened.close()?;
        result
    };
    registered().map_err(|error| RequestRejected::new(workspace_failure(&error)))
}

/// py: `execution/_saved.py:431`
pub fn operation_result(
    workspace: &Value,
    operation: &Value,
) -> Result<Option<std::sync::Arc<crate::execution::_workspace::OperationReply>>, RequestRejected> {
    crate::execution::_workspace::operation_result(workspace, operation)
}

//! Mirror of `pietto.execution._relay` (`src/pietto/execution/_relay.py`, 277 lines; Pietto 191f0eed).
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

use crate::execution::_errors::{
    Raised, RequestRejected, failure, sink_failure, workspace_failure,
};
use crate::execution::_saved;
use crate::execution::_workspace::_store_root;
use crate::py::Value;
use pietto_exec::py::ArtifactFields;
use pietto_jobs::_project::project_job_runtime::{SinkTarget, Trust};
use pietto_jobs::_project::project_job_sink as private_sink;
use pietto_jobs::_project::project_job_workspace::Number;
use pietto_jobs::_project::project_public_jobs::{self as jobs, PendingClose};

/// What `relay_live` raises: a refusal, or the `OverflowError` of `float(sink_busy_seconds)`,
/// which `_sink_target` computes outside its refusal path.
#[derive(Debug, Clone)]
pub enum RelayError {
    RequestRejected(RequestRejected),
    Raised(Box<Raised>),
}
impl From<RequestRejected> for RelayError {
    fn from(error: RequestRejected) -> Self {
        Self::RequestRejected(error)
    }
}

/// py: `execution/_relay.py:25`
#[derive(Debug)]
pub struct RelayCloseHandle {
    _pending: PendingClose,
    _closed: std::sync::Mutex<bool>,
}
impl PartialEq for RelayCloseHandle {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RelayCloseHandle {}
impl std::hash::Hash for RelayCloseHandle {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl RelayCloseHandle {
    /// py: line 30
    pub fn new(pending: PendingClose) -> Self {
        Self {
            _pending: pending,
            _closed: std::sync::Mutex::new(false),
        }
    }
    /// py: line 34
    pub fn closed(&self) -> bool {
        *self._closed.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// py: line 37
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
    /// py: line 51 (an associated function: the `TypeError` text needs no handle)
    pub fn __reduce_ex__(_protocol: &crate::py::Value) -> Result<std::convert::Infallible, String> {
        Err("RelayCloseHandle cannot be pickled or copied".to_owned())
    }
}

/// py: `execution/_relay.py:56`
#[derive(Debug, Clone, PartialEq)]
pub struct RelayReply {
    pub workspace: String,
    pub operation: Option<std::sync::Arc<crate::execution::_workspace::OperationReply>>,
    pub job: Option<String>,
    pub generation: Option<String>,
    pub admission: Option<String>,
    pub terminal: Option<String>,
    pub settlement: Option<String>,
    pub cleanup: Option<std::sync::Arc<crate::execution::_relay::RelayCloseHandle>>,
}

/// py: `execution/_relay.py:69`
pub fn _refuse(detail: &str) -> RequestRejected {
    RequestRejected::new(failure("PIE-R1002", Some(detail), None, None, None))
}

/// py: `execution/_relay.py:73`
pub fn _sink_target(
    root: &Value,
    expected_identity: &Value,
    namespace: &Value,
    epoch: &Value,
    retention: &Value,
    budget_bytes: &Value,
    busy_seconds: &Value,
) -> Result<SinkTarget, RelayError> {
    let missing =
        |detail| RequestRejected::new(failure("PIE-R1001", Some(detail), None, None, None));
    match root {
        Value::None => return Err(missing("REFERENCE_SINK_ROOT").into()),
        root if !root.is_path() => return Err(_refuse("REFERENCE_SINK_ROOT").into()),
        _ => {}
    }
    for (value, detail, int) in [
        (expected_identity, "REFERENCE_SINK_IDENTITY", false),
        (namespace, "REFERENCE_SINK_NAMESPACE", false),
        (epoch, "REFERENCE_SINK_EPOCH", true),
        (retention, "REFERENCE_SINK_RETENTION", false),
        (budget_bytes, "REFERENCE_SINK_BUDGET", true),
    ] {
        match (value, int) {
            (Value::None, _) => return Err(missing(detail).into()),
            (Value::Str(_), false) | (Value::Int(_), true) => {}
            _ => return Err(_refuse(detail).into()),
        }
    }
    if !matches!(busy_seconds, Value::Int(_) | Value::Float(_)) {
        return Err(_refuse("REFERENCE_SINK_BUSY").into());
    }
    let path = match root {
        Value::PathLike { fspath, .. } => fspath,
        root => root,
    };
    let busy = busy_seconds
        .float()
        .expect("an int or a float")
        .map_err(|text| {
            RelayError::Raised(Box::new(Raised::new(("builtins", "OverflowError"), text)))
        })?;
    // The open sink against the caller's expectations: its root and the first refusal, in order.
    let checked = || -> Result<(String, Option<&str>), Box<Raised>> {
        let opened = private_sink::open_sink(
            _store_root(path)?,
            expected_identity.text().unwrap_or_default(),
            Number::Float(busy),
        )?;
        let described = opened.describe();
        let refusal = described.as_ref().ok().and_then(|description| {
            if namespace.text() != Some(description.namespace.as_str()) {
                Some("REFERENCE_SINK_NAMESPACE")
            } else if epoch.small_int() != Some(description.epoch) {
                Some("REFERENCE_SINK_EPOCH")
            } else if retention.text() != Some(opened.retention.as_str()) {
                Some("REFERENCE_SINK_RETENTION")
            } else if budget_bytes.small_int() != Some(opened.budget) {
                Some("REFERENCE_SINK_BUDGET")
            } else {
                None
            }
        });
        // `finally: opened.close()`: its failure replaces a refusal or a describe() failure.
        opened.close()?;
        described?;
        Ok((opened.root.clone(), refusal))
    };
    match checked() {
        Err(error) => Err(RequestRejected::new(sink_failure(&error)).into()),
        Ok((_, Some(detail))) => Err(_refuse(detail).into()),
        Ok((root, None)) => Ok(SinkTarget {
            root,
            identity: expected_identity.text().unwrap_or_default().to_owned(),
            namespace: namespace.text().unwrap_or_default().to_owned(),
            epoch: epoch.small_int().unwrap_or_default(),
            retention: retention.text().unwrap_or_default().to_owned(),
            busy_seconds: busy,
            budget_bytes: budget_bytes.small_int(),
        }),
    }
}

/// py: `execution/_relay.py:144`. The shell passes the Python defaults
/// (`sink_busy_seconds=5.0`, `limits=None`, `isolation="stable"`, `values` and `parameters` `None`)
/// and `supported_compatibility()`.
pub fn relay_live(
    workspace: &Value,
    query: &Value,
    operation: &Value,
    route: &Value,
    access: &Value,
    premise: &Value,
    sink_root: &Value,
    expected_sink_identity: &Value,
    sink_namespace: &Value,
    sink_epoch: &Value,
    sink_retention: &Value,
    sink_budget_bytes: &Value,
    sink_busy_seconds: &Value,
    limits: &Value,
    isolation: &Value,
    values: &Value,
    parameters: &Value,
    supported: &[pietto_project_base::_project::project_compiled_schema::Value],
) -> Result<std::sync::Arc<crate::execution::_relay::RelayReply>, RelayError> {
    let default;
    let limits = if *limits == Value::None {
        default = Value::Object(crate::py::Instance::ExecutionLimits(std::sync::Arc::new(
            crate::execution::_access::ExecutionLimits::default(),
        )));
        &default
    } else {
        limits
    };
    let (binding, supplied, private_access, private_limits, schemas, named) =
        crate::execution::_saved::_checked_request(
            workspace,
            query,
            operation,
            route,
            access,
            premise,
            limits,
            isolation,
            values,
            &Value::None,
            false,
            parameters,
            false,
            supported,
        )?;
    _saved::_collection_entry(query)?;
    let sink = _sink_target(
        sink_root,
        expected_sink_identity,
        sink_namespace,
        sink_epoch,
        sink_retention,
        sink_budget_bytes,
        sink_busy_seconds,
    )?;
    let binding = binding.expect("a request that is not restated binds");
    let (ws, template, _) = _saved::_request_parts(workspace, query, &Value::None);
    let (job, generation) = match _saved::_registered(
        ws,
        template,
        operation.text().unwrap_or_default(),
        route.text().unwrap_or_default(),
        isolation.text().unwrap_or_default(),
        None,
        &binding,
        &supplied,
        _saved::_named(named.as_deref()).as_ref(),
        supported,
    )? {
        ControlFlow::Break(reply) => {
            return Ok(std::sync::Arc::new(RelayReply {
                workspace: reply.workspace,
                operation: reply.operation,
                job: reply.job,
                generation: None,
                admission: None,
                terminal: Some(reply.terminal),
                settlement: None,
                cleanup: None,
            }));
        }
        ControlFlow::Continue((_, job, generation)) => (job, generation),
    };
    let ArtifactFields::Compiled(artifact) = template.artifact.fields() else {
        unreachable!("_checked_request accepted a compiled root")
    };
    let root = &artifact.request.verification.completed.root;
    let trust = Trust {
        pin: root.expected_pin.clone(),
        producer: root.accepted_producer.clone(),
        compatibility: root.accepted_compatibility.clone(),
        supported: supported.to_vec(),
    };
    let ran = jobs::relay(
        &ws.root,
        &ws.identity,
        &job,
        &generation,
        Some(template.clone()),
        route.text().unwrap_or_default(),
        private_access,
        _saved::_schemas(&schemas),
        _saved::_limits(&private_limits),
        isolation.text().unwrap_or_default(),
        supplied,
        _saved::_named(named.as_deref()),
        Some(trust),
        Some(Arc::new(sink)),
        "public-live-relay",
        private_limits.batch_rows,
        private_limits.batch_rows,
        supported.to_vec(),
    );
    let (state, pending) =
        ran.map_err(|error| RequestRejected::new(workspace_failure(&Raised::from(&error))))?;
    Ok(Arc::new(RelayReply {
        workspace: ws.identity.clone(),
        operation: _saved::operation_result(workspace, operation)?,
        job: Some(job),
        generation: Some(generation),
        admission: Some(state.handle),
        terminal: state.terminal,
        settlement: Some(state.settlement),
        cleanup: pending.map(|pending| Arc::new(RelayCloseHandle::new(pending))),
    }))
}

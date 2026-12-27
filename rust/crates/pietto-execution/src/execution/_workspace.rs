//! Mirror of `pietto.execution._workspace` (`src/pietto/execution/_workspace.py`, 148 lines; Pietto 191f0eed).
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

use crate::execution::_errors::{Raised, RequestRejected, failure, workspace_failure};
use crate::py::{Instance, Value};
use pietto_jobs::_project::project_job_store as store;
use pietto_jobs::_project::project_job_workspace::{self as private, JobError, Number};

/// py: `execution/_workspace.py:23`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WorkspaceRef {
    pub root: String,
    pub identity: String,
}
impl WorkspaceRef {
    /// The dataclass `repr()`.
    pub fn __repr__(&self) -> String {
        let r = |s: &str| pyvalue::repr::repr_str(&pyvalue::PyStr::from(s));
        format!(
            "WorkspaceRef(root={}, identity={})",
            r(&self.root),
            r(&self.identity)
        )
    }
    /// py: line 29: the `TypeError` text.
    pub fn __reduce_ex__(&self, _protocol: &Value) -> Result<std::convert::Infallible, String> {
        Err("WorkspaceRef cannot be pickled or copied".to_owned())
    }
}

/// py: `execution/_workspace.py:34`
#[derive(Debug, Clone, PartialEq)]
pub struct OperationReply {
    pub operation: String,
    pub kind: String,
    pub job: String,
    pub sequence: i64,
    pub result: store::Pairs,
    pub observation: String,
}

fn refuse(code: &str, detail: &str) -> RequestRejected {
    RequestRejected::new(failure(code, Some(detail), None, None, None))
}

/// py: `execution/_workspace.py:45`: `os.fspath(root)` (a `str`, or the `bytes` a path-like gives).
pub fn _root(root: &Value) -> Result<Value, RequestRejected> {
    match root {
        Value::None => Err(refuse("PIE-R1001", "PUBLIC_WORKSPACE_ROOT")),
        Value::Str(_) => Ok(root.clone()),
        Value::PathLike { fspath, .. } => Ok((**fspath).clone()),
        _ => Err(refuse("PIE-R1002", "PUBLIC_WORKSPACE_ROOT")),
    }
}

/// py: `execution/_workspace.py:53`
pub fn _reply(value: &store::OperationResult) -> OperationReply {
    OperationReply {
        operation: value.operation.clone(),
        kind: value.kind.clone(),
        job: value.job.clone(),
        sequence: value.sequence,
        result: value.result.clone(),
        observation: value.observation.clone(),
    }
}

/// The `str` root the job store reads: `_canonical_root` refuses any other type, and a root with
/// a lone surrogate fails where Python first encodes it.
pub(crate) fn _store_root(path: &Value) -> Result<&str, Box<Raised>> {
    let Value::Str(path) = path else {
        return Err(JobError::store("WORKSPACE_PATH").into());
    };
    path.as_str().ok_or_else(|| {
        // shortcut: only the relative and NUL checks run before the encoding here; Python also
        // refuses a non-normal root (WORKSPACE_PATH) or a parent with an escaped byte
        // (WORKSPACE_PARENT) first (upgrade if such a root ever matters).
        let first = path.code_points().next();
        if first != Some(u32::from('/')) || path.code_points().any(|c| c == 0) {
            JobError::store("WORKSPACE_PATH").into()
        } else {
            Box::new(Raised::new(
                ("builtins", "UnicodeEncodeError"),
                "surrogates not allowed",
            ))
        }
    })
}

/// A caller `str` the store reads as an identity: one with a lone surrogate matches none.
fn _text(value: &Value) -> &str {
    match value {
        Value::Str(text) => text.as_str().unwrap_or_default(),
        _ => "",
    }
}

fn refused(error: &Raised) -> RequestRejected {
    RequestRejected::new(workspace_failure(error))
}

/// py: `execution/_workspace.py:64`
pub fn create_workspace(
    root: &Value,
    budget_bytes: &Value,
) -> Result<std::sync::Arc<crate::execution::_workspace::WorkspaceRef>, RequestRejected> {
    let path = _root(root)?;
    let budget = match budget_bytes {
        Value::None => return Err(refuse("PIE-R1001", "PUBLIC_WORKSPACE_BUDGET")),
        // An int past i64 is outside the store's budget bounds either way.
        Value::Int(n) => n.decimal_unlimited().parse::<i64>().unwrap_or(i64::MAX),
        _ => return Err(refuse("PIE-R1002", "PUBLIC_WORKSPACE_BUDGET")),
    };
    let created = || -> Result<WorkspaceRef, Box<Raised>> {
        let workspace = private::create_workspace(
            _store_root(&path)?,
            budget,
            Number::Float(5.0),
            private::FORMAT_V8,
        )?;
        let reference = WorkspaceRef {
            root: workspace.root.clone(),
            identity: workspace.identity.clone(),
        };
        workspace.close()?;
        Ok(reference)
    };
    created()
        .map(std::sync::Arc::new)
        .map_err(|error| refused(&error))
}

/// py: `execution/_workspace.py:94`
pub fn open_workspace(
    root: &Value,
    expected_identity: &Value,
) -> Result<std::sync::Arc<crate::execution::_workspace::WorkspaceRef>, RequestRejected> {
    let path = _root(root)?;
    match expected_identity {
        Value::None => return Err(refuse("PIE-R1001", "PUBLIC_WORKSPACE_IDENTITY")),
        Value::Str(_) => {}
        _ => return Err(refuse("PIE-R1002", "PUBLIC_WORKSPACE_IDENTITY")),
    }
    let opened = || -> Result<WorkspaceRef, Box<Raised>> {
        let workspace = private::open_workspace(
            _store_root(&path)?,
            _text(expected_identity),
            Number::Float(5.0),
        )?;
        let checked = if matches!(&*workspace.format, private::FORMAT_V7 | private::FORMAT_V8) {
            Ok(WorkspaceRef {
                root: workspace.root.clone(),
                identity: workspace.identity.clone(),
            })
        } else {
            Err(JobError::store("WORKSPACE_FORMAT").into())
        };
        // A close failure replaces the result, as Python's `finally` does.
        workspace.close()?;
        checked
    };
    opened()
        .map(std::sync::Arc::new)
        .map_err(|error| refused(&error))
}

/// py: `execution/_workspace.py:120`
pub fn new_operation() -> String {
    pietto_jobs::_project::project_job_store::new_operation()
}

/// py: `execution/_workspace.py:125`
pub fn operation_result(
    workspace: &Value,
    operation: &Value,
) -> Result<Option<std::sync::Arc<crate::execution::_workspace::OperationReply>>, RequestRejected> {
    let Value::Object(Instance::WorkspaceRef(workspace)) = workspace else {
        return Err(refuse("PIE-R1002", "PUBLIC_WORKSPACE_REFERENCE"));
    };
    match operation {
        Value::None => return Err(refuse("PIE-R1001", "PUBLIC_OPERATION_REQUIRED")),
        Value::Str(_) => {}
        _ => return Err(refuse("PIE-R1002", "PUBLIC_OPERATION_TYPE")),
    }
    let read = || -> Result<Option<std::sync::Arc<OperationReply>>, Box<Raised>> {
        let opened =
            private::open_workspace(&workspace.root, &workspace.identity, Number::Float(5.0))?;
        let value = store::query_operation(&opened, _text(operation), None, None);
        opened.close()?;
        Ok(value?.map(|value| std::sync::Arc::new(_reply(&value))))
    };
    read().map_err(|error| refused(&error))
}

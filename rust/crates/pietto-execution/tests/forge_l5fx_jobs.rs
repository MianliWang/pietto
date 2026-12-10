//! L5 forge ports of the jobs group's public saved-result tests (L5-FORGE-INDEX §3-§4): the
//! refusals `pietto.execution`'s saved reads and verified exports own, over the jobs group's
//! fixtures (`pietto-jobs/tests/forge`, included by path) and the controlled source the
//! `forge-seam` feature puts behind the runtime's owner (`_controlled_postgres_source`).
//!
//! One submodule per Python test file; each test's first doc line names its Python original.
#![cfg(unix)]

use std::sync::Arc;

use pietto_execution::execution::_errors::RequestRejected;
use pietto_execution::execution::_workspace::{WorkspaceRef, new_operation};
use pietto_execution::py::{Instance, Value};
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;

use crate::forge;

#[path = "forge_l5fx_jobs/test_execution_api_saved_read.rs"]
mod test_execution_api_saved_read;
#[path = "forge_l5fx_jobs/test_execution_api_verified_export.rs"]
mod test_execution_api_verified_export;
#[path = "forge_l5fx_jobs/test_execution_public_journey.rs"]
mod test_execution_public_journey;

/// A Python `str`.
fn s(text: &str) -> Value {
    Value::Str(pyvalue::PyStr::from(text))
}

/// A Python `int`.
fn int(n: i64) -> Value {
    Value::Int(pyvalue::PyInt::from(n))
}

/// `execution.new_operation()`.
fn op() -> Value {
    s(&new_operation())
}

/// `WorkspaceRef(root, identity)`.
fn reference(root: &str, identity: &str) -> Value {
    Value::Object(Instance::WorkspaceRef(Arc::new(WorkspaceRef {
        root: root.to_owned(),
        identity: identity.to_owned(),
    })))
}

/// `_workspace()`: a reference to a root no call may open (`object.__new__` + `__setattr__`).
fn not_opened() -> Value {
    reference("/not-opened", &format!("ws-{}", "0".repeat(32)))
}

/// `kind-` and 32 zeros.
fn zeros(kind: &str) -> Value {
    s(&format!("{kind}-{}", "0".repeat(32)))
}

/// `(refused.value.code, refused.value.detail)`.
#[track_caller]
fn refusal<T: std::fmt::Debug>(result: Result<T, RequestRejected>) -> (String, Option<String>) {
    let failure = result.expect_err("a RequestRejected").failure;
    (failure.code, failure.detail)
}

/// The case's public reference.
fn case_reference(case: &forge::SavedResultCase) -> Value {
    reference(&case.workspace.root, &case.workspace.identity)
}

/// A compiled-schema value as the caller passes it (`compatibility[-1]`, a tuple of them).
fn compiled(value: &CompiledValue) -> Value {
    match value {
        CompiledValue::Int(n) => int(*n),
        CompiledValue::Str(text) => s(text),
        other => panic!("{other:?}"),
    }
}

/// `values` as a tuple.
fn values(case: &forge::SavedResultCase) -> Value {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    let value = |value: &PyValue| match value {
        PyValue::Int(n) => Value::Int(n.clone()),
        other => panic!("{other:?}"),
    };
    Value::Tuple(case.user_values.iter().map(value).collect())
}

/// The supported compatibility.
fn supported() -> &'static [CompiledValue] {
    forge::supported()
}

/// `case.workspace.close()` (the fixture's `finally`).
fn close(case: forge::SavedResultCase) {
    case.workspace.close().expect("workspace.close");
}

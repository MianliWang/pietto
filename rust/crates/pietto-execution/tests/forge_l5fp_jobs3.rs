//! L5 forge ports of the switch-visible jobs rows (`stage2/prep/l5texec1/forge.tsv`): the
//! stored batches a saved read and a verified export hand out, over the jobs group's fixtures
//! (`pietto-jobs/tests/forge`, included by path) and the controlled source the `forge-seam`
//! feature puts behind the runtime's owner (`_controlled_postgres_source`); and the close
//! handles' projection of a pending close's failure (the seam's `PENDING_CLOSE`).
//!
//! One submodule per Python test file; each test's first doc line names its Python original.
#![cfg(unix)]

use std::sync::{Arc, Mutex};

use pietto_execution::execution::_handle::{Managed, ResultBatch};
use pietto_execution::execution::_workspace::{WorkspaceRef, new_operation};
use pietto_execution::py::{Instance, Value};
use pietto_jobs as jobs;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;

use crate::forge;

#[path = "forge_l5fp_jobs3/test_execution_api_live_relay.rs"]
mod test_execution_api_live_relay;
#[path = "forge_l5fp_jobs3/test_execution_api_save.rs"]
mod test_execution_api_save;
#[path = "forge_l5fp_jobs3/test_execution_api_saved_read.rs"]
mod test_execution_api_saved_read;
#[path = "forge_l5fp_jobs3/test_execution_api_verified_export.rs"]
mod test_execution_api_verified_export;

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

/// `_pietto_jobs_public_cases.NULL_FIRST_ROWS`: saved rows whose first member holds a NULL in
/// its first row only.
const NULL_FIRST_ROWS: [(i64, Option<i64>); 3] = [(2, None), (2, Some(3)), (3, Some(4))];

/// `completed_saved_result(tmp_path, patch, rows)`, its workspace closed (the installed route
/// opens the workspace itself).
fn saved(tag: &str, rows: [(i64, Option<i64>); 3]) -> Option<forge::SavedResultCase> {
    let case = forge::completed_saved_result_rows(tag, rows)?;
    case.workspace.close().expect("workspace.close");
    Some(case)
}

/// The case's public reference.
fn case_reference(case: &forge::SavedResultCase) -> Value {
    Value::Object(Instance::WorkspaceRef(Arc::new(WorkspaceRef {
        root: case.workspace.root.clone(),
        identity: case.workspace.identity.clone(),
    })))
}

/// `compatibility[-1]` as the caller passes it.
fn compiled(case: &forge::SavedResultCase) -> Value {
    match case.trust.2.last().expect("compatibility") {
        CompiledValue::Int(n) => int(*n),
        CompiledValue::Str(text) => s(text),
        other => panic!("{other:?}"),
    }
}

/// `case.user_values` as a tuple.
fn values(case: &forge::SavedResultCase) -> Value {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    let value = |value: &PyValue| match value {
        PyValue::Int(n) => Value::Int(n.clone()),
        other => panic!("{other:?}"),
    };
    Value::Tuple(case.user_values.iter().map(value).collect())
}

/// A batch's stored managed batch (a saved read's and a verified export's are `ManagedBatch`es).
fn stored(batch: &ResultBatch) -> &pietto_execution::execution::_handle::Stored {
    match &batch._managed {
        Managed::Stored(stored) => stored,
        Managed::DuckDB(_) => panic!("a stored batch"),
    }
}

/// `copy.copy(batch)`: the shell's `__copy__`, a new batch over the same managed batch.
fn copied(batch: &ResultBatch) -> Arc<ResultBatch> {
    let twin = pietto_execution::execution::_handle::_batch(batch._managed.clone());
    if batch.closed() {
        twin.close();
    }
    twin
}

/// One column as `batch_layout` reads it from PyArrow: null count, offset and each buffer's
/// bytes (hex).
type Column = (usize, usize, Option<String>, String);

/// `cases.batch_layout(pa.record_batch(batch))` and the batch's `nbytes`, from the columns the
/// shell exports (`arrow_ffi::array_capsules`: the window's `ArrayData`, through arrow-rs'
/// `FFI_ArrowArray::new`). Each column here is int64, so PyArrow's import reads its data buffer
/// up to `(offset + length) * 8` bytes and its bitmap up to `ceil((offset + length) / 8)`; the
/// export hands out the bitmap buffer itself where its offset is the array's (`align_nulls`),
/// which every window asserts. `nbytes` counts the ranges the columns reference.
fn layout(batch: &ResultBatch) -> (usize, Vec<Column>) {
    let mut nbytes = 0;
    let columns = (stored(batch).window.iter())
        .map(|data| {
            let (offset, length) = (data.offset(), data.len());
            assert_eq!(data.data_type(), &arrow_schema::DataType::Int64);
            let bitmap = data.nulls().map(|nulls| {
                assert_eq!(nulls.offset(), offset, "the bitmap exported as it is");
                nbytes += (offset + length).div_ceil(8) - offset / 8;
                hex(&nulls.buffer().as_slice()[..(offset + length).div_ceil(8)])
            });
            nbytes += length * 8;
            let values = hex(&data.buffers()[0].as_slice()[..(offset + length) * 8]);
            (data.null_count(), offset, bitmap, values)
        })
        .collect();
    (nbytes, columns)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `i64(*values)`: little-endian int64s, hex.
fn i64s(values: &[i64]) -> String {
    hex(&values
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect::<Vec<_>>())
}

/// A column of `batch_layout`.
fn column(nulls: usize, offset: usize, bitmap: Option<&str>, data: &[i64]) -> Column {
    (nulls, offset, bitmap.map(str::to_owned), i64s(data))
}

/// The forged pending of a close-handle test: its runtime already closed, so its own close
/// succeeds (Python's `Pending` counts its calls and raises on the first).
fn pending() -> jobs::_project::project_public_jobs::PendingClose {
    jobs::_project::project_public_jobs::PendingClose {
        runtime: Mutex::new(None),
        handle: String::new(),
    }
}

/// Arm this thread's next `PendingClose.close` to raise `RuntimeError(secret)`.
fn arm(secret: &str) {
    use jobs::_project::forge_seam::PENDING_CLOSE;
    use jobs::_project::project_job_workspace::JobError;
    use pietto_plan::_project::project_sql_plan::Raised;
    let error = JobError::Raised(Raised::new("RuntimeError", secret));
    PENDING_CLOSE.with_borrow_mut(|(_, armed)| *armed = Some(error));
}

/// This thread's `PendingClose.close` calls (`pending.calls`).
fn pending_closes() -> usize {
    jobs::_project::forge_seam::PENDING_CLOSE.with_borrow(|(calls, _)| *calls)
}

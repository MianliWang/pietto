//! Mirror of `pietto.execution._verified_export` (`src/pietto/execution/_verified_export.py`, 184 lines; Pietto 191f0eed).
#![allow(clippy::too_many_arguments)] // Python signatures kept (RS-6)

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use pietto_jobs::_project::project_job_capture::{CheckedChunk, SnapshotReader};
use pietto_jobs::_project::project_job_replay::{self as replay, SavedReadAcceptance};
use pietto_jobs::_project::project_job_workspace::{self as private_workspace, Number, Workspace};
use pietto_jobs::_project::project_public_verified_export as composition;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pietto_results::_project::project_arrow_interop::manage_batch;
use pietto_results::_project::project_arrow_result::Carrier;
use pietto_results::_project::project_arrow_result::{BatchLimits, bind_arrow};
use rustix::process::{Pid, getpid};

use crate::execution::_errors::{Raised, RequestRejected, failure, workspace_failure};
use crate::execution::_handle::{_batch, Managed, ResultBatch};
use crate::execution::_saved::{_named, _parameters};
use crate::execution::_saved_read::{_accepted_compatibility, _refused, Restated};
use crate::py::{Instance, Value};

/// py: `execution/_verified_export.py:21`: one process-local fixed snapshot reader; exhaustion
/// is local scope only. Single-threaded, as the reader it holds.
#[derive(Debug)]
pub struct VerifiedExport {
    pub _workspace: Workspace,
    pub _acceptance: Arc<SavedReadAcceptance>,
    pub _reader: SnapshotReader,
    pub _position: Cell<i64>,
    pub _member: Cell<i64>,
    pub _offset: Cell<i64>,
    pub _closed: Cell<bool>,
    pub _held: RefCell<Option<((Pid, i64), Arc<CheckedChunk>)>>,
}
impl PartialEq for VerifiedExport {
    /// The dataclass compares its workspace, acceptance and reader by identity, and no two
    /// exports share them.
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for VerifiedExport {}
impl std::hash::Hash for VerifiedExport {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl VerifiedExport {
    /// py: line 33
    ///
    /// # Errors
    /// Always (`TypeError` with this text).
    pub fn __reduce_ex__(_protocol: &crate::py::Value) -> Result<std::convert::Infallible, String> {
        Err("VerifiedExport cannot be pickled or copied".to_owned())
    }
    /// py: line 36
    #[must_use]
    pub fn __iter__(&self) -> &Self {
        self
    }
    /// py: line 39: the next batch, or `None` where Python raises `StopIteration`.
    ///
    /// # Errors
    /// What failed reading the snapshot, as `workspace_failure` (the export is released).
    pub fn __next__(&self) -> Result<Option<Arc<ResultBatch>>, RequestRejected> {
        if self._closed.get() {
            return Ok(None);
        }
        let (position, member, offset) =
            (self._position.get(), self._member.get(), self._offset.get());
        let acceptance = &self._acceptance;
        if position >= acceptance.extent {
            self.close()?;
            return Ok(None);
        }
        let step = || -> Result<_, Box<Raised>> {
            replay::_accepted(acceptance)?;
            self._reader._use()?;
            let key = (getpid(), member);
            let held = self._held.borrow().clone();
            let item = match held {
                Some((held_key, item)) if held_key == key => item,
                _ => {
                    *self._held.borrow_mut() = None;
                    let index = usize::try_from(member).unwrap_or(usize::MAX);
                    let item = Arc::new(self._reader.read(index)?);
                    *self._held.borrow_mut() = Some((key, item.clone()));
                    item
                }
            };
            let [batch] = item.table.as_slice() else {
                return Err(Box::new(Raised::new(
                    ("builtins", "RuntimeError"),
                    "VERIFIED_EXPORT_BATCH",
                )));
            };
            let length = item.stop - item.start;
            let rows = acceptance
                .batch_rows
                .min(length - offset)
                .min(acceptance.extent - position);
            // `RecordBatch.slice` as PyArrow clamps it.
            let total = batch.num_rows();
            let from = usize::try_from(offset).unwrap_or(0).min(total);
            let take = usize::try_from(rows).unwrap_or(0).min(total - from);
            let binding = bind_arrow(&self._reader.output.binding, None, None, None, None, None)?;
            // The slice keeps its member's buffers in its window, as PyArrow's does.
            let managed = manage_batch(
                &binding,
                &Carrier::from(batch).slice(from, take),
                None,
                &BatchLimits::default(),
            )?;
            Ok((managed, rows, length))
        };
        match step() {
            Ok((managed, rows, length)) => {
                let (mut next_member, mut next_offset) = (member, offset + rows);
                if next_offset == length {
                    (next_member, next_offset) = (member + 1, 0);
                    *self._held.borrow_mut() = None;
                }
                self._position.set(position + rows);
                self._member.set(next_member);
                self._offset.set(next_offset);
                let batch = managed._batch.expect("a new managed batch holds its batch");
                Ok(Some(_batch(Managed::Stored(batch))))
            }
            Err(error) => {
                let refusal = workspace_failure(&error);
                let _ = self._release();
                Err(RequestRejected::new(refusal))
            }
        }
    }
    /// py: line 92
    ///
    /// # Errors
    /// The workspace's close.
    pub fn _release(&self) -> Result<(), Box<Raised>> {
        if !self._closed.replace(true) {
            *self._held.borrow_mut() = None;
            self._reader.close();
            self._workspace.close()?;
        }
        Ok(())
    }
    /// py: line 109
    ///
    /// # Errors
    /// The release's failure, as `workspace_failure`.
    pub fn close(&self) -> Result<(), RequestRejected> {
        self._release()
            .map_err(|error| RequestRejected::new(workspace_failure(&error)))
    }
    /// py: line 118
    #[must_use]
    pub fn __enter__(&self) -> &Self {
        self
    }
    /// py: line 121
    ///
    /// # Errors
    /// As [`VerifiedExport::close`].
    pub fn __exit__(&self) -> Result<bool, RequestRejected> {
        self.close()?;
        Ok(false)
    }
}

/// py: `execution/_verified_export.py:126`. The arguments the checks do not read pass to the
/// private export as `Restated` forms them; `supported` is `supported_compatibility()`.
///
/// # Errors
/// PIE-R1002 for the workspace, the parameters or the compatibility; the store's refusals, as
/// `workspace_failure`.
pub fn verified_export(
    workspace: &Value,
    job: &Value,
    generation: &Value,
    checkpoint: &Value,
    scope: &Value,
    extent: &Value,
    purpose: &Value,
    route: &Value,
    values: &Value,
    expected_pin: &Value,
    accepted_producer: &Value,
    accepted_compatibility: &Value,
    seconds: &Value,
    batch_rows: &Value,
    parameters: &Value,
    supported: &[CompiledValue],
) -> Result<VerifiedExport, RequestRejected> {
    let Value::Object(Instance::WorkspaceRef(workspace)) = workspace else {
        return Err(RequestRejected::new(failure(
            "PIE-R1002",
            Some("PUBLIC_WORKSPACE_REFERENCE"),
            None,
            None,
            None,
        )));
    };
    let named = _parameters(parameters)?;
    let named = _named(named.as_deref());
    let r = Restated::new(
        job,
        generation,
        checkpoint,
        scope,
        extent,
        purpose,
        route,
        values,
        expected_pin,
        accepted_producer,
        seconds,
        batch_rows,
    );
    let opened =
        private_workspace::open_workspace(&workspace.root, &workspace.identity, Number::Float(5.0))
            .map_err(|error| _refused(&error))?;
    // A RequestRejected passes as raised (Python leaves the workspace to the collector).
    let compatibility = _accepted_compatibility(accepted_compatibility)?;
    let opened_export = composition::open_verified_export(
        &opened,
        r.job,
        r.generation,
        r.checkpoint,
        r.scope,
        r.extent,
        &r.purpose,
        r.route,
        &r.values,
        r.expected_pin,
        r.accepted_producer,
        &compatibility,
        r.seconds,
        r.batch_rows,
        named.as_ref(),
        supported,
    );
    match opened_export {
        Ok((acceptance, reader)) => Ok(VerifiedExport {
            _workspace: opened,
            _acceptance: acceptance,
            _reader: reader,
            _position: Cell::new(0),
            _member: Cell::new(0),
            _offset: Cell::new(0),
            _closed: Cell::new(false),
            _held: RefCell::new(None),
        }),
        Err(error) => {
            let _ = opened.close();
            Err(_refused(&error))
        }
    }
}

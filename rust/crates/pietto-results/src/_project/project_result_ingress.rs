//! Mirror of `pietto._project.project_result_ingress` (`src/pietto/_project/project_result_ingress.py`, 47 lines; Pietto 191f0eed).
//!
//! Explicit finite ingress; checking, ownership and completion stay with S08-S10. A source
//! moves in, so before acceptance a refused one is dropped (closed, which cannot fail) whether
//! or not it was opened internally; after acceptance the returned managed stream owns cleanup.

use std::sync::Arc;

use crate::_project::project_arrow_interop::{
    _capture, _lease_capture, _manage_accepted_reader, Lease, ManagedStream,
};
use crate::_project::project_arrow_result::ArrowResultBinding;
use crate::_project::project_result_contract::Raise;
use crate::_project::project_result_reader::{FiniteReaderLimits, Source, open_finite_reader};

/// py: `_project/project_result_ingress.py:15`
pub use crate::_project::project_arrow_interop::build_managed_batch as ingest_rows;

/// py: `_project/project_result_ingress.py:16`
pub use crate::_project::project_arrow_interop::manage_batch as ingest_batch;

/// py: `_project/project_result_ingress.py:19`
pub fn ingest_reader(
    binding: &Arc<ArrowResultBinding>,
    source: Source,
    expected_rows: Option<i64>,
    limits: &FiniteReaderLimits,
    lease: Option<Lease<'_>>,
) -> Result<ManagedStream, Raise> {
    _ingest_reader(binding, source, expected_rows, limits, lease)
}

/// py: `_project/project_result_ingress.py:30` (`owned` has no counterpart: see the module note)
pub fn _ingest_reader(
    binding: &Arc<ArrowResultBinding>,
    source: Source,
    expected_rows: Option<i64>,
    limits: &FiniteReaderLimits,
    lease: Option<Lease<'_>>,
) -> Result<ManagedStream, Raise> {
    let captured = _capture(binding)?;
    let borrowed = _lease_capture(lease, binding)?;
    let accepted = open_finite_reader(binding, source, expected_rows, limits)?;
    _manage_accepted_reader(accepted, captured, borrowed)
}

//! Port traits defined in `pietto-results` (crate-dag section 4): a lower crate calls an upper one through a trait the upper crate implements; the composition root passes the implementation in the per-call context (no globals).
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

use crate::_project::project_result_contract::Raise;
use crate::_project::project_result_output::Upward;
use pietto_emit::_project::project_sql_emission_contract::BoundField;
use pietto_emit::_project::project_sql_emission_inspection::{
    InspectionArtifact, InspectionColumn, InspectionRequest,
};
use pietto_plan::_project::project_sql_plan::{ProjectSQLPort, Raised};

/// One column `verify_projection` returns, an exec `ExecutionSourceColumn`: the fields results
/// reads, and the column itself (`column`), which Python's `is` compares.
pub struct ProjectionColumn {
    pub ordinal: i64,
    /// `column.export` when it is a project port; None for any other object.
    pub export: Option<Arc<ProjectSQLPort>>,
    pub label: String,
    pub source_field: Arc<BoundField>,
    pub column: Upward,
}

/// The methods of [`UpwardObject`], apart from its auto traits: `EmissionArtifactMethods` says why.
pub trait UpwardObjectMethods {
    fn checks(&self) -> &dyn ExecutionChecks;
}
/// An object of a crate above this one that this crate holds as an [`Upward`] (exec's execution
/// binding, guard preparation or projection). It names the implementation of the port its own
/// crate provides, so this crate calls up only through an object that crate made (Python's lazy
/// import of the owning module).
pub trait UpwardObject: UpwardObjectMethods + std::any::Any + Send + Sync {}

/// Port `ExecutionChecks`: implemented in `pietto-exec`.
pub trait ExecutionChecks: Send + Sync {
    /// `pietto._project.project_execution.pinned_modules` (called from `project_arrow_result:104`)
    /// (`pins` are (distribution, version, module or None), `required_origins` (distribution,
    /// version, module)): `ExecutionError` EXECUTION_DEPENDENCY_MISSING or `version_error`, or
    /// the import failure, unchanged.
    fn pinned_modules(
        &self,
        pins: &[(&str, &str, Option<&str>)],
        version_error: &str,
        required_origins: &[(&str, &str, &str)],
    ) -> Result<(), Raised>;
    /// `pietto._project.project_execution_binding_verification.verify_binding` (called from `project_result_output:226`):
    /// `verify_binding(binding)` (a BindingError, or BINDING_AUTHORITY when `binding` is not an
    /// execution binding), then whether `binding.artifact is artifact and binding.guarded is
    /// guarded` (the caller's OUTPUT_BINDING check; the binding's roots stay in exec).
    fn verify_binding(
        &self,
        binding: &Upward,
        artifact: &InspectionArtifact,
        guarded: Option<&Upward>,
    ) -> Result<bool, Raised>;
    /// `pietto._project.project_execution_projection.verify_projection` (called from `project_result_binding:119`):
    /// the projection's own columns (EXECUTION_PROJECTION_ROOT, also for an object that is not an
    /// execution projection, or EXECUTION_PROJECTION_COLUMNS, as `ResultError`).
    fn verify_projection(
        &self,
        projection: &Upward,
        artifact: &InspectionArtifact,
    ) -> Result<Vec<ProjectionColumn>, Raise>;
    /// `pietto._project.project_guard_preparation.inspect_pending` (called from `project_result_output:102`):
    /// the pending view's `request` and `columns` (a GuardPreparationError, or
    /// GUARD_PREPARATION_ROOT when `preparation` is not a guarded preparation).
    fn inspect_pending(
        &self,
        preparation: &Upward,
        artifact: &InspectionArtifact,
    ) -> Result<(InspectionRequest, Vec<InspectionColumn>), Raised>;
}

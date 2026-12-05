//! Port traits defined in `pietto-compiled` (crate-dag section 4): a lower crate calls an upper one through a trait the upper crate implements; the composition root passes the implementation in the per-call context (no globals).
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

/// Implements `pietto_emit::ports::CompiledEmissionCheck`.
pub struct CompiledEmissionCheckImpl;
impl pietto_emit::ports::CompiledEmissionCheck for CompiledEmissionCheckImpl {
    fn verify_compiled_emission(
        &self,
        artifact: &std::sync::Arc<
            pietto_emit::_project::project_sql_emission::CompiledEmissionArtifactBase,
        >,
        request: &std::sync::Arc<
            pietto_emit::_project::project_sql_emission_contract::CompiledPreparedEmission,
        >,
    ) -> Result<(), pietto_project_base::_project::project_compiled_schema::SchemaError> {
        // Emission inspection takes only an exact `CompiledEmissionArtifact` (no guard scope).
        crate::_project::project_compiled_verification::verify_compiled_emission::<NoExec>(
            artifact, request, None,
        )
    }
}

/// Implements `pietto_project_core::ports::DescriptionCheck`, over the execution port the
/// composition root passes (`identifier`).
pub struct DescriptionCheckImpl<E>(pub E);
impl<E: ExecArtifactPort> pietto_project_core::ports::DescriptionCheck for DescriptionCheckImpl<E> {
    fn verify_description(
        &self,
        value: &pietto_project_base::_project::project_compiled_schema::Description,
    ) -> Result<(), pietto_project_base::_project::project_compiled_schema::SchemaError> {
        crate::_project::project_compiled_verification::verify_description(value, &self.0)
    }
}

/// Port `ExecArtifactPort`: implemented in `pietto-exec`.
pub trait ExecArtifactPort: Send + Sync {
    /// `pietto._project.project_execution_template.BindingError` (`project_compiled_build:2993`)
    type BindingError;
    /// `pietto._project.project_guard_preparation.CompiledGuardedArtifact` (`project_compiled_lowering:1429`, `project_compiled_verification:4945`)
    type CompiledGuardedArtifact;
    /// `pietto._project.project_guard_preparation.CompiledPendingGuardScope` (`project_compiled_lowering:1429`)
    type CompiledPendingGuardScope;
    /// `pietto._project.project_guard_preparation.GuardedArtifact` (`project_compiled_build:2992`)
    type GuardedArtifact;
    /// `pietto._project.project_guard_preparation.GuardedPreparation`: `build_compiled`'s `guarded`.
    type GuardedPreparation;
    /// `pietto._project.project_execution_binding_verification.inspect` (called from `project_compiled_build:64`, `project_compiled_verification:3343`)
    /// of a live artifact, or with `guarded` its pending inspection (`inspect_pending`, whose
    /// preparation holds this artifact): the labels of the view's `columns`.
    fn inspect(
        &self,
        artifact: &pietto_emit::_project::project_sql_emission::EmissionArtifactBase,
        guarded: Option<&Self::GuardedPreparation>,
    ) -> Result<Vec<String>, Self::BindingError>;
    /// `pietto._project.project_execution_source.identifier` (called from `project_compiled_verification:2002`)
    /// `Err` holds the `SourceAdmissionError` category (`SOURCE_IDENTIFIER`).
    fn identifier(&self, value: &str, family: &str) -> Result<String, String>;
    /// `pietto._project.project_guard_preparation.verify_scope` (called from `project_compiled_verification:4945`)
    /// of a compiled guarded root's scope, given by its parts (exec owns `CompiledPendingGuardScope`
    /// and `CompiledGuardedArtifact`: `_emit_compiled` returns the parts, exec wraps them).
    /// `Err` is the raised refusal (`GuardPreparationError` and its category).
    fn verify_scope(
        &self,
        request: &std::sync::Arc<
            pietto_emit::_project::project_sql_emission_contract::CompiledPreparedEmission,
        >,
        obligations: &[std::sync::Arc<
            pietto_plan::_project::project_sql_plan::CompiledSQLSingleMatch,
        >],
        enforcement: &[std::sync::Arc<
            pietto_plan::_project::project_sql_plan::CompiledSQLSingleMatch,
        >],
    ) -> Result<(), pietto_plan::_project::project_sql_plan::Raised>;
    /// `pietto._project.project_refinement.RefinedQuery`: `build_compiled`'s `refinement`.
    type RefinedQuery;
    /// `pietto._project.project_refinement_verification.verify_refinement` (called from `project_compiled_build:77`, `project_compiled_verification:4894`)
    /// of `value`; `Err` is its raised refusal. `Ok` holds what the export and its check read of
    /// `value` next, `root` being `value.original is artifact and value.output.guarded is guarded`.
    fn verify_refinement(
        &self,
        value: &Self::RefinedQuery,
        artifact: &pietto_emit::_project::project_sql_emission::EmissionArtifactBase,
        guarded: Option<&Self::GuardedPreparation>,
    ) -> Result<Refinement, pietto_plan::_project::project_sql_plan::Raised>;
}

/// What `_Export` and `verify_export` read of a verified `RefinedQuery`.
pub struct Refinement {
    /// `refinement.original is artifact and refinement.output.guarded is guarded`
    pub root: bool,
    /// `refinement.policy.choice`
    pub choice: String,
    /// Per `refinement.sources`: its `source` (one of `artifact.request.sources`) and its
    /// provider record's values after the source address (provider, version, revision,
    /// `(registry_namespace, registry_name)`, definition, token columns, role, guarantee).
    pub sources: Vec<(
        std::sync::Arc<pietto_emit::_project::project_sql_emission_contract::BoundSource>,
        Vec<pietto_project_base::_project::project_compiled_schema::Value>,
    )>,
}

/// The type parameter of code that never calls the execution port: `_Export`'s associated
/// producer functions, an unguarded emission check, and tests that emit unguarded roots only.
pub struct NoExec;
impl ExecArtifactPort for NoExec {
    type BindingError = ();
    type CompiledGuardedArtifact = ();
    type CompiledPendingGuardScope = ();
    type GuardedArtifact = ();
    type GuardedPreparation = ();
    type RefinedQuery = ();
    fn inspect(
        &self,
        _: &pietto_emit::_project::project_sql_emission::EmissionArtifactBase,
        _: Option<&()>,
    ) -> Result<Vec<String>, ()> {
        unreachable!("never called")
    }
    fn identifier(&self, _: &str, _: &str) -> Result<String, String> {
        unreachable!("never called")
    }
    fn verify_scope(
        &self,
        _: &std::sync::Arc<
            pietto_emit::_project::project_sql_emission_contract::CompiledPreparedEmission,
        >,
        _: &[std::sync::Arc<pietto_plan::_project::project_sql_plan::CompiledSQLSingleMatch>],
        _: &[std::sync::Arc<pietto_plan::_project::project_sql_plan::CompiledSQLSingleMatch>],
    ) -> Result<(), pietto_plan::_project::project_sql_plan::Raised> {
        unreachable!("never called")
    }
    fn verify_refinement(
        &self,
        _: &(),
        _: &pietto_emit::_project::project_sql_emission::EmissionArtifactBase,
        _: Option<&()>,
    ) -> Result<Refinement, pietto_plan::_project::project_sql_plan::Raised> {
        unreachable!("never called")
    }
}

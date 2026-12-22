//! Implementations of lower crates' port traits (crate-dag section 4).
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

use crate::_project::project_execution::{Origin, Pin};
use crate::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
use pietto_emit::_project::project_sql_emission_inspection::{
    InspectionArtifact, InspectionColumn, InspectionRequest,
};
use pietto_emit::_project::project_sql_emission_results::PortObject;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_results::_project::project_result_contract::{Raise, fail};
use pietto_results::_project::project_result_output::Upward;

/// Implements `pietto_compiled::ports::ExecArtifactPort`.
pub struct ExecArtifactPortImpl;
impl pietto_compiled::ports::ExecArtifactPort for ExecArtifactPortImpl {
    type BindingError = std::sync::Arc<crate::_project::project_execution_template::BindingError>;
    type CompiledGuardedArtifact =
        std::sync::Arc<crate::_project::project_guard_preparation::CompiledGuardedArtifact>;
    type CompiledPendingGuardScope =
        std::sync::Arc<crate::_project::project_guard_preparation::CompiledPendingGuardScope>;
    type GuardedArtifact =
        std::sync::Arc<crate::_project::project_guard_preparation::GuardedArtifact>;
    type GuardedPreparation =
        std::sync::Arc<crate::_project::project_guard_preparation::GuardedPreparation>;
    type RefinedQuery = std::sync::Arc<crate::_project::project_refinement::RefinedQuery>;
    fn inspect(
        &self,
        artifact: &pietto_emit::_project::project_sql_emission::EmissionArtifactBase,
        guarded: Option<&Self::GuardedPreparation>,
    ) -> Result<Vec<String>, Self::BindingError> {
        use crate::_project::project_guard_preparation::inspect_pending;
        use crate::py::ArtifactFields;
        // `inspect(artifact, guarded)`: the labels of the view's columns. Its refusals (the
        // ValueError family, GuardPreparationError among them) are BINDING_ARTIFACT.
        let checked = match guarded {
            None => {
                pietto_emit::_project::project_sql_emission_inspection::inspect_project_columns(
                    artifact,
                )
                .is_ok()
            }
            // `inspect_pending(guarded, artifact)`: the preparation must hold this artifact.
            Some(preparation) => {
                matches!(preparation.artifact.fields(), ArtifactFields::Project(base)
                    if std::ptr::eq(base, artifact))
                    && inspect_pending(preparation, &preparation.artifact).is_ok()
            }
        };
        if !checked {
            return Err(std::sync::Arc::new(
                crate::_project::project_execution_template::BindingError::new("BINDING_ARTIFACT"),
            ));
        }
        Ok(pietto_compiled::_project::project_compiled_build::view_labels(artifact))
    }
    fn identifier(&self, value: &str, family: &str) -> Result<String, String> {
        crate::_project::project_execution_source::identifier(value, family).map_err(|e| e.0)
    }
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
    ) -> Result<(), pietto_plan::_project::project_sql_plan::Raised> {
        use crate::_project::project_guard_preparation::{CompiledPendingGuardScope, verify_scope};
        use crate::py::{
            PendingGuardScopeOrCompiledPendingGuardScope as Scope,
            PreparedEmissionOrCompiledPreparedEmission as Request,
        };
        let scope =
            Scope::CompiledPendingGuardScope(std::sync::Arc::new(CompiledPendingGuardScope {
                request: request.clone(),
                obligations: obligations.to_vec(),
                enforcement: enforcement.to_vec(),
            }));
        // The compiled branch reads no project arena.
        let ast = pietto_ast::ast_nodes::Ast::default();
        Ok(verify_scope(
            &ast,
            &scope,
            &Request::CompiledPreparedEmission(request.clone()),
        )?)
    }
    fn verify_refinement(
        &self,
        value: &Self::RefinedQuery,
        artifact: &pietto_emit::_project::project_sql_emission::EmissionArtifactBase,
        guarded: Option<&Self::GuardedPreparation>,
    ) -> Result<pietto_compiled::ports::Refinement, Raised> {
        use crate::py::ArtifactFields;
        use pietto_project_base::_project::project_compiled_schema::Value;
        crate::_project::project_refinement_verification::verify_refinement(value)?;
        let original = matches!(value.original.fields(), ArtifactFields::Project(base)
            if std::ptr::eq(base, artifact));
        let guarded_is = match (&value.output.guarded, guarded) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                std::ptr::addr_eq(std::sync::Arc::as_ptr(a), std::sync::Arc::as_ptr(b))
            }
            _ => false,
        };
        let s = |text: &str| Value::Str(text.to_owned());
        let sources = (value.sources.iter())
            .map(|r| {
                let tokens = r.token_columns.iter().map(|c| s(c)).collect();
                let values = vec![
                    s(&r.provider),
                    s(&r.version),
                    s(&r.revision),
                    Value::Tuple(vec![s(&r.registry_namespace), s(&r.registry_name)]),
                    s(&r.definition),
                    Value::Tuple(tokens),
                    s(&r.role),
                    s(&r.provider_guarantee),
                ];
                (r.source.clone(), values)
            })
            .collect();
        Ok(pietto_compiled::ports::Refinement {
            root: original && guarded_is,
            choice: value.policy.choice.clone(),
            sources,
        })
    }
}

/// `a is b` of an exec artifact and a results-held one (the same allocation; a compiled guarded
/// artifact is never a results inspection artifact).
pub(crate) fn is_artifact(a: &Artifact, b: &InspectionArtifact) -> bool {
    use std::sync::Arc;
    match (a, b) {
        (Artifact::EmissionArtifact(a), InspectionArtifact::Project(b)) => {
            std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b))
        }
        (Artifact::GuardedArtifact(a), InspectionArtifact::Project(b)) => {
            std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b))
        }
        (Artifact::CompiledEmissionArtifact(a), InspectionArtifact::Compiled(b)) => {
            Arc::ptr_eq(a, b)
        }
        (Artifact::CompiledGuardedArtifact(a), InspectionArtifact::Compiled(b)) => {
            Arc::ptr_eq(&a.base, b)
        }
        _ => false,
    }
}

/// Implements `pietto_results::ports::ExecutionChecks`.
pub struct ExecutionChecksImpl;

macro_rules! upward {
    ($($t:ty),*) => {$(
        impl pietto_results::ports::UpwardObject for $t {}
        impl pietto_results::ports::UpwardObjectMethods for $t {
            fn checks(&self) -> &dyn pietto_results::ports::ExecutionChecks {
                &ExecutionChecksImpl
            }
        }
    )*};
}
upward!(
    crate::_project::project_execution_template::ExecutionBinding,
    crate::_project::project_guard_preparation::GuardedPreparation,
    crate::_project::project_execution_projection::ExecutionProjection,
    crate::_project::project_execution_projection::ExecutionSourceColumn
);

/// An upward object as `Any`, for its exec type.
fn any(object: &Upward) -> std::sync::Arc<dyn std::any::Any + Send + Sync> {
    object.clone()
}
impl pietto_results::ports::ExecutionChecks for ExecutionChecksImpl {
    fn pinned_modules(
        &self,
        pins: &[Pin<'_>],
        version_error: &str,
        required_origins: &[Origin<'_>],
    ) -> Result<(), Raised> {
        crate::_project::project_execution::pinned_modules(pins, version_error, required_origins)
    }
    fn verify_binding(
        &self,
        binding: &Upward,
        artifact: &InspectionArtifact,
        guarded: Option<&Upward>,
    ) -> Result<bool, Raised> {
        use crate::_project::project_execution_binding_verification::{
            binding_error, verify_binding,
        };
        let binding = any(binding)
            .downcast::<crate::_project::project_execution_template::ExecutionBinding>()
            .map_err(|_| binding_error("BINDING_AUTHORITY"))?;
        verify_binding(&binding)?;
        let guarded_is = match (&binding.guarded, guarded) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                std::ptr::addr_eq(std::sync::Arc::as_ptr(a), std::sync::Arc::as_ptr(b))
            }
            _ => false,
        };
        Ok(is_artifact(&binding.artifact, artifact) && guarded_is)
    }
    fn verify_projection(
        &self,
        projection: &Upward,
        artifact: &InspectionArtifact,
    ) -> Result<Vec<pietto_results::ports::ProjectionColumn>, Raise> {
        use crate::_project::project_execution_projection::{
            _direct_columns, ExecutionProjection, verify_projection,
        };
        let held = |artifact: &InspectionArtifact| match artifact {
            InspectionArtifact::Project(a) => Artifact::EmissionArtifact(a.clone()),
            InspectionArtifact::Compiled(a) => Artifact::CompiledEmissionArtifact(a.clone()),
        };
        let Ok(projection) = any(projection).downcast::<ExecutionProjection>() else {
            _direct_columns(&held(artifact))?;
            return fail("EXECUTION_PROJECTION_ROOT");
        };
        // Python's identity check inside `verify_projection`: pass the projection's own artifact
        // when it is this one, else any other artifact (refused there as a foreign root).
        let artifact = if is_artifact(&projection.artifact, artifact) {
            projection.artifact.clone()
        } else {
            held(artifact)
        };
        Ok(verify_projection(&projection, &artifact)?
            .iter()
            .map(|column| pietto_results::ports::ProjectionColumn {
                ordinal: column.ordinal,
                export: match &column.export {
                    PortObject::Port(port) => Some(port.clone()),
                    _ => None,
                },
                label: column.label.clone(),
                source_field: column.source_field.clone(),
                column: column.clone() as Upward,
            })
            .collect())
    }
    fn inspect_pending(
        &self,
        preparation: &Upward,
        artifact: &InspectionArtifact,
    ) -> Result<(InspectionRequest, Vec<InspectionColumn>), Raised> {
        use crate::_project::project_guard_preparation::{GuardedPreparation, refused};
        use crate::py::PreparedEmissionOrCompiledPreparedEmission as R;
        let preparation = any(preparation)
            .downcast::<GuardedPreparation>()
            .map_err(|_| Raised::from(refused("GUARD_PREPARATION_ROOT")))?;
        // Python's identity check inside `inspect_pending`: pass the preparation's own artifact
        // when it is this one, else any other artifact (refused there after the preparation check).
        let artifact = if is_artifact(&preparation.artifact, artifact) {
            preparation.artifact.clone()
        } else {
            match artifact {
                InspectionArtifact::Project(a) => Artifact::EmissionArtifact(a.clone()),
                InspectionArtifact::Compiled(a) => Artifact::CompiledEmissionArtifact(a.clone()),
            }
        };
        let view =
            crate::_project::project_guard_preparation::inspect_pending(&preparation, &artifact)?;
        let request = match &view.request {
            R::PreparedEmission(r) => InspectionRequest::Project(r.clone()),
            R::CompiledPreparedEmission(r) => InspectionRequest::Compiled(r.clone()),
        };
        Ok((request, view.columns.clone()))
    }
}

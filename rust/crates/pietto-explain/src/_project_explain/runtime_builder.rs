//! Mirror of `pietto._project_explain.runtime_builder` (`src/pietto/_project_explain/runtime_builder.py`, 659 lines; Pietto 191f0eed).
//!
//! `frames` is the Python frames `_build_project_explain_runtime` (or `_lists_relation_columns`)
//! may push, its own included (`pietto_toml::RECURSION_LIMIT` minus its caller's stack depth); the
//! configuration and package loaders get `frames - 1`. An exception Python would let escape is
//! the `Err`.

use std::sync::Arc;

use pietto_capability::_project::capability_availability::PackageCapabilityRequirementBinding;
use pietto_capability::_project::capability_checking::PackageCapabilityRequirementsResult;
use pietto_capability::_project::capability_inspection::{
    CapabilityInspectionFactSet, build_capability_inspection,
};
use pietto_capability::_project::capability_matrix::{
    CapabilityCheckingTargetContext, PackageCapabilityCheckingMatrix,
    build_package_capability_checking_matrix,
};
use pietto_capability::_project::extension_catalog_availability::select_extension_catalog;
use pietto_capability::_project::extension_catalog_inspection::{
    ExtensionCatalogInspectionFactSet, build_extension_catalog_inspection,
};
use pietto_capability::_project::extension_signature_provider::{
    ExtensionSignatureProviderContext, ExtensionSignatureProviderSelectionOccurrence,
};
use pietto_capability::_project::package_capability_requirements::_package_capability_requirement_binding;
use pietto_capability::_project::package_extension_signature_selectors::_package_extension_signature_requirement_selectors;
use pietto_capability::_project::project_capability_environment::{
    _build_project_capability_environment, ProjectCapabilityEnvironmentAuthority,
    ProjectEvaluatedCapabilityTarget,
};
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_package::_project::config::load_project_config;
use pietto_package::_project::package_inspection::{
    _build_package_inspection_fact_set, PackageInspectionOutcome,
};
use pietto_package::_project::package_load_plan::_build_package_load_plan;
use pietto_package::_project::package_loader::_load_root_package;
use pietto_package::_project::package_locator::_locate_root_package;
use pietto_package::_project::package_rejection::{
    _diagnose_package_load_result, PackageRejectionDiagnostic, PackageRejectionProduct,
};
use pietto_package::py::{LoadedRootPackageOrVerifiedRootPackage, StrOrPath};
use pietto_project_core::_project::model::{ProjectDiscoveryError, ProjectDiscoveryErrorKind};
use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityReasonCode};
use pietto_semantic::semantic::extension_catalog::ExtensionCatalogTarget;
use pietto_semantic::semantic::extension_signature_requirements::ExtensionSignatureRequirementSelectors;
use pyvalue::PyError;

use crate::_project_explain::compatibility_matrix_projection::{
    _project_empty_requirement_target_matrix, _project_requirement_target_matrix,
};
use crate::_project_explain::composition::_compose_project_explain_payload;
use crate::_project_explain::extension_catalog_evidence_projection::_project_extension_catalog_evidence;
use crate::_project_explain::model::{
    _utf8, ProjectExplainDiagnostic, ProjectExplainEnvelope, ProjectExplainFormat,
    ProjectExplainLocation, ProjectExplainLogicalPath, ProjectExplainLogicalPathKind, post,
    str_enum, value_error,
};
use crate::_project_explain::package_requirement_projection::_project_package_requirement_provenance;
use crate::_project_explain::portability_projection::_derive_project_portability;

/// py: `_project_explain/runtime_builder.py:102`
pub const _CONFIG_PATH: &str = "pietto.toml";

/// py: `_project_explain/runtime_builder.py:103`
pub const _PACKAGE_MANIFEST_PATH: &str = "pietto-package.toml";

str_enum!(
    /// py: `_project_explain/runtime_builder.py:106`
    ProjectExplainRuntimeOutcome {
        Success = "success",
        DiagnosticError = "diagnostic_error",
        UsageOrResourceError = "usage_or_resource_error",
    }
);

/// py: `_project_explain/runtime_builder.py:112`: built only by [`_runtime_result`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectExplainRuntimeBuildResult {
    pub outcome: ProjectExplainRuntimeOutcome,
    pub envelope: Arc<ProjectExplainEnvelope>,
}

type Diagnostics = Vec<Arc<ProjectExplainDiagnostic>>;

/// py: `_project_explain/runtime_builder.py:121`
pub fn _runtime_result(
    outcome: ProjectExplainRuntimeOutcome,
    envelope: Arc<ProjectExplainEnvelope>,
) -> Result<ProjectExplainRuntimeBuildResult, PyError> {
    if (outcome == ProjectExplainRuntimeOutcome::Success) != envelope.ok {
        return Err(value_error(
            "Project Explain runtime outcome must agree with its envelope.",
        ));
    }
    Ok(ProjectExplainRuntimeBuildResult { outcome, envelope })
}

/// py: `_project_explain/runtime_builder.py:139`
pub fn _failed(
    outcome: ProjectExplainRuntimeOutcome,
    diagnostics: Diagnostics,
) -> Result<ProjectExplainRuntimeBuildResult, PyError> {
    _runtime_result(
        outcome,
        post!(ProjectExplainEnvelope {
            format: ProjectExplainFormat::ProjectExplainV1,
            ok: false,
            diagnostics,
            payload: None,
        }),
    )
}

/// py: `_project_explain/runtime_builder.py:154`: an invalid path is no path.
pub fn _logical_path(
    value: Option<&str>,
    kind: ProjectExplainLogicalPathKind,
) -> Option<Arc<ProjectExplainLogicalPath>> {
    ProjectExplainLogicalPath::new(kind, value?).ok()
}

/// py: `_project_explain/runtime_builder.py:166`
pub fn _location(
    path: Option<&str>,
    kind: ProjectExplainLogicalPathKind,
    line: Option<i64>,
    column: Option<i64>,
    end_line: Option<i64>,
    end_column: Option<i64>,
) -> Result<Option<Arc<ProjectExplainLocation>>, PyError> {
    let logical_path = _logical_path(path, kind);
    if logical_path.is_none() && line.is_none() {
        return Ok(None);
    }
    Ok(Some(post!(ProjectExplainLocation {
        path: logical_path,
        line,
        column,
        end_line,
        end_column,
    })))
}

/// py: `_project_explain/runtime_builder.py:187`
pub fn _project_error_diagnostic(
    error: &ProjectDiscoveryError,
    kind: ProjectExplainLogicalPathKind,
    suggestion: Option<String>,
) -> Result<Arc<ProjectExplainDiagnostic>, PyError> {
    Ok(post!(ProjectExplainDiagnostic {
        code: error.kind.value().to_owned(),
        severity: Severity::Error,
        message: error.message.clone(),
        location: _location(
            error.path.as_ref().map(_utf8).transpose()?.as_deref(),
            kind,
            None,
            None,
            None,
            None,
        )?,
        suggestion,
    }))
}

/// py: `_project_explain/runtime_builder.py:201`
pub fn _source_diagnostic(
    diagnostic: &Diagnostic,
    kind: ProjectExplainLogicalPathKind,
) -> Result<Arc<ProjectExplainDiagnostic>, PyError> {
    let location = &diagnostic.location;
    Ok(post!(ProjectExplainDiagnostic {
        code: diagnostic.code.clone(),
        severity: diagnostic.severity,
        message: _utf8(&diagnostic.message)?,
        location: _location(
            location.path.as_ref().map(_utf8).transpose()?.as_deref(),
            kind,
            Some(location.line),
            Some(location.column),
            location.end_line,
            location.end_column,
        )?,
        suggestion: diagnostic.suggestion.as_ref().map(_utf8).transpose()?,
    }))
}

/// py: `_project_explain/runtime_builder.py:222`
pub fn _runtime_diagnostic(
    reason: CapabilityReasonCode,
    message: String,
    path: &str,
    path_kind: ProjectExplainLogicalPathKind,
) -> Result<Arc<ProjectExplainDiagnostic>, PyError> {
    Ok(post!(ProjectExplainDiagnostic {
        code: reason.value().to_owned(),
        severity: Severity::Error,
        message,
        location: _location(Some(path), path_kind, None, None, None, None)?,
        suggestion: None,
    }))
}

fn errors_diagnostics(
    errors: &[Arc<ProjectDiscoveryError>],
    kind: ProjectExplainLogicalPathKind,
) -> Result<Diagnostics, PyError> {
    errors
        .iter()
        .map(|error| _project_error_diagnostic(error, kind, None))
        .collect()
}

fn source_diagnostics(
    diagnostics: &[Arc<Diagnostic>],
    kind: ProjectExplainLogicalPathKind,
) -> Result<Diagnostics, PyError> {
    diagnostics
        .iter()
        .map(|diagnostic| _source_diagnostic(diagnostic, kind))
        .collect()
}

/// py: `_project_explain/runtime_builder.py:241`
pub fn _package_plan_diagnostics(
    product: &PackageRejectionProduct,
) -> Result<Diagnostics, PyError> {
    let plan_result = &product.plan_result;
    let mut diagnostics = errors_diagnostics(
        &plan_result.errors,
        ProjectExplainLogicalPathKind::PackageRelative,
    )?;
    diagnostics.extend(source_diagnostics(
        &plan_result.diagnostics,
        ProjectExplainLogicalPathKind::PackageRelative,
    )?);
    for rejection in &product.diagnostics {
        diagnostics.push(_rejection_diagnostic(rejection)?);
    }
    Ok(diagnostics)
}

/// py: `_project_explain/runtime_builder.py:264`
pub fn _rejection_diagnostic(
    rejection: &PackageRejectionDiagnostic,
) -> Result<Arc<ProjectExplainDiagnostic>, PyError> {
    Ok(post!(ProjectExplainDiagnostic {
        code: rejection.kind().value().to_owned(),
        severity: Severity::Error,
        message: rejection.message.clone(),
        location: None,
        suggestion: None,
    }))
}

/// py: `_project_explain/runtime_builder.py:277`
pub fn _provider_context(
    package_position: usize,
    selectors: Option<&Arc<ExtensionSignatureRequirementSelectors>>,
    target: &ProjectEvaluatedCapabilityTarget,
    environment: &ProjectCapabilityEnvironmentAuthority,
) -> Result<(Option<Arc<ExtensionSignatureProviderContext>>, Diagnostics), PyError> {
    let Some(selectors) = selectors.filter(|selectors| !selectors.occurrences.is_empty()) else {
        return Ok((None, Vec::new()));
    };
    let mut selections = Vec::new();
    let mut diagnostics = Vec::new();
    for selector_occurrence in &selectors.occurrences {
        let requirement =
            &selectors.requirements.occurrences[selector_occurrence.requirement_position as usize];
        let extension_identity = requirement
            .key
            .extension
            .as_deref()
            .expect("AssertionError: extension selectors name an extension");
        let overlays: Vec<_> = target
            .overlays
            .iter()
            .filter(|profile| {
                profile.target.extension_identity.as_deref() == Some(extension_identity)
            })
            .collect();
        if overlays.len() != 1 {
            diagnostics.push(_runtime_diagnostic(
                CapabilityReasonCode::ExtensionCatalogTargetMismatch,
                format!(
                    "Project Explain package[{package_position}] target[{}] requirement[{}] has no \
                     exact project-owned extension release authority.",
                    target.position, requirement.position
                ),
                _CONFIG_PATH,
                ProjectExplainLogicalPathKind::ProjectRelative,
            )?);
            continue;
        }
        let extension_release = overlays[0]
            .target
            .extension_release
            .as_deref()
            .expect("AssertionError: overlays name an extension release");
        let selection = select_extension_catalog(
            &environment.extension_catalog_availability,
            &Arc::new(ExtensionCatalogTarget::new(
                &target.database_family,
                &target.database_release,
                extension_identity,
                extension_release,
            )?),
            Some(&environment.project),
        )?;
        selections.push(Arc::new(
            ExtensionSignatureProviderSelectionOccurrence::new(requirement.position, selection)?,
        ));
    }
    if !diagnostics.is_empty() {
        return Ok((None, diagnostics));
    }
    Ok((
        Some(Arc::new(ExtensionSignatureProviderContext::new(
            Arc::clone(selectors),
            selections,
        )?)),
        Vec::new(),
    ))
}

/// py: `_project_explain/runtime_builder.py:333`
pub fn _package_contexts(
    package_position: usize,
    binding: Option<&Arc<PackageCapabilityRequirementBinding>>,
    selectors: Option<&Arc<ExtensionSignatureRequirementSelectors>>,
    environment: &ProjectCapabilityEnvironmentAuthority,
) -> Result<(Vec<Arc<CapabilityCheckingTargetContext>>, Diagnostics), PyError> {
    let extension_requirements = binding.is_some_and(|binding| {
        binding
            .requirements
            .occurrences
            .iter()
            .any(|occurrence| occurrence.key.domain == CapabilityDomain::ExtensionSignature)
    });
    if !environment.targets.is_empty() && extension_requirements && selectors.is_none() {
        return Ok((
            Vec::new(),
            vec![_runtime_diagnostic(
                CapabilityReasonCode::NotEvidenced,
                format!(
                    "Project Explain package[{package_position}] has EXTENSION_SIGNATURE \
                     requirements without schema-v3 typed selector authority."
                ),
                _PACKAGE_MANIFEST_PATH,
                ProjectExplainLogicalPathKind::PackageRelative,
            )?],
        ));
    }
    let mut contexts = Vec::new();
    let mut diagnostics = Vec::new();
    for target in &environment.targets {
        let (provider_context, target_diagnostics) =
            _provider_context(package_position, selectors, target, environment)?;
        if target_diagnostics.is_empty() {
            contexts.push(Arc::new(CapabilityCheckingTargetContext::new(
                target.position,
                Arc::clone(&target.composition),
                Arc::clone(&environment.profile_availability),
                provider_context,
            )?));
        }
        diagnostics.extend(target_diagnostics);
    }
    Ok((contexts, diagnostics))
}

/// py: `_project_explain/runtime_builder.py:382`
pub fn _extension_catalog_fact_slots(
    matrices: &[Arc<PackageCapabilityCheckingMatrix>],
) -> Result<Vec<Option<Arc<ExtensionCatalogInspectionFactSet>>>, PyError> {
    let mut slots = Vec::new();
    for matrix in matrices {
        for column in &matrix.columns {
            let provider_context = &column.context.extension_signature_provider_context;
            slots.push(match (&column.result, provider_context) {
                (
                    PackageCapabilityRequirementsResult::PackageCapabilityRequirementsChecked(_),
                    Some(provider_context),
                ) if !provider_context.selectors.occurrences.is_empty() => {
                    Some(build_extension_catalog_inspection(provider_context)?)
                }
                _ => None,
            });
        }
    }
    Ok(slots)
}

/// py: `_project_explain/runtime_builder.py:397`: whether explain --project lists the relation
/// columns of this root, a schema version 2 project, instead of building the runtime below. A
/// configuration that does not load stays here, which reports it.
pub fn _lists_relation_columns(project_root: &StrOrPath, frames: u32) -> bool {
    let config_result = load_project_config(project_root, frames.saturating_sub(1));
    config_result.ok()
        && config_result
            .config
            .as_ref()
            .is_some_and(|config| config.schema_version == 2)
}

/// py: `_project_explain/runtime_builder.py:409`: build one complete Project Explain envelope
/// from one explicit root.
pub fn _build_project_explain_runtime(
    project_root: &StrOrPath,
    frames: u32,
) -> Result<ProjectExplainRuntimeBuildResult, PyError> {
    use ProjectExplainLogicalPathKind::{PackageRelative, ProjectRelative};
    use ProjectExplainRuntimeOutcome::{DiagnosticError, Success, UsageOrResourceError};
    let frames = frames.saturating_sub(1);
    let config_result = load_project_config(project_root, frames);
    if !config_result.ok() {
        return _failed(
            UsageOrResourceError,
            errors_diagnostics(&config_result.errors, ProjectRelative)?,
        );
    }
    let project = config_result
        .root
        .as_ref()
        .expect("AssertionError: project root");
    let config = config_result
        .config
        .as_ref()
        .expect("AssertionError: project config");
    let pinned_root = config_result
        .pinned_root
        .as_ref()
        .expect("AssertionError: pinned root");
    if config.schema_version != 4 {
        // explain --project lists the relation columns of a schema version 2 project before this
        // builder runs, so a schema version 2 configuration here was rewritten between the reads.
        let mut message = if config.schema_version == 2 {
            "Project configuration changed while explain --project read it.".to_owned()
        } else {
            "Project Explain runtime requires project schema version 2 or 4.".to_owned()
        };
        if config.schema_version == 1 {
            message.push_str(
                " Use check --project for this schema version 1 project, or set schema_version = \
                 2 and declare the names a file uses from another file with import and export.",
            );
        }
        let mut suggestion = "explain --project reads a schema version 2 explicit-module project \
                              or a schema version 4 package-root project, and changing \
                              schema_version alone does not convert a project."
            .to_owned();
        if config.schema_version == 3 {
            // Schema 4 is schema 3 with a required environment table, which may be empty.
            suggestion.push_str(
                " This schema version 3 package-root project converts in one step: set \
                 schema_version to 4 and add an empty [capability_environment] table.",
            );
        }
        let error = ProjectDiscoveryError {
            kind: ProjectDiscoveryErrorKind::ConfigSchema,
            message,
            path: Some(_CONFIG_PATH.into()),
        };
        return _failed(
            UsageOrResourceError,
            vec![_project_error_diagnostic(
                &error,
                ProjectRelative,
                Some(suggestion),
            )?],
        );
    }
    let activation = config
        .root_package
        .as_ref()
        .expect("AssertionError: root package activation");
    let location_result = _locate_root_package(pinned_root, activation);
    if !location_result.ok() {
        return _failed(
            UsageOrResourceError,
            errors_diagnostics(&location_result.errors, ProjectRelative)?,
        );
    }
    let located_root = location_result
        .located_root
        .as_ref()
        .expect("AssertionError: located root");
    let load_result = _load_root_package(located_root, frames);
    if !load_result.ok() {
        // Manifest validation names the root manifest by its project-relative path; every other
        // root-load path is package-relative.
        let project_manifest = (activation.path != ".")
            .then(|| format!("{}/{_PACKAGE_MANIFEST_PATH}", activation.path));
        let mut load_diagnostics = load_result
            .errors
            .iter()
            .map(|error| {
                let kind = if error.path == project_manifest.as_deref().map(pyvalue::PyStr::from) {
                    ProjectRelative
                } else {
                    PackageRelative
                };
                _project_error_diagnostic(error, kind, None)
            })
            .collect::<Result<Diagnostics, _>>()?;
        load_diagnostics.extend(source_diagnostics(
            &load_result.diagnostics,
            PackageRelative,
        )?);
        // Content that verified still declares the dependencies, so their own failures follow
        // the root's, and the outcome follows the whole list, as they would once the root loads.
        let mut dependency_errors = false;
        if let Some(verified) = &load_result.verified_package {
            let plan = Arc::new(_build_package_load_plan(
                &LoadedRootPackageOrVerifiedRootPackage::VerifiedRootPackage(Arc::clone(verified)),
                frames,
            ));
            let dependency_rejection = _diagnose_package_load_result(&plan)?;
            dependency_errors = !dependency_rejection.plan_result.errors.is_empty();
            load_diagnostics.extend(_package_plan_diagnostics(&dependency_rejection)?);
        }
        let outcome = if !load_result.errors.is_empty() || dependency_errors {
            UsageOrResourceError
        } else {
            DiagnosticError
        };
        return _failed(outcome, load_diagnostics);
    }
    let root_package = load_result
        .loaded_package
        .as_ref()
        .expect("AssertionError: loaded root package");
    let root_diagnostics = source_diagnostics(&load_result.diagnostics, PackageRelative)?;
    let plan_result = Arc::new(_build_package_load_plan(
        &LoadedRootPackageOrVerifiedRootPackage::LoadedRootPackage(Arc::clone(root_package)),
        frames,
    ));
    let package_facts = _build_package_inspection_fact_set(&plan_result)?;
    // The rejections come from the product the inspection outcome derives from.
    let package_rejection = &package_facts.authority.rejection_product;
    if package_facts.inspection.outcome != PackageInspectionOutcome::Success {
        let mut package_diagnostics = root_diagnostics;
        package_diagnostics.extend(_package_plan_diagnostics(package_rejection)?);
        let outcome = if package_facts.inspection.errors.is_empty() {
            DiagnosticError
        } else {
            UsageOrResourceError
        };
        return _failed(outcome, package_diagnostics);
    }

    let environment_result = _build_project_capability_environment(project, config)?;
    let mut prior_diagnostics = root_diagnostics;
    prior_diagnostics.extend(_package_plan_diagnostics(package_rejection)?);
    let Some(environment) = &environment_result.environment else {
        prior_diagnostics.extend(errors_diagnostics(
            &environment_result.errors,
            ProjectRelative,
        )?);
        return _failed(UsageOrResourceError, prior_diagnostics);
    };
    let packages: Vec<_> = package_facts
        .inspection
        .packages
        .iter()
        .map(|package| package.entry.package.clone())
        .collect();
    let bindings = packages
        .iter()
        .map(_package_capability_requirement_binding)
        .collect::<Result<Vec<_>, _>>()?;
    let selectors = packages
        .iter()
        .zip(&bindings)
        .map(|(package, binding)| {
            _package_extension_signature_requirement_selectors(package, binding.as_ref())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut contexts = Vec::new();
    let mut runtime_diagnostics = Vec::new();
    for (package_position, (binding, package_selectors)) in
        bindings.iter().zip(&selectors).enumerate()
    {
        let (package_contexts, context_diagnostics) = _package_contexts(
            package_position,
            binding.as_ref(),
            package_selectors.as_ref(),
            environment,
        )?;
        contexts.push(package_contexts);
        runtime_diagnostics.extend(context_diagnostics);
    }
    if !runtime_diagnostics.is_empty() {
        prior_diagnostics.extend(runtime_diagnostics);
        return _failed(DiagnosticError, prior_diagnostics);
    }

    let matrices = packages
        .iter()
        .zip(&bindings)
        .zip(contexts)
        .map(|((package, binding), package_contexts)| {
            build_package_capability_checking_matrix(package, binding.as_ref(), package_contexts)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let capability_facts: Vec<Arc<CapabilityInspectionFactSet>> = matrices
        .iter()
        .map(build_capability_inspection)
        .collect::<Result<_, _>>()?;
    let package_projection =
        _project_package_requirement_provenance(&package_facts, &capability_facts)?;
    let compatibility = if environment.targets.is_empty() {
        _project_empty_requirement_target_matrix(&package_projection)?
    } else {
        _project_requirement_target_matrix(&package_projection, &package_facts, &capability_facts)?
    };
    let extension_catalog_facts = if environment.targets.is_empty() {
        Vec::new()
    } else {
        _extension_catalog_fact_slots(&matrices)?
    };
    let extension_catalog_evidence = _project_extension_catalog_evidence(
        &package_projection,
        &compatibility,
        &package_facts,
        &capability_facts,
        &extension_catalog_facts,
    )?;
    let portability = _derive_project_portability(&package_projection, &compatibility)?;
    let payload = _compose_project_explain_payload(
        &package_projection,
        &compatibility,
        &extension_catalog_evidence,
        &portability,
    )?;
    _runtime_result(
        Success,
        post!(ProjectExplainEnvelope {
            format: ProjectExplainFormat::ProjectExplainV1,
            ok: true,
            diagnostics: prior_diagnostics,
            payload: Some(payload),
        }),
    )
}

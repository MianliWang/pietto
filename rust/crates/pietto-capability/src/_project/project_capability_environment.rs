//! Mirror of `pietto._project.project_capability_environment` (`src/pietto/_project/project_capability_environment.py`, 531 lines; Pietto 191f0eed).
//!
//! Private project capability-environment authority construction. The evaluated targets and
//! the environment authority are built only by [`_build_project_capability_environment`], whose
//! steps prove their `__post_init__` invariants, so they are plain records; the `__new__`
//! refusal and exact-type checks are the Rust types.

use std::collections::HashMap;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_project_core::_project::model::{
    ProjectCapabilityProfileDeclaration, ProjectCapabilityTargetSelection, ProjectConfig,
    ProjectDiscoveryError, ProjectDiscoveryErrorKind, ProjectRoot,
};
use pietto_semantic::semantic::capability_composition::{
    CapabilityProfileCompositionBlocked, CapabilityProfileCompositionResult,
    CapabilityProfileCompositionSuccess, compose_capability_profiles,
};
use pietto_semantic::semantic::capability_facts::{
    CapabilityDisposition, CapabilityDispositionKind, CapabilityEvidence, CapabilityEvidenceSource,
    CapabilityFact,
};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileBaseOccurrence, CapabilityProfileFactOccurrence, CapabilityProfileKind,
    CapabilityProfileReference, CapabilityProfileSchemaVersion, StaticCapabilityProfile,
};
use pietto_semantic::semantic::extension_catalog_pg_trgm::PG_TRGM_V16_POSTGRESQL18_CATALOG;
use pietto_semantic::semantic::extension_catalog_pgvector::PGVECTOR_V086_POSTGRESQL18_CATALOG;
use pyvalue::{PyError, PyErrorKind};

use crate::_project::capability_availability::{
    CapabilityProfileAvailabilityOccurrence, CapabilityProfileAvailabilityOwner,
    CompilerCapabilityProfileAvailabilityLedger, DeclaredCapabilityProfileAvailabilityReady,
    DeclaredCapabilityProfileAvailabilityResult, ProjectCapabilityProfileAvailabilityLedger,
    build_declared_capability_profile_availability,
};
use crate::_project::extension_catalog_availability::{
    DeclaredExtensionCatalogAvailability, ExtensionCatalogAvailabilityDeclaration,
    ExtensionCatalogAvailabilityOwner,
};

const _CONFIG_PATH: &str = "pietto.toml";

/// py: `_project/project_capability_environment.py:61`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectEvaluatedCapabilityTarget {
    pub position: i64,
    pub database_family: String,
    pub database_release: String,
    pub base_profile: Arc<StaticCapabilityProfile>,
    pub overlays: Vec<Arc<StaticCapabilityProfile>>,
    pub composition: Arc<CapabilityProfileCompositionSuccess>,
}

/// py: `_project/project_capability_environment.py:117`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectCapabilityEnvironmentAuthority {
    pub project: Arc<ProjectRoot>,
    pub config: Arc<ProjectConfig>,
    pub compiler_profile_availability: Arc<CompilerCapabilityProfileAvailabilityLedger>,
    pub project_profile_availability: Arc<ProjectCapabilityProfileAvailabilityLedger>,
    pub profile_availability: Arc<DeclaredCapabilityProfileAvailabilityReady>,
    pub targets: Vec<Arc<ProjectEvaluatedCapabilityTarget>>,
    pub extension_catalog_availability: Arc<DeclaredExtensionCatalogAvailability>,
}

/// py: `_project/project_capability_environment.py:229`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectCapabilityEnvironmentBuildResult {
    pub environment: Option<Arc<ProjectCapabilityEnvironmentAuthority>>,
    pub errors: Vec<Arc<ProjectDiscoveryError>>,
}
impl ProjectCapabilityEnvironmentBuildResult {
    /// py: line 239
    #[must_use]
    pub fn ok(&self) -> bool {
        self.environment.is_some()
    }
}

/// py: `_project/project_capability_environment.py:243`
pub fn _build_project_capability_environment(
    project: &Arc<ProjectRoot>,
    config: &Arc<ProjectConfig>,
) -> Result<ProjectCapabilityEnvironmentBuildResult, PyError> {
    let environment_config = match &config.capability_environment {
        Some(environment) if config.schema_version == 4 => environment,
        _ => {
            return Err(PyError {
                kind: PyErrorKind::TypeError,
                message: "Project capability environment requires exact schema v4.".to_owned(),
            });
        }
    };

    let profiles = environment_config
        .profiles
        .iter()
        .map(|declaration| _materialize_project_profile(declaration).map(Arc::new))
        .collect::<Result<Vec<_>, _>>()?;
    let mut profile_positions: IndexMap<&CapabilityProfileReference, usize> = IndexMap::new();
    for (position, profile) in profiles.iter().enumerate() {
        let first_position = *profile_positions
            .entry(&profile.profile)
            .or_insert(position);
        if first_position != position {
            return Ok(_failed(format!(
                "Project capability profile[{position}] duplicates exact reference from profile[{first_position}]."
            )));
        }
    }

    let compiler_availability =
        Arc::new(CompilerCapabilityProfileAvailabilityLedger::new(Vec::new())?);
    let occurrences = profiles
        .iter()
        .enumerate()
        .map(|(position, profile)| {
            CapabilityProfileAvailabilityOccurrence::new(
                CapabilityProfileAvailabilityOwner::ProjectRoot(Arc::clone(project)),
                position as i64,
                Arc::clone(profile),
            )
            .map(Arc::new)
        })
        .collect::<Result<_, _>>()?;
    let project_availability = Arc::new(ProjectCapabilityProfileAvailabilityLedger::new(
        Arc::clone(project),
        occurrences,
    )?);
    let profile_availability = match build_declared_capability_profile_availability(
        &compiler_availability,
        Some(&project_availability),
    ) {
        DeclaredCapabilityProfileAvailabilityResult::DeclaredCapabilityProfileAvailabilityBlocked(
            blocked,
        ) => {
            let kinds: Vec<_> = blocked.blockers.iter().map(|b| b.kind.value()).collect();
            return Ok(_failed(format!(
                "Project capability profile availability blocked: {}.",
                kinds.join(",")
            )));
        }
        DeclaredCapabilityProfileAvailabilityResult::DeclaredCapabilityProfileAvailabilityReady(
            ready,
        ) => ready,
    };

    let profiles_by_reference: HashMap<&CapabilityProfileReference, &Arc<StaticCapabilityProfile>> =
        profiles
            .iter()
            .map(|profile| (&*profile.profile, profile))
            .collect();
    let mut evaluated_targets = Vec::new();
    let mut first_target_position = HashMap::new();
    for selection in &environment_config.targets {
        let position = selection.position;
        let Some(&base) = profiles_by_reference.get(&*selection.base_profile) else {
            return Ok(_failed(format!(
                "Project capability target[{position}] base profile is unresolved."
            )));
        };
        if base.kind != CapabilityProfileKind::Base {
            return Ok(_failed(format!(
                "Project capability target[{position}] selected a non-BASE base profile."
            )));
        }
        if let Some(error) = _target_agreement_error(selection, base, "base") {
            return Ok(_failed(error));
        }

        let mut overlays = Vec::new();
        let mut first_overlay_position = HashMap::new();
        let mut first_extension_position = HashMap::new();
        for (overlay_position, reference) in selection.overlay_profiles.iter().enumerate() {
            let first_position = *first_overlay_position
                .entry(&**reference)
                .or_insert(overlay_position);
            if first_position != overlay_position {
                return Ok(_failed(format!(
                    "Project capability target[{position}].overlays[{overlay_position}] duplicates overlays[{first_position}]."
                )));
            }
            let Some(&overlay) = profiles_by_reference.get(&**reference) else {
                return Ok(_failed(format!(
                    "Project capability target[{position}].overlays[{overlay_position}] is unresolved."
                )));
            };
            if overlay.kind != CapabilityProfileKind::Overlay {
                return Ok(_failed(format!(
                    "Project capability target[{position}].overlays[{overlay_position}] selected a non-OVERLAY profile."
                )));
            }
            let label = format!("overlays[{overlay_position}]");
            if let Some(error) = _target_agreement_error(selection, overlay, &label) {
                return Ok(_failed(error));
            }
            let extension_identity = overlay
                .target
                .extension_identity
                .as_deref()
                .expect("OVERLAY profiles target an extension");
            let first_extension = *first_extension_position
                .entry(extension_identity)
                .or_insert(overlay_position);
            if first_extension != overlay_position {
                return Ok(_failed(format!(
                    "Project capability target[{position}].overlays[{overlay_position}] duplicates extension identity from overlays[{first_extension}]."
                )));
            }
            overlays.push(Arc::clone(overlay));
        }

        let composition = match compose_capability_profiles(base, &overlays) {
            CapabilityProfileCompositionResult::CapabilityProfileCompositionBlocked(blocked) => {
                return Ok(_failed(_composition_error(
                    position,
                    &blocked,
                    &profile_positions,
                )));
            }
            CapabilityProfileCompositionResult::CapabilityProfileCompositionSuccess(success) => {
                success
            }
        };

        let target_identity = (
            &selection.database_family,
            &selection.database_release,
            &*selection.base_profile,
            &selection.overlay_profiles,
        );
        let first_position = *first_target_position
            .entry(target_identity)
            .or_insert(position);
        if first_position != position {
            return Ok(_failed(format!(
                "Project capability target[{position}] duplicates exact selected target[{first_position}]."
            )));
        }
        evaluated_targets.push(Arc::new(ProjectEvaluatedCapabilityTarget {
            position,
            database_family: selection.database_family.clone(),
            database_release: selection.database_release.clone(),
            base_profile: Arc::clone(base),
            overlays,
            composition,
        }));
    }

    let catalogs = [
        &*PGVECTOR_V086_POSTGRESQL18_CATALOG,
        &*PG_TRGM_V16_POSTGRESQL18_CATALOG,
    ];
    let declarations = catalogs
        .into_iter()
        .enumerate()
        .map(|(position, catalog)| {
            ExtensionCatalogAvailabilityDeclaration::new(
                ExtensionCatalogAvailabilityOwner::Compiler,
                position as i64,
                Arc::clone(catalog),
                None,
            )
            .map(Arc::new)
        })
        .collect::<Result<_, _>>()?;
    let extension_catalog_availability =
        Arc::new(DeclaredExtensionCatalogAvailability::new(declarations)?);
    Ok(ProjectCapabilityEnvironmentBuildResult {
        environment: Some(Arc::new(ProjectCapabilityEnvironmentAuthority {
            project: Arc::clone(project),
            config: Arc::clone(config),
            compiler_profile_availability: compiler_availability,
            project_profile_availability: project_availability,
            profile_availability,
            targets: evaluated_targets,
            extension_catalog_availability,
        })),
        errors: Vec::new(),
    })
}

/// py: `_project/project_capability_environment.py:420`
pub fn _materialize_project_profile(
    declaration: &ProjectCapabilityProfileDeclaration,
) -> Result<StaticCapabilityProfile, PyError> {
    let reference = &declaration.reference;
    let mut fact_occurrences = Vec::new();
    for fact in &declaration.facts {
        let evidence = CapabilityEvidence::new(
            CapabilityEvidenceSource::Project,
            _CONFIG_PATH,
            &format!(
                "capability_environment.profiles[{}].facts[{}]",
                declaration.position, fact.position
            ),
            None,
            fact.key.dialect.as_deref(),
            None,
            fact.key.extension.as_deref(),
        )?;
        let materialized = CapabilityFact::new(
            Arc::clone(&fact.key),
            fact.support,
            Arc::new(CapabilityDisposition::new(
                CapabilityDispositionKind::None,
                None,
                None,
            )?),
            vec![Arc::new(evidence)],
        )?;
        fact_occurrences.push(Arc::new(CapabilityProfileFactOccurrence::new(
            Arc::clone(reference),
            fact.position,
            Arc::new(materialized),
        )?));
    }
    let base_occurrences = match &declaration.base {
        None => Vec::new(),
        Some(base) => vec![Arc::new(CapabilityProfileBaseOccurrence::new(
            Arc::clone(reference),
            0,
            Arc::clone(base),
        )?)],
    };
    StaticCapabilityProfile::new(
        CapabilityProfileSchemaVersion::ProfileV1,
        Arc::clone(reference),
        Arc::clone(&declaration.target),
        declaration.kind,
        base_occurrences,
        fact_occurrences,
    )
}

/// py: `_project/project_capability_environment.py:470`
#[must_use]
pub fn _target_agreement_error(
    selection: &ProjectCapabilityTargetSelection,
    profile: &StaticCapabilityProfile,
    label: &str,
) -> Option<String> {
    let position = selection.position;
    if profile.target.family != selection.database_family {
        return Some(format!(
            "Project capability target[{position}].{label} database family does not match the target declaration."
        ));
    }
    if profile.target.release != selection.database_release {
        return Some(format!(
            "Project capability target[{position}].{label} database release does not match the target declaration."
        ));
    }
    None
}

/// py: `_project/project_capability_environment.py:488`
#[must_use]
pub fn _composition_error(
    target_position: i64,
    composition: &CapabilityProfileCompositionBlocked,
    profile_positions: &IndexMap<&CapabilityProfileReference, usize>,
) -> String {
    let blockers: Vec<String> = composition
        .blockers
        .iter()
        .map(|blocker| {
            let chain: Vec<String> = blocker
                .reference_chain
                .iter()
                .map(|reference| {
                    profile_positions
                        .get(&**reference)
                        .map_or_else(|| "unresolved".to_owned(), ToString::to_string)
                })
                .collect();
            format!("{}@{}", blocker.kind.value(), chain.join(","))
        })
        .collect();
    format!(
        "Project capability target[{target_position}] profile composition blocked: {}.",
        blockers.join(";")
    )
}

/// py: `_project/project_capability_environment.py:507`
#[must_use]
pub fn _failed(message: String) -> ProjectCapabilityEnvironmentBuildResult {
    ProjectCapabilityEnvironmentBuildResult {
        environment: None,
        errors: vec![Arc::new(ProjectDiscoveryError {
            kind: ProjectDiscoveryErrorKind::ConfigSchema,
            message,
            path: Some(pyvalue::PyStr::from(_CONFIG_PATH)),
        })],
    }
}

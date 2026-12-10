//! Builders of lane l5fp-pkg1 for the explain chain: `_pietto_project_package._simple_inspection`
//! and `_pietto_project_explain_requirements` (`_requirements`, `_capability_facts`,
//! `_simple_authority`, `_projection`), and the in-place forgeries that `object.__setattr__` makes
//! on an inspection its fact set and authority share.
#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;

use pietto_capability::_project::capability_availability::{
    CapabilityProfileAvailabilityOccurrence, CapabilityProfileAvailabilityOwner,
    CompilerCapabilityProfileAvailabilityAuthority, CompilerCapabilityProfileAvailabilityLedger,
    DeclaredCapabilityProfileAvailabilityResult, PackageCapabilityRequirementBinding,
    build_declared_capability_profile_availability,
};
use pietto_capability::_project::capability_inspection::{
    _CapabilityInspectionAuthority, CapabilityInspection, CapabilityInspectionFactSet,
    build_capability_inspection,
};
use pietto_capability::_project::capability_matrix::{
    CapabilityCheckingTargetContext, build_package_capability_checking_matrix,
};
use pietto_explain::_project_explain::package_requirement_projection::{
    _project_package_requirement_provenance, ProjectExplainPackageRequirementProjection,
};
use pietto_package::_project::package_inspection::{
    _PackageInspectionAuthority, _build_package_inspection_fact_set, PackageInspection,
    PackageInspectionFactSet,
};
use pietto_package::_project::package_load_plan::_build_package_load_plan;
use pietto_package::_project::package_loader::_compute_package_content_sha256;
use pietto_package::py::LoadedRootPackageOrVerifiedRootPackage;
use pietto_semantic::semantic::capability_composition::{
    CapabilityProfileCompositionResult, compose_capability_profiles,
};
use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileIdentity, CapabilityProfileKind, CapabilityProfileReference,
    CapabilityProfileSchemaVersion, CapabilityProfileTarget, CapabilityProfileTargetKind,
    CapabilityRequirementCollection, CapabilityRequirementCollectionIdentity,
    CapabilityRequirementOccurrence, StaticCapabilityProfile,
};

use pietto_capability::_project::extension_catalog_availability::ExtensionCatalogSelectionResult;
use pietto_capability::_project::extension_catalog_inspection::{
    ExtensionCatalogInspectionFactSet, build_extension_catalog_inspection,
};
use pietto_capability::_project::extension_signature_provider::{
    ExtensionSignatureProviderContext, ExtensionSignatureProviderSelectionOccurrence,
};
use pietto_explain::_project_explain::compatibility_matrix_projection::{
    _project_empty_requirement_target_matrix, _project_requirement_target_matrix,
    ProjectExplainEvaluationState, ProjectExplainRequirementTargetMatrix,
};
use pietto_explain::_project_explain::composition::{
    _compose_project_explain_payload, ProjectExplainPayload,
};
use pietto_explain::_project_explain::extension_catalog_evidence_projection::{
    _project_extension_catalog_evidence, ProjectExplainExtensionCatalogEvidenceProjection,
};
use pietto_explain::_project_explain::portability_projection::{
    _derive_project_portability, ProjectExplainProjectPortability,
};
use pietto_semantic::semantic::extension_catalog::{
    _ExtensionCatalogEntry, ConstructedExtensionCatalog, ExtensionCatalogDeclarationTypeUse,
    ExtensionCatalogDeclarationTypeUseKind, ExtensionCatalogEntryEvidence,
    ExtensionCatalogExposure, ExtensionCatalogLookupScope, ExtensionCatalogMatchability,
    ExtensionCatalogTypeReference, ExtensionCatalogTypeReferenceKind,
    ExtensionScalarFunctionCatalogEntry, PostgreSQLCallableDeclaration, PostgreSQLCallableIdentity,
    PostgreSQLNullCallBehavior, PostgreSQLParallelSafety, PostgreSQLVolatility,
};
use pietto_semantic::semantic::extension_signature_requirements::{
    ExtensionSignatureRequirementSelector, ExtensionSignatureRequirementSelectorOccurrence,
    ExtensionSignatureRequirementSelectors,
};
use pyvalue::PyError;

use crate::forge::{self, FRAMES, Manifest};
use crate::forge_l5fp_pkg1::catalog;

pub const SOURCE_A: &[u8] = b"shape Row:\n    id: Int\n";
pub const SOURCE_B: &[u8] = b"shape Row:\n    value: Text\n";

/// `CapabilityKey(domain, subject=..., operation=..., dialect=...)`.
pub fn key(
    domain: CapabilityDomain,
    subject: Option<&str>,
    operation: Option<&str>,
    dialect: Option<&str>,
) -> Arc<CapabilityKey> {
    Arc::new(CapabilityKey::new(domain, subject, operation, &[], None, dialect, None).unwrap())
}

/// `_INT_KEY`, `_TEXT_KEY` and `_WINDOW_KEY` of the provenance tests.
pub fn int_key() -> Arc<CapabilityKey> {
    key(CapabilityDomain::LogicalType, Some("Int"), None, None)
}
pub fn text_key() -> Arc<CapabilityKey> {
    key(CapabilityDomain::LogicalType, Some("Text"), None, None)
}
pub fn window_key() -> Arc<CapabilityKey> {
    key(
        CapabilityDomain::WindowFunction,
        None,
        Some("row_number"),
        Some("postgresql"),
    )
}

/// `_requirements(namespace, name, *keys)`.
pub fn requirements(
    namespace: &str,
    name: &str,
    keys: &[Arc<CapabilityKey>],
) -> Arc<CapabilityRequirementCollection> {
    let identity = Arc::new(CapabilityRequirementCollectionIdentity::new(namespace, name).unwrap());
    let occurrences = keys
        .iter()
        .enumerate()
        .map(|(position, key)| {
            Arc::new(
                CapabilityRequirementOccurrence::new(
                    Arc::clone(&identity),
                    position as i64,
                    Arc::clone(key),
                )
                .unwrap(),
            )
        })
        .collect();
    Arc::new(CapabilityRequirementCollection::new(identity, occurrences).unwrap())
}

/// `_pietto_project_package._write_package(project, package_path, name=, assets=,
/// dependencies=)`: returns the content digest.
fn write_package(
    project: &Path,
    package_path: &str,
    name: &str,
    assets: &[(&str, &[u8])],
    dependencies: &[[&str; 5]],
) -> String {
    let kinds: Vec<_> = assets
        .iter()
        .map(|(path, _)| ("module_source", *path))
        .collect();
    let manifest = Manifest::package(1)
        .with_coordinate("example", name, "1.0.0")
        .with_assets(&kinds)
        .with_dependencies(dependencies)
        .bytes();
    let root = project.join(package_path);
    std::fs::create_dir_all(&root).expect("package dir");
    std::fs::write(root.join(forge::MANIFEST_PATH), &manifest).expect("manifest");
    for (path, content) in assets {
        std::fs::write(root.join(path), content).expect("asset");
    }
    _compute_package_content_sha256(&manifest, assets)
}

/// `_simple_inspection(project, root_path=".", dependency_path="dep", authored_path="dep")`:
/// the root `example/root` at the project root (assets `a.pietto`, `b.pietto`) and its one
/// dependency `example/dep` at `dep`.
pub fn simple_inspection(project: &Path) -> Arc<PackageInspectionFactSet> {
    let dependency = write_package(project, "dep", "dep", &[("main.pietto", SOURCE_A)], &[]);
    let root = write_package(
        project,
        ".",
        "root",
        &[("a.pietto", SOURCE_A), ("b.pietto", SOURCE_B)],
        &[["example", "dep", "1.0.0", &dependency, "dep"]],
    );
    let loaded = forge::load_root(project, ".", &root);
    let plan = Arc::new(_build_package_load_plan(
        &LoadedRootPackageOrVerifiedRootPackage::LoadedRootPackage(loaded),
        FRAMES,
    ));
    assert!(plan.ok(), "{:?}", plan.errors);
    _build_package_inspection_fact_set(&plan).expect("an inspection")
}

/// `_pietto_project_capability._context(position, _composition(), availability)`: an empty
/// PostgreSQL 16 base `base`, declared by the compiler unless `blocked` (no profile declared),
/// with the extension provider context.
pub fn context(
    position: i64,
    blocked: bool,
    provider: Option<Arc<ExtensionSignatureProviderContext>>,
) -> Arc<CapabilityCheckingTargetContext> {
    let reference = Arc::new(
        CapabilityProfileReference::new(
            Arc::new(CapabilityProfileIdentity::new("pietto.targets", "base").unwrap()),
            "profile release",
        )
        .unwrap(),
    );
    let target = CapabilityProfileTarget::new(
        CapabilityProfileTargetKind::Database,
        "PostgreSQL",
        "16",
        None,
        None,
    )
    .unwrap();
    let base = Arc::new(
        StaticCapabilityProfile::new(
            CapabilityProfileSchemaVersion::ProfileV1,
            reference,
            Arc::new(target),
            CapabilityProfileKind::Base,
            Vec::new(),
            Vec::new(),
        )
        .unwrap(),
    );
    let CapabilityProfileCompositionResult::CapabilityProfileCompositionSuccess(composition) =
        compose_capability_profiles(&base, &[])
    else {
        panic!("an empty base composes")
    };
    let declared: &[Arc<StaticCapabilityProfile>] = if blocked {
        &[]
    } else {
        &composition.dependency_order
    };
    let owner = || {
        CapabilityProfileAvailabilityOwner::CompilerCapabilityProfileAvailabilityAuthority(
            CompilerCapabilityProfileAvailabilityAuthority::Compiler,
        )
    };
    let ledger = CompilerCapabilityProfileAvailabilityLedger::new(
        declared
            .iter()
            .enumerate()
            .map(|(position, profile)| {
                Arc::new(
                    CapabilityProfileAvailabilityOccurrence::new(
                        owner(),
                        position as i64,
                        Arc::clone(profile),
                    )
                    .unwrap(),
                )
            })
            .collect(),
    )
    .unwrap();
    let DeclaredCapabilityProfileAvailabilityResult::DeclaredCapabilityProfileAvailabilityReady(
        availability,
    ) = build_declared_capability_profile_availability(&Arc::new(ledger), None)
    else {
        panic!("a ready availability")
    };
    Arc::new(
        CapabilityCheckingTargetContext::new(position, composition, availability, provider)
            .unwrap(),
    )
}

/// `_capability_facts(package_facts, collections)`: one fact set per inspected package over the
/// one context `_context(0, _composition())`, bound to its collection (`None`: undeclared).
pub fn capability_facts(
    package_facts: &PackageInspectionFactSet,
    collections: &[Option<Arc<CapabilityRequirementCollection>>],
) -> Vec<Arc<CapabilityInspectionFactSet>> {
    capability_facts_over(package_facts, collections, &[context(0, false, None)])
}

/// `_capability_facts` over the given target contexts.
pub fn capability_facts_over(
    package_facts: &PackageInspectionFactSet,
    collections: &[Option<Arc<CapabilityRequirementCollection>>],
    contexts: &[Arc<CapabilityCheckingTargetContext>],
) -> Vec<Arc<CapabilityInspectionFactSet>> {
    assert_eq!(collections.len(), package_facts.inspection.packages.len());
    package_facts
        .inspection
        .packages
        .iter()
        .zip(collections)
        .map(|(package, collection)| {
            let loaded = &package.entry.package;
            let binding = collection.as_ref().map(|requirements| {
                Arc::new(PackageCapabilityRequirementBinding {
                    package: loaded.clone(),
                    requirements: Arc::clone(requirements),
                })
            });
            let matrix = build_package_capability_checking_matrix(
                loaded,
                binding.as_ref(),
                contexts.to_vec(),
            )
            .unwrap();
            build_capability_inspection(&matrix).unwrap()
        })
        .collect()
}

/// `_simple_authority(root, dependency=..., project=...)`.
pub fn simple_authority(
    root: &Path,
    dependency: Option<Arc<CapabilityRequirementCollection>>,
    project: Option<Arc<CapabilityRequirementCollection>>,
) -> (
    Arc<PackageInspectionFactSet>,
    Vec<Arc<CapabilityInspectionFactSet>>,
) {
    let package_facts = simple_inspection(root);
    let capability_facts = capability_facts(&package_facts, &[dependency, project]);
    (package_facts, capability_facts)
}

/// `_projection(root, dependency=..., project=...)`.
pub fn projection(
    root: &Path,
    dependency: Option<Arc<CapabilityRequirementCollection>>,
    project: Option<Arc<CapabilityRequirementCollection>>,
) -> Arc<ProjectExplainPackageRequirementProjection> {
    let (package_facts, capability_facts) = simple_authority(root, dependency, project);
    _project_package_requirement_provenance(&package_facts, &capability_facts).unwrap()
}

/// `object.__setattr__` inside `facts.inspection`, which the fact set and its authority share:
/// the same fact set over the changed inspection, with every other authority field kept.
pub fn with_capability_inspection(
    facts: &CapabilityInspectionFactSet,
    change: impl FnOnce(&mut CapabilityInspection),
) -> Arc<CapabilityInspectionFactSet> {
    let mut inspection = (*facts.inspection).clone();
    change(&mut inspection);
    let inspection = Arc::new(inspection);
    Arc::new(CapabilityInspectionFactSet {
        inspection: Arc::clone(&inspection),
        canonical_bytes: Arc::clone(&facts.canonical_bytes),
        authority: Arc::new(_CapabilityInspectionAuthority {
            matrix: Arc::clone(&facts.authority.matrix),
            inspection,
            canonical_bytes: Arc::clone(&facts.authority.canonical_bytes),
        }),
    })
}

/// `object.__setattr__` inside `facts.inspection` of a package fact set (shared likewise).
pub fn with_package_inspection(
    facts: &PackageInspectionFactSet,
    change: impl FnOnce(&mut PackageInspection),
) -> Arc<PackageInspectionFactSet> {
    let mut inspection = (*facts.inspection).clone();
    change(&mut inspection);
    let inspection = Arc::new(inspection);
    Arc::new(PackageInspectionFactSet {
        inspection: Arc::clone(&inspection),
        canonical_bytes: Arc::clone(&facts.canonical_bytes),
        authority: Arc::new(_PackageInspectionAuthority {
            plan_result: Arc::clone(&facts.authority.plan_result),
            rejection_product: Arc::clone(&facts.authority.rejection_product),
            inspection,
            canonical_bytes: Arc::clone(&facts.authority.canonical_bytes),
        }),
    })
}

// ---------------------------------------------------------------------------------------------
// The extension catalog chain: `_pietto_project_extension_inspection`, `_pietto_project_explain_
// evidence._authorities`, and the `_sections` helpers of `test_project_explain_references.py`.

/// `_pietto_project_extension_catalog._scalar_entry(positions, result=, exposure=)`: the
/// scalar function `shared(text)`.
pub fn scalar_entry(
    positions: &[i64],
    result: &str,
    exposure: ExtensionCatalogExposure,
) -> _ExtensionCatalogEntry {
    let builtin = |name: &str| {
        Arc::new(
            ExtensionCatalogTypeReference::new(
                ExtensionCatalogTypeReferenceKind::PostgresBuiltin,
                None,
                Some(name),
                None,
            )
            .unwrap(),
        )
    };
    let exact = |name: &str| {
        Arc::new(
            ExtensionCatalogDeclarationTypeUse::new(
                ExtensionCatalogDeclarationTypeUseKind::Exact,
                Some(builtin(name)),
                None,
                Vec::new(),
            )
            .unwrap(),
        )
    };
    let identity = PostgreSQLCallableIdentity::new("shared", vec![builtin("text")]).unwrap();
    let declaration =
        PostgreSQLCallableDeclaration::new("shared", vec![exact("text")], Some(Arc::new(identity)))
            .unwrap();
    let evidence = ExtensionCatalogEntryEvidence::new(
        ExtensionCatalogMatchability::ExactMatchable,
        exposure,
        Vec::new(),
        positions.to_vec(),
    )
    .unwrap();
    _ExtensionCatalogEntry::ExtensionScalarFunctionCatalogEntry(Arc::new(
        ExtensionScalarFunctionCatalogEntry::new(
            Arc::new(declaration),
            exact(result),
            PostgreSQLNullCallBehavior::Strict,
            PostgreSQLVolatility::Immutable,
            PostgreSQLParallelSafety::Safe,
            false,
            false,
            false,
            false,
            Arc::new(evidence),
        )
        .unwrap(),
    ))
}

/// `_pietto_project_extension_provider._catalog(entries, source_count=)`.
pub fn provider_catalog(
    entries: &[_ExtensionCatalogEntry],
    source_count: usize,
) -> Arc<ConstructedExtensionCatalog> {
    let labels: Vec<String> = (0..source_count).map(|p| format!("source-{p}")).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    catalog::artifact(
        &catalog::reference("slice8", "catalog-release"),
        &catalog::target(),
        &labels,
        entries,
    )
}

/// `_pietto_project_extension_inspection._direct_catalog()`.
pub fn direct_catalog() -> Arc<ConstructedExtensionCatalog> {
    catalog::artifact(
        &catalog::reference("direct", "catalog-release-1"),
        &catalog::target(),
        &["source-0"],
        &[scalar_entry(
            &[0],
            "text",
            ExtensionCatalogExposure::DirectSqlSurface,
        )],
    )
}

/// `_pietto_project_extension_inspection._key(name, extension="example_extension")`.
pub fn extension_key(name: &str) -> Arc<CapabilityKey> {
    Arc::new(
        CapabilityKey::new(
            CapabilityDomain::ExtensionSignature,
            Some(name),
            Some("exact signature"),
            &["semantic", "text", "only"],
            Some("typed selector is separate"),
            Some("postgresql"),
            Some("example_extension"),
        )
        .unwrap(),
    )
}

/// One `_context` binding: selector position, scope, selection.
pub type Binding = (
    i64,
    Arc<ExtensionCatalogLookupScope>,
    Arc<ExtensionCatalogSelectionResult>,
);

/// `_pietto_project_extension_inspection._context(requirements, *bindings)`.
pub fn provider_context(
    requirements: &Arc<CapabilityRequirementCollection>,
    bindings: &[Binding],
) -> Arc<ExtensionSignatureProviderContext> {
    let occurrences = bindings
        .iter()
        .map(|(position, scope, _)| {
            let selector = Arc::new(ExtensionSignatureRequirementSelector {
                scope: Arc::clone(scope),
            });
            Arc::new(
                ExtensionSignatureRequirementSelectorOccurrence::new(*position, selector).unwrap(),
            )
        })
        .collect();
    let selectors =
        ExtensionSignatureRequirementSelectors::new(Arc::clone(requirements), occurrences).unwrap();
    let selections = bindings
        .iter()
        .map(|(position, _, selection)| {
            Arc::new(
                ExtensionSignatureProviderSelectionOccurrence::new(
                    *position,
                    Arc::clone(selection),
                )
                .unwrap(),
            )
        })
        .collect();
    Arc::new(ExtensionSignatureProviderContext::new(Arc::new(selectors), selections).unwrap())
}

/// `_pietto_project_explain_evidence._selected_context(name=)`.
pub fn selected_context(name: &str) -> Arc<ExtensionSignatureProviderContext> {
    let catalog = direct_catalog();
    let requirements = requirements("consumer", name, &[extension_key(name)]);
    provider_context(
        &requirements,
        &[(
            0,
            Arc::clone(&catalog.exact_entry_groups[0].scope),
            catalog::selection(&catalog),
        )],
    )
}

/// The five authorities `_authorities` returns.
pub struct Authority {
    pub package: Arc<ProjectExplainPackageRequirementProjection>,
    pub matrix: Arc<ProjectExplainRequirementTargetMatrix>,
    pub package_facts: Arc<PackageInspectionFactSet>,
    pub capability_facts: Vec<Arc<CapabilityInspectionFactSet>>,
    pub slots: Vec<Option<Arc<ExtensionCatalogInspectionFactSet>>>,
}

impl Authority {
    /// `_project_extension_catalog_evidence(*authority[:-1], slots)`.
    pub fn evidence(
        &self,
        slots: &[Option<Arc<ExtensionCatalogInspectionFactSet>>],
    ) -> Result<Arc<ProjectExplainExtensionCatalogEvidenceProjection>, PyError> {
        _project_extension_catalog_evidence(
            &self.package,
            &self.matrix,
            &self.package_facts,
            &self.capability_facts,
            slots,
        )
    }
}

/// `_authorities(root, provider_contexts, requirements, blocked_targets=)`: every package binds
/// `requirements`, one target per provider context.
pub fn authorities(
    root: &Path,
    provider_contexts: &[Option<Arc<ExtensionSignatureProviderContext>>],
    requirements: &Arc<CapabilityRequirementCollection>,
    blocked_targets: &[usize],
) -> Authority {
    let package_facts = simple_inspection(root);
    let contexts: Vec<_> = provider_contexts
        .iter()
        .enumerate()
        .map(|(position, provider)| {
            context(
                position as i64,
                blocked_targets.contains(&position),
                provider.clone(),
            )
        })
        .collect();
    let catalog_facts: Vec<_> = provider_contexts
        .iter()
        .map(|provider| {
            provider
                .as_ref()
                .map(|provider| build_extension_catalog_inspection(provider).unwrap())
        })
        .collect();
    let collections = vec![Some(Arc::clone(requirements)); package_facts.inspection.packages.len()];
    let capability_facts = capability_facts_over(&package_facts, &collections, &contexts);
    let package =
        _project_package_requirement_provenance(&package_facts, &capability_facts).unwrap();
    let matrix =
        _project_requirement_target_matrix(&package, &package_facts, &capability_facts).unwrap();
    let slots = package_facts
        .inspection
        .packages
        .iter()
        .flat_map(|_| catalog_facts.iter().cloned())
        .collect();
    Authority {
        package,
        matrix,
        package_facts,
        capability_facts,
        slots,
    }
}

/// The four sections `_compose_project_explain_payload` takes.
#[derive(Clone)]
pub struct Sections {
    pub package: Arc<ProjectExplainPackageRequirementProjection>,
    pub matrix: Arc<ProjectExplainRequirementTargetMatrix>,
    pub evidence: Arc<ProjectExplainExtensionCatalogEvidenceProjection>,
    pub portability: Arc<ProjectExplainProjectPortability>,
}

impl Sections {
    /// `_payload(sections)`.
    pub fn payload(&self) -> Result<Arc<ProjectExplainPayload>, PyError> {
        _compose_project_explain_payload(
            &self.package,
            &self.matrix,
            &self.evidence,
            &self.portability,
        )
    }
}

/// `_sections(root, provider_contexts, requirements, blocked_targets=)`: only checked
/// evaluations keep their catalog slot.
pub fn sections(
    root: &Path,
    provider_contexts: &[Option<Arc<ExtensionSignatureProviderContext>>],
    requirements: &Arc<CapabilityRequirementCollection>,
    blocked_targets: &[usize],
) -> Sections {
    let authority = authorities(root, provider_contexts, requirements, blocked_targets);
    let usable: Vec<_> = authority
        .matrix
        .package_target_evaluations
        .iter()
        .zip(&authority.slots)
        .map(|(evaluation, facts)| {
            (evaluation.state == ProjectExplainEvaluationState::Checked)
                .then(|| facts.clone())
                .flatten()
        })
        .collect();
    let evidence = authority.evidence(&usable).unwrap();
    let portability = _derive_project_portability(&authority.package, &authority.matrix).unwrap();
    Sections {
        package: authority.package,
        matrix: authority.matrix,
        evidence,
        portability,
    }
}

/// `_selected_sections(root, target_count=, name=)`.
pub fn selected_sections(root: &Path, target_count: usize, name: &str) -> Sections {
    let context = selected_context(name);
    sections(
        root,
        &vec![Some(Arc::clone(&context)); target_count],
        &context.selectors.requirements,
        &[],
    )
}

/// `_nonextension_sections(root, name=)`.
pub fn nonextension_sections(root: &Path, name: &str) -> Sections {
    sections(
        root,
        &[None],
        &requirements("consumer", name, &[int_key()]),
        &[],
    )
}

/// `_blocked_sections(root, name=)`.
pub fn blocked_sections(root: &Path, name: &str) -> Sections {
    let context = selected_context(name);
    sections(
        root,
        &[Some(Arc::clone(&context))],
        &context.selectors.requirements,
        &[0],
    )
}

/// `_empty_sections(root)`: the selected package section over no evaluated target.
pub fn empty_sections(root: &Path) -> Sections {
    let package = selected_sections(root, 1, "selected").package;
    let matrix = _project_empty_requirement_target_matrix(&package).unwrap();
    let evidence = Arc::new(ProjectExplainExtensionCatalogEvidenceProjection {
        contexts: Vec::new(),
    });
    let portability = _derive_project_portability(&package, &matrix).unwrap();
    Sections {
        package,
        matrix,
        evidence,
        portability,
    }
}

/// `_pietto_project_explain_portability._package_projection(root, requirement_count)`.
pub fn package_projection(
    root: &Path,
    requirement_count: usize,
) -> Arc<ProjectExplainPackageRequirementProjection> {
    let keys: Vec<_> = (0..requirement_count)
        .map(|position| {
            key(
                CapabilityDomain::LogicalType,
                Some(&format!("Type{position}")),
                None,
                None,
            )
        })
        .collect();
    projection(
        root,
        None,
        Some(requirements("project", "requirements", &keys)),
    )
}

/// `_package_projection(root, requirement_count)` with `_matrix(..., target_count=)` taken
/// through the pipeline: the root alone binds the requirements, every target checked.
pub fn target_matrix(
    root: &Path,
    requirement_count: usize,
    target_count: usize,
) -> (
    Arc<ProjectExplainPackageRequirementProjection>,
    Arc<ProjectExplainRequirementTargetMatrix>,
) {
    let keys: Vec<_> = (0..requirement_count)
        .map(|position| {
            key(
                CapabilityDomain::LogicalType,
                Some(&format!("Type{position}")),
                None,
                None,
            )
        })
        .collect();
    let package_facts = simple_inspection(root);
    let contexts: Vec<_> = (0..target_count)
        .map(|position| context(position as i64, false, None))
        .collect();
    let capability_facts = capability_facts_over(
        &package_facts,
        &[None, Some(requirements("project", "requirements", &keys))],
        &contexts,
    );
    let package =
        _project_package_requirement_provenance(&package_facts, &capability_facts).unwrap();
    let matrix =
        _project_requirement_target_matrix(&package, &package_facts, &capability_facts).unwrap();
    (package, matrix)
}

//! Builders of lane l5fp-pkg2 for this crate: the `_profile`, `_requirements`,
//! `_compiler_ledger`, `_project_ledger` and `_loaded_packages` helpers of the capability tests
//! (`test_project_capability_availability.py`, `_pietto_project_capability.py`).
#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;

use pietto_capability::_project::capability_availability::{
    CapabilityProfileAvailabilityOccurrence, CapabilityProfileAvailabilityOwner,
    CompilerCapabilityProfileAvailabilityAuthority, CompilerCapabilityProfileAvailabilityLedger,
    ProjectCapabilityProfileAvailabilityLedger,
};
use pietto_package::_project::package_load_plan::{
    _build_package_load_plan, LoadedDependencyPackage,
};
use pietto_package::_project::package_loader::LoadedRootPackage;
use pietto_package::py::LoadedRootPackageOrVerifiedRootPackage;
use pietto_project_core::_project::model::ProjectRoot;
use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileBaseOccurrence, CapabilityProfileIdentity, CapabilityProfileKind,
    CapabilityProfileReference, CapabilityProfileSchemaVersion, CapabilityProfileTarget,
    CapabilityProfileTargetKind, CapabilityRequirementCollection,
    CapabilityRequirementCollectionIdentity, CapabilityRequirementOccurrence,
    StaticCapabilityProfile,
};

use crate::forge::{self, FRAMES, Manifest};

/// `CapabilityProfileReference(CapabilityProfileIdentity("pietto.targets", name), release)`.
pub fn reference(name: &str, release: &str) -> Arc<CapabilityProfileReference> {
    Arc::new(
        CapabilityProfileReference::new(
            Arc::new(CapabilityProfileIdentity::new("pietto.targets", name).unwrap()),
            release,
        )
        .unwrap(),
    )
}

/// `_profile(name, declared_base=...)` of `test_project_capability_availability.py`.
pub fn profile(
    name: &str,
    declared_base: Option<Arc<CapabilityProfileReference>>,
) -> Arc<StaticCapabilityProfile> {
    let reference = reference(name, "profile release");
    let overlay = declared_base.is_some();
    let target = CapabilityProfileTarget::new(
        if overlay {
            CapabilityProfileTargetKind::Extension
        } else {
            CapabilityProfileTargetKind::Database
        },
        "PostgreSQL",
        "16",
        overlay.then_some(name),
        overlay.then_some("extension release"),
    )
    .unwrap();
    let bases = declared_base
        .map(|base| {
            vec![Arc::new(
                CapabilityProfileBaseOccurrence::new(Arc::clone(&reference), 0, base).unwrap(),
            )]
        })
        .unwrap_or_default();
    Arc::new(
        StaticCapabilityProfile::new(
            CapabilityProfileSchemaVersion::ProfileV1,
            reference,
            Arc::new(target),
            if overlay {
                CapabilityProfileKind::Overlay
            } else {
                CapabilityProfileKind::Base
            },
            bases,
            Vec::new(),
        )
        .unwrap(),
    )
}

/// `_requirements(name, empty=...)`: one `scalar_function` requirement, or none.
pub fn requirements(name: &str, empty: bool) -> Arc<CapabilityRequirementCollection> {
    let identity =
        Arc::new(CapabilityRequirementCollectionIdentity::new("consumer", name).unwrap());
    let occurrences = if empty {
        Vec::new()
    } else {
        let key = CapabilityKey::new(
            CapabilityDomain::ScalarFunction,
            Some("feature"),
            Some("signature"),
            &[],
            None,
            None,
            None,
        )
        .unwrap();
        vec![Arc::new(
            CapabilityRequirementOccurrence::new(Arc::clone(&identity), 0, Arc::new(key)).unwrap(),
        )]
    };
    Arc::new(CapabilityRequirementCollection::new(identity, occurrences).unwrap())
}

pub fn compiler() -> CapabilityProfileAvailabilityOwner {
    CapabilityProfileAvailabilityOwner::CompilerCapabilityProfileAvailabilityAuthority(
        CompilerCapabilityProfileAvailabilityAuthority::Compiler,
    )
}

/// `CapabilityProfileAvailabilityOccurrence(owner, position, profile)`.
pub fn occurrence(
    owner: CapabilityProfileAvailabilityOwner,
    position: i64,
    profile: &Arc<StaticCapabilityProfile>,
) -> Arc<CapabilityProfileAvailabilityOccurrence> {
    Arc::new(
        CapabilityProfileAvailabilityOccurrence::new(owner, position, Arc::clone(profile)).unwrap(),
    )
}

/// `_compiler_ledger(*profiles)`.
pub fn compiler_ledger(
    profiles: &[&Arc<StaticCapabilityProfile>],
) -> Arc<CompilerCapabilityProfileAvailabilityLedger> {
    Arc::new(
        CompilerCapabilityProfileAvailabilityLedger::new(
            profiles
                .iter()
                .enumerate()
                .map(|(position, profile)| occurrence(compiler(), position as i64, profile))
                .collect(),
        )
        .unwrap(),
    )
}

/// `ProjectRoot(path)`.
pub fn project_root(path: &str) -> Arc<ProjectRoot> {
    Arc::new(ProjectRoot {
        path: pyvalue::PyStr::from(path),
    })
}

/// `_project_ledger(project, *profiles)`.
pub fn project_ledger(
    project: &Arc<ProjectRoot>,
    profiles: &[&Arc<StaticCapabilityProfile>],
) -> Arc<ProjectCapabilityProfileAvailabilityLedger> {
    Arc::new(
        ProjectCapabilityProfileAvailabilityLedger::new(
            Arc::clone(project),
            profiles
                .iter()
                .enumerate()
                .map(|(position, profile)| {
                    occurrence(
                        CapabilityProfileAvailabilityOwner::ProjectRoot(Arc::clone(project)),
                        position as i64,
                        profile,
                    )
                })
                .collect(),
        )
        .unwrap(),
    )
}

/// `_loaded_packages(tmp_path)`: the root `root` and its dependency `deps/dependency`.
pub fn loaded_packages(tag: &str) -> (Arc<LoadedRootPackage>, Arc<LoadedDependencyPackage>) {
    let project = forge::temp_dir(tag);
    let dependency_digest = forge::write_package(
        &project,
        "deps/dependency",
        &Manifest::package(1)
            .with_coordinate("example", "dependency", "1.0.0")
            .bytes(),
    );
    let root_digest = forge::write_package(
        &project,
        "root",
        &Manifest::package(1)
            .with_dependencies(&[[
                "example",
                "dependency",
                "1.0.0",
                &dependency_digest,
                "../deps/dependency",
            ]])
            .bytes(),
    );
    let root = forge::load_root(&project, "root", &root_digest);
    let result = _build_package_load_plan(
        &LoadedRootPackageOrVerifiedRootPackage::LoadedRootPackage(Arc::clone(&root)),
        FRAMES,
    );
    assert!(result.ok(), "{:?}", result.errors);
    let plan = result.plan.unwrap();
    let pietto_package::_project::package_load_plan::LoadedPackage::LoadedDependencyPackage(
        dependency,
    ) = &plan.entries[0].package
    else {
        panic!("the first entry is the dependency");
    };
    (root, Arc::clone(dependency))
}

pub fn exists(path: &Path) -> bool {
    path.exists()
}

// ---------------------------------------------------------------------------------------------
// `_pietto_project_capability.py`

use pietto_capability::_project::capability_availability::{
    DeclaredCapabilityProfileAvailabilityReady, DeclaredCapabilityProfileAvailabilityResult,
    PackageCapabilityRequirementBinding, build_declared_capability_profile_availability,
};
use pietto_package::_project::package_load_plan::LoadedPackage;
use pietto_semantic::semantic::capability_composition::{
    CapabilityProfileCompositionResult, CapabilityProfileCompositionSuccess,
    compose_capability_profiles,
};
use pietto_semantic::semantic::capability_facts::{
    CapabilityDisposition, CapabilityDispositionKind, CapabilityEvidence, CapabilityEvidenceSource,
    CapabilityFact, CapabilitySupport,
};
use pietto_semantic::semantic::capability_profiles::CapabilityProfileFactOccurrence;

/// `_PROVIDER_FACTS`: the five provider families in order.
pub fn provider_facts() -> Vec<Arc<CapabilityFact>> {
    use pietto_semantic::semantic::{
        capability_aggregates, capability_contexts, capability_inventory, capability_signatures,
        capability_windows,
    };
    [
        &*capability_inventory::_CAPABILITY_FACTS,
        &*capability_signatures::_CAPABILITY_SIGNATURE_FACTS,
        &*capability_contexts::_CAPABILITY_CONTEXT_FACTS,
        &*capability_aggregates::_AGGREGATE_CAPABILITY_FACTS,
        &*capability_windows::_WINDOW_CAPABILITY_FACTS,
    ]
    .into_iter()
    .flatten()
    .cloned()
    .collect()
}

/// `_SUPPORTED_PROVIDER_FACT`.
pub fn supported_provider_fact() -> Arc<CapabilityFact> {
    provider_facts()
        .into_iter()
        .find(|fact| fact.support == CapabilitySupport::Supported)
        .unwrap()
}

/// `_base(name, facts=...)`: a PostgreSQL 16 base profile.
pub fn base(name: &str, facts: &[Arc<CapabilityFact>]) -> Arc<StaticCapabilityProfile> {
    let owner = reference(name, "profile release");
    Arc::new(
        StaticCapabilityProfile::new(
            CapabilityProfileSchemaVersion::ProfileV1,
            Arc::clone(&owner),
            Arc::new(
                CapabilityProfileTarget::new(
                    CapabilityProfileTargetKind::Database,
                    "PostgreSQL",
                    "16",
                    None,
                    None,
                )
                .unwrap(),
            ),
            CapabilityProfileKind::Base,
            Vec::new(),
            facts
                .iter()
                .enumerate()
                .map(|(position, fact)| {
                    Arc::new(
                        CapabilityProfileFactOccurrence::new(
                            Arc::clone(&owner),
                            position as i64,
                            Arc::clone(fact),
                        )
                        .unwrap(),
                    )
                })
                .collect(),
        )
        .unwrap(),
    )
}

/// `_target_fact(key, reference="target declaration")`: supported, no disposition.
pub fn target_fact(key: &Arc<CapabilityKey>) -> Arc<CapabilityFact> {
    Arc::new(
        CapabilityFact::new(
            Arc::clone(key),
            CapabilitySupport::Supported,
            Arc::new(
                CapabilityDisposition::new(CapabilityDispositionKind::None, None, None).unwrap(),
            ),
            vec![Arc::new(
                CapabilityEvidence::new(
                    CapabilityEvidenceSource::Test,
                    "tests/test_project_capability_checking.py",
                    "target declaration",
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap(),
            )],
        )
        .unwrap(),
    )
}

/// `_success(base, overlays)`.
pub fn success(
    base: &Arc<StaticCapabilityProfile>,
    overlays: &[Arc<StaticCapabilityProfile>],
) -> Arc<CapabilityProfileCompositionSuccess> {
    match compose_capability_profiles(base, overlays) {
        CapabilityProfileCompositionResult::CapabilityProfileCompositionSuccess(success) => success,
        other => panic!("expected a composition, got {other:?}"),
    }
}

/// `_composition(*facts)`: the base `base` with the facts, composed alone.
pub fn composition(facts: &[Arc<CapabilityFact>]) -> Arc<CapabilityProfileCompositionSuccess> {
    success(&base("base", facts), &[])
}

/// `_availability(composition, *profiles)`: the compiler declares the profiles (by default the
/// composition's dependency order).
pub fn availability(
    composition: &CapabilityProfileCompositionSuccess,
    profiles: Option<&[&Arc<StaticCapabilityProfile>]>,
) -> Arc<DeclaredCapabilityProfileAvailabilityReady> {
    let selected: Vec<&Arc<StaticCapabilityProfile>> = match profiles {
        Some(profiles) => profiles.to_vec(),
        None => composition.dependency_order.iter().collect(),
    };
    match build_declared_capability_profile_availability(&compiler_ledger(&selected), None) {
        DeclaredCapabilityProfileAvailabilityResult::DeclaredCapabilityProfileAvailabilityReady(
            ready,
        ) => ready,
        other => panic!("expected ready availability, got {other:?}"),
    }
}

/// `_requirements(*keys)` of the helper: identity `consumer`/`slice6`.
pub fn slice_requirements(keys: &[Arc<CapabilityKey>]) -> Arc<CapabilityRequirementCollection> {
    let identity =
        Arc::new(CapabilityRequirementCollectionIdentity::new("consumer", "slice6").unwrap());
    Arc::new(
        CapabilityRequirementCollection::new(
            Arc::clone(&identity),
            keys.iter()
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
                .collect(),
        )
        .unwrap(),
    )
}

/// `_binding(package, *keys)`.
pub fn binding(
    package: &LoadedPackage,
    keys: &[Arc<CapabilityKey>],
) -> Arc<PackageCapabilityRequirementBinding> {
    Arc::new(PackageCapabilityRequirementBinding {
        package: package.clone(),
        requirements: slice_requirements(keys),
    })
}

pub fn root_package(root: &Arc<LoadedRootPackage>) -> LoadedPackage {
    LoadedPackage::LoadedRootPackage(Arc::clone(root))
}

pub fn dependency_package(dependency: &Arc<LoadedDependencyPackage>) -> LoadedPackage {
    LoadedPackage::LoadedDependencyPackage(Arc::clone(dependency))
}

/// `_context(position, composition, availability)`.
pub fn context(
    position: i64,
    composition: &Arc<CapabilityProfileCompositionSuccess>,
    availability: Option<&Arc<DeclaredCapabilityProfileAvailabilityReady>>,
) -> Arc<pietto_capability::_project::capability_matrix::CapabilityCheckingTargetContext> {
    Arc::new(
        pietto_capability::_project::capability_matrix::CapabilityCheckingTargetContext::new(
            position,
            Arc::clone(composition),
            availability.map_or_else(|| self::availability(composition, None), Arc::clone),
            None,
        )
        .unwrap(),
    )
}

// ---------------------------------------------------------------------------------------------
// The extension-catalog helpers (`_pietto_project_extension_{catalog,availability,provider,
// inspection}.py`).

use pietto_capability::_project::extension_catalog_availability::{
    DeclaredExtensionCatalogAvailability, ExtensionCatalogAvailabilityDeclaration,
    ExtensionCatalogAvailabilityOwner, ExtensionCatalogSelectionResult, select_extension_catalog,
};
use pietto_capability::_project::extension_signature_provider::{
    ExtensionSignatureProviderContext, ExtensionSignatureProviderSelectionOccurrence,
};
use pietto_semantic::semantic::extension_catalog as ec;
use pietto_semantic::semantic::extension_signature_requirements::{
    ExtensionSignatureRequirementSelector, ExtensionSignatureRequirementSelectorOccurrence,
    ExtensionSignatureRequirementSelectors,
};

/// `ExtensionCatalogReference(ExtensionCatalogIdentity("org.example.catalogs", name), release)`.
pub fn catalog_reference(name: &str, release: &str) -> Arc<ec::ExtensionCatalogReference> {
    Arc::new(
        ec::ExtensionCatalogReference::new(
            Arc::new(ec::ExtensionCatalogIdentity::new("org.example.catalogs", name).unwrap()),
            release,
        )
        .unwrap(),
    )
}

/// `_target(database_release=...)`: PostgreSQL / `example_extension` 2.0.
pub fn catalog_target(database_release: &str) -> Arc<ec::ExtensionCatalogTarget> {
    Arc::new(
        ec::ExtensionCatalogTarget::new("PostgreSQL", database_release, "example_extension", "2.0")
            .unwrap(),
    )
}

/// `_builtin(name)`.
pub fn builtin(name: &str) -> Arc<ec::ExtensionCatalogTypeReference> {
    Arc::new(
        ec::ExtensionCatalogTypeReference::new(
            ec::ExtensionCatalogTypeReferenceKind::PostgresBuiltin,
            None,
            Some(name),
            None,
        )
        .unwrap(),
    )
}

fn exact(
    reference: &Arc<ec::ExtensionCatalogTypeReference>,
) -> Arc<ec::ExtensionCatalogDeclarationTypeUse> {
    Arc::new(
        ec::ExtensionCatalogDeclarationTypeUse::new(
            ec::ExtensionCatalogDeclarationTypeUseKind::Exact,
            Some(Arc::clone(reference)),
            None,
            Vec::new(),
        )
        .unwrap(),
    )
}

/// `catalog_slice._scalar_entry(positions, name="shared", result=..., exposure=...)`: a strict,
/// immutable, parallel-safe `name(text)`.
pub fn scalar_entry(
    positions: &[i64],
    result: &str,
    exposure: ec::ExtensionCatalogExposure,
) -> ec::_ExtensionCatalogEntry {
    let text = builtin("text");
    let declaration = ec::PostgreSQLCallableDeclaration::new(
        "shared",
        vec![exact(&text)],
        Some(Arc::new(
            ec::PostgreSQLCallableIdentity::new("shared", vec![text]).unwrap(),
        )),
    )
    .unwrap();
    ec::_ExtensionCatalogEntry::ExtensionScalarFunctionCatalogEntry(Arc::new(
        ec::ExtensionScalarFunctionCatalogEntry::new(
            Arc::new(declaration),
            exact(&builtin(result)),
            ec::PostgreSQLNullCallBehavior::Strict,
            ec::PostgreSQLVolatility::Immutable,
            ec::PostgreSQLParallelSafety::Safe,
            false,
            false,
            false,
            false,
            Arc::new(
                ec::ExtensionCatalogEntryEvidence::new(
                    ec::ExtensionCatalogMatchability::ExactMatchable,
                    exposure,
                    Vec::new(),
                    positions.to_vec(),
                )
                .unwrap(),
            ),
        )
        .unwrap(),
    ))
}

/// `availability_slice._artifact(reference=..., target=..., source_labels=source-0.., entries=...)`.
pub fn catalog(
    reference: &Arc<ec::ExtensionCatalogReference>,
    target: &Arc<ec::ExtensionCatalogTarget>,
    source_count: usize,
    entries: &[ec::_ExtensionCatalogEntry],
) -> Arc<ec::ConstructedExtensionCatalog> {
    let owner = catalog_reference(&reference.identity.name, &reference.release);
    let sources = (0..source_count)
        .map(|position| {
            let label = format!("source-{position}");
            Arc::new(
                ec::ExtensionCatalogSourceOccurrence::new(
                    Arc::clone(&owner),
                    position as i64,
                    Arc::new(
                        ec::ExtensionCatalogSourceProvenance::new(
                            "example/upstream",
                            &label,
                            &format!("sql/{label}.sql:declaration"),
                            &format!("curation-{label}"),
                        )
                        .unwrap(),
                    ),
                )
                .unwrap(),
            )
        })
        .collect();
    let metadata = Arc::new(
        ec::ExtensionCatalogMetadata::new(
            ec::ExtensionCatalogSchemaVersion::ExtensionCatalogV1,
            Arc::clone(reference),
            Arc::clone(target),
            sources,
        )
        .unwrap(),
    );
    let result = ec::_construct_extension_catalog(&metadata, entries, &[]).unwrap();
    assert!(result.failures.is_empty(), "{:?}", result.failures);
    result.catalog.expect("a catalog")
}

/// `_selection(catalog)`: the compiler declares only `catalog`; select its own target.
pub fn selection(
    catalog: &Arc<ec::ConstructedExtensionCatalog>,
) -> Arc<ExtensionCatalogSelectionResult> {
    let availability = Arc::new(
        DeclaredExtensionCatalogAvailability::new(vec![Arc::new(
            ExtensionCatalogAvailabilityDeclaration::new(
                ExtensionCatalogAvailabilityOwner::Compiler,
                0,
                Arc::clone(catalog),
                None,
            )
            .unwrap(),
        )])
        .unwrap(),
    );
    select_extension_catalog(&availability, &catalog.metadata.target, None).unwrap()
}

/// `inspection_slice._key(name, extension=...)`.
pub fn extension_key(name: &str, extension: &str) -> Arc<CapabilityKey> {
    Arc::new(
        CapabilityKey::new(
            pietto_semantic::semantic::capability_facts::CapabilityDomain::ExtensionSignature,
            Some(name),
            Some("exact signature"),
            &["semantic", "text", "only"],
            Some("typed selector is separate"),
            Some("postgresql"),
            Some(extension),
        )
        .unwrap(),
    )
}

/// `inspection_slice._context(requirements, (position, scope, selection), ...)`.
pub fn provider_context(
    requirements: &Arc<CapabilityRequirementCollection>,
    bindings: &[(
        i64,
        Arc<ec::ExtensionCatalogLookupScope>,
        Arc<ExtensionCatalogSelectionResult>,
    )],
) -> Arc<ExtensionSignatureProviderContext> {
    let selectors = ExtensionSignatureRequirementSelectors::new(
        Arc::clone(requirements),
        bindings
            .iter()
            .map(|(position, scope, _)| {
                Arc::new(
                    ExtensionSignatureRequirementSelectorOccurrence::new(
                        *position,
                        Arc::new(ExtensionSignatureRequirementSelector {
                            scope: Arc::clone(scope),
                        }),
                    )
                    .unwrap(),
                )
            })
            .collect(),
    )
    .unwrap();
    Arc::new(
        ExtensionSignatureProviderContext::new(
            Arc::new(selectors),
            bindings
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
                .collect(),
        )
        .unwrap(),
    )
}

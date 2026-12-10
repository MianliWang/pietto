//! Builders of lane l5fp-pkg2 for this crate: a schema 4 project from source text and the
//! Project Explain runtime over it.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_explain::_project_explain::composition::ProjectExplainPayload;
use pietto_explain::_project_explain::runtime_builder::{
    _build_project_explain_runtime, ProjectExplainRuntimeBuildResult,
};
use pietto_package::py::StrOrPath;

use crate::forge::{self, Manifest};

/// The frames of `_build_project_explain_runtime` under the CLI (`explain_oracle.rs`).
pub const FRAMES: u32 = 1000 - 3;

/// A schema 4 project: the package `package` with `manifest`, activated by `pietto.toml` with
/// its digest, then `environment` (the `[capability_environment]` block and what follows).
pub fn schema4_project(tag: &str, manifest: &Manifest, environment: &str) -> PathBuf {
    let project = forge::temp_dir(tag);
    let digest = forge::write_package(&project, "package", &manifest.bytes());
    let config = format!(
        "schema_version = 4\n\n[package]\npath = \"package\"\nnamespace = {}\nname = {}\n\
         version = {}\nsha256 = \"{digest}\"\n\n{environment}",
        forge::toml_string(&manifest.namespace),
        forge::toml_string(&manifest.name),
        forge::toml_string(&manifest.version),
    );
    std::fs::write(project.join("pietto.toml"), config).expect("pietto.toml");
    project
}

/// `_build_project_explain_runtime(project)`.
pub fn runtime(project: &Path) -> ProjectExplainRuntimeBuildResult {
    _build_project_explain_runtime(&StrOrPath::Path(project.to_path_buf()), FRAMES)
        .expect("a runtime result")
}

/// A real payload: the runtime's over the smallest successful project (the explain corpus's
/// `undeclared_no_targets`).
pub fn payload() -> Arc<ProjectExplainPayload> {
    let project = schema4_project(
        "payload",
        &Manifest::package(1),
        "[capability_environment]\n",
    );
    let result = runtime(&project);
    assert!(result.envelope.ok, "{:?}", result.envelope.diagnostics);
    Arc::clone(result.envelope.payload.as_ref().expect("a payload"))
}

// ---------------------------------------------------------------------------------------------
// The matrix helpers: `_pietto_project_capability.py` beyond the capability crate's builders,
// `_pietto_project_package._simple_inspection`, `_pietto_project_explain_requirements._requirements`
// and `_pietto_project_explain_matrix.py`.

use pietto_capability::_project::capability_availability::PackageCapabilityRequirementBinding;
use pietto_capability::_project::capability_inspection::{
    CapabilityInspectionFactSet, build_capability_inspection,
};
use pietto_capability::_project::capability_matrix::{
    CapabilityCheckingTargetContext, build_package_capability_checking_matrix,
};
use pietto_explain::_project_explain::compatibility_matrix_projection::{
    ProjectExplainCapabilityProfile, ProjectExplainCapabilitySupport,
    ProjectExplainCheckedEvidence, ProjectExplainCheckedStatus, ProjectExplainLookupSummary,
    ProjectExplainLookupVariant, ProjectExplainProfileKind, ProjectExplainProfileTargetKind,
};
use pietto_explain::_project_explain::package_requirement_projection::{
    _project_package_requirement_provenance, ProjectExplainPackageRequirementProjection,
};
use pietto_package::_project::package_inspection::{
    _build_package_inspection_fact_set, PackageInspectionFactSet,
};
use pietto_package::_project::package_load_plan::{_build_package_load_plan, LoadedPackage};
use pietto_package::py::LoadedRootPackageOrVerifiedRootPackage;
use pietto_semantic::semantic::capability_facts::{
    CapabilityDisposition, CapabilityDispositionKind, CapabilityEvidence, CapabilityEvidenceSource,
    CapabilityFact, CapabilityKey, CapabilitySupport,
};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileBaseOccurrence, CapabilityProfileFactOccurrence, CapabilityProfileKind,
    CapabilityProfileReference, CapabilityProfileSchemaVersion, CapabilityProfileTarget,
    CapabilityProfileTargetKind, CapabilityRequirementCollection,
    CapabilityRequirementCollectionIdentity, CapabilityRequirementOccurrence,
    StaticCapabilityProfile,
};

use crate::forge_l5fp_pkg2::capability;

fn profile_facts(
    owner: &Arc<CapabilityProfileReference>,
    facts: &[Arc<CapabilityFact>],
) -> Vec<Arc<CapabilityProfileFactOccurrence>> {
    facts
        .iter()
        .enumerate()
        .map(|(position, fact)| {
            Arc::new(
                CapabilityProfileFactOccurrence::new(
                    Arc::clone(owner),
                    position as i64,
                    Arc::clone(fact),
                )
                .unwrap(),
            )
        })
        .collect()
}

/// `checking_slice._base(name, profile_release=..., target_release=..., facts=...)`.
pub fn base(
    name: &str,
    profile_release: &str,
    target_release: &str,
    facts: &[Arc<CapabilityFact>],
) -> Arc<StaticCapabilityProfile> {
    let owner = capability::reference(name, profile_release);
    let target = CapabilityProfileTarget::new(
        CapabilityProfileTargetKind::Database,
        "PostgreSQL",
        target_release,
        None,
        None,
    )
    .unwrap();
    Arc::new(
        StaticCapabilityProfile::new(
            CapabilityProfileSchemaVersion::ProfileV1,
            Arc::clone(&owner),
            Arc::new(target),
            CapabilityProfileKind::Base,
            Vec::new(),
            profile_facts(&owner, facts),
        )
        .unwrap(),
    )
}

/// `checking_slice._overlay(name, declared_base, target_release=..., facts=...)`.
pub fn overlay(
    name: &str,
    declared_base: &Arc<CapabilityProfileReference>,
    target_release: &str,
    facts: &[Arc<CapabilityFact>],
) -> Arc<StaticCapabilityProfile> {
    let owner = capability::reference(name, "profile release");
    let target = CapabilityProfileTarget::new(
        CapabilityProfileTargetKind::Extension,
        "PostgreSQL",
        target_release,
        Some(name),
        Some("extension release"),
    )
    .unwrap();
    Arc::new(
        StaticCapabilityProfile::new(
            CapabilityProfileSchemaVersion::ProfileV1,
            Arc::clone(&owner),
            Arc::new(target),
            CapabilityProfileKind::Overlay,
            vec![Arc::new(
                CapabilityProfileBaseOccurrence::new(
                    Arc::clone(&owner),
                    0,
                    Arc::clone(declared_base),
                )
                .unwrap(),
            )],
            profile_facts(&owner, facts),
        )
        .unwrap(),
    )
}

/// `inspection_slice._fact(key, support=..., reference=...)`.
pub fn fact(
    key: &Arc<CapabilityKey>,
    support: CapabilitySupport,
    reference: &str,
) -> Arc<CapabilityFact> {
    Arc::new(
        CapabilityFact::new(
            Arc::clone(key),
            support,
            Arc::new(
                CapabilityDisposition::new(CapabilityDispositionKind::None, None, None).unwrap(),
            ),
            vec![Arc::new(
                CapabilityEvidence::new(
                    CapabilityEvidenceSource::Test,
                    "tests/slice8.py",
                    reference,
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

/// `inspection_slice._unique_supported_provider_facts()`.
pub fn unique_supported_provider_facts() -> Vec<Arc<CapabilityFact>> {
    let facts = capability::provider_facts();
    facts
        .iter()
        .filter(|fact| {
            fact.support == CapabilitySupport::Supported
                && facts.iter().filter(|other| other.key == fact.key).count() == 1
        })
        .cloned()
        .collect()
}

/// `slice3._requirements(namespace, name, *keys)`.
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

const SOURCE_B: &[u8] = b"shape Row:\n    value: Text\n";

/// `package_slice._write_package(project, path, name=..., assets=..., dependencies=...)`.
fn write_package(
    project: &Path,
    package_path: &str,
    name: &str,
    assets: &[(&str, &[u8])],
    dependencies: &[[&str; 5]],
) -> String {
    let manifest = Manifest::package(1)
        .with_coordinate("example", name, "1.0.0")
        .with_assets(
            &assets
                .iter()
                .map(|(path, _)| ("module_source", *path))
                .collect::<Vec<_>>(),
        )
        .with_dependencies(dependencies)
        .bytes();
    let package_root = project.join(package_path);
    std::fs::create_dir_all(&package_root).expect("package dir");
    std::fs::write(package_root.join(forge::MANIFEST_PATH), &manifest).expect("manifest");
    for (path, content) in assets {
        std::fs::write(package_root.join(path), content).expect("asset");
    }
    pietto_package::_project::package_loader::_compute_package_content_sha256(&manifest, assets)
}

/// `package_slice._simple_inspection(tmp, root_path=".", dependency_path="dep",
/// authored_path="dep")`: the root package (assets `a.pietto`, `b.pietto`) at the project root
/// and its dependency `dep`.
pub fn simple_inspection(tag: &str) -> Arc<PackageInspectionFactSet> {
    let project = forge::temp_dir(tag);
    let dependency_digest = write_package(
        &project,
        "dep",
        "dep",
        &[("main.pietto", forge::SOURCE)],
        &[],
    );
    let root_digest = write_package(
        &project,
        ".",
        "root",
        &[("a.pietto", forge::SOURCE), ("b.pietto", SOURCE_B)],
        &[["example", "dep", "1.0.0", &dependency_digest, "dep"]],
    );
    let root = forge::load_root(&project, ".", &root_digest);
    let plan = _build_package_load_plan(
        &LoadedRootPackageOrVerifiedRootPackage::LoadedRootPackage(root),
        forge::FRAMES,
    );
    assert!(plan.ok(), "{:?}", plan.errors);
    _build_package_inspection_fact_set(&Arc::new(plan)).unwrap()
}

/// The loaded package of each inspected package, in plan order.
pub fn loaded(package_facts: &PackageInspectionFactSet) -> Vec<LoadedPackage> {
    package_facts
        .inspection
        .packages
        .iter()
        .map(|package| package.entry.package.clone())
        .collect()
}

/// `build_capability_inspection(build_package_capability_checking_matrix(package, binding,
/// contexts))`.
pub fn inspect(
    package: &LoadedPackage,
    collection: Option<&Arc<CapabilityRequirementCollection>>,
    contexts: &[Arc<CapabilityCheckingTargetContext>],
) -> Arc<CapabilityInspectionFactSet> {
    let binding = collection.map(|requirements| {
        Arc::new(PackageCapabilityRequirementBinding {
            package: package.clone(),
            requirements: Arc::clone(requirements),
        })
    });
    build_capability_inspection(
        &build_package_capability_checking_matrix(package, binding.as_ref(), contexts.to_vec())
            .unwrap(),
    )
    .unwrap()
}

/// `_capability_facts(package_facts, collections, contexts)`.
pub fn capability_facts(
    package_facts: &PackageInspectionFactSet,
    collections: &[Option<Arc<CapabilityRequirementCollection>>],
    contexts: &[Arc<CapabilityCheckingTargetContext>],
) -> Vec<Arc<CapabilityInspectionFactSet>> {
    let packages = loaded(package_facts);
    assert_eq!(collections.len(), packages.len());
    packages
        .iter()
        .zip(collections)
        .map(|(package, collection)| inspect(package, collection.as_ref(), contexts))
        .collect()
}

/// `_authority(...)`'s triple.
pub struct Authority {
    pub projection: Arc<ProjectExplainPackageRequirementProjection>,
    pub package_facts: Arc<PackageInspectionFactSet>,
    pub capability_facts: Vec<Arc<CapabilityInspectionFactSet>>,
}

/// `_authority(root, collections, contexts)` of `test_project_explain_target_matrix.py`.
pub fn authority(
    tag: &str,
    collections: &[Option<Arc<CapabilityRequirementCollection>>],
    contexts: &[Arc<CapabilityCheckingTargetContext>],
) -> Authority {
    let package_facts = simple_inspection(tag);
    let capability_facts = capability_facts(&package_facts, collections, contexts);
    Authority {
        projection: _project_package_requirement_provenance(&package_facts, &capability_facts)
            .unwrap(),
        package_facts,
        capability_facts,
    }
}

/// `CapabilityKey(domain, subject=..., operation=..., context=..., dialect=..., extension=...)`.
pub fn key(
    domain: pietto_semantic::semantic::capability_facts::CapabilityDomain,
    subject: &str,
    operation: Option<&str>,
    context: Option<&str>,
    dialect: Option<&str>,
    extension: Option<&str>,
) -> Arc<CapabilityKey> {
    Arc::new(
        CapabilityKey::new(
            domain,
            Some(subject),
            operation,
            &[],
            context,
            dialect,
            extension,
        )
        .unwrap(),
    )
}

/// `_five_status_authority(root)`: one target whose dependency requirements are satisfied,
/// unsupported, absent, unknown and conflicting, in that order.
pub fn five_status_authority(tag: &str) -> Authority {
    use pietto_semantic::semantic::capability_facts::CapabilityDomain;
    let unique = unique_supported_provider_facts();
    let (first, second, third) = (&unique[0], &unique[1], &unique[2]);
    let absent_key = key(
        CapabilityDomain::LogicalType,
        "FutureScalar",
        Some("catalog_membership"),
        Some("builtin_registry"),
        None,
        None,
    );
    let unknown_key = key(
        CapabilityDomain::ExtensionSignature,
        "signature",
        None,
        None,
        Some("postgresql"),
        Some("PostGIS"),
    );
    let supported = CapabilitySupport::Supported;
    let unsupported = CapabilitySupport::ExplicitlyUnsupported;
    let base = base(
        "base",
        "profile release",
        "16",
        &[
            fact(&first.key, supported, "target"),
            fact(&second.key, unsupported, "target"),
            fact(&absent_key, supported, "target"),
            fact(&unknown_key, supported, "target"),
            fact(&third.key, supported, "conflict supported"),
        ],
    );
    let overlay = overlay(
        "overlay",
        &base.profile,
        "16",
        &[fact(&third.key, unsupported, "conflict unsupported")],
    );
    let composition = capability::success(&base, &[overlay]);
    let requirements = requirements(
        "dependency",
        "requirements",
        &[
            Arc::clone(&first.key),
            Arc::clone(&second.key),
            absent_key,
            unknown_key,
            Arc::clone(&third.key),
        ],
    );
    authority(
        tag,
        &[Some(requirements), None],
        &[capability::context(0, &composition, None)],
    )
}

/// `_simple_profile(name=..., kind=...)`.
pub fn simple_profile(
    name: &str,
    kind: ProjectExplainProfileKind,
) -> ProjectExplainCapabilityProfile {
    let base = kind == ProjectExplainProfileKind::Base;
    let profile = ProjectExplainCapabilityProfile {
        namespace: "pietto".to_owned(),
        name: name.to_owned(),
        profile_release: "profile release".to_owned(),
        kind,
        target_kind: if base {
            ProjectExplainProfileTargetKind::Database
        } else {
            ProjectExplainProfileTargetKind::Extension
        },
        database_family: "PostgreSQL".to_owned(),
        target_release: "16".to_owned(),
        extension_identity: (!base).then(|| name.to_owned()),
        extension_release: (!base).then(|| "extension release".to_owned()),
    };
    profile.__post_init__().unwrap();
    profile
}

/// `_lookup(variant, unsupported=...)`.
pub fn lookup(
    variant: ProjectExplainLookupVariant,
    unsupported: bool,
) -> Arc<ProjectExplainLookupSummary> {
    use ProjectExplainCapabilitySupport::{ExplicitlyUnsupported, Supported};
    let (reason, supports) = match variant {
        ProjectExplainLookupVariant::Found => (
            None,
            vec![if unsupported {
                ExplicitlyUnsupported
            } else {
                Supported
            }],
        ),
        ProjectExplainLookupVariant::Absent => (Some("no_catalog_entry"), Vec::new()),
        ProjectExplainLookupVariant::Unknown => (Some("not_evidenced"), Vec::new()),
        ProjectExplainLookupVariant::Conflict => (
            Some("conflicting_evidence"),
            vec![Supported, ExplicitlyUnsupported],
        ),
    };
    let summary = ProjectExplainLookupSummary {
        variant,
        reason: reason.map(str::to_owned),
        supports,
    };
    summary.__post_init__().unwrap();
    Arc::new(summary)
}

/// `_evidence_for(status)`.
pub fn evidence_for(status: ProjectExplainCheckedStatus) -> Arc<ProjectExplainCheckedEvidence> {
    use ProjectExplainLookupVariant::{Absent, Conflict, Found, Unknown};
    let (target, provider) = match status {
        ProjectExplainCheckedStatus::Unsupported => (lookup(Found, true), lookup(Found, false)),
        ProjectExplainCheckedStatus::Absent => (lookup(Found, false), lookup(Absent, false)),
        ProjectExplainCheckedStatus::Unknown => (lookup(Found, false), lookup(Unknown, false)),
        ProjectExplainCheckedStatus::Conflict => (lookup(Conflict, false), lookup(Found, false)),
        ProjectExplainCheckedStatus::Satisfied => (lookup(Found, false), lookup(Found, false)),
    };
    let evidence = ProjectExplainCheckedEvidence {
        target_lookup: target,
        provider_domain_complete: provider.variant != Unknown,
        provider_unknown_reason: None,
        provider_lookup: provider,
    };
    evidence.__post_init__().unwrap();
    Arc::new(evidence)
}

// ---------------------------------------------------------------------------------------------
// `_pietto_project_explain_composition.py` and the catalog helpers it calls
// (`_pietto_project_extension_{catalog,availability,provider,inspection}.py`,
// `_pietto_project_explain_evidence.py`).

use pietto_capability::_project::capability_availability::{
    DeclaredCapabilityProfileAvailabilityResult, build_declared_capability_profile_availability,
};
use pietto_capability::_project::extension_catalog_inspection::build_extension_catalog_inspection;
use pietto_capability::_project::extension_signature_provider::ExtensionSignatureProviderContext;
use pietto_explain::_project_explain::compatibility_matrix_projection::{
    ProjectExplainEvaluationState, ProjectExplainRequirementTargetMatrix,
};
use pietto_explain::_project_explain::composition::{
    _compose_project_explain_payload, ProjectExplainPayload as Payload,
};
use pietto_explain::_project_explain::extension_catalog_evidence_projection::{
    _project_extension_catalog_evidence, ProjectExplainCatalogCompletenessClaimKind,
    ProjectExplainCatalogCompletenessState, ProjectExplainCatalogEntryFamily,
    ProjectExplainCatalogExposure, ProjectExplainCatalogMatchability,
    ProjectExplainCatalogUnmodeledReason, ProjectExplainExtensionCatalogCompletenessClaim,
    ProjectExplainExtensionCatalogCompletenessEvidence,
    ProjectExplainExtensionCatalogEntryEvidence, ProjectExplainExtensionCatalogEvidenceProjection,
};
use pietto_explain::_project_explain::portability_projection::{
    _derive_project_portability, ProjectExplainProjectPortability,
};
use pietto_semantic::semantic::extension_catalog as ec;

/// `_Sections`: the four composed sections.
pub struct Sections {
    pub package: Arc<ProjectExplainPackageRequirementProjection>,
    pub matrix: Arc<ProjectExplainRequirementTargetMatrix>,
    pub evidence: Arc<ProjectExplainExtensionCatalogEvidenceProjection>,
    pub portability: Arc<ProjectExplainProjectPortability>,
}

/// `slice7._sections(root, provider_contexts, requirements, blocked_targets=...)` over
/// `slice5._authorities`: both packages bind `requirements`; one target per provider context.
pub fn sections(
    tag: &str,
    provider_contexts: &[Option<Arc<ExtensionSignatureProviderContext>>],
    requirements: &Arc<CapabilityRequirementCollection>,
    blocked_targets: &[usize],
) -> Sections {
    let package_facts = simple_inspection(tag);
    let mut contexts = Vec::new();
    let mut catalog_facts = Vec::new();
    for (position, provider_context) in provider_contexts.iter().enumerate() {
        let composition = capability::composition(&[]);
        let availability = if blocked_targets.contains(&position) {
            match build_declared_capability_profile_availability(&capability::compiler_ledger(&[]), None) {
                DeclaredCapabilityProfileAvailabilityResult::DeclaredCapabilityProfileAvailabilityReady(ready) => ready,
                other => panic!("expected ready availability, got {other:?}"),
            }
        } else {
            capability::availability(&composition, None)
        };
        contexts.push(Arc::new(
            CapabilityCheckingTargetContext::new(
                position as i64,
                composition,
                availability,
                provider_context.clone(),
            )
            .unwrap(),
        ));
        catalog_facts.push(
            provider_context
                .as_ref()
                .map(|context| build_extension_catalog_inspection(context).unwrap()),
        );
    }
    let collections = vec![Some(Arc::clone(requirements)); package_facts.inspection.packages.len()];
    let capability_facts = capability_facts(&package_facts, &collections, &contexts);
    let package =
        _project_package_requirement_provenance(&package_facts, &capability_facts).unwrap();
    let matrix = _project_requirement_target_matrix_(&package, &package_facts, &capability_facts);
    let slots: Vec<_> = (0..package_facts.inspection.packages.len())
        .flat_map(|_| catalog_facts.iter().cloned())
        .zip(&matrix.package_target_evaluations)
        .map(|(facts, evaluation)| {
            facts.filter(|_| evaluation.state == ProjectExplainEvaluationState::Checked)
        })
        .collect();
    let evidence = _project_extension_catalog_evidence(
        &package,
        &matrix,
        &package_facts,
        &capability_facts,
        &slots,
    )
    .unwrap();
    let portability = _derive_project_portability(&package, &matrix).unwrap();
    Sections {
        package,
        matrix,
        evidence,
        portability,
    }
}

fn _project_requirement_target_matrix_(
    package: &ProjectExplainPackageRequirementProjection,
    package_facts: &Arc<PackageInspectionFactSet>,
    capability_facts: &[Arc<CapabilityInspectionFactSet>],
) -> Arc<ProjectExplainRequirementTargetMatrix> {
    pietto_explain::_project_explain::compatibility_matrix_projection::_project_requirement_target_matrix(
        package,
        package_facts,
        capability_facts,
    )
    .unwrap()
}

/// `slice5._selected_context(name=...)`: the direct catalog (one `shared(text)` entry, one
/// source), selected for its own target, bound to one requirement.
pub fn selected_context(name: &str) -> Arc<ExtensionSignatureProviderContext> {
    let catalog = capability::catalog(
        &capability::catalog_reference("direct", "catalog-release-1"),
        &capability::catalog_target("17.4"),
        1,
        &[capability::scalar_entry(
            &[0],
            "text",
            ec::ExtensionCatalogExposure::DirectSqlSurface,
        )],
    );
    let requirements = requirements(
        "consumer",
        name,
        &[capability::extension_key(name, "example_extension")],
    );
    capability::provider_context(
        &requirements,
        &[(
            0,
            Arc::clone(&catalog.exact_entry_groups[0].scope),
            capability::selection(&catalog),
        )],
    )
}

/// `slice7._selected_sections(root, target_count=..., name=...)`.
pub fn selected_sections(tag: &str, target_count: usize, name: &str) -> Sections {
    let context = selected_context(name);
    let requirements = Arc::clone(&context.selectors.requirements);
    sections(tag, &vec![Some(context); target_count], &requirements, &[])
}

/// `slice7._source_rich_sections(root)`: a three-source catalog whose one requirement is
/// enriched with an unmodeled blocker and a complete completeness group.
pub fn source_rich_sections(tag: &str) -> Sections {
    let catalog = capability::catalog(
        &capability::catalog_reference("slice8", "catalog-release"),
        &capability::catalog_target("17.4"),
        3,
        &[capability::scalar_entry(
            &[0, 2],
            "text",
            ec::ExtensionCatalogExposure::DirectSqlSurface,
        )],
    );
    let requirements = requirements(
        "consumer",
        "sources",
        &[capability::extension_key("sources", "example_extension")],
    );
    let context = capability::provider_context(
        &requirements,
        &[(
            0,
            Arc::clone(&catalog.exact_entry_groups[0].scope),
            capability::selection(&catalog),
        )],
    );
    let mut sections = sections(tag, &[Some(context)], &requirements, &[]);
    let blocker = ProjectExplainExtensionCatalogEntryEvidence {
        entry_position: 0,
        entry_family: ProjectExplainCatalogEntryFamily::ScalarFunction,
        matchability: ProjectExplainCatalogMatchability::CatalogedUnmodeled,
        exposure: ProjectExplainCatalogExposure::DirectSqlSurface,
        unmodeled_reasons: vec![ProjectExplainCatalogUnmodeledReason::UnsupportedTypeForm],
        source_positions: vec![0],
    };
    blocker.__post_init__().unwrap();
    let claim = ProjectExplainExtensionCatalogCompletenessClaim {
        position: 0,
        kind: ProjectExplainCatalogCompletenessClaimKind::Complete,
        source_positions: vec![1, 2],
    };
    claim.__post_init__().unwrap();
    let completeness = ProjectExplainExtensionCatalogCompletenessEvidence {
        position: 0,
        state: ProjectExplainCatalogCompletenessState::Complete,
        claims: vec![Arc::new(claim)],
    };
    completeness.__post_init__().unwrap();
    let first_context = &sections.evidence.contexts[0];
    let requirement = forge::replace!(
        *first_context.requirements[0],
        unmodeled_blockers = vec![Arc::new(blocker)],
        completeness = Some(Arc::new(completeness)),
    )
    .unwrap();
    let context =
        forge::replace!(**first_context, requirements = vec![Arc::new(requirement)]).unwrap();
    let mut contexts = sections.evidence.contexts.clone();
    contexts[0] = Arc::new(context);
    sections.evidence = Arc::new(forge::replace!(*sections.evidence, contexts = contexts).unwrap());
    sections
}

/// `_compose_project_explain_payload(*sections)`.
pub fn compose(sections: &Sections) -> Arc<Payload> {
    _compose_project_explain_payload(
        &sections.package,
        &sections.matrix,
        &sections.evidence,
        &sections.portability,
    )
    .unwrap()
}

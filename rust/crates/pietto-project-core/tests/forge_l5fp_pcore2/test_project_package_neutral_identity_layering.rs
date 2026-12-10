//! `tests/test_project_package_neutral_identity_layering.py`: the package-neutral layered
//! identity facts (the tenth module sidecar).
//!
//! Type-enforced (Rust types): wrong-typed constructor arguments and lookups (`TypeError`
//! "exact owner kind", "exact algorithm", "nominal identity", "module identity", "digest
//! identity", "exact private authority", "exact layered fact set": `ProjectLayeredOwnerKind`,
//! `ProjectLayeredDigestAlgorithm`, `&Arc<ProjectNominalDeclarationIdentity>`,
//! `&ProjectModuleIdentity`, `&Arc<ProjectLayeredSourceDigestIdentity>`,
//! `Arc<_ProjectLayeredIdentityAuthority>`,
//! `Option<Arc<ProjectModulePackageNeutralIdentityFactSet>>`); frozen assignment (no setter);
//! the authority's `init=False` products (only `_build_project_module_package_neutral_identity_fact_set`
//! derives them).

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::model::{
    ProjectNominalDeclarationIdentity, ProjectParseCheckResult, ProjectSemanticResult,
    ProjectSymbolNamespace,
};
use pietto_project_core::_project::module_carrier::ProjectModuleIdentity;
use pietto_project_core::_project::module_inspection::_build_project_module_inspection_fact_set;
use pietto_project_core::_project::module_package_neutral_identity::{
    _build_project_module_package_neutral_identity_fact_set,
    ProjectLayeredAvailability as Availability, ProjectLayeredDeclarationAsset,
    ProjectLayeredDigestAlgorithm, ProjectLayeredLoaderReadiness as Readiness,
    ProjectLayeredLoaderReadinessFact, ProjectLayeredLoaderReadinessReason as Reason,
    ProjectLayeredModuleAsset, ProjectLayeredOwnerIdentity, ProjectLayeredOwnerKind,
    ProjectLayeredSourceDigestIdentity, ProjectModulePackageNeutralIdentityFactSet,
};
use pietto_project_core::_project::module_relation_resolution::{
    _build_project_module_relation_resolution_set,
    ProjectModuleRelationResolutionIssueStatus as IssueStatus,
};
use pietto_project_core::_project::module_semantic_fact_preservation::_build_project_module_semantic_fact_set;
use pietto_project_core::_project::trusted_source::{ProjectSource, ProjectTrustedSourceSnapshot};
use pyvalue::PyStr;

use super::common::configured;
use crate::forge::{Project, py_panic};

pub const SHAPE_PREFIX: &str = "shape Row:\n    id: Int\n    amount: Int\n    category: Text | None\nsource rows: Row = postgres.table(\"rows\")\n";

/// `_semantic_project(root, sources, schema_version=...)`.
pub fn semantic_project_v(
    name: &str,
    sources: &[(&str, String)],
    version: u32,
) -> (
    Ast,
    Arc<ProjectParseCheckResult>,
    Arc<ProjectSemanticResult>,
) {
    let config = configured(version);
    let mut files = vec![("pietto.toml", config.as_str())];
    files.extend(sources.iter().map(|(path, text)| (*path, text.as_str())));
    let (stages, semantic) = Project::new(name, &files).semantic();
    (stages.ast, stages.parsed, semantic)
}

pub fn semantic_project(name: &str, sources: &[(&str, String)]) -> Arc<ProjectSemanticResult> {
    semantic_project_v(name, sources, 2).2
}

pub fn query_module(body: &str) -> String {
    format!("{SHAPE_PREFIX}query result:\n    from rows\n{body}")
}

pub fn cycle_sources() -> Vec<(&'static str, String)> {
    vec![
        (
            "a.pietto",
            "from \"b.pietto\" import shape S\nexport shape T\nshape T:\n    id: Int\n".to_owned(),
        ),
        (
            "b.pietto",
            "from \"a.pietto\" import shape T\nexport shape S\nshape S:\n    id: Int\n".to_owned(),
        ),
    ]
}

pub fn layered(
    semantic: &ProjectSemanticResult,
) -> Arc<ProjectModulePackageNeutralIdentityFactSet> {
    (semantic.module_package_identity_facts.clone()).expect("layered facts")
}

pub fn declaration(
    semantic: &ProjectSemanticResult,
    module_path: &str,
    declared_name: &str,
) -> Arc<ProjectLayeredDeclarationAsset> {
    let matches: Vec<_> = (layered(semantic).declaration_assets.iter())
        .filter(|asset| {
            asset.identity.module_path.as_str() == Some(module_path)
                && asset.identity.declared_name == declared_name
        })
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1);
    matches[0].clone()
}

pub fn module_asset(
    semantic: &ProjectSemanticResult,
    module_path: &str,
) -> Arc<ProjectLayeredModuleAsset> {
    let module = ProjectModuleIdentity::new(&PyStr::from(module_path)).expect("a module path");
    let matches = layered(semantic).find_module(&module);
    assert_eq!(matches.len(), 1);
    matches[0].clone()
}

/// The six roots of `_build_layered` (each defaults to the result's own).
#[derive(Clone)]
pub struct Roots {
    pub semantic: Arc<ProjectSemanticResult>,
}

impl Roots {
    /// `_build_layered(result, **overrides)`: `foreign` supplies the roots its flags name.
    pub fn build(
        &self,
        foreign: Option<(&ProjectSemanticResult, [bool; 6])>,
        semantic_facts: Option<&Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSemanticFactSet>>,
    ) -> Result<Arc<ProjectModulePackageNeutralIdentityFactSet>, pyvalue::PyError> {
        let own = &*self.semantic;
        let pick = |position: usize| -> &ProjectSemanticResult {
            match foreign {
                Some((other, flags)) if flags[position] => other,
                _ => own,
            }
        };
        let semantic = semantic_facts.cloned().unwrap_or_else(|| {
            pick(5)
                .module_semantic_facts
                .clone()
                .expect("semantic facts")
        });
        py_panic(|| {
            _build_project_module_package_neutral_identity_fact_set(
                pick(0).selected_input_index.as_ref().expect("an index"),
                &pick(1).trusted_source_snapshots,
                &pick(2).modules,
                pick(3).module_catalogs.as_ref().expect("catalogs"),
                pick(4)
                    .module_attribution_facts
                    .as_ref()
                    .expect("attribution"),
                &semantic,
            )
        })
    }
}

fn snapshot_of(source: &ProjectSource) -> &Arc<ProjectTrustedSourceSnapshot> {
    match source {
        ProjectSource::ProjectTrustedSourceSnapshot(snapshot) => snapshot,
        other => panic!("not a trusted snapshot: {other:?}"),
    }
}

fn owner(
    kind: ProjectLayeredOwnerKind,
    namespace: &str,
    name: &str,
) -> Result<ProjectLayeredOwnerIdentity, pyvalue::PyError> {
    let owner = ProjectLayeredOwnerIdentity {
        kind,
        namespace: namespace.to_owned(),
        name: PyStr::from(name),
    };
    py_panic(|| owner.__post_init__()).map(|()| owner)
}

fn readiness_fact(
    status: Readiness,
    reason: Reason,
    issues: Vec<Arc<pietto_project_core::_project::module_relation_resolution::ProjectModuleRelationResolutionIssue>>,
) -> Result<(), pyvalue::PyError> {
    let fact = ProjectLayeredLoaderReadinessFact {
        status,
        reason,
        blocking_issues: issues,
    };
    py_panic(|| fact.__post_init__())
}

fn digest(
    digest: &str,
    byte_count: i64,
) -> Result<ProjectLayeredSourceDigestIdentity, pyvalue::PyError> {
    let value = ProjectLayeredSourceDigestIdentity {
        algorithm: ProjectLayeredDigestAlgorithm::Sha256OpenedBytes,
        digest: digest.to_owned(),
        byte_count,
    };
    py_panic(|| value.__post_init__()).map(|()| value)
}

/// tests/test_project_package_neutral_identity_layering.py::test_availability_atomicity_rejects_every_inconsistent_combination
#[test]
fn test_availability_atomicity_rejects_every_inconsistent_combination() {
    let semantic = semantic_project(
        "availability_atomicity",
        &[("main.pietto", query_module("    select:\n        id\n"))],
    );
    let relation_asset = declaration(&semantic, "main.pietto", "result");
    let type_asset = declaration(&semantic, "main.pietto", "Row");
    assert_py_err!(
        replace!(&*relation_asset; availability = Availability::Unknown),
        ValueError,
        "map its exact Slice 12 status"
    );
    assert_py_err!(
        replace!(&*relation_asset; availability = Availability::Ambiguous, relation_state = None),
        ValueError,
        "requires a repeated nominal identity"
    );
    let relation_state = relation_asset
        .relation_state
        .clone()
        .expect("a relation state");
    assert_py_err!(
        replace!(&*relation_asset; relation_state = Some(Arc::new((*relation_state).clone()))),
        ValueError,
        "retain its exact Slice 12 state"
    );
    assert_py_err!(
        replace!(&*relation_asset; semantic_facts = Vec::new()),
        ValueError,
        "one exact semantic fact"
    );
    assert_py_err!(
        replace!(&*type_asset; availability = Availability::Unknown),
        ValueError,
        "no applicable relation fact"
    );
    assert_py_err!(
        replace!(&*type_asset; relation_state = relation_asset.relation_state.clone()),
        ValueError,
        "publishes no relation product"
    );
    assert_py_err!(
        replace!(&*relation_asset; identity_occurrences = vec![type_asset.occurrence.clone()]),
        ValueError,
        "exact derived bucket"
    );
    let mut occurrences = relation_asset.identity_occurrences.clone();
    occurrences.push(type_asset.occurrence.clone());
    assert_py_err!(
        replace!(&*relation_asset;
            identity_occurrences = occurrences,
            availability = Availability::Ambiguous,
            relation_state = None,
        ),
        ValueError,
        "exact derived bucket"
    );
    assert_py_err!(
        replace!(&*relation_asset; attribution = type_asset.attribution.clone()),
        ValueError,
        "retain the exact occurrence"
    );
    assert_py_err!(
        replace!(&*relation_asset; owner = layered(&semantic).owner.clone()),
        ValueError,
        "must be the local module"
    );
}

/// tests/test_project_package_neutral_identity_layering.py::test_declaration_lookup_returns_complete_buckets_and_rejects_foreign_keys
#[test]
fn test_declaration_lookup_returns_complete_buckets_and_rejects_foreign_keys() {
    let semantic = semantic_project(
        "declaration_lookup",
        &[("main.pietto", query_module("    select:\n        id\n"))],
    );
    let facts = layered(&semantic);
    let absent = Arc::new(ProjectNominalDeclarationIdentity {
        module_path: PyStr::from("main.pietto"),
        namespace: ProjectSymbolNamespace::Relation,
        declaration_kind: facts.declaration_assets[1].identity.declaration_kind,
        declared_name: "absent_relation".to_owned(),
    });
    assert!(facts.find_declaration(&absent).is_empty());
    for asset in &facts.declaration_assets {
        let found = facts.find_declaration(&asset.identity);
        assert!(found.len() == 1 && Arc::ptr_eq(&found[0], asset));
    }
}

/// tests/test_project_package_neutral_identity_layering.py::test_digest_and_module_lookups_return_complete_buckets_without_a_winner
#[test]
fn test_digest_and_module_lookups_return_complete_buckets_without_a_winner() {
    let semantic = semantic_project(
        "digest_lookups",
        &[
            ("a.pietto", SHAPE_PREFIX.to_owned()),
            ("b.pietto", SHAPE_PREFIX.to_owned()),
            ("c.pietto", format!("{SHAPE_PREFIX}\n")),
        ],
    );
    let facts = layered(&semantic);
    let first = module_asset(&semantic, "a.pietto");
    let third = module_asset(&semantic, "c.pietto");
    assert_eq!(facts.find_digest(&first.digest).len(), 2);
    let found = facts.find_digest(&third.digest);
    assert!(found.len() == 1 && Arc::ptr_eq(&found[0], &third));
    let absent = Arc::new(digest(&"0".repeat(64), 0).expect("a digest"));
    assert!(facts.find_digest(&absent).is_empty());
    let zzz = ProjectModuleIdentity::new(&PyStr::from("zzz.pietto")).expect("a module path");
    assert!(facts.find_module(&zzz).is_empty());
}

/// tests/test_project_package_neutral_identity_layering.py::test_layered_authority_derives_products_and_rejects_grafted_derived_tuples
#[test]
fn test_layered_authority_derives_products_and_rejects_grafted_derived_tuples() {
    let semantic = semantic_project(
        "authority_products",
        &[("main.pietto", query_module("    select:\n        id\n"))],
    );
    let facts = layered(&semantic);
    let authority = &facts.authority;
    let rebuilt = Roots {
        semantic: semantic.clone(),
    }
    .build(None, None)
    .expect("a rebuild");
    assert!(rebuilt.authority.module_assets == authority.module_assets);
    assert!(!Arc::ptr_eq(
        &rebuilt.authority.module_assets[0],
        &authority.module_assets[0]
    ));
    assert_py_err!(
        replace!(&*facts; module_assets = rebuilt.authority.module_assets.clone()),
        ValueError,
        "exact derived module assets"
    );
    assert_py_err!(
        replace!(&*facts; declaration_assets = rebuilt.authority.declaration_assets.clone()),
        ValueError,
        "exact derived declaration assets"
    );
    assert_py_err!(
        replace!(&*facts; owner = rebuilt.authority.owner.clone()),
        ValueError,
        "exact derived owner"
    );
}

/// tests/test_project_package_neutral_identity_layering.py::test_layered_fact_set_rejects_dropped_injected_reordered_or_foreign_products
#[test]
fn test_layered_fact_set_rejects_dropped_injected_reordered_or_foreign_products() {
    use crate::forge::{drop_last, emptied, reversed};
    let semantic = semantic_project(
        "fact_set_products",
        &[
            ("a.pietto", SHAPE_PREFIX.to_owned()),
            ("b.pietto", SHAPE_PREFIX.to_owned()),
        ],
    );
    let facts = layered(&semantic);
    let modules = &facts.module_assets;
    let declarations = &facts.declaration_assets;
    let mut prefixed = vec![modules[0].clone()];
    prefixed.extend(modules.iter().cloned());
    for invalid in [
        emptied(modules),
        drop_last(modules),
        prefixed,
        reversed(modules),
    ] {
        assert_py_err!(
            replace!(&*facts; module_assets = invalid),
            ValueError,
            "exact derived module assets"
        );
    }
    for invalid in [
        emptied(declarations),
        declarations[..1].to_vec(),
        reversed(declarations),
    ] {
        assert_py_err!(
            replace!(&*facts; declaration_assets = invalid),
            ValueError,
            "exact derived declaration assets"
        );
    }
    let forged_readiness = Arc::new((*facts.authority.readiness_projection).clone());
    let forged_module =
        replace!(&*modules[0]; readiness_authority = forged_readiness).expect("a forged module");
    assert!(!Arc::ptr_eq(
        &forged_module.readiness_authority,
        &facts.authority.readiness_projection
    ));
    let mut forged_modules = vec![Arc::new(forged_module)];
    forged_modules.extend(modules[1..].iter().cloned());
    assert_py_err!(
        replace!(&*facts; module_assets = forged_modules),
        ValueError,
        "exact derived module assets"
    );
    let forged_buckets = Arc::new((*facts.authority.identity_bucket_projection).clone());
    let forged_declaration =
        replace!(&*declarations[0]; identity_bucket_authority = forged_buckets)
            .expect("a forged declaration");
    let mut forged_declarations = vec![Arc::new(forged_declaration)];
    forged_declarations.extend(declarations[1..].iter().cloned());
    assert_py_err!(
        replace!(&*facts; declaration_assets = forged_declarations),
        ValueError,
        "exact derived declaration assets"
    );
}

/// tests/test_project_package_neutral_identity_layering.py::test_loader_readiness_atomicity_rejects_every_mismatched_combination
#[test]
fn test_loader_readiness_atomicity_rejects_every_mismatched_combination() {
    let semantic = semantic_project("readiness_atomicity", &cycle_sources());
    let blocked = module_asset(&semantic, "a.pietto").readiness.clone();
    let issue = blocked.blocking_issues[0].clone();
    assert_py_err!(
        readiness_fact(
            Readiness::Ready,
            Reason::TrustedLocalSourceResolved,
            vec![issue.clone()]
        ),
        ValueError,
        "forbids blocking evidence"
    );
    assert_py_err!(
        readiness_fact(Readiness::Ready, Reason::ModuleCycleBlocked, Vec::new()),
        ValueError,
        "requires its exact reason"
    );
    assert_py_err!(
        readiness_fact(Readiness::Blocked, Reason::ModuleCycleBlocked, Vec::new()),
        ValueError,
        "requires blocking evidence"
    );
    assert_py_err!(
        readiness_fact(
            Readiness::Blocked,
            Reason::TrustedLocalSourceResolved,
            vec![issue]
        ),
        ValueError,
        "requires its exact reason"
    );
    let unrelated = semantic_project(
        "readiness_unrelated",
        &[(
            "main.pietto",
            format!("{SHAPE_PREFIX}query result:\n    from missing\n    select:\n        id\n"),
        )],
    );
    let other_issue = unrelated
        .module_relation_resolutions
        .as_ref()
        .expect("resolutions")
        .issues[0]
        .clone();
    assert_eq!(other_issue.status, IssueStatus::UnknownRelationReference);
    assert_py_err!(
        readiness_fact(
            Readiness::Blocked,
            Reason::ModuleCycleBlocked,
            vec![other_issue]
        ),
        ValueError,
        "exact module-cycle evidence"
    );
}

/// tests/test_project_package_neutral_identity_layering.py::test_module_asset_digest_reaches_through_its_exact_trusted_snapshot
#[test]
fn test_module_asset_digest_reaches_through_its_exact_trusted_snapshot() {
    let semantic = semantic_project(
        "digest_snapshot",
        &[("main.pietto", query_module("    select:\n        id\n"))],
    );
    let asset = module_asset(&semantic, "main.pietto");
    let snapshot = snapshot_of(&semantic.trusted_source_snapshots[0]);
    let entry = &semantic
        .selected_input_index
        .as_ref()
        .expect("an index")
        .entries[0];
    assert!(Arc::ptr_eq(snapshot_of(&asset.snapshot), snapshot));
    assert!(Arc::ptr_eq(&asset.selected_input, entry));
    assert!(Arc::ptr_eq(&snapshot.selected_input, entry));
    assert_eq!(asset.digest.digest, snapshot.sha256);
    assert_eq!(asset.digest.byte_count, snapshot.byte_count);
    assert_eq!(
        asset.digest.algorithm,
        ProjectLayeredDigestAlgorithm::Sha256OpenedBytes
    );
    assert!(asset.position == entry.position && asset.position == 0);
    assert_py_err!(
        replace!(&*asset; digest = Arc::new(digest(&"0".repeat(64), snapshot.byte_count).expect("a digest"))),
        ValueError,
        "reach through its snapshot"
    );
    assert_py_err!(
        replace!(&*asset; digest = Arc::new(digest(&snapshot.sha256, snapshot.byte_count + 1).expect("a digest"))),
        ValueError,
        "reach through its snapshot"
    );
    let other = ProjectModuleIdentity::new(&PyStr::from("other.pietto")).expect("a module path");
    assert_py_err!(
        replace!(&*asset; module = Arc::new(other)),
        ValueError,
        "match its selected entry"
    );
}

/// tests/test_project_package_neutral_identity_layering.py::test_module_cycle_publishes_blocked_readiness_with_exact_issue_roots
#[test]
fn test_module_cycle_publishes_blocked_readiness_with_exact_issue_roots() {
    let mut sources = cycle_sources();
    sources.push(("c.pietto", SHAPE_PREFIX.to_owned()));
    let semantic = semantic_project("cycle_readiness", &sources);
    let resolutions = semantic
        .module_relation_resolutions
        .as_ref()
        .expect("resolutions");
    let cycle_issues: Vec<_> = (resolutions.issues.iter())
        .filter(|issue| issue.status == IssueStatus::ModuleGraphCycleBlocked)
        .collect();
    assert_eq!(cycle_issues.len(), 2);
    for path in ["a.pietto", "b.pietto"] {
        let readiness = module_asset(&semantic, path).readiness.clone();
        assert_eq!(readiness.status, Readiness::Blocked);
        assert_eq!(readiness.reason, Reason::ModuleCycleBlocked);
        assert_eq!(readiness.blocking_issues.len(), 2);
        assert!((readiness.blocking_issues.iter()).all(|retained| {
            cycle_issues
                .iter()
                .any(|issue| Arc::ptr_eq(retained, issue))
        }));
        assert!(readiness.blocking_issues.iter().all(|retained| {
            retained.module_cycle.as_ref().is_some_and(|cycle| {
                (cycle.component.members.iter())
                    .any(|member| member.identity.path.as_str() == Some(path))
            })
        }));
    }
    assert_eq!(
        module_asset(&semantic, "c.pietto").readiness.status,
        Readiness::Ready
    );

    let disjoint = semantic_project(
        "cycle_disjoint",
        &[
            (
                "a.pietto",
                "from \"b.pietto\" import shape S\nexport shape T\nshape T:\n    id: Int\n"
                    .to_owned(),
            ),
            (
                "b.pietto",
                "from \"a.pietto\" import shape T\nexport shape S\nshape S:\n    id: Int\n"
                    .to_owned(),
            ),
            (
                "c.pietto",
                "from \"d.pietto\" import shape V\nexport shape U\nshape U:\n    id: Int\n"
                    .to_owned(),
            ),
            (
                "d.pietto",
                "from \"c.pietto\" import shape U\nexport shape V\nshape V:\n    id: Int\n"
                    .to_owned(),
            ),
        ],
    );
    let first = module_asset(&disjoint, "a.pietto");
    let other = module_asset(&disjoint, "c.pietto");
    assert_ne!(
        first.readiness.blocking_issues,
        other.readiness.blocking_issues
    );
    assert_py_err!(
        replace!(&*first; readiness = other.readiness.clone()),
        ValueError,
        "exact derived readiness"
    );
    let first_declaration = declaration(&disjoint, "a.pietto", "T");
    assert_py_err!(
        replace!(&*first_declaration; readiness = other.readiness.clone()),
        ValueError,
        "exact derived readiness"
    );

    let foreign_cycle = semantic_project("cycle_foreign", &cycle_sources());
    let foreign_first = module_asset(&foreign_cycle, "a.pietto");
    let local_first = module_asset(&semantic, "a.pietto");
    assert_eq!(foreign_first.readiness, local_first.readiness);
    assert!(!Arc::ptr_eq(
        &foreign_first.readiness,
        &local_first.readiness
    ));
    assert_py_err!(
        replace!(&*local_first; readiness = foreign_first.readiness.clone()),
        ValueError,
        "exact derived readiness"
    );
    assert!(module_asset(&semantic, "a.pietto").digest.byte_count > 0);

    let referencing = semantic_project(
        "cycle_referencing",
        &[
            ("a.pietto", "from \"b.pietto\" import table Public as Local\nquery result:\n    from Local\n    select:\n        id\n".to_owned()),
            ("b.pietto", "from \"c.pietto\" import table projected as Public\nfrom \"d.pietto\" import query D\nexport table Public\n".to_owned()),
            ("c.pietto", format!("{SHAPE_PREFIX}table projected:\n    from rows\n    select:\n        id\nexport table projected\n")),
            ("d.pietto", "query D:\n    from missing\n    select:\n        id\nexport query D\nfrom \"b.pietto\" import table Public\n".to_owned()),
        ],
    );
    let referencing_resolutions = referencing
        .module_relation_resolutions
        .as_ref()
        .expect("resolutions");
    assert!(referencing_resolutions.issues.iter().any(|issue| {
        issue.owning_module_path.as_str() == Some("a.pietto")
            && issue.status == IssueStatus::ModuleGraphCycleBlocked
    }));
    let referencing_readiness = module_asset(&referencing, "a.pietto").readiness.clone();
    assert_eq!(referencing_readiness.status, Readiness::Ready);
    assert!(referencing_readiness.blocking_issues.is_empty());
    for cyclic_path in ["b.pietto", "d.pietto"] {
        let cyclic = module_asset(&referencing, cyclic_path).readiness.clone();
        assert_eq!(cyclic.status, Readiness::Blocked);
        assert_eq!(cyclic.blocking_issues.len(), 3);
    }
}

/// tests/test_project_package_neutral_identity_layering.py::test_module_owner_identity_requires_an_exact_normalized_module_path
#[test]
fn test_module_owner_identity_requires_an_exact_normalized_module_path() {
    let module = ProjectLayeredOwnerKind::LocalModule;
    let built = owner(module, "", "lib/a.pietto").expect("a module owner");
    assert_eq!(built.name, PyStr::from("lib/a.pietto"));
    for invalid in ["", "/abs.pietto", "../a.pietto", "a.txt", "a.pietto/"] {
        assert_py_err!(owner(module, "", invalid), ValueError);
    }
    assert_ne!(
        built,
        owner(module, "", "lib/b.pietto").expect("a module owner")
    );
}

/// tests/test_project_package_neutral_identity_layering.py::test_owner_identity_rejects_package_namespace_and_named_project_root
#[test]
fn test_owner_identity_rejects_package_namespace_and_named_project_root() {
    let root = ProjectLayeredOwnerKind::LocalProjectRoot;
    let root_owner = owner(root, "", "").expect("the root owner");
    assert!(root_owner.namespace.is_empty() && root_owner.name.is_empty());
    assert_py_err!(owner(root, "acme", ""), ValueError, "reserved empty local");
    assert_py_err!(
        owner(root, "", "acme-package"),
        ValueError,
        "must remain unnamed"
    );
}

/// tests/test_project_package_neutral_identity_layering.py::test_schema_v1_has_no_layered_sidecar_and_public_bytes_remain_exact
#[test]
fn test_schema_v1_has_no_layered_sidecar_and_public_bytes_remain_exact() {
    let (_, legacy_parse, legacy) = semantic_project_v(
        "schema_v1_legacy",
        &[("main.pietto", query_module("    select:\n        id\n"))],
        1,
    );
    assert!(legacy.module_package_identity_facts.is_none());
    assert!(legacy.module_attribution_facts.is_none());
    assert!(legacy.module_semantic_facts.is_none());
    assert!(legacy.model.is_some());
    let value = pietto_project::_project::json_v2::project_check_result_to_json_dict(
        &legacy_parse,
        &[],
        &Default::default(),
    );
    let options = pyvalue::json::DumpsOptions {
        sort_keys: true,
        ..Default::default()
    };
    let payload = pyvalue::json::dumps(&value, &options).expect("json");
    let payload = payload.as_str().expect("utf-8");
    for forbidden in ["package_identity", "layered", "digest"] {
        assert!(!payload.contains(forbidden), "{forbidden}");
    }
    let modern = semantic_project(
        "schema_v1_modern",
        &[("main.pietto", query_module("    select:\n        id\n"))],
    );
    assert_py_err!(
        replace!(&*legacy; module_package_identity_facts = modern.module_package_identity_facts.clone()),
        ValueError,
        "forbid module sidecars"
    );
}

/// tests/test_project_package_neutral_identity_layering.py::test_shared_authority_root_predicate_rejects_coordinated_mixed_root_products
#[test]
fn test_shared_authority_root_predicate_rejects_coordinated_mixed_root_products() {
    let sources = [("main.pietto", query_module("    select:\n        id\n"))];
    let (mut ast, _, semantic) = semantic_project_v("shared_roots_one", &sources, 2);
    let foreign = semantic_project("shared_roots_two", &sources);
    let roots = Roots {
        semantic: semantic.clone(),
    };
    assert_py_err!(
        roots.build(
            Some((&foreign, [true, true, true, true, false, false])),
            None
        ),
        ValueError,
        "exact Slice 11 input and module roots"
    );
    assert_py_err!(
        roots.build(
            Some((&foreign, [true, true, true, true, true, false])),
            None
        ),
        ValueError,
        "exact Slice 12 module and catalog roots"
    );
    let rebuilt_resolutions = _build_project_module_relation_resolution_set(
        &ast,
        &semantic.modules,
        semantic.module_catalogs.as_ref().expect("catalogs"),
        semantic.module_exports.as_ref().expect("exports"),
        semantic.module_bindings.as_ref().expect("bindings"),
        semantic.module_graph.as_ref().expect("graph"),
        semantic
            .module_diagnostic_facts
            .as_ref()
            .expect("diagnostics"),
        semantic
            .module_type_source_resolutions
            .as_ref()
            .expect("type sources"),
    )
    .expect("a rebuild");
    let own_resolutions = semantic
        .module_relation_resolutions
        .as_ref()
        .expect("resolutions");
    assert_eq!(rebuilt_resolutions, *own_resolutions);
    assert!(!Arc::ptr_eq(&rebuilt_resolutions, own_resolutions));
    let rebuilt_semantic_facts = _build_project_module_semantic_fact_set(
        &mut ast,
        &semantic.modules,
        semantic.module_catalogs.as_ref().expect("catalogs"),
        &rebuilt_resolutions,
    )
    .expect("rebuilt semantic facts");
    assert_py_err!(
        roots.build(None, Some(&rebuilt_semantic_facts)),
        ValueError,
        "one shared exact Slice 10 relation root"
    );
    let every_foreign = roots
        .build(Some((&foreign, [true; 6])), None)
        .expect("foreign roots");
    assert!(
        (every_foreign.authority.modules.iter())
            .zip(&foreign.modules)
            .all(|(a, b)| Arc::ptr_eq(a, b))
    );
    assert_py_err!(
        replace!(&*semantic; module_package_identity_facts = Some(every_foreign.clone())),
        ValueError,
        "both exact sidecar roots"
    );
    let foreign_inspection = _build_project_module_inspection_fact_set(
        &foreign.modules,
        foreign.module_catalogs.as_ref().expect("catalogs"),
        foreign.module_exports.as_ref().expect("exports"),
        foreign.module_bindings.as_ref().expect("bindings"),
        foreign.module_graph.as_ref().expect("graph"),
        foreign
            .module_type_source_resolutions
            .as_ref()
            .expect("type sources"),
        foreign
            .module_relation_resolutions
            .as_ref()
            .expect("resolutions"),
        foreign
            .module_attribution_facts
            .as_ref()
            .expect("attribution"),
        foreign
            .module_semantic_facts
            .as_ref()
            .expect("semantic facts"),
        &every_foreign,
    );
    let substituted = replace!(&*foreign;
        module_package_identity_facts = Some(every_foreign.clone()),
        module_inspection_facts = Some(foreign_inspection),
    )
    .expect("a coordinated substitution");
    assert!(Arc::ptr_eq(
        substituted
            .module_package_identity_facts
            .as_ref()
            .expect("facts"),
        &every_foreign
    ));
}

/// tests/test_project_package_neutral_identity_layering.py::test_source_digest_identity_requires_exact_lowercase_sha256_and_byte_count
#[test]
fn test_source_digest_identity_requires_exact_lowercase_sha256_and_byte_count() {
    assert_eq!(digest(&"0".repeat(64), 0).expect("a digest").byte_count, 0);
    for invalid in [
        "0".repeat(63),
        "0".repeat(65),
        "A".repeat(64),
        "g".repeat(64),
        String::new(),
    ] {
        assert_py_err!(digest(&invalid, 1), ValueError, "lowercase hexadecimal");
    }
    assert_py_err!(digest(&"0".repeat(64), -1), ValueError, "non-negative");
}

/// tests/test_project_package_neutral_identity_layering.py::test_tenth_sidecar_all_or_none_boundary_is_exact_and_fail_closed
#[test]
fn test_tenth_sidecar_all_or_none_boundary_is_exact_and_fail_closed() {
    let semantic = semantic_project(
        "tenth_sidecar",
        &[("main.pietto", query_module("    select:\n        id\n"))],
    );
    macro_rules! each_sidecar {
        ($($name:ident),*) => {
            $(assert!(semantic.$name.is_some(), stringify!($name));)*
            $(assert_py_err!(
                replace!(&*semantic; $name = None),
                ValueError,
                "require all module sidecars"
            );)*
            let empty = replace!(&*semantic; $($name = None,)* diagnostics = Vec::new())
                .expect("no sidecars");
            assert!(empty.module_package_identity_facts.is_none());
        };
    }
    each_sidecar!(
        module_catalogs,
        module_exports,
        module_bindings,
        module_graph,
        module_diagnostic_facts,
        module_type_source_resolutions,
        module_relation_resolutions,
        module_semantic_facts,
        module_attribution_facts,
        module_package_identity_facts,
        module_inspection_facts,
        nested_relation_facts
    );
}

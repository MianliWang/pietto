use std::path::Path;
use std::sync::Arc;

use pietto_package::_project::package_inspection::{
    _build_package_inspection_fact_set, PackageInspection, PackageInspectionFactSet,
    PackageInspectionOutcome,
};
use pietto_package::_project::package_load_plan::{
    _build_package_load_plan, PackageLoadPlanBlockerKind, PackageLoadPlanResult,
};
use pietto_package::_project::package_loader::_compute_package_content_sha256;
use pietto_package::_project::package_rejection::{
    _diagnose_package_load_result, PackageConflictReason,
};
use pietto_package::py::LoadedRootPackageOrVerifiedRootPackage;
use pietto_project_core::_project::model::ProjectDiscoveryErrorKind as Kind;

use crate::forge::{self, FRAMES, MANIFEST_PATH, Manifest, SOURCE, assert_py_err, replace};

/// `_pietto_project_package._write_package(project, package_path, name=, version=,
/// dependencies=)` with its one `main.pietto`: the content digest.
fn write(
    project: &Path,
    package_path: &str,
    name: &str,
    version: &str,
    dependencies: &[[&str; 5]],
) -> String {
    let manifest = Manifest::package(1)
        .with_coordinate("example", name, version)
        .with_dependencies(dependencies)
        .bytes();
    let root = project.join(package_path);
    std::fs::create_dir_all(&root).expect("package dir");
    std::fs::write(root.join(MANIFEST_PATH), &manifest).expect("manifest");
    std::fs::write(root.join("main.pietto"), SOURCE).expect("module");
    _compute_package_content_sha256(&manifest, &[("main.pietto", SOURCE)])
}

/// `_plan(project, package_path, digest)`: the root `example/root/1.0.0`.
fn plan(project: &Path, package_path: &str, digest: &str) -> Arc<PackageLoadPlanResult> {
    let loaded = forge::load_root(project, package_path, digest);
    Arc::new(_build_package_load_plan(
        &LoadedRootPackageOrVerifiedRootPackage::LoadedRootPackage(loaded),
        FRAMES,
    ))
}

/// `_error_result(errors)`: a failed plan result past the plan's own checks.
fn error_result(
    errors: Vec<Arc<pietto_project_core::_project::model::ProjectDiscoveryError>>,
) -> Arc<PackageLoadPlanResult> {
    Arc::new(PackageLoadPlanResult {
        plan: None,
        errors,
        blockers: Vec::new(),
        diagnostics: Vec::new(),
        failed: None,
    })
}

/// tests/test_project_package_inspection_canonical_serialization.py::test_repeated_relocated_and_separate_process_construction_is_canonical
///
/// Equality across the two projects is the canonical bytes' (Rust's derived `PartialEq` also
/// compares the authority fields Python marks `compare=False`).
/// The separate-process half (`PYTHONHASHSEED=4294967295` in a child interpreter) is held by a
/// stronger witness: the error result's bytes equal 0.2.3's fixed bytes for it (the literal of
/// `test_success_projection_preserves_exact_plan_asset_and_dependency_order`).
#[test]
fn test_repeated_relocated_and_separate_process_construction_is_canonical() {
    let base = forge::temp_dir("inspection-repeated");
    let mut results: Vec<Arc<PackageInspectionFactSet>> = Vec::new();
    for directory in ["one", "two"] {
        let project = base.join(directory);
        let dependency = write(&project, "dep", "dep", "1.0.0", &[]);
        let root = write(
            &project,
            "root",
            "root",
            "1.0.0",
            &[["example", "dep", "1.0.0", &dependency, "../dep"]],
        );
        let plan_result = plan(&project, "root", &root);
        let first = _build_package_inspection_fact_set(&plan_result).unwrap();
        let second = _build_package_inspection_fact_set(&plan_result).unwrap();
        assert_eq!(first.inspection, second.inspection);
        assert_eq!(first.canonical_bytes, second.canonical_bytes);
        results.push(first);
    }
    // Python's `==` skips the authority fields marked `compare=False` (plan result, entries,
    // edges); Rust's derived `PartialEq` compares them too, so across relocated projects the
    // canonical bytes, which serialize exactly Python's compared fields, witness the equality.
    assert_eq!(results[0].canonical_bytes, results[1].canonical_bytes);
    let canonical = |facts: &PackageInspectionFactSet| {
        let plan = facts.inspection.plan_result.plan.clone().expect("a plan");
        plan.root_package.located_root.canonical_path.clone()
    };
    assert_ne!(canonical(&results[0]), canonical(&results[1]));

    let error = forge::error(
        Kind::ProjectPath,
        "Package dependency path escapes the pinned project root.",
        Some("../../outside"),
    );
    let bytes = _build_package_inspection_fact_set(&error_result(vec![error]))
        .unwrap()
        .canonical_bytes
        .clone();
    assert_eq!(
        &*bytes,
        b"inspection\tformat=e:pietto.package-inspection.v1\
          \toutcome=e:error\tpackages=i:0\terrors=i:1\
          \tdiagnostics=i:0\trejections=i:0\n\
          error\terror=i:0\tkind=e:project_path\
          \tmessage=s:Package dependency path escapes the pinned project root.\
          \tpath=s:../../outside\n"
    );
}

/// tests/test_project_package_inspection_canonical_serialization.py::test_rejections_and_project_errors_preserve_complete_ordered_evidence
#[test]
fn test_rejections_and_project_errors_preserve_complete_ordered_evidence() {
    let rejected = |result: &Arc<PackageLoadPlanResult>| -> Arc<PackageInspection> {
        let facts = _build_package_inspection_fact_set(result).unwrap();
        let product = &facts.authority.rejection_product.diagnostics;
        let projected: Vec<_> = facts
            .inspection
            .rejections
            .iter()
            .map(|item| Arc::clone(&item.diagnostic))
            .collect();
        assert_eq!(&projected, product);
        assert_eq!(
            &_diagnose_package_load_result(result).unwrap().diagnostics,
            product
        );
        let pairs = |items: Vec<(String, String)>| items;
        assert_eq!(
            pairs(
                facts
                    .inspection
                    .rejections
                    .iter()
                    .map(|item| (format!("{:?}", item.kind), item.message.clone()))
                    .collect()
            ),
            pairs(
                product
                    .iter()
                    .map(|item| (format!("{:?}", item.kind()), item.message.clone()))
                    .collect()
            )
        );
        Arc::clone(&facts.inspection)
    };
    let base = forge::temp_dir("inspection-rejections");

    let cycle_project = base.join("cycle");
    let a64 = "a".repeat(64);
    let child = write(
        &cycle_project,
        "deps/child",
        "child",
        "1.0.0",
        &[["example", "root", "1.0.0", &a64, "../../root"]],
    );
    let root = write(
        &cycle_project,
        "root",
        "root",
        "1.0.0",
        &[["example", "child", "1.0.0", &child, "../deps/child"]],
    );
    let cycle_result = plan(&cycle_project, "root", &root);
    let cycle = rejected(&cycle_result);
    assert_eq!(cycle.outcome, PackageInspectionOutcome::Rejected);
    assert!(cycle.packages.is_empty() && cycle.root_coordinate.is_none());
    assert_eq!(cycle.rejections[0].kind, PackageLoadPlanBlockerKind::Cycle);
    let names: Vec<_> = cycle.rejections[0]
        .occurrences
        .iter()
        .map(|occurrence| occurrence.coordinate.identity.name.as_str())
        .collect();
    assert_eq!(names, ["child", "root"]);
    assert!(Arc::ptr_eq(
        &cycle.rejections[0].diagnostic.blocker,
        &cycle_result.blockers[0]
    ));

    let conflict_project = base.join("conflict");
    let one = write(&conflict_project, "deps/one", "same", "1.0.0", &[]);
    let two = write(&conflict_project, "deps/two", "same", "2.0.0", &[]);
    let root = write(
        &conflict_project,
        "root",
        "root",
        "1.0.0",
        &[
            ["example", "same", "1.0.0", &one, "../deps/one"],
            ["example", "same", "2.0.0", &two, "../deps/two"],
        ],
    );
    let conflict = rejected(&plan(&conflict_project, "root", &root));
    let conflict = &conflict.rejections[0];
    assert_eq!(conflict.kind, PackageLoadPlanBlockerKind::Conflict);
    assert_eq!(
        conflict.conflict_reasons,
        [
            PackageConflictReason::IdentityDifferentPhysicalRoot,
            PackageConflictReason::IncompatibleContentDigestPin,
        ]
    );
    assert_eq!(conflict.occurrences.len(), 2);

    let diamond_project = base.join("diamond");
    let leaf = write(&diamond_project, "deps/leaf", "leaf", "1.0.0", &[]);
    let left = write(
        &diamond_project,
        "deps/left",
        "left",
        "1.0.0",
        &[["example", "leaf", "1.0.0", &leaf, "../leaf"]],
    );
    let right = write(
        &diamond_project,
        "deps/right",
        "right",
        "1.0.0",
        &[["example", "leaf", "1.0.0", &leaf, "../leaf"]],
    );
    let root = write(
        &diamond_project,
        "root",
        "root",
        "1.0.0",
        &[
            ["example", "left", "1.0.0", &left, "../deps/left"],
            ["example", "right", "1.0.0", &right, "../deps/right"],
        ],
    );
    let diamond = rejected(&plan(&diamond_project, "root", &root));
    let diamond = &diamond.rejections[0];
    assert_eq!(diamond.kind, PackageLoadPlanBlockerKind::Diamond);
    let declaring: Vec<_> = diamond
        .occurrences
        .iter()
        .map(|occurrence| occurrence.declaring_coordinate.identity.name.as_str())
        .collect();
    assert_eq!(declaring, ["left", "right"]);
    assert!(diamond.conflict_reasons.is_empty());
    assert!(diamond.message.contains("no-winner"));

    let errors = vec![
        forge::error(Kind::ConfigSchema, "first", Some("pietto-package.toml")),
        forge::error(Kind::ProjectPath, "second", Some("../authored")),
    ];
    let projected = _build_package_inspection_fact_set(&error_result(errors.clone()))
        .unwrap()
        .inspection
        .clone();
    let projected_errors: Vec<_> = projected
        .errors
        .iter()
        .map(|error| Arc::clone(&error.error))
        .collect();
    assert_eq!(projected_errors, errors);
    let messages: Vec<_> = projected
        .errors
        .iter()
        .map(|e| e.message.as_str())
        .collect();
    assert_eq!(messages, ["first", "second"]);
    let positions: Vec<_> = projected.errors.iter().map(|e| e.position).collect();
    assert_eq!(positions, [0, 1]);
}

/// tests/test_project_package_inspection_canonical_serialization.py::test_contradictory_and_grafted_products_fail_closed
///
/// `dataclasses.replace` of the fact set re-runs `PackageInspectionFactSet.__post_init__`, which
/// the Rust type now has (INDEX Q3). Type-enforced (Q1): frozen assignment of `inspection`.
#[test]
fn test_contradictory_and_grafted_products_fail_closed() {
    let base = forge::temp_dir("inspection-grafted");
    let facts: Vec<_> = ["one", "two"]
        .iter()
        .map(|name| {
            let project = base.join(name);
            let digest = write(&project, "root", "root", "1.0.0", &[]);
            _build_package_inspection_fact_set(&plan(&project, "root", &digest)).unwrap()
        })
        .collect();
    let (first, foreign) = (&facts[0], &facts[1]);
    // `first.inspection == foreign.inspection`: the canonical bytes (see the relocation test).
    assert!(!Arc::ptr_eq(&first.inspection, &foreign.inspection));
    assert_eq!(first.canonical_bytes, foreign.canonical_bytes);
    first.__post_init__().unwrap();

    assert_py_err!(
        replace!(**first, inspection = Arc::clone(&foreign.inspection)),
        ValueError,
        "exact derived inspection"
    );
    assert_py_err!(
        replace!(
            **first,
            canonical_bytes = Arc::from(first.canonical_bytes.to_vec())
        ),
        ValueError,
        "exact derived canonical bytes"
    );
    assert_py_err!(
        replace!(**first, authority = Arc::clone(&foreign.authority)),
        ValueError,
        "exact derived inspection"
    );

    let successful = &first.inspection.plan_result;
    let contradictory = Arc::new(PackageLoadPlanResult {
        plan: successful.plan.clone(),
        errors: vec![forge::error(Kind::ProjectResource, "contradictory", None)],
        blockers: Vec::new(),
        diagnostics: Vec::new(),
        failed: None,
    });
    assert_py_err!(
        _build_package_inspection_fact_set(&contradictory),
        ValueError,
        "forbid failure evidence"
    );
    assert_py_err!(
        _build_package_inspection_fact_set(&error_result(Vec::new())),
        ValueError,
        "require exact failure evidence"
    );
}

//! `tests/test_project_package_pure_boundary_differential_and_e2e.py` (base `c32efdd`).

use std::path::Path;
use std::sync::Arc;

use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_observe::_project::package_pure_boundary::{
    PackagePureStatus, evaluate_package_document,
};
use pietto_package::_project::package_inspection::{
    _build_package_inspection_fact_set, _package_pure_document,
};
use pietto_package::_project::package_load_plan::{
    _build_package_load_plan, PackageLoadPlanResult,
};
use pietto_package::_project::package_loader::_compute_package_content_sha256;
use pietto_package::py::LoadedRootPackageOrVerifiedRootPackage;
use pietto_project_core::_project::model::{ProjectDiscoveryError, ProjectDiscoveryErrorKind};
use pyvalue::PyStr;

use crate::forge::{self, FRAMES, MANIFEST_PATH, Manifest, SOURCE};

/// `slice10._write_package(project, package_path, name=, dependencies=)` (version 1.0.0) with
/// its one `main.pietto`: the content digest.
fn write_package(
    project: &Path,
    package_path: &str,
    name: &str,
    dependencies: &[[&str; 5]],
) -> String {
    let manifest = Manifest::package(1)
        .with_coordinate("example", name, "1.0.0")
        .with_dependencies(dependencies)
        .bytes();
    let root = project.join(package_path);
    std::fs::create_dir_all(&root).expect("package dir");
    std::fs::write(root.join(MANIFEST_PATH), &manifest).expect("manifest");
    std::fs::write(root.join("main.pietto"), SOURCE).expect("module");
    _compute_package_content_sha256(&manifest, &[("main.pietto", SOURCE)])
}

/// The fact set of `result` and the pure boundary's outcome for its document: bytes equal.
fn reproduces(result: PackageLoadPlanResult, ok: bool) {
    let facts = _build_package_inspection_fact_set(&Arc::new(result)).expect("a fact set");
    let outcome = evaluate_package_document(&_package_pure_document(&facts.inspection));
    if ok {
        assert_eq!(outcome.status, PackagePureStatus::Ok);
    }
    assert_eq!(
        outcome.canonical_bytes.as_deref(),
        Some(&*facts.canonical_bytes)
    );
}

/// tests/test_project_package_pure_boundary_differential_and_e2e.py::test_slice10_real_products_reproduce_byte_for_byte_through_pure_boundary
///
/// `object.__new__(PackageLoadPlanResult)` with its fields set: a struct literal (no
/// constructor check runs), as Python's bypass of `__post_init__`.
#[test]
fn test_slice10_real_products_reproduce_byte_for_byte_through_pure_boundary() {
    let project = forge::temp_dir("front1-slice10").join("success");
    let dep_digest = write_package(&project, "dep", "dep", &[]);
    let root_digest = write_package(
        &project,
        "root",
        "root",
        &[["example", "dep", "1.0.0", &dep_digest, "../dep"]],
    );
    let loaded = forge::load_root(&project, "root", &root_digest);
    reproduces(
        _build_package_load_plan(
            &LoadedRootPackageOrVerifiedRootPackage::LoadedRootPackage(loaded),
            FRAMES,
        ),
        true,
    );

    let error = Arc::new(ProjectDiscoveryError {
        kind: ProjectDiscoveryErrorKind::ProjectResource,
        message: String::new(),
        path: Some(PyStr::from("pietto-package.toml")),
    });
    reproduces(
        PackageLoadPlanResult {
            plan: None,
            errors: vec![error],
            blockers: Vec::new(),
            diagnostics: Vec::new(),
            failed: None,
        },
        false,
    );

    let diagnostic = Arc::new(Diagnostic {
        code: String::new(),
        severity: Severity::Error,
        message: PyStr::from(""),
        location: Arc::new(SourceLocation {
            path: Some(PyStr::from("")),
            line: 0,
            column: 0,
            end_line: None,
            end_column: None,
        }),
        suggestion: Some(PyStr::from("")),
    });
    reproduces(
        PackageLoadPlanResult {
            plan: None,
            errors: Vec::new(),
            blockers: Vec::new(),
            diagnostics: vec![diagnostic],
            failed: None,
        },
        false,
    );
}

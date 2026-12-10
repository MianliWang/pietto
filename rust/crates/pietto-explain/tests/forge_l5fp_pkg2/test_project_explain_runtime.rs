//! `tests/test_project_explain_runtime.py`: the Project Explain runtime's post-plan package
//! re-check.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use pietto_explain::_project_explain::runtime_builder::{
    _build_project_explain_runtime, ProjectExplainRuntimeOutcome,
};
use pietto_package::_project::package_load_plan::{
    _build_package_load_plan, _verify_loaded_package, DeclaringPackage, LoadedPackage,
};
use pietto_package::_project::package_loader::_compute_package_content_sha256;
use pietto_package::py::{LoadedRootPackageOrVerifiedRootPackage, StrOrPath};
use pietto_project_core::_project::model::ProjectDiscoveryErrorKind;

use crate::forge::{self, Manifest};
use crate::forge_l5fp_pkg2::common::FRAMES;

const SOURCE: &[u8] = b"shape Row:\n    id: Int\n";
const BROKEN_SOURCE: &[u8] = b"shape Broken:\n\n    id Int\n";

/// `_write_layout(root, (("dependency", SOURCE, ()), ("root", source, _ON_DEPENDENCY)))`.
fn write_layout(tag: &str, root_source: &[u8]) -> PathBuf {
    let project = forge::temp_dir(tag);
    let write = |directory: &str, source: &[u8], dependencies: &[[&str; 5]]| {
        let manifest = Manifest::package(1)
            .with_coordinate("example", directory, "1.0.0")
            .with_dependencies(dependencies)
            .bytes();
        let path = project.join(directory);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("pietto-package.toml"), &manifest).unwrap();
        std::fs::write(path.join("main.pietto"), source).unwrap();
        _compute_package_content_sha256(&manifest, &[("main.pietto", source)])
    };
    let dependency = write("dependency", SOURCE, &[]);
    let root = write(
        "root",
        root_source,
        &[[
            "example",
            "dependency",
            "1.0.0",
            &dependency,
            "../dependency",
        ]],
    );
    std::fs::write(
        project.join("pietto.toml"),
        format!(
            "schema_version = 4\n\n[package]\npath = \"root\"\nnamespace = \"example\"\n\
             name = \"root\"\nversion = \"1.0.0\"\nsha256 = \"{root}\"\n\n[capability_environment]\n"
        ),
    )
    .unwrap();
    project
}

/// `os.utime(path, ns=(atime, mtime + 10**9))` on a directory.
fn touch(path: &Path) {
    let modified = std::fs::metadata(path).unwrap().modified().unwrap();
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    // `os.utime` on Windows: FILE_WRITE_ATTRIBUTES, and FILE_FLAG_BACKUP_SEMANTICS to open a
    // directory at all (a plain open of one is "Access is denied").
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        options.access_mode(0x100).custom_flags(0x0200_0000);
    }
    (options.open(path).unwrap())
        .set_modified(modified + Duration::from_secs(1))
        .unwrap();
}

/// tests/test_project_explain_runtime.py::test_a_verified_root_rechecks_its_dependencies_after_planning
///
/// Fault row (INDEX §4, route (a)): Python moves the dependency directory's mtime between the
/// planner's load and its post-plan check through a monkeypatched `_verify_package_root`; the
/// Rust planner has no seam between the two. The unraced layouts give the public results (the
/// broken root: its syntax diagnostic only; the valid root: success), and the stage test drives
/// the post-plan check itself: after planning, the root and then the dependency (the planner's
/// order) pass `_verify_loaded_package`, and once the dependency's directory has changed it is
/// refused with the Python diagnostic, `project_resource` "Located package root changed after
/// location.".
#[test]
fn test_a_verified_root_rechecks_its_dependencies_after_planning() {
    let explain = |tag: &str, source: &[u8]| {
        _build_project_explain_runtime(&StrOrPath::Path(write_layout(tag, source)), FRAMES).unwrap()
    };
    let failed = explain("runtime-failed", BROKEN_SOURCE);
    assert_eq!(
        failed.outcome,
        ProjectExplainRuntimeOutcome::DiagnosticError
    );
    let facts: Vec<_> = failed
        .envelope
        .diagnostics
        .iter()
        .map(|diagnostic| {
            let location = diagnostic.location.as_ref().unwrap();
            (
                diagnostic.code.as_str(),
                diagnostic.message.as_str(),
                location.path.as_ref().unwrap().value.as_str(),
                location.line,
                location.column,
            )
        })
        .collect();
    assert_eq!(
        facts,
        [(
            "PIE-P1000",
            "Missing ':' before 'Int'.",
            "main.pietto",
            Some(3),
            Some(8)
        )]
    );
    let loaded = explain("runtime-loaded", SOURCE);
    assert_eq!(loaded.outcome, ProjectExplainRuntimeOutcome::Success);
    assert!(loaded.envelope.diagnostics.is_empty());

    let project = write_layout("runtime-stage", SOURCE);
    let root = forge::load_root(&project, "root", &{
        let manifest = std::fs::read(project.join("root/pietto-package.toml")).unwrap();
        let source = std::fs::read(project.join("root/main.pietto")).unwrap();
        _compute_package_content_sha256(&manifest, &[("main.pietto", &source)])
    });
    let plan = _build_package_load_plan(
        &LoadedRootPackageOrVerifiedRootPackage::LoadedRootPackage(Arc::clone(&root)),
        FRAMES,
    );
    assert!(plan.ok(), "{:?}", plan.errors);
    let plan = plan.plan.unwrap();
    let dependency = plan
        .entries
        .iter()
        .find_map(|entry| match &entry.package {
            LoadedPackage::LoadedDependencyPackage(_) => Some(entry.package.clone()),
            LoadedPackage::LoadedRootPackage(_) => None,
        })
        .unwrap();
    let root = DeclaringPackage::LoadedPackage(LoadedPackage::LoadedRootPackage(root));
    let dependency = DeclaringPackage::LoadedPackage(dependency);
    assert_eq!(_verify_loaded_package(&root), None);
    assert_eq!(_verify_loaded_package(&dependency), None);

    touch(&project.join("dependency"));
    assert_eq!(_verify_loaded_package(&root), None);
    let error = _verify_loaded_package(&dependency).expect("the changed dependency is refused");
    assert_eq!(error.kind, ProjectDiscoveryErrorKind::ProjectResource);
    assert_eq!(
        error.message,
        "Located package root changed after location."
    );
}

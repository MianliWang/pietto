use std::sync::Arc;

use pietto_package::_project::config::load_project_config;
use pietto_package::py::StrOrPath;
use pietto_project::_project::source_selection::select_project_sources;
use pietto_project_core::_project::model::{ProjectDiscoveryResult, ProjectInput};
use pietto_project_core::_project::module_carrier::ProjectModuleIdentity;
use pietto_project_core::_project::selected_input_index::ProjectSelectedInputIndex;
use pyvalue::PyStr;

use crate::forge::Project;

/// `_configured_project(root, schema_version=2)` plus `_write` of each file, then
/// `select_project_sources(root, load_project_config(root))`.
fn selected(files: &[(&str, &str)]) -> (Project, Arc<ProjectDiscoveryResult>) {
    let config = "schema_version = 2\n\n[sources]\ninclude = [\"**/*.pietto\"]\n";
    let mut all = vec![("pietto.toml", config)];
    all.extend_from_slice(files);
    let project = Project::new("l5fp-pkg1-index", &all);
    let loaded = load_project_config(&StrOrPath::Path(project.path().to_owned()), 990);
    let selection = select_project_sources(&loaded, &Default::default());
    (project, selection)
}

fn identity(path: &str) -> Result<ProjectModuleIdentity, pyvalue::PyError> {
    ProjectModuleIdentity::new(&PyStr::from(path))
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_module_identity_is_exact_normalized_path_only
///
/// Type-enforced (Q1): `path=1` (`PyStr`). Python's `hash()` is the derived `Hash`.
#[test]
fn test_module_identity_is_exact_normalized_path_only() {
    let first = identity("models/customer.pietto").unwrap();
    let second = identity("models/customer.pietto").unwrap();
    assert_eq!(first, second);
    assert_eq!(
        crate::forge_l5fp_pkg1::common::hash_of(&first),
        crate::forge_l5fp_pkg1::common::hash_of(&second)
    );
    assert_ne!(first, identity("models/Customer.pietto").unwrap());
    assert_ne!(first, identity("models/cust\u{f3}mer.pietto").unwrap());
    assert_ne!(first, identity("models/custo\u{301}mer.pietto").unwrap());
    for invalid in [
        "",
        "/root.pietto",
        "../root.pietto",
        "models//root.pietto",
        "models/root.sql",
        "models/root.PIETTO",
        "C:/root.pietto",
        "models\\root.pietto",
    ] {
        assert_py_err!(identity(invalid), ValueError);
    }
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_selected_input_index_is_ordered_immutable_and_filesystem_free
///
/// Type-enforced (Q1): `entries` is a `Vec` (tuple), the identity map a private field behind
/// `Arc` (`MappingProxyType`), frozen assignment. The `forbid` of `os.stat`/`os.lstat` (Q2 a):
/// the project directory is removed before the lookups, which still answer.
#[test]
fn test_selected_input_index_is_ordered_immutable_and_filesystem_free() {
    let (project, selection) = selected(&[
        ("z.pietto", "shape Z:\n    id: Int\n"),
        ("a.pietto", "shape A:\n    id: Int\n"),
    ]);
    let index = selection.selected_input_index.clone().expect("an index");
    let paths: Vec<_> = index
        .entries
        .iter()
        .map(|e| e.identity.path.clone())
        .collect();
    assert_eq!(paths, [PyStr::from("a.pietto"), PyStr::from("z.pietto")]);
    let positions: Vec<_> = index.entries.iter().map(|e| e.position).collect();
    assert_eq!(positions, [0, 1]);

    std::fs::remove_dir_all(project.path()).unwrap();
    assert!(Arc::ptr_eq(
        &index.find_path(&PyStr::from("a.pietto")).unwrap(),
        &index.entries[0]
    ));
    assert!(Arc::ptr_eq(
        &index.find(&identity("z.pietto").unwrap()).unwrap(),
        &index.entries[1]
    ));
    assert!(index.find_path(&PyStr::from("missing.pietto")).is_none());
    assert!(index.find_path(&PyStr::from("../invalid.pietto")).is_none());
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_selected_input_index_rejects_duplicate_logical_and_physical_identities
///
/// Type-enforced (Q1): "entries must be a tuple" (`entries=[entry]`: `Vec`).
#[test]
fn test_selected_input_index_rejects_duplicate_logical_and_physical_identities() {
    let (_project, selection) = selected(&[("a.pietto", "shape A:\n    id: Int\n")]);
    let index = selection.selected_input_index.clone().expect("an index");
    let pinned_root = selection.pinned_root.clone().expect("a pinned root");
    let entry = Arc::clone(&index.entries[0]);

    let moved = Arc::new(replace!(&*entry; position = 1).unwrap());
    assert_py_err!(
        ProjectSelectedInputIndex::new(Arc::clone(&pinned_root), vec![Arc::clone(&entry), moved]),
        ValueError,
        "logical keys must be unique"
    );

    let alias_input = Arc::new(ProjectInput {
        path: PyStr::from("alias.pietto"),
        status: "selected".to_owned(),
    });
    let alias = replace!(&*entry;
        identity = Arc::new(identity("alias.pietto").unwrap()),
        position = 1,
        project_input = alias_input,
    );
    assert_py_err!(
        ProjectSelectedInputIndex::new(pinned_root, vec![entry, Arc::new(alias.unwrap())]),
        ValueError,
        "physical identities must be unique"
    );
}

/// Descriptors of this process open on `path` (`/proc/self/fd`; other tests' threads open only
/// their own unique project dirs).
#[cfg(target_os = "linux")]
fn descriptors_on(path: &std::path::Path) -> usize {
    (std::fs::read_dir("/proc/self/fd")
        .expect("procfs")
        .flatten())
    .filter(|entry| std::fs::read_link(entry.path()).is_ok_and(|target| target == path))
    .count()
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_source_descriptors_close_on_success_and_failure
///
/// Type-enforced (Q1) with a runtime witness: `_load_trusted_source` opens one owned
/// `std::fs::File` inside its read step and returns no descriptor
/// (`Result<ProjectTrustedSourceSnapshotOrDiagnostic, TrustedSourceLoadError>`), so `Drop` closes
/// it on every path. Python's failure is a forged open of another file; here it is a real failure
/// after the open and read (a source that is not UTF-8). Neither leaves a descriptor on the file.
#[cfg(target_os = "linux")] // the witness reads procfs
#[test]
fn test_source_descriptors_close_on_success_and_failure() {
    use pietto_project_core::_project::trusted_source::{
        _load_trusted_source, TrustedSourceLoadError,
    };
    for (source, ok) in [
        (&b"shape Row:\n    id: Int\n"[..], true),
        (&b"\xff"[..], false),
    ] {
        let config = b"schema_version = 2\n\n[sources]\ninclude = [\"**/*.pietto\"]\n";
        let project = Project::bytes(
            "l5fp-pkg1-close",
            &[
                ("pietto.toml", config),
                ("row.pietto", source),
                ("other.txt", b"other\n"),
            ],
        );
        let loaded = load_project_config(&StrOrPath::Path(project.path().to_owned()), 990);
        let selection = select_project_sources(&loaded, &Default::default());
        let entry = &selection
            .selected_input_index
            .as_ref()
            .expect("an index")
            .entries[0];
        let pinned_root = selection.pinned_root.as_ref().expect("a pinned root");
        let held = std::fs::File::open(&entry.canonical_path).unwrap();
        assert_eq!(
            descriptors_on(&entry.canonical_path),
            1,
            "the witness sees an open file"
        );
        drop(held);
        let loaded = _load_trusted_source(pinned_root, entry, 1_048_576);
        assert_eq!(loaded.is_ok(), ok);
        if !ok {
            assert!(matches!(loaded, Err(TrustedSourceLoadError::UnicodeDecode)));
        }
        assert_eq!(descriptors_on(&entry.canonical_path), 0);
    }
}

/// tests/test_project_module_identity_selected_input_index_trusted_local_loader.py::test_pre_post_read_mutation_is_rejected_when_observed
///
/// `trusted_source`'s `_fstat_state` (call 2: the descriptor after the read) and `_lstat_state`
/// (call 4: the canonical leaf after the read) forged as Python's test does, through
/// `_load_trusted_source`. POSIX-only: its call counts are the directory-relative route's.
#[cfg(unix)]
#[test]
fn test_pre_post_read_mutation_is_rejected_when_observed() {
    use pietto_project_base::_project::path_trust::seam;
    use pietto_project_core::_project::trusted_source::{
        _load_trusted_source, ProjectTrustedSourceFailure as F, TrustedSourceLoadError,
    };
    let race = crate::forge_l5fp_pkg1::race::Race::new("read-mutation");
    let (_project, selection) = selected(&[("row.pietto", "shape Row:\n    id: Int\n")]);
    let entry = (selection.selected_input_index.as_ref().unwrap())
        .find_path(&PyStr::from("row.pietto"))
        .unwrap();
    let pinned = selection.pinned_root.as_ref().unwrap();
    let load = || match _load_trusted_source(pinned, &entry, 1_048_576) {
        Err(TrustedSourceLoadError::Trusted(error)) => error.reason,
        other => panic!("not a trusted-source failure: {other:?}"),
    };
    crate::forge_l5fp_pkg1::race::nth_regular_fstat(2, |state| state.ctime_ns += 1);
    assert_eq!(load(), F::ReadMutation, "changed_after_read");
    seam::reset();
    crate::forge_l5fp_pkg1::race::nth_lstat_named("row.pietto", 4, |mut state| {
        state.ctime_ns += 1;
        Ok(state)
    });
    assert_eq!(load(), F::ReadMutation, "canonical_leaf_changed");
    drop(race);
}

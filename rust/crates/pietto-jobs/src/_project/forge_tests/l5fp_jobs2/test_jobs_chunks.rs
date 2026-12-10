//! `tests/test_jobs_chunks.py` (base `c32efdd`) rows that need the crate's test-only file and
//! configure faults; the others are in `tests/forge_l5fp_jobs2/test_jobs_chunks.rs`.

use super::forge::{self, raises_store};
use crate::_project::project_job_chunks as k;
use crate::_project::project_job_workspace as w;

/// `names(workspace, directory)`: the sorted listing of a workspace directory.
fn names(workspace: &w::Workspace, directory: &str) -> Vec<String> {
    let mut names: Vec<String> =
        (std::fs::read_dir(std::path::Path::new(&workspace.root).join(directory)))
            .expect("listdir")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
    names.sort();
    names
}

/// tests/test_jobs_chunks.py::test_failed_v2_creation_removes_only_owned_objects
///
/// Python replaces `_configure` with one that raises `sqlite3.OperationalError`; Rust has no
/// seam, so the test-only `CONFIGURE_FAULT` (ruling Q2(b)) fails it so.
#[test]
fn test_failed_v2_creation_removes_only_owned_objects() {
    let tmp = forge::scratch("failed-v2");
    w::CONFIGURE_FAULT.set(true);
    let created = forge::create_workspace(&tmp.join("workspace"), w::DEFAULT_BUDGET, w::FORMAT_V2);
    w::CONFIGURE_FAULT.set(false);
    assert!(
        matches!(created, Err(w::JobError::Sqlite(_))),
        "{created:?}"
    );
    assert!(!tmp.join("workspace").exists());
    std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
        .create(tmp.join("taken"))
        .unwrap();
    raises_store(
        forge::create_workspace(&tmp.join("taken"), w::DEFAULT_BUDGET, w::FORMAT_V2),
        "WORKSPACE_EXISTS",
    );
    assert_eq!(std::fs::read_dir(tmp.join("taken")).unwrap().count(), 0);
}

/// tests/test_jobs_chunks.py::test_injected_io_faults_leave_no_reference
///
/// Python patches `os.write`, `_sync` and `_link`; Rust has no seam, so the test-only
/// `project_job_chunks::fault` (ruling Q2(b)) fails the same step with EIO.
#[test]
fn test_injected_io_faults_leave_no_reference() {
    for (fault, code, kept) in [
        ("short_write", "CHUNK_IO", false),
        ("file_fsync", "CHUNK_IO", false),
        ("link", "CHUNK_IO", false),
        ("directory_fsync", "CHUNK_ORPHANED_IO", true),
    ] {
        let root = forge::scratch("io-faults").join("workspace");
        let ws = forge::create_workspace(&root, w::DEFAULT_BUDGET, w::FORMAT_V2).unwrap();
        let identity = w::new_identity("chk");
        k::fault::SYNCS.set(0);
        k::fault::ARMED.set(Some(fault));
        let written = k::write_chunk(&ws, &identity, &[b'x'; 100]);
        k::fault::ARMED.set(None);
        raises_store(written, code);
        assert!(names(&ws, "staging").is_empty(), "{fault}");
        let expected = if kept {
            vec![format!("{identity}.chunk")]
        } else {
            vec![]
        };
        assert_eq!(names(&ws, "chunks"), expected, "{fault}");
        ws.close().unwrap();
    }
}

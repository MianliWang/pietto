//! `tests/test_jobs_chunks.py` (base `c32efdd`) rows that need the crate's test-only file and
//! configure faults; the others are in `tests/forge_l5fp_jobs2/test_jobs_chunks.rs`.

use super::forge::{self, raises_store};
use crate::_project::project_job_chunks as k;
use crate::_project::project_job_sink as k_sink;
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

/// A workspace or a sink whose files are not written whole is not created, and nothing is left.
#[test]
fn a_creation_that_is_cut_short_fails() {
    let tmp = forge::scratch("short-creation");
    k::fault::ARMED.set(Some("short_write"));
    let workspace =
        forge::create_workspace(&tmp.join("workspace"), w::DEFAULT_BUDGET, w::FORMAT_V8);
    let sink = forge::create_sink(&tmp.join("sink"), "s15.reference", 1, 60);
    k::fault::ARMED.set(None);
    assert!(
        matches!(workspace, Err(w::JobError::Os(_))),
        "{workspace:?}"
    );
    assert!(matches!(sink, Err(w::JobError::Os(_))), "{sink:?}");
    assert_eq!(std::fs::read_dir(&tmp).unwrap().count(), 0);
}

/// A disk without room has a word of its own, where a workspace or a sink is created as where one
/// is opened: SQLite says it there for the index of its log. Another fault keeps its word.
#[test]
fn a_full_disk_says_so() {
    use rusqlite::ffi;
    let tmp = forge::scratch("full-disk");
    let workspace =
        || forge::create_workspace(&tmp.join("workspace"), w::DEFAULT_BUDGET, w::FORMAT_V8);
    let sink = || forge::create_sink(&tmp.join("sink"), "s15.reference", 1, 60);
    k::fault::ARMED.set(Some("full_disk"));
    let (no_workspace, no_sink) = (workspace(), sink());
    k::fault::ARMED.set(None);
    raises_store(no_workspace, "STORE_FULL");
    raises_store(no_sink, "SINK_SPACE");
    assert_eq!(std::fs::read_dir(&tmp).unwrap().count(), 0);
    let (workspace, sink) = (workspace().unwrap(), sink().unwrap());
    for (code, store, relay) in [
        (ffi::SQLITE_FULL, "STORE_FULL", "SINK_SPACE"),
        (ffi::SQLITE_IOERR_SHMSIZE, "STORE_FULL", "SINK_SPACE"),
        (ffi::SQLITE_IOERR_READ, "WORKSPACE_SCHEMA", "SINK_SCHEMA"),
    ] {
        let failed = || rusqlite::Error::SqliteFailure(ffi::Error::new(code), None).into();
        let (root, identity) = (workspace.root.clone(), &workspace.identity);
        let opened = w::_open_checked(root, identity, 5.0, |_| Err(failed()));
        raises_store(opened, store);
        let (root, identity) = (sink.root.clone(), &sink.identity);
        let opened = k_sink::_open_sink_checked(root, identity, 5.0, |_| Err(failed()));
        raises_store(opened, relay);
    }
}

/// A disk that is full as SQLite commits the new database: SQLite then leaves its log beside it. The
/// failed call takes that away too, so the same call works once there is room. A file that is not
/// the call's stays.
#[test]
fn a_creation_on_a_full_disk_leaves_nothing() {
    use rusqlite::{config::DbConfig, ffi};
    let tmp = forge::scratch("full-creation");
    for (name, full, foreign) in [
        ("workspace", "STORE_FULL", false),
        ("sink", "SINK_SPACE", false),
        ("shared", "STORE_FULL", true),
    ] {
        let path = tmp.join(name);
        let create = || match name {
            "sink" => forge::create_sink(&path, "s15.reference", 1, 60).map(drop),
            _ => forge::create_workspace(&path, w::DEFAULT_BUDGET, w::FORMAT_V8).map(drop),
        };
        let (root, other) = (path.to_str().unwrap(), path.join("other"));
        w::fault::install("commit", root, move |connection| {
            let kept = DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE;
            connection.unwrap().set_db_config(kept, true).unwrap();
            if foreign {
                std::fs::write(&other, "").unwrap();
            }
            let error = ffi::Error::new(ffi::SQLITE_FULL);
            Some(rusqlite::Error::SqliteFailure(error, None).into())
        });
        raises_store(create(), full);
        w::fault::clear(root);
        if foreign {
            let left = std::fs::read_dir(&path).unwrap();
            let left: Vec<_> = left.map(|entry| entry.unwrap().file_name()).collect();
            assert_eq!(left, ["other"]);
        } else {
            assert!(!path.exists(), "{name}");
            create().unwrap();
        }
    }
}

/// A process with too few free descriptors creates no workspace and no sink. At whatever step the
/// system refuses one, nothing is left, so the same call works once there are enough.
#[test]
fn a_creation_without_descriptors_leaves_nothing() {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    use std::os::fd::AsRawFd;
    use std::sync::atomic::{AtomicBool, Ordering};
    const CHILD: &str = "PIETTO_TEST_FEW_DESCRIPTORS";
    if std::env::var_os(CHILD).is_none() {
        // The limit holds for a whole process, so it gets one of its own.
        let name = concat!(
            module_path!(),
            "::a_creation_without_descriptors_leaves_nothing"
        );
        let done = std::process::Command::new(std::env::current_exe().unwrap())
            .env(CHILD, "")
            .args(["--exact", "--nocapture", name.split_once("::").unwrap().1])
            .output()
            .unwrap();
        let passed = String::from_utf8_lossy(&done.stdout).contains("1 passed");
        assert!(passed, "{done:?}");
        return;
    }
    let tmp = forge::scratch("few-descriptors");
    let whole = getrlimit(Resource::Nofile);
    // The lowest number that no descriptor has now.
    let next = u64::try_from(std::fs::File::open("/dev/null").unwrap().as_raw_fd()).unwrap();
    let leave = |free: Option<u64>| {
        let limit = Rlimit {
            current: free.map_or(whole.current, |free| Some(next + free)),
            maximum: whole.maximum,
        };
        setrlimit(Resource::Nofile, limit).unwrap();
    };
    for name in ["workspace", "sink"] {
        let path = tmp.join(name);
        let create = || match name {
            "sink" => forge::create_sink(&path, "s15.reference", 1, 60).map(drop),
            _ => forge::create_workspace(&path, w::DEFAULT_BUDGET, w::FORMAT_V8).map(drop),
        };
        let enough = (0..32).position(|free| {
            leave(Some(free));
            let made = create();
            leave(None);
            assert!(made.is_ok() || !path.exists(), "{name} {free}: {made:?}");
            made.is_ok()
        });
        // The parent, the new directory and a file in it each have one at the same time.
        assert!(enough.is_some_and(|free| free > 2), "{name}: {enough:?}");
    }
    // Another thread can take the last one between any two steps.
    let (path, over) = (tmp.join("beside"), AtomicBool::new(false));
    leave(Some(3));
    let left = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !over.load(Ordering::Relaxed) {
                drop(std::fs::File::open("/dev/null"));
            }
        });
        let left = (0..60).find_map(|_| {
            let made = forge::create_workspace(&path, w::DEFAULT_BUDGET, w::FORMAT_V8);
            path.exists().then(|| format!("{made:?}"))
        });
        over.store(true, Ordering::Relaxed);
        left
    });
    leave(None);
    assert_eq!(left, None);
}

/// SQLite ends a transaction by itself after some failures, that of a full database among them. No
/// transaction is left to roll back then, and the handle of the workspace or the sink stays in use.
#[test]
fn a_transaction_that_sqlite_ended_keeps_the_handle() {
    let tmp = forge::scratch("ended-transaction");
    let workspace =
        forge::create_workspace(&tmp.join("workspace"), w::DEFAULT_BUDGET, w::FORMAT_V8).unwrap();
    let sink = forge::create_sink(&tmp.join("sink"), "s15.reference", 1, 60).unwrap();
    let full = |c: &rusqlite::Connection, row: &str| -> w::JobResult<()> {
        // The database takes no more pages than it has.
        c.query_row("PRAGMA max_page_count = 1", [], |_| Ok(()))?;
        let failed = c.execute(row, []);
        assert!(c.is_autocommit(), "{failed:?}");
        Ok(failed.map(drop)?)
    };
    let job = "INSERT INTO job VALUES ('', zeroblob(1 << 20), '', '', '', 'ACTIVE', 0, NULL, 1)";
    let effect = "INSERT INTO effect VALUES ('', '', 0, '', hex(zeroblob(1 << 20)), '', '', 1, 0)";
    raises_store(w::write(&workspace, |c| full(c, job)), "STORE_FULL");
    raises_store(w::read(&workspace, |c| full(c, job)), "STORE_FULL");
    raises_store(sink._read(|c| full(c, effect)), "SINK_SPACE");
    let jobs = w::read(&workspace, |c| {
        Ok(w::scalar(c, "SELECT count(*) FROM job")?)
    });
    assert_eq!(jobs.unwrap(), rusqlite::types::Value::Integer(0));
    sink.describe().unwrap();
}

/// tests/test_jobs_chunks.py::test_injected_io_faults_leave_no_reference
///
/// Python patches `os.write`, `_sync` and `_link`; Rust has no seam, so the test-only
/// `project_job_chunks::fault` (ruling Q2(b)) fails the same step with EIO, or with ENOSPC.
#[test]
fn test_injected_io_faults_leave_no_reference() {
    for (fault, code, kept) in [
        ("short_write", "CHUNK_IO", false),
        ("file_fsync", "CHUNK_IO", false),
        ("link", "CHUNK_IO", false),
        ("directory_fsync", "CHUNK_ORPHANED_IO", true),
        ("full_disk", "STORE_FULL", false),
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

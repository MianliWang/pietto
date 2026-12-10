//! `tests/test_jobs_workspace.py` (base `c32efdd`): the envelope is accepted before SQLite.

use super::common::{rewritten, snapshot};
use super::forge::{self, raises_store};
use super::jobs::_project::project_job_workspace as w;

/// tests/test_jobs_workspace.py::test_foreign_or_future_envelope_refuses_with_no_sqlite_open
///
/// Python forbids `_connect`; here (L5 Q2 (a)) the refusal leaves every file unchanged and the
/// stage before the connection, `read_envelope`, refuses the same bytes itself.
#[test]
fn test_foreign_or_future_envelope_refuses_with_no_sqlite_open() {
    let budget = format!("{}", w::MAX_BUDGET + 1);
    let rewrites: [(&str, Option<(&str, &str)>); 9] = [
        ("format", Some(("format", "\"pietto.job-workspace.v2\""))),
        ("features", Some(("features", "[\"future-feature\"]"))),
        ("database", Some(("database", "\"other.sqlite\""))),
        ("budget", Some(("budget", &budget))),
        ("extra", Some(("extra", "1"))),
        ("noncanonical", None),
        ("duplicate", None),
        ("oversized", None),
        ("binary", None),
    ];
    for (case, rewrite) in rewrites {
        let root = forge::scratch("foreign-envelope").join("workspace");
        let ws = forge::create_workspace(&root, w::DEFAULT_BUDGET, w::FORMAT).unwrap();
        ws.close().unwrap();
        let path = root.join("workspace.json");
        let original = std::fs::read(&path).unwrap();
        let text = String::from_utf8(original.clone()).unwrap();
        let raw: Vec<u8> = match (case, rewrite) {
            (_, Some((name, value))) => rewritten(&text, name, value).into_bytes(),
            // `json.dumps(document, indent=1)`: the same document, not canonical.
            ("noncanonical", _) => text
                .trim_end()
                .replacen('{', "{\n ", 1)
                .replace(",\"", ",\n \"")
                .replace("\":", "\": ")
                .replace('}', "\n}")
                .into_bytes(),
            ("duplicate", _) => text
                .replacen("{\"budget\"", "{\"budget\":1,\"budget\"", 1)
                .into_bytes(),
            ("oversized", _) => {
                let mut raw = original.clone();
                raw.extend(std::iter::repeat_n(b' ', w::MAX_ENVELOPE_BYTES));
                raw
            }
            _ => b"\xff\xfe".to_vec(),
        };
        assert_ne!(raw, original, "{case}");
        std::fs::write(&path, &raw).unwrap();
        let before = snapshot(&root);
        raises_store(
            forge::open_workspace(root.to_str().unwrap(), &ws.identity),
            "WORKSPACE_FORMAT",
        );
        assert_eq!(snapshot(&root), before, "{case}");
        raises_store(w::read_envelope(&raw), "WORKSPACE_FORMAT");
    }
}

/// `w.create_workspace(root)` with the default budget, busy time and format (no test profile).
fn create(root: &std::path::Path) -> w::JobResult<w::Workspace> {
    w::create_workspace(
        root.to_str().expect("UTF-8 path"),
        w::DEFAULT_BUDGET,
        w::Number::Float(5.0),
        w::FORMAT,
    )
}

/// Whether this build's SQLite passes the engine check (`qualified_engine`): the profile of
/// an ext4 directory refuses anything but the engine, or accepts it.
fn qualified_engine(directory: &std::path::Path) -> bool {
    let profile = w::storage_profile(directory.to_str().expect("UTF-8 path"));
    profile.err().and_then(|e| e.category().map(str::to_owned))
        != Some("WORKSPACE_PROFILE_SQLITE".to_owned())
}

/// tests/test_jobs_workspace.py::test_unsupported_profile_refuses_before_any_file
///
/// Python patches `sys.platform`, `QUALIFIED_SQLITE` and `QUALIFIED_FILESYSTEMS`; the
/// `forge-seam` feature's `PROFILE_PATCH` (ruling Q2(b)) applies the same patch to this
/// thread's profile check. The tmpfs row is the real `/dev/shm`.
#[test]
fn test_unsupported_profile_refuses_before_any_file() {
    // The dev build's SQLite differs from the qualified one only in `COMPILER=`.
    (super::jobs::_project::forge_seam::DEV_COMPILER)
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let engine = qualified_engine(&forge::scratch("profile-engine"));
    for (change, category) in [
        ("platform", "WORKSPACE_PROFILE_PLATFORM"),
        ("engine", "WORKSPACE_PROFILE_SQLITE"),
        ("build", "WORKSPACE_PROFILE_SQLITE"),
        ("filesystem", "WORKSPACE_PROFILE_FILESYSTEM"),
        ("tmpfs", "WORKSPACE_PROFILE_FILESYSTEM"),
    ] {
        let root = if change == "tmpfs" {
            // A private owned directory on the real tmpfs; removed after the check.
            let private = std::fs::canonicalize("/dev/shm").unwrap().join(format!(
                "pietto-s11-refused-{}",
                w::new_identity("x").trim_start_matches("x-")
            ));
            std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
                .create(&private)
                .unwrap();
            private.join("workspace")
        } else {
            forge::scratch("profile-refusal").join("workspace")
        };
        let patch = (change != "tmpfs").then_some(change);
        w::PROFILE_PATCH.set(patch);
        let created = create(&root);
        w::PROFILE_PATCH.set(None);
        // The engine is checked before the filesystem, so an unqualified engine reports
        // itself first on every non-platform change.
        let expected = if change == "platform" || engine {
            category
        } else {
            "WORKSPACE_PROFILE_SQLITE"
        };
        raises_store(created.map(drop), expected);
        assert!(!root.exists(), "{change}");
        if change == "tmpfs" {
            std::fs::remove_dir(root.parent().unwrap()).unwrap();
        }
    }
}

/// tests/test_jobs_workspace.py::test_storage_class_decides_what_an_observed_refusal_does
///
/// The storage classes are pytest's policy for a refused profile (return False, fail, or
/// skip); a Rust test neither skips nor reads `PIETTO_STORAGE_CLASS`. What every class
/// asserts of the product: an unqualified engine refuses on every host, and the refused
/// workspace is never created.
#[test]
fn test_storage_class_decides_what_an_observed_refusal_does() {
    for _declared in ["hosted-refusal", "qualified", "report"] {
        let directory = forge::scratch("storage-class");
        w::PROFILE_PATCH.set(Some("engine"));
        let profile = w::storage_profile(directory.to_str().unwrap());
        let created = create(&directory.join("refused-workspace"));
        w::PROFILE_PATCH.set(None);
        raises_store(profile, "WORKSPACE_PROFILE_SQLITE");
        raises_store(created.map(drop), "WORKSPACE_PROFILE_SQLITE");
        assert!(!directory.join("refused-workspace").exists());
    }
}

//! Differential test of `path_trust` against the oracle dump (`tools/pbase/dump_path_trust.py`):
//! the same scenario tree, rebuilt here, gives the same outcomes and error classes.
#![cfg(target_os = "linux")] // the oracle fixtures are Linux layouts (FIFOs by mknodat)

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use pietto_project_base::_project::path_trust::{
    self as pt, PathTrustError, ProjectFilesystemState,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};

fn get<'a>(line: &'a Json, key: &str) -> Option<&'a Json> {
    let Json::Object(pairs) = line else {
        return None;
    };
    pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
}

fn s(value: &Json) -> &str {
    match value {
        Json::Str(s) => s.as_str().unwrap(),
        other => panic!("not a str: {other:?}"),
    }
}

fn j(text: &str) -> Json {
    pyvalue::json_read::loads(
        &PyStr::from(text),
        &mut pyvalue::json_read::Hooks::default(),
    )
    .unwrap()
}

fn class(error: &PathTrustError) -> &'static str {
    match error {
        PathTrustError::IdentityUnavailable => "ProjectIdentityUnavailableError",
        PathTrustError::RootChanged => "ProjectRootChangedError",
        PathTrustError::SymbolicLinkTraversal => "ProjectSymbolicLinkTraversalError",
        PathTrustError::OpenedFileChanged { .. } => "ProjectOpenedFileChangedError",
        PathTrustError::NotADirectory(_) => "NotADirectoryError",
        PathTrustError::Message(_) => "OSError",
        PathTrustError::NotRelative => "ValueError",
        PathTrustError::Os(_) if error.is_file_not_found() => "FileNotFoundError",
        PathTrustError::Os(_) if error.is_permission_error() => "PermissionError",
        PathTrustError::Os(_) if error.is_not_a_directory() => "NotADirectoryError",
        PathTrustError::Os(_) => "OSError",
    }
}

fn error_json(error: &PathTrustError) -> String {
    let errno = error.errno().map_or("null".to_owned(), |e| e.to_string());
    let message = error
        .message()
        .map_or("null".to_owned(), |m| format!("\"{m}\""));
    format!(
        r#"{{"error": {{"class": "{}", "errno": {errno}, "message": {message}}}}}"#,
        class(error)
    )
}

fn state_json(result: Result<ProjectFilesystemState, PathTrustError>) -> Json {
    j(&match result {
        Ok(state) => {
            let size = if state.file_type == pt::S_IFREG {
                state.size.to_string()
            } else {
                "null".to_owned()
            };
            format!(
                r#"{{"ok": {{"type": {}, "size": {size}}}}}"#,
                state.file_type
            )
        }
        Err(error) => error_json(&error),
    })
}

fn build(base: &Path, tree: &Json) {
    let Json::Array(entries) = tree else {
        panic!("tree")
    };
    for entry in entries {
        let Json::Array(parts) = entry else {
            panic!("entry")
        };
        let path = base.join(s(&parts[1]));
        match s(&parts[0]) {
            "d" => std::fs::create_dir_all(&path).unwrap(),
            "f" => std::fs::write(&path, s(&parts[2])).unwrap(),
            "l" => std::os::unix::fs::symlink(
                s(&parts[2]).replace("@BASE@", base.to_str().unwrap()),
                &path,
            )
            .unwrap(),
            "fifo" => rustix::fs::mknodat(
                rustix::fs::CWD,
                &path,
                rustix::fs::FileType::Fifo,
                rustix::fs::Mode::from(0o644),
                0,
            )
            .unwrap(),
            "chmod" => {
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap()
            }
            other => panic!("unknown entry {other}"),
        }
    }
}

fn unlock(base: &Path) {
    for dir in ["p/noperm", "p/noperm_file"] {
        let _ = std::fs::set_permissions(base.join(dir), std::fs::Permissions::from_mode(0o755));
    }
}

#[test]
fn path_trust_matches_the_oracle() {
    let path = std::env::var("PIETTO_TRUST_VECTORS").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/path_trust.vectors"
        )
        .to_owned()
    });
    let data = std::fs::read_to_string(path).unwrap();
    let mut lines = data.lines().map(j);
    let header = lines.next().unwrap();
    let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("path-trust-oracle");
    if scratch.exists() {
        unlock(&scratch);
        std::fs::remove_dir_all(&scratch).unwrap();
    }
    std::fs::create_dir_all(&scratch).unwrap();
    let base = std::fs::canonicalize(&scratch).unwrap();
    build(&base, get(&header, "tree").unwrap());
    let rel = |p: &Path| {
        p.strip_prefix(&base).map_or("<outside>".to_owned(), |r| {
            format!("/{}", r.display()).trim_end_matches('/').to_owned()
        })
    };

    let (mut failures, mut cells) = (Vec::new(), 0usize);
    let mut pinned = None;
    for line in lines {
        let root = s(get(&line, "root").unwrap()).to_owned();
        let mut check = |name: &str, want: Option<&Json>, got: Json| {
            cells += 1;
            if want != Some(&got) {
                failures.push(format!("{root} {name}: want {want:?}\n got {got:?}"));
            }
        };
        if s(get(&line, "op").unwrap()) == "pin" {
            let result = pt::_pin_project_root(&base.join(&root));
            let got = match &result {
                Ok(p) => j(&format!(
                    r#"{{"ok": {{"canonical": "{}", "invocation": "{}", "display": "{}"}}}}"#,
                    rel(&p.canonical_path),
                    rel(&p.invocation_path),
                    p.display_path
                )),
                Err(error) => j(&error_json(error)),
            };
            check("pin", get(&line, "out"), got);
            pinned = result.ok();
            continue;
        }
        let pinned_root = pinned.as_ref().expect("path lines follow a pinned root");
        let path = s(get(&line, "path").unwrap());
        let target = if path == "@OUTSIDE@" {
            PathBuf::from("/tmp")
        } else {
            pinned_root.canonical_path.join(path)
        };
        let name = format!("{path}:");
        check(
            &format!("{name}lstat"),
            get(&line, "lstat"),
            state_json(pt::_lstat_state(&target)),
        );
        check(
            &format!("{name}stat"),
            get(&line, "stat"),
            state_json(pt::_stat_state(&target)),
        );
        check(
            &format!("{name}capture"),
            get(&line, "capture"),
            state_json(pt::_capture_pinned_directory_state(pinned_root, &target)),
        );
        check(
            &format!("{name}open_dir"),
            get(&line, "open_dir"),
            state_json(pt::_open_pinned_directory(pinned_root, &target).and_then(pt::_fstat_state)),
        );
        check(
            &format!("{name}open_file"),
            get(&line, "open_file"),
            state_json(pt::_open_pinned_file(pinned_root, &target).and_then(pt::_fstat_state)),
        );
    }
    unlock(&base);
    for failure in failures.iter().take(20) {
        eprintln!("{failure}");
    }
    eprintln!("{cells} cells, {} failures", failures.len());
    assert!(failures.is_empty());
}

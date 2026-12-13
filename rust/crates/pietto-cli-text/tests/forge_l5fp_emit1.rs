//! Forged-input ports of lane l5fp-emit1 (L5-FORGE-INDEX §4) whose consumer is pietto-cli-text:
//! each test's first doc line names its Python function (base tree `c32efdd`). The path writer's
//! descriptor count is process-wide, so this binary holds one test.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![cfg(target_os = "linux")]

use std::fs::File;
use std::io;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use pietto_cli_text::_batch_output::{_publish_by_path, Tree};
use pietto_cli_text::forge_hooks::POINT;

const ARTIFACTS: [&[u8]; 2] = [b"{\"item\":0}\n", b"{\"item\":1}\n"];
const MANIFEST: &[u8] = b"{\"manifest\":true}\n";

/// The emission batch's layout: `artifacts/NNNNNN.json`, then `manifest.json`.
fn layout(artifacts: &[Vec<u8>]) -> Vec<(String, &[u8])> {
    (artifacts.iter().enumerate())
        .map(|(index, data)| (format!("artifacts/{index:06}.json"), data.as_slice()))
        .collect()
}

/// `path_writer_calls()` off Windows: an `O_PATH` pin, a no-replace rename and a checked removal.
fn pin(path: &Path) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags};
    let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(File::from(rustix::fs::open(path, flags, Mode::empty())?))
}

fn rename(source: &Path, target: &Path) -> io::Result<()> {
    std::fs::hard_link(source, target)?;
    std::fs::remove_file(source)
}

fn remove(path: &Path, identity: (u64, u128)) -> io::Result<()> {
    let state = std::fs::symlink_metadata(path)?;
    if !state.is_dir() || (state.dev(), u128::from(state.ino())) != identity {
        return Err(io::Error::other("batch directory changed"));
    }
    std::fs::remove_dir(path)
}

/// `listing(directory)`: every path below it, relative, sorted.
fn listing(directory: &Path) -> Vec<String> {
    fn walk(root: &Path, at: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(at).expect("listing").flatten() {
            let path = entry.path();
            let relative = path.strip_prefix(root).expect("below");
            out.push(relative.to_str().expect("UTF-8").to_owned());
            if entry.file_type().expect("type").is_dir() {
                walk(root, &path, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(directory, directory, &mut out);
    out.sort();
    out
}

fn open_descriptors() -> usize {
    std::fs::read_dir("/proc/self/fd").map_or(0, Iterator::count)
}

/// tests/test_cli_project_emit_sql.py::test_path_writer_faults_never_modify_foreign_names
///
/// The case `staged_substituted`: pietto-cli-text `forge_hooks::POINT` wraps `_installed_file`,
/// whose first call on a staged `.pietto-*` name substitutes a new file with the same bytes.
/// The other 14 cases are `tests/path_writer_oracle.rs` (byte-compared with the 0.2.3 dump).
#[test]
fn test_path_writer_faults_never_modify_foreign_names() {
    let tmp = std::env::temp_dir().join(format!("forge_l5fp_emit1_paths_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let (home, foreign) = (tmp.join("home"), tmp.join("foreign"));
    let output = home.join("batch");
    std::fs::create_dir_all(&home).expect("home");
    std::fs::create_dir(&foreign).expect("foreign");
    std::fs::write(foreign.join("000000.json"), b"KEEP").expect("sentinel");
    let untouched = std::fs::metadata(&foreign)
        .and_then(|m| m.modified())
        .expect("stat");
    let mut substituted = false;
    POINT.set(Some(Box::new(move |point: &str, path: &Path| {
        let staged = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with(".pietto-"));
        if point == "installed_file" && staged && !substituted {
            substituted = true;
            // A new file takes the name; the old one still exists, so its identity cannot be
            // reused.
            let other: PathBuf = path.with_file_name("other");
            std::fs::write(&other, std::fs::read(path)?)?;
            std::fs::rename(&other, path)?;
        }
        Ok(())
    })));
    let before = open_descriptors();
    let artifacts = ARTIFACTS.map(<[u8]>::to_vec);
    let files = layout(&artifacts);
    let tree = Tree {
        directories: &["artifacts"],
        files: &files,
        completion: ("manifest.json", MANIFEST),
    };
    let published = _publish_by_path(&output, &tree, &|| true, &pin, &rename, &remove);
    POINT.set(None);
    assert!(published.is_err());
    assert_eq!(open_descriptors(), before);
    assert_eq!(listing(&foreign), ["000000.json"]);
    assert_eq!(
        std::fs::read(foreign.join("000000.json")).expect("sentinel"),
        b"KEEP"
    );
    assert_eq!(
        std::fs::metadata(&foreign)
            .and_then(|m| m.modified())
            .expect("stat"),
        untouched
    );
    let remaining: Vec<String> = (listing(&output).into_iter())
        .map(|name| match name.strip_prefix("artifacts/.pietto-") {
            Some(rest) if rest.len() == 12 && rest.ends_with(".tmp") => {
                "artifacts/.pietto-*.tmp".to_owned()
            }
            _ => name,
        })
        .collect();
    assert_eq!(remaining, ["artifacts", "artifacts/.pietto-*.tmp"]);
    for name in listing(&output) {
        let path = output.join(name);
        assert!(
            path.is_dir()
                || std::fs::read(&path)
                    .expect("file")
                    .starts_with(ARTIFACTS[0])
        );
    }
    std::fs::remove_dir_all(&tmp).expect("cleanup");
}

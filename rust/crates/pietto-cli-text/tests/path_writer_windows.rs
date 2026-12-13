//! The Windows path writer with its real calls (`pietto-winfs`), as
//! `tests/test_cli_project_emit_sql.py`'s `test_path_writer_installs_each_file_by_name_and_the_manifest_last`
//! and `test_path_writer_holds_its_new_directories_while_it_writes` run it on Windows. Only the
//! Windows platform CI runs this file.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![cfg(windows)]

use std::cell::Cell;
use std::path::Path;
use std::process::Command;

use pietto_cli_text::_batch_output::{Tree, publish, supported};
use pyvalue::oserror::{codes, errno};

const MANIFEST: &[u8] = b"{\"manifest\":true}\n";

/// The emission batch's layout: `artifacts/NNNNNN.json`, then `manifest.json`.
fn layout(artifacts: &[Vec<u8>]) -> Vec<(String, &[u8])> {
    (artifacts.iter().enumerate())
        .map(|(index, data)| (format!("artifacts/{index:06}.json"), data.as_slice()))
        .collect()
}

fn listing(root: &Path, at: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(at).unwrap() {
        let path = entry.unwrap().path();
        let name = path.strip_prefix(root).unwrap().to_str().unwrap();
        out.push(name.replace('\\', "/"));
        if path.is_dir() {
            listing(root, &path, out);
        }
    }
    out.sort();
}

/// CPython 3.13.13 `os.mkdir(path, 0o700)`'s DACL
/// `D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;OW)` as `icacls` lists it: full control,
/// inherited by files and folders, for SYSTEM, Administrators and the owner, and no inherited
/// `(I)` ACE since the DACL is protected (R-W9-34).
const OWNER_ONLY: [&str; 3] = [
    "NT AUTHORITY\\SYSTEM:(OI)(CI)(F)",
    "BUILTIN\\Administrators:(OI)(CI)(F)",
    "OWNER RIGHTS:(OI)(CI)(F)",
];

/// The ACEs `icacls` lists for `directory`, in order.
fn aces(directory: &Path) -> Vec<String> {
    let shown = Command::new("icacls").arg(directory).output().unwrap();
    let stdout = String::from_utf8_lossy(&shown.stdout).into_owned();
    assert!(shown.status.success(), "{stdout}");
    let listed = stdout
        .strip_prefix(directory.to_str().unwrap())
        .unwrap_or_else(|| panic!("{stdout}"));
    listed
        .lines()
        .map(str::trim)
        .take_while(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

#[test]
fn owner_only_directory_has_cpythons_protected_dacl() {
    let directory = std::env::temp_dir().join(format!("pietto-winport3-{}", std::process::id()));
    pietto_winfs::mkdir_owner_only(&directory).unwrap();
    let listed = aces(&directory);
    std::fs::remove_dir(&directory).unwrap();
    assert_eq!(listed, OWNER_ONLY);
}

#[test]
fn windows_writer_holds_its_directories_and_never_replaces() {
    assert!(supported(pietto_argparse::Version::ANCHOR));
    let base = std::env::temp_dir().join(format!("pietto-winport2-{}", std::process::id()));
    std::fs::create_dir(&base).unwrap();
    let output = base.join("batch");
    let artifacts = vec![b"{\"item\":0}\n".to_vec(), b"{\"item\":1}\n".to_vec()];
    let files = layout(&artifacts);
    let tree = Tree {
        directories: &["artifacts"],
        files: &files,
        completion: ("manifest.json", MANIFEST),
    };

    // While it writes, its handles share no deletion: renaming either directory is refused.
    let refused = Cell::new(0);
    publish(&output, &tree, &|| {
        for directory in [output.clone(), output.join("artifacts")] {
            let error = pietto_winfs::rename(&directory, &base.join("moved")).unwrap_err();
            assert_eq!(errno(&error), Some(codes::EACCES), "{error}");
            refused.set(refused.get() + 1);
        }
        true
    })
    .unwrap();
    assert_eq!(refused.get(), 2);
    let mut names = Vec::new();
    listing(&output, &output, &mut names);
    assert_eq!(
        names,
        [
            "artifacts",
            "artifacts/000000.json",
            "artifacts/000001.json",
            "manifest.json"
        ]
    );
    assert_eq!(
        std::fs::read(output.join("manifest.json")).unwrap(),
        MANIFEST
    );
    assert_eq!(
        std::fs::read(output.join("artifacts/000001.json")).unwrap(),
        artifacts[1]
    );
    for directory in [output.clone(), output.join("artifacts")] {
        assert_eq!(aces(&directory), OWNER_ONLY);
    }
    // No handle is left open: the rename now succeeds.
    pietto_winfs::rename(&output, &base.join("moved")).unwrap();

    // An existing name is never replaced or entered.
    std::fs::create_dir(&output).unwrap();
    std::fs::write(output.join("keep.txt"), b"KEEP").unwrap();
    let error = publish(&output, &tree, &|| true).unwrap_err();
    assert_eq!(errno(&error), Some(codes::EEXIST), "{error}");
    assert_eq!(std::fs::read(output.join("keep.txt")).unwrap(), b"KEEP");

    // A stale input removes everything the writer made.
    let stale = base.join("stale");
    let error = publish(&stale, &tree, &|| false).unwrap_err();
    assert_eq!(error.to_string(), "project inputs changed");
    assert!(!stale.exists());

    // The renamed target of the no-replace rename stays.
    std::fs::write(base.join("a.txt"), b"A").unwrap();
    std::fs::write(base.join("b.txt"), b"B").unwrap();
    let error = pietto_winfs::rename(&base.join("a.txt"), &base.join("b.txt")).unwrap_err();
    assert_eq!(errno(&error), Some(codes::EEXIST), "{error}");
    assert_eq!(std::fs::read(base.join("b.txt")).unwrap(), b"B");

    std::fs::remove_dir_all(&base).unwrap();
}

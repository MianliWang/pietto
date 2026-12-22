//! Differential test of `_batch_output._publish_by_path` (the Windows writer) on Linux against
//! `tools/winport2/path_writer_dump.py` (`WINPORT2_PATH_WRITER_DUMP` or
//! `tests/fixtures/path_writer.json`): the POSIX stand-ins of the Python test's pin,
//! no-replace rename and checked removal, and its fault hooks, give the same outcome, the same
//! renames and the same tree. A missing dump fails the test. The test changes the working
//! directory, so it is the only test of this binary.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![cfg(target_os = "linux")]

use std::cell::RefCell;
use std::fs::File;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use pietto_cli_text::_batch_output::{_publish_by_path, Tree};
use pietto_ir::oracle_codec::{get, list, parse, s, s_ref};

const ARTIFACTS: [&[u8]; 2] = [b"{\"item\":0}\n", b"{\"item\":1}\n"];
const MANIFEST: &[u8] = b"{\"manifest\":true}\n";

/// The emission batch's layout: `artifacts/NNNNNN.json`, then `manifest.json`.
fn layout(artifacts: &[Vec<u8>]) -> Vec<(String, &[u8])> {
    (artifacts.iter().enumerate())
        .map(|(index, data)| (format!("artifacts/{index:06}.json"), data.as_slice()))
        .collect()
}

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

fn mask(name: &str) -> String {
    match name.find(".pietto-") {
        Some(at) if name[at..].len() >= 20 && name[at + 16..].starts_with(".tmp") => {
            format!("{}.pietto-*.tmp{}", &name[..at], &name[at + 20..])
        }
        _ => name.to_owned(),
    }
}

fn tree(base: &Path, at: &Path, out: &mut Vec<Vec<String>>) {
    for entry in std::fs::read_dir(at).unwrap() {
        let path = entry.unwrap().path();
        let state = std::fs::symlink_metadata(&path).unwrap();
        let relative = mask(path.strip_prefix(base).unwrap().to_str().unwrap());
        let mode = format!("{:o}", state.permissions().mode() & 0o7777);
        if state.file_type().is_symlink() {
            let target = std::fs::read_link(&path).unwrap();
            let target = target
                .strip_prefix(base)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned();
            out.push(vec![relative, "link".into(), String::new(), target]);
        } else if state.is_dir() {
            out.push(vec![relative, "dir".into(), mode, String::new()]);
            tree(base, &path, out);
        } else {
            let content = std::fs::read(&path).unwrap();
            let latin1 = content.iter().map(|&byte| char::from(byte)).collect();
            out.push(vec![relative, "file".into(), mode, latin1]);
        }
    }
}

fn substitute(path: &Path, data: &[u8]) {
    let other = path.with_file_name("other");
    std::fs::write(&other, data).unwrap();
    std::fs::rename(other, path).unwrap();
}

#[allow(clippy::too_many_lines)] // the Python test's hooks, one per fault
fn run(base: &Path, fault: &str, installed: &RefCell<Vec<String>>) -> String {
    let (home, parked, foreign) = (base.join("home"), base.join("parked"), base.join("foreign"));
    let mut output = home.join("batch");
    std::fs::create_dir(&home).unwrap();
    std::fs::create_dir(&foreign).unwrap();
    std::fs::write(foreign.join("000000.json"), b"KEEP").unwrap();
    let mut artifacts: Vec<Vec<u8>> = ARTIFACTS.iter().map(|data| data.to_vec()).collect();
    match fault {
        "exists" => {
            std::fs::create_dir(&output).unwrap();
            std::fs::write(output.join("keep.txt"), b"KEEP").unwrap();
        }
        "exists_file" => std::fs::write(&output, b"KEEP").unwrap(),
        "none" => artifacts.clear(),
        "relative" => output = PathBuf::from("home/batch"),
        "missing_parent" => output = base.join("missing").join("batch"),
        _ => {}
    }
    let output = output.as_path();

    let hooked_pin = |path: &Path| {
        if fault == "link_before_pin" && path == output {
            std::fs::remove_dir(path).unwrap();
            std::os::unix::fs::symlink(&foreign, path).unwrap();
        }
        pin(path)
    };
    let hooked_rename = |source: &Path, target: &Path| -> io::Result<()> {
        let name = target.file_name().unwrap().to_str().unwrap();
        let relative = target.strip_prefix(output).unwrap().to_str().unwrap();
        installed.borrow_mut().push(relative.to_owned());
        if matches!(
            (fault, name),
            ("artifact_exists", "000000.json") | ("manifest_exists", "manifest.json")
        ) {
            std::fs::write(target, b"KEEP").unwrap();
        }
        if matches!(
            (fault, name),
            ("artifact_swapped", "000000.json") | ("manifest_swapped", "manifest.json")
        ) {
            substitute(source, b"KEEP");
        }
        if (fault, name) == ("late_failure", "000001.json") {
            return Err(io::Error::other("later install failed"));
        }
        rename(source, target)?;
        if (fault, name) == ("replaced", "000000.json") {
            std::fs::rename(output, &parked).unwrap();
            std::fs::create_dir_all(output.join("artifacts")).unwrap();
            std::fs::write(output.join("foreign.txt"), b"KEEP").unwrap();
        }
        if (fault, name) == ("relinked", "000000.json") {
            std::fs::rename(output, &parked).unwrap();
            std::os::unix::fs::symlink(&parked, output).unwrap();
        }
        if (fault, name) == ("parent_replaced", "000000.json") {
            std::fs::rename(&home, &parked).unwrap();
            std::fs::create_dir(&home).unwrap();
            std::fs::rename(parked.join("batch"), output).unwrap();
        }
        Ok(())
    };
    let inputs_current = || {
        if fault == "artifact_changed" || fault == "manifest_changed" {
            let path = if fault == "artifact_changed" {
                output.join("artifacts/000000.json")
            } else {
                std::fs::read_dir(output)
                    .unwrap()
                    .map(|entry| entry.unwrap().path())
                    // The name alone: a directory above can hold `.pietto-` too.
                    .find(|path| {
                        let name = path.file_name().unwrap().to_str().unwrap();
                        mask(name).ends_with(".pietto-*.tmp")
                    })
                    .unwrap()
            };
            let state = std::fs::metadata(&path).unwrap();
            std::fs::write(&path, vec![b'X'; usize::try_from(state.len()).unwrap()]).unwrap();
            let times = std::fs::FileTimes::new()
                .set_accessed(state.accessed().unwrap())
                .set_modified(state.modified().unwrap());
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_times(times)
                .unwrap();
        }
        if fault == "foreign_hardlink" {
            std::fs::hard_link(
                output.join("artifacts/000000.json"),
                base.join("linked.json"),
            )
            .unwrap();
        }
        !matches!(fault, "inputs_changed" | "cleanup_replaced")
    };
    let hooked_remove = |path: &Path, identity: (u64, u128)| {
        if fault == "cleanup_replaced" && path == output {
            std::fs::rename(output, &parked).unwrap();
            std::fs::create_dir(output).unwrap();
        }
        remove(path, identity)
    };

    let files = layout(&artifacts);
    let tree = Tree {
        directories: &["artifacts"],
        files: &files,
        completion: ("manifest.json", MANIFEST),
    };
    match _publish_by_path(
        output,
        &tree,
        &inputs_current,
        &hooked_pin,
        &hooked_rename,
        &hooked_remove,
    ) {
        Ok(()) => "ok".to_owned(),
        Err(error) => match error.raw_os_error() {
            Some(errno) => format!("errno {errno}"),
            None => format!("OSError: {error}"),
        },
    }
}

#[test]
fn path_writer_matches_the_oracle() {
    let dump = std::env::var_os("WINPORT2_PATH_WRITER_DUMP").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/path_writer.json"),
        PathBuf::from,
    );
    let document = parse(&std::fs::read_to_string(dump).unwrap());
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("winport2-pw-rs-{}", std::process::id()));
    std::fs::create_dir(&scratch).unwrap();
    let scratch = scratch.canonicalize().unwrap();
    let mut mismatches = Vec::new();
    let records = list(get(&document, "records"), Clone::clone);
    for record in &records {
        let name = s_ref(get(record, "name"));
        let base = scratch.join(name);
        std::fs::create_dir(&base).unwrap();
        std::env::set_current_dir(&base).unwrap();
        let installed = RefCell::new(Vec::new());
        let outcome = run(&base, name, &installed);
        let mut actual = Vec::new();
        tree(&base, &base, &mut actual);
        actual.sort();
        let expected = list(get(record, "tree"), |row| list(row, s));
        let wanted = s(get(record, "outcome"));
        let wanted_installed = list(get(record, "installed"), s);
        if outcome != wanted || actual != expected || *installed.borrow() != wanted_installed {
            mismatches.push(format!(
                "{name}: oracle {wanted} {wanted_installed:?} {expected:?}\n rust {outcome} {:?} {actual:?}",
                installed.borrow()
            ));
        }
    }
    std::env::set_current_dir(env!("CARGO_MANIFEST_DIR")).unwrap();
    let _ = std::fs::remove_dir_all(&scratch);
    eprintln!(
        "path_writer: {} scenarios, {} mismatches",
        records.len(),
        mismatches.len()
    );
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

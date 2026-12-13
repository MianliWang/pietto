//! Differential test of `_batch_output.publish` against `tools/clitext/batch_output_dump.py`
//! (`CLITEXT_BATCH_OUTPUT_DUMP` or `tests/fixtures/batch_output.json`): the same scenarios
//! give the same outcome and the same tree (names, kinds, modes, contents). The fixture came
//! from a Linux host with umask 022 on ext4; a missing dump fails the test. The test changes the
//! working directory, so it is the only test of this binary.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![cfg(target_os = "linux")]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use pietto_cli_text::_batch_output::{Tree, is_unsupported_platform, publish, supported};
use pietto_ir::oracle_codec::{b, get, list, parse, s, s_ref};
use sha2::{Digest, Sha256};

const MANIFEST: &[u8] = b"{\"manifest\": true}\n";

/// The emission batch's layout: `artifacts/NNNNNN.json`, then `manifest.json`.
fn layout(artifacts: &[Vec<u8>]) -> Vec<(String, &[u8])> {
    (artifacts.iter().enumerate())
        .map(|(index, data)| (format!("artifacts/{index:06}.json"), data.as_slice()))
        .collect()
}

fn artifacts() -> Vec<Vec<u8>> {
    vec![
        b"{\"a\": 1}\n".to_vec(),
        Vec::new(),
        "caf\u{e9}\n".repeat(5000).into_bytes(),
    ]
}

fn tree(root: &Path, at: &Path, out: &mut Vec<Vec<String>>) {
    let mut entries: Vec<_> = std::fs::read_dir(at)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        let state = std::fs::symlink_metadata(&path).unwrap();
        let relative = path
            .strip_prefix(root)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let mode = format!("{:o}", state.permissions().mode() & 0o7777);
        if state.is_dir() {
            out.push(vec![relative, "dir".into(), mode, String::new()]);
            tree(root, &path, out);
        } else {
            let digest = Sha256::digest(std::fs::read(&path).unwrap());
            let hex = digest.iter().map(|byte| format!("{byte:02x}")).collect();
            out.push(vec![relative, "file".into(), mode, hex]);
        }
    }
}

fn run(name: &str) -> String {
    let mut output = PathBuf::from("out");
    let mut artifacts = artifacts();
    let mut current: fn() -> bool = || true;
    match name {
        "none" => artifacts.clear(),
        "stale" => current = || false,
        "exists-dir" => std::fs::create_dir(&output).unwrap(),
        "exists-file" => std::fs::write(&output, b"x").unwrap(),
        "no-parent" => output = Path::new("missing").join("out"),
        "nested" => {
            std::fs::create_dir("sub").unwrap();
            output = Path::new("sub").join("out");
        }
        _ => {}
    }
    if name != "relative" {
        output = std::env::current_dir().unwrap().join(output);
    }
    let files = layout(&artifacts);
    let tree = Tree {
        directories: &["artifacts"],
        files: &files,
        completion: ("manifest.json", MANIFEST),
    };
    match publish(&output, &tree, &current) {
        Ok(()) => "ok".to_owned(),
        Err(error) if is_unsupported_platform(&error) => format!("UnsupportedPlatform: {error}"),
        Err(error) => match error.raw_os_error() {
            Some(errno) => format!("errno {errno}"),
            None => format!("OSError: {error}"),
        },
    }
}

#[test]
fn publish_matches_the_oracle() {
    let dump = std::env::var_os("CLITEXT_BATCH_OUTPUT_DUMP").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/batch_output.json"),
        PathBuf::from,
    );
    let document = parse(&std::fs::read_to_string(dump).unwrap());
    assert_eq!(
        supported(pietto_argparse::Version::ANCHOR),
        b(get(&document, "supported"))
    );
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("clitext-bo-rs-{}", std::process::id()));
    std::fs::create_dir(&scratch).unwrap();
    let scratch = scratch.canonicalize().unwrap();
    let mut mismatches = Vec::new();
    let records = list(get(&document, "records"), Clone::clone);
    for record in &records {
        let name = s_ref(get(record, "name"));
        let base = scratch.join(name);
        std::fs::create_dir(&base).unwrap();
        std::env::set_current_dir(&base).unwrap();
        let outcome = run(name);
        let mut actual = Vec::new();
        tree(&base, &base, &mut actual);
        actual.sort();
        let expected = list(get(record, "tree"), |row| list(row, s));
        let wanted = s(get(record, "outcome"));
        if outcome != wanted || actual != expected {
            mismatches.push(format!(
                "{name}: oracle {wanted} {expected:?}\n rust {outcome} {actual:?}"
            ));
        }
    }
    std::env::set_current_dir(env!("CARGO_MANIFEST_DIR")).unwrap();
    let _ = std::fs::remove_dir_all(&scratch);
    eprintln!(
        "batch_output: {} scenarios, {} mismatches",
        records.len(),
        mismatches.len()
    );
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

//! The explicit depth bounds that stand in for Python's `except RecursionError`
//! (blueprint 3.5), each at its boundary as the `pietto` bin runs it: the last
//! accepted depth and one past it. The oracle's own bounds were measured on
//! CPython 3.13.13 with `stage2/prep/depthfix/threshold.py`; the fixture is the
//! harvested project of `test_the_recursion_limit_blocks_emission_with_one_diagnostic`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};

use pietto_cli_core::cli::{capture, main, on_command_stack};
use pyvalue::PyStr;

const HEAD: &str = include_str!("fixtures/depth/head.pietto");
const CONFIG: &str = include_str!("fixtures/depth/pietto.toml");
const CONTRACT: &str = include_str!("fixtures/depth/contract.json");

/// A fresh directory holding `main.pietto`, and with `project` the project's config and contract.
fn scratch(name: &str, source: &str, project: bool) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("depth")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let files = [
        ("main.pietto", source),
        ("pietto.toml", CONFIG),
        ("contract.json", CONTRACT),
    ];
    for (file, text) in &files[..if project { 3 } else { 1 }] {
        std::fs::write(dir.join(file), text).expect("a fixture file");
    }
    dir
}

/// The command's exit code and whether it refuses with PIE-S2006, the same from the bin and
/// from the seam the native extension calls (`on_command_stack` around `capture`) on a caller
/// thread of 1 MiB, a Windows main thread's stack.
fn outcome(dir: &Path, args: &[&str]) -> (Option<i32>, bool) {
    let out = Command::new(env!("CARGO_BIN_EXE_pietto"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("pietto runs");
    let refused = |stdout: &[u8], stderr: &[u8]| {
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(stdout),
            String::from_utf8_lossy(stderr)
        );
        text.contains("PIE-S2006")
    };
    let bin = (out.status.code(), refused(&out.stdout, &out.stderr));
    // The seam resolves paths against the process's directory: one in-process run at a time.
    static CWD: Mutex<()> = Mutex::new(());
    let _cwd = CWD.lock().unwrap_or_else(PoisonError::into_inner);
    std::env::set_current_dir(dir).expect("the scratch directory");
    let argv: Vec<PyStr> = args.iter().map(|arg| PyStr::from(*arg)).collect();
    let (code, stdout, stderr) = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| on_command_stack(|| capture(|| main(Some(argv)))))
        .expect("a 1 MiB thread")
        .join()
        .expect("no panic");
    let seam = (i32::try_from(code).ok(), refused(&stdout, &stderr));
    assert_eq!(seam, bin, "{args:?} in process");
    bin
}

/// A table whose WHERE has `conjuncts` comparisons: `conjuncts + 1` expression levels.
fn deep_where(conjuncts: usize) -> String {
    let condition = vec!["id == 1"; conjuncts].join(" and ");
    format!("{HEAD}table result:\n    from rows\n    where {condition}\n    select:\n        id\n")
}

#[test]
fn an_alias_chain_is_refused_once_it_needs_more_than_988_frames() {
    for (links, expected) in [(987, false), (988, true)] {
        let mut source: String = (0..links)
            .map(|index| format!("type Alias{index} = Alias{}\n", index + 1))
            .collect();
        source.push_str(&format!("type Alias{links} = Int\n"));
        let dir = scratch(&format!("alias-{links}"), &source, false);
        for args in [
            &["check", "--format", "json", "main.pietto"][..],
            &[
                "emit-sql",
                "--dialect",
                "postgres",
                "--format",
                "json",
                "main.pietto",
            ],
        ] {
            let code = i32::from(expected);
            assert_eq!(
                outcome(&dir, args),
                (Some(code), expected),
                "{links} links, {args:?}"
            );
        }
    }
}

#[test]
fn a_project_expression_is_refused_past_490_levels() {
    // Past the single-file bound of 450; the oracle refuses past 492 here, so 491 and 492 are R-CPY.
    for (conjuncts, expected) in [(489, false), (490, true)] {
        let dir = scratch(
            &format!("project-{conjuncts}"),
            &deep_where(conjuncts),
            true,
        );
        for args in [
            &["check", "--project", ".", "--format", "json"][..],
            &["explain", "--project", ".", "--format", "json"],
        ] {
            let code = i32::from(expected);
            assert_eq!(
                outcome(&dir, args),
                (Some(code), expected),
                "{conjuncts}, {args:?}"
            );
        }
    }
}

#[test]
fn a_postgres_emission_is_refused_past_the_realization_bound() {
    for (conjuncts, expected) in [(325, false), (326, true)] {
        let dir = scratch(&format!("emit-{conjuncts}"), &deep_where(conjuncts), true);
        let args = [
            "emit-sql",
            "--project",
            ".",
            "--module",
            "main.pietto",
            "--kind",
            "table",
            "--name",
            "result",
            "--dialect",
            "postgres",
            "--emission-contract",
            "contract.json",
            "--format",
            "json",
        ];
        // The fixture's contract declares no identifier case: PIE-B1004 blocks either way.
        assert_eq!(outcome(&dir, &args), (Some(1), expected), "{conjuncts}");
    }
}

/// The deepest job-store input a native seam reads (lead ruling R-W9-44): a chunk descriptor
/// (up to 2 MiB) nested to json's bound, 9998 arrays, which the oracle refuses CHUNK_FORMAT.
/// Dropping the parsed value recurses past a 1 MiB stack in a debug build; on the command
/// stack, as the saved and workspace seams run, a 1 MiB caller gets the refusal.
#[cfg(unix)]
#[test]
fn a_chunk_descriptor_at_the_json_bound_is_refused_for_a_1_mib_caller() {
    use pietto_jobs::_project::project_job_chunks::{MAGIC, decode_chunk};
    let descriptor = format!("{}{}", "[".repeat(9998), "]".repeat(9998)).into_bytes();
    let mut data = MAGIC.to_vec();
    data.extend_from_slice(&(descriptor.len() as u64).to_be_bytes());
    data.extend_from_slice(&0u64.to_be_bytes()); // no frame
    data.extend_from_slice(&pyvalue::hashlib::sha256_digest(&descriptor));
    data.extend_from_slice(&descriptor);
    let refused = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || on_command_stack(|| decode_chunk(&data).err().map(|e| format!("{e:?}"))))
        .expect("a 1 MiB thread")
        .join()
        .expect("no panic");
    assert_eq!(
        refused.as_deref(),
        Some(r#"Store(JobStoreError("CHUNK_FORMAT"))"#)
    );
}

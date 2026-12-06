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
fn a_relation_chain_is_refused_past_the_schema_frames() {
    // A `from` chain holds 2 Python frames a relation, a JOIN chain 6 (MAX_RELATION_SCHEMA_FRAMES).
    let chain = |relations: usize, joined: bool| {
        let mut source =
            format!("{HEAD}source other: Row = postgres.table(\"opaque.other.not.sql\")\n");
        for index in 0..relations {
            let next = index + 1;
            let join = format!("    inner join other on t{next}.id == other.id\n");
            let (join, item) = if joined {
                (join.as_str(), format!("id = t{next}.id"))
            } else {
                ("", "id".to_owned())
            };
            source.push_str(&format!(
                "table t{index}:\n    from t{next}\n{join}    select:\n        {item}\n"
            ));
        }
        source + &format!("table t{relations}:\n    from rows\n    select:\n        id\n")
    };
    for (relations, joined, expected) in [
        (491, false, false),
        (492, false, true),
        (163, true, false),
        (164, true, true),
    ] {
        let dir = scratch(
            &format!("relations-{relations}"),
            &chain(relations, joined),
            false,
        );
        let outcome = outcome(&dir, &["check", "--format", "json", "main.pietto"]);
        assert_eq!(outcome, (Some(1), expected), "{relations} relations");
    }
}

#[test]
fn a_project_relation_chain_is_refused_past_the_visit_frames() {
    // MAX_LOCAL_RELATION_VISITS (schema_version = 2), MAX_RELATION_DEPENDENCY_VISITS (1).
    for (schema, links, expected) in [
        ("2", 977, false),
        ("2", 978, true),
        ("1", 988, false),
        ("1", 989, true),
    ] {
        let mut source = HEAD.to_owned();
        for index in 0..links {
            source.push_str(&format!(
                "table t{index}:\n    from t{}\n    select:\n        id\n",
                index + 1
            ));
        }
        source.push_str(&format!(
            "table t{links}:\n    from rows\n    select:\n        id\n"
        ));
        let dir = scratch(&format!("project{schema}-relations-{links}"), &source, true);
        std::fs::write(
            dir.join("pietto.toml"),
            CONFIG.replace("= 2", &format!("= {schema}")),
        )
        .expect("a config");
        let outcome = outcome(&dir, &["check", "--project", ".", "--format", "json"]);
        assert_eq!(
            outcome,
            (Some(i32::from(expected)), expected),
            "{links} links, schema_version {schema}"
        );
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

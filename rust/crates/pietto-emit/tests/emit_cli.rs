//! `_project.project_sql_emission_cli.run_project_emit_sql` against the oracle: the argument
//! lists of `tools/emit3/dump_emit_cli.py` (oracle 191f0eed, COLUMNS=80) and their exit code,
//! stdout, stderr and `written`. `PIETTO_EMIT_CLI=<file>` runs another dump.
//!
//! The dump is the Linux answer. Off Linux (macOS, other Unix) `_batch_output.supported()` is
//! False, so every case that reaches `_validate_batch_output` is refused there first with
//! `batch_output_platform`: those cases expect the record of the same argv in the sidecar
//! `<dump>.unsupported.jsonl` (`tools/platfix/dump_emit_cli_unsupported.py`, the same oracle
//! with `supported()` answering False). Linux compares both answers, the second with
//! `forge_hooks::UNSUPPORTED`, so a case that lacks its record there fails before macOS runs it.
//!
//! A case whose Rust path reaches a `todo!()` (the project chain, or `_escape`'s
//! `escape_unicode_controls` of lane clitext) is counted as pending, never as equal.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![cfg(unix)] // the oracle fixtures are Linux layouts with symbolic links

use std::path::PathBuf;

use pietto_cli_text::forge_hooks::UNSUPPORTED;
use pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql_at;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .expect(name)
        .1
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

/// The fixture `dump_emit_cli.py` lays out in its working directory.
fn layout(root: &std::path::Path) {
    std::fs::create_dir_all(root.join("dir")).expect("dir");
    std::fs::write(root.join("file.txt"), "x").expect("file.txt");
    std::fs::write(root.join("notdir"), "x").expect("notdir");
    std::os::unix::fs::symlink("file.txt", root.join("link")).expect("link");
    std::os::unix::fs::symlink("missing", root.join("dangling")).expect("dangling");
}

#[test]
fn emit_cli_matches_the_oracle() {
    let path = std::env::var("PIETTO_EMIT_CLI").map_or_else(
        |_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/emit_cli.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(&path).expect("fixture");
    let sidecar =
        std::fs::read_to_string(path.with_extension("unsupported.jsonl")).unwrap_or_default();
    let mut elsewhere = std::collections::BTreeMap::new();
    for line in sidecar.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let Value::Array(argv) = get(&record, "argv") else {
            panic!("argv")
        };
        elsewhere.insert(argv.iter().map(s).collect::<Vec<_>>(), record);
    }
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("emit_cli");
    let _ = std::fs::remove_dir_all(&root);
    layout(&root);
    std::env::set_current_dir(&root).expect("cwd");
    // Where each pending case stops: the panic's location, by the silent hook.
    static SITE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    std::panic::set_hook(Box::new(|info| {
        if let Some(at) = info.location() {
            *SITE.lock().expect("site") = format!("{}:{}", at.file(), at.line());
        }
    }));
    let mut sites: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let (mut equal, mut pending, mut failures) = (0, 0, Vec::new());
    let linux = data.lines().filter(|_| cfg!(target_os = "linux"));
    let cases = linux.map(|line| (line, false));
    for (line, unsupported) in cases.chain(data.lines().map(|line| (line, true))) {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let Value::Array(argv) = get(&record, "argv") else {
            panic!("argv")
        };
        let argv: Vec<String> = argv.iter().map(s).collect();
        let other = elsewhere.get(&argv).filter(|_| unsupported);
        let record = other.unwrap_or(&record);
        UNSUPPORTED.set(unsupported);
        let found = match std::panic::catch_unwind(|| {
            run_project_emit_sql_at(
                &argv.iter().map(pyvalue::PyStr::from).collect::<Vec<_>>(),
                80,
                pietto_argparse::Version::ANCHOR,
            )
            .expect("no UnicodeEncodeError")
        }) {
            Ok(found) => found,
            Err(payload) => {
                let message = payload
                    .downcast_ref::<&str>()
                    .map(|m| (*m).to_owned())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_default();
                if message.starts_with("not yet implemented") {
                    pending += 1;
                    *sites.entry(SITE.lock().expect("site").clone()).or_default() += 1;
                } else {
                    failures.push(format!("{argv:?}: panic {message}"));
                }
                continue;
            }
        };
        let Value::Int(exit) = get(record, "exit") else {
            panic!("exit")
        };
        let expected = (
            exit.decimal_unlimited().parse::<i64>().expect("exit"),
            s(get(record, "stdout")),
            s(get(record, "stderr")),
            matches!(get(record, "written"), Value::Bool(true)),
        );
        let actual = (
            found.exit_code,
            String::from_utf8(found.stdout.clone()).expect("UTF-8 stdout"),
            found.stderr.as_str().unwrap().to_owned(),
            found.written,
        );
        let refused = format!("{}{}", actual.1, actual.2).contains("batch_output_platform");
        if refused && other.is_none() {
            failures.push(format!("{argv:?}: no record in the sidecar"));
        } else if actual == expected {
            equal += 1;
        } else if failures.len() < 20 {
            failures.push(format!("{argv:?}:\n  want {expected:?}\n  got  {actual:?}"));
        } else {
            failures.push(String::new());
        }
    }
    UNSUPPORTED.set(false);
    let _ = std::panic::take_hook();
    eprintln!(
        "emit_cli: {equal} equal, {pending} pending, {} different",
        failures.len()
    );
    for (site, count) in &sites {
        eprintln!("  pending at {site}: {count}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(equal > 0);
}

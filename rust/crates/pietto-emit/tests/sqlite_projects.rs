//! The SQLite project adapter end to end against the oracle: every `run_project_emit_sql`
//! call of the oracle's SQLite emission tests (`tools/emit3/run_sqlite_capture.py`, oracle
//! 191f0eed), replayed over its project files. `PIETTO_SQLITE_PROJECTS=<file>` runs another
//! capture (the full one has 144 calls: 40 VERIFIED, 100 BLOCKED, 2 INPUT_REJECTED, 2 text).
//!
//! A call whose Rust path reaches a `todo!()` (the project chain) is counted as pending,
//! never as equal.
//!
//! The same replay runs `project_witnesses.jsonl` (`PIETTO_PROJECT_WITNESSES=<file>`): hand-made
//! PostgreSQL and MySQL projects for paths no corpus cell reached, recorded from the 0.2.3 oracle
//! by `stage2/prep/mutgap-core/dump_project_witnesses.py` (lane mutgap-core); none may be pending.
//! Its 8th record, made by the same script, is an aggregate over a predicate of an unknown
//! relation, whose completion raised `ValueError` in 0.2.3 (INPUT_REJECTED `emission_selector`):
//! a known difference, whose `native` outcome, PIE-S2301, recorded on 0.2.3 with the native
//! typing applied, is the one compared. A record's `native` object always holds such a reviewed
//! difference. The records after it name the `patch`, a step of the CLI that Python's test
//! replaces with one raising `ValueError`; they were recorded on 0.2.3 with that step so
//! replaced, and here the step's forge seam panics.

use std::path::{Path, PathBuf};

use pietto_emit::_project::forge_hooks::patch;
use pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql_at;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn find<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|(_, value)| value)
}

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    find(value, name).expect(name)
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

#[test]
fn sqlite_projects_match_the_oracle() {
    replay("PIETTO_SQLITE_PROJECTS", "sqlite_projects");
}

#[test]
fn project_witnesses_match_the_oracle() {
    assert_eq!(replay("PIETTO_PROJECT_WITNESSES", "project_witnesses"), 0);
}

/// A semantic completion that raises `ValueError` or `TypeError` (Python's
/// `monkeypatch.setattr`; the witness with a `native` outcome was the one input that raised, and
/// the native completion types it) is 0.2.3's INPUT_REJECTED `emission_selector`, as that
/// witness's recorded 0.2.3 answer, not a panic: the first witness's project.
#[test]
fn a_completion_that_raises_is_rejected() {
    use pietto_project_core::_project::forge_hooks::patch;
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/project_witnesses.jsonl");
    let data = std::fs::read_to_string(path).expect("fixture");
    let records: Vec<Value> = (data.lines())
        .map(|line| loads(&PyStr::from(line), &mut Hooks::default()).expect("record"))
        .collect();
    let known = (records.iter())
        .find(|record| find(record, "native").is_some())
        .expect("the witness with a native outcome");
    let rejected = (2, s(get(known, "stdout")), s(get(known, "stderr")));
    assert!(rejected.1.contains("\"emission_selector\""));
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("raising_completion");
    let _ = std::fs::remove_dir_all(&root);
    let argv = materialize(&records[0], &root);
    let raisers: [fn(); 2] = [
        || panic!("ValueError: forged"),
        || panic!("TypeError: forged"),
    ];
    for raising in raisers {
        let _patched = patch(
            "project_completed_semantics.build_project_completed_semantic_result",
            raising,
        );
        let found = run_project_emit_sql_at(
            &argv.iter().map(PyStr::from).collect::<Vec<_>>(),
            80,
            pietto_argparse::Version::ANCHOR,
        )
        .expect("no UnicodeEncodeError");
        let stdout = String::from_utf8(found.stdout.clone()).expect("UTF-8 stdout");
        let stderr = found.stderr.as_str().expect("UTF-8").to_owned();
        assert_eq!((found.exit_code, stdout, stderr), rejected);
    }
}

/// Writes `record`'s files under `root`; its argv, the root in place of `@ROOT@`.
fn materialize(record: &Value, root: &Path) -> Vec<String> {
    let Value::Object(files) = get(record, "files") else {
        panic!("files")
    };
    for (name, text) in files {
        let Key::Str(name) = name else { panic!("name") };
        let file = root.join(name.as_str().expect("UTF-8"));
        std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
        std::fs::write(&file, s(text)).expect("file");
    }
    let at = root.to_str().expect("UTF-8 root");
    let Value::Array(argv) = get(record, "argv") else {
        panic!("argv")
    };
    argv.iter().map(|a| s(a).replace("@ROOT@", at)).collect()
}

/// Replays one capture (`var`, else `tests/fixtures/<fixture>.jsonl`); returns the pending count.
fn replay(var: &str, fixture: &str) -> usize {
    let path = std::env::var(var).map_or_else(
        |_| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join(format!("tests/fixtures/{fixture}.jsonl"))
        },
        PathBuf::from,
    );
    let data = std::fs::read_to_string(&path).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(fixture);
    let _ = std::fs::remove_dir_all(&base);
    // Where each pending case stops: the panic's location, by the silent hook.
    static SITE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let hook = crate::thread_hook::thread_panic_hook(|info| {
        if let Some(at) = info.location() {
            *SITE.lock().expect("site") = format!("{}:{}", at.file(), at.line());
        }
    });
    let mut sites: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let (mut equal, mut known, mut pending, mut failures) = (0, 0, 0, Vec::new());
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let root = base.join(number.to_string());
        let argv = materialize(&record, &root);
        let at = root.to_str().expect("UTF-8 root");
        let Value::Object(fields) = &record else {
            panic!("record")
        };
        let _patch = fields
            .iter()
            .find(|(key, _)| *key == Key::Str(PyStr::from("patch")))
            .map(|(_, name)| {
                let name: &'static str = format!("cli.{}", s(name)).leak();
                patch(name, (|| panic!("ValueError: forged")) as fn())
            });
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
                let message = (payload.downcast_ref::<&str>().map(|m| (*m).to_owned()))
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_default();
                if message.starts_with("not yet implemented") {
                    pending += 1;
                    *sites.entry(SITE.lock().expect("site").clone()).or_default() += 1;
                } else {
                    failures.push(format!("#{number} {argv:?}: panic {message}"));
                }
                continue;
            }
        };
        // A reviewed known difference compares its native outcome.
        let outcome = find(&record, "native")
            .inspect(|_| known += 1)
            .unwrap_or(&record);
        let Value::Int(exit) = get(outcome, "exit") else {
            panic!("exit")
        };
        let expected = (
            exit.decimal_unlimited().parse::<i64>().expect("exit"),
            s(get(outcome, "stdout")),
            s(get(outcome, "stderr")),
            matches!(get(outcome, "written"), Value::Bool(true)),
        );
        let actual = (
            found.exit_code,
            String::from_utf8(found.stdout.clone())
                .expect("UTF-8 stdout")
                .replace(at, "@ROOT@"),
            found.stderr.as_str().unwrap().replace(at, "@ROOT@"),
            found.written,
        );
        if actual == expected {
            equal += 1;
        } else {
            failures.push(format!(
                "#{number} {argv:?}:\n  want {expected:?}\n  got  {actual:?}"
            ));
        }
    }
    drop(hook);
    eprintln!(
        "{fixture}: {equal} equal ({known} as known differences), {pending} pending, {} different",
        failures.len()
    );
    for (site, count) in &sites {
        eprintln!("  pending at {site}: {count}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    pending
}

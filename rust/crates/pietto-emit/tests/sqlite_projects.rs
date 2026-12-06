//! The SQLite project adapter end to end against the oracle: every `run_project_emit_sql`
//! call of the oracle's SQLite emission tests (`tools/emit3/run_sqlite_capture.py`, oracle
//! 191f0eed), replayed over its project files. `PIETTO_SQLITE_PROJECTS=<file>` runs another
//! capture (the full one has 144 calls: 40 VERIFIED, 100 BLOCKED, 2 INPUT_REJECTED, 2 text).
//!
//! A call whose Rust path reaches a `todo!()` (the project chain) is counted as pending,
//! never as equal.

use std::path::PathBuf;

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

#[test]
fn sqlite_projects_match_the_oracle() {
    let path = std::env::var("PIETTO_SQLITE_PROJECTS").map_or_else(
        |_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sqlite_projects.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(&path).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sqlite_projects");
    let _ = std::fs::remove_dir_all(&base);
    // Where each pending case stops: the panic's location, by the silent hook.
    static SITE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    std::panic::set_hook(Box::new(|info| {
        if let Some(at) = info.location() {
            *SITE.lock().expect("site") = format!("{}:{}", at.file(), at.line());
        }
    }));
    let mut sites: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let (mut equal, mut pending, mut failures) = (0, 0, Vec::new());
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let root = base.join(number.to_string());
        let Value::Object(files) = get(&record, "files") else {
            panic!("files")
        };
        for (name, text) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, s(text)).expect("file");
        }
        let at = root.to_str().expect("UTF-8 root");
        let Value::Array(argv) = get(&record, "argv") else {
            panic!("argv")
        };
        let argv: Vec<String> = argv.iter().map(|a| s(a).replace("@ROOT@", at)).collect();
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
                    failures.push(format!("{argv:?}: panic {message}"));
                }
                continue;
            }
        };
        let Value::Int(exit) = get(&record, "exit") else {
            panic!("exit")
        };
        let expected = (
            exit.decimal_unlimited().parse::<i64>().expect("exit"),
            s(get(&record, "stdout")),
            s(get(&record, "stderr")),
            matches!(get(&record, "written"), Value::Bool(true)),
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
            failures.push(format!("{argv:?}:\n  want {expected:?}\n  got  {actual:?}"));
        }
    }
    let _ = std::panic::take_hook();
    eprintln!(
        "sqlite_projects: {equal} equal, {pending} pending, {} different",
        failures.len()
    );
    for (site, count) in &sites {
        eprintln!("  pending at {site}: {count}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

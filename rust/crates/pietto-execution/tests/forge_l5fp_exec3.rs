//! Forged-input ports of lane l5fp-exec3 whose refusal `pietto.execution`'s public surface owns
//! (L5-FORGE-INDEX §4): one submodule per Python test file of the base tree `c32efdd`; each
//! test's first doc line names its Python function. The project inputs are pietto-exec's recorded
//! `tests/fixtures/forge_l5fp_exec3.json` (`stage2/prep/l5fp-exec3/dump_fixtures.py`).
#![cfg(unix)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_execution::execution::_errors::RequestRejected;
use pietto_execution::execution::_query::CompiledQuery;
use pietto_execution::py::{Instance, Value};
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pyvalue::PyStr;

#[path = "forge_l5fp_exec3/test_execution_api_duckdb_arrow.rs"]
mod test_execution_api_duckdb_arrow;
#[path = "forge_l5fp_exec3/test_execution_api_mysql_rows.rs"]
mod test_execution_api_mysql_rows;
#[path = "forge_l5fp_exec3/test_execution_api_postgres_rows.rs"]
mod test_execution_api_postgres_rows;
#[path = "forge_l5fp_exec3/test_execution_api_results.rs"]
mod test_execution_api_results;
#[path = "forge_l5fp_exec3/test_execution_nested_relations.rs"]
mod test_execution_nested_relations;

/// A Python `str`.
fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

fn int(value: i64) -> Value {
    Value::Int(value.into())
}

/// The schema versions and a code identity of the right shape (a live template needs both).
fn supported() -> Vec<CompiledValue> {
    (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect()
}

/// One recorded input: its files and contract.
struct Dumped {
    files: Vec<(String, String)>,
    contract: String,
}

fn dumped(key: &str) -> Dumped {
    use pyvalue::json::{Key, Value as J};
    static ALL: std::sync::OnceLock<J> = std::sync::OnceLock::new();
    let all = ALL.get_or_init(|| {
        let text = include_str!("../../pietto-exec/tests/fixtures/forge_l5fp_exec3.json");
        pyvalue::json_read::loads(&PyStr::from(text), &mut Default::default()).expect("JSON")
    });
    let get = |value: &J, name: &str| -> J {
        let J::Object(pairs) = value else {
            panic!("not an object")
        };
        (pairs.iter())
            .find(|(k, _)| *k == Key::Str(PyStr::from(name)))
            .unwrap_or_else(|| panic!("no {name}"))
            .1
            .clone()
    };
    let text = |value: J| match value {
        J::Str(t) => t.as_str().expect("UTF-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    };
    let item = get(all, key);
    let J::Object(files) = get(&item, "files") else {
        panic!("files")
    };
    Dumped {
        files: (files.into_iter())
            .map(|(k, v)| {
                let Key::Str(k) = k else { panic!("name") };
                (k.as_str().expect("UTF-8").to_owned(), text(v))
            })
            .collect(),
        contract: text(get(&item, "contract")),
    }
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// The recorded input written as a project (`pietto.toml`, its files, `contract.json`) in a
/// directory unique per call and process.
fn project(key: &str) -> PathBuf {
    let item = dumped(key);
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge_l5fp_exec3-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).expect("project dir");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("pietto.toml");
    for (name, text) in &item.files {
        std::fs::write(root.join(name), text).expect("source");
    }
    std::fs::write(root.join("contract.json"), &item.contract).expect("contract");
    root
}

/// `execution.compile_query(root, module="main.pietto", kind=, name=, dialect=,
/// emission_contract="contract.json")`.
fn compile(root: &std::path::Path, kind: &str, name: &str, dialect: &str) -> Arc<CompiledQuery> {
    pietto_execution::execution::_query::compile_query(
        &s(root.to_str().expect("UTF-8")),
        &s("main.pietto"),
        &s(kind),
        &s(name),
        &s(dialect),
        &s("contract.json"),
        &s("preserve"),
        &supported(),
    )
    .unwrap_or_else(|_| panic!("{name}: compile_query"))
}

/// `(code, detail)` of a refusal.
fn refusal<T>(result: Result<T, RequestRejected>) -> (String, Option<String>, RequestRejected) {
    match result {
        Ok(_) => panic!("not refused"),
        Err(rejected) => (
            rejected.failure.code.clone(),
            rejected.failure.detail.clone(),
            rejected,
        ),
    }
}

fn object(instance: Instance) -> Value {
    Value::Object(instance)
}

/// Marks a child run of this binary (its value says which case the child runs).
const CHILD: &str = "PIETTO_FORGE_CHILD";

/// Runs the test at `path` in a child process whose environment is only `CHILD=case` and `envs`
/// (the environment is process-wide: an ambient variable must not leak into other tests).
fn child(path: &str, case: &str, envs: &[(&str, &str)]) -> std::process::Output {
    let mut command = std::process::Command::new(std::env::current_exe().expect("test binary"));
    command
        .env_clear()
        .env(CHILD, case)
        // An ignored parent (run with `--ignored`) runs its child too.
        .args([
            "--exact",
            "--include-ignored",
            "--nocapture",
            "--test-threads=1",
            // The path from the binary's root (`tests/main.rs` mounts this module).
            &format!("forge_l5fp_exec3::{path}"),
        ]);
    for (name, value) in envs {
        command.env(name, value);
    }
    command.output().expect("child process")
}

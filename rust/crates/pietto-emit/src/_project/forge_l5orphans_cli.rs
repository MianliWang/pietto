//! L5 orphan ports (lane l5orphans, SW-27): the 8 rows of
//! `tests/test_sql_query_parameters.py::test_a_typed_mysql_projection_chain_reaches_no_stage_of_an_emitted_query`
//! whose stage Python reaches only by patching a private name (`MAX_BATCH_BYTES`,
//! `_validate_output`, `os.geteuid`, `os.replace` and `Path.unlink`, `_protected_current`,
//! `_batch_output._anonymous`); the file keeps its other rows over the wheel. A MySQL projection
//! chain that declares a type outside the target (a Decimal of scale 31) reaches no stage after
//! emission that only a VERIFIED document reaches, and reports what the same header over a WHERE reports; the batch's output limit
//! counts the chain's document. The project is `typed_case(tmp_path / name, "mysql", body,
//! build=False)`: `tests/fixtures/l5orphans_typed_mysql_contract.json` is the contract that
//! helper writes (0.2.3 oracle, 2026-12-07).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

use super::forge_l5fp_emit1_cli::{BATCH_LIMIT, PROTECTED};
use super::run_project_emit_sql;
use crate::_project::forge_hooks::patch;

const CONFIG: &str = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n";
const CONTRACT: &str = include_str!("../../tests/fixtures/l5orphans_typed_mysql_contract.json");
const SHAPES: &str = "shape Row:\n    id: Int\n    ts: Timestamp\n    d: Date\n    d2: Date | None\n    u: UUID\n    money: Decimal(9, 2)\nsource rows: Row = mysql.table(\"opaque.locator.not.sql\")\n";
const LIMIT: &str =
    "batch_output_limit: Batch JSON exceeds the 64 MiB output limit; narrow the exact selectors.";

/// `_batch_of` (`compile_all_sql`, the `--all` JSON bytes), `_to_file` and `_to_directory`.
#[derive(Clone, Copy, PartialEq)]
enum Route {
    Batch,
    File,
    Directory,
}

/// A row of `_ONCE_A_QUERY_EMITS`: its route, what the chain gets (`typed`), its refused
/// declarations, whether it reads an upstream query, and the 0.2.1 batch size its limit sits
/// midway from.
struct Row {
    entry: &'static str,
    route: Route,
    typed: (i64, Option<&'static str>),
    declarations: usize,
    upstream: bool,
    limit: Option<usize>,
}

const fn row(entry: &'static str, route: Route) -> Row {
    Row {
        entry,
        route,
        typed: (1, None),
        declarations: 1,
        upstream: true,
        limit: None,
    }
}

const ROWS: [Row; 8] = [
    Row {
        limit: Some(54777),
        ..row("batch_limit_fits", Route::Batch)
    },
    Row {
        typed: (2, Some(LIMIT)),
        declarations: 64,
        upstream: false,
        limit: Some(21102),
        ..row("batch_limit_declarations", Route::Batch)
    },
    Row {
        typed: (2, Some(LIMIT)),
        limit: Some(1002),
        ..row("batch_limit_refused", Route::Batch)
    },
    row("output_replaced", Route::File),
    row("output_another_users", Route::File),
    row("output_uncleaned", Route::File),
    row("batch_drift", Route::Directory),
    row("batch_platform", Route::Directory),
];

fn scratch() -> PathBuf {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "forge_l5orphans_cli_{}_{}",
        std::process::id(),
        CALLS.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    dir
}

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    (pairs.iter())
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|(_, value)| value)
}

fn at<'a>(value: &'a Value, name: &str) -> &'a Value {
    get(value, name).unwrap_or_else(|| panic!("no {name}"))
}

fn text(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn list(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("a list")
    };
    items
}

/// Each path under `dir`, with a file's bytes (`_tree`).
fn tree(dir: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next).expect("listed") {
            let path = entry.expect("entry").path();
            let bytes = path.is_file().then(|| std::fs::read(&path).expect("read"));
            if path.is_dir() {
                pending.push(path.clone());
            }
            found.push((path, bytes));
        }
    }
    found.sort();
    found
}

/// The exit code, standard output and standard error of the row's route at `root`.
fn ran(route: Route, root: &Path, output: &Path) -> (i64, Vec<u8>, String) {
    let root = format!("--project={}", root.to_str().expect("UTF-8"));
    let output = format!("--output={}", output.to_str().expect("UTF-8"));
    let mut items = vec![root.as_str()];
    match route {
        Route::File => items.extend(["--module=main.pietto", "--kind=query", "--name=result"]),
        Route::Batch | Route::Directory => items.push("--all"),
    }
    items.extend([
        "--dialect=mysql",
        "--emission-contract=contract.json",
        "--format=json",
    ]);
    if route != Route::Batch {
        items.push(&output);
    }
    let arguments: Vec<PyStr> = items.into_iter().map(PyStr::from).collect();
    let result = run_project_emit_sql(&arguments).expect("no raised error");
    let stderr = result.stderr.as_str().expect("UTF-8").to_owned();
    (result.exit_code, result.stdout.clone(), stderr)
}

/// The exit code and the last CLI error of a run (`_refusal`).
fn refusal(code: i64, document: &Value) -> (i64, Option<String>) {
    let own = get(document, "failure").unwrap_or(document);
    let errors = match own {
        Value::Null => &[][..],
        own => get(own, "cli_errors").map_or(&[][..], list),
    };
    let last = errors.last().map(|error| {
        format!(
            "{}: {}",
            text(at(error, "kind")),
            text(at(error, "message"))
        )
    });
    (code, last)
}

fn items(document: &Value) -> Vec<Value> {
    get(document, "items").map_or_else(
        || {
            vec![Value::Object(vec![(
                Key::Str(PyStr::from("document")),
                document.clone(),
            )])]
        },
        |items| list(items).to_vec(),
    )
}

fn fails() -> std::io::Result<()> {
    Err(std::io::Error::from_raw_os_error(1)) // EPERM, "Operation not permitted"
}

/// `_publish` reached: its re-check of the destination (Python's second `_validate_output`
/// call, which `_replaced` turns into a symbolic link) has just passed.
fn forbidden() -> std::io::Result<()> {
    panic!("the chain reached _publish")
}

/// `typed_case(root.parent, "mysql", body)` for `body` (with `build=False`).
fn typed_case(root: &Path, body: &str, contract: &str) {
    std::fs::create_dir_all(root).expect("root");
    std::fs::write(root.join("pietto.toml"), CONFIG).expect("config");
    std::fs::write(root.join("contract.json"), contract).expect("contract");
    std::fs::write(root.join("main.pietto"), format!("{SHAPES}{body}")).expect("module");
}

#[test]
fn test_a_typed_mysql_projection_chain_reaches_no_stage_of_an_emitted_query() {
    use pietto_cli_text::_batch_output::{_descriptors_supported, UnsupportedPlatform};
    use pietto_cli_text::forge_hooks::{GETEUID, POINT};
    for row in &ROWS {
        if matches!(row.route, Route::Directory) && !_descriptors_supported() {
            continue; // Python skips: Linux descriptor publication required
        }
        if row.entry == "output_another_users" && !cfg!(unix) {
            continue; // Python skips: needs POSIX owners
        }
        let dir = scratch();
        let header = (0..row.declarations)
            .map(|index| format!("p{index}: Decimal(40, 31)"))
            .collect::<Vec<_>>()
            .join(", ");
        let read = if row.upstream {
            "    from up\n"
        } else {
            "    from rows\n"
        };
        let upstream = if row.upstream {
            "query up:\n    from rows\n    select:\n        id\n        d\n"
        } else {
            ""
        };
        // `_unreviewed`: the contract names a MySQL release no review covers.
        let contract = if row.entry == "batch_limit_refused" {
            CONTRACT.replace("\"release\":\"8.4.12\"", "\"release\":\"8.4.11\"")
        } else {
            CONTRACT.to_owned()
        };
        let mut cases = Vec::new();
        for (name, condition) in [("typed", ""), ("where", "    where id > 1\n")] {
            let root = dir.join(name).join("mysql");
            let body =
                format!("query result({header}):\n{read}{condition}    select:\n        id\n");
            typed_case(&root, &format!("{body}{upstream}"), &contract);
            let output = dir.join(format!("{name}-output")).join("artifact");
            std::fs::create_dir(output.parent().expect("parent")).expect("output parent");
            if row.entry == "output_another_users" {
                std::fs::write(&output, "kept").expect("kept");
            }
            cases.push((root, output));
        }
        if let Some(limit) = row.limit {
            let typed = ran(Route::Batch, &cases[0].0, &cases[0].1).1.len();
            BATCH_LIMIT.with(|cell| cell.set(Some(usize::midpoint(typed, limit))));
        }
        let _patches = match row.entry {
            "output_replaced" => vec![patch(
                "open_replacement",
                forbidden as fn() -> std::io::Result<()>,
            )],
            "output_uncleaned" => vec![
                patch("os.replace", fails as fn() -> std::io::Result<()>),
                patch("Path.unlink", fails as fn() -> std::io::Result<()>),
            ],
            _ => Vec::new(),
        };
        if row.entry == "batch_drift" {
            // Python's `_protected_current` stub answers False at every call.
            PROTECTED.with(|queue| *queue.borrow_mut() = std::iter::repeat_n(false, 64).collect());
        }
        if row.entry == "batch_platform" {
            POINT.set(Some(Box::new(|_: &str, _: &Path| {
                Err(std::io::Error::other(UnsupportedPlatform(
                    "anonymous file publication unavailable".to_owned(),
                )))
            })));
        }
        let mut runs = Vec::new();
        for (root, output) in &cases {
            #[cfg(unix)]
            if row.entry == "output_another_users" {
                use std::os::unix::fs::MetadataExt as _;
                GETEUID.set(Some(std::fs::metadata(output).expect("stat").uid() + 1));
            }
            let before = tree(output.parent().expect("parent"));
            let (code, stdout, stderr) = ran(row.route, root, output);
            let written = tree(output.parent().expect("parent")) != before;
            GETEUID.set(None);
            let document = loads(
                &PyStr::from(std::str::from_utf8(&stdout).expect("UTF-8")),
                &mut Hooks::default(),
            )
            .expect("document");
            runs.push((code, document, stderr, written));
        }
        BATCH_LIMIT.with(|cell| cell.set(None));
        PROTECTED.with(|queue| queue.borrow_mut().clear());
        POINT.set(None);
        let selected = |(code, document, stderr, written): &(i64, Value, String, bool)| {
            (
                refusal(*code, document),
                at(document, "status").clone(),
                items(document).into_iter().take(1).collect::<Vec<_>>(),
                stderr.clone(),
                *written,
            )
        };
        let entry = row.entry;
        assert_eq!(selected(&runs[0]), selected(&runs[1]), "{entry}");
        let (code, document, _, written) = &runs[0];
        let typed = (row.typed.0, row.typed.1.map(str::to_owned));
        assert_eq!(refusal(*code, document), typed, "{entry}");
        assert!(!written, "{entry}");
        if row.typed == (1, None) {
            let items = items(document);
            let blockers: Vec<_> = list(at(at(&items[0], "document"), "blockers"))
                .iter()
                .map(|blocker| {
                    let location = at(blocker, "location");
                    (
                        text(at(blocker, "code")),
                        text(at(at(blocker, "subject"), "detail")),
                        at(location, "line").clone(),
                        at(location, "column").clone(),
                    )
                })
                .collect();
            assert_eq!(
                blockers,
                [(
                    "PIE-B1003".to_owned(),
                    "parameter_type_not_admitted".to_owned(),
                    Value::Int(PyInt::from(9_i64)),
                    Value::Int(PyInt::from(14_i64)),
                )],
                "{entry}"
            );
            for item in &items[1..] {
                assert_eq!(
                    text(at(at(item, "document"), "status")),
                    "VERIFIED",
                    "{entry}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

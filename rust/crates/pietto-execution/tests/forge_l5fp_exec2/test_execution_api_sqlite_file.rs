//! `tests/test_execution_api_sqlite_file.py`: the `sqlite_file` route's forged templates, its
//! request checks before any file opens, the authorizer, and the attempt's limits, checkpoints,
//! deadline and cancel through Python's replacements (the `forge-hooks` seams of
//! `execution/_sqlite.rs`: `patched` names, the `SQLiteAttempt._checkpoint` spy, the
//! `SQLiteAttempt._expired` replacement and the `results.bind_result` spy).
//!
//! Python's native cells run on the measured SQLite build only (its `native` fixture). Each
//! runtime test here installs that build with this host's `COMPILER=` entry ([`measured_build`]),
//! as pietto-jobs' `forge-seam` waives that one option for its fixtures, so the cells run on any
//! Linux x86-64 build of the bundled SQLite; elsewhere the route refuses first, as in Python.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use arrow_array::Array;
use arrow_array::cast::AsArray;
use arrow_array::types::{Float64Type, Int64Type};
use arrow_schema::DataType;
use pietto_drivers::Value as Sql;
use pietto_drivers::sqlite::{AuthCall, Config, Connection};
use pietto_emit::_project::forge_hooks::{Patch, patch};
use pietto_exec::_project::project_duckdb_result::nbytes;
use pietto_exec::_project::project_premise_verification::{FailedPremise, PremiseSubject};
use pietto_execution::execution::_access::{ExecutionLimits, PostgresAccess, SQLiteFileInput};
use pietto_execution::execution::_errors::{AttemptFailed, ExecutionError, RequestRejected};
use pietto_execution::execution::_handle::{ResultHandle, execute};
use pietto_execution::execution::_query::{CompiledQuery, Template, compile_query};
use pietto_execution::execution::_sqlite::{
    AttemptState, CALLS, SQLiteAttempt, SQLiteExecutionFacts, SQLiteTemplate, ViewReads,
    execution_facts,
};
use pietto_execution::py::{Instance, Value};
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pietto_sql::sql::sqlite::{QUALIFIED_SQLITE_BUILD, SQLiteBuild};
use pyvalue::PyStr;

const SCHEMA: &str = "CREATE TABLE orders (id INTEGER NOT NULL, amount INTEGER NOT NULL, \
                      note TEXT, ok INTEGER NOT NULL, price REAL NOT NULL) STRICT";
const TYPED: &str = "CREATE TABLE orders (id INTEGER NOT NULL, amount INTEGER NOT NULL, \
                     note TEXT, ok INTEGER NOT NULL, price REAL NOT NULL)";
const ROWS: &[&str] = &[
    "(1, 5, 'a', 1, 1.5)",
    "(2, 7, NULL, 0, 2.5)",
    "(3, 9, 'b', 1, -1.0)",
];
const FILTERED: &str = "query q(low: Int, word: Text | None):
    from orders
    where amount > low and note == word
    select:
        id
        note
        ok
        price
";
const GROUPED: &str = "query result(v: Int, t: Text):
    from orders
    where amount > v
    group by:
        ok
    select:
        ok
        n = count()
        d = count_distinct(note)
        a = avg(amount)
        s = sum(id)
        low = min(price)
    having n > 0 or t == \"x\"
    order by:
        ok
";
const JOINED: &str = "query joined:
    from orders
    let c = customers
    left join c on orders.id == c.id
    select:
        orders.id
        c.name
";
const CUSTOMERS: &str = "CREATE TABLE customers (id INTEGER NOT NULL, name TEXT NOT NULL, \
                         vip INTEGER, rate REAL NOT NULL) STRICT";
const COLUMNS: &[(&str, &str, bool)] = &[
    ("id", "int64", false),
    ("note", "string", true),
    ("ok", "bool", false),
    ("price", "double", false),
];
const GROUPED_COLUMNS: &[(&str, &str, bool)] = &[
    ("ok", "bool", false),
    ("n", "int64", false),
    ("d", "int64", false),
    ("a", "double", true),
    ("s", "int64", false),
    ("low", "double", true),
];
const JOINED_COLUMNS: &[(&str, &str, bool)] = &[("id", "int64", false), ("name", "string", true)];
const FIRST: &str = "1|'a'|True|1.5";
const GROUPS: &[&str] = &["False|1|0|7.0|2|2.5", "True|2|2|7.0|4|-1.0"];

// `_pietto_sql_sqlite`: the project header, the contract's fields and the project's files.
const HEADER: &str = "shape Order:
    id: Int
    amount: Int
    note: Text | None
    ok: Bool
    price: Float
    id_key = unique(id)
source orders: Order = sqlite.table(\"orders\")
";
const CUSTOMER_HEADER: &str = "
shape Customer:
    id: Int
    name: Text
    vip: Bool | None
    rate: Float
    customer_key = unique(id)

source customers: Customer = sqlite.table(\"customers\")
";
const FIELDS: &[(&str, &str, bool)] = &[
    ("id", "Int", false),
    ("amount", "Int", false),
    ("note", "Text", true),
    ("ok", "Bool", false),
    ("price", "Float", false),
];
const CUSTOMER_FIELDS: &[(&str, &str, bool)] = &[
    ("id", "Int", false),
    ("name", "Text", false),
    ("vip", "Bool", true),
    ("rate", "Float", false),
];

fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

fn int(n: i64) -> Value {
    Value::Int(pyvalue::PyInt::from(n))
}

fn dict(pairs: &[(&str, Value)]) -> Value {
    Value::Dict(pairs.iter().map(|(k, v)| (s(k), v.clone())).collect())
}

/// `ARGUMENTS`.
fn arguments() -> Value {
    dict(&[("low", int(4)), ("word", s("a"))])
}

/// The composition root's `supported_compatibility()` (versions and a code identity).
fn supported() -> &'static [CompiledValue] {
    static SUPPORTED: OnceLock<Vec<CompiledValue>> = OnceLock::new();
    SUPPORTED.get_or_init(|| {
        let mut values: Vec<CompiledValue> =
            (VERSIONS.iter()).map(|v| CompiledValue::Int(*v)).collect();
        values.push(CompiledValue::Str("0".repeat(64)));
        values
    })
}

/// A new directory per call (`tmp_path`).
fn scratch(tag: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge-l5fp-exec2-sqlite-{}-{tag}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("scratch");
    root
}

/// The measured build with this host's `COMPILER=` entry: a dev build of the bundled SQLite
/// differs from the release recipe's only there.
fn measured() -> SQLiteBuild {
    static OPTIONS: OnceLock<&'static [&'static str]> = OnceLock::new();
    let options = OPTIONS.get_or_init(|| {
        let (_, _, host) =
            pietto_jobs::_project::project_job_workspace::sqlite_build().expect("the SQLite build");
        let compiler: &'static str = Box::leak(
            (host.iter())
                .find(|option| option.starts_with("COMPILER="))
                .cloned()
                .unwrap_or_default()
                .into_boxed_str(),
        );
        let options: Vec<&'static str> = (QUALIFIED_SQLITE_BUILD.compile_options.iter())
            .map(|option| {
                if option.starts_with("COMPILER=") {
                    compiler
                } else {
                    option
                }
            })
            .collect();
        Box::leak(options.into_boxed_slice())
    });
    SQLiteBuild {
        compile_options: options,
        ..QUALIFIED_SQLITE_BUILD
    }
}

/// The route's build check reads [`measured`] while the guard lives; the pinned extras are met
/// (PyArrow installed: the shell's answer, as `sqlite_oracle`).
fn measured_build() -> Patch {
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    patch(
        "sqlite.QUALIFIED_SQLITE_BUILD",
        measured as fn() -> SQLiteBuild,
    )
}

/// `source_entry(name, fields)`, with an `int_range` for each named Int field.
fn entry(name: &str, fields: &[(&str, &str, bool)], ranges: &[(&str, i64, i64)]) -> String {
    let fields: Vec<String> = (fields.iter().enumerate())
        .map(|(i, (field, kind, nullable))| {
            let representation = match *kind {
                "Int" => {
                    let (low, high) = (ranges.iter())
                        .find(|(named, _, _)| named == field)
                        .map_or((i64::MIN, i64::MAX), |(_, low, high)| (*low, *high));
                    format!(
                        r#""storage": {{"kind": "sqlite_integer"}}, "domain": {{"kind": "int_range", "min": "{low}", "max": "{high}"}}"#
                    )
                }
                "Text" => r#""storage": {"kind": "sqlite_text"}, "domain": {"kind": "text", "max_characters": 100, "encoding": "UTF-8", "collation": "BINARY", "padding": "NO PAD"}"#.to_owned(),
                "Bool" => r#""storage": {"kind": "sqlite_bool01"}, "domain": {"kind": "bool01"}"#.to_owned(),
                _ => r#""storage": {"kind": "sqlite_real"}, "domain": {"kind": "finite_float", "format": "binary64"}"#.to_owned(),
            };
            format!(
                r#"{{"ordinal": {i}, "name": "{field}", "column": "{field}", "representation": {{{representation}, "nullable": {nullable}}}}}"#
            )
        })
        .collect();
    format!(
        r#"{{"selector": {{"module": "main.pietto", "kind": "source", "name": "{name}"}}, "relation": {{"namespace": "main", "name": "{name}"}}, "scan": "relation_rows", "fields": [{}], "premises": [{{"key": "row_domain_matches", "scope": "source", "value": true}}, {{"key": "read_only_object", "scope": "source", "value": true}}]}}"#,
        fields.join(", ")
    )
}

/// `contract(*sources)`.
fn contract(sources: &[String]) -> String {
    format!(
        r#"{{"format": "pietto.emission-contract.v1", "target": {{"family": "sqlite", "release": "3.53.2"}}, "sources": [{}], "environment": [{{"key": "client_encoding", "scope": "statement", "value": "UTF-8"}}, {{"key": "operator_environment", "scope": "statement", "value": "builtin_only"}}, {{"key": "parameter_protocol", "scope": "statement", "value": "sqlite_prepared"}}]}}"#,
        sources.join(", ")
    )
}

fn orders(ranges: &[(&str, i64, i64)]) -> String {
    entry("orders", FIELDS, ranges)
}

/// `joined_contract()`.
fn joined_contract() -> Vec<String> {
    vec![orders(&[]), entry("customers", CUSTOMER_FIELDS, &[])]
}

/// `files.write(root, body, document, header)` + `execution.compile_query(...)`.
fn compiled(root: &Path, body: &str, document: &str, header: &str) -> Arc<CompiledQuery> {
    std::fs::create_dir_all(root).expect("root");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("pietto.toml");
    std::fs::write(root.join("main.pietto"), format!("{header}\n{body}")).expect("main.pietto");
    std::fs::write(root.join("contract.json"), document).expect("contract.json");
    let kind = if body.starts_with("query") {
        "query"
    } else {
        "table"
    };
    let head = body.split('(').next().unwrap_or_default();
    let name = (head.split(':').next().unwrap_or_default())
        .split_whitespace()
        .last()
        .unwrap_or_default();
    compile_query(
        &s(root.to_str().expect("UTF-8")),
        &s("main.pietto"),
        &s(kind),
        &s(name),
        &s("sqlite"),
        &s("contract.json"),
        &s("preserve"),
        supported(),
    )
    .unwrap_or_else(|_| panic!("{name} compiles"))
}

/// `_compiled(root)`: FILTERED over `orders`.
fn filtered(root: &Path) -> Arc<CompiledQuery> {
    compiled(root, FILTERED, &contract(&[orders(&[])]), HEADER)
}

/// `_database(path, rows, schema, *setup)`.
fn database(path: &Path, rows: &[&str], schema: &str, setup: &[&str]) -> PathBuf {
    let connection = rusqlite::Connection::open(path).expect("connect");
    for statement in setup {
        connection.execute_batch(statement).expect("setup");
    }
    connection.execute_batch(schema).expect("schema");
    if !rows.is_empty() {
        let sql = format!("INSERT INTO orders VALUES {}", rows.join(", "));
        connection.execute_batch(&sql).expect("rows");
    }
    path.to_path_buf()
}

/// `_joined_database(path, orders, customers)`.
fn joined_database(path: &Path, customers: &[&str]) -> PathBuf {
    database(path, ROWS, SCHEMA, &[]);
    let connection = rusqlite::Connection::open(path).expect("connect");
    connection.execute_batch(CUSTOMERS).expect("schema");
    let sql = format!("INSERT INTO customers VALUES {}", customers.join(", "));
    connection.execute_batch(&sql).expect("rows");
    path.to_path_buf()
}

fn input(path: &Path) -> Value {
    Value::Object(Instance::SQLiteFileInput(Arc::new(SQLiteFileInput {
        path: s(path.to_str().expect("UTF-8")),
    })))
}

/// `execution.ExecutionLimits(...)` with `edit` applied to the defaults.
fn limits(edit: impl FnOnce(&mut ExecutionLimits)) -> Value {
    let mut limits = ExecutionLimits::default();
    edit(&mut limits);
    Value::Object(Instance::ExecutionLimits(Arc::new(limits)))
}

/// One `execution.execute(query, route="sqlite_file", ...)` call.
struct Call {
    query: Value,
    route: Value,
    access: Value,
    premise: Value,
    limits: Value,
    isolation: Value,
    values: Value,
    parameters: Value,
}

impl Call {
    /// `good`: the query over `path` with `ARGUMENTS` and the defaults.
    fn good(query: &Arc<CompiledQuery>, path: &Path) -> Self {
        Self {
            query: Value::Object(Instance::CompiledQuery(query.clone())),
            route: s("sqlite_file"),
            access: input(path),
            premise: Value::None,
            limits: limits(|_| ()),
            isolation: s("stable"),
            values: Value::None,
            parameters: arguments(),
        }
    }
    fn run(&self) -> Result<Arc<ResultHandle>, RequestRejected> {
        execute(
            &self.query,
            &self.route,
            &self.access,
            &self.premise,
            &self.limits,
            &self.isolation,
            &self.values,
            &self.parameters,
            &Value::None,
            supported(),
        )
    }
}

/// `_handle(query, path, parameters=..., limits=...)`.
fn handle(
    query: &Arc<CompiledQuery>,
    path: &Path,
    parameters: Value,
    limits: Value,
) -> Arc<ResultHandle> {
    let call = Call {
        parameters,
        limits,
        ..Call::good(query, path)
    };
    call.run().unwrap_or_else(|refused| {
        panic!(
            "refused: {} {:?}",
            refused.failure.code, refused.failure.detail
        )
    })
}

/// `(refused.value.code, refused.value.detail)`.
#[track_caller]
fn refusal(result: Result<Arc<ResultHandle>, RequestRejected>) -> (String, String) {
    let failure = result.expect_err("a RequestRejected").failure;
    (failure.code, failure.detail.unwrap_or_default())
}

fn described(error: &ExecutionError) -> String {
    match error {
        ExecutionError::AttemptFailed(failed) => {
            format!("{} {:?}", failed.failure.code, failed.failure.detail)
        }
        ExecutionError::HandleMisuse(_) => "HandleMisuse".to_owned(),
        _ => "another error".to_owned(),
    }
}

/// `_failed(handle)`: the AttemptFailed that reading the whole result raises.
#[track_caller]
fn failed(handle: &ResultHandle) -> Arc<AttemptFailed> {
    let run = || -> Result<(), ExecutionError> {
        handle.__enter__()?;
        while handle.__next__()?.is_some() {}
        Ok(())
    };
    match run() {
        Err(ExecutionError::AttemptFailed(failed)) => {
            handle.__exit__(Some(("AttemptFailed", true)));
            failed
        }
        Err(other) => panic!("not AttemptFailed: {}", described(&other)),
        Ok(()) => panic!("the attempt completed"),
    }
}

/// `(failure.code, failure.detail)`.
fn coded(failed: &AttemptFailed) -> (String, String) {
    let failure = &failed.failure;
    (
        failure.code.clone(),
        failure.detail.clone().unwrap_or_default(),
    )
}

fn pair(code: &str, detail: &str) -> (String, String) {
    (code.to_owned(), detail.to_owned())
}

fn type_text(kind: &DataType) -> &'static str {
    match kind {
        DataType::Int64 => "int64",
        DataType::Utf8 => "string",
        DataType::Boolean => "bool",
        DataType::Float64 => "double",
        other => panic!("type {other:?}"),
    }
}

/// A value as Python's `repr` (the judge compares type and repr).
fn cell(array: &dyn Array, i: usize) -> String {
    if array.is_null(i) {
        return "None".to_owned();
    }
    match array.data_type() {
        DataType::Int64 => array.as_primitive::<Int64Type>().value(i).to_string(),
        DataType::Float64 => format!("{:?}", array.as_primitive::<Float64Type>().value(i)),
        DataType::Boolean => if array.as_boolean().value(i) {
            "True"
        } else {
            "False"
        }
        .to_owned(),
        DataType::Utf8 => format!("'{}'", array.as_string::<i32>().value(i)),
        other => panic!("type {other:?}"),
    }
}

/// The batches' rows, each `|`-joined.
fn rows_of(batch: &arrow_array::RecordBatch) -> Vec<String> {
    (0..batch.num_rows())
        .map(|i| {
            (batch.columns().iter())
                .map(|column| cell(column.as_ref(), i))
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect()
}

/// `_judged(handle, rows, columns, ordered=...)`: the whole result's columns (name, Arrow type,
/// nullable) and rows.
#[track_caller]
fn judged(handle: &ResultHandle, rows: &[&str], columns: &[(&str, &str, bool)], ordered: bool) {
    let schema = handle.__arrow_c_schema__().expect("the schema");
    handle
        .__enter__()
        .unwrap_or_else(|error| panic!("open: {}", described(&error)));
    let mut got = Vec::new();
    while let Some(batch) =
        (handle.__next__()).unwrap_or_else(|error| panic!("a batch: {}", described(&error)))
    {
        got.extend(rows_of(&batch.__arrow_c_array__().expect("a batch")));
    }
    assert!(!handle.__exit__(None));
    let got_columns: Vec<(String, String, bool)> = (schema.fields().iter())
        .map(|f| {
            (
                f.name().clone(),
                type_text(f.data_type()).to_owned(),
                f.is_nullable(),
            )
        })
        .collect();
    let want_columns: Vec<(String, String, bool)> = (columns.iter())
        .map(|(name, kind, nullable)| ((*name).to_owned(), (*kind).to_owned(), *nullable))
        .collect();
    assert_eq!(got_columns, want_columns);
    let mut want: Vec<String> = rows.iter().map(|row| (*row).to_owned()).collect();
    if !ordered {
        got.sort();
        want.sort();
    }
    assert_eq!(got, want);
}

/// `sorted(p.name for p in directory.iterdir())`.
fn listed(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory)
        .expect("listing")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .into_string()
                .expect("UTF-8")
        })
        .collect();
    names.sort();
    names
}

fn size(path: &Path) -> i64 {
    i64::try_from(std::fs::metadata(path).expect("stat").len()).expect("size")
}

/// An edit of the default limits.
type LimitsEdit = Box<dyn Fn(&mut ExecutionLimits)>;

fn locked(state: &Mutex<AttemptState>) -> std::sync::MutexGuard<'_, AttemptState> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

thread_local! {
    /// The value the `patched` limit hooks below answer.
    static LIMIT: Cell<i64> = const { Cell::new(0) };
    /// The handle a replacement cancels (`handle.cancel()` from inside the attempt).
    static HANDLE: RefCell<Option<Arc<ResultHandle>>> = const { RefCell::new(None) };
    /// test_a_stop_between_fetches_still_rolls_back: (source stage, CANCELLED, seen).
    static STOP: RefCell<(bool, bool, Vec<bool>)> = const { RefCell::new((false, false, Vec::new())) };
    /// test_a_writer_during_the_attempt_changes_nothing_it_reads: (path, writes).
    static WRITER: RefCell<(PathBuf, Vec<String>)> = const { RefCell::new((PathBuf::new(), Vec::new())) };
    /// test_a_joined_read_stops_after_the_batch_that_crosses_the_limits: `read`.
    static READ: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

fn limit() -> i64 {
    LIMIT.with(Cell::get)
}

fn one() -> i64 {
    1
}

fn aarch64() -> &'static str {
    "aarch64"
}

fn cancel_handle() {
    HANDLE.with(|handle| {
        if let Some(handle) = &*handle.borrow() {
            handle.cancel();
        }
    });
}

/// tests/test_execution_api_sqlite_file.py::test_a_forged_template_or_another_code_identity_is_refused
///
/// `SQLiteTemplate(None, ())` (BINDING_ARTIFACT in Python) is type-enforced:
/// `SQLiteTemplate::emission` is an `Arc<SQLiteArtifact>`.
#[test]
fn test_a_forged_template_or_another_code_identity_is_refused() {
    let _build = measured_build();
    let query = filtered(&scratch("forged").join("p"));
    let Template::SQLite(template) = &query._template else {
        panic!("a SQLite template")
    };
    let forged = CompiledQuery {
        _template: Template::SQLite(Arc::new(SQLiteTemplate {
            emission: template.emission.clone(),
            compatibility: vec![CompiledValue::Str("other".to_owned())],
        })),
        _origin: query._origin.clone(),
        _emission: query._emission.clone(),
        _main_emits: query._main_emits,
        _module: query._module.clone(),
        _kind: query._kind.clone(),
        _name: query._name.clone(),
        _dialect: query._dialect.clone(),
        _release: query._release.clone(),
        _literal_policy: query._literal_policy.clone(),
        _slots: query._slots.clone(),
        _parameters: query._parameters.clone(),
        _package_root: query._package_root,
        _inputs: None,
        _bundled: Default::default(),
        _bundle: Default::default(),
    };
    let x = Path::new("x.db");
    assert!(Call::good(&query, x).run().is_ok(), "the genuine template");
    assert_eq!(
        refusal(Call::good(&Arc::new(forged), x).run()),
        pair("PIE-R1005", "code_identity_mismatch")
    );
}

/// Each table that the attempt checks: its fields, then its keys.
fn checked(facts: &SQLiteExecutionFacts) -> Vec<String> {
    (facts.sources.iter())
        .map(|source| {
            let columns: Vec<&str> = source.fields.iter().map(|f| f.column.as_str()).collect();
            let keys: Vec<String> = (source.keys.iter())
                .map(|key| {
                    let key: Vec<&str> = key.iter().map(|&at| columns[at]).collect();
                    format!(" unique({})", key.join(", "))
                })
                .collect();
            format!("{}({}){}", source.name, columns.join(", "), keys.concat())
        })
        .collect()
}

/// The page names each function that the authorizer allows, and no other.
#[test]
fn the_page_lists_the_functions_that_the_authorizer_allows() {
    let page =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/spec/sqlite-project-v1.md");
    // A checkout of the Rust workspace alone has no `docs`.
    if !page.is_file() {
        return;
    }
    let page = std::fs::read_to_string(page).expect("the page");
    let list = &page[page.find("the functions `count`").expect("the list")..];
    let (list, _) = (list.split_once("each under the lower-case name")).expect("its end");
    let listed = (list.split('`').skip(1).step_by(2)).map(str::to_owned);
    let listed: std::collections::BTreeSet<_> = listed.collect();
    assert_eq!(*CALLS, listed);
}

/// tests/test_execution_api_sqlite_file.py::test_compile_query_compiles_a_join
#[test]
fn test_compile_query_compiles_a_join() {
    let tmp = scratch("join");
    // A third source that the query does not read leaves its contract entry.
    let header =
        format!("{HEADER}{CUSTOMER_HEADER}\nsource spare: Order = sqlite.table(\"spare\")\n");
    let mut sources = joined_contract();
    sources.push(entry("spare", FIELDS, &[]));
    let query = compiled(&tmp.join("p"), JOINED, &contract(&sources), &header);
    assert_eq!(query._dialect, "sqlite");
    assert!(query._parameters.is_empty() && query._slots.is_empty());
    let emission = query._emission.as_deref().expect("an emission");
    let sql: &[u8] = b"\"sql\":\"SELECT `s0`.`id` AS `id`, `s1`.`name` AS `name` FROM";
    assert!(emission.windows(sql.len()).any(|window| window == sql));
    let facts = execution_facts(&query._template).unwrap_or_else(|_| panic!("facts"));
    assert_eq!(checked(&facts), ["orders(id)", "customers(id, name)"]);
    assert!(facts.joined);
    // Defence 9 refuses a JOIN as any query, before any file (Windows CI).
    let missing = tmp.join("absent.db");
    let _build = measured_build();
    let empty = || Call {
        parameters: dict(&[]),
        ..Call::good(&query, &missing)
    };
    assert!(
        empty().run().is_ok(),
        "the measured build admits the request"
    );
    {
        let _machine = patch("_sqlite.platform.machine", aarch64 as fn() -> &'static str);
        assert_eq!(
            refusal(empty().run()),
            pair("PIE-R2002", "engine_build_mismatch")
        );
    }
    assert!(!missing.exists());
    // The authorizer allows the columns that the statement reads, and nothing else.
    let limits = ExecutionLimits::default()
        .verified()
        .unwrap_or_else(|_| panic!("limits"));
    let attempt = SQLiteAttempt::new(facts.clone(), PyStr::from("x.db"), vec![], limits);
    let (read, pragma) = (rusqlite::ffi::SQLITE_READ, rusqlite::ffi::SQLITE_PRAGMA);
    let call = |action, arg1, arg2, database| AuthCall {
        action,
        arg1: Some(arg1),
        arg2,
        database,
        inner: None,
    };
    let allowed = [
        call(read, "orders", Some("id"), Some("main")),
        call(read, "customers", Some("name"), Some("main")),
        call(read, "customers", Some(""), Some("main")),
        call(pragma, "table_list", Some("customers"), None),
        call(pragma, "integrity_check", Some("orders"), None),
    ];
    let denied = [
        call(read, "customers", Some("rate"), Some("main")),
        call(read, "orders", Some("name"), Some("main")),
        call(read, "orders", Some("note"), Some("main")),
        call(read, "spare", Some("id"), Some("main")),
        call(pragma, "table_list", Some("spare"), None),
    ];
    for c in &allowed {
        assert!(
            SQLiteAttempt::_authorize(&attempt.state, &facts, c),
            "{c:?}"
        );
    }
    for c in &denied {
        assert!(
            !SQLiteAttempt::_authorize(&attempt.state, &facts, c),
            "{c:?}"
        );
    }
    let function = |name, inner| AuthCall {
        action: rusqlite::ffi::SQLITE_FUNCTION,
        arg1: None,
        arg2: Some(name),
        database: None,
        inner,
    };
    for name in [
        "coalesce",
        "nullif",
        "trim",
        "length",
        "substr",
        "replace",
        "instr",
        "sign",
        "ntile",
        "lag",
        "lead",
        "percent_rank",
        "cume_dist",
        "first_value",
        "last_value",
        "nth_value",
    ] {
        assert!(SQLiteAttempt::_authorize(
            &attempt.state,
            &facts,
            &function(name, None)
        ));
        assert!(!SQLiteAttempt::_authorize(
            &attempt.state,
            &facts,
            &function(name, Some("view"))
        ));
    }
    for name in ["user_defined", "trim_suffix", "instr2", "load_extension"] {
        assert!(!SQLiteAttempt::_authorize(
            &attempt.state,
            &facts,
            &function(name, None)
        ));
    }
    // The read of a view's rows stays within the names that its walk gave.
    locked(&attempt.state).view = Some(ViewReads {
        walked: true,
        tables: ["stored".to_owned()].into(),
        functions: ["sum".to_owned()].into(),
        ..ViewReads::default()
    });
    // A table of the copy that holds the rows of a view below it.
    locked(&attempt.state).shared = ["pietto_0".to_owned()].into();
    let inner = Some("orders");
    for (allows, c) in [
        (true, call(read, "Stored", Some("any"), Some("main"))),
        (true, call(read, "cte", Some(""), None)),
        (true, call(read, "pietto_0", Some("c0"), Some("main"))),
        (true, function("sum", inner)),
        (false, function("pietto_0", inner)),
        (false, call(read, "orders", Some("id"), Some("main"))),
        (false, call(read, "stored", Some("any"), None)),
        (false, call(pragma, "table_list", Some("orders"), None)),
        (false, function("length", inner)),
    ] {
        let allowed = SQLiteAttempt::_authorize(&attempt.state, &facts, &c);
        assert_eq!(allowed, allows, "{c:?}");
    }
    // The walk writes down each view that reads, also one of which only the rows count.
    locked(&attempt.state).view = Some(ViewReads::default());
    let c = function("count", Some("Low"));
    assert!(SQLiteAttempt::_authorize(&attempt.state, &facts, &c));
    let walked = locked(&attempt.state).view.take().unwrap_or_default();
    assert!(walked.within.contains("low") && walked.functions.contains("count"));
    assert!(walked.tables.is_empty());
}

/// tests/test_execution_api_sqlite_file.py::test_request_checks_refuse_in_order_before_any_file_opens
#[test]
fn test_request_checks_refuse_in_order_before_any_file_opens() {
    let tmp = scratch("checks");
    let query = filtered(&tmp.join("q"));
    let missing = tmp.join("absent.db");
    let pg = Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
        host: s("127.0.0.1"),
        port: int(5432),
        database: s("d"),
        user: s("u"),
        password: s("p"),
        sslmode: s("require"),
        ca_file: Value::None,
    })));
    let file = |path: Value| {
        Value::Object(Instance::SQLiteFileInput(Arc::new(SQLiteFileInput {
            path,
        })))
    };
    let other = |type_name: &str, repr: &str| Value::Other {
        type_name: type_name.to_owned(),
        repr: repr.to_owned(),
    };
    type Change = Box<dyn Fn(&mut Call)>;
    let cases: Vec<(Change, (&str, &str))> = vec![
        (
            Box::new(|c| c.route = Value::None),
            ("PIE-R1001", "route_missing"),
        ),
        (
            Box::new({
                let pg = pg.clone();
                move |c| {
                    c.route = s("postgres_rows");
                    c.access = pg.clone();
                }
            }),
            ("PIE-R1003", "route_dialect_mismatch"),
        ),
        (
            Box::new(|c| c.route = s("duckdb_arrow")),
            ("PIE-R1003", "route_dialect_mismatch"),
        ),
        (
            Box::new(|c| c.access = Value::None),
            ("PIE-R1001", "access_missing"),
        ),
        (
            Box::new({
                let pg = pg.clone();
                move |c| c.access = pg.clone()
            }),
            ("PIE-R1002", "access_type_mismatch"),
        ),
        (
            Box::new({
                let text = s(missing.to_str().expect("UTF-8"));
                move |c| c.access = text.clone()
            }),
            ("PIE-R1002", "access_type_mismatch"),
        ),
        (
            Box::new(|c| c.premise = Value::Tuple(vec![])),
            ("PIE-R1002", "premise_type_mismatch"),
        ),
        (
            Box::new(|c| c.limits = Value::None),
            ("PIE-R1001", "limits_missing"),
        ),
        (
            Box::new(|c| c.isolation = Value::None),
            ("PIE-R1001", "isolation_missing"),
        ),
        (
            Box::new(move |c| c.values = other("list", "[1]")),
            ("PIE-R1002", "values_type_mismatch"),
        ),
        (
            Box::new(|c| c.parameters = Value::Dict(vec![(int(1), int(2))])),
            ("PIE-R1002", "parameters_type_mismatch"),
        ),
        (
            Box::new(|c| c.values = Value::Tuple(vec![int(1)])),
            ("PIE-R1006", "slot_count_mismatch"),
        ),
        (
            Box::new(|c| c.parameters = dict(&[("low", int(4))])),
            ("PIE-R1006", "parameter_names_mismatch"),
        ),
        (
            Box::new(|c| c.parameters = dict(&[("low", Value::Bool(true)), ("word", s("a"))])),
            ("PIE-R1006", "parameter_value_mismatch:0:Int"),
        ),
        (
            Box::new(|c| c.parameters = dict(&[("low", int(4)), ("word", s("a\0"))])),
            ("PIE-R1006", "parameter_value_mismatch:1:Text"),
        ),
        (
            Box::new(move |c| c.access = file(Value::Bytes(b"x.db".to_vec()))),
            ("PIE-R1002", "access_not_admitted"),
        ),
        (
            Box::new(move |c| c.access = file(s(""))),
            ("PIE-R1002", "access_not_admitted"),
        ),
        (
            Box::new(move |c| c.access = file(s("a\0.db"))),
            ("PIE-R1002", "access_not_admitted"),
        ),
        (
            Box::new(move |c| c.access = file(int(7))),
            ("PIE-R1002", "access_not_admitted"),
        ),
        (
            Box::new(|c| c.isolation = s("serializable")),
            ("PIE-R1002", "isolation_not_admitted"),
        ),
        (
            Box::new(|c| c.limits = limits(|l| l.seconds = int(0))),
            ("PIE-R1002", "limits_not_admitted"),
        ),
    ];
    let _build = measured_build();
    assert!(
        Call::good(&query, &missing).run().is_ok(),
        "the good request"
    );
    for (change, (code, detail)) in &cases {
        let mut call = Call::good(&query, &missing);
        change(&mut call);
        assert_eq!(refusal(call.run()), pair(code, detail));
    }
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/postgres-project"
    );
    let example = tmp.join("example");
    std::fs::create_dir_all(&example).expect("example");
    for name in ["pietto.toml", "main.pietto", "contract.json"] {
        std::fs::copy(format!("{fixture}/{name}"), example.join(name)).expect("copy");
    }
    let postgres = compile_query(
        &s(example.to_str().expect("UTF-8")),
        &s("main.pietto"),
        &s("table"),
        &s("active_items"),
        &s("postgres"),
        &s("contract.json"),
        &s("preserve"),
        supported(),
    )
    .unwrap_or_else(|_| panic!("the example compiles"));
    assert_eq!(
        refusal(Call::good(&postgres, &missing).run()),
        pair("PIE-R1003", "route_dialect_mismatch")
    );
    // Defence 9: another platform or build is refused last, before any file.
    {
        let _machine = patch("_sqlite.platform.machine", aarch64 as fn() -> &'static str);
        assert_eq!(
            refusal(Call::good(&query, &missing).run()),
            pair("PIE-R2002", "engine_build_mismatch")
        );
    }
    fn forged() -> SQLiteBuild {
        SQLiteBuild {
            release: "3.53.1",
            ..measured()
        }
    }
    let _forged = patch(
        "sqlite.QUALIFIED_SQLITE_BUILD",
        forged as fn() -> SQLiteBuild,
    );
    assert_eq!(
        refusal(Call::good(&query, &missing).run()),
        pair("PIE-R2002", "engine_build_mismatch")
    );
    assert!(!listed(&tmp).iter().any(|name| name.starts_with("absent")));
}

/// tests/test_execution_api_sqlite_file.py::test_the_aggregates_run_in_one_snapshot_of_a_wal_file
///
/// Natively the writer's own descriptor makes the route refuse the file (`_held_elsewhere`,
/// RD-R-W9-35), where Python's test returns; the size check runs before that admission, so the
/// patched `MAX_FILE_BYTES` shows that the size counts the -wal file, and the rest runs once the
/// writer closed.
#[test]
fn test_the_aggregates_run_in_one_snapshot_of_a_wal_file() {
    let _build = measured_build();
    let tmp = scratch("wal");
    let document = contract(&[orders(&[("id", 0, i64::MAX)])]);
    let query = compiled(&tmp.join("p"), GROUPED, &document, HEADER);
    let path = tmp.join("orders.db");
    let wal = PathBuf::from(format!("{}-wal", path.display()));
    let arguments = || dict(&[("v", int(4)), ("t", s("x"))]);
    let run = || handle(&query, &path, arguments(), limits(|_| ()));
    {
        let writer = rusqlite::Connection::open(&path).expect("connect");
        writer
            .execute_batch("PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0")
            .expect("WAL");
        writer.execute_batch(SCHEMA).expect("schema");
        let sql = format!("INSERT INTO orders VALUES {}", ROWS.join(", "));
        writer
            .execute_batch(&format!("BEGIN; {sql}; COMMIT"))
            .expect("rows");
        let (main, logged) = (size(&path), size(&wal));
        assert!(logged > main);
        assert_eq!(
            coded(&failed(&run())),
            pair("PIE-R2004", "file_open_conflict")
        );
        LIMIT.set(main + logged - 1);
        let _limit = patch("_sqlite.MAX_FILE_BYTES", limit as fn() -> i64);
        assert_eq!(
            coded(&failed(&run())),
            pair("PIE-R3004", "file_size_limit_exceeded")
        );
        LIMIT.set(main + logged);
        assert_eq!(
            coded(&failed(&run())),
            pair("PIE-R2004", "file_open_conflict")
        );
    }
    // The last writer checkpointed and removed its -wal and -shm files; a read-only reader of a
    // WAL file creates them again and leaves them.
    assert_eq!(listed(&tmp), ["orders.db", "p"]);
    judged(&run(), GROUPS, GROUPED_COLUMNS, true);
    assert_eq!(
        listed(&tmp),
        ["orders.db", "orders.db-shm", "orders.db-wal", "p"]
    );
}

fn stop_checkpoint(attempt: &SQLiteAttempt) {
    let (open, checking) = {
        let s = locked(&attempt.state);
        (s.session_id.is_some(), s.checking)
    };
    if !open {
        return;
    }
    let (fire, cancelled) = STOP.with(|stop| {
        let mut stop = stop.borrow_mut();
        stop.2.push(checking);
        // The first check of the source runs before its text scan.
        let fire = if stop.0 {
            stop.2.iter().filter(|seen| **seen).count() == 2
        } else {
            !checking
        };
        (fire, stop.1)
    });
    if fire {
        if cancelled {
            // As if from another thread during the last fetch.
            cancel_handle();
        } else {
            locked(&attempt.state).deadline_expired = true;
        }
    }
}

#[test]
fn mixed_sum_checks_the_first_key_that_proves_its_partial_sums() {
    let _build = measured_build();
    let tmp = scratch("sum-keys");
    let header = HEADER.replace(
        "    price: Float",
        "    price: Float\n    by_id = unique(id)\n    by_flag = unique(ok)\n    by_note = unique(note)",
    );
    let document = contract(&[orders(&[("id", 1, 2), ("amount", -10, 10)])]);
    let rows = |name: &str, second: &str| {
        database(
            &tmp.join(name),
            &["(1, 10, 'a', 1, 1.5)", second],
            SCHEMA,
            &[],
        )
    };
    let by_id = rows("duplicate-id.db", "(1, -10, 'b', 0, 0.0)");
    let by_flag = rows("duplicate-flag.db", "(2, -10, 'b', 1, 0.0)");
    // Duplicate notes do not matter. Nullable keys do not bound row counts.
    let valid = rows("valid.db", "(2, -10, 'a', 0, 0.0)");
    let run =
        |query: &Arc<CompiledQuery>, path: &Path| handle(query, path, dict(&[]), limits(|_| ()));
    let columns = &[("s", "int64", false)];
    for (name, window) in [("group", ""), ("window", " window()")] {
        let query = compiled(
            &tmp.join(name),
            &format!("query q:\n    from orders\n    select s = sum(amount){window}\n"),
            &document,
            &header,
        );
        let facts = execution_facts(&query._template).unwrap_or_else(|_| panic!("verified"));
        assert_eq!(checked(&facts), ["orders(id, amount) unique(id)"]);
        let failed = failed(&run(&query, &by_id));
        assert_eq!(coded(&failed), pair("PIE-R2007", "source_key_duplicate"));
        let premise = FailedPremise {
            count: Some(1),
            ..FailedPremise::new("main", "orders", PremiseSubject::Key(vec!["id".to_owned()]))
        };
        assert_eq!(failed.failure.premise.as_deref(), Some(&premise));
        let expected: &[&str] = if window.is_empty() {
            &["0"]
        } else {
            &["0", "0"]
        };
        for path in [&valid, &by_flag] {
            judged(&run(&query, path), expected, columns, false);
        }
    }
    // Without a cardinality proof these declarations were never obligations.
    let positive = compiled(
        &tmp.join("positive"),
        "query q:\n    from orders\n    where amount > 0\n    select s = sum(amount)\n",
        &document,
        &header,
    );
    let facts = execution_facts(&positive._template).unwrap_or_else(|_| panic!("verified"));
    assert_eq!(checked(&facts), ["orders(amount)"]);
    judged(&run(&positive, &by_id), &["10"], columns, false);
    // A table that only an EXISTS reads gives no proof: only the FROM table's keys are checked.
    let exists = compiled(
        &tmp.join("exists"),
        "query q:\n    from orders\n    where any(c.id == orders.id for c in customers)\n    select s = sum(amount)\n",
        &contract(&[
            orders(&[("id", 1, 2), ("amount", -10, 10)]),
            entry("customers", CUSTOMER_FIELDS, &[]),
        ]),
        &format!("{header}{CUSTOMER_HEADER}"),
    );
    let facts = execution_facts(&exists._template).unwrap_or_else(|_| panic!("verified"));
    assert_eq!(
        checked(&facts),
        ["orders(id, amount) unique(id)", "customers(id)"]
    );
    let customers = |path: &Path| {
        let connection = rusqlite::Connection::open(path).expect("connect");
        connection.execute_batch(CUSTOMERS).expect("schema");
        let rows =
            "INSERT INTO customers VALUES (1, 'a', 1, 0.5), (1, 'b', 0, 1.0), (2, 'c', 0, 1.0)";
        connection.execute_batch(rows).expect("rows");
        path.to_path_buf()
    };
    judged(&run(&exists, &customers(&valid)), &["0"], columns, false);
    assert_eq!(
        coded(&failed(&run(&exists, &customers(&by_id)))),
        pair("PIE-R2007", "source_key_duplicate")
    );
}

/// The authorizer admits the relations of a statement, and the checks of each source stay.
#[test]
fn a_query_over_queries_runs_with_the_checks_of_its_sources() {
    let _build = measured_build();
    let tmp = scratch("relations");
    let header = format!("{HEADER}{CUSTOMER_HEADER}");
    let document = contract(&[
        orders(&[("id", 1, 3), ("amount", -10, 10)]),
        entry("customers", CUSTOMER_FIELDS, &[]),
    ]);
    let rows = |name: &str, third: &str| {
        let customers = ["(1, 'a', 1, 0.5)", "(2, 'b', NULL, 1.0)"];
        let path = joined_database(&tmp.join(name), &customers);
        let connection = rusqlite::Connection::open(&path).expect("connect");
        let sql = format!(
            "DELETE FROM orders; INSERT INTO orders VALUES (1, 10, 'a', 1, 1.5), \
             (2, -4, 'A', 0, 0.5), {third}"
        );
        connection.execute_batch(&sql).expect("rows");
        path
    };
    // No statement here reads `ok`, so its bad value is not checked.
    let valid = rows("valid.db", "(3, 5, NULL, 7, 2.0)");
    let duplicate = rows("duplicate.db", "(2, 5, NULL, 1, 2.0)");
    let planted = rows("planted.db", "(9, 5, NULL, 1, 2.0)");
    let below = "
query sums:
    from kept
    group by note
    select:
        note
        s = sum(amount)
        n = count()

table kept:
    from orders
    where any(k.id == orders.id for k in known) or note is None
    select:
        note
        amount
";
    let known = "\ntable known:\n    from customers\n    where id > 0\n    select id\n";
    // SQLite names `sums` alone where only its rows are read.
    let count = "query q:\n    from sums\n    select c = count()\n";
    let values = "query q(low: Int):
    from sums
    where s != low
    select:
        note
        s
        place = rank() window(order by s)
";
    let joined = "query q(low: Int):
    let other = sums
    from sums
    inner join other on same_value(other.note, sums.note)
    where other.s != low
    select:
        sums.note
        sums.s
        place = other.n
";
    let tested = "query q(low: Int):
    from sums
    where s != low and n in known and exists known
    select:
        note
        s
        place = n
";
    let c: &[(&str, &str, bool)] = &[("c", "int64", false)];
    let read: &[(&str, &str, bool)] = &[
        ("note", "string", true),
        ("s", "int64", false),
        ("place", "int64", false),
    ];
    let low = || dict(&[("low", int(6))]);
    let groups = &["'A'|-4|1", "'a'|10|3", "None|5|2"][..];
    let ones = &["'A'|-4|1", "'a'|10|1", "None|5|1"][..];
    for (name, body, limit, parameters, columns, expected) in [
        ("count", count, "", dict(&[]), c, &["3"][..]),
        ("values", values, "", low(), read, groups),
        (
            "limited",
            values,
            "    order by note, amount\n    limit 3\n",
            low(),
            read,
            groups,
        ),
        ("joined", joined, "", low(), read, ones),
        ("tested", tested, "", low(), read, ones),
    ] {
        let body = format!("{body}{below}{limit}{known}");
        let query = compiled(&tmp.join(name), &body, &document, &header);
        let facts = execution_facts(&query._template).unwrap_or_else(|_| panic!("verified"));
        assert_eq!((facts.sources.len(), facts.relations), (2, 3));
        let verified = ExecutionLimits::default().verified();
        let verified = verified.unwrap_or_else(|_| panic!("limits"));
        let attempt = SQLiteAttempt::new(facts.clone(), PyStr::from("x.db"), vec![], verified);
        let admits = |arg1, arg2, database, inner| {
            let action = rusqlite::ffi::SQLITE_READ;
            let call = AuthCall {
                action,
                arg1: Some(arg1),
                arg2: Some(arg2),
                database,
                inner,
            };
            SQLiteAttempt::_authorize(&attempt.state, &facts, &call)
        };
        assert!(admits("q1", "", None, None));
        assert!(admits("orders", "note", Some("main"), Some("q0")));
        assert!(!admits("q3", "", None, None));
        assert!(!admits("q1", "", Some("main"), None));
        assert!(!admits("q1", "note", None, None));
        assert!(!admits("orders", "note", Some("main"), Some("q3")));
        let run = |path: &Path| handle(&query, path, parameters.clone(), limits(|_| ()));
        judged(&run(&valid), expected, columns, false);
        assert_eq!(
            coded(&failed(&run(&planted))),
            pair("PIE-R2007", "source_value_out_of_range")
        );
        // A unique id bounds the partial sums, wherever the sum stands; so does a limit, whose
        // tied rows are equal here. The count leaves the sum out, and relies on no key.
        if limit.is_empty() && name != "count" {
            assert_eq!(
                coded(&failed(&run(&duplicate))),
                pair("PIE-R2007", "source_key_duplicate")
            );
        } else {
            judged(&run(&duplicate), expected, columns, false);
        }
    }
}

/// tests/test_execution_api_sqlite_file.py::test_an_any_reads_its_checked_source_through_exists
#[test]
fn test_an_any_reads_its_checked_source_through_exists() {
    let _build = measured_build();
    let tmp = scratch("exists");
    let body = "query q:
    from orders
    where any(c.id == orders.id and c.vip for c in customers) or not any(c.id == orders.id for c in customers)
    select:
        id
        known = any(c.id == orders.id for c in customers)
";
    let header = format!("{HEADER}{CUSTOMER_HEADER}");
    let query = compiled(&tmp.join("p"), body, &contract(&joined_contract()), &header);
    let path = joined_database(
        &tmp.join("a.db"),
        &["(1, 'a', 1, 0.5)", "(3, 'b', NULL, 1.0)"],
    );
    let columns = &[("id", "int64", false), ("known", "bool", false)];
    let run = |path: &Path| handle(&query, path, dict(&[]), limits(|_| ()));
    judged(&run(&path), &["1|True", "2|False"], columns, false);
    // The table that only an EXISTS reads is checked as each source is.
    let planted = joined_database(&tmp.join("b.db"), &["(1, 'a', 2, 0.5)"]);
    assert_eq!(
        coded(&failed(&run(&planted))),
        pair("PIE-R2007", "source_value_out_of_range")
    );
    // The first row outside the contract tells a NULL in a non-null field from another value.
    for (name, rows, detail) in [
        (
            "null",
            "(NULL, 'a', 1, 0.5), (2, 'b', 2, 0.5)",
            "source_null_found",
        ),
        (
            "value",
            "(1, 'a', 2, 0.5), (NULL, 'b', 1, 0.5)",
            "source_value_out_of_range",
        ),
    ] {
        let path = database(&tmp.join(name), ROWS, SCHEMA, &[]);
        let connection = rusqlite::Connection::open(&path).expect("connect");
        let nullable = CUSTOMERS.replace("id INTEGER NOT NULL", "id INTEGER");
        let sql = format!("{nullable}; INSERT INTO customers VALUES {rows}");
        connection.execute_batch(&sql).expect("rows");
        // The route refuses a file that this process holds open.
        drop(connection);
        assert_eq!(coded(&failed(&run(&path))), pair("PIE-R2007", detail));
    }
}

/// tests/test_execution_api_sqlite_file.py::test_a_stop_between_fetches_still_rolls_back
#[test]
fn test_a_stop_between_fetches_still_rolls_back() {
    let _build = measured_build();
    for stage in ["source", "query"] {
        for end in ["DEADLINE", "CANCELLED"] {
            let tmp = scratch("stop");
            let mut rows = ROWS.to_vec();
            rows.extend(["(4, 9, 'a', 0, 0.0)", "(5, 9, 'a', 1, 0.25)"]);
            let path = database(&tmp.join("orders.db"), &rows, SCHEMA, &[]);
            let query = filtered(&tmp.join("p"));
            let parameters = dict(&[("low", int(0)), ("word", s("a"))]);
            let handle = handle(&query, &path, parameters, limits(|_| ()));
            HANDLE.with(|h| *h.borrow_mut() = Some(handle.clone()));
            STOP.with(|stop| *stop.borrow_mut() = (stage == "source", end == "CANCELLED", vec![]));
            let _fetch = patch("_sqlite.FETCH_ROWS", one as fn() -> i64);
            let _spy = patch(
                "SQLiteAttempt._checkpoint",
                stop_checkpoint as fn(&SQLiteAttempt),
            );
            let failure = failed(&handle);
            let want = if end == "DEADLINE" {
                "PIE-R3001"
            } else {
                "PIE-R3009"
            };
            assert_eq!(failure.failure.code, want, "{stage} {end}");
            let outcome = handle.outcome();
            assert_eq!(
                (
                    outcome.end.as_str(),
                    outcome.transaction.as_str(),
                    outcome.cleanup.as_str()
                ),
                (end, "ROLLBACK_ACK", "CLOSED"),
                "{stage} {end}"
            );
            assert!(outcome.cleanup_failures.is_empty() && outcome.cancel_sent);
            let last = STOP.with(|stop| stop.borrow().2.last().copied());
            assert_eq!(last, Some(stage == "source"), "{stage} {end}");
            HANDLE.with(|h| *h.borrow_mut() = None);
        }
    }
}

fn writer_checkpoint(attempt: &SQLiteAttempt) {
    if locked(&attempt.state).session_id.is_none() {
        return;
    }
    WRITER.with(|writer| {
        let mut writer = writer.borrow_mut();
        if !writer.1.is_empty() {
            return;
        }
        let written = (|| -> rusqlite::Result<()> {
            let connection = rusqlite::Connection::open(&writer.0)?;
            connection.busy_timeout(std::time::Duration::ZERO)?;
            let kind = "SELECT type FROM sqlite_schema WHERE name = 'orders'";
            let kind: String = connection.query_row(kind, [], |row| row.get(0))?;
            connection.execute_batch(&format!("DROP {kind} orders"))?;
            connection.execute_batch(TYPED)?;
            connection
                .execute_batch("BEGIN; INSERT INTO orders VALUES (1, 'x', 'a', 2, 'y'); COMMIT")
        })();
        let write = match written {
            Ok(()) => "COMMIT".to_owned(),
            Err(rusqlite::Error::SqliteFailure(error, _)) => error.extended_code.to_string(),
            Err(other) => panic!("{other}"),
        };
        writer.1.push(write);
    });
}

/// tests/test_execution_api_sqlite_file.py::test_a_writer_during_the_attempt_changes_nothing_it_reads
#[test]
fn test_a_writer_during_the_attempt_changes_nothing_it_reads() {
    let _build = measured_build();
    for (mode, view) in [
        ("delete", false),
        ("wal", false),
        ("delete", true),
        ("wal", true),
    ] {
        let tmp = scratch("writer");
        let path = database(
            &tmp.join("orders.db"),
            ROWS,
            SCHEMA,
            &[&format!("PRAGMA journal_mode = {mode}")],
        );
        if view {
            let connection = rusqlite::Connection::open(&path).expect("connect");
            let below = "ALTER TABLE orders RENAME TO stored;
                CREATE VIEW orders AS SELECT * FROM stored WHERE id > 0";
            connection.execute_batch(below).expect("view");
        }
        let query = filtered(&tmp.join("p"));
        WRITER.with(|writer| *writer.borrow_mut() = (path.clone(), vec![]));
        {
            let _spy = patch(
                "SQLiteAttempt._checkpoint",
                writer_checkpoint as fn(&SQLiteAttempt),
            );
            judged(
                &handle(&query, &path, arguments(), limits(|_| ())),
                &[FIRST],
                COLUMNS,
                true,
            );
        }
        let writes = WRITER.with(|writer| writer.borrow().1.clone());
        let next = handle(&query, &path, arguments(), limits(|_| ()));
        if mode == "delete" {
            assert_eq!(writes, ["5"], "SQLITE_BUSY");
            judged(&next, &[FIRST], COLUMNS, true);
        } else {
            assert_eq!(writes, ["COMMIT"]);
            // The writer's table is not STRICT and keeps the text in `amount`.
            assert_eq!(
                coded(&failed(&next)),
                pair("PIE-R2007", "source_value_out_of_range")
            );
        }
    }
}

/// tests/test_execution_api_sqlite_file.py::test_the_file_and_row_limits_refuse_before_the_statement
#[test]
fn test_the_file_and_row_limits_refuse_before_the_statement() {
    let _build = measured_build();
    for (name, detail) in [
        ("_sqlite.MAX_SOURCE_ROWS", "source_row_limit_exceeded"),
        ("_sqlite.MAX_FILE_BYTES", "file_size_limit_exceeded"),
    ] {
        let tmp = scratch("limits");
        let path = database(&tmp.join("orders.db"), ROWS, SCHEMA, &[]);
        let query = filtered(&tmp.join("p"));
        let bound = if name.ends_with("ROWS") {
            ROWS.len() as i64 - 1
        } else {
            size(&path) - 1
        };
        let _limit = patch(name, limit as fn() -> i64);
        LIMIT.set(bound);
        let run = || handle(&query, &path, arguments(), limits(|_| ()));
        assert_eq!(coded(&failed(&run())), pair("PIE-R3004", detail));
        LIMIT.set(bound + 1);
        judged(&run(), &[FIRST], COLUMNS, true);
    }
}

fn counted(rows: usize) {
    READ.with(|read| read.borrow_mut().push(rows));
}

/// tests/test_execution_api_sqlite_file.py::test_a_joined_read_stops_after_the_batch_that_crosses_the_limits
#[test]
fn test_a_joined_read_stops_after_the_batch_that_crosses_the_limits() {
    let _build = measured_build();
    let tmp = scratch("joined");
    // Each order matches every customer of its `ok`: the JOIN fans out.
    let body = JOINED.replace("orders.id == c.id", "orders.ok == c.vip");
    let header = format!("{HEADER}{CUSTOMER_HEADER}");
    let query = compiled(
        &tmp.join("p"),
        &body,
        &contract(&joined_contract()),
        &header,
    );
    let customers = ["(1, 'a', 1, 0.5)", "(2, 'b', 1, 1.0)", "(3, 'c', 0, 1.5)"];
    let path = joined_database(&tmp.join("joined.db"), &customers);
    let _spy = patch("results.bind_result", counted as fn(usize));
    // The read measures each batch as delivery does: two batches' bytes exactly, and the third
    // crosses.
    let single = handle(&query, &path, dict(&[]), limits(|l| l.batch_rows = int(1)));
    single.__enter__().expect("open");
    let mut charges = Vec::new();
    while let Some(batch) = single.__next__().expect("a batch") {
        charges.push(nbytes(&batch.__arrow_c_array__().expect("a batch")) as i64);
    }
    assert!(!single.__exit__(None));
    assert_eq!(charges.len(), 5);
    let cases: [(i64, LimitsEdit, Vec<usize>); 4] = [
        (
            1,
            Box::new(|l| {
                l.batch_rows = int(1);
                l.max_rows = int(2);
            }),
            vec![1, 1],
        ),
        (
            2,
            Box::new(|l| {
                l.batch_rows = int(2);
                l.max_bytes = int(1);
            }),
            vec![],
        ),
        (
            1,
            Box::new({
                let two = charges[0] + charges[1];
                move |l| {
                    l.batch_rows = int(1);
                    l.max_bytes = int(two);
                }
            }),
            vec![1, 1],
        ),
        (
            1,
            Box::new(|l| {
                l.batch_rows = int(1);
                l.batch_bytes = int(1);
            }),
            vec![],
        ),
    ];
    for (batch_rows, edit, delivered) in cases {
        READ.with(|read| read.borrow_mut().clear());
        let handle = handle(&query, &path, dict(&[]), limits(edit));
        let mut sizes = Vec::new();
        let run = (|| -> Result<(), ExecutionError> {
            handle.__enter__()?;
            while let Some(batch) = handle.__next__()? {
                sizes.push(batch.__arrow_c_array__().expect("a batch").num_rows());
            }
            Ok(())
        })();
        let Err(ExecutionError::AttemptFailed(refused)) = run else {
            panic!("the limits did not refuse")
        };
        handle.__exit__(Some(("AttemptFailed", true)));
        assert_eq!(refused.failure.code, "PIE-R3004");
        assert_eq!(sizes, delivered);
        // The read stopped with the batch that delivery refused.
        let read = READ.with(|read| read.borrow().clone());
        assert_eq!(read, vec![batch_rows as usize; delivered.len() + 1]);
    }
    judged(
        &handle(&query, &path, dict(&[]), limits(|_| ())),
        &["1|'a'", "1|'b'", "2|'c'", "3|'a'", "3|'b'"],
        JOINED_COLUMNS,
        false,
    );
}

/// A chunk takes far more memory than a row, so a read in batches of one row keeps few of them.
#[test]
fn a_read_in_batches_of_one_row_keeps_few_chunks() {
    use pietto_execution::execution::_handle::_handle;

    let _build = measured_build();
    let tmp = scratch("chunks");
    let note = |n: i64| match n % 3 {
        0 => "NULL".to_owned(),
        _ => format!("'{n}'"),
    };
    let stored: Vec<String> = (0..70)
        .map(|n| format!("({n}, {n}, {}, {}, {n}.5)", note(n), n % 2))
        .collect();
    let stored: Vec<&str> = stored.iter().map(String::as_str).collect();
    let path = database(&tmp.join("orders.db"), &stored, SCHEMA, &[]);
    let body = "query q:\n    union all orders, orders\n";
    let query = compiled(&tmp.join("p"), body, &contract(&[orders(&[])]), HEADER);
    let facts = execution_facts(&query._template).unwrap_or_else(|_| panic!("verified"));
    let limits = ExecutionLimits {
        batch_rows: int(1),
        ..ExecutionLimits::default()
    };
    let attempt = Arc::new(SQLiteAttempt::new(
        facts,
        PyStr::from(path.to_str().expect("UTF-8")),
        vec![],
        limits.verified().unwrap_or_else(|_| panic!("limits")),
    ));
    let handle = _handle(attempt.clone(), "sqlite_file");
    handle
        .__enter__()
        .unwrap_or_else(|error| panic!("open: {}", described(&error)));
    let chunks: Vec<usize> = {
        let batches = attempt._batches.lock().expect("no panic");
        let table = batches.as_ref().and_then(|batches| batches._table.as_ref());
        let chunks = &table.expect("a result").batches;
        chunks.iter().map(|chunk| chunk.num_rows()).collect()
    };
    assert_eq!(chunks, [vec![32; 4], vec![1; 12]].concat());
    // Each batch is still one row, with the rows of the file in their order.
    let mut got = Vec::new();
    while let Some(batch) =
        (handle.__next__()).unwrap_or_else(|error| panic!("a batch: {}", described(&error)))
    {
        let rows = rows_of(&batch.__arrow_c_array__().expect("a batch"));
        assert_eq!(rows.len(), 1);
        got.extend(rows);
    }
    assert!(!handle.__exit__(None));
    let row = |n: i64| {
        let ok = if n % 2 == 1 { "True" } else { "False" };
        format!("{n}|{n}|{}|{ok}|{n}.5", note(n).replace("NULL", "None"))
    };
    assert_eq!(got, (0..70).chain(0..70).map(row).collect::<Vec<_>>());
}

/// `_armed(react)`: the deadline check answers `react` once the session holds its snapshot.
fn armed_deadline(state: &Arc<Mutex<AttemptState>>) -> bool {
    locked(state).session_id.is_some()
}

fn armed_cancel(state: &Arc<Mutex<AttemptState>>) -> bool {
    let open = locked(state).session_id.is_some();
    if open {
        cancel_handle();
    }
    false
}

/// `_armed`'s patches: every SQLite step calls the progress handler, and `react` runs as the
/// deadline check.
fn armed(react: fn(&Arc<Mutex<AttemptState>>) -> bool) -> (Patch, Patch) {
    (
        patch("_sqlite.PROGRESS_STEPS", one as fn() -> i64),
        patch("SQLiteAttempt._expired", react),
    )
}

/// A recursive CTE belongs to one statement, including on a deadline during its execution.
#[test]
fn a_walk_releases_its_recursive_relation_on_success_and_interrupt() {
    use pietto_execution::execution::_handle::_handle;
    use rusqlite::ffi::{SQLITE_READ, SQLITE_RECURSIVE, SQLITE_SELECT};

    fn callbacks(attempt: &SQLiteAttempt, active: bool) {
        let name = attempt
            .facts
            .recursive_relation
            .expect("a recursive relation");
        let inner = Some(name);
        let admits = |action, inner, arg1, arg2, database| {
            let call = AuthCall {
                action,
                inner,
                arg1,
                arg2,
                database,
            };
            SQLiteAttempt::_authorize(&attempt.state, &attempt.facts, &call)
        };
        // The recursion's own SELECTs and steps, and the rows of a source that it reads by the
        // rowid alone. Even a checked column is read by its source SELECT, never by the recursion.
        let (bare, rows) = ((None, None, None), (Some("orders"), Some(""), Some("main")));
        let names = ["", "orders", "id", name, "customers", "sum"].map(Some);
        let names = [&[None][..], &names].concat();
        for action in -1..=SQLITE_RECURSIVE {
            let admitted = match action {
                SQLITE_SELECT | SQLITE_RECURSIVE => Some(bare),
                SQLITE_READ => Some(rows),
                _ => None,
            };
            for &first in &names {
                for &second in &names {
                    for database in [None, Some("main"), Some("temp")] {
                        let call = (first, second, database);
                        let admits = |inner| admits(action, inner, first, second, database);
                        let wanted = active && admitted == Some(call);
                        assert_eq!(admits(inner), wanted, "{action} {call:?}");
                        assert!(!admits(Some("other")), "{action} {call:?}");
                        // Another relation of the statement can read the rows of the recursion.
                        if first == inner {
                            let read = (SQLITE_READ, (inner, Some(""), None));
                            let wanted = active && (action, call) == read;
                            assert_eq!(admits(Some("q0")), wanted, "{action} {call:?}");
                        }
                    }
                }
            }
        }
    }
    thread_local! {
        static OBSERVED: Cell<bool> = const { Cell::new(false) };
    }
    fn reading(attempt: &SQLiteAttempt) {
        if locked(&attempt.state).recursive_relation.is_some() {
            callbacks(attempt, true);
            OBSERVED.set(true);
        }
    }

    let _build = measured_build();
    let tmp = scratch("walk");
    // The anchor and one end of the step are a column, and the rowid.
    let rowid = SCHEMA.replacen("id INTEGER NOT NULL", "id INTEGER PRIMARY KEY", 1);
    let paths = [("column", SCHEMA), ("rowid", &rowid)]
        .map(|(name, schema)| database(&tmp.join(name), ROWS, schema, &[]));
    let facts = ["distinct", "distinct as distances"].map(|mode| {
        let body = format!(
            "query q:
    let walk:
        recursive union {mode}:
            anchor orders.id
            step orders.id, orders.amount
    from walk
    select n = count()
"
        );
        let query = compiled(&tmp.join(mode), &body, &contract(&[orders(&[])]), HEADER);
        execution_facts(&query._template).unwrap_or_else(|_| panic!("verified"))
    });
    let runs = (facts.iter()).flat_map(|facts| paths.iter().map(move |path| (facts, path)));
    for ((facts, path), interrupt) in runs.flat_map(|run| [(run, false), (run, true)]) {
        OBSERVED.set(false);
        let limits = ExecutionLimits::default()
            .verified()
            .unwrap_or_else(|_| panic!("limits"));
        let attempt = Arc::new(SQLiteAttempt::new(
            facts.clone(),
            PyStr::from(path.to_str().expect("UTF-8")),
            vec![],
            limits,
        ));
        let handle = _handle(attempt.clone(), "sqlite_file");
        callbacks(&attempt, false);
        if interrupt {
            let _armed = armed(|state| locked(state).recursive_relation.is_some());
            assert_eq!(failed(&handle).failure.code, "PIE-R3001");
            assert_eq!(handle.outcome().transaction, "ROLLBACK_ACK");
        } else {
            let _read = patch("SQLiteAttempt._checkpoint", reading as fn(&SQLiteAttempt));
            judged(&handle, &["6"], &[("n", "int64", false)], false);
            assert!(OBSERVED.get());
            assert_eq!(handle.outcome().transaction, "COMMIT_ACK");
        }
        assert!(locked(&attempt.state).recursive_relation.is_none());
        callbacks(&attempt, false);
    }
}

/// tests/test_execution_api_sqlite_file.py::test_the_deadline_interrupts_a_running_statement
#[test]
fn test_the_deadline_interrupts_a_running_statement() {
    let _build = measured_build();
    let tmp = scratch("deadline");
    let path = database(&tmp.join("orders.db"), ROWS, SCHEMA, &[]);
    let query = filtered(&tmp.join("p"));
    let handle = handle(&query, &path, arguments(), limits(|_| ()));
    let _armed = armed(armed_deadline);
    assert_eq!(
        coded(&failed(&handle)),
        pair("PIE-R3001", "engine_call_failed:9")
    );
    let outcome = handle.outcome();
    assert_eq!(
        (
            outcome.end.as_str(),
            outcome.transaction.as_str(),
            outcome.cleanup.as_str()
        ),
        ("DEADLINE", "ROLLBACK_ACK", "CLOSED")
    );
    assert!(outcome.deadline_expired && outcome.cancel_sent);
}

/// tests/test_execution_api_sqlite_file.py::test_cancel_interrupts_a_running_statement
#[test]
fn test_cancel_interrupts_a_running_statement() {
    let _build = measured_build();
    let tmp = scratch("cancel");
    let path = database(&tmp.join("orders.db"), ROWS, SCHEMA, &[]);
    let query = filtered(&tmp.join("p"));
    let handle = handle(&query, &path, arguments(), limits(|_| ()));
    HANDLE.with(|h| *h.borrow_mut() = Some(handle.clone()));
    let _armed = armed(armed_cancel);
    assert_eq!(failed(&handle).failure.code, "PIE-R3009");
    let outcome = handle.outcome();
    assert!(outcome.end == "CANCELLED" && !outcome.deadline_expired);
    assert!(outcome.cancel_requested && outcome.cancel_sent && outcome.cancel_observed);
    assert_eq!(outcome.transaction, "ROLLBACK_ACK");
    HANDLE.with(|h| *h.borrow_mut() = None);
}

/// An open error past the deadline that is no SQLITE_BUSY stays a failure: 0.2.3 records the
/// deadline's cancel only for `code & 0xFF == 5 and self._expired()` (py `execution/_sqlite.py`
/// 726). Here the deadline check answers true from the snapshot on, and the source's expression
/// index is refused before any checkpoint or progress step asks it.
#[test]
fn a_source_refused_past_the_deadline_is_a_failure() {
    let _build = measured_build();
    let tmp = scratch("late-refusal");
    let path = database(&tmp.join("orders.db"), ROWS, SCHEMA, &[]);
    (rusqlite::Connection::open(&path).expect("connect"))
        .execute_batch("CREATE INDEX doubled ON orders (amount * 2)")
        .expect("index");
    let query = filtered(&tmp.join("p"));
    let handle = handle(&query, &path, arguments(), limits(|_| ()));
    let _expired = patch(
        "SQLiteAttempt._expired",
        armed_deadline as fn(&Arc<Mutex<AttemptState>>) -> bool,
    );
    assert_eq!(
        coded(&failed(&handle)),
        pair("PIE-R2007", "source_object_mismatch")
    );
    let outcome = handle.outcome();
    assert_eq!(
        (
            outcome.end.as_str(),
            outcome.deadline_expired,
            outcome.cancel_requested
        ),
        ("FAILED", false, false)
    );
}

/// Marks a child run of [`a_lock_released_before_a_far_deadline_is_waited_for`] that holds the
/// file's lock until its input ends: a writer in this process would make the native route refuse
/// `SQLITE_FILE_IN_PROCESS` (two SQLite copies in one process drop each other's locks).
const LOCKER: &str = "PIETTO_FORGE_SQLITE_LOCKER";

/// A child process that holds the exclusive lock of `path` until its standard input closes.
fn locker(path: &Path) -> std::process::Child {
    use std::io::BufRead;
    let mut locker = std::process::Command::new(std::env::current_exe().expect("test binary"))
        .env(LOCKER, path)
        .args([
            "--exact",
            "--nocapture",
            "--test-threads=1",
            "forge_l5fp_exec2::test_execution_api_sqlite_file::\
             a_lock_released_before_a_far_deadline_is_waited_for",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("the locker");
    let stdout = locker.stdout.as_mut().expect("its stdout");
    let mut lines = std::io::BufReader::new(stdout).lines();
    // libtest prints the child's line after its `test ... ` prefix.
    assert!(
        lines.any(|line| line.expect("a line").ends_with("LOCKED")),
        "the locker never locked"
    );
    locker
}

/// A time limit past `2**31 - 1` ms still waits for a writer's lock: 0.2.3 sets `PRAGMA
/// busy_timeout = min(2**31 - 1, ...)` and delivers the row once the writer commits
/// (`stage2/prep/mutgap-core3/oracle_sqlite.py`: rows 1, COMPLETE after 0.4 s). SQLite reads a
/// busy timeout past `i32::MAX` as 0, which fails at once with SQLITE_BUSY.
#[test]
fn a_lock_released_before_a_far_deadline_is_waited_for() {
    if let Some(path) = std::env::var_os(LOCKER) {
        let writer = rusqlite::Connection::open(path).expect("the writer");
        writer.execute_batch("BEGIN EXCLUSIVE").expect("the lock");
        println!("LOCKED");
        let _ = std::io::stdin().read_line(&mut String::new());
        writer.execute_batch("COMMIT").expect("the release");
        return;
    }
    let _build = measured_build();
    let tmp = scratch("far-deadline");
    let path = database(&tmp.join("orders.db"), ROWS, SCHEMA, &[]);
    let query = filtered(&tmp.join("p"));
    let far = limits(|l| l.seconds = int(30 * 86_400));
    let handle = handle(&query, &path, arguments(), far);
    let mut locker = locker(&path);
    let held = locker.stdin.take();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        drop(held);
    });
    judged(&handle, &[FIRST], COLUMNS, true);
    release.join().expect("the release");
    assert!(locker.wait().expect("the locker").success());
    assert_eq!(handle.outcome().end, "COMPLETE");
}

thread_local! {
    /// How often the attempt looked at its deadline while it waited for the lock.
    static WAITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The deadline check of an attempt that waits for the file's lock: its second look cancels.
fn waiting_cancel(state: &Arc<Mutex<AttemptState>>) -> bool {
    if locked(state).transaction == "UNKNOWN" {
        WAITS.set(WAITS.get() + 1);
        if WAITS.get() == 2 {
            cancel_handle();
        }
    }
    false
}

/// A cancel ends an attempt that waits for the lock of another process: SQLite's own busy wait
/// looks at none, so one wait to the deadline would end only there, `FAILED`.
#[test]
fn a_cancel_ends_the_wait_for_a_lock() {
    let _build = measured_build();
    let tmp = scratch("locked-cancel");
    let path = database(&tmp.join("orders.db"), ROWS, SCHEMA, &[]);
    let query = filtered(&tmp.join("p"));
    let handle = handle(&query, &path, arguments(), limits(|_| ()));
    HANDLE.with(|h| *h.borrow_mut() = Some(handle.clone()));
    let mut locker = locker(&path);
    let waiting = patch(
        "SQLiteAttempt._expired",
        waiting_cancel as fn(&Arc<Mutex<AttemptState>>) -> bool,
    );
    assert_eq!(failed(&handle).failure.code, "PIE-R3009");
    drop(waiting);
    assert!(WAITS.get() < 5, "it waited on: {} looks", WAITS.get());
    assert_eq!(
        locker.try_wait().expect("the locker"),
        None,
        "the lock is held"
    );
    let outcome = handle.outcome();
    assert!(outcome.end == "CANCELLED" && !outcome.deadline_expired);
    HANDLE.with(|h| *h.borrow_mut() = None);
    drop(locker.stdin.take());
    assert!(locker.wait().expect("the locker").success());
}

/// `Ignoring`: a library that ignored the request for defensive mode.
fn ignoring(connection: &Connection) {
    connection.setconfig(Config::Defensive, false).unwrap();
}

/// tests/test_execution_api_sqlite_file.py::test_a_setting_that_does_not_read_back_is_refused
///
/// l5tgaps (F18): `Ignoring` is the `_sqlite.sqlite3.connect` spy, which turns defensive mode
/// back off before Defence 2 reads it back.
#[test]
fn test_a_setting_that_does_not_read_back_is_refused() {
    let _build = measured_build();
    let tmp = scratch("ignoring");
    let path = database(&tmp.join("orders.db"), ROWS, SCHEMA, &[]);
    let query = filtered(&tmp.join("p"));
    let handle = handle(&query, &path, arguments(), limits(|_| ()));
    let _ignoring = patch("_sqlite.sqlite3.connect", ignoring as fn(&Connection));
    let failed = failed(&handle);
    assert_eq!(
        coded(&failed),
        pair("PIE-R2006", "session_setting_mismatch")
    );
    let cleanup = failed.outcome.as_ref().map(|o| o.cleanup.clone());
    assert_eq!(cleanup.as_deref(), Some("CLOSED"));
}

/// DBCONFIG, then each PRAGMA's rows.
type Hardened = (Vec<bool>, Vec<Vec<Vec<Sql>>>);

thread_local! {
    /// What `recording` read on the route's own session.
    static HARDENED: RefCell<Option<Hardened>> = const { RefCell::new(None) };
}

/// `Recording`: the session's DBCONFIG and PRAGMAs as the route set them.
fn recording(connection: &Connection) {
    let session = connection.session().unwrap();
    let config = [
        Config::Defensive,
        Config::TrustedSchema,
        Config::EnableLoadExtension,
    ]
    .map(|option| connection.getconfig(option).unwrap());
    let pragmas = ["cell_size_check", "mmap_size", "query_only"]
        .map(|pragma| session.fetchall(&format!("PRAGMA {pragma}"), &[]).unwrap());
    HARDENED.set(Some((Vec::from(config), Vec::from(pragmas))));
}

/// tests/test_execution_api_sqlite_file.py::test_the_session_is_hardened_and_checks_before_it_reads
///
/// l5tgaps (F18): the configuration and the PRAGMAs read back on the route's own session (the
/// `_sqlite.sqlite3.connect` spy). The statement trace and `connect`'s keywords are Python's
/// `sqlite3` surface, which the native route does not have; `sqlite_oracle` holds the URI.
#[test]
fn test_the_session_is_hardened_and_checks_before_it_reads() {
    let _build = measured_build();
    let tmp = scratch("hardened");
    let path = database(&tmp.join("orders.db"), ROWS, SCHEMA, &[]);
    let query = filtered(&tmp.join("p"));
    let handle = handle(&query, &path, arguments(), limits(|_| ()));
    let _recording = patch("_sqlite.sqlite3.connect", recording as fn(&Connection));
    judged(&handle, &[FIRST], COLUMNS, false);
    let rows = |n: i64| vec![vec![Sql::Int(n.into())]];
    assert_eq!(
        HARDENED.take(),
        Some((vec![true, false, false], vec![rows(1), rows(0), rows(1)]))
    );
}

/// The authorizer refuses a read of any other column, so each statement also runs on an empty file.
#[test]
fn the_facts_hold_the_fields_that_the_statement_reads() {
    let _build = measured_build();
    let tmp = scratch("reads");
    let empty = database(&tmp.join("e.db"), &[], SCHEMA, &[CUSTOMERS]);
    let wide = "table t:\n    from orders\n    where amount > 0\n    select id, note, ok, price\n";
    let header = format!("{HEADER}{CUSTOMER_HEADER}{wide}");
    let join = "    from orders\n    let c = customers\n    inner join c on orders.id == c.id\n";
    for (name, body, expected) in [
        (
            "count",
            "query q:\n    from orders\n    select n = count()\n".to_owned(),
            vec!["orders()"],
        ),
        (
            "filter",
            "query q:\n    from orders\n    where price > 0.0\n    select id\n    order by note, id\n".to_owned(),
            vec!["orders(id, note, price)"],
        ),
        (
            "stage",
            "query q:\n    from t\n    select n = count(note)\n".to_owned(),
            vec!["orders(amount, note)"],
        ),
        (
            "window",
            "query q:\n    from orders\n    select:\n        ok\n        r = rank() window(order by amount)\n"
                .to_owned(),
            vec!["orders(amount, ok)"],
        ),
        (
            "any",
            "query q:\n    from orders\n    where any(c.id == orders.id and c.vip for c in customers)\n    select n = count()\n"
                .to_owned(),
            vec!["orders(id)", "customers(id, vip)"],
        ),
        (
            "join",
            format!("query q:\n{join}    select orders.note\n"),
            vec!["orders(id, note)", "customers(id)"],
        ),
        (
            "joined aggregate",
            format!("query q:\n{join}    select s = sum(orders.amount)\n"),
            vec!["orders(id, amount)", "customers(id) unique(id)"],
        ),
        (
            "ranked",
            "query q:\n    from customers\n    select n = first(name, order by id)\n".to_owned(),
            vec!["customers(id, name) unique(id)"],
        ),
    ] {
        let narrow = orders(&[("amount", 0, 100)]);
        let document = contract(&[narrow, entry("customers", CUSTOMER_FIELDS, &[])]);
        let query = compiled(&tmp.join(name), &body, &document, &header);
        let facts = execution_facts(&query._template).unwrap_or_else(|_| panic!("facts"));
        assert_eq!(checked(&facts), expected, "{name}");
        let run = handle(&query, &empty, dict(&[]), limits(|_| ()));
        run.__enter__()
            .unwrap_or_else(|error| panic!("{name}: {}", described(&error)));
        assert!(!run.__exit__(None));
    }
}

/// A NULL, another value or another type in a field that the statement does not read changes
/// nothing; the same in a field that it reads ends the attempt.
#[test]
fn a_field_that_the_statement_does_not_read_is_not_checked() {
    let _build = measured_build();
    let tmp = scratch("unread");
    let body = |field: &str| format!("query q:\n    from orders\n    select {field}\n");
    let read = |field: &str| {
        let document = contract(&[orders(&[("amount", 0, 10)])]);
        compiled(&tmp.join(field), &body(field), &document, HEADER)
    };
    let schema = "CREATE TABLE orders (id INTEGER, amount INTEGER, ok INTEGER, price TEXT) STRICT";
    let path = database(
        &tmp.join("o.db"),
        &["(1, NULL, 2, 'x')", "(2, 99, 1, NULL)"],
        schema,
        &[],
    );
    let run = |field: &str| handle(&read(field), &path, dict(&[]), limits(|_| ()));
    judged(&run("id"), &["1", "2"], &[("id", "int64", false)], false);
    for (field, detail) in [
        ("amount", "source_null_found"),
        ("ok", "source_value_out_of_range"),
        ("price", "source_column_type_mismatch"),
        ("note", "source_column_missing"),
    ] {
        assert_eq!(
            coded(&failed(&run(field))),
            pair("PIE-R2007", detail),
            "{field}"
        );
    }
}

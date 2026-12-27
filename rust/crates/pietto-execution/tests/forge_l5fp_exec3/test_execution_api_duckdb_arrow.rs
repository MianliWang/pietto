//! `tests/test_execution_api_duckdb_arrow.py` (base `c32efdd`): the `duckdb_arrow` route's
//! request checks, the owned capture and the attempt's lifecycle under Python's stand-ins.
//! The projects are `_pietto_sql_duckdb`'s (`tests/fixtures/forge_l5fp_exec3_duckdb.json`,
//! `stage2/prep/l5fp-exec3/dump_duckdb.py`); the tables are arrow-rs batches behind a
//! `CallerTable` (the caller's PyArrow table as the shell hands it over).
//!
//! Python's `monkeypatch` of the route's names is `forge_hooks::patch` under the same name
//! (`_duckdb.READ_BACK`, ...); its recording driver `_recorded` and the hooks on an attempt's
//! connection, reader and checkpoint are the attempt's `forge` seam (feature `forge-hooks`,
//! dev-dependency only). The attempt is `_duckdb::prepare`'s, wrapped by `_handle` as
//! `execute()` wraps it, so a test holds `handle._owner`. The cells that open a session need
//! the bundled engine: `cargo test -p pietto-execution --features duckdb`.
//!
//! Recorded differences (R-W9-32 and the shell's): the engine is Rust-owned, so the package's
//! `python_enable_replacements`/`python_scan_all_frames` rows are absent, never set; the shell
//! answers the distribution and module-origin checks (`PIN_CHECK`), so a shadowed `_duckdb`
//! is the shell's refusal, here its answer; `pietto_running` (an endless Arrow stream the
//! engine pulls from Python) is a statement over `range` that runs until interrupted.

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use arrow_array::{
    Array, ArrayRef, BooleanArray, Float64Array, Int64Array, RecordBatch, StringArray,
};
use arrow_schema::{DataType, Field, Schema};
use pietto_emit::_project::forge_hooks::patch;
use pietto_exec::_project::project_duckdb_result::arrow_name;
use pietto_execution::execution::_access::{
    ArrowTable, CallerTable, DuckDBArrowInput, DuckDBArrowResources, ExecutionLimits,
};
use pietto_execution::execution::_duckdb::{self as route, DuckDBAttempt};
use pietto_execution::execution::_handle::{_handle, ResultHandle, execute};
use pietto_execution::execution::_query::{CompiledQuery, Template};
use pietto_execution::py::{Instance, Value};
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;

use super::{child, int, object, refusal, s, supported};

/// `_pietto_execution_duckdb.ROWS`.
const ROWS: [(i64, i64, Option<&str>, bool, f64); 5] = [
    (1, 5, Some("a"), true, 1.5),
    (2, 10, None, false, -0.0),
    (3, 15, Some("c"), true, 2.5),
    (4, i64::MIN, Some(""), false, -1.0),
    (5, i64::MAX, Some("é"), true, 0.0),
];
/// `_pietto_execution_duckdb.CUSTOMERS`.
const CUSTOMERS: [(i64, &str, Option<f64>); 4] = [
    (1, "p", Some(2.5)),
    (5, "a", Some(0.5)),
    (10, "x", None),
    (15, "c", Some(-0.0)),
];

thread_local! {
    static REFUSAL: Cell<Option<String>> = const { Cell::new(None) };
}

fn pins() {
    let _ = route::PYARROW_CHECK.set(|| REFUSAL.take());
    // The oracle had the pinned duckdb and PyArrow installed: the shell's answer is "met".
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
}

/// A caller's table: its batch and whether reading it
/// fails the test (Python's `monkeypatch.setattr(route, "capture", pytest.fail)`).
struct Table {
    batch: RecordBatch,
    forbid: bool,
}

impl Table {
    fn read(&self) -> &RecordBatch {
        assert!(!self.forbid, "captured");
        &self.batch
    }
}

impl CallerTable for Table {
    fn repr(&self) -> String {
        "pyarrow.Table".to_owned()
    }
    fn num_rows(&self) -> i64 {
        self.read().num_rows() as i64
    }
    fn fields(&self) -> Vec<(Option<String>, Option<DataType>)> {
        (self.read().schema().fields().iter())
            .map(|f| (Some(f.name().clone()), Some(f.data_type().clone())))
            .collect()
    }
    fn type_name(&self, index: usize) -> String {
        arrow_name(self.read().column(index).data_type())
    }
    fn nbytes(&self, index: usize) -> i64 {
        nbytes(self.read().column(index))
    }
    fn chunks(&self, index: usize) -> Vec<ArrayRef> {
        vec![self.read().column(index).clone()]
    }
}

fn nbytes(column: &ArrayRef) -> i64 {
    column.to_data().get_slice_memory_size().expect("size") as i64
}

fn table(columns: Vec<(&str, ArrayRef)>) -> Table {
    let schema = Schema::new(
        (columns.iter())
            .map(|(name, column)| Field::new(*name, column.data_type().clone(), true))
            .collect::<Vec<_>>(),
    );
    let arrays = columns.into_iter().map(|(_, column)| column).collect();
    Table {
        batch: RecordBatch::try_new(Arc::new(schema), arrays).expect("table"),
        forbid: false,
    }
}

/// `_pietto_execution_duckdb.orders(pa, rows)`.
fn orders(rows: &[(i64, i64, Option<&str>, bool, f64)]) -> Table {
    table(vec![
        (
            "id",
            Arc::new(Int64Array::from_iter_values(rows.iter().map(|r| r.0))),
        ),
        (
            "amount",
            Arc::new(Int64Array::from_iter_values(rows.iter().map(|r| r.1))),
        ),
        (
            "note",
            Arc::new(StringArray::from_iter(rows.iter().map(|r| r.2))),
        ),
        (
            "ok",
            Arc::new(BooleanArray::from_iter(rows.iter().map(|r| Some(r.3)))),
        ),
        (
            "price",
            Arc::new(Float64Array::from_iter_values(rows.iter().map(|r| r.4))),
        ),
    ])
}

/// `_pietto_execution_duckdb.customers(pa, rows)`.
fn customers(rows: &[(i64, &str, Option<f64>)]) -> Table {
    table(vec![
        (
            "id",
            Arc::new(Int64Array::from_iter_values(rows.iter().map(|r| r.0))),
        ),
        (
            "name",
            Arc::new(StringArray::from_iter_values(rows.iter().map(|r| r.1))),
        ),
        (
            "rate",
            Arc::new(Float64Array::from_iter(rows.iter().map(|r| r.2))),
        ),
    ])
}

fn input(name: &str, table: Table) -> Arc<DuckDBArrowInput> {
    Arc::new(DuckDBArrowInput {
        name: s(name),
        table: Value::Table(ArrowTable(Arc::new(table))),
    })
}

fn access(inputs: &[Arc<DuckDBArrowInput>]) -> Value {
    let item = |input: &Arc<DuckDBArrowInput>| object(Instance::DuckDBArrowInput(input.clone()));
    match inputs {
        [one] => item(one),
        many => Value::Tuple(many.iter().map(item).collect()),
    }
}

fn parameters(pairs: &[(&str, i64)]) -> Value {
    Value::Dict(pairs.iter().map(|(k, v)| (s(k), int(*v))).collect())
}

/// `_pietto_execution_duckdb.compiled`/`projection`/`joined` of a recorded project.
fn query(key: &str) -> Arc<CompiledQuery> {
    use pyvalue::json::{Key, Value as J};
    static ALL: std::sync::OnceLock<J> = std::sync::OnceLock::new();
    let all = ALL.get_or_init(|| {
        let text = include_str!("../fixtures/forge_l5fp_exec3_duckdb.json");
        pyvalue::json_read::loads(&pyvalue::PyStr::from(text), &mut Default::default())
            .expect("JSON")
    });
    let get = |value: &J, name: &str| -> J {
        let J::Object(pairs) = value else {
            panic!("not an object")
        };
        (pairs.iter())
            .find(|(k, _)| *k == Key::Str(pyvalue::PyStr::from(name)))
            .unwrap_or_else(|| panic!("no {name}"))
            .1
            .clone()
    };
    let text = |value: J| match value {
        J::Str(t) => t.as_str().expect("UTF-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    };
    let item = get(all, key);
    let root = scratch("duckdb");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("pietto.toml");
    std::fs::write(
        root.join("main.pietto"),
        text(get(&get(&item, "files"), "main.pietto")),
    )
    .expect("main.pietto");
    std::fs::write(root.join("contract.json"), text(get(&item, "contract"))).expect("contract");
    super::compile(&root, &text(get(&item, "kind")), "result", "duckdb")
}

/// A directory unique per call and process.
fn scratch(name: &str) -> std::path::PathBuf {
    let root = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge_l5fp_exec3-{name}-{}-{}",
        std::process::id(),
        super::NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).expect("scratch dir");
    root
}

#[cfg_attr(not(feature = "duckdb"), allow(dead_code))]
fn limits(change: impl FnOnce(&mut ExecutionLimits)) -> ExecutionLimits {
    let mut limits = ExecutionLimits::default();
    change(&mut limits);
    limits
}

/// `execution.execute(query, route="duckdb_arrow", access=..., premise=None, ...)`.
fn run(
    query: &Arc<CompiledQuery>,
    access: &Value,
    parameters: &Value,
    supported: &[CompiledValue],
) -> Result<Arc<ResultHandle>, pietto_execution::execution::_errors::RequestRejected> {
    run_with(query, access, parameters, &Value::None, supported)
}

/// [`run`] with `resources=...`.
fn run_with(
    query: &Arc<CompiledQuery>,
    access: &Value,
    parameters: &Value,
    resources: &Value,
    supported: &[CompiledValue],
) -> Result<Arc<ResultHandle>, pietto_execution::execution::_errors::RequestRejected> {
    pins();
    execute(
        &object(Instance::CompiledQuery(query.clone())),
        &s("duckdb_arrow"),
        access,
        &Value::None,
        &object(Instance::ExecutionLimits(Arc::new(
            ExecutionLimits::default(),
        ))),
        &s("stable"),
        &Value::None,
        parameters,
        resources,
        supported,
    )
}

/// `DuckDBArrowResources(input_bytes=...)`.
fn input_bytes(bytes: i64) -> Value {
    object(Instance::DuckDBArrowResources(Arc::new(
        DuckDBArrowResources {
            input_bytes: int(bytes),
            memory_bytes: Value::None,
            threads: Value::None,
        },
    )))
}

/// `_refusal(query, access=..., parameters=...)`: the (code, detail) of the request's refusal.
fn refused(
    query: &Arc<CompiledQuery>,
    inputs: &[Arc<DuckDBArrowInput>],
    parameters: &Value,
) -> (String, Option<String>) {
    let (code, detail, _) = refusal(run(query, &access(inputs), parameters, &supported()));
    (code, detail)
}

fn limit() -> (String, Option<String>) {
    (
        "PIE-R1002".to_owned(),
        Some("capture_limit_exceeded".to_owned()),
    )
}

/// The route's attempt for these inputs, as `execute()` prepares it (`handle._owner`).
fn attempt(
    query: &Arc<CompiledQuery>,
    inputs: &[Arc<DuckDBArrowInput>],
    limits: &ExecutionLimits,
    parameters: &Value,
) -> DuckDBAttempt {
    pins();
    let pairs = match parameters {
        Value::Dict(pairs) => Some(pairs.as_slice()),
        _ => None,
    };
    route::prepare(
        &query._template,
        inputs,
        limits,
        &s("stable"),
        &Value::None,
        pairs,
        None,
        &supported(),
    )
    .unwrap_or_else(|failure| panic!("prepared: {failure:?}"))
}

/// tests/test_execution_api_duckdb_arrow.py::test_check_seven_refuses_a_forged_template_and_another_code_identity
#[test]
fn test_check_seven_refuses_a_forged_template_and_another_code_identity() {
    use pietto_emit::_project::project_duckdb_emission::{DuckDBArtifact, DuckDBTemplate};
    let query = query("filtered");
    // DuckDBArrowInput("orders", object()): check 7 comes before the access is read.
    let access = object(Instance::DuckDBArrowInput(Arc::new(DuckDBArrowInput {
        name: s("orders"),
        table: Value::None,
    })));
    let arguments = parameters(&[("min_amount", 1)]);
    let Template::DuckDB(template, ast) = &query._template else {
        panic!("type(template) is adapter.DuckDBTemplate")
    };
    let e = &template.emission;
    let text = String::from_utf8(e.sql.clone()).expect("UTF-8");
    let forged = DuckDBArtifact {
        checked: e.checked.clone(),
        contract: e.contract.clone(),
        policy: e.policy,
        source_map: e.source_map.clone(),
        assessment: e.assessment.clone(),
        ast: e.ast.clone(),
        sql: text.replace(">=", "<=").into_bytes(),
        tokens: e.tokens.clone(),
        document: e.document.clone(),
        proven: Default::default(),
    };
    assert_ne!(forged.sql, e.sql);
    let p = &*query;
    let copy = CompiledQuery {
        _template: Template::DuckDB(
            Arc::new(DuckDBTemplate {
                emission: Arc::new(forged),
                compatibility: template.compatibility.clone(),
            }),
            ast.clone(),
        ),
        _origin: p._origin.clone(),
        _emission: p._emission.clone(),
        _main_emits: p._main_emits,
        _module: p._module.clone(),
        _kind: p._kind.clone(),
        _name: p._name.clone(),
        _dialect: p._dialect.clone(),
        _release: p._release.clone(),
        _literal_policy: p._literal_policy.clone(),
        _slots: p._slots.clone(),
        _parameters: p._parameters.clone(),
        _package_root: p._package_root,
        _inputs: None,
        _bundled: Default::default(),
        _bundle: Default::default(),
    };
    let (code, detail, _) = refusal(run(&Arc::new(copy), &access, &arguments, &supported()));
    assert_eq!(
        (code.as_str(), detail.as_deref()),
        ("PIE-R1004", Some("internal_binding_artifact"))
    );
    // monkeypatch.setattr(route, "supported_compatibility", lambda: ("another",))
    let another = [CompiledValue::Str("another".to_owned())];
    let (code, detail, _) = refusal(run(&query, &access, &arguments, &another));
    assert_eq!(
        (code.as_str(), detail.as_deref()),
        ("PIE-R1005", Some("code_identity_mismatch"))
    );
}

/// tests/test_execution_api_duckdb_arrow.py::test_check_twelve_refuses_a_pyarrow_that_is_not_the_pinned_distribution
///
/// Check 12 is the shell's answer for the caller's PyArrow (`PYARROW_CHECK`): the
/// distribution absent, another version, files it does not own, or a PyArrow that cannot be
/// loaded (any other exception, `""`). The table is never read (`capture` forbidden).
#[test]
fn test_check_twelve_refuses_a_pyarrow_that_is_not_the_pinned_distribution() {
    let query = query("filtered");
    let missing = ("PIE-R2001", "pyarrow_missing");
    let other = ("PIE-R2002", "pyarrow_version_mismatch");
    for (name, word, expected) in [
        ("PYARROW absent", "EXECUTION_DEPENDENCY_MISSING", missing),
        ("PYARROW 0.0.1", "ARROW_DEPENDENCY_VERSION", other),
        ("owner_versions", "ARROW_DEPENDENCY_VERSION", other),
        ("_owned unloadable", "", other),
    ] {
        let mut table = orders(&ROWS);
        REFUSAL.set(Some(word.to_owned()));
        table.forbid = true;
        let (code, detail) = refused(
            &query,
            &[input("orders", table)],
            &parameters(&[("min_amount", 1)]),
        );
        assert_eq!(
            (code.as_str(), detail.as_deref()),
            (expected.0, Some(expected.1)),
            "{name}"
        );
    }
}

/// tests/test_execution_api_duckdb_arrow.py::test_the_capture_refuses_a_copy_that_shares_the_callers_buffers
#[test]
fn test_the_capture_refuses_a_copy_that_shares_the_callers_buffers() {
    fn sharing(chunks: &[ArrayRef]) -> ArrayRef {
        chunks[0].clone()
    }
    let query = query("filtered");
    let _sharing = patch::<fn(&[ArrayRef]) -> ArrayRef>("_duckdb.pa.concat_arrays", sharing);
    let refusal = refused(
        &query,
        &[input("orders", orders(&ROWS))],
        &parameters(&[("min_amount", 1)]),
    );
    assert_eq!(
        refusal,
        (
            "PIE-R1999".to_owned(),
            Some("capture_copy_failed".to_owned())
        )
    );
}

/// The byte limit counts each column that the statement reads once, whichever sources read it;
/// the caller's rows have no limit of their own.
#[test]
fn the_capture_limit_counts_the_bytes_of_the_read_columns_once() {
    let query = query("joined");
    let arguments = parameters(&[("least", 0)]);
    let both = || {
        [
            input("orders", orders(&ROWS)),
            input("customers", customers(&CUSTOMERS)),
        ]
    };
    // `orders`' id, amount and note, and all of `customers`.
    let first = |t: &Table| (0..3).map(|i| nbytes(t.batch.column(i))).sum::<i64>();
    let selected = first(&orders(&ROWS)) + first(&customers(&CUSTOMERS));
    let within = |bytes: i64| {
        let inputs = access(&both());
        run_with(
            &query,
            &inputs,
            &arguments,
            &input_bytes(bytes),
            &supported(),
        )
    };
    // `customers` is read by two sources: its bytes count once.
    let handle = within(selected).expect("within the limits");
    handle.close();
    let (code, detail, _) = refusal(within(selected - 1));
    assert_eq!((code, detail), limit());
}

/// tests/test_execution_api_duckdb_arrow.py::test_a_shadowed_or_unowned_duckdb_module_is_refused_before_any_session
///
/// Retired with its refusal (ALPHA-COMPAT 5, lane l5depsdrop): the engine is compiled in, so no
/// duckdb distribution or `_duckdb` module is checked, found or imported. A shell whose answer
/// refuses every `duckdb` pin (absent, another version) and `_duckdb` origin (a child process:
/// `PIN_CHECK` is set once per process) is never asked about one: the attempt runs, or without
/// the engine refuses as Python without the duckdb package.
#[test]
fn test_a_shadowed_or_unowned_duckdb_module_changes_nothing() {
    const PATH: &str = "test_execution_api_duckdb_arrow::\
                        test_a_shadowed_or_unowned_duckdb_module_changes_nothing";
    if std::env::var_os(super::CHILD).is_none() {
        let output = child(PATH, "unowned", &[]);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}"
        );
        return;
    }
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|pins, word, origins| {
        if pins.iter().any(|(name, _, _)| *name == "duckdb")
            || origins.iter().any(|(_, _, module)| *module == "_duckdb")
        {
            return Err(pietto_exec::_project::project_execution::ExecutionError::new(word).into());
        }
        Ok(())
    });
    let attempt = Arc::new(attempt(
        &query("projection"),
        &[input("orders", orders(&ROWS))],
        &ExecutionLimits::default(),
        &Value::None,
    ));
    let handle = _handle(attempt.clone(), "duckdb_arrow");
    if cfg!(feature = "duckdb") {
        read(&handle).expect("rows");
        let connect = ["connect".to_owned(), ":memory:".to_owned()];
        assert_eq!(
            calls(&attempt).first().map(Vec::as_slice),
            Some(&connect[..])
        );
    } else {
        let failure = failed(&handle);
        assert_eq!(
            (
                failure.failure.code.as_str(),
                failure.failure.detail.as_deref()
            ),
            ("PIE-R2001", Some("dependency_missing"))
        );
        assert!(calls(&attempt).is_empty());
    }
}

fn class(error: &pietto_execution::execution::_errors::ExecutionError) -> &'static str {
    use pietto_execution::execution::_errors::ExecutionError as E;
    match error {
        E::RequestRejected(_) => "RequestRejected",
        E::AttemptFailed(_) => "AttemptFailed",
        E::HandleMisuse(_) => "HandleMisuse",
        E::ExecutionErrorBase(_) => "ExecutionError",
    }
}

type Batches = Result<Vec<RecordBatch>, pietto_execution::execution::_errors::ExecutionError>;

/// `with handle as result: [pa.record_batch(b) for b in result]`; an exception passes through.
fn read(handle: &ResultHandle) -> Batches {
    handle.__enter__()?;
    let mut batches = Vec::new();
    let result = loop {
        match handle.__next__() {
            Ok(Some(batch)) => batches.push(batch.__arrow_c_array__().expect("batch")),
            Ok(None) => break Ok(batches),
            Err(error) => break Err(error),
        }
    };
    let error = result.as_ref().err().map(|e| (class(e), true));
    assert!(!handle.__exit__(error));
    result
}

/// `_failed(handle)`.
fn failed(handle: &ResultHandle) -> Arc<pietto_execution::execution::_errors::AttemptFailed> {
    match read(handle) {
        Err(pietto_execution::execution::_errors::ExecutionError::AttemptFailed(failed)) => failed,
        other => panic!("not AttemptFailed: {other:?}"),
    }
}

fn calls(attempt: &DuckDBAttempt) -> Vec<Vec<String>> {
    attempt.forge.calls.lock().expect("calls").clone()
}

#[cfg(feature = "duckdb")]
mod engine {
    //! The cells that open a session on the bundled engine (`--features duckdb`).

    use std::time::{Duration, Instant};

    use std::sync::Mutex;

    use super::*;
    use pietto_exec::_project::project_execution::ExecutionFailure;
    use pietto_execution::execution::_errors::Failure;
    use pietto_execution::execution::_errors::{AttemptFailed, ExecutionError};

    fn call(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|&p| p.to_owned()).collect()
    }

    fn opened() -> Vec<Vec<String>> {
        vec![
            call(&["connect", ":memory:"]),
            call(&["register", "pietto_arrow_0"]),
        ]
    }

    fn ended() -> Vec<Vec<String>> {
        vec![call(&["unregister", "pietto_arrow_0"]), call(&["close"])]
    }

    fn both(a: Vec<Vec<String>>, b: Vec<Vec<String>>) -> Vec<Vec<String>> {
        [a, b].concat()
    }

    fn state(attempt: &DuckDBAttempt) -> std::sync::MutexGuard<'_, route::DuckState> {
        attempt.state.lock().expect("state")
    }

    fn connected(attempt: &DuckDBAttempt) -> bool {
        attempt._connection.lock().expect("connection").is_some()
    }

    /// The projection query's attempt over `orders`, and its handle.
    fn projection(limits: &ExecutionLimits) -> (Arc<DuckDBAttempt>, Arc<ResultHandle>) {
        prepared(attempt(
            &query("projection"),
            &[input("orders", orders(&ROWS))],
            limits,
            &Value::None,
        ))
    }

    /// The projection query's attempt running `sql` instead (Python's `owner._sql = ...`).
    fn projection_sql(
        limits: &ExecutionLimits,
        sql: &str,
    ) -> (Arc<DuckDBAttempt>, Arc<ResultHandle>) {
        let mut owner = attempt(
            &query("projection"),
            &[input("orders", orders(&ROWS))],
            limits,
            &Value::None,
        );
        owner._sql = sql.to_owned();
        prepared(owner)
    }

    fn prepared(attempt: DuckDBAttempt) -> (Arc<DuckDBAttempt>, Arc<ResultHandle>) {
        let attempt = Arc::new(attempt);
        let handle = _handle(attempt.clone(), "duckdb_arrow");
        (attempt, handle)
    }

    /// `_slow`: a statement that runs inside the engine until it is interrupted.
    const SLOW: &str = "SELECT count(*) AS \"id\", NULL AS \"note\" FROM range(1000000000000) \
                        WHERE range % 7 <> 3";

    const ENDLESS: &str = "SELECT CAST(range AS BIGINT) AS \"id\", CAST(NULL AS VARCHAR) AS \
                           \"note\" FROM range(1000000000000)";

    /// One cell as Python's `repr` writes it.
    fn cell(column: &ArrayRef, row: usize) -> String {
        use arrow_array::cast::AsArray;
        use arrow_array::types::{Float64Type, Int64Type};
        if column.is_null(row) {
            return "None".to_owned();
        }
        match column.data_type() {
            DataType::Int64 => column.as_primitive::<Int64Type>().value(row).to_string(),
            DataType::Float64 => format!("{:?}", column.as_primitive::<Float64Type>().value(row)),
            DataType::Utf8 => format!("{:?}", column.as_string::<i32>().value(row)),
            other => panic!("type {other:?}"),
        }
    }

    /// `bag(rows)`: each row's (name, value) pairs, sorted.
    fn bag(batches: &[RecordBatch]) -> Vec<String> {
        let mut rows: Vec<String> = (batches.iter())
            .flat_map(|batch| {
                (0..batch.num_rows()).map(move |row| {
                    (batch.schema().fields().iter().zip(batch.columns()))
                        .map(|(field, column)| format!("{}={}", field.name(), cell(column, row)))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
            })
            .collect();
        rows.sort();
        rows
    }

    fn expected_bag(rows: Vec<Vec<(&str, String)>>) -> Vec<String> {
        let mut rows: Vec<String> = (rows.into_iter())
            .map(|row| {
                (row.into_iter()
                    .map(|(name, value)| format!("{name}={value}")))
                .collect::<Vec<_>>()
                .join(", ")
            })
            .collect();
        rows.sort();
        rows
    }

    fn opt<T: std::fmt::Debug>(value: Option<T>) -> String {
        value.map_or("None".to_owned(), |v| format!("{v:?}"))
    }

    fn value_buffer(column: &ArrayRef) -> usize {
        column.to_data().buffers()[0].as_ptr() as usize
    }

    fn names(batch: &RecordBatch) -> Vec<String> {
        batch
            .schema()
            .fields()
            .iter()
            .map(|f| f.name().clone())
            .collect()
    }

    /// `_stopped`/`_interrupted`: one or more interrupts between the opening and the end, and
    /// none after it (the resend thread stopped with the statement).
    fn stopped(attempt: &DuckDBAttempt) {
        let seen = calls(attempt);
        let sent = seen.iter().filter(|c| **c == call(&["interrupt"])).count();
        let interrupts = vec![call(&["interrupt"]); sent];
        assert!(sent >= 1, "{seen:?}");
        assert_eq!(seen, [opened(), interrupts, ended()].concat());
        std::thread::sleep(Duration::from_secs_f64(route::RESEND_SECONDS * 6.0));
        assert_eq!(calls(attempt), seen, "an interrupt after the end");
    }

    /// Waits for the statement to run inside the engine (Python's `running` event, set from
    /// the stream the engine pulls): the attempt marked it running, then a moment.
    fn wait_running(attempt: &DuckDBAttempt) {
        let start = Instant::now();
        while !state(attempt).running {
            assert!(start.elapsed() < Duration::from_secs(60), "never running");
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(200));
    }

    fn primary(attempt: &DuckDBAttempt) -> (String, String) {
        match state(attempt).primary.clone() {
            Some(ExecutionFailure::ExecutionFailureBase(f)) => (f.phase.clone(), f.kind.clone()),
            other => panic!("primary {other:?}"),
        }
    }

    fn code(failure: &Failure) -> (&str, Option<&str>) {
        (failure.code.as_str(), failure.detail.as_deref())
    }

    fn outcome(failed: &AttemptFailed) -> Arc<pietto_execution::execution::_handle::Outcome> {
        failed.outcome.clone().expect("outcome")
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_joined_inputs_are_matched_by_name_and_captured_once
    #[test]
    fn test_joined_inputs_are_matched_by_name_and_captured_once() {
        let query = query("joined");
        // _joined_oracle(0)
        let mut expected = Vec::new();
        for (o_id, amount, note, _, _) in ROWS {
            if amount < 0 {
                continue;
            }
            for (c_id, name, _) in CUSTOMERS {
                if amount == c_id && note == Some(name) {
                    let buyers: Vec<_> = CUSTOMERS.iter().filter(|b| b.0 == o_id).collect();
                    let buyers: Vec<(Option<i64>, Option<f64>)> = if buyers.is_empty() {
                        vec![(None, None)]
                    } else {
                        buyers.iter().map(|b| (Some(b.0), b.2)).collect()
                    };
                    for (b_id, rate) in buyers {
                        expected.push(vec![
                            ("id", o_id.to_string()),
                            ("name", format!("{name:?}")),
                            ("rate", opt(rate)),
                            ("buyer", opt(b_id)),
                        ]);
                    }
                }
            }
        }
        let expected = expected_bag(expected);
        for names_ in [["orders", "customers"], ["customers", "orders"]] {
            let inputs: Vec<_> = (names_.iter())
                .map(|&name| match name {
                    "orders" => input(name, orders(&ROWS)),
                    _ => input(name, customers(&CUSTOMERS)),
                })
                .collect();
            let (attempt, handle) = prepared(attempt(
                &query,
                &inputs,
                &ExecutionLimits::default(),
                &parameters(&[("least", 0)]),
            ));
            {
                let owned = attempt._capture.lock().expect("capture");
                let owned = owned.as_ref().expect("captured");
                assert_eq!(
                    owned.iter().map(names).collect::<Vec<_>>(),
                    // Only what the statement reads, by the numbers of all declared fields.
                    [vec!["c0", "c1", "c2"], vec!["c5", "c6"], vec!["c8", "c10"]]
                );
                // `customers.id` and `buyers.id` are one column of one input.
                let ids = [1, 2].map(|source| value_buffer(owned[source].column(0)));
                assert_eq!(ids[0], ids[1]);
            }
            let batches = read(&handle).expect("rows");
            assert_eq!(bag(&batches), expected);
            assert_eq!(expected.len(), 2);
            let registered: Vec<_> = (0..3).map(|k| format!("pietto_arrow_{k}")).collect();
            let mut want = vec![call(&["connect", ":memory:"])];
            want.extend(registered.iter().map(|n| call(&["register", n])));
            want.extend(registered.iter().map(|n| call(&["unregister", n])));
            want.push(call(&["close"]));
            assert_eq!(calls(&attempt), want);
        }
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_a_source_read_twice_is_captured_once_and_registered_for_each_read
    #[test]
    fn test_a_source_read_twice_is_captured_once_and_registered_for_each_read() {
        const PARENTED: [(i64, i64, Option<&str>, bool, f64); 4] = [
            (1, 2, Some("a"), true, 1.5),
            (2, 3, None, false, -0.0),
            (3, 9, Some("c"), true, 2.0),
            (4, 2, None, true, 4.0),
        ];
        let query = query("self_joined");
        let one = || [input("orders", orders(&PARENTED))];
        let (attempt, handle) = prepared(attempt(
            &query,
            &one(),
            &ExecutionLimits::default(),
            &Value::None,
        ));
        {
            let owned = attempt._capture.lock().expect("capture");
            let owned = owned.as_ref().expect("captured");
            assert_eq!(
                owned.iter().map(names).collect::<Vec<_>>(),
                [vec!["c0", "c1", "c4"], vec!["c5", "c6", "c9"]]
            );
            for (left, right) in owned[0].columns().iter().zip(owned[1].columns()) {
                assert_eq!(value_buffer(left), value_buffer(right));
            }
        }
        let mut expected = Vec::new();
        for (o_id, amount, _, _, price) in PARENTED {
            let parent = PARENTED.iter().find(|p| p.0 == amount);
            expected.push(match parent {
                None => vec![
                    ("id", o_id.to_string()),
                    ("up", "None".to_owned()),
                    ("s", "None".to_owned()),
                    ("r", "None".to_owned()),
                ],
                Some(p) => vec![
                    ("id", o_id.to_string()),
                    ("up", p.0.to_string()),
                    ("s", (amount + p.1).to_string()),
                    ("r", format!("{:?}", p.4 + price)),
                ],
            });
        }
        assert_eq!(bag(&read(&handle).expect("rows")), expected_bag(expected));
        let registered: Vec<_> = (0..2).map(|k| format!("pietto_arrow_{k}")).collect();
        let mut want = vec![call(&["connect", ":memory:"])];
        want.extend(registered.iter().map(|n| call(&["register", n])));
        want.extend(registered.iter().map(|n| call(&["unregister", n])));
        want.push(call(&["close"]));
        assert_eq!(calls(&attempt), want);
        let table = orders(&PARENTED);
        let total: i64 = [0, 1, 4]
            .map(|i| nbytes(table.batch.column(i)))
            .iter()
            .sum();
        let within = |bytes: i64| {
            let inputs = access(&one());
            run_with(
                &query,
                &inputs,
                &Value::None,
                &input_bytes(bytes),
                &supported(),
            )
        };
        within(total).expect("within").close();
        let (code, detail, _) = refusal(within(total - 1));
        assert_eq!((code, detail), limit());
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_batches_have_the_compiled_schema_and_follow_the_limits
    #[test]
    fn test_batches_have_the_compiled_schema_and_follow_the_limits() {
        let (attempt, handle) = projection(&limits(|l| l.batch_rows = int(2)));
        let schema = handle.__arrow_c_schema__().expect("schema");
        let fields: Vec<_> = (schema.fields().iter())
            .map(|f| (f.name().clone(), f.data_type().clone(), f.is_nullable()))
            .collect();
        assert_eq!(
            fields,
            [
                ("id".to_owned(), DataType::Int64, false),
                ("note".to_owned(), DataType::Utf8, true)
            ]
        );
        assert_eq!(handle.outcome().end, "NOT_STARTED");
        assert!(calls(&attempt).is_empty());
        let batches = read(&handle).expect("batches");
        assert_eq!(calls(&attempt), both(opened(), ended()));
        assert_eq!(
            batches
                .iter()
                .map(RecordBatch::num_rows)
                .collect::<Vec<_>>(),
            [2, 2, 1]
        );
        assert!(batches.iter().all(|b| *b.schema() == *schema));
        let o = handle.outcome();
        assert_eq!(
            (
                o.end.as_str(),
                o.source.as_str(),
                o.transaction.as_str(),
                o.delivery.as_str()
            ),
            ("COMPLETE", "EOF", "COMMIT_ACK", "COMPLETE")
        );
        assert_eq!(
            (o.cleanup.as_str(), o.rows, o.batches, o.primary.is_none()),
            ("LOCAL_CLOSED_REMOTE_UNOBSERVED", 5, 3, true)
        );
        let delivered: usize = batches
            .iter()
            .map(pietto_exec::_project::project_duckdb_result::nbytes)
            .sum();
        assert_eq!(o.bytes, delivered as i64);
        let mut last = None;
        for (change, word) in [
            (limits(|l| l.max_rows = int(4)), "resource_limit_exceeded"),
            (limits(|l| l.batch_bytes = int(8)), "batch_limit_exceeded"),
            (
                limits(|l| {
                    l.batch_rows = int(2);
                    l.max_bytes = int(40);
                }),
                "resource_limit_exceeded",
            ),
        ] {
            let (attempt, handle) = projection(&change);
            let failure = failed(&handle);
            assert_eq!(code(&failure.failure), ("PIE-R3004", Some(word)));
            let o = outcome(&failure);
            assert_eq!(
                (o.end.as_str(), o.transaction.as_str()),
                ("FAILED", "UNKNOWN")
            );
            assert_eq!(calls(&attempt), both(opened(), ended()));
            last = Some(o);
        }
        // max_bytes 40 refuses the second batch of two rows, after the first.
        let o = last.expect("outcome");
        assert_eq!((o.batches, o.rows), (1, 2));
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_a_batch_without_rows_is_skipped_and_one_beyond_batch_rows_fails
    #[test]
    fn test_a_batch_without_rows_is_skipped_and_one_beyond_batch_rows_fails() {
        // The reader's schema: every field nullable.
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int64, true),
            Field::new("note", DataType::Utf8, true),
        ]));
        let batch = |rows: usize| {
            RecordBatch::try_new(
                schema.clone(),
                vec![
                    Arc::new(Int64Array::from(vec![1; rows])),
                    Arc::new(StringArray::from(vec!["a"; rows])),
                ],
            )
            .expect("batch")
        };
        let two_rows = limits(|l| l.batch_rows = int(2));
        let (attempt, handle) = projection(&two_rows);
        attempt
            .forge
            .extra
            .lock()
            .expect("extra")
            .extend([batch(0), batch(0)]);
        let batches = read(&handle).expect("batches");
        assert_eq!(
            batches
                .iter()
                .map(RecordBatch::num_rows)
                .collect::<Vec<_>>(),
            [2, 2, 1]
        );
        let (attempt, handle) = projection(&two_rows);
        attempt
            .forge
            .extra
            .lock()
            .expect("extra")
            .push_back(batch(3));
        let failure = failed(&handle);
        assert_eq!(
            code(&failure.failure),
            ("PIE-R3005", Some("result_value_mismatch"))
        );
        assert_eq!(outcome(&failure).batches, 0);
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_close_and_cancel_before_and_after_the_session_opens
    #[test]
    fn test_close_and_cancel_before_and_after_the_session_opens() {
        let defaults = ExecutionLimits::default();
        let (attempt, handle) = projection(&defaults);
        handle.close();
        let o = handle.outcome();
        assert_eq!(
            (o.end.as_str(), o.transaction.as_str()),
            ("NOT_STARTED", "NOT_STARTED")
        );
        assert!(calls(&attempt).is_empty());
        let (attempt, handle) = projection(&defaults);
        handle.__enter__().expect("opened");
        assert!(!handle.__exit__(None));
        let o = handle.outcome();
        assert_eq!(
            (
                o.end.as_str(),
                o.source.as_str(),
                o.delivery.as_str(),
                o.cleanup.as_str()
            ),
            (
                "STOPPED_EARLY",
                "EARLY_CLOSE",
                "INCOMPLETE",
                "LOCAL_CLOSED_REMOTE_UNOBSERVED"
            )
        );
        assert_eq!(o.transaction, "UNKNOWN");
        assert!(!connected(&attempt) && attempt._capture.lock().expect("capture").is_none());
        assert!(!state(&attempt).reader);
        assert_eq!(calls(&attempt), both(opened(), ended()));
        match handle.__enter__() {
            Err(ExecutionError::HandleMisuse(misuse)) => {
                assert_eq!(misuse.failure.code, "PIE-R4001")
            }
            other => panic!("not HandleMisuse: {other:?}"),
        }
        let (attempt, handle) = projection(&defaults);
        handle.cancel();
        let failure = failed(&handle);
        let o = handle.outcome();
        assert_eq!(
            (failure.failure.code.as_str(), o.end.as_str()),
            ("PIE-R3009", "CANCELLED")
        );
        assert!(o.cancel_requested && !o.cancel_sent);
        // The first check of the opening attempt: no driver, no connection.
        assert_eq!(primary(&attempt).0, "driver");
        assert!(calls(&attempt).is_empty());
        let (attempt, handle) = projection(&defaults);
        handle.__enter__().expect("opened");
        handle.__next__().expect("a batch").expect("one");
        // raise LookupError("consumer") in the block
        assert!(!handle.__exit__(Some(("LookupError", true))));
        let primary = handle.outcome().primary.clone().expect("primary");
        assert_eq!(
            (primary.code.as_str(), primary.phase.as_deref()),
            ("PIE-R3007", Some("consumer"))
        );
        assert_eq!(calls(&attempt), both(opened(), ended()));
    }

    /// The attempt's own `__exit__` records the consumer's error and never swallows it: 0.2.3's
    /// `_duckdb.py:650` returns False (`duckdb_oracle`'s "exit" scenario records the same).
    #[test]
    fn test_the_attempts_exit_does_not_swallow_the_consumers_error() {
        let (attempt, handle) = projection(&ExecutionLimits::default());
        handle.__enter__().expect("opened");
        assert!(!attempt.__exit__(Some("ValueError")));
        assert_eq!(attempt.outcome().delivery, "FAILED");
        assert_eq!(primary(&attempt).0, "consumer");
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_cancel_and_the_deadline_interrupt_a_running_statement
    ///
    /// The deadline half fires the armed timer's action (`cancel(deadline=True)`) once the
    /// statement runs; the timer thread then ends (its end channel disconnects). The timer's
    /// interval and function are not observable in Rust.
    #[test]
    fn test_cancel_and_the_deadline_interrupt_a_running_statement() {
        let (attempt, handle) = projection_sql(&ExecutionLimits::default(), SLOW);
        let canceller = {
            let (attempt, handle) = (attempt.clone(), handle.clone());
            std::thread::spawn(move || {
                wait_running(&attempt);
                handle.cancel();
            })
        };
        let failure = failed(&handle);
        canceller.join().expect("canceller");
        let o = handle.outcome();
        assert_eq!(
            (
                failure.failure.code.as_str(),
                o.end.as_str(),
                o.transaction.as_str()
            ),
            ("PIE-R3009", "CANCELLED", "UNKNOWN")
        );
        assert!(o.cancel_requested && o.cancel_sent && o.cancel_observed);
        stopped(&attempt);
        assert!(o.cleanup_failures.is_empty());

        let (attempt, handle) = projection_sql(&limits(|l| l.seconds = Value::Float(600.0)), SLOW);
        let expirer = {
            let attempt = attempt.clone();
            std::thread::spawn(move || {
                wait_running(&attempt);
                let mut s = state(&attempt);
                let armed = s.timer.is_some();
                let end = s.timer_end.take().expect("the timer's end");
                drop(s);
                attempt.cancel(true); // timer.function(*timer.args, **timer.kwargs)
                (armed, end)
            })
        };
        let failure = failed(&handle);
        let (armed, end) = expirer.join().expect("expirer");
        let o = handle.outcome();
        assert_eq!(
            (
                failure.failure.code.as_str(),
                o.end.as_str(),
                o.deadline_expired,
                o.transaction.as_str()
            ),
            ("PIE-R3001", "DEADLINE", true, "UNKNOWN")
        );
        assert!(o.cancel_sent && o.cancel_observed);
        stopped(&attempt);
        assert!(o.cleanup_failures.is_empty() && !connected(&attempt));
        assert!(armed);
        assert_eq!(
            end.recv_timeout(Duration::from_secs(60)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        );
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_an_interrupt_sent_before_the_statement_starts_still_stops_it
    ///
    /// Both parameters (`cancel`, `deadline`). The hook runs before the statement starts, so
    /// the engine has not run it yet (Python's `running.is_set()` is False there).
    #[test]
    fn test_an_interrupt_sent_before_the_statement_starts_still_stops_it() {
        for deadline in [false, true] {
            let (attempt, handle) =
                projection_sql(&limits(|l| l.seconds = Value::Float(600.0)), SLOW);
            let early = Arc::new(Mutex::new(Vec::new()));
            let seen = early.clone();
            *attempt.forge.statement.lock().expect("hook") = Some(Box::new(move |owner, _| {
                let running = owner.state.lock().expect("state").running;
                seen.lock().expect("early").push(running);
                owner.cancel(deadline); // the timer's callback is cancel(deadline=True)
            }));
            let failure = failed(&handle);
            let o = handle.outcome();
            assert_eq!(*early.lock().expect("early"), [true]);
            assert_eq!(
                (
                    failure.failure.code.as_str(),
                    o.end.as_str(),
                    o.deadline_expired
                ),
                if deadline {
                    ("PIE-R3001", "DEADLINE", true)
                } else {
                    ("PIE-R3009", "CANCELLED", false)
                }
            );
            assert!(o.cancel_requested && o.cancel_sent && o.cancel_observed);
            stopped(&attempt);
            assert!(o.cleanup_failures.is_empty() && !connected(&attempt));
        }
    }

    /// The attempt's own deadline timer, not a simulated `cancel(true)`: a statement still
    /// running at the time limit ends as the timer's call above ends it (0.2.3's
    /// `threading.Timer` cancels with `deadline=True`).
    #[test]
    fn test_the_deadline_timer_stops_a_running_statement() {
        let (attempt, handle) = projection_sql(&limits(|l| l.seconds = Value::Float(3.0)), SLOW);
        let failure = failed(&handle);
        let o = handle.outcome();
        assert_eq!(
            (
                failure.failure.code.as_str(),
                o.end.as_str(),
                o.deadline_expired
            ),
            ("PIE-R3001", "DEADLINE", true)
        );
        stopped(&attempt);
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_a_deadline_that_passes_during_the_statement_stops_before_the_result
    ///
    /// Python moves the route's clock by an hour in the statement hook; here the attempt's
    /// start moves an hour back, which the deadline check reads the same way.
    #[test]
    fn test_a_deadline_that_passes_during_the_statement_stops_before_the_result() {
        let (attempt, handle) = projection(&ExecutionLimits::default());
        *attempt.forge.statement.lock().expect("hook") = Some(Box::new(|owner, _| {
            let hour = Instant::now().checked_sub(Duration::from_secs(3600));
            owner.state.lock().expect("state").started = Some(hour.expect("an hour back"));
        }));
        let failure = failed(&handle);
        let o = handle.outcome();
        assert_eq!(
            (
                failure.failure.code.as_str(),
                failure.failure.phase.as_deref(),
                o.end.as_str(),
                o.transaction.as_str()
            ),
            ("PIE-R3001", Some("query"), "DEADLINE", "UNKNOWN")
        );
        assert!(o.cancel_sent && !o.cancel_observed);
        assert!(attempt._batches.lock().expect("batches").is_none());
        let seen = calls(&attempt);
        assert_eq!(
            (&seen[..2], &seen[seen.len() - 2..]),
            (&opened()[..], &ended()[..])
        );
        let middle: std::collections::BTreeSet<_> = seen[2..seen.len() - 2].iter().collect();
        assert_eq!(
            middle.into_iter().collect::<Vec<_>>(),
            [&call(&["interrupt"])]
        );
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_a_cancel_after_the_reader_ended_stops_before_the_end
    ///
    /// `owner._checkpoint` replaced: it cancels at the first check after the statement ended
    /// (Python's `_ended` event: the reader's end, when `_read` records `COMMIT_ACK`).
    #[test]
    fn test_a_cancel_after_the_reader_ended_stops_before_the_end() {
        let (attempt, handle) = projection(&ExecutionLimits::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = seen.clone();
        *attempt.forge.checkpoint.lock().expect("hook") = Some(Box::new(move |owner| {
            let (running, ended) = {
                let s = owner.state.lock().expect("state");
                (s.running, s.transaction == "COMMIT_ACK")
            };
            let mut seen = record.lock().expect("seen");
            if ended && seen.is_empty() {
                seen.push((running, ended));
                drop(seen);
                owner.cancel(false);
            }
        }));
        let failure = failed(&handle);
        let o = handle.outcome();
        assert_eq!(*seen.lock().expect("seen"), [(false, true)]);
        assert_eq!(
            (
                failure.failure.code.as_str(),
                failure.failure.phase.as_deref(),
                o.end.as_str(),
                o.transaction.as_str(),
                o.cleanup.as_str()
            ),
            (
                "PIE-R3009",
                None,
                "CANCELLED",
                "COMMIT_ACK",
                "LOCAL_CLOSED_REMOTE_UNOBSERVED"
            )
        );
        assert!(o.cancel_requested && !o.cancel_sent);
        assert_eq!(o.batches, 1);
        assert_eq!(calls(&attempt), both(opened(), ended()));
    }

    /// A streamed projection of two-row batches whose second read sends a cancel: the attempt
    /// (its handle, outcome) and the reads made.
    fn cancelled_during_a_read() -> (Arc<DuckDBAttempt>, Arc<AttemptFailed>, usize) {
        let (attempt, handle) = projection_sql(&limits(|l| l.batch_rows = int(2)), ENDLESS);
        let reads = Arc::new(Mutex::new(0));
        let counted = reads.clone();
        *attempt.forge.read.lock().expect("hook") = Some(Box::new(move |owner| {
            let mut reads = counted.lock().expect("reads");
            *reads += 1;
            if *reads == 2 {
                owner.cancel(false);
            }
        }));
        let failure = failed(&handle);
        let o = handle.outcome();
        assert_eq!(
            (
                failure.failure.code.as_str(),
                o.end.as_str(),
                o.transaction.as_str()
            ),
            ("PIE-R3009", "CANCELLED", "UNKNOWN")
        );
        assert!(o.cancel_sent);
        let seen = calls(&attempt);
        assert_eq!(
            (&seen[..2], &seen[seen.len() - 2..]),
            (&opened()[..], &ended()[..])
        );
        let reads = *reads.lock().expect("reads");
        (attempt, failure, reads)
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_a_cancel_during_a_batch_read_is_observed_through_its_oserror
    ///
    /// The cancel ends the attempt `CANCELLED` with the transaction `UNKNOWN`, the interrupt sent,
    /// after the second read. That the second read itself raises the interrupt
    /// (`InterruptException`, observed, one batch) is the test below.
    #[test]
    fn test_a_cancel_during_a_batch_read_is_observed_through_its_oserror() {
        let (_, _, reads) = cancelled_during_a_read();
        assert_eq!(reads, 2);
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_a_cancel_during_a_batch_read_is_observed_through_its_oserror
    ///
    /// The read after the interrupt raises it with the engine's class (primary
    /// `("query", "InterruptException")`, observed, one batch): pietto-drivers' reader raises a
    /// recorded interrupt before it hands out rows it already holds.
    #[test]
    fn test_a_read_after_an_interrupt_raises_it() {
        let (attempt, failure, reads) = cancelled_during_a_read();
        let o = outcome(&failure);
        assert_eq!(
            primary(&attempt),
            ("query".to_owned(), "InterruptException".to_owned())
        );
        assert!(o.cancel_observed);
        assert_eq!((o.batches, reads), (1, 2));
    }

    static ENGINE: [&[&str]; 1] = [&["v2.0.1", "0000000000"]];
    static SET_FIRST: Mutex<&'static [&'static str]> = Mutex::new(&[]);
    type Row = (&'static str, Option<&'static str>);
    static EXTRA: Mutex<Option<Row>> = Mutex::new(None);

    /// `(*route.READ_BACK, extra)`, leaked once per session that reads it (three in all).
    fn read_back() -> &'static [Row] {
        let extra = EXTRA.lock().expect("extra").expect("a row");
        Vec::leak(route::READ_BACK.iter().copied().chain([extra]).collect())
    }

    /// An environment with the pinned PyArrow and no duckdb distribution, as the shell checks it.
    fn installed(
        pins: &[pietto_exec::_project::project_execution::Pin<'_>],
        word: &str,
        _origins: &[pietto_exec::_project::project_execution::Origin<'_>],
    ) -> Result<(), pietto_plan::_project::project_sql_plan::Raised> {
        use pietto_exec::_project::project_execution::ExecutionError as E;
        for (distribution, version, _) in pins {
            match [("pyarrow", "27.0.0")]
                .iter()
                .find(|(name, _)| name == distribution)
            {
                None => return Err(E::new("EXECUTION_DEPENDENCY_MISSING").into()),
                Some((_, installed)) if installed != version => return Err(E::new(word).into()),
                Some(_) => {}
            }
        }
        Ok(())
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_setup_failures_refuse_the_route_before_its_statement
    ///
    /// The oracle's two `DRIVER` cases (an absent or another duckdb distribution) are retired:
    /// the engine is compiled in and the route checks no duckdb distribution (ALPHA-COMPAT 5,
    /// lane l5depsdrop). In their place a child process whose shell answer knows no duckdb
    /// (`PIN_CHECK` is set once per process) passes the driver step and fails in the session.
    #[test]
    fn test_setup_failures_refuse_the_route_before_its_statement() {
        const PATH: &str = "test_execution_api_duckdb_arrow::engine::\
                            test_setup_failures_refuse_the_route_before_its_statement";
        fn engine() -> &'static [&'static [&'static str]] {
            &ENGINE
        }
        fn settings() -> &'static [&'static [&'static str]] {
            let first = *SET_FIRST.lock().expect("a setting");
            Vec::leak([first].iter().chain(route::SETTINGS).copied().collect())
        }
        let closed = vec![call(&["connect", ":memory:"]), call(&["close"])];
        let case = |patched: Option<pietto_emit::_project::forge_hooks::Patch>,
                    refuse: bool,
                    expected: (&str, &str),
                    calls_: Vec<Vec<String>>| {
            let mut owner = attempt(
                &query("projection"),
                &[input("orders", orders(&ROWS))],
                &ExecutionLimits::default(),
                &Value::None,
            );
            owner._sql = "SELECT pietto_never_runs()".to_owned();
            if refuse {
                *owner.forge.register.lock().expect("hook") = Some(Box::new(|_| {
                    Err(pietto_drivers::duckdb::DuckError {
                        class: "RuntimeError",
                        message: "registration failed".to_owned(),
                    })
                }));
            }
            let (owner, handle) = prepared(owner);
            let failure = failed(&handle);
            drop(patched);
            assert_eq!(
                (
                    failure.failure.code.as_str(),
                    failure.failure.detail.as_deref(),
                    failure.failure.sqlstate.as_deref()
                ),
                (expected.0, Some(expected.1), None)
            );
            let o = handle.outcome();
            assert_eq!(
                (o.transaction.as_str(), o.end.as_str()),
                ("NOT_STARTED", "FAILED")
            );
            assert!(!connected(&owner));
            assert_eq!(calls(&owner), calls_, "{expected:?}");
        };
        type Table = fn() -> &'static [&'static [&'static str]];
        let profile = ("PIE-R2002", "driver_profile_mismatch");
        if std::env::var_os(super::super::CHILD).is_some() {
            let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(installed);
            case(
                Some(patch::<Table>("_duckdb.ENGINE", engine)),
                false,
                profile,
                closed.clone(),
            );
            return;
        }
        let output = child(PATH, "driver", &[]);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}"
        );
        case(
            Some(patch::<Table>("_duckdb.ENGINE", engine)),
            false,
            profile,
            closed.clone(),
        );
        let context = ("PIE-R2006", "session_setting_mismatch");
        // A `SET` that fails, then each of the attempt's own limits changed after the route set it,
        // which only its own check of the read-back sees.
        for first in [
            &["pietto_no_such_setting", "1", "1"],
            &["threads", "3", "3"],
            &["memory_limit", "'3GiB'", "3.0 GiB"],
        ] {
            *SET_FIRST.lock().expect("a setting") = first;
            let hook = patch::<Table>("_duckdb.SETTINGS", settings);
            case(Some(hook), false, context, closed.clone());
        }
        // A row the engine does not have is refused, never skipped: 2.0.0's name of
        // logging_sink, and an absent row whose stated value is NULL, as enable_profiling's is.
        for extra in [
            ("threads", Some("2")),
            ("logging_storage", Some("memory")),
            ("pietto_no_such_setting", None),
        ] {
            *EXTRA.lock().expect("extra") = Some(extra);
            let hook = patch::<fn() -> &'static [Row]>("_duckdb.READ_BACK", read_back);
            case(Some(hook), false, context, closed.clone());
        }
        let registered = vec![
            call(&["connect", ":memory:"]),
            call(&["register", "pietto_arrow_0"]),
            call(&["close"]),
        ];
        case(None, true, context, registered);
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_statement_and_result_failures_are_attempt_failures
    #[test]
    fn test_statement_and_result_failures_are_attempt_failures() {
        let relation = "FROM temp.main.\"pietto_arrow_0\"";
        let mut cases = vec![
            (
                format!(
                    "SELECT CAST(9223372036854775807 AS BIGINT) + \"c0\" AS \"id\", \"c2\" AS \"note\" {relation}"
                ),
                "PIE-R3003",
                "OutOfRangeException",
                "query",
            ),
            (
                format!("SELECT \"c0\" AS \"ID\", \"c2\" AS \"note\" {relation}"),
                "PIE-R3005",
                "ResultError",
                "result",
            ),
            (
                format!("SELECT \"c2\" AS \"id\", \"c2\" AS \"note\" {relation}"),
                "PIE-R3005",
                "ResultError",
                "result",
            ),
            (
                format!("SELECT CAST(NULL AS BIGINT) AS \"id\", \"c2\" AS \"note\" {relation}"),
                "PIE-R3005",
                "ResultError",
                "result",
            ),
        ];
        // Rows before the overflow: within DuckDB's first buffer it is raised as the statement
        // opens, after it as a batch is read. The failure is the same.
        for (before, rows) in [(2048, 4096), (500_000, 1_000_000)] {
            cases.push((
                format!(
                    "SELECT CAST(9223372036854775807 AS BIGINT) - {before} + CAST(range AS BIGINT) \
                     AS \"id\", NULL AS \"note\" FROM range({rows})"
                ),
                "PIE-R3003",
                "OutOfRangeException",
                "query",
            ));
        }
        for (sql, code_, cause, phase) in cases {
            let (attempt, handle) = projection_sql(&ExecutionLimits::default(), &sql);
            let failure = failed(&handle);
            let f = &failure.failure;
            assert_eq!(
                (f.code.as_str(), f.cause.as_deref(), f.sqlstate.as_deref()),
                (code_, Some(cause), None),
                "{sql}"
            );
            let o = handle.outcome();
            assert_eq!(
                (f.phase.as_deref(), o.end.as_str()),
                (Some(phase), "FAILED")
            );
            assert_eq!(o.transaction, "UNKNOWN");
            assert_eq!(calls(&attempt), both(opened(), ended()));
            // The column of a refused value is named; another label belongs to none.
            let value = code_ == "PIE-R3005" && !sql.contains("\"ID\"");
            assert_eq!(f.column.as_deref(), value.then_some("id"), "{sql}");
        }
    }

    /// A statement that needs more than its `memory_limit` says which limit ended it, whether
    /// DuckDB raises it before the first batch or while one is read.
    #[test]
    fn a_statement_beyond_the_memory_limit_names_the_limit() {
        const GIB: i64 = 1 << 30;
        let list = "SELECT CAST(length(list(range)) AS BIGINT) AS \"id\", NULL AS \"note\" \
                    FROM range(200000000)";
        for sql in [
            list.to_owned(),
            format!(
                "SELECT CAST(range AS BIGINT) AS \"id\", NULL AS \"note\" FROM range(4096) \
                 UNION ALL {list}"
            ),
        ] {
            let mut owner = attempt(
                &query("projection"),
                &[input("orders", orders(&ROWS))],
                &ExecutionLimits::default(),
                &Value::None,
            );
            assert_eq!(owner.resources.memory_bytes, 2 * GIB);
            owner.resources.memory_bytes = GIB;
            owner._sql = sql.clone();
            let (_, handle) = prepared(owner);
            let failure = failed(&handle);
            let f = &failure.failure;
            assert_eq!(
                (f.code.as_str(), f.detail.as_deref(), f.phase.as_deref()),
                ("PIE-R3003", Some("memory_limit_exceeded"), Some("query")),
                "{sql}"
            );
            let text = f.__str__().expect("a text");
            assert!(
                text.contains("resources=DuckDBArrowResources(memory_bytes=...)"),
                "{text}"
            );
        }
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_the_session_holds_every_spec_value_once_it_is_set_up
    ///
    /// The package's two replacement-scan settings are absent from a Rust-owned engine
    /// (R-W9-32): they read as absent, every other row has the spec's value.
    #[test]
    fn test_the_session_holds_every_spec_value_once_it_is_set_up() {
        use pietto_drivers::Value as Sql;
        use pietto_drivers::duckdb::Connection;
        const PACKAGE: [&str; 2] = ["python_enable_replacements", "python_scan_all_frames"];
        let data = scratch("csv").join("data.csv");
        std::fs::write(&data, "a\n1\n").expect("csv");
        let path = data.to_str().expect("UTF-8").to_owned();
        assert!(!path.contains('\''));
        let csv = format!("SELECT a FROM read_csv('{path}')");
        let mut default = Connection::connect(":memory:").expect("default connection");
        let rows = default
            .fetchall(&csv)
            .expect("a default connection reads it");
        assert_eq!(rows, [vec![Sql::Int(1.into())]]);
        default.close().expect("closed");
        let (attempt, handle) = projection(&ExecutionLimits::default());
        let checked = Arc::new(Mutex::new(Vec::new()));
        let done = checked.clone();
        *attempt.forge.statement.lock().expect("hook") = Some(Box::new(move |_, connection| {
            let rows = connection.fetchall("SELECT name, value FROM duckdb_settings()");
            let rows = rows.expect("settings");
            let text = |value: &Sql| match value {
                Sql::Str(text) => Some(text.as_str().expect("UTF-8").to_owned()),
                Sql::None => None,
                other => panic!("{other:?}"),
            };
            // dict(rows): the last row of a name wins.
            let observed = |name: &str| {
                (rows.iter().rev())
                    .find(|row| text(&row[0]).as_deref() == Some(name))
                    .map(|row| text(&row[1]))
            };
            for (name, value) in route::READ_BACK.iter() {
                let want = (!PACKAGE.contains(name)).then(|| value.map(str::to_owned));
                assert_eq!(observed(name), want, "{name}");
            }
            let locked = connection.execute("SET threads = 2").expect_err("locked");
            assert_eq!(locked.class, "InvalidInputException");
            assert!(locked.message.contains("locked"), "{}", locked.message);
            let refused = connection.fetchall(&csv).expect_err("no file access");
            assert_eq!(refused.class, "PermissionException");
            done.lock().expect("checked").push(true);
        }));
        let batches = read(&handle).expect("rows");
        assert_eq!(
            batches.iter().map(RecordBatch::num_rows).sum::<usize>(),
            ROWS.len()
        );
        assert_eq!(*checked.lock().expect("checked"), [true]);
    }

    /// tests/test_execution_api_duckdb_arrow.py::test_a_failed_close_is_a_finalization_failure
    ///
    /// Both parameters (`close`, `reader`).
    #[test]
    fn test_a_failed_close_is_a_finalization_failure() {
        for step in ["close", "reader"] {
            let (attempt, handle) = projection(&ExecutionLimits::default());
            handle.__enter__().expect("opened");
            *attempt.forge.fail_close.lock().expect("hook") = Some(step);
            let mut result = Ok(());
            loop {
                match handle.__next__() {
                    Ok(Some(_)) => {}
                    Ok(None) => break,
                    Err(error) => {
                        result = Err(error);
                        break;
                    }
                }
            }
            let error = result.as_ref().err().map(|e| (class(e), true));
            assert!(!handle.__exit__(error));
            let Err(ExecutionError::AttemptFailed(failure)) = result else {
                panic!("not AttemptFailed: {result:?}")
            };
            let o = handle.outcome();
            assert_eq!(
                (
                    failure.failure.code.as_str(),
                    o.end.as_str(),
                    o.cleanup.as_str()
                ),
                ("PIE-R3006", "FAILED", "FAILED")
            );
            let cleanup: Vec<_> = (o.cleanup_failures.iter())
                .map(|f| (f.code.as_str(), f.phase.as_deref(), f.cause.as_deref()))
                .collect();
            assert_eq!(cleanup, [("PIE-R5001", Some(step), Some("RuntimeError"))]);
            assert_eq!(calls(&attempt), both(opened(), ended()));
        }
    }
}

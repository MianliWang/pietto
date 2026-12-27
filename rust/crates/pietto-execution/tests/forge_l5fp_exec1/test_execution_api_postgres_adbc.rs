//! `tests/test_execution_api_postgres_adbc.py` (base `c32efdd`): public PostgreSQL ADBC route
//! checks that need no PostgreSQL service. The Python tests replaced the composition root's
//! private owner constructor or read `handle._owner`; here the private inputs `execute` composes
//! are checked through the same conversions and the private consumer is called directly
//! (L5-FORGE-INDEX §4, inject stub/forbid, Q2 (a)).

use std::path::PathBuf;
use std::sync::Arc;

use pietto_exec::_project::project_public_execution::prepare_postgres_adbc_attempt;
use pietto_execution::execution::_access::{
    ExecutionLimits, PostgresAccess, PostgresDeploymentPremise,
};
use pietto_execution::execution::_errors::RequestRejected;
use pietto_execution::execution::_handle::{ResultHandle, execute};
use pietto_execution::execution::_query::{CompiledQuery, Template, compile_query};
use pietto_execution::py::{Instance, Value};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pyvalue::PyStr;

const PASSWORD: &str = "pw-adbc-never-shown";

const SINCE: &str = "
query since(low: Int, note: Text | None):
    from items
    where id > low and (note is None or label != note)
    select:
        id
        tag = note
        next = low + 1
";

fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

fn int(n: i64) -> Value {
    Value::Int(n.into())
}

pub fn supported() -> Vec<CompiledValue> {
    (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect()
}

/// `api.write_example(directory)` (the `postgres-project` fixture), with `extra` appended to
/// its `main.pietto`.
pub fn example(name: &str, extra: &str) -> PathBuf {
    let fixture = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/postgres-project"
    ));
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("forge-l5fp-exec1-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    for file in ["pietto.toml", "contract.json", "main.pietto"] {
        std::fs::copy(fixture.join(file), root.join(file)).expect("copy");
    }
    let main = root.join("main.pietto");
    let text = std::fs::read_to_string(&main).expect("main") + extra;
    std::fs::write(main, text).expect("main");
    root
}

/// The project at `root` with `id` as the key of its rows, which an order by `id` needs before
/// a limit or a window.
pub fn keyed(root: PathBuf) -> PathBuf {
    let main = root.join("main.pietto");
    let text = std::fs::read_to_string(&main).expect("main");
    assert_eq!(text.matches("    label: Text\n").count(), 1);
    let text = text.replace(
        "    label: Text\n",
        "    label: Text\n    id_key = unique(id)\n",
    );
    std::fs::write(main, text).expect("main");
    root
}

pub fn compiled(
    root: &std::path::Path,
    kind: &str,
    name: &str,
    policy: &str,
) -> Arc<CompiledQuery> {
    compile_query(
        &s(root.to_str().expect("UTF-8")),
        &s("main.pietto"),
        &s(kind),
        &s(name),
        &s("postgres"),
        &s("contract.json"),
        &s(policy),
        &supported(),
    )
    .unwrap_or_else(|_| panic!("compile_query {name}"))
}

/// `execution.PostgresAccess(host, 5432, "app", "reader", PASSWORD, sslmode, ca_file)`.
pub fn access(sslmode: &str, ca_file: Option<&str>) -> PostgresAccess {
    PostgresAccess {
        host: s("127.0.0.1"),
        port: int(5432),
        database: s("app"),
        user: s("reader"),
        password: s(PASSWORD),
        sslmode: s(sslmode),
        ca_file: ca_file.map_or(Value::None, s),
    }
}

fn premise() -> PostgresDeploymentPremise {
    PostgresDeploymentPremise {
        schemas: Value::Tuple(vec![s("fixture"), s("pg_catalog")]),
        verify: Value::Str("trust".into()),
    }
}

fn run(
    query: &Arc<CompiledQuery>,
    access: PostgresAccess,
    values: Value,
    parameters: Value,
) -> Result<Arc<ResultHandle>, RequestRejected> {
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    execute(
        &Value::Object(Instance::CompiledQuery(query.clone())),
        &s("postgres_adbc"),
        &Value::Object(Instance::PostgresAccess(Arc::new(access))),
        &Value::Object(Instance::PostgresDeploymentPremise(Arc::new(premise()))),
        &Value::Object(Instance::ExecutionLimits(Arc::new(
            ExecutionLimits::default(),
        ))),
        &s("stable"),
        &values,
        &parameters,
        &Value::None,
        &supported(),
    )
}

fn template(
    query: &CompiledQuery,
) -> Arc<pietto_exec::_project::project_execution_template::ExecutionTemplate> {
    let Template::Live(template) = &query._template else {
        panic!("a live template")
    };
    template.clone()
}

fn named(pairs: &[(&str, PyValue)]) -> indexmap::IndexMap<String, PyValue> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

fn py_int(n: i64) -> PyValue {
    PyValue::Int(pyvalue::PyInt::from(n))
}

fn py_str(text: &str) -> PyValue {
    PyValue::Str(PyStr::from(text))
}

/// tests/test_execution_api_postgres_adbc.py::test_adbc_route_dispatches_one_private_owner_with_fresh_public_inputs
///
/// Python stubbed `prepare_postgres_adbc_attempt` and compared the inputs `execute` passed it:
/// here they are the public layer's own conversions (fresh private access with its `require`
/// default, the default limits; the schemas: D39-1's oracle test), and the route's owner they reach is the
/// handle's.
#[test]
fn test_adbc_route_dispatches_one_private_owner_with_fresh_public_inputs() {
    if crate::clean::rerun_clean() {
        return;
    }
    let query = compiled(
        &example("dispatch", ""),
        "table",
        "active_items",
        "preserve",
    );
    let public = access("require", None);
    let private = public.private();
    assert_eq!(
        private,
        pietto_exec::_project::project_execution::PostgresAccess {
            host: "127.0.0.1".into(),
            port: 5432,
            database: "app".into(),
            user: "reader".into(),
            password: PASSWORD.into(),
            sslmode: "require".into(),
            ca_file: None,
        }
    );
    // The premise's schemas reach the owner unchanged (D39-1:
    // execution_oracle.rs::postgres_premise_schemas_match_the_oracle).
    let (limits, overflow) = ExecutionLimits::default().private();
    assert!(!overflow);
    assert_eq!(
        limits,
        pietto_exec::_project::project_execution::ExecutionLimits::default()
    );
    let handle = run(&query, public, Value::None, Value::None).expect("a handle");
    assert_eq!(handle.route(), "postgres_adbc");
    let owner = prepare_postgres_adbc_attempt(
        &template(&query),
        Arc::new(private),
        vec!["fixture".into(), "pg_catalog".into()],
        pietto_exec::_project::project_execution::Verify::Trust,
        Arc::new(limits),
        "stable",
        None,
        None,
        &supported(),
    )
    .unwrap_or_else(|_| panic!("the private owner"));
    assert_eq!(owner.request.route, "postgres_adbc");
    handle.close();
}

/// tests/test_execution_api_postgres_adbc.py::test_adbc_submits_each_parameter_with_its_type_at_the_driver
///
/// The submission's statement, arguments and their type tags (`_parameters("query")`, what the
/// native statement binds: `Int` -> int64, `Text` -> string, one column `p<n>` each).
#[test]
fn test_adbc_submits_each_parameter_with_its_type_at_the_driver() {
    if crate::clean::rerun_clean() {
        return;
    }
    let since = compiled(&example("since", SINCE), "query", "since", "bind-safe");
    let template = template(&since);
    for (parameters, arguments) in [
        (
            named(&[("low", py_int(5)), ("note", py_str("x"))]),
            vec![py_int(5), py_str("x"), py_int(1)],
        ),
        (
            named(&[("low", py_int(-5)), ("note", PyValue::None)]),
            vec![py_int(-5), PyValue::None, py_int(1)],
        ),
    ] {
        let owner = prepare_postgres_adbc_attempt(
            &template,
            Arc::new(access("require", None).private()),
            vec!["fixture".into(), "pg_catalog".into()],
            pietto_exec::_project::project_execution::Verify::Trust,
            Arc::new(Default::default()),
            "stable",
            None,
            Some(&parameters),
            &supported(),
        )
        .unwrap_or_else(|_| panic!("the private owner"));
        let Ok((sql, bound, tags)) = owner._parameters("query") else {
            panic!("_parameters")
        };
        assert_eq!(sql, template.artifact.fields().rendered().sql);
        assert_eq!(format!("{bound:?}"), format!("{arguments:?}"));
        assert_eq!(tags, ["Int", "Text", "Int"]);
    }
}

/// tests/test_execution_api_postgres_adbc.py::test_adbc_refuses_each_parameter_input_before_the_bridge_opens
///
/// The forbidden owner constructor: `prepare_postgres_adbc_attempt` binds before it constructs
/// the owner (source order, checked over its text), and the refusal is public.
#[test]
fn test_adbc_refuses_each_parameter_input_before_the_bridge_opens() {
    if crate::clean::rerun_clean() {
        return;
    }
    owner_after_binding();
    let since = compiled(&example("refuse", SINCE), "query", "since", "bind-safe");
    let dict = |pairs: Vec<(&str, Value)>| {
        Value::Dict(pairs.into_iter().map(|(k, v)| (s(k), v)).collect())
    };
    for (parameters, code, detail) in [
        (Value::None, "PIE-R1006", "parameter_names_mismatch"),
        (
            dict(vec![("low", int(5)), ("note", s("x")), ("high", int(1))]),
            "PIE-R1006",
            "parameter_names_mismatch",
        ),
        (
            dict(vec![("low", Value::Float(5.0)), ("note", s("x"))]),
            "PIE-R1006",
            "parameter_value_mismatch:0:Int",
        ),
        (
            dict(vec![("low", Value::None), ("note", s("x"))]),
            "PIE-R1006",
            "parameter_value_mismatch:0:Int",
        ),
        (
            dict(vec![("low", int(5)), ("note", Value::Bytes(b"x".to_vec()))]),
            "PIE-R1006",
            "parameter_value_mismatch:1:Text",
        ),
        (
            Value::Other {
                type_name: "list".into(),
                repr: "[('low', 5)]".into(),
            },
            "PIE-R1002",
            "parameters_type_mismatch",
        ),
        (
            dict(vec![("low", int(i64::MAX)), ("note", Value::None)]),
            "PIE-R1004",
            "slot_value_out_of_range",
        ),
    ] {
        let Err(refused) = run(&since, access("require", None), Value::None, parameters) else {
            panic!("{detail}: not refused")
        };
        let failure = &refused.failure;
        assert_eq!(
            (failure.code.as_str(), failure.detail.as_deref()),
            (code, Some(detail))
        );
    }
}

/// `prepare_postgres_adbc_attempt` constructs its owner only after the template is bound.
fn owner_after_binding() {
    let module = include_str!("../../../pietto-exec/src/_project/project_public_execution.rs");
    let start = module
        .find("pub fn prepare_postgres_adbc_attempt")
        .expect("the function");
    let body = &module[start..];
    let body = &body[..body[1..].find("\npub fn ").map_or(body.len(), |e| e + 1)];
    let owner = body.find("PostgresADBCExecution::new").expect("the owner");
    let bound = body.find("bind").expect("the binding");
    let profile = body
        .find("verify_execution_request")
        .or_else(|| body.find("prepare_bound_execution"))
        .unwrap_or(0);
    assert!(
        bound < owner && profile < owner,
        "the owner is constructed before the request checks"
    );
}

/// tests/test_execution_api_postgres_adbc.py::test_adbc_refuses_a_ca_file_profile_before_the_bridge_opens
#[test]
fn test_adbc_refuses_a_ca_file_profile_before_the_bridge_opens() {
    if crate::clean::rerun_clean() {
        return;
    }
    owner_after_binding();
    let query = compiled(&example("ca-file", ""), "table", "active_items", "preserve");
    for (sslmode, ca_file) in [("require", "system"), ("disable", "ca.pem")] {
        let Err(refused) = run(
            &query,
            access(sslmode, Some(ca_file)),
            Value::None,
            Value::None,
        ) else {
            panic!("{sslmode}/{ca_file}: not refused")
        };
        let failure = &refused.failure;
        assert_eq!(
            (failure.code.as_str(), failure.detail.as_deref()),
            ("PIE-R1002", Some("access_profile_not_admitted"))
        );
    }
}

/// tests/test_execution_api_postgres_adbc.py::test_adbc_ambient_refusal_precedes_private_owner_import
///
/// Python injected the refusal into `refuse_ambient`; here a real ambient `PGHOST` (in a child
/// process) makes `prepare_postgres_adbc_attempt` refuse first, before its template or access is
/// read: the template is a refused one's and the access names no TLS profile.
#[test]
fn test_adbc_ambient_refusal_precedes_private_owner_import() {
    const CASE: &str = "ambient";
    if std::env::var(crate::forge_l5fp_exec1::CHILD).as_deref() != Ok(CASE) {
        let done = crate::forge_l5fp_exec1::child(
            "test_execution_api_postgres_adbc::test_adbc_ambient_refusal_precedes_private_owner_import",
            CASE,
            &[("PGHOST", "elsewhere.invalid")],
        );
        assert!(
            done.status.success(),
            "{}{}",
            String::from_utf8_lossy(&done.stdout),
            String::from_utf8_lossy(&done.stderr)
        );
        return;
    }
    let query = compiled(&example("ambient", ""), "table", "active_items", "preserve");
    let refused = prepare_postgres_adbc_attempt(
        &template(&query),
        Arc::new(access("disable", Some("ca.pem")).private()),
        vec!["fixture".into()],
        pietto_exec::_project::project_execution::Verify::Trust,
        Arc::new(Default::default()),
        "stable",
        Some(vec![py_int(1), py_int(2)]),
        None,
        &supported(),
    );
    let Err(pietto_exec::_project::project_execution_postgres::OwnerError::Raised(error)) = refused
    else {
        panic!("not refused")
    };
    assert_eq!(
        (error.class, error.message.as_str()),
        ("ExecutionError", "EXECUTION_AMBIENT_CONNECTION_PROFILE")
    );
}

/// tests/test_execution_api_postgres_adbc.py::test_adbc_submits_a_typed_parameter_as_its_canonical_text
///
/// A Decimal, Date, Timestamp or UUID value is bound as one text column holding its canonical
/// text (`_parameters("query")`'s values; a tag other than `Int`/`Bool`/`Float` is a `string`
/// column, a NULL a NULL of it: the native `param`, checked over its source text). The projects
/// are `probe.fixture("postgres", "Q_query_parameters", variant)` (recorded by
/// `stage2/prep/l5fp-exec1/dump_typed.py` in `fixtures/forge_l5fp_exec1_typed.json`).
#[test]
fn test_adbc_submits_a_typed_parameter_as_its_canonical_text() {
    if crate::clean::rerun_clean() {
        return;
    }
    use pietto_plan::_project::project_sql_emission_parameters::DecimalValue;
    use pietto_project_core::ports::{Date, Datetime};
    use pyvalue::json::{Key, Value as J};
    let text = include_str!("../fixtures/forge_l5fp_exec1_typed.json");
    let all = pyvalue::json_read::loads(&PyStr::from(text), &mut Default::default()).expect("JSON");
    let get = |value: &J, name: &str| -> String {
        let J::Object(pairs) = value else {
            panic!("not an object")
        };
        match &(pairs.iter())
            .find(|(k, _)| *k == Key::Str(PyStr::from(name)))
            .unwrap_or_else(|| panic!("no {name}"))
            .1
        {
            J::Str(text) => text.as_str().expect("UTF-8").to_owned(),
            J::Object(_) => panic!("an object"),
            other => panic!("not a str: {other:?}"),
        }
    };
    let J::Object(variants) = &all else {
        panic!("variants")
    };
    let epoch = Date::new(1970, 1, 1).expect("date");
    let cases = [
        (
            "typed_timestamp",
            named(&[
                (
                    "since",
                    PyValue::Datetime(Datetime {
                        date: epoch,
                        hour: 0,
                        minute: 0,
                        second: 0,
                        microsecond: 0,
                        utcoffset: None,
                    }),
                ),
                ("day", PyValue::Date(epoch)),
                (
                    "floor",
                    PyValue::Decimal(DecimalValue::Finite(
                        pyvalue::decimal::PyDecimal::from_literal("0").expect("decimal"),
                    )),
                ),
            ]),
            vec![
                Some("1970-01-01 00:00:00.000000"),
                Some("1970-01-01"),
                Some("0"),
            ],
        ),
        (
            "typed_uuid",
            named(&[
                (
                    "key",
                    PyValue::Uuid(0x0011_2233_4455_6677_8899_aabb_ccdd_eeff),
                ),
                ("unset", PyValue::None),
            ]),
            vec![Some("00112233-4455-6677-8899-aabbccddeeff"), None],
        ),
    ];
    for (variant, parameters, columns) in cases {
        let item = &(variants.iter())
            .find(|(k, _)| *k == Key::Str(PyStr::from(variant)))
            .expect("variant")
            .1;
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("forge-l5fp-exec1-{}-{variant}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("dir");
        for (file, key) in [
            ("pietto.toml", "config"),
            ("main.pietto", "source"),
            ("contract.json", "contract"),
        ] {
            std::fs::write(root.join(file), get(item, key)).expect("file");
        }
        let query = compiled(&root, "query", "result", "preserve");
        let owner = prepare_postgres_adbc_attempt(
            &template(&query),
            Arc::new(access("require", None).private()),
            vec!["public".into(), "pg_catalog".into()],
            pietto_exec::_project::project_execution::Verify::Trust,
            Arc::new(Default::default()),
            "stable",
            None,
            Some(&parameters),
            &supported(),
        )
        .unwrap_or_else(|_| panic!("{variant}: the private owner"));
        let Ok((_sql, bound, tags)) = owner._parameters("query") else {
            panic!("{variant}: _parameters")
        };
        let expected: Vec<PyValue> = (columns.iter())
            .map(|c| c.map_or(PyValue::None, py_str))
            .collect();
        assert_eq!(format!("{bound:?}"), format!("{expected:?}"), "{variant}");
        assert!(
            tags.iter()
                .all(|t| !["Int", "Bool", "Float"].contains(&t.as_str())),
            "{variant}: {tags:?} are string columns"
        );
    }
    let native =
        include_str!("../../../pietto-exec/src/_project/project_execution_postgres_adbc_native.rs");
    assert!(
        native.contains("_ => Param::Text(None),")
            && native.contains("(_, PyValue::Str(s)) => Param::Text(Some(")
    );
}

/// The ADBC owner after a close whose deadline timer outlived `_finish`'s join, as
/// pietto-exec's in-crate `project_execution_postgres_adbc::forge_l5fp_exec1` test asserts the
/// real owner reports it: retired, not closed until a close after the timer ended (`live`), the
/// transaction UNKNOWN, cleanup `FAILED_REMOTE_UNOBSERVED`, Python's forged primary kept.
#[derive(Debug)]
struct TimedOutCleanup {
    attempt: String,
    live: std::sync::atomic::AtomicBool,
    closed: std::sync::atomic::AtomicBool,
}
impl pietto_execution::execution::_handle::Owner for TimedOutCleanup {}
impl pietto_execution::execution::_handle::OwnerMethods for TimedOutCleanup {
    fn attempt(&self) -> String {
        self.attempt.clone()
    }
    fn attempt_facts(&self) -> pietto_execution::execution::_handle::AttemptFacts {
        use pietto_exec::_project::project_execution::{
            ExecutionFailure, ExecutionFailureBase, ExecutionOutcome,
        };
        let base = |phase: &str, kind: &str| {
            ExecutionFailure::ExecutionFailureBase(Arc::new(ExecutionFailureBase {
                phase: phase.to_owned(),
                kind: kind.to_owned(),
                sqlstate: None,
                detail: None,
            }))
        };
        pietto_execution::execution::_handle::AttemptFacts {
            closed: self.closed.load(std::sync::atomic::Ordering::SeqCst),
            deadline: false,
            connected: false,
            outcome: ExecutionOutcome {
                attempt: self.attempt.clone(),
                source: "EARLY_CLOSE".to_owned(),
                transaction: "UNKNOWN".to_owned(),
                delivery: "INCOMPLETE".to_owned(),
                cleanup: "FAILED_REMOTE_UNOBSERVED".to_owned(),
                rows: 0,
                batches: 0,
                bytes: 0,
                primary: Some(base("original_failure", "ValueError")),
                cleanup_failures: vec![base("control_join", "TimeoutError")],
                cancel_requested: false,
                cancel_sent: false,
                cancel_observed: false,
                notes: Vec::new(),
            },
            terminal: Some("STOPPED_EARLY"),
        }
    }
    fn open(&self) -> Result<(), Box<pietto_execution::execution::_errors::Raised>> {
        panic!("a pending cleanup retry opens nothing")
    }
    fn __next__(
        &self,
    ) -> Result<
        Option<pietto_execution::execution::_handle::Managed>,
        Box<pietto_execution::execution::_errors::Raised>,
    > {
        panic!("a pending cleanup retry reads nothing")
    }
    fn close(&self) {
        let live = self.live.load(std::sync::atomic::Ordering::SeqCst);
        self.closed
            .store(!live, std::sync::atomic::Ordering::SeqCst);
    }
    fn cancel(&self) {}
    fn __exit__(&self, _: Option<&str>) {}
    fn schema(
        &self,
    ) -> Result<arrow_schema::SchemaRef, Box<pietto_execution::execution::_errors::Raised>> {
        panic!("no schema read")
    }
}

/// tests/test_execution_api_postgres_adbc.py::test_adbc_cleanup_timeout_is_publicly_terminal_until_explicit_retry
///
/// The public handle's half: `execute(query, route="postgres_adbc", ...)`'s handle over an
/// owner whose cleanup timed out (the owner half, the live timer, is pietto-exec's in-crate
/// test): the end is `FAILED_REMOTE_UNOBSERVED` and the primary PIE-R3999 at
/// `original_failure` while it is not closed, `next` and `__enter__` are PIE-R4001; once the
/// timer ended the explicit retry closes it, transaction UNKNOWN, primary kept.
#[test]
fn test_adbc_cleanup_timeout_is_publicly_terminal_until_explicit_retry() {
    if crate::clean::rerun_clean() {
        return;
    }
    use pietto_execution::execution::_errors::ExecutionError;
    use std::sync::atomic::{AtomicBool, Ordering};
    let query = compiled(&example("cleanup", ""), "table", "active_items", "preserve");
    let public = run(&query, access("require", None), Value::None, Value::None).expect("a handle");
    let owner = Arc::new(TimedOutCleanup {
        attempt: public.attempt(),
        live: AtomicBool::new(true),
        closed: AtomicBool::new(false),
    });
    let handle = ResultHandle {
        _owner: owner.clone(),
        _route: public.route(),
        _finalizer: std::sync::Mutex::new(false),
        _recorded: std::sync::Mutex::new(None),
    };
    let primary = |handle: &ResultHandle| {
        let p = handle.outcome().primary.clone().expect("a primary");
        (p.code, p.phase)
    };
    let expected = ("PIE-R3999".to_owned(), Some("original_failure".to_owned()));
    handle.close();
    assert!(!handle.closed());
    assert_eq!(handle.outcome().end, "FAILED_REMOTE_UNOBSERVED");
    assert_eq!(primary(&handle), expected);
    let misuse = |refused: Result<(), ExecutionError>| match refused {
        Err(ExecutionError::HandleMisuse(m)) => assert_eq!(m.failure.code, "PIE-R4001"),
        other => panic!("{:?}", other.is_ok()),
    };
    misuse(handle.__next__().map(|_| ()));
    misuse(handle.__enter__().map(|_| ()));

    owner.live.store(false, Ordering::SeqCst);
    handle.close();
    assert!(handle.closed());
    assert_eq!(handle.outcome().transaction, "UNKNOWN");
    assert_eq!(primary(&handle), expected);
}

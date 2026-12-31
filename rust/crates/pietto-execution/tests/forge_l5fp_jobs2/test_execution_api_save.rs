//! `tests/test_execution_api_save.py` (base `c32efdd`): every entry that starts a saved
//! generation checks its request (values, isolation, parameters, CA file) before the workspace
//! opens or a control row is written.

use std::sync::OnceLock;

use pietto_exec::_project::project_execution::RowSecurity;
use pietto_execution::execution::_errors::{ExecutionError, Failure, RequestRejected};
use pietto_execution::execution::_handle::execute;
use pietto_execution::execution::_r2::save_recoverable;
use pietto_execution::execution::_relay::relay_live;
use pietto_execution::execution::_saved::save;
use pietto_execution::py::Value;

use super::test_execution_recovery::declarations;
use super::{
    access, example, example_with, int, limits, not_opened, op, premise, reaches_workspace,
    refusal, refused_by_workspace, s, supported,
};

/// The module's `query` fixture: the example's `active_items` table.
fn query() -> &'static Value {
    static QUERY: OnceLock<Value> = OnceLock::new();
    QUERY.get_or_init(|| example("table", "active_items", ""))
}

/// `SINCE`, the `since` fixture's entry query (an Int and a nullable Text parameter).
const SINCE: &str = "\nquery since(low: Int, note: Text | None):\n    from items\n    where id > low and (note is None or label != note)\n    select:\n        id\n        next = low + 1\n";

fn since() -> &'static Value {
    static SINCE_QUERY: OnceLock<Value> = OnceLock::new();
    SINCE_QUERY.get_or_init(|| example("query", "since", SINCE))
}

/// `execution.save(workspace, query, operation=..., route="postgres_rows", access=...,
/// premise=..., isolation=isolation, values=values)`.
fn save_with(workspace: &Value, isolation: &str, values: &Value) -> Result<(), RequestRejected> {
    save(
        workspace,
        query(),
        &op(),
        &s("postgres_rows"),
        &access(None),
        &premise(),
        &limits(),
        &s(isolation),
        values,
        &Value::None,
        &Value::None,
        supported(),
    )
    .map(|_| ())
}

/// tests/test_execution_api_save.py::test_save_refuses_wrong_values_before_any_workspace_control_write
#[test]
fn test_save_refuses_wrong_values_before_any_workspace_control_write() {
    let workspace = not_opened('0');
    reaches_workspace(save_with(&workspace, "stable", &Value::None));
    assert_eq!(
        refusal(save_with(
            &workspace,
            "stable",
            &Value::Tuple(vec![s("wrong")])
        )),
        ("PIE-R1006".to_owned(), "slot_count_mismatch".to_owned())
    );
}

/// tests/test_execution_api_save.py::test_save_checks_isolation_before_opening_workspace
#[test]
fn test_save_checks_isolation_before_opening_workspace() {
    let workspace = not_opened('2');
    reaches_workspace(save_with(&workspace, "stable", &Value::None));
    assert_eq!(
        refusal(save_with(&workspace, "not-an-isolation", &Value::None)),
        ("PIE-R1002".to_owned(), "isolation_not_admitted".to_owned())
    );
}

/// `getattr(execution, operation)(workspace, query, **_generation_arguments(operation,
/// parameters))` with `route` and `access` replaced (`query` is `since` but in PC2.02's case).
fn generation(
    operation: &str,
    query: &Value,
    workspace: &Value,
    route: &str,
    access: &Value,
    parameters: &Value,
) -> Result<(), RequestRejected> {
    let (operation_id, route) = (op(), s(route));
    match operation {
        "save" => save(
            workspace,
            query,
            &operation_id,
            &route,
            access,
            &premise(),
            &limits(),
            &s("stable"),
            &Value::None,
            &Value::None,
            parameters,
            supported(),
        )
        .map(|_| ()),
        "save_recoverable" => save_recoverable(
            workspace,
            query,
            &Value::Tuple(vec![]),
            &operation_id,
            &route,
            access,
            &premise(),
            &limits(),
            &s("stable"),
            &Value::None,
            &Value::None,
            parameters,
            supported(),
        )
        .map(|_| ()),
        "relay_live" => relay_live(
            workspace,
            query,
            &operation_id,
            &route,
            access,
            &premise(),
            &s("/not-opened"),
            &s(&format!("sink-{}", "0".repeat(32))),
            &s("n"),
            &int(1),
            &s("r"),
            &int(1),
            &Value::Float(5.0),
            &Value::None,
            &s("stable"),
            &Value::None,
            parameters,
            supported(),
        )
        .map(|_| ()),
        other => panic!("{other}"),
    }
}

/// A Python `dict` of `str` keys.
fn dict(items: &[(&str, Value)]) -> Value {
    Value::Dict(items.iter().map(|(k, v)| (s(k), v.clone())).collect())
}

/// `{"low": 5, "note": None}`, the valid parameters.
fn valid() -> Value {
    dict(&[("low", int(5)), ("note", Value::None)])
}

const OPERATIONS: [&str; 3] = ["save", "save_recoverable", "relay_live"];

/// Ruling Q2 (a) for an entry that starts a generation: a valid request goes on past the
/// request checks, to a later stage (the workspace, the reference sink, or, for
/// `save_recoverable` with no source requirements, the R2 source closure).
#[track_caller]
fn passes_the_request_checks(result: Result<(), RequestRejected>) {
    let (code, detail) = refusal(result);
    assert!(
        refused_by_workspace(&detail)
            || detail.starts_with("sink_")
            || detail == "recovery_source_closure_mismatch",
        "a valid request stopped at the request checks: {code} {detail}"
    );
}

/// tests/test_execution_api_save.py::test_saved_operations_bind_parameters_before_the_workspace
#[test]
fn test_saved_operations_bind_parameters_before_the_workspace() {
    let workspace = not_opened('3');
    let cases = [
        (
            Value::Other {
                type_name: "list".to_owned(),
                repr: "[('low', 5)]".to_owned(),
            },
            "PIE-R1002",
            "parameters_type_mismatch",
        ),
        (Value::None, "PIE-R1006", "parameter_names_mismatch"),
        (
            dict(&[("low", int(5))]),
            "PIE-R1006",
            "parameter_names_mismatch",
        ),
        (
            dict(&[("low", Value::Bool(true)), ("note", Value::None)]),
            "PIE-R1006",
            "parameter_value_mismatch:0:Int",
        ),
        (
            dict(&[("low", Value::None), ("note", Value::None)]),
            "PIE-R1006",
            "parameter_value_mismatch:0:Int",
        ),
        (
            dict(&[("low", int(5)), ("note", int(5))]),
            "PIE-R1006",
            "parameter_value_mismatch:1:Text",
        ),
        (
            dict(&[("low", int(i64::MAX)), ("note", Value::None)]),
            "PIE-R1004",
            "slot_value_out_of_range",
        ),
    ];
    for operation in OPERATIONS {
        let call = |parameters: &Value| {
            generation(
                operation,
                since(),
                &workspace,
                "postgres_rows",
                &access(None),
                parameters,
            )
        };
        passes_the_request_checks(call(&valid()));
        for (parameters, code, detail) in &cases {
            assert_eq!(
                refusal(call(parameters)),
                ((*code).to_owned(), (*detail).to_owned()),
                "{operation} {parameters:?}"
            );
        }
    }
}

/// tests/test_execution_api_save.py::test_saved_operations_check_the_ca_file_before_the_workspace
#[test]
fn test_saved_operations_check_the_ca_file_before_the_workspace() {
    let workspace = not_opened('4');
    for operation in OPERATIONS {
        for route in ["postgres_rows", "postgres_adbc"] {
            passes_the_request_checks(generation(
                operation,
                since(),
                &workspace,
                route,
                &access(None),
                &valid(),
            ));
            assert_eq!(
                refusal(generation(
                    operation,
                    since(),
                    &workspace,
                    route,
                    &access(Some("system")),
                    &valid()
                )),
                (
                    "PIE-R1002".to_owned(),
                    "access_profile_not_admitted".to_owned()
                ),
                "{operation} {route}"
            );
        }
    }
}

/// `HEADER_SINCE`: the statement reads `low` three times.
const HEADER_SINCE: &str = "\nquery since(low: Int):\n    from items\n    where id > low and id < low + low\n    select:\n        id\n";

/// tests/test_execution_api_save.py::test_recoverable_pages_charge_the_parameter_limit_before_any_workspace
///
/// Python forbids `open_workspace` and `register_job` (13 is refused with `cause=Opened`); by
/// ruling Q2 (a) the request names `/not-opened` and 13 reaches that workspace.
#[test]
fn test_recoverable_pages_charge_the_parameter_limit_before_any_workspace() {
    for limit in [12, 13] {
        let query = example_with("query", "since", HEADER_SINCE, |contract| {
            let last = "\"value\": \"postgres_extended\"}";
            assert!(contract.contains(last));
            contract.replace(
                last,
                &format!(
                    "{last},\n    {{\"key\": \"resource_limits\", \"scope\": \"statement\", \"value\": {{\"parameters\": {limit}}}}}"
                ),
            )
        });
        let bundle = pietto_execution::execution::_query::export_bundle(&query).expect("bundle");
        let workspace = not_opened('4');
        let sources = declarations(&query).expect("a live query");
        let parameters = Value::Dict(vec![(s("low"), int(5))]);
        let saved = save_recoverable(
            &workspace,
            &query,
            &sources,
            &op(),
            &s("postgres_rows"),
            &access(None),
            &premise(),
            &limits(),
            &s("stable"),
            &Value::None,
            &Value::None,
            &parameters,
            supported(),
        );
        let recovered = pietto_execution::execution::_r2::recover(
            &workspace,
            &s(&format!("job-{}", "5".repeat(32))),
            &s(&format!("gen-{}", "6".repeat(32))),
            &Value::None,
            &query,
            &sources,
            &op(),
            &s("postgres_rows"),
            &access(None),
            &premise(),
            &limits(),
            &s(&bundle.pin),
            &s(&bundle.producer),
            &s(&bundle.compatibility),
            &s("parameter budget"),
            &int(1),
            &s("stable"),
            &Value::None,
            &parameters,
            supported(),
        );
        if limit == 12 {
            for (call, refused) in [
                ("save_recoverable", refusal(saved)),
                ("recover", refusal(recovered)),
            ] {
                assert_eq!(
                    refused,
                    (
                        "PIE-R1004".to_owned(),
                        "refinement_resource_limit_exceeded".to_owned()
                    ),
                    "{call}"
                );
            }
        } else {
            reaches_workspace(saved);
            reaches_workspace(recovered);
        }
    }
}

/// A run that has ended keeps its reply where the workspace cannot be read again after it.
#[test]
fn a_save_outlives_a_workspace_that_cannot_be_read_after_it() {
    use pietto_execution::execution::_saved::{_bundled, _ran};
    use pietto_execution::py::Instance;
    use pietto_jobs::_project::project_job_runtime::UnitState;
    let query = example("table", "active_items", "");
    let Value::Object(Instance::CompiledQuery(compiled)) = &query else {
        unreachable!("compile_query gives a CompiledQuery")
    };
    let [job, generation] = ["job", "gen"].map(|kind| format!("{kind}-{}", "1".repeat(32)));
    let ended = UnitState {
        handle: "admission".to_owned(),
        mode: "CAPTURE".to_owned(),
        job: job.clone(),
        generation: generation.clone(),
        state: "TERMINAL".to_owned(),
        activity: None,
        limiting: None,
        terminal: Some("COMPLETED".to_owned()),
        failure: None,
        reason: None,
        cancel: (false, None),
        durable_cancel: "NOT_REQUESTED".to_owned(),
        settlement: "RELEASED".to_owned(),
        counters: Vec::new(),
        events: Vec::new(),
    };
    let reply = _ran(
        &not_opened('5'),
        &op(),
        _bundled(compiled),
        job,
        generation.clone(),
        Ok((ended, None)),
    )
    .expect("a reply");
    assert_eq!(reply.terminal, "COMPLETED");
    assert_eq!(
        (&reply.generation, &reply.operation),
        (&Some(generation), &None)
    );
}

/// The contract of the example project without its sources (`contract["sources"] = []`).
fn sourceless(contract: &str) -> String {
    let start = contract.find("\"sources\": [").expect("sources") + "\"sources\": [".len();
    let end = contract.find("],\n  \"environment\"").expect("sources end");
    format!("{}{}", &contract[..start], &contract[end..])
}

/// `(route, access, premise)` of a PostgreSQL request whose premise names `schemas`.
fn postgres_request(schemas: &[&str]) -> (Value, Value, Value) {
    use pietto_execution::execution::_access::PostgresDeploymentPremise;
    use pietto_execution::py::Instance;
    let premise = Value::Object(Instance::PostgresDeploymentPremise(std::sync::Arc::new(
        PostgresDeploymentPremise {
            schemas: Value::Tuple(schemas.iter().map(|name| s(name)).collect()),
            verify: pietto_execution::py::Value::Str("trust".into()),
        },
    )));
    (s("postgres_rows"), access(None), premise)
}

/// The shared body of the VALUES and series rows: the ordinary save passes every request
/// check and reaches the workspace (ruling Q2 (a): `/not-opened`, where Python raises
/// `Opened`); `save_recoverable` and `recover` are refused with `detail` before it.
fn refused_without_coordinates(
    query: &Value,
    (route, access, premise): (Value, Value, Value),
    sources: usize,
    purpose: &str,
    detail: &str,
) {
    let workspace = not_opened('4');
    reaches_workspace(save(
        &workspace,
        query,
        &op(),
        &route,
        &access,
        &premise,
        &limits(),
        &s("stable"),
        &Value::None,
        &Value::None,
        &Value::None,
        supported(),
    ));
    let inputs = declarations(query).expect("a live query");
    assert!(matches!(&inputs, Value::Tuple(items) if items.len() == sources));
    let bundle = pietto_execution::execution::_query::export_bundle(query).expect("bundle");
    let saved = save_recoverable(
        &workspace,
        query,
        &inputs,
        &op(),
        &route,
        &access,
        &premise,
        &limits(),
        &s("stable"),
        &Value::None,
        &Value::None,
        &Value::None,
        supported(),
    );
    let recovered = pietto_execution::execution::_r2::recover(
        &workspace,
        &s(&format!("job-{}", "5".repeat(32))),
        &s(&format!("gen-{}", "6".repeat(32))),
        &Value::None,
        query,
        &inputs,
        &op(),
        &route,
        &access,
        &premise,
        &limits(),
        &s(&bundle.pin),
        &s(&bundle.producer),
        &s(&bundle.compatibility),
        &s(purpose),
        &int(1),
        &s("stable"),
        &Value::None,
        &Value::None,
        supported(),
    );
    for refused in [refusal(saved), refusal(recovered)] {
        assert_eq!(refused, ("PIE-R1004".to_owned(), detail.to_owned()));
    }
}

/// `SERIES_JOIN` and `SERIES_ONLY`.
const SERIES_JOIN: &str = "\nquery tagged:\n    let steps:\n        from generate_series(1, 3, 1) as n\n        select:\n            n\n    from items\n    let s = steps\n    inner join s on items.id == s.n\n    select:\n        id\n        step = s.n\n";
const SERIES_ONLY: &str =
    "\nquery tagged:\n    from generate_series(3, 1, -1) as n\n    select:\n        n\n";

/// tests/test_execution_api_save.py::test_series_rows_save_ordinarily_but_have_no_recovery_coordinates
#[test]
fn test_series_rows_save_ordinarily_but_have_no_recovery_coordinates() {
    for case in ["postgres_join", "postgres_only"] {
        let only = case == "postgres_only";
        let body = if only { SERIES_ONLY } else { SERIES_JOIN };
        let query = example_with("query", "tagged", body, |contract| {
            if only {
                sourceless(contract)
            } else {
                contract.to_owned()
            }
        });
        let schemas: &[&str] = if only {
            &["pg_catalog"]
        } else {
            &["fixture", "pg_catalog"]
        };
        refused_without_coordinates(
            &query,
            postgres_request(schemas),
            usize::from(!only),
            "series recovery",
            "recovery_table_function_not_admitted",
        );
    }
}

/// `VALUES_JOIN` and `VALUES_ONLY`.
const VALUES_JOIN: &str = "\nquery tagged:\n    let tags:\n        values(tid: Int, tag: Text):\n            1, \"one\"\n            2, \"two\"\n    from items\n    let t = tags\n    inner join t on items.id == t.tid\n    select:\n        id\n        tag = t.tag\n";
const VALUES_ONLY: &str = "\nquery tagged:\n    values(tid: Int, tag: Text):\n        1, \"one\"\n";

/// `values_query(directory, "mysql_join")`: `api.write_join_witness(directory, "mysql",
/// MYSQL_VALUES_JOIN)`, recorded in tree by the oracle
/// (`stage2/prep/l5fp-jobs2/dump_mysql_values_join.py`) as `fixtures/mysql-values-join`.
pub(super) fn mysql_values_join() -> Value {
    use pietto_execution::execution::_query::compile_query;
    use pietto_execution::py::Instance;
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/mysql-values-join"
    );
    // One dir per call, as the postgres witness does: several tests of this binary call it at once.
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("forge-l5fp-jobs2-mysql-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("scratch");
    for file in ["pietto.toml", "main.pietto", "contract.json"] {
        std::fs::copy(format!("{fixture}/{file}"), root.join(file)).expect("copy");
    }
    let query = compile_query(
        &s(root.to_str().expect("UTF-8")),
        &s("main.pietto"),
        &s("query"),
        &s("tagged"),
        &s("mysql"),
        &s("contract.json"),
        &s("preserve"),
        supported(),
    )
    .unwrap_or_else(|_| panic!("the MySQL witness compiles"));
    Value::Object(Instance::CompiledQuery(query))
}

/// tests/test_execution_api_save.py::test_values_rows_save_ordinarily_but_have_no_recovery_coordinates
#[test]
fn test_values_rows_save_ordinarily_but_have_no_recovery_coordinates() {
    use pietto_execution::execution::_access::{MySQLAccess, MySQLDeploymentPremise};
    use pietto_execution::py::Instance;
    let mysql_premise = |verify| {
        Value::Object(Instance::MySQLDeploymentPremise(std::sync::Arc::new(
            MySQLDeploymentPremise {
                schemas: Value::Tuple(vec![s("phase66")]),
                verify: s(verify),
            },
        )))
    };
    let mysql = (
        s("mysql_rows"),
        Value::Object(Instance::MySQLAccess(std::sync::Arc::new(MySQLAccess {
            host: s("127.0.0.1"),
            port: int(3306),
            database: s("phase66"),
            user: s("u"),
            password: s("pw"),
            ca_file: s("/ca.pem"),
            account: s("u"),
            roles: s("NONE"),
        }))),
        mysql_premise("catalog"),
    );
    // Even an unopened workspace must not be inspected before this refusal.
    let query = mysql_values_join();
    let got = save(
        &not_opened('4'),
        &query,
        &op(),
        &mysql.0,
        &mysql.1,
        &mysql_premise("data"),
        &limits(),
        &s("stable"),
        &Value::None,
        &Value::None,
        &Value::None,
        supported(),
    );
    assert_eq!(
        refusal(got.map(|_| ())),
        (
            "PIE-R1002".to_owned(),
            "premise_verify_not_admitted".to_owned()
        )
    );
    refused_without_coordinates(
        &query,
        mysql,
        1,
        "values recovery",
        "recovery_values_not_admitted",
    );
    for case in ["postgres_join", "postgres_only"] {
        let only = case == "postgres_only";
        let body = if only { VALUES_ONLY } else { VALUES_JOIN };
        let query = example_with("query", "tagged", body, |contract| {
            if only {
                sourceless(contract)
            } else {
                contract.to_owned()
            }
        });
        let schemas: &[&str] = if only {
            &["pg_catalog"]
        } else {
            &["fixture", "pg_catalog"]
        };
        refused_without_coordinates(
            &query,
            postgres_request(schemas),
            usize::from(!only),
            "values recovery",
            "recovery_values_not_admitted",
        );
    }
}

/// tests/test_execution_api_save.py::test_capture_uses_verified_budget_and_a_policy_compatible_real_runtime
#[test]
fn test_capture_uses_verified_budget_and_a_policy_compatible_real_runtime() {
    let Some(saved) = super::forge::completed_saved_result("save-real-runtime-budget") else {
        return;
    };
    let rows = (saved.state.counters.iter())
        .find(|(name, _)| name == "rows")
        .map(|(_, n)| *n);
    assert_eq!(
        (
            saved.state.terminal.as_deref(),
            saved.state.settlement.as_str(),
            rows
        ),
        (Some("COMPLETED"), "RELEASED", Some(3))
    );
    saved.workspace.close().expect("close");
}

/// tests/test_execution_api_save.py::test_public_save_runs_the_real_runtime_capture_path
///
/// `_controlled_postgres_source` is the forge seam's controlled owner over a database of this
/// test's own (two fetches); Python's patched `open` only labels the controlled source's
/// qualification, which the forge seam's owner carries itself.
#[test]
fn test_public_save_runs_the_real_runtime_capture_path() {
    use pietto_execution::execution::_access::{PostgresAccess, PostgresDeploymentPremise};
    use pietto_execution::execution::_query::{_query, Template};
    use pietto_execution::execution::_workspace::{create_workspace, operation_result};
    use pietto_execution::py::Instance;
    use pietto_results::_project::project_arrow_result::Value as Row;
    use std::sync::Arc;
    let directory = super::forge::scratch("save-real-runtime-path");
    if !super::forge::qualified(&directory) {
        return;
    }
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let database = format!("l5fp_jobs2_save_path_{}", std::process::id());
    let row = |a: i64, b: i64| Row::Tuple(vec![Row::Int(a.into()), Row::Int(b.into())]);
    pietto_jobs::_project::forge_seam::control(
        &database,
        vec![vec![row(2, 3), row(2, 3)], vec![row(3, 4)]],
    );
    let template = super::forge::small().live();
    let query = Value::Object(Instance::CompiledQuery(
        _query(Template::Live(template), "live", None, None, false, None).expect("_query"),
    ));
    let created = create_workspace(
        &s(directory.join("public-workspace").to_str().expect("UTF-8")),
        &int(pietto_jobs::_project::project_job_workspace::MIN_BUDGET),
    )
    .expect("create_workspace");
    let workspace = Value::Object(Instance::WorkspaceRef(Arc::clone(&created)));
    let access = Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
        host: s("127.0.0.1"),
        port: int(9),
        database: s(&database),
        user: s("u"),
        password: s("pw"),
        sslmode: s("disable"),
        ca_file: Value::None,
    })));
    let premise = Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
        PostgresDeploymentPremise {
            schemas: Value::Tuple(vec![s("public"), s("pg_catalog")]),
            verify: pietto_execution::py::Value::Str("trust".into()),
        },
    )));
    let operation = op();
    let reply = save(
        &workspace,
        &query,
        &operation,
        &s("postgres_rows"),
        &access,
        &premise,
        &limits(),
        &s("stable"),
        &Value::None,
        &Value::None,
        &Value::None,
        // The template's own build records the kit's compatibility.
        super::forge::supported(),
    )
    .expect("save");
    assert_eq!(
        (
            reply.terminal.as_str(),
            reply.settlement.as_deref(),
            reply.cleanup.is_none()
        ),
        ("COMPLETED", Some("RELEASED"), true)
    );
    assert_eq!(reply.failure, None);
    let recorded = operation_result(&workspace, &operation)
        .expect("operation_result")
        .expect("a recorded reply");
    assert_eq!(Some(&recorded.job), reply.job.as_ref());
    super::forge::open_workspace(&created.root, &created.identity)
        .expect("open_workspace")
        .close()
        .expect("close");
}

/// The database of `test_adbc_save_cleanup_is_retained_until_explicit_retry`'s source.
const ADBC_DATABASE: &str = "l5fp_jobs2_adbc_cleanup";

/// The test's `release` event, and the patched `close`'s calls.
static ADBC_RELEASE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ADBC_CLOSES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The test's patched `PostgresADBCExecution`: the real compiled ADBC owner with Python's
/// `open` (the stored output's producer, no connection), `__next__` (one fetch of `(2, 3)`, then
/// EOF) and `close` (the first leaves the remote cleanup unobserved; a later one closes once the
/// test released it, waiting at most 2 s).
struct AdbcPending {
    owner: pietto_exec::_project::project_execution_postgres_adbc::PostgresADBCExecution,
    payloads: Option<pietto_exec::_project::project_execution_reader::ExecutionPayloads>,
    fetched: bool,
    eof: bool,
    pending: bool,
    closed: bool,
}

/// Whose rows the owner of [`adbc_pending`] says that it saw.
fn secured_rows() -> Vec<RowSecurity> {
    let row = |relation: &str, policies_of: Option<&str>, active| RowSecurity {
        relation: ("app".to_owned(), relation.to_owned()),
        role: "app_reader".to_owned(),
        policies_of: policies_of.map(str::to_owned),
        active,
    };
    vec![
        row("orders", Some("app_owner"), false),
        row("mine", None, true),
    ]
}

mod adbc_pending {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    use pietto_exec::_project::project_execution::{
        CompiledOwner, ExecutionFailure, ExecutionFailureBase, ExecutionOutcome, ExecutionRequest,
        RowSecurity, SECOND_RUN,
    };
    use pietto_exec::_project::project_execution_binding_verification::State;
    use pietto_exec::_project::project_execution_postgres::OwnerError;
    use pietto_exec::_project::project_execution_reader::{ExecutionPayloads, bind_stored_output};
    use pietto_exec::_project::project_execution_source::SourceAdmissions;
    use pietto_exec::_project::project_guard_runtime::GuardedExecutionRequest;
    use pietto_exec::_project::project_premise_verification::FailedPremise;
    use pietto_exec::_project::project_public_execution::AttemptOwner;
    use pietto_exec::_project::project_refinement_enumeration::{
        Enumeration, RefinedExecutionRequest,
    };
    use pietto_jobs::_project::project_job_capture::CaptureOwner;
    use pietto_jobs::_project::project_job_workspace::{JobError, JobResult};
    use pietto_results::_project::project_arrow_interop::ManagedBatch;
    use pietto_results::_project::project_arrow_result::{ArrowResultBinding, Value as Row};

    use super::{ADBC_CLOSES, ADBC_RELEASE, AdbcPending};

    impl AdbcPending {
        fn states(&self) -> (&'static str, &'static str, &'static str, &'static str) {
            let opened = self.payloads.is_some();
            let source = match (opened, self.eof) {
                (false, _) => "NOT_STARTED",
                (true, false) => "READING",
                (true, true) => "EOF",
            };
            let transaction = match (opened, self.pending) {
                (false, _) => "NOT_STARTED",
                (true, false) => "OPEN",
                (true, true) => "UNKNOWN",
            };
            let delivery = match (opened, self.eof) {
                (false, _) => "NOT_STARTED",
                (true, false) => "OPEN",
                (true, true) => "COMPLETE",
            };
            let cleanup = match (self.closed, self.pending) {
                (true, _) => "CLOSED",
                (false, true) => "FAILED_REMOTE_UNOBSERVED",
                (false, false) => "NOT_STARTED",
            };
            (source, transaction, delivery, cleanup)
        }
    }

    fn timed_out(phase: &str) -> ExecutionFailure {
        ExecutionFailure::ExecutionFailureBase(Arc::new(ExecutionFailureBase {
            phase: phase.to_owned(),
            kind: "TimeoutError".to_owned(),
            sqlstate: None,
            detail: None,
        }))
    }

    impl AttemptOwner for AdbcPending {
        fn attempt_state(&self) -> (bool, bool, Option<&'static str>) {
            (false, self.payloads.is_some(), None)
        }
        fn failed_premise(&self) -> Option<&FailedPremise> {
            None
        }
    }

    impl CompiledOwner for AdbcPending {
        fn owner_route(&self) -> &'static str {
            "postgres_adbc"
        }
        fn request(&self) -> Arc<ExecutionRequest> {
            self.owner.request.clone()
        }
        fn captured(&self) -> State {
            CompiledOwner::captured(&self.owner)
        }
        fn outcome(&self) -> ExecutionOutcome {
            let (source, transaction, delivery, cleanup) = self.states();
            let payloads = self.payloads.as_ref();
            ExecutionOutcome {
                source: source.to_owned(),
                transaction: transaction.to_owned(),
                delivery: delivery.to_owned(),
                cleanup: cleanup.to_owned(),
                rows: payloads.map_or(0, |p| p.rows),
                batches: payloads.map_or(0, |p| p.batches),
                bytes: payloads.map_or(0, |p| p.bytes),
                primary: self.pending.then(|| timed_out("cleanup")),
                cleanup_failures: (self.pending.then(|| timed_out("control_join")))
                    .into_iter()
                    .collect(),
                notes: vec![SECOND_RUN],
                ..self.owner.outcome()
            }
        }
        /// `_qualification = "CONTROLLED"` at `open`.
        fn qualified(&self) -> bool {
            self.payloads.is_some()
        }
        fn row_security(&self) -> Vec<RowSecurity> {
            super::secured_rows()
        }
        /// `context = ("CONTROLLED",)` at `open`.
        fn context_open(&self) -> bool {
            self.payloads.is_some()
        }
        fn guard_states(&self) -> Option<Vec<String>> {
            None
        }
        fn closed(&self) -> bool {
            self.closed
        }
        fn transaction(&self) -> String {
            self.states().1.to_owned()
        }
        fn guarded_request(&self) -> Option<Arc<GuardedExecutionRequest>> {
            CompiledOwner::guarded_request(&self.owner)
        }
        fn refined_request(&self) -> Option<Arc<RefinedExecutionRequest>> {
            CompiledOwner::refined_request(&self.owner)
        }
        fn source_admissions(&self) -> Option<Arc<SourceAdmissions>> {
            CompiledOwner::source_admissions(&self.owner)
        }
    }

    impl CaptureOwner for AdbcPending {
        fn attempt_owner(&self) -> Option<&dyn AttemptOwner> {
            Some(self)
        }
        fn payloads(&self) -> Option<(i64, i64, Arc<ArrowResultBinding>)> {
            (self.payloads.as_ref()).map(|p| (p.rows, p.batches, Arc::clone(&p.binding)))
        }
        fn next_batch(&mut self) -> JobResult<Option<ManagedBatch>> {
            if self.payloads.is_none() {
                self.open()?;
            }
            if self.fetched {
                self.eof = true;
                return Ok(None);
            }
            self.fetched = true;
            let row = Row::Tuple(vec![Row::Int(2.into()), Row::Int(3.into())]);
            let payloads = self.payloads.as_mut().expect("opened");
            Ok(Some(payloads.accept(&[row]).map_err(OwnerError::from)?))
        }
        fn enumeration(&self) -> Option<Arc<Enumeration>> {
            None
        }
        fn open(&mut self) -> JobResult<()> {
            if self.payloads.is_some() || self.closed {
                return Err(JobError::store("FORGE_SOURCE_REUSE"));
            }
            let request = &self.owner.request;
            let output =
                (request.output.as_ref()).ok_or_else(|| JobError::store("FORGE_OUTPUT"))?;
            let producer = bind_stored_output(output, &request.route).map_err(OwnerError::from)?;
            self.payloads = Some(
                ExecutionPayloads::new(request, None, Some(producer)).map_err(OwnerError::from)?,
            );
            Ok(())
        }
        fn close(&mut self) {
            ADBC_CLOSES.fetch_add(1, Ordering::SeqCst);
            if self.closed {
                return;
            }
            if !self.pending {
                self.pending = true;
                return;
            }
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while !ADBC_RELEASE.load(Ordering::SeqCst) {
                if std::time::Instant::now() > deadline {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            self.closed = true;
        }
    }
}

/// tests/test_execution_api_save.py::test_adbc_save_cleanup_is_retained_until_explicit_retry
///
/// Python patches `runtime._owner` (asserting the ADBC owner and its private deployment) and
/// the owner's `open`, `__next__` and `close`; here the forge seam `ADBC_OWNER` hands the
/// runtime's real compiled ADBC owner to `AdbcPending` (only for this test's database). Rust
/// needs no ADBC driver for it: nothing connects.
#[test]
fn test_adbc_save_cleanup_is_retained_until_explicit_retry() {
    use pietto_execution::execution::_access::{PostgresAccess, PostgresDeploymentPremise};
    use pietto_execution::execution::_inspection::inspect_job;
    use pietto_execution::execution::_query::{_query, Template};
    use pietto_execution::execution::_workspace::create_workspace;
    use pietto_execution::py::Instance;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    let directory = super::forge::scratch("save-adbc-cleanup");
    if !super::forge::qualified(&directory) {
        return;
    }
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    // Python's `importorskip("adbc_driver_postgresql")`: the shell finds an installed driver;
    // the patched owner never loads it.
    let _ =
        pietto_exec::_project::project_execution_postgres_adbc_native::DRIVER_LIBRARY.set(|| {
            Ok(std::path::PathBuf::from(
                "/not-loaded/libadbc_driver_postgresql.so",
            ))
        });
    let _ = pietto_jobs::_project::project_job_runtime::ADBC_OWNER.set(|owner| {
        let ours = matches!(&owner.request.access,
            pietto_exec::py::PostgresAccessOrMySQLAccess::PostgresAccess(access)
                if access.database == ADBC_DATABASE);
        if !ours {
            return Rc::new(RefCell::new(owner));
        }
        assert!(owner.request.postgres_adbc_deployment.is_some());
        Rc::new(RefCell::new(AdbcPending {
            owner,
            payloads: None,
            fetched: false,
            eof: false,
            pending: false,
            closed: false,
        }))
    });
    let template = super::forge::small().live();
    let query = Value::Object(Instance::CompiledQuery(
        _query(Template::Live(template), "live", None, None, false, None).expect("_query"),
    ));
    let created = create_workspace(
        &s(directory.join("workspace").to_str().expect("UTF-8")),
        &int(pietto_jobs::_project::project_job_workspace::MIN_BUDGET),
    )
    .expect("create_workspace");
    let workspace = Value::Object(Instance::WorkspaceRef(Arc::clone(&created)));
    let access = Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
        host: s("127.0.0.1"),
        port: int(9),
        database: s(ADBC_DATABASE),
        user: s("u"),
        password: s("pw"),
        sslmode: s("disable"),
        ca_file: Value::None,
    })));
    let premise = Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
        PostgresDeploymentPremise {
            schemas: Value::Tuple(vec![s("public"), s("pg_catalog")]),
            verify: pietto_execution::py::Value::Str("trust".into()),
        },
    )));
    let operation = op();
    let call = || {
        save(
            &workspace,
            &query,
            &operation,
            &s("postgres_adbc"),
            &access,
            &premise,
            &limits(),
            &s("stable"),
            &Value::None,
            &Value::None,
            &Value::None,
            super::forge::supported(),
        )
        .expect("save")
    };
    let reply = call();
    assert_eq!(reply.terminal, "FAILED_REMOTE_UNOBSERVED");
    let failure = reply.failure.clone().expect("a failure");
    assert_eq!(
        (
            failure.code.as_str(),
            failure.phase.as_deref(),
            failure.cause.as_deref()
        ),
        ("PIE-R5001", Some("control_join"), Some("TimeoutError"))
    );
    let cleanup = reply.cleanup.as_ref().expect("a cleanup handle");
    assert!(!cleanup.closed());
    ADBC_RELEASE.store(true, Ordering::SeqCst);
    cleanup.close().expect("cleanup close");
    assert!(cleanup.closed());
    assert_eq!(ADBC_CLOSES.load(Ordering::SeqCst), 2);
    let again = call();
    assert_eq!(again.terminal, "REPLY_LOST_OR_PARTIAL");
    assert_eq!(again.failure, Some(failure));
    let job = reply.job.as_deref().expect("a job");
    let opened = super::forge::open_workspace(&created.root, &created.identity).expect("open");
    let record =
        pietto_jobs::_project::project_job_store::job_record(&opened, job).expect("job_record");
    opened.close().expect("close");
    let attempt = &record.attempts[0];
    assert_eq!(attempt.terminal.as_deref(), Some("OUTCOME"));
    let outcome = attempt.outcome.as_ref().expect("an outcome");
    let transaction = (outcome.iter())
        .find(|(key, _)| key.as_str() == Some("transaction"))
        .map(|(_, value)| value.clone());
    assert_eq!(transaction, Some(super::forge::str_json("UNKNOWN")));
    // The end of the attempt keeps the notes of its outcome.
    let observed = inspect_job(&workspace, &s(job)).expect("inspect_job");
    assert_eq!(
        observed.generations[0].notes,
        ["second_run_with_big_tables"]
    );
    assert_eq!(observed.generations[0].row_security, secured_rows());
}

/// tests/test_execution_api_save.py::test_saved_operations_report_a_query_too_deep_to_prepare
///
/// Python makes `bind_values` (save, save_recoverable, relay_live) or
/// `prepare_live_refinement` (save_recoverable) raise `RecursionError`. A Rust stack has no
/// recursion limit to exhaust and those calls have no seam, so (INDEX §4, stub; as l5fp-exec1's
/// `test_a_query_too_deep_to_become_a_template_is_not_executable`) the forged `RecursionError`
/// goes to each step's consumer: `_checked_request`'s preparation mapping
/// (`request_failure(.., preparing=true)`) and `_r2::_request`; the sources show the steps run
/// inside them, and the entries call `_checked_request` before any workspace opens.
#[test]
fn test_saved_operations_report_a_query_too_deep_to_prepare() {
    use pietto_execution::execution::_errors::{Raised, failure, request_failure};
    use pietto_execution::execution::_r2::_request;
    use pietto_plan::_project::project_sql_plan::Raised as PlanRaised;
    let exhausted = PlanRaised::new("RecursionError", "");
    let expected = failure("PIE-R1004", None, None, None, Some("RecursionError"));
    assert_eq!(expected.category, "QUERY_NOT_EXECUTABLE");
    // bind_values: `_checked_request` maps what its preparation raises so.
    assert_eq!(request_failure(&Raised::from(&exhausted), true), expected);
    // prepare_live_refinement: save_recoverable's `_request`.
    let refused = _request(|| Err::<(), _>(PlanRaised::new("RecursionError", "")));
    assert_eq!(*refused.expect_err("refused").failure, expected);
    let flat = |text: &str| text.split_whitespace().collect::<String>();
    let body = |source: &str, name: &str| {
        let start = source.find(&format!("pub fn {name}(")).expect(name);
        let end = (source[start + 1..].find("\npub fn ")).map_or(source.len(), |n| start + 1 + n);
        flat(&source[start..end])
    };
    let saved = include_str!("../../src/execution/_saved.rs");
    let checked = body(saved, "_checked_request");
    let closure = checked
        .find("letchecked=||")
        .expect("the preparation closure");
    let bind = checked.find("_bind(template").expect("bind_values");
    let mapped = checked
        .find("Err(error)=>Err(RequestRejected::new(request_failure(&Raised::from(&error),true,)))")
        .expect("the preparing mapping");
    assert!(closure < bind && bind < mapped);
    let recoverable = body(
        include_str!("../../src/execution/_r2.rs"),
        "save_recoverable",
    );
    assert!(recoverable.contains("_request(||{prepare_live_refinement("));
    for (source, name) in [
        (saved, "save"),
        (
            include_str!("../../src/execution/_r2.rs"),
            "save_recoverable",
        ),
        (include_str!("../../src/execution/_relay.rs"), "relay_live"),
    ] {
        let entry = body(source, name);
        let request = entry.find("_checked_request(").expect(name);
        assert!(
            entry
                .find("open_workspace")
                .is_none_or(|opened| request < opened),
            "{name}"
        );
    }
}

/// PC2.02: a package root's query (`compile_query` flags a schema-4 root's, `compile_oracle`)
/// reaches no saved route. save, save_recoverable, relay_live and recover refuse it PIE-R1004
/// `PACKAGE_ROOT_ENTRY` after the earlier argument errors and before binding, so before any
/// workspace opens (ruling Q2 (a)): no operation, job or generation is stored. The unflagged
/// query, the schema-2 case, still reaches the later stages. MySQL needs no database: its
/// socket-host profile still comes first.
#[test]
fn a_package_root_query_reaches_no_saved_route() {
    use pietto_execution::execution::_access::{MySQLAccess, MySQLDeploymentPremise};
    use pietto_execution::execution::_query::{_query, export_bundle};
    use pietto_execution::execution::_r2::recover;
    use pietto_execution::py::Instance;
    use std::sync::Arc;
    let workspace = not_opened('5');
    // The same template and facts, flagged as compile_query flags a package root's.
    let flag = |query: &Value| {
        let Value::Object(Instance::CompiledQuery(twin)) = query else {
            unreachable!("a compiled query")
        };
        Value::Object(Instance::CompiledQuery(
            _query(
                twin._template.clone(),
                &twin._origin,
                twin._emission.clone(),
                twin._main_emits,
                true,
                twin._inputs.clone(),
            )
            .expect("_query"),
        ))
    };
    let flagged = flag(since());
    let bundle = export_bundle(since()).expect("bundle");
    let recovering = |query: &Value, purpose: &str, parameters: &Value| {
        recover(
            &workspace,
            &s(&format!("job-{}", "5".repeat(32))),
            &s(&format!("gen-{}", "6".repeat(32))),
            &Value::None,
            query,
            &Value::Tuple(vec![]),
            &op(),
            &s("postgres_rows"),
            &access(None),
            &premise(),
            &limits(),
            &s(&bundle.pin),
            &s(&bundle.producer),
            &s(&bundle.compatibility),
            &s(purpose),
            &int(1),
            &s("stable"),
            &Value::None,
            parameters,
            supported(),
        )
        .map(|_| ())
    };
    let entries = |query: &Value, parameters: &Value| {
        (OPERATIONS.iter())
            .map(|operation| {
                generation(
                    operation,
                    query,
                    &workspace,
                    "postgres_rows",
                    &access(None),
                    parameters,
                )
            })
            .chain([recovering(query, "audit", parameters)])
            .collect::<Vec<_>>()
    };
    for result in entries(since(), &valid()) {
        passes_the_request_checks(result);
    }
    let package = (
        "PIE-R1004".to_owned(),
        "package_root_query_not_admitted".to_owned(),
    );
    // Parameters that do not bind (the twin's BINDING_PARAMETERS) are checked after it.
    for parameters in [valid(), Value::None, dict(&[("low", int(5))])] {
        for result in entries(&flagged, &parameters) {
            assert_eq!(refusal(result), package, "{parameters:?}");
        }
    }
    let list = Value::Other {
        type_name: "list".to_owned(),
        repr: "[('low', 5)]".to_owned(),
    };
    for result in entries(&flagged, &list) {
        assert_eq!(
            refusal(result),
            (
                "PIE-R1002".to_owned(),
                "parameters_type_mismatch".to_owned()
            )
        );
    }
    assert_eq!(
        refusal(recovering(&flagged, "", &valid())),
        ("PIE-R1002".to_owned(), "purpose_not_admitted".to_owned())
    );
    let mysql = mysql_values_join();
    let saving = |query: &Value, host: &str| {
        let access = Value::Object(Instance::MySQLAccess(Arc::new(MySQLAccess {
            host: s(host),
            port: int(3306),
            database: s("phase66"),
            user: s("u"),
            password: s("pw"),
            ca_file: s("/ca.pem"),
            account: s("u"),
            roles: s("NONE"),
        })));
        let premise = Value::Object(Instance::MySQLDeploymentPremise(Arc::new(
            MySQLDeploymentPremise {
                schemas: Value::Tuple(vec![s("phase66")]),
                verify: pietto_execution::py::Value::Str("trust".into()),
            },
        )));
        save(
            &workspace,
            query,
            &op(),
            &s("mysql_rows"),
            &access,
            &premise,
            &limits(),
            &s("stable"),
            &Value::None,
            &Value::None,
            &Value::None,
            supported(),
        )
        .map(|_| ())
    };
    reaches_workspace(saving(&mysql, "127.0.0.1"));
    assert_eq!(refusal(saving(&flag(&mysql), "127.0.0.1")), package);
    assert_eq!(
        refusal(saving(&flag(&mysql), "/run/mysqld/mysqld.sock")),
        (
            "PIE-R1002".to_owned(),
            "access_profile_not_admitted".to_owned()
        )
    );
}

/// What `execute()` raises for `query` over `access`.
pub(super) fn raised_by_execute(query: &Value, access: &Value) -> Failure {
    let handle = execute(
        query,
        &s("postgres_rows"),
        access,
        &premise(),
        &limits(),
        &s("stable"),
        &Value::None,
        &Value::None,
        &Value::None,
        supported(),
    )
    .unwrap_or_else(|refused| panic!("refused: {:?}", refused.failure));
    match handle.__enter__() {
        Err(ExecutionError::AttemptFailed(failed)) => (*failed.failure).clone(),
        Err(other) => panic!("not an AttemptFailed: {:?}", other.failure()),
        Ok(_) => panic!("the attempt opened"),
    }
}

const PASSWORD: &str = "pw-5b20c7-never-shown";

/// Access to a port of this host that nothing listens on.
pub(super) fn unreachable_access() -> Value {
    use pietto_execution::execution::_access::PostgresAccess;
    use pietto_execution::py::Instance;
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
    let port = listener.local_addr().expect("address").port();
    Value::Object(Instance::PostgresAccess(std::sync::Arc::new(
        PostgresAccess {
            host: s("127.0.0.1"),
            port: int(port.into()),
            database: s("app"),
            user: s("reader"),
            password: s(PASSWORD),
            sslmode: s("disable"),
            ca_file: Value::None,
        },
    )))
}

/// A run that fails says in its reply what `execute()` raises for the same cause. The same call
/// says it again from the workspace, which every call opens anew as a later process does; a v7
/// workspace has no record of it. A record that Pietto did not write is refused, not shown.
#[test]
fn a_failed_run_says_what_execute_raises() {
    use super::jobs::_project::project_job_workspace as w;
    let directory = super::forge::scratch("save-reason");
    if !super::forge::qualified(&directory) {
        return;
    }
    let (query, access) = (query(), unreachable_access());
    let expected = raised_by_execute(query, &access);
    assert_eq!(expected.code, "PIE-R2004");
    assert_eq!(expected.cause.as_deref(), Some("OperationalError"));
    for (format, recorded) in [(w::FORMAT_V8, true), (w::FORMAT_V7, false)] {
        let created =
            super::forge::create_workspace(&directory.join(format), w::MIN_BUDGET, format)
                .expect("create_workspace");
        created.close().expect("close");
        let workspace = super::reference(&created);
        let sources = declarations(query).expect("a live query");
        for recoverable in [false, true] {
            let operation = op();
            let call = || {
                let route = s("postgres_rows");
                let (premise, limits, isolation) = (premise(), limits(), s("stable"));
                if recoverable {
                    save_recoverable(
                        &workspace,
                        query,
                        &sources,
                        &operation,
                        &route,
                        &access,
                        &premise,
                        &limits,
                        &isolation,
                        &Value::None,
                        &Value::None,
                        &Value::None,
                        supported(),
                    )
                } else {
                    save(
                        &workspace,
                        query,
                        &operation,
                        &route,
                        &access,
                        &premise,
                        &limits,
                        &isolation,
                        &Value::None,
                        &Value::None,
                        &Value::None,
                        supported(),
                    )
                }
            };
            let reply = call().expect("a reply");
            assert_eq!(reply.terminal, "FAILED");
            assert_eq!(reply.failure.as_ref(), Some(&expected));
            assert!(!format!("{reply:?}").contains(PASSWORD));
            let again = call().expect("a reply");
            assert_eq!(again.terminal, "REPLY_LOST_OR_PARTIAL");
            assert_eq!(again.failure, recorded.then(|| expected.clone()));
            if !recorded {
                continue;
            }
            let path = format!("{}/{}", created.root, w::DATABASE);
            let held =
                pietto_drivers::in_process::admit(std::path::Path::new(&path)).expect("admit");
            let store = rusqlite::Connection::open(&path).expect("connect");
            let written = store
                .execute(
                    "UPDATE attempt_failure SET failure = ? WHERE operation = ?",
                    rusqlite::params![
                        r#"["PIE-R2004","row_7_holds_a_secret",null,null,null,null,null]"#,
                        operation.text()
                    ],
                )
                .expect("write");
            assert_eq!(written, 1);
            drop(store);
            drop(held);
            let refused = call().expect_err("a refusal").failure;
            assert_eq!(refused.code, "PIE-R1009");
            assert_eq!(refused.detail.as_deref(), Some("internal_attempt_failure"));
            assert!(!format!("{refused:?}").contains("secret"));
        }
    }
}

/// A further run of a job reaches the source, whichever kind of run registered the job.
#[test]
fn a_further_run_of_a_job_says_what_execute_raises() {
    use super::jobs::_project::project_job_workspace as w;
    let directory = super::forge::scratch("save-job");
    if !super::forge::qualified(&directory) {
        return;
    }
    let (query, access) = (query(), unreachable_access());
    let expected = raised_by_execute(query, &access);
    let created = super::forge::create_workspace(&directory.join("w"), w::MIN_BUDGET, w::FORMAT_V8)
        .expect("create_workspace");
    created.close().expect("close");
    let workspace = super::reference(&created);
    let sources = declarations(query).expect("a live query");
    let run = |recoverable, job: &Value| {
        let (operation, route) = (op(), s("postgres_rows"));
        let (premise, limits, isolation) = (premise(), limits(), s("stable"));
        let (values, parameters) = (Value::None, Value::None);
        let reply = if recoverable {
            save_recoverable(
                &workspace,
                query,
                &sources,
                &operation,
                &route,
                &access,
                &premise,
                &limits,
                &isolation,
                &values,
                job,
                &parameters,
                supported(),
            )
        } else {
            save(
                &workspace,
                query,
                &operation,
                &route,
                &access,
                &premise,
                &limits,
                &isolation,
                &values,
                job,
                &parameters,
                supported(),
            )
        };
        let reply = reply.expect("a reply");
        assert_eq!(reply.failure.as_ref(), Some(&expected), "{recoverable}");
        reply.job.clone().expect("a job")
    };
    for first in [false, true] {
        let job = run(first, &Value::None);
        for next in [false, true] {
            assert_eq!(run(next, &s(&job)), job);
        }
    }
}

/// One save stores at most half of what a small budget has beyond 4 MiB. It keeps the blocks before
/// and names the limit. A saved read joins blocks to at most 8 MiB: past that it says so, and the
/// same reader goes on with fewer rows.
#[test]
fn the_size_limits_of_a_save_and_of_a_saved_read_have_words() {
    use super::test_execution_api_live_relay::{access_to, control};
    use pietto_execution::execution::_inspection::inspect_job;
    use pietto_execution::execution::_query::export_bundle;
    use pietto_execution::execution::_saved_read::{new_consumer_identity, open_saved_read};
    use pietto_execution::execution::_workspace::create_workspace;
    use pietto_execution::py::{Instance, SavedBatchOrSavedReadEnd};
    let directory = super::forge::scratch("save-size");
    if !super::forge::qualified(&directory) {
        return;
    }
    let query = example_with("table", "active_items", "", |contract| {
        contract.replace("\"max_characters\": 64", "\"max_characters\": 4000")
    });
    let database = format!("l5fp_jobs2_save_size_{}", std::process::id());
    let label = "x".repeat(4000);
    let block = vec![(2, label.as_str()); 250];
    control(&database, &[&block[..]; 9]);
    let saved = |name: &str, mib: i64| {
        let root = directory.join(name);
        let root = s(root.to_str().expect("UTF-8"));
        let created = create_workspace(&root, &int(mib << 20)).expect("create_workspace");
        let workspace = Value::Object(Instance::WorkspaceRef(created));
        let reply = save(
            &workspace,
            &query,
            &op(),
            &s("postgres_rows"),
            &access_to(&database),
            &premise(),
            &limits(),
            &s("stable"),
            &Value::None,
            &Value::None,
            &Value::None,
            supported(),
        )
        .expect("a reply");
        let job = reply.job.clone().expect("a job");
        let observed = inspect_job(&workspace, &s(&job)).expect("inspect_job");
        (workspace, job, reply, observed.generations[0].clone())
    };
    let (_, _, reply, generation) = saved("small", 8);
    assert_eq!(
        (reply.terminal.as_str(), generation.frontier),
        ("FAILED", 500)
    );
    let failure = reply.failure.as_ref().expect("a failure");
    assert_eq!(
        (failure.code.as_str(), failure.detail.as_deref()),
        ("PIE-R1009", Some("saved_size_limit_exceeded"))
    );
    let (workspace, job, reply, generation) = saved("large", 64);
    assert_eq!(
        (reply.terminal.as_str(), generation.frontier),
        ("COMPLETED", 2250)
    );
    let bundle = export_bundle(&query).expect("export_bundle");
    let reader = open_saved_read(
        &workspace,
        &s(&job),
        &s(&generation.identity),
        &s(generation.checkpoint.as_deref().expect("a checkpoint")),
        &s(&new_consumer_identity()),
        &op(),
        &op(),
        &s(&bundle.pin),
        &s(&bundle.producer),
        &s(&bundle.compatibility),
        &Value::Tuple(vec![]),
        &s("complete_capture"),
        &int(generation.frontier),
        &s("size"),
        &s("postgres_rows"),
        &int(4096),
        &int(60),
        &Value::None,
        supported(),
    )
    .expect("open_saved_read");
    assert_eq!(
        refusal(reader.next(&int(2250), &op()).map(|_| ())),
        ("PIE-R1009".to_owned(), "batch_limit_exceeded".to_owned())
    );
    let SavedBatchOrSavedReadEnd::SavedBatch(batch) = reader.next(&int(2000), &op()).expect("next")
    else {
        panic!("rows are left")
    };
    assert_eq!((batch.start, batch.stop), (0, 2000));
    reader.close().expect("close");
}

/// A save into a workspace without room for a run says so at once, and does not reach its source.
#[test]
fn a_save_into_a_full_workspace_says_so_at_once() {
    use super::jobs::_project::project_job_workspace as w;
    let directory = super::forge::scratch("save-full");
    if !super::forge::qualified(&directory) {
        return;
    }
    let created = super::forge::create_workspace(&directory.join("w"), w::MIN_BUDGET, w::FORMAT_V8)
        .expect("create_workspace");
    created.close().expect("close");
    let workspace = super::reference(&created);
    // Free pages of the database: the budget counts its file.
    let path = std::path::Path::new(&created.root).join(w::DATABASE);
    let held = pietto_drivers::in_process::admit(&path).expect("admit");
    let other = rusqlite::Connection::open(&path).expect("connect");
    let filler = (w::MIN_BUDGET - w::CONTROL_RESERVE) * 3 / 4;
    let fill = format!(
        "CREATE TABLE filler (bytes); INSERT INTO filler VALUES (zeroblob({filler})); DROP TABLE filler"
    );
    other.execute_batch(&fill).expect("filler");
    drop((other, held));
    let start = std::time::Instant::now();
    let reply = save(
        &workspace,
        query(),
        &op(),
        &s("postgres_rows"),
        &unreachable_access(),
        &premise(),
        &limits(),
        &s("stable"),
        &Value::None,
        &Value::None,
        &Value::None,
        supported(),
    )
    .expect("a reply");
    assert!(start.elapsed().as_secs() < 15, "it waited for its deadline");
    assert_eq!(reply.terminal, "REFUSED");
    let failure = reply.failure.as_ref().expect("a failure");
    assert_eq!(
        (failure.code.as_str(), failure.detail.as_deref()),
        ("PIE-R1009", Some("workspace_budget_limit_exceeded"))
    );
}

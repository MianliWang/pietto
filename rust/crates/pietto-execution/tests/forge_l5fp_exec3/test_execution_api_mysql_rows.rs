//! `tests/test_execution_api_mysql_rows.py` (base `c32efdd`): public MySQL rows route checks that
//! need no MySQL service. Python forges a MySQL `CompiledQuery` from the documented PostgreSQL
//! example (`object.__new__` + `_dialect = "mysql"`); here the same copy with `_dialect` changed.
//! Python's stand-ins for `prepare_mysql_attempt` (a raise, or `pytest.fail`) become the real
//! owner: each refusal below comes before any socket, so no stand-in is needed.

use std::sync::Arc;

use pietto_execution::execution::_access::{ExecutionLimits, MySQLAccess, MySQLDeploymentPremise};
use pietto_execution::execution::_errors::failure;
use pietto_execution::execution::_handle::{_end, execute};
use pietto_execution::py::{Instance, Value};

use super::{CHILD, child, compile, int, object, project, refusal, s, supported};

const PASSWORD: &str = "pw-mysql-never-shown";

fn pins() {
    // The oracle had every pinned extra installed: the shell's answer is "met".
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
}

fn access(host: Value) -> Value {
    object(Instance::MySQLAccess(Arc::new(MySQLAccess {
        host,
        port: int(3306),
        database: s("app"),
        user: s("reader"),
        password: s(PASSWORD),
        ca_file: s("/ca.pem"),
        account: s("reader"),
        roles: s("NONE"),
    })))
}

fn premise() -> Value {
    premise_of("fixture")
}

fn premise_of(schema: &str) -> Value {
    object(Instance::MySQLDeploymentPremise(Arc::new(
        MySQLDeploymentPremise {
            schemas: Value::Tuple(vec![s(schema)]),
            verify: pietto_execution::py::Value::Str("trust".into()),
        },
    )))
}

/// The `query` fixture: the documented example compiled for PostgreSQL, relabelled MySQL.
fn query() -> Value {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/postgres-project"
    );
    as_mysql(&compile(
        std::path::Path::new(root),
        "table",
        "active_items",
        "postgres",
    ))
}

/// `object.__new__(CompiledQuery)`, every slot copied, then `_dialect = "mysql"`.
pub(super) fn as_mysql(postgres: &pietto_execution::execution::_query::CompiledQuery) -> Value {
    let p = postgres;
    let mysql = pietto_execution::execution::_query::CompiledQuery {
        _template: p._template.clone(),
        _origin: p._origin.clone(),
        _emission: p._emission.clone(),
        _main_emits: p._main_emits,
        _module: p._module.clone(),
        _kind: p._kind.clone(),
        _name: p._name.clone(),
        _dialect: "mysql".to_owned(),
        _release: p._release.clone(),
        _literal_policy: p._literal_policy.clone(),
        _slots: p._slots.clone(),
        _parameters: p._parameters.clone(),
        _package_root: p._package_root,
        _inputs: None,
        _bundled: Default::default(),
        _bundle: Default::default(),
    };
    object(Instance::CompiledQuery(Arc::new(mysql)))
}

fn run(query: &Value, access: &Value, parameters: &Value) -> (String, Option<String>) {
    run_in("fixture", query, access, parameters)
}

fn run_in(
    schema: &str,
    query: &Value,
    access: &Value,
    parameters: &Value,
) -> (String, Option<String>) {
    pins();
    let (code, detail, _) = refusal(execute(
        query,
        &s("mysql_rows"),
        access,
        &premise_of(schema),
        &object(Instance::ExecutionLimits(Arc::new(
            ExecutionLimits::default(),
        ))),
        &s("stable"),
        &Value::None,
        parameters,
        &Value::None,
        &supported(),
    ));
    (code, detail)
}

/// tests/test_execution_api_mysql_rows.py::test_mysql_host_forms_are_refused_before_the_bridge
#[test]
fn test_mysql_host_forms_are_refused_before_the_bridge() {
    let query = query();
    for host in ["/run/mysql", "@mysql", "one,two"] {
        assert_eq!(
            run(&query, &access(s(host)), &Value::None),
            (
                "PIE-R1002".to_owned(),
                Some("access_profile_not_admitted".to_owned())
            ),
            "{host}"
        );
    }
}

/// tests/test_execution_api_mysql_rows.py::test_mysql_non_string_host_reaches_private_access_validation
///
/// Python's stand-in owner raises `EXECUTION_ACCESS` for the relabelled PostgreSQL query; the
/// real owner refuses that query's target first (`EXECUTION_TARGET`), so the real MySQL query of
/// `mysql/parameters` (valid parameters) carries the host to the private access validation.
#[test]
fn test_mysql_non_string_host_reaches_private_access_validation() {
    let root = project("mysql/parameters");
    let query = object(Instance::CompiledQuery(compile(
        &root, "query", "result", "mysql",
    )));
    let parameters = Value::Dict(vec![(s("low"), int(1)), (s("label"), s("x"))]);
    let list = Value::Other {
        type_name: "list".to_owned(),
        repr: "['mysql']".to_owned(),
    };
    for host in [
        Value::None,
        int(3306),
        Value::Bytes(b"mysql".to_vec()),
        list,
    ] {
        assert_eq!(
            run_in("phase66", &query, &access(host.clone()), &parameters),
            (
                "PIE-R1002".to_owned(),
                Some("access_not_admitted".to_owned())
            ),
            "{host:?}"
        );
    }
}

/// tests/test_execution_api_mysql_rows.py::test_mysql_ambient_refusal_uses_the_existing_public_code
///
/// Python's stand-in owner raises `EXECUTION_AMBIENT_CONNECTION_PROFILE`; here a real ambient
/// TLS input (`SSLKEYLOGFILE`, in a child process) makes the real owner raise it.
#[test]
fn test_mysql_ambient_refusal_uses_the_existing_public_code() {
    const PATH: &str =
        "test_execution_api_mysql_rows::test_mysql_ambient_refusal_uses_the_existing_public_code";
    if std::env::var_os(CHILD).is_none() {
        let output = child(PATH, "ambient", &[("SSLKEYLOGFILE", "/dev/null")]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        return;
    }
    assert_eq!(
        run(&query(), &access(s("mysql.example.test")), &Value::None),
        (
            "PIE-R2003".to_owned(),
            Some("ambient_connection_profile_conflict".to_owned())
        )
    );
}

/// tests/test_execution_api_mysql_rows.py::test_mysql_ambient_refusal_precedes_private_owner_import
///
/// The ambient check is the owner's first step: with an ambient TLS input set (child process),
/// `prepare_mysql_attempt` raises it before it reads its template, access or options.
#[test]
fn test_mysql_ambient_refusal_precedes_private_owner_import() {
    use pietto_exec::_project::project_execution as ex;
    use pietto_execution::execution::_query::Template;
    const PATH: &str =
        "test_execution_api_mysql_rows::test_mysql_ambient_refusal_precedes_private_owner_import";
    if std::env::var_os(CHILD).is_none() {
        let output = child(PATH, "ambient", &[("SSLKEYLOGFILE", "/dev/null")]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        return;
    }
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/postgres-project"
    );
    let compiled = compile(
        std::path::Path::new(root),
        "table",
        "active_items",
        "postgres",
    );
    let Template::Live(template) = &compiled._template else {
        panic!("a live template")
    };
    let private = Arc::new(ex::MySQLAccess {
        host: String::new(),
        port: 0,
        database: String::new(),
        user: String::new(),
        password: String::new(),
        ca_file: String::new(),
        account: String::new(),
        roles: String::new(),
        verify_identity: true,
        loopback_tls_exception: false,
        transaction_observation: String::new(),
    });
    let Err(error) = pietto_exec::_project::project_public_execution::prepare_mysql_attempt(
        template,
        private,
        vec!["fixture".to_owned()],
        pietto_exec::_project::project_execution::Verify::Trust,
        Arc::new(ex::ExecutionLimits::default()),
        "stable",
        None,
        None,
        &supported(),
    ) else {
        panic!("prepared")
    };
    assert!(
        format!("{error:?}").contains("EXECUTION_AMBIENT_CONNECTION_PROFILE"),
        "{error:?}"
    );
}

/// Merely relabelling a PostgreSQL template does not prove a MySQL VALUES plan.
#[test]
fn test_mysql_refuses_a_relabelled_postgres_values_query_before_connect() {
    pins();
    let root = project("mysql/zero_source");
    let query = as_mysql(&compile(&root, "query", "seeded", "postgres"));
    let (code, detail, rejected) = refusal(execute(
        &query,
        &s("mysql_rows"),
        &access(s("mysql.example.test")),
        &premise(),
        &object(Instance::ExecutionLimits(Arc::new(
            ExecutionLimits::default(),
        ))),
        &s("stable"),
        &Value::None,
        &Value::None,
        &Value::None,
        &supported(),
    ));
    assert_eq!(
        (code.as_str(), detail.as_deref()),
        ("PIE-R1003", Some("physical_source_missing"))
    );
    assert!(rejected.attempt.is_none());
}

/// tests/test_execution_api_mysql_rows.py::test_mysql_route_refuses_each_parameter_input_before_the_owner
///
/// Python's forbid (`MySQLExecution.__init__` raises): each refusal is the public binding's,
/// raised by `execute` before `prepare_mysql_attempt` builds the owner.
#[test]
fn test_mysql_route_refuses_each_parameter_input_before_the_owner() {
    let root = project("mysql/parameters");
    let compiled = compile(&root, "query", "result", "mysql");
    assert_eq!(compiled._dialect, "mysql");
    let query = object(Instance::CompiledQuery(compiled));
    let dict = |items: Vec<(Value, Value)>| Value::Dict(items);
    let (low, label) = (s("low"), s("label"));
    for (parameters, code, detail) in [
        (Value::None, "PIE-R1006", "parameter_names_mismatch"),
        (
            dict(vec![(low.clone(), int(1))]),
            "PIE-R1006",
            "parameter_names_mismatch",
        ),
        (
            dict(vec![
                (low.clone(), Value::Bool(true)),
                (label.clone(), Value::None),
            ]),
            "PIE-R1006",
            "parameter_value_mismatch:0:Int",
        ),
        (
            dict(vec![
                (low.clone(), Value::None),
                (label.clone(), Value::None),
            ]),
            "PIE-R1006",
            "parameter_value_mismatch:0:Int",
        ),
        (
            dict(vec![(low.clone(), int(1)), (label.clone(), int(1))]),
            "PIE-R1006",
            "parameter_value_mismatch:1:Text",
        ),
        (
            dict(vec![
                (low.clone(), int(i64::MAX)),
                (label.clone(), Value::None),
            ]),
            "PIE-R1004",
            "slot_value_out_of_range",
        ),
        (
            dict(vec![(int(1), int(1)), (label.clone(), Value::None)]),
            "PIE-R1002",
            "parameters_type_mismatch",
        ),
    ] {
        assert_eq!(
            run(&query, &access(s("mysql.example.test")), &parameters),
            (code.to_owned(), Some(detail.to_owned())),
            "{parameters:?}"
        );
    }
}

/// tests/test_execution_api_mysql_rows.py::test_mysql_route_dispatches_one_private_owner_with_fixed_profile
///
/// The private access the route hands its one owner (`MySQLAccess::private`, `_handle.rs`'s only
/// MySQL dispatch) carries the caller's fields and the fixed profile. Python's stand-in owner
/// (`prepare_mysql_attempt` returning a namespace) has no Rust seam; the real dispatch and its
/// options are witnessed with a server by `pietto-exec/tests/mysql_scripted.rs` (l5tscripted).
#[test]
fn test_mysql_route_dispatches_one_private_owner_with_fixed_profile() {
    let Value::Object(Instance::MySQLAccess(public)) = access(s("mysql.example.test")) else {
        unreachable!()
    };
    let private = public.private();
    assert_eq!(
        (
            private.host.as_str(),
            private.port,
            private.database.as_str(),
            private.user.as_str(),
            private.password.as_str(),
            private.ca_file.as_str(),
            private.account.as_str(),
            private.roles.as_str(),
            private.verify_identity,
            private.loopback_tls_exception,
            private.transaction_observation.as_str(),
        ),
        (
            "mysql.example.test",
            3306,
            "app",
            "reader",
            PASSWORD,
            "/ca.pem",
            "reader",
            "NONE",
            true,
            false,
            "performance_schema_own_transaction",
        )
    );
}

/// tests/test_execution_api_mysql_rows.py::test_mysql_route_binds_parameters_with_one_marker_per_read
///
/// The request half is ported as written: the owner `prepare_mysql_attempt` builds binds one
/// value per native `?` (`low` twice, `label` once, rendering order) over the template's exact
/// SQL. Python's stand-in connection (recording `cmd_stmt_prepare`'s SQL and
/// `cmd_stmt_execute`'s data) has no Rust seam: `MySQLExecution::_submit(sql, arguments, ..)`
/// hands both unchanged to `NativeStatement::new`, so the half observable here is
/// `execution_arguments(owner.request)` (what `_submit` receives) and the template bytes.
#[test]
fn test_mysql_route_binds_parameters_with_one_marker_per_read() {
    use pietto_exec::_project::project_execution as ex;
    use pietto_exec::py::ArtifactFields;
    use pietto_execution::execution::_query::Template;
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;

    let compiled = compile(&project("mysql/parameters"), "query", "result", "mysql");
    assert_eq!(compiled._dialect, "mysql");
    let Template::Live(template) = &compiled._template else {
        panic!("a live template")
    };
    let sql = match template.artifact.fields() {
        ArtifactFields::Project(base) => base.rendered.sql.clone(),
        ArtifactFields::Compiled(base) => base.rendered.sql.clone(),
    };
    let (low, label) = ("low".to_owned(), "label".to_owned());
    let pint = |v: i64| PyValue::Int(v.into());
    let ptext = |v: &str| PyValue::Str(pyvalue::PyStr::from(v));
    for (parameters, arguments) in [
        (
            vec![(low.clone(), pint(10)), (label.clone(), ptext("x"))],
            vec![pint(10), ptext("x"), pint(10)],
        ),
        (
            vec![(label.clone(), PyValue::None), (low.clone(), pint(-5))],
            vec![pint(-5), PyValue::None, pint(-5)],
        ),
    ] {
        let parameters: indexmap::IndexMap<String, PyValue> = parameters.into_iter().collect();
        let owner = pietto_exec::_project::project_public_execution::prepare_mysql_attempt(
            template,
            Arc::new(ex::MySQLAccess {
                host: "mysql.example.test".to_owned(),
                port: 3306,
                database: "app".to_owned(),
                user: "reader".to_owned(),
                password: PASSWORD.to_owned(),
                ca_file: "/ca.pem".to_owned(),
                account: "reader".to_owned(),
                roles: "NONE".to_owned(),
                verify_identity: true,
                loopback_tls_exception: false,
                transaction_observation: "performance_schema_own_transaction".to_owned(),
            }),
            vec!["phase66".to_owned()],
            pietto_exec::_project::project_execution::Verify::Trust,
            Arc::new(ex::ExecutionLimits::default()),
            "stable",
            None,
            Some(&parameters),
            &supported(),
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
        let binding = owner.request.binding.as_ref().expect("a binding");
        assert_eq!(format!("{:?}", binding.arguments), format!("{arguments:?}"));
        let (rendered, uses) = match owner.request.artifact.fields() {
            ArtifactFields::Project(bound) => (&bound.rendered.sql, bound.parameter_uses.len()),
            ArtifactFields::Compiled(bound) => (&bound.rendered.sql, bound.parameter_uses.len()),
        };
        assert_eq!(*rendered, sql);
        // One native occurrence per read (the fixture's identifiers hold `?`).
        assert_eq!(uses, arguments.len());
        let submitted = ex::execution_arguments(&owner.request).expect("arguments");
        assert_eq!(format!("{submitted:?}"), format!("{arguments:?}"));
    }
}

/// A consumer that closes after the one batch that held every row stopped early: `mysql_rows`
/// saw the source's end with that batch (`mysql_scripted.rs`,
/// `observed_source_eof_does_not_complete_early_consumer_delivery`), delivery did not reach it,
/// and `FAILED` needs a `primary` that says which failure it was.
#[test]
fn test_mysql_close_after_the_batch_with_every_row_stops_early() {
    let end = |terminal, primary, states| _end(true, false, Some(terminal), primary, states, false);
    let stopped = ("EOF", "ROLLBACK_ACK", "INCOMPLETE", "CLOSED");
    assert_eq!(end("STOPPED_EARLY", None, stopped), "STOPPED_EARLY");
    // The budget's refusal of the read before that ROLLBACK stays the failure that ended it.
    let budget = failure("PIE-R3004", None, Some("transaction"), None, None);
    let refused = ("EOF", "UNKNOWN", "INCOMPLETE", "CLOSED");
    assert_eq!(end("STOPPED_EARLY", Some(&budget), refused), "FAILED");
}

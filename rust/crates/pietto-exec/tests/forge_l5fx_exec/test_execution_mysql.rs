//! `tests/test_execution_mysql.py` (base `c32efdd`): the MySQL request's access, premise and
//! template refusals before any connection. `refined(...).original` is the bag artifact the
//! refinement was prepared from.

use std::sync::Arc;

use pietto_exec::_project::project_execution::{
    CompiledExecution, ExecutionLimits, MySQLAccess, prepare_execution,
};
use pietto_exec::_project::project_execution_mysql::MySQLExecution;
use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;

use crate::forge::{artifact, fixture_outcome, mysql, mysql_access, mysql_premise, prepare};

/// tests/test_execution_mysql.py::test_a_parameterized_template_is_refused_before_any_connection
#[test]
fn test_a_parameterized_template_is_refused_before_any_connection() {
    let artifact = artifact(&fixture_outcome("parameterized/mysql"));
    assert_py_err!(
        prepare(&artifact, mysql_access()),
        ["ExecutionError"],
        "EXECUTION_PRODUCER_NOT_DELIVERED"
    );
}

/// tests/test_execution_mysql.py::test_access_and_value_mutation_precede_any_connection
///
/// `port=True` is type-enforced (`MySQLAccess::port: i64`), and so is the `roles` mutation after
/// acceptance (`Arc<MySQLAccess>` has no interior mutability).
#[test]
fn test_access_and_value_mutation_precede_any_connection() {
    let artifact = artifact(&fixture_outcome("bag/mysql"));
    for a in [
        replace!(mysql(), host = "example.invalid".to_owned()),
        replace!(mysql(), loopback_tls_exception = false),
        replace!(
            mysql(),
            transaction_observation = "caller_assertion".to_owned()
        ),
        replace!(mysql(), ca_file = String::new()),
    ] {
        assert_py_err!(
            prepare(&artifact, Access::MySQLAccess(Arc::new(a))),
            ["ExecutionError"]
        );
    }
    let request = prepare(&artifact, mysql_access()).expect("accepted");
    MySQLExecution::new(CompiledExecution::Plain(request)).unwrap_or_else(|_| panic!("an owner"));
}

/// tests/test_execution_mysql.py::test_explicit_deployment_declares_exact_access_and_source_scope
///
/// `false` and `string` are type-enforced (`Option<Arc<MySQLDeploymentPremise>>`), and so is the
/// `schemas` mutation after acceptance (`Arc<MySQLDeploymentPremise>`).
#[test]
fn test_explicit_deployment_declares_exact_access_and_source_scope() {
    let artifact = artifact(&fixture_outcome("bag/mysql"));
    let a: Arc<MySQLAccess> = Arc::new(mysql());
    let premise = || mysql_premise(&a, &artifact, &["phase66"]);
    let run = |premise| {
        prepare_execution(
            &artifact,
            Access::MySQLAccess(a.clone()),
            Arc::new(ExecutionLimits::default()),
            "stable",
            None,
            None,
            None,
            Some(Arc::new(premise)),
            "",
            None,
            None,
        )
    };
    for bad in [
        replace!(premise(), access = Arc::new(mysql())),
        replace!(premise(), sources = Vec::new()),
        replace!(premise(), schemas = vec!["elsewhere".to_owned()]),
        replace!(premise(), basis = "NATIVE_LOCKED".to_owned()),
    ] {
        assert_py_err!(run(bad), ["ExecutionError"], "MYSQL_DEPLOYMENT_PREMISE");
    }
    let request = run(premise()).expect("accepted");
    MySQLExecution::new(CompiledExecution::Plain(request)).unwrap_or_else(|_| panic!("an owner"));
}

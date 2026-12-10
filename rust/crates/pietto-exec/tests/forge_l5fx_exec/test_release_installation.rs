//! `tests/test_release_installation.py` (base `c32efdd`): a route whose pinned drivers are absent
//! is refused before any connection.

use std::sync::Arc;

use pietto_exec::_project::project_execution::{
    CompiledExecution, ExecutionFailure, ExecutionLimits, prepare_compiled_execution,
};
use pietto_exec::_project::project_execution_postgres::PostgresExecution;
use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;

use crate::forge::{CHILD, bind, child, loaded_template, pg_premise, supported, template};

/// tests/test_release_installation.py::test_direct_owner_refuses_before_any_connection
///
/// Fault route (INDEX §4): without the native shell no pinned distribution is installed
/// (`PIN_CHECK` unset), the real condition the Python test injected into `drivers`; the child
/// process has no ambient `PG*` or TLS variable (the test cleared them too). `_connect` stops at
/// `drivers()`, before any socket.
#[test]
fn test_direct_owner_refuses_before_any_connection() {
    let path = "forge_l5fx_exec::test_release_installation::test_direct_owner_refuses_before_any_connection";
    if std::env::var_os(CHILD).is_none() {
        let output = child(path, "run", &[]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        return;
    }
    let binding = bind(&loaded_template(&template()), &[1]);
    // `_pietto_execution_capture_probe.pg_owner`: port 9, batch_rows=2, seconds=5.
    let access = Arc::new(pietto_exec::_project::project_execution::PostgresAccess {
        port: 9,
        password: "pw".to_owned(),
        ..crate::forge::pg("phase66", "pw")
    });
    let premise = pg_premise(
        &access,
        &binding.artifact,
        &["public", "pg_catalog"],
        "postgres_rows",
    );
    let request = prepare_compiled_execution(
        &binding,
        Access::PostgresAccess(access),
        "postgres_rows",
        Arc::new(ExecutionLimits {
            batch_rows: 2,
            seconds: 5.0,
            ..ExecutionLimits::default()
        }),
        "stable",
        Some(Arc::new(premise)),
        None,
        None,
        true,
        &supported(),
    )
    .expect("accepted");
    let CompiledExecution::Plain(request) = request else {
        panic!("an ExecutionRequest")
    };
    let mut owner = PostgresExecution::new(CompiledExecution::Plain(request))
        .unwrap_or_else(|_| panic!("owner"));
    assert_py_err!(
        owner.open(),
        ["ExecutionError"],
        "^EXECUTION_DEPENDENCY_MISSING$"
    );
    let outcome = owner.outcome();
    assert_eq!(
        (outcome.source.as_str(), outcome.delivery.as_str()),
        ("FAILED", "FAILED")
    );
    let Some(ExecutionFailure::ExecutionFailureBase(primary)) = &outcome.primary else {
        panic!("a primary failure: {:?}", outcome.primary)
    };
    assert_eq!(primary.kind, "ExecutionError");
}

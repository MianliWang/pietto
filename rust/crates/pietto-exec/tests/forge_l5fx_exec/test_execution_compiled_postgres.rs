//! `tests/test_execution_compiled_postgres.py` (base `c32efdd`): the common compiled entry's
//! finite PostgreSQL profile and its premise, live and loaded, and the owned catalog reply check.

use std::sync::Arc;

use pietto_exec::_project::project_execution::{
    CompiledExecution, ExecutionLimits, ExecutionRequest, PostgresAccess,
    PostgresDeploymentPremise, compiled_attempt_outcome, prepare_compiled_execution,
};
use pietto_exec::_project::project_execution_postgres::{PostgresCatalogReply, PostgresExecution};
use pietto_exec::_project::project_execution_postgres_adbc::PostgresADBCExecution;
use pietto_exec::_project::project_execution_template::{ExecutionBinding, ExecutionTemplate};
use pietto_exec::_project::project_postgres_source_assurance::{CatalogNative, SQL};
use pietto_exec::_project::project_postgres_source_assurance_verification::verify_native_reply;
use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;
use pietto_plan::_project::project_sql_plan::Raised;

use crate::forge::{
    bind, copy_request, int, live_template, loaded_template, pg, pg_premise, prepare_bound,
    supported, template,
};

fn access() -> Arc<PostgresAccess> {
    Arc::new(pg("phase66", "unused-fixture"))
}

/// The module fixture `prepared`: the original template, then the live and the loaded bindings
/// of 2 for every slot.
fn prepared() -> (Arc<ExecutionTemplate>, [Arc<ExecutionBinding>; 2]) {
    let original = template();
    let two = |t: &Arc<ExecutionTemplate>| bind(t, &vec![2; t.slots.len()]);
    let bindings = [
        two(&live_template(&original)),
        two(&loaded_template(&original)),
    ];
    (original, bindings)
}

/// `prepare_compiled_execution(binding, a, route=route, postgres_deployment=premise)`.
fn compiled(
    binding: &Arc<ExecutionBinding>,
    a: &Arc<PostgresAccess>,
    route: &str,
    premise: Option<Arc<PostgresDeploymentPremise>>,
) -> Result<CompiledExecution, Raised> {
    prepare_compiled_execution(
        binding,
        Access::PostgresAccess(a.clone()),
        route,
        Arc::new(ExecutionLimits::default()),
        "stable",
        premise,
        None,
        None,
        true,
        &supported(),
    )
}

fn plain(execution: CompiledExecution) -> Arc<ExecutionRequest> {
    let CompiledExecution::Plain(request) = execution else {
        panic!("an ExecutionRequest")
    };
    request
}

/// tests/test_execution_compiled_postgres.py::test_live_and_loaded_require_the_same_fresh_profile
#[test]
fn test_live_and_loaded_require_the_same_fresh_profile() {
    let (original, bindings) = prepared();
    let sql = |b: &Arc<ExecutionBinding>| b.artifact.fields().rendered().sql.clone();
    assert_eq!(sql(&bindings[0]), sql(&bindings[1]));
    let a = access();
    for route in ["postgres_rows", "postgres_adbc"] {
        for binding in &bindings {
            assert_py_err!(
                compiled(binding, &a, route, None),
                ["ExecutionError"],
                "PREMISE_REQUIRED"
            );
            let without = pg_premise(&a, &binding.artifact, &["public"], route);
            assert_py_err!(
                compiled(binding, &a, route, Some(Arc::new(without))),
                ["ExecutionError"],
                "^POSTGRES_DEPLOYMENT_PREMISE_SCOPE$"
            );
            let premise = Arc::new(pg_premise(
                &a,
                &binding.artifact,
                &["public", "pg_catalog"],
                route,
            ));
            let request =
                plain(compiled(binding, &a, route, Some(premise.clone())).expect("accepted"));
            assert!(Arc::ptr_eq(
                request.postgres_deployment.as_ref().expect("premise"),
                &premise
            ));
            let request = CompiledExecution::Plain(request);
            if route == "postgres_rows" {
                let mut owner = PostgresExecution::new(request).unwrap_or_else(|_| panic!("owner"));
                let outcome = compiled_attempt_outcome(&owner).expect("outcome");
                assert_eq!(outcome.source_qualification, "NOT_QUALIFIED");
                owner.cancel(false);
                assert_py_err!(owner.open(), ["ExecutionError"], "CANCEL");
                assert!(owner.control_joined());
                let outcome = compiled_attempt_outcome(&owner).expect("outcome");
                assert_eq!(outcome.local_durable_result, "NOT_IMPLEMENTED");
            } else {
                let mut owner =
                    PostgresADBCExecution::new(request).unwrap_or_else(|_| panic!("owner"));
                let outcome = compiled_attempt_outcome(&owner).expect("outcome");
                assert_eq!(outcome.source_qualification, "NOT_QUALIFIED");
                owner.cancel(false);
                assert_py_err!(owner.open(), ["ExecutionError"], "CANCEL");
                assert!(owner.control_joined());
                let outcome = compiled_attempt_outcome(&owner).expect("outcome");
                assert_eq!(outcome.local_durable_result, "NOT_IMPLEMENTED");
            }
        }
    }
    // The original PG rows entry retains its original admission and profile.
    let legacy = prepare_bound(
        &bind(&original, &vec![2; original.slots.len()]),
        Access::PostgresAccess(a),
    )
    .expect("legacy");
    assert!(legacy.route.is_empty() && legacy.postgres_deployment.is_none());
}

/// tests/test_execution_compiled_postgres.py::test_premise_cannot_be_transferred_or_downgraded
///
/// `mysql` and `old_adbc` are type-enforced: `postgres_deployment` is an
/// `Option<Arc<PostgresDeploymentPremise>>`, which holds no MySQL or ADBC premise.
#[test]
fn test_premise_cannot_be_transferred_or_downgraded() {
    let (_original, [binding, foreign]) = prepared();
    let a = access();
    let premise = || {
        pg_premise(
            &a,
            &binding.artifact,
            &["public", "pg_catalog"],
            "postgres_rows",
        )
    };
    for change in ["access", "sources", "route", "schemas", "basis", "profile"] {
        let changed = match change {
            "access" => replace!(premise(), access = access()),
            "sources" => replace!(
                premise(),
                sources = foreign.artifact.fields().sources().to_vec()
            ),
            "route" => replace!(premise(), route = "postgres_adbc".to_owned()),
            "schemas" => replace!(premise(), schemas = vec!["unrelated".to_owned()]),
            "basis" => replace!(premise(), basis = "NATIVE_LIFETIME_EXCLUSION".to_owned()),
            _ => replace!(premise(), profile = "legacy_pg_rows".to_owned()),
        };
        assert_py_err!(
            compiled(&binding, &a, "postgres_rows", Some(Arc::new(changed))),
            ["ExecutionError"]
        );
    }
    assert_py_err!(
        compiled(&binding, &a, "", Some(Arc::new(premise()))),
        ["ExecutionError"],
        "FRESH_PROFILE"
    );
}

/// tests/test_execution_compiled_postgres.py::test_native_reply_types_and_values_are_checked_independently
///
/// `metadata=((),)` (a column entry of the wrong arity) is type-enforced (`(i64, String, i64)`);
/// the empty metadata is refused in its place.
#[test]
fn test_native_reply_types_and_values_are_checked_independently() {
    let resolve = SQL
        .iter()
        .find(|(k, _)| *k == "resolve")
        .expect("resolve")
        .1;
    let text = |s: &str| {
        pietto_plan::_project::project_sql_emission_parameters::PyValue::Str(pyvalue::PyStr::from(
            s,
        ))
    };
    let names = vec![text("public"), text("rows")];
    let reply = || PostgresCatalogReply {
        owner: 0,
        connection: None,
        sql: resolve.as_bytes().to_vec(),
        arguments: names.clone(),
        metadata: vec![(0, "oid".to_owned(), 20)],
        rows: vec![vec![int(123)]],
        status: b"SELECT 1".to_vec(),
        terminal: "NORMAL".to_owned(),
    };
    let check = |reply: PostgresCatalogReply| {
        verify_native_reply(
            &CatalogNative::Catalog(Arc::new(reply)),
            resolve,
            &names,
            &[vec![int(123)]],
        )
    };
    check(reply()).expect("the honest reply");
    for candidate in [
        replace!(reply(), metadata = vec![(0, "oid".to_owned(), 16)]),
        replace!(
            reply(),
            rows = vec![vec![
                pietto_plan::_project::project_sql_emission_parameters::PyValue::Bool(true)
            ]]
        ),
        replace!(reply(), metadata = Vec::new()),
        replace!(reply(), terminal = "UNKNOWN".to_owned()),
        replace!(reply(), status = b"SELECT_UNKNOWN".to_vec()),
        replace!(reply(), arguments = vec![text("other"), text("rows")]),
    ] {
        assert_py_err!(check(candidate), ["ExecutionError"]);
    }
}

/// tests/test_execution_compiled_postgres.py::test_required_refinement_cannot_be_unwrapped
///
/// Forbid route (Q2 a): the unwrapped owner is refused by `open` with the compiled refinement code;
/// had it reached `_connect`, the absent shell (`PIN_CHECK` unset) would raise
/// `EXECUTION_DEPENDENCY_MISSING` instead.
#[test]
fn test_required_refinement_cannot_be_unwrapped() {
    use pietto_exec::_project::project_execution::verify_compiled_owner;
    use pietto_exec::_project::project_refinement::{TieRefinement, prepare_refinement};
    let artifact = template().artifact.clone();
    let refined = prepare_refinement(
        &artifact,
        &crate::forge::capabilities(&artifact, 1),
        &Arc::new(TieRefinement::default()),
        None,
        None,
    )
    .expect("refined");
    let template = pietto_exec::_project::project_execution_template::prepare_live_template(
        &artifact,
        None,
        Some(&refined),
        &supported(),
    )
    .expect("refined template");
    let binding = bind(&template, &vec![2; template.slots.len()]);
    let a = access();
    let premise = Arc::new(pg_premise(
        &a,
        &binding.artifact,
        &["public", "pg_catalog"],
        "postgres_rows",
    ));
    let Ok(CompiledExecution::Refined(request)) =
        compiled(&binding, &a, "postgres_rows", Some(premise))
    else {
        panic!("a RefinedExecutionRequest")
    };
    let proper = PostgresExecution::new(CompiledExecution::Refined(request.clone()))
        .unwrap_or_else(|_| panic!("owner"));
    verify_compiled_owner(&proper).expect("the refined owner");
    let mut unwrapped = PostgresExecution::new(CompiledExecution::Plain(request.execution.clone()))
        .unwrap_or_else(|_| panic!("owner"));
    assert_py_err!(
        unwrapped.open(),
        ["ExecutionError"],
        "REFINEMENT_MODE_REQUIRED"
    );
    assert!(unwrapped.control_joined());
}

/// The owner's event names, in order.
fn events<T>(events: &[(&'static str, T)]) -> Vec<&'static str> {
    events.iter().map(|(name, _)| *name).collect()
}

/// tests/test_execution_compiled_postgres.py::test_new_rows_validation_occurs_inside_the_attempt
///
/// Inject (Q2 a): instead of a stub of `verify_execution_request` that cancels, the accepted
/// owner's request is grafted (`binding=None`), so the validation's own refusal is the
/// observation: it comes after the attempt's deadline thread registered (inside the timed,
/// cancellable attempt) and before any connection intent; the control is joined.
#[test]
fn test_new_rows_validation_occurs_inside_the_attempt() {
    let (_original, [binding, _]) = prepared();
    let a = access();
    let p = Arc::new(pg_premise(
        &a,
        &binding.artifact,
        &["public", "pg_catalog"],
        "postgres_rows",
    ));
    let request = plain(compiled(&binding, &a, "postgres_rows", Some(p)).expect("accepted"));
    let mut owner = PostgresExecution::new(CompiledExecution::Plain(request.clone()))
        .unwrap_or_else(|_| panic!("owner"));
    owner.request = Arc::new(replace!(copy_request(&request), binding = None));
    assert_py_err!(
        owner.open(),
        ["ValueError", "BindingError", "ExecutionError"]
    );
    let seen = events(&owner.control_events);
    assert!(seen.contains(&"thread_registered"), "{seen:?}");
    assert!(!seen.contains(&"connection_open_intent"), "{seen:?}");
    assert!(owner.control_joined());
}

/// tests/test_execution_compiled_postgres.py::test_guard_disabled_or_serializable_still_requires_the_profile
///
/// `planned(tmp_path / "guarded-source")` is the guard manifest's `bag_one` PostgreSQL case
/// (`fixtures/guard_preparation.jsonl` line 0: the same `DIRECT` body and defaults).
#[test]
fn test_guard_disabled_or_serializable_still_requires_the_profile() {
    use pietto_exec::_project::project_execution::verify_compiled_owner;
    use pietto_exec::_project::project_execution_template::prepare_live_template;
    let guarded = crate::guard_fixture::prepared(0, "bag_one", "postgres");
    let template = prepare_live_template(&guarded.artifact, Some(&guarded), None, &supported())
        .expect("guarded template");
    let binding = bind(&template, &vec![2; template.slots.len()]);
    let a = access();
    for isolation in ["stable", "serializable"] {
        let entry = |premise| {
            prepare_compiled_execution(
                &binding,
                Access::PostgresAccess(a.clone()),
                "postgres_rows",
                Arc::new(ExecutionLimits::default()),
                isolation,
                premise,
                None,
                None,
                false,
                &supported(),
            )
        };
        assert_py_err!(entry(None), ["ExecutionError"], "PREMISE_REQUIRED");
        let p = pg_premise(
            &a,
            &binding.artifact,
            &["public", "pg_catalog"],
            "postgres_rows",
        );
        let request = entry(Some(Arc::new(p))).expect("accepted");
        assert!(matches!(request, CompiledExecution::Guarded(_)));
        let mut owner = PostgresExecution::new(request).unwrap_or_else(|_| panic!("owner"));
        verify_compiled_owner(&owner).expect("the guarded owner");
        owner.cancel(false);
        assert_py_err!(owner.open(), ["ExecutionError"], "CANCEL");
        let seen = events(&owner.control_events);
        assert!(!seen.contains(&"connection_registered"), "{seen:?}");
        assert!(owner.control_joined());
    }
}

/// tests/test_execution_compiled_postgres.py::test_mysql_validation_occurs_in_timed_cancellable_attempt
///
/// Inject (Q2 a), as the PostgreSQL row above: a cancel before `open` is seen by the checkpoint
/// that ends the attempt's validation (no connection), and a grafted request is refused by that
/// validation after the attempt started (a second `open` is `EXECUTION_REUSE`).
#[test]
fn test_mysql_validation_occurs_in_timed_cancellable_attempt() {
    use pietto_exec::_project::project_execution_mysql::MySQLExecution;
    let original = crate::forge::template_with(None, "mysql", None, None);
    let live = live_template(&original);
    let binding = bind(&live, &vec![2; live.slots.len()]);
    let a = Arc::new(crate::forge::mysql());
    let request = || {
        plain(
            prepare_compiled_execution(
                &binding,
                Access::MySQLAccess(a.clone()),
                "mysql_rows",
                Arc::new(ExecutionLimits::default()),
                "stable",
                None,
                None,
                Some(Arc::new(crate::forge::mysql_premise(
                    &a,
                    &binding.artifact,
                    &["phase66"],
                ))),
                true,
                &supported(),
            )
            .expect("accepted"),
        )
    };
    let mut owner = MySQLExecution::new(CompiledExecution::Plain(request()))
        .unwrap_or_else(|_| panic!("owner"));
    owner.cancel(false);
    assert_py_err!(owner.open(), ["ExecutionError"], "CANCEL");
    let seen = events(&owner.control_events());
    assert!(!seen.contains(&"data_session"), "{seen:?}");
    assert!(owner.control_joined());
    let accepted = request();
    let mut owner = MySQLExecution::new(CompiledExecution::Plain(accepted.clone()))
        .unwrap_or_else(|_| panic!("owner"));
    owner.request = Arc::new(replace!(copy_request(&accepted), binding = None));
    assert_py_err!(
        owner.open(),
        ["ValueError", "BindingError", "ExecutionError"]
    );
    assert_py_err!(owner.open(), ["ExecutionError"], "EXECUTION_REUSE");
    assert!(!events(&owner.control_events()).contains(&"data_session"));
    assert!(owner.control_joined());
}

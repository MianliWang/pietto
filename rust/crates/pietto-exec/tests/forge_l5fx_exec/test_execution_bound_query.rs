//! `tests/test_execution_bound_query.py` (base `c32efdd`): the bound PostgreSQL request, its
//! projection and the binding it carries, forged after acceptance.

use std::collections::HashSet;
use std::sync::Arc;

use pietto_exec::_project::project_execution::{
    CompiledExecution, ExecutionRequest, execution_arguments, verify_execution_request,
};
use pietto_exec::_project::project_execution_postgres::PostgresExecution;
use pietto_exec::_project::project_execution_projection::{
    ExecutionProjection, ExecutionSourceColumn, verify_projection,
};
use pietto_exec::py::{ArtifactFields, PostgresAccessOrMySQLAccess as Access};

use crate::forge::{
    bind, copy_binding, copy_request, default_source, int, pg, pg_access, prepare, prepare_bound,
    product_source, rehash, reversed, template, template_with, with_entry,
};

fn rendered(request: &ExecutionRequest) -> Vec<u8> {
    request.artifact.fields().rendered().sql.clone()
}

/// tests/test_execution_bound_query.py::test_bound_arguments_at_submit_and_fresh_attempts
///
/// Stub route (INDEX §4): the fake connection recorded the one prepared submission, which is the
/// rendered SQL with `execution_arguments(request)`; each owner is a fresh attempt.
#[test]
fn test_bound_arguments_at_submit_and_fresh_attempts() {
    let t = template();
    let (a, b) = (bind(&t, &[2]), bind(&t, &[3]));
    let mut attempts = HashSet::new();
    for binding in [&a, &b, &a] {
        let request = prepare_bound(binding, pg_access()).expect("accepted");
        let ArtifactFields::Project(artifact) = binding.artifact.fields() else {
            panic!("a live binding")
        };
        assert_eq!(rendered(&request), artifact.rendered.sql);
        let arguments = execution_arguments(&request).expect("arguments");
        assert!(
            pietto_exec::_project::project_execution_binding_verification::atoms_eq(
                &arguments,
                &binding.arguments
            )
        );
        let owner = PostgresExecution::new(CompiledExecution::Plain(request)).expect("owner");
        attempts.insert(owner.attempt.clone());
    }
    assert_eq!(attempts.len(), 3);
}

/// tests/test_execution_bound_query.py::test_legacy_predicate_still_requires_new_authority
#[test]
fn test_legacy_predicate_still_requires_new_authority() {
    let t = template();
    assert_py_err!(
        prepare(&t.artifact, pg_access()),
        ["ResultError"],
        "PRODUCER_UNSUPPORTED"
    );
}

/// tests/test_execution_bound_query.py::test_request_and_projection_grafts
#[test]
fn test_request_and_projection_grafts() {
    let t = template();
    let (a, b) = (bind(&t, &[2]), bind(&t, &[3]));
    let request = prepare_bound(&a, pg_access()).expect("accepted");
    let projection = request.projection.clone().expect("a projection");
    let damaged = [
        replace!(copy_request(&request), binding = Some(b.clone())),
        replace!(copy_request(&request), artifact = b.artifact.clone()),
        replace!(copy_request(&request), binding = None),
        replace!(
            copy_request(&request),
            projection = Some(Arc::new(ExecutionProjection {
                artifact: b.artifact.clone(),
                columns: projection.columns.clone(),
            }))
        ),
    ];
    for damaged in damaged {
        assert_py_err!(
            verify_execution_request(&damaged),
            ["ValueError", "BindingError"]
        );
    }
}

/// tests/test_execution_bound_query.py::test_row_order_limit_and_complete_correspondence
///
/// The SQL shape and the projection forgeries; the empty read (rows 0, source EOF) is the server
/// half in `src/_project/project_execution_postgres/forge_tests.rs` (scripted PostgreSQL server).
#[test]
fn test_row_order_limit_and_complete_correspondence() {
    let source = default_source("postgres") + "    order by:\n        id desc\n    limit 2\n";
    let accepted = bind(&template_with(Some(&source), "postgres", None, None), &[2]);
    let request = prepare_bound(&accepted, pg_access()).expect("accepted");
    let sql = String::from_utf8(rendered(&request)).expect("UTF-8");
    assert!(sql.contains(" WHERE ") && sql.contains(" ORDER BY ") && sql.contains(" LIMIT 2"));
    let projection = request.projection.clone().expect("a projection");
    let columns = &projection.columns;
    let swapped_field = with_entry(columns, 0, |c| {
        Arc::new(ExecutionSourceColumn {
            source_field: columns[1].source_field.clone(),
            ..ExecutionSourceColumn::clone(c)
        })
    });
    for columns in [
        reversed(columns),
        columns[..1].to_vec(),
        vec![swapped_field[0].clone(), columns[1].clone()],
    ] {
        let forged = ExecutionProjection {
            artifact: projection.artifact.clone(),
            columns,
        };
        assert_py_err!(
            verify_projection(&forged, &accepted.artifact),
            ["ValueError"]
        );
    }
}

/// tests/test_execution_bound_query.py::test_computed_and_distinct_outputs_stay_later
#[test]
fn test_computed_and_distinct_outputs_stay_later() {
    for source in [
        product_source("postgres").replace("renamed = id", "renamed = id + 0"),
        product_source("postgres").replace("    select:", "    where id > 1\n    select distinct:"),
    ] {
        let t = template_with(Some(&source), "postgres", Some((0, 10)), None);
        let accepted = bind(&t, &[0]);
        assert_py_err!(
            prepare_bound(&accepted, pg_access()),
            ["ResultError", "ValueError"]
        );
    }
}

/// tests/test_execution_bound_query.py::test_invalid_binding_never_connects
///
/// The binding check refuses before the owner exists, so no connection is attempted.
#[test]
fn test_invalid_binding_never_connects() {
    let a = bind(&template(), &[2]);
    let damaged = rehash(replace!(
        copy_binding(&a),
        values = vec![int(3)],
        arguments = vec![int(3)]
    ));
    assert_py_err!(
        prepare_bound(&Arc::new(damaged), pg_access()),
        ["BindingError"]
    );
}

/// tests/test_execution_bound_query.py::test_hidden_order_and_foreign_source_are_not_direct_outputs
#[test]
fn test_hidden_order_and_foreign_source_are_not_direct_outputs() {
    let source = default_source("postgres").replace("        other\n", "")
        + "    order by:\n        other\n";
    let accepted = bind(&template_with(Some(&source), "postgres", None, None), &[2]);
    let request = prepare_bound(&accepted, pg_access()).expect("accepted");
    let projection = request.projection.clone().expect("a projection");
    let hidden = accepted.artifact.fields().sources()[0].fields[1].clone();
    assert_eq!(projection.columns.len(), 1);
    let first = &projection.columns[0];
    for columns in [
        vec![
            first.clone(),
            Arc::new(ExecutionSourceColumn {
                ordinal: 1,
                source_field: hidden.clone(),
                ..ExecutionSourceColumn::clone(first)
            }),
        ],
        vec![Arc::new(ExecutionSourceColumn {
            source_field: hidden.clone(),
            ..ExecutionSourceColumn::clone(first)
        })],
    ] {
        let forged = ExecutionProjection {
            artifact: projection.artifact.clone(),
            columns,
        };
        assert_py_err!(
            verify_projection(&forged, &accepted.artifact),
            ["ResultError"]
        );
    }
}

/// tests/test_execution_bound_query.py::test_binding_does_not_reuse_target_or_role_authority
///
/// The target refusal and the role's acceptance at preparation; the foreign role's
/// EXECUTION_CONTEXT refusal from the server's session reply is the server half in
/// `src/_project/project_execution_postgres/forge_tests.rs` (scripted PostgreSQL server).
#[test]
fn test_binding_does_not_reuse_target_or_role_authority() {
    let mysql = bind(&template_with(None, "mysql", None, None), &[2]);
    assert_py_err!(
        prepare_bound(&mysql, pg_access()),
        ["ExecutionError"],
        "EXECUTION_TARGET"
    );
    let accepted = bind(&template(), &[2]);
    let foreign = replace!(pg("test", "private"), user = "foreign_role".to_owned());
    let request =
        prepare_bound(&accepted, Access::PostgresAccess(Arc::new(foreign))).expect("accepted");
    PostgresExecution::new(CompiledExecution::Plain(request)).expect("an owner");
}

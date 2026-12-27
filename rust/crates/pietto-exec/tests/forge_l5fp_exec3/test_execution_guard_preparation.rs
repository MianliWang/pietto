//! `tests/test_execution_guard_preparation.py` (base `c32efdd`): conditional structure must never
//! silently discharge original obligations.

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::emit_project_sql;
use pietto_emit::_project::project_sql_emission_verification::verify_project_sql_emission;
use pietto_exec::_project::project_guard_preparation::{
    GuardedPreparation, PendingGuardScope, prepare_guarded, verify_preparation,
};
use pietto_exec::py::{
    EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PendingGuardScopeOrCompiledPendingGuardScope as Scope,
};

use super::common::{guard_planned, guard_planned_edited};

/// `pytest.raises(ValueError)`: Python's `GuardPreparationError` derives from `ValueError`.
const VALUE_ERROR: [&str; 2] = ["ValueError", "GuardPreparationError"];

fn pending(scope: &Scope) -> &Arc<PendingGuardScope> {
    match scope {
        Scope::PendingGuardScope(scope) => scope,
        Scope::CompiledPendingGuardScope(_) => panic!("a compiled scope"),
    }
}

fn prepared(index: usize, name: &str) -> Arc<GuardedPreparation> {
    let (ast, verified, contract) = guard_planned(index, name);
    prepare_guarded(&ast, &verified, contract.as_bytes(), None, None)
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// tests/test_execution_guard_preparation.py::test_pending_scope_keeps_all_occurrences_and_rejects_foreign_or_missing
#[test]
fn test_pending_scope_keeps_all_occurrences_and_rejects_foreign_or_missing() {
    // `planned(tmp_path / "a", copies=2)`: line 32 (`two_requests`, postgres).
    let guarded = prepared(32, "two_requests");
    let scope = pending(&guarded.scope);
    assert_eq!((scope.obligations.len(), scope.enforcement.len()), (2, 2));
    let foreign = prepared(32, "two_requests");
    let forged =
        |scope: Scope, artifact: Artifact| Arc::new(GuardedPreparation { scope, artifact });
    for scope in [
        Scope::PendingGuardScope(Arc::new(PendingGuardScope {
            request: scope.request.clone(),
            obligations: scope.obligations[..1].to_vec(),
            enforcement: scope.enforcement.clone(),
        })),
        Scope::PendingGuardScope(Arc::new(PendingGuardScope {
            request: scope.request.clone(),
            obligations: scope.obligations.clone(),
            enforcement: Vec::new(),
        })),
        foreign.scope.clone(),
    ] {
        assert_py_err!(
            verify_preparation(&forged(scope, guarded.artifact.clone())),
            VALUE_ERROR,
            "^GUARD_PREPARATION_ROOT$"
        );
    }
    assert_py_err!(
        verify_preparation(&forged(guarded.scope.clone(), foreign.artifact.clone())),
        VALUE_ERROR,
        "^GUARD_PREPARATION_ROOT$"
    );
}

/// tests/test_execution_guard_preparation.py::test_no_request_retains_ordinary_verified_bytes
#[test]
fn test_no_request_retains_ordinary_verified_bytes() {
    // `planned(tmp_path, requested=False)`: line 28 (`no_request`, postgres).
    let (ast, verified, contract) = guard_planned(28, "no_request");
    let original = emit_project_sql(&ast, &verified, contract.as_bytes(), None, None);
    let original = original.artifact.clone().expect("an original artifact");
    let guarded =
        prepare_guarded(&ast, &verified, contract.as_bytes(), None, None).expect("prepare_guarded");
    let scope = pending(&guarded.scope);
    assert!(scope.obligations.is_empty() && scope.enforcement.is_empty());
    let Artifact::EmissionArtifact(artifact) = &guarded.artifact else {
        panic!("an ordinary artifact")
    };
    assert_eq!(
        artifact.base().expect("base").rendered.sql,
        original.base().expect("base").rendered.sql
    );
    assert!(
        verify_project_sql_emission(artifact, &artifact.base().expect("base").request).verified()
    );
}

/// tests/test_execution_guard_preparation.py::test_real_unproved_prepares_pending_without_old_verified_authority
///
/// Python's inject half (`_emission_blockers` wrapped to record `AS_MAIN`: preparation never
/// derives the blockers again as main) has no Rust seam (Q2); the preparation's own outcome is
/// observed: the pending obligation stays `LEGAL_UNPROVED`, the guarded artifact never verifies
/// as an ordinary emission, a forged VERIFIED outcome serializes BLOCKED and inspection refuses
/// it.
#[test]
fn test_real_unproved_prepares_pending_without_old_verified_authority() {
    use pietto_emit::_project::project_sql_emission::{
        EmissionArtifact, EmissionOutcome, serialize_project_sql_emission,
    };
    use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact;
    use pietto_project_core::_project::project_single_match::ProjectSingleMatchState;
    use pietto_results::_project::project_result_output::prepare_output;

    for (index, target) in [(0, "postgres"), (1, "mysql")] {
        let (ast, checked, contract) = guard_planned(index, "bag_one");
        let original = emit_project_sql(&ast, &checked, contract.as_bytes(), None, None);
        assert!(
            original.status == "BLOCKED" && original.artifact.is_none(),
            "{target}"
        );
        let details: Vec<&str> = (original.blockers.iter())
            .map(|b| b.detail.as_str())
            .collect();
        assert_eq!(details, ["requirement_enforcement_missing"], "{target}");
        let guarded = prepare_guarded(&ast, &checked, contract.as_bytes(), None, None)
            .unwrap_or_else(|e| panic!("{target}: {e:?}"));
        assert!(verify_preparation(&guarded).is_ok(), "{target}");
        let scope = pending(&guarded.scope);
        assert_eq!(
            scope.obligations[0].assessment.state,
            ProjectSingleMatchState::LegalUnproved
        );
        let Artifact::GuardedArtifact(artifact) = &guarded.artifact else {
            panic!("a guarded artifact")
        };
        assert!(Arc::ptr_eq(&artifact.base.request.verification, &checked));
        let dynamic: Arc<dyn EmissionArtifact> = artifact.clone();
        assert!(!verify_project_sql_emission(&dynamic, &artifact.base.request).verified());
        let forged = Arc::new(EmissionOutcome {
            status: "VERIFIED".to_owned(),
            diagnostics: checked.completed.diagnostics.clone(),
            artifact: Some(dynamic.clone()),
            blockers: Vec::new(),
            cli_errors: Vec::new(),
            family: None,
            written: Default::default(),
            changed: Default::default(),
        });
        let bytes = serialize_project_sql_emission(&forged).expect("serialize");
        let document = String::from_utf8_lossy(&bytes);
        assert!(
            document.contains(r#""status":"BLOCKED""#)
                || document.contains(r#""status": "BLOCKED""#),
            "{target}"
        );
        assert_py_err!(
            prepare_output(&InspectionArtifact::Project(dynamic), None),
            ["ValueError"],
            r"^Emission inspection requires the exact runtime artifact and its request\.$"
        );
    }
}

/// Python `binding.guarded.artifact is binding.artifact`.
fn same(a: &Artifact, b: &Artifact) -> bool {
    use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact as A;
    match (a.held(), b.held()) {
        (A::Project(a), A::Project(b)) => std::ptr::addr_eq(Arc::as_ptr(&a), Arc::as_ptr(&b)),
        (A::Compiled(a), A::Compiled(b)) => Arc::ptr_eq(&a, &b),
        _ => false,
    }
}

/// tests/test_execution_guard_preparation.py::test_pending_binding_rebuilds_every_request_and_preserves_old_refusal
///
/// `planned(tmp_path, target, DIRECT.replace(...), policy="bind_safe_literals")`: the recorded
/// `binding_A` case (same header, contract and policy) with its join condition edited to the
/// test's own `on lhs.id == r.id and r.key > 1`.
#[test]
fn test_pending_binding_rebuilds_every_request_and_preserves_old_refusal() {
    use crate::forge::{copy_binding, int, prepare_bound};
    use pietto_emit::_project::project_sql_emission::EmissionArtifact;
    use pietto_exec::_project::project_execution::PostgresAccess;
    use pietto_exec::_project::project_execution_binding_verification::verify_binding;
    use pietto_exec::_project::project_execution_template::bind_values;
    use pietto_exec::_project::project_guard_preparation::{
        prepare_guarded_output, prepare_guarded_template,
    };
    use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;
    use pietto_results::_project::project_result_output::{Upward, verify_output};

    for (index, target) in [(78, "postgres"), (79, "mysql")] {
        let (ast, checked, contract) = guard_planned_edited(index, "binding_A", &|text| {
            text.replace(
                "on lhs.id == r.id and lhs.key > 1 and r.key > 1",
                "on lhs.id == r.id and r.key > 1",
            )
        });
        let prepared = prepare_guarded(&ast, &checked, contract.as_bytes(), None, None)
            .unwrap_or_else(|e| panic!("{target}: {e:?}"));
        let template =
            prepare_guarded_template(&prepared).unwrap_or_else(|e| panic!("{target}: {e:?}"));
        assert_eq!(template.slots.len(), 1, "{target}");
        let mut caller = vec![(template.slots[0].clone(), int(1))];
        let a = bind_values(&template, &caller, None).expect("a");
        let b = bind_values(&template, &[(template.slots[0].clone(), int(2))], None).expect("b");
        caller[0].1 = int(9);
        assert_eq!(format!("{:?}", a.values), format!("{:?}", [int(1)]));
        assert_eq!(format!("{:?}", b.values), format!("{:?}", [int(2)]));
        for binding in [&a, &b, &a] {
            verify_binding(binding).unwrap_or_else(|e| panic!("{target}: {e:?}"));
            let guarded = binding.guarded.as_ref().expect("a guarded binding");
            assert!(same(&guarded.artifact, &binding.artifact), "{target}");
            assert_eq!(pending(&guarded.scope).enforcement.len(), 1, "{target}");
            let output = prepare_guarded_output(guarded, Some(binding.clone()))
                .unwrap_or_else(|e| panic!("{target}: {e:?}"));
            let upward: Upward = binding.clone();
            let columns = verify_output(
                &output,
                &binding.artifact.held(),
                &output.contract,
                Some(&upward),
            )
            .unwrap_or_else(|e| panic!("{target}: {e:?}"));
            assert_eq!(columns.len(), 2, "{target}");
            assert!(
                (output.guarded.as_ref())
                    .is_some_and(|g| std::ptr::addr_eq(Arc::as_ptr(g), Arc::as_ptr(guarded))),
                "{target}"
            );
            let Artifact::GuardedArtifact(artifact) = &binding.artifact else {
                panic!("a guarded artifact")
            };
            let dynamic: Arc<dyn EmissionArtifact> = artifact.clone();
            assert!(!verify_project_sql_emission(&dynamic, &artifact.base.request).verified());
            let access = PostgresAccess {
                host: "127.0.0.1".to_owned(),
                port: 5432,
                database: "lab".to_owned(),
                user: "role".to_owned(),
                password: "not-live".to_owned(),
                sslmode: "disable".to_owned(),
                ca_file: None,
            };
            assert_py_err!(
                prepare_bound(binding, Access::PostgresAccess(Arc::new(access))),
                ["ValueError"],
                "^EXECUTION_ARTIFACT$"
            );
        }
        let mut forged = copy_binding(&a);
        forged.guarded = b.guarded.clone();
        assert_py_err!(
            verify_binding(&forged),
            ["ValueError"],
            "^BINDING_ARTIFACT$"
        );
        let mut forged = copy_binding(&a);
        forged.guarded = None;
        assert_py_err!(
            verify_binding(&forged),
            ["ValueError"],
            "^BINDING_GUARDED_CONTEXT$"
        );
    }
}

/// tests/test_execution_guard_preparation.py::test_two_direct_boundaries_keep_input_identity_and_guarded_authority
///
/// `planned(tmp_path, body=PATH, link=True, scope="whole")`: fixture line 36 (`path_whole`).
#[test]
fn test_two_direct_boundaries_keep_input_identity_and_guarded_authority() {
    use pietto_emit::_project::project_sql_emission::EmissionArtifact;
    use pietto_emit::_project::project_sql_emission_ast::{Producer, Unit};
    use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;

    let p = prepared(36, "path_whole");
    let scope = pending(&p.scope);
    let Artifact::GuardedArtifact(artifact) = &p.artifact else {
        panic!("a GuardedArtifact, not an EmissionArtifact")
    };
    assert!(Arc::ptr_eq(&artifact.guard_scope, scope));
    let dynamic: Arc<dyn EmissionArtifact> = artifact.clone();
    assert!(!verify_project_sql_emission(&dynamic, &scope.request).verified());
    let Query::SQLJoinQuery(query) = &artifact.base.ast else {
        panic!("an SQLJoinQuery")
    };
    let joins: Vec<_> = (query.units.iter())
        .filter_map(|unit| match unit {
            Unit::Join(body) => Some(body),
            _ => None,
        })
        .collect();
    let [first, second] = joins[..] else {
        panic!("two JoinBody units")
    };
    let accumulated = &second.inputs.0;
    let original = accumulated.original.project();
    assert!(
        (original.predecessor.as_ref())
            .is_some_and(|p| Arc::ptr_eq(p, &first.join.project().r#ref))
    );
    assert!(original.producer.is_none() && original.binding_use.is_none());
    assert!(
        matches!(&accumulated.producer, Producer::Unit(Unit::Join(j)) if Arc::ptr_eq(j, first))
    );
    assert!(accumulated.r#use.is_none());
    for item in [&first.inputs.0, &first.inputs.1, &second.inputs.1] {
        let original = item.original.project();
        assert!(original.producer.is_some() && original.predecessor.is_none());
        let binding_use = original.binding_use.as_ref().expect("a binding use");
        let used = item.r#use.as_ref().expect("a use");
        assert!(Arc::ptr_eq(&used.original.project().r#ref, binding_use));
    }
    assert!(first.inputs.0.producer == second.inputs.1.producer);
    assert!(!Arc::ptr_eq(
        first.inputs.0.original.project(),
        second.inputs.1.original.project()
    ));
    assert!(!Arc::ptr_eq(
        first.inputs.0.r#use.as_ref().expect("a use"),
        second.inputs.1.r#use.as_ref().expect("a use")
    ));
}

/// tests/test_execution_guard_preparation.py::test_pending_preparation_refuses_a_stage_without_fields
///
/// `monkeypatch.setattr(project_guard_preparation, "realize_rows", ...)` is the `forge-hooks`
/// seam under that name: the original realization with `fieldless=zero`.
#[test]
fn test_pending_preparation_refuses_a_stage_without_fields() {
    use pietto_ast::ast_nodes::Ast;
    use pietto_emit::_project::forge_hooks::patch;
    use pietto_emit::_project::project_sql_emission_ast::{
        JoinRealization, Realized, RowRealization, realize_rows,
    };
    use pietto_emit::_project::project_sql_emission_contract::{
        Blocker, BlockerSubject, PreparedEmission,
    };

    thread_local! {
        static ZERO: Arc<Blocker> = Arc::new(Blocker::new(
            "PIE-B1003",
            "stage_columns_missing",
            BlockerSubject::Other,
            None,
        ));
    }
    fn fieldless(ast: &Ast, request: &Arc<PreparedEmission>) -> Realized {
        let zero = vec![ZERO.with(Arc::clone)];
        match realize_rows(ast, request) {
            Realized::Row(r) => Realized::Row(Arc::new(RowRealization {
                problems: r.problems.clone(),
                query: r.query.clone(),
                fieldless: zero,
            })),
            Realized::Join(r) => Realized::Join(Arc::new(JoinRealization {
                problems: r.problems.clone(),
                query: r.query.clone(),
                fieldless: zero,
            })),
        }
    }
    // `planned(tmp_path)`: line 0 (`bag_one`, postgres).
    let (ast, checked, contract) = guard_planned(0, "bag_one");
    let _realize = patch::<fn(&Ast, &Arc<PreparedEmission>) -> Realized>(
        "project_guard_preparation.realize_rows",
        fieldless,
    );
    let Err(error) = prepare_guarded(&ast, &checked, contract.as_bytes(), None, None) else {
        panic!("not GuardPreparationError")
    };
    assert_eq!(
        (error.class, error.category.as_str()),
        ("GuardPreparationError", "GUARD_PREPARATION_BLOCKED")
    );
    // `e.value.blockers is zero`
    let zero = ZERO.with(Arc::clone);
    assert!(error.blockers.len() == 1 && Arc::ptr_eq(&error.blockers[0], &zero));
}

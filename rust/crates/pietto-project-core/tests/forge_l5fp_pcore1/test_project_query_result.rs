//! `tests/test_project_query_result.py`: the completed roots, the effective-output overlay, the
//! no-JOIN replay's LET normalization, a failed relationship subtree and the terminal LIMIT
//! error projection (`project_completed_semantics`, `project_final_outputs`, `let_scope_facts`,
//! `project_relationship_predicates`). Rows of this lane only; its CLI rows are in pietto-cli-core
//! (`src/forge_tests/test_project_query_result.rs`).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Expr, Id, LetBinding, LiteralValue, NodeKind};
use pietto_project_core::_project::let_scope_facts::{
    ProjectLetScopeFactsStatus, ProjectRelationLetScopeFacts,
    build_project_relation_let_scope_facts,
};
use pietto_project_core::_project::project_completed_semantics::{
    _VisitedCarriers, _diagnostics_from_carrier, _entry_error_diagnostics,
    ProjectConcreteCompletedSemanticResult,
};
use pietto_project_core::_project::project_final_outputs::{
    ProjectCompletedOutputSource, ProjectCompletionBlocker, ProjectConcreteNoJoinReplay,
    ProjectEffectiveOutputCompletion, ProjectEffectiveOutputCompletionEntry as Entry,
    ProjectEffectiveOutputCompletionTerminal, ProjectFinalOutputRoot,
    ProjectNonConcreteRelationLimit,
};
use pietto_project_core::_project::project_relationship_predicates::{
    ProjectRelationshipPredicateExpression, select_project_predicate_expression,
};
use pietto_semantic::semantic::model::ValueTypeKind;
use pyvalue::PyError;

use super::sm;
use crate::forge::py_panic;

/// `POSITIVE_SOURCE` of `_pietto_project_completion`.
const POSITIVE_SOURCE: &str = include_str!("completion_positive.pietto");

/// `DIAGNOSTIC_MATRIX_SOURCE`'s `limit_bad` query (the matrix's other queries do not reach the
/// LIMIT row's entry).
const LIMIT_BAD: &str = "query limit_bad:\n    from accounts\n    let event = events\n    inner join event on account_events(accounts, event)\n    select:\n        event_id = event.id\n    limit -1\n";

fn name_of(entry: &Entry) -> String {
    let owner = match entry {
        Entry::ProjectExistingEffectiveOutput(e) => e.owner.clone(),
        Entry::ProjectEffectiveOutputTerminal(e) => e.owner.clone(),
        Entry::ProjectCompletedEffectiveOutput(e) => e.owner.clone(),
        Entry::ProjectCompletedSetOutput(e) => e.owner(),
        Entry::ProjectEffectiveOutputCompletionTerminal(e) => e.owner.clone(),
        _ => return String::new(), // a VALUES output: no test here names one
    };
    owner.identity.declared_name.clone()
}

/// `_entry(built, name)` (any kind; the caller matches the one it expects).
fn entry(completed: &ProjectConcreteCompletedSemanticResult, name: &str) -> Entry {
    let matches: Vec<_> = (completed.effective_outputs.entries.iter())
        .filter(|entry| name_of(entry) == name)
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

/// `replace(effective_outputs, joined_qualifies=..., entries=...)`: the overlay through its
/// `__post_init__` with every other field its own.
fn outputs_with(
    ast: &Ast,
    outputs: &ProjectEffectiveOutputCompletion,
    joined_qualifies: Option<
        Arc<pietto_project_core::_project::project_joined_qualify::ProjectJoinedQualifySet>,
    >,
    entries: Option<Vec<Entry>>,
) -> Result<Arc<ProjectEffectiveOutputCompletion>, PyError> {
    py_panic(|| {
        ProjectEffectiveOutputCompletion::new(
            ast,
            outputs.base.clone(),
            joined_qualifies.unwrap_or_else(|| outputs.joined_qualifies.clone()),
            outputs.replay_roots.clone(),
            outputs.joined_route_stops.clone(),
            entries.unwrap_or_else(|| outputs.entries.clone()),
            outputs.current_regions.clone(),
            outputs.current_readiness.clone(),
            outputs.current_tails.clone(),
            outputs.condition_authority.clone(),
            outputs.operative_conditions.clone(),
            outputs.input_scopes.clone(),
            outputs.allocation_events.clone(),
        )
    })
}

/// tests/test_project_query_result.py::test_completed_roots_reject_equal_looking_foreign_grafts
///
/// Type-enforced: `replace(roots, verification=|completion=|effective_outputs=...)` and
/// `replace(completed, semantic_result=|diagnostics=...)` name `init=False` fields;
/// `_ProjectCompletedSemanticRoots::new(ast, shadows, semantic_result)` and
/// `ProjectConcreteCompletedSemanticResult::new(ast, roots, requests)` derive them. The overlay's
/// foreign grafts and `replace(local)` are ported.
#[test]
fn test_completed_roots_reject_equal_looking_foreign_grafts() {
    let mut ast = Ast::new();
    let (_p, local) = sm::completed_in(&mut ast, "query_result_positive", POSITIVE_SOURCE, &[]);
    let (_f, other) = sm::completed_in(&mut ast, "query_result_foreign", POSITIVE_SOURCE, &[]);
    assert!(!Arc::ptr_eq(&local.semantic_result, &other.semantic_result));
    assert!(!Arc::ptr_eq(&local.verification, &other.verification));
    assert!(!Arc::ptr_eq(&local.completion, &other.completion));
    assert!(!Arc::ptr_eq(
        &local.effective_outputs,
        &other.effective_outputs
    ));
    // `replace(local.effective_outputs)`: an equal-looking distinct overlay.
    let same = outputs_with(&ast, &local.effective_outputs, None, None).expect("an overlay");
    assert!(!Arc::ptr_eq(&same, &local.effective_outputs));

    assert_py_err!(
        outputs_with(
            &ast,
            &local.effective_outputs,
            Some(other.effective_outputs.joined_qualifies.clone()),
            None
        ),
        ValueError,
        "Slice-7|exact"
    );
    assert_py_err!(
        outputs_with(
            &ast,
            &local.effective_outputs,
            None,
            Some(other.effective_outputs.entries.clone())
        ),
        ValueError,
        "exact|owner-local"
    );

    let exact = ProjectConcreteCompletedSemanticResult::new(&ast, local.roots.clone(), Vec::new());
    assert!(Arc::ptr_eq(&exact.roots, &local.roots));
    assert!(Arc::ptr_eq(&exact.semantic_result, &local.semantic_result));
    assert!(Arc::ptr_eq(&exact.verification, &local.verification));
    assert!(Arc::ptr_eq(&exact.completion, &local.completion));
    assert!(Arc::ptr_eq(
        &exact.effective_outputs,
        &local.effective_outputs
    ));
}

/// `replace(replay, let_scope=..., predicate_expressions=...)`, then the replay's checks.
fn replay_with(
    ast: &Ast,
    replay: &ProjectConcreteNoJoinReplay,
    let_scope: Arc<ProjectRelationLetScopeFacts>,
    predicate_expressions: Vec<Arc<ProjectRelationshipPredicateExpression>>,
) -> Result<Arc<ProjectConcreteNoJoinReplay>, PyError> {
    let forged = ProjectConcreteNoJoinReplay {
        owner: replay.owner.clone(),
        replay_root: replay.replay_root.clone(),
        base_entry: replay.base_entry.clone(),
        upstream_entry: replay.upstream_entry.clone(),
        semantic_facts: replay.semantic_facts.clone(),
        input_schema: replay.input_schema.clone(),
        let_scope,
        r#where: replay.r#where.clone(),
        mode: replay.mode,
        aggregate_readiness: replay.aggregate_readiness.clone(),
        base_state: replay.base_state.clone(),
        window_state: replay.window_state.clone(),
        window_outputs: replay.window_outputs.clone(),
        window_scope: replay.window_scope.clone(),
        clause_dependencies: replay.clause_dependencies.clone(),
        qualify: replay.qualify.clone(),
        predicate_expressions,
    };
    py_panic(|| ProjectConcreteNoJoinReplay::new(ast, forged))
}

/// `replace(node)`: a distinct copy of an AST node.
fn copied(ast: &mut Ast, raw: pietto_ast::ast_nodes::NodeId) -> pietto_ast::ast_nodes::NodeId {
    ast.replace_children(raw, &mut |_, child| child)
        .expect("a copy")
}

/// tests/test_project_query_result.py::test_no_join_predicate_lets_keep_normalized_typed_roots_and_aliases
#[test]
fn test_no_join_predicate_lets_keep_normalized_typed_roots_and_aliases() {
    let mut one = sm::completed(
        "query_result_no_join_lets",
        "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nrelationship Positive(row: Row):\n    row.id > 0\nquery result:\n    from rows\n    let keep = Positive(rows) and rows.id > 1\n    let alias = keep\n    let combined = alias and Positive(rows)\n    where combined\n    select:\n        id\n        accepted = alias\n",
    );
    assert!(one.completed.ok, "{:?}", one.completed.diagnostics);
    let Entry::ProjectCompletedEffectiveOutput(entry) = entry(&one.completed, "result") else {
        panic!("a completed output")
    };
    let ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(replay) = &entry.root else {
        panic!("a no-JOIN replay")
    };
    let scope = replay.let_scope.clone();
    assert_eq!(scope.status, ProjectLetScopeFactsStatus::Concrete);
    assert!(
        scope
            .binding_expressions
            .keys()
            .eq(["keep", "alias", "combined"])
    );
    let records: Vec<_> = (scope.bindings.iter())
        .flat_map(|binding| {
            (replay.predicate_expressions.iter())
                .filter(|record| record.context == binding.raw())
                .cloned()
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(records.len(), scope.bindings.len());
    let ast = &one.ast;
    let mut literals = Vec::new();
    for (binding, record) in scope.bindings.iter().zip(&records) {
        let name = &ast.get(*binding).name;
        let normalized = scope.binding_expressions[name];
        let value_type = &scope.value_types[name];
        assert!(Arc::ptr_eq(&record.owner, &entry.owner));
        assert_eq!(record.authored, ast.get(*binding).expression);
        assert_eq!(normalized, record.expression);
        assert_eq!(value_type.kind, ValueTypeKind::Known);
        assert_eq!(value_type.resolved_type.name, "Bool");
        assert!(Arc::ptr_eq(
            &scope.expression_value_types[&record.authored],
            value_type
        ));
        assert!(Arc::ptr_eq(
            &scope.expression_value_types[&normalized],
            value_type
        ));
        for node in pietto_semantic::semantic::inline_functions::_tree_nodes(ast, normalized.raw())
        {
            if ast.kind(node) == NodeKind::LiteralExpr {
                let literal = Expr::of(ast, node).expect("an expression");
                let Expr::LiteralExpr(id) = literal else {
                    unreachable!()
                };
                let LiteralValue::Int(value) = &ast.get(id).value else {
                    panic!("an int literal")
                };
                literals.push(value.decimal_unlimited());
                assert_eq!(
                    scope.expression_value_types[&literal].resolved_type.name,
                    "Int"
                );
            }
        }
    }
    assert_eq!(literals, ["0", "1", "0"]);
    let calls: Vec<usize> = records.iter().map(|record| record.calls.len()).collect();
    assert_eq!(calls, [1, 0, 1]);
    assert!(!Arc::ptr_eq(&records[0].calls[0], &records[2].calls[0]));
    let where_ = (replay.r#where.expression_analysis.clone()).expect("a WHERE analysis");
    assert!(Arc::ptr_eq(&where_.let_scope, &scope));
    assert_eq!(
        where_
            .value_type
            .as_ref()
            .expect("a type")
            .resolved_type
            .name,
        "Bool"
    );
    let ProjectCompletedOutputSource::ProjectNoJoinScalarExpression(accepted) =
        &entry.fields[1].source
    else {
        panic!("a no-JOIN scalar expression")
    };
    assert!(Arc::ptr_eq(&accepted.let_scope, &scope));
    assert_eq!(
        accepted
            .value_type
            .as_ref()
            .expect("a type")
            .resolved_type
            .name,
        "Bool"
    );

    let first = scope.bindings[0];
    let overrides: Vec<(Id<LetBinding>, Expr)> = (scope.bindings.iter().copied())
        .zip(records.iter().map(|record| record.expression))
        .collect();
    let definition = scope.definition.clone().expect("a definition");
    let copy = one.ast.get(first).clone();
    let copy = one.ast.push(copy);
    let mut foreign = one.ast.get(first).clone();
    foreign.name = "foreign".to_owned();
    let foreign = one.ast.push(foreign);
    let mappings: Vec<IndexMap<Id<LetBinding>, Expr>> = vec![
        overrides
            .iter()
            .copied()
            .filter(|(b, _)| *b != first)
            .collect(),
        overrides.iter().rev().copied().collect(),
        (overrides.iter())
            .map(|(b, e)| (if *b == first { copy } else { *b }, *e))
            .collect(),
        (overrides.iter().copied())
            .chain([(foreign, records[0].expression)])
            .collect(),
    ];
    for mapping in &mappings {
        assert_py_err!(
            py_panic(|| build_project_relation_let_scope_facts(
                &one.ast,
                &definition,
                scope.input_schema.as_ref(),
                scope.upstream_definition.as_ref(),
                None,
                Some(mapping),
                &[],
            )),
            ValueError,
            "complete exact source order"
        );
    }
    let first_name = one.ast.get(first).name.clone();
    let normalized = scope.binding_expressions[&first_name];
    let copy = copied(&mut one.ast, normalized.raw());
    let copy = Expr::of(&one.ast, copy).expect("an expression");
    let ast = &one.ast;
    let expressions: Vec<IndexMap<String, Expr>> = vec![
        (scope.binding_expressions.iter())
            .filter(|(name, _)| **name != first_name)
            .map(|(name, value)| (name.clone(), *value))
            .collect(),
        {
            let mut changed = scope.binding_expressions.clone();
            changed.insert(first_name.clone(), ast.get(first).expression);
            changed
        },
        {
            let mut changed = scope.binding_expressions.clone();
            changed.insert(first_name.clone(), copy);
            changed
        },
    ];
    for binding_expressions in expressions {
        let forged = Arc::new(ProjectRelationLetScopeFacts {
            binding_expressions,
            ..(*scope).clone()
        });
        assert_py_err!(
            replay_with(ast, replay, forged, replay.predicate_expressions.clone()),
            ValueError,
            "exact LET normalization"
        );
    }
    assert_py_err!(
        replay_with(ast, replay, scope.clone(), Vec::new()),
        ValueError,
        "exact LET normalization"
    );
}

/// `replace(record, failed_calls=..., diagnostics=...)`, then `__post_init__`.
fn record_with(
    ast: &Ast,
    record: &ProjectRelationshipPredicateExpression,
    failed_calls: Vec<
        Arc<pietto_semantic::semantic::relationship_predicates::RelationshipCallFailure>,
    >,
    diagnostics: Vec<Arc<pietto_diag::errors::Diagnostic>>,
) -> Result<(), PyError> {
    let forged = ProjectRelationshipPredicateExpression {
        owner: record.owner.clone(),
        context: record.context,
        authored: record.authored,
        expression: record.expression,
        calls: record.calls.clone(),
        argument_bindings: record.argument_bindings.clone(),
        diagnostics,
        failed_calls,
        any_expressions: record.any_expressions.clone(),
        any_bindings: record.any_bindings.clone(),
        parent: record.parent.clone(),
    };
    py_panic(|| forged.__post_init__(ast))
}

/// tests/test_project_query_result.py::test_failed_relationship_subtree_keeps_only_its_exact_call_errors
#[test]
fn test_failed_relationship_subtree_keeps_only_its_exact_call_errors() {
    let mut one = sm::completed(
        "query_result_failed_subtree",
        "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nrelationship Broken(row: Row):\n    row.missing > 0\nquery q:\n    from rows\n    let current = rows\n    inner join current on Broken(current) and Broken(rows)\n    select:\n        id = rows.id\n",
    );
    let [condition] = &sm::conditions(&one.completed)[..] else {
        panic!("one condition")
    };
    let record = (condition.environment.predicate_expression.clone()).expect("a record");
    assert!(record.calls.is_empty());
    let [first, second] = &record.failed_calls[..] else {
        panic!("two failures")
    };
    let view = select_project_predicate_expression(
        &mut one.ast,
        std::slice::from_ref(&record),
        &record.owner,
        Expr::CallExpr(first.call),
    )
    .expect("a view");
    assert!(Arc::ptr_eq(
        view.parent.as_ref().expect("a parent"),
        &record
    ));
    assert!(view.calls.is_empty());
    let [failure] = &view.failed_calls[..] else {
        panic!("one failure")
    };
    assert!(failure.call == first.call && Expr::CallExpr(failure.expression) == view.expression);
    assert_eq!(view.diagnostics.len(), 1);
    assert!(Arc::ptr_eq(&view.diagnostics[0], &first.diagnostics[0]));
    assert!((view.diagnostics.iter()).all(|item| !Arc::ptr_eq(item, &second.diagnostics[0])));
    let ast = &one.ast;
    assert_py_err!(
        record_with(ast, &view, vec![second.clone()], view.diagnostics.clone()),
        ValueError,
        "failure"
    );
    assert_py_err!(
        record_with(
            ast,
            &view,
            view.failed_calls.clone(),
            record.diagnostics.clone()
        ),
        ValueError,
        "failure"
    );
}

/// tests/test_project_query_result.py::test_limit_error_identity_dedup_and_equal_value_multiplicity_are_exact
///
/// The `diagnostic_matrix` fixture's `limit_bad` entry (`POSITIVE_SOURCE` plus that query).
#[test]
fn test_limit_error_identity_dedup_and_equal_value_multiplicity_are_exact() {
    let one = sm::completed(
        "query_result_limit_bad",
        &format!("{POSITIVE_SOURCE}{LIMIT_BAD}"),
    );
    let found = entry(&one.completed, "limit_bad");
    let Entry::ProjectEffectiveOutputCompletionTerminal(terminal) = &found else {
        panic!("a terminal entry")
    };
    let ProjectCompletionBlocker::ProjectNonConcreteRelationLimit(blocker) = &terminal.blocker
    else {
        panic!("a LIMIT blocker")
    };
    let retained = blocker.diagnostics[0].clone();
    assert_eq!(retained.code, "PIE-S2307");
    assert!(Arc::ptr_eq(&terminal.diagnostics[0], &retained));
    let raw = _diagnostics_from_carrier(&found, &mut _VisitedCarriers::default());
    assert_eq!(raw.iter().filter(|d| Arc::ptr_eq(d, &retained)).count(), 2);
    let projected = _entry_error_diagnostics(&found);
    assert_eq!(
        (projected.iter())
            .filter(|d| Arc::ptr_eq(d, &retained))
            .count(),
        1
    );

    let equal_but_distinct = Arc::new((*retained).clone());
    assert!(*equal_but_distinct == *retained && !Arc::ptr_eq(&equal_but_distinct, &retained));
    let foreign_blocker = Arc::new(ProjectNonConcreteRelationLimit {
        owner: blocker.owner.clone(),
        clause: blocker.clause,
        diagnostics: vec![equal_but_distinct.clone()],
    });
    let grafted = Entry::ProjectEffectiveOutputCompletionTerminal(Arc::new(
        ProjectEffectiveOutputCompletionTerminal {
            owner: terminal.owner.clone(),
            base_entry: terminal.base_entry.clone(),
            reason: terminal.reason,
            blocker: ProjectCompletionBlocker::ProjectNonConcreteRelationLimit(foreign_blocker),
            dependencies: terminal.dependencies.clone(),
            joined_qualify: terminal.joined_qualify.clone(),
            replay_root: terminal.replay_root.clone(),
            upstream_entry: terminal.upstream_entry.clone(),
            diagnostics: terminal.diagnostics.clone(),
            current_region: terminal.current_region.clone(),
            current_inputs: terminal.current_inputs.clone(),
            twin: terminal.twin.clone(),
            output: (),
        },
    ));
    let distinct = _entry_error_diagnostics(&grafted);
    assert!(Arc::ptr_eq(&distinct[0], &retained));
    assert!(Arc::ptr_eq(&distinct[1], &equal_but_distinct));
}

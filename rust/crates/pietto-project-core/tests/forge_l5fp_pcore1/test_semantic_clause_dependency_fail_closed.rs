//! `tests/test_semantic_clause_dependency_fail_closed.py`: the private aggregate/grouped clause
//! readiness (`build_project_aggregate_grouped_clause_readiness`) over normalized `models.pietto`
//! projects. Python's `monkeypatch` stubs of the finalizer, the group-key helper and
//! `_output_targets` feed the builder's seams (`_readiness_of_finalization`,
//! `_retained_group_keys`, `_readiness_of_evidence`) the same forged value; the counting and
//! forbidding halves are checked on the module source, as the Python tests check theirs.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, CapturedFieldExpr, Expr, Span};
use pietto_project_core::_project::aggregate_grouped_clause_facts::{
    _Evidence, _output_targets, _readiness_of_evidence, _readiness_of_finalization,
    _retained_evidence, _retained_group_keys, _satisfying_dependency_occurrences,
    _satisfying_traversal_is_supported, ProjectAggregateGroupedClauseReadiness,
    ProjectAggregateGroupedClauseReadinessReason as R,
    ProjectAggregateGroupedClauseReadinessStatus as S, ProjectRelationClauseDependencyFact,
    ProjectRelationClauseDependencyKind as K,
};
use pietto_project_core::_project::aggregate_grouped_schema::{
    ProjectAggregateGroupedSchemaFinalization, ProjectAnyGroupKeyFact, ProjectGroupKeySchemaFacts,
    build_project_aggregate_grouped_schema_finalization, build_project_group_key_schema_facts,
};
use pietto_project_core::_project::model::{
    ProjectRelationRowSchemaReason as RowReason, ProjectRelationRowSchemaState,
    ProjectRelationRowSchemaStatus as RowStatus, ProjectRowSchema,
};
use pietto_project_core::_project::row_dependency_graph::{
    ProjectRowDependencyGraphReason as GraphReason, ProjectRowDependencyGraphStatus as GraphStatus,
};
use pietto_project_core::_project::row_lineage::{
    ProjectRowLineageReason as LineageReason, ProjectRowLineageStatus as LineageStatus,
};
use pietto_project_core::py::{
    GroupByItemOrExpressionOrOrderItem as Source, ProjectAnyGroupKeyFactOrSelectItem as Target,
    TableDefOrQueryDef,
};
use pyvalue::PyStr;

use super::common::{Candidate, aggregate_body, fn_body, grouped_body, name_occurrences};

const HELPER_SOURCE: &str = include_str!("../../src/_project/aggregate_grouped_clause_facts.rs");

type Readiness = Arc<ProjectAggregateGroupedClauseReadiness>;

fn of_kind(result: &Readiness, kind: K) -> Vec<Arc<ProjectRelationClauseDependencyFact>> {
    (result.dependency_facts.iter())
        .filter(|fact| fact.kind == kind)
        .cloned()
        .collect()
}

fn fallback() -> PyStr {
    PyStr::from("models.pietto")
}

/// The builder with `build_project_group_key_schema_facts` replaced by `lambda **_: group_facts`.
fn readiness_with_group_facts(
    c: &mut Candidate,
    group_facts: Option<Arc<ProjectGroupKeySchemaFacts>>,
) -> Readiness {
    let finalization = build_project_aggregate_grouped_schema_finalization(
        &mut c.ast,
        &c.definition,
        &c.input_schema,
        &c.upstream,
        &fallback(),
        None,
        false,
        None,
    );
    assert_eq!(finalization.state.status, RowStatus::Concrete);
    let clause = rel!(c.ast, &c.definition, group_by_clause).expect("a group by");
    let (group_keys, missing, conflicting) = _retained_group_keys(
        &c.ast.get(clause).items,
        &c.input_schema,
        &finalization,
        None,
        group_facts,
    );
    let (outputs, output_missing, output_conflicting) =
        _output_targets(&c.ast, &c.definition, &finalization);
    let evidence = _Evidence {
        group_keys,
        outputs,
        missing: missing || output_missing,
        conflicting: conflicting || output_conflicting,
    };
    _readiness_of_evidence(
        &mut c.ast,
        &c.definition,
        &c.input_schema,
        &c.upstream,
        &finalization,
        &evidence,
        None,
    )
}

fn assert_failed(result: &Readiness, status: S, reason: R) {
    assert_eq!((result.status, result.reason), (status, reason));
    assert!(result.dependency_facts.is_empty());
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_valid_direct_construction_tuple_copy_freezing_and_identity
///
/// Frozen, slotted and tuple-copy halves: type-enforced (no attribute assignment on a shared
/// `Arc`, `Vec` fields are owned).
#[test]
fn test_valid_direct_construction_tuple_copy_freezing_and_identity() {
    let mut c = Candidate::new(
        "clause_valid",
        &grouped_body(Some("total > 0"), &["status asc"], Some("1")),
    );
    let result = c.readiness();
    let ast = &c.ast;
    let group_clause = rel!(ast, &c.definition, group_by_clause).expect("group by");
    let satisfying_clause = rel!(ast, &c.definition, satisfying_clause).expect("having");
    let order_clause = rel!(ast, &c.definition, order_by_clause).expect("order by");
    let select_items = rel!(ast, &c.definition, select_items).clone();
    let schema = result.finalization.state.schema.clone().expect("a schema");
    assert_eq!(result.status, S::Concrete);
    assert_eq!(result.reason, R::ClausesReady);
    assert!(result.limit_present);

    let copied = ProjectAggregateGroupedClauseReadiness::new(
        ast,
        c.definition.clone(),
        Arc::clone(&result.finalization),
        result.status,
        result.reason,
        result.dependency_facts.clone(),
        true,
        Vec::new(),
        None,
    )
    .expect("a copy");
    assert_eq!(copied.dependency_facts, result.dependency_facts);

    let [group_fact, satisfying_fact, order_fact] = &result.dependency_facts[..] else {
        panic!("three facts")
    };
    let Target::ProjectAnyGroupKeyFact(ProjectAnyGroupKeyFact::ProjectGroupKeyFact(key)) =
        &group_fact.target_occurrence
    else {
        panic!("a direct group-key fact")
    };
    assert_eq!(
        group_fact.source_occurrence,
        Source::GroupByItem(ast.get(group_clause).items[0])
    );
    assert_eq!(Source::GroupByItem(key.item), group_fact.source_occurrence);
    assert!(Arc::ptr_eq(&key.input_field, &group_fact.target_field));
    assert!(group_fact.aggregate_result_fact.is_none());
    assert_eq!(
        satisfying_fact.source_occurrence,
        Source::Expression(name_occurrences(ast, ast.get(satisfying_clause).expression)[0])
    );
    assert_eq!(
        satisfying_fact.target_occurrence,
        Target::SelectItem(select_items[1])
    );
    assert!(Arc::ptr_eq(
        &satisfying_fact.target_field,
        &schema.fields["total"]
    ));
    assert_eq!(
        satisfying_fact.aggregate_result_fact.as_ref(),
        Some(&result.finalization.aggregate_result_facts["total"])
    );
    assert_eq!(
        order_fact.source_occurrence,
        Source::OrderItem(ast.get(order_clause).items[0])
    );
    assert_eq!(
        order_fact.target_occurrence,
        Target::SelectItem(select_items[0])
    );
    assert!(order_fact.aggregate_result_fact.is_none());
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_malformed_direct_fact_and_readiness_construction_fail_closed
///
/// The string `kind`/`status`/`reason` variants are type-enforced (the Rust enums).
#[test]
fn test_malformed_direct_fact_and_readiness_construction_fail_closed() {
    let mut c = Candidate::new(
        "clause_malformed",
        &grouped_body(Some("total > 0"), &["status asc"], None),
    );
    let result = c.readiness();
    let [group_fact, satisfying_fact, order_fact] = &result.dependency_facts[..] else {
        panic!("three facts")
    };
    let schema = result.finalization.state.schema.clone().expect("a schema");
    let total_fact = result.finalization.aggregate_result_facts["total"].clone();
    {
        let ast = &c.ast;
        let malformed: Vec<Result<ProjectRelationClauseDependencyFact, pyvalue::PyError>> = vec![
            replace!(&**group_fact => ast; source_occurrence = order_fact.source_occurrence.clone()),
            replace!(&**group_fact => ast; target_occurrence = satisfying_fact.target_occurrence.clone()),
            replace!(&**group_fact => ast; target_field = Arc::clone(&schema.fields["total"])),
            replace!(&**group_fact => ast; aggregate_result_fact = Some(total_fact.clone())),
            replace!(&**satisfying_fact => ast; aggregate_result_fact = None),
            replace!(&**order_fact => ast; kind = K::GroupedOrderOutput, aggregate_result_fact = Some(total_fact.clone())),
        ];
        for forged in malformed {
            assert_py_err!(forged, ValueError);
        }
        let readiness = |status, reason, facts: Vec<_>, limit_present| {
            ProjectAggregateGroupedClauseReadiness::new(
                ast,
                c.definition.clone(),
                Arc::clone(&result.finalization),
                status,
                reason,
                facts,
                limit_present,
                Vec::new(),
                None,
            )
        };
        let facts = result.dependency_facts.clone();
        assert_py_err!(
            readiness(
                result.status,
                result.reason,
                facts[..facts.len() - 1].to_vec(),
                false
            ),
            ValueError
        );
        assert_py_err!(
            readiness(result.status, result.reason, facts.clone(), true),
            ValueError
        );
        assert_py_err!(
            readiness(S::Unknown, R::InvalidClauseExpression, facts.clone(), false),
            ValueError
        );
        for omitted in &facts {
            let incomplete: Vec<_> = (facts.iter())
                .filter(|fact| !Arc::ptr_eq(fact, omitted))
                .cloned()
                .collect();
            assert_py_err!(
                readiness(result.status, result.reason, incomplete, false),
                ValueError
            );
        }
        let mut duplicated = facts.clone();
        duplicated.push(Arc::clone(order_fact));
        assert_py_err!(
            readiness(result.status, result.reason, duplicated, false),
            ValueError
        );
    }

    // The other project lives in the same arena (an `Id` names a node of one arena only).
    let ast = std::mem::take(&mut c.ast);
    let other = Candidate::named(
        ast,
        "clause_malformed_other",
        &grouped_body(Some("total > 0"), &["status asc"], None),
        "candidate",
    );
    c.ast = other.ast;
    let ast = &c.ast;
    let other_clause = rel!(ast, &other.definition, satisfying_clause).expect("having");
    let other_name = name_occurrences(ast, ast.get(other_clause).expression)[0];
    let foreign_source = Arc::new(
        replace!(&**satisfying_fact => ast; source_occurrence = Source::Expression(other_name))
            .expect("a well-formed fact"),
    );
    let foreign_facts: Vec<_> = (result.dependency_facts.iter())
        .map(|fact| {
            if Arc::ptr_eq(fact, satisfying_fact) {
                Arc::clone(&foreign_source)
            } else {
                Arc::clone(fact)
            }
        })
        .collect();
    assert_py_err!(
        ProjectAggregateGroupedClauseReadiness::new(
            ast,
            c.definition.clone(),
            Arc::clone(&result.finalization),
            result.status,
            result.reason,
            foreign_facts,
            false,
            Vec::new(),
            None,
        ),
        ValueError,
        "outside"
    );
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_exactly_one_finalizer_and_exact_existing_group_helper_seam
///
/// The call counts (Q2 (a)): the builder names the finalizer once and no `analyze(`; the group
/// helper is named once on the default (no let scope) path, in `_retained_evidence`.
#[test]
fn test_exactly_one_finalizer_and_exact_existing_group_helper_seam() {
    let mut c = Candidate::new("clause_one_finalizer", &grouped_body(None, &[], None));
    assert_eq!(c.readiness().status, S::Concrete);
    let builder = fn_body(
        HELPER_SOURCE,
        "build_project_aggregate_grouped_clause_readiness",
    );
    assert_eq!(
        builder
            .matches("build_project_aggregate_grouped_schema_finalization(")
            .count(),
        1
    );
    assert!(!builder.contains("analyze("));
    let seam = fn_body(HELPER_SOURCE, "_readiness_of_finalization");
    assert!(!seam.contains("build_project_aggregate_grouped_schema_finalization("));
    let evidence = fn_body(HELPER_SOURCE, "_retained_evidence");
    assert_eq!(
        evidence
            .matches("build_project_group_key_schema_facts(")
            .count(),
        1
    );
    assert_eq!(
        HELPER_SOURCE
            .matches("build_project_group_key_schema_facts(")
            .count(),
        1
    );
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_non_concrete_finalization_is_mirrored_without_clause_inspection
///
/// The stubbed finalization goes to `_readiness_of_finalization`; the forbidden helpers are
/// reached only after its non-concrete return (checked on the source, Q2 (a)).
#[test]
fn test_non_concrete_finalization_is_mirrored_without_clause_inspection() {
    let cases = [
        (RowStatus::Unknown, RowReason::DuplicateOutputName),
        (RowStatus::Deferred, RowReason::AggregateOrGroupedDeferred),
        (
            RowStatus::Blocked,
            RowReason::ConflictingAggregateOrGroupedFacts,
        ),
    ];
    for (index, (status, reason)) in cases.into_iter().enumerate() {
        let mut c = Candidate::new(
            &format!("clause_non_concrete_{index}"),
            &grouped_body(Some("missing > 0"), &["missing desc"], Some("-1")),
        );
        let state = ProjectRelationRowSchemaState {
            status,
            schema: (status == RowStatus::Unknown).then(|| {
                Arc::new(ProjectRowSchema {
                    fields: IndexMap::new(),
                    is_unknown: true,
                })
            }),
            reason,
        };
        state.__post_init__().expect("a state");
        let finalization = Arc::new(
            ProjectAggregateGroupedSchemaFinalization::new(Arc::new(state), IndexMap::new(), None)
                .expect("a finalization"),
        );
        let result = _readiness_of_finalization(
            &mut c.ast,
            &c.definition,
            &c.input_schema,
            &c.upstream,
            &fallback(),
            &finalization,
            None,
            false,
        );
        assert!(Arc::ptr_eq(&result.finalization, &finalization));
        assert_eq!(result.finalization.state.reason, reason);
        assert_eq!(result.status.value(), status.value());
        assert_eq!(result.reason, R::SchemaFinalizationNonConcrete);
        assert!(result.dependency_facts.is_empty());
        assert!(!result.limit_present);
    }
    let seam = fn_body(HELPER_SOURCE, "_readiness_of_finalization");
    let mirrored = seam.find("return Arc::new(").expect("the mirrored return");
    for forbidden in [
        "_retained_evidence(",
        "_satisfying_facts(",
        "_grouped_order_facts(",
        "_no_group_order_reason(",
        "_valid_limit(",
    ] {
        assert!(
            seam.find(forbidden).is_none_or(|at| at > mirrored),
            "{forbidden}"
        );
    }
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_duplicate_output_duplicate_group_key_and_pure_grouping_skip_clauses
#[test]
fn test_duplicate_output_duplicate_group_key_and_pure_grouping_skip_clauses() {
    let cases = [
        (
            "query candidate:\n    from users\n    group by:\n        status\n    select:\n        duplicate = status\n        duplicate = count()\n    having:\n        duplicate > 0\n",
            RowReason::DuplicateOutputName,
        ),
        (
            "query candidate:\n    from users\n    group by:\n        status\n        users.status\n    select:\n        status\n        total = count()\n",
            RowReason::DuplicateGroupKey,
        ),
    ];
    for (index, (body, nested_reason)) in cases.into_iter().enumerate() {
        let result = Candidate::new(&format!("clause_duplicate_{index}"), body).readiness();
        assert_failed(&result, S::Unknown, R::SchemaFinalizationNonConcrete);
        assert_eq!(result.finalization.state.reason, nested_reason);
    }
    let pure = Candidate::new(
        "clause_pure",
        "query candidate:\n    from users\n    group by:\n        status\n    select:\n        status\n",
    )
    .readiness();
    assert_failed(&pure, S::Deferred, R::SchemaFinalizationNonConcrete);
    assert_eq!(
        pure.finalization.state.reason,
        RowReason::AggregateOrGroupedDeferred
    );
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_group_key_forms_source_order_exact_retained_facts_and_no_ancestry
///
/// The stub returns the retained facts themselves: `_retained_group_keys` gets them, so the
/// facts' targets are those objects. `let_ancestry`/`lineage` attributes: type-enforced.
#[test]
fn test_group_key_forms_source_order_exact_retained_facts_and_no_ancestry() {
    for kind in ["table", "query"] {
        let mut c = Candidate::new(
            &format!("clause_group_forms_{kind}"),
            &format!(
                "{kind} candidate:\n    from users\n    let direct = created_at\n    let middle = amount\n    let chained = middle\n    group by:\n        status\n        users.region\n        direct\n        chained\n    select:\n        status\n        renamed = users.region\n        created_at\n        total = count()\n"
            ),
        );
        let retained = build_project_group_key_schema_facts(
            &c.ast,
            &c.definition,
            &c.input_schema,
            &c.upstream,
            &fallback(),
        )
        .expect("retained group facts");
        let result = readiness_with_group_facts(&mut c, Some(Arc::clone(&retained)));
        let group_facts = of_kind(&result, K::GroupKeyInput);
        assert_eq!(result.status, S::Concrete);
        let clause = rel!(c.ast, &c.definition, group_by_clause).expect("group by");
        assert_eq!(group_facts.len(), 4);
        let sources: Vec<_> = group_facts
            .iter()
            .map(|f| f.source_occurrence.clone())
            .collect();
        let items: Vec<_> = (c.ast.get(clause).items.iter())
            .map(|item| Source::GroupByItem(*item))
            .collect();
        assert_eq!(sources, items);
        for (fact, key) in group_facts.iter().zip(&retained.group_keys) {
            let Target::ProjectAnyGroupKeyFact(target) = &fact.target_occurrence else {
                panic!("a group-key target")
            };
            assert!(target.is(key));
            assert!(Arc::ptr_eq(&fact.target_field, &key.key_field()));
            assert!(fact.aggregate_result_fact.is_none());
        }
        let identities: Vec<String> = retained
            .group_keys
            .iter()
            .map(|k| k.field_identity())
            .collect();
        assert_eq!(identities, ["status", "region", "created_at", "amount"]);
        let schema = result.finalization.state.schema.clone().expect("a schema");
        assert!(!schema.fields.contains_key("amount"));
        // The unstubbed builder retains equal facts.
        assert_eq!(c.readiness().dependency_facts, result.dependency_facts);
    }
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_each_direct_group_key_family_is_ready
#[test]
fn test_each_direct_group_key_family_is_ready() {
    for (index, group_key) in ["status", "users.status", "key", "chained"]
        .into_iter()
        .enumerate()
    {
        let lets = if matches!(group_key, "key" | "chained") {
            "    let key = status\n    let chained = key\n"
        } else {
            ""
        };
        let mut c = Candidate::new(
            &format!("clause_family_{index}"),
            &format!(
                "query candidate:\n    from users\n{lets}    group by:\n        {group_key}\n    select:\n        status\n        total = count()\n"
            ),
        );
        let result = c.readiness();
        let fact = &result.dependency_facts[0];
        assert_eq!(result.status, S::Concrete);
        let clause = rel!(c.ast, &c.definition, group_by_clause).expect("group by");
        let Target::ProjectAnyGroupKeyFact(ProjectAnyGroupKeyFact::ProjectGroupKeyFact(key)) =
            &fact.target_occurrence
        else {
            panic!("a direct group-key fact")
        };
        assert_eq!(fact.kind, K::GroupKeyInput);
        assert_eq!(
            fact.source_occurrence,
            Source::GroupByItem(c.ast.get(clause).items[0])
        );
        assert_eq!(key.field_identity, "status");
    }
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_unavailable_or_wrongly_qualified_group_key_never_produces_clause_facts
#[test]
fn test_unavailable_or_wrongly_qualified_group_key_never_produces_clause_facts() {
    for (index, group_key) in ["missing", "wrong.status"].into_iter().enumerate() {
        let result = Candidate::new(
            &format!("clause_unavailable_{index}"),
            &format!(
                "query candidate:\n    from users\n    group by:\n        {group_key}\n    select:\n        total = count()\n"
            ),
        )
        .readiness();
        assert_failed(&result, S::Unknown, R::SchemaFinalizationNonConcrete);
    }
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_satisfying_output_dependencies_are_left_to_right_exact_and_atomic
#[test]
fn test_satisfying_output_dependencies_are_left_to_right_exact_and_atomic() {
    let mut c = Candidate::new(
        "clause_satisfying_ltr",
        "query candidate:\n    from users\n    group by:\n        status\n    select:\n        label = status\n        total = count()\n    having:\n        (total > 0) and (label == \"open\")\n",
    );
    let result = c.readiness();
    let facts = of_kind(&result, K::SatisfyingOutput);
    let ast = &c.ast;
    let clause = rel!(ast, &c.definition, satisfying_clause).expect("having");
    let names: Vec<_> = (name_occurrences(ast, ast.get(clause).expression).into_iter())
        .map(Source::Expression)
        .collect();
    let select_items = rel!(ast, &c.definition, select_items);
    assert_eq!(result.status, S::Concrete);
    let sources: Vec<_> = facts.iter().map(|f| f.source_occurrence.clone()).collect();
    assert_eq!(sources, names);
    let targets: Vec<_> = facts.iter().map(|f| f.target_occurrence.clone()).collect();
    assert_eq!(
        targets,
        [
            Target::SelectItem(select_items[1]),
            Target::SelectItem(select_items[0])
        ]
    );
    let fields: Vec<&str> = facts.iter().map(|f| f.target_field.name.as_str()).collect();
    assert_eq!(fields, ["total", "label"]);
    assert_eq!(
        facts[0].aggregate_result_fact.as_ref(),
        Some(&result.finalization.aggregate_result_facts["total"])
    );
    assert!(facts[1].aggregate_result_fact.is_none());
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_satisfying_alias_group_key_and_aggregate_target_matrix
#[test]
fn test_satisfying_alias_group_key_and_aggregate_target_matrix() {
    let cases = [
        ("status", "status == \"open\"", "status"),
        ("label = status", "label == \"open\"", "label"),
        ("status", "total > 0", "total"),
    ];
    for (index, (projection, predicate, target_name)) in cases.into_iter().enumerate() {
        let mut c = Candidate::new(
            &format!("clause_alias_{index}"),
            &format!(
                "query candidate:\n    from users\n    group by:\n        status\n    select:\n        {projection}\n        total = count()\n    having:\n        {predicate}\n"
            ),
        );
        let result = c.readiness();
        let satisfying = of_kind(&result, K::SatisfyingOutput);
        assert_eq!(satisfying.len(), 1);
        assert_eq!(satisfying[0].target_field.name, target_name);
        let Target::SelectItem(item) = satisfying[0].target_occurrence else {
            panic!("a select-item target")
        };
        assert!(rel!(c.ast, &c.definition, select_items).contains(&item));
    }
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_satisfying_bool_literal_has_no_dependency_fact
#[test]
fn test_satisfying_bool_literal_has_no_dependency_fact() {
    let result = Candidate::new("clause_bool", &grouped_body(Some("True"), &[], None)).readiness();
    assert_eq!(result.status, S::Concrete);
    let kinds: Vec<K> = result.dependency_facts.iter().map(|f| f.kind).collect();
    assert_eq!(kinds, [K::GroupKeyInput]);
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_satisfying_first_target_dedupe_retains_first_source_occurrence
///
/// Python's `replace(result, ...)` does not copy the `_construction` init-var: the Rust clone
/// drops `occurrence_facts` and `satisfying` the same way.
#[test]
fn test_satisfying_first_target_dedupe_retains_first_source_occurrence() {
    let mut c = Candidate::new(
        "clause_first_target",
        &grouped_body(Some("(total > 0) and (total < 10)"), &[], None),
    );
    let result = c.readiness();
    let ast = &c.ast;
    let clause = rel!(ast, &c.definition, satisfying_clause).expect("having");
    let names = name_occurrences(ast, ast.get(clause).expression);
    let select_items = rel!(ast, &c.definition, select_items);
    let satisfying = of_kind(&result, K::SatisfyingOutput);
    assert_eq!(names.len(), 2);
    assert_eq!(satisfying.len(), 1);
    assert_eq!(
        satisfying[0].source_occurrence,
        Source::Expression(names[0])
    );
    assert_eq!(
        satisfying[0].target_occurrence,
        Target::SelectItem(select_items[1])
    );
    assert_eq!(result.satisfying.as_ref().expect("typing").clause, clause);
    let occurrence_facts = result.occurrence_facts.clone().expect("occurrences");
    let occurrences: Vec<_> = (occurrence_facts.iter())
        .filter(|fact| fact.kind == K::SatisfyingOutput)
        .cloned()
        .collect();
    assert_eq!(occurrences.len(), 2);
    for (fact, name) in occurrences.iter().zip(&names) {
        assert_eq!(fact.source_occurrence, Source::Expression(*name));
        assert_eq!(fact.target_occurrence, Target::SelectItem(select_items[1]));
    }
    assert!(Arc::ptr_eq(&occurrences[0], &satisfying[0]));

    let truncated = (
        occurrence_facts[..occurrence_facts.len() - 1].to_vec(),
        result.satisfying.clone(),
    );
    assert_py_err!(
        result.__post_init__(ast, Some(&truncated)),
        ValueError,
        "occurrence"
    );

    let mut derived = (*result).clone();
    derived.status = S::Unknown;
    derived.reason = R::InvalidClauseExpression;
    derived.dependency_facts = Vec::new();
    derived.occurrence_facts = None;
    derived.satisfying = None;
    derived
        .__post_init__(ast, None)
        .expect("a derived readiness");
    assert!(result.satisfying.is_some() && result.occurrence_facts.is_some());
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_satisfying_aggregate_wrapped_row_let_matches_selected_output
#[test]
fn test_satisfying_aggregate_wrapped_row_let_matches_selected_output() {
    let mut c = Candidate::new(
        "clause_wrapped_let",
        "query candidate:\n    from users\n    let gross = amount + tax\n    group by:\n        status\n    select:\n        status\n        total = sum(gross)\n    having:\n        sum(gross) > 0\n",
    );
    let result = c.readiness();
    let satisfying = of_kind(&result, K::SatisfyingOutput);
    assert_eq!(satisfying.len(), 1);
    let ast = &c.ast;
    let clause = rel!(ast, &c.definition, satisfying_clause).expect("having");
    let Expr::ComparisonExpr(comparison) = ast.get(clause).expression else {
        panic!("a comparison")
    };
    let left = ast.get(comparison).left;
    assert!(matches!(left, Expr::CallExpr(_)));
    assert_eq!(satisfying[0].source_occurrence, Source::Expression(left));
    assert_eq!(
        satisfying[0].target_occurrence,
        Target::SelectItem(rel!(ast, &c.definition, select_items)[1])
    );
    assert_eq!(satisfying[0].target_field.name, "total");
    assert_eq!(
        satisfying[0].aggregate_result_fact.as_ref(),
        Some(&result.finalization.aggregate_result_facts["total"])
    );
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_satisfying_failure_classification_has_no_partial_facts
#[test]
fn test_satisfying_failure_classification_has_no_partial_facts() {
    let cases: [(&[&str], &str, &str, R); 7] = [
        (
            &["status"],
            "status",
            "missing > 0",
            R::UnavailableClauseDependency,
        ),
        (
            &["status"],
            "status",
            "amount > 0",
            R::InvalidClauseOutputReference,
        ),
        (
            &["status", "region"],
            "status",
            "region == \"east\"",
            R::InvalidClauseOutputReference,
        ),
        (
            &["status"],
            "label = status",
            "status == \"open\"",
            R::InvalidClauseOutputReference,
        ),
        (&["status"], "status", "total", R::InvalidClauseExpression),
        (
            &["status"],
            "status",
            "0 <= total <= 10",
            R::InvalidClauseExpression,
        ),
        (&["status"], "status", "None", R::InvalidClauseExpression),
    ];
    for (index, (group_items, projection, predicate, reason)) in cases.into_iter().enumerate() {
        let groups: String = group_items
            .iter()
            .map(|item| format!("        {item}\n"))
            .collect();
        let result = Candidate::new(
            &format!("clause_satisfying_fail_{index}"),
            &format!(
                "query candidate:\n    from users\n    group by:\n{groups}    select:\n        {projection}\n        total = count()\n    having:\n        {predicate}\n"
            ),
        )
        .readiness();
        assert_failed(&result, S::Unknown, reason);
    }
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_grouped_order_outputs_row_lets_direction_identity_and_first_dedupe
#[test]
fn test_grouped_order_outputs_row_lets_direction_identity_and_first_dedupe() {
    let mut c = Candidate::new(
        "clause_order_outputs",
        "query candidate:\n    from users\n    let region_key = users.region\n    let bucket = region_key\n    group by:\n        bucket\n    select:\n        renamed = users.region\n        total = count()\n    order by:\n        total desc\n        bucket asc\n        renamed desc\n        total asc\n",
    );
    let result = c.readiness();
    let order_facts = of_kind(&result, K::GroupedOrderOutput);
    let ast = &c.ast;
    let order = &ast
        .get(rel!(ast, &c.definition, order_by_clause).expect("order by"))
        .items;
    let select_items = rel!(ast, &c.definition, select_items);
    assert_eq!(result.status, S::Concrete);
    assert_eq!(order_facts.len(), 2);
    assert_eq!(
        order_facts[0].source_occurrence,
        Source::OrderItem(order[0])
    );
    assert_eq!(
        order_facts[1].source_occurrence,
        Source::OrderItem(order[1])
    );
    let directions: Vec<_> = order
        .iter()
        .map(|item| ast.get(*item).direction.clone())
        .collect();
    assert_eq!(
        directions,
        ["desc", "asc", "desc", "asc"].map(|d| Some(d.to_owned()))
    );
    assert_eq!(
        order_facts[0].target_occurrence,
        Target::SelectItem(select_items[1])
    );
    assert_eq!(order_facts[0].target_field.name, "total");
    assert_eq!(
        order_facts[0].aggregate_result_fact.as_ref(),
        Some(&result.finalization.aggregate_result_facts["total"])
    );
    assert_eq!(
        order_facts[1].target_occurrence,
        Target::SelectItem(select_items[0])
    );
    assert_eq!(order_facts[1].target_field.name, "renamed");
    assert!(order_facts[1].aggregate_result_fact.is_none());
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_grouped_order_row_let_uses_first_selected_identity_in_source_order
#[test]
fn test_grouped_order_row_let_uses_first_selected_identity_in_source_order() {
    let mut c = Candidate::new(
        "clause_order_first",
        "query candidate:\n    from users\n    let region_key = users.region\n    let bucket = region_key\n    group by:\n        bucket\n    select:\n        first = region\n        second = users.region\n        total = count()\n    order by:\n        bucket asc\n",
    );
    let result = c.readiness();
    let order_facts = of_kind(&result, K::GroupedOrderOutput);
    let ast = &c.ast;
    let order = &ast
        .get(rel!(ast, &c.definition, order_by_clause).expect("order by"))
        .items;
    assert_eq!(result.status, S::Concrete);
    assert_eq!(order_facts.len(), 1);
    assert_eq!(
        order_facts[0].source_occurrence,
        Source::OrderItem(order[0])
    );
    assert_eq!(
        order_facts[0].target_occurrence,
        Target::SelectItem(rel!(ast, &c.definition, select_items)[0])
    );
    assert_eq!(order_facts[0].target_field.name, "first");
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_grouped_order_failure_matrix_is_atomic_and_does_not_widen_qualifiers
#[test]
fn test_grouped_order_failure_matrix_is_atomic_and_does_not_widen_qualifiers() {
    let cases: [(&[&str], &str, R); 6] = [
        (&["status"], "missing desc", R::UnavailableClauseDependency),
        (
            &["status", "region"],
            "region asc",
            R::InvalidClauseOutputReference,
        ),
        (&["status"], "amount asc", R::InvalidClauseOutputReference),
        (&["status"], "sum(amount) desc", R::InvalidClauseExpression),
        (&["status"], "\"literal\" asc", R::InvalidClauseExpression),
        (&["status"], "users.status asc", R::InvalidClauseExpression),
    ];
    for (index, (group_items, order_item, reason)) in cases.into_iter().enumerate() {
        let groups: String = group_items
            .iter()
            .map(|item| format!("        {item}\n"))
            .collect();
        let result = Candidate::new(
            &format!("clause_order_fail_{index}"),
            &format!(
                "query candidate:\n    from users\n    group by:\n{groups}    select:\n        key_output = status\n        total = count()\n    order by:\n        {order_item}\n"
            ),
        )
        .readiness();
        assert_failed(&result, S::Unknown, reason);
    }
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_no_group_input_order_boundary_absent_valid_and_invalid
#[test]
fn test_no_group_input_order_boundary_absent_valid_and_invalid() {
    let absent = Candidate::new("clause_no_group_absent", &aggregate_body(&[], None)).readiness();
    assert_eq!(absent.status, S::Concrete);
    assert!(absent.dependency_facts.is_empty());
    let valid = Candidate::new(
        "clause_no_group_valid",
        &aggregate_body(&["amount desc", "users.status asc"], None),
    )
    .readiness();
    assert_failed(&valid, S::Deferred, R::UnsupportedClauseFamily);
    let cases = [
        ("missing desc", R::UnavailableClauseDependency),
        ("sum(amount) desc", R::InvalidClauseExpression),
    ];
    for (index, (order, reason)) in cases.into_iter().enumerate() {
        let invalid = Candidate::new(
            &format!("clause_no_group_invalid_{index}"),
            &aggregate_body(&[order], None),
        )
        .readiness();
        assert_failed(&invalid, S::Unknown, reason);
    }
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_limit_policy_c_accepts_absent_zero_positive_and_maximum
#[test]
fn test_limit_policy_c_accepts_absent_zero_positive_and_maximum() {
    for (index, limit) in [None, Some("0"), Some("1"), Some("9223372036854775807")]
        .into_iter()
        .enumerate()
    {
        let result = Candidate::new(
            &format!("clause_limit_ok_{index}"),
            &aggregate_body(&[], limit),
        )
        .readiness();
        assert_eq!(
            (result.status, result.reason),
            (S::Concrete, R::ClausesReady)
        );
        assert_eq!(result.limit_present, limit.is_some());
        assert!(result.dependency_facts.is_empty());
    }
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_limit_policy_c_rejects_all_non_exact_range_literals_atomically
#[test]
fn test_limit_policy_c_rejects_all_non_exact_range_literals_atomically() {
    for (index, limit) in ["-1", "True", "1.5", "\"1\"", "amount", "count()", "1 + 1"]
        .into_iter()
        .enumerate()
    {
        let result = Candidate::new(
            &format!("clause_limit_bad_{index}"),
            &aggregate_body(&[], Some(limit)),
        )
        .readiness();
        assert_failed(&result, S::Unknown, R::InvalidClauseExpression);
        assert!(result.limit_present);
    }
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_later_failures_remove_earlier_facts_and_category_precedence_is_fixed
#[test]
fn test_later_failures_remove_earlier_facts_and_category_precedence_is_fixed() {
    let result = Candidate::new(
        "clause_precedence",
        &grouped_body(Some("total > 0"), &["missing desc"], Some("-1")),
    )
    .readiness();
    assert_failed(&result, S::Unknown, R::UnavailableClauseDependency);
    for (index, satisfying) in [
        "(amount > 0) and (missing > 0)",
        "(missing > 0) and (amount > 0)",
    ]
    .into_iter()
    .enumerate()
    {
        let result = Candidate::new(
            &format!("clause_precedence_{index}"),
            &grouped_body(Some(satisfying), &["sum(amount) desc"], Some("-1")),
        )
        .readiness();
        assert_eq!(result.reason, R::UnavailableClauseDependency);
        assert!(result.dependency_facts.is_empty());
    }
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_missing_and_conflicting_retained_evidence_are_blocked_before_clauses
///
/// `_output_targets` stubbed to report `(missing, conflicting)`: the retained evidence with those
/// flags goes to `_readiness_of_evidence`.
#[test]
fn test_missing_and_conflicting_retained_evidence_are_blocked_before_clauses() {
    let cases = [
        (true, false, R::MissingRequiredClauseFact),
        (false, true, R::ConflictingClauseFacts),
        (true, true, R::MissingRequiredClauseFact),
    ];
    for (index, (missing, conflicting, reason)) in cases.into_iter().enumerate() {
        let mut c = Candidate::new(
            &format!("clause_blocked_{index}"),
            &grouped_body(Some("missing > 0"), &["missing desc"], Some("-1")),
        );
        let finalization = build_project_aggregate_grouped_schema_finalization(
            &mut c.ast,
            &c.definition,
            &c.input_schema,
            &c.upstream,
            &fallback(),
            None,
            false,
            None,
        );
        let retained = _retained_evidence(
            &c.ast,
            &c.definition,
            &c.input_schema,
            &c.upstream,
            &fallback(),
            &finalization,
            None,
            false,
        );
        let (outputs, _, _) = _output_targets(&c.ast, &c.definition, &finalization);
        let evidence = _Evidence {
            group_keys: retained.group_keys.clone(),
            outputs,
            missing,
            conflicting,
        };
        let result = _readiness_of_evidence(
            &mut c.ast,
            &c.definition,
            &c.input_schema,
            &c.upstream,
            &finalization,
            &evidence,
            None,
        );
        assert_failed(&result, S::Blocked, reason);
    }
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_missing_and_malformed_retained_group_facts_are_distinct_blocked_outcomes
#[test]
fn test_missing_and_malformed_retained_group_facts_are_distinct_blocked_outcomes() {
    let mut c = Candidate::new(
        "clause_group_facts",
        "query candidate:\n    from users\n    group by:\n        status\n        region\n    select:\n        status\n        total = count()\n",
    );
    let retained = build_project_group_key_schema_facts(
        &c.ast,
        &c.definition,
        &c.input_schema,
        &c.upstream,
        &fallback(),
    )
    .expect("retained group facts");
    let missing = readiness_with_group_facts(&mut c, None);
    assert_failed(&missing, S::Blocked, R::MissingRequiredClauseFact);
    let mut malformed = (*retained).clone();
    malformed.group_keys = retained.group_keys.iter().rev().cloned().collect();
    let conflicting = readiness_with_group_facts(&mut c, Some(Arc::new(malformed)));
    assert_failed(&conflicting, S::Blocked, R::ConflictingClauseFacts);
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_arbitrary_helper_exception_is_not_swallowed
///
/// Q2 (a): a panic in a helper propagates (Rust has no seam to raise one); the module catches
/// none, as Python's source has no `except Exception`.
#[test]
fn test_arbitrary_helper_exception_is_not_swallowed() {
    let mut c = Candidate::new("clause_no_swallow", &grouped_body(None, &[], None));
    assert_eq!(c.readiness().status, S::Concrete);
    for forbidden in ["catch_unwind", "panic::", "set_hook"] {
        assert!(!HELPER_SOURCE.contains(forbidden), "{forbidden}");
    }
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_table_query_source_and_relation_upstream_parity
#[test]
fn test_table_query_source_and_relation_upstream_parity() {
    use pietto_ast::ast_nodes::Definition;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as SymbolDef;
    for kind in ["table", "query"] {
        for upstream in ["source", "relation"] {
            let relations = if upstream == "source" {
                format!(
                    "{kind} candidate:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\n"
                )
            } else {
                format!(
                    "table base:\n    from users\n    select:\n        status\n        amount\n{kind} candidate:\n    from base\n    group by:\n        status\n    select:\n        status\n        total = count()\n"
                )
            };
            let mut c = Candidate::new(&format!("clause_parity_{kind}_{upstream}"), &relations);
            let result = c.readiness();
            assert_eq!(result.status, S::Concrete);
            if upstream == "source" {
                assert!(matches!(
                    c.upstream.definition,
                    SymbolDef::Definition(Definition::SourceDef(_))
                ));
            } else {
                assert!(matches!(
                    c.upstream.definition,
                    SymbolDef::Definition(Definition::TableDef(_))
                ));
                assert_eq!(
                    result.finalization.state.reason,
                    RowReason::RelationUpstreamConcrete
                );
            }
        }
    }
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_aggregate_grouped_production_persists_graph_lineage_and_activates_downstream
#[test]
fn test_aggregate_grouped_production_persists_graph_lineage_and_activates_downstream() {
    use pietto_project::_project::json_v2::{
        project_check_result_to_json_dict, render_project_json_document,
    };
    let mut ast = Ast::new();
    let (_project, parsed, semantic) = super::common::normalized_in(
        &mut ast,
        "clause_production",
        "query aggregate_only:\n    from users\n    select:\n        total = count()\nquery grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\nquery pure_grouping:\n    from users\n    group by:\n        status\n    select:\n        status\nquery downstream:\n    from grouped\n    select:\n        total\n",
    );
    assert!(semantic.diagnostics.is_empty());
    let model = semantic.model.as_deref().expect("a model");
    let def = |name| crate::forge::derived_definition(&ast, &parsed, name);
    let (aggregate_only, grouped, pure_grouping, downstream) = (
        def("aggregate_only"),
        def("grouped"),
        def("pure_grouping"),
        def("downstream"),
    );
    let keys: Vec<&TableDefOrQueryDef> = model.relation_aggregate_result_facts.keys().collect();
    assert_eq!(keys, [&aggregate_only, &grouped]);
    for (definition, expected) in [
        (&aggregate_only, &["total"][..]),
        (&grouped, &["status", "total"][..]),
    ] {
        let state = &model.relation_row_schema_states[definition];
        assert_eq!(state.status, RowStatus::Concrete);
        assert_eq!(state.reason, RowReason::DirectSourceConcrete);
        let schema = state.schema.as_ref().expect("a schema");
        assert!(Arc::ptr_eq(schema, &model.relation_row_schemas[definition]));
        assert!(schema.fields.keys().eq(expected.iter().copied()));
        assert!(
            model.relation_aggregate_result_facts[definition]
                .keys()
                .eq(["total"])
        );
        let graph = &model.relation_row_dependency_graphs[definition];
        assert_eq!(graph.status, GraphStatus::Concrete);
        assert_eq!(graph.reason, GraphReason::DirectSourceConcrete);
        assert!(!graph.edges.is_empty());
        let lineage = &model.relation_row_lineages[definition];
        assert_eq!(lineage.status, LineageStatus::Concrete);
        assert_eq!(lineage.reason, LineageReason::DirectSourceConcrete);
        assert!(!lineage.facts.is_empty());
    }
    let pure_state = &model.relation_row_schema_states[&pure_grouping];
    assert!(!model.relation_row_schemas.contains_key(&pure_grouping));
    assert!(
        !model
            .relation_aggregate_result_facts
            .contains_key(&pure_grouping)
    );
    assert_eq!(pure_state.status, RowStatus::Deferred);
    assert_eq!(pure_state.reason, RowReason::AggregateOrGroupedDeferred);
    let pure_graph = &model.relation_row_dependency_graphs[&pure_grouping];
    assert_eq!(pure_graph.status, GraphStatus::Deferred);
    assert_eq!(pure_graph.reason, GraphReason::AggregateOrGroupedDeferred);
    assert!(pure_graph.edges.is_empty());
    let pure_lineage = &model.relation_row_lineages[&pure_grouping];
    assert_eq!(pure_lineage.status, LineageStatus::Deferred);
    assert_eq!(
        pure_lineage.reason,
        LineageReason::AggregateOrGroupedDeferred
    );
    assert!(pure_lineage.facts.is_empty());

    let downstream_state = &model.relation_row_schema_states[&downstream];
    assert_eq!(downstream_state.status, RowStatus::Concrete);
    assert_eq!(downstream_state.reason, RowReason::RelationUpstreamConcrete);
    let downstream_schema = downstream_state.schema.as_ref().expect("a schema");
    assert!(Arc::ptr_eq(
        downstream_schema,
        &model.relation_row_schemas[&downstream]
    ));
    assert!(downstream_schema.fields.keys().eq(["total"]));
    let graph = &model.relation_row_dependency_graphs[&downstream];
    assert_eq!(graph.reason, GraphReason::RelationUpstreamConcrete);
    assert!(!graph.edges.is_empty());
    let lineage = &model.relation_row_lineages[&downstream];
    assert_eq!(lineage.reason, LineageReason::RelationUpstreamConcrete);
    assert!(!lineage.facts.is_empty());

    let serialized = render_project_json_document(&project_check_result_to_json_dict(
        &parsed,
        &semantic.diagnostics,
        &IndexMap::new(),
    ));
    for name in [
        "ProjectRelationClauseDependencyFact",
        "ProjectAggregateGroupedClauseReadiness",
        "group_key_input",
        "satisfying_output",
        "grouped_order_output",
    ] {
        assert!(!serialized.contains(name), "{name}");
    }
}

fn unknown_expression() -> (Ast, Expr) {
    let mut ast = Ast::new();
    let unknown = ast.push(CapturedFieldExpr {
        span: Span {
            path: None,
            line: 1,
            column: 1,
            end_line: 1,
            end_column: 2,
            occurrence: 0,
        },
        capture: "c".into(),
        field: "f".into(),
        ordinal: 0,
    });
    (ast, Expr::CapturedFieldExpr(unknown))
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_unknown_satisfying_dependency_occurrences_fail_closed
///
/// Python's ad hoc `Expression` subclass: an expression kind outside `_KNOWN_EXPRESSIONS`.
#[test]
fn test_unknown_satisfying_dependency_occurrences_fail_closed() {
    let (ast, unknown) = unknown_expression();
    assert_py_err!(
        _satisfying_dependency_occurrences(&ast, unknown),
        ValueError,
        "Unsupported satisfying expression"
    );
}

/// tests/test_semantic_clause_dependency_fail_closed.py::test_unknown_satisfying_traversal_fails_closed
#[test]
fn test_unknown_satisfying_traversal_fails_closed() {
    let (ast, unknown) = unknown_expression();
    assert_py_err!(
        _satisfying_traversal_is_supported(&ast, unknown),
        ValueError,
        "Unsupported satisfying expression"
    );
}

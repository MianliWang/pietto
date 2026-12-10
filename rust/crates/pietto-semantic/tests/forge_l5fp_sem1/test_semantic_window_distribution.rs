//! `tests/test_semantic_window_distribution.py`: distribution facts from
//! `analyze_window_expression`, carriers constructed from parts of valid
//! facts, and a context, a dropped alias or a second window grafted into a
//! copy of the parsed relation.

use std::sync::Arc;

use pietto_semantic::semantic::window_semantics as ws;

use crate::forge_l5fp_sem1::common::{
    Context, Direct, duplicate_window, graft_context, replaced, window_call, window_prefix,
    window_query,
};
use crate::{assert_py_err, forge};

const FIELDS: &str = "    id: Int\n    observed_at: Timestamp\n    label: Text\n";
const FUNCTIONS: [&str; 3] = ["percent_rank", "cume_dist", "ntile"];

fn direct(function_name: &str, order: &str) -> Direct {
    let source = window_prefix(FIELDS)
        + &window_query(
            "ranked",
            "ranking_value",
            &window_call(function_name),
            &[],
            &[order],
        );
    Direct::new(&source, "slice9.pietto")
}

fn distribution_fact(
    direct: &mut Direct,
    relation: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>,
) -> Arc<ws::DistributionWindowSemanticFact> {
    let result = direct
        .analyze(relation, relation, None, "slice9.pietto")
        .analysis();
    result
        .distribution_fact
        .clone()
        .expect("a distribution fact")
}

/// tests/test_semantic_window_distribution.py::test_distribution_window_semantic_fact_shape_is_frozen_and_exact
///
/// The field set is an exhaustive struct pattern (a field added or removed
/// stops the build); frozen, slots and `kw_only` are type-enforced (`Arc`,
/// struct literals); `hash(fact) == hash(fact)` holds.
#[test]
fn test_distribution_window_semantic_fact_shape_is_frozen_and_exact() {
    let mut direct = direct("percent_rank", "observed_at");
    let relation = direct.last();
    let fact = distribution_fact(&mut direct, relation);
    let ws::DistributionWindowSemanticFact {
        semantic_fact: _,
        distribution_policy: _,
        ranking_fact: _,
        bucket_count: _,
    } = &*fact;
    assert_eq!(forge::hash_of(&fact), forge::hash_of(&fact));
}

/// tests/test_semantic_window_distribution.py::test_distribution_window_semantic_fact_malformed_matrix_fails_closed
///
/// The three canonical facts are built in one file (three queries), as one
/// arena holds every node the constructor reads. Cases 0-3 (`object()` for
/// the core or the ranking fact, a string policy, `True` as bucket count)
/// are type-enforced (`Arc<..>`, `DistributionWindowPolicy`, `Option<i64>`).
#[test]
fn test_distribution_window_semantic_fact_malformed_matrix_fails_closed() {
    use ws::DistributionWindowPolicy::{BalancedBuckets, CumulativeDistribution, PercentRank};
    use ws::RankingAdvancePolicy::{DensePeerRank, GappedPeerRank};
    let source = window_prefix(FIELDS)
        + &window_query(
            "percent",
            "ranking_value",
            "percent_rank()",
            &[],
            &["observed_at"],
        )
        + &window_query(
            "cume",
            "ranking_value",
            "cume_dist()",
            &[],
            &["observed_at"],
        )
        + &window_query("ntile", "ranking_value", "ntile(4)", &[], &["observed_at"]);
    let mut direct = Direct::new(&source, "slice9.pietto");
    let [percent, cume, ntile] = ["percent", "cume", "ntile"].map(|name| {
        let relation = direct.query(name);
        distribution_fact(&mut direct, relation)
    });
    let ranking = |semantic_fact: &Arc<ws::WindowExpressionSemanticFact>, policy| {
        let fact = ws::RankingWindowSemanticFact {
            semantic_fact: Arc::clone(semantic_fact),
            advance_policy: policy,
        };
        fact.__post_init__(&direct.ast)
            .expect("a valid ranking fact");
        Arc::new(fact)
    };
    let dense_ranking = ranking(&percent.semantic_fact, DensePeerRank);
    let cume_gapped = ranking(&cume.semantic_fact, GappedPeerRank);
    let cases = [
        (&percent, PercentRank, None, None),
        (&percent, PercentRank, Some(&dense_ranking), None),
        (
            &percent,
            PercentRank,
            percent.ranking_fact.as_ref(),
            Some(1),
        ),
        (&cume, PercentRank, Some(&cume_gapped), None),
        (&cume, CumulativeDistribution, Some(&cume_gapped), None),
        (&cume, CumulativeDistribution, None, Some(1)),
        (&percent, CumulativeDistribution, None, None),
        (&ntile, BalancedBuckets, Some(&dense_ranking), Some(4)),
        (&ntile, BalancedBuckets, None, None),
        (&ntile, BalancedBuckets, None, Some(0)),
        (&ntile, BalancedBuckets, None, Some(-1)),
        (&cume, BalancedBuckets, None, Some(4)),
    ];
    for (core, policy, ranking_fact, bucket_count) in cases {
        let fact = ws::DistributionWindowSemanticFact {
            semantic_fact: Arc::clone(&core.semantic_fact),
            distribution_policy: policy,
            ranking_fact: ranking_fact.cloned(),
            bucket_count: bucket_count.map(pyvalue::PyInt::from),
        };
        assert_py_err!(fact.__post_init__(&direct.ast), ValueError);
    }
}

/// tests/test_semantic_window_distribution.py::test_distribution_analysis_is_structurally_repeatable
#[test]
fn test_distribution_analysis_is_structurally_repeatable() {
    for case in 0..6 {
        let order = if case >= 3 {
            "rows.observed_at"
        } else {
            "observed_at"
        };
        let [first, second] = [(); 2].map(|()| {
            let mut direct = direct(FUNCTIONS[case % 3], order);
            let relation = direct.last();
            direct.analyze(relation, relation, None, "slice9.pietto")
        });
        let (first_fact, second_fact) = (first.analysis(), second.analysis());
        let first_fact = first_fact.distribution_fact.as_ref().expect("a fact");
        let second_fact = second_fact.distribution_fact.as_ref().expect("a fact");
        assert_eq!(first_fact, second_fact);
        assert_eq!(forge::hash_of(first_fact), forge::hash_of(second_fact));
        assert_eq!(first.values, second.values);
    }
}

/// tests/test_semantic_window_distribution.py::test_unsupported_distribution_clause_and_shape_uses_pie_s2103
///
/// Scenario 0 drops the window item's alias; scenario 2 grafts a `count()`
/// select item.
#[test]
fn test_unsupported_distribution_clause_and_shape_uses_pie_s2103() {
    for case in [0, 1, 2, 6, 7, 8] {
        let mut direct = direct(FUNCTIONS[case % 3], "observed_at");
        let original = direct.last();
        let relation = if case / 3 == 0 {
            let first = direct.ast.get(original).select_items[0];
            let item = replaced(&mut direct.ast, first, |item| item.alias = None);
            replaced(&mut direct.ast, original, |query| {
                query.select_items = vec![item]
            })
        } else {
            graft_context(&mut direct.ast, original, Context::Aggregate("count"))
        };
        direct
            .analyze(original, relation, Some(0), "slice9.pietto")
            .assert_unsupported("PIE-S2103");
    }
}

/// tests/test_semantic_window_distribution.py::test_distribution_group_aggregate_satisfying_and_let_contexts_fail_closed
#[test]
fn test_distribution_group_aggregate_satisfying_and_let_contexts_fail_closed() {
    let contexts = [
        Context::GroupBy("id"),
        Context::Aggregate("sum"),
        Context::Satisfying,
        Context::Let,
    ];
    for case in 0..12 {
        let mut direct = direct(FUNCTIONS[case % 3], "observed_at");
        let original = direct.last();
        let relation = graft_context(&mut direct.ast, original, contexts[case % 4]);
        direct
            .analyze(original, relation, Some(0), "slice9.pietto")
            .assert_unsupported("PIE-S2103");
    }
}

/// tests/test_semantic_window_distribution.py::test_distribution_multiple_nested_and_same_select_windows_fail_closed
#[test]
fn test_distribution_multiple_nested_and_same_select_windows_fail_closed() {
    for case in 0..6 {
        let mut direct = direct(FUNCTIONS[case % 3], "observed_at");
        let original = direct.last();
        let relation = duplicate_window(
            &mut direct.ast,
            original,
            &format!("distribution_value_{case}"),
        );
        let result = direct
            .analyze(original, relation, Some(case % 2), "slice9.pietto")
            .analysis();
        let fact = result
            .distribution_fact
            .as_ref()
            .expect("a distribution fact");
        assert_eq!(
            fact.semantic_fact.occurrence.selected_output_ordinal,
            i64::try_from(case % 2).expect("an ordinal")
        );
    }
}

// ---- l5tsem4 `port-crate` rows: the distribution registry and positive analyses ----

/// `_program(kind=..., call=..., order=(order,), upstream=..., before=..., after=...)`.
fn program(
    kind: &str,
    call: &str,
    order: &str,
    upstream: bool,
    before: &[&str],
    after: &[&str],
) -> String {
    let mut prefix = window_prefix(FIELDS);
    let input = if upstream {
        prefix += "table intermediate:\n    from rows\n    select:\n        id\n        observed_at\n        label\n";
        "intermediate"
    } else {
        "rows"
    };
    let mut lines = vec![
        format!("{kind} ranked:"),
        format!("    from {input}"),
        "    select:".to_owned(),
    ];
    lines.extend(before.iter().map(|value| format!("        {value}")));
    lines.push(format!("        ranking_value = {call} window("));
    lines.push("            order by".to_owned());
    lines.push(format!("                {order})"));
    lines.extend(after.iter().map(|value| format!("        {value}")));
    prefix + &lines.join("\n") + "\n"
}

/// `_distribution_call(function_name, bucket_count)`.
fn call(function_name: &str, bucket_count: i64) -> String {
    if function_name == "ntile" {
        format!("ntile({bucket_count})")
    } else {
        format!("{function_name}()")
    }
}

/// `_canonical_distribution_fact(...)`: the fact, the parsed file and the
/// relation's select-item count.
fn canonical(
    kind: &str,
    call: &str,
    qualified: bool,
    upstream: bool,
    before: &[&str],
    after: &[&str],
) -> (Arc<ws::DistributionWindowSemanticFact>, Direct, usize) {
    let input = if upstream { "intermediate" } else { "rows" };
    let order = if qualified {
        format!("{input}.observed_at")
    } else {
        "observed_at".to_owned()
    };
    let source = program(kind, call, &order, upstream, before, after);
    let mut direct = Direct::new(&source, "slice9.pietto");
    let (outcome, items) = if kind == "table" {
        let Some(pietto_ast::ast_nodes::Definition::TableDef(table)) =
            direct.ast.get(direct.script).definitions.last().copied()
        else {
            panic!("a table");
        };
        let items = direct.ast.get(table).select_items.len();
        (direct.analyze_table("slice9.pietto"), items)
    } else {
        let relation = direct.last();
        let items = direct.ast.get(relation).select_items.len();
        (
            direct.analyze(relation, relation, None, "slice9.pietto"),
            items,
        )
    };
    let fact = outcome
        .analysis()
        .distribution_fact
        .clone()
        .expect("a distribution fact");
    (fact, direct, items)
}

/// tests/test_semantic_window_distribution.py::test_identity_to_distribution_policy_signature_mapping_is_exact_and_ordered
#[test]
fn test_identity_to_distribution_policy_signature_mapping_is_exact_and_ordered() {
    use pietto_semantic::semantic::window_analysis::_DISTRIBUTION_FUNCTIONS;
    let rows = &*_DISTRIBUTION_FUNCTIONS;
    assert_eq!(rows.len(), 3);
    let expected = [
        ("percent_rank", ws::DistributionWindowPolicy::PercentRank),
        (
            "cume_dist",
            ws::DistributionWindowPolicy::CumulativeDistribution,
        ),
        ("ntile", ws::DistributionWindowPolicy::BalancedBuckets),
    ];
    for (row, (name, policy)) in rows.iter().zip(expected) {
        assert_eq!((row.0.name.as_str(), row.1), (name, policy));
        assert!(row.0.namespace.is_empty());
        assert_eq!(row.0.role.value(), "window_function");
    }
}

/// tests/test_semantic_window_distribution.py::test_distribution_signatures_are_exact
#[test]
fn test_distribution_signatures_are_exact() {
    use pietto_semantic::semantic::generic_compatibility::TypeExpression;
    use pietto_semantic::semantic::window_analysis::_DISTRIBUTION_FUNCTIONS;
    for (identity, _, signature, formula) in &*_DISTRIBUTION_FUNCTIONS {
        let ntile = identity.name == "ntile";
        assert!(signature.type_variables.is_empty());
        assert_eq!(signature.parameters.len(), usize::from(ntile));
        if ntile {
            let parameter = &signature.parameters[0];
            assert_eq!(parameter.position, 0);
            let TypeExpression::ConcreteTypeExpression(concrete) = &parameter.type_expression
            else {
                panic!("a concrete parameter type");
            };
            assert_eq!(concrete.logical_type.name, "Int");
            assert!(!parameter.optional);
        }
        let TypeExpression::ConcreteTypeExpression(result) = &signature.result else {
            panic!("a concrete result type");
        };
        assert_eq!(
            result.logical_type.name,
            if ntile { "Int" } else { "Float" }
        );
        assert!(Arc::ptr_eq(&formula.signature, signature));
    }
}

/// tests/test_semantic_window_distribution.py::test_distribution_signature_binding_returns_builtin_float_or_int
#[test]
fn test_distribution_signature_binding_returns_builtin_float_or_int() {
    use pietto_semantic::semantic::generic_compatibility::{
        SignatureBindingResult, bind_signature,
    };
    use pietto_semantic::semantic::model::TypeKind;
    use pietto_semantic::semantic::window_analysis::{
        _DISTRIBUTION_FUNCTIONS, _DISTRIBUTION_INT_RESULT_IDENTITY,
    };
    for (identity, _, signature, _) in &*_DISTRIBUTION_FUNCTIONS {
        let ntile = identity.name == "ntile";
        let arguments = if ntile {
            vec![Some(Arc::clone(&_DISTRIBUTION_INT_RESULT_IDENTITY))]
        } else {
            Vec::new()
        };
        let SignatureBindingResult::SignatureMatch(found) = bind_signature(signature, &arguments)
        else {
            panic!("a signature match");
        };
        assert_eq!(found.result_type.name, if ntile { "Int" } else { "Float" });
        assert_eq!(found.result_type.kind, TypeKind::Builtin);
        assert!(found.bindings.is_empty());
        assert!(found.omitted_positions.is_empty());
    }
}

/// tests/test_semantic_window_distribution.py::test_distribution_non_null_formulas_evaluate_exactly
#[test]
fn test_distribution_non_null_formulas_evaluate_exactly() {
    use pietto_semantic::semantic::model::EffectiveNullability;
    use pietto_semantic::semantic::nullability_formulas::{
        NullabilityEvaluationContext, NullabilityEvaluationResult, NullabilityFormula,
        evaluate_signature_result_nullability,
    };
    use pietto_semantic::semantic::window_analysis::_DISTRIBUTION_FUNCTIONS;
    for (identity, _, _, formula) in &*_DISTRIBUTION_FUNCTIONS {
        let nullability = if identity.name == "ntile" {
            vec![EffectiveNullability::NonNull]
        } else {
            Vec::new()
        };
        let context = NullabilityEvaluationContext::new(nullability, Vec::new()).expect("valid");
        let NullabilityEvaluationResult::NullabilityEvaluationMatch(found) =
            evaluate_signature_result_nullability(formula, &context)
        else {
            panic!("a match");
        };
        assert_eq!(found.value, EffectiveNullability::NonNull);
        assert!(matches!(
            formula.nullability,
            NullabilityFormula::NonNullFormula(_)
        ));
    }
}

/// tests/test_semantic_window_distribution.py::test_ntile_balanced_bucket_semantics_and_bucket_count_are_exact
#[test]
fn test_ntile_balanced_bucket_semantics_and_bucket_count_are_exact() {
    for bucket_count in [1, 2, 3, 4, 7, 8, 16, 31] {
        let (fact, direct, _) = canonical(
            "query",
            &call("ntile", bucket_count),
            false,
            false,
            &[],
            &[],
        );
        assert_eq!(
            fact.distribution_policy,
            ws::DistributionWindowPolicy::BalancedBuckets
        );
        assert_eq!(fact.bucket_count, Some(pyvalue::PyInt::from(bucket_count)));
        assert!(fact.ranking_fact.is_none());
        assert!(!fact.peer_sensitive());
        assert!(fact.peer_key(&direct.ast).is_empty());
        assert_eq!(fact.structural_order_key(&direct.ast).len(), 1);
    }
}

/// tests/test_semantic_window_distribution.py::test_distribution_supported_result_shape_is_exact
#[test]
fn test_distribution_supported_result_shape_is_exact() {
    use pietto_ast::ast_nodes::Expr;
    use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind};
    for case in 0..12 {
        let function_name = FUNCTIONS[case % 3];
        let qualified = (case / 3) % 2 == 1;
        let (fact, direct, _) = canonical(
            "query",
            &call(function_name, 4),
            qualified,
            case >= 6,
            &[],
            &[],
        );
        let semantic = &fact.semantic_fact;
        let value_type = semantic.result.value_type.as_ref().expect("a value type");
        assert_eq!(
            semantic.result.kind,
            ws::WindowResultAvailabilityKind::Concrete
        );
        assert_eq!(
            value_type.resolved_type.name,
            if function_name == "ntile" {
                "Int"
            } else {
                "Float"
            }
        );
        assert_eq!(value_type.resolved_type.kind, TypeKind::Builtin);
        assert_eq!(value_type.nullability, EffectiveNullability::NonNull);
        assert_eq!(fact.identity().name, function_name);
        assert_eq!(semantic.occurrence.relation_name, "ranked");
        assert_eq!(semantic.stage, ws::WindowExpressionStage::Window);
        let spec = direct.ast.get(semantic.expression).spec;
        assert!(direct.ast.get(spec).partition_by.is_empty());
        let key = fact.structural_order_key(&direct.ast);
        assert_eq!(key.len(), 1);
        assert_eq!(
            matches!(key[0], Expr::DottedNameExpr(_)),
            qualified,
            "case {case}"
        );
        assert_eq!(matches!(key[0], Expr::NameExpr(_)), !qualified);
    }
}

/// tests/test_semantic_window_distribution.py::test_distribution_table_query_direct_and_immediate_upstream_success
#[test]
fn test_distribution_table_query_direct_and_immediate_upstream_success() {
    for case in [3, 4, 5, 9, 10, 11] {
        let function_name = FUNCTIONS[case % 3];
        let (fact, direct, _) =
            canonical("table", &call(function_name, 4), false, case >= 6, &[], &[]);
        assert_eq!(fact.identity().name, function_name);
        assert_eq!(fact.structural_order_key(&direct.ast).len(), 1);
    }
}

/// tests/test_semantic_window_distribution.py::test_distribution_coexists_with_ordinary_outputs
#[test]
fn test_distribution_coexists_with_ordinary_outputs() {
    for case in 0..6 {
        let function_name = FUNCTIONS[case % 3];
        let (before, after) = if case < 3 {
            (["id"], ["label"])
        } else {
            (["copied_label = label"], ["id"])
        };
        let (fact, _, items) = canonical(
            "query",
            &call(function_name, 4),
            false,
            false,
            &before,
            &after,
        );
        assert_eq!(fact.semantic_fact.occurrence.selected_output_ordinal, 1);
        assert_eq!(items, 3);
    }
}

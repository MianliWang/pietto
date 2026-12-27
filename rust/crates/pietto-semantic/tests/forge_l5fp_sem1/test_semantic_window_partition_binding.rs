//! `tests/test_semantic_window_partition_binding.py`: partition binding facts
//! from `analyze_window_expression`, carriers constructed from parts of
//! valid analyses, and partition expressions, contexts or a second window
//! grafted into a copy of the parsed relation.

use std::sync::Arc;

use pietto_ast::ast_nodes::{
    BinaryExpr, CallExpr, DottedNameExpr, Expr, Id, LiteralExpr, LiteralValue, NameOrDotted,
    QueryDef, UnaryExpr,
};
use pietto_semantic::py::NameExprOrDottedNameExpr;
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::window_semantics as ws;

use crate::forge_l5fp_sem1::common::{
    Context, Direct, Outcome, duplicate_window, graft_context, message, replaced, window_call,
    window_prefix, window_query,
};
use crate::{assert_py_err, forge};

const FIELDS: &str = "    id: Int\n    observed_at: Timestamp\n    label: Text | None\n    nullable_id: Int | None\n";
const IDENTITIES: [&str; 6] = [
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
];

fn direct(function_name: &str, partition: &[&str]) -> Direct {
    let source = window_prefix(FIELDS)
        + &window_query(
            "ranked",
            "ranking_value",
            &window_call(function_name),
            partition,
            &["observed_at"],
        );
    Direct::new(&source, "slice10.pietto")
}

/// `_canonical_analysis(function_name, partition=...)` and its file.
fn canonical(
    function_name: &str,
    partition: &[&str],
) -> (Arc<ws::WindowExpressionAnalysis>, Outcome, Direct) {
    let mut direct = direct(function_name, partition);
    let relation = direct.last();
    let outcome = direct.analyze(relation, relation, None, "slice10.pietto");
    (outcome.analysis(), outcome, direct)
}

fn field_expr(expression: &NameExprOrDottedNameExpr) -> Expr {
    match *expression {
        NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

/// tests/test_semantic_window_partition_binding.py::test_partition_binding_carrier_shape_field_order_and_privacy_are_exact
///
/// The field sets are exhaustive struct patterns; `kw_only` and the
/// non-export from `pietto` are type-enforced / Python module surface; the
/// fact hashes.
#[test]
fn test_partition_binding_carrier_shape_field_order_and_privacy_are_exact() {
    let (result, _, _) = canonical("rank", &["id", "label"]);
    let ws::WindowPartitionBindingFact {
        semantic_fact: _,
        bindings,
    } = &*result.partition_binding_fact;
    let ws::WindowPartitionFieldBinding {
        expression: _,
        value_type: _,
    } = &*bindings[0];
    assert_eq!(
        forge::hash_of(&result.partition_binding_fact),
        forge::hash_of(&result.partition_binding_fact)
    );
}

/// tests/test_semantic_window_partition_binding.py::test_partition_binding_carrier_malformed_matrix_fails_closed
///
/// Variants 0, 1, 3, 6, 7 and 8 (`object()` fields, a `LiteralExpr`
/// expression, a list of bindings) are type-enforced
/// (`NameExprOrDottedNameExpr`, `Arc<ValueType>`, `Vec<Arc<..>>`).
#[test]
fn test_partition_binding_carrier_malformed_matrix_fails_closed() {
    let (result, _, mut direct) = canonical("rank", &["id", "label"]);
    let ast = &mut direct.ast;
    let [first, second] =
        [0, 1].map(|index| Arc::clone(&result.partition_binding_fact.bindings[index]));
    let known = Arc::clone(&first.value_type);
    let span = ast
        .node(field_expr(&first.expression).raw())
        .span()
        .expect("a node")
        .clone();
    let dotted = forge::push(
        ast,
        DottedNameExpr {
            span,
            parts: ["a", "b", "c"].map(str::to_owned).to_vec(),
        },
    )
    .expect("a dotted name");
    let unknown_kind = ValueType {
        resolved_type: Arc::clone(&known.resolved_type),
        nullability: known.nullability,
        kind: ValueTypeKind::Unknown,
        digits: Default::default(),
    };
    let unknown_type = ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: "?".to_owned(),
            kind: TypeKind::Unknown,
            definition: None,
        }),
        nullability: EffectiveNullability::Unknown,
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    };
    for (expression, value_type) in [
        (
            NameExprOrDottedNameExpr::DottedNameExpr(dotted),
            Arc::clone(&known),
        ),
        (first.expression.clone(), Arc::new(unknown_kind)),
        (first.expression.clone(), Arc::new(unknown_type)),
    ] {
        let binding = ws::WindowPartitionFieldBinding {
            expression,
            value_type,
        };
        assert_py_err!(binding.__post_init__(ast), ValueError);
    }
    let fact = ws::WindowPartitionBindingFact {
        semantic_fact: Arc::clone(&result.semantic_fact),
        bindings: vec![second, first],
    };
    assert_py_err!(fact.__post_init__(ast), ValueError);
}

/// tests/test_semantic_window_partition_binding.py::test_partition_binding_empty_order_duplicate_equality_and_hashing_are_exact
#[test]
fn test_partition_binding_empty_order_duplicate_equality_and_hashing_are_exact() {
    let partitions: [&[&str]; 4] = [&[], &["id"], &["id", "label"], &["id", "id"]];
    for case in 0..12 {
        let partition = partitions[case % 4];
        let (first, _, direct) = canonical(IDENTITIES[case % 6], partition);
        let (second, _, _) = canonical(IDENTITIES[case % 6], partition);
        let bound: Vec<Expr> = first
            .partition_binding_fact
            .bindings
            .iter()
            .map(|binding| field_expr(&binding.expression))
            .collect();
        let window = direct.ast.get(first.semantic_fact.expression);
        assert_eq!(bound, direct.ast.get(window.spec).partition_by);
        assert_eq!(first, second);
        assert_eq!(forge::hash_of(&first), forge::hash_of(&second));
    }
}

/// tests/test_semantic_window_partition_binding.py::test_window_expression_analysis_shape_field_order_and_privacy_are_exact
///
/// The field set is an exhaustive struct pattern; `kw_only`, frozen, slots and
/// the non-export are type-enforced / Python module surface; it hashes.
#[test]
fn test_window_expression_analysis_shape_field_order_and_privacy_are_exact() {
    let (result, _, _) = canonical("percent_rank", &["id"]);
    let ws::WindowExpressionAnalysis {
        semantic_fact: _,
        ranking_fact: _,
        distribution_fact: _,
        partition_binding_fact: _,
        order_binding_fact: _,
        validated_specification: _,
        navigation_fact: _,
        frame_value_fact: _,
        resolved_named_use: _,
    } = &*result;
    assert_eq!(forge::hash_of(&result), forge::hash_of(&result));
}

/// tests/test_semantic_window_partition_binding.py::test_window_expression_analysis_family_invariant_matrix_fails_closed
///
/// The three analyses are built in one file (three queries), as one arena
/// holds every node the constructor reads. Variants 0-3 (`object()` for the
/// core, ranking, distribution or partition fact) are type-enforced.
#[test]
fn test_window_expression_analysis_family_invariant_matrix_fails_closed() {
    let source = window_prefix(FIELDS)
        + &window_query("rank", "ranking_value", "rank()", &["id"], &["observed_at"])
        + &window_query(
            "percent",
            "ranking_value",
            "percent_rank()",
            &["id"],
            &["observed_at"],
        )
        + &window_query(
            "cume",
            "ranking_value",
            "cume_dist()",
            &["id"],
            &["observed_at"],
        );
    let mut direct = Direct::new(&source, "slice10.pietto");
    let [rank, percent, cume] = ["rank", "percent", "cume"].map(|name| {
        let relation = direct.query(name);
        direct
            .analyze(relation, relation, None, "slice10.pietto")
            .analysis()
    });
    let variants = [
        (
            &rank,
            rank.ranking_fact.clone(),
            None,
            &cume.partition_binding_fact,
            &rank.order_binding_fact,
        ),
        (
            &rank,
            None,
            None,
            &rank.partition_binding_fact,
            &rank.order_binding_fact,
        ),
        (
            &percent,
            None,
            percent.distribution_fact.clone(),
            &percent.partition_binding_fact,
            &percent.order_binding_fact,
        ),
        (
            &percent,
            percent.ranking_fact.clone(),
            None,
            &percent.partition_binding_fact,
            &percent.order_binding_fact,
        ),
        (
            &cume,
            rank.ranking_fact.clone(),
            cume.distribution_fact.clone(),
            &cume.partition_binding_fact,
            &cume.order_binding_fact,
        ),
    ];
    for (core, ranking_fact, distribution_fact, partition, order) in variants {
        let analysis = ws::WindowExpressionAnalysis {
            semantic_fact: Arc::clone(&core.semantic_fact),
            ranking_fact,
            distribution_fact,
            partition_binding_fact: Arc::clone(partition),
            order_binding_fact: Arc::clone(order),
            validated_specification: Arc::clone(&rank.validated_specification),
            navigation_fact: None,
            frame_value_fact: None,
            resolved_named_use: None,
        };
        assert_py_err!(analysis.__post_init__(&direct.ast), ValueError);
    }
}

/// tests/test_semantic_window_partition_binding.py::test_partitioned_window_analysis_is_structurally_repeatable
#[test]
fn test_partitioned_window_analysis_is_structurally_repeatable() {
    for function_name in IDENTITIES {
        let (first, first_outcome, _) = canonical(function_name, &["id", "label", "id"]);
        let (second, second_outcome, _) = canonical(function_name, &["id", "label", "id"]);
        assert_eq!(first, second);
        assert_eq!(forge::hash_of(&first), forge::hash_of(&second));
        assert_eq!(first_outcome.values, second_outcome.values);
    }
}

/// `_analysis_with_partition_expression(function_name, expression)`: the
/// window's `partition_by` becomes `(expression,)` in a copy of the relation.
fn with_partition_expression(
    function_name: &str,
    shape: impl FnOnce(&mut pietto_ast::ast_nodes::Ast, Id<pietto_ast::ast_nodes::WindowExpr>) -> Expr,
) -> Outcome {
    let mut direct = direct(function_name, &["id"]);
    let original = direct.last();
    let ast = &mut direct.ast;
    let item = *ast.get(original).select_items.last().expect("an item");
    let Expr::WindowExpr(outer) = ast.get(item).expression else {
        unreachable!()
    };
    let expression = shape(ast, outer);
    let spec = replaced(ast, ast.get(outer).spec, |spec| {
        spec.partition_by = vec![expression]
    });
    let window = replaced(ast, outer, |window| window.spec = spec);
    let item = replaced(ast, item, |item| item.expression = Expr::WindowExpr(window));
    let relation = replaced(ast, original, |query| {
        *query.select_items.last_mut().expect("an item") = item;
    });
    direct.analyze(original, relation, None, "slice10.pietto")
}

/// tests/test_semantic_window_partition_binding.py::test_computed_literal_call_and_nested_partition_shapes_use_pie_s2103
///
/// Shape 4 (Python: the window of `_canonical_analysis(function_name)`, a
/// separate parse without a partition) is the parsed window with its
/// partition emptied, in the same arena.
#[test]
fn test_computed_literal_call_and_nested_partition_shapes_use_pie_s2103() {
    for case in 0..42 {
        let function_name = IDENTITIES[case % 6];
        let shape = case / 6;
        let outcome = with_partition_expression(function_name, |ast, outer| {
            let span = forge::span(Some("slice10.pietto"), 8, 17, 8, 25);
            let name = |ast: &mut pietto_ast::ast_nodes::Ast, name: &str| {
                Expr::NameExpr(forge::name(ast, span.clone(), name))
            };
            let literal = |ast: &mut pietto_ast::ast_nodes::Ast, value| {
                Expr::LiteralExpr(ast.push(LiteralExpr {
                    span: span.clone(),
                    value,
                }))
            };
            match shape {
                0 => literal(ast, LiteralValue::Int(1.into())),
                1 | 6 => {
                    let left = name(ast, "id");
                    let (operator, right) = if shape == 1 {
                        ("+", literal(ast, LiteralValue::Int(1.into())))
                    } else {
                        ("*", name(ast, "nullable_id"))
                    };
                    Expr::BinaryExpr(ast.push(BinaryExpr {
                        span: span.clone(),
                        left,
                        operator: operator.to_owned(),
                        right,
                    }))
                }
                2 => {
                    let callee = forge::name(ast, span.clone(), "lower");
                    let label = name(ast, "label");
                    Expr::CallExpr(ast.push(CallExpr {
                        span: span.clone(),
                        callee: NameOrDotted::NameExpr(callee),
                        arguments: vec![label],
                        aggregate_order_by: Vec::new(),
                        by: None,
                    }))
                }
                3 => {
                    let operand = name(ast, "id");
                    Expr::UnaryExpr(ast.push(UnaryExpr {
                        span: span.clone(),
                        operator: "-".to_owned(),
                        operand,
                    }))
                }
                4 => {
                    let spec = replaced(ast, ast.get(outer).spec, |spec| {
                        spec.partition_by = Vec::new()
                    });
                    Expr::WindowExpr(replaced(ast, outer, |window| window.spec = spec))
                }
                _ => literal(ast, LiteralValue::Str("id".into())),
            }
        });
        outcome.assert_unsupported("PIE-S2103");
        let hint = if matches!(shape, 1 | 2 | 3 | 6) {
            "; compute it in a `let` and name that `let` in the window"
        } else {
            ""
        };
        assert_eq!(
            message(&outcome.diagnostics[0]),
            format!(
                "Unsupported window computation for function {function_name}: \
                 window partition expression must be a direct field{hint}"
            ),
            "{case}"
        );
    }
}

/// tests/test_semantic_window_partition_binding.py::test_group_aggregate_satisfying_and_let_contexts_remain_unsupported
#[test]
fn test_group_aggregate_satisfying_and_let_contexts_remain_unsupported() {
    let contexts = [
        Context::GroupBy("id"),
        Context::Aggregate("count"),
        Context::Satisfying,
        Context::Let,
    ];
    for case in 0..24 {
        let mut direct = direct(IDENTITIES[case % 6], &["id"]);
        let original = direct.last();
        let relation = graft_context(&mut direct.ast, original, contexts[case / 6]);
        direct
            .analyze(original, relation, None, "slice10.pietto")
            .assert_unsupported("PIE-S2103");
    }
}

/// tests/test_semantic_window_partition_binding.py::test_multiple_nested_and_same_select_window_dependencies_remain_unsupported
#[test]
fn test_multiple_nested_and_same_select_window_dependencies_remain_unsupported() {
    for case in 0..6 {
        let mut direct = direct(IDENTITIES[case % 6], &["id"]);
        let original: Id<QueryDef> = direct.last();
        let relation = duplicate_window(&mut direct.ast, original, &format!("other_window_{case}"));
        let result = direct
            .analyze(original, relation, Some(case % 2), "slice10.pietto")
            .analysis();
        assert_eq!(
            result.semantic_fact.occurrence.selected_output_ordinal,
            i64::try_from(case % 2).expect("an ordinal")
        );
    }
}

// ---- positive analyses (l5tsem4's `port-crate` rows)

/// `_program(kind=..., call=_call(name, bucket_count), partition=..., upstream=...)`.
fn direct_with(
    function_name: &str,
    partition: &[&str],
    upstream: bool,
    kind: &str,
    bucket_count: i64,
) -> Direct {
    let mut source = window_prefix(FIELDS);
    if upstream {
        source += "table intermediate:\n    from rows\n    select:\n        id\n        observed_at\n        label\n        nullable_id\n";
    }
    let call = if function_name == "ntile" {
        format!("ntile({bucket_count})")
    } else {
        format!("{function_name}()")
    };
    let input = if upstream { "intermediate" } else { "rows" };
    source += &crate::forge_l5fp_sem1::common::window_relation(
        kind,
        "ranked",
        input,
        "ranking_value",
        &call,
        partition,
        &["observed_at"],
    );
    Direct::new(&source, "slice10.pietto")
}

fn analysed(mut direct: Direct) -> (Arc<ws::WindowExpressionAnalysis>, Outcome, Direct) {
    let definitions = &direct.ast.get(direct.script).definitions;
    let relation = match *definitions.last().expect("a relation") {
        pietto_ast::ast_nodes::Definition::QueryDef(query) => Some(query),
        _ => None,
    };
    let outcome = match relation {
        Some(relation) => direct.analyze(relation, relation, None, "slice10.pietto"),
        None => direct.analyze_table("slice10.pietto"),
    };
    (outcome.analysis(), outcome, direct)
}

fn names(direct: &Direct, expressions: &[Expr]) -> Vec<String> {
    expressions
        .iter()
        .map(|expression| match *expression {
            Expr::NameExpr(id) => direct.ast.get(id).name.clone(),
            Expr::DottedNameExpr(id) => direct.ast.get(id).parts.join("."),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn order_expression(direct: &Direct, result: &ws::WindowExpressionAnalysis) -> Expr {
    let window = direct.ast.get(result.semantic_fact.expression);
    direct
        .ast
        .get(direct.ast.get(window.spec).order_by[0])
        .expression
}

/// tests/test_semantic_window_partition_binding.py::test_completed_identity_source_subset_and_result_types_are_locked
#[test]
fn test_completed_identity_source_subset_and_result_types_are_locked() {
    for function_name in IDENTITIES {
        let (result, _, _) = canonical(function_name, &[]);
        let value_type = result
            .semantic_fact
            .result
            .value_type
            .as_ref()
            .expect("a type");
        assert_eq!(result.semantic_fact.identity.name, function_name);
        assert_eq!(result.semantic_fact.occurrence.relation_name, "ranked");
        let expected = if matches!(function_name, "percent_rank" | "cume_dist") {
            "Float"
        } else {
            "Int"
        };
        assert_eq!(value_type.resolved_type.name, expected);
        assert_eq!(value_type.nullability, EffectiveNullability::NonNull);
        assert_eq!(
            result.semantic_fact.stage,
            ws::WindowExpressionStage::Window
        );
    }
}

/// tests/test_semantic_window_partition_binding.py::test_grammar_ast_partition_tuple_cardinality_source_order_and_duplicates_are_locked
///
/// `type(partition_by) is tuple` is type-enforced (`Vec<Expr>`).
#[test]
fn test_grammar_ast_partition_tuple_cardinality_source_order_and_duplicates_are_locked() {
    let partitions: [&[&str]; 5] = [
        &[],
        &["id"],
        &["id", "label"],
        &["id", "label", "nullable_id"],
        &["id", "id", "label"],
    ];
    for partition in partitions {
        let direct = direct("rank", partition);
        let item = *direct
            .ast
            .get(direct.last())
            .select_items
            .last()
            .expect("an item");
        let Expr::WindowExpr(window) = direct.ast.get(item).expression else {
            panic!("a window");
        };
        let partition_by = &direct.ast.get(direct.ast.get(window).spec).partition_by;
        assert_eq!(names(&direct, partition_by), partition);
    }
}

/// tests/test_semantic_window_partition_binding.py::test_semantic_result_candidates_and_composite_selection_are_exact
#[test]
fn test_semantic_result_candidates_and_composite_selection_are_exact() {
    let (result, _, _) = canonical("percent_rank", &["id"]);
    assert!(result.ranking_fact.is_some() && result.distribution_fact.is_some());
    assert!(Arc::ptr_eq(
        &result.partition_binding_fact.semantic_fact,
        &result.semantic_fact
    ));
}

/// tests/test_semantic_window_partition_binding.py::test_all_six_zero_partition_semantic_results_remain_exact
#[test]
fn test_all_six_zero_partition_semantic_results_remain_exact() {
    for (case, function_name) in IDENTITIES.into_iter().enumerate() {
        let (result, outcome, _) = canonical(function_name, &[]);
        assert!(result.partition_binding_fact.bindings.is_empty());
        assert!(result.partition_binding_fact.partition_key().is_empty());
        assert!(
            !outcome
                .values
                .contains_key(&Expr::WindowExpr(result.semantic_fact.expression))
        );
        assert_eq!(result.ranking_fact.is_some(), case < 4);
        assert_eq!(result.distribution_fact.is_some(), case >= 3);
    }
}

/// tests/test_semantic_window_partition_binding.py::test_all_six_accept_one_bare_partition_field
#[test]
fn test_all_six_accept_one_bare_partition_field() {
    for function_name in IDENTITIES {
        let (result, _, direct) = canonical(function_name, &["id"]);
        let bindings = &result.partition_binding_fact.bindings;
        assert_eq!(bindings.len(), 1);
        assert!(matches!(
            bindings[0].expression,
            NameExprOrDottedNameExpr::NameExpr(_)
        ));
        assert_eq!(
            names(&direct, &[field_expr(&bindings[0].expression)]),
            ["id"]
        );
        assert_eq!(bindings[0].value_type.resolved_type.name, "Int");
    }
}

/// tests/test_semantic_window_partition_binding.py::test_all_six_accept_one_immediate_qualified_partition_field
#[test]
fn test_all_six_accept_one_immediate_qualified_partition_field() {
    for function_name in IDENTITIES {
        let (result, _, direct) = canonical(function_name, &["rows.id"]);
        let binding = &result.partition_binding_fact.bindings[0];
        let NameExprOrDottedNameExpr::DottedNameExpr(dotted) = binding.expression else {
            panic!("a DottedNameExpr");
        };
        assert_eq!(direct.ast.get(dotted).parts, ["rows", "id"]);
        assert_eq!(binding.value_type.resolved_type.name, "Int");
    }
}

/// tests/test_semantic_window_partition_binding.py::test_all_six_accept_two_source_ordered_partition_fields
#[test]
fn test_all_six_accept_two_source_ordered_partition_fields() {
    for function_name in IDENTITIES {
        let (result, _, direct) = canonical(function_name, &["label", "id"]);
        let bindings = &result.partition_binding_fact.bindings;
        let expressions: Vec<Expr> = bindings
            .iter()
            .map(|item| field_expr(&item.expression))
            .collect();
        assert_eq!(names(&direct, &expressions), ["label", "id"]);
        let types: Vec<&str> = bindings
            .iter()
            .map(|item| item.value_type.resolved_type.name.as_str())
            .collect();
        assert_eq!(types, ["Text", "Int"]);
    }
}

/// tests/test_semantic_window_partition_binding.py::test_all_six_accept_three_source_ordered_partition_fields
#[test]
fn test_all_six_accept_three_source_ordered_partition_fields() {
    for function_name in IDENTITIES {
        let (result, _, direct) = canonical(function_name, &["id", "label", "nullable_id"]);
        let expressions: Vec<Expr> = result
            .partition_binding_fact
            .bindings
            .iter()
            .map(|item| field_expr(&item.expression))
            .collect();
        assert_eq!(names(&direct, &expressions), ["id", "label", "nullable_id"]);
        assert_eq!(result.partition_binding_fact.partition_key().len(), 3);
    }
}

/// tests/test_semantic_window_partition_binding.py::test_all_six_preserve_duplicate_partition_bindings
#[test]
fn test_all_six_preserve_duplicate_partition_bindings() {
    for function_name in IDENTITIES {
        let (result, _, direct) = canonical(function_name, &["id", "id", "label"]);
        let bindings = &result.partition_binding_fact.bindings;
        assert_eq!(bindings.len(), 3);
        assert!(!Arc::ptr_eq(&bindings[0], &bindings[1]));
        assert_eq!(bindings[0].value_type, bindings[1].value_type);
        let [first, second] = [0, 1].map(|index| match bindings[index].expression {
            NameExprOrDottedNameExpr::NameExpr(id) => id,
            NameExprOrDottedNameExpr::DottedNameExpr(_) => panic!("a NameExpr"),
        });
        assert_ne!(first, second);
        let (first, second) = (direct.ast.get(first), direct.ast.get(second));
        assert_eq!((first.name.as_str(), second.name.as_str()), ("id", "id"));
        assert_ne!(first.span, second.span);
        assert!(first.span.line < second.span.line);
    }
}

/// tests/test_semantic_window_partition_binding.py::test_nullable_partition_fields_are_structurally_accepted
#[test]
fn test_nullable_partition_fields_are_structurally_accepted() {
    for case in 0..12 {
        let field_name = if case < 6 { "label" } else { "nullable_id" };
        let (result, _, _) = canonical(IDENTITIES[case % 6], &[field_name]);
        let binding = &result.partition_binding_fact.bindings[0];
        assert_eq!(
            binding.value_type.nullability,
            EffectiveNullability::Nullable
        );
        assert_eq!(binding.value_type.kind, ValueTypeKind::Known);
    }
}

/// tests/test_semantic_window_partition_binding.py::test_partition_binding_supports_direct_source_and_immediate_upstream_matrix
#[test]
fn test_partition_binding_supports_direct_source_and_immediate_upstream_matrix() {
    for case in 6..18 {
        let variant = case / 6;
        let partition = if variant == 2 {
            "intermediate.id"
        } else {
            "id"
        };
        let kind = if variant == 1 { "table" } else { "query" };
        let (result, _, _) = analysed(direct_with(
            IDENTITIES[case % 6],
            &[partition],
            true,
            kind,
            4,
        ));
        assert_eq!(result.semantic_fact.occurrence.relation_name, "ranked");
        assert_eq!(result.partition_binding_fact.bindings.len(), 1);
    }
}

/// tests/test_semantic_window_partition_binding.py::test_partition_child_value_type_facts_are_exact_and_transient
#[test]
fn test_partition_child_value_type_facts_are_exact_and_transient() {
    for case in 0..12 {
        let partition: &[&str] = if case < 6 {
            &["id", "label"]
        } else {
            &["nullable_id", "id"]
        };
        let (result, outcome, direct) = canonical(IDENTITIES[case % 6], partition);
        let expressions = result.partition_binding_fact.partition_key();
        let order = order_expression(&direct, &result);
        assert!(
            expressions
                .iter()
                .chain([&order])
                .all(|expression| outcome.values.contains_key(expression))
        );
        assert!(
            !outcome
                .values
                .contains_key(&Expr::WindowExpr(result.semantic_fact.expression))
        );
        let read: Vec<_> = expressions
            .iter()
            .map(|item| Arc::clone(&outcome.values[item]))
            .collect();
        let bound: Vec<_> = result
            .partition_binding_fact
            .bindings
            .iter()
            .map(|binding| Arc::clone(&binding.value_type))
            .collect();
        assert_eq!(read, bound);
    }
}

/// tests/test_semantic_window_partition_binding.py::test_partition_order_and_peer_keys_are_exact_for_all_identities
#[test]
fn test_partition_order_and_peer_keys_are_exact_for_all_identities() {
    let partitions: [&[&str]; 3] = [&["id"], &["label", "id"], &["id", "id", "nullable_id"]];
    for case in 0..18 {
        let function_name = IDENTITIES[case % 6];
        let (result, _, direct) = canonical(function_name, partitions[case / 6]);
        let bound: Vec<Expr> = result
            .partition_binding_fact
            .bindings
            .iter()
            .map(|item| field_expr(&item.expression))
            .collect();
        assert_eq!(result.partition_binding_fact.partition_key(), bound);
        let order = order_expression(&direct, &result);
        if let Some(ranking) = &result.ranking_fact {
            let expected = if function_name == "row_number" {
                vec![]
            } else {
                vec![order]
            };
            assert_eq!(ranking.peer_key(&direct.ast), expected);
        }
        if let Some(distribution) = &result.distribution_fact {
            assert_eq!(distribution.structural_order_key(&direct.ast), [order]);
            let expected = if function_name == "ntile" {
                vec![]
            } else {
                vec![order]
            };
            assert_eq!(distribution.peer_key(&direct.ast), expected);
        }
    }
}

/// tests/test_semantic_window_partition_binding.py::test_percent_rank_and_cume_dist_partition_local_posture_is_structural_only
#[test]
fn test_percent_rank_and_cume_dist_partition_local_posture_is_structural_only() {
    let (percent, _, _) = canonical("percent_rank", &["id", "label"]);
    let (cume, _, _) = canonical("cume_dist", &["id", "label"]);
    let distribution = percent
        .distribution_fact
        .as_ref()
        .expect("a distribution fact");
    assert!(cume.distribution_fact.is_some());
    assert!(distribution.peer_sensitive());
    assert_eq!(cume.partition_binding_fact.bindings.len(), 2);
    assert!(!distribution.distribution_policy.value().contains("runtime"));
}

/// tests/test_semantic_window_partition_binding.py::test_ntile_partition_and_positive_literal_contract_remains_exact
#[test]
fn test_ntile_partition_and_positive_literal_contract_remains_exact() {
    for bucket_count in 1..=6 {
        let (result, _, _) = analysed(direct_with(
            "ntile",
            &["id", "label"],
            false,
            "query",
            bucket_count,
        ));
        let distribution = result
            .distribution_fact
            .as_ref()
            .expect("a distribution fact");
        assert_eq!(
            distribution.distribution_policy,
            ws::DistributionWindowPolicy::BalancedBuckets
        );
        assert_eq!(
            distribution.bucket_count,
            Some(pyvalue::PyInt::from(bucket_count))
        );
        assert!(result.ranking_fact.is_none());
    }
}

/// tests/test_semantic_window_partition_binding.py::test_partition_alias_row_schema_downstream_and_final_order_visibility_remains_absent
#[test]
fn test_partition_alias_row_schema_downstream_and_final_order_visibility_remains_absent() {
    use pietto_semantic::py::TableDefOrQueryDef;
    for case in 0..12 {
        let mut source = window_prefix(FIELDS)
            + &window_query(
                "ranked",
                "ranking_value",
                &window_call(IDENTITIES[case % 6]),
                &["id", "label"],
                &["observed_at"],
            );
        if case >= 6 {
            source += "    order by:\n        observed_at\n";
        }
        let mut direct = Direct::new(&source, "slice10.pietto");
        let relation = direct.last();
        let semantic =
            pietto_semantic::semantic::analyzer::analyze(&mut direct.ast, direct.script, None);
        let item = *direct
            .ast
            .get(relation)
            .select_items
            .last()
            .expect("an item");
        let expression = direct.ast.get(item).expression;
        assert!(matches!(expression, Expr::WindowExpr(_)));
        assert!(
            semantic
                .model
                .expression_value_types
                .contains_key(&expression)
        );
        assert!(
            semantic.model.relation_row_schemas[&TableDefOrQueryDef::QueryDef(relation)]
                .fields
                .contains_key("ranking_value")
        );
    }
}

/// tests/test_semantic_window_partition_binding.py::test_partition_and_order_fields_use_exactly_one_existing_resolution_each
///
/// Inject: Python records every `infer_row_expression` call of the partition
/// and order analyses (one per partition expression, one for the order);
/// those call counts have no Rust seam (Q2). The 18 cases' analyses are
/// ported: each is a `WindowExpressionAnalysis` without diagnostics whose
/// partition binding holds one binding per authored partition expression.
#[test]
fn test_partition_and_order_fields_use_exactly_one_existing_resolution_each() {
    for case in 0..18 {
        let function_name = IDENTITIES[case % 6];
        let partition: &[&str] = [
            &["id"][..],
            &["id", "label"][..],
            &["id", "id", "nullable_id"][..],
        ][case / 6];
        let (result, _, _) = canonical(function_name, partition);
        let binding = &result.partition_binding_fact;
        assert_eq!(binding.bindings.len(), partition.len(), "case {case}");
    }
}

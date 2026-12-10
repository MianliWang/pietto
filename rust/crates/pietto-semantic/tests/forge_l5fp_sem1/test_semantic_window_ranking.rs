//! `tests/test_semantic_window_ranking.py`: ranking facts from
//! `analyze_window_expression`, a forged semantic core without an order, and
//! a context or a second window grafted into a copy of the parsed relation.

use pietto_ast::ast_nodes::Expr;
use pietto_semantic::semantic::window_semantics as ws;

use crate::forge_l5fp_sem1::common::{
    Context, Direct, duplicate_window, graft_context, replaced, window_prefix, window_query,
};
use crate::{assert_py_err, forge, replace};

const FIELDS: &str = "    id: Int\n    observed_at: Timestamp\n    label: Text\n";

fn direct(call: &str, order: &str) -> Direct {
    let source =
        window_prefix(FIELDS) + &window_query("ranked", "ranking_value", call, &[], &[order]);
    Direct::new(&source, "slice8.pietto")
}

/// `_canonical_ranking_fact(function_name=..., qualified=...)` and its file.
fn canonical(
    function_name: &str,
    qualified: bool,
) -> (std::sync::Arc<ws::RankingWindowSemanticFact>, Direct) {
    let order = if qualified {
        "rows.observed_at"
    } else {
        "observed_at"
    };
    let mut direct = direct(&format!("{function_name}()"), order);
    let relation = direct.last();
    let result = direct
        .analyze(relation, relation, None, "slice8.pietto")
        .analysis();
    (result.ranking_fact.clone().expect("a ranking fact"), direct)
}

/// tests/test_semantic_window_ranking.py::test_ranking_window_semantic_fact_malformed_matrix_fails_closed
///
/// Cases 0-9 (a semantic fact or policy of a wrong type: `None`, a string,
/// `0`, `False`, `object()`, a tuple, the ranking fact itself) are
/// type-enforced (`Arc<WindowExpressionSemanticFact>`, `RankingAdvancePolicy`).
/// Cases 10-11: a core whose window keeps a partition and no order.
#[test]
fn test_ranking_window_semantic_fact_malformed_matrix_fails_closed() {
    for policy in [
        ws::RankingAdvancePolicy::GappedPeerRank,
        ws::RankingAdvancePolicy::DensePeerRank,
    ] {
        let (valid, mut direct) = canonical("rank", false);
        let ast = &mut direct.ast;
        let expression = valid.semantic_fact.expression;
        let span = ast.get(expression).span.clone();
        let id = forge::name(ast, span, "id");
        let spec = ast.get(expression).spec;
        let spec = replaced(ast, spec, |spec| {
            spec.partition_by = vec![Expr::NameExpr(id)];
            spec.order_by = Vec::new();
        });
        let partition_only = replaced(ast, expression, |window| window.spec = spec);
        let core = replace!(*valid.semantic_fact, expression = partition_only; ast).expect("core");
        let fact = ws::RankingWindowSemanticFact {
            semantic_fact: core,
            advance_policy: policy,
        };
        assert_py_err!(
            fact.__post_init__(ast),
            ValueError,
            "nonempty structural order tuple"
        );
    }
}

/// tests/test_semantic_window_ranking.py::test_ranking_analysis_is_structurally_repeatable
#[test]
fn test_ranking_analysis_is_structurally_repeatable() {
    for function_name in ["row_number", "rank", "dense_rank"] {
        for qualified in [false, true] {
            let (first, _) = canonical(function_name, qualified);
            let (second, _) = canonical(function_name, qualified);
            assert_eq!(first, second);
            assert_eq!(forge::hash_of(&first), forge::hash_of(&second));
        }
    }
}

/// tests/test_semantic_window_ranking.py::test_ranking_group_aggregate_satisfying_and_let_contexts_fail_closed
#[test]
fn test_ranking_group_aggregate_satisfying_and_let_contexts_fail_closed() {
    for function_name in ["rank", "dense_rank"] {
        for context in [
            Context::GroupBy("id"),
            Context::GroupBy("label"),
            Context::Aggregate("count"),
            Context::Aggregate("sum"),
            Context::Satisfying,
            Context::Let,
        ] {
            let mut direct = direct(&format!("{function_name}()"), "observed_at");
            let original = direct.last();
            let relation = graft_context(&mut direct.ast, original, context);
            direct
                .analyze(original, relation, Some(0), "slice8.pietto")
                .assert_unsupported("PIE-S2103");
        }
    }
}

/// tests/test_semantic_window_ranking.py::test_ranking_multiple_nested_and_same_select_windows_fail_closed
#[test]
fn test_ranking_multiple_nested_and_same_select_windows_fail_closed() {
    for function_name in ["rank", "dense_rank"] {
        for case in 0..2 {
            let mut direct = direct(&format!("{function_name}()"), "observed_at");
            let original = direct.last();
            let relation =
                duplicate_window(&mut direct.ast, original, &format!("ranking_value_{case}"));
            let result = direct
                .analyze(original, relation, Some(case % 2), "slice8.pietto")
                .analysis();
            assert_eq!(
                result.semantic_fact.occurrence.selected_output_ordinal,
                i64::try_from(case % 2).expect("an ordinal")
            );
        }
    }
}

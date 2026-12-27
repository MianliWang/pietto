//! `tests/test_semantic_aggregate_expression_argument_semantics.py`.

use crate::forge;
use crate::forge_l5fp_sem1::common::message;

/// tests/test_semantic_aggregate_expression_argument_semantics.py::test_aggregate_let_argument_expands_each_shared_let_value_once
///
/// Inject: Python counts `_expand_let_references` calls (at most 10,000);
/// that counter has no Rust seam (Q2). An expansion along every path takes
/// `2**40` steps, so the analysis finishing at all, with the same
/// diagnostics, is the ported half.
#[test]
fn test_aggregate_let_argument_expands_each_shared_let_value_once() {
    let messages = |code: &str| match code {
        "PIE-S2315" => {
            "Aggregate function count takes a field, fields and constants joined by `+`, `-`, `*`, `%`, `and` and `or`, `lower(...)`, `trim(...)` or `len(...)` of these, or a conditional of these; select the expression under a name in one query and `count` that name in another that reads it with `from`"
        }
        _ => {
            "Expression exceeds the single-file let inline expansion limit of 100000 expression nodes after inlining the let bindings it reads (first at let binding a16)"
        }
    };
    for (aggregate, codes) in [
        ("count(a40)", &["PIE-S2315", "PIE-S2328"][..]),
        ("string_agg(a40, \",\", order by id)", &["PIE-S2328"][..]),
    ] {
        let lets: String = std::iter::once("    let a0 = cat\n".to_owned())
            .chain((1..=40).map(|i| format!("    let a{i} = coalesce(a{}, a{})\n", i - 1, i - 1)))
            .collect();
        let source = format!(
            "shape Row:\n    id: Int\n    cat: Text\n    price: Int\nsource items: Row = postgres.table(\"items\")\ntable q:\n    from items\n{lets}    group by price\n    select:\n        price\n        s = {aggregate}\n"
        );
        let (_, _, result) = forge::analyze(&source, "aggregate.pietto");
        let found: Vec<(String, i64, i64, String)> = result
            .diagnostics
            .iter()
            .map(|item| {
                (
                    item.code.clone(),
                    item.location.line,
                    item.location.column,
                    message(item),
                )
            })
            .collect();
        let expected: Vec<(String, i64, i64, String)> = codes
            .iter()
            .map(|code| ((*code).to_owned(), 52, 13, messages(code).to_owned()))
            .collect();
        assert_eq!(found, expected, "{aggregate}");
    }
}

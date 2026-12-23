use std::collections::HashSet;

use pietto_ast::ast_nodes::{Ast, Definition, Expr, FieldValue, NodeId};
use pietto_syntax::parser_api::parse_project_source;

use crate::forge_l5fp_front1::common::{as_written, parsed, script, value};

/// `_expression_nodes(root)`: the root and every expression in an expression field, depth first.
fn expression_nodes(ast: &Ast, root: NodeId) -> Vec<NodeId> {
    let (mut nodes, mut pending) = (Vec::new(), vec![root]);
    while let Some(raw) = pending.pop() {
        nodes.push(raw);
        pending.extend(
            ast.fields(raw)
                .into_iter()
                .filter_map(|(_, item)| match item {
                    FieldValue::Node(child) if Expr::of(ast, child).is_some() => Some(child),
                    _ => None,
                }),
        );
    }
    nodes
}

/// The files of a project share the count, and only a chain in another's copy takes from it.
#[test]
fn nested_chains_take_from_the_count_they_are_given() {
    let mut left = 2;
    let mut read = |operand: &str| {
        let source = format!("type T = Int ensure 0 < {operand} < 9\n");
        let found = parse_project_source(&source, None, &mut left).diagnostics;
        (found.len(), left)
    };
    assert_eq!(read("coalesce(value, value + 1)"), (0, 2));
    // Of the four times that `value` is written, one is a copy inside the outer copy.
    let nested = "(1 if 0 < value < 9 else 2)";
    assert_eq!(read(nested), (0, 1));
    assert_eq!(read(nested), (0, 0));
    assert_eq!(read(nested), (1, 0));
    assert_eq!(read("value"), (0, 0));
}

/// tests/test_parser_scalar_expressions.py::test_a_comparison_chain_copies_each_inner_operand_as_a_new_occurrence
#[test]
fn test_a_comparison_chain_copies_each_inner_operand_as_a_new_occurrence() {
    let result = parsed(
        "type Result = Bool ensure 0 < low + 1 <= high < 10\n",
        Some("scalar.pietto"),
    );
    let ast = &result.nodes;
    let Definition::TypeDef(definition) = script(&result).definitions[0] else {
        panic!("a TypeDef");
    };
    let ensure = ast.get(definition).ensures[0];
    let expression = ast.get(ensure).expression;
    let Expr::BinaryExpr(top) = expression else {
        panic!("a BinaryExpr");
    };
    let top = ast.get(top);
    let Expr::BinaryExpr(left) = top.left else {
        panic!("a BinaryExpr left");
    };
    let left = ast.get(left);
    let comparisons: Vec<_> = [left.left, left.right, top.right]
        .into_iter()
        .map(|item| match item {
            Expr::ComparisonExpr(id) => ast.get(id),
            other => panic!("{other:?} is not a ComparisonExpr"),
        })
        .collect();
    let operators: Vec<&str> = comparisons
        .iter()
        .map(|item| item.operator.as_str())
        .collect();
    assert_eq!(operators, ["<", "<=", "<"]);
    for pair in comparisons.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        assert_ne!(value(ast, after.left.raw()), value(ast, before.right.raw()));
        assert_eq!(
            as_written(ast, after.left.raw()),
            value(ast, before.right.raw())
        );
    }
    let span = |item: Expr| ast.node(item.raw()).span().expect("a span").clone();
    let columns: Vec<(u32, u32, u32)> = comparisons
        .iter()
        .map(|item| {
            (
                span(item.left).column,
                span(item.left).occurrence,
                span(item.right).column,
            )
        })
        .collect();
    assert_eq!(columns, [(27, 0, 31), (31, 1, 42), (42, 2, 49)]);
    let copy = expression_nodes(ast, comparisons[1].left.raw());
    let occurrences: Vec<u32> = copy
        .iter()
        .map(|raw| ast.node(*raw).span().expect("a span").occurrence)
        .collect();
    assert_eq!(occurrences, [1, 1, 1]);
    let nodes = expression_nodes(ast, expression.raw());
    let distinct: HashSet<String> = nodes.iter().map(|raw| value(ast, *raw)).collect();
    assert_eq!((distinct.len(), nodes.len()), (15, 15));
}

/// tests/test_parser_scalar_expressions.py::test_a_flat_operator_chain_computes_its_span_once
///
/// Retired (lead ruling D-l5fx-pcore-2 (a)): the `AstBuilder._span` call count is a Python
/// performance law; the public half, a clean parse of the 2000-term chain, is ported.
#[test]
fn test_a_flat_operator_chain_computes_its_span_once() {
    let terms = vec!["1"; 2000].join(" + ");
    parsed(
        &format!("derive total() -> Int:\n    return {terms}\n"),
        None,
    );
}

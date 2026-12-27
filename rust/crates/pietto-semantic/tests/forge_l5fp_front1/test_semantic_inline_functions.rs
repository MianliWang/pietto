//! `tests/test_semantic_inline_functions.py` (base `c32efdd`).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Definition, Expr, LiteralValue, Node};
use pietto_semantic::semantic::constants::substitute_constants;
use pietto_semantic::semantic::inline_functions::{
    _MAX_EXPANDED_NODES, _children, _rebuild, _tree_nodes, inline_functions,
};

#[test]
fn call_children_skip_only_the_callee_and_keep_shared_arguments_in_order() {
    use crate::forge::{name, order, span};
    use pietto_ast::ast_nodes::{Ast, CallExpr, NameOrDotted};

    let mut ast = Ast::new();
    let f = name(&mut ast, span(None, 1, 1, 1, 2), "f");
    let v = name(&mut ast, span(None, 1, 6, 1, 7), "v");
    let key = order(&mut ast, Expr::NameExpr(v));
    let call = ast.push(CallExpr {
        span: span(None, 1, 1, 1, 22),
        callee: NameOrDotted::NameExpr(f),
        arguments: vec![Expr::NameExpr(f), Expr::NameExpr(v), Expr::NameExpr(f)],
        aggregate_order_by: vec![key],
        by: None,
    });
    let (f, v, key, call) = (f.raw(), v.raw(), key.raw(), call.raw());
    assert_eq!(_children(&ast, call), [f, v, f, key]);
    assert_eq!(_tree_nodes(&ast, call), [call, f, v, f, key, v]);

    let mut observed = Vec::new();
    let mut first = true;
    let result = _rebuild(
        &mut ast,
        call,
        &mut |_, original, rebuilt| {
            if original == f && first {
                first = false;
                v
            } else {
                rebuilt
            }
        },
        Some(&mut |_, original, result| observed.push((original, result))),
    );
    assert_eq!(
        observed,
        [(f, v), (v, v), (f, f), (v, v), (key, key), (call, result)]
    );
    assert!(matches!(ast.node(result), Node::CallExpr(node) if node.callee.raw() == f));
    assert_eq!(_children(&ast, result), [v, v, f, key]);
    assert_ne!(result, call);
}

/// tests/test_semantic_inline_functions.py::test_scalar_def_does_not_consume_same_named_row_predicate
///
/// Python builds the script by hand; here the same script (a scalar `def Positive`, a
/// relationship template `Positive(row: Row)` and a query calling both) comes from source text.
/// `is` is node identity: the same arena id.
#[test]
fn test_scalar_def_does_not_consume_same_named_row_predicate() {
    let parsed = pietto_syntax::parser_api::parse_source(
        "def Positive(x: Int) -> Bool | None: return x > 0\nrelationship Positive(row: Row):\n    row.id > 0\n\
         query q:\n    from rows\n    select:\n        row_ok = Positive(rows)\n        scalar_ok = Positive(1)\n",
        None,
    );
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let templates = ast.get(script).relationship_templates.clone();
    let Definition::QueryDef(query) = ast.get(script).definitions[1] else {
        panic!("a query")
    };
    let row_call = ast.get(ast.get(query).select_items[0]).expression;
    assert!(matches!(row_call, Expr::CallExpr(_)));
    let scope = pietto_semantic::_builtin_shadows::builtin_shadows(&ast, &[], [], &[script]);
    let (result, diagnostics) = inline_functions(
        &mut ast,
        &scope,
        script,
        None,
        &IndexMap::new(),
        &IndexMap::new(),
        None,
        &std::cell::Cell::new(0),
    );
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let Definition::QueryDef(output) = ast.get(result).definitions[0] else {
        panic!("the query comes first")
    };
    assert_eq!(
        ast.get(ast.get(output).select_items[0]).expression,
        row_call
    );
    assert!(matches!(
        ast.get(ast.get(output).select_items[1]).expression,
        Expr::ComparisonExpr(_)
    ));
    assert_eq!(ast.get(result).relationship_templates, templates);
}

const SHAPES: &str = "shape Row:\n    id: Int\n    n: Int | None\n    text: Text\n    note: Text | None\n    amount: Decimal(9, 2)\n\
                      source rows: Row = postgres.table(\"rows\")\n";
const BODY_LINE: i64 = 10;

/// `analyze(parse_source(source).ast).diagnostics` as `(code, line, column)`.
fn analysed(source: &str) -> Vec<(String, i64, i64)> {
    let parsed = pietto_syntax::parser_api::parse_source(source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let result = pietto_semantic::semantic::analyzer::analyze(&mut ast, script, None);
    result
        .diagnostics
        .iter()
        .map(|d| (d.code.clone(), d.location.line, d.location.column))
        .collect()
}

/// tests/test_semantic_inline_functions.py::test_an_analysis_walks_its_script_once
///
/// Retired (lead ruling D-l5fx-pcore-2 (a), 2026-12-07T09:18Z): the walk count is a Python
/// performance law (`_walk` once per script); the public half, the clean analysis, is ported.
#[test]
fn test_an_analysis_walks_its_script_once() {
    let source =
        format!("{SHAPES}table t:\n    from rows\n    where n > 0\n    select:\n        id\n");
    assert_eq!(analysed(&source), []);
}

/// tests/test_semantic_inline_functions.py::test_dropping_repeated_call_errors_grows_linearly
///
/// Retired as a Python performance law (D-l5fx-pcore-2 (a)); the public half: each of `count`
/// calls reports its error once.
#[test]
fn test_dropping_repeated_call_errors_grows_linearly() {
    for count in [20, 40, 80] {
        let calls: String = (0..count)
            .map(|i| format!("        v{i} = many(nope{i})\n"))
            .collect();
        let source = format!(
            "{SHAPES}def many(x: Int | None) -> Int | None: return {}\ntable t:\n    from rows\n    select:\n        id\n{calls}",
            vec!["x"; 32].join(" + ")
        );
        assert_eq!(analysed(&source).len(), count, "{count}");
    }
}

/// tests/test_semantic_inline_functions.py::test_each_item_reports_its_argument_errors_without_comparing_earlier_ones
///
/// Retired as a Python performance law (D-l5fx-pcore-2 (a): `Diagnostic.__eq__` counts); the
/// public half, each item's one error at its place, runs over the same cases at 100 and 200 items.
#[test]
fn test_each_item_reports_its_argument_errors_without_comparing_earlier_ones() {
    let cases = [
        (
            "def tw(x: Int | None) -> Int | None: return x + x\n",
            "tw(upper(k) + 1)",
            "PIE-S2105",
            16,
        ),
        (
            "def nn(x: Int) -> Int: return x\n",
            "nn(k)",
            "PIE-S2395",
            13,
        ),
        (
            "def nn(x: Int) -> Int: return x\n",
            "nn(None)",
            "PIE-S2395",
            13,
        ),
    ];
    for (head, item, code, column) in cases {
        for items in [100_i64, 200] {
            let values: String = (0..items)
                .map(|number| format!("        v{number} = {item}\n"))
                .collect();
            let source = format!(
                "{SHAPES}{head}table t:\n    from rows\n\n    let k = None\n    select:\n        id\n{values}"
            );
            let wanted: Vec<(String, i64, i64)> = (0..items)
                .map(|number| {
                    let digits = i64::try_from(number.to_string().len()).expect("small");
                    (code.to_owned(), BODY_LINE + 5 + number, column + digits)
                })
                .collect();
            assert_eq!(analysed(&source), wanted, "{item} x {items}");
        }
    }
}

/// Every read of a Text constant, one in a `def` body and its copies included, holds the text of
/// the declaration: a long text that is read often stands in memory once.
#[test]
fn reads_of_a_text_constant_share_its_text() {
    let parsed = pietto_syntax::parser_api::parse_source(
        "long: Text = \"text\"\ndef same(x: Text) -> Bool: return x == long\n\
         query q:\n    from rows\n    where s == long or same(s) or same(r)\n    select:\n        \
         id\n",
        None,
    );
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = substitute_constants(&mut ast, parsed.ast.expect("a script"), None);
    let scope = pietto_semantic::_builtin_shadows::builtin_shadows(&ast, &[], [], &[script]);
    let none = IndexMap::new();
    let (script, diagnostics) = inline_functions(
        &mut ast,
        &scope,
        script,
        None,
        &none,
        &IndexMap::new(),
        None,
        &std::cell::Cell::new(0),
    );
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let texts: Vec<&Arc<str>> = _tree_nodes(&ast, script.raw())
        .into_iter()
        .filter_map(|node| match ast.node(node) {
            Node::LiteralExpr(literal) => match &literal.value {
                LiteralValue::Str(text) => Some(text),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(texts.len(), 3);
    assert!(texts.iter().all(|text| Arc::ptr_eq(text, texts[0])));
}

/// The nodes that expansions add to an input have one count: the call that passes the limit is
/// refused, no later one is reported or expanded, and what stands before it fits.
#[test]
fn the_expansions_of_an_input_are_counted_together() {
    for (name, call, nodes) in [("def twice", "twice(id)", 2), ("max", "max(id, 2)", 4)] {
        let source = format!(
            "def twice(x: Int) -> Int: return x + x\nquery q:\n    from rows\n    select:\n        \
             a = {call}\n        b = {call}\n        c = {call}\n        d = {call}\n"
        );
        for (before, line) in [
            (4 * nodes, None),
            (4 * nodes - 1, Some(8)),
            (nodes - 1, Some(5)),
        ] {
            let parsed = pietto_syntax::parser_api::parse_source(&source, None);
            let mut ast = parsed.nodes;
            let script = parsed.ast.expect("a script");
            let scope =
                pietto_semantic::_builtin_shadows::builtin_shadows(&ast, &[], [], &[script]);
            let expanded = std::cell::Cell::new(_MAX_EXPANDED_NODES - before);
            let (_, diagnostics) = inline_functions(
                &mut ast,
                &scope,
                script,
                None,
                &IndexMap::new(),
                &IndexMap::new(),
                None,
                &expanded,
            );
            let found: Vec<_> = (diagnostics.iter())
                .map(|d| {
                    (
                        d.code.as_str(),
                        d.location.line,
                        d.message.as_str().expect("UTF-8"),
                    )
                })
                .collect();
            let message = format!(
                "With the expansion of {name}, the def, max and min calls and the check conditions of this input add more than 1000000 expression nodes, the most that one file or project may add"
            );
            let want: Vec<_> = (line.iter())
                .map(|line| ("PIE-S2399", *line, message.as_str()))
                .collect();
            assert_eq!(found, want, "{name}: {before} left");
        }
    }
}

//! `tests/test_sql_qualify.py` (base `c32efdd`).

/// tests/test_sql_qualify.py::test_grouped_qualify_walks_each_shared_let_value_once
///
/// Retired as a Python performance law (lead ruling D-l5fx-pcore-2 (a): the
/// `_captured_field_children` call count); the public half, a clean analysis of the 40-deep
/// shared lets (which a walk along every path, 2**40 steps, would not finish), is ported.
#[test]
fn test_grouped_qualify_walks_each_shared_let_value_once() {
    let depth = 40;
    let lets: String = std::iter::once("    let a0 = 1\n".to_owned())
        .chain((1..=depth).map(|i| format!("    let a{i} = a{} + a{}\n", i - 1, i - 1)))
        .collect();
    let source = format!(
        "shape Row:\n    id: Int\n    cat: Text\n    price: Int\nsource items: Row = postgres.table(\"items\")\nquery g:\n    \
         from items\n{lets}    let p = price\n    let pp = price * 2\n    let k = cat\n    \
         let has = any(o.price > items.price for o in items)\n    let hk = any(o.cat == items.cat for o in items)\n    \
         group by cat\n    select:\n        cat\n        total = sum(price)\n        rk = rank() window(order by cat desc)\n    \
         qualify:\n        rk <= 2\n"
    );
    let parsed = pietto_syntax::parser_api::parse_source(&source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let result = pietto_semantic::semantic::analyzer::analyze(&mut ast, script, None);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
}

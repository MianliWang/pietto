//! `check NAME:` blocks (Q16a): the parsed node and the located refusals of what a check body
//! does not hold.

use pietto_ast::ast_nodes::{Definition, Expr, SelectFrom};
use pietto_syntax::parser_api::parse_source;

const EXAMPLES: &str = "\
check lines_have_orders:
    from lineitem
    ensure any(LineOrder(lineitem, o) for o in orders)

check one_row_per_order:
    from orders
    group by o_orderkey
    ensure count() == 1

check positive_net:
    from lineitem
    let net = l_extendedprice * (1 - l_discount)
    where l_returnflag != \"R\"
    ensure net > 0
";

/// The `repr` of each diagnostic of `source`.
fn diagnostics(source: &str) -> Vec<String> {
    parse_source(source, None)
        .diagnostics
        .iter()
        .map(|d| d.repr())
        .collect()
}

#[test]
fn check_blocks_build_their_body_and_condition() {
    let result = parse_source(EXAMPLES, None);
    assert!(result.diagnostics.is_empty(), "{:?}", diagnostics(EXAMPLES));
    let ast = &result.nodes;
    let script = ast.get(result.ast.expect("a script"));
    let checks: Vec<_> = script
        .definitions
        .iter()
        .map(|definition| match *definition {
            Definition::CheckRuleDef(id) => ast.get(id),
            other => panic!("not a check: {other:?}"),
        })
        .collect();
    let names: Vec<&str> = checks.iter().map(|check| check.name.as_str()).collect();
    assert_eq!(
        names,
        ["lines_have_orders", "one_row_per_order", "positive_net"]
    );
    let [coverage, grouped, filtered] = checks.as_slice() else {
        panic!("three checks")
    };
    assert!(matches!(coverage.ensure, Expr::AnyExpr(_)));
    let body = ast.get(coverage.body);
    assert!(body.select_items.is_empty() && body.where_clause.is_none());
    assert!(
        matches!(body.from_clause, SelectFrom::FromClause(from) if ast.get(from).source_name == "lineitem")
    );
    assert!(ast.get(grouped.body).group_by_clause.is_some());
    assert!(matches!(grouped.ensure, Expr::ComparisonExpr(_)));
    let body = ast.get(filtered.body);
    assert_eq!(body.naming_declarations.len(), 1);
    assert!(body.where_clause.is_some());
    // The check's span is its whole block; the condition's is its expression.
    assert_eq!((filtered.span.line, filtered.span.end_line), (10, 14));
    let ensure = ast.node(filtered.ensure.raw()).span().expect("a span");
    assert_eq!((ensure.line, ensure.column), (14, 12));
}

#[test]
fn a_check_body_holds_a_select_and_a_having() {
    let source = "\
check repeated:
    from orders
    group by o_custkey
    select:
        o_custkey
        orders = count()
    having orders > 0
    ensure orders <= 10
";
    let result = parse_source(source, None);
    assert!(result.diagnostics.is_empty(), "{:?}", diagnostics(source));
    let ast = &result.nodes;
    let Definition::CheckRuleDef(check) = ast.get(result.ast.expect("a script")).definitions[0]
    else {
        panic!("a check")
    };
    let body = ast.get(ast.get(check).body);
    assert_eq!(body.select_items.len(), 2);
    assert!(body.satisfying_clause.is_some());
}

#[test]
fn an_order_by_in_a_check_body_is_refused_where_it_stands() {
    let found = diagnostics(
        "\
check ordered:
    from orders
    order by o_orderkey
    ensure o_total > 0
",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("code='PIE-P1000'")
            && found[0].contains("Unexpected 'order'")
            && found[0].contains("'ensure'")
            && found[0].contains("line=3, column=5,"),
        "{found:?}"
    );
}

#[test]
fn a_repeated_where_in_a_check_body_names_the_check_clause_order() {
    let found = diagnostics(
        "\
check c:
    from lineitem
    inner join orders on lineitem.l_orderkey == orders.o_orderkey
    where orders.o_totalprice > 0.0
    where l_discount < 1.0
    ensure True
",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains(
            "Clause `where` is out of order or repeated; a check body lists from, joins, let, \
             where, group by, select, having and ensure in that order."
        ) && found[0].contains("line=5, column=5,"),
        "{found:?}"
    );
    // A query body keeps the query order.
    let found = diagnostics(
        "\
query q:
    from lineitem
    inner join orders on lineitem.l_orderkey == orders.o_orderkey
    where orders.o_totalprice > 0.0
    where l_discount < 1.0
    select l_discount
",
    );
    assert!(
        found.len() == 1 && found[0].contains("a relation body lists from, joins"),
        "{found:?}"
    );
}

#[test]
fn a_check_without_its_condition_is_refused() {
    for source in [
        "check bare:\n    from orders\n    select o_total\n",
        // A select is optional in a check: the missing line is the `ensure`.
        "check bare:\n    from orders\n",
    ] {
        let found = diagnostics(source);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].contains("code='PIE-P1000'")
                && found[0].contains("'ensure'")
                && !found[0].contains("Missing `select:`"),
            "{found:?}"
        );
    }
}

#[test]
fn a_distinct_select_in_a_check_is_refused_at_distinct() {
    let found = diagnostics(
        "\
check distinct_rows:
    from orders
    select distinct o_orderkey
    ensure o_orderkey > 0
",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("A check reads every row of its body")
            && found[0].contains("line=3, column=12,"),
        "{found:?}"
    );
}

#[test]
fn check_stays_a_name_inside_a_body_and_a_shape_check() {
    let source = "\
shape Order:
    check: Int
    positive = check(check > 0)

query q:
    from orders
    select check
";
    assert!(diagnostics(source).is_empty(), "{:?}", diagnostics(source));
}

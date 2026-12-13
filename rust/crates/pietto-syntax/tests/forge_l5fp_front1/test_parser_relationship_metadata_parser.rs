use pietto_ast::ast_nodes::Expr;
use pietto_syntax::parser_api::parse_source;

use crate::forge_l5fp_front1::common::{layout_free, parsed, script, span};

#[test]
fn only_relationships_group_names_and_each_group_needs_a_shape() {
    for source in [
        "relationship same(a,b): True\n",
        "relationship same(a,b: Order, c): True\n",
        "relationship same(a,,b: Order): True\n",
        "relationship same(a,b:): True\n",
        "def add(a,b: Int) -> Int: return a + b\n",
        "query q(a,b: Int):\n    from orders\n    select id\n",
    ] {
        let result = parse_source(source, None);
        assert!(result.ast.is_none(), "{source}");
        assert_eq!(result.diagnostics[0].code, "PIE-P1000", "{source}");
    }
}

#[test]
fn shared_shape_names_have_a_file_wide_copy_budget() {
    // Two groups each add 512 copies of a 1024-byte name. Explicit roles add none.
    let group = format!("{}last: {}", "a,".repeat(512), "S".repeat(1024));
    let at_limit = format!("relationship r({group}): True\nrelationship s({group}): True\n");
    parsed(&at_limit, None);
    let source = format!("{at_limit}relationship t(x, y: R): True\n");
    let result = parse_source(&source, None);
    assert!(result.ast.is_none());
    let error = &result.diagnostics[0];
    assert_eq!(error.code, "PIE-P1000");
    assert_eq!(error.location.line, 3);
    assert!(
        error
            .message
            .as_str()
            .unwrap()
            .contains("shared shape name")
    );
}

#[test]
fn grouped_roles_keep_their_order_and_distinct_source_positions() {
    let grouped = parsed(
        "relationship same(\n    a, b: Order, c: Buyer,\n    d, e: Order,\n): a.id == b.id\n",
        Some("roles.pietto"),
    );
    let explicit = parsed(
        "relationship same(a: Order, b: Order, c: Buyer, d: Order, e: Order): a.id == b.id\n",
        Some("roles.pietto"),
    );
    assert_eq!(layout_free(&grouped), layout_free(&explicit));
    let template = grouped
        .nodes
        .get(script(&grouped).relationship_templates[0]);
    let parameters = &template.parameters;
    assert_eq!(
        grouped.nodes.get(parameters[0]).span,
        span("roles.pietto", 2, 5, 2, 6)
    );
    assert_eq!(
        grouped.nodes.get(parameters[1]).span,
        span("roles.pietto", 2, 8, 2, 16)
    );
    assert_eq!(
        grouped.nodes.get(parameters[2]).span,
        span("roles.pietto", 2, 18, 2, 26)
    );
}

/// tests/test_parser_relationship_metadata_parser.py::test_relationship_body_preserves_grouping_and_repeated_parameters
#[test]
fn test_relationship_body_preserves_grouping_and_repeated_parameters() {
    let first = parsed(
        "relationship match(a: Row, a: Row, b: Row):\n    a.id == b.id and (a.region == b.region or not b.active)\n",
        None,
    );
    let second = parsed(
        "relationship match(\n    a: Row, a: Row, b: Row,\n):\n    a.id == b.id and (a.region == b.region or not b.active)\n",
        None,
    );
    assert_eq!(layout_free(&first), layout_free(&second));
    let templates = &script(&first).relationship_templates;
    assert_eq!(templates.len(), 1);
    let template = first.nodes.get(templates[0]);
    let parameters: Vec<_> = template
        .parameters
        .iter()
        .map(|item| first.nodes.get(*item))
        .collect();
    let names: Vec<&str> = parameters.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["a", "a", "b"]);
    assert_ne!(parameters[0].span, parameters[1].span);
    let Expr::BinaryExpr(body) = template.body else {
        panic!("a BinaryExpr body");
    };
    assert_eq!(first.nodes.get(body).operator, "and");
}

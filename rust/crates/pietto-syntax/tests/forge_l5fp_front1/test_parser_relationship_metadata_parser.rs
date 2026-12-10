use pietto_ast::ast_nodes::Expr;

use crate::forge_l5fp_front1::common::{layout_free, parsed, script};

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

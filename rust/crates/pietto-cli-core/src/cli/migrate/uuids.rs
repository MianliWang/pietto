//! Where the MySQL SQL of a single file compared the 16 bytes of a `UUID` with the letters of a text in
//! 0.2.8 and compares two UUIDs now. No text of a source keeps the letters, so each place is only
//! listed.

use pietto_ast::ast_nodes::{Expr, NameOrDotted, Node, NodeId};

use super::Source;

const CHANGE: &str =
    "compares two UUIDs, where MySQL compared the bytes of one with the letters of the text";

pub(super) fn find(
    source: &Source<'_>,
    nodes: &[NodeId],
    mut place: impl FnMut(NodeId, &'static str),
) {
    let has = |operands: &[Expr], name: &str| {
        operands.iter().any(|operand| {
            let span = source.span(*operand);
            source
                .types
                .get(&span)
                .is_some_and(|found| found.resolved_type.name == name)
        })
    };
    for &node in nodes {
        // The check takes no Text beside a UUID but one that spells a UUID.
        let operands = compared(source, node);
        if has(&operands, "UUID") && has(&operands, "Text") {
            place(node, CHANGE);
        }
    }
}

/// The operands that the test at `node` compares.
fn compared(source: &Source<'_>, node: NodeId) -> Vec<Expr> {
    let ast = source.ast;
    match ast.node(node) {
        Node::ComparisonExpr(test) => vec![test.left, test.right],
        Node::BetweenExpr(test) => vec![test.value, test.lower, test.upper],
        Node::MembershipExpr(test) => [&[test.value], &test.options[..]].concat(),
        Node::CallExpr(call)
            if matches!(call.callee, NameOrDotted::NameExpr(name)
                if ast.get(name).name == "same_value") =>
        {
            call.arguments.clone()
        }
        _ => Vec::new(),
    }
}

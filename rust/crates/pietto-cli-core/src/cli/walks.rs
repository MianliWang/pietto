//! The written walk survives in the parser tree, even when its IR is just VALUES.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Id, RelationBody, Script};
use pietto_metadata::_metadata::builder::_location_from_span;
use pietto_metadata::_metadata::model::SemanticMetadataWalk;
use pietto_metadata::py::SpanOrSourceSpan;
use pietto_syntax::cst::Cst;
use pietto_syntax::parser_api::ParseTree;
use pietto_syntax::tokens::*;

/// A mixed file keeps the ordinary admission diagnostics for relation lets, VALUES and sets.
pub(super) fn read(
    tree: &ParseTree,
    ast: &Ast,
    script: Id<Script>,
) -> Option<Vec<SemanticMetadataWalk>> {
    let c = tree.cst();
    let mut written = c
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.rule == RULE_letRelationDefinition);
    let mut walks = Vec::new();
    for definition in &ast.get(script).definitions {
        let block = match definition {
            Definition::SetRelationDef(_) => return None,
            Definition::BlockRelationDef(id) => ast.get(*id),
            _ => continue,
        };
        if !matches!(block.body, RelationBody::SelectBody(_)) {
            return None;
        }
        // The semantic limit on the number of lets has yet to run.
        let owner: Arc<str> = block.name.as_str().into();
        for local in &block.let_relations {
            let item = ast.get(*local);
            if item.span.occurrence != 0 {
                continue;
            }
            let (id, node) = written.next()?;
            let at = c.tk(node.start);
            if (at.line, at.col + 1) != (item.span.line, item.span.column) {
                return None;
            }
            let body = c.rule(id as u32, RULE_recursiveBody)?;
            let vertex = |rule| Some(c.rules(c.rule(body, rule)?, RULE_recursiveVertex));
            let anchors = vertex(RULE_recursiveAnchor)?;
            let steps = vertex(RULE_recursiveStep)?;
            let width = anchors
                .first()
                .or(steps.first())
                .map_or(1, |v| c.rules(*v, RULE_recursiveValue).len());
            let limit = match c.tok(body, NUMBER) {
                Some(number) => Some(c.tk_text(number).replace('_', "").parse().ok()?),
                None => None,
            };
            walks.push(SemanticMetadataWalk {
                owner: owner.clone(),
                name: item.name.clone(),
                limit,
                output: c
                    .rule(body, RULE_identifier)
                    .map_or_else(|| "visits".into(), |n| c.text(n)),
                vertex_width: width as i64,
                anchor: fields(&c, anchors.first()),
                step_from: fields(&c, steps.first()),
                step_to: fields(&c, steps.get(1)),
                location: _location_from_span(Some(SpanOrSourceSpan::Span(&item.span)))?,
            });
        }
    }
    (!walks.is_empty() && written.next().is_none()).then_some(walks)
}

/// Only names are public. The parser requires all three endpoints to be columns or all literals.
fn fields(c: &Cst<'_>, vertex: Option<&u32>) -> Vec<String> {
    vertex
        .into_iter()
        .flat_map(|v| c.rules(*v, RULE_recursiveValue))
        .filter_map(|v| {
            let table = c.text(c.rule(v, RULE_identifier)?);
            let field = c.text(c.rule(v, RULE_fieldName)?);
            Some(format!("{table}.{field}"))
        })
        .collect()
}

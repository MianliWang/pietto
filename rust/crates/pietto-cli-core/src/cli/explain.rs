//! Written JOINs and relation lets, before models and walks introduce their own.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Id, RelationBody, Script};
use pietto_metadata::_metadata::builder::{_location_from_span, LocalRelations};
use pietto_metadata::_metadata::model::SemanticMetadataWalk;
use pietto_metadata::py::SpanOrSourceSpan;
use pietto_project_core::_project::file_relations::FileRelations;
use pietto_syntax::cst::Cst;
use pietto_syntax::parser_api::ParseTree;
use pietto_syntax::tokens::*;

/// A single file has exactly one authored clause at each of these positions.
pub(super) fn joins(tree: &ParseTree) -> BTreeSet<(i64, i64)> {
    let c = tree.cst();
    c.nodes
        .iter()
        .filter(|n| n.rule == RULE_joinClause)
        .map(|n| {
            let at = c.tk(n.start);
            (i64::from(at.line), i64::from(at.col) + 1)
        })
        .collect()
}

/// Keep the admission diagnostics for authored VALUES and sets. A written walk
/// survives in the parser tree even when its lowered body is just VALUES.
pub(super) fn relation_lets(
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
    let mut has_lets = false;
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
            has_lets = true;
            let Some(body) = c.rule(id as u32, RULE_recursiveBody) else {
                if !matches!(item.body, RelationBody::SelectBody(_)) {
                    return None;
                }
                continue;
            };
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
    (has_lets && written.next().is_none()).then_some(walks)
}

/// A checked block has a unique name, and each local has a unique name within it.
pub(super) fn bind(
    ast: &Ast,
    file: FileRelations,
    walks: Vec<SemanticMetadataWalk>,
) -> (LocalRelations, BTreeSet<String>) {
    let recursive: BTreeSet<_> = walks
        .iter()
        .map(|walk| (walk.owner.as_ref(), walk.name.as_str()))
        .collect();
    let mut owners = std::collections::BTreeMap::new();
    let names = file
        .locals
        .into_iter()
        .map(|(symbol, local)| {
            let owner = ast.get(local.owner).name.as_str();
            if !file.walk_layers.contains(&symbol)
                && !recursive.contains(&(owner, local.name.as_str()))
            {
                owners.insert(symbol.clone(), owner.to_owned());
            }
            (symbol, local.name)
        })
        .collect();
    (
        LocalRelations {
            names,
            owners,
            walks,
        },
        file.walk_layers,
    )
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

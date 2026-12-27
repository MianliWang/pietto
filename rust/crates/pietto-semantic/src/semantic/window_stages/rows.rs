//! The rows that the tests of a WHERE keep, in a query of their own: [`tests_as_joins`] writes each
//! `any(...)` as a JOIN, and some aggregates take the rows of one input alone.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use super::sets::Kinds;
use super::*;
use crate::semantic::aggregates::{
    FIRST_AGGREGATE_NAME, LAST_AGGREGATE_NAME, MAX_AGGREGATE_NAME, MIN_AGGREGATE_NAME,
    STRING_AGGREGATE_NAME, is_direct_field_argument, semantic_aggregate_call_name,
};
use crate::semantic::generators::{GROUP_SOURCE, generator_of};
use crate::semantic::known_values::Kind;

/// The relation that holds the rows of `owner`, a query that [`tests_as_joins`] gave, and the query
/// over it; `None` where the query has several inputs or its aggregates can read JOIN rows.
///
/// `kinds` says what the columns are of the relations that `owner` reads, and `refused` what is wrong
/// with a read of a collected one in the query over the rows, if the JOIN rows do not say it.
pub fn rows_of_tests(
    ast: &mut Ast,
    owner: NodeId,
    rules: &StageRules<'_>,
    kinds: &dyn Fn(&Ast, &SelectBody) -> Kinds,
    refused: &dyn Fn(&Ast, NodeId) -> Option<Arc<Diagnostic>>,
) -> Lowered<Option<(String, Id<SelectBody>, NodeId)>> {
    let (Some(body), [input]) = (body_of(ast, owner), rules.inputs) else {
        return Ok(None);
    };
    let mut query = Query::read(ast, &body, rules);
    let nodes = _tree_nodes(ast, owner);
    let windows: HashSet<NodeId> = (nodes.iter())
        .filter_map(|node| ast.cast::<WindowExpr>(*node))
        .map(|window| ast.get(window).call.raw())
        .collect();
    let mut nodes = nodes.into_iter().filter(|node| !windows.contains(node));
    if !query.grouped || !nodes.any(|node| takes_one_input(ast, node, &query.lets)) {
        return Ok(None);
    }
    let name = format!("{ROWS}{}", rules.key);
    let binding_name = matches!(body.from_clause, SelectFrom::FromClause(_));
    let from_clause = SelectFrom::FromClause(ast.push(FromClause {
        span: span(ast, body.from_clause.raw()).clone(),
        source_name: name.clone(),
        binding_name: binding_name.then(|| input.binding.clone()),
    }));
    let own = SelectBody {
        where_clause: None,
        join_clauses: Vec::new(),
        ..body.clone()
    };
    // No relation `let` holds a collected relation.
    let mut fields = input.fields.clone();
    let mut lists = BTreeSet::new();
    for columns in kinds(ast, &own).values() {
        let found = (columns.iter()).filter(|(_, known)| known.kind == Kind::List);
        lists.extend(found.filter_map(|(name, _)| fields.take(name)));
    }
    let over = ast.push(SelectBody { from_clause, ..own });
    if let Some(read) = query.names_one(ast, over, &lists) {
        return refused(ast, read).map_or(Ok(None), Err);
    }
    if fields.is_empty() {
        return Ok(None);
    }
    let mut where_clause = body.where_clause;
    if let Some(clause) = where_clause {
        query.expand_lets(ast)?;
        let mut node = ast.get(clause).clone();
        // The rest of the tests stays the author's, whose text the warnings read.
        node.expression = rewrite_value(ast, node.expression, &mut |ast, leaf| {
            let Expr::NameExpr(name) = leaf else {
                return Ok(None);
            };
            if !query.lets.contains_key(&ast.get(name).name) {
                return Ok(None);
            }
            let value = query.write_out(ast, leaf)?;
            ast.note_written(value.raw(), leaf.raw());
            Ok(Some(value))
        })?;
        where_clause = Some(ast.push(node));
    }
    // The query's own select, behind which no error of its WHERE stands.
    let at = (body.select_items.first()).map_or(&body.span, |item| &ast.get(*item).span);
    let at = at.clone();
    let mut select_items = Vec::new();
    for name in fields {
        let occurrence = rules.occurrences.get();
        rules.occurrences.set(occurrence + 1);
        let span = Span {
            occurrence,
            ..at.clone()
        };
        let read = NameExpr {
            span: span.clone(),
            name,
        };
        let expression = Expr::NameExpr(ast.push(read));
        select_items.push(ast.push(SelectItem {
            span,
            alias: None,
            expression,
        }));
    }
    let rows = ast.push(SelectBody {
        where_clause,
        select_items,
        group_by_clause: None,
        order_by_clause: None,
        limit_clause: None,
        satisfying_clause: None,
        qualify_clause: None,
        let_clause: None,
        named_windows: Vec::new(),
        distinct_clause: None,
        naming_declarations: Vec::new(),
        ..body
    });
    Ok(Some((name, rows, over.raw())))
}

impl Query<'_> {
    /// Where `over`, the query without its WHERE and JOINs, names one of the `fields`: a read, or a
    /// `let` that has its name.
    fn names_one(
        &self,
        ast: &Ast,
        over: Id<SelectBody>,
        fields: &BTreeSet<String>,
    ) -> Option<NodeId> {
        let nodes = _tree_nodes(ast, over.raw());
        // An output hides a field of its name there.
        let by_output: HashSet<NodeId> = (nodes.iter())
            .filter(|node| {
                matches!(
                    ast.kind(**node),
                    NodeKind::SatisfyingClause | NodeKind::QualifyClause | NodeKind::OrderByClause
                )
            })
            .flat_map(|node| _tree_nodes(ast, *node))
            .collect();
        nodes.into_iter().find(|node| {
            let name = match ast.node(*node) {
                Node::NameExpr(read) => Some(&read.name)
                    .filter(|name| !by_output.contains(node) || self.output(name).is_none()),
                Node::DottedNameExpr(read) => read.parts.last(),
                Node::LetBinding(bound) => Some(&bound.name),
                _ => None,
            };
            name.is_some_and(|name| fields.contains(name))
        })
    }
}

/// Whether the relation `name`, which a query with groups reads, is one that [`rows_of_tests`] gave.
#[must_use]
pub fn holds_tested_rows(name: &str) -> bool {
    name.starts_with(ROWS)
}

/// Whether `node` is an aggregate that takes the rows of one input and is refused over JOIN rows: a
/// generator over `group`, `first`, `last`, a `min` or `max` that computes its value, and a
/// `string_agg` that reads no field.
fn takes_one_input(ast: &Ast, node: NodeId, lets: &IndexMap<String, Expr>) -> bool {
    if generator_of(ast, node).is_some_and(|id| ast.get(id).source == [GROUP_SOURCE]) {
        return true;
    }
    let Some(call) = ast.cast::<CallExpr>(node) else {
        return false;
    };
    let Some(&argument) = ast.get(call).arguments.first() else {
        return false;
    };
    match semantic_aggregate_call_name(ast, Expr::CallExpr(call)).as_deref() {
        Some(FIRST_AGGREGATE_NAME | LAST_AGGREGATE_NAME) => true,
        Some(MIN_AGGREGATE_NAME | MAX_AGGREGATE_NAME) => {
            !matches!(argument, Expr::ConditionalExpr(_)) && !is_direct_field_argument(argument)
        }
        Some(STRING_AGGREGATE_NAME) => {
            let mut nodes = _tree_nodes(ast, argument.raw()).into_iter();
            !nodes.any(|node| match Expr::of(ast, node) {
                Some(Expr::NameExpr(id)) => !lets.contains_key(&ast.get(id).name),
                node => matches!(node, Some(Expr::DottedNameExpr(_))),
            })
        }
        _ => false,
    }
}

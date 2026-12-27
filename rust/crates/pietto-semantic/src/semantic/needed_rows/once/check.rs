//! The check of rule W, from the law and not from the step that found it.

use std::collections::{BTreeSet, HashSet};

use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, AuthoredWindowFrameKind, Definition, DottedNameExpr, Expr, Id,
    LiteralValue, Node, NodeId, Script, SelectBody, SelectFrom, SelectItem, ValuesBody,
    WindowUseKind,
};
use pietto_ast::codec::encode_shape;

use super::super::edit::{At, declared};
use super::super::{Block, Declarations, Graph, Program, Scope, adds_floats, conjuncts};
use super::edit::{field_of, row_name, shown_name};
use super::{Column, Once, Partner, Read, Step, differs};
use crate::semantic::aggregates::{callee_name, is_semantic_aggregate_call};
use crate::semantic::inline_functions::{_children, _rebuild, _tree_nodes};
use crate::semantic::join_fanout::_output_name;
use crate::semantic::window_stages::select_body;

/// Whether each value that the reader has from a partner stands beside the row of the relation.
///
/// A total is one row, which the reader joins to every row that passes the condition of its JOIN,
/// and a window over all rows says it beside each. The row one key before is one at most, since
/// the groups have these keys without a declared fact, and a window by them in the order of the
/// whole number shows the row that stands directly before: the condition tells whether it is that
/// one.
#[must_use]
pub fn check_read_once<P: Program>(
    ast: &Ast,
    program: &mut P,
    root: &P::Id,
    once: &Once<P::Id>,
) -> bool {
    holds(ast, program, root, once).is_some()
}

fn holds<P: Program>(ast: &Ast, program: &mut P, root: &P::Id, once: &Once<P::Id>) -> Option<()> {
    use AuthoredJoinKind::{Anti, Cross, Inner, Left, Semi};
    let sure = |holds: bool| holds.then_some(());
    let graph = Graph::of(ast, program, root, &mut Declarations::default())?;
    let block = Block::of(ast, program, &once.reader)?;
    sure(!differs(ast, program, &graph, once))?;
    sure(
        (block.joins.iter())
            .all(|join| !join.unnests && matches!(join.kind, Inner | Left | Cross | Semi | Anti)),
    )?;
    let mut inputs = block.inputs.iter();
    let place = inputs.position(|(name, input, any)| {
        *name == once.binding && *input == once.relation && any.is_none()
    })?;
    // Every read of the relation is the one that stays, or one of a partner.
    let mut names = Vec::new();
    let mut pending = vec![once.relation.clone()];
    while let Some(relation) = pending.pop() {
        let reads = graph.reads.get(&relation)?;
        sure(!reads.is_empty())?;
        for (reader, node) in reads {
            if *reader != once.reader {
                sure(relation == once.relation)?;
                if !pending.contains(reader) {
                    pending.push(reader.clone());
                }
                continue;
            }
            names.push(match ast.node(*node) {
                Node::JoinClause(join) => (join.target_binding_name.clone(), false),
                Node::RelationScalarExpr(read) => (read.relation_name.clone(), true),
                Node::FromClause(_) => (block.inputs.first()?.0.clone(), false),
                _ => return None,
            });
        }
    }
    names.retain(|(name, scalar)| *scalar || *name != once.binding);
    let mut partners: Vec<(String, bool)> = (once.partners.iter())
        .map(|partner| (partner.name.clone(), partner.read == Read::Scalar))
        .collect();
    names.sort_unstable();
    partners.sort_unstable();
    sure(names == partners && !names.is_empty())?;
    for partner in &once.partners {
        let at = match partner.read {
            Read::Scalar => None,
            Read::Joined | Read::Kept => {
                let mut inputs = block.inputs.iter();
                Some(inputs.position(|(name, _, any)| *name == partner.name && any.is_none())?)
            }
        };
        let join = at.and_then(|at| block.joins.iter().find(|join| join.target == at));
        sure(at.is_none() || join.is_some_and(|join| !join.asof))?;
        // Its condition moves behind the later JOINs, which test more rows then.
        let moves = join.is_some_and(|join| join.kind == Inner);
        sure(!moves || at.is_some_and(|at| block.behind_cannot_fail(at)))?;
        let relation = match at {
            Some(at) => block.input(at)?.clone(),
            None => program.named(&once.reader, &partner.name)?,
        };
        let totals = (partner.columns.iter()).all(|(_, column)| matches!(column, Column::Total(_)));
        if totals {
            // The one row meets each row of the relation, so the reader has one of these.
            let kept = |at: usize| {
                let mut joins = block.joins.iter().filter(|join| join.target == at);
                at == 0 || joins.any(|join| matches!(join.kind, Inner | Cross))
            };
            sure(kept(place) && at.is_none_or(kept))?;
            all_rows(ast, program, &relation, once, &partner.columns)?;
        } else {
            let join = join?;
            sure(matches!(
                (join.kind, partner.read),
                (Left, Read::Kept) | (Inner, Read::Joined)
            ))?;
            let Some((_, Column::Before(step, ..))) = partner.columns.first() else {
                return None;
            };
            let own = shown_values(ast, program, &relation, once, &partner.columns, step)?;
            // The condition says the same of the two rows as the step.
            let mut parts = BTreeSet::new();
            let mut steps = 0;
            for (test, scope) in block.on(join) {
                let Expr::ComparisonExpr(id) = test else {
                    return None;
                };
                let node = ast.get(id);
                // The row, its field of the relation, and the number that is added to it.
                let side = |value: Expr| {
                    let ((from, name), more) = block.whole(value, scope)?;
                    if from == place {
                        return Some((true, name, more));
                    }
                    let mut own = own.iter().filter(|_| Some(from) == at);
                    let (_, field, first) = own.find(|(shown, ..)| *shown == name)?;
                    Some((false, field.clone(), first.checked_add(more)?))
                };
                let (mut before, mut row) = (side(node.left)?, side(node.right)?);
                if before.0 {
                    std::mem::swap(&mut before, &mut row);
                }
                sure(node.operator == "==" && !before.0 && row.0 && before.1 == row.1)?;
                let apart = before.2.checked_sub(row.2)?;
                if before.1 == step.order {
                    sure(apart == 1)?;
                    steps += 1;
                } else {
                    sure(apart == 0)?;
                    parts.insert(before.1);
                }
            }
            sure(steps == 1 && parts == step.parts)?;
            // The analysis of the rows knows the groups by other means.
            let rows = program.rows(ast, &once.relation)?;
            let known = |name: &String| step.parts.contains(name) || *name == step.order;
            sure(rows.rules.iter().any(|rule| {
                rule.is_key()
                    && !rule.not_none
                    && rule.relied.is_empty()
                    && rule.given.iter().all(known)
            }))?;
        }
    }
    Some(())
}

/// Whether the outputs of `relation` are the totals `columns` of all rows of the relation.
fn all_rows<P: Program>(
    ast: &Ast,
    program: &mut P,
    relation: &P::Id,
    once: &Once<P::Id>,
    columns: &[(String, Column)],
) -> Option<()> {
    let sure = |holds: bool| holds.then_some(());
    let block = Block::of(ast, program, relation)?;
    alone(&block, once)?;
    sure(!adds_floats(&block))?;
    let outputs = &block.clauses.select;
    sure(outputs.len() == columns.len())?;
    for (item, (name, column)) in outputs.iter().zip(columns) {
        let value = ast.get(*item).expression;
        sure(_output_name(ast, *item) == Some(name) && *column == Column::Total(value))?;
        // Each field stands in an aggregate.
        let mut pending = vec![(value.raw(), false)];
        while let Some((node, mut within)) = pending.pop() {
            match Expr::of(ast, node) {
                Some(read @ (Expr::NameExpr(_) | Expr::DottedNameExpr(_))) => {
                    let field = block.field(read, Scope::Row)?;
                    block.type_of(&field).filter(|_| within)?;
                }
                Some(call) => within |= is_semantic_aggregate_call(ast, call),
                None => {}
            }
            pending.extend(_children(ast, node).into_iter().map(|node| (node, within)));
        }
    }
    Some(())
}

/// Whether `block` reads the relation alone, and all of its rows.
fn alone<R: Clone + Eq + std::hash::Hash>(block: &Block<'_, R>, once: &Once<R>) -> Option<()> {
    let clauses = &block.clauses;
    let windows = _tree_nodes(block.ast, block.definition.raw())
        .into_iter()
        .any(|node| matches!(Expr::of(block.ast, node), Some(Expr::WindowExpr(_))));
    let whole = block.joins.is_empty()
        && block.filters().is_empty()
        && block.input(0) == Some(&once.relation)
        && clauses.group.is_none()
        && clauses.having.is_none()
        && clauses.limit.is_none()
        && !clauses.distinct
        && !windows;
    whole.then_some(())
}

/// What each output of `relation` that is a column of the partner shows of a row of the relation: a
/// field and a number that it adds.
fn shown_values<P: Program>(
    ast: &Ast,
    program: &mut P,
    relation: &P::Id,
    once: &Once<P::Id>,
    columns: &[(String, Column)],
    step: &Step,
) -> Option<Vec<(String, String, i64)>> {
    let itself = *relation == once.relation;
    let block = (!itself)
        .then(|| Block::of(ast, program, relation))
        .flatten();
    if !itself {
        alone(block.as_ref()?, once)?;
    }
    let mut shown = Vec::new();
    for (name, column) in columns {
        let Column::Before(own, field, more) = column else {
            return None;
        };
        let value = match &block {
            None => Some((name.clone(), 0)),
            Some(block) => {
                let value = block.output(name)?;
                let ((_, field), more) = block.whole(value, Scope::Row)?;
                Some((field, more))
            }
        };
        if own != step || value != Some((field.clone(), *more)) {
            return None;
        }
        shown.push((name.clone(), field.clone(), *more));
    }
    Some(shown)
}

/// Whether the edit made `after` of `before`, the scripts of the reader and of the relation, and
/// changed nothing else: the relation stands under another name, one of its name shows its rows
/// with what the law says of each new column, and the reader has the same conditions and reads the
/// columns in place of the partners' fields.
#[must_use]
pub fn only_reads_once<R>(
    ast: &mut Ast,
    [before, after]: [[Id<Script>; 2]; 2],
    [reader, relation]: [&At; 2],
    once: &Once<R>,
) -> bool {
    if before[0] == before[1] {
        let both = (Some(reader), Some(relation));
        return changes(ast, [before[0], after[0]], both, once).is_some();
    }
    changes(ast, [before[0], after[0]], (Some(reader), None), once).is_some()
        && changes(ast, [before[1], after[1]], (None, Some(relation)), once).is_some()
}

/// A declaration or a relation `let`: its declaration, its name if it is a `let`, what the
/// declaration says beside its body, and the node of the body.
type Piece = (String, Option<String>, String, NodeId);

fn pieces(ast: &mut Ast, script: Id<Script>) -> Vec<Piece> {
    let mut pieces = Vec::new();
    for definition in ast.get(script).definitions.clone() {
        let name = declared(ast, definition).unwrap_or_default().to_owned();
        match definition {
            Definition::BlockRelationDef(id) => {
                let block = ast.get(id).clone();
                for item in block.let_relations {
                    let local = ast.get(item);
                    let head = format!("{:?}", local.captures);
                    let place = (name.clone(), Some(local.name.clone()));
                    pieces.push((place.0, place.1, head, local.body.raw()));
                }
                let head = format!("{:?} {:?}", block.kind, block.parameters);
                pieces.push((name, None, head, block.body.raw()));
            }
            Definition::SetRelationDef(id) => {
                let node = ast.get(id);
                let head = format!("{:?} []", node.kind);
                pieces.push((node.name.clone(), None, head, node.body.raw()));
            }
            Definition::TableDef(_) | Definition::QueryDef(_) => {
                let (kind, parameters) = match definition {
                    Definition::QueryDef(id) => ("Query", ast.get(id).parameters.clone()),
                    _ => ("Table", Vec::new()),
                };
                let head = format!("{kind} {parameters:?}");
                let body = select_body(ast, definition.raw());
                let body = body.map_or(definition.raw(), |body| body.raw());
                pieces.push((name, None, head, body));
            }
            other => pieces.push((String::new(), None, String::new(), other.raw())),
        }
    }
    pieces
}

fn changes<R>(
    ast: &mut Ast,
    [before, after]: [Id<Script>; 2],
    (reader, relation): (Option<&At>, Option<&At>),
    once: &Once<R>,
) -> Option<()> {
    let sure = |holds: bool| holds.then_some(());
    let is = |piece: &Piece, at: Option<&At>| {
        at.is_some_and(|at| piece.0 == at.declaration && piece.1 == at.local)
    };
    let (mut was, mut now) = (pieces(ast, before), pieces(ast, after));
    if let Some(at) = relation {
        let shown = now.iter().position(|piece| is(piece, relation))?;
        let (_, _, head, body) = now.remove(shown);
        shows(ast, body, &at.rows(), once)?;
        for piece in was.iter_mut().filter(|piece| piece.0 == at.declaration) {
            match &at.local {
                Some(local) if piece.1.as_ref() == Some(local) => piece.1 = Some(at.rows()),
                Some(_) => {}
                None => {
                    if piece.1.is_none() {
                        sure(piece.2 == head)?;
                    }
                    piece.0 = at.rows();
                }
            }
        }
    }
    if let Some(reader) = reader {
        for partner in &once.partners {
            // A `let` that only the partner was: a program with one that something reads has none.
            let own = |piece: &Piece| piece.0 == reader.declaration && piece.1 == partner.relation;
            if partner.relation.is_some() && !now.iter().any(own) {
                was.retain(|piece| !own(piece));
            }
            let named = |piece: &Piece| piece.0 == row_name(&partner.name) && piece.1.is_none();
            if let Some(place) = now
                .iter()
                .position(named)
                .filter(|_| !was.iter().any(named))
            {
                let (.., body) = now.remove(place);
                let body = ast.cast::<ValuesBody>(body).map(|id| ast.get(id))?;
                sure(body.rows.len() == 1)?;
            }
        }
    }
    sure(was.len() == now.len())?;
    for (one, other) in was.into_iter().zip(now) {
        sure(one.0 == other.0 && one.1 == other.1 && one.2 == other.2)?;
        if is(&one, reader) {
            let body = |node: NodeId| ast.cast::<SelectBody>(node).map(|id| ast.get(id).clone());
            let (one, other) = (body(one.3)?, body(other.3)?);
            sure(reads(ast, one, once, true)? == reads(ast, other, once, false)?)?;
        } else if one.3 != other.3 {
            sure(encode_shape(ast, one.3).ok()? == encode_shape(ast, other.3).ok()?)?;
        }
    }
    let (before, after) = (ast.get(before), ast.get(after));
    sure(
        before.module_statements == after.module_statements
            && before.models == after.models
            && before.constants == after.constants
            && before.relationships == after.relationships
            && before.relationship_templates == after.relationship_templates,
    )
}

/// What the reader does, without the partners' JOINs and where each condition stands: a body with
/// each read of a partner as one of the relation, and all its conditions. No JOIN of it is a RIGHT
/// or FULL one, so a condition keeps the same rows wherever its inputs are there, in the `where` or
/// in the `on` of an INNER JOIN with one constant row.
fn reads<R>(
    ast: &mut Ast,
    mut body: SelectBody,
    once: &Once<R>,
    authored: bool,
) -> Option<(String, Vec<String>)> {
    let bare: HashSet<&str> = (once.partners.iter().flat_map(|partner| &partner.bare))
        .map(String::as_str)
        .collect();
    let mut tests: Vec<Expr> = Vec::new();
    let partner = |name: &str| {
        let mut partners = once.partners.iter();
        partners.find(|partner| partner.name == name && partner.read != Read::Scalar)
    };
    let mut joins = Vec::new();
    for join in std::mem::take(&mut body.join_clauses) {
        let node = ast.get(join);
        let name = &node.target_binding_name;
        let on = node.on_clause.map(|on| ast.get(on).expression);
        let row = |partner: &Partner| {
            let row = row_name(&partner.name);
            *name == row && node.target_relation_name == row && node.kind == AuthoredJoinKind::Inner
        };
        match partner(name)
            .filter(|_| authored)
            .map(|partner| partner.read)
        {
            Some(Read::Joined) => tests.extend(on),
            Some(_) => {}
            None if !authored && once.partners.iter().any(row) => tests.extend(on),
            None => joins.push(join),
        }
    }
    body.join_clauses = joins;
    if authored {
        (body.naming_declarations).retain(|item| partner(&ast.get(*item).name).is_none());
    }
    let filters = std::mem::take(&mut body.join_filters);
    tests.extend(filters.into_iter().map(|filter| ast.get(filter).expression));
    tests.extend(
        body.where_clause
            .take()
            .map(|clause| ast.get(clause).expression),
    );
    let as_shown = |ast: &mut Ast, node: NodeId| {
        let shown = _rebuild(
            ast,
            node,
            &mut |ast, old, new| {
                let shown = field_of(ast, once, &bare, old).and_then(|(partner, field)| {
                    Some(shown_name(once.partners.get(partner)?, &field))
                });
                let Some(shown) = shown else {
                    return new;
                };
                let node = DottedNameExpr {
                    span: crate::py::span(ast, old).clone(),
                    parts: vec![once.binding.clone(), shown],
                };
                ast.push(node).raw()
            },
            None,
        );
        encode_shape(ast, shown).ok()
    };
    // The outputs keep their names, which one that is a field alone does not say.
    let names: Vec<_> = body
        .select_items
        .iter()
        .map(|item| _output_name(ast, *item).map(str::to_owned))
        .collect();
    for (item, alias) in body.select_items.iter_mut().zip(names) {
        let expression = ast.get(*item).expression;
        let span = ast.get(*item).span.clone();
        *item = ast.push(SelectItem {
            span,
            alias,
            expression,
        });
    }
    let mut conditions = Vec::new();
    for test in tests
        .into_iter()
        .flat_map(|test| conjuncts(ast, test))
        .collect::<Vec<_>>()
    {
        conditions.push(as_shown(ast, test.raw())?);
    }
    conditions.sort_unstable();
    let body = ast.push(body);
    Some((as_shown(ast, body.raw())?, conditions))
}

/// Whether `body` shows each row of the relation, with columns that have the values of the law.
fn shows<R>(ast: &Ast, body: NodeId, rows: &str, once: &Once<R>) -> Option<()> {
    let body = ast.cast::<SelectBody>(body).map(|id| ast.get(id))?;
    let sure = |holds: bool| holds.then_some(());
    let SelectFrom::FromClause(from) = body.from_clause else {
        return None;
    };
    sure(ast.get(from).source_name == rows && ast.get(from).binding_name.is_none())?;
    let plain = matches!(
        body,
        SelectBody {
            where_clause: None,
            group_by_clause: None,
            order_by_clause: None,
            limit_clause: None,
            satisfying_clause: None,
            qualify_clause: None,
            let_clause: None,
            distinct_clause: None,
            ..
        }
    ) && body.named_windows.is_empty()
        && body.join_clauses.is_empty()
        && body.naming_declarations.is_empty()
        && body.join_filters.is_empty();
    sure(plain)?;
    let mut items = body.select_items.iter().map(|item| ast.get(*item));
    for (field, _) in &once.fields {
        let item = items.next()?;
        sure(item.alias.as_ref() == Some(field) && told(ast, item.expression, false) == *field)?;
    }
    for item in items {
        let name = item.alias.as_ref()?;
        let mut columns = once.partners.iter().flat_map(|partner| {
            let columns = partner.columns.iter();
            columns.map(move |(field, column)| (partner, field, column))
        });
        let (partner, _, column) =
            columns.find(|(partner, field, _)| shown_name(partner, field) == *name)?;
        let law = match column {
            Column::Total(value) => told(ast, *value, true),
            Column::Before(step, field, more) => {
                let parts: Vec<&str> = step.parts.iter().map(String::as_str).collect();
                let over = format!("over({}; {})", parts.join(", "), step.order);
                let before = |field: &str| format!("lag({field}) {over}");
                let plus = |value: String, more: i64| match more {
                    0 => value,
                    more if more < 0 => format!("({value} - {})", more.unsigned_abs()),
                    more => format!("({value} + {more})"),
                };
                let value = plus(before(field), *more);
                let never = once.fields.contains(&(field.clone(), true));
                match partner.read {
                    read if read == Read::Kept || *field == step.order && !never => {
                        let mut is =
                            format!("({} == {})", plus(before(&step.order), 1), step.order);
                        for field in std::iter::once(step.order.as_str()).chain(parts) {
                            is = format!("({field} is not None and {is})");
                        }
                        format!("({value} if {is} else None)")
                    }
                    // The first row, which has none, does not pass the condition of the JOIN.
                    _ if *more == 0 && never => {
                        format!("coalesce({value}, {field})")
                    }
                    _ => value,
                }
            }
        };
        sure(told(ast, item.expression, false) == law)?;
    }
    Some(())
}

/// `value` as a text, each field by its own name; with `totals` an aggregate as a window over all
/// rows.
fn told(ast: &Ast, value: Expr, totals: bool) -> String {
    let told = |value: Expr| told(ast, value, totals);
    let list = |values: &[Expr]| {
        let values: Vec<String> = values.iter().map(|value| told(*value)).collect();
        values.join(", ")
    };
    let call = |id| {
        let node = ast.get(id);
        format!("{}({})", callee_name(ast, id), list(&node.arguments))
    };
    let not = |negated: bool| if negated { " not" } else { "" };
    match value {
        Expr::NameExpr(id) => ast.get(id).name.clone(),
        Expr::DottedNameExpr(id) => ast.get(id).parts.last().cloned().unwrap_or_default(),
        Expr::LiteralExpr(id) => match &ast.get(id).value {
            LiteralValue::None => "None".to_owned(),
            LiteralValue::Int(number) => number.repr().unwrap_or_default(),
            other => format!("{other:?}"),
        },
        Expr::CallExpr(id) if totals && is_semantic_aggregate_call(ast, value) => {
            format!("{} over(; )", call(id))
        }
        Expr::CallExpr(id) => call(id),
        Expr::WindowExpr(id) => {
            let node = ast.get(id);
            let spec = ast.get(node.spec);
            let order: Vec<Expr> = (spec.order_by.iter())
                .map(|item| ast.get(*item))
                .filter(|item| item.direction.is_none() && item.nulls.is_none())
                .map(|item| item.expression)
                .collect();
            let plain = node.use_kind == WindowUseKind::Inline
                && node.base.is_none()
                && node.nth_direction.is_none()
                && node.null_treatment.is_none()
                && order.len() == spec.order_by.len()
                && ast.get(spec.frame).kind == AuthoredWindowFrameKind::Omitted
                && node.identity.name == callee_name(ast, node.call);
            let over = format!("over({}; {})", list(&spec.partition_by), list(&order));
            format!(
                "{} {over}{}",
                call(node.call),
                if plain { "" } else { " ?" }
            )
        }
        Expr::UnaryExpr(id) => format!("({} {})", ast.get(id).operator, told(ast.get(id).operand)),
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            format!(
                "({} {} {})",
                told(node.left),
                node.operator,
                told(node.right)
            )
        }
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            format!(
                "({} {} {})",
                told(node.left),
                node.operator,
                told(node.right)
            )
        }
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            let (value, test) = (told(node.when_true), told(node.condition));
            format!("({value} if {test} else {})", told(node.when_false))
        }
        Expr::IsNullExpr(id) => {
            let node = ast.get(id);
            format!("{} is{} None", told(node.value), not(node.negated))
        }
        Expr::BetweenExpr(id) => {
            let node = ast.get(id);
            let bounds = list(&[node.lower, node.upper]);
            format!("({} between {bounds})", told(node.value))
        }
        Expr::MembershipExpr(id) => {
            let node = ast.get(id);
            let options = list(&node.options);
            format!("({}{} in {options})", told(node.value), not(node.negated))
        }
        // No total and no row before holds another expression.
        other => format!("{other:?} ?"),
    }
}

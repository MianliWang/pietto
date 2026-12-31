//! Mirror of `pietto._project.relation_captures` (`src/pietto/_project/relation_captures.py`, 504 lines; Pietto 191f0eed).
//! Capture lines of relation lets: authored structure and its refusals.
//!
//! Everything here reads authored syntax only and runs before semantic
//! analysis; the one semantic refusal (a captured field its outer input does
//! not have) is reported by the semantic layer with the code kept here.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, BlockRelationDef, CapturedFieldExpr, Definition, Expr, FieldValue, Id,
    JoinClause, LetRelationDef, NodeId, NodeKind, RelationBody, Script, SelectFrom, Span,
};
use pietto_ast::syntax_admission::explicit_modules_admits;
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_semantic::semantic::aggregates::contains_semantic_aggregate_within;
use pietto_semantic::semantic::type_aliases::DepthExceeded;

use crate::_project::project_values::span_location;

/// py: `_project/relation_captures.py:56` — Phase70 S10 codes.
pub static CAPTURE_DIAGNOSTICS: LazyLock<IndexMap<String, String>> = LazyLock::new(|| {
    [
        ("outer_input", "PIE-S2366"),
        ("duplicate", "PIE-S2367"),
        ("self_correlation", "PIE-S2368"),
        ("field", "PIE-S2369"),
        ("unsupported", "PIE-S2370"),
    ]
    .into_iter()
    .map(|(key, code)| (key.to_owned(), code.to_owned()))
    .collect()
});

/// py: `_project/relation_captures.py:64` — Phase70 S12/S13 codes (LATERAL
/// JOIN of a let with capture lines).
pub static LATERAL_DIAGNOSTICS: LazyLock<IndexMap<String, String>> = LazyLock::new(|| {
    [("prefix", "PIE-S2371"), ("kind", "PIE-S2372")]
        .into_iter()
        .map(|(key, code)| (key.to_owned(), code.to_owned()))
        .collect()
});

/// py: `_project/relation_captures.py:69` — JOIN kinds whose target fields
/// never reach the joined row.
pub const _FILTERING_JOINS: [AuthoredJoinKind; 2] =
    [AuthoredJoinKind::Semi, AuthoredJoinKind::Anti];

/// py: `_project/relation_captures.py:71` — JOIN kinds that may join a let
/// with capture lines (LATERAL, D70.03).
pub const LATERAL_JOINS: [AuthoredJoinKind; 3] = [
    AuthoredJoinKind::Cross,
    AuthoredJoinKind::Inner,
    AuthoredJoinKind::Left,
];

/// py: `_project/relation_captures.py:74` — `_READS`.
pub const _READS: [NodeKind; 3] = [
    NodeKind::RelationExistsExpr,
    NodeKind::RelationScalarExpr,
    NodeKind::RelationMembershipExpr,
];

/// py: `_project/relation_captures.py:76`
pub const _ORDER_HINT: &str = " A let read by `collect`, `scalar`, `in` or `not in`, or joined, may also end in ORDER BY and LIMIT.";

/// The way past a let with capture lines whose body is more than rows that a WHERE chooses.
pub const _OWN_QUERY_HINT: &str = " Write the rest, such as a JOIN, a GROUP BY or a window, as a query of its own, and read that query here with `from`.";

/// py: `_project/relation_captures.py:82`
#[must_use]
pub fn _diagnostic(key: &str, message: &str, span: &Span) -> Arc<Diagnostic> {
    let code = CAPTURE_DIAGNOSTICS
        .get(key)
        .or_else(|| LATERAL_DIAGNOSTICS.get(key))
        .expect("a capture diagnostic key");
    Arc::new(Diagnostic::new(
        code.as_str(),
        Severity::Error,
        message,
        span_location(span),
        None,
    ))
}

/// py: `_project/relation_captures.py:97` — the semantic refusal of a field
/// its captured outer input does not have, or of one that is not known before
/// completion.
#[must_use]
pub fn captured_field_diagnostic(
    capture: &str,
    field: &str,
    span: &Span,
    known: bool,
) -> Arc<Diagnostic> {
    let message = if known {
        format!("Captured input {capture} has no row field {field}.")
    } else {
        format!(
            "Captured field {capture}.{field} is not yet available: the column {field} of \
             {capture} is not known before completion."
        )
    };
    _diagnostic("field", &message, span)
}

fn select_body(ast: &Ast, body: RelationBody) -> Option<&pietto_ast::ast_nodes::SelectBody> {
    match body {
        RelationBody::SelectBody(id) => Some(ast.get(id)),
        _ => None,
    }
}

/// `source.binding_name or source.source_name`.
fn from_binding(ast: &Ast, source: Id<pietto_ast::ast_nodes::FromClause>) -> String {
    let source = ast.get(source);
    source
        .binding_name
        .clone()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| source.source_name.clone())
}

/// py: `_project/relation_captures.py:112` — row binding names of a
/// declaration body with their binding positions (0 is the FROM input,
/// `k + 1` the target of JOIN `k`).
#[must_use]
pub fn outer_row_bindings(ast: &Ast, block: Id<BlockRelationDef>) -> Vec<(String, i64)> {
    let Some(body) = select_body(ast, ast.get(block).body) else {
        return Vec::new();
    };
    let mut bindings = Vec::new();
    if let SelectFrom::FromClause(source) = body.from_clause {
        bindings.push((from_binding(ast, source), 0));
    }
    for (position, join) in body.join_clauses.iter().enumerate() {
        let join = ast.get(*join);
        if !_FILTERING_JOINS.contains(&join.kind) {
            bindings.push((join.target_binding_name.clone(), position as i64 + 1));
        }
    }
    bindings
}

/// py: `_project/relation_captures.py:140` — the position of the JOIN of
/// `block`'s body that reads `let`, if any.
#[must_use]
pub fn lateral_join(
    ast: &Ast,
    block: Id<BlockRelationDef>,
    r#let: Id<LetRelationDef>,
) -> Option<i64> {
    let body = select_body(ast, ast.get(block).body)?;
    let name = &ast.get(r#let).name;
    let positions: Vec<usize> = body
        .join_clauses
        .iter()
        .enumerate()
        .filter(|(_, join)| ast.get(**join).target_relation_name == *name)
        .map(|(position, _)| position)
        .collect();
    match positions[..] {
        [position] => Some(position as i64),
        _ => None,
    }
}

/// py: `_project/relation_captures.py:158` — binding positions an outer JOIN
/// of the body may null-extend.
#[must_use]
pub fn null_extended_bindings(
    ast: &Ast,
    block: Id<BlockRelationDef>,
    r#let: Option<Id<LetRelationDef>>,
) -> BTreeSet<i64> {
    let Some(body) = select_body(ast, ast.get(block).body) else {
        return BTreeSet::new();
    };
    let lateral = r#let.and_then(|r#let| lateral_join(ast, block, r#let));
    let joins = match lateral {
        Some(lateral) => &body.join_clauses[..lateral as usize],
        None => &body.join_clauses[..],
    };
    null_extended_positions(ast, joins)
}

/// The inputs that `joins` may null-extend: 0 is the FROM input, `k + 1` that of JOIN `k`.
#[must_use]
pub fn null_extended_positions(ast: &Ast, joins: &[Id<JoinClause>]) -> BTreeSet<i64> {
    let mut nulled = BTreeSet::new();
    for (position, join) in joins.iter().enumerate() {
        let kind = ast.get(*join).kind;
        let position = position as i64;
        if matches!(kind, AuthoredJoinKind::Left | AuthoredJoinKind::Full) {
            nulled.insert(position + 1);
        }
        if matches!(kind, AuthoredJoinKind::Right | AuthoredJoinKind::Full) {
            nulled.extend(0..=position);
        }
    }
    nulled
}

/// Preorder over the dataclass fields of `roots` (tuples flattened), as the
/// Python walkers push `reversed(fields)`; `visit` returns whether to descend.
pub(crate) fn preorder(ast: &Ast, roots: &[NodeId], mut visit: impl FnMut(NodeId) -> bool) {
    fn push(pending: &mut Vec<NodeId>, value: FieldValue) {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Node(raw) => pending.push(raw),
            FieldValue::Tuple(items) => {
                for item in items.into_iter().rev() {
                    push(pending, item);
                }
            }
        }
    }
    let mut pending: Vec<NodeId> = roots.iter().rev().copied().collect();
    while let Some(raw) = pending.pop() {
        if visit(raw) {
            for (_, value) in ast.fields(raw).into_iter().rev() {
                push(&mut pending, value);
            }
        }
    }
}

fn node_span(ast: &Ast, raw: NodeId) -> &Span {
    ast.node(raw).span().expect("a Node")
}

/// py: `_project/relation_captures.py:181` — every captured field read
/// written in one let body, in source order.
#[must_use]
pub fn captured_field_reads(ast: &Ast, r#let: Id<LetRelationDef>) -> Vec<Id<CapturedFieldExpr>> {
    _captured_reads(ast, &[ast.get(r#let).body.raw()])
}

/// py: `_project/relation_captures.py:187` (`root` is the flattened tuple).
#[must_use]
pub fn _captured_reads(ast: &Ast, roots: &[NodeId]) -> Vec<Id<CapturedFieldExpr>> {
    let mut found = Vec::new();
    preorder(ast, roots, |raw| match ast.cast::<CapturedFieldExpr>(raw) {
        Some(read) => {
            found.push(read);
            false
        }
        None => true,
    });
    found.sort_by_key(|read| {
        let span = &ast.get(*read).span;
        (span.line, span.column)
    });
    found
}

/// py: `_project/relation_captures.py:209`
#[must_use]
pub fn _inner_bindings(ast: &Ast, r#let: Id<LetRelationDef>) -> BTreeSet<String> {
    match ast.get(r#let).body {
        RelationBody::SetOperationBody(body) => ast
            .get(body)
            .operands
            .iter()
            .map(|operand| ast.get(*operand).relation_name.clone())
            .collect(),
        RelationBody::SelectBody(body) => {
            let body = ast.get(body);
            let mut names = BTreeSet::from([match body.from_clause {
                SelectFrom::FromClause(source) => from_binding(ast, source),
                SelectFrom::TableFunctionFromClause(source) => ast.get(source).binding_name.clone(),
            }]);
            for join in &body.join_clauses {
                names.insert(ast.get(*join).target_binding_name.clone());
            }
            names
        }
        RelationBody::ValuesBody(_) => BTreeSet::new(),
    }
}

/// py: `_project/relation_captures.py:228` — whether the reads of `let` may
/// take its ORDER BY and LIMIT.
#[must_use]
pub fn takes_order_and_limit(
    ast: &Ast,
    block: Id<BlockRelationDef>,
    r#let: Id<LetRelationDef>,
) -> bool {
    let block = ast.get(block);
    let name = &ast.get(r#let).name;
    if let Some(body) = select_body(ast, block.body)
        && body
            .join_clauses
            .iter()
            .any(|join| ast.get(*join).target_relation_name == *name)
    {
        return true;
    }
    let mut nodes = Vec::new();
    _walk(ast, &[block.body.raw()], &mut nodes);
    if nodes.iter().any(|node| {
        matches!(
            ast.kind(*node),
            NodeKind::RelationScalarExpr | NodeKind::RelationMembershipExpr
        ) && _read_name(ast, *node) == *name
    }) {
        return true;
    }
    let lets: Vec<NodeId> = block.let_relations.iter().map(|id| id.raw()).collect();
    _walk(ast, &lets, &mut nodes);
    nodes.iter().any(|node| {
        ast.kind(*node) == NodeKind::CollectRelationExpr && _read_name(ast, *node) == *name
    })
}

/// Whether a JOIN of the block's body reads `let` by an alias, `let o = NAME`: the body keeps its
/// aliases where another error stops the file.
fn joined_by_alias(ast: &Ast, block: Id<BlockRelationDef>, r#let: Id<LetRelationDef>) -> bool {
    let Some(body) = select_body(ast, ast.get(block).body) else {
        return false;
    };
    let mut names = BTreeSet::from([&ast.get(r#let).name]);
    for alias in &body.naming_declarations {
        let alias = ast.get(*alias);
        if let Expr::NameExpr(read) = alias.expression
            && names.contains(&ast.get(read).name)
        {
            names.insert(&alias.name);
        }
    }
    (body.join_clauses.iter()).any(|join| names.contains(&ast.get(*join).target_relation_name))
}

/// py: `_project/relation_captures.py:261` — FROM a relation (not a table
/// function), an optional WHERE and an ungrouped, window-free SELECT; when
/// `ordered` it may end in ORDER BY and LIMIT whose ORDER BY reads no
/// captured field and no aggregate. `frames` are the Python frames it may push, its own
/// included: `Err` where its aggregate walks raise RecursionError.
pub fn admitted_capture_body(
    ast: &Ast,
    r#let: Id<LetRelationDef>,
    ordered: bool,
    frames: u32,
) -> Result<bool, DepthExceeded> {
    let Some(body) = select_body(ast, ast.get(r#let).body) else {
        return Ok(false);
    };
    if !ordered && body.limit_clause.is_some() {
        return Ok(false);
    }
    if let Some(order_by) = body.order_by_clause {
        let item_frames = frames.saturating_sub(2);
        if !ordered || !_captured_reads(ast, &[order_by.raw()]).is_empty() {
            return Ok(false);
        }
        for item in &ast.get(order_by).items {
            if contains_semantic_aggregate_within(ast, ast.get(*item).expression, item_frames)? {
                return Ok(false);
            }
        }
    }
    plain_capture_body(ast, r#let, frames)
}

/// [`admitted_capture_body`] but for the let's ORDER BY and LIMIT.
fn plain_capture_body(
    ast: &Ast,
    r#let: Id<LetRelationDef>,
    frames: u32,
) -> Result<bool, DepthExceeded> {
    let Some(body) = select_body(ast, ast.get(r#let).body) else {
        return Ok(false);
    };
    // Python walks each item inside an `any(...)` genexpr, one frame below this one.
    let item_frames = frames.saturating_sub(2);
    if !(matches!(body.from_clause, SelectFrom::FromClause(_))
        && body.join_clauses.is_empty()
        && body.let_clause.is_none()
        && body.group_by_clause.is_none()
        && body.satisfying_clause.is_none()
        && body.qualify_clause.is_none()
        && body.named_windows.is_empty()
        && body.distinct_clause.is_none())
    {
        return Ok(false);
    }
    for item in &body.select_items {
        let expression = ast.get(*item).expression;
        if ast.kind(expression.raw()) == NodeKind::WindowExpr
            || contains_semantic_aggregate_within(ast, expression, item_frames)?
        {
            return Ok(false);
        }
    }
    match body.where_clause {
        None => Ok(true),
        Some(clause) => Ok(!contains_semantic_aggregate_within(
            ast,
            ast.get(clause).expression,
            frames.saturating_sub(1),
        )?),
    }
}

/// py: `_project/relation_captures.py:307` — collect relation names read by
/// FROM, JOIN, set operands and expressions, a `collect` read included
/// (`root` is the flattened tuple).
pub fn _walk(ast: &Ast, roots: &[NodeId], found: &mut Vec<NodeId>) {
    preorder(ast, roots, |raw| {
        let kind = ast.kind(raw);
        if matches!(
            kind,
            NodeKind::FromClause
                | NodeKind::JoinClause
                | NodeKind::SetOperand
                | NodeKind::CollectRelationExpr
        ) || _READS.contains(&kind)
        {
            found.push(raw);
        }
        true
    });
}

/// py: `_project/relation_captures.py:327`
#[must_use]
pub fn _read_name(ast: &Ast, node: NodeId) -> String {
    use pietto_ast::ast_nodes as a;
    fn name<T: a::AstNode>(ast: &Ast, node: NodeId, field: fn(&T) -> &String) -> Option<String> {
        ast.cast::<T>(node).map(|id| field(ast.get(id)).clone())
    }
    name::<a::FromClause>(ast, node, |n| &n.source_name)
        .or_else(|| name::<a::JoinClause>(ast, node, |n| &n.target_relation_name))
        .or_else(|| name::<a::SetOperand>(ast, node, |n| &n.relation_name))
        .or_else(|| name::<a::RelationExistsExpr>(ast, node, |n| &n.relation_name))
        .or_else(|| name::<a::RelationScalarExpr>(ast, node, |n| &n.relation_name))
        .or_else(|| name::<a::RelationMembershipExpr>(ast, node, |n| &n.relation_name))
        .or_else(|| name::<a::CollectRelationExpr>(ast, node, |n| &n.relation_name))
        .expect("a relation read has a relation name")
}

/// py: `_project/relation_captures.py:337`; `frames` as in [`capture_diagnostics`].
pub fn _block_diagnostics(
    ast: &Ast,
    block_id: Id<BlockRelationDef>,
    frames: u32,
) -> Result<Vec<Arc<Diagnostic>>, DepthExceeded> {
    let block = ast.get(block_id);
    let mut found = Vec::new();
    let outer = outer_row_bindings(ast, block_id);
    let captured: Vec<Id<LetRelationDef>> = block
        .let_relations
        .iter()
        .copied()
        .filter(|r#let| !ast.get(*r#let).captures.is_empty())
        .collect();
    for let_id in &captured {
        let r#let = ast.get(*let_id);
        let mut seen = BTreeSet::new();
        let inner = _inner_bindings(ast, *let_id);
        for clause in &r#let.captures {
            let clause = ast.get(*clause);
            let name = &clause.name;
            if !seen.insert(name.as_str()) {
                found.push(_diagnostic(
                    "duplicate",
                    &format!(
                        "Capture {name} is written more than once in let {}.",
                        r#let.name
                    ),
                    &clause.span,
                ));
                continue;
            }
            if inner.contains(name) {
                found.push(_diagnostic(
                    "self_correlation",
                    &format!(
                        "Capture {name} is also an input of let {}; \
                         rename that input through another let.",
                        r#let.name
                    ),
                    &clause.span,
                ));
            } else if outer.iter().filter(|(binding, _)| binding == name).count() != 1 {
                found.push(_diagnostic(
                    "outer_input",
                    &format!(
                        "Capture {name} does not name one FROM or JOIN row input of {}.",
                        block.name
                    ),
                    &clause.span,
                ));
            }
        }
        let table_function = matches!(
            select_body(ast, r#let.body).map(|body| body.from_clause),
            Some(SelectFrom::TableFunctionFromClause(_))
        );
        let gated = (matches!(r#let.body, RelationBody::ValuesBody(_))
            && !explicit_modules_admits(NodeKind::ValuesBody))
            || (table_function && !explicit_modules_admits(NodeKind::TableFunctionFromClause));
        let ordered = takes_order_and_limit(ast, block_id, *let_id)
            || joined_by_alias(ast, block_id, *let_id);
        let callee_frames = frames.saturating_sub(1);
        if !gated && !admitted_capture_body(ast, *let_id, ordered, callee_frames)? {
            let own_query = if plain_capture_body(ast, *let_id, callee_frames)? {
                ""
            } else {
                _OWN_QUERY_HINT
            };
            let message = if table_function {
                format!(
                    "Let {} with capture lines reads a table function; \
                     read it through another let.",
                    r#let.name
                )
            } else if ordered {
                format!(
                    "Let {} with capture lines may use only FROM, WHERE, an ungrouped SELECT, \
                     an ungrouped ORDER BY without captured fields and LIMIT.{own_query}",
                    r#let.name
                )
            } else {
                format!(
                    "Let {} with capture lines may use only FROM, WHERE and an ungrouped SELECT.{}",
                    r#let.name,
                    if admitted_capture_body(ast, *let_id, true, callee_frames)? {
                        _ORDER_HINT
                    } else {
                        own_query
                    }
                )
            };
            found.push(_diagnostic("unsupported", &message, &r#let.span));
        }
    }
    if captured.is_empty() {
        return Ok(found);
    }
    let names: BTreeMap<&str, Id<LetRelationDef>> = captured
        .iter()
        .map(|r#let| (ast.get(*r#let).name.as_str(), *r#let))
        .collect();
    let mut reads: Vec<(NodeId, bool)> = Vec::new();
    let scopes = block
        .let_relations
        .iter()
        .map(|r#let| (ast.get(*r#let).body.raw(), false))
        .chain([(block.body.raw(), true)]);
    for (scope, in_body) in scopes {
        let mut nodes = Vec::new();
        _walk(ast, &[scope], &mut nodes);
        reads.extend(nodes.into_iter().map(|node| (node, in_body)));
    }
    // Unlike other lets (Phase70 S05), a let with capture lines is read
    // exactly once: by its one admitted read; every later one in source order
    // and every other read is refused.
    reads.sort_by_key(|(node, _)| {
        let span = node_span(ast, *node);
        (span.line, span.column)
    });
    let mut admitted = BTreeSet::new();
    for (node, in_body) in reads {
        let Some(let_id) = names.get(_read_name(ast, node).as_str()).copied() else {
            continue;
        };
        let name = &ast.get(let_id).name;
        let kind = ast.kind(node);
        if (_READS.contains(&kind)
            || matches!(kind, NodeKind::CollectRelationExpr | NodeKind::JoinClause))
            && in_body
            && !admitted.contains(name)
        {
            admitted.insert(name.clone());
            if let Some(join) = ast.cast::<JoinClause>(node) {
                found.extend(_lateral_diagnostics(ast, block_id, let_id, join, &outer));
            }
            continue;
        }
        found.push(_diagnostic(
            "unsupported",
            &format!(
                "Let {name} with capture lines can be read only once, by exists, scalar, in, \
                 collect or a join in the body of {}.",
                block.name
            ),
            node_span(ast, node),
        ));
    }
    Ok(found)
}

/// py: `_project/relation_captures.py:441` — a JOIN of the declaration body
/// reads a let with capture lines LATERAL.
#[must_use]
pub fn _lateral_diagnostics(
    ast: &Ast,
    block: Id<BlockRelationDef>,
    r#let: Id<LetRelationDef>,
    join_id: Id<JoinClause>,
    outer: &[(String, i64)],
) -> Vec<Arc<Diagnostic>> {
    let join = ast.get(join_id);
    let let_def = ast.get(r#let);
    if !LATERAL_JOINS.contains(&join.kind) {
        if join.asof {
            // The asof JOIN's own kind refusal (PIE-S2336) reports it.
            return Vec::new();
        }
        return vec![_diagnostic(
            "kind",
            &format!(
                "Let {} with capture lines can be joined only by cross, inner or left join.",
                let_def.name
            ),
            &join.span,
        )];
    }
    let body = select_body(ast, ast.get(block).body).expect("a JOIN reads from a SELECT body");
    let position = body
        .join_clauses
        .iter()
        .position(|candidate| *candidate == join_id)
        .expect("the JOIN is in its body") as i64
        + 1;
    let inner = _inner_bindings(ast, r#let);
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    for clause in &let_def.captures {
        let clause = ast.get(*clause);
        let bindings: Vec<i64> = outer
            .iter()
            .filter(|(name, _)| *name == clause.name)
            .map(|(_, index)| *index)
            .collect();
        let skip = seen.contains(&clause.name)
            || inner.contains(&clause.name)
            || bindings.len() != 1
            || bindings[0] < position;
        seen.insert(clause.name.clone());
        if skip {
            continue;
        }
        found.push(_diagnostic(
            "prefix",
            &format!(
                "Capture {} of let {} is not a row input to the left of its join in {}.",
                clause.name,
                let_def.name,
                ast.get(block).name
            ),
            &clause.span,
        ));
    }
    found
}

/// py: `_project/relation_captures.py:490` — structural capture refusals of
/// one EXPLICIT_MODULES file. `frames` are the Python frames it may push, its own included
/// (the recursion limit less its caller's stack depth): `Err` where Python raises RecursionError,
/// which only the aggregate walks of a let body's expressions can (each nesting level is 2
/// frames, `contains_semantic_aggregate_within`).
pub fn capture_diagnostics(
    ast: &Ast,
    script: Id<Script>,
    frames: u32,
) -> Result<Vec<Arc<Diagnostic>>, DepthExceeded> {
    let mut found = Vec::new();
    for definition in &ast.get(script).definitions {
        if let Definition::BlockRelationDef(block) = definition {
            found.extend(_block_diagnostics(ast, *block, frames.saturating_sub(1))?);
        }
    }
    Ok(found)
}

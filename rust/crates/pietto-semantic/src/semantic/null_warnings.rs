//! Mirror of `pietto.semantic.null_warnings` (`src/pietto/semantic/null_warnings.py`, 363 lines; Pietto 191f0eed).
//!
//! Single-file warnings at tests whose SQL None handling a Python reader
//! does not expect: PIE-S2383 (a WHERE test after a LEFT JOIN that is never
//! True where the JOIN found no match) and PIE-S2384 (a `not in` whose left
//! value may be None). A warning whose test holds an ERROR is not reported.
#![allow(clippy::type_complexity)] // Python signatures kept (RS-6)

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, Definition, Expr, Id, LiteralValue, MembershipExpr, NameOrDotted,
    NodeId, Script, SourceDef,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

use crate::py::{SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef};
use crate::semantic::joins::{_conjuncts, _expression_nodes, _location, _text};
use crate::semantic::model::{
    EffectiveNullability, JoinFieldRef, JoinInfo, RelationJoinsInfo, RowSchema, ValueType,
    ValueTypeKind,
};

/// py: `semantic/null_warnings.py:51`
pub const _ARITHMETIC: &[&str] = &["+", "-", "*", "/", "%"];

/// py: `semantic/null_warnings.py:54` — a later JOIN of these kinds whose
/// match reads an input already drops that input's unmatched rows itself.
pub const _MATCH_REQUIRING: &[AuthoredJoinKind] =
    &[AuthoredJoinKind::Inner, AuthoredJoinKind::Semi];

/// `definition.<field>` of a `TableDef` or `QueryDef`.
macro_rules! of_definition {
    ($ast:expr, $definition:expr, |$b:ident| $e:expr) => {
        match $definition {
            TableDefOrQueryDef::TableDef(id) => {
                let $b = $ast.get(*id);
                $e
            }
            TableDefOrQueryDef::QueryDef(id) => {
                let $b = $ast.get(*id);
                $e
            }
        }
    };
}

pub fn leaf_expr(leaf: NameOrDotted) -> Expr {
    match leaf {
        NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

fn as_leaf(expression: Expr) -> Option<NameOrDotted> {
    match expression {
        Expr::NameExpr(id) => Some(NameOrDotted::NameExpr(id)),
        Expr::DottedNameExpr(id) => Some(NameOrDotted::DottedNameExpr(id)),
        _ => None,
    }
}

/// py: `semantic/null_warnings.py:57` — PIE-S2383 and PIE-S2384 of each table
/// and query without JOIN errors, except at a test that holds an ERROR among
/// `reported`.
pub fn null_warnings(
    ast: &Ast,
    script: Id<Script>,
    joins: &IndexMap<TableDefOrQueryDef, Arc<RelationJoinsInfo>>,
    expression_value_types: &IndexMap<Expr, Arc<ValueType>>,
    source_row_schemas: &IndexMap<Id<SourceDef>, Arc<RowSchema>>,
    relation_row_schemas: &IndexMap<TableDefOrQueryDef, Arc<RowSchema>>,
    reported: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    for &item in &ast.get(script).definitions {
        let definition = match item {
            Definition::TableDef(id) => TableDefOrQueryDef::TableDef(id),
            Definition::QueryDef(id) => TableDefOrQueryDef::QueryDef(id),
            _ => continue,
        };
        let info = joins.get(&definition);
        if info.is_none() && of_definition!(ast, &definition, |b| !b.join_clauses.is_empty()) {
            continue;
        }
        if let Some(info) = info {
            found.extend(_left_join_where(ast, &definition, info));
        }
        found.extend(_nullable_not_in(
            ast,
            &definition,
            info,
            expression_value_types,
            source_row_schemas,
            relation_row_schemas,
        ));
    }
    let errors: Vec<&Arc<SourceLocation>> = reported
        .iter()
        .filter(|item| item.severity == Severity::Error)
        .map(|item| &item.location)
        .collect();
    found
        .into_iter()
        .filter(|item| !errors.iter().any(|error| _holds(&item.location, error)))
        .collect()
}

/// py: `semantic/null_warnings.py:95` — whether `inner` lies inside `outer`'s range.
pub fn _holds(outer: &Arc<SourceLocation>, inner: &Arc<SourceLocation>) -> bool {
    let start = (outer.line, outer.column);
    if inner.path != outer.path || (inner.line, inner.column) < start {
        return false;
    }
    let (Some(end_line), Some(end_column)) = (outer.end_line, outer.end_column) else {
        return true;
    };
    // `inner.end_line or inner.line`: 0 is falsy.
    let end = (
        inner
            .end_line
            .filter(|value| *value != 0)
            .unwrap_or(inner.line),
        inner
            .end_column
            .filter(|value| *value != 0)
            .unwrap_or(inner.column),
    );
    end <= (end_line, end_column)
}

/// py: `semantic/null_warnings.py:107` — the name reads that make
/// `expression` None when one is None, in source order: the expression
/// itself or operands of arithmetic and signs.
pub fn _strict_leaves(ast: &Ast, expression: Expr) -> Vec<NameOrDotted> {
    let mut leaves = Vec::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        match node {
            Expr::NameExpr(id) => leaves.push(NameOrDotted::NameExpr(id)),
            Expr::DottedNameExpr(id) => leaves.push(NameOrDotted::DottedNameExpr(id)),
            Expr::BinaryExpr(id) if _ARITHMETIC.contains(&ast.get(id).operator.as_str()) => {
                pending.extend([ast.get(id).right, ast.get(id).left]);
            }
            Expr::UnaryExpr(id) if matches!(ast.get(id).operator.as_str(), "-" | "+") => {
                pending.push(ast.get(id).operand);
            }
            _ => {}
        }
    }
    leaves
}

/// py: `semantic/null_warnings.py:124` — the values that make a test never
/// True when one of them is None.
pub fn _tested_values(ast: &Ast, test: Expr) -> Vec<Expr> {
    match test {
        Expr::ComparisonExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        // An empty list is a constant: `in ()` is False, `not in ()` True.
        Expr::MembershipExpr(id) if !ast.get(id).options.is_empty() => vec![ast.get(id).value],
        Expr::BetweenExpr(id) => {
            let node = ast.get(id);
            vec![node.value, node.lower, node.upper]
        }
        _ => Vec::new(),
    }
}

/// py: `semantic/null_warnings.py:137` — the inputs a JOIN's match condition reads.
pub fn _match_reads(
    ast: &Ast,
    join: &Arc<JoinInfo>,
    info: &Arc<RelationJoinsInfo>,
) -> BTreeSet<i64> {
    let mut reads: BTreeSet<i64> = join.equalities.iter().map(|item| item.left.input).collect();
    reads.extend(join.equalities.iter().map(|item| item.right.input));
    if let Some(on) = ast.get(join.clause).on_clause {
        for node in _expression_nodes(ast, ast.get(on).expression) {
            if as_leaf(node).is_some()
                && let Some(read) = info.field_reads.get(&node)
            {
                reads.insert(read.input);
            }
        }
    }
    reads
}

/// py: `semantic/null_warnings.py:154` — PIE-S2383 once per LEFT JOIN target
/// that a WHERE test rejects, at the first such test in source order.
pub fn _left_join_where(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    info: &Arc<RelationJoinsInfo>,
) -> Vec<Arc<Diagnostic>> {
    let Some(where_clause) = of_definition!(ast, definition, |b| b.where_clause) else {
        return Vec::new();
    };
    let mut unmatched: BTreeSet<i64> = BTreeSet::new();
    for join in &info.joins {
        if join.kind == AuthoredJoinKind::Left {
            unmatched.insert(join.target_input);
        } else if _MATCH_REQUIRING.contains(&join.kind) {
            for read in _match_reads(ast, join, info) {
                unmatched.remove(&read);
            }
        }
    }
    let mut first: BTreeMap<i64, (Expr, NameOrDotted)> = BTreeMap::new();
    for (test, leaf) in rejecting_where_reads(ast, ast.get(where_clause).expression) {
        if let Some(read) = info.field_reads.get(&leaf_expr(leaf))
            && unmatched.contains(&read.input)
        {
            first.entry(read.input).or_insert((test, leaf));
        }
    }
    let mut found = Vec::new();
    for (target, (test, leaf)) in first {
        let binding = &info.inputs[usize::try_from(target).expect("an input ordinal")].binding;
        let asof = info
            .joins
            .iter()
            .any(|join| join.target_input == target && join.latest.is_some());
        found.push(left_join_where_warning(ast, test, leaf, binding, asof));
    }
    found
}

/// Top-level WHERE tests and the reads that make each test never True when
/// null. Callers resolve these occurrences against their own joined scope.
pub fn rejecting_where_reads(
    ast: &Ast,
    expression: Expr,
) -> impl Iterator<Item = (Expr, NameOrDotted)> + '_ {
    _conjuncts(ast, expression)
        .into_iter()
        .flat_map(move |test| {
            _tested_values(ast, test)
                .into_iter()
                .flat_map(move |value| _strict_leaves(ast, value))
                .map(move |leaf| (test, leaf))
        })
}

pub fn left_join_where_warning(
    ast: &Ast,
    test: Expr,
    leaf: NameOrDotted,
    binding: &str,
    asof: bool,
) -> Arc<Diagnostic> {
    let text = _text(ast, leaf);
    let message = if asof {
        format!(
            "`{text}` is None where `asof left join {binding}` finds no match, so this WHERE \
             test is never True on those rows and drops them, as `asof inner join {binding}` \
             would; to keep them, write `x = {text} if <test> else None` in select, or write \
             `asof inner join {binding}` if only matched rows are wanted"
        )
    } else {
        format!(
            "`{text}` is None where `left join {binding}` finds no match, so this WHERE test \
             is never True on those rows and drops them, as `inner join {binding}` would; to \
             keep them, move the test into the JOIN's `on`, or write `inner join {binding}` \
             if only matched rows are wanted"
        )
    };
    Arc::new(Diagnostic::new(
        "PIE-S2383",
        Severity::Warning,
        message,
        _location(crate::py::span(ast, test.raw())),
        None,
    ))
}

/// py: `semantic/null_warnings.py:209` — the row and result expressions of a
/// relation's clauses.
pub fn _clause_roots(ast: &Ast, definition: &TableDefOrQueryDef) -> Vec<Expr> {
    of_definition!(ast, definition, |b| {
        let mut roots: Vec<Expr> = Vec::new();
        if let Some(clause) = b.let_clause {
            roots.extend(
                ast.get(clause)
                    .bindings
                    .iter()
                    .map(|binding| ast.get(*binding).expression),
            );
        }
        roots.extend(
            b.join_clauses
                .iter()
                .filter_map(|clause| ast.get(*clause).on_clause)
                .map(|on| ast.get(on).expression),
        );
        if let Some(clause) = b.where_clause {
            roots.push(ast.get(clause).expression);
        }
        roots.extend(b.select_items.iter().map(|item| ast.get(*item).expression));
        if let Some(clause) = b.order_by_clause {
            roots.extend(
                ast.get(clause)
                    .items
                    .iter()
                    .map(|item| ast.get(*item).expression),
            );
        }
        roots
    })
}

/// The field a read names in `_nullable_not_in` (Python's `JoinFieldRef |
/// str`): a JOIN read, else the last part of its text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ReadIdentity {
    Read(Arc<JoinFieldRef>),
    Name(String),
}

/// py: `semantic/null_warnings.py:228` — PIE-S2384 at each `not in` without a
/// `None` option whose left value may be None because a field it reads has
/// an input row type `| None`, unless its clause tests that field with `is
/// None` or `is not None`, or a top-level `and` conjunct of the WHERE, also
/// through a `let` name, tests it with `is not None`.
pub fn _nullable_not_in(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    info: Option<&Arc<RelationJoinsInfo>>,
    value_types: &IndexMap<Expr, Arc<ValueType>>,
    source_row_schemas: &IndexMap<Id<SourceDef>, Arc<RowSchema>>,
    relation_row_schemas: &IndexMap<TableDefOrQueryDef, Arc<RowSchema>>,
) -> Vec<Arc<Diagnostic>> {
    let lets: IndexMap<String, Expr> = of_definition!(ast, definition, |b| b.let_clause)
        .map(|clause| {
            ast.get(clause)
                .bindings
                .iter()
                .map(|item| (ast.get(*item).name.clone(), ast.get(*item).expression))
                .collect()
        })
        .unwrap_or_default();

    let declared_nullable = |leaf: NameOrDotted| -> bool {
        let Some(info) = info else {
            return value_types
                .get(&leaf_expr(leaf))
                .is_some_and(|value| value.nullability == EffectiveNullability::Nullable);
        };
        let Some(read) = info.field_reads.get(&leaf_expr(leaf)) else {
            return false;
        };
        let relation =
            &info.inputs[usize::try_from(read.input).expect("an input ordinal")].relation;
        let schema = match relation {
            SourceDefOrTableDefOrQueryDef::SourceDef(id) => source_row_schemas.get(id),
            SourceDefOrTableDefOrQueryDef::TableDef(id) => {
                relation_row_schemas.get(&TableDefOrQueryDef::TableDef(*id))
            }
            SourceDefOrTableDefOrQueryDef::QueryDef(id) => {
                relation_row_schemas.get(&TableDefOrQueryDef::QueryDef(*id))
            }
        };
        schema
            .and_then(|schema| schema.fields.get(&read.field))
            .is_some_and(|field| field.nullability == EffectiveNullability::Nullable)
    };

    // The field a read names, through `let` names bound to a read.
    let identity = |leaf: NameOrDotted| -> ReadIdentity {
        let mut leaf = leaf;
        let mut seen: HashSet<NodeId> = HashSet::new();
        loop {
            if let Some(read) = info.and_then(|info| info.field_reads.get(&leaf_expr(leaf))) {
                return ReadIdentity::Read(read.clone());
            }
            let value = match leaf {
                NameOrDotted::NameExpr(id) => lets.get(&ast.get(id).name).copied(),
                NameOrDotted::DottedNameExpr(_) => None,
            };
            match value.and_then(as_leaf) {
                Some(next) if seen.insert(leaf_expr(next).raw()) => leaf = next,
                _ => {
                    let text = _text(ast, leaf);
                    let last = text.rsplit('.').next().unwrap_or_default().to_owned();
                    return ReadIdentity::Name(last);
                }
            }
        }
    };

    let guarded = where_not_none_reads(ast, definition, &lets, &identity);
    let mut found = Vec::new();
    for root in _clause_roots(ast, definition) {
        let nodes = _expression_nodes(ast, root);
        let mut tested = guarded.clone();
        for node in &nodes {
            if let Expr::IsNullExpr(id) = node {
                for leaf in _expression_nodes(ast, ast.get(*id).value) {
                    if let Some(leaf) = as_leaf(leaf) {
                        tested.insert(identity(leaf));
                    }
                }
            }
        }
        for node in &nodes {
            // A `None` option makes the test never True for any value; an
            // empty list makes it True whatever the value is.
            let Expr::MembershipExpr(id) = *node else {
                continue;
            };
            let membership = ast.get(id);
            if !membership.negated
                || membership.options.is_empty()
                || membership.options.iter().any(|option| {
                    matches!(option, Expr::LiteralExpr(literal)
                        if matches!(ast.get(*literal).value, LiteralValue::None))
                })
            {
                continue;
            }
            let Some(value_type) = value_types.get(&membership.value) else {
                continue;
            };
            if value_type.kind != ValueTypeKind::Known
                || value_type.nullability == EffectiveNullability::NonNull
            {
                continue;
            }
            let leaves: Vec<NameOrDotted> = _strict_leaves(ast, membership.value)
                .into_iter()
                .filter(|leaf| declared_nullable(*leaf))
                .collect();
            if leaves.is_empty() || leaves.iter().any(|leaf| tested.contains(&identity(*leaf))) {
                continue;
            }
            found.push(_not_in_warning(ast, id, &leaves));
        }
    }
    found
}

/// py: `semantic/null_warnings.py:320` — the `identity` of each read that a
/// top-level `and` conjunct of the WHERE, also through a `let` name, tests
/// with `is not None`: no row of the relation's input that WHERE keeps has
/// None there.
pub fn where_not_none_reads<T: Ord>(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    lets: &IndexMap<String, Expr>,
    identity: &dyn Fn(NameOrDotted) -> T,
) -> BTreeSet<T> {
    let mut guarded = BTreeSet::new();
    let mut pending: Vec<Expr> = of_definition!(ast, definition, |b| b.where_clause)
        .map(|clause| ast.get(clause).expression)
        .into_iter()
        .collect();
    let mut named: HashSet<String> = HashSet::new();
    while let Some(expression) = pending.pop() {
        for test in _conjuncts(ast, expression) {
            match test {
                Expr::IsNullExpr(id) if ast.get(id).negated => {
                    if let Some(leaf) = as_leaf(ast.get(id).value) {
                        guarded.insert(identity(leaf));
                    }
                }
                Expr::NameExpr(id) => {
                    let name = &ast.get(id).name;
                    if let Some(value) = lets.get(name)
                        && named.insert(name.clone())
                    {
                        pending.push(*value);
                    }
                }
                _ => {}
            }
        }
    }
    guarded
}

/// py: `semantic/null_warnings.py:347`
pub fn _not_in_warning(
    ast: &Ast,
    node: Id<MembershipExpr>,
    leaves: &[NameOrDotted],
) -> Arc<Diagnostic> {
    let mut names: Vec<String> = Vec::new();
    for leaf in leaves {
        let text = _text(ast, *leaf);
        if !names.contains(&text) {
            names.push(text);
        }
    }
    Arc::new(Diagnostic::new(
        "PIE-S2384",
        Severity::Warning,
        not_in_message(&names),
        _location(crate::py::span(ast, node.raw())),
        None,
    ))
}

/// The PIE-S2384 message for a `not in` whose value is None where one of `names` is.
#[must_use]
pub fn not_in_message(names: &[String]) -> String {
    let join = |format: &dyn Fn(&String) -> String, separator: &str| {
        names.iter().map(format).collect::<Vec<_>>().join(separator)
    };
    let which = join(&|name| format!("`{name}`"), " or ");
    let keep = join(&|name| format!("{name} is None"), " or ");
    let drop = join(&|name| format!("{name} is not None"), " and ");
    format!(
        "`not in` is never True when {which} is None: SQL compares None as unknown, unlike \
         Python, where `None not in (...)` is True; write `... or {keep}` to accept None, or \
         `{drop} and ...` to reject it"
    )
}

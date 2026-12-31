//! Mirror of `pietto.semantic.null_warnings` (`src/pietto/semantic/null_warnings.py`, 363 lines; Pietto 191f0eed).
//!
//! Warnings at tests whose SQL None handling a Python reader
//! does not expect: PIE-S2383 (a WHERE test after a LEFT JOIN that is never
//! True where the JOIN found no match) and PIE-S2384 (a `not in` whose left
//! value may be None). A warning whose test holds an ERROR is not reported.
#![allow(clippy::type_complexity)] // Python signatures kept (RS-6)

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, CapturedFieldExpr, Definition, Expr, Id, LiteralValue, MembershipExpr,
    NodeId, Script, SelectItem, SourceDef,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

use crate::py::{SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef};
use crate::semantic::constructor_calls::written_extremum;
use crate::semantic::expressions::{as_read, as_written};
use crate::semantic::joins::{_conjuncts, _expression_nodes, _location};
use crate::semantic::member_reads::is_path_join;
use crate::semantic::model::{
    EffectiveNullability, JoinFieldRef, JoinInfo, RelationJoinsInfo, RowSchema, ValueType,
    ValueTypeKind,
};
use crate::semantic::relation_schemas::_projection_output_name;
use crate::semantic::window_stages::{is_test_input, is_window_stage};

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

/// Whether `expression` reads one field or name, as does the value that a window split writes in
/// the place of a `let` name.
fn is_leaf(ast: &Ast, expression: Expr) -> bool {
    matches!(
        expression,
        Expr::NameExpr(_) | Expr::DottedNameExpr(_) | Expr::CapturedFieldExpr(_)
    ) || matches!(as_written(ast, expression), Expr::NameExpr(_))
}

/// A leaf as its author wrote it: a window split qualifies the names of a relation with an
/// `any(...)`, whose input it calls by a name that ends in `$N`.
fn text(ast: &Ast, leaf: Expr) -> String {
    // The check's own diagnostic pass names its group keys and drops aggregate reads.
    if let Some(name) = crate::semantic::data_rules::grouped_column(ast, leaf) {
        return name.to_owned();
    }
    match as_read(ast, leaf) {
        Expr::NameExpr(id) => ast.get(id).name.clone(),
        Expr::DottedNameExpr(id) => (ast.get(id).parts.iter())
            .map(|part| match part.split_once('$') {
                Some((name, _)) if !name.is_empty() => name,
                _ => part,
            })
            .collect::<Vec<_>>()
            .join("."),
        Expr::CapturedFieldExpr(id) => format!("{}.{}", ast.get(id).capture, ast.get(id).field),
        _ => String::new(),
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
    let joined = |definition: &TableDefOrQueryDef, leaf: Expr| {
        let info = joins.get(definition)?;
        let read = info.field_reads.get(&leaf)?;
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
        let nullable = schema
            .and_then(|schema| schema.fields.get(&read.field))
            .is_some_and(|field| field.nullability == EffectiveNullability::Nullable);
        Some((Arc::clone(read), nullable))
    };
    let mut stages = Stages::new();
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
        found.extend(nullable_not_in(
            ast,
            &definition,
            expression_value_types,
            &joined,
            &mut stages,
            &|_| true,
        ));
    }
    without_errors(found, reported)
}

/// The `warnings` whose tests hold no ERROR among `reported`.
pub fn without_errors(
    warnings: Vec<Arc<Diagnostic>>,
    reported: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    let errors: Vec<&Arc<SourceLocation>> = reported
        .iter()
        .filter(|item| item.severity == Severity::Error)
        .map(|item| &item.location)
        .collect();
    warnings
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
pub fn _strict_leaves(ast: &Ast, expression: Expr) -> Vec<Expr> {
    let mut leaves = Vec::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        match node {
            _ if is_leaf(ast, node) => leaves.push(node),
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
            if let Some(read) = info.field_reads.get(&node) {
                reads.insert(read.input);
            }
        }
    }
    reads
}

/// One JOIN of a relation, by the ordinals of its inputs.
pub struct WarnedJoin {
    /// Whether it is one that a path of a model stands for, which the author did not write.
    pub of_path: bool,
    pub kind: AuthoredJoinKind,
    pub asof: bool,
    pub target: i64,
    /// The name that the relation reads the target by.
    pub binding: String,
    /// The inputs that its match condition reads.
    pub reads: BTreeSet<i64>,
}

/// py: `semantic/null_warnings.py:154` — PIE-S2383 once per LEFT JOIN target
/// that a WHERE test rejects, at the first such test in source order. `input`
/// is the input whose field a name reads.
pub fn left_join_where(
    ast: &Ast,
    test: Expr,
    joins: &[WarnedJoin],
    input: &dyn Fn(Expr) -> Option<i64>,
) -> Vec<Arc<Diagnostic>> {
    let mut unmatched: BTreeMap<i64, &WarnedJoin> = BTreeMap::new();
    for join in joins {
        if join.kind == AuthoredJoinKind::Left && !join.of_path {
            unmatched.insert(join.target, join);
        } else if _MATCH_REQUIRING.contains(&join.kind) {
            unmatched.retain(|target, _| !join.reads.contains(target));
        }
    }
    let mut first: BTreeMap<i64, (Expr, Expr)> = BTreeMap::new();
    for (test, leaf) in rejecting_where_reads(ast, test) {
        if let Some(input) = input(leaf).filter(|input| unmatched.contains_key(input)) {
            first.entry(input).or_insert((test, leaf));
        }
    }
    first
        .into_iter()
        .map(|(target, (test, leaf))| {
            let join = unmatched[&target];
            left_join_where_warning(ast, test, leaf, &join.binding, join.asof)
        })
        .collect()
}

/// `left_join_where` of a single file's relation.
fn _left_join_where(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    info: &Arc<RelationJoinsInfo>,
) -> Vec<Arc<Diagnostic>> {
    let Some(where_clause) = of_definition!(ast, definition, |b| b.where_clause) else {
        return Vec::new();
    };
    let joins: Vec<WarnedJoin> = (info.joins.iter())
        .map(|join| WarnedJoin {
            of_path: is_path_join(ast, join.clause),
            kind: join.kind,
            asof: join.latest.is_some(),
            target: join.target_input,
            binding: info.inputs[usize::try_from(join.target_input).expect("an input ordinal")]
                .binding
                .clone(),
            reads: _match_reads(ast, join, info),
        })
        .collect();
    left_join_where(ast, ast.get(where_clause).expression, &joins, &|leaf| {
        info.field_reads.get(&leaf).map(|read| read.input)
    })
}

/// Top-level WHERE tests and the reads that make each test never True when
/// null. Callers resolve these occurrences against their own joined scope.
fn rejecting_where_reads(ast: &Ast, expression: Expr) -> impl Iterator<Item = (Expr, Expr)> + '_ {
    _conjuncts(ast, expression)
        .into_iter()
        .flat_map(move |test| {
            _tested_values(ast, test)
                .into_iter()
                .flat_map(move |value| _strict_leaves(ast, value))
                .map(move |leaf| (test, leaf))
        })
}

fn left_join_where_warning(
    ast: &Ast,
    test: Expr,
    leaf: Expr,
    binding: &str,
    asof: bool,
) -> Arc<Diagnostic> {
    let text = text(ast, leaf);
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
/// relation, by the clause that its author wrote each in: a window split moves an
/// `any(...)` of the WHERE into the `on` of a JOIN.
fn _clause_roots(ast: &Ast, definition: &TableDefOrQueryDef) -> Vec<Vec<Expr>> {
    of_definition!(ast, definition, |b| {
        let mut roots: Vec<Vec<Expr>> = Vec::new();
        if let Some(clause) = b.let_clause {
            roots.extend(
                (ast.get(clause).bindings.iter()).map(|binding| vec![ast.get(*binding).expression]),
            );
        }
        let mut filter = Vec::new();
        for clause in &b.join_clauses {
            let clause = ast.get(*clause);
            if let Some(on) = clause.on_clause.map(|on| ast.get(on).expression) {
                if is_test_input(&clause.target_binding_name) {
                    filter.push(on);
                } else {
                    roots.push(vec![on]);
                }
            }
        }
        if let Some(clause) = b.where_clause {
            filter.push(ast.get(clause).expression);
        }
        roots.push(filter);
        roots.extend((b.select_items.iter()).map(|item| vec![ast.get(*item).expression]));
        if let Some(clause) = b.order_by_clause {
            roots
                .extend((ast.get(clause).items.iter()).map(|item| vec![ast.get(*item).expression]));
        }
        roots
    })
}

/// The field that a name of a relation reads, and whether its input declares it `| None`, where
/// the reads are known: over JOIN rows, and beside or in an `any(...)`.
pub type JoinReads<'a> = &'a dyn Fn(&TableDefOrQueryDef, Expr) -> Option<(Arc<JoinFieldRef>, bool)>;

/// The private relations that a window split wrote, by name.
pub type Stages = HashMap<String, TableDefOrQueryDef>;

/// The field a read names in `nullable_not_in` (Python's `JoinFieldRef |
/// str`): a JOIN read, else the last part of its text; for a value that a private relation
/// computes, that value.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum ReadIdentity {
    Read(Arc<JoinFieldRef>),
    Name(String),
    Value(Expr),
}

/// Whether `definition` holds a JOIN that its author wrote.
fn joins(ast: &Ast, definition: &TableDefOrQueryDef) -> bool {
    of_definition!(ast, definition, |b| (b.join_clauses.iter())
        .any(|join| !is_test_input(&ast.get(*join).target_binding_name)))
}

/// The `let` values of `definition`, by name.
fn let_values(ast: &Ast, definition: &TableDefOrQueryDef) -> IndexMap<String, Expr> {
    (of_definition!(ast, definition, |b| b.let_clause).into_iter())
        .flat_map(|clause| &ast.get(clause).bindings)
        .map(|item| (ast.get(*item).name.clone(), ast.get(*item).expression))
        .collect()
}

/// A relation, or a private one below it.
struct Scope {
    definition: TableDefOrQueryDef,
    lets: IndexMap<String, Expr>,
    /// What a private relation computes each output by.
    outputs: HashMap<String, Expr>,
}

/// A read in the relation that its author wrote it in, by its place in `Reader::scopes`.
#[derive(Clone, Copy)]
struct ScopedRead {
    scope: usize,
    /// As written there.
    leaf: Expr,
    /// Through the `let` names there.
    read: Expr,
}

/// The reads of one relation, as if a query that a window split wrote had stayed whole.
struct Reader<'a> {
    ast: &'a Ast,
    value_types: &'a IndexMap<Expr, Arc<ValueType>>,
    joined: JoinReads<'a>,
    /// The relation, then each private one that it reads.
    scopes: Vec<Scope>,
}

impl Reader<'_> {
    /// What `leaf` of the relation at `scope` reads, or the value that a private relation
    /// computes for it.
    fn resolved(&self, scope: usize, leaf: Expr) -> Result<ScopedRead, (usize, Expr)> {
        let mut found = ScopedRead {
            scope,
            leaf,
            // The computed value of a `let` in its place reads that `let`.
            read: match leaf {
                Expr::NameExpr(_) | Expr::DottedNameExpr(_) | Expr::CapturedFieldExpr(_) => leaf,
                _ => as_written(self.ast, leaf),
            },
        };
        let mut seen: HashSet<NodeId> = HashSet::new();
        while let Expr::NameExpr(id) = found.read
            && seen.insert(found.read.raw())
            && (self.joined)(&self.scopes[found.scope].definition, found.read).is_none()
        {
            let name = &self.ast.get(id).name;
            if let Some(value) = self.scopes[found.scope].lets.get(name) {
                if !is_leaf(self.ast, *value) {
                    break;
                }
                found.read = *value;
            } else if let Some(value) =
                (self.scopes.get(found.scope + 1)).and_then(|below| below.outputs.get(name))
            {
                let scope = found.scope + 1;
                if !is_leaf(self.ast, *value) {
                    return Err((scope, *value));
                }
                found = ScopedRead {
                    scope,
                    leaf: *value,
                    read: *value,
                };
            } else {
                break;
            }
        }
        Ok(found)
    }

    fn identity(&self, scope: usize, leaf: Expr) -> (usize, ReadIdentity) {
        let found = match self.resolved(scope, leaf) {
            Ok(found) => found,
            Err((scope, value)) => return (scope, ReadIdentity::Value(value)),
        };
        let definition = &self.scopes[found.scope].definition;
        let identity = match (self.joined)(definition, found.read) {
            Some((read, _)) => ReadIdentity::Read(read),
            None => ReadIdentity::Name(match found.read {
                Expr::DottedNameExpr(id) => {
                    self.ast.get(id).parts.last().cloned().unwrap_or_default()
                }
                Expr::NameExpr(id) => self.ast.get(id).name.clone(),
                read => text(self.ast, read),
            }),
        };
        (found.scope, identity)
    }

    /// The reads that make `value` None when one is None.
    fn strict_reads(&self, scope: usize, value: Expr) -> Vec<ScopedRead> {
        (_strict_leaves(self.ast, value).into_iter())
            .flat_map(|leaf| match self.resolved(scope, leaf) {
                Ok(read) => vec![read],
                Err((scope, value)) => self.strict_reads(scope, value),
            })
            .collect()
    }

    /// The identity of each read in `value`.
    fn reads_in(&self, scope: usize, value: Expr, found: &mut BTreeSet<(usize, ReadIdentity)>) {
        for leaf in _expression_nodes(self.ast, value) {
            if is_leaf(self.ast, leaf) {
                found.insert(self.identity(scope, leaf));
                if let Err((scope, value)) = self.resolved(scope, leaf) {
                    self.reads_in(scope, value, found);
                }
            }
        }
    }

    /// Whether a field that `found` reads is declared `| None`.
    fn declared_nullable(&self, found: ScopedRead) -> bool {
        let definition = &self.scopes[found.scope].definition;
        match (self.joined)(definition, found.leaf) {
            Some((_, nullable)) => nullable,
            // Over JOIN rows a value can be None for want of a match alone.
            None if joins(self.ast, definition)
                && !matches!(found.leaf, Expr::CapturedFieldExpr(_)) =>
            {
                false
            }
            None => (self.value_types.get(&found.leaf))
                .is_some_and(|value| value.nullability == EffectiveNullability::Nullable),
        }
    }
}

/// py: `semantic/null_warnings.py:228` — PIE-S2384 at each `not in` without a
/// `None` option whose left value may be None because a field it reads has
/// an input row type `| None`, unless its clause tests that field with `is
/// None` or `is not None`, or a top-level `and` conjunct of the WHERE, also
/// through a `let` name, tests it with `is not None`. `stages` holds the private relations below
/// the relation and gains it where it is one, and `captured` says whether a field of the query
/// around it counts.
pub fn nullable_not_in(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    value_types: &IndexMap<Expr, Arc<ValueType>>,
    joined: JoinReads<'_>,
    stages: &mut Stages,
    captured: &dyn Fn(&CapturedFieldExpr) -> bool,
) -> Vec<Arc<Diagnostic>> {
    let name = of_definition!(ast, definition, |b| &b.name);
    if is_window_stage(name) {
        stages.insert(name.clone(), *definition);
    }
    let mut reader = Reader {
        ast,
        value_types,
        joined,
        scopes: Vec::new(),
    };
    let mut next = Some(*definition);
    while let Some(definition) = next {
        let (from, items) = of_definition!(ast, &definition, |b| (
            &ast.get(b.from_clause).source_name,
            &b.select_items
        ));
        let output = |item: &Id<SelectItem>| {
            Some((
                _projection_output_name(ast, *item)?,
                ast.get(*item).expression,
            ))
        };
        reader.scopes.push(Scope {
            definition,
            lets: let_values(ast, &definition),
            outputs: items.iter().filter_map(output).collect(),
        });
        next = stages.get(from).copied();
    }
    let mut guarded = BTreeSet::new();
    for (at, scope) in reader.scopes.iter().enumerate() {
        guarded.extend(where_not_none_reads(
            ast,
            &scope.definition,
            &scope.lets,
            &|leaf| reader.identity(at, leaf),
        ));
    }
    let mut found = Vec::new();
    for clause in _clause_roots(ast, definition) {
        let nodes: Vec<Expr> = (clause.into_iter())
            .flat_map(|root| _expression_nodes(ast, root))
            .collect();
        let mut tested = guarded.clone();
        // No author wrote the test in the conditional that a `max` or `min` of two values means.
        let unwritten: HashSet<Expr> = (nodes.iter())
            .filter_map(|node| match node {
                Expr::ConditionalExpr(id) => written_extremum(ast, *id),
                _ => None,
            })
            .flat_map(|(.., parts)| parts)
            .collect();
        for node in nodes.iter().filter(|node| !unwritten.contains(node)) {
            if let Expr::IsNullExpr(id) = node {
                reader.reads_in(0, ast.get(*id).value, &mut tested);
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
            let reads: Vec<ScopedRead> = (reader.strict_reads(0, membership.value).into_iter())
                .filter(|read| match read.read {
                    Expr::CapturedFieldExpr(id) => captured(ast.get(id)),
                    _ => true,
                })
                .filter(|read| reader.declared_nullable(*read))
                .collect();
            let not_none =
                |read: &ScopedRead| tested.contains(&reader.identity(read.scope, read.leaf));
            if reads.is_empty() || reads.iter().any(not_none) {
                continue;
            }
            let leaves: Vec<Expr> = reads.iter().map(|read| read.leaf).collect();
            found.push(_not_in_warning(ast, id, &leaves));
        }
    }
    found
}

/// The names that the WHERE of `definition` tests with `is not None`, through its `let` names,
/// each as written.
#[must_use]
pub fn names_not_none(ast: &Ast, definition: &TableDefOrQueryDef) -> BTreeSet<String> {
    let lets = let_values(ast, definition);
    let reader = Reader {
        ast,
        value_types: &IndexMap::new(),
        joined: &|_, _| None,
        scopes: vec![Scope {
            definition: *definition,
            lets: lets.clone(),
            outputs: HashMap::new(),
        }],
    };
    where_not_none_reads(ast, definition, &lets, &|leaf| {
        reader.resolved(0, leaf).map_or(leaf, |found| found.read)
    })
    .into_iter()
    .map(|leaf| text(ast, leaf))
    .collect()
}

/// py: `semantic/null_warnings.py:320` — the `identity` of each read that a
/// top-level `and` conjunct of the WHERE, also through a `let` name, tests
/// with `is not None`: no row of the relation's input that WHERE keeps has
/// None there.
pub fn where_not_none_reads<T: Ord>(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    lets: &IndexMap<String, Expr>,
    identity: &dyn Fn(Expr) -> T,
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
                    let value = ast.get(id).value;
                    if is_leaf(ast, value) {
                        guarded.insert(identity(value));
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
pub fn _not_in_warning(ast: &Ast, node: Id<MembershipExpr>, leaves: &[Expr]) -> Arc<Diagnostic> {
    let mut names: Vec<String> = Vec::new();
    for leaf in leaves {
        let text = text(ast, *leaf);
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

//! Mirror of `pietto._asof_join` (`src/pietto/_asof_join.py`, 665 lines; Pietto 191f0eed).
//!
//! `_classify`'s tuples are [`Kind`]; `lower_latest_rows` takes the arena it
//! rebuilds in (`&mut Ast`); `_range` is the [`Range`] tuple.
#![allow(clippy::too_many_arguments)] // Python signatures kept (RS-6)

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, AuthoredJoinKind, BinaryExpr, ComparisonExpr, DottedNameExpr, Expr, Id,
    JoinClause, LetClause, LiteralValue, Node, NodeId, QueryLetDeclaration, Script, SelectItem,
    Span, UnaryExpr,
};

use crate::_generated_names::{casefold, generated_name};
use crate::py::{AsofFormOrAsofRefusal, span};

/// py: `_asof_join.py:42`
pub const ASOF_KINDS: &[pietto_ast::ast_nodes::AuthoredJoinKind] = &[
    pietto_ast::ast_nodes::AuthoredJoinKind::Left,
    pietto_ast::ast_nodes::AuthoredJoinKind::Inner,
];

/// py: `_asof_join.py:43`
pub const ASOF_KIND_MESSAGE: &str = "ASOF JOIN is `asof left join` or `asof inner join`.";

/// py: `_asof_join.py:44`
pub const ASOF_SECOND_MESSAGE: &str =
    "One asof JOIN per query: move the first into its own query and `from` it.";

/// py: `_asof_join.py:47`
pub const ASOF_SOURCE_MESSAGE: &str =
    "asof JOIN joins only a source: one latest row is proved by the source shape's unique(...).";

/// py: `_asof_join.py:51`
pub const _OTHER: &str = "An asof `on` takes only field `==` keys and one time test; filter the joined rows with a view source, compute values in an earlier query.";

/// py: `_asof_join.py:55`
pub const _FLIPPED: &[(&str, &str)] = &[(">=", "<="), (">", "<"), ("<=", ">="), ("<", ">")];

/// py: `_asof_join.py:56`
pub const TIME_TYPES: &[&str] = &["Date", "Timestamp", "Instant"];

/// py: `_asof_join.py:57`
pub const _LATER: &str = "_pietto_asof_later";

/// py: `_asof_join.py:61`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AsofForm {
    pub keys: Vec<(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>,
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>,
    )>,
    pub time: (
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>,
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>,
    ),
}

/// py: `_asof_join.py:71`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AsofRefusal {
    pub span: pietto_ast::ast_nodes::Span,
    pub message: String,
}

/// py: `_asof_join.py:78`
pub fn missing_on_message(earlier: &str, target: &str) -> String {
    format!(
        "JOIN {target}: write `on` with the keys, then one time test: `on {earlier}.k == {target}.k and {earlier}.t >= {target}.t`"
    )
}

/// py: `_asof_join.py:87`
pub fn conjuncts(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
) -> Vec<pietto_ast::ast_nodes::Expr> {
    let mut found = Vec::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        match node {
            pietto_ast::ast_nodes::Expr::BinaryExpr(id) if ast.get(id).operator == "and" => {
                pending.extend([ast.get(id).right, ast.get(id).left]);
            }
            _ => found.push(node),
        }
    }
    found
}

/// `_classify`'s tuple: `("key"|"time", earlier field, normalized operator,
/// joined field, reversed)`, `("extra",)`, `("bare",)` or `("other",)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Test {
        left: Id<DottedNameExpr>,
        operator: &'static str,
        right: Id<DottedNameExpr>,
        reversed: bool,
    },
    Extra,
    Bare,
    Other,
}

impl Kind {
    /// The tuple's first item.
    #[must_use]
    pub fn tag(self) -> &'static str {
        match self {
            Self::Test { operator: "==", .. } => "key",
            Self::Test { .. } => "time",
            Self::Extra => "extra",
            Self::Bare => "bare",
            Self::Other => "other",
        }
    }
}

/// py: `_asof_join.py:101`
///
/// # Panics
/// When `clause` has no `on` (Python's assert).
#[must_use]
pub fn asof_form(
    ast: &Ast,
    clause: Id<JoinClause>,
    earlier: &[String],
    first: &str,
) -> AsofFormOrAsofRefusal {
    let refuse = |span: &Span, message: String| {
        AsofFormOrAsofRefusal::AsofRefusal(Arc::new(AsofRefusal {
            span: span.clone(),
            message,
        }))
    };
    let node = ast.get(clause);
    let on = ast.get(node.on_clause.expect("an asof JOIN with `on`"));
    let target = node.target_binding_name.as_str();
    // A check's second query and a part of a measure plan hold a copy of the whole JOIN: what is
    // copied in `on` is a later occurrence than `on`.
    let own = on.span.occurrence;
    let parts: Vec<Expr> = conjuncts(ast, on.expression)
        .into_iter()
        .filter(|item| !_latest(ast, *item))
        .collect();
    let kinds: Vec<Kind> = parts
        .iter()
        .map(|item| _classify(ast, *item, earlier, target, own))
        .collect();
    let times: Vec<usize> = (0..kinds.len())
        .filter(|&i| matches!(kinds[i].tag(), "time" | "extra"))
        .collect();
    let keys: Vec<usize> = (0..kinds.len())
        .filter(|&i| kinds[i].tag() == "key")
        .collect();
    // The time test is the first `>=` one; any other is refused as extra.
    let head = times
        .iter()
        .copied()
        .find(|&i| matches!(kinds[i], Kind::Test { operator: ">=", .. }))
        .or_else(|| times.first().copied());
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut form_keys = Vec::new();
    let mut time = None;
    for (index, (&part, &item)) in parts.iter().zip(&kinds).enumerate() {
        let at = span(ast, part.raw());
        match item {
            Kind::Bare => return refuse(at, "Qualify each field with its input.".to_owned()),
            Kind::Other => return refuse(at, _OTHER.to_owned()),
            Kind::Extra => {
                let head = head.expect("an extra test is a time candidate");
                return refuse(
                    at,
                    _extra_message(ast, clause, part, &kinds, head, index, first, earlier),
                );
            }
            Kind::Test {
                left,
                operator,
                right,
                ..
            } if operator != "==" => {
                let head = head.expect("a time test is a time candidate");
                if index != head {
                    return refuse(
                        at,
                        _extra_message(ast, clause, part, &kinds, head, index, first, earlier),
                    );
                }
                if matches!(operator, "<=" | "<") {
                    return refuse(
                        at,
                        "asof finds the latest earlier-or-equal row only; the next later row is not available."
                            .to_owned(),
                    );
                }
                if operator == ">" {
                    return refuse(
                        at,
                        "Write `>=`: a row at the same moment matches; excluding it is not available; for the previous row of one input use `lag(...)`.".to_owned(),
                    );
                }
                // A chained comparison copies its middle operand. Reversing
                // a test must not admit a chain in place of a written `and`.
                if ast.get(left).span.occurrence != own || ast.get(right).span.occurrence != own {
                    return refuse(at, _OTHER.to_owned());
                }
                if keys.last().is_some_and(|&last| last > index) {
                    return refuse(
                        at,
                        "Write the keys first and the one time test last.".to_owned(),
                    );
                }
                time = Some((left, right));
            }
            Kind::Test { left, right, .. } => {
                let pair = (_dotted(ast, left), _dotted(ast, right));
                if seen.contains(&pair) {
                    return refuse(
                        at,
                        format!(
                            "Match each key once: remove the repeated `{} == {}`.",
                            pair.0, pair.1
                        ),
                    );
                }
                seen.insert(pair);
                form_keys.push((left, right));
            }
        }
    }
    let Some(time) = time else {
        return refuse(
            &on.span,
            format!("Add one time test last: `and {first}.t >= {target}.t`."),
        );
    };
    AsofFormOrAsofRefusal::AsofForm(Arc::new(AsofForm {
        keys: form_keys,
        time,
    }))
}

/// py: `_asof_join.py:187`
#[must_use]
pub fn lowered(ast: &Ast, clause: Id<JoinClause>) -> bool {
    ast.get(clause).on_clause.is_some_and(|on| {
        conjuncts(ast, ast.get(on).expression)
            .into_iter()
            .any(|item| _latest(ast, item))
    })
}

/// `select_items`, `naming_declarations`, `let_clause` and `join_clauses`.
type Body<'a> = (
    &'a [Id<SelectItem>],
    &'a [Id<QueryLetDeclaration>],
    Option<Id<LetClause>>,
    &'a [Id<JoinClause>],
);

/// The [`Body`] of the three relation bodies that have one
/// (`getattr(node, ..., ())`).
fn body(ast: &Ast, raw: NodeId) -> Option<Body<'_>> {
    match ast.node(raw) {
        Node::TableDef(n) => Some((
            &n.select_items,
            &n.naming_declarations,
            n.let_clause,
            &n.join_clauses,
        )),
        Node::QueryDef(n) => Some((
            &n.select_items,
            &n.naming_declarations,
            n.let_clause,
            &n.join_clauses,
        )),
        Node::SelectBody(n) => Some((
            &n.select_items,
            &n.naming_declarations,
            n.let_clause,
            &n.join_clauses,
        )),
        _ => None,
    }
}

/// What `lower_latest_rows`' closures share.
struct Lowering {
    used: BTreeSet<String>,
    next_occurrence: u32,
    /// Each authored asof JOIN left as written, and each latest-row test made,
    /// by its authored JOIN.
    kept: HashSet<Id<JoinClause>>,
    made: IndexMap<Id<JoinClause>, Id<AnyExpr>>,
}

impl Lowering {
    fn fresh(&mut self, span: &Span) -> Span {
        let occurrence = self.next_occurrence;
        self.next_occurrence += 1;
        Span {
            occurrence,
            ..span.clone()
        }
    }

    fn lower(
        &mut self,
        ast: &mut Ast,
        clause: Id<JoinClause>,
        aliases: &HashMap<String, String>,
    ) -> Id<JoinClause> {
        let node = ast.get(clause);
        let Some(on_clause) = node
            .on_clause
            .filter(|_| node.asof && !self.kept.contains(&clause))
        else {
            return clause;
        };
        let target = node.target_binding_name.clone();
        let expression = ast.get(on_clause).expression;
        let mut named: Vec<String> = Vec::new();
        for raw in crate::semantic::inline_functions::_tree_nodes(ast, expression.raw()) {
            if let Node::DottedNameExpr(item) = ast.node(raw)
                && item.parts[0] != target
                && !named.contains(&item.parts[0])
            {
                named.push(item.parts[0].clone());
            }
        }
        let AsofFormOrAsofRefusal::AsofForm(form) = asof_form(ast, clause, &named, &target) else {
            return clause;
        };
        let (mut relation, mut seen) =
            (ast.get(clause).target_relation_name.clone(), HashSet::new());
        while let Some(next) = aliases.get(&relation) {
            if !seen.insert(relation.clone()) {
                break;
            }
            relation = next.clone();
        }
        let later = generated_name((1..).map(|n| format!("{_LATER}_{n}")), &mut self.used)
            .expect("an endless supply of names");
        let whole = _on_word(ast, clause);
        let field =
            |this: &mut Self, ast: &mut Ast, node: Id<DottedNameExpr>, binding: &str| -> Expr {
                let part = ast.get(node).parts[1].clone();
                let span = this.fresh(&whole);
                Expr::DottedNameExpr(push(
                    ast,
                    DottedNameExpr {
                        span,
                        parts: vec![binding.to_owned(), part],
                    },
                ))
            };
        let test =
            |this: &mut Self, ast: &mut Ast, left: Expr, operator: &str, right: Expr| -> Expr {
                let span = this.fresh(&whole);
                Expr::ComparisonExpr(push(
                    ast,
                    ComparisonExpr {
                        span,
                        left,
                        operator: operator.to_owned(),
                        right,
                    },
                ))
            };
        let mut tests = Vec::new();
        for &(left, right) in &form.keys {
            let binding = ast.get(left).parts[0].clone();
            let left = field(self, ast, left, &binding);
            let right = field(self, ast, right, &later);
            tests.push(test(self, ast, left, "==", right));
        }
        let (earlier, joined) = form.time;
        let binding = ast.get(earlier).parts[0].clone();
        let (left, right) = (
            field(self, ast, earlier, &binding),
            field(self, ast, joined, &later),
        );
        tests.push(test(self, ast, left, ">=", right));
        let (left, right) = (
            field(self, ast, joined, &later),
            field(self, ast, joined, &target),
        );
        tests.push(test(self, ast, left, ">", right));
        let mut predicate = tests[0];
        for &item in &tests[1..] {
            let span = self.fresh(&whole);
            predicate = Expr::BinaryExpr(push(
                ast,
                BinaryExpr {
                    span,
                    left: predicate,
                    operator: "and".to_owned(),
                    right: item,
                },
            ));
        }
        let (span, binding_span, relation_span) =
            (self.fresh(&whole), self.fresh(&whole), self.fresh(&whole));
        let any = push(
            ast,
            AnyExpr {
                span,
                predicate,
                binding_name: later,
                binding_span,
                relation_name: relation,
                relation_span,
            },
        );
        self.made.insert(clause, any);
        let span = self.fresh(&whole);
        let latest = push(
            ast,
            UnaryExpr {
                span,
                operator: "not".to_owned(),
                operand: Expr::AnyExpr(any),
            },
        );
        let span = self.fresh(&whole);
        let on = push(
            ast,
            BinaryExpr {
                span,
                left: expression,
                operator: "and".to_owned(),
                right: Expr::UnaryExpr(latest),
            },
        );
        let on_clause = replace(ast, on_clause.raw(), "expression", on.raw());
        let rebuilt = replace(ast, clause.raw(), "on_clause", on_clause);
        ast.cast(rebuilt).expect("a JoinClause")
    }

    fn visit(&mut self, ast: &mut Ast, after: NodeId) -> NodeId {
        let Some((_, declared, let_clause, clauses)) = body(ast, after) else {
            return after;
        };
        if clauses.is_empty() || !clauses.iter().any(|item| ast.get(*item).asof) {
            return after;
        }
        if collects_or_unnests(ast, after) {
            // Refused for its nested fields before any latest-row test.
            return after;
        }
        let clauses = clauses.to_vec();
        let mut lets: Vec<(String, Expr, (u32, u32))> = declared
            .iter()
            .map(|item| {
                let item = ast.get(*item);
                (
                    item.name.clone(),
                    item.expression,
                    (item.span.line, item.span.column),
                )
            })
            .collect();
        if let Some(let_clause) = let_clause {
            lets.extend(ast.get(let_clause).bindings.iter().map(|item| {
                let item = ast.get(*item);
                (
                    item.name.clone(),
                    item.expression,
                    (item.span.line, item.span.column),
                )
            }));
        }
        let mut rebuilt = Vec::with_capacity(clauses.len());
        for &item in &clauses {
            let at = &ast.get(item).span;
            let at = (at.line, at.column);
            // Only a `let NAME = RELATION` before the JOIN names its relation.
            let aliases: HashMap<String, String> = lets
                .iter()
                .filter(|(_, _, start)| *start < at)
                .filter_map(|(name, expression, _)| match expression {
                    Expr::NameExpr(id) => Some((name.clone(), ast.get(*id).name.clone())),
                    _ => None,
                })
                .collect();
            rebuilt.push(self.lower(ast, item, &aliases));
        }
        if rebuilt == clauses {
            return after;
        }
        let mut next = rebuilt.into_iter();
        ast.replace_children(after, &mut |name, old| {
            if name == "join_clauses" {
                next.next().expect("one rebuilt JOIN per JOIN").raw()
            } else {
                old
            }
        })
        .unwrap_or_else(|error| panic!("replace() raised: {error}"))
    }
}

/// A new node, as the dataclass constructor checks it.
fn push<T: pietto_ast::ast_nodes::AstNode>(ast: &mut Ast, node: T) -> Id<T> {
    ast.push_checked(node)
        .unwrap_or_else(|error| panic!("the constructor raised: {error}"))
}

/// `replace(node, <field>=new)` of a field that holds one node.
fn replace(ast: &mut Ast, raw: NodeId, field: &str, new: NodeId) -> NodeId {
    ast.replace_children(raw, &mut |name, old| if name == field { new } else { old })
        .unwrap_or_else(|error| panic!("replace() raised: {error}"))
}

/// py: `_asof_join.py:195`
///
/// # Panics
/// When a rebuilt node's `__post_init__` raises, as `replace()` would.
pub fn lower_latest_rows(ast: &mut Ast, script: Id<Script>) -> Id<Script> {
    use crate::semantic::inline_functions::{_rebuild, _tree_nodes};

    let nodes = _tree_nodes(ast, script.raw());
    if !nodes
        .iter()
        .any(|raw| matches!(ast.node(*raw), Node::JoinClause(item) if item.asof))
    {
        return script;
    }
    let mut used = BTreeSet::new();
    for &raw in &nodes {
        let node = ast.node(raw);
        for attribute in ["name", "binding_name", "source_name", "target_binding_name"] {
            if let Some(name) = node.text_field(attribute) {
                used.insert(casefold(name));
            }
        }
        if let Node::DottedNameExpr(item) = node
            && let Some(first) = item.parts.first()
        {
            used.insert(casefold(first));
        }
    }
    let last = crate::semantic::inline_functions::_last_occurrence(ast, script.raw());
    let names = used.clone();
    let mut state = Lowering {
        used,
        next_occurrence: 1 + last,
        kept: HashSet::new(),
        made: IndexMap::new(),
    };
    let mut rebuilt = _rebuild(
        ast,
        script.raw(),
        &mut |ast, _, after| state.visit(ast, after),
        None,
    );
    // Only where normalization takes an `any(...)` in that JOIN's `on`; any
    // other asof JOIN keeps its own checks and the project refusal.
    let taken: HashSet<Id<AnyExpr>> = crate::semantic::existence_generators::_any_inventory(
        ast,
        ast.cast(rebuilt).expect("a Script"),
    )
    .into_iter()
    .map(|item| item.0)
    .collect();
    let dropped: Vec<Id<JoinClause>> = state
        .made
        .iter()
        .filter(|(_, test)| !taken.contains(*test))
        .map(|(clause, _)| *clause)
        .collect();
    state.kept.extend(dropped);
    if !state.kept.is_empty() {
        state.used.clone_from(&names);
        rebuilt = _rebuild(
            ast,
            script.raw(),
            &mut |ast, _, after| state.visit(ast, after),
            None,
        );
    }
    ast.cast(rebuilt).expect("a Script")
}

/// `_range`'s tuple: `(path, line, column, end_line, end_column)`.
pub type Range = (Option<Arc<pyvalue::PyStr>>, u32, u32, u32, u32);

/// py: `_asof_join.py:341`
#[must_use]
pub fn latest_row_ranges(ast: &Ast, script: Id<Script>) -> BTreeSet<Range> {
    crate::semantic::inline_functions::_tree_nodes(ast, script.raw())
        .into_iter()
        .filter_map(|raw| ast.cast::<JoinClause>(raw))
        .filter(|&clause| ast.get(clause).asof && lowered(ast, clause))
        .map(|clause| _range(&_on_word(ast, clause)))
        .collect()
}

/// py: `_asof_join.py:354`
///
/// # Panics
/// When `clause` has no `on` (Python's assert).
#[must_use]
pub fn _on_word(ast: &Ast, clause: Id<JoinClause>) -> Span {
    let start = &ast
        .get(ast.get(clause).on_clause.expect("an asof JOIN with `on`"))
        .span;
    Span {
        end_line: start.line,
        end_column: start.column + 2,
        occurrence: 0,
        ..start.clone()
    }
}

/// py: `_asof_join.py:365`
#[must_use]
pub fn _range(span: &Span) -> Range {
    (
        span.path.clone(),
        span.line,
        span.column,
        span.end_line,
        span.end_column,
    )
}

/// py: `_asof_join.py:369`
#[must_use]
pub fn conjunct_span(ast: &Ast, test: &(Id<DottedNameExpr>, Id<DottedNameExpr>)) -> Span {
    // The pair is in input order, which can differ from source order.
    let (a, b) = (&ast.get(test.0).span, &ast.get(test.1).span);
    let (start, end) = if (a.line, a.column) <= (b.line, b.column) {
        (a, b)
    } else {
        (b, a)
    };
    Span {
        end_line: end.end_line,
        end_column: end.end_column,
        ..start.clone()
    }
}

/// py: `_asof_join.py:379`
#[must_use]
pub fn collects_or_unnests(ast: &Ast, definition: NodeId) -> bool {
    let Some((items, declared, _, _)) = body(ast, definition) else {
        return false;
    };
    let mut pending: Vec<Expr> = items.iter().map(|item| ast.get(*item).expression).collect();
    pending.extend(declared.iter().map(|item| ast.get(*item).expression));
    while let Some(node) = pending.pop() {
        match node {
            Expr::CollectRelationExpr(_) => return true,
            Expr::CallExpr(id)
                if matches!(ast.get(id).callee, pietto_ast::ast_nodes::NameOrDotted::NameExpr(callee)
                    if ast.get(callee).name == "unnest") =>
            {
                return true;
            }
            _ => pending.extend(crate::semantic::aggregates::child_expressions(ast, node)),
        }
    }
    false
}

/// py: `_asof_join.py:403`
#[must_use]
pub fn time_type_message(earlier: Option<&str>, target: Option<&str>) -> Option<String> {
    if earlier == target && earlier.is_some_and(|name| TIME_TYPES.contains(&name)) {
        return None;
    }
    Some(format!(
        "The time test needs two values of one type, Date, Timestamp or Instant; got {} and {}.",
        earlier
            .filter(|name| !name.is_empty())
            .unwrap_or("an unknown type"),
        target
            .filter(|name| !name.is_empty())
            .unwrap_or("an unknown type")
    ))
}

/// py: `_asof_join.py:415`
#[must_use]
pub fn key_type_message(name: Option<&str>) -> Option<String> {
    (name == Some("Float")).then(|| "An asof key cannot be Float.".to_owned())
}

/// py: `_asof_join.py:423` (`ast` added: the form holds node ids): the first of `uniques` whose
/// fields are all keys of the JOIN or its time, by its position.
///
/// # Errors
/// The message of a JOIN that may leave several rows.
pub fn unique_key(
    ast: &Ast,
    form: &Arc<AsofForm>,
    first: &str,
    target: &str,
    shape: &str,
    uniques: &[(String, Vec<String>)],
    earlier_fields: &[(String, Vec<String>)],
    items: &[String],
) -> Result<usize, String> {
    let joined = |id: Id<DottedNameExpr>| ast.get(id).parts[1].clone();
    let mut written: Vec<String> = form.keys.iter().map(|(_, right)| joined(*right)).collect();
    written.push(joined(form.time.1));
    let matched: HashSet<&str> = written.iter().map(String::as_str).collect();
    let covered = uniques
        .iter()
        .position(|(_, fields)| fields.iter().all(|field| matched.contains(field.as_str())));
    if let Some(key) = covered {
        return Ok(key);
    }
    let head = format!(
        "Several rows of {target} may be the latest for one {first} row; Pietto does not pick one."
    );
    // Only a unique that `on` already partly matches is near a proof; one such
    // as a surrogate `unique(id)` would name an unrelated match.
    let near: Vec<&(String, Vec<String>)> = uniques
        .iter()
        .filter(|(_, fields)| fields.iter().any(|field| matched.contains(field.as_str())))
        .collect();
    let missing_of = |fields: &[String]| -> Vec<String> {
        fields
            .iter()
            .filter(|field| !matched.contains(field.as_str()))
            .cloned()
            .collect()
    };
    let Some((name, fields)) = near
        .iter()
        .copied()
        .min_by_key(|(_, fields)| missing_of(fields).len())
    else {
        let mut names: Vec<String> = Vec::new();
        for name in &written {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        // A name the shape does not declare yet, so the hint can be pasted.
        let mut declared: BTreeSet<String> = items.iter().map(|item| casefold(item)).collect();
        let key = generated_name(
            std::iter::once(format!("{target}_key"))
                .chain((2..).map(|n| format!("{target}_key_{n}"))),
            &mut declared,
        )
        .expect("an endless supply of names");
        return Err(format!(
            "{head} If the data has one row per {}, declare `{key} = unique({})` in shape {shape}.",
            _and(&names),
            names.join(", ")
        ));
    };
    let missing = missing_of(fields);
    let tests: Vec<String> = missing
        .iter()
        .map(|field| {
            let owners: Vec<&String> = earlier_fields
                .iter()
                .filter(|(_, names)| names.contains(field))
                .map(|(binding, _)| binding)
                .collect();
            if owners.len() == 1 {
                format!("{}.{field} == {target}.{field}", owners[0])
            } else {
                format!("match {target}.{field}")
            }
        })
        .collect();
    let remedy: Vec<String> = tests
        .iter()
        .map(|test| {
            if test.starts_with("match ") {
                format!("{test} in `on`")
            } else {
                format!("add `{test}`")
            }
        })
        .collect();
    Err(format!(
        "{head} {shape}.{name} = unique({}) has {}, which `on` does not match: {}.",
        fields.join(", "),
        _and(&missing),
        remedy.join(" and ")
    ))
}

/// py: `_asof_join.py:484`; `own` is the occurrence of `on`.
#[must_use]
pub fn _classify(ast: &Ast, node: Expr, earlier: &[String], target: &str, own: u32) -> Kind {
    let occurrence = |item: Expr| span(ast, item.raw()).occurrence != own;
    let inlined = |item: Expr| !ast.inlined_arguments(item).is_empty();
    if let Expr::BetweenExpr(id) = node {
        // A `def` argument or a part of a `def` or relationship body is no
        // test written in `on` itself.
        let between = ast.get(id);
        let parts = [node, between.lower, between.value, between.upper];
        if parts.iter().any(|item| inlined(*item) || occurrence(*item)) {
            return Kind::Other;
        }
        return Kind::Extra;
    }
    let Expr::ComparisonExpr(id) = node else {
        return Kind::Other;
    };
    let comparison = ast.get(id);
    if !matches!(comparison.operator.as_str(), "==" | ">=" | ">" | "<=" | "<") {
        return Kind::Other;
    }
    if occurrence(comparison.left) && occurrence(comparison.right) {
        // Both operands copied: the body of a relationship call.
        return Kind::Other;
    }
    if [node, comparison.left, comparison.right]
        .into_iter()
        .any(inlined)
    {
        // A `def` call: no test written in `on` itself.
        return Kind::Other;
    }
    if occurrence(comparison.left) {
        // The second comparison of a chain such as `a >= b >= c`, by its
        // operands: the `>=` half of `L < T.t <= E.t` is the time test.
        let item = _operands(ast, id, earlier, target);
        return if item.tag() == "time" {
            item
        } else {
            Kind::Extra
        };
    }
    _operands(ast, id, earlier, target)
}

/// py: `_asof_join.py:519`
///
/// # Panics
/// When `node`'s operator is not one `_classify` admits.
#[must_use]
pub fn _operands(ast: &Ast, node: Id<ComparisonExpr>, earlier: &[String], target: &str) -> Kind {
    let comparison = ast.get(node);
    let operands = [comparison.left, comparison.right];
    let sides = operands.map(|item| _side(ast, item, earlier, target));
    if sides.contains(&"bare") {
        return Kind::Bare;
    }
    if comparison.operator != "=="
        && sides
            .iter()
            .any(|side| matches!(*side, "earlier" | "target"))
        && sides
            .iter()
            .zip(operands)
            .any(|(side, item)| *side == "value" && _reads_field(ast, item, earlier, target))
    {
        // Time arithmetic, such as `orders.t >= price.t + 1`.
        return Kind::Extra;
    }
    let mut sorted = sides;
    sorted.sort_unstable();
    if sorted != ["earlier", "target"] {
        return Kind::Other;
    }
    let reversed = sides[0] == "target";
    let (left, right) = if reversed {
        (comparison.right, comparison.left)
    } else {
        (comparison.left, comparison.right)
    };
    let (Expr::DottedNameExpr(left), Expr::DottedNameExpr(right)) = (left, right) else {
        unreachable!("an earlier and a target side are dotted names")
    };
    let written = comparison.operator.as_str();
    let operator = if reversed {
        _FLIPPED
            .iter()
            .find(|(from, _)| *from == written)
            .map_or("==", |(_, to)| *to)
    } else {
        ["==", ">=", ">", "<=", "<"]
            .into_iter()
            .find(|item| *item == written)
            .unwrap_or_else(|| panic!("not an asof operator: {written}"))
    };
    Kind::Test {
        left,
        operator,
        right,
        reversed,
    }
}

/// py: `_asof_join.py:544`
#[must_use]
pub fn _side(ast: &Ast, node: Expr, earlier: &[String], target: &str) -> &'static str {
    match node {
        Expr::NameExpr(_) => "bare",
        Expr::DottedNameExpr(id) if ast.get(id).parts.len() == 2 => {
            let first = &ast.get(id).parts[0];
            if first == target {
                "target"
            } else if earlier.contains(first) {
                "earlier"
            } else {
                "value"
            }
        }
        _ => "value",
    }
}

/// py: `_asof_join.py:555`
#[must_use]
pub fn _reads_field(ast: &Ast, node: Expr, earlier: &[String], target: &str) -> bool {
    let mut pending = vec![node];
    while let Some(item) = pending.pop() {
        if matches!(item, Expr::DottedNameExpr(_)) && _side(ast, item, earlier, target) != "value" {
            return true;
        }
        if let Expr::BinaryExpr(id) = item {
            pending.extend([ast.get(id).left, ast.get(id).right]);
        }
    }
    false
}

/// py: `_asof_join.py:568`
#[must_use]
pub fn _extra_message(
    ast: &Ast,
    clause: Id<JoinClause>,
    part: Expr,
    kinds: &[Kind],
    head_index: usize,
    index: usize,
    first: &str,
    earlier: &[String],
) -> String {
    let node = ast.get(clause);
    let target = &node.target_binding_name;
    let (head, item) = (kinds[head_index], kinds[index]);
    if index != head_index
        && let (
            Kind::Test {
                left: head_left,
                right: head_right,
                ..
            },
            Kind::Test {
                left,
                operator,
                right,
                ..
            },
        ) = (head, item)
        && head.tag() == "time"
        && matches!(operator, "<" | "<=")
        && _dotted(ast, left) == _dotted(ast, head_left)
        && _dotted(ast, right) != _dotted(ast, head_right)
    {
        return format!("For a validity range, use `left join {target} on` with both tests.");
    }
    let mut keep = String::new();
    if index != head_index
        && let Kind::Test {
            left,
            right,
            reversed: true,
            ..
        } = head
        && head.tag() == "time"
        && ast.get(right).span.occurrence != node.span.occurrence
    {
        // `L < TARGET.t <= EARLIER.t`: its second half is the time test.
        keep = format!(
            "keep `{} >= {}` in `on`; ",
            _dotted(ast, left),
            _dotted(ast, right)
        );
    }
    let shown = |text: Option<String>| text.unwrap_or_else(|| "None".to_owned());
    let text = match part {
        Expr::BetweenExpr(id)
            if _side(ast, ast.get(id).value, earlier, target) == "target"
                && _side(ast, ast.get(id).upper, earlier, target) == "earlier" =>
        {
            // `L <= TARGET.t <= EARLIER.t`: its upper half is the time test.
            let between = ast.get(id);
            keep = format!(
                "keep `{} >= {}` in `on`; ",
                shown(_render(ast, between.upper)),
                shown(_render(ast, between.value))
            );
            let value = _render(ast, between.value);
            _render(ast, between.lower).map(|lower| format!("{lower} <= {}", shown(value)))
        }
        _ => _render(ast, part),
    };
    let text = text
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "<test>".to_owned());
    if node.kind == AuthoredJoinKind::Inner {
        return format!(
            "An asof `on` takes one time test; {keep}test the chosen row after the JOIN instead: `where {text}`."
        );
    }
    format!(
        "An asof `on` takes one time test; {keep}to keep every {first} row, test the chosen row in select instead: `x = {target}.<field> if {text} else None`."
    )
}

/// py: `_asof_join.py:623`
///
/// # Panics
/// When an int literal has more digits than `str()` writes (its ValueError).
#[must_use]
pub fn _render(ast: &Ast, node: Expr) -> Option<String> {
    match node {
        Expr::DottedNameExpr(id) => Some(ast.get(id).parts.join(".")),
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::LiteralExpr(id) => match &ast.get(id).value {
            LiteralValue::None | LiteralValue::Str(_) => None,
            LiteralValue::Bool(value) => Some(if *value { "True" } else { "False" }.to_owned()),
            LiteralValue::Int(value) => {
                Some(value.repr().unwrap_or_else(|error| panic!("{error}")))
            }
            LiteralValue::Float(value) => Some(pyvalue::float::repr(*value)),
            LiteralValue::Decimal(value) => Some(pyvalue::float::repr(value.binary64())),
            LiteralValue::Date(value) => Some(value.isoformat()),
            LiteralValue::DateTime(value) => Some(value.isoformat().replacen('T', " ", 1)),
        },
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            Some(format!(
                "{} {} {}",
                _render(ast, node.left)?,
                node.operator,
                _render(ast, node.right)?
            ))
        }
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            Some(format!(
                "{} {} {}",
                _render(ast, node.left)?,
                node.operator,
                _render(ast, node.right)?
            ))
        }
        Expr::BetweenExpr(id) => {
            let node = ast.get(id);
            let (lower, value, upper) = (
                _render(ast, node.lower),
                _render(ast, node.value),
                _render(ast, node.upper),
            );
            Some(format!("{} <= {} <= {}", lower?, value?, upper?))
        }
        _ => None,
    }
}

/// py: `_asof_join.py:647`
#[must_use]
pub fn _latest(ast: &Ast, node: Expr) -> bool {
    let Expr::UnaryExpr(id) = node else {
        return false;
    };
    let unary = ast.get(id);
    unary.operator == "not"
        && unary.span.occurrence != 0
        && matches!(unary.operand, Expr::AnyExpr(any) if ast.get(any).binding_name.starts_with(_LATER))
}

/// py: `_asof_join.py:659`
#[must_use]
pub fn _dotted(ast: &Ast, node: Id<DottedNameExpr>) -> String {
    ast.get(node).parts.join(".")
}

/// py: `_asof_join.py:664`
///
/// # Panics
/// When `items` is empty (Python's IndexError).
#[must_use]
pub fn _and(items: &[String]) -> String {
    match items {
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        [] => panic!("IndexError: list index out of range"),
    }
}

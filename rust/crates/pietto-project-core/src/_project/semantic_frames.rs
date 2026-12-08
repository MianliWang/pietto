//! The Python frames the oracle's project semantic passes need for a module's expressions (lane
//! capbound3; no Python counterpart). 0.2.3 raises `RecursionError` when a frame passes the limit
//! of 1000 (CPython 3.13.13); each pass's caller answers it with PIE-S2006. Rust walks no deeper
//! than it must, so it counts those frames from the AST instead.
//!
//! A pass walks each expression site with a few recursive functions; the deepest frame is the
//! deepest of those walks, each its base (frames below the pass's own frame) plus its cost along
//! the expression's deepest path (per node kind). [`Walk`] models the walk kinds and [`walks`]
//! gives, per mode, pass and site, the walks that run and their bases, all measured on the oracle
//! (`tools/capbound3/frames.py`, vectors in `tests/fixtures/semantic_frames.txt`). An unmeasured
//! site takes every walk at the deepest measured base, so the model never refuses less than 0.2.3
//! there (blueprint 3.5); it may refuse a little more (R-CPY).

use pietto_ast::ast_nodes::{
    AnyExpr, Ast, CollectRelationExpr, Expr, FieldValue, FromClause, Id, JoinClause,
    LetRelationDef, NameExpr, NodeId, NodeKind, RelationExistsExpr, RelationMembershipExpr,
    RelationScalarExpr, Script, SetOperand,
};

/// CPython's recursion limit: a frame deeper than this raises `RecursionError`.
pub const RECURSION_LIMIT: i64 = 1000;

/// A project semantic pass whose walks recurse with the expressions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// `build_empty_project_semantic_result`.
    Semantic,
    /// `build_project_completed_semantic_result` (explicit modules). A LEGACY_FLAT project's
    /// check (`check_legacy_flat_semantics`) walks deep only inside `_analyze_script`, which
    /// skips a script past 450 levels and swallows `RecursionError`: no pass here.
    Completion,
}

/// Where an expression sits, as the passes walk it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Site {
    Select,
    /// A select item that holds a semantic aggregate call.
    SelectAggregate,
    Where,
    Let,
    Having,
    Order,
    Qualify,
    On,
    Other,
}

/// One recursive walk over an expression and its base (frames below the pass's frame at the
/// walk's first frame on the root).
#[derive(Clone, Copy, Debug)]
enum Walk {
    /// `infer_row_expression` > `_infer` > `_binary_value_type` ...: 2 frames per binary, unary
    /// or conditional level, 3 per call, 1 per comparison or `is None`; helper peaks on top.
    Infer(i64),
    /// `contains_semantic_aggregate` > `<genexpr>`, `_direct_name_leaves` > `<genexpr>` and their
    /// kin: 2 frames per node of any kind, 3 on a leaf.
    Generic(i64),
    /// [`Walk::Generic`] that does not enter a window expression.
    GenericNoWindow(i64),
    /// [`Walk::Generic`] that stops at a comparison or `is None` (the joined carry of a WHERE).
    Carry(i64),
    /// `check_satisfying_clauses` > `checked` > `_infer_predicate`: 2 frames per `and`/`or`, a
    /// name leaf at 14 (its diagnostic), a comparison's operands as [`Walk::Generic`] from its
    /// second field (the comparison's own frames), anything else 1 frame per level.
    Satisfy(i64, i64),
    /// Dataclass `__hash__` of the expression: 1 frame per level, its second field on the leaf.
    Hash(i64),
}

use Site::{Having, Let, On, Order, Other, Qualify, Select, SelectAggregate, Where};
use Walk::{Carry, Generic, GenericNoWindow, Hash, Infer, Satisfy};

/// The walks of `pass` over a `site` expression; `joined` when its relation body joins,
/// `in_let` inside a `let` relation. `legacy` is a LEGACY_FLAT project (its semantic pass differs).
fn walks(legacy: bool, pass: Pass, site: Site, joined: bool, in_let: bool) -> &'static [Walk] {
    match (pass, legacy) {
        (Pass::Semantic, false) => match (site, joined) {
            (Select, false) => &[Infer(6), Generic(6), Hash(17)],
            (Select, true) => &[Generic(7), Hash(17)],
            (SelectAggregate, _) => &[Infer(8), Generic(8), Hash(17)],
            (Where, false) => &[Infer(6), Generic(6), Hash(17)],
            (Let, _) => &[Infer(8), Generic(7), Hash(17)],
            (Having, false) => &[Satisfy(0, 10), Generic(5), Hash(17)],
            (Order, false) => &[Generic(6), Hash(17)],
            (Qualify, false) => &[Generic(5), Hash(17)],
            (Where | Having | Order | Qualify | On, true) | (On, false) => &[Hash(17)],
            (Other, _) => &[Infer(8), Generic(8), Satisfy(2, 11), Hash(17)],
        },
        (Pass::Completion, _) => match (site, joined, in_let) {
            (Order, false, false) => &[Infer(7), Generic(8)],
            (Qualify, false, false) => &[Infer(7), Generic(6)],
            (Select | SelectAggregate | Where | Let | Having | On, false, false) => &[],
            (Where, false, true) => &[Infer(9), Generic(7)],
            (Where, true, true) => &[Infer(8)],
            (Where, true, false) => &[Infer(8), Generic(10), Carry(12)],
            (On | Order | Select, true, false) => &[Infer(9), Generic(10)],
            (Qualify, true, false) => &[Infer(10), Generic(9)],
            (Having, true, false) => &[Satisfy(2, 11)],
            _ => &[Infer(10), Generic(10), Carry(12), Satisfy(2, 11)],
        },
        (Pass::Semantic, true) => match site {
            Select => &[Infer(5), GenericNoWindow(4), Hash(11)],
            SelectAggregate => &[Infer(9), GenericNoWindow(9), Hash(11)],
            Let => &[Infer(8), Generic(7), Hash(12)],
            Having => &[Satisfy(1, 10), Hash(12)],
            Where => &[Hash(9)],
            Order | Qualify => &[Hash(10)],
            On => &[Hash(8)],
            Other => &[Infer(9), Generic(9), Satisfy(1, 10), Hash(12)],
        },
    }
}

/// The deepest frame (below the pass's own frame) that `pass` needs for the expressions of
/// `scripts`; 0 when none recurses.
#[must_use]
pub fn deepest_frame(ast: &Ast, scripts: &[Id<Script>], legacy: bool, pass: Pass) -> i64 {
    let read = read_names(ast, scripts);
    let mut deepest = 0;
    // (node, joined, in_let) for every non-expression node; an expression starts a site.
    let mut pending: Vec<(NodeId, bool, bool)> = scripts
        .iter()
        .map(|script| (script.raw(), false, false))
        .collect();
    while let Some((raw, joined, in_let)) = pending.pop() {
        let kind = ast.kind(raw);
        // The completion walks a `let` relation only where something reads it.
        if pass == Pass::Completion
            && let Some(id) = ast.cast::<LetRelationDef>(raw)
            && !read.contains(ast.get(id).name.as_str())
        {
            continue;
        }
        let fields = ast.fields(raw);
        let joined = fields
            .iter()
            .find(|(name, _)| *name == "join_clauses")
            .map_or(
                joined,
                |(_, value)| matches!(value, FieldValue::Tuple(items) if !items.is_empty()),
            );
        let in_let = in_let || kind == NodeKind::LetRelationDef;
        for (name, value) in fields {
            let mut values = vec![value];
            while let Some(value) = values.pop() {
                match value {
                    FieldValue::Leaf => {}
                    FieldValue::Tuple(items) => values.extend(items),
                    FieldValue::Node(child) => match Expr::of(ast, child) {
                        Some(expression) => {
                            let site = site(ast, kind, name, expression);
                            for &walk in walks(legacy, pass, site, joined, in_let) {
                                deepest = deepest.max(frames(ast, expression, walk));
                            }
                        }
                        None => pending.push((child, joined, in_let)),
                    },
                }
            }
        }
    }
    deepest
}

/// Every name a relation could be read by in `scripts` (a superset: any name read, any source,
/// join target, set operand or relation-reading expression).
fn read_names<'a>(ast: &'a Ast, scripts: &[Id<Script>]) -> std::collections::BTreeSet<&'a str> {
    let mut names = std::collections::BTreeSet::new();
    let mut values: Vec<FieldValue> = scripts
        .iter()
        .map(|script| FieldValue::Node(script.raw()))
        .collect();
    while let Some(value) = values.pop() {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Tuple(items) => values.extend(items),
            FieldValue::Node(raw) => {
                let name = match ast.kind(raw) {
                    NodeKind::NameExpr => ast
                        .cast::<NameExpr>(raw)
                        .map(|id| ast.get(id).name.as_str()),
                    NodeKind::FromClause => ast
                        .cast::<FromClause>(raw)
                        .map(|id| ast.get(id).source_name.as_str()),
                    NodeKind::JoinClause => ast
                        .cast::<JoinClause>(raw)
                        .map(|id| ast.get(id).target_relation_name.as_str()),
                    NodeKind::SetOperand => ast
                        .cast::<SetOperand>(raw)
                        .map(|id| ast.get(id).relation_name.as_str()),
                    NodeKind::RelationMembershipExpr => ast
                        .cast::<RelationMembershipExpr>(raw)
                        .map(|id| ast.get(id).relation_name.as_str()),
                    NodeKind::RelationExistsExpr => ast
                        .cast::<RelationExistsExpr>(raw)
                        .map(|id| ast.get(id).relation_name.as_str()),
                    NodeKind::AnyExpr => ast
                        .cast::<AnyExpr>(raw)
                        .map(|id| ast.get(id).relation_name.as_str()),
                    NodeKind::CollectRelationExpr => ast
                        .cast::<CollectRelationExpr>(raw)
                        .map(|id| ast.get(id).relation_name.as_str()),
                    NodeKind::RelationScalarExpr => ast
                        .cast::<RelationScalarExpr>(raw)
                        .map(|id| ast.get(id).relation_name.as_str()),
                    _ => None,
                };
                names.extend(name);
                values.extend(ast.fields(raw).into_iter().map(|(_, value)| value));
            }
        }
    }
    names
}

fn site(ast: &Ast, parent: NodeKind, field: &str, expression: Expr) -> Site {
    match (parent, field) {
        (NodeKind::SelectItem, _) => {
            if contains_semantic_aggregate(ast, expression) {
                SelectAggregate
            } else {
                Select
            }
        }
        (NodeKind::WhereClause | NodeKind::JoinFilterClause, _) => Where,
        (NodeKind::SatisfyingClause, _) => Having,
        (NodeKind::QualifyClause, _) => Qualify,
        (NodeKind::OrderItem, _) => Order,
        (NodeKind::JoinOnClause, _) => On,
        (NodeKind::QueryLetDeclaration | NodeKind::LetBinding, _) => Let,
        _ => Other,
    }
}

fn contains_semantic_aggregate(ast: &Ast, expression: Expr) -> bool {
    use pietto_semantic::semantic::aggregates::{child_expressions, is_semantic_aggregate_call};
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        if is_semantic_aggregate_call(ast, node) {
            return true;
        }
        pending.extend(child_expressions(ast, node));
    }
    false
}

/// The expression children of `raw` (through the non-expression nodes between, a window's
/// spec and order items among them).
fn children(ast: &Ast, raw: NodeId, out: &mut Vec<Expr>) {
    let mut values: Vec<FieldValue> = ast
        .fields(raw)
        .into_iter()
        .map(|(_, value)| value)
        .collect();
    while let Some(value) = values.pop() {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Tuple(items) => values.extend(items),
            FieldValue::Node(child) => match Expr::of(ast, child) {
                Some(expression) => out.push(expression),
                None => values.extend(ast.fields(child).into_iter().map(|(_, value)| value)),
            },
        }
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Infer,
    Generic { windows: bool, carry: bool },
    Satisfy(i64),
    Hash,
}

/// `walk`'s deepest frame over `root`: its base plus, along the deepest path, each node's own
/// frames and the peak its helpers reach on the node at the bottom.
fn frames(ast: &Ast, root: Expr, walk: Walk) -> i64 {
    let (base, mode, leaf_hash) = match walk {
        Infer(base) => (base, Mode::Infer, 0),
        Generic(base) => (
            base,
            Mode::Generic {
                windows: true,
                carry: false,
            },
            0,
        ),
        GenericNoWindow(base) => (
            base,
            Mode::Generic {
                windows: false,
                carry: false,
            },
            0,
        ),
        Carry(base) => (
            base,
            Mode::Generic {
                windows: true,
                carry: true,
            },
            0,
        ),
        Satisfy(base, comparison) => (base, Mode::Satisfy(comparison), 0),
        Hash(leaf) => (0, Mode::Hash, leaf),
    };
    let mut deepest = 0;
    let mut kids = Vec::new();
    let mut pending = vec![(root, base, mode)];
    while let Some((node, depth, mode)) = pending.pop() {
        kids.clear();
        children(ast, node.raw(), &mut kids);
        let (own, peak, next) = match mode {
            Mode::Infer => {
                let (own, peak) = infer_cost(ast, node);
                if matches!(node, Expr::WindowExpr(_)) {
                    kids.clear();
                }
                (own, peak, mode)
            }
            Mode::Generic { windows, carry } => {
                let stop = (!windows && matches!(node, Expr::WindowExpr(_)))
                    || (carry && matches!(node, Expr::ComparisonExpr(_) | Expr::IsNullExpr(_)));
                if stop {
                    kids.clear();
                }
                let peak = if kids.is_empty() {
                    3
                } else if matches!(node, Expr::CallExpr(_)) {
                    5
                } else {
                    3
                };
                (2, peak, mode)
            }
            Mode::Satisfy(comparison) => match node {
                Expr::BinaryExpr(id) if matches!(ast.get(id).operator.as_str(), "and" | "or") => {
                    (2, 2, mode)
                }
                Expr::ComparisonExpr(_) => (
                    comparison,
                    comparison + 3,
                    Mode::Generic {
                        windows: true,
                        carry: false,
                    },
                ),
                _ if kids.is_empty() => (0, 14, mode),
                _ => (1, 1, Mode::Hash),
            },
            Mode::Hash => (1, if kids.is_empty() { 10 } else { 1 }, mode),
        };
        let leaf = if matches!(mode, Mode::Hash) && kids.is_empty() && leaf_hash > 0 {
            leaf_hash
        } else {
            peak
        };
        deepest = deepest.max(depth + leaf);
        pending.extend(kids.iter().map(|&kid| (kid, depth + own, next)));
    }
    deepest
}

/// `_infer`'s own frames on `node` (before its operands' `_infer`) and the deepest its helpers
/// reach from `node`'s `_infer` frame.
fn infer_cost(ast: &Ast, node: Expr) -> (i64, i64) {
    match node {
        // `_binary_value_type`; arithmetic peaks at `resolved_binary_value_type` >
        // `_binary_arithmetic_result_type` > `_is_numeric` > `_is_builtin`.
        Expr::BinaryExpr(id) => {
            let arithmetic = !matches!(ast.get(id).operator.as_str(), "and" | "or");
            (2, if arithmetic { 6 } else { 2 })
        }
        // Typed inline; a comparison other than LIKE reads its operands through
        // `_reads_null_literal`, two generator expressions and `_let_chain`.
        Expr::ComparisonExpr(id) => {
            let like = matches!(ast.get(id).operator.as_str(), "like" | "not like");
            (1, if like { 1 } else { 5 })
        }
        Expr::IsNullExpr(_) => (1, 1),
        Expr::UnaryExpr(_) => (2, 2),
        // `_conditional_value_type` > `_null_reads` > ... > `_let_chain`.
        Expr::ConditionalExpr(_) => (2, 9),
        // `_call_value_type` > `_call_argument_types`; a number call's `_null_reads` chain.
        Expr::CallExpr(_) => (3, 9),
        Expr::MembershipExpr(_) => (2, 6),
        // `_unknown_function_diagnostic`; a window's operands are not typed here.
        Expr::WindowExpr(_) => (0, 5),
        // `__hash__` > `__hash__` of a name read.
        Expr::NameExpr(_) | Expr::DottedNameExpr(_) | Expr::CapturedFieldExpr(_) => (0, 3),
        // `_literal_value_type` > `resolved_literal_value_type` > `_builtin_value_type` > `__init__`.
        Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_) => (0, 5),
        _ => (2, 9),
    }
}

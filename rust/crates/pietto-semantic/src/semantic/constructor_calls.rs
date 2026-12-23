//! Mirror of `pietto.semantic.constructor_calls` (`src/pietto/semantic/constructor_calls.py`, 209 lines; Pietto 191f0eed).

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, CallExpr, CastExpr, ComparisonExpr, ConditionalExpr, Expr, Id, IsNullExpr, NameOrDotted,
    Node, NodeId, Nullability, Script, Span, TypeExpr,
};
use pietto_diag::errors::Diagnostic;

pub use crate::_builtin_shadows::{builtin_shadows, in_concat_file, shadowed_builtin_names};
use crate::py::span;

/// py: `semantic/constructor_calls.py:27` — `max(a, b)` and `min(a, b)` and their comparison operators.
pub const _EXTREMA: &[(&str, &str)] = &[("max", "<"), ("min", ">")];

/// py: `semantic/constructor_calls.py:30` — preserve authored callable meanings before recognizing a constructor.
///
/// The one `occurrence_observer` sees the outer rebuild and every copy, as in
/// Python (a `RefCell`: a copy runs inside the outer visit, never inside the
/// outer observer). `expanded` counts the nodes that the extrema add.
///
/// # Panics
/// When a rebuilt node's `__post_init__` raises, as `replace()` would.
pub fn normalize_float_calls(
    ast: &mut Ast,
    script: Id<Script>,
    occurrence_observer: Option<crate::semantic::inline_functions::OccurrenceObserver<'_>>,
    expanded: &Cell<i64>,
) -> (Id<Script>, Vec<Arc<Diagnostic>>) {
    use crate::semantic::inline_functions::{
        _MAX_EXPANSION_DEPTH, _MAX_EXPANSION_NODES, _diagnostic, _expands, _last_occurrence,
        _measure, _ordered, _rebuild, _size_diagnostic, _total_diagnostic, _tree_nodes,
    };

    let constructors = ["Float", "Text"];
    let shadowed = shadowed_builtin_names(ast, script);
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    // A window's or a table function's own call stays a call, whose reader
    // checks its name: `Float(x) window(...)` is an unknown window function,
    // as `Int(x) window(...)` is.
    let calls: HashSet<NodeId> = _tree_nodes(ast, script.raw())
        .into_iter()
        .filter_map(|node| match ast.node(node) {
            Node::WindowExpr(item) => Some(item.call.raw()),
            Node::TableFunctionFromClause(item) => Some(item.call.raw()),
            _ => None,
        })
        .collect();
    // Above every occurrence the script holds, so each copy is a new node.
    let occurrences = Cell::new(1 + _last_occurrence(ast, script.raw()));
    let next = || {
        let occurrence = occurrences.get();
        occurrences.set(occurrence + 1);
        occurrence
    };
    let observer = RefCell::new(occurrence_observer);
    let observe = |ast: &Ast, original: NodeId, result: NodeId| {
        if let Some(observer) = observer.borrow_mut().as_mut() {
            observer(ast, original, result);
        }
    };

    // `node` again, as the same text written out once more.
    let copy = |ast: &mut Ast, node: Expr| -> Expr {
        let mut copied = |ast: &mut Ast, _: NodeId, rebuilt: NodeId| -> NodeId {
            let Some(span) = ast.node(rebuilt).span() else {
                return rebuilt;
            };
            let span = Span {
                occurrence: next(),
                ..span.clone()
            };
            ast.replace_span(rebuilt, span)
                .unwrap_or_else(|error| panic!("replace() raised: {error}"))
        };
        let raw = _rebuild(
            ast,
            node.raw(),
            &mut copied,
            Some(&mut |ast: &Ast, a: NodeId, b: NodeId| observe(ast, a, b)),
        );
        Expr::of(ast, raw).expect("a copy of an expression is an expression")
    };

    let extremum = |ast: &mut Ast, call: Id<CallExpr>, operator: &str| -> Expr {
        // The nodes no text is written for are at the called name, outside
        // the arguments' text (`written_extremum`).
        let node = ast.get(call);
        let (span, callee) = (node.span.clone(), span_of(ast, node.callee).clone());
        let [first, second] = node.arguments[..] else {
            unreachable!("two arguments")
        };
        let at = || Span {
            occurrence: next(),
            ..callee.clone()
        };
        let chosen_span = at();
        let comparison_span = at();
        let right = copy(ast, second);
        let comparison = push(
            ast,
            ComparisonExpr {
                span: comparison_span,
                left: first,
                operator: operator.to_owned(),
                right,
            },
        );
        let when_false = copy(ast, first);
        let chosen = push(
            ast,
            ConditionalExpr {
                span: chosen_span,
                when_true: second,
                condition: Expr::ComparisonExpr(comparison),
                when_false,
            },
        );
        if let Expr::LiteralExpr(literal) = second
            && !matches!(
                ast.get(literal).value,
                pietto_ast::ast_nodes::LiteralValue::None
            )
        {
            let raw = ast
                .replace_span(chosen.raw(), span)
                .unwrap_or_else(|error| panic!("replace() raised: {error}"));
            return Expr::of(ast, raw).expect("a conditional");
        }
        let test_span = at();
        let value = copy(ast, second);
        let test = push(
            ast,
            IsNullExpr {
                span: test_span,
                value,
                negated: true,
            },
        );
        let when_false = copy(ast, second);
        Expr::ConditionalExpr(push(
            ast,
            ConditionalExpr {
                span,
                when_true: Expr::ConditionalExpr(chosen),
                condition: Expr::IsNullExpr(test),
                when_false,
            },
        ))
    };

    // Whether a call passed the limit of all expansions together.
    let mut full = false;
    let mut normalize = |ast: &mut Ast, original: NodeId, rebuilt: NodeId| -> NodeId {
        let mut rebuilt = rebuilt;
        let named = ast
            .cast::<CallExpr>(rebuilt)
            .and_then(|call| match ast.get(call).callee {
                NameOrDotted::NameExpr(name) if !calls.contains(&original) => {
                    Some((call, ast.get(name).name.clone()))
                }
                _ => None,
            });
        if let Some((call, name)) = named {
            let node = ast.get(call);
            let operator = _EXTREMA
                .iter()
                .find(|(extremum, _)| *extremum == name)
                .map(|(_, operator)| *operator);
            if let Some(operator) = operator
                && !shadowed.contains(&name)
                && node.arguments.len() == 2
                && node.aggregate_order_by.is_empty()
            {
                if full {
                    return original;
                }
                let span = node.span.clone();
                let before = occurrences.get();
                let written = extremum(ast, call, operator);
                // Each call writes its arguments out again, a nested call too, so
                // a nest is bounded as a def's expansion is.
                let size = _measure(ast, written);
                if size.nodes > _MAX_EXPANSION_NODES || size.depth > _MAX_EXPANSION_DEPTH {
                    diagnostics.push(_size_diagnostic(ast, &name, size.nodes, size.depth, span));
                    return original;
                }
                if !_expands(expanded, i64::from(occurrences.get() - before)) {
                    full = true;
                    diagnostics.push(_total_diagnostic(ast, &name, span));
                    return original;
                }
                rebuilt = written.raw();
            } else if constructors.contains(&name.as_str()) && !shadowed.contains(&name) {
                if !node.aggregate_order_by.is_empty() {
                    let span = node.span.clone();
                    diagnostics.push(_diagnostic(
                        ast,
                        "PIE-S2104",
                        crate::semantic::aggregates::INTERNAL_ORDER_ONLY,
                        span,
                    ));
                    return rebuilt;
                }
                if node.arguments.len() == 1 {
                    let (span, value) = (node.span.clone(), node.arguments[0]);
                    let NameOrDotted::NameExpr(callee) = node.callee else {
                        unreachable!("a named call")
                    };
                    let callee_span = ast.get(callee).span.clone();
                    let target = push(
                        ast,
                        TypeExpr {
                            span: callee_span,
                            name,
                            arguments: vec![],
                            nullability: Nullability::Implicit,
                        },
                    );
                    rebuilt = push(
                        ast,
                        CastExpr {
                            span,
                            value,
                            target,
                        },
                    )
                    .raw();
                } else {
                    let message = format!(
                        "Invalid arguments for constructor {name}: expected 1, got {}",
                        node.arguments.len()
                    );
                    let span = node.span.clone();
                    diagnostics.push(_diagnostic(ast, "PIE-S2104", &message, span));
                }
            }
        }
        if rebuilt != original
            && let (Some(before), Some(mut expression)) =
                (Expr::of(ast, original), Expr::of(ast, rebuilt))
        {
            let slots = ast.inlined_arguments(before).to_vec();
            for slot in slots {
                expression = ast.with_inlined_argument(expression, slot);
            }
            rebuilt = expression.raw();
        }
        rebuilt
    };

    let normalized = _rebuild(
        ast,
        script.raw(),
        &mut normalize,
        Some(&mut |ast: &Ast, a: NodeId, b: NodeId| observe(ast, a, b)),
    );
    let normalized = ast.cast(normalized).expect("a Script");
    (normalized, _ordered(&diagnostics))
}

/// A new node, as the dataclass constructor checks it.
fn push<T: pietto_ast::ast_nodes::AstNode>(ast: &mut Ast, node: T) -> Id<T> {
    ast.push_checked(node)
        .unwrap_or_else(|error| panic!("the constructor raised: {error}"))
}

fn span_of(ast: &Ast, node: NameOrDotted) -> &Span {
    span(ast, node.raw())
}

/// py: `semantic/constructor_calls.py:173` — the name and the two arguments of
/// the `max` or `min` call `expression` is written for, and its nodes that no
/// text is written for; None for any other conditional.
pub fn written_extremum(
    ast: &Ast,
    expression: Id<ConditionalExpr>,
) -> Option<(String, Expr, Expr, Vec<Expr>)> {
    let node = ast.get(expression);
    let mut chosen = expression;
    let mut parts: Vec<Expr> = vec![];
    if let Expr::IsNullExpr(test) = node.condition {
        let Expr::ConditionalExpr(inner) = node.when_true else {
            return None;
        };
        if _within(span(ast, ast.get(test).value.raw()), &ast.get(test).span) {
            return None;
        }
        chosen = inner;
        parts = vec![node.condition, node.when_true];
    }
    let chosen_node = ast.get(chosen);
    let Expr::ComparisonExpr(comparison) = chosen_node.condition else {
        return None;
    };
    let compared = ast.get(comparison);
    let left = span(ast, compared.left.raw());
    if !_EXTREMA
        .iter()
        .any(|(_, operator)| *operator == compared.operator)
        || _within(left, &compared.span)
        || !_within(left, &node.span)
    {
        return None;
    }
    let name = if compared.operator == "<" {
        "max"
    } else {
        "min"
    };
    parts.push(chosen_node.condition);
    Some((name.to_owned(), compared.left, chosen_node.when_true, parts))
}

/// py: `semantic/constructor_calls.py:204`
pub fn _within(inner: &Span, outer: &Span) -> bool {
    inner.path == outer.path
        && (outer.line, outer.column) <= (inner.line, inner.column)
        && (inner.end_line, inner.end_column) <= (outer.end_line, outer.end_column)
}

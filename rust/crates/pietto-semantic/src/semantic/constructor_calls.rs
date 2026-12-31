//! Mirror of `pietto.semantic.constructor_calls` (`src/pietto/semantic/constructor_calls.py`, 209 lines; Pietto 191f0eed).

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, CallExpr, CastExpr, ComparisonExpr, ConditionalExpr, Expr, Id, IsNullExpr, LiteralExpr,
    LiteralValue, NameOrDotted, Node, NodeId, Nullability, Script, Span, TypeArgument, TypeExpr,
    UnaryExpr,
};
use pietto_diag::errors::Diagnostic;
use pyvalue::decimal::PyDecimal;

pub use crate::_builtin_shadows::{builtin_shadows, in_concat_file, shadowed_builtin_names};
use crate::py::span;
use crate::semantic::analyzer::_decimal_precision_scale_fact;
use crate::semantic::constant_numbers::LITERAL_DIGITS;
use crate::semantic::constants::_number;
use crate::semantic::expressions::{stands_there, with_suggestion};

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

    let constructors = ["Decimal", "Float", "Text"];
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
                let decimal = name == "Decimal";
                if node.arguments.len() == 1 || decimal && node.arguments.len() == 3 {
                    let (span, mut value) = (node.span.clone(), node.arguments[0]);
                    let digits = node.arguments[1..].to_vec();
                    let NameOrDotted::NameExpr(callee) = node.callee else {
                        unreachable!("a named call")
                    };
                    let callee_span = ast.get(callee).span.clone();
                    let arguments = digits
                        .into_iter()
                        .map(|value| {
                            let span = crate::py::span(ast, value.raw()).clone();
                            push(
                                ast,
                                TypeArgument {
                                    span,
                                    name: None,
                                    value,
                                },
                            )
                        })
                        .collect();
                    let target = push(
                        ast,
                        TypeExpr {
                            span: callee_span,
                            name,
                            arguments,
                            nullability: Nullability::Implicit,
                        },
                    );
                    if let (_, Some(refused)) = _decimal_precision_scale_fact(ast, target) {
                        let message = format!(
                            "Invalid arguments for constructor Decimal: {}",
                            refused.message.as_str().unwrap_or_default()
                        );
                        diagnostics.push(_diagnostic(ast, "PIE-S2104", &message, span));
                        return rebuilt;
                    }
                    if decimal
                        && let Expr::LiteralExpr(literal) = value
                        && let LiteralValue::Str(text) = &ast.get(literal).value
                    {
                        match written_decimal(text) {
                            Ok((negative, number)) => {
                                value = signed_literal(ast, negative, number, literal);
                            }
                            Err(message) => {
                                // The digits after the text stay as they are.
                                let at = crate::py::location(&ast.get(literal).span);
                                let refusal = _diagnostic(ast, "PIE-S2104", &message, span);
                                diagnostics.push(match message.split_once("; write ") {
                                    Some((_, form)) => {
                                        let text = form.trim_start_matches("Decimal(");
                                        let refusal =
                                            with_suggestion(refusal, format!("write {form}"));
                                        if stands_there(ast, value) {
                                            refusal.with_fix(
                                                format!("Write {form}"),
                                                at,
                                                text.trim_end_matches(')'),
                                            )
                                        } else {
                                            refusal
                                        }
                                    }
                                    None => refusal,
                                });
                                return rebuilt;
                            }
                        }
                    }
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
                        "Invalid arguments for constructor {name}: expected {}, got {}",
                        if decimal { "1 or 3" } else { "1" },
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

/// The number that the text of `Decimal("...")` writes: a number literal, under a minus sign or
/// not.
///
/// # Errors
/// The message, with the text that `Decimal` takes where there is one.
pub(crate) fn written_decimal(text: &str) -> Result<(bool, LiteralValue), String> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, text),
    };
    let signed = negative && digits.starts_with('-');
    if !signed && let Some(value) = _number(digits, true).or_else(|| _number(digits, false)) {
        return Ok((negative, value));
    }
    let digits = i64::try_from(LITERAL_DIGITS).unwrap_or(i64::MAX);
    let meant = PyDecimal::from_literal(text.trim())
        .filter(|value| {
            let (_, written, exponent) = value.as_tuple();
            exponent.abs().saturating_add(written.len() as i64) <= digits
        })
        .map(|value| format!("; write Decimal(\"{}\")", value.format_f()));
    Err(format!(
        "Invalid argument for constructor Decimal: its text is a number such as \"0.0001\" or \"-12.50\", without an exponent or spaces, of at most {digits} digits{}",
        meant.unwrap_or_default()
    ))
}

/// The number `value` that `text` writes, under a minus sign where it is `negative`.
fn signed_literal(
    ast: &mut Ast,
    negative: bool,
    value: LiteralValue,
    text: Id<LiteralExpr>,
) -> Expr {
    let span = ast.get(text).span.clone();
    let number = push(
        ast,
        LiteralExpr {
            span: span.clone(),
            value,
        },
    );
    let places: Arc<[Span]> = ast.declared_places(text).into();
    if !places.is_empty() {
        ast.declare_literal(number.raw(), places);
    }
    let literal = Expr::LiteralExpr(number);
    if !negative {
        return literal;
    }
    Expr::UnaryExpr(push(
        ast,
        UnaryExpr {
            span,
            operator: "-".to_owned(),
            operand: literal,
        },
    ))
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
    if let Expr::IsNullExpr(_) = node.condition {
        let Expr::ConditionalExpr(inner) = node.when_true else {
            return None;
        };
        chosen = inner;
        parts = vec![node.condition, node.when_true];
    }
    let chosen_node = ast.get(chosen);
    let Expr::ComparisonExpr(comparison) = chosen_node.condition else {
        return None;
    };
    let compared = ast.get(comparison);
    parts.push(chosen_node.condition);
    // These nodes stand at the called name, with which the call begins; the text of a conditional
    // begins with a value. An argument can stand elsewhere, as the value that a pass puts in the
    // place of the name of a `let`, or of an output that the condition of a check reads.
    let called = &compared.span;
    if !_EXTREMA
        .iter()
        .any(|(_, operator)| *operator == compared.operator)
        || (&called.path, called.line, called.column)
            != (&node.span.path, node.span.line, node.span.column)
        || _within(&node.span, called)
        || !(parts.iter().map(|part| span(ast, part.raw())))
            .all(|part| _within(part, called) && _within(called, part))
    {
        return None;
    }
    let name = if compared.operator == "<" {
        "max"
    } else {
        "min"
    };
    Some((name.to_owned(), compared.left, chosen_node.when_true, parts))
}

/// py: `semantic/constructor_calls.py:204`
pub fn _within(inner: &Span, outer: &Span) -> bool {
    inner.path == outer.path
        && (outer.line, outer.column) <= (inner.line, inner.column)
        && (inner.end_line, inner.end_column) <= (outer.end_line, outer.end_column)
}

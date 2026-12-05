//! Mirror of `pietto.semantic.habit_warnings` (`src/pietto/semantic/habit_warnings.py`, 230 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

/// py: `semantic/habit_warnings.py:38`
pub const _INT_DIVISION: &str = "`/` of two Int values truncates in SQL (`7 / 2` is 3, not 3.5); write `Float(x) / y` for a fractional result";

/// py: `semantic/habit_warnings.py:42`
pub const _NULL_OPTION: &str = "A `None` option never matches: SQL tests `x == None`, which is never true; to match None too, write `x == \"a\" or x is None`";

/// py: `semantic/habit_warnings.py:46`
pub const _NULL_NOT_IN_OPTION: &str = "A `None` option makes `not in` never true: SQL tests `x != None`, which is never true; write `x != \"a\" and x is not None`";

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, Definition, Expr, FieldValue, NameOrDotted, NodeId, Script, Span,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

use crate::semantic::expressions::{_is_canonical_builtin, always_null, infer_row_expression};
use crate::semantic::inline_functions::def_body_schemas;
use crate::semantic::model::{SemanticModel, ValueType, ValueTypeKind};

/// A location as `_key` compares it: (path, line, column, end line, end column).
pub type Key = (Option<String>, i64, i64, Option<i64>, Option<i64>);

/// py: `semantic/habit_warnings.py:52` — the S4 warnings of `parsed`, in
/// source order of each walk: tables and queries as `analyzed` types them,
/// then each `def` body over its declared parameters. A `def` body is
/// reported where it is written, not at a call. PIE-S2388 names the
/// conditional count, which only a single file has.
pub fn habit_warnings(
    ast: &Ast,
    parsed: pietto_ast::ast_nodes::Id<Script>,
    analyzed: pietto_ast::ast_nodes::Id<Script>,
    model: &Arc<SemanticModel>,
    diagnostics: &[Arc<Diagnostic>],
    single_file: bool,
) -> Vec<Arc<Diagnostic>> {
    let parsed_roots: Vec<NodeId> = ast
        .get(parsed)
        .definitions
        .iter()
        .map(|item| item.raw())
        .collect();
    let defined: HashSet<&str> = ast
        .get(parsed)
        .definitions
        .iter()
        .filter_map(|item| match item {
            Definition::FunctionDef(id) => Some(ast.get(*id).name.as_str()),
            _ => None,
        })
        .collect();
    // Analysis types a def's body at each call, where nothing is written.
    let calls: HashSet<&Span> = _nodes(ast, &parsed_roots)
        .into_iter()
        .filter_map(|node| ast.cast::<pietto_ast::ast_nodes::CallExpr>(node))
        .filter(|call| {
            matches!(ast.get(*call).callee, NameOrDotted::NameExpr(callee)
                if defined.contains(ast.get(callee).name.as_str()))
        })
        .map(|call| &ast.get(call).span)
        .collect();
    let errors: HashSet<Key> = diagnostics
        .iter()
        .filter(|item| item.severity == Severity::Error)
        .map(|item| location_key(&item.location))
        .collect();
    let analyzed_roots: Vec<NodeId> = ast
        .get(analyzed)
        .definitions
        .iter()
        .map(|item| item.raw())
        .collect();
    let nodes: Vec<Expr> = _nodes(ast, &analyzed_roots)
        .into_iter()
        .filter_map(|node| Expr::of(ast, node))
        .filter(|node| {
            let span = crate::py::span(ast, node.raw());
            span.occurrence == 0 && !calls.contains(span)
        })
        .collect();
    let mut found = _warnings(
        ast,
        &nodes,
        &model.expression_value_types,
        model,
        &errors,
        single_file,
    );
    for (function, schema) in def_body_schemas(ast, parsed) {
        let body = ast.get(function).body;
        let mut types: IndexMap<Expr, Arc<ValueType>> = IndexMap::new();
        infer_row_expression(
            ast,
            body,
            &schema,
            &mut types,
            &mut Vec::new(),
            true,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            &[],
        );
        let nodes: Vec<Expr> = _nodes(ast, &[body.raw()])
            .into_iter()
            .filter_map(|node| Expr::of(ast, node))
            .collect();
        found.extend(_warnings(ast, &nodes, &types, model, &errors, single_file));
    }
    // One written expression that analysis reads twice is reported once.
    let mut unique: Vec<Arc<Diagnostic>> = Vec::new();
    for item in found {
        if !unique.iter().any(|seen| **seen == *item) {
            unique.push(item);
        }
    }
    unique
}

/// py: `semantic/habit_warnings.py:112`
pub fn _warnings(
    ast: &Ast,
    nodes: &[Expr],
    types: &IndexMap<Expr, Arc<ValueType>>,
    model: &Arc<SemanticModel>,
    errors: &HashSet<Key>,
    single_file: bool,
) -> Vec<Arc<Diagnostic>> {
    let mut found = Vec::new();
    // A window call counts within its frame, where no generator is written.
    let mut windowed: HashSet<NodeId> = HashSet::new();
    for node in nodes {
        let span = crate::py::span(ast, node.raw());
        match *node {
            Expr::WindowExpr(id) => {
                windowed.insert(ast.get(id).call.raw());
            }
            Expr::BinaryExpr(id)
                if ast.get(id).operator == "/"
                    && [ast.get(id).left, ast.get(id).right]
                        .into_iter()
                        .all(|operand| {
                            !always_null(ast, operand, None)
                                && _is_int(ast, types.get(&operand), model)
                        }) =>
            {
                found.push(_warning("PIE-S2106", _INT_DIVISION, span));
            }
            Expr::MembershipExpr(id) => {
                let membership = ast.get(id);
                if !_is_null(ast, membership.value)
                    && membership
                        .options
                        .iter()
                        .any(|option| _is_null(ast, *option))
                    && !membership
                        .options
                        .iter()
                        .all(|option| _is_null(ast, *option))
                    && !errors.contains(&span_key(span))
                {
                    let message = if membership.negated {
                        _NULL_NOT_IN_OPTION
                    } else {
                        _NULL_OPTION
                    };
                    found.push(_warning("PIE-S2107", message, span));
                }
            }
            Expr::CallExpr(id) if single_file && !windowed.contains(&id.raw()) => {
                let call = ast.get(id);
                if let NameOrDotted::NameExpr(callee) = call.callee
                    && ast.get(callee).name == "count"
                    && let [argument] = call.arguments[..]
                    && let Some(field) = match argument {
                        Expr::NameExpr(name) => Some(NameOrDotted::NameExpr(name)),
                        Expr::DottedNameExpr(name) => Some(NameOrDotted::DottedNameExpr(name)),
                        _ => None,
                    }
                    && _is_bool(ast, types.get(&argument), model)
                    && !errors.contains(&span_key(span))
                {
                    found.push(_warning("PIE-S2388", &_count_bool(ast, field), span));
                }
            }
            _ => {}
        }
    }
    found
}

/// py: `semantic/habit_warnings.py:157`
pub fn _count_bool(ast: &Ast, field: NameOrDotted) -> String {
    let written = match field {
        NameOrDotted::NameExpr(id) => ast.get(id).name.clone(),
        NameOrDotted::DottedNameExpr(id) => ast.get(id).parts.join("."),
    };
    let name = written.rsplit('.').next().unwrap_or_default();
    format!(
        "`count({written})` counts every row whose {name} is not None, False included; to count \
         the rows where it is True, write `sum(1 for o in group if o.{name})`"
    )
}

fn known_builtin(
    ast: &Ast,
    value_type: Option<&Arc<ValueType>>,
    model: &SemanticModel,
    name: &str,
) -> bool {
    value_type.is_some_and(|value_type| {
        value_type.kind == ValueTypeKind::Known
            && _is_canonical_builtin(ast, value_type, name, Some(&model.type_expansions))
    })
}

/// py: `semantic/habit_warnings.py:167`
pub fn _is_bool(
    ast: &Ast,
    value_type: Option<&Arc<ValueType>>,
    model: &Arc<SemanticModel>,
) -> bool {
    known_builtin(ast, value_type, model, "Bool")
}

/// py: `semantic/habit_warnings.py:175`
pub fn _is_int(ast: &Ast, value_type: Option<&Arc<ValueType>>, model: &Arc<SemanticModel>) -> bool {
    known_builtin(ast, value_type, model, "Int")
}

/// py: `semantic/habit_warnings.py:183`
pub fn _is_null(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::LiteralExpr(id)
        if matches!(ast.get(id).value, pietto_ast::ast_nodes::LiteralValue::None))
}

/// py: `semantic/habit_warnings.py:187` — every AST node at or below the
/// roots, parents before children (a call's callee too).
pub fn _nodes(ast: &Ast, roots: &[NodeId]) -> Vec<NodeId> {
    let mut found = Vec::new();
    let mut pending: Vec<FieldValue> = roots
        .iter()
        .rev()
        .map(|raw| FieldValue::Node(*raw))
        .collect();
    while let Some(value) = pending.pop() {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Tuple(items) => pending.extend(items.into_iter().rev()),
            FieldValue::Node(raw) => {
                found.push(raw);
                pending.extend(ast.fields(raw).into_iter().map(|(_, value)| value).rev());
            }
        }
    }
    found
}

fn location_key(location: &SourceLocation) -> Key {
    (
        location.path.clone(),
        location.line,
        location.column,
        location.end_line,
        location.end_column,
    )
}

fn span_key(span: &Span) -> Key {
    (
        span.path.as_deref().map(str::to_owned),
        i64::from(span.line),
        i64::from(span.column),
        Some(i64::from(span.end_line)),
        Some(i64::from(span.end_column)),
    )
}

/// py: `semantic/habit_warnings.py:208` — a location or span as
/// (path, line, column, end line, end column).
pub fn _key(location: &crate::py::SourceLocationOrSpan) -> Key {
    match location {
        crate::py::SourceLocationOrSpan::SourceLocation(location) => location_key(location),
        crate::py::SourceLocationOrSpan::Span(span) => span_key(span),
    }
}

/// py: `semantic/habit_warnings.py:218`
pub fn _warning(code: &str, message: &str, span: &Span) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        span,
        code,
        Severity::Warning,
        message,
        None,
    ))
}

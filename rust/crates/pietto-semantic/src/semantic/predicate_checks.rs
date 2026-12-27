//! Mirror of `pietto.semantic.predicate_checks` (`src/pietto/semantic/predicate_checks.py`, 59 lines; Pietto 191f0eed).
#![allow(clippy::too_many_arguments)] // Python keyword arguments kept (RS-6)
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Expr};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::_builtin_shadows::ShadowScope;
use crate::semantic::expressions::{
    _canonical_value_type, NameExprs, TypeExpansions, TypeMap, as_written, condition_value_type,
    condition_way, is_unknown_number, with_way,
};
use crate::semantic::model::{RowSchema, ValueTypeKind};

/// py: `semantic/predicate_checks.py:17` — a diagnostic when a predicate has a known non-Bool
/// type, or, where no error explains its unknown type (`explained`), when it is a built-in
/// call whose signature fixes a type that is not Bool (`condition_value_type`), also as the
/// value of a `let:` name of `lets`, or a number of unknown type (`is_unknown_number`).
/// Under the open `_builtin_shadows` scope.
#[must_use]
pub fn _check_bool_expression(
    ast: &Ast,
    expression: Expr,
    context: &str,
    expression_value_types: &TypeMap,
    type_expansions: Option<&TypeExpansions>,
    explained: bool,
    row_schema: Option<&RowSchema>,
    lets: Option<&NameExprs>,
) -> Option<Arc<Diagnostic>> {
    _check_bool_expression_in(
        ast,
        &ShadowScope::current(),
        expression,
        context,
        expression_value_types,
        type_expansions,
        explained,
        row_schema,
        lets,
    )
}

/// py: `semantic/predicate_checks.py:17` inside the `_builtin_shadows` scope `shadows`.
#[must_use]
pub fn _check_bool_expression_in(
    ast: &Ast,
    shadows: &ShadowScope,
    expression: Expr,
    context: &str,
    expression_value_types: &TypeMap,
    type_expansions: Option<&TypeExpansions>,
    explained: bool,
    row_schema: Option<&RowSchema>,
    lets: Option<&NameExprs>,
) -> Option<Arc<Diagnostic>> {
    let mut value_type = expression_value_types.get(&expression)?.clone();
    if !explained {
        value_type = condition_value_type(ast, shadows, expression, &value_type, row_schema, lets);
    }
    if value_type.kind == ValueTypeKind::Unknown {
        if explained || !is_unknown_number(Some(&value_type)) {
            return None;
        }
    } else if _canonical_value_type(ast, &value_type, type_expansions, false)
        .resolved_type
        .name
        == "Bool"
    {
        return None;
    }
    // An expanded `let` has the type of its value, but each predicate has its own source span.
    let expression = as_written(ast, expression);
    let refusal = Arc::new(crate::py::diagnostic(
        crate::py::span(ast, expression.raw()),
        "PIE-S2202",
        Severity::Error,
        format!("Expected Bool expression in {context}"),
        None,
    ));
    let way = condition_way(ast, expression, &value_type, type_expansions);
    Some(with_way(refusal, way))
}

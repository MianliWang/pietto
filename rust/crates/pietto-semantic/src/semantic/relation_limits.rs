//! Mirror of `pietto.semantic.relation_limits` (`src/pietto/semantic/relation_limits.py`, 48 lines; Pietto 191f0eed).

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Expr, Id, LiteralValue, Script};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

/// py: `semantic/relation_limits.py:8`
pub const MAX_RELATION_LIMIT: i64 = 9223372036854775807;

/// py: `semantic/relation_limits.py:9`
pub const _INVALID_LIMIT_MESSAGE: &str =
    "Limit must be a static integer from 0 to 9223372036854775807";

/// py: `semantic/relation_limits.py:12` — validate limit operands without
/// invoking general expression resolution.
pub fn check_relation_limits(ast: &Ast, script: Id<Script>) -> Vec<Arc<Diagnostic>> {
    let mut diagnostics = Vec::new();
    for definition in &ast.get(script).definitions {
        let clause = match *definition {
            Definition::TableDef(id) => ast.get(id).limit_clause,
            Definition::QueryDef(id) => ast.get(id).limit_clause,
            _ => continue,
        };
        let Some(clause) = clause else { continue };
        let expression = ast.get(clause).expression;
        if _is_valid_limit(ast, expression) {
            continue;
        }
        let span = ast
            .node(expression.raw())
            .span()
            .expect("an expression is a Node");
        diagnostics.push(Arc::new(Diagnostic::new(
            "PIE-S2307",
            Severity::Error,
            _INVALID_LIMIT_MESSAGE,
            Arc::new(SourceLocation::new(
                span.path.as_deref().map(str::to_owned),
                span.line.into(),
                span.column.into(),
                Some(span.end_line.into()),
                Some(span.end_column.into()),
            )),
            None,
        )));
    }
    diagnostics
}

/// py: `semantic/relation_limits.py:40`
pub fn _is_valid_limit(ast: &Ast, expression: Expr) -> bool {
    match expression {
        Expr::LiteralExpr(id) => match &ast.get(id).value {
            LiteralValue::Int(value) => valid_resolved_limit(Some(value)),
            _ => false,
        },
        _ => false,
    }
}

/// py: `semantic/relation_limits.py:46` — the shared static numeric law; this
/// does not make LIMIT a binding slot.
///
/// The caller passes `Some(n)` exactly when `type(value) is int` (a `bool`
/// or any other value passes `None`).
pub fn valid_resolved_limit(value: Option<&pyvalue::PyInt>) -> bool {
    // 0 <= value <= MAX_RELATION_LIMIT, which is i64::MAX.
    value.is_some_and(|value| {
        value
            .decimal_unlimited()
            .parse::<i64>()
            .is_ok_and(|value| value >= 0)
    })
}

//! Mirror of `pietto.semantic.window_order_analysis` (`src/pietto/semantic/window_order_analysis.py`, 86 lines; Pietto 191f0eed).
#![allow(clippy::too_many_arguments)] // Python signatures kept (RS-6)

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Expr, Id, OrderItem};
use pietto_diag::errors::Diagnostic;
use pyvalue::PyError;

use crate::semantic::capability_facts::value_error;
use crate::semantic::expressions::infer_row_expression;
use crate::semantic::model::{RowSchema, TypeKind, ValueType, ValueTypeKind};
use crate::semantic::window_semantics::{WindowOrderFieldBinding, type_error};

/// py: `semantic/window_order_analysis.py:21`: resolve all direct order fields before
/// validating their directions. `Err` is what Python raises on a malformed call.
// `value_types` and `diagnostics` are Python's dict and list out-parameters: `infer_row_expression`
// fills them once sem1 lands its body (its skeleton still borrows them shared).
#[allow(clippy::ptr_arg)]
pub fn bind_window_order_fields(
    ast: &Ast,
    order_items: &[Id<OrderItem>],
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    bare_value_types: Option<&IndexMap<String, Arc<ValueType>>>,
    allow_qualified_fields: bool,
) -> Result<Option<Vec<Arc<WindowOrderFieldBinding>>>, PyError> {
    if order_items.is_empty() {
        return Err(value_error("order_items must be nonempty"));
    }
    if order_items.iter().any(|item| {
        !matches!(
            ast.get(*item).expression,
            Expr::NameExpr(_) | Expr::DottedNameExpr(_)
        )
    }) {
        return Err(type_error(
            "order item expressions must be exact NameExpr or DottedNameExpr",
        ));
    }

    let mut resolved = Vec::new();
    for &item in order_items {
        let value_type = infer_row_expression(
            ast,
            ast.get(item).expression,
            input_schema,
            value_types,
            diagnostics,
            true,
            Some(if allow_qualified_fields {
                field_qualifier
            } else {
                ""
            }),
            bare_value_types,
            None,
            None,
            None,
            None,
            None,
            &[],
        );
        if value_type.kind == ValueTypeKind::Unknown
            || value_type.resolved_type.kind == TypeKind::Unknown
        {
            return Ok(None);
        }
        resolved.push((item, value_type));
    }

    if resolved.iter().any(|(item, _)| {
        !matches!(
            ast.get(*item).direction.as_deref(),
            None | Some("asc" | "desc")
        )
    }) {
        return Ok(None);
    }

    resolved
        .into_iter()
        .map(|(order_item, value_type)| {
            let effective_direction = ast
                .get(order_item)
                .direction
                .clone()
                .unwrap_or_else(|| "asc".to_owned());
            let binding = WindowOrderFieldBinding {
                order_item,
                value_type,
                effective_direction,
            };
            binding.__post_init__(ast)?;
            Ok(Arc::new(binding))
        })
        .collect::<Result<_, _>>()
        .map(Some)
}

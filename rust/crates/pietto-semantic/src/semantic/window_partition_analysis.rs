//! Mirror of `pietto.semantic.window_partition_analysis` (`src/pietto/semantic/window_partition_analysis.py`, 68 lines; Pietto 191f0eed).
#![allow(clippy::too_many_arguments)] // Python signatures kept (RS-6)

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Expr};
use pietto_diag::errors::Diagnostic;
use pyvalue::PyError;

use crate::py::NameExprOrDottedNameExpr;
use crate::semantic::expressions::infer_row_expression;
use crate::semantic::model::{RowSchema, TypeKind, ValueType, ValueTypeKind};
use crate::semantic::window_semantics::WindowPartitionFieldBinding;

/// py: `semantic/window_partition_analysis.py:16`: resolve direct partition fields once each and
/// preserve source order. `Err` is what the binding's own validation raises.
// `value_types` and `diagnostics` are Python's dict and list out-parameters: `infer_row_expression`
// fills them once sem1 lands its body (its skeleton still borrows them shared).
#[allow(clippy::ptr_arg)]
pub fn bind_window_partition_fields(
    ast: &Ast,
    partition_expressions: &[NameExprOrDottedNameExpr],
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    bare_value_types: Option<&IndexMap<String, Arc<ValueType>>>,
    allow_qualified_fields: bool,
) -> Result<Option<Vec<Arc<WindowPartitionFieldBinding>>>, PyError> {
    let mut bindings = Vec::new();
    for expression in partition_expressions {
        let value_type = infer_row_expression(
            ast,
            match *expression {
                NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
                NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
            },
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
        let binding = WindowPartitionFieldBinding {
            expression: expression.clone(),
            value_type,
        };
        binding.__post_init__(ast)?;
        bindings.push(Arc::new(binding));
    }
    Ok(Some(bindings))
}

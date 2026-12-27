//! Mirror of `pietto.semantic.sources` (`src/pietto/semantic/sources.py`, 130 lines; Pietto 191f0eed).
#![allow(clippy::type_complexity)] // Python signatures kept (RS-6)

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, Id, Script, SourceDef, TypeExpr};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::semantic::catalog::BUILTIN_TYPE_NAMES;
use crate::semantic::model::{CheckMode, EffectiveNullability, ResolvedType, RowField, RowSchema};
use crate::semantic::shapes::span_location;
use crate::semantic::source_connectors::is_set;

/// py: `semantic/sources.py:19`: resolve source shape bindings and build source row schemas.
pub fn check_sources(
    ast: &Ast,
    script: Id<Script>,
    mode: CheckMode,
    type_symbols: &IndexMap<String, Definition>,
    type_resolutions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
    type_nullability: &IndexMap<Id<TypeExpr>, EffectiveNullability>,
) -> (
    IndexMap<Id<SourceDef>, Arc<RowSchema>>,
    Vec<Arc<Diagnostic>>,
) {
    let mut schemas = IndexMap::new();
    let mut diagnostics = Vec::new();
    for definition in &ast.get(script).definitions {
        let Definition::SourceDef(source) = definition else {
            continue;
        };
        let (schema, diagnostic) = _check_source(
            ast,
            *source,
            mode,
            type_symbols,
            type_resolutions,
            type_nullability,
        );
        schemas.insert(*source, schema);
        diagnostics.extend(diagnostic);
    }
    (schemas, diagnostics)
}

/// py: `semantic/sources.py:50`: check one source without inspecting its connector expression.
pub fn _check_source(
    ast: &Ast,
    source: Id<SourceDef>,
    mode: CheckMode,
    type_symbols: &IndexMap<String, Definition>,
    type_resolutions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
    type_nullability: &IndexMap<Id<TypeExpr>, EffectiveNullability>,
) -> (Arc<RowSchema>, Option<Arc<Diagnostic>>) {
    if is_set(ast, source) {
        // Its rows follow from those of its operands.
        return (_unknown_schema(), None);
    }
    let Some(shape_name) = &ast.get(source).shape_name else {
        return (
            _unknown_schema(),
            _untyped_source_diagnostic(ast, source, mode),
        );
    };
    let definition = type_symbols.get(shape_name);
    if let Some(Definition::ShapeDef(shape)) = definition {
        let mut fields: IndexMap<String, Arc<RowField>> = IndexMap::new();
        for field_id in ast.get(*shape).fields() {
            let field = ast.get(field_id);
            if fields.contains_key(&field.name) {
                continue;
            }
            fields.insert(
                field.name.clone(),
                Arc::new(RowField {
                    name: field.name.clone(),
                    resolved_type: type_resolutions[&field.type_expr].clone(),
                    nullability: type_nullability[&field.type_expr],
                    definition: Some(field_id),
                    elements: None,
                    digits: crate::semantic::analyzer::declared_digits(
                        ast,
                        field.type_expr,
                        type_resolutions,
                    ),
                }),
            );
        }
        return (
            Arc::new(RowSchema {
                fields,
                is_unknown: false,
                joined: false,
            }),
            None,
        );
    }
    let message = if definition.is_none() && !BUILTIN_TYPE_NAMES.contains(&shape_name.as_str()) {
        format!("Unknown source shape: {shape_name}")
    } else {
        format!("Source shape must refer to a shape: {shape_name}")
    };
    (
        _unknown_schema(),
        Some(_source_diagnostic(ast, source, Severity::Error, &message)),
    )
}

/// py: `semantic/sources.py:88`: an immutable unknown row schema.
pub fn _unknown_schema() -> Arc<RowSchema> {
    Arc::new(RowSchema {
        fields: IndexMap::new(),
        is_unknown: true,
        joined: false,
    })
}

/// py: `semantic/sources.py:94`: the mode-sensitive policy for sources without a shape.
pub fn _untyped_source_diagnostic(
    ast: &Ast,
    source: Id<SourceDef>,
    mode: CheckMode,
) -> Option<Arc<Diagnostic>> {
    if mode == CheckMode::Loose {
        return None;
    }
    let severity = if mode == CheckMode::Checked {
        Severity::Warning
    } else {
        Severity::Error
    };
    let message = format!(
        "Source {} has no bound shape; row schema is unknown",
        ast.get(source).name
    );
    Some(_source_diagnostic(ast, source, severity, &message))
}

/// py: `semantic/sources.py:110`: a source diagnostic at the complete definition span.
pub fn _source_diagnostic(
    ast: &Ast,
    source: Id<SourceDef>,
    severity: Severity,
    message: &str,
) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        "PIE-S2303",
        severity,
        message,
        span_location(ast, source.raw()),
        None,
    ))
}

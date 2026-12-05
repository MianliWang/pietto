//! Mirror of `pietto.semantic.shapes` (`src/pietto/semantic/shapes.py`, 151 lines; Pietto 191f0eed).

use std::collections::BTreeSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, Definition, Expr, Id, NodeId, Script, ShapeDef, ShapeItem, TypeExpr,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

use crate::semantic::model::{ResolvedType, TypeKind, ValueType, ValueTypeKind};

/// py: `semantic/shapes.py:20`: check local item names and unique/index field targets.
pub fn check_shape_structures(ast: &Ast, script: Id<Script>) -> Vec<Arc<Diagnostic>> {
    let mut diagnostics = Vec::new();
    for definition in &ast.get(script).definitions {
        if let Definition::ShapeDef(shape) = definition {
            diagnostics.extend(_check_shape(ast, *shape));
        }
    }
    diagnostics
}

/// py: `semantic/shapes.py:30`: validate known field derive types against canonical field types.
pub fn check_field_derives(
    ast: &Ast,
    script: Id<Script>,
    type_expansions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
    expression_value_types: &IndexMap<Expr, Arc<ValueType>>,
) -> Vec<Arc<Diagnostic>> {
    let mut diagnostics = Vec::new();
    for definition in &ast.get(script).definitions {
        let Definition::ShapeDef(shape) = definition else {
            continue;
        };
        for field in ast.get(*shape).fields() {
            let field = ast.get(field);
            let Some(expression) = field.derive_expression else {
                continue;
            };
            let value_type = expression_value_types.get(&expression);
            let expected_type = &type_expansions[&field.type_expr];
            let Some(value_type) = value_type else {
                continue;
            };
            if value_type.kind == ValueTypeKind::Unknown || expected_type.kind == TypeKind::Unknown
            {
                continue;
            }
            if *value_type.resolved_type != **expected_type {
                diagnostics.push(_diagnostic(
                    ast,
                    expression.raw(),
                    "PIE-S2402",
                    &format!(
                        "Field derive body type does not match field type: {}",
                        field.name
                    ),
                ));
            }
        }
    }
    diagnostics
}

/// py: `semantic/shapes.py:68`: check one shape while preserving its source item order.
pub fn _check_shape(ast: &Ast, shape: Id<ShapeDef>) -> Vec<Arc<Diagnostic>> {
    let node = ast.get(shape);
    let mut diagnostics = Vec::new();
    let field_names: BTreeSet<String> = node
        .fields()
        .into_iter()
        .map(|field| ast.get(field).name.clone())
        .collect();
    let mut seen_item_names: BTreeSet<&str> = BTreeSet::new();
    for item in &node.items {
        let name = item_name(ast, *item);
        if !seen_item_names.insert(name) {
            diagnostics.push(_diagnostic(
                ast,
                item.raw(),
                "PIE-S2501",
                &format!("Duplicate shape item name in shape {}: {name}", node.name),
            ));
        }
        if matches!(item, ShapeItem::UniqueDef(_) | ShapeItem::IndexDef(_)) {
            diagnostics.extend(_check_targets(ast, shape, *item, &field_names));
        }
    }
    diagnostics
}

fn item_name(ast: &Ast, item: ShapeItem) -> &str {
    match item {
        ShapeItem::FieldDef(id) => &ast.get(id).name,
        ShapeItem::CheckDef(id) => &ast.get(id).name,
        ShapeItem::UniqueDef(id) => &ast.get(id).name,
        ShapeItem::IndexDef(id) => &ast.get(id).name,
    }
}

/// py: `semantic/shapes.py:95`: target existence and repetition for one unique or index item
/// (`item` is a `UniqueDef` or an `IndexDef`).
pub fn _check_targets(
    ast: &Ast,
    shape: Id<ShapeDef>,
    item: ShapeItem,
    field_names: &BTreeSet<String>,
) -> Vec<Arc<Diagnostic>> {
    let (item_kind, name, targets) = match item {
        ShapeItem::UniqueDef(id) => ("unique", &ast.get(id).name, &ast.get(id).field_names),
        ShapeItem::IndexDef(id) => ("index", &ast.get(id).name, &ast.get(id).field_names),
        _ => return Vec::new(),
    };
    let shape_name = &ast.get(shape).name;
    let mut diagnostics = Vec::new();
    let mut seen_targets: BTreeSet<&str> = BTreeSet::new();
    // Target names have no individual AST spans, so diagnostics use the item's span.
    for field_name in targets {
        if !field_names.contains(field_name) {
            diagnostics.push(_diagnostic(
                ast,
                item.raw(),
                "PIE-S2502",
                &format!("Unknown target field in shape {shape_name}: {field_name}"),
            ));
        }
        if !seen_targets.insert(field_name) {
            diagnostics.push(_diagnostic(
                ast,
                item.raw(),
                "PIE-S2503",
                &format!("Duplicate target field in {item_kind} {name}: {field_name}"),
            ));
        }
    }
    diagnostics
}

/// py: `semantic/shapes.py:136`: an error diagnostic at a complete AST node span.
pub fn _diagnostic(ast: &Ast, node: NodeId, code: &str, message: &str) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        span_location(ast, node),
        None,
    ))
}

/// `SourceLocation(path=span.path, line=..., column=..., end_line=..., end_column=...)`.
pub(crate) fn span_location(ast: &Ast, node: NodeId) -> Arc<SourceLocation> {
    let span = ast.node(node).span().expect("a Node has a span");
    Arc::new(SourceLocation::new(
        span.path.as_deref().map(str::to_owned),
        i64::from(span.line),
        i64::from(span.column),
        Some(i64::from(span.end_line)),
        Some(i64::from(span.end_column)),
    ))
}

//! Mirror of `pietto.semantic.callables` (`src/pietto/semantic/callables.py`, 147 lines; Pietto 191f0eed).

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, ConstraintDef, Definition, DeriveDef, Expr, Id, NodeId, Script, TypeExpr,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

use crate::semantic::model::{ResolvedType, TypeKind, ValueType, ValueTypeKind};

/// py: `semantic/callables.py:18`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CallableDefinition {
    ConstraintDef(Id<ConstraintDef>),
    DeriveDef(Id<DeriveDef>),
}

fn callable(definition: &Definition) -> Option<CallableDefinition> {
    match *definition {
        Definition::ConstraintDef(id) => Some(CallableDefinition::ConstraintDef(id)),
        Definition::DeriveDef(id) => Some(CallableDefinition::DeriveDef(id)),
        _ => None,
    }
}

/// py: `semantic/callables.py:21` — validate callable parameters and declared
/// constraint return types.
pub fn check_callable_signatures(
    ast: &Ast,
    script: Id<Script>,
    type_expansions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
) -> Vec<Arc<Diagnostic>> {
    let mut diagnostics = Vec::new();
    for definition in &ast.get(script).definitions {
        let Some(definition) = callable(definition) else {
            continue;
        };
        diagnostics.extend(_duplicate_parameter_diagnostics(ast, &definition));
        if let CallableDefinition::ConstraintDef(id) = definition {
            let resolved = &type_expansions[&ast.get(id).return_type];
            diagnostics.extend(_constraint_return_diagnostic(ast, id, resolved));
        }
    }
    diagnostics
}

/// py: `semantic/callables.py:42` — validate known callable body types
/// against canonical return types.
pub fn check_callable_bodies(
    ast: &Ast,
    script: Id<Script>,
    type_expansions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
    expression_value_types: &IndexMap<Expr, Arc<ValueType>>,
) -> Vec<Arc<Diagnostic>> {
    let mut diagnostics = Vec::new();
    for definition in &ast.get(script).definitions {
        let Some(definition) = callable(definition) else {
            continue;
        };
        let (name, body, return_type) = match definition {
            CallableDefinition::ConstraintDef(id) => {
                let node = ast.get(id);
                (&node.name, node.body, node.return_type)
            }
            CallableDefinition::DeriveDef(id) => {
                let node = ast.get(id);
                (&node.name, node.body, node.return_type)
            }
        };
        let Some(value_type) = expression_value_types.get(&body) else {
            continue;
        };
        if value_type.kind == ValueTypeKind::Unknown {
            continue;
        }

        let (matches, message) = match definition {
            CallableDefinition::ConstraintDef(_) => (
                value_type.resolved_type.kind == TypeKind::Builtin
                    && value_type.resolved_type.name == "Bool",
                format!("Constraint {name} body type does not match declared Bool return type"),
            ),
            CallableDefinition::DeriveDef(_) => {
                let expected_type = &type_expansions[&return_type];
                if expected_type.kind == TypeKind::Unknown {
                    continue;
                }
                (
                    *value_type.resolved_type == **expected_type,
                    format!("Derive {name} body type does not match declared return type"),
                )
            }
        };

        if !matches {
            diagnostics.push(_diagnostic(ast, body.raw(), "PIE-S2402", &message));
        }
    }
    diagnostics
}

/// py: `semantic/callables.py:88` — report each later repeated parameter in
/// source order.
pub fn _duplicate_parameter_diagnostics(
    ast: &Ast,
    definition: &CallableDefinition,
) -> Vec<Arc<Diagnostic>> {
    let (callable_kind, name, parameters) = match *definition {
        CallableDefinition::ConstraintDef(id) => {
            let node = ast.get(id);
            ("constraint", &node.name, &node.parameters)
        }
        CallableDefinition::DeriveDef(id) => {
            let node = ast.get(id);
            ("derive", &node.name, &node.parameters)
        }
    };
    let mut diagnostics = Vec::new();
    let mut seen_names: HashSet<&str> = HashSet::new();
    for parameter in parameters {
        let parameter_name = ast.get(*parameter).name.as_str();
        if !seen_names.insert(parameter_name) {
            diagnostics.push(_diagnostic(
                ast,
                parameter.raw(),
                "PIE-S2001",
                &format!("Duplicate parameter name in {callable_kind} {name}: {parameter_name}"),
            ));
        }
    }
    diagnostics
}

/// py: `semantic/callables.py:115` — require a canonically resolved built-in
/// Bool constraint return type.
pub fn _constraint_return_diagnostic(
    ast: &Ast,
    definition: Id<ConstraintDef>,
    resolved_type: &Arc<ResolvedType>,
) -> Option<Arc<Diagnostic>> {
    if resolved_type.kind == TypeKind::Unknown
        || (resolved_type.kind == TypeKind::Builtin && resolved_type.name == "Bool")
    {
        return None;
    }
    let node = ast.get(definition);
    Some(_diagnostic(
        ast,
        node.return_type.raw(),
        "PIE-S2401",
        &format!("Constraint {} must return Bool", node.name),
    ))
}

/// py: `semantic/callables.py:132` — an error diagnostic from one complete
/// AST node span.
pub fn _diagnostic(ast: &Ast, node: NodeId, code: &str, message: &str) -> Arc<Diagnostic> {
    let span = ast.node(node).span().expect("a Node has a span");
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        Arc::new(SourceLocation::new(
            span.path.as_deref().map(str::to_owned),
            span.line.into(),
            span.column.into(),
            Some(span.end_line.into()),
            Some(span.end_column.into()),
        )),
        None,
    ))
}

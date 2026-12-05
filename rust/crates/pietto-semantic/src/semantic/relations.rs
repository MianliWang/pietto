//! Mirror of `pietto.semantic.relations` (`src/pietto/semantic/relations.py`, 135 lines; Pietto 191f0eed).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, Definition, FromClause, Id, JoinClause, NodeId, Script, SetRelationDef,
};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::_flat_relational_admission::{
    _EXPLICIT_MODULES, _known_definition, availability_diagnostic,
};
use crate::py::RelationDefinitionOrDiagnostic;

/// py: `semantic/relations.py:27`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RelationDefinition {
    SourceDef(Id<pietto_ast::ast_nodes::SourceDef>),
    TableDef(Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(Id<pietto_ast::ast_nodes::QueryDef>),
}

impl RelationDefinition {
    /// `isinstance(definition, _ENDPOINT_RELATIONS)` (py: line 28): the relation a definition is, if any.
    pub fn of(definition: Definition) -> Option<Self> {
        match definition {
            Definition::SourceDef(id) => Some(Self::SourceDef(id)),
            Definition::TableDef(id) => Some(Self::TableDef(id)),
            Definition::QueryDef(id) => Some(Self::QueryDef(id)),
            _ => None,
        }
    }

    /// The node's identity.
    pub fn raw(self) -> NodeId {
        match self {
            Self::SourceDef(id) => id.raw(),
            Self::TableDef(id) => id.raw(),
            Self::QueryDef(id) => id.raw(),
        }
    }
}

/// py: `semantic/relations.py:30` — a SEMI or ANTI JOIN binding is visible only to its own `on`.
pub const _HIDING_KINDS: &[AuthoredJoinKind] = &[AuthoredJoinKind::Semi, AuthoredJoinKind::Anti];

/// py: `semantic/relations.py:48` — resolve table and query from clauses against collected relations.
pub fn resolve_relation_inputs(
    ast: &Ast,
    script: Id<Script>,
    relation_symbols: &IndexMap<String, Definition>,
) -> (
    IndexMap<Id<FromClause>, RelationDefinition>,
    Vec<Arc<Diagnostic>>,
) {
    let mut resolutions = IndexMap::new();
    let mut diagnostics = Vec::new();
    for &definition in &ast.get(script).definitions {
        // syntax_diagnostics reports the one availability diagnostic of an unknown definition.
        let from_clause = match definition {
            Definition::TableDef(id) => ast.get(id).from_clause,
            Definition::QueryDef(id) => ast.get(id).from_clause,
            _ => continue,
        };
        debug_assert!(_known_definition(definition));
        let target = relation_symbols
            .get(&ast.get(from_clause).source_name)
            .copied();
        if let Some(relation) = target.and_then(RelationDefinition::of) {
            resolutions.insert(from_clause, relation);
        } else if let Some(Definition::SetRelationDef(set)) = target {
            diagnostics.push(_set_operation_input_diagnostic(ast, from_clause.raw(), set));
        } else {
            diagnostics.push(_unknown_relation_diagnostic(ast, from_clause));
        }
    }
    (resolutions, diagnostics)
}

/// py: `semantic/relations.py:76` — the relation a JOIN reads, or why it reads none, at the JOIN.
pub fn join_target(
    ast: &Ast,
    clause: Id<JoinClause>,
    relation_symbols: &IndexMap<String, Definition>,
) -> RelationDefinitionOrDiagnostic {
    let name = &ast.get(clause).target_relation_name;
    let target = relation_symbols.get(name).copied();
    if let Some(relation) = target.and_then(RelationDefinition::of) {
        return RelationDefinitionOrDiagnostic::RelationDefinition(relation);
    }
    if let Some(Definition::SetRelationDef(set)) = target {
        return RelationDefinitionOrDiagnostic::Diagnostic(_set_operation_input_diagnostic(
            ast,
            clause.raw(),
            set,
        ));
    }
    RelationDefinitionOrDiagnostic::Diagnostic(_join_diagnostic(
        ast,
        clause.raw(),
        "PIE-S2301",
        &format!("Unknown relation: {name}"),
    ))
}

/// py: `semantic/relations.py:96`
pub fn _set_operation_input_diagnostic(
    ast: &Ast,
    node: NodeId,
    target: Id<SetRelationDef>,
) -> Arc<Diagnostic> {
    availability_diagnostic(
        crate::py::span(ast, node),
        &format!(
            "Set-operation inputs are available only when {_EXPLICIT_MODULES} completes them: {}",
            ast.get(target).name
        ),
    )
}

/// py: `semantic/relations.py:104`
pub fn _join_diagnostic(ast: &Ast, node: NodeId, code: &str, message: &str) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        crate::py::span(ast, node),
        code,
        Severity::Error,
        message,
        None,
    ))
}

/// py: `semantic/relations.py:120` — an unresolved relation at the complete from-clause span.
pub fn _unknown_relation_diagnostic(ast: &Ast, from_clause: Id<FromClause>) -> Arc<Diagnostic> {
    let node = ast.get(from_clause);
    Arc::new(crate::py::diagnostic(
        &node.span,
        "PIE-S2301",
        Severity::Error,
        format!("Unknown relation: {}", node.source_name),
        None,
    ))
}

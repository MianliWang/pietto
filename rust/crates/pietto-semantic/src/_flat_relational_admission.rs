//! Mirror of `pietto._flat_relational_admission` (`src/pietto/_flat_relational_admission.py`, 180 lines; Pietto 191f0eed).

use std::sync::Arc;

use indexmap::IndexSet;
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, Definition, Expr, Id, JoinClause, NameOrDotted, Script, Span,
};
use pietto_ast::syntax_admission::source_order;
use pietto_diag::errors::{Diagnostic, Severity};

use crate::py::{JoinClauseOrAnyExprOrCallExpr, SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef};
use crate::semantic::group_by::_resolve_input_field;
use crate::semantic::model::{SemanticModel, TypeKind};
use crate::semantic::source_connectors::{
    _MYSQL_TABLE, _POSTGRES_TABLE, _SQLITE_TABLE, _callee_name,
};

/// py: `_flat_relational_admission.py:27`
pub const _EXPLICIT_MODULES: &str = "an EXPLICIT_MODULES project (schema version 2)";

/// py: `_flat_relational_admission.py:29` (`_KNOWN_DEFINITIONS`): every `Definition` class but `BlockRelationDef` and `FunctionDef`.
pub fn _known_definition(definition: Definition) -> bool {
    !matches!(
        definition,
        Definition::BlockRelationDef(_) | Definition::FunctionDef(_)
    )
}

/// py: `_flat_relational_admission.py:44`
pub fn unsupported_join(ast: &Ast, clause: Id<JoinClause>) -> bool {
    let clause = ast.get(clause);
    clause.on_clause.is_some()
        || !matches!(
            clause.kind,
            AuthoredJoinKind::Inner | AuthoredJoinKind::Left
        )
}

/// py: `_flat_relational_admission.py:51` — PIE-S2334 at `span`.
pub fn availability_diagnostic(span: &Span, message: impl Into<pyvalue::PyStr>) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        span,
        "PIE-S2334",
        Severity::Error,
        message,
        None,
    ))
}

fn simple_callee(ast: &Ast, call: Id<pietto_ast::ast_nodes::CallExpr>) -> Option<&str> {
    match ast.get(call).callee {
        NameOrDotted::NameExpr(name) => Some(&ast.get(name).name),
        NameOrDotted::DottedNameExpr(_) => None,
    }
}

/// py: `_flat_relational_admission.py:66` — each JOIN, `any(...)`, `count_distinct`
/// of several columns and `first(...)`/`last(...)` of a LEGACY_FLAT project's script.
pub fn legacy_flat_refused(ast: &Ast, script: Id<Script>) -> Vec<JoinClauseOrAnyExprOrCallExpr> {
    crate::semantic::inline_functions::_tree_nodes(ast, script.raw())
        .into_iter()
        .filter_map(|raw| {
            if let Some(clause) = ast.cast::<JoinClause>(raw) {
                return Some(JoinClauseOrAnyExprOrCallExpr::JoinClause(clause));
            }
            if let Some(any) = ast.cast(raw) {
                return Some(JoinClauseOrAnyExprOrCallExpr::AnyExpr(any));
            }
            let call = ast.cast(raw)?;
            let refused = match simple_callee(ast, call) {
                Some("count_distinct") => ast.get(call).arguments.len() > 1,
                Some("first" | "last") => true,
                _ => false,
            };
            refused.then_some(JoinClauseOrAnyExprOrCallExpr::CallExpr(call))
        })
        .collect()
}

/// py: `_flat_relational_admission.py:92` — PIE-S2334 of each node `legacy_flat_refused`
/// finds, once each in source order.
pub fn legacy_flat_refusals(ast: &Ast, script: Id<Script>) -> Vec<Arc<Diagnostic>> {
    let mut found: IndexSet<Arc<Diagnostic>> = IndexSet::new();
    for node in legacy_flat_refused(ast, script) {
        let diagnostic = match node {
            JoinClauseOrAnyExprOrCallExpr::JoinClause(id) => {
                let clause = ast.get(id);
                let span = match clause.on_clause {
                    None => &clause.span,
                    Some(on) => &ast.get(on).span,
                };
                availability_diagnostic(
                    span,
                    format!(
                        "JOIN {}: a schema_version = 1 project has no JOIN in the current syntax; set schema_version \
                         = 2 to check it.",
                        clause.target_binding_name
                    ),
                )
            }
            JoinClauseOrAnyExprOrCallExpr::CallExpr(id)
                if simple_callee(ast, id) == Some("count_distinct") =>
            {
                availability_diagnostic(
                    &ast.get(id).span,
                    "count_distinct(a, b, ...): a schema_version = 1 project has no count_distinct of several \
                     columns in the current syntax; set schema_version = 2 to check it.",
                )
            }
            JoinClauseOrAnyExprOrCallExpr::CallExpr(id) => {
                let name = simple_callee(ast, id).expect("a first(...) or last(...) call");
                availability_diagnostic(
                    &ast.get(id).span,
                    format!(
                        "{name}(...): a schema_version = 1 project has no {name}(...) in the current syntax; set \
                         schema_version = 2 to check it."
                    ),
                )
            }
            JoinClauseOrAnyExprOrCallExpr::AnyExpr(id) => availability_diagnostic(
                &ast.get(id).span,
                "any(...): a schema_version = 1 project has no any(...) in the current syntax; set schema_version = \
                 2 to check it.",
            ),
        };
        found.insert(diagnostic);
    }
    let mut found: Vec<Arc<Diagnostic>> = found.into_iter().collect();
    found.sort_by(|left, right| source_order(left).cmp(&source_order(right)));
    found
}

/// py: `_flat_relational_admission.py:135`
pub fn syntax_diagnostics(
    ast: &Ast,
    definition: Definition,
    allow_distinct: bool,
    allow_joins: bool,
) -> Vec<Arc<Diagnostic>> {
    if !_known_definition(definition) {
        return vec![availability_diagnostic(
            crate::py::span(ast, definition.raw()),
            "Definition semantics are not implemented.",
        )];
    }
    let (join_clauses, distinct_clause) = match definition {
        Definition::SetRelationDef(id) => {
            let body = ast.get(ast.get(id).body);
            return vec![availability_diagnostic(
                &body.operator_span,
                format!(
                    "Set operations are available only when {_EXPLICIT_MODULES} completes them."
                ),
            )];
        }
        Definition::TableDef(id) => (&ast.get(id).join_clauses, ast.get(id).distinct_clause),
        Definition::QueryDef(id) => (&ast.get(id).join_clauses, ast.get(id).distinct_clause),
        _ => return vec![],
    };
    let mut diagnostics = Vec::new();
    for &clause in if allow_joins { &[][..] } else { join_clauses } {
        let clause = ast.get(clause);
        if !matches!(
            clause.kind,
            AuthoredJoinKind::Inner | AuthoredJoinKind::Left
        ) {
            diagnostics.push(availability_diagnostic(
                &clause.span,
                format!(
                    "{} JOIN is available only when {_EXPLICIT_MODULES} completes it.",
                    clause.kind.value().to_uppercase()
                ),
            ));
        }
        if let Some(on) = clause.on_clause {
            diagnostics.push(availability_diagnostic(
                &ast.get(on).span,
                format!("JOIN-local ON is available only when {_EXPLICIT_MODULES} completes it."),
            ));
        }
    }
    if let Some(distinct) = distinct_clause.filter(|_| !allow_distinct) {
        diagnostics.push(availability_diagnostic(
            &ast.get(distinct).span,
            format!("SELECT DISTINCT is available only when {_EXPLICIT_MODULES} completes it."),
        ));
    }
    diagnostics
}

/// One typed source, direct columns with known row equality, and no hidden ORDER key; the error
/// where a selected name or such a key is what stops it.
pub fn single_file_distinct(
    ast: &Ast,
    owner: TableDefOrQueryDef,
    model: &SemanticModel,
) -> Option<Result<(), Arc<Diagnostic>>> {
    macro_rules! parts {
        ($node:expr) => {{
            let node = $node;
            let distinct = node.distinct_clause?;
            if !node.join_clauses.is_empty()
                || node.group_by_clause.is_some()
                || node.let_clause.is_some()
                || node.satisfying_clause.is_some()
                || node.qualify_clause.is_some()
                || !node.named_windows.is_empty()
            {
                return None;
            }
            (
                distinct,
                node.from_clause,
                &node.select_items,
                node.order_by_clause,
            )
        }};
    }
    let (distinct, from, items, order) = match owner {
        TableDefOrQueryDef::QueryDef(id) => parts!(ast.get(id)),
        TableDefOrQueryDef::TableDef(id) => parts!(ast.get(id)),
    };
    let SourceDefOrTableDefOrQueryDef::SourceDef(source) = model.from_resolutions.get(&from)?
    else {
        return None;
    };
    let Expr::CallExpr(call) = ast.get(*source).connector else {
        return None;
    };
    let schema = model.source_row_schemas.get(source)?;
    let connector = _callee_name(ast, call);
    if schema.is_unknown || items.is_empty() {
        return None;
    }
    let mut visible = std::collections::HashSet::new();
    let mut aliases = std::collections::HashSet::new();
    for &item in items {
        let item = ast.get(item);
        let Some(field) = _resolve_input_field(ast, &owner, item.expression, schema) else {
            // The name has an error of its own, and no project completes it.
            let name = match item.expression {
                Expr::NameExpr(id) => ast.get(id).name.clone(),
                Expr::DottedNameExpr(id) => ast.get(id).parts.join("."),
                _ => return None,
            };
            return Some(Err(availability_diagnostic(
                &ast.get(distinct).span,
                format!(
                    "SELECT DISTINCT in a single file reads fields of its source, and `{name}` is none."
                ),
            )));
        };
        let comparable = match field.resolved_type.name.as_str() {
            "Bool" | "Int" | "Text" | "Float" | "Date" | "Timestamp" => matches!(
                connector.as_str(),
                _POSTGRES_TABLE | _MYSQL_TABLE | _SQLITE_TABLE
            ),
            "Decimal" | "UUID" | "Instant" => {
                matches!(connector.as_str(), _POSTGRES_TABLE | _MYSQL_TABLE)
            }
            _ => false,
        };
        if field.resolved_type.kind != TypeKind::Builtin || !comparable {
            return None;
        }
        visible.insert(field.name.clone());
        if let Some(name) = &item.alias {
            aliases.insert(name);
        }
    }
    if let Some(order) = order {
        for &item in &ast.get(order).items {
            let expr = ast.get(item).expression;
            // A matching alias cannot make a hidden input visible. ORDER
            // checks report ambiguous names independently.
            if let Some(field) = _resolve_input_field(ast, &owner, expr, schema) {
                if visible.contains(&field.name) {
                    continue;
                }
            } else if let Expr::NameExpr(id) = expr
                && aliases.contains(&ast.get(id).name)
            {
                continue;
            }
            return Some(Err(Arc::new(crate::py::diagnostic(
                crate::py::span(ast, expr.raw()),
                "PIE-S2340",
                Severity::Error,
                "DISTINCT ORDER value is not proved determined by the complete visible row; selecting a hidden representative is unsupported.",
                None,
            ))));
        }
    }
    Some(Ok(()))
}

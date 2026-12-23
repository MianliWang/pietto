//! Mirror of `pietto._project.ordered_value_facts` (`src/pietto/_project/ordered_value_facts.py`, 164 lines; Pietto 191f0eed).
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

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, Definition, Expr, Id, NameOrDotted, NodeId, ShapeDef, ShapeItem, Span,
};
use pietto_diag::errors::Diagnostic;
use pietto_semantic::semantic::aggregates::{
    ORDERED_VALUE_AGGREGATE_NAMES, aggregate_composition_leaves, semantic_aggregate_call_name,
};
use pietto_semantic::semantic::model::ValueTypeKind;
use pietto_semantic::semantic::ordered_values::{
    ordered_value_join_diagnostic, ordered_value_order_diagnostic, ordered_value_reported,
};

use crate::_project::let_scope_facts::{
    _DerivedRelation, _RelationDefinition, admitted_let_expressions,
    build_project_relation_let_scope_facts,
};
use crate::_project::model::{ProjectRowFieldNullability, ProjectSemanticResult};
use crate::_project::project_final_outputs::{_entry_schema, ProjectEffectiveOutputCompletion};
use crate::_project::row_expression_type_facts::project_row_schema_to_semantic_row_schema;
use crate::py::DefinitionOrValuesRelationDefEtcab6652;

/// The `TableDef`/`QueryDef` fields the diagnostics read.
struct Derived {
    relation: _DerivedRelation,
    r#where: pietto_semantic::py::TableDefOrQueryDef,
    span: Span,
    select_items: Vec<Id<pietto_ast::ast_nodes::SelectItem>>,
    joined: bool,
    from_clause: Id<pietto_ast::ast_nodes::FromClause>,
    group_by_clause: Option<Id<pietto_ast::ast_nodes::GroupByClause>>,
}

macro_rules! derived_of {
    ($ast:expr, $id:expr, $variant:ident) => {{
        let n = $ast.get(*$id);
        Some(Derived {
            relation: _DerivedRelation::$variant(*$id),
            r#where: pietto_semantic::py::TableDefOrQueryDef::$variant(*$id),
            span: n.span.clone(),
            select_items: n.select_items.clone(),
            joined: !n.join_clauses.is_empty() || !n.join_filters.is_empty(),
            from_clause: n.from_clause,
            group_by_clause: n.group_by_clause,
        })
    }};
}

/// `isinstance(definition, (TableDef, QueryDef))`
fn derived(ast: &Ast, definition: &DefinitionOrValuesRelationDefEtcab6652) -> Option<Derived> {
    match definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
            derived_of!(ast, id, TableDef)
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
            derived_of!(ast, id, QueryDef)
        }
        _ => None,
    }
}

/// py: `_project/ordered_value_facts.py:49`. The rule of a single file for each `first` and `last`,
/// whatever its FROM reads: the row of an input that the module facts do not know (VALUES, a set,
/// a table function, a walk, a JOIN, or a table over one of them) is that of its completed output.
pub fn ordered_value_project_diagnostics(
    ast: &Ast,
    semantic_result: &ProjectSemanticResult,
    effective_outputs: &ProjectEffectiveOutputCompletion,
    reported: &[Arc<Diagnostic>],
) -> Vec<(Span, Arc<Diagnostic>)> {
    let Some(facts) = &semantic_result.module_semantic_facts else {
        return Vec::new();
    };
    // `id(item) -> ShapeDef` over every parsed module's shape items
    let mut shapes: IndexMap<NodeId, Id<ShapeDef>> = IndexMap::new();
    for module in &semantic_result.modules {
        let Some(parsed) = &module.parsed_input else {
            continue;
        };
        for definition in &ast.get(parsed.script).definitions {
            if let Definition::ShapeDef(shape) = definition {
                for item in &ast.get(*shape).items {
                    shapes.insert(item.raw(), *shape);
                }
            }
        }
    }
    let mut found = Vec::new();
    for environment in &facts.environments {
        for relation in &environment.relation_facts {
            let Some(definition) = derived(ast, &relation.owner.definition) else {
                continue;
            };
            let calls: Vec<_> = definition
                .select_items
                .iter()
                .flat_map(|item| {
                    aggregate_composition_leaves(ast, ast.get(*item).expression).unwrap_or_default()
                })
                .filter_map(|leaf| match leaf {
                    Expr::CallExpr(call)
                        if semantic_aggregate_call_name(ast, Expr::CallExpr(call)).is_some_and(
                            |name| ORDERED_VALUE_AGGREGATE_NAMES.contains(&name.as_str()),
                        ) && !ordered_value_reported(ast, call, reported) =>
                    {
                        Some(call)
                    }
                    _ => None,
                })
                .collect();
            if definition.joined {
                found.extend(calls.iter().map(|call| {
                    (
                        definition.span.clone(),
                        ordered_value_join_diagnostic(ast, *call),
                    )
                }));
                continue;
            }
            if calls.is_empty() {
                continue;
            }
            let Some(input) = relation
                .resolution
                .as_ref()
                .map(|resolution| &resolution.target_symbol.target_occurrence)
            else {
                continue;
            };
            let known = relation
                .input_state
                .as_ref()
                .and_then(|state| state.schema.clone())
                .filter(|schema| !schema.is_unknown);
            let (schema, let_scope) = if let Some(schema) = known {
                (schema, relation.let_scope_facts.clone())
            } else {
                let Some(completed) = effective_outputs
                    .entries
                    .iter()
                    .find(|entry| Arc::ptr_eq(&entry.owner(), input))
                    .and_then(|entry| entry.concrete())
                else {
                    continue;
                };
                let schema = _entry_schema(&completed);
                let let_scope = build_project_relation_let_scope_facts(
                    ast,
                    &definition.relation,
                    Some(&schema),
                    _RelationDefinition::of(&input.definition).as_ref(),
                    None,
                    None,
                    &[],
                );
                (schema, Some(let_scope))
            };
            let source = matches!(
                input.definition,
                DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SourceDef(_))
            );
            let mut owners: IndexMap<Id<ShapeDef>, ()> = IndexMap::new();
            for row_field in schema.fields.values() {
                if let Some(shape) = row_field
                    .field_def
                    .and_then(|field| shapes.get(&field.raw()))
                {
                    owners.insert(*shape, ());
                }
            }
            let uniques: Vec<Vec<String>> = match owners.first() {
                Some((shape, ())) if source && owners.len() == 1 => ast
                    .get(*shape)
                    .items
                    .iter()
                    .filter_map(|item| match item {
                        ShapeItem::UniqueDef(unique) => Some(ast.get(*unique).field_names.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let let_scope = let_scope.as_ref();
            let lets: IndexMap<String, Expr> = let_scope
                .map(|scope| scope.binding_expressions.clone())
                .unwrap_or_default();
            let known: Vec<&String> = let_scope
                .map(|scope| {
                    scope
                        .binding_value_types
                        .iter()
                        .filter(|(_, value_type)| value_type.kind == ValueTypeKind::Known)
                        .map(|(name, _)| name)
                        .collect()
                })
                .unwrap_or_default();
            let admitted = admitted_let_expressions(
                ast,
                let_scope,
                &definition.relation,
                &project_row_schema_to_semantic_row_schema(&schema, false),
            );
            let fields: IndexMap<String, bool> = schema
                .fields
                .iter()
                .map(|(name, row_field)| {
                    (
                        name.clone(),
                        row_field.nullability != ProjectRowFieldNullability::NonNull,
                    )
                })
                .collect();
            let from = ast.get(definition.from_clause);
            let qualifier = from
                .binding_name
                .clone()
                .unwrap_or_else(|| from.source_name.clone());
            let group_keys: Vec<Expr> = definition
                .group_by_clause
                .map(|clause| {
                    ast.get(clause)
                        .items
                        .iter()
                        .map(|group| match ast.get(*group).key {
                            NameOrDotted::NameExpr(id) => Expr::from(id),
                            NameOrDotted::DottedNameExpr(id) => Expr::from(id),
                        })
                        .collect()
                })
                .unwrap_or_default();
            for call in &calls {
                if let Some(Expr::NameExpr(value)) = ast.get(*call).arguments.first() {
                    let name = &ast.get(*value).name;
                    if lets.contains_key(name) && !known.contains(&name) {
                        // A single file proves a call only once its type is known:
                        // a `let:` name that is refused, has an error of its own or
                        // reads one has none, and that error stands alone.
                        continue;
                    }
                }
                if let Some(problem) = ordered_value_order_diagnostic(
                    ast,
                    *call,
                    &fields,
                    &qualifier,
                    &admitted,
                    &definition.r#where,
                    &group_keys,
                    &uniques,
                    source,
                ) {
                    found.push((definition.span.clone(), problem));
                }
            }
        }
    }
    found
}

//! Mirror of `pietto.semantic.ordered_values` (`src/pietto/semantic/ordered_values.py`, 293 lines; Pietto 191f0eed).
//!
//! The order of `first` and `last`: a single file's static determinism
//! proof. The order must name one row, so Pietto never picks a winner: every
//! key is a direct field of the FROM input that is never None on a member
//! row, and the keys with the GROUP BY keys cover one `unique(...)` of the
//! FROM source's shape.
#![allow(clippy::too_many_arguments)] // Python signatures kept (RS-6)

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Definition, Expr, FromClause, Id, NameOrDotted, Script, SourceDef,
};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::py::TableDefOrQueryDef;
use crate::semantic::aggregates::{
    ORDERED_VALUE_AGGREGATE_NAMES, aggregate_composition_leaves, semantic_aggregate_call_name,
};
use crate::semantic::model::{EffectiveNullability, RowSchema, ValueType, ValueTypeKind};
use crate::semantic::null_warnings::where_not_none_reads;
use crate::semantic::relations::RelationDefinition;

/// `definition.<field>` of a `TableDef` or `QueryDef`.
macro_rules! of_definition {
    ($ast:expr, $definition:expr, |$b:ident| $e:expr) => {
        match $definition {
            TableDefOrQueryDef::TableDef(id) => {
                let $b = $ast.get(id);
                $e
            }
            TableDefOrQueryDef::QueryDef(id) => {
                let $b = $ast.get(id);
                $e
            }
        }
    };
}

fn call_name(ast: &Ast, call: Id<CallExpr>) -> String {
    semantic_aggregate_call_name(ast, Expr::CallExpr(call)).unwrap_or_default()
}

/// py: `semantic/ordered_values.py:58` — PIE-S2334 at a `first` or `last`
/// over JOIN rows and PIE-S2104 at the first key of its order that fails the
/// proof, for each such call that is a direct SELECT aggregate leaf whose
/// typing admitted it and has no error in `reported`.
pub fn ordered_value_diagnostics(
    ast: &Ast,
    script: Id<Script>,
    from_resolutions: &IndexMap<Id<FromClause>, RelationDefinition>,
    type_symbols: &IndexMap<String, Definition>,
    source_row_schemas: &IndexMap<Id<SourceDef>, Arc<RowSchema>>,
    relation_row_schemas: &IndexMap<TableDefOrQueryDef, Arc<RowSchema>>,
    expression_value_types: &IndexMap<Expr, Arc<ValueType>>,
    let_expressions: &IndexMap<TableDefOrQueryDef, IndexMap<String, Expr>>,
    reported: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    let empty_lets = IndexMap::new();
    let mut found = Vec::new();
    for &item in &ast.get(script).definitions {
        let Some(definition) = TableDefOrQueryDef::of(item) else {
            continue;
        };
        let (select_items, joined, from_clause, group_keys) =
            of_definition!(ast, definition, |b| (
                b.select_items.clone(),
                !b.join_clauses.is_empty() || !b.join_filters.is_empty(),
                b.from_clause,
                b.group_by_clause.map(|clause| {
                    ast.get(clause)
                        .items
                        .iter()
                        .map(|group| match ast.get(*group).key {
                            NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
                            NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
                        })
                        .collect::<Vec<_>>()
                }),
            ));
        for item in select_items {
            let leaves =
                aggregate_composition_leaves(ast, ast.get(item).expression).unwrap_or_default();
            for call in leaves {
                let name = semantic_aggregate_call_name(ast, call);
                let typed = expression_value_types.get(&call);
                let Some(typed) = typed.filter(|_| {
                    name.as_deref()
                        .is_some_and(|name| ORDERED_VALUE_AGGREGATE_NAMES.contains(&name))
                }) else {
                    continue;
                };
                let Expr::CallExpr(call) = call else {
                    panic!("AssertionError: an ordered-value aggregate is a call");
                };
                if ordered_value_reported(ast, call, reported) {
                    continue;
                }
                if joined {
                    found.push(ordered_value_join_diagnostic(ast, call));
                    continue;
                }
                let source = from_resolutions.get(&from_clause);
                let schema = match source {
                    Some(RelationDefinition::SourceDef(id)) => source_row_schemas.get(id),
                    Some(RelationDefinition::TableDef(id)) => {
                        relation_row_schemas.get(&TableDefOrQueryDef::TableDef(*id))
                    }
                    Some(RelationDefinition::QueryDef(id)) => {
                        relation_row_schemas.get(&TableDefOrQueryDef::QueryDef(*id))
                    }
                    None => None,
                };
                let source_keys = matches!(source, Some(RelationDefinition::SourceDef(_)));
                if schema.is_some_and(|schema| schema.is_unknown) {
                    // A source without a shape, or a relation over one: no key
                    // is known to be a field, never None or unique.
                    found.push(_unknown_input_diagnostic(ast, call, source_keys));
                    continue;
                }
                if typed.kind != ValueTypeKind::Known {
                    continue;
                }
                let shape = match source {
                    Some(RelationDefinition::SourceDef(id)) => ast
                        .get(*id)
                        .shape_name
                        .as_ref()
                        .and_then(|name| type_symbols.get(name)),
                    _ => None,
                };
                let unique_keys: Vec<Vec<String>> = match shape {
                    Some(Definition::ShapeDef(shape)) => ast
                        .get(*shape)
                        .uniques()
                        .into_iter()
                        .map(|unique| ast.get(unique).field_names.clone())
                        .collect(),
                    _ => Vec::new(),
                };
                let fields: IndexMap<String, bool> = schema
                    .map(|schema| {
                        schema
                            .fields
                            .iter()
                            .map(|(name, field)| {
                                (
                                    name.clone(),
                                    field.nullability != EffectiveNullability::NonNull,
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let from = ast.get(from_clause);
                let qualifier = match &from.binding_name {
                    Some(name) if !name.is_empty() => name.clone(),
                    _ => from.source_name.clone(),
                };
                if let Some(problem) = ordered_value_order_diagnostic(
                    ast,
                    call,
                    &fields,
                    &qualifier,
                    let_expressions.get(&definition).unwrap_or(&empty_lets),
                    &definition,
                    group_keys.as_deref().unwrap_or_default(),
                    &unique_keys,
                    source_keys,
                ) {
                    found.push(problem);
                }
            }
        }
    }
    found
}

/// py: `semantic/ordered_values.py:140` — whether an error of `reported`
/// lies inside `call`: its value or an order key failed to type, or the call
/// itself was refused.
pub fn ordered_value_reported(ast: &Ast, call: Id<CallExpr>, reported: &[Arc<Diagnostic>]) -> bool {
    let span = &ast.get(call).span;
    let start = (i64::from(span.line), i64::from(span.column));
    let end = (i64::from(span.end_line), i64::from(span.end_column));
    reported.iter().any(|diagnostic| {
        let location = &diagnostic.location;
        let at = (location.line, location.column);
        diagnostic.severity == Severity::Error
            && location.path.as_ref() == span.path.as_deref()
            && start <= at
            && at < end
    })
}

/// py: `semantic/ordered_values.py:156` — PIE-S2334 at a `first` or `last`
/// over JOIN rows: its proof reads the `unique(...)` keys of one source, so
/// no `first` over a query that joins has one either, and the hint numbers
/// the rows instead. Nothing checks the order of `row_number()`, so the hint
/// names what `first` would have proved.
pub fn ordered_value_join_diagnostic(ast: &Ast, call: Id<CallExpr>) -> Arc<Diagnostic> {
    let name = call_name(ast, call);
    let order = if name == "last" {
        "its order reversed"
    } else {
        "its order"
    };
    _diagnostic(
        ast,
        Expr::CallExpr(call),
        &format!("{name} over JOIN rows is not available yet"),
        Some(&format!(
            "select `rn = row_number() window(partition by ... order by ...)` with the group keys \
             and {order}, which must end in fields that together are unique in each group, then \
             keep the rows with `rn == 1` in another query that reads this one with `from`"
        )),
        "PIE-S2334",
    )
}

/// py: `semantic/ordered_values.py:168` — PIE-S2104 at the first failure of
/// the order proof of `call`, a `first` or `last` over one input whose
/// fields `fields` maps to whether it may be None, or None when its order
/// ends in a unique key.
pub fn ordered_value_order_diagnostic(
    ast: &Ast,
    call: Id<CallExpr>,
    fields: &IndexMap<String, bool>,
    qualifier: &str,
    lets: &IndexMap<String, Expr>,
    r#where: &TableDefOrQueryDef,
    group_keys: &[Expr],
    unique_keys: &[Vec<String>],
    source_keys: bool,
) -> Option<Arc<Diagnostic>> {
    let name = call_name(ast, call);
    let field = |expression: Expr| -> Option<String> {
        let mut expression = expression;
        let mut seen: HashSet<String> = HashSet::new();
        while let Expr::NameExpr(id) = expression {
            let Some(value) = lets.get(&ast.get(id).name) else {
                break;
            };
            if !seen.insert(ast.get(id).name.clone()) {
                return None;
            }
            expression = *value;
        }
        match expression {
            Expr::NameExpr(id) => {
                let name = &ast.get(id).name;
                fields.contains_key(name).then(|| name.clone())
            }
            Expr::DottedNameExpr(id) => match ast.get(id).parts.as_slice() {
                [first, second] if first == qualifier && fields.contains_key(second) => {
                    Some(second.clone())
                }
                _ => None,
            },
            _ => None,
        }
    };
    let tested: BTreeSet<Option<String>> = where_not_none_reads(ast, r#where, lets, &|leaf| {
        field(match leaf {
            NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
            NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
        })
    });
    let never_none = |key: &str| !fields[key] || tested.contains(&Some(key.to_owned()));
    let mut covered: HashSet<String> = HashSet::new();
    for item in &ast.get(call).aggregate_order_by {
        let expression = ast.get(*item).expression;
        let Some(key) = field(expression) else {
            return Some(_diagnostic(
                ast,
                expression,
                &format!("Order key of {name} must be a direct field"),
                None,
                "PIE-S2104",
            ));
        };
        if !never_none(&key) {
            return Some(_diagnostic(
                ast,
                expression,
                &format!(
                    "Order key {key} of {name} may be None, and None has no promised place in \
                     the order"
                ),
                Some(&format!(
                    "add `{key} is not None` to the query's `where` as a top-level `and` test, or \
                     order by a key that is never None"
                )),
                "PIE-S2104",
            ));
        }
        covered.insert(key);
    }
    covered.extend(
        group_keys
            .iter()
            .filter_map(|group| field(*group))
            .filter(|key| never_none(key)),
    );
    if unique_keys
        .iter()
        .any(|unique| unique.iter().all(|key| covered.contains(key)))
    {
        return None;
    }
    let hint = if let Some(first) = unique_keys.first() {
        format!(
            "end the `order by` with the fields of a `unique(...)` key of its source, such as `{}`",
            first.join(", ")
        )
    } else if source_keys {
        "declare a `unique(...)` key in the shape of its source and end the `order by` with its \
         fields"
            .to_owned()
    } else {
        format!(
            "{name} reads the `unique(...)` keys of a source: read the source with `from`, not a \
             table or query"
        )
    };
    Some(_diagnostic(
        ast,
        Expr::CallExpr(call),
        &format!(
            "The order of {name} does not end in a unique key, so rows that tie have no promised \
             order"
        ),
        Some(&hint),
        "PIE-S2104",
    ))
}

/// py: `semantic/ordered_values.py:256` — PIE-S2104 at a `first` or `last`
/// over an input row whose fields are not known, which no order proves total.
pub fn _unknown_input_diagnostic(
    ast: &Ast,
    call: Id<CallExpr>,
    source_keys: bool,
) -> Arc<Diagnostic> {
    let name = call_name(ast, call);
    let hint = if source_keys {
        "give its source a shape with a `unique(...)` key and end the `order by` with its fields"
            .to_owned()
    } else {
        format!(
            "{name} reads the `unique(...)` keys of a source: read the source with `from`, not a \
             table or query"
        )
    };
    _diagnostic(
        ast,
        Expr::CallExpr(call),
        &format!(
            "The order of {name} reads an input whose fields are not known, so rows that tie \
             have no promised order"
        ),
        Some(&hint),
        "PIE-S2104",
    )
}

/// py: `semantic/ordered_values.py:273`
pub fn _diagnostic(
    ast: &Ast,
    expression: Expr,
    message: &str,
    hint: Option<&str>,
    code: &str,
) -> Arc<Diagnostic> {
    let message = match hint {
        None => message.to_owned(),
        Some(hint) => format!("{message}; {hint}"),
    };
    Arc::new(crate::py::diagnostic(
        crate::py::span(ast, expression.raw()),
        code,
        Severity::Error,
        message,
        hint.map(str::to_owned),
    ))
}

//! Mirror of `pietto.semantic.group_by` (`src/pietto/semantic/group_by.py`, 1905 lines; Pietto 191f0eed).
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

/// py: `semantic/group_by.py:84`
pub const GROUP_BY_DEFERRED_CODE: &str = "PIE-S2316";

/// py: `semantic/group_by.py:85`
pub const GROUP_BY_DEFERRED_MESSAGE: &str =
    "GROUP BY lowering gate is retired; valid GROUP BY lowers to SQL";

/// py: `semantic/group_by.py:89`
pub static _UNKNOWN_RESOLVED_TYPE: std::sync::LazyLock<
    std::sync::Arc<crate::semantic::model::ResolvedType>,
> = std::sync::LazyLock::new(|| {
    std::sync::Arc::new(crate::semantic::model::ResolvedType {
        name: "<unknown>".to_owned(),
        kind: crate::semantic::model::TypeKind::Unknown,
        definition: None,
    })
});

/// py: `semantic/group_by.py:91`
/// (`TableDef | QueryDef`)
pub type DerivedRelation = crate::py::TableDefOrQueryDef;

/// py: `semantic/group_by.py:92`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RelationDefinition {
    SourceDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>),
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
}

/// py: `semantic/group_by.py:96`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct _GroupKey {
    pub identity: String,
    pub field: std::sync::Arc<crate::semantic::model::RowField>,
    pub item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem>,
}

/// py: `semantic/group_by.py:103`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct _GroupedOrderOutput {
    pub supported: bool,
    pub field_identity: Option<String>,
    pub expression: Option<pietto_ast::ast_nodes::Expr>,
}

/// py: `semantic/group_by.py:480`
pub fn _field_identity(
    ast: &pietto_ast::ast_nodes::Ast,
    definition: &crate::semantic::group_by::DerivedRelation,
    expression: pietto_ast::ast_nodes::Expr,
    input_schema: &std::sync::Arc<crate::semantic::model::RowSchema>,
) -> Option<String> {
    _resolve_input_field(ast, definition, expression, input_schema).map(|field| field.name.clone())
}

/// py: `semantic/group_by.py:491`
pub fn _resolve_input_field(
    ast: &pietto_ast::ast_nodes::Ast,
    definition: &crate::semantic::group_by::DerivedRelation,
    expression: pietto_ast::ast_nodes::Expr,
    input_schema: &std::sync::Arc<crate::semantic::model::RowSchema>,
) -> Option<std::sync::Arc<crate::semantic::model::RowField>> {
    use pietto_ast::ast_nodes::Expr;
    match expression {
        Expr::NameExpr(id) => {
            crate::semantic::row_lookup::bare_field(input_schema, &ast.get(id).name)
        }
        Expr::DottedNameExpr(id) => crate::semantic::row_lookup::qualified_field(
            input_schema,
            &ast.get(id).parts,
            &_qualifier(ast, definition),
        ),
        _ => None,
    }
}

/// `from_clause.binding_name or from_clause.source_name` (an empty name is falsy).
fn _qualifier(ast: &pietto_ast::ast_nodes::Ast, definition: &DerivedRelation) -> String {
    let from = match definition {
        DerivedRelation::TableDef(id) => ast.get(*id).from_clause,
        DerivedRelation::QueryDef(id) => ast.get(*id).from_clause,
    };
    let from = ast.get(from);
    match &from.binding_name {
        Some(name) if !name.is_empty() => name.clone(),
        _ => from.source_name.clone(),
    }
}

/// py: `semantic/group_by.py:996`
pub fn _field_text(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: &crate::py::NameExprOrDottedNameExpr,
) -> String {
    match expression {
        crate::py::NameExprOrDottedNameExpr::NameExpr(id) => ast.get(*id).name.clone(),
        crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id) => ast.get(*id).parts.join("."),
    }
}

/// py: `semantic/group_by.py:1253`
pub type _ArgumentPart = (
    Option<std::sync::Arc<crate::semantic::model::ValueType>>,
    std::collections::BTreeSet<String>,
);

/// py: `semantic/group_by.py:1639`
pub fn open_input_schema(
    ast: &pietto_ast::ast_nodes::Ast,
    definition: &crate::semantic::group_by::DerivedRelation,
) -> std::sync::Arc<crate::semantic::model::RowSchema> {
    use pietto_ast::ast_nodes::{Expr, NameOrDotted};
    let (let_clause, group_by_clause, select_items) = match definition {
        DerivedRelation::TableDef(id) => {
            let b = ast.get(*id);
            (b.let_clause, b.group_by_clause, b.select_items.clone())
        }
        DerivedRelation::QueryDef(id) => {
            let b = ast.get(*id);
            (b.let_clause, b.group_by_clause, b.select_items.clone())
        }
    };
    let lets = let_clause
        .map(|clause| ast.get(clause).bindings.clone())
        .unwrap_or_default();
    let keys = group_by_clause
        .map(|clause| ast.get(clause).items.clone())
        .unwrap_or_default();
    let let_names: std::collections::HashSet<&str> = lets
        .iter()
        .map(|binding| ast.get(*binding).name.as_str())
        .collect();
    let mut pending: Vec<Expr> = lets
        .iter()
        .map(|binding| ast.get(*binding).expression)
        .chain(keys.iter().map(|item| match ast.get(*item).key {
            NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
            NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
        }))
        .chain(select_items.iter().map(|item| ast.get(*item).expression))
        .collect();
    pending.reverse();
    let qualifier = _qualifier(ast, definition);
    let mut fields: indexmap::IndexMap<String, std::sync::Arc<crate::semantic::model::RowField>> =
        indexmap::IndexMap::new();
    while let Some(node) = pending.pop() {
        let name = match node {
            Expr::NameExpr(id) => {
                let name = &ast.get(id).name;
                (!let_names.contains(name.as_str())).then(|| name.clone())
            }
            Expr::DottedNameExpr(id) => match ast.get(id).parts.as_slice() {
                [first, second] if *first == qualifier => Some(second.clone()),
                _ => None,
            },
            _ => {
                let mut children = crate::semantic::aggregates::child_expressions(ast, node);
                children.reverse();
                pending.extend(children);
                continue;
            }
        };
        if let Some(name) = name
            && !fields.contains_key(&name)
        {
            let field = _unknown_row_field(&name);
            fields.insert(name, field);
        }
    }
    std::sync::Arc::new(crate::semantic::model::RowSchema {
        fields,
        is_unknown: true,
        joined: false,
    })
}

/// py: `semantic/group_by.py:1681`
pub fn _unknown_named_field(
    output_name: Option<&str>,
) -> Option<std::sync::Arc<crate::semantic::model::RowField>> {
    output_name.map(_unknown_row_field)
}

/// py: `semantic/group_by.py:1687`
pub fn _unknown_row_field(name: &str) -> std::sync::Arc<crate::semantic::model::RowField> {
    std::sync::Arc::new(crate::semantic::model::RowField {
        name: name.to_owned(),
        resolved_type: _UNKNOWN_RESOLVED_TYPE.clone(),
        nullability: crate::semantic::model::EffectiveNullability::Unknown,
        definition: None,
        elements: None,
        digits: Default::default(),
    })
}

/// py: `semantic/group_by.py:1702` (`computed_key_hint`): the hint of a GROUP BY key that names a
/// computed `let` value.
pub fn computed_key_hint(
    ast: &pietto_ast::ast_nodes::Ast,
    key: &crate::py::NameExprOrDottedNameExpr,
) -> String {
    format!(
        "a query cannot group by a computed `let` value here yet: {}",
        _two_query_route(&_field_text(ast, key))
    )
}

/// py: `semantic/group_by.py:1711` (`no_key_hint`): the hint of a grouped `select` of the `let`
/// `name` that no GROUP BY key names.
pub fn no_key_hint(name: &str) -> String {
    format!("{name} is not a GROUP BY key")
}

/// py: `semantic/group_by.py:1706`
pub fn _two_query_route(name: &str) -> String {
    format!("select {name} in one query, then group by {name} in another that reads it with `from`")
}

/// py: `semantic/group_by.py:1715`
pub fn _let_value(
    ast: &pietto_ast::ast_nodes::Ast,
    name: &str,
    lets: &indexmap::IndexMap<String, pietto_ast::ast_nodes::Expr>,
) -> Option<pietto_ast::ast_nodes::Expr> {
    use pietto_ast::ast_nodes::Expr;
    let mut value = *lets.get(name)?;
    let mut seen: std::collections::HashSet<String> =
        std::collections::HashSet::from([name.to_owned()]);
    while let Expr::NameExpr(id) = value {
        let next = &ast.get(id).name;
        let Some(found) = lets.get(next) else {
            break;
        };
        if !seen.insert(next.clone()) {
            break;
        }
        value = *found;
    }
    Some(value)
}

/// py: `semantic/group_by.py:1728`
pub fn grouped_let_value(
    ast: &pietto_ast::ast_nodes::Ast,
    definition: &crate::semantic::group_by::DerivedRelation,
    name: &str,
    input_schema: &std::sync::Arc<crate::semantic::model::RowSchema>,
    let_expansions: Option<&indexmap::IndexMap<String, pietto_ast::ast_nodes::Expr>>,
) -> Option<String> {
    use pietto_ast::ast_nodes::Expr;
    let empty = indexmap::IndexMap::new();
    let value = _let_value(ast, name, let_expansions.unwrap_or(&empty))?;
    let text = match value {
        Expr::NameExpr(id) => ast.get(id).name.clone(),
        Expr::DottedNameExpr(id) => ast.get(id).parts.join("."),
        _ => return Some(String::new()),
    };
    _resolve_input_field(ast, definition, value, input_schema).map(|_| text)
}

/// py: `semantic/group_by.py:1749`
pub fn _is_group_key(
    ast: &pietto_ast::ast_nodes::Ast,
    definition: &crate::semantic::group_by::DerivedRelation,
    name: &str,
    input_schema: &std::sync::Arc<crate::semantic::model::RowSchema>,
    lets: &indexmap::IndexMap<String, pietto_ast::ast_nodes::Expr>,
) -> bool {
    use pietto_ast::ast_nodes::{Expr, NameOrDotted};
    let value = _let_value(ast, name, lets);
    let identity = value
        .filter(|value| matches!(value, Expr::NameExpr(_) | Expr::DottedNameExpr(_)))
        .and_then(|value| _field_identity(ast, definition, value, input_schema));
    let group_by_clause = match definition {
        DerivedRelation::TableDef(id) => ast.get(*id).group_by_clause,
        DerivedRelation::QueryDef(id) => ast.get(*id).group_by_clause,
    }
    .expect("AssertionError: a GROUP BY clause");
    for item in &ast.get(group_by_clause).items {
        let mut key = match ast.get(*item).key {
            NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
            NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
        };
        if let Expr::NameExpr(id) = key {
            let key_name = &ast.get(id).name;
            if key_name == name {
                return true;
            }
            if lets.contains_key(key_name) {
                match _let_value(ast, key_name, lets) {
                    Some(value) => key = value,
                    None => continue,
                }
            }
        }
        if identity.is_some()
            && matches!(key, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
            && _field_identity(ast, definition, key, input_schema) == identity
        {
            return true;
        }
    }
    false
}

/// py: `semantic/group_by.py:1780`
pub fn renames_group_key(
    ast: &pietto_ast::ast_nodes::Ast,
    definition: &crate::semantic::group_by::DerivedRelation,
    name: &str,
    input_schema: &std::sync::Arc<crate::semantic::model::RowSchema>,
    lets: &indexmap::IndexMap<String, pietto_ast::ast_nodes::Expr>,
) -> bool {
    let open;
    let input_schema = if input_schema.is_unknown {
        open = open_input_schema(ast, definition);
        &open
    } else {
        input_schema
    };
    grouped_let_value(ast, definition, name, input_schema, Some(lets))
        .is_some_and(|value| !value.is_empty())
        && _is_group_key(ast, definition, name, input_schema, lets)
}

/// py: `semantic/group_by.py:1798`
pub fn grouped_let_select_hint(
    ast: &pietto_ast::ast_nodes::Ast,
    definition: &crate::semantic::group_by::DerivedRelation,
    name: &str,
    input_schema: &std::sync::Arc<crate::semantic::model::RowSchema>,
    let_expansions: Option<&indexmap::IndexMap<String, pietto_ast::ast_nodes::Expr>>,
) -> String {
    let Some(value) = grouped_let_value(ast, definition, name, input_schema, let_expansions) else {
        return String::new();
    };
    let empty = indexmap::IndexMap::new();
    if !_is_group_key(
        ast,
        definition,
        name,
        input_schema,
        let_expansions.unwrap_or(&empty),
    ) {
        return no_key_hint(name);
    }
    if !value.is_empty() {
        return String::new();
    }
    format!(
        "a query with GROUP BY cannot select a computed `let` value here yet: {}",
        _two_query_route(name)
    )
}

// ---------------------------------------------------------------------------
// The checks of grouped projections and of aggregates over rows of unknown
// type (py lines 109-1574 and the diagnostics), in Python order.
//
// The aggregate argument-form checks (`effective_*`, `accepts_argument_form`,
// `is_supported_*_expression`, `unfit_argument`,
// `count_distinct_tuple_diagnostic`) build let-substituted nodes, so they run
// on a scratch arena, which shares the nodes of the one that propagation hands
// this module as `&Ast`. The typing helpers that read `builtin_shadows`
// (`condition_value_type`, `null_arithmetic_argument_diagnostics`,
// `unfit_argument`) get the default scope, as sem1's wrappers do: only a
// `concat` call in a file that declares a callable `concat`, inside such an
// aggregate argument, could differ.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Expr, GroupByClause, Id, NameExpr, NameOrDotted, NodeId, OrderByClause,
    SelectItem, TypeExpr,
};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::_builtin_shadows::ShadowScope;
use crate::py::NameExprOrDottedNameExpr as Field;
use crate::semantic::grouping_sets::written_name;
use crate::semantic::model::{
    CheckMode, EffectiveNullability, ResolvedType, RowField, RowSchema, TypeKind, ValueType,
    ValueTypeKind,
};
use crate::semantic::relation_schemas::_unnamed_projection_diagnostic;
use crate::semantic::typed_places::keep_typed;
use crate::semantic::window_input_analysis::_field_value_type;

type ValueTypes = IndexMap<Expr, Arc<ValueType>>;
type LetMap = IndexMap<String, Expr>;
type TypeExpansions = IndexMap<Id<TypeExpr>, Arc<ResolvedType>>;
type Reported = BTreeSet<Arc<Diagnostic>>;
/// `_ArgumentPart`: a part's own type, if typing gave one, and the types it may have.
type ArgumentPart = (Option<Arc<ValueType>>, BTreeSet<String>);

fn field_expr(field: &Field) -> Expr {
    match field {
        Field::NameExpr(id) => Expr::NameExpr(*id),
        Field::DottedNameExpr(id) => Expr::DottedNameExpr(*id),
    }
}

fn key_field(key: NameOrDotted) -> Field {
    match key {
        NameOrDotted::NameExpr(id) => Field::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Field::DottedNameExpr(id),
    }
}

fn as_field(expression: Expr) -> Option<Field> {
    match expression {
        Expr::NameExpr(id) => Some(Field::NameExpr(id)),
        Expr::DottedNameExpr(id) => Some(Field::DottedNameExpr(id)),
        _ => None,
    }
}

fn field_raw(field: &Field) -> NodeId {
    field_expr(field).raw()
}

fn select_items(ast: &Ast, definition: DerivedRelation) -> Vec<Id<SelectItem>> {
    match definition {
        DerivedRelation::TableDef(id) => ast.get(id).select_items.clone(),
        DerivedRelation::QueryDef(id) => ast.get(id).select_items.clone(),
    }
}

fn group_by_clause(ast: &Ast, definition: DerivedRelation) -> Option<Id<GroupByClause>> {
    match definition {
        DerivedRelation::TableDef(id) => ast.get(id).group_by_clause,
        DerivedRelation::QueryDef(id) => ast.get(id).group_by_clause,
    }
}

fn order_by_clause(ast: &Ast, definition: DerivedRelation) -> Option<Id<OrderByClause>> {
    match definition {
        DerivedRelation::TableDef(id) => ast.get(id).order_by_clause,
        DerivedRelation::QueryDef(id) => ast.get(id).order_by_clause,
    }
}

fn known(value_type: Option<&Arc<ValueType>>) -> bool {
    value_type.is_some_and(|value_type| value_type.kind == ValueTypeKind::Known)
}

fn reported_list(reported_errors: &Reported) -> Vec<Arc<Diagnostic>> {
    reported_errors.iter().cloned().collect()
}

fn order_output(
    supported: bool,
    field_identity: Option<String>,
    expression: Option<Expr>,
) -> Arc<_GroupedOrderOutput> {
    Arc::new(_GroupedOrderOutput {
        supported,
        field_identity,
        expression,
    })
}

/// py: `semantic/group_by.py:109` — the retired Slice 4-6 GROUP BY gate, a no-op.
pub fn check_group_by_deferred(
    _ast: &Ast,
    _script: Id<pietto_ast::ast_nodes::Script>,
) -> Vec<Arc<Diagnostic>> {
    Vec::new()
}

/// py: `semantic/group_by.py:116` — build grouped row schema facts while
/// keeping lowering fail-closed.
///
/// # Panics
/// `AssertionError` without a GROUP BY clause, as Python raises.
pub fn project_grouped_schema(
    ast: &Ast,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    expression_value_types: Option<&ValueTypes>,
    let_expansions: Option<&LetMap>,
    rejected_lets: &BTreeSet<String>,
    type_expansions: Option<&TypeExpansions>,
    let_extrema: bool,
    reported_errors: Option<&Reported>,
    order_output_ports: bool,
) -> (Arc<RowSchema>, Vec<Arc<Diagnostic>>) {
    use crate::semantic::aggregates::{contains_semantic_aggregate, refused_output_form};
    use crate::semantic::grouping_sets::{flag_type, sets_of};

    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    if group_by_clause(ast, *definition).is_none() {
        panic!("AssertionError: grouped schema requires a GROUP BY clause");
    }
    let unknown = input_schema.is_unknown;
    // A row of unknown type hides the types of its fields, not their names.
    let input_schema = if unknown {
        open_input_schema(ast, definition)
    } else {
        input_schema.clone()
    };
    let (group_keys, unknown_key_texts, key_diagnostics) = _resolve_group_keys(
        ast,
        definition,
        &input_schema,
        let_expansions,
        rejected_lets,
        expression_value_types,
    );
    diagnostics.extend(key_diagnostics);

    let clause = group_by_clause(ast, *definition);
    let sets = sets_of(ast, clause);
    let items = clause.map_or(&[][..], |clause| &ast.get(clause).items);
    let mut key_fields: IndexMap<String, Arc<RowField>> = IndexMap::new();
    for key in &group_keys {
        // An editor shows what the key can hold in the joined rows, not what its shape declares.
        let written = field_expr(&key_field(ast.get(key.item).key));
        keep_typed(ast, written, None, &_field_value_type(&key.field));
        let mut field = key.field.clone();
        let place = items.iter().position(|item| *item == key.item);
        if place.is_some_and(|place| sets.iter().any(|set| !set.contains(&place))) {
            // A row of a set without the key has None there.
            Arc::make_mut(&mut field).nullability = EffectiveNullability::Nullable;
        }
        key_fields.insert(key.identity.clone(), field);
    }
    let mut fields: IndexMap<String, Arc<RowField>> = IndexMap::new();
    let mut outputs: IndexMap<String, Arc<_GroupedOrderOutput>> = IndexMap::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    // Outputs whose ORDER BY items add nothing: a duplicate's, or one an S2315 refused.
    let mut quiet_order_names: BTreeSet<String> = BTreeSet::new();
    let mut saw_valid_aggregate = false;
    let mut saw_invalid_projection = false;
    for item in select_items(ast, *definition) {
        let expression = ast.get(item).expression;
        let output_name = _projection_output_name(ast, item);
        if let Some(name) = &output_name {
            if seen_names.contains(name) {
                diagnostics.push(_duplicate_projection_diagnostic(ast, item, name));
                saw_invalid_projection = true;
                quiet_order_names.insert(name.clone());
                outputs.shift_remove(name);
                continue;
            }
            seen_names.insert(name.clone());
        }

        // Window outputs belong to the later WINDOW stage. Keep duplicate-name
        // ownership above while publishing only a concrete analyzed result into
        // the final grouped schema and final-order output scope.
        if let Expr::WindowExpr(_) = expression {
            let value_type = expression_value_types.and_then(|types| types.get(&expression));
            let concrete = value_type.filter(|value_type| {
                value_type.kind == ValueTypeKind::Known
                    && value_type.resolved_type.kind != TypeKind::Unknown
            });
            if let Some(name) = &output_name {
                outputs.insert(name.clone(), order_output(concrete.is_some(), None, None));
                if let Some(value_type) = concrete {
                    fields.insert(
                        name.clone(),
                        Arc::new(RowField {
                            name: name.clone(),
                            resolved_type: value_type.resolved_type.clone(),
                            nullability: value_type.nullability,
                            definition: None,
                            elements: None,
                            digits: value_type.column_digits(),
                        }),
                    );
                }
            }
            continue;
        }

        if let Some(flag) = flag_type(ast, expression).filter(|_| !sets.is_empty()) {
            if let Some(name) = &output_name {
                fields.insert(
                    name.clone(),
                    Arc::new(RowField {
                        name: name.clone(),
                        resolved_type: flag.resolved_type.clone(),
                        nullability: flag.nullability,
                        definition: None,
                        elements: None,
                        digits: flag.column_digits(),
                    }),
                );
                outputs.insert(name.clone(), order_output(true, None, None));
            }
            continue;
        }

        if contains_semantic_aggregate(ast, expression) {
            let (aggregate_field, aggregate_diagnostics, valid) = _aggregate_output_field(
                ast,
                item,
                definition,
                &input_schema,
                output_name.as_deref(),
                expression_value_types,
                let_expansions,
                type_expansions,
                let_extrema,
                reported_errors,
                None,
            );
            if let Some(name) = &output_name
                && aggregate_diagnostics.iter().any(|d| d.code == "PIE-S2315")
            {
                quiet_order_names.insert(name.clone());
            }
            diagnostics.extend(aggregate_diagnostics);
            if let Some(field) = aggregate_field {
                fields.insert(field.name.clone(), field);
            }
            if let Some(name) = &output_name {
                outputs.insert(name.clone(), order_output(valid, None, None));
            }
            if valid {
                saw_valid_aggregate = true;
            } else {
                saw_invalid_projection = true;
            }
            continue;
        }

        let mut key_identity = _field_identity(ast, definition, expression, &input_schema);
        if let Expr::NameExpr(id) = expression {
            if key_identity.is_none() {
                // A `let` name that renames a field reads that field's key.
                key_identity = _grouped_order_let_field_identity(
                    ast,
                    definition,
                    id,
                    Some(&input_schema),
                    let_expansions,
                );
            }
            let name = &ast.get(id).name;
            if key_fields.contains_key(name)
                && !matches!(
                    let_expansions.and_then(|lets| lets.get(name)),
                    None | Some(Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                )
            {
                key_identity = Some(name.clone());
            }
        }
        if let Some(identity) = key_identity.filter(|identity| key_fields.contains_key(identity)) {
            if let Some(name) = &output_name {
                let key_field = &key_fields[&identity];
                let field =
                    if passes_unfit_field(ast, expression, key_field, expression_value_types) {
                        _unknown_row_field(name)
                    } else {
                        _projected_row_field(name, key_field)
                    };
                fields.insert(name.clone(), field);
                outputs.insert(name.clone(), order_output(true, Some(identity), None));
            }
            continue;
        }

        if _matches_unknown_group_key(ast, expression, &unknown_key_texts) {
            if let Some(name) = &output_name {
                fields.insert(name.clone(), _unknown_row_field(name));
                outputs.insert(name.clone(), order_output(false, None, None));
            }
            saw_invalid_projection = true;
            continue;
        }

        if let Some(field) = as_field(expression) {
            if let Some(read) = _resolve_input_field(ast, definition, expression, &input_schema) {
                diagnostics.push(non_grouped_read(ast, field, &read, type_expansions));
            } else if let Field::NameExpr(id) = field
                && !rejected_lets.contains(&ast.get(id).name)
            {
                let hint = grouped_let_select_hint(
                    ast,
                    definition,
                    &ast.get(id).name,
                    &input_schema,
                    let_expansions,
                );
                diagnostics.push(unknown_read(ast, definition, &field, &hint, &input_schema));
            }
            if let Some(name) = &output_name {
                fields.insert(name.clone(), _unknown_row_field(name));
                outputs.insert(name.clone(), order_output(false, None, None));
            }
            saw_invalid_projection = true;
            continue;
        }

        let (field, found, valid) = composed_aggregate_output_field(
            ast,
            item,
            definition,
            &input_schema,
            expression_value_types,
            let_expansions,
            type_expansions,
            let_extrema,
            reported_errors,
        );
        if valid && let Some(field) = field {
            outputs.insert(
                field.name.clone(),
                order_output(true, None, Some(expression)),
            );
            fields.insert(field.name.clone(), field);
            continue;
        }
        // An error inside an accepted form is its typing's, or stands in `found`.
        if let Some(form) = refused_output_form(ast, expression) {
            diagnostics.push(_scalar_grouped_projection_diagnostic(ast, expression, form));
        } else if output_name.is_none() {
            diagnostics.extend(_unnamed_projection_diagnostic(ast, item, CheckMode::Strict));
        } else {
            diagnostics.extend(found);
        }
        if let Some(name) = &output_name {
            fields.insert(name.clone(), _unknown_row_field(name));
            outputs.insert(name.clone(), order_output(false, None, None));
        }
        saw_invalid_projection = true;
    }

    diagnostics.extend(_grouped_order_by_diagnostics(
        ast,
        definition,
        (!unknown).then_some(&outputs),
        Some(&input_schema),
        let_expansions,
        Some(&quiet_order_names),
        order_output_ports,
    ));
    if !saw_valid_aggregate && !saw_invalid_projection {
        diagnostics.push(_pure_grouped_output_deferred_diagnostic(ast, definition));
    }
    if unknown {
        return (
            Arc::new(RowSchema {
                is_unknown: true,
                ..RowSchema::default()
            }),
            diagnostics,
        );
    }
    (
        Arc::new(RowSchema {
            fields,
            is_unknown: false,
            joined: false,
        }),
        diagnostics,
    )
}

/// py: `semantic/group_by.py:360` — the input-field and concrete
/// computed-binding identities of GROUP BY; None when a key is unresolved or
/// repeated, as reported where written.
pub fn group_key_fields(
    ast: &Ast,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    let_expansions: Option<&LetMap>,
    expression_value_types: Option<&ValueTypes>,
) -> Option<BTreeSet<String>> {
    let (keys, _, _) = _resolve_group_keys(
        ast,
        definition,
        input_schema,
        let_expansions,
        &BTreeSet::new(),
        expression_value_types,
    );
    let clause = group_by_clause(ast, *definition).expect("AssertionError: a GROUP BY clause");
    if keys.len() != ast.get(clause).items.len() {
        return None;
    }
    Some(keys.iter().map(|key| key.identity.clone()).collect())
}

/// py: `semantic/group_by.py:381`
pub fn _resolve_group_keys(
    ast: &Ast,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    let_expansions: Option<&LetMap>,
    rejected_lets: &BTreeSet<String>,
    expression_value_types: Option<&ValueTypes>,
) -> (Vec<Arc<_GroupKey>>, BTreeSet<String>, Vec<Arc<Diagnostic>>) {
    let mut keys: Vec<Arc<_GroupKey>> = Vec::new();
    let mut unknown_key_texts: BTreeSet<String> = BTreeSet::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut seen_identities: HashSet<String> = HashSet::new();

    let clause = group_by_clause(ast, *definition).expect("AssertionError: a GROUP BY clause");
    for &item in &ast.get(clause).items {
        let key = key_field(ast.get(item).key);
        let effective =
            _effective_group_key_expression(ast, &key, let_expansions, &BTreeSet::new());
        let mut identity = _field_identity(ast, definition, field_expr(&effective), input_schema);
        let mut field = identity
            .as_ref()
            .and_then(|identity| input_schema.fields.get(identity).cloned());
        let key_name = match key {
            Field::NameExpr(id) => Some(ast.get(id).name.clone()),
            Field::DottedNameExpr(_) => None,
        };
        let value = key_name
            .as_ref()
            .and_then(|name| let_expansions.and_then(|lets| lets.get(name)).copied());
        let typed =
            value.and_then(|value| expression_value_types.and_then(|types| types.get(&value)));
        if identity.is_none()
            && let Some(name) = &key_name
            && !input_schema.is_unknown
            && value
                .is_some_and(|value| !matches!(value, Expr::NameExpr(_) | Expr::DottedNameExpr(_)))
            && let Some(typed) = typed
            && typed.kind == ValueTypeKind::Known
            && typed.resolved_type.kind == TypeKind::Builtin
        {
            identity = Some(name.clone());
            field = Some(Arc::new(RowField {
                name: name.clone(),
                resolved_type: typed.resolved_type.clone(),
                nullability: typed.nullability,
                definition: None,
                elements: None,
                digits: typed.column_digits(),
            }));
        }
        let Some(identity) = identity else {
            unknown_key_texts.insert(_field_text(ast, &key));
            if !key_name
                .as_ref()
                .is_some_and(|name| rejected_lets.contains(name))
            {
                let computed = key_name.as_ref().is_some_and(|name| {
                    grouped_let_value(ast, definition, name, input_schema, let_expansions)
                        .as_deref()
                        == Some("")
                });
                let hint = if computed {
                    computed_key_hint(ast, &key)
                } else {
                    String::new()
                };
                diagnostics.push(unknown_read(ast, definition, &key, &hint, input_schema));
            }
            continue;
        };
        let field = field.expect("AssertionError: a resolved key has a field");
        if seen_identities.contains(&identity) {
            diagnostics.push(_duplicate_group_key_diagnostic(ast, &key));
            continue;
        }
        seen_identities.insert(identity.clone());
        keys.push(Arc::new(_GroupKey {
            identity,
            field,
            item,
        }));
    }
    (keys, unknown_key_texts, diagnostics)
}

/// py: `semantic/group_by.py:455`
pub fn _effective_group_key_expression(
    ast: &Ast,
    expression: &Field,
    let_expansions: Option<&LetMap>,
    let_stack: &BTreeSet<String>,
) -> Field {
    let Field::NameExpr(id) = expression else {
        return expression.clone();
    };
    let name = &ast.get(*id).name;
    let Some(lets) = let_expansions else {
        return expression.clone();
    };
    let Some(expanded) = lets.get(name) else {
        return expression.clone();
    };
    if let_stack.contains(name) {
        return expression.clone();
    }
    match *expanded {
        Expr::DottedNameExpr(dotted) => Field::DottedNameExpr(dotted),
        Expr::NameExpr(next) => {
            let mut stack = let_stack.clone();
            stack.insert(name.clone());
            _effective_group_key_expression(ast, &Field::NameExpr(next), let_expansions, &stack)
        }
        _ => expression.clone(),
    }
}

/// py: `semantic/group_by.py:507`
pub fn _aggregate_output_field(
    ast: &Ast,
    item: Id<SelectItem>,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    output_name: Option<&str>,
    expression_value_types: Option<&ValueTypes>,
    let_expansions: Option<&LetMap>,
    type_expansions: Option<&TypeExpansions>,
    let_extrema: bool,
    reported_errors: Option<&Reported>,
    aggregate_expression: Option<Id<CallExpr>>,
) -> (Option<Arc<RowField>>, Vec<Arc<Diagnostic>>, bool) {
    use crate::py::span;
    use crate::semantic::aggregates::{
        COUNT_VALUE_TYPE, RefusedArgument, accepts_projection_argument,
        aggregate_alias_required_diagnostic, deferred_argument, extremum_refuses_let,
        is_count_distinct_tuple, is_semantic_aggregate_call,
        is_supported_semantic_aggregate_argument, is_supported_semantic_aggregate_arity,
        nested_aggregate_diagnostic, nested_semantic_aggregate, quantile_fraction_diagnostic,
        semantic_aggregate_call_name, semantic_projection_aggregate_result_value_type,
        unknown_places_diagnostic, unknown_row_generator_diagnostic, with_quantile_digits,
        wrong_argument_type_diagnostic, wrong_arity_diagnostic,
    };
    use crate::semantic::expressions::_canonical_value_type;
    use crate::semantic::window_stages::is_window_stage;

    let expression = aggregate_expression.map_or(ast.get(item).expression, Expr::CallExpr);
    let single = !input_schema.is_unknown && !input_schema.joined;
    let name = match definition {
        DerivedRelation::TableDef(id) => &ast.get(*id).name,
        DerivedRelation::QueryDef(id) => &ast.get(*id).name,
    };
    // What a `having` test reads is an item of the groups' query, at the place of the test.
    let in_having = is_window_stage(name) && ast.get(item).span == *span(ast, expression.raw());
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();

    if let Some(nested) = nested_semantic_aggregate(ast, expression) {
        diagnostics.push(nested_aggregate_diagnostic(ast, nested));
        return (_unknown_named_field(output_name), diagnostics, false);
    }
    if !is_semantic_aggregate_call(ast, expression) {
        return composed_aggregate_output_field(
            ast,
            item,
            definition,
            input_schema,
            expression_value_types,
            let_expansions,
            type_expansions,
            let_extrema,
            reported_errors,
        );
    }
    let Expr::CallExpr(call) = expression else {
        panic!("AssertionError: an aggregate call is a CallExpr");
    };
    let function_name = semantic_aggregate_call_name(ast, expression)
        .expect("AssertionError: an aggregate call has a name");
    let Some(alias) = ast.get(item).alias.clone() else {
        diagnostics.push(aggregate_alias_required_diagnostic(ast, call));
        return (None, diagnostics, false);
    };
    let refused = |diagnostics| (Some(_unknown_row_field(&alias)), diagnostics, false);
    if input_schema.is_unknown
        && let Some(unknown_row) = unknown_row_generator_diagnostic(ast, call)
    {
        diagnostics.push(unknown_row);
        return refused(diagnostics);
    }
    let arguments = ast.get(call).arguments.clone();
    let arity = i64::try_from(arguments.len()).expect("a call has under 2**63 arguments");
    if !is_supported_semantic_aggregate_arity(&function_name, arity) {
        if !_has_unknown_argument(ast, call, expression_value_types, let_expansions)
            || (input_schema.is_unknown
                && unknown_row_arguments(
                    ast,
                    &function_name,
                    call,
                    definition,
                    input_schema,
                    let_expansions,
                    expression_value_types,
                    type_expansions,
                ))
        {
            diagnostics.push(wrong_arity_diagnostic(ast, call));
        }
        return refused(diagnostics);
    }
    if quantile_fraction_diagnostic(ast, call).is_some() {
        // Its typing reports the fraction (PIE-S2104).
        return refused(diagnostics);
    }
    if is_count_distinct_tuple(ast, expression) {
        let (valid, tuple_errors) = count_distinct_tuple_checked(
            ast,
            call,
            expression_value_types,
            type_expansions,
            let_expansions,
            input_schema.is_unknown,
        );
        diagnostics.extend(tuple_errors);
        if !valid {
            return refused(diagnostics);
        }
        return (
            Some(Arc::new(RowField {
                name: alias,
                resolved_type: COUNT_VALUE_TYPE.resolved_type.clone(),
                nullability: COUNT_VALUE_TYPE.nullability,
                definition: None,
                elements: None,
                digits: Default::default(),
            })),
            diagnostics,
            true,
        );
    }
    if function_name == "string_agg"
        && let Some(value_types) = expression_value_types
        && arguments.iter().any(|argument| {
            let value_type = value_types.get(argument);
            !known(value_type)
                || _canonical_value_type(
                    ast,
                    value_type.expect("a known type"),
                    type_expansions,
                    true,
                )
                .resolved_type
                .name
                    != "Text"
        })
    {
        return refused(diagnostics);
    }

    let mut argument_type: Option<Arc<ValueType>> = None;
    if let Some(&argument) = arguments.first() {
        let unread = if input_schema.is_unknown {
            unread_let_diagnostics(ast, &function_name, argument, let_expansions)
        } else {
            Vec::new()
        };
        let authored_type = expression_value_types.and_then(|types| types.get(&argument));
        if !unread.is_empty() {
            diagnostics.extend(unread);
            if let Some(authored_type) = authored_type
                && authored_type.kind == ValueTypeKind::Known
                && !is_supported_semantic_aggregate_argument(
                    &function_name,
                    &_canonical_value_type(ast, authored_type, type_expansions, true),
                )
            {
                diagnostics.push(wrong_argument_type_diagnostic(
                    ast,
                    call,
                    &crate::semantic::expressions::shown_type_name(ast, authored_type),
                    &_canonical_value_type(ast, authored_type, type_expansions, true),
                    let_expansions,
                    Some(input_schema),
                    in_having,
                ));
            }
            return refused(diagnostics);
        }
        let checked = if input_schema.is_unknown {
            unknown_row_aggregate(
                ast,
                &function_name,
                call,
                definition,
                input_schema,
                let_expansions,
                expression_value_types,
                type_expansions,
                reported_errors,
            )
        } else {
            None
        };
        let Some(authored_type) = authored_type.filter(|value_type| known(Some(value_type))) else {
            if let Some((valid, errors)) = checked {
                diagnostics.extend(errors);
                return (Some(_unknown_row_field(&alias)), diagnostics, valid);
            }
            if !unknown_to_aggregate(
                ast,
                &function_name,
                argument,
                definition,
                input_schema,
                let_expansions,
                expression_value_types,
                type_expansions,
                reported_errors,
                false,
            ) {
                diagnostics.push(deferred_argument(input_schema.joined)(
                    ast,
                    call,
                    RefusedArgument::Untyped(expression_value_types, type_expansions),
                    let_expansions,
                    single,
                ));
            }
            return refused(diagnostics);
        };
        // An aggregate reads a type alias argument as the type it expands to.
        let canonical = _canonical_value_type(ast, authored_type, type_expansions, true);
        if !is_supported_semantic_aggregate_argument(&function_name, &canonical) {
            diagnostics.push(wrong_argument_type_diagnostic(
                ast,
                call,
                &crate::semantic::expressions::shown_type_name(ast, authored_type),
                &canonical,
                let_expansions,
                Some(input_schema),
                in_having,
            ));
            return refused(diagnostics);
        }
        if let Some(refusal) = unknown_places_diagnostic(ast, call, &canonical) {
            diagnostics.push(refusal);
            return refused(diagnostics);
        }
        if (!let_extrema
            && extremum_refuses_let(ast, &function_name, argument, let_expansions, input_schema))
            || !accepts_projection_argument(
                &mut ast.clone(),
                &function_name,
                argument,
                &canonical,
                let_expansions,
                single,
            )
        {
            diagnostics.push(deferred_argument(input_schema.joined)(
                ast,
                call,
                RefusedArgument::Typed(&canonical),
                let_expansions,
                single,
            ));
            return refused(diagnostics);
        }
        if let Some((false, errors)) = checked {
            // A call typed by its signature beside a field of the row has a
            // type that no field type may give it.
            diagnostics.extend(errors);
            return refused(diagnostics);
        }
        argument_type = Some(canonical);
    }

    let value_type = expression_value_types
        .and_then(|types| types.get(&expression))
        .filter(|value_type| value_type.kind != ValueTypeKind::Unknown)
        .cloned()
        .or_else(|| {
            let argument_type = argument_type.as_deref();
            let result =
                semantic_projection_aggregate_result_value_type(&function_name, argument_type)?;
            Some(with_quantile_digits(ast, call, argument_type, result))
        });
    let Some(value_type) = value_type else {
        return refused(diagnostics);
    };
    (
        Some(Arc::new(RowField {
            name: alias,
            resolved_type: value_type.resolved_type.clone(),
            nullability: value_type.nullability,
            definition: None,
            elements: None,
            digits: value_type.column_digits(),
        })),
        diagnostics,
        true,
    )
}

/// py: `semantic/group_by.py:737` — check every aggregate in row scope and
/// every other leaf in group scope.
pub fn composed_aggregate_output_field(
    ast: &Ast,
    item: Id<SelectItem>,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    expression_value_types: Option<&ValueTypes>,
    let_expansions: Option<&LetMap>,
    type_expansions: Option<&TypeExpansions>,
    let_extrema: bool,
    reported_errors: Option<&Reported>,
) -> (Option<Arc<RowField>>, Vec<Arc<Diagnostic>>, bool) {
    use crate::semantic::aggregates::{
        aggregate_composition_leaves, deferred_composition_diagnostic, is_semantic_aggregate_call,
    };

    let node = ast.get(item);
    let (expression, alias) = (node.expression, node.alias.clone());
    let leaves = aggregate_composition_leaves(ast, expression);
    let grouped = group_by_clause(ast, *definition).is_some();
    let keys = if grouped {
        group_key_fields(
            ast,
            definition,
            input_schema,
            let_expansions,
            expression_value_types,
        )
    } else {
        Some(BTreeSet::new())
    };
    let no_lets = IndexMap::new();
    let in_group_scope = |leaf: Expr| {
        keys.as_ref().is_some_and(|keys| {
            _field_identity(ast, definition, leaf, input_schema)
                .is_some_and(|identity| keys.contains(&identity))
                || matches!(leaf, Expr::NameExpr(id) if grouped && _is_group_key(
                    ast,
                    definition,
                    &ast.get(id).name,
                    input_schema,
                    let_expansions.unwrap_or(&no_lets),
                ))
        })
    };
    let Some(leaves) = leaves else {
        return (
            _unknown_named_field(alias.as_deref()),
            vec![deferred_composition_diagnostic(ast, expression)],
            false,
        );
    };
    let row_reads: Vec<Expr> = leaves
        .iter()
        .copied()
        .filter(|leaf| {
            !is_semantic_aggregate_call(ast, *leaf)
                && !matches!(leaf, Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_))
                && !in_group_scope(*leaf)
        })
        .collect();
    if !row_reads.is_empty() {
        // Typing reports a name that is no field.
        let found = (row_reads.into_iter())
            .filter(|read| {
                let span = crate::py::span(ast, read.raw());
                let at = (i64::from(span.line), i64::from(span.column));
                !in_unknown_function(at, reported_errors.into_iter().flatten())
            })
            .filter_map(|read| {
                let name = as_field(read)?;
                if let Some(field) = _resolve_input_field(ast, definition, read, input_schema) {
                    return Some(non_grouped_read(ast, name, &field, type_expansions));
                }
                let_expansions
                    .is_some_and(|lets| lets.contains_key(&_field_text(ast, &name)))
                    .then(|| _non_grouped_projection_diagnostic(ast, &name, false))
            })
            .collect();
        return (_unknown_named_field(alias.as_deref()), found, false);
    }
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut valid = alias.is_some();
    for leaf in leaves {
        if !is_semantic_aggregate_call(ast, leaf) {
            continue;
        }
        let Expr::CallExpr(leaf) = leaf else {
            panic!("AssertionError: an aggregate leaf is a CallExpr");
        };
        let (_, found, accepted) = _aggregate_output_field(
            ast,
            item,
            definition,
            input_schema,
            alias.as_deref(),
            expression_value_types,
            let_expansions,
            type_expansions,
            let_extrema,
            reported_errors,
            Some(leaf),
        );
        diagnostics.extend(found);
        valid = valid && accepted;
    }
    let value_type = expression_value_types.and_then(|types| types.get(&expression));
    let (true, Some(value_type)) = (
        valid,
        value_type.filter(|value_type| known(Some(value_type))),
    ) else {
        // `None` has no type of its own; the output stands as in a query without GROUP BY.
        let none =
            valid && crate::semantic::expressions::_reads_only_null(ast, expression, &no_lets);
        // No SQL holds it, as over a JOIN: named here where no other error says why.
        if valid
            && !none
            && !input_schema.is_unknown
            && reported_errors.is_some_and(BTreeSet::is_empty)
        {
            diagnostics.push(deferred_composition_diagnostic(ast, expression));
        }
        return (_unknown_named_field(alias.as_deref()), diagnostics, none);
    };
    (
        Some(Arc::new(RowField {
            name: alias.expect("AssertionError: a valid composition has an alias"),
            resolved_type: value_type.resolved_type.clone(),
            nullability: value_type.nullability,
            definition: None,
            elements: None,
            digits: value_type.column_digits(),
        })),
        diagnostics,
        true,
    )
}

/// py: `semantic/group_by.py:813` — whether `count_distinct(a, b, ...)` is a
/// valid projection, and its refusal (`count_distinct_tuple_diagnostic`).
pub fn count_distinct_tuple_checked(
    ast: &Ast,
    expression: Id<CallExpr>,
    value_types: Option<&ValueTypes>,
    type_expansions: Option<&TypeExpansions>,
    let_expansions: Option<&LetMap>,
    unknown_row: bool,
) -> (bool, Vec<Arc<Diagnostic>>) {
    use crate::semantic::aggregates::count_distinct_tuple_diagnostic;
    use crate::semantic::expressions::_canonical_value_type;

    let argument_types: Vec<Option<Arc<ValueType>>> = ast
        .get(expression)
        .arguments
        .iter()
        .map(
            |argument| match value_types.and_then(|types| types.get(argument)) {
                None => None,
                // A read of a row whose fields are unknown is not typed here.
                Some(authored) if unknown_row && authored.kind != ValueTypeKind::Known => None,
                Some(authored) => Some(_canonical_value_type(ast, authored, type_expansions, true)),
            },
        )
        .collect();
    if let Some(diagnostic) = count_distinct_tuple_diagnostic(
        &mut ast.clone(),
        expression,
        &argument_types,
        let_expansions,
    ) {
        return (false, vec![diagnostic]);
    }
    (
        unknown_row
            || argument_types
                .iter()
                .all(|argument_type| known(argument_type.as_ref())),
        Vec::new(),
    )
}

/// py: `semantic/group_by.py:847` — whether an argument has no type, other
/// than a value of only `None`, whose arity is still checked.
pub fn _has_unknown_argument(
    ast: &Ast,
    expression: Id<CallExpr>,
    expression_value_types: Option<&ValueTypes>,
    let_expansions: Option<&LetMap>,
) -> bool {
    use crate::semantic::expressions::_reads_only_null;

    let Some(value_types) = expression_value_types else {
        return false;
    };
    let no_lets = IndexMap::new();
    ast.get(expression).arguments.iter().any(|argument| {
        value_types
            .get(argument)
            .is_none_or(|value_type| value_type.kind == ValueTypeKind::Unknown)
            && !_reads_only_null(ast, *argument, let_expansions.unwrap_or(&no_lets))
    })
}

/// py: `semantic/group_by.py:868`
pub fn _grouped_order_by_diagnostics(
    ast: &Ast,
    definition: &DerivedRelation,
    output_scope: Option<&IndexMap<String, Arc<_GroupedOrderOutput>>>,
    input_schema: Option<&Arc<RowSchema>>,
    let_expansions: Option<&LetMap>,
    suppressed_output_names: Option<&BTreeSet<String>>,
    order_output_ports: bool,
) -> Vec<Arc<Diagnostic>> {
    use crate::semantic::expressions::{_order_key_diagnostic, _order_key_problem};

    let Some(clause) = order_by_clause(ast, *definition) else {
        return Vec::new();
    };
    let Some(output_scope) = output_scope else {
        return vec![_grouped_order_by_unsupported_diagnostic(ast, clause.raw())];
    };
    let no_lets = IndexMap::new();
    let mut diagnostics = Vec::new();
    let items = &ast.get(clause).items;
    for item in items {
        let expression = ast.get(*item).expression;
        let Expr::NameExpr(name_id) = expression else {
            diagnostics.push(_grouped_order_by_unsupported_diagnostic(
                ast,
                expression.raw(),
            ));
            continue;
        };
        let name = &ast.get(name_id).name;
        if suppressed_output_names.is_some_and(|names| names.contains(name)) {
            continue;
        }
        if let Some(scoped) = output_scope.get(name) {
            if !scoped.supported {
                diagnostics.push(_grouped_order_by_unsupported_diagnostic(
                    ast,
                    expression.raw(),
                ));
            } else if !order_output_ports
                && let Some(scoped_expression) = scoped.expression
                && let Some(input_schema) = input_schema
                && let Some(problem) = _order_key_problem(
                    ast,
                    scoped_expression,
                    input_schema,
                    let_expansions.unwrap_or(&no_lets),
                    false,
                    true,
                    &BTreeSet::new(),
                )
            {
                diagnostics.push(_order_key_diagnostic(ast, expression, problem));
            }
            continue;
        }
        let field_identity = _grouped_order_let_field_identity(
            ast,
            definition,
            name_id,
            input_schema,
            let_expansions,
        );
        let supported = field_identity.is_some_and(|identity| {
            output_scope.values().any(|output| {
                output.supported && output.field_identity.as_deref() == Some(identity.as_str())
            })
        });
        if !supported {
            diagnostics.push(_grouped_order_by_unsupported_diagnostic(
                ast,
                expression.raw(),
            ));
        }
    }
    if let Some(schema) = input_schema {
        suggest_grouped_outputs(
            ast,
            *definition,
            schema,
            items.iter().map(|item| ast.get(*item).expression),
            |name| output_scope.get(name).is_some_and(|o| o.supported),
            &mut diagnostics,
        );
    }
    diagnostics
}

/// Only HAVING and grouped ORDER BY can read the selected output here.
/// Match calls by resolved input field, retaining ambiguity across aliases.
pub(super) fn suggest_grouped_outputs(
    ast: &Ast,
    definition: DerivedRelation,
    schema: &Arc<RowSchema>,
    roots: impl Iterator<Item = Expr>,
    supported: impl Fn(&str) -> bool,
    diagnostics: &mut [Arc<Diagnostic>],
) {
    use crate::semantic::aggregates::{child_expressions, semantic_aggregate_call_name};

    if schema.is_unknown
        || !diagnostics
            .iter()
            .any(|d| matches!(d.code.as_str(), "PIE-S2308" | "PIE-S2321"))
    {
        return;
    }
    let simple = match definition {
        DerivedRelation::TableDef(id) => {
            ast.get(id).join_clauses.is_empty() && ast.get(id).let_clause.is_none()
        }
        DerivedRelation::QueryDef(id) => {
            ast.get(id).join_clauses.is_empty() && ast.get(id).let_clause.is_none()
        }
    };
    if !simple {
        return;
    }
    let key = |expr| {
        let Expr::CallExpr(id) = expr else {
            return None;
        };
        let call = ast.get(id);
        if !call.aggregate_order_by.is_empty() || !ast.inlined_arguments(expr).is_empty() {
            return None;
        }
        let function = semantic_aggregate_call_name(ast, expr)?;
        let field = match call.arguments.as_slice() {
            [] if function == "count" => None,
            [arg] if ast.inlined_arguments(*arg).is_empty() => {
                Some(_field_identity(ast, &definition, *arg, schema)?)
            }
            _ => return None,
        };
        Some((function, field))
    };
    let mut aliases = HashMap::new();
    let mut names = HashSet::new();
    for item in select_items(ast, definition) {
        let Some(name) = _projection_output_name(ast, item) else {
            continue;
        };
        if !names.insert(name.clone()) {
            return;
        }
        if supported(&name)
            && let Some(call) = key(ast.get(item).expression)
        {
            aliases
                .entry(call)
                .and_modify(|v| *v = None)
                .or_insert(Some(name));
        }
    }
    if aliases.is_empty() {
        return;
    }
    let mut pending: Vec<_> = roots.collect();
    let mut hints = HashMap::new();
    while let Some(expr) = pending.pop() {
        if let Some(Some(name)) = key(expr).and_then(|call| aliases.get(&call)) {
            hints.insert(crate::py::location(crate::py::span(ast, expr.raw())), name);
        }
        pending.extend(child_expressions(ast, expr));
    }
    for d in diagnostics {
        if matches!(d.code.as_str(), "PIE-S2308" | "PIE-S2321")
            && d.suggestion.is_none()
            && let Some(name) = hints.get(&d.location)
        {
            Arc::make_mut(d).suggestion =
                Some(format!("Use the selected output `{name}` here.").into());
        }
    }
}

/// py: `semantic/group_by.py:933`
pub fn _grouped_order_let_field_identity(
    ast: &Ast,
    definition: &DerivedRelation,
    expression: Id<NameExpr>,
    input_schema: Option<&Arc<RowSchema>>,
    let_expansions: Option<&LetMap>,
) -> Option<String> {
    let (input_schema, let_expansions) = (input_schema?, let_expansions?);
    if !let_expansions.contains_key(&ast.get(expression).name) {
        return None;
    }
    let effective =
        _effective_field_let_expression(ast, expression, let_expansions, &BTreeSet::new())?;
    _field_identity(ast, definition, field_expr(&effective), input_schema)
}

/// py: `semantic/group_by.py:954`
pub fn _effective_field_let_expression(
    ast: &Ast,
    expression: Id<NameExpr>,
    let_expansions: &LetMap,
    let_stack: &BTreeSet<String>,
) -> Option<Field> {
    let name = &ast.get(expression).name;
    let Some(expanded) = let_expansions.get(name) else {
        return Some(Field::NameExpr(expression));
    };
    if let_stack.contains(name) {
        return None;
    }
    match *expanded {
        Expr::DottedNameExpr(dotted) => Some(Field::DottedNameExpr(dotted)),
        Expr::NameExpr(next) => {
            let mut stack = let_stack.clone();
            stack.insert(name.clone());
            _effective_field_let_expression(ast, next, let_expansions, &stack)
        }
        _ => None,
    }
}

/// py: `semantic/group_by.py:977`
pub fn _projection_output_name(ast: &Ast, item: Id<SelectItem>) -> Option<String> {
    crate::semantic::relation_schemas::_projection_output_name(ast, item)
}

/// py: `semantic/group_by.py:987`
pub fn _matches_unknown_group_key(
    ast: &Ast,
    expression: Expr,
    unknown_key_texts: &BTreeSet<String>,
) -> bool {
    as_field(expression).is_some_and(|field| unknown_key_texts.contains(&_field_text(ast, &field)))
}

/// py: `semantic/group_by.py:1002`
pub fn _projected_row_field(output_name: &str, input_field: &Arc<RowField>) -> Arc<RowField> {
    crate::semantic::relation_schemas::_projected_row_field(output_name, input_field)
}

/// py: `semantic/group_by.py:1013` — whether `expression` selects
/// `input_field` passed to a `def` it does not fit (PIE-S2395), which typing
/// records as Unknown although the field has a type.
pub fn passes_unfit_field(
    ast: &Ast,
    expression: Expr,
    input_field: &Arc<RowField>,
    value_types: Option<&ValueTypes>,
) -> bool {
    let Some(value_types) = value_types else {
        return false;
    };
    if ast.inlined_arguments(expression).is_empty()
        || input_field.resolved_type.kind == TypeKind::Unknown
    {
        return false;
    }
    value_types
        .get(&expression)
        .is_some_and(|value_type| value_type.kind == ValueTypeKind::Unknown)
}

/// py: `semantic/group_by.py:1033` — whether the aggregate `function_name`
/// adds no PIE-S2315 for its `argument` of unknown type (see the Python
/// docstring); with `reading_field`, whether only fields of unknown type
/// leave the argument unknown.
pub fn unknown_to_aggregate(
    ast: &Ast,
    function_name: &str,
    argument: Expr,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    let_expansions: Option<&LetMap>,
    value_types: Option<&ValueTypes>,
    type_expansions: Option<&TypeExpansions>,
    reported_errors: Option<&Reported>,
    reading_field: bool,
) -> bool {
    use crate::semantic::aggregates::{
        INT_NULLABLE_VALUE_TYPE, accepts_argument_form, accepts_projection_argument,
        aggregate_argument_can_use_let_scope, aggregate_reads_let_values, child_expressions,
        effective_semantic_aggregate_argument_expression, extremum_reads_let,
    };
    use crate::semantic::expressions::{
        conditional_part_errors, let_value, null_arithmetic_argument_diagnostics, unfit_argument,
    };

    let Some(value_types) = value_types else {
        return false;
    };
    let shadows = ShadowScope::current();
    if let Some(reported) = reported_errors.filter(|reported| !reported.is_empty()) {
        let error_argument =
            if aggregate_argument_can_use_let_scope(ast, function_name, argument, let_expansions) {
                let_value(ast, argument, input_schema, let_expansions)
            } else {
                argument
            };
        let reported = reported_list(reported);
        if !null_arithmetic_argument_diagnostics(
            ast,
            &shadows,
            error_argument,
            input_schema,
            value_types,
            let_expansions,
            type_expansions,
            &reported,
        )
        .is_empty()
            || !conditional_part_errors(ast, error_argument, &reported).is_empty()
        {
            return true;
        }
    }
    let extremum = extremum_reads_let(ast, function_name, argument, let_expansions, input_schema);
    let empty: LetMap = IndexMap::new();
    let lets: &LetMap = match let_expansions {
        Some(lets)
            if extremum
                || aggregate_reads_let_values(ast, function_name, argument, let_expansions) =>
        {
            lets
        }
        _ => &empty,
    };
    let in_lets = |ast: &Ast, node: Expr| match node {
        Expr::NameExpr(id) => lets.get(&ast.get(id).name).copied(),
        _ => None,
    };
    let unfit = |ast: &mut Ast, node: Expr| -> bool {
        if ast.inlined_arguments(node).is_empty() {
            return false;
        }
        let reads_field = match node {
            Expr::DottedNameExpr(_) => true,
            Expr::NameExpr(_) => in_lets(ast, node).is_none(),
            _ => false,
        };
        if reads_field {
            return _resolve_input_field(ast, definition, node, input_schema)
                .is_some_and(|field| passes_unfit_field(ast, node, &field, Some(value_types)));
        }
        unfit_argument(
            ast,
            &shadows,
            function_name,
            node,
            let_expansions,
            Some(value_types),
            type_expansions,
        )
    };
    let holds_unfit = |ast: &mut Ast, root: Expr| -> bool {
        let mut reached: HashSet<String> = HashSet::new();
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            if unfit(ast, node) {
                return true;
            }
            if let (Expr::NameExpr(id), Some(value)) = (node, in_lets(ast, node)) {
                if reached.insert(ast.get(id).name.clone()) {
                    pending.push(value);
                }
            } else {
                pending.extend(child_expressions(ast, node));
            }
        }
        false
    };

    let mut scratch = ast.clone();
    let effective = effective_semantic_aggregate_argument_expression(
        &mut scratch,
        function_name,
        argument,
        let_expansions,
    );
    let (mut pending, mut seen) = (vec![effective], HashSet::new());
    let mut followed: HashSet<String> = HashSet::new();
    let mut reads_field = false;
    while !reads_field {
        let Some(node) = pending.pop() else {
            break;
        };
        if !matches!(node, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
            // A `let` written in place is one node for all its readers.
            if seen.insert(node) {
                pending.extend(child_expressions(&scratch, node));
            }
            continue;
        }
        // A name met again (`w = w`) is checked as the read it is.
        if extremum
            && let (Expr::NameExpr(id), Some(value)) = (node, in_lets(&scratch, node))
            && !followed.contains(&scratch.get(id).name)
        {
            followed.insert(scratch.get(id).name.clone());
            pending.push(value);
            continue;
        }
        reads_field = value_types
            .get(&node)
            .is_none_or(|value_type| value_type.kind == ValueTypeKind::Unknown)
            && !unfit(&mut scratch, node)
            && !in_lets(&scratch, node).is_some_and(|value| holds_unfit(&mut scratch, value))
            // There a field of unknown type is still read through a name that
            // is no direct field; only an error elsewhere explains the name.
            && !(extremum
                && _resolve_input_field(&scratch, definition, node, input_schema).is_some());
    }
    if reading_field {
        return reads_field && !holds_unfit(&mut scratch, argument);
    }
    if reads_field {
        return true;
    }
    // In a form the aggregate accepts for no argument type, it is also
    // PIE-S2315, which no argument type would avoid.
    let single = !input_schema.is_unknown && !input_schema.joined;
    !extremum
        && holds_unfit(&mut scratch, argument)
        && (accepts_argument_form(&mut scratch, function_name, argument, let_expansions)
            || accepts_projection_argument(
                &mut scratch,
                function_name,
                argument,
                &INT_NULLABLE_VALUE_TYPE,
                let_expansions,
                single,
            ))
}

/// py: `semantic/group_by.py:1172` — check the aggregate `expression` of a
/// relation over a row of unknown type read as `input_schema` from
/// `open_input_schema`: whether it is valid, and its errors; None when the
/// argument reads no field of the row or is unknown for another reason.
pub fn unknown_row_aggregate(
    ast: &Ast,
    function_name: &str,
    expression: Id<CallExpr>,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    let_expansions: Option<&LetMap>,
    value_types: Option<&ValueTypes>,
    type_expansions: Option<&TypeExpansions>,
    reported_errors: Option<&Reported>,
) -> Option<(bool, Vec<Arc<Diagnostic>>)> {
    use crate::semantic::aggregates::{
        RefusedArgument, accepts_argument_form, aggregate_argument_can_use_let_scope,
        deferred_argument_expression_diagnostic, effective_semantic_aggregate_argument_expression,
        is_supported_semantic_aggregate_argument_expression,
    };
    use crate::semantic::expressions::{
        conditional_part_errors, let_value, null_arithmetic_argument_diagnostics,
    };

    let argument = ast.get(expression).arguments[0];
    let reads = _reads_unknown_row(
        ast,
        function_name,
        argument,
        definition,
        input_schema,
        let_expansions,
        value_types,
        type_expansions,
    )?;
    if !reads {
        return Some((false, Vec::new()));
    }
    let mut scratch = ast.clone();
    let form = effective_semantic_aggregate_argument_expression(
        &mut scratch,
        function_name,
        argument,
        let_expansions,
    );
    if accepts_argument_form(&mut scratch, function_name, form, None) {
        let checker = RefCell::new(scratch.clone());
        let accepts = |name: &str| {
            is_supported_semantic_aggregate_argument_expression(
                &mut checker.borrow_mut(),
                function_name,
                form,
                &_builtin_type(name),
                None,
                true,
            )
        };
        let empty = IndexMap::new();
        let types = _argument_types(
            &scratch,
            argument,
            &accepts,
            definition,
            input_schema,
            let_expansions,
            value_types.unwrap_or(&empty),
            type_expansions,
        );
        match types {
            None => return Some((false, Vec::new())),
            Some(types) if !types.is_empty() => return Some((true, Vec::new())),
            Some(_) => {}
        }
    }
    if let Some(reported) = reported_errors.filter(|reported| !reported.is_empty())
        && let Some(value_types) = value_types
    {
        let error_argument =
            if aggregate_argument_can_use_let_scope(ast, function_name, argument, let_expansions) {
                let_value(ast, argument, input_schema, let_expansions)
            } else {
                argument
            };
        let reported = reported_list(reported);
        if !null_arithmetic_argument_diagnostics(
            ast,
            &ShadowScope::current(),
            error_argument,
            input_schema,
            value_types,
            let_expansions,
            type_expansions,
            &reported,
        )
        .is_empty()
            || !conditional_part_errors(ast, error_argument, &reported).is_empty()
        {
            return Some((false, Vec::new()));
        }
    }
    Some((
        false,
        vec![deferred_argument_expression_diagnostic(
            ast,
            expression,
            RefusedArgument::OfUnknownRow,
            let_expansions,
            false,
        )],
    ))
}

/// py: `semantic/group_by.py:1263` — the type a field of a row of unknown
/// type takes, of those all its reads may have: `Int` first, then the other
/// built-in types in sorted order.
pub static _FIELD_TYPE_ORDER: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    use crate::semantic::catalog::BUILTIN_TYPE_NAMES;
    let mut rest: Vec<&'static str> = BUILTIN_TYPE_NAMES
        .iter()
        .copied()
        .filter(|name| *name != "Int")
        .collect();
    rest.sort_unstable();
    std::iter::once("Int").chain(rest).collect()
});

fn builtin_type_names() -> BTreeSet<String> {
    crate::semantic::catalog::BUILTIN_TYPE_NAMES
        .iter()
        .map(|name| (*name).to_owned())
        .collect()
}

/// py: `semantic/group_by.py:1266` — the built-in types that `argument`, an
/// aggregate argument in a form the aggregate accepts over the row of
/// unknown type `input_schema`, has of those `accepts` takes, for one type of
/// each field of that row it reads (see the Python docstring). None when
/// typing reported an error in it.
///
/// # Panics
/// `KeyError`/`AssertionError` where Python raises them.
pub fn _argument_types(
    ast: &Ast,
    argument: Expr,
    accepts: &dyn Fn(&str) -> bool,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    let_expansions: Option<&LetMap>,
    value_types: &ValueTypes,
    type_expansions: Option<&TypeExpansions>,
) -> Option<BTreeSet<String>> {
    use crate::semantic::aggregates::child_expressions;
    use crate::semantic::constant_expressions::free_constant;
    use crate::semantic::expressions::{
        _canonical_value_type, condition_value_type, let_value, resolved_binary_value_type,
    };

    let empty = IndexMap::new();
    let lets: &LetMap = let_expansions.unwrap_or(&empty);
    let row = RowSchema {
        is_unknown: true,
        ..RowSchema::default()
    };
    let shadows = ShadowScope::current();
    let all_types = builtin_type_names();

    let typed = |node: Expr| -> Option<Arc<ValueType>> {
        let value_type = value_types.get(&node)?;
        if value_type.kind == ValueTypeKind::Unknown {
            return None;
        }
        Some(_canonical_value_type(
            ast,
            value_type,
            type_expansions,
            false,
        ))
    };
    let let_read = |node: Expr| match node {
        Expr::NameExpr(id) => lets.get(&ast.get(id).name).copied(),
        _ => None,
    };
    let refused = |node: Id<pietto_ast::ast_nodes::BinaryExpr>| -> bool {
        let binary = ast.get(node);
        if matches!(binary.operator.as_str(), "and" | "or") {
            return [binary.left, binary.right].into_iter().any(|operand| {
                let condition = _canonical_value_type(
                    ast,
                    &condition_value_type(
                        ast,
                        &shadows,
                        operand,
                        value_types.get(&operand).unwrap_or(&_UNKNOWN_TYPE),
                        Some(&row),
                        Some(lets),
                    ),
                    type_expansions,
                    false,
                );
                condition.kind == ValueTypeKind::Known
                    && _type_names(&condition) != BTreeSet::from(["Bool".to_owned()])
            });
        }
        for (null, other) in [(binary.left, binary.right), (binary.right, binary.left)] {
            let other_type = typed(other);
            let value = let_value(ast, null, &row, Some(lets));
            if let Some(other_type) = other_type
                && let Expr::LiteralExpr(literal) = value
                && matches!(
                    ast.get(literal).value,
                    pietto_ast::ast_nodes::LiteralValue::None
                )
            {
                return resolved_binary_value_type(
                    &binary.operator,
                    &other_type,
                    &other_type,
                    true,
                    false,
                )
                .1
                .is_some();
            }
        }
        false
    };
    let reads = |node: Expr| -> Vec<Expr> {
        match let_read(node) {
            Some(value) => vec![value],
            None => child_expressions(ast, node),
        }
    };
    let field = |node: Expr| -> Option<String> {
        if !matches!(node, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
            || let_read(node).is_some()
            || typed(node).is_some()
        {
            return None;
        }
        _field_identity(ast, definition, node, input_schema)
    };
    let evaluate = |node: Expr,
                    parts: &HashMap<NodeId, Option<ArgumentPart>>,
                    field_types: &HashMap<String, BTreeSet<String>>|
     -> Option<ArgumentPart> {
        let known_type = typed(node);
        let mut operands: Vec<BTreeSet<String>> = Vec::new();
        let mut operands_typed = true;
        for child in reads(node) {
            let operand = parts
                .get(&child.raw())
                .expect("KeyError: an operand is evaluated before its part")
                .as_ref()?;
            operands.push(operand.1.clone());
            operands_typed = operands_typed && operand.0.is_some();
        }
        if let_read(node).is_some() {
            return Some((known_type, operands.swap_remove(0)));
        }
        if operands.is_empty() {
            if let Some(known_type) = known_type {
                let mut names = _type_names(&known_type);
                if free_constant(ast, node).is_some() {
                    // A number constant is a Float beside a Float.
                    names.insert("Float".to_owned());
                }
                return Some((Some(known_type), names));
            }
            let types = match field(node) {
                None => all_types.clone(),
                Some(name) => field_types
                    .get(&name)
                    .cloned()
                    .unwrap_or_else(|| all_types.clone()),
            };
            return Some((None, types));
        }
        if operands_typed {
            // Typing checked the part with the type of each operand.
            known_type.as_ref()?;
        } else if let Expr::BinaryExpr(binary) = node
            && refused(binary)
        {
            return None;
        }
        let types = _part_types(ast, node, &operands);
        Some((known_type, types))
    };

    // A loop, not recursion, as `let:` values may nest deeper than the
    // interpreter's recursion limit (PIE-S2328); a part on its own path is a
    // `let:` cycle, which has an error of its own.
    let mut parts: HashMap<NodeId, Option<ArgumentPart>> = HashMap::new();
    let mut order: Vec<Expr> = Vec::new();
    let mut on_path: HashSet<NodeId> = HashSet::new();
    let mut pending: Vec<(Expr, bool)> = vec![(argument, false)];
    while let Some((node, read)) = pending.pop() {
        let key = node.raw();
        if read {
            on_path.remove(&key);
            let part = evaluate(node, &parts, &HashMap::new());
            parts.insert(key, part);
            order.push(node);
        } else if on_path.contains(&key) {
            parts.insert(key, None);
        } else if !parts.contains_key(&key) {
            on_path.insert(key);
            pending.push((node, true));
            pending.extend(reads(node).into_iter().map(|child| (child, false)));
        }
    }
    parts[&argument.raw()].as_ref()?;
    let may: HashMap<NodeId, BTreeSet<String>> = parts
        .iter()
        .filter_map(|(key, part)| part.as_ref().map(|part| (*key, part.1.clone())))
        .collect();

    // The types each part may have where the argument has one the aggregate
    // accepts: those that give each part reading it such a type beside some
    // types of its other operands.
    let accepted: BTreeSet<String> = may[&argument.raw()]
        .iter()
        .filter(|name| accepts(name))
        .cloned()
        .collect();
    let mut needs: HashMap<NodeId, BTreeSet<String>> =
        HashMap::from([(argument.raw(), accepted.clone())]);
    let mut reads_need: IndexMap<String, BTreeSet<String>> = IndexMap::new();
    for node in order.iter().rev() {
        let need = needs
            .get(&node.raw())
            .expect("KeyError: a part's need is set by its reader")
            .clone();
        if let Some(name) = field(*node) {
            let current = reads_need
                .get(&name)
                .cloned()
                .unwrap_or_else(|| need.clone());
            reads_need.insert(name, current.intersection(&need).cloned().collect());
            continue;
        }
        let children = reads(*node);
        let child_needs = if let_read(*node).is_some() {
            vec![need]
        } else {
            let operands: Vec<BTreeSet<String>> = children
                .iter()
                .map(|child| {
                    may.get(&child.raw())
                        .expect("KeyError: a typed operand")
                        .clone()
                })
                .collect();
            _operand_needs(ast, *node, &operands, &need)
        };
        assert_eq!(
            children.len(),
            child_needs.len(),
            "ValueError: zip() lengths differ"
        );
        for (child, child_need) in children.into_iter().zip(child_needs) {
            let key = child.raw();
            let next = match needs.get(&key) {
                Some(current) => current.intersection(&child_need).cloned().collect(),
                None => child_need,
            };
            needs.insert(key, next);
        }
    }

    let mut field_types: HashMap<String, BTreeSet<String>> = HashMap::new();
    for (name, types) in &reads_need {
        let Some(first) = _FIELD_TYPE_ORDER.iter().find(|each| types.contains(**each)) else {
            return Some(BTreeSet::new());
        };
        field_types.insert(name.clone(), BTreeSet::from([(*first).to_owned()]));
    }
    let mut typed_parts: HashMap<NodeId, Option<ArgumentPart>> = HashMap::new();
    for node in &order {
        let part = evaluate(*node, &typed_parts, &field_types);
        typed_parts.insert(node.raw(), part);
    }
    let typed_argument = typed_parts[&argument.raw()]
        .clone()
        .expect("AssertionError: a typed argument has a part");
    Some(typed_argument.1.intersection(&accepted).cloned().collect())
}

/// py: `semantic/group_by.py:1446`
pub static _UNKNOWN_TYPE: LazyLock<Arc<ValueType>> = LazyLock::new(|| {
    Arc::new(ValueType {
        resolved_type: _UNKNOWN_RESOLVED_TYPE.clone(),
        nullability: EffectiveNullability::Unknown,
        kind: ValueTypeKind::Unknown,
        digits: Default::default(),
    })
});

/// py: `semantic/group_by.py:1453`
pub fn _type_names(value_type: &Arc<ValueType>) -> BTreeSet<String> {
    let resolved = &value_type.resolved_type;
    if resolved.kind == TypeKind::Builtin {
        return BTreeSet::from([resolved.name.clone()]);
    }
    BTreeSet::new()
}

/// py: `semantic/group_by.py:1460` — the types an operator or a built-in
/// function gives `node` over operands of the types `operands`; any type for
/// another part, which no aggregate accepts in its argument.
pub fn _part_types(ast: &Ast, node: Expr, operands: &[BTreeSet<String>]) -> BTreeSet<String> {
    use crate::semantic::catalog::{BUILTIN_FUNCTIONS, builtin_signatures};

    match node {
        Expr::UnaryExpr(id) => return _unary_types(&ast.get(id).operator, &operands[0]),
        Expr::BinaryExpr(id) => {
            return _binary_types(&ast.get(id).operator, &operands[0], &operands[1]);
        }
        Expr::CallExpr(id) => {
            if let NameOrDotted::NameExpr(callee) = ast.get(id).callee
                && BUILTIN_FUNCTIONS
                    .get(&ast.get(callee).name)
                    .is_some_and(|signature| signature.parameter_types.len() == operands.len())
            {
                let arity = i64::try_from(operands.len()).unwrap_or(i64::MAX);
                return builtin_signatures(&ast.get(callee).name, arity)
                    .into_iter()
                    .filter(|signature| {
                        signature
                            .parameter_types
                            .iter()
                            .zip(operands)
                            .all(|(parameter, types)| types.contains(parameter))
                    })
                    .map(|signature| signature.return_type.clone())
                    .collect();
            }
        }
        _ => {}
    }
    builtin_type_names()
}

/// py: `semantic/group_by.py:1483` — the types of each operand of `node`,
/// of the types `operands` its operands may have, that give `node` a type of
/// `need` beside some types of its other operands (`_part_types`).
pub fn _operand_needs(
    ast: &Ast,
    node: Expr,
    operands: &[BTreeSet<String>],
    need: &BTreeSet<String>,
) -> Vec<BTreeSet<String>> {
    operands
        .iter()
        .enumerate()
        .map(|(index, types)| {
            types
                .iter()
                .filter(|name| {
                    let mut trial = operands.to_vec();
                    trial[index] = BTreeSet::from([(*name).clone()]);
                    !_part_types(ast, node, &trial).is_disjoint(need)
                })
                .cloned()
                .collect()
        })
        .collect()
}

/// py: `semantic/group_by.py:1504`
pub fn _builtin_type(name: &str) -> Arc<ValueType> {
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: name.to_owned(),
            kind: TypeKind::Builtin,
            definition: None,
        }),
        nullability: EffectiveNullability::Unknown,
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    })
}

/// py: `semantic/group_by.py:1512`
pub fn _unary_types(operator: &str, operand: &BTreeSet<String>) -> BTreeSet<String> {
    use crate::semantic::expressions::resolved_unary_value_type;
    operand
        .iter()
        .filter_map(|name| {
            let (result, expected) = resolved_unary_value_type(operator, &_builtin_type(name));
            (expected.is_none() && result.kind == ValueTypeKind::Known)
                .then(|| result.resolved_type.name.clone())
        })
        .collect()
}

/// py: `semantic/group_by.py:1524`
pub fn _binary_types(
    operator: &str,
    left: &BTreeSet<String>,
    right: &BTreeSet<String>,
) -> BTreeSet<String> {
    use crate::semantic::expressions::resolved_binary_value_type;
    let mut found = BTreeSet::new();
    for left_name in left {
        for right_name in right {
            let (result, expected) = resolved_binary_value_type(
                operator,
                &_builtin_type(left_name),
                &_builtin_type(right_name),
                true,
                false,
            );
            if expected.is_none() && result.kind == ValueTypeKind::Known {
                found.insert(result.resolved_type.name.clone());
            }
        }
    }
    found
}

/// py: `semantic/group_by.py:1540` — whether each argument of the aggregate
/// `expression` over a row of unknown type that has no type has none only
/// because it reads fields of that row.
pub fn unknown_row_arguments(
    ast: &Ast,
    function_name: &str,
    expression: Id<CallExpr>,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    let_expansions: Option<&LetMap>,
    value_types: Option<&ValueTypes>,
    type_expansions: Option<&TypeExpansions>,
) -> bool {
    let Some(types) = value_types else {
        return false;
    };
    ast.get(expression).arguments.iter().all(|argument| {
        types
            .get(argument)
            .is_some_and(|value_type| value_type.kind != ValueTypeKind::Unknown)
            || _reads_unknown_row(
                ast,
                function_name,
                *argument,
                definition,
                input_schema,
                let_expansions,
                value_types,
                type_expansions,
            ) == Some(true)
    })
}

/// py: `semantic/group_by.py:1574` — whether `argument` reads only fields of
/// the row of unknown type, also through the values of the `let:` names it
/// reads: None when it is unknown for another reason, False when it reads a
/// name that is no field of the row.
pub fn _reads_unknown_row(
    ast: &Ast,
    function_name: &str,
    argument: Expr,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    let_expansions: Option<&LetMap>,
    value_types: Option<&ValueTypes>,
    type_expansions: Option<&TypeExpansions>,
) -> Option<bool> {
    use crate::semantic::aggregates::child_expressions;

    if !unknown_to_aggregate(
        ast,
        function_name,
        argument,
        definition,
        input_schema,
        let_expansions,
        value_types,
        type_expansions,
        None,
        true,
    ) {
        return None;
    }
    let empty = IndexMap::new();
    let lets = let_expansions.unwrap_or(&empty);
    // Each `let` value once, and none again below itself: a chain of them that each read
    // the last twice has a path to the first for each of 2^n readings.
    let (mut entered, mut within) = (HashSet::new(), HashSet::new());
    let mut pending = vec![(argument, false)];
    while let Some((node, leaves)) = pending.pop() {
        match node {
            Expr::NameExpr(id) if lets.contains_key(&ast.get(id).name) => {
                let name = &ast.get(id).name;
                if leaves {
                    within.remove(name);
                } else if within.contains(name) {
                    return Some(false);
                } else if entered.insert(name) {
                    within.insert(name);
                    pending.extend([(node, true), (lets[name], false)]);
                }
            }
            Expr::NameExpr(_) | Expr::DottedNameExpr(_) => {
                if _resolve_input_field(ast, definition, node, input_schema).is_none() {
                    return Some(false);
                }
            }
            _ => pending.extend(
                child_expressions(ast, node)
                    .into_iter()
                    .map(|child| (child, false)),
            ),
        }
    }
    Some(true)
}

/// py: `semantic/group_by.py:1617` — PIE-S2102 for each `let:` name that the
/// aggregate cannot read over a row of unknown type. A percentile rename
/// requires a resolved field, unlike an aggregate with general LET scope.
pub fn unread_let_diagnostics(
    ast: &Ast,
    function_name: &str,
    argument: Expr,
    let_expansions: Option<&LetMap>,
) -> Vec<Arc<Diagnostic>> {
    use crate::semantic::aggregates::aggregate_argument_can_use_let_scope;

    let empty = IndexMap::new();
    let lets = let_expansions.unwrap_or(&empty);
    // Inside an expression argument a name is read as its value (PL.48 (1)).
    let Expr::NameExpr(id) = argument else {
        return Vec::new();
    };
    if !lets.contains_key(&ast.get(id).name)
        || aggregate_argument_can_use_let_scope(ast, function_name, argument, Some(lets))
    {
        return Vec::new();
    }
    vec![_unknown_field_diagnostic(ast, &Field::NameExpr(id), "")]
}

/// py: `semantic/group_by.py:1695`
pub fn _unknown_field_diagnostic(ast: &Ast, expression: &Field, hint: &str) -> Arc<Diagnostic> {
    let name = _field_text(ast, expression);
    let suffix = if hint.is_empty() {
        String::new()
    } else {
        format!("; {hint}")
    };
    _diagnostic(
        ast,
        field_raw(expression),
        "PIE-S2102",
        &format!("Unknown field: {name}{suffix}"),
    )
}

/// [`_unknown_field_diagnostic`] of a read of `input_schema`, the row of `definition`, which its way
/// or the field that it may mean ends where no `hint` does.
pub fn unknown_read(
    ast: &Ast,
    definition: &DerivedRelation,
    expression: &Field,
    hint: &str,
    input_schema: &RowSchema,
) -> Arc<Diagnostic> {
    if !hint.is_empty() {
        return _unknown_field_diagnostic(ast, expression, hint);
    }
    crate::semantic::expressions::_unknown_field_near_diagnostic(
        ast,
        field_expr(expression),
        input_schema,
        &_qualifier(ast, definition),
    )
}

/// py: `semantic/group_by.py:1823`
pub fn _duplicate_group_key_diagnostic(ast: &Ast, expression: &Field) -> Arc<Diagnostic> {
    let key = match *expression {
        Field::NameExpr(id) => Expr::NameExpr(id),
        Field::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    };
    _diagnostic(
        ast,
        field_raw(expression),
        "PIE-S2317",
        &format!("Duplicate GROUP BY key: {}", written_name(ast, key)),
    )
}

/// Whether a line and column stand in a call that `reported` names as an unknown function, whose
/// message says what to write in its place.
pub fn in_unknown_function<'a>(
    at: (i64, i64),
    reported: impl IntoIterator<Item = &'a Arc<Diagnostic>>,
) -> bool {
    reported.into_iter().any(|error| {
        let call = &error.location;
        error.code == "PIE-S2103"
            && (call.line, call.column) <= at
            && (call.end_line.zip(call.end_column)).is_some_and(|end| at < end)
    })
}

/// The refusal of `read`, a field of the row that is no GROUP BY key.
fn non_grouped_read(
    ast: &Ast,
    read: Field,
    field: &Arc<RowField>,
    type_expansions: Option<&TypeExpansions>,
) -> Arc<Diagnostic> {
    let value_type = crate::semantic::joins::_field_value_type(field);
    let canonical = crate::semantic::expressions::_canonical_value_type(
        ast,
        &value_type,
        type_expansions,
        true,
    );
    let extremum = crate::semantic::aggregates::is_supported_extrema_argument(&canonical);
    _non_grouped_projection_diagnostic(ast, &read, extremum)
}

/// py: `semantic/group_by.py:1833`; `extremum`: whether `max` takes the field's type, so that
/// the hint may name it.
pub fn _non_grouped_projection_diagnostic(
    ast: &Ast,
    expression: &Field,
    extremum: bool,
) -> Arc<Diagnostic> {
    let field = _field_text(ast, expression);
    let hint = if extremum {
        format!("add {field} to `group by`, or select an aggregate of it, such as `max({field})`")
    } else {
        format!("add {field} to `group by`")
    };
    _hinted_diagnostic(
        ast,
        field_raw(expression),
        "PIE-S2318",
        &format!("Grouped projection is not a GROUP BY key: {field}"),
        &hint,
    )
}

/// py: `semantic/group_by.py:1843`
pub fn _scalar_grouped_projection_diagnostic(
    ast: &Ast,
    expression: Expr,
    form: &str,
) -> Arc<Diagnostic> {
    _hinted_diagnostic(
        ast,
        expression.raw(),
        "PIE-S2319",
        &format!("A grouped output cannot hold {form}"),
        "select the GROUP BY keys and aggregates by name here, then compute or add the column in another \
         query that reads this one with `from` and has no `group by`",
    )
}

/// py: `semantic/group_by.py:1851`
pub fn _pure_grouped_output_deferred_diagnostic(
    ast: &Ast,
    definition: &DerivedRelation,
) -> Arc<Diagnostic> {
    let clause = group_by_clause(ast, *definition).expect("AssertionError: a GROUP BY clause");
    _diagnostic(
        ast,
        clause.raw(),
        "PIE-S2320",
        "Grouped output without an aggregate is not supported yet",
    )
}

/// py: `semantic/group_by.py:1860`
pub fn _grouped_order_by_unsupported_diagnostic(ast: &Ast, node: NodeId) -> Arc<Diagnostic> {
    _diagnostic(
        ast,
        node,
        "PIE-S2321",
        "Unsupported grouped ORDER BY item; expected a supported select output name",
    )
}

/// py: `semantic/group_by.py:1868`
pub fn _duplicate_projection_diagnostic(
    ast: &Ast,
    item: Id<SelectItem>,
    output_name: &str,
) -> Arc<Diagnostic> {
    crate::semantic::relation_schemas::_duplicate_projection_diagnostic(ast, item, output_name)
}

/// py: `semantic/group_by.py:1887`
pub fn _diagnostic(ast: &Ast, expression: NodeId, code: &str, message: &str) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        crate::py::span(ast, expression),
        code,
        Severity::Error,
        message,
        None,
    ))
}

/// `_diagnostic` whose `hint` follows the message after `; ` and is the JSON suggestion.
pub fn _hinted_diagnostic(
    ast: &Ast,
    expression: NodeId,
    code: &str,
    message: &str,
    hint: &str,
) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        crate::py::span(ast, expression),
        code,
        Severity::Error,
        format!("{message}; {hint}"),
        Some(hint.to_owned()),
    ))
}

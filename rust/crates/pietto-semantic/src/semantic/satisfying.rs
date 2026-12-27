//! Mirror of `pietto.semantic.satisfying` (`src/pietto/semantic/satisfying.py`, 889 lines; Pietto 191f0eed).
//!
//! Typing may build nodes (a `let:` expansion of an aggregate argument, an inlined `def`
//! argument), so the checks take the arena mutably. `@checks_inlined_arguments` is
//! `expressions::checks_inlined_arguments` around each typer's body.
#![allow(clippy::too_many_arguments)] // Python signatures kept (RS-6)

use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Expr, FromClause, GroupByItem, Id, LiteralExpr, LiteralValue, NameExpr,
    NameOrDotted, SatisfyingClause, Script, SelectItem, SourceDef, Span,
};
use pietto_ast::codec::encode_document;
use pietto_diag::errors::{Diagnostic, Severity};

use crate::py::NameExprOrDottedNameExpr;
use crate::semantic::aggregates::{
    aggregate_argument_can_use_let_scope, aggregate_composition_leaves,
    contains_semantic_aggregate, effective_semantic_aggregate_argument_expression,
    invalid_context_diagnostic, is_semantic_aggregate_call, semantic_aggregate_call_name,
};
use crate::semantic::expressions::{
    _check_inlined_argument, _is_canonical_builtin, _join_nullability, Diags, NameExprs, NameTypes,
    TypeExpansions, TypeMap, ValueTypes, checks_inlined_arguments, comparison_diagnostic,
    comparison_literals, condition_way, constants_follow, decimal_constant_type, junction_way,
    query_parameter_value_type, resolved_comparison_value_type, with_way,
};
use crate::semantic::group_by::{
    _effective_group_key_expression, composed_aggregate_output_field, open_input_schema,
};
use crate::semantic::model::{
    EffectiveNullability, ResolvedType, RowField, RowSchema, SatisfyingResultPredicateInfo,
    TypeKind, ValueType, ValueTypeKind,
};
use crate::semantic::row_lookup::{bare_field, has_bare_field, qualified_field};
use crate::semantic::typed_places;

/// py: `semantic/satisfying.py:62`
pub type DerivedRelation = crate::py::TableDefOrQueryDef;

/// py: `semantic/satisfying.py:63`
pub use crate::semantic::relations::RelationDefinition;

/// The output scope: each select output name and what it reads.
pub type OutputScope = IndexMap<String, Arc<_SatisfyingOutput>>;

/// py: `semantic/satisfying.py:65`
pub static _UNKNOWN_VALUE_TYPE: LazyLock<Arc<ValueType>> = LazyLock::new(|| {
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: "<unknown>".to_owned(),
            kind: TypeKind::Unknown,
            definition: None,
        }),
        nullability: EffectiveNullability::Unknown,
        kind: ValueTypeKind::Unknown,
        digits: Default::default(),
    })
});

/// py: `semantic/satisfying.py:76`
pub const _ALLOWED_COMPARISON_OPERATORS: &[&str] = &["==", "!=", "<", "<=", ">", ">="];

/// py: `semantic/satisfying.py:80`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct _SatisfyingOutput {
    pub field: Option<Arc<RowField>>,
    pub supported: bool,
    pub expression: Expr,
}

macro_rules! relation_field {
    ($ast:expr, $definition:expr, $field:ident) => {
        match $definition {
            DerivedRelation::TableDef(id) => &$ast.get(id).$field,
            DerivedRelation::QueryDef(id) => &$ast.get(id).$field,
        }
    };
}

fn group_by_relation(definition: DerivedRelation) -> crate::semantic::group_by::DerivedRelation {
    match definition {
        DerivedRelation::TableDef(id) => crate::semantic::group_by::DerivedRelation::TableDef(id),
        DerivedRelation::QueryDef(id) => crate::semantic::group_by::DerivedRelation::QueryDef(id),
    }
}

fn unknown_row() -> Arc<RowSchema> {
    Arc::new(RowSchema {
        fields: IndexMap::new(),
        is_unknown: true,
        joined: false,
    })
}

fn field_expr(expression: &NameExprOrDottedNameExpr) -> Expr {
    match *expression {
        NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

/// Python's `==` of two expressions: frozen dataclasses compare by value, span included.
fn same_expression(ast: &Ast, left: Expr, right: Expr) -> bool {
    left == right
        || encode_document(ast, Some(left.raw())).ok()
            == encode_document(ast, Some(right.raw())).ok()
}

/// py: `semantic/satisfying.py:86`: validate parsed satisfying clauses and collect lowering
/// facts.
///
/// A predicate of unknown type is not refused for that alone. With `record_unknown`, its fact
/// is still collected so that single-file emission can refuse it deterministically; without
/// it, the predicate has no fact. Over a row of unknown type, whose outputs have no type, an
/// aggregate output has the type typing gave it (`projection_value_types`), such as `count()`,
/// an `Int` whatever the row.
pub fn check_satisfying_clauses(
    ast: &mut Ast,
    script: Id<Script>,
    from_resolutions: &IndexMap<Id<FromClause>, RelationDefinition>,
    source_row_schemas: &IndexMap<Id<SourceDef>, Arc<RowSchema>>,
    relation_row_schemas: &IndexMap<DerivedRelation, Arc<RowSchema>>,
    relation_let_expressions: Option<&IndexMap<DerivedRelation, NameExprs>>,
    relation_let_value_types: Option<&IndexMap<DerivedRelation, NameTypes>>,
    type_expansions: Option<&TypeExpansions>,
    record_unknown: bool,
    projection_value_types: Option<&TypeMap>,
    joined_inputs: Option<&IndexMap<DerivedRelation, Arc<RowSchema>>>,
) -> (
    IndexMap<DerivedRelation, Arc<SatisfyingResultPredicateInfo>>,
    Diags,
) {
    let empty_lets = NameExprs::new();
    let empty_types = NameTypes::new();
    let mut result_predicates = IndexMap::new();
    let mut diagnostics: Diags = Vec::new();
    for definition in ast.get(script).definitions.clone() {
        let Some(definition) = DerivedRelation::of(definition) else {
            continue;
        };
        let Some(clause) = *relation_field!(ast, definition, satisfying_clause) else {
            continue;
        };
        if let Some(no_group) = no_group_satisfying_diagnostic(ast, definition) {
            diagnostics.push(no_group);
            continue;
        }
        let expression = ast.get(clause).expression;
        let let_expansions = relation_let_expressions
            .and_then(|lets| lets.get(&definition))
            .unwrap_or(&empty_lets);
        let let_value_types = relation_let_value_types
            .and_then(|types| types.get(&definition))
            .unwrap_or(&empty_types);
        let input_schema = match joined_inputs.and_then(|inputs| inputs.get(&definition)) {
            Some(schema) => Arc::clone(schema),
            None => _input_schema(
                ast,
                definition,
                from_resolutions,
                source_row_schemas,
                relation_row_schemas,
            ),
        };
        let output_scope = _satisfying_output_scope(
            ast,
            definition,
            &input_schema,
            relation_row_schemas,
            Some(let_expansions),
            projection_value_types,
            type_expansions,
        );
        let mut relation_diagnostics: Diags = Vec::new();
        let mut expression_value_types = ValueTypes::new();
        let value_type = _infer_predicate(
            ast,
            expression,
            &output_scope,
            &input_schema,
            let_expansions,
            let_value_types,
            &mut relation_diagnostics,
            &mut expression_value_types,
            type_expansions,
            false,
        );
        if !relation_diagnostics.is_empty() {
            crate::semantic::group_by::suggest_grouped_outputs(
                ast,
                definition,
                &input_schema,
                std::iter::once(expression),
                |name| {
                    output_scope.get(name).is_some_and(|output| {
                        output.supported
                            && output
                                .field
                                .as_ref()
                                .is_some_and(|field| field.resolved_type.kind != TypeKind::Unknown)
                    })
                },
                &mut relation_diagnostics,
            );
            diagnostics.extend(relation_diagnostics);
            continue;
        }

        let typed_scope = match projection_value_types {
            Some(projection_value_types)
                if value_type.kind == ValueTypeKind::Unknown && input_schema.is_unknown =>
            {
                _typed_outputs(&output_scope, projection_value_types)
            }
            _ => None,
        };
        let mut checked_type = Arc::clone(&value_type);
        if let Some(typed_scope) = typed_scope {
            // Checked as over a known row, with the outputs that have a type
            // whatever the row; the predicate keeps its own facts.
            checked_type = _infer_predicate(
                ast,
                expression,
                &typed_scope,
                &input_schema,
                let_expansions,
                let_value_types,
                &mut relation_diagnostics,
                &mut ValueTypes::new(),
                type_expansions,
                true,
            );
            if !relation_diagnostics.is_empty() {
                diagnostics.extend(relation_diagnostics);
                continue;
            }
        }
        if let Some(bool_diagnostic) =
            _bool_predicate_diagnostic(ast, expression, &checked_type, type_expansions)
        {
            diagnostics.push(bool_diagnostic);
            continue;
        }
        if value_type.kind == ValueTypeKind::Unknown {
            if let Some(null_literal) = _null_literal_leaf(ast, expression) {
                diagnostics.push(_unsupported_expression_diagnostic(
                    ast,
                    Expr::LiteralExpr(null_literal),
                    Some("null literal"),
                ));
                continue;
            }
            if !record_unknown {
                continue;
            }
        }

        result_predicates.insert(
            definition,
            Arc::new(SatisfyingResultPredicateInfo {
                clause,
                output_expressions: output_scope
                    .iter()
                    .filter(|(_, output)| output.supported)
                    .map(|(name, output)| (name.clone(), output.expression))
                    .collect(),
                expression_value_types: expression_value_types.items,
            }),
        );
    }
    (result_predicates, diagnostics)
}

/// py: `semantic/satisfying.py:227`: the first null literal compared or combined in a
/// predicate.
pub fn _null_literal_leaf(ast: &Ast, expression: Expr) -> Option<Id<LiteralExpr>> {
    match expression {
        Expr::LiteralExpr(id) => matches!(ast.get(id).value, LiteralValue::None).then_some(id),
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            _null_literal_leaf(ast, node.left).or_else(|| _null_literal_leaf(ast, node.right))
        }
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            _null_literal_leaf(ast, node.left).or_else(|| _null_literal_leaf(ast, node.right))
        }
        _ => None,
    }
}

/// py: `semantic/satisfying.py:239`
pub fn _input_schema(
    ast: &Ast,
    definition: DerivedRelation,
    from_resolutions: &IndexMap<Id<FromClause>, RelationDefinition>,
    source_row_schemas: &IndexMap<Id<SourceDef>, Arc<RowSchema>>,
    relation_row_schemas: &IndexMap<DerivedRelation, Arc<RowSchema>>,
) -> Arc<RowSchema> {
    let from_clause = *relation_field!(ast, definition, from_clause);
    match from_resolutions.get(&from_clause) {
        Some(RelationDefinition::SourceDef(source)) => Arc::clone(&source_row_schemas[source]),
        Some(RelationDefinition::TableDef(id)) => {
            Arc::clone(&relation_row_schemas[&DerivedRelation::TableDef(*id)])
        }
        Some(RelationDefinition::QueryDef(id)) => {
            Arc::clone(&relation_row_schemas[&DerivedRelation::QueryDef(*id)])
        }
        None => unknown_row(),
    }
}

/// py: `semantic/satisfying.py:254`
pub fn _satisfying_output_scope(
    ast: &Ast,
    definition: DerivedRelation,
    input_schema: &Arc<RowSchema>,
    relation_row_schemas: &IndexMap<DerivedRelation, Arc<RowSchema>>,
    let_expansions: Option<&NameExprs>,
    projection_value_types: Option<&TypeMap>,
    type_expansions: Option<&TypeExpansions>,
) -> OutputScope {
    let group_key_identities: BTreeSet<String> = _group_by_items(ast, definition)
        .into_iter()
        .filter_map(|item| {
            let key = match ast.get(item).key {
                NameOrDotted::NameExpr(id) => NameExprOrDottedNameExpr::NameExpr(id),
                NameOrDotted::DottedNameExpr(id) => NameExprOrDottedNameExpr::DottedNameExpr(id),
            };
            let effective =
                _effective_group_key_expression(ast, &key, let_expansions, &BTreeSet::new());
            _field_identity(ast, definition, field_expr(&effective), input_schema)
        })
        .collect();
    let schema = relation_row_schemas
        .get(&definition)
        .cloned()
        .unwrap_or_else(unknown_row);
    let select_items = relation_field!(ast, definition, select_items).clone();
    let has_aggregate = select_items
        .iter()
        .any(|item| contains_semantic_aggregate(ast, ast.get(*item).expression));
    let mut scope = OutputScope::new();
    for item in select_items {
        let Some(output_name) = _projection_output_name(ast, item) else {
            continue;
        };
        if scope.contains_key(&output_name) {
            continue;
        }
        let field = schema.fields.get(&output_name).cloned();
        let expression = ast.get(item).expression;
        let mut supported = _is_group_key_projection(
            ast,
            definition,
            item,
            input_schema,
            &group_key_identities,
            let_expansions,
        ) || _is_aggregate_projection(ast, item);
        if !supported
            && has_aggregate
            && !matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
        {
            let relation = group_by_relation(definition);
            let read_schema = if input_schema.is_unknown {
                open_input_schema(ast, &relation)
            } else {
                Arc::clone(input_schema)
            };
            (_, _, supported) = composed_aggregate_output_field(
                ast,
                item,
                &relation,
                &read_schema,
                projection_value_types,
                let_expansions,
                type_expansions,
                false,
                None,
            );
        }
        scope.insert(
            output_name,
            Arc::new(_SatisfyingOutput {
                field,
                supported,
                expression,
            }),
        );
    }
    scope
}

/// py: `semantic/satisfying.py:319`: `scope` of a relation over a row of unknown type, whose
/// outputs have no type, with each supported aggregate output of the known type typing gave
/// it, such as `count()` or `count() + 1`; `None` when there is none.
pub fn _typed_outputs(
    scope: &OutputScope,
    projection_value_types: &TypeMap,
) -> Option<OutputScope> {
    let mut typed = scope.clone();
    for (name, output) in scope {
        let Some(value_type) = projection_value_types.get(&output.expression) else {
            continue;
        };
        if output.supported && output.field.is_none() && value_type.kind == ValueTypeKind::Known {
            typed.insert(
                name.clone(),
                Arc::new(_SatisfyingOutput {
                    field: Some(Arc::new(RowField {
                        name: name.clone(),
                        resolved_type: Arc::clone(&value_type.resolved_type),
                        nullability: value_type.nullability,
                        definition: None,
                        elements: None,
                        digits: value_type.column_digits(),
                    })),
                    ..(**output).clone()
                }),
            );
        }
    }
    (typed != *scope).then_some(typed)
}

/// py: `semantic/satisfying.py:348`
pub fn _group_by_items(ast: &Ast, definition: DerivedRelation) -> Vec<Id<GroupByItem>> {
    relation_field!(ast, definition, group_by_clause)
        .map_or_else(Vec::new, |clause| ast.get(clause).items.clone())
}

/// py: `semantic/satisfying.py:354`
pub fn _projection_output_name(ast: &Ast, item: Id<SelectItem>) -> Option<String> {
    let item = ast.get(item);
    if let Some(alias) = &item.alias {
        return Some(alias.clone());
    }
    match item.expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => ast.get(id).parts.last().cloned(),
        _ => None,
    }
}

/// py: `semantic/satisfying.py:364`
pub fn _is_group_key_projection(
    ast: &Ast,
    definition: DerivedRelation,
    item: Id<SelectItem>,
    input_schema: &RowSchema,
    group_key_identities: &BTreeSet<String>,
    let_expansions: Option<&NameExprs>,
) -> bool {
    let mut expression = ast.get(item).expression;
    if let Expr::NameExpr(id) = expression {
        // A `let` name that renames a key's field selects that key.
        expression = field_expr(&_effective_group_key_expression(
            ast,
            &NameExprOrDottedNameExpr::NameExpr(id),
            let_expansions,
            &BTreeSet::new(),
        ));
    }
    _field_identity(ast, definition, expression, input_schema)
        .is_some_and(|identity| group_key_identities.contains(&identity))
}

/// py: `semantic/satisfying.py:382`
pub fn _field_identity(
    ast: &Ast,
    definition: DerivedRelation,
    expression: Expr,
    input_schema: &RowSchema,
) -> Option<String> {
    if input_schema.is_unknown {
        return None;
    }
    let field = match expression {
        Expr::NameExpr(id) => bare_field(input_schema, &ast.get(id).name),
        Expr::DottedNameExpr(id) => {
            let from = ast.get(*relation_field!(ast, definition, from_clause));
            let qualifier = from
                .binding_name
                .as_deref()
                .filter(|name| !name.is_empty())
                .unwrap_or(&from.source_name);
            qualified_field(input_schema, &ast.get(id).parts, qualifier)
        }
        _ => None,
    };
    field.map(|field| field.name.clone())
}

/// py: `semantic/satisfying.py:402`
pub fn _is_aggregate_projection(ast: &Ast, item: Id<SelectItem>) -> bool {
    let item = ast.get(item);
    if item.alias.is_none() {
        return false;
    }
    if matches!(item.expression, Expr::CallExpr(_))
        && is_semantic_aggregate_call(ast, item.expression)
    {
        return true;
    }
    // Unknown-row outputs get their known expression types in _typed_outputs.
    contains_semantic_aggregate(ast, item.expression)
        && aggregate_composition_leaves(ast, item.expression).is_some()
}

/// What a satisfying typer reads besides the expression.
struct Scope<'a> {
    output_scope: &'a OutputScope,
    input_schema: &'a RowSchema,
    let_expansions: &'a NameExprs,
    let_value_types: &'a NameTypes,
    type_expansions: Option<&'a TypeExpansions>,
}

/// py: `semantic/satisfying.py:416` (`@checks_inlined_arguments`): type a satisfying
/// predicate. With `check_known`, as over a row of unknown type, an operand of `and` or `or`
/// of unknown type without an error of its own leaves the other to be checked.
pub fn _infer_predicate(
    ast: &mut Ast,
    expression: Expr,
    output_scope: &OutputScope,
    input_schema: &RowSchema,
    let_expansions: &NameExprs,
    let_value_types: &NameTypes,
    diagnostics: &mut Diags,
    value_types: &mut ValueTypes,
    type_expansions: Option<&TypeExpansions>,
    check_known: bool,
) -> Arc<ValueType> {
    let scope = Scope {
        output_scope,
        input_schema,
        let_expansions,
        let_value_types,
        type_expansions,
    };
    infer_predicate(
        ast,
        expression,
        &scope,
        diagnostics,
        value_types,
        check_known,
    )
}

fn infer_predicate(
    ast: &mut Ast,
    expression: Expr,
    scope: &Scope<'_>,
    diagnostics: &mut Diags,
    value_types: &mut ValueTypes,
    check_known: bool,
) -> Arc<ValueType> {
    checks_inlined_arguments(
        ast,
        expression,
        diagnostics,
        value_types,
        scope.type_expansions,
        |ast, diagnostics, value_types| {
            let value_type = predicate_body(
                ast,
                expression,
                scope,
                diagnostics,
                value_types,
                check_known,
            );
            value_types.insert(expression, Arc::clone(&value_type));
            value_type
        },
    )
}

fn predicate_body(
    ast: &mut Ast,
    expression: Expr,
    scope: &Scope<'_>,
    diagnostics: &mut Diags,
    value_types: &mut ValueTypes,
    check_known: bool,
) -> Arc<ValueType> {
    let unknown = || Arc::clone(&_UNKNOWN_VALUE_TYPE);
    match expression {
        Expr::NameExpr(_)
        | Expr::LiteralExpr(_)
        | Expr::ParameterRefExpr(_)
        | Expr::CastExpr(_)
        | Expr::CallExpr(_) => infer_value(ast, expression, scope, diagnostics, value_types),
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id).clone();
            if !_ALLOWED_COMPARISON_OPERATORS.contains(&node.operator.as_str()) {
                diagnostics.push(_unsupported_expression_diagnostic(
                    ast,
                    expression,
                    Some(&format!("comparison operator `{}`", node.operator)),
                ));
                return unknown();
            }
            let mut operand_types = [node.left, node.right]
                .map(|operand| infer_value(ast, operand, scope, diagnostics, value_types));
            constants_follow(
                ast,
                &[node.left, node.right],
                &mut operand_types,
                value_types,
                scope.type_expansions,
            );
            let [left_type, right_type] = operand_types;
            // HAVING resolves output names without going through the row expression typer.
            let around = typed_places::Around {
                types: value_types,
                expansions: scope.type_expansions,
                lets: Some(scope.let_expansions),
            };
            typed_places::keep(ast, node.left, &left_type, &around);
            typed_places::keep(ast, node.right, &right_type, &around);
            if left_type.kind == ValueTypeKind::Unknown || right_type.kind == ValueTypeKind::Unknown
            {
                return unknown();
            }
            let literals =
                comparison_literals(ast, node.left, node.right, scope.input_schema, None);
            let (value_type, expected) = resolved_comparison_value_type(
                ast,
                &left_type,
                &right_type,
                scope.type_expansions,
                Some(&literals),
            );
            if let Some(expected) = expected {
                diagnostics.push(comparison_diagnostic(
                    ast,
                    expression,
                    expected,
                    [&left_type, &right_type],
                    &literals,
                    scope.type_expansions,
                ));
            }
            value_type
        }
        Expr::BinaryExpr(id) if matches!(ast.get(id).operator.as_str(), "and" | "or") => {
            let node = ast.get(id).clone();
            let start = diagnostics.len();
            let left_type =
                infer_predicate(ast, node.left, scope, diagnostics, value_types, check_known);
            let right_type = infer_predicate(
                ast,
                node.right,
                scope,
                diagnostics,
                value_types,
                check_known,
            );
            if left_type.kind == ValueTypeKind::Unknown || right_type.kind == ValueTypeKind::Unknown
            {
                if check_known
                    && diagnostics.len() == start
                    && [&left_type, &right_type].iter().any(|value_type| {
                        value_type.kind == ValueTypeKind::Known
                            && !_is_bool(ast, value_type, scope.type_expansions)
                    })
                {
                    diagnostics.push(with_way(
                        _invalid_operands_diagnostic(
                            ast,
                            expression,
                            &node.operator,
                            "Bool operands",
                        ),
                        junction_way(
                            ast,
                            &node.operator,
                            [(node.left, &left_type), (node.right, &right_type)],
                            scope.type_expansions,
                        ),
                    ));
                }
                return unknown();
            }
            if _is_bool(ast, &left_type, scope.type_expansions)
                && _is_bool(ast, &right_type, scope.type_expansions)
            {
                return _builtin_value_type(
                    "Bool",
                    _join_nullability(&[left_type.nullability, right_type.nullability]),
                );
            }
            diagnostics.push(with_way(
                _invalid_operands_diagnostic(ast, expression, &node.operator, "Bool operands"),
                junction_way(
                    ast,
                    &node.operator,
                    [(node.left, &left_type), (node.right, &right_type)],
                    scope.type_expansions,
                ),
            ));
            unknown()
        }
        _ => {
            diagnostics.push(_unsupported_expression_diagnostic(ast, expression, None));
            unknown()
        }
    }
}

/// py: `semantic/satisfying.py:550` (`@checks_inlined_arguments`)
pub fn _infer_value(
    ast: &mut Ast,
    expression: Expr,
    output_scope: &OutputScope,
    input_schema: &RowSchema,
    let_expansions: &NameExprs,
    let_value_types: &NameTypes,
    diagnostics: &mut Diags,
    value_types: &mut ValueTypes,
    type_expansions: Option<&TypeExpansions>,
) -> Arc<ValueType> {
    let scope = Scope {
        output_scope,
        input_schema,
        let_expansions,
        let_value_types,
        type_expansions,
    };
    infer_value(ast, expression, &scope, diagnostics, value_types)
}

fn infer_value(
    ast: &mut Ast,
    expression: Expr,
    scope: &Scope<'_>,
    diagnostics: &mut Diags,
    value_types: &mut ValueTypes,
) -> Arc<ValueType> {
    checks_inlined_arguments(
        ast,
        expression,
        diagnostics,
        value_types,
        scope.type_expansions,
        |ast, diagnostics, _| value_body(ast, expression, scope, diagnostics),
    )
}

fn value_body(
    ast: &mut Ast,
    expression: Expr,
    scope: &Scope<'_>,
    diagnostics: &mut Diags,
) -> Arc<ValueType> {
    match expression {
        Expr::LiteralExpr(id) => _literal_value_type(ast, id),
        Expr::ParameterRefExpr(id) => {
            let parameter = ast.get(id);
            query_parameter_value_type(
                &parameter.type_name,
                parameter.nullability,
                parameter.decimal,
            )
        }
        Expr::NameExpr(id) => {
            _name_value_type(ast, id, scope.output_scope, scope.input_schema, diagnostics)
        }
        Expr::CastExpr(id) if let Some(value_type) = decimal_constant_type(ast, id) => value_type,
        Expr::CallExpr(id) => {
            if is_semantic_aggregate_call(ast, expression) {
                return _aggregate_let_call_value_type(
                    ast,
                    id,
                    scope.output_scope,
                    scope.let_expansions,
                    scope.let_value_types,
                    diagnostics,
                    scope.type_expansions,
                );
            }
            diagnostics.push(_unsupported_expression_diagnostic(ast, expression, None));
            Arc::clone(&_UNKNOWN_VALUE_TYPE)
        }
        _ if contains_semantic_aggregate(ast, expression) => {
            diagnostics.push(invalid_context_diagnostic(ast, expression, "having clause"));
            Arc::clone(&_UNKNOWN_VALUE_TYPE)
        }
        _ => {
            diagnostics.push(_unsupported_expression_diagnostic(ast, expression, None));
            Arc::clone(&_UNKNOWN_VALUE_TYPE)
        }
    }
}

/// py: `semantic/satisfying.py:610`
pub fn _aggregate_let_call_value_type(
    ast: &mut Ast,
    expression: Id<CallExpr>,
    output_scope: &OutputScope,
    let_expansions: &NameExprs,
    let_value_types: &NameTypes,
    diagnostics: &mut Diags,
    type_expansions: Option<&TypeExpansions>,
) -> Arc<ValueType> {
    let Some(output) =
        _matching_aggregate_let_output(ast, expression, output_scope, let_expansions)
    else {
        diagnostics.push(invalid_context_diagnostic(
            ast,
            Expr::CallExpr(expression),
            "having clause",
        ));
        return Arc::clone(&_UNKNOWN_VALUE_TYPE);
    };
    // The `let:` name must fit each `def` parameter it is the argument of, as
    // wherever it is typed.
    let argument = ast.get(expression).arguments[0];
    if let Expr::NameExpr(id) = argument {
        let declared = let_value_types
            .get(&ast.get(id).name)
            .cloned()
            .unwrap_or_else(|| Arc::clone(&_UNKNOWN_VALUE_TYPE));
        _check_inlined_argument(ast, argument, declared, diagnostics, type_expansions, None);
    }
    match &output.field {
        Some(field) if field.resolved_type.kind != TypeKind::Unknown => Arc::new(ValueType {
            resolved_type: Arc::clone(&field.resolved_type),
            nullability: field.nullability,
            kind: ValueTypeKind::Known,
            digits: field.digits,
        }),
        _ => Arc::clone(&_UNKNOWN_VALUE_TYPE),
    }
}

/// py: `semantic/satisfying.py:651`
pub fn _matching_aggregate_let_output(
    ast: &mut Ast,
    expression: Id<CallExpr>,
    output_scope: &OutputScope,
    let_expansions: &NameExprs,
) -> Option<Arc<_SatisfyingOutput>> {
    let function_name = semantic_aggregate_call_name(ast, Expr::CallExpr(expression))?;
    let [argument] = ast.get(expression).arguments[..] else {
        return None;
    };
    if !aggregate_argument_can_use_let_scope(ast, &function_name, argument, Some(let_expansions)) {
        return None;
    }
    let effective_argument = effective_semantic_aggregate_argument_expression(
        ast,
        &function_name,
        argument,
        Some(let_expansions),
    );
    for output in output_scope.values() {
        let Expr::CallExpr(call) = output.expression else {
            continue;
        };
        if !output.supported
            || semantic_aggregate_call_name(ast, output.expression).as_deref()
                != Some(function_name.as_str())
        {
            continue;
        }
        let [output_argument] = ast.get(call).arguments[..] else {
            continue;
        };
        let output_argument = effective_semantic_aggregate_argument_expression(
            ast,
            &function_name,
            output_argument,
            Some(let_expansions),
        );
        if same_expression(ast, output_argument, effective_argument) {
            return Some(Arc::clone(output));
        }
    }
    None
}

/// py: `semantic/satisfying.py:690`
pub fn _literal_value_type(ast: &Ast, expression: Id<LiteralExpr>) -> Arc<ValueType> {
    crate::semantic::expressions::_literal_value_type(ast, expression)
}

/// py: `semantic/satisfying.py:703`
pub fn _name_value_type(
    ast: &Ast,
    expression: Id<NameExpr>,
    output_scope: &OutputScope,
    input_schema: &RowSchema,
    diagnostics: &mut Diags,
) -> Arc<ValueType> {
    let name = &ast.get(expression).name;
    let Some(scoped) = output_scope.get(name) else {
        diagnostics.push(if _is_input_field(name, input_schema) {
            _input_field_reference_diagnostic(ast, expression)
        } else {
            _unknown_output_diagnostic(ast, expression)
        });
        return Arc::clone(&_UNKNOWN_VALUE_TYPE);
    };
    if !scoped.supported {
        diagnostics.push(_unsupported_output_diagnostic(ast, expression));
        return Arc::clone(&_UNKNOWN_VALUE_TYPE);
    }
    match &scoped.field {
        Some(field) if field.resolved_type.kind != TypeKind::Unknown => Arc::new(ValueType {
            resolved_type: Arc::clone(&field.resolved_type),
            nullability: field.nullability,
            kind: ValueTypeKind::Known,
            digits: field.digits,
        }),
        _ => Arc::clone(&_UNKNOWN_VALUE_TYPE),
    }
}

/// py: `semantic/satisfying.py:730`
pub fn _is_input_field(name: &str, input_schema: &RowSchema) -> bool {
    !input_schema.is_unknown && has_bare_field(input_schema, name)
}

/// py: `semantic/satisfying.py:734`
pub fn _builtin_value_type(name: &str, nullability: EffectiveNullability) -> Arc<ValueType> {
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: name.to_owned(),
            kind: TypeKind::Builtin,
            definition: None,
        }),
        nullability,
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    })
}

/// py: `semantic/satisfying.py:744`: a type alias reads as the builtin type it expands to.
pub fn _is_bool(
    ast: &Ast,
    value_type: &ValueType,
    type_expansions: Option<&TypeExpansions>,
) -> bool {
    _is_canonical_builtin(ast, value_type, "Bool", type_expansions)
}

/// py: `semantic/satisfying.py:752`: the refusal of a `satisfying` clause without GROUP BY, if
/// any.
pub fn no_group_satisfying_diagnostic(
    ast: &Ast,
    definition: DerivedRelation,
) -> Option<Arc<Diagnostic>> {
    let clause = (*relation_field!(ast, definition, satisfying_clause))?;
    if relation_field!(ast, definition, group_by_clause).is_some() {
        return None;
    }
    Some(without_group(ast, clause))
}

pub(crate) fn without_group(ast: &Ast, clause: Id<SatisfyingClause>) -> Arc<Diagnostic> {
    let expression = ast.get(clause).expression;
    if contains_semantic_aggregate(ast, expression) {
        return invalid_context_diagnostic(ast, expression, "having clause");
    }
    missing_group(ast, clause)
}

/// py: `semantic/satisfying.py:766`
pub fn _no_group_diagnostic(ast: &Ast, definition: DerivedRelation) -> Arc<Diagnostic> {
    let clause = relation_field!(ast, definition, satisfying_clause).expect("a satisfying clause");
    missing_group(ast, clause)
}

fn missing_group(ast: &Ast, clause: Id<SatisfyingClause>) -> Arc<Diagnostic> {
    _diagnostic(
        &ast.get(clause).span,
        "PIE-S2323",
        "`having` requires GROUP BY".to_owned(),
    )
}

/// py: `semantic/satisfying.py:775`
pub fn _unknown_output_diagnostic(ast: &Ast, expression: Id<NameExpr>) -> Arc<Diagnostic> {
    let node = ast.get(expression);
    _diagnostic(
        &node.span,
        "PIE-S2324",
        format!("Unknown select output in having: {}", node.name),
    )
}

/// py: `semantic/satisfying.py:783`
pub fn _input_field_reference_diagnostic(ast: &Ast, expression: Id<NameExpr>) -> Arc<Diagnostic> {
    let node = ast.get(expression);
    _diagnostic(
        &node.span,
        "PIE-S2325",
        format!(
            "Having reference must use select output name, not input field: {}",
            node.name
        ),
    )
}

/// py: `semantic/satisfying.py:794`
pub fn _unsupported_output_diagnostic(ast: &Ast, expression: Id<NameExpr>) -> Arc<Diagnostic> {
    let node = ast.get(expression);
    _diagnostic(
        &node.span,
        "PIE-S2326",
        format!(
            "Having output is not a group-key or direct aggregate projection: {}",
            node.name
        ),
    )
}

/// py: `semantic/satisfying.py:805`
pub fn _unsupported_expression_diagnostic(
    ast: &Ast,
    expression: Expr,
    form: Option<&str>,
) -> Arc<Diagnostic> {
    let label = match form {
        Some(form) if !form.is_empty() => form.to_owned(),
        _ => _form_name(ast, expression),
    };
    _diagnostic(
        crate::py::span(ast, expression.raw()),
        "PIE-S2327",
        format!("Unsupported having expression form: {label}"),
    )
}

/// py: `semantic/satisfying.py:819`: plain names for the expression forms a satisfying
/// predicate cannot use.
pub const _FORM_NAMES: &[(&str, &str)] = &[
    ("CallExpr", "function call"),
    ("DottedNameExpr", "qualified name"),
    ("ConditionalExpr", "conditional expression"),
    ("MembershipExpr", "`in` list"),
    ("RelationMembershipExpr", "`in` relation"),
    ("BetweenExpr", "inclusive comparison chain"),
    ("IsNullExpr", "null test"),
    ("CastExpr", "cast"),
    ("LiteralExpr", "literal"),
    ("WindowExpr", "window call"),
    ("RelationExistsExpr", "`exists` read"),
    ("RelationScalarExpr", "`scalar` read"),
    ("CapturedFieldExpr", "captured field"),
    ("ParameterRefExpr", "query parameter"),
    ("NameExpr", "name"),
];

/// py: `semantic/satisfying.py:838`
pub fn _form_name(ast: &Ast, expression: Expr) -> String {
    let operator = match expression {
        Expr::UnaryExpr(id) => Some(&ast.get(id).operator),
        Expr::BinaryExpr(id) => Some(&ast.get(id).operator),
        Expr::ComparisonExpr(id) => Some(&ast.get(id).operator),
        _ => None,
    };
    if let Some(operator) = operator {
        return format!("operator `{operator}`");
    }
    let class = ast.kind(expression.raw()).name();
    _FORM_NAMES
        .iter()
        .find(|(name, _)| *name == class)
        .map_or("expression", |(_, label)| label)
        .to_owned()
}

/// py: `semantic/satisfying.py:845`
pub fn _bool_predicate_diagnostic(
    ast: &Ast,
    expression: Expr,
    value_type: &Arc<ValueType>,
    type_expansions: Option<&TypeExpansions>,
) -> Option<Arc<Diagnostic>> {
    if value_type.kind == ValueTypeKind::Unknown || _is_bool(ast, value_type, type_expansions) {
        return None;
    }
    let refusal = _diagnostic(
        crate::py::span(ast, expression.raw()),
        "PIE-S2202",
        "Expected Bool expression in having clause".to_owned(),
    );
    let way = condition_way(ast, expression, value_type, type_expansions);
    Some(with_way(refusal, way))
}

/// py: `semantic/satisfying.py:861`
pub fn _invalid_operands_diagnostic(
    ast: &Ast,
    expression: Expr,
    operator: &str,
    expected: &str,
) -> Arc<Diagnostic> {
    _diagnostic(
        crate::py::span(ast, expression.raw()),
        "PIE-S2105",
        format!("Invalid operands for operator {operator}: expected {expected}"),
    )
}

/// py: `semantic/satisfying.py:871`
pub fn _diagnostic(span: &Span, code: &str, message: String) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        span,
        code,
        Severity::Error,
        message,
        None,
    ))
}

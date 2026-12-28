//! Mirror of `pietto.ir.builder` (`src/pietto/ir/builder.py`, 1551 lines; Pietto 191f0eed).
//!
//! Python's keyword-only arguments are positional here, in Python's order; a `TableDef` or
//! `QueryDef` (`DerivedRelation`) is read through one [`Derived`] view of their shared fields.
#![allow(clippy::too_many_arguments)] // Python signatures kept (RS-6)

use std::collections::BTreeSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Definition, DistinctClause, Expr, FromClause, GroupByClause, Id, JoinClause,
    LimitClause, LiteralValue, NameOrDotted, NamedWindowDeclaration, NodeId, NodeKind,
    OrderByClause, Parameter, QualifyClause, SatisfyingClause, Script, SelectItem,
    SetOperationKind, SetOperationQuantifier, ShapeDef, ShapeItem, SourceDef, Span, TypeDef,
    TypeExpr, WhereClause,
};
use pietto_semantic::py::{SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef};
use pietto_semantic::semantic::aggregates::{
    aggregate_argument_can_use_let_scope, effective_semantic_aggregate_argument_expression,
    semantic_aggregate_call_name,
};
use pietto_semantic::semantic::analyzer::declared_digits;
use pietto_semantic::semantic::grouping_sets::sets_of;
use pietto_semantic::semantic::joins::_field_value_type;
use pietto_semantic::semantic::model::{
    RowField, RowSchema, SatisfyingResultPredicateInfo, SemanticModel,
};

use crate::ir::diagnostics::missing_semantic_fact_diagnostic;
use crate::ir::joins::{
    JoinReads, ast_value_eq, join_relation_facts, lower_join_inputs, lower_joins,
    name_or_dotted_expr, report_join_invariants,
};
use crate::ir::lowering::{
    _lower_nullability, EMPTY_FIELDS, Env, Fields, LetExpansions, Lowered, LoweringError,
    UnknownRowFields, WindowInputs, decimal_constant, held, lower_canonical_type_ref, lower_expr,
    lower_group_key_ref, lower_named_window_declarations, lower_row_schema, lower_span,
    lower_type_ref, lower_value_type, order_direction, relation_name, static_value,
};
use crate::ir::model::*;

/// py: `ir/builder.py:113`
pub type DerivedRelation = TableDefOrQueryDef;
/// py: `ir/builder.py:114`
pub type RelationDefinition = SourceDefOrTableDefOrQueryDef;

/// py: `ir/builder.py:115`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CallableDefinition {
    ConstraintDef(Id<pietto_ast::ast_nodes::ConstraintDef>),
    DeriveDef(Id<pietto_ast::ast_nodes::DeriveDef>),
}

/// py: `ir/builder.py:118`
pub const _KNOWN_DEFINITIONS: &[NodeKind] = &[
    NodeKind::TypeDef,
    NodeKind::EnumDef,
    NodeKind::ShapeDef,
    NodeKind::ConstraintDef,
    NodeKind::DeriveDef,
    NodeKind::SourceDef,
    NodeKind::TableDef,
    NodeKind::QueryDef,
    NodeKind::SetRelationDef,
];

/// py: `ir/builder.py:134`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct _GroupedOrderExpression {
    pub expression: ExpressionIR,
    pub field_identity: Option<Arc<FieldId>>,
}

/// The fields `TableDef` and `QueryDef` share.
#[derive(Debug, Clone, Copy)]
pub struct Derived<'a> {
    pub key: DerivedRelation,
    pub is_table: bool,
    pub name: &'a str,
    pub span: &'a Span,
    pub from_clause: Id<FromClause>,
    pub where_clause: Option<Id<WhereClause>>,
    pub group_by_clause: Option<Id<GroupByClause>>,
    pub select_items: &'a [Id<SelectItem>],
    pub order_by_clause: Option<Id<OrderByClause>>,
    pub limit_clause: Option<Id<LimitClause>>,
    pub satisfying_clause: Option<Id<SatisfyingClause>>,
    pub qualify_clause: Option<Id<QualifyClause>>,
    pub named_windows: &'a [Id<NamedWindowDeclaration>],
    pub join_clauses: &'a [Id<JoinClause>],
    pub distinct_clause: Option<Id<DistinctClause>>,
}

impl<'a> Derived<'a> {
    pub fn of(ast: &'a Ast, key: DerivedRelation) -> Self {
        macro_rules! view {
            ($node:expr, $is_table:expr) => {{
                let node = $node;
                Derived {
                    key,
                    is_table: $is_table,
                    name: &node.name,
                    span: &node.span,
                    from_clause: node.from_clause,
                    where_clause: node.where_clause,
                    group_by_clause: node.group_by_clause,
                    select_items: &node.select_items,
                    order_by_clause: node.order_by_clause,
                    limit_clause: node.limit_clause,
                    satisfying_clause: node.satisfying_clause,
                    qualify_clause: node.qualify_clause,
                    named_windows: &node.named_windows,
                    join_clauses: &node.join_clauses,
                    distinct_clause: node.distinct_clause,
                }
            }};
        }
        match key {
            TableDefOrQueryDef::TableDef(id) => view!(ast.get(id), true),
            TableDefOrQueryDef::QueryDef(id) => view!(ast.get(id), false),
        }
    }

    /// `from_clause.binding_name or from_clause.source_name`.
    pub fn field_qualifier(&self, ast: &'a Ast) -> &'a str {
        let from = ast.get(self.from_clause);
        from.binding_name
            .as_deref()
            .filter(|name| !name.is_empty())
            .unwrap_or(&from.source_name)
    }
}

fn missing(node: NodeId, message: &str) -> LoweringError {
    LoweringError::Missing(_MissingSemanticFact {
        node,
        message: message.to_owned(),
        suggestion: None,
    })
}

/// py: `ir/builder.py:139`: lower supported declarations from an already analyzed script.
///
/// # Errors
/// An exception Python's `build_ir` does not catch (an IR constructor's `ValueError`, a
/// `TypeError`, or a let/window lowering error raised outside `lower_expr`).
pub fn build_ir(
    ast: &Ast,
    script: Id<Script>,
    semantic_model: &Arc<SemanticModel>,
) -> Lowered<Arc<IrResult>> {
    let mut definitions = Vec::new();
    let mut diagnostics = Vec::new();
    for definition in &ast.get(script).definitions {
        match _lower_definition(ast, *definition, semantic_model) {
            Ok(Some(lowered)) => definitions.push(lowered),
            Ok(None) => {}
            Err(LoweringError::Missing(error)) => {
                let mut diagnostic =
                    missing_semantic_fact_diagnostic(ast, error.node, &error.message);
                if let Some(suggestion) = error.suggestion {
                    // A form that project emission lowers is named in user terms.
                    let mut replaced = (*diagnostic).clone();
                    replaced.message = error.message.into();
                    replaced.suggestion = Some(suggestion.into());
                    diagnostic = Arc::new(replaced);
                }
                diagnostics.push(diagnostic);
            }
            Err(LoweringError::Join(error)) => {
                diagnostics.push(missing_semantic_fact_diagnostic(
                    ast,
                    error.node,
                    &error.message,
                ));
            }
            Err(other) => return Err(other),
        }
    }
    if !diagnostics.is_empty() {
        return Ok(Arc::new(IrResult {
            ir: None,
            diagnostics,
        }));
    }
    Ok(Arc::new(IrResult {
        ir: Some(Arc::new(ScriptIR { definitions })),
        diagnostics: Vec::new(),
    }))
}

/// py: `ir/builder.py:168`: lower one supported declaration.
pub fn _lower_definition(
    ast: &Ast,
    definition: Definition,
    semantic_model: &Arc<SemanticModel>,
) -> Lowered<Option<DefinitionIR>> {
    let kind = ast.kind(definition.raw());
    let has_parameters =
        matches!(definition, Definition::QueryDef(id) if !ast.get(id).parameters.is_empty());
    if !_KNOWN_DEFINITIONS.contains(&kind) || has_parameters {
        // Header parameters exist only in explicit-module projects.
        return Err(missing(definition.raw(), "supported definition"));
    }
    Ok(Some(match definition {
        Definition::SetRelationDef(id) => {
            return Err(missing(ast.get(id).body.raw(), "set-operation lowering"));
        }
        Definition::TypeDef(id) => DefinitionIR::TypeIR(_lower_type(ast, id, semantic_model)?),
        Definition::EnumDef(id) => {
            let node = ast.get(id);
            DefinitionIR::EnumIR(Arc::new(EnumIR {
                symbol: _symbol(SymbolNamespace::Type, &node.name),
                name: node.name.clone(),
                members: node.members.clone(),
                span: lower_span(&node.span),
            }))
        }
        Definition::ShapeDef(id) => DefinitionIR::ShapeIR(_lower_shape(ast, id, semantic_model)?),
        Definition::ConstraintDef(id) => {
            _lower_callable(ast, CallableDefinition::ConstraintDef(id), semantic_model)?
        }
        Definition::DeriveDef(id) => {
            _lower_callable(ast, CallableDefinition::DeriveDef(id), semantic_model)?
        }
        Definition::SourceDef(id) => {
            DefinitionIR::SourceIR(_lower_source(ast, id, semantic_model)?)
        }
        Definition::TableDef(id) => {
            lower_derived(ast, TableDefOrQueryDef::TableDef(id), semantic_model)?
        }
        Definition::QueryDef(id) => {
            lower_derived(ast, TableDefOrQueryDef::QueryDef(id), semantic_model)?
        }
        _ => return Ok(None),
    }))
}

fn lower_derived(
    ast: &Ast,
    key: DerivedRelation,
    semantic_model: &Arc<SemanticModel>,
) -> Lowered<DefinitionIR> {
    let definition = Derived::of(ast, key);
    Ok(DefinitionIR::RelationIR(_lower_relation(
        ast,
        &definition,
        semantic_model,
    )?))
}

/// py: `ir/builder.py:203`
pub fn _lower_type(
    ast: &Ast,
    definition: Id<TypeDef>,
    semantic_model: &SemanticModel,
) -> Lowered<Arc<TypeIR>> {
    let node = ast.get(definition);
    _require_type_facts(node.base, semantic_model)?;
    Ok(Arc::new(TypeIR {
        symbol: _symbol(SymbolNamespace::Type, &node.name),
        name: node.name.clone(),
        declared_type: lower_type_ref(ast, node.base, semantic_model),
        canonical_type: lower_canonical_type_ref(ast, node.base, semantic_model),
        span: lower_span(&node.span),
    }))
}

/// py: `ir/builder.py:219`
pub fn _lower_shape(
    ast: &Ast,
    definition: Id<ShapeDef>,
    semantic_model: &Arc<SemanticModel>,
) -> Lowered<Arc<ShapeIR>> {
    let node = ast.get(definition);
    let symbol = _symbol(SymbolNamespace::Type, &node.name);
    let field_environment = _shape_fields(ast, definition, semantic_model)?;
    let items = node
        .items
        .iter()
        .map(|item| _lower_shape_item(ast, *item, semantic_model, &field_environment, &symbol))
        .collect::<Lowered<Vec<_>>>()?;
    Ok(Arc::new(ShapeIR {
        symbol,
        name: node.name.clone(),
        fields: items
            .iter()
            .filter_map(|item| match item {
                ShapeItemIR::ShapeFieldIR(field) => Some(field.clone()),
                _ => None,
            })
            .collect(),
        items,
        span: lower_span(&node.span),
    }))
}

/// py: `ir/builder.py:245`
pub fn _lower_shape_item(
    ast: &Ast,
    item: ShapeItem,
    semantic_model: &Arc<SemanticModel>,
    fields: &IndexMap<String, Arc<RowField>>,
    field_owner: &Arc<SymbolId>,
) -> Lowered<ShapeItemIR> {
    let lower = |expression: Expr| {
        _require_lowered_expression(
            ast,
            expression,
            semantic_model,
            Fields::Known(fields),
            field_owner,
            None,
            None,
            None,
            None,
        )
    };
    Ok(match item {
        ShapeItem::FieldDef(id) => {
            let node = ast.get(id);
            _require_type_facts(node.type_expr, semantic_model)?;
            let type_ref = lower_type_ref(ast, node.type_expr, semantic_model);
            let derive = match node.derive_expression {
                None => None,
                Some(expression) => Some(Arc::new(ShapeFieldDeriveIR {
                    expression: lower(expression)?,
                    span: lower_span(pietto_semantic::py::span(ast, expression.raw())),
                })),
            };
            ShapeItemIR::ShapeFieldIR(Arc::new(ShapeFieldIR {
                name: node.name.clone(),
                nullability: type_ref.nullability,
                type_ref,
                derive,
                span: lower_span(&node.span),
            }))
        }
        ShapeItem::CheckDef(id) => {
            let node = ast.get(id);
            ShapeItemIR::ShapeCheckIR(Arc::new(ShapeCheckIR {
                name: node.name.clone(),
                expression: lower(node.expression)?,
                span: lower_span(&node.span),
            }))
        }
        ShapeItem::UniqueDef(id) => {
            let node = ast.get(id);
            ShapeItemIR::ShapeUniqueIR(Arc::new(ShapeUniqueIR {
                name: node.name.clone(),
                fields: node.field_names.clone(),
                span: lower_span(&node.span),
            }))
        }
        ShapeItem::IndexDef(id) => {
            let node = ast.get(id);
            let predicate = node.predicate.map(lower).transpose()?;
            ShapeItemIR::ShapeIndexIR(Arc::new(ShapeIndexIR {
                name: node.name.clone(),
                fields: node.field_names.clone(),
                predicate,
                span: lower_span(&node.span),
            }))
        }
    })
}

/// py: `ir/builder.py:310`: the analyzed shape field environment for expression lowering.
pub fn _shape_fields(
    ast: &Ast,
    definition: Id<ShapeDef>,
    semantic_model: &SemanticModel,
) -> Lowered<IndexMap<String, Arc<RowField>>> {
    let mut fields = IndexMap::new();
    for field in ast.get(definition).fields() {
        let node = ast.get(field);
        if fields.contains_key(&node.name) {
            continue;
        }
        _require_type_facts(node.type_expr, semantic_model)?;
        fields.insert(
            node.name.clone(),
            Arc::new(RowField {
                name: node.name.clone(),
                resolved_type: semantic_model.type_resolutions[&node.type_expr].clone(),
                nullability: semantic_model.type_nullability[&node.type_expr],
                definition: Some(field),
                elements: None,
                digits: declared_digits(ast, node.type_expr, &semantic_model.type_resolutions),
            }),
        );
    }
    Ok(fields)
}

/// The name, parameters, return type, body and span of a `def`-style callable.
fn callable_parts(
    ast: &Ast,
    definition: CallableDefinition,
) -> (&str, &[Id<Parameter>], Id<TypeExpr>, Expr, &Span) {
    match definition {
        CallableDefinition::ConstraintDef(id) => {
            let node = ast.get(id);
            (
                &node.name,
                &node.parameters,
                node.return_type,
                node.body,
                &node.span,
            )
        }
        CallableDefinition::DeriveDef(id) => {
            let node = ast.get(id);
            (
                &node.name,
                &node.parameters,
                node.return_type,
                node.body,
                &node.span,
            )
        }
    }
}

/// py: `ir/builder.py:330`
pub fn _lower_callable(
    ast: &Ast,
    definition: CallableDefinition,
    semantic_model: &Arc<SemanticModel>,
) -> Lowered<DefinitionIR> {
    let (name, parameters, return_type, body, span) = callable_parts(ast, definition);
    let symbol = _symbol(SymbolNamespace::Callable, name);
    let parameters = parameters
        .iter()
        .map(|parameter| _lower_parameter(ast, *parameter, semantic_model))
        .collect::<Lowered<Vec<_>>>()?;
    _require_type_facts(return_type, semantic_model)?;
    let fields = _callable_fields(ast, definition, semantic_model)?;
    let body = _require_lowered_expression(
        ast,
        body,
        semantic_model,
        Fields::Known(&fields),
        &symbol,
        None,
        None,
        None,
        None,
    )?;
    let return_type = lower_type_ref(ast, return_type, semantic_model);
    let span = lower_span(span);
    Ok(match definition {
        CallableDefinition::ConstraintDef(_) => {
            DefinitionIR::ConstraintIR(Arc::new(ConstraintIR {
                symbol,
                name: name.to_owned(),
                parameters,
                return_type,
                body,
                span,
            }))
        }
        CallableDefinition::DeriveDef(_) => DefinitionIR::DeriveIR(Arc::new(DeriveIR {
            symbol,
            name: name.to_owned(),
            parameters,
            return_type,
            body,
            span,
        })),
    })
}

/// py: `ir/builder.py:369`
pub fn _lower_parameter(
    ast: &Ast,
    parameter: Id<Parameter>,
    semantic_model: &SemanticModel,
) -> Lowered<Arc<ParameterIR>> {
    let node = ast.get(parameter);
    _require_type_facts(node.r#type, semantic_model)?;
    Ok(Arc::new(ParameterIR {
        name: node.name.clone(),
        type_ref: lower_type_ref(ast, node.r#type, semantic_model),
        span: lower_span(&node.span),
    }))
}

/// py: `ir/builder.py:383`: the analyzed parameter environment for expression lowering.
pub fn _callable_fields(
    ast: &Ast,
    definition: CallableDefinition,
    semantic_model: &SemanticModel,
) -> Lowered<IndexMap<String, Arc<RowField>>> {
    let (_, parameters, _, _, _) = callable_parts(ast, definition);
    let mut fields = IndexMap::new();
    for parameter in parameters {
        let node = ast.get(*parameter);
        if fields.contains_key(&node.name) {
            continue;
        }
        _require_type_facts(node.r#type, semantic_model)?;
        fields.insert(
            node.name.clone(),
            Arc::new(RowField {
                name: node.name.clone(),
                resolved_type: semantic_model.type_expansions[&node.r#type].clone(),
                nullability: semantic_model.type_nullability[&node.r#type],
                definition: None,
                elements: None,
                digits: Default::default(),
            }),
        );
    }
    Ok(fields)
}

/// py: `ir/builder.py:402`
pub fn _lower_source(
    ast: &Ast,
    definition: Id<SourceDef>,
    semantic_model: &SemanticModel,
) -> Lowered<Arc<SourceIR>> {
    let node = ast.get(definition);
    let Some(schema) = semantic_model.source_row_schemas.get(&definition) else {
        return Err(missing(definition.raw(), "source row schema"));
    };
    let mut shape_symbol = None;
    if let Some(shape_name) = &node.shape_name {
        let Some(Definition::ShapeDef(shape)) = semantic_model.type_symbols.get(shape_name) else {
            return Err(missing(definition.raw(), "resolved source shape"));
        };
        shape_symbol = Some(_symbol(SymbolNamespace::Type, &ast.get(*shape).name));
    }
    Ok(Arc::new(SourceIR {
        symbol: _symbol(SymbolNamespace::Relation, &node.name),
        name: node.name.clone(),
        shape_symbol,
        row_schema: lower_row_schema(ast, schema, semantic_model),
        connector: _lower_connector(ast, definition)?,
        span: lower_span(&node.span),
    }))
}

/// py: `ir/builder.py:429`: a semantically validated connector call as static metadata.
pub fn _lower_connector(ast: &Ast, definition: Id<SourceDef>) -> Lowered<Arc<ConnectorIR>> {
    let Expr::CallExpr(connector) = ast.get(definition).connector else {
        return Err(missing(definition.raw(), "static source connector call"));
    };
    let call = ast.get(connector);
    let mut arguments = Vec::new();
    for argument in &call.arguments {
        let Expr::LiteralExpr(literal) = argument else {
            return Err(missing(definition.raw(), "static connector argument"));
        };
        arguments.push(static_value(&ast.get(*literal).value));
    }
    let name = match call.callee {
        NameOrDotted::NameExpr(id) => ast.get(id).name.clone(),
        NameOrDotted::DottedNameExpr(id) => ast.get(id).parts.join("."),
    };
    Ok(Arc::new(ConnectorIR {
        name,
        arguments,
        span: lower_span(&call.span),
    }))
}

/// py: `ir/builder.py:456`: lower one minimal table or query from existing semantic facts.
pub fn _lower_relation(
    ast: &Ast,
    definition: &Derived<'_>,
    semantic_model: &Arc<SemanticModel>,
) -> Lowered<Arc<RelationIR>> {
    let key = definition.key;
    if let Some(distinct) = definition.distinct_clause
        && pietto_semantic::_flat_relational_admission::single_file_distinct(
            ast,
            key,
            semantic_model,
        ) != Some(Ok(()))
    {
        return Err(missing(distinct.raw(), "DISTINCT lowering"));
    }
    let join_info = join_relation_facts(ast, key, semantic_model)?;
    let Some(target) = semantic_model.from_resolutions.get(&definition.from_clause) else {
        return Err(missing(
            definition.from_clause.raw(),
            "resolved relation input",
        ));
    };
    let Some(schema) = semantic_model.relation_row_schemas.get(&key) else {
        return Err(missing(key.raw(), "relation row schema"));
    };
    let input_schema = match &join_info {
        None => _relation_schema(target, semantic_model)?,
        Some(info) => info.row_schema.clone(),
    };
    let target_symbol = _symbol(SymbolNamespace::Relation, relation_name(ast, target));
    let row_schema = lower_row_schema(ast, schema, semantic_model);
    let output_fields: IndexMap<String, Arc<RowFieldIR>> = row_schema
        .fields
        .iter()
        .map(|field| (field.name.clone(), field.clone()))
        .collect();
    let let_expansions = _let_expansions(ast, definition, semantic_model);
    let mut join_reads = join_info.as_ref().map(|info| {
        Arc::new(JoinReads {
            inputs: lower_join_inputs(ast, key, info),
            field_reads: info.field_reads.clone(),
            output_aliases: None,
        })
    });
    let joins = match (&join_info, &join_reads) {
        (Some(info), Some(reads)) => lower_joins(ast, info, &|expression| {
            _require_lowered_expression(
                ast,
                expression,
                semantic_model,
                Fields::Known(&EMPTY_FIELDS),
                &target_symbol,
                None,
                None,
                None,
                Some(reads),
            )
        })?,
        _ => Vec::new(),
    };
    let field_qualifier = definition.field_qualifier(ast);
    let input_fields = Fields::Known(&input_schema.fields);

    let mut filter_ir = None;
    if let Some(where_clause) = definition.where_clause {
        let clause = ast.get(where_clause);
        let expression = _require_lowered_expression(
            ast,
            clause.expression,
            semantic_model,
            input_fields,
            &target_symbol,
            Some(field_qualifier),
            Some(&let_expansions),
            None,
            join_reads.as_ref(),
        )?;
        filter_ir = Some(Arc::new(FilterIR {
            expression,
            span: lower_span(&clause.span),
        }));
    }

    let group_keys = _lower_group_keys(
        ast,
        definition,
        semantic_model,
        &input_schema,
        &target_symbol,
        field_qualifier,
        &let_expansions,
        join_reads.as_ref(),
    )?;
    let projections = _lower_projections(
        ast,
        definition,
        semantic_model,
        &input_schema,
        &target_symbol,
        &output_fields,
        &group_keys,
        &let_expansions,
        join_reads.as_ref(),
    )?;
    let namespace = semantic_model.named_window_namespaces.get(&key);
    if !definition.named_windows.is_empty() && namespace.is_none() {
        return Err(missing(key.raw(), "resolved named window namespace"));
    }
    let window_input_expressions = if definition.group_by_clause.is_none() {
        IndexMap::new()
    } else {
        let selected: Vec<Arc<ProjectionIR>> = projections
            .iter()
            .filter(|projection| {
                !matches!(
                    projection.expression,
                    ExpressionIR::WindowCallIR(_) | ExpressionIR::AggregateWindowCallIR(_)
                )
            })
            .cloned()
            .collect();
        _grouped_window_input_expressions(
            ast,
            &selected,
            &group_keys,
            &input_schema,
            &target_symbol,
            field_qualifier,
            &let_expansions,
            join_reads.as_ref(),
        )?
    };
    if let Some(reads) = &join_reads {
        let mut counts: IndexMap<&str, usize> = IndexMap::new();
        for projection in &projections {
            if let Some(name) = &projection.name {
                *counts.entry(name.as_str()).or_insert(0) += 1;
            }
        }
        let mut aliases = IndexMap::new();
        for projection in &projections {
            if let Some(name) = &projection.name
                && counts[name.as_str()] == 1
            {
                aliases.insert(name.clone(), projection.expression.value_type().clone());
            }
        }
        join_reads = Some(Arc::new(JoinReads {
            output_aliases: Some(aliases),
            ..(**reads).clone()
        }));
    }
    let order_by = _lower_order_by(
        ast,
        definition,
        semantic_model,
        &input_schema,
        &target_symbol,
        &projections,
        &group_keys,
        &let_expansions,
        join_reads.as_ref(),
    )?;
    let limit = _lower_limit(ast, definition)?;
    let result_predicate = _lower_result_predicate(
        ast,
        definition,
        semantic_model,
        &input_schema,
        &target_symbol,
        &let_expansions,
        join_reads.as_ref(),
    )?;
    let mut qualify = None;
    if let Some(qualify_clause) = definition.qualify_clause {
        let clause = ast.get(qualify_clause);
        let unknown = UnknownRowFields::new(
            &projections
                .iter()
                .filter_map(|item| item.name.clone().filter(|name| !name.is_empty()))
                .collect::<BTreeSet<_>>(),
        );
        let fields = if join_reads.is_none() && input_schema.is_unknown {
            Fields::Unknown(&unknown)
        } else {
            input_fields
        };
        let expression = _require_lowered_expression(
            ast,
            clause.expression,
            semantic_model,
            fields,
            &target_symbol,
            Some(field_qualifier),
            Some(&let_expansions),
            Some(&window_input_expressions),
            join_reads.as_ref(),
        )?;
        qualify = Some(Arc::new(QualifyIR {
            expression,
            span: lower_span(&clause.span),
        }));
    }
    let named_windows = match namespace {
        None => Vec::new(),
        Some(namespace) => {
            let reads = join_reads
                .as_ref()
                .map(|reads| crate::py::JoinReadsOrAnyReads::JoinReads(reads.clone()));
            lower_named_window_declarations(
                ast,
                namespace,
                semantic_model,
                Env {
                    fields: input_fields,
                    field_owner: Some(&target_symbol),
                    field_qualifier: Some(field_qualifier),
                    let_expansions: &let_expansions,
                    join_reads: reads.as_ref(),
                    window_inputs: &window_input_expressions,
                },
            )?
        }
    };
    let from = ast.get(definition.from_clause);
    let relation = RelationIR {
        symbol: _symbol(SymbolNamespace::Relation, definition.name),
        name: definition.name.to_owned(),
        kind: if definition.is_table {
            RelationKindIR::Table
        } else {
            RelationKindIR::Query
        },
        source: Arc::new(RelationSourceIR {
            target: target_symbol.clone(),
            name: field_qualifier.to_owned(),
            span: lower_span(&from.span),
        }),
        filter: filter_ir,
        distinct: definition
            .distinct_clause
            .map(|id| lower_span(&ast.get(id).span)),
        projections,
        row_schema,
        span: lower_span(definition.span),
        order_by,
        limit,
        group_keys,
        grouping_sets: sets_of(ast, definition.group_by_clause),
        result_predicate,
        qualify,
        named_windows,
        inputs: join_reads
            .as_ref()
            .map_or_else(Vec::new, |reads| reads.inputs.clone()),
        joins,
        set: _lower_set(ast, definition, semantic_model)?,
    };
    report_join_invariants(ast, key, relation.__post_init__())?;
    Ok(Arc::new(relation))
}

/// The set operation that a relation of a single file stands for.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn _lower_set(
    ast: &Ast,
    definition: &Derived<'_>,
    semantic_model: &SemanticModel,
) -> Lowered<Option<Arc<SetIR>>> {
    let from = semantic_model.from_resolutions.get(&definition.from_clause);
    let Some(SourceDefOrTableDefOrQueryDef::SourceDef(source)) = from else {
        return Ok(None);
    };
    let Some(set) = semantic_model.set_inputs.get(source) else {
        return Ok(None);
    };
    let operands = set.operands.iter().map(|operand| {
        let name = operand.name.raw();
        let Some(relation) = &operand.relation else {
            return Err(missing(name, "resolved set operand"));
        };
        let spelling = match relation {
            SourceDefOrTableDefOrQueryDef::SourceDef(id) => &ast.get(*id).name,
            SourceDefOrTableDefOrQueryDef::TableDef(id) => &ast.get(*id).name,
            SourceDefOrTableDefOrQueryDef::QueryDef(id) => &ast.get(*id).name,
        };
        let schema = _relation_schema(relation, semantic_model)?;
        // `lower_row_schema` leaves the alias of a renamed column as its canonical type.
        let column = |field: &RowField| RowFieldIR {
            name: field.name.clone(),
            type_ref: lower_value_type(ast, &_field_value_type(field), semantic_model),
            nullability: _lower_nullability(field.nullability),
            span: None,
        };
        Ok(SetOperandIR {
            source: Arc::new(RelationSourceIR {
                target: _symbol(SymbolNamespace::Relation, spelling),
                name: spelling.clone(),
                span: lower_span(&ast.get(operand.name).span),
            }),
            columns: (schema.fields.values().enumerate())
                .map(|(place, field)| (!operand.nulls.contains(&place)).then(|| column(field)))
                .collect(),
        })
    });
    Ok(Some(Arc::new(SetIR {
        kind: match set.kind {
            SetOperationKind::Union => SetKindIR::Union,
            SetOperationKind::Intersect => SetKindIR::Intersect,
            SetOperationKind::Except => SetKindIR::Except,
            SetOperationKind::RecursiveUnion => SetKindIR::RecursiveUnion,
        },
        distinct: set.quantifier == SetOperationQuantifier::Distinct,
        operands: operands.collect::<Lowered<_>>()?,
    })))
}

/// py: `ir/builder.py:669`: accepted unique GROUP BY keys from semantic row facts.
pub fn _lower_group_keys(
    ast: &Ast,
    definition: &Derived<'_>,
    semantic_model: &Arc<SemanticModel>,
    input_schema: &RowSchema,
    target_symbol: &Arc<SymbolId>,
    field_qualifier: &str,
    let_expansions: &LetExpansions,
    join_reads: Option<&Arc<JoinReads>>,
) -> Lowered<Vec<ExpressionIR>> {
    let Some(clause) = definition.group_by_clause else {
        return Ok(Vec::new());
    };
    if join_reads.is_none() && input_schema.is_unknown {
        if !sets_of(ast, Some(clause)).is_empty() {
            let name = &target_symbol.name;
            let suggestion = format!("give each source that {name} reads a shape");
            return Err(LoweringError::Missing(_MissingSemanticFact {
                node: clause.raw(),
                message: format!(
                    "SQL of subtotals over {name}, whose fields are not known, is not available; \
                     {suggestion}"
                ),
                suggestion: Some(suggestion),
            }));
        }
        return Ok(Vec::new());
    }
    let mut group_keys = Vec::new();
    let mut seen_identities: Vec<Option<Arc<FieldId>>> = Vec::new();
    for item in &ast.get(clause).items {
        let item_key = ast.get(*item).key;
        let value = match item_key {
            NameOrDotted::NameExpr(id) => let_expansions.get(&ast.get(id).name).copied(),
            NameOrDotted::DottedNameExpr(_) => None,
        };
        if let Some(value) = value
            && !matches!(value, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
        {
            group_keys.push(held(_require_lowered_expression(
                ast,
                value,
                semantic_model,
                Fields::Known(&input_schema.fields),
                target_symbol,
                Some(field_qualifier),
                Some(let_expansions),
                None,
                join_reads,
            )?));
            continue;
        }
        let effective_key =
            _effective_group_key_expression(ast, item_key, let_expansions, &BTreeSet::new());
        let key = match join_reads {
            Some(reads) => reads.group_key_ref(ast, effective_key, semantic_model, input_schema)?,
            None => {
                let Some(field) =
                    _group_key_field(ast, effective_key, input_schema, field_qualifier)
                else {
                    continue;
                };
                lower_group_key_ref(ast, effective_key, semantic_model, &field, target_symbol)
            }
        };
        if !seen_identities.contains(&key.field) {
            seen_identities.push(key.field.clone());
            group_keys.push(ExpressionIR::FieldRefIR(key));
        }
    }
    Ok(group_keys)
}

/// py: `ir/builder.py:733`
pub fn _effective_group_key_expression(
    ast: &Ast,
    expression: NameOrDotted,
    let_expansions: &LetExpansions,
    let_stack: &BTreeSet<String>,
) -> NameOrDotted {
    let NameOrDotted::NameExpr(id) = expression else {
        return expression;
    };
    let name = &ast.get(id).name;
    let Some(expanded) = let_expansions.get(name) else {
        return expression;
    };
    if let_stack.contains(name) {
        return expression;
    }
    match *expanded {
        Expr::DottedNameExpr(dotted) => NameOrDotted::DottedNameExpr(dotted),
        Expr::NameExpr(inner) => {
            let mut stack = let_stack.clone();
            stack.insert(name.clone());
            _effective_group_key_expression(
                ast,
                NameOrDotted::NameExpr(inner),
                let_expansions,
                &stack,
            )
        }
        _ => expression,
    }
}

/// py: `ir/builder.py:758`: one syntactic GROUP BY key against the sole relation input.
pub fn _group_key_field(
    ast: &Ast,
    expression: NameOrDotted,
    input_schema: &RowSchema,
    field_qualifier: &str,
) -> Option<Arc<RowField>> {
    match expression {
        NameOrDotted::NameExpr(id) => input_schema.fields.get(&ast.get(id).name).cloned(),
        NameOrDotted::DottedNameExpr(id) => {
            let parts = &ast.get(id).parts;
            (parts.len() == 2 && parts[0] == field_qualifier)
                .then(|| input_schema.fields.get(&parts[1]).cloned())
                .flatten()
        }
    }
}

/// py: `ir/builder.py:773`: input-scope or grouped result-scope sorting expressions.
pub fn _lower_order_by(
    ast: &Ast,
    definition: &Derived<'_>,
    semantic_model: &Arc<SemanticModel>,
    input_schema: &RowSchema,
    target_symbol: &Arc<SymbolId>,
    projections: &[Arc<ProjectionIR>],
    group_keys: &[ExpressionIR],
    let_expansions: &LetExpansions,
    join_reads: Option<&Arc<JoinReads>>,
) -> Lowered<Vec<Arc<OrderItemIR>>> {
    let Some(clause) = definition.order_by_clause else {
        return Ok(Vec::new());
    };
    let field_qualifier = definition.field_qualifier(ast);
    if definition.group_by_clause.is_some() {
        return _lower_grouped_order_by(
            ast,
            definition,
            input_schema,
            target_symbol,
            field_qualifier,
            projections,
            group_keys,
            let_expansions,
            join_reads,
        );
    }
    let unknown = UnknownRowFields::default();
    let mut order_by = Vec::new();
    for item in &ast.get(clause).items {
        let item = ast.get(*item);
        let expression = match _selected_order_expression(
            ast,
            item.expression,
            projections,
            input_schema,
            let_expansions,
            join_reads,
        ) {
            Some(expression) => expression,
            None => _require_lowered_expression(
                ast,
                item.expression,
                semantic_model,
                if join_reads.is_none() && input_schema.is_unknown {
                    Fields::Unknown(&unknown)
                } else {
                    Fields::Known(&input_schema.fields)
                },
                target_symbol,
                Some(field_qualifier),
                Some(let_expansions),
                None,
                join_reads,
            )?,
        };
        order_by.push(Arc::new(OrderItemIR {
            expression,
            direction: _lower_order_direction(item.direction.as_deref())?,
            nulls_first: item.null_order().is_first(),
            span: lower_span(&item.span),
        }));
    }
    Ok(order_by)
}

/// py: `ir/builder.py:839`: the selected expression an ungrouped ORDER BY key named alone reads.
pub fn _selected_order_expression(
    ast: &Ast,
    expression: Expr,
    projections: &[Arc<ProjectionIR>],
    input_schema: &RowSchema,
    let_expansions: &LetExpansions,
    join_reads: Option<&Arc<JoinReads>>,
) -> Option<ExpressionIR> {
    let Expr::NameExpr(id) = expression else {
        return None;
    };
    let name = &ast.get(id).name;
    if let_expansions.contains_key(name)
        || (input_schema.is_unknown && join_reads.is_some())
        || match join_reads {
            Some(reads) => reads.field_reads.contains_key(&expression),
            None => input_schema.fields.contains_key(name),
        }
    {
        return None;
    }
    for projection in projections {
        if projection.name.as_ref() != Some(name) {
            continue;
        }
        if input_schema.is_unknown
            || matches!(
                projection.expression,
                ExpressionIR::WindowCallIR(_) | ExpressionIR::AggregateWindowCallIR(_)
            )
        {
            return Some(ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
                name: name.clone(),
                qualifier: Vec::new(),
                field: None,
                span: lower_span(&ast.get(id).span),
                value_type: projection.expression.value_type().clone(),
            })));
        }
        return Some(projection.expression.clone());
    }
    None
}

/// py: `ir/builder.py:883`
pub fn _lower_grouped_order_by(
    ast: &Ast,
    definition: &Derived<'_>,
    input_schema: &RowSchema,
    field_owner: &Arc<SymbolId>,
    field_qualifier: &str,
    projections: &[Arc<ProjectionIR>],
    group_keys: &[ExpressionIR],
    let_expansions: &LetExpansions,
    join_reads: Option<&Arc<JoinReads>>,
) -> Lowered<Vec<Arc<OrderItemIR>>> {
    let Some(clause) = definition.order_by_clause else {
        return Ok(Vec::new());
    };
    let output_expressions = _grouped_order_output_expressions(projections, group_keys);
    let mut order_by = Vec::new();
    for item in &ast.get(clause).items {
        let item = ast.get(*item);
        let Expr::NameExpr(name) = item.expression else {
            return Err(missing(item.expression.raw(), "grouped order output"));
        };
        let expression = match output_expressions.get(&ast.get(name).name) {
            Some(scoped) => Some(scoped.expression.clone()),
            None => _grouped_order_let_expression(
                ast,
                name,
                &output_expressions,
                input_schema,
                field_owner,
                field_qualifier,
                let_expansions,
                join_reads,
            )?,
        };
        let Some(expression) = expression else {
            return Err(missing(item.expression.raw(), "grouped order output"));
        };
        order_by.push(Arc::new(OrderItemIR {
            expression,
            direction: _lower_order_direction(item.direction.as_deref())?,
            nulls_first: item.null_order().is_first(),
            span: lower_span(&item.span),
        }));
    }
    Ok(order_by)
}

/// py: `ir/builder.py:931`
pub fn _grouped_order_output_expressions(
    projections: &[Arc<ProjectionIR>],
    group_keys: &[ExpressionIR],
) -> IndexMap<String, Arc<_GroupedOrderExpression>> {
    let group_key_fields: Vec<&Arc<FieldId>> = group_keys
        .iter()
        .filter_map(|key| match key {
            ExpressionIR::FieldRefIR(field) => field.field.as_ref(),
            _ => None,
        })
        .collect();
    let in_key_fields = |field: &Option<Arc<FieldId>>| {
        field
            .as_ref()
            .is_some_and(|field| group_key_fields.contains(&field))
    };
    let mut output_expressions: IndexMap<String, Arc<_GroupedOrderExpression>> = IndexMap::new();
    for projection in projections {
        let Some(name) = &projection.name else {
            continue;
        };
        if output_expressions.contains_key(name) {
            continue;
        }
        let expression = &projection.expression;
        // A key field keeps its identity also when the output is the key
        // itself, as a selected `let` name that renames it lowers.
        if let ExpressionIR::FieldRefIR(field) = expression
            && in_key_fields(&field.field)
        {
            output_expressions.insert(
                name.clone(),
                Arc::new(_GroupedOrderExpression {
                    expression: expression.clone(),
                    field_identity: field.field.clone(),
                }),
            );
            continue;
        }
        let leaves = aggregate_composition_leaves(expression, group_keys);
        let composed = !matches!(expression, ExpressionIR::FieldRefIR(_))
            && leaves.as_ref().is_some_and(|leaves| {
                leaves.iter().all(|leaf| {
                    matches!(leaf, ExpressionIR::AggregateCallIR(_) | ExpressionIR::LiteralIR(_))
                        || matches!(leaf, ExpressionIR::FieldRefIR(field) if in_key_fields(&field.field))
                        || group_keys.contains(leaf)
                })
            });
        if group_keys.contains(expression) || composed {
            output_expressions.insert(
                name.clone(),
                Arc::new(_GroupedOrderExpression {
                    expression: expression.clone(),
                    field_identity: None,
                }),
            );
            continue;
        }
        if matches!(
            expression,
            ExpressionIR::WindowCallIR(_) | ExpressionIR::AggregateWindowCallIR(_)
        ) {
            output_expressions.insert(
                name.clone(),
                Arc::new(_GroupedOrderExpression {
                    expression: ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
                        name: name.clone(),
                        qualifier: Vec::new(),
                        field: None,
                        span: projection.span.clone(),
                        value_type: expression.value_type().clone(),
                    })),
                    field_identity: None,
                }),
            );
        }
    }
    output_expressions
}

/// The identity of the field a `let:` name's effective name or dotted name reads.
fn let_field_identity(
    ast: &Ast,
    effective: NameOrDotted,
    input_schema: &RowSchema,
    field_owner: &Arc<SymbolId>,
    field_qualifier: &str,
    join_reads: Option<&Arc<JoinReads>>,
) -> Lowered<Option<Arc<FieldId>>> {
    if let Some(reads) = join_reads {
        return reads.field_id(name_or_dotted_expr(effective)).map(Some);
    }
    Ok(
        _group_key_field(ast, effective, input_schema, field_qualifier).map(|field| {
            Arc::new(FieldId {
                owner: Some(field_owner.clone()),
                name: field.name.clone(),
                input: None,
            })
        }),
    )
}

/// py: `ir/builder.py:985`: grouped window names mapped to selected underlying expression IR.
pub fn _grouped_window_input_expressions(
    ast: &Ast,
    projections: &[Arc<ProjectionIR>],
    group_keys: &[ExpressionIR],
    input_schema: &RowSchema,
    field_owner: &Arc<SymbolId>,
    field_qualifier: &str,
    let_expansions: &LetExpansions,
    join_reads: Option<&Arc<JoinReads>>,
) -> Lowered<WindowInputs> {
    let outputs = _grouped_order_output_expressions(projections, group_keys);
    let mut window_inputs: WindowInputs = outputs
        .iter()
        .map(|(name, output)| (name.clone(), output.expression.clone()))
        .collect();
    for let_name in let_expansions.keys() {
        if window_inputs.contains_key(let_name) {
            continue;
        }
        let Some(effective) =
            _effective_field_let_name(ast, let_name, let_expansions, &BTreeSet::new())
        else {
            continue;
        };
        let Some(identity) = let_field_identity(
            ast,
            effective,
            input_schema,
            field_owner,
            field_qualifier,
            join_reads,
        )?
        else {
            continue;
        };
        if let Some(matched) = outputs
            .values()
            .find(|output| output.field_identity.as_ref() == Some(&identity))
        {
            window_inputs.insert(let_name.clone(), matched.expression.clone());
        }
    }
    Ok(window_inputs)
}

/// py: `ir/builder.py:1038`
pub fn _grouped_order_let_expression(
    ast: &Ast,
    expression: Id<pietto_ast::ast_nodes::NameExpr>,
    output_expressions: &IndexMap<String, Arc<_GroupedOrderExpression>>,
    input_schema: &RowSchema,
    field_owner: &Arc<SymbolId>,
    field_qualifier: &str,
    let_expansions: &LetExpansions,
    join_reads: Option<&Arc<JoinReads>>,
) -> Lowered<Option<ExpressionIR>> {
    if !let_expansions.contains_key(&ast.get(expression).name) {
        return Ok(None);
    }
    let Some(effective) =
        _effective_field_let_expression(ast, expression, let_expansions, &BTreeSet::new())
    else {
        return Ok(None);
    };
    let Some(identity) = let_field_identity(
        ast,
        effective,
        input_schema,
        field_owner,
        field_qualifier,
        join_reads,
    )?
    else {
        return Ok(None);
    };
    Ok(output_expressions
        .values()
        .find(|output| output.field_identity.as_ref() == Some(&identity))
        .map(|output| output.expression.clone()))
}

/// py: `ir/builder.py:1074`
pub fn _effective_field_let_expression(
    ast: &Ast,
    expression: Id<pietto_ast::ast_nodes::NameExpr>,
    let_expansions: &LetExpansions,
    let_stack: &BTreeSet<String>,
) -> Option<NameOrDotted> {
    let name = &ast.get(expression).name;
    if !let_expansions.contains_key(name) {
        return Some(NameOrDotted::NameExpr(expression));
    }
    _effective_field_let_name(ast, name, let_expansions, let_stack)
}

/// py: `ir/builder.py:1089`
pub fn _effective_field_let_name(
    ast: &Ast,
    name: &str,
    let_expansions: &LetExpansions,
    let_stack: &BTreeSet<String>,
) -> Option<NameOrDotted> {
    if let_stack.contains(name) {
        return None;
    }
    match *let_expansions.get(name)? {
        Expr::DottedNameExpr(dotted) => Some(NameOrDotted::DottedNameExpr(dotted)),
        Expr::NameExpr(inner) => {
            let inner_name = &ast.get(inner).name;
            if !let_expansions.contains_key(inner_name) {
                return Some(NameOrDotted::NameExpr(inner));
            }
            let mut stack = let_stack.clone();
            stack.insert(name.to_owned());
            _effective_field_let_name(ast, inner_name, let_expansions, &stack)
        }
        _ => None,
    }
}

/// py: `ir/builder.py:1114`
pub fn _lower_order_direction(direction: Option<&str>) -> Lowered<OrderDirectionIR> {
    order_direction(direction)
}

/// py: `ir/builder.py:1118`: one semantically validated static limit.
pub fn _lower_limit(ast: &Ast, definition: &Derived<'_>) -> Lowered<Option<Arc<LimitIR>>> {
    let Some(clause) = definition.limit_clause else {
        return Ok(None);
    };
    let expression = ast.get(clause).expression;
    let value = match expression {
        Expr::LiteralExpr(literal) => match &ast.get(literal).value {
            LiteralValue::Int(value) => value
                .decimal_unlimited()
                .parse::<i64>()
                .ok()
                .filter(|value| *value >= 0),
            _ => None,
        },
        _ => None,
    };
    let Some(value) = value else {
        return Err(missing(expression.raw(), "validated static relation limit"));
    };
    Ok(Some(Arc::new(LimitIR {
        value,
        span: lower_span(pietto_semantic::py::span(ast, expression.raw())),
    })))
}

/// py: `ir/builder.py:1137`
pub fn _lower_result_predicate(
    ast: &Ast,
    definition: &Derived<'_>,
    semantic_model: &Arc<SemanticModel>,
    input_schema: &RowSchema,
    target_symbol: &Arc<SymbolId>,
    let_expansions: &LetExpansions,
    join_reads: Option<&Arc<JoinReads>>,
) -> Lowered<Option<Arc<ResultPredicateIR>>> {
    let Some(clause) = definition.satisfying_clause else {
        return Ok(None);
    };
    let Some(predicate_info) = semantic_model.result_predicates.get(&definition.key) else {
        return Err(missing(
            clause.raw(),
            "validated satisfying result predicate",
        ));
    };
    let node = ast.get(clause);
    Ok(Some(Arc::new(ResultPredicateIR {
        expression: _lower_satisfying_expression(
            ast,
            node.expression,
            predicate_info,
            semantic_model,
            input_schema,
            target_symbol,
            definition.field_qualifier(ast),
            let_expansions,
            join_reads,
        )?,
        span: lower_span(&node.span),
    })))
}

/// py: `ir/builder.py:1170`
pub fn _lower_satisfying_expression(
    ast: &Ast,
    expression: Expr,
    predicate_info: &SatisfyingResultPredicateInfo,
    semantic_model: &Arc<SemanticModel>,
    input_schema: &RowSchema,
    target_symbol: &Arc<SymbolId>,
    field_qualifier: &str,
    let_expansions: &LetExpansions,
    join_reads: Option<&Arc<JoinReads>>,
) -> Lowered<ExpressionIR> {
    let output = |output_expression: Expr| {
        _require_lowered_expression(
            ast,
            output_expression,
            semantic_model,
            Fields::Known(&input_schema.fields),
            target_symbol,
            Some(field_qualifier),
            Some(let_expansions),
            None,
            join_reads,
        )
    };
    if let Expr::NameExpr(name) = expression {
        let Some(output_expression) = predicate_info.output_expressions.get(&ast.get(name).name)
        else {
            return Err(missing(expression.raw(), "satisfying output expression"));
        };
        return output(*output_expression);
    }
    if let Expr::CallExpr(call) = expression {
        let Some(output_expression) =
            _satisfying_aggregate_let_output_expression(ast, call, predicate_info, let_expansions)
        else {
            return Err(missing(
                expression.raw(),
                "supported satisfying aggregate let expression",
            ));
        };
        return output(output_expression);
    }
    let (span, value_type) =
        _satisfying_expression_common(ast, expression, predicate_info, semantic_model)?;
    let rec = |item: Expr| {
        _lower_satisfying_expression(
            ast,
            item,
            predicate_info,
            semantic_model,
            input_schema,
            target_symbol,
            field_qualifier,
            let_expansions,
            join_reads,
        )
    };
    match expression {
        Expr::LiteralExpr(literal) => Ok(ExpressionIR::LiteralIR(Arc::new(LiteralIR {
            value: static_value(&ast.get(literal).value.typed(&value_type.canonical_name)),
            span,
            value_type,
        }))),
        Expr::CastExpr(cast) => decimal_constant(ast, cast, &span, &value_type)
            .ok_or_else(|| missing(expression.raw(), "supported satisfying expression")),
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            let left = rec(node.left)?;
            let right = rec(node.right)?;
            Ok(ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
                left,
                operator: node.operator.clone(),
                right,
                span,
                value_type,
            })))
        }
        Expr::BinaryExpr(id) if matches!(ast.get(id).operator.as_str(), "and" | "or") => {
            let node = ast.get(id);
            let left = rec(node.left)?;
            let right = rec(node.right)?;
            Ok(ExpressionIR::BinaryIR(Arc::new(BinaryIR {
                left,
                operator: node.operator.clone(),
                right,
                span,
                value_type,
            })))
        }
        _ => Err(missing(expression.raw(), "supported satisfying expression")),
    }
}

/// py: `ir/builder.py:1281`
pub fn _satisfying_aggregate_let_output_expression(
    ast: &Ast,
    expression: Id<CallExpr>,
    predicate_info: &SatisfyingResultPredicateInfo,
    let_expansions: &LetExpansions,
) -> Option<Expr> {
    let function_name = semantic_aggregate_call_name(ast, Expr::CallExpr(expression))?;
    let arguments = &ast.get(expression).arguments;
    if arguments.len() != 1 {
        return None;
    }
    let argument = arguments[0];
    if !aggregate_argument_can_use_let_scope(ast, &function_name, argument, Some(let_expansions)) {
        return None;
    }
    // Python builds the expanded arguments as new nodes and compares them by value.
    // shortcut: a scratch copy of the arena holds them; thread `&mut Ast` if this shows up.
    let mut scratch = ast.clone();
    let effective_argument = effective_semantic_aggregate_argument_expression(
        &mut scratch,
        &function_name,
        argument,
        Some(let_expansions),
    );
    for output_expression in predicate_info.output_expressions.values() {
        let Expr::CallExpr(output_call) = *output_expression else {
            continue;
        };
        if semantic_aggregate_call_name(ast, *output_expression).as_deref()
            != Some(function_name.as_str())
        {
            continue;
        }
        let output_arguments = &ast.get(output_call).arguments;
        if output_arguments.len() != 1 {
            continue;
        }
        let output_argument = effective_semantic_aggregate_argument_expression(
            &mut scratch,
            &function_name,
            output_arguments[0],
            Some(let_expansions),
        );
        if ast_value_eq(&scratch, output_argument.raw(), effective_argument.raw()) {
            return Some(*output_expression);
        }
    }
    None
}

/// py: `ir/builder.py:1319`
pub fn _satisfying_expression_common(
    ast: &Ast,
    expression: Expr,
    predicate_info: &SatisfyingResultPredicateInfo,
    semantic_model: &SemanticModel,
) -> Lowered<(Arc<SourceSpan>, Arc<TypeRefIR>)> {
    let Some(value_type) = predicate_info.expression_value_types.get(&expression) else {
        return Err(missing(
            expression.raw(),
            "satisfying expression value type",
        ));
    };
    Ok((
        lower_span(pietto_semantic::py::span(ast, expression.raw())),
        lower_value_type(ast, value_type, semantic_model),
    ))
}

/// py: `ir/builder.py:1330`: the existing semantic row schema for a relation input.
pub fn _relation_schema(
    definition: &RelationDefinition,
    semantic_model: &SemanticModel,
) -> Lowered<Arc<RowSchema>> {
    let schema = match definition {
        SourceDefOrTableDefOrQueryDef::SourceDef(id) => semantic_model.source_row_schemas.get(id),
        SourceDefOrTableDefOrQueryDef::TableDef(id) => semantic_model
            .relation_row_schemas
            .get(&TableDefOrQueryDef::TableDef(*id)),
        SourceDefOrTableDefOrQueryDef::QueryDef(id) => semantic_model
            .relation_row_schemas
            .get(&TableDefOrQueryDef::QueryDef(*id)),
    };
    schema.cloned().ok_or_else(|| {
        let node = match definition {
            SourceDefOrTableDefOrQueryDef::SourceDef(id) => id.raw(),
            SourceDefOrTableDefOrQueryDef::TableDef(id) => id.raw(),
            SourceDefOrTableDefOrQueryDef::QueryDef(id) => id.raw(),
        };
        missing(node, "input relation row schema")
    })
}

/// py: `ir/builder.py:1345`: admitted relation-local let bindings for row-level IR expansion.
pub fn _let_expansions(
    ast: &Ast,
    definition: &Derived<'_>,
    semantic_model: &SemanticModel,
) -> LetExpansions {
    let Some(let_scope) = semantic_model.let_scopes.get(&definition.key) else {
        return LetExpansions::default();
    };
    (let_scope.bindings.iter())
        .map(|binding| ast.get(*binding))
        .filter(|binding| let_scope.value_types.contains_key(&binding.name))
        .map(|binding| (binding.name.clone(), binding.expression))
        .collect()
}

/// py: `ir/builder.py:1362`: projections with order-independent grouped window inputs.
pub fn _lower_projections(
    ast: &Ast,
    definition: &Derived<'_>,
    semantic_model: &Arc<SemanticModel>,
    input_schema: &RowSchema,
    target_symbol: &Arc<SymbolId>,
    output_fields: &IndexMap<String, Arc<RowFieldIR>>,
    group_keys: &[ExpressionIR],
    let_expansions: &LetExpansions,
    join_reads: Option<&Arc<JoinReads>>,
) -> Lowered<Vec<Arc<ProjectionIR>>> {
    let field_qualifier = definition.field_qualifier(ast);
    let project = |item: Id<SelectItem>, window_inputs: Option<&WindowInputs>| {
        _lower_projection(
            ast,
            item,
            semantic_model,
            input_schema,
            target_symbol,
            field_qualifier,
            output_fields,
            let_expansions,
            window_inputs,
            join_reads,
        )
    };
    if definition.group_by_clause.is_none() {
        return definition
            .select_items
            .iter()
            .map(|item| project(*item, None))
            .collect();
    }
    let is_window =
        |item: &Id<SelectItem>| matches!(ast.get(*item).expression, Expr::WindowExpr(_));
    let mut by_ordinal: Vec<Option<Arc<ProjectionIR>>> = vec![None; definition.select_items.len()];
    for (ordinal, item) in definition.select_items.iter().enumerate() {
        if !is_window(item) {
            by_ordinal[ordinal] = Some(project(*item, None)?);
        }
    }
    let selected: Vec<Arc<ProjectionIR>> = by_ordinal.iter().flatten().cloned().collect();
    let window_input_expressions = _grouped_window_input_expressions(
        ast,
        &selected,
        group_keys,
        input_schema,
        target_symbol,
        field_qualifier,
        let_expansions,
        join_reads,
    )?;
    for (ordinal, item) in definition.select_items.iter().enumerate() {
        if is_window(item) {
            by_ordinal[ordinal] = Some(project(*item, Some(&window_input_expressions))?);
        }
    }
    Ok(by_ordinal.into_iter().flatten().collect())
}

/// py: `ir/builder.py:1446`: one projection using existing semantic output-name behavior.
pub fn _lower_projection(
    ast: &Ast,
    item: Id<SelectItem>,
    semantic_model: &Arc<SemanticModel>,
    input_schema: &RowSchema,
    target_symbol: &Arc<SymbolId>,
    field_qualifier: &str,
    output_fields: &IndexMap<String, Arc<RowFieldIR>>,
    let_expansions: &LetExpansions,
    window_input_expressions: Option<&WindowInputs>,
    join_reads: Option<&Arc<JoinReads>>,
) -> Lowered<Arc<ProjectionIR>> {
    let node = ast.get(item);
    let expression = _require_lowered_expression(
        ast,
        node.expression,
        semantic_model,
        Fields::Known(&input_schema.fields),
        target_symbol,
        Some(field_qualifier),
        Some(let_expansions),
        window_input_expressions,
        join_reads,
    )?;
    let output_name = _projection_output_name(ast, item);
    let type_ref = output_name
        .as_ref()
        .and_then(|name| output_fields.get(name))
        .map(|field| field.type_ref.clone());
    Ok(Arc::new(ProjectionIR {
        name: output_name,
        expression,
        type_ref,
        span: lower_span(&node.span),
    }))
}

/// py: `ir/builder.py:1481`: the stable projection names established by semantic analysis.
pub fn _projection_output_name(ast: &Ast, item: Id<SelectItem>) -> Option<String> {
    let node = ast.get(item);
    if let Some(alias) = &node.alias {
        return Some(alias.clone());
    }
    match node.expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => ast.get(id).parts.last().cloned(),
        _ => None,
    }
}

/// py: `ir/builder.py:1493`: lower a relation expression or turn its diagnostic into an IR
/// failure.
pub fn _require_lowered_expression(
    ast: &Ast,
    expression: Expr,
    semantic_model: &Arc<SemanticModel>,
    fields: Fields<'_>,
    field_owner: &Arc<SymbolId>,
    field_qualifier: Option<&str>,
    let_expansions: Option<&LetExpansions>,
    window_input_expressions: Option<&WindowInputs>,
    join_reads: Option<&Arc<JoinReads>>,
) -> Lowered<ExpressionIR> {
    let result = lower_expr(
        ast,
        expression,
        semantic_model,
        Some(fields),
        Some(field_owner),
        field_qualifier,
        let_expansions,
        window_input_expressions,
        join_reads,
    )?;
    match &result.expression {
        Some(lowered) => Ok(lowered.clone()),
        None => Err(missing(expression.raw(), "expression value type")),
    }
}

/// py: `ir/builder.py:1521`: every Phase 2 fact type metadata lowering reads.
pub fn _require_type_facts(type_expr: Id<TypeExpr>, semantic_model: &SemanticModel) -> Lowered<()> {
    if !semantic_model.type_resolutions.contains_key(&type_expr) {
        return Err(missing(type_expr.raw(), "type resolution"));
    }
    if !semantic_model.type_expansions.contains_key(&type_expr) {
        return Err(missing(type_expr.raw(), "canonical type expansion"));
    }
    if !semantic_model.type_nullability.contains_key(&type_expr) {
        return Err(missing(type_expr.raw(), "effective nullability"));
    }
    Ok(())
}

/// py: `ir/builder.py:1535`
pub fn _symbol(namespace: SymbolNamespace, name: &str) -> Arc<SymbolId> {
    Arc::new(SymbolId {
        namespace,
        name: name.to_owned(),
    })
}

/// py: `ir/builder.py:1541`: expected IR prerequisite failures. With a `suggestion`,
/// `message` is the whole diagnostic message.
#[derive(Debug, Clone)]
pub struct _MissingSemanticFact {
    pub node: NodeId,
    pub message: String,
    pub suggestion: Option<String>,
}

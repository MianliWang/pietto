//! Mirror of `pietto._metadata.builder` (`src/pietto/_metadata/builder.py`, 561 lines; Pietto 191f0eed).
//! Private builder for Semantic Metadata Artifact v1 success data.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use indexmap::IndexSet;
use pietto_ast::ast_nodes::{Ast, Definition, Id, Script};
use pietto_diag::errors::{Diagnostic, Severity, StrOrPath, source_path};
use pietto_ir::ir::model::{
    DefinitionIR, ExpressionIR, FieldId, FieldRefIR, JoinKindIR, NullabilityIR, OrderItemIR,
    ProjectionIR, RelationIR, RelationKindIR, RowSchemaIR, ScriptIR, SourceIR, TypeKindIR,
    TypeRefIR,
};
use pietto_semantic::semantic::model::SemanticResult;
use pietto_semantic::semantic::source_connectors::{FILE_SET, FILE_VALUES};
use pyvalue::{PyError, PyErrorKind};

use crate::_metadata::model::{
    SEMANTIC_METADATA_ARTIFACT_NAME, SEMANTIC_METADATA_COMMAND, SEMANTIC_METADATA_SCHEMA_VERSION,
    SemanticMetadataAggregate, SemanticMetadataArtifact, SemanticMetadataClausePresence,
    SemanticMetadataDefinition, SemanticMetadataExpressionSummary, SemanticMetadataField,
    SemanticMetadataFieldLeaf, SemanticMetadataInput, SemanticMetadataJoin, SemanticMetadataLimit,
    SemanticMetadataLineage, SemanticMetadataLocation, SemanticMetadataOrderBy,
    SemanticMetadataPayload, SemanticMetadataProjection, SemanticMetadataQuery,
    SemanticMetadataRelation, SemanticMetadataRelationInput, SemanticMetadataSchema,
    SemanticMetadataSource, SemanticMetadataSourceIdentity, SemanticMetadataType,
    SemanticMetadataWalk,
};
use crate::py::SpanOrSourceSpan;

/// py: `_metadata/builder.py:80`
pub const _DEFERRED_BUILTINS: &[&str] = &["Bytes", "Json"];

/// py: `_metadata/builder.py:81`
pub const _LIMITED_FROZEN_BUILTINS: &[&str] = &["UUID"];

/// py: `_metadata/builder.py:82`
pub const _UNKNOWN_TYPE_NAME: &str = "<unknown>";

/// py: `_metadata/builder.py:83`
pub const _AGGREGATE_FUNCTIONS: &[&str] = &["count", "count_distinct", "sum", "avg", "min", "max"];

// py `_KNOWN_DEFINITIONS` (line 93) is the match in `_definition_kind`.

fn value_error(message: String) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message,
    }
}

/// Written names of resolved private relations and existence-test bindings.
#[derive(Default)]
pub struct LocalRelations {
    pub names: BTreeMap<String, String>,
    /// Only authored SELECT lets have a public relation body. Walks have their own summary.
    pub owners: BTreeMap<String, String>,
    pub walks: Vec<SemanticMetadataWalk>,
}

/// py: `_metadata/builder.py:108` — build private success metadata from an already-successful
/// pipeline.
///
/// # Errors
/// `ValueError` when a diagnostic is an error or a definition is unsupported.
pub fn build_semantic_metadata_artifact(
    ast: &Ast,
    path: Option<StrOrPath<'_>>,
    script: Id<Script>,
    semantic_result: &SemanticResult,
    ir: &ScriptIR,
    diagnostics: &[Arc<Diagnostic>],
    local: LocalRelations,
) -> Result<Arc<SemanticMetadataArtifact>, PyError> {
    let all_diagnostics = diagnostics.to_vec();
    _require_success(&all_diagnostics)?;
    _require_success(&semantic_result.diagnostics)?;

    let source_path = source_path(path);
    let mut private: BTreeSet<_> = local.names.keys().collect();
    let sources: Vec<_> = ir
        .definitions
        .iter()
        .filter_map(|definition| match definition {
            DefinitionIR::SourceIR(source)
                if matches!(source.connector.name.as_str(), FILE_VALUES | FILE_SET) =>
            {
                private.insert(&source.name);
                None
            }
            DefinitionIR::SourceIR(source) => Some(_source_metadata(source)),
            _ => None,
        })
        .collect();
    let relations: Vec<_> = ir
        .definitions
        .iter()
        .filter_map(|definition| match definition {
            DefinitionIR::RelationIR(relation)
                if !private.contains(&relation.name)
                    || local.owners.contains_key(&relation.name) =>
            {
                Some(_relation_metadata(relation, &ir.definitions, &local))
            }
            _ => None,
        })
        .collect();
    let mut definitions = ast
        .get(script)
        .definitions
        .iter()
        .map(|definition| _definition_metadata(ast, *definition))
        .collect::<Result<Vec<_>, _>>()?;
    definitions.retain(|definition| !private.contains(&definition.name));
    let types = _collect_types(&sources, &relations);
    let (locals, relations) = relations.into_iter().partition(|item| item.owner.is_some());
    let payload = SemanticMetadataPayload {
        source: Arc::new(SemanticMetadataSourceIdentity {
            path: source_path.clone(),
        }),
        definitions,
        sources,
        relations,
        locals,
        types,
        walks: local.walks,
    };
    Ok(Arc::new(SemanticMetadataArtifact {
        artifact: SEMANTIC_METADATA_ARTIFACT_NAME.to_owned(),
        schema_version: SEMANTIC_METADATA_SCHEMA_VERSION,
        command: SEMANTIC_METADATA_COMMAND.to_owned(),
        ok: true,
        path: source_path,
        diagnostics: all_diagnostics,
        metadata: Arc::new(payload),
    }))
}

/// py: `_metadata/builder.py:153`
///
/// # Errors
/// `ValueError` when any diagnostic is an error.
pub fn _require_success(diagnostics: &[Arc<Diagnostic>]) -> Result<(), PyError> {
    if diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
    {
        return Err(value_error(
            "Semantic Metadata Artifact v1 metadata requires successful diagnostics.".to_owned(),
        ));
    }
    Ok(())
}

/// py: `_metadata/builder.py:160`
///
/// # Errors
/// What [`_definition_kind`] raises.
pub fn _definition_metadata(
    ast: &Ast,
    definition: Definition,
) -> Result<Arc<SemanticMetadataDefinition>, PyError> {
    let (name, kind) = _definition_kind(ast, definition)?;
    let span = ast.node(definition.raw()).span();
    Ok(Arc::new(SemanticMetadataDefinition {
        name: name.to_owned(),
        kind: kind.to_owned(),
        location: _location_from_span(span.map(SpanOrSourceSpan::Span)),
    }))
}

/// py: `_metadata/builder.py:168` — the definition's kind, with its `name` (the Python caller
/// reads both).
///
/// # Errors
/// `ValueError: Unsupported definition: <class>` outside `_KNOWN_DEFINITIONS`.
pub fn _definition_kind(
    ast: &Ast,
    definition: Definition,
) -> Result<(&str, &'static str), PyError> {
    Ok(match definition {
        Definition::TypeDef(id) => (&ast.get(id).name, "type"),
        Definition::EnumDef(id) => (&ast.get(id).name, "enum"),
        Definition::ShapeDef(id) => (&ast.get(id).name, "shape"),
        Definition::SourceDef(id) => (&ast.get(id).name, "source"),
        Definition::TableDef(id) => (&ast.get(id).name, "table"),
        Definition::QueryDef(id) => (&ast.get(id).name, "query"),
        Definition::ConstraintDef(id) => (&ast.get(id).name, "constraint"),
        Definition::DeriveDef(id) => (&ast.get(id).name, "derive"),
        Definition::SetRelationDef(id) => (&ast.get(id).name, "unknown"),
        Definition::BlockRelationDef(_)
        | Definition::FunctionDef(_)
        | Definition::CheckRuleDef(_) => {
            return Err(value_error(format!(
                "Unsupported definition: {}",
                definition.kind().name()
            )));
        }
    })
}

/// py: `_metadata/builder.py:190`
pub fn _source_metadata(source: &SourceIR) -> Arc<SemanticMetadataSource> {
    Arc::new(SemanticMetadataSource {
        name: source.name.clone(),
        schema: _schema_metadata(&source.row_schema),
        location: _location_from_span(Some(SpanOrSourceSpan::SourceSpan(&source.span))),
    })
}

/// py: `_metadata/builder.py:198`
pub fn _relation_metadata(
    relation: &RelationIR,
    definitions: &[DefinitionIR],
    local: &LocalRelations,
) -> Arc<SemanticMetadataRelation> {
    let names = &local.names;
    let owner = local.owners.get(&relation.name).cloned();
    let display = |name: &String| names.get(name).unwrap_or(name).clone();
    let target = &relation.source.target.name;
    let source = if owner.is_some() || !relation.joins.is_empty() || names.contains_key(target) {
        target
    } else {
        &relation.source.name
    };
    let source_definition = _find_definition(definitions, source);
    let inputs = relation
        .inputs
        .iter()
        .map(|item| {
            let definition = _find_definition(definitions, &item.target.name);
            SemanticMetadataInput {
                ordinal: item.ordinal,
                name: display(&item.target.name),
                kind: _input_kind(definition).to_owned(),
                binding: display(&item.binding),
                visible: item.visible,
                schema: _input_schema(definition),
                location: _location_from_span(Some(SpanOrSourceSpan::SourceSpan(&item.span))),
            }
        })
        .collect();
    let joins = relation
        .joins
        .iter()
        .map(|join| SemanticMetadataJoin {
            kind: join.kind.value().to_owned(),
            source_input: join.source_input,
            target_input: join.target_input,
            source_inferred: join.source_inferred,
            null_extends: join.null_extends.clone(),
            condition: join
                .condition
                .as_ref()
                .map(|value| _expression_summary(value, names)),
            latest: join
                .latest
                .as_ref()
                .and_then(|field| _field_leaf(field, None, names)),
            location: _location_from_span(Some(SpanOrSourceSpan::SourceSpan(&join.span))),
        })
        .collect();
    let fields = &relation.row_schema.fields;
    let whole = fields.len() == relation.projections.len();
    let projections: Vec<_> = (relation.projections.iter().enumerate())
        .map(|(position, projection)| {
            let field = fields.get(position).filter(|_| whole);
            _projection_metadata(projection, field.map(|field| field.nullability), names)
        })
        .collect();
    let lineage = projections
        .iter()
        .map(|projection| {
            Arc::new(SemanticMetadataLineage {
                output: projection.name.clone(),
                field_leaves: projection.field_leaves.clone(),
            })
        })
        .collect();
    Arc::new(SemanticMetadataRelation {
        owner,
        name: display(&relation.name),
        kind: relation.kind.value().to_owned(),
        inputs,
        joins,
        input: Arc::new(SemanticMetadataRelationInput {
            name: display(source),
            kind: _input_kind(source_definition).to_owned(),
        }),
        input_schema: _input_schema(source_definition),
        output_schema: _schema_metadata(&relation.row_schema),
        projections,
        query: _query_metadata(relation, names),
        aggregates: relation
            .projections
            .iter()
            .flat_map(|projection| _aggregate_metadata(projection, names))
            .collect(),
        lineage,
        location: _location_from_span(Some(SpanOrSourceSpan::SourceSpan(&relation.span))),
    })
}

/// py: `_metadata/builder.py:232`
pub fn _find_definition<'a>(
    definitions: &'a [DefinitionIR],
    name: &str,
) -> Option<&'a DefinitionIR> {
    definitions.iter().find(|definition| match definition {
        DefinitionIR::SourceIR(source) => source.name == name,
        DefinitionIR::RelationIR(relation) => relation.name == name,
        _ => false,
    })
}

/// py: `_metadata/builder.py:247`
pub fn _input_kind(definition: Option<&DefinitionIR>) -> &'static str {
    match definition {
        Some(DefinitionIR::SourceIR(_)) => "source",
        Some(DefinitionIR::RelationIR(relation)) => match relation.kind {
            RelationKindIR::Table => "table",
            RelationKindIR::Query => "query",
        },
        _ => "unknown",
    }
}

/// py: `_metadata/builder.py:258`
pub fn _input_schema(definition: Option<&DefinitionIR>) -> Arc<SemanticMetadataSchema> {
    match definition {
        Some(DefinitionIR::SourceIR(source)) => _schema_metadata(&source.row_schema),
        Some(DefinitionIR::RelationIR(relation)) => _schema_metadata(&relation.row_schema),
        _ => Arc::new(SemanticMetadataSchema { fields: Vec::new() }),
    }
}

/// py: `_metadata/builder.py:266`
pub fn _schema_metadata(schema: &RowSchemaIR) -> Arc<SemanticMetadataSchema> {
    if schema.is_unknown {
        return Arc::new(SemanticMetadataSchema { fields: Vec::new() });
    }
    Arc::new(SemanticMetadataSchema {
        fields: schema
            .fields
            .iter()
            .map(|field| {
                Arc::new(SemanticMetadataField {
                    name: field.name.clone(),
                    r#type: _field_type(&field.type_ref, field.nullability),
                    nullability: field.nullability.value().to_owned(),
                    location: _location_from_span(
                        field.span.as_deref().map(SpanOrSourceSpan::SourceSpan),
                    ),
                })
            })
            .collect(),
    })
}

/// The type of a field that is `nullability` where it stands: an outer JOIN can leave out a value
/// whose declaration is never None.
fn _field_type(type_ref: &TypeRefIR, nullability: NullabilityIR) -> Arc<SemanticMetadataType> {
    _type_metadata(&TypeRefIR {
        nullability,
        ..type_ref.clone()
    })
}

/// py: `_metadata/builder.py:282`
pub fn _type_metadata(type_ref: &TypeRefIR) -> Arc<SemanticMetadataType> {
    let known = !_type_is_unknown(type_ref);
    let name =
        (type_ref.declared_name != _UNKNOWN_TYPE_NAME).then(|| type_ref.declared_name.clone());
    let canonical_name =
        (type_ref.canonical_name != _UNKNOWN_TYPE_NAME).then(|| type_ref.canonical_name.clone());
    Arc::new(SemanticMetadataType {
        status: if known { "known" } else { "unknown" }.to_owned(),
        name: name.filter(|_| known),
        kind: type_ref.kind.value().to_owned(),
        canonical_name: canonical_name.filter(|_| known),
        canonical_kind: type_ref.canonical_kind.value().to_owned(),
        nullability: type_ref.nullability.value().to_owned(),
        support_posture: _support_posture(type_ref).to_owned(),
    })
}

/// py: `_metadata/builder.py:303`
pub fn _type_is_unknown(type_ref: &TypeRefIR) -> bool {
    type_ref.kind == TypeKindIR::Unknown
        || type_ref.canonical_kind == TypeKindIR::Unknown
        || type_ref.declared_name == _UNKNOWN_TYPE_NAME
        || type_ref.canonical_name == _UNKNOWN_TYPE_NAME
}

/// py: `_metadata/builder.py:312`
pub fn _support_posture(type_ref: &TypeRefIR) -> &'static str {
    if _type_is_unknown(type_ref) {
        return "unknown";
    }
    if type_ref.kind == TypeKindIR::Enum || type_ref.canonical_kind == TypeKindIR::Enum {
        return "metadata_only";
    }
    if type_ref.kind == TypeKindIR::Builtin || type_ref.canonical_kind == TypeKindIR::Builtin {
        if _DEFERRED_BUILTINS.contains(&type_ref.canonical_name.as_str()) {
            return "deferred_builtin";
        }
        if _LIMITED_FROZEN_BUILTINS.contains(&type_ref.canonical_name.as_str()) {
            return "limited_frozen";
        }
    }
    "current"
}

/// py: `_metadata/builder.py:328`
pub fn _query_metadata(
    relation: &RelationIR,
    names: &BTreeMap<String, String>,
) -> Arc<SemanticMetadataQuery> {
    Arc::new(SemanticMetadataQuery {
        r#where: Arc::new(SemanticMetadataClausePresence {
            present: relation.filter.is_some()
                || relation
                    .joins
                    .iter()
                    .any(|join| matches!(join.kind, JoinKindIR::Semi | JoinKindIR::Anti)),
        }),
        group_keys: relation
            .group_keys
            .iter()
            .flat_map(|key| _field_leaves(key, Some(&relation.source.name), names))
            .collect(),
        satisfying: Arc::new(SemanticMetadataClausePresence {
            present: relation.result_predicate.is_some(),
        }),
        order_by: relation
            .order_by
            .iter()
            .map(|item| _order_by_metadata(relation, item, names))
            .collect(),
        limit: relation.limit.as_ref().map(|limit| {
            Arc::new(SemanticMetadataLimit {
                value: limit.value,
                location: _location_from_span(Some(SpanOrSourceSpan::SourceSpan(&limit.span))),
            })
        }),
    })
}

/// py: `_metadata/builder.py:353`
pub fn _order_by_metadata(
    relation: &RelationIR,
    item: &OrderItemIR,
    names: &BTreeMap<String, String>,
) -> Arc<SemanticMetadataOrderBy> {
    Arc::new(SemanticMetadataOrderBy {
        scope: if relation.group_keys.is_empty() {
            "input"
        } else {
            "grouped_result"
        }
        .to_owned(),
        direction: item.direction.value().to_uppercase(),
        expression_kind: _expression_kind(&item.expression).to_owned(),
        field_leaves: _field_leaves(&item.expression, None, names),
        location: _location_from_span(Some(SpanOrSourceSpan::SourceSpan(&item.span))),
    })
}

/// py: `_metadata/builder.py:366`
pub fn _projection_metadata(
    projection: &ProjectionIR,
    nullability: Option<NullabilityIR>,
    names: &BTreeMap<String, String>,
) -> Arc<SemanticMetadataProjection> {
    let type_ref = projection
        .type_ref
        .as_ref()
        .unwrap_or_else(|| projection.expression.value_type());
    Arc::new(SemanticMetadataProjection {
        name: projection.name.clone(),
        expression_kind: _expression_kind(&projection.expression).to_owned(),
        r#type: Some(_field_type(
            type_ref,
            nullability.unwrap_or(type_ref.nullability),
        )),
        field_leaves: _field_leaves(&projection.expression, None, names),
        location: _location_from_span(Some(SpanOrSourceSpan::SourceSpan(&projection.span))),
    })
}

/// py: `_metadata/builder.py:376`
pub fn _aggregate_metadata(
    projection: &ProjectionIR,
    names: &BTreeMap<String, String>,
) -> Vec<Arc<SemanticMetadataAggregate>> {
    _walk_expressions(&projection.expression)
        .into_iter()
        .filter_map(|expression| match expression {
            ExpressionIR::AggregateCallIR(call)
                if _AGGREGATE_FUNCTIONS.contains(&call.function.as_str()) =>
            {
                Some(Arc::new(SemanticMetadataAggregate {
                    function: call.function.clone(),
                    arguments: call
                        .arguments
                        .iter()
                        .map(|arg| _expression_summary(arg, names))
                        .collect(),
                    result_type: _type_metadata(&call.value_type),
                    projection_name: projection.name.clone(),
                    location: _location_from_span(Some(SpanOrSourceSpan::SourceSpan(&call.span))),
                }))
            }
            _ => None,
        })
        .collect()
}

/// py: `_metadata/builder.py:395`
pub fn _expression_summary(
    expression: &ExpressionIR,
    names: &BTreeMap<String, String>,
) -> Arc<SemanticMetadataExpressionSummary> {
    Arc::new(SemanticMetadataExpressionSummary {
        expression_kind: _expression_kind(expression).to_owned(),
        r#type: Some(_type_metadata(expression.value_type())),
        field_leaves: _field_leaves(expression, None, names),
        location: _location_from_span(Some(SpanOrSourceSpan::SourceSpan(expression.span()))),
    })
}

/// py: `_metadata/builder.py:406`
pub fn _expression_kind(expression: &ExpressionIR) -> &'static str {
    match expression {
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => "field_ref",
        ExpressionIR::ExistsIR(_) => "predicate",
        ExpressionIR::AggregateCallIR(_) => "aggregate_call",
        ExpressionIR::BinaryIR(_)
        | ExpressionIR::UnaryIR(_)
        | ExpressionIR::ConditionalIR(_)
        | ExpressionIR::CastIR(_) => "bounded_expression",
        ExpressionIR::LiteralIR(_) => "literal",
        ExpressionIR::CallIR(_) => "call",
        ExpressionIR::ComparisonIR(_)
        | ExpressionIR::BetweenIR(_)
        | ExpressionIR::IsNullIR(_)
        | ExpressionIR::MembershipIR(_) => "predicate",
        ExpressionIR::WindowCallIR(_)
        | ExpressionIR::AggregateWindowCallIR(_)
        | ExpressionIR::ExpressionIRBase(_) => "unknown",
    }
}

/// py: `_metadata/builder.py:424`
pub fn _field_leaves(
    expression: &ExpressionIR,
    fallback_relation: Option<&str>,
    names: &BTreeMap<String, String>,
) -> Vec<Arc<SemanticMetadataFieldLeaf>> {
    _walk_expressions(expression)
        .iter()
        .filter_map(|item| match item {
            ExpressionIR::FieldRefIR(field) => _field_leaf(field, fallback_relation, names),
            _ => None,
        })
        .collect()
}

/// py: `_metadata/builder.py:438`
pub fn _field_leaf(
    expression: &FieldRefIR,
    fallback_relation: Option<&str>,
    names: &BTreeMap<String, String>,
) -> Option<Arc<SemanticMetadataFieldLeaf>> {
    let (relation, field) = match &expression.field {
        None => (fallback_relation?, &expression.name),
        Some(field) => match &field.owner {
            None => (fallback_relation?, &field.name),
            Some(owner) => (owner.name.as_str(), &field.name),
        },
    };
    Some(Arc::new(SemanticMetadataFieldLeaf {
        input: expression.field.as_ref().and_then(|field| field.input),
        relation: names
            .get(relation)
            .map_or(relation, String::as_str)
            .to_owned(),
        field: field.clone(),
        qualifier: expression
            .qualifier
            .iter()
            .map(|q| names.get(q).unwrap_or(q).clone())
            .collect(),
        location: _location_from_span(Some(SpanOrSourceSpan::SourceSpan(&expression.span))),
    }))
}

/// py: `_metadata/builder.py:466` — the expression, then its subexpressions depth first in the
/// generator's order.
pub fn _walk_expressions(expression: &ExpressionIR) -> Vec<ExpressionIR> {
    let mut out = Vec::new();
    walk_into(expression, &mut out);
    out
}

fn walk_into(expression: &ExpressionIR, out: &mut Vec<ExpressionIR>) {
    out.push(expression.clone());
    match expression {
        ExpressionIR::AnyFieldIR(any) => out.push(ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
            span: any.span.clone(),
            value_type: any.value_type.clone(),
            name: any.name.clone(),
            qualifier: vec![any.source_binding.clone()],
            field: Some(Arc::new(FieldId {
                owner: Some(any.relation.clone()),
                name: any.name.clone(),
                input: None,
            })),
        }))),
        ExpressionIR::ExistsIR(exists) => walk_into(&exists.predicate, out),
        ExpressionIR::AggregateCallIR(call) => {
            walk_many_into(&call.arguments, out);
            for item in &call.order_by {
                walk_into(&item.expression, out);
            }
        }
        ExpressionIR::CallIR(call) => walk_many_into(&call.arguments, out),
        ExpressionIR::UnaryIR(unary) => walk_into(&unary.operand, out),
        ExpressionIR::ConditionalIR(conditional) => {
            walk_into(&conditional.when_true, out);
            walk_into(&conditional.condition, out);
            walk_into(&conditional.when_false, out);
        }
        ExpressionIR::MembershipIR(membership) => {
            walk_into(&membership.value, out);
            walk_many_into(&membership.options, out);
        }
        ExpressionIR::CastIR(cast) => walk_into(&cast.value, out),
        ExpressionIR::BinaryIR(binary) => {
            walk_into(&binary.left, out);
            walk_into(&binary.right, out);
        }
        ExpressionIR::ComparisonIR(comparison) => {
            walk_into(&comparison.left, out);
            walk_into(&comparison.right, out);
        }
        ExpressionIR::BetweenIR(between) => {
            walk_into(&between.value, out);
            walk_into(&between.lower, out);
            walk_into(&between.upper, out);
        }
        ExpressionIR::IsNullIR(is_null) => walk_into(&is_null.value, out),
        ExpressionIR::LiteralIR(_)
        | ExpressionIR::FieldRefIR(_)
        | ExpressionIR::WindowCallIR(_)
        | ExpressionIR::AggregateWindowCallIR(_)
        | ExpressionIR::ExpressionIRBase(_) => {}
    }
}

fn walk_many_into(expressions: &[ExpressionIR], out: &mut Vec<ExpressionIR>) {
    for expression in expressions {
        walk_into(expression, out);
    }
}

/// py: `_metadata/builder.py:508`
pub fn _walk_many(expressions: &[ExpressionIR]) -> Vec<ExpressionIR> {
    let mut out = Vec::new();
    walk_many_into(expressions, &mut out);
    out
}

/// py: `_metadata/builder.py:513` — the distinct types, by value, in first-seen order.
pub fn _collect_types(
    sources: &[Arc<SemanticMetadataSource>],
    relations: &[Arc<SemanticMetadataRelation>],
) -> Vec<Arc<SemanticMetadataType>> {
    let seen: IndexSet<Arc<SemanticMetadataType>> =
        _iter_types(sources, relations).into_iter().collect();
    seen.into_iter().collect()
}

/// py: `_metadata/builder.py:526`
pub fn _iter_types(
    sources: &[Arc<SemanticMetadataSource>],
    relations: &[Arc<SemanticMetadataRelation>],
) -> Vec<Arc<SemanticMetadataType>> {
    let mut out = Vec::new();
    for source in sources {
        out.extend(_schema_types(&source.schema));
    }
    for relation in relations {
        out.extend(_schema_types(&relation.input_schema));
        for input in relation.inputs.iter().skip(1) {
            out.extend(_schema_types(&input.schema));
        }
        for condition in relation
            .joins
            .iter()
            .filter_map(|join| join.condition.as_ref())
        {
            out.extend(condition.r#type.clone());
        }
        out.extend(_schema_types(&relation.output_schema));
        for projection in &relation.projections {
            out.extend(projection.r#type.clone());
        }
        for aggregate in &relation.aggregates {
            out.push(aggregate.result_type.clone());
            for argument in &aggregate.arguments {
                out.extend(argument.r#type.clone());
            }
        }
    }
    out
}

/// py: `_metadata/builder.py:545`
pub fn _schema_types(schema: &SemanticMetadataSchema) -> Vec<Arc<SemanticMetadataType>> {
    schema
        .fields
        .iter()
        .map(|field| field.r#type.clone())
        .collect()
}

/// py: `_metadata/builder.py:550`
pub fn _location_from_span(
    span: Option<SpanOrSourceSpan<'_>>,
) -> Option<Arc<SemanticMetadataLocation>> {
    Some(Arc::new(match span? {
        SpanOrSourceSpan::Span(span) => SemanticMetadataLocation {
            path: span.path.as_deref().cloned(),
            line: i64::from(span.line),
            column: i64::from(span.column),
            end_line: Some(i64::from(span.end_line)),
            end_column: Some(i64::from(span.end_column)),
        },
        SpanOrSourceSpan::SourceSpan(span) => SemanticMetadataLocation {
            path: span.path.clone(),
            line: span.line,
            column: span.column,
            end_line: Some(span.end_line),
            end_column: Some(span.end_column),
        },
    }))
}

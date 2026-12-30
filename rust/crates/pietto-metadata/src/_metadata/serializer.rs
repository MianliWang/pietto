//! Mirror of `pietto._metadata.serializer` (`src/pietto/_metadata/serializer.py`, 290 lines; Pietto 191f0eed).
//! Private JSON-compatible serializers for Semantic Metadata Artifact v1.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use pietto_cli_text::cli_json::{
    diagnostic_to_json_dict, json_int, json_object, json_opt_int, json_opt_str, json_str,
};
use pietto_diag::errors::{Diagnostic, StrOrPath, source_path};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

use crate::_metadata::model::{
    SEMANTIC_METADATA_ARTIFACT_NAME, SEMANTIC_METADATA_COMMAND, SEMANTIC_METADATA_SCHEMA_VERSION,
    SemanticMetadataAggregate, SemanticMetadataArtifact, SemanticMetadataClausePresence,
    SemanticMetadataDefinition, SemanticMetadataExpressionSummary, SemanticMetadataField,
    SemanticMetadataFieldLeaf, SemanticMetadataLimit, SemanticMetadataLineage,
    SemanticMetadataLocation, SemanticMetadataOrderBy, SemanticMetadataPayload,
    SemanticMetadataProjection, SemanticMetadataQuery, SemanticMetadataRelation,
    SemanticMetadataRelationInput, SemanticMetadataSchema, SemanticMetadataSource,
    SemanticMetadataSourceIdentity, SemanticMetadataType,
};

/// py: `_metadata/serializer.py:38` — `Literal["parse", "semantic", "ir"]`. Python checks the
/// value against `_FAILURE_STAGES` (line 40) at run time; the enum admits only those.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SemanticMetadataFailureStage {
    Parse,
    Semantic,
    Ir,
}

impl SemanticMetadataFailureStage {
    pub fn value(self) -> &'static str {
        match self {
            Self::Parse => "parse",
            Self::Semantic => "semantic",
            Self::Ir => "ir",
        }
    }
}

fn array<T>(items: &[T], f: impl Fn(&T) -> Value) -> Value {
    Value::Array(items.iter().map(f).collect())
}

fn diagnostics_to_json(diagnostics: &[Arc<Diagnostic>], fallback_path: Option<&PyStr>) -> Value {
    array(diagnostics, |diagnostic| {
        diagnostic_to_json_dict(diagnostic, fallback_path.map(StrOrPath::Str))
    })
}

/// py: `_metadata/serializer.py:43` — serialize one successful private metadata artifact to
/// JSON-compatible data.
pub fn semantic_metadata_artifact_to_json_dict(artifact: &SemanticMetadataArtifact) -> Value {
    json_object([
        ("artifact", json_str(&artifact.artifact)),
        ("schema_version", json_int(artifact.schema_version)),
        ("command", json_str(&artifact.command)),
        ("ok", Value::Bool(artifact.ok)),
        ("path", json_opt_str(artifact.path.as_ref())),
        (
            "diagnostics",
            diagnostics_to_json(&artifact.diagnostics, artifact.path.as_ref()),
        ),
        ("metadata", _payload_to_json_dict(&artifact.metadata)),
    ])
}

/// py: `_metadata/serializer.py:62` — build one fail-closed Artifact v1 failure envelope.
pub fn build_semantic_metadata_error_envelope(
    path: Option<StrOrPath<'_>>,
    stage: SemanticMetadataFailureStage,
    diagnostics: &[Arc<Diagnostic>],
    message: &str,
) -> Value {
    let output_path = source_path(path);
    json_object([
        ("artifact", json_str(SEMANTIC_METADATA_ARTIFACT_NAME)),
        ("schema_version", json_int(SEMANTIC_METADATA_SCHEMA_VERSION)),
        ("command", json_str(SEMANTIC_METADATA_COMMAND)),
        ("ok", Value::Bool(false)),
        ("path", json_opt_str(output_path.as_ref())),
        (
            "diagnostics",
            diagnostics_to_json(diagnostics, output_path.as_ref()),
        ),
        (
            "error",
            json_object([
                ("stage", json_str(stage.value())),
                ("message", json_str(message)),
            ]),
        ),
    ])
}

/// py: `_metadata/serializer.py:92`
pub fn _payload_to_json_dict(payload: &SemanticMetadataPayload) -> Value {
    let mut document = json_object([
        ("source", _source_identity_to_json_dict(&payload.source)),
        (
            "definitions",
            array(&payload.definitions, |definition| {
                _definition_to_json_dict(definition)
            }),
        ),
        (
            "sources",
            array(&payload.sources, |source| _source_to_json_dict(source)),
        ),
        (
            "relations",
            array(&payload.relations, |relation| {
                _relation_to_json_dict(relation)
            }),
        ),
        (
            "types",
            array(&payload.types, |type_ref| {
                _type_to_json_dict(Some(type_ref))
            }),
        ),
    ]);
    if !payload.walks.is_empty()
        && let Value::Object(entries) = &mut document
    {
        let walks = array(&payload.walks, |walk| {
            json_object([
                ("owner", json_str(walk.owner.as_ref())),
                ("name", json_str(&walk.name)),
                ("quantifier", json_str(walk.quantifier())),
                ("limit", json_opt_int(walk.limit)),
                ("output", json_str(&walk.output)),
                ("vertex_width", json_int(walk.vertex_width)),
                ("anchor", array(&walk.anchor, |name| json_str(name))),
                ("step_from", array(&walk.step_from, |name| json_str(name))),
                ("step_to", array(&walk.step_to, |name| json_str(name))),
                ("location", _location_to_json_dict(Some(&walk.location))),
            ])
        });
        entries.push((Key::Str("walks".into()), walks));
    }
    if !payload.locals.is_empty()
        && let Value::Object(entries) = &mut document
    {
        entries.push((
            Key::Str("locals".into()),
            array(&payload.locals, |local| _relation_to_json_dict(local)),
        ));
    }
    document
}

/// py: `_metadata/serializer.py:106`
pub fn _source_identity_to_json_dict(source: &SemanticMetadataSourceIdentity) -> Value {
    json_object([("path", json_opt_str(source.path.as_ref()))])
}

/// py: `_metadata/serializer.py:112`
pub fn _definition_to_json_dict(definition: &SemanticMetadataDefinition) -> Value {
    json_object([
        ("name", json_str(&definition.name)),
        ("kind", json_str(&definition.kind)),
        (
            "location",
            _location_to_json_dict(definition.location.as_deref()),
        ),
    ])
}

/// py: `_metadata/serializer.py:122`
pub fn _source_to_json_dict(source: &SemanticMetadataSource) -> Value {
    json_object([
        ("name", json_str(&source.name)),
        ("schema", _schema_to_json_dict(&source.schema)),
        (
            "location",
            _location_to_json_dict(source.location.as_deref()),
        ),
    ])
}

/// py: `_metadata/serializer.py:130`
pub fn _relation_to_json_dict(relation: &SemanticMetadataRelation) -> Value {
    let mut document = json_object([
        ("name", json_str(&relation.name)),
        ("kind", json_str(&relation.kind)),
        ("input", _relation_input_to_json_dict(&relation.input)),
        ("input_schema", _schema_to_json_dict(&relation.input_schema)),
        (
            "output_schema",
            _schema_to_json_dict(&relation.output_schema),
        ),
        (
            "projections",
            array(&relation.projections, |projection| {
                _projection_to_json_dict(projection)
            }),
        ),
        ("query", _query_to_json_dict(&relation.query)),
        (
            "aggregates",
            array(&relation.aggregates, |aggregate| {
                _aggregate_to_json_dict(aggregate)
            }),
        ),
        (
            "lineage",
            array(&relation.lineage, |lineage| _lineage_to_json_dict(lineage)),
        ),
        (
            "location",
            _location_to_json_dict(relation.location.as_deref()),
        ),
    ]);
    if let Value::Object(entries) = &mut document {
        if let Some(owner) = &relation.owner {
            entries.push((Key::Str("owner".into()), json_str(owner)));
        }
        if !relation.joins.is_empty() {
            let inputs = array(&relation.inputs, |item| {
                json_object([
                    ("ordinal", json_int(item.ordinal)),
                    ("name", json_str(&item.name)),
                    ("kind", json_str(&item.kind)),
                    ("binding", json_str(&item.binding)),
                    ("visible", Value::Bool(item.visible)),
                    ("schema", _schema_to_json_dict(&item.schema)),
                    ("location", _location_to_json_dict(item.location.as_deref())),
                ])
            });
            let joins = array(&relation.joins, |join| {
                json_object([
                    ("kind", json_str(&join.kind)),
                    ("source_input", json_int(join.source_input)),
                    ("target_input", json_int(join.target_input)),
                    ("source_inferred", Value::Bool(join.source_inferred)),
                    ("null_extends", array(&join.null_extends, |n| json_int(*n))),
                    (
                        "condition",
                        join.condition
                            .as_deref()
                            .map_or(Value::Null, _expression_summary_to_json_dict),
                    ),
                    (
                        "latest",
                        join.latest
                            .as_deref()
                            .map_or(Value::Null, _field_leaf_to_json_dict),
                    ),
                    ("location", _location_to_json_dict(join.location.as_deref())),
                ])
            });
            entries.push((Key::Str("inputs".into()), inputs));
            entries.push((Key::Str("joins".into()), joins));
        }
    }
    document
}

/// py: `_metadata/serializer.py:149`
pub fn _relation_input_to_json_dict(relation_input: &SemanticMetadataRelationInput) -> Value {
    json_object([
        ("name", json_str(&relation_input.name)),
        ("kind", json_str(&relation_input.kind)),
    ])
}

/// py: `_metadata/serializer.py:158`
pub fn _schema_to_json_dict(schema: &SemanticMetadataSchema) -> Value {
    json_object([(
        "fields",
        array(&schema.fields, |field| _field_to_json_dict(field)),
    )])
}

/// py: `_metadata/serializer.py:162`
pub fn _field_to_json_dict(field: &SemanticMetadataField) -> Value {
    json_object([
        ("name", json_str(&field.name)),
        ("type", _type_to_json_dict(Some(&field.r#type))),
        ("nullability", json_str(&field.nullability)),
        (
            "location",
            _location_to_json_dict(field.location.as_deref()),
        ),
    ])
}

/// py: `_metadata/serializer.py:171`
pub fn _type_to_json_dict(type_ref: Option<&SemanticMetadataType>) -> Value {
    let Some(type_ref) = type_ref else {
        return Value::Null;
    };
    json_object([
        ("status", json_str(&type_ref.status)),
        ("name", json_opt_str(type_ref.name.as_deref())),
        ("kind", json_str(&type_ref.kind)),
        (
            "canonical_name",
            json_opt_str(type_ref.canonical_name.as_deref()),
        ),
        ("canonical_kind", json_str(&type_ref.canonical_kind)),
        ("nullability", json_str(&type_ref.nullability)),
        ("support_posture", json_str(&type_ref.support_posture)),
    ])
}

/// py: `_metadata/serializer.py:187`
pub fn _query_to_json_dict(query: &SemanticMetadataQuery) -> Value {
    json_object([
        ("where", _clause_presence_to_json_dict(&query.r#where)),
        (
            "group_keys",
            array(&query.group_keys, |leaf| _field_leaf_to_json_dict(leaf)),
        ),
        (
            "satisfying",
            _clause_presence_to_json_dict(&query.satisfying),
        ),
        (
            "order_by",
            array(&query.order_by, |item| _order_by_to_json_dict(item)),
        ),
        ("limit", _limit_to_json_dict(query.limit.as_deref())),
    ])
}

/// py: `_metadata/serializer.py:197`
pub fn _clause_presence_to_json_dict(presence: &SemanticMetadataClausePresence) -> Value {
    json_object([("present", Value::Bool(presence.present))])
}

/// py: `_metadata/serializer.py:203` — no location.
pub fn _order_by_to_json_dict(item: &SemanticMetadataOrderBy) -> Value {
    json_object([
        ("scope", json_str(&item.scope)),
        ("direction", json_str(&item.direction)),
        ("expression_kind", json_str(&item.expression_kind)),
        (
            "field_leaves",
            array(&item.field_leaves, |leaf| _field_leaf_to_json_dict(leaf)),
        ),
    ])
}

/// py: `_metadata/serializer.py:212` — the value only.
pub fn _limit_to_json_dict(limit: Option<&SemanticMetadataLimit>) -> Value {
    match limit {
        None => Value::Null,
        Some(limit) => json_object([("value", json_int(limit.value))]),
    }
}

/// py: `_metadata/serializer.py:220`
pub fn _projection_to_json_dict(projection: &SemanticMetadataProjection) -> Value {
    json_object([
        ("name", json_opt_str(projection.name.as_deref())),
        ("expression_kind", json_str(&projection.expression_kind)),
        ("type", _type_to_json_dict(projection.r#type.as_deref())),
        (
            "field_leaves",
            array(&projection.field_leaves, |leaf| {
                _field_leaf_to_json_dict(leaf)
            }),
        ),
        (
            "location",
            _location_to_json_dict(projection.location.as_deref()),
        ),
    ])
}

/// py: `_metadata/serializer.py:234`
pub fn _aggregate_to_json_dict(aggregate: &SemanticMetadataAggregate) -> Value {
    json_object([
        ("function", json_str(&aggregate.function)),
        (
            "arguments",
            array(&aggregate.arguments, |argument| {
                _expression_summary_to_json_dict(argument)
            }),
        ),
        (
            "result_type",
            _type_to_json_dict(Some(&aggregate.result_type)),
        ),
        (
            "projection_name",
            json_opt_str(aggregate.projection_name.as_deref()),
        ),
        (
            "location",
            _location_to_json_dict(aggregate.location.as_deref()),
        ),
    ])
}

/// py: `_metadata/serializer.py:249` — no location.
pub fn _expression_summary_to_json_dict(expression: &SemanticMetadataExpressionSummary) -> Value {
    json_object([
        ("expression_kind", json_str(&expression.expression_kind)),
        ("type", _type_to_json_dict(expression.r#type.as_deref())),
        (
            "field_leaves",
            array(&expression.field_leaves, |leaf| {
                _field_leaf_to_json_dict(leaf)
            }),
        ),
    ])
}

/// py: `_metadata/serializer.py:261`
pub fn _lineage_to_json_dict(lineage: &SemanticMetadataLineage) -> Value {
    json_object([
        ("output", json_opt_str(lineage.output.as_deref())),
        (
            "field_leaves",
            array(&lineage.field_leaves, |leaf| _field_leaf_to_json_dict(leaf)),
        ),
    ])
}

/// py: `_metadata/serializer.py:270`
pub fn _field_leaf_to_json_dict(leaf: &SemanticMetadataFieldLeaf) -> Value {
    let mut document = json_object([
        ("relation", json_str(&leaf.relation)),
        ("field", json_str(&leaf.field)),
        (
            "qualifier",
            Value::Array(leaf.qualifier.iter().map(json_str).collect()),
        ),
        ("location", _location_to_json_dict(leaf.location.as_deref())),
    ]);
    if let Some(input) = leaf.input
        && let Value::Object(entries) = &mut document
    {
        entries.push((Key::Str("input".into()), json_int(input)));
    }
    document
}

/// py: `_metadata/serializer.py:279`
pub fn _location_to_json_dict(location: Option<&SemanticMetadataLocation>) -> Value {
    let Some(location) = location else {
        return Value::Null;
    };
    json_object([
        ("path", json_opt_str(location.path.as_ref())),
        ("line", json_int(location.line)),
        ("column", json_int(location.column)),
        ("end_line", json_opt_int(location.end_line)),
        ("end_column", json_opt_int(location.end_column)),
    ])
}

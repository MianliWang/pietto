//! Mirror of `pietto._metadata.model` (`src/pietto/_metadata/model.py`, 212 lines; Pietto 191f0eed).
//! Private immutable models for Semantic Metadata Artifact v1 success data.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

/// py: `_metadata/model.py:9`
pub const SEMANTIC_METADATA_ARTIFACT_NAME: &str = "Semantic Metadata Artifact v1";

/// py: `_metadata/model.py:10`
pub const SEMANTIC_METADATA_SCHEMA_VERSION: i64 = 1;

/// py: `_metadata/model.py:11`
pub const SEMANTIC_METADATA_COMMAND: &str = "explain";

/// py: `_metadata/model.py:15`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataLocation {
    pub path: Option<pyvalue::PyStr>,
    pub line: i64,
    pub column: i64,
    pub end_line: Option<i64>,
    pub end_column: Option<i64>,
}

/// py: `_metadata/model.py:26`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataType {
    pub status: String,
    pub name: Option<String>,
    pub kind: String,
    pub canonical_name: Option<String>,
    pub canonical_kind: String,
    pub nullability: String,
    pub support_posture: String,
}

/// py: `_metadata/model.py:39`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataField {
    pub name: String,
    pub r#type: std::sync::Arc<crate::_metadata::model::SemanticMetadataType>,
    pub nullability: String,
    pub location: Option<std::sync::Arc<crate::_metadata::model::SemanticMetadataLocation>>,
}

/// py: `_metadata/model.py:49`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataSchema {
    pub fields: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataField>>,
}

/// py: `_metadata/model.py:56`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataSourceIdentity {
    pub path: Option<pyvalue::PyStr>,
}

/// py: `_metadata/model.py:63`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataDefinition {
    pub name: String,
    pub kind: String,
    pub location: Option<std::sync::Arc<crate::_metadata::model::SemanticMetadataLocation>>,
}

/// py: `_metadata/model.py:72`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataSource {
    pub name: String,
    pub schema: std::sync::Arc<crate::_metadata::model::SemanticMetadataSchema>,
    pub location: Option<std::sync::Arc<crate::_metadata::model::SemanticMetadataLocation>>,
}

/// py: `_metadata/model.py:81`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataRelationInput {
    pub name: String,
    pub kind: String,
}

/// py: `_metadata/model.py:89`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataFieldLeaf {
    pub relation: String,
    /// The input occurrence, so two bindings of the same table remain distinct.
    pub input: Option<i64>,
    pub field: String,
    pub qualifier: Vec<String>,
    pub location: Option<std::sync::Arc<crate::_metadata::model::SemanticMetadataLocation>>,
}

/// py: `_metadata/model.py:99`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataExpressionSummary {
    pub expression_kind: String,
    pub r#type: Option<std::sync::Arc<crate::_metadata::model::SemanticMetadataType>>,
    pub field_leaves: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataFieldLeaf>>,
    pub location: Option<std::sync::Arc<crate::_metadata::model::SemanticMetadataLocation>>,
}

/// py: `_metadata/model.py:109`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataClausePresence {
    pub present: bool,
}

/// py: `_metadata/model.py:116`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataOrderBy {
    pub scope: String,
    pub direction: String,
    pub expression_kind: String,
    pub field_leaves: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataFieldLeaf>>,
    pub location: Option<std::sync::Arc<crate::_metadata::model::SemanticMetadataLocation>>,
}

/// py: `_metadata/model.py:127`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataLimit {
    pub value: i64,
    pub location: Option<std::sync::Arc<crate::_metadata::model::SemanticMetadataLocation>>,
}

/// py: `_metadata/model.py:135`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataProjection {
    pub name: Option<String>,
    pub expression_kind: String,
    pub r#type: Option<std::sync::Arc<crate::_metadata::model::SemanticMetadataType>>,
    pub field_leaves: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataFieldLeaf>>,
    pub location: Option<std::sync::Arc<crate::_metadata::model::SemanticMetadataLocation>>,
}

/// py: `_metadata/model.py:146`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataAggregate {
    pub function: String,
    pub arguments: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataExpressionSummary>>,
    pub result_type: std::sync::Arc<crate::_metadata::model::SemanticMetadataType>,
    pub projection_name: Option<String>,
    pub location: Option<std::sync::Arc<crate::_metadata::model::SemanticMetadataLocation>>,
}

/// py: `_metadata/model.py:157`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataLineage {
    pub output: Option<String>,
    pub field_leaves: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataFieldLeaf>>,
}

/// py: `_metadata/model.py:165`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataQuery {
    pub r#where: std::sync::Arc<crate::_metadata::model::SemanticMetadataClausePresence>,
    pub group_keys: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataFieldLeaf>>,
    pub satisfying: std::sync::Arc<crate::_metadata::model::SemanticMetadataClausePresence>,
    pub order_by: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataOrderBy>>,
    pub limit: Option<std::sync::Arc<crate::_metadata::model::SemanticMetadataLimit>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataInput {
    pub ordinal: i64,
    pub name: String,
    pub kind: String,
    pub binding: String,
    pub visible: bool,
    pub schema: std::sync::Arc<SemanticMetadataSchema>,
    pub location: Option<std::sync::Arc<SemanticMetadataLocation>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataJoin {
    pub kind: String,
    pub source_input: i64,
    pub target_input: i64,
    pub source_inferred: bool,
    pub null_extends: Vec<i64>,
    pub condition: Option<std::sync::Arc<SemanticMetadataExpressionSummary>>,
    pub latest: Option<std::sync::Arc<SemanticMetadataFieldLeaf>>,
    pub location: Option<std::sync::Arc<SemanticMetadataLocation>>,
}

/// py: `_metadata/model.py:176`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataRelation {
    pub owner: Option<String>,
    pub name: String,
    pub kind: String,
    pub inputs: Vec<SemanticMetadataInput>,
    pub joins: Vec<SemanticMetadataJoin>,
    pub input: std::sync::Arc<crate::_metadata::model::SemanticMetadataRelationInput>,
    pub input_schema: std::sync::Arc<crate::_metadata::model::SemanticMetadataSchema>,
    pub output_schema: std::sync::Arc<crate::_metadata::model::SemanticMetadataSchema>,
    pub projections: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataProjection>>,
    pub query: std::sync::Arc<crate::_metadata::model::SemanticMetadataQuery>,
    pub aggregates: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataAggregate>>,
    pub lineage: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataLineage>>,
    pub location: Option<std::sync::Arc<crate::_metadata::model::SemanticMetadataLocation>>,
}

/// One authored recursive let, independent of the number of relations used to lower it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataWalk {
    pub owner: std::sync::Arc<str>,
    pub name: String,
    pub limit: Option<i64>,
    pub output: String,
    pub vertex_width: i64,
    pub anchor: Vec<String>,
    pub step_from: Vec<String>,
    pub step_to: Vec<String>,
    pub location: std::sync::Arc<SemanticMetadataLocation>,
}

impl SemanticMetadataWalk {
    pub fn quantifier(&self) -> &'static str {
        if self.limit.is_some() {
            "all"
        } else {
            "distinct"
        }
    }
}

/// py: `_metadata/model.py:192`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataPayload {
    pub source: std::sync::Arc<crate::_metadata::model::SemanticMetadataSourceIdentity>,
    pub definitions: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataDefinition>>,
    pub sources: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataSource>>,
    pub relations: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataRelation>>,
    pub locals: Vec<std::sync::Arc<SemanticMetadataRelation>>,
    pub types: Vec<std::sync::Arc<crate::_metadata::model::SemanticMetadataType>>,
    pub walks: Vec<SemanticMetadataWalk>,
}

/// py: `_metadata/model.py:203`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticMetadataArtifact {
    pub artifact: String,
    pub schema_version: i64,
    pub command: String,
    pub ok: bool,
    pub path: Option<pyvalue::PyStr>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub metadata: std::sync::Arc<crate::_metadata::model::SemanticMetadataPayload>,
}

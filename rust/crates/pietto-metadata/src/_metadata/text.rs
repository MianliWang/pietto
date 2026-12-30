//! Mirror of `pietto._metadata.text` (`src/pietto/_metadata/text.py`, 210 lines; Pietto 191f0eed).
//! Private deterministic text renderer for Semantic Metadata Artifact v1.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use crate::_metadata::model::{
    SemanticMetadataAggregate, SemanticMetadataArtifact, SemanticMetadataField,
    SemanticMetadataFieldLeaf, SemanticMetadataLineage, SemanticMetadataOrderBy,
    SemanticMetadataProjection, SemanticMetadataRelation, SemanticMetadataSource,
    SemanticMetadataType,
};

/// py: `_metadata/text.py:19` — render one successful metadata artifact as stable
/// human-readable text.
pub fn render_semantic_metadata_text(artifact: &SemanticMetadataArtifact) -> pyvalue::PyStr {
    let metadata = &artifact.metadata;
    let mut lines = vec![
        artifact.artifact.clone(),
        format!("schema_version: {}", artifact.schema_version),
        format!("command: {}", artifact.command),
        String::new(), // the path line, which may hold a lone surrogate
        format!(
            "summary: definitions={} sources={} relations={} types={}",
            metadata.definitions.len(),
            metadata.sources.len(),
            metadata.relations.len(),
            metadata.types.len()
        ),
        "definitions:".to_owned(),
    ];
    if metadata.definitions.is_empty() {
        lines.push("  - none".to_owned());
    } else {
        lines.extend(
            metadata
                .definitions
                .iter()
                .map(|definition| format!("  - {} ({})", definition.name, definition.kind)),
        );
    }

    lines.push("sources:".to_owned());
    if metadata.sources.is_empty() {
        lines.push("  - none".to_owned());
    } else {
        for source in &metadata.sources {
            lines.extend(_source_lines(source));
        }
    }

    lines.push("relations:".to_owned());
    if metadata.relations.is_empty() {
        lines.push("  - none".to_owned());
    } else {
        for relation in &metadata.relations {
            lines.extend(_relation_lines(relation));
        }
    }

    lines.push("types:".to_owned());
    if metadata.types.is_empty() {
        lines.push("  - none".to_owned());
    } else {
        lines.extend(
            metadata
                .types
                .iter()
                .map(|type_ref| format!("  - {}", _type_label(Some(type_ref)))),
        );
    }
    if !metadata.walks.is_empty() {
        lines.push("walks:".to_owned());
        for walk in &metadata.walks {
            let limit = walk
                .limit
                .map_or_else(String::new, |n| format!(" limit {n}"));
            lines.push(format!(
                "  - {}.{}: union {}{} output={} vertex_width={}",
                walk.owner,
                walk.name,
                walk.quantifier(),
                limit,
                walk.output,
                walk.vertex_width
            ));
            if walk.anchor.is_empty() {
                lines.push("    inputs: literals".to_owned());
            } else {
                lines.push(format!("    anchor: {}", walk.anchor.join(", ")));
                lines.push(format!(
                    "    step: {} -> {}",
                    walk.step_from.join(", "),
                    walk.step_to.join(", ")
                ));
            }
        }
    }
    if !metadata.locals.is_empty() {
        lines.push("locals:".to_owned());
        for local in &metadata.locals {
            lines.extend(_relation_lines(local));
        }
    }
    let path = artifact.path.clone().unwrap_or_else(|| "null".into());
    pyvalue::pycat!(
        lines[..3].join("\n"),
        "\npath: ",
        path,
        "\n",
        lines[4..].join("\n")
    )
}

fn field_lines(fields: &[Arc<SemanticMetadataField>], lines: &mut Vec<String>) {
    if fields.is_empty() {
        lines.push("      - none".to_owned());
    } else {
        lines.extend(
            fields
                .iter()
                .map(|field| format!("      - {}", _field_label(field))),
        );
    }
}

/// py: `_metadata/text.py:68`
pub fn _source_lines(source: &SemanticMetadataSource) -> Vec<String> {
    let mut lines = vec![format!("  - {}", source.name), "    fields:".to_owned()];
    field_lines(&source.schema.fields, &mut lines);
    lines
}

/// py: `_metadata/text.py:77`
pub fn _relation_lines(relation: &SemanticMetadataRelation) -> Vec<String> {
    let name = relation.owner.as_ref().map_or_else(
        || relation.name.clone(),
        |owner| format!("{owner}.{}", relation.name),
    );
    let mut lines = vec![
        format!("  - {name} ({})", relation.kind),
        format!(
            "    input: {} ({})",
            relation.input.name, relation.input.kind
        ),
    ];
    for input in &relation.inputs {
        lines.push(format!(
            "    input {}: {} ({}) as {} visible={}",
            input.ordinal,
            input.name,
            input.kind,
            input.binding,
            _present(input.visible)
        ));
    }
    for join in &relation.joins {
        let condition = join
            .condition
            .as_ref()
            .map_or_else(|| "none".to_owned(), |item| _leaf_list(&item.field_leaves));
        let latest = join
            .latest
            .as_ref()
            .map_or_else(String::new, |item| format!(" latest={}", _leaf_label(item)));
        let location = join
            .location
            .as_ref()
            .map_or_else(String::new, |at| format!(" at {}:{}", at.line, at.column));
        lines.push(format!(
            "    {} join {} -> {}{}: reads={}{} null_extends={:?}",
            join.kind,
            join.source_input,
            join.target_input,
            location,
            condition,
            latest,
            join.null_extends,
        ));
    }
    lines.push("    output fields:".to_owned());
    field_lines(&relation.output_schema.fields, &mut lines);

    let query = &relation.query;
    lines.push(format!(
        "    query: where={} group_keys={} satisfying={} order_by={} limit={}",
        _present(query.r#where.present),
        _leaf_list(&query.group_keys),
        _present(query.satisfying.present),
        query.order_by.len(),
        query
            .limit
            .as_ref()
            .map_or_else(|| "none".to_owned(), |limit| limit.value.to_string())
    ));
    lines.extend(_projection_lines(&relation.projections));
    lines.extend(_order_by_lines(&relation.query.order_by));
    lines.extend(_aggregate_lines(&relation.aggregates));
    lines.extend(_lineage_lines(&relation.lineage));
    lines
}

/// py: `_metadata/text.py:106`
pub fn _projection_lines(projections: &[Arc<SemanticMetadataProjection>]) -> Vec<String> {
    let mut lines = vec!["    projections:".to_owned()];
    if projections.is_empty() {
        lines.push("      - none".to_owned());
        return lines;
    }
    for projection in projections {
        lines.push(format!(
            "      - {} kind={} type={} leaves={}",
            _optional(projection.name.as_deref()),
            projection.expression_kind,
            _type_label(projection.r#type.as_deref()),
            _leaf_list(&projection.field_leaves)
        ));
    }
    lines
}

/// py: `_metadata/text.py:122`
pub fn _order_by_lines(order_by: &[Arc<SemanticMetadataOrderBy>]) -> Vec<String> {
    let mut lines = vec!["    order_by:".to_owned()];
    if order_by.is_empty() {
        lines.push("      - none".to_owned());
        return lines;
    }
    for item in order_by {
        lines.push(format!(
            "      - {} {} kind={} leaves={}",
            item.scope,
            item.direction,
            item.expression_kind,
            _leaf_list(&item.field_leaves)
        ));
    }
    lines
}

/// py: `_metadata/text.py:137`
pub fn _aggregate_lines(aggregates: &[Arc<SemanticMetadataAggregate>]) -> Vec<String> {
    let mut lines = vec!["    aggregates:".to_owned()];
    if aggregates.is_empty() {
        lines.push("      - none".to_owned());
        return lines;
    }
    for aggregate in aggregates {
        let mut arguments = aggregate
            .arguments
            .iter()
            .map(|argument| {
                format!(
                    "{}:{}",
                    argument.expression_kind,
                    _leaf_list(&argument.field_leaves)
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        if arguments.is_empty() {
            arguments = "none".to_owned();
        }
        lines.push(format!(
            "      - {} = {}({}) -> {}",
            _optional(aggregate.projection_name.as_deref()),
            aggregate.function,
            arguments,
            _type_label(Some(&aggregate.result_type))
        ));
    }
    lines
}

/// py: `_metadata/text.py:158`
pub fn _lineage_lines(lineage: &[Arc<SemanticMetadataLineage>]) -> Vec<String> {
    let mut lines = vec!["    lineage:".to_owned()];
    if lineage.is_empty() {
        lines.push("      - none".to_owned());
        return lines;
    }
    for item in lineage {
        lines.push(format!("      - {}", _lineage_label(item)));
    }
    lines
}

/// py: `_metadata/text.py:168`
pub fn _lineage_label(lineage: &SemanticMetadataLineage) -> String {
    format!(
        "{} <- {}",
        _optional(lineage.output.as_deref()),
        _leaf_list(&lineage.field_leaves)
    )
}

/// py: `_metadata/text.py:172`
pub fn _field_label(field: &SemanticMetadataField) -> String {
    format!(
        "{}: {} field_nullability={}",
        field.name,
        _type_label(Some(&field.r#type)),
        field.nullability
    )
}

/// py: `_metadata/text.py:178`
pub fn _type_label(type_ref: Option<&SemanticMetadataType>) -> String {
    let Some(type_ref) = type_ref else {
        return "unknown".to_owned();
    };
    format!(
        "{} kind={} canonical={} canonical_kind={} nullability={} support={} status={}",
        type_ref.name.as_deref().unwrap_or("unknown"),
        type_ref.kind,
        type_ref.canonical_name.as_deref().unwrap_or("unknown"),
        type_ref.canonical_kind,
        type_ref.nullability,
        type_ref.support_posture,
        type_ref.status
    )
}

/// py: `_metadata/text.py:193`
pub fn _leaf_list(leaves: &[Arc<SemanticMetadataFieldLeaf>]) -> String {
    if leaves.is_empty() {
        return "none".to_owned();
    }
    leaves
        .iter()
        .map(|leaf| _leaf_label(leaf))
        .collect::<Vec<_>>()
        .join(", ")
}

/// py: `_metadata/text.py:199`
pub fn _leaf_label(leaf: &SemanticMetadataFieldLeaf) -> String {
    let qualifier = leaf.qualifier.join(".");
    let prefix = if qualifier.is_empty() {
        String::new()
    } else {
        format!("{qualifier}:")
    };
    format!("{prefix}{}.{}", leaf.relation, leaf.field)
}

/// py: `_metadata/text.py:205`
pub fn _present(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

/// py: `_metadata/text.py:209`
pub fn _optional(value: Option<&str>) -> &str {
    value.unwrap_or("null")
}

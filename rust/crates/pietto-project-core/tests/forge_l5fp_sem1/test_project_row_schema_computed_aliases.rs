//! `tests/test_project_row_schema_computed_aliases.py`: computed-alias row
//! schemas and states of `build_empty_project_semantic_result` over a parse
//! result whose scripts are normalized by `normalize_query_names` (the Python
//! helper's graft).

use std::sync::Arc;

use pietto_project_core::_project::model::{
    ProjectRelationRowSchemaReason as Reason, ProjectRelationRowSchemaStatus as Status,
    ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability,
    ProjectRowFieldProvenanceKind,
};
use pietto_project_core::py::TableDefOrQueryDef;

use super::common::{DOCUMENT_KEYS, Normalized, json_document, normalized};

const FIELDS: &str = "    id: Int\n    email: Text | None\n    score: Int\n    bonus: Int | None\n";

const PRIVATE_JSON_FACTS: [&str; 12] = [
    "source_row_schemas",
    "relation_row_schemas",
    "relation_row_schema_states",
    "ProjectRowSchema",
    "ProjectRowField",
    "ProjectRowFieldProvenance",
    "row_expression_schema",
    "row_expression_type_facts",
    "dependency_placeholders",
    "lineage_placeholders",
    "derived_expression",
    "expression_value_types",
];

fn project(relation_source: &str) -> Normalized {
    normalized("row_schema", FIELDS, relation_source)
}

fn field_names(result: &Normalized, definition: &TableDefOrQueryDef) -> Vec<String> {
    result.model().relation_row_schemas[definition]
        .fields
        .keys()
        .cloned()
        .collect()
}

/// `_assert_state(semantic_result, definition, status, reason)`.
fn assert_state(
    result: &Normalized,
    definition: &TableDefOrQueryDef,
    status: Status,
    reason: Reason,
) {
    let state = &result.model().relation_row_schema_states[definition];
    assert_eq!(state.status, status);
    assert_eq!(state.reason, reason);
}

/// `_assert_direct_field_preserves_source_field_def(relation_field=..., source_field=..., expected_name=...)`.
fn assert_direct_field_preserves_source_field_def(
    relation_field: &ProjectRowField,
    source_field: &ProjectRowField,
    expected_name: Option<&str>,
) {
    assert_eq!(
        relation_field.name,
        expected_name.unwrap_or(&source_field.name)
    );
    assert!(Arc::ptr_eq(
        &relation_field.resolved_type,
        &source_field.resolved_type
    ));
    assert_eq!(relation_field.nullability, source_field.nullability);
    assert_eq!(relation_field.field_def, source_field.field_def);
    let provenance = relation_field.provenance.as_ref().expect("a provenance");
    assert_eq!(
        provenance.kind,
        ProjectRowFieldProvenanceKind::DirectProjection
    );
}

/// tests/test_project_row_schema_computed_aliases.py::test_computed_alias_over_concrete_source_schema_becomes_private_row_field
#[test]
fn test_computed_alias_over_concrete_source_schema_becomes_private_row_field() {
    let result = project(
        "query scored:\n    from users\n    select:\n        id\n        total = score + bonus\n",
    );
    assert!(result.semantic.ok());
    assert!(result.semantic.diagnostics.is_empty());
    let model = result.model();
    let source_schema = &model.source_row_schemas[&result.source("users")];
    let query = result.query("scored");
    let scored = TableDefOrQueryDef::QueryDef(query);
    let row_schema = &model.relation_row_schemas[&scored];
    assert_eq!(field_names(&result, &scored), ["id", "total"]);
    assert_direct_field_preserves_source_field_def(
        &row_schema.fields["id"],
        &source_schema.fields["id"],
        None,
    );
    let total = &row_schema.fields["total"];
    assert_eq!(total.name, "total");
    assert_eq!(total.resolved_type.name, "Int");
    assert_eq!(total.nullability, ProjectRowFieldNullability::Nullable);
    assert_eq!(total.field_def, None);
    let provenance = total.provenance.as_ref().expect("a provenance");
    assert_eq!(
        provenance.kind,
        ProjectRowFieldProvenanceKind::DerivedExpression
    );
    let symbol = &model.relation_resolutions[&result.ast.get(query).from_clause];
    assert!(Arc::ptr_eq(
        provenance.symbol.as_ref().expect("a symbol"),
        symbol
    ));
    assert_state(
        &result,
        &scored,
        Status::Concrete,
        Reason::DirectSourceConcrete,
    );
}

/// tests/test_project_row_schema_computed_aliases.py::test_renamed_direct_projection_still_preserves_source_native_field_def
#[test]
fn test_renamed_direct_projection_still_preserves_source_native_field_def() {
    let result = project(
        "query scored:\n    from users\n    select:\n        user_id = id\n        total = score + 1\n",
    );
    assert!(result.semantic.ok());
    assert!(result.semantic.diagnostics.is_empty());
    let model = result.model();
    let source_schema = &model.source_row_schemas[&result.source("users")];
    let scored = result.derived("scored");
    let row_schema = &model.relation_row_schemas[&scored];
    assert_eq!(field_names(&result, &scored), ["user_id", "total"]);
    assert_direct_field_preserves_source_field_def(
        &row_schema.fields["user_id"],
        &source_schema.fields["id"],
        Some("user_id"),
    );
    assert_eq!(row_schema.fields["total"].field_def, None);
}

/// tests/test_project_row_schema_computed_aliases.py::test_computed_alias_schema_propagates_through_query_to_query_multi_hop
#[test]
fn test_computed_alias_schema_propagates_through_query_to_query_multi_hop() {
    let result = project(concat!(
        "query seed:\n    from users\n    select:\n        total = score + 1\n",
        "query exported:\n    from seed\n    select:\n        total\n",
        "query final:\n    from exported\n    select:\n        final_total = total\n",
    ));
    assert!(result.semantic.ok());
    assert!(result.semantic.diagnostics.is_empty());
    let model = result.model();
    let [seed, exported, last] = ["seed", "exported", "final"].map(|name| result.derived(name));
    assert_eq!(field_names(&result, &seed), ["total"]);
    assert_eq!(field_names(&result, &exported), ["total"]);
    assert_eq!(field_names(&result, &last), ["final_total"]);
    assert_eq!(
        model.relation_row_schemas[&seed].fields["total"].field_def,
        None
    );
    assert_eq!(
        model.relation_row_schemas[&exported].fields["total"].field_def,
        None
    );
    let final_total = &model.relation_row_schemas[&last].fields["final_total"];
    assert_eq!(final_total.field_def, None);
    assert_eq!(final_total.resolved_type.name, "Int");
    assert_state(
        &result,
        &last,
        Status::Concrete,
        Reason::RelationUpstreamConcrete,
    );
}

/// tests/test_project_row_schema_computed_aliases.py::test_unknown_stays_non_concrete_while_null_division_and_aggregate_are_concrete
#[test]
fn test_unknown_stays_non_concrete_while_null_division_and_aggregate_are_concrete() {
    let result = project(concat!(
        "query nullish:\n    from users\n    select:\n        nothing = None\n",
        "query divided:\n    from users\n    select:\n        ratio = score / bonus\n",
        "query missing:\n    from users\n    select:\n        total = missing + 1\n",
        "query aggregate:\n    from users\n    select:\n        total = count()\n",
        "query grouped:\n    from users\n    group by:\n        email\n    select:\n        email\n",
    ));
    assert!(result.semantic.ok());
    assert!(result.semantic.diagnostics.is_empty());
    let model = result.model();
    let divided = result.derived("divided");
    assert_eq!(
        model.relation_row_schemas[&divided].fields["ratio"]
            .resolved_type
            .name,
        "Int"
    );
    assert_state(
        &result,
        &divided,
        Status::Concrete,
        Reason::DirectSourceConcrete,
    );
    let nullish = result.derived("nullish");
    let nothing = &model.relation_row_schemas[&nullish].fields["nothing"];
    assert_eq!(
        (nothing.resolved_type.kind, nothing.nullability),
        (
            ProjectResolvedTypeKind::Unknown,
            ProjectRowFieldNullability::Nullable
        )
    );
    assert_state(
        &result,
        &nullish,
        Status::Concrete,
        Reason::DirectSourceConcrete,
    );
    let missing = result.derived("missing");
    assert!(!model.relation_row_schemas.contains_key(&missing));
    assert_state(
        &result,
        &missing,
        Status::Deferred,
        Reason::DeferredPhase48Behavior,
    );
    let aggregate = result.derived("aggregate");
    assert_eq!(field_names(&result, &aggregate), ["total"]);
    assert_state(
        &result,
        &aggregate,
        Status::Concrete,
        Reason::DirectSourceConcrete,
    );
    let aggregate_facts: Vec<&String> = model.relation_aggregate_result_facts[&aggregate]
        .keys()
        .collect();
    assert_eq!(aggregate_facts, ["total"]);
    let grouped = result.derived("grouped");
    assert!(!model.relation_row_schemas.contains_key(&grouped));
    assert_state(
        &result,
        &grouped,
        Status::Deferred,
        Reason::AggregateOrGroupedDeferred,
    );
}

/// tests/test_project_row_schema_computed_aliases.py::test_bare_let_selected_output_becomes_concrete_in_slice7
#[test]
fn test_bare_let_selected_output_becomes_concrete_in_slice7() {
    let result = project(
        "query projected:\n    from users\n    let total = score + 1\n    select:\n        total\n",
    );
    assert!(result.semantic.ok());
    assert!(result.semantic.diagnostics.is_empty());
    let total = &result.model().relation_row_schemas[&result.derived("projected")].fields["total"];
    assert_eq!(total.resolved_type.name, "Int");
    assert_eq!(total.field_def, None);
    assert_eq!(
        total.provenance.as_ref().expect("a provenance").kind,
        ProjectRowFieldProvenanceKind::LetDerived
    );
}

/// tests/test_project_row_schema_computed_aliases.py::test_project_json_v2_keeps_computed_row_schema_facts_private
#[test]
fn test_project_json_v2_keeps_computed_row_schema_facts_private() {
    let result = project("query scored:\n    from users\n    select:\n        total = score + 1\n");
    let (keys, serialized) = json_document(&result);
    assert!(result.semantic.ok());
    assert!(
        result
            .model()
            .relation_row_schemas
            .contains_key(&result.derived("scored"))
    );
    assert_eq!(keys, DOCUMENT_KEYS);
    for private_fact in PRIVATE_JSON_FACTS {
        assert!(!serialized.contains(private_fact), "{private_fact}");
    }
}

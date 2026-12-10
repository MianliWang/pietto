//! `tests/test_project_let_scope_value_facts.py`: the private let-scope facts
//! of `build_empty_project_semantic_result` over a parse result whose scripts
//! are normalized by `normalize_query_names` (the Python helper's graft).

use std::sync::Arc;

use pietto_project_core::_project::let_scope_facts::{
    ProjectLetScopeFactsReason as Reason, ProjectLetScopeFactsStatus as Status,
};
use pietto_project_core::_project::model::{
    ProjectRowField, ProjectRowFieldNullability, ProjectRowFieldProvenanceKind,
};
use pietto_project_core::py::TableDefOrQueryDef;
use pietto_semantic::semantic::model::{EffectiveNullability, ValueTypeKind};

use super::common::{DOCUMENT_KEYS, Normalized, json_document, normalized};

const FIELDS: &str = "    id: Int\n    email: Text\n    score: Int\n    bonus: Int\n";

const PRIVATE_JSON_FACTS: [&str; 13] = [
    "relation_let_scope_facts",
    "ProjectRelationLetScopeFacts",
    "ProjectLetScopeFactsStatus",
    "ProjectLetScopeFactsReason",
    "let_scope_facts",
    "binding_expressions",
    "value_types",
    "upstream_concrete",
    "upstream_unknown",
    "upstream_deferred",
    "upstream_blocked",
    "let_diagnostics_suppressed",
    "missing_or_unknown_value_type",
];

fn project(relation_source: &str) -> Normalized {
    normalized("let_scope", FIELDS, relation_source)
}

fn names<K: ToString, V>(map: &indexmap::IndexMap<K, V>) -> Vec<String> {
    map.keys().map(ToString::to_string).collect()
}

/// `_assert_let_state(semantic_result, definition, status, reason)`.
fn assert_let_state(
    result: &Normalized,
    definition: TableDefOrQueryDef,
    status: Status,
    reason: Reason,
) {
    let facts = &result.model().relation_let_scope_facts[&definition];
    assert_eq!(facts.status, status);
    assert_eq!(facts.reason, reason);
    assert!(facts.value_types.is_empty());
}

/// `_assert_direct_field_preserves_source_field_def(relation_field, source_field)`.
fn assert_direct_field_preserves_source_field_def(
    relation_field: &ProjectRowField,
    source_field: &ProjectRowField,
) {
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

/// tests/test_project_let_scope_value_facts.py::test_legal_let_bindings_produce_private_value_facts
#[test]
fn test_legal_let_bindings_produce_private_value_facts() {
    let result = project(
        "query enriched:\n    from users\n    let total = score + bonus\n    let is_positive = total > 0\n    select:\n        id\n",
    );
    assert!(result.semantic.ok());
    assert!(result.semantic.diagnostics.is_empty());
    let enriched = result.query("enriched");
    let facts = &result.model().relation_let_scope_facts[&TableDefOrQueryDef::QueryDef(enriched)];
    assert_eq!(facts.status, Status::Concrete);
    assert_eq!(facts.reason, Reason::UpstreamConcrete);
    assert_eq!(facts.clause, result.ast.get(enriched).let_clause);
    let bindings: Vec<&str> = facts
        .bindings
        .iter()
        .map(|binding| result.ast.get(*binding).name.as_str())
        .collect();
    assert_eq!(bindings, ["total", "is_positive"]);
    assert_eq!(names(&facts.binding_expressions), ["total", "is_positive"]);
    for (index, name) in ["total", "is_positive"].into_iter().enumerate() {
        assert_eq!(
            facts.binding_expressions[name],
            result.ast.get(facts.bindings[index]).expression
        );
    }
    assert_eq!(names(&facts.value_types), ["total", "is_positive"]);
    for (name, type_name) in [("total", "Int"), ("is_positive", "Bool")] {
        let value_type = &facts.value_types[name];
        assert_eq!(value_type.kind, ValueTypeKind::Known);
        assert_eq!(value_type.resolved_type.name, type_name);
        assert_eq!(value_type.nullability, EffectiveNullability::Unknown);
    }
}

/// tests/test_project_let_scope_value_facts.py::test_absent_let_clause_has_deterministic_absent_facts
#[test]
fn test_absent_let_clause_has_deterministic_absent_facts() {
    let result = project("query passthrough:\n    from users\n    select:\n        id\n");
    assert!(result.semantic.ok());
    let facts = &result.model().relation_let_scope_facts[&result.derived("passthrough")];
    assert_eq!(facts.status, Status::Absent);
    assert_eq!(facts.reason, Reason::NoLetClause);
    assert_eq!(facts.clause, None);
    assert!(facts.bindings.is_empty());
    assert!(facts.binding_expressions.is_empty());
    assert!(facts.value_types.is_empty());
}

/// tests/test_project_let_scope_value_facts.py::test_selected_let_output_uses_concrete_private_let_facts
#[test]
fn test_selected_let_output_uses_concrete_private_let_facts() {
    let result = project(
        "query projected:\n    from users\n    let total = score + 1\n    select:\n        total\n",
    );
    assert!(result.semantic.ok());
    assert!(result.semantic.diagnostics.is_empty());
    let projected = result.derived("projected");
    let field = &result.model().relation_row_schemas[&projected].fields["total"];
    assert_eq!(field.resolved_type.name, "Int");
    assert_eq!(field.field_def, None);
    assert_eq!(
        field.provenance.as_ref().expect("a provenance").kind,
        ProjectRowFieldProvenanceKind::LetDerived
    );
    let facts = &result.model().relation_let_scope_facts[&projected];
    assert_eq!(facts.status, Status::Concrete);
    assert_eq!(facts.reason, Reason::UpstreamConcrete);
    assert_eq!(names(&facts.binding_expressions), ["total"]);
    assert_eq!(names(&facts.value_types), ["total"]);
}

/// tests/test_project_let_scope_value_facts.py::test_upstream_non_concrete_states_short_circuit_let_facts
#[test]
fn test_upstream_non_concrete_states_short_circuit_let_facts() {
    let result = project(concat!(
        "query unknown_seed:\n    from users\n    select:\n        missing\n",
        "query from_unknown:\n    from unknown_seed\n    let total = id + 1\n    select:\n        id\n",
        "query deferred_seed:\n    from users\n    group by:\n        score\n    select:\n        score\n",
        "query from_deferred:\n    from deferred_seed\n    let total = score + 1\n    select:\n        score\n",
        "query unresolved:\n    from missing_relation\n    let total = id + 1\n    select:\n        id\n",
    ));
    assert!(!result.semantic.ok());
    for (name, status, reason) in [
        ("from_unknown", Status::Unknown, Reason::UpstreamUnknown),
        ("from_deferred", Status::Deferred, Reason::UpstreamDeferred),
        ("unresolved", Status::Blocked, Reason::UpstreamBlocked),
    ] {
        assert_let_state(&result, result.derived(name), status, reason);
    }
}

/// tests/test_project_let_scope_value_facts.py::test_computed_alias_behavior_from_slice5_is_unchanged
#[test]
fn test_computed_alias_behavior_from_slice5_is_unchanged() {
    let result =
        project("query scored:\n    from users\n    select:\n        total = score + bonus\n");
    assert!(result.semantic.ok());
    assert!(result.semantic.diagnostics.is_empty());
    let scored = result.query("scored");
    let total =
        &result.model().relation_row_schemas[&TableDefOrQueryDef::QueryDef(scored)].fields["total"];
    assert_eq!(total.name, "total");
    assert_eq!(total.resolved_type.name, "Int");
    assert_eq!(total.nullability, ProjectRowFieldNullability::Unknown);
    assert_eq!(total.field_def, None);
    let provenance = total.provenance.as_ref().expect("a provenance");
    assert_eq!(
        provenance.kind,
        ProjectRowFieldProvenanceKind::DerivedExpression
    );
    let symbol = &result.model().relation_resolutions[&result.ast.get(scored).from_clause];
    assert!(Arc::ptr_eq(
        provenance.symbol.as_ref().expect("a symbol"),
        symbol
    ));
}

/// tests/test_project_let_scope_value_facts.py::test_direct_renamed_multi_hop_projection_behavior_is_unchanged
#[test]
fn test_direct_renamed_multi_hop_projection_behavior_is_unchanged() {
    let result = project(concat!(
        "query seed:\n    from users\n    select:\n        user_id = id\n",
        "query exported:\n    from seed\n    select:\n        final_id = user_id\n",
    ));
    assert!(result.semantic.ok());
    assert!(result.semantic.diagnostics.is_empty());
    let model = result.model();
    let source_field = &model.source_row_schemas[&result.source("users")].fields["id"];
    let seed = result.derived("seed");
    let exported = result.derived("exported");
    assert_direct_field_preserves_source_field_def(
        &model.relation_row_schemas[&seed].fields["user_id"],
        source_field,
    );
    assert_direct_field_preserves_source_field_def(
        &model.relation_row_schemas[&exported].fields["final_id"],
        source_field,
    );
    assert!(model.relation_let_scope_facts[&seed].value_types.is_empty());
    assert!(
        model.relation_let_scope_facts[&exported]
            .value_types
            .is_empty()
    );
}

/// tests/test_project_let_scope_value_facts.py::test_project_json_v2_keeps_let_scope_facts_private
#[test]
fn test_project_json_v2_keeps_let_scope_facts_private() {
    let result = project(
        "query enriched:\n    from users\n    let total = score + bonus\n    select:\n        id\n",
    );
    let (keys, serialized) = json_document(&result);
    assert!(result.semantic.ok());
    assert!(
        result
            .model()
            .relation_let_scope_facts
            .contains_key(&result.derived("enriched"))
    );
    assert_eq!(keys, DOCUMENT_KEYS);
    for private_fact in PRIVATE_JSON_FACTS {
        assert!(!serialized.contains(private_fact), "{private_fact}");
    }
}

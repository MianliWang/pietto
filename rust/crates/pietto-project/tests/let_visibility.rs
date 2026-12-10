//! Let-scope facts and selected-let row provenance of a flat project. Ported from the
//! Python `tests/test_semantic_let_visibility.py`, whose subject (`pietto._project`) the
//! native wheel removes; its public diagnostics stay there.

use crate::common;

use std::sync::Arc;

use common::{Project, users_module};
use pietto_project_core::_project::let_scope_facts::{
    ProjectLetScopeFactsReason, ProjectLetScopeFactsStatus,
};
use pietto_project_core::_project::model::*;
use pietto_project_core::_project::row_dependency_graph::{
    ProjectRowDependencyGraphReason, ProjectRowDependencyGraphStatus,
};
use pietto_project_core::_project::row_lineage::{
    ProjectRowLineageReason, ProjectRowLineageStatus,
};

fn project(name: &str, relations: &str) -> Project {
    Project::new(
        &format!("let_visibility_{name}"),
        1,
        &[("models.pietto", &users_module(relations))],
    )
}

fn let_facts(
    p: &Project,
    relation: &str,
) -> (ProjectLetScopeFactsStatus, ProjectLetScopeFactsReason) {
    let facts = &p.model().relation_let_scope_facts[&p.relation(relation)];
    (facts.status, facts.reason)
}

fn kind(field: &ProjectRowField) -> ProjectRowFieldProvenanceKind {
    field.provenance.as_ref().expect("a provenance").kind
}

fn assert_let_derived(field: &ProjectRowField) {
    assert!(field.field_def.is_none());
    assert_eq!(kind(field), ProjectRowFieldProvenanceKind::LetDerived);
}

const SUPPRESSED: (ProjectLetScopeFactsStatus, ProjectLetScopeFactsReason) = (
    ProjectLetScopeFactsStatus::Unknown,
    ProjectLetScopeFactsReason::LetDiagnosticsSuppressed,
);

#[test]
fn exact_unaliased_selected_let_output_is_let_derived() {
    let p = project(
        "unaliased",
        "query projected:\n    from users\n    let total = score + bonus\n    select:\n        total\n",
    );
    assert!(p.ok());
    assert_eq!(
        let_facts(&p, "projected"),
        (
            ProjectLetScopeFactsStatus::Concrete,
            ProjectLetScopeFactsReason::UpstreamConcrete
        )
    );
    let facts = &p.model().relation_let_scope_facts[&p.relation("projected")];
    assert_eq!(facts.value_types.keys().collect::<Vec<_>>(), ["total"]);
    assert_let_derived(&p.field("projected", "total"));
}

#[test]
fn direct_input_field_keeps_priority_over_local_let() {
    let p = project(
        "direct_priority",
        "query projected:\n    from users\n    let score = bonus\n    select:\n        score\n",
    );
    assert!(p.ok());
    let (_, users) = p
        .model()
        .source_row_schemas
        .iter()
        .find(|(id, _)| p.ast.get(**id).name == "users")
        .expect("users");
    let field = p.field("projected", "score");
    assert_eq!(let_facts(&p, "projected"), SUPPRESSED);
    assert_eq!(field.field_def, users.fields["score"].field_def);
    assert!(field.field_def.is_some());
    assert_eq!(
        kind(&field),
        ProjectRowFieldProvenanceKind::DirectProjection
    );
}

#[test]
fn aliased_selected_let_reference_is_let_derived() {
    let p = project(
        "aliased",
        "query projected:\n    from users\n    let total = score + bonus\n    select:\n        exported_total = total\n",
    );
    assert!(p.ok());
    assert_let_derived(&p.field("projected", "exported_total"));
}

#[test]
fn alias_output_conflict_keeps_let_facts_non_concrete() {
    let p = project(
        "alias_conflict",
        "query projected:\n    from users\n    let total = score + bonus\n    select:\n        total = id\n",
    );
    assert!(p.ok());
    assert_eq!(let_facts(&p, "projected"), SUPPRESSED);
    assert_eq!(
        kind(&p.field("projected", "total")),
        ProjectRowFieldProvenanceKind::DirectProjection
    );
}

#[test]
fn invalid_let_cases_do_not_make_selected_outputs_concrete() {
    for (name, body, message) in [
        (
            "duplicate",
            "    let total = score\n    let total = bonus\n    select:\n        total\n",
            "Unknown field: total",
        ),
        (
            "source_shadow",
            "    let users = score\n    select:\n        users\n",
            "Unknown field: users",
        ),
        (
            "self_reference",
            "    let total = total + bonus\n    select:\n        total\n",
            "Unknown field: total",
        ),
        (
            "later_reference",
            "    let total = subtotal + bonus\n    let subtotal = score\n    select:\n        total\n",
            "Unknown field: total",
        ),
        (
            "aggregate_let",
            "    let total = sum(score)\n    select:\n        total\n",
            "Unknown field: total",
        ),
    ] {
        let p = project(name, &format!("query {name}:\n    from users\n{body}"));
        assert!(!p.ok(), "{name}");
        assert_eq!(let_facts(&p, name), SUPPRESSED, "{name}");
        assert!(
            p.model().relation_row_schemas[&p.relation(name)].is_unknown,
            "{name}"
        );
        assert!(
            p.diagnostics()
                .contains(&("PIE-S2102".to_owned(), message.to_owned())),
            "{name}"
        );
    }
}

#[test]
fn qualified_let_reference_stays_unknown() {
    let p = project(
        "qualified",
        "query projected:\n    from users\n    let total = score + bonus\n    select:\n        exported_total = users.total\n",
    );
    assert!(!p.ok());
    assert!(p.model().relation_row_schemas[&p.relation("projected")].is_unknown);
    assert_eq!(
        p.diagnostics(),
        [(
            "PIE-S2102".to_owned(),
            "Unknown field: users.total".to_owned()
        )]
    );
}

#[test]
fn invalid_grouped_selected_let_output_schema_is_unknown() {
    let p = project(
        "grouped",
        "query grouped:\n    from users\n    let total = score + bonus\n    group by:\n        email\n    select:\n        total\n",
    );
    assert!(p.ok());
    let model = p.model();
    let grouped = p.relation("grouped");
    let state = &model.relation_row_schema_states[&grouped];
    assert_eq!(state.status, ProjectRelationRowSchemaStatus::Unknown);
    assert_eq!(
        state.reason,
        ProjectRelationRowSchemaReason::InvalidAggregateOrGroupedOutput
    );
    let schema = state.schema.as_ref().expect("a schema");
    assert!(Arc::ptr_eq(schema, &model.relation_row_schemas[&grouped]));
    assert!(schema.is_unknown);
    assert!(schema.fields.is_empty());
    assert!(!model.relation_aggregate_result_facts.contains_key(&grouped));
    let graph = &model.relation_row_dependency_graphs[&grouped];
    assert_eq!(graph.status, ProjectRowDependencyGraphStatus::Unknown);
    assert_eq!(
        graph.reason,
        ProjectRowDependencyGraphReason::InvalidAggregateOrGroupedOutput
    );
    assert!(graph.nodes.is_empty() && graph.edges.is_empty());
    let lineage = &model.relation_row_lineages[&grouped];
    assert_eq!(lineage.status, ProjectRowLineageStatus::Unknown);
    assert_eq!(
        lineage.reason,
        ProjectRowLineageReason::InvalidAggregateOrGroupedOutput
    );
    assert!(lineage.facts.is_empty());
}

#[test]
fn multi_hop_let_derived_field_keeps_field_def_none() {
    let p = project(
        "multi_hop",
        "query seed:\n    from users\n    let total = score + bonus\n    select:\n        total\n\
         query exported:\n    from seed\n    select:\n        final_total = total\n",
    );
    assert!(p.ok());
    assert_let_derived(&p.field("seed", "total"));
    let final_total = p.field("exported", "final_total");
    assert!(final_total.field_def.is_none());
    assert_eq!(
        kind(&final_total),
        ProjectRowFieldProvenanceKind::DirectProjection
    );
}

#[test]
fn computed_alias_remains_derived_expression() {
    let p = project(
        "computed",
        "query projected:\n    from users\n    select:\n        total = score + bonus\n",
    );
    assert!(p.ok());
    let field = p.field("projected", "total");
    assert!(field.field_def.is_none());
    assert_eq!(
        kind(&field),
        ProjectRowFieldProvenanceKind::DerivedExpression
    );
}

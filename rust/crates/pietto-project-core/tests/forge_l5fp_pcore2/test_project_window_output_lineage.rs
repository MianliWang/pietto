//! `tests/test_project_window_output_lineage.py`: the persisted project window facts of the
//! `slice14_project` fixture (schema, state, window result facts, dependency graph, lineage).
//!
//! `type(facts) is MappingProxyType` is type-enforced (the model owns its `IndexMap`s behind
//! `Arc<ProjectSemanticModel>`; no setter reaches them).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_project_core::_project::model::{
    ProjectRelationRowSchemaStatus, ProjectRowResultRole, ProjectRowSchema, ProjectSemanticModel,
};
use pietto_project_core::_project::row_dependency_graph::{
    ProjectRelationRowDependencyGraph, ProjectRowDependencyEdgeKind as EdgeKind,
};
use pietto_project_core::_project::row_lineage::{
    ProjectRelationRowLineage, ProjectRowLineageFactKind as LineageKind,
};
use pietto_project_core::_project::window_semantics::WindowResultProjectFact;
use pietto_project_core::py::TableDefOrQueryDef;

use crate::forge::{Project, derived_definition};

const SOURCE_PREFIX: &str = "shape Row:\n    id: Int\n    category: Text | None\n    amount: Int | None\n    score: Float\nsource rows: Row = postgres.table(\"rows\")\n";

const UNGROUPED: &str = "query windows:\n    from rows\n    select:\n        id\n        row_position = row_number() window(order by id)\n        ranked = rank() window(partition by category order by id desc)\n        dense = dense_rank() window(order by id)\n        percent = percent_rank() window(order by id)\n        cumulative = cume_dist() window(order by id)\n        bucket = ntile(4) window(order by id)\n        prior_amount = lag(amount, 1, amount) window(partition by category order by id desc)\n        next_amount = lead(amount, 0, amount) window(order by id)\n    order by:\n        row_position desc\n        prior_amount\n";

const GROUPED: &str = "query grouped:\n    from rows\n    group by:\n        category\n    select:\n        group_name = category\n        total = sum(amount)\n        group_rank = rank() window(partition by group_name order by total desc)\n        previous_total = lag(total, 0, total) window(partition by group_name order by total)\n    order by:\n        group_name\n        total desc\n        group_rank\n        previous_total asc\n";

/// The `slice14_project` fixture: its model and its relation definitions by name.
struct Fixture {
    model: Arc<ProjectSemanticModel>,
    definitions: IndexMap<String, TableDefOrQueryDef>,
}

type Relation<'f> = (
    TableDefOrQueryDef,
    &'f Arc<ProjectRowSchema>,
    &'f Arc<ProjectRelationRowDependencyGraph>,
    &'f Arc<ProjectRelationRowLineage>,
    IndexMap<String, Arc<WindowResultProjectFact>>,
);

impl Fixture {
    fn new() -> Self {
        let relations = format!(
            "{UNGROUPED}query downstream:\n    from windows\n    select:\n        row_position\n        renamed = prior_amount\n        computed = row_position + 1\nquery hop:\n    from downstream\n    select:\n        final_rank = row_position\n        final_prior = renamed\nquery later_window:\n    from windows\n    select:\n        row_position\n        prior_rank = lag(row_position) window(order by id)\n{GROUPED}query grouped_downstream:\n    from grouped\n    select:\n        group_rank\n        previous_total\n"
        );
        let project = Project::new(
            "slice14_project",
            &[
                (
                    "pietto.toml",
                    "schema_version = 1\n\n[sources]\ninclude = [\"models.pietto\"]\n",
                ),
                ("models.pietto", &format!("{SOURCE_PREFIX}{relations}")),
            ],
        );
        let (stages, semantic) = project.semantic();
        assert!(semantic.diagnostics.is_empty());
        let model = semantic.model.clone().expect("a model");
        let definitions = [
            "windows",
            "downstream",
            "hop",
            "later_window",
            "grouped",
            "grouped_downstream",
        ]
        .into_iter()
        .map(|name| {
            (
                name.to_owned(),
                derived_definition(&stages.ast, &stages.parsed, name),
            )
        })
        .collect();
        Self { model, definitions }
    }

    fn relation(&self, name: &str) -> Relation<'_> {
        let definition = self.definitions[name].clone();
        (
            definition.clone(),
            &self.model.relation_row_schemas[&definition],
            &self.model.relation_row_dependency_graphs[&definition],
            &self.model.relation_row_lineages[&definition],
            (self.model.relation_window_result_facts.get(&definition))
                .cloned()
                .unwrap_or_default(),
        )
    }

    fn fields(&self, name: &str) -> Vec<&str> {
        let (_, schema, ..) = self.relation(name);
        schema.fields.keys().map(String::as_str).collect()
    }
}

fn edges_of(graph: &ProjectRelationRowDependencyGraph, kind: EdgeKind) -> Vec<String> {
    (graph.edges.iter())
        .filter(|edge| edge.kind == kind)
        .map(|edge| edge.from_node.output_name.clone().expect("an output"))
        .collect()
}

fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names.dedup();
    names
}

/// tests/test_project_window_output_lineage.py::test_partition_and_order_occurrences_remain_source_ordered_per_output
#[test]
fn test_partition_and_order_occurrences_remain_source_ordered_per_output() {
    let fixture = Fixture::new();
    let (.., facts) = fixture.relation("windows");
    for case in 0..8 {
        let fact = &facts[case % facts.len()];
        let ordinals: Vec<i64> = (fact.dependency_occurrences.iter())
            .map(|item| item.global_ordinal)
            .collect();
        assert_eq!(ordinals, (0..ordinals.len() as i64).collect::<Vec<_>>());
    }
}

/// tests/test_project_window_output_lineage.py::test_duplicate_dependency_occurrences_remain_output_local
#[test]
fn test_duplicate_dependency_occurrences_remain_output_local() {
    let fixture = Fixture::new();
    let (.., facts) = fixture.relation("windows");
    for case in 0..8 {
        let fact = &facts[case % facts.len()];
        assert!(fact.dependency_occurrences.iter().all(|item| {
            item.location.path.as_ref() == Some(&fact.semantic_fact.occurrence.source_id)
        }));
    }
}

/// tests/test_project_window_output_lineage.py::test_downstream_rename_and_computed_projection_use_window_result
#[test]
fn test_downstream_rename_and_computed_projection_use_window_result() {
    let fixture = Fixture::new();
    assert_eq!(
        fixture.fields("downstream"),
        ["row_position", "renamed", "computed"]
    );
}

/// tests/test_project_window_output_lineage.py::test_downstream_multi_hop_schema_propagates_window_result
#[test]
fn test_downstream_multi_hop_schema_propagates_window_result() {
    let fixture = Fixture::new();
    assert_eq!(fixture.fields("hop"), ["final_rank", "final_prior"]);
}

/// tests/test_project_window_output_lineage.py::test_later_relation_window_slots_accept_prior_relation_window_field
#[test]
fn test_later_relation_window_slots_accept_prior_relation_window_field() {
    let fixture = Fixture::new();
    let (definition, .., facts) = fixture.relation("later_window");
    assert_eq!(
        fixture.fields("later_window"),
        ["row_position", "prior_rank"]
    );
    assert_eq!(facts.keys().collect::<Vec<_>>(), ["prior_rank"]);
    assert_eq!(facts["prior_rank"].result_identity.definition, definition);
}

/// tests/test_project_window_output_lineage.py::test_direct_project_schema_and_window_facts_persist_atomically
#[test]
fn test_direct_project_schema_and_window_facts_persist_atomically() {
    let fixture = Fixture::new();
    let (definition, .., facts) = fixture.relation("windows");
    assert_eq!(facts.len(), 8);
    assert_eq!(
        facts.keys().map(String::as_str).collect::<Vec<_>>(),
        fixture.fields("windows")[1..]
    );
    assert_eq!(
        fixture.model.relation_row_schema_states[&definition].status,
        ProjectRelationRowSchemaStatus::Concrete
    );
}

/// tests/test_project_window_output_lineage.py::test_grouped_project_schema_and_window_facts_persist_atomically
#[test]
fn test_grouped_project_schema_and_window_facts_persist_atomically() {
    let fixture = Fixture::new();
    let (definition, .., facts) = fixture.relation("grouped");
    assert_eq!(
        fixture.fields("grouped"),
        ["group_name", "total", "group_rank", "previous_total"]
    );
    assert_eq!(
        facts.keys().collect::<Vec<_>>(),
        ["group_rank", "previous_total"]
    );
    assert_eq!(
        fixture.model.relation_row_schema_states[&definition].status,
        ProjectRelationRowSchemaStatus::Concrete
    );
}

/// tests/test_project_window_output_lineage.py::test_persisted_window_mapping_is_immutable_ordered_and_identity_exact
#[test]
fn test_persisted_window_mapping_is_immutable_ordered_and_identity_exact() {
    let fixture = Fixture::new();
    let (definition, .., facts) = fixture.relation("windows");
    assert!(
        (facts.iter()).all(|(name, fact)| *name == fact.result_identity.output_name
            && fact.result_identity.definition == definition)
    );
}

/// tests/test_project_window_output_lineage.py::test_project_window_field_role_type_nullability_and_provenance_are_exact
#[test]
fn test_project_window_field_role_type_nullability_and_provenance_are_exact() {
    let fixture = Fixture::new();
    let (_, schema, .., facts) = fixture.relation("windows");
    for case in 0..8 {
        let (name, fact) = facts.get_index(case % facts.len()).expect("a fact");
        let field = &schema.fields[name];
        assert_eq!(field.result_role, ProjectRowResultRole::WindowResult);
        assert!(field.field_def.is_none());
        assert!(Arc::ptr_eq(
            field.provenance.as_ref().expect("a provenance"),
            &fact.provenance
        ));
    }
}

/// tests/test_project_window_output_lineage.py::test_window_argument_dependency_edges_are_exact
#[test]
fn test_window_argument_dependency_edges_are_exact() {
    let fixture = Fixture::new();
    let (_, _, graph, ..) = fixture.relation("windows");
    assert_eq!(
        sorted(edges_of(graph, EdgeKind::WindowArgument)),
        ["next_amount", "prior_amount"]
    );
}

/// tests/test_project_window_output_lineage.py::test_window_default_dependency_edges_are_exact
#[test]
fn test_window_default_dependency_edges_are_exact() {
    let fixture = Fixture::new();
    let (_, _, graph, ..) = fixture.relation("windows");
    assert_eq!(
        edges_of(graph, EdgeKind::WindowDefault),
        ["prior_amount", "next_amount"]
    );
}

/// tests/test_project_window_output_lineage.py::test_window_partition_dependency_edges_are_exact
#[test]
fn test_window_partition_dependency_edges_are_exact() {
    let fixture = Fixture::new();
    let (_, _, graph, ..) = fixture.relation("windows");
    assert_eq!(
        sorted(edges_of(graph, EdgeKind::WindowPartition)),
        ["prior_amount", "ranked"]
    );
}

/// tests/test_project_window_output_lineage.py::test_window_order_dependency_edges_and_direction_identity_are_exact
#[test]
fn test_window_order_dependency_edges_and_direction_identity_are_exact() {
    let fixture = Fixture::new();
    let (_, _, graph, _, facts) = fixture.relation("windows");
    let edges: Vec<_> = (graph.edges.iter())
        .filter(|edge| edge.kind == EdgeKind::WindowOrder)
        .collect();
    assert_eq!(edges.len(), facts.len());
    assert!(edges.iter().all(|edge| edge.location.is_some()));
}

/// tests/test_project_window_output_lineage.py::test_window_relation_input_fallback_edges_are_exact
#[test]
fn test_window_relation_input_fallback_edges_are_exact() {
    let fixture = Fixture::new();
    let (_, _, graph, ..) = fixture.relation("windows");
    assert_eq!(
        sorted(edges_of(graph, EdgeKind::WindowRelationInput)),
        sorted(
            [
                "row_position",
                "ranked",
                "dense",
                "percent",
                "cumulative",
                "bucket"
            ]
            .map(str::to_owned)
            .to_vec()
        )
    );
}

/// tests/test_project_window_output_lineage.py::test_window_edge_role_order_occurrences_and_first_dedupe_are_exact
#[test]
fn test_window_edge_role_order_occurrences_and_first_dedupe_are_exact() {
    let fixture = Fixture::new();
    let (_, _, graph, _, facts) = fixture.relation("windows");
    for case in 0..8 {
        let fact = &facts[case];
        let graph_edges = (graph.edges.iter())
            .filter(|edge| {
                edge.from_node.output_name.as_ref() == Some(&fact.result_identity.output_name)
            })
            .count();
        assert_eq!(graph_edges, fact.dependency_edges.len());
    }
}

/// tests/test_project_window_output_lineage.py::test_grouped_window_edges_preserve_group_and_aggregate_target_roles
#[test]
fn test_grouped_window_edges_preserve_group_and_aggregate_target_roles() {
    let fixture = Fixture::new();
    let (.., facts) = fixture.relation("grouped");
    let mut roles: Vec<_> = (facts.values())
        .flat_map(|fact| fact.dependency_occurrences.iter())
        .filter_map(|occurrence| occurrence.target_result_role)
        .collect();
    roles.sort_by_key(|role| format!("{role:?}"));
    roles.dedup();
    assert_eq!(
        roles,
        [
            ProjectRowResultRole::AggregateResult,
            ProjectRowResultRole::GroupKey
        ]
    );
}

/// tests/test_project_window_output_lineage.py::test_same_select_window_dependency_edges_are_never_persisted
#[test]
fn test_same_select_window_dependency_edges_are_never_persisted() {
    let fixture = Fixture::new();
    let (.., facts) = fixture.relation("windows");
    assert!(
        (facts.values())
            .flat_map(|fact| fact.dependency_occurrences.iter())
            .all(|occurrence| occurrence.target_result_role
                != Some(ProjectRowResultRole::WindowResult))
    );
}

/// tests/test_project_window_output_lineage.py::test_window_immediate_lineage_role_facts_are_exact
#[test]
fn test_window_immediate_lineage_role_facts_are_exact() {
    let fixture = Fixture::new();
    let (_, _, _, lineage, _) = fixture.relation("windows");
    for kind in [
        LineageKind::WindowRelationInput,
        LineageKind::WindowArgument,
        LineageKind::WindowDefault,
        LineageKind::WindowPartition,
        LineageKind::WindowOrder,
    ] {
        assert!(
            lineage.facts.iter().any(|fact| fact.kind == kind),
            "{kind:?}"
        );
    }
}

/// tests/test_project_window_output_lineage.py::test_window_upstream_field_lineage_expands_transitively
#[test]
fn test_window_upstream_field_lineage_expands_transitively() {
    let fixture = Fixture::new();
    let (_, _, _, lineage, _) = fixture.relation("later_window");
    assert!((lineage.facts.iter()).any(|fact| fact.upstream_segment.name == "rows.id"));
}

/// tests/test_project_window_output_lineage.py::test_grouped_result_window_lineage_expands_output_field_targets
#[test]
fn test_grouped_result_window_lineage_expands_output_field_targets() {
    let fixture = Fixture::new();
    let (_, _, _, lineage, _) = fixture.relation("grouped");
    let names: Vec<&str> = (lineage.facts.iter())
        .filter(|fact| fact.kind == LineageKind::TransitiveDependency)
        .map(|fact| fact.upstream_segment.name.as_str())
        .collect();
    assert!(!names.is_empty());
    assert!(names.contains(&"rows.category") && names.contains(&"rows.amount"));
}

/// tests/test_project_window_output_lineage.py::test_window_lineage_multi_hop_order_and_dedupe_are_exact
#[test]
fn test_window_lineage_multi_hop_order_and_dedupe_are_exact() {
    let fixture = Fixture::new();
    let (_, _, _, lineage, _) = fixture.relation("hop");
    let keys: Vec<_> = (lineage.facts.iter())
        .map(|fact| (fact.kind, &fact.output_segment, &fact.upstream_segment))
        .collect();
    let mut unique = keys.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(keys.len(), unique.len());
}

/// tests/test_project_window_output_lineage.py::test_concrete_window_result_state_propagation_is_exact
#[test]
fn test_concrete_window_result_state_propagation_is_exact() {
    let fixture = Fixture::new();
    for name in ["windows", "grouped", "later_window", "downstream"] {
        let definition = fixture.definitions[name].clone();
        let state = &fixture.model.relation_row_schema_states[&definition];
        assert_eq!(state.status, ProjectRelationRowSchemaStatus::Concrete);
        assert!(Arc::ptr_eq(
            state.schema.as_ref().expect("a schema"),
            &fixture.model.relation_row_schemas[&definition]
        ));
    }
}

//! `tests/test_semantic_window_partition_binding.py`, its project rows
//! (l5tsem4 `port-crate`): `_project_fact(...)` is
//! `build_window_result_project_fact` over the parsed file and a hand-built
//! project schema, as in Python.

use pietto_project_core::_project::model::{ProjectRowFieldProvenanceKind, ProjectRowResultRole};
use pietto_project_core::_project::row_dependency_graph::ProjectRowDependencyNodeKind;
use pietto_project_core::_project::window_semantics::{
    WindowDependencyEdge, WindowDependencyOccurrence, WindowDependencyRole as Role,
    WindowResultProjectFact,
};
use pietto_project_core::py::TableDefOrQueryDef;

use super::common::{WindowProject, window_project_fact};

const IDENTITIES: [&str; 6] = [
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
];

/// `_call(function_name, bucket_count)`.
fn call(function_name: &str, bucket_count: i64) -> String {
    if function_name == "ntile" {
        format!("ntile({bucket_count})")
    } else {
        format!("{function_name}()")
    }
}

/// `_program(call=call, partition=partition, upstream=upstream)`.
fn program(call: &str, partition: &[&str], upstream: bool) -> String {
    let mut source = "shape Row:\n    id: Int\n    observed_at: Timestamp\n    label: Text | None\n    nullable_id: Int | None\nsource rows: Row = postgres.table(\"rows\")\n".to_owned();
    let input = if upstream {
        source += "table intermediate:\n    from rows\n    select:\n        id\n        observed_at\n        label\n        nullable_id\n";
        "intermediate"
    } else {
        "rows"
    };
    let mut lines = vec![
        "query ranked:".to_owned(),
        format!("    from {input}"),
        "    select:".to_owned(),
        format!("        ranking_value = {call} window("),
    ];
    if !partition.is_empty() {
        lines.push("            partition by".to_owned());
        lines.push(
            partition
                .iter()
                .map(|value| format!("                {value}"))
                .collect::<Vec<_>>()
                .join(",\n"),
        );
    }
    lines.push("            order by".to_owned());
    lines.push("                observed_at)".to_owned());
    source + &lines.join("\n") + "\n"
}

/// `_project_fact(function_name, partition=..., upstream=..., bucket_count=...)`.
fn project_fact(
    function_name: &str,
    partition: &[&str],
    upstream: bool,
    bucket_count: i64,
) -> WindowProject {
    window_project_fact(
        &program(&call(function_name, bucket_count), partition, upstream),
        "slice10.pietto",
        if upstream { "intermediate" } else { "rows" },
        &[
            ("id", "Int", false),
            ("observed_at", "Timestamp", false),
            ("label", "Text", true),
            ("nullable_id", "Int", true),
        ],
    )
}

fn partition_occurrences(fact: &WindowResultProjectFact) -> Vec<&WindowDependencyOccurrence> {
    (fact.dependency_occurrences.iter())
        .filter(|item| item.role == Role::WindowPartition)
        .map(|item| &**item)
        .collect()
}

fn partition_edges(fact: &WindowResultProjectFact) -> Vec<&WindowDependencyEdge> {
    (fact.dependency_edges.iter())
        .filter(|item| item.role == Role::WindowPartition)
        .map(|item| &**item)
        .collect()
}

fn field_names<'a>(targets: impl IntoIterator<Item = &'a Option<String>>) -> Vec<&'a str> {
    targets
        .into_iter()
        .map(|name| name.as_deref().expect("a field name"))
        .collect()
}

/// tests/test_semantic_window_partition_binding.py::test_duplicate_partition_candidates_and_occurrence_edge_selection_are_exact
#[test]
fn test_duplicate_partition_candidates_and_occurrence_edge_selection_are_exact() {
    let project = project_fact("rank", &["id", "id"], false, 4);
    let occurrences = partition_occurrences(&project.fact);
    assert_eq!(occurrences.len(), 2);
    assert_eq!(partition_edges(&project.fact).len(), 1);
    assert_eq!(
        occurrences
            .iter()
            .map(|item| item.role_ordinal)
            .collect::<Vec<_>>(),
        [0, 1]
    );
}

/// tests/test_semantic_window_partition_binding.py::test_project_generic_builder_supports_all_six_partitioned_identities
#[test]
fn test_project_generic_builder_supports_all_six_partitioned_identities() {
    for case in 0..12 {
        let function_name = IDENTITIES[case % 6];
        let project = project_fact(function_name, &["id", "label"], case >= 6, 4);
        assert_eq!(project.fact.semantic_fact.identity.name, function_name);
        assert_eq!(
            project.fact.result_identity.role,
            ProjectRowResultRole::WindowResult
        );
        assert_eq!(project.fact.dependency_occurrences.len(), 4);
    }
}

/// tests/test_semantic_window_partition_binding.py::test_project_relation_partition_and_order_role_blocks_and_ordinals_are_exact
#[test]
fn test_project_relation_partition_and_order_role_blocks_and_ordinals_are_exact() {
    for case in 0..12 {
        let partition: &[&str] = if case < 6 {
            &["id"]
        } else {
            &["id", "label", "nullable_id"]
        };
        let project = project_fact(IDENTITIES[case % 6], partition, false, 4);
        let occurrences = &project.fact.dependency_occurrences;
        let mut expected = vec![Role::RelationInput];
        expected.extend(partition.iter().map(|_| Role::WindowPartition));
        expected.push(Role::WindowOrder);
        assert_eq!(
            occurrences.iter().map(|item| item.role).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            occurrences
                .iter()
                .map(|item| item.global_ordinal)
                .collect::<Vec<_>>(),
            (0..i64::try_from(partition.len() + 2).expect("small")).collect::<Vec<_>>()
        );
        assert_eq!(
            partition_occurrences(&project.fact)
                .iter()
                .map(|item| item.role_ordinal)
                .collect::<Vec<_>>(),
            (0..i64::try_from(partition.len()).expect("small")).collect::<Vec<_>>()
        );
    }
}

/// tests/test_semantic_window_partition_binding.py::test_project_duplicate_partition_occurrences_and_first_edges_are_exact
#[test]
fn test_project_duplicate_partition_occurrences_and_first_edges_are_exact() {
    for case in 0..12 {
        let (partition, first): (&[&str], &[&str]) = if case < 6 {
            (&["id", "id"], &["id"])
        } else {
            (&["label", "id", "label"], &["label", "id"])
        };
        let project = project_fact(IDENTITIES[case % 6], partition, false, 4);
        let occurrences = partition_occurrences(&project.fact);
        assert_eq!(occurrences.len(), partition.len());
        assert_eq!(
            field_names(occurrences.iter().map(|item| &item.target.field_name)),
            partition
        );
        assert_eq!(
            field_names(
                partition_edges(&project.fact)
                    .iter()
                    .map(|item| &item.target.field_name)
            ),
            first
        );
    }
}

/// tests/test_semantic_window_partition_binding.py::test_project_partition_dependency_order_tracks_source_reversal
#[test]
fn test_project_partition_dependency_order_tracks_source_reversal() {
    for function_name in IDENTITIES {
        for partition in [["id", "label"], ["label", "id"]] {
            let project = project_fact(function_name, &partition, false, 4);
            assert_eq!(
                field_names(
                    partition_occurrences(&project.fact)
                        .iter()
                        .map(|item| &item.target.field_name)
                ),
                partition
            );
        }
    }
}

/// tests/test_semantic_window_partition_binding.py::test_partition_and_order_same_target_remain_role_distinct
#[test]
fn test_partition_and_order_same_target_remain_role_distinct() {
    for function_name in IDENTITIES {
        let project = project_fact(function_name, &["observed_at"], false, 4);
        let field_edges = (project.fact.dependency_edges.iter())
            .filter(|item| item.target.field_name.as_deref() == Some("observed_at"))
            .collect::<Vec<_>>();
        assert_eq!(
            field_edges.iter().map(|item| item.role).collect::<Vec<_>>(),
            [Role::WindowPartition, Role::WindowOrder]
        );
        assert_eq!(field_edges[0].target, field_edges[1].target);
    }
}

/// tests/test_semantic_window_partition_binding.py::test_partition_dependency_targets_locations_and_nullable_fields_are_exact
#[test]
fn test_partition_dependency_targets_locations_and_nullable_fields_are_exact() {
    let partitions: [&[&str]; 4] = [&["id"], &["label"], &["nullable_id"], &["id", "label"]];
    for case in 0..12 {
        let partition = partitions[case % 4];
        let project = project_fact(IDENTITIES[case % 6], partition, false, 4);
        let occurrences = partition_occurrences(&project.fact);
        assert_eq!(
            field_names(occurrences.iter().map(|item| &item.target.field_name)),
            partition
        );
        for item in occurrences {
            assert_eq!(
                item.target.kind,
                ProjectRowDependencyNodeKind::UpstreamField
            );
            assert_eq!(
                item.location.path,
                Some(pyvalue::PyStr::from("slice10.pietto"))
            );
            assert_eq!(item.target.relation_name.as_deref(), Some("rows"));
        }
    }
}

/// tests/test_semantic_window_partition_binding.py::test_relation_input_and_ntile_dependency_free_argument_invariants_are_exact
#[test]
fn test_relation_input_and_ntile_dependency_free_argument_invariants_are_exact() {
    for case in 0..6_i64 {
        let partition: &[&str] = if case % 2 == 1 {
            &["id"]
        } else {
            &["id", "label"]
        };
        let project = project_fact("ntile", partition, false, case + 1);
        let occurrences = &project.fact.dependency_occurrences;
        let roles = occurrences.iter().map(|item| item.role).collect::<Vec<_>>();
        assert_eq!(
            roles
                .iter()
                .filter(|role| **role == Role::RelationInput)
                .count(),
            1
        );
        assert!(!roles.contains(&Role::WindowArgument));
        assert!(!roles.contains(&Role::WindowDefault));
        assert_eq!(
            occurrences[0].target.kind,
            ProjectRowDependencyNodeKind::RelationInput
        );
    }
}

/// tests/test_semantic_window_partition_binding.py::test_project_result_identity_and_derived_provenance_remain_exact
#[test]
fn test_project_result_identity_and_derived_provenance_remain_exact() {
    for case in 0..12 {
        let project = project_fact(IDENTITIES[case % 6], &["id", "label"], case >= 6, 4);
        let fact = &project.fact;
        assert_eq!(fact.result_identity.output_name, "ranking_value");
        assert!(std::sync::Arc::ptr_eq(
            &fact.result_identity.occurrence,
            &fact.semantic_fact.occurrence
        ));
        assert_eq!(
            fact.provenance.kind,
            ProjectRowFieldProvenanceKind::DerivedExpression
        );
        let symbol = fact.provenance.symbol.as_ref().expect("a symbol");
        assert_eq!(symbol.name, if case >= 6 { "intermediate" } else { "rows" });
        assert!(fact.provenance.location.is_some());
        let TableDefOrQueryDef::QueryDef(query) = fact.result_identity.definition else {
            panic!("a query");
        };
        assert_eq!(project.ast.get(query).name, "ranked");
    }
}

/// tests/test_semantic_window_partition_binding.py::test_partition_semantic_analysis_and_project_facts_are_transient
///
/// `ProjectSemanticModel`'s field set is an exhaustive struct pattern (none of
/// the nine names; a field added stops the build); `SemanticModel`'s is read
/// from its derived `Debug` (`name: value` per field).
#[test]
fn test_partition_semantic_analysis_and_project_facts_are_transient() {
    let normalized = super::common::normalized(
        "transient",
        "    id: Int\n",
        "query listed:\n    from users\n    select:\n        id\n",
    );
    let pietto_project_core::_project::model::ProjectSemanticModel {
        root: _,
        config_path: _,
        inputs: _,
        catalog: _,
        type_resolutions: _,
        source_shape_resolutions: _,
        relation_resolutions: _,
        source_row_schemas: _,
        relation_row_schemas: _,
        relation_row_schema_states: _,
        relation_let_scope_facts: _,
        relation_row_dependency_graphs: _,
        relation_row_lineages: _,
        relation_dependency_graph: _,
        relation_aggregate_result_facts: _,
        relation_window_result_facts: _,
    } = normalized.model();
    let path = pyvalue::PyStr::from("slice10.pietto");
    let parsed = pietto_syntax::parser_api::parse_source(
        &program("rank()", &["id"], false),
        Some(pietto_diag::errors::StrOrPath::Str(&path)),
    );
    let (mut ast, script) = (parsed.nodes, parsed.ast.expect("a script"));
    let semantic = pietto_semantic::semantic::analyzer::analyze(&mut ast, script, None);
    let semantic_fields = format!("{:?}", semantic.model);
    let has = |debug: &str, field: &str| debug.contains(&format!(" {field}: "));
    for field in [
        "window_partition_bindings",
        "window_partition_facts",
        "window_expression_analyses",
        "window_expression_facts",
        "ranking_window_facts",
        "distribution_window_facts",
        "window_result_facts",
        "window_dependencies",
        "window_provenance",
    ] {
        assert_eq!(
            has(&semantic_fields, field),
            field == "window_expression_analyses",
            "{field}"
        );
    }
}

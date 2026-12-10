//! `tests/test_semantic_window_distribution.py`, its project rows (l5tsem4
//! `port-crate`): `_distribution_project_fact(...)` is
//! `build_window_result_project_fact` over the parsed file and a one-field
//! project schema, as in Python.

use pietto_project_core::_project::model::{ProjectRowFieldProvenanceKind, ProjectRowResultRole};
use pietto_project_core::_project::row_dependency_graph::ProjectRowDependencyNodeKind as Node;
use pietto_project_core::_project::window_semantics::WindowDependencyRole as Role;
use pietto_project_core::py::TableDefOrQueryDef;

use super::common::{WindowProject, window_project_fact};

/// `_distribution_project_fact(function_name=..., bucket_count=..., kind=...,
/// qualified=..., upstream=...)`.
fn project_fact(call: &str, kind: &str, qualified: bool, upstream: bool) -> WindowProject {
    let mut source = "shape Row:\n    id: Int\n    observed_at: Timestamp\n    label: Text\n\
                      source rows: Row = postgres.table(\"rows\")\n"
        .to_owned();
    let input = if upstream {
        source += "table intermediate:\n    from rows\n    select:\n        id\n        observed_at\n        label\n";
        "intermediate"
    } else {
        "rows"
    };
    let order = if qualified {
        format!("{input}.observed_at")
    } else {
        "observed_at".to_owned()
    };
    source += &format!(
        "{kind} ranked:\n    from {input}\n    select:\n        ranking_value = {call} window(\n\
         \x20           order by\n                {order})\n"
    );
    window_project_fact(
        &source,
        "slice9.pietto",
        input,
        &[("observed_at", "Timestamp", false)],
    )
}

fn call(function_name: &str, bucket_count: i64) -> String {
    if function_name == "ntile" {
        format!("ntile({bucket_count})")
    } else {
        format!("{function_name}()")
    }
}

/// tests/test_semantic_window_distribution.py::test_project_distribution_fact_supports_function_relation_and_upstream_matrix
#[test]
fn test_project_distribution_fact_supports_function_relation_and_upstream_matrix() {
    let matrix = [
        ("query", false, false),
        ("query", true, false),
        ("query", false, true),
        ("table", true, false),
        ("table", false, true),
        ("table", true, true),
        ("query", true, true),
    ];
    for case in 0..21 {
        let function_name = ["percent_rank", "cume_dist", "ntile"][case % 3];
        let (kind, qualified, upstream) = matrix[case / 3];
        let project = project_fact(&call(function_name, 4), kind, qualified, upstream);
        let fact = &project.fact;
        let occurrences = &fact.dependency_occurrences;
        assert_eq!(fact.semantic_fact.identity.name, function_name);
        let name = match fact.result_identity.definition {
            TableDefOrQueryDef::TableDef(table) => &project.ast.get(table).name,
            TableDefOrQueryDef::QueryDef(query) => &project.ast.get(query).name,
        };
        assert_eq!(name, "ranked");
        assert_eq!(fact.result_identity.output_name, "ranking_value");
        assert_eq!(
            fact.result_identity.occurrence,
            fact.semantic_fact.occurrence
        );
        assert_eq!(
            fact.result_identity.role,
            ProjectRowResultRole::WindowResult
        );
        assert_eq!(
            fact.provenance.kind,
            ProjectRowFieldProvenanceKind::DerivedExpression
        );
        assert!(fact.provenance.symbol.is_some());
        assert!(fact.provenance.location.is_some());
        let rows = (occurrences.iter())
            .map(|item| {
                (
                    item.global_ordinal,
                    item.role_ordinal,
                    item.role,
                    item.target.kind,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            [
                (0, 0, Role::RelationInput, Node::RelationInput),
                (1, 0, Role::WindowOrder, Node::UpstreamField),
            ],
            "case {case}"
        );
        assert_eq!(
            (fact.dependency_edges.iter())
                .map(|edge| (edge.role, &edge.target))
                .collect::<Vec<_>>(),
            occurrences
                .iter()
                .map(|item| (item.role, &item.target))
                .collect::<Vec<_>>()
        );
    }
}

/// tests/test_semantic_window_distribution.py::test_project_ntile_literal_has_no_window_argument_dependency
#[test]
fn test_project_ntile_literal_has_no_window_argument_dependency() {
    for (case, bucket_count) in [1, 2, 3, 4, 8, 16].into_iter().enumerate() {
        let project = project_fact(
            &call("ntile", bucket_count),
            "query",
            case % 2 == 1,
            case >= 3,
        );
        let roles = (project.fact.dependency_occurrences.iter())
            .map(|item| item.role)
            .collect::<Vec<_>>();
        assert!(!roles.contains(&Role::WindowArgument));
        assert!(!roles.contains(&Role::WindowDefault));
        assert_eq!(roles, [Role::RelationInput, Role::WindowOrder]);
    }
}

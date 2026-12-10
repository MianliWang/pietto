//! `tests/test_semantic_window_navigation.py`, its project rows (l5tsem4
//! `port-crate`): `_project_fact(...)` is `build_window_result_project_fact`
//! over the parsed file and a hand-built project schema, as in Python.

use pietto_project_core::_project::model::{ProjectRowFieldProvenanceKind, ProjectRowResultRole};
use pietto_project_core::_project::row_dependency_graph::ProjectRowDependencyNodeKind;
use pietto_project_core::_project::window_semantics::WindowDependencyRole as Role;

use super::common::{WindowProject, window_project_fact};

const IDENTITIES: [&str; 2] = ["lag", "lead"];

/// `_program(call, partition=partition, order=order)`.
fn program(call: &str, partition: &[&str], order: &[(&str, Option<&str>)]) -> String {
    let prefix = "enum Status:\n    active\n    paused\nshape Payload:\n    code: Int\n\
                  type Alias = Int\nshape Row:\n    id: Int\n    nullable_id: Int | None\n\
                  \x20   score: Float\n    nullable_score: Float | None\n    label: Text | None\n\
                  \x20   flag: Bool\n    status: Status\n    payload: Payload | None\n\
                  \x20   alias_value: Alias | None\nsource rows: Row = postgres.table(\"rows\")\n";
    let mut lines = vec![
        "query navigated:".to_owned(),
        "    from rows".to_owned(),
        "    select:".to_owned(),
        format!("        navigation_value = {call} window("),
    ];
    if !partition.is_empty() {
        lines.push("            partition by".to_owned());
        lines.push(
            (partition.iter())
                .map(|value| format!("                {value}"))
                .collect::<Vec<_>>()
                .join(",\n"),
        );
    }
    lines.push("            order by".to_owned());
    lines.push(
        (order.iter())
            .map(|(value, direction)| match direction {
                Some(direction) => format!("                {value} {direction}"),
                None => format!("                {value}"),
            })
            .collect::<Vec<_>>()
            .join(",\n"),
    );
    lines.last_mut().expect("a line").push(')');
    prefix.to_owned() + &lines.join("\n") + "\n"
}

/// `_project_fact(call, partition=..., order=...)`.
fn project_fact(call: &str, partition: &[&str], order: &[(&str, Option<&str>)]) -> WindowProject {
    window_project_fact(
        &program(call, partition, order),
        "slice12.pietto",
        "rows",
        &[
            ("id", "Int", false),
            ("nullable_id", "Int", true),
            ("label", "Text", true),
        ],
    )
}

const BY_ID: &[(&str, Option<&str>)] = &[("id", None)];

fn roles(project: &WindowProject) -> Vec<Role> {
    (project.fact.dependency_occurrences.iter())
        .map(|item| item.role)
        .collect()
}

/// tests/test_semantic_window_navigation.py::test_project_dependency_role_order_and_ordinals_are_exact
#[test]
fn test_project_dependency_role_order_and_ordinals_are_exact() {
    for case in 0..8 {
        let identity = IDENTITIES[case / 4];
        let calls = [
            format!("{identity}(id)"),
            format!("{identity}(id, 1, nullable_id)"),
            format!("{identity}(1)"),
            format!("{identity}(1, 0, 2)"),
        ];
        let project = project_fact(&calls[case % 4], &["nullable_id"], BY_ID);
        let roles = roles(&project);
        assert_eq!(
            (project.fact.dependency_occurrences.iter())
                .map(|item| item.global_ordinal)
                .collect::<Vec<_>>(),
            (0..i64::try_from(roles.len()).expect("small")).collect::<Vec<_>>()
        );
        let index = |role: &Role| Role::ALL.iter().position(|item| item == role);
        assert!(index(&roles[0]) <= index(roles.last().expect("a role")));
    }
}

/// tests/test_semantic_window_navigation.py::test_project_value_and_default_occurrences_use_argument_and_default_roles
#[test]
fn test_project_value_and_default_occurrences_use_argument_and_default_roles() {
    for case in 0..8 {
        let identity = IDENTITIES[case / 4];
        let (value, default) = [
            ("id", "nullable_id"),
            ("rows.id", "rows.nullable_id"),
            ("id", "id"),
            ("nullable_id", "nullable_id"),
        ][case % 4];
        let project = project_fact(&format!("{identity}({value}, 1, {default})"), &[], BY_ID);
        assert_eq!(
            roles(&project)[..2],
            [Role::WindowArgument, Role::WindowDefault]
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_project_literals_offsets_and_null_create_no_dependency_occurrence
#[test]
fn test_project_literals_offsets_and_null_create_no_dependency_occurrence() {
    for case in 0..8 {
        let identity = IDENTITIES[case / 4];
        let call = [
            format!("{identity}(1)"),
            format!("{identity}(1, 0)"),
            format!("{identity}(1, 2, None)"),
            format!("{identity}(None, 2, 1)"),
        ];
        let project = project_fact(&call[case % 4], &[], BY_ID);
        assert!(
            roles(&project)
                .iter()
                .all(|role| ![Role::WindowArgument, Role::WindowDefault].contains(role))
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_project_edges_dedupe_first_role_target_and_preserve_occurrences
#[test]
fn test_project_edges_dedupe_first_role_target_and_preserve_occurrences() {
    for case in 0..6 {
        let identity = IDENTITIES[case % 2];
        let project = project_fact(
            &format!("{identity}(id, 1, id)"),
            &["id", "id"],
            &[("id", None), ("id", Some("desc"))],
        );
        assert_eq!(project.fact.dependency_occurrences.len(), 6);
        assert_eq!(
            (project.fact.dependency_edges.iter())
                .map(|edge| edge.role)
                .collect::<Vec<_>>(),
            [
                Role::WindowArgument,
                Role::WindowDefault,
                Role::WindowPartition,
                Role::WindowOrder,
            ]
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_relation_input_fallback_is_exact_for_dependency_free_arguments
#[test]
fn test_relation_input_fallback_is_exact_for_dependency_free_arguments() {
    for case in 0..4 {
        let identity = IDENTITIES[case / 2];
        let call = if case % 2 == 0 {
            format!("{identity}(1)")
        } else {
            format!("{identity}(None, 1, 1)")
        };
        let project = project_fact(&call, &[], BY_ID);
        let relation = (project.fact.dependency_occurrences.iter())
            .filter(|item| item.role == Role::RelationInput)
            .collect::<Vec<_>>();
        assert_eq!(relation.len(), 1);
        assert_eq!(
            relation[0].target.kind,
            ProjectRowDependencyNodeKind::RelationInput
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_project_result_identity_provenance_and_row_schema_boundaries_hold
#[test]
fn test_project_result_identity_provenance_and_row_schema_boundaries_hold() {
    for case in 0..4 {
        let identity = IDENTITIES[case / 2];
        let project = project_fact(&format!("{identity}(id)"), &[], BY_ID);
        let fact = &project.fact;
        assert_eq!(
            fact.result_identity.role,
            ProjectRowResultRole::WindowResult
        );
        assert_eq!(
            fact.provenance.kind,
            ProjectRowFieldProvenanceKind::DerivedExpression
        );
        assert_eq!(fact.result_identity.output_name, "navigation_value");
    }
}

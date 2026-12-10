//! `tests/test_project_window_grouped_result_inputs.py`: the project window dependency carriers.

use std::sync::Arc;

use pietto_diag::errors::SourceLocation;
use pietto_project_core::_project::model::ProjectRowResultRole;
use pietto_project_core::_project::row_dependency_graph::{
    ProjectRowDependencyNode, ProjectRowDependencyNodeKind as Kind,
};
use pietto_project_core::_project::window_semantics::{
    WindowDependencyEdge, WindowDependencyOccurrence, WindowDependencyRole,
    deduplicate_window_dependency_edges,
};
use pyvalue::PyStr;

/// `_node(kind)`.
fn node(kind: Kind) -> Arc<ProjectRowDependencyNode> {
    let (name, relation, output, source, field) = match kind {
        Kind::OutputField => ("group_name", "grouped", Some("group_name"), None, None),
        Kind::UpstreamField => (
            "rows.category",
            "rows",
            None,
            Some("rows"),
            Some("category"),
        ),
        other => panic!("no fixture node for {other:?}"),
    };
    Arc::new(ProjectRowDependencyNode {
        kind,
        name: name.to_owned(),
        relation_name: Some(relation.to_owned()),
        output_name: output.map(str::to_owned),
        binding_name: None,
        source_name: source.map(str::to_owned),
        field_name: field.map(str::to_owned),
    })
}

/// `SourceLocation(path="slice13.pietto", line=1, column=1)`.
fn location() -> Arc<SourceLocation> {
    Arc::new(SourceLocation {
        path: Some(PyStr::from("slice13.pietto")),
        line: 1,
        column: 1,
        end_line: None,
        end_column: None,
    })
}

/// tests/test_project_window_grouped_result_inputs.py::test_dependency_edges_keep_first_role_target_dedup
#[test]
fn test_dependency_edges_keep_first_role_target_dedup() {
    let occurrence = WindowDependencyOccurrence {
        global_ordinal: 0,
        role_ordinal: 0,
        role: WindowDependencyRole::WindowOrder,
        target: node(Kind::OutputField),
        location: location(),
        target_result_role: Some(ProjectRowResultRole::GroupKey),
        computation: None,
        expression: None,
        binding: None,
    };
    let duplicate = WindowDependencyOccurrence {
        global_ordinal: 1,
        role_ordinal: 1,
        ..occurrence.clone()
    };
    let edges = deduplicate_window_dependency_edges(&[Arc::new(occurrence), Arc::new(duplicate)]);
    assert_eq!(edges.len(), 1);
}

/// tests/test_project_window_grouped_result_inputs.py::test_window_dependency_target_result_role_negative_matrix_fails_closed
#[test]
fn test_window_dependency_target_result_role_negative_matrix_fails_closed() {
    for case in 0..2 {
        let kind = if case % 2 == 0 {
            Kind::OutputField
        } else {
            Kind::UpstreamField
        };
        let invalid_role = match kind {
            Kind::OutputField => None,
            _ => Some(ProjectRowResultRole::WindowResult),
        };
        let edge = WindowDependencyEdge {
            role: WindowDependencyRole::WindowOrder,
            target: node(kind),
            target_result_role: invalid_role,
        };
        assert_py_err!(edge.__post_init__(), ValueError);
    }
}

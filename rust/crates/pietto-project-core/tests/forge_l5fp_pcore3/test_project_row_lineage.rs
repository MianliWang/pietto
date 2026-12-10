//! `tests/test_project_row_lineage.py`: the private row dependency-graph and lineage carriers,
//! and the dependency walk's refusal of an expression class it does not know.
//!
//! type-enforced (every carrier row): dataclass, slots and frozen assignment are Rust structs
//! without interior mutability (`ProjectRowLineageSegment`, `ProjectRowLineageFact`,
//! `ProjectRelationRowLineage`, `ProjectRowDependencyNode`, `ProjectRowDependencyEdge`,
//! `ProjectRelationRowDependencyGraph`); the constructions and enum values are checked here.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::row_dependency_graph::{
    _child_expressions, _contains_semantic_aggregate, ProjectRelationRowDependencyGraph,
    ProjectRowDependencyGraphReason, ProjectRowDependencyGraphStatus, ProjectRowDependencyNode,
    ProjectRowDependencyNodeKind,
};
use pietto_project_core::_project::row_lineage::{
    ProjectRelationRowLineage, ProjectRowLineageFact, ProjectRowLineageFactKind,
    ProjectRowLineageReason, ProjectRowLineageSegment, ProjectRowLineageSegmentKind,
    ProjectRowLineageStatus,
};

use super::test_project_row_expression_type_nullability_adapter::unknown_expression;

fn segment(
    kind: ProjectRowLineageSegmentKind,
    name: &str,
    fill: impl FnOnce(&mut ProjectRowLineageSegment),
) -> Arc<ProjectRowLineageSegment> {
    let mut segment = ProjectRowLineageSegment {
        kind,
        name: name.to_owned(),
        relation_name: None,
        source_name: None,
        field_name: None,
        output_name: None,
        binding_name: None,
    };
    fill(&mut segment);
    segment.__post_init__();
    Arc::new(segment)
}

fn source_segment(name: &str, source: &str, field: &str) -> Arc<ProjectRowLineageSegment> {
    segment(ProjectRowLineageSegmentKind::SourceField, name, |s| {
        s.source_name = Some(source.to_owned());
        s.field_name = Some(field.to_owned());
    })
}

fn concrete(facts: Vec<Arc<ProjectRowLineageFact>>) -> ProjectRelationRowLineage {
    let lineage = ProjectRelationRowLineage {
        status: ProjectRowLineageStatus::Concrete,
        reason: ProjectRowLineageReason::DirectSourceConcrete,
        facts,
    };
    lineage.__post_init__().expect("a concrete lineage");
    lineage
}

/// tests/test_project_row_lineage.py::test_lineage_enum_extensions_are_private_frozen_carriers
#[test]
fn test_lineage_enum_extensions_are_private_frozen_carriers() {
    let output = segment(ProjectRowLineageSegmentKind::LetBinding, "total", |s| {
        s.relation_name = Some("projected".to_owned());
        s.binding_name = Some("total".to_owned());
    });
    let fact = Arc::new(ProjectRowLineageFact {
        kind: ProjectRowLineageFactKind::TransitiveDependency,
        output_segment: output,
        upstream_segment: source_segment("users.score", "users", "score"),
        location: None,
    });
    let lineage = concrete(vec![Arc::clone(&fact)]);
    assert_eq!(
        ProjectRowLineageSegmentKind::LetBinding.value(),
        "let_binding"
    );
    assert_eq!(
        ProjectRowLineageFactKind::ComputedExpression.value(),
        "computed_expression"
    );
    assert_eq!(ProjectRowLineageFactKind::LetOutput.value(), "let_output");
    assert_eq!(
        ProjectRowLineageFactKind::LetExpression.value(),
        "let_expression"
    );
    assert_eq!(
        ProjectRowLineageFactKind::TransitiveDependency.value(),
        "transitive_dependency"
    );
    assert_eq!(lineage.facts, [fact]);
}

/// tests/test_project_row_lineage.py::test_row_dependency_graph_carriers_are_private_frozen_dataclasses
#[test]
fn test_row_dependency_graph_carriers_are_private_frozen_dataclasses() {
    let node = Arc::new(ProjectRowDependencyNode {
        kind: ProjectRowDependencyNodeKind::OutputField,
        name: "id".to_owned(),
        relation_name: Some("projected".to_owned()),
        output_name: Some("id".to_owned()),
        binding_name: None,
        source_name: None,
        field_name: None,
    });
    let graph = ProjectRelationRowDependencyGraph {
        status: ProjectRowDependencyGraphStatus::Concrete,
        reason: ProjectRowDependencyGraphReason::DirectSourceConcrete,
        nodes: vec![Arc::clone(&node)],
        edges: Vec::new(),
    };
    graph.__post_init__();
    assert_eq!(graph.nodes, [node]);
}

/// tests/test_project_row_lineage.py::test_row_lineage_carriers_are_private_frozen_dataclasses
#[test]
fn test_row_lineage_carriers_are_private_frozen_dataclasses() {
    let output = segment(ProjectRowLineageSegmentKind::OutputField, "id", |s| {
        s.relation_name = Some("projected".to_owned());
        s.output_name = Some("id".to_owned());
    });
    let fact = Arc::new(ProjectRowLineageFact {
        kind: ProjectRowLineageFactKind::DirectProjection,
        output_segment: output,
        upstream_segment: source_segment("users.id", "users", "id"),
        location: None,
    });
    fact.__post_init__();
    assert_eq!(concrete(vec![Arc::clone(&fact)]).facts, [fact]);
}

/// tests/test_project_row_lineage.py::test_unknown_row_dependency_aggregate_detection_fails_closed
///
/// The forged class is `CollectRelationExpr`, outside the dependency walk's known expressions
/// (see the adapter file's port).
#[test]
fn test_unknown_row_dependency_aggregate_detection_fails_closed() {
    let mut ast = Ast::new();
    let expression = unknown_expression(&mut ast);
    assert_py_err!(
        _contains_semantic_aggregate(&ast, expression),
        ValueError,
        "Unsupported expression"
    );
}

/// tests/test_project_row_lineage.py::test_unknown_row_dependency_children_fail_closed
#[test]
fn test_unknown_row_dependency_children_fail_closed() {
    let mut ast = Ast::new();
    let expression = unknown_expression(&mut ast);
    assert_py_err!(
        _child_expressions(&ast, expression),
        ValueError,
        "Unsupported expression"
    );
}

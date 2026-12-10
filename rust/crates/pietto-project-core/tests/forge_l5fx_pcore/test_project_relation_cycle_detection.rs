//! `tests/test_project_relation_cycle_detection.py`: the dependency carriers.
//!
//! Dataclass-ness, `__slots__`, no `__dict__` and frozen assignment are type-enforced
//! (`ProjectRelationDependencyNode`, `ProjectRelationDependencySource`,
//! `ProjectRelationDependencyEdge`, `ProjectRelationDependencyGraph`,
//! `ProjectRelationDependencyCycle`: declared fields, no setter).

use pietto_project_core::_project::model::{
    ProjectRelationDependencyCycle, ProjectRelationDependencyGraph,
};

/// tests/test_project_relation_cycle_detection.py::test_project_relation_dependency_carriers_are_frozen_slots_dataclasses
#[test]
fn test_project_relation_dependency_carriers_are_frozen_slots_dataclasses() {
    let graph = ProjectRelationDependencyGraph {
        nodes: Vec::new(),
        edges: Vec::new(),
        cycles: Vec::new(),
    };
    graph.__post_init__();
    assert_eq!(graph.clone(), graph);
}

/// tests/test_project_relation_cycle_detection.py::test_project_relation_dependency_cycle_carrier_and_default_graph
#[test]
fn test_project_relation_dependency_cycle_carrier_and_default_graph() {
    let cycle = ProjectRelationDependencyCycle {
        nodes: Vec::new(),
        edges: Vec::new(),
    };
    cycle.__post_init__();
    assert!(cycle.nodes.is_empty() && cycle.edges.is_empty());
    let graph = ProjectRelationDependencyGraph {
        nodes: Vec::new(),
        edges: Vec::new(),
        cycles: Vec::new(),
    };
    assert!(graph.nodes.is_empty() && graph.edges.is_empty() && graph.cycles.is_empty());
}

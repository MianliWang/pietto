//! `tests/test_project_module_graph_cycles_diagnostics_deterministic_ordering.py`: the module
//! graph, its canonical authority and the module diagnostic set.
//!
//! Frozen assignment and the read-only lookups (`MappingProxyType`) are type-enforced
//! (`ProjectModuleGraph`, `ProjectModuleGraphVertex`: shared behind `Arc`, no setter). The
//! canonical authority's `init=False` products are type-enforced by its one constructor
//! `_ProjectModuleGraphCanonicalAuthority::new(binding_authority)`, which derives them.

use std::hash::BuildHasher;
use std::sync::Arc;

use pietto_project_core::_project::model::ProjectSemanticResult;
use pietto_project_core::_project::module_graph::{
    _ProjectModuleGraphCanonicalAuthority, ProjectModuleCycle, ProjectModuleCycleWitness,
    ProjectModuleDiagnosticSet, ProjectModuleGraph, ProjectModuleGraphIssueStatus,
};
use pyvalue::PyStr;

use super::common::configured;
use crate::forge::Project;

fn semantic_project(name: &str, sources: &[(&str, String)]) -> Arc<ProjectSemanticResult> {
    let config = configured(2);
    let mut files = vec![("pietto.toml", config.as_str())];
    files.extend(sources.iter().map(|(path, text)| (*path, text.as_str())));
    Project::new(name, &files).semantic().1
}

fn required_graph(semantic: &ProjectSemanticResult) -> Arc<ProjectModuleGraph> {
    semantic.module_graph.clone().expect("a module graph")
}

fn required_diagnostics(semantic: &ProjectSemanticResult) -> Arc<ProjectModuleDiagnosticSet> {
    (semantic.module_diagnostic_facts.clone()).expect("module diagnostic facts")
}

fn module_source(name: &str, imports: &[(&str, &str)]) -> String {
    let mut source = format!("shape {name}:\n    id: Int\nexport (\n    shape {name})\n");
    for (target, target_name) in imports {
        source += &format!("from \"{target}\" import (\n    shape {target_name})\n");
    }
    source
}

fn paths(cycle: &ProjectModuleCycle) -> Vec<String> {
    (cycle.witness.vertices.iter())
        .map(|vertex| vertex.identity.path.as_str().expect("utf-8").to_owned())
        .collect()
}

/// tests/test_project_module_graph_cycles_diagnostics_deterministic_ordering.py::test_complex_scc_chooses_shortest_then_selected_order_witness
#[test]
fn test_complex_scc_chooses_shortest_then_selected_order_witness() {
    let semantic = semantic_project(
        "complex_scc",
        &[
            (
                "a.pietto",
                module_source("A", &[("b.pietto", "B"), ("c.pietto", "C")]),
            ),
            ("b.pietto", module_source("B", &[("a.pietto", "A")])),
            ("c.pietto", module_source("C", &[("d.pietto", "D")])),
            ("d.pietto", module_source("D", &[("a.pietto", "A")])),
        ],
    );
    let graph = required_graph(&semantic);
    let cycle = &graph.cycles[0];
    assert_eq!(
        (cycle.component.members.iter())
            .map(|member| member.identity.path.as_str().expect("utf-8").to_owned())
            .collect::<Vec<_>>(),
        ["a.pietto", "b.pietto", "c.pietto", "d.pietto"]
    );
    assert_eq!(paths(cycle), ["a.pietto", "b.pietto"]);
    let edge = |origin: &str, target: &str| {
        (graph.edges.iter())
            .find(|edge| {
                edge.origin.identity.path.as_str() == Some(origin)
                    && edge.target.identity.path.as_str() == Some(target)
            })
            .expect("an edge")
            .clone()
    };
    let alternate_witness = ProjectModuleCycleWitness {
        vertices: vec![
            graph.vertices[0].clone(),
            graph.vertices[2].clone(),
            graph.vertices[3].clone(),
        ],
        edges: vec![
            edge("a.pietto", "c.pietto"),
            edge("c.pietto", "d.pietto"),
            edge("d.pietto", "a.pietto"),
        ],
    };
    alternate_witness.__post_init__().expect("a closed witness");
    let alternate_cycle = ProjectModuleCycle {
        component: cycle.component.clone(),
        witness: Arc::new(alternate_witness),
    };
    alternate_cycle
        .__post_init__()
        .expect("a cycle of the component");
    assert_py_err!(
        replace!(&*graph; cycles = vec![Arc::new(alternate_cycle)]),
        ValueError,
        "exactly match canonical components"
    );
}

/// tests/test_project_module_graph_cycles_diagnostics_deterministic_ordering.py::test_evidence_and_canonical_edge_invariants_reject_rewrites
#[test]
fn test_evidence_and_canonical_edge_invariants_reject_rewrites() {
    let sources = [
        ("a.pietto", module_source("A", &[("b.pietto", "B")])),
        ("b.pietto", module_source("B", &[])),
    ];
    let semantic = semantic_project("evidence_rewrites", &sources);
    let graph = required_graph(&semantic);
    let evidence = &graph.evidence_edges[0];
    let edge = &graph.edges[0];
    assert_py_err!(
        replace!(&**evidence; target = graph.vertices[0].clone()),
        ValueError,
        "exact endpoints"
    );
    assert_py_err!(
        replace!(&**edge; evidence_edges = Vec::new()),
        ValueError,
        "requires source evidence"
    );
    assert_py_err!(
        replace!(&**edge; origin = graph.vertices[1].clone()),
        ValueError,
        "match its endpoints"
    );
    assert_py_err!(
        replace!(&*graph; edges = Vec::new()),
        ValueError,
        "exactly match binding authority evidence"
    );
    assert_py_err!(
        replace!(&*graph; components = Vec::new()),
        ValueError,
        "partition all vertices"
    );
    let cloned_evidence = Arc::new(replace!(&**evidence;).expect("a clone"));
    let cloned_edge = Arc::new(
        replace!(&**edge; evidence_edges = vec![cloned_evidence.clone()]).expect("a clone"),
    );
    assert_py_err!(
        replace!(&*graph; evidence_edges = vec![cloned_evidence], edges = vec![cloned_edge]),
        ValueError,
        "exact canonical authority objects"
    );

    let canonical = &graph._canonical_authority;
    let rebuilt_authority = Arc::new(
        _ProjectModuleGraphCanonicalAuthority::new(&graph.binding_authority).expect("a rebuild"),
    );
    assert!(Arc::ptr_eq(
        &rebuilt_authority.binding_authority,
        &graph.binding_authority
    ));
    assert_eq!(rebuilt_authority.vertices, canonical.vertices);
    assert_eq!(rebuilt_authority.evidence_edges, canonical.evidence_edges);
    assert_eq!(rebuilt_authority.edges, canonical.edges);
    assert_eq!(rebuilt_authority.components, canonical.components);
    assert_eq!(rebuilt_authority.cycles, canonical.cycles);
    assert_eq!(rebuilt_authority.issues, canonical.issues);
    assert!(!Arc::ptr_eq(
        &rebuilt_authority.vertices[0],
        &canonical.vertices[0]
    ));
    assert!(!Arc::ptr_eq(
        &rebuilt_authority.evidence_edges[0],
        &canonical.evidence_edges[0]
    ));
    assert!(!Arc::ptr_eq(
        &rebuilt_authority.edges[0],
        &canonical.edges[0]
    ));
    assert!(!Arc::ptr_eq(
        &rebuilt_authority.components[0],
        &canonical.components[0]
    ));
    let rebuilt_graph = replace!(&*graph;
        _canonical_authority = rebuilt_authority.clone(),
        vertices = rebuilt_authority.vertices.clone(),
        evidence_edges = rebuilt_authority.evidence_edges.clone(),
        edges = rebuilt_authority.edges.clone(),
        components = rebuilt_authority.components.clone(),
        cycles = rebuilt_authority.cycles.clone(),
        issues = rebuilt_authority.issues.clone(),
    )
    .expect("a rebuilt graph");
    assert_eq!(rebuilt_graph, *graph);
    assert!(Arc::ptr_eq(
        &rebuilt_graph.vertices[0],
        &rebuilt_authority.vertices[0]
    ));
    assert!(Arc::ptr_eq(
        &rebuilt_graph.edges[0],
        &rebuilt_authority.edges[0]
    ));

    let foreign = semantic_project("evidence_rewrites_foreign", &sources);
    let foreign_bindings = foreign.module_bindings.clone().expect("module bindings");
    assert_py_err!(
        replace!(&*graph; binding_authority = foreign_bindings.clone()),
        ValueError,
        "exactly match binding authority"
    );
    let foreign_authority = Arc::new(
        _ProjectModuleGraphCanonicalAuthority::new(&foreign_bindings).expect("a foreign root"),
    );
    assert_py_err!(
        replace!(&*graph; _canonical_authority = foreign_authority.clone()),
        ValueError,
        "exactly match binding authority root"
    );
    assert_py_err!(
        replace!(&*graph;
            binding_authority = foreign_bindings,
            _canonical_authority = foreign_authority,
        ),
        ValueError,
        "exactly match binding authority"
    );
}

/// tests/test_project_module_graph_cycles_diagnostics_deterministic_ordering.py::test_graph_lookups_adjacency_and_collections_are_immutable
#[test]
fn test_graph_lookups_adjacency_and_collections_are_immutable() {
    let semantic = semantic_project(
        "graph_lookups",
        &[
            ("a.pietto", module_source("A", &[("b.pietto", "B")])),
            ("b.pietto", module_source("B", &[])),
        ],
    );
    let graph = required_graph(&semantic);
    let origin = graph.find_path(&PyStr::from("a.pietto"))[0].clone();
    assert!(graph.find_path(&PyStr::from("missing.pietto")).is_empty());
    assert!(graph.find_path(&PyStr::from("../bad.pietto")).is_empty());
    assert_eq!(graph.outgoing(&origin), graph.edges);
}

/// tests/test_project_module_graph_cycles_diagnostics_deterministic_ordering.py::test_graph_value_equality_hash_and_evidence_sensitivity_are_exact
///
/// `hash()` of the graph and of the diagnostic set is type-enforced: neither type implements
/// `Hash` in Rust; value equality is checked.
#[test]
fn test_graph_value_equality_hash_and_evidence_sensitivity_are_exact() {
    let sources = [
        ("a.pietto", module_source("A", &[("b.pietto", "B")])),
        ("b.pietto", module_source("B", &[])),
    ];
    let first = semantic_project("equality_first", &sources);
    let second = semantic_project("equality_second", &sources);
    let first_graph = required_graph(&first);
    let second_graph = required_graph(&second);
    assert_eq!(first_graph, second_graph);
    let first_diagnostics = required_diagnostics(&first);
    let second_diagnostics = required_diagnostics(&second);
    assert_eq!(first_diagnostics, second_diagnostics);
    assert!(!Arc::ptr_eq(
        &first_diagnostics._canonical_authority,
        &second_diagnostics._canonical_authority
    ));
    let authority = &first_diagnostics._canonical_authority;
    assert!(Arc::ptr_eq(&authority.graph, &first_graph));
    assert!(Arc::ptr_eq(
        &authority.exports,
        first.module_exports.as_ref().expect("exports")
    ));
    assert!(Arc::ptr_eq(
        &authority.binding_authority,
        first.module_bindings.as_ref().expect("bindings")
    ));
    assert_py_err!(
        replace!(&*first; module_diagnostic_facts = Some(second_diagnostics)),
        ValueError,
        "exact diagnostic authority"
    );

    let missing = [(
        "a.pietto",
        "from \"missing.pietto\" import (\n    shape Missing)\n".to_owned(),
    )];
    let first_nonempty = semantic_project("equality_first_nonempty", &missing);
    let second_nonempty = semantic_project("equality_second_nonempty", &missing);
    let first_nonempty_diagnostics = required_diagnostics(&first_nonempty);
    let second_nonempty_diagnostics = required_diagnostics(&second_nonempty);
    assert_eq!(first_nonempty_diagnostics, second_nonempty_diagnostics);
    assert!(!Arc::ptr_eq(
        &first_nonempty_diagnostics._canonical_authority,
        &second_nonempty_diagnostics._canonical_authority
    ));
    assert_py_err!(
        replace!(&*first_nonempty_diagnostics;
            _canonical_authority = second_nonempty_diagnostics._canonical_authority.clone()),
        ValueError,
        "canonical authority objects"
    );
    assert_py_err!(
        replace!(&*first_nonempty; module_diagnostic_facts = Some(second_nonempty_diagnostics)),
        ValueError,
        "exact diagnostic authority"
    );
    let reordered = semantic_project(
        "equality_reordered",
        &[
            (
                "a.pietto",
                module_source("A", &[("b.pietto", "B")])
                    + "from \"b.pietto\" import (\n    shape B as OtherB)\n",
            ),
            ("b.pietto", module_source("B", &[])),
        ],
    );
    assert_ne!(*first_graph, *required_graph(&reordered));
}

/// tests/test_project_module_graph_cycles_diagnostics_deterministic_ordering.py::test_two_module_cycle_has_one_canonical_witness
#[test]
fn test_two_module_cycle_has_one_canonical_witness() {
    let semantic = semantic_project(
        "two_module_cycle",
        &[
            ("a.pietto", module_source("A", &[("b.pietto", "B")])),
            ("b.pietto", module_source("B", &[("a.pietto", "A")])),
        ],
    );
    let graph = required_graph(&semantic);
    assert_eq!(graph.cycles.len(), 1);
    assert_eq!(paths(&graph.cycles[0]), ["a.pietto", "b.pietto"]);
    assert_eq!(
        (graph.cycles[0].witness.edges.iter())
            .map(|edge| edge
                .target
                .identity
                .path
                .as_str()
                .expect("utf-8")
                .to_owned())
            .collect::<Vec<_>>(),
        ["b.pietto", "a.pietto"]
    );
    assert_py_err!(
        replace!(&*graph; cycles = Vec::new()),
        ValueError,
        "cover every cyclic component"
    );
}

/// tests/test_project_module_graph_cycles_diagnostics_deterministic_ordering.py::test_unresolved_targets_create_no_edges_and_group_statement_evidence
#[test]
fn test_unresolved_targets_create_no_edges_and_group_statement_evidence() {
    let semantic = semantic_project(
        "unresolved_targets",
        &[(
            "a.pietto",
            "shape A:\n    id: Int\nfrom \"missing.pietto\" import (\n    shape Missing,\n    type MissingType)\n"
                .to_owned(),
        )],
    );
    let graph = required_graph(&semantic);
    assert!(graph.edges.is_empty() && graph.evidence_edges.is_empty());
    assert_eq!(graph.issues.len(), 1);
    let issue = &graph.issues[0];
    assert_eq!(
        issue.status,
        ProjectModuleGraphIssueStatus::UnresolvedTargetModule
    );
    assert_eq!(issue.requests.len(), 2);
    assert_eq!(issue.binding_issues.len(), 2);
    assert_py_err!(
        replace!(&*graph; issues = Vec::new()),
        ValueError,
        "issues must exactly match"
    );
}

/// tests/test_project_module_graph_cycles_diagnostics_deterministic_ordering.py::test_vertex_identity_immutability_and_hash_are_logical
#[test]
fn test_vertex_identity_immutability_and_hash_are_logical() {
    let semantic = semantic_project("vertex_identity", &[("a.pietto", module_source("A", &[]))]);
    let vertex = required_graph(&semantic).vertices[0].clone();
    assert_eq!(vertex.identity.path, PyStr::from("a.pietto"));
    assert_eq!(vertex.position, 0);
    let same = replace!(&*vertex; module = vertex.module.clone()).expect("the same vertex");
    let state = std::collections::hash_map::RandomState::new();
    assert_eq!(state.hash_one(&*vertex), state.hash_one(&same));
    assert_py_err!(
        replace!(&*vertex; position = 1),
        ValueError,
        "match one parsed module"
    );
}

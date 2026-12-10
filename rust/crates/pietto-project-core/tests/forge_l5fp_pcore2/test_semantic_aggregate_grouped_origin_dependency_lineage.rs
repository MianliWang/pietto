//! `tests/test_semantic_aggregate_grouped_origin_dependency_lineage.py`: the composed
//! aggregate/grouped dependency-lineage readiness carrier and its builder.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition};
use pietto_project_core::_project::aggregate_grouped_dependency_lineage::{
    ProjectAggregateGroupedDependencyLineageReadiness,
    build_project_aggregate_grouped_dependency_lineage_readiness,
};
use pietto_project_core::_project::model::{ProjectRowSchema, ProjectSymbol};
use pietto_project_core::_project::row_dependency_graph::{
    ProjectRelationRowDependencyGraph, ProjectRowDependencyEdgeKind,
    ProjectRowDependencyGraphReason, ProjectRowDependencyGraphStatus, ProjectRowDependencyNodeKind,
};
use pietto_project_core::_project::row_lineage::{
    ProjectRelationRowLineage, ProjectRowLineageFactKind, ProjectRowLineageReason,
    ProjectRowLineageSegmentKind, ProjectRowLineageStatus,
};
use pietto_project_core::py::{
    DefinitionOrValuesRelationDefEtcab6652 as SymbolDefinition, TableDefOrQueryDef,
};

use crate::forge::{Project, py_panic};

const MODELS: &str = "shape User:\n    active: Bool\n    amount: Int\n    tax: Int | None\n    score: Float\n    weight: Float | None\n    price: Decimal(12, 2)\n    status: Text\n    region: Text | None\n    created_at: Timestamp\nsource users: User = postgres.table(\"users\")\n";
const SOURCE: &str = include_str!("../../src/_project/aggregate_grouped_dependency_lineage.rs");

struct Inputs {
    ast: Ast,
    definition: TableDefOrQueryDef,
    input_schema: Arc<ProjectRowSchema>,
    symbol: Arc<ProjectSymbol>,
}

/// `_candidate_inputs(root, relations)`: the `candidate` query over `users` (a source: no
/// upstream lineage).
fn candidate_inputs(name: &str, relations: &str) -> Inputs {
    let models = format!("{MODELS}{relations}");
    let (stages, semantic) = Project::new(
        name,
        &[
            (
                "pietto.toml",
                "schema_version = 1\n\n[sources]\ninclude = [\"models.pietto\"]\n",
            ),
            ("models.pietto", models.as_str()),
        ],
    )
    .semantic();
    let model = semantic.model.clone().expect("a model");
    let (ast, parsed) = (stages.ast, stages.parsed);
    let id = (parsed.parsed_inputs.iter())
        .flat_map(|input| ast.get(input.script).definitions.iter())
        .find_map(|definition| match *definition {
            Definition::QueryDef(id) if ast.get(id).name == "candidate" => Some(id),
            _ => None,
        })
        .expect("candidate");
    let symbol = model.relation_resolutions[&ast.get(id).from_clause].clone();
    let SymbolDefinition::Definition(Definition::SourceDef(source)) = symbol.definition else {
        panic!("a source upstream");
    };
    let input_schema = model.source_row_schemas[&source].clone();
    Inputs {
        ast,
        definition: TableDefOrQueryDef::QueryDef(id),
        input_schema,
        symbol,
    }
}

/// `_readiness(definition, input_schema, symbol, upstream_lineage)`.
fn readiness(
    inputs: &mut Inputs,
    definition: &TableDefOrQueryDef,
) -> Arc<ProjectAggregateGroupedDependencyLineageReadiness> {
    build_project_aggregate_grouped_dependency_lineage_readiness(
        &mut inputs.ast,
        definition,
        &inputs.input_schema,
        &inputs.symbol,
        None,
        &"models.pietto".into(),
        None,
    )
}

fn aggregate_body(select_items: &str) -> String {
    format!("query candidate:\n    from users\n    select:\n        {select_items}\n")
}

/// `_assert_atomic_empty(result, status=, reason=)`.
fn assert_atomic_empty(
    result: &ProjectAggregateGroupedDependencyLineageReadiness,
    status: ProjectRowDependencyGraphStatus,
    reason: ProjectRowDependencyGraphReason,
) {
    assert_eq!(result.dependency_graph.status, status);
    assert_eq!(result.dependency_graph.reason, reason);
    assert_eq!(result.lineage.status.value(), status.value());
    assert_eq!(result.lineage.reason.value(), reason.value());
    assert!(result.dependency_graph.nodes.is_empty());
    assert!(result.dependency_graph.edges.is_empty());
    assert!(result.lineage.facts.is_empty());
}

/// The body of `fn name(` in [`SOURCE`] up to the first line that is exactly `}`.
fn body(name: &str) -> &'static str {
    let start = SOURCE.find(&format!("fn {name}(")).expect("the function");
    let end = SOURCE[start..].find("\n}\n").expect("its end");
    &SOURCE[start..start + end]
}

/// tests/test_semantic_aggregate_grouped_origin_dependency_lineage.py::test_exact_private_enum_extensions_and_composed_carrier_shape
///
/// The dataclass fields / slots / keyword-only signature and `FrozenInstanceError` are
/// type-enforced (`ProjectAggregateGroupedDependencyLineageReadiness`'s four fields behind `Arc`).
#[test]
fn test_exact_private_enum_extensions_and_composed_carrier_shape() {
    let values = |items: Vec<&'static str>| items;
    assert_eq!(
        values(
            ProjectRowDependencyNodeKind::ALL
                .iter()
                .map(|m| m.value())
                .collect()
        ),
        [
            "output_field",
            "upstream_field",
            "let_binding",
            "relation_input"
        ]
    );
    assert_eq!(
        values(
            ProjectRowDependencyEdgeKind::ALL
                .iter()
                .map(|m| m.value())
                .collect()
        ),
        [
            "direct_projection",
            "renamed_projection",
            "computed_expression",
            "let_output",
            "let_expression",
            "aggregate_argument",
            "aggregate_relation_input",
            "window_relation_input",
            "window_argument",
            "window_default",
            "window_partition",
            "window_order",
        ]
    );
    assert_eq!(
        values(
            ProjectRowLineageSegmentKind::ALL
                .iter()
                .map(|m| m.value())
                .collect()
        ),
        [
            "source_field",
            "upstream_field",
            "output_field",
            "let_binding",
            "relation_input"
        ]
    );
    assert_eq!(
        values(
            ProjectRowLineageFactKind::ALL
                .iter()
                .map(|m| m.value())
                .collect()
        ),
        [
            "direct_projection",
            "renamed_projection",
            "computed_expression",
            "let_output",
            "let_expression",
            "transitive_dependency",
            "aggregate_argument",
            "aggregate_relation_input",
            "window_relation_input",
            "window_argument",
            "window_default",
            "window_partition",
            "window_order",
        ]
    );
    for statuses in [
        ProjectRowDependencyGraphStatus::ALL
            .iter()
            .map(|m| m.value())
            .collect::<Vec<_>>(),
        ProjectRowLineageStatus::ALL
            .iter()
            .map(|m| m.value())
            .collect(),
    ] {
        assert_eq!(statuses, ["concrete", "unknown", "deferred", "blocked"]);
    }

    let mut inputs = candidate_inputs("carrier", &aggregate_body("total = count()"));
    let definition = inputs.definition.clone();
    let result = readiness(&mut inputs, &definition);
    let TableDefOrQueryDef::QueryDef(id) = definition else {
        unreachable!()
    };
    let mut renamed = inputs.ast.get(id).clone();
    renamed.name = "other".into();
    let renamed = TableDefOrQueryDef::QueryDef(inputs.ast.push(renamed));
    assert_py_err!(
        replace!(&*result => &mut inputs.ast; definition = renamed),
        ValueError,
        "definition identity"
    );
    let unknown_lineage = Arc::new(ProjectRelationRowLineage {
        status: ProjectRowLineageStatus::Unknown,
        reason: ProjectRowLineageReason::UnknownSchema,
        facts: Vec::new(),
    });
    assert_py_err!(
        replace!(&*result => &mut inputs.ast; lineage = unknown_lineage.clone()),
        ValueError,
        "outcome mismatch"
    );
    let mut factless = (*result.lineage).clone();
    factless.facts = Vec::new();
    assert_py_err!(
        replace!(&*result => &mut inputs.ast; lineage = Arc::new(factless)),
        ValueError,
        "retain every immediate"
    );
    let forged = ProjectAggregateGroupedDependencyLineageReadiness {
        definition: definition.clone(),
        clause_readiness: result.clause_readiness.clone(),
        dependency_graph: Arc::new(ProjectRelationRowDependencyGraph {
            status: ProjectRowDependencyGraphStatus::Unknown,
            reason: ProjectRowDependencyGraphReason::UnknownSchema,
            nodes: vec![result.dependency_graph.nodes[0].clone()],
            edges: Vec::new(),
        }),
        lineage: unknown_lineage,
    };
    assert_py_err!(
        py_panic(|| forged.__post_init__(&mut inputs.ast)).and_then(|checked| checked),
        ValueError,
        "must be empty"
    );
}

/// tests/test_semantic_aggregate_grouped_origin_dependency_lineage.py::test_composed_builder_calls_slice8_readiness_exactly_once
///
/// The spy (inject stub) by INDEX §4 / Q2 (a): the builder's own text names the Slice 8
/// clause-readiness builder exactly once (the Python test's own static half) and never the schema
/// finalization; the composed result retains that readiness for its exact definition.
#[test]
fn test_composed_builder_calls_slice8_readiness_exactly_once() {
    let mut inputs = candidate_inputs("composed", &aggregate_body("total = sum(amount)"));
    let definition = inputs.definition.clone();
    let result = readiness(&mut inputs, &definition);
    assert!(result.clause_readiness.definition == definition);
    assert!(result.definition == definition);
    let builder = body("build_project_aggregate_grouped_dependency_lineage_readiness");
    assert_eq!(
        builder
            .matches("build_project_aggregate_grouped_clause_readiness(")
            .count(),
        1
    );
    assert!(!SOURCE.contains("build_project_aggregate_grouped_schema_finalization"));
}

/// tests/test_semantic_aggregate_grouped_origin_dependency_lineage.py::test_non_concrete_clause_readiness_mirrors_without_dependency_or_lineage_traversal
///
/// The forbidden traversal (inject forbid) by INDEX §4 / Q2 (a): the same inputs' results are
/// atomic and empty, and the builder returns for a non-concrete clause readiness before the graph
/// builder (the only path to `effective_semantic_aggregate_argument_expression`).
#[test]
fn test_non_concrete_clause_readiness_mirrors_without_dependency_or_lineage_traversal() {
    let builder = body("build_project_aggregate_grouped_dependency_lineage_readiness");
    let early = builder
        .find("return _failed_readiness(")
        .expect("the early return");
    assert!(
        early
            < builder
                .find("_build_dependency_graph(")
                .expect("the graph builder")
    );
    assert!(!builder.contains("effective_semantic_aggregate_argument_expression"));
    let cases = [
        (
            "duplicate",
            aggregate_body("duplicate = sum(amount)\n        duplicate = avg(score)"),
            ProjectRowDependencyGraphStatus::Unknown,
            ProjectRowDependencyGraphReason::DuplicateOutputName,
        ),
        (
            "pure",
            "query candidate:\n    from users\n    group by:\n        status\n    select:\n        status\n".to_owned(),
            ProjectRowDependencyGraphStatus::Deferred,
            ProjectRowDependencyGraphReason::AggregateOrGroupedDeferred,
        ),
    ];
    for (name, body, status, reason) in cases {
        let mut inputs = candidate_inputs(name, &body);
        let definition = inputs.definition.clone();
        let result = readiness(&mut inputs, &definition);
        assert_atomic_empty(&result, status, reason);
        assert!(result.clause_readiness.definition == definition);
    }
    let mut inputs = candidate_inputs(
        "blocked",
        "query candidate:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\n",
    );
    let TableDefOrQueryDef::QueryDef(id) = inputs.definition.clone() else {
        unreachable!()
    };
    let mut conflicting = inputs.ast.get(id).clone();
    let aggregate_item = *conflicting.select_items.last().expect("an aggregate item");
    conflicting.select_items = vec![aggregate_item, aggregate_item];
    let conflicting = TableDefOrQueryDef::QueryDef(inputs.ast.push(conflicting));
    let blocked = readiness(&mut inputs, &conflicting);
    assert_atomic_empty(
        &blocked,
        ProjectRowDependencyGraphStatus::Blocked,
        ProjectRowDependencyGraphReason::ConflictingAggregateOrGroupedFacts,
    );
}

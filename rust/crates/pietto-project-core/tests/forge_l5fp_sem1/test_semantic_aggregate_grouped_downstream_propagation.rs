//! `tests/test_semantic_aggregate_grouped_downstream_propagation.py`: the
//! aggregate/grouped persistence bundle and the facts the project model
//! persists for it, over the file's `_project` (the `shape User` below) with
//! the forged graft of `normalize_query_names`' scripts
//! (`_normalized_parse_result`, `common::normalized`) or without it
//! (`check_project_parse_only`, `common::parsed_only`).
//!
//! The Python spies on `build_project_aggregate_grouped_dependency_lineage_readiness`
//! and `build_project_aggregate_grouped_persistence` (inject: stub) port as
//! the INDEX §4 stub route: the same builder is called directly on the
//! model's own inputs, and the persisted model values must equal what it
//! returns (Python's `is` becomes `==`: Rust's model holds its own `Arc`s).
//! The spies' call counts have no Rust seam (Q2, no `forge-counters` feature
//! in pietto-project-core); each test names that half.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::Definition;
use pietto_project_core::_project::aggregate_grouped_clause_facts::{
    ProjectAggregateGroupedClauseReadinessReason, ProjectAggregateGroupedClauseReadinessStatus,
    ProjectRelationClauseDependencyKind,
};
use pietto_project_core::_project::aggregate_grouped_dependency_lineage::build_project_aggregate_grouped_dependency_lineage_readiness;
use pietto_project_core::_project::aggregate_grouped_persistence::{
    _is_project_aggregate_grouped_definition, ProjectAggregateGroupedPersistenceBundle,
    build_project_aggregate_grouped_persistence,
};
use pietto_project_core::_project::let_scope_facts::ProjectLetScopeFactsStatus;
use pietto_project_core::_project::model::{
    ProjectAnyAggregateResultFact, ProjectRelationRowSchemaReason as Reason,
    ProjectRelationRowSchemaStatus as Status, ProjectRowResultRole as Role, ProjectRowSchema,
    ProjectSymbol,
};
use pietto_project_core::_project::row_dependency_graph::{
    ProjectRowDependencyEdgeKind as Edge, ProjectRowDependencyGraphReason,
    ProjectRowDependencyGraphStatus, ProjectRowDependencyNodeKind as Node,
};
use pietto_project_core::_project::row_lineage::{
    ProjectRelationRowLineage, ProjectRowLineageFactKind, ProjectRowLineageReason,
    ProjectRowLineageSegmentKind, ProjectRowLineageStatus,
};
use pietto_project_core::py::{
    DefinitionOrValuesRelationDefEtcab6652 as OccDef, TableDefOrQueryDef,
};

use super::common::{DOCUMENT_KEYS, Normalized, json_document, normalized, parsed_only};

const USER: &str = "    active: Bool\n    amount: Int\n    tax: Int | None\n    score: Float\n    weight: Float | None\n    price: Decimal(12, 2)\n    status: Text\n    region: Text | None\n    created_at: Timestamp\n";

/// `_project_semantic_result(_project(tmp_path, relations))`.
fn project(name: &str, relations: &str) -> Normalized {
    normalized(name, USER, relations)
}

/// `_aggregate_body(select_items)`.
fn aggregate_body(select_items: &str) -> String {
    format!("query candidate:\n    from users\n    select:\n        {select_items}\n")
}

/// The model's inputs of `definition` (`_candidate_inputs` after its parse):
/// its upstream symbol, input schema and upstream lineage.
fn candidate_inputs(
    n: &Normalized,
    definition: &TableDefOrQueryDef,
) -> (
    Arc<ProjectRowSchema>,
    Arc<ProjectSymbol>,
    Option<Arc<ProjectRelationRowLineage>>,
) {
    let model = n.model();
    let from_clause = match *definition {
        TableDefOrQueryDef::TableDef(id) => n.ast.get(id).from_clause,
        TableDefOrQueryDef::QueryDef(id) => n.ast.get(id).from_clause,
    };
    let symbol = model.relation_resolutions[&from_clause].clone();
    match &symbol.definition {
        OccDef::Definition(Definition::SourceDef(source)) => {
            (model.source_row_schemas[source].clone(), symbol, None)
        }
        OccDef::Definition(Definition::TableDef(id)) => {
            let upstream = TableDefOrQueryDef::TableDef(*id);
            upstream_inputs(n, &upstream, symbol)
        }
        OccDef::Definition(Definition::QueryDef(id)) => {
            let upstream = TableDefOrQueryDef::QueryDef(*id);
            upstream_inputs(n, &upstream, symbol)
        }
        other => panic!("an unexpected upstream {other:?}"),
    }
}

fn upstream_inputs(
    n: &Normalized,
    upstream: &TableDefOrQueryDef,
    symbol: Arc<ProjectSymbol>,
) -> (
    Arc<ProjectRowSchema>,
    Arc<ProjectSymbol>,
    Option<Arc<ProjectRelationRowLineage>>,
) {
    let model = n.model();
    (
        model.relation_row_schemas[upstream].clone(),
        symbol,
        Some(model.relation_row_lineages[upstream].clone()),
    )
}

/// `build_project_aggregate_grouped_persistence(...)` of `name` on the model's inputs.
fn persistence(n: &mut Normalized, name: &str) -> Arc<ProjectAggregateGroupedPersistenceBundle> {
    let definition = n.derived(name);
    let (schema, symbol, lineage) = candidate_inputs(n, &definition);
    build_project_aggregate_grouped_persistence(
        &mut n.ast,
        &definition,
        &schema,
        &symbol,
        lineage.as_ref(),
        &pyvalue::PyStr::from("models.pietto"),
    )
}

/// The persisted model values of `name` equal the bundle's (the spy's captured readiness).
fn assert_persisted(n: &Normalized, name: &str, bundle: &ProjectAggregateGroupedPersistenceBundle) {
    let model = n.model();
    let definition = n.derived(name);
    let readiness = &bundle.dependency_lineage_readiness;
    let finalization = &readiness.clause_readiness.finalization;
    assert!(*model.relation_let_scope_facts[&definition] == *bundle.let_scope_facts);
    assert_eq!(model.relation_row_schema_states[&definition], bundle.state);
    if let Some(schema) = &finalization.state.schema {
        assert_eq!(model.relation_row_schemas[&definition], *schema);
    }
    assert_eq!(
        model.relation_row_dependency_graphs[&definition],
        readiness.dependency_graph
    );
    assert_eq!(model.relation_row_lineages[&definition], readiness.lineage);
}

fn direct(
    fact: &ProjectAnyAggregateResultFact,
) -> &pietto_project_core::_project::model::ProjectAggregateResultFact {
    match fact {
        ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) => fact,
        other => panic!("not a ProjectAggregateResultFact: {other:?}"),
    }
}

/// `_assert_non_concrete_bundle(model, definition, status=..., reason=...)`.
fn assert_non_concrete(n: &Normalized, name: &str, status: Status, reason: Reason) {
    assert_ne!(status, Status::Concrete);
    let model = n.model();
    let definition = n.derived(name);
    let state = &model.relation_row_schema_states[&definition];
    let graph = &model.relation_row_dependency_graphs[&definition];
    let lineage = &model.relation_row_lineages[&definition];
    let let_scope_facts = &model.relation_let_scope_facts[&definition];
    assert_eq!((state.status, state.reason), (status, reason), "{name}");
    if status == Status::Unknown {
        let schema = state.schema.as_ref().expect("an unknown schema");
        assert!(schema.is_unknown && schema.fields.is_empty());
        assert!(Arc::ptr_eq(
            &model.relation_row_schemas[&definition],
            schema
        ));
    } else {
        assert!(state.schema.is_none());
        assert!(!model.relation_row_schemas.contains_key(&definition));
    }
    assert!(
        !model
            .relation_aggregate_result_facts
            .contains_key(&definition)
    );
    assert!(!model.relation_window_result_facts.contains_key(&definition));
    let let_clause = match definition {
        TableDefOrQueryDef::TableDef(id) => n.ast.get(id).let_clause,
        TableDefOrQueryDef::QueryDef(id) => n.ast.get(id).let_clause,
    };
    match let_clause {
        None => assert!(
            let_scope_facts.status == ProjectLetScopeFactsStatus::Absent
                && let_scope_facts.clause.is_none()
        ),
        Some(clause) => assert_eq!(let_scope_facts.clause, Some(clause)),
    }
    assert_eq!(graph.status.value(), status.value());
    assert_eq!(graph.reason.value(), reason.value());
    assert!(graph.nodes.is_empty() && graph.edges.is_empty());
    assert_eq!(lineage.status.value(), status.value());
    assert_eq!(lineage.reason.value(), reason.value());
    assert!(lineage.facts.is_empty());
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_persistence_bundle_is_frozen_atomic_and_retains_one_slice9_result
///
/// The field set is pinned by an exhaustive struct pattern; the builders'
/// keyword-only signatures and frozen/slots/`MappingProxyType` are
/// type-enforced (Rust signatures, `Arc<ProjectAggregateGroupedPersistenceBundle>`).
/// The spy's single call with the bundle's own let facts is the stub route
/// (the readiness rebuilt from the bundle's let facts equals the bundle's);
/// its call count has no seam (Q2).
#[test]
fn test_persistence_bundle_is_frozen_atomic_and_retains_one_slice9_result() {
    let mut n = project("l5fp-sem1-agg-bundle", &aggregate_body("total = count()"));
    let bundle = persistence(&mut n, "candidate");
    let ProjectAggregateGroupedPersistenceBundle {
        definition,
        let_scope_facts,
        dependency_lineage_readiness: readiness,
        state,
        aggregate_result_facts,
    } = &*bundle;
    assert_eq!(*definition, n.derived("candidate"));
    let finalization = &readiness.clause_readiness.finalization;
    assert_eq!(readiness.definition, *definition);
    assert!(Arc::ptr_eq(state, &finalization.state));
    assert_eq!(aggregate_result_facts.keys().collect::<Vec<_>>(), ["total"]);
    assert!(same_fact(
        &aggregate_result_facts["total"],
        &finalization.aggregate_result_facts["total"]
    ));
    let (schema, symbol, lineage) = candidate_inputs(&n, definition);
    let rebuilt = build_project_aggregate_grouped_dependency_lineage_readiness(
        &mut n.ast,
        definition,
        &schema,
        &symbol,
        lineage.as_ref(),
        &pyvalue::PyStr::from("models.pietto"),
        Some(let_scope_facts),
    );
    assert!(
        rebuilt.dependency_graph == readiness.dependency_graph
            && rebuilt.lineage == readiness.lineage
    );
    assert_py_err!(
        replace!(&*bundle => &n.ast; aggregate_result_facts = IndexMap::new()),
        ValueError,
        "retain aggregate facts"
    );
}

/// `fact is other` of two aggregate result facts.
fn same_fact(fact: &ProjectAnyAggregateResultFact, other: &ProjectAnyAggregateResultFact) -> bool {
    use ProjectAnyAggregateResultFact::{
        ProjectAggregateCompositionResultFact as C, ProjectAggregateResultFact as D,
    };
    match (fact, other) {
        (D(left), D(right)) => Arc::ptr_eq(left, right),
        (C(left), C(right)) => Arc::ptr_eq(left, right),
        _ => false,
    }
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_production_calls_slice9_readiness_once_per_eligible_definition
///
/// `_is_project_aggregate_grouped_definition`'s truth table is ported; the
/// source-text pins (`model.py` calls it, the helper is not in `__all__`) are
/// Python module surface. The spies (stub route): every eligible
/// definition's persisted let facts equal the persistence bundle's, and
/// `ordinary` is not eligible. The once-per-definition count has no seam (Q2).
#[test]
fn test_production_calls_slice9_readiness_once_per_eligible_definition() {
    let mut n = parsed_only(
        "l5fp-sem1-agg-production",
        USER,
        "query aggregate:\n    from users\n    select:\n        total = count()\nquery grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = sum(amount)\nquery ordinary:\n    from users\n    select:\n        amount\nquery relation_aggregate:\n    from ordinary\n    select:\n        total = sum(amount)\nquery pure_grouping:\n    from users\n    group by:\n        status\n    select:\n        status\n",
    );
    let eligible: Vec<bool> = ["aggregate", "grouped", "pure_grouping", "ordinary"]
        .iter()
        .map(|name| _is_project_aggregate_grouped_definition(&n.ast, &n.derived(name)))
        .collect();
    assert_eq!(eligible, [true, true, true, false]);
    for name in [
        "aggregate",
        "grouped",
        "relation_aggregate",
        "pure_grouping",
    ] {
        let bundle = persistence(&mut n, name);
        let definition = n.derived(name);
        assert!(
            *n.model().relation_let_scope_facts[&definition] == *bundle.let_scope_facts,
            "{name}"
        );
    }
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_aggregate_only_schema_facts_graph_and_lineage_are_persisted_atomically
#[test]
fn test_aggregate_only_schema_facts_graph_and_lineage_are_persisted_atomically() {
    let n = project(
        "l5fp-sem1-agg-only",
        &aggregate_body(
            "total = count()\n        maximum = max(amount)\n        summed = sum(amount + tax)",
        ),
    );
    let model = n.model();
    let definition = n.derived("candidate");
    let state = &model.relation_row_schema_states[&definition];
    let schema = &model.relation_row_schemas[&definition];
    let facts = &model.relation_aggregate_result_facts[&definition];
    let graph = &model.relation_row_dependency_graphs[&definition];
    let lineage = &model.relation_row_lineages[&definition];
    assert_eq!(state.status, Status::Concrete);
    assert_eq!(state.reason, Reason::DirectSourceConcrete);
    assert!(Arc::ptr_eq(
        state.schema.as_ref().expect("a schema"),
        schema
    ));
    assert_eq!(
        schema.fields.keys().collect::<Vec<_>>(),
        ["total", "maximum", "summed"]
    );
    assert!(
        schema
            .fields
            .values()
            .all(|field| field.result_role == Role::AggregateResult)
    );
    assert_eq!(
        facts.keys().collect::<Vec<_>>(),
        ["total", "maximum", "summed"]
    );
    let direct_facts: Vec<_> = facts.values().map(direct).collect();
    assert_eq!(
        direct_facts
            .iter()
            .map(|fact| fact.function.as_str())
            .collect::<Vec<_>>(),
        ["count", "max", "sum"]
    );
    assert_eq!(
        direct_facts
            .iter()
            .map(|fact| fact.argument_count)
            .collect::<Vec<_>>(),
        [0, 1, 1]
    );
    assert_eq!(
        model.relation_let_scope_facts[&definition].status,
        ProjectLetScopeFactsStatus::Absent
    );
    assert_eq!(graph.status, ProjectRowDependencyGraphStatus::Concrete);
    assert_eq!(
        graph.reason,
        ProjectRowDependencyGraphReason::DirectSourceConcrete
    );
    assert_eq!(lineage.status, ProjectRowLineageStatus::Concrete);
    assert_eq!(
        lineage.reason,
        ProjectRowLineageReason::DirectSourceConcrete
    );
    assert_eq!(
        graph.edges.iter().map(|edge| edge.kind).collect::<Vec<_>>(),
        [
            Edge::AggregateRelationInput,
            Edge::AggregateArgument,
            Edge::AggregateArgument,
            Edge::AggregateArgument
        ]
    );
    assert_eq!(
        lineage
            .facts
            .iter()
            .map(|fact| fact.kind.value())
            .collect::<Vec<_>>(),
        graph
            .edges
            .iter()
            .map(|edge| edge.kind.value())
            .collect::<Vec<_>>()
    );
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_grouped_schema_group_key_and_aggregate_facts_preserve_select_order
#[test]
fn test_grouped_schema_group_key_and_aggregate_facts_preserve_select_order() {
    let n = project(
        "l5fp-sem1-agg-grouped",
        "query grouped:\n    from users\n    group by:\n        status\n        region\n    select:\n        region_name = region\n        total = count()\n        status\n        summed = sum(amount)\n",
    );
    let model = n.model();
    let definition = n.derived("grouped");
    let schema = &model.relation_row_schemas[&definition];
    let facts = &model.relation_aggregate_result_facts[&definition];
    let graph = &model.relation_row_dependency_graphs[&definition];
    assert_eq!(
        schema.fields.keys().collect::<Vec<_>>(),
        ["region_name", "total", "status", "summed"]
    );
    assert_eq!(
        schema
            .fields
            .values()
            .map(|field| field.result_role)
            .collect::<Vec<_>>(),
        [
            Role::GroupKey,
            Role::AggregateResult,
            Role::GroupKey,
            Role::AggregateResult
        ]
    );
    assert_eq!(facts.keys().collect::<Vec<_>>(), ["total", "summed"]);
    let direct_facts: Vec<_> = facts.values().map(direct).collect();
    assert_eq!(
        direct_facts
            .iter()
            .map(|fact| fact.function.as_str())
            .collect::<Vec<_>>(),
        ["count", "sum"]
    );
    assert!(direct_facts.iter().all(|fact| fact.grouped));
    let projection_edges: Vec<(Edge, &str, Option<&str>)> = graph
        .edges
        .iter()
        .filter(|edge| matches!(edge.kind, Edge::DirectProjection | Edge::RenamedProjection))
        .map(|edge| {
            (
                edge.kind,
                edge.from_node.name.as_str(),
                edge.to_node.field_name.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        projection_edges,
        [
            (Edge::RenamedProjection, "region_name", Some("region")),
            (Edge::DirectProjection, "status", Some("status"))
        ]
    );
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_selected_let_and_field_bearing_expression_aggregates_use_one_canonical_fact_set
///
/// The spy's captured let facts and readiness (stub route): the persistence
/// bundle rebuilt on the model's inputs; every persisted value equals it.
#[test]
fn test_selected_let_and_field_bearing_expression_aggregates_use_one_canonical_fact_set() {
    let mut n = project(
        "l5fp-sem1-agg-selected-let",
        "query candidate:\n    from users\n    let base = amount + tax\n    let selected = base + amount\n    select:\n        total = sum(selected)\n        weighted = avg(score * weight)\n        distinct_status = count_distinct(lower(trim(status)))\n",
    );
    let bundle = persistence(&mut n, "candidate");
    assert_persisted(&n, "candidate", &bundle);
    let model = n.model();
    let definition = n.derived("candidate");
    let finalization = &bundle
        .dependency_lineage_readiness
        .clause_readiness
        .finalization;
    let persisted = &model.relation_aggregate_result_facts[&definition];
    assert_eq!(
        persisted.keys().collect::<Vec<_>>(),
        ["total", "weighted", "distinct_status"]
    );
    assert_eq!(
        persisted
            .values()
            .map(|fact| direct(fact).function.as_str())
            .collect::<Vec<_>>(),
        ["sum", "avg", "count_distinct"]
    );
    for (name, fact) in persisted {
        assert!(*fact == finalization.aggregate_result_facts[name], "{name}");
    }
    let graph = &model.relation_row_dependency_graphs[&definition];
    let mut targets: Vec<(&str, Node, &str)> = graph
        .edges
        .iter()
        .filter(|edge| edge.kind == Edge::AggregateArgument)
        .map(|edge| {
            let to = &edge.to_node;
            let target = to
                .binding_name
                .as_deref()
                .or(to.field_name.as_deref())
                .unwrap_or_default();
            (edge.from_node.name.as_str(), to.kind, target)
        })
        .collect();
    targets.dedup();
    let expected = [
        ("total", Node::LetBinding, "selected"),
        ("weighted", Node::UpstreamField, "score"),
        ("weighted", Node::UpstreamField, "weight"),
        ("distinct_status", Node::UpstreamField, "status"),
    ];
    assert!(
        targets.iter().all(|item| expected.contains(item))
            && expected.iter().all(|item| targets.contains(item))
    );
    assert!(
        graph
            .edges
            .iter()
            .any(|edge| edge.kind == Edge::LetExpression)
    );
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_count_relation_input_persists_without_fabricated_field_leaf
#[test]
fn test_count_relation_input_persists_without_fabricated_field_leaf() {
    let n = project("l5fp-sem1-agg-count", &aggregate_body("total = count()"));
    let model = n.model();
    let definition = n.derived("candidate");
    let graph = &model.relation_row_dependency_graphs[&definition];
    let lineage = &model.relation_row_lineages[&definition];
    assert_eq!(
        graph.edges.iter().map(|edge| edge.kind).collect::<Vec<_>>(),
        [Edge::AggregateRelationInput]
    );
    assert_eq!(graph.edges[0].from_node.name, "total");
    assert_eq!(graph.edges[0].to_node.kind, Node::RelationInput);
    assert_eq!(graph.edges[0].to_node.name, "users");
    assert!(
        graph
            .nodes
            .iter()
            .all(|node| node.kind != Node::UpstreamField)
    );
    assert_eq!(
        lineage
            .facts
            .iter()
            .map(|fact| fact.kind)
            .collect::<Vec<_>>(),
        [ProjectRowLineageFactKind::AggregateRelationInput]
    );
    assert_eq!(
        lineage.facts[0].upstream_segment.kind,
        ProjectRowLineageSegmentKind::RelationInput
    );
    assert!(
        lineage
            .facts
            .iter()
            .all(|fact| fact.upstream_segment.field_name.is_none())
    );
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_source_table_query_and_relation_upstream_reasons_are_parity_locked
#[test]
fn test_source_table_query_and_relation_upstream_reasons_are_parity_locked() {
    let n = project(
        "l5fp-sem1-agg-reasons",
        "table direct_table:\n    from users\n    select:\n        total = sum(amount)\nquery direct_query:\n    from users\n    select:\n        total = sum(amount)\ntable table_seed:\n    from users\n    select:\n        amount\nquery from_table:\n    from table_seed\n    select:\n        total = sum(amount)\nquery query_seed:\n    from users\n    select:\n        amount\ntable from_query:\n    from query_seed\n    select:\n        total = sum(amount)\nquery counted:\n    from users\n    select:\n        total = count()\nquery count_rollup:\n    from counted\n    select:\n        summed = sum(total)\n",
    );
    let model = n.model();
    for (name, reason) in [
        ("direct_table", Reason::DirectSourceConcrete),
        ("direct_query", Reason::DirectSourceConcrete),
        ("from_table", Reason::RelationUpstreamConcrete),
        ("from_query", Reason::RelationUpstreamConcrete),
        ("count_rollup", Reason::RelationUpstreamConcrete),
    ] {
        let definition = n.derived(name);
        let state = &model.relation_row_schema_states[&definition];
        assert_eq!(
            (state.status, state.reason),
            (Status::Concrete, reason),
            "{name}"
        );
        assert_eq!(
            model.relation_row_dependency_graphs[&definition]
                .reason
                .value(),
            reason.value()
        );
        assert_eq!(
            model.relation_row_lineages[&definition].reason.value(),
            reason.value()
        );
    }
    assert!(matches!(
        n.derived("direct_table"),
        TableDefOrQueryDef::TableDef(_)
    ));
    assert!(matches!(
        n.derived("direct_query"),
        TableDefOrQueryDef::QueryDef(_)
    ));
    assert!(matches!(
        n.derived("from_table"),
        TableDefOrQueryDef::QueryDef(_)
    ));
    assert!(matches!(
        n.derived("from_query"),
        TableDefOrQueryDef::TableDef(_)
    ));
    let lineage = &model.relation_row_lineages[&n.derived("count_rollup")];
    assert!(lineage.facts.iter().any(|fact| fact.kind
        == ProjectRowLineageFactKind::TransitiveDependency
        && fact.upstream_segment.kind == ProjectRowLineageSegmentKind::RelationInput
        && fact.upstream_segment.name == "users"));
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_one_hop_downstream_uses_bare_and_immediate_qualified_outputs_only
#[test]
fn test_one_hop_downstream_uses_bare_and_immediate_qualified_outputs_only() {
    let n = project(
        "l5fp-sem1-agg-one-hop",
        "query aggregate:\n    from users\n    group by:\n        status\n    select:\n        label = status\n        total = sum(amount)\nquery bare:\n    from aggregate\n    select:\n        label\n        total\ntable qualified:\n    from aggregate\n    select:\n        label_copy = aggregate.label\n        total_copy = aggregate.total\nquery wrong_source:\n    from aggregate\n    select:\n        bad = users.total\nquery hidden_argument:\n    from aggregate\n    select:\n        amount\nquery hidden_group_key:\n    from aggregate\n    select:\n        status\nquery wrong_earlier:\n    from bare\n    select:\n        bad = aggregate.total\nquery multi_part:\n    from aggregate\n    select:\n        bad = db.aggregate.total\nquery selected_let:\n    from users\n    let gross = amount + tax\n    select:\n        total = sum(gross)\nquery let_downstream:\n    from selected_let\n    select:\n        total\nquery hidden_let:\n    from selected_let\n    select:\n        gross\n",
    );
    let model = n.model();
    let fields = |name: &str| {
        model.relation_row_schemas[&n.derived(name)]
            .fields
            .keys()
            .cloned()
            .collect::<Vec<_>>()
    };
    let status = |name: &str| model.relation_row_schema_states[&n.derived(name)].status;
    assert_eq!(fields("bare"), ["label", "total"]);
    assert_eq!(fields("qualified"), ["label_copy", "total_copy"]);
    for name in ["bare", "qualified", "selected_let", "let_downstream"] {
        assert_eq!(status(name), Status::Concrete, "{name}");
    }
    assert_eq!(fields("let_downstream"), ["total"]);
    for name in [
        "wrong_source",
        "hidden_argument",
        "hidden_group_key",
        "wrong_earlier",
        "multi_part",
        "hidden_let",
    ] {
        assert_non_concrete(&n, name, Status::Unknown, Reason::UnknownSchema);
    }
    let pairs: Vec<(String, String)> = n
        .semantic
        .diagnostics
        .iter()
        .map(|item| {
            (
                item.code.clone(),
                item.message.as_str().expect("UTF-8").to_owned(),
            )
        })
        .collect();
    for field in [
        "users.total",
        "amount",
        "status",
        "aggregate.total",
        "db.aggregate.total",
        "gross",
    ] {
        let pair = ("PIE-S2102".to_owned(), format!("Unknown field: {field}"));
        assert!(pairs.contains(&pair), "{pair:?}");
    }
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_multi_hop_table_query_chain_activates_after_complete_upstream_persistence
#[test]
fn test_multi_hop_table_query_chain_activates_after_complete_upstream_persistence() {
    let n = project(
        "l5fp-sem1-agg-multi-hop",
        "query aggregate:\n    from users\n    group by:\n        status\n    select:\n        label = status\n        total = sum(amount)\ntable middle:\n    from aggregate\n    select:\n        key = aggregate.label\n        copied_total = aggregate.total\nquery next_hop:\n    from middle\n    select:\n        label = middle.key\n        total = middle.copied_total\ntable final:\n    from next_hop\n    select:\n        label\n        total\n",
    );
    let model = n.model();
    let definitions: Vec<TableDefOrQueryDef> = ["aggregate", "middle", "next_hop", "final"]
        .iter()
        .map(|name| n.derived(name))
        .collect();
    assert_eq!(
        model
            .relation_row_schema_states
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        definitions
    );
    assert_eq!(
        model
            .relation_row_schemas
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        definitions
    );
    assert_eq!(
        model
            .relation_row_dependency_graphs
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        definitions
    );
    assert_eq!(
        model
            .relation_row_lineages
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        definitions
    );
    assert_eq!(
        model
            .relation_aggregate_result_facts
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        definitions[..1]
    );
    assert!(
        definitions.iter().all(
            |definition| model.relation_row_schema_states[definition].status == Status::Concrete
        )
    );
    let last = &definitions[3];
    let final_graph = &model.relation_row_dependency_graphs[last];
    assert!(
        final_graph
            .edges
            .iter()
            .all(|edge| edge.to_node.relation_name.as_deref() == Some("next_hop"))
    );
    assert!(!final_graph.edges.is_empty());
    let names: Vec<&str> = model.relation_row_lineages[last]
        .facts
        .iter()
        .map(|fact| fact.upstream_segment.name.as_str())
        .collect();
    for name in [
        "next_hop.label",
        "next_hop.total",
        "middle.key",
        "middle.copied_total",
        "aggregate.label",
        "aggregate.total",
        "users.status",
        "users.amount",
    ] {
        assert!(names.contains(&name), "{name}");
    }
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_downstream_ordinary_projection_resets_result_role_and_preserves_ancestry
#[test]
fn test_downstream_ordinary_projection_resets_result_role_and_preserves_ancestry() {
    let n = project(
        "l5fp-sem1-agg-downstream",
        "query aggregate:\n    from users\n    group by:\n        status\n    select:\n        label = status\n        total = sum(amount)\nquery downstream:\n    from aggregate\n    select:\n        status_copy = label\n        total_copy = total\n",
    );
    let model = n.model();
    let downstream = n.derived("downstream");
    let upstream_schema = &model.relation_row_schemas[&n.derived("aggregate")];
    let downstream_schema = &model.relation_row_schemas[&downstream];
    assert_eq!(upstream_schema.fields["label"].result_role, Role::GroupKey);
    assert_eq!(
        upstream_schema.fields["total"].result_role,
        Role::AggregateResult
    );
    for (upstream_name, downstream_name) in [("label", "status_copy"), ("total", "total_copy")] {
        let upstream_field = &upstream_schema.fields[upstream_name];
        let downstream_field = &downstream_schema.fields[downstream_name];
        assert_eq!(downstream_field.result_role, Role::OrdinaryRowValue);
        assert!(Arc::ptr_eq(
            &downstream_field.resolved_type,
            &upstream_field.resolved_type
        ));
        assert_eq!(downstream_field.nullability, upstream_field.nullability);
    }
    assert!(
        !model
            .relation_aggregate_result_facts
            .contains_key(&downstream)
    );
    let graph = &model.relation_row_dependency_graphs[&downstream];
    assert_eq!(
        graph.edges.iter().map(|edge| edge.kind).collect::<Vec<_>>(),
        [Edge::RenamedProjection, Edge::RenamedProjection]
    );
    let lineage = &model.relation_row_lineages[&downstream];
    for (output_name, source_name) in [
        ("status_copy", "users.status"),
        ("total_copy", "users.amount"),
    ] {
        let output_facts: Vec<_> = lineage
            .facts
            .iter()
            .filter(|fact| fact.output_segment.output_name.as_deref() == Some(output_name))
            .collect();
        assert_eq!(
            output_facts[0].kind,
            ProjectRowLineageFactKind::RenamedProjection
        );
        assert_eq!(
            output_facts[0].upstream_segment.kind,
            ProjectRowLineageSegmentKind::UpstreamField
        );
        assert!(output_facts[1..].iter().any(|fact| fact.kind
            == ProjectRowLineageFactKind::TransitiveDependency
            && fact.upstream_segment.name == source_name));
    }
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_non_concrete_results_persist_atomically_and_do_not_activate_downstream
#[test]
fn test_non_concrete_results_persist_atomically_and_do_not_activate_downstream() {
    let n = project(
        "l5fp-sem1-agg-non-concrete",
        "query invalid_literal:\n    from users\n    select:\n        total = sum(1)\nquery unknown_downstream:\n    from invalid_literal\n    select:\n        total\nquery unsupported_order:\n    from users\n    select:\n        total = count()\n    order by:\n        amount desc\nquery deferred_downstream:\n    from unsupported_order\n    select:\n        total\n",
    );
    assert_non_concrete(
        &n,
        "invalid_literal",
        Status::Unknown,
        Reason::InvalidAggregateOrGroupedOutput,
    );
    assert_non_concrete(
        &n,
        "unknown_downstream",
        Status::Unknown,
        Reason::UpstreamUnknown,
    );
    assert_non_concrete(
        &n,
        "unsupported_order",
        Status::Deferred,
        Reason::AggregateOrGroupedDeferred,
    );
    assert_non_concrete(
        &n,
        "deferred_downstream",
        Status::Deferred,
        Reason::UpstreamDeferred,
    );
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_duplicate_unknown_invalid_unresolved_and_cycle_outcomes_remain_atomic
///
/// The spy on `build_project_aggregate_grouped_persistence` (stub route):
/// the four persisted definitions are exactly those
/// `_is_project_aggregate_grouped_definition` admits with a resolved,
/// unblocked upstream, and the bundle rebuilt for each equals the persisted
/// values; the call order has no seam (Q2).
#[test]
fn test_duplicate_unknown_invalid_unresolved_and_cycle_outcomes_remain_atomic() {
    let mut n = parsed_only(
        "l5fp-sem1-agg-duplicate",
        USER,
        "query duplicate_output:\n    from users\n    select:\n        duplicate = sum(amount)\n        duplicate = avg(score)\nquery duplicate_key:\n    from users\n    group by:\n        status\n        users.status\n    select:\n        status\n        total = count()\nquery unavailable:\n    from users\n    select:\n        total = sum(missing)\nquery invalid:\n    from users\n    select:\n        total = sum(1)\nquery unresolved:\n    from absent\n    select:\n        total = count()\nquery cycle_a:\n    from cycle_b\n    select:\n        total = count()\nquery cycle_b:\n    from cycle_a\n    select:\n        total = count()\n",
    );
    for (name, status, reason) in [
        (
            "duplicate_output",
            Status::Unknown,
            Reason::DuplicateOutputName,
        ),
        ("duplicate_key", Status::Unknown, Reason::DuplicateGroupKey),
        (
            "unavailable",
            Status::Unknown,
            Reason::UnavailableAggregateOrGroupedFact,
        ),
        (
            "invalid",
            Status::Unknown,
            Reason::InvalidAggregateOrGroupedOutput,
        ),
        (
            "unresolved",
            Status::Blocked,
            Reason::UnresolvedRelationBlocked,
        ),
        ("cycle_a", Status::Blocked, Reason::CycleBlocked),
        ("cycle_b", Status::Blocked, Reason::CycleBlocked),
    ] {
        assert_non_concrete(&n, name, status, reason);
    }
    for name in [
        "duplicate_output",
        "duplicate_key",
        "unavailable",
        "invalid",
    ] {
        let bundle = persistence(&mut n, name);
        let finalization = &bundle
            .dependency_lineage_readiness
            .clause_readiness
            .finalization;
        assert!(*n.model().relation_let_scope_facts[&n.derived(name)] == *bundle.let_scope_facts);
        assert_ne!(finalization.state.status, Status::Concrete, "{name}");
        assert!(Arc::ptr_eq(&bundle.state, &finalization.state));
        assert_eq!(
            n.model().relation_row_schema_states[&n.derived(name)],
            bundle.state
        );
    }
    let diagnostic_codes: Vec<&str> = n
        .semantic
        .diagnostics
        .iter()
        .map(|item| item.code.as_str())
        .collect();
    assert!(diagnostic_codes.contains(&"PIE-S2301") && diagnostic_codes.contains(&"PIE-S2302"));
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_clause_readiness_gates_activation_without_new_persisted_model_field
///
/// The spy's captured readiness (stub route): rebuilt by
/// `build_project_aggregate_grouped_dependency_lineage_readiness` on the
/// model's inputs. `ProjectSemanticModel`'s field set is pinned by an
/// exhaustive struct pattern (no clause-readiness field).
#[test]
fn test_clause_readiness_gates_activation_without_new_persisted_model_field() {
    let mut n = parsed_only(
        "l5fp-sem1-agg-clauses",
        USER,
        "query ready:\n    from users\n    group by:\n        status\n    select:\n        label = status\n        total = count()\n    having:\n        (total > 0) and (label == \"open\")\n    order by:\n        total desc\n        label asc\n    limit 5\nquery ready_downstream:\n    from ready\n    select:\n        total\nquery invalid_clause:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\n    having:\n        amount > 0\nquery blocked_downstream:\n    from invalid_clause\n    select:\n        total\n",
    );
    let ready = persistence(&mut n, "ready");
    let invalid = persistence(&mut n, "invalid_clause");
    let clause = &ready.dependency_lineage_readiness.clause_readiness;
    assert_eq!(
        clause.status,
        ProjectAggregateGroupedClauseReadinessStatus::Concrete
    );
    assert_eq!(
        clause.reason,
        ProjectAggregateGroupedClauseReadinessReason::ClausesReady
    );
    assert!(clause.limit_present);
    let kinds: Vec<_> = clause
        .dependency_facts
        .iter()
        .map(|fact| fact.kind)
        .collect();
    let expected = [
        ProjectRelationClauseDependencyKind::GroupKeyInput,
        ProjectRelationClauseDependencyKind::SatisfyingOutput,
        ProjectRelationClauseDependencyKind::GroupedOrderOutput,
    ];
    assert!(
        kinds.iter().all(|kind| expected.contains(kind))
            && expected.iter().all(|kind| kinds.contains(kind))
    );
    let model = n.model();
    assert_eq!(
        model.relation_row_schema_states[&n.derived("ready")].status,
        Status::Concrete
    );
    assert_eq!(
        model.relation_row_schema_states[&n.derived("ready_downstream")].status,
        Status::Concrete
    );
    let invalid = &invalid.dependency_lineage_readiness;
    assert_eq!(
        invalid.clause_readiness.finalization.state.status,
        Status::Concrete
    );
    assert_eq!(
        invalid.dependency_graph.status,
        ProjectRowDependencyGraphStatus::Unknown
    );
    assert_non_concrete(
        &n,
        "invalid_clause",
        Status::Unknown,
        Reason::InvalidAggregateOrGroupedOutput,
    );
    assert_non_concrete(
        &n,
        "blocked_downstream",
        Status::Unknown,
        Reason::UpstreamUnknown,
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
    } = model;
    let graph_values: Vec<&str> = model.relation_row_dependency_graphs[&n.derived("ready")]
        .edges
        .iter()
        .map(|edge| edge.kind.value())
        .collect();
    for value in [
        "group_key_input",
        "satisfying_output",
        "grouped_order_output",
    ] {
        assert!(!graph_values.contains(&value), "{value}");
    }
    let (_, serialized_text) = json_document(&n);
    for private_value in [
        "ProjectAggregateGroupedClauseReadiness",
        "WindowResultProjectFact",
        "relation_clause_readiness",
        "relation_window_result_facts",
        "group_key_input",
        "satisfying_output",
        "grouped_order_output",
        "limit_present",
    ] {
        assert!(!serialized_text.contains(private_value), "{private_value}");
    }
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_pure_grouping_persists_helper_deferred_reason_with_empty_payloads
#[test]
fn test_pure_grouping_persists_helper_deferred_reason_with_empty_payloads() {
    let n = project(
        "l5fp-sem1-agg-pure",
        "query pure_grouping:\n    from users\n    group by:\n        status\n    select:\n        status\nquery downstream:\n    from pure_grouping\n    select:\n        status\n",
    );
    assert_non_concrete(
        &n,
        "pure_grouping",
        Status::Deferred,
        Reason::AggregateOrGroupedDeferred,
    );
    assert_non_concrete(&n, "downstream", Status::Deferred, Reason::UpstreamDeferred);
    assert!(n.semantic.diagnostics.is_empty());
}

/// tests/test_semantic_aggregate_grouped_downstream_propagation.py::test_persistence_helper_is_private_no_full_analyze_and_unserialized
///
/// `__all__`, the package attributes and the helper's source-text pins are
/// Python module surface. The forbid half (parse-only never persists) is
/// type-enforced: `ProjectParseCheckResult` has no semantic model to persist
/// into (`check_project_parse_only` returns it). The JSON v2 document's keys
/// and its private-value absences are ported.
#[test]
fn test_persistence_helper_is_private_no_full_analyze_and_unserialized() {
    let n = parsed_only(
        "l5fp-sem1-agg-private",
        USER,
        &aggregate_body("total = count()"),
    );
    assert!(n.parsed.ok());
    let (keys, serialized_text) = json_document(&n);
    assert_eq!(keys, DOCUMENT_KEYS);
    for value in [
        "ProjectAggregateGroupedPersistenceBundle",
        "ProjectAggregateGroupedDependencyLineageReadiness",
        "WindowResultProjectFact",
        "relation_aggregate_result_facts",
        "relation_window_result_facts",
        "aggregate_relation_input",
        "satisfying_output",
        "grouped_order_output",
    ] {
        assert!(!serialized_text.contains(value), "{value}");
    }
}

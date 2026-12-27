//! `tests/test_semantic_private_result_role_output_identity.py`: row result roles and aggregate
//! result facts.
//!
//! `test_aggregate_result_fact_validation_is_structural_only` and
//! `test_model_rejects_inconsistent_aggregate_result_facts` are ported in
//! `pietto-project/tests/result_roles.rs` (existing).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_diag::errors::SourceLocation;
use pietto_project_core::_project::model::{
    ProjectAggregateResultFact, ProjectAnyAggregateResultFact, ProjectResolvedType,
    ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability, ProjectRowResultRole,
    ProjectRowSchema,
};
use pietto_semantic::semantic::window_semantics::{DistributionWindowPolicy, RankingAdvancePolicy};
use pyvalue::PyStr;

use crate::forge::{Project, derived_definition, semantic_model};

/// `_aggregate_project(path)`: a schema-v1 project over `models.pietto`.
fn aggregate_project(name: &str) -> Project {
    Project::new(
        name,
        &[
            (
                "pietto.toml",
                "schema_version = 1\n\n[sources]\ninclude = [\"models.pietto\"]\n",
            ),
            (
                "models.pietto",
                "shape User:\n    id: Int\n    email: Text\n    score: Int\n    bonus: Int | None\n\
                 source users: User = postgres.table(\"users\")\n\
                 query aggregate:\n    from users\n    select:\n        total = count()\n\
                 \x20       maximum = max(score)\n\
                 query grouped:\n    from users\n    group by:\n        email\n    select:\n\
                 \x20       email\n        total = count()\n",
            ),
        ],
    )
}

/// `_row_field(name, result_role=...)`.
fn row_field(name: &str, result_role: ProjectRowResultRole) -> Arc<ProjectRowField> {
    Arc::new(ProjectRowField {
        name: name.to_owned(),
        resolved_type: Arc::new(ProjectResolvedType {
            name: "Int".to_owned(),
            kind: ProjectResolvedTypeKind::Builtin,
            symbol: None,
            nested: None,
            digits: Default::default(),
        }),
        nullability: ProjectRowFieldNullability::NonNull,
        field_def: None,
        provenance: None,
        result_role,
    })
}

/// `_fact(function=..., output_name=..., grouped=..., argument_count=...)`.
fn fact(
    function: &str,
    output_name: &str,
    grouped: bool,
    argument_count: i64,
) -> ProjectAnyAggregateResultFact {
    let fact = ProjectAggregateResultFact {
        function: function.to_owned(),
        output_name: output_name.to_owned(),
        grouped,
        argument_count,
        location: Arc::new(SourceLocation {
            path: Some(PyStr::from("models.pietto")),
            line: 1,
            column: 1,
            end_line: None,
            end_column: None,
        }),
    };
    fact.__post_init__().expect("a fact");
    ProjectAnyAggregateResultFact::ProjectAggregateResultFact(Arc::new(fact))
}

/// tests/test_semantic_private_result_role_output_identity.py::test_result_role_and_fact_carriers_are_exact_frozen_and_slots
///
/// Field names, `__slots__`, no `__dict__` and frozen assignment are type-enforced
/// (`ProjectRowField`, `ProjectAggregateResultFact`, `RankingWindowSemanticFact`,
/// `DistributionWindowSemanticFact`, `WindowOrderFieldBinding`, `WindowOrderBindingFact`,
/// `WindowExpressionAnalysis`).
#[test]
fn test_result_role_and_fact_carriers_are_exact_frozen_and_slots() {
    use ProjectRowResultRole::*;
    assert_eq!(
        ProjectRowResultRole::ALL,
        [OrdinaryRowValue, GroupKey, AggregateResult, WindowResult]
    );
    assert_eq!(
        (ProjectRowResultRole::ALL.iter())
            .map(|role| role.value())
            .collect::<Vec<_>>(),
        [
            "ordinary_row_value",
            "group_key",
            "aggregate_result",
            "window_result"
        ]
    );
    assert_eq!(
        (RankingAdvancePolicy::ALL.iter())
            .map(|policy| policy.value())
            .collect::<Vec<_>>(),
        [
            "per_row",
            "preceding_row_count_plus_one",
            "preceding_distinct_peer_group_count_plus_one"
        ]
    );
    assert_eq!(
        (DistributionWindowPolicy::ALL.iter())
            .map(|policy| policy.value())
            .collect::<Vec<_>>(),
        [
            "percent_rank",
            "cumulative_distribution",
            "balanced_buckets"
        ]
    );
    let row_field = row_field("id", OrdinaryRowValue);
    assert_eq!(row_field.result_role, OrdinaryRowValue);
    let ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) =
        fact("Future_AGG", "total", false, 0)
    else {
        unreachable!()
    };
    assert_eq!(fact.function, "Future_AGG");
    // The Python test reads its own source for the builder; the Rust mirror's source holds it.
    let window_source = include_str!("../../src/_project/window_semantics.rs");
    assert!(window_source.contains("pub fn build_window_result_project_fact("));
    assert!(window_source.contains("WindowResultProjectFact {"));
}

/// tests/test_semantic_private_result_role_output_identity.py::test_nested_fact_maps_are_defensive_readonly_and_source_ordered
///
/// The defensive copy and the read-only maps are type-enforced (`ProjectSemanticModel` owns its
/// `IndexMap`s; a caller's later mutation cannot reach them).
#[test]
fn test_nested_fact_maps_are_defensive_readonly_and_source_ordered() {
    use ProjectRowResultRole::{AggregateResult, GroupKey};
    let stages = aggregate_project("nested_fact_maps").parse();
    assert!(stages.parsed.ok());
    let aggregate = derived_definition(&stages.ast, &stages.parsed, "aggregate");
    let grouped = derived_definition(&stages.ast, &stages.parsed, "grouped");
    let schema = |fields: &[(&str, ProjectRowResultRole)]| {
        Arc::new(ProjectRowSchema {
            fields: (fields.iter())
                .map(|(name, role)| ((*name).to_owned(), row_field(name, *role)))
                .collect(),
            is_unknown: false,
        })
    };
    let mut model = semantic_model(stages.parsed.parsed_inputs.clone());
    model.relation_row_schemas = IndexMap::from([
        (
            aggregate.clone(),
            schema(&[("total", AggregateResult), ("maximum", AggregateResult)]),
        ),
        (
            grouped.clone(),
            schema(&[("email", GroupKey), ("total", AggregateResult)]),
        ),
    ]);
    model.relation_aggregate_result_facts = IndexMap::from([
        (
            aggregate.clone(),
            IndexMap::from([
                ("total".to_owned(), fact("count", "total", false, 0)),
                ("maximum".to_owned(), fact("max", "maximum", false, 1)),
            ]),
        ),
        (
            grouped.clone(),
            IndexMap::from([("total".to_owned(), fact("count", "total", true, 0))]),
        ),
    ]);
    model
        .__post_init__(&stages.ast)
        .expect("a consistent model");
    assert_eq!(
        model
            .relation_aggregate_result_facts
            .keys()
            .collect::<Vec<_>>(),
        [&aggregate, &grouped]
    );
    assert_eq!(
        model.relation_aggregate_result_facts[&aggregate]
            .keys()
            .collect::<Vec<_>>(),
        ["total", "maximum"]
    );
    assert_eq!(
        model.relation_aggregate_result_facts[&grouped]
            .keys()
            .collect::<Vec<_>>(),
        ["total"]
    );
}

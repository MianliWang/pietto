//! Row result roles and the aggregate result facts of a flat project's semantic model, and
//! their validation. Ported from the Python
//! `tests/test_semantic_private_result_role_output_identity.py`, whose subject
//! (`pietto._project`) the native wheel removes.

use crate::common;

use std::sync::Arc;

use common::{Project, users_module};
use indexmap::IndexMap;
use pietto_diag::errors::SourceLocation;
use pietto_project_core::_project::model::*;
use pietto_project_core::py::TableDefOrQueryDef;
use pyvalue::PyStr;

const ORDINARY: &str = "query projected:
    from users
    let adjusted = score + bonus
    select:
        id
        renamed = id
        computed = score + bonus
        adjusted
query downstream:
    from projected
    select:
        computed
";

const AGGREGATE: &str = "query aggregate:
    from users
    select:
        total = count()
        maximum = max(score)
query grouped:
    from users
    group by:
        email
    select:
        email
        total = count()
";

fn project(name: &str, relations: &str) -> Project {
    Project::new(
        &format!("result_roles_{name}"),
        1,
        &[("models.pietto", &users_module(relations))],
    )
}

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

fn schema(fields: &[(&str, ProjectRowResultRole)]) -> Arc<ProjectRowSchema> {
    Arc::new(ProjectRowSchema {
        fields: fields
            .iter()
            .map(|(name, role)| ((*name).to_owned(), row_field(name, *role)))
            .collect(),
        is_unknown: false,
    })
}

fn fact(
    function: &str,
    output_name: &str,
    grouped: bool,
    argument_count: i64,
) -> ProjectAggregateResultFact {
    ProjectAggregateResultFact {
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
    }
}

fn facts(
    entries: &[(&str, ProjectAggregateResultFact)],
) -> IndexMap<String, ProjectAnyAggregateResultFact> {
    entries
        .iter()
        .map(|(name, fact)| {
            (
                (*name).to_owned(),
                ProjectAnyAggregateResultFact::ProjectAggregateResultFact(Arc::new(fact.clone())),
            )
        })
        .collect()
}

#[test]
fn aggregate_result_fact_validation_is_structural_only() {
    assert!(
        fact("Future_AGG", "total", false, 17)
            .__post_init__()
            .is_ok()
    );
    for (bad, message) in [
        (fact("", "total", false, 0), "requires function"),
        (fact("Future_AGG", "", false, 0), "requires output name"),
        (
            fact("Future_AGG", "total", false, -1),
            "non-negative argument count",
        ),
    ] {
        let error = bad.__post_init__().expect_err(message);
        assert!(format!("{error:?}").contains(message), "{error:?}");
    }
}

#[test]
fn model_rejects_inconsistent_aggregate_result_facts() {
    use ProjectRowResultRole::{AggregateResult, GroupKey, OrdinaryRowValue};
    let p = project("validation", AGGREGATE);
    let (aggregate, grouped) = (p.relation("aggregate"), p.relation("grouped"));
    let future = fact("Future_AGG", "total", false, 0);
    let aggregate_schema = schema(&[("total", AggregateResult)]);
    let check = |schemas: &[(&TableDefOrQueryDef, Arc<ProjectRowSchema>)],
                 all: &[(
        &TableDefOrQueryDef,
        IndexMap<String, ProjectAnyAggregateResultFact>,
    )],
                 message: &str| {
        let schemas: IndexMap<_, _> = schemas
            .iter()
            .map(|(d, s)| ((*d).clone(), s.clone()))
            .collect();
        let all: IndexMap<_, _> = all.iter().map(|(d, f)| ((*d).clone(), f.clone())).collect();
        let error =
            _validate_project_aggregate_result_facts(&p.ast, &schemas, &all).expect_err(message);
        assert!(
            format!("{error:?}").contains(message),
            "{message}: {error:?}"
        );
    };
    check(
        &[(&aggregate, aggregate_schema.clone())],
        &[(&aggregate, facts(&[("other", future.clone())]))],
        "output key mismatch",
    );
    check(
        &[],
        &[(&aggregate, facts(&[("total", future.clone())]))],
        "require relation schema",
    );
    check(
        &[(&aggregate, schema(&[("other", OrdinaryRowValue)]))],
        &[(&aggregate, facts(&[("total", future.clone())]))],
        "requires schema field",
    );
    for role in [OrdinaryRowValue, GroupKey] {
        check(
            &[(&aggregate, schema(&[("total", role)]))],
            &[(&aggregate, facts(&[("total", future.clone())]))],
            "requires aggregate result role",
        );
    }
    check(
        &[(&aggregate, aggregate_schema.clone())],
        &[],
        "requires matching fact",
    );
    check(
        &[(&grouped, aggregate_schema)],
        &[(&grouped, facts(&[("total", future)]))],
        "grouped mismatch",
    );
}

#[test]
fn existing_project_row_field_paths_remain_ordinary() {
    let p = project("ordinary", ORDINARY);
    assert!(p.ok());
    assert!(p.result.diagnostics.is_empty());
    let model = p.model();
    for schema in model.source_row_schemas.values() {
        assert!(
            schema
                .fields
                .values()
                .all(|f| f.result_role == ProjectRowResultRole::OrdinaryRowValue)
        );
    }
    for name in ["projected", "downstream"] {
        assert!(
            model.relation_row_schemas[&p.relation(name)]
                .fields
                .values()
                .all(|f| f.result_role == ProjectRowResultRole::OrdinaryRowValue)
        );
    }
    assert!(model.relation_aggregate_result_facts.is_empty());
}

#[test]
fn both_production_model_paths_keep_empty_facts_default() {
    let normal = project("normal", ORDINARY);
    assert!(normal.model().relation_aggregate_result_facts.is_empty());
    let duplicate = project(
        "duplicate",
        "query duplicate:\n    from users\n    select:\n        id\n\
         query duplicate:\n    from users\n    select:\n        id\n",
    );
    assert!(!duplicate.result.diagnostics.is_empty());
    assert!(duplicate.model().relation_aggregate_result_facts.is_empty());
}

#[test]
fn aggregate_and_grouped_relations_are_concrete_with_persisted_facts() {
    let p = project("aggregate", AGGREGATE);
    assert!(p.ok());
    assert!(p.result.diagnostics.is_empty());
    let model = p.model();
    let (aggregate, grouped) = (p.relation("aggregate"), p.relation("grouped"));
    assert_eq!(
        model
            .relation_aggregate_result_facts
            .keys()
            .collect::<Vec<_>>(),
        [&aggregate, &grouped]
    );
    let keys = |d: &TableDefOrQueryDef| {
        model.relation_aggregate_result_facts[d]
            .keys()
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(&aggregate), ["total", "maximum"]);
    assert_eq!(keys(&grouped), ["total"]);
    let fields = |d: &TableDefOrQueryDef| {
        model.relation_row_schemas[d]
            .fields
            .keys()
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(fields(&aggregate), ["total", "maximum"]);
    assert_eq!(fields(&grouped), ["email", "total"]);
    for definition in [&aggregate, &grouped] {
        let state = &model.relation_row_schema_states[definition];
        assert_eq!(state.status, ProjectRelationRowSchemaStatus::Concrete);
        assert_eq!(
            state.reason,
            ProjectRelationRowSchemaReason::DirectSourceConcrete
        );
        let schema = state.schema.as_ref().expect("a schema");
        assert!(Arc::ptr_eq(schema, &model.relation_row_schemas[definition]));
        let persisted = &model.relation_aggregate_result_facts[definition];
        assert!(
            schema
                .fields
                .iter()
                .filter(|(name, _)| persisted.contains_key(*name))
                .all(|(_, f)| f.result_role == ProjectRowResultRole::AggregateResult)
        );
    }
}

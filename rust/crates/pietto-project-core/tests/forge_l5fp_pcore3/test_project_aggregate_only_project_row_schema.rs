//! `tests/test_project_aggregate_only_project_row_schema.py`: aggregate-only (no GROUP BY) schema
//! facts of a schema-1 project (not normalized, as the Python file's `_project_semantic_result`).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Expr, SelectItem};
use pietto_project_core::_project::aggregate_grouped_dependency_lineage::build_project_aggregate_grouped_dependency_lineage_readiness;
use pietto_project_core::_project::aggregate_grouped_schema::{
    ProjectAggregateSchemaFacts, ProjectAggregateSelectedResult,
    build_project_aggregate_schema_facts,
};
use pietto_project_core::_project::model::{
    ProjectAggregateLeafFact, ProjectAggregateResultFact, ProjectAnyAggregateResultFact,
    ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability as N,
    ProjectRowFieldProvenance, ProjectRowFieldProvenanceKind as P, ProjectRowResultRole as R,
    ProjectRowSchema,
};
use pietto_project_core::py::{
    ProjectAggregateResultFactOrProjectAggregateLeafFact as AnalysisFact,
    ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts as Candidate, TableDefOrQueryDef,
};
use pietto_semantic::semantic::aggregates::{
    aggregate_composition_leaves, is_semantic_aggregate_call,
};
use pietto_semantic::semantic::model::{EffectiveNullability, ValueType};

use super::common::{Inputs, built, fallback, select_items, with_select_items};

const USERS: &str = "enum Status:\n    active\n    paused\nshape User:\n    active: Bool\n    amount: Int\n    tax: Int | None\n    score: Float\n    weight: Float | None\n    price: Decimal(12, 2)\n    status: Text\n    order_date: Date | None\n    created_at: Timestamp\n    raw: Bytes\n    payload: Json\n    customer_id: UUID\n    anything: Any | None\n    enum_status: Status\nsource users: User = postgres.table(\"users\")\n";

/// `_aggregate_inputs(tmp_path, relations)`.
fn inputs(name: &str, relations: &str) -> Inputs {
    Inputs::new(
        built(name, &format!("{USERS}{relations}"), false),
        "aggregate",
    )
}

fn facts_of(
    i: &mut Inputs,
    definition: &TableDefOrQueryDef,
    schema: &Arc<ProjectRowSchema>,
) -> Option<Arc<ProjectAggregateSchemaFacts>> {
    build_project_aggregate_schema_facts(&mut i.b.ast, definition, schema, &i.upstream, &fallback())
}

fn field_with(
    field: &ProjectRowField,
    change: impl FnOnce(&mut ProjectRowField),
) -> Arc<ProjectRowField> {
    let mut forged = field.clone();
    change(&mut forged);
    Arc::new(forged)
}

fn direct(fact: &ProjectAnyAggregateResultFact) -> Arc<ProjectAggregateResultFact> {
    match fact {
        ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) => Arc::clone(fact),
        other => panic!("not a direct fact: {other:?}"),
    }
}

/// tests/test_project_aggregate_only_project_row_schema.py::test_aggregate_carriers_are_exact_frozen_slots_defensive_and_fail_closed
///
/// type-enforced: field lists, slots, frozen assignment, the defensive read-only
/// `selected_results` (an owned `IndexMap`), `object()` as a field or a fact
/// (`Arc<ProjectRowField>`, `ProjectAnyAggregateResultFact`), a list as the mapping, a `str` key
/// and `object()` as a value (`IndexMap<Id<SelectItem>, Arc<ProjectAggregateSelectedResult>>`).
#[test]
fn test_aggregate_carriers_are_exact_frozen_slots_defensive_and_fail_closed() {
    let mut i = inputs(
        "ag_carriers",
        "query aggregate:\n    from users\n    select:\n        total = sum(amount)\n",
    );
    let (definition, schema) = (i.definition.clone(), Arc::clone(&i.input_schema));
    let facts = facts_of(&mut i, &definition, &schema).expect("facts");
    let (&item, selected) = facts.selected_results.first().expect("a result");
    let Expr::CallExpr(call) = i.b.ast.get(item).expression else {
        panic!("a call")
    };
    let copied = ProjectAggregateSchemaFacts {
        selected_results: facts.selected_results.clone(),
    };
    copied.__post_init__(&i.b.ast).expect("copied");
    assert_eq!(
        copied.selected_results.keys().copied().collect::<Vec<_>>(),
        [item]
    );
    let field = &selected.field;
    let provenance = field.provenance.clone().expect("a provenance");
    let amount_def = i.input_schema.fields["amount"].field_def;
    let malformed = [
        field_with(field, |f| f.result_role = R::OrdinaryRowValue),
        field_with(field, |f| f.field_def = amount_def),
        field_with(field, |f| f.provenance = None),
        field_with(field, |f| {
            f.provenance = Some(Arc::new(ProjectRowFieldProvenance {
                kind: P::DirectProjection,
                ..(*provenance).clone()
            }))
        }),
        field_with(field, |f| f.name = "other".to_owned()),
        field_with(field, |f| {
            f.resolved_type = Arc::new(ProjectResolvedType {
                name: "<unknown>".to_owned(),
                kind: ProjectResolvedTypeKind::Unknown,
                symbol: None,
                nested: None,
                digits: Default::default(),
            })
        }),
        field_with(field, |f| f.nullability = N::Unknown),
    ];
    for forged in malformed {
        let result = ProjectAggregateSelectedResult {
            field: forged,
            fact: selected.fact.clone(),
        };
        assert_py_err!(result.__post_init__(), ValueError);
    }
    let carrier = |item, result: Arc<ProjectAggregateSelectedResult>| ProjectAggregateSchemaFacts {
        selected_results: IndexMap::from([(item, result)]),
    };
    let empty = ProjectAggregateSchemaFacts {
        selected_results: IndexMap::new(),
    };
    assert_py_err!(empty.__post_init__(&i.b.ast), ValueError);
    let ast = &mut i.b.ast;
    let mut aliased: SelectItem = ast.get(item).clone();
    aliased.alias = Some("other".to_owned());
    let aliased = ast.push(aliased);
    assert_py_err!(
        carrier(aliased, Arc::clone(selected)).__post_init__(ast),
        ValueError
    );
    let mut argument: SelectItem = ast.get(item).clone();
    argument.expression = ast.get(call).arguments[0];
    let argument = ast.push(argument);
    assert_py_err!(
        carrier(argument, Arc::clone(selected)).__post_init__(ast),
        ValueError
    );
    let fact = direct(&selected.fact);
    let incoherent = [
        ProjectAggregateResultFact {
            function: "count".to_owned(),
            ..(*fact).clone()
        },
        ProjectAggregateResultFact {
            grouped: true,
            ..(*fact).clone()
        },
        ProjectAggregateResultFact {
            argument_count: 0,
            ..(*fact).clone()
        },
        ProjectAggregateResultFact {
            location: Arc::new(pietto_diag::errors::SourceLocation {
                column: fact.location.column + 1,
                ..(*fact.location).clone()
            }),
            ..(*fact).clone()
        },
    ];
    for forged in incoherent {
        let result = Arc::new(ProjectAggregateSelectedResult {
            fact: ProjectAnyAggregateResultFact::ProjectAggregateResultFact(Arc::new(forged)),
            ..(**selected).clone()
        });
        assert_py_err!(carrier(item, result).__post_init__(ast), ValueError);
    }
}

/// tests/test_project_aggregate_only_project_row_schema.py::test_unknown_missing_and_empty_inputs_have_no_partial_candidate
#[test]
fn test_unknown_missing_and_empty_inputs_have_no_partial_candidate() {
    let mut i = inputs(
        "ag_unknown",
        "query aggregate:\n    from users\n    select:\n        result = sum(amount)\n",
    );
    let definition = i.definition.clone();
    let mut missing = i.input_schema.fields.clone();
    missing.shift_remove("amount");
    let mut unknown = i.input_schema.fields.clone();
    unknown["amount"] = field_with(&unknown["amount"], |f| {
        f.resolved_type = Arc::new(ProjectResolvedType {
            name: "<unknown>".to_owned(),
            kind: ProjectResolvedTypeKind::Unknown,
            symbol: None,
            nested: None,
            digits: Default::default(),
        });
        f.nullability = N::Unknown;
    });
    for (fields, is_unknown) in [
        (IndexMap::new(), true),
        (IndexMap::new(), false),
        (missing, false),
        (unknown, false),
    ] {
        let schema = Arc::new(ProjectRowSchema { fields, is_unknown });
        assert!(facts_of(&mut i, &definition, &schema).is_none());
    }
    let schema = Arc::clone(&i.input_schema);
    let no_select = with_select_items(&mut i.b.ast, &definition, vec![]);
    assert!(facts_of(&mut i, &no_select, &schema).is_none());
    // The `count()` item of another project, grafted into this relation (one arena).
    let count = crate::forge::Project::new(
        "ag_unknown_count",
        &[
            ("pietto.toml", super::common::SCHEMA_V1_MODELS),
            (
                "models.pietto",
                &format!(
                    "{USERS}query count_only:\n    from users\n    select:\n        result = count()\n"
                ),
            ),
        ],
    );
    let parsed = count.parse_into(&mut i.b.ast);
    let count_only = crate::forge::derived_definition(&i.b.ast, &parsed, "count_only");
    let count_item = select_items(&i.b.ast, &count_only)[0];
    let count_definition = with_select_items(&mut i.b.ast, &definition, vec![count_item]);
    let unknown = Arc::new(ProjectRowSchema {
        fields: IndexMap::new(),
        is_unknown: true,
    });
    assert!(facts_of(&mut i, &count_definition, &unknown).is_none());
}

/// tests/test_project_aggregate_only_project_row_schema.py::test_composition_retains_every_aggregate_occurrence
#[test]
fn test_composition_retains_every_aggregate_occurrence() {
    let cases: [(&str, N, &[&str]); 3] = [
        ("coalesce(sum(amount), 0)", N::NonNull, &["sum"]),
        ("sum(amount) + sum(amount)", N::NonNull, &["sum", "sum"]),
        (
            "sum(amount) * 100 / count()",
            N::Nullable,
            &["sum", "count"],
        ),
    ];
    for (n, (expression, nullable, functions)) in cases.into_iter().enumerate() {
        let mut i = inputs(
            &format!("ag_composition_{n}"),
            &format!(
                "query aggregate:\n    from users\n    select:\n        total = {expression}\n"
            ),
        );
        let definition = i.definition.clone();
        let readiness = build_project_aggregate_grouped_dependency_lineage_readiness(
            &mut i.b.ast,
            &definition,
            &i.input_schema,
            &i.upstream,
            None,
            &fallback(),
            None,
        );
        let finalization = &readiness.clause_readiness.finalization;
        let Some(Candidate::ProjectAggregateSchemaFacts(candidate)) = &finalization.candidate
        else {
            panic!("aggregate facts")
        };
        let selected = candidate
            .selected_results
            .values()
            .next()
            .expect("a result");
        let ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(fact) =
            &selected.fact
        else {
            panic!("a composition fact")
        };
        assert!(
            finalization
                .analyses
                .iter()
                .all(|analysis| Arc::ptr_eq(&analysis.field, &selected.field))
        );
        let calls: Vec<_> = finalization
            .analyses
            .iter()
            .map(|analysis| analysis.call(&i.b.ast))
            .collect();
        assert_eq!(
            calls,
            fact.leaves.iter().map(|leaf| leaf.call).collect::<Vec<_>>()
        );
        for analysis in &finalization.analyses {
            if analysis.argument_value_types.is_empty() {
                continue;
            }
            let AnalysisFact::ProjectAggregateLeafFact(original) = &analysis.fact else {
                panic!("a leaf fact")
            };
            let mut types = original.argument_value_types.clone();
            let (_, first) = types.first_mut().expect("an argument");
            *first = Arc::new(ValueType {
                nullability: EffectiveNullability::Unknown,
                ..(**first).clone()
            });
            let forged =
                AnalysisFact::ProjectAggregateLeafFact(Arc::new(ProjectAggregateLeafFact {
                    argument_value_types: types,
                    ..(**original).clone()
                }));
            let ast = &i.b.ast;
            assert_py_err!(
                replace!(&**analysis => ast; fact = forged),
                ValueError,
                "exact retained argument"
            );
        }
        let graph = &readiness.dependency_graph;
        assert_eq!(graph.edges.len(), functions.len());
        let mut dropped = (**graph).clone();
        dropped.edges.pop();
        let ast = &mut i.b.ast;
        assert_py_err!(
            replace!(&*readiness => ast; dependency_graph = Arc::new(dropped)),
            ValueError
        );
        assert_eq!(
            fact.expression,
            i.b.ast
                .get(select_items(&i.b.ast, &definition)[0])
                .expression
        );
        assert_eq!(selected.field.nullability, nullable);
        assert_eq!(
            fact.leaves
                .iter()
                .map(|leaf| leaf.function.as_str())
                .collect::<Vec<_>>(),
            functions
        );
        let parts = aggregate_composition_leaves(&i.b.ast, fact.expression).expect("leaves");
        let calls: Vec<_> = (parts.into_iter())
            .filter(|part| is_semantic_aggregate_call(&i.b.ast, *part))
            .collect();
        assert_eq!(calls.len(), fact.leaves.len());
        assert!(
            fact.leaves
                .iter()
                .zip(&calls)
                .all(|(leaf, call)| Expr::CallExpr(leaf.call) == *call)
        );
        let distinct: std::collections::BTreeSet<_> =
            fact.leaves.iter().map(|leaf| leaf.call).collect();
        assert_eq!(distinct.len(), fact.leaves.len());
        assert_eq!(
            i.b.model().relation_row_schemas[&definition].fields["total"].nullability,
            nullable
        );
    }
}

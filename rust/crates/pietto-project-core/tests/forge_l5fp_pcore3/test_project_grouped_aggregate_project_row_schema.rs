//! `tests/test_project_grouped_aggregate_project_row_schema.py`: grouped schema facts (keys plus
//! aggregate results) of a normalized schema-1 project (`_normalized_parse_result`, the census's
//! forge: `common::built(.., true)`).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{DottedNameExpr, Expr, SelectItem};
use pietto_project_core::_project::aggregate_grouped_schema::{
    ProjectAnyGroupKeyFact, ProjectGroupedSchemaFacts, ProjectGroupedSelectedResult,
    build_project_aggregate_schema_facts, build_project_grouped_schema_facts,
};
use pietto_project_core::_project::model::{
    ProjectAggregateResultFact, ProjectAnyAggregateResultFact,
    ProjectRelationRowSchemaReason as Reason, ProjectRelationRowSchemaStatus, ProjectResolvedType,
    ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability as N,
    ProjectRowFieldProvenance, ProjectRowFieldProvenanceKind as P, ProjectRowResultRole as R,
    ProjectRowSchema,
};
use pietto_project_core::py::{NameExprOrDottedNameExpr, TableDefOrQueryDef};

use super::common::{
    DOCUMENT_KEYS, Inputs, built, fallback, function_source, group_by, json_document, location,
    select_items, with_select_items,
};
use crate::forge::py_panic;

const USERS: &str = "shape User:\n    active: Bool\n    amount: Int\n    tax: Int | None\n    score: Float\n    weight: Float | None\n    price: Decimal(12, 2)\n    status: Text\n    region: Text | None\n    created_at: Timestamp\n    customer_id: UUID\nsource users: User = postgres.table(\"users\")\n";
const SOURCE: &str = include_str!("../../src/_project/aggregate_grouped_schema.rs");

/// `_grouped_inputs(tmp_path, relations)`.
fn inputs(name: &str, relations: &str) -> Inputs {
    Inputs::new(built(name, &format!("{USERS}{relations}"), true), "grouped")
}

fn grouped(
    i: &mut Inputs,
    definition: &TableDefOrQueryDef,
    schema: &Arc<ProjectRowSchema>,
) -> Option<Arc<ProjectGroupedSchemaFacts>> {
    build_project_grouped_schema_facts(&mut i.b.ast, definition, schema, &i.upstream, &fallback())
}

/// `_build_facts(definition, input_schema, upstream_symbol)` (asserted not `None`).
fn build_facts(i: &mut Inputs) -> Arc<ProjectGroupedSchemaFacts> {
    let (definition, schema) = (i.definition.clone(), Arc::clone(&i.input_schema));
    grouped(i, &definition, &schema).expect("grouped facts")
}

fn result_fact(result: &ProjectGroupedSelectedResult) -> Arc<ProjectAggregateResultFact> {
    match result.aggregate_fact.as_ref().expect("an aggregate fact") {
        ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) => Arc::clone(fact),
        other => panic!("not a direct fact: {other:?}"),
    }
}

fn names(facts: &ProjectGroupedSchemaFacts) -> Vec<String> {
    (facts.selected_results.values())
        .map(|result| result.field.name.clone())
        .collect()
}

fn identities(facts: &ProjectGroupedSchemaFacts) -> Vec<String> {
    facts
        .group_keys
        .iter()
        .map(|key| key.field_identity())
        .collect()
}

fn unknown_type() -> Arc<ProjectResolvedType> {
    Arc::new(ProjectResolvedType {
        name: "<unknown>".to_owned(),
        kind: ProjectResolvedTypeKind::Unknown,
        symbol: None,
        nested: None,
        digits: Default::default(),
    })
}

fn builtin(name: &str) -> Arc<ProjectResolvedType> {
    Arc::new(ProjectResolvedType {
        name: name.to_owned(),
        kind: ProjectResolvedTypeKind::Builtin,
        symbol: None,
        nested: None,
        digits: Default::default(),
    })
}

/// `replace(field, ...)` without validation (a `ProjectRowField` has none).
fn field_with(
    field: &ProjectRowField,
    change: impl FnOnce(&mut ProjectRowField),
) -> Arc<ProjectRowField> {
    let mut forged = field.clone();
    change(&mut forged);
    Arc::new(forged)
}

fn provenance_kind(field: &ProjectRowField, kind: P) -> Option<Arc<ProjectRowFieldProvenance>> {
    let provenance = field.provenance.as_ref().expect("a provenance");
    Some(Arc::new(ProjectRowFieldProvenance {
        kind,
        ..(**provenance).clone()
    }))
}

/// tests/test_project_grouped_aggregate_project_row_schema.py::test_grouped_carriers_are_exact_frozen_slots_defensive_and_fail_closed
///
/// type-enforced: field lists, slots, frozen assignment and the read-only `selected_results`
/// (Rust struct fields and an owned `IndexMap`); `object()` as a field, a fact, a group key or a
/// selected result, a list of keys (`group_keys: Vec<ProjectAnyGroupKeyFact>`), a list as the
/// mapping and a `str` key (`IndexMap<Id<SelectItem>, Arc<ProjectGroupedSelectedResult>>`).
#[test]
fn test_grouped_carriers_are_exact_frozen_slots_defensive_and_fail_closed() {
    let mut i = inputs(
        "gr_carriers",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\n",
    );
    let facts = build_facts(&mut i);
    let [key_item, aggregate_item] = facts.selected_results.keys().copied().collect::<Vec<_>>()[..]
    else {
        panic!("two selected results")
    };
    let key_result = Arc::clone(&facts.selected_results[&key_item]);
    let aggregate_result = Arc::clone(&facts.selected_results[&aggregate_item]);
    let aggregate_fact = aggregate_result.aggregate_fact.clone().expect("a fact");
    let Expr::NameExpr(key_name) = i.b.ast.get(key_item).expression else {
        panic!("a bare key")
    };
    assert!(matches!(
        i.b.ast.get(aggregate_item).expression,
        Expr::CallExpr(_)
    ));
    let copied = ProjectGroupedSchemaFacts {
        group_keys: facts.group_keys.clone(),
        selected_results: facts.selected_results.clone(),
        selected_key_identities: IndexMap::new(),
    };
    copied.__post_init__(&i.b.ast).expect("copied");
    assert_eq!(
        copied.selected_results.keys().copied().collect::<Vec<_>>(),
        [key_item, aggregate_item]
    );
    let (kf, af) = (&key_result.field, &aggregate_result.field);
    let status_def = i.input_schema.fields["status"].field_def;
    let grouped_off = match &aggregate_fact {
        ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) => {
            ProjectAnyAggregateResultFact::ProjectAggregateResultFact(Arc::new(
                ProjectAggregateResultFact {
                    grouped: false,
                    ..(**fact).clone()
                },
            ))
        }
        other => panic!("{other:?}"),
    };
    let malformed: Vec<(Arc<ProjectRowField>, Option<ProjectAnyAggregateResultFact>)> = vec![
        (
            field_with(kf, |f| f.result_role = R::OrdinaryRowValue),
            None,
        ),
        (Arc::clone(kf), Some(aggregate_fact.clone())),
        (field_with(kf, |f| f.provenance = None), None),
        (
            field_with(kf, |f| f.provenance = provenance_kind(kf, P::Aggregate)),
            None,
        ),
        (field_with(kf, |f| f.resolved_type = unknown_type()), None),
        (Arc::clone(af), None),
        (
            field_with(af, |f| f.field_def = status_def),
            Some(aggregate_fact.clone()),
        ),
        (
            field_with(af, |f| f.provenance = None),
            Some(aggregate_fact.clone()),
        ),
        (
            field_with(af, |f| {
                f.provenance = provenance_kind(af, P::DirectProjection)
            }),
            Some(aggregate_fact.clone()),
        ),
        (
            field_with(af, |f| f.name = "other".to_owned()),
            Some(aggregate_fact.clone()),
        ),
        (
            field_with(af, |f| f.resolved_type = unknown_type()),
            Some(aggregate_fact.clone()),
        ),
        (
            field_with(af, |f| f.nullability = N::Unknown),
            Some(aggregate_fact.clone()),
        ),
        (Arc::clone(af), Some(grouped_off)),
    ];
    for (field, aggregate_fact) in malformed {
        let result = ProjectGroupedSelectedResult {
            field,
            aggregate_fact,
        };
        assert_py_err!(result.__post_init__(), ValueError);
    }
    let carrier = |keys: Vec<ProjectAnyGroupKeyFact>,
                   results: Vec<(_, Arc<ProjectGroupedSelectedResult>)>,
                   identities: Vec<(_, &str)>| ProjectGroupedSchemaFacts {
        group_keys: keys,
        selected_results: results.into_iter().collect(),
        selected_key_identities: (identities.into_iter())
            .map(|(item, key)| (item, key.to_owned()))
            .collect(),
    };
    let both = || {
        vec![
            (key_item, Arc::clone(&key_result)),
            (aggregate_item, Arc::clone(&aggregate_result)),
        ]
    };
    let keys = facts.group_keys.clone();
    let ast = &mut i.b.ast;
    assert_py_err!(
        carrier(vec![], both(), vec![]).__post_init__(ast),
        ValueError,
        "non-empty tuple"
    );
    assert_py_err!(
        carrier(vec![keys[0].clone(), keys[0].clone()], both(), vec![]).__post_init__(ast),
        ValueError,
        "unique"
    );
    assert_py_err!(
        carrier(keys.clone(), vec![], vec![]).__post_init__(ast),
        ValueError,
        "non-empty selected"
    );
    assert_py_err!(
        carrier(
            keys.clone(),
            vec![(key_item, Arc::clone(&key_result))],
            vec![]
        )
        .__post_init__(ast),
        ValueError,
        "aggregate result"
    );
    let push_item = |ast: &mut pietto_ast::ast_nodes::Ast,
                     item: pietto_ast::ast_nodes::Id<SelectItem>,
                     change: &dyn Fn(&mut SelectItem)| {
        let mut node: SelectItem = ast.get(item).clone();
        change(&mut node);
        ast.push(node)
    };
    let aliased = push_item(ast, key_item, &|node| node.alias = Some("other".to_owned()));
    assert_py_err!(
        carrier(
            keys.clone(),
            vec![
                (aliased, Arc::clone(&key_result)),
                (aggregate_item, Arc::clone(&aggregate_result))
            ],
            vec![]
        )
        .__post_init__(ast),
        ValueError,
        "output identity"
    );
    let retyped = Arc::new(ProjectGroupedSelectedResult {
        field: field_with(kf, |f| f.resolved_type = builtin("Int")),
        aggregate_fact: None,
    });
    assert_py_err!(
        carrier(
            keys.clone(),
            vec![
                (key_item, retyped),
                (aggregate_item, Arc::clone(&aggregate_result))
            ],
            vec![]
        )
        .__post_init__(ast),
        ValueError,
        "input field mismatch"
    );
    let dotted = ast.push(DottedNameExpr {
        span: ast.get(key_name).span.clone(),
        parts: vec!["users".to_owned(), "region".to_owned()],
    });
    let dotted_item = push_item(ast, key_item, &|node| {
        node.expression = Expr::DottedNameExpr(dotted)
    });
    assert_py_err!(
        carrier(
            keys.clone(),
            vec![
                (dotted_item, Arc::clone(&key_result)),
                (aggregate_item, Arc::clone(&aggregate_result))
            ],
            vec![]
        )
        .__post_init__(ast),
        ValueError,
        "resolved group-key identity"
    );
    // A bare name that no key has stands for a `let` name of a key's field only by the identity
    // of the key that the builder recorded for it ...
    let mut region_name = ast.get(key_name).clone();
    region_name.name = "region".to_owned();
    let region_name = ast.push(region_name);
    let renamed = push_item(ast, key_item, &|node| {
        node.expression = Expr::NameExpr(region_name)
    });
    let renamed_pair = || {
        vec![
            (renamed, Arc::clone(&key_result)),
            (aggregate_item, Arc::clone(&aggregate_result)),
        ]
    };
    for (identities, message) in [
        (vec![], "resolved group-key identity"),
        (vec![(renamed, "region")], "selected name and its key"),
        (vec![(renamed, "status")], "output identity"),
    ] {
        assert_py_err!(
            carrier(keys.clone(), renamed_pair(), identities).__post_init__(ast),
            ValueError,
            message
        );
    }
    // ... and still carries the field of that key.
    let region = Arc::clone(&i.input_schema.fields["region"]);
    let region_result = Arc::new(ProjectGroupedSelectedResult {
        field: field_with(kf, |f| {
            f.name = "region".to_owned();
            f.resolved_type = Arc::clone(&region.resolved_type);
            f.nullability = region.nullability;
            f.field_def = region.field_def;
        }),
        aggregate_fact: None,
    });
    assert_py_err!(
        carrier(
            keys.clone(),
            vec![
                (renamed, region_result),
                (aggregate_item, Arc::clone(&aggregate_result))
            ],
            vec![(renamed, "status")]
        )
        .__post_init__(ast),
        ValueError,
        "input field mismatch"
    );
    let key_expression = ast.get(key_item).expression;
    let not_a_call = push_item(ast, aggregate_item, &|node| {
        node.expression = key_expression
    });
    assert_py_err!(
        carrier(
            keys.clone(),
            vec![
                (key_item, Arc::clone(&key_result)),
                (not_a_call, Arc::clone(&aggregate_result))
            ],
            vec![]
        )
        .__post_init__(ast),
        ValueError,
        "direct aggregate call"
    );
    let fact = result_fact(&aggregate_result);
    let incoherent = [
        ProjectAggregateResultFact {
            function: "sum".to_owned(),
            ..(*fact).clone()
        },
        ProjectAggregateResultFact {
            argument_count: 1,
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
        let result = Arc::new(ProjectGroupedSelectedResult {
            aggregate_fact: Some(ProjectAnyAggregateResultFact::ProjectAggregateResultFact(
                Arc::new(forged),
            )),
            ..(*aggregate_result).clone()
        });
        assert_py_err!(
            carrier(
                keys.clone(),
                vec![
                    (key_item, Arc::clone(&key_result)),
                    (aggregate_item, result)
                ],
                vec![]
            )
            .__post_init__(ast),
            ValueError
        );
    }
}

/// tests/test_project_grouped_aggregate_project_row_schema.py::test_table_and_query_share_one_key_one_aggregate_candidate_shape
#[test]
fn test_table_and_query_share_one_key_one_aggregate_candidate_shape() {
    for relation_kind in ["table", "query"] {
        let mut i = inputs(
            &format!("gr_shape_{relation_kind}"),
            &format!(
                "{relation_kind} grouped:\n    from users\n    group by:\n        status\n    select:\n        label = users.status\n        total = count()\n"
            ),
        );
        let facts = build_facts(&mut i);
        let items: Vec<_> = facts.selected_results.keys().copied().collect();
        assert_eq!(items, select_items(&i.b.ast, &i.definition));
        let (key_result, aggregate_result) = (
            &facts.selected_results[&items[0]],
            &facts.selected_results[&items[1]],
        );
        assert_eq!(identities(&facts), ["status"]);
        let input_key_field = &i.input_schema.fields["status"];
        let kf = &key_result.field;
        assert_eq!(kf.name, "label");
        assert_eq!(kf.resolved_type, input_key_field.resolved_type);
        assert_eq!(kf.nullability, input_key_field.nullability);
        assert_eq!(kf.field_def, input_key_field.field_def);
        assert_eq!(kf.result_role, R::GroupKey);
        assert!(key_result.aggregate_fact.is_none());
        let expression = |n: usize| i.b.ast.get(items[n]).expression;
        assert_eq!(
            kf.provenance.as_deref(),
            Some(&ProjectRowFieldProvenance {
                kind: P::DirectProjection,
                symbol: Some(Arc::clone(&i.upstream)),
                location: Some(location(&i.b.ast, expression(0))),
                untyped_null: false,
            })
        );
        let af = &aggregate_result.field;
        assert_eq!(af.name, "total");
        assert_eq!(af.resolved_type, builtin("Int"));
        assert_eq!(af.nullability, N::NonNull);
        assert_eq!(af.field_def, None);
        assert_eq!(af.result_role, R::AggregateResult);
        assert_eq!(
            af.provenance.as_deref(),
            Some(&ProjectRowFieldProvenance {
                kind: P::Aggregate,
                symbol: Some(Arc::clone(&i.upstream)),
                location: Some(location(&i.b.ast, expression(1))),
                untyped_null: false,
            })
        );
        let fact = result_fact(aggregate_result);
        assert_eq!(fact.function, "count");
        assert!(fact.grouped);
        assert_eq!(fact.argument_count, 0);
        assert_eq!(fact.location, location(&i.b.ast, expression(1)));
    }
}

/// tests/test_project_grouped_aggregate_project_row_schema.py::test_group_key_unknown_nullability_is_retained_for_slice7_availability
#[test]
fn test_group_key_unknown_nullability_is_retained_for_slice7_availability() {
    let mut i = inputs(
        "gr_unknown_key",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\n",
    );
    let mut fields = i.input_schema.fields.clone();
    fields["status"] = field_with(&fields["status"], |f| f.nullability = N::Unknown);
    let schema = Arc::new(ProjectRowSchema {
        fields,
        is_unknown: false,
    });
    let definition = i.definition.clone();
    let facts = grouped(&mut i, &definition, &schema).expect("facts");
    let key_result = facts.selected_results.values().next().expect("a result");
    assert_eq!(key_result.field.nullability, N::Unknown);
    assert!(key_result.aggregate_fact.is_none());
}

/// tests/test_project_grouped_aggregate_project_row_schema.py::test_multiple_keys_and_direct_aggregates_preserve_exact_select_order
#[test]
fn test_multiple_keys_and_direct_aggregates_preserve_exact_select_order() {
    let mut i = inputs(
        "gr_order",
        "query grouped:\n    from users\n    group by:\n        status\n        users.region\n    select:\n        first_key = status\n        total = count()\n        counted = count(users.amount)\n        distinct_status = count_distinct(status)\n        summed = sum(amount)\n        averaged = avg(amount)\n        earliest = min(created_at)\n        latest = max(users.created_at)\n        users.region\n",
    );
    let facts = build_facts(&mut i);
    let items: Vec<_> = facts.selected_results.keys().copied().collect();
    let selected: Vec<_> = facts.selected_results.values().cloned().collect();
    assert_eq!(items, select_items(&i.b.ast, &i.definition));
    let aliases: Vec<_> = items
        .iter()
        .map(|item| i.b.ast.get(*item).alias.clone())
        .collect();
    let expected = [
        "first_key",
        "total",
        "counted",
        "distinct_status",
        "summed",
        "averaged",
        "earliest",
        "latest",
    ];
    let mut expected_aliases: Vec<_> = expected
        .iter()
        .map(|alias| Some((*alias).to_owned()))
        .collect();
    expected_aliases.push(None);
    assert_eq!(aliases, expected_aliases);
    assert_eq!(identities(&facts), ["status", "region"]);
    let mut expected_names = expected.to_vec();
    expected_names.push("region");
    assert_eq!(names(&facts), expected_names);
    let roles: Vec<_> = selected
        .iter()
        .map(|result| result.field.result_role)
        .collect();
    let mut expected_roles = vec![R::GroupKey];
    expected_roles.extend([R::AggregateResult; 7]);
    expected_roles.push(R::GroupKey);
    assert_eq!(roles, expected_roles);
    let aggregates: Vec<_> = (selected.iter())
        .filter(|result| result.aggregate_fact.is_some())
        .collect();
    let functions: Vec<_> = (aggregates.iter())
        .map(|result| result_fact(result).function.clone())
        .collect();
    assert_eq!(
        functions,
        [
            "count",
            "count",
            "count_distinct",
            "sum",
            "avg",
            "min",
            "max"
        ]
    );
    let types: Vec<_> = (aggregates.iter())
        .map(|result| result.field.resolved_type.name.clone())
        .collect();
    assert_eq!(
        types,
        [
            "Int",
            "Int",
            "Int",
            "Int",
            "Float",
            "Timestamp",
            "Timestamp"
        ]
    );
    let nullabilities: Vec<_> = aggregates
        .iter()
        .map(|result| result.field.nullability)
        .collect();
    assert_eq!(
        nullabilities,
        [
            N::NonNull,
            N::NonNull,
            N::NonNull,
            N::NonNull,
            N::Nullable,
            N::Nullable,
            N::Nullable
        ]
    );
    for (item, result) in &facts.selected_results {
        let provenance = result.field.provenance.as_ref().expect("a provenance");
        if result.aggregate_fact.is_none() {
            assert!(result.field.field_def.is_some());
            assert_eq!(provenance.kind, P::DirectProjection);
        } else {
            let fact = result_fact(result);
            assert!(fact.grouped);
            assert_eq!(
                fact.location,
                location(&i.b.ast, i.b.ast.get(*item).expression)
            );
            assert!(result.field.field_def.is_none());
            assert_eq!(provenance.kind, P::Aggregate);
            assert!(Arc::ptr_eq(
                provenance.symbol.as_ref().expect("a symbol"),
                &i.upstream
            ));
        }
    }
}

/// tests/test_project_grouped_aggregate_project_row_schema.py::test_unselected_group_keys_are_retained_with_zero_selected_key_outputs
#[test]
fn test_unselected_group_keys_are_retained_with_zero_selected_key_outputs() {
    let mut i = inputs(
        "gr_unselected",
        "table grouped:\n    from users\n    group by:\n        status\n        region\n    select:\n        total = count()\n        summed = sum(amount)\n",
    );
    let facts = build_facts(&mut i);
    assert_eq!(identities(&facts), ["status", "region"]);
    assert_eq!(
        facts.selected_results.keys().copied().collect::<Vec<_>>(),
        select_items(&i.b.ast, &i.definition)
    );
    assert_eq!(names(&facts), ["total", "summed"]);
    assert!(
        facts
            .selected_results
            .values()
            .all(|result| result.aggregate_fact.is_some())
    );
}

/// tests/test_project_grouped_aggregate_project_row_schema.py::test_direct_and_chained_group_key_lets_compose_with_direct_aggregates
#[test]
fn test_direct_and_chained_group_key_lets_compose_with_direct_aggregates() {
    let mut i = inputs(
        "gr_chained",
        "query grouped:\n    from users\n    let key = status\n    let region_key = users.region\n    let bucket = region_key\n    group by:\n        key\n        bucket\n    select:\n        status\n        renamed = users.region\n        total = count()\n",
    );
    let facts = build_facts(&mut i);
    assert_eq!(identities(&facts), ["status", "region"]);
    let [
        ProjectAnyGroupKeyFact::ProjectGroupKeyFact(first),
        ProjectAnyGroupKeyFact::ProjectGroupKeyFact(second),
    ] = &facts.group_keys[..]
    else {
        panic!("two field keys")
    };
    let NameExprOrDottedNameExpr::NameExpr(first) = first.effective_expression else {
        panic!("a name")
    };
    assert_eq!(i.b.ast.get(first).name, "status");
    let NameExprOrDottedNameExpr::DottedNameExpr(second) = second.effective_expression else {
        panic!("a dotted name")
    };
    assert_eq!(i.b.ast.get(second).parts, ["users", "region"]);
    assert_eq!(names(&facts), ["status", "renamed", "total"]);
    let mut selecting = inputs(
        "gr_chained_select_let",
        "query grouped:\n    from users\n    let key = status\n    group by:\n        key\n    select:\n        key\n        total = count()\n",
    );
    // H3 (4): the `let` name selects the key of the field it renames.
    let selected = build_facts(&mut selecting);
    let [key_fact] = &selected.group_keys[..] else {
        panic!("one key")
    };
    assert_eq!(key_fact.field_identity(), "status");
    let key_result = selected.selected_results.values().next().expect("a result");
    assert_eq!(key_result.field.name, "key");
    assert_eq!(key_result.field.field_def, key_fact.key_field().field_def);
}

/// tests/test_project_grouped_aggregate_project_row_schema.py::test_repeated_occurrences_and_all_duplicate_alias_families_are_preserved
#[test]
fn test_repeated_occurrences_and_all_duplicate_alias_families_are_preserved() {
    let mut i = inputs(
        "gr_repeated",
        "query grouped:\n    from users\n    group by:\n        status\n        region\n    select:\n        duplicate = status\n        duplicate = users.status\n        repeated = sum(amount)\n        repeated = sum(amount)\n        shared = region\n        shared = count()\n",
    );
    let facts = build_facts(&mut i);
    let items: Vec<_> = facts.selected_results.keys().copied().collect();
    let results: Vec<_> = facts.selected_results.values().cloned().collect();
    assert_eq!(items, select_items(&i.b.ast, &i.definition));
    assert_eq!(items.len(), 6);
    let expected = [
        "duplicate",
        "duplicate",
        "repeated",
        "repeated",
        "shared",
        "shared",
    ];
    let aliases: Vec<_> = (items.iter())
        .map(|item| i.b.ast.get(*item).alias.clone().expect("an alias"))
        .collect();
    assert_eq!(aliases, expected);
    assert_eq!(names(&facts), expected);
    assert_ne!(i.b.ast.get(items[0]).span, i.b.ast.get(items[1]).span);
    assert_ne!(i.b.ast.get(items[2]).span, i.b.ast.get(items[3]).span);
    assert_ne!(
        i.b.ast.get(items[0]).span.line,
        i.b.ast.get(items[1]).span.line
    );
    assert_ne!(
        i.b.ast.get(items[2]).span.line,
        i.b.ast.get(items[3]).span.line
    );
    let (two, three) = (result_fact(&results[2]), result_fact(&results[3]));
    assert!(!Arc::ptr_eq(&two, &three));
    assert_ne!(two.location, three.location);
    assert!(results[4].aggregate_fact.is_none());
    assert!(results[5].aggregate_fact.is_some());
}

/// tests/test_project_grouped_aggregate_project_row_schema.py::test_invalid_key_aggregate_ordinary_expression_and_pure_grouping_return_none
#[test]
fn test_invalid_key_aggregate_ordinary_expression_and_pure_grouping_return_none() {
    let bodies = [
        "query grouped:\n    from users\n    group by:\n        missing\n    select:\n        total = count()\n",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n        invalid = sum(status)\n",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n        invalid = count(amount, tax)\n",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n        invalid = kurtosis(amount)\n",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n        count()\n",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        region\n        total = count()\n",
        "query grouped:\n    from users\n    group by:\n        status\n        users.status\n    select:\n        status\n        total = count()\n",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n",
    ];
    for (n, body) in bodies.into_iter().enumerate() {
        let mut i = inputs(&format!("gr_invalid_{n}"), body);
        let (definition, schema) = (i.definition.clone(), Arc::clone(&i.input_schema));
        assert!(grouped(&mut i, &definition, &schema).is_none(), "{body}");
    }
}

/// tests/test_project_grouped_aggregate_project_row_schema.py::test_unknown_missing_and_malformed_inputs_fail_closed
#[test]
fn test_unknown_missing_and_malformed_inputs_fail_closed() {
    let mut i = inputs(
        "gr_malformed",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = sum(amount)\n",
    );
    let definition = i.definition.clone();
    let without = |name: &str| {
        let mut fields = i.input_schema.fields.clone();
        fields.shift_remove(name);
        fields
    };
    let schemas = [
        (IndexMap::new(), true),
        (IndexMap::new(), false),
        (without("status"), false),
        (without("amount"), false),
    ];
    for (fields, is_unknown) in schemas {
        let schema = Arc::new(ProjectRowSchema { fields, is_unknown });
        assert!(grouped(&mut i, &definition, &schema).is_none());
    }
    let schema = Arc::clone(&i.input_schema);
    let no_select = with_select_items(&mut i.b.ast, &definition, vec![]);
    assert!(grouped(&mut i, &no_select, &schema).is_none());
    let clause = group_by(&i.b.ast, &definition).expect("a group by");
    let mut empty_clause = i.b.ast.get(clause).clone();
    empty_clause.items = vec![];
    let empty_clause = i.b.ast.push(empty_clause);
    let TableDefOrQueryDef::QueryDef(query) = definition else {
        panic!("a query")
    };
    let mut no_keys = i.b.ast.get(query).clone();
    no_keys.group_by_clause = Some(empty_clause);
    let no_keys = TableDefOrQueryDef::QueryDef(i.b.ast.push(no_keys));
    assert!(grouped(&mut i, &no_keys, &schema).is_none());
    let aggregate_item = select_items(&i.b.ast, &definition)[1];
    let twice = with_select_items(
        &mut i.b.ast,
        &definition,
        vec![aggregate_item, aggregate_item],
    );
    assert!(grouped(&mut i, &twice, &schema).is_none());
}

/// tests/test_project_grouped_aggregate_project_row_schema.py::test_slice4_wrapper_and_grouped_api_misuse_boundary
#[test]
fn test_slice4_wrapper_and_grouped_api_misuse_boundary() {
    let mut i = inputs(
        "gr_misuse",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\n",
    );
    let schema = Arc::clone(&i.input_schema);
    let upstream = Arc::clone(&i.upstream);
    let definition = i.definition.clone();
    assert!(
        build_project_aggregate_schema_facts(
            &mut i.b.ast,
            &definition,
            &schema,
            &upstream,
            &fallback()
        )
        .is_none()
    );
    let TableDefOrQueryDef::QueryDef(query) = definition else {
        panic!("a query")
    };
    let mut no_group = i.b.ast.get(query).clone();
    no_group.group_by_clause = None;
    no_group.select_items = vec![no_group.select_items[1]];
    let no_group = TableDefOrQueryDef::QueryDef(i.b.ast.push(no_group));
    let aggregate_facts = build_project_aggregate_schema_facts(
        &mut i.b.ast,
        &no_group,
        &schema,
        &upstream,
        &fallback(),
    )
    .expect("aggregate facts");
    let selected = aggregate_facts
        .selected_results
        .values()
        .next()
        .expect("a result");
    let ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) = &selected.fact else {
        panic!("a direct fact")
    };
    assert!(!fact.grouped);
    assert_py_err!(
        py_panic(|| grouped(&mut i, &no_group, &schema)),
        ValueError,
        "GROUP BY"
    );
}

/// tests/test_project_grouped_aggregate_project_row_schema.py::test_aggregate_grouped_outputs_are_concrete_private_persisted_and_unserialized
///
/// Python's `__all__`/`hasattr` export checks have no Rust counterpart; the source-text checks
/// read the Rust mirrors of `model.py` and `aggregate_grouped_schema.py`.
#[test]
fn test_aggregate_grouped_outputs_are_concrete_private_persisted_and_unserialized() {
    let b = built(
        "gr_persisted",
        &format!(
            "{USERS}query aggregate:\n    from users\n    select:\n        total = count()\ntable grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\nquery pure:\n    from users\n    group by:\n        status\n    select:\n        status\n"
        ),
        true,
    );
    let model = b.model();
    let (aggregate, grouped, pure) = (
        b.derived("aggregate"),
        b.derived("grouped"),
        b.derived("pure"),
    );
    assert_eq!(
        model
            .relation_aggregate_result_facts
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        [aggregate.clone(), grouped.clone()]
    );
    for definition in [aggregate.clone(), grouped.clone()] {
        assert_eq!(
            model.relation_aggregate_result_facts[&definition]
                .keys()
                .collect::<Vec<_>>(),
            ["total"]
        );
    }
    for (definition, expected) in [
        (aggregate, vec!["total"]),
        (grouped, vec!["status", "total"]),
    ] {
        let state = &model.relation_row_schema_states[&definition];
        assert_eq!(state.status, ProjectRelationRowSchemaStatus::Concrete);
        assert_eq!(state.reason, Reason::DirectSourceConcrete);
        let schema = state.schema.as_ref().expect("a schema");
        assert!(Arc::ptr_eq(
            schema,
            &model.relation_row_schemas[&definition]
        ));
        assert_eq!(schema.fields.keys().collect::<Vec<_>>(), expected);
    }
    assert!(!model.relation_row_schemas.contains_key(&pure));
    assert!(!model.relation_aggregate_result_facts.contains_key(&pure));
    let pure_state = &model.relation_row_schema_states[&pure];
    assert_eq!(pure_state.status, ProjectRelationRowSchemaStatus::Deferred);
    assert_eq!(pure_state.reason, Reason::AggregateOrGroupedDeferred);
    assert!(pure_state.schema.is_none());
    let (keys, serialized) = json_document(&b);
    assert_eq!(keys, DOCUMENT_KEYS);
    let builder = function_source(SOURCE, "build_project_grouped_schema_facts");
    assert!(!include_str!("../../src/_project/model.rs").contains("aggregate_grouped_schema"));
    assert!(!SOURCE.contains("ProjectSemanticModel"));
    assert!(!builder.contains("ProjectRowSchema {"));
    assert!(!SOURCE.contains("semantic::analyze"));
    assert!(!builder.contains("analyze("));
    for name in [
        "ProjectGroupedSelectedResult",
        "ProjectGroupedSchemaFacts",
        "build_project_grouped_schema_facts",
    ] {
        assert!(!serialized.contains(name));
    }
}

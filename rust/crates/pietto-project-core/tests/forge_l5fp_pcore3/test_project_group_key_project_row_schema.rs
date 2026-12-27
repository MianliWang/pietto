//! `tests/test_project_group_key_project_row_schema.py`: group-key schema facts of a grouped
//! relation (`aggregate_grouped_schema`), built from a normalized schema-1 project.
//!
//! The Python file's `_project_semantic_result` grafts `normalize_query_names`' scripts into the
//! parsed inputs (the census's forge); `common::built(.., true)` does the same.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Expr, NameOrDotted};
use pietto_project_core::_project::aggregate_grouped_schema::{
    _AggregateGroupedSchemaFacts, _build_project_group_key_schema_attempt,
    ProjectAggregateGroupedCandidateAttempt, ProjectAnyGroupKeyFact, ProjectGroupKeyFact,
    ProjectGroupKeySchemaFacts, build_project_group_key_schema_facts,
    build_project_grouped_schema_facts,
};
use pietto_project_core::_project::let_scope_facts::{
    _RelationDefinition, build_project_relation_let_scope_facts,
};
use pietto_project_core::_project::model::{
    ProjectRelationRowSchemaReason as Reason, ProjectRelationRowSchemaStatus, ProjectResolvedType,
    ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability,
    ProjectRowFieldProvenance, ProjectRowFieldProvenanceKind, ProjectRowResultRole,
    ProjectRowSchema,
};

use super::common::{
    DOCUMENT_KEYS, Inputs, built, fallback, function_source, group_by, json_document, let_clause,
    location, select_items,
};
use crate::forge::py_panic;

const USERS: &str = "shape User:\n    id: Int\n    status: Text\n    region: Text | None\n    score: Int\nsource users: User = postgres.table(\"users\")\n";

/// `_group_key_inputs(tmp_path, relations)`.
fn inputs(name: &str, relations: &str) -> Inputs {
    Inputs::new(built(name, &format!("{USERS}{relations}"), true), "grouped")
}

/// `_build_facts(definition, input_schema, upstream_symbol)` (asserted not `None`).
fn build_facts(i: &Inputs) -> Arc<ProjectGroupKeySchemaFacts> {
    try_facts(i).expect("group-key facts")
}

fn try_facts(i: &Inputs) -> Option<Arc<ProjectGroupKeySchemaFacts>> {
    build_project_group_key_schema_facts(
        &i.b.ast,
        &i.definition,
        &i.input_schema,
        &i.upstream,
        &fallback(),
    )
}

/// `_computed_attempt(definition, input_schema, upstream_symbol, admitted=admitted)`.
fn computed_attempt(i: &Inputs, admitted: bool) -> Arc<ProjectAggregateGroupedCandidateAttempt> {
    let let_scope = build_project_relation_let_scope_facts(
        &i.b.ast,
        &i.definition,
        Some(&i.input_schema),
        Some(&_RelationDefinition::SourceDef(i.upstream_source())),
        None,
        None,
        &[],
    );
    _build_project_group_key_schema_attempt(
        &i.b.ast,
        &i.definition,
        &i.input_schema,
        &i.upstream,
        &fallback(),
        Some(&let_scope),
        admitted,
    )
}

fn group_key_facts(
    attempt: &ProjectAggregateGroupedCandidateAttempt,
) -> Arc<ProjectGroupKeySchemaFacts> {
    match &attempt.facts {
        Some(_AggregateGroupedSchemaFacts::ProjectGroupKeySchemaFacts(facts)) => Arc::clone(facts),
        _ => panic!("not group-key facts"),
    }
}

/// `_field_key(fact)`: asserted a plain field key.
fn field_key(fact: &ProjectAnyGroupKeyFact) -> Arc<ProjectGroupKeyFact> {
    match fact {
        ProjectAnyGroupKeyFact::ProjectGroupKeyFact(fact) => Arc::clone(fact),
        ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(_) => panic!("a computed key"),
    }
}

/// `_group_item_text(fact)`.
fn group_item_text(i: &Inputs, fact: &ProjectAnyGroupKeyFact) -> String {
    let item = match fact {
        ProjectAnyGroupKeyFact::ProjectGroupKeyFact(fact) => fact.item,
        ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(fact) => fact.item,
    };
    match i.b.ast.get(item).key {
        NameOrDotted::NameExpr(name) => i.b.ast.get(name).name.clone(),
        NameOrDotted::DottedNameExpr(dotted) => i.b.ast.get(dotted).parts.join("."),
    }
}

fn identities(facts: &ProjectGroupKeySchemaFacts) -> Vec<String> {
    facts
        .group_keys
        .iter()
        .map(|fact| fact.field_identity())
        .collect()
}

fn selected_names(facts: &ProjectGroupKeySchemaFacts) -> Vec<String> {
    facts
        .selected_fields
        .values()
        .map(|field| field.name.clone())
        .collect()
}

/// tests/test_project_group_key_project_row_schema.py::test_group_key_carriers_are_exact_frozen_slots_and_fail_closed
///
/// type-enforced: the field lists, slots and frozen assignment (Rust struct fields), the
/// `group_keys` list refused with "tuple" (`Vec<ProjectAnyGroupKeyFact>`), and the read-only
/// `selected_key_identities` (an `IndexMap` owned by the carrier).
#[test]
fn test_group_key_carriers_are_exact_frozen_slots_and_fail_closed() {
    let mut i = inputs(
        "gk_carriers",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\n",
    );
    let facts = build_facts(&i);
    assert!(i.b.parsed.ok());
    assert!(i.b.semantic.model.is_some());
    let status_item = *facts
        .selected_fields
        .keys()
        .next()
        .expect("a selected field");
    let input_field = field_key(&facts.group_keys[0]).input_field.clone();
    let forged = ProjectGroupKeySchemaFacts {
        group_keys: facts.group_keys.clone(),
        selected_fields: IndexMap::from([(status_item, input_field)]),
        selected_key_identities: IndexMap::new(),
    };
    assert_py_err!(forged.__post_init__(&i.b.ast), ValueError, "GROUP_KEY");
    // A bare name that no key has must carry the field of the key that the builder resolved it
    // to, by that key's identity.
    let Expr::NameExpr(name) = i.b.ast.get(status_item).expression else {
        panic!("a bare name")
    };
    let mut renamed_name = i.b.ast.get(name).clone();
    renamed_name.name = "k".to_owned();
    let renamed_name = i.b.ast.push(renamed_name);
    let mut renamed = i.b.ast.get(status_item).clone();
    renamed.expression = Expr::NameExpr(renamed_name);
    let renamed = i.b.ast.push(renamed);
    let region = Arc::new(ProjectRowField {
        result_role: ProjectRowResultRole::GroupKey,
        ..(*i.input_schema.fields["region"]).clone()
    });
    let status_field = Arc::clone(&facts.selected_fields[&status_item]);
    let carrier =
        |field: &Arc<ProjectRowField>, identities: &[(_, &str)]| ProjectGroupKeySchemaFacts {
            group_keys: facts.group_keys.clone(),
            selected_fields: IndexMap::from([(renamed, Arc::clone(field))]),
            selected_key_identities: (identities.iter())
                .map(|(item, key)| (*item, (*key).to_owned()))
                .collect(),
        };
    for identities in [vec![], vec![(renamed, "status")]] {
        assert_py_err!(
            carrier(&region, &identities).__post_init__(&i.b.ast),
            ValueError,
            "resolved group-key identity"
        );
    }
    for identities in [vec![(renamed, "region")], vec![(status_item, "status")]] {
        assert_py_err!(
            carrier(&status_field, &identities).__post_init__(&i.b.ast),
            ValueError,
            "selected name and its key"
        );
    }
    let bound = carrier(&status_field, &[(renamed, "status")]);
    bound.__post_init__(&i.b.ast).expect("bound");
    assert_eq!(bound.selected_key_identities[&renamed], "status");
}

/// tests/test_project_group_key_project_row_schema.py::test_selected_fields_are_defensive_readonly_and_keep_select_item_order
///
/// type-enforced: the defensive copy and the read-only mapping (`TypeError` on item assignment):
/// the carrier owns its `IndexMap`.
#[test]
fn test_selected_fields_are_defensive_readonly_and_keep_select_item_order() {
    let i = inputs(
        "gk_defensive",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        first = status\n        second = users.status\n        total = count()\n",
    );
    let built = build_facts(&i);
    let mut caller_fields = built.selected_fields.clone();
    let copied = ProjectGroupKeySchemaFacts {
        group_keys: built.group_keys.clone(),
        selected_fields: caller_fields.clone(),
        selected_key_identities: IndexMap::new(),
    };
    copied.__post_init__(&i.b.ast).expect("copied");
    caller_fields.clear();
    let aliases: Vec<_> = (copied.selected_fields.keys())
        .map(|item| i.b.ast.get(*item).alias.clone())
        .collect();
    assert_eq!(
        aliases,
        [Some("first".to_owned()), Some("second".to_owned())]
    );
    assert_eq!(selected_names(&copied), ["first", "second"]);
}

/// tests/test_project_group_key_project_row_schema.py::test_bare_qualified_renamed_and_repeated_selected_keys_are_exact
#[test]
fn test_bare_qualified_renamed_and_repeated_selected_keys_are_exact() {
    for relation_kind in ["table", "query"] {
        let i = inputs(
            &format!("gk_bare_{relation_kind}"),
            &format!(
                "{relation_kind} grouped:\n    from users\n    group by:\n        status\n        users.region\n    select:\n        renamed = status\n        users.region\n        second_status = users.status\n        total = count()\n"
            ),
        );
        let facts = build_facts(&i);
        assert_eq!(identities(&facts), ["status", "region"]);
        let first = field_key(&facts.group_keys[0]);
        let second = field_key(&facts.group_keys[1]);
        assert!(matches!(
            first.effective_expression,
            pietto_project_core::py::NameExprOrDottedNameExpr::NameExpr(_)
        ));
        assert!(matches!(
            second.effective_expression,
            pietto_project_core::py::NameExprOrDottedNameExpr::DottedNameExpr(_)
        ));
        assert_eq!(
            selected_names(&facts),
            ["renamed", "region", "second_status"]
        );
        let aliases: Vec<_> = (facts.selected_fields.keys())
            .map(|item| i.b.ast.get(*item).alias.clone())
            .collect();
        assert_eq!(
            aliases,
            [
                Some("renamed".to_owned()),
                None,
                Some("second_status".to_owned())
            ]
        );
        let fields: Vec<_> = facts.selected_fields.values().cloned().collect();
        let (status, region) = (
            &i.input_schema.fields["status"],
            &i.input_schema.fields["region"],
        );
        assert!(Arc::ptr_eq(&fields[0].resolved_type, &status.resolved_type));
        assert_eq!(fields[0].nullability, ProjectRowFieldNullability::NonNull);
        assert_eq!(fields[0].field_def, status.field_def);
        assert!(Arc::ptr_eq(&fields[1].resolved_type, &region.resolved_type));
        assert_eq!(fields[1].nullability, ProjectRowFieldNullability::Nullable);
        assert_eq!(fields[1].field_def, region.field_def);
        for (item, field) in &facts.selected_fields {
            assert_eq!(field.result_role, ProjectRowResultRole::GroupKey);
            let provenance = field.provenance.as_ref().expect("a provenance");
            assert_eq!(provenance.kind.value(), "direct_projection");
            assert!(Arc::ptr_eq(
                provenance.symbol.as_ref().expect("a symbol"),
                &i.upstream
            ));
            assert_eq!(
                provenance.location,
                Some(location(&i.b.ast, i.b.ast.get(*item).expression))
            );
        }
    }
}

/// tests/test_project_group_key_project_row_schema.py::test_unselected_keys_and_aggregate_only_select_have_no_selected_fields
#[test]
fn test_unselected_keys_and_aggregate_only_select_have_no_selected_fields() {
    let i = inputs(
        "gk_unselected",
        "table grouped:\n    from users\n    group by:\n        status\n        region\n    select:\n        total = count()\n",
    );
    let facts = build_facts(&i);
    assert_eq!(identities(&facts), ["status", "region"]);
    assert!(facts.selected_fields.is_empty());
    let builder = function_source(
        include_str!("../../src/_project/aggregate_grouped_schema.rs"),
        "build_project_group_key_schema_facts",
    );
    assert!(!builder.contains("ProjectAggregateResultFact"));
    assert!(!builder.contains("build_project_aggregate_schema_facts"));
}

/// tests/test_project_group_key_project_row_schema.py::test_direct_and_chained_let_keys_preserve_clause_and_selected_identity
#[test]
fn test_direct_and_chained_let_keys_preserve_clause_and_selected_identity() {
    let i = inputs(
        "gk_chained",
        "query grouped:\n    from users\n    let key = status\n    let region_key = users.region\n    let bucket = region_key\n    group by:\n        key\n        bucket\n    select:\n        status\n        renamed = users.region\n        total = count()\n",
    );
    let facts = build_facts(&i);
    let texts: Vec<_> = (facts.group_keys.iter())
        .map(|fact| group_item_text(&i, fact))
        .collect();
    assert_eq!(texts, ["key", "bucket"]);
    assert_eq!(identities(&facts), ["status", "region"]);
    use pietto_project_core::py::NameExprOrDottedNameExpr as E;
    let E::NameExpr(first) = field_key(&facts.group_keys[0]).effective_expression else {
        panic!("a name")
    };
    assert_eq!(i.b.ast.get(first).name, "status");
    let E::DottedNameExpr(second) = field_key(&facts.group_keys[1]).effective_expression else {
        panic!("a dotted name")
    };
    assert_eq!(i.b.ast.get(second).parts, ["users", "region"]);
    assert_eq!(selected_names(&facts), ["status", "renamed"]);
}

/// tests/test_project_group_key_project_row_schema.py::test_selecting_a_let_name_selects_the_group_key_of_its_field
#[test]
fn test_selecting_a_let_name_selects_the_group_key_of_its_field() {
    for (n, key) in ["key", "status", "users.status"].into_iter().enumerate() {
        let i = inputs(
            &format!("gk_let_name_{n}"),
            &format!(
                "query grouped:\n    from users\n    let key = status\n    group by:\n        {key}\n    select:\n        key\n        total = count()\n"
            ),
        );
        let facts = try_facts(&i).expect("facts");
        let [key_fact] = &facts.group_keys[..] else {
            panic!("one key")
        };
        let key_fact = field_key(key_fact);
        assert_eq!(key_fact.field_identity, "status");
        let [selected] = &facts.selected_fields.values().cloned().collect::<Vec<_>>()[..] else {
            panic!("one selected field")
        };
        assert_eq!(
            (selected.name.as_str(), selected.result_role),
            ("key", ProjectRowResultRole::GroupKey)
        );
        assert_eq!(selected.field_def, key_fact.input_field.field_def);
    }
}

/// tests/test_project_group_key_project_row_schema.py::test_invalid_qualifier_let_key_unknown_and_unapproved_select_return_no_candidate
#[test]
fn test_invalid_qualifier_let_key_unknown_and_unapproved_select_return_no_candidate() {
    let bodies = [
        "query grouped:\n    from users\n    group by:\n        wrong.status\n    select:\n        status\n        total = count()\n",
        "query grouped:\n    from users\n    group by:\n        catalog.users.status\n    select:\n        status\n        total = count()\n",
        "query grouped:\n    from users\n    let key = status + status\n    group by:\n        key\n    select:\n        status\n        total = count()\n",
        "query grouped:\n    from users\n    let key = lower(status)\n    group by:\n        key\n    select:\n        status\n        total = count()\n",
        "query grouped:\n    from users\n    let key = 1\n    group by:\n        key\n    select:\n        status\n        total = count()\n",
        "query grouped:\n    from users\n    let key = status\n    group by:\n        users.key\n    select:\n        status\n        total = count()\n",
        "query grouped:\n    from users\n    group by:\n        missing\n    select:\n        total = count()\n",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        label = 1 if any(o.id > 0 for o in users) else 0\n        total = count()\n",
    ];
    for (n, body) in bodies.into_iter().enumerate() {
        let i = inputs(&format!("gk_invalid_{n}"), body);
        assert!(try_facts(&i).is_none(), "{body}");
    }
}

/// tests/test_project_group_key_project_row_schema.py::test_duplicate_equivalent_group_keys_have_no_first_winner
#[test]
fn test_duplicate_equivalent_group_keys_have_no_first_winner() {
    for (n, (a, b)) in [
        ("status", "users.status"),
        ("status", "key"),
        ("users.status", "key"),
    ]
    .into_iter()
    .enumerate()
    {
        let i = inputs(
            &format!("gk_duplicate_{n}"),
            &format!(
                "query grouped:\n    from users\n    let key = status\n    group by:\n        {a}\n        {b}\n    select:\n        status\n        total = count()\n"
            ),
        );
        assert!(try_facts(&i).is_none(), "{a}, {b}");
    }
}

/// tests/test_project_group_key_project_row_schema.py::test_explicit_module_law_admits_one_computed_let_binding_determinant
#[test]
fn test_explicit_module_law_admits_one_computed_let_binding_determinant() {
    let i = inputs(
        "gk_module_law",
        "query grouped:\n    from users\n    let bucket = score * 2\n    group by:\n        bucket\n        status\n    select:\n        bucket\n        renamed = bucket\n        total = count()\n",
    );
    // The LEGACY_FLAT model keeps its field-only law for the same relation.
    assert_ne!(
        i.b.model().relation_row_schema_states[&i.definition].status,
        ProjectRelationRowSchemaStatus::Concrete
    );
    assert_eq!(
        computed_attempt(&i, false).failure_reason,
        Some(Reason::UnavailableAggregateOrGroupedFact)
    );
    let attempt = computed_attempt(&i, true);
    let facts = group_key_facts(&attempt);
    let [computed_any, field_any] = &facts.group_keys[..] else {
        panic!("two keys")
    };
    let ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(computed) = computed_any else {
        panic!("a computed key")
    };
    let field_key = field_key(field_any);
    let let_clause = let_clause(&i.b.ast, &i.definition).expect("a let clause");
    assert_eq!(computed.binding, i.b.ast.get(let_clause).bindings[0]);
    let NameOrDotted::NameExpr(key) = i.b.ast.get(computed.item).key else {
        panic!("a bare key")
    };
    assert_eq!(i.b.ast.get(key).name, "bucket");
    assert_eq!(computed.field_identity(), "bucket");
    assert!(!i.input_schema.fields.contains_key("bucket"));
    let key_field = &computed.key_field;
    let provenance = key_field.provenance.as_ref().expect("a provenance");
    assert_eq!(provenance.kind, ProjectRowFieldProvenanceKind::LetDerived);
    assert!(Arc::ptr_eq(
        provenance.symbol.as_ref().expect("a symbol"),
        &i.upstream
    ));
    assert_eq!(key_field.field_def, None);
    assert_eq!(*key_field.resolved_type, builtin("Int"));
    assert_eq!(
        key_field.nullability.value(),
        computed.value_type.nullability.value()
    );
    assert!(Arc::ptr_eq(
        &field_key.input_field,
        &i.input_schema.fields["status"]
    ));
    let selected: Vec<_> = facts.selected_fields.values().cloned().collect();
    assert_eq!(selected_names(&facts), ["bucket", "renamed"]);
    for field in &selected {
        let provenance = field.provenance.as_ref().expect("a provenance");
        assert_eq!(
            provenance.kind,
            ProjectRowFieldProvenanceKind::DirectProjection
        );
        assert_eq!(field.result_role, ProjectRowResultRole::GroupKey);
        assert_eq!(field.field_def, None);
        assert_eq!(field.resolved_type, key_field.resolved_type);
    }
    let projected: Vec<_> = attempt
        .group_projections
        .iter()
        .map(|(_, key)| key)
        .collect();
    assert_eq!(projected.len(), 2);
    assert!(projected.iter().all(|key| key.is(computed_any)));
}

fn builtin(name: &str) -> ProjectResolvedType {
    ProjectResolvedType {
        name: name.to_owned(),
        kind: ProjectResolvedTypeKind::Builtin,
        symbol: None,
        nested: None,
        digits: Default::default(),
    }
}

/// tests/test_project_group_key_project_row_schema.py::test_computed_group_key_carrier_fails_closed
#[test]
fn test_computed_group_key_carrier_fails_closed() {
    let mut i = inputs(
        "gk_computed_carrier",
        "query grouped:\n    from users\n    let bucket = score * 2\n    group by:\n        bucket\n    select:\n        total = count()\n",
    );
    let facts = group_key_facts(&computed_attempt(&i, true));
    let [ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(computed)] = &facts.group_keys[..]
    else {
        panic!("one computed key")
    };
    let key_field = Arc::clone(&computed.key_field);
    let provenance = key_field.provenance.clone().expect("a provenance");
    let other_nullability = *(ProjectRowFieldNullability::ALL.iter())
        .find(|value| **value != key_field.nullability)
        .expect("another nullability");
    let NameOrDotted::NameExpr(key) = i.b.ast.get(computed.item).key else {
        panic!("a bare key")
    };
    let mut binding = i.b.ast.get(computed.binding).clone();
    binding.expression = Expr::NameExpr(key);
    let binding = i.b.ast.push(binding);
    let ast = &i.b.ast;
    assert_py_err!(
        replace!(&**computed => ast; binding = binding),
        ValueError,
        "exact LET binding"
    );
    let field = |change: &dyn Fn(&mut ProjectRowField)| {
        let mut field = (*key_field).clone();
        change(&mut field);
        Arc::new(field)
    };
    let source_field = i.input_schema.fields["status"].field_def;
    for forged in [
        field(&|field| {
            field.provenance = Some(Arc::new(ProjectRowFieldProvenance {
                kind: ProjectRowFieldProvenanceKind::SourceField,
                ..(*provenance).clone()
            }))
        }),
        field(&|field| field.nullability = other_nullability),
        field(&|field| field.field_def = source_field),
    ] {
        assert_py_err!(
            replace!(&**computed => ast; key_field = forged),
            ValueError,
            "LET_DERIVED field"
        );
    }
}

/// tests/test_project_group_key_project_row_schema.py::test_computed_let_determinants_admit_no_alias_qualifier_or_winner
#[test]
fn test_computed_let_determinants_admit_no_alias_qualifier_or_winner() {
    let cases = [
        (
            "    let bucket = score * 2\n    let alias = bucket\n    group by:\n        alias\n    select:\n        total = count()\n",
            Reason::UnavailableAggregateOrGroupedFact,
        ),
        (
            "    let bucket = score * 2\n    group by:\n        users.bucket\n    select:\n        total = count()\n",
            Reason::UnavailableAggregateOrGroupedFact,
        ),
        (
            "    let bucket = score * 2\n    let other = score + 1\n    group by:\n        bucket\n    select:\n        other\n        total = count()\n",
            Reason::UnavailableAggregateOrGroupedFact,
        ),
        (
            "    let bucket = score * 2\n    group by:\n        bucket\n        bucket\n    select:\n        total = count()\n",
            Reason::DuplicateGroupKey,
        ),
    ];
    for (n, (body, reason)) in cases.into_iter().enumerate() {
        let i = inputs(
            &format!("gk_determinants_{n}"),
            &format!("query grouped:\n    from users\n{body}"),
        );
        let attempt = computed_attempt(&i, true);
        assert!(attempt.facts.is_none(), "{body}");
        assert_eq!(attempt.failure_reason, Some(reason), "{body}");
    }
}

/// tests/test_project_group_key_project_row_schema.py::test_repeated_selected_key_duplicate_output_names_are_not_overwritten
#[test]
fn test_repeated_selected_key_duplicate_output_names_are_not_overwritten() {
    let i = inputs(
        "gk_repeated",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        duplicate = status\n        duplicate = users.status\n        total = count()\n",
    );
    let facts = build_facts(&i);
    assert_eq!(facts.selected_fields.len(), 2);
    assert_eq!(selected_names(&facts), ["duplicate", "duplicate"]);
}

/// tests/test_project_group_key_project_row_schema.py::test_unknown_incomplete_and_no_group_inputs_fail_closed
#[test]
fn test_unknown_incomplete_and_no_group_inputs_fail_closed() {
    let i = inputs(
        "gk_unknown",
        "query grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\nquery ordinary:\n    from users\n    select:\n        status\n",
    );
    let ordinary = i.b.derived("ordinary");
    let unknown_field = Arc::new(ProjectRowField {
        name: "status".to_owned(),
        resolved_type: Arc::new(ProjectResolvedType {
            name: "<unknown>".to_owned(),
            kind: ProjectResolvedTypeKind::Unknown,
            symbol: None,
            nested: None,
            digits: Default::default(),
        }),
        nullability: ProjectRowFieldNullability::Unknown,
        field_def: None,
        provenance: None,
        result_role: ProjectRowResultRole::OrdinaryRowValue,
    });
    for schema in [
        ProjectRowSchema {
            fields: IndexMap::new(),
            is_unknown: true,
        },
        ProjectRowSchema {
            fields: IndexMap::new(),
            is_unknown: false,
        },
        ProjectRowSchema {
            fields: IndexMap::from([("status".to_owned(), unknown_field)]),
            is_unknown: false,
        },
    ] {
        let facts = build_project_group_key_schema_facts(
            &i.b.ast,
            &i.definition,
            &Arc::new(schema),
            &i.upstream,
            &fallback(),
        );
        assert!(facts.is_none());
    }
    assert_py_err!(
        py_panic(|| build_project_group_key_schema_facts(
            &i.b.ast,
            &ordinary,
            &i.input_schema,
            &i.upstream,
            &fallback(),
        )),
        ValueError,
        "GROUP BY"
    );
}

/// tests/test_project_group_key_project_row_schema.py::test_pure_grouping_stays_deferred_while_grouped_aggregate_is_concrete
#[test]
fn test_pure_grouping_stays_deferred_while_grouped_aggregate_is_concrete() {
    let b = built(
        "gk_pure",
        &format!(
            "{USERS}table pure:\n    from users\n    group by:\n        status\n    select:\n        status\nquery mixed:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\n"
        ),
        true,
    );
    assert!(b.semantic.ok());
    let model = b.model();
    let (pure, mixed) = (b.derived("pure"), b.derived("mixed"));
    assert!(!model.relation_row_schemas.contains_key(&pure));
    assert!(!model.relation_aggregate_result_facts.contains_key(&pure));
    let pure_state = &model.relation_row_schema_states[&pure];
    assert_eq!(pure_state.status, ProjectRelationRowSchemaStatus::Deferred);
    assert_eq!(pure_state.reason, Reason::AggregateOrGroupedDeferred);
    assert!(pure_state.schema.is_none());
    let mixed_state = &model.relation_row_schema_states[&mixed];
    assert_eq!(mixed_state.status, ProjectRelationRowSchemaStatus::Concrete);
    assert_eq!(mixed_state.reason, Reason::DirectSourceConcrete);
    let mixed_schema = mixed_state.schema.as_ref().expect("a schema");
    assert!(Arc::ptr_eq(
        mixed_schema,
        &model.relation_row_schemas[&mixed]
    ));
    assert_eq!(
        mixed_schema.fields.keys().collect::<Vec<_>>(),
        ["status", "total"]
    );
    assert_eq!(
        mixed_schema.fields["status"].result_role,
        ProjectRowResultRole::GroupKey
    );
    assert_eq!(
        mixed_schema.fields["total"].result_role,
        ProjectRowResultRole::AggregateResult
    );
    assert_eq!(
        model.relation_aggregate_result_facts[&mixed]
            .keys()
            .collect::<Vec<_>>(),
        ["total"]
    );
}

/// tests/test_project_group_key_project_row_schema.py::test_helper_facts_are_not_persisted_exported_or_serialized
///
/// Python's `__all__`/`hasattr` export checks have no Rust counterpart (the crate's module tree is
/// internal); the model module does not name the helper module, and the JSON document is exact.
#[test]
fn test_helper_facts_are_not_persisted_exported_or_serialized() {
    let b = built(
        "gk_helper",
        &format!(
            "{USERS}query grouped:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\n"
        ),
        true,
    );
    let (keys, serialized) = json_document(&b);
    assert_eq!(keys, DOCUMENT_KEYS);
    assert!(!include_str!("../../src/_project/model.rs").contains("aggregate_grouped_schema"));
    for name in [
        "ProjectGroupKeyFact",
        "ProjectGroupKeySchemaFacts",
        "build_project_group_key_schema_facts",
    ] {
        assert!(!serialized.contains(name));
    }
}

/// tests/test_project_group_key_project_row_schema.py::test_group_key_facts_leave_scalar_outputs_to_grouped_validation
#[test]
fn test_group_key_facts_leave_scalar_outputs_to_grouped_validation() {
    for (field_name, accepted) in [("status", true), ("region", false)] {
        let mut i = inputs(
            &format!("gk_scalar_{field_name}"),
            &format!(
                "query grouped:\n    from users\n    group by status\n    select label = lower({field_name}), total = count()\n"
            ),
        );
        let keys = build_facts(&i);
        let [key] = &keys.group_keys[..] else {
            panic!("one key")
        };
        let key = field_key(key);
        let group_by = group_by(&i.b.ast, &i.definition).expect("a group by");
        assert_eq!(key.item, i.b.ast.get(group_by).items[0]);
        assert!(Arc::ptr_eq(
            &key.input_field,
            &i.input_schema.fields["status"]
        ));
        assert_eq!(key.field_identity, "status");
        assert!(keys.selected_fields.is_empty());
        let grouped = build_project_grouped_schema_facts(
            &mut i.b.ast,
            &i.definition,
            &i.input_schema,
            &i.upstream,
            &fallback(),
        );
        if !accepted {
            assert!(grouped.is_none());
            continue;
        }
        let grouped = grouped.expect("grouped facts");
        let field = &grouped.selected_results[&select_items(&i.b.ast, &i.definition)[0]].field;
        assert_eq!(
            (
                field.name.as_str(),
                field.resolved_type.name.as_str(),
                field.nullability
            ),
            ("label", "Text", ProjectRowFieldNullability::NonNull)
        );
    }
}

//! `tests/test_semantic_aggregate_grouped_finalization.py`: the structured candidate attempt and
//! the aggregate/grouped schema finalization of a schema-1 project (not normalized).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::Definition;
use pietto_project_core::_project::aggregate_grouped_schema::{
    _AggregateGroupedSchemaFacts, _build_project_aggregate_schema_attempt,
    _build_project_group_key_schema_attempt, _build_project_grouped_schema_attempt,
    ProjectAggregateGroupedCandidateAttempt, ProjectAggregateGroupedSchemaFinalization,
    ProjectAnyGroupKeyFact, ProjectGroupedSchemaFacts,
    build_project_aggregate_grouped_schema_finalization, build_project_aggregate_schema_facts,
    build_project_group_key_schema_facts, build_project_grouped_schema_facts,
};
use pietto_project_core::_project::model::{
    ProjectRelationRowSchemaReason as Reason, ProjectRelationRowSchemaState,
    ProjectRelationRowSchemaStatus as Status, ProjectResolvedType, ProjectResolvedTypeKind,
    ProjectRowField, ProjectRowFieldNullability as N, ProjectRowResultRole as R, ProjectRowSchema,
};
use pietto_project_core::py::{
    DefinitionOrValuesRelationDefEtcab6652 as SymbolDefinition,
    ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts as Candidate, TableDefOrQueryDef,
};

use super::common::{
    Built, built, fallback, from_clause, function_source, select_items, with_select_items,
};

const USERS: &str = "shape User:\n    active: Bool\n    amount: Int\n    tax: Int | None\n    score: Float\n    weight: Float | None\n    price: Decimal(12, 2)\n    fee: Decimal | None\n    status: Text\n    region: Text | None\n    created_at: Timestamp\nsource users: User = postgres.table(\"users\")\n";
const SOURCE: &str = include_str!("../../src/_project/aggregate_grouped_schema.rs");

/// `_candidate_inputs(root, relations)`: the `candidate` relation, its upstream's row schema
/// (a source's or a derived relation's) and its upstream symbol.
struct Candidates {
    b: Built,
    definition: TableDefOrQueryDef,
    schema: Arc<ProjectRowSchema>,
    upstream: Arc<pietto_project_core::_project::model::ProjectSymbol>,
}

fn inputs(name: &str, relations: &str) -> Candidates {
    let b = built(name, &format!("{USERS}{relations}"), false);
    let definition = b.derived("candidate");
    let upstream = Arc::clone(&b.model().relation_resolutions[&from_clause(&b.ast, &definition)]);
    let schema = match upstream.definition {
        SymbolDefinition::Definition(Definition::SourceDef(id)) => {
            &b.model().source_row_schemas[&id]
        }
        SymbolDefinition::Definition(Definition::TableDef(id)) => {
            &b.model().relation_row_schemas[&TableDefOrQueryDef::TableDef(id)]
        }
        SymbolDefinition::Definition(Definition::QueryDef(id)) => {
            &b.model().relation_row_schemas[&TableDefOrQueryDef::QueryDef(id)]
        }
        ref other => panic!("{other:?}"),
    };
    let schema = Arc::clone(schema);
    Candidates {
        b,
        definition,
        schema,
        upstream,
    }
}

impl Candidates {
    /// `_finalize(definition, input_schema, upstream_symbol)`.
    fn finalize(
        &mut self,
        definition: &TableDefOrQueryDef,
        schema: &Arc<ProjectRowSchema>,
    ) -> Arc<ProjectAggregateGroupedSchemaFinalization> {
        build_project_aggregate_grouped_schema_finalization(
            &mut self.b.ast,
            definition,
            schema,
            &self.upstream,
            &fallback(),
            None,
            false,
            None,
        )
    }

    fn aggregate_attempt(
        &mut self,
        definition: &TableDefOrQueryDef,
        schema: &Arc<ProjectRowSchema>,
    ) -> Arc<ProjectAggregateGroupedCandidateAttempt> {
        _build_project_aggregate_schema_attempt(
            &mut self.b.ast,
            definition,
            schema,
            &self.upstream,
            &fallback(),
            None,
            false,
            None,
        )
    }

    fn grouped_attempt(
        &mut self,
        definition: &TableDefOrQueryDef,
        schema: &Arc<ProjectRowSchema>,
    ) -> Arc<ProjectAggregateGroupedCandidateAttempt> {
        _build_project_grouped_schema_attempt(
            &mut self.b.ast,
            definition,
            schema,
            &self.upstream,
            &fallback(),
            None,
            false,
            None,
        )
    }

    fn own(&mut self) -> Arc<ProjectAggregateGroupedSchemaFinalization> {
        let (definition, schema) = (self.definition.clone(), Arc::clone(&self.schema));
        self.finalize(&definition, &schema)
    }
}

/// `_unknown_state(reason)`.
fn unknown_state(reason: Reason) -> ProjectRelationRowSchemaState {
    ProjectRelationRowSchemaState {
        status: Status::Unknown,
        schema: Some(Arc::new(ProjectRowSchema {
            fields: IndexMap::new(),
            is_unknown: true,
        })),
        reason,
    }
}

/// `_assert_unknown_empty(finalization, reason)`.
fn assert_unknown_empty(finalization: &ProjectAggregateGroupedSchemaFinalization, reason: Reason) {
    assert_eq!(*finalization.state, unknown_state(reason));
    let schema = finalization.state.schema.as_ref().expect("a schema");
    assert!(schema.is_unknown);
    assert!(schema.fields.is_empty());
    assert!(finalization.aggregate_result_facts.is_empty());
}

fn state(status: Status, reason: Reason) -> Arc<ProjectRelationRowSchemaState> {
    Arc::new(ProjectRelationRowSchemaState {
        status,
        schema: None,
        reason,
    })
}

fn attempt_of(
    facts: Option<_AggregateGroupedSchemaFacts>,
    failure_reason: Option<Reason>,
) -> ProjectAggregateGroupedCandidateAttempt {
    ProjectAggregateGroupedCandidateAttempt {
        facts,
        failure_reason,
        analyses: Vec::new(),
        group_projections: Vec::new(),
    }
}

fn with_fields(
    schema: &ProjectRowSchema,
    name: &str,
    change: impl FnOnce(&mut ProjectRowField),
) -> Arc<ProjectRowSchema> {
    let mut fields = schema.fields.clone();
    let mut field = (*fields[name]).clone();
    change(&mut field);
    fields[name] = Arc::new(field);
    Arc::new(ProjectRowSchema {
        fields,
        is_unknown: false,
    })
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

fn grouped_candidate(
    finalization: &ProjectAggregateGroupedSchemaFinalization,
) -> Arc<ProjectGroupedSchemaFacts> {
    match &finalization.candidate {
        Some(Candidate::ProjectGroupedSchemaFacts(candidate)) => Arc::clone(candidate),
        _ => panic!("not grouped facts"),
    }
}

/// `ProjectAggregateGroupedSchemaFinalization(state, facts, _construction=attempt(...))`.
fn construct(
    finalization: &ProjectAggregateGroupedSchemaFinalization,
    candidate: Arc<ProjectGroupedSchemaFacts>,
    projections: Vec<(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
        ProjectAnyGroupKeyFact,
    )>,
) -> Result<ProjectAggregateGroupedSchemaFinalization, pyvalue::PyError> {
    let construction = ProjectAggregateGroupedCandidateAttempt {
        facts: Some(_AggregateGroupedSchemaFacts::ProjectGroupedSchemaFacts(
            candidate,
        )),
        failure_reason: None,
        analyses: finalization.analyses.clone(),
        group_projections: projections,
    };
    construction.__post_init__()?;
    ProjectAggregateGroupedSchemaFinalization::new(
        Arc::clone(&finalization.state),
        finalization.aggregate_result_facts.clone(),
        Some(&construction),
    )
}

/// tests/test_semantic_aggregate_grouped_finalization.py::test_structured_attempt_is_frozen_slots_exactly_one_and_preserves_facts
///
/// type-enforced: slots and frozen assignment (struct fields), and a `str` failure reason
/// (`Option<ProjectRelationRowSchemaReason>`).
#[test]
fn test_structured_attempt_is_frozen_slots_exactly_one_and_preserves_facts() {
    let mut i = inputs(
        "fin_attempt",
        "query candidate:\n    from users\n    select:\n        total = count()\n",
    );
    let (definition, schema) = (i.definition.clone(), Arc::clone(&i.schema));
    let facts = build_project_aggregate_schema_facts(
        &mut i.b.ast,
        &definition,
        &schema,
        &i.upstream,
        &fallback(),
    )
    .expect("facts");
    let wrapped = || {
        Some(_AggregateGroupedSchemaFacts::ProjectAggregateSchemaFacts(
            Arc::clone(&facts),
        ))
    };
    let success = attempt_of(wrapped(), None);
    success.__post_init__().expect("success");
    let failure = attempt_of(None, Some(Reason::InvalidAggregateOrGroupedOutput));
    failure.__post_init__().expect("failure");
    assert!(failure.analyses.is_empty() && failure.group_projections.is_empty());
    assert!(success.failure_reason.is_none());
    assert!(failure.facts.is_none());
    assert_py_err!(
        attempt_of(None, None).__post_init__(),
        ValueError,
        "exactly one"
    );
    assert_py_err!(
        attempt_of(wrapped(), Some(Reason::InvalidAggregateOrGroupedOutput)).__post_init__(),
        ValueError,
        "exactly one"
    );
    for finalization_only in [Reason::DirectSourceConcrete, Reason::DuplicateOutputName] {
        assert_py_err!(
            attempt_of(None, Some(finalization_only)).__post_init__(),
            ValueError,
            "invalid failure reason"
        );
    }
    let again = build_project_aggregate_schema_facts(
        &mut i.b.ast,
        &definition,
        &schema,
        &i.upstream,
        &fallback(),
    );
    assert_eq!(again.as_deref(), Some(&*facts));
    let attempt = i.aggregate_attempt(&definition, &schema);
    let Some(_AggregateGroupedSchemaFacts::ProjectAggregateSchemaFacts(attempted)) = &attempt.facts
    else {
        panic!("aggregate facts")
    };
    assert_eq!(**attempted, *facts);
    assert!(attempt.failure_reason.is_none());
}

/// tests/test_semantic_aggregate_grouped_finalization.py::test_finalization_carrier_is_frozen_defensive_and_schema_fact_atomic
///
/// type-enforced: slots, frozen assignment and the read-only `aggregate_result_facts` (an owned
/// `IndexMap`); `argument_value_types` is an owned `IndexMap` too.
#[test]
fn test_finalization_carrier_is_frozen_defensive_and_schema_fact_atomic() {
    let mut i = inputs(
        "fin_carrier",
        "query candidate:\n    from users\n    select:\n        total = sum(amount)\n        rows = count()\n",
    );
    let finalization = i.own();
    assert_eq!(finalization.state.status, Status::Concrete);
    let schema = finalization.state.schema.clone().expect("a schema");
    assert_eq!(schema.fields.keys().collect::<Vec<_>>(), ["total", "rows"]);
    assert_eq!(
        finalization
            .aggregate_result_facts
            .keys()
            .collect::<Vec<_>>(),
        ["total", "rows"]
    );
    let Some(Candidate::ProjectAggregateSchemaFacts(candidate)) = &finalization.candidate else {
        panic!("aggregate facts")
    };
    assert_eq!(finalization.analyses.len(), 2);
    for analysis in &finalization.analyses {
        assert_eq!(analysis.definition, i.definition);
        assert!(Arc::ptr_eq(&analysis.input_schema, &i.schema));
        assert!(Arc::ptr_eq(
            analysis.let_scope.input_schema.as_ref().expect("a schema"),
            &i.schema
        ));
        assert!(Arc::ptr_eq(&analysis.upstream_symbol, &i.upstream));
        assert!(Arc::ptr_eq(
            &analysis.field,
            &candidate.selected_results[&analysis.item].field
        ));
        let ast = &i.b.ast;
        let copied = Arc::new((*i.schema).clone());
        assert_py_err!(
            replace!(&**analysis => ast; input_schema = copied),
            ValueError,
            "context"
        );
    }
    assert!(
        candidate
            .selected_results
            .values()
            .all(|value| Arc::ptr_eq(&schema.fields[&value.field.name], &value.field))
    );
    let copied = ProjectAggregateGroupedSchemaFinalization::new(
        Arc::clone(&finalization.state),
        finalization.aggregate_result_facts.clone(),
        None,
    )
    .expect("copied");
    assert_eq!(
        copied.aggregate_result_facts.keys().collect::<Vec<_>>(),
        ["total", "rows"]
    );
    let derived = replace!(&*finalization;
        state = Arc::new(unknown_state(Reason::UpstreamUnknown)),
        aggregate_result_facts = IndexMap::new(),
        candidate = None,
        analyses = Vec::new(),
        group_projections = Vec::new(),
    )
    .expect("derived");
    assert!(derived.candidate.is_none());
    assert!(derived.analyses.is_empty() && derived.group_projections.is_empty());
    let unknown = Arc::new(unknown_state(Reason::UnavailableAggregateOrGroupedFact));
    let deferred = state(Status::Deferred, Reason::AggregateOrGroupedDeferred);
    let blocked = state(Status::Blocked, Reason::ConflictingAggregateOrGroupedFacts);
    for state in [&unknown, &deferred, &blocked] {
        let empty = ProjectAggregateGroupedSchemaFinalization::new(
            Arc::clone(state),
            IndexMap::new(),
            None,
        )
        .expect("an empty finalization");
        assert!(empty.aggregate_result_facts.is_empty());
    }
    let facts = &finalization.aggregate_result_facts;
    let one_fact = IndexMap::from([("total".to_owned(), facts["total"].clone())]);
    let wrong = IndexMap::from([("wrong".to_owned(), facts["total"].clone())]);
    for (state, facts) in [
        (&finalization.state, one_fact),
        (&unknown, facts.clone()),
        (&deferred, facts.clone()),
        (&finalization.state, wrong),
    ] {
        assert_py_err!(
            ProjectAggregateGroupedSchemaFinalization::new(Arc::clone(state), facts, None),
            ValueError
        );
    }
    let mut grouped = inputs(
        "fin_carrier_grouped",
        "query candidate:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\n",
    );
    let grouped = grouped.own();
    let key_field = Arc::clone(&grouped.state.schema.as_ref().expect("a schema").fields["status"]);
    let key_only = Arc::new(ProjectRelationRowSchemaState {
        status: Status::Concrete,
        schema: Some(Arc::new(ProjectRowSchema {
            fields: IndexMap::from([("status".to_owned(), key_field)]),
            is_unknown: false,
        })),
        reason: Reason::DirectSourceConcrete,
    });
    assert_py_err!(
        ProjectAggregateGroupedSchemaFinalization::new(key_only, IndexMap::new(), None),
        ValueError
    );
}

/// tests/test_semantic_aggregate_grouped_finalization.py::test_grouped_expression_let_unknown_key_nullability_and_relation_upstream
#[test]
fn test_grouped_expression_let_unknown_key_nullability_and_relation_upstream() {
    for relation_kind in ["table", "query"] {
        let mut i = inputs(
            &format!("fin_grouped_let_{relation_kind}"),
            &format!(
                "table base:\n    from users\n    select:\n        status\n        region\n        amount\n        tax\n{relation_kind} candidate:\n    from base\n    let gross = amount + tax\n    group by:\n        region\n    select:\n        region\n        expression = sum(amount + tax)\n        selected_let = sum(gross)\n"
            ),
        );
        let base = i.b.derived("base");
        assert!(Arc::ptr_eq(
            &i.schema,
            &i.b.model().relation_row_schemas[&base]
        ));
        let unknown_key = with_fields(&i.schema, "region", |field| field.nullability = N::Unknown);
        let definition = i.definition.clone();
        let finalization = i.finalize(&definition, &unknown_key);
        let group_key_attempt = _build_project_group_key_schema_attempt(
            &i.b.ast,
            &definition,
            &unknown_key,
            &i.upstream,
            &fallback(),
            None,
            false,
        );
        let grouped_attempt = i.grouped_attempt(&definition, &unknown_key);
        assert!(group_key_attempt.facts.is_some() && group_key_attempt.failure_reason.is_none());
        assert!(grouped_attempt.failure_reason.is_none());
        let Some(_AggregateGroupedSchemaFacts::ProjectGroupedSchemaFacts(attempted)) =
            &grouped_attempt.facts
        else {
            panic!("grouped facts")
        };
        let wrapper = build_project_grouped_schema_facts(
            &mut i.b.ast,
            &definition,
            &unknown_key,
            &i.upstream,
            &fallback(),
        )
        .expect("grouped facts");
        assert_eq!(*wrapper, **attempted);
        let state = &finalization.state;
        assert_eq!(state.status, Status::Concrete);
        assert_eq!(state.reason, Reason::RelationUpstreamConcrete);
        let schema = state.schema.as_ref().expect("a schema");
        assert_eq!(
            schema.fields.keys().collect::<Vec<_>>(),
            ["region", "expression", "selected_let"]
        );
        assert_eq!(schema.fields["region"].nullability, N::Unknown);
        assert_eq!(schema.fields["region"].result_role, R::GroupKey);
        assert_eq!(
            finalization
                .aggregate_result_facts
                .keys()
                .collect::<Vec<_>>(),
            ["expression", "selected_let"]
        );
        use pietto_project_core::_project::model::ProjectAnyAggregateResultFact as F;
        assert!(
            finalization
                .aggregate_result_facts
                .values()
                .all(|fact| match fact {
                    F::ProjectAggregateResultFact(fact) => fact.grouped,
                    F::ProjectAggregateCompositionResultFact(fact) => fact.grouped,
                })
        );
    }
}

/// tests/test_semantic_aggregate_grouped_finalization.py::test_unavailable_and_invalid_failures_are_not_inferred_from_wrapper_none
#[test]
fn test_unavailable_and_invalid_failures_are_not_inferred_from_wrapper_none() {
    let mut unavailable = inputs(
        "fin_unavailable",
        "query candidate:\n    from users\n    select:\n        total = sum(amount)\n",
    );
    let unknown_fields = with_fields(&unavailable.schema, "amount", |field| {
        field.resolved_type = unknown_type();
        field.nullability = N::Unknown;
    });
    let definition = unavailable.definition.clone();
    let finalization = unavailable.finalize(&definition, &unknown_fields);
    let attempt = unavailable.aggregate_attempt(&definition, &unknown_fields);
    assert!(attempt.facts.is_none());
    assert_eq!(
        attempt.failure_reason,
        Some(Reason::UnavailableAggregateOrGroupedFact)
    );
    assert_unknown_empty(&finalization, Reason::UnavailableAggregateOrGroupedFact);
    for (name, relation) in [
        (
            "fin_invalid",
            "query candidate:\n    from users\n    select:\n        count()\n",
        ),
        (
            "fin_invalid_let",
            "query candidate:\n    from users\n    let gross = sum(amount)\n    select:\n        total = count()\n",
        ),
    ] {
        let mut invalid = inputs(name, relation);
        let (definition, schema) = (invalid.definition.clone(), Arc::clone(&invalid.schema));
        assert!(
            build_project_aggregate_schema_facts(
                &mut invalid.b.ast,
                &definition,
                &schema,
                &invalid.upstream,
                &fallback()
            )
            .is_none()
        );
        let attempt = invalid.aggregate_attempt(&definition, &schema);
        assert!(attempt.facts.is_none());
        assert_eq!(
            attempt.failure_reason,
            Some(Reason::InvalidAggregateOrGroupedOutput)
        );
        assert_unknown_empty(&invalid.own(), Reason::InvalidAggregateOrGroupedOutput);
    }
    let finalizer = function_source(
        SOURCE,
        "build_project_aggregate_grouped_schema_finalization",
    );
    assert!(!finalizer.contains("build_project_aggregate_schema_facts("));
    assert!(!finalizer.contains("build_project_grouped_schema_facts("));
    assert!(!finalizer.contains("catch_unwind"));
}

/// tests/test_semantic_aggregate_grouped_finalization.py::test_unknown_aggregate_result_nullability_is_unavailable
///
/// inject (stub): Python stubs `semantic_projection_aggregate_result_value_type` to return an
/// `Int` of UNKNOWN nullability for `sum(amount)`. Rust has no monkeypatching; the same value
/// reaches the same consumer from a real input: a grouped `first(...)` carries its argument's
/// nullability through (`semantic_aggregate_result_value_type`, `ordered_value_result`), so an
/// argument field of UNKNOWN nullability yields an UNKNOWN result value, which the attempt and
/// the finalization refuse as unavailable. The same input with a known nullability is concrete.
#[test]
fn test_unknown_aggregate_result_nullability_is_unavailable() {
    let mut i = inputs(
        "fin_unknown_result",
        "query candidate:\n    from users\n    group by:\n        status\n    select:\n        status\n        latest = first(amount, order by created_at)\n",
    );
    let definition = i.definition.clone();
    let schema = Arc::clone(&i.schema);
    let control = i.grouped_attempt(&definition, &schema);
    assert!(control.facts.is_some(), "{:?}", control.failure_reason);
    let unknown = with_fields(&i.schema, "amount", |field| field.nullability = N::Unknown);
    let attempt = i.grouped_attempt(&definition, &unknown);
    assert!(attempt.facts.is_none());
    assert_eq!(
        attempt.failure_reason,
        Some(Reason::UnavailableAggregateOrGroupedFact)
    );
    let finalization = i.finalize(&definition, &unknown);
    assert_unknown_empty(&finalization, Reason::UnavailableAggregateOrGroupedFact);
}

/// tests/test_semantic_aggregate_grouped_finalization.py::test_explicit_future_family_and_controlled_conflict_keep_distinct_reasons
#[test]
fn test_explicit_future_family_and_controlled_conflict_keep_distinct_reasons() {
    for (name, relation) in [
        (
            "fin_deferred",
            "query candidate:\n    from users\n    select:\n        future = min(amount % tax)\n",
        ),
        (
            "fin_deferred_let",
            "query candidate:\n    from users\n    let chosen = amount\n    select:\n        future = min(chosen)\n",
        ),
    ] {
        let mut i = inputs(name, relation);
        let (definition, schema) = (i.definition.clone(), Arc::clone(&i.schema));
        let attempt = i.aggregate_attempt(&definition, &schema);
        assert!(attempt.facts.is_none());
        assert_eq!(
            attempt.failure_reason,
            Some(Reason::AggregateOrGroupedDeferred)
        );
        let deferred = i.own();
        assert_eq!(
            deferred.state,
            state(Status::Deferred, Reason::AggregateOrGroupedDeferred)
        );
        assert!(deferred.aggregate_result_facts.is_empty());
    }
    let mut i = inputs(
        "fin_conflict",
        "query candidate:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\n",
    );
    let (definition, schema) = (i.definition.clone(), Arc::clone(&i.schema));
    let aggregate_item = select_items(&i.b.ast, &definition)[1];
    let conflicting = with_select_items(
        &mut i.b.ast,
        &definition,
        vec![aggregate_item, aggregate_item],
    );
    let attempt = i.grouped_attempt(&conflicting, &schema);
    assert!(attempt.facts.is_none());
    assert_eq!(
        attempt.failure_reason,
        Some(Reason::ConflictingAggregateOrGroupedFacts)
    );
    let blocked = i.finalize(&conflicting, &schema);
    assert_eq!(
        blocked.state,
        state(Status::Blocked, Reason::ConflictingAggregateOrGroupedFacts)
    );
    assert!(blocked.aggregate_result_facts.is_empty());
}

/// tests/test_semantic_aggregate_grouped_finalization.py::test_attempt_reason_precedence_is_independent_of_selected_source_order
#[test]
fn test_attempt_reason_precedence_is_independent_of_selected_source_order() {
    let mut i = inputs(
        "fin_precedence",
        "query candidate:\n    from users\n    select:\n        count()\n        total = sum(amount)\n",
    );
    let definition = i.definition.clone();
    let unavailable = with_fields(&i.schema, "amount", |field| {
        field.resolved_type = unknown_type()
    });
    let items = select_items(&i.b.ast, &definition);
    for order in [items.clone(), items.iter().rev().copied().collect()] {
        let reordered = with_select_items(&mut i.b.ast, &definition, order);
        let attempt = i.aggregate_attempt(&reordered, &unavailable);
        assert!(attempt.facts.is_none());
        assert_eq!(
            attempt.failure_reason,
            Some(Reason::InvalidAggregateOrGroupedOutput)
        );
        assert_unknown_empty(
            &i.finalize(&reordered, &unavailable),
            Reason::InvalidAggregateOrGroupedOutput,
        );
    }
    let mut grouped = inputs(
        "fin_precedence_grouped",
        "query candidate:\n    from users\n    group by:\n        status\n        users.status\n    select:\n        status\n        count()\n",
    );
    let (definition, schema) = (grouped.definition.clone(), Arc::clone(&grouped.schema));
    let attempt = grouped.grouped_attempt(&definition, &schema);
    assert!(attempt.facts.is_none());
    assert_eq!(
        attempt.failure_reason,
        Some(Reason::InvalidAggregateOrGroupedOutput)
    );
    assert_unknown_empty(&grouped.own(), Reason::InvalidAggregateOrGroupedOutput);
}

/// tests/test_semantic_aggregate_grouped_finalization.py::test_finalization_does_not_swallow_arbitrary_value_error
///
/// inject (fault): Python replaces `_build_project_aggregate_schema_attempt` with one that
/// raises an arbitrary `ValueError` and expects it out of the finalizer. Rust raises a builder's
/// `ValueError` as a panic; the finalizer and its candidate step catch none (no `catch_unwind`,
/// the static witness, as the Python file's own "except ValueError" source check), and an
/// attempt's real `ValueError` panic (the grouped builder on a relation without GROUP BY, the one
/// builder `ValueError` a caller can provoke) reaches the caller unchanged.
#[test]
fn test_finalization_does_not_swallow_arbitrary_value_error() {
    for name in [
        "build_project_aggregate_grouped_schema_finalization",
        "_finalize_project_aggregate_grouped_candidate",
    ] {
        assert!(
            !function_source(SOURCE, name).contains("catch_unwind"),
            "{name}"
        );
    }
    let mut i = inputs(
        "fin_no_swallow",
        "query candidate:\n    from users\n    select:\n        total = count()\n",
    );
    let (definition, schema) = (i.definition.clone(), Arc::clone(&i.schema));
    assert_py_err!(
        crate::forge::py_panic(|| i.grouped_attempt(&definition, &schema)),
        ValueError,
        "^Project grouped schema facts require GROUP BY$"
    );
}

/// tests/test_semantic_aggregate_grouped_finalization.py::test_each_selected_group_key_binds_exactly_one_group_projection
#[test]
fn test_each_selected_group_key_binds_exactly_one_group_projection() {
    for selected in ["key", "status"] {
        let mut i = inputs(
            &format!("fin_projection_{selected}"),
            &format!(
                "query candidate:\n    from users\n    let key = status\n    group by status, region\n    select:\n        {selected}\n        region\n        rows = count()\n"
            ),
        );
        let finalization = i.own();
        assert_eq!(finalization.state.status, Status::Concrete);
        let candidate = grouped_candidate(&finalization);
        let [(item, key), (region_item, region_key)] = &finalization.group_projections[..] else {
            panic!("two projections")
        };
        assert_eq!(candidate.selected_results[item].field.name, selected);
        assert_eq!(
            (key.field_identity(), region_key.field_identity()),
            ("status".to_owned(), "region".to_owned())
        );
        let expected: IndexMap<_, _> = if selected == "key" {
            IndexMap::from([(*item, "status".to_owned())])
        } else {
            IndexMap::new()
        };
        assert_eq!(candidate.selected_key_identities, expected);
        for (projections, message) in [
            (vec![], "one group projection"),
            (
                vec![(*item, key.clone()), (*item, key.clone())],
                "one group projection",
            ),
            (
                vec![(*item, region_key.clone()), (*region_item, key.clone())],
                "exact candidate key",
            ),
            // Rust only (mutant M2): the duplicate with the other key still projected, so the
            // refusal is the duplicate's, not the other selected key's missing projection.
            (
                vec![
                    (*item, key.clone()),
                    (*item, key.clone()),
                    (*region_item, region_key.clone()),
                ],
                "one group projection",
            ),
        ] {
            assert_py_err!(
                construct(&finalization, Arc::clone(&candidate), projections),
                ValueError,
                message
            );
        }
    }
}

/// tests/test_semantic_aggregate_grouped_finalization.py::test_a_selected_let_name_binds_its_own_key_among_look_alike_keys
#[test]
fn test_a_selected_let_name_binds_its_own_key_among_look_alike_keys() {
    let mut i = inputs(
        "fin_look_alike",
        "table base:\n    from users\n    select:\n        amount\n        a = amount + 1\n        b = amount + 2\nquery candidate:\n    from base\n    let k = a\n    group by a, b\n    select:\n        k\n        rows = count()\n",
    );
    let finalization = i.own();
    assert_eq!(finalization.state.status, Status::Concrete);
    let candidate = grouped_candidate(&finalization);
    let [(item, key)] = &finalization.group_projections[..] else {
        panic!("one projection")
    };
    let others: Vec<_> = candidate
        .group_keys
        .iter()
        .filter(|fact| !fact.is(key))
        .cloned()
        .collect();
    let [other] = &others[..] else {
        panic!("one other key")
    };
    assert_eq!(
        (key.field_identity(), other.field_identity()),
        ("a".to_owned(), "b".to_owned())
    );
    assert_eq!(
        candidate.selected_key_identities,
        IndexMap::from([(*item, "a".to_owned())])
    );
    let (mine, theirs) = (key.key_field(), other.key_field());
    assert_eq!(
        (&mine.resolved_type, mine.nullability, mine.field_def),
        (&theirs.resolved_type, theirs.nullability, theirs.field_def)
    );
    // The facts take the name only with the identity of the key it renames, though the other
    // key's field looks the same.
    let keys = build_project_group_key_schema_facts(
        &i.b.ast,
        &i.definition,
        &i.schema,
        &i.upstream,
        &fallback(),
    )
    .expect("group-key facts");
    assert_eq!(
        keys.selected_key_identities,
        IndexMap::from([(*item, "a".to_owned())])
    );
    let ast = &i.b.ast;
    assert_py_err!(
        replace!(&*keys => ast; selected_key_identities = IndexMap::new()),
        ValueError,
        "resolved group-key identity"
    );
    assert_py_err!(
        replace!(&*candidate => ast; selected_key_identities = IndexMap::new()),
        ValueError,
        "resolved group-key identity"
    );
    let to_b = Arc::new(replace!(&*candidate => ast; selected_key_identities = IndexMap::from([(*item, "b".to_owned())])).expect("to b"));
    for (facts, projections) in [
        (Arc::clone(&candidate), vec![(*item, other.clone())]),
        (to_b, vec![(*item, key.clone())]),
    ] {
        assert_py_err!(
            construct(&finalization, facts, projections),
            ValueError,
            "exact candidate key"
        );
    }
}

//! Check output provenance, completion membership and retained row domains.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _completed_outputs, _derived_definition, _distinct_global_input, _output_type,
    _selected_type_sources, _table_or_query, _validate_distinct_order_proofs,
    _validate_distinct_projection, _window_output_value_type, Arc, Ast, Expr,
    ProjectCompletedOutputField, ProjectCompletedOutputSource, ProjectCompletedRowDomainKind,
    ProjectConcreteEffectiveOutputEntry, ProjectEffectiveOutputCompletionEntry,
    ProjectEffectiveOutputEntry, ProjectFinalOutputRoot, ProjectGroupedRowDomainBasis,
    ProjectJoinedAggregationMode, ProjectJoinedAnyGroupKey, ProjectNoJoinScalarStatus,
    ProjectPreservedRowDomainAuthority, ProjectRelationOrderItem, ProjectRelationOrderSource,
    project_row_field_to_semantic_value_type,
};

/// `ProjectEffectiveJoinInputAuthority.validate` over its two init fields. A completed SELECT
/// entry's `__post_init__` and DISTINCT projection checks are not replayed: its only
/// constructor ran them over the same frozen fields and arena.
pub(super) fn _validate_effective_input(
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    entry: &ProjectConcreteEffectiveOutputEntry,
) {
    use ProjectConcreteEffectiveOutputEntry as Entry;
    let entries = completion.find_owner(&entry.owner());
    let base = match entry {
        Entry::ProjectExistingEffectiveOutput(existing) => {
            ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(Arc::clone(existing))
        }
        _ => entry.completion_entry().base_entry(),
    };
    assert!(
        entries.len() == 1 && entries[0] == base,
        "ValueError: Effective input is detached from the exact completion snapshot."
    );
    match entry {
        Entry::ProjectCompletedSetOutput(output) => output.validate(),
        Entry::ProjectCompletedValuesOutput(output) => output.validate(),
        Entry::ProjectExistingEffectiveOutput(output) => output.__post_init__(),
        Entry::ProjectCompletedEffectiveOutput(_) => {}
    }
}

/// `ProjectEffectiveJoinInputAuthority.field_parts` after its `validate`.
pub fn _field_parts(
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    entry: &ProjectConcreteEffectiveOutputEntry,
) -> Vec<(
    Arc<crate::_project::model::ProjectModuleRowFieldIdentity>,
    Arc<crate::_project::model::ProjectRowField>,
    crate::py::Witness,
)> {
    use ProjectConcreteEffectiveOutputEntry as Entry;
    // `original` is the member itself.
    match entry {
        Entry::ProjectExistingEffectiveOutput(existing) => existing
            .properties
            .fields
            .iter()
            .map(|member| {
                (
                    crate::_project::project_joined_row_semantics::_canonical_field(
                        &completion.plan.attribution,
                        &existing.properties,
                        member,
                    ),
                    Arc::clone(&member.evidence),
                    crate::py::Witness::of(member),
                )
            })
            .collect(),
        Entry::ProjectCompletedEffectiveOutput(output) => output
            .fields
            .iter()
            .map(|member| {
                (
                    Arc::clone(&member.identity),
                    Arc::clone(&member.field),
                    crate::py::Witness::of(member),
                )
            })
            .collect(),
        Entry::ProjectCompletedSetOutput(output) => output
            .fields
            .iter()
            .map(|member| {
                (
                    Arc::clone(&member.identity),
                    Arc::clone(&member.field),
                    crate::py::Witness::of(member),
                )
            })
            .collect(),
        Entry::ProjectCompletedValuesOutput(output) => output
            .fields
            .iter()
            .map(|member| {
                (
                    Arc::clone(&member.identity),
                    Arc::clone(&member.field),
                    crate::py::Witness::of(member),
                )
            })
            .collect(),
    }
}

/// py: `_project/project_final_outputs.py:2975`
pub fn _validate_completed_field_source(ast: &Ast, output: &Arc<ProjectCompletedOutputField>) {
    use crate::_project::model::ProjectRowResultRole as Role;
    use ProjectCompletedOutputSource as Source;
    let item_expression = ast.get(output.item).expression;
    let owner = &output.owner;
    let valid = match &output.source {
        Source::ProjectConcreteJoinedNamespaceExpression(source) => {
            Arc::ptr_eq(&source.namespace.binding_environment.ledger.owner, owner)
                && source.expression == item_expression
                && output.result_role == Role::OrdinaryRowValue
        }
        Source::ProjectJoinedStageOutputOccurrence(source) => {
            let expected_role = if source.role
                == crate::_project::project_joined_aggregation::ProjectJoinedStageOutputRole::GroupKey
            {
                Role::GroupKey
            } else {
                Role::AggregateResult
            };
            Arc::ptr_eq(&source.input_filter.entry.owner, owner)
                && source.selected_output_ordinal == output.selected_output_ordinal
                && source.item == output.item
                && source.output_name == output.output_name
                && output.result_role == expected_role
        }
        Source::ProjectSelectedWindowResultBinding(source) => {
            Arc::ptr_eq(
                &source
                    .computation
                    .input_namespace
                    .aggregation
                    .input_filter
                    .entry
                    .owner,
                owner,
            ) && source.selected_output_ordinal == output.selected_output_ordinal
                && source.item == output.item
                && source.output_name == output.output_name
                && output.result_role == Role::WindowResult
        }
        Source::ProjectNoJoinScalarExpression(source) => {
            Arc::ptr_eq(&source.owner, owner)
                && source.expression == item_expression
                && source.status == ProjectNoJoinScalarStatus::Concrete
                && output.result_role == Role::OrdinaryRowValue
        }
        Source::ProjectNoJoinGroupedOutput(source) => {
            Arc::ptr_eq(&source.select_fact, &output.select_fact)
                && Arc::ptr_eq(&source.field, &output.field)
                && _table_or_query(&_derived_definition(owner)) == source.readiness.definition
        }
        Source::ProjectModuleCollectReadFact(source) => {
            // The one Collect read of this SELECT item types its nested output.
            Arc::ptr_eq(&source.read.read.owner, owner)
                && Expr::CollectRelationExpr(source.expression(ast)) == item_expression
                && source
                    .resolved_type()
                    .is_some_and(|resolved| *output.field.resolved_type == *resolved)
                && output.field.nullability
                    == crate::_project::model::ProjectRowFieldNullability::NonNull
                && output.result_role == Role::OrdinaryRowValue
        }
        Source::ProjectModuleNestedCarryFact(source) => {
            Arc::ptr_eq(&source.owner, owner)
                && Arc::ptr_eq(&source.select_fact, &output.select_fact)
                && Arc::ptr_eq(&source.output_field, &output.field)
                && output.result_role == Role::OrdinaryRowValue
        }
        Source::ProjectModuleWindowOutputFact(source) => {
            Arc::ptr_eq(&source.owner, owner)
                && source.selected_output_ordinal == output.selected_output_ordinal
                && source.item == output.item
                && source.output_name.as_deref() == Some(output.output_name.as_str())
                && source.status
                    == crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus::Concrete
                && output.result_role == Role::WindowResult
        }
    };
    assert!(
        valid,
        "ValueError: Completed field source must retain exact owner occurrence."
    );
}

/// py: `_project/project_final_outputs.py:3049`
pub fn _validate_relation_order_source(ast: &Ast, output: &Arc<ProjectRelationOrderItem>) {
    use ProjectRelationOrderSource as Source;
    let owner = &output.owner;
    let name = match output.expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.as_str()),
        _ => None,
    };
    let valid = match &output.source {
        Source::ProjectModuleSelectFact(source) => {
            Arc::ptr_eq(&source.owner, owner)
                && name.is_some()
                && source.output_name.as_deref() == name
                && source.aggregate_result_fact.is_none()
        }
        Source::ProjectConcreteJoinedNamespaceExpression(source) => {
            Arc::ptr_eq(&source.namespace.binding_environment.ledger.owner, owner)
                && source.expression == output.expression
                && Arc::ptr_eq(&source.value_type, &output.value_type)
        }
        Source::ProjectJoinedWindowInputBinding(source) => {
            Arc::ptr_eq(&source.aggregation.input_filter.entry.owner, owner)
                && name == Some(source.name.as_str())
                && Arc::ptr_eq(&source.value_type, &output.value_type)
        }
        Source::ProjectSelectedWindowResultBinding(source) => {
            Arc::ptr_eq(
                &source
                    .computation
                    .input_namespace
                    .aggregation
                    .input_filter
                    .entry
                    .owner,
                owner,
            ) && name == Some(source.output_name.as_str())
                && Arc::ptr_eq(&source.value_type, &output.value_type)
        }
        Source::ProjectNoJoinScalarExpression(source) => {
            Arc::ptr_eq(&source.owner, owner)
                && source.expression == output.expression
                && source.status == ProjectNoJoinScalarStatus::Concrete
                && source
                    .value_type
                    .as_ref()
                    .is_some_and(|value_type| Arc::ptr_eq(value_type, &output.value_type))
        }
        Source::ProjectModuleClauseDependencyFact(source) => {
            Arc::ptr_eq(&source.owner, owner)
                && source.role
                    == crate::_project::module_semantic_fact_preservation::ProjectModuleFactOccurrenceRole::GroupedOrder
                && source.source_occurrence
                    == crate::py::GroupByItemOrOrderItemOrNameExprOrCallExpr::OrderItem(output.item)
                && source.target_fields.len() == 1
                && *project_row_field_to_semantic_value_type(
                    &source.target_fields[0],
                    source.target_fields[0].nullability,
                    false,
                ) == *output.value_type
        }
        Source::ProjectModuleWindowOutputFact(source) => {
            Arc::ptr_eq(&source.owner, owner)
                && name.is_some()
                && source.output_name.as_deref() == name
                && Arc::ptr_eq(&_window_output_value_type(source), &output.value_type)
        }
    };
    assert!(
        valid,
        "ValueError: Relation order source must retain exact owner evidence."
    );
}

/// py: `_project/project_final_outputs.py:3248`
pub fn _entry_row_domain(
    entry: &ProjectConcreteEffectiveOutputEntry,
) -> ProjectPreservedRowDomainAuthority {
    use ProjectConcreteEffectiveOutputEntry as Entry;
    use ProjectPreservedRowDomainAuthority as Authority;
    match entry {
        Entry::ProjectCompletedEffectiveOutput(entry) => {
            Authority::ProjectCompletedRowDomain(Arc::clone(&entry.row_domain))
        }
        Entry::ProjectCompletedSetOutput(entry) => {
            Authority::ProjectCompletedRowDomain(Arc::clone(&entry.row_domain))
        }
        Entry::ProjectCompletedValuesOutput(entry) => {
            Authority::ProjectCompletedRowDomain(Arc::clone(&entry.row_domain))
        }
        Entry::ProjectExistingEffectiveOutput(entry) => {
            Authority::ProjectIRProvidedIntrinsicGrain(Arc::clone(&entry.properties.grain))
        }
    }
}

/// py: `_project/project_final_outputs.py:3265` (`item is retained` pairwise;
/// `==` on these Arcs and union enums is Python identity).
pub fn _same_objects<T: PartialEq>(actual: &[T], expected: &[T]) -> bool {
    actual == expected
}

/// py: `_project/project_final_outputs.py:3271`
pub fn _is_exact_member<T: PartialEq>(value: &T, retained: &[T]) -> bool {
    retained.contains(value)
}

impl PartialEq for ProjectPreservedRowDomainAuthority {
    /// Python identity.
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::ProjectIRProvidedIntrinsicGrain(a),
                Self::ProjectIRProvidedIntrinsicGrain(b),
            ) => Arc::ptr_eq(a, b),
            (Self::ProjectCompletedRowDomain(a), Self::ProjectCompletedRowDomain(b)) => {
                Arc::ptr_eq(a, b)
            }
            _ => false,
        }
    }
}

/// py: `_project/project_final_outputs.py:3275`
pub fn _validate_projection_domain(
    owner: &Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    base_entry: &ProjectEffectiveOutputEntry,
    root: &ProjectFinalOutputRoot,
    domain: &Arc<super::ProjectCompletedRowDomain>,
) {
    use ProjectGroupedRowDomainBasis as Basis;
    let (mode, valid_root, grouped_basis, preserved) = match root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
            let aggregation = &root.window_stage.input_aggregation;
            let grouped_basis: Vec<Basis> = aggregation
                .group_keys
                .iter()
                .map(|key| match key {
                    ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key) => {
                        Basis::ProjectJoinedGroupKeyOccurrence(Arc::clone(key))
                    }
                    ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(key) => {
                        Basis::ProjectJoinedComputedGroupKeyOccurrence(Arc::clone(key))
                    }
                })
                .collect();
            (
                aggregation.mode,
                Arc::ptr_eq(&aggregation.input_filter.entry.owner, owner)
                    && *base_entry
                        == ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(Arc::clone(
                            &aggregation.input_filter.entry,
                        )),
                grouped_basis,
                ProjectPreservedRowDomainAuthority::ProjectIRProvidedIntrinsicGrain(
                    root.preservation.intrinsic_grain(),
                ),
            )
        }
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
            let grouped_basis = root
                .aggregate_readiness
                .iter()
                .flat_map(|readiness| &readiness.dependency_facts)
                .filter(|fact| {
                    fact.kind
                        == crate::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind::GroupKeyInput
                })
                .map(|fact| Basis::ProjectRelationClauseDependencyFact(Arc::clone(fact)))
                .collect();
            (
                root.mode,
                Arc::ptr_eq(&root.owner, owner) && root.base_entry == *base_entry,
                grouped_basis,
                _entry_row_domain(&root.upstream_entry),
            )
        }
    };
    assert!(
        valid_root,
        "ValueError: Completed output root must retain the exact owner/base entry."
    );
    let valid_domain = match mode {
        ProjectJoinedAggregationMode::Absent => {
            domain.kind == ProjectCompletedRowDomainKind::Preserved
                && domain.preserved.as_ref() == Some(&preserved)
                && domain.grouped_basis.is_empty()
        }
        ProjectJoinedAggregationMode::Grouped => {
            domain.kind == ProjectCompletedRowDomainKind::Grouped
                && domain.preserved.is_none()
                && _same_objects(&domain.grouped_basis, &grouped_basis)
        }
        _ => {
            domain.kind == ProjectCompletedRowDomainKind::Global
                && domain.preserved.is_none()
                && domain.grouped_basis.is_empty()
        }
    };
    assert!(
        valid_domain,
        "ValueError: Completed output row domain must match its exact stage root."
    );
}

/// py: `_project/project_final_outputs.py:3331`
pub fn _validate_completed_output_root(
    ast: &Ast,
    output: &Arc<super::ProjectCompletedEffectiveOutput>,
) {
    let root = &output.root;
    let mut domain = &output.row_domain;
    let distinct = domain.distinct.as_ref();
    assert!(
        derived!(ast, &_derived_definition(&output.owner), distinct_clause).is_none()
            == distinct.is_none(),
        "ValueError: Completed output cannot erase authored DISTINCT."
    );
    if let Some(distinct) = distinct {
        assert!(
            distinct.root == *root
                && _same_objects(&distinct.fields, &output.fields)
                && Arc::ptr_eq(&distinct.owner, &output.owner),
            "ValueError: DISTINCT cannot substitute an alternate projection/root."
        );
        assert!(
            distinct.ordering == output.ordering,
            "ValueError: DISTINCT cannot substitute another ORDER root."
        );
        assert!(
            distinct.global_input == _distinct_global_input(ast, root, &distinct.input_domain),
            "ValueError: DISTINCT must retain exact input cardinality posture."
        );
        _validate_distinct_projection(ast, root, &output.fields);
        _validate_distinct_order_proofs(ast, distinct);
        domain = &distinct.input_domain;
    }
    _validate_projection_domain(&output.owner, &output.base_entry, root, domain);
    _validate_completed_output_sources(output);
    for selected in &output.fields {
        assert!(
            _same_objects(
                &selected.type_sources,
                &_selected_type_sources(ast, &output.root, selected)
            ),
            "ValueError: Completed SELECT type images lost their exact input fields."
        );
    }
}

/// py: `_project/project_final_outputs.py:3364`
pub fn _validate_completed_output_sources(output: &Arc<super::ProjectCompletedEffectiveOutput>) {
    assert!(
        output
            .fields
            .iter()
            .all(|field| _completed_field_source_is_rooted(&field.source, &output.root)),
        "ValueError: Completed field source must retain its exact entry root."
    );
    assert!(
        output.ordering.as_ref().is_none_or(|ordering| ordering
            .items
            .iter()
            .all(|item| _relation_order_source_is_rooted(item, &output.fields, &output.root))),
        "ValueError: Relation ORDER source must retain its exact entry root."
    );
}

/// py: `_project/project_final_outputs.py:3379`
pub fn _completed_field_source_is_rooted(
    source: &ProjectCompletedOutputSource,
    root: &ProjectFinalOutputRoot,
) -> bool {
    use ProjectCompletedOutputSource as Source;
    match (source, root) {
        (Source::ProjectModuleCollectReadFact(source), _) => {
            let owner = match root {
                ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
                    &root.window_stage.input_aggregation.input_filter.entry.owner
                }
                ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => &root.owner,
            };
            Arc::ptr_eq(&source.read.read.owner, owner)
        }
        (
            Source::ProjectModuleNestedCarryFact(source),
            ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root),
        ) => {
            let input_filter = &root.window_stage.input_aggregation.input_filter;
            Arc::ptr_eq(&source.owner, &input_filter.entry.owner)
                && source
                    .namespace
                    .as_ref()
                    .is_some_and(|namespace| Arc::ptr_eq(namespace, &input_filter.namespace))
        }
        (
            Source::ProjectModuleNestedCarryFact(source),
            ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root),
        ) => Arc::ptr_eq(&source.owner, &root.owner) && source.namespace.is_none(),
        (_, ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root)) => {
            let stage = &root.window_stage;
            let aggregation = &stage.input_aggregation;
            match source {
                Source::ProjectConcreteJoinedNamespaceExpression(source) => {
                    Arc::ptr_eq(&source.namespace, &aggregation.input_filter.namespace)
                }
                Source::ProjectJoinedStageOutputOccurrence(source) => {
                    _is_exact_member(source, &aggregation.stage_outputs)
                }
                Source::ProjectSelectedWindowResultBinding(source) => {
                    _is_exact_member(source, &stage.selected_results)
                }
                _ => false,
            }
        }
        (_, ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root)) => match source {
            Source::ProjectNoJoinScalarExpression(source) => {
                Arc::ptr_eq(&source.input_schema, &root.input_schema)
                    && Arc::ptr_eq(&source.let_scope, &root.let_scope)
            }
            Source::ProjectNoJoinGroupedOutput(source) => root
                .aggregate_readiness
                .as_ref()
                .is_some_and(|readiness| Arc::ptr_eq(&source.readiness, readiness)),
            Source::ProjectModuleWindowOutputFact(source) => {
                _is_exact_member(source, &root.window_outputs)
            }
            _ => false,
        },
    }
}

/// py: `_project/project_final_outputs.py:3421`
pub fn _relation_order_source_is_rooted(
    item: &ProjectRelationOrderItem,
    fields: &[Arc<ProjectCompletedOutputField>],
    root: &ProjectFinalOutputRoot,
) -> bool {
    use ProjectRelationOrderSource as Source;
    let source = &item.source;
    if let Source::ProjectModuleSelectFact(source) = source {
        return _completed_outputs(fields).iter().any(|(fact, field)| {
            Arc::ptr_eq(fact, source) && *_output_type(field) == *item.value_type
        });
    }
    match root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
            let stage = &root.window_stage;
            match source {
                Source::ProjectConcreteJoinedNamespaceExpression(source) => Arc::ptr_eq(
                    &source.namespace,
                    &stage.input_aggregation.input_filter.namespace,
                ),
                Source::ProjectJoinedWindowInputBinding(source) => {
                    _is_exact_member(source, &stage.pre_window.bindings)
                }
                Source::ProjectSelectedWindowResultBinding(source) => {
                    _is_exact_member(source, &stage.selected_results)
                }
                _ => false,
            }
        }
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => match source {
            Source::ProjectNoJoinScalarExpression(source) => {
                Arc::ptr_eq(&source.input_schema, &root.input_schema)
                    && Arc::ptr_eq(&source.let_scope, &root.let_scope)
            }
            Source::ProjectModuleClauseDependencyFact(source) => {
                _is_exact_member(source, &root.clause_dependencies)
            }
            Source::ProjectModuleWindowOutputFact(source) => {
                _is_exact_member(source, &root.window_outputs)
            }
            _ => false,
        },
    }
}

/// py: `_project/project_final_outputs.py:3448`
pub fn _entry_replay_root(
    entry: &ProjectEffectiveOutputCompletionEntry,
) -> Option<Arc<super::ProjectNoJoinReplayRoot>> {
    match entry {
        ProjectEffectiveOutputCompletionEntry::ProjectCompletedEffectiveOutput(entry) => {
            match &entry.root {
                ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
                    Some(Arc::clone(&root.replay_root))
                }
                ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_) => None,
            }
        }
        ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputCompletionTerminal(entry) => {
            entry.replay_root.clone()
        }
        _ => None,
    }
}

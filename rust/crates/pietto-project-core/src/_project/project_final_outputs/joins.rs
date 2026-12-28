//! Resolve grouped and scalar producers, JOIN consumers and their row domains.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _DerivedRelation, _complete_joined_output, _complete_no_join_output, _semantic_facts,
    _stage_aggregation, Arc, Ast, Definition, DefinitionOrValuesRelationDefEtcab6652,
    ProjectCompletedOutputField, ProjectCompletedOutputSource, ProjectCompletedRowDomain,
    ProjectCompletedRowDomainKind, ProjectEffectiveOutputCompletionEntry,
    ProjectEffectiveOutputCompletionTerminal, ProjectEffectiveOutputEntry, ProjectFinalOutputRoot,
    ProjectGroupedRowDomainBasis, ProjectJoinedAggregationMode, ProjectJoinedAnyGroupKey,
    ProjectNoJoinQualifyKind, ProjectPreservedRowDomainAuthority,
};

/// py: `_project/project_final_outputs.py:2516`
///
/// The GROUP BY basis item that one selected grouped output projects, or
/// None. A joined grouped output names its key; a replayed one is the key that
/// its select item projects in the grouped finalization, as the query-block IR
/// reads it, so a field, `x = id`, a `let` name that renames the field and the
/// `let` of a computed key all select that key.
pub(super) fn _selected_group_basis(
    root: &ProjectFinalOutputRoot,
    domain: &ProjectCompletedRowDomain,
    selected: &ProjectCompletedOutputField,
) -> Option<ProjectGroupedRowDomainBasis> {
    match &selected.source {
        ProjectCompletedOutputSource::ProjectJoinedStageOutputOccurrence(source) => {
            source.group_key.as_ref().map(|key| match key {
                ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key) => {
                    ProjectGroupedRowDomainBasis::ProjectJoinedGroupKeyOccurrence(Arc::clone(key))
                }
                ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(key) => {
                    ProjectGroupedRowDomainBasis::ProjectJoinedComputedGroupKeyOccurrence(
                        Arc::clone(key),
                    )
                }
            })
        }
        ProjectCompletedOutputSource::ProjectNoJoinGroupedOutput(source)
            if selected.result_role == crate::_project::model::ProjectRowResultRole::GroupKey
                && matches!(root, ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_)) =>
        {
            let projected: Vec<_> = source
                .readiness
                .finalization
                .group_projections
                .iter()
                .filter(|(item, _)| *item == selected.item)
                .map(|(_, key)| key)
                .collect();
            let [projected] = projected[..] else {
                return None;
            };
            let item = crate::_project::project_ir_relational_properties::group_key_item(projected);
            let field = projected.key_field();
            let matches: Vec<_> = domain
                .grouped_basis
                .iter()
                .filter(|basis| matches!(basis,
                    ProjectGroupedRowDomainBasis::ProjectRelationClauseDependencyFact(fact)
                        if matches!(fact.source_occurrence,
                            crate::py::GroupByItemOrExpressionOrOrderItem::GroupByItem(source) if source == item)
                            && Arc::ptr_eq(&fact.target_field, &field)))
                .collect();
            match matches[..] {
                [found] => Some(found.clone()),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Python `a is b` on two grouped-basis members.
pub(super) fn _same_basis(
    a: &ProjectGroupedRowDomainBasis,
    b: &ProjectGroupedRowDomainBasis,
) -> bool {
    use ProjectGroupedRowDomainBasis as Basis;
    match (a, b) {
        (Basis::ProjectJoinedGroupKeyOccurrence(a), Basis::ProjectJoinedGroupKeyOccurrence(b)) => {
            Arc::ptr_eq(a, b)
        }
        (
            Basis::ProjectJoinedComputedGroupKeyOccurrence(a),
            Basis::ProjectJoinedComputedGroupKeyOccurrence(b),
        ) => Arc::ptr_eq(a, b),
        (
            Basis::ProjectRelationClauseDependencyFact(a),
            Basis::ProjectRelationClauseDependencyFact(b),
        ) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_final_outputs.py:5388`
pub fn _joined_row_domain(
    result: &Arc<crate::_project::project_joined_qualify::ProjectConcreteJoinedQualify>,
) -> Arc<ProjectCompletedRowDomain> {
    use crate::_project::project_joined_aggregation::{
        ProjectJoinedAggregationMode as Mode, ProjectJoinedAnyGroupKey as Key,
    };
    use ProjectCompletedRowDomainKind as Kind;
    let aggregation = &result.window_stage.input_aggregation;
    match aggregation.mode {
        Mode::Absent => ProjectCompletedRowDomain::new(
            Kind::Preserved,
            None,
            None,
            Some(
                ProjectPreservedRowDomainAuthority::ProjectIRProvidedIntrinsicGrain(
                    result.preservation.intrinsic_grain(),
                ),
            ),
            Vec::new(),
        ),
        Mode::Global => ProjectCompletedRowDomain::new(Kind::Global, None, None, None, Vec::new()),
        Mode::Grouped => ProjectCompletedRowDomain::new(
            Kind::Grouped,
            None,
            None,
            None,
            aggregation
                .group_keys
                .iter()
                .map(|key| match key {
                    Key::ProjectJoinedGroupKeyOccurrence(key) => {
                        ProjectGroupedRowDomainBasis::ProjectJoinedGroupKeyOccurrence(Arc::clone(
                            key,
                        ))
                    }
                    Key::ProjectJoinedComputedGroupKeyOccurrence(key) => {
                        ProjectGroupedRowDomainBasis::ProjectJoinedComputedGroupKeyOccurrence(
                            Arc::clone(key),
                        )
                    }
                })
                .collect(),
        ),
    }
}

/// `result.window_stage.input_aggregation.input_filter` of a refused joined
/// QUALIFY, None when its aggregation keeps no filter.
pub(super) fn _row_filter_of(
    result: &crate::_project::project_joined_qualify::ProjectNonConcreteJoinedQualify,
) -> Option<crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult> {
    use crate::_project::project_joined_aggregation::ProjectJoinedAggregationResult as Aggregation;
    use crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult as Filter;
    match _stage_aggregation(&result.window_stage) {
        Aggregation::ProjectConcreteJoinedAggregation(aggregation) => Some(
            Filter::ProjectConcreteJoinedRowFilter(Arc::clone(&aggregation.input_filter)),
        ),
        Aggregation::ProjectNonConcreteJoinedAggregation(aggregation) => {
            Some(aggregation.input_filter.clone())
        }
    }
}

/// py: `_twin_output`: the relation completed from `row_filter`, a filter of
/// its refused WHERE's or `let:` clause's twin over `current`, for the
/// diagnostics of its later stages only: its own terminal keeps the refusal
/// and emits nothing. Only a terminal is kept (see `twin`).
pub(super) fn _twin_output(
    ast: &mut Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    base_entry: &Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
    row_filter: crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult,
    current: Arc<crate::_project::project_joined_row_semantics::ProjectConcreteJoinedRowSemantics>,
) -> Result<Option<Arc<ProjectEffectiveOutputCompletionTerminal>>, pyvalue::PyError> {
    use crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 as Finished;
    let filters = crate::_project::project_joined_row_filter::ProjectJoinedRowFilterSet::new(
        Arc::clone(completion),
        vec![row_filter],
        Some(current),
    );
    let tail = crate::_project::project_joined_qualify::build_project_joined_tail(ast, &filters)?;
    Ok(
        match _complete_joined_output(ast, completion, base_entry, &tail.results[0])? {
            Finished::ProjectEffectiveOutputCompletionTerminal(terminal) => Some(terminal),
            Finished::ProjectCompletedEffectiveOutput(_) => None,
        },
    )
}

/// py: `joined_let_twin`: `_let_twin_output` of a historical joined terminal.
pub fn joined_let_twin(
    ast: &mut Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    entry: &ProjectEffectiveOutputCompletionEntry,
) -> Result<Option<Arc<ProjectEffectiveOutputCompletionTerminal>>, pyvalue::PyError> {
    use crate::_project::project_completion::ProjectJoinedCompletionReadiness as Readiness;
    use crate::_project::project_joined_row_semantics::ProjectJoinedRowSemanticsResult as Semantics;
    let ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputTerminal(entry) = entry else {
        return Ok(None);
    };
    let Some(Readiness::ProjectJoinedRowSemanticsResult(
        Semantics::ProjectNonConcreteJoinedRowSemantics(semantics),
    )) = &entry.joined_completion
    else {
        return Ok(None);
    };
    _let_twin_output(ast, completion, entry, semantics)
}

/// py: `_let_twin_output`: `_twin_output` past a refused `let:` clause
/// (`refused_let_twin`); None when the joined row has no concrete lineage
/// either.
pub(super) fn _let_twin_output(
    ast: &mut Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    base_entry: &Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
    semantics: &crate::_project::project_joined_row_semantics::ProjectNonConcreteJoinedRowSemantics,
) -> Result<Option<Arc<ProjectEffectiveOutputCompletionTerminal>>, pyvalue::PyError> {
    use crate::_project::project_joined_row_semantics::ProjectJoinedRowSemanticsResult as Semantics;
    use crate::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult as Namespaces;
    let Namespaces::ProjectNonConcreteJoinedLetNamespaces(namespaces) = &semantics.namespaces
    else {
        return Ok(None);
    };
    let twin = crate::_project::project_scalar_namespaces::refused_let_twin(ast, namespaces);
    let Semantics::ProjectConcreteJoinedRowSemantics(twin) =
        crate::_project::project_joined_row_semantics::build_project_joined_row_semantics(
            &Namespaces::ProjectConcreteJoinedLetNamespaces(twin),
            &semantics.attribution,
        )
    else {
        return Ok(None);
    };
    let row_filter = crate::_project::project_joined_row_filter::build_project_joined_row_filter(
        ast,
        completion,
        base_entry,
        Some(&twin),
    );
    _twin_output(ast, completion, base_entry, row_filter, twin)
}

/// py: `_project/project_final_outputs.py:7720`
pub fn _joined_consumer(
    ast: &Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> bool {
    completion.dependencies.iter().any(|dependency| {
        Arc::ptr_eq(&dependency.target, owner)
            && match &dependency.consumer.definition {
                DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
                    !ast.get(*id).join_clauses.is_empty()
                }
                DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
                    !ast.get(*id).join_clauses.is_empty()
                }
                _ => false,
            }
    })
}

/// py: `_project/project_final_outputs.py:7738`
pub fn _promoted_scalar_producer(
    ast: &mut Ast,
    predicate_catalog: &Arc<
        crate::_project::project_relationship_predicates::ProjectRelationshipPredicateCatalog,
    >,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    base_entry: &Arc<crate::_project::project_completion::ProjectExistingEffectiveOutput>,
    upstream: &ProjectEffectiveOutputCompletionEntry,
) -> Option<
    crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2,
> {
    let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: itself
    use crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadinessStatus as ReadinessStatus;
    use crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 as Finished;
    use crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Analysis;
    use ProjectCompletedOutputSource as Source;
    use ProjectEffectiveOutputCompletionEntry as Upstream;
    let definition = match &base_entry.owner.definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
            _DerivedRelation::TableDef(*id)
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
            _DerivedRelation::QueryDef(*id)
        }
        _ => return None,
    };
    if !derived!(ast, &definition, join_clauses).is_empty() {
        return None;
    }
    let upstream = match upstream {
        Upstream::ProjectExistingEffectiveOutput(_)
        | Upstream::ProjectCompletedEffectiveOutput(_)
        | Upstream::ProjectCompletedSetOutput(_) => upstream.concrete()?,
        _ => return None,
    };
    let lineages = completion.plan.attribution.find_row_lineage(
        &crate::_project::module_attribution::_declaration_identity(&base_entry.owner),
    );
    // An absent or ambiguous lineage is not an evidenced non-concrete lineage.
    if lineages.len() != 1
        || lineages[0].status == crate::_project::model::ProjectRelationRowSchemaStatus::Concrete
    {
        return None;
    }
    let resolution = _semantic_facts(completion, &base_entry.owner)
        .resolution
        .clone()?;
    if base_entry.dependencies.len() != 1
        || !matches!(
            &base_entry.dependencies[0].evidence,
            crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c::ProjectResolvedModuleRelationReference(item)
                if Arc::ptr_eq(item, &resolution)
        )
        || !Arc::ptr_eq(&base_entry.dependencies[0].target, &upstream.owner())
    {
        return None;
    }
    let replay = match _complete_no_join_output(
        ast,
        predicate_catalog,
        completion,
        &ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(Arc::clone(base_entry)),
        &upstream,
        &[],
    ) {
        Finished::ProjectEffectiveOutputCompletionTerminal(terminal) => {
            return _joined_consumer(ast, completion, &base_entry.owner)
                .then_some(Finished::ProjectEffectiveOutputCompletionTerminal(terminal));
        }
        Finished::ProjectCompletedEffectiveOutput(replay) => replay,
    };
    // Hidden and unselected later-stage values count: a scalar-looking select list
    // does not prove the body introduces no window or QUALIFY stage.
    let ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) = &replay.root else {
        return None;
    };
    let qualify = &root.qualify;
    let admitted = |admit: &dyn Fn(&Source) -> bool| {
        !replay.fields.is_empty() && replay.fields.iter().all(|item| admit(&item.source))
    };
    if !root.window_outputs.is_empty() || qualify.kind != ProjectNoJoinQualifyKind::Absent {
        // A completed window or QUALIFY body transports its own window results:
        // admitted only concrete, and only where an authored JOIN consumes this producer.
        if !qualify.concrete()
            || qualify.hidden_attempts.iter().any(|attempt| {
                !matches!(
                    attempt.analysis,
                    Some(
                        Analysis::WindowComputationAnalysis(_)
                            | Analysis::AggregateWindowComputation(_)
                    )
                )
            })
            || !_joined_consumer(ast, completion, &base_entry.owner)
        {
            return None;
        }
        return admitted(&|source| {
            matches!(
                source,
                Source::ProjectNoJoinScalarExpression(_)
                    | Source::ProjectNoJoinGroupedOutput(_)
                    | Source::ProjectModuleWindowOutputFact(_)
                    | Source::ProjectModuleCollectReadFact(_)
                    | Source::ProjectModuleNestedCarryFact(_)
            )
        })
        .then_some(Finished::ProjectCompletedEffectiveOutput(replay));
    }
    if !qualify.selected_windows.is_empty() || !qualify.hidden_attempts.is_empty() {
        return None;
    }
    let fields_admitted = if root.mode == ProjectJoinedAggregationMode::Absent {
        if root.aggregate_readiness.is_some() {
            return None;
        }
        // A Collect read or carried nested field is an ordinary selected value.
        admitted(&|source| {
            matches!(
                source,
                Source::ProjectNoJoinScalarExpression(_)
                    | Source::ProjectModuleCollectReadFact(_)
                    | Source::ProjectModuleNestedCarryFact(_)
            )
        })
    } else {
        // A grouped or global result needs its own concrete readiness and an authored
        // JOIN that consumes this producer.
        if root
            .aggregate_readiness
            .as_ref()
            .is_none_or(|readiness| readiness.status != ReadinessStatus::Concrete)
            || !_joined_consumer(ast, completion, &base_entry.owner)
        {
            return None;
        }
        admitted(&|source| matches!(source, Source::ProjectNoJoinGroupedOutput(_)))
    };
    fields_admitted.then_some(Finished::ProjectCompletedEffectiveOutput(replay))
}

/// The joined row filter of a joined QUALIFY result: its terminal entry and joined
/// semantics (`result.window_stage.input_aggregation.input_filter`).
fn _result_filter(
    result: &crate::_project::project_joined_qualify::ProjectJoinedQualifyResult,
) -> (
    Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
    Arc<crate::_project::project_joined_row_semantics::ProjectConcreteJoinedRowSemantics>,
) {
    use crate::_project::project_joined_aggregation::ProjectJoinedAggregationResult as Aggregation;
    use crate::_project::project_joined_qualify::ProjectJoinedQualifyResult as Qualify;
    use crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult as Filter;
    let aggregation = match result {
        Qualify::ProjectConcreteJoinedQualify(result) => {
            Aggregation::ProjectConcreteJoinedAggregation(Arc::clone(
                &result.window_stage.input_aggregation,
            ))
        }
        Qualify::ProjectNonConcreteJoinedQualify(result) => {
            _stage_aggregation(&result.window_stage)
        }
    };
    match aggregation {
        Aggregation::ProjectConcreteJoinedAggregation(aggregation) => (
            Arc::clone(&aggregation.input_filter.entry),
            Arc::clone(&aggregation.input_filter.joined_semantics),
        ),
        Aggregation::ProjectNonConcreteJoinedAggregation(aggregation) => {
            match &aggregation.input_filter {
                Filter::ProjectConcreteJoinedRowFilter(filter) => (
                    Arc::clone(&filter.entry),
                    Arc::clone(&filter.joined_semantics),
                ),
                Filter::ProjectNonConcreteJoinedRowFilter(filter) => (
                    Arc::clone(&filter.entry),
                    Arc::clone(&filter.joined_semantics),
                ),
            }
        }
    }
}

/// py: `_project/project_final_outputs.py:7870`
pub fn _joined_result_owner(
    result: &crate::_project::project_joined_qualify::ProjectJoinedQualifyResult,
) -> Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence> {
    Arc::clone(&_result_filter(result).0.owner)
}

/// py: `_project/project_final_outputs.py:7876`
///
/// A joined row source is always a current one in this crate's types.
pub fn _current_region_for_result(
    result: &crate::_project::project_joined_qualify::ProjectJoinedQualifyResult,
) -> Option<Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>> {
    Some(Arc::clone(&_result_filter(result).1.row_source().region))
}

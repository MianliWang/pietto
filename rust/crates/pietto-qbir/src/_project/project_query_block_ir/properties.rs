//! Propagate grain, value classes and keys through grouped and rebound rows.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _PendingEntry, _PendingValues, _aggregate_basis_values, _direct_source_position,
    _fragment_row_outputs, _joined_input_sources, _preserved_query_fields, Arc,
    ProjectGrainOriginKind, ProjectIRAggregateGroupKey, ProjectIRLogicalOperatorKind,
    ProjectIRQueryBlockAggregateEvaluationContext, ProjectIRQueryBlockAggregateOperator,
    ProjectIRQueryBlockAggregateSemanticBasis, ProjectIRQueryBlockCardinality,
    ProjectIRQueryBlockEntry, ProjectIRQueryBlockGrainOrigin,
    ProjectIRQueryBlockGrainOriginExtension, ProjectIRQueryBlockInputRowOutput,
    ProjectIRQueryBlockOperatorEvidence, ProjectIRQueryBlockOperatorExtensionKind,
    ProjectIRQueryBlockOperatorKind, ProjectIRQueryBlockOutputEffect,
    ProjectIRQueryBlockRelationOrdering, ProjectIRQueryBlockResultProperties,
    ProjectIRQueryBlockRowDomainOrigin, ProjectIRQueryBlockRowOutput,
    ProjectIRQueryBlockSemanticFieldSource, ProjectJoinedAggregationMode,
    ProjectJoinedRowMultiplicity, PyError, PyId, extension_as, value_error,
};

/// py: `_project/project_query_block_ir.py:3609`
pub fn _grain_origin_extension(
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    pending_by_owner: &indexmap::IndexMap<
        usize,
        crate::_project::project_query_block_ir::_PendingEntry,
    >,
) -> Result<
    std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOriginExtension,
    >,
    PyError,
> {
    use crate::py::ProjectDistinctGrainOriginOrProjectSetGrainOrigin as G;
    use crate::py::ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671 as O;
    use pietto_project_core::_project::project_grain::ProjectGroupedGrainFactorIdentity;
    let scheduled: Vec<&_PendingEntry> = completed
        .effective_outputs
        .schedule
        .iter()
        .map(|owner| &pending_by_owner[&owner.py_id()])
        .collect();
    let mut origins: Vec<O> = Vec::new();
    for pending in &scheduled {
        let contexts = match pending {
            _PendingEntry::PendingRebound(p) => &p.aggregate_contexts,
            _PendingEntry::PendingCompleted(p) => &p.aggregate_contexts,
            _ => continue,
        };
        for context in contexts {
            let (kind, factor) = if context.mode == ProjectJoinedAggregationMode::Grouped {
                (
                    ProjectGrainOriginKind::GroupedResult,
                    Some(ProjectGroupedGrainFactorIdentity::new(
                        context.grouped_owner(),
                        context.operator.node().r#ref.clone(),
                        context.clone(),
                    )),
                )
            } else {
                (ProjectGrainOriginKind::GlobalAggregate, None)
            };
            let origin = ProjectIRQueryBlockGrainOrigin {
                kind,
                context: context.clone(),
                factor,
            };
            origin.__post_init__()?;
            origins.push(O::ProjectIRQueryBlockGrainOrigin(Arc::new(origin)));
        }
    }
    for pending in &scheduled {
        if let _PendingEntry::PendingCompleted(p) = pending {
            for operator in &p.operators {
                if let ProjectIRQueryBlockOperatorEvidence::ProjectIRDistinctComparison(
                    comparison,
                ) = &operator.evidence
                {
                    let origin = ProjectIRQueryBlockRowDomainOrigin {
                        occurrence: operator.clone(),
                        origin: G::ProjectDistinctGrainOrigin(comparison.semantic.origin.clone()),
                    };
                    origin.__post_init__()?;
                    origins.push(O::ProjectIRQueryBlockRowDomainOrigin(Arc::new(origin)));
                }
            }
        }
    }
    for pending in &scheduled {
        if let _PendingEntry::PendingSet(p) = pending {
            let Some(origin) = &p.semantic_entry.row_domain.set_origin else {
                return Err(value_error(
                    "Set IR requires its retained row-domain origin.",
                ));
            };
            let origin = ProjectIRQueryBlockRowDomainOrigin {
                occurrence: p.operator.clone(),
                origin: G::ProjectSetGrainOrigin(origin.clone()),
            };
            origin.__post_init__()?;
            origins.push(O::ProjectIRQueryBlockRowDomainOrigin(Arc::new(origin)));
        }
    }
    origins.sort_by_key(|item| match item {
        O::ProjectIRQueryBlockGrainOrigin(o) => o.operator().r#ref.position,
        O::ProjectIRQueryBlockRowDomainOrigin(o) => o.operator().r#ref.position,
    });
    let extension = ProjectIRQueryBlockGrainOriginExtension {
        base: completed.verification.root.base_relational.origins.clone(),
        origins,
    };
    extension.__post_init__()?;
    Ok(Arc::new(extension))
}

/// py: `_project/project_query_block_ir.py:3670`
pub fn _origin_for_context(
    origins: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOriginExtension,
    >,
    context: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
    >,
) -> Result<
    std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOrigin>,
    PyError,
> {
    use crate::py::ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671 as O;
    let matches: Vec<_> = origins
        .origins
        .iter()
        .filter_map(|item| match item {
            O::ProjectIRQueryBlockGrainOrigin(o) if Arc::ptr_eq(&o.context, context) => Some(o),
            _ => None,
        })
        .collect();
    let [origin] = matches.as_slice() else {
        return Err(value_error(
            "Aggregate context requires one exact new grain origin.",
        ));
    };
    Ok((*origin).clone())
}

pub(super) type _Properties =
    Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>;
pub(super) type _ValueClass =
    Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass>;
type _Images = indexmap::IndexMap<_ValueClass, Option<_ValueClass>>;

/// py: `_project/project_query_block_ir.py:3684`
pub fn _nested_field_positions(
    properties: &std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
) -> std::collections::BTreeSet<i64> {
    use pietto_project_core::_project::model::ProjectResolvedTypeKind;
    properties
        .fields
        .iter()
        .filter(|item| item.evidence.resolved_type.kind == ProjectResolvedTypeKind::NestedRelation)
        .map(|item| item.field_position)
        .collect()
}

/// py: `_project/project_query_block_ir.py:3696`
pub fn _class_for_position(
    properties: &std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    position: i64,
) -> Result<
    std::sync::Arc<
        pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass,
    >,
    PyError,
> {
    let matches: Vec<_> = properties
        .value_classes
        .iter()
        .filter(|value_class| {
            value_class
                .members
                .iter()
                .any(|m| m.field_position == position)
        })
        .collect();
    let [value_class] = matches.as_slice() else {
        return Err(value_error(
            "Field position requires one exact value class.",
        ));
    };
    Ok((*value_class).clone())
}

/// `(key.item, key.key_field)` of either group-key fact.
fn _group_key_fact_parts(
    key: &pietto_project_core::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact,
) -> (
    pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem>,
    Arc<pietto_project_core::_project::model::ProjectRowField>,
) {
    use pietto_project_core::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact as K;
    match key {
        K::ProjectGroupKeyFact(fact) => (fact.item, fact.key_field()),
        K::ProjectComputedGroupKeyFact(fact) => (fact.item, fact.key_field.clone()),
    }
}

/// `type(fact.target_occurrence) is ProjectComputedGroupKeyFact`.
fn _is_computed_key(
    fact: &pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyFact,
) -> bool {
    use pietto_project_core::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact as K;
    use pietto_project_core::py::ProjectAnyGroupKeyFactOrSelectItem as T;
    matches!(
        &fact.target_occurrence,
        T::ProjectAnyGroupKeyFact(K::ProjectComputedGroupKeyFact(_))
    )
}

/// py: `_project/project_query_block_ir.py:3710`
pub fn _group_input_classes(
    context: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
    >,
    incoming: &std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    join_prefix: Option<
        &std::sync::Arc<
            crate::_project::project_query_block_ir_algebra::ProjectIRComposedJoinPrefix,
        >,
    >,
) -> Result<
    Vec<
        std::sync::Arc<
            pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass,
        >,
    >,
    PyError,
>{
    use ProjectIRQueryBlockAggregateSemanticBasis as Basis;
    use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleFactOccurrenceRole;
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as Rel;
    use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAnyGroupKey;
    let mut positions: Vec<i64> = Vec::new();
    match &context.semantic_basis {
        Basis::ProjectConcreteJoinedAggregation(basis) => {
            for key in &basis.group_keys {
                // A computed LET determinant names no input class: it asserts no
                // injectivity, so it never supports the reverse grain dependency.
                let ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key) = key else {
                    continue;
                };
                let joined_field = &key.field_semantics.joined_field;
                let query_output = match &incoming.output {
                    Rel::ProjectIRRelationalRowOutputExtension(e) => {
                        extension_as::<ProjectIRQueryBlockRowOutput>(e)
                    }
                    _ => None,
                };
                let matches: Vec<i64> = if let Some(output) = query_output {
                    output
                        .row_shape
                        .fields
                        .iter()
                        .filter(|field| {
                            matches!(&field.semantic_source,
                                ProjectIRQueryBlockSemanticFieldSource::ProjectJoinedRowFieldSemantics(s)
                                    if Arc::ptr_eq(s, &key.field_semantics))
                        })
                        .map(|field| field.field_position)
                        .collect()
                } else if let Some(prefix) = join_prefix {
                    let last = &prefix.final_join;
                    if !matches!(&incoming.output, Rel::ProjectIRJoinRowOutput(o) if Arc::ptr_eq(o, &last.output))
                    {
                        return Err(value_error(
                            "Grouped input must retain its exact JOIN image",
                        ));
                    }
                    let originals = &last.source.output.row_shape.fields;
                    let matches: Vec<usize> = originals
                        .iter()
                        .enumerate()
                        .filter(|(_, original)| Arc::ptr_eq(original, joined_field))
                        .map(|(i, _)| i)
                        .collect();
                    if let [i] = matches.as_slice() {
                        let original = &originals[*i];
                        let image = &last.output.row_shape.fields[*i];
                        let uses: Vec<_> = prefix
                            .joins
                            .iter()
                            .flat_map(|joined| joined.inputs.iter())
                            .filter(|value| Arc::ptr_eq(&value.source, &original.introduction_use))
                            .map(|value| &value.r#use)
                            .collect();
                        let expected_use =
                            uses.first().copied().unwrap_or(&original.introduction_use);
                        if uses.len() > 1
                            || !Arc::ptr_eq(&image.evidence, &original.evidence)
                            || !Arc::ptr_eq(&image.introduction_use, expected_use)
                        {
                            return Err(value_error(
                                "Group determinant lost its exact input-use image",
                            ));
                        }
                    }
                    matches.into_iter().map(|i| i as i64).collect()
                } else {
                    match &incoming.output {
                        Rel::ProjectIRJoinRowOutput(output) => output
                            .row_shape
                            .fields
                            .iter()
                            .enumerate()
                            .filter(|(_, member)| Arc::ptr_eq(member, joined_field))
                            .map(|(position, _)| position as i64)
                            .collect(),
                        _ => Vec::new(),
                    }
                };
                let [position] = matches.as_slice() else {
                    return Err(value_error(
                        "Joined group key requires one exact input field.",
                    ));
                };
                positions.push(*position);
            }
        }
        Basis::ProjectConcreteNoJoinReplay(_) => {
            for fact in &context.group_keys {
                let ProjectIRAggregateGroupKey::ProjectRelationClauseDependencyFact(fact) = fact
                else {
                    return Err(crate::py::type_error(
                        "Replay group key requires exact dependency evidence.",
                    ));
                };
                if _is_computed_key(fact) {
                    continue;
                }
                let matches: Vec<i64> = incoming
                    .fields
                    .iter()
                    .filter(|member| Arc::ptr_eq(&member.evidence, &fact.target_field))
                    .map(|member| member.field_position)
                    .collect();
                let [position] = matches.as_slice() else {
                    return Err(value_error(
                        "Replay group key requires one exact input field.",
                    ));
                };
                positions.push(*position);
            }
        }
        Basis::ProjectModuleRelationSemanticFacts(basis) => {
            let computed = _computed_key_fields(basis.aggregate_grouped_clause_readiness.as_ref());
            let targets = basis
                .clause_dependencies
                .iter()
                .filter(|fact| fact.role == ProjectModuleFactOccurrenceRole::GroupKey)
                .flat_map(|fact| fact.target_fields.iter())
                .filter(|target| !computed.iter().any(|field| Arc::ptr_eq(target, field)));
            for target in targets {
                let matches: Vec<i64> = incoming
                    .fields
                    .iter()
                    .filter(|member| Arc::ptr_eq(&member.evidence, target))
                    .map(|member| member.field_position)
                    .collect();
                let [position] = matches.as_slice() else {
                    return Err(value_error(
                        "Historical group key requires one exact input field.",
                    ));
                };
                positions.push(*position);
            }
        }
    }
    let mut selected: Vec<_ValueClass> = Vec::new();
    for value_class in &incoming.value_classes {
        if value_class
            .members
            .iter()
            .any(|m| positions.contains(&m.field_position))
            && !selected.contains(value_class)
        {
            selected.push(value_class.clone());
        }
    }
    Ok(selected)
}

/// py: `_project/project_query_block_ir.py:3811`
pub fn _computed_key_fields(
    readiness: Option<&std::sync::Arc<pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness>>,
) -> Vec<std::sync::Arc<pietto_project_core::_project::model::ProjectRowField>> {
    use pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind;
    let Some(readiness) = readiness else {
        return Vec::new();
    };
    readiness
        .dependency_facts
        .iter()
        .filter(|fact| {
            fact.kind == ProjectRelationClauseDependencyKind::GroupKeyInput
                && _is_computed_key(fact)
        })
        .map(|fact| fact.target_field.clone())
        .collect()
}

/// py: `_project/project_query_block_ir.py:3826`
pub fn _group_output_positions(
    output: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput,
    context: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
    >,
) -> Result<Vec<Vec<i64>>, PyError> {
    // The output positions that select each GROUP BY key, in GROUP BY order; a proper
    // projection need not expose a key.
    use ProjectIRQueryBlockAggregateSemanticBasis as Basis;
    use pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind;
    use pietto_project_core::_project::model::ProjectRowResultRole;
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as Rel;
    use pietto_project_core::py::ProjectAnyGroupKeyFactOrSelectItem as T;
    let basis = &context.semantic_basis;
    let (expected_keys, _) = _aggregate_basis_values(basis, context.mode)?;
    let same_keys = context.group_keys.len() == expected_keys.len()
        && context
            .group_keys
            .iter()
            .zip(&expected_keys)
            .all(|(a, b)| a.is(b));
    if !same_keys || expected_keys.is_empty() {
        return Err(value_error(
            "GROUPED output requires the complete exact determinant.",
        ));
    }
    let mut selected_keys: std::collections::HashMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
        usize,
    > = std::collections::HashMap::new();
    let readiness = match basis {
        Basis::ProjectConcreteJoinedAggregation(_) => None,
        Basis::ProjectConcreteNoJoinReplay(b) => Some(b.aggregate_readiness.clone()),
        Basis::ProjectModuleRelationSemanticFacts(b) => {
            Some(b.aggregate_grouped_clause_readiness.clone())
        }
    };
    if let Some(readiness) = &readiness {
        let Some(readiness) = readiness else {
            return Err(value_error(
                "GROUPED projection requires retained clause authority.",
            ));
        };
        let dependencies: Vec<_> = readiness
            .dependency_facts
            .iter()
            .filter(|fact| fact.kind == ProjectRelationClauseDependencyKind::GroupKeyInput)
            .collect();
        if dependencies.len() != expected_keys.len() {
            return Err(value_error(
                "GROUPED projection requires every determinant component.",
            ));
        }
        for (index, dependency) in dependencies.iter().enumerate() {
            let T::ProjectAnyGroupKeyFact(key) = &dependency.target_occurrence else {
                return Err(value_error(
                    "GROUPED projection requires exact group-key facts.",
                ));
            };
            let (key_item, key_field) = _group_key_fact_parts(key);
            for (item, projected_key) in &readiness.finalization.group_projections {
                let (projected_item, projected_field) = _group_key_fact_parts(projected_key);
                if projected_item != key_item || !Arc::ptr_eq(&projected_field, &key_field) {
                    continue;
                }
                if selected_keys.contains_key(item) {
                    return Err(value_error(
                        "One projection cannot stand for two group keys.",
                    ));
                }
                selected_keys.insert(*item, index);
            }
        }
    }
    let readiness = readiness.flatten();
    let query_output = match output {
        Rel::ProjectIRRelationalRowOutputExtension(e) => {
            extension_as::<ProjectIRQueryBlockRowOutput>(e)
        }
        _ => None,
    };
    let mut positions: Vec<Vec<i64>> = vec![Vec::new(); expected_keys.len()];
    for (position, (evidence, _)) in output.row_fields().into_iter().enumerate() {
        if evidence.result_role != ProjectRowResultRole::GroupKey {
            continue;
        }
        let query_field = query_output
            .as_ref()
            .map(|o| o.row_shape.fields[position].clone());
        let matches: Vec<usize> = match basis {
            Basis::ProjectConcreteJoinedAggregation(basis) => {
                let Some(row_field) = query_field else {
                    return Err(value_error(
                        "Joined grouped output requires its stage field.",
                    ));
                };
                let source = match &row_field.semantic_source {
                    ProjectIRQueryBlockSemanticFieldSource::ProjectJoinedStageOutputOccurrence(
                        s,
                    ) if basis
                        .stage_outputs
                        .iter()
                        .any(|value| Arc::ptr_eq(value, s)) =>
                    {
                        s.clone()
                    }
                    _ => {
                        return Err(value_error(
                            "Joined grouped output lost its selected occurrence.",
                        ));
                    }
                };
                let group_key = source
                    .group_key
                    .clone()
                    .map(ProjectIRAggregateGroupKey::ProjectJoinedAnyGroupKey);
                expected_keys
                    .iter()
                    .enumerate()
                    .filter(|(_, key)| group_key.as_ref().is_some_and(|g| g.is(key)))
                    .map(|(i, _)| i)
                    .collect()
            }
            Basis::ProjectConcreteNoJoinReplay(_)
            | Basis::ProjectModuleRelationSemanticFacts(_) => {
                let item = if let Basis::ProjectModuleRelationSemanticFacts(basis) = basis {
                    let selected: Vec<_> = basis
                        .select_facts
                        .iter()
                        .filter(|fact| {
                            fact.field
                                .as_ref()
                                .is_some_and(|f| Arc::ptr_eq(f, &evidence))
                        })
                        .collect();
                    let [fact] = selected.as_slice() else {
                        return Err(value_error("Grouped field requires its exact selection."));
                    };
                    fact.item
                } else {
                    let source = match query_field.as_ref().map(|f| &f.semantic_source) {
                        Some(
                            ProjectIRQueryBlockSemanticFieldSource::ProjectNoJoinGroupedOutput(s),
                        ) => s,
                        _ => {
                            return Err(value_error(
                                "Replay grouped output requires its exact source.",
                            ));
                        }
                    };
                    if !readiness
                        .as_ref()
                        .is_some_and(|r| Arc::ptr_eq(r, &source.readiness))
                    {
                        return Err(value_error("Replay grouped output has foreign readiness."));
                    }
                    source.select_fact.item
                };
                selected_keys.get(&item).copied().into_iter().collect()
            }
        };
        let [component] = matches.as_slice() else {
            return Err(value_error(
                "Grouped output must image one exact determinant component.",
            ));
        };
        positions[*component].push(position as i64);
    }
    Ok(positions)
}

/// py: `_project/project_query_block_ir.py:3952`
///
/// The input value class each GROUP BY key of a no-JOIN grouped body is a
/// one-to-one image of, its WHERE and HAVING links (`group_key_links`) and the
/// class it compares itself; None for every key of a JOIN query, which has no
/// links.
pub fn _group_key_inputs(
    ast: &pietto_ast::ast_nodes::Ast,
    context: &ProjectIRQueryBlockAggregateEvaluationContext,
    incoming: &_Properties,
) -> Result<_GroupKeyInputs, PyError> {
    use ProjectIRQueryBlockAggregateSemanticBasis as Basis;
    use pietto_project_core::_project::aggregate_grouped_clause_facts::{
        ProjectRelationClauseDependencyKind, group_key_links,
    };
    let (readiness, scope) = match &context.semantic_basis {
        Basis::ProjectConcreteJoinedAggregation(basis) => {
            return Ok((vec![None; basis.group_keys.len()], None, None));
        }
        Basis::ProjectConcreteNoJoinReplay(b) => {
            (b.aggregate_readiness.clone(), Some(b.let_scope.clone()))
        }
        Basis::ProjectModuleRelationSemanticFacts(b) => (
            b.aggregate_grouped_clause_readiness.clone(),
            b.let_scope_facts.clone(),
        ),
    };
    let Some(readiness) = readiness else {
        return Err(value_error(
            "GROUPED projection requires retained clause authority.",
        ));
    };
    let (sources, equal, constant) = group_key_links(ast, &readiness, scope.as_deref());
    let input_class = |evidence: &Arc<pietto_project_core::_project::model::ProjectRowField>| {
        incoming
            .value_classes
            .iter()
            .find(|value| {
                value
                    .members
                    .iter()
                    .any(|member| Arc::ptr_eq(&member.evidence, evidence))
            })
            .cloned()
    };
    Ok((
        sources
            .iter()
            .map(|source| source.as_ref().and_then(input_class))
            .collect(),
        Some((equal, constant)),
        Some(
            readiness
                .dependency_facts
                .iter()
                .filter(|fact| fact.kind == ProjectRelationClauseDependencyKind::GroupKeyInput)
                .map(|fact| input_class(&fact.target_field))
                .collect(),
        ),
    ))
}

/// `_group_key_inputs`' result: each key's input image class, the keys' links and
/// the class each key compares.
pub type _GroupKeyInputs = (
    Vec<Option<_ValueClass>>,
    Option<(Vec<usize>, Vec<bool>)>,
    Option<Vec<Option<_ValueClass>>>,
);

/// py: `_project/project_query_block_ir.py:3917`
pub fn _grouped_relational_properties(
    ast: &pietto_ast::ast_nodes::Ast,
    incoming: &_Properties,
    output: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput,
    context: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
    >,
    origins: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOriginExtension,
    >,
    join_prefix: Option<
        &std::sync::Arc<
            crate::_project::project_query_block_ir_algebra::ProjectIRComposedJoinPrefix,
        >,
    >,
) -> Result<_Properties, PyError> {
    let origin = _origin_for_context(origins, context)?;
    let grouped = context.mode == ProjectJoinedAggregationMode::Grouped;
    if grouped && origin.factor.is_none() {
        return Err(value_error("GROUPED output requires one exact factor."));
    }
    let (key_inputs, links, compared) = if grouped {
        _group_key_inputs(ast, context, incoming)?
    } else {
        (Vec::new(), None, None)
    };
    let (input_group_classes, key_positions) = if grouped {
        (
            _group_input_classes(context, incoming, join_prefix)?,
            _group_output_positions(output, context)?,
        )
    } else {
        (Vec::new(), Vec::new())
    };
    resolved_grouped_relational_properties(
        incoming,
        output,
        context.mode,
        origin.factor.clone().map(
            pietto_project_core::_project::project_grain::ProjectGrainFactorIdentity::ProjectGroupedGrainFactorIdentity,
        ),
        &input_group_classes,
        &key_positions,
        &key_inputs,
        pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport::GroupedContext(
            context.clone(),
        ),
        pietto_project_core::py::Witness::of(&origin),
        origins.clone(),
        links,
        compared,
        context.has_sets(ast),
    )
}

/// py: `_project/project_query_block_ir.py:3986`. `witness` is the key's first support (the
/// grouped context, or the compiled aggregate record), `origin` its second.
/// `key_positions[i]` holds the output positions that select the i-th GROUP BY key and
/// `key_inputs[i]` the input class that key compares (None for none), as
/// `grouped_key_classes` reads them.
pub fn resolved_grouped_relational_properties(
    incoming: &_Properties,
    output: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput,
    mode: ProjectJoinedAggregationMode,
    factor: Option<pietto_project_core::_project::project_grain::ProjectGrainFactorIdentity>,
    input_group_classes: &[_ValueClass],
    key_positions: &[Vec<i64>],
    key_inputs: &[Option<_ValueClass>],
    witness: pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport,
    origin: pietto_project_core::py::Witness,
    origins: Arc<dyn pietto_project_core::_project::project_grain::ProjectGrainOriginAuthority>,
    key_links: Option<(Vec<usize>, Vec<bool>)>,
    key_compared: Option<Vec<Option<_ValueClass>>>,
    several_sets: bool,
) -> Result<_Properties, PyError> {
    use pietto_project_core::_project::project_grain::{
        ProjectGrainBasisState, ProjectGrainDependencyFact, ProjectGrainDomainFactor,
        ProjectGrainFactorIdentity,
    };
    use pietto_project_core::_project::project_ir_relational_properties::{
        _field_occurrences, _key_fds, _singleton_classes, ProjectIROutputRelationalProperties,
        ProjectIRProvidedIntrinsicGrain, ProjectIRSupport, grouped_key_classes,
    };
    use pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength;
    let fields = _field_occurrences(output);
    let mut classes = _singleton_classes(output, &fields);
    let grain_witness = pietto_project_core::py::Witness::Tuple(vec![
        pietto_project_core::py::Witness::of(&incoming.grain),
        witness.witness(),
        origin.clone(),
    ]);
    let mut dependencies = incoming.grain.dependencies.clone();
    let dependency = |determinants: Vec<ProjectGrainFactorIdentity>,
                      dependents: Vec<ProjectGrainFactorIdentity>| {
        let fact = ProjectGrainDependencyFact {
            determinants,
            dependents,
            // The semantic proofs, not this replay, name the declared keys of a statement.
            relied: Default::default(),
        };
        fact.__post_init__();
        Arc::new(fact)
    };
    let (state, factors, active, keys) = if mode == ProjectJoinedAggregationMode::Grouped {
        let Some(factor) = factor else {
            return Err(value_error("GROUPED output requires one exact factor."));
        };
        let active = vec![factor];
        let mut factors = incoming.grain.factors.clone();
        factors.push(Arc::new(ProjectGrainDomainFactor {
            identity: active[0].clone(),
        }));
        if !incoming.grain.active.is_empty() && !several_sets {
            dependencies.push(dependency(incoming.grain.active.clone(), active.clone()));
            if incoming.keys.iter().any(|key| {
                key.strength == ProjectRowUniquenessStrength::Strict
                    && key
                        .determinants
                        .iter()
                        .all(|d| input_group_classes.contains(d))
            }) {
                dependencies.push(dependency(active.clone(), incoming.grain.active.clone()));
            }
        }
        // A nested GROUP BY key (D73.05) is in no value class (D-S04-3), so no
        // candidate key names its groups.
        let members: Vec<Vec<_>> = key_positions
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|position| fields[*position as usize].clone())
                    .collect()
            })
            .collect();
        let (grouped, keys) = grouped_key_classes(
            output,
            &fields,
            (!several_sets).then_some(&members[..]),
            key_inputs,
            incoming,
            &[witness, ProjectIRSupport::Opaque(origin)],
            key_links
                .as_ref()
                .map(|(equal, constant)| (&equal[..], &constant[..])),
            key_compared.as_deref(),
        );
        classes = grouped;
        (ProjectGrainBasisState::Factorized, factors, active, keys)
    } else {
        (
            ProjectGrainBasisState::Global,
            incoming.grain.factors.clone(),
            Vec::new(),
            Vec::new(),
        )
    };
    let fds = _key_fds(output, &classes, &keys, Vec::new());
    let grain = ProjectIRProvidedIntrinsicGrain::make(
        output,
        state,
        factors,
        active,
        dependencies,
        origins,
        grain_witness,
    );
    Ok(ProjectIROutputRelationalProperties::make(
        output, fields, classes, keys, fds, grain,
    ))
}

/// py: `_project/project_query_block_ir.py:4034` and its kernel
/// `resolved_imaged_relational_properties` (py 4055)
pub fn _imaged_relational_properties(
    incoming: &_Properties,
    output: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput,
    fields: Vec<Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>>,
    classes: Vec<_ValueClass>,
    images: _Images,
    operator: pietto_project_core::py::Witness,
    origins: Arc<dyn pietto_project_core::_project::project_grain::ProjectGrainOriginAuthority>,
) -> _Properties {
    use pietto_project_core::_project::project_ir_relational_properties::{
        ProjectIRProvidedIntrinsicGrain, imaged_properties,
    };
    let grain = ProjectIRProvidedIntrinsicGrain::make(
        output,
        incoming.grain.state,
        incoming.grain.factors.clone(),
        incoming.grain.active.clone(),
        incoming.grain.dependencies.clone(),
        origins,
        pietto_project_core::py::Witness::Tuple(vec![
            pietto_project_core::py::Witness::of(&incoming.grain),
            operator.clone(),
        ]),
    );
    imaged_properties(
        incoming,
        output,
        fields,
        classes,
        images,
        Some(operator),
        grain,
    )
}

/// py: `_project/project_query_block_ir.py:4093`
pub fn _query_projection_images(
    incoming: &_Properties,
    output: &std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>,
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
    fields: &[std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>],
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<(Vec<_ValueClass>, _Images), PyError> {
    use pietto_project_core::_project::project_ir_relational_properties::{
        _projection_classes_from_sources, ProjectIRRelationalRowOutput as Rel,
    };
    let input_fields = match &incoming.output {
        Rel::ProjectIRRelationalRowOutputExtension(e) => {
            match extension_as::<ProjectIRQueryBlockRowOutput>(e) {
                Some(input) => input.row_shape.fields.clone(),
                None => {
                    return Err(crate::py::type_error(
                        "Completed projection requires an exact active input row.",
                    ));
                }
            }
        }
        Rel::ProjectIRJoinRowOutput(input) => _preserved_query_fields(
            &ProjectIRQueryBlockInputRowOutput::ProjectIRJoinRowOutput(input.clone()),
            &_joined_input_sources(entry),
        )?,
        Rel::ProjectIRRelationRowOutput(_) => {
            return Err(crate::py::type_error(
                "Completed projection requires an exact active input row.",
            ));
        }
    };
    let nested = _nested_field_positions(incoming);
    let mut source_classes = Vec::new();
    for completed in &entry.fields {
        let position = _direct_source_position(entry, completed, &input_fields, ast);
        // A nested field is in no value class (D-S04-3): a nested GROUP BY
        // key's visible output images none (D73.05).
        source_classes.push(match position {
            Some(position) if !nested.contains(&position) => {
                Some(_class_for_position(incoming, position)?)
            }
            _ => None,
        });
    }
    Ok(_projection_classes_from_sources(
        incoming,
        &Rel::ProjectIRRelationalRowOutputExtension(output.clone()),
        fields,
        &source_classes,
    ))
}

/// py: `_project/project_query_block_ir.py:4135`
pub fn _context_for_operator(
    contexts: &[std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
    >],
    operator: &crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateOperator,
) -> Result<
    std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
    >,
    PyError,
> {
    let matches: Vec<_> = contexts
        .iter()
        .filter(|item| item.operator == *operator)
        .collect();
    let [context] = matches.as_slice() else {
        return Err(value_error(
            "GROUP_AGGREGATE requires one exact query-block context.",
        ));
    };
    Ok((*context).clone())
}

/// py: `_project/project_query_block_ir.py:4145`
pub fn _query_relational_properties(
    pending: &std::sync::Arc<crate::_project::project_query_block_ir::_PendingCompleted>,
    source: &_Properties,
    origins: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOriginExtension,
    >,
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<
    (
        Vec<
            std::sync::Arc<
                crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
            >,
        >,
        std::sync::Arc<
            crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
        >,
    ),
    PyError,
> {
    use ProjectIRLogicalOperatorKind as L;
    use ProjectIRQueryBlockOperatorKind as K;
    use pietto_project_core::_project::project_grain::{
        ProjectGrainFactorIdentity, ProjectRelationGrainFactorIdentity,
    };
    use pietto_project_core::_project::project_ir::_declaration_identity;
    use pietto_project_core::_project::project_ir_relational_properties::{
        _field_occurrences, _preserving_classes, ProjectIRRelationalRowOutput as Rel,
        distinct_output_grain,
    };
    use pietto_project_core::py::ProjectDistinctGrainOriginOrCompiledGrainChange as DistinctOrigin;
    let mut current = source.clone();
    let mut relation_ordering = None;
    let mut cardinality = None;
    let mut results = Vec::new();
    let mut active_properties: Option<Arc<ProjectIRQueryBlockResultProperties>> = None;
    for (operator, output) in crate::py::zip_strict(&pending.operators, &pending.row_outputs)? {
        let row_output = Rel::ProjectIRRelationalRowOutputExtension(output.clone());
        let mut relational = if operator.kind == K::ProjectIRLogicalOperatorKind(L::GroupAggregate)
        {
            let context = _context_for_operator(
                &pending.aggregate_contexts,
                &ProjectIRQueryBlockAggregateOperator::ProjectIRQueryBlockOperatorOccurrence(
                    operator.clone(),
                ),
            )?;
            _grouped_relational_properties(
                ast,
                &current,
                &row_output,
                &context,
                origins,
                pending.join_prefix.as_ref(),
            )?
        } else {
            let fields = _field_occurrences(&row_output);
            let (classes, images) = if operator.kind
                == K::ProjectIRLogicalOperatorKind(L::FinalProjection)
            {
                _query_projection_images(&current, output, &pending.semantic_entry, &fields, ast)?
            } else {
                _preserving_classes(&current, &row_output, &fields)
            };
            let relational = _imaged_relational_properties(
                &current,
                &row_output,
                fields,
                classes,
                images,
                pietto_project_core::py::Witness::of(operator),
                origins.clone(),
            );
            match &operator.evidence {
                ProjectIRQueryBlockOperatorEvidence::ProjectConcreteNoJoinReplay(root)
                    if operator.kind == K::ProjectIRLogicalOperatorKind(L::RowFilter) =>
                {
                    pietto_project_core::_project::project_ir_relational_properties::with_where_fixed(
                        ast,
                        &relational,
                        &root.owner,
                        Some(&root.let_scope),
                        pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport::Opaque(
                            pietto_project_core::py::Witness::of(operator),
                        ),
                    )
                }
                _ => relational,
            }
        };
        if operator.kind == K::ProjectIRLogicalOperatorKind(L::FinalProjection) {
            let grain = relational.grain.finished(|| {
                ProjectGrainFactorIdentity::ProjectRelationGrainFactorIdentity(
                    ProjectRelationGrainFactorIdentity::new(_declaration_identity(
                        &pending.semantic_entry.owner,
                    )),
                )
            });
            relational = _with_origin_set(&relational, &grain, origins.clone());
        }
        if operator.kind
            == K::ProjectIRQueryBlockOperatorExtensionKind(
                ProjectIRQueryBlockOperatorExtensionKind::Distinct,
            )
        {
            let ProjectIRQueryBlockOperatorEvidence::ProjectIRDistinctComparison(comparison) =
                &operator.evidence
            else {
                return Err(value_error(
                    "DISTINCT properties require exact comparison evidence.",
                ));
            };
            let grain = distinct_output_grain(
                &row_output,
                &DistinctOrigin::ProjectDistinctGrainOrigin(comparison.semantic.origin.clone()),
                pietto_project_core::py::Witness::of(comparison),
            );
            relational = pietto_project_core::_project::project_ir_relational_properties::with_distinct_row_key(
                &_with_origin_set(&relational, &grain, origins.clone()),
                pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport::Opaque(
                    pietto_project_core::py::Witness::of(comparison),
                ),
            );
        }
        if operator.kind == K::ProjectIRLogicalOperatorKind(L::RelationOrdering) {
            let Some(ordering) = &pending.semantic_entry.ordering else {
                return Err(value_error(
                    "ORDER operator requires exact Slice-12 ordering.",
                ));
            };
            relation_ordering = Some(
                ProjectIRQueryBlockRelationOrdering::ProjectRelationOrdering(ordering.clone()),
            );
        }
        if operator.kind == K::ProjectIRLogicalOperatorKind(L::Limit) {
            let Some(limit) = &pending.semantic_entry.limit else {
                return Err(value_error(
                    "LIMIT operator requires exact Slice-12 authority.",
                ));
            };
            if pietto_project_core::_project::project_ir_relational_properties::limit_at_most_one(
                ast,
                &limit.owner,
            ) {
                relational = pietto_project_core::_project::project_ir_relational_properties::with_at_most_one_row(
                    &relational,
                    pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport::Opaque(pietto_project_core::py::Witness::of(limit)),
                );
            }
            cardinality = Some(ProjectIRQueryBlockCardinality::ProjectRelationLimit(
                limit.clone(),
            ));
        }
        let effects: Vec<_> = pending
            .effects
            .iter()
            .filter(|item| item.output.py_id() == output.py_id())
            .collect();
        let [effect] = effects.as_slice() else {
            return Err(value_error(
                "Query-block row requires one unknown effect object.",
            ));
        };
        let result = ProjectIRQueryBlockResultProperties {
            relational: relational.clone(),
            multiplicity: ProjectJoinedRowMultiplicity::Bag,
            ordering: relation_ordering.clone(),
            cardinality: cardinality.clone(),
            effect: ProjectIRQueryBlockOutputEffect::ProjectIRQueryBlockEffectEvidence(
                (*effect).clone(),
            ),
        };
        result.__post_init__()?;
        let result = Arc::new(result);
        results.push(result.clone());
        if Arc::ptr_eq(output, &pending.active_output) {
            if active_properties.is_some() {
                return Err(value_error(
                    "Completed output cannot retain two property roots.",
                ));
            }
            active_properties = Some(result);
        }
        current = relational;
    }
    let Some(active_properties) = active_properties else {
        return Err(value_error(
            "Completed output requires one active property root.",
        ));
    };
    Ok((results, active_properties))
}

/// py: `_project/project_query_block_ir.py:4235` (the property class is the `select` filter:
/// it keeps one provided-property variant with its `output`)
pub fn _historical_provided<T>(
    fragment: &std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRConcreteSingleRelationFragment>,
    output: &std::sync::Arc<
        pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput,
    >,
    select: impl Fn(
        &pietto_project_core::_project::project_ir_properties::ProjectIRProvidedProperty,
    ) -> Option<(usize, T)>,
) -> Result<Option<T>, PyError> {
    let mut matches: Vec<T> = fragment
        .property_stage
        .provided
        .iter()
        .filter_map(select)
        .filter(|(item_output, _)| *item_output == output.py_id())
        .map(|(_, item)| item)
        .collect();
    if matches.len() > 1 {
        return Err(value_error(
            "Historical output cannot select a property winner.",
        ));
    }
    Ok(matches.pop())
}

/// py: `_project/project_query_block_ir.py:4253`
pub fn _historical_effect(
    fragment: &std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRConcreteSingleRelationFragment>,
    output: &std::sync::Arc<
        pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput,
    >,
) -> Result<
    std::sync::Arc<pietto_project_core::_project::project_ir_properties::ProjectIREffectEvidence>,
    PyError,
> {
    let matches: Vec<_> = fragment
        .property_stage
        .effects
        .iter()
        .filter(|item| item.output.py_id() == output.py_id())
        .collect();
    let [effect] = matches.as_slice() else {
        return Err(value_error(
            "Historical output requires one exact effect object.",
        ));
    };
    Ok((*effect).clone())
}

/// py: `_project/project_query_block_ir.py:4265`
pub fn _historical_result_properties(
    fragment: &std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRConcreteSingleRelationFragment>,
    relational: &std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
) -> Result<
    std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties>,
    PyError,
> {
    use pietto_project_core::_project::project_ir_properties::ProjectIRProvidedProperty as P;
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as R;
    let R::ProjectIRRelationRowOutput(output) = &relational.output else {
        return Err(crate::py::type_error(
            "Historical properties require one relation-row output.",
        ));
    };
    let result = ProjectIRQueryBlockResultProperties {
        relational: relational.clone(),
        multiplicity: ProjectJoinedRowMultiplicity::Bag,
        ordering: _historical_provided(fragment, output, |item| match item {
            P::ProjectIRProvidedRelationOrdering(p) => Some((
                p.output.py_id(),
                ProjectIRQueryBlockRelationOrdering::ProjectIRProvidedRelationOrdering(p.clone()),
            )),
            _ => None,
        })?,
        cardinality: _historical_provided(fragment, output, |item| match item {
            P::ProjectIRProvidedCardinalityUpperBound(p) => Some((
                p.output.py_id(),
                ProjectIRQueryBlockCardinality::ProjectIRProvidedCardinalityUpperBound(p.clone()),
            )),
            _ => None,
        })?,
        effect: ProjectIRQueryBlockOutputEffect::ProjectIREffectEvidence(_historical_effect(
            fragment, output,
        )?),
    };
    result.__post_init__()?;
    Ok(Arc::new(result))
}

/// py: `_project/project_query_block_ir.py:4290`
pub fn _rebound_relational_properties(
    pending: &std::sync::Arc<crate::_project::project_query_block_ir::_PendingRebound>,
    source: &_Properties,
    origins: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOriginExtension,
    >,
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<
    (
        Vec<
            std::sync::Arc<
                crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
            >,
        >,
        std::sync::Arc<
            crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
        >,
    ),
    PyError,
> {
    use ProjectIRLogicalOperatorKind as L;
    use pietto_project_core::_project::project_ir_relational_properties::{
        _field_occurrences, _preserving_classes, _projection_images,
        ProjectIRRelationalRowOutput as Rel,
    };
    let mut current = source.clone();
    let mut values = Vec::new();
    let mut active_properties: Option<Arc<ProjectIRQueryBlockResultProperties>> = None;
    let row_outputs = _fragment_row_outputs(&pending.fragment)?;
    for (operator, output) in
        crate::py::zip_strict(&pending.fragment.logical_stage.operators, &row_outputs)?
    {
        let row_output = Rel::ProjectIRRelationRowOutput(output.clone());
        let relational = if operator.kind == L::GroupAggregate {
            let context = _context_for_operator(
                &pending.aggregate_contexts,
                &ProjectIRQueryBlockAggregateOperator::ProjectIRLogicalOperatorOccurrence(
                    operator.clone(),
                ),
            )?;
            _grouped_relational_properties(ast, &current, &row_output, &context, origins, None)?
        } else {
            let fields = _field_occurrences(&row_output);
            // The rows of a window step have the SELECT items, as those of the projection do.
            let selects = matches!(operator.kind, L::WindowEvaluation | L::FinalProjection);
            let (classes, images) = if selects {
                _projection_images(ast, &current, operator, &row_output, &fields)
            } else {
                _preserving_classes(&current, &row_output, &fields)
            };
            let relational = _imaged_relational_properties(
                &current,
                &row_output,
                fields,
                classes,
                images,
                pietto_project_core::py::Witness::of(operator),
                origins.clone(),
            );
            let relational = if operator.kind == L::Limit && pietto_project_core::_project::project_ir_relational_properties::limit_at_most_one(ast, &operator.evidence.owner) {
                pietto_project_core::_project::project_ir_relational_properties::with_at_most_one_row(
                    &relational,
                    pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport::Opaque(pietto_project_core::py::Witness::of(operator)),
                )
            } else {
                relational
            };
            if operator.kind == L::RowFilter {
                pietto_project_core::_project::project_ir_relational_properties::with_where_fixed(
                    ast,
                    &relational,
                    &operator.evidence.owner,
                    operator.evidence.let_scope_facts.as_deref(),
                    pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport::Opaque(pietto_project_core::py::Witness::of(operator)),
                )
            } else {
                relational
            }
        };
        let result = _historical_result_properties(&pending.fragment, &relational)?;
        values.push(result.clone());
        if Arc::ptr_eq(output, &pending.active_output) {
            if active_properties.is_some() {
                return Err(value_error(
                    "Rebound output cannot retain two property roots.",
                ));
            }
            active_properties = Some(result);
        }
        current = relational;
    }
    let Some(active_properties) = active_properties else {
        return Err(value_error(
            "Rebound output requires one active property root.",
        ));
    };
    Ok((values, active_properties))
}

/// py: `_project/project_query_block_ir.py:4349`
pub fn _find_built_entry(
    built_by_owner: &indexmap::IndexMap<
        usize,
        crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
    >,
    owner: &std::sync::Arc<
        pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    >,
) -> Result<crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry, PyError> {
    built_by_owner
        .get(&owner.py_id())
        .cloned()
        .ok_or_else(|| value_error("Active IR dependency must be built dependency-first."))
}

/// py: `_project/project_query_block_ir.py:4361`
pub fn _active_properties(
    entry: &crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
) -> Result<
    std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties>,
    PyError,
> {
    use ProjectIRQueryBlockEntry as E;
    Ok(match entry {
        E::ProjectIRReusedEffectiveOutput(e) => e.active_properties.clone(),
        E::ProjectIRReboundExistingOutput(e) => e.active_properties.clone(),
        E::ProjectIRCompletedQueryBlockOutput(e) => e.active_properties.clone(),
        E::ProjectIRCompletedSetOperationOutput(e) => e.active_properties.clone(),
        E::ProjectIRCompletedValuesOutput(e) => e.active_properties.clone(),
        E::ProjectIRQueryBlockTerminal(_) => {
            return Err(value_error(
                "Active IR dependency requires a concrete output.",
            ));
        }
    })
}

/// `replace(relational, grain=replace(relational.grain, origin_set=origins))`.
pub(super) fn _with_origin_set(
    relational: &Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    grain: &Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain>,
    origins: Arc<dyn pietto_project_core::_project::project_grain::ProjectGrainOriginAuthority>,
) -> Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>{
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain;
    let grain = ProjectIRProvidedIntrinsicGrain::make(
        &grain.output,
        grain.state,
        grain.factors.clone(),
        grain.active.clone(),
        grain.dependencies.clone(),
        origins,
        grain.witness.clone(),
    );
    let mut value = (**relational).clone();
    value.grain = grain;
    value.__post_init__();
    Arc::new(value)
}

/// The VALUES branch of `_build_final_entries` (py lines 4479-4504): singleton classes, no
/// keys or FDs, an UNKNOWN provided grain witnessed by the VALUES origin.
pub(super) fn _values_relational_properties(
    pending: &Arc<_PendingValues>,
    origins: &Arc<ProjectIRQueryBlockGrainOriginExtension>,
) -> Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>{
    use pietto_project_core::_project::project_grain::ProjectGrainBasisState;
    use pietto_project_core::_project::project_ir_relational_properties::{
        _field_occurrences, ProjectIROutputRelationalProperties, ProjectIROutputValueClass,
        ProjectIRProvidedIntrinsicGrain, ProjectIRRelationalRowOutput,
    };
    let output = ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(
        pending.active_output.clone(),
    );
    let fields = _field_occurrences(&output);
    let classes: Vec<_> = fields
        .iter()
        .map(|item| ProjectIROutputValueClass::new(&output, vec![item.clone()]))
        .collect();
    let grain = ProjectIRProvidedIntrinsicGrain::make(
        &output,
        ProjectGrainBasisState::Unknown,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        origins.clone(),
        pietto_project_core::py::Witness::of(&pending.semantic_entry.origin),
    );
    ProjectIROutputRelationalProperties::make(
        &output,
        fields,
        classes,
        Vec::new(),
        Vec::new(),
        grain,
    )
}

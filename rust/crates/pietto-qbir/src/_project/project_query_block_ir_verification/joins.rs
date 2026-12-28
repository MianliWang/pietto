//! Verify current and composed JOINs, including aggregate and grain evidence.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _active_output, _actual_fd_signatures, _actual_key_signatures, _class_signatures,
    _entry_for_owner, _fd_index_valid, _property_shape_valid, _record, _same_objects, Arc, Ast,
    HashSet, IntroductionUse, IrRef, Mask, ProjectConcreteJoinedRowSemantics,
    ProjectDeclarationOccurrence, ProjectFinalOutputRoot, ProjectGrainFactorIdentity,
    ProjectIRComposedJoinPrefix, ProjectIRJoinInputUseOccurrence, ProjectIRJoinRowOutput,
    ProjectIROutputAnchor, ProjectIRQueryBlockEntry, ProjectIRQueryBlockSnapshot,
    ProjectIRQueryBlockTerminalBlocker, ProjectIRQueryBlockTerminalReason,
    ProjectIRQueryBlockVerificationIssue, ProjectIRQueryBlockVerificationIssueKind,
    ProjectIRRelationalRowOutput, ProjectJoinedAnyGroupKey, ProjectReads, PyError, PyId,
    base_identity, cj, ja, mf, pg, project_row_field_to_semantic_value_type, py_index,
    row_output_occurrence, value_error, zip_strict,
};

/// py: `_project/project_query_block_ir_verification.py:3048`
pub fn _current_factor_set_valid(
    value: &Arc<pg::ProjectGrainFactorSet>,
    index: &Arc<pg::ProjectGrainDependencyIndex>,
    factors: &[ProjectGrainFactorIdentity],
) -> bool {
    Arc::ptr_eq(&value.universe, &index.universe)
        && _same_objects(&value.factors, factors)
        && value.matches_mask()
}

/// py: `_project/project_query_block_ir_verification.py:3057`
pub fn _current_determination_valid(
    value: &Arc<mf::ProjectFactGrainDetermination>,
    index: &Arc<pg::ProjectGrainDependencyIndex>,
    seed: &[ProjectGrainFactorIdentity],
    requested: &[ProjectGrainFactorIdentity],
) -> bool {
    use mf::ProjectFactGrainDirectionStatus as D;
    if !(Arc::ptr_eq(&value.index, index)
        && _current_factor_set_valid(&value.seed, index, seed)
        && _current_factor_set_valid(&value.requested, index, requested))
    {
        return false;
    }
    let Ok(expected) = pg::grain_dependency_closure(index, &value.seed) else {
        return false;
    };
    _current_factor_set_valid(&value.closure, index, &expected.factors)
        && value.status
            == if expected.mask.covers(&value.requested.mask) {
                D::Proven
            } else {
                D::NotProven
            }
}

/// py: `_project/project_query_block_ir_verification.py:3076`
pub fn _current_comparison_valid(
    value: &Arc<mf::ProjectFactGrainComparison>,
    index: &Arc<pg::ProjectGrainDependencyIndex>,
    left: &Arc<mf::ProjectFactContextualGrain>,
    right: &Arc<mf::ProjectFactContextualGrain>,
) -> bool {
    _current_comparison_of(value, index, left, right)
        && _current_determination_valid(&value.left_to_right, index, &left.factors, &right.factors)
        && _current_determination_valid(&value.right_to_left, index, &right.factors, &left.factors)
}

/// [`_current_comparison_valid`] but for the two directions.
fn _current_comparison_of(
    value: &Arc<mf::ProjectFactGrainComparison>,
    index: &Arc<pg::ProjectGrainDependencyIndex>,
    left: &Arc<mf::ProjectFactContextualGrain>,
    right: &Arc<mf::ProjectFactContextualGrain>,
) -> bool {
    Arc::ptr_eq(&value.left, left)
        && Arc::ptr_eq(&value.right, right)
        && Arc::ptr_eq(&value.index, index)
        && value.status
            == mf::_comparison_status(value.left_to_right.status, value.right_to_left.status)
}

/// py: `_project/project_query_block_ir_verification.py:3092`
///
/// Python first rejects cyclic `source_factor` ancestry; an `Arc` chain cannot be cyclic.
pub fn _check_current_candidates(
    region: &Arc<mf::ProjectCurrentMultiFactRegion>,
) -> Result<(), PyError> {
    let final_ = &region.region.final_properties;
    let evidence = region.evidence()?;
    let (basis, index) = (&final_.relational.grain, &evidence.grain_index);
    if !(Arc::ptr_eq(&region.final_properties, final_)
        && _same_objects(&index.universe.factors, &basis.factors)
        && _same_objects(&index.facts, &basis.dependencies)
        && index.matches_facts())
    {
        return Err(value_error(
            "Current grain index lost its exact final authority.",
        ));
    }
    // `grounds`: an insertion-ordered dict keyed by the ordered factor tuple.
    let mut grounds: Vec<(Vec<ProjectGrainFactorIdentity>, Vec<_>)> = Vec::new();
    for (kind, evidence, factors, allow_empty) in mf::current_candidate_grounds(&region.region)? {
        if !factors.is_empty() || allow_empty {
            let ordered = mf::_factor_set(index, &factors)?.factors.clone();
            match grounds.iter_mut().find(|(key, _)| *key == ordered) {
                Some((_, authorities)) => authorities.push((kind, evidence)),
                None => grounds.push((ordered, vec![(kind, evidence)])),
            }
        }
    }
    if evidence.actual_candidates.len() != grounds.len() {
        return Err(value_error(
            "Current candidates must retain every factor bucket.",
        ));
    }
    for (candidate, (factors, authorities)) in evidence.actual_candidates.iter().zip(&grounds) {
        if !(_current_factor_set_valid(&candidate.factors, index, factors)
            && candidate.authorities.len() == authorities.len()
            && candidate
                .authorities
                .iter()
                .zip(authorities)
                .all(|(actual, (kind, evidence))| {
                    actual.kind == *kind && _same_objects(&actual.evidence, evidence)
                }))
        {
            return Err(value_error(
                "Current candidates lost ordered input/output grounds.",
            ));
        }
    }
    Ok(())
}

/// What the pairs of aggregates of one region are checked against. Aggregates whose grains have the
/// same factors are one class, and their pairs share their proofs: each is checked once for its
/// two classes.
struct CurrentPairs<'a> {
    evidence: &'a mf::ProjectCurrentGrainEvidence,
    classes: Vec<usize>,
    /// The factors of each class, and what they determine.
    factors: Vec<Arc<pg::ProjectGrainFactorSet>>,
    closures: Vec<Arc<pg::ProjectGrainFactorSet>>,
    dominators: Vec<Mask>,
    /// The determinations that hold: the address of each, of its seed's factors and of the
    /// requested ones. The region and the pairs keep them all alive.
    determinations: HashSet<[usize; 3]>,
    /// The common grains that hold, by address and classes.
    common: HashSet<(usize, usize, usize)>,
}

impl<'a> CurrentPairs<'a> {
    fn new(
        evidence: &'a mf::ProjectCurrentGrainEvidence,
        links: &[Arc<ja::ProjectJoinedAggregateGrainLinkage>],
    ) -> Result<Self, PyError> {
        let index = &evidence.grain_index;
        let grains = links.iter().map(|link| &link.contextual_grain);
        let (classes, factors) = mf::grain_classes(index, grains)?;
        let closures = (factors.iter())
            .map(|factors| pg::grain_dependency_closure(index, factors))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            evidence,
            classes,
            factors,
            closures,
            dominators: mf::_candidate_dominator_masks(index, &evidence.actual_candidates)?,
            determinations: HashSet::new(),
            common: HashSet::new(),
        })
    }

    fn determination_valid(
        &mut self,
        value: &Arc<mf::ProjectFactGrainDetermination>,
        seed: usize,
        requested: &Arc<pg::ProjectGrainFactorSet>,
    ) -> bool {
        let (index, seed) = (&self.evidence.grain_index, &self.factors[seed]);
        let key = [
            Arc::as_ptr(value) as usize,
            Arc::as_ptr(seed) as usize,
            Arc::as_ptr(requested) as usize,
        ];
        self.determinations.contains(&key)
            || _current_determination_valid(value, index, &seed.factors, &requested.factors)
                && self.determinations.insert(key)
    }

    fn comparison_valid(
        &mut self,
        pair: &ja::ProjectJoinedAggregatePairLinkage,
        (left, right): (usize, usize),
    ) -> bool {
        let value = &pair.grain_comparison;
        let (left_grain, right_grain) = (&pair.left.contextual_grain, &pair.right.contextual_grain);
        let (left, right) = (self.classes[left], self.classes[right]);
        let requested = (self.factors[left].clone(), self.factors[right].clone());
        _current_comparison_of(value, &self.evidence.grain_index, left_grain, right_grain)
            && self.determination_valid(&value.left_to_right, left, &requested.1)
            && self.determination_valid(&value.right_to_left, right, &requested.0)
    }
}

/// py: `_project/project_query_block_ir_verification.py:3153`
fn _check_current_common(
    pair: &ja::ProjectJoinedAggregatePairLinkage,
    pairs: &mut CurrentPairs<'_>,
    (left, right): (usize, usize),
) -> Result<(), PyError> {
    use mf::ProjectCommonGrainStatus as S;
    let result = &pair.common_grain;
    let (left, right) = (pairs.classes[left], pairs.classes[right]);
    let checked = (Arc::as_ptr(result) as usize, left, right);
    if pairs.common.contains(&checked) {
        return Ok(());
    }
    let actual = &pairs.evidence.actual_candidates;
    let positions: Vec<usize> = (actual.iter().enumerate())
        .filter(|(_, candidate)| {
            [left, right]
                .iter()
                .all(|&class| pairs.closures[class].mask.covers(&candidate.factors.mask))
        })
        .map(|(position, _)| position)
        .collect();
    let common_mask: Mask = positions.iter().copied().collect();
    if !(_same_objects(&result.actual_candidates, actual)
        && result.common_candidates.len() == positions.len())
    {
        return Err(value_error(
            "Common grain must retain the complete actual candidates.",
        ));
    }
    for (evidence, &position) in result.common_candidates.iter().zip(&positions) {
        let candidate = &actual[position];
        if !(Arc::ptr_eq(&evidence.candidate, candidate)
            && Arc::ptr_eq(&evidence.left_to_candidate.requested, &candidate.factors)
            && Arc::ptr_eq(&evidence.right_to_candidate.requested, &candidate.factors)
            && pairs.determination_valid(&evidence.left_to_candidate, left, &candidate.factors)
            && pairs.determination_valid(&evidence.right_to_candidate, right, &candidate.factors))
        {
            return Err(value_error(
                "Common grain must retain exact candidate determinations.",
            ));
        }
    }
    let retained: Vec<_> = result
        .common_candidates
        .iter()
        .zip(&positions)
        .filter(|(_, position)| pairs.dominators[**position].and(&common_mask).is_zero())
        .map(|(evidence, _)| evidence.clone())
        .collect();
    let expected_status = match retained.len() {
        0 => S::None,
        1 => S::Unique,
        _ => S::Ambiguous,
    };
    if !_same_objects(&result.candidates, &retained) || result.status != expected_status {
        return Err(value_error(
            "Common grain cannot omit candidates or select a winner.",
        ));
    }
    pairs.common.insert(checked);
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:3216`
pub fn _check_current_join_properties(
    region: &Arc<cj::ProjectCurrentJoinRegion>,
) -> Result<(), PyError> {
    use pietto_ast::ast_nodes::AuthoredJoinKind as J;
    use pietto_project_core::_project::project_ir_properties::{
        ProjectIRPropertyAvailability as Av, ProjectIRProvidedPropertySlot as Slot,
    };
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as R;
    use pietto_project_core::py::ProjectIRProvidedNullExtensionOrProjectIRJoinUnavailableProperty as Null;
    if region.joins.is_empty()
        || !region
            .join_properties
            .last()
            .is_some_and(|last| Arc::ptr_eq(&region.final_properties, last))
    {
        return Err(value_error(
            "Current region lost its final JOIN properties.",
        ));
    }
    let mut previous: Option<&Arc<cj::ProjectCurrentJoinProperties>> = None;
    for (join, properties) in zip_strict(&region.joins, &region.join_properties)? {
        if !std::ptr::eq(properties.join.as_ptr(), Arc::as_ptr(join))
            || !matches!(&properties.relational.output,
                R::ProjectIRJoinRowOutput(output) if Arc::ptr_eq(output, &join.output))
            || previous.is_some_and(|previous| !Arc::ptr_eq(&join.left_input, &previous.relational))
            || !join
                .properties
                .get()
                .is_some_and(|retained| std::ptr::eq(retained.as_ptr(), Arc::as_ptr(properties)))
            || !_property_shape_valid(&properties.relational)?
            || !_fd_index_valid(&properties.relational)?
        {
            return Err(value_error(
                "Current JOIN properties require exact input/output roots.",
            ));
        }
        let fields = &join.output.row_shape.fields;
        let left_only = matches!(join.kind, J::Semi | J::Anti);
        let right_fields: &[_] = if left_only {
            &[]
        } else {
            &join.right_input.fields
        };
        let inputs: Vec<_> = join.left_input.fields.iter().chain(right_fields).collect();
        if fields.len() != inputs.len() {
            return Err(value_error(
                "Current JOIN must retain every surviving row occurrence.",
            ));
        }
        let id = |value: &Arc<_>| Arc::as_ptr(value) as *const () as usize;
        let rejected: std::collections::HashSet<(usize, usize)> = join
            .condition
            .null_rejections
            .iter()
            .map(|proof| (id(&proof.field.binding), proof.field.input_field.id()))
            .collect();
        for (position, (retained, incoming)) in fields.iter().zip(&inputs).enumerate() {
            let is_right = position >= join.left_input.fields.len();
            let (introduction, mut nulling_refs) = match (&join.left_input.output, is_right) {
                (R::ProjectIRJoinRowOutput(output), false) => {
                    let previous_field = py_index(&output.row_shape.fields, position as i64)?;
                    (
                        previous_field.introduction_use.clone(),
                        previous_field.nulling_joins.clone(),
                    )
                }
                _ => (
                    py_index(&join.input_uses, i64::from(is_right))?.clone(),
                    Vec::new(),
                ),
            };
            let null_extended = if is_right {
                matches!(join.kind, J::Left | J::Full)
            } else {
                matches!(join.kind, J::Right | J::Full)
            };
            if null_extended {
                nulling_refs.push(join.node.r#ref.clone());
            }
            let (binding, original) = py_index(&join.field_inputs, position as i64)?;
            let nullability = cj::resolved_join_field_nullability(
                join.kind,
                incoming.effective_nullability,
                !nulling_refs.is_empty(),
                rejected.contains(&(binding.as_ref().map_or(0, id), original.id())),
            );
            if retained.field_position != position as i64
                || !Arc::ptr_eq(&retained.evidence, &incoming.evidence)
                || !Arc::ptr_eq(&retained.introduction_use, &introduction)
                || !_same_objects(&retained.nulling_joins, &nulling_refs)
                || retained.effective_nullability != nullability
            {
                return Err(value_error(
                    "JOIN field must retain its exact input and NULL proof.",
                ));
            }
        }
        let nulling = fields.iter().any(|field| !field.nulling_joins.is_empty());
        let valid_null = match &properties.null_extension {
            Null::ProjectIRProvidedNullExtension(extension) => {
                nulling
                    && Arc::ptr_eq(&extension.output, &join.output)
                    && _same_objects(&extension.fields, fields)
            }
            Null::ProjectIRJoinUnavailableProperty(unavailable) => {
                !nulling
                    && Arc::ptr_eq(&unavailable.output, &join.output)
                    && unavailable.property_slot == Slot::NullExtension
                    && unavailable.availability == Av::NotApplicable
            }
        };
        let ordering = &properties.ordering;
        if !valid_null
            || !(Arc::ptr_eq(&ordering.output, &join.output)
                && ordering.property_slot == Slot::RelationResultOrdering
                && ordering.availability == Av::Unknown)
        {
            return Err(value_error(
                "Current JOIN NULL/order properties cannot borrow an output.",
            ));
        }
        previous = Some(properties);
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:3316`
pub fn _check_current_readiness(
    readiness: &Arc<ProjectConcreteJoinedRowSemantics>,
    region: &Arc<cj::ProjectCurrentJoinRegion>,
) -> Result<(), PyError> {
    use pietto_project_core::_project::project_scalar_references::ProjectScalarSourceField as Source;
    let bridge = &readiness.property_bridge;
    let environment = &readiness.namespaces.binding_environment;
    let relational = bridge.relational();
    let scalar_fields: Vec<_> = readiness
        .fields
        .iter()
        .map(|member| member.scalar_field.clone())
        .collect();
    if !(Arc::ptr_eq(&bridge.row_source, &environment.row_source)
        && Arc::ptr_eq(&bridge.multifact_region.region, region)
        && Arc::ptr_eq(&bridge.properties, &region.final_properties)
        && readiness.fields.len() == relational.fields.len()
        && _same_objects(&scalar_fields, &environment.scalar_environment.fields))
    {
        return Err(value_error(
            "Current readiness lost its exact JOIN property bridge.",
        ));
    }
    let mut uses = Vec::new();
    for join in &region.joins {
        let inputs = [join.left_input.clone(), join.right_input.clone()];
        for (use_, properties) in zip_strict(&join.input_uses, &inputs)? {
            uses.push((use_.clone(), properties.clone()));
        }
    }
    let last = region
        .joins
        .last()
        .ok_or_else(|| value_error("IndexError: tuple index out of range"))?;
    let joined_fields = zip_strict(&readiness.fields, &last.output.row_shape.fields)?;
    for ((member, joined), property_field) in zip_strict(&joined_fields, &relational.fields)? {
        if !(Arc::ptr_eq(&member.joined_field, joined)
            && Arc::ptr_eq(&member.property_field, property_field)
            && matches!(&member.scalar_field.source_field,
                Source::ProjectIRJoinedRowField(field) if Arc::ptr_eq(field, joined))
            && property_field.effective_nullability == joined.effective_nullability
            && member.scalar_field.value_type
                == project_row_field_to_semantic_value_type(
                    &joined.evidence,
                    joined.effective_nullability,
                    false,
                )
            && member.input_field.output.py_id() == member.input_properties.output.py_id()
            && Arc::ptr_eq(&member.input_field.evidence, &joined.evidence)
            && member
                .input_properties
                .fields
                .iter()
                .any(|item| Arc::ptr_eq(&member.input_field, item))
            && uses.iter().any(|(use_, properties)| {
                Arc::ptr_eq(&joined.introduction_use, use_)
                    && Arc::ptr_eq(&member.input_properties, properties)
            }))
        {
            return Err(value_error(
                "Current field lost its exact input introduction.",
            ));
        }
    }
    _check_current_candidates(&bridge.multifact_region)
}

/// The fields `_check_current_protections` and `_check_current_aggregate_result` read on
/// either aggregation result variant.
struct _AggregationView<'a> {
    filter_id: usize,
    mode: Option<ja::ProjectJoinedAggregationMode>,
    group_protections: &'a [Arc<ja::ProjectJoinedGroupProtection>],
    grain_linkages: &'a [Arc<ja::ProjectJoinedAggregateGrainLinkage>],
    pair_linkages: &'a [Arc<ja::ProjectJoinedAggregatePairLinkage>],
    terminal: Option<&'a Arc<ja::ProjectNonConcreteJoinedAggregation>>,
}

fn _aggregation_view(result: &ja::ProjectJoinedAggregationResult) -> _AggregationView<'_> {
    use ja::ProjectJoinedAggregationResult as A;
    match result {
        A::ProjectConcreteJoinedAggregation(r) => _AggregationView {
            filter_id: r.input_filter.py_id(),
            mode: Some(r.mode),
            group_protections: &r.group_protections,
            grain_linkages: &r.grain_linkages,
            pair_linkages: &r.pair_linkages,
            terminal: None,
        },
        A::ProjectNonConcreteJoinedAggregation(r) => _AggregationView {
            filter_id: r.input_filter.py_id(),
            mode: r.mode,
            group_protections: &r.group_protections,
            grain_linkages: &r.grain_linkages,
            pair_linkages: &r.pair_linkages,
            terminal: Some(r),
        },
    }
}

/// py: `_project/project_query_block_ir_verification.py:3366`
pub fn _check_current_protections(
    ast: &Ast,
    clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByClause>>,
    result: &ja::ProjectJoinedAggregationResult,
    keys: &[ProjectJoinedAnyGroupKey],
    region: &Arc<mf::ProjectCurrentMultiFactRegion>,
) -> Result<(), PyError> {
    let view = _aggregation_view(result);
    let group_issue = view.terminal.is_some_and(|r| {
        r.group_key_results.iter().any(|key| {
            matches!(
                key,
                ja::ProjectJoinedGroupKeyResult::ProjectJoinedGroupKeyIssue(_)
            )
        })
    });
    let members = if view.mode == Some(ja::ProjectJoinedAggregationMode::Grouped) && !group_issue {
        ja::_protection_members(&ja::keys_of_every_set(ast, clause, keys))
    } else {
        Vec::new()
    };
    if view.group_protections.len() != members.len() {
        return Err(value_error(
            "Current group protections must cover every input root.",
        ));
    }
    for (protection, (properties, introduction, direct, computed)) in
        view.group_protections.iter().zip(&members)
    {
        let classes: Vec<_> = direct
            .iter()
            .map(|key| ja::_value_class_for_input_field(properties, &key.field_semantics))
            .collect::<Result<_, _>>()?;
        let (seed, strict_keys, determinations, factors) = ja::resolved_group_protection(
            properties,
            &IntroductionUse::ProjectIRJoinInputUseOccurrence(introduction.clone()),
            &region.final_properties.relational.grain,
            &classes,
        )?;
        if !(protection.input_filter.py_id() == view.filter_id
            && Arc::ptr_eq(&protection.input_properties, properties)
            && Arc::ptr_eq(&protection.introduction_use, introduction)
            && _same_objects(&protection.group_keys, direct)
            && _same_objects(&protection.computed_keys, computed)
            && Arc::ptr_eq(&protection.seed.index, &properties.fd_index)
            && protection.seed == seed
            && _same_objects(&protection.strict_keys, &strict_keys)
            && protection.determinations.len() == determinations.len()
            && protection
                .determinations
                .iter()
                .zip(&determinations)
                .all(|(actual, expected)| {
                    Arc::ptr_eq(&actual.seed, &protection.seed)
                        && Arc::ptr_eq(&actual.requested.index, &properties.fd_index)
                        && actual.requested == expected.requested
                        && actual.closure == expected.closure
                        && actual.status == expected.status
                })
            && _same_objects(&protection.protected_factors, &factors))
        {
            return Err(value_error(
                "Current group protection lost its complete STRICT-key proof.",
            ));
        }
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:3424`
pub fn _current_orphan_dependencies(
    aggregate: &Arc<ja::ProjectJoinedAggregateOccurrence>,
    keys: &[ProjectJoinedAnyGroupKey],
    region: &Arc<mf::ProjectCurrentMultiFactRegion>,
    ast: &Ast,
) -> Result<Vec<Arc<pg::ProjectGrainDependencyFact>>, PyError> {
    let arguments = &ast.get(aggregate.call).arguments;
    // Every Rust region JOIN is a `ProjectCurrentBinaryJoin`.
    if arguments.is_empty() || region.region.joins.is_empty() {
        return Ok(Vec::new());
    }
    let input_filter = &aggregate.input_filter;
    let occurrences: Vec<_> = keys
        .iter()
        .filter(|key| {
            matches!(
                key,
                ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(_)
            )
        })
        .cloned()
        .collect();
    let groups = ja::_protection_members(&occurrences);
    let mut grouped_holder = |target: ja::UseKey| -> Result<bool, PyError> {
        for (properties, use_, direct, _) in &groups {
            if Arc::as_ptr(use_) as ja::UseKey == target
                && ja::_grouped_nullable_key(
                    properties,
                    &direct
                        .iter()
                        .map(|key| {
                            ja::_value_class_for_input_field(properties, &key.field_semantics)
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                    &ja::_current_non_null_classes(input_filter, properties, use_),
                )
            {
                return Ok(true);
            }
        }
        Ok(false)
    };
    let joins: Vec<_> = region
        .region
        .joins
        .iter()
        .map(|join| ja::_region_join(ast, &region.region, join))
        .collect::<Result<_, _>>()?;
    let mut unread = ja::current_unread(input_filter, &input_filter.namespace, arguments[0]);
    let held = ja::current_held(input_filter);
    ja::resolved_orphan_free_dependencies(
        &region.final_properties.relational.grain,
        &joins,
        &region.orphans,
        &mut |nulls, maybe| unread.unread(ast, nulls, maybe),
        &mut grouped_holder,
        &mut |nulls, maybe| held.held(ast, nulls, maybe),
    )
}

/// `type(actual) is type(expected)` plus identical reference expression, environment and target.
fn _same_resolution(
    actual: &pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution,
    expected: &pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution,
) -> bool {
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as N;
    let target = match (actual, expected) {
        (N::ProjectJoinedLetReferenceResolution(a), N::ProjectJoinedLetReferenceResolution(e)) => {
            Arc::ptr_eq(&a.target, &e.target)
        }
        (N::ProjectScalarReferenceResolution(a), N::ProjectScalarReferenceResolution(e)) => {
            _same_optional(&a.target, &e.target)
        }
        _ => return false,
    };
    target
        && actual.reference().expression == expected.reference().expression
        && Arc::ptr_eq(
            &actual.reference().environment,
            &expected.reference().environment,
        )
}

/// `actual is expected` for optional shared objects.
fn _same_optional<T>(actual: &Option<Arc<T>>, expected: &Option<Arc<T>>) -> bool {
    match (actual, expected) {
        (None, None) => true,
        (Some(actual), Some(expected)) => Arc::ptr_eq(actual, expected),
        _ => false,
    }
}

/// py: `_project/project_query_block_ir_verification.py:3464`
pub fn _check_current_aggregate_result(
    result: &ja::ProjectJoinedAggregationResult,
    readiness: &Arc<ProjectConcreteJoinedRowSemantics>,
    reads: &mut ProjectReads,
    ast: &Ast,
) -> Result<(), PyError> {
    use ja::ProjectJoinedAggregationNonConcreteReason as Reason;
    use ja::ProjectJoinedAggregationResult as A;
    use ja::{ProjectJoinedAggregateResult as AggR, ProjectJoinedGroupKeyResult as KeyR};
    use pietto_ast::ast_nodes::{Expr, NameOrDotted};
    use pietto_project_core::_project::project_grain::ProjectGrainBasisState as State;
    use pietto_project_core::_project::project_ir_joins::JoinUseRef;
    use pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowFilterResult as F;
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as N;
    use pietto_project_core::py::{NameExprOrDottedNameExpr, TableDefOrQueryDef as Def};
    use pietto_semantic::semantic::aggregates as sa;
    use std::collections::HashMap;
    let view = _aggregation_view(result);
    let terminal = view.terminal;
    let (input_filter, joined) = match result {
        A::ProjectConcreteJoinedAggregation(r) => {
            (Some(&r.input_filter), &r.input_filter.joined_semantics)
        }
        A::ProjectNonConcreteJoinedAggregation(r) => match &r.input_filter {
            F::ProjectConcreteJoinedRowFilter(f) => (Some(f), &f.joined_semantics),
            F::ProjectNonConcreteJoinedRowFilter(f) => (None, &f.joined_semantics),
        },
    };
    if !Arc::ptr_eq(joined, readiness) {
        return Err(value_error(
            "Current aggregate lost its retained row semantics.",
        ));
    }
    let input_filter = match (input_filter, terminal) {
        (Some(input_filter), _) => input_filter,
        (None, terminal) => {
            if !terminal.is_some_and(|r| {
                r.reason == Reason::UpstreamFilterNonConcrete
                    && r.mode.is_none()
                    && r.group_key_results.is_empty()
                    && r.aggregate_results.is_empty()
                    && r.stage_outputs.is_empty()
                    && r.selected_output_issues.is_empty()
                    && r.group_protections.is_empty()
                    && r.grain_linkages.is_empty()
                    && r.pair_linkages.is_empty()
                    && r.grain_blocker.is_none()
                    && r.satisfying.is_none()
                    && r.diagnostics.is_empty()
            }) {
                return Err(value_error(
                    "Upstream filter terminal cannot publish partial aggregate proof.",
                ));
            }
            return Ok(());
        }
    };
    let region = readiness.multifact_region();
    let (basis, index) = (
        &region.final_properties.relational.grain,
        &region.evidence()?.grain_index,
    );
    let definition = ja::_definition(input_filter)?;
    let key_results: Vec<KeyR> = match result {
        A::ProjectConcreteJoinedAggregation(r) => r
            .group_keys
            .iter()
            .map(|key| match key {
                ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(k) => {
                    KeyR::ProjectJoinedGroupKeyOccurrence(k.clone())
                }
                ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(k) => {
                    KeyR::ProjectJoinedComputedGroupKeyOccurrence(k.clone())
                }
            })
            .collect(),
        A::ProjectNonConcreteJoinedAggregation(r) => r.group_key_results.clone(),
    };
    let aggregate_results: Vec<AggR> = match result {
        A::ProjectConcreteJoinedAggregation(r) => r
            .aggregates
            .iter()
            .map(|item| AggR::ProjectJoinedAggregateOccurrence(item.clone()))
            .collect(),
        A::ProjectNonConcreteJoinedAggregation(r) => r.aggregate_results.clone(),
    };
    let (group_by, select_items) = match definition {
        Def::TableDef(id) => (ast.get(id).group_by_clause, &ast.get(id).select_items),
        Def::QueryDef(id) => (ast.get(id).group_by_clause, &ast.get(id).select_items),
    };
    let expected_keys: &[_] = match group_by {
        None => &[],
        Some(clause) => &ast.get(clause).items,
    };
    let mut expected_aggregates = Vec::new();
    for (position, &item) in select_items.iter().enumerate() {
        let expression = ast.get(item).expression;
        if matches!(expression, Expr::WindowExpr(_))
            || !sa::contains_semantic_aggregate(ast, expression)
        {
            continue;
        }
        let calls = match sa::aggregate_composition_leaves(ast, expression) {
            Some(parts) => parts
                .into_iter()
                .filter(|part| sa::is_semantic_aggregate_call(ast, *part))
                .collect(),
            None => vec![expression],
        };
        expected_aggregates.extend(calls.into_iter().map(|call| (position as i64, item, call)));
    }
    let key_header = |key: &KeyR| match key {
        KeyR::ProjectJoinedGroupKeyOccurrence(k) => {
            (k.input_filter.clone(), k.item, k.source_ordinal)
        }
        KeyR::ProjectJoinedComputedGroupKeyOccurrence(k) => {
            (k.input_filter.clone(), k.item, k.source_ordinal)
        }
        KeyR::ProjectJoinedGroupKeyIssue(k) => (k.input_filter.clone(), k.item, k.source_ordinal),
    };
    let aggregate_header = |item: &AggR| match item {
        AggR::ProjectJoinedAggregateOccurrence(a) => (
            a.input_filter.clone(),
            a.item,
            a.selected_output_ordinal,
            Some(a.call),
        ),
        AggR::ProjectJoinedAggregateIssue(a) => (
            a.input_filter.clone(),
            a.item,
            a.selected_output_ordinal,
            None,
        ),
    };
    if view.mode != Some(ja::_mode(ast, &definition))
        || key_results.len() != expected_keys.len()
        || key_results
            .iter()
            .zip(expected_keys)
            .enumerate()
            .any(|(position, (key, item))| {
                let (filter, key_item, ordinal) = key_header(key);
                !Arc::ptr_eq(&filter, input_filter)
                    || key_item != *item
                    || ordinal != position as i64
            })
        || aggregate_results.len() != expected_aggregates.len()
        || aggregate_results.iter().zip(&expected_aggregates).any(
            |(item, (position, source, call))| {
                let (filter, item_source, ordinal, item_call) = aggregate_header(item);
                !Arc::ptr_eq(&filter, input_filter)
                    || item_source != *source
                    || ordinal != *position
                    || item_call.is_some_and(|item_call| Expr::CallExpr(item_call) != *call)
            },
        )
    {
        return Err(value_error(
            "Current aggregate evidence must retain authored occurrence order.",
        ));
    }
    let keys: Vec<ProjectJoinedAnyGroupKey> = key_results
        .iter()
        .filter_map(|key| match key {
            KeyR::ProjectJoinedGroupKeyOccurrence(k) => Some(
                ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(k.clone()),
            ),
            KeyR::ProjectJoinedComputedGroupKeyOccurrence(k) => {
                Some(ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(k.clone()))
            }
            KeyR::ProjectJoinedGroupKeyIssue(_) => None,
        })
        .collect();
    let aggregates: Vec<_> = aggregate_results
        .iter()
        .filter_map(|item| match item {
            AggR::ProjectJoinedAggregateOccurrence(a) => Some(a.clone()),
            AggR::ProjectJoinedAggregateIssue(_) => None,
        })
        .collect();
    if !_same_objects(&input_filter.fields, &readiness.fields)
        || !Arc::ptr_eq(&input_filter.namespace, &readiness.post_let)
    {
        return Err(value_error(
            "Current filter must retain every exact input field.",
        ));
    }
    for key in &keys {
        let (item, actual) = match key {
            ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(k) => {
                (k.item, k.resolutions.clone())
            }
            ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(k) => (
                k.item,
                vec![N::ProjectJoinedLetReferenceResolution(
                    k.resolutions.0.clone(),
                )],
            ),
        };
        let expression = match ast.get(item).key {
            NameOrDotted::NameExpr(id) => NameExprOrDottedNameExpr::NameExpr(id),
            NameOrDotted::DottedNameExpr(id) => NameExprOrDottedNameExpr::DottedNameExpr(id),
        };
        let (resolutions, source_field, computed_key) =
            ja::_direct_field_resolution(ast, input_filter, &expression, true)?;
        if actual.len() != resolutions.len()
            || actual
                .iter()
                .zip(&resolutions)
                .any(|(actual, expected)| !_same_resolution(actual, expected))
        {
            return Err(value_error(
                "Current group key lost its exact resolved reference path.",
            ));
        }
        let valid_key = match key {
            ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(k) => {
                !computed_key
                    && source_field
                        .as_ref()
                        .is_some_and(|field| Arc::ptr_eq(&k.field_semantics, field))
                    && resolutions
                        .last()
                        .is_some_and(|last| k.effective_expression == last.reference().expression)
            }
            ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(k) => {
                computed_key
                    && resolutions.len() == 1
                    && _same_objects(
                        &k.field_dependencies,
                        &ja::_let_field_dependencies(ast, input_filter, &k.let_value())?,
                    )
            }
        };
        if !valid_key {
            return Err(value_error("Current group key borrowed field semantics."));
        }
    }
    for aggregate in &aggregates {
        let call = Expr::CallExpr(aggregate.call);
        if sa::semantic_aggregate_call_name(ast, call).as_deref()
            != Some(aggregate.function_name.as_str())
        {
            return Err(value_error(
                "Current aggregate lost its exact canonical function.",
            ));
        }
        let arguments = &ast.get(aggregate.call).arguments;
        let dependencies = match arguments.first() {
            Some(&first) => {
                let Some(analysis) = aggregate.argument_analysis.as_ref().filter(|analysis| {
                    analysis.expression == first
                        && Arc::ptr_eq(&analysis.namespace, &input_filter.namespace)
                }) else {
                    return Err(value_error(
                        "Current aggregate lost its exact argument analysis.",
                    ));
                };
                // A distinct-tuple count reads its other fields as written.
                let mut dependencies = ja::_resolved_field_dependencies(
                    ast,
                    input_filter,
                    &input_filter.namespace,
                    analysis.normalized_expression(),
                    &analysis.existence_values,
                )?;
                if sa::is_count_distinct_tuple(ast, call) {
                    for &member in &arguments[1..] {
                        dependencies.extend(ja::_resolved_field_dependencies(
                            ast,
                            input_filter,
                            &input_filter.namespace,
                            member,
                            &[],
                        )?);
                    }
                }
                dependencies
            }
            None => {
                if aggregate.argument_analysis.is_some() {
                    return Err(value_error(
                        "Zero-argument aggregate cannot retain argument analysis.",
                    ));
                }
                Vec::new()
            }
        };
        if aggregate.field_dependencies.len() != dependencies.len()
            || aggregate.field_dependencies.iter().zip(&dependencies).any(
                |(dependency, (reference, resolution, let_path, source_field))| {
                    !Arc::ptr_eq(&dependency.input_filter, input_filter)
                        || dependency.item != aggregate.item
                        || dependency.selected_output_ordinal != aggregate.selected_output_ordinal
                        || !Arc::ptr_eq(&dependency.reference, &dependency.resolution.reference)
                        || dependency.reference.expression != reference.expression
                        || !Arc::ptr_eq(&dependency.reference.environment, &reference.environment)
                        || !_same_optional(&dependency.resolution.target, &resolution.target)
                        || !_same_objects(&dependency.let_path, let_path)
                        || !Arc::ptr_eq(&dependency.field_semantics, source_field)
                },
            )
        {
            return Err(value_error(
                "Current aggregate must retain every ordered field read.",
            ));
        }
    }
    _check_current_protections(ast, group_by, result, &keys, &region)?;
    // Asked again of the relations, not taken from what the build found.
    // Only aggregates that read every row need no key of an input whose rows have none.
    let mut unnamed = false;
    if basis.state == State::Unknown {
        for aggregate in &aggregates {
            unnamed |= !ja::reads_every_row(ast, aggregate)?;
        }
    }
    let calls = if unnamed || view.grain_linkages.iter().any(|link| link.read_once) {
        ja::calls_read_once(ast, input_filter, reads)
    } else {
        HashMap::new()
    };
    let unnamed = unnamed && !ja::unnamed_rows_read_once(ast, &aggregates, &calls);
    let link_aggregates: &[_] = if basis.state == State::Unknown {
        &[]
    } else {
        &aggregates
    };
    let linked: Vec<_> = view
        .grain_linkages
        .iter()
        .map(|link| link.aggregate.clone())
        .collect();
    if !_same_objects(&linked, link_aggregates) {
        return Err(value_error(
            "Current aggregate grain links must cover every retained aggregate.",
        ));
    }
    let protected_factors: Vec<_> = view
        .group_protections
        .iter()
        .flat_map(|protection| protection.protected_factors.iter().cloned())
        .collect();
    let protected = ja::_ordered_factors(&basis.active, &protected_factors)?;
    let computed = if view.grain_linkages.is_empty() {
        Vec::new()
    } else {
        let reads: Vec<_> = keys
            .iter()
            .filter_map(|key| match key {
                ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(k) => Some(k),
                ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(_) => None,
            })
            .flat_map(|key| key.field_dependencies.iter())
            .map(|read| {
                (
                    read.input_properties.grain.clone(),
                    IntroductionUse::ProjectIRJoinInputUseOccurrence(read.introduction_use()),
                )
            })
            .collect();
        ja::computed_key_factors(basis, &reads)?
    };
    let joins: Vec<_> = region
        .region
        .joins
        .iter()
        .map(|join| {
            let uses: Vec<_> = join
                .input_uses
                .iter()
                .map(|use_| JoinUseRef::Project(use_.r#ref.clone()))
                .collect();
            (join.clone(), uses)
        })
        .collect();
    for link in view.grain_linkages {
        let aggregate = &link.aggregate;
        let reads: Vec<_> = aggregate
            .field_dependencies
            .iter()
            .map(|dependency| {
                (
                    dependency.field_semantics.input_properties.grain.clone(),
                    IntroductionUse::ProjectIRJoinInputUseOccurrence(
                        dependency.field_semantics.introduction_use(),
                    ),
                )
            })
            .collect();
        let arguments = if link.read_once && calls.get(&aggregate.call) == Some(&true) {
            basis.active.clone()
        } else if let Some(values) = ja::argument_values(ast, aggregate, true)? {
            ja::conditional_factors(index, basis, &values, &protected)?
        } else {
            ja::resolved_argument_factors(
                basis,
                &aggregate.function_name,
                !ast.get(aggregate.call).arguments.is_empty(),
                &reads,
            )?
        };
        let combined = ja::_ordered_factors(
            &basis.active,
            &arguments
                .iter()
                .chain(&protected)
                .cloned()
                .collect::<Vec<_>>(),
        )?;
        if !(Arc::ptr_eq(&link.multifact_region, &region)
            && Arc::ptr_eq(&link.final_grain, basis)
            && _same_objects(&link.argument_factors, &arguments)
            && _same_objects(&link.group_protection_factors, &protected)
            && _same_objects(&link.computed_key_factors, &computed)
            && _current_factor_set_valid(&link.combined_seed, index, &combined))
        {
            return Err(value_error(
                "Current aggregate grain link lost its exact roots or seed.",
            ));
        }
        let closure = ja::aggregate_closure(
            index,
            &_current_orphan_dependencies(aggregate, &keys, &region, ast)?,
            &link.combined_seed,
            &basis.active,
        )?;
        let (context, full) = (&link.contextual_grain, &link.final_comparison.right);
        let state = if closure.factors.is_empty() {
            State::Global
        } else {
            State::Factorized
        };
        if !(_current_factor_set_valid(&link.closure, index, &closure.factors)
            && Arc::ptr_eq(&context.authority, basis)
            && context.evidence.py_id() == aggregate.py_id()
            && context.state == state
            && _same_objects(&context.factors, &closure.factors)
            && Arc::ptr_eq(&full.authority, basis)
            && full.evidence.py_id() == region.final_properties.py_id()
            && full.state == basis.state
            && _same_objects(&full.factors, &basis.active)
            && _current_comparison_valid(&link.final_comparison, index, context, full))
        {
            return Err(value_error(
                "Current aggregate contextual grain lost its closure proof.",
            ));
        }
        let exposures = ja::resolved_multiplicity_exposures(&link.final_comparison, &joins)?;
        let (risks, requirements) = if exposures.is_empty() {
            (Vec::new(), Vec::new())
        } else {
            (
                vec![mf::ProjectMultiFactMultiplicityRisk::FanoutRisk],
                vec![mf::ProjectMultiFactRequirement::AggregateAlgebraRequired],
            )
        };
        if link.multiplicity_exposures.len() != exposures.len()
            || link.multiplicity_exposures.iter().zip(&exposures).any(
                |(exposure, (join, factors))| {
                    !Arc::ptr_eq(&exposure.join, join)
                        || !_same_objects(&exposure.factor_additions, factors)
                },
            )
            || link.multiplicity_risks != risks
            || link.requirements != requirements
        {
            return Err(value_error(
                "Current aggregate fanout must retain every exact exposure.",
            ));
        }
    }
    let pairs: Vec<_> = view
        .grain_linkages
        .iter()
        .enumerate()
        .flat_map(|(position, left)| {
            (view.grain_linkages.iter().enumerate())
                .skip(position + 1)
                .map(move |(other, right)| ((position, other), left, right))
        })
        .collect();
    if view.pair_linkages.len() != pairs.len() {
        return Err(value_error(
            "Current aggregate pairs must retain every ordered pair.",
        ));
    }
    let links = if pairs.is_empty() {
        &[]
    } else {
        view.grain_linkages
    };
    let mut checks = CurrentPairs::new(region.evidence()?, links)?;
    for (pair, &(positions, left, right)) in view.pair_linkages.iter().zip(&pairs) {
        if !(Arc::ptr_eq(&pair.left, left)
            && Arc::ptr_eq(&pair.right, right)
            && checks.comparison_valid(pair, positions))
        {
            return Err(value_error(
                "Current aggregate pair lost its exact participants.",
            ));
        }
        _check_current_common(pair, &mut checks, positions)?;
        let (structural, finer, chasms) = ja::resolved_pair_shape(
            &left.contextual_grain,
            &right.contextual_grain,
            &pair.grain_comparison,
            &pair.common_grain,
        );
        let mut risks = Vec::new();
        if !left.multiplicity_exposures.is_empty() || !right.multiplicity_exposures.is_empty() {
            risks.push(mf::ProjectMultiFactMultiplicityRisk::FanoutRisk);
        }
        if !chasms.is_empty() {
            risks.push(mf::ProjectMultiFactMultiplicityRisk::CrossFactMultiplication);
        }
        let required = structural == mf::ProjectMultiFactStructuralAlignment::ReaggregationRequired
            || !risks.is_empty();
        let finer_valid = match (&pair.finer, finer) {
            (None, None) => true,
            (Some(actual), Some(side)) => Arc::ptr_eq(actual, if side == 0 { left } else { right }),
            _ => false,
        };
        let requirements = if required {
            vec![mf::ProjectMultiFactRequirement::AggregateAlgebraRequired]
        } else {
            Vec::new()
        };
        if !(pair.structural == structural
            && finer_valid
            && _same_objects(&pair.chasm_candidates, &chasms)
            && pair.multiplicity_risks == risks
            && pair.requirements == requirements)
        {
            return Err(value_error(
                "Current aggregate pair cannot omit risks or choose candidates.",
            ));
        }
    }
    let has_risk = view
        .grain_linkages
        .iter()
        .any(|link| !link.requirements.is_empty())
        || view
            .pair_linkages
            .iter()
            .any(|pair| !pair.requirements.is_empty());
    if let Some(r) = terminal {
        let expected = if key_results
            .iter()
            .any(|key| matches!(key, KeyR::ProjectJoinedGroupKeyIssue(_)))
        {
            Some(Reason::GroupKeyNonConcrete)
        } else if aggregate_results
            .iter()
            .any(|item| matches!(item, AggR::ProjectJoinedAggregateIssue(_)))
        {
            Some(Reason::AggregateNonConcrete)
        } else if !r.selected_output_issues.is_empty() {
            Some(Reason::SelectedOutputNonConcrete)
        } else if unnamed {
            Some(Reason::IntrinsicGrainNonConcrete)
        } else if has_risk {
            Some(Reason::AggregateAlgebraRequired)
        } else if r.satisfying.as_ref().is_some_and(|satisfying| {
            satisfying.status == ja::ProjectJoinedSatisfyingStatus::NonConcrete
        }) {
            Some(Reason::SatisfyingNonConcrete)
        } else {
            None
        };
        let blocker_valid = if expected == Some(Reason::IntrinsicGrainNonConcrete) {
            r.grain_blocker
                .as_ref()
                .is_some_and(|blocker| Arc::ptr_eq(blocker, basis))
        } else {
            r.grain_blocker.is_none()
        };
        if Some(r.reason) != expected || !blocker_valid {
            return Err(value_error(
                "Current aggregate terminal lost its actual blocking proof.",
            ));
        }
    } else if has_risk || unnamed {
        return Err(value_error(
            "Concrete aggregate cannot retain unresolved risk.",
        ));
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:3885`
///
/// Check retained current proofs even when their owner allocates no IR.
pub fn _verify_current_proofs(
    root: &std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<std::sync::Arc<
        crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationIssue,
    >>,
    ast: &Ast,
) -> Result<(), PyError> {
    use pietto_project_core::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43 as Readiness;
    use pietto_project_core::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion as Event;
    let overlay = &root.completed.effective_outputs;
    let (regions, readiness_values) = (&overlay.current_regions, &overlay.current_readiness);
    let region_owners: Vec<_> = regions
        .iter()
        .map(|region| region.ledger.owner.clone())
        .collect();
    let scheduled: Vec<_> = overlay
        .schedule
        .iter()
        .filter(|owner| {
            regions
                .iter()
                .any(|region| Arc::ptr_eq(&region.ledger.owner, owner))
        })
        .cloned()
        .collect();
    let events: Vec<_> = overlay
        .allocation_events
        .iter()
        .filter_map(|event| match event {
            Event::ProjectCurrentJoinRegion(region) => Some(region.clone()),
            Event::ProjectCurrentMaterializedInput(_) => None,
        })
        .collect();
    if !(regions.len() == readiness_values.len()
        && _same_objects(&region_owners, &scheduled)
        && _same_objects(regions, &events))
    {
        _record(
            issues,
            ProjectIRQueryBlockVerificationIssueKind::SemanticEvidence,
            None,
        );
        return Ok(());
    }
    let mut tails = overlay.current_tails.iter();
    let mut reads = ProjectReads::default();
    for (region, readiness) in regions.iter().zip(readiness_values) {
        let tail = match readiness {
            Readiness::ProjectConcreteJoinedRowSemantics(_) => tails.next(),
            Readiness::ProjectNonConcreteJoinedRowSemantics(_) => None,
        };
        if _current_region_proofs(root, region, readiness, tail, &mut reads, ast).is_err() {
            _record(
                issues,
                ProjectIRQueryBlockVerificationIssueKind::SemanticEvidence,
                None,
            );
        }
    }
    if tails.next().is_some() {
        _record(
            issues,
            ProjectIRQueryBlockVerificationIssueKind::SemanticEvidence,
            None,
        );
    }
    Ok(())
}

/// The `try` body of `_verify_current_proofs` for one region (any `Err` is recorded).
fn _current_region_proofs(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    region: &Arc<cj::ProjectCurrentJoinRegion>,
    readiness: &pietto_project_core::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43,
    tail: Option<
        &Arc<pietto_project_core::_project::project_joined_qualify::ProjectJoinedQualifySet>,
    >,
    reads: &mut ProjectReads,
    ast: &Ast,
) -> Result<(), PyError> {
    use ja::ProjectJoinedAggregationResult as A;
    use pietto_project_core::_project::project_final_outputs::{
        ProjectCompletionBlocker as Blocker, ProjectEffectiveOutputCompletionEntry as E,
        ProjectEffectiveOutputCompletionTerminalReason as Reason,
    };
    use pietto_project_core::_project::project_joined_qualify::ProjectJoinedQualifyResult as Q;
    use pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowFilterResult as F;
    use pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowStageResult as WS;
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult as NS;
    use pietto_project_core::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43 as Readiness;
    use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Operative;
    let overlay = &root.completed.effective_outputs;
    let owners: Vec<_> = root
        .entries
        .iter()
        .filter(|entry| Arc::ptr_eq(&entry.owner(), &region.ledger.owner))
        .collect();
    let operative = match &overlay.operative_conditions {
        Some(Operative::ProjectJoinConditionSet(set)) => &set.entries,
        Some(Operative::ProjectJoinConditionCompletion(completion)) => &completion.entries,
        None => {
            return Err(value_error(
                "AttributeError: 'NoneType' object has no attribute 'entries'",
            ));
        }
    };
    let region_operative: Vec<_> = operative
        .iter()
        .filter(|condition| Arc::ptr_eq(&condition.ledger, &region.ledger))
        .cloned()
        .collect();
    if owners.len() != 1
        || !overlay
            .condition_authority
            .as_ref()
            .is_some_and(|authority| Arc::ptr_eq(&region.conditions, authority))
        || !_same_objects(&region.operative, &region_operative)
    {
        return Err(value_error(
            "Current proofs require one exact retained owner and condition root.",
        ));
    }
    let ir_entry = owners[0];
    // `owners[0].semantic_entry` when it is a completion terminal or a completed output; only a
    // terminal IR entry or a completed query-block output can hold one.
    let (completion_terminal, completed) = match ir_entry {
        ProjectIRQueryBlockEntry::ProjectIRQueryBlockTerminal(entry) => match &entry.semantic_entry
        {
            E::ProjectEffectiveOutputCompletionTerminal(semantic) => (Some(semantic.clone()), None),
            E::ProjectCompletedEffectiveOutput(semantic) => (None, Some(semantic.clone())),
            _ => (None, None),
        },
        ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) => {
            (None, Some(entry.semantic_entry.clone()))
        }
        _ => (None, None),
    };
    if completion_terminal.is_some()
        && !matches!(ir_entry, ProjectIRQueryBlockEntry::ProjectIRQueryBlockTerminal(entry)
            if entry.reason == ProjectIRQueryBlockTerminalReason::SemanticOutputNonConcrete
                && matches!(&entry.blocker, ProjectIRQueryBlockTerminalBlocker::SemanticEntry(blocker)
                    if blocker.py_id() == entry.semantic_entry.py_id())
                && Arc::ptr_eq(&entry.ending_allocation, &entry.starting_allocation))
    {
        return Err(value_error(
            "Current semantic terminal must retain its exact zero-allocation blocker.",
        ));
    }
    let environment = match readiness {
        Readiness::ProjectConcreteJoinedRowSemantics(r) => &r.namespaces.binding_environment,
        Readiness::ProjectNonConcreteJoinedRowSemantics(r) => match &r.namespaces {
            NS::ProjectConcreteJoinedLetNamespaces(n) => &n.binding_environment,
            NS::ProjectNonConcreteJoinedLetNamespaces(n) => &n.binding_environment,
        },
    };
    let source = &environment.row_source;
    if !Arc::ptr_eq(&source.region, region)
        || !Arc::ptr_eq(&source.base_verification, &overlay.base.verification)
    {
        return Err(value_error(
            "Current readiness cannot borrow a region root.",
        ));
    }
    _check_current_join_properties(region)?;
    let readiness = match readiness {
        Readiness::ProjectConcreteJoinedRowSemantics(readiness) => readiness,
        Readiness::ProjectNonConcreteJoinedRowSemantics(readiness) => {
            if !completion_terminal.as_ref().is_some_and(|semantic| {
                semantic
                    .current_region
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, region))
                    && semantic.joined_qualify.is_none()
                    && semantic.reason == Reason::CurrentJoinTailNonConcrete
                    && matches!(&semantic.blocker,
                        Blocker::ProjectNonConcreteJoinedRowSemantics(blocker)
                            if Arc::ptr_eq(blocker, readiness))
            }) {
                return Err(value_error(
                    "Current readiness terminal lost its exact blocker.",
                ));
            }
            return Ok(());
        }
    };
    _check_current_readiness(readiness, region)?;
    let Some(tail) = tail.filter(|tail| tail.results.len() == 1) else {
        return Err(value_error(
            "Current owner must retain its exact local tail.",
        ));
    };
    let aggregation_set = &tail.window_set.aggregation_set;
    let stage_inputs: Vec<usize> = tail
        .window_set
        .results
        .iter()
        .map(|stage| match stage {
            WS::ProjectConcreteJoinedWindowStage(s) => s.input_aggregation.py_id(),
            WS::ProjectNonConcreteJoinedWindowStage(s) => s.input_aggregation.py_id(),
        })
        .collect();
    let tail_stages: Vec<usize> = tail
        .results
        .iter()
        .map(|result| match result {
            Q::ProjectConcreteJoinedQualify(q) => q.window_stage.py_id(),
            Q::ProjectNonConcreteJoinedQualify(q) => q.window_stage.py_id(),
        })
        .collect();
    if stage_inputs
        != aggregation_set
            .results
            .iter()
            .map(PyId::py_id)
            .collect::<Vec<_>>()
        || tail_stages
            != tail
                .window_set
                .results
                .iter()
                .map(PyId::py_id)
                .collect::<Vec<_>>()
    {
        return Err(value_error(
            "Current tail must retain complete aggregate/window stage order.",
        ));
    }
    let filters = &aggregation_set.filter_set;
    if !Arc::ptr_eq(&filters.completion, &overlay.base)
        || !filters
            .current_semantics
            .as_ref()
            .is_some_and(|semantics| Arc::ptr_eq(semantics, readiness))
        || aggregation_set.results.len() != filters.results.len()
    {
        return Err(value_error(
            "Current aggregate inventory lost its filter roots.",
        ));
    }
    let (qualifier, base_entry) = match (&completion_terminal, &completed) {
        (Some(semantic), _) => {
            if !semantic
                .current_region
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, region))
            {
                return Err(value_error("Current terminal lost its exact region."));
            }
            match &semantic.joined_qualify {
                Some(Q::ProjectNonConcreteJoinedQualify(qualifier)) => {
                    if semantic.reason != Reason::JoinedQualifyNonConcrete
                        || !matches!(&semantic.blocker,
                            Blocker::ProjectNonConcreteJoinedQualify(blocker)
                                if Arc::ptr_eq(blocker, qualifier))
                    {
                        return Err(value_error(
                            "Current terminal must retain its exact QUALIFY blocker.",
                        ));
                    }
                    (qualifier.py_id(), &semantic.base_entry)
                }
                Some(Q::ProjectConcreteJoinedQualify(qualifier))
                    if matches!(
                        semantic.reason,
                        Reason::DistinctNonConcrete
                            | Reason::ProjectionNonConcrete
                            | Reason::OrderNonConcrete
                            | Reason::LimitNonConcrete
                    ) =>
                {
                    (qualifier.py_id(), &semantic.base_entry)
                }
                _ => {
                    return Err(value_error(
                        "Current finalization terminal requires its concrete tail.",
                    ));
                }
            }
        }
        (None, Some(semantic)) => (semantic.root.py_id(), &semantic.base_entry),
        (None, None) => {
            return Err(value_error(
                "Current tail requires a completed or terminal owner.",
            ));
        }
    };
    if qualifier != tail.results[0].py_id() {
        return Err(value_error(
            "Current owner lost its exact retained tail result.",
        ));
    }
    for (result, input_filter) in aggregation_set.results.iter().zip(&filters.results) {
        let (filter_set, result_filter) = match result {
            A::ProjectConcreteJoinedAggregation(r) => (&r.filter_set, r.input_filter.py_id()),
            A::ProjectNonConcreteJoinedAggregation(r) => (&r.filter_set, r.input_filter.py_id()),
        };
        let entry = match input_filter {
            F::ProjectConcreteJoinedRowFilter(f) => &f.entry,
            F::ProjectNonConcreteJoinedRowFilter(f) => &f.entry,
        };
        if !Arc::ptr_eq(filter_set, filters)
            || result_filter != input_filter.py_id()
            || entry.py_id() != base_entry.py_id()
        {
            return Err(value_error(
                "Current aggregate results must retain complete filter order.",
            ));
        }
        _check_current_aggregate_result(result, readiness, reads, ast)?;
    }
    Ok(())
}

/// One factor's image across a prefix's inputs: `None` is Python's `_NO_IMAGE` (two inputs image
/// the same historical factor differently).
type FactorImages = std::collections::HashMap<usize, Option<ProjectGrainFactorIdentity>>;
/// One input's factor images (`id(old) -> new`).
type ScopedImages = std::collections::HashMap<usize, ProjectGrainFactorIdentity>;

/// The nested `factor_matches` of `_verify_composed_joins` (py 4488).
struct ComposedFactors<'a> {
    factor_images: &'a FactorImages,
    input_images: &'a std::collections::HashMap<usize, ScopedImages>,
    ref_images: &'a std::collections::HashMap<usize, IrRef>,
    /// The ids of the base plan's references.
    historical_refs: &'a HashSet<usize>,
    /// The JOIN factors that match, by id: a factor is the source of one in each later JOIN.
    matched: std::cell::RefCell<HashSet<(usize, usize)>>,
}

impl ComposedFactors<'_> {
    /// `ref_images.get(id(ref), ref if ref is historical else None)`.
    fn ref_image(&self, original: &IrRef) -> Option<IrRef> {
        let id = original.py_id();
        self.ref_images
            .get(&id)
            .cloned()
            .or_else(|| self.historical_refs.contains(&id).then(|| original.clone()))
    }

    fn matches(
        &self,
        old: &ProjectGrainFactorIdentity,
        new: &ProjectGrainFactorIdentity,
        scope: Option<&ScopedImages>,
    ) -> bool {
        let id = old.py_id();
        let known = match scope.and_then(|scope| scope.get(&id)) {
            Some(known) => Some(Some(known.clone())),
            None => self.factor_images.get(&id).cloned(),
        };
        if let Some(known) = known {
            return known.is_some_and(|known| known.py_id() == new.py_id());
        }
        let pair = (id, new.py_id());
        let ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(old) = old else {
            return pair.0 == pair.1;
        };
        let ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(new) = new else {
            return false;
        };
        if self.matched.borrow().contains(&pair) {
            return true;
        }
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ComposedFactors.matches");
        let inner = self.input_images.get(&old.introduction_use.py_id());
        let introduction = self.ref_image(&IrRef::ProjectIRUseRef(old.introduction_use.clone()));
        let nulling: Vec<Option<IrRef>> = old
            .nulling_joins
            .iter()
            .map(|r| self.ref_image(&IrRef::ProjectIRPlanNodeRef(r.clone())))
            .collect();
        let matches = introduction.is_some_and(|i| i.py_id() == new.introduction_use.py_id())
            && new.nulling_joins.len() == nulling.len()
            && new
                .nulling_joins
                .iter()
                .zip(&nulling)
                .all(|(a, b)| b.as_ref().is_some_and(|b| b.py_id() == a.py_id()))
            && self.matches(&base_identity(&old.base), &base_identity(&new.base), inner)
            && match (&old.source_factor, &new.source_factor) {
                (None, None) => true,
                (Some(o), Some(n)) => self.matches(
                    &ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(o.clone()),
                    &ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(n.clone()),
                    inner,
                ),
                _ => false,
            };
        if matches {
            self.matched.borrow_mut().insert(pair);
        }
        matches
    }

    /// py: `factor_tuple_matches`.
    fn tuple_matches(
        &self,
        old: &[ProjectGrainFactorIdentity],
        new: &[ProjectGrainFactorIdentity],
    ) -> bool {
        old.len() == new.len() && old.iter().zip(new).all(|(a, b)| self.matches(a, b, None))
    }
}

/// py: `_project/project_query_block_ir_verification.py:4366`. Independently check semantic
/// membership and every composed binary image.
pub fn _verify_composed_joins(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    _ast: &Ast,
) -> Result<(), PyError> {
    use ProjectIRQueryBlockVerificationIssueKind as K;
    use pietto_project_core::_project::project_current_join_inputs::materialized_input;
    use pietto_project_core::_project::project_ir::{
        _declaration_identity, ProjectIRStructuralUseOccurrence as S,
    };
    use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Operative;
    use std::collections::HashMap;
    let prefixes: Vec<&Arc<ProjectIRComposedJoinPrefix>> = root
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => {
                e.join_prefix.as_ref()
            }
            _ => None,
        })
        .collect();
    let ref_images: HashMap<usize, IrRef> = prefixes
        .iter()
        .flat_map(|prefix| prefix.ref_images.iter())
        .map(|(source, target)| (source.py_id(), target.clone()))
        .collect();
    let use_images: HashMap<usize, Arc<ProjectIRJoinInputUseOccurrence>> = prefixes
        .iter()
        .flat_map(|prefix| prefix.joins.iter())
        .flat_map(|join| join.inputs.iter())
        .map(|item| (item.source.py_id(), item.r#use.clone()))
        .collect();
    // Every joined tail reads a composed JOIN prefix: no authored JOIN joins by itself, so no
    // historical JOIN is retained.
    if root.entries.iter().any(|entry| {
        matches!(entry, ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e)
            if e.join_prefix.is_none()
                && matches!(e.semantic_entry.root, ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_)))
    }) {
        _record(issues, K::JoinReuse, None);
    }
    let base = &root.base_plan.structural_stage;
    let historical_refs: HashSet<usize> = base
        .nodes
        .iter()
        .map(|node| node.r#ref.py_id())
        .chain(base.uses.iter().map(|item| match item {
            S::ProjectIRUseOccurrence(u) => u.r#ref.py_id(),
            S::ProjectIROperatorFlowUseOccurrence(u) => u.r#ref.py_id(),
        }))
        .collect();
    let operative = match &root.completed.effective_outputs.operative_conditions {
        None => {
            if !prefixes.is_empty() {
                _record(issues, K::JoinReuse, None);
            }
            return Ok(());
        }
        Some(Operative::ProjectJoinConditionSet(set)) => &set.entries,
        Some(Operative::ProjectJoinConditionCompletion(set)) => &set.entries,
    };
    for entry in &root.entries {
        let ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
            continue;
        };
        let semantic = &entry.semantic_entry;
        let regions: Vec<_> = root
            .completed
            .effective_outputs
            .current_regions
            .iter()
            .filter(|region| Arc::ptr_eq(&region.ledger.owner, &semantic.owner))
            .collect();
        let Some(prefix) = &entry.join_prefix else {
            if !regions.is_empty() {
                _record(issues, K::JoinReuse, None);
            }
            continue;
        };
        if !Arc::ptr_eq(&prefix.semantic_entry, semantic)
            || !Arc::ptr_eq(&prefix.starting_allocation, &entry.starting_allocation)
        {
            _record(issues, K::JoinReuse, None);
            continue;
        }
        let mut valid = regions.len() == 1
            && Arc::ptr_eq(&prefix.region, regions[0])
            && prefix.joins.len() == prefix.region.joins.len()
            && prefix.region.joins.len() == entry.join_properties.len()
            && match &semantic.root {
                ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(joined) => {
                    prefix
                        .joins
                        .iter()
                        .any(|join| Arc::ptr_eq(join, &prefix.final_join))
                        && Arc::ptr_eq(
                            &prefix.final_join.source.output,
                            &joined
                                .window_stage
                                .input_aggregation
                                .input_filter
                                .joined_semantics
                                .final_output(),
                        )
                        && matches!(&entry.source_properties.output,
                            ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(o)
                                if Arc::ptr_eq(o, &prefix.final_join.output))
                }
                ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_) => false,
            };
        let mut expected_pairs: Vec<(IrRef, IrRef)> = Vec::new();
        // Each input's images, and the one image across the inputs: two inputs may share one
        // historical factor that their producers no longer share, so a factor a JOIN introduces
        // at an input is imaged through that input.
        let mut factor_images: FactorImages = HashMap::new();
        let mut input_images: HashMap<usize, ScopedImages> = HashMap::new();
        for joined in &prefix.joins {
            for image in &joined.inputs {
                let Some(producer) = &image.producer else {
                    continue;
                };
                let Some(producer_entry) =
                    _entry_for_owner(root, producer).and_then(|entry| entry.concrete())
                else {
                    valid = false;
                    continue;
                };
                let old_factors = &image.source_properties.grain.factors;
                let active = producer_entry.active_properties();
                let new_factors = &active.relational.grain.factors;
                valid = valid && old_factors.len() == new_factors.len();
                let scoped = input_images.entry(image.source.r#ref.py_id()).or_default();
                for (old, new) in zip_strict(old_factors, new_factors)? {
                    let (old, new) = (&old.identity, &new.identity);
                    // A finished relation keeps its name; every other base factor was rebuilt.
                    if [old, new].into_iter().any(|factor| {
                        matches!(
                            factor,
                            ProjectGrainFactorIdentity::ProjectRelationGrainFactorIdentity(_)
                        )
                    }) {
                        valid = valid && old == new;
                    }
                    let id = old.py_id();
                    if scoped
                        .get(&id)
                        .is_some_and(|prior| prior.py_id() != new.py_id())
                    {
                        valid = false;
                    }
                    scoped.insert(id, new.clone());
                    let image = match factor_images.get(&id) {
                        None => Some(new.clone()),
                        Some(Some(prior)) if prior.py_id() == new.py_id() => Some(new.clone()),
                        Some(_) => None,
                    };
                    factor_images.insert(id, image);
                }
            }
        }
        let factors = ComposedFactors {
            factor_images: &factor_images,
            input_images: &input_images,
            ref_images: &ref_images,
            historical_refs: &historical_refs,
            matched: std::cell::RefCell::default(),
        };
        if prefix.joins.len() != prefix.region.joins.len()
            || prefix.joins.len() != entry.join_properties.len()
        {
            return Err(value_error("zip() argument 2 is shorter than argument 1"));
        }
        let mut previous: HashMap<usize, Arc<ProjectIRJoinRowOutput>> = HashMap::new();
        for ((joined, original), result_properties) in prefix
            .joins
            .iter()
            .zip(&prefix.region.joins)
            .zip(&entry.join_properties)
        {
            let properties = &result_properties.relational;
            let conditions: Vec<_> = operative
                .iter()
                .filter(|c| {
                    Arc::ptr_eq(&c.ledger, &prefix.region.ledger)
                        && Arc::ptr_eq(&c.r#use, &original.r#use)
                })
                .collect();
            let sources: Vec<_> = prefix
                .region
                .join_properties
                .iter()
                .filter(|p| std::ptr::eq(p.join.as_ptr(), Arc::as_ptr(original)))
                .map(|p| p.relational.clone())
                .collect();
            valid = valid
                && Arc::ptr_eq(&joined.source, original)
                && conditions.len() == 1
                && Arc::ptr_eq(&joined.condition, conditions[0])
                && sources.len() == 1
                && Arc::ptr_eq(&joined.source_properties, &sources[0]);
            valid = valid
                && joined.inputs.len() == 2
                && matches!(&properties.output,
                    ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(o) if Arc::ptr_eq(o, &joined.output))
                && Arc::ptr_eq(&joined.output.occurrence.producer, &joined.node);
            expected_pairs.push((
                IrRef::ProjectIRPlanNodeRef(original.node.r#ref.clone()),
                IrRef::ProjectIRPlanNodeRef(joined.node.r#ref.clone()),
            ));
            let original_sources = [&original.left_input, &original.right_input];
            for (ordinal, image) in joined.inputs.iter().enumerate() {
                let source = *py_index(&original_sources, ordinal as i64)?;
                valid = valid
                    && Arc::ptr_eq(
                        &image.source,
                        py_index(&original.input_uses, ordinal as i64)?,
                    )
                    && Arc::ptr_eq(&image.source_properties, source)
                    && image.r#use.slot.input_ordinal == ordinal as i64
                    && Arc::ptr_eq(&image.r#use.slot.consumer, &joined.node);
                if let Some(local) = previous.get(&source.output.py_id()) {
                    valid = valid
                        && image.producer.is_none()
                        && Arc::ptr_eq(&image.r#use.output, &local.occurrence);
                } else {
                    let expected_owners: Vec<Arc<ProjectDeclarationOccurrence>> =
                        if let Some(materialized) = materialized_input(&source.output) {
                            vec![materialized.authority.owner()]
                        } else {
                            let occurrence =
                                row_output_occurrence(&source.output).ok_or_else(|| {
                                    value_error("AttributeError: output has no 'occurrence'")
                                })?;
                            match &occurrence.anchor {
                                ProjectIROutputAnchor::ProjectIRRelationAnchor(anchor) => root
                                    .owners
                                    .iter()
                                    .filter(|owner| {
                                        *_declaration_identity(owner) == *anchor.identity
                                    })
                                    .cloned()
                                    .collect(),
                                _ => Vec::new(),
                            }
                        };
                    valid = valid
                        && expected_owners.len() == 1
                        && image
                            .producer
                            .as_ref()
                            .is_some_and(|p| Arc::ptr_eq(p, &expected_owners[0]));
                    let output = image.producer.as_ref().and_then(|producer| {
                        _active_output(_entry_for_owner(root, producer).as_ref())
                    });
                    valid = valid && output.is_some_and(|o| Arc::ptr_eq(&image.r#use.output, &o));
                }
                expected_pairs.push((
                    IrRef::ProjectIRUseRef(image.source.r#ref.clone()),
                    IrRef::ProjectIRUseRef(image.r#use.r#ref.clone()),
                ));
                expected_pairs.push((
                    IrRef::ProjectIRInputSlotRef(image.source.slot.r#ref.clone()),
                    IrRef::ProjectIRInputSlotRef(image.r#use.slot.r#ref.clone()),
                ));
            }
            expected_pairs.push((
                IrRef::ProjectIROutputValueRef(original.output.occurrence.r#ref.clone()),
                IrRef::ProjectIROutputValueRef(joined.output.occurrence.r#ref.clone()),
            ));
            let (old_fields, new_fields) = (
                &original.output.row_shape.fields,
                &joined.output.row_shape.fields,
            );
            valid = valid && new_fields.len() == old_fields.len();
            for (old, new) in zip_strict(old_fields, new_fields)? {
                let introduction = use_images.get(&old.introduction_use.py_id());
                let nulling: Vec<Option<IrRef>> = old
                    .nulling_joins
                    .iter()
                    .map(|r| factors.ref_image(&IrRef::ProjectIRPlanNodeRef(r.clone())))
                    .collect();
                valid = valid
                    && new.field_position == old.field_position
                    && Arc::ptr_eq(&new.evidence, &old.evidence)
                    && new.effective_nullability == old.effective_nullability
                    && introduction.is_some_and(|i| Arc::ptr_eq(&new.introduction_use, i))
                    && new.nulling_joins.len() == nulling.len()
                    && new
                        .nulling_joins
                        .iter()
                        .zip(&nulling)
                        .all(|(a, b)| b.as_ref().is_some_and(|b| b.py_id() == a.py_id()));
            }
            let source_properties = &joined.source_properties;
            // shortcut: `grain.witness is joined.source_properties` is not checked: core types
            // the witness as the `Object` placeholder (the builder passes the source); check it
            // once core carries the witness.
            valid = valid
                && _property_shape_valid(properties)?
                && _fd_index_valid(properties)?
                && _class_signatures(properties) == _class_signatures(source_properties)
                && _actual_key_signatures(properties)?
                    == _actual_key_signatures(source_properties)?
                && (properties.fd_index_deferred()
                    || _actual_fd_signatures(properties)?
                        == _actual_fd_signatures(source_properties)?)
                && properties.grain.state == source_properties.grain.state
                && std::ptr::addr_eq(
                    Arc::as_ptr(&properties.grain.origin_set),
                    Arc::as_ptr(&root.grain_origins),
                );
            let (old_grain, new_grain) = (&source_properties.grain, &properties.grain);
            let identities = |grain: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain| -> Vec<ProjectGrainFactorIdentity> {
                grain.factors.iter().map(|f| f.identity.clone()).collect()
            };
            valid = valid
                && factors.tuple_matches(&identities(old_grain), &identities(new_grain))
                && factors.tuple_matches(&old_grain.active, &new_grain.active)
                && old_grain.dependencies.len() == new_grain.dependencies.len()
                && old_grain
                    .dependencies
                    .iter()
                    .zip(&new_grain.dependencies)
                    .all(|(a, b)| {
                        factors.tuple_matches(&a.determinants, &b.determinants)
                            && factors.tuple_matches(&a.dependents, &b.dependents)
                    });
            previous.insert(original.output.py_id(), joined.output.clone());
        }
        valid = valid
            && expected_pairs.len() == prefix.ref_images.len()
            && expected_pairs
                .iter()
                .zip(&prefix.ref_images)
                .all(|((a, b), (c, d))| a.py_id() == c.py_id() && b.py_id() == d.py_id());
        if !valid {
            _record(issues, K::JoinReuse, None);
        }
    }
    Ok(())
}

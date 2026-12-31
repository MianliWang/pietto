//! Projection order, strictness, equivalence and the final result boundary.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _KNOWN_DEFINITIONS, _KNOWN_EXPRESSIONS, _decimal_follows, _inventory, _same, Arc, Ast, Expr,
    Ident, MAX_RELATION_LIMIT, NodeId, NodeKind, OccDef, ProjectConcreteCompletedSemanticResult,
    ProjectIRConcreteQueryBlockEntry, ProjectSQLPlan, ProjectSQLPlanRef, ProjectSQLPlanRefKind,
    ProjectSQLPort, Raised, ValueTypeKind, at, id, occ_def_raw, operator_id, operator_kind,
    optional_child, project_row_field_to_semantic_value_type, py_index, resolved_limit,
    same_option, stage_key_ident, type_evidence_id, untyped_none, window_of,
};

/// py: `_project/project_sql_plan_verification.py:4643`
pub fn _order_input_linkage(
    ast: &Ast,
    order: Option<
        &pietto_project_core::_project::project_final_outputs::ProjectRelationOrderingResult,
    >,
    entry: &ProjectIRConcreteQueryBlockEntry,
    rows: Option<&crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority>,
    _aggregate: Option<
        &crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
    >,
    window: Option<&crate::_project::project_sql_plan_windows::ProjectSQLWindowAuthority>,
) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_expressions as row;
    use crate::_project::project_sql_plan_windows::Selected;
    use crate::py::ProjectModuleRelationSemanticFactsOrProjectConcreteNoJoinReplayEtc8c0b18 as Root;
    use crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority as Rows;
    use ProjectIRConcreteQueryBlockEntry as E;
    use pietto_project_core::_project::module_semantic_fact_preservation::{
        ProjectModuleCandidateBucketStatus as Status, ProjectModuleOrderReferenceRole,
    };
    use pietto_project_core::_project::project_final_outputs::{
        ProjectCompletedOutputSource as Output, ProjectFinalOutputRoot as FinalRoot,
        ProjectNoJoinScalarStatus, ProjectRelationOrderSource as S,
        ProjectRelationOrderingResult as Ordering, ProjectRetainedTarget as T,
    };
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as J;
    use pietto_project_core::_project::project_scalar_references::_source_field_parts;
    use pietto_project_core::py::ProjectModuleExpressionReferenceFactOrProjectScalarReferenceResolutionEtc47d45b as Res;
    let name_raw = |e: &pietto_project_core::py::NameExprOrDottedNameExpr| union_raw!(e; pietto_project_core::py::NameExprOrDottedNameExpr { NameExpr, DottedNameExpr });
    let Some(Ordering::ProjectRelationOrdering(order)) = order else {
        return Ok(false);
    };
    let owner = entry.owner();
    if !Arc::ptr_eq(&order.owner, &owner)
        || optional_child(ast, occ_def_raw(&owner.definition), "order_by_clause")?
            != Some(order.clause.raw())
    {
        return Ok(false);
    }
    let Some(inputs) = &order.inputs else {
        return Ok(false);
    };
    let clause_items = &ast.get(order.clause).items;
    if order.items.len() != clause_items.len() || inputs.len() != order.items.len() {
        return Ok(false);
    }
    let source_root = match entry {
        E::ProjectIRCompletedQueryBlockOutput(e) => match &e.semantic_entry.root {
            FinalRoot::ProjectConcreteNoJoinReplay(r) => {
                Root::ProjectConcreteNoJoinReplay(r.clone())
            }
            FinalRoot::ProjectConcreteJoinedQualify(r) => {
                Root::ProjectConcreteJoinedQualify(r.clone())
            }
        },
        E::ProjectIRReusedEffectiveOutput(e) => {
            Root::ProjectModuleRelationSemanticFacts(e.semantic_entry.fragment.semantic_facts())
        }
        E::ProjectIRReboundExistingOutput(e) => {
            Root::ProjectModuleRelationSemanticFacts(e.semantic_entry.fragment.semantic_facts())
        }
        _ => return Err(Raised::new("AttributeError", "fragment")),
    };
    for (ordinal, ((item, original), uses)) in
        order.items.iter().zip(clause_items).zip(inputs).enumerate()
    {
        let ordinal = ordinal as i64;
        let original_node = ast.get(*original);
        if !Arc::ptr_eq(&item.owner, &owner)
            || item.clause != order.clause
            || item.source_ordinal != ordinal
            || item.item != *original
            || item.expression.raw() != original_node.expression.raw()
            || item.direction.value() != original_node.direction.as_deref().unwrap_or("asc")
            || item.value_type.kind != ValueTypeKind::Known
        {
            return Ok(false);
        }
        let source = &item.source;
        let names = || -> Result<Vec<NodeId>, Raised> {
            Ok(row::scalar_nodes(ast, item.expression, &[], &|_| false)?
                .into_iter()
                .filter(|n| matches!(n, Expr::NameExpr(_) | Expr::DottedNameExpr(_)))
                .map(|n| n.raw())
                .collect())
        };
        let expected: Vec<NodeId> = match source {
            S::ProjectNoJoinScalarExpression(s) => {
                if s.expression.raw() != item.expression.raw()
                    || !s
                        .value_type
                        .as_ref()
                        .is_some_and(|t| Arc::ptr_eq(t, &item.value_type))
                {
                    return Ok(false);
                }
                let expected = names()?;
                let Some(Rows::ProjectSQLRowAuthority(rows)) = rows else {
                    return Ok(false);
                };
                if !Arc::ptr_eq(&s.owner, &owner)
                    || !Arc::ptr_eq(&s.input_schema, &rows.input_schema)
                    || !Arc::ptr_eq(&s.let_scope, &rows.let_scope)
                    || s.status != ProjectNoJoinScalarStatus::Concrete
                {
                    return Ok(false);
                }
                expected
            }
            S::ProjectConcreteJoinedNamespaceExpression(s) => {
                if s.expression.raw() != item.expression.raw()
                    || !Arc::ptr_eq(&s.value_type, &item.value_type)
                {
                    return Ok(false);
                }
                let expected = names()?;
                let Some(Rows::ProjectSQLJoinedRowAuthority(rows)) = rows else {
                    return Ok(false);
                };
                if !Arc::ptr_eq(&s.namespace, &rows.namespaces.post_let) {
                    return Ok(false);
                }
                expected
            }
            S::ProjectModuleWindowOutputFact(s) => {
                if !window.is_some_and(|w| {
                    w.selected.iter().any(|selected| {
                        matches!(selected, Selected::ProjectModuleWindowOutputFact(x) if Arc::ptr_eq(x, s))
                    })
                }) {
                    return Ok(false);
                }
                vec![item.expression.raw()]
            }
            S::ProjectSelectedWindowResultBinding(s) => {
                if !window.is_some_and(|w| {
                    w.selected.iter().any(|selected| {
                        matches!(selected, Selected::ProjectSelectedWindowResultBinding(x) if Arc::ptr_eq(x, s))
                    })
                }) {
                    return Ok(false);
                }
                vec![item.expression.raw()]
            }
            S::ProjectJoinedWindowInputBinding(s) => {
                let Root::ProjectConcreteJoinedQualify(root) = &source_root else {
                    return Ok(false);
                };
                if !root
                    .window_stage
                    .post_window
                    .pre_window
                    .bindings
                    .iter()
                    .any(|t| Arc::ptr_eq(t, s))
                {
                    return Ok(false);
                }
                vec![item.expression.raw()]
            }
            S::ProjectModuleSelectFact(s) => {
                let Expr::NameExpr(name) = item.expression else {
                    return Ok(false);
                };
                let name = ast.get(name).name.as_str();
                let index = usize::try_from(s.selected_output_ordinal).ok();
                // The output at that position of the relation's own SELECT, with its type.
                let output = match entry {
                    E::ProjectIRCompletedQueryBlockOutput(e) => index
                        .and_then(|i| e.semantic_entry.fields.get(i))
                        .filter(|f| {
                            matches!(
                                f.source,
                                Output::ProjectNoJoinScalarExpression(_)
                                    | Output::ProjectConcreteJoinedNamespaceExpression(_)
                            )
                        })
                        .map(|f| (&f.select_fact, &f.field)),
                    _ => match &source_root {
                        Root::ProjectModuleRelationSemanticFacts(facts) => index
                            .and_then(|i| facts.select_facts.get(i))
                            .filter(|f| f.aggregate_result_fact.is_none())
                            .and_then(|f| Some((f, f.field.as_ref()?))),
                        _ => None,
                    },
                };
                // An input field or a `let` name of the relation comes before its outputs.
                let input = match rows {
                    Some(Rows::ProjectSQLRowAuthority(rows)) => {
                        rows.input_schema.fields.contains_key(name)
                            || rows.let_scope.value_types.contains_key(name)
                    }
                    Some(Rows::ProjectSQLJoinedRowAuthority(rows)) => {
                        let scope = &rows.namespaces.post_let;
                        (scope.binding_environment.bindings.iter())
                            .flat_map(|binding| &binding.fields)
                            .any(|field| field.evidence.name == name)
                            || (scope.let_values.iter())
                                .any(|value| ast.get(value.occurrence.binding).name == name)
                    }
                    None => return Ok(false),
                };
                if input
                    || !Arc::ptr_eq(&s.owner, &owner)
                    || s.output_name.as_deref() != Some(name)
                    || !output.is_some_and(|(fact, field)| {
                        Arc::ptr_eq(fact, s)
                            && *project_row_field_to_semantic_value_type(
                                field,
                                field.nullability,
                                false,
                            ) == *item.value_type
                    })
                {
                    return Ok(false);
                }
                vec![item.expression.raw()]
            }
            S::ProjectModuleClauseDependencyFact(s) => {
                let dependencies = match &source_root {
                    Root::ProjectConcreteJoinedQualify(_) => return Ok(false),
                    Root::ProjectConcreteNoJoinReplay(r) => &r.clause_dependencies,
                    Root::ProjectModuleRelationSemanticFacts(f) => &f.clause_dependencies,
                };
                let occurrence = union_raw!(&s.source_occurrence; pietto_project_core::py::GroupByItemOrOrderItemOrNameExprOrCallExpr {
                    GroupByItem, OrderItem, NameExpr, CallExpr,
                });
                if !Arc::ptr_eq(&s.owner, &owner)
                    || s.source_ordinal != ordinal
                    || s.status != Status::Concrete
                    || !dependencies.iter().any(|f| Arc::ptr_eq(f, s))
                    || occurrence != item.item.raw()
                    || s.target_occurrences.len() != 1
                {
                    return Ok(false);
                }
                vec![item.expression.raw()]
            }
        };
        if uses.len() != expected.len()
            || uses
                .iter()
                .zip(&expected)
                .any(|(u, e)| u.expression.raw() != *e)
        {
            return Ok(false);
        }
        let types = crate::_project::project_sql_plan_results::order_types(item);
        for (position, r#use) in uses.iter().enumerate() {
            let position = position as i64;
            if !Arc::ptr_eq(&r#use.item, item)
                || r#use.position != position
                || !types
                    .get(&r#use.expression)
                    .is_some_and(|t| Arc::ptr_eq(t, &r#use.value_type))
            {
                return Ok(false);
            }
            let resolution = &r#use.resolution;
            match source {
                S::ProjectModuleSelectFact(s) => {
                    let Res::ProjectModuleSelectFact(verified) = resolution else {
                        return Ok(false);
                    };
                    if !Arc::ptr_eq(verified, s)
                        || !r#use.target.is(&T::SelectItem(s.item))
                        || !r#use.determination_target.is(&T::SelectItem(s.item))
                        || !Arc::ptr_eq(&r#use.value_type, &item.value_type)
                    {
                        return Ok(false);
                    }
                }
                S::ProjectNoJoinScalarExpression(s) => {
                    let Res::ProjectModuleExpressionReferenceFact(resolution) = resolution else {
                        return Ok(false);
                    };
                    if !Arc::ptr_eq(&resolution.owner, &owner)
                        || name_raw(&resolution.expression) != r#use.expression.raw()
                        || resolution.role
                            != pietto_project_core::py::Role::ProjectModuleOrderReferenceRole(
                                ProjectModuleOrderReferenceRole::OrderValue,
                            )
                        || resolution.container_ordinal != ordinal
                        || resolution.dependency_ordinal != position
                        || resolution.status != Status::Concrete
                    {
                        return Ok(false);
                    }
                    let target = match &resolution.input_field {
                        Some(field) => {
                            if !s
                                .input_schema
                                .fields
                                .values()
                                .any(|f| Arc::ptr_eq(f, field))
                            {
                                return Ok(false);
                            }
                            T::RowField(field.clone())
                        }
                        None => {
                            if resolution.let_candidates.len() != 1
                                || !s.let_scope.bindings.contains(&resolution.let_candidates[0])
                            {
                                return Ok(false);
                            }
                            T::LetBinding(resolution.let_candidates[0])
                        }
                    };
                    let determination = match &target {
                        T::LetBinding(binding) => T::Expression(ast.get(*binding).expression),
                        other => other.clone(),
                    };
                    if !r#use.target.is(&target) || !r#use.determination_target.is(&determination) {
                        return Ok(false);
                    }
                }
                S::ProjectConcreteJoinedNamespaceExpression(s) => {
                    let (resolution_id, determination, target, reference) = match resolution {
                        Res::ProjectJoinedLetReferenceResolution(r) => (
                            id(r),
                            T::LetValue(r.target.clone()),
                            T::LetOccurrence(r.target.occurrence.clone()),
                            &r.reference,
                        ),
                        Res::ProjectScalarReferenceResolution(r) => {
                            let target = r.target.clone().map_or(T::None, T::EnvironmentField);
                            (id(r), target.clone(), target, &r.reference)
                        }
                        _ => return Ok(false),
                    };
                    let at_position = usize::try_from(position)
                        .ok()
                        .and_then(|p| s.resolutions.get(p))
                        .map(|r| match r {
                            J::ProjectJoinedLetReferenceResolution(x) => id(x),
                            J::ProjectScalarReferenceResolution(x) => id(x),
                        });
                    if s.resolutions.len() != uses.len()
                        || at_position != Some(resolution_id)
                        || !r#use.determination_target.is(&determination)
                        || !r#use.target.is(&target)
                    {
                        return Ok(false);
                    }
                    let target_type = match resolution {
                        Res::ProjectJoinedLetReferenceResolution(r) => Some(&r.target.value_type),
                        Res::ProjectScalarReferenceResolution(r) => {
                            r.target.as_ref().map(|t| &t.value_type)
                        }
                        _ => None,
                    };
                    if name_raw(&reference.expression) != r#use.expression.raw()
                        || !Arc::ptr_eq(
                            &reference.environment,
                            &s.namespace.binding_environment.scalar_environment,
                        )
                        || !target_type.is_some_and(|t| Arc::ptr_eq(t, &r#use.value_type))
                    {
                        return Ok(false);
                    }
                    match resolution {
                        Res::ProjectJoinedLetReferenceResolution(r) => {
                            if !Arc::ptr_eq(&r.namespace, &s.namespace)
                                || !s
                                    .namespace
                                    .let_values
                                    .iter()
                                    .any(|v| Arc::ptr_eq(v, &r.target))
                            {
                                return Ok(false);
                            }
                        }
                        Res::ProjectScalarReferenceResolution(r) => {
                            let Some(target) = &r.target else {
                                return Ok(false);
                            };
                            if r.status != Status::Concrete
                                || target.position < 0
                                || r.candidates.len() != 1
                                || !Arc::ptr_eq(&r.candidates[0], target)
                                || !s
                                    .namespace
                                    .visible_fields()
                                    .iter()
                                    .any(|f| Arc::ptr_eq(f, target))
                            {
                                return Ok(false);
                            }
                            let (original_position, original_field, _) =
                                _source_field_parts(&target.source_field);
                            if target.position != original_position
                                || !Arc::ptr_eq(&target.evidence, &original_field)
                            {
                                return Ok(false);
                            }
                        }
                        _ => {}
                    }
                }
                _ => {
                    let same = match (resolution, source) {
                        (
                            Res::ProjectModuleClauseDependencyFact(a),
                            S::ProjectModuleClauseDependencyFact(b),
                        ) => Arc::ptr_eq(a, b),
                        (
                            Res::ProjectModuleWindowOutputFact(a),
                            S::ProjectModuleWindowOutputFact(b),
                        ) => Arc::ptr_eq(a, b),
                        (
                            Res::ProjectJoinedWindowInputBinding(a),
                            S::ProjectJoinedWindowInputBinding(b),
                        ) => Arc::ptr_eq(a, b),
                        (
                            Res::ProjectSelectedWindowResultBinding(a),
                            S::ProjectSelectedWindowResultBinding(b),
                        ) => Arc::ptr_eq(a, b),
                        _ => false,
                    };
                    if !same {
                        return Ok(false);
                    }
                    let (target, determination) = match source {
                        S::ProjectJoinedWindowInputBinding(s) => (
                            T::JoinedWindowInput(s.clone()),
                            s.stage_output.clone().map_or(T::None, T::StageOutput),
                        ),
                        S::ProjectModuleClauseDependencyFact(s) => {
                            let target = match at(&s.target_occurrences, 0)? {
                                pietto_project_core::py::SelectItemOrGroupByItem::SelectItem(x) => {
                                    T::SelectItem(*x)
                                }
                                pietto_project_core::py::SelectItemOrGroupByItem::GroupByItem(
                                    x,
                                ) => T::GroupByItem(*x),
                            };
                            (target.clone(), target)
                        }
                        S::ProjectModuleWindowOutputFact(s) => {
                            (T::WindowOutput(s.clone()), T::WindowOutput(s.clone()))
                        }
                        S::ProjectSelectedWindowResultBinding(s) => {
                            (T::SelectedWindow(s.clone()), T::SelectedWindow(s.clone()))
                        }
                        _ => return Ok(false),
                    };
                    if !r#use.target.is(&target) || !r#use.determination_target.is(&determination) {
                        return Ok(false);
                    }
                }
            }
        }
    }
    Ok(true)
}

/// py: `_project/project_sql_plan_verification.py:4867`
/// Check this supplied derivation; never search the FD graph for another proof.
pub fn _supplied_strict_proof(
    proof: &pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputDeterminationResult,
    properties: &pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
    seed_targets: &[pietto_project_core::_project::project_final_outputs::ProjectRetainedTarget],
    requested_targets: &[pietto_project_core::_project::project_final_outputs::ProjectRetainedTarget],
    target_index: &crate::_project::project_sql_plan_results::ClassTargetIndex,
) -> bool {
    use crate::_project::project_sql_plan_results::{ValueClassRef, class_targets};
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputDeterminationStatus;
    use pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength;
    use pietto_project_core::_project::project_value_fds::Mask;
    use std::collections::{HashMap, HashSet};
    if proof.status != ProjectIROutputDeterminationStatus::Proven {
        return false;
    }
    let index = &properties.fd_index;
    if properties
        .fields
        .iter()
        .enumerate()
        .any(|(position, field)| {
            field.field_position != position as i64 || !field.output.is(&properties.output)
        })
    {
        return false;
    }
    if index
        .universe
        .iter()
        .enumerate()
        .any(|(position, group)| index.positions.get(group) != Some(&(position as i64)))
        || index.positions.len() != index.universe.len()
    {
        return false;
    }
    let seed = class_targets(target_index, seed_targets);
    let requested = class_targets(target_index, requested_targets);
    if requested.iter().any(Option::is_none)
        || !Arc::ptr_eq(&proof.seed.index, index)
        || !Arc::ptr_eq(&proof.requested.index, index)
        || !Arc::ptr_eq(&proof.closure.seed, &proof.seed)
        || !Arc::ptr_eq(&proof.closure.classes.index, index)
    {
        return false;
    }
    let among = |targets: &[Option<ValueClassRef>]| -> Vec<ValueClassRef> {
        index
            .universe
            .iter()
            .filter(|group| targets.iter().flatten().any(|t| Arc::ptr_eq(t, group)))
            .cloned()
            .collect()
    };
    if !_same(&proof.seed.classes, &among(&seed))
        || !_same(&proof.requested.classes, &among(&requested))
    {
        return false;
    }
    let mut known: HashSet<usize> = proof.seed.classes.iter().map(id).collect();
    let universe: HashMap<usize, &ValueClassRef> = index
        .universe
        .iter()
        .map(|group| (id(group), group))
        .collect();
    if !_same(&index.universe, &properties.value_classes) || !_same(&index.facts, &properties.fds) {
        return false;
    }
    for step in &proof.closure.witness {
        let fact = &step.fact;
        if !index.facts.iter().any(|value| Arc::ptr_eq(value, fact))
            || fact.strength != ProjectRowUniquenessStrength::Strict
            || !index
                .strict_rules
                .iter()
                .any(|rule| Arc::ptr_eq(&rule.fact, fact))
            || index
                .lax_rules
                .iter()
                .any(|rule| Arc::ptr_eq(&rule.fact, fact))
            || !fact.output.is(&properties.output)
            || fact
                .determinants
                .iter()
                .any(|group| !known.contains(&id(group)))
        {
            return false;
        }
        let mut derived: Vec<ValueClassRef> = fact
            .dependents
            .iter()
            .filter(|group| !known.contains(&id(group)))
            .cloned()
            .collect();
        // The closure has them in the order of the universe.
        derived.sort_by_key(|group| index.positions.get(group).copied());
        if !_same(&step.derived, &derived)
            || derived.is_empty()
            || fact
                .determinants
                .iter()
                .chain(&fact.dependents)
                .any(|group| {
                    !universe
                        .get(&id(group))
                        .is_some_and(|u| Arc::ptr_eq(u, group))
                })
        {
            return false;
        }
        known.extend(derived.iter().map(id));
    }
    let closure: Vec<ValueClassRef> = index
        .universe
        .iter()
        .filter(|group| known.contains(&id(group)))
        .cloned()
        .collect();
    if !_same(&proof.closure.classes.classes, &closure)
        || proof
            .requested
            .classes
            .iter()
            .any(|group| !known.contains(&id(group)))
    {
        return false;
    }
    [&proof.seed, &proof.requested, &proof.closure.classes]
        .iter()
        .all(|classes| {
            let mask = index
                .universe
                .iter()
                .enumerate()
                .filter(|(_, group)| classes.classes.iter().any(|m| Arc::ptr_eq(m, group)))
                .fold(Mask::default(), |mask, (i, _)| mask.add(&Mask::bit(i)));
            classes.mask == mask
        })
}

/// py: `_project/project_sql_plan_verification.py:4964`
pub fn _equivalence_links(
    ast: &Ast,
    distinct: &crate::_project::project_sql_plan_results::ProjectSQLDistinct,
    entry: &ProjectIRConcreteQueryBlockEntry,
    completed: &ProjectConcreteCompletedSemanticResult,
) -> Result<bool, Raised> {
    use pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceField;
    use pietto_project_core::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput as Selected;
    use pietto_project_core::py::TableDefOrQueryDef as R;
    // `entry.semantic_entry.row_domain`: only a completed query block has one.
    let ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
        return Err(Raised::new("AttributeError", "row_domain"));
    };
    let source = &distinct.source;
    let semantic = &entry.semantic_entry;
    let owner = entry.owner();
    let (distinct_clause, select_items) =
        match crate::_project::project_sql_plan_windows::relation_definition(&owner.definition) {
            Some(R::TableDef(d)) => (ast.get(d).distinct_clause, ast.get(d).select_items.len()),
            Some(R::QueryDef(d)) => (ast.get(d).distinct_clause, ast.get(d).select_items.len()),
            None => return Err(Raised::new("AttributeError", "distinct_clause")),
        };
    // shortcut: the tuple identities `source.fields is semantic.fields` and
    // `equivalence.fields is source.fields` are compared element-wise (Rust copies tuples).
    if !semantic
        .row_domain
        .distinct
        .as_ref()
        .is_some_and(|d| Arc::ptr_eq(d, source))
        || !Arc::ptr_eq(&source.owner, &owner)
        || source.root != semantic.root
        || Some(source.clause) != distinct_clause
        || !_same(&source.fields, &semantic.fields)
        || !_same(&source.equivalence.fields, &source.fields)
        || !Arc::ptr_eq(&source.equivalence.types, &source.types)
        || !completed
            .semantic_result
            .module_type_source_resolutions
            .as_ref()
            .is_some_and(|t| Arc::ptr_eq(t, &source.types))
    {
        return Ok(false);
    }
    let fields = &source.equivalence.evidence;
    if source
        .fields
        .iter()
        .enumerate()
        .any(|(position, selected)| {
            !Arc::ptr_eq(&selected.owner, &owner)
                || selected.selected_output_ordinal != position as i64
                || selected.identity.field_position != position as i64
        })
    {
        return Ok(false);
    }
    if fields.is_empty()
        || fields.len() != source.fields.len()
        || fields.len() != select_items
        || distinct.global_input != source.global_input
        || !Arc::ptr_eq(&distinct.input_domain, &source.input_domain)
        || !Arc::ptr_eq(&distinct.origin, &source.origin)
        || !Arc::ptr_eq(&distinct.uniqueness, &source.uniqueness)
        || !source
            .uniqueness
            .distinct
            .upgrade()
            .is_some_and(|d| Arc::ptr_eq(&d, source))
        || !source.uniqueness.nulls_equal
        || !source
            .origin
            .witness
            .upgrade()
            .is_some_and(|d| Arc::ptr_eq(&d, source))
    {
        return Ok(false);
    }
    // (id, type_sources, field) of either selected class.
    let parts = |selected: &Selected| match selected {
        Selected::ProjectCompletedOutputField(s) => {
            (id(s), s.type_sources.clone(), s.field.clone())
        }
        Selected::ProjectRowEquivalenceInput(s) => (id(s), s.type_sources.clone(), s.field.clone()),
    };
    let mut pending: Vec<(Arc<ProjectRowEquivalenceField>, Selected)> = fields
        .iter()
        .zip(&source.fields)
        .map(|(value, selected)| {
            (
                value.clone(),
                Selected::ProjectCompletedOutputField(selected.clone()),
            )
        })
        .collect();
    let mut seen = std::collections::HashSet::new();
    let resolutions: std::collections::HashSet<usize> = source
        .types
        .environments
        .iter()
        .flat_map(|e| e.type_resolutions.iter().map(id))
        .collect();
    while let Some((value, selected)) = pending.pop() {
        let (selected_id, type_sources, field) = parts(&selected);
        if !seen.insert((id(&value), selected_id)) {
            continue;
        }
        // shortcut: `value.parents is selected.type_sources` is compared element-wise.
        if parts(&value.selected).0 != selected_id
            || !Arc::ptr_eq(&value.types, &source.types)
            || value.reason.is_some() && !untyped_none(&value)
            || !_same(&value.parents, &type_sources)
        {
            return Ok(false);
        }
        if value
            .resolution
            .as_ref()
            .is_some_and(|r| !resolutions.contains(&id(r)))
        {
            return Ok(false);
        }
        if let Some(field_def) = field.field_def {
            match &value.resolution {
                Some(resolution)
                    if resolution.reference.type_expr == ast.get(field_def).type_expr => {}
                _ => return Ok(false),
            }
        }
        if !_decimal_follows(&value, &field) {
            return Ok(false);
        }
        pending.extend(
            value
                .parents
                .iter()
                .map(|parent| (parent.clone(), parent.selected.clone())),
        );
    }
    Ok(true)
}

/// py: `_project/project_sql_plan_verification.py:5052`
pub fn _result_structure(ast: &Ast, plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan::{_operators, as_entry, strict_zip};
    use crate::_project::project_sql_plan_aggregation as aggregation;
    use crate::_project::project_sql_plan_expressions::{self as row, ProjectSQLStageKind};
    use crate::_project::project_sql_plan_results::KeyPlace as Place;
    use crate::_project::project_sql_plan_results::{
        self as results, ProjectSQLResultKind as Kind, ProjectSQLResultPort as Port,
        ProjectSQLResultPortKey as PortKey, ProjectSQLResultPortRole as Role,
    };
    use crate::_project::project_sql_plan_windows as windows;
    use crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as Op;
    use ProjectSQLPlanRefKind as K;
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::_project::project_final_outputs::{
        ProjectDistinctOrderProof as Proof, ProjectRelationOrderSource as OrderSource,
        ProjectRelationOrderingResult as Ordering, ProjectRetainedTarget as Target,
    };
    use pietto_qbir::_project::project_query_block_ir::{
        ProjectIRConcreteQueryBlockEntry as E, ProjectIRQueryBlockCardinality as Cardinality,
        ProjectIRQueryBlockOperatorEvidence as Evidence,
        ProjectIRQueryBlockSemanticFieldSource as FieldSource,
    };
    use std::collections::{HashMap, HashSet};
    type Ref = Arc<ProjectSQLPlanRef>;
    let key_error = || Raised::new("KeyError", "");
    // `take(name, count)`: the next `count` records of one inventory.
    fn take<'a, T>(values: &'a [T], cursor: &mut usize, count: usize) -> Result<&'a [T], Raised> {
        let start = *cursor;
        *cursor += count;
        let taken = window_of(values, start, count);
        if taken.len() != count {
            return Err(Raised::value_error("Incomplete result inventory"));
        }
        Ok(taken)
    }
    let refs = |ports: &[Arc<Port>]| ports.iter().map(|p| p.r#ref.clone()).collect::<Vec<_>>();
    let port_key = |key: &PortKey| match key {
        PortKey::Port(p) => Ident::Shared(id(p)),
        PortKey::Stage(k) => stage_key_ident(k),
        PortKey::OrderKey(item) => Ident::Node(item.raw()),
        PortKey::ValuesField(f) => Ident::Shared(id(f)),
        PortKey::SetField(f) => Ident::Shared(id(f)),
    };
    // `id(target)` of a retained target (`None` is Python's `None`, one shared id).
    let target_ident = |t: &Target| match t {
        Target::None => Ident::Shared(0),
        Target::EnvironmentField(x) => Ident::Shared(id(x)),
        Target::LetValue(x) => Ident::Shared(id(x)),
        Target::Expression(x) => Ident::Node(x.raw()),
        Target::RowField(x) => Ident::Shared(id(x)),
        Target::StageOutput(x) => Ident::Shared(id(x)),
        Target::SelectItem(x) => Ident::Node(x.raw()),
        Target::GroupByItem(x) => Ident::Node(x.raw()),
        Target::SelectedWindow(x) => Ident::Shared(id(x)),
        Target::WindowOutput(x) => Ident::Shared(id(x)),
        Target::CollectRead(x) => Ident::Shared(id(x)),
        Target::NestedCarry(x) => Ident::Shared(id(x)),
        Target::LetBinding(x) => Ident::Node(x.raw()),
        Target::LetOccurrence(x) => Ident::Shared(id(x)),
        Target::JoinedWindowInput(x) => Ident::Shared(id(x)),
        Target::ClauseDependency(x) => Ident::Shared(id(x)),
    };
    let same_targets =
        |a: &[Target], b: &[Target]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.is(y));
    // shortcut: Python compares the proof tuple by identity; Rust clones the enum, so its
    // members are compared by identity instead (same verdict for proofs read from one ProjectDistinct).
    let same_proof = |a: Option<&Proof>, b: Option<&Proof>| match (a, b) {
        (None, None) => true,
        (Some(Proof::Visible(i, s, r)), Some(Proof::Visible(j, t, q))) => {
            Arc::ptr_eq(i, j) && same_targets(s, t) && same_targets(r, q)
        }
        (Some(Proof::Determined(i, d)), Some(Proof::Determined(j, e))) => {
            Arc::ptr_eq(i, j) && Arc::ptr_eq(d, e)
        }
        _ => false,
    };
    let properties_id =
        |p: &crate::py::ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage| {
            union_id!(p; crate::py::ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage {
                ProjectIRQueryBlockResultProperties, ProjectIRPropertyStage,
            })
        };
    let scope = &plan.scope;
    let orderings = results::order_index(&scope.completed)?;
    let key_values = results::projected_key_values(plan);
    let mut class_indexes: HashMap<usize, results::ClassTargetIndex> = HashMap::new();
    if !(_inventory(
        &plan.result_boundaries,
        |v| &v.r#ref,
        scope,
        K::ResultBoundary,
    ) && _inventory(&plan.result_ports, |v| &v.r#ref, scope, K::ResultPort)
        && _inventory(&plan.distincts, |v| &v.r#ref, scope, K::Distinct)
        && _inventory(&plan.quotient_fields, |v| &v.r#ref, scope, K::QuotientField)
        && _inventory(&plan.orders, |v| &v.r#ref, scope, K::Order)
        && _inventory(&plan.order_items, |v| &v.r#ref, scope, K::OrderItem)
        && _inventory(
            &plan.order_expressions,
            |v| &v.r#ref,
            scope,
            K::OrderExpression,
        )
        && _inventory(&plan.order_uses, |v| &v.r#ref, scope, K::OrderUse)
        && _inventory(
            &plan.hidden_order_requirements,
            |v| &v.r#ref,
            scope,
            K::HiddenOrderRequirement,
        )
        && _inventory(&plan.result_limits, |v| &v.r#ref, scope, K::ResultLimit)
        && _inventory(&plan.result_exports, |v| &v.r#ref, scope, K::ResultExport))
    {
        return Ok(false);
    }
    let (mut c_boundaries, mut c_ports, mut c_distincts, mut c_quotients, mut c_orders) =
        (0_usize, 0_usize, 0_usize, 0_usize, 0_usize);
    let (mut c_items, mut c_expressions, mut c_uses, mut c_hidden, mut c_limits, mut c_exports) =
        (0_usize, 0_usize, 0_usize, 0_usize, 0_usize, 0_usize);
    let projections: HashMap<Ref, Ref> = plan
        .projections
        .iter()
        .map(|p| (p.export.clone(), p.r#ref.clone()))
        .chain(
            plan.aggregate_projections
                .iter()
                .map(|p| (p.export.clone(), p.r#ref.clone())),
        )
        .chain(
            plan.window_projections
                .iter()
                .map(|p| (p.export.clone(), p.r#ref.clone())),
        )
        .chain(
            plan.collects
                .iter()
                .map(|p| (p.export.clone(), p.r#ref.clone())),
        )
        .collect();
    let blocks: HashMap<Ref, _> = plan
        .blocks
        .iter()
        .filter(|b| b.kind == ProjectSQLStageKind::Projection)
        .map(|b| (b.definition.clone(), b))
        .collect();
    let stage_ports: HashMap<Ref, _> = plan
        .stage_ports
        .iter()
        .map(|p| (p.r#ref.clone(), p))
        .collect();
    let set_bodies: HashMap<Ref, _> = plan
        .set_bodies
        .iter()
        .map(|b| (b.definition.clone(), b))
        .collect();
    let set_columns: HashMap<Ref, Ref> = plan
        .set_columns
        .iter()
        .map(|c| (c.r#ref.clone(), c.output.clone()))
        .collect();
    let values_bodies: HashMap<Ref, _> = plan
        .values_bodies
        .iter()
        .map(|b| (b.definition.clone(), b))
        .collect();
    let values_columns: HashMap<Ref, Ref> = plan
        .values_columns
        .iter()
        .map(|c| (c.r#ref.clone(), c.output.clone()))
        .collect();
    for definition in &plan.bindings.definitions {
        let entry = &definition.entry;
        let owner = entry.owner();
        let kind = ast.kind(occ_def_raw(&owner.definition));
        if !_KNOWN_DEFINITIONS.contains(&kind) {
            return Ok(false);
        }
        if matches!(
            kind,
            NodeKind::SetRelationDef
                | NodeKind::ValuesRelationDef
                | NodeKind::TableFunctionRelationDef
        ) {
            // (body ref, outputs, columns, column outputs, the entry's semantic fields as
            // (id, id of `.field`)).
            let (body_ref, body_outputs, body_columns, columns_by_ref, semantics): (
                &Ref,
                &[Ref],
                &[Ref],
                &HashMap<Ref, Ref>,
                Vec<(usize, usize)>,
            ) = if kind == NodeKind::SetRelationDef {
                let E::ProjectIRCompletedSetOperationOutput(e) = entry else {
                    return Ok(false);
                };
                let body = *set_bodies.get(&definition.r#ref).ok_or_else(key_error)?;
                let semantics = e
                    .semantic_entry
                    .fields
                    .iter()
                    .map(|f| (id(f), id(&f.field)))
                    .collect();
                (
                    &body.r#ref,
                    &body.outputs,
                    &body.columns,
                    &set_columns,
                    semantics,
                )
            } else {
                let E::ProjectIRCompletedValuesOutput(e) = entry else {
                    return Ok(false);
                };
                let body = *values_bodies.get(&definition.r#ref).ok_or_else(key_error)?;
                let semantics = e
                    .semantic_entry
                    .fields
                    .iter()
                    .map(|f| (id(f), id(&f.field)))
                    .collect();
                (
                    &body.r#ref,
                    &body.outputs,
                    &body.columns,
                    &values_columns,
                    semantics,
                )
            };
            let outputs = take(&plan.result_ports, &mut c_ports, definition.exports.len())?;
            if !_same(body_outputs, &refs(outputs)) || body_columns.len() != outputs.len() {
                return Ok(false);
            }
            for (i, (((port, canonical), column_ref), (semantic, field))) in outputs
                .iter()
                .zip(&definition.exports)
                .zip(body_columns)
                .zip(&semantics)
                .enumerate()
            {
                let column_output = columns_by_ref.get(column_ref).ok_or_else(key_error)?;
                if !Arc::ptr_eq(&port.definition, &definition.r#ref)
                    || !Arc::ptr_eq(&port.boundary, body_ref)
                    || port.role != Role::Output
                    || port.position != i as i64
                    || !port
                        .canonical
                        .as_ref()
                        .is_some_and(|c| Arc::ptr_eq(c, canonical))
                    || port_key(&port.key) != Ident::Shared(*semantic)
                    || type_evidence_id(&port.type_evidence) != *field
                    || !Arc::ptr_eq(&port.source, column_ref)
                    || !Arc::ptr_eq(column_output, &port.r#ref)
                {
                    return Ok(false);
                }
            }
            strict_zip(&[
                outputs.len(),
                definition.exports.len(),
                body_columns.len(),
                semantics.len(),
            ])?;
            let exports = take(&plan.result_exports, &mut c_exports, outputs.len())?;
            if exports.iter().zip(&definition.exports).zip(outputs).any(
                |((image, canonical), port)| {
                    !Arc::ptr_eq(&image.definition, &definition.r#ref)
                        || !Arc::ptr_eq(&image.canonical, canonical)
                        || !Arc::ptr_eq(&image.port, &port.r#ref)
                },
            ) {
                return Ok(false);
            }
            continue;
        }
        let (distinct_clause, order_by_clause, limit_clause) = match &owner.definition {
            OccDef::Definition(D::TableDef(x)) => {
                let d = ast.get(*x);
                (d.distinct_clause, d.order_by_clause, d.limit_clause)
            }
            OccDef::Definition(D::QueryDef(x)) => {
                let d = ast.get(*x);
                (d.distinct_clause, d.order_by_clause, d.limit_clause)
            }
            _ => continue,
        };
        if let Some(clause) = order_by_clause
            && ast.get(clause).items.iter().any(|item| {
                !_KNOWN_EXPRESSIONS.contains(&ast.kind(ast.get(*item).expression.raw()))
            })
        {
            return Ok(false);
        }
        let mut expected_kinds = Vec::new();
        if distinct_clause.is_some() {
            expected_kinds.push("distinct");
        }
        if order_by_clause.is_some() {
            expected_kinds.push("relation_ordering");
        }
        if limit_clause.is_some() {
            expected_kinds.push("limit");
        }
        let operators: Vec<Op> = _operators(&as_entry(entry))
            .into_iter()
            .filter(|op| {
                matches!(
                    operator_kind(op),
                    "distinct" | "relation_ordering" | "limit"
                )
            })
            .collect();
        if operators.iter().map(operator_kind).collect::<Vec<_>>() != expected_kinds {
            return Ok(false);
        }
        let projection = *blocks.get(&definition.r#ref).ok_or_else(key_error)?;
        let aggregate = aggregation::authority(ast, &scope.completed, entry)?;
        let aggregate = aggregate.as_deref();
        let rows = row::row_authority(ast, &scope.completed, entry)?;
        let window = windows::authority(entry)?;
        // `Ordering::None` is Python's `None` result.
        let order = results::ordering(entry, &orderings).filter(|o| !matches!(o, Ordering::None));
        let quotient = results::distinct(entry);
        if quotient.is_none() != distinct_clause.is_none()
            || (order_by_clause.is_some()
                && !_order_input_linkage(
                    ast,
                    order.as_ref(),
                    entry,
                    rows.as_ref(),
                    aggregate,
                    window.as_deref(),
                )?)
        {
            return Ok(false);
        }
        let mut pre_projection: HashMap<Ident, &Arc<row::ProjectSQLStagePort>> = HashMap::new();
        for p in &projection.inputs {
            let port = *stage_ports.get(p).ok_or_else(key_error)?;
            pre_projection.insert(stage_key_ident(&port.key), port);
        }
        // (source, canonical, key, id of the type evidence)
        let mut specs: Vec<(Ref, Option<Arc<ProjectSQLPort>>, Ident, usize)> = Vec::new();
        for p in &definition.exports {
            let source = projections.get(&p.r#ref).ok_or_else(key_error)?;
            specs.push((
                source.clone(),
                Some(p.clone()),
                Ident::Shared(id(p)),
                id(&p.field.evidence),
            ));
        }
        if let (Some(order), None) = (&order, &quotient) {
            let Ordering::ProjectRelationOrdering(order) = order else {
                return Err(Raised::new("AttributeError", "inputs"));
            };
            let inputs = order
                .inputs
                .as_ref()
                .ok_or_else(|| Raised::new("TypeError", "'NoneType' object is not iterable"))?;
            for item in &order.items {
                if results::key_place(ast, item, false) != Some(Place::Projected) {
                    continue;
                }
                specs.push((
                    key_values.get(&item.item).ok_or_else(key_error)?.clone(),
                    None,
                    Ident::Node(item.item.raw()),
                    id(&item.value_type),
                ));
            }
            let mut seen: HashSet<Option<Ident>> = HashSet::new();
            for (item, uses) in order.items.iter().zip(inputs) {
                if results::key_place(ast, item, false).is_some() {
                    continue;
                }
                for r#use in uses {
                    let key = results::order_key(r#use, aggregate)?
                        .as_ref()
                        .map(stage_key_ident);
                    if results::composition_order(r#use, aggregate)? || !seen.insert(key) {
                        continue;
                    }
                    let (Some(key), Some(source)) = (key, key.and_then(|k| pre_projection.get(&k)))
                    else {
                        return Err(key_error());
                    };
                    specs.push((
                        source.r#ref.clone(),
                        None,
                        key,
                        type_evidence_id(&source.type_evidence),
                    ));
                }
            }
        }
        let mut carried = take(&plan.result_ports, &mut c_ports, specs.len())?;
        for (i, (port, (source, canonical, key, evidence))) in
            carried.iter().zip(&specs).enumerate()
        {
            if !Arc::ptr_eq(&port.definition, &definition.r#ref)
                || !Arc::ptr_eq(&port.boundary, &projection.r#ref)
                || port.role != Role::Projection
                || port.position != i as i64
                || !Arc::ptr_eq(&port.source, source)
                || !same_option(&port.canonical, canonical)
                || port_key(&port.key) != *key
                || type_evidence_id(&port.type_evidence) != *evidence
            {
                return Ok(false);
            }
        }
        let mut predecessor = projection.r#ref.clone();
        let targets = results::selected_targets(ast, &scope.completed, entry)?;
        for (position, operator) in operators.iter().enumerate() {
            let boundary = &take(&plan.result_boundaries, &mut c_boundaries, 1)?[0];
            if !Arc::ptr_eq(&boundary.definition, &definition.r#ref)
                || boundary.position != position as i64
                || boundary.kind.value() != operator_kind(operator)
                || !Arc::ptr_eq(&boundary.predecessor, &predecessor)
                || operator_id(&boundary.operator) != operator_id(operator)
                || properties_id(&boundary.properties)
                    != properties_id(&results::result_properties(entry, operator)?)
            {
                return Ok(false);
            }
            let inputs = take(&plan.result_ports, &mut c_ports, carried.len())?;
            let visible: Vec<&Arc<Port>> =
                inputs.iter().filter(|p| p.canonical.is_some()).collect();
            let outputs = take(&plan.result_ports, &mut c_ports, visible.len())?;
            if !_same(&boundary.inputs, &refs(inputs))
                || !_same(&boundary.outputs, &refs(outputs))
                || visible.len() != definition.exports.len()
                || visible
                    .iter()
                    .zip(&definition.exports)
                    .any(|(p, e)| !p.canonical.as_ref().is_some_and(|c| Arc::ptr_eq(c, e)))
            {
                return Ok(false);
            }
            let carried_sources: Vec<&Arc<Port>> = carried.iter().collect();
            for (role, values, sources) in [
                (Role::Input, inputs, &carried_sources),
                (Role::Output, outputs, &visible),
            ] {
                for (i, (port, original)) in values.iter().zip(sources.iter()).enumerate() {
                    if !Arc::ptr_eq(&port.definition, &definition.r#ref)
                        || !Arc::ptr_eq(&port.boundary, &boundary.r#ref)
                        || port.role != role
                        || port.position != i as i64
                        || !Arc::ptr_eq(&port.source, &original.r#ref)
                        || !same_option(&port.canonical, &original.canonical)
                        || port_key(&port.key) != port_key(&original.key)
                        || type_evidence_id(&port.type_evidence)
                            != type_evidence_id(&original.type_evidence)
                    {
                        return Ok(false);
                    }
                }
            }
            match boundary.kind {
                Kind::Distinct => {
                    let Some(quotient) = &quotient else {
                        return Ok(false);
                    };
                    let value = &take(&plan.distincts, &mut c_distincts, 1)?[0];
                    let compared = matches!(operator, Op::ProjectIRQueryBlockOperatorOccurrence(o)
                        if matches!(&o.evidence, Evidence::ProjectIRDistinctComparison(c) if Arc::ptr_eq(c, &value.comparison)));
                    if !Arc::ptr_eq(&value.boundary, &boundary.r#ref)
                        || !_equivalence_links(ast, value, entry, &scope.completed)?
                        || !compared
                        || !Arc::ptr_eq(&value.comparison.semantic, quotient)
                        || inputs.len() != definition.exports.len()
                    {
                        return Ok(false);
                    }
                    let comparison = &value.comparison;
                    let projection_ops: Vec<Op> = _operators(&as_entry(entry))
                        .into_iter()
                        .filter(|op| operator_kind(op) == "final_projection")
                        .collect();
                    let fields = comparison.fields();
                    if projection_ops.len() != 1
                        || !matches!(&projection_ops[0], Op::ProjectIRQueryBlockOperatorOccurrence(o)
                            if Arc::ptr_eq(o, &comparison.input_output.row_shape.operator))
                        || fields.len() != quotient.fields.len()
                        || fields.iter().zip(&quotient.fields).any(|(field, selected)| {
                            !matches!(&field.semantic_source, FieldSource::ProjectCompletedOutputField(s) if Arc::ptr_eq(s, selected))
                                || !field
                                    .final_identity
                                    .as_ref()
                                    .is_some_and(|i| Arc::ptr_eq(i, &selected.identity))
                        })
                    {
                        return Ok(false);
                    }
                    let quotient_fields =
                        take(&plan.quotient_fields, &mut c_quotients, inputs.len())?;
                    if !_same(
                        &value.fields,
                        &quotient_fields
                            .iter()
                            .map(|f| f.r#ref.clone())
                            .collect::<Vec<_>>(),
                    ) {
                        return Ok(false);
                    }
                    let evidence = &quotient.equivalence.evidence;
                    for (i, (((field, incoming), outgoing), evidence)) in quotient_fields
                        .iter()
                        .zip(inputs)
                        .zip(outputs)
                        .zip(evidence)
                        .enumerate()
                    {
                        if !Arc::ptr_eq(&field.distinct, &value.r#ref)
                            || field.position != i as i64
                            || !Arc::ptr_eq(&field.canonical, at(&definition.exports, i)?)
                            || !Arc::ptr_eq(&field.input, &incoming.r#ref)
                            || !Arc::ptr_eq(&field.output, &outgoing.r#ref)
                            || !Arc::ptr_eq(&field.equivalence, evidence)
                        {
                            return Ok(false);
                        }
                    }
                    strict_zip(&[
                        quotient_fields.len(),
                        inputs.len(),
                        outputs.len(),
                        evidence.len(),
                    ])?;
                }
                Kind::Order => {
                    let Some(Ordering::ProjectRelationOrdering(order)) = &order else {
                        return Ok(false);
                    };
                    let Some(order_inputs) = &order.inputs else {
                        return Ok(false);
                    };
                    let value = &take(&plan.orders, &mut c_orders, 1)?[0];
                    if !Arc::ptr_eq(&value.boundary, &boundary.r#ref)
                        || !Arc::ptr_eq(&value.source, order)
                    {
                        return Ok(false);
                    }
                    if matches!(entry, E::ProjectIRCompletedQueryBlockOutput(_))
                        && !matches!(operator, Op::ProjectIRQueryBlockOperatorOccurrence(o)
                            if matches!(&o.evidence, Evidence::ProjectRelationOrdering(x) if Arc::ptr_eq(x, order)))
                    {
                        return Ok(false);
                    }
                    let mut visible_targets: HashMap<Ident, Vec<Ref>> = HashMap::new();
                    for (original_targets, port) in targets.iter().zip(inputs) {
                        for target in original_targets {
                            visible_targets
                                .entry(target_ident(target))
                                .or_default()
                                .push(port.r#ref.clone());
                        }
                    }
                    let helpers: HashMap<Ident, &Arc<Port>> = inputs
                        .iter()
                        .filter(|p| p.canonical.is_none())
                        .map(|p| (port_key(&p.key), p))
                        .collect();
                    let items = take(&plan.order_items, &mut c_items, order.items.len())?;
                    if !_same(
                        &value.items,
                        &items.iter().map(|i| i.r#ref.clone()).collect::<Vec<_>>(),
                    ) {
                        return Ok(false);
                    }
                    for (i, ((item, source), original_uses)) in
                        items.iter().zip(&order.items).zip(order_inputs).enumerate()
                    {
                        let proof = match &quotient {
                            None => None,
                            Some(quotient) => Some(py_index(&quotient.order_proofs, i as i64)?),
                        };
                        if !Arc::ptr_eq(&item.ordering, &value.r#ref)
                            || item.position != i as i64
                            || !Arc::ptr_eq(&item.source, source)
                            || !same_proof(item.determination.as_ref(), proof)
                        {
                            return Ok(false);
                        }
                        let mut requirement = None;
                        if let Some(proof) = proof {
                            if !Arc::ptr_eq(proof.item(), source) {
                                return Ok(false);
                            }
                            let mut visible_sources: Vec<Target> =
                                targets.iter().flatten().cloned().collect();
                            // An output that the key names is a value of the merged row.
                            if let OrderSource::ProjectModuleSelectFact(output) = &source.source {
                                let output = Target::SelectItem(output.item);
                                if !visible_targets.contains_key(&target_ident(&output)) {
                                    visible_sources.push(output);
                                }
                            }
                            let requested_sources: Vec<Target> = original_uses
                                .iter()
                                .map(|u| u.determination_target.clone())
                                .collect();
                            match proof {
                                Proof::Visible(_, shown, requested) => {
                                    if !same_targets(shown, &visible_sources)
                                        || !same_targets(requested, &requested_sources)
                                        || requested_sources.iter().any(|t| {
                                            (visible_sources.iter())
                                                .all(|v| target_ident(v) != target_ident(t))
                                        })
                                    {
                                        return Ok(false);
                                    }
                                }
                                Proof::Determined(_, determination) => {
                                    let Some(quotient) = &quotient else {
                                        return Ok(false);
                                    };
                                    let hidden =
                                        &take(&plan.hidden_order_requirements, &mut c_hidden, 1)?
                                            [0];
                                    let Some(properties) = results::proof_properties(quotient)
                                    else {
                                        return Ok(false);
                                    };
                                    let target_index =
                                        class_indexes.entry(id(&properties)).or_insert_with(|| {
                                            results::class_target_index(&properties)
                                        });
                                    // shortcut: `requirement.requested is proof[1].requested.classes`
                                    // compares the tuples element-wise (Rust copies the list).
                                    if !Arc::ptr_eq(&hidden.item, &item.r#ref)
                                        || !Arc::ptr_eq(&hidden.scope, &boundary.r#ref)
                                        || !Arc::ptr_eq(&hidden.source, source)
                                        || !Arc::ptr_eq(&hidden.proof, determination)
                                        || !Arc::ptr_eq(&hidden.properties, &properties)
                                        || !Arc::ptr_eq(&hidden.value_type, &source.value_type)
                                        || !_supplied_strict_proof(
                                            determination,
                                            &properties,
                                            &visible_sources,
                                            &requested_sources,
                                            target_index,
                                        )
                                        || !_same(
                                            &hidden.requested,
                                            &determination.requested.classes,
                                        )
                                    {
                                        return Ok(false);
                                    }
                                    let mut by_class: HashMap<usize, Vec<Ref>> = HashMap::new();
                                    for (original_targets, port) in targets.iter().zip(inputs) {
                                        for group in
                                            results::class_targets(target_index, original_targets)
                                                .into_iter()
                                                .flatten()
                                        {
                                            by_class
                                                .entry(id(&group))
                                                .or_default()
                                                .push(port.r#ref.clone());
                                        }
                                    }
                                    if hidden.determinants.len() != determination.seed.classes.len()
                                        || hidden
                                            .determinants
                                            .iter()
                                            .zip(&determination.seed.classes)
                                            .any(|((group, ports), expected)| {
                                                !Arc::ptr_eq(group, expected)
                                                    || !_same(
                                                        ports,
                                                        by_class
                                                            .get(&id(expected))
                                                            .map(Vec::as_slice)
                                                            .unwrap_or(&[]),
                                                    )
                                                    || ports.is_empty()
                                            })
                                        || hidden.input_images.len() != original_uses.len()
                                    {
                                        return Ok(false);
                                    }
                                    for ((r#use, image), original) in
                                        hidden.input_images.iter().zip(original_uses)
                                    {
                                        if !Arc::ptr_eq(r#use, original) {
                                            return Ok(false);
                                        }
                                        let key = results::order_key(original, aggregate)?;
                                        let previous = key
                                            .as_ref()
                                            .map(stage_key_ident)
                                            .and_then(|k| pre_projection.get(&k))
                                            .ok_or_else(key_error)?;
                                        if !Arc::ptr_eq(image, &previous.r#ref) {
                                            return Ok(false);
                                        }
                                    }
                                    requirement = Some(hidden);
                                }
                            }
                        }
                        let place = match requirement {
                            Some(_) => None,
                            None => results::key_place(ast, source, quotient.is_some()),
                        };
                        let key_port = match place {
                            Some(Place::Selected(position)) => Some(at(inputs, position)?),
                            Some(Place::Projected) => Some(
                                *helpers
                                    .get(&Ident::Node(source.item.raw()))
                                    .ok_or_else(key_error)?,
                            ),
                            None => None,
                        };
                        let original_uses: &[_] = match key_port {
                            Some(_) => &[],
                            None => original_uses,
                        };
                        let uses = take(&plan.order_uses, &mut c_uses, original_uses.len())?;
                        if !_same(
                            &item.uses,
                            &uses.iter().map(|u| u.r#ref.clone()).collect::<Vec<_>>(),
                        ) {
                            return Ok(false);
                        }
                        for (j, (r#use, original)) in uses.iter().zip(original_uses).enumerate() {
                            let expected_ports: Vec<Ref> = if quotient.is_some()
                                || results::composition_order(original, aggregate)?
                            {
                                if requirement.is_some() {
                                    Vec::new()
                                } else {
                                    visible_targets
                                        .get(&target_ident(&original.determination_target))
                                        .cloned()
                                        .unwrap_or_default()
                                }
                            } else {
                                let key = results::order_key(original, aggregate)?;
                                let helper = key
                                    .as_ref()
                                    .map(stage_key_ident)
                                    .and_then(|k| helpers.get(&k))
                                    .ok_or_else(key_error)?;
                                vec![helper.r#ref.clone()]
                            };
                            if requirement.is_none() && expected_ports.is_empty() {
                                return Ok(false);
                            }
                            if !Arc::ptr_eq(&r#use.item, &item.r#ref)
                                || r#use.position != j as i64
                                || !Arc::ptr_eq(&r#use.source, original)
                                || !Arc::ptr_eq(&r#use.scope, &boundary.r#ref)
                                || !_same(&r#use.ports, &expected_ports)
                                || r#use.requirement.as_ref().map(id)
                                    != requirement.map(|r| id(&r.r#ref))
                            {
                                return Ok(false);
                            }
                        }
                        let leaves: Vec<Expr> = match key_port {
                            Some(_) => vec![source.expression],
                            None => original_uses.iter().map(|u| u.expression).collect(),
                        };
                        let nodes = row::scalar_nodes(ast, source.expression, &leaves, &|_| false)?;
                        let expressions =
                            take(&plan.order_expressions, &mut c_expressions, nodes.len())?;
                        let by_expression: HashMap<NodeId, _> = expressions
                            .iter()
                            .map(|e| (e.expression.raw(), e))
                            .collect();
                        let by_use: HashMap<NodeId, _> = uses
                            .iter()
                            .map(|u| (u.source.expression.raw(), u))
                            .collect();
                        let value_ref = match (requirement, key_port) {
                            (Some(requirement), _) => &requirement.r#ref,
                            (None, Some(port)) => &port.r#ref,
                            (None, None) => &item.expression,
                        };
                        if by_expression.len() != nodes.len()
                            || !Arc::ptr_eq(&item.expression, &at(expressions, 0)?.r#ref)
                            || !Arc::ptr_eq(&item.value, value_ref)
                        {
                            return Ok(false);
                        }
                        let types = results::order_types(source);
                        for (j, (expression, node)) in expressions.iter().zip(&nodes).enumerate() {
                            let r#use = by_use.get(&node.raw());
                            let children: Vec<Ref> = match r#use {
                                Some(_) => Vec::new(),
                                None if key_port.is_some() => Vec::new(),
                                None => row::scalar_children(ast, *node, &|_| false)?
                                    .iter()
                                    .map(|child| {
                                        by_expression
                                            .get(&child.raw())
                                            .map(|e| e.r#ref.clone())
                                            .ok_or_else(key_error)
                                    })
                                    .collect::<Result<_, _>>()?,
                            };
                            if !Arc::ptr_eq(&expression.item, &item.r#ref)
                                || expression.position != j as i64
                                || expression.expression.raw() != node.raw()
                                || !types
                                    .get(node)
                                    .is_some_and(|t| Arc::ptr_eq(t, &expression.value_type))
                                || expression.value_type.kind != ValueTypeKind::Known
                                || !_same(&expression.operands, &children)
                                || expression.r#use.as_ref().map(id) != r#use.map(|u| id(&u.r#ref))
                                || !matches!(
                                    ast.kind(node.raw()),
                                    NodeKind::NameExpr
                                        | NodeKind::DottedNameExpr
                                        | NodeKind::LiteralExpr
                                        | NodeKind::ParameterRefExpr
                                        | NodeKind::UnaryExpr
                                        | NodeKind::BinaryExpr
                                        | NodeKind::ComparisonExpr
                                        | NodeKind::BetweenExpr
                                        | NodeKind::IsNullExpr
                                        | NodeKind::CallExpr
                                        | NodeKind::ConditionalExpr
                                        | NodeKind::MembershipExpr
                                        | NodeKind::CastExpr
                                )
                            {
                                return Ok(false);
                            }
                        }
                    }
                    strict_zip(&[items.len(), order.items.len(), order_inputs.len()])?;
                }
                Kind::Limit => {
                    let value = &take(&plan.result_limits, &mut c_limits, 1)?[0];
                    let source = &entry.active_properties().cardinality;
                    let Some(clause) = limit_clause else {
                        return Ok(false);
                    };
                    let expression = ast.get(clause).expression;
                    let Some((operand, limit)) = resolved_limit(ast, expression) else {
                        return Ok(false);
                    };
                    let expected = limit.unwrap_or(MAX_RELATION_LIMIT);
                    let source_id = source.as_ref().map(|c| {
                        union_id!(c; Cardinality { ProjectIRProvidedCardinalityUpperBound, ProjectRelationLimit })
                    });
                    let value_source_id = union_id!(&value.source; crate::py::ProjectRelationLimitOrProjectIRProvidedCardinalityUpperBound {
                        ProjectRelationLimit, ProjectIRProvidedCardinalityUpperBound,
                    });
                    if !Arc::ptr_eq(&value.boundary, &boundary.r#ref)
                        || Some(value_source_id) != source_id
                        || value.clause != clause
                        || value.operand != operand
                        || value.value != limit
                        || value.maximum != MAX_RELATION_LIMIT
                        || limit.is_none()
                            != value.parameter.as_ref().is_some_and(|read| {
                                read.verified(
                                    ast,
                                    &plan.parameters,
                                    &value.r#ref,
                                    &owner,
                                    expression,
                                )
                            })
                        || limit.is_some() && value.parameter.is_some()
                    {
                        return Ok(false);
                    }
                    let bound = match source {
                        Some(Cardinality::ProjectRelationLimit(s)) => {
                            let evidenced = matches!(operator, Op::ProjectIRQueryBlockOperatorOccurrence(o)
                                if matches!(&o.evidence, Evidence::ProjectRelationLimit(x) if Arc::ptr_eq(x, s)));
                            if !Arc::ptr_eq(&s.owner, &owner)
                                || s.clause != clause
                                || s.operand != value.operand
                                || s.value != value.value
                                || s.row_count_upper_bound != expected
                                || !evidenced
                            {
                                return Ok(false);
                            }
                            s.row_count_upper_bound
                        }
                        Some(Cardinality::ProjectIRProvidedCardinalityUpperBound(s)) => {
                            let facts = match entry {
                                E::ProjectIRReusedEffectiveOutput(e) => {
                                    Some(e.semantic_entry.fragment.semantic_facts())
                                }
                                E::ProjectIRReboundExistingOutput(e) => {
                                    Some(e.semantic_entry.fragment.semantic_facts())
                                }
                                _ => None,
                            };
                            if !facts.is_some_and(|f| Arc::ptr_eq(&s.evidence, &f))
                                || !Arc::ptr_eq(&s.evidence.owner, &owner)
                            {
                                return Ok(false);
                            }
                            s.upper_bound
                        }
                        None => return Ok(false),
                    };
                    if value.row_count_upper_bound != bound || bound != expected {
                        return Ok(false);
                    }
                }
            }
            carried = outputs;
            predecessor = boundary.r#ref.clone();
        }
        let exports = take(
            &plan.result_exports,
            &mut c_exports,
            definition.exports.len(),
        )?;
        for ((export, canonical), port) in exports.iter().zip(&definition.exports).zip(carried) {
            if !Arc::ptr_eq(&export.definition, &definition.r#ref)
                || !Arc::ptr_eq(&export.canonical, canonical)
                || !Arc::ptr_eq(&export.port, &port.r#ref)
            {
                return Ok(false);
            }
        }
        strict_zip(&[exports.len(), definition.exports.len(), carried.len()])?;
    }
    Ok(c_boundaries == plan.result_boundaries.len()
        && c_ports == plan.result_ports.len()
        && c_distincts == plan.distincts.len()
        && c_quotients == plan.quotient_fields.len()
        && c_orders == plan.orders.len()
        && c_items == plan.order_items.len()
        && c_expressions == plan.order_expressions.len()
        && c_uses == plan.order_uses.len()
        && c_hidden == plan.hidden_order_requirements.len()
        && c_limits == plan.result_limits.len()
        && c_exports == plan.result_exports.len())
}

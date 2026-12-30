//! Check set operands, nested relations, Unnest and VALUES.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _KNOWN_DEFINITIONS, _capture_ports, _inventory, _nested_port, _same, Arc, Ast, Definition,
    Expr, Id, OccDef, ProjectConcreteCompletedSemanticResult, ProjectIRCaptureStage,
    ProjectIRConcreteQueryBlockEntry, ProjectResolvedTypeKind, ProjectRowEquivalenceField,
    ProjectSQLPlan, ProjectSQLPlanRefKind, PyId, Raised, at, column_type, edge_id, entry_id,
    entry_owner, id, key, occ_def_raw, operator_kind, py_index, same_option, selected_field,
    untyped_none, window_of,
};

/// `id()` of any completion-ledger entry.
fn completion_entry_id(
    entry: &pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
) -> usize {
    union_id!(entry; pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry {
        ProjectExistingEffectiveOutput, ProjectEffectiveOutputTerminal, ProjectCompletedEffectiveOutput,
        ProjectCompletedSetOutput, ProjectCompletedValuesOutput, ProjectEffectiveOutputCompletionTerminal,
    })
}

/// `id()` of a concrete effective-output entry.
fn concrete_effective_id(
    entry: &pietto_project_core::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry,
) -> usize {
    union_id!(entry; pietto_project_core::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry {
        ProjectExistingEffectiveOutput, ProjectCompletedEffectiveOutput, ProjectCompletedSetOutput,
        ProjectCompletedValuesOutput,
    })
}

/// `id()` of a base effective-output entry.
fn base_entry_id(
    entry: &pietto_project_core::_project::project_completion::ProjectEffectiveOutputEntry,
) -> usize {
    union_id!(entry; pietto_project_core::_project::project_completion::ProjectEffectiveOutputEntry {
        ProjectExistingEffectiveOutput, ProjectEffectiveOutputTerminal,
    })
}

/// py: `_project/project_sql_plan_verification.py:5670`
/// Check retained type-parent links iteratively, including UNION ALL's non-equality cases.
/// `entries` is Python's mixed map: `id(entry)` and `id(entry.owner)` both name the entry;
/// `resolutions` holds the ids of the type root's resolutions.
pub fn _set_type_evidence(
    ast: &Ast,
    evidence: &Arc<
        pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceField,
    >,
    completed: &ProjectConcreteCompletedSemanticResult,
    entries: &std::collections::HashMap<
        usize,
        pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
    >,
    identities: &std::collections::HashMap<
        (usize, i64),
        Arc<pietto_project_core::_project::model::ProjectModuleRowFieldIdentity>,
    >,
    resolutions: &std::collections::HashSet<usize>,
    checked: &mut std::collections::HashSet<usize>,
) -> Result<bool, Raised> {
    use pietto_project_core::_project::project_current_join_inputs::ProjectCurrentInputAuthority as A;
    use pietto_project_core::_project::project_final_outputs::{
        ProjectConcreteEffectiveOutputEntry as Source,
        ProjectEffectiveOutputCompletionEntry as Entry,
    };
    use pietto_project_core::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput as Selected;
    let mut pending = vec![(evidence.clone(), false)];
    let mut active = std::collections::HashSet::new();
    let types = &completed.semantic_result.module_type_source_resolutions;
    while let Some((value, closing)) = pending.pop() {
        if closing {
            active.remove(&id(&value));
            checked.insert(id(&value));
            continue;
        }
        if active.contains(&id(&value)) {
            return Ok(false);
        }
        if checked.contains(&id(&value)) {
            continue;
        }
        if !types.as_ref().is_some_and(|t| Arc::ptr_eq(&value.types, t))
            || !(value.type_concrete() || untyped_none(&value))
        {
            return Ok(false);
        }
        let (selected_type_sources, selected_field) = match &value.selected {
            Selected::ProjectRowEquivalenceInput(selected) => {
                let A::ProjectEffectiveJoinInputAuthority(authority) = &selected.authority;
                let source = &authority.entry;
                let source_id = concrete_effective_id(source);
                if !Arc::ptr_eq(&authority.completion, &completed.completion)
                    || !entries
                        .get(&source_id)
                        .is_some_and(|e| completion_entry_id(e) == source_id)
                {
                    return Ok(false);
                }
                let Ok(position) = usize::try_from(selected.field_position) else {
                    return Ok(false);
                };
                // (`original.field` or `.evidence`, `original.type_sources`); None past the end.
                let original = match source {
                    Source::ProjectExistingEffectiveOutput(s) => s
                        .properties
                        .fields
                        .get(position)
                        .map(|o| (o.evidence.clone(), Vec::new())),
                    Source::ProjectCompletedEffectiveOutput(s) => s
                        .fields
                        .get(position)
                        .map(|o| (o.field.clone(), o.type_sources.clone())),
                    Source::ProjectCompletedSetOutput(s) => s
                        .fields
                        .get(position)
                        .map(|o| (o.field.clone(), o.type_sources())),
                    Source::ProjectCompletedValuesOutput(s) => s
                        .fields
                        .get(position)
                        .map(|o| (o.field.clone(), o.type_sources())),
                };
                let Some((original_field, parents)) = original else {
                    return Ok(false);
                };
                // shortcut: `selected.original is original` is not checked: pietto-project-core
                // types `ProjectRowEquivalenceInput.original` as an opaque `Object`; upgrade once typed.
                let identity = identities
                    .get(&(source_id, selected.field_position))
                    .ok_or_else(|| Raised::new("KeyError", ""))?;
                if !Arc::ptr_eq(&selected.field, &original_field)
                    || !Arc::ptr_eq(&selected.identity, identity)
                    || !_same(&selected.type_sources, &parents)
                {
                    return Ok(false);
                }
                (&selected.type_sources, &selected.field)
            }
            Selected::ProjectCompletedOutputField(selected) => {
                let found = match entries.get(&id(&selected.owner)) {
                    Some(Entry::ProjectCompletedEffectiveOutput(source)) => {
                        source.fields.iter().any(|f| Arc::ptr_eq(f, selected))
                    }
                    _ => false,
                };
                if !found {
                    return Ok(false);
                }
                (&selected.type_sources, &selected.field)
            }
        };
        // shortcut: `value.parents is selected.type_sources` is compared element-wise (Rust copies
        // the tuple); upgrade if a builder ever shares a different tuple of the same members.
        if !_same(&value.parents, selected_type_sources) {
            return Ok(false);
        }
        if value
            .resolution
            .as_ref()
            .is_some_and(|r| !resolutions.contains(&id(r)))
        {
            return Ok(false);
        }
        if let Some(field_def) = selected_field.field_def {
            match &value.resolution {
                Some(resolution)
                    if resolution.reference.type_expr == ast.get(field_def).type_expr => {}
                _ => return Ok(false),
            }
        }
        if !_decimal_follows(&value, selected_field) {
            return Ok(false);
        }
        active.insert(id(&value));
        pending.push((value.clone(), true));
        pending.extend(
            value
                .parents
                .iter()
                .rev()
                .map(|parent| (parent.clone(), false)),
        );
    }
    Ok(true)
}

/// Whether the size of a Decimal is that of its declaration, the computed one of `field`, or one
/// that holds each parent's values.
pub(super) fn _decimal_follows(
    value: &pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceField,
    field: &pietto_project_core::_project::model::ProjectRowField,
) -> bool {
    let Some(decimal) = &value.decimal else {
        return true;
    };
    if value.parents.is_empty() {
        return value.decimal_type_expr.is_some()
            || (field.resolved_type.digits.0).is_some_and(|digits| {
                (digits.precision, digits.scale) == (decimal.precision, decimal.scale)
            });
    }
    // The digits of each parent, 19 for an Int; one that is only None has none.
    let int = |parent: &ProjectRowEquivalenceField| {
        let own = &selected_field(&parent.selected).resolved_type;
        own.name == "Int" && own.kind == ProjectResolvedTypeKind::Builtin
    };
    let parents: Option<Vec<_>> = (value.parents.iter())
        .filter(|parent| !untyped_none(parent))
        .map(|parent| match &parent.decimal {
            Some(own) => Some((own.precision - own.scale, own.scale, own.precision)),
            None => int(parent).then_some((19, 0, 19)),
        })
        .collect();
    parents.is_some_and(|parents| {
        let most = |part: fn(&(i64, i64, i64)) -> i64| parents.iter().map(part).max();
        let (whole, places, widest) = (most(|own| own.0), most(|own| own.1), most(|own| own.2));
        let (Some(whole), Some(places), Some(widest)) = (whole, places, widest) else {
            return false;
        };
        decimal.scale == places && decimal.precision == (whole + places).min(widest.max(38))
    })
}

/// py: `_project/project_sql_plan_verification.py:5765`
pub fn _set_structure(ast: &Ast, plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_results::ProjectSQLResultPortKey as Key;
    use ProjectSQLPlanRefKind as K;
    use pietto_ast::ast_nodes::{SetOperationKind, SetOperationQuantifier};
    use pietto_project_core::_project::model::ProjectRowResultRole;
    use pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as Entry;
    use pietto_project_core::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput as Selected;
    use pietto_project_core::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Evidence;
    use pietto_qbir::_project::project_query_block_ir::{
        ProjectIRQueryBlockOperatorEvidence as OpEvidence,
        ProjectIRQueryBlockSemanticFieldSource as FieldSource,
    };
    let scope_ref = &plan.scope;
    if !(_inventory(&plan.set_bodies, |v| &v.r#ref, scope_ref, K::SetBody)
        && _inventory(&plan.set_operands, |v| &v.r#ref, scope_ref, K::SetOperand)
        && _inventory(&plan.set_inputs, |v| &v.r#ref, scope_ref, K::SetInput)
        && _inventory(&plan.set_columns, |v| &v.r#ref, scope_ref, K::SetColumn))
    {
        return Ok(false);
    }
    if plan.bindings.definitions.iter().any(|d| {
        !_KNOWN_DEFINITIONS.contains(&ast.kind(occ_def_raw(&entry_owner(&d.entry).definition)))
    }) {
        return Ok(false);
    }
    let definitions: Vec<_> = plan
        .bindings
        .definitions
        .iter()
        .filter(|d| {
            matches!(
                entry_owner(&d.entry).definition,
                OccDef::Definition(Definition::SetRelationDef(_))
            )
        })
        .collect();
    if plan.set_bodies.len() != definitions.len() {
        return Ok(false);
    }
    let completed = &plan.scope.completed;
    let by_entry: std::collections::HashMap<usize, _> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (entry_id(&d.entry), d))
        .collect();
    let uses: std::collections::HashMap<usize, _> = plan
        .input_uses
        .iter()
        .map(|u| (edge_id(&u.edge), u))
        .collect();
    let terminals = crate::_project::project_sql_plan_results::terminal_index(plan)?;
    let result_ports: indexmap::IndexMap<_, _> =
        plan.result_ports.iter().map(|p| (&p.r#ref, p)).collect();
    let ledger = &completed.effective_outputs.entries;
    let mut entries: std::collections::HashMap<usize, Entry> = ledger
        .iter()
        .map(|e| (completion_entry_id(e), e.clone()))
        .collect();
    entries.extend(ledger.iter().map(|e| (id(&e.owner()), e.clone())));
    let identities: std::collections::HashMap<(usize, i64), _> = plan
        .bindings
        .definitions
        .iter()
        .flat_map(|d| {
            let semantic = d.entry.semantic_entry_id();
            d.exports
                .iter()
                .enumerate()
                .map(move |(i, port)| ((semantic, i as i64), port.identity.clone()))
        })
        .collect();
    let Some(type_root) = &completed.semantic_result.module_type_source_resolutions else {
        return Ok(false);
    };
    let resolutions: std::collections::HashSet<usize> = type_root
        .environments
        .iter()
        .flat_map(|e| e.type_resolutions.iter().map(id))
        .collect();
    let mut checked_types = std::collections::HashSet::new();
    let completion = &completed.completion;
    let scheduled: Vec<_> = completion
        .topology
        .blocked_owners
        .iter()
        .chain(&completion.schedule)
        .collect();
    let positions: std::collections::HashMap<usize, usize> = scheduled
        .iter()
        .enumerate()
        .map(|(i, owner)| (id(owner), i))
        .collect();
    let actual_by_owner: std::collections::HashMap<usize, &Entry> =
        ledger.iter().map(|e| (id(&e.owner()), e)).collect();
    let (mut operand_cursor, mut input_cursor, mut column_cursor) = (0, 0, 0);
    for (body, definition) in plan.set_bodies.iter().zip(&definitions) {
        let ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedSetOperationOutput(entry) =
            &definition.entry
        else {
            return Ok(false);
        };
        let semantic = &entry.semantic_entry;
        let operation = &semantic.root;
        let owner = entry.owner();
        let OccDef::Definition(Definition::SetRelationDef(authored)) = owner.definition else {
            return Ok(false);
        };
        let ast_body = ast.get(ast.get(authored).body);
        let scope = &operation.scope;
        let properties = &entry.active_properties;
        let (kind, quantifier) = (body.kind, body.quantifier);
        if !Arc::ptr_eq(&body.definition, &definition.r#ref)
            || !Arc::ptr_eq(&body.source, entry)
            || !Arc::ptr_eq(&body.operation, operation)
            || !Arc::ptr_eq(&operation.owner, &owner)
            || !Arc::ptr_eq(&scope.completion, completion)
            || base_entry_id(&scope.base_entry) != base_entry_id(&semantic.base_entry())
            || !completion.entries.iter().any(|c| base_entry_id(c) == base_entry_id(&scope.base_entry))
            || kind != ast_body.kind
            || kind == SetOperationKind::RecursiveUnion
                && (quantifier != SetOperationQuantifier::Distinct
                    || body.operands.len() != 2 || pietto_ast::syntax_admission::recursive_width(body.columns.len()).is_none())
            || Some(quantifier) != ast_body.quantifier
            || body.multiplicity != operation.multiplicity
            || body.multiplicity.value() != format!("{}_{}", kind.value(), quantifier.value())
            || body.fold != "source_order_left_fold"
            || body.requires_equivalence != operation.requires_equivalence
            || body.requires_equivalence
                != ((kind, quantifier) != (SetOperationKind::Union, SetOperationQuantifier::All))
            || body.full_row_unique != operation.full_row_unique
            || body.full_row_unique != (quantifier == SetOperationQuantifier::Distinct)
            || !Arc::ptr_eq(&body.row_domain, &semantic.row_domain)
            || !Arc::ptr_eq(&body.properties, properties)
            || !same_option(&body.uniqueness, &semantic.uniqueness)
            || body.uniqueness.is_none() == body.full_row_unique
            || properties.ordering.is_some()
            || properties.cardinality.is_some()
            || properties.output().py_id() != id(&entry.active_output)
            || !matches!(&entry.operator.evidence, OpEvidence::ProjectCompletedSetOutput(e) if Arc::ptr_eq(e, semantic))
            || operator_kind(&crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c::ProjectIRQueryBlockOperatorOccurrence(entry.operator.clone())) != "set_operation"
            || !Arc::ptr_eq(&entry.active_output.row_shape.operator, &entry.operator)
        {
            return Ok(false);
        }
        if let Some(uniqueness) = &body.uniqueness
            && (!uniqueness
                .output
                .upgrade()
                .is_some_and(|o| Arc::ptr_eq(&o, semantic))
                || !uniqueness.nulls_equal)
        {
            return Ok(false);
        }
        match &body.row_domain.set_origin {
            Some(origin)
                if Arc::ptr_eq(&origin.witness, operation)
                    && body.row_domain.kind.value() == "set" => {}
            _ => return Ok(false),
        }
        let position = *positions
            .get(&id(&owner))
            .ok_or_else(|| Raised::new("KeyError", ""))?;
        let mut expected_available = Vec::new();
        for scheduled_owner in &scheduled[..position.min(scheduled.len())] {
            expected_available.push(completion_entry_id(
                actual_by_owner
                    .get(&id(scheduled_owner))
                    .ok_or_else(|| Raised::new("KeyError", ""))?,
            ));
        }
        if !scope
            .available
            .iter()
            .map(completion_entry_id)
            .eq(expected_available)
            || scope.references.len() != operation.uses.len()
            || scope
                .references
                .iter()
                .zip(&operation.uses)
                .any(|(r, u)| !Arc::ptr_eq(r, &u.resolution))
        {
            return Ok(false);
        }
        let dependencies = semantic.dependencies();
        let (arity, width) = (ast_body.operands.len(), definition.exports.len());
        if arity < 2
            || operation.uses.len() != arity
            || entry.operands.len() != arity
            || dependencies.len() != arity
            || operation.columns.len() != width
            || semantic.fields.len() != width
            || body.columns.len() != width
            || body.outputs.len() != width
        {
            return Ok(false);
        }
        let operands = window_of(&plan.set_operands, operand_cursor, arity);
        operand_cursor += arity;
        if operands.len() != arity
            || body.operands.len() != arity
            || body
                .operands
                .iter()
                .zip(operands)
                .any(|(a, o)| !Arc::ptr_eq(a, &o.r#ref))
        {
            return Ok(false);
        }
        let mut input_rows = Vec::new();
        for (i, ((((operand, image), original), source_ast), dependency)) in operands
            .iter()
            .zip(&entry.operands)
            .zip(&operation.uses)
            .zip(&ast_body.operands)
            .zip(&dependencies)
            .enumerate()
        {
            let r#use = uses.get(&id(image)).copied();
            let producer = by_entry.get(&entry_id(&image.producer)).copied();
            let authority = &original.authority;
            let reference = &original.resolution.reference;
            let (Some(r#use), Some(producer)) = (r#use, producer) else {
                return Ok(false);
            };
            let producer_owner = image.producer.owner();
            if !Arc::ptr_eq(&operand.body, &body.r#ref)
                || operand.position != i as i64
                || !Arc::ptr_eq(&operand.source, image)
                || !Arc::ptr_eq(&operand.r#use, r#use)
                || !Arc::ptr_eq(&operand.producer, &producer.r#ref)
                || !Arc::ptr_eq(&r#use.producer, &producer.r#ref)
                || !Arc::ptr_eq(&r#use.consumer, &definition.r#ref)
                || !Arc::ptr_eq(&r#use.dependency, dependency)
                || edge_id(&r#use.edge) != id(image)
                || !Arc::ptr_eq(&image.source, original)
                || !Arc::ptr_eq(&original.scope, scope)
                || !Arc::ptr_eq(&original.dependency, dependency)
                || !matches!(&dependency.evidence, Evidence::ProjectResolvedSetOperand(e) if Arc::ptr_eq(e, &original.resolution))
                || dependency.dependency_ordinal != i as i64
                || !Arc::ptr_eq(&reference.owner, &owner)
                || reference.operand != *source_ast
                || reference.operand_ordinal != i as i64
                || concrete_effective_id(&authority.entry) != image.producer.semantic_entry_id()
                || !Arc::ptr_eq(&authority.owner, &producer_owner)
                || !Arc::ptr_eq(&authority.completion, completion)
                || !original
                    .resolution
                    .target_symbol()
                    .is_some_and(|s| Arc::ptr_eq(&s, &r#use.binding))
                || !Arc::ptr_eq(&r#use.binding.target_occurrence, &producer_owner)
                || !Arc::ptr_eq(
                    &image.r#use.output,
                    &image.producer.active_output_occurrence(),
                )
                || !Arc::ptr_eq(&image.r#use.slot.consumer, &entry.operator.node)
                || image.r#use.slot.input_ordinal != i as i64
                || original.fields.len() != width
                || r#use.ports.len() != width
                || producer.exports.len() != width
            {
                return Ok(false);
            }
            let local = window_of(&plan.set_inputs, input_cursor, width);
            input_cursor += width;
            if local.len() != width
                || operand.fields.len() != width
                || operand
                    .fields
                    .iter()
                    .zip(local)
                    .any(|(a, f)| !Arc::ptr_eq(a, &f.r#ref))
            {
                return Ok(false);
            }
            for (j, (((field_image, binding), canonical), evidence)) in local
                .iter()
                .zip(&r#use.ports)
                .zip(&producer.exports)
                .zip(&original.fields)
                .enumerate()
            {
                let Selected::ProjectRowEquivalenceInput(selected) = &evidence.selected else {
                    return Ok(false);
                };
                let pietto_project_core::_project::project_current_join_inputs::ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(selected_authority) = &selected.authority;
                let terminal = terminals.get(&canonical.r#ref).map(|t| {
                    union_id!(t; crate::py::ProjectSQLPortOrProjectSQLResultPort { ProjectSQLPort, ProjectSQLResultPort })
                });
                let field_terminal = union_id!(&field_image.terminal; crate::py::ProjectSQLPortOrProjectSQLResultPort {
                    ProjectSQLPort, ProjectSQLResultPort,
                });
                if !Arc::ptr_eq(&field_image.operand, &operand.r#ref)
                    || field_image.position != j as i64
                    || !Arc::ptr_eq(&field_image.binding, binding)
                    || !same_option(&binding.producer_port, &Some(canonical.r#ref.clone()))
                    || terminal != Some(field_terminal)
                    || !Arc::ptr_eq(&field_image.evidence, evidence)
                    || !Arc::ptr_eq(selected_authority, authority)
                    || selected.field_position != j as i64
                    || !Arc::ptr_eq(&selected.identity, &canonical.identity)
                    || !Arc::ptr_eq(&selected.field, &canonical.field.evidence)
                    || (body.requires_equivalence
                        && evidence.reason.is_some()
                        && !untyped_none(evidence))
                    || !_set_type_evidence(
                        ast,
                        evidence,
                        completed,
                        &entries,
                        &identities,
                        &resolutions,
                        &mut checked_types,
                    )?
                {
                    return Ok(false);
                }
            }
            input_rows.push(local);
        }
        let columns = window_of(&plan.set_columns, column_cursor, width);
        column_cursor += width;
        if columns.len() != width
            || body.columns.len() != width
            || body
                .columns
                .iter()
                .zip(columns)
                .any(|(a, c)| !Arc::ptr_eq(a, &c.r#ref))
        {
            return Ok(false);
        }
        let ir_fields = &entry.active_output.row_shape.fields;
        crate::_project::project_sql_plan::strict_zip(&[
            columns.len(),
            operation.columns.len(),
            semantic.fields.len(),
            definition.exports.len(),
            ir_fields.len(),
        ])?;
        for (i, ((((column, source), field_image), canonical), ir_field)) in columns
            .iter()
            .zip(&operation.columns)
            .zip(&semantic.fields)
            .zip(&definition.exports)
            .zip(ir_fields)
            .enumerate()
        {
            let members = input_rows
                .iter()
                .map(|fields| at(fields, i).map(|f| f.r#ref.clone()))
                .collect::<Result<Vec<_>, _>>()?;
            let evidence = operation
                .uses
                .iter()
                .map(|u| at(&u.fields, i).cloned())
                .collect::<Result<Vec<_>, _>>()?;
            let output = *result_ports
                .get(&column.output)
                .ok_or_else(|| Raised::new("KeyError", ""))?;
            let first = at(&evidence, 0)?;
            let Selected::ProjectRowEquivalenceInput(first_selected) = &first.selected else {
                // Unreachable: the operand loop refused any other selected class.
                return Ok(false);
            };
            let value_inputs: &[_] = if kind == SetOperationKind::Except {
                &members[..members.len().min(1)]
            } else {
                &members
            };
            if !Arc::ptr_eq(&column.body, &body.r#ref)
                || column.position != i as i64
                || !Arc::ptr_eq(&column.source, source)
                || source.position != i as i64
                || source.kind != kind
                // shortcut: `source.uses is operation.uses` is compared element-wise (Rust copies the tuple).
                || !_same(&source.uses, &operation.uses)
                || !_same(&source.inputs, &evidence)
                || !Arc::ptr_eq(&column.semantic, field_image)
                || !Arc::ptr_eq(&column.field, &canonical.field)
                || !_same(&column.inputs, &members)
                || !_same(&column.value_inputs, value_inputs)
                || !output.canonical.as_ref().is_some_and(|c| Arc::ptr_eq(c, canonical))
                || !matches!(&output.key, Key::SetField(k) if Arc::ptr_eq(k, field_image))
                || !Arc::ptr_eq(&output.source, &column.r#ref)
                || !Arc::ptr_eq(&output.boundary, &body.r#ref)
                || !Arc::ptr_eq(at(&body.outputs, i)?, &output.r#ref)
                || !Arc::ptr_eq(&field_image.root, operation)
                || !Arc::ptr_eq(&field_image.source, source)
                || !Arc::ptr_eq(&field_image.owner, &owner)
                || field_image.output_position != i as i64
                || !Arc::ptr_eq(&field_image.identity, &canonical.identity)
                || Arc::ptr_eq(&field_image.identity, &first_selected.identity)
                || field_image.output_name != first_selected.identity.name
                || !Arc::ptr_eq(&field_image.identity.owner.identity, &owner.identity)
                || !Arc::ptr_eq(&field_image.field, &canonical.field.evidence)
                || !Arc::ptr_eq(&field_image.field.resolved_type, &source.resolved_type)
                || field_image.field.nullability != source.nullability
                || canonical.field.effective_nullability != source.nullability
                || field_image.field.result_role != ProjectRowResultRole::OrdinaryRowValue
                || !_same(&field_image.type_sources(), &source.inputs)
                || !matches!(&ir_field.semantic_source, FieldSource::ProjectCompletedSetOutputField(f) if Arc::ptr_eq(f, field_image))
                || !ir_field.final_identity.as_ref().is_some_and(|f| Arc::ptr_eq(f, &field_image.identity))
                || !Arc::ptr_eq(&ir_field.evidence, &field_image.field)
                || column_type(&evidence).ok().as_ref() != Some(&*source.resolved_type)
            {
                return Ok(false);
            }
        }
    }
    Ok(operand_cursor == plan.set_operands.len()
        && input_cursor == plan.set_inputs.len()
        && column_cursor == plan.set_columns.len())
}

/// py: `_project/project_sql_plan_verification.py:6404`
/// C4: a producer export carries its nested element field itself, or, when the
/// producer's completion rebuilt its row (as SELECT DISTINCT and QUALIFY do), the
/// rebuilt field of that same output, with the same type.
pub fn _collected_field(
    evidence: &Arc<pietto_project_core::_project::model::ProjectRowField>,
    element: &pietto_project_core::_project::model::ProjectNestedRelationElementField,
    completed: Option<
        &pietto_project_core::_project::project_final_outputs::ProjectCompletedOutputField,
    >,
) -> bool {
    Arc::ptr_eq(evidence, &element.field)
        || completed.is_some_and(|completed| {
            Arc::ptr_eq(&completed.field, evidence)
                && completed.identity == element.identity
                && evidence.resolved_type == element.field.resolved_type
                && evidence.nullability == element.field.nullability
        })
}

/// py: `_project/project_sql_plan_verification.py:6417`
/// CollectV1: the i-th Collect block use is the i-th COLLECT, the projection of
/// its nested export, re-derived from that use and the one Collect read fact
/// (C1-C6, C8).
pub fn _nested_structure(ast: &Ast, plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_expressions::{ProjectSQLStageKind, row_authority};
    use crate::_project::project_sql_plan_nested as nested;
    use crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority as Authority;
    use pietto_project_core::_project::model::ProjectRowFieldNullability;
    use pietto_project_core::_project::module_catalog::RelationReadExpression;
    use pietto_project_core::_project::module_semantic_fact_preservation::_occurrence_identity;
    let uses: Vec<_> = plan
        .expression_block_uses
        .iter()
        .filter_map(|u| match u.edge.r#use.evidence.read.expression {
            RelationReadExpression::CollectRelationExpr(expression) => Some((u, expression)),
            _ => None,
        })
        .collect();
    if plan.collects.len() != uses.len() {
        return Ok(false);
    }
    let definitions: indexmap::IndexMap<_, _> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (&d.r#ref, d))
        .collect();
    let blocks: indexmap::IndexMap<_, _> = plan.blocks.iter().map(|b| (&b.r#ref, b)).collect();
    let boundaries: indexmap::IndexMap<_, _> = plan
        .result_boundaries
        .iter()
        .map(|b| (&b.r#ref, b))
        .collect();
    let stage_ports: indexmap::IndexMap<_, _> =
        plan.stage_ports.iter().map(|p| (&p.r#ref, p)).collect();
    let captures: indexmap::IndexMap<_, _> = plan.captures.iter().map(|c| (&c.r#ref, c)).collect();
    let root = plan.scope.analysis_bundle.root();
    // `entry.semantic_entry` when it is a ProjectCompletedEffectiveOutput.
    let completed_output = |entry: &ProjectIRConcreteQueryBlockEntry| match entry {
        ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => {
            Some(e.semantic_entry.clone())
        }
        _ => None,
    };
    for (value, (r#use, expression)) in plan.collects.iter().zip(uses) {
        let parent = key(&definitions, &&r#use.consumer)?;
        let producer = key(&definitions, &&r#use.producer)?;
        let (semantic, fact) = (&value.semantic, &value.fact);
        let Some(authority) = row_authority(ast, &plan.scope.completed, &parent.entry)? else {
            return Ok(false);
        };
        let selections = match &authority {
            Authority::ProjectSQLRowAuthority(a) => &a.selections,
            Authority::ProjectSQLJoinedRowAuthority(a) => &a.selections,
        };
        let ordinal = semantic.selected_output_ordinal;
        let Some(index) = usize::try_from(ordinal)
            .ok()
            .filter(|&i| i < parent.exports.len())
        else {
            return Ok(false);
        };
        if !Arc::ptr_eq(py_index(selections, ordinal)?, semantic)
            || ast.get(semantic.item).expression != Expr::CollectRelationExpr(expression)
            || !Arc::ptr_eq(&value.r#use, &r#use.r#ref)
            || !Arc::ptr_eq(&value.producer, &r#use.producer)
            || !Arc::ptr_eq(
                fact,
                &nested::collect_read(
                    ast,
                    &plan.scope.completed,
                    &entry_owner(&parent.entry),
                    expression,
                )?,
            )
            || !Arc::ptr_eq(&fact.read, &r#use.edge.r#use.evidence)
            || fact.diagnostic.is_some()
        {
            return Ok(false);
        }
        let Some(nested_type) = &fact.nested_type else {
            return Ok(false);
        };
        let export = &parent.exports[index];
        if !Arc::ptr_eq(&value.export, &export.r#ref)
            || !same_option(
                &export.field.evidence.resolved_type.nested,
                &fact.nested_type,
            )
            || export.field.effective_nullability != ProjectRowFieldNullability::NonNull
            || completed_output(&parent.entry).is_some_and(|semantic_entry| {
                py_index(&semantic_entry.fields, ordinal)
                    .map_or(true, |field| field.source.py_id() != id(fact))
            })
        {
            return Ok(false);
        }
        let (children, element_fields) = (&producer.exports, &nested_type.element_fields);
        let rebuilt = completed_output(&producer.entry)
            .filter(|rebuilt| rebuilt.fields.len() == children.len());
        if nested_type.element_relation != _occurrence_identity(&entry_owner(&producer.entry))
            || children.is_empty()
            || children.len() != element_fields.len()
            || value.children.len() != children.len()
            || value
                .children
                .iter()
                .zip(children)
                .any(|(a, p)| !Arc::ptr_eq(a, &p.r#ref))
            || !children
                .iter()
                .zip(element_fields)
                .enumerate()
                .all(|(i, (port, element))| {
                    _collected_field(
                        &port.field.evidence,
                        element,
                        rebuilt.as_ref().map(|r| &*r.fields[i]),
                    )
                })
        {
            return Ok(false);
        }
        let Some(block) = blocks.get(&value.block) else {
            return Ok(false);
        };
        if !Arc::ptr_eq(&block.definition, &parent.r#ref)
            || block.kind != ProjectSQLStageKind::Projection
            || !block
                .exports
                .iter()
                .any(|item| Arc::ptr_eq(item, &value.export))
        {
            return Ok(false);
        }
        // A captured let completes one capture per capture line at this read.
        let edges: Vec<_> = root
            .capture_uses
            .iter()
            .filter(|e| e.checkpoint.read.py_id() == id(&r#use.edge))
            .collect();
        let incoming = block
            .inputs
            .iter()
            .map(|r| key(&stage_ports, &r).map(|p| (*p).clone()))
            .collect::<Result<Vec<_>, _>>()?;
        if !edges.is_empty() == fact.closed || value.captures.len() != edges.len() {
            return Ok(false);
        }
        for (capture_ref, edge) in value.captures.iter().zip(edges) {
            let Some(capture) = captures.get(capture_ref) else {
                return Ok(false);
            };
            let ports = _capture_ports(ast, edge, &incoming)?;
            if !Arc::ptr_eq(&capture.r#ref, capture_ref)
                || !Arc::ptr_eq(&capture.edge, edge)
                || !Arc::ptr_eq(&capture.read, &value.r#ref)
                || !Arc::ptr_eq(&capture.block, &block.r#ref)
                || !Arc::ptr_eq(&capture.inner, &producer.r#ref)
                || !Arc::ptr_eq(&capture.outer, &parent.r#ref)
                || !matches!(
                    edge.checkpoint.stage,
                    ProjectIRCaptureStage::Input | ProjectIRCaptureStage::Joined
                )
                || !ports.is_some_and(|ports| _same(&capture.ports, &ports))
            {
                return Ok(false);
            }
        }
        // The element order is the producer's own ORDER (D71.03).
        let order = nested::collect_order(plan, value)?;
        nested::collect_limit(plan, value)?;
        if !Arc::ptr_eq(
            &key(&boundaries, &&order.boundary)?.definition,
            &value.producer,
        ) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// py: `_project/project_sql_plan_verification.py:6534`
/// UnnestV1: each Unnest occurrence is the right input of exactly one CROSS, INNER or
/// LEFT JOIN, at most one per body, and its UNNEST record, in JOIN order, is re-derived
/// from that JOIN, its left row and the occurrence's one input fact (U1-U6).
pub fn _unnest_structure(plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_joins::ProjectSQLJoinRows as Rows;
    use crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
    use pietto_ast::ast_nodes::AuthoredJoinKind as J;
    use pietto_project_core::_project::module_semantic_fact_preservation::_occurrence_identity;
    use pietto_project_core::_project::project_current_joins::resolved_join_field_nullability;
    use pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowMultiplicity;
    use std::collections::{HashMap, HashSet};
    let missing = || Raised::new("KeyError", "");
    let rows = |kind: J| match kind {
        J::Cross => Some(Rows::CartesianPairs),
        J::Inner => Some(Rows::MatchedPairs),
        J::Left => Some(Rows::LeftPreserved),
        _ => None,
    };
    let definitions: HashMap<usize, _> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (id(&d.r#ref), d))
        .collect();
    let inputs: HashMap<usize, _> = plan.join_inputs.iter().map(|v| (id(&v.r#ref), v)).collect();
    let ports: HashMap<usize, _> = plan.join_ports.iter().map(|v| (id(&v.r#ref), v)).collect();
    let collects: HashMap<usize, _> = plan.collects.iter().map(|v| (id(&v.r#ref), v)).collect();
    let is_unnest = |d: &crate::_project::project_sql_plan::ProjectSQLDefinition| {
        entry_owner(&d.entry).unnest.is_some()
    };
    let occurrences: HashSet<usize> = plan
        .bindings
        .definitions
        .iter()
        .filter(|d| is_unnest(d))
        .map(|d| id(&d.r#ref))
        .collect();
    let mut read = Vec::new();
    for join in &plan.joins {
        let right = *inputs.get(&id(&join.inputs.1)).ok_or_else(missing)?;
        if right
            .producer
            .as_ref()
            .is_some_and(|p| occurrences.contains(&id(p)))
        {
            read.push((
                join,
                *inputs.get(&id(&join.inputs.0)).ok_or_else(missing)?,
                right,
            ));
        }
    }
    let producers: HashSet<usize> = read
        .iter()
        .filter_map(|(_, _, right)| right.producer.as_ref().map(id))
        .collect();
    let bodies: HashSet<usize> = read
        .iter()
        .map(|(join, _, _)| id(&join.definition))
        .collect();
    let mut unnest_uses = HashSet::new();
    for r#use in &plan.input_uses {
        if is_unnest(definitions.get(&id(&r#use.producer)).ok_or_else(missing)?) {
            unnest_uses.insert(Some(id(&r#use.r#ref)));
        }
    }
    let read_uses: HashSet<Option<usize>> = read
        .iter()
        .map(|(_, _, right)| right.binding_use.as_ref().map(id))
        .collect();
    if plan.unnests.len() != read.len()
        || read.len() != occurrences.len()
        || producers != occurrences
        || bodies.len() != read.len()
        // Its JOIN's binding is the only use of an Unnest's rows.
        || unnest_uses != read_uses
    {
        return Ok(false);
    }
    for (value, (join, left, right)) in plan.unnests.iter().zip(&read) {
        let producer = right.producer.as_ref().ok_or_else(missing)?;
        let definition = *definitions.get(&id(producer)).ok_or_else(missing)?;
        let owner = entry_owner(&definition.entry);
        let semantic = &value.semantic;
        let facts = plan
            .scope
            .completed
            .completion
            .plan
            .semantic_facts
            .find_owner(&owner);
        let body_owner = entry_owner(
            &definitions
                .get(&id(&join.definition))
                .ok_or_else(missing)?
                .entry,
        );
        let Some(nested_type) = &semantic.nested_type else {
            return Ok(false);
        };
        if !Arc::ptr_eq(&value.join, &join.r#ref)
            || !Arc::ptr_eq(&value.input, &right.r#ref)
            || !Arc::ptr_eq(&value.definition, &definition.r#ref)
            || right.ordinal != 1
            || rows(join.kind) != Some(join.rows)
            || facts.len() != 1
            || !facts[0]
                .unnest_occurrence
                .as_ref()
                .is_some_and(|f| Arc::ptr_eq(f, semantic))
            || *semantic.occurrence != *_occurrence_identity(&owner)
            || *semantic.owner != *_occurrence_identity(&body_owner)
        {
            return Ok(false);
        }
        let left_fields = &join.source.source.left_fields;
        crate::_project::project_sql_plan::strict_zip(&[left.ports.len(), left_fields.len()])?;
        let mut sources = Vec::new();
        for (port, (binding, _)) in left.ports.iter().zip(left_fields) {
            let Some(binding) = binding else { continue };
            if Some(binding.identity.binding_position) != semantic.source_binding_position {
                continue;
            }
            let evidence = match &ports.get(&id(port)).ok_or_else(missing)?.field {
                F::ProjectIROutputFieldOccurrence(f) => &f.evidence,
                F::ProjectIRJoinedRowField(f) => &f.evidence,
            };
            if evidence
                .resolved_type
                .nested
                .as_ref()
                .is_some_and(|n| Arc::ptr_eq(n, nested_type))
                && (semantic.source_field.as_ref()).is_some_and(|field| field.name == evidence.name)
            {
                sources.push(port.clone());
            }
        }
        let collect = collects.get(&id(&value.collect));
        let tail = join.outputs.get(left.ports.len()..).unwrap_or(&[]);
        if !(sources.len() == 1 && Arc::ptr_eq(&sources[0], &value.source))
            || !collect.is_some_and(|c| {
                semantic
                    .collect_read
                    .as_ref()
                    .is_some_and(|r| Arc::ptr_eq(&c.fact, r))
            })
            || !_same(&value.outputs, tail)
            || value.outputs.len() != nested_type.element_fields.len()
        {
            return Ok(false);
        }
        // U4: a LEFT JOIN nulls every element field; CROSS and INNER keep the
        // element's nullability, except that an INNER JOIN's own `on` narrows
        // a nullable element it proves cannot be NULL, as for any JOIN input.
        let node = &join.source.node.r#ref;
        let binary = &join.source.source;
        let rejected: HashSet<(Option<usize>, usize)> = binary
            .condition
            .null_rejections
            .iter()
            .map(|proof| (Some(id(&proof.field.binding)), proof.field.input_field.id()))
            .collect();
        let origins = binary.field_inputs.get(left.ports.len()..).unwrap_or(&[]);
        if origins.len() != value.outputs.len() {
            return Ok(false);
        }
        for ((r, element), (binding, original)) in value
            .outputs
            .iter()
            .zip(&nested_type.element_fields)
            .zip(origins)
        {
            let port = *ports.get(&id(r)).ok_or_else(missing)?;
            let (evidence, nullability) = match &port.field {
                F::ProjectIROutputFieldOccurrence(f) => (&f.evidence, f.effective_nullability),
                F::ProjectIRJoinedRowField(f) => (&f.evidence, f.effective_nullability),
            };
            let nulled = port.nulling.iter().any(|item| Arc::ptr_eq(item, node));
            if !Arc::ptr_eq(evidence, &element.field)
                || nulled != (join.kind == J::Left)
                || nullability
                    != resolved_join_field_nullability(
                        join.kind,
                        element.field.nullability,
                        nulled,
                        rejected.contains(&(binding.as_ref().map(id), original.id())),
                    )
            {
                return Ok(false);
            }
        }
        // Element rows are a bag without keys, dependencies, order or bound.
        let properties = definition.entry.active_properties();
        if properties.multiplicity != ProjectJoinedRowMultiplicity::Bag
            || !properties.relational.keys.is_empty()
            || !properties.relational.fds.is_empty()
            || properties.ordering.is_some()
            || properties.cardinality.is_some()
            || !join.properties.keys.is_empty()
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// py: `_project/project_sql_plan_verification.py:6653`
/// Each nested export is its Collect's own or a verified carry.
pub fn _nested_exports(plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
    use crate::_project::project_sql_plan_nested as nested;
    use crate::py::ProjectSQLProjectionOrProjectSQLAggregateProjection as Projection;
    use std::collections::HashSet;
    let collected: Vec<usize> = plan.collects.iter().map(|v| id(&v.export)).collect();
    let carried = nested::carried_projections(plan);
    let carried_export = |p: &Projection| match p {
        Projection::ProjectSQLProjection(p) => p.export.clone(),
        Projection::ProjectSQLAggregateProjection(p) => p.export.clone(),
    };
    let projected: HashSet<usize> = (plan.projections.iter().map(|p| id(&p.export)))
        .chain(plan.aggregate_projections.iter().map(|p| id(&p.export)))
        .chain(plan.window_projections.iter().map(|p| id(&p.export)))
        .collect();
    let collect_uses: HashSet<usize> = plan.collects.iter().map(|v| id(&v.r#use)).collect();
    let exports: indexmap::IndexMap<_, _> =
        plan.all_exports.iter().map(|p| (&p.r#ref, p)).collect();
    for projection in &carried {
        let export = carried_export(projection);
        let value = match nested::collect_of(plan, &export) {
            Ok(value) => value,
            Err(raised) if raised.class == "ValueError" => return Ok(false),
            Err(raised) => return Err(raised),
        };
        let nested_type = &key(&exports, &&export)?.field.evidence.resolved_type.nested;
        if !same_option(nested_type, &value.fact.nested_type) {
            return Ok(false);
        }
    }
    // `getattr(value, "use", None)`: the expressions that read a block use.
    let read_use = |e: &X| match e {
        X::ProjectSQLRelationExists(e) => Some(id(&e.r#use)),
        X::ProjectSQLRelationScalar(e) => Some(id(&e.r#use)),
        X::ProjectSQLRelationMembership(e) => Some(id(&e.r#use)),
        X::ProjectSQLAny(e) => Some(id(&e.r#use)),
        X::ProjectSQLAnyReference(e) => e.r#use.as_ref().map(id),
        X::ProjectSQLBoundLiteral(e) => Some(id(&e.r#use)),
        _ => None,
    };
    let nested_ports: HashSet<usize> = plan
        .all_exports
        .iter()
        .filter(|p| _nested_port(p))
        .map(|p| id(&p.r#ref))
        .collect();
    let expected: HashSet<usize> = collected
        .iter()
        .copied()
        .chain(carried.iter().map(|p| id(&carried_export(p))))
        .collect();
    Ok(
        collected.iter().collect::<HashSet<_>>().len() == collected.len()
            && !collected.iter().any(|r| projected.contains(r))
            && nested_ports == expected
            && !plan
                .expressions
                .iter()
                .any(|e| read_use(e).is_some_and(|u| collect_uses.contains(&u))),
    )
}

/// py: `_project/project_sql_plan_verification.py:6689`
/// Each VALUES definition owns one body whose columns are its declared header.
/// A `zip(strict=True)` length mismatch is `false` here: `_verify` maps its
/// ValueError and a `false` to the same STRUCTURE issue.
pub fn _values_structure(ast: &Ast, plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::py::ProjectValuesRelationOrProjectTableFunctionRelation as Body;
    use ProjectSQLPlanRefKind as K;
    use pietto_project_core::py::{
        ProjectValuesColumnOrProjectUnnestColumn as Column,
        ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as Root,
    };
    if !_inventory(
        &plan.values_bodies,
        |b| &b.r#ref,
        &plan.scope,
        K::ValuesBody,
    ) || !_inventory(
        &plan.values_columns,
        |c| &c.r#ref,
        &plan.scope,
        K::ValuesColumn,
    ) {
        return Ok(false);
    }
    let definitions: Vec<_> = plan
        .bindings
        .definitions
        .iter()
        .filter(|d| {
            matches!(
                entry_owner(&d.entry).definition,
                OccDef::ValuesRelationDef(_) | OccDef::TableFunctionRelationDef(_)
            )
        })
        .collect();
    if definitions.len() != plan.values_bodies.len() {
        return Ok(false);
    }
    let uses: std::collections::HashSet<usize> =
        plan.input_uses.iter().map(|u| id(&u.consumer)).collect();
    let ports: indexmap::IndexMap<_, _> = plan.result_ports.iter().map(|p| (&p.r#ref, p)).collect();
    let mut column_cursor = 0;
    for (definition, body) in definitions.iter().zip(&plan.values_bodies) {
        let ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedValuesOutput(entry) =
            &definition.entry
        else {
            return Ok(false);
        };
        let semantic = &entry.semantic_entry;
        let owner = entry.owner();
        let (root_id, root_definition, root_columns, diagnostics) = match &semantic.root {
            Root::ProjectValuesRelation(r) => (
                id(r),
                r.definition.raw(),
                r.columns.len(),
                r.diagnostics.len(),
            ),
            Root::ProjectTableFunctionRelation(r) => (
                id(r),
                r.definition.raw(),
                r.columns.len(),
                r.diagnostics.len(),
            ),
            Root::ProjectUnnestRelation(r) => (
                id(r),
                r.definition.raw(),
                r.columns.len(),
                r.diagnostics.len(),
            ),
        };
        let body_relation = union_id!(&body.relation; Body {
            ProjectValuesRelation, ProjectTableFunctionRelation,
        });
        let shape = match &owner.definition {
            OccDef::TableFunctionRelationDef(authored) => {
                _table_function_body(ast, body, *authored)?
            }
            // shortcut: the rows are compared by value (Rust copies the tuple); Python
            // checks `is` against the relation's own rows.
            _ => {
                matches!(&semantic.root, Root::ProjectValuesRelation(r) if body.rows == r.rows)
                    && body.function.is_none()
                    && body.arguments.is_empty()
                    && body.row_count.is_none()
            }
        };
        if !Arc::ptr_eq(&body.definition, &definition.r#ref)
            || !Arc::ptr_eq(&body.source, entry)
            || body_relation != root_id
            || root_definition != occ_def_raw(&owner.definition)
            || diagnostics != 0
            || !shape
            || !Arc::ptr_eq(&body.properties, &entry.active_properties)
            || uses.contains(&id(&definition.r#ref))
            || body.columns.len() != root_columns
            || body.outputs.len() != root_columns
            || definition.exports.len() != root_columns
        {
            return Ok(false);
        }
        let sources = match &semantic.root {
            Root::ProjectValuesRelation(r) => &r.columns,
            Root::ProjectTableFunctionRelation(r) => &r.columns,
            // A body relation is never an Unnest: the identity check above refused it.
            Root::ProjectUnnestRelation(_) => return Ok(false),
        };
        let end = column_cursor + body.columns.len();
        let columns = plan.values_columns.get(column_cursor..end).unwrap_or(&[]);
        column_cursor = end;
        if columns.len() != body.columns.len() || semantic.fields.len() != body.columns.len() {
            return Ok(false);
        }
        for (i, (((((column, r#ref), output), source), field), canonical)) in columns
            .iter()
            .zip(&body.columns)
            .zip(&body.outputs)
            .zip(sources)
            .zip(&semantic.fields)
            .zip(&definition.exports)
            .enumerate()
        {
            let port = ports.get(output);
            if !Arc::ptr_eq(&column.r#ref, r#ref)
                || !Arc::ptr_eq(&column.body, &body.r#ref)
                || usize::try_from(column.position) != Ok(i)
                || !Arc::ptr_eq(&column.source, source)
                || !Arc::ptr_eq(&column.semantic, field)
                || !Arc::ptr_eq(&column.field, &canonical.field)
                || !Arc::ptr_eq(&column.output, output)
                || !port.is_some_and(|port| Arc::ptr_eq(&port.source, &column.r#ref))
                || !matches!(&field.source, Column::ProjectValuesColumn(s) if Arc::ptr_eq(s, source))
            {
                return Ok(false);
            }
        }
    }
    Ok(column_cursor == plan.values_columns.len())
}

/// py: `_project/project_sql_plan_verification.py:6773`
/// Independently re-derive identity, the three values and the row bound.
pub fn _table_function_body(
    ast: &Ast,
    body: &crate::_project::project_sql_plan_values::ProjectSQLValuesBody,
    authored: Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
) -> Result<bool, Raised> {
    let Some((function, (first, second, third), row_count)) =
        pietto_qbir::_project::project_query_block_ir_verification::table_function_facts(
            ast, authored,
        )
    else {
        return Ok(false);
    };
    Ok(body.function.as_deref() == Some(function)
        && body.arguments == [first, second, third]
        && body.row_count == Some(row_count)
        && body.rows.is_empty()
        && body.columns.len() == 1)
}

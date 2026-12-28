//! Validate zero-input, Unnest, set and single-match evidence.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _FDSignature, _KeySignature, _Subject, _active_output, _actual_fd_signatures,
    _actual_key_signatures, _at_most_one_row_signatures, _class_signatures, _entry_for_owner,
    _expected_imaged_key_fd_signatures, _fd_index_valid, _frontier_key_signatures,
    _property_shape_valid, _record, _same_objects, _with_key_fd_signatures, Arc, Ast,
    ProjectGrainFactorIdentity, ProjectIRQueryBlockEntry, ProjectIRQueryBlockOperatorEvidence,
    ProjectIRQueryBlockOperatorExtensionKind, ProjectIRQueryBlockOperatorKind,
    ProjectIRQueryBlockSnapshot, ProjectIRQueryBlockTerminalBlocker,
    ProjectIRQueryBlockTerminalReason, ProjectIRQueryBlockVerificationIssue,
    ProjectIRQueryBlockVerificationIssueKind, ProjectRowUniquenessStrength, Props, PyError, PyId,
    py_index, zip_strict,
};

/// `type(actual) is ProjectIRQueryBlockRowField` row checks shared by VALUES and set
/// operations (py 4709-4721, 4895-4907): each output field is its semantic field, unjoined. A
/// `zip(strict=True)` length mismatch is CPython's `ValueError` after the shorter side.
fn zero_input_fields_valid<F>(
    fields: &[Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowField>],
    expected: &[Arc<F>],
    field: impl Fn(
        &F,
    ) -> (
        &Arc<pietto_project_core::_project::model::ProjectRowField>,
        &Arc<pietto_project_core::_project::model::ProjectModuleRowFieldIdentity>,
    ),
) -> Result<bool, PyError> {
    let mut valid = true;
    for (position, (actual, expected)) in fields.iter().zip(expected).enumerate() {
        let (row_field, identity) = field(expected);
        valid = valid
            && actual.semantic_source.py_id() == expected.py_id()
            && Arc::ptr_eq(&actual.evidence, row_field)
            && actual
                .final_identity
                .as_ref()
                .is_some_and(|i| Arc::ptr_eq(i, identity))
            && actual.field_position == position as i64
            && actual.effective_nullability == row_field.nullability
            && actual.introduction_use.is_none()
            && actual.nulling_joins.is_empty();
    }
    zip_strict(fields, expected)?;
    Ok(valid)
}

/// py: `_project/project_query_block_ir_verification.py:4681`. A VALUES producer has no use,
/// singleton classes and no key, FD or grain. shortcut: `grain.witness is semantic.origin` is
/// not checked (core types the witness as the `Object` placeholder; the builder passes the
/// origin); check it once core carries the witness.
pub fn _verify_values(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    ast: &Ast,
) -> Result<(), PyError> {
    use pietto_project_core::_project::project_grain::ProjectGrainBasisState;
    for entry in &root.entries {
        let ProjectIRQueryBlockEntry::ProjectIRCompletedValuesOutput(entry) = entry else {
            continue;
        };
        let semantic = &entry.semantic_entry;
        let result = &entry.active_properties.relational;
        let fields = &entry.active_output.row_shape.fields;
        let valid = matches!(&entry.operator.evidence,
                ProjectIRQueryBlockOperatorEvidence::ProjectCompletedValuesOutput(e) if Arc::ptr_eq(e, semantic))
            && entry.operator.kind
                == ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind(
                    ProjectIRQueryBlockOperatorExtensionKind::Values,
                )
            && fields.len() == semantic.fields.len()
            && _property_shape_valid(result)?
            && _fd_index_valid(result)?
            && result.keys.is_empty()
            && result.fds.is_empty()
            && _class_signatures(result)
                == (0..result.fields.len() as i64)
                    .map(|i| vec![i])
                    .collect::<Vec<_>>()
            && result.grain.state == ProjectGrainBasisState::Unknown
            && result.grain.factors.is_empty()
            && result.grain.dependencies.is_empty()
            && std::ptr::addr_eq(
                Arc::as_ptr(&result.grain.origin_set),
                Arc::as_ptr(&root.grain_origins),
            )
            && _zero_input_root_valid(semantic, entry, ast)
            && _unnest_root_valid(root, semantic)?;
        let valid = zero_input_fields_valid(fields, &semantic.fields, |f| (&f.field, &f.identity))?
            && valid;
        if !valid {
            _record(
                issues,
                ProjectIRQueryBlockVerificationIssueKind::SemanticEvidence,
                Some(&entry.active_output.occurrence),
            );
        }
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:4730`. An Unnest occurrence's rows are
/// its one typed input fact's element fields, in child order (D-S05-7); no other relation has
/// an Unnest root.
pub fn _unnest_root_valid(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    semantic: &Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutput,
    >,
) -> Result<bool, PyError> {
    use pietto_project_core::py::{
        DefinitionOrValuesRelationDefEtcab6652 as O,
        ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as Root,
    };
    let owner = &semantic.base_entry.owner;
    let unnest = matches!(owner.definition, O::UnnestRelationDef(_));
    let Root::ProjectUnnestRelation(relation) = &semantic.root else {
        return Ok(!unnest);
    };
    if !unnest {
        return Ok(false);
    }
    let facts = root
        .completed
        .completion
        .plan
        .semantic_facts
        .find_owner(owner);
    let fact = &relation.fact;
    let elements = fact
        .nested_type
        .as_ref()
        .map_or(&[][..], |nested| &nested.element_fields[..]);
    if !(matches!(owner.definition, O::UnnestRelationDef(d) if d == relation.definition)
        && owner.unnest == Some(fact.query_let)
        && facts.len() == 1
        && facts[0]
            .unnest_occurrence
            .as_ref()
            .is_some_and(|f| Arc::ptr_eq(f, fact))
        && fact.diagnostic.is_none()
        && relation.diagnostics.is_empty()
        && elements.len() == semantic.fields.len()
        && !semantic.fields.is_empty())
    {
        return Ok(false);
    }
    for ((field, element), identity) in semantic
        .fields
        .iter()
        .zip(elements)
        .zip(&fact.element_fields)
    {
        if !Arc::ptr_eq(&field.field, &element.field) || *field.identity != **identity {
            return Ok(false);
        }
    }
    zip_strict(&semantic.fields, &fact.element_fields)?;
    Ok(true)
}

/// py: `_project/project_query_block_ir_verification.py:4760`. The one admitted table
/// function, re-derived here without the semantic owner.
pub const GENERATE_SERIES: &str =
    "pg_catalog.generate_series(pg_catalog.int8,pg_catalog.int8,pg_catalog.int8)";

/// py: `_project/project_query_block_ir_verification.py:4763`
pub const GENERATE_SERIES_ROWS: i64 = 1048576;

/// py: `_project/project_query_block_ir_verification.py:4766`. A fixed int64 literal written
/// directly, or with one sign on it.
pub fn _authored_int(ast: &Ast, expression: pietto_ast::ast_nodes::Expr) -> Option<i64> {
    use pietto_ast::ast_nodes::{Expr, LiteralValue};
    let mut sign: i128 = 1;
    let mut expression = expression;
    if let Expr::UnaryExpr(id) = expression {
        let unary = ast.get(id);
        if unary.operator == "-" || unary.operator == "+" {
            sign = if unary.operator == "-" { -1 } else { 1 };
            expression = unary.operand;
        }
    }
    let Expr::LiteralExpr(id) = expression else {
        return None;
    };
    let LiteralValue::Int(value) = &ast.get(id).value else {
        return None;
    };
    // Beyond i128 is far outside int64 either way.
    let value: i128 = value.decimal_unlimited().parse().ok()?;
    i64::try_from(value * sign).ok()
}

/// py: `_project/project_query_block_ir_verification.py:4781`. Identity, three values and rows
/// of one admitted call, from its AST alone: `None` unless the call is exactly the admitted
/// `generate_series` with three fixed int64 values, a nonzero step and at most the D70.07 row
/// bound (a non-table-function `authored` is the caller's `None`).
pub fn table_function_facts(
    ast: &Ast,
    authored: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
) -> Option<(&'static str, (i64, i64, i64), i64)> {
    use pietto_ast::ast_nodes::NameOrDotted;
    let authored = ast.get(authored);
    let source = ast.get(authored.source);
    let call = ast.get(source.call);
    let values: Vec<Option<i64>> = call
        .arguments
        .iter()
        .map(|argument| _authored_int(ast, *argument))
        .collect();
    let NameOrDotted::NameExpr(callee) = call.callee else {
        return None;
    };
    if ast.get(callee).name != "generate_series"
        || authored.name != source.binding_name
        || values.len() != 3
    {
        return None;
    }
    let [Some(start), Some(stop), Some(step)] = values[..] else {
        return None;
    };
    if step == 0 {
        return None;
    }
    let rows =
        pietto_project_core::_project::project_table_function::series_row_count(start, stop, step)
            .ok()?;
    if rows > i128::from(GENERATE_SERIES_ROWS) {
        return None;
    }
    Some((GENERATE_SERIES, (start, stop, step), rows as i64))
}

/// py: `_project/project_query_block_ir_verification.py:4812`. A table-function root is
/// re-derived from its call; effects stay local. Its occurrence evidence is exactly the admitted
/// function's: deterministic and side-effect free, with error behavior and evaluation count
/// unknown. The output-level effect evidence stays unknown on every axis.
pub fn _zero_input_root_valid(
    semantic: &Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutput,
    >,
    entry: &Arc<crate::_project::project_query_block_ir::ProjectIRCompletedValuesOutput>,
    ast: &Ast,
) -> bool {
    use crate::_project::project_query_block_ir::ProjectIRQueryBlockOutputEffect as Effect;
    use pietto_project_core::_project::project_ir_properties::{
        ProjectIRDeterminismEvidence as Det, ProjectIRErrorBehaviorEvidence as Err,
        ProjectIREvaluationCountEvidence as Count, ProjectIRSideEffectEvidence as Side,
    };
    use pietto_project_core::py::{
        DefinitionOrValuesRelationDefEtcab6652 as O,
        ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as Root,
    };
    let definition = semantic.base_entry.owner.definition.clone();
    let Root::ProjectTableFunctionRelation(relation) = &semantic.root else {
        return !matches!(definition, O::TableFunctionRelationDef(_));
    };
    let O::TableFunctionRelationDef(authored) = definition else {
        // `table_function_facts` of another definition is `None`.
        return false;
    };
    let Some(facts) = table_function_facts(ast, authored) else {
        return false;
    };
    let Some(signature) = &relation.signature else {
        return false;
    };
    let unknown = match &entry.active_properties.effect {
        Effect::ProjectIRQueryBlockEffectEvidence(e) => {
            e.determinism == Det::Unknown
                && e.error_behavior == Err::Unknown
                && e.side_effects == Side::Unknown
                && e.evaluation_count == Count::Unknown
        }
        Effect::ProjectIREffectEvidence(e) => {
            e.determinism == Det::Unknown
                && e.error_behavior == Err::Unknown
                && e.side_effects == Side::Unknown
                && e.evaluation_count == Count::Unknown
        }
    };
    relation.diagnostics.is_empty()
        && signature.identity == facts.0
        && relation.arguments == [facts.1.0, facts.1.1, facts.1.2]
        && relation.row_count == facts.2
        && signature.determinism == Det::Deterministic.value()
        && signature.side_effects == Side::SideEffectFree.value()
        && signature.error_behavior == Err::Unknown.value()
        && signature.evaluation_count == Count::Unknown.value()
        && relation.columns.len() == 1
        && relation.columns[0].name == ast.get(authored).name
        && relation.columns[0].logical_type == "Int"
        && !relation.columns[0].nullable
        && unknown
}

/// py: `_project/project_query_block_ir_verification.py:4847`. Check N-ary authored uses and
/// subset/alternative images, without building IR. shortcut: the grain `witness` (the operation,
/// or it with the left input's properties) is not checked: core types it as the `Object`
/// placeholder; check it once core carries the witness.
pub fn _verify_set_operations(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    ast: &Ast,
) -> Result<(), PyError> {
    use pietto_project_core::_project::project_grain::ProjectGrainBasisState as State;
    use std::collections::BTreeSet;
    for entry in &root.entries {
        let ProjectIRQueryBlockEntry::ProjectIRCompletedSetOperationOutput(entry) = entry else {
            continue;
        };
        let semantic = &entry.semantic_entry;
        let operation = &semantic.root;
        let origin = &semantic.row_domain.set_origin;
        let result = &entry.active_properties.relational;
        let fields = &entry.active_output.row_shape.fields;
        let mut valid = matches!(&entry.operator.evidence,
                ProjectIRQueryBlockOperatorEvidence::ProjectCompletedSetOutput(e) if Arc::ptr_eq(e, semantic))
            && entry.operator.kind
                == ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind(
                    ProjectIRQueryBlockOperatorExtensionKind::SetOperation,
                )
            && entry.operands.len() == operation.uses.len()
            && fields.len() == semantic.fields.len()
            && _property_shape_valid(result)?
            && _fd_index_valid(result)?
            && std::ptr::addr_eq(
                Arc::as_ptr(&result.grain.origin_set),
                Arc::as_ptr(&root.grain_origins),
            );
        let mut inputs: Vec<Props> = Vec::new();
        for (ordinal, (image, source)) in entry.operands.iter().zip(&operation.uses).enumerate() {
            let producer = _entry_for_owner(root, &source.authority.owner);
            valid = valid
                && Arc::ptr_eq(&image.source, source)
                && producer.as_ref().is_some_and(|p| {
                    p.py_id() == image.producer.entry_id()
                        && p.semantic_entry_id() == source.authority.entry.py_id()
                })
                && _active_output(producer.as_ref())
                    .is_some_and(|o| Arc::ptr_eq(&image.r#use.output, &o))
                && Arc::ptr_eq(&image.r#use.slot.consumer, &entry.operator.node)
                && image.r#use.slot.input_ordinal == ordinal as i64;
            inputs.push(image.producer.active_properties().relational.clone());
        }
        zip_strict(&entry.operands, &operation.uses)?;
        valid = zero_input_fields_valid(fields, &semantic.fields, |f| (&f.field, &f.identity))?
            && valid;
        let multiplicity = operation.multiplicity.value();
        let kind = multiplicity
            .rsplit_once('_')
            .map_or(multiplicity, |(kind, _)| kind);
        let subsets: &[Props] = match kind {
            "union" | "recursive_union" => &[],
            "intersect" => &inputs,
            _ => &inputs[..inputs.len().min(1)],
        };
        let mut groups: Vec<BTreeSet<i64>> = (0..result.fields.len() as i64)
            .map(|i| BTreeSet::from([i]))
            .collect();
        for incoming in subsets {
            for value_class in &incoming.value_classes {
                let members: BTreeSet<i64> = value_class
                    .members
                    .iter()
                    .map(|field| field.field_position)
                    .collect();
                let (overlap, rest): (Vec<_>, Vec<_>) = groups
                    .into_iter()
                    .partition(|group| !group.is_disjoint(&members));
                if overlap.is_empty() {
                    valid = false;
                    groups = rest;
                    continue;
                }
                groups = rest;
                groups.push(overlap.into_iter().flatten().collect());
            }
        }
        groups.sort_by_key(|group| group.first().copied());
        let signatures: Vec<Vec<i64>> = groups
            .iter()
            .map(|group| group.iter().copied().collect())
            .collect();
        valid = valid && _class_signatures(result) == signatures;
        let mut keys: Vec<_KeySignature> = Vec::new();
        let mut facts: Vec<_FDSignature> = Vec::new();
        for incoming in subsets {
            let images: Vec<Option<Vec<i64>>> = incoming
                .value_classes
                .iter()
                .map(|value_class| {
                    signatures
                        .iter()
                        .find(|signature| {
                            value_class
                                .members
                                .iter()
                                .all(|member| signature.contains(&member.field_position))
                        })
                        .cloned()
                })
                .collect();
            let (imaged_keys, imaged_fds) =
                _expected_imaged_key_fd_signatures(incoming, result, &images, true)?;
            keys.extend(imaged_keys);
            facts.extend(imaged_fds);
        }
        let mut expected_keys = _frontier_key_signatures(&keys);
        let mut expected_fds =
            _with_key_fd_signatures(facts, &expected_keys, result.value_classes.len());
        // Independently: an EXCEPT of its own left relation keeps no row where
        // both reads give the same rows.
        let first = &operation.uses[0].authority;
        if kind == "except"
            && operation.uses[1..]
                .iter()
                .any(|item| Arc::ptr_eq(&item.authority.owner, &first.owner))
            && !pietto_project_core::_project::project_ir_relational_properties::reads_capturing_limit(
                ast,
                &first.owner,
                &first.completion,
            )
        {
            (expected_keys, expected_fds) = _at_most_one_row_signatures(
                &expected_keys,
                &expected_fds,
                result.value_classes.len(),
            );
        }
        valid = valid
            && _actual_key_signatures(result)? == expected_keys
            && _actual_fd_signatures(result)? == expected_fds;
        let grain = &result.grain;
        match origin {
            None => valid = false,
            Some(origin) => {
                if let Some(factor) = &origin.factor {
                    valid = valid
                        && grain.state == State::Factorized
                        && grain.active.len() == 1
                        && grain.active[0].py_id() == factor.py_id()
                        && grain.factors.len() == 1
                        && grain.factors[0].identity.py_id() == factor.py_id()
                        && grain.dependencies.is_empty();
                } else {
                    let left = &py_index(&inputs, 0)?.grain;
                    let global_input = left.state == State::Global
                        || (kind == "intersect"
                            && inputs.iter().any(|p| p.grain.state == State::Global));
                    let retained = left.state == State::Factorized
                        && py_index(&inputs, 0)?
                            .keys
                            .iter()
                            .any(|key| key.strength == ProjectRowUniquenessStrength::Strict);
                    // Independently: a keyless subset of a factorized input is its own row
                    // domain.
                    let fresh = !global_input && !retained && left.state == State::Factorized;
                    let expected_state = if global_input {
                        State::Global
                    } else if retained || fresh {
                        State::Factorized
                    } else {
                        State::Unknown
                    };
                    valid = valid && grain.state == expected_state;
                    if global_input {
                        valid = valid
                            && grain.factors.is_empty()
                            && grain.active.is_empty()
                            && grain.dependencies.is_empty();
                    } else if fresh {
                        let identities: Vec<ProjectGrainFactorIdentity> =
                            grain.factors.iter().map(|f| f.identity.clone()).collect();
                        valid = valid
                            && grain.active.len() == 1
                            && matches!(&grain.active[0],
                                ProjectGrainFactorIdentity::ProjectSetGrainFactorIdentity(factor)
                                    if Arc::ptr_eq(&factor.origin(), origin))
                            && _same_objects(&identities, &grain.active)
                            && grain.dependencies.is_empty();
                    } else {
                        let active: &[ProjectGrainFactorIdentity] =
                            if retained { &left.active } else { &[] };
                        valid = valid
                            && _same_objects(&grain.factors, &left.factors)
                            && _same_objects(&grain.active, active)
                            && _same_objects(&grain.dependencies, &left.dependencies);
                    }
                }
            }
        }
        if !valid {
            _record(
                issues,
                ProjectIRQueryBlockVerificationIssueKind::SemanticEvidence,
                Some(&entry.operator as &dyn _Subject),
            );
        }
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:5023`
pub fn _verify_single_match_retention(
    root: &std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<std::sync::Arc<
        crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationIssue,
    >>,
    _ast: &Ast,
) -> Result<(), PyError> {
    use ProjectIRQueryBlockEntry as E;
    use ProjectIRQueryBlockTerminalReason as R;
    use ProjectIRQueryBlockVerificationIssueKind as K;
    use pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as S;
    use pietto_project_core::_project::project_single_match::{
        ProjectSingleMatchProof, ProjectSingleMatchRoot as Root, ProjectSingleMatchState,
    };
    let source = &root.completed.single_matches;
    if !Arc::ptr_eq(&source.root, &root.completed.effective_outputs)
        || root.requirements.len() != source.entries.len()
    {
        _record(issues, K::SemanticEvidence, None);
        return Ok(());
    }
    for (position, (retained, assessment)) in
        root.requirements.iter().zip(&source.entries).enumerate()
    {
        let owner = _entry_for_owner(root, &assessment.request.owner);
        let invalid = assessment.state == ProjectSingleMatchState::Invalid;
        let mut valid = retained.position == position as i64
            && Arc::ptr_eq(&retained.assessment, assessment)
            && matches!((&retained.owner_entry, &owner),
                (Some(retained), Some(owner)) if retained.py_id() == owner.py_id());
        let represented = matches!(&owner, Some(owner) if !matches!(owner, E::ProjectIRQueryBlockTerminal(_)))
            && !invalid;
        if invalid {
            valid = valid
                && matches!(&owner, Some(E::ProjectIRQueryBlockTerminal(terminal))
                    if matches!(terminal.reason, R::InvalidSingleMatch | R::SemanticOutputNonConcrete));
        }
        let mut expected_boundaries = Vec::new();
        if represented {
            for original in &assessment.joins {
                let candidates: Vec<_> = match &owner {
                    Some(E::ProjectIRCompletedQueryBlockOutput(owner)) => owner
                        .join_prefix
                        .iter()
                        .flat_map(|prefix| prefix.joins.iter())
                        .filter(|join| Arc::ptr_eq(&join.source, original))
                        .collect(),
                    _ => Vec::new(),
                };
                match candidates.as_slice() {
                    [join] => expected_boundaries.push((*join).clone()),
                    _ => valid = false,
                }
            }
        }
        valid = valid
            && _same_objects(&retained.boundaries, &expected_boundaries)
            && retained.proofs.len() == assessment.proofs.len();
        // `children` must be empty: a Rust proof root never holds a nested proof.
        let check_proof = |image: &Arc<
            crate::_project::project_query_block_ir::ProjectIRSingleMatchProofImage,
        >,
                           proof: &Arc<ProjectSingleMatchProof>|
         -> Result<bool, PyError> {
            if !Arc::ptr_eq(&image.source, proof) {
                return Ok(false);
            }
            let retains = |id: usize| proof.roots.iter().any(|item| item.py_id() == id);
            let mut selected = Vec::new();
            if represented {
                for (original, mapped) in zip_strict(&assessment.joins, &expected_boundaries)? {
                    let boundary = original.input_uses.get(1);
                    if proof.roots.iter().any(|item| match item {
                        Root::JoinInputUse(item) => {
                            boundary.is_some_and(|use_| Arc::ptr_eq(item, use_))
                        }
                        Root::Condition(item) => Arc::ptr_eq(item, &original.condition),
                        _ => false,
                    }) {
                        selected.push(mapped.clone());
                    }
                }
                if selected.len() != 1 {
                    return Ok(false);
                }
            }
            let producers: Vec<_> = proof
                .roots
                .iter()
                .flat_map(|item| {
                    root.entries
                        .iter()
                        .filter(move |entry| entry.semantic_entry_id() == item.py_id())
                })
                .cloned()
                .collect();
            let mut nodes = Vec::new();
            for producer in &producers {
                match producer {
                    E::ProjectIRCompletedQueryBlockOutput(producer) => nodes.extend(
                        producer
                            .operators
                            .iter()
                            .filter(|operator| retains(operator.evidence.py_id()))
                            .map(|operator| operator.node.clone()),
                    ),
                    E::ProjectIRReusedEffectiveOutput(producer) => nodes.extend(
                        producer
                            .semantic_entry
                            .fragment
                            .logical_stage
                            .operators
                            .iter()
                            .filter(|operator| retains(operator.py_id()))
                            .map(|operator| operator.node.clone()),
                    ),
                    E::ProjectIRReboundExistingOutput(producer) => {
                        let original_ops =
                            &producer.semantic_entry.fragment.logical_stage.operators;
                        let rebuilt_ops = &producer.rebuilt_fragment.logical_stage.operators;
                        if original_ops.len() != rebuilt_ops.len() {
                            return Ok(false);
                        }
                        nodes.extend(
                            original_ops
                                .iter()
                                .zip(rebuilt_ops)
                                .filter(|(operator, _)| retains(operator.py_id()))
                                .map(|(_, rebuilt)| rebuilt.node.clone()),
                        );
                    }
                    _ => {}
                }
            }
            Ok(_same_objects(&image.boundaries, &selected)
                && _same_objects(&image.producers, &producers)
                && _same_objects(&image.premise_nodes, &nodes)
                && image.children.is_empty())
        };
        if valid {
            for (image, proof) in retained.proofs.iter().zip(&assessment.proofs) {
                if !check_proof(image, proof)? {
                    valid = false;
                    break;
                }
            }
        }
        if let Some(diagnostic) = &assessment.diagnostic {
            valid = valid
                && root
                    .completed
                    .diagnostics
                    .iter()
                    .any(|item| Arc::ptr_eq(item, diagnostic));
        }
        if !valid {
            _record(issues, K::SemanticEvidence, None);
        }
    }
    for entry in &root.entries {
        let E::ProjectIRQueryBlockTerminal(terminal) = entry else {
            continue;
        };
        if terminal.reason == R::InvalidSingleMatch {
            let owner = entry.owner();
            let invalid: Vec<_> = source
                .entries
                .iter()
                .filter(|item| {
                    Arc::ptr_eq(&item.request.owner, &owner)
                        && item.state == ProjectSingleMatchState::Invalid
                })
                .cloned()
                .collect();
            if invalid.is_empty()
                || !matches!(&terminal.blocker,
                    ProjectIRQueryBlockTerminalBlocker::SingleMatches(items) if _same_objects(items, &invalid))
            {
                _record(issues, K::SemanticEvidence, None);
            }
        }
        if terminal.reason == R::ActiveInputsIrNonConcrete {
            let dependencies = match &terminal.semantic_entry {
                S::ProjectExistingEffectiveOutput(e) => e.dependencies.clone(),
                S::ProjectEffectiveOutputTerminal(e) => e.dependencies.clone(),
                S::ProjectCompletedEffectiveOutput(e) => e.dependencies.clone(),
                S::ProjectCompletedSetOutput(e) => e.dependencies(),
                S::ProjectCompletedValuesOutput(e) => e.dependencies(),
                S::ProjectEffectiveOutputCompletionTerminal(e) => e.dependencies.clone(),
            };
            let expected: Vec<_> = dependencies
                .iter()
                .filter_map(
                    |dependency| match _entry_for_owner(root, &dependency.target) {
                        Some(E::ProjectIRQueryBlockTerminal(target)) => Some(target),
                        _ => None,
                    },
                )
                .collect();
            if expected.is_empty()
                || !matches!(&terminal.blocker,
                    ProjectIRQueryBlockTerminalBlocker::Terminals(items) if _same_objects(items, &expected))
            {
                _record(issues, K::SemanticEvidence, None);
            }
        }
    }
    Ok(())
}

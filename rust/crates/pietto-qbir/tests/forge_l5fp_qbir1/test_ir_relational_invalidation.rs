//! `tests/test_ir_relational_invalidation.py` (base `c32efdd`): sources `_pietto_project_join._source`,
//! `_pietto_ir_sources.set_source`, `_pietto_project_single_match._asymmetric_source`.
//!
//! Python sets fields **in place** (`object.__setattr__(right, ...)` on a join input, a grain,
//! the operative condition set). Rust rebuilds the path from the snapshot to the record: where
//! the verifier accepts that rebuild unchanged ([`assert_rebuilt`]) the port is exact; where it
//! refuses the unchanged rebuild by identity (the completed result's operative set) the row is
//! class I, `type-enforced` ([`assert_class_i`]), and its positive assertions are ported.

use std::sync::Arc;

use pietto_project_core::_project::project_ir::{
    ProjectIROutputAnchor as Anchor, ProjectIRStageFieldAnchor,
};
use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as RowOutput;
use pietto_project_core::_project::project_single_match::{
    ProjectSingleMatchProofKind, ProjectSingleMatchRoot as Root,
};
use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions;
use pietto_qbir::_project::project_query_block_ir::{
    ProjectIRCompletedSetOperationOutput, ProjectIRQueryBlockEntry as Entry,
    ProjectIRQueryBlockSnapshot,
};

use super::common::{
    assert_class_i, assert_rebuilt, query_block, request, roots_case, roots_with_other, source,
    with_final_join, with_query_block, with_requests,
};
use crate::forge::{Forge, Roots, with_entry};
use crate::replace;

/// tests/test_ir_relational_invalidation.py::test_swapped_same_schema_active_producer_is_not_a_valid_input_image
#[test]
fn test_swapped_same_schema_active_producer_is_not_a_valid_input_image() {
    let roots = roots_case("join_true");
    let entry = query_block(&roots, "result");
    let joined = &entry.join_prefix.as_ref().expect("join prefix").final_join;
    let [left, right] = &joined.inputs[..] else {
        panic!("two inputs")
    };
    assert!(left.producer.is_some() && right.producer.is_some());
    // Python set both fields in place; the rebuilt final join is accepted unchanged.
    let unchanged = with_final_join(&roots, "result", |join| join.forge_copy());
    let forged = with_final_join(&roots, "result", |join| {
        let r#use = Arc::new(replace!(right.r#use, output = left.r#use.output.clone()));
        let right = Arc::new(replace!(
            right,
            r#use = r#use,
            producer = left.producer.clone()
        ));
        replace!(join, inputs = with_entry(&join.inputs, 1, |_| right))
    });
    assert_rebuilt(&roots, &unchanged, &forged);
}

/// tests/test_ir_relational_invalidation.py::test_stage_anchor_cannot_replace_a_canonical_join_producer_anchor
#[test]
fn test_stage_anchor_cannot_replace_a_canonical_join_producer_anchor() {
    let roots = roots_case("join_true");
    assert!(roots.verify(&roots.snapshot).verified());
    // Python set the anchor in place; the rebuilt input's properties are accepted unchanged.
    let unchanged = with_final_join(&roots, "result", |join| join.forge_copy());
    let forged = with_final_join(&roots, "result", |join| {
        let input = &join.inputs[0];
        let properties = &input.source_properties;
        let output = match &properties.output {
            RowOutput::ProjectIRRelationRowOutput(output) => {
                let occurrence = &output.occurrence;
                let anchor =
                    Anchor::ProjectIRStageFieldAnchor(Arc::new(ProjectIRStageFieldAnchor {
                        producer: occurrence.producer.clone(),
                        field_position: 0,
                    }));
                let occurrence = Arc::new(replace!(occurrence, anchor = anchor));
                RowOutput::ProjectIRRelationRowOutput(Arc::new(replace!(
                    output,
                    occurrence = occurrence
                )))
            }
            _ => panic!("a relation row output"),
        };
        let properties = Arc::new(replace!(properties, output = output));
        let input = Arc::new(replace!(input, source_properties = properties));
        replace!(join, inputs = with_entry(&join.inputs, 0, |_| input))
    });
    assert_rebuilt(&roots, &unchanged, &forged);
}

/// tests/test_ir_relational_invalidation.py::test_coherent_loss_of_grain_images_is_rejected_against_semantic_authority
#[test]
fn test_coherent_loss_of_grain_images_is_rejected_against_semantic_authority() {
    let roots = roots_case("join_true");
    let entry = query_block(&roots, "result");
    assert!(entry.join_prefix.is_some());
    assert!(!entry.source_properties.grain.active.is_empty());
    // Python emptied each grain in place; the rebuilt entry is accepted unchanged.
    let unchanged = with_query_block(&roots, "result", |entry| entry.forge_copy());
    let forged = with_query_block(&roots, "result", |entry| {
        let lose = |items: &[Arc<_>]| -> Vec<_> {
            (items.iter())
                .map(|properties: &Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties>| {
                    let relational = &properties.relational;
                    let grain = Arc::new(replace!(relational.grain, active = Vec::new()));
                    let relational = Arc::new(replace!(relational, grain = grain));
                    Arc::new(replace!(properties, relational = relational))
                })
                .collect()
        };
        replace!(
            entry,
            join_properties = lose(&entry.join_properties),
            row_properties = lose(&entry.row_properties)
        )
    });
    assert_rebuilt(&roots, &unchanged, &forged);
}

fn set_entry(snapshot: &ProjectIRQueryBlockSnapshot) -> Arc<ProjectIRCompletedSetOperationOutput> {
    (snapshot.entries.iter())
        .find_map(|entry| match entry {
            Entry::ProjectIRCompletedSetOperationOutput(entry) => Some(entry.clone()),
            _ => None,
        })
        .expect("a set operation")
}

fn with_set(
    roots: &Roots,
    operands: Option<
        Vec<Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRSetOperandInput>>,
    >,
) -> Arc<ProjectIRQueryBlockSnapshot> {
    let old = set_entry(&roots.snapshot);
    let new = Arc::new(match operands {
        Some(operands) => replace!(old, operands = operands),
        None => old.forge_copy(),
    });
    roots.with_entries(|item| match item {
        Entry::ProjectIRCompletedSetOperationOutput(entry) if Arc::ptr_eq(entry, &old) => {
            Entry::ProjectIRCompletedSetOperationOutput(new.clone())
        }
        other => other.clone(),
    })
}

/// tests/test_ir_relational_invalidation.py::test_set_operand_occurrences_cannot_be_dropped_duplicated_or_grafted
#[test]
fn test_set_operand_occurrences_cannot_be_dropped_duplicated_or_grafted() {
    let text = source("set_lhs_rhs_lhs");
    // `foreign`: the same program built a second time into the same arena.
    let (roots, other) = roots_with_other("set_operands", &text, &text);
    let operands = set_entry(&roots.snapshot).operands.clone();
    let foreign = set_entry(&other).operands[0].clone();
    // Python set the entry's operands in place; the rebuilt entry is accepted unchanged.
    let unchanged = with_set(&roots, None);
    for changed in [
        operands[..operands.len() - 1].to_vec(),
        [operands.clone(), vec![operands[0].clone()]].concat(),
        operands.iter().rev().cloned().collect(),
        with_entry(&operands, 0, |_| foreign.clone()),
    ] {
        assert_rebuilt(&roots, &unchanged, &with_set(&roots, Some(changed)));
    }
}

/// tests/test_ir_relational_invalidation.py::test_single_match_obligations_and_proofs_cannot_be_replaced
#[test]
fn test_single_match_obligations_and_proofs_cannot_be_replaced() {
    let original = roots_case("sm_asym_unique");
    let first = request(&original.completed, 0);
    let roots = with_requests(original, &[first]);
    assert!(roots.verify(&roots.snapshot).verified());
    let retained = &roots.snapshot.requirements[0];
    assert!(retained.boundaries.len() == 1 && retained.proofs.len() == 1);
    let image = &retained.proofs[0];
    let source_proof = &retained.assessment.proofs[0];
    assert!(Arc::ptr_eq(&image.source, source_proof));
    assert_eq!(source_proof.kind, ProjectSingleMatchProofKind::MatchedKey);
    let [
        Root::Condition(condition),
        Root::KeyMatch(matched),
        Root::Key(key),
        equalities @ ..,
    ] = &source_proof.roots[..]
    else {
        panic!("condition, key match, key, equalities")
    };
    assert!(Arc::ptr_eq(
        condition,
        retained.assessment.condition.as_ref().expect("condition")
    ));
    assert!(condition.environment.predicate_expression.is_some());
    assert!(std::ptr::eq(
        matched.condition.as_ptr(),
        Arc::as_ptr(condition)
    ));
    assert!(Arc::ptr_eq(
        &matched.binding,
        &retained.assessment.request.r#use.target_binding
    ));
    assert!(Arc::ptr_eq(&matched.key, key));
    assert!(
        equalities.len() == matched.equalities.len()
            && (equalities.iter().zip(&matched.equalities)).all(
                |(root, equality)| matches!(root, Root::Equality(e) if Arc::ptr_eq(e, equality))
            )
    );
    assert!(image.boundaries == retained.boundaries);
    let requirements = |items| Arc::new(replace!(roots.snapshot, requirements = items));
    // `missing` and `extra` replace the snapshot's own field: exact.
    assert!(!roots.verify(&requirements(vec![])).verified());
    assert!(
        !roots
            .verify(&requirements(vec![retained.clone(), retained.clone()]))
            .verified()
    );
    // `foreign_proof` and `scope` change the retained requirement the snapshot names.
    let unchanged = requirements(vec![Arc::new(retained.forge_copy())]);
    let proof = Arc::new(replace!(
        image,
        source = Arc::new(image.source.forge_copy())
    ));
    let foreign_proof = requirements(vec![Arc::new(replace!(retained, proofs = vec![proof]))]);
    let scope = requirements(vec![Arc::new(replace!(retained, boundaries = vec![]))]);
    assert_rebuilt(&roots, &unchanged, &foreign_proof);
    assert_rebuilt(&roots, &unchanged, &scope);
}

/// tests/test_ir_relational_invalidation.py::test_current_match_views_cannot_graft_evidence
#[test]
fn test_current_match_views_cannot_graft_evidence() {
    let roots = roots_case("join_link");
    assert!(roots.verify(&roots.snapshot).verified());
    let entry = query_block(&roots, "result");
    let joined = &entry.join_prefix.as_ref().expect("join prefix").final_join;
    let predicate =
        (joined.condition.environment.predicate_expression.as_ref()).expect("predicate expression");
    assert_eq!(predicate.calls.len(), 1);
    // Python set each member in place; the rebuilt final join is accepted unchanged.
    let unchanged = with_final_join(&roots, "result", |join| join.forge_copy());
    for member in [
        "condition",
        "source_properties",
        "input_properties",
        "producer",
    ] {
        let forged = with_final_join(&roots, "result", |join| match member {
            "condition" => replace!(join, condition = Arc::new(join.condition.forge_copy())),
            "source_properties" => replace!(
                join,
                source_properties = Arc::new(join.source_properties.forge_copy())
            ),
            "input_properties" => {
                let input = &join.inputs[0];
                let properties = Arc::new(input.source_properties.forge_copy());
                let input = Arc::new(replace!(input, source_properties = properties));
                replace!(join, inputs = with_entry(&join.inputs, 0, |_| input))
            }
            _ => {
                let input = Arc::new(replace!(join.inputs[0], producer = None));
                replace!(join, inputs = with_entry(&join.inputs, 0, |_| input))
            }
        });
        assert_rebuilt(&roots, &unchanged, &forged);
    }
}

/// tests/test_ir_relational_invalidation.py::test_current_view_requires_exact_condition_singleton
#[test]
fn test_current_view_requires_exact_condition_singleton() {
    let roots = roots_case("join_link");
    assert!(roots.verify(&roots.snapshot).verified());
    let entry = query_block(&roots, "result");
    let joined = &entry.join_prefix.as_ref().expect("join prefix").final_join;
    let outputs = &roots.snapshot.completed.effective_outputs;
    let operative = outputs
        .operative_conditions
        .as_ref()
        .expect("operative conditions");
    let entries = match operative {
        Conditions::ProjectJoinConditionSet(set) => set.entries.clone(),
        Conditions::ProjectJoinConditionCompletion(completion) => completion.entries.clone(),
    };
    assert!(entries.len() == 1 && Arc::ptr_eq(&entries[0], &joined.condition));
    let predicate =
        (joined.condition.environment.predicate_expression.as_ref()).expect("predicate expression");
    assert_eq!(predicate.calls.len(), 1);
    // type-enforced (class I): the operative set sits behind the completed result's shared
    // `Arc<ProjectEffectiveOutputCompletion>`; "one" is the unchanged original.
    let with = |operative| {
        let outputs = Arc::new(replace!(outputs, operative_conditions = operative));
        let completed = Arc::new(replace!(
            roots.snapshot.completed,
            effective_outputs = outputs
        ));
        Arc::new(replace!(roots.snapshot, completed = completed))
    };
    let with_entries = |items: Vec<_>| {
        Some(match operative {
            Conditions::ProjectJoinConditionSet(set) => {
                Conditions::ProjectJoinConditionSet(Arc::new(replace!(set, entries = items)))
            }
            Conditions::ProjectJoinConditionCompletion(completion) => {
                Conditions::ProjectJoinConditionCompletion(Arc::new(replace!(
                    completion,
                    entries = items
                )))
            }
        })
    };
    let unchanged = with(Some(operative.clone()));
    assert_class_i(&roots, &unchanged, &with(with_entries(vec![])));
    assert_class_i(
        &roots,
        &unchanged,
        &with(with_entries([entries.clone(), entries.clone()].concat())),
    );
    assert_class_i(&roots, &unchanged, &with(None));
}

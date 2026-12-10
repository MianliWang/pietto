//! Forged-input tests of lane l5fp-pcore1 whose subject is the query-block IR
//! (`stage2/lanes/L5-FORGE-INDEX.md`): each test is the Rust port of the Python test named on its
//! first doc line.
#![allow(clippy::arc_with_non_send_sync)] // the IR's records are not `Send`/`Sync`

use crate::{assert_py_err, forge, replace};

use std::sync::Arc;

use pietto_project_core::_project::project_completed_semantics::with_project_single_match_requests;
use pietto_project_core::_project::project_single_match::{
    ProjectSingleMatchRequest, ProjectSingleMatchScope, ProjectSingleMatchUnit,
};
use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions;
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    ProjectIRQueryBlockVerificationStatus as Status, verify_project_query_block_ir,
};

/// `_unique_source("inner", "Link(lhs, r)")`.
const UNIQUE_LINK: &str = "shape Row:\n    id: Int\n    key: Int | None\n    allow_any: Bool | None\n    row_key = unique(id)\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nrelationship Link(l: Row, r: Row):\n    l.id == r.id\nquery result:\n    from lhs\n    let r = rhs\n    inner join r on Link(lhs, r)\n    select:\n        id = lhs.id\n";

/// tests/test_semantic_join_single_match.py::test_request_roots_are_retained_and_cannot_graft_an_unrelated_snapshot
#[test]
fn test_request_roots_are_retained_and_cannot_graft_an_unrelated_snapshot() {
    let (ast, original) = forge::completed("sm_retained", &[("main.pietto", UNIQUE_LINK)]);
    let snapshot = build_project_query_block_ir(&original, &ast).expect("a snapshot");
    let verified = verify_project_query_block_ir(&snapshot, &ast).expect("a verification");
    assert_eq!(verified.status, Status::Verified);
    let condition = match &original.roots.join_conditions {
        Conditions::ProjectJoinConditionSet(set) => set.entries[0].clone(),
        Conditions::ProjectJoinConditionCompletion(completion) => completion.entries[0].clone(),
    };
    let request = Arc::new(ProjectSingleMatchRequest {
        owner: condition.r#use.owner.clone(),
        r#use: condition.r#use.clone(),
        scope: ProjectSingleMatchScope::DirectBinary,
        unit: ProjectSingleMatchUnit::ActualMatchedBagOccurrence,
        condition: None,
        input_pairs: None,
    });
    let checked = with_project_single_match_requests(&ast, &original, &[request]);
    assert!(checked.ok);
    let retained = build_project_query_block_ir(&checked, &ast).expect("a retained snapshot");
    assert!(
        verify_project_query_block_ir(&retained, &ast)
            .expect("a verification")
            .verified()
    );
    assert_eq!(retained.requirements.len(), 1);
    assert!(Arc::ptr_eq(
        &retained.requirements[0].assessment,
        &checked.single_matches.entries[0]
    ));
    assert!(!retained.requirements[0].boundaries.is_empty());
    // `dataclasses.replace(snapshot, completed=checked)`: the copy's `__post_init__` refuses.
    let grafted = replace!(&*snapshot, completed = checked.clone());
    assert_py_err!(
        grafted.__post_init__(),
        ValueError,
        "every exact request occurrence"
    );
    // `object.__setattr__(snapshot, "completed", checked)`: the verifier refuses.
    let rejected = verify_project_query_block_ir(&Arc::new(grafted), &ast).expect("a verification");
    assert_eq!(rejected.status, Status::Invalid);
}

/// tests/test_ir_join_outputs.py::test_current_join_retains_verified_combined_ir
#[test]
fn test_current_join_retains_verified_combined_ir() {
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as Output;
    use pietto_qbir::_project::project_query_block_ir::{
        ProjectIRCompletedQueryBlockOutput, ProjectIRQueryBlockEntry,
    };
    use pietto_qbir::_project::project_query_block_ir_verification::build_project_query_block_ir_analysis_bundle;

    let roots = forge::roots_main(
        "join_out_combined",
        &UNIQUE_LINK
            .replace("    row_key = unique(id)\n", "")
            .replace("on Link(lhs, r)", "on lhs.id == r.id"),
    );
    assert!(roots.completed.ok);
    let ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) = roots.entry("result")
    else {
        panic!("a completed query-block output")
    };
    let prefix = entry.join_prefix.as_ref().expect("a join prefix");
    assert!(Arc::ptr_eq(
        &prefix.region,
        &roots.completed.effective_outputs.current_regions[0]
    ));
    assert!(matches!(
        &entry.source_properties.output,
        Output::ProjectIRJoinRowOutput(output) if Arc::ptr_eq(output, &prefix.final_join.output)
    ));
    assert!(Arc::ptr_eq(
        &prefix.final_join.source,
        &prefix.region.joins[0]
    ));
    let verification = roots.verify(&roots.snapshot);
    assert_eq!(verification.status, Status::Verified);
    assert!(verification.issues.is_empty());
    let bundle = build_project_query_block_ir_analysis_bundle(&verification).expect("a bundle");
    assert!(Arc::ptr_eq(&bundle.root(), &roots.snapshot));
    // `replace(entry, join_prefix=None, join_properties=())`.
    let forged = ProjectIRCompletedQueryBlockOutput {
        semantic_entry: entry.semantic_entry.clone(),
        source_properties: entry.source_properties.clone(),
        starting_allocation: entry.starting_allocation.clone(),
        ending_allocation: entry.ending_allocation.clone(),
        operators: entry.operators.clone(),
        row_outputs: entry.row_outputs.clone(),
        scalar_outputs: entry.scalar_outputs.clone(),
        input_slots: entry.input_slots.clone(),
        uses: entry.uses.clone(),
        aggregate_contexts: entry.aggregate_contexts.clone(),
        window_policies: entry.window_policies.clone(),
        effects: entry.effects.clone(),
        row_properties: entry.row_properties.clone(),
        active_output: entry.active_output.clone(),
        active_properties: entry.active_properties.clone(),
        relation_input: entry.relation_input.clone(),
        join_prefix: None,
        join_properties: Vec::new(),
    };
    assert_py_err!(forged.__post_init__(), ValueError, "dense allocation");
}

/// `tests/test_ir_project_binary_join.py`'s `_source()`.
const BINARY_JOIN: &str = include_str!("forge_l5fp_pcore1/binary_join.pietto");

/// `_region(built, name)`: the one current JOIN region of `name`.
fn current_region(
    roots: &forge::Roots,
    name: &str,
) -> Arc<pietto_project_core::_project::project_current_joins::ProjectCurrentJoinRegion> {
    let matches: Vec<_> = (roots.completed.effective_outputs.current_regions.iter())
        .filter(|item| item.ledger.owner.identity.declared_name == name)
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

/// `_build(root, source)`: completed, built and verified.
fn binary_join_roots(name: &str, source: &str) -> forge::Roots {
    let roots = forge::roots_main(name, source);
    let verified = roots.verify(&roots.snapshot);
    assert_eq!(verified.status, Status::Verified, "{:?}", verified.issues);
    roots
}

/// tests/test_ir_project_binary_join.py::test_join_carriers_reject_forged_effect_topology_and_match_evidence
///
/// Type-enforced: `replace(direct, kind=LEFT)` (`init=False`: `ProjectCurrentBinaryJoin::new` derives
/// `kind` from the condition's use; no constructor argument carries it).
#[test]
fn test_join_carriers_reject_forged_effect_topology_and_match_evidence() {
    use pietto_project_core::_project::project_current_joins::{
        ProjectCurrentBinaryJoin, ProjectCurrentJoinRegion,
    };
    use pietto_project_core::_project::project_ir::ProjectIRSnapshotScope;
    use pietto_project_core::_project::project_join_conditions::ProjectJoinConditionKeyMatch;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockStructuralExtension;

    let roots = binary_join_roots("binary_join_forged", BINARY_JOIN);
    let ast = &roots.ast;
    let direct = current_region(&roots, "inner_one").join_properties[0].join();
    let rebuilt = |left_fields, starting_allocation| {
        forge::py_err(|| {
            Ok(ProjectCurrentBinaryJoin::new(
                ast,
                direct.condition.clone(),
                direct.left_input.clone(),
                direct.right_input.clone(),
                left_fields,
                starting_allocation,
                direct.prefix.clone(),
                direct.input_scope.clone(),
            ))
        })
    };
    let fields = &direct.left_fields;
    assert!(fields.len() >= 2);
    let mut swapped = fields.clone();
    swapped.swap(0, 1);
    assert_py_err!(
        rebuilt(swapped, direct.starting_allocation.clone()),
        ValueError,
        "exact binding/input authority"
    );

    let condition = &direct.condition;
    let matched = (condition.key_matches.iter())
        .find(|item| Arc::ptr_eq(&item.binding, &condition.r#use.target_binding))
        .expect("the target's key match");
    assert_py_err!(
        forge::py_check(|| {
            ProjectJoinConditionKeyMatch::new(
                Arc::downgrade(condition),
                condition,
                matched.binding.clone(),
                direct.left_input.keys[0].clone(),
            );
        }),
        ValueError,
        "complete exact input key"
    );

    let multi = current_region(&roots, "multi_left");
    let mut reversed = multi.operative.clone();
    reversed.reverse();
    assert_py_err!(
        forge::py_check(|| {
            ProjectCurrentJoinRegion::new(
                ast,
                multi.conditions.clone(),
                multi.ledger.clone(),
                multi.starting_allocation.clone(),
                multi.input_scope.clone(),
                multi.input_properties.clone(),
                reversed,
            );
        }),
        ValueError,
        "exact operative condition/input membership"
    );

    let mut foreign = (*direct.starting_allocation).clone();
    foreign.scope = ProjectIRSnapshotScope::new();
    assert_py_err!(
        rebuilt(fields.clone(), Arc::new(foreign)),
        ValueError,
        "exact allocation scope"
    );

    let structural = &roots.snapshot.structural;
    assert!(structural.uses.len() > 1);
    let mut uses = structural.uses.clone();
    uses.reverse();
    let forged = ProjectIRQueryBlockStructuralExtension {
        base_plan: structural.base_plan.clone(),
        join_stage: structural.join_stage.clone(),
        starting_allocation: structural.starting_allocation.clone(),
        ending_allocation: structural.ending_allocation.clone(),
        nodes: structural.nodes.clone(),
        outputs: structural.outputs.clone(),
        input_slots: structural.input_slots.clone(),
        uses,
    };
    assert_py_err!(forged.__post_init__(), ValueError, "dense");
}

/// tests/test_ir_project_binary_join.py::test_join_fd_index_preserves_arbitrary_width_python_int_masks
#[test]
fn test_join_fd_index_preserves_arbitrary_width_python_int_masks() {
    use pietto_project_core::_project::project_ir_relational_properties::{
        ProjectIROutputValueClassSet, strict_output_fd_closure,
    };

    let fields = |prefix: &str| -> String {
        (0..72)
            .map(|position| format!("    {prefix}{position}: Int\n"))
            .collect()
    };
    let source = format!(
        "shape LeftRow:\n{}    left_key = unique(a0)\nshape RightRow:\n{}    right_key = unique(b0)\n\
         source left_rows: LeftRow = postgres.table(\"left_rows\")\n\
         source right_rows: RightRow = postgres.table(\"right_rows\")\n\
         relationship wide(left: LeftRow, right: RightRow):\n    left.a0 == right.b0\n\
         query wide_join:\n    from left_rows\n    let right = right_rows\n    inner join right on wide(left_rows, right)\n    select:\n        a0\n",
        fields("a"),
        fields("b"),
    );
    let roots = binary_join_roots("binary_join_wide", &source);
    let output = &current_region(&roots, "wide_join").join_properties[0].relational;
    assert_eq!(output.value_classes.len(), 144);
    assert_eq!(output.fd_index.universe.len(), 144);
    let all_classes =
        ProjectIROutputValueClassSet::new(&output.fd_index, output.value_classes.clone());
    assert_eq!(all_classes.mask.count(), 144);
    let closure = strict_output_fd_closure(
        &output.fd_index,
        &ProjectIROutputValueClassSet::new(&output.fd_index, vec![output.value_classes[0].clone()]),
    );
    assert_eq!(closure.classes.mask.count(), 144);
}

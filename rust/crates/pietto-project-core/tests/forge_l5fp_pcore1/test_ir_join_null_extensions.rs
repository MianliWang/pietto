//! `tests/test_ir_join_null_extensions.py`: FULL/outer current binary JOINs and the
//! unknown-grain aggregate terminal under forged roots (`project_current_joins`,
//! `project_joined_aggregation`). Rows of this lane only.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::project_current_join_inputs::ProjectCurrentSourceField;
use pietto_project_core::_project::project_current_joins::ProjectCurrentBinaryJoin;
use pietto_project_core::_project::project_grain::ProjectGrainBasisState;
use pietto_project_core::_project::project_joined_aggregation::{
    ProjectJoinedAggregationNonConcreteReason, ProjectJoinedAggregationResult,
    ProjectNonConcreteJoinedAggregation,
};
use pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowStageResult;

use super::sm;
use crate::forge::py_panic;

/// `completed.effective_outputs.current_tails[-1].results[0].window_stage.input_aggregation`,
/// asserted non-concrete.
fn tail_aggregation(
    completed: &ProjectConcreteCompletedSemanticResult,
) -> Arc<ProjectNonConcreteJoinedAggregation> {
    let tails = &completed.effective_outputs.current_tails;
    let stage = tails.last().expect("a tail").results[0].window_stage();
    let ProjectJoinedWindowStageResult::ProjectNonConcreteJoinedWindowStage(stage) = stage else {
        panic!("a non-concrete window stage")
    };
    let ProjectJoinedAggregationResult::ProjectNonConcreteJoinedAggregation(aggregation) =
        &stage.input_aggregation
    else {
        panic!("a non-concrete aggregation")
    };
    aggregation.clone()
}

/// tests/test_ir_join_null_extensions.py::test_full_of_two_global_inputs_keeps_explicit_unknown_grain
///
/// The `init=False` replace (`relational=replace(grain, state=GLOBAL)`) is type-enforced:
/// `ProjectCurrentBinaryJoin::new` derives its properties and grain.
#[test]
fn test_full_of_two_global_inputs_keeps_explicit_unknown_grain() {
    let source = sm::two_current_globals_full(
        "        left_total = left_global.total\n        right_total = r.total\n",
    );
    let one = sm::completed("null_ext_two_globals", &source);
    assert!(one.completed.ok, "{:?}", one.completed.diagnostics);
    let regions = &one.completed.effective_outputs.current_regions;
    let join: &Arc<ProjectCurrentBinaryJoin> = &regions.last().expect("a region").joins[0];
    assert_eq!(join.left_input.grain.state, ProjectGrainBasisState::Global);
    assert_eq!(join.right_input.grain.state, ProjectGrainBasisState::Global);
    let step = &regions.last().unwrap().join_properties[0];
    assert!(Arc::ptr_eq(join, &step.join()));
    let grain = &step.relational.grain;
    assert_eq!(grain.state, ProjectGrainBasisState::Unknown);
    assert!(grain.active.is_empty());
    // Neither global row names the JOIN below its aggregate.
    assert!(grain.factors.is_empty() && grain.dependencies.is_empty());
    assert!(step.relational.keys.is_empty());
}

/// tests/test_ir_join_null_extensions.py::test_unknown_full_grain_reaches_a_typed_aggregate_safety_terminal
#[test]
fn test_unknown_full_grain_reaches_a_typed_aggregate_safety_terminal() {
    let mut ast = Ast::new();
    // A count of JOIN rows asks for no key.
    let counted = sm::two_current_globals_full("        combined = count()\n");
    let (_c, counted) = sm::completed_in(&mut ast, "null_ext_unknown_count", &counted, &[]);
    assert!(counted.ok, "{:?}", counted.diagnostics);
    let source = sm::two_current_globals_full("        combined = sum(left_global.total)\n")
        .replace(
            "    select:\n        combined",
            "    cross join lhs\n    select:\n        combined",
        );
    let (_l, local) = sm::completed_in(&mut ast, "null_ext_unknown_local", &source, &[]);
    assert!(!local.ok);
    let aggregation = tail_aggregation(&local);
    assert_eq!(
        aggregation.reason,
        ProjectJoinedAggregationNonConcreteReason::IntrinsicGrainNonConcrete
    );
    let blocker = aggregation.grain_blocker.as_ref().expect("a grain blocker");
    assert_eq!(blocker.state, ProjectGrainBasisState::Unknown);
    assert!(local.diagnostics.iter().any(|d| d.code == "PIE-S2333"));
    assert!(!local.diagnostics.iter().any(|d| d.code == "PIE-S2334"));
    let (_f, foreign) = sm::completed_in(&mut ast, "null_ext_unknown_foreign", &source, &[]);
    let foreign_aggregation = tail_aggregation(&foreign);
    assert!(foreign_aggregation.grain_blocker.is_some());
    let a = &aggregation;
    let forged = ProjectNonConcreteJoinedAggregation {
        filter_set: a.filter_set.clone(),
        input_filter: a.input_filter.clone(),
        reason: a.reason,
        mode: a.mode,
        group_key_results: a.group_key_results.clone(),
        aggregate_results: a.aggregate_results.clone(),
        stage_outputs: a.stage_outputs.clone(),
        selected_output_issues: a.selected_output_issues.clone(),
        group_protections: a.group_protections.clone(),
        grain_linkages: a.grain_linkages.clone(),
        pair_linkages: a.pair_linkages.clone(),
        grain_blocker: foreign_aggregation.grain_blocker.clone(),
        satisfying: a.satisfying.clone(),
        diagnostics: a.diagnostics.clone(),
        post_aggregate: (),
    };
    assert_py_err!(forged.__post_init__(&ast), ValueError, "exact");
}

/// tests/test_ir_join_null_extensions.py::test_outer_current_binary_rejects_foreign_side_condition_and_allocation_roots
#[test]
fn test_outer_current_binary_rejects_foreign_side_condition_and_allocation_roots() {
    let source = sm::source(Some("lhs.id == r.id"), "full");
    let mut ast = Ast::new();
    let (_l, local) = sm::completed_in(&mut ast, "null_ext_outer_local", &source, &[]);
    let (_f, foreign) = sm::completed_in(&mut ast, "null_ext_outer_foreign", &source, &[]);
    let left = &local.effective_outputs.current_regions[0].joins[0];
    let other = &foreign.effective_outputs.current_regions[0].joins[0];
    let pattern = "exact|authority|root|scope|input";
    let forge = |change: &dyn Fn(&mut Fields)| {
        let mut fields = Fields {
            condition: left.condition.clone(),
            left_input: left.left_input.clone(),
            right_input: left.right_input.clone(),
            left_fields: left.left_fields.clone(),
            starting_allocation: left.starting_allocation.clone(),
        };
        change(&mut fields);
        py_panic(|| {
            ProjectCurrentBinaryJoin::new(
                &ast,
                fields.condition,
                fields.left_input,
                fields.right_input,
                fields.left_fields,
                fields.starting_allocation,
                left.prefix.clone(),
                left.input_scope.clone(),
            )
        })
    };
    assert_py_err!(
        forge(&|f| f.condition = other.condition.clone()),
        ValueError,
        pattern
    );
    assert_py_err!(
        forge(&|f| f.left_input = other.left_input.clone()),
        ValueError,
        pattern
    );
    assert_py_err!(
        forge(&|f| f.right_input = other.right_input.clone()),
        ValueError,
        pattern
    );
    assert_py_err!(
        forge(&|f| f.left_fields = other.left_fields.clone()),
        ValueError,
        pattern
    );
    // Keep the binding, ordinal and evidence but replace the field occurrence.
    assert_py_err!(
        forge(&|f| {
            let ProjectCurrentSourceField::ProjectIROutputFieldOccurrence(field) =
                &mut f.left_fields[0].1
            else {
                panic!("an existing source field")
            };
            *field = Arc::new((**field).clone());
        }),
        ValueError,
        "binding/input authority"
    );
    assert_py_err!(
        forge(&|f| f.starting_allocation = other.starting_allocation.clone()),
        ValueError,
        pattern
    );
    assert_py_err!(
        forge(&|f| f.left_input = left.right_input.clone()),
        ValueError,
        pattern
    );
}

/// The init fields of a current binary JOIN that the outer-JOIN forges replace.
struct Fields {
    condition: Arc<pietto_project_core::_project::project_join_conditions::ProjectJoinCondition>,
    left_input: Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    right_input: Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    left_fields: Vec<pietto_project_core::_project::project_current_joins::ProjectCurrentFieldInput>,
    starting_allocation: Arc<pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState>,
}

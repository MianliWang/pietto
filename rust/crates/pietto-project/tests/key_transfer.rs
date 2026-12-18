//! Ports of `tests/test_semantic_key_transfer.py`'s positive tests (l5tsem3): the
//! relational property stage over one project (row keys, value FDs, the IR plan, its
//! evaluation context, grain origins and verification), its outputs' keys, FDs and
//! grain, and `compare_project_ir_grain`, as the Python tests built them. The forged
//! stage and witness tests stay with the forge-port lanes.

use crate::common;

use std::sync::Arc;

use common::Project;
use pietto_project_core::_project::project_grain::{
    ProjectGrainBasisState, build_project_grain_origins,
};
use pietto_project_core::_project::project_ir::ProjectIRSnapshotScope;
use pietto_project_core::_project::project_ir_composition::build_project_ir_project_plan;
use pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState;
use pietto_project_core::_project::project_ir_evaluation_context::build_project_ir_evaluation_context_stage;
use pietto_project_core::_project::project_ir_relational_properties::{
    ProjectIRGrainComparisonStatus, ProjectIRGrainDirectionStatus,
    ProjectIROutputDeterminationStatus, ProjectIROutputRelationalProperties,
    ProjectIROutputValueClassSet, ProjectIRRelationalPropertyStage,
    build_project_ir_relational_property_stage, compare_project_ir_grain,
    strictly_determines_output,
};
use pietto_project_core::_project::project_ir_verification::{
    build_project_ir_analysis_bundle, verify_project_ir_stage,
};
use pietto_project_core::_project::project_row_keys::{
    ProjectRowUniquenessStrength, build_project_row_keys,
};
use pietto_project_core::_project::project_value_fds::build_project_value_fds;

const SOURCE: &str = "shape Row:
    id: Int
    category: Text | None
    amount: Int | None
    id_key = unique(id)
source rows: Row = postgres.table(\"rows\")
shape Loose:
    value: Int | None
source unkeyed: Loose = postgres.table(\"loose\")
shape Pair:
    a: Int
    b: Int
    pair_key = unique(a, b)
source pairs: Pair = postgres.table(\"pairs\")
query aliases:
    from rows
    select:
        id_a = id
        id_b = id
        computed = id + 1
        category_alias = category
query pair_aliases:
    from pairs
    select:
        a_one = a
        a_two = a
        b_one = b
        b_two = b
query filtered:
    from rows
    where id > 0
    select:
        id
        category
        amount
    order by:
        id
    limit 1
query grouped:
    from rows
    group by:
        category
    select:
        category
        total = sum(amount)
query grouped_by_id:
    from rows
    group by:
        id
    select:
        id
        total = sum(amount)
query grouped_other:
    from rows
    group by:
        category
    select:
        category
        total = sum(amount)
query global_total:
    from rows
    select:
        total = sum(amount)
";

/// `_stage`: the relational property stage of SOURCE's project under `<tmp>/<name>`.
fn stage(name: &str) -> (Project, Arc<ProjectIRRelationalPropertyStage>) {
    let project = Project::new(name, 2, &[("main.pietto", SOURCE)]);
    let keys = build_project_row_keys(&project.ast, &project.result).expect("bind row keys");
    let fds = build_project_value_fds(&keys).expect("derive functional dependencies");
    let facts = project.result.module_semantic_facts.clone().expect("facts");
    let attribution = project
        .result
        .module_attribution_facts
        .clone()
        .expect("attribution");
    let allocation = ProjectIRAllocationState::new(Arc::new(ProjectIRSnapshotScope {}), 0, 0, 0, 0);
    let plan = build_project_ir_project_plan(&project.ast, &facts, &attribution, &allocation);
    let evaluation = build_project_ir_evaluation_context_stage(&plan);
    let origins = build_project_grain_origins(&fds, &evaluation);
    let verification = verify_project_ir_stage(&project.ast, &evaluation);
    let stage = build_project_ir_relational_property_stage(&project.ast, &origins, &verification);
    (project, stage)
}

/// `_outputs`: the stage's outputs of one declared relation, in stage order.
fn outputs(
    stage: &ProjectIRRelationalPropertyStage,
    name: &str,
) -> Vec<Arc<ProjectIROutputRelationalProperties>> {
    stage
        .outputs
        .iter()
        .filter(|item| item.output.relation().identity.identity.declared_name == name)
        .cloned()
        .collect()
}

fn last(
    stage: &ProjectIRRelationalPropertyStage,
    name: &str,
) -> Arc<ProjectIROutputRelationalProperties> {
    outputs(stage, name).pop().expect("an output")
}

/// tests/test_semantic_key_transfer.py::test_stage_covers_verified_topological_outputs
#[test]
fn stage_covers_verified_topological_outputs() {
    let (_project, stage) = stage("key-transfer-topology");
    assert!(Arc::ptr_eq(&stage.origins.evaluation, &stage.stage()));
    assert!(Arc::ptr_eq(&stage.stage(), &stage.verification.stage));
    // The analysis bundle stays an independent oracle for the fresh Kahn order.
    let oracle = build_project_ir_analysis_bundle(&stage.verification)
        .topological_order
        .clone();
    let producers: Vec<_> = stage
        .outputs
        .iter()
        .map(|item| item.output.occurrence().producer.clone())
        .collect();
    assert_eq!(producers.len(), oracle.len());
    assert!(
        producers
            .iter()
            .zip(&oracle)
            .all(|(item, node)| Arc::ptr_eq(item, node))
    );
}

/// tests/test_semantic_key_transfer.py::test_source_and_unary_outputs_transfer_keys_fds_and_grain
#[test]
fn source_and_unary_outputs_transfer_keys_fds_and_grain() {
    let (_project, stage) = stage("key-transfer-unary");
    let rows = outputs(&stage, "rows");
    assert!(rows.len() == 1 && !rows[0].keys.is_empty() && !rows[0].fds.is_empty());
    let filtered = outputs(&stage, "filtered");
    let limited = filtered.last().expect("filtered outputs");
    assert!(!limited.keys.is_empty());
    assert!(matches!(
        limited.grain.state,
        ProjectGrainBasisState::Factorized
    ));
    assert!(limited.grain.active == rows[0].grain.active);
    let before = &filtered[..filtered.len() - 1];
    assert!(
        !before
            .iter()
            .any(|item| item.keys.iter().any(|key| key.determinants.is_empty()))
    );
    // `limit 1` keeps at most one row: the empty column set is a key beside the input's
    // keys, which it hides not, and it determines every value class.
    assert!(limited.keys.last().expect("a key").determinants.is_empty());
    assert_eq!(
        limited.keys.len(),
        filtered[filtered.len() - 2].keys.len() + 1
    );
    let proof = strictly_determines_output(
        &limited.fd_index,
        &ProjectIROutputValueClassSet::new(&limited.fd_index, Vec::new()),
        &ProjectIROutputValueClassSet::new(&limited.fd_index, limited.value_classes.clone()),
    );
    assert!(matches!(
        proof.status,
        ProjectIROutputDeterminationStatus::Proven
    ));
    let unkeyed = &outputs(&stage, "unkeyed")[0];
    assert!(unkeyed.keys.is_empty() && !unkeyed.grain.active.is_empty());
}

/// tests/test_semantic_key_transfer.py::test_group_and_global_replace_active_grain_without_empty_keys
#[test]
fn group_and_global_replace_active_grain_without_empty_keys() {
    use ProjectIRGrainComparisonStatus as Status;
    use ProjectIRGrainDirectionStatus as Direction;
    let (_project, stage) = stage("key-transfer-group");
    let group_output = last(&stage, "grouped");
    assert!(matches!(
        group_output.keys[0].strength,
        ProjectRowUniquenessStrength::Strict
    ));
    assert!(!group_output.grain.dependencies.is_empty());
    assert_eq!(group_output.grain.active.len(), 1);
    let source_grain = outputs(&stage, "rows")[0].grain.clone();
    let comparison = compare_project_ir_grain(&source_grain, &group_output.grain);
    assert!(matches!(comparison.status, Status::LeftFiner));
    assert!(matches!(comparison.left_to_right.status, Direction::Proven));
    assert!(matches!(
        comparison.right_to_left.status,
        Direction::NotProven
    ));
    let reverse = compare_project_ir_grain(&group_output.grain, &source_grain);
    assert!(matches!(reverse.status, Status::RightFiner));
    let strict_group = last(&stage, "grouped_by_id");
    assert!(matches!(
        compare_project_ir_grain(&source_grain, &strict_group.grain).status,
        Status::Equal
    ));
    let independent =
        compare_project_ir_grain(&group_output.grain, &last(&stage, "grouped_other").grain);
    assert!(matches!(independent.status, Status::Incomparable));
    assert!(matches!(
        independent.left_to_right.status,
        Direction::NotProven
    ));
    assert!(matches!(
        independent.right_to_left.status,
        Direction::NotProven
    ));
    assert!(independent.left_to_right.witness.is_empty());
    assert!(independent.right_to_left.witness.is_empty());
    let global_output = last(&stage, "global_total");
    assert!(matches!(
        global_output.grain.state,
        ProjectGrainBasisState::Global
    ));
    assert!(global_output.grain.active.is_empty());
    assert!(global_output.keys.is_empty() && global_output.fds.is_empty());
    let factorized_global = compare_project_ir_grain(&group_output.grain, &global_output.grain);
    assert!(matches!(factorized_global.status, Status::LeftFiner));
    assert!(factorized_global.left_to_right.witness.is_empty());
    let global_comparison = compare_project_ir_grain(&global_output.grain, &global_output.grain);
    assert!(matches!(global_comparison.status, Status::Equal));
    assert!(global_comparison.left_to_right.witness.is_empty());
}

/// tests/test_semantic_key_transfer.py::test_comparison_vocabulary_and_public_boundaries_are_unchanged
/// (the comparison of a grain with itself; the Python enum order, `__all__` and the
/// dataclass field lists retire with the Python modules)
#[test]
fn comparison_of_a_grain_with_itself_is_equal_over_one_domain() {
    let (_project, stage) = stage("key-transfer-vocabulary");
    let grain = &stage.outputs[0].grain;
    let same = compare_project_ir_grain(grain, grain);
    assert!(matches!(same.status, ProjectIRGrainComparisonStatus::Equal));
    assert!(matches!(
        same.left_to_right.status,
        ProjectIRGrainDirectionStatus::Proven
    ));
    assert!(matches!(
        same.right_to_left.status,
        ProjectIRGrainDirectionStatus::Proven
    ));
    assert!(Arc::ptr_eq(
        &same.left_to_right.seed.domain,
        &same.right_to_left.seed.domain
    ));
}

/// tests/test_semantic_key_transfer.py::test_alias_classes_are_complete_factorized_and_computed_values_are_distinct
#[test]
fn alias_classes_are_complete_factorized_and_computed_values_are_distinct() {
    let (_project, stage) = stage("key-transfer-aliases");
    let aliases = last(&stage, "aliases");
    let key = &aliases.keys[0];
    assert_eq!(key.determinants.len(), 1);
    let positions: Vec<i64> = key.determinants[0]
        .members
        .iter()
        .map(|member| member.field_position)
        .collect();
    assert_eq!(positions, [0, 1]);
    assert!(
        aliases
            .value_classes
            .iter()
            .filter(|class| class
                .members
                .iter()
                .any(|member| member.field_position == 2))
            .all(|class| !Arc::ptr_eq(class, &key.determinants[0]))
    );
    let pair = last(&stage, "pair_aliases");
    assert_eq!(pair.keys.len(), 1);
    let sizes: Vec<usize> = pair.keys[0]
        .determinants
        .iter()
        .map(|class| class.members.len())
        .collect();
    assert_eq!(sizes, [2, 2]);
}

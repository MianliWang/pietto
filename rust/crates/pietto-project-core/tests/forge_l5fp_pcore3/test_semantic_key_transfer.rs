//! `tests/test_semantic_key_transfer.py`: the forged rows of the relational property stage (its
//! VERIFIED-root admission, the grain comparison witness, and the output FD index, merge and
//! JOIN image). The positive rows are l5tsem3's (`pietto-project/tests/key_transfer.rs`).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_project_core::_project::model::ProjectSemanticResult;
use pietto_project_core::_project::project_grain::{
    ProjectGrainDependencyFact, ProjectGrainOriginSet, build_project_grain_origins,
};
use pietto_project_core::_project::project_ir::{
    ProjectIRSnapshotScope, ProjectIRStructuralUseOccurrence,
};
use pietto_project_core::_project::project_ir_composition::build_project_ir_project_plan;
use pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState;
use pietto_project_core::_project::project_ir_evaluation_context::{
    ProjectIREvaluationContextStage, build_project_ir_evaluation_context_stage,
};
use pietto_project_core::_project::project_ir_joins::{_image_fd, _universe_positions};
use pietto_project_core::_project::project_ir_properties::{
    ProjectIRCurrentOutput, ProjectIRCurrentRowShape,
};
use pietto_project_core::_project::project_ir_relational_properties::{
    _compile_output_fd_index, _key_fds, ProjectIRFactProvenance, ProjectIRGrainDirectionStatus,
    ProjectIROutputCandidateKey, ProjectIROutputDeterminationStatus,
    ProjectIROutputRelationalProperties, ProjectIROutputValueClass, ProjectIROutputValueClassSet,
    ProjectIROutputValueFD, ProjectIRRelationalPropertyStage, ProjectIRSupport,
    build_project_ir_relational_property_stage, compare_project_ir_grain, strict_output_fd_closure,
    strictly_determines_output,
};
use pietto_project_core::_project::project_ir_verification::{
    _derive_equivalence_assessments, ProjectIRVerificationIssue, ProjectIRVerificationIssueKind,
    ProjectIRVerificationResult, ProjectIRVerificationStatus, build_project_ir_analysis_bundle,
    verify_project_ir_stage,
};
use pietto_project_core::_project::project_row_keys::{
    ProjectRowUniquenessStrength as Strength, build_project_row_keys,
};
use pietto_project_core::_project::project_value_fds::{Mask, build_project_value_fds};
use pietto_project_core::py::Witness;

use crate::forge::{Project, Stages, drop_last, py_panic, reversed};

const SOURCE: &str = "shape Row:\n    id: Int\n    category: Text | None\n    amount: Int | None\n    id_key = unique(id)\n\
source rows: Row = postgres.table(\"rows\")\n\
shape Loose:\n    value: Int | None\n\
source unkeyed: Loose = postgres.table(\"loose\")\n\
shape Pair:\n    a: Int\n    b: Int\n    pair_key = unique(a, b)\n\
source pairs: Pair = postgres.table(\"pairs\")\n\
query aliases:\n    from rows\n    select:\n        id_a = id\n        id_b = id\n        computed = id + 1\n        category_alias = category\n\
query pair_aliases:\n    from pairs\n    select:\n        a_one = a\n        a_two = a\n        b_one = b\n        b_two = b\n\
query filtered:\n    from rows\n    where id > 0\n    select:\n        id\n        category\n        amount\n    order by:\n        id\n    limit 1\n\
query grouped:\n    from rows\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\n\
query grouped_by_id:\n    from rows\n    group by:\n        id\n    select:\n        id\n        total = sum(amount)\n\
query grouped_other:\n    from rows\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\n\
query global_total:\n    from rows\n    select:\n        total = sum(amount)\n";

type Class = Arc<ProjectIROutputValueClass>;

/// `assert_eq!` for carriers without `Debug`.
macro_rules! same {
    ($left:expr, $right:expr $(,)?) => {
        assert!($left == $right)
    };
}

/// `_roots(root, source)`: the grain origins and the verification of one project.
struct Roots {
    stages: Stages,
    _semantic: Arc<ProjectSemanticResult>,
    origins: Arc<ProjectGrainOriginSet>,
    verified: Arc<ProjectIRVerificationResult>,
}

fn roots(name: &str, source: &str) -> Roots {
    let (stages, semantic) = Project::new(name, &[("main.pietto", source)]).semantic();
    let keys = build_project_row_keys(&stages.ast, &semantic).expect("bind row keys");
    let fds = build_project_value_fds(&keys).expect("derive functional dependencies");
    let plan = build_project_ir_project_plan(
        &stages.ast,
        semantic.module_semantic_facts.as_ref().expect("facts"),
        semantic
            .module_attribution_facts
            .as_ref()
            .expect("attribution"),
        &ProjectIRAllocationState::new(ProjectIRSnapshotScope::new(), 0, 0, 0, 0),
    );
    let evaluation = build_project_ir_evaluation_context_stage(&plan);
    let origins = build_project_grain_origins(&fds, &evaluation);
    let verified = verify_project_ir_stage(&stages.ast, &evaluation);
    Roots {
        stages,
        _semantic: semantic,
        origins,
        verified,
    }
}

impl Roots {
    fn build(
        &self,
        origins: &Arc<ProjectGrainOriginSet>,
        verified: &Arc<ProjectIRVerificationResult>,
    ) -> Result<Arc<ProjectIRRelationalPropertyStage>, pyvalue::PyError> {
        py_panic(|| build_project_ir_relational_property_stage(&self.stages.ast, origins, verified))
    }

    /// `_stage(root, source)`.
    fn stage(&self) -> Arc<ProjectIRRelationalPropertyStage> {
        self.build(&self.origins, &self.verified).expect("a stage")
    }
}

/// `_outputs(stage, name)`.
fn outputs(
    stage: &ProjectIRRelationalPropertyStage,
    name: &str,
) -> Vec<Arc<ProjectIROutputRelationalProperties>> {
    (stage.outputs.iter())
        .filter(|item| item.output.relation().identity.identity.declared_name == name)
        .cloned()
        .collect()
}

/// A Python `object()` support: a fresh record compared by identity.
fn opaque() -> ProjectIRSupport {
    ProjectIRSupport::Opaque(Witness::of(&Arc::new(0u8)))
}

/// Python `is` over supports.
fn same_support(left: &ProjectIRSupport, right: &ProjectIRSupport) -> bool {
    match (left, right) {
        (
            ProjectIRSupport::Opaque(Witness::Record(a)),
            ProjectIRSupport::Opaque(Witness::Record(b)),
        ) => std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b)),
        (ProjectIRSupport::Key(a), ProjectIRSupport::Key(b)) => Arc::ptr_eq(a, b),
        (ProjectIRSupport::Fd(a), ProjectIRSupport::Fd(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `ProjectIROutputValueFD(...)`: the constructor runs `__post_init__`.
fn fd(
    output: &ProjectIROutputRelationalProperties,
    determinants: &[&Class],
    dependents: &[&Class],
    strength: Strength,
    supports: Vec<ProjectIRSupport>,
) -> Arc<ProjectIROutputValueFD> {
    let value = ProjectIROutputValueFD {
        relied: Default::default(),
        output: output.output.clone(),
        determinants: determinants.iter().map(|item| (*item).clone()).collect(),
        dependents: dependents.iter().map(|item| (*item).clone()).collect(),
        strength,
        supports,
        provenance: ProjectIRFactProvenance::Unknown,
    };
    value.__post_init__();
    Arc::new(value)
}

fn classes3(output: &ProjectIROutputRelationalProperties) -> (Class, Class, Class) {
    let [a, b, c] = &output.value_classes[..] else {
        panic!("three value classes")
    };
    (a.clone(), b.clone(), c.clone())
}

/// A VERIFIED result over `stage` through the public result constructor.
fn forged_verified(
    stage: Arc<ProjectIREvaluationContextStage>,
) -> Arc<ProjectIRVerificationResult> {
    let value = ProjectIRVerificationResult {
        stage,
        status: ProjectIRVerificationStatus::Verified,
        issues: Vec::new(),
    };
    value.__post_init__();
    Arc::new(value)
}

/// tests/test_semantic_key_transfer.py::test_stage_admits_only_exact_verified_roots_and_fresh_topology
///
/// The analysis bundle and the `SimpleNamespace` carrier as `verification`, and the stand-in
/// `stage` (`requires the exact checked stage`): type-enforced
/// (`verification: Arc<ProjectIRVerificationResult>`, `stage: Arc<ProjectIREvaluationContextStage>`).
#[test]
fn test_stage_admits_only_exact_verified_roots_and_fresh_topology() {
    let main = roots("keytransfer_admit", SOURCE);
    let stage = main.stage();
    let invalid = ProjectIRVerificationResult {
        stage: main.verified.stage.clone(),
        status: ProjectIRVerificationStatus::Invalid,
        issues: vec![Arc::new(ProjectIRVerificationIssue {
            kind: ProjectIRVerificationIssueKind::ActualUseCycle,
            coordinate: None,
        })],
    };
    invalid.__post_init__();
    let invalid = Arc::new(invalid);
    assert_py_err!(
        main.build(&main.origins, &invalid),
        ValueError,
        r"^Only a VERIFIED exact stage"
    );
    assert_py_err!(
        replace!(&*stage; verification = invalid.clone()),
        ValueError,
        r"^Only a VERIFIED exact stage"
    );
    assert_py_err!(
        replace!(&*main.verified; issues = invalid.issues.clone()),
        ValueError,
        "status and issue collection disagree"
    );
    let mut duplicated = stage.outputs.clone();
    duplicated.push(stage.outputs.last().expect("an output").clone());
    for forged in [
        reversed(&stage.outputs),
        drop_last(&stage.outputs),
        duplicated,
    ] {
        assert_py_err!(
            replace!(&*stage; outputs = forged),
            ValueError,
            "cover topological row outputs once"
        );
    }
    let other = roots("keytransfer_admit_other", SOURCE);
    for (left, right) in [
        (&other.origins, &main.verified),
        (&main.origins, &other.verified),
    ] {
        assert_py_err!(
            main.build(left, right),
            ValueError,
            "construction requires exact shared"
        );
    }
    assert_py_err!(
        replace!(&*stage; origins = other.origins.clone()),
        ValueError,
        "requires exact shared snapshot roots"
    );
    assert_py_err!(
        replace!(&*stage; verification = other.verified.clone()),
        ValueError,
        "requires exact shared snapshot roots"
    );
    let reverified = verify_project_ir_stage(&main.stages.ast, &stage.stage());
    let rebuilt = replace!(&*stage; verification = reverified.clone()).expect("a stage");
    assert!(!Arc::ptr_eq(&reverified, &stage.verification));
    assert!(Arc::ptr_eq(&rebuilt.verification, &reverified));
    assert!(
        Arc::ptr_eq(&rebuilt.stage(), &stage.stage())
            && Arc::ptr_eq(&rebuilt.origins, &stage.origins)
    );
    assert!(
        rebuilt
            .outputs
            .iter()
            .zip(&stage.outputs)
            .all(|(item, old)| Arc::ptr_eq(item, old))
    );
}

/// tests/test_semantic_key_transfer.py::test_stage_fails_closed_without_a_fresh_kahn_order
///
/// Inject (stub `_fresh_topological_order -> None`), Q2 (a) without a seam: the real function
/// returns `None` for a real use cycle, so a forged VERIFIED result over a stage whose first
/// cross-relation use reads its consumer's own root output reaches the same shared admission.
#[test]
fn test_stage_fails_closed_without_a_fresh_kahn_order() {
    let main = roots("keytransfer_kahn", SOURCE);
    let stage = main.stage();
    let evaluation = &main.verified.stage;
    let plan = &evaluation.project_plan;
    let edge = &plan.cross_relation_edges[0];
    let mut r#use = (*edge.r#use).clone();
    r#use.output = edge.consumer.root_relation_output.occurrence.clone();
    let r#use = Arc::new(r#use);
    let mut structural = (*plan.structural_stage).clone();
    for item in &mut structural.uses {
        if matches!(item, ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(old)
            if Arc::ptr_eq(old, &edge.r#use))
        {
            *item = ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(r#use.clone());
        }
    }
    let mut cyclic_plan = (**plan).clone();
    cyclic_plan.structural_stage = Arc::new(structural);
    let mut cyclic = (**evaluation).clone();
    cyclic.project_plan = Arc::new(cyclic_plan);
    let forged = forged_verified(Arc::new(cyclic));
    for attempt in [
        main.build(&main.origins, &forged).map(|_| ()),
        replace!(&*stage; verification = forged.clone()).map(|_| ()),
        py_panic(|| build_project_ir_analysis_bundle(&forged)).map(|_| ()),
    ] {
        assert_py_err!(attempt, ValueError, r"^Verified ordinary Project IR must");
    }
}

/// tests/test_semantic_key_transfer.py::test_stage_rejects_a_forged_verified_root_without_a_final_row_shape
#[test]
fn test_stage_rejects_a_forged_verified_root_without_a_final_row_shape() {
    let main = roots("keytransfer_root", SOURCE);
    let stage = main.stage();
    let plan = &main.verified.stage.project_plan;
    let (fragment, intermediate) = (plan.concrete_fragments().into_iter())
        .find_map(|fragment| {
            let found = (fragment.property_stage.outputs.iter()).find_map(|output| match output {
                ProjectIRCurrentOutput::ProjectIRRelationRowOutput(row)
                    if matches!(
                        row.row_shape,
                        ProjectIRCurrentRowShape::ProjectIRStageRowShape(_)
                    ) =>
                {
                    Some(row.clone())
                }
                _ => None,
            });
            found.map(|row| (fragment.clone(), row))
        })
        .expect("an intermediate stage row");
    let mut forged_plan = (**plan).clone();
    for item in &mut forged_plan.fragments {
        if let pietto_project_core::_project::project_ir_construction::ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(concrete) = item
            && Arc::ptr_eq(concrete, &fragment)
        {
            let mut replacement = (**concrete).clone();
            replacement.root_relation_output = intermediate.clone();
            *concrete = Arc::new(replacement);
        }
    }
    let mut forged_stage = (*main.verified.stage).clone();
    forged_stage.project_plan = Arc::new(forged_plan);
    let forged_stage = Arc::new(forged_stage);
    assert!(!verify_project_ir_stage(&main.stages.ast, &forged_stage).verified());
    let forged = forged_verified(forged_stage.clone());
    for attempt in [
        py_panic(|| _derive_equivalence_assessments(&forged_stage)).map(|_| ()),
        py_panic(|| build_project_ir_analysis_bundle(&forged)).map(|_| ()),
        main.build(&main.origins, &forged).map(|_| ()),
        replace!(&*stage; verification = forged.clone()).map(|_| ()),
    ] {
        assert_py_err!(attempt, ValueError, r"^Concrete root requires a final");
    }
}

/// tests/test_semantic_key_transfer.py::test_comparison_witness_is_indexed_replayable_and_normative_ordered
#[test]
fn test_comparison_witness_is_indexed_replayable_and_normative_ordered() {
    let stage = roots("keytransfer_witness", SOURCE).stage();
    let source = outputs(&stage, "rows")[0].grain.clone();
    let grouped = outputs(&stage, "grouped")
        .last()
        .expect("grouped")
        .grain
        .clone();
    let other = outputs(&stage, "grouped_other")
        .last()
        .expect("other")
        .grain
        .clone();
    let (a, b, c) = (
        source.active[0].clone(),
        grouped.active[0].clone(),
        other.active[0].clone(),
    );
    let all_factors = [
        source.factors.clone(),
        grouped.factors[grouped.factors.len() - 1..].to_vec(),
        other.factors[other.factors.len() - 1..].to_vec(),
    ]
    .concat();
    let dependency = |determinants: Vec<_>, dependents: Vec<_>| {
        let fact = ProjectGrainDependencyFact {
            relied: Default::default(),
            determinants,
            dependents,
        };
        fact.__post_init__();
        Arc::new(fact)
    };
    let first = dependency(vec![b.clone()], vec![c.clone()]);
    let second = dependency(vec![a.clone()], vec![c.clone()]);
    let left = Arc::new(
        replace!(&*source; factors = all_factors.clone(), active = vec![a.clone(), b.clone()],
            dependencies = vec![first.clone(), second.clone()])
        .expect("a grain"),
    );
    let right = Arc::new(
        replace!(&*other; factors = all_factors.clone(), active = vec![c.clone()], dependencies = Vec::new())
            .expect("a grain"),
    );
    let facts = |direction: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRGrainDirectionalDetermination| {
        direction.witness.iter().map(|step| step.fact.clone()).collect::<Vec<_>>()
    };
    let same_facts = |actual: Vec<Arc<ProjectGrainDependencyFact>>,
                      expected: &[&Arc<ProjectGrainDependencyFact>]| {
        actual.len() == expected.len()
            && actual.iter().zip(expected).all(|(x, y)| Arc::ptr_eq(x, y))
    };
    let comparison = compare_project_ir_grain(&left, &right);
    let direction = comparison.left_to_right.clone();
    assert_eq!(direction.status, ProjectIRGrainDirectionStatus::Proven);
    assert!(same_facts(facts(&direction), &[&first]));
    same!(direction.closure.factors, [a.clone(), b.clone(), c.clone()]);
    let reversed_seed = compare_project_ir_grain(
        &Arc::new(replace!(&*left; active = vec![b.clone(), a.clone()]).expect("a grain")),
        &right,
    )
    .left_to_right
    .clone();
    assert!(same_facts(facts(&reversed_seed), &[&first]));
    assert_py_err!(
        replace!(&*direction; witness = Vec::new()),
        ValueError,
        "replay the indexed fixed point"
    );
    let mut step = (*direction.witness[0]).clone();
    step.derived = vec![b.clone()];
    assert_py_err!(
        replace!(&*direction; witness = vec![Arc::new(step)]),
        ValueError,
        "replay the indexed fixed point"
    );

    let chain_first = dependency(vec![a.clone()], vec![b.clone()]);
    let chain_second = dependency(vec![b.clone()], vec![c.clone()]);
    let chain = compare_project_ir_grain(
        &Arc::new(
            replace!(&*left; active = vec![a.clone()],
                dependencies = vec![chain_first.clone(), chain_second.clone()])
            .expect("a grain"),
        ),
        &right,
    )
    .left_to_right
    .clone();
    assert!(same_facts(facts(&chain), &[&chain_first, &chain_second]));
    assert_py_err!(
        replace!(&*chain; witness = reversed(&chain.witness)),
        ValueError,
        "replay the indexed fixed point"
    );

    let foreign = compare_project_ir_grain(&source, &grouped)
        .left_to_right
        .clone();
    assert_py_err!(
        replace!(&*direction; seed = foreign.seed.clone()),
        ValueError,
        "one exact comparison domain"
    );

    let composite = dependency(vec![a.clone(), b.clone()], vec![c.clone()]);
    let status = |active: Vec<_>, dependencies: Vec<_>| {
        let left = replace!(&*left; active = active, dependencies = dependencies).expect("a grain");
        compare_project_ir_grain(&Arc::new(left), &right)
            .left_to_right
            .status
    };
    assert_eq!(
        status(vec![a.clone(), b.clone()], vec![composite.clone()]),
        ProjectIRGrainDirectionStatus::Proven
    );
    assert_eq!(
        status(vec![a.clone()], vec![composite]),
        ProjectIRGrainDirectionStatus::NotProven
    );
    let cycle = dependency(vec![c.clone()], vec![a.clone()]);
    assert_eq!(
        status(vec![a.clone()], vec![second, cycle]),
        ProjectIRGrainDirectionStatus::Proven
    );
}

/// tests/test_semantic_key_transfer.py::test_output_fd_index_strict_closure_lax_boundary_and_witness_order
#[test]
fn test_output_fd_index_strict_closure_lax_boundary_and_witness_order() {
    let stage = roots("keytransfer_index", SOURCE).stage();
    let output = outputs(&stage, "filtered").pop().expect("filtered");
    let (a, b, c) = classes3(&output);
    let strict_ab = fd(&output, &[&a], &[&b], Strength::Strict, vec![opaque()]);
    let strict_bc = fd(&output, &[&b], &[&c], Strength::Strict, vec![opaque()]);
    let lax_ac = fd(&output, &[&a], &[&c], Strength::Lax, vec![opaque()]);
    let index = _compile_output_fd_index(
        &output.output,
        &output.value_classes,
        &[strict_ab.clone(), strict_bc.clone(), lax_ac.clone()],
    );
    let seed = ProjectIROutputValueClassSet::new(&index, vec![a.clone()]);
    let requested = ProjectIROutputValueClassSet::new(&index, vec![c.clone()]);
    let result = strictly_determines_output(&index, &seed, &requested);
    assert_eq!(result.status, ProjectIROutputDeterminationStatus::Proven);
    let witness: Vec<_> = result
        .closure
        .witness
        .iter()
        .map(|step| step.fact.clone())
        .collect();
    assert!(
        witness.len() == 2
            && Arc::ptr_eq(&witness[0], &strict_ab)
            && Arc::ptr_eq(&witness[1], &strict_bc)
    );
    assert!(Arc::ptr_eq(&index.lax_rules[0].fact, &lax_ac));
    assert_py_err!(
        py_panic(|| strict_output_fd_closure(&output.fd_index, &seed)),
        ValueError,
        "exact output-local universe"
    );
    let strict_ab_c = Arc::new(
        replace!(&*strict_ab; determinants = vec![a.clone(), b.clone()], dependents = vec![c.clone()])
            .expect("an FD"),
    );
    // Determinants (c, c) add bit 2 twice, so `lhs_mask` carries to bit 3 = len(universe).
    let strict_cc_a = Arc::new(
        replace!(&*strict_ab; determinants = vec![c.clone(), c.clone()], dependents = vec![a.clone()])
            .expect("an FD"),
    );
    let shared = _compile_output_fd_index(
        &output.output,
        &output.value_classes,
        &[strict_ab, lax_ac, strict_bc, strict_ab_c, strict_cc_a],
    );
    assert_eq!(
        shared.strict_rules[3].lhs_mask,
        Mask::bit(output.value_classes.len())
    );
    assert_eq!(shared.incidents, vec![vec![0, 2], vec![1, 2], vec![]]);
    let constant_c = fd(&output, &[], &[&c], Strength::Strict, vec![opaque()]);
    let index = _compile_output_fd_index(
        &output.output,
        &output.value_classes,
        &[shared.strict_rules[3].fact.clone(), constant_c.clone()],
    );
    let closure =
        strict_output_fd_closure(&index, &ProjectIROutputValueClassSet::new(&index, vec![]));
    assert_eq!(closure.classes.mask, Mask::bit(2));
    assert_eq!(closure.witness.len(), 1);
    assert!(Arc::ptr_eq(&closure.witness[0].fact, &constant_c));
}

#[test]
fn key_facts_follow_class_identity_and_chain_only_while_keys_survive() {
    use pietto_project_core::_project::project_ir_relational_properties::{
        _add_key_facts, CHAINED_KEYS,
    };

    let stage = roots("keytransfer_closure", SOURCE).stage();
    let row = &outputs(&stage, "rows")[0];
    let (a, b, c) = classes3(row);
    let from_a = |to: &[&Class]| fd(row, &[&a], to, Strength::Strict, vec![opaque()]);
    let remaining = |classes: &[Class], mut facts: Vec<_>| {
        let inherited = facts.len();
        _add_key_facts(&row.output, classes, &row.keys, &mut facts, true);
        facts[inherited..]
            .iter()
            .flat_map(|fact| fact.dependents.iter().cloned())
            .collect::<Vec<_>>()
    };

    let ordered = [b.clone(), c.clone(), a.clone()];
    assert!(remaining(&ordered, vec![from_a(&[&b, &c])]).is_empty());
    assert!(remaining(&ordered, vec![from_a(&[&c, &b])]).is_empty());
    same!(remaining(&ordered, vec![from_a(&[&c, &c])]), [b.clone()]);
    // A repeated class in the universe keeps its last position in the index.
    let repeated = [b.clone(), c.clone(), b.clone(), a.clone()];
    same!(
        remaining(&repeated, vec![from_a(&[&b])]),
        [b.clone(), c.clone()]
    );

    let classes = &row.value_classes;
    let ab = from_a(&[&b]);
    let bc = fd(row, &[&b], &[&c], Strength::Strict, vec![opaque()]);
    let lax = fd(row, &[&a], &[&c], Strength::Lax, vec![opaque()]);
    let constant = fd(row, &[], &[&c], Strength::Strict, vec![opaque()]);
    same!(
        remaining(classes, vec![ab.clone(), bc.clone(), lax, constant]),
        [c.clone()]
    );

    // The reverse order needs another pass. A small key set retains its own fact.
    let mut chain = vec![bc, ab];
    let direct = _key_fds(&row.output, classes, &row.keys, chain.clone());
    same!(direct[chain.len()].dependents, [b, c]);
    let many = vec![row.keys[0].clone(); CHAINED_KEYS + 1];
    same!(_key_fds(&row.output, classes, &many, chain.clone()), chain);

    // An empty key needs the constant rule before it can follow either link.
    let mut empty = row.keys[0].clone();
    Arc::make_mut(&mut empty).determinants.clear();
    chain.push(fd(row, &[], &[&a], Strength::Strict, vec![opaque()]));
    let many = vec![empty; CHAINED_KEYS + 1];
    same!(_key_fds(&row.output, classes, &many, chain.clone()), chain);
}

/// tests/test_semantic_key_transfer.py::test_output_fd_merge_keeps_first_position_and_support_order
#[test]
fn test_output_fd_merge_keeps_first_position_and_support_order() {
    let stage = roots("keytransfer_merge", SOURCE).stage();
    let output = outputs(&stage, "filtered").pop().expect("filtered");
    let (a, b, c) = classes3(&output);
    let (first, other, second, loose) = (opaque(), opaque(), opaque(), opaque());
    let a_bc = fd(
        &output,
        &[&a],
        &[&b, &c],
        Strength::Strict,
        vec![first.clone()],
    );
    let b_c = Arc::new(
        replace!(&*a_bc; determinants = vec![b.clone()], dependents = vec![c.clone()],
            supports = vec![other])
        .expect("an FD"),
    );
    let lax_a_bc = Arc::new(
        replace!(&*a_bc; strength = Strength::Lax, supports = vec![loose]).expect("an FD"),
    );
    let key = ProjectIROutputCandidateKey {
        relied: Default::default(),
        output: output.output.clone(),
        determinants: vec![a.clone()],
        strength: Strength::Strict,
        supports: vec![opaque()],
        alternative: false,
        provenance: ProjectIRFactProvenance::Unknown,
    };
    key.__post_init__();
    let key = Arc::new(key);
    let merged = _key_fds(
        &output.output,
        &output.value_classes,
        std::slice::from_ref(&key),
        vec![
            a_bc.clone(),
            b_c.clone(),
            Arc::new(replace!(&*a_bc; supports = vec![second.clone()]).expect("an FD")),
            lax_a_bc.clone(),
        ],
    );
    let shape: Vec<_> = (merged.iter())
        .map(|fact| {
            (
                fact.determinants.clone(),
                fact.dependents.clone(),
                fact.strength,
            )
        })
        .collect();
    same!(
        shape,
        vec![
            (
                vec![a.clone()],
                vec![b.clone(), c.clone()],
                Strength::Strict
            ),
            (vec![b.clone()], vec![c.clone()], Strength::Strict),
            (vec![a.clone()], vec![b.clone(), c.clone()], Strength::Lax),
        ]
    );
    let expected = [first, second, ProjectIRSupport::Key(key)];
    assert!(
        merged[0].supports.len() == 3
            && merged[0]
                .supports
                .iter()
                .zip(&expected)
                .all(|(x, y)| same_support(x, y))
    );
    assert!(Arc::ptr_eq(&merged[1], &b_c) && Arc::ptr_eq(&merged[2], &lax_a_bc));
}

/// tests/test_semantic_key_transfer.py::test_join_fd_image_orders_by_universe_and_drops_determined_dependents
#[test]
fn test_join_fd_image_orders_by_universe_and_drops_determined_dependents() {
    let stage = roots("keytransfer_image", SOURCE).stage();
    let output = outputs(&stage, "filtered").pop().expect("filtered");
    let (a, b, c) = classes3(&output);
    let a_bc = fd(&output, &[&a], &[&b, &c], Strength::Strict, vec![opaque()]);
    let ab_c = Arc::new(
        replace!(&*a_bc; determinants = vec![a.clone(), b.clone()], dependents = vec![c.clone()])
            .expect("an FD"),
    );
    let wide_source = format!(
        "shape Wide:\n{}source wide: Wide = postgres.table(\"wide\")\n",
        (0..4)
            .map(|position| format!("    f{position}: Int\n"))
            .collect::<String>()
    );
    let wide_stage = roots("keytransfer_image_wide", &wide_source).stage();
    let wide = outputs(&wide_stage, "wide")[0].clone();
    let [w, x, y, z] = &wide.value_classes[..] else {
        panic!("four value classes")
    };
    let w_xyz = Arc::new(
        replace!(&*a_bc; output = wide.output.clone(), determinants = vec![w.clone()],
            dependents = vec![x.clone(), y.clone(), z.clone()], supports = vec![opaque()])
        .expect("an FD"),
    );
    let witness = opaque();
    let image =
        |fact: &Arc<ProjectIROutputValueFD>, images: &[(&Class, &Class)], universe: &[&Class]| {
            let images: IndexMap<Class, Class> = images
                .iter()
                .map(|(k, v)| ((*k).clone(), (*v).clone()))
                .collect();
            let universe: Vec<Class> = universe.iter().map(|item| (*item).clone()).collect();
            let imaged = _image_fd(
                fact,
                &images,
                &_universe_positions(&universe),
                &fact.output,
                Strength::Lax,
                &witness,
            )?;
            assert_eq!(imaged.strength, Strength::Lax);
            let expected: Vec<_> = fact.supports.iter().chain([&witness]).collect();
            assert!(
                imaged.supports.len() == expected.len()
                    && imaged
                        .supports
                        .iter()
                        .zip(expected)
                        .all(|(x, y)| same_support(x, y))
            );
            Some((imaged.determinants.clone(), imaged.dependents.clone()))
        };
    let cba = [&c, &b, &a];
    let v = |items: &[&Class]| items.iter().map(|item| (*item).clone()).collect::<Vec<_>>();
    same!(
        image(&a_bc, &[(&a, &a), (&b, &b), (&c, &c)], &cba),
        Some((v(&[&a]), v(&[&c, &b])))
    );
    same!(
        image(&ab_c, &[(&a, &a), (&b, &c), (&c, &b)], &cba),
        Some((v(&[&c, &a]), v(&[&b])))
    );
    // Repeated images collapse; a dependent imaged onto a determinant is dropped.
    same!(
        image(&ab_c, &[(&a, &b), (&b, &b), (&c, &a)], &cba),
        Some((v(&[&b]), v(&[&a])))
    );
    same!(
        image(&a_bc, &[(&a, &c), (&b, &a), (&c, &c)], &cba),
        Some((v(&[&c]), v(&[&a])))
    );
    same!(image(&a_bc, &[(&a, &c), (&b, &c), (&c, &c)], &cba), None);
    // Two dependents imaged onto one non-determinant class leave one survivor.
    same!(
        image(&a_bc, &[(&a, &a), (&b, &c), (&c, &c)], &cba),
        Some((v(&[&a]), v(&[&c])))
    );
    // Dependents imaged to (z, x, z), or to (z, w, x) with determinant w, leave x and z in
    // universe order, not in first-image order.
    let order = [x, y, z, w];
    same!(
        image(&w_xyz, &[(w, w), (x, z), (y, x), (z, z)], &order),
        Some((v(&[w]), v(&[x, z])))
    );
    same!(
        image(&w_xyz, &[(w, w), (x, z), (y, w), (z, x)], &order),
        Some((v(&[w]), v(&[x, z])))
    );
}

/// tests/test_semantic_key_transfer.py::test_output_fd_masks_support_more_than_seventy_value_classes
#[test]
fn test_output_fd_masks_support_more_than_seventy_value_classes() {
    let fields: String = (0..72)
        .map(|position| format!("    f{position}: Int\n"))
        .collect();
    let stage = roots(
        "keytransfer_wide",
        &format!("shape Wide:\n{fields}source wide: Wide = postgres.table(\"wide\")\n"),
    )
    .stage();
    let wide = outputs(&stage, "wide")[0].clone();
    assert_eq!(wide.fd_index.universe.len(), 72);
    let all_classes = ProjectIROutputValueClassSet::new(&wide.fd_index, wide.value_classes.clone());
    assert_eq!(all_classes.mask.count(), 72);

    // Source grain factors follow source identity, not width: one field each.
    let sources: String = (0..72)
        .map(|position| {
            format!("source rows_{position}: One = postgres.table(\"rows_{position}\")\n")
        })
        .collect();
    let comparison_stage = roots(
        "keytransfer_wide_cmp",
        &format!("shape One:\n    id: Int\n{sources}"),
    )
    .stage();
    let grains: Vec<_> = (0..72)
        .map(|position| {
            outputs(&comparison_stage, &format!("rows_{position}"))[0]
                .grain
                .clone()
        })
        .collect();
    let factors: Vec<_> = grains.iter().map(|item| item.active[0].clone()).collect();
    let domain_factors: Vec<_> = grains.iter().map(|item| item.factors[0].clone()).collect();
    let dependency = ProjectGrainDependencyFact {
        relied: Default::default(),
        determinants: vec![factors[0].clone()],
        dependents: vec![factors[71].clone()],
    };
    dependency.__post_init__();
    let left =
        replace!(&*grains[0]; factors = domain_factors.clone(), active = vec![factors[0].clone()],
        dependencies = vec![Arc::new(dependency)])
        .expect("a grain");
    let right =
        replace!(&*grains[71]; factors = domain_factors, active = vec![factors[71].clone()],
        dependencies = Vec::new())
        .expect("a grain");
    let comparison = compare_project_ir_grain(&Arc::new(left), &Arc::new(right));
    assert_eq!(comparison.domain.factors.len(), 72);
    assert_eq!(comparison.domain.rules[0].rhs_mask, Mask::bit(71));
    assert_eq!(
        comparison.left_to_right.status,
        ProjectIRGrainDirectionStatus::Proven
    );
}

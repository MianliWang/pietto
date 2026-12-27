//! `tests/test_semantic_grain.py`: grain origins, their bases and the dependency kernel.

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_project_core::_project::project_grain::{
    _compile_grain_dependency_index, ProjectConcreteGrainOrigin, ProjectGrainBasisState,
    ProjectGrainDependencyFact, ProjectGrainFactorSet, ProjectGrainFactorUniverse,
    ProjectGrainOriginSet, ProjectNonConcreteGrainOriginKind, build_project_grain_origins,
    grain_dependency_closure,
};
use pietto_project_core::_project::project_row_keys::build_project_row_keys;
use pietto_project_core::_project::project_value_fds::{Mask, build_project_value_fds};

use super::ir::{build_stage, declared, semantic_project};
use super::sources::GRAIN_SOURCE;

/// `_grain(root, source)`.
fn grain(name: &str, source: &str) -> Arc<ProjectGrainOriginSet> {
    let (stages, semantic) = semantic_project(name, &[("main.pietto", source)]);
    let keys = build_project_row_keys(&stages.ast, &semantic).expect("bind row keys");
    let fds = build_project_value_fds(&keys).expect("derive functional dependencies");
    build_project_grain_origins(&fds, &build_stage(&stages, &semantic))
}

/// `_origin(result, name)`.
fn origin(result: &ProjectGrainOriginSet, name: &str) -> Arc<ProjectConcreteGrainOrigin> {
    let matches: Vec<_> = (result.origins().into_iter())
        .filter(|origin| origin.identity.owner.identity.declared_name == name)
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

/// tests/test_semantic_grain.py::test_dependency_kernel_is_typed_local_finite_and_arbitrary_width
///
/// `type(dependency) is not ProjectValueFDFact` is type-enforced (`ProjectGrainDependencyFact`).
#[test]
fn test_dependency_kernel_is_typed_local_finite_and_arbitrary_width() {
    let sources: String = (0..70)
        .map(|position| {
            format!("source rows_{position}: Row = postgres.table(\"rows_{position}\")\n")
        })
        .collect();
    let result = grain(
        "grain_kernel",
        &format!("shape Row:\n    id: Int\n{sources}"),
    );
    let factors: Vec<_> = (result.source_origins.iter())
        .map(|origin| origin.basis.universe.factors[0].clone())
        .collect();
    let universe = ProjectGrainFactorUniverse::new(factors.clone()).unwrap();
    let dependency = Arc::new(ProjectGrainDependencyFact {
        relied: Default::default(),
        determinants: vec![factors[0].identity.clone()],
        dependents: vec![factors[69].identity.clone()],
    });
    dependency.__post_init__();
    let index =
        _compile_grain_dependency_index(&universe, std::slice::from_ref(&dependency)).unwrap();
    let seed = ProjectGrainFactorSet::new(&universe, vec![factors[0].identity.clone()]).unwrap();
    let closure = grain_dependency_closure(&index, &seed).unwrap();
    assert_eq!(universe.factors.len(), 70);
    assert!(index.rules[0].rhs_mask == Mask::bit(69));
    assert_eq!(closure.mask.count(), 2);
    assert!(closure.factors == [factors[0].identity.clone(), factors[69].identity.clone()]);
    let next = Arc::new(ProjectGrainDependencyFact {
        relied: Default::default(),
        determinants: vec![factors[0].identity.clone(), factors[69].identity.clone()],
        dependents: vec![factors[63].identity.clone()],
    });
    let extended = index.with_facts(&[next]).unwrap();
    assert_eq!(extended.incidents[0], [0, 1]);
    assert_eq!(extended.incidents[69], [1]);
    assert_eq!(
        grain_dependency_closure(&extended, &seed).unwrap().mask,
        Mask::sum([0, 63, 69])
    );
    assert_eq!(index.incidents[0], [0]);
    let subset = ProjectGrainFactorUniverse::new(vec![factors[0].clone()]).unwrap();
    let detached = ProjectGrainFactorSet::new(&subset, vec![factors[0].identity.clone()]).unwrap();
    assert_py_err!(
        grain_dependency_closure(&index, &detached),
        ValueError,
        "exact local universe"
    );
    assert_py_err!(
        ProjectGrainFactorUniverse::new(vec![factors[0].clone(), factors[0].clone()]),
        ValueError,
        "distinct and ordered"
    );
    assert_py_err!(
        _compile_grain_dependency_index(&subset, &[dependency]),
        ValueError,
        "outside the exact local universe"
    );
    assert_py_err!(
        ProjectGrainFactorSet::new(
            &universe,
            vec![factors[1].identity.clone(), factors[0].identity.clone()]
        ),
        ValueError,
        "exact universe order"
    );
    assert!(index.matches_facts());
    let mut stale = (*seed).clone();
    stale.mask = Mask::bit(69);
    assert!(!stale.matches_mask());
    assert_py_err!(
        grain_dependency_closure(&index, &Arc::new(stale)),
        ValueError,
        "complete local dependency index"
    );
    let mut incomplete = (*index).clone();
    incomplete.incidents[0].clear();
    assert!(!incomplete.matches_facts());
    incomplete.incidents[0].push(10);
    assert_py_err!(
        grain_dependency_closure(&Arc::new(incomplete), &seed),
        ValueError,
        "complete local dependency index"
    );
}

/// tests/test_semantic_grain.py::test_non_concrete_origins_are_isolated_without_fake_basis
#[test]
fn test_non_concrete_origins_are_isolated_without_fake_basis() {
    let result = grain("grain_non_concrete", GRAIN_SOURCE);
    let subjects: BTreeSet<_> = (result.non_concrete.iter())
        .map(|subject| (format!("{:?}", subject.kind), declared(&subject.semantic)))
        .collect();
    for (kind, name) in [
        (
            ProjectNonConcreteGrainOriginKind::SourceRowDomain,
            "broken_rows",
        ),
        (
            ProjectNonConcreteGrainOriginKind::AggregateContext,
            "broken_group",
        ),
    ] {
        assert!(
            subjects.contains(&(format!("{kind:?}"), name.to_owned())),
            "{name}"
        );
    }
    assert_eq!(
        origin(&result, "rows_one").basis.state,
        ProjectGrainBasisState::Factorized
    );
    assert_py_err!(
        replace!(&*result; non_concrete = Vec::new()),
        ValueError,
        "complete and exact"
    );
}

/// tests/test_semantic_grain.py::test_origin_carriers_reject_detached_factor_and_context_authority
#[test]
fn test_origin_carriers_reject_detached_factor_and_context_authority() {
    let result = grain("grain_detached", GRAIN_SOURCE);
    let first = origin(&result, "rows_one");
    let second = origin(&result, "rows_two");
    assert_py_err!(
        replace!(&*first.basis;
            universe = second.basis.universe.clone(),
            dependency_index = second.basis.dependency_index.clone(),
        ),
        ValueError,
        "factor and witness"
    );
    let grouped_one = origin(&result, "grouped_one");
    let grouped_two = origin(&result, "grouped_two");
    assert_py_err!(
        replace!(&*grouped_one; basis = grouped_two.basis.clone()),
        ValueError,
        "exact domain factor"
    );
}

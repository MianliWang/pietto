//! `tests/test_semantic_functional_dependencies.py`: the compiled value-FD indexes and the
//! targeted STRICT closure.

use std::sync::Arc;

use pietto_project_core::_project::project_row_keys::{
    ProjectConstraintEnforcementPosture, ProjectConstraintEvidenceOrigin,
    ProjectConstraintEvidenceTrust, build_project_row_keys,
};
use pietto_project_core::_project::project_value_fds::{
    _compile_project_value_fd_index, _field_mask, Mask, ProjectStrictClosureResult,
    ProjectValueFDBasis, ProjectValueFDBasisSet, ProjectValueFDDeterminationStatus as Status,
    ProjectValueFDFact, ProjectValueFDFieldSet, ProjectValueFDFieldUniverse,
    ProjectValueFDIdentity, build_project_value_fds, strict_value_fd_closure, strictly_determines,
};

use super::common::configured;
use crate::forge::{Project, py_panic};

fn project_files() -> String {
    "shape Row:\n    a: Int\n    b: Int\n    c: Int | None\n    d: Int\n    a_key = unique(a)\n    a_key_again = unique(a)\n    b_key = unique(b)\n    c_key = unique(c)\nsource left_rows: Row = postgres.table(\"left_rows\")\nsource right_rows: Row = postgres.table(\"right_rows\")\nshape Singleton:\n    only: Int\n    only_key = unique(only)\nsource singleton_rows: Singleton = postgres.table(\"singleton\")\nshape Unkeyed:\n    plain: Int\nsource unkeyed_rows: Unkeyed = postgres.table(\"unkeyed\")\nshape Composite:\n    x: Int\n    y: Int\n    z: Int\n    xy_key = unique(x, y)\nsource composite_rows: Composite = postgres.table(\"composite\")\nshape Broken:\n    broken: MissingType\n    broken_key = unique(broken)\nsource broken_rows: Broken = postgres.table(\"broken\")\ntable projected_rows:\n    from left_rows\n    select:\n        a\n        b\n".to_owned()
}

/// `_facts(root, files)`: the value-FD basis set of the project.
fn facts(name: &str, file: &str, text: &str) -> Arc<ProjectValueFDBasisSet> {
    let config = configured(2);
    let (stages, semantic) =
        Project::new(name, &[("pietto.toml", config.as_str()), (file, text)]).semantic();
    build_project_value_fds(&build_project_row_keys(&stages.ast, &semantic).expect("bind row keys"))
        .expect("derive functional dependencies")
}

fn basis(result: &ProjectValueFDBasisSet, source_name: &str) -> Arc<ProjectValueFDBasis> {
    let bucket: Vec<_> = (result.bases.iter())
        .filter(|basis| basis.universe.scope.owner.identity.declared_name == source_name)
        .cloned()
        .collect();
    assert_eq!(bucket.len(), 1);
    bucket[0].clone()
}

fn field_set(
    universe: &Arc<ProjectValueFDFieldUniverse>,
    names: &[&str],
) -> Arc<ProjectValueFDFieldSet> {
    let fields = (universe.fields.iter())
        .filter(|field| names.contains(&field.name.as_str()))
        .cloned()
        .collect();
    ProjectValueFDFieldSet::new(universe, fields)
}

/// `_fragment(basis, determinant, *dependents)`: a derived fact from the direct one.
fn fragment(
    basis: &ProjectValueFDBasis,
    determinant: &str,
    dependents: &[&str],
) -> Arc<ProjectValueFDFact> {
    let source = (basis.facts.iter())
        .find(|fact| {
            fact.identity.determinants.len() == 1
                && fact.identity.determinants[0].name == determinant
        })
        .expect("a direct fact");
    let identity = ProjectValueFDIdentity {
        scope: basis.universe.scope.clone(),
        determinants: source.identity.determinants.clone(),
        dependents: (basis.universe.fields.iter())
            .filter(|field| dependents.contains(&field.name.as_str()))
            .cloned()
            .collect(),
        strength: source.identity.strength,
        premise: source.premise.identity.clone(),
    };
    identity.__post_init__();
    let fact = ProjectValueFDFact {
        identity: Arc::new(identity),
        premise: source.premise.clone(),
        origin: ProjectConstraintEvidenceOrigin::DerivedTheorem,
        trust: ProjectConstraintEvidenceTrust::Trusted,
        enforcement: ProjectConstraintEnforcementPosture::ModelContract,
    };
    fact.__post_init__();
    Arc::new(fact)
}

/// tests/test_semantic_functional_dependencies.py::test_compiled_indexes_are_universe_local_and_support_arbitrary_width
#[test]
fn test_compiled_indexes_are_universe_local_and_support_arbitrary_width() {
    let result = facts("fd_ordinary", "a.pietto", &project_files());
    let left = basis(&result, "left_rows");
    let right = basis(&result, "right_rows");
    let left_a = field_set(&left.universe, &["a"]);
    let right_a = field_set(&right.universe, &["a"]);
    assert!(left_a.mask == Mask::bit(0) && right_a.mask == Mask::bit(0));
    assert!(!Arc::ptr_eq(&left_a.universe, &right_a.universe));
    let mut field = (*left_a.fields[0]).clone();
    assert_eq!(
        _field_mask(
            &left.universe,
            &[left_a.fields[0].clone(), Arc::new(field.clone())]
        ),
        Mask::bit(0)
    );
    let reject = |field| {
        assert_py_err!(
            py_panic(|| _field_mask(&left.universe, &[field])),
            ValueError,
            "outside the exact universe"
        );
    };
    reject(right_a.fields[0].clone());
    for position in [-1, 1, left.universe.fields.len() as i64] {
        field.field_position = position;
        reject(Arc::new(field.clone()));
    }
    assert_eq!(
        left.index.positions[left.universe.fields.last().expect("a field")],
        3
    );
    let fact_of = |rules: &[Arc<
        pietto_project_core::_project::project_value_fds::ProjectCompiledValueFDRule,
    >]|
     -> Vec<Arc<ProjectValueFDFact>> {
        rules.iter().map(|rule| rule.fact.clone()).collect()
    };
    assert!(fact_of(&left.index.strict_rules) == left.facts[..2]);
    assert!(fact_of(&left.index.lax_rules) == left.facts[2..]);
    assert_eq!(left.index.strict_incidents[0], [0]);
    assert_eq!(left.index.strict_incidents[1], [1]);
    assert_py_err!(
        py_panic(|| strictly_determines(&left.index, &left_a, &right_a)),
        ValueError,
        "exact field universe"
    );

    let field_lines: String = (0..70)
        .map(|position| format!("    f{position}: Int\n"))
        .collect();
    let wide_result = facts(
        "fd_wide",
        "wide.pietto",
        &format!(
            "shape Wide:\n{field_lines}    wide_key = unique(f0)\nsource wide_rows: Wide = postgres.table(\"wide\")\n"
        ),
    );
    let wide = basis(&wide_result, "wide_rows");
    let rule = &wide.index.strict_rules[0];
    let closure = strict_value_fd_closure(&wide.index, &field_set(&wide.universe, &["f0"]));
    assert_eq!(wide.universe.fields.len(), 70);
    assert!(rule.lhs_mask == Mask::bit(0));
    assert_eq!(rule.rhs_mask.count(), 69);
    assert!(rule.rhs_mask.has(69));
    assert_eq!(closure.fields.mask.count(), 70);
    assert_eq!(closure.fields.fields.last().expect("a field").name, "f69");
}

/// tests/test_semantic_functional_dependencies.py::test_determination_is_epistemic_and_witness_ties_follow_direct_rule_order
#[test]
fn test_determination_is_epistemic_and_witness_ties_follow_direct_rule_order() {
    let result = facts("fd_epistemic", "a.pietto", &project_files());
    let left = basis(&result, "left_rows");
    let first = fragment(&left, "a", &["c"]);
    let second = fragment(&left, "a", &["b", "c"]);
    let index = _compile_project_value_fd_index(&left.universe, &[first.clone(), second.clone()]);
    let seed = field_set(&left.universe, &["a"]);
    let proven = strictly_determines(&index, &seed, &field_set(&left.universe, &["b", "c"]));
    let not_proven = strictly_determines(&index, &seed, &field_set(&left.universe, &["d"]));
    assert_eq!(proven.status, Status::Proven);
    assert_eq!(not_proven.status, Status::NotProven);
    let witness = &proven.closure.witness;
    assert!(
        witness.len() == 2
            && Arc::ptr_eq(&witness[0].fact, &first)
            && Arc::ptr_eq(&witness[1].fact, &second)
    );
    assert_eq!(
        (witness.iter())
            .map(|step| step
                .derived_fields
                .iter()
                .map(|field| field.name.clone())
                .collect::<Vec<_>>())
            .collect::<Vec<_>>(),
        [vec!["c".to_owned()], vec!["b".to_owned()]]
    );
    assert_eq!(
        [Status::Proven.value(), Status::NotProven.value()],
        ["proven", "not_proven"]
    );

    let b_first = fragment(&left, "b", &["c"]);
    let a_second = fragment(&left, "a", &["c"]);
    let distinct_lhs =
        _compile_project_value_fd_index(&left.universe, &[b_first.clone(), a_second]);
    let distinct_result =
        strict_value_fd_closure(&distinct_lhs, &field_set(&left.universe, &["a", "b"]));
    assert!(
        distinct_result.witness.len() == 1
            && Arc::ptr_eq(&distinct_result.witness[0].fact, &b_first)
    );

    let forged = ProjectStrictClosureResult {
        seed,
        fields: field_set(&left.universe, &["a", "b"]),
        witness: Vec::new(),
    };
    assert_py_err!(
        py_panic(|| forged.__post_init__()),
        ValueError,
        "replay the exact fixed point"
    );
}

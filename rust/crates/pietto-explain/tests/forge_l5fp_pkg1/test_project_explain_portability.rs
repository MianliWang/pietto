use std::sync::Arc;

use pietto_explain::_project_explain::compatibility_matrix_projection::{
    ProjectExplainCheckedStatus as Status, ProjectExplainMatrixRow,
};
use pietto_explain::_project_explain::portability_projection::{
    _derive_project_portability, ProjectExplainDefiniteGap,
    ProjectExplainPortabilityClassification as C, ProjectExplainPortabilityReason as Reason,
    ProjectExplainProjectPortability, ProjectExplainRequirementPortability,
};

use crate::forge::{assert_py_err, forged, replace, temp_dir, with_entry};
use crate::forge_l5fp_pkg1::common::{exact_fields, pairs, vocab};
use crate::forge_l5fp_pkg1::explain::{self, target_matrix};

fn gap(target_position: i64, status: Status) -> ProjectExplainDefiniteGap {
    ProjectExplainDefiniteGap {
        target_position,
        status,
    }
}

fn requirement(
    requirement_position: i64,
    classification: C,
    reason: Option<Reason>,
    definite_gaps: Vec<Arc<ProjectExplainDefiniteGap>>,
) -> ProjectExplainRequirementPortability {
    ProjectExplainRequirementPortability {
        requirement_position,
        classification,
        reason,
        definite_gaps,
    }
}

fn project(
    classification: C,
    reason: Option<Reason>,
    requirements_evaluated: i64,
    requirements: &[&ProjectExplainRequirementPortability],
) -> ProjectExplainProjectPortability {
    ProjectExplainProjectPortability {
        classification,
        reason,
        requirements_evaluated,
        requirements: requirements
            .iter()
            .map(|r| Arc::new((*r).clone()))
            .collect(),
    }
}

/// tests/test_project_explain_portability.py::test_exact_vocabularies_fields_immutability_and_private_surface
///
/// Type-enforced (Q1): frozen assignment (`Arc`/immutable bindings), `__slots__` and keyword-only
/// construction (Rust structs), `target_position=True` and `requirements_evaluated=False`
/// (`i64`), `classification="portable"` (the enum type); the empty `__all__` and absence from
/// the public modules are the crate's `_project_explain` module path.
#[test]
fn test_exact_vocabularies_fields_immutability_and_private_surface() {
    assert_eq!(
        pairs(&vocab(C::ALL, C::value)),
        [
            ("PORTABLE", "portable"),
            ("NOT_PORTABLE", "not_portable"),
            ("INDETERMINATE", "indeterminate"),
        ]
    );
    assert_eq!(
        pairs(&vocab(Reason::ALL, Reason::value)),
        [("NO_EVALUATED_TARGETS", "no-evaluated-targets")]
    );
    exact_fields!(
        ProjectExplainDefiniteGap {
            target_position,
            status
        },
        ProjectExplainRequirementPortability {
            requirement_position,
            classification,
            reason,
            definite_gaps,
        },
        ProjectExplainProjectPortability {
            classification,
            reason,
            requirements_evaluated,
            requirements,
        },
    );
    gap(0, Status::Unsupported).__post_init__().unwrap();
}

/// tests/test_project_explain_portability.py::test_definite_gap_status_is_exact
#[test]
fn test_definite_gap_status_is_exact() {
    for status in [Status::Satisfied, Status::Unknown, Status::Conflict] {
        assert_py_err!(
            gap(0, status).__post_init__(),
            ValueError,
            "UNSUPPORTED or ABSENT"
        );
    }
}

/// tests/test_project_explain_portability.py::test_model_integrity_rejects_inconsistent_hand_construction
#[test]
fn test_model_integrity_rejects_inconsistent_hand_construction() {
    let gap = Arc::new(gap(1, Status::Absent));
    for (classification, gaps) in [
        (C::Portable, vec![Arc::clone(&gap)]),
        (C::NotPortable, vec![]),
        (C::Indeterminate, vec![Arc::clone(&gap)]),
    ] {
        assert_py_err!(
            requirement(0, classification, None, gaps).__post_init__(),
            ValueError
        );
    }
    assert_py_err!(
        requirement(0, C::NotPortable, None, vec![Arc::clone(&gap), gap]).__post_init__(),
        ValueError,
        "strict target order"
    );

    let portable = requirement(0, C::Portable, None, vec![]);
    let indeterminate = requirement(1, C::Indeterminate, None, vec![]);
    portable.__post_init__().unwrap();
    indeterminate.__post_init__().unwrap();
    assert_py_err!(
        project(C::Indeterminate, None, 1, &[&portable, &indeterminate]).__post_init__(),
        ValueError,
        "evaluated"
    );
    let moved = replace!(indeterminate, requirement_position = 0).unwrap();
    assert_py_err!(
        project(C::Indeterminate, None, 2, &[&portable, &moved]).__post_init__(),
        ValueError,
        "dense and ordered"
    );
    assert_py_err!(
        project(C::Portable, None, 2, &[&portable, &indeterminate]).__post_init__(),
        ValueError,
        "aggregate"
    );

    let no_targets = requirement(
        0,
        C::Indeterminate,
        Some(Reason::NoEvaluatedTargets),
        vec![],
    );
    no_targets.__post_init__().unwrap();
    assert_py_err!(
        project(C::Indeterminate, None, 1, &[&no_targets]).__post_init__(),
        ValueError,
        "without a reason"
    );
    assert_py_err!(
        project(
            C::Indeterminate,
            Some(Reason::NoEvaluatedTargets),
            1,
            &[&moved]
        )
        .__post_init__(),
        ValueError,
        "matching indeterminate rows"
    );
}

/// tests/test_project_explain_portability.py::test_slice3_slice4_alignment_and_malformed_order_fail_closed
///
/// The matrix is the pipeline's over one root requirement and two targets (Python hand-builds
/// it with `SATISFIED` cells; the refusals below read only positions and order).
/// Type-enforced (Q1): `object()` as either projection (`&ProjectExplain...` parameters).
#[test]
fn test_slice3_slice4_alignment_and_malformed_order_fail_closed() {
    let root = temp_dir("portability-alignment");
    let (package_projection, matrix) = target_matrix(&root, 1, 2);
    _derive_project_portability(&package_projection, &matrix).unwrap();
    assert_py_err!(
        _derive_project_portability(
            &explain::package_projection(&root.join("empty"), 0),
            &matrix
        ),
        ValueError,
        "one matrix row"
    );
    let with_row = |change: &dyn Fn(&mut ProjectExplainMatrixRow)| {
        let mut row = (*matrix.rows[0]).clone();
        change(&mut row);
        forged!(*matrix, rows = vec![Arc::new(row)])
    };
    assert_py_err!(
        _derive_project_portability(
            &package_projection,
            &with_row(&|row| row.requirement_position = 1)
        ),
        ValueError,
        "Slice 3 requirement order"
    );
    assert_py_err!(
        _derive_project_portability(&package_projection, &with_row(&|row| row.cells.reverse())),
        ValueError,
        "exact target order"
    );
    let moved_target = forged!(
        *matrix,
        targets = with_entry(&matrix.targets, 0, |target| Arc::new(forged!(
            **target,
            position = 1
        )))
    );
    assert_py_err!(
        _derive_project_portability(&package_projection, &moved_target),
        ValueError,
        "dense evaluated target order"
    );
}

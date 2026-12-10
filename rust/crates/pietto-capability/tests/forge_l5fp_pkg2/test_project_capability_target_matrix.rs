//! `tests/test_project_capability_target_matrix.py`: the package checking matrix over targets.

use std::sync::Arc;

use pietto_capability::_project::capability_checking::{
    PackageCapabilityRequirementsResult, check_package_capability_requirements,
};
use pietto_capability::_project::capability_matrix::{
    _validated_column, build_package_capability_checking_matrix,
};

use crate::forge::assert_py_err;
use crate::forge_l5fp_pkg2::common::{
    availability, binding, composition, context, dependency_package, loaded_packages, root_package,
};

/// tests/test_project_capability_target_matrix.py::test_one_target_context_produces_one_canonical_column
#[test]
fn test_one_target_context_produces_one_canonical_column() {
    let (root, _dependency) = loaded_packages("matrix-one");
    let package = root_package(&root);
    let composition = composition(&[]);
    let availability = availability(&composition, None);
    let context = context(0, &composition, Some(&availability));
    let matrix =
        build_package_capability_checking_matrix(&package, None, vec![Arc::clone(&context)])
            .unwrap();
    assert_eq!(matrix.package, package);
    assert!(matrix.binding.is_none());
    assert_eq!(matrix.contexts.len(), 1);
    assert!(Arc::ptr_eq(&matrix.contexts[0], &context));
    assert!(Arc::ptr_eq(&matrix.columns[0].context, &context));
    assert_eq!(matrix.columns[0].position, 0);
    assert!(matrix.rows.is_empty());
}

/// tests/test_project_capability_target_matrix.py::test_zero_target_input_is_exact_and_unordered_inputs_fail_closed
///
/// Type-enforced (INDEX Q1): the set and mapping inputs (`ordered target iterable`) do not fit
/// `contexts: Vec<Arc<CapabilityCheckingTargetContext>>`, an ordered sequence.
#[test]
fn test_zero_target_input_is_exact_and_unordered_inputs_fail_closed() {
    let (root, _dependency) = loaded_packages("matrix-zero");
    let empty =
        build_package_capability_checking_matrix(&root_package(&root), None, Vec::new()).unwrap();
    assert!(empty.contexts.is_empty() && empty.columns.is_empty() && empty.rows.is_empty());
}

/// tests/test_project_capability_target_matrix.py::test_exact_duplicate_target_context_is_rejected_with_positions
#[test]
fn test_exact_duplicate_target_context_is_rejected_with_positions() {
    let (root, _dependency) = loaded_packages("matrix-duplicate");
    let composition = composition(&[]);
    let availability = availability(&composition, None);
    assert_py_err!(
        build_package_capability_checking_matrix(
            &root_package(&root),
            None,
            vec![
                context(0, &composition, Some(&availability)),
                context(1, &composition, Some(&availability)),
            ],
        ),
        ValueError,
        "position 1 duplicates position 0"
    );
}

/// tests/test_project_capability_target_matrix.py::test_binding_none_preserves_all_undeclared_columns_and_zero_rows
#[test]
fn test_binding_none_preserves_all_undeclared_columns_and_zero_rows() {
    let (root, _dependency) = loaded_packages("matrix-binding-none");
    let package = root_package(&root);
    let contexts = vec![
        context(0, &composition(&[]), None),
        context(1, &composition(&[]), None),
    ];
    let matrix = build_package_capability_checking_matrix(&package, None, contexts).unwrap();
    assert!(matrix.binding.is_none());
    assert!(matrix.rows.is_empty());
    for column in &matrix.columns {
        let PackageCapabilityRequirementsResult::PackageCapabilityRequirementsUndeclared(result) =
            &column.result
        else {
            panic!("expected an undeclared column, got {:?}", column.result);
        };
        assert_eq!(result.package, package);
    }
}

/// tests/test_project_capability_target_matrix.py::test_explicit_empty_binding_yields_zero_rows_but_keeps_checked_and_blocked_columns
#[test]
fn test_explicit_empty_binding_yields_zero_rows_but_keeps_checked_and_blocked_columns() {
    let (root, _dependency) = loaded_packages("matrix-empty-binding");
    let package = root_package(&root);
    let checked_composition = composition(&[]);
    let blocked_composition = composition(&[]);
    let empty_availability = availability(&blocked_composition, Some(&[]));
    let binding = binding(&package, &[]);
    let matrix = build_package_capability_checking_matrix(
        &package,
        Some(&binding),
        vec![
            context(0, &checked_composition, None),
            context(1, &blocked_composition, Some(&empty_availability)),
        ],
    )
    .unwrap();
    assert!(Arc::ptr_eq(matrix.binding.as_ref().unwrap(), &binding));
    assert!(matrix.rows.is_empty());
    let PackageCapabilityRequirementsResult::PackageCapabilityRequirementsChecked(checked) =
        &matrix.columns[0].result
    else {
        panic!("expected a checked column");
    };
    assert!(checked.all_satisfied());
    assert!(matches!(
        matrix.columns[1].result,
        PackageCapabilityRequirementsResult::PackageCapabilityRequirementsBlocked(_)
    ));
}

/// tests/test_project_capability_target_matrix.py::test_foreign_binding_authority_fails_before_column_construction
#[test]
fn test_foreign_binding_authority_fails_before_column_construction() {
    let (root, dependency) = loaded_packages("matrix-foreign-binding");
    assert_py_err!(
        build_package_capability_checking_matrix(
            &root_package(&root),
            Some(&binding(&dependency_package(&dependency), &[])),
            vec![context(0, &composition(&[]), None)],
        ),
        ValueError,
        "foreign package binding authority"
    );
}

/// tests/test_project_capability_target_matrix.py::test_foreign_slice6_result_authority_is_rejected_at_column_boundary
///
/// inject stub (INDEX §4): Python makes the matrix's checker return a foreign result; here that
/// result goes straight to the column checks of `_canonical_column` (`_validated_column`).
#[test]
fn test_foreign_slice6_result_authority_is_rejected_at_column_boundary() {
    let (root, _dependency) = loaded_packages("matrix-foreign-result");
    let package = root_package(&root);
    let expected_context = context(0, &composition(&[]), None);
    let foreign_composition = composition(&[]);
    let foreign_availability = availability(&foreign_composition, None);
    let foreign_result = check_package_capability_requirements(
        &package,
        None,
        &foreign_composition,
        &foreign_availability,
        None,
    )
    .unwrap();
    assert_py_err!(
        _validated_column(&package, None, &expected_context, foreign_result),
        ValueError,
        "exact Slice 6 authority"
    );
}

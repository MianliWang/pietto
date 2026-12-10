use std::sync::Arc;

use pietto_capability::_project::capability_availability::PackageCapabilityRequirementBinding;
use pietto_capability::_project::capability_checking::{
    CapabilityRequirementCheck, CapabilityRequirementStatus, PackageCapabilityRequirementsResult,
    check_package_capability_requirements,
};
use pietto_capability::_project::capability_inspection::{
    CapabilityInspectionCheck, CapabilityInspectionFormat, build_capability_inspection,
};
use pietto_capability::_project::capability_matrix::{
    CapabilityCheckingTargetContext, build_package_capability_checking_matrix,
};
use pietto_capability::_project::extension_signature_provider::{
    ExtensionSignatureProviderAuthority, ExtensionSignatureProviderContext,
    ExtensionSignatureProviderSelectionOccurrence as SelectionOccurrence,
};
use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::capability_providers::canonical_capability_provider_inputs;
use pietto_semantic::semantic::extension_catalog::{
    ExtensionCatalogCompletenessClaim, ExtensionCatalogCompletenessClaimKind,
};
use pietto_semantic::semantic::extension_signature_requirements::{
    ExtensionSignatureRequirementSelector, ExtensionSignatureRequirementSelectorOccurrence,
    ExtensionSignatureRequirementSelectors,
};

use super::catalog::{
    artifact_with_claims, key, native_entry, provider_catalog, provider_context, reference,
    requirements, selection, target, target_release, undeclared_selection,
};
use super::phase56;
use crate::forge::{assert_py_err, forged, replace};
use crate::forge_l5fp_pkg1::common::exact_fields;

/// tests/test_project_extension_checking.py::test_context_rejects_missing_duplicate_extra_and_nonselector_bindings
///
/// Type-enforced (Q1): the "ordered iterable" refusal of a `set` of occurrences (`Vec`).
#[test]
fn test_context_rejects_missing_duplicate_extra_and_nonselector_bindings() {
    let catalog = provider_catalog(&[native_entry()]);
    let scope = Arc::clone(&catalog.exact_entry_groups[0].scope);
    let selection = selection(&catalog);
    let selector_at = |position: i64| {
        let selector = Arc::new(ExtensionSignatureRequirementSelector {
            scope: Arc::clone(&scope),
        });
        Arc::new(ExtensionSignatureRequirementSelectorOccurrence::new(position, selector).unwrap())
    };
    let selectors = Arc::new(
        ExtensionSignatureRequirementSelectors::new(
            requirements(&[key("first"), key("second")], "slice8"),
            vec![selector_at(0), selector_at(1)],
        )
        .unwrap(),
    );
    let occurrence =
        |position| Arc::new(SelectionOccurrence::new(position, Arc::clone(&selection)).unwrap());
    let occurrences = vec![occurrence(0), occurrence(1)];
    let context =
        ExtensionSignatureProviderContext::new(Arc::clone(&selectors), occurrences.clone())
            .unwrap();
    assert_eq!(context.selections, occurrences);
    for invalid in [
        occurrences[..1].to_vec(),
        vec![Arc::clone(&occurrences[0]), Arc::clone(&occurrences[0])],
        vec![occurrence(0), occurrence(1), occurrence(2)],
    ] {
        assert_py_err!(
            ExtensionSignatureProviderContext::new(Arc::clone(&selectors), invalid),
            ValueError,
            "cover each selector exactly once"
        );
    }

    let nonextension = Arc::new(
        CapabilityKey::new(
            CapabilityDomain::Conversion,
            Some("conversion"),
            None,
            &[],
            None,
            None,
            None,
        )
        .unwrap(),
    );
    let mixed = requirements(&[nonextension, key("extension")], "mixed");
    let mixed_selectors =
        Arc::new(ExtensionSignatureRequirementSelectors::new(mixed, vec![selector_at(1)]).unwrap());
    assert_py_err!(
        ExtensionSignatureProviderContext::new(mixed_selectors, vec![occurrence(0)]),
        ValueError,
        "cover each selector exactly once"
    );
}

/// tests/test_project_extension_checking.py::test_context_rejects_an_internally_inconsistent_selection_target
#[test]
fn test_context_rejects_an_internally_inconsistent_selection_target() {
    let catalog = provider_catalog(&[native_entry()]);
    let selection = selection(&catalog);
    let selection = Arc::new(forged!(*selection, requested_target = target_release("18")));
    assert_py_err!(SelectionOccurrence::new(0, selection), ValueError, "target");
}

/// tests/test_project_extension_checking.py::test_provider_carriers_checks_and_matrix_context_are_closed_exact_shapes
///
/// Type-enforced (Q1): `__slots__`, `ExtensionSignatureProviderAuthority()` without fields
/// (`TypeError`; a Rust struct expression must name every field) and frozen assignment.
/// `CapabilityRequirementCheck`'s last field is checked by name only (field order is
/// type-enforced).
#[test]
fn test_provider_carriers_checks_and_matrix_context_are_closed_exact_shapes() {
    exact_fields!(
        ExtensionSignatureProviderContext {
            selectors,
            selections
        },
        ExtensionSignatureProviderAuthority {
            requirement,
            selector_occurrence,
            selection_occurrence,
            selected_catalog,
            scope,
            exact_group,
            unmodeled_blockers,
            completeness_group,
            provider_inputs,
        },
        CapabilityCheckingTargetContext {
            position,
            composition,
            availability,
            extension_signature_provider_context,
        },
    );
    let _ =
        |check: &CapabilityRequirementCheck| check.extension_signature_provider_authority.is_some();
    let occurrence = SelectionOccurrence::new(0, undeclared_selection()).unwrap();
    assert_eq!(occurrence.requirement_position, 0);
}

/// tests/test_project_extension_checking.py::test_checker_rejects_foreign_context_and_grafted_provider_inputs
///
/// The grafted provider inputs are refused by `CapabilityRequirementCheck::__post_init__`
/// (`dataclasses.replace` re-runs it; the check was added to the Rust type, INDEX Q3).
#[test]
fn test_checker_rejects_foreign_context_and_grafted_provider_inputs() {
    let catalog = provider_catalog(&[native_entry()]);
    let scope = &catalog.exact_entry_groups[0].scope;
    let key = key("authority");
    let requirements = requirements(&[Arc::clone(&key)], "authority");
    let context = provider_context(&requirements, &[(0, scope, &selection(&catalog))]);
    let foreign_requirements = super::catalog::requirements(&[Arc::clone(&key)], "authority");
    assert!(
        foreign_requirements == requirements && !Arc::ptr_eq(&foreign_requirements, &requirements)
    );
    let foreign_context =
        provider_context(&foreign_requirements, &[(0, scope, &selection(&catalog))]);
    let package = phase56::loaded_root("checking-foreign");
    let composition = phase56::composition(&[phase56::target_fact(&key)]);
    let availability = phase56::availability(&composition);
    let binding = Arc::new(PackageCapabilityRequirementBinding {
        package: package.clone(),
        requirements,
    });
    let check = |context: &ExtensionSignatureProviderContext| {
        check_package_capability_requirements(
            &package,
            Some(&binding),
            &composition,
            &availability,
            Some(context),
        )
    };
    assert_py_err!(
        check(&foreign_context),
        ValueError,
        "foreign requirement provider context"
    );
    let Ok(PackageCapabilityRequirementsResult::PackageCapabilityRequirementsChecked(checked)) =
        check(&context)
    else {
        panic!("a checked result")
    };
    checked.checks[0].__post_init__().unwrap();
    assert_py_err!(
        replace!(
            *checked.checks[0],
            provider_inputs = Arc::new(canonical_capability_provider_inputs(&key))
        ),
        ValueError,
        "canonical extension provider inputs"
    );
}

/// tests/test_project_extension_checking.py::test_matrix_distinguishes_provider_context_and_delegates_once_per_column
///
/// inject (Q2 a): Python counts `check_package_capability_requirements` calls (one per column)
/// and forbids a rerun of `select_extension_catalog`. Here: one check per column, and each
/// check's authority holds the very selection its column's context carries (a rerun would
/// build a new one).
#[test]
fn test_matrix_distinguishes_provider_context_and_delegates_once_per_column() {
    let catalog = artifact_with_claims(
        &reference("matrix-found", "catalog-release"),
        &target(),
        &["source-0"],
        &[native_entry()],
        &[],
    );
    let scope = &catalog.exact_entry_groups[0].scope;
    let claim = ExtensionCatalogCompletenessClaim::new(
        Arc::clone(scope),
        ExtensionCatalogCompletenessClaimKind::Complete,
        vec![0],
    )
    .unwrap();
    let absent_catalog = artifact_with_claims(
        &reference("matrix-absent", "catalog-release"),
        &target(),
        &["source-0"],
        &[],
        &[Arc::new(claim)],
    );
    let key = key("matrix");
    let requirements = requirements(&[Arc::clone(&key)], "matrix");
    let found_context = provider_context(&requirements, &[(0, scope, &selection(&catalog))]);
    let absent_context =
        provider_context(&requirements, &[(0, scope, &selection(&absent_catalog))]);
    let package = phase56::loaded_root("checking-matrix");
    let composition = phase56::composition(&[phase56::target_fact(&key)]);
    let availability = phase56::availability(&composition);
    let binding = Arc::new(PackageCapabilityRequirementBinding {
        package: package.clone(),
        requirements,
    });
    let column = |position, provider: &Arc<ExtensionSignatureProviderContext>| {
        Arc::new(
            CapabilityCheckingTargetContext::new(
                position,
                Arc::clone(&composition),
                Arc::clone(&availability),
                Some(Arc::clone(provider)),
            )
            .unwrap(),
        )
    };
    let contexts = vec![column(0, &found_context), column(1, &absent_context)];
    let matrix =
        build_package_capability_checking_matrix(&package, Some(&binding), contexts.clone())
            .unwrap();
    let checks: Vec<_> = matrix.rows[0]
        .cells
        .iter()
        .filter_map(|cell| cell.check.as_ref())
        .collect();
    assert_eq!(checks.len(), contexts.len());
    assert_eq!(
        checks.iter().map(|check| check.status).collect::<Vec<_>>(),
        [
            CapabilityRequirementStatus::Satisfied,
            CapabilityRequirementStatus::Absent
        ]
    );
    for (check, provider) in checks.iter().zip([&found_context, &absent_context]) {
        let authority = check
            .extension_signature_provider_authority
            .as_ref()
            .expect("an extension authority");
        assert!(Arc::ptr_eq(
            &authority.selection_occurrence.selection,
            &provider.selections[0].selection
        ));
    }
    assert_py_err!(
        build_package_capability_checking_matrix(
            &package,
            Some(&binding),
            vec![Arc::clone(&contexts[0]), column(1, &found_context)],
        ),
        ValueError,
        "duplicates position 0"
    );
}

/// tests/test_project_extension_checking.py::test_capability_inspection_shape_and_phase56_corpus_remain_compatible
///
/// `slice5._corpus_digest() == EXPECTED_CORPUS_DIGEST` (the phase56 capability-document
/// vectors): existing, `pietto-observe/tests/capability_pure_boundary.rs::
/// capability_pure_boundary_matches_the_oracle` compares every vector's outcome (status,
/// positions, bytes) with 0.2.3's. `catalog.canonical_bytes is before_bytes`: the catalog is
/// immutable behind its `Arc`.
#[test]
fn test_capability_inspection_shape_and_phase56_corpus_remain_compatible() {
    let catalog = provider_catalog(&[native_entry()]);
    let before_bytes = catalog.canonical_bytes.clone();
    let before_digest = catalog.content_sha256.clone();
    let scope = &catalog.exact_entry_groups[0].scope;
    let key = key("inspection");
    let requirements = requirements(&[Arc::clone(&key)], "inspection");
    let provider = provider_context(&requirements, &[(0, scope, &selection(&catalog))]);
    let package = phase56::loaded_root("checking-inspection");
    let composition = phase56::composition(&[phase56::target_fact(&key)]);
    let context = CapabilityCheckingTargetContext::new(
        0,
        Arc::clone(&composition),
        phase56::availability(&composition),
        Some(provider),
    )
    .unwrap();
    let binding = Arc::new(PackageCapabilityRequirementBinding {
        package: package.clone(),
        requirements,
    });
    let matrix =
        build_package_capability_checking_matrix(&package, Some(&binding), vec![Arc::new(context)])
            .unwrap();
    let inspection = build_capability_inspection(&matrix).unwrap();
    assert_eq!(
        inspection.inspection.format,
        CapabilityInspectionFormat::CapabilityInspectionV1
    );
    assert!(inspection.canonical_bytes.starts_with(b"inspection"));
    exact_fields!(CapabilityInspectionCheck {
        target_occurrences,
        target_lookup,
        provider_domain_complete,
        provider_unknown_reason,
        provider_lookup,
        status,
        check,
    });
    assert_eq!(catalog.canonical_bytes, before_bytes);
    assert_eq!(catalog.content_sha256, before_digest);
}

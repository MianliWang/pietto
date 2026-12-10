use std::sync::Arc;

use pietto_capability::_project::extension_catalog_availability::{
    DeclaredExtensionCatalogAvailability, ExtensionCatalogAvailabilityDeclaration,
    ExtensionCatalogAvailabilityOwner as Owner, ExtensionCatalogSelectionCandidateIdentity,
    ExtensionCatalogSelectionOutcome as Outcome, ExtensionCatalogSelectionResult,
    select_extension_catalog,
};
use pietto_project_core::_project::model::ProjectRoot;
use pietto_semantic::semantic::capability_facts::{
    CapabilityDomain, CapabilityKey, CapabilityReasonCode,
};
use pietto_semantic::semantic::capability_lookup::{
    CapabilityLookupResult, Unknown, lookup_capability,
};
use pietto_semantic::semantic::capability_providers::canonical_capability_provider_inputs;
use pietto_semantic::semantic::extension_catalog::{
    ConstructedExtensionCatalog, ExtensionCatalogReference, ExtensionCatalogTarget,
};

use super::catalog::{self, availability, root, target};

use crate::forge::{assert_py_err, forged, replace};
use crate::forge_l5fp_pkg1::common::exact_fields;

fn reference(name: &str) -> Arc<ExtensionCatalogReference> {
    catalog::reference(name, "catalog-release-1")
}

fn artifact(
    reference: &Arc<ExtensionCatalogReference>,
    target: &Arc<ExtensionCatalogTarget>,
) -> Arc<ConstructedExtensionCatalog> {
    catalog::artifact(reference, target, &[], &[])
}

/// tests/test_project_extension_catalog_selection.py::test_declaration_owners_project_root_and_collection_invariants_are_exact
///
/// Type-enforced (Q1): `owner="package"` ("exact owner": the `ExtensionCatalogAvailabilityOwner`
/// enum, which has no `PACKAGE`) and `position=True` (`i64`; the non-negative check is driven
/// with `-1`).
#[test]
fn test_declaration_owners_project_root_and_collection_invariants_are_exact() {
    let catalog = artifact(&reference("synthetic"), &target());
    let project = root("logical/project");
    let compiler = ExtensionCatalogAvailabilityDeclaration::new(
        Owner::Compiler,
        0,
        Arc::clone(&catalog),
        None,
    )
    .unwrap();
    let declared = ExtensionCatalogAvailabilityDeclaration::new(
        Owner::Project,
        1,
        Arc::clone(&catalog),
        Some(Arc::clone(&project)),
    )
    .unwrap();
    let declarations = vec![Arc::new(compiler.clone()), Arc::new(declared.clone())];
    let availability = DeclaredExtensionCatalogAvailability::new(declarations.clone()).unwrap();

    assert_eq!(Owner::ALL, [Owner::Compiler, Owner::Project]);
    exact_fields!(
        ExtensionCatalogAvailabilityDeclaration {
            owner,
            position,
            catalog,
            project,
        },
        ProjectRoot { path },
    );
    assert!(Arc::ptr_eq(compiler.reference(), &catalog.metadata.catalog));
    assert!(Arc::ptr_eq(compiler.target(), &catalog.metadata.target));
    assert_eq!(compiler.content_sha256(), catalog.content_sha256);
    assert_eq!(availability.declarations, declarations);

    assert_py_err!(
        ExtensionCatalogAvailabilityDeclaration::new(
            Owner::Compiler,
            0,
            Arc::clone(&catalog),
            Some(project),
        ),
        ValueError,
        "forbids a project root"
    );
    assert_py_err!(
        ExtensionCatalogAvailabilityDeclaration::new(Owner::Project, 0, Arc::clone(&catalog), None),
        ValueError,
        "requires an exact project root"
    );
    assert_py_err!(
        ExtensionCatalogAvailabilityDeclaration::new(
            Owner::Compiler,
            -1,
            Arc::clone(&catalog),
            None
        ),
        ValueError,
        "non-negative position"
    );
    let misplaced =
        ExtensionCatalogAvailabilityDeclaration::new(Owner::Compiler, 1, catalog, None).unwrap();
    assert_py_err!(
        DeclaredExtensionCatalogAvailability::new(vec![Arc::new(misplaced)]),
        ValueError,
        "dense and ordered"
    );
}

/// tests/test_project_extension_catalog_selection.py::test_selection_requires_all_four_exact_target_dimensions
#[test]
fn test_selection_requires_all_four_exact_target_dimensions() {
    let target = target();
    let catalog = artifact(&reference("synthetic"), &target);
    let availability = availability(&[(Owner::Compiler, &catalog, None)]);
    let selected = select_extension_catalog(&availability, &target, None).unwrap();
    assert_eq!(selected.outcome, Outcome::Selected);
    let changes: [fn(&ExtensionCatalogTarget) -> ExtensionCatalogTarget; 4] = [
        |t| replace!(*t, database_family = "OtherSQL".to_owned()).unwrap(),
        |t| replace!(*t, database_release = "18.0".to_owned()).unwrap(),
        |t| replace!(*t, extension_identity = "other_extension".to_owned()).unwrap(),
        |t| replace!(*t, extension_release = "3.0".to_owned()).unwrap(),
    ];
    for change in changes {
        let changed = Arc::new(change(&target));
        let result = select_extension_catalog(&availability, &changed, None).unwrap();
        assert_eq!(result.outcome, Outcome::Undeclared);
        assert_eq!(result.applicable_declarations, availability.declarations);
        assert!(result.target_declarations.is_empty() && result.candidates.is_empty());
    }
}

/// tests/test_project_extension_catalog_selection.py::test_undeclared_distinguishes_existence_other_target_and_other_project
#[test]
fn test_undeclared_distinguishes_existence_other_target_and_other_project() {
    let target = target();
    let catalog = artifact(&reference("synthetic"), &target);
    let empty = Arc::new(DeclaredExtensionCatalogAvailability::new(Vec::new()).unwrap());
    let outcome = |availability, target, project| {
        select_extension_catalog(availability, target, project)
            .unwrap()
            .outcome
    };
    assert_eq!(outcome(&empty, &target, None), Outcome::Undeclared);

    let other_target = Arc::new(replace!(*target, extension_release = "other".to_owned()).unwrap());
    let compiler = availability(&[(Owner::Compiler, &catalog, None)]);
    assert_eq!(outcome(&compiler, &other_target, None), Outcome::Undeclared);

    let project_only = availability(&[(Owner::Project, &catalog, Some(root("logical/other")))]);
    let active = root("logical/project");
    assert_eq!(
        outcome(&project_only, &target, Some(&active)),
        Outcome::Undeclared
    );
}

/// tests/test_project_extension_catalog_selection.py::test_same_digest_does_not_alias_distinct_catalog_references
#[test]
fn test_same_digest_does_not_alias_distinct_catalog_references() {
    let target = target();
    let (first_reference, second_reference) = (reference("first"), reference("second"));
    let same_digest = "0".repeat(64);
    assert_ne!(
        ExtensionCatalogSelectionCandidateIdentity::new(
            Arc::clone(&first_reference),
            Arc::clone(&target),
            &same_digest
        )
        .unwrap(),
        ExtensionCatalogSelectionCandidateIdentity::new(
            Arc::clone(&second_reference),
            Arc::clone(&target),
            &same_digest
        )
        .unwrap()
    );

    let first = artifact(&first_reference, &target);
    let second = artifact(&second_reference, &target);
    let second = Arc::new(forged!(
        *second,
        content_sha256 = first.content_sha256.clone()
    ));
    let result = select_extension_catalog(
        &availability(&[
            (Owner::Compiler, &first, None),
            (Owner::Compiler, &second, None),
        ]),
        &target,
        None,
    )
    .unwrap();
    assert_eq!(result.outcome, Outcome::Ambiguous);
    assert_eq!(result.candidates.len(), 2);
    assert!(
        result
            .candidates
            .iter()
            .all(|candidate| candidate.identity.content_sha256 == first.content_sha256)
    );
}

/// tests/test_project_extension_catalog_selection.py::test_selection_result_is_private_immutable_and_slice7_ready
///
/// Type-enforced (Q1): `__slots__`, frozen assignment (`Arc`), and the "canonical selection"
/// `TypeError` of constructing a candidate or result directly: both are `#[non_exhaustive]`, so
/// only `select_extension_catalog` builds them (`compile_fail` witnesses in
/// `src/type_witnesses.rs`); `__all__` is the `_project` module path.
#[test]
fn test_selection_result_is_private_immutable_and_slice7_ready() {
    let target = target();
    let catalog = artifact(&reference("synthetic"), &target);
    let result = select_extension_catalog(
        &availability(&[(Owner::Compiler, &catalog, None)]),
        &target,
        None,
    )
    .unwrap();
    // `#[non_exhaustive]` outside the crate: the pattern names every field, then `..`.
    let ExtensionCatalogSelectionResult {
        outcome,
        requested_target,
        active_project,
        availability,
        applicable_declarations,
        excluded_project_declarations,
        target_declarations,
        candidates,
        selected_catalog,
        ..
    } = &*result;
    let _ = (
        outcome,
        requested_target,
        active_project,
        availability,
        applicable_declarations,
        excluded_project_declarations,
        target_declarations,
        candidates,
        selected_catalog,
    );
    assert!(Arc::ptr_eq(
        result.selected_catalog.as_ref().unwrap(),
        &catalog
    ));
    assert!(Arc::ptr_eq(&result.candidates[0].catalog, &catalog));
    assert!(Arc::ptr_eq(&result.candidates[0].identity.target, &target));
}

/// tests/test_project_extension_catalog_selection.py::test_slice2_through_slice5_and_phase56_authorities_remain_unchanged
///
/// Selection leaves the catalog's canonical bytes and digest unchanged; no provider family
/// carries an extension-signature fact, so the canonical provider inputs of one are empty and
/// incomplete and its lookup is `Unknown(NOT_EVIDENCED)`.
#[test]
fn test_slice2_through_slice5_and_phase56_authorities_remain_unchanged() {
    let first = artifact(&reference("synthetic"), &target());
    let second = artifact(&reference("synthetic"), &target());
    let before_bytes = first.canonical_bytes.clone();
    let before_digest = first.content_sha256.clone();
    select_extension_catalog(
        &availability(&[(Owner::Compiler, &first, None)]),
        &first.metadata.target,
        None,
    )
    .unwrap();
    assert!(
        first.canonical_bytes == second.canonical_bytes && second.canonical_bytes == before_bytes
    );
    assert!(
        first.content_sha256 == second.content_sha256 && second.content_sha256 == before_digest
    );

    use pietto_semantic::semantic::{
        capability_aggregates, capability_contexts, capability_inventory, capability_signatures,
        capability_windows,
    };
    let families = [
        &*capability_inventory::_CAPABILITY_FACTS,
        &*capability_signatures::_CAPABILITY_SIGNATURE_FACTS,
        &*capability_contexts::_CAPABILITY_CONTEXT_FACTS,
        &*capability_aggregates::_AGGREGATE_CAPABILITY_FACTS,
        &*capability_windows::_WINDOW_CAPABILITY_FACTS,
    ];
    exact_fields!(CapabilityKey {
        domain,
        subject,
        operation,
        operands,
        context,
        dialect,
        extension,
    });
    assert!(
        !families
            .iter()
            .flat_map(|family| family.iter())
            .any(|fact| fact.key.domain == CapabilityDomain::ExtensionSignature)
    );
    let key = Arc::new(
        CapabilityKey::new(
            CapabilityDomain::ExtensionSignature,
            Some("synthetic"),
            Some("signature"),
            &[],
            None,
            None,
            None,
        )
        .unwrap(),
    );
    let provider = canonical_capability_provider_inputs(&key);
    assert!(provider.facts.is_empty());
    assert!(!provider.domain_complete);
    assert_eq!(
        lookup_capability(
            &key,
            &provider.facts,
            provider.domain_complete,
            provider.unknown_reason
        )
        .unwrap(),
        CapabilityLookupResult::Unknown(Arc::new(Unknown {
            reason: CapabilityReasonCode::NotEvidenced
        }))
    );
}

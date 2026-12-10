//! Forged-input ports of lane l5fp-sem1 (L5 forge index) whose target lives in
//! pietto-capability; each test's first doc line names its Python test.

use std::sync::Arc;

use pietto_capability::_project::capability_inspection::CapabilityInspectionFormat;
use pietto_capability::_project::extension_catalog_availability::{
    DeclaredExtensionCatalogAvailability, ExtensionCatalogAvailabilityDeclaration,
    ExtensionCatalogAvailabilityOwner, ExtensionCatalogSelectionOutcome, select_extension_catalog,
};
use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityRequirementCollection, CapabilityRequirementCollectionIdentity,
    CapabilityRequirementOccurrence,
};
use pietto_semantic::semantic::extension_catalog::{
    _ExtensionCatalogLookupIdentity, _construct_extension_catalog, ExtensionCatalogEntryFamily,
    ExtensionCatalogIdentity, ExtensionCatalogLookupScope, ExtensionCatalogMetadata,
    ExtensionCatalogReference, ExtensionCatalogSchemaVersion, ExtensionCatalogTarget,
    ExtensionCatalogTypeReference, ExtensionCatalogTypeReferenceKind, PostgreSQLCastIdentity,
};
use pietto_semantic::semantic::extension_signature_requirements::{
    ExtensionSignatureRequirementSelector, ExtensionSignatureRequirementSelectorOccurrence,
    ExtensionSignatureRequirementSelectors,
};

/// tests/test_project_extension_selectors.py::test_predecessor_artifact_selection_inspection_and_corpus_remain_frozen
///
/// `_artifact()` through `_construct_extension_catalog`, its selection, a
/// CAST selector sidecar beside it, the unchanged bytes and digest, and the
/// inspection format value. The corpus half (`_pietto_harness_capability_vectors`'
/// 125/16/109 vectors and their digest) checks a Python test-side harness
/// module with no Rust product code: not ported (that harness retires with
/// the Python tests).
#[test]
fn test_predecessor_artifact_selection_inspection_and_corpus_remain_frozen() {
    let reference = ExtensionCatalogReference::new(
        Arc::new(ExtensionCatalogIdentity::new("org.example", "synthetic").unwrap()),
        "catalog-release",
    )
    .unwrap();
    let target =
        ExtensionCatalogTarget::new("PostgreSQL", "17", "example_extension", "extension-release")
            .unwrap();
    let metadata = ExtensionCatalogMetadata::new(
        ExtensionCatalogSchemaVersion::ExtensionCatalogV1,
        Arc::new(reference),
        Arc::new(target),
        vec![],
    )
    .unwrap();
    let result = _construct_extension_catalog(&Arc::new(metadata), &[], &[]).unwrap();
    assert!(result.ok());
    let artifact = result.catalog.unwrap();
    let (before_bytes, before_digest) = (
        artifact.canonical_bytes.clone(),
        artifact.content_sha256.clone(),
    );
    let declaration = ExtensionCatalogAvailabilityDeclaration::new(
        ExtensionCatalogAvailabilityOwner::Compiler,
        0,
        Arc::clone(&artifact),
        None,
    )
    .unwrap();
    let availability =
        Arc::new(DeclaredExtensionCatalogAvailability::new(vec![Arc::new(declaration)]).unwrap());
    let selection =
        select_extension_catalog(&availability, &artifact.metadata.target, None).unwrap();

    let identity =
        Arc::new(CapabilityRequirementCollectionIdentity::new("consumer", "requirements").unwrap());
    let key = CapabilityKey::new(
        CapabilityDomain::ExtensionSignature,
        Some("frozen"),
        Some("semantic request"),
        &[],
        None,
        Some("postgresql"),
        Some("example_extension"),
    )
    .unwrap();
    let occurrence =
        CapabilityRequirementOccurrence::new(Arc::clone(&identity), 0, Arc::new(key)).unwrap();
    let requirements =
        CapabilityRequirementCollection::new(identity, vec![Arc::new(occurrence)]).unwrap();
    let reference = |kind, physical, owner| {
        Arc::new(ExtensionCatalogTypeReference::new(kind, None, Some(physical), owner).unwrap())
    };
    let cast = PostgreSQLCastIdentity::new(
        reference(
            ExtensionCatalogTypeReferenceKind::PostgresBuiltin,
            "text",
            None,
        ),
        reference(
            ExtensionCatalogTypeReferenceKind::ExtensionNative,
            "example_type",
            Some("example_extension"),
        ),
    )
    .unwrap();
    let scope = ExtensionCatalogLookupScope::new(
        ExtensionCatalogEntryFamily::Cast,
        _ExtensionCatalogLookupIdentity::PostgreSQLCastIdentity(Arc::new(cast)),
    )
    .unwrap();
    let selector = Arc::new(ExtensionSignatureRequirementSelector {
        scope: Arc::new(scope),
    });
    ExtensionSignatureRequirementSelectors::new(
        Arc::new(requirements),
        vec![Arc::new(
            ExtensionSignatureRequirementSelectorOccurrence::new(0, selector).unwrap(),
        )],
    )
    .unwrap();

    assert_eq!(
        selection.outcome,
        ExtensionCatalogSelectionOutcome::Selected
    );
    assert!(Arc::ptr_eq(
        selection.selected_catalog.as_ref().unwrap(),
        &artifact
    ));
    assert_eq!(artifact.canonical_bytes, before_bytes);
    assert_eq!(artifact.content_sha256, before_digest);
    assert_eq!(
        CapabilityInspectionFormat::CapabilityInspectionV1.value(),
        "pietto.capability-inspection.v1"
    );
}

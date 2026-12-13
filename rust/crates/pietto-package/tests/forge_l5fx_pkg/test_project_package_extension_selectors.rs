//! `tests/test_project_package_extension_selectors.py`: the schema-v3 selector sidecar's
//! private model (the adapter tests are in `pietto-capability`).

use std::sync::Arc;

use pietto_package::_project::package_manifest::{
    _normalize_package_manifest, PackageManifestCapabilityRequirements,
    PackageManifestExtensionSignatureSelectorOccurrence,
};
use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::capability_profiles::CapabilityRequirementCollectionIdentity;
use pietto_semantic::semantic::extension_catalog::{
    _ExtensionCatalogLookupIdentity, ExtensionCatalogEntryFamily, ExtensionCatalogLookupScope,
    ExtensionCatalogTypeReference, ExtensionCatalogTypeReferenceKind,
};
use pietto_semantic::semantic::extension_signature_requirements::ExtensionSignatureRequirementSelector;

use crate::forge::{self, FRAMES, selector_manifest};

/// tests/test_project_package_extension_selectors.py::test_manifest_model_and_schema_compatibility_are_exact
///
/// Field names: the exhaustive patterns below. Type-enforced parts (INDEX Q1):
/// `__slots__`/no `__dict__`; `occurrence.requirement_position = 1` (no `&mut` through the
/// shared `Arc`: E0594, `src/type_witnesses.rs`).
#[test]
fn test_manifest_model_and_schema_compatibility_are_exact() {
    let activation = forge::activation(".", "example", "root", "1.0.0", &"a".repeat(64));
    let normalize = |schema_version, requirements: Option<&[String]>| {
        let manifest = selector_manifest(schema_version, requirements, &[]).bytes();
        let result = _normalize_package_manifest(&activation, &manifest, FRAMES);
        assert!(result.manifest.is_some(), "{:?}", result.errors);
        result.manifest.unwrap()
    };
    let v1 = normalize(1, None);
    let v2 = normalize(2, Some(&[forge::default_requirement()]));
    let v3 = normalize(3, None);
    assert!(v1.capability_requirements.is_none());
    let v2_requirements = v2.capability_requirements.as_ref().unwrap();
    assert!(v2_requirements.extension_signature_selectors.is_empty());
    assert!(v3.capability_requirements.is_none());

    let key = Arc::new(
        CapabilityKey::new(
            CapabilityDomain::ExtensionSignature,
            None,
            Some("distance"),
            &[],
            None,
            Some("postgresql"),
            Some("vector"),
        )
        .unwrap(),
    );
    let reference = ExtensionCatalogTypeReference::new(
        ExtensionCatalogTypeReferenceKind::ExtensionNative,
        None,
        Some("vector"),
        Some("vector"),
    )
    .unwrap();
    let selector = Arc::new(ExtensionSignatureRequirementSelector {
        scope: Arc::new(
            ExtensionCatalogLookupScope::new(
                ExtensionCatalogEntryFamily::NativeType,
                _ExtensionCatalogLookupIdentity::ExtensionCatalogTypeReference(Arc::new(reference)),
            )
            .unwrap(),
        ),
    });
    let occurrence = Arc::new(PackageManifestExtensionSignatureSelectorOccurrence {
        requirement_position: 0,
        selector,
    });
    occurrence.__post_init__().unwrap();
    let declaration = PackageManifestCapabilityRequirements {
        identity: Arc::new(CapabilityRequirementCollectionIdentity::new("r", "n").unwrap()),
        keys: vec![key],
        extension_signature_selectors: vec![Arc::clone(&occurrence)],
    };
    declaration.__post_init__().unwrap();

    let PackageManifestExtensionSignatureSelectorOccurrence {
        requirement_position: _,
        selector: _,
    } = &*occurrence;
    let PackageManifestCapabilityRequirements {
        identity: _,
        keys: _,
        extension_signature_selectors,
    } = &declaration;
    let CapabilityKey {
        domain: _,
        subject: _,
        operation: _,
        operands: _,
        context: _,
        dialect: _,
        extension: _,
    } = &*declaration.keys[0];
    assert_eq!(*extension_signature_selectors, [occurrence]);
}

//! py: `tests/test_semantic_capability_catalog.py::test_profiles_composition_availability_and_package_ownership_are_closed`
//! (the manifest part; profiles: `pietto-semantic/tests/capability_tables.rs`, availability:
//! `pietto-capability/tests/capability_ownership.rs`): a package manifest declares capability
//! requirements and selectors, never profiles or availability.

use pietto_package::_project::package_manifest as manifest;

#[test]
fn manifests_carry_requirements_but_no_profile_authority() {
    let v2 = [
        "schema_version",
        "namespace",
        "name",
        "version",
        "assets",
        "dependencies",
        "capability_requirements",
    ];
    assert_eq!(manifest::_SCHEMA_V2_TOP_LEVEL_KEYS, v2);
    assert_eq!(manifest::_SCHEMA_V1_TOP_LEVEL_KEYS, &v2[..6]);
    assert_eq!(&manifest::_TOP_LEVEL_KEYS[..7], v2);
    assert_eq!(
        &manifest::_TOP_LEVEL_KEYS[7..],
        ["extension_signature_selectors"]
    );
    for key in [
        "profiles",
        "capability_profiles",
        "evaluated_targets",
        "target_profiles",
        "profile_availability",
        "profile_asset",
        "profile_assets",
        "catalog_availability",
        "catalog_selection",
    ] {
        assert!(!manifest::_TOP_LEVEL_KEYS.contains(&key), "{key}");
    }
    // The manifest reads only the requirement carriers of `capability_profiles`.
    let source = include_str!("../src/_project/package_manifest.rs");
    for symbol in [
        "CapabilityProfileSchemaVersion",
        "CapabilityProfileKind",
        "CapabilityProfileTargetKind",
        "CapabilityProfileIdentity",
        "CapabilityProfileReference",
        "CapabilityProfileTarget",
        "CapabilityProfileBaseOccurrence",
        "CapabilityProfileFactOccurrence",
        "StaticCapabilityProfile",
    ] {
        assert!(!source.contains(symbol), "{symbol}");
    }
}

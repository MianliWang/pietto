//! py: `tests/test_semantic_capability_catalog.py::test_profiles_composition_availability_and_package_ownership_are_closed`
//! (the availability part; the manifest part is `pietto-package/tests/manifest_capability_keys.rs`):
//! availability binds declared package requirements; it never consults an installed environment.

#[test]
fn availability_never_reads_installed_state() {
    let availability = include_str!("../src/_project/capability_availability.rs");
    assert!(!availability.to_lowercase().contains("installed"));
}

//! `tests/test_project_package_extension_selectors.py`: the loaded-package selector adapter.

use std::collections::BTreeMap;
use std::sync::Arc;

use pietto_capability::_project::package_capability_requirements::_package_capability_requirement_binding;
use pietto_capability::_project::package_extension_signature_selectors::_package_extension_signature_requirement_selectors;
use pietto_package::_project::package_load_plan::LoadedPackage;

use crate::forge::{
    self, Selector, assert_py_err, default_requirement, requirement, selector_manifest,
};

/// tests/test_project_package_extension_selectors.py::test_adapter_witnesses_v1_v2_and_v3_states
#[test]
fn test_adapter_witnesses_v1_v2_and_v3_states() {
    let root = forge::temp_dir("adapter-states");
    let manifests = [
        ("v1", selector_manifest(1, None, &[])),
        (
            "v2",
            selector_manifest(2, Some(&[default_requirement()]), &[]),
        ),
        (
            "v3-empty",
            selector_manifest(
                3,
                Some(&[requirement("logical_type", "distance", None, None)]),
                &[],
            ),
        ),
        (
            "v3-bound",
            selector_manifest(
                3,
                Some(&[default_requirement()]),
                &[Selector::new(0, "native_type").toml()],
            ),
        ),
    ];
    let loaded: BTreeMap<&str, LoadedPackage> = manifests
        .iter()
        .map(|(name, manifest)| {
            let digest = forge::write_package(&root, name, &manifest.bytes());
            let package = forge::load_root(&root, name, &digest);
            (*name, LoadedPackage::LoadedRootPackage(package))
        })
        .collect();
    let binding = |name| _package_capability_requirement_binding(&loaded[name]).unwrap();
    let selectors =
        |name, binding| _package_extension_signature_requirement_selectors(&loaded[name], binding);

    let v1_binding = binding("v1");
    let v2_binding = binding("v2");
    let empty_binding = binding("v3-empty").unwrap();
    let bound_binding = binding("v3-bound").unwrap();
    assert!(v1_binding.is_none());
    assert!(v2_binding.is_some());
    assert!(selectors("v1", v1_binding.as_ref()).unwrap().is_none());
    assert!(selectors("v2", v2_binding.as_ref()).unwrap().is_none());
    let empty = selectors("v3-empty", Some(&empty_binding))
        .unwrap()
        .unwrap();
    let bound = selectors("v3-bound", Some(&bound_binding))
        .unwrap()
        .unwrap();
    assert!(Arc::ptr_eq(
        &empty.requirements,
        &empty_binding.requirements
    ));
    assert!(empty.occurrences.is_empty());
    assert!(Arc::ptr_eq(
        &bound.requirements,
        &bound_binding.requirements
    ));
    let positions: Vec<_> = bound
        .occurrences
        .iter()
        .map(|o| o.requirement_position)
        .collect();
    assert_eq!(positions, [0]);
    assert_py_err!(
        selectors("v3-bound", v2_binding.as_ref()),
        ValueError,
        "exact package ownership"
    );
}

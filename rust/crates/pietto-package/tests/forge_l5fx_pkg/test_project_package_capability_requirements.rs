//! `tests/test_project_package_capability_requirements.py`: the package-owned requirement
//! declaration's private model (the binding tests are in `pietto-capability`).

use std::sync::Arc;

use pietto_package::_project::package_manifest::{
    PackageManifest, PackageManifestAsset, PackageManifestCapabilityRequirements,
};
use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::capability_profiles::CapabilityRequirementCollectionIdentity;

use crate::forge::{self, assert_py_err, hash_of, replace};

/// tests/test_project_package_capability_requirements.py::test_exact_private_model_reuses_existing_semantic_carriers
///
/// Field names and the absent `digest`: the exhaustive patterns below. Type-enforced parts
/// (INDEX Q1): `type(keys[0]) is CapabilityKey` and a `list` for `keys`
/// (`Vec<Arc<CapabilityKey>>`); `__slots__`/no `__dict__`; `declaration.keys = ()` (no `&mut`
/// through the shared `Arc`: E0594, `src/type_witnesses.rs`). `__all__ == ()` is a Python
/// namespace property.
#[test]
fn test_exact_private_model_reuses_existing_semantic_carriers() {
    let identity =
        Arc::new(CapabilityRequirementCollectionIdentity::new("exact.ns", "runtime").unwrap());
    let key = Arc::new(
        CapabilityKey::new(
            CapabilityDomain::LogicalType,
            Some("Int"),
            None,
            &[],
            None,
            None,
            None,
        )
        .unwrap(),
    );
    let declaration = Arc::new(
        replace!(
            PackageManifestCapabilityRequirements {
                identity: Arc::clone(&identity),
                keys: Vec::new(),
                extension_signature_selectors: Vec::new(),
            },
            keys = vec![Arc::clone(&key)],
        )
        .unwrap(),
    );
    let asset = Arc::new(PackageManifestAsset {
        kind: "module_source".to_owned(),
        path: "main.pietto".to_owned(),
    });
    let manifest = PackageManifest {
        schema_version: 2,
        namespace: "example".to_owned(),
        name: "root".to_owned(),
        version: "1.0.0".to_owned(),
        assets: vec![asset],
        dependencies: Vec::new(),
        capability_requirements: Some(Arc::clone(&declaration)),
    };
    manifest.__post_init__().unwrap();

    let PackageManifestCapabilityRequirements {
        identity: _,
        keys: _,
        extension_signature_selectors: _,
    } = &*declaration;
    let PackageManifest {
        schema_version: _,
        namespace: _,
        name: _,
        version: _,
        assets: _,
        dependencies: _,
        capability_requirements,
    } = &manifest;
    assert!(Arc::ptr_eq(
        capability_requirements.as_ref().unwrap(),
        &declaration
    ));
    assert!(Arc::ptr_eq(&declaration.identity, &identity));
    assert!(Arc::ptr_eq(&declaration.keys[0], &key));
    hash_of(&(&declaration, &manifest));
    assert_py_err!(
        replace!(*declaration, keys = forge::dup_first(&declaration.keys)),
        ValueError,
        "duplicates key 0"
    );
    assert_py_err!(
        replace!(manifest, schema_version = 1),
        ValueError,
        "version 1 forbids"
    );
    assert!(
        replace!(manifest, capability_requirements = None)
            .unwrap()
            .capability_requirements
            .is_none()
    );
}

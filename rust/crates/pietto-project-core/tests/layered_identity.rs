//! The layered owner, digest and vocabulary laws of `_project/module_package_neutral_identity`,
//! ported from the Python tests of `tests/test_project_package_neutral_identity_layering.py`
//! (deleted with the Python implementation, R-L5-1).

use std::panic::{AssertUnwindSafe, catch_unwind};

use pietto_project_core::_project::module_package_neutral_identity::{
    ProjectLayeredAssetKind, ProjectLayeredAvailability, ProjectLayeredDigestAlgorithm,
    ProjectLayeredLoaderReadiness, ProjectLayeredLoaderReadinessReason,
    ProjectLayeredOwnerIdentity, ProjectLayeredOwnerKind, ProjectLayeredSourceDigestIdentity,
};
use pyvalue::PyStr;

/// The panic message of `f`, which must panic.
fn refusal(f: impl FnOnce()) -> String {
    let payload = catch_unwind(AssertUnwindSafe(f)).expect_err("must refuse");
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            payload
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
        })
        .unwrap_or_default()
}

fn owner(
    kind: ProjectLayeredOwnerKind,
    namespace: &str,
    name: &str,
) -> ProjectLayeredOwnerIdentity {
    let value = ProjectLayeredOwnerIdentity {
        kind,
        namespace: namespace.to_owned(),
        name: PyStr::from(name),
    };
    value.__post_init__();
    value
}

fn digest(digest: &str, byte_count: i64) -> ProjectLayeredSourceDigestIdentity {
    let value = ProjectLayeredSourceDigestIdentity {
        algorithm: ProjectLayeredDigestAlgorithm::Sha256OpenedBytes,
        digest: digest.to_owned(),
        byte_count,
    };
    value.__post_init__();
    value
}

#[test]
fn layered_vocabulary_values_are_exact_and_ordered() {
    assert_eq!(
        ProjectLayeredOwnerKind::ALL
            .iter()
            .map(|m| m.value())
            .collect::<Vec<_>>(),
        ["local_project_root", "local_module"]
    );
    assert_eq!(
        ProjectLayeredAssetKind::ALL
            .iter()
            .map(|m| m.value())
            .collect::<Vec<_>>(),
        ["module_source", "nominal_declaration"]
    );
    assert_eq!(
        ProjectLayeredAvailability::ALL
            .iter()
            .map(|m| m.value())
            .collect::<Vec<_>>(),
        [
            "concrete",
            "unknown",
            "deferred",
            "blocked",
            "absent",
            "ambiguous"
        ]
    );
    assert_eq!(
        ProjectLayeredLoaderReadiness::ALL
            .iter()
            .map(|m| m.value())
            .collect::<Vec<_>>(),
        ["ready", "blocked"]
    );
    assert_eq!(
        ProjectLayeredLoaderReadinessReason::ALL
            .iter()
            .map(|m| m.value())
            .collect::<Vec<_>>(),
        ["trusted_local_source_resolved", "module_cycle_blocked"]
    );
    assert_eq!(
        ProjectLayeredDigestAlgorithm::ALL
            .iter()
            .map(|m| m.value())
            .collect::<Vec<_>>(),
        ["sha256_opened_bytes"]
    );
}

#[test]
fn owner_identity_rejects_a_package_namespace_and_a_named_project_root() {
    let root = owner(ProjectLayeredOwnerKind::LocalProjectRoot, "", "");
    assert_eq!(
        (root.namespace.as_str(), root.name.as_str()),
        ("", Some(""))
    );
    assert!(
        refusal(|| {
            owner(ProjectLayeredOwnerKind::LocalProjectRoot, "acme", "");
        })
        .contains("reserved empty local")
    );
    assert!(
        refusal(|| {
            owner(
                ProjectLayeredOwnerKind::LocalProjectRoot,
                "",
                "acme-package",
            );
        })
        .contains("must remain unnamed")
    );
    let new = ProjectLayeredOwnerIdentity::new(
        ProjectLayeredOwnerKind::LocalProjectRoot,
        &PyStr::from(""),
    );
    assert_eq!(*new, root);
}

#[test]
fn module_owner_identity_requires_an_exact_normalized_module_path() {
    let module = owner(ProjectLayeredOwnerKind::LocalModule, "", "lib/a.pietto");
    assert_eq!(module.name.as_str(), Some("lib/a.pietto"));
    for invalid in ["", "/abs.pietto", "../a.pietto", "a.txt", "a.pietto/"] {
        refusal(|| {
            owner(ProjectLayeredOwnerKind::LocalModule, "", invalid);
        });
    }
    assert_ne!(
        module,
        owner(ProjectLayeredOwnerKind::LocalModule, "", "lib/b.pietto")
    );
}

#[test]
fn source_digest_identity_requires_exact_lowercase_sha256_and_byte_count() {
    assert_eq!(digest(&"0".repeat(64), 0).byte_count, 0);
    for invalid in [
        "0".repeat(63),
        "0".repeat(65),
        "A".repeat(64),
        "g".repeat(64),
        String::new(),
    ] {
        assert!(
            refusal(|| {
                digest(&invalid, 1);
            })
            .contains("lowercase hexadecimal")
        );
    }
    assert!(
        refusal(|| {
            digest(&"0".repeat(64), -1);
        })
        .contains("non-negative")
    );
}

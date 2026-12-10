//! `tests/test_project_extension_selectors.py`: the selector sidecar's
//! binding refusals and the seven-field capability key.

use std::sync::Arc;

use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityRequirementCollection, CapabilityRequirementCollectionIdentity,
    CapabilityRequirementOccurrence,
};
use pietto_semantic::semantic::extension_catalog::{
    _ExtensionCatalogLookupIdentity as Identity, ExtensionCatalogEntryFamily as Family,
    ExtensionCatalogLookupScope, ExtensionCatalogTypeReference, ExtensionCatalogTypeReferenceKind,
    PostgreSQLCallableIdentity, PostgreSQLCastIdentity, PostgreSQLOperatorArity,
    PostgreSQLOperatorIdentity,
};
use pietto_semantic::semantic::extension_signature_requirements::{
    ExtensionSignatureRequirementSelector, ExtensionSignatureRequirementSelectorOccurrence,
    ExtensionSignatureRequirementSelectors,
};
use pyvalue::PyError;

use crate::{assert_py_err, forge};

/// `_key(name, dialect=..., extension=..., operation=..., operands=..., context=...)`.
fn key_with(
    name: &str,
    dialect: Option<&str>,
    extension: Option<&str>,
    operands: &[&str],
    context: Option<&str>,
    operation: &str,
) -> Arc<CapabilityKey> {
    Arc::new(
        CapabilityKey::new(
            CapabilityDomain::ExtensionSignature,
            Some(name),
            Some(operation),
            operands,
            context,
            dialect,
            extension,
        )
        .unwrap(),
    )
}

/// `_key(name)` with the defaults (`postgresql`, `example_extension`).
fn key(name: &str) -> Arc<CapabilityKey> {
    key_with(
        name,
        Some("postgresql"),
        Some("example_extension"),
        &[],
        None,
        "semantic request",
    )
}

/// `_requirements(*keys)`.
fn requirements(keys: &[Arc<CapabilityKey>]) -> Arc<CapabilityRequirementCollection> {
    let identity =
        Arc::new(CapabilityRequirementCollectionIdentity::new("consumer", "requirements").unwrap());
    let occurrences = (0_i64..)
        .zip(keys)
        .map(|(position, key)| {
            Arc::new(
                CapabilityRequirementOccurrence::new(identity.clone(), position, key.clone())
                    .unwrap(),
            )
        })
        .collect();
    Arc::new(CapabilityRequirementCollection::new(identity, occurrences).unwrap())
}

fn builtin() -> Arc<ExtensionCatalogTypeReference> {
    Arc::new(
        ExtensionCatalogTypeReference::new(
            ExtensionCatalogTypeReferenceKind::PostgresBuiltin,
            None,
            Some("text"),
            None,
        )
        .unwrap(),
    )
}

fn native(owner: &str) -> Arc<ExtensionCatalogTypeReference> {
    Arc::new(
        ExtensionCatalogTypeReference::new(
            ExtensionCatalogTypeReferenceKind::ExtensionNative,
            None,
            Some("example_type"),
            Some(owner),
        )
        .unwrap(),
    )
}

/// `_selector(family, owner=..., cast_native_source=...)` (`_scope`).
fn selector(
    family: Family,
    owner: &str,
    cast_native_source: bool,
) -> Arc<ExtensionSignatureRequirementSelector> {
    let identity = match family {
        Family::NativeType => Identity::ExtensionCatalogTypeReference(native(owner)),
        Family::ScalarFunction | Family::Aggregate => Identity::PostgreSQLCallableIdentity(
            Arc::new(PostgreSQLCallableIdentity::new("example_fn", vec![native(owner)]).unwrap()),
        ),
        Family::Operator => Identity::PostgreSQLOperatorIdentity(Arc::new(
            PostgreSQLOperatorIdentity::new(
                "##",
                PostgreSQLOperatorArity::Binary,
                vec![native(owner), builtin()],
            )
            .unwrap(),
        )),
        _ => {
            let (source, target) = if cast_native_source {
                (native(owner), builtin())
            } else {
                (builtin(), native(owner))
            };
            Identity::PostgreSQLCastIdentity(Arc::new(
                PostgreSQLCastIdentity::new(source, target).unwrap(),
            ))
        }
    };
    Arc::new(ExtensionSignatureRequirementSelector {
        scope: Arc::new(ExtensionCatalogLookupScope::new(family, identity).unwrap()),
    })
}

fn default_selector(family: Family) -> Arc<ExtensionSignatureRequirementSelector> {
    selector(family, "example_extension", false)
}

/// `_selector_occurrence(position, selector)`.
fn at(
    position: i64,
    selector: &Arc<ExtensionSignatureRequirementSelector>,
) -> Arc<ExtensionSignatureRequirementSelectorOccurrence> {
    Arc::new(
        ExtensionSignatureRequirementSelectorOccurrence::new(position, selector.clone()).unwrap(),
    )
}

fn sidecar(
    requirements: &Arc<CapabilityRequirementCollection>,
    occurrences: Vec<Arc<ExtensionSignatureRequirementSelectorOccurrence>>,
) -> Result<ExtensionSignatureRequirementSelectors, PyError> {
    ExtensionSignatureRequirementSelectors::new(requirements.clone(), occurrences)
}

/// tests/test_project_extension_selectors.py::test_capability_key_stays_exactly_seven_field_semantic_identity
///
/// The field set is an exhaustive struct pattern (no `family`, `release` or
/// `selector` field); `hash()` is the Rust `Hash`.
#[test]
fn test_capability_key_stays_exactly_seven_field_semantic_identity() {
    let make = |last: &str| {
        key_with(
            "semantic:subject",
            Some("postgresql"),
            Some("example_extension"),
            &["builtin:text", last],
            Some("cast:source->target"),
            "physical-looking|but-semantic",
        )
    };
    let (first, equal, changed) = (
        make("extension:example_extension:type"),
        make("extension:example_extension:type"),
        make("extension:example_extension:other"),
    );
    let CapabilityKey {
        domain: _,
        subject: _,
        operation: _,
        operands: _,
        context: _,
        dialect: _,
        extension: _,
    } = &*first;
    assert_eq!(first, equal);
    assert_eq!(forge::hash_of(&*first), forge::hash_of(&*equal));
    assert_ne!(first, changed);
}

/// tests/test_project_extension_selectors.py::test_selector_coverage_rejects_missing_duplicate_extra_and_foreign_positions
#[test]
fn test_selector_coverage_rejects_missing_duplicate_extra_and_foreign_positions() {
    let first = default_selector(Family::NativeType);
    let second = default_selector(Family::ScalarFunction);
    let requirements = requirements(&[key("first"), key("second")]);
    assert_py_err!(
        sidecar(&requirements, vec![at(0, &first)]),
        ValueError,
        "cover each requirement exactly once"
    );
    assert_py_err!(
        sidecar(
            &requirements,
            vec![at(0, &first), at(0, &first), at(1, &second)]
        ),
        ValueError,
        "cover each requirement exactly once"
    );
    assert_py_err!(
        sidecar(
            &requirements,
            vec![at(0, &first), at(1, &second), at(2, &second)]
        ),
        ValueError,
        "resolve a requirement"
    );
    let logical = Arc::new(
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
    let non_extension = self::requirements(&[logical]);
    assert!(
        sidecar(&non_extension, vec![])
            .unwrap()
            .occurrences
            .is_empty()
    );
    assert_py_err!(
        sidecar(&non_extension, vec![at(0, &first)]),
        ValueError,
        "EXTENSION_SIGNATURE requirement"
    );
}

/// tests/test_project_extension_selectors.py::test_selector_bound_requirement_requires_mapped_dialect_and_extension
#[test]
fn test_selector_bound_requirement_requires_mapped_dialect_and_extension() {
    let selector = default_selector(Family::NativeType);
    let no_dialect = requirements(&[key_with(
        "no-dialect",
        None,
        None,
        &[],
        None,
        "semantic request",
    )]);
    assert_py_err!(
        sidecar(&no_dialect, vec![at(0, &selector)]),
        ValueError,
        "requires a dialect"
    );
    let no_extension = requirements(&[key_with(
        "no-extension",
        Some("postgresql"),
        None,
        &[],
        None,
        "semantic request",
    )]);
    assert_py_err!(
        sidecar(&no_extension, vec![at(0, &selector)]),
        ValueError,
        "requires an extension"
    );
}

/// tests/test_project_extension_selectors.py::test_selector_binding_rejects_every_unmapped_dialect_without_normalization
#[test]
fn test_selector_binding_rejects_every_unmapped_dialect_without_normalization() {
    for dialect in [
        "PostgreSQL",
        "POSTGRESQL",
        "postgres",
        " postgresql ",
        "postgresql ",
    ] {
        let requirements = requirements(&[key_with(
            "unmapped",
            Some(dialect),
            Some("example_extension"),
            &[],
            None,
            "semantic request",
        )]);
        assert_py_err!(
            sidecar(&requirements, vec![at(0, &default_selector(Family::Cast))]),
            ValueError,
            "no dialect-family bridge"
        );
    }
}

/// tests/test_project_extension_selectors.py::test_extension_native_owner_must_match_bound_key_extension
#[test]
fn test_extension_native_owner_must_match_bound_key_extension() {
    let requirements = requirements(&[key("owner")]);
    for (family, cast_native_source) in [
        (Family::NativeType, false),
        (Family::ScalarFunction, false),
        (Family::Aggregate, false),
        (Family::Operator, false),
        (Family::Cast, false),
        (Family::Cast, true),
    ] {
        assert_py_err!(
            sidecar(
                &requirements,
                vec![at(0, &selector(family, "foreign", cast_native_source))]
            ),
            ValueError,
            "type owner must match"
        );
    }
}

/// tests/test_project_extension_selectors.py::test_selector_carriers_are_private_frozen_slotted_and_packaged
///
/// Type-enforced (Q1): frozen/slots (`sidecar.occurrences = ()` has no `&mut`
/// through the shared value); `__all__`, the package attributes and
/// `scripts/package_smoke.py` are Python module surface. The valid sidecar is
/// ported.
#[test]
fn test_selector_carriers_are_private_frozen_slotted_and_packaged() {
    let requirements = requirements(&[key("immutable")]);
    let sidecar =
        Arc::new(sidecar(&requirements, vec![at(0, &default_selector(Family::Cast))]).unwrap());
    let ExtensionSignatureRequirementSelectors {
        requirements: _,
        occurrences,
    } = &*sidecar;
    assert_eq!(occurrences.len(), 1);
}

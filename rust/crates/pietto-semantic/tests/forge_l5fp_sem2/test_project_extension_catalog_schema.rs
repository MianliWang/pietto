//! `tests/test_project_extension_catalog_schema.py`: catalog identity,
//! target, provenance and metadata refusals. Non-`str` texts, a `bool`
//! position, unordered containers, a `str` schema version, `object()` or a
//! profile target for the catalog/target and frozen assignment are
//! type-enforced (Q1): `String`, `i64`, `Vec<Arc<_>>`,
//! `ExtensionCatalogSchemaVersion`, `Arc<ExtensionCatalogReference>`,
//! `Arc<ExtensionCatalogTarget>`, `Arc`.

use std::sync::Arc;

use pietto_semantic::semantic::capability_profiles::CapabilityProfileTarget;
use pietto_semantic::semantic::extension_catalog::{
    ExtensionCatalogIdentity as Identity, ExtensionCatalogMetadata as Metadata,
    ExtensionCatalogReference as Reference,
    ExtensionCatalogSchemaVersion::{self, ExtensionCatalogV1},
    ExtensionCatalogSourceOccurrence as Occurrence, ExtensionCatalogSourceProvenance as Provenance,
    ExtensionCatalogTarget as Target,
};

use super::common::{assert_extension_signature_predecessor_posture, synthetic_extension_key};
use crate::{assert_py_err, replace};

fn reference() -> Arc<Reference> {
    let identity = Arc::new(Identity::new("org.example.catalogs", "vector").unwrap());
    Arc::new(Reference::new(identity, "catalog release 1").unwrap())
}

fn target() -> Arc<Target> {
    Arc::new(
        Target::new(
            "PostgreSQL",
            "17.4 vendor build",
            "example_extension",
            "extension release 2",
        )
        .unwrap(),
    )
}

fn provenance(locator: &str) -> Result<Provenance, pyvalue::PyError> {
    Provenance::new(
        "example/upstream",
        "refs/tags/release-2",
        locator,
        "Curated from the upstream declaration without execution",
    )
}

const LOCATOR: &str = "sql/example--2.sql:declaration-7";

/// tests/test_project_extension_catalog_schema.py::test_schema_identity_reference_and_target_shapes_are_exact
///
/// Field tuples and the forbidden attributes are exhaustive patterns; each
/// `replace(target, field=...)` forge differs from the original.
#[test]
fn test_schema_identity_reference_and_target_shapes_are_exact() {
    assert_eq!(ExtensionCatalogSchemaVersion::ALL, [ExtensionCatalogV1]);
    assert_eq!(ExtensionCatalogV1.value(), "pietto.extension-catalog.v1");
    let Identity {
        namespace: _,
        name: _,
    } = &*reference().identity;
    let Reference {
        identity: _,
        release: _,
    } = &*reference();
    let target = target();
    let Target {
        database_family: _,
        database_release: _,
        extension_identity: _,
        extension_release: _,
    } = &*target;
    let CapabilityProfileTarget {
        kind: _,
        family: _,
        release: _,
        extension_identity: _,
        extension_release: _,
    } = &*super::common::target(
        pietto_semantic::semantic::capability_profiles::CapabilityProfileTargetKind::Database,
        "r",
    );
    let reference = reference();
    assert_ne!(reference.release, target.database_release);
    assert_ne!(reference.release, target.extension_release);
    let forged = [
        replace!(*target, database_family = "postgresql".to_owned()),
        replace!(*target, database_release = "17.5 vendor build".to_owned()),
        replace!(*target, extension_identity = "other_extension".to_owned()),
        replace!(
            *target,
            extension_release = "extension release 3".to_owned()
        ),
    ];
    for forged in forged {
        assert_ne!(*forged.unwrap(), *target);
    }
}

/// tests/test_project_extension_catalog_schema.py::test_every_text_dimension_is_exact_nonblank_and_unnormalized
///
/// `""` and `" \t\n"` run for every dimension (constructors and the
/// `replace(...)` forges of the target and provenance); `None`, `1`,
/// `b"text"` and the `str` subclass are type-enforced (`String`).
#[test]
fn test_every_text_dimension_is_exact_nonblank_and_unnormalized() {
    let (composed, decomposed) = ("Caf\u{e9}", "Cafe\u{301}");
    let identity = Arc::new(Identity::new(" Namespace ", composed).unwrap());
    let reference = Reference::new(identity.clone(), " release RC ").unwrap();
    let target = Target::new(" PostgreSQL ", " 17 RC ", " Example_Extension ", " 2 RC ").unwrap();
    let provenance = Provenance::new(
        " Upstream/Repo ",
        " Revision ",
        " path/\u{c9}.sql:7 ",
        " Curated exactly ",
    )
    .unwrap();
    assert_eq!(
        (identity.namespace.as_str(), identity.name.as_str()),
        (" Namespace ", composed)
    );
    assert_eq!(reference.release, " release RC ");
    assert_eq!(
        [
            &target.database_family,
            &target.database_release,
            &target.extension_identity,
            &target.extension_release
        ],
        [" PostgreSQL ", " 17 RC ", " Example_Extension ", " 2 RC "]
    );
    assert_eq!(
        [
            &provenance.source_authority,
            &provenance.source_revision,
            &provenance.source_locator,
            &provenance.curation
        ],
        [
            " Upstream/Repo ",
            " Revision ",
            " path/\u{c9}.sql:7 ",
            " Curated exactly "
        ]
    );
    assert_ne!(*identity, Identity::new(" Namespace ", decomposed).unwrap());
    assert_ne!(*identity, Identity::new(" namespace ", composed).unwrap());
    assert_ne!(
        *replace!(
            target,
            extension_identity = " example_extension ".to_owned()
        )
        .unwrap(),
        target
    );
    let url = "https://example.test/upstream/catalog.sql";
    assert_eq!(provenance_locator(url), url);
    for absolute in [
        // No home directory (/home/<name>, C:\Users\<name>): scripts/privacy_scan.py refuses one.
        "/srv/data/catalog.sql",
        r"C:\data\catalog.sql",
        r"\\server\share\catalog.sql",
        r"\rooted\catalog.sql",
    ] {
        assert_py_err!(self::provenance(absolute), ValueError, "host absolute path");
    }
    for invalid in ["", " \t\n"] {
        assert_py_err!(
            Identity::new(invalid, "name"),
            ValueError,
            "exact nonblank text"
        );
        assert_py_err!(
            Reference::new(identity.clone(), invalid),
            ValueError,
            "exact nonblank text"
        );
        assert_py_err!(
            replace!(target, database_release = invalid.to_owned()),
            ValueError,
            "exact nonblank text"
        );
        assert_py_err!(
            replace!(provenance, source_locator = invalid.to_owned()),
            ValueError,
            "exact nonblank text"
        );
    }
}

fn provenance_locator(locator: &str) -> String {
    provenance(locator).unwrap().source_locator
}

/// tests/test_project_extension_catalog_schema.py::test_source_provenance_and_occurrences_preserve_complete_ordered_authority
///
/// The `True` position and the set/dict containers are type-enforced
/// (`i64`, `Vec<Arc<ExtensionCatalogSourceOccurrence>>`).
#[test]
fn test_source_provenance_and_occurrences_preserve_complete_ordered_authority() {
    let owner = reference();
    let provenance = Arc::new(provenance(LOCATOR).unwrap());
    let occurrence = |owner: &Arc<Reference>, position| {
        Arc::new(Occurrence::new(owner.clone(), position, provenance.clone()).unwrap())
    };
    let (first, second) = (occurrence(&owner, 0), occurrence(&owner, 1));
    let metadata =
        |occurrences| Metadata::new(ExtensionCatalogV1, owner.clone(), target(), occurrences);
    let built = metadata(vec![first.clone(), second.clone()]).unwrap();
    let Provenance {
        source_authority: _,
        source_revision: _,
        source_locator: _,
        curation: _,
    } = &*provenance;
    let Occurrence {
        owner: _,
        position: _,
        provenance: _,
    } = &*first;
    assert_eq!(built.source_occurrences, [first.clone(), second.clone()]);
    assert!(
        built
            .source_occurrences
            .iter()
            .all(|item| Arc::ptr_eq(&item.provenance, &provenance)
                && Arc::ptr_eq(&item.owner, &owner))
    );
    assert!(metadata(vec![]).unwrap().source_occurrences.is_empty());
    assert_py_err!(
        metadata(vec![second, first]),
        ValueError,
        "dense and source ordered"
    );
    assert_py_err!(
        metadata(vec![occurrence(&owner, 2)]),
        ValueError,
        "dense and source ordered"
    );
    let equal_foreign_owner = reference();
    assert!(*equal_foreign_owner == *owner && !Arc::ptr_eq(&equal_foreign_owner, &owner));
    let reconstructed = metadata(vec![occurrence(&equal_foreign_owner, 0)]).unwrap();
    assert_eq!(reconstructed.source_occurrences[0].owner, owner);
    assert!(Arc::ptr_eq(
        &reconstructed.source_occurrences[0].owner,
        &equal_foreign_owner
    ));
}

/// tests/test_project_extension_catalog_schema.py::test_metadata_is_exact_immutable_private_and_not_a_populated_catalog
///
/// Type-enforced (Q1): frozen `metadata.catalog = ...` (`Arc`), the `"v1"`
/// version, the `object()` catalog and the profile-target class; the field
/// tuple and the absent `entries`/`complete`/... are the exhaustive pattern.
#[test]
fn test_metadata_is_exact_immutable_private_and_not_a_populated_catalog() {
    let metadata = Metadata::new(ExtensionCatalogV1, reference(), target(), vec![]).unwrap();
    let Metadata {
        schema_version: _,
        catalog: _,
        target: _,
        source_occurrences: _,
    } = &metadata;
}

/// tests/test_project_extension_catalog_schema.py::test_capability_provider_profile_inspection_and_corpus_are_unchanged
///
/// `inspect.signature` pins of `check_package_capability_requirements` and
/// `build_package_capability_checking_matrix` are Python surface (no Rust image).
#[test]
fn test_capability_provider_profile_inspection_and_corpus_are_unchanged() {
    assert_extension_signature_predecessor_posture(&synthetic_extension_key(
        Some("postgresql"),
        Some("synthetic_extension"),
    ));
}

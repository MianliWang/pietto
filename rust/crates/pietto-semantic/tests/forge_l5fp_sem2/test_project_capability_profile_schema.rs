//! `tests/test_project_capability_profile_schema.py`: profile schema
//! carriers' refusals.

use std::sync::Arc;

use pietto_semantic::semantic::capability_facts::{CapabilityKey, CapabilitySupport};
use pietto_semantic::semantic::capability_lookup::{CapabilityLookupResult, lookup_capability};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileBaseOccurrence as BaseOccurrence,
    CapabilityProfileFactOccurrence as FactOccurrence, CapabilityProfileIdentity,
    CapabilityProfileKind as Kind, CapabilityProfileReference,
    CapabilityProfileSchemaVersion::ProfileV1, CapabilityProfileTarget,
    CapabilityProfileTargetKind as TargetKind, CapabilityRequirementCollection,
    CapabilityRequirementCollectionIdentity, CapabilityRequirementOccurrence,
    StaticCapabilityProfile,
};
use pyvalue::PyError;

use super::common::{reference, signature_key, target, test_fact};
use crate::assert_py_err;

const SELF_REL: &str = "tests/test_project_capability_profile_schema.py";

fn database_target() -> Arc<CapabilityProfileTarget> {
    target(TargetKind::Database, "16.2 (Debian 16.2-1)")
}

fn extension_target(release: &str) -> Arc<CapabilityProfileTarget> {
    Arc::new(
        CapabilityProfileTarget::new(
            TargetKind::Extension,
            "PostgreSQL",
            "16.2",
            Some("PostGIS"),
            Some(release),
        )
        .unwrap(),
    )
}

fn profile(
    owner: &Arc<CapabilityProfileReference>,
    target: Arc<CapabilityProfileTarget>,
    kind: Kind,
    bases: Vec<BaseOccurrence>,
    facts: Vec<FactOccurrence>,
) -> Result<StaticCapabilityProfile, PyError> {
    StaticCapabilityProfile::new(
        ProfileV1,
        owner.clone(),
        target,
        kind,
        bases.into_iter().map(Arc::new).collect(),
        facts.into_iter().map(Arc::new).collect(),
    )
}

fn requirement_identity(
    namespace: &str,
    name: &str,
) -> Arc<CapabilityRequirementCollectionIdentity> {
    Arc::new(CapabilityRequirementCollectionIdentity::new(namespace, name).unwrap())
}

/// tests/test_project_capability_profile_schema.py::test_profile_schema_identity_release_and_exact_text_are_distinct
#[test]
fn test_profile_schema_identity_release_and_exact_text_are_distinct() {
    let composed = "Caf\u{e9}";
    let decomposed = "Cafe\u{301}";
    let identity = Arc::new(CapabilityProfileIdentity::new(" Exact.Namespace ", composed).unwrap());
    let other = CapabilityProfileIdentity::new(" Exact.Namespace ", decomposed).unwrap();
    let reference = CapabilityProfileReference::new(identity.clone(), "release 01+vendor").unwrap();
    assert_eq!(identity.namespace, " Exact.Namespace ");
    assert_eq!(identity.name, composed);
    assert_ne!(*identity, other);
    assert!(Arc::ptr_eq(&reference.identity, &identity));
    assert_eq!(reference.release, "release 01+vendor");
    assert_eq!(ProfileV1.value(), "pietto.capability-profile.v1");
    assert_ne!(reference.release, ProfileV1.value());
    assert_py_err!(
        CapabilityProfileIdentity::new("   ", "name"),
        ValueError,
        "nonblank"
    );
    assert_py_err!(
        CapabilityProfileReference::new(identity, "\t"),
        ValueError,
        "nonblank"
    );
}

/// tests/test_project_capability_profile_schema.py::test_target_identity_separates_database_and_extension_releases
///
/// `not hasattr(database, "installed"/"connection")` is the exhaustive pattern.
#[test]
fn test_target_identity_separates_database_and_extension_releases() {
    let database = database_target();
    let extension = extension_target("3.4.1 vendor release");
    assert_eq!(database.release, "16.2 (Debian 16.2-1)");
    assert_eq!(
        (
            database.extension_identity.as_deref(),
            database.extension_release.as_deref()
        ),
        (None, None)
    );
    assert_eq!(extension.family, database.family);
    assert_ne!(
        Some(extension.release.as_str()),
        extension.extension_release.as_deref()
    );
    assert_eq!(extension.extension_identity.as_deref(), Some("PostGIS"));
    let CapabilityProfileTarget {
        kind: _,
        family: _,
        release: _,
        extension_identity: _,
        extension_release: _,
    } = &*database;
    assert_py_err!(
        CapabilityProfileTarget::new(
            TargetKind::Database,
            "PostgreSQL",
            "16",
            Some("PostGIS"),
            Some("3")
        ),
        ValueError,
        "forbid extension"
    );
    assert_py_err!(
        CapabilityProfileTarget::new(
            TargetKind::Extension,
            "PostgreSQL",
            "16",
            Some("PostGIS"),
            None
        ),
        ValueError,
        "require exact extension"
    );
}

/// tests/test_project_capability_profile_schema.py::test_base_and_overlay_profiles_retain_exact_base_declaration_authority
#[test]
fn test_base_and_overlay_profiles_retain_exact_base_declaration_authority() {
    let base_reference = reference("postgresql-base", "2026.08 vendor build");
    let base = profile(
        &base_reference,
        database_target(),
        Kind::Base,
        vec![],
        vec![],
    )
    .unwrap();
    let overlay_reference = reference("postgis-overlay", "3.4.1");
    let base_occurrence =
        BaseOccurrence::new(overlay_reference.clone(), 0, base_reference.clone()).unwrap();
    let overlay = profile(
        &overlay_reference,
        extension_target("3.4.1"),
        Kind::Overlay,
        vec![base_occurrence.clone()],
        vec![],
    )
    .unwrap();
    assert!(base.base_occurrences.is_empty());
    assert_eq!(overlay.base_occurrences, [Arc::new(base_occurrence)]);
    assert!(Arc::ptr_eq(
        &overlay.base_occurrences[0].owner,
        &overlay_reference
    ));
    assert!(Arc::ptr_eq(
        &overlay.base_occurrences[0].base,
        &base_reference
    ));
    let self_base =
        BaseOccurrence::new(overlay_reference.clone(), 0, overlay_reference.clone()).unwrap();
    let self_profile = profile(
        &overlay_reference,
        overlay.target.clone(),
        Kind::Overlay,
        vec![self_base.clone()],
        vec![],
    )
    .unwrap();
    assert_eq!(self_profile.base_occurrences, [Arc::new(self_base)]);
    assert_py_err!(
        profile(
            &base_reference,
            base.target.clone(),
            Kind::Base,
            vec![
                BaseOccurrence::new(base_reference.clone(), 0, overlay_reference.clone()).unwrap()
            ],
            vec![],
        ),
        ValueError,
        "BASE.*forbid"
    );
    assert_py_err!(
        profile(
            &overlay_reference,
            overlay.target.clone(),
            Kind::Overlay,
            vec![],
            vec![]
        ),
        ValueError,
        "require one exact base"
    );
    let duplicate_bases = vec![
        BaseOccurrence::new(overlay_reference.clone(), 0, base_reference.clone()).unwrap(),
        BaseOccurrence::new(overlay_reference.clone(), 1, base_reference.clone()).unwrap(),
    ];
    assert_py_err!(
        profile(
            &overlay_reference,
            overlay.target.clone(),
            Kind::Overlay,
            duplicate_bases,
            vec![]
        ),
        ValueError,
        "position 1 duplicates position 0"
    );
}

/// tests/test_project_capability_profile_schema.py::test_profile_occurrences_preserve_order_duplicates_and_key_local_conflicts
#[test]
fn test_profile_occurrences_preserve_order_duplicates_and_key_local_conflicts() {
    let owner = reference("postgresql-base", "2026.08 vendor build");
    let key = signature_key("feature", &["Int"], Some("expression"), None);
    let supported = test_fact(
        key.clone(),
        CapabilitySupport::Supported,
        SELF_REL,
        "supported",
    );
    let unsupported = test_fact(
        key.clone(),
        CapabilitySupport::ExplicitlyUnsupported,
        SELF_REL,
        "unsupported",
    );
    let occurrences = vec![
        FactOccurrence::new(owner.clone(), 0, supported.clone()).unwrap(),
        FactOccurrence::new(owner.clone(), 1, unsupported.clone()).unwrap(),
    ];
    let built = profile(
        &owner,
        database_target(),
        Kind::Base,
        vec![],
        occurrences.clone(),
    )
    .unwrap();
    assert_eq!(
        built.capability_occurrences,
        occurrences
            .iter()
            .cloned()
            .map(Arc::new)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        built
            .capability_occurrences
            .iter()
            .map(|item| item.fact.support)
            .collect::<Vec<_>>(),
        [
            CapabilitySupport::Supported,
            CapabilitySupport::ExplicitlyUnsupported
        ]
    );
    assert!(matches!(
        lookup_capability(&key, &[supported.clone(), unsupported], true, None).unwrap(),
        CapabilityLookupResult::Conflict(_)
    ));
    let duplicate = FactOccurrence::new(owner.clone(), 1, supported.clone()).unwrap();
    assert_py_err!(
        profile(
            &owner,
            database_target(),
            Kind::Base,
            vec![],
            vec![occurrences[0].clone(), duplicate]
        ),
        ValueError,
        "position 1 duplicates position 0"
    );
    let foreign_owner = reference("postgresql-base", "2026.08 vendor build");
    assert_py_err!(
        profile(
            &owner,
            database_target(),
            Kind::Base,
            vec![],
            vec![FactOccurrence::new(foreign_owner, 0, supported).unwrap()]
        ),
        ValueError,
        "exact owner authority"
    );
}

/// tests/test_project_capability_profile_schema.py::test_requirement_collection_is_ordered_exact_positive_conjunction_data
///
/// The field tuples are exhaustive patterns.
#[test]
fn test_requirement_collection_is_ordered_exact_positive_conjunction_data() {
    let identity = requirement_identity("consumer", "compiler");
    let exact = signature_key("Feature", &["Int"], Some("expression"), None);
    let case_distinct = signature_key("feature", &["Int"], Some("expression"), None);
    let dialect_distinct =
        signature_key("Feature", &["Int"], Some("expression"), Some("postgresql"));
    let occurrence = |position, key: &Arc<CapabilityKey>| {
        Arc::new(
            CapabilityRequirementOccurrence::new(identity.clone(), position, key.clone()).unwrap(),
        )
    };
    let occurrences = vec![
        occurrence(0, &exact),
        occurrence(1, &case_distinct),
        occurrence(2, &dialect_distinct),
    ];
    let requirements =
        CapabilityRequirementCollection::new(identity.clone(), occurrences.clone()).unwrap();
    assert_eq!(requirements.occurrences, occurrences);
    assert_eq!(
        requirements
            .occurrences
            .iter()
            .map(|item| item.key.clone())
            .collect::<Vec<_>>(),
        [exact.clone(), case_distinct, dialect_distinct]
    );
    assert!(
        CapabilityRequirementCollection::new(identity.clone(), vec![])
            .unwrap()
            .occurrences
            .is_empty()
    );
    let CapabilityRequirementOccurrence {
        owner: _,
        position: _,
        key: _,
    } = &*occurrences[0];
    let CapabilityRequirementCollection {
        identity: _,
        occurrences: _,
    } = &requirements;
    assert_py_err!(
        CapabilityRequirementCollection::new(
            identity.clone(),
            vec![occurrence(0, &exact), occurrence(1, &exact)]
        ),
        ValueError,
        "position 1 duplicates position 0"
    );
    let foreign = requirement_identity("consumer", "compiler");
    assert_py_err!(
        CapabilityRequirementCollection::new(
            identity,
            vec![Arc::new(
                CapabilityRequirementOccurrence::new(foreign, 0, exact).unwrap()
            )]
        ),
        ValueError,
        "exact owner authority"
    );
}

/// tests/test_project_capability_profile_schema.py::test_dense_occurrence_positions_and_exact_types_fail_closed
///
/// The `(object(),)` occurrence is type-enforced (Q1: `Vec<Arc<CapabilityRequirementOccurrence>>`).
#[test]
fn test_dense_occurrence_positions_and_exact_types_fail_closed() {
    let owner = reference("postgresql-base", "2026.08 vendor build");
    let key = signature_key("feature", &["Int"], Some("expression"), None);
    let fact = test_fact(key.clone(), CapabilitySupport::Supported, SELF_REL, "one");
    assert_py_err!(
        profile(
            &owner,
            database_target(),
            Kind::Base,
            vec![],
            vec![FactOccurrence::new(owner.clone(), 1, fact).unwrap()]
        ),
        ValueError,
        "dense and source ordered"
    );
    let requirement_owner = requirement_identity("n", "r");
    assert_py_err!(
        CapabilityRequirementCollection::new(
            requirement_owner.clone(),
            vec![Arc::new(
                CapabilityRequirementOccurrence::new(requirement_owner, 2, key).unwrap()
            )]
        ),
        ValueError,
        "dense and source ordered"
    );
}

/// tests/test_project_capability_profile_schema.py::test_profile_schema_is_private_frozen_slotted_and_not_publicly_wired
///
/// Type-enforced (Q1): dataclass/slots/frozen are `Arc<T>` sharing with no
/// `__dict__`; `identity.name = "other"` cannot compile through `Arc`.
/// `__all__` and the `pietto`/`pietto.semantic` attribute checks are Python
/// module surface (no Rust image). The carriers' field sets are exhaustive patterns.
#[test]
fn test_profile_schema_is_private_frozen_slotted_and_not_publicly_wired() {
    let identity = Arc::new(CapabilityProfileIdentity::new("n", "p").unwrap());
    let CapabilityProfileIdentity {
        namespace: _,
        name: _,
    } = &*identity;
    let CapabilityProfileReference {
        identity: _,
        release: _,
    } = &*reference("p", "r");
    let StaticCapabilityProfile {
        schema_version: _,
        profile: _,
        target: _,
        kind: _,
        base_occurrences: _,
        capability_occurrences: _,
    } = &profile(
        &reference("p", "r"),
        database_target(),
        Kind::Base,
        vec![],
        vec![],
    )
    .unwrap();
}

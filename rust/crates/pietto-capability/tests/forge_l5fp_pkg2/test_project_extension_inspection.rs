//! `tests/test_project_extension_inspection.py`: the extension-catalog inspection fact set over
//! the two production catalogs (`_production_context`).

use std::sync::Arc;

use pietto_capability::_project::capability_inspection::CapabilityInspectionFormat;
use pietto_capability::_project::extension_catalog_availability::{
    DeclaredExtensionCatalogAvailability, ExtensionCatalogAvailabilityDeclaration,
    ExtensionCatalogAvailabilityOwner, select_extension_catalog,
};
use pietto_capability::_project::extension_catalog_inspection::{
    ExtensionCatalogInspection, ExtensionCatalogInspectionFactSet,
    build_extension_catalog_inspection,
};
use pietto_capability::_project::extension_signature_provider::ExtensionSignatureProviderContext;
use pietto_semantic::semantic::capability_profiles::{
    CapabilityRequirementCollection, CapabilityRequirementCollectionIdentity,
    CapabilityRequirementOccurrence,
};
use pietto_semantic::semantic::extension_catalog as ec;
use pietto_semantic::semantic::extension_catalog_pg_trgm::{
    _build_pg_trgm_catalog, PG_TRGM_V16_POSTGRESQL18_CATALOG,
};
use pietto_semantic::semantic::extension_catalog_pgvector::{
    _build_pgvector_catalog, PGVECTOR_V086_POSTGRESQL18_CATALOG,
};

use crate::forge::assert_py_err;
use crate::forge_l5fp_pkg2::common;

const SOURCE: &str = include_str!("../../src/_project/extension_catalog_inspection.rs");
const CAPABILITY_INSPECTION: &str = include_str!("../../src/_project/capability_inspection.rs");
const PACKAGE_INSPECTION: &str =
    include_str!("../../../pietto-package/src/_project/package_inspection.rs");

/// `_native(name, owner)`.
fn native(name: &str, owner: &str) -> Arc<ec::ExtensionCatalogTypeReference> {
    Arc::new(
        ec::ExtensionCatalogTypeReference::new(
            ec::ExtensionCatalogTypeReferenceKind::ExtensionNative,
            None,
            Some(name),
            Some(owner),
        )
        .unwrap(),
    )
}

/// `_scalar_scope(name, *inputs)`.
fn scalar_scope(
    name: &str,
    inputs: &[&Arc<ec::ExtensionCatalogTypeReference>],
) -> Arc<ec::ExtensionCatalogLookupScope> {
    let identity = ec::PostgreSQLCallableIdentity::new(
        name,
        inputs.iter().map(|input| Arc::clone(input)).collect(),
    )
    .unwrap();
    Arc::new(
        ec::ExtensionCatalogLookupScope::new(
            ec::ExtensionCatalogEntryFamily::ScalarFunction,
            ec::_ExtensionCatalogLookupIdentity::PostgreSQLCallableIdentity(Arc::new(identity)),
        )
        .unwrap(),
    )
}

/// `_production_context(rebuild=...)`: pgvector and pg_trgm declared by the compiler, four
/// selector-bound requirements.
fn production_context(rebuild: bool) -> Arc<ExtensionSignatureProviderContext> {
    let (pgvector, pg_trgm) = if rebuild {
        (_build_pgvector_catalog(), _build_pg_trgm_catalog())
    } else {
        (
            Arc::clone(&PGVECTOR_V086_POSTGRESQL18_CATALOG),
            Arc::clone(&PG_TRGM_V16_POSTGRESQL18_CATALOG),
        )
    };
    let availability = Arc::new(
        DeclaredExtensionCatalogAvailability::new(
            [&pgvector, &pg_trgm]
                .into_iter()
                .enumerate()
                .map(|(position, catalog)| {
                    Arc::new(
                        ExtensionCatalogAvailabilityDeclaration::new(
                            ExtensionCatalogAvailabilityOwner::Compiler,
                            position as i64,
                            Arc::clone(catalog),
                            None,
                        )
                        .unwrap(),
                    )
                })
                .collect(),
        )
        .unwrap(),
    );
    let vector_selection =
        select_extension_catalog(&availability, &pgvector.metadata.target, None).unwrap();
    let trgm_selection =
        select_extension_catalog(&availability, &pg_trgm.metadata.target, None).unwrap();
    let identity = Arc::new(
        CapabilityRequirementCollectionIdentity::new("consumer", "production-golden").unwrap(),
    );
    let keys = [
        common::extension_key("pgvector direct", "vector"),
        common::extension_key("pg_trgm direct", "pg_trgm"),
        common::extension_key("pg_trgm unmodeled", "pg_trgm"),
        common::extension_key("pg_trgm support", "pg_trgm"),
    ];
    let requirements = Arc::new(
        CapabilityRequirementCollection::new(
            Arc::clone(&identity),
            keys.into_iter()
                .enumerate()
                .map(|(position, key)| {
                    Arc::new(
                        CapabilityRequirementOccurrence::new(
                            Arc::clone(&identity),
                            position as i64,
                            key,
                        )
                        .unwrap(),
                    )
                })
                .collect(),
        )
        .unwrap(),
    );
    let vector = native("vector", "vector");
    let text = common::builtin("text");
    common::provider_context(
        &requirements,
        &[
            (
                0,
                scalar_scope("l2_distance", &[&vector, &vector]),
                vector_selection,
            ),
            (
                1,
                scalar_scope("similarity", &[&text, &text]),
                Arc::clone(&trgm_selection),
            ),
            (
                2,
                scalar_scope("show_trgm", &[&text]),
                Arc::clone(&trgm_selection),
            ),
            (
                3,
                scalar_scope("similarity_op", &[&text, &text]),
                trgm_selection,
            ),
        ],
    )
}

fn inspection(
    context: &Arc<ExtensionSignatureProviderContext>,
) -> Arc<ExtensionCatalogInspectionFactSet> {
    build_extension_catalog_inspection(context).unwrap()
}

/// tests/test_project_extension_inspection.py::test_constructor_closure_rejects_grafts_and_records_are_immutable
///
/// `carrier()` ("require derivation"), the missing `__dict__` and frozen assignment are
/// type-enforced (INDEX Q1): the carriers have no field defaults or `Default`, and are shared as
/// `Arc<T>` (no `&mut`). Field names and order: the exhaustive pattern below.
#[test]
fn test_constructor_closure_rejects_grafts_and_records_are_immutable() {
    let first = inspection(&production_context(false));
    let second = inspection(&production_context(true));
    let fact_set = |inspection, canonical_bytes| {
        let facts = ExtensionCatalogInspectionFactSet {
            inspection,
            canonical_bytes,
            authority: Arc::clone(&first.authority),
        };
        facts.__post_init__().map(|()| facts)
    };
    assert_py_err!(
        fact_set(
            Arc::clone(&second.inspection),
            Arc::clone(&first.canonical_bytes)
        ),
        ValueError,
        "grafted projection"
    );
    assert_py_err!(
        fact_set(
            Arc::clone(&first.inspection),
            Arc::from(first.canonical_bytes.to_vec())
        ),
        ValueError,
        "grafted bytes"
    );
    fact_set(
        Arc::clone(&first.inspection),
        Arc::clone(&first.canonical_bytes),
    )
    .unwrap();
    let ExtensionCatalogInspection {
        format: _,
        requirement_namespace: _,
        requirement_name: _,
        catalogs: _,
        provider_occurrences: _,
        context: _,
    } = &*first.inspection;
}

/// tests/test_project_extension_inspection.py::test_inspection_calls_canonical_provider_authority_without_reselection
///
/// Stub row (INDEX §4): Python counts the calls of the two provider functions through wrappers.
/// The Rust call graph is static: the inspection of the four requirements has one provider
/// occurrence per requirement in order, and the source scan is the Python test's (it reaches
/// the provider authority and inputs, then `lookup_capability`, and never reselects a catalog).
#[test]
fn test_inspection_calls_canonical_provider_authority_without_reselection() {
    let facts = inspection(&production_context(false));
    assert_eq!(facts.inspection.provider_occurrences.len(), 4);
    for forbidden in [
        "select_extension_catalog",
        "_unmodeled_entry_is_relevant",
        "_matching_group",
        "ExtensionCatalogedUnmodeled",
        "ExtensionCatalogCompletenessIncomplete",
    ] {
        assert!(!SOURCE.contains(forbidden), "{forbidden}");
    }
    for required in [
        "extension_signature_provider_authority(context, requirement)",
        "extension_signature_provider_inputs(&authority)",
        "lookup_capability(",
    ] {
        assert!(SOURCE.contains(required), "{required}");
    }
}

/// tests/test_project_extension_inspection.py::test_private_isolation_predecessor_bytes_and_readiness_boundaries_are_exact
///
/// `__all__` and the public-module absence: the Rust crates export no Python names. The
/// differential corpus counts and digest (`_pietto_harness_capability_vectors`) are a Python
/// harness's (INDEX §5); the rest is the Python test's, on the Rust sources.
#[test]
fn test_private_isolation_predecessor_bytes_and_readiness_boundaries_are_exact() {
    let source = SOURCE.to_lowercase();
    for forbidden in [
        "std::fs",
        "std::path",
        "std::process",
        "std::net",
        "std::env",
        "subprocess",
        "requests",
        "urllib",
        "socket",
        "open(",
        "getcwd",
        "environ",
        "registry",
        "create extension",
        "extension_catalog_ltree",
        "extension_catalog_postgis",
    ] {
        assert!(!source.contains(forbidden), "{forbidden}");
    }
    assert!(!CAPABILITY_INSPECTION.contains("extension_catalog_inspection"));
    assert!(!PACKAGE_INSPECTION.contains("extension_catalog_inspection"));
    assert_eq!(
        CapabilityInspectionFormat::CapabilityInspectionV1.value(),
        "pietto.capability-inspection.v1"
    );
    assert_eq!(
        PGVECTOR_V086_POSTGRESQL18_CATALOG.content_sha256,
        "686e68fe9d60c20cb276e2b26007d310ff8877a5b4a8274e5c9194116fa74654"
    );
    assert_eq!(
        PG_TRGM_V16_POSTGRESQL18_CATALOG.content_sha256,
        "09eb10a0660a05ca180d43a23f1eda7aaf4b6198f5de249591317194cc9576b7"
    );
    assert_eq!(
        PGVECTOR_V086_POSTGRESQL18_CATALOG.canonical_bytes.len(),
        993_469
    );
    assert_eq!(
        PG_TRGM_V16_POSTGRESQL18_CATALOG.canonical_bytes.len(),
        216_386
    );
    let names: Vec<_> = inspection(&production_context(false))
        .inspection
        .catalogs
        .iter()
        .map(|catalog| catalog.target.extension_identity.clone())
        .collect();
    assert_eq!(names.len(), 2);
    assert!(
        names.iter().any(|name| name == "vector") && names.iter().any(|name| name == "pg_trgm")
    );
    let semantic = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../pietto-semantic/src/semantic/"
    );
    for module in ["extension_catalog_ltree.rs", "extension_catalog_postgis.rs"] {
        assert!(!std::path::Path::new(semantic).join(module).exists());
    }
}

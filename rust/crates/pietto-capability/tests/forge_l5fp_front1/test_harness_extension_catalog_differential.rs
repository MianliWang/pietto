//! `tests/test_harness_extension_catalog_differential.py` (base `c32efdd`).

use pietto_capability::_project::capability_inspection::CapabilityInspectionFormat;
use pietto_capability::_project::extension_catalog_inspection::{
    ExtensionCatalogInspection, ExtensionCatalogInspectionFormat,
};
use pietto_observe::_project::package_pure_boundary::PACKAGE_PURE_FORMAT_MARKER;
use pietto_semantic::semantic::extension_catalog_pg_trgm::PG_TRGM_V16_POSTGRESQL18_CATALOG;
use pietto_semantic::semantic::extension_catalog_pgvector::PGVECTOR_V086_POSTGRESQL18_CATALOG;

use crate::forge_l5fp_front1::common::{
    EXPECTED_INSPECTION, EXPECTED_PG_TRGM, EXPECTED_PGVECTOR, inspection, production_context,
    sized_sha256,
};

/// tests/test_harness_extension_catalog_differential.py::test_predecessor_pure_catalog_inspection_and_version_contracts_are_zero_delta
///
/// `slice11._corpus_digest() == EXPECTED_CAPABILITY_CORPUS_DIGEST` (`8453c3ba…`): the same literal
/// in `pietto-observe/tests/forge_l5fp_front1/test_harness_capability_differential.rs::
/// test_frozen_corpus_matches_literal_oracles_and_digest`, which holds that corpus. The field
/// names and order of `ExtensionCatalogInspection`: the exhaustive pattern below.
#[test]
fn test_predecessor_pure_catalog_inspection_and_version_contracts_are_zero_delta() {
    assert_eq!(PACKAGE_PURE_FORMAT_MARKER, "pietto.package-inspection.v1");
    assert_eq!(
        CapabilityInspectionFormat::CapabilityInspectionV1.value(),
        "pietto.capability-inspection.v1"
    );
    for (catalog, (size, sha256)) in [
        (&PGVECTOR_V086_POSTGRESQL18_CATALOG, EXPECTED_PGVECTOR),
        (&PG_TRGM_V16_POSTGRESQL18_CATALOG, EXPECTED_PG_TRGM),
    ] {
        assert_eq!(catalog.content_sha256, sha256);
        assert_eq!(catalog.canonical_bytes.len(), size);
    }
    let fact_set = inspection(&production_context());
    let (size, sha256) = sized_sha256(&fact_set.canonical_bytes);
    assert_eq!((size, sha256.as_str()), EXPECTED_INSPECTION);
    let ExtensionCatalogInspection {
        format,
        requirement_namespace: _,
        requirement_name: _,
        catalogs: _,
        provider_occurrences: _,
        context: _,
    } = &*fact_set.inspection;
    assert_eq!(
        *format,
        ExtensionCatalogInspectionFormat::ExtensionCatalogInspectionV1
    );
}

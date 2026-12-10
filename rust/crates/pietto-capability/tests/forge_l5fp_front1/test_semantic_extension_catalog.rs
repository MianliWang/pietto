//! `tests/test_semantic_extension_catalog.py` (base `c32efdd`).

use pietto_capability::_project::capability_inspection::CapabilityInspectionFormat;
use pietto_capability::_project::extension_catalog_inspection::{
    _extension_catalog_inspection_pure_document, ExtensionCatalogInspectionFormat,
};
use pietto_observe::_project::extension_catalog_inspection_pure_boundary::{
    ExtensionCatalogInspectionPureStatus, evaluate_extension_catalog_inspection_document,
};
use pietto_observe::semantic::extension_catalog_pure_boundary::{
    ExtensionCatalogPureStatus, evaluate_extension_catalog_document,
};
use pietto_semantic::semantic::extension_catalog::_extension_catalog_pure_document;
use pietto_semantic::semantic::extension_catalog_pg_trgm::PG_TRGM_V16_POSTGRESQL18_CATALOG;
use pietto_semantic::semantic::extension_catalog_pgvector::PGVECTOR_V086_POSTGRESQL18_CATALOG;

use crate::forge_l5fp_front1::common::{
    EXPECTED_INSPECTION, inspection, production_context, sized_sha256,
};

/// tests/test_semantic_extension_catalog.py::test_inspection_pure_boundaries_and_both_corpora_are_zero_delta
///
/// Both corpora (phase57: 47 rows all matched, 19 catalog / 28 inspection, 14 ok / 33 not, every
/// status of both boundaries, digest `2cad48b2…`; phase56: 125 / 16 / 109, digest `8453c3ba…`):
/// the same literals in `pietto-observe/tests/forge_l5fp_front1/`
/// (`test_harness_extension_catalog_differential.rs::
/// test_differential_corpus_counts_histogram_oracles_and_digest_are_frozen` and
/// `test_harness_capability_differential.rs::test_frozen_corpus_matches_literal_oracles_and_digest`),
/// which holds those corpora. `_SUPPORTED_INTERPRETERS`, `_SEEDS` and the witness matrix's source
/// are the Python harness's (INDEX §5, lead 09:18Z: retired with their helpers).
#[test]
fn test_inspection_pure_boundaries_and_both_corpora_are_zero_delta() {
    let fact_set = inspection(&production_context());
    assert_eq!(
        fact_set.inspection.format,
        ExtensionCatalogInspectionFormat::ExtensionCatalogInspectionV1
    );
    let (size, sha256) = sized_sha256(&fact_set.canonical_bytes);
    assert_eq!((size, sha256.as_str()), EXPECTED_INSPECTION);

    for catalog in [
        &PGVECTOR_V086_POSTGRESQL18_CATALOG,
        &PG_TRGM_V16_POSTGRESQL18_CATALOG,
    ] {
        let outcome = evaluate_extension_catalog_document(&_extension_catalog_pure_document(
            &catalog.metadata,
            &catalog.entries,
            &catalog.exact_entry_groups,
            &catalog.completeness_claims,
            &catalog.completeness_groups,
        ))
        .unwrap();
        assert_eq!(outcome.status, ExtensionCatalogPureStatus::Ok);
        assert_eq!(
            outcome.canonical_bytes.as_deref(),
            Some(catalog.canonical_bytes.as_slice())
        );
    }
    let outcome = evaluate_extension_catalog_inspection_document(
        &_extension_catalog_inspection_pure_document(&fact_set.inspection),
    )
    .unwrap();
    assert_eq!(outcome.status, ExtensionCatalogInspectionPureStatus::Ok);
    assert_eq!(
        outcome.canonical_bytes.as_deref(),
        Some(&*fact_set.canonical_bytes)
    );
    assert_eq!(
        CapabilityInspectionFormat::CapabilityInspectionV1.value(),
        "pietto.capability-inspection.v1"
    );
}

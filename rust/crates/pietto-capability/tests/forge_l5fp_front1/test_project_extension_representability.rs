//! `tests/test_project_extension_representability.py` (base `c32efdd`).

use pietto_capability::_project::capability_inspection::CapabilityInspectionFormat;
use pietto_semantic::semantic::extension_catalog_pgvector::PGVECTOR_V086_POSTGRESQL18_CATALOG;

use crate::forge_l5fp_front1::common::EXPECTED_PGVECTOR;

const PG_TRGM: &str =
    include_str!("../../../pietto-semantic/src/semantic/extension_catalog_pg_trgm.rs");
/// The modules whose sources must not name the pg_trgm catalog module.
const NOT_NAMING_PG_TRGM: [&str; 3] = [
    include_str!("../../src/_project/extension_catalog_availability.rs"),
    include_str!("../../../pietto-semantic/src/semantic/capability_providers.rs"),
    include_str!("../../src/_project/capability_inspection.rs"),
];
/// The crate roots and module lists: `pietto`, `pietto.semantic` and `pietto._project`'s
/// exports.
const PACKAGES: [&str; 4] = [
    include_str!("../../../pietto-semantic/src/lib.rs"),
    include_str!("../../../pietto-semantic/src/semantic/mod.rs"),
    include_str!("../../src/lib.rs"),
    include_str!("../../src/_project/mod.rs"),
];

/// tests/test_project_extension_representability.py::test_private_offline_boundaries_package_and_predecessors_are_unchanged
///
/// `__all__ == ()` and `not hasattr(package, name)`: no crate root or module list re-exports the
/// pg_trgm catalog (Rust modules export nothing implicitly). The capability corpus counts
/// (125, 16, 109) and `slice5._corpus_digest()` (`8453c3ba…`): the same literals in
/// `pietto-observe/tests/forge_l5fp_front1/test_harness_capability_differential.rs::
/// test_frozen_corpus_matches_literal_oracles_and_digest`, which holds that corpus.
#[test]
fn test_private_offline_boundaries_package_and_predecessors_are_unchanged() {
    for package in PACKAGES {
        assert!(!package.contains("PG_TRGM_V16_POSTGRESQL18_CATALOG"));
    }
    for source in NOT_NAMING_PG_TRGM {
        assert!(!source.contains("extension_catalog_pg_trgm"));
    }
    let source = PG_TRGM.to_lowercase();
    for forbidden in [
        "import os",
        "pathlib",
        "subprocess",
        "requests",
        "urllib",
        "socket",
        "open(",
        "getcwd",
        "environ",
        "registry",
        "select_extension_catalog",
        "declaredextensioncatalogavailability",
        "create extension",
        // The Rust spellings of the same ambient access.
        "std::fs",
        "std::env",
        "std::net",
        "std::process",
        "std::path",
    ] {
        assert!(!source.contains(forbidden), "{forbidden}");
    }
    assert_eq!(
        PGVECTOR_V086_POSTGRESQL18_CATALOG.content_sha256,
        EXPECTED_PGVECTOR.1
    );
    assert_eq!(
        CapabilityInspectionFormat::CapabilityInspectionV1.value(),
        "pietto.capability-inspection.v1"
    );
}

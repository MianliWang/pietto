//! `tests/test_project_extension_pgvector.py`: the capability predecessor
//! posture (its forged part is the capability pure-boundary corpus; see
//! `common::assert_extension_signature_predecessor_posture`).

use std::sync::Arc;

use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};

use super::common::assert_extension_signature_predecessor_posture;

/// tests/test_project_extension_pgvector.py::test_predecessor_inspection_corpus_legacy_provider_and_version_are_unchanged
///
/// `CapabilityInspectionFormat`'s value is pietto-capability's (Python
/// surface here); the corpus is pietto-observe's committed witness.
#[test]
fn test_predecessor_inspection_corpus_legacy_provider_and_version_are_unchanged() {
    let legacy = CapabilityKey::new(
        CapabilityDomain::ExtensionSignature,
        Some("pgvector legacy"),
        Some("exact signature"),
        &[],
        None,
        Some("postgresql"),
        Some("vector"),
    )
    .unwrap();
    assert_extension_signature_predecessor_posture(&Arc::new(legacy));
}

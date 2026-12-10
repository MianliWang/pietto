//! `tests/test_semantic_extension_signature.py`: the Phase 56 predecessor
//! posture of EXTENSION_SIGNATURE keys.

use std::collections::HashSet;
use std::sync::Arc;

use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::capability_providers::canonical_capability_provider_inputs;
use pietto_semantic::semantic::capability_windows::_WINDOW_CAPABILITY_FACTS;

use super::common::assert_extension_signature_predecessor_posture;

/// tests/test_semantic_extension_signature.py::test_phase56_predecessor_and_extension_signature_posture_are_exact
///
/// The window inventory, the provider's exact key and the predecessor
/// posture; `pure_boundary._CAPABILITY_DOMAINS` and the inspection format are
/// pietto-observe/pietto-capability surface, the corpus is pietto-observe's
/// committed witness (see `common`).
#[test]
fn test_phase56_predecessor_and_extension_signature_posture_are_exact() {
    let identities = [
        "row_number",
        "rank",
        "dense_rank",
        "percent_rank",
        "cume_dist",
        "ntile",
        "lag",
        "lead",
        "first_value",
        "last_value",
        "nth_value",
    ];
    let expected: Vec<_> = [
        ("signature", None),
        ("lowering", Some("postgresql")),
        ("lowering", Some("mysql")),
    ]
    .into_iter()
    .flat_map(|(operation, dialect)| {
        identities.map(move |identity| {
            (
                CapabilityDomain::WindowFunction,
                identity,
                operation,
                dialect,
            )
        })
    })
    .collect();
    let windows: Vec<_> = (_WINDOW_CAPABILITY_FACTS.iter())
        .map(|fact| {
            (
                fact.key.domain,
                fact.key.subject.as_deref().unwrap(),
                fact.key.operation.as_deref().unwrap(),
                fact.key.dialect.as_deref(),
            )
        })
        .collect();
    assert_eq!(windows, expected);
    assert_eq!(
        CapabilityDomain::ExtensionSignature.value(),
        "extension_signature"
    );
    assert_eq!(
        _WINDOW_CAPABILITY_FACTS
            .iter()
            .collect::<HashSet<_>>()
            .len(),
        _WINDOW_CAPABILITY_FACTS.len()
    );
    let key = Arc::new(
        CapabilityKey::new(
            CapabilityDomain::ExtensionSignature,
            Some("vector"),
            Some("signature"),
            &[],
            None,
            Some("postgresql"),
            Some("pgvector"),
        )
        .unwrap(),
    );
    assert!(Arc::ptr_eq(
        &canonical_capability_provider_inputs(&key).key,
        &key
    ));
    assert_extension_signature_predecessor_posture(&key);
}

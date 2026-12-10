//! `tests/test_project_capability_providers.py`: the canonical provider's
//! inputs carrier and its one-provider dispatch.

use std::sync::Arc;

use pietto_semantic::semantic::capability_facts::{
    CapabilityDisposition, CapabilityDispositionKind, CapabilityDomain, CapabilityEvidence,
    CapabilityEvidenceSource, CapabilityFact, CapabilityKey, CapabilityReasonCode,
    CapabilitySupport,
};
use pietto_semantic::semantic::capability_inventory::inventory_lookup_inputs;
use pietto_semantic::semantic::capability_providers::{
    CanonicalCapabilityProviderInputs, canonical_capability_provider_inputs,
};

use crate::assert_py_err;

/// tests/test_project_capability_providers.py::test_incomplete_selected_provider_stops_without_fallback
///
/// Inject (stub + forbid): Python stubs `inventory_lookup_inputs` to return
/// `((), False)` and forbids the four other providers. Here the stub's value
/// is the inventory provider's own answer for the same LOGICAL_TYPE key, and the canonical inputs must be exactly that
/// answer with no unknown reason: a fallback to another provider would
/// change the facts or completeness.
#[test]
fn test_incomplete_selected_provider_stops_without_fallback() {
    let key = Arc::new(
        CapabilityKey::new(
            CapabilityDomain::LogicalType,
            Some("FutureScalar"),
            Some("future_operation"),
            &[],
            None,
            None,
            None,
        )
        .unwrap(),
    );
    let (facts, complete) = inventory_lookup_inputs(&key);
    let inputs = canonical_capability_provider_inputs(&key);
    assert_eq!(inputs.facts, facts);
    assert_eq!(inputs.domain_complete, complete);
    assert!(inputs.unknown_reason.is_none());
    assert!(Arc::ptr_eq(&inputs.key, &key) || *inputs.key == *key);
}

fn fact(subject: &str) -> Arc<CapabilityFact> {
    let key = CapabilityKey::new(
        CapabilityDomain::ScalarFunction,
        Some(subject),
        Some("signature"),
        &[],
        None,
        None,
        None,
    );
    let evidence = CapabilityEvidence::new(
        CapabilityEvidenceSource::Test,
        "providers",
        subject,
        None,
        None,
        None,
        None,
    );
    Arc::new(
        CapabilityFact::new(
            Arc::new(key.unwrap()),
            CapabilitySupport::Supported,
            Arc::new(
                CapabilityDisposition::new(CapabilityDispositionKind::None, None, None).unwrap(),
            ),
            vec![Arc::new(evidence.unwrap())],
        )
        .unwrap(),
    )
}

/// tests/test_project_capability_providers.py::test_provider_inputs_validate_exact_immutable_lookup_state
///
/// `_all_facts()[:2]` are two facts built here. Type-enforced (Q1): the
/// `object()` key, a list or `(object(),)` for the facts, `1` for the
/// completeness (`Arc<CapabilityKey>`, `Vec<Arc<CapabilityFact>>`, `bool`) and
/// frozen/slots (`Arc`); the field set is an exhaustive struct pattern.
#[test]
fn test_provider_inputs_validate_exact_immutable_lookup_state() {
    let (first, second) = (fact("first"), fact("second"));
    let valid = CanonicalCapabilityProviderInputs::new(
        first.key.clone(),
        vec![second.clone()],
        false,
        Some(CapabilityReasonCode::NotEvidenced),
    )
    .unwrap();
    let CanonicalCapabilityProviderInputs {
        key: _,
        facts,
        domain_complete: _,
        unknown_reason: _,
    } = &valid;
    assert_eq!(*facts, [second]);
    assert_py_err!(
        CanonicalCapabilityProviderInputs::new(
            first.key.clone(),
            vec![],
            true,
            Some(CapabilityReasonCode::NotEvidenced)
        ),
        ValueError,
        "complete.*unknown reason"
    );
    for reason in [
        CapabilityReasonCode::NoCatalogEntry,
        CapabilityReasonCode::ConflictingEvidence,
    ] {
        assert_py_err!(
            CanonicalCapabilityProviderInputs::new(first.key.clone(), vec![], false, Some(reason)),
            ValueError,
            "inadmissible unknown reason"
        );
    }
}

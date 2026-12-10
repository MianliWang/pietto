//! Helpers shared by this lane's submodules (lane-local, INDEX §3).
#![allow(dead_code)]

use std::sync::Arc;

use pietto_semantic::semantic::capability_facts::{
    CapabilityDisposition, CapabilityDispositionKind, CapabilityDomain, CapabilityEvidence,
    CapabilityEvidenceSource, CapabilityFact, CapabilityKey, CapabilitySupport,
};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileIdentity, CapabilityProfileReference, CapabilityProfileTarget,
    CapabilityProfileTargetKind,
};

/// `CapabilityKey(SCALAR_FUNCTION, subject=subject, operation="signature", ...)`.
pub fn signature_key(
    subject: &str,
    operands: &[&str],
    context: Option<&str>,
    dialect: Option<&str>,
) -> Arc<CapabilityKey> {
    Arc::new(
        CapabilityKey::new(
            CapabilityDomain::ScalarFunction,
            Some(subject),
            Some("signature"),
            operands,
            context,
            dialect,
            None,
        )
        .unwrap(),
    )
}

/// One fact of `key` with NONE disposition and one TEST evidence entry.
pub fn test_fact(
    key: Arc<CapabilityKey>,
    support: CapabilitySupport,
    path: &str,
    reference: &str,
) -> Arc<CapabilityFact> {
    let evidence = CapabilityEvidence::new(
        CapabilityEvidenceSource::Test,
        path,
        reference,
        None,
        None,
        None,
        None,
    )
    .unwrap();
    Arc::new(
        CapabilityFact::new(
            key,
            support,
            Arc::new(
                CapabilityDisposition::new(CapabilityDispositionKind::None, None, None).unwrap(),
            ),
            vec![Arc::new(evidence)],
        )
        .unwrap(),
    )
}

/// `CapabilityProfileReference(CapabilityProfileIdentity("pietto.targets", name), release)`.
pub fn reference(name: &str, release: &str) -> Arc<CapabilityProfileReference> {
    let identity = Arc::new(CapabilityProfileIdentity::new("pietto.targets", name).unwrap());
    Arc::new(CapabilityProfileReference::new(identity, release).unwrap())
}

/// A DATABASE target, or an EXTENSION target with PostGIS.
pub fn target(kind: CapabilityProfileTargetKind, release: &str) -> Arc<CapabilityProfileTarget> {
    let extension = match kind {
        CapabilityProfileTargetKind::Database => None,
        CapabilityProfileTargetKind::Extension => Some("extension release"),
    };
    Arc::new(
        CapabilityProfileTarget::new(
            kind,
            "PostgreSQL",
            release,
            extension.map(|_| "PostGIS"),
            extension,
        )
        .unwrap(),
    )
}

/// The capability predecessor posture the extension-catalog files re-check:
/// no provider family holds an EXTENSION_SIGNATURE fact, and `key` (of that
/// domain) gets empty, incomplete provider inputs without a reason, which
/// look up as `Unknown(NOT_EVIDENCED)`. The 0.2.3 capability pure-boundary
/// corpus these tests also digest (its malformed documents are the forged
/// part) is witnessed by `pietto-observe/tests/capability_pure_boundary.rs::capability_pure_boundary_matches_the_oracle`
/// over the committed `fixtures/capability.vectors`.
pub fn assert_extension_signature_predecessor_posture(key: &Arc<CapabilityKey>) {
    use pietto_semantic::semantic::{
        capability_aggregates::_AGGREGATE_CAPABILITY_FACTS,
        capability_contexts::_CAPABILITY_CONTEXT_FACTS,
        capability_facts::CapabilityReasonCode,
        capability_inventory::_CAPABILITY_FACTS,
        capability_lookup::{CapabilityLookupResult, Unknown, lookup_capability},
        capability_providers::canonical_capability_provider_inputs,
        capability_signatures::_CAPABILITY_SIGNATURE_FACTS,
        capability_windows::_WINDOW_CAPABILITY_FACTS,
    };
    let families = [
        &*_CAPABILITY_FACTS,
        &*_CAPABILITY_SIGNATURE_FACTS,
        &*_CAPABILITY_CONTEXT_FACTS,
        &*_AGGREGATE_CAPABILITY_FACTS,
        &*_WINDOW_CAPABILITY_FACTS,
    ];
    assert!(families.iter().all(|family| !family.is_empty()));
    assert!(
        !families
            .iter()
            .flat_map(|family| family.iter())
            .any(|fact| fact.key.domain == CapabilityDomain::ExtensionSignature)
    );
    let CapabilityKey {
        domain: _,
        subject: _,
        operation: _,
        operands: _,
        context: _,
        dialect: _,
        extension: _,
    } = &**key;
    let provider = canonical_capability_provider_inputs(key);
    assert!(provider.facts.is_empty());
    assert!(!provider.domain_complete);
    assert_eq!(provider.unknown_reason, None);
    let unknown = CapabilityLookupResult::Unknown(Arc::new(
        Unknown::new(CapabilityReasonCode::NotEvidenced).unwrap(),
    ));
    assert_eq!(
        lookup_capability(
            key,
            &provider.facts,
            provider.domain_complete,
            provider.unknown_reason
        )
        .unwrap(),
        unknown
    );
    assert_eq!(lookup_capability(key, &[], false, None).unwrap(), unknown);
}

/// `CapabilityKey(EXTENSION_SIGNATURE, subject="synthetic", operation="signature", dialect=..., extension=...)`.
pub fn synthetic_extension_key(
    dialect: Option<&str>,
    extension: Option<&str>,
) -> Arc<CapabilityKey> {
    Arc::new(
        CapabilityKey::new(
            CapabilityDomain::ExtensionSignature,
            Some("synthetic"),
            Some("signature"),
            &[],
            None,
            dialect,
            extension,
        )
        .unwrap(),
    )
}

/// `lookup_capability(key, *inputs)` over a provider's `(facts, complete, reason)`.
pub fn lookup_with(
    key: &CapabilityKey,
    (facts, complete, reason): (
        &[Arc<CapabilityFact>],
        bool,
        Option<pietto_semantic::semantic::capability_facts::CapabilityReasonCode>,
    ),
) -> pietto_semantic::semantic::capability_lookup::CapabilityLookupResult {
    pietto_semantic::semantic::capability_lookup::lookup_capability(
        &Arc::new(key.clone()),
        facts,
        complete,
        reason,
    )
    .unwrap()
}

/// `replace(fact, support=EXPLICITLY_UNSUPPORTED)`: a distinct same-key fact.
pub fn unsupported_twin(fact: &Arc<CapabilityFact>) -> Arc<CapabilityFact> {
    crate::replace!(**fact, support = CapabilitySupport::ExplicitlyUnsupported).unwrap()
}

/// `Unknown(NOT_EVIDENCED)` / `Unknown(reason)`.
pub fn unknown(
    reason: pietto_semantic::semantic::capability_facts::CapabilityReasonCode,
) -> pietto_semantic::semantic::capability_lookup::CapabilityLookupResult {
    use pietto_semantic::semantic::capability_lookup::{CapabilityLookupResult, Unknown};
    CapabilityLookupResult::Unknown(Arc::new(Unknown::new(reason).unwrap()))
}

/// `Conflict(CONFLICTING_EVIDENCE, evidence)`.
pub fn conflict(
    evidence: &[Arc<CapabilityFact>],
) -> pietto_semantic::semantic::capability_lookup::CapabilityLookupResult {
    use pietto_semantic::semantic::capability_facts::CapabilityReasonCode;
    use pietto_semantic::semantic::capability_lookup::{CapabilityLookupResult, Conflict};
    CapabilityLookupResult::Conflict(Arc::new(
        Conflict::new(CapabilityReasonCode::ConflictingEvidence, evidence.to_vec()).unwrap(),
    ))
}

/// `Absent(key)`.
pub fn absent(
    key: &CapabilityKey,
) -> pietto_semantic::semantic::capability_lookup::CapabilityLookupResult {
    use pietto_semantic::semantic::capability_facts::CapabilityReasonCode;
    use pietto_semantic::semantic::capability_lookup::{Absent, CapabilityLookupResult};
    CapabilityLookupResult::Absent(Arc::new(
        Absent::new(Arc::new(key.clone()), CapabilityReasonCode::NoCatalogEntry).unwrap(),
    ))
}

/// `CapabilityKey(domain, subject, operation, operands, context)` (no dialect).
pub fn ckey(
    domain: CapabilityDomain,
    subject: &str,
    operation: &str,
    operands: &[&str],
    context: &str,
) -> CapabilityKey {
    CapabilityKey::new(
        domain,
        Some(subject),
        Some(operation),
        operands,
        Some(context),
        None,
        None,
    )
    .unwrap()
}

/// `replace(key, ...)` re-running the key's `__post_init__`.
pub fn operands(key: &CapabilityKey, operands: &[&str]) -> CapabilityKey {
    (*crate::replace!(
        *key,
        operands = operands.iter().map(|item| (*item).to_owned()).collect()
    )
    .unwrap())
    .clone()
}

/// The freezer contract every fact table module shares: an exact duplicate
/// is refused with `message`, a same-key distinct fact is kept in order.
pub fn assert_freezer(
    freeze: fn(&[Arc<CapabilityFact>]) -> Result<Vec<Arc<CapabilityFact>>, pyvalue::PyError>,
    fact: &Arc<CapabilityFact>,
    message: &str,
) {
    let error = crate::assert_py_err!(
        freeze(&[fact.clone(), fact.clone()]),
        ValueError,
        "duplicate"
    );
    assert_eq!(error.message, message);
    let distinct = unsupported_twin(fact);
    assert_eq!(
        freeze(&[fact.clone(), distinct.clone()]).unwrap(),
        [fact.clone(), distinct]
    );
}

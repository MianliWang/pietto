//! `tests/test_semantic_fail_closed_capability_lookup.py`: the lookup
//! result carriers' and `lookup_capability`'s refusals. `object()` facts or
//! keys, a `str`/`None` fact collection, an `int` `domain_complete` and a
//! `str` reason are type-enforced (Q1): `Arc<CapabilityFact>`,
//! `&[Arc<CapabilityFact>]`, `bool`, `Option<CapabilityReasonCode>`.

use std::sync::Arc;

use pietto_semantic::semantic::capability_facts::{
    CapabilityDisposition, CapabilityDispositionKind, CapabilityDomain, CapabilityEvidence,
    CapabilityEvidenceSource, CapabilityFact, CapabilityKey, CapabilityReasonCode as Reason,
    CapabilitySupport,
};
use pietto_semantic::semantic::capability_lookup::{
    Absent, CapabilityLookupResult as R, Conflict, Found, Unknown, lookup_capability,
};

use crate::assert_py_err;

const SELF_REL: &str = "tests/test_semantic_fail_closed_capability_lookup.py";

fn key(subject: &str) -> Arc<CapabilityKey> {
    key_in(subject, None)
}

/// `_key(subject=..., dialect=...)`.
fn key_in(subject: &str, dialect: Option<&str>) -> Arc<CapabilityKey> {
    Arc::new(
        CapabilityKey::new(
            CapabilityDomain::LogicalType,
            Some(subject),
            None,
            &[],
            None,
            dialect,
            None,
        )
        .unwrap(),
    )
}

/// `_evidence(reference=..., dialect=..., backend=..., extension=...)`.
fn evidence(
    reference: &str,
    dialect: Option<&str>,
    backend: Option<&str>,
    extension: Option<&str>,
) -> Arc<CapabilityEvidence> {
    Arc::new(
        CapabilityEvidence::new(
            CapabilityEvidenceSource::Test,
            SELF_REL,
            reference,
            None,
            dialect,
            backend,
            extension,
        )
        .unwrap(),
    )
}

fn no_disposition() -> Arc<CapabilityDisposition> {
    Arc::new(CapabilityDisposition::new(CapabilityDispositionKind::None, None, None).unwrap())
}

/// `_fact(key=..., support=..., disposition=..., evidence=...)`.
fn fact_of(
    key: Arc<CapabilityKey>,
    support: CapabilitySupport,
    disposition: Arc<CapabilityDisposition>,
    evidence: Vec<Arc<CapabilityEvidence>>,
) -> Arc<CapabilityFact> {
    Arc::new(CapabilityFact::new(key, support, disposition, evidence).unwrap())
}

fn fact(key: Arc<CapabilityKey>, reference: &str) -> Arc<CapabilityFact> {
    fact_of(
        key,
        CapabilitySupport::Supported,
        no_disposition(),
        vec![evidence(reference, None, None, None)],
    )
}

fn found(fact: &Arc<CapabilityFact>) -> R {
    R::Found(Arc::new(Found::new(fact.clone())))
}

fn conflict(evidence: &[&Arc<CapabilityFact>]) -> R {
    let evidence = evidence.iter().map(|fact| (*fact).clone()).collect();
    R::Conflict(Arc::new(
        Conflict::new(Reason::ConflictingEvidence, evidence).unwrap(),
    ))
}

fn unknown(reason: Reason) -> R {
    R::Unknown(Arc::new(Unknown::new(reason).unwrap()))
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_lookup_result_carriers_are_exact_frozen_slotted_shapes
///
/// Field tuples as exhaustive patterns; frozen/slotted type-enforced
/// (`Arc<Found>`); `__all__` has no Rust image.
#[test]
fn test_lookup_result_carriers_are_exact_frozen_slotted_shapes() {
    let fact = fact(key("Int"), "exact-current fact");
    let Found { fact: _ } = Found::new(fact.clone());
    let Absent { key: _, reason: _ } =
        Absent::new(fact.key.clone(), Reason::NoCatalogEntry).unwrap();
    let Unknown { reason: _ } = Unknown::new(Reason::NotEvidenced).unwrap();
    let second = self::fact(key("Int"), "second");
    let Conflict {
        reason: _,
        evidence: _,
    } = Conflict::new(Reason::ConflictingEvidence, vec![fact, second]).unwrap();
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_complete_zero_match_is_absent_and_forbids_explicit_unknown_reason
#[test]
fn test_complete_zero_match_is_absent_and_forbids_explicit_unknown_reason() {
    let key = key("Int");
    assert_eq!(
        lookup_capability(&key, &[], true, None).unwrap(),
        R::Absent(Arc::new(
            Absent::new(key.clone(), Reason::NoCatalogEntry).unwrap()
        ))
    );
    assert_py_err!(
        lookup_capability(&key, &[], true, Some(Reason::NotEvidenced)),
        ValueError,
        "^Complete-domain absence forbids an unknown reason$"
    );
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_all_facts_are_frozen_and_validated_before_any_match_is_returned
///
/// Type-enforced (Q1): the malformed `object()` the generator yields after a
/// valid fact cannot be an element of `&[Arc<CapabilityFact>]`, and a slice
/// is materialized before the lookup reads it. What remains: a valid
/// collection with the match first is resolved over every entry.
#[test]
fn test_all_facts_are_frozen_and_validated_before_any_match_is_returned() {
    let first = fact(key("Int"), "first");
    let second = fact(key("Int"), "second");
    assert!(matches!(
        lookup_capability(&first.key, &[first.clone(), second], true, None).unwrap(),
        R::Conflict(_)
    ));
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_lookup_and_carrier_structural_errors_are_value_errors
///
/// The `Absent` reason, `Unknown`-style reason and lookup reason cases;
/// `object()`, `"facts"`, `None`, `1`, `"not_evidenced"` and the missing
/// arguments (`TypeError`) are type-enforced (Q1).
#[test]
fn test_lookup_and_carrier_structural_errors_are_value_errors() {
    let fact = fact(key("Int"), "exact-current fact");
    assert_py_err!(
        Absent::new(fact.key.clone(), Reason::NotEvidenced),
        ValueError,
        "^Absent requires NO_CATALOG_ENTRY$"
    );
    assert_py_err!(
        lookup_capability(&fact.key, &[], false, Some(Reason::NoCatalogEntry)),
        ValueError,
        "^Capability lookup forbids an inadmissible unknown reason$"
    );
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_conflict_requires_ordered_distinct_same_key_exact_facts
///
/// The `"facts"` and `object()` entries are type-enforced (Q1).
#[test]
fn test_conflict_requires_ordered_distinct_same_key_exact_facts() {
    let first = fact(key("Int"), "first");
    let second = fact(key("Int"), "second");
    let other_key = fact(key("Float"), "exact-current fact");
    let conflict = Conflict::new(
        Reason::ConflictingEvidence,
        vec![second.clone(), first.clone()],
    )
    .unwrap();
    assert_eq!(conflict.evidence, [second.clone(), first.clone()]);
    for (reason, evidence, pattern) in [
        (
            Reason::NotEvidenced,
            vec![first.clone(), second.clone()],
            "^Conflict requires CONFLICTING_EVIDENCE$",
        ),
        (
            Reason::ConflictingEvidence,
            vec![first.clone()],
            "^Conflict requires at least two facts$",
        ),
        (
            Reason::ConflictingEvidence,
            vec![first.clone(), first.clone()],
            "^Conflict requires mutually distinct facts$",
        ),
        (
            Reason::ConflictingEvidence,
            vec![first.clone(), other_key],
            "^Conflict requires one exact capability key$",
        ),
    ] {
        assert_py_err!(Conflict::new(reason, evidence), ValueError, pattern);
    }
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_unknown_rejects_absence_and_conflict_only_reasons
#[test]
fn test_unknown_rejects_absence_and_conflict_only_reasons() {
    for reason in [Reason::NoCatalogEntry, Reason::ConflictingEvidence] {
        assert_py_err!(
            Unknown::new(reason),
            ValueError,
            "^Unknown forbids absence and conflict reasons$"
        );
    }
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_lookup_uses_only_exact_key_equality_without_fallback
#[test]
fn test_lookup_uses_only_exact_key_equality_without_fallback() {
    let target = key(" Int ");
    let exact = fact(target.clone(), "exact-current fact");
    let normalized_only = fact(key("Int"), "exact-current fact");
    let unrelated_dialect = fact(key_in(" Int ", Some("postgresql")), "exact-current fact");
    let result = lookup_capability(
        &target,
        &[normalized_only, unrelated_dialect, exact.clone()],
        true,
        None,
    );
    assert_eq!(result.unwrap(), found(&exact));
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_identical_duplicate_facts_are_idempotently_folded_in_first_position
#[test]
fn test_identical_duplicate_facts_are_idempotently_folded_in_first_position() {
    let fact = fact(key("Int"), "exact-current fact");
    let float = self::fact(key("Float"), "exact-current fact");
    let facts = [fact.clone(), fact.clone(), float, fact.clone()];
    assert_eq!(
        lookup_capability(&fact.key, &facts, true, None).unwrap(),
        found(&fact)
    );
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_equal_posture_but_different_evidence_is_a_stable_conflict
#[test]
fn test_equal_posture_but_different_evidence_is_a_stable_conflict() {
    let first = fact(key("Int"), "first");
    let second = fact(key("Int"), "second");
    let result = lookup_capability(&first.key, &[second.clone(), first.clone()], true, None);
    assert_eq!(result.unwrap(), conflict(&[&second, &first]));
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_incomplete_zero_match_defaults_to_not_evidenced_unknown
#[test]
fn test_incomplete_zero_match_defaults_to_not_evidenced_unknown() {
    assert_eq!(
        lookup_capability(&key("Int"), &[], false, None).unwrap(),
        unknown(Reason::NotEvidenced)
    );
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_incomplete_domains_preserve_actual_found_and_conflict_evidence
#[test]
fn test_incomplete_domains_preserve_actual_found_and_conflict_evidence() {
    let first = fact(key("Int"), "first");
    let second = fact(key("Int"), "second");
    assert_eq!(
        lookup_capability(&first.key, std::slice::from_ref(&first), false, None).unwrap(),
        found(&first)
    );
    assert_eq!(
        lookup_capability(&first.key, &[first.clone(), second.clone()], false, None).unwrap(),
        conflict(&[&first, &second])
    );
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_lookup_is_pure_deterministic_and_does_not_mutate_input
///
/// Python passes the list, then a tuple of it; Rust has the one slice type,
/// so the second call reads a fresh copy. The slice is borrowed shared, so
/// "does not mutate" is also type-enforced.
#[test]
fn test_lookup_is_pure_deterministic_and_does_not_mutate_input() {
    let first = fact(key("Int"), "first");
    let second = fact(key("Int"), "second");
    let facts = vec![first.clone(), second, first.clone()];
    let before = facts.clone();
    let one = lookup_capability(&first.key, &facts, false, None).unwrap();
    let two = lookup_capability(&first.key, &facts.clone(), false, None).unwrap();
    assert_eq!(one, two);
    assert_eq!(facts, before);
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_zero_match_uses_only_the_explicit_incomplete_domain_reason
#[test]
fn test_zero_match_uses_only_the_explicit_incomplete_domain_reason() {
    let reason = Reason::UnknownNullability;
    assert_eq!(
        lookup_capability(&key("Int"), &[], false, Some(reason)).unwrap(),
        unknown(reason)
    );
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_unknown_accepts_each_non_absent_non_conflict_reason
#[test]
fn test_unknown_accepts_each_non_absent_non_conflict_reason() {
    for reason in [
        Reason::NotEvidenced,
        Reason::NoCurrentResultRule,
        Reason::UnresolvedExpression,
        Reason::NullLiteralNoConcreteType,
        Reason::UnknownNullability,
        Reason::SqlThreeValuedTruth,
        Reason::DialectLoweringGap,
        Reason::ExtensionCatalogUndeclared,
        Reason::ExtensionCatalogSelectionAmbiguous,
        Reason::ExtensionCatalogSelectionConflict,
        Reason::ExtensionCatalogTargetMismatch,
        Reason::ExtensionCatalogNotProviderEligible,
        Reason::ExtensionCatalogedUnmodeled,
        Reason::ExtensionCatalogCompletenessIncomplete,
        Reason::ExtensionCatalogCompletenessConflict,
        Reason::ExtensionCatalogCompletenessUnavailable,
    ] {
        assert_eq!(Unknown::new(reason).unwrap().reason, reason);
    }
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_support_or_disposition_differences_are_conflicts
#[test]
fn test_support_or_disposition_differences_are_conflicts() {
    let deferred = CapabilityDisposition::new(
        CapabilityDispositionKind::Deferred,
        Some("Phase 53"),
        Some("owned later"),
    );
    for (support, disposition) in [
        (CapabilitySupport::ExplicitlyUnsupported, no_disposition()),
        (CapabilitySupport::Supported, Arc::new(deferred.unwrap())),
    ] {
        let first = fact(key("Int"), "exact-current fact");
        let second = fact_of(
            key("Int"),
            support,
            disposition,
            vec![evidence("exact-current fact", None, None, None)],
        );
        let result = lookup_capability(&first.key, &[first.clone(), second.clone()], true, None);
        assert_eq!(result.unwrap(), conflict(&[&first, &second]));
    }
}

/// tests/test_semantic_fail_closed_capability_lookup.py::test_dialect_backend_or_extension_scope_differences_are_conflicts
#[test]
fn test_dialect_backend_or_extension_scope_differences_are_conflicts() {
    let scoped =
        |dialect, backend, extension| evidence("exact-current fact", dialect, backend, extension);
    let pg = Some("postgresql");
    for (first_evidence, second_evidence) in [
        (scoped(pg, None, None), scoped(Some("mysql"), None, None)),
        (
            scoped(pg, pg, None),
            scoped(pg, Some("private-mysql"), None),
        ),
        (
            scoped(pg, None, Some("jsonb")),
            scoped(pg, None, Some("pgvector")),
        ),
    ] {
        let first = fact_of(
            key("Int"),
            CapabilitySupport::Supported,
            no_disposition(),
            vec![first_evidence],
        );
        let second = fact_of(
            key("Int"),
            CapabilitySupport::Supported,
            no_disposition(),
            vec![second_evidence],
        );
        let result = lookup_capability(&first.key, &[first.clone(), second.clone()], true, None);
        assert_eq!(result.unwrap(), conflict(&[&first, &second]));
    }
}

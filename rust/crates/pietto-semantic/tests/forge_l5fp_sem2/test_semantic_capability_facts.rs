//! `tests/test_semantic_capability_facts.py`: the carriers' `__post_init__`
//! refusals. Wrong-type fields (`"logical_type"` for a domain, `None` or a
//! `str` for operands, a `str` for evidence, a `str` kind/source/reason) and
//! frozen assignment are type-enforced (Q1): `CapabilityDomain`,
//! `Vec<String>`, `Vec<Arc<CapabilityEvidence>>`, the enum fields, `Arc`.

use std::sync::Arc;

use pietto_semantic::semantic::capability_facts::{
    CapabilityDisposition, CapabilityDispositionKind as Kind, CapabilityDomain, CapabilityEvidence,
    CapabilityEvidenceSource as Source, CapabilityFact, CapabilityKey, CapabilityReasonCode,
    CapabilitySupport,
};

use crate::assert_py_err;
use crate::forge::hash_of;

const SPEC_REL: &str =
    "docs/spec/phase52-private-capability-key-disposition-evidence-fact-foundation-v1.md";
const SELF_REL: &str = "tests/test_semantic_capability_facts.py";

fn key() -> Arc<CapabilityKey> {
    Arc::new(
        CapabilityKey::new(
            CapabilityDomain::LogicalType,
            Some("Int"),
            None,
            &[],
            None,
            None,
            None,
        )
        .unwrap(),
    )
}

fn evidence() -> Arc<CapabilityEvidence> {
    Arc::new(
        CapabilityEvidence::new(
            Source::Spec,
            SPEC_REL,
            "Capability Key Contract",
            None,
            None,
            None,
            None,
        )
        .unwrap(),
    )
}

fn none() -> Arc<CapabilityDisposition> {
    Arc::new(CapabilityDisposition::new(Kind::None, None, None).unwrap())
}

fn fact(evidence: Vec<Arc<CapabilityEvidence>>) -> Result<CapabilityFact, pyvalue::PyError> {
    CapabilityFact::new(key(), CapabilitySupport::Supported, none(), evidence)
}

/// tests/test_semantic_capability_facts.py::test_private_module_owns_exact_frozen_slots_carrier_shapes
///
/// The field tuples are exhaustive struct patterns (a field added, removed
/// or reordered stops the build); frozen and slotted are type-enforced (Q1:
/// the carriers are shared as `Arc<T>`, no `__dict__` exists); `__all__ ==
/// ()` is Python module surface with no Rust image.
#[test]
fn test_private_module_owns_exact_frozen_slots_carrier_shapes() {
    let CapabilityKey {
        domain: _,
        subject: _,
        operation: _,
        operands: _,
        context: _,
        dialect: _,
        extension: _,
    } = &*key();
    let CapabilityDisposition {
        kind: _,
        owner: _,
        reason: _,
    } = &*none();
    let CapabilityEvidence {
        source: _,
        source_path: _,
        source_reference: _,
        reason: _,
        dialect: _,
        backend: _,
        extension: _,
    } = &*evidence();
    let CapabilityFact {
        key: _,
        support: _,
        disposition: _,
        evidence: _,
    } = &fact(vec![evidence()]).unwrap();
}

/// tests/test_semantic_capability_facts.py::test_capability_key_equality_hash_and_exact_text_identity_are_stable
///
/// The generator-operands half is type-enforced (`&[&str]`).
#[test]
fn test_capability_key_equality_hash_and_exact_text_identity_are_stable() {
    let make = || {
        CapabilityKey::new(
            CapabilityDomain::BinaryOperator,
            Some(" Int "),
            Some(" + "),
            &[" Float ", "Float"],
            Some(" select "),
            None,
            None,
        )
        .unwrap()
    };
    let (first, second) = (make(), make());
    assert_eq!(first, second);
    assert_eq!(hash_of(&first), hash_of(&second));
    assert_eq!(first.subject.as_deref(), Some(" Int "));
    assert_eq!(first.operation.as_deref(), Some(" + "));
    assert_eq!(first.operands, [" Float ", "Float"]);
    assert_eq!(first.context.as_deref(), Some(" select "));
}

/// tests/test_semantic_capability_facts.py::test_capability_key_field_types_operand_order_and_scope_invariants_fail_closed
///
/// Type-enforced cases (Q1): a `str` domain, a `str` or `None` for operands.
#[test]
fn test_capability_key_field_types_operand_order_and_scope_invariants_fail_closed() {
    use CapabilityDomain::{BinaryOperator, ExtensionSignature, LogicalType};
    let cases: [(
        CapabilityDomain,
        Option<&str>,
        Option<&str>,
        &[&str],
        Option<&str>,
        &str,
    ); 5] = [
        (
            LogicalType,
            None,
            None,
            &[],
            None,
            "^Capability key requires subject or operation$",
        ),
        (
            LogicalType,
            Some(""),
            None,
            &[],
            None,
            "^subject requires exact nonblank text$",
        ),
        (
            LogicalType,
            Some("  "),
            None,
            &[],
            None,
            "^subject requires exact nonblank text$",
        ),
        (
            BinaryOperator,
            None,
            Some("+"),
            &["Float", ""],
            None,
            "^operand requires exact nonblank text$",
        ),
        (
            ExtensionSignature,
            None,
            Some("vector"),
            &[],
            Some("pgvector"),
            "^Capability key extension requires a dialect$",
        ),
    ];
    for (domain, subject, operation, operands, extension, pattern) in cases {
        assert_py_err!(
            CapabilityKey::new(domain, subject, operation, operands, None, None, extension),
            ValueError,
            pattern
        );
    }
    let make = |operands: &[&str]| {
        CapabilityKey::new(
            CapabilityDomain::ScalarFunction,
            None,
            Some("pair"),
            operands,
            None,
            None,
            None,
        )
        .unwrap()
    };
    let ordered = make(&["Text", "Text"]);
    assert_eq!(ordered.operands, ["Text", "Text"]);
    assert_ne!(ordered, make(&["Text", "Int"]));
}

/// tests/test_semantic_capability_facts.py::test_none_disposition_requires_absent_owner_and_reason
#[test]
fn test_none_disposition_requires_absent_owner_and_reason() {
    let disposition = none();
    assert_eq!(
        (disposition.owner.as_deref(), disposition.reason.as_deref()),
        (None, None)
    );
    for (owner, reason) in [
        (Some("Phase 53"), None),
        (None, Some("later")),
        (Some("Phase 53"), Some("later")),
    ] {
        assert_py_err!(
            CapabilityDisposition::new(Kind::None, owner, reason),
            ValueError,
            "^NONE disposition forbids owner and reason$"
        );
    }
}

fn owned_disposition_requires_owner_and_reason(kind: Kind, owner_text: &str, reason_text: &str) {
    let disposition =
        CapabilityDisposition::new(kind, Some(owner_text), Some(reason_text)).unwrap();
    assert_eq!(disposition.owner.as_deref(), Some(owner_text));
    assert_eq!(disposition.reason.as_deref(), Some(reason_text));
    for (owner, reason) in [(None, None), (Some("owner"), None), (None, Some("later"))] {
        assert_py_err!(
            CapabilityDisposition::new(kind, owner, reason),
            ValueError,
            "^Deferred dispositions require owner and reason$"
        );
    }
}

/// tests/test_semantic_capability_facts.py::test_deferred_disposition_requires_exact_owner_and_reason
#[test]
fn test_deferred_disposition_requires_exact_owner_and_reason() {
    owned_disposition_requires_owner_and_reason(Kind::Deferred, " Phase 53 ", " explicit owner ");
}

/// tests/test_semantic_capability_facts.py::test_out_of_scope_disposition_requires_exact_owner_and_reason
#[test]
fn test_out_of_scope_disposition_requires_exact_owner_and_reason() {
    owned_disposition_requires_owner_and_reason(Kind::OutOfScope, " runtime ", " database-owned ");
}

/// tests/test_semantic_capability_facts.py::test_disposition_rejects_blank_text_without_normalizing_valid_text
///
/// The `"deferred"` string kind is type-enforced (`CapabilityDispositionKind`).
#[test]
fn test_disposition_rejects_blank_text_without_normalizing_valid_text() {
    for (owner, reason, pattern) in [
        ("", "reason", "^owner requires"),
        (" ", "reason", "^owner requires"),
        ("owner", "", "^reason requires"),
        ("owner", " ", "^reason requires"),
    ] {
        assert_py_err!(
            CapabilityDisposition::new(Kind::Deferred, Some(owner), Some(reason)),
            ValueError,
            pattern
        );
    }
}

/// tests/test_semantic_capability_facts.py::test_evidence_carrier_fields_provenance_and_scope_invariants_are_exact
///
/// The `"backend"` source and `"gap"` reason are type-enforced
/// (`CapabilityEvidenceSource`, `Option<CapabilityReasonCode>`).
#[test]
fn test_evidence_carrier_fields_provenance_and_scope_invariants_are_exact() {
    let evidence = CapabilityEvidence::new(
        Source::Backend,
        " src/pietto/sql/mysql/emitter.py ",
        " render_expression ",
        Some(CapabilityReasonCode::DialectLoweringGap),
        Some(" mysql "),
        Some(" private-mysql "),
        Some(" json "),
    )
    .unwrap();
    assert_eq!(evidence.source_path, " src/pietto/sql/mysql/emitter.py ");
    assert_eq!(evidence.source_reference, " render_expression ");
    assert_eq!(evidence.dialect.as_deref(), Some(" mysql "));
    assert_eq!(evidence.backend.as_deref(), Some(" private-mysql "));
    assert_eq!(evidence.extension.as_deref(), Some(" json "));
    for (path, reference, extension, pattern) in [
        (
            "",
            "ref",
            None,
            "^source_path requires exact nonblank text$",
        ),
        (
            "path",
            " ",
            None,
            "^source_reference requires exact nonblank text$",
        ),
        (
            "path",
            "ref",
            Some("pgvector"),
            "^Capability evidence extension requires a dialect$",
        ),
    ] {
        assert_py_err!(
            CapabilityEvidence::new(
                Source::Backend,
                path,
                reference,
                None,
                None,
                None,
                extension
            ),
            ValueError,
            pattern
        );
    }
}

/// tests/test_semantic_capability_facts.py::test_capability_fact_evidence_is_nonempty_ordered_immutable_and_unique
///
/// The `"not evidence"` string is type-enforced (`Vec<Arc<CapabilityEvidence>>`).
#[test]
fn test_capability_fact_evidence_is_nonempty_ordered_immutable_and_unique() {
    let first = evidence();
    let second = Arc::new(
        CapabilityEvidence::new(
            Source::Test,
            SELF_REL,
            "test_capability_fact_evidence_is_nonempty_ordered_immutable_and_unique",
            None,
            None,
            None,
            None,
        )
        .unwrap(),
    );
    let fact = fact(vec![first.clone(), second.clone()]).unwrap();
    assert_eq!(fact.evidence, [first.clone(), second]);
    assert_py_err!(
        self::fact(vec![]),
        ValueError,
        "^Capability fact requires evidence$"
    );
    assert_py_err!(
        self::fact(vec![first.clone(), first]),
        ValueError,
        "^Capability fact forbids duplicate evidence$"
    );
}

/// tests/test_semantic_capability_facts.py::test_capability_fact_composition_is_frozen_hashable_and_has_no_lookup_state
///
/// Frozen assignment is type-enforced (`Arc<CapabilityFact>`); the field
/// tuple is an exhaustive pattern.
#[test]
fn test_capability_fact_composition_is_frozen_hashable_and_has_no_lookup_state() {
    let fact = fact(vec![evidence()]).unwrap();
    assert_eq!(
        hash_of(&fact),
        hash_of(&self::fact(vec![evidence()]).unwrap())
    );
    let CapabilityFact {
        key: _,
        support: _,
        disposition: _,
        evidence: _,
    } = fact;
}

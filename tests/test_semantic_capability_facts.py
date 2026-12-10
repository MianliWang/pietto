from __future__ import annotations

# Phase 54 Slice 4 mechanical reader-closure identity refresh.

from dataclasses import FrozenInstanceError, fields
from typing import Any, cast

import pytest

import pietto.semantic.capability_facts as capability_facts
from pietto.semantic.capability_facts import (
    CapabilityDisposition,
    CapabilityDispositionKind,
    CapabilityDomain,
    CapabilityEvidence,
    CapabilityEvidenceSource,
    CapabilityFact,
    CapabilityKey,
    CapabilityReasonCode,
    CapabilitySupport,
)


SPEC_REL = (
    "docs/spec/"
    "phase52-private-capability-key-disposition-evidence-fact-foundation-v1.md"
)
SELF_REL = "tests/test_semantic_capability_facts.py"


def _key() -> CapabilityKey:
    return CapabilityKey(CapabilityDomain.LOGICAL_TYPE, subject="Int")


def _evidence() -> CapabilityEvidence:
    return CapabilityEvidence(
        CapabilityEvidenceSource.SPEC,
        SPEC_REL,
        "Capability Key Contract",
    )


def _fact(
    *,
    support: CapabilitySupport = CapabilitySupport.SUPPORTED,
    disposition: CapabilityDisposition | None = None,
    evidence: tuple[CapabilityEvidence, ...] | None = None,
) -> CapabilityFact:
    return CapabilityFact(
        _key(),
        support,
        disposition
        if disposition is not None
        else CapabilityDisposition(CapabilityDispositionKind.NONE),
        evidence if evidence is not None else (_evidence(),),
    )


def test_private_module_owns_exact_frozen_slots_carrier_shapes() -> None:
    assert capability_facts.__all__ == ()
    assert tuple(field.name for field in fields(CapabilityKey)) == (
        "domain",
        "subject",
        "operation",
        "operands",
        "context",
        "dialect",
        "extension",
    )
    assert tuple(field.name for field in fields(CapabilityDisposition)) == (
        "kind",
        "owner",
        "reason",
    )
    assert tuple(field.name for field in fields(CapabilityEvidence)) == (
        "source",
        "source_path",
        "source_reference",
        "reason",
        "dialect",
        "backend",
        "extension",
    )
    assert tuple(field.name for field in fields(CapabilityFact)) == (
        "key",
        "support",
        "disposition",
        "evidence",
    )
    for carrier in (
        CapabilityKey,
        CapabilityDisposition,
        CapabilityEvidence,
        CapabilityFact,
    ):
        assert getattr(carrier, "__dataclass_params__").frozen
        assert "__dict__" not in carrier.__slots__


def test_capability_key_equality_hash_and_exact_text_identity_are_stable() -> None:
    first = CapabilityKey(
        CapabilityDomain.BINARY_OPERATOR,
        subject=" Int ",
        operation=" + ",
        operands=cast(Any, (item for item in (" Float ", "Float"))),
        context=" select ",
    )
    second = CapabilityKey(
        CapabilityDomain.BINARY_OPERATOR,
        subject=" Int ",
        operation=" + ",
        operands=(" Float ", "Float"),
        context=" select ",
    )
    assert first == second
    assert hash(first) == hash(second)
    assert first.subject == " Int "
    assert first.operation == " + "
    assert first.operands == (" Float ", "Float")
    assert first.context == " select "


def test_capability_key_field_types_operand_order_and_scope_invariants_fail_closed() -> (
    None
):
    invalid = (
        {"domain": cast(Any, "logical_type"), "subject": "Int"},
        {"domain": CapabilityDomain.LOGICAL_TYPE},
        {"domain": CapabilityDomain.LOGICAL_TYPE, "subject": ""},
        {"domain": CapabilityDomain.LOGICAL_TYPE, "subject": "  "},
        {
            "domain": CapabilityDomain.BINARY_OPERATOR,
            "operation": "+",
            "operands": cast(Any, "Float"),
        },
        {
            "domain": CapabilityDomain.BINARY_OPERATOR,
            "operation": "+",
            "operands": cast(Any, None),
        },
        {
            "domain": CapabilityDomain.BINARY_OPERATOR,
            "operation": "+",
            "operands": cast(Any, ("Float", "")),
        },
        {
            "domain": CapabilityDomain.EXTENSION_SIGNATURE,
            "operation": "vector",
            "extension": "pgvector",
        },
    )
    for arguments in invalid:
        with pytest.raises(ValueError):
            CapabilityKey(**cast(Any, arguments))

    ordered = CapabilityKey(
        CapabilityDomain.SCALAR_FUNCTION,
        operation="pair",
        operands=("Text", "Text"),
    )
    reversed_key = CapabilityKey(
        CapabilityDomain.SCALAR_FUNCTION,
        operation="pair",
        operands=("Text", "Int"),
    )
    assert ordered.operands == ("Text", "Text")
    assert ordered != reversed_key


def test_none_disposition_requires_absent_owner_and_reason() -> None:
    disposition = CapabilityDisposition(CapabilityDispositionKind.NONE)
    assert disposition.owner is None
    assert disposition.reason is None
    for owner, reason in (("Phase 53", None), (None, "later"), ("Phase 53", "later")):
        with pytest.raises(ValueError):
            CapabilityDisposition(CapabilityDispositionKind.NONE, owner, reason)


def test_deferred_disposition_requires_exact_owner_and_reason() -> None:
    disposition = CapabilityDisposition(
        CapabilityDispositionKind.DEFERRED,
        " Phase 53 ",
        " explicit owner ",
    )
    assert disposition.owner == " Phase 53 "
    assert disposition.reason == " explicit owner "
    for owner, reason in ((None, None), ("Phase 53", None), (None, "later")):
        with pytest.raises(ValueError):
            CapabilityDisposition(CapabilityDispositionKind.DEFERRED, owner, reason)


def test_out_of_scope_disposition_requires_exact_owner_and_reason() -> None:
    disposition = CapabilityDisposition(
        CapabilityDispositionKind.OUT_OF_SCOPE,
        " runtime ",
        " database-owned ",
    )
    assert disposition.owner == " runtime "
    assert disposition.reason == " database-owned "
    for owner, reason in ((None, None), ("runtime", None), (None, "owned")):
        with pytest.raises(ValueError):
            CapabilityDisposition(CapabilityDispositionKind.OUT_OF_SCOPE, owner, reason)


def test_disposition_rejects_blank_text_without_normalizing_valid_text() -> None:
    for owner, reason in (
        ("", "reason"),
        (" ", "reason"),
        ("owner", ""),
        ("owner", " "),
    ):
        with pytest.raises(ValueError):
            CapabilityDisposition(CapabilityDispositionKind.DEFERRED, owner, reason)
    with pytest.raises(ValueError):
        CapabilityDisposition(cast(Any, "deferred"), "owner", "reason")


def test_evidence_carrier_fields_provenance_and_scope_invariants_are_exact() -> None:
    evidence = CapabilityEvidence(
        CapabilityEvidenceSource.BACKEND,
        " src/pietto/sql/mysql/emitter.py ",
        " render_expression ",
        CapabilityReasonCode.DIALECT_LOWERING_GAP,
        dialect=" mysql ",
        backend=" private-mysql ",
        extension=" json ",
    )
    assert evidence.source_path == " src/pietto/sql/mysql/emitter.py "
    assert evidence.source_reference == " render_expression "
    assert evidence.dialect == " mysql "
    assert evidence.backend == " private-mysql "
    assert evidence.extension == " json "
    invalid = (
        (cast(Any, "backend"), "path", "ref", None, None),
        (CapabilityEvidenceSource.BACKEND, "", "ref", None, None),
        (CapabilityEvidenceSource.BACKEND, "path", " ", None, None),
        (CapabilityEvidenceSource.BACKEND, "path", "ref", cast(Any, "gap"), None),
        (CapabilityEvidenceSource.BACKEND, "path", "ref", None, "pgvector"),
    )
    for source, path, reference, reason, extension in invalid:
        with pytest.raises(ValueError):
            CapabilityEvidence(
                source,
                path,
                reference,
                reason,
                extension=extension,
            )


def test_capability_fact_evidence_is_nonempty_ordered_immutable_and_unique() -> None:
    first = _evidence()
    second = CapabilityEvidence(
        CapabilityEvidenceSource.TEST,
        SELF_REL,
        "test_capability_fact_evidence_is_nonempty_ordered_immutable_and_unique",
    )
    fact = _fact(evidence=cast(Any, [first, second]))
    assert fact.evidence == (first, second)
    with pytest.raises(ValueError):
        _fact(evidence=())
    with pytest.raises(ValueError):
        _fact(evidence=cast(Any, (first, first)))
    with pytest.raises(ValueError):
        _fact(evidence=cast(Any, "not evidence"))


def test_capability_fact_composition_is_frozen_hashable_and_has_no_lookup_state() -> (
    None
):
    fact = _fact()
    assert hash(fact) == hash(_fact())
    assert tuple(field.name for field in fields(fact)) == (
        "key",
        "support",
        "disposition",
        "evidence",
    )
    with pytest.raises(FrozenInstanceError):
        setattr(fact, "support", CapabilitySupport.EXPLICITLY_UNSUPPORTED)

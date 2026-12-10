from __future__ import annotations

from dataclasses import replace
from typing import Any, cast

import pytest

import pietto.semantic.capability_signatures as capability_signatures
from pietto.semantic.capability_facts import (
    CapabilityDomain,
    CapabilityFact,
    CapabilityKey,
    CapabilityReasonCode,
    CapabilitySupport,
)
from pietto.semantic.capability_lookup import (
    Absent,
    Conflict,
    Found,
    Unknown,
    lookup_capability,
)


def _facts(name: str) -> tuple[CapabilityFact, ...]:
    return cast(tuple[CapabilityFact, ...], getattr(capability_signatures, name))


def _all_facts() -> tuple[CapabilityFact, ...]:
    return _facts("_CAPABILITY_SIGNATURE_FACTS")


def _inputs(
    key: CapabilityKey,
) -> tuple[tuple[CapabilityFact, ...], bool, CapabilityReasonCode | None]:
    helper = cast(Any, getattr(capability_signatures, "signature_lookup_inputs"))
    return cast(
        tuple[tuple[CapabilityFact, ...], bool, CapabilityReasonCode | None],
        helper(key),
    )


def _lookup(key: CapabilityKey) -> Found | Absent | Unknown | Conflict:
    facts, complete, reason = _inputs(key)
    return lookup_capability(
        key,
        facts,
        domain_complete=complete,
        unknown_reason=reason,
    )


def test_freeze_rejects_exact_duplicates_and_preserves_same_key_distinct_facts() -> (
    None
):
    freeze = cast(Any, getattr(capability_signatures, "_freeze_signatures"))
    fact = _all_facts()[0]
    with pytest.raises(ValueError, match="duplicate"):
        freeze((fact, fact))
    conflicting = replace(fact, support=CapabilitySupport.EXPLICITLY_UNSUPPORTED)
    assert freeze((fact, conflicting)) == (fact, conflicting)


def test_signature_completeness_schemas_are_exact() -> None:
    complete_absences = (
        CapabilityKey(
            CapabilityDomain.SCALAR_FUNCTION,
            subject="Text",
            operation="unknown_function",
            operands=("Text", "unknown"),
            context="expression",
        ),
        CapabilityKey(
            CapabilityDomain.UNARY_OPERATOR,
            subject="Int",
            operation="+",
            operands=("Float", "preserve_operand"),
            context="expression",
        ),
        CapabilityKey(
            CapabilityDomain.BINARY_OPERATOR,
            subject="Int",
            operation="+",
            operands=("Int", "Float", "unknown"),
            context="expression",
        ),
        CapabilityKey(
            CapabilityDomain.COMPARISON,
            subject="Expression",
            operation="==",
            operands=("Expression", "Text", "unknown"),
            context="expression",
        ),
        CapabilityKey(
            CapabilityDomain.COMPARISON,
            subject="ValueTypeKind.KNOWN",
            operation="between",
            operands=(
                "ValueTypeKind.KNOWN",
                "ValueTypeKind.KNOWN",
                "Text",
                "unknown",
            ),
            context="expression",
        ),
        CapabilityKey(
            CapabilityDomain.NULL_TEST,
            subject="Expression",
            operation="is null",
            operands=("Text", "non_null"),
            context="expression",
        ),
        CapabilityKey(
            CapabilityDomain.CONVERSION,
            subject="Int",
            operation="cast",
            operands=("Float", "unknown"),
            context="expression",
        ),
        CapabilityKey(
            CapabilityDomain.CONVERSION,
            subject="Int",
            operation="cast",
            operands=("Text", "unknown"),
            context="expression",
        ),
    )
    assert all(_inputs(key)[1:] == (True, None) for key in complete_absences)
    incomplete = (
        replace(complete_absences[0], dialect="postgresql"),
        replace(
            complete_absences[0],
            dialect="postgresql",
            extension="future",
        ),
        replace(complete_absences[0], subject="text"),
        replace(complete_absences[0], operands=("Bogus", "unknown")),
        replace(
            complete_absences[0],
            operands=("Text", "Bogus", "unknown"),
        ),
        replace(complete_absences[0], operands=("Text",)),
        replace(
            complete_absences[0],
            operands=("Text", "unknown", "Bogus"),
        ),
        replace(complete_absences[1], operands=("Int", "unknown")),
        replace(complete_absences[1], operands=("Bogus", "preserve_operand")),
        replace(complete_absences[1], operands=("int", "preserve_operand")),
        replace(
            complete_absences[1],
            operands=("Int", "preserve_operand", "extra"),
        ),
        replace(complete_absences[2], context="where"),
        replace(complete_absences[2], operands=("Int", "Bogus", "unknown")),
        replace(
            complete_absences[3],
            operands=("Expression", "Bogus", "unknown"),
        ),
        replace(
            complete_absences[4],
            operands=(
                "ValueTypeKind.KNOWN",
                "ValueTypeKind.KNOWN",
                "Bogus",
                "unknown",
            ),
        ),
        replace(complete_absences[5], operands=("Bogus", "non_null")),
        # One representative concat fact, as for coalesce: another arity is
        # unknown, not absent.
        replace(
            complete_absences[0],
            operation="concat",
            operands=("Text", "Text", "Text", "unknown"),
        ),
        CapabilityKey(
            CapabilityDomain.AGGREGATE,
            subject="Int",
            operation="sum",
            operands=("Int", "unknown"),
            context="expression",
        ),
    )
    assert all(_inputs(key)[1:] == (False, None) for key in incomplete)


def test_complete_schema_zero_match_lookup_is_absent() -> None:
    keys = (
        CapabilityKey(
            CapabilityDomain.SCALAR_FUNCTION,
            subject="Text",
            operation="unknown_function",
            operands=("Text", "unknown"),
            context="expression",
        ),
        CapabilityKey(
            CapabilityDomain.SCALAR_FUNCTION,
            subject="Text",
            operation="lower",
            operands=("Text", "Text", "unknown"),
            context="expression",
        ),
        replace(
            _facts("_UNARY_OPERATOR_FACTS")[0].key,
            operands=("Float", "preserve_operand"),
        ),
        replace(
            _facts("_BINARY_OPERATOR_FACTS")[0].key,
            operands=("Int", "Float", "unknown"),
        ),
        replace(
            _facts("_COMPARISON_FACTS")[0].key,
            operands=("Expression", "Text", "unknown"),
        ),
        replace(
            next(
                fact
                for fact in _facts("_COMPARISON_FACTS")
                if fact.key.operation == "between"
            ).key,
            operands=(
                "ValueTypeKind.KNOWN",
                "ValueTypeKind.KNOWN",
                "Text",
                "unknown",
            ),
        ),
        replace(_facts("_NULL_TEST_FACTS")[0].key, operands=("Text", "non_null")),
    )
    assert all(_lookup(key) == Absent(key) for key in keys)


def test_incomplete_and_division_lookups_are_unknown_with_exact_reasons() -> None:
    division = CapabilityKey(
        CapabilityDomain.BINARY_OPERATOR,
        subject="Decimal",
        operation="/",
        operands=("Decimal", "Decimal", "unknown"),
        context="expression",
    )
    matches_mysql = replace(
        next(
            fact
            for fact in _facts("_SCALAR_FUNCTION_FACTS")
            if fact.key.operation == "matches"
        ).key,
        dialect="mysql",
    )
    float_round_mysql = CapabilityKey(
        CapabilityDomain.SCALAR_FUNCTION,
        subject="Float",
        operation="round",
        operands=("Float", "unknown"),
        context="expression",
        dialect="mysql",
    )
    date_trunc_mysql = CapabilityKey(
        CapabilityDomain.SCALAR_FUNCTION,
        subject="Text",
        operation="date_trunc",
        operands=("Date", "Date", "unknown"),
        context="expression",
        dialect="mysql",
    )
    text_conversion_mysql = CapabilityKey(
        CapabilityDomain.CONVERSION,
        subject="Int",
        operation="cast",
        operands=("Text", "unknown"),
        context="expression",
        dialect="mysql",
    )
    concat_mysql = replace(
        date_trunc_mysql, operation="concat", operands=("Text", "Text", "unknown")
    )
    expected = (
        (division, CapabilityReasonCode.NO_CURRENT_RESULT_RULE),
        (matches_mysql, CapabilityReasonCode.DIALECT_LOWERING_GAP),
        (float_round_mysql, CapabilityReasonCode.DIALECT_LOWERING_GAP),
        (date_trunc_mysql, CapabilityReasonCode.DIALECT_LOWERING_GAP),
        (text_conversion_mysql, CapabilityReasonCode.DIALECT_LOWERING_GAP),
        (concat_mysql, CapabilityReasonCode.DIALECT_LOWERING_GAP),
    )
    for key, reason in expected:
        _, complete, actual_reason = _inputs(key)
        assert complete is False
        assert actual_reason is reason
        assert _lookup(key) == Unknown(reason)
    malformed = (
        replace(division, subject="Bogus"),
        replace(division, operands=("Bogus", "Int", "unknown")),
        replace(division, operands=("Int", "Bogus", "unknown")),
        replace(division, operands=("Int", "int", "unknown")),
        replace(division, operands=("Int", "Int")),
        replace(division, operands=("Int", "Int", "unknown", "extra")),
        replace(division, context="where"),
        replace(division, dialect="postgresql"),
        replace(division, dialect="postgresql", extension="future"),
        replace(matches_mysql, extension="future"),
    )
    for key in malformed:
        _, complete, reason = _inputs(key)
        assert complete is False
        assert reason is None
        assert _lookup(key) == Unknown(CapabilityReasonCode.NOT_EVIDENCED)
    concrete = CapabilityKey(
        CapabilityDomain.COMPARISON,
        subject="Date",
        operation="==",
        operands=("Date", "Bool", "unknown"),
        context="expression",
    )
    assert _inputs(concrete)[1:] == (False, None)
    assert _lookup(concrete) == Unknown(CapabilityReasonCode.NOT_EVIDENCED)


def test_distinct_same_key_facts_lookup_as_conflict_without_precedence() -> None:
    fact = _all_facts()[0]
    conflict = replace(fact, support=CapabilitySupport.EXPLICITLY_UNSUPPORTED)
    result = lookup_capability(
        fact.key,
        (fact, conflict),
        domain_complete=True,
    )
    assert result == Conflict(
        CapabilityReasonCode.CONFLICTING_EVIDENCE,
        (fact, conflict),
    )

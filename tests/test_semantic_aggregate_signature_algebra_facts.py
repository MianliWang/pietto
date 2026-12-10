from __future__ import annotations

from dataclasses import replace
from typing import Any, cast

import pytest

import pietto.semantic.capability_aggregates as capability_aggregates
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
    return cast(tuple[CapabilityFact, ...], getattr(capability_aggregates, name))


def _lookup(key: CapabilityKey) -> Found | Absent | Unknown | Conflict:
    helper = cast(Any, capability_aggregates.aggregate_lookup_inputs)
    facts, complete, reason = helper(key)
    return lookup_capability(
        key,
        facts,
        domain_complete=complete,
        unknown_reason=reason,
    )


def _algebra_key(
    subject: str,
    operation: str,
    scope: str,
    value: str,
    *,
    context: str = "aggregate_algebra",
) -> CapabilityKey:
    return CapabilityKey(
        CapabilityDomain.AGGREGATE,
        subject=subject,
        operation=operation,
        operands=(scope, value),
        context=context,
    )


def test_freezer_and_combined_fact_order_are_exact() -> None:
    signature = _facts("_AGGREGATE_SIGNATURE_FACTS")
    algebra = _facts("_AGGREGATE_ALGEBRA_FACTS")
    combined = _facts("_AGGREGATE_CAPABILITY_FACTS")
    assert combined == signature + algebra
    freezer = cast(Any, getattr(capability_aggregates, "_freeze_aggregates"))
    with pytest.raises(ValueError, match="duplicate"):
        freezer((signature[0], signature[0]))
    distinct = replace(signature[0], support=CapabilitySupport.EXPLICITLY_UNSUPPORTED)
    assert freezer((signature[0], distinct)) == (signature[0], distinct)


def test_injected_conflict_and_duplicate_freeze_preserve_lookup_contract() -> None:
    original = _facts("_AGGREGATE_SIGNATURE_FACTS")[0]
    conflicting = replace(original, support=CapabilitySupport.EXPLICITLY_UNSUPPORTED)
    result = lookup_capability(
        original.key,
        (original, conflicting),
        domain_complete=True,
    )
    assert isinstance(result, Conflict)
    assert result.reason is CapabilityReasonCode.CONFLICTING_EVIDENCE
    assert result.evidence == (original, conflicting)
    freezer = cast(Any, getattr(capability_aggregates, "_freeze_aggregates"))
    assert freezer((original, conflicting)) == (original, conflicting)
    with pytest.raises(ValueError, match="duplicate"):
        freezer((original, original))


def test_algebra_completeness_absence_and_omission_are_exact() -> None:
    complete_absences = (
        _algebra_key(
            "count",
            "argument_inspection",
            "arity_0",
            "eliminates_duplicates",
        ),
        _algebra_key(
            "SEMANTIC_AGGREGATE_NAMES",
            "aggregate_filter",
            "all_current_aggregates",
            "zero",
        ),
        _algebra_key(
            "SEMANTIC_AGGREGATE_NAMES",
            "nested_aggregate",
            "aggregate_argument",
            "sql_null",
        ),
    )
    for key in complete_absences:
        result = _lookup(key)
        assert isinstance(result, Absent)
        assert result.reason is CapabilityReasonCode.NO_CATALOG_ENTRY

    canonical = _algebra_key(
        "count", "argument_inspection", "arity_0", "does_not_inspect_values"
    )
    malformed = (
        replace(canonical, operands=("arity_0",)),
        replace(
            canonical,
            operands=("arity_0", "does_not_inspect_values", "extra"),
        ),
        replace(canonical, operands=("arity_0", "Bogus")),
        replace(canonical, operands=("arity_0", "Zero")),
        replace(canonical, operands=("Bogus", "zero")),
        replace(canonical, subject="future_aggregate"),
        replace(canonical, operation="future_property"),
        replace(canonical, context="expression"),
        replace(canonical, dialect="postgresql"),
        replace(canonical, dialect="postgresql", extension="future"),
        _algebra_key("avg", "empty_input_result", "arity_1", "sql_null"),
        _algebra_key("sum", "associativity", "all_supported_signatures", "true"),
        _algebra_key(
            "SEMANTIC_AGGREGATE_NAMES",
            "window_over",
            "all_current_aggregates",
            "supported",
        ),
        _algebra_key(
            "SEMANTIC_AGGREGATE_NAMES",
            "aggregate_internal_ordering",
            "all_current_aggregates",
            "not_supported",
        ),
    )
    for key in malformed:
        unknown = _lookup(key)
        assert isinstance(unknown, Unknown)
        assert unknown.reason is CapabilityReasonCode.NOT_EVIDENCED


# Phase 53 Slice 13 reader migration.

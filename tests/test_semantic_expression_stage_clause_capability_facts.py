from __future__ import annotations

from dataclasses import replace
from typing import Any, cast

import pytest

import pietto.semantic.capability_contexts as capability_contexts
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
    return cast(tuple[CapabilityFact, ...], getattr(capability_contexts, name))


def _lookup(key: CapabilityKey) -> Found | Absent | Unknown | Conflict:
    helper = cast(Any, capability_contexts.stage_clause_lookup_inputs)
    facts, complete, reason = helper(key)
    return lookup_capability(
        key,
        facts,
        domain_complete=complete,
        unknown_reason=reason,
    )


def test_freezer_and_combined_fact_order_are_exact() -> None:
    stage = _facts("_EXPRESSION_STAGE_FACTS")
    clause = _facts("_CLAUSE_CAPABILITY_FACTS")
    combined = _facts("_CAPABILITY_CONTEXT_FACTS")
    assert combined == stage + clause
    freezer = cast(Any, getattr(capability_contexts, "_freeze_contexts"))
    with pytest.raises(ValueError, match="duplicate"):
        freezer((stage[0], stage[0]))
    distinct = replace(stage[0], support=CapabilitySupport.EXPLICITLY_UNSUPPORTED)
    assert freezer((stage[0], distinct)) == (stage[0], distinct)


def test_expression_stage_injected_conflict_preserves_order() -> None:
    fact = _facts("_EXPRESSION_STAGE_FACTS")[0]
    distinct = replace(fact, support=CapabilitySupport.EXPLICITLY_UNSUPPORTED)
    facts, complete, reason = cast(Any, capability_contexts.stage_clause_lookup_inputs)(
        fact.key
    )
    result = lookup_capability(
        fact.key,
        (*facts, distinct),
        domain_complete=complete,
        unknown_reason=reason,
    )
    assert result == Conflict(
        CapabilityReasonCode.CONFLICTING_EVIDENCE,
        (fact, distinct),
    )


def test_clause_completeness_and_absence_are_exact() -> None:
    absent_key = CapabilityKey(
        CapabilityDomain.CLAUSE,
        subject="where",
        operation="admit",
        operands=(
            "ROW",
            "Bool",
            "current_nonaggregate_expression",
            "input_fields_and_row_lets",
            "select_output_aliases_forbidden",
        ),
        context="pre_group_filter",
    )
    assert isinstance(_lookup(absent_key), Absent)
    malformed = replace(absent_key, operands=("ROW",))
    assert _lookup(malformed) == Unknown(CapabilityReasonCode.NOT_EVIDENCED)


def test_clause_lookup_four_results_are_exact() -> None:
    fact = _facts("_CLAUSE_CAPABILITY_FACTS")[0]
    assert _lookup(fact.key) == Found(fact)
    absent_key = replace(
        fact.key,
        operands=(
            "ROW",
            "Bool",
            "current_nonaggregate_expression",
            "input_fields_and_row_lets",
            "select_output_aliases_forbidden",
        ),
    )
    assert isinstance(_lookup(absent_key), Absent)
    unknown_key = replace(
        fact.key,
        operands=(
            "WINDOW",
            "Bool_when_known",
            "current_nonaggregate_expression",
            "input_fields_and_row_lets",
            "select_output_aliases_forbidden",
        ),
    )
    assert _lookup(unknown_key) == Unknown(CapabilityReasonCode.NOT_EVIDENCED)
    distinct = replace(fact, support=CapabilitySupport.EXPLICITLY_UNSUPPORTED)
    facts, complete, reason = cast(Any, capability_contexts.stage_clause_lookup_inputs)(
        fact.key
    )
    conflict = lookup_capability(
        fact.key,
        (*facts, distinct),
        domain_complete=complete,
        unknown_reason=reason,
    )
    assert conflict == Conflict(
        CapabilityReasonCode.CONFLICTING_EVIDENCE,
        (fact, distinct),
    )


# Phase 53 Slice 13 reader migration.

from __future__ import annotations

from dataclasses import replace
from typing import Any, cast

import pytest

import pietto.semantic.capability_aggregates as capability_aggregates
import pietto.semantic.capability_contexts as capability_contexts
import pietto.semantic.capability_inventory as capability_inventory
import pietto.semantic.capability_providers as capability_providers
import pietto.semantic.capability_signatures as capability_signatures
import pietto.semantic.capability_windows as capability_windows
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


def _facts(module: object, name: str) -> tuple[CapabilityFact, ...]:
    return cast(tuple[CapabilityFact, ...], getattr(module, name))


def _families() -> tuple[tuple[CapabilityFact, ...], ...]:
    return (
        _facts(capability_inventory, "_CAPABILITY_FACTS"),
        _facts(capability_signatures, "_CAPABILITY_SIGNATURE_FACTS"),
        _facts(capability_contexts, "_CAPABILITY_CONTEXT_FACTS"),
        _facts(capability_aggregates, "_AGGREGATE_CAPABILITY_FACTS"),
        _facts(capability_windows, "_WINDOW_CAPABILITY_FACTS"),
    )


def _all_facts() -> tuple[CapabilityFact, ...]:
    return tuple(fact for family in _families() for fact in family)


def _helper_inputs(
    key: CapabilityKey,
) -> tuple[tuple[CapabilityFact, ...], bool, CapabilityReasonCode | None]:
    inputs = capability_providers.canonical_capability_provider_inputs(key)
    return inputs.facts, inputs.domain_complete, inputs.unknown_reason


def _lookup(key: CapabilityKey) -> Found | Absent | Unknown | Conflict:
    facts, complete, reason = _helper_inputs(key)
    return lookup_capability(
        key,
        facts,
        domain_complete=complete,
        unknown_reason=reason,
    )


@pytest.mark.parametrize(
    "schema_group",
    (
        "inventory_logical_type",
        "inventory_literal",
        "inventory_parameter",
        "signature_scalar",
        "signature_operators",
        "context_stage",
        "context_clause",
        "aggregate_signature_and_algebra",
    ),
)
def test_all_populated_completeness_schemas_are_exact(schema_group: str) -> None:
    inventory, signatures, contexts, aggregates, _windows = _families()
    if schema_group == "inventory_logical_type":
        keys = tuple(
            fact.key
            for fact in inventory
            if fact.key.domain is CapabilityDomain.LOGICAL_TYPE
        )
        assert keys and all(_helper_inputs(key)[1] for key in keys)
        malformed = replace(keys[-1], operands=("future",))
    elif schema_group == "inventory_literal":
        keys = tuple(
            fact.key
            for fact in inventory
            if fact.key.domain is CapabilityDomain.LITERAL
        )
        assert keys and all(_helper_inputs(key)[1] for key in keys)
        malformed = replace(keys[0], operands=("Int",))
    elif schema_group == "inventory_parameter":
        keys = tuple(
            fact.key
            for fact in inventory
            if fact.key.domain is CapabilityDomain.PARAMETER
        )
        assert keys and all(_helper_inputs(key)[1] for key in keys)
        malformed = replace(keys[0], context="future_context")
    elif schema_group == "signature_scalar":
        keys = tuple(
            fact.key
            for fact in signatures
            if fact.key.domain is CapabilityDomain.SCALAR_FUNCTION
        )
        assert keys and all(_helper_inputs(key)[1] for key in keys)
        assert _helper_inputs(replace(keys[0], operation="future_builtin"))[1]
        malformed = replace(keys[0], operands=("Text", "future_tail"))
    elif schema_group == "signature_operators":
        keys = tuple(
            fact.key
            for fact in signatures
            if fact.key.domain is not CapabilityDomain.SCALAR_FUNCTION
        )
        assert keys and all(_helper_inputs(key)[1] for key in keys)
        malformed = replace(keys[0], operands=("Int", "unknown"))
    elif schema_group == "context_stage":
        keys = tuple(
            fact.key
            for fact in contexts
            if fact.key.domain is CapabilityDomain.EXPRESSION_STAGE
        )
        assert keys and all(_helper_inputs(key)[1] for key in keys)
        malformed = replace(keys[0], operands=("WINDOW",))
    elif schema_group == "context_clause":
        keys = tuple(
            fact.key for fact in contexts if fact.key.domain is CapabilityDomain.CLAUSE
        )
        assert keys and all(_helper_inputs(key)[1] for key in keys)
        malformed = replace(keys[0], operands=("ROW",))
    else:
        assert schema_group == "aggregate_signature_and_algebra"
        keys = tuple(fact.key for fact in aggregates)
        assert keys and all(_helper_inputs(key)[1] for key in keys)
        malformed = replace(keys[0], operands=keys[0].operands[:-1])
    assert _helper_inputs(malformed)[1] is False


def test_malformed_closed_future_dialect_extension_keys_are_unknown() -> None:
    clause = _facts(capability_contexts, "_CLAUSE_CAPABILITY_FACTS")[0].key
    keys = (
        CapabilityKey(
            CapabilityDomain.LOGICAL_TYPE,
            subject="implicit",
            operation="effective_nullability",
            operands=("future",),
            context="type_expression",
        ),
        CapabilityKey(
            CapabilityDomain.LITERAL,
            subject="integer",
            operation="result",
            operands=("Int",),
            context="expression",
        ),
        CapabilityKey(
            CapabilityDomain.PARAMETER,
            subject="future_parameter",
            operation="declare",
            operands=("name", "TypeExpr"),
            context="callable_declaration",
        ),
        CapabilityKey(
            CapabilityDomain.SCALAR_FUNCTION,
            subject="FutureType",
            operation="lower",
            operands=("Text", "unknown"),
            context="expression",
        ),
        CapabilityKey(
            CapabilityDomain.UNARY_OPERATOR,
            subject="Int",
            operation="+",
            operands=("Int", "PRESERVE_OPERAND"),
            context="expression",
        ),
        CapabilityKey(
            CapabilityDomain.EXPRESSION_STAGE,
            subject="literal_expression",
            operation="observed_stage",
            operands=("WINDOW",),
            context="expression",
        ),
        replace(
            clause,
            operands=(*clause.operands[:2], "future_shape", *clause.operands[3:]),
        ),
        replace(clause, dialect="postgresql"),
        replace(clause, dialect="postgresql", extension="future_extension"),
    )
    assert all(
        _lookup(key) == Unknown(CapabilityReasonCode.NOT_EVIDENCED) for key in keys
    )


def test_found_absent_unknown_conflict_precedence_and_duplicate_folding_are_exact() -> (
    None
):
    fact = _all_facts()[0]
    distinct = replace(fact, support=CapabilitySupport.EXPLICITLY_UNSUPPORTED)
    assert lookup_capability(fact.key, (fact,), domain_complete=True) == Found(fact)
    assert lookup_capability(fact.key, (fact, fact), domain_complete=True) == Found(
        fact
    )
    assert lookup_capability(
        fact.key, (fact, distinct), domain_complete=True
    ) == Conflict(CapabilityReasonCode.CONFLICTING_EVIDENCE, (fact, distinct))
    assert lookup_capability(
        fact.key, (distinct, fact), domain_complete=True
    ) == Conflict(CapabilityReasonCode.CONFLICTING_EVIDENCE, (distinct, fact))
    missing = replace(fact.key, subject="NoCatalogEntry")
    assert lookup_capability(missing, (fact,), domain_complete=True) == Absent(missing)
    assert lookup_capability(
        missing,
        (fact,),
        domain_complete=False,
        unknown_reason=CapabilityReasonCode.NOT_EVIDENCED,
    ) == Unknown(CapabilityReasonCode.NOT_EVIDENCED)
    with pytest.raises(ValueError, match="exact capability facts"):
        lookup_capability(
            fact.key,
            cast(Any, (fact, object())),
            domain_complete=True,
        )

from __future__ import annotations

from dataclasses import replace
from typing import Any, cast

import pytest

import pietto.semantic.capability_inventory as capability_inventory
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
    return cast(tuple[CapabilityFact, ...], getattr(capability_inventory, name))


def _all_facts() -> tuple[CapabilityFact, ...]:
    return _facts("_CAPABILITY_FACTS")


def _inputs(key: CapabilityKey) -> tuple[tuple[CapabilityFact, ...], bool]:
    function = cast(
        Any,
        getattr(capability_inventory, "inventory_lookup_inputs"),
    )
    return cast(tuple[tuple[CapabilityFact, ...], bool], function(key))


def _lookup(key: CapabilityKey) -> Found | Absent | Unknown | Conflict:
    facts, complete = _inputs(key)
    return lookup_capability(key, facts, domain_complete=complete)


def test_inventory_construction_rejects_exact_duplicates_but_preserves_conflicts() -> (
    None
):
    freeze = cast(Any, getattr(capability_inventory, "_freeze_inventory"))
    fact = _all_facts()[0]
    with pytest.raises(ValueError, match="duplicate"):
        freeze((fact, fact))
    conflicting = replace(fact, support=CapabilitySupport.EXPLICITLY_UNSUPPORTED)
    assert freeze((fact, conflicting)) == (fact, conflicting)


def test_decimal_precision_scale_is_one_bounded_supported_side_fact() -> None:
    key = CapabilityKey(
        CapabilityDomain.LOGICAL_TYPE,
        subject="Decimal",
        operation="precision_scale",
        operands=("Int", "Int"),
        context="type_expression",
    )
    result = _lookup(key)
    assert isinstance(result, Found)
    assert result.fact.support is CapabilitySupport.SUPPORTED
    non_decimal = replace(key, subject="Text")
    facts, complete = _inputs(non_decimal)
    assert facts
    assert complete is False
    assert lookup_capability(non_decimal, facts, domain_complete=complete) == Unknown(
        CapabilityReasonCode.NOT_EVIDENCED
    )


def test_seven_exact_completeness_schemas_and_unowned_domains_are_locked() -> None:
    complete = (
        CapabilityKey(
            CapabilityDomain.LOGICAL_TYPE,
            "Future",
            "catalog_membership",
            context="builtin_registry",
        ),
        CapabilityKey(
            CapabilityDomain.LOGICAL_TYPE,
            "future_kind",
            "declaration_kind",
            context="semantic_model",
        ),
        CapabilityKey(
            CapabilityDomain.LOGICAL_TYPE,
            "Decimal",
            "precision_scale",
            ("Int", "Int"),
            "type_expression",
        ),
        CapabilityKey(
            CapabilityDomain.LITERAL,
            "integer",
            "result",
            ("Int", "non_null"),
            "expression",
        ),
        CapabilityKey(
            CapabilityDomain.LITERAL,
            "Any",
            "result",
            context="expression",
        ),
        CapabilityKey(
            CapabilityDomain.PARAMETER,
            "constraint",
            "declare",
            ("name", "TypeExpr"),
            context="callable_declaration",
        ),
        CapabilityKey(
            CapabilityDomain.PARAMETER,
            "runtime_sql_parameter",
            "substitute",
            context="runtime_execution",
        ),
        CapabilityKey(
            CapabilityDomain.LOGICAL_TYPE,
            "implicit",
            "effective_nullability",
            ("unknown",),
            context="type_expression",
        ),
    )
    assert all(_inputs(key)[1] for key in complete)
    incomplete = (
        CapabilityKey(
            CapabilityDomain.LOGICAL_TYPE,
            operation="catalog_membership",
            context="builtin_registry",
        ),
        CapabilityKey(
            CapabilityDomain.LOGICAL_TYPE,
            operation="declaration_kind",
            context="semantic_model",
        ),
        replace(complete[2], operands=("Int",)),
        replace(complete[2], operands=("Int", "Int", "Int")),
        replace(complete[3], operands=()),
        replace(complete[3], operands=("Int", "non_null", "extra")),
        replace(complete[3], operands=("Bogus", "non_null")),
        replace(complete[3], operands=("Int", "Bogus")),
        replace(complete[3], subject="Integer"),
        CapabilityKey(
            CapabilityDomain.LITERAL,
            "future",
            "result",
            ("Future",),
            "expression",
        ),
        replace(complete[4], operands=("unexpected",)),
        replace(complete[5], operands=()),
        replace(complete[5], operands=("name", "TypeExpr", "extra")),
        replace(complete[5], operands=("name", "Bogus")),
        replace(complete[5], subject="Constraint"),
        replace(complete[6], operands=("unexpected",)),
        replace(complete[7], operands=()),
        replace(complete[7], operands=("unknown", "extra")),
        replace(complete[7], operands=("Bogus",)),
        replace(complete[7], subject="Implicit"),
        replace(complete[7], context="expression"),
    )
    for key in incomplete:
        facts, schema_complete = _inputs(key)
        assert facts
        assert schema_complete is False
        assert _lookup(key) == Unknown(CapabilityReasonCode.NOT_EVIDENCED)
    unowned = CapabilityKey(
        CapabilityDomain.AGGREGATE,
        subject="sum",
        operation="result",
    )
    assert _inputs(unowned) == ((), False)

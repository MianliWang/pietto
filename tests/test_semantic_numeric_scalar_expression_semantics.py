from __future__ import annotations

from typing import Any
from unittest.mock import ANY

import pytest

from _pietto_semantic_expressions import (
    ResolvedType,
    ValueFacts,
    diagnostics,
    emitted_sql,
    explained_relation,
    value_facts,
)

SOURCE_PREFIX = (
    "shape Order:\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    score: Float\n"
    "    weight: Float | None\n"
    "    status: Text\n"
    "    active: Bool\n"
    "    order_date: Date | None\n"
    "    price: Decimal\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize(
    ("expression_source", "expected_type"),
    [
        ("amount + tax", "Int"),
        ("amount - tax", "Int"),
        ("amount * tax", "Int"),
        ("score + weight", "Float"),
        ("score - weight", "Float"),
        ("score * weight", "Float"),
        ("amount + score", "Float"),
        ("score + amount", "Float"),
        ("amount * score", "Float"),
        ("score * amount", "Float"),
    ],
)
def test_int_float_binary_arithmetic_computed_projection_schema_is_locked(
    expression_source: str,
    expected_type: str,
) -> None:
    source = _projected(f"value = {expression_source}")
    field, projection = _value_field(source)

    assert projection["expression_kind"] == "bounded_expression"
    assert diagnostics(source) == ()
    assert field["type"]["name"] == expected_type
    nullable = "nullable" if "weight" in expression_source else "non_null"
    assert field["nullability"] == nullable
    assert projection["type"]["name"] == expected_type
    assert projection["type"]["nullability"] == nullable


def test_numeric_arithmetic_inside_where_comparison_is_locked() -> None:
    source = (
        SOURCE_PREFIX + "table filtered:\n"
        "    from orders\n"
        "    where amount + tax > 100\n"
        "    select:\n"
        "        amount\n"
    )

    # The operand types inside `where` are the projection types locked above.
    assert diagnostics(source) == ()
    assert (
        'WHERE (CAST("amount" AS bigint) + "tax") > 100'
        in emitted_sql(source)["filtered"]
    )


@pytest.mark.parametrize(
    ("expression_source", "expected_type", "expected_nullability"),
    [
        ("+amount", "Int", "non_null"),
        ("-amount", "Int", "non_null"),
        ("+weight", "Float", "nullable"),
        ("-weight", "Float", "nullable"),
    ],
)
def test_unary_numeric_semantics_remain_unchanged(
    expression_source: str,
    expected_type: str,
    expected_nullability: str,
) -> None:
    source = _projected(f"value = {expression_source}")
    field, projection = _value_field(source)

    assert diagnostics(source) == ()
    assert field["type"]["name"] == expected_type
    assert field["nullability"] == expected_nullability
    assert projection["type"]["name"] == expected_type
    assert projection["type"]["nullability"] == expected_nullability


@pytest.mark.parametrize(
    ("expression_source", "message"),
    [
        (
            "status + amount",
            ANY,
        ),
        (
            "active * amount",
            "Invalid operands for operator *: expected numeric operands",
        ),
        (
            "order_date - amount",
            "Invalid operands for operator -: a Date takes only `+` and `-` of whole "
            "days, and `-` of another Date; write `d + days(n)` to move it, add_months "
            "to move it by months, or read its parts with year, quarter, month, day, "
            "weekday, day_of_year, iso_year, iso_week or date_trunc",
        ),
    ],
)
def test_invalid_known_numeric_operands_reuse_s2105(
    expression_source: str,
    message: str,
) -> None:
    source = _projected(f"value = {expression_source}")

    assert _errors(source) == [("PIE-S2105", message)]
    assert value_facts(source, "projected", "value") == ValueFacts(
        "unknown", ResolvedType("<unknown>", "unknown"), "unknown"
    )


def test_unknown_numeric_operand_suppresses_s2105_cascade() -> None:
    source = _projected("value = missing + amount")

    assert _errors(source) == [("PIE-S2102", "Unknown field: missing")]
    assert "PIE-S2105" not in [item.code for item in diagnostics(source)]
    assert value_facts(source, "projected", "value") == ValueFacts(
        "unknown", ResolvedType("<unknown>", "unknown"), "unknown"
    )


def test_int_division_projects_an_int_field() -> None:
    source = _projected("value = amount / tax")
    field, _ = _value_field(source)

    # It checks, with the warning that it truncates in SQL.
    assert [item.code for item in diagnostics(source)] == ["PIE-S2106"]
    assert field["type"]["kind"] == "builtin"
    assert field["type"]["name"] == "Int"
    assert field["nullability"] == "nullable"
    assert value_facts(source, "projected", "value").kind == "known"


def test_decimal_multiplication_preserves_the_decimal_scalar_type() -> None:
    source = _projected("value = price * price")
    field, _ = _value_field(source)

    assert _errors(source) == []
    assert field["type"]["kind"] == "builtin"
    assert field["type"]["name"] == "Decimal"
    assert field["nullability"] == "non_null"


@pytest.mark.parametrize(
    ("projection", "expected"),
    [
        (
            "value = sum(1 + 2)",
            (
                "PIE-S2315",
                "Aggregate function sum takes a field, fields and number literals joined by `+`, `-` and `*`, `Float(...)` of these, or a conditional of these, of an Int, Float, Decimal or Duration type; select the expression under a name in one query and `sum` that name in another that reads it with `from`",
            ),
        ),
        (
            "value = count_distinct(len(status))",
            (
                "PIE-S2315",
                "Aggregate function count_distinct requires a direct field "
                "argument; expression arguments are not supported yet",
            ),
        ),
        (
            "value = sum(avg(amount))",
            ("PIE-S2311", "Nested aggregate avg() is not supported"),
        ),
        (
            "value = sum(amount) if any(o.amount > 0 for o in orders) else 1",
            (
                "PIE-S2310",
                "An output that computes over sum() cannot hold `any(...)` over a relation; select the sum() under a name in one query, then compute with that name in another that reads it with `from`",
            ),
        ),
    ],
)
def test_aggregate_expression_boundaries_remain_deferred(
    projection: str,
    expected: tuple[str, str],
) -> None:
    source = (
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(source) == [expected]


def test_having_takes_an_aggregate_of_an_expression() -> None:
    source = (
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = sum(amount)\n"
        "    having:\n"
        "        sum(amount + tax) > 1000\n"
    )

    assert _errors(source) == []


def _projected(projection: str) -> str:
    return (
        SOURCE_PREFIX + "table projected:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )


def _value_field(source: str) -> tuple[dict[str, Any], dict[str, Any]]:
    relation = explained_relation(source, "projected")
    (field,) = relation["output_schema"]["fields"]
    (projection,) = relation["projections"]
    return field, projection


def _errors(source: str) -> list[tuple[str, str]]:
    return [
        (item.code, item.message)
        for item in diagnostics(source)
        if item.severity == "error"
    ]

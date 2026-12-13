from __future__ import annotations

import pytest

from _pietto_semantic_public import Checked, checked, output_types, relation, run, sql

BASE_SHAPE = (
    "shape Order:\n"
    "    price: Decimal\n"
    "    discount: Decimal\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    score: Float\n"
    "    status: Text\n"
)


def test_decimal_int_add_subtract_scalar_matrix_returns_logical_decimal() -> None:
    result = checked(
        _source(
            "postgres.table",
            "table projected:\n"
            "    from orders\n"
            "    select:\n"
            "        decimal_plus_int = price + amount\n"
            "        int_plus_decimal = amount + price\n"
            "        decimal_minus_int = price - amount\n"
            "        int_minus_decimal = amount - price\n"
            "        decimal_times_int = price * amount\n"
            "        int_times_decimal = amount * price\n",
        )
    )

    assert _error_codes(result) == []
    assert output_types(result.source) == {
        alias: ("Decimal", "unknown")
        for alias in (
            "decimal_plus_int",
            "int_plus_decimal",
            "decimal_minus_int",
            "int_minus_decimal",
            "decimal_times_int",
            "int_times_decimal",
        )
    }


def test_decimal_int_aggregate_expressions_lower_and_render_sql() -> None:
    projections = (
        "total = sum(price + amount)\n"
        "        average = avg(price - amount)\n"
        "        known = count(price + amount)"
    )
    for connector, dialect, expected_fragments in (
        (
            "postgres.table",
            "postgres",
            (
                'SUM(("price" + "amount")) AS "total"',
                'AVG(("price" - "amount")) AS "average"',
                'COUNT(("price" + "amount")) AS "known"',
            ),
        ),
        (
            "mysql.table",
            "mysql",
            (
                "SUM((`price` + `amount`)) AS `total`",
                "AVG((`price` - `amount`)) AS `average`",
                "COUNT((`price` + `amount`)) AS `known`",
            ),
        ),
    ):
        source = _source(
            connector,
            "table aggregate_stats:\n"
            "    from orders\n"
            "    select:\n"
            f"        {projections}\n",
        )
        aggregate_stats = relation(source)

        assert output_types(source) == {
            "total": ("Decimal", "nullable"),
            "average": ("Decimal", "nullable"),
            "known": ("Int", "non_null"),
        }
        assert [
            (
                aggregate["projection_name"],
                aggregate["function"],
                aggregate["result_type"]["canonical_name"],
                [argument["expression_kind"] for argument in aggregate["arguments"]],
            )
            for aggregate in aggregate_stats["aggregates"]
        ] == [
            ("total", "sum", "Decimal", ["bounded_expression"]),
            ("average", "avg", "Decimal", ["bounded_expression"]),
            ("known", "count", "Int", ["bounded_expression"]),
        ]
        text = "\n".join(sql(source, dialect).values())
        for fragment in expected_fragments:
            assert fragment in text


@pytest.mark.parametrize(
    "projection",
    [
        "value = score + price",
        "value = price + score",
        "value = price % amount",
    ],
)
def test_decimal_int_modulo_and_float_decimal_remain_fail_closed(
    projection: str,
) -> None:
    result = checked(
        _source(
            "postgres.table",
            f"table projected:\n    from orders\n    select:\n        {projection}\n",
        )
    )

    assert _error_codes(result) == ["PIE-S2105"]


def test_decimal_int_division_remains_unknown_without_diagnostic() -> None:
    result = checked(
        _source(
            "postgres.table",
            "table projected:\n"
            "    from orders\n"
            "    select:\n"
            "        value = price / amount\n",
        )
    )

    assert result.diagnostics == ()
    assert output_types(result.source) == {"value": (None, "unknown")}


@pytest.mark.parametrize(
    "projection",
    [
        "value = sum(price + 1)",
        "value = sum(price + score)",
        "value = count_distinct(price + amount)",
        "value = min(price + amount + 1)",
        "value = max(price + amount + 1)",
    ],
)
def test_decimal_int_aggregate_boundaries_remain_fail_closed(
    projection: str,
) -> None:
    result = checked(
        _source(
            "postgres.table",
            "table aggregate_stats:\n"
            "    from orders\n"
            "    select:\n"
            f"        {projection}\n",
        )
    )

    assert _error_codes(result) == ["PIE-S2315"]


def test_aggregates_refuse_projection_aliases_and_read_lets_and_type_aliases() -> None:
    projection_alias = checked(
        _source(
            "postgres.table",
            "table aggregate_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        subtotal = price + amount\n"
            "        value = sum(subtotal)\n",
        )
    )
    assert "PIE-S2102" in _error_codes(projection_alias)

    let_name = checked(
        _source(
            "postgres.table",
            "query aggregate_stats:\n"
            "    from orders\n"
            "    let gross = price + amount\n"
            "    select:\n"
            "        value = sum(gross)\n",
        )
    )
    assert _error_codes(let_name) == []
    assert output_types(let_name.source) == {"value": ("Decimal", "nullable")}

    type_alias = checked(
        "type Money = Decimal(12, 2)\n"
        "shape Order:\n"
        "    money: Money\n"
        'source orders: Order = postgres.table("orders")\n'
        "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        value = sum(money)\n"
    )
    # A type alias argument reads as the Decimal it expands to.
    assert type_alias.diagnostics == ()
    assert output_types(type_alias.source) == {"value": ("Decimal", "nullable")}


def test_decimal_int_mvp_adds_no_public_precision_scale_fields() -> None:
    code, document = run(
        "explain",
        "type Money = Decimal(12, 2)\n"
        "shape Order:\n"
        "    money: Money\n"
        'source orders: Order = postgres.table("orders")\n'
        "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        value = sum(money)\n",
    )

    assert code == 0
    for type_ref in document["metadata"]["types"]:
        assert {"precision", "scale"}.isdisjoint(type_ref), type_ref


def _source(connector: str, relation: str) -> str:
    return BASE_SHAPE + f'source orders: Order = {connector}("orders")\n' + relation


def _error_codes(result: Checked) -> list[str]:
    return [
        diagnostic.code
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]

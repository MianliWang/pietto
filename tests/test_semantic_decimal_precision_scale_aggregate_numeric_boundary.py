from __future__ import annotations

import pytest

from _pietto_semantic_public import Checked, checked, output_types, relation, run, sql
from _pietto_semantic_messages import aggregate_argument, decimal_division, staging


def test_decimal_precision_scale_direct_aggregates_remain_logical_decimal() -> None:
    source = _source(
        "postgres.table",
        "table decimal_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        total = sum(amount)\n"
        "        average = avg(amount)\n"
        "        smallest = min(amount)\n"
        "        largest = max(amount)\n"
        "        known_amounts = count(amount)\n"
        "        unique_amounts = count_distinct(amount)\n",
    )

    assert checked(source).diagnostics == ()
    assert output_types(source) == {
        "total": ("Decimal", "nullable"),
        "average": ("Decimal", "nullable"),
        "smallest": ("Decimal", "nullable"),
        "largest": ("Decimal", "nullable"),
        "known_amounts": ("Int", "non_null"),
        "unique_amounts": ("Int", "non_null"),
    }


def test_decimal_precision_scale_aggregate_expressions_preserve_existing_boundary() -> (
    None
):
    source = _source(
        "postgres.table",
        "table decimal_expression_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        decimal_total = sum(amount + tax)\n"
        "        decimal_average = avg(amount - tax)\n"
        "        known_decimal_expression = count(amount + tax)\n",
    )

    assert output_types(source) == {
        "decimal_total": ("Decimal", "nullable"),
        "decimal_average": ("Decimal", "nullable"),
        "known_decimal_expression": ("Int", "non_null"),
    }
    # Each argument is Decimal arithmetic of unknown nullability.
    assert [
        (
            aggregate["projection_name"],
            [
                (argument["expression_kind"], _type(argument["type"]))
                for argument in aggregate["arguments"]
            ],
            _type(aggregate["result_type"]),
        )
        for aggregate in relation(source)["aggregates"]
    ] == [
        (
            "decimal_total",
            [("bounded_expression", ("Decimal", "unknown"))],
            ("Decimal", "nullable"),
        ),
        (
            "decimal_average",
            [("bounded_expression", ("Decimal", "unknown"))],
            ("Decimal", "nullable"),
        ),
        (
            "known_decimal_expression",
            [("bounded_expression", ("Decimal", "unknown"))],
            ("Int", "non_null"),
        ),
    ]
    text = "\n".join(sql(source).values())
    assert (
        'CAST(SUM(("amount" + "tax")) AS pg_catalog.numeric(32, 2)) AS "decimal_total"'
        in text
    )
    assert 'AVG(("amount" - "tax")) AS "decimal_average"' in text


def test_only_a_sum_converts_to_the_digits_of_its_type() -> None:
    for connector, dialect, total in (
        (
            "postgres.table",
            "postgres",
            'CAST(SUM("amount") AS pg_catalog.numeric(31, 2)) AS "total"',
        ),
        (
            "mysql.table",
            "mysql",
            "CAST(SUM(`amount`) AS DECIMAL(31, 2)) AS `total`",
        ),
    ):
        artifacts = sql(
            _source(
                connector,
                "table decimal_stats:\n"
                "    from orders\n"
                "    select:\n"
                "        total = sum(amount)\n"
                "        average = avg(amount - tax)\n"
                "        known_decimal_expression = count(amount + tax)\n"
                "        unique_amounts = count_distinct(amount)\n",
            ),
            dialect,
        )

        # An average has the target's own digits until the language gives it some.
        text = "\n".join(artifacts.values())
        assert total in text
        assert text.count("CAST(") == 1


def test_decimal_precision_scale_alias_aggregate_arguments_read_as_decimal() -> None:
    body = (
        "table decimal_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        alias_total = sum(money)\n"
        "        alias_average = avg(money)\n"
        "        alias_largest = max(money)\n"
        "        alias_mixed = sum(money + amount)\n"
    )
    for connector, dialect, expected in (
        (
            "postgres.table",
            "postgres",
            "SELECT\n"
            '    CAST(SUM("money") AS pg_catalog.numeric(31, 2)) AS "alias_total",\n'
            '    AVG("money") AS "alias_average",\n'
            '    MAX("money") AS "alias_largest",\n'
            '    CAST(SUM(("money" + "amount")) AS pg_catalog.numeric(32, 2))'
            ' AS "alias_mixed"\n'
            'FROM "orders"',
        ),
        (
            "mysql.table",
            "mysql",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
            "    CAST(SUM(`money`) AS DECIMAL(31, 2)) AS `alias_total`,\n"
            "    AVG(`money`) AS `alias_average`,\n"
            "    MAX(`money`) AS `alias_largest`,\n"
            "    CAST(SUM((`money` + `amount`)) AS DECIMAL(32, 2)) AS `alias_mixed`\n"
            "FROM `orders`",
        ),
    ):
        source = _source(connector, body)

        # The aggregate result is the logical, unparameterized Decimal the
        # alias's base type gives.
        assert output_types(source) == {
            name: ("Decimal", "nullable")
            for name in ("alias_total", "alias_average", "alias_largest", "alias_mixed")
        }
        assert list(sql(source, dialect).values()) == [expected]


@pytest.mark.parametrize(
    ("projection", "function_name", "way"),
    [
        # A `/` that reads a Decimal has no type; a literal alone is staged.
        ("value = sum(amount / tax)", "sum", decimal_division("sum")),
        ("value = sum(amount + 1)", "sum", None),
        ("value = sum(1.23)", "sum", staging("sum")),
        ("value = count(1)", "count", None),
    ],
)
def test_deferred_decimal_numeric_aggregate_boundaries_remain_s2315(
    projection: str,
    function_name: str,
    way: str | None,
) -> None:
    result = checked(
        _source(
            "postgres.table",
            "table decimal_stats:\n"
            "    from orders\n"
            "    select:\n"
            f"        {projection}\n",
        )
    )

    assert _errors(result) == [("PIE-S2315", aggregate_argument(function_name, way))]


@pytest.mark.parametrize(
    ("projection", "expected_code"),
    [
        ("value = 1.0 + amount", "PIE-S2105"),
    ],
)
def test_deferred_decimal_numeric_scalar_boundaries_remain_fail_closed(
    projection: str,
    expected_code: str,
) -> None:
    result = checked(
        _source(
            "postgres.table",
            "table decimal_values:\n"
            "    from orders\n"
            "    select:\n"
            f"        {projection}\n",
        )
    )

    assert [code for code, _ in _errors(result)] == [expected_code]


def test_public_type_surfaces_still_have_no_precision_scale_fields() -> None:
    code, document = run(
        "explain",
        _source(
            "postgres.table", "table t:\n    from orders\n    select:\n        money\n"
        ),
    )

    assert code == 0
    for type_ref in document["metadata"]["types"]:
        assert {"precision", "scale"}.isdisjoint(type_ref), type_ref


def _source(connector: str, relation: str) -> str:
    return (
        "type Money = Decimal(12, 2)\n"
        "shape Order:\n"
        "    amount: Decimal(12, 2)\n"
        "    tax: Decimal(12, 2)\n"
        "    money: Money\n"
        f'source orders: Order = {connector}("orders")\n'
        f"{relation}"
    )


def _type(type_ref: dict) -> tuple[str | None, str]:
    return type_ref["canonical_name"], type_ref["nullability"]


def _errors(result: Checked) -> list[tuple[str, str]]:
    return [
        (diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]

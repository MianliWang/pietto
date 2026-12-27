from __future__ import annotations

from typing import Any

import pytest

from _pietto_semantic_expressions import (
    ResolvedType,
    ValueFacts,
    diagnostics,
    emitted_sql,
    error_codes,
    expression_facts,
    run_json,
    value_facts,
)

BOUNDARY_SHAPE = (
    "shape Order:\n"
    "    status: Text\n"
    "    active: Bool\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    optional_amount: Int | None\n"
    "    score: Float\n"
    "    weight: Float | None\n"
    "    price: Decimal\n"
    "    discount: Decimal | None\n"
    "    order_date: Date | None\n"
    "    created_at: Timestamp\n"
)


def test_semantic_numeric_promotion_matrix_is_locked() -> None:
    source = (
        _source_prefix("postgres.table") + "table projected:\n"
        "    from orders\n"
        "    select:\n"
        "        int_literal = 1\n"
        "        decimal_literal = 1.5\n"
        "        float_literal = Float(1.5)\n"
        "        plus_amount = +amount\n"
        "        minus_weight = -weight\n"
        "        int_total = amount + tax\n"
        "        int_delta = amount - tax\n"
        "        int_product = amount * tax\n"
        "        mixed_total = amount + score\n"
        "        mixed_product = score * amount\n"
        "        float_total = score + weight\n"
        "        decimal_total = price + discount\n"
        "        decimal_delta = price - discount\n"
        "        modulo = amount % tax\n"
    )
    relation = _explained(source, "projected")

    assert error_codes(source) == []
    expected = {
        "int_literal": ("Int", "non_null", "literal"),
        "decimal_literal": ("Decimal", "non_null", "literal"),
        "float_literal": ("Float", "non_null", "literal"),
        "plus_amount": ("Int", "non_null", "bounded_expression"),
        "minus_weight": ("Float", "nullable", "bounded_expression"),
        "int_total": ("Int", "non_null", "bounded_expression"),
        "int_delta": ("Int", "non_null", "bounded_expression"),
        "int_product": ("Int", "non_null", "bounded_expression"),
        "mixed_total": ("Float", "non_null", "bounded_expression"),
        "mixed_product": ("Float", "non_null", "bounded_expression"),
        "float_total": ("Float", "nullable", "bounded_expression"),
        "decimal_total": ("Decimal", "nullable", "bounded_expression"),
        "decimal_delta": ("Decimal", "nullable", "bounded_expression"),
        "modulo": ("Int", "nullable", "bounded_expression"),
    }
    fields = {field["name"]: field for field in relation["output_schema"]["fields"]}
    projections = {item["name"]: item for item in relation["projections"]}
    for alias, (expected_name, expected_nullability, kind) in expected.items():
        assert projections[alias]["expression_kind"] == kind
        _assert_semantic_type(fields[alias], expected_name, expected_nullability)
        _assert_semantic_type(projections[alias], expected_name, expected_nullability)


@pytest.mark.parametrize(
    "projection",
    [
        "value = score + price",
        "value = status + status",
        "value = order_date + amount",
        "value = created_at - amount",
        "value = active + amount",
        "value = amount % score",
    ],
)
def test_decimal_and_unsupported_numeric_boundaries_fail_closed(
    projection: str,
) -> None:
    source = _projected_source("postgres.table", projection)

    assert error_codes(source) == ["PIE-S2105"]
    assert value_facts(source, "projected", "value") == ValueFacts(
        "unknown", ResolvedType("<unknown>", "unknown"), "unknown"
    )


@pytest.mark.parametrize(
    "projection",
    [
        "value = price / discount",
        "value = price / amount",
        "value = amount / price",
        "value = price % amount",
    ],
)
def test_decimal_division_is_a_decimal(projection: str) -> None:
    source = _projected_source("postgres.table", projection)
    relation = _explained(source, "projected")
    (field,) = relation["output_schema"]["fields"]

    warned = ["PIE-S2114"] if "/" in projection else []
    assert [code for code, *_ in diagnostics(source)] == warned
    _assert_semantic_type(field, "Decimal", "nullable")
    assert value_facts(source, "projected", "value").kind == "known"


@pytest.mark.parametrize(
    "projection", ["value = price / score", "value = score / price"]
)
def test_decimal_division_by_a_float_is_refused(projection: str) -> None:
    source = _projected_source("postgres.table", projection)

    assert error_codes(source) == ["PIE-S2105"]
    assert value_facts(source, "projected", "value").kind == "unknown"


def test_unknown_operand_suppresses_invalid_operand_cascade() -> None:
    source = _projected_source("postgres.table", "value = missing + amount")

    assert error_codes(source) == ["PIE-S2102"]
    assert "PIE-S2105" not in [item.code for item in diagnostics(source)]
    assert value_facts(source, "projected", "value").kind == "unknown"


def test_postgres_and_private_mysql_sql_for_accepted_expressions_is_stable() -> None:
    scalar_projection = (
        "plus_amount = +amount\n"
        "        minus_weight = -weight\n"
        "        int_total = amount + tax\n"
        "        mixed_total = amount + score\n"
        "        decimal_total = price + discount\n"
        "        decimal_delta = price - discount\n"
        "        modulo = amount % tax"
    )
    aggregate_projection = (
        "literal_total = sum(amount + 1)\n"
        "        literal_average = avg(score * 2)\n"
        "        decimal_total = sum(price + discount)\n"
        "        decimal_average = avg(price - discount)"
    )
    cases: tuple[tuple[str, str, tuple[str, ...]], ...] = (
        (
            "postgres.table",
            "postgres",
            (
                '+"amount" AS "plus_amount"',
                '-"weight" AS "minus_weight"',
                'CAST("amount" AS bigint) + "tax" AS "int_total"',
                '"amount" + "score" AS "mixed_total"',
                '"price" + "discount" AS "decimal_total"',
                '"price" - "discount" AS "decimal_delta"',
                'CAST("amount" AS bigint) % "tax" AS "modulo"',
                'COALESCE(CAST(SUM(CAST((CAST("amount" AS bigint) + 1) AS pg_catalog.int8)) AS pg_catalog.int8), 0) AS "literal_total"',
                "SUM((\"score\" * CAST('2.0' AS pg_catalog.float8)) + 0.0) / "
                "COUNT((\"score\" * CAST('2.0' AS pg_catalog.float8))) AS "
                '"literal_average"',
                'COALESCE(SUM(("price" + "discount")), 0) AS "decimal_total"',
                'AVG(("price" - "discount")) AS "decimal_average"',
            ),
        ),
        (
            "mysql.table",
            "mysql",
            (
                "`amount` + `tax` AS `int_total`",
                "`amount` + `score` AS `mixed_total`",
                "`price` + `discount` AS `decimal_total`",
                "`price` - `discount` AS `decimal_delta`",
                "`amount` % `tax` END AS `modulo`",
                "COALESCE(SUM((`amount` + 1)), 0) AS `literal_total`",
                "CASE WHEN ABS(SUM((`score` * 2.0e0))) < 1e300 THEN SUM((`score` * 2.0e0)) + 0e0 ELSE SUM((`score` * 2.0e0) * 0.5e0) * 2e0 END / COUNT((`score` * 2.0e0)) AS `literal_average`",
                "COALESCE(SUM((`price` + `discount`)), 0) AS `decimal_total`",
                "AVG((`price` - `discount`)) AS `decimal_average`",
            ),
        ),
    )

    for connector, dialect, expected_fragments in cases:
        sql = "\n".join(
            [
                *emitted_sql(
                    _projected_source(connector, scalar_projection), dialect
                ).values(),
                *emitted_sql(
                    _aggregate_source(connector, aggregate_projection), dialect
                ).values(),
            ]
        )
        for fragment in expected_fragments:
            assert fragment in sql


def test_sum_avg_numeric_expression_boundaries_are_locked() -> None:
    source = _aggregate_source(
        "postgres.table",
        "total = sum(amount + tax)\n"
        "        weighted = avg(score * weight)\n"
        "        decimal_total = sum(price + discount)\n"
        "        decimal_average = avg(price - discount)\n"
        "        literal_total = sum(amount + 1)\n"
        "        literal_average = avg(score * 2)",
    )
    fields = {
        field["name"]: field
        for field in _explained(source, "aggregate_stats")["output_schema"]["fields"]
    }

    assert error_codes(source) == []
    for name, expected_type in (
        ("total", "Int"),
        ("weighted", "Float"),
        ("decimal_total", "Decimal"),
        ("decimal_average", "Decimal"),
        ("literal_total", "Int"),
        ("literal_average", "Float"),
    ):
        nullability = "non_null" if name.endswith("total") else "nullable"
        _assert_semantic_type(fields[name], expected_type, nullability)

    (sql,) = emitted_sql(
        _aggregate_source(
            "postgres.table",
            "total = sum(amount + tax)\n"
            "        decimal_average = avg(price - discount)\n"
            "        literal_total = sum(amount + 1)",
        )
    ).values()
    assert '(CAST("amount" AS bigint) + "tax")' in sql
    assert 'AVG(("price" - "discount")) AS "decimal_average"' in sql
    assert '(CAST("amount" AS bigint) + 1)' in sql


@pytest.mark.parametrize(
    "projection",
    [
        "value = sum(1)",
        "value = avg(1)",
        "value = sum(1 + 2)",
        "value = avg(1.5 * 2)",
        "value = sum(price + score)",
        "value = sum(amount / tax)",
        "value = sum(amount % tax)",
        "value = count(1)",
        "value = min(amount % 1)",
        "value = max(score / 2)",
    ],
)
def test_unsupported_sum_avg_literal_and_expression_boundaries_fail_closed(
    projection: str,
) -> None:
    source = _aggregate_source("postgres.table", projection)

    assert error_codes(source) == ["PIE-S2315"]
    assert run_json("emit-sql", source, "--dialect", "postgres")["artifacts"] == []


def test_decimal_value_facts_keep_logical_types() -> None:
    source = (
        "shape PricedOrder:\n"
        "    price: Decimal(12, 2)\n"
        'source orders: PricedOrder = postgres.table("orders")\n'
        "table projected:\n"
        "    from orders\n"
        "    select:\n"
        "        price\n"
    )
    metadata = run_json("explain", source)["metadata"]
    ((source_field,),) = (entry["schema"]["fields"] for entry in metadata["sources"])
    (relation,) = metadata["relations"]
    (output_field,) = relation["output_schema"]["fields"]
    (projection,) = relation["projections"]

    for facts in (source_field, output_field, projection):
        _assert_semantic_type(facts, "Decimal", "non_null")
        assert set(facts["type"]).isdisjoint({"precision", "scale"})
    assert "Decimal(12, 2)" not in str(metadata)

    divided, division_diagnostics = expression_facts("price / price")
    assert divided.kind == "known"
    assert divided.resolved_type.name == "Decimal"
    assert divided.nullability == "nullable"
    assert [code for code, *_ in division_diagnostics] == ["PIE-S2114"]
    unary, unary_diagnostics = expression_facts("+price")
    assert unary.kind == "known"
    assert unary.resolved_type.name == "Decimal"
    assert unary.nullability == "non_null"
    assert unary_diagnostics == ()


def _source_prefix(connector: str) -> str:
    return BOUNDARY_SHAPE + f'source orders: Order = {connector}("orders")\n'


def _projected_source(connector: str, projections: str) -> str:
    return (
        _source_prefix(connector) + "table projected:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projections}\n"
    )


def _aggregate_source(connector: str, projections: str) -> str:
    return (
        _source_prefix(connector) + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projections}\n"
    )


def _explained(source: str, name: str) -> dict[str, Any]:
    (relation,) = (
        entry
        for entry in run_json("explain", source)["metadata"]["relations"]
        if entry["name"] == name
    )
    return relation


def _assert_semantic_type(
    facts: dict[str, Any], expected_name: str, expected_nullability: str
) -> None:
    assert facts["type"]["status"] == "known"
    assert facts["type"]["kind"] == "builtin"
    assert facts["type"]["name"] == expected_name
    assert facts["type"]["nullability"] == expected_nullability

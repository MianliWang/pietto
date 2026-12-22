from __future__ import annotations

from pathlib import Path

import pytest

import pietto.cli as cli

from _pietto_semantic_expressions import Analysis, ValueFacts, analysis
from _pietto_semantic_messages import aggregate_argument, staging, untyped

SOURCE_PREFIX = (
    "shape Order:\n"
    "    status: Text\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    score: Float\n"
    "    weight: Float | None\n"
    "    price: Decimal\n"
    "    discount: Decimal\n"
    "    active: Bool\n"
    'source orders: Order = postgres.table("orders")\n'
)


INT_AMOUNT_PREFIX = (
    'shape Order:\n    amount: Int\nsource orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize(
    (
        "projection",
        "expected_argument_type",
        "expected_argument_nullability",
        "expected_result_type",
    ),
    [
        ("value = sum(amount + 1)", "Int", "unknown", "Int"),
        ("value = sum(1 + amount)", "Int", "unknown", "Int"),
        ("value = sum(amount - 1)", "Int", "unknown", "Int"),
        ("value = sum(amount * 2)", "Int", "unknown", "Int"),
        ("value = sum(score + 1)", "Float", "unknown", "Float"),
        ("value = sum(amount + 1.5)", "Float", "unknown", "Float"),
        ("value = avg(amount + 1)", "Int", "unknown", "Float"),
        ("value = avg(score * 2)", "Float", "unknown", "Float"),
        ("value = avg(score + 1.5)", "Float", "unknown", "Float"),
    ],
)
def test_sum_avg_numeric_literal_expression_arguments_are_semantically_accepted(
    projection: str,
    expected_argument_type: str,
    expected_argument_nullability: str,
    expected_result_type: str,
) -> None:
    result = analysis(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )
    schema = result.schema()
    field = schema["value"]
    expression_type = result.projection("value")
    # The argument, read in the same row as a projection of its own.
    argument = projection.removeprefix("value = ").split("(", 1)[1][:-1]
    argument_type = analysis(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        value = {argument}\n"
    ).projection("value")

    assert _errors(result) == []
    _assert_field(field, expected_result_type, "nullable")
    _assert_value_type(
        expression_type,
        expected_result_type,
        "nullable",
    )
    _assert_value_type(
        argument_type,
        expected_argument_type,
        expected_argument_nullability,
    )


def test_qualified_field_and_unary_leaves_are_semantically_accepted() -> None:
    result = analysis(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        total = sum(+orders.amount + 1)\n"
        "        average = avg(-orders.score + 1.5)\n"
    )
    schema = result.schema()

    assert _errors(result) == []
    _assert_field(schema["total"], "Int", "nullable")
    _assert_field(schema["average"], "Float", "nullable")


def test_grouped_numeric_literal_aggregate_arguments_are_semantically_accepted() -> (
    None
):
    result = analysis(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = sum(amount + 1)\n"
        "        average = avg(score * 2)\n"
    )
    schema = result.schema()

    assert _errors(result) == []
    assert list(schema) == ["status", "total", "average"]
    _assert_field(schema["status"], "Text", "non_null")
    _assert_field(schema["total"], "Int", "nullable")
    _assert_field(schema["average"], "Float", "nullable")


def test_phase26_decimal_field_only_expression_arguments_remain_accepted() -> None:
    result = analysis(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        total = sum(price + discount)\n"
        "        average = avg(price - discount)\n"
    )
    schema = result.schema()

    assert _errors(result) == []
    _assert_field(schema["total"], "Decimal", "nullable")
    _assert_field(schema["average"], "Decimal", "nullable")


def test_cli_check_accepts_numeric_literal_aggregate_arguments(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "numeric-literal-aggregate.pietto",
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        total = sum(amount + 1)\n"
        "        average = avg(score * 2)\n",
    )

    assert cli.main(["check", str(path)]) == 0
    captured = capsys.readouterr()

    assert captured.err == ""
    assert captured.out == f"OK: {path}\n"


@pytest.mark.parametrize(
    ("projection", "function_name", "way"),
    [
        # Literals without a field, a call, a `/`, a `%` or a None operand are
        # staged; an argument without a type gets its cause and no way.
        ("value = sum(1)", "sum", staging("sum")),
        ("value = avg(1)", "avg", staging("avg")),
        ("value = sum(1 + 2)", "sum", staging("sum")),
        ("value = avg(1.5 * 2)", "avg", staging("avg")),
        (
            'value = sum(amount + "x")',
            "sum",
            untyped("sum", "`+` of Int and Text has no type"),
        ),
        (
            "value = sum(amount + True)",
            "sum",
            untyped("sum", "`+` of Int and Bool has no type"),
        ),
        ("value = sum(amount + None)", "sum", staging("sum")),
        ("value = sum(amount / tax)", "sum", staging("sum")),
        ("value = sum(amount % tax)", "sum", staging("sum")),
        ("value = sum(amount + len(status))", "sum", staging("sum")),
        ("value = count(1)", "count", None),
        ("value = min(amount % 1)", "min", None),
        ("value = max(score / 2)", "max", None),
        ("value = count_distinct(len(status))", "count_distinct", None),
    ],
)
def test_unsupported_literal_and_expression_shapes_still_use_s2315(
    projection: str,
    function_name: str,
    way: str | None,
) -> None:
    result = analysis(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [("PIE-S2315", aggregate_argument(function_name, way))]


@pytest.mark.parametrize(
    ("projection", "way"),
    [
        ("value = sum(price + 1)", None),
        # A Decimal beside a Float has no type: its cause and no way.
        (
            "value = sum(price + 1.5)",
            untyped(
                "sum",
                "a Decimal does not mix with a Float in `+`, `-` or `*`, here Decimal and Float",
            ),
        ),
        (
            "value = sum(price + score)",
            untyped(
                "sum",
                "a Decimal does not mix with a Float in `+`, `-` or `*`, here Decimal and Float",
            ),
        ),
    ],
)
def test_decimal_literal_multiplication_and_mixed_promotion_remain_deferred(
    projection: str, way: str | None
) -> None:
    result = analysis(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [("PIE-S2315", aggregate_argument("sum", way))]


@pytest.mark.parametrize(
    ("projection", "expected"),
    [
        (
            "value = sum(lower(status))",
            (
                "PIE-S2314",
                "Aggregate function sum expects Int, Float, or Decimal field "
                "argument, got Text",
            ),
        ),
        (
            "value = sum(avg(amount))",
            ("PIE-S2311", "Nested aggregate avg() is not supported"),
        ),
        (
            "value = sum(amount) if True else 1",
            (
                "PIE-S2310",
                "Aggregate composition requires scalar calls or arithmetic over direct aggregates, group keys and literals; invalid composition around sum(); select the sum() under a name in one query, then compute with that name in another that reads it with `from`",
            ),
        ),
    ],
)
def test_existing_primary_aggregate_diagnostics_remain_primary(
    projection: str,
    expected: tuple[str, str],
) -> None:
    result = analysis(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [expected]


@pytest.mark.parametrize(
    "projection",
    (
        "value = sum(1)",
        "value = sum(1 + 2)",
        "value = avg(1)",
        "value = count(1)",
        "value = count_distinct(1)",
        "value = min(1)",
        "value = max(1)",
    ),
)
def test_literal_only_aggregate_arguments_currently_fail_closed(
    projection: str,
) -> None:
    result = analysis(
        INT_AMOUNT_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )
    assert [
        diagnostic.code
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ] == ["PIE-S2315"]


def _errors(result: Analysis) -> list[tuple[str, str]]:
    return [
        (diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]


def _assert_field(
    field: ValueFacts,
    expected_type: str,
    expected_nullability: str,
) -> None:
    assert getattr(field, "resolved_type").kind == "builtin"
    assert getattr(field, "resolved_type").name == expected_type
    assert getattr(field, "nullability") == expected_nullability


def _assert_value_type(
    value_type: ValueFacts,
    expected_type: str,
    expected_nullability: str,
) -> None:
    assert getattr(value_type, "kind") != "unknown"
    assert getattr(value_type, "resolved_type").kind == "builtin"
    assert getattr(value_type, "resolved_type").name == expected_type
    assert getattr(value_type, "nullability") == expected_nullability


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path

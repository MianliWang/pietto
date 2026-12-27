from __future__ import annotations

import pytest

from _pietto_semantic_public import Checked, checked, output_types, relation
from _pietto_semantic_messages import aggregate_argument, staging

SOURCE_PREFIX = (
    "shape Order:\n"
    "    status: Text\n"
    "    active: Bool\n"
    "    amount: Decimal\n"
    "    quantity: Int\n"
    "    score: Float\n"
    "    order_date: Date | None\n"
    "    created_at: Timestamp\n"
    "    raw: Bytes\n"
    "    payload: Json\n"
    "    id: UUID\n"
    "    anything: Any | None\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize("relation_kind", ["table", "query"])
def test_no_group_decimal_aggregates_are_accepted(relation_kind: str) -> None:
    result = checked(
        SOURCE_PREFIX + f"{relation_kind} decimal_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        total_amount = sum(amount)\n"
        "        average_amount = avg(amount)\n"
        "        smallest_amount = min(amount)\n"
        "        largest_amount = max(amount)\n"
    )
    schema = _schema(result)

    assert _errors(result) == []
    assert list(schema) == [
        "total_amount",
        "average_amount",
        "smallest_amount",
        "largest_amount",
    ]
    for name, field in schema.items():
        _assert_field(field, "Decimal", _nullability(name))


def test_qualified_decimal_aggregate_arguments_are_accepted() -> None:
    result = checked(
        SOURCE_PREFIX + "table decimal_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        total_amount = sum(orders.amount)\n"
        "        average_amount = avg(orders.amount)\n"
        "        smallest_amount = min(orders.amount)\n"
        "        largest_amount = max(orders.amount)\n"
    )
    schema = _schema(result)

    assert _errors(result) == []
    for name, field in schema.items():
        _assert_field(field, "Decimal", _nullability(name))


def test_grouped_decimal_aggregate_projections_are_accepted() -> None:
    result = checked(
        SOURCE_PREFIX + "table decimal_order_stats_by_status:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total_amount = sum(amount)\n"
        "        average_amount = avg(amount)\n"
        "        smallest_amount = min(amount)\n"
        "        largest_amount = max(orders.amount)\n"
    )
    schema = _schema(result)

    assert _errors(result) == []
    assert list(schema) == [
        "status",
        "total_amount",
        "average_amount",
        "smallest_amount",
        "largest_amount",
    ]
    _assert_field(schema["status"], "Text", "non_null")
    for name in (
        "total_amount",
        "average_amount",
        "smallest_amount",
        "largest_amount",
    ):
        _assert_field(schema[name], "Decimal", _nullability(name))


def test_a_decimal_quotient_is_no_aggregate_argument() -> None:
    """An argument takes `+`, `-` and `*`: a quotient is staged."""
    result = checked(
        SOURCE_PREFIX + "table decimal_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        value = avg(amount / amount)\n"
    )

    assert _errors(result) == [("PIE-S2315", aggregate_argument("avg", staging("avg")))]


@pytest.mark.parametrize("function", ("sum", "avg", "min", "max"))
@pytest.mark.parametrize(
    "argument", ("amount + 1", "amount * (1 - amount)", "amount - 0.5")
)
def test_a_number_literal_may_join_a_decimal_aggregate_argument(
    function: str, argument: str
) -> None:
    result = checked(
        SOURCE_PREFIX + "table decimal_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        value = {function}({argument})\n"
    )

    assert _errors(result) == []
    _assert_field(_schema(result)["value"], "Decimal", _nullability(function))


def test_decimal_multiplication_preserves_the_decimal_scalar_type() -> None:
    result = checked(
        SOURCE_PREFIX + "table decimal_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        value = amount * amount\n"
    )
    field = _schema(result)["value"]

    assert _errors(result) == []
    _assert_field(field, "Decimal", "non_null")


@pytest.mark.parametrize(
    ("projection", "function_name", "way"),
    [
        # Literals without a field are staged: fields alone cannot write them.
        ("value = sum(1 + 2)", "sum", staging("sum")),
        ("value = avg(1.5 * 2)", "avg", staging("avg")),
        ("value = min(quantity % quantity)", "min", None),
        ("value = max(score / score)", "max", None),
        ("value = count_distinct(len(status))", "count_distinct", None),
    ],
)
def test_existing_aggregate_expression_argument_diagnostics_remain_deferred(
    projection: str,
    function_name: str,
    way: str | None,
) -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [("PIE-S2315", aggregate_argument(function_name, way))]


@pytest.mark.parametrize(
    ("function_name", "field_name", "actual_type", "expected"),
    [
        ("sum", "active", "Bool", "Int, Float, Decimal, or Duration"),
        ("avg", "status", "Text", "Int, Float, Decimal, or Duration"),
        ("sum", "order_date", "Date", "Int, Float, Decimal, or Duration"),
        ("avg", "created_at", "Timestamp", "Int, Float, Decimal, or Duration"),
        ("sum", "raw", "Bytes", "Int, Float, Decimal, or Duration"),
        ("avg", "payload", "Json", "Int, Float, Decimal, or Duration"),
        ("sum", "id", "UUID", "Int, Float, Decimal, or Duration"),
        ("avg", "anything", "Any", "Int, Float, Decimal, or Duration"),
        (
            "min",
            "active",
            "Bool",
            "Int, Float, Decimal, Date, Timestamp, Duration, or Instant",
        ),
        (
            "max",
            "status",
            "Text",
            "Int, Float, Decimal, Date, Timestamp, Duration, or Instant",
        ),
        (
            "min",
            "raw",
            "Bytes",
            "Int, Float, Decimal, Date, Timestamp, Duration, or Instant",
        ),
        (
            "max",
            "payload",
            "Json",
            "Int, Float, Decimal, Date, Timestamp, Duration, or Instant",
        ),
        (
            "min",
            "id",
            "UUID",
            "Int, Float, Decimal, Date, Timestamp, Duration, or Instant",
        ),
        (
            "max",
            "anything",
            "Any",
            "Int, Float, Decimal, Date, Timestamp, Duration, or Instant",
        ),
    ],
)
def test_decimal_aggregate_slice_preserves_unsupported_direct_field_types(
    function_name: str,
    field_name: str,
    actual_type: str,
    expected: str,
) -> None:
    result = checked(
        SOURCE_PREFIX + "table decimal_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        value = {function_name}({field_name})\n"
    )

    # A sum of a Bool field names the conditional count, a min of one the
    # test of every row of the group.
    hint = {
        ("sum", "Bool"): "; count with `sum(1 for o in group if o.active)`",
        ("min", "Bool"): "; for a test of the group write "
        "`all(o.active for o in group)`",
        (
            "max",
            "Text",
        ): f"; write `first({field_name}, order by {field_name} desc, ...)` "
        "(not on MySQL); the order has to end in a unique key",
    }.get((function_name, actual_type), "")
    assert _errors(result) == [
        (
            "PIE-S2314",
            f"Aggregate function {function_name} expects {expected} field "
            f"argument, got {actual_type}{hint}",
        )
    ]


@pytest.mark.parametrize(
    ("projection", "expected"),
    [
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
        (
            "sum(amount)",
            ("PIE-S2313", "Aggregate sum() projection requires an explicit alias"),
        ),
        (
            "status\n        value = sum(amount)",
            (
                "PIE-S2312",
                "Aggregate projections cannot be mixed with non-aggregate projections without GROUP BY; group by the other fields, or select only aggregates here and add the other columns in another query that reads this one with `from`",
            ),
        ),
        # A quotient of a Decimal aggregate has no type and is an aggregate projection.
        (
            "status\n        value = sum(amount) / 2",
            (
                "PIE-S2312",
                "Aggregate projections cannot be mixed with non-aggregate projections without GROUP BY; group by the other fields, or select only aggregates here and add the other columns in another query that reads this one with `from`",
            ),
        ),
        (
            "value = sum(amount) / 2\n        place = rank() window(order by status)",
            (
                "PIE-S2312",
                "Aggregate projections cannot be mixed with non-aggregate projections without GROUP BY; group by the other fields, or select only aggregates here and add the other columns in another query that reads this one with `from`",
            ),
        ),
    ],
)
def test_existing_decimal_aggregate_invalid_shapes_keep_existing_diagnostics(
    projection: str,
    expected: tuple[str, str],
) -> None:
    result = checked(
        SOURCE_PREFIX + "table decimal_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [expected]


def test_decimal_aggregate_in_invalid_context_remains_rejected() -> None:
    result = checked(
        SOURCE_PREFIX + "table decimal_order_stats:\n"
        "    from orders\n"
        "    where sum(amount) > 0\n"
        "    select:\n"
        "        amount\n"
    )

    assert _errors(result) == [
        (
            "PIE-S2308",
            "Aggregate sum() is not allowed in where clause; use it only as a direct aliased select projection; to test each group, select it under a name after `group by`, such as `total = sum(x)`, and write `having total > 0`",
        )
    ]


def test_decimal_aggregate_missing_field_uses_unresolved_field_diagnostic_only() -> (
    None
):
    result = checked(
        SOURCE_PREFIX + "table decimal_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        value = sum(missing)\n"
    )

    assert _errors(result) == [("PIE-S2102", "Unknown field: missing")]


def test_projection_alias_is_not_a_decimal_aggregate_argument() -> None:
    result = checked(
        SOURCE_PREFIX + "table decimal_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        subtotal = quantity + quantity\n"
        "        value = sum(subtotal)\n"
    )

    assert _errors(result) == [("PIE-S2102", "Unknown field: subtotal")]


def test_decimal_aggregate_results_read_the_decimal_argument() -> None:
    source = (
        SOURCE_PREFIX + "table decimal_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        total = sum(amount)\n"
        "        average = avg(amount)\n"
        "        smallest = min(amount)\n"
        "        largest = max(amount)\n"
        "        distinct_amounts = count_distinct(amount)\n"
    )

    # Each aggregate reads the non-null Decimal field; count_distinct counts it.
    assert [
        (
            aggregate["function"],
            [_type(argument["type"]) for argument in aggregate["arguments"]],
            _type(aggregate["result_type"]),
        )
        for aggregate in relation(source)["aggregates"]
    ] == [
        (function, [("Decimal", "non_null")], result)
        for function, result in (
            ("sum", ("Decimal", "non_null")),
            ("avg", ("Decimal", "nullable")),
            ("min", ("Decimal", "nullable")),
            ("max", ("Decimal", "nullable")),
            ("count_distinct", ("Int", "non_null")),
        )
    ]


def _type(type_ref: dict) -> tuple[str | None, str]:
    return type_ref["canonical_name"], type_ref["nullability"]


def _schema(result: Checked) -> dict[str, tuple[str | None, str]]:
    return output_types(result.source)


def _errors(result: Checked) -> list[tuple[str, str]]:
    return [
        (diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]


def _nullability(name: str) -> str:
    """Only a sum has a value over no rows, 0."""
    return "non_null" if name in ("sum", "total_amount") else "nullable"


def _assert_field(
    field: tuple[str | None, str], expected_type: str, expected_nullability: str
) -> None:
    assert field == (expected_type, expected_nullability)

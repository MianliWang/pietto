from __future__ import annotations

import pytest

from _pietto_semantic_public import Checked, checked, output_types

SOURCE_PREFIX = (
    "shape Order:\n"
    "    status: Text\n"
    "    active: Bool\n"
    "    amount: Int\n"
    "    score: Float\n"
    "    price: Decimal\n"
    "    order_date: Date | None\n"
    "    created_at: Timestamp\n"
    "    raw: Bytes\n"
    "    payload: Json\n"
    "    id: UUID\n"
    "    anything: Any | None\n"
    'source orders: Order = postgres.table("orders")\n'
)


def test_count_star_remains_valid_int_non_null() -> None:
    result = checked(
        SOURCE_PREFIX + "table order_counts:\n"
        "    from orders\n"
        "    select:\n"
        "        total = count()\n"
    )
    schema = _schema(result)

    assert _errors(result) == []
    assert list(schema) == ["total"]
    _assert_field(schema["total"], "Int", "non_null")


@pytest.mark.parametrize("relation_kind", ["table", "query"])
def test_no_group_count_field_accepts_concrete_bound_field_types(
    relation_kind: str,
) -> None:
    projections = (
        ("known_statuses", "status"),
        ("known_active", "active"),
        ("known_amounts", "amount"),
        ("known_scores", "score"),
        ("known_prices", "price"),
        ("known_order_dates", "order_date"),
        ("known_created_at", "created_at"),
        ("known_raw", "raw"),
        ("known_payloads", "payload"),
        ("known_ids", "id"),
    )
    select_body = "".join(
        f"        {alias} = count({field_name})\n" for alias, field_name in projections
    )
    result = checked(
        SOURCE_PREFIX + f"{relation_kind} order_completeness:\n"
        "    from orders\n"
        "    select:\n"
        f"{select_body}"
    )
    schema = _schema(result)

    assert _errors(result) == []
    assert list(schema) == [alias for alias, _ in projections]
    for alias, _ in projections:
        _assert_field(schema[alias], "Int", "non_null")


def test_no_group_qualified_count_field_is_accepted() -> None:
    result = checked(
        SOURCE_PREFIX + "table order_completeness:\n"
        "    from orders\n"
        "    select:\n"
        "        known_amounts = count(orders.amount)\n"
        "        known_created_at = count(orders.created_at)\n"
    )
    schema = _schema(result)

    assert _errors(result) == []
    assert list(schema) == ["known_amounts", "known_created_at"]
    _assert_field(schema["known_amounts"], "Int", "non_null")
    _assert_field(
        schema["known_created_at"],
        "Int",
        "non_null",
    )


def test_grouped_count_field_projection_is_accepted() -> None:
    result = checked(
        SOURCE_PREFIX + "table order_completeness_by_status:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        known_amounts = count(amount)\n"
    )
    schema = _schema(result)

    assert _errors(result) == []
    assert list(schema) == ["status", "known_amounts"]
    _assert_field(schema["status"], "Text", "non_null")
    _assert_field(schema["known_amounts"], "Int", "non_null")


def test_grouped_qualified_count_field_projection_is_accepted() -> None:
    result = checked(
        SOURCE_PREFIX + "table order_completeness_by_status:\n"
        "    from orders\n"
        "    group by:\n"
        "        orders.status\n"
        "    select:\n"
        "        orders.status\n"
        "        known_scores = count(orders.score)\n"
    )
    schema = _schema(result)

    assert _errors(result) == []
    assert list(schema) == ["status", "known_scores"]
    _assert_field(schema["status"], "Text", "non_null")
    _assert_field(schema["known_scores"], "Int", "non_null")


def test_count_expression_semantic_mvp_accepts_former_deferred_field_bearing_cases() -> (
    None
):
    result = checked(
        SOURCE_PREFIX + "table order_completeness:\n"
        "    from orders\n"
        "    select:\n"
        "        known_values = count(amount + amount)\n"
        "        known_statuses = count(lower(status))\n"
    )
    schema = _schema(result)

    assert _errors(result) == []
    assert list(schema) == ["known_values", "known_statuses"]
    _assert_field(schema["known_values"], "Int", "non_null")
    _assert_field(
        schema["known_statuses"],
        "Int",
        "non_null",
    )


def test_count_any_field_is_rejected_with_existing_unsupported_type_diagnostic() -> (
    None
):
    result = checked(
        SOURCE_PREFIX + "table order_completeness:\n"
        "    from orders\n"
        "    select:\n"
        "        known_anything = count(anything)\n"
    )

    assert _errors(result) == [
        (
            "PIE-S2314",
            "Aggregate function count expects concrete non-Any field argument, got Any",
        )
    ]


def test_count_missing_field_uses_existing_unresolved_field_diagnostic_only() -> None:
    result = checked(
        SOURCE_PREFIX + "table order_completeness:\n"
        "    from orders\n"
        "    select:\n"
        "        known_missing = count(missing)\n"
    )

    assert _errors(result) == [("PIE-S2102", "Unknown field: missing")]


@pytest.mark.parametrize(
    ("projection", "expected"),
    [
        (
            "known_values = count(amount, status)",
            (
                "PIE-S2309",
                "Aggregate function count expects 0 or 1 arguments, got 2",
            ),
        ),
        (
            "known_values = count(1)",
            (
                "PIE-S2315",
                "Aggregate function count requires a direct field argument; "
                "expression arguments are not supported yet",
            ),
        ),
        (
            'known_values = count("x")',
            (
                "PIE-S2315",
                "Aggregate function count requires a direct field argument; "
                "expression arguments are not supported yet",
            ),
        ),
        (
            "known_values = count(count())",
            ("PIE-S2311", "Nested aggregate count() is not supported"),
        ),
        (
            "known_values = count(amount) if True else 1",
            (
                "PIE-S2310",
                "Aggregate composition requires scalar calls or arithmetic over direct aggregates, group keys and literals; invalid composition around count(); select the count() under a name in one query, then compute with that name in another that reads it with `from`",
            ),
        ),
        (
            "count(amount)",
            ("PIE-S2313", "Aggregate count() projection requires an explicit alias"),
        ),
    ],
)
def test_count_field_invalid_projection_shapes_use_existing_diagnostics(
    projection: str,
    expected: tuple[str, str],
) -> None:
    result = checked(
        SOURCE_PREFIX + "table order_completeness:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [expected]


def test_mixed_no_group_count_field_projection_remains_rejected() -> None:
    result = checked(
        SOURCE_PREFIX + "table order_completeness:\n"
        "    from orders\n"
        "    select:\n"
        "        status\n"
        "        known_amounts = count(amount)\n"
    )

    assert _errors(result) == [
        (
            "PIE-S2312",
            "Aggregate projections cannot be mixed with non-aggregate "
            "projections without GROUP BY; group by the other fields, or select only aggregates here and add the other columns, such as a constant, in another query that reads this one with `from`",
        )
    ]


def test_count_field_in_invalid_context_remains_rejected() -> None:
    result = checked(
        SOURCE_PREFIX + "table order_completeness:\n"
        "    from orders\n"
        "    where count(amount) > 0\n"
        "    select:\n"
        "        amount\n"
    )

    assert _errors(result) == [
        (
            "PIE-S2308",
            "Aggregate count() is not allowed in where clause; use it only as a direct aliased select projection; to test each group, select it under a name after `group by`, such as `total = count(x)`, and write `having total > 0`",
        )
    ]


def test_existing_sum_avg_min_max_semantics_remain_unchanged() -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        total = count()\n"
        "        revenue = sum(amount)\n"
        "        average_score = avg(score)\n"
        "        first_order_date = min(order_date)\n"
        "        latest_created_at = max(created_at)\n"
    )
    schema = _schema(result)

    assert _errors(result) == []
    _assert_field(schema["total"], "Int", "non_null")
    _assert_field(schema["revenue"], "Int", "nullable")
    _assert_field(
        schema["average_score"],
        "Float",
        "nullable",
    )
    _assert_field(schema["first_order_date"], "Date", "nullable")
    _assert_field(
        schema["latest_created_at"],
        "Timestamp",
        "nullable",
    )


@pytest.mark.parametrize(
    ("projection", "expected"),
    [
        (
            "value = sum(status)",
            (
                "PIE-S2314",
                "Aggregate function sum expects Int, Float, or Decimal field "
                "argument, got Text",
            ),
        ),
        (
            "value = avg(status)",
            (
                "PIE-S2314",
                "Aggregate function avg expects Int, Float, or Decimal field "
                "argument, got Text",
            ),
        ),
        (
            "value = min(status)",
            (
                "PIE-S2314",
                "Aggregate function min expects Int, Float, Decimal, Date, or "
                "Timestamp field argument, got Text",
            ),
        ),
        (
            "value = max(active)",
            (
                "PIE-S2314",
                "Aggregate function max expects Int, Float, Decimal, Date, or "
                "Timestamp field argument, got Bool; for a test of the group write "
                "`any(o.active for o in group)`",
            ),
        ),
    ],
)
def test_existing_sum_avg_min_max_diagnostics_remain_covered(
    projection: str,
    expected: tuple[str, str],
) -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [expected]


def _schema(result: Checked) -> dict[str, tuple[str | None, str]]:
    return output_types(result.source)


def _errors(result: Checked) -> list[tuple[str, str]]:
    return [
        (diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]


def _assert_field(
    field: tuple[str | None, str], expected_type: str, expected_nullability: str
) -> None:
    assert field == (expected_type, expected_nullability)

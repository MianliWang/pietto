from __future__ import annotations

import pytest

from _pietto_semantic_public import Checked, checked, output_types


SOURCE_PREFIX = (
    "enum Status:\n"
    "    active\n"
    "    paused\n"
    "shape Order:\n"
    "    region: Text\n"
    "    status: Text\n"
    "    enum_status: Status\n"
    "    active: Bool\n"
    "    optional_active: Bool | None\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    score: Float\n"
    "    weight: Float | None\n"
    "    payload: Json\n"
    "    raw: Bytes\n"
    "    id: UUID\n"
    "    anything: Any | None\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize(
    ("projection", "expected_argument_type", "expected_nullability"),
    [
        ("known_values = count(amount + tax)", "Int", "unknown"),
        ("known_values = count(amount + 1)", "Int", "unknown"),
        ("known_values = count(+amount)", "Int", "non_null"),
        ("known_values = count(amount % tax)", "Int", "unknown"),
        ("known_values = count(score * weight)", "Float", "unknown"),
        ("known_values = count(lower(status))", "Text", "non_null"),
        ("known_values = count(trim(status))", "Text", "non_null"),
        ("known_values = count(len(status))", "Int", "non_null"),
        (
            "known_values = count(active and True)",
            "Bool",
            "unknown",
        ),
        (
            "known_values = count(active or optional_active)",
            "Bool",
            "unknown",
        ),
    ],
)
def test_no_group_count_expression_arguments_are_semantically_accepted(
    projection: str,
    expected_argument_type: str,
    expected_nullability: str,
) -> None:
    result = checked(
        SOURCE_PREFIX + "table order_counts:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )
    relation = _relation(result)
    schema = relation

    assert _errors(result) == []
    _assert_field(schema["known_values"], "Int", "non_null")


def test_grouped_count_expression_arguments_are_semantically_accepted() -> None:
    result = checked(
        SOURCE_PREFIX + "table grouped_order_counts:\n"
        "    from orders\n"
        "    group by:\n"
        "        region\n"
        "    select:\n"
        "        region\n"
        "        known_amounts = count(amount + tax)\n"
        "        known_statuses = count(lower(status))\n"
        "        known_active = count(active and optional_active)\n"
    )
    relation = _relation(result)
    schema = relation

    assert _errors(result) == []
    assert list(schema) == [
        "region",
        "known_amounts",
        "known_statuses",
        "known_active",
    ]
    _assert_field(schema["region"], "Text", "non_null")
    _assert_field(schema["known_amounts"], "Int", "non_null")
    _assert_field(
        schema["known_statuses"],
        "Int",
        "non_null",
    )
    _assert_field(schema["known_active"], "Int", "non_null")


def test_qualified_field_leaves_count_as_resolved_direct_input_leaves() -> None:
    result = checked(
        SOURCE_PREFIX + "table order_counts:\n"
        "    from orders\n"
        "    select:\n"
        "        known_values = count(orders.amount + 1)\n"
        "        known_statuses = count(lower(orders.status))\n"
    )
    relation = _relation(result)
    schema = relation

    assert _errors(result) == []
    _assert_field(schema["known_values"], "Int", "non_null")
    _assert_field(
        schema["known_statuses"],
        "Int",
        "non_null",
    )


@pytest.mark.parametrize(
    "projection",
    [
        "known_values = count(1)",
        'known_values = count("x")',
        "known_values = count(True)",
        "known_values = count(1 + 2)",
        "known_values = count(amount > 1)",
        "known_values = count(1 <= amount <= 10)",
        "known_values = count(amount is None)",
        "known_values = count(anything is None)",
        "known_values = count(enum_status is None)",
        'known_values = count(matches(status, "active"))',
    ],
)
def test_literal_only_and_leaf_policy_risks_remain_deferred(
    projection: str,
) -> None:
    result = checked(
        SOURCE_PREFIX + "table order_counts:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [
        (
            "PIE-S2315",
            "Aggregate function count requires a direct field argument; "
            "expression arguments are not supported yet",
        )
    ]


def test_projection_alias_leaf_still_uses_unresolved_field_diagnostic() -> None:
    result = checked(
        SOURCE_PREFIX + "table order_counts:\n"
        "    from orders\n"
        "    select:\n"
        "        subtotal = amount + tax\n"
        "        known_values = count(subtotal + tax)\n"
    )

    assert _errors(result) == [("PIE-S2102", "Unknown field: subtotal")]


def test_direct_any_and_enum_count_field_rejections_remain_unchanged() -> None:
    for projection in (
        "known_values = count(anything)",
        "known_values = count(enum_status)",
    ):
        result = checked(
            SOURCE_PREFIX + "table order_counts:\n"
            "    from orders\n"
            "    select:\n"
            f"        {projection}\n"
        )

        assert _errors(result) == [
            (
                "PIE-S2314",
                "Aggregate function count expects concrete non-Any field argument, "
                f"got {'Any' if 'anything' in projection else 'Status'}",
            )
        ]


@pytest.mark.parametrize(
    ("projection", "expected"),
    [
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
    ],
)
def test_nested_aggregate_and_composition_diagnostics_are_preserved(
    projection: str,
    expected: tuple[str, str],
) -> None:
    result = checked(
        SOURCE_PREFIX + "table order_counts:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [expected]


def test_count_expression_inside_satisfying_remains_invalid_context() -> None:
    result = checked(
        SOURCE_PREFIX + "table grouped_order_counts:\n"
        "    from orders\n"
        "    group by:\n"
        "        region\n"
        "    select:\n"
        "        region\n"
        "        known_values = count(amount + tax)\n"
        "    having:\n"
        "        count(amount + tax) > 0\n"
    )

    assert _errors(result) == [
        (
            "PIE-S2308",
            "Aggregate count() is not allowed in having clause; "
            "use it only as a direct aliased select projection; `having` reads it by the name its select item gives it in a query with `group by`, such as `having total > 0` after `total = count(x)`",
        )
    ]


def _relation(result: Checked) -> dict[str, tuple[str | None, str]]:
    name = result.source.rsplit("\ntable ", 1)[-1].split(":", 1)[0]
    return output_types(result.source, name)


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

from __future__ import annotations

import pytest

from _pietto_semantic_public import check, output_types


SOURCE_PREFIX = (
    "shape Order:\n"
    "    status: Text\n"
    "    amount: Int\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize("relation_kind", ["table", "query"])
def test_direct_aliased_count_projection_is_semantically_accepted(
    relation_kind: str,
) -> None:
    source = (
        SOURCE_PREFIX + f"{relation_kind} paid_order_stats:\n"
        "    from orders\n"
        '    where status == "paid"\n'
        "    select:\n"
        "        total = count()\n"
    )

    assert _errors(source) == []
    assert output_types(source, "paid_order_stats") == {"total": ("Int", "non_null")}


def test_sum_and_avg_are_no_group_aggregates_not_scalar_functions() -> None:
    source = (
        SOURCE_PREFIX + "table paid_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        revenue = sum(amount)\n"
        "        average = avg(amount)\n"
    )

    assert _errors(source) == []
    assert output_types(source, "paid_order_stats") == {
        "revenue": ("Int", "nullable"),
        "average": ("Float", "nullable"),
    }


@pytest.mark.parametrize(
    ("source", "expected"),
    [
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        total = count(amount, status)\n",
            (
                "PIE-S2309",
                "Aggregate function count expects 0 or 1 arguments, got 2",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    where count() > 0\n"
            "    select:\n"
            "        status\n",
            (
                "PIE-S2308",
                "Aggregate count() is not allowed in where clause; use it only as a direct aliased select projection; to test each group, select it under a name after `group by`, such as `total = count(x)`, and write `having total > 0`",
            ),
        ),
        (
            "shape Order:\n    amount: Int\n    has_rows = check(count() > 0)\n",
            (
                "PIE-S2308",
                "Aggregate count() is not allowed in shape check; "
                "use it only as a direct aliased select projection",
            ),
        ),
        (
            "derive total() -> Int:\n    return count()\n",
            (
                "PIE-S2308",
                "Aggregate count() is not allowed in derive body; "
                "use it only as a direct aliased select projection",
            ),
        ),
        (
            "shape Order:\n    total: Int derive count()\n",
            (
                "PIE-S2308",
                "Aggregate count() is not allowed in field derive body; "
                "use it only as a direct aliased select projection",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        status\n"
            "    order by:\n"
            "        count()\n",
            (
                "PIE-S2308",
                "Aggregate count() is not allowed in order by; "
                "use it only as a direct aliased select projection",
            ),
        ),
        (
            SOURCE_PREFIX
            + "table paid_order_stats:\n    from orders\n    select:\n        total = count() if True else 1\n",
            (
                "PIE-S2310",
                "Aggregate composition requires scalar calls or arithmetic over direct aggregates, group keys and literals; invalid composition around count(); select the count() under a name in one query, then compute with that name in another that reads it with `from`",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        total = count(count())\n",
            ("PIE-S2311", "Nested aggregate count() is not supported"),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        total = count(lower(count()))\n",
            ("PIE-S2311", "Nested aggregate count() is not supported"),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        total = lower(count())\n",
            (
                "PIE-S2104",
                "Invalid argument type for function lower at position 1: expected Text, got Int",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        status\n"
            "        total = count()\n",
            (
                "PIE-S2312",
                "Aggregate projections cannot be mixed with non-aggregate "
                "projections without GROUP BY; group by the other fields, or select only aggregates here and add the other columns, such as a constant, in another query that reads this one with `from`",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        count()\n",
            (
                "PIE-S2313",
                "Aggregate count() projection requires an explicit alias",
            ),
        ),
    ],
)
def test_count_aggregate_diagnostics(
    source: str,
    expected: tuple[str, str],
) -> None:
    assert _errors(source) == [expected]


@pytest.mark.parametrize("group_by", ("", "    group by:\n        id\n"))
@pytest.mark.parametrize(
    ("per", "expected"),
    (
        # A silent unknown type: refused only when SQL is emitted (PIE-B1000);
        # the `/` of two Int values in `rates` warns that it truncates.
        (
            "amount / id",
            [
                (
                    "PIE-S2106",
                    "`/` of two Int values truncates in SQL (`7 / 2` is 3, not 3.5); "
                    "write `Float(x) / y` for a fractional result",
                )
            ],
        ),
        # An upstream error is reported once, with no aggregate cascade.
        ("amount + nosuch", [("PIE-S2102", "Unknown field: nosuch")]),
    ),
)
def test_aggregate_of_an_input_field_of_unknown_type_is_not_refused_at_check(
    group_by: str, per: str, expected: list[tuple[str, str]]
) -> None:
    source = (
        "shape Row:\n"
        "    id: Int\n"
        "    amount: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "table rates:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        f"        per = {per}\n"
        "query totals:\n"
        "    from rates\n"
        + group_by
        + "    select:\n"
        + ("        id\n" if group_by else "")
        + "        n = count(per)\n"
        "        m = max(rates.per)\n"
    )

    assert [
        (diagnostic.code, diagnostic.message) for diagnostic in check(source)
    ] == expected


def test_aggregate_over_a_table_of_an_unshaped_source_is_not_refused_at_check() -> None:
    source = (
        'source events = postgres.table("events")\n'
        "table projected:\n"
        "    from events\n"
        "    select:\n"
        "        id\n"
        "        amount\n"
        "query totals:\n"
        "    from projected\n"
        "    select:\n"
        "        total = sum(amount)\n"
        "        n = count(id)\n"
    )

    assert check(source, "--check-mode", "loose") == ()


def test_count_with_unknown_argument_suppresses_wrong_arity_cascade() -> None:
    source = (
        SOURCE_PREFIX + "table paid_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        total = count(missing)\n"
    )

    assert _errors(source) == [("PIE-S2102", "Unknown field: missing")]


def _errors(source: str) -> list[tuple[str, str]]:
    return [
        (diagnostic.code, diagnostic.message)
        for diagnostic in check(source)
        if diagnostic.severity == "error"
    ]

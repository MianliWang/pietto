from __future__ import annotations

import pytest

from _pietto_semantic_public import codes

SOURCE_PREFIX = (
    "shape Order:\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    customer_id: Text\n"
    "    status: Text\n"
    "    region: Text\n"
    'source orders: Order = postgres.table("orders")\n'
)


def _aggregate_projection(projection: str) -> str:
    return (
        SOURCE_PREFIX + "table aggregate_modifier_deferral:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )


@pytest.mark.parametrize(
    "projection",
    [
        "value = count(distinct customer_id)",
        "value = sum(amount) filter where amount > 0",
        "value = sum(amount) FILTER (WHERE amount > 0)",
        "value = sum(amount) over (region)",
        "value = sum(amount) within group (order by amount)",
        "value = count(*)",
    ],
)
def test_sql_like_aggregate_modifier_syntax_remains_parser_rejected(
    projection: str,
) -> None:
    assert "PIE-P1000" in codes(_aggregate_projection(projection), None)


def test_semantic_context_and_modifier_like_argument_boundaries_are_locked() -> None:
    satisfying_source = (
        SOURCE_PREFIX + "table invalid_satisfying:\n"
        "    from orders\n"
        "    select:\n"
        "        total = sum(amount)\n"
        "    having:\n"
        "        sum(amount) > 0\n"
    )
    grouped_order_source = (
        SOURCE_PREFIX + "table invalid_grouped_order:\n"
        "    from orders\n"
        "    group by:\n"
        "        region\n"
        "    select:\n"
        "        region\n"
        "        total = sum(amount)\n"
        "    order by:\n"
        "        sum(amount)\n"
    )

    assert codes(satisfying_source) == ["PIE-S2308"]
    assert codes(grouped_order_source) == ["PIE-S2321"]
    assert codes(_aggregate_projection("value = sum(amount, tax)")) == ["PIE-S2309"]
    # The distinct count of several columns is `count_distinct(a, b)` itself.
    assert (
        codes(_aggregate_projection("value = count_distinct(customer_id, status)"))
        == []
    )

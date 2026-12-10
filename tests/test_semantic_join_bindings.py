"""A project query's JOIN bindings, as `check --project` reads a select item
that refers to them: a qualified name by its binding's name only (not the
relation's), a bare name where one binding has the field, an ambiguity where
two do, and each binding of a repeated or intermediate relation on its own."""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_project_check import _check


_BASE = """shape CustomerRow:
    id: Int
    customer_key = unique(id)
shape OrderRow:
    id: Int
    customer_id: Int
    product_id: Int
    amount: Int | None
    order_key = unique(id)
shape ReturnRow:
    id: Int
    customer_id: Int
    amount: Int | None
    return_key = unique(id)
shape ProfileRow:
    id: Int
    label: Text
    profile_key = unique(id)
source customers: CustomerRow = postgres.table("customers")
source orders: OrderRow = postgres.table("orders")
source returns: ReturnRow = postgres.table("returns")
source profiles: ProfileRow = postgres.table("profiles")
query orders_by_customer:
    from orders
    group by:
        customer_id
    select:
        customer_id
        total = sum(amount)
        order_count = count()
query returns_by_customer:
    from returns
    group by:
        customer_id
    select:
        customer_id
        total = sum(amount)
relationship orders_customer(orders: OrderRow, customer: CustomerRow):
    orders.customer_id == customer.id
relationship customer_profiles(customer: CustomerRow, profile: ProfileRow):
    customer.id == profile.id
"""
_HEADS = {
    "direct": "    from orders\n    let customer = customers\n"
    "    left join customer on orders_customer(orders, customer)\n",
    "profile": "    from customers\n    let profile = profiles\n"
    "    inner join profile on customer_profiles(customers, profile)\n",
    "multihop": "    from customers\n    let coarse_orders = orders_by_customer\n"
    "    inner join coarse_orders on customers.id == coarse_orders.customer_id\n"
    "    let coarse_returns = returns_by_customer\n"
    "    inner join coarse_returns on coarse_orders.customer_id == coarse_returns.customer_id\n",
    "repeated": "    from customers\n    let first_orders = orders_by_customer\n"
    "    inner join first_orders on customers.id == first_orders.customer_id\n"
    "    let second_orders = orders_by_customer\n"
    "    inner join second_orders on customers.id == second_orders.customer_id\n",
}
_QUERY_LINE = _BASE.count("\n") + 1


def _project(head: str, expression: str) -> str:
    return _BASE + f"query q:\n{_HEADS[head]}    select:\n        x = {expression}\n"


def _at(head: str, code: str, message: str) -> list[tuple[str, str, int, int, str]]:
    """The one diagnostic at select item x of query q."""
    return [
        (code, "main.pietto", _QUERY_LINE + _HEADS[head].count("\n") + 2, 13, message)
    ]


def _unknown(head: str, name: str) -> list[tuple[str, str, int, int, str]]:
    return _at(head, "PIE-S2102", f"Unknown field: {name}")


def _ambiguous(
    head: str, name: str, first: str, second: str
) -> list[tuple[str, str, int, int, str]]:
    message = f"Ambiguous field: {name}; write {first}.{name} or {second}.{name}"
    return _at(head, "PIE-S2335", message)


_EXPECTED = {
    ("direct", "customer.id"): [],
    ("direct", "orders.product_id"): [],
    ("direct", "product_id"): [],
    ("direct", "orders.customer_id + customer.id"): [],
    ("direct", "missing.id"): _unknown("direct", "missing.id"),
    ("direct", "customer.missing"): _unknown("direct", "customer.missing"),
    ("direct", "customers.id"): _unknown("direct", "customers.id"),
    ("direct", "customer.nested.id"): _unknown("direct", "customer.nested.id"),
    ("direct", "missing"): _unknown("direct", "missing"),
    ("direct", "id"): _ambiguous("direct", "id", "orders", "customer"),
    ("profile", "len(profile.label)"): [],
    ("profile", "not_a_builtin(profile.label)"): _at(
        "profile", "PIE-S2103", "Unknown function: not_a_builtin"
    ),
    ("multihop", "order_count"): [],
    ("multihop", "coarse_orders.order_count"): [],
    ("multihop", "coarse_returns.customer_id"): [],
    ("multihop", "orders_by_customer.order_count"): _unknown(
        "multihop", "orders_by_customer.order_count"
    ),
    ("multihop", "customer_id"): _ambiguous(
        "multihop", "customer_id", "coarse_orders", "coarse_returns"
    ),
    ("repeated", "first_orders.total"): [],
    ("repeated", "second_orders.total"): [],
    ("repeated", "total"): _ambiguous(
        "repeated", "total", "first_orders", "second_orders"
    ),
}


@pytest.mark.parametrize(("head", "expression"), tuple(_EXPECTED))
def test_a_select_item_reads_the_join_bindings_by_their_names(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], head: str, expression: str
) -> None:
    files = {"main.pietto": _project(head, expression)}
    assert _check(tmp_path, capsys, files) == _EXPECTED[head, expression]

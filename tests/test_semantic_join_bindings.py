"""A project query's JOIN bindings, as `check --project` reads a select item
that refers to them: a qualified name by its binding's name only (not the
relation's), a bare name where one binding has the field, an ambiguity where
two do, and each binding of a repeated or intermediate relation on its own."""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_project_check import _check
from _pietto_semantic_public import check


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


@pytest.mark.parametrize(
    ("joins", "refused", "relation"),
    [
        (
            "    inner join {0} on {0}.product_id == orders.id\n",
            "JOIN binding cannot have the FROM input's name: orders",
            "orders",
        ),
        (
            "    inner join customers on customers.id == orders.customer_id\n"
            "    inner join {0} on {0}.id == orders.product_id\n",
            "Duplicate JOIN binding name: customers",
            "customers",
        ),
    ],
)
def test_a_second_read_of_a_relation_names_the_let_that_it_needs(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    joins: str,
    refused: str,
    relation: str,
) -> None:
    """A project finds neither of the two inputs, so it says so at its first JOIN."""
    way = (
        f"a second read of a relation needs its own name: write `let other = {relation}` before "
        "that JOIN, join `other` and read its fields as `other.x`"
    )
    # Where that JOIN is right, the way names the other one.
    named = "before that JOIN, join `other`"
    if relation != "orders":
        named = f"before the second JOIN of `{relation}`, join `other` there"
    text = _BASE + "query q:\n    from orders\n{}    select x = orders.product_id\n"

    repeated = text.format(joins.format(relation))
    (in_file, *_) = check(repeated)
    (in_project, *_) = _check(tmp_path, capsys, {"main.pietto": repeated})
    assert (in_file.code, in_file.message) == ("PIE-S2335", f"{refused}; {way}")
    assert in_file.suggestion == way
    assert in_project == (
        "PIE-S2335",
        "main.pietto",
        _QUERY_LINE + 2,
        5,
        in_file.message.replace("before that JOIN, join `other`", named),
    )

    first, last = joins.rsplit("    inner", 1)
    followed = text.format(
        f"{first}    let other = {relation}\n    inner{last}".format("other")
    )
    assert check(followed) == ()
    (tmp_path / "followed").mkdir()
    assert _check(tmp_path / "followed", capsys, {"main.pietto": followed}) == []


def _follow(source: str) -> tuple[list[str], str]:
    """The `let` that each repeated JOIN is told to write, and the source with all of them."""
    lines, lets = source.splitlines(), []
    for error in reversed(check(source)):
        assert error.code == "PIE-S2335" and error.suggestion is not None, error
        assert "before that JOIN" in error.suggestion
        _, let, _, name, *_ = error.suggestion.split("`")
        at = error.located.line - 1
        repeated = lines[at].split(" on ")[0].split()[-1]
        lines[at] = lines[at].replace(repeated, name, 2)
        lines.insert(at, f"    {let}")
        lets.insert(0, let)
    return lets, "\n".join(lines) + "\n"


_SELF_JOIN = "    inner join orders on orders.id == orders.product_id\n"
_OF_ORDERS = "    inner join customers on customers.id == orders.customer_id\n"


@pytest.mark.parametrize(
    ("before", "query", "lets"),
    [
        ("", "    from orders\n" + _SELF_JOIN, ["let other = orders"]),
        # A relation or a constant of the file has the name.
        (
            'source other: OrderRow = postgres.table("others")\n',
            "    from orders\n" + _SELF_JOIN,
            ["let other2 = orders"],
        ),
        (
            "table other:\n    from customers\n    select id\n",
            "    from orders\n" + _SELF_JOIN,
            ["let other2 = orders"],
        ),
        (
            "other: Int = 5\n",
            "    from orders\n" + _SELF_JOIN,
            ["let other2 = orders"],
        ),
        # So has a `let` of the query, for a value, a window or another relation.
        (
            "",
            "    from orders\n" + _SELF_JOIN + "    let other = orders.amount\n",
            ["let other2 = orders"],
        ),
        (
            "",
            "    from orders\n"
            + _SELF_JOIN
            + "    let other = window(order by orders.id)\n",
            ["let other2 = orders"],
        ),
        (
            "",
            "    from orders\n    let other = customers\n"
            + _SELF_JOIN
            + "    where any(o.id == orders.customer_id for o in other)\n",
            ["let other2 = orders"],
        ),
        # One of another query does not.
        (
            "query apart:\n    from orders\n    let other = amount\n    select id, other\n",
            "    from orders\n" + _SELF_JOIN,
            ["let other = orders"],
        ),
        # Each repeated input of a query gets a name of its own.
        (
            "",
            "    from orders\n" + 3 * _OF_ORDERS + _SELF_JOIN,
            ["let other = customers", "let other2 = customers", "let other3 = orders"],
        ),
        # The JOINs around a repeated one are right.
        (
            "",
            "    from orders\n    cross join profiles\n"
            + 2 * _OF_ORDERS
            + "    cross join returns\n",
            ["let other = customers"],
        ),
    ],
)
def test_the_name_of_a_second_read_is_free(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    before: str,
    query: str,
    lets: list[str],
) -> None:
    source = _BASE + f"{before}query q:\n{query}    select x = orders.product_id\n"

    found, followed = _follow(source)

    assert found == lets
    assert check(followed) == ()
    messages = [
        message
        for code, *_, message in _check(tmp_path, capsys, {"main.pietto": source})
        if "needs its own name" in message
    ]
    assert messages and all(any(let in text for let in lets) for text in messages)


def test_the_name_of_a_second_read_is_no_import(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    files = {
        "main.pietto": 'from "other.pietto" import source other\n'
        + _BASE
        + f"query q:\n    from orders\n{_SELF_JOIN}    select x = orders.product_id\n",
        "other.pietto": "export source other\nshape Other:\n    id: Int\n"
        'source other: Other = postgres.table("others")\n',
    }

    (first, *_) = _check(tmp_path, capsys, files)

    assert "write `let other2 = orders` before that JOIN" in first[4]


def test_a_project_names_the_repeated_join_behind_a_right_one(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The first JOIN reads the FROM input, whose name a later one takes."""
    source = _BASE + (
        "query q:\n    from orders\n"
        + _OF_ORDERS
        + _SELF_JOIN
        + "    select customers.id\n"
    )

    (first, *_) = _check(tmp_path, capsys, {"main.pietto": source})

    assert first[2:4] == (_QUERY_LINE + 2, 5)
    assert first[4].endswith(
        "write `let other = orders` before the JOIN of `orders`, join `other` there and read "
        "its fields as `other.x`"
    )

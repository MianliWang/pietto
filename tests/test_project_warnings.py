"""The warnings of a single file in projects: an EXPLICIT_MODULES project gives each at the
same place as the file does, over every relation of every module that it checks."""

from __future__ import annotations

from pathlib import Path

import pytest

import _pietto_sql_check_project as model
from _pietto_cli_public import project, run
from _pietto_semantic_expressions import (
    Diagnostic,
    diagnostics,
    error_codes,
    project_diagnostics,
)

_SOURCES = """shape Order:
    id: Int
    customer_id: Int
    n: Int
    m: Int | None
    note: Text | None
    paid: Bool
    price: Decimal(10, 2)
    order_key = unique(id)

shape Customer:
    id: Int
    region: Text | None
    customer_key = unique(id)

source orders: Order = postgres.table("app.orders")
source customers: Customer = postgres.table("app.customers")

"""


def _places(found: tuple[Diagnostic, ...]) -> list[tuple]:
    """Each diagnostic's place and code, in the order of a project."""
    return sorted((*item.location, item.code) for item in found)


def _same(body: str) -> list[str]:
    """The codes that a file of `body` and a project of it both give, by place."""
    file, found = diagnostics(_SOURCES + body), project_diagnostics(_SOURCES + body)
    assert _places(file) == [(*item.location, item.code) for item in found]
    return [item.code for item in found]


_JOIN = "    inner join orders on orders.customer_id == customers.id\n"
_TESTS = {
    "PIE-S2106": "orders.n / orders.id > 1",
    "PIE-S2107": 'orders.note in ("a", None)',
    "PIE-S2384": 'orders.note not in ("a", "b")',
}


@pytest.mark.parametrize("code", _TESTS)
@pytest.mark.parametrize(
    "body",
    [
        "    from orders\n    select id, r = {}\n",
        "    from orders\n    select id, r = 1 if {} else 0\n",
        "    from orders\n    where {}\n    select id\n",
        "    from orders\n    let v = {}\n    where v\n    select id, v\n",
        "    from orders\n    select id\n    order by {}, id\n",
        "    from orders\n    let v = {}\n    group by v\n    select v, c = count()\n",
        "    from orders\n    group by customer_id\n"
        "    select customer_id, r = sum(1 for orders in group if {})\n",
        "    from orders\n    select:\n        id\n"
        "        r = row_number() window(partition by {} order by id)\n",
        "    from orders\n    select id\n"
        "    qualify row_number() window(order by {}, id) == 1\n",
        "    from customers\n"
        "    where any(orders.customer_id == customers.id and {} for orders in orders)\n"
        "    select id\n",
        "    from customers\n    let v = any(orders.customer_id == customers.id and {} "
        "for orders in orders)\n    select id, v\n",
        f"    from customers\n{_JOIN[:-1]} and {{}}\n    select a = orders.id\n",
        f"    from customers\n{_JOIN}    where {{}}\n    select a = orders.id\n",
        f"    from customers\n{_JOIN}    select a = orders.id, r = {{}}\n",
        f"    from customers\n{_JOIN}    let v = {{}}\n    select a = orders.id, v\n",
        f"    from customers\n{_JOIN}    select a = orders.id\n"
        "    order by {}, orders.id\n",
        f"    from customers\n{_JOIN}    let v = {{}}\n    group by v\n"
        "    select v, c = count()\n",
        "    from customers\n"
        "    left join orders on orders.customer_id == customers.id and {}\n"
        "    select a = orders.id\n",
    ],
)
def test_a_test_warns_at_its_place_in_every_clause(code: str, body: str) -> None:
    assert _same("query q:\n" + body.format(_TESTS[code])) == [code]


@pytest.mark.parametrize(
    ("value", "code"),
    [
        ("n / id / 2", "PIE-S2106"),
        ("n / 2 / 2 / id / 3", "PIE-S2106"),
        ("max(n / id / 2, m)", "PIE-S2106"),
        ("max(price * n * Float(m), Float(n))", "PIE-S2105"),
        ("min(id, n) / max(n / id, m)", "PIE-S2106"),
    ],
)
def test_one_place_is_reported_once(value: str, code: str) -> None:
    """A chain has one place for its operators, and `max` and `min` read an operand twice."""
    text = _SOURCES + f"query q:\n    from orders\n    select id, r = {value}\n"
    # The last form has two divisions, at two places.
    places = 2 if value.startswith("min") else 1
    assert [item.code for item in diagnostics(text)] == [code] * places
    # A project names another way beside a constant, so a chain can have two messages there.
    found = project_diagnostics(text)
    assert len({item.location for item in found}) == places
    assert len({(item.location, item.message) for item in found}) == len(found)


def test_an_outer_field_that_any_reads_beside_a_join_warns() -> None:
    # A single file does not see this one.
    body = (
        f"query q:\n    from customers\n{_JOIN}"
        "    where {}any(c.id == orders.id and orders.note not in ({}) for c in customers)\n"
        "    select a = orders.id\n"
    )
    found = project_diagnostics(_SOURCES + body.format("", '"a", "b"'))

    assert [item.code for item in found] == ["PIE-S2384"]
    guarded = body.format("orders.note is not None and ", '"a", "b"')
    assert project_diagnostics(_SOURCES + guarded) == ()


@pytest.mark.parametrize(
    "guard",
    ["customers.region is not None and ", "region is not None and "],
)
def test_a_guard_of_an_outer_field_reaches_the_body_of_any(guard: str) -> None:
    body = (
        "query q:\n    from customers\n    where {}any(o.customer_id == customers.id and "
        'region not in ("a", "b") for o in orders)\n    select id\n'
    )

    assert _same(body.format("")) == ["PIE-S2384"]
    assert _same(body.format(guard)) == []


def test_the_totals_of_a_group_warn() -> None:
    body = (
        "query q:\n    from orders\n    group by customer_id\n    select:\n"
        "        customer_id\n"
        "        a = sum(n)\n"
        "        b = count()\n"
        "        rate = sum(n) / count()\n"
        "        seen = count(paid)\n"
    )

    assert _same(body) == ["PIE-S2106", "PIE-S2388"]


_ROWS = "select id = orders.id, n = orders.n, paid = orders.paid"
_BELOW = f"query b:\n    from customers\n{_JOIN}    {_ROWS}\n\n"
_TOTALS = "    group by id\n    select id, r = sum(n) / count(), c = count(paid)\n"


@pytest.mark.parametrize(
    "body",
    [
        f"{_BELOW}query q:\n    from b\n{_TOTALS}",
        f"{_BELOW}query c:\n    from b\n    where n > 1\n    select id, n, paid\n\n"
        f"query q:\n    from c\n{_TOTALS}",
        "query b:\n    values(id: Int, n: Int, paid: Bool):\n        1, 1, True\n\n"
        f"query q:\n    from b\n{_TOTALS}",
        "query b:\n    from orders\n    select id, n, paid\n"
        "    qualify row_number() window(order by id) == 1\n\n"
        f"query q:\n    from b\n{_TOTALS}",
    ],
    ids=["join", "a query over a join", "values", "qualify"],
)
def test_the_totals_of_what_completion_replays_warn(body: str) -> None:
    assert _same(body) == ["PIE-S2106", "PIE-S2388"]


@pytest.mark.parametrize(
    "body",
    [
        "query one:\n    from orders\n    select id, n, paid\n\n"
        "query b:\n    union all one, one\n\n"
        f"query q:\n    from b\n{_TOTALS}",
        f"query q:\n    let b:\n        from customers\n    {_JOIN}        {_ROWS}\n"
        f"    from b\n{_TOTALS}",
        "query q:\n    let b:\n        recursive union all limit 2:\n"
        "            anchor 1\n            step 1, 2\n    from b\n"
        "    select r = sum(depth) / count(), c = count()\n",
    ],
    ids=["set", "let", "recursive"],
)
def test_the_totals_of_what_only_a_project_reads_warn(body: str) -> None:
    found = project_diagnostics(_SOURCES + body)
    assert [item.code for item in found if item.code != "PIE-S2388"] == ["PIE-S2106"]


_LINKED = "o.customer_id == c.id"
_NOTED = "o.note is not None"
_NAMED = 'o.note not in ("a", "b")'


@pytest.mark.parametrize(
    "place",
    [
        "    from customers\n    let o = orders\n    left join o on {}\n"
        "    select a = customers.id\n",
        f"    from customers\n    let o = orders\n    inner join o on {_LINKED}\n"
        "    where {}\n    select a = customers.id\n".replace("c.id", "customers.id"),
        "    from customers\n    where any({} for o in orders)\n    select id\n",
        "    from customers\n    let v = any({} for o in orders)\n    select id, v\n",
        "    from customers\n    select id, v = any({} for o in orders)\n",
        "    from customers\n    where any({} for o in orders)\n"
        "    select r = 1 + rank() window(order by id)\n",
        "    from customers\n    where not any({} for o in orders)\n"
        "    select r = 1 + rank() window(order by id)\n",
        "    from customers\n    where any({} for o in orders)\n    let c = customers\n"
        "    inner join c on c.id == customers.id\n    select id = customers.id\n",
    ],
    ids=["on", "where", "any", "let", "select", "window", "not any", "join"],
)
def test_a_relationship_call_is_read_as_its_body(place: str) -> None:
    def called(body: str, beside: str) -> list[str]:
        relationship = f"relationship Same(o: Order, c: Customer):\n    {body}\n\n"
        return _same(
            relationship + "query q:\n" + place.format(f"Same(o, customers){beside}")
        )

    assert called(f"{_LINKED} and {_NAMED}", "") == ["PIE-S2384"]
    query = f"relationship Same(o: Order, c: Customer):\n    {_LINKED} and {_NAMED}\n\nquery q:\n"
    text = _SOURCES + query + place.format("Same(o, customers)")
    for found in (diagnostics(text), project_diagnostics(text)):
        assert "when `o.note` is None" in found[0].message
    assert called(_LINKED, f" and {_NAMED}") == ["PIE-S2384"]
    assert called(f"{_LINKED} and {_NOTED}", f" and {_NAMED}") == []
    assert called(f"{_LINKED} and {_NAMED}", f" and {_NOTED}") == []
    assert called(_LINKED, " and o.n / 2 > 1") == ["PIE-S2106"]
    assert called(f"{_LINKED} and o.n / 2 > 1", "") == []


def test_each_query_reads_its_own_relationship_calls() -> None:
    query = (
        "query {}:\n    from customers\n    let o = orders\n"
        "    left join o on {}(o, customers)\n    select a = customers.id\n\n"
    )
    body = (
        f"relationship Same(o: Order, c: Customer):\n    {_LINKED}\n\n"
        f"relationship Named(o: Order, c: Customer):\n    {_LINKED} and {_NAMED}\n\n"
    )

    calls = ("Same", "Named", "Same", "Named")
    queries = [query.format(f"q{at}", name) for at, name in enumerate(calls)]
    assert _same(body + "".join(queries)) == ["PIE-S2384"] * 2


def test_a_division_above_a_relationship_call_warns() -> None:
    body = (
        f"relationship Same(o: Order, c: Customer):\n    {_LINKED}\n\n"
        "query q:\n    from customers\n    let o = orders\n"
        "    inner join o on o.customer_id == customers.id\n"
        "    select r = (o.id if Same(o, customers) else o.n) / o.id\n"
    )

    assert _same(body) == ["PIE-S2106"]


@pytest.mark.parametrize("value", ["id", "row_number() window(order by id) + 1"])
def test_the_name_of_a_let_is_tested_beside_an_any(value: str) -> None:
    def codes(guard: str) -> list[str]:
        return _same(
            "query q:\n    from customers\n    let area = region\n"
            f"    where any(o.customer_id == customers.id for o in orders){guard}"
            f' and area not in ("a", "b")\n    select r = {value}\n'
        )

    assert codes("") == ["PIE-S2384"]
    assert codes(" and region is not None") == []


@pytest.mark.parametrize(
    "tail",
    [
        "    select a = row_number() window(order by o.id) + 1\n",
        "    group by customers.region\n    select a = count()\n    having count() > 1\n",
    ],
    ids=["window", "having"],
)
def test_an_any_beside_the_test_of_a_left_join_is_no_join(tail: str) -> None:
    body = (
        "query q:\n    from customers\n    let o = orders\n"
        "    left join o on o.customer_id == customers.id\n"
        f"    where any(z.id == o.id for z in orders) and o.n == 1\n{tail}"
    )

    assert _same(body) == ["PIE-S2383"]


@pytest.mark.parametrize(
    ("guard", "test"),
    [
        ("note is not None", 'note not in ("a", "b")'),
        ("m is not None", "m + 1 not in (1, 2)"),
        (
            "any(c.id == orders.customer_id and orders.note is not None for c in customers)",
            None,
        ),
    ],
)
def test_a_guard_reaches_a_test_that_stands_beside_a_window(
    guard: str, test: str | None
) -> None:
    # Such a query is written as two, and its `where` belongs to the lower one.
    above = f"(1 if {test} else 0) + " if test else ""
    beside = "" if test else ' and note not in ("a", "b")'
    body = (
        "query q:\n    from orders\n    where {}\n"
        f"    select id, r = {above}row_number() window(order by id) + 1\n"
    )

    assert _same(body.format(guard + beside)) == []
    unguarded = 'note not in ("a", "b")' if beside else "id > 1"
    assert _same(body.format(unguarded)) == ["PIE-S2384"]


@pytest.mark.parametrize(
    "window",
    [
        "rank() window(order by -{0}n)",
        "rank() window(partition by {0}n + 1 order by {0}id)",
        "sum({0}n * 2) window(partition by {0}id)",
        "rank() window(order by {0}id)",
    ],
)
@pytest.mark.parametrize(
    "rows",
    [
        "    from customers\n    let o = orders\n"
        "    left join o on o.customer_id == customers.id\n",
        "    from customers\n    let o = orders\n"
        "    inner join o on o.customer_id == customers.id\n",
        "    from orders\n"
        "    where any(c.id == orders.customer_id for c in customers)\n",
        "    from orders\n",
    ],
    ids=["left join", "inner join", "any", "rows"],
)
def test_a_test_beside_a_window_reads_the_names_below_it(
    rows: str, window: str
) -> None:
    # The relation below the window holds no test of its own.
    input = "o." if "join" in rows else ""
    value = _NAMED if input else _NAMED.replace("o.", "")
    body = f"query q:\n{rows}    select r = (1 if {value} else 0) + {window.format(input)}\n"

    assert _same(body) == ["PIE-S2384"]


@pytest.mark.parametrize("first", [True, False], ids=["guarded first", "guarded last"])
@pytest.mark.parametrize(
    ("group", "order"),
    [("", "id"), ("", "-id"), ("        group by id, note\n", "count()")],
    ids=["rows", "computed order", "groups"],
)
@pytest.mark.parametrize("tested", [True, False])
def test_two_queries_with_a_let_of_one_name_are_read_apart(
    group: str, order: str, first: bool, tested: bool
) -> None:
    def query(name: str, where: str, value: str) -> str:
        return (
            f"query {name}:\n    let recent:\n        from orders\n{where}{group}"
            f"        select id, note, r = {value} + rank() window(order by {order})\n"
            "    from recent\n    select id, r\n\n"
        )

    value = '(1 if note not in ("a", "b") else 0)'
    guarded = query("q", "        where note is not None\n", value)
    other = query("p", "", value if tested else "1")

    body = guarded + other if first else other + guarded
    assert _same(body) == (["PIE-S2384"] if tested else [])


def test_a_text_names_the_reads_that_the_author_wrote() -> None:
    joined = "    from customers\n    let o = orders\n    left join o on o.id == customers.id\n"
    window = "row_number() window(order by customers.id)"
    body = (
        f'query a:\n{joined}    select r = (1 if o.note not in ("a", "b") else 0) + {window}\n\n'
        # Only the JOIN fills this field with None.
        f"query b:\n{joined}    select r = (1 if o.n not in (1, 2) else 0) + {window}\n\n"
        "query c:\n    from customers\n    where any(z.customer_id == customers.id and "
        'z.note not in ("a", "b") for z in orders)\n'
        "    select id, r = row_number() window(order by id) + 1\n\n"
        "query d:\n    from orders\n"
        "    select id, r = round(avg(price) window(partition by n) * 2, 1)\n\n"
        "query e:\n    from orders\n"
        "    select id, r = round(avg(price) window(partition by n), 1)\n"
    )

    bare = (
        "query q:\n    from customers\n    where any(z.customer_id == customers.id and "
        'region not in ("a", "b") for z in orders)\n'
        "    select r = row_number() window(order by id) + 1\n"
    )
    # The call is as wide as the field's name.
    called = (
        f"relationship R(o: Order, c: Customer):\n    {_LINKED} and {_NAMED}\n\n"
        "query q:\n    from customers\n    let c = customers\n    let o = orders\n"
        "    inner join c on c.id == customers.id\n    left join o on R(o, c)\n"
        "    select id = customers.id\n"
    ).replace("note", "comment")
    named = _SOURCES.replace("    note:", "    comment:")
    assert len("R(o, c)") == len("comment")
    for found in (diagnostics, project_diagnostics):
        (only,) = found(_SOURCES + bare)
        assert "never True when `region` is None" in only.message
        (only,) = found(named + called)
        assert "never True when `o.comment` is None" in only.message

    assert _same(body) == ["PIE-S2384"] * 2 + ["PIE-S2115"] * 2
    for found in (diagnostics, project_diagnostics):
        texts = [item.message for item in found(_SOURCES + body)]
        assert "never True when `o.note` is None" in texts[0]
        assert "never True when `z.note` is None" in texts[1]
        assert texts[2] == texts[3]
        assert texts[2].startswith("this value holds a quotient or an average")


@pytest.mark.parametrize(
    "window",
    ["", ", r = 1 + rank() window(order by id)"],
    ids=["one query", "a window in a value"],
)
@pytest.mark.parametrize(
    "value",
    ["note", "orders.note", 'nullif(note, "c")'],
    ids=["field", "input", "call"],
)
def test_a_let_in_an_any_is_tested_by_its_name(value: str, window: str) -> None:
    # The rows of the `any(...)` have a `note` too, so the name of the field is read of two.
    query = (
        f"query q:\n    from orders\n    let v = {value}\n    let w = v\n"
        "    where {}any(z.id == orders.n and {} for z in orders)\n"
        f"    select id{window}\n"
    )
    test = 'w not in ("a", "b")'
    ways = {
        "write `... or w is None` to accept None": ("", f"({test} or w is None)"),
        "`w is not None and ...` to reject it": ("", f"w is not None and {test}"),
        # The same guard outside of the `any(...)`.
        "`w is not None and": ("w is not None and ", test),
    }

    for found in (diagnostics, project_diagnostics):
        (only,) = found(_SOURCES + query.format("", test))
        assert "never True when `w` is None" in only.message
        for phrase, way in ways.items():
            assert phrase in only.message
            assert found(_SOURCES + query.format(*way)) == (), (found, phrase)


def test_a_captured_field_is_tested_as_any_other() -> None:
    body = (
        "query q:\n    let recent:\n        capture customers\n        from orders\n"
        "        where orders.customer_id == customers.id{} "
        'and customers.region not in ("a", "b")\n        select id\n'
        "    from customers\n    where {}exists recent\n    select id\n"
    )

    def codes(inside: str, around: str) -> list[str]:
        found = project_diagnostics(_SOURCES + body.format(inside, around))
        return [item.code for item in found]

    assert codes("", "") == ["PIE-S2384"]
    assert codes(" and orders.note is not None", "") == ["PIE-S2384"]
    assert codes(" and customers.region is not None", "") == []
    assert codes("", "region is not None and ") == []
    assert codes("", "id > 1 and ") == ["PIE-S2384"]
    # The WHERE of another `let`, whose window has a private relation below it, is no guard.
    other = (
        "query q:\n    let below:\n        from customers\n"
        "        where region is not None\n"
        "        select id, r = 1 + rank() window(order by id)\n"
    )
    body = body.replace("query q:\n", other).replace(
        "{}exists", "{}exists below and exists"
    )
    assert codes("", "") == ["PIE-S2384"]


def test_a_captured_field_that_only_a_join_fills_with_none_is_not_counted() -> None:
    body = (
        "query q:\n    let recent:\n        capture o\n        from customers\n"
        "        where customers.id == o.id and o.n not in (1, 2)\n        select id\n"
        "    from customers\n    let o = orders\n    {} join o on o.id == customers.id\n"
        "    where exists recent\n    select id = customers.id\n"
    )

    for kind in ("left", "inner"):
        assert project_diagnostics(_SOURCES + body.format(kind)) == ()
    nullable = body.replace("o.n not in", "o.m not in").format("inner")
    found = project_diagnostics(_SOURCES + nullable)
    assert [item.code for item in found] == ["PIE-S2384"]


def test_the_rules_of_a_declaration_warn() -> None:
    body = (
        "type Amount = Int\n\n"
        "shape Row:\n    a: Int\n    b: Amount | None\n"
        "    d: Decimal(10, 2)\n    half = check(a / 2 > 1)\n    part = check(a / b > 1)\n"
        "    twice = check(round(d / 3 + d / 7, 1) > 1)\n\n"
        "constraint odd(v: Int) -> Bool:\n    return v / 2 > 3\n\n"
        "derive half(v: Int) -> Int | None:\n    return v / 2\n"
    )

    assert _same(body) == ["PIE-S2106", "PIE-S2106", "PIE-S2115"] + ["PIE-S2106"] * 2


def test_divisions_at_one_place_warn_once() -> None:
    body = "query q:\n    from orders\n    select r = 100 / n / id\n"
    (only,) = project_diagnostics(_SOURCES + body)

    # The first of the two: once it is one of Floats, so is the other.
    assert _same(body) == ["PIE-S2106"]
    assert "`x / Float(y)`" in only.message


def test_a_def_warns_once_where_it_is_written() -> None:
    body = (
        "def part(x: Int, y: Int) -> Int | None:\n    return x / y\n\n"
        "def open(s: Text | None) -> Bool | None:\n    return s not in ('a', 'b')\n\n"
        "query q:\n    from orders\n    where open(note)\n"
        "    select id, a = part(n, id), b = part(id, n)\n"
    )

    assert _same(body.replace("'", '"')) == ["PIE-S2106", "PIE-S2384"]


_MEANS = "query means:\n    from orders\n    group by n\n    select n, {}\n\n"


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        ("query q:\n    from orders\n    select id, r = round(price / 3, 1)\n", 0),
        ("query q:\n    from orders\n    select id, r = round(price, 1)\n", 0),
        (
            "query q:\n    from orders\n    let t = price / 3\n"
            "    select id, r = round(t, 1)\n",
            1,
        ),
        (
            "query q:\n    from orders\n    group by n\n"
            "    select n, r = round(avg(price) / avg(price), 1)\n",
            1,
        ),
        (
            "query first:\n    from orders\n    select id, share = price / 3\n\n"
            "query q:\n    from first\n    select id, r = round(share, 1)\n",
            1,
        ),
        (
            _MEANS.format("mean = avg(price)")
            + "query q:\n    from means\n    select n, r = round(mean, 1)\n",
            1,
        ),
        (
            _MEANS.format("mean = sum(price)")
            + "query q:\n    from means\n    select n, r = round(mean, 1)\n",
            0,
        ),
        (
            _MEANS.format("mean = round(avg(price), 3)")
            + "query q:\n    from means\n    select n, r = round(mean, 1)\n",
            0,
        ),
        (
            _MEANS.format("mean = avg(price)")
            + "query shifted:\n    from means\n    let k = mean + 1\n    select n, k\n\n"
            "query q:\n    from shifted\n    select n, r = round(k if n > 1 else 0, 1)\n",
            1,
        ),
        (
            _MEANS.format("mean = avg(price)")
            + "query q:\n    from orders\n    let z = means\n"
            "    left join z on z.n == orders.id\n    let v = z.mean * 2\n"
            "    where round(v, 1) > 2\n    select a = orders.id, r = round(z.mean, 1)\n",
            2,
        ),
        (
            "query w:\n    from orders\n    select:\n        id\n"
            "        mean = avg(price) window(partition by n)\n"
            "        prior = lag(price) window(order by id)\n\n"
            "query q:\n    from w\n    select id, r = round(mean, 1), s = round(prior, 1)\n",
            1,
        ),
        (
            _MEANS.format("mean = avg(price)")
            + "query q:\n    from means\n    select r = round(max(mean), 1)\n",
            1,
        ),
        # One fraction is rounded once, but not what it reads.
        (
            "query q:\n    from orders\n    let t = price / 3\n"
            "    where round(price / t, 1) > 1\n    select id, r = round(100 * t / n, 1)\n",
            2,
        ),
        (
            "query first:\n    from orders\n    select n, share = price / 3\n\n"
            "query q:\n    from first\n    group by n\n    select:\n        n\n"
            "        a = round(max(share) / 7, 1)\n        b = round(avg(share), 1)\n"
            "        c = round(sum(share) / count(), 1)\n",
            1,
        ),
        (
            "query q:\n    from orders\n    group by n\n    select n\n"
            "    having round(avg(price) / 3, 1) > 1 and round(sum(price) / count(), 1) > 1\n",
            1,
        ),
        (
            "query q:\n    from orders\n    select:\n        id\n"
            "        r = round(avg(price) window(partition by n) / 3, 1)\n"
            "        s = round(sum(price) window(partition by n) / 3, 1)\n"
            "    qualify round(price / avg(price) window(partition by n), 1) > 1\n",
            2,
        ),
    ],
)
def test_a_rounded_quotient_is_followed_through_lets_and_relations(
    body: str, expected: int
) -> None:
    assert _same(body) == ["PIE-S2115"] * expected


@pytest.mark.parametrize("wide", [False, True])
@pytest.mark.parametrize(
    "form",
    [
        "abs({})",
        "abs(-{}) + 1",
        "coalesce({}, 1)",
        "coalesce(abs({}), 1)",
        "nullif({}, 1)",
        "{} if n > 1 else 1",
        "max({}, 1)",
        "Decimal({})",
        "same({})",
    ],
)
def test_a_rounded_constant_is_followed_as_a_quotient_of_fields_is(
    form: str, wide: bool
) -> None:
    """Behind a call, a `let` name or a field the digits of 2.0 / 3 are no longer its value."""
    constant = "180 / 3.141592653589793" if wide else "2.0 / 3"
    value = form.format("k")
    body = (
        "def same(x: Decimal | None) -> Decimal | None:\n    return x * 1\n\n"
        f"query first:\n    from orders\n    let k = {constant}\n    let v = {value}\n"
        "    select:\n        id\n        n\n        price\n        share = k\n        held = v\n"
        f"        a = round(({value}) * price, 2)\n        b = round(v * price, 2)\n"
        "        c = round(k * price, 2)\n\n"
        "query q:\n    from first\n    group by id\n    select:\n        id\n"
        "        a = round(max(share * price), 2)\n        b = round(max(held), 2)\n"
        "        c = round(sum(share * price), 2)\n"
    )

    assert _same(body) == ["PIE-S2115"] * 4


@pytest.mark.parametrize("quotient", ["2.0 / 3", "abs(price / 3)"])
@pytest.mark.parametrize("operands", ["whole, parts", "parts, whole", "counts, parts"])
@pytest.mark.parametrize(
    "operation", ["union all", "union distinct", "intersect distinct", "except all"]
)
def test_a_set_operation_holds_the_rounded_quotient_of_each_operand(
    operation: str, operands: str, quotient: str
) -> None:
    body = (
        "table whole:\n    from orders\n    select id, price, share = price\n\n"
        "table counts:\n    from orders\n    select id, price, share = n\n\n"
        f"table parts:\n    from orders\n    select id, price, share = {quotient}\n\n"
        f"table both:\n    {operation} {operands}\n\n"
        "table again:\n    union all whole, both\n\n"
        "query q:\n    from both\n    select id, r = round(share * price, 3)\n\n"
        "query s:\n    from again\n    select id, r = round(share, 3)\n"
    )

    assert _same(body) == ["PIE-S2115"] * 2


@pytest.mark.parametrize(
    "value",
    [
        "max(x * (2.0 / 3), 1)",
        "min(x / 7, 5000000000)",
        "max(2.0 / 3, 0.5) * x",
        "abs(max(2.0 / 3, 0.5)) * x",
        "Decimal(2.0 / 3) * abs(x)",
        "Decimal(x / 7, 30, 14) * 2",
        "abs(2.0 / DAYS) * x",
        "abs(part(x)) * 2",
        "max(part(x), 1)",
        # A call of `shown` divides this number, whose digits are too many beside `x`.
        "abs(same(1.0 / 1.05 * (1.0 / 1.05) * (1.0 / 1.05) * (1.0 / 1.05))) * x",
    ],
)
@pytest.mark.parametrize("declared", ["Decimal(12, 2)", "Decimal"])
def test_a_def_body_is_checked_as_a_call_stands_for_it(
    declared: str, value: str
) -> None:
    """With its constants, conversions, `max(a, b)` and calls written out, also over a parameter
    that names no digits; a call of the def has no warning of its own."""
    text = "DAYS: Decimal = 7.0\n\n" + _SOURCES
    line = text.count("\n") + 2
    text += (
        f"def shown(x: {declared}) -> Decimal | None:\n    return round({value}, 3)\n\n"
        f"def part(x: {declared}) -> Decimal | None:\n    return x / 7\n\n"
        "def same(x: Decimal) -> Decimal | None:\n    return x * 1\n\n"
        "def once(x: Decimal(12, 2)) -> Decimal | None:\n"
        "    return round(part(x) * 2 + max(x, 1), 3) + round(max(x, DAYS), 1)\n\n"
        "query q:\n    from orders\n    select id, r = shown(price), s = once(price)\n"
    )
    found = diagnostics(text)

    assert [(item.code, item.location.line) for item in found] == [("PIE-S2115", line)]
    assert _places(project_diagnostics(text)) == _places(found)


def test_an_int_division_in_a_def_reads_constants_and_other_defs() -> None:
    body = (
        "def later(x: Int) -> Int | None:\n    return x + 1\n\n"
        "def in_weeks(x: Int) -> Int | None:\n    return x / DAYS + max(x, 1) / 2 + later(x) / 3\n\n"
        "query q:\n    from orders\n    select id, r = in_weeks(n)\n"
    )
    text = "DAYS: Int = 7\n\n" + _SOURCES + body
    found = diagnostics(text)

    assert [item.code for item in found] == ["PIE-S2106"] * 3
    assert _places(project_diagnostics(text)) == _places(found)


@pytest.mark.parametrize("function", ["lag", "lead"])
@pytest.mark.parametrize(
    ("default", "expected"),
    [
        ("2.0 / 3", 1),
        ("Decimal(2.0 / 3)", 1),
        ("-Decimal(-2.0 / 3, 20, 14)", 1),
        ("Decimal(0.5)", 0),
        ("Decimal(1.0 / 4)", 0),
    ],
)
def test_the_default_of_a_lag_holds_its_rounded_quotient(
    function: str, default: str, expected: int
) -> None:
    body = (
        "query first:\n    from orders\n"
        f"    select id, w = {function}(price, 1, {default}) window(order by id)\n\n"
        "query q:\n    from first\n    select id, r = round(w * 9000000000.0, 3)\n"
    )

    assert _same(body) == ["PIE-S2115"] * expected


@pytest.mark.parametrize(
    ("value", "expected"),
    [
        ("round(abs(2.0 / 3) * bare, 3)", 1),
        ("round(abs(2.0 / 3) * bare, 12)", 0),
        ("round(bare / 7 + 7 / bare, 2)", 1),
        ("round(bare / 7, 2)", 0),
        ("round(round(abs(2.0 / 3) * bare, 4) * bare, 2)", 1),
        ("round(round(bare, 4) * bare, 2)", 0),
        ("round(third * bare, 2)", 1),
        ("round(Float(abs(2.0 / 3)))", 0),
    ],
)
def test_a_quotient_beside_a_value_without_digits_is_rounded_twice(
    value: str, expected: int
) -> None:
    """It has at least 12 decimal places, whatever the digits of the other value are."""
    text = _SOURCES.replace("    price: Decimal(10, 2)\n", "    bare: Decimal\n") + (
        "query first:\n    from orders\n    select id, bare, third = abs(2.0 / 3)\n\n"
        f"query q:\n    from first\n    select id, r = {value}\n"
    )
    found = [
        tuple(item for item in read(text) if item.code == "PIE-S2115")
        for read in (diagnostics, project_diagnostics)
    ]

    assert [len(items) for items in found] == [expected] * 2
    assert _places(found[0]) == _places(found[1])
    assert not any("decimal places" in item.message for item in found[0])


@pytest.mark.parametrize(
    "body",
    [
        "query q(p: Decimal(6, 2)):\n    from orders\n    let t = p / 3\n"
        "    select id, r = round(t, 1)\n",
        "query q(p: Decimal(6, 2)):\n    from orders\n"
        "    select id, r = round(price / p + price / 3, 1)\n",
    ],
)
def test_the_digits_of_a_header_parameter_are_followed(body: str) -> None:
    found = project_diagnostics(_SOURCES + body)
    assert [item.code for item in found] == ["PIE-S2115"]


def test_the_digits_of_a_values_column_are_followed() -> None:
    body = (
        "query b:\n    values(id: Int, price: Decimal(10, 2)):\n        1, 1.00\n\n"
        "query q:\n    from b\n    let t = price / 3\n    select id, r = round(t, 1)\n"
    )

    assert _same(body) == ["PIE-S2115"]


def test_the_digits_behind_a_let_name_are_shown_as_their_number() -> None:
    (found,) = project_diagnostics(
        _SOURCES
        + "query q:\n    from orders\n    let places = 2\n    let t = price / 3\n"
        "    select id, r = round(t, places)\n"
    )
    assert found.code == "PIE-S2115"
    assert "such as `t = round(a / b, 2)`" in found.message


def test_a_check_block_warns_as_in_a_file() -> None:
    joined = "    from customers\n    left join orders on orders.customer_id == customers.id\n"
    body = (
        'check named:\n    from orders\n    ensure note not in ("a",)\n\n'
        "check halves:\n    from orders\n    let h = n / id\n    where h > 1\n"
        "    ensure round(price / 3 + price / n, 1) > 1\n\n"
        # Its `where` drops the unmatched rows, and its condition reads them.
        f"check matched:\n{joined}    where orders.n > 1\n"
        "    select a = orders.id\n    ensure orders.n > 2\n\n"
        f"check all:\n{joined}    select a = orders.id\n    ensure orders.n > 2\n"
    )

    assert _same(body) == ["PIE-S2384", "PIE-S2106", "PIE-S2115", "PIE-S2383"]


def test_every_module_warns_and_a_relation_with_an_error_does_not(
    tmp_path: Path,
) -> None:
    lib = (
        "export source orders, query means, def half\n\n"
        "shape Order:\n    id: Int\n    n: Int\n    note: Text | None\n"
        "    price: Decimal(10, 2)\n\n"
        'source orders: Order = postgres.table("app.orders")\n\n'
        "def half(x: Int) -> Int | None:\n    return x / 2\n\n"
        "query means:\n    from orders\n    group by n\n"
        "    select n, mean = avg(price), rest = sum(n) / count()\n"
    )
    main = (
        'from "lib.pietto" import source orders, query means, def half\n\n'
        "query first:\n    from means\n    select n, r = round(mean, 1), h = half(n)\n\n"
        "query broken:\n    from orders\n    where note == None and n / id > 1\n"
        "    select id\n\n"
        'query last:\n    from orders\n    where note not in ("a",)\n    select id\n'
    )
    root = project(tmp_path, {"lib.pietto": lib, "main.pietto": main})
    result = run("check", "--project", root, "--format", "json")

    assert result.code == 1
    assert [
        (item["location"]["path"], item["location"]["line"], item["code"])
        for item in result.json["diagnostics"]
    ] == [
        ("lib.pietto", 12, "PIE-S2106"),
        ("lib.pietto", 17, "PIE-S2106"),
        ("main.pietto", 5, "PIE-S2115"),
        ("main.pietto", 9, "PIE-S2105"),
        ("main.pietto", 14, "PIE-S2384"),
    ]


def test_the_warnings_change_no_exit_code_and_no_sql(tmp_path: Path) -> None:
    fields = {"id": "Int", "n": "Int", "note": "Text?"}
    body = (
        "shape Row:\n    id: Int\n    n: Int\n    note: Text | None\n\n"
        'source rows: Row = postgres.table("app.rows")\n\n'
        'query q:\n    from rows\n    where note not in ("a",)\n    select r = n / id\n'
    )
    contract = model.contract(
        "postgres", model.source("postgres", "main.pietto", "rows", fields)
    )
    root = model.write(tmp_path / "root", {"main.pietto": body}, contract)
    text = run("check", "--project", root)
    emitted = run(
        *("emit-sql", "--project", root, "--module", "main.pietto", "--kind", "query"),
        *("--name", "q", "--dialect", "postgres", "--format", "json"),
        *("--emission-contract", "contract.json"),
    )

    assert text.code == 0
    assert text.err.count(b"PIE-S2384") == text.err.count(b"PIE-S2106") == 1
    assert (emitted.code, emitted.json["status"]) == (0, "VERIFIED")
    assert emitted.codes == ["PIE-S2384", "PIE-S2106"]
    assert "NOT IN" in emitted.json["sql"]


def test_a_legacy_flat_project_warns_as_a_file_but_for_the_count_of_a_bool(
    tmp_path: Path,
) -> None:
    source = _SOURCES + (
        'query q:\n    from orders\n    where note not in ("a",)\n'
        "    select id, r = n / id\n\n"
        "query totals:\n    from orders\n    group by customer_id\n"
        "    select customer_id, c = count(paid)\n"
    )
    config = 'schema_version = 1\n\n[sources]\ninclude = ["*.pietto"]\n'
    root = project(tmp_path, {"main.pietto": source}, config)
    result = run("check", "--project", root, "--format", "json")

    # The conditional count that PIE-S2388 names is refused in this mode.
    assert (result.code, result.codes) == (0, ["PIE-S2384", "PIE-S2106"])
    assert [item.code for item in diagnostics(source)] == [
        *result.codes,
        "PIE-S2388",
    ]


def test_a_legacy_flat_project_computes_with_aggregates_and_none(
    tmp_path: Path,
) -> None:
    source = _SOURCES + (
        "query none:\n    from orders\n    select v = None, n = count()\n\n"
        "query larger:\n    from orders\n    group by customer_id\n"
        "    select customer_id, v = max(count(), 3), w = min(sum(n), max(n))\n"
    )
    config = 'schema_version = 1\n\n[sources]\ninclude = ["*.pietto"]\n'
    root = project(tmp_path, {"main.pietto": source}, config)
    result = run("check", "--project", root, "--format", "json")

    codes = [item.code for item in diagnostics(source)]
    assert (result.code, result.codes) == (0, codes)


_UNAVAILABLE = (
    "Project SQL emission is unavailable because {}; this warning does not change "
    "check's exit status, but emit-sql will refuse this relation."
)
_LAG = "    from orders\n    select:\n        id\n        r = {} window(order by id)\n"


@pytest.mark.parametrize("target", model.TARGETS)
@pytest.mark.parametrize(
    ("body", "because"),
    [
        (_LAG.format("lag(m) ignore nulls"), "this window uses IGNORE NULLS"),
        (_LAG.format("nth_value(m, 2) from last"), "this window uses FROM LAST"),
        (
            "    from orders\n    where None + None > n\n    select id\n",
            "this value is None on every row and has no type",
        ),
        (
            "    from orders\n    select id\n    order by -(None if n > 1 else None), id\n",
            "this value is None on every row and has no type",
        ),
        (
            f"    from customers\n{_JOIN}    where orders.n > coalesce(None, None)\n"
            "    select a = orders.id\n",
            "this value is None on every row and has no type",
        ),
    ],
)
def test_what_the_sql_of_no_target_takes_warns_in_a_project(
    tmp_path: Path, target: str, body: str, because: str
) -> None:
    orders = {"id": "Int", "customer_id": "Int", "n": "Int", "m": "Int?"}
    shapes = (
        "shape Order:\n    id: Int\n    customer_id: Int\n    n: Int\n    m: Int | None\n"
        "    order_key = unique(id)\n\nshape Customer:\n    id: Int\n\n"
        f"source orders: Order = {model.CONNECTORS[target].format('orders')}\n"
        f"source customers: Customer = {model.CONNECTORS[target].format('customers')}\n\n"
    )
    contract = model.contract(
        target,
        model.source(target, "main.pietto", "orders", orders),
        model.source(target, "main.pietto", "customers", {"id": "Int"}),
    )
    text = f"{shapes}query q:\n{body}"
    root = model.write(tmp_path / "root", {"main.pietto": text}, contract)
    result = run("check", "--project", root, "--format", "json")
    emitted = run(
        *("emit-sql", "--project", root, "--module", "main.pietto", "--kind", "query"),
        *("--name", "q", "--dialect", target, "--format", "json"),
        *("--emission-contract", "contract.json"),
    )

    assert [(item["code"], item["message"]) for item in result.json["diagnostics"]] == [
        ("PIE-S2385", _UNAVAILABLE.format(because))
    ]
    assert (result.code, emitted.code) == (0, 1)


def test_what_some_target_takes_does_not_warn_in_a_project() -> None:
    # A single file refuses it on every dialect.
    source = (
        f"{_SOURCES}query q:\n    from customers\n"
        "    full join orders on orders.note == customers.region\n"
        "    select a = orders.id, b = customers.id\n"
    )
    assert [item.code for item in diagnostics(source)] == ["PIE-S2385"]
    assert project_diagnostics(source) == ()
    assert error_codes(source) == []

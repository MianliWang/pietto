"""The single-file fan-out rule for aggregates over JOIN rows.

The facts each relation's rule reads are the ones the analyzer builds from its
file. The queries named faN are admitted and those named frN refused; the
others name the case they pin. Each JOIN names its input with `let` and
states its match in `on`, through a shape-typed relationship call where a
declared key proves it.
"""

from __future__ import annotations

from pathlib import Path
import re
import time
from typing import Any

import pytest

import _pietto_cli_public as cli_public
import _pietto_project_contract as contract
from _pietto_project_check import _check, _check_packages, _package
from _pietto_semantic_check import check
from _pietto_semantic_join_facts import JoinScript, join_script, located

_FANOUT_SOURCE: str = """shape Order:
    id: Int
    customer_id: Int | None
    amount: Int
    rush: Bool
    order_key = unique(id)
shape OrderX:
    id: Int
    customer_id: Int | None
    amount: Int
    ox_key = unique(id)
    ox_cust = unique(customer_id)
shape Customer:
    id: Int
    name: Text
    region_id: Int | None
    vip: Bool
    customer_key = unique(id)
shape Region:
    id: Int
    label: Text
    region_key = unique(id)
shape Line:
    ord_id: Int
    line_no: Int
    qty: Int
    line_k = unique(ord_id, line_no)
shape Ship:
    id: Int
    ord_id: Int | None
    line_no: Int | None
    qty: Int | None
    ship_k = unique(id)
shape Cust:
    id: Int
    ref: Int | None
    cust_k0 = unique(id)
shape Ord:
    id: Int
    cust_id: Int | None
    id_key = unique(id)
source orders: Order = postgres.table("shop.orders")
source orders_x: OrderX = postgres.table("shop.orders_x")
source customers: Customer = postgres.table("shop.customers")
source regions: Region = postgres.table("shop.regions")
source lines: Line = postgres.table("shop.lines")
source ships: Ship = postgres.table("shop.ships")
source cust: Cust = postgres.table("app.cust")
source ord: Ord = postgres.table("app.ord")
relationship order_customer(order: Order, customer: Customer): order.customer_id == customer.id
relationship customer_region(customer: Customer, region: Region): customer.region_id == region.id
relationship ox_customer(order: OrderX, customer: Customer): order.customer_id == customer.id
relationship ship_line(ship: Ship, line: Line): ship.ord_id == line.ord_id and ship.line_no == line.line_no
relationship ship_order(ship: Ship, line: Line): ship.ord_id == line.ord_id
relationship ship_line_qty(ship: Ship, line: Line):
    ship.ord_id == line.ord_id and ship.line_no == line.line_no and ship.qty == line.qty
relationship referral(referrer: Cust, referee: Cust): referrer.ref == referee.id
relationship ord_cust(o: Ord, c: Cust): o.cust_id == c.id
query named_customers:
    from customers
    where name != ""
    select:
        id
        name
query totals:
    from orders
    select:
        total = count()
query fa1:
    from orders
    let customer = customers
    inner join customer on order_customer(orders, customer)
    group by customer.id, customer.name
    select:
        name = customer.name
        biggest = max(orders.amount)
        n = count()
query fa2:
    from customers
    let o = orders
    inner join o on order_customer(o, customers)
    select:
        biggest = max(o.amount)
query fa3:
    from customers
    let o = orders
    inner join o on order_customer(o, customers)
    group by customers.id
    select:
        total = count(o.id)
query fa4:
    from orders
    let c = customers
    left join c on order_customer(orders, c)
    select:
        n = count(orders.id)
query fa5:
    from orders
    let r = regions
    cross join r
    select:
        n = count()
query fa6:
    from cust
    let b2 = cust
    inner join b2 on referral(b2, cust)
    select:
        mn = min(b2.id)
query fa7:
    from customers
    let o = orders
    left join o on order_customer(o, customers)
    group by o.id
    select:
        oid = o.id
        n = count(customers.id)
query fa8:
    from orders
    let c = customers
    right join c on orders.customer_id == c.id
    group by orders.id
    select:
        oid = orders.id
        n = count(c.id)
query fa9:
    from ships
    let l = lines
    inner join l on ship_line(ships, l)
    select:
        n = count(ships.id)
query fa10:
    from lines
    let s = ships
    inner join s on ship_line(s, lines)
    select:
        m = max(s.id)
query fa11:
    from customers
    let r = regions
    inner join r on r.id >= customers.region_id
    let o = orders
    inner join o on order_customer(o, customers) and o.amount > 0
    group by r.id
    select:
        rid = r.id
        n = count(o.id)
query fa12:
    from cust
    let b1 = cust
    where any(referral(cust, b1) for b1 in b1)
    let b2 = cust
    inner join b2 on referral(b2, cust) and b2.ref != 5
    select:
        mn = min(b2.id)
query fa13:
    from cust
    let b2 = cust
    inner join b2 on referral(b2, cust) and b2.ref != 5
    select:
        mn = min(b2.id)
query fa14:
    from cust
    let b2 = ord
    inner join b2 on ord_cust(b2, cust) and b2.id != 5
    select:
        mn = min(b2.id)
query fa15:
    from customers
    let r = regions
    inner join r on r.id >= customers.region_id
    let o = orders
    right join o on order_customer(o, customers)
    group by r.id
    select:
        rid = r.id
        n = count(o.id)
query fa16:
    from cust
    let b2 = cust
    right join b2 on referral(b2, cust)
    select:
        n = count(b2.id)
query fa17:
    from orders_x
    let c = customers
    right join c on ox_customer(orders_x, c)
    select:
        n = count(c.id)
query fr1:
    from customers
    let o = orders
    inner join o on o.customer_id == customers.id
    group by customers.name
    select:
        name = customers.name
        cnt = count(customers.id)
query fr2:
    from orders
    let c = customers
    inner join c on order_customer(orders, c)
    select:
        n = count(c.name)
query fr3:
    from orders
    let r = regions
    cross join r
    select:
        n = count(orders.id)
query fr4:
    from orders
    let c = named_customers
    inner join c on orders.customer_id == c.id
    select:
        n = count(orders.id)
query fr5:
    from orders
    let t = totals
    cross join t
    group by orders.customer_id
    select:
        m = sum(orders.amount)
query fr6:
    from orders
    let c = customers
    right join c on order_customer(orders, c)
    let r = regions
    left join r on customer_region(c, r)
    group by orders.id
    select:
        oid = orders.id
        n = count(r.id)
query fr7:
    from orders
    let c = customers
    right join c on order_customer(orders, c)
    let r = regions
    cross join r
    group by orders.id
    select:
        oid = orders.id
        n = count(r.id)
query fr8:
    from orders
    let c = customers
    full join c on order_customer(orders, c)
    let r = regions
    cross join r
    group by orders.id
    select:
        oid = orders.id
        n = count(r.id)
query fr9:
    from customers
    let r = regions
    right join r on customer_region(customers, r)
    let w = orders
    cross join w
    select:
        n = count(customers.vip or w.rush)
query fr15:
    from customers
    let o = orders_x
    inner join o on o.amount == customers.id
    group by o.customer_id
    select:
        n = count(customers.id)
query fr16:
    from ships
    let l = lines
    inner join l on ship_order(ships, l)
    select:
        n = count(ships.id)
query count_only:
    from orders
    let r = regions
    cross join r
    select:
        n = count()
query set_insensitive:
    from orders
    let r = regions
    cross join r
    select:
        n = count()
        low = min(r.id)
        high = max(r.id)
        labels = count_distinct(r.label)
        k = count(r.id)
        spread = stddev(r.id)
        v = variance(r.id)
        pv = pvariance(r.id)
        ps = pstdev(r.id)
query chain_admitted:
    from orders
    let c = customers
    inner join c on order_customer(orders, c)
    let r = regions
    left join r on customer_region(c, r)
    select:
        n = count(orders.id)
query chain_refused:
    from orders
    let c = customers
    inner join c on order_customer(orders, c)
    let r = regions
    left join r on customer_region(c, r)
    select:
        top = count(r.id)
query let_argument:
    from orders
    let r = regions
    cross join r
    let label_text = r.label
    let shown = label_text
    select:
        n = count(shown)
query let_admitted:
    from orders
    let c = customers
    inner join c on order_customer(orders, c)
    let paid = orders.amount
    select:
        total = sum(paid)
query renamed_key:
    from customers
    let o = orders
    inner join o on o.customer_id == customers.id
    let cid = customers.id
    group by cid
    select:
        total = count(o.id)
query renamed_non_key:
    from customers
    let o = orders
    inner join o on o.amount == customers.region_id
    let cname = customers.name
    group by cname
    select:
        total = count(o.id)
query reverse_subset:
    from lines
    let s = ships
    inner join s on ship_line_qty(s, lines)
    select:
        m = max(s.id)
query semi_not_factor:
    from customers
    let o = orders
    where not any(order_customer(o, customers) for o in o)
    let r = regions
    inner join r on customer_region(customers, r)
    select:
        n = count(customers.id)
query one_key_two_joins:
    from orders
    let c = customers
    inner join c on order_customer(orders, c)
    let d = customers
    inner join d on order_customer(orders, d)
    select:
        n = count(c.name)
query composite_key_text:
    from lines
    let s = ships
    inner join s on ship_line(s, lines)
    select:
        n = count(lines.ord_id)
query two_keys:
    from orders
    let c = customers
    inner join c on order_customer(orders, c)
    let r = regions
    inner join r on customer_region(c, r)
    select:
        n = count(r.label)
query unique_keys_of_two:
    from orders
    let r = regions
    cross join r
    let k = customers
    cross join k
    select:
        n = count(orders.id)
query ordered_joined_value:
    from customers
    let r = regions
    inner join r on customer_region(customers, r)
    group by customers.region_id
    select:
        rid = customers.region_id
        labels = string_agg(r.label, ", ", order by customers.id)
query ordered_from_value:
    from customers
    let o = orders
    inner join o on order_customer(o, customers)
    group by customers.region_id
    select:
        rid = customers.region_id
        names = string_agg(customers.name, ", ", order by o.id)
query delimiter_from_customer:
    from customers
    let r = regions
    inner join r on customer_region(customers, r)
    let sep = customers.name
    group by customers.region_id
    select:
        rid = customers.region_id
        labels = string_agg(r.label, sep, order by r.id)
query ordered_closing_value:
    from customers
    let r = regions
    inner join r on customer_region(customers, r)
    group by customers.region_id
    select:
        rid = customers.region_id
        names = string_agg(customers.name, ", ", order by r.id, customers.id)
"""


@pytest.fixture(scope="module")
def fanout() -> JoinScript:
    return join_script(_FANOUT_SOURCE)


def _at(query: str, needle: str, source: str = _FANOUT_SOURCE) -> tuple[int, int]:
    """The 1-based line and column of the first `needle` inside a query."""

    lines = source.split("\n")
    start = lines.index(f"query {query}:")
    for number, line in enumerate(lines[start:], start + 1):
        if needle in line:
            return number, line.index(needle) + 1
    raise AssertionError(f"{needle!r} is not in query {query}")


_ADMITTED = (
    "fr4",
    "fr5",
    "fa1",
    "fa2",
    "fa3",
    "fa4",
    "fa5",
    "fa6",
    "fa7",
    "fa8",
    "fa9",
    "fa10",
    "fa11",
    "fa12",
    "fa13",
    "fa14",
    "fa15",
    "fa16",
    "fa17",
    "count_only",
    "chain_admitted",
    "let_admitted",
    "renamed_key",
    "reverse_subset",
    "semi_not_factor",
    "ordered_closing_value",
)


@pytest.mark.parametrize("query", _ADMITTED)
def test_an_aggregate_whose_inputs_determine_every_input_row_is_admitted(
    fanout: JoinScript, query: str
) -> None:
    """A relationship call that is a required conjunct of an INNER `on` proves
    the rows of each side whose declared key it matches (fa1, fa2, fa6, fa9,
    fa10 and a key smaller than the matched fields), also beside further
    filters of the same `on` (fa11 to fa14); of a LEFT `on` it proves the
    joined side (fa4 and a chain). Strict group keys (fa3, fa7, fa8 and a
    renamed key), `count()` (fa1, fa5), `let` arguments, and the hidden SEMI
    or ANTI JOIN of a JOIN-prefix `[not] any` (fa12, semi_not_factor), which
    repeats no row, need no proof. A RIGHT `on` proves the earlier rows whose
    key it matches for an aggregate of the joined side (fa15, fa16, fa17). A
    `string_agg` value that reads customers passes whatever its internal
    `order by` key reads."""

    assert fanout.fanout(query) == ()


def _clause(joins: str = "", remedy: str = "") -> str:
    cause = f"rows repeated by {joins}" if joins else "rows that a JOIN repeats"
    return f"An aggregate may read {cause}" + (f"; {remedy}" if remedy else "")


# Every PIE-S2381 message ends in the two-level route, after its remedies.
_ROUTE = (
    "; two-level route: group a first query by a unique key of each input the "
    "aggregate reads and by every other field that query selects, select an "
    "aggregate such as `count()` in it too, then aggregate in a second query "
    "that reads `from` it; to add a value once for "
    "each joined row instead, select `lines = count()` in that first query and sum "
    "the value times `lines`"
)


def _repeated(joins: str = "", remedy: str = "") -> str:
    return _clause(joins, remedy) + _ROUTE


_OTHERS = (
    "use `any(...)` for an input that only filters rows, or aggregate "
    "in a separate query first"
)


def _match(*bindings: str) -> str:
    noun = "a unique key" if len(bindings) == 1 else "unique keys"
    return f"match {noun} of {' and '.join(bindings)} in `on`, {_OTHERS}"


def _unmatched(join: str) -> str:
    """The remedy where an outer JOIN's `on` already matches the key: the
    aggregate reads the rows that JOIN keeps without a match."""

    return f"read no row that {join} keeps without a match, {_OTHERS}"


def _texts(call: str, one: str, each: str, join: str, line: str = "") -> str:
    """The refusal of a list of texts, which no number of rows multiplies: `line` has the keys
    of its rows, their names, the value and the call over them."""

    if line:
        keys, names, value, over = line.split("|")
        row = (
            f"row of {each}, `group by {keys}` in a first query over the same JOINs, select them "
            f'as {names} and `line_value = string_agg({value}, "", order by {value})`, and take '
            f"`{over}` in a second query that reads `from` it"
        )
    else:
        row = (
            f"row that repeats it, group a first query by a unique key of {each} too, select the "
            "value under a name, and aggregate that name in a second query that reads `from` it"
        )
    return (
        f"An aggregate may read rows repeated by JOIN {join}: `{call}` reads a row of {one} once "
        f"for each of its rows of {each}; to read each row of {one} once, aggregate {one} in a "
        f"query of its own before the JOIN; to read it once for each {row}"
    )


_LISTS = {
    "ordered_joined_value": _texts(
        'string_agg(r.label, ", ", order by customers.id)',
        *("r", "customers", "r"),
        "customers.region_id, r.id, customers.id|`r_id = r.id` and `customers_id = customers.id`"
        '|r.label|string_agg(line_value, ", ", order by customers_id)',
    ),
    "ordered_from_value": _texts(
        'string_agg(customers.name, ", ", order by o.id)',
        *("customers", "o", "o"),
        "customers.region_id, customers.id, o.id|`customers_id = customers.id` and `o_id = o.id`"
        '|customers.name|string_agg(line_value, ", ", order by o_id)',
    ),
    "delimiter_from_customer": _texts(
        "string_agg(r.label, sep, order by r.id)", "r", "customers", "r"
    ),
}
_REFUSED = (
    # The hand-written equality matches the key of customers, not of o.
    ("fr1", "count(customers.id)", _repeated("JOIN o", _match("o"))),
    # The call matches the key of c, not of orders.
    ("fr2", "count(c.name)", _repeated("JOIN c", _match("orders"))),
    ("fr3", "count(orders.id)", _repeated("JOIN r", _match("r"))),
    # A RIGHT or FULL call proves its own input only where its earlier side is
    # not NULL-extended: a NULL-extended row of one side determines no row of
    # the other, and these aggregates read such rows.
    ("fr6", "count(r.id)", _repeated("JOIN c and JOIN r", _unmatched("JOIN c"))),
    ("fr7", "count(r.id)", _repeated("JOIN c", _unmatched("JOIN c"))),
    ("fr8", "count(r.id)", _repeated("JOIN c", _unmatched("JOIN c"))),
    (
        "fr9",
        "count(customers.vip or w.rush)",
        _repeated("JOIN r", _unmatched("JOIN r")),
    ),
    # A nullable key protects no group, and the equality matches no key of o.
    ("fr15", "count(customers.id)", _repeated("JOIN o", _match("o"))),
    # A composite key covered only in part.
    ("fr16", "count(ships.id)", _repeated("JOIN l", _match("l"))),
    ("chain_refused", "count(r.id)", _repeated("JOIN r", _match("orders"))),
    # The argument reads r through two `let` names, and the group key is a
    # renamed field that is no key (the equality matches no key of customers).
    ("let_argument", "count(shown)", _repeated("JOIN r", _match("orders"))),
    ("renamed_non_key", "count(o.id)", _repeated("JOIN o", _match("customers"))),
    # One key serves two JOINs; a composite key; two keys; two group keys.
    ("one_key_two_joins", "count(c.name)", _repeated("JOIN c", _match("orders"))),
    ("composite_key_text", "count(lines.ord_id)", _repeated("JOIN s", _match("s"))),
    ("two_keys", "count(r.label)", _repeated("JOIN r", _match("orders"))),
    (
        "unique_keys_of_two",
        "count(orders.id)",
        _repeated("JOIN r and JOIN k", _match("r", "k")),
    ),
    # An internal `order by` key is no argument: customers or o, which the
    # key reads, would determine every input, but the value repeats per
    # customer (each label) or per order (each name).
    (
        "ordered_joined_value",
        "string_agg(r.label",
        _LISTS["ordered_joined_value"],
    ),
    (
        "delimiter_from_customer",
        "string_agg(r.label",
        _LISTS["delimiter_from_customer"],
    ),
    (
        "ordered_from_value",
        "string_agg(customers.name",
        _LISTS["ordered_from_value"],
    ),
)


@pytest.mark.parametrize(
    ("query", "call", "message"), _REFUSED, ids=[case[0] for case in _REFUSED]
)
def test_an_aggregate_that_may_read_repeated_rows_is_refused_at_its_call(
    fanout: JoinScript, query: str, call: str, message: str
) -> None:
    diagnostics = fanout.fanout(query)
    assert all(item.severity == "error" for item in diagnostics)
    assert located(diagnostics) == [("PIE-S2381", message, *_at(query, call))]


def test_count_and_set_insensitive_aggregates_are_exempt(fanout: JoinScript) -> None:
    """`count()` counts JOIN rows; `min`, `max` and `count_distinct` depend only
    on the set of values a group holds, which a repeated row cannot change.
    `count` of a field, `stddev`, `variance`, `pvariance` and `pstdev` read
    the rows a JOIN repeats; each is refused once, in select order."""

    message = _repeated("JOIN r", _match("orders"))
    assert located(fanout.fanout("set_insensitive")) == [
        ("PIE-S2381", message, *_at("set_insensitive", call))
        for call in (
            "count(r.id)",
            "stddev(r.id)",
            "variance(r.id)",
            "pvariance(r.id)",
            "pstdev(r.id)",
        )
    ]


def test_first_and_last_keep_their_own_join_refusal(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A single file refuses `first` and `last` over any JOIN rows with
    PIE-S2334, so the fan-out rule does not judge them: alone or inside a
    composition, over JOIN rows that may repeat them or not, each is that
    PIE-S2334 at its call, never PIE-S2381, whose remedies could not admit
    it. The rule still judges every other aggregate of the relation."""

    source = (
        _FANOUT_SOURCE.split("query named_customers:")[0]
        + """query ordered_repeated:
    from orders
    let r = regions
    cross join r
    select:
        a = first(r.label, order by r.id)
        b = coalesce(first(r.id, order by r.label), 0)
        c = lower(last(r.label, order by r.id))
        d = last(orders.amount, order by orders.id) + 1
        s = sum(r.id)
query ordered_matched:
    from orders
    let customer = customers
    inner join customer on order_customer(orders, customer)
    select:
        e = coalesce(first(orders.amount, order by orders.id), 0)
"""
    )
    hint = (
        "select `rn = row_number() window(partition by ... order by ...)` with the "
        "group keys and its order{}, which must end in fields that together are "
        "unique in each group, then keep the rows with `rn == 1` in another "
        "query that reads this one with `from`"
    )

    def refused(call: str) -> str:
        name = call.split("(")[0]
        order = " reversed" if name == "last" else ""
        return f"{name} over JOIN rows is not available yet; {hint.format(order)}"

    found = sorted(
        (item.location.line, item.location.column, item.code, item.message)
        for item in check(source, "ordered.pietto").diagnostics
    )
    assert found == sorted(
        [
            (
                *_at(query, call, source),
                "PIE-S2334",
                refused(call),
            )
            for query, call in (
                ("ordered_repeated", "first(r.label"),
                ("ordered_repeated", "first(r.id"),
                ("ordered_repeated", "last(r.label"),
                ("ordered_repeated", "last(orders.amount"),
                ("ordered_matched", "first(orders.amount"),
            )
        ]
        + [
            (
                *_at("ordered_repeated", "sum(r.id)", source),
                "PIE-S2381",
                _repeated("JOIN r", _match("orders")),
            )
        ]
    )
    # A project states no fan-out remedy for a call that no remedy admits.
    project = _check(
        tmp_path,
        capsys,
        {
            "main.pietto": _FANOUT_SOURCE.split("query named_customers:")[0]
            + """query mixed:
    from orders
    let r = regions
    cross join r
    select:
        label = r.label
        a = first(r.id, order by r.id)
query alone:
    from orders
    let r = regions
    cross join r
    group by r.label
    select:
        label = r.label
        a = last(r.id, order by r.id)
"""
        },
    )
    assert [item[0] for item in project] == ["PIE-S2312", "PIE-S2334"]
    assert project[1][4] == refused("last")


_COMPOSED_SOURCE = (
    _FANOUT_SOURCE.split("query named_customers:")[0]
    + """query fc1:
    from customers
    let o = orders
    inner join o on o.customer_id == customers.id
    group by customers.name
    select:
        name = customers.name
        share = count(customers.id) * 100 / count()
query fc2:
    from orders
    let r = regions
    cross join r
    select:
        total = coalesce(sum(orders.amount), 0)
        unmatched = 10 - (count() - count(orders.id))
        gap = -(sum(orders.amount) % 3) - sum(r.id)
query fc3:
    from orders
    let r = regions
    cross join r
    select:
        label = r.label
        total = 1 + sum(orders.amount)
query fca1:
    from orders
    let customer = customers
    inner join customer on order_customer(orders, customer)
    group by customer.id
    select:
        cid = customer.id
        total = coalesce(sum(orders.amount), 0) + count(orders.id)
query fca2:
    from orders
    let r = regions
    cross join r
    select:
        n = count() * 2
        spread = max(r.id) - min(r.id)
        labels = count_distinct(r.label) + 0
"""
)


def test_an_aggregate_inside_a_composition_needs_the_same_proof(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """An aggregate that a scalar composition wraps (`coalesce(sum(x), 0)`,
    `sum(x) % 3`, `count(x) * 100 / count()`) reads the JOIN rows as one alone
    does: each that may read repeated rows is PIE-S2381 at its call, in select
    order, with the plain aggregate's message, which is the cause a project's
    PIE-S2333 names, also beside the PIE-S2312 of a mixed projection, as a
    project reports it there; `count()`, `min`, `max` and `count_distinct`
    stay exempt there, and an aggregate whose inputs determine every input row
    passes."""

    composed = join_script(_COMPOSED_SOURCE)
    first = _repeated("JOIN o", _match("o"))
    assert located(composed.fanout("fc1")) == [
        ("PIE-S2381", first, *_at("fc1", "count(customers.id)", _COMPOSED_SOURCE))
    ]
    assert located(composed.fanout("fc2")) == [
        (
            "PIE-S2381",
            _repeated("JOIN r", _match(key)),
            *_at("fc2", call, _COMPOSED_SOURCE),
        )
        for call, key in (
            ("sum(orders.amount), 0", "r"),
            ("count(orders.id)", "r"),
            ("sum(orders.amount) % 3", "r"),
            ("sum(r.id)", "orders"),
        )
    ]
    mixed = located(composed.fanout("fc3"))
    assert mixed == [
        (
            "PIE-S2381",
            _repeated("JOIN r", _match("r")),
            *_at("fc3", "sum(", _COMPOSED_SOURCE),
        )
    ]
    assert composed.fanout("fca1") == composed.fanout("fca2") == ()
    project = _check(tmp_path, capsys, {"main.pietto": _COMPOSED_SOURCE})
    codes = ["PIE-S2333", "PIE-S2333", "PIE-S2312", "PIE-S2381"]
    assert [item[0] for item in project] == codes
    assert project[0][4] == first
    assert [(item[0], item[4], *item[2:4]) for item in project[3:]] == mixed


@pytest.mark.parametrize(
    ("join", "value", "remedy"),
    (
        ("let r = regions\n    cross join r", "sum(1)", _match("orders", "r")),
        # An internal `order by` key is no argument, though orders, which the
        # key reads, would determine c.
        (
            "let c = customers\n    inner join c on order_customer(orders, c)",
            'string_agg("x", ",", order by orders.id)',
            None,
        ),
    ),
)
def test_an_aggregate_that_reads_no_input_names_no_repeated_join(
    join: str, value: str, remedy: str | None
) -> None:
    """A constant for each JOIN row counts them as `count()` does. A single file
    refuses the argument of `sum(1)` with PIE-S2315, and then proves nothing of
    the query: its rows are repeated by every JOIN at once."""

    source = (
        _FANOUT_SOURCE.split("query named_customers:")[0]
        + f"query no_field:\n    from orders\n    {join}\n"
        f"    select:\n        n = {value}\n"
    )
    facts = join_script(source)
    lines = source.split("\n")
    line = lines.index(f"        n = {value}") + 1
    assert located(facts.fanout("no_field")) == [
        ("PIE-S2381", _repeated(remedy=remedy or ""), line, 13)
    ] * (remedy is not None)


@pytest.mark.parametrize("function", ("first", "last"))
def test_an_ordered_value_in_a_composition_has_its_own_refusal_alone(
    function: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Both modes refuse the call over any JOIN rows, without the fan-out rule
    (test_first_and_last_keep_their_own_join_refusal)."""
    source = (
        _FANOUT_SOURCE.split("query named_customers:")[0]
        + "query q:\n    from customers\n    let r = regions\n"
        "    inner join r on customer_region(customers, r)\n"
        "    group by customers.region_id\n"
        f'    select value = coalesce({function}(r.label, order by customers.id), "")\n'
    )
    [single] = check(source).diagnostics
    [project] = _check(tmp_path, capsys, {"main.pietto": source})
    assert single.code == project[0] == "PIE-S2334"
    assert single.message == project[4]


# Where both modes refuse an aggregate for fan-out, the single-file message is
# the project's cause clause: the JOINs that repeat its rows and the inputs
# whose keys the remedy matches; the project accepts the refusals in which
# single files are stricter.
_SAME_REMEDY = (
    ("fr1", "JOIN o", _match("o")),
    ("fr2", "JOIN c", _match("orders")),
    ("fr3", "JOIN r", _match("r")),
    ("fr6", "JOIN c and JOIN r", _unmatched("JOIN c")),
    ("fr7", "JOIN c", _unmatched("JOIN c")),
    ("fr8", "JOIN c", _unmatched("JOIN c")),
    ("fr9", "JOIN r", _unmatched("JOIN r")),
    ("fr15", "JOIN o", _match("o")),
    ("fr16", "JOIN l", _match("l")),
    ("set_insensitive", "JOIN r", _match("orders")),
    ("chain_refused", "JOIN r", _match("orders")),
    ("let_argument", "JOIN r", _match("orders")),
    ("renamed_non_key", "JOIN o", _match("customers")),
    ("one_key_two_joins", "JOIN c", _match("orders")),
    ("composite_key_text", "JOIN s", _match("s")),
    ("two_keys", "JOIN r", _match("orders")),
    ("unique_keys_of_two", "JOIN r and JOIN k", _match("r", "k")),
)


def test_fanout_messages_are_the_project_cause_clause(
    fanout: JoinScript, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # A project names the first aggregate concerned of each relation.
    lines = _FANOUT_SOURCE.split("\n")
    expected = []
    messages = [(query, _repeated(*names)) for query, *names in _SAME_REMEDY]
    for query, message in [*messages, *_LISTS.items()]:
        single = fanout.fanout(query)
        assert {item.message for item in single} == {message}
        first = min((i.location.line, i.location.column) for i in single)
        assert lines.index(f"query {query}:") < first[0]
        expected.append(("PIE-S2333", "main.pietto", *first, message))
    found = _check(tmp_path, capsys, {"main.pietto": _FANOUT_SOURCE})
    assert found == expected


def test_the_two_level_route_that_a_project_names_emits(tmp_path: Path) -> None:
    joined = (
        "    from region\n    let n = nation\n"
        "    inner join n on n.n_regionkey == region.r_regionkey\n"
    )
    direct = (
        f"query result:\n{joined}    group by region.r_name\n    select:\n"
        "        name = region.r_name\n        n = count(region.r_regionkey)\n"
    )
    two_levels = (
        f"query first:\n{joined}    group by region.r_regionkey, region.r_name\n"
        "    select:\n        key = region.r_regionkey\n        name = region.r_name\n"
        "        rows = count()\n"
        "query result:\n    from first\n    group by name\n    select:\n"
        "        name\n        n = count(key)\n"
    )
    root = contract.project(tmp_path, "postgres")
    main = root / "main.pietto"
    text = main.read_text(encoding="utf-8")
    snapshot = contract.write_snapshot(tmp_path, "postgres")
    assert contract.draft(root, "postgres", "--from", snapshot, "--write").code == 0

    def emit(body: str) -> dict:
        main.write_text(f"{text}\n{body}", encoding="utf-8")
        return cli_public.run(
            *("emit-sql", "--project", root, "--module", "main.pietto"),
            *("--kind", "query", "--name", "result", "--dialect", "postgres"),
            *("--emission-contract", "contract.json", "--format", "json"),
        ).json

    [refused] = emit(direct)["diagnostics"]
    lines = main.read_text(encoding="utf-8").split("\n")
    place = refused["location"]
    assert (
        lines[place["line"] - 1][place["column"] - 1 :] == "count(region.r_regionkey)"
    )
    assert (refused["code"], refused["message"]) == (
        "PIE-S2333",
        _repeated("JOIN n", _match("n")),
    )
    assert emit(two_levels)["status"] == "VERIFIED"


@pytest.mark.parametrize("protected", ("customers", "peer"))
def test_analyzer_keeps_each_aggregate_and_self_binding_separate(
    protected: str,
) -> None:
    other = "peer" if protected == "customers" else "customers"
    source = (
        _FANOUT_SOURCE.split("query named_customers:")[0]
        + f"""query grouped:
    from customers
    let peer = customers
    cross join peer
    let first_key = {protected}.id
    let group_key = first_key
    let first_value = {protected}.id
    let repeated_value = first_value
    group by group_key
    select:
        key = {protected}.id
        once = count({other}.id)
        repeated = count(repeated_value)
"""
    )
    result = check(source, "fanout-bindings.pietto")
    line = source.splitlines().index("        repeated = count(repeated_value)") + 1
    assert located(result.diagnostics) == [
        ("PIE-S2381", _repeated("JOIN peer", _match(other)), line, 20)
    ]


@pytest.mark.parametrize("grouped", ("r", "c"))
def test_a_left_join_matching_two_earlier_inputs_determines_them_once_matched(
    grouped: str,
) -> None:
    """Its `on` equates a key of the CROSS JOIN's input to its own field, and
    the later INNER JOIN keeps no row that it left without a match."""

    source = (
        _FANOUT_SOURCE.split("query named_customers:")[0]
        + f"""query refined:
    from orders
    let r = regions
    cross join r
    let c = customers
    left join c on order_customer(orders, c) and r.id == c.region_id
    let x = orders_x
    inner join x on ox_customer(x, c)
    group by {grouped}.id
    select:
        n = count(orders.id)
"""
    )
    assert located(check(source, "fanout-refined.pietto").diagnostics) == []


def test_the_aggregates_of_a_relation_share_what_where_and_on_prove() -> None:
    """Each aggregate asks the same of WHERE and of every `on` for each pair of
    JOINs. Answered anew each time, 40 aggregates cost about 30 times what one
    costs; shared, a few times."""

    def seconds(aggregates: int) -> float:
        source = (
            "shape S:\n    id: Int\n    a: Int | None\n    pk = unique(id)\n"
            'source s: S = postgres.table("s")\nquery q:\n    from s\n'
            + "".join(
                f"    let t{n} = s\n    full join t{n} on t{n}.a == "
                f"{f't{n - 1}' if n else 's'}.a\n"
                for n in range(20)
            )
            + "    where t0.a is None"
            + "".join(f" or s.a > {n}" for n in range(200))
            + "\n    select:\n"
            + "".join(f"        v{n} = sum(t9.a + {n})\n" for n in range(aggregates))
        )
        start = time.process_time()
        diagnostics = check(source).diagnostics
        used = time.process_time() - start
        assert [item.code for item in diagnostics] == ["PIE-S2381"] * aggregates
        return used

    # Windows counts this clock in steps of 1/64 s, so one check can read as 0.
    assert seconds(40) < 10 * max(1 / 64, *(seconds(1) for _ in range(3)))


def test_an_asof_join_repeats_no_earlier_row_but_may_repeat_a_joined_one() -> None:
    from _pietto_semantic_join_asof import KEY, TIME, asof_query

    join = f"asof left join price on {KEY} and {TIME}"

    def found(select: str) -> list[tuple[str, str]]:
        diagnostics = check(asof_query(join, select=select), "asof.pietto").diagnostics
        return [(item.code, item.message) for item in diagnostics]

    assert found("select total = sum(orders.amount)") == []
    assert found("select total = sum(price.amount_cents)") == [
        (
            "PIE-S2381",
            "An aggregate may read rows repeated by JOIN price; use `any(...)` "
            "for an input that only filters rows, or aggregate in a separate "
            "query first" + _ROUTE,
        )
    ]


# An `on` equality matches a key only where it keeps the key's distinctions
# (PL.134): of one type, an alias of it too, Int with Decimal, or Date with
# Timestamp. A Float with an Int or a Decimal compares in binary64, where one
# Float value equals both of the adjacent keys 2**53 and 2**53 + 1; an `Any`,
# with any type, another `Any` too, may hold such a Float.
_KEY_TYPES_SOURCE = """type Code = Int
shape Account:
    id: Int
    dec: Decimal(30, 0)
    flt: Float
    code: Code
    day: Date
    wild: Any
    rare: Int | None
    grp: Text
    k_id = unique(id)
    k_dec = unique(dec)
    k_flt = unique(flt)
    k_code = unique(code)
    k_day = unique(day)
    k_wild = unique(wild)
    k_rare = unique(rare)
shape Txn:
    id: Int
    i: Int
    f: Float
    d: Decimal(30, 0)
    ts: Timestamp
    x: Any
    n: Int | None
    v: Int
    txn_key = unique(id)
source accounts: Account = postgres.table("accounts")
source txns: Txn = postgres.table("txns")
relationship float_account(t: Txn, a: Account): t.f == a.id
relationship int_account(t: Txn, a: Account): t.i == a.id
"""
_KEY_TYPE_ON = {
    "float_int": ("txns.f == a.id", False),
    "int_float": ("a.id == txns.f", False),
    "float_decimal": ("txns.f == a.dec", False),
    "int_float_key": ("txns.i == a.flt", False),
    "float_int_call": ("float_account(txns, a)", False),
    "any_int": ("txns.x == a.id", False),
    "any_any": ("txns.x == a.wild", False),
    "int_int": ("txns.i == a.id", True),
    "decimal_int": ("txns.d == a.id", True),
    "int_decimal": ("txns.i == a.dec", True),
    "float_float": ("txns.f == a.flt", True),
    "int_alias": ("txns.i == a.code", True),
    "timestamp_date": ("txns.ts == a.day", True),
    "int_same_value": ("same_value(txns.i, a.id)", True),
    "float_same_value": ("same_value(txns.f, a.flt)", True),
    "filled_same_value": ("same_value(txns.i, a.rare)", True),
    "literal_same_value": ("same_value(a.rare, 7)", True),
    "none_same_value": ("same_value(txns.n, a.rare)", False),
}


def _key_type_diagnostics(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], query: str
) -> tuple[list[tuple[str, str]], list[tuple[str, str]]]:
    """The single-file and the project diagnostics of ``query`` over
    `_KEY_TYPES_SOURCE`."""

    source = _KEY_TYPES_SOURCE + query
    return (
        [
            (item.code, item.message)
            for item in check(source, "key-types.pietto").diagnostics
        ],
        [
            (item[0], item[4])
            for item in _check(tmp_path, capsys, {"main.pietto": source})
        ],
    )


def _unmatched_key(join: str, binding: str) -> str:
    """The PIE-S2333 message of query q whose ``join`` matches no key of
    ``binding``."""

    return f"A{_repeated(join, _match(binding))[1:]}"


@pytest.mark.parametrize("case", tuple(_KEY_TYPE_ON))
def test_an_on_equality_matches_a_key_only_where_it_keeps_its_distinctions(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], case: str
) -> None:
    """A Float compared with an Int or a Decimal key, either way round and in
    a relationship body, or an `Any` with an Int or an `Any` key, matches no
    key, so an aggregate over txns gets the refusal of an unmatched key:
    PIE-S2381 in a single file, PIE-S2333 in a project. An `==` of one type
    but `Any`, an alias, Int with Decimal or Timestamp with Date matches it; so
    does a `same_value`, unless both sides may be None and many rows are there."""

    assert float(2**53) == float(2**53 + 1)
    on, admitted = _KEY_TYPE_ON[case]
    single, project = _key_type_diagnostics(
        tmp_path,
        capsys,
        f"query q:\n    from txns\n    let a = accounts\n    inner join a on {on}\n"
        "    group by a.grp\n    select:\n        grp = a.grp\n"
        "        n = count(txns.id)\n        total = sum(txns.v)\n",
    )
    refused = _repeated("JOIN a", _match("a"))
    assert single == ([] if admitted else [("PIE-S2381", refused)] * 2)
    assert project == (
        [] if admitted else [("PIE-S2333", _unmatched_key("JOIN a", "a"))]
    )


@pytest.mark.parametrize(
    ("on", "admitted"),
    (
        ("txns.f == accounts.id", False),
        ("accounts.dec == txns.f", False),
        ("txns.x == accounts.id", False),
        ("txns.i == accounts.id", True),
        ("txns.ts == accounts.day", True),
    ),
)
def test_a_left_join_pins_an_earlier_key_only_where_it_keeps_its_distinctions(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], on: str, admitted: bool
) -> None:
    """A LEFT JOIN whose `on` matches a key of the earlier accounts lets an
    aggregate read each txns row once; a project reads that match by the
    same rule as an INNER JOIN's (PL.134), so where the Float 2**53 would
    equal both keys 2**53 and 2**53 + 1 both routes refuse the aggregate."""

    single, project = _key_type_diagnostics(
        tmp_path,
        capsys,
        f"query q:\n    from accounts\n    left join txns on {on}\n"
        "    group by accounts.grp\n    select:\n        grp = accounts.grp\n"
        "        total = sum(txns.v)\n",
    )
    refused = _repeated("JOIN txns", _match("accounts"))
    assert single == ([] if admitted else [("PIE-S2381", refused)])
    assert project == (
        [] if admitted else [("PIE-S2333", _unmatched_key("JOIN txns", "accounts"))]
    )


@pytest.mark.parametrize(
    ("call", "admitted"), (("float_account", False), ("int_account", True))
)
def test_a_where_call_matches_a_key_only_where_it_keeps_its_distinctions(
    call: str, admitted: bool
) -> None:
    """A single file reads a WHERE relationship call's body as an `on` reads
    it: its `Float` equality matches no key (PL.134), its `Int` one does."""

    source = _KEY_TYPES_SOURCE + (
        "query q:\n    from txns\n    let a = accounts\n    cross join a\n"
        f"    where {call}(txns, a)\n    group by a.grp\n    select:\n"
        "        grp = a.grp\n        total = sum(txns.v)\n"
    )
    diagnostics = check(source, "key-types-where.pietto").diagnostics
    assert [(item.code, item.message) for item in diagnostics] == (
        [] if admitted else [("PIE-S2381", _repeated("JOIN a", _match("a")))]
    )


_KEYS_SOURCE = """shape Line:
    line: Int
    of: Int | None
    qty: Int
    note: Text
    line_key = unique(line)
shape Order:
    id: Int
    state: Text
    note: Text
    order_key = unique(id)
shape Mark:
    k: Int
    v: Int
source lines: Line = postgres.table("lines")
source orders: Order = postgres.table("orders")
source marks: Mark = postgres.table("marks")
query top:
    from lines
    select most = max(qty)
query per_order:
    from lines
    group by of
    select of, most = max(qty)
query q:
    from lines
"""
_TIED = "PIE-S2389"
_REPEATED = "PIE-S2333/PIE-S2381"


@pytest.mark.parametrize(
    ("tail", "code"),
    (
        # A bare name in `on` is the key field of the one input that has it.
        pytest.param(
            "inner join orders on of == id\n    group by state\n    select state, s = sum(qty)",
            None,
            id="bare_sum",
        ),
        pytest.param(
            "left join orders on of == id\n    select line, state\n    order by line\n    limit 3",
            None,
            id="bare_limit",
        ),
        pytest.param(
            'left join orders on of == id and state == "open"\n    select line, state\n'
            "    order by line\n    limit 3",
            None,
            id="bare_limit_and_test",
        ),
        pytest.param(
            "inner join marks on of == k\n    select s = sum(qty)",
            _REPEATED,
            id="bare_repeated_sum",
        ),
        pytest.param(
            "inner join marks on of == k\n    select line, v\n    order by line\n    limit 3",
            _TIED,
            id="bare_repeated_limit",
        ),
        pytest.param(
            'inner join orders on of == id and note == ""\n    select s = sum(qty)',
            "PIE-S2335",
            id="two_inputs_have_it",
        ),
        # A constant names one order, but a mark without a line has none.
        pytest.param(
            "left join orders on id == 1\n    select of, state\n    order by of\n    limit 3",
            None,
            id="constant_key",
        ),
        pytest.param(
            "left join orders on id == 1\n    left join marks on k == line\n"
            "    select of, state\n    order by of\n    limit 3",
            None,
            id="constant_key_and_left",
        ),
        pytest.param(
            "left join orders on id == 1\n    full join marks on k == line\n"
            "    select of, state\n    order by of\n    limit 3",
            _TIED,
            id="constant_key_and_full",
        ),
        pytest.param(
            "left join orders on id == 1\n    right join marks on k == line\n"
            "    select of, state\n    order by of\n    limit 3",
            _TIED,
            id="constant_key_and_right",
        ),
        # The row of a line, or that there is none, says whether the row has the order.
        pytest.param(
            "left join orders on id == 1\n    full join marks on k == line\n"
            "    select line, state\n    order by line\n    limit 3",
            None,
            id="constant_key_beside_a_line",
        ),
        pytest.param(
            "left join top on qty < most\n    full join marks on k == line\n"
            "    select line, most\n    order by line\n    limit 3",
            None,
            id="one_row_beside_a_line",
        ),
        pytest.param(
            "left join orders on id == 1\n    full join per_order on per_order.of == line\n"
            "    select s = sum(per_order.most)",
            None,
            id="constant_key_beside_a_total",
        ),
        # The row of the RIGHT JOIN's input says whether a row has the one row of `top`.
        pytest.param(
            "cross join top\n    right join orders on of == orders.id\n"
            "    select key = orders.id, most\n    order by orders.id\n    limit 3",
            None,
            id="one_row_before_a_right_join",
        ),
        pytest.param(
            "cross join top\n    right join orders on of == orders.id\n"
            "    select line, most\n    order by line\n    limit 3",
            _TIED,
            id="one_row_before_a_right_join_by_line",
        ),
        # A later RIGHT JOIN that compares a field of the one row tells it after any JOIN.
        *(
            pytest.param(
                f"{first}\n    right join orders on orders.id == most\n"
                "    select key = orders.id, most\n    order by orders.id\n    limit 3",
                None,
                id=name,
            )
            for name, first in (
                (
                    "one_row_compared_after_a_full_join",
                    "cross join top\n    full join marks on k == line",
                ),
                (
                    "one_row_compared_after_a_right_join",
                    "cross join top\n    right join marks on k == line",
                ),
                ("one_row_of_its_full_join_compared", "full join top on qty == most"),
            )
        ),
        pytest.param(
            "full join top on qty == most\n    right join orders on of == orders.id\n"
            "    select line, key = orders.id, most\n    order by line, orders.id\n    limit 3",
            _TIED,
            id="one_row_of_its_full_join",
        ),
        pytest.param(
            "left join top on qty < most\n    right join orders on orders.id == most\n"
            "    select key = orders.id, most\n    order by orders.id\n    limit 3",
            None,
            id="one_row_that_a_right_join_matches",
        ),
        pytest.param(
            "left join top on qty < most\n    right join orders on of == orders.id\n"
            "    select key = orders.id, most\n    order by orders.id\n    limit 3",
            _TIED,
            id="one_row_that_no_join_matches",
        ),
        pytest.param(
            "left join top on qty == most\n    full join orders on of == orders.id\n"
            "    select qty, most\n    order by qty\n    limit 3",
            None,
            id="one_row_that_its_join_matches",
        ),
        # A relation of aggregates without `group by` has one row.
        pytest.param(
            "cross join top\n    where qty < most\n    select s = sum(qty)",
            None,
            id="one_row_cross",
        ),
        pytest.param(
            "inner join top on True\n    select line, most\n    order by line\n    limit 3",
            None,
            id="one_row_on_true",
        ),
        pytest.param(
            "left join top on qty < most\n    select s = sum(qty)",
            None,
            id="one_row_left",
        ),
        pytest.param(
            "cross join top\n    select s = sum(most)",
            _REPEATED,
            id="one_row_repeated",
        ),
        pytest.param(
            "cross join per_order\n    select s = sum(qty)",
            _REPEATED,
            id="grouped_cross",
        ),
    ),
)
def test_keys_of_a_join_are_those_that_its_text_names(
    tail: str, code: str | None, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = f"{_KEYS_SOURCE}    {tail}\n"
    in_project, _, in_file = (code or "").partition("/")
    file = [item.code for item in check(source).diagnostics if item.severity == "error"]
    assert file == ([in_file or in_project] if code else [])
    project = [item[0] for item in _check(tmp_path, capsys, {"main.pietto": source})]
    assert project == ([in_project] if code else [])


@pytest.mark.parametrize(
    ("joins", "code"),
    (
        # Where the two rows do not match, the FULL JOIN has two, each without the other.
        (
            "from top\n    full join first on most == least\n    cross join lines",
            _REPEATED,
        ),
        (
            "from top\n    full join first on most == least\n    inner join lines on True",
            _REPEATED,
        ),
        (
            "from first\n    full join top on most < least\n"
            "    left join lines on line == 1\n    group by of",
            _REPEATED,
        ),
        (
            "from top\n    full join first on most == least\n"
            "    inner join orders on True\n    inner join lines on of == orders.id",
            _REPEATED,
        ),
        # One row on either side of every other JOIN.
        ("from top\n    left join first on most == least\n    cross join lines", None),
        ("from top\n    right join first on most == least\n    cross join lines", None),
        # Each line tells whether its row has the total, and so does its absence.
        ("from lines\n    full join top on qty == most", None),
        ("from top\n    full join lines on qty == most", None),
        ("from lines\n    cross join top\n    full join first on most == least", None),
        (
            "from lines\n    left join top on qty == most\n"
            "    full join orders on of == orders.id",
            None,
        ),
        # The sum reads no row without a line, and only those can lack `top`.
        (
            "from lines\n    full join top on qty == most\n"
            "    full join first on most == least",
            None,
        ),
    ),
)
def test_a_full_join_of_two_one_row_relations_can_have_two_rows(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    joins: str,
    code: str | None,
) -> None:
    """A relation of aggregates without `group by` is one row, but a FULL JOIN can leave it out
    of one of its rows and not of another."""
    head, _, _ = _KEYS_SOURCE.partition("query per_order:")
    source = (
        f"{head}query first:\n    from orders\n    select least = min(id)\n"
        f"query q:\n    {joins}\n    select s = sum(qty)\n"
    )
    in_project, _, in_file = (code or "").partition("/")
    file = [item.code for item in check(source).diagnostics if item.severity == "error"]
    assert file == ([in_file] if code else [])
    project = [item[0] for item in _check(tmp_path, capsys, {"main.pietto": source})]
    assert project == ([in_project] if code else [])


@pytest.mark.parametrize(
    ("tail", "code"),
    (
        # No order meets the `on` of the lines, so each line is one row until a JOIN repeats it.
        ("right join lines on of == id and qty is None\n    select s = sum(qty)", None),
        (
            "right join lines on of == id and qty is None\n    cross join per_order\n"
            "    select s = sum(qty)",
            _REPEATED,
        ),
        (
            "full join lines on of == id and qty is None\n    cross join per_order\n"
            "    select s = sum(qty)",
            _REPEATED,
        ),
        (
            "cross join top\n    right join lines on of == id and qty is None\n"
            "    left join per_order on True\n    select s = sum(qty)",
            _REPEATED,
        ),
        # WHERE keeps no line that meets the `on`.
        (
            "right join lines on lines.of is None\n    cross join per_order\n"
            "    where lines.of is not None\n    select s = sum(qty)",
            _REPEATED,
        ),
    ),
)
def test_rows_without_a_match_are_read_where_no_row_with_one_is(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], tail: str, code: str | None
) -> None:
    head, _, _ = _KEYS_SOURCE.partition("query q:")
    source = (
        f"{head}query q:\n    from orders\n    left join marks on k == id\n    {tail}\n"
    )
    in_project, _, in_file = (code or "").partition("/")
    file = [item.code for item in check(source).diagnostics if item.severity == "error"]
    assert file == ([in_file] if code else [])
    project = [item[0] for item in _check(tmp_path, capsys, {"main.pietto": source})]
    assert project == ([in_project] if code else [])


@pytest.mark.parametrize(
    ("argument", "field"),
    (
        # A value is judged as the argument of the plain aggregate is, by its own fields.
        ("sum(a.id if txns.v > 1 else 0)", "a.id"),
        ("avg(txns.v if a.id > 1 else (a.id if txns.v > 1 else 0))", "a.id"),
        ("count(a.grp if txns.v > 1 else None)", "a.grp"),
        ("sum(late if txns.v > 1 else 0)", "a.id"),
        ("coalesce(sum(a.id + 1 if txns.v > 1 else 0), 0) + count()", "a.id"),
        (
            'string_agg(a.grp if txns.v > 1 else None, ",", order by txns.id)',
            "a.grp if txns.v > 1 else None",
        ),
        (
            'string_agg(lower(a.grp) if txns.v > 1 else Text(txns.v), ",", '
            "order by txns.id)",
            "lower(a.grp) if txns.v > 1 else Text(txns.v)",
        ),
        # The test is not judged, a constant counts JOIN rows, and a repeated value
        # changes no `min`, `max` or `count_distinct`.
        ("sum(txns.v if a.id > 1 else 0)", None),
        ("sum(txns.v - a.id if a.id > 1 else 0)", None),
        ("sum(1 if a.id > 1 else 0)", None),
        ('avg(txns.v if a.grp == "x" and a.id > txns.v else None)', None),
        ("min(a.id if txns.v > 1 else None)", None),
        ("max(late if txns.v > 1 else 0)", None),
        ("count_distinct(a.grp if txns.v > 1 else None)", None),
        (
            'string_agg(Text(txns.v) if a.id > 1 else None, ",", order by txns.id)',
            None,
        ),
        ('string_agg("x" if a.id > 1 else "y", ",", order by txns.id)', None),
    ),
)
def test_each_value_of_a_conditional_argument_is_judged_and_its_test_is_not(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    argument: str,
    field: str | None,
) -> None:
    single, project = _key_type_diagnostics(
        tmp_path,
        capsys,
        "query q:\n    from txns\n    let a = accounts\n    inner join a on a.id == txns.i\n"
        "    let late = a.id\n"
        f"    group by txns.d\n    select:\n        d = txns.d\n        total = {argument}\n",
    )
    if field is None:
        assert (single, project) == ([], [])
        return
    if argument.startswith("string_agg"):
        refused = _texts(
            argument,
            *("a", "txns", "a"),
            "txns.d, a.id, txns.id|`a_id = a.id` and `txns_id = txns.id`"
            f'|{field}|string_agg(line_value, ",", order by txns_id)',
        )
    else:
        refused = _repeated("JOIN a", _match("txns")).replace(
            "may read rows", f"may read `{field}` from rows"
        )
    assert single == [("PIE-S2381", refused)]
    assert project == [("PIE-S2333", refused)]


_LISTED = 'string_agg({}, ",", order by txns.id)'
_WINDOW = "sum({}) window(partition by txns.d)"


@pytest.mark.parametrize("let", (False, True), ids=("written", "let"))
@pytest.mark.parametrize(
    ("aggregate", "value", "repeated"),
    (
        # In some rows the value is of accounts alone, which the JOIN repeats.
        (_LISTED, 'lower(a.grp if txns.v > 1 else "-")', True),
        (_LISTED, "concat(a.grp, Text(txns.v) if txns.v > 1 else a.grp)", True),
        (_LISTED, "coalesce(Text(a.rare), Text(txns.v))", True),
        (_LISTED, "coalesce(Text(txns.n), a.grp)", True),
        (_LISTED, "nullif(a.grp, Text(txns.v))", True),
        (_LISTED, 'lower(nullif(a.grp, Text(txns.v))) if a.id > 1 else "-"', True),
        (_WINDOW, "nullif(a.id, txns.v)", True),
        # The value is of a row of txns in each, whatever it is compared with.
        (_LISTED, 'lower(Text(txns.v) if a.id > 1 else "-")', False),
        (_LISTED, "concat(a.grp if txns.v > 1 else None, Text(txns.v))", False),
        (_LISTED, "concat(nullif(a.grp, Text(txns.v)), Text(txns.id))", False),
        (_LISTED, "coalesce(Text(txns.v), a.grp)", False),
        (_LISTED, "coalesce(Text(txns.n), Text(txns.v), a.grp)", False),
        (_LISTED, "nullif(Text(txns.v), a.grp)", False),
        (_LISTED, 'nullif("x", a.grp)', False),
        (_WINDOW, "nullif(txns.v, a.id)", False),
        (_WINDOW, "nullif(a.id, txns.v) * txns.v", False),
    ),
)
def test_a_value_chosen_within_an_operation_is_judged_as_a_branch_is(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    aggregate: str,
    value: str,
    repeated: bool,
    let: bool,
) -> None:
    call = aggregate.format("chosen" if let else value)
    group = "" if aggregate == _WINDOW else "    group by txns.d\n"
    single, project = _key_type_diagnostics(
        tmp_path,
        capsys,
        "query q:\n    from txns\n    let a = accounts\n    inner join a on a.id == txns.i\n"
        f"    let chosen = {value}\n{group}    select:\n        d = txns.d\n"
        f"        total = {call}\n",
    )
    if not repeated:
        assert (single, project) == ([], [])
        return
    [(code, message)] = single
    assert code == "PIE-S2381"
    assert f"`{call}` reads a row of a once for each of its rows of txns" in message
    assert project == [("PIE-S2333", message)]


@pytest.mark.parametrize(
    ("aggregate", "admitted"),
    (
        # The rows without a txn, where the first value alone is None, hold each account once.
        (
            'string_agg(coalesce(Text(txns.v), a.grp), ",", order by a.id, txns.id)',
            True,
        ),
        ("sum(txns.v if txns.v is not None else a.id)", True),
        ("sum(a.id if txns.v is None else txns.v)", True),
        ("sum(coalesce(txns.v, a.id)) window(partition by a.grp)", True),
        # Two values that show one field: with what is true in the rows of both, or where no row
        # has the second.
        (
            "sum(coalesce(coalesce(txns.v, a.id), a.id)) window(partition by a.grp)",
            True,
        ),
        ("sum(a.id if txns.v is None else (0 if a.id is not None else a.id))", True),
        ("sum(a.id if txns.v is None else (a.id if txns.v > 1 else 0))", False),
        (
            "sum(txns.v if a.id > 1 else txns.v + 1) window(partition by a.grp)",
            True,
        ),
        # `n` is None in rows with a txn too.
        (
            'string_agg(coalesce(Text(txns.n), a.grp), ",", order by a.id, txns.id)',
            False,
        ),
        ("sum(txns.n if txns.n is not None else a.id)", False),
        ("sum(coalesce(txns.n, a.id)) window(partition by a.grp)", False),
    ),
)
def test_a_value_that_replaces_a_none_is_read_where_that_is_none(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    aggregate: str,
    admitted: bool,
) -> None:
    group = "" if "window(" in aggregate else "    group by a.grp\n"
    single, project = _key_type_diagnostics(
        tmp_path,
        capsys,
        "query q:\n    from txns\n    let a = accounts\n    full join a on a.id == txns.i\n"
        f"{group}    select:\n        grp = a.grp\n        total = {aggregate}\n",
    )
    assert [code for code, _ in single] == ([] if admitted else ["PIE-S2381"])
    assert [code for code, _ in project] == ([] if admitted else ["PIE-S2333"])


# Tables and JOINs of which each row of `txns`, or of `r`, meets one row at most: the value that
# they show once, and one that they repeat.
_ONE_MATCH = {
    "full join key": (
        "table pairs:\n    from accounts\n    let b = accounts\n"
        "    full join b on b.id == accounts.id\n    select c = accounts.id, m = b.grp\n"
        "query q:\n    from pairs\n    inner join txns on pairs.c == txns.i\n",
        "Text(txns.v)",
        "pairs.m",
    ),
    "nullable group": (
        "table groups:\n    from accounts\n    group by rare\n"
        '    select rare, lo = min(id), m = string_agg(grp, ",", order by id)\n'
        "query q:\n    from txns\n    left join groups on txns.i == groups.lo\n"
        "    group by groups.rare\n",
        "Text(txns.v)",
        "groups.m",
    ),
    # What only the proof of the JOINs themselves knows.
    "where": (
        "query q:\n    from txns\n    right join accounts on txns.i == accounts.id\n"
        "    let r = accounts\n    cross join r\n    where accounts.id in (3)\n"
        "    group by txns.id\n",
        "r.grp",
        "accounts.grp",
    ),
}


@pytest.mark.parametrize("name", _ONE_MATCH)
@pytest.mark.parametrize(
    ("value", "admitted"),
    (
        ("{one}", True),
        ("{one} if {test} else None", True),
        ('lower({one} if {test} else "-")', True),
        ('concat({one}, "+" if {test} else "-")', True),
        ("nullif({one}, {many})", True),
        ("coalesce({one} if {test} else None, {one})", True),
        ("concat({one}, {many})", True),
        ("{many}", False),
        ("lower({one} if {test} else {many})", False),
        ("nullif({many}, {one})", False),
    ),
)
def test_the_proof_of_the_joins_holds_for_each_value_within_an_operation(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    name: str,
    value: str,
    admitted: bool,
) -> None:
    rows, one, many = _ONE_MATCH[name]
    text = value.format(one=one, many=many, test=f'{many} == "x"')
    single, project = _key_type_diagnostics(
        tmp_path,
        capsys,
        f'{rows}    select listed = string_agg({text}, ",", order by {text})\n',
    )
    assert [code for code, _ in single] == ([] if admitted else ["PIE-S2381"])
    assert [code for code, _ in project] == ([] if admitted else ["PIE-S2333"])


@pytest.mark.parametrize(
    "call",
    (
        "sum(txns.v)",
        "sum(nullif(txns.v, {0}.c)) window(partition by {0}.m)",
    ),
)
@pytest.mark.parametrize(
    ("rows", "admitted"),
    (
        # Of the rows of a full join without an account, many have None for its key.
        ("inner join txns on pairs.c == txns.n", True),
        ("inner join txns on same_value(pairs.c, txns.n)", False),
        ("inner join txns on same_value(pairs.c, txns.i)", True),
        # A key that is matched by no equality, or by one of another field, names one account alone.
        ("inner join txns on wide.c == txns.i", False),
        ("inner join txns on alike.c == txns.i", False),
    ),
)
def test_a_full_join_hands_on_a_key_in_the_rows_that_have_it(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    rows: str,
    admitted: bool,
    call: str,
) -> None:
    table = rows.split(" on ")[1].removeprefix("same_value(").split(".")[0]
    on = {
        "pairs": "b.id == accounts.id",
        "wide": "b.id > accounts.id",
        "alike": "b.grp == accounts.grp",
    }[table]
    single, project = _key_type_diagnostics(
        tmp_path,
        capsys,
        f"table {table}:\n    from accounts\n    let b = accounts\n    full join b on {on}\n"
        f"    select c = accounts.id, m = b.grp\nquery q:\n    from {table}\n    {rows}\n"
        f"    select total = {call.format(table)}\n",
    )
    # A `same_value` that hashes no key has a warning too.
    assert ("PIE-S2381" in dict(single), "PIE-S2333" in dict(project)) == (
        not admitted,
        not admitted,
    )


def test_a_constant_for_a_missing_value_is_no_other_value_of_its_row(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The 0 of `coalesce(b.flt, 0)` stands beside the rows of `txns` in which `b` is missing."""
    single, project = _key_type_diagnostics(
        tmp_path,
        capsys,
        "table both:\n    from accounts\n    let b = txns\n    full join b on accounts.id == b.n\n"
        "    select key = coalesce(accounts.id, b.n), v = coalesce(b.v, 0)\n"
        "query q:\n    from both\n    inner join txns on both.key == txns.n\n"
        "    select total = sum(both.v + txns.v)\n",
    )
    assert (single, project) == ([], [])


@pytest.mark.parametrize(
    ("argument", "admitted"),
    (
        ("sum(a.id if t.id == 1 else 0)", True),
        ("sum(a.id if t.id == 1 else (a.id if t.id == 2 else 0))", False),
        ("sum(a.id if t.id == 1 else (a.code if t.id == 2 else 0))", True),
        (
            'string_agg(coalesce(a.grp if t.id == 1 else None, a.grp if t.id == 2 else None), ",", '
            "order by a.id, t.id)",
            False,
        ),
        # No account has both a row without a txn and one with it, nor one of each kind of its own.
        ("sum(a.id if t.id == 1 else (a.id if t.id is None else 0))", True),
        ("sum(a.id if t.id == 1 else (a.id if t.n is None else 0))", False),
        (
            "sum(a.id if a.rare is None and t.id == 1 else (a.id if a.rare > 1 and t.id == 2 else 0))",
            True,
        ),
        # One of the two holds a row alone where the other does.
        ("sum(a.id if t.id == 1 and a.id > 1 else (a.id if t.id == 1 else 0))", True),
        ("sum(t.v if a.id > 1 else t.v)", True),
    ),
)
def test_a_row_that_two_values_of_a_conditional_show_is_there_twice(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], argument: str, admitted: bool
) -> None:
    """The sum of the ids of accounts added one twice that has the lines 1 and 2."""
    single, project = _key_type_diagnostics(
        tmp_path,
        capsys,
        "query q:\n    let a = accounts\n    from a\n    let t = txns\n    left join t on t.i == a.id\n"
        f"    select total = {argument}\n",
    )
    assert [code for code, _ in single] == ([] if admitted else ["PIE-S2381"])
    assert [code for code, _ in project] == ([] if admitted else ["PIE-S2333"])


@pytest.mark.parametrize(
    ("value", "cause"),
    (
        ("facts.v", None),
        ("facts.kept", None),
        (
            "facts.other",
            "An aggregate may read rows repeated by JOIN a of table facts: "
            "`sum(facts.other)` reads a row of a once for each of its rows of txns; "
            "to read each row of a once, ",
        ),
        (
            "facts.acc",
            "An aggregate may read rows repeated by JOIN a of table facts: "
            "`sum(facts.acc)` reads a row of a once for each of its rows of txns; "
            "to read each row of a once, ",
        ),
        (
            # A constant is of the row that its test reads.
            "facts.flag",
            "An aggregate may read rows repeated by JOIN a of table facts: "
            "`sum(facts.flag)` reads a row of a once for each of its rows of txns; ",
        ),
        (
            "facts.most",
            "An aggregate may read a value that a window of table facts repeats: "
            "`sum(facts.most)` reads `most` once for each row of its partition; ",
        ),
    ),
    ids=("once", "nullif", "nullif of join", "join", "constant", "window"),
)
def test_a_refusal_names_the_table_that_repeats_the_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], value: str, cause: str | None
) -> None:
    """The JOIN of the query, with VALUES of one row, repeats none of them."""
    single, project = _key_type_diagnostics(
        tmp_path,
        capsys,
        "table facts:\n    from txns\n    let a = accounts\n    inner join a on a.id == txns.i\n"
        "    select:\n        v = txns.v\n        acc = a.id\n"
        "        kept = nullif(txns.v, a.id)\n        other = nullif(a.id, txns.v)\n"
        "        flag = nullif(1, a.id)\n"
        "        most = max(txns.v) window(partition by a.grp)\n"
        "table one:\n    values(k: Int):\n        1\n"
        f"query q:\n    from facts\n    cross join one\n    select total = sum({value})\n",
    )
    if cause is None:
        assert (single, project) == ([], [])
        return
    [(code, message)] = single
    assert (code, message[: len(cause)]) == ("PIE-S2381", cause)
    assert project == [("PIE-S2333", message)]


_KEPT_JOINS = {
    # The JOIN repeats the rows of `x`, and a row of it without a match has None for `t`.
    "full": "query q:\n    let x = accounts\n    from x\n    let t = txns\n"
    "    full join t on t.i == x.id\n    group by x.grp\n",
    "earlier": "query x:\n    from accounts\n    where id > 0\n    select id, grp\n"
    "query q:\n    from x\n    let t = txns\n    left join t on t.i == x.id\n    group by x.grp\n",
}


@pytest.mark.parametrize("aggregate", ("sum", "avg", "count"))
@pytest.mark.parametrize("shape", tuple(_KEPT_JOINS))
def test_a_conditional_is_admitted_where_the_plain_aggregate_of_each_value_is(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], shape: str, aggregate: str
) -> None:
    """What says that a value counts only where its row has a match holds for each value alone."""

    def admitted(argument: str) -> tuple[bool, bool]:
        query = f"{_KEPT_JOINS[shape]}    select:\n        total = {aggregate}({argument})\n"
        root = tmp_path / f"p{len(list(tmp_path.iterdir()))}"
        root.mkdir()
        single, project = _key_type_diagnostics(root, capsys, query)
        return single == [], project == []

    for values, argument in (
        (("t.v", "t.id"), "t.v if t.id > 1 else t.id"),
        (("t.v",), "t.v if t.id > 1 else 0"),
        (("t.v",), "0 if t.id > 1 else t.v"),
        (("t.v", "t.id"), "t.v if x.id > 1 else (0 if t.v > 3 else t.id)"),
        (("t.v", "x.id"), "t.v if t.id > 1 else x.id"),
        (("x.id",), "x.id if t.id > 1 else 0"),
    ):
        plain = [admitted(value) for value in values]
        assert admitted(argument) == tuple(map(all, zip(*plain, strict=True)))
        assert all(plain[0]) == (values[0] == "t.v")


@pytest.mark.parametrize(
    ("outputs", "admitted"),
    (
        ("low = min(txns.v)", True),
        ("low = min(txns.v), kinds = count_distinct(k.n), top = max(k.n)", True),
        ("rows = count(), odd = sum(1 if txns.v > k.n else 0)", True),
        ("low = min(txns.v), total = sum(txns.v)", False),
        ("total = sum(txns.v if k.n > 1 else 0)", False),
    ),
)
def test_a_project_asks_for_a_row_key_only_where_a_repeated_row_counts(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    outputs: str,
    admitted: bool,
) -> None:
    query = (
        "query k:\n    values(n: Int):\n        1\n        2\n\n"
        "query q:\n    from txns\n    inner join k on True\n    group by txns.x\n"
        f"    select {outputs}\n"
    )
    found = _check(tmp_path, capsys, {"main.pietto": _KEY_TYPES_SOURCE + query})
    assert [item[0] for item in found] == ([] if admitted else ["PIE-S2333"])
    if not admitted:
        assert found[0][4].startswith(
            "The JOIN may show a row of txns once for each row of k, and no key says"
        )
        # The first aggregate that needs the key, not the one before it.
        assert found[0][3] == len("    select ") + outputs.index("sum(") + 1


# Tables that show a row of orders, or a window's value, more than once.
_REPEATING = """shape Order:
    id: Int
    customer_id: Int
    region: Text | None
    amount: Int | None
    fee: Int
    note: Text
    placed: Date
    order_key = unique(id)

shape Line:
    order_id: Int
    line_no: Int
    qty: Int
    line_key = unique(order_id, line_no)

shape Pay:
    order_id: Int
    paid: Int

shape Rate:
    code: Text
    rate: Int
    since: Date
    noted: Timestamp

source orders: Order = postgres.table("orders")
source lines: Line = postgres.table("lines")
source pays: Pay = postgres.table("pays")
source rates: Rate = postgres.table("rates")

table facts:
    from orders
    inner join lines on lines.order_id == orders.id
    select region = orders.region, oid = orders.id, line_no, amount, fee, note, qty, high = 1 if fee > 9 else 0

table paid:
    from orders
    left join pays on pays.order_id == orders.id
    select oid = orders.id, amount, fee, paid

table bare:
    from orders
    inner join lines on lines.order_id == orders.id
    select region = orders.region, amount

table kept:
    from bare
    where amount > 5
    select area = region, amount

table totals:
    from lines
    select:
        order_id
        line_no
        total = sum(qty) window(partition by order_id)
        first = first_value(qty) window(partition by order_id order by line_no)

table lined:
    from lines
    inner join pays on pays.order_id == lines.order_id
    select order_id = lines.order_id, line_no, paid

table chosen:
    from orders
    inner join lines on lines.order_id == orders.id
    select region, value = amount if qty > 1 else fee

table valued:
    from lines
    left join orders on orders.id == lines.order_id
    select oid = orders.id, order_id, line_no, amount, worth = coalesce(orders.amount, 0)

table shares:
    from orders
    select id, region, whole = sum(fee) window(partition by region)

table halves:
    from shares
    select id, half = whole if id > 2 else None

table parts:
    from orders
    group by region
    select region, n = count()

table met:
    from orders
    left join parts on parts.n == orders.fee
    select oid = orders.id, amount

table counted:
    from lines
    group by order_id
    select order_id, n = count()

table spread:
    from counted
    full join shares on shares.id == counted.order_id
    left join orders on orders.fee == shares.id
    select sid = shares.id, oid = orders.id, whole = coalesce(shares.id, 1)

table rated:
    from orders
    inner join rates on rates.code == orders.note
    select oid = orders.id, rate, fee

table dated:
    from orders
    inner join rates on rates.code == orders.note and rates.since <= orders.placed
    select fee, rate

table ranged:
    from orders
    inner join rates on rates.code == orders.note and rates.rate > orders.fee
    select oid = orders.id, fee

table groups:
    from orders
    inner join lines on lines.order_id == orders.id
    group by orders.fee, lines.qty
    select fee, qty, least = min(lines.line_no)

table twice:
    from pays
    inner join groups on groups.fee == pays.paid
    select fee, least

"""
# Each query over tables that repeat a row, and what `check` says of it: the cause, then a text for
# each reading, and what a declaration would change.
_THROUGH = {
    "sum": (
        """from facts
    group by region
    select region, total = sum(amount)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`sum(amount)` reads a row of orders once for each of its rows of lines",
            "to read each row of orders once, `group by region, oid, amount` in a "
            "first query, select them and `lines = count()`, and take `sum(amount)` "
            "in a second query that reads `from` it",
            "to read it once for each row of lines, `group by region, oid, line_no` "
            "in the first query, select them and `line_value = sum(amount)`, and take "
            "`sum(line_value)` in the second",
        ],
    ),
    "count": (
        """from facts
    select n = count(amount)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`count(amount)` reads a row of orders once for each of its rows of lines",
            "to read each row of orders once, take `count_distinct(oid if amount is "
            "not None else None)`",
            "to read it once for each row of table facts, take `count(1 if amount is "
            "not None else None)`",
        ],
    ),
    "count of a field that is never None": (
        """from facts
    select n = count(fee)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`count(fee)` reads a row of orders once for each of its rows of lines",
            "to read each row of orders once, take `count_distinct(oid)`",
            "to read it once for each row of table facts, take `count()`",
        ],
    ),
    "flag": (
        """from facts
    select n = sum(high)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`sum(high)` reads a row of orders once for each of its rows of lines",
            "to read each row of orders once, `group by oid, high` in a first query, "
            "select them and `lines = count()`, and take `sum(high)` in a second "
            "query that reads `from` it",
            "to count the rows of table facts that have it, take `sum(1 for row in "
            "group if row.high == 1)`",
        ],
    ),
    "group of one order": (
        """from facts
    group by oid
    select oid, total = sum(amount)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`sum(amount)` reads a row of orders once for each of its rows of lines",
            "to read each row of orders once, take `coalesce(max(amount), 0)`, the one "
            "value of each group",
            "to read it once for each row of lines, `group by oid, line_no` in a "
            "first query, select them and `line_value = sum(amount)`, and take "
            "`sum(line_value)` in a second query that reads `from` it",
        ],
    ),
    "group of one order with a value": (
        """from facts
    group by oid
    select oid, total = sum(fee)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`sum(fee)` reads a row of orders once for each of its rows of lines",
            "to read each row of orders once, take `max(fee)`, the one value of each "
            "group",
            "to read it once for each row of lines, `group by oid, line_no` in a "
            "first query, select them and `line_value = sum(fee)`, and take "
            "`sum(line_value)` in a second query that reads `from` it",
        ],
    ),
    "median": (
        """from paid
    select mid = median(amount)
""",
        [
            "An aggregate may read rows repeated by JOIN pays of table paid: "
            "`median(amount)` reads a row of orders once for each of its rows of pays",
            "to read each row of orders once, `group by oid, amount` in a first "
            "query, select them and `lines = count()`, and take `median(amount)` in a "
            "second query that reads `from` it",
            "to read it once for each row of pays, group a first query by a unique "
            "key of pays, which must be declared and selected up to this query",
            "if `order_id` names one row of pays, declare `pays_key = "
            "unique(order_id)` in shape Pay",
        ],
    ),
    "list": (
        """from facts
    group by region
    select region, names = string_agg(note, ", ", order by note)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            '`string_agg(note, ", ", order by note)` reads a row of orders once for '
            "each of its rows of lines",
            "to read each row of orders once, `group by region, oid, note` in a first "
            'query, select them and `lines = count()`, and take `string_agg(note, ", '
            '", order by note)` in a second query that reads `from` it',
            "to read it once for each row of lines, `group by region, oid, line_no` "
            'in the first query, select them and `line_value = string_agg(note, "", '
            'order by note)`, and take `string_agg(line_value, ", ", order by '
            "line_value)` in the second",
        ],
    ),
    "key behind two tables": (
        """from kept
    group by area
    select area, total = sum(amount)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table bare, read "
            "through table kept: `sum(amount)` reads a row of orders once for each of "
            "its rows of lines",
            "to read each row of orders once, select `orders_id = orders.id` in table "
            "bare, `orders_id` in table kept, `group by area, orders_id, amount` in a "
            "first query, select them and `lines = count()`, and take `sum(amount)` "
            "in a second query that reads `from` it",
            "to read it once for each row of table kept, take `sum(amount * lines)` "
            "there",
        ],
    ),
    "test of the other side": (
        """from facts
    select total = sum(amount if qty > 1 else 0)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`sum(amount if qty > 1 else 0)` reads a row of orders once for each of "
            "its rows of lines",
            "to read each row of orders once, `group by oid, amount` in a first "
            "query, select them and `hit = max(1 if qty > 1 else 0)`, and take "
            "`sum(amount if hit == 1 else 0)` in a second query that reads `from` it",
            "to read it once for each row of lines, `group by oid, line_no` in a "
            "first query, select them and `line_value = sum(amount if qty > 1 else "
            "0)`, and take `sum(line_value)` in a second query that reads `from` it",
        ],
    ),
    # The bare name reads a field outside the generator, whose row reads it inside.
    "a generator's test of the other side": (
        """from facts
    select total = sum(r.amount for r in group if r.qty > 1)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`sum(r.amount for r in group if r.qty > 1)` reads a row of orders once "
            "for each of its rows of lines",
            "to read each row of orders once, `group by oid, amount` in a first "
            "query, select them and `hit = max(1 if qty > 1 else 0)`, and take "
            "`sum(row.amount for row in group if row.hit == 1)` in a second query that "
            "reads `from` it",
            "to read it once for each row of lines, `group by oid, line_no` in a "
            "first query, select them and `line_value = sum(r.amount for r in group "
            "if r.qty > 1)`, and take `sum(line_value)` in a second query that reads "
            "`from` it",
        ],
    ),
    "a generator over one order": (
        """from facts
    group by oid
    select oid, total = sum(r.fee for r in group if r.fee > 5)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`sum(r.fee for r in group if r.fee > 5)` reads a row of orders once for "
            "each of its rows of lines",
            "to read each row of orders once, take `coalesce(max(fee if fee > 5 else "
            "None), 0)`, the one value of each group",
            "to read it once for each row of lines, `group by oid, line_no` in a "
            "first query, select them and `line_value = sum(r.fee for r in group if "
            "r.fee > 5)`, and take `sum(line_value)` in a second query that reads "
            "`from` it",
        ],
    ),
    "a generator over the rows of a JOIN": (
        """from facts
    inner join parts on parts.region == facts.region
    group by parts.n
    select parts.n, total = sum(r.amount for r in group if r.qty > 1)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`sum(amount if qty > 1 else None)` reads a row of orders once for each "
            "of its rows of lines",
            "to read each row of orders once, `group by parts.n, facts.oid, "
            "facts.amount` in a first query over the same JOINs, select them and `hit "
            "= max(1 if qty > 1 else 0)`, and take `sum(amount if hit == 1 else "
            "None)` in a second query that reads `from` it",
            "to read it once for each row of lines, `group by parts.n, facts.oid, "
            "facts.line_no` in a first query over the same JOINs, select them and "
            "`line_value = sum(amount if qty > 1 else None)`, and take "
            "`sum(line_value)` in a second query that reads `from` it",
        ],
    ),
    "window": (
        """from orders
    inner join lines on lines.order_id == orders.id
    select line_no, total = sum(orders.amount) window(partition by orders.region)
""",
        [
            "A window may read rows repeated by JOIN lines: `sum(orders.amount) "
            "window(partition by orders.region)` reads a row of orders once for each "
            "of its rows of lines",
            "to read each row of orders once, `group by orders.region, orders.id, "
            "orders.amount` in a first query over the same JOINs, select them and "
            "`lines = count()`, and take `sum(amount) window(partition by region)` in "
            "a second query that reads `from` it",
            "to read it once for each row of lines, `group by orders.region, "
            "orders.id, lines.line_no` in the first query, select them and "
            "`line_value = sum(orders.amount)`, and take `sum(line_value) "
            "window(partition by region)` in the second",
        ],
    ),
    "window over groups": (
        """from facts
    group by region, oid, line_no, amount
    select region, n = count(), total = sum(amount) window(partition by region)
""",
        [
            "A window may read rows repeated by JOIN lines of table facts: "
            "`sum(amount) window(partition by region)` reads a row of orders once for "
            "each of its rows of lines",
            "take the window in a second query that reads `from` this one: over its "
            "rows the message names a text for each reading",
        ],
    ),
    "value of a window": (
        """from totals
    select whole = sum(total)
""",
        [
            "An aggregate may read a value that a window of table totals repeats: "
            "`sum(total)` reads `total` once for each row of its partition",
            "to read it once for each partition, `group by order_id, total` in a "
            "first query, select them and `lines = count()`, and take `sum(total)` in "
            "a second query that reads `from` it",
            "to read it once for each row of table totals, `group by order_id, "
            "line_no` in the first query, select them and `line_value = sum(total)`, "
            "and take `sum(line_value)` in the second",
        ],
    ),
    "first value": (
        """from totals
    select whole = sum(first)
""",
        [
            "An aggregate may read a value that a window of table totals repeats: "
            "`sum(first)` reads `first` once for each row of its partition",
            "to read one value for each partition, keep one row of each, as `where n "
            "== 1` does with `n = row_number()` over the same partition",
            "to read it once for each row of table totals, `group by order_id, "
            "line_no` in a first query, select them and `line_value = sum(first)`, "
            "and take `sum(line_value)` in a second query that reads `from` it",
        ],
    ),
    "reader with a JOIN": (
        """from facts
    inner join orders on orders.id == facts.oid
    group by orders.customer_id
    select orders.customer_id, total = sum(facts.amount)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`sum(facts.amount)` reads a row of orders once for each of its rows of "
            "lines",
            "to read each row of orders once, `group by orders.customer_id, "
            "facts.oid, facts.amount` in a first query over the same JOINs, select "
            "them and `lines = count()`, and take `sum(amount)` in a second query "
            "that reads `from` it",
            "to read it once for each row of lines, `group by orders.customer_id, "
            "facts.oid, facts.line_no` in the first query, select them and "
            "`line_value = sum(facts.amount)`, and take `sum(line_value)` in the "
            "second",
        ],
    ),
    "arithmetic of one order in a query with a JOIN": (
        """from facts
    inner join orders on orders.id == facts.oid
    group by facts.oid
    select id = facts.oid, total = sum(facts.amount * facts.fee)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`sum(facts.amount * facts.fee)` reads a row of orders once for each of "
            "its rows of lines",
            "to read each row of orders once, `group by facts.oid, facts.fee, "
            "facts.amount` in a first query over the same JOINs, select them and "
            "`lines = count()`, and take `sum(amount * fee)` in a second query that "
            "reads `from` it",
            "to read it once for each row of lines, `group by facts.oid, "
            "facts.line_no` in the first query, select them and `line_value = "
            "sum(facts.amount * facts.fee)`, and take `sum(line_value)` in the second",
        ],
    ),
    "a text of one order": (
        """from facts
    group by oid
    select oid, names = string_agg(note, ", ", order by note)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            '`string_agg(note, ", ", order by note)` reads a row of orders once for '
            "each of its rows of lines",
            "to read each row of orders once, `group by oid, note` in a first query, "
            'select them and `lines = count()`, and take `string_agg(note, ", ", '
            "order by note)` in a second query that reads `from` it",
            "to read it once for each row of lines, `group by oid, line_no` in the "
            'first query, select them and `line_value = string_agg(note, "", order by '
            'note)`, and take `string_agg(line_value, ", ", order by line_value)` in '
            "the second",
        ],
    ),
    "a row that repeats another": (
        """from twice
    select total = sum(least if least > 2 else fee)
""",
        [
            "An aggregate may read rows repeated by JOIN groups of table twice: "
            "`sum(least if least > 2 else fee)` reads a row of groups once for each "
            "of its rows of pays",
            "to read each row of groups once, aggregate groups in a query of its own "
            "before the JOIN",
            "to read it once for each row of table twice, `group by fee, least` in a "
            "first query, select them and `lines = count()`, and take `sum(least * "
            "lines if least > 2 else fee * lines)` in a second query that reads "
            "`from` it",
            "if `paid` names one row of pays, declare `pays_key = unique(paid)` in "
            "shape Pay",
        ],
    ),
    "a key to declare": (
        """from rated
    select total = sum(fee)
""",
        [
            "An aggregate may read rows repeated by JOIN rates of table rated: "
            "`sum(fee)` reads a row of orders once for each of its rows of rates",
            "to read each row of orders once, `group by oid, fee` in a first query, "
            "select them and `lines = count()`, and take `sum(fee)` in a second query "
            "that reads `from` it",
            "to read it once for each row of table rated, take `sum(fee * lines)` "
            "there",
            "if `code` names one row of rates, declare `rates_key = unique(code)` in "
            "shape Rate",
        ],
    ),
    "no key of a side with several rows": (
        """from rated
    select mean = avg(fee)
""",
        [
            "An aggregate may read rows repeated by JOIN rates of table rated: "
            "`avg(fee)` reads a row of orders once for each of its rows of rates",
            "to read each row of orders once, `group by oid, fee` in a first query, "
            "select them and `lines = count()`, and take `avg(fee)` in a second query "
            "that reads `from` it",
            "to read it once for each row of rates, group a first query by a unique "
            "key of rates, which must be declared and selected up to this query",
            "if `code` names one row of rates, declare `rates_key = unique(code)` in "
            "shape Rate",
        ],
    ),
    "no key where the JOIN tests more": (
        """from ranged
    select total = sum(fee)
""",
        [
            "An aggregate may read rows repeated by JOIN rates of table ranged: "
            "`sum(fee)` reads a row of orders once for each of its rows of rates",
            "to read each row of orders once, `group by oid, fee` in a first query, "
            "select them and `lines = count()`, and take `sum(fee)` in a second query "
            "that reads `from` it",
            "to read it once for each row of table ranged, take `sum(fee * lines)` "
            "there",
        ],
    ),
    "the latest row": (
        """from dated
    select total = sum(fee)
""",
        [
            "An aggregate may read rows repeated by JOIN rates of table dated: "
            "`sum(fee)` reads a row of orders once for each of its rows of rates",
            "to read each row of orders once, select `orders_id = orders.id` in table "
            "dated, `group by orders_id, fee` in a first query, select them and "
            "`lines = count()`, and take `sum(fee)` in a second query that reads "
            "`from` it",
            "to read it once for each row of table dated, take `sum(fee * lines)` "
            "there",
            "if only the latest row of rates counts and `code` and `since` name one "
            "row of rates, write `asof` before its JOIN and declare `rates_key = "
            "unique(code, since)` in shape Rate",
        ],
    ),
    "a key that the rows may not have": (
        """from lined
    select total = sum(paid)
""",
        [
            "An aggregate may read rows repeated by JOIN pays of table lined: "
            "`sum(paid)` reads a row of pays once for each of its rows of lines",
            "to read each row of pays once, if `order_id` names one row of pays: "
            "declare `pays_key = unique(order_id)` in shape Pay, `group by order_id, "
            "paid` in a first query, select them and `lines = count()`, and take "
            "`sum(paid)` in a second query that reads `from` it",
            "if not, give shape Pay a key of its own and group by that",
            "to read it once for each row of table lined, take `sum(paid * lines)` "
            "there",
        ],
    ),
    "order of a list": (
        """from facts
    group by region
    select region, names = string_agg(note, "\\n", order by fee desc, note)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            '`string_agg(note, "\\n", order by fee desc, note)` reads a row of '
            "orders once for each of its rows of lines",
            "to read each row of orders once, `group by region, oid, note, fee` in a "
            "first query, select them and `lines = count()`, and take "
            '`string_agg(note, "\\n", order by fee desc, note)` in a second query '
            "that reads `from` it",
            "to read it once for each row of lines, `group by region, oid, line_no, "
            "fee` in the first query, select them and `line_value = string_agg(note, "
            '"", order by note)`, and take `string_agg(line_value, "\\n", order by '
            "fee desc, line_value)` in the second",
        ],
    ),
    "order by a key": (
        """from facts
    group by region
    select region, names = string_agg(note, ", ", order by oid)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            '`string_agg(note, ", ", order by oid)` reads a row of orders once for '
            "each of its rows of lines",
            "to read each row of orders once, `group by region, oid, note` in a first "
            'query, select them and `lines = count()`, and take `string_agg(note, ", '
            '", order by oid)` in a second query that reads `from` it',
            "to read it once for each row of lines, `group by region, oid, line_no` "
            'in the first query, select them and `line_value = string_agg(note, "", '
            'order by note)`, and take `string_agg(line_value, ", ", order by oid, '
            "line_no)` in the second",
        ],
    ),
    "average by a computed key": (
        """from facts
    let half = fee % 2
    group by half
    select half, mean = avg(Float(amount) if fee in (1, 3) else None)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`avg(Float(amount) if fee in (1, 3) else None)` reads a row of orders "
            "once for each of its rows of lines",
            "to read each row of orders once, `group by half, oid, fee, amount` in a "
            "first query with this `let`, select them and `lines = count()`, and take "
            "`avg(Float(amount) if fee in (1, 3) else None)` in a second query that "
            "reads `from` it",
            "to read it once for each row of lines, `group by half, oid, line_no` in "
            "the first query, select them and `line_value = sum(Float(amount) if fee "
            "in (1, 3) else None) if count(Float(amount) if fee in (1, 3) else None) > "
            "0 else None`, and take `avg(line_value)` in the second",
        ],
    ),
    "average of one order": (
        """from facts
    group by oid
    select oid, mean = avg(fee)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`avg(fee)` reads a row of orders once for each of its rows of lines",
            "to read each row of orders once, take `Float(max(fee))`, the one value "
            "of each group",
            "to read it once for each row of lines, `group by oid, line_no` in a "
            "first query, select them and `line_value = sum(fee)`, and take "
            "`avg(line_value)` in a second query that reads `from` it",
        ],
    ),
    "average that no text can write": (
        """from facts
    select line_no, mean = avg(fee) window(partition by region order by fee)
""",
        [
            "A window may read rows repeated by JOIN lines of table facts: `avg(fee) "
            "window(partition by region order by fee)` reads a row of orders once for "
            "each of its rows of lines",
            "to read each row of orders once, aggregate orders in a query of its own "
            "before the JOIN",
            "to read it once for each row that repeats it, group a first query by a "
            "unique key of lines too, select the value under a name, and aggregate "
            "that name in a second query that reads `from` it",
        ],
    ),
    "a conditional sum of no rows": (
        """from facts
    where fee > 3
    select total = sum(f.amount for f in group if f.fee > 5)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table facts: "
            "`sum(f.amount for f in group if f.fee > 5)` reads a row of orders once "
            "for each of its rows of lines",
            "to read each row of orders once, `group by oid, fee, amount` in a first "
            "query with this `where`, select them and `lines = count()`, and take "
            "`sum(f.amount for f in group if f.fee > 5)` in a second query that reads "
            "`from` it",
            "to read it once for each row of lines, `group by oid, line_no` in the "
            "first query, select them and `line_value = sum(f.amount for f in group "
            "if f.fee > 5)`, and take `sum(line_value)` in the second",
        ],
    ),
    "a partition without a name": (
        """from shares
    select n = count(whole)
""",
        [
            "An aggregate may read a value that a window of table shares repeats: "
            "`count(whole)` reads `whole` once for each row of its partition",
            "to read it once for each partition, `group by region, whole` in a first "
            "query, select them and `lines = count()`, and take `count(whole)` in a "
            "second query that reads `from` it",
            "to read it once for each row of table shares, take `count()`",
        ],
    ),
    "a choice of a window's value": (
        """from halves
    select total = sum(half)
""",
        [
            "An aggregate may read a value that a window of table shares, read "
            "through table halves, repeats: `sum(half)` reads `whole` once for each "
            "row of its partition",
            "to read one value for each partition, keep one row of each, as `where n "
            "== 1` does with `n = row_number()` over the same partition",
            "to read it once for each row of table halves, `group by id` in a first "
            "query, select them and `line_value = sum(half)`, and take "
            "`sum(line_value)` in a second query that reads `from` it",
        ],
    ),
    "a key that may be None": (
        """from met
    select mean = avg(amount)
""",
        [
            "An aggregate may read rows repeated by JOIN parts of table met: "
            "`avg(amount)` reads a row of orders once for each of its rows of parts",
            "to read each row of orders once, `group by oid, amount` in a first "
            "query, select them and `lines = count()`, and take `avg(amount)` in a "
            "second query that reads `from` it",
            "to read it once for each row of parts, select `parts_region = parts.region` "
            "in table met, `group by oid, parts_region` in the first query, select them "
            "and `line_value = sum(amount) if count(amount) > 0 else None`, and take "
            "`avg(line_value)` in the second",
        ],
    ),
    "a constant of rows that no key tells apart": (
        """from spread
    select mean = avg(whole)
""",
        [
            "An aggregate may read rows repeated by JOIN orders of table spread: "
            "`avg(whole)` reads a row of shares once for each of its rows of orders",
            "to read each row of shares once, aggregate shares in a query of its own "
            "before the JOIN",
            "to read it once for each row of orders, group a first query by a unique "
            "key of orders, which must be declared and selected up to this query",
        ],
    ),
    "a choice between two sides": (
        """from chosen
    select mean = avg(value)
""",
        [
            "An aggregate may read rows repeated by JOIN lines of table chosen: "
            "`avg(value)` reads a row of orders once for each of its rows of lines",
            "to read each row of orders once, aggregate orders in a query of its own "
            "before the JOIN",
            "to read it once for each row of lines, select `orders_id = orders.id` "
            "and `lines_line_no = lines.line_no` in table chosen, `group by "
            "orders_id, lines_line_no` in a first query, select them and `line_value "
            "= sum(value) if count(value) > 0 else None`, and take "
            "`avg(line_value)` in a second query that reads "
            "`from` it",
        ],
    ),
    "a test of rows without the side": (
        """from valued
    select total = sum(amount if line_no > 1 else 0)
""",
        [
            "An aggregate may read rows repeated by JOIN orders of table valued: "
            "`sum(amount if line_no > 1 else 0)` reads a row of orders once for each "
            "of its rows of lines",
            "to read each row of orders once, aggregate orders in a query of its own "
            "before the JOIN",
            "to read it once for each row of lines, `group by oid, order_id, line_no` "
            "in a first query, select them and `line_value = sum(amount if line_no > "
            "1 else 0)`, and take `sum(line_value)` in a second query that reads "
            "`from` it",
        ],
    ),
    "a value of rows without the side": (
        """from valued
    select mean = avg(worth)
""",
        [
            "An aggregate may read rows repeated by JOIN orders of table valued: "
            "`avg(worth)` reads a row of orders once for each of its rows of lines",
            "to read each row of orders once, aggregate orders in a query of its own "
            "before the JOIN",
            "to read it once for each row of lines, `group by oid, order_id, line_no` "
            "in a first query, select them and `line_value = sum(worth)`, and take "
            "`avg(line_value)` in a second query that reads `from` it",
        ],
    ),
}


def _errors(run: cli_public.Run) -> list[Any]:
    return [item for item in run.json["diagnostics"] if item["severity"] == "error"]


@pytest.mark.parametrize("name", _THROUGH)
def test_a_total_through_a_table_names_a_text_for_each_reading(
    tmp_path: Path, name: str
) -> None:
    """A file and a project say the same at the call: the cause, and the ways as the suggestion.
    The JOIN, or the output of the window, is the project's related place."""
    body, parts = _THROUGH[name]
    text = f"{_REPEATING}query q:\n    {body}"
    root = cli_public.project(tmp_path, {"main.pietto": text})
    [file] = _errors(cli_public.run("check", root / "main.pietto", "--format", "json"))
    [shown] = _errors(cli_public.run("check", "--project", root, "--format", "json"))
    assert (file["code"], shown["code"]) == ("PIE-S2381", "PIE-S2333")
    assert file["message"] == shown["message"] == "; ".join(parts)
    assert file["suggestion"] == shown["suggestion"] == "; ".join(parts[1:])
    lines = text.splitlines()
    assert file["location"]["line"] == shown["location"]["line"]
    call = lines[shown["location"]["line"] - 1][shown["location"]["column"] - 1 :]
    assert call.startswith(("sum(", "avg(", "count(", "median(", "string_agg("))
    [place] = shown["related_locations"]
    origin = lines[place["location"]["line"] - 1].strip()
    assert origin.startswith(("inner join", "left join")) or " window(" in origin


_FREE = """    from facts
    group by region
    select:
        region
        n = count()
        high = sum(1 for f in group if f.high == 1)
        known = count(1 if amount is not None else None)
        fees = count_distinct(fee)
        least = min(amount)
        most = max(amount)
        some = any(f.amount > 5 for f in group)
        every = all(f.amount > 5 for f in group)
        pieces = sum(qty)
        pair = sum(qty * fee)
"""


@pytest.mark.parametrize(
    "reader",
    [
        "table both:\n    union all kept, bare\n",
        "query rich:\n    from lines\n    where qty in kept\n    select qty\n",
    ],
)
def test_no_text_adds_a_column_to_a_table_whose_columns_another_reader_counts(
    tmp_path: Path, reader: str
) -> None:
    """A set operation and an `in` take the table as it is, with one column here."""
    tables = """table bare:
    from orders
    inner join lines on lines.order_id == orders.id
    select amount

table kept:
    from bare
    where amount > 5
    select amount

"""
    model = _REPEATING[: _REPEATING.index("table facts:")] + tables
    query = "\nquery q:\n    from kept\n    select total = sum(amount)\n"
    ways = {}
    for name, text in {"alone": model + query, "read": model + reader + query}.items():
        root = cli_public.project(tmp_path / name, {"main.pietto": text})
        run = cli_public.run("check", "--project", root, "--format", "json")
        [ways[name]] = [item["suggestion"].split("; ") for item in _errors(run)]
    assert ways["alone"][0].startswith(
        "to read each row of orders once, select `orders_id = orders.id` in table bare,"
    )
    assert ways["read"] == [
        "to read each row of orders once, aggregate orders in a query of its own "
        "before the JOIN",
        "to read it once for each row of table kept, `group by amount` in a first "
        "query, select them and `lines = count()`, and take `sum(amount * lines)` in "
        "a second query that reads `from` it",
    ]


_TOTALS = """table by_region:
    from orders
    group by region
    select region, total = sum(amount)

table fees:
    from orders
    group by region
    select region, fee = sum(fee)

table pieces:
    from orders
    inner join lines on lines.order_id == orders.id
    group by orders.region
    select region = orders.region, qty = sum(lines.qty)

table has:
    from lines
    group by order_id
    select order_id, n = count(), qty = sum(qty)

table got:
    from pays
    group by order_id
    select order_id, paid = sum(paid)

table monthly:
    from orders
    let period = year(placed) * 12 + month(placed)
    group by period
    select month = period, total = sum(amount)

"""
_THREE = """    from by_region
    full join fees on fees.region == by_region.region{more}
    {kind} join pieces on pieces.region == {region}
    select region = {region}, total, fee, qty
"""
_EITHER = "coalesce(by_region.region, fees.region)"
# A table, the columns that a total of it may add, and those that it may not.
_ONE_ROW = {
    "coalesce beside the key": (
        """    from orders
    left join has on has.order_id == orders.id
    select:
        n = coalesce(has.n, 0)
        more = coalesce(has.n, 0) + 1
        some = has.n if has.n is not None else 0
        none = 1 + (0 if has.n is None else has.n)
        rest = amount - coalesce(has.qty, 0)
""",
        ["n", "more", "some", "none", "rest"],
        [],
    ),
    "totals of two facts": (
        """    from orders
    left join has on has.order_id == orders.id
    left join got on got.order_id == orders.id
    select:
        pieces = coalesce(has.qty, 0)
        paid = coalesce(got.paid, 0)
        both = coalesce(has.qty, 0) + coalesce(got.paid, 0)
""",
        ["pieces", "paid", "both"],
        [],
    ),
    "defaults of many columns": (
        """    from many
    select kept = orders_amount * (%s), lost = orders_amount * (%s)

table many:
    from orders
    left join lines on lines.order_id == orders.id
    select:
        orders_amount = orders.amount
%s"""
        % (
            " + ".join(f"c{at}" for at in range(12)),
            " + ".join(f"d{at}" for at in range(12)),
            "".join(
                f"        c{at} = coalesce(lines.qty + {at}, {at})\n"
                f"        d{at} = coalesce(orders.fee + {at}, {at})\n"
                for at in range(12)
            ),
        ),
        ["kept"],
        ["lost"],
    ),
    # Each default is a constant, or else its table would have to show a missing row once.
    "defaults of two tables": (
        """    from counted
    inner join settled on settled.id == counted.id
    select id = counted.id, both = counted.n + settled.paid

table counted:
    from orders
    left join has on has.order_id == orders.id
    select orders.id, n = coalesce(has.n, 0)

table settled:
    from orders
    left join got on got.order_id == orders.id
    select orders.id, paid = coalesce(got.paid, 0)
""",
        ["both"],
        [],
    ),
    "coalesce of a repeated value": (
        """    from orders
    left join lines on lines.order_id == orders.id
    select:
        fee = coalesce(orders.amount, orders.fee)
        qty = coalesce(lines.qty, 0)
        both = coalesce(lines.qty, orders.fee)
        some = coalesce(lines.qty if lines.qty > 1 else None, orders.fee)
        worth = orders.amount * coalesce(lines.qty, 0)
        flat = orders.amount * coalesce(lines.qty if lines.qty > 1 else None, 1)
        most = orders.amount * (%s)
        last = (%s) * orders.amount
        least = %s
        less = orders.amount * (%s)
"""
        % (
            " + ".join(f"coalesce(lines.qty + {at}, {at})" for at in range(70)),
            " + ".join(f"coalesce(lines.qty + {at}, {at})" for at in range(70)),
            " + ".join(f"coalesce(lines.qty + {at}, {at})" for at in range(33)),
            " + ".join(f"coalesce(orders.fee + {at}, {at})" for at in range(70)),
        ),
        # The fee stands for a quantity only where the order has no line.
        ["qty", "both", "worth", "most", "last", "least"],
        ["fee", "some", "flat", "less"],
    ),
    "month of a day": (
        """    from orders
    left join monthly on monthly.month == year(orders.placed) * 12 + month(orders.placed)
    select fee, total
""",
        ["fee"],
        ["total"],
    ),
    "year before": (
        """    from monthly
    let prev = monthly
    left join prev on prev.month == monthly.month - 12
    select total = monthly.total, before = prev.total
""",
        ["total", "before"],
        [],
    ),
    "in WHERE": (
        """    from monthly
    let prev = monthly
    cross join prev
    where prev.month + 12 == monthly.month
    select total = monthly.total, before = prev.total
""",
        ["total", "before"],
        [],
    ),
    "a Float finds no key": (
        """    from orders
    inner join has on has.order_id == Float(orders.fee) / 2
    select amount, n
""",
        [],
        ["amount", "n"],
    ),
    "one of several fields of a key": (
        """    from orders
    inner join lines on lines.order_id == orders.id + 1
    select amount, qty
""",
        ["qty"],
        ["amount"],
    ),
    "two totals": (
        """    from by_region
    full join fees on fees.region == by_region.region
    select region = coalesce(by_region.region, fees.region), total, fee
""",
        ["total", "fee"],
        [],
    ),
    "three totals": (
        _THREE.format(kind="full", region=_EITHER, more=""),
        ["total", "fee", "qty"],
        [],
    ),
    "three totals and their spine": (
        _THREE.format(kind="right", region=_EITHER, more=""),
        ["total", "fee", "qty"],
        [],
    ),
    "three totals by the name of one": (
        _THREE.format(kind="full", region="by_region.region", more=""),
        ["total", "fee", "qty"],
        [],
    ),
    # A region whose fee is small stands in a row of its own beside its total.
    "a FULL JOIN that tests more": (
        _THREE.format(kind="full", region=_EITHER, more=" and fees.fee > 3"),
        ["total", "fee"],
        ["qty"],
    ),
    "another value beside the keys": (
        _THREE.format(
            kind="full", region='coalesce(by_region.region, "none")', more=""
        ),
        ["total"],
        ["qty"],
    ),
}


@pytest.mark.parametrize("name", _ONE_ROW)
def test_a_computed_value_names_the_row_that_a_key_names(
    tmp_path: Path, name: str
) -> None:
    """An `on` fills a key with an expression, `coalesce` shows one of its values, and the keys of
    a FULL JOIN are one: both modes ask the same of each column of the table."""
    body, once, repeated = _ONE_ROW[name]
    data, _ = _REPEATING.split("table facts:")
    totals = "".join(f"        t_{at} = sum({at})\n" for at in [*once, *repeated])
    text = (
        f"{data}{_TOTALS}table t:\n{body}\nquery q:\n    from t\n    select:\n{totals}"
    )
    root = cli_public.project(tmp_path, {"main.pietto": text})
    lines = text.splitlines()
    for where in ((root / "main.pietto",), ("--project", root)):
        found = _errors(cli_public.run("check", *where, "--format", "json"))
        shown = [lines[item["location"]["line"] - 1].strip() for item in found]
        assert {item["code"] for item in found} <= {"PIE-S2381", "PIE-S2333"}, found
        assert shown == [f"t_{at} = sum({at})" for at in repeated]


# The JOIN of a table whose rows repeat an order, and the advice that repairs it.
_ADVICE = {
    "rates on rates.code == orders.note": (
        "",
        "if `code` names one row of rates, declare `rates_key = unique(code)` in shape Rate",
    ),
    "spot on spot.code == orders.note": (
        "table spot:\n    from rates\n    where rate > 0\n    select code, rate\n\n",
        "if `code` names one row of rates, declare `rates_key = unique(code)` in shape Rate",
    ),
    "one": (
        'table one:\n    from rates\n    where code == "x"\n    select rate\n\n',
        "if `code` names one row of rates, declare `rates_key = unique(code)` in shape Rate",
    ),
    "rates": (
        "",
        "if `code` names one row of rates, declare `rates_key = unique(code)` in shape Rate",
    ),
    "rates on rates.code == orders.note and orders.placed >= rates.since": (
        "",
        "if only the latest row of rates counts and `code` and `since` name one row of "
        "rates, write `asof` before its JOIN and declare `rates_key = unique(code, "
        "since)` in shape Rate",
    ),
    "rates on rates.code == orders.note and orders.placed > rates.since": ("", None),
    "rates on rates.rate == 3 and orders.placed >= rates.since": ("", None),
    "rates on rates.code == orders.note and orders.placed >= rates.noted": ("", None),
    "rates on rates.code == orders.note and rates.since >= orders.placed": ("", None),
    "spot on spot.code == orders.note and spot.since <= orders.placed": (
        "table spot:\n    from rates\n    where rate > 0\n    select code, since\n\n",
        None,
    ),
}


@pytest.mark.parametrize("joined", _ADVICE)
def test_what_a_message_asks_to_declare_repairs_the_program(
    tmp_path: Path, joined: str
) -> None:
    """A key, or an `asof` JOIN with its key, is named only where it ends the refusal, and with
    what must be true of the rows. A JOIN that `asof` refuses gets no such advice."""
    tables, advice = _ADVICE[joined]
    data, _ = _REPEATING.split("table facts:")
    kind = "inner" if " on " in joined else "cross"
    kept = '    where rates.code == "x"\n' if joined == "rates" else ""
    text = (
        f"{data}{tables}table t:\n    from orders\n    {kind} join {joined}\n{kept}"
        "    select oid = orders.id, fee\n\nquery q:\n    from t\n    select x = sum(fee)\n"
    )

    def refused(text: str) -> list[Any]:
        root = cli_public.project(tmp_path, {"main.pietto": text})
        file = _errors(
            cli_public.run("check", root / "main.pietto", "--format", "json")
        )
        shown = _errors(cli_public.run("check", "--project", root, "--format", "json"))
        assert [item["message"] for item in file] == [item["message"] for item in shown]
        return file

    [found] = refused(text)
    *_, last = found["suggestion"].split("; ")
    if advice is None:
        assert not last.startswith("if ")
        return
    assert last == advice
    [key] = re.findall(r"declare `([^`]*)`", advice)
    repaired = text.replace("    since: Date\n", f"    since: Date\n    {key}\n")
    if "asof" in advice:
        repaired = repaired.replace("inner join rates", "asof inner join rates")
    assert refused(repaired) == []


def test_a_text_keeps_out_of_the_way_of_other_names(tmp_path: Path) -> None:
    """A parameter of the header stands in the query itself, a `let` hides a column of its name,
    two tables of one name are told apart by their modules, and a long chain is cut."""
    data, tables = _REPEATING.split("table facts:")
    exported = "export source orders, source lines, table bare\n\n"
    main = """from "data.pietto" import table bare as given

table bare:
    from given
    select area = region, amount

query over_two:
    from bare
    select total = sum(amount)

query over_parameter(least: Int):
    from given
    where amount > least
    group by region
    select region, total = sum(amount)

query over_let:
    from given
    let orders_id = 3
    group by region
    select region, total = sum(amount)

table c0:
    from bare
    select amount
"""
    chain = "".join(
        f"\ntable c{at}:\n    from c{at - 1}\n    select amount\n"
        for at in range(1, 40)
    )
    main += (
        f"{chain}\nquery over_chain:\n    from c39\n    select total = sum(amount)\n"
    )
    files = {
        "data.pietto": f"{exported}{data}table facts:{tables}",
        "main.pietto": main,
    }
    root = cli_public.project(tmp_path, files)
    run = cli_public.run("check", "--project", root, "--format", "json")
    two, parameter, hidden, long = [item["message"] for item in _errors(run)]
    assert (
        "of table bare of module data.pietto, read through table bare of module main.pietto: "
        in two
    )
    assert (
        "select `orders_id = orders.id` in table bare of module data.pietto, `orders_id` in "
        "table bare of module main.pietto, `group by orders_id, amount`" in two
    )
    assert (
        "`group by region, orders_id, amount` in a relation `let` of this query with this "
        "`where`, select them and `lines = count()`, and take `sum(amount)` in this query, "
        "which reads `from` it" in parameter
    )
    assert "select `orders_id_value = orders.id` in table bare" in hidden
    assert "`group by region, orders_id_value, amount` in a first query, " in hidden
    assert "table c10 and 29 more: `sum(amount)`" in long
    assert "aggregate orders in a query of its own before the JOIN" in long
    # The text for the parameter, as it stands.
    moved = """query over_parameter(least: Int):
    let first:
        from given
        where amount > least
        group by region, orders_id, amount
        select region, orders_id, amount, lines = count()
    from first
    group by region
    select region, total = sum(amount)
"""
    files = {
        "data.pietto": files["data.pietto"].replace(
            "    select region = orders.region, amount\n",
            "    select orders_id = orders.id, region = orders.region, amount\n",
        ),
        "main.pietto": f'from "data.pietto" import table bare as given\n\n{moved}',
    }
    assert _project_errors(tmp_path / "moved", files) == []


def test_the_columns_of_a_text_have_no_name_of_a_let() -> None:
    """The first query takes the `let`s over, and no output has the name of one."""
    rows = """    from bare
    let again = orders
    inner join again on again.amount == bare.amount
    let bare_amount = 1
    let again_amount = 2
    let lines = 3
"""
    [found] = check(
        f"{_REPEATING}query q:\n{rows}    select x = sum(bare.amount * again.amount)\n"
    ).diagnostics
    keys = "again_amount_2 = again.amount", "bare_amount_2 = bare.amount"
    lines, call = "lines_2 = count()", "sum(bare_amount_2 * again_amount_2 * lines_2)"
    assert found.message.endswith(
        "`group by again.amount, bare.amount` in a first query over the same JOINs, select "
        f"them as `{keys[0]}` and `{keys[1]}` and `{lines}`, and take `{call}` in a second "
        "query that reads `from` it"
    )
    first = f"table first:\n{rows}    group by again.amount, bare.amount\n"
    first += f"    select {', '.join([*keys, lines])}\n\n"
    second = f"query q:\n    from first\n    select x = {call}\n"
    assert check(_REPEATING + first + second).diagnostics == ()


# What a rule says of `id + 1` holds with a parameter only where that has a value.
_ADDED = {
    "total": (
        "    from orders\n    inner join lines on lines.order_id == orders.id\n"
        "    let k = lines.line_no + p\n{}    group by k\n    select k, x = sum(orders.fee)\n",
        "PIE-S2333",
    ),
    "limit": (
        "    from orders\n    let k = id + p\n{}    select fee\n    order by k\n    limit 2\n",
        "PIE-S2389",
    ),
    "limit by the value": (
        "    from orders\n    let k = id + p\n{}    select fee\n    order by id + p\n    limit 2\n",
        "PIE-S2389",
    ),
    "window": (
        "    from orders\n    let k = id + p\n{}    select id, x = lag(fee) window(order by k)\n",
        "PIE-S2389",
    ),
    "list": (
        "    from orders\n    let k = id + p\n{}"
        '    select x = string_agg(note, ",", order by k)\n',
        "PIE-S2104",
    ),
    "list by the value": (
        "    from orders\n    let k = id + p\n{}"
        '    select x = string_agg(note, ",", order by id + p)\n',
        "PIE-S2104",
    ),
}


@pytest.mark.parametrize("name", _ADDED)
def test_a_parameter_that_may_be_none_tells_no_two_rows_apart(
    tmp_path: Path, name: str
) -> None:
    """With `p` None each `id + p` is None: all rows are one group, and tie in an order."""
    body, code = _ADDED[name]

    def errors(kind: str, kept: str) -> list[Any]:
        text = f"{_REPEATING}query q(p: {kind}):\n{body.format(kept)}"
        root = cli_public.project(tmp_path, {"main.pietto": text})
        run = cli_public.run("check", "--project", root, "--format", "json")
        return _errors(run)

    assert errors("Int", "") == []
    [found] = errors("Int | None", "")
    assert found["code"] == code
    if name != "total":
        assert "add `k is not None` to the query's `where`" in found["message"]
    for test in ("k is not None", "k > 0", "p is not None", "3 >= p", "0 < p * 2"):
        assert errors("Int | None", f"    where {test}\n") == [], test
    # Rows without a value pass these.
    for test in ("coalesce(k, 1) > 0", "p is not None or k is None"):
        [found] = errors("Int | None", f"    where {test}\n")
        assert found["code"] == code, test


def test_a_let_of_a_file_is_named_as_one(tmp_path: Path) -> None:
    """As in a project."""
    data, _ = _REPEATING.split("table facts:")
    text = f"""{data}query q:
    let joined:
        from orders
        inner join lines on lines.order_id == orders.id
        select region = orders.region, amount
    from joined
    select total = sum(amount)
"""
    root = cli_public.project(tmp_path, {"main.pietto": text})
    [file] = _errors(cli_public.run("check", root / "main.pietto", "--format", "json"))
    [shown] = _errors(cli_public.run("check", "--project", root, "--format", "json"))
    assert "JOIN lines of `let` joined: " in file["message"]
    assert "select `orders_id = orders.id` in `let` joined, " in file["message"]
    assert file["message"] == shown["message"]


def test_a_value_that_has_no_end_is_told_in_words(tmp_path: Path) -> None:
    """Each text is for a query without the `let`s, of which each reads the last one twice."""
    data, _ = _REPEATING.split("table facts:")
    messages = []
    for count in (3, 40):
        lets = "".join(
            f"    let v{k} = v{k - 1} + v{k - 1}\n" for k in range(1, count + 1)
        )
        text = f"""{data}table joined:
    from orders
    inner join lines on lines.order_id == orders.id
    select orders.region, orders.id, amount

query q:
    from joined
    let v0 = amount
{lets}    group by region
    select region, total = sum(v{count})
"""
        root = cli_public.project(tmp_path / str(count), {"main.pietto": text})
        [found] = _errors(
            cli_public.run("check", "--project", root, "--format", "json")
        )
        assert found["code"] == "PIE-S2333"
        messages.append(found["message"])
    assert "take `sum(amount + amount + (amount + amount) + " in messages[0]
    assert messages[1].endswith(
        "`sum(v40)` reads a row of orders once for each of its rows of lines; "
        "to read each row of orders once, aggregate orders in a query of its own before the JOIN; "
        "to read it once for each row that repeats it, group a first query by what the aggregate "
        "reads, select `lines = count()` in it too, and aggregate the value times `lines`"
    )


def test_what_reads_a_set_of_values_or_the_rows_that_it_names_stays_free(
    tmp_path: Path,
) -> None:
    """A repeated row changes none of them, and a line is there once."""
    text = f"{_REPEATING}query q:\n{_FREE}"
    root = cli_public.project(tmp_path, {"main.pietto": text})
    for run in (
        cli_public.run("check", root / "main.pietto", "--format", "json"),
        cli_public.run("check", "--project", root, "--format", "json"),
    ):
        assert run.json["diagnostics"] == []


def _project_errors(root: Path, files: dict[str, str]) -> list[tuple[str, str]]:
    """The query and the cause of each error of a project."""
    root = cli_public.project(root, files)
    found = _errors(cli_public.run("check", "--project", root, "--format", "json"))
    causes = []
    for item in found:
        above = files[item["location"]["path"]].splitlines()[: item["location"]["line"]]
        owner = next(line for line in reversed(above) if line[:1].isalpha())
        causes.append((owner, item["message"].split("; ")[0]))
        assert item["code"] == "PIE-S2333"
    return causes


def test_a_total_through_lets_modules_and_lists_is_refused_too(tmp_path: Path) -> None:
    """The message names a relation `let` as one, and only the first query that repeats a row
    has the error: a reader of its total adds a new value."""
    data, tables = _REPEATING.split("table facts:")
    exported = "".join(
        f"export source {name}\n" for name in ("orders", "lines", "pays", "rates")
    )
    main = """from "data.pietto" import source orders, source lines, table facts

query over_module:
    from facts
    select total = sum(fee)

query over_let:
    let joined:
        from orders
        let l = lines
        inner join l on l.order_id == orders.id
        select fee = orders.fee
    from joined
    select total = sum(fee)

table by_region:
    from facts
    group by region
    select region, total = sum(fee)

query over_total:
    from by_region
    select total = sum(total)

table running:
    from lines
    select order_id, line_no, whole = sum(qty) window(partition by order_id)

table bills:
    let own:
        capture orders
        from running
        where running.order_id == orders.id
        select line_no, whole
        order by line_no
    from orders
    select id, items = collect own

query over_list:
    from bills
    select id, n = len(bills.items), total = sum(i.whole for i in bills.items)

table flat:
    from bills
    let item = unnest(bills.items)
    cross join item
    select id = bills.id, whole = item.whole

query over_elements:
    from flat
    select total = sum(whole), n = count()
"""
    files = {
        "data.pietto": f"{exported}export table facts\n\n{data}table facts:{tables}",
        "main.pietto": main,
    }
    cause = "An aggregate may read rows repeated by JOIN {} of {}: `sum(fee)` reads a row of "
    cause += "orders once for each of its rows of {}"
    window = (
        "An aggregate may read a value that a window of table running, read through "
    )
    assert _project_errors(tmp_path, files) == [
        ("query over_module:", cause.format("lines", "table facts", "lines")),
        ("query over_let:", cause.format("l", "`let` joined", "l")),
        ("table by_region:", cause.format("lines", "table facts", "lines")),
        (
            "query over_list:",
            f"{window}`let` own, repeats: `sum(i.whole for i in bills.items)` reads `whole` "
            "once for each row of its partition",
        ),
        (
            "query over_elements:",
            f"{window}`let` own and table flat, repeats: `sum(whole)` reads `whole` once for "
            "each row of its partition",
        ),
    ]


@pytest.mark.parametrize("shown", ("customer_id", "customer_id, id", "id, customer_id"))
def test_a_window_hands_on_the_key_of_its_rows_and_no_other_field(
    tmp_path: Path, shown: str
) -> None:
    """A project took the first field that a table with a window selects for the key in its place
    in the source. A JOIN on that field passed for one with a key, and the total of the query
    added each of its orders once for each row of the table."""
    data, _ = _REPEATING.split("table facts:")
    text = f"""{data}table ranked:
    from orders
    select {shown}, place = rank() window(order by placed, id)

table kept:
    from ranked
    select {shown}, place

query q:
    from orders
    inner join kept on kept.customer_id == orders.id
    select total = sum(orders.fee), n = count()
"""
    root = cli_public.project(tmp_path, {"main.pietto": text})
    [file] = _errors(cli_public.run("check", root / "main.pietto", "--format", "json"))
    [shown_] = _errors(cli_public.run("check", "--project", root, "--format", "json"))
    assert (file["code"], shown_["code"]) == ("PIE-S2381", "PIE-S2333")
    assert file["location"]["line"] == shown_["location"]["line"]
    # The key itself is handed on from any place.
    if "id, " in shown or ", id" in shown:
        text = text.replace("kept.customer_id == orders.id", "kept.id == orders.id")
        root = cli_public.project(tmp_path / "key", {"main.pietto": text})
        for where in ((root / "main.pietto",), ("--project", root)):
            assert _errors(cli_public.run("check", *where, "--format", "json")) == []


def test_a_group_without_a_key_holds_each_query_of_one_row(tmp_path: Path) -> None:
    """Two outer JOINs leave out the row that the key names: the group of None holds one row for
    each of the others, and the total of a fourth stood in both."""
    data, _ = _REPEATING.split("table facts:")
    body = """table most:
    from lines
    select top = max(qty)

table least:
    from pays
    select low = max(paid)

table fees:
    from orders
    select whole = max(fee)

query q:
    from orders
    full join most on most.top == orders.id
    full join least on least.low == orders.id
    cross join fees
    group by orders.id
    select g = orders.id, total = sum(fees.whole)
"""
    [(owner, cause)] = _project_errors(tmp_path, {"main.pietto": data + body})
    assert owner == "query q:" and "`sum(fees.whole)` reads a row of fees" in cause


@pytest.mark.parametrize("second", ("orders.region", 'coalesce(orders.region, "")'))
def test_a_group_of_two_keys_that_are_none_holds_a_row_of_each_side(
    tmp_path: Path, second: str
) -> None:
    """The region None of one side and that of the other each stand alone in a FULL JOIN, in one
    group: a line beside both was added twice. A key that is never None names one row."""
    data, _ = _REPEATING.split("table facts:")
    text = f"""{data}table some:
    from orders
    group by region
    select region, n = count()

table more:
    from orders
    let key = {second}
    group by key
    select region = key, n = count()

query q:
    from some
    full join more on more.region == some.region
    cross join lines
    group by some.region, more.region
    select a = some.region, b = more.region, total = sum(lines.qty)
"""
    root = cli_public.project(tmp_path, {"main.pietto": text})
    codes = {
        name: [
            item["code"]
            for item in _errors(cli_public.run("check", *where, "--format", "json"))
        ]
        for name, where in {
            "file": (root / "main.pietto",),
            "project": ("--project", root),
        }.items()
    }
    if second == "orders.region":
        assert codes == {"file": ["PIE-S2381"], "project": ["PIE-S2333"]}
    else:
        assert codes["project"] == []


def test_each_refused_total_of_a_report_costs_alike() -> None:
    """A wide report over a table that repeats rows was accepted before: `check` wrote every other
    total again for each repair of each, which took 64 times as long for 4 times as many."""

    def seconds(totals: int) -> float:
        body = "".join(f"        t{at} = sum(amount + {at})\n" for at in range(totals))
        source = f"{_REPEATING}query q:\n    from facts\n    select:\n{body}"
        start = time.process_time()
        diagnostics = check(source).diagnostics
        used = time.process_time() - start
        assert [item.code for item in diagnostics] == ["PIE-S2381"] * totals
        return used

    # Windows counts this clock in steps of 1/64 s, so one check can read as 0.
    assert seconds(400) < 25 * max(1 / 64, *(seconds(100) for _ in range(3)))


def test_a_total_of_many_defaults_is_judged_at_once() -> None:
    """A sum of 200 defaults took 9 seconds: each was judged by all that the sum reads."""
    tables, _ = _REPEATING.split("table facts:")

    def seconds(call: str, defaults: int, more: str = "", code: str = "") -> float:
        shape = "".join(f"    v{at}: Int | None\n" for at in range(defaults))
        value = " + ".join(f"coalesce(wide.v{at}, 0)" for at in range(defaults))
        source = (
            f"{tables}shape Wide:\n    order_id: Int\n    place: Int\n{shape}"
            "    wide_key = unique(order_id, place)\n\n"
            'source wide: Wide = postgres.table("wide")\n\n'
            f"table t:\n    from orders\n{more}"
            "    left join wide on wide.order_id == orders.id\n"
            f"    select value = {value}\n\nquery q:\n    from t\n    select x = {call}\n"
        )
        start = time.process_time()
        diagnostics = check(source).diagnostics
        used = time.process_time() - start
        assert [item.code for item in diagnostics] == ([code] if code else [])
        return used

    # Windows counts this clock in steps of 1/64 s, so one check can read as 0.
    plain = max(1 / 64, *(seconds("count()", 200) for _ in range(3)))
    assert seconds("sum(value)", 400) < 100 * plain
    more = "    left join lines on lines.order_id == orders.id\n"
    assert seconds("sum(value)", 200, more, "PIE-S2381") < 150 * plain


@pytest.mark.parametrize("call", ("{}", "lower({})"))
def test_a_chain_of_choices_costs_what_its_length_does(call: str) -> None:
    """Each `let` doubled the ways by which the next one comes to its two values, which were judged
    each by itself: a file with 12 of them took 7 seconds."""

    def seconds(names: int) -> float:
        chain = "".join(
            f"    let z{at} = coalesce(z{at - 1} if txns.v > {at} else None, z{at - 1})\n"
            for at in range(1, names + 1)
        )
        source = (
            f"{_KEY_TYPES_SOURCE}query q:\n    from txns\n    let a = accounts\n"
            f"    inner join a on a.id == txns.i\n    let z0 = a.grp\n{chain}"
            f'    select x = string_agg({call.format(f"z{names}")}, "|", order by txns.id)\n'
        )
        start = time.process_time()
        diagnostics = check(source).diagnostics
        used = time.process_time() - start
        assert [item.code for item in diagnostics] == ["PIE-S2381"]
        return used

    # Windows counts this clock in steps of 1/64 s, so one check can read as 0.
    assert seconds(12) < 20 * max(1 / 64, *(seconds(3) for _ in range(3)))


def test_a_wide_mapping_of_two_sides_is_judged_by_their_values() -> None:
    """A mapping with 160 values of two sides took 4 seconds: each of them was judged by itself."""

    def seconds(values: int) -> float:
        mapping = "Text(txns.id)"
        for at in range(values):
            side = "a.grp" if at % 2 else "Text(txns.id)"
            mapping = f"{side} if txns.v == {at} else {mapping}"
        source = (
            f"{_KEY_TYPES_SOURCE}query q:\n    from txns\n    let a = accounts\n"
            "    left join a on a.id == txns.i\n    group by txns.v\n    select:\n"
            f'        txns.v\n        x = string_agg(lower({mapping}), "|", order by txns.id)\n'
        )
        start = time.process_time()
        diagnostics = check(source).diagnostics
        used = time.process_time() - start
        assert [item.code for item in diagnostics] == ["PIE-S2381"]
        return used

    # Windows counts this clock in steps of 1/64 s, so one check can read as 0.
    assert seconds(160) < 100 * max(1 / 64, *(seconds(10) for _ in range(3)))


def test_a_sum_of_many_choices_is_judged_by_the_value_of_the_line(
    tmp_path: Path,
) -> None:
    """A line has one product, so each of its costs is read once beside the price of the line, or
    the 0 of one that has none. Such sums have more combinations of values than are read one by
    one, and one of them was judged without the price that its 0 stands for."""
    costs = [
        f"coalesce(products.eu{at} if lines.eu == 1 else products.us{at}, 0)"
        for at in range(5)
    ]
    plain = [f"coalesce(products.us{at}, 0)" for at in range(5)]
    choice = "lines.net if lines.kind == 1 else lines.gross if lines.kind == 2 else lines.extra"
    price = f"coalesce({choice}, 0)"
    once = {
        "charged": ["sale + products.us1 if products.us1 is not None else sale"],
        "four": [price, *costs[:3]],
        "first": [price, *costs],
        "last": [*costs, price],
        "amid": [*costs[:3], price, *costs[3:]],
        "halves": [f"({' + '.join(costs)})", f"({' + '.join([price, *costs])})"],
        "defaults": [price, *plain, *(f"{cost} * 2" for cost in plain * 3)],
        "known": [price, *(f"products.eu{at}" for at in range(5)), *costs],
    }
    # A value that is read again adds no combination.
    again = [
        "coalesce(products.us0 if lines.eu == 1 else lines.net, lines.gross, 0)",
        "coalesce(lines.net, 0)",
    ]
    repeated = {
        "quoted": ["base + lines.extra if lines.extra is not None else base"],
        "costs_alone": costs,
        "defaults_alone": plain * 4,
        "flagged": [f"({choice} if lines.kind > 0 else 0)", *costs],
        "flagged_last": [*costs[:4], f"({choice} if lines.kind > 0 else 0)"],
        "flag": [*costs, "(1 if lines.kind == 1 else 0)"],
    }
    fields = "".join(
        f"    eu{at}: Int | None\n    us{at}: Int | None\n" for at in range(5)
    )
    tables = "".join(
        f"        {name} = {' + '.join(terms)}\n"
        for name, terms in [*once.items(), *repeated.items()]
    )
    totals = "".join(f"        t_{at} = sum({at})\n" for at in [*once, *repeated])
    text = f"""shape Product:
    id: Int
{fields}    product_key = unique(id)

shape Line:
    order_id: Int
    line_no: Int
    product_id: Int
    kind: Int
    eu: Int
    net: Int | None
    gross: Int | None
    extra: Int | None
    line_key = unique(order_id, line_no)

source products: Product = postgres.table("products")
source lines: Line = postgres.table("lines")

table worth:
    from lines
    inner join products on products.id == lines.product_id
    let sale = lines.net - products.eu0 if products.eu0 is not None else lines.net
    let base = products.us0 - lines.gross if lines.gross is not None else products.us0
    select:
{tables}
query q:
    from worth
    select:
{totals}
table again:
    from products
    left join lines on lines.product_id == products.id
    select value = {" + ".join(again * 9)}

query z:
    from again
    select total = sum(value)
"""
    root = cli_public.project(tmp_path, {"main.pietto": text})
    shown = text.splitlines()
    for where in ((root / "main.pietto",), ("--project", root)):
        found = _errors(cli_public.run("check", *where, "--format", "json"))
        assert {item["code"] for item in found} == {
            "PIE-S2333" if where[0] == "--project" else "PIE-S2381"
        }
        assert [shown[item["location"]["line"] - 1].strip() for item in found] == [
            f"t_{at} = sum({at})" for at in repeated
        ]


@pytest.mark.parametrize(
    ("column", "repeated"), [("1 + None", True), ("qty if qty > 1 else None", False)]
)
def test_what_stands_for_a_column_of_none_is_of_no_row(
    tmp_path: Path, column: str, repeated: bool
) -> None:
    """As the 0 of `coalesce(None, 0)`; the 0 for a missing quantity is of the row of the line."""
    data, _ = _REPEATING.split("table facts:")
    text = f"""{data}table t:
    from orders
    inner join lines on lines.order_id == orders.id
    select fee, bonus = {column}

table u:
    from t
    select value = fee + coalesce(bonus, 0)

query q:
    from u
    select total = sum(value)
"""
    root = cli_public.project(tmp_path, {"main.pietto": text})
    for where in ((root / "main.pietto",), ("--project", root)):
        found = _errors(cli_public.run("check", *where, "--format", "json"))
        assert len(found) == repeated, found


@pytest.mark.parametrize(
    ("value", "repeated"),
    (
        ("round(order_lines.price, 1)", False),
        ("round(order_lines.price * order_lines.n, 2)", False),
        ("coalesce(round(order_lines.price, 1), 0)", False),
        ("1 if order_lines.n > 0 else 0", False),
        ("0 if order_lines.n is None else 1", False),
        ("coalesce(1 if order_lines.n > 0 else None, 0)", False),
        ("2 if order_lines.n > 10 else 1 if order_lines.n > 0 else 0", False),
        ("1 if order_lines.n > 10 else 1 if order_lines.n > 0 else None", False),
        ("0 if order_lines.n is None else 1 if order_lines.n > 3 else 2", False),
        (
            "coalesce(1 if order_lines.n > 3 else 2 if order_lines.n > 1 else None, 0)",
            False,
        ),
        ("2 if order_lines.n > 0 else 1", True),
        ("2 if order_lines.n > 10 else 1 if order_lines.n > 0 else 3", True),
        ("2 if order_lines.n > 10 else 1 if order_lines.n is None else 0", True),
    ),
)
@pytest.mark.parametrize("join", ("left", "full"))
def test_an_order_without_lines_adds_nothing_through_a_table(
    tmp_path: Path, join: str, value: str, repeated: bool
) -> None:
    """It has None for each of them, or the 0 that its table writes; another number counts."""
    text = f"""shape Order:
    id: Int
    customer_id: Int
    order_key = unique(id)

shape Line:
    id: Int
    order_id: Int
    price: Decimal(10, 2)
    n: Int
    line_key = unique(id)

source orders: Order = postgres.table("orders")

source order_lines: Line = postgres.table("order_lines")

table sales:
    from orders
    {join} join order_lines on orders.id == order_lines.order_id
    select customer_id, total = {value}

query answer:
    from sales
    group by customer_id
    select customer_id, revenue = sum(total)
"""
    root = cli_public.project(tmp_path, {"main.pietto": text})
    for where in ((root / "main.pietto",), ("--project", root)):
        found = _errors(cli_public.run("check", *where, "--format", "json"))
        assert len(found) == repeated, found


def test_a_package_is_not_asked_for_a_column(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The table of a dependency hides the key of the order, and its reader cannot change it."""
    data, _ = _REPEATING.split("table facts:")
    tables = "".join(
        f"""table {name}:
    from orders
    inner join lines on lines.order_id == orders.id
    select region = orders.region, amount{more}

"""
        for name, more in (("hidden", ""), ("shown", ", oid = orders.id"))
    )
    tables += """table owed:
    from orders
    inner join pays on pays.order_id == orders.id
    select oid = orders.id, amount

"""
    readers = "\n".join(
        f"query {name}_total:\n    from {name}\n    select total = {call}(amount)\n"
        for name, call in (("hidden", "sum"), ("shown", "sum"), ("owed", "avg"))
    )
    names = "table hidden, table shown, table owed"
    base = _package(
        "base",
        "base",
        {"main.pietto": f"export {names}\n\n{data}{tables}"},
    )
    text = f'from "package:example/base/main.pietto" import {names}\n\n{readers}'
    root = _package(".", "root", {"main.pietto": text}, ("base",))
    found = _check_packages(tmp_path, capsys, base, root)
    cause = (
        "An aggregate may read rows repeated by JOIN lines of table {}: `sum(amount)` "
    )
    cause += "reads a row of orders once for each of its rows of lines"
    each = "to read it once for each row of table {}, "
    assert [(code, message.split("; ")) for code, _, _, _, message in found] == [
        (
            "PIE-S2333",
            [
                cause.format("hidden"),
                "to read each row of orders once, aggregate orders in a query of its own "
                "before the JOIN",
                each.format("hidden")
                + "`group by amount` in a first query, select them and `lines = count()`, "
                "and take `sum(amount * lines)` in a second query that reads `from` it",
            ],
        ),
        (
            "PIE-S2333",
            [
                cause.format("shown"),
                "to read each row of orders once, `group by oid, amount` in a first query, "
                "select them and `lines = count()`, and take `sum(amount)` in a second "
                "query that reads `from` it",
                each.format("shown") + "take `sum(amount * lines)` there",
            ],
        ),
        (
            "PIE-S2333",
            [
                cause.format("owed").replace("lines", "pays").replace("sum", "avg"),
                "to read each row of orders once, `group by oid, amount` in a first query, "
                "select them and `lines = count()`, and take `avg(amount)` in a second "
                "query that reads `from` it",
                # Its reader can neither declare a key there nor select one.
                "to read it once for each row of pays, group a first query by a unique key "
                "of pays, which the package that has it must declare and select",
            ],
        ),
    ]


@pytest.mark.parametrize(
    ("column", "repeated"),
    [
        ("None", True),
        ("1 + None", True),
        ("qty if qty is None else None", True),
        ("None if qty is not None else qty", True),
        ("qty if False else None", True),
        ("qty + 1 if qty is None else None", True),
        ("None if qty is not None or lines.line_no > 1 else qty", True),
        ("qty if qty is None or False else None", True),
        ("qty if qty > lines.qty else None", True),
        ("qty if 2 > 4 else None", True),
        ("qty if (1 + None) > 3 else None", True),
        ("nullif(qty, lines.qty)", True),
        ("nullif(abs(qty), abs(lines.qty))", True),
        ("qty if qty > 0 else None", False),
        ("qty if lines.line_no > 0 else None", False),
        ("nullif(qty, lines.line_no)", False),
    ],
)
def test_a_projected_constant_cannot_stand_for_a_column_of_none(
    tmp_path: Path, column: str, repeated: bool
) -> None:
    """A payment times a constant is still one payment, even through two columns."""
    data, _ = _REPEATING.split("table facts:")
    text = f"""{data}table t:
    from orders
    inner join lines on lines.order_id == orders.id
    select g = 1, bonus = {column}, fallback = 1

table u:
    from t
    inner join orders on orders.id == t.g
    select g, factor = coalesce(t.bonus, t.fallback)

query q:
    from u
    inner join pays on pays.order_id == u.g
    select total = sum(u.factor * pays.paid)
"""
    root = cli_public.project(tmp_path, {"main.pietto": text})
    for where, code in (
        ((root / "main.pietto",), "PIE-S2381"),
        (("--project", root), "PIE-S2333"),
    ):
        found = _errors(cli_public.run("check", *where, "--format", "json"))
        assert [item["code"] for item in found] == ([code] if repeated else []), found


@pytest.mark.parametrize("column", ("1 + None", "qty if qty > 0 else None"))
def test_a_column_of_none_in_one_branch_cannot_name_a_row(
    tmp_path: Path, column: str
) -> None:
    """A real quantity in the other branch gives the first branch no quantity."""
    data, _ = _REPEATING.split("table facts:")
    text = f"""{data}table first:
    from orders
    inner join lines on lines.order_id == orders.id
    select g = 1, bonus = {column}, fallback = 1

table other:
    from lines
    select g = 1, bonus = qty, fallback = 1

table t:
    union all first, other

table u:
    from t
    inner join orders on orders.id == t.g
    select g, factor = coalesce(t.bonus, t.fallback)

query q:
    from u
    inner join pays on pays.order_id == u.g
    select total = sum(u.factor * pays.paid)
"""
    root = cli_public.project(tmp_path, {"main.pietto": text})
    found = _errors(cli_public.run("check", "--project", root, "--format", "json"))
    expected = ["PIE-S2333"] if column == "1 + None" else []
    assert [item["code"] for item in found] == expected, found


@pytest.mark.parametrize("branches", ["first, other", "other, first"])
@pytest.mark.parametrize("filtered", [False, True])
def test_a_product_ignores_a_union_branch_of_none(
    tmp_path: Path, branches: str, filtered: bool
) -> None:
    data, _ = _REPEATING.split("table facts:")
    text = f"""{data}table first:
    from lines
    select order_id, v = 1 + None

table other:
    from lines
    select order_id, v = qty

table t:
    union all {branches}

query q:
    from t
    inner join pays on pays.order_id == t.order_id
    {"where t.v is not None" if filtered else ""}
    select total = sum(t.v * pays.paid)
"""
    root = cli_public.project(tmp_path, {"main.pietto": text})
    assert not _errors(cli_public.run("check", "--project", root, "--format", "json"))
    # Giving the missing branch a non-null multiplier would count a payment twice.
    (root / "main.pietto").write_text(text.replace("1 + None", "1"), encoding="utf-8")
    found = _errors(cli_public.run("check", "--project", root, "--format", "json"))
    assert [item["code"] for item in found] == ["PIE-S2333"], found

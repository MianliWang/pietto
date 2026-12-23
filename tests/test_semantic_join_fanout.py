"""The single-file fan-out rule for aggregates over JOIN rows.

The facts each relation's rule reads are the ones the analyzer builds from its
file. The queries named faN are admitted and those named frN refused; the
others name the case they pin. Each JOIN names its input with `let` and
states its match in `on`, through a shape-typed relationship call where a
declared key proves it.
"""

from __future__ import annotations

import re
from pathlib import Path
import time

import pytest

from _pietto_project_check import _check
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
        names = string_agg(customers.name, ", ", order by r.id)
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
    "that reads `from` it"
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


_REFUSED = (
    # The hand-written equality matches the key of customers, not of o.
    ("fr1", "count(customers.id)", _repeated("JOIN o", _match("o"))),
    # The call matches the key of c, not of orders.
    ("fr2", "count(c.name)", _repeated("JOIN c", _match("orders"))),
    ("fr3", "count(orders.id)", _repeated("JOIN r", _match("r"))),
    # A query carries no declared key in a single file.
    ("fr4", "count(orders.id)", _repeated("JOIN c")),
    ("fr5", "sum(orders.amount)", _repeated("JOIN t")),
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
        _repeated("JOIN r", _match("customers")),
    ),
    (
        "delimiter_from_customer",
        "string_agg(r.label",
        _repeated("JOIN r", _match("customers")),
    ),
    (
        "ordered_from_value",
        "string_agg(customers.name",
        _repeated("JOIN o", _match("o")),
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
    assert project[0][4] == (
        f"Project relation semantic completion is unavailable: fc1 (a{first[1:]})"
    )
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
            _match("orders"),
        ),
    ),
)
def test_an_aggregate_that_reads_no_input_names_no_repeated_join(
    join: str, value: str, remedy: str
) -> None:
    """Its rows are repeated by every JOIN at once. A single file also refuses
    the argument of `sum(1)` with PIE-S2315, a project both arguments."""

    source = (
        _FANOUT_SOURCE.split("query named_customers:")[0]
        + f"query no_field:\n    from orders\n    {join}\n"
        f"    select:\n        n = {value}\n"
    )
    facts = join_script(source)
    lines = source.split("\n")
    line = lines.index(f"        n = {value}") + 1
    assert located(facts.fanout("no_field")) == [
        ("PIE-S2381", _repeated(remedy=remedy), line, 13)
    ]


@pytest.mark.parametrize("function", ("first", "last"))
def test_ordered_value_key_cannot_prove_the_value_is_not_repeated(
    function: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = (
        _FANOUT_SOURCE.split("query named_customers:")[0]
        + "query q:\n    from customers\n    let r = regions\n"
        "    inner join r on customer_region(customers, r)\n"
        "    group by customers.region_id\n"
        f'    select value = coalesce({function}(r.label, order by customers.id), "")\n'
    )
    # Both modes refuse the call over any JOIN rows, a single file without the
    # fan-out rule (test_first_and_last_keep_their_own_join_refusal); a project's
    # rule does not read the order key as the value's input either.
    assert [item.code for item in check(source).diagnostics] == ["PIE-S2334"]
    fanout, call = _check(tmp_path, capsys, {"main.pietto": source})
    assert call[0] == "PIE-S2334"
    code, *_, message = fanout
    clause = _repeated("JOIN r", _match("customers"))
    assert (code, message) == (
        "PIE-S2333",
        f"Project relation semantic completion is unavailable: q (a{clause[1:]})",
    )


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
    ("ordered_joined_value", "JOIN r", _match("customers")),
    ("ordered_from_value", "JOIN o", _match("o")),
    ("delimiter_from_customer", "JOIN r", _match("customers")),
)
# The project proves JOINs to a query that the bounded single-file rule
# deliberately leaves unproven: it carries the key of customers through the
# query `named_customers`, which the hand-written equality of fr4 matches.
_STRICTER = ("fr4", "fr5")


def test_fanout_messages_are_the_project_cause_clause(
    fanout: JoinScript, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    clauses: dict[str, str] = {}
    for item in _check(tmp_path, capsys, {"main.pietto": _FANOUT_SOURCE}):
        match = re.fullmatch(
            r"Project relation semantic completion is unavailable: (\w+) \((.*)\)",
            item[4],
        )
        assert item[0] == "PIE-S2333" and match is not None, item
        clauses[match.group(1)] = match.group(2)
    names = tuple(query for query, _, _ in _SAME_REMEDY)
    assert tuple(clauses) == names
    for query, joins, remedy in _SAME_REMEDY:
        message = _repeated(joins, remedy)
        assert clauses[query] == "a" + message[1:]
        assert {item.message for item in fanout.fanout(query)} == {message}
    for query in (*_STRICTER, *_ADMITTED):
        assert query not in clauses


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
                f"    let t{n} = s\n    full join t{n} on t{n}.id == "
                f"{f't{n - 1}' if n else 's'}.id\n"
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
    grp: Text
    k_id = unique(id)
    k_dec = unique(dec)
    k_flt = unique(flt)
    k_code = unique(code)
    k_day = unique(day)
    k_wild = unique(wild)
shape Txn:
    id: Int
    i: Int
    f: Float
    d: Decimal(30, 0)
    ts: Timestamp
    x: Any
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
    "int_same_value": ("same_value(txns.i, a.id)", False),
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

    return (
        "Project relation semantic completion is unavailable: q "
        f"(a{_repeated(join, _match(binding))[1:]})"
    )


@pytest.mark.parametrize("case", tuple(_KEY_TYPE_ON))
def test_an_on_equality_matches_a_key_only_where_it_keeps_its_distinctions(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], case: str
) -> None:
    """A Float compared with an Int or a Decimal key, either way round and in
    a relationship body, or an `Any` with an Int or an `Any` key, matches no
    key, so an aggregate over txns gets the refusal of an unmatched key:
    PIE-S2381 in a single file, PIE-S2333 in a project. An `==` of one type
    but `Any`, an alias, Int with Decimal or Timestamp with Date matches it; a
    `same_value` matches none, even of two fields that are never None."""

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

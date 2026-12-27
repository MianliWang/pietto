"""The merged plans of measures (Q15, S04): each model query beside the query of several SELECTs
that an author would write for it, over the world of `_pietto_sql_measures`. The first relation of
each twin holds a row for every group; each other one joins it on the group keys, None keys too."""

from __future__ import annotations

import _pietto_sql_measures as world

# The models of the shared world, and what only these queries need.
MODELS = (
    world.MODELS.replace(
        "    nation = nation on CustomerNation(customer, nation)\n",
        "    nation = nation on CustomerNation(customer, nation)\n"
        "    placed = orders on OrderCustomer(placed, customer)\n"
        "    customer_count = count()\n",
    )
    .replace(
        "    avg_order = order_total / order_count\n",
        "    avg_order = order_total / order_count\n"
        "    revenue_per_order = lines.revenue / order_count\n",
    )
    .replace(
        "    line_quantity = sum(l_quantity)\n",
        "    line_quantity = sum(l_quantity)\n"
        '    has_air = any(o.l_shipmode == "AIR" for o in group)\n'
        '    all_air = all(o.l_shipmode == "AIR" for o in group)\n',
    )
)

_NATION = """        left join customer on OrderCustomer(orders, customer)
        left join nation on CustomerNation(customer, nation)
"""
_LINES = """        let lines = lineitem
        inner join lines on LineOrder(lines, orders)
"""


def _by_nation(select: str, joins: str = "", where: str = "") -> str:
    # The compiler joins the paths in the order of their first reads: those of the keys first.
    lets, joined = (joins.split("\n", 1) + [""])[:2] if joins else ("", "")
    return (
        "        from orders\n"
        + (lets + "\n" if lets else "")
        + _NATION
        + joined
        + where
        + "        group by nation.n_name\n        select:\n            k0 = nation.n_name\n"
        + select
    )


_AIR = '        where any(LineOrder(l, orders) and l.l_shipmode == "AIR" for l in lineitem)\n'
_ORDER_BRANCH = "            m0 = count()\n            m1 = sum(orders.o_totalprice)\n"
_QUANTITY = "            m0 = sum(lines.l_quantity)\n"

# name -> (query over the models, the same query written out)
PAIRS: dict[str, tuple[str, str]] = {
    "m03": (
        """    from orders
    let n_name = customer.nation.n_name
    group by n_name
    select:
        n_name
        orders = order_count
        order_total
        line_quantity = lines.line_quantity
    order by n_name
""",
        f"""    let b0:
{_by_nation(_ORDER_BRANCH)}
    let b1:
{_by_nation(_QUANTITY, _LINES)}
    from b0
    left join b1 on same_value(b0.k0, b1.k0)
    select:
        n_name = b0.k0
        orders = b0.m0
        order_total = b0.m1
        line_quantity = coalesce(b1.m0, 0)
    order by n_name
""",
    ),
    "by_ship_mode": (
        """    from orders
    let mode = lines.l_shipmode
    group by mode
    select:
        mode
        order_total
        line_quantity = lines.line_quantity
    order by mode
""",
        """    let b0:
        from orders
        let lines = lineitem
        left join lines on LineOrder(lines, orders)
        group by lines.l_shipmode
        select:
            k0 = lines.l_shipmode
            m0 = sum(lines.l_quantity)

    let d1:
        from orders
        let lines = lineitem
        left join lines on LineOrder(lines, orders)
        group by lines.l_shipmode, orders.o_orderkey
        select:
            k0 = lines.l_shipmode
            a0 = orders.o_orderkey
            rows = count()

    let b1:
        from d1
        inner join orders on d1.a0 == orders.o_orderkey
        group by d1.k0
        select:
            k0 = d1.k0
            m0 = sum(orders.o_totalprice)

    from b0
    left join b1 on same_value(b0.k0, b1.k0)
    select:
        mode = b0.k0
        order_total = coalesce(b1.m0, 0)
        line_quantity = b0.m0
    order by mode
""",
    ),
    "air_orders": (
        """    from orders
    let n_name = customer.nation.n_name
    where any(l.l_shipmode == "AIR" for l in lines)
    group by n_name
    select:
        n_name
        orders = order_count
        line_quantity = lines.line_quantity
    order by n_name
""",
        # A relation `let` takes no `any(...)` of an author's: tables hold the parts.
        f"""table b0:
{_by_nation("            m0 = count()" + chr(10), "", _AIR)}
table b1:
{_by_nation(_QUANTITY, _LINES, _AIR)}
query NAME:
    from b0
    left join b1 on same_value(b0.k0, b1.k0)
    select:
        n_name = b0.k0
        orders = b0.m0
        line_quantity = coalesce(b1.m0, 0)
    order by n_name
""",
    ),
    # No measure of the customers: the groups themselves come from a relation of their own.
    "spine": (
        """    from customer
    group by nation.n_name
    select:
        nation.n_name
        placed.order_count
        placed.lines.line_quantity
    order by n_name
""",
        """    let b0:
        from customer
        left join nation on CustomerNation(customer, nation)
        group by nation.n_name
        select:
            k0 = nation.n_name
            rows = count()

    let b1:
        from customer
        let placed = orders
        left join nation on CustomerNation(customer, nation)
        inner join placed on OrderCustomer(placed, customer)
        group by nation.n_name
        select:
            k0 = nation.n_name
            m0 = count(placed.o_orderkey)

    let b2:
        from customer
        let placed = orders
        let lines = lineitem
        left join nation on CustomerNation(customer, nation)
        inner join placed on OrderCustomer(placed, customer)
        inner join lines on LineOrder(lines, placed)
        group by nation.n_name
        select:
            k0 = nation.n_name
            m0 = sum(lines.l_quantity)

    from b0
    left join b1 on same_value(b0.k0, b1.k0)
    left join b2 on same_value(b0.k0, b2.k0)
    select:
        n_name = b0.k0
        order_count = coalesce(b1.m0, 0)
        line_quantity = coalesce(b2.m0, 0)
    order by n_name
""",
    ),
    "one_row": (
        """    from orders
    select:
        order_total
        lines.line_quantity
""",
        """    let b0:
        from orders
        select:
            m0 = sum(orders.o_totalprice)

    let b1:
        from orders
        let lines = lineitem
        inner join lines on LineOrder(lines, orders)
        select:
            m0 = sum(lines.l_quantity)

    from b0
    cross join b1
    select:
        order_total = b0.m0
        line_quantity = b1.m0
""",
    ),
    # A customer stands beside each of its orders.
    "one_path_measure": (
        """    from orders
    group by o_orderpriority
    select:
        o_orderpriority
        order_count
        customer.customer_count
    order by o_orderpriority
""",
        """    let b0:
        from orders
        group by orders.o_orderpriority
        select:
            k0 = orders.o_orderpriority
            m0 = count()

    let d1:
        from orders
        left join customer on OrderCustomer(orders, customer)
        group by orders.o_orderpriority, customer.c_custkey
        select:
            k0 = orders.o_orderpriority
            a0 = customer.c_custkey
            rows = count()

    let b1:
        from d1
        inner join customer on d1.a0 == customer.c_custkey
        group by d1.k0
        select:
            k0 = d1.k0
            m0 = count(customer.c_custkey)

    from b0
    left join b1 on b0.k0 == b1.k0
    select:
        o_orderpriority = b0.k0
        order_count = b0.m0
        customer_count = coalesce(b1.m0, 0)
    order by o_orderpriority
""",
    ),
    "across_anchors": (
        """    from orders
    group by customer.nation.n_name
    select:
        customer.nation.n_name
        revenue_per_order
        largest = max(o_totalprice)
        gap = lines.revenue - order_total
    order by n_name
""",
        f"""    let b0:
{_by_nation("            m0 = count()" + chr(10) + "            m1 = max(orders.o_totalprice)" + chr(10) + "            m2 = sum(orders.o_totalprice)" + chr(10))}
    let b1:
{_by_nation("            m0 = sum(lines.l_extendedprice * (1 - lines.l_discount))" + chr(10), _LINES)}
    from b0
    left join b1 on same_value(b0.k0, b1.k0)
    select:
        n_name = b0.k0
        revenue_per_order = coalesce(b1.m0, 0) / nullif(b0.m0, 0)
        largest = b0.m1
        gap = coalesce(b1.m0, 0) - b0.m2
    order by n_name
""",
    ),
    "filtered_and_ranked": (
        """    from orders
    group by customer.nation.n_name
    select:
        customer.nation.n_name
        lines.line_quantity
        place = rank() window(order by line_quantity desc)
    having order_total >= 30
    order by place, n_name
    limit 2
""",
        f"""    let b0:
{_by_nation("            m0 = sum(orders.o_totalprice)" + chr(10))}
    let b1:
{_by_nation(_QUANTITY, _LINES)}
    from b0
    left join b1 on same_value(b0.k0, b1.k0)
    where b0.m0 >= 30
    select:
        n_name = b0.k0
        line_quantity = coalesce(b1.m0, 0)
        place = rank() window(order by coalesce(b1.m0, 0) desc)
    order by place, n_name
    limit 2
""",
    ),
    "two_ways": (
        """    from customer
    group by nation.n_name, c_mktsegment
    select:
        nation.n_name
        c_mktsegment
        customer_count
        placed.order_total
        placed.lines.line_quantity
    order by n_name, c_mktsegment
""",
        """    let b0:
        from customer
        left join nation on CustomerNation(customer, nation)
        group by nation.n_name, customer.c_mktsegment
        select:
            k0 = nation.n_name
            k1 = customer.c_mktsegment
            m0 = count()

    let b1:
        from customer
        let placed = orders
        left join nation on CustomerNation(customer, nation)
        inner join placed on OrderCustomer(placed, customer)
        group by nation.n_name, customer.c_mktsegment
        select:
            k0 = nation.n_name
            k1 = customer.c_mktsegment
            m0 = sum(placed.o_totalprice)

    let b2:
        from customer
        let placed = orders
        let lines = lineitem
        left join nation on CustomerNation(customer, nation)
        inner join placed on OrderCustomer(placed, customer)
        inner join lines on LineOrder(lines, placed)
        group by nation.n_name, customer.c_mktsegment
        select:
            k0 = nation.n_name
            k1 = customer.c_mktsegment
            m0 = sum(lines.l_quantity)

    from b0
    left join b1 on same_value(b0.k0, b1.k0) and b0.k1 == b1.k1
    left join b2 on same_value(b0.k0, b2.k0) and b0.k1 == b2.k1
    select:
        n_name = b0.k0
        c_mktsegment = b0.k1
        customer_count = b0.m0
        order_total = coalesce(b1.m0, 0)
        line_quantity = coalesce(b2.m0, 0)
    order by n_name, c_mktsegment
""",
    ),
    # The JOIN that the author wrote repeats each line; its key has two fields.
    "basket": (
        """    from lineitem
    let other = lineitem
    inner join other on other.l_orderkey == lineitem.l_orderkey
    group by other.l_shipmode
    select:
        other.l_shipmode
        lineitem.line_count
        lineitem.line_quantity
    order by l_shipmode
""",
        """    let d0:
        from lineitem
        let other = lineitem
        inner join other on other.l_orderkey == lineitem.l_orderkey
        group by other.l_shipmode, lineitem.l_orderkey, lineitem.l_linenumber
        select:
            k0 = other.l_shipmode
            a0 = lineitem.l_orderkey
            a1 = lineitem.l_linenumber
            rows = count()

    let b0:
        from d0
        inner join lineitem on d0.a0 == lineitem.l_orderkey and d0.a1 == lineitem.l_linenumber
        group by d0.k0
        select:
            k0 = d0.k0
            m0 = count()
            m1 = sum(lineitem.l_quantity)

    from b0
    select:
        l_shipmode = b0.k0
        line_count = b0.m0
        line_quantity = b0.m1
    order by l_shipmode
""",
    ),
    # Two orders with one key reach other groups: the plan relies on the key of the orders.
    "peers": (
        """    from orders
    let peer = orders
    inner join peer on peer.o_custkey == orders.o_custkey
    group by peer.o_orderpriority
    select:
        peer.o_orderpriority
        orders.order_count
        orders.order_total
    order by o_orderpriority
""",
        """    let d0:
        from orders
        let peer = orders
        inner join peer on peer.o_custkey == orders.o_custkey
        group by peer.o_orderpriority, orders.o_orderkey
        select:
            k0 = peer.o_orderpriority
            a0 = orders.o_orderkey
            rows = count()

    let b0:
        from d0
        inner join orders on d0.a0 == orders.o_orderkey
        group by d0.k0
        select:
            k0 = d0.k0
            m0 = count()
            m1 = sum(orders.o_totalprice)

    from b0
    select:
        o_orderpriority = b0.k0
        order_count = b0.m0
        order_total = b0.m1
    order by o_orderpriority
""",
    ),
    "group_tests": (
        """    from orders
    group by customer.nation.n_name
    select:
        customer.nation.n_name
        order_count
        lines.has_air
        lines.all_air
    order by n_name
""",
        f"""    let b0:
        from orders
{_NATION}        group by nation.n_name
        select:
            k0 = nation.n_name
            m0 = count()

    let b1:
{_by_nation('            m0 = count(lines.l_orderkey if lines.l_shipmode == "AIR" else None)' + chr(10) + '            m1 = count(None if lines.l_shipmode == "AIR" else lines.l_orderkey)' + chr(10), _LINES)}
    from b0
    left join b1 on same_value(b0.k0, b1.k0)
    select:
        n_name = b0.k0
        order_count = b0.m0
        has_air = coalesce(b1.m0, 0) > 0
        all_air = coalesce(b1.m1, 0) == 0
    order by n_name
""",
    ),
}


def twin(name: str, query: str) -> str:
    """The definitions of the query `name` written out, with the name `query`."""

    text = PAIRS[name][1]
    if text.startswith("table"):
        return text.replace("query NAME:", f"query {query}:")
    return f"query {query}:\n{text}"

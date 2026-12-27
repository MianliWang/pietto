"""The TPC-H shapes, sources and models (Q15) that the model tests share, and the declarations
that `check` refuses, each beside one that it accepts."""

from __future__ import annotations

SHAPES = """shape Nation:
    n_nationkey: Int
    n_name: Text
    nation_key = unique(n_nationkey)

shape Customer:
    c_custkey: Int
    c_nationkey: Int
    c_mktsegment: Text
    customer_key = unique(c_custkey)

shape Order:
    o_orderkey: Int
    o_custkey: Int
    o_totalprice: Decimal(15, 2)
    o_orderdate: Date
    o_orderpriority: Text
    order_key = unique(o_orderkey)

shape Line:
    l_orderkey: Int
    l_linenumber: Int
    l_quantity: Decimal(15, 2)
    l_extendedprice: Decimal(15, 2)
    l_discount: Decimal(15, 2)
    l_shipmode: Text
    line_key = unique(l_orderkey, l_linenumber)

"""
SOURCES = """source nation: Nation = postgres.table("nation")
source customer: Customer = postgres.table("customer")
source orders: Order = postgres.table("orders")
source lineitem: Line = postgres.table("lineitem")

"""
RELATIONSHIPS = """relationship LineOrder(l: Line, o: Order):
    l.l_orderkey == o.o_orderkey

relationship OrderCustomer(o: Order, c: Customer):
    o.o_custkey == c.c_custkey

relationship CustomerNation(c: Customer, n: Nation):
    c.c_nationkey == n.n_nationkey

"""
SCHEMA = SHAPES + SOURCES + RELATIONSHIPS
MODELS = """model customer:
    nation = nation on CustomerNation(customer, nation)

model orders:
    customer = customer on OrderCustomer(orders, customer)
    lines = lineitem on LineOrder(lines, orders)
    order_month = date_trunc("month", o_orderdate)
    order_count = count()
    order_total = sum(o_totalprice)
    avg_order = order_total / order_count
    urgent_total = sum(o_totalprice if o_orderpriority == "1-URGENT" else 0)
    urgent_count = sum(1 for o in group if o.o_orderpriority == "1-URGENT")

model lineitem:
    order = orders on LineOrder(lineitem, order)
    line_quantity = sum(l_quantity)
    revenue = sum(l_extendedprice * (1 - l_discount))
"""
# A sum of a measure is 0 where no row gives it a value, so a `def` that takes no None takes it.
SUMS = """shape Work:
    id: Int
    hours: Int | None
    rate: Float | None
    took: Duration
    work_key = unique(id)

source work: Work = postgres.table("work")

def whole(x: Int) -> Int: return x

def real(x: Float) -> Float: return x

def span(x: Duration) -> Duration: return x

model work:
    next = work on next.id == work.hours
    later = work on later.hours == work.id
    total_hours = sum(hours)
    here = whole(total_hours) + whole(sum(id if rate > 1.0 else None))
    there = whole(next.total_hours) + whole(later.total_hours)
    everywhere = whole(total(total_hours))
    others = real(sum(rate))
    longest = span(sum(took))
    member = {}
"""
NONE = [
    "whole(max(hours))",
    "whole(next.id)",
    "real(avg(rate))",
    "whole(sum(hours) if count(hours) > 0 else None)",
]
MARK = "@"

# name: (models with MARK before the place of each refusal, its code, the same models accepted).
# A place is the start of the part at fault (SPEC 13.1).
REFUSED: dict[str, tuple[str, str, str]] = {
    "unknown relation": (
        "model @order:\n    n = count()\n",
        "PIE-S2901",
        "model orders:\n    n = count()\n",
    ),
    "a shape is no relation": (
        "model @Order:\n    n = count()\n",
        "PIE-S2901",
        "model orders:\n    n = count()\n",
    ),
    "two models of one relation": (
        "model @orders:\n    n = count()\n\nmodel @orders:\n    m = count()\n",
        "PIE-S2902",
        "model orders:\n    n = count()\n\nmodel customer:\n    m = count()\n",
    ),
    "a measure named as a field": (
        "model orders:\n    @o_totalprice = sum(o_custkey)\n",
        "PIE-S2903",
        "model orders:\n    o_total = sum(o_custkey)\n",
    ),
    "a path named as a field": (
        "model orders:\n    @o_custkey = customer on o_custkey == c_custkey\n",
        "PIE-S2903",
        "model orders:\n    buyer = customer on o_custkey == c_custkey\n",
    ),
    "two members of one name": (
        "model orders:\n    n = count()\n    @n = sum(o_custkey)\n",
        "PIE-S2001",
        "model orders:\n    n = count()\n    m = sum(o_custkey)\n",
    ),
    "a path to no relation": (
        "model orders:\n    p = @Customer on o_custkey == p.c_custkey\n",
        "PIE-S2904",
        "model orders:\n    p = customer on o_custkey == p.c_custkey\n",
    ),
    "a path named as its model": (
        "model orders:\n    @orders = customer on o_custkey == c_custkey\n",
        "PIE-S2904",
        "model orders:\n    buyer = customer on o_custkey == c_custkey\n",
    ),
    "a path named group": (
        "model orders:\n    @group = customer on o_custkey == c_custkey\n",
        "PIE-S2904",
        "model orders:\n    groups = customer on o_custkey == c_custkey\n",
    ),
    "a path without an equality of the rows": (
        "model orders:\n    p = customer on @p.c_custkey == 1\n",
        "PIE-S2904",
        "model orders:\n    p = customer on p.c_custkey == 1 and p.c_nationkey == orders.o_custkey\n",
    ),
    "an equality under or is not required": (
        "model orders:\n    p = customer on @p.c_custkey == o_custkey or p.c_nationkey == o_custkey\n",
        "PIE-S2904",
        "model orders:\n    p = customer on p.c_custkey == o_custkey and p.c_nationkey == o_custkey\n",
    ),
    "a path that equates two fields of its target": (
        "model orders:\n    p = customer on @p.c_custkey == p.c_nationkey\n    x = p.c_mktsegment\n",
        "PIE-S2904",
        "model orders:\n    p = customer on p.c_custkey == o_custkey and p.c_custkey == p.c_nationkey\n"
        "    x = p.c_mktsegment\n",
    ),
    "a path that equates two fields of its model": (
        "model orders:\n    p = customer on @o_custkey == orders.o_orderkey and p.c_custkey > o_custkey\n",
        "PIE-S2904",
        "model orders:\n    p = customer on o_custkey == orders.o_orderkey and p.c_custkey == o_custkey\n",
    ),
    "a path that reads another row": (
        'model orders:\n    p = customer on p.c_custkey == o_custkey and @nation.n_name == "A"\n',
        "PIE-S2904",
        'model orders:\n    p = customer on p.c_custkey == o_custkey and p.c_mktsegment == "A"\n',
    ),
    "a dimension over a path to many rows": (
        "model orders:\n    lines = lineitem on LineOrder(lines, orders)\n    q = @lines.l_quantity\n",
        "PIE-S2906",
        "model lineitem:\n    order = orders on LineOrder(lineitem, order)\n    q = order.o_orderdate\n",
    ),
    "an aggregate over a path to many rows": (
        "model orders:\n    lines = lineitem on LineOrder(lines, orders)\n    q = sum(@lines.l_quantity)\n",
        "PIE-S2906",
        "model orders:\n    lines = lineitem on LineOrder(lines, orders)\n    q = lines.quantity\n\n"
        "model lineitem:\n    quantity = sum(l_quantity)\n",
    ),
    "a field beside an aggregate": (
        "model orders:\n    t = sum(o_totalprice) + @o_custkey\n",
        "PIE-S2908",
        "model orders:\n    t = sum(o_totalprice + o_custkey)\n",
    ),
    "a measure inside an aggregate": (
        "model orders:\n    t = sum(o_totalprice)\n    x = max(@t)\n",
        "PIE-S2908",
        "model orders:\n    t = sum(o_totalprice)\n    x = max(o_totalprice)\n",
    ),
    # The parser already refuses it, where a window cannot stand.
    "a window": (
        "model orders:\n    r = sum(o_totalprice) @window(order by o_orderkey)\n",
        "PIE-P1000",
        "model orders:\n    r = sum(o_totalprice)\n",
    ),
    "a cycle": (
        "model orders:\n    a = @b + 1\n    b = a + 1\n",
        "PIE-S2908",
        "model orders:\n    a = b + 1\n    b = o_custkey + 1\n",
    ),
    "a cycle through two models": (
        "model orders:\n    lines = lineitem on LineOrder(lines, orders)\n    x = @lines.y\n\n"
        "model lineitem:\n    order = orders on LineOrder(lineitem, order)\n    y = order.x\n",
        "PIE-S2908",
        "model orders:\n    lines = lineitem on LineOrder(lines, orders)\n    x = lines.y\n\n"
        "model lineitem:\n    order = orders on LineOrder(lineitem, order)\n    y = count()\n",
    ),
    "by outside total": (
        "model orders:\n    x = coalesce(o_custkey, @by o_orderkey)\n",
        "PIE-S2908",
        "model orders:\n    x = coalesce(o_custkey, o_orderkey)\n",
    ),
    "total by a key": (
        "model orders:\n    t = sum(o_totalprice)\n    x = t / total(t, @by o_custkey)\n",
        "PIE-S2908",
        "model orders:\n    t = sum(o_totalprice)\n    x = t / total(t)\n",
    ),
    "total of two measures": (
        "model orders:\n    n = count()\n    x = @total(n, n)\n",
        "PIE-S2908",
        "model orders:\n    n = count()\n    x = total(n)\n",
    ),
    "a total inside an aggregate": (
        "model orders:\n    x = max(@total(count()))\n",
        "PIE-S2908",
        "model orders:\n    x = total(max(o_custkey))\n",
    ),
    "a total inside an unused total": (
        "model orders:\n    n = count()\n    x = total(n + @total(n))\n",
        "PIE-S2908",
        "model orders:\n    n = count()\n    x = total(n) + total(n)\n",
    ),
    "a total reached through another member": (
        "model orders:\n    n = count()\n    part = n + total(n)\n"
        "    twice = part * 2\n    x = total(@twice)\n",
        "PIE-S2908",
        "model orders:\n    n = count()\n    part = n + total(n)\n"
        "    twice = part * 2\n    x = twice + total(n)\n",
    ),
    "a path where a value stands": (
        "model orders:\n    p = customer on o_custkey == p.c_custkey\n    x = count_distinct(@p)\n",
        "PIE-S2908",
        "model orders:\n    p = customer on o_custkey == p.c_custkey\n    x = count_distinct(p.c_custkey)\n",
    ),
    "the rows of another relation": (
        "model orders:\n    x = @any(c.c_custkey == 1 for c in customer)\n    y = @o_custkey in customer\n",
        "PIE-S2908",
        "model orders:\n    x = any(o.o_custkey == 1 for o in group)\n    y = o_custkey in (1, 2)\n",
    ),
    "the rows of a path": (
        "model orders:\n    lines = lineitem on LineOrder(lines, orders)\n"
        "    x = @any(l.l_quantity > 1 for l in lines)\n"
        "    y = sum(l.l_quantity for l in @lines)\n"
        "    z = sum(l.l_quantity for l in @orders.lines)\n"
        "    w = @any(l.l_quantity > 1 for l in lineitem)\n"
        "    n = sum(1 for o in group if any(l.l_linenumber > 1 for l in @o.lines))\n",
        "PIE-S2908",
        "model orders:\n    lines = lineitem on LineOrder(lines, orders)\n    x = lines.any_big\n\n"
        "model lineitem:\n    any_big = any(l.l_quantity > 1 for l in group)\n",
    ),
    "a nested generator over a field of the group row": (
        "model orders:\n    n = sum(1 for o in group if any(@o.x > 1 for o in o.o_orderkey))\n",
        "PIE-S2334",
        "model orders:\n    n = sum(1 for o in group if o.o_orderkey > 1)\n",
    ),
    "a nested generator over a dimension of the model": (
        "model orders:\n    small = o_orderkey < 2\n"
        "    n = sum(1 for o in group if any(@l.x > 1 for l in orders.small))\n\n"
        "query q:\n    from orders\n    select n\n",
        "PIE-S2334",
        "model orders:\n    small = o_orderkey < 2\n    n = sum(1 for o in group if o.small)\n\n"
        "query q:\n    from orders\n    select n\n",
    ),
    # The query of the rows of an aggregate has the field by its name, which is no other's.
    "a constant as a field of a row beside a dimension or a path": (
        "CUT: Int = 100\n\nmodel lineitem:\n    order = orders on LineOrder(lineitem, order)\n"
        "    next = l_linenumber + 1\n"
        "    a = sum(1 for l in group if l.next > @l.CUT)\n"
        "    b = sum(1 for l in group if l.order.o_custkey > 1 and l.l_linenumber > @l.CUT)\n"
        "    c = sum(@lineitem.CUT + order.o_custkey)\n"
        "    d = any(@l.CUT > 1 and l.next > 1 for l in group)\n",
        "PIE-S2102",
        "CUT: Int = 100\n\nmodel lineitem:\n    order = orders on LineOrder(lineitem, order)\n"
        "    next = l_linenumber + 1\n"
        "    late = next > CUT\n"
        "    a = sum(1 for l in group if l.late)\n"
        "    b = sum(lineitem.l_linenumber + order.o_custkey) + CUT\n",
    ),
    "a path that tests another relation": (
        'model orders:\n    p = customer on o_custkey == p.c_custkey and @any(n.n_name == "A" for n in nation)\n',
        "PIE-S2904",
        'model orders:\n    p = customer on o_custkey == p.c_custkey and p.c_mktsegment == "A"\n',
    ),
    "the last of a dimension": (
        "model orders:\n    y = year(o_orderdate)\n    x = @last(y, order by o_orderkey)\n",
        "PIE-S2315",
        "model orders:\n    y = year(o_orderdate)\n    x = max(y)\n    z = last(o_custkey, order by o_orderkey)\n",
    ),
    # The member's own text is right: the read gives the wrong type.
    "a dimension of the wrong type": (
        "model orders:\n    a = o_custkey + 1\n    b = @upper(a)\n",
        "PIE-S2104",
        "model orders:\n    a = o_orderpriority\n    b = upper(a)\n",
    ),
    "an unknown field at the end of a path": (
        "model orders:\n    p = customer on o_custkey == p.c_custkey\n    x = p.c_custke\n".replace(
            "x = ", "x = @"
        ),
        "PIE-S2102",
        "model orders:\n    p = customer on o_custkey == p.c_custkey\n    x = p.c_custkey\n",
    ),
    "a misspelled field beside a path": (
        "model lineitem:\n    order = orders on LineOrder(lineitem, order)\n"
        "    a = sum(1 for l in group if l.order.o_custkey > 1 and @l.l_quantit > 3)\n"
        "    b = sum(order.o_custkey + @l_linenumbe)\n"
        '    c = string_agg(order.o_orderpriority, ",", order by @l_linenumbe)\n',
        "PIE-S2102",
        "model lineitem:\n    order = orders on LineOrder(lineitem, order)\n"
        "    a = sum(1 for l in group if l.order.o_custkey > 1 and l.l_quantity > 3)\n"
        "    b = sum(order.o_custkey + l_linenumber)\n"
        '    c = string_agg(order.o_orderpriority, ",", order by l_linenumber)\n',
    ),
    "a name of no row beside a path": (
        "model orders:\n    p = customer on OrderCustomer(orders, p)\n"
        "    x = sum(p.c_custkey if o_orderpriority == @Level.high else 0)\n",
        "PIE-S2102",
        "model orders:\n    p = customer on OrderCustomer(orders, p)\n"
        '    x = sum(p.c_custkey if o_orderpriority == "high" else 0)\n',
    ),
    "a misspelled member in a total": (
        "model orders:\n    order_total = sum(o_totalprice)\n    x = total(@order_totl)\n"
        "    y = total(@order_totl + 1)\n",
        "PIE-S2102",
        "model orders:\n    order_total = sum(o_totalprice)\n    x = total(order_total)\n"
        "    y = total(order_total + 1)\n",
    ),
    # The paths and members that lead to it, or that it names, tell nothing more.
    "a path to a relation whose models are refused": (
        "model @customer:\n    big = c_custkey > 3\n\nmodel @customer:\n    n = count()\n\n"
        "model orders:\n    p = customer on p.c_custkey == o_custkey\n    x = p.big\n    y = p.n\n",
        "PIE-S2902",
        "model customer:\n    big = c_custkey > 3\n    n = count()\n\n"
        "model orders:\n    p = customer on p.c_custkey == o_custkey\n    x = p.big\n    y = p.n\n",
    ),
    "a member of a field's name in a cycle": (
        "model orders:\n    @o_custkey = n + 1\n    n = o_custkey + 1\n",
        "PIE-S2903",
        "model orders:\n    m = n + 1\n    n = o_custkey + 1\n",
    ),
    "a member of more than 64 levels": (
        "model orders:\n    d0 = o_custkey\n"
        + "".join(f"    {'@' * (n == 64)}d{n} = d{n - 1} + 1\n" for n in range(1, 66)),
        "PIE-S2399",
        "model orders:\n    d0 = o_custkey\n"
        + "".join(f"    d{n} = d{n - 1} + 1\n" for n in range(1, 64)),
    ),
    "a path of more than 63 steps": (
        "model orders:\n    prev = orders on prev.o_orderkey == orders.o_custkey\n    @x = "
        + "prev." * 64
        + "o_custkey\n",
        "PIE-S2399",
        "model orders:\n    prev = orders on prev.o_orderkey == orders.o_custkey\n    x = "
        + "prev." * 63
        + "o_custkey\n",
    ),
    # What reads the hidden rows and sums of the member says nothing more.
    "an unknown field in a sum": (
        "model orders:\n    d = o_custkey\n    a = sum(d if @nosuch else d)\n    b = a + max(d)\n",
        "PIE-S2102",
        "model orders:\n    d = o_custkey\n    a = sum(d if o_custkey > 1 else d)\n    b = a + max(d)\n",
    ),
    "an unknown row in a sum": (
        "model orders:\n    d = o_custkey\n    a = max(d) + sum(@zz.q)\n"
        "    b = first(o_custkey, order by o_orderkey) + sum(@zz.q)\n"
        "    c = sum(o.d for o in group if o.d > 1) + sum(@zz.d)\n",
        "PIE-S2102",
        "model orders:\n    d = o_custkey\n    a = max(d) + sum(o_orderkey)\n"
        "    b = first(o_custkey, order by o_orderkey) + sum(d)\n"
        "    c = sum(o.d for o in group if o.d > 1) + sum(d)\n",
    ),
    "an unknown field of a path that another model goes through": (
        "model orders:\n    p = customer on o_custkey == p.c_custkey\n    x = @p.nosuch\n\n"
        "model lineitem:\n    order = orders on LineOrder(lineitem, order)\n    y = order.p.c_custkey\n",
        "PIE-S2102",
        "model orders:\n    p = customer on o_custkey == p.c_custkey\n    x = p.c_custkey\n\n"
        "model lineitem:\n    order = orders on LineOrder(lineitem, order)\n    y = order.p.c_custkey\n",
    ),
    "an aggregate that is all of a total": (
        "model orders:\n    x = total(@sum(o_orderpriority))\n    y = total(total(@sum(o_orderpriority)))\n",
        "PIE-S2314",
        "model orders:\n    x = total(sum(o_custkey))\n    y = total(sum(o_custkey) * 2)\n",
    ),
    "a nested total around a valid aggregate": (
        "model orders:\n    x = total(sum(o_custkey))\n    y = total(@total(sum(o_custkey)))\n",
        "PIE-S2908",
        "model orders:\n    x = total(sum(o_custkey))\n    y = total(sum(o_custkey)) + x\n",
    ),
    "a member that is too long when written out": (
        "model orders:\n    a = "
        + " + ".join(["o_custkey"] * 40)
        + "\n    b = "
        + " + ".join(["a"] * 12)
        + "\n    @c = "
        + " + ".join(["b"] * 2)
        + "\n",
        "PIE-S2399",
        "model orders:\n    a = "
        + " + ".join(["o_custkey"] * 40)
        + "\n    b = a + a\n    c = b + 1\n",
    ),
    "total of a field": (
        "model orders:\n    x = total(@o_totalprice)\n",
        "PIE-S2908",
        "model orders:\n    x = total(sum(o_totalprice))\n",
    ),
}


# A table that stores a JOIN has each order once for each of its lines.
STORED_JOIN = """table order_lines:
    from orders
    left join lineitem on LineOrder(lineitem, orders)
    select:
        o_orderkey
        o_custkey
        o_totalprice
        l_quantity

model order_lines:
    customer = customer on customer.c_custkey == o_custkey
    big = o_custkey > 3
    line_count = count()
    top = max(o_totalprice)
    quantity = sum(l_quantity)
    big_quantity = sum(l_quantity if big else 0)
    near = sum(l_quantity if customer.c_nationkey == 1 else 0)
    customer_keys = sum(customer.c_custkey)
    weighted = o_totalprice * customer.c_nationkey
    weighted_quantity = sum(l_quantity * customer.c_nationkey)
    quantity_or_key = sum(l_quantity if big else customer.c_nationkey)
"""
ADDS_TWICE = [
    "sum(o_totalprice)",
    "sum(o_totalprice if big else 0)",
    "sum(o_totalprice if customer.c_nationkey == 1 else 0)",
    "sum(o_totalprice) / count()",
    "sum(o_totalprice) + sum(customer.c_custkey)",
    # What a path gives beside a row makes no other row of it.
    "sum(o_totalprice * customer.c_nationkey)",
    "avg(customer.c_nationkey + o_totalprice)",
    "sum(Float(o_totalprice) * customer.c_nationkey)",
    "sum(o_totalprice if big else customer.c_nationkey)",
    "sum(weighted)",
]


def places(marked: str, before: int) -> tuple[str, list[tuple[int, int]]]:
    """The models without their marks, and the (line, column) of each mark, after ``before``
    lines."""

    found = []
    lines = marked.split("\n")
    for number, line in enumerate(lines, 1):
        while MARK in line:
            found.append((before + number, line.index(MARK) + 1))
            line = line.replace(MARK, "", 1)
        lines[number - 1] = line
    return "\n".join(lines), found

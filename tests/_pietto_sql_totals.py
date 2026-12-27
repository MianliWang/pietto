"""Queries that read `total(...)` of a measure (Q15, S08) over the world of `_pietto_sql_measures`:
each beside the query that an author would write for it, whose tables have the names `g` (its
groups) and `t0`, `t1` (its totals)."""

from __future__ import annotations

from _pietto_sql_measures import MODELS as _MODELS

# A share is a measure too: `total(m)` may stand in a model, `total(m, by k)` may not.
MODELS = _MODELS.replace(
    "    avg_order = order_total / order_count\n",
    "    avg_order = order_total / order_count\n"
    "    order_share = order_total / total(order_total)\n",
)
assert MODELS != _MODELS
_NATION = """    left join customer on OrderCustomer(orders, customer)
    left join nation on CustomerNation(customer, nation)
"""
_AIR = (
    '    where any(LineOrder(l, orders) and l.l_shipmode == "AIR" for l in lineitem)\n'
)
_SHARES = f"""table g:
    from orders
{_NATION}    group by nation.n_name
    select:
        n_name = nation.n_name
        order_total = sum(orders.o_totalprice)

table t0:
    from orders
    select:
        order_total_2 = sum(orders.o_totalprice)

query q:
    from g
    cross join t0
    select:
        n_name
        order_total
        share = order_total / order_total_2
    order by n_name
"""
PAIRS: dict[str, tuple[str, str]] = {
    # The example of the specification: one row for all orders, whose nation adds nothing.
    "shares": (
        """    from orders
    group by customer.nation.n_name
    select:
        customer.nation.n_name
        order_total
        share = order_total / total(order_total)
    order by n_name
""",
        _SHARES,
    ),
    "share_of_the_model": (
        """    from orders
    group by customer.nation.n_name
    select:
        customer.nation.n_name
        order_total
        share = order_share
    order by n_name
""",
        # In a model a share of nothing is None.
        _SHARES.replace(
            "order_total_2 = sum(orders.o_totalprice)",
            "order_total_2 = nullif(sum(orders.o_totalprice), 0)",
        ).replace("order_total_2", "nullif_order_total"),
    ),
    # Orders without a nation are a group, whose key is None: its total is there too.
    "by_a_key_with_none": (
        """    from orders
    let month = order_month
    group by customer.nation.n_name, month
    select:
        customer.nation.n_name
        month
        order_count
        nation_total = total(order_total, by customer.nation.n_name)
        month_orders = total(order_count, by month)
    order by n_name, month
    limit 4
""",
        f"""table g:
    from orders
{_NATION}    let v_month = date_trunc("month", orders.o_orderdate)
    group by nation.n_name, v_month
    select:
        n_name = nation.n_name
        month = v_month
        order_count = count()

table t0:
    from orders
{_NATION}    group by nation.n_name
    select:
        order_total = sum(orders.o_totalprice)
        n_name_2 = nation.n_name

table t1:
    from orders
    let v_month = date_trunc("month", orders.o_orderdate)
    group by v_month
    select:
        order_count_2 = count()
        month_2 = v_month

query q:
    from g
    inner join t0 on same_value(g.n_name, t0.n_name_2)
    inner join t1 on same_value(g.month, t1.month_2)
    select:
        n_name
        month
        order_count
        nation_total = order_total
        month_orders = order_count_2
    order by n_name, month
    limit 4
""",
    ),
    "a_key_that_is_never_none": (
        """    from orders
    group by o_orderpriority, o_custkey
    select:
        o_orderpriority
        o_custkey
        order_total
        priority_total = total(order_total, by o_orderpriority)
    order by o_orderpriority, o_custkey
""",
        """table g:
    from orders
    group by orders.o_orderpriority, orders.o_custkey
    select:
        o_orderpriority = orders.o_orderpriority
        o_custkey = orders.o_custkey
        order_total = sum(orders.o_totalprice)

table t0:
    from orders
    group by orders.o_orderpriority
    select:
        order_total_2 = sum(orders.o_totalprice)
        o_orderpriority_2 = orders.o_orderpriority

query q:
    from g
    inner join t0 on g.o_orderpriority == t0.o_orderpriority_2
    select:
        o_orderpriority
        o_custkey
        order_total
        priority_total = order_total_2
    order by o_orderpriority, o_custkey
""",
    ),
    # `having`, a window and `qualify` come after the totals, which none of them changes.
    "filtered_and_ranked": (
        """    from orders
    group by o_custkey
    select:
        o_custkey
        order_total
        part = order_total / total(order_total)
        place = rank() window(order by order_total desc)
    having order_total * 10 >= total(order_total)
    qualify rank() window(order by order_total desc) <= 2
    order by o_custkey
""",
        """table g:
    from orders
    group by orders.o_custkey
    select:
        o_custkey = orders.o_custkey
        order_total = sum(orders.o_totalprice)

table t0:
    from orders
    select:
        order_total_2 = sum(orders.o_totalprice)

query q:
    from g
    cross join t0
    where order_total * 10 >= order_total_2
    select:
        o_custkey
        order_total
        part = order_total / order_total_2
        place = rank() window(order by order_total desc)
    qualify rank() window(order by order_total desc) <= 2
    order by o_custkey
""",
    ),
    # The rows that `where` keeps are those of both.
    "some_rows": (
        """    from orders
    where any(l.l_shipmode == "AIR" for l in lines)
    group by o_custkey
    select:
        o_custkey
        order_count
        all_orders = total(order_count)
    order by o_custkey
""",
        f"""table g:
    from orders
{_AIR}    group by orders.o_custkey
    select:
        o_custkey = orders.o_custkey
        order_count = count()

table t0:
    from orders
{_AIR}    select:
        order_count_2 = count()

query q:
    from g
    cross join t0
    select:
        o_custkey
        order_count
        all_orders = order_count_2
    order by o_custkey
""",
    ),
    # A value of one relation is computed there: `round` stays beside the quotient.
    "an_expression_of_totals": (
        """    from orders
    group by o_custkey
    select:
        o_custkey
        mean = round(avg_order, 1)
        all_mean = round(total(avg_order), 1)
    order by o_custkey
""",
        """table g:
    from orders
    group by orders.o_custkey
    select:
        o_custkey = orders.o_custkey
        mean = round(sum(orders.o_totalprice) / nullif(count(), 0), 1)

table t0:
    from orders
    select:
        round_avg_order = round(
            sum(orders.o_totalprice) / nullif(count(), 0), 1
        )

query q:
    from g
    cross join t0
    select:
        o_custkey
        mean
        all_mean = round_avg_order
    order by o_custkey
""",
    ),
    "one_row": (
        """    from orders
    select:
        order_count
        all_orders = total(order_count)
""",
        """table g:
    from orders
    select:
        order_count = count()

table t0:
    from orders
    select:
        order_count_2 = count()

query q:
    from g
    cross join t0
    select:
        order_count
        all_orders = order_count_2
""",
    ),
    "groups_beside_a_total": (
        """    from orders
    group by o_custkey
    select:
        o_custkey
        all_orders = total(order_count)
    order by o_custkey
""",
        """table g:
    from orders
    group by o_custkey
    select:
        o_custkey
        count = count()

table t0:
    from orders
    select:
        order_count = count()

query q:
    from g
    cross join t0
    select:
        o_custkey
        all_orders = order_count
    order by o_custkey
""",
    ),
}
# Queries whose groups or totals need several SELECTs for their measures: no twin, but rows.
MERGED: dict[str, str] = {
    # An order with lines of two modes counts in two groups and once in the total.
    "overlapping_groups": """    from orders
    group by lines.l_shipmode
    select:
        lines.l_shipmode
        order_total
        all_orders = total(order_total)
        part = lines.line_quantity / total(lines.line_quantity)
    order by l_shipmode
""",
    "totals_by_a_path_to_many_rows": """    from orders
    group by lines.l_shipmode, o_orderpriority
    select:
        lines.l_shipmode
        o_orderpriority
        lines.line_quantity
        of_the_mode = total(order_total, by lines.l_shipmode)
        of_the_priority = total(lines.line_quantity, by o_orderpriority)
    order by l_shipmode, o_orderpriority
""",
}

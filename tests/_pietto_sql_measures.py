"""The TPC-H world of the measure tests (Q15): its models, its sources for each target and mode,
its contracts, a few rows with every case that a JOIN can repeat or miss, and each model query
beside the query with JOINs that an author would write for it."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

FIELDS: dict[str, tuple[tuple[str, str], ...]] = {
    "nation": (("n_nationkey", "Int"), ("n_name", "Text")),
    "customer": (
        ("c_custkey", "Int"),
        ("c_nationkey", "Int"),
        ("c_mktsegment", "Text"),
    ),
    "orders": (
        ("o_orderkey", "Int"),
        ("o_custkey", "Int"),
        ("o_totalprice", "Decimal"),
        ("o_orderdate", "Date"),
        ("o_orderpriority", "Text"),
    ),
    "lineitem": (
        ("l_orderkey", "Int"),
        ("l_linenumber", "Int"),
        ("l_quantity", "Decimal"),
        ("l_extendedprice", "Decimal"),
        ("l_discount", "Decimal"),
        ("l_shipmode", "Text"),
    ),
}
KEYS = {
    "nation": ("Nation", "nation_key = unique(n_nationkey)"),
    "customer": ("Customer", "customer_key = unique(c_custkey)"),
    "orders": ("Order", "order_key = unique(o_orderkey)"),
    "lineitem": ("Line", "line_key = unique(l_orderkey, l_linenumber)"),
}
SHAPES = "".join(
    f"shape {KEYS[name][0]}:\n"
    + "".join(
        f"    {field}: {'Decimal(15, 2)' if kind == 'Decimal' else kind}\n"
        for field, kind in fields
    )
    + f"    {KEYS[name][1]}\n\n"
    for name, fields in FIELDS.items()
)
RELATIONSHIPS = """relationship LineOrder(l: Line, o: Order):
    l.l_orderkey == o.o_orderkey

relationship OrderCustomer(o: Order, c: Customer):
    o.o_custkey == c.c_custkey

relationship CustomerNation(c: Customer, n: Nation):
    c.c_nationkey == n.n_nationkey

"""
MODELS = """model customer:
    nation = nation on CustomerNation(customer, nation)

model orders:
    customer = customer on OrderCustomer(orders, customer)
    lines = lineitem on LineOrder(lines, orders)
    order_month = date_trunc("month", o_orderdate)
    order_count = count()
    order_total = sum(o_totalprice)
    avg_order = order_total / order_count
    latest_month = max(order_month)
    urgent_total = sum(o_totalprice if o_orderpriority == "1-URGENT" else 0)

model lineitem:
    order = orders on LineOrder(lineitem, order)
    line_count = count()
    line_quantity = sum(l_quantity)
    revenue = sum(l_extendedprice * (1 - l_discount))

"""
_LOCATORS = {
    "postgres": 'postgres.table("{}")',
    "mysql": 'mysql.table("{}")',
    "duckdb": 'duckdb.arrow("{}")',
    "sqlite": 'sqlite.table("{}")',
}
TARGETS = tuple(_LOCATORS)
# A nation without customers' orders (3), a customer without a nation (30), an order without a
# customer (9), one without lines (6), a line without an order (99).
ROWS: dict[str, list[tuple[Any, ...]]] = {
    "nation": [(1, "ALGERIA"), (2, "BRAZIL"), (3, "CANADA"), (4, "FRANCE")],
    "customer": [
        (10, 1, "AUTO"),
        (20, 2, "BUILD"),
        (30, 9, "AUTO"),
        (40, 4, "BUILD"),
    ],
    "orders": [
        (1, 10, "100.00", "1995-01-05", "1-URGENT"),
        (2, 10, "50.00", "1995-02-06", "5-LOW"),
        (3, 20, "70.00", "1995-02-07", "1-URGENT"),
        (4, 30, "10.00", "1996-03-08", "5-LOW"),
        (5, 40, "30.00", "1995-01-31", "5-LOW"),
        (6, 40, "20.00", "1995-02-01", "1-URGENT"),
        (9, 77, "5.00", "1995-04-01", "5-LOW"),
    ],
    "lineitem": [
        (1, 1, "1.00", "10.00", "0.10", "AIR"),
        (1, 2, "2.00", "20.00", "0.00", "RAIL"),
        (2, 1, "3.00", "30.00", "0.05", "RAIL"),
        (3, 1, "5.00", "50.00", "0.00", "AIR"),
        (5, 1, "7.00", "70.00", "0.10", "AIR"),
        (5, 2, "4.00", "40.00", "0.25", "SHIP"),
        (99, 1, "8.00", "80.00", "0.00", "AIR"),
    ],
}
# Each query over the models, and the same query with the JOINs written out, whose inputs have the
# names that the compiler gives them: the two have one SQL, byte for byte, on each target and in
# both modes.
_TO_NATION = """    left join customer on OrderCustomer(orders, customer)
    left join nation on CustomerNation(customer, nation)
"""
PAIRS: dict[str, tuple[str, str]] = {
    "m09": (
        """    from lineitem
    let month = date_trunc("month", order.o_orderdate)
    let segment = order.customer.c_mktsegment
    where:
        order.customer.nation.n_name == "FRANCE"
        year(order.o_orderdate) == 1995
    group by month, segment
    select:
        month
        segment
        revenue
    order by month, segment
""",
        """    from lineitem
    let order = orders
    left join order on LineOrder(lineitem, order)
    left join customer on OrderCustomer(order, customer)
    left join nation on CustomerNation(customer, nation)
    let v_month = date_trunc("month", order.o_orderdate)
    let v_segment = customer.c_mktsegment
    where:
        nation.n_name == "FRANCE"
        year(order.o_orderdate) == 1995
    group by v_month, v_segment
    select:
        month = v_month
        segment = v_segment
        revenue = sum(lineitem.l_extendedprice * (1 - lineitem.l_discount))
    order by month, segment
""",
    ),
    # The orders part of M03: the `let` has the name of a field that the path brings in.
    "m03_orders": (
        """    from orders
    let n_name = customer.nation.n_name
    group by n_name
    select:
        n_name
        orders = order_count
        order_total
    order by n_name
""",
        f"""    from orders
{_TO_NATION}    let v_name = nation.n_name
    group by v_name
    select:
        n_name = v_name
        orders = count()
        order_total = sum(orders.o_totalprice)
    order by n_name
""",
    ),
    # A `let` hides a path of its name as a value, and not before a dot or after `in`.
    "let_of_a_path": (
        """    from orders
    let customer = customer.c_mktsegment
    let lines = customer.nation.n_name
    where any(l.l_shipmode != "SHIP" for l in lines)
    group by customer, customer.c_nationkey, lines
    select:
        customer
        customer.c_nationkey
        lines
        order_total
    order by customer, c_nationkey, lines
""",
        """    from orders
    let customer_2 = customer
    left join customer_2 on OrderCustomer(orders, customer_2)
    left join nation on CustomerNation(customer_2, nation)
    let v_customer = customer_2.c_mktsegment
    let v_lines = nation.n_name
    where any(l.l_orderkey == orders.o_orderkey and l.l_shipmode != "SHIP" for l in lineitem)
    group by v_customer, customer_2.c_nationkey, v_lines
    select:
        customer = v_customer
        c_nationkey = customer_2.c_nationkey
        lines = v_lines
        order_total = sum(orders.o_totalprice)
    order by customer, c_nationkey, lines
""",
    ),
    "computed_measures": (
        """    from orders
    group by customer.nation.n_name
    select:
        customer.nation.n_name
        avg_order
        urgent_total
    order by n_name
""",
        f"""    from orders
{_TO_NATION}    group by nation.n_name
    select:
        n_name = nation.n_name
        avg_order = sum(orders.o_totalprice) / nullif(count(), 0)
        urgent_total = sum(orders.o_totalprice if orders.o_orderpriority == "1-URGENT" else 0)
    order by n_name
""",
    ),
    "dimension_key": (
        """    from orders
    group by order_month
    select:
        order_month
        order_count
    order by order_month
""",
        """    from orders
    let v_month = date_trunc("month", orders.o_orderdate)
    group by v_month
    select:
        order_month = v_month
        order_count = count()
    order by order_month
""",
    ),
    "existence": (
        """    from orders
    where any(l.l_shipmode == "AIR" for l in lines)
    group by customer.c_mktsegment
    select:
        customer.c_mktsegment
        order_count
    order by c_mktsegment
""",
        """    from orders
    left join customer on OrderCustomer(orders, customer)
    where any(LineOrder(l, orders) and l.l_shipmode == "AIR" for l in lineitem)
    group by customer.c_mktsegment
    select:
        c_mktsegment = customer.c_mktsegment
        order_count = count()
    order by c_mktsegment
""",
    ),
    "explicit_join": (
        """    from orders
    let l = lineitem
    left join l on LineOrder(l, orders)
    group by o_custkey
    select:
        o_custkey
        l.line_count
        l.line_quantity
    order by o_custkey
""",
        """    from orders
    let l = lineitem
    left join l on LineOrder(l, orders)
    group by orders.o_custkey
    select:
        o_custkey = orders.o_custkey
        line_count = count(l.l_orderkey)
        line_quantity = sum(l.l_quantity)
    order by o_custkey
""",
    ),
    "many_side_key": (
        """    from orders
    let mode = lines.l_shipmode
    group by mode
    select:
        mode
        quantity = sum(lines.l_quantity)
    order by mode
""",
        """    from orders
    let lines = lineitem
    left join lines on LineOrder(lines, orders)
    let v_mode = lines.l_shipmode
    group by v_mode
    select:
        mode = v_mode
        quantity = sum(lines.l_quantity)
    order by mode
""",
    ),
    "having": (
        """    from orders
    group by o_custkey
    select:
        o_custkey
        order_total
    having order_total > 60
    order by o_custkey
""",
        """    from orders
    group by orders.o_custkey
    select:
        o_custkey = orders.o_custkey
        order_total = sum(orders.o_totalprice)
    having order_total > 60
    order by o_custkey
""",
    ),
    "ranked": (
        """    from orders
    group by customer.c_mktsegment
    select:
        customer.c_mktsegment
        order_total
        place = rank() window(order by order_total desc)
    order by c_mktsegment
""",
        """    from orders
    left join customer on OrderCustomer(orders, customer)
    group by customer.c_mktsegment
    select:
        c_mktsegment = customer.c_mktsegment
        order_total = sum(orders.o_totalprice)
        place = rank() window(order by order_total desc)
    order by c_mktsegment
""",
    ),
    "one_row": (
        """    from orders
    select:
        order_count
        order_total
""",
        """    from orders
    select:
        order_count = count()
        order_total = sum(orders.o_totalprice)
""",
    ),
    # A computed value has a `let`, from which `min` and `max` take it.
    "extreme": (
        """    from customer
    let o = orders
    left join o on OrderCustomer(o, customer)
    group by c_mktsegment
    select:
        c_mktsegment
        o.latest_month
    order by c_mktsegment
""",
        """    from customer
    let o = orders
    left join o on OrderCustomer(o, customer)
    let v_month = date_trunc("month", o.o_orderdate)
    group by customer.c_mktsegment
    select:
        c_mktsegment = customer.c_mktsegment
        latest_month = max(v_month)
    order by c_mktsegment
""",
    ),
    # A window takes a computed key from a `let`.
    "window_key": (
        """    from orders
    select:
        o_orderkey
        last = max(o_orderkey) window(partition by order_month)
        place = rank() window(order by order_month)
    order by o_orderkey
""",
        """    from orders
    let v_month = date_trunc("month", orders.o_orderdate)
    select:
        o_orderkey = orders.o_orderkey
        last = max(orders.o_orderkey) window(partition by v_month)
        place = rank() window(order by v_month)
    order by o_orderkey
""",
    ),
    "rows": (
        """    from orders
    where o_totalprice >= 20
    select:
        o_orderkey
        order_month
        customer.nation.n_name
    order by o_orderkey
""",
        f"""    from orders
{_TO_NATION}    where orders.o_totalprice >= 20
    select:
        o_orderkey = orders.o_orderkey
        order_month = date_trunc("month", orders.o_orderdate)
        n_name = nation.n_name
    order by o_orderkey
""",
    ),
}


def sources(target: str) -> str:
    return "".join(
        f"source {name}: {KEYS[name][0]} = {_LOCATORS[target].format(name)}\n"
        for name in FIELDS
    )


def schema(target: str) -> str:
    return SHAPES + sources(target) + "\n" + RELATIONSHIPS


def _representation(target: str, kind: str) -> dict[str, Any]:
    digits = {"kind": "decimal", "precision": 15, "scale": 2}
    storage: dict[str, dict[str, dict[str, Any]]] = {
        "postgres": {
            "Int": {"kind": "pg_int8"},
            "Text": {"kind": "pg_text"},
            "Date": {"kind": "pg_date"},
            "Decimal": digits | {"kind": "pg_numeric"},
            "UUID": {"kind": "pg_uuid"},
            "Bytes": {"kind": "pg_bytea"},
        },
        "mysql": {
            "Int": {"kind": "my_bigint"},
            "Text": {"kind": "my_varchar", "length": 64},
            "Date": {"kind": "my_date"},
            "Decimal": digits | {"kind": "my_decimal"},
            "UUID": {"kind": "my_uuid_bytes"},
            "Bytes": {"kind": "my_varbinary", "length": 16},
        },
        "duckdb": {
            "Int": {"kind": "arrow_int64"},
            "Text": {"kind": "arrow_string"},
            "Date": {"kind": "arrow_date32"},
            "Decimal": digits | {"kind": "arrow_decimal128"},
            "UUID": {"kind": "arrow_uuid_fixed_size_binary_16"},
            "Bytes": {"kind": "arrow_binary"},
        },
        "sqlite": {
            "Int": {"kind": "sqlite_integer"},
            "Text": {"kind": "sqlite_text"},
            "Date": {"kind": "sqlite_date_text"},
            "Decimal": {"kind": "sqlite_decimal_integer"},
            "UUID": {"kind": "sqlite_uuid_blob"},
            "Bytes": {"kind": "sqlite_blob"},
        },
    }
    encoding, collation = {
        "postgres": ("UTF8", "C"),
        "mysql": ("utf8mb4", "utf8mb4_0900_bin"),
        "duckdb": ("UTF8", "C"),
        "sqlite": ("UTF-8", "BINARY"),
    }[target]
    domain: dict[str, dict[str, Any]] = {
        "Int": {"kind": "int_range", "min": str(-(2**63)), "max": str(2**63 - 1)},
        "Text": {
            "kind": "text",
            "max_characters": 64,
            "encoding": encoding,
            "collation": collation,
            "padding": "NO PAD",
        },
        "Date": {"kind": "date"},
        "Decimal": digits,
        "UUID": {"kind": "uuid", "encoding": "standard_bytes"},
        "Bytes": {"kind": "bytes"},
    }
    return {
        "storage": storage[target][kind],
        "nullable": False,
        "domain": domain[kind],
    }


def contract(target: str, module: str = "main.pietto") -> dict[str, Any]:
    release, environment, namespace, scan = {
        "postgres": (
            "18.7",
            (("client_encoding", "UTF8"), ("identifier_case", "quoted_exact")),
            "public",
            "relation_rows",
        ),
        "mysql": (
            "8.4.13",
            (
                ("client_encoding", "utf8mb4"),
                ("identifier_case", "lower_case_table_names=0"),
            ),
            "q",
            "relation_rows",
        ),
        "duckdb": (
            "2.0.1",
            (("client_encoding", "UTF8"),),
            "arrow",
            "arrow_registration",
        ),
        "sqlite": (
            "3.53.2",
            (("client_encoding", "UTF-8"),),
            "main",
            "relation_rows",
        ),
    }[target]
    protocol = {
        "postgres": "postgres_extended",
        "mysql": "mysql_prepared",
        "duckdb": "duckdb_prepared",
        "sqlite": "sqlite_prepared",
    }[target]
    settings = sorted(
        (
            *environment,
            ("operator_environment", "builtin_only"),
            ("parameter_protocol", protocol),
        )
    )
    return {
        "format": "pietto.emission-contract.v1",
        "target": {"family": target, "release": release},
        "sources": [
            {
                "selector": {"module": module, "kind": "source", "name": name},
                "relation": {"namespace": namespace, "name": name},
                "scan": scan,
                "fields": [
                    {
                        "ordinal": i,
                        "name": field,
                        "column": field,
                        "representation": _representation(target, kind),
                    }
                    for i, (field, kind) in enumerate(fields)
                ],
                "premises": [
                    {"key": key, "scope": "source", "value": True}
                    for key in ("row_domain_matches", "read_only_object")
                ],
            }
            for name, fields in FIELDS.items()
        ],
        "environment": [
            {"key": key, "scope": "statement", "value": value}
            for key, value in settings
        ],
    }


def cube_report_sql(yaml: str) -> str:
    """Read one report's single-quoted SQL scalar, excluding its dimension SQL."""
    [line] = [s for s in yaml.splitlines() if s.startswith("    sql: ")]
    assert line.startswith("    sql: '") and line.endswith("'")
    return line.removeprefix("    sql: '")[:-1].replace("''", "'")


def write_project(
    root: Path, target: str, files: dict[str, str], module: str = "main.pietto"
) -> Path:
    """A project of `files` and its `contract.json`, whose sources `module` declares."""

    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    for name, text in files.items():
        (root / name).write_text(text, encoding="utf-8")
    (root / "contract.json").write_text(
        json.dumps(contract(target, module)), encoding="utf-8"
    )
    return root


ORDER_KEYS = ("o_orderkey", "l_orderkey")


def fields(name: str, key: str = "Int") -> tuple[tuple[str, str], ...]:
    """The fields of a source where the orders have a key of the type `key`."""

    return tuple((f, key if f in ORDER_KEYS else kind) for f, kind in FIELDS[name])


def rows(key: str = "Int") -> dict[str, list[tuple[Any, ...]]]:
    """The shared rows, with 16 bytes for each key of an order that is no `Int`."""

    def value(field: str, given: Any) -> Any:
        return given.to_bytes(16) if key != "Int" and field in ORDER_KEYS else given

    return {
        name: [
            tuple(value(f, v) for (f, _), v in zip(FIELDS[name], row, strict=True))
            for row in given
        ]
        for name, given in ROWS.items()
    }


# A row that a query may miss, and of which nothing but its key says whether it is there.
KEY_ALONE = """table dear:
    from orders
    where o_totalprice > 40
    select:
        o_orderkey

table placed:
    from orders
    select:
        o_orderkey
        o_orderpriority

model dear:
    amount = count()
    known = any(x.o_orderkey is not None for x in group)
    every = all(x.o_orderkey is not None for x in group)

model placed:
    dear = dear on dear.o_orderkey == placed.o_orderkey

query q:
    from placed
    group by o_orderpriority
    select:
        o_orderpriority
        dear.amount
        dear.known
        dear.every
    order by o_orderpriority
"""
KEY_ALONE_ROWS = [("1-URGENT", 2, True, True), ("5-LOW", 1, True, True)]


def write_keyed(root: Path, target: str, key: str, text: str) -> None:
    """A project whose orders have no other key than one of the type `key`."""

    text = schema(target) + text
    given = contract(target)
    for name in ORDER_KEYS:
        text = text.replace(f"    {name}: Int\n", f"    {name}: {key}\n")
    for source in given["sources"]:
        for field in source["fields"]:
            if field["name"] in ORDER_KEYS:
                field["representation"] = _representation(target, key)
    write_project(root, target, {"main.pietto": text})
    (root / "contract.json").write_text(json.dumps(given), encoding="utf-8")

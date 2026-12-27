"""Projects whose queries sum exact Decimal values, for the three project
targets: one text of shapes and queries, a contract for each target, and what
the one sum rule says of each query (test_sql_decimal_aggregate_sql.py)."""

from __future__ import annotations

import json
import pathlib

SHAPES = """shape Order:
    o_id: Int
    cust_id: Int
    amount: Decimal(12, 2)
    price: Decimal(12, 2)
    wide: Decimal(38, 2)
    qty: Int
    order_key = unique(o_id)
shape Customer:
    c_id: Int
    region: Text
    credit: Decimal(12, 2)
    customer_key = unique(c_id)
shape Line:
    l_quantity: Decimal(15, 2)
    l_extendedprice: Decimal(15, 2)
    l_discount: Decimal(15, 2)
    l_tax: Decimal(15, 2)
    l_returnflag: Text
    l_linestatus: Text
    l_shipdate: Date
"""
COLS = {
    "orders": (
        "Order",
        [
            ("o_id", "Int"),
            ("cust_id", "Int"),
            ("amount", (12, 2)),
            ("price", (12, 2)),
            ("wide", (38, 2)),
            ("qty", "Int"),
        ],
    ),
    "customers": (
        "Customer",
        [("c_id", "Int"), ("region", "Text"), ("credit", (12, 2))],
    ),
    "lineitem": (
        "Line",
        [(n, (15, 2)) for n in ("l_quantity", "l_extendedprice", "l_discount", "l_tax")]
        + [("l_returnflag", "Text"), ("l_linestatus", "Text"), ("l_shipdate", "Date")],
    ),
}
F = {
    "postgres": dict(
        rel="18.7",
        enc="UTF8",
        coll="C",
        proto="postgres_extended",
        case="quoted_exact",
        ns="public",
        Int="pg_int8",
        Text="pg_text",
        Date="pg_date",
        Dec="pg_numeric",
        conn='postgres.table("{t}")',
        scan="relation_rows",
    ),
    "mysql": dict(
        rel="8.4.13",
        enc="utf8mb4",
        coll="utf8mb4_0900_bin",
        proto="mysql_prepared",
        case="lower_case_table_names=0",
        ns="q",
        Int="my_bigint",
        Text="my_varchar",
        Date="my_date",
        Dec="my_decimal",
        conn='mysql.table("q.{t}")',
        scan="relation_rows",
    ),
    "duckdb": dict(
        rel="2.0.1",
        enc="UTF8",
        coll="C",
        proto="duckdb_prepared",
        case=None,
        ns="arrow",
        Int="arrow_int64",
        Text="arrow_string",
        Date="arrow_date32",
        Dec="arrow_decimal128",
        conn='duckdb.arrow("{t}")',
        scan="arrow_registration",
    ),
}
M = str(2**63 - 1)


def rep(fam, typ):
    f = F[fam]
    if typ == "Int":
        s, d = {"kind": f["Int"]}, {"kind": "int_range", "min": str(-(2**63)), "max": M}
    elif typ == "Text":
        s = {"kind": f["Text"]} | ({"length": 64} if fam == "mysql" else {})
        d = {
            "kind": "text",
            "max_characters": 64,
            "encoding": f["enc"],
            "collation": f["coll"],
            "padding": "NO PAD",
        }
    elif typ == "Date":
        s, d = {"kind": f["Date"]}, {"kind": "date"}
    else:
        pair = {"precision": typ[0], "scale": typ[1]}
        s, d = {"kind": f["Dec"]} | pair, {"kind": "decimal"} | pair
    return {"storage": s, "nullable": False, "domain": d}


def contract(fam, sources=COLS):
    f = F[fam]
    sources = [
        {
            "selector": {"module": "main.pietto", "kind": "source", "name": t},
            "relation": {"namespace": f["ns"], "name": t},
            "scan": f["scan"],
            "fields": [
                {"ordinal": i, "name": n, "column": n, "representation": rep(fam, ty)}
                for i, (n, ty) in enumerate(cols)
            ],
            "premises": [
                {"key": k, "scope": "source", "value": True}
                for k in ("row_domain_matches", "read_only_object")
            ],
        }
        for t, (_, cols) in sources.items()
    ]
    env = (
        [("client_encoding", f["enc"]), ("operator_environment", "builtin_only")]
        + ([("identifier_case", f["case"])] if f["case"] else [])
        + [("parameter_protocol", f["proto"])]
    )
    return {
        "format": "pietto.emission-contract.v1",
        "target": {"family": fam, "release": f["rel"]},
        "sources": sources,
        "environment": [{"key": k, "scope": "statement", "value": v} for k, v in env],
    }


def write(root, fam, body, edit=None):
    root = pathlib.Path(root)
    root.mkdir(parents=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    head = SHAPES + "".join(
        f"source {t}: {shape} = {F[fam]['conn'].format(t=t)}\n"
        for t, (shape, _) in COLS.items()
    )
    (root / "main.pietto").write_text(head + body)
    doc = contract(fam)
    if edit:
        edit(doc)
    (root / "contract.json").write_text(json.dumps(doc))
    return root


JOIN = "    from orders\n    let c = customers\n    inner join c on orders.cust_id == c.c_id\n"
W = " window(partition by cust_id order by o_id"
# name: (query, output, the (precision, scale) of its sum, whether the sum is
# checked at 38 digits)
PROGRAMS = {
    "global": (
        "query q:\n    from orders\n    select total = sum(amount)\n",
        "total",
        (31, 2),
        False,
    ),
    "grouped": (
        "query q:\n    from orders\n    group by cust_id\n    select:\n        cust_id\n        total = sum(amount)\n",
        "total",
        (31, 2),
        False,
    ),
    "filtered": (
        "query q:\n    from orders\n    where qty > 0\n    select total = sum(amount)\n",
        "total",
        (31, 2),
        False,
    ),
    "having": (
        "query q:\n    from orders\n    group by cust_id\n    select:\n        cust_id\n        total = sum(amount)\n        n = count()\n    having n > 1\n",
        "total",
        (31, 2),
        False,
    ),
    "ordered": (
        "query q:\n    from orders\n    group by cust_id\n    select:\n        cust_id\n        total = sum(amount)\n    order by:\n        total desc\n        cust_id\n",
        "total",
        (31, 2),
        False,
    ),
    "beside": (
        "query q:\n    from orders\n    select:\n        total = sum(amount)\n        w = sum(wide)\n        n = count()\n        hi = max(amount)\n",
        "total",
        (31, 2),
        False,
    ),
    "wide": (
        "query q:\n    from orders\n    select total = sum(wide)\n",
        "total",
        (38, 2),
        True,
    ),
    "wide_grouped": (
        "query q:\n    from orders\n    group by cust_id\n    select:\n        cust_id\n        total = sum(wide)\n",
        "total",
        (38, 2),
        True,
    ),
    "sum_of_two": (
        "query q:\n    from orders\n    select total = sum(amount + amount)\n",
        "total",
        (32, 2),
        False,
    ),
    "product": (
        "query q:\n    from orders\n    select total = sum(amount * price)\n",
        "total",
        (38, 4),
        True,
    ),
    "int_product": (
        "query q:\n    from orders\n    select total = sum(amount * qty)\n",
        "total",
        (38, 2),
        True,
    ),
    "let_value": (
        "query q:\n    from orders\n    let net = amount + amount\n    select total = sum(net)\n",
        "total",
        (32, 2),
        False,
    ),
    "staged": (
        "table base:\n    from orders\n    select:\n        cust_id\n        net = amount + amount\nquery q:\n    from base\n    group by cust_id\n    select:\n        cust_id\n        total = sum(net)\n",
        "total",
        (32, 2),
        False,
    ),
    "sum_of_sums": (
        "table base:\n    from orders\n    group by cust_id\n    select:\n        cust_id\n        t = sum(amount)\nquery q:\n    from base\n    select total = sum(t)\n",
        "total",
        (38, 2),
        True,
    ),
    "joined": (
        "query q:\n" + JOIN + "    select total = sum(orders.amount)\n",
        "total",
        (31, 2),
        False,
    ),
    "joined_grouped": (
        "query q:\n"
        + JOIN
        + "    group by c.region\n    select:\n        region = c.region\n        total = sum(orders.amount)\n",
        "total",
        (31, 2),
        False,
    ),
    "joined_product": (
        "query q:\n" + JOIN + "    select total = sum(orders.amount * c.credit)\n",
        "total",
        (38, 4),
        True,
    ),
    "staged_join": (
        "table base:\n"
        + JOIN
        + "    select:\n        region = c.region\n        amount = orders.amount\nquery q:\n    from base\n    group by region\n    select:\n        region\n        total = sum(amount)\n",
        "total",
        (31, 2),
        False,
    ),
    "window": (
        "query q:\n    from orders\n    select:\n        o_id\n        total = sum(amount) window(partition by cust_id)\n",
        "total",
        (31, 2),
        False,
    ),
    "window_frame": (
        "query q:\n    from orders\n    select:\n        o_id\n        total = sum(amount)"
        + W
        + " rows between 2 preceding and current row)\n",
        "total",
        (31, 2),
        False,
    ),
    "window_wide": (
        "query q:\n    from orders\n    select:\n        o_id\n        total = sum(wide)"
        + W
        + " rows between 2 preceding and current row)\n",
        "total",
        (38, 2),
        True,
    ),
    "window_joined": (
        "query q:\n"
        + JOIN
        + "    select:\n        id = orders.o_id\n        total = sum(orders.amount) window(partition by c.region)\n",
        "total",
        (31, 2),
        False,
    ),
    "window_over_groups": (
        "query q:\n    from orders\n    group by cust_id\n    select:\n        cust_id\n        t = sum(amount)\n        total = sum(t) window()\n",
        "total",
        (38, 2),
        True,
    ),
    "conditional": (
        "table base:\n    from orders\n    select:\n        cust_id\n        v = amount if qty > 0 else None\nquery q:\n    from base\n    group by cust_id\n    select:\n        cust_id\n        total = sum(v)\n",
        "total",
        (31, 2),
        False,
    ),
    "conditional_zero": (
        "table base:\n    from orders\n    select:\n        cust_id\n        v = amount if qty > 0 else 0\nquery q:\n    from base\n    group by cust_id\n    select:\n        cust_id\n        total = sum(v)\n",
        "total",
        (31, 2),
        False,
    ),
    "literal": (
        "query q:\n    from orders\n    select total = sum(amount * (1 - price))\n",
        "total",
        (38, 4),
        True,
    ),
    "window_over_a_union": (
        "table a:\n    from orders\n    select o_id, amount\ntable ab:\n    union all a, a\nquery q:\n    from ab\n    select:\n        o_id\n        total = sum(amount) window(partition by o_id)\n",
        "total",
        (31, 2),
        False,
    ),
    "header_parameter": (
        "query q(least: Int):\n    from orders\n    where qty > least\n    select total = sum(wide)\n",
        "total",
        (38, 2),
        True,
    ),
    "tpch_q1": (
        "query q:\n    from lineitem\n    group by:\n        l_returnflag\n        l_linestatus\n    select:\n        l_returnflag\n        l_linestatus\n        sum_qty = sum(l_quantity)\n        sum_base_price = sum(l_extendedprice)\n        sum_disc_price = sum(l_extendedprice * (1 - l_discount))\n        sum_charge = sum(l_extendedprice * (1 - l_discount) * (1 + l_tax))\n        avg_qty = avg(l_quantity)\n        avg_price = avg(l_extendedprice)\n        avg_disc = avg(l_discount)\n        count_order = count()\n    order by:\n        l_returnflag\n        l_linestatus\n",
        "sum_charge",
        (38, 6),
        True,
    ),
}


def write_numbers(
    root: pathlib.Path,
    target: str,
    precision: int,
    scale: int,
    body: str,
    **bounds: str,
) -> None:
    """One source `numbers` of an Int `k` and two Decimals of one type, `x`,
    whose contract declares `bounds`, and `y`."""
    root.mkdir(parents=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    connector = F[target]["conn"].format(t="numbers")
    (root / "main.pietto").write_text(
        f"shape Number:\n    k: Int\n    x: Decimal({precision}, {scale})\n"
        f"    y: Decimal({precision}, {scale})\n"
        f"source numbers: Number = {connector}\n{body}"
    )
    document = contract(
        target,
        {
            "numbers": (
                "Number",
                [("k", "Int"), ("x", (precision, scale)), ("y", (precision, scale))],
            )
        },
    )
    document["sources"][0]["fields"][1]["representation"]["domain"].update(bounds)
    (root / "contract.json").write_text(json.dumps(document))

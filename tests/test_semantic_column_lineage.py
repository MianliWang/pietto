"""Single-file column lineage (`pietto explain --lineage`, `pietto.lineage.v1`)."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import pytest

import pietto.cli as cli

MODEL = """shape Region:
    r_regionkey: Int
    r_name: Text
    region_key = unique(r_regionkey)

source region: Region = postgres.table("region")

shape Nation:
    n_nationkey: Int
    n_name: Text
    n_regionkey: Int
    nation_key = unique(n_nationkey)

source nation: Nation = postgres.table("nation")

shape Supplier:
    s_suppkey: Int
    s_nationkey: Int
    supplier_key = unique(s_suppkey)

source supplier: Supplier = postgres.table("supplier")

shape Customer:
    c_custkey: Int
    c_nationkey: Int
    customer_key = unique(c_custkey)

source customer: Customer = postgres.table("customer")

shape Order:
    o_orderkey: Int
    o_custkey: Int
    o_orderdate: Date
    orders_key = unique(o_orderkey)

source orders: Order = postgres.table("orders")

shape Lineitem:
    l_orderkey: Int
    l_suppkey: Int
    l_linenumber: Int
    l_extendedprice: Decimal(15, 2)
    l_discount: Decimal(15, 2)
    lineitem_key = unique(l_orderkey, l_linenumber)

source lineitem: Lineitem = postgres.table("lineitem")

relationship LineOrder(l: Lineitem, o: Order):
    l.l_orderkey == o.o_orderkey

relationship OrderCustomer(o: Order, c: Customer):
    o.o_custkey == c.c_custkey

relationship LineSupplier(l: Lineitem, s: Supplier):
    l.l_suppkey == s.s_suppkey

relationship SupplierNation(s: Supplier, n: Nation):
    s.s_nationkey == n.n_nationkey

relationship NationRegion(n: Nation, r: Region):
    n.n_regionkey == r.r_regionkey
"""

# TPC-H Q5 over two queries: the lines through five JOINs, then the totals.
T05 = (
    MODEL
    + """
query t05_lines:
    from lineitem
    let o = orders
    inner join o on LineOrder(lineitem, o)
    let c = customer
    inner join c on OrderCustomer(o, c)
    let s = supplier
    inner join s on LineSupplier(lineitem, s) and c.c_nationkey == s.s_nationkey
    let n = nation
    inner join n on SupplierNation(s, n)
    let r = region
    inner join r on NationRegion(n, r)
    where r.r_name == "ASIA" and o.o_orderdate >= "1994-01-01"
    select:
        n_name = n.n_name
        rev = lineitem.l_extendedprice * (1 - lineitem.l_discount)

query t05:
    from t05_lines
    group by n_name
    select:
        n_name
        revenue = sum(rev)
    order by:
        revenue desc
"""
)


def _lineage(path: Path, *extra: str) -> tuple[int, dict[str, Any]]:
    import io
    import contextlib

    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        code = cli.main(["explain", "--lineage", str(path), "--format", "json", *extra])
    return code, json.loads(out.getvalue())


def _write(tmp_path: Path, text: str, name: str = "main.pietto") -> Path:
    path = tmp_path / name
    path.write_text(text, encoding="utf-8")
    return path


def _relation(document: dict[str, Any], name: str) -> dict[str, Any]:
    (found,) = [item for item in document["relations"] if item["name"] == name]
    return found


def _leaves(entries: list[dict[str, Any]]) -> list[str]:
    return [f"{item['leaf']['source']}.{item['leaf']['field']}" for item in entries]


def test_t05_values_rows_and_hops_through_five_joins(tmp_path: Path) -> None:
    code, document = _lineage(_write(tmp_path, T05))
    assert code == 0
    assert document["format"] == "pietto.lineage.v1"
    assert (document["ok"], document["mode"]) == (True, "file")
    t05 = _relation(document, "t05")
    name, revenue = t05["outputs"]
    assert [(v["transform"], v["function"]) for v in revenue["values"]] == [
        ("aggregate", "sum"),
        ("aggregate", "sum"),
    ]
    assert _leaves(revenue["values"]) == [
        "lineitem.l_extendedprice",
        "lineitem.l_discount",
    ]
    (hop,) = revenue["values"][0]["hops"]
    assert (hop["hop"], hop["name"], hop["read"], hop["output"]) == (
        "upstream",
        "t05_lines",
        2,
        "rev",
    )
    assert t05["reads"][2]["target"] == {
        "kind": "relation",
        "module": None,
        "output": "rev",
        "package": None,
        "relation": "t05_lines",
    }
    assert [(v["transform"], _leaves([v])) for v in name["values"]] == [
        ("identity", ["nation.n_name"])
    ]
    rows = [
        (row["role"], *_leaves([row]), (row.get("relationship") or {}).get("name"))
        for row in t05["rows"]
    ]
    assert rows == [
        ("join", "lineitem.l_orderkey", "LineOrder"),
        ("join", "orders.o_orderkey", "LineOrder"),
        ("join", "orders.o_custkey", "OrderCustomer"),
        ("join", "customer.c_custkey", "OrderCustomer"),
        ("join", "lineitem.l_suppkey", "LineSupplier"),
        ("join", "supplier.s_suppkey", "LineSupplier"),
        ("join", "customer.c_nationkey", None),
        ("join", "supplier.s_nationkey", None),
        ("join", "supplier.s_nationkey", "SupplierNation"),
        ("join", "nation.n_nationkey", "SupplierNation"),
        ("join", "nation.n_regionkey", "NationRegion"),
        ("join", "region.r_regionkey", "NationRegion"),
        ("filter", "region.r_name", None),
        ("filter", "orders.o_orderdate", None),
        ("group", "nation.n_name", None),
        ("order", "lineitem.l_extendedprice", None),
        ("order", "lineitem.l_discount", None),
    ]
    assert {row["join_kind"] for row in t05["rows"] if row["role"] == "join"} == {
        "inner"
    }
    # The rows that t05_lines brings in pass the FROM and continue in its own rows; the order
    # key passes the read of rev and continues at that output.
    assert {
        (row["hops"][0]["read"], row["hops"][0]["output"]) for row in t05["rows"][:14]
    } == {(None, None)}
    first = t05["rows"][-1]["hops"][0]
    assert (first["read"], first["output"]) == (2, "rev")


def test_every_authored_read_appears_once_in_source_order(tmp_path: Path) -> None:
    code, document = _lineage(_write(tmp_path, T05))
    assert code == 0
    lines = _relation(document, "t05_lines")
    reads = lines["reads"]
    assert [read["id"] for read in reads] == list(range(len(reads)))
    spans = [(read["location"]["line"], read["location"]["column"]) for read in reads]
    assert spans == sorted(spans) and len(set(spans)) == len(spans)
    # Relation names, relationship row arguments and function names are not reads.
    assert [read["target"].get("field") for read in reads] == [
        "c_nationkey",
        "s_nationkey",
        "r_name",
        "o_orderdate",
        "n_name",
        "l_extendedprice",
        "l_discount",
    ]


def test_transforms_lets_and_output_roles(tmp_path: Path) -> None:
    source = """shape Sale:
    id: Int
    region: Text
    amount: Int
    discount: Int | None
    sale_key = unique(id)

source sales: Sale = postgres.table("sales")

query shaped:
    from sales
    let net = amount - coalesce(discount, 0)
    select:
        id
        sale_id = id
        net_amount = net
        flagged = 1 if amount > 100 else 0
        one = 1

query ranked:
    from sales
    group by region
    select:
        region
        total = sum(amount)
        n = count()
        place = rank() window(order by total desc)
"""
    code, document = _lineage(_write(tmp_path, source))
    assert code == 0
    shaped = {item["name"]: item for item in _relation(document, "shaped")["outputs"]}
    assert [v["transform"] for v in shaped["id"]["values"]] == ["identity"]
    assert [v["transform"] for v in shaped["sale_id"]["values"]] == ["rename"]
    net = shaped["net_amount"]["values"]
    assert [(v["transform"], *_leaves([v])) for v in net] == [
        ("computed", "sales.amount"),
        ("computed", "sales.discount"),
    ]
    assert [(hop["hop"], hop["name"]) for hop in net[0]["hops"]] == [("let", "net")]
    flagged = shaped["flagged"]["values"]
    assert [(v["transform"], *_leaves([v])) for v in flagged] == [
        ("conditional", "sales.amount")
    ]
    assert shaped["one"]["values"] == [
        {
            "function": None,
            "hops": [],
            "leaf": None,
            "location": shaped["one"]["location"],
            "transform": "literal",
        }
    ]
    ranked = {item["name"]: item for item in _relation(document, "ranked")["outputs"]}
    assert [
        (v["leaf"], v["transform"], v["function"]) for v in ranked["n"]["values"]
    ] == [(None, "aggregate", "count")]
    place = ranked["place"]
    assert [(v["leaf"], v["transform"], v["function"]) for v in place["values"]] == [
        (None, "window", "rank")
    ]
    assert [(row["role"], *_leaves([row])) for row in place["rows"]] == [
        ("window_order", "sales.amount")
    ]
    reads = _relation(document, "shaped")["reads"]
    lets = [read for read in reads if read["target"]["kind"] == "let"]
    assert [read["target"] for read in lets] == [{"kind": "let", "name": "net"}]
    assert net[0]["hops"][0]["read"] == lets[0]["id"]


def test_exists_distinct_having_and_limit_order(tmp_path: Path) -> None:
    source = (
        MODEL
        + """
query busy_nations:
    from nation
    where any(SupplierNation(s, nation) for s in supplier)
    group by n_regionkey
    select:
        n_regionkey
        n = count()
    having n > 1

query top_names:
    from nation
    select distinct:
        n_name
    order by n_name
    limit 3
"""
    )
    code, document = _lineage(_write(tmp_path, source))
    assert code == 0
    busy = _relation(document, "busy_nations")
    assert [(row["role"], *_leaves([row])) for row in busy["rows"]] == [
        ("exists", "supplier.s_nationkey"),
        ("exists", "nation.n_nationkey"),
        ("group", "nation.n_regionkey"),
    ]
    top = _relation(document, "top_names")
    assert [(row["role"], *_leaves([row])) for row in top["rows"]] == [
        ("distinct", "nation.n_name"),
        ("limit_order", "nation.n_name"),
    ]


def test_uses_lists_every_reader_of_a_field(tmp_path: Path) -> None:
    code, document = _lineage(_write(tmp_path, T05), "--uses", "lineitem.l_discount")
    assert code == 0
    assert "relations" not in document
    assert document["uses"] == {
        "field": "l_discount",
        "module": None,
        "package": None,
        "physical": None,
        "source": "lineitem",
    }
    readers = [
        (item["name"], item["output"], item.get("transform") or item.get("role"))
        for item in document["readers"]
    ]
    assert readers == [
        ("t05_lines", "rev", "computed"),
        ("t05", "revenue", "aggregate"),
        ("t05", None, "order"),
    ]


def test_uses_of_no_field_is_refused(tmp_path: Path) -> None:
    code, document = _lineage(_write(tmp_path, T05), "--uses", "lineitem.l_missing")
    assert code == 2
    assert (document["ok"], document["relations"]) == (False, None)
    assert [error["kind"] for error in document["cli_errors"]] == ["usage"]
    assert (
        "no source lineitem has a field l_missing"
        in document["cli_errors"][0]["message"]
    )
    # A query's output is no source field.
    code, document = _lineage(_write(tmp_path, T05), "--uses", "t05_lines.rev")
    assert (code, document["relations"]) == (2, None)


def test_a_source_error_gives_diagnostics_and_no_relations(tmp_path: Path) -> None:
    path = _write(tmp_path, "query q:\n    from missing\n    select:\n        x\n")
    code, document = _lineage(path)
    assert code == 1
    assert (document["ok"], document["relations"]) == (False, None)
    assert document["diagnostics"] and document["cli_errors"] == []


def test_text_and_openlineage_forms(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = _write(tmp_path, T05)
    assert cli.main(["explain", "--lineage", str(path)]) == 0
    text = capsys.readouterr().out
    assert "query t05\n" in text
    assert (
        "  revenue <- aggregate(sum): lineitem.l_extendedprice via upstream t05_lines; "
        "aggregate(sum): lineitem.l_discount via upstream t05_lines\n"
    ) in text
    assert cli.main(["explain", "--lineage", str(path), "--format", "openlineage"]) == 0
    facets = json.loads(capsys.readouterr().out)
    assert [facet["dataset"] for facet in facets] == [
        {"name": "query/t05_lines", "namespace": "pietto"},
        {"name": "query/t05", "namespace": "pietto"},
    ]
    lineage = facets[1]["facets"]["columnLineage"]
    assert lineage["_schemaURL"].endswith("ColumnLineageDatasetFacet")
    assert lineage["fields"]["revenue"]["inputFields"][0] == {
        "field": "l_extendedprice",
        "name": "lineitem",
        "namespace": "pietto",
        "transformations": [{"subtype": "AGGREGATION", "type": "DIRECT"}],
    }
    joins = [
        field
        for field in lineage["dataset"]
        if {"subtype": "JOIN", "type": "INDIRECT"} in field["transformations"]
    ]
    # Ten JOIN reads, of eleven fields: s_nationkey is read by two predicates.
    assert len(joins) == 11


def test_explain_of_a_join_points_to_lineage(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = _write(tmp_path, T05)
    assert cli.main(["explain", str(path)]) == 1
    assert (
        "use explain --lineage to see their column lineage or emit-sql to see their SQL"
        in capsys.readouterr().err
    )


COMPOSED = """shape Order:
    id: Int
    customer_id: Int
    amount: Int
    order_key = unique(id)

source orders: Order = postgres.table("orders")

relationship same_customer(a: Order, b: Order):
    a.customer_id == b.customer_id

relationship customer_pair(a: Order, b: Order):
    same_customer(a, b) and a.id < b.id

query pairs:
    from orders
    let other = orders
    inner join other on customer_pair(orders, other)
    select:
        first_id = orders.id
        second_id = other.id

query recent:
    let latest:
        from orders
        where amount > 10
        select:
            id
            amount
    let tiers:
        values(tier: Int, label: Text):
            1, "low"
            2, "high"
    from latest
    inner join tiers on latest.amount > tiers.tier
    select:
        id
        doubled = amount * 2
        label = tiers.label
"""


def test_composed_relationships_and_relation_lets(tmp_path: Path) -> None:
    source = COMPOSED
    code, document = _lineage(_write(tmp_path, source))
    assert code == 0
    pairs = _relation(document, "pairs")
    # The inner relationship's reads come with the one the JOIN calls.
    assert [
        (row["role"], *_leaves([row]), row["relationship"]["name"])
        for row in pairs["rows"]
    ] == [
        ("join", "orders.customer_id", "customer_pair"),
        ("join", "orders.customer_id", "customer_pair"),
        ("join", "orders.id", "customer_pair"),
        ("join", "orders.id", "customer_pair"),
    ]
    recent = _relation(document, "recent")
    outputs = {item["name"]: item for item in recent["outputs"]}
    (doubled,) = outputs["doubled"]["values"]
    assert (doubled["transform"], *_leaves([doubled])) == ("computed", "orders.amount")
    assert [(hop["hop"], hop["name"]) for hop in doubled["hops"]] == [
        ("relation_let", "latest")
    ]
    assert [v["transform"] for v in outputs["label"]["values"]] == ["literal"]
    # The let's own reads belong to the declaration's text.
    assert [read["target"].get("field") for read in recent["reads"]][:3] == [
        "amount",
        "id",
        "amount",
    ]

"""Single-file column lineage (`pietto explain --lineage`, `pietto.lineage.v1`)."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_check_project as checked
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


def test_a_member_of_joined_groups_reads_the_input_that_has_its_field(
    tmp_path: Path,
) -> None:
    source = (
        MODEL
        + """
query by_nation:
    from orders
    inner join customer on customer.c_custkey == o_custkey
    group by c_nationkey
    select:
        c_nationkey
        late = sum(o.o_orderkey for o in group if o.c_custkey > 1)
"""
    )
    code, document = _lineage(_write(tmp_path, source))
    assert code == 0
    late = _relation(document, "by_nation")["outputs"][1]["values"]
    assert [(value["transform"], *_leaves([value])) for value in late] == [
        ("aggregate", "orders.o_orderkey"),
        ("conditional", "customer.c_custkey"),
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


def test_uses_needs_a_field_name_even_without_a_shape(tmp_path: Path) -> None:
    path = _write(tmp_path, 'source raw = postgres.table("raw")\n')
    code, document = _lineage(path, "--uses", "raw.select")
    assert (code, document["uses"]["field"], document["readers"]) == (0, "select", [])
    for spec in ("raw.", "raw.1bad", "raw.id.more", "raw.name*", "raw.and", "raw. id"):
        code, document = _lineage(path, "--uses", spec)
        assert code == 2, spec
        assert (document["ok"], document["relations"]) == (False, None)
        (error,) = document["cli_errors"]
        assert error["kind"] == "usage" and "SOURCE.FIELD" in error["message"]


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


def test_explain_of_a_join_reports_its_inputs_and_direct_reads(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = _write(tmp_path, T05)
    assert cli.main(["explain", str(path), "--format", "json"]) == 0
    out = capsys.readouterr()
    assert out.err == "" and "ASIA" not in out.out and "1994-01-01" not in out.out
    lines, totals = json.loads(out.out)["metadata"]["relations"]
    assert "inputs" not in totals and "joins" not in totals
    assert lines["input"] == {"kind": "source", "name": "lineitem"}
    assert [(i["name"], i["binding"]) for i in lines["inputs"]] == [
        ("lineitem", "lineitem"),
        ("orders", "o"),
        ("customer", "c"),
        ("supplier", "s"),
        ("nation", "n"),
        ("region", "r"),
    ]
    joins = lines["joins"]
    assert [j["target_input"] for j in joins] == [1, 2, 3, 4, 5]
    at = [i for i, line in enumerate(T05.splitlines(), 1) if "inner join" in line]
    assert [j["location"]["line"] for j in joins] == at
    assert [
        (f["input"], f["field"]) for f in joins[2]["condition"]["field_leaves"]
    ] == [
        (0, "l_suppkey"),
        (3, "s_suppkey"),
        (2, "c_nationkey"),
        (3, "s_nationkey"),
    ]
    name, revenue = lines["lineage"]
    (nation,) = name["field_leaves"]
    assert (nation["relation"], nation["input"], nation["qualifier"]) == (
        "nation",
        4,
        ["n"],
    )
    assert [f["field"] for f in revenue["field_leaves"]] == [
        "l_extendedprice",
        "l_discount",
    ]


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


def _premises(relation: dict[str, Any]) -> list[tuple[str, list[str]]]:
    return [(item["rule"], item["proofs"]) for item in relation["premises"]]


def test_premises_are_the_rules_that_the_check_of_a_relation_relies_on(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The rules that `emit-sql --kind check --name` selects for the relation in the same file: a
    joined aggregate names the keys that its proof used (PIE-S2333)."""
    path = _write(tmp_path, checked.relied_file('postgres.table("{}")'))
    code, document = _lineage(path)
    assert code == 0
    relies = checked.relies_in_file()
    found = {item["name"]: _premises(item) for item in document["relations"]}
    assert found == {name: list(rules.items()) for name, rules in relies.items()}
    for name, premises in found.items():
        select = ["--kind", "check", "--name", name, "--format", "json"]
        emit = ["emit-sql", str(path), "--dialect", "postgres", *select]
        assert cli.main(emit) == 0
        checks = json.loads(capsys.readouterr().out)["checks"]
        assert [(check["name"], check["roles"]) for check in checks] == premises
    named = {"module": None, "package": None}
    assert _relation(document, "averages")["premises"] == [
        {
            "kind": "not_null",
            "rule": "customers.id.not_null",
            "subject": "customers",
            "fields": ["id"],
            "proofs": ["read"],
        }
        | named,
        {
            "kind": "unique",
            "rule": "customers.customer_key",
            "subject": "customers",
            "fields": ["id"],
            "proofs": ["fan_out"],
        }
        | named,
        {
            "kind": "not_null",
            "rule": "orders.customer_id.not_null",
            "subject": "orders",
            "fields": ["customer_id"],
            "proofs": ["read"],
        }
        | named,
    ]
    assert cli.main(["explain", "--lineage", str(path)]) == 0
    text = capsys.readouterr().out
    blocks = [line for line in text.splitlines() if line.startswith("  premises: ")]
    assert blocks[1:3] == [
        "  premises: none",
        "  premises: customers.id.not_null (read); customers.customer_key (fan_out); "
        "orders.customer_id.not_null (read)",
    ]


COVERED = """shape Order:
    id: Int
    open: Bool
    order_key = unique(id)

source orders: Order = postgres.table("orders")

shape Line:
    order_id: Int
    other_id: Int | None
    n: Int

source lines: Line = postgres.table("lines")

shape Emp:
    id: Int
    boss: Int

source emps: Emp = postgres.table("emps")

relationship OfOrder(l: Line, o: Order):
    l.order_id == o.id

relationship OfOther(l: Line, o: Order):
    l.other_id == o.id

relationship Same(a: Order, b: Order):
    a.id == b.id

relationship Reports(e: Emp, m: Emp):
    e.boss == m.id

table some_lines:
    from lines
    select order_id, other_id, n

table other_lines:
    from lines
    select order_id, other_id, n

check has_order:
    from lines
    ensure any(OfOrder(lines, o) for o in orders)

check no_order_or_one:
    from lines
    ensure order_id is None or any(OfOrder(lines, o) for o in orders)

check has_other:
    from lines
    ensure other_id is None or any(OfOther(lines, o) for o in orders)

check itself:
    from orders
    ensure any(Same(orders, o) for o in orders)

check has_boss:
    from emps
    ensure any(Reports(emps, m) for m in emps)

check no_order_there:
    from other_lines
    ensure order_id is None or any(OfOrder(other_lines, o) for o in orders)

check no_other_there:
    from other_lines
    ensure other_id is None or any(OfOther(other_lines, o) for o in orders)

check positive:
    from lines
    ensure n > 0

query q:
"""
# The input whose rows a JOIN keeps, and the checks that say so.
_KEPT = ["lines", "has_order", "no_order_or_one"]


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        pytest.param(
            "from lines\n    inner join orders on OfOrder(lines, orders)\n    where n > 1",
            [_KEPT] * 2 + [None],
            id="parent",
        ),
        pytest.param(
            "from orders\n    inner join lines on OfOrder(lines, orders)",
            [_KEPT] * 2,
            id="child_to_every_parent",
        ),
        pytest.param(
            "let some = orders\n    from lines\n    inner join some on OfOrder(lines, some)",
            [_KEPT] * 2,
            id="alias",
        ),
        pytest.param(
            "let other = orders\n    from orders\n    inner join other on Same(orders, other)",
            [["orders", "itself"]] * 2,
            id="one_source_twice",
        ),
        pytest.param(
            "let boss = emps\n    from emps\n    inner join boss on Reports(emps, boss)",
            [["emps", "has_boss"]] * 2,
            id="one_source_twice_keeps_from",
        ),
        pytest.param(
            "let report = emps\n    from emps\n    inner join report on Reports(report, emps)",
            [["report", "has_boss"]] * 2,
            id="one_source_twice_keeps_the_joined",
        ),
        pytest.param(
            "let boss = emps\n    let head = emps\n    from emps\n"
            "    inner join boss on Reports(emps, boss)\n"
            "    inner join head on Reports(boss, head)",
            [["emps", "has_boss"]] * 2 + [["boss", "has_boss"]] * 2,
            id="one_source_three_times",
        ),
        pytest.param(
            "from lines\n    left join orders on OfOrder(lines, orders)",
            [[]] * 2,
            id="left",
        ),
        pytest.param(
            "from lines\n    inner join orders on OfOther(lines, orders)",
            [[]] * 2,
            id="a_none_that_the_check_lets_pass",
        ),
        pytest.param(
            "from other_lines\n    inner join orders on OfOrder(other_lines, orders)",
            [["other_lines", "no_order_there"]] * 2,
            id="a_table_without_that_none",
        ),
        pytest.param(
            "from other_lines\n    inner join orders on OfOther(other_lines, orders)",
            [[]] * 2,
            id="a_none_of_a_table_that_the_check_lets_pass",
        ),
        pytest.param(
            "from lines\n    inner join orders on OfOrder(lines, orders) and orders.open",
            [[]] * 3,
            id="more_than_the_relationship",
        ),
        pytest.param(
            "from lines\n    inner join orders on lines.order_id == orders.id",
            [[]] * 2,
            id="without_the_relationship",
        ),
        pytest.param(
            "from some_lines\n    inner join orders on OfOrder(some_lines, orders)",
            [[]] * 2,
            id="another_relation",
        ),
        pytest.param(
            "from orders\n    where any(Same(orders, o) for o in orders)\n"
            "    inner join lines on OfOrder(lines, orders)",
            [None] * 2 + [[]] * 2,
            id="child_to_some_parents",
        ),
        pytest.param(
            "from lines\n    where any(OfOther(lines, o) for o in orders)\n"
            "    inner join orders on OfOrder(lines, orders)",
            [None] * 2 + [_KEPT] * 2,
            id="some_children_to_every_parent",
        ),
        pytest.param(
            "let other = orders\n    from orders\n"
            "    left join lines on OfOrder(lines, orders)\n"
            "    inner join other on OfOrder(lines, other)",
            [[]] * 4,
            id="a_child_that_an_outer_join_left_out",
        ),
        pytest.param(
            "let other = lines\n    from orders\n"
            "    inner join lines on OfOrder(lines, orders)\n"
            "    inner join other on OfOrder(other, orders)",
            [_KEPT] * 2 + [[]] * 2,
            id="child_to_joined_parents",
        ),
    ],
)
def test_an_inner_join_names_the_checks_by_which_it_keeps_rows(
    tmp_path: Path, body: str, expected: list[list[str] | None]
) -> None:
    """Only a check of the form that a relationship's coverage has, over the JOIN's own relations,
    says that the JOIN loses no row of the input that it passes as the check's relation, which is
    named, with every such check; another input may read the same relation."""
    code, document = _lineage(
        _write(tmp_path, f"{COVERED}    {body}\n    select x = 1\n")
    )
    assert code == 0, document["diagnostics"]
    relation = _relation(document, "q")
    found: list[list[str] | None] = []
    for row in relation["rows"]:
        assert ("row_preservation" in row) == (row["role"] == "join")
        fact = row.get("row_preservation")
        assert fact is None or fact["checks"]
        kept = (
            [fact["input"], *(item["name"] for item in fact["checks"])] if fact else []
        )
        found.append(kept if row["role"] == "join" else None)
    assert found == expected
    every = {name for names in expected for name in names or ()}
    assert [
        (item["rule"], item["subject"], item["fields"], item["proofs"])
        for item in relation["premises"]
        if item["kind"] == "check"
    ] == [
        (rule, subject, fields, ["row_preservation"])
        for rule, subject, fields in (
            ("has_order", "lines", ["order_id"]),
            ("no_order_or_one", "lines", ["order_id"]),
            ("itself", "orders", ["id"]),
            ("has_boss", "emps", ["boss"]),
            ("no_order_there", "other_lines", ["order_id"]),
        )
        if rule in every
    ]


def test_the_text_form_names_the_input_that_a_check_keeps(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    body = (
        "let some = lines\n    from orders\n    inner join some on OfOrder(some, orders)\n"
        "    select x = some.n"
    )
    path = _write(
        tmp_path, f"{COVERED}    {body}\n\nquery reader:\n    from q\n    select x\n"
    )
    assert cli.main(["explain", "--lineage", str(path)]) == 0
    text = capsys.readouterr().out
    join = "join inner OfOrder (keeps some by has_order, no_order_or_one)"
    premises = (
        "  premises: orders.id.not_null (read); lines.order_id.not_null (read); "
        "lines.n.not_null (read); has_order (row_preservation); "
        "no_order_or_one (row_preservation)\n"
    )
    assert text.endswith(
        f"  rows: {join}: lines.order_id; {join}: orders.id\n{premises}"
        "query reader\n  x <- rename: lines.n via upstream q\n"
        # The JOIN of another relation: what it relies on is a premise here too.
        f"  rows: {join}: lines.order_id via upstream q; {join}: orders.id via upstream q\n"
        f"{premises}"
    )


SALES = """shape Sale:
    region: Text
    nation: Text | None
    amount: Int

source sales: Sale = postgres.table("sales")

"""


def _sets(rows: list[dict[str, Any]]) -> list[Any]:
    """The field and the sets of each `group` row."""
    return [
        (row["leaf"]["field"], row.get("grouping_sets"))
        for row in rows
        if row["role"] == "group"
    ]


def test_each_key_of_subtotals_names_the_sets_that_have_it(tmp_path: Path) -> None:
    """One row for each key, also where several sets write it, and in the readers of the query."""
    text = f"""{SALES}query q:
    from sales
    let area = region
    group by grouping sets((region, nation), (area), ())
    select region, nation, no_nation = grouping(nation), total = sum(amount)

query plain:
    from sales
    group by region
    select region, n = count()

query one:
    from q
    where not no_nation
    select region, total
"""
    code, document = _lineage(_write(tmp_path, text))
    assert code == 0
    both, region, whole = ["region", "nation"], ["region"], []
    own = [
        ("region", {"key": "region", "groups": [both, region], "totals": [whole]}),
        ("nation", {"key": "nation", "groups": [both], "totals": [region, whole]}),
    ]
    assert _sets(_relation(document, "q")["rows"]) == own
    assert _sets(_relation(document, "one")["rows"]) == own
    assert _sets(_relation(document, "plain")["rows"]) == [("region", None)]
    flag = _relation(document, "q")["outputs"][2]["values"]
    assert [(value["leaf"], value["function"]) for value in flag] == [
        (None, "grouping")
    ]


def test_group_keys_follow_dimension_renames_and_keep_distinct_calculations(
    tmp_path: Path,
) -> None:
    text = f"""{SALES}model sales:
    zone = region
    district = zone
    bucket = amount + 1
    shifted = amount + 2

query q:
    from sales
    let home = district
    group by grouping sets((home, bucket, shifted), (sales.region, sales.bucket), (zone), ())
    select n = count()

query plain:
    from sales
    group by region, grouping sets((sales.zone))
    select n = count()
"""
    code, document = _lineage(_write(tmp_path, text))
    assert code == 0, document
    full, pair, one = ["home", "bucket", "shifted"], ["home", "bucket"], ["home"]
    assert _sets(_relation(document, "q")["rows"]) == [
        ("region", {"key": "home", "groups": [full, pair, one], "totals": [[]]}),
        ("amount", {"key": "bucket", "groups": [full, pair], "totals": [one, []]}),
        ("amount", {"key": "shifted", "groups": [full], "totals": [pair, one, []]}),
    ]
    plain = _relation(document, "plain")
    assert _sets(plain["rows"]) == [("region", None)]
    first, second = plain["reads"]
    assert first["target"]["field"] == "region"
    assert second["target"] == {"kind": "let", "name": "sales.zone"}
    assert plain["rows"][0]["location"] == first["location"]


@pytest.mark.skipif(sys.platform != "linux", reason="Linux enforces RLIMIT_AS")
@pytest.mark.parametrize("entry", ["cli", "api"])
def test_wide_grouping_lists_fit_with_their_reader(tmp_path: Path, entry: str) -> None:
    """An eight-key cube repeats every fixed key on every inherited group row."""
    keys = [f"c{i:02}".ljust(60, "n") for i in range(48)]
    fields = "".join(f"    {key}: Int\n" for key in keys)
    source = _write(
        tmp_path,
        f"""shape S:
{fields}
source visits: S = sqlite.table("visits")

query subtotal:
    from visits
    group by {", ".join(keys[:-8])}, cube({", ".join(keys[-8:])})
    select n = count()

query reader:
    from subtotal
    select n
""",
    )
    program = """import resource, sys
resource.setrlimit(resource.RLIMIT_AS, (1 << 30, 1 << 30))
resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
from pietto import cli, compiler
if sys.argv[1] == "cli":
    sys.exit(cli.main(["explain", "--lineage", sys.argv[2], "--format=json"]))
sys.stdout.buffer.write(compiler.lineage(sys.argv[2]))
"""
    result = subprocess.run(
        [sys.executable, "-I", "-c", program, entry, source],
        capture_output=True,
        check=True,
    )
    assert result.stdout.endswith(b"}\n")
    document = json.loads(result.stdout)
    assert document["ok"]
    sets = [
        keys[:-8] + [key for i, key in enumerate(keys[-8:]) if not mask & (128 >> i)]
        for mask in range(256)
    ]
    for name in ("subtotal", "reader"):
        rows = _relation(document, name)["rows"]
        for key, (field, role) in zip(keys, _sets(rows), strict=True):
            assert field == key
            assert role == {
                "groups": [group for group in sets if key in group],
                "key": key,
                "totals": [group for group in sets if key not in group],
            }


def test_the_text_form_counts_the_sets_of_a_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = f"""{SALES}query q:
    from sales
    group by region, rollup(nation)
    select region, n = count()
"""
    path = _write(tmp_path, text)
    assert cli.main(["explain", "--lineage", str(path)]) == 0
    (rows,) = [line for line in capsys.readouterr().out.split("\n") if "rows:" in line]
    assert rows == (
        "  rows: group region in 2 of 2 sets: sales.region; "
        "group nation in 1 of 2 sets: sales.nation"
    )


def test_two_inputs_with_one_field_are_two_keys(tmp_path: Path) -> None:
    text = f"""{SALES}query q:
    from sales
    let other = sales
    inner join other on other.region == sales.region
    group by rollup(sales.nation, other.nation)
    select n = count()
"""
    keyed = text.replace("Int\n\n", "Int\n    sale_key = unique(region)\n\n", 1)
    code, document = _lineage(_write(tmp_path, keyed))
    assert code == 0, document
    keys = [sets["key"] for _, sets in _sets(_relation(document, "q")["rows"])]
    assert keys == ["sales.nation", "other.nation"]

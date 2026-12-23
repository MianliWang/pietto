"""Project column lineage: `pietto explain --lineage --project`, `--uses`,
`--module`, the OpenLineage form and `pietto.compiler.lineage`."""

from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path
from typing import Any

import pytest

from _pietto_project_package import _TreePackage, _write_package_tree
from _pietto_project_package_compilation import tree
import pietto.cli as cli
from pietto.compiler import lineage

_CONFIG = 'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'

SOURCES = """shape Order:
    id: Int
    customer_id: Int
    amount: Int
    order_key = unique(id)

shape Customer:
    id: Int
    region: Text
    customer_key = unique(id)

source orders: Order = postgres.table("shop.orders")

source customers: Customer = postgres.table("shop.customers")

relationship OrderCustomer(order: Order, customer: Customer):
    order.customer_id == customer.id
"""

QUERIES = """query region_sales:
    from orders
    let buyer = customers
    inner join buyer on OrderCustomer(orders, buyer)
    where orders.amount > 0
    group by buyer.region
    select:
        region = buyer.region
        sales = sum(orders.amount)
    order by sales desc

query big_regions:
    from region_sales
    where sales > 1000
    select:
        region
"""

IMPORTS = """from "sources.pietto" import (
    source orders,
    source customers,
    relationship OrderCustomer,
)

"""

EXPORTS = """
export (
    source orders,
    source customers,
    relationship OrderCustomer,
)
"""


def _run(*argv: str) -> tuple[int, str, str]:
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = cli.main(list(argv))
    return code, out.getvalue(), err.getvalue()


def _json(*argv: str) -> tuple[int, dict[str, Any]]:
    code, out, _ = _run("explain", "--lineage", *argv, "--format", "json")
    return code, json.loads(out)


def _project(tmp_path: Path, files: dict[str, str]) -> Path:
    tmp_path.joinpath("pietto.toml").write_text(_CONFIG, encoding="utf-8")
    for name, text in files.items():
        tmp_path.joinpath(name).write_text(text, encoding="utf-8")
    return tmp_path


def _without_places(value: Any) -> Any:
    """A document with its module and path fields dropped, for file/project parity."""
    if isinstance(value, dict):
        return {
            key: _without_places(item)
            for key, item in value.items()
            if key not in ("module", "path", "package")
        }
    if isinstance(value, list):
        return [_without_places(item) for item in value]
    return value


def _leaves(entries: list[dict[str, Any]]) -> list[str]:
    return [f"{item['leaf']['source']}.{item['leaf']['field']}" for item in entries]


def test_file_and_project_lineage_agree_on_one_program(tmp_path: Path) -> None:
    program = SOURCES + "\n" + QUERIES
    single = tmp_path / "single.pietto"
    single.write_text(program, encoding="utf-8")
    root = tmp_path / "project"
    root.mkdir()
    _project(root, {"main.pietto": program})
    file_code, file_document = _json(str(single))
    project_code, project_document = _json("--project", str(root))
    assert (file_code, project_code) == (0, 0)
    assert project_document["mode"] == "project"
    assert [item["module"] for item in project_document["relations"]] == [
        "main.pietto",
        "main.pietto",
    ]
    assert _without_places(file_document["relations"]) == _without_places(
        project_document["relations"]
    )


def test_hops_name_the_module_of_an_import(tmp_path: Path) -> None:
    _project(
        tmp_path,
        {
            "sources.pietto": SOURCES + EXPORTS,
            "queries.pietto": IMPORTS
            + QUERIES
            + "\nexport (\n    query region_sales,\n)\n",
            "report.pietto": 'from "queries.pietto" import query region_sales\n\n'
            "query report:\n    from region_sales\n    select:\n        sales\n",
        },
    )
    code, document = _json("--project", str(tmp_path))
    assert code == 0
    (report,) = [item for item in document["relations"] if item["name"] == "report"]
    assert report["module"] == "report.pietto"
    (value,) = report["outputs"][0]["values"]
    assert value["leaf"] == {
        "field": "amount",
        "module": "sources.pietto",
        "package": None,
        "source": "orders",
    }
    assert (value["transform"], value["function"]) == ("aggregate", "sum")
    # The hop names the output it reads, where region_sales's own values continue the path.
    assert [
        (hop["hop"], hop["name"], hop["module"], hop["output"]) for hop in value["hops"]
    ] == [("import", "region_sales", "queries.pietto", "sales")]
    assert report["reads"][0]["target"] == {
        "kind": "relation",
        "module": "queries.pietto",
        "output": "sales",
        "package": None,
        "relation": "region_sales",
    }


def test_package_hops_carry_coordinates(tmp_path: Path) -> None:
    _write_package_tree(tmp_path, *tree())
    code, document = _json("--project", str(tmp_path))
    assert code == 0
    names = [(item["module"], item["name"]) for item in document["relations"]]
    assert ("queries.pietto", "order_customers") in names
    (orders,) = [
        item for item in document["relations"] if item["name"] == "order_customers"
    ]
    assert orders["package"] == {
        "name": "shop",
        "namespace": "example",
        "version": "1.0.0",
    }
    amount = orders["outputs"][2]["values"][0]
    assert amount["leaf"] == {
        "field": "amount",
        "module": "deps/model/shop.pietto",
        "package": {"name": "model", "namespace": "example", "version": "1.0.0"},
        "source": "orders",
    }
    assert amount["transform"] == "identity"


def test_a_query_of_a_dependency_package_is_a_package_hop(tmp_path: Path) -> None:
    model = (
        SOURCES
        + """
query paid:
    from orders
    where amount > 0
    select:
        id
        paid_amount = amount

export (
    source orders,
    query paid,
)
"""
    ).encode()
    report = b"""from "package:example/model/model.pietto" import query paid

query report:
    from paid
    select:
        total = sum(paid_amount)
"""
    _write_package_tree(
        tmp_path,
        _TreePackage("deps/model", "model", (("model.pietto", model),)),
        _TreePackage(".", "shop", (("report.pietto", report),), ("deps/model",)),
    )
    code, document = _json("--project", str(tmp_path))
    assert code == 0
    # The root package's relations only; the dependency's query is read through a hop.
    assert [item["name"] for item in document["relations"]] == ["report"]
    (report_relation,) = document["relations"]
    (value,) = report_relation["outputs"][0]["values"]
    model_package = {"name": "model", "namespace": "example", "version": "1.0.0"}
    assert value["leaf"]["package"] == model_package
    assert [
        (hop["hop"], hop["name"], hop["module"], hop["package"], hop["output"])
        for hop in value["hops"]
    ] == [("package", "paid", "deps/model/model.pietto", model_package, "paid_amount")]
    # The filter of paid continues in paid's own rows: its hop names no output.
    (row,) = report_relation["rows"]
    assert (
        row["role"],
        row["leaf"]["field"],
        row["hops"][0]["hop"],
        row["hops"][0]["output"],
    ) == ("filter", "amount", "package", None)
    # --uses covers the dependency package too, and --module may name its module.
    code, document = _json("--project", str(tmp_path), "--uses", "orders.amount")
    assert code == 0
    assert [
        (
            item["module"],
            item["name"],
            item["output"],
            item.get("transform") or item.get("role"),
        )
        for item in document["readers"]
    ] == [
        ("deps/model/model.pietto", "paid", None, "filter"),
        ("deps/model/model.pietto", "paid", "paid_amount", "rename"),
        ("report.pietto", "report", None, "filter"),
        ("report.pietto", "report", "total", "aggregate"),
    ]
    code, document = _json(
        "--project", str(tmp_path), "--module", "deps/model/model.pietto"
    )
    assert code == 0
    assert [item["name"] for item in document["relations"]] == ["paid"]


def test_uses_reaches_readers_in_every_module(tmp_path: Path) -> None:
    _project(
        tmp_path,
        {
            "sources.pietto": SOURCES + EXPORTS,
            "queries.pietto": IMPORTS + QUERIES,
        },
    )
    code, document = _json("--project", str(tmp_path), "--uses", "orders.amount")
    assert code == 0
    assert document["uses"] == {
        "field": "amount",
        "module": "sources.pietto",
        "package": None,
        "source": "orders",
    }
    readers = [
        (item["name"], item["output"], item.get("transform") or item.get("role"))
        for item in document["readers"]
    ]
    assert readers == [
        ("region_sales", None, "filter"),
        ("region_sales", "sales", "aggregate"),
        ("region_sales", None, "order"),
        ("big_regions", None, "filter"),
        ("big_regions", None, "filter"),
    ]


def test_uses_of_a_source_two_modules_declare_is_refused(tmp_path: Path) -> None:
    other = SOURCES.replace("shop.orders", "archive.orders").replace(
        "shop.customers", "archive.customers"
    )
    _project(tmp_path, {"a.pietto": SOURCES, "b.pietto": other})
    code, document = _json("--project", str(tmp_path), "--uses", "orders.amount")
    assert code == 2
    (error,) = document["cli_errors"]
    assert error["kind"] == "usage"
    assert "a.pietto, b.pietto" in error["message"]
    code, document = _json(
        "--project", str(tmp_path), "--uses", "orders.amount", "--module", "b.pietto"
    )
    assert code == 0
    assert document["uses"]["module"] == "b.pietto"


def test_module_selects_one_module_and_must_name_one(tmp_path: Path) -> None:
    _project(
        tmp_path,
        {
            "sources.pietto": SOURCES + EXPORTS,
            "queries.pietto": IMPORTS + QUERIES,
        },
    )
    code, document = _json("--project", str(tmp_path), "--module", "queries.pietto")
    assert code == 0
    assert [item["name"] for item in document["relations"]] == [
        "region_sales",
        "big_regions",
    ]
    code, document = _json("--project", str(tmp_path), "--module", "missing.pietto")
    assert code == 2
    assert document["relations"] is None
    assert document["cli_errors"][0]["kind"] == "usage"


def test_openlineage_dataset_names_carry_the_module(tmp_path: Path) -> None:
    _project(tmp_path, {"main.pietto": SOURCES + "\n" + QUERIES})
    code, out, err = _run(
        "explain", "--lineage", "--project", str(tmp_path), "--format", "openlineage"
    )
    assert (code, err) == (0, "")
    facets = json.loads(out)
    assert [facet["dataset"]["name"] for facet in facets] == [
        "main.pietto/query/region_sales",
        "main.pietto/query/big_regions",
    ]
    fields = facets[0]["facets"]["columnLineage"]["fields"]
    assert fields["sales"]["inputFields"] == [
        {
            "field": "amount",
            "name": "main.pietto/orders",
            "namespace": "pietto",
            "transformations": [{"subtype": "AGGREGATION", "type": "DIRECT"}],
        }
    ]


def test_an_unnest_element_is_an_unknown_read(tmp_path: Path) -> None:
    _project(
        tmp_path,
        {
            "main.pietto": """shape Order:
    id: Int
    customer_id: Int

source orders: Order = postgres.table("orders")

query customers_with_orders:
    let recent:
        from orders
        select:
            id
        order by id
    from orders
    select:
        customer_id
        recent_orders = collect recent

query expanded:
    from customers_with_orders
    let o = unnest(customers_with_orders.recent_orders)
    cross join o
    select:
        customer_id
        order_id = o.id
"""
        },
    )
    code, document = _json("--project", str(tmp_path))
    assert code == 0
    collected, expanded = document["relations"]
    (value,) = [
        item for item in collected["outputs"] if item["name"] == "recent_orders"
    ][0]["values"]
    assert (value["transform"], value["function"]) == ("aggregate", "collect")
    assert [hop["hop"] for hop in value["hops"]] == ["relation_let"]
    targets = [read["target"] for read in expanded["reads"]]
    assert {"kind": "unknown", "reason": "collection_field_unrepresentable"} in targets
    assert targets[0]["output"] == "recent_orders"
    order_id = [item for item in expanded["outputs"] if item["name"] == "order_id"][0]
    assert order_id["values"] == []


def test_compiler_lineage_returns_the_command_bytes(tmp_path: Path) -> None:
    root = _project(tmp_path, {"main.pietto": SOURCES + "\n" + QUERIES})
    _, out, _ = _run("explain", "--lineage", "--project", str(root), "--format", "json")
    assert lineage(project=root) == out.encode()
    _, out, _ = _run(
        "explain",
        "--lineage",
        "--project",
        str(root),
        "--uses",
        "orders.amount",
        "--format",
        "json",
    )
    assert lineage(project=str(root), uses="orders.amount") == out.encode()
    single = tmp_path / "main.pietto"
    _, out, _ = _run("explain", "--lineage", str(single), "--format", "json")
    assert lineage(single) == out.encode()
    with pytest.raises(TypeError):
        lineage()
    with pytest.raises(TypeError):
        lineage(single, project=root)
    with pytest.raises(TypeError):
        lineage(single, module="main.pietto")
    with pytest.raises(TypeError):
        lineage(project=root, uses=3)  # type: ignore[arg-type]


TPCH_MODEL = """shape Nation:
    n_nationkey: Int
    n_name: Text
    nation_key = unique(n_nationkey)

source nation: Nation = postgres.table("nation")

shape Supplier:
    s_suppkey: Int
    s_nationkey: Int
    supplier_key = unique(s_suppkey)

source supplier: Supplier = postgres.table("supplier")

shape Order:
    o_orderkey: Int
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

relationship LineSupplier(l: Lineitem, s: Supplier):
    l.l_suppkey == s.s_suppkey

relationship SupplierNation(s: Supplier, n: Nation):
    s.s_nationkey == n.n_nationkey

export (
    source nation,
    source supplier,
    source orders,
    source lineitem,
    relationship LineOrder,
    relationship LineSupplier,
    relationship SupplierNation,
)
"""

TPCH_REVENUE = """from "model.pietto" import (
    source nation, source supplier, source orders, source lineitem,
    relationship LineOrder, relationship LineSupplier, relationship SupplierNation,
)

query revenue(start: Date):
    let lines:
        from lineitem
        let o = orders
        inner join o on LineOrder(lineitem, o)
        let s = supplier
        inner join s on LineSupplier(lineitem, s)
        let n = nation
        inner join n on SupplierNation(s, n)
        where o.o_orderdate >= start
        select:
            n_name = n.n_name
            rev = lineitem.l_extendedprice * (1 - lineitem.l_discount)
    from lines
    group by n_name
    select:
        n_name
        revenue = sum(rev)
    order by:
        revenue desc

query discounts:
    from lineitem
    where l_discount > 0
    select:
        l_orderkey
        l_discount
"""


def test_uses_of_a_tpch_field_lists_every_reader_with_its_role(tmp_path: Path) -> None:
    _project(tmp_path, {"model.pietto": TPCH_MODEL, "queries.pietto": TPCH_REVENUE})
    code, document = _json("--project", str(tmp_path), "--uses", "lineitem.l_discount")
    assert code == 0
    readers = [
        (item["name"], item["output"], item.get("transform") or item.get("role"))
        for item in document["readers"]
    ]
    # In source order: the sum of rev, then the ORDER BY key that reads revenue.
    assert readers == [
        ("revenue", "revenue", "aggregate"),
        ("revenue", None, "order"),
        ("discounts", None, "filter"),
        ("discounts", "l_discount", "identity"),
    ]
    # The relation let and the parameter: a hop into `lines`, a parameter read.
    code, document = _json("--project", str(tmp_path), "--module", "queries.pietto")
    revenue = document["relations"][0]
    (value, _) = revenue["outputs"][1]["values"]
    assert [(hop["hop"], hop["name"]) for hop in value["hops"]] == [
        ("relation_let", "lines")
    ]
    targets = [read["target"] for read in revenue["reads"]]
    assert {"kind": "parameter", "name": "start"} in targets
    assert [row["role"] for row in revenue["rows"]].count("join") == 6


WALK = """shape Seed:
    id: Int

shape Edge:
    src: Int
    dst: Int

source seeds: Seed = postgres.table("seeds")

source edges: Edge = postgres.table("edges")

query reach:
    let walk:
        recursive union all limit 2:
            anchor seeds.id
            step edges.src, edges.dst
    from walk
    select:
        vertex
        depth
"""


def test_a_recursive_table_walk_reaches_its_anchor_and_steps(tmp_path: Path) -> None:
    _project(tmp_path, {"main.pietto": WALK})
    code, document = _json("--project", str(tmp_path))
    assert code == 0
    (reach,) = document["relations"]
    vertex, depth = reach["outputs"]
    # One value per leaf, however many generated layers lead to it.
    assert [(v["transform"], *_leaves([v])) for v in vertex["values"]] == [
        ("rename", "seeds.id"),
        ("rename", "edges.dst"),
    ]
    # The generated layers of the walk are no hops: each path names the let written.
    assert {
        (hop["hop"], hop["name"]) for value in vertex["values"] for hop in value["hops"]
    } == {("relation_let", "walk")}
    assert [v["transform"] for v in depth["values"]] == ["literal"]
    assert "$" not in json.dumps(document)


READS = """shape Order:
    id: Int
    customer_id: Int
    amount: Int
    order_key = unique(id)

shape Customer:
    id: Int
    region: Text
    customer_key = unique(id)

source orders: Order = postgres.table("orders")

source customers: Customer = postgres.table("customers")

query top:
    from customers
    select:
        id
    order by id
    limit 1

query mixed:
    let big:
        capture customers
        from orders
        where orders.customer_id == customers.id and orders.amount > 10
        select:
            amount
        order by amount desc
        limit 1
    from customers
    where customers.id in top
    select:
        id
        best = scalar big.amount
        place = row_number() window(partition by region order by id)
    qualify place <= 2

query series:
    from generate_series(1, 3, 1) as g
    select:
        n = g.g
"""


def test_scalar_in_window_qualify_captures_and_table_functions(tmp_path: Path) -> None:
    _project(tmp_path, {"main.pietto": READS})
    code, document = _json("--project", str(tmp_path))
    assert code == 0
    _, mixed, series = document["relations"]
    outputs = {item["name"]: item for item in mixed["outputs"]}
    (best,) = outputs["best"]["values"]
    assert (best["transform"], *_leaves([best])) == ("rename", "orders.amount")
    # The captured let's own rows decide which row's amount the scalar read reads.
    assert [(row["role"], *_leaves([row])) for row in outputs["best"]["rows"]] == [
        ("filter", "orders.customer_id"),
        ("filter", "customers.id"),
        ("filter", "orders.amount"),
        ("limit_order", "orders.amount"),
    ]
    assert [(row["role"], *_leaves([row])) for row in outputs["place"]["rows"]] == [
        ("window_partition", "customers.region"),
        ("window_order", "customers.id"),
    ]
    assert [(row["role"], *_leaves([row])) for row in mixed["rows"]] == [
        ("in", "customers.id"),
        ("in", "customers.id"),
        ("in", "customers.id"),
        ("qualify", "customers.region"),
        ("qualify", "customers.id"),
    ]
    assert [read["target"] for read in series["reads"]] == [
        {"kind": "unknown", "reason": "table_function_field_unrepresentable"}
    ]
    assert series["outputs"][0]["values"] == []
    code, out, _ = _run("explain", "--lineage", "--project", str(tmp_path))
    assert "  n <- none\n  rows: none\n" in out

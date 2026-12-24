"""Project column lineage: `pietto explain --lineage --project`, `--uses`,
`--module`, `--emission-contract`, the OpenLineage form and
`pietto.compiler.lineage`."""

from __future__ import annotations

import contextlib
import io
import json
import os
from pathlib import Path
import sys
from typing import Any

import pytest

from _pietto_harness_performance import run_child
from _pietto_project_package import _TreePackage, _write_package_tree
from _pietto_project_package_compilation import QUERIES as PACKAGE_QUERIES
from _pietto_project_package_compilation import SHOP, tree
import pietto.cli as cli
from pietto.compiler import compile_sql, lineage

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
    # A check block is no relation, in a project as in a file.
    check = "\ncheck positive_amounts:\n    from orders\n    ensure amount > 0\n"
    program = SOURCES + "\n" + QUERIES + check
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


def test_hops_that_differ_in_their_output_are_two_in_json_and_one_in_text(
    tmp_path: Path,
) -> None:
    """Two paths of one read that pass a table at different outputs stay two hops of it in JSON,
    where the row a `where` keeps names no output; the text, which prints no output, has one."""
    program = """shape Order:
    id: Int
    amount: Int

source orders: Order = postgres.table("shop.orders")

table pair:
    from orders
    where amount > 0
    select:
        id
        key = id

query both:
    union all:
        from pair
        from pair

query later:
    let x:
        union all:
            from pair
            from pair
    from x
    let t = id + key
    select:
        s = t
"""
    root = str(_project(tmp_path, {"main.pietto": program}))
    code, document = _json("--project", root)
    assert code == 0
    both = next(item for item in document["relations"] if item["name"] == "both")
    assert [
        (row["role"], [hop["output"] for hop in row["hops"]]) for row in both["rows"]
    ] == [("filter", [None]), ("set_branch", ["id", "key"])] * 2
    code, out, _ = _run("explain", "--lineage", "--project", root)
    assert code == 0
    assert (
        "  s <- computed: orders.id via let t, relation_let x, upstream pair, "
        "upstream pair, relation_let x\n"
    ) in out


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
        "physical": None,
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
        "physical": None,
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


@pytest.mark.parametrize("schema", [2, 4])
def test_a_check_block_changes_no_project_lineage(tmp_path: Path, schema: int) -> None:
    # A check may take the name of a source, which the lineage still finds.
    check = "\ncheck orders:\n    from orders\n    ensure amount > 0\n"
    answers = []
    for name, block in (("with", check), ("without", "")):
        root = tmp_path / name
        root.mkdir()
        if schema == 2:
            _project(
                root,
                {
                    "sources.pietto": SOURCES + EXPORTS + block,
                    "queries.pietto": IMPORTS + QUERIES + block,
                },
            )
        else:
            packages = tree(shop=SHOP + block, queries=PACKAGE_QUERIES + block)
            _write_package_tree(root, *packages)
        answers.append(
            [
                _run("explain", "--lineage", "--project", str(root), *options)
                for options in (
                    (),
                    ("--format", "json"),
                    ("--format", "openlineage"),
                    ("--uses", "orders.amount"),
                    ("--module", "queries.pietto"),
                )
            ]
        )
    checked, plain = answers
    assert [code for code, _, _ in checked] == [0] * 5
    assert checked == plain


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
        "physical": None,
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
    with pytest.raises(TypeError, match="emission_contract needs project"):
        lineage(single, emission_contract="contract.json")


def _int8(ordinal: int, name: str, column: str) -> dict[str, Any]:
    return {
        "ordinal": ordinal,
        "name": name,
        "column": column,
        "representation": {
            "storage": {"kind": "pg_int8"},
            "nullable": False,
            "domain": {"kind": "int_range", "min": "1", "max": "9"},
        },
    }


def _contract(
    module: str = "sources.pietto", premises: tuple[dict[str, Any], ...] = ()
) -> dict[str, Any]:
    """The physical columns of `orders`, one of them not mapped; `customers` is left out."""
    return {
        "format": "pietto.emission-contract.v1",
        "target": {"family": "postgres", "release": "18.7"},
        "sources": [
            {
                "selector": {"module": module, "kind": "source", "name": "orders"},
                "relation": {"namespace": "shop", "name": "order_lines"},
                "scan": "relation_rows",
                "fields": [_int8(0, "id", "line_id"), _int8(2, "amount", "cents")],
                "premises": [
                    {"key": "row_domain_matches", "scope": "source", "value": True}
                ],
            }
        ],
        "environment": list(premises),
    }


def _physical(document: dict[str, Any]) -> dict[str, Any]:
    """The physical column of each leaf of a document by its source field."""
    found: dict[str, Any] = {}

    def visit(value: Any) -> None:
        if isinstance(value, dict):
            if "physical" in value:
                name = f"{value['source']}.{value['field']}"
                assert found.setdefault(name, value["physical"]) == value["physical"]
            for item in value.values():
                visit(item)
        elif isinstance(value, list):
            for item in value:
                visit(item)

    visit(document)
    return found


CENTS = {"namespace": "shop", "relation": "order_lines", "column": "cents"}


def test_an_emission_contract_names_the_physical_columns(tmp_path: Path) -> None:
    root = _project(
        tmp_path,
        {
            "sources.pietto": SOURCES + EXPORTS,
            "queries.pietto": IMPORTS + QUERIES,
            "contract.json": json.dumps(_contract()),
        },
    )
    plain, mapped = ("--project", str(root)), ("--emission-contract", "contract.json")
    _, without = _json(*plain)
    code, document = _json(*plain, *mapped)
    assert code == 0
    # A field or source that the contract does not map has no physical column.
    assert _physical(document) == {
        "orders.amount": CENTS,
        "orders.customer_id": None,
        "customers.id": None,
        "customers.region": None,
    }
    assert set(_physical(without).values()) == {None}
    # The names are all it changes.
    dumped = json.dumps(document, sort_keys=True)
    assert dumped.replace(json.dumps(CENTS, sort_keys=True), "null") == json.dumps(
        without, sort_keys=True
    )
    code, uses = _json(*plain, *mapped, "--uses", "orders.amount")
    assert (code, uses["uses"]["physical"]) == (0, CENTS)
    assert lineage(project=root, emission_contract="contract.json") == (
        json.dumps(document, separators=(",", ":"), sort_keys=True) + "\n"
    ).encode("ascii")

    code, text, err = _run("explain", "--lineage", *plain, *mapped)
    assert (code, err) == (0, "")
    assert (
        "  sales <- aggregate(sum): sources.pietto/orders.amount"
        " [shop.order_lines.cents]\n"
    ) in text
    assert "customers.region [" not in text

    code, out, _ = _run(
        "explain", "--lineage", *plain, *mapped, "--format", "openlineage"
    )
    fields = json.loads(out)[0]["facets"]["columnLineage"]["fields"]
    names = [
        (item["namespace"], item["name"], item["field"])
        for name in ("sales", "region")
        for item in fields[name]["inputFields"]
    ]
    assert (code, names) == (
        0,
        [
            ("postgres", "shop.order_lines", "cents"),
            ("pietto", "sources.pietto/customers", "region"),
        ],
    )


@pytest.mark.parametrize("target", ["postgres", "mysql", "duckdb", "sqlite"])
def test_the_contract_of_every_target_names_its_columns(target: str) -> None:
    root = Path(__file__).parents[1] / "examples" / "projects" / target
    contract = json.loads(root.joinpath("contract.json").read_text(encoding="utf-8"))
    expected = {
        f"{source['selector']['name']}.{field['name']}": {
            "namespace": source["relation"]["namespace"],
            "relation": source["relation"]["name"],
            "column": field["column"],
        }
        for source in contract["sources"]
        for field in source["fields"]
    }
    code, document = _json(
        "--project", str(root), "--emission-contract", "contract.json"
    )
    found = _physical(document)
    assert code == 0 and found
    assert found.items() <= expected.items()


@pytest.mark.parametrize(
    ("target", "query", "field", "output"),
    [
        ("postgres", "order_totals", "qty", "total_cents"),
        ("mysql", "balances", "seq", "balance_cents"),
        ("duckdb", "wait_summary", "wait_minutes", "measured"),
        ("sqlite", "event_calendar", "id", "event_hour"),
    ],
)
def test_a_window_that_nothing_uses_changes_neither_lineage_nor_sql(
    tmp_path: Path, target: str, query: str, field: str, output: str
) -> None:
    """`check` takes any name in such a window, so the lineage has to take it too."""
    example = Path(__file__).parents[1] / "examples" / "projects" / target
    files = {path.name: path.read_text(encoding="utf-8") for path in example.iterdir()}

    def results(name: str, windows: str) -> tuple[str, str, list[Any]]:
        head, start, rest = files["main.pietto"].partition("    from ")
        source, line, rest = rest.partition("\n")
        root = tmp_path / name
        root.mkdir()
        text = head + start + source + line + windows + rest
        _project(root, {**files, "main.pietto": text})
        emitted = compile_sql(
            root,
            module="main.pietto",
            kind="query",
            name=query,
            dialect=target,
            emission_contract="contract.json",
        )
        assert emitted.status == "VERIFIED", emitted.document
        _, text, _ = _run("explain", "--lineage", "--project", str(root))
        _, document = _json("--project", str(root))
        reads = [
            [(read["id"], read["target"]) for read in relation["reads"]]
            for relation in document["relations"]
        ]
        return json.loads(emitted.document)["sql"], text, reads

    without = results("none", "")
    for number, windows in enumerate(
        [
            "    let win = window(partition by nope)\n",
            f"    let win = window(partition by {field} order by nope desc)\n",
            f"    let one = window(partition by {field}, nope)\n"
            f"    let two = window one (order by {field}, nope)\n",
        ]
    ):
        assert results(str(number), windows) == without, windows
    # The document has the reads of a window whose names are known, as an output is over groups.
    for number, windows in enumerate(
        [
            f"    let win = window(order by {output})\n",
            "    let one = window(partition by nope)\n"
            f"    let two = window one (order by {field})\n",
        ]
    ):
        assert results(f"known{number}", windows)[:2] == without[:2], windows


def test_a_dependency_source_has_the_physical_column_of_its_module(
    tmp_path: Path,
) -> None:
    _write_package_tree(tmp_path, *tree())
    contract = _contract("deps/model/shop.pietto")
    for field, column in zip(contract["sources"][0]["fields"], (0, 2), strict=True):
        field["ordinal"] = column
    tmp_path.joinpath("contract.json").write_text(json.dumps(contract), "utf-8")
    code, document = _json(
        "--project", str(tmp_path), "--emission-contract", "contract.json"
    )
    assert code == 0, document["cli_errors"]
    assert _physical(document)["orders.amount"] == CENTS


def test_a_premise_of_one_statement_does_not_refuse_the_contract(
    tmp_path: Path,
) -> None:
    """An expression premise names a site of one statement's plan; the rest of it is checked."""
    root = _project(tmp_path, {"sources.pietto": SOURCES + "\n" + QUERIES})
    premise = {
        "key": "collation",
        "scope": {
            "kind": "expression",
            "source": {"module": "sources.pietto", "kind": "source", "name": "orders"},
            "site": {"kind": "expression_site", "position": 0},
            "context": {"kind": "block", "position": 0},
        },
        "value": "C",
    }
    contract = root / "contract.json"
    contract.write_text(json.dumps(_contract(premises=(premise,))), encoding="utf-8")
    arguments = ("--project", str(root), "--emission-contract", "contract.json")
    code, document = _json(*arguments)
    assert (code, _physical(document)["orders.amount"]) == (0, CENTS)
    contract.write_text(
        json.dumps(_contract(premises=({**premise, "value": 3},))), encoding="utf-8"
    )
    code, document = _json(*arguments)
    (error,) = document["cli_errors"]
    assert (code, error["path"]) == (2, "environment/0/value")
    # Two keys take no scope of one expression, whether its site is one or not.
    for key in ("row_domain_matches", "read_only_object"):
        flag = {**premise, "key": key, "value": True}
        contract.write_text(json.dumps(_contract(premises=(flag,))), encoding="utf-8")
        code, document = _json(*arguments)
        (error,) = document["cli_errors"]
        assert (code, error["kind"], error["path"]) == (
            *(2, "emission_contract_schema"),
            "environment/0/scope",
        )
        assert error in _emission_errors(arguments)


def test_a_line_break_in_a_physical_name_starts_no_line(tmp_path: Path) -> None:
    root = _project(tmp_path, {"sources.pietto": SOURCES + "\n" + QUERIES})
    names = {
        "namespace": "s\r",
        "name": "t]\n  fake <- identity: y [z",
        "column": "a\r\nb",
    }
    contract = _contract()
    (source,) = contract["sources"]
    source["relation"] = {key: names[key] for key in ("namespace", "name")}
    source["fields"][1]["column"] = names["column"]
    root.joinpath("contract.json").write_text(json.dumps(contract), encoding="utf-8")
    arguments = ("--project", str(root), "--emission-contract", "contract.json")
    _, document = _json(*arguments)
    assert _physical(document)["orders.amount"] == {
        "namespace": names["namespace"],
        "relation": names["name"],
        "column": names["column"],
    }
    amount = r"orders.amount [s\r.t]\n  fake <- identity: y [z.a\r\nb]"
    code, out, _ = _run("explain", "--lineage", *arguments)
    lines = out.split("\n")
    assert code == 0
    assert f"  sales <- aggregate(sum): {amount}" in lines
    # The header, one line for each output and the rows of both queries.
    assert len(lines) == 2 * 2 + 3 + 1
    code, out, _ = _run("explain", "--lineage", *arguments, "--uses", "orders.amount")
    assert (code, out.split("\n")[0]) == (0, f"uses sources.pietto/{amount}")


def _emission_errors(arguments: tuple[str, ...]) -> list[dict[str, Any]]:
    """The errors of `emit-sql` for the same project and contract."""
    selectors = ("--module", "sources.pietto", "--kind", "query", "--name")
    _, out, _ = _run(
        *("emit-sql", *arguments, *selectors, "region_sales"),
        *("--dialect", "postgres", "--format", "json"),
    )
    return [
        {key: error[key] for key in ("kind", "message", "path")}
        for error in json.loads(out)["cli_errors"]
    ]


def test_a_contract_that_emission_rejects_is_rejected(tmp_path: Path) -> None:
    root = _project(tmp_path, {"sources.pietto": SOURCES + "\n" + QUERIES})
    good = _contract()
    (source,) = good["sources"]
    renamed = [{**source["fields"][0], "name": "nope"}]
    cases: dict[str, Any] = {
        "missing": None,
        "invalid": "{",
        "keys": {**good, "extra": 1},
        "family": {**good, "target": {"family": "oracle", "release": "23"}},
        "selector": {**good, "sources": [{**source, "selector": {}}]},
        "module": _contract("nope.pietto"),
        "scan": {**good, "sources": [{**source, "scan": "arrow_registration"}]},
        "field": {**good, "sources": [{**source, "fields": renamed}]},
    }
    for name, contract in cases.items():
        if contract is not None:
            text = contract if isinstance(contract, str) else json.dumps(contract)
            root.joinpath(f"{name}.json").write_text(text, encoding="utf-8")
        argument = ("--project", str(root), "--emission-contract", f"{name}.json")
        code, document = _json(*argument)
        assert (code, document["relations"], document["ok"]) == (2, None, False), name
        errors = _emission_errors(argument)
        assert errors, name
        assert document["cli_errors"] == errors, name
        code, out, err = _run("explain", "--lineage", *argument)
        assert (code, out) == (2, ""), name
        assert err.splitlines() == [
            f"project error: {error['kind']}: {error['message']}"
            + (f" (path: {error['path']})" if error["path"] else "")
            for error in errors
        ], name
    # Without a target there is no family to read the sources of; emission has the dialect.
    unread = {**good, "target": "postgres", "sources": [{**source, "scan": "nothing"}]}
    root.joinpath("unread.json").write_text(json.dumps(unread), encoding="utf-8")
    argument = ("--project", str(root), "--emission-contract", "unread.json")
    code, document = _json(*argument)
    errors = _emission_errors(argument)
    assert [error["path"] for error in errors] == ["target", "sources/0/scan"]
    assert (code, document["cli_errors"]) == (2, errors[:1])


def test_the_check_of_a_wide_chain_keeps_one_set_for_each_column(
    tmp_path: Path,
) -> None:
    """Each of 120 columns reads each of the level before, three times over: a lineage
    document has a value for each read and source field, two gigabytes of them."""
    width = range(120)
    columns = "".join(f"    c{at}: Int | None\n" for at in width)
    text = f'shape Row:\n{columns}\nsource r: Row = postgres.table("app.r")\n'
    reads = ", ".join(f"c{at}" for at in width)
    selected = "".join(f"        c{at} = coalesce(s, c{at})\n" for at in width)
    for kind, name, read in (
        ("table", "a", "r"),
        ("table", "b", "a"),
        ("query", "q", "b"),
    ):
        text += f"\n{kind} {name}:\n    from {read}\n    let s = coalesce({reads})\n"
        text += f"    select distinct:\n{selected}"
    example = Path(__file__).parents[1] / "examples" / "projects" / "postgres"
    contract = json.loads(example.joinpath("contract.json").read_text(encoding="utf-8"))
    source = contract["sources"][0]
    source["selector"] = {"module": "m.pietto", "kind": "source", "name": "r"}
    source["fields"] = [_int8(at, f"c{at}", f"c{at}") for at in width]
    for field in source["fields"]:
        field["representation"]["nullable"] = True
    contract["sources"] = [source]
    root = _project(tmp_path, {"m.pietto": text, "contract.json": json.dumps(contract)})
    program = (
        "import sys\n"
        "from pietto.cli import main\n"
        "code = main(sys.argv[2:])\n"
        "if sys.platform == 'linux':\n"
        "    status = open('/proc/self/status').read()\n"
        "    open(sys.argv[1], 'w').write(status.split('VmHWM:')[1].split()[0])\n"
        "sys.exit(code)\n"
    )
    output, high = tmp_path / "output.json", tmp_path / "peak"
    code, peak = run_child(
        [
            *(sys.executable, "-c", program, str(high)),
            *("emit-sql", "--project", str(root)),
            *("--module", "m.pietto", "--kind", "query", "--name", "q"),
            *("--dialect", "postgres", "--emission-contract", "contract.json"),
            *("--format", "json"),
        ],
        dict(os.environ),
        output,
    )
    if sys.platform == "linux":
        # The peak of `os.wait4` starts at the peak of the process that ran the child.
        peak = int(high.read_text(encoding="utf-8"))
    assert (code, json.loads(output.read_bytes())["status"]) == (0, "VERIFIED")
    assert peak is None or peak < 1024 * 1024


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

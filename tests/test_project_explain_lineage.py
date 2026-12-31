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
import _pietto_sql_check_project as checked
import _pietto_sql_measure_plans as merged
import _pietto_sql_measures as measures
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


@pytest.mark.parametrize("project", [False, True])
def test_lineage_traces_the_same_input_for_sums_and_nullable_reads(
    tmp_path: Path, project: bool
) -> None:
    source = (
        SOURCES.replace("amount: Int", "amount: Int | None")
        + """
model orders:
    revenue = sum(amount)

query totals:
    from orders
    group by customer_id
    select customer_id, paid = sum(amount), largest = max(amount)

query measured:
    from orders
    select revenue
"""
    )
    expected = {
        ("totals", "paid"): "non_null",
        ("totals", "largest"): "nullable",
        ("measured", "revenue"): "non_null",
    }
    if project:
        source += """
query balances:
    from customers
    left join totals on customers.id == totals.customer_id
    select customers.id, exposure = totals.paid
"""
        expected["balances", "exposure"] = "nullable"
        args = ["--project", str(_project(tmp_path, {"main.pietto": source}))]
    else:
        path = tmp_path / "main.pietto"
        path.write_text(source, encoding="utf-8")
        args = [str(path)]

    code, document = _json(*args)
    assert code == 0, document
    outputs = {
        (relation["name"], item["name"]): item
        for relation in document["relations"]
        for item in relation["outputs"]
    }
    code, stdout, _ = _run("explain", *args, "--format", "json")
    assert code == 0, stdout
    info = json.loads(stdout)
    relations = info["relations"] if project else info["metadata"]["relations"]
    columns = {
        (relation["name"], field["name"]): field
        for relation in relations
        for field in (
            relation["columns"] if project else relation["output_schema"]["fields"]
        )
    }
    for key, nullability in expected.items():
        assert _leaves(outputs[key]["values"]) == ["orders.amount"]
        assert "nullability" not in outputs[key]
        assert columns[key]["nullability"] == nullability


def test_file_and_project_lineage_agree_on_one_program(tmp_path: Path) -> None:
    # A check block is no relation, in a project as in a file.
    checks = """
check positive_amounts:
    from orders
    ensure amount > 0

check has_buyer:
    from orders
    ensure any(OrderCustomer(orders, c) for c in customers)
"""
    program = SOURCES + "\n" + QUERIES + checks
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
    for relation in project_document["relations"]:
        assert [(item["rule"], *item["proofs"]) for item in relation["premises"]] == [
            ("orders.customer_id.not_null", "read"),
            ("orders.amount.not_null", "read"),
            ("customers.id.not_null", "read"),
            ("customers.region.not_null", "read"),
            ("customers.customer_key", "fan_out"),
            ("has_buyer", "row_preservation"),
        ]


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


def test_premises_are_the_rules_that_the_check_of_a_relation_relies_on(
    tmp_path: Path,
) -> None:
    """Those that the SQL of the relation relies on, and those of the values it leaves out; a
    joined aggregate names the keys that its proof used (PIE-S2333)."""
    code, document = _json("--project", str(checked.relied(tmp_path, "postgres")))
    assert code == 0
    relies = checked.relies("postgres")
    # Their SQL reads no `mean`, and so has no use for the key that its proof relies on.
    for name in ("through", "regions", "regions_with_none"):
        relies[name] = relies["averages"]
    assert {
        relation["name"]: [
            (item["rule"], item["proofs"]) for item in relation["premises"]
        ]
        for relation in document["relations"]
    } == {name: list(rules.items()) for name, rules in relies.items()}
    assert {
        (item["module"], item["package"])
        for relation in document["relations"]
        for item in relation["premises"]
    } == {("data.pietto", None)}


def test_premises_name_the_module_and_package_of_their_rule(tmp_path: Path) -> None:
    """A dependency's keys and checks, and a check of the root over the dependency's sources, each
    of its own module, though two modules call theirs alike."""
    coverage = """
check has_buyer:
    from orders
    ensure any(OrderCustomer(orders, c) for c in customers)
"""
    model = (SOURCES + coverage + EXPORTS).encode()
    report = (
        IMPORTS.replace("sources.pietto", "package:example/model/model.pietto")
        + QUERIES
        + coverage
        # Another relation of the same name in its module.
        + "\ntable late:\n    from orders\n    where amount > 5\n    select id, customer_id\n"
    ).encode()
    other = (
        SOURCES + coverage + "\nquery mine:\n    from orders\n    select id\n"
    ).encode()
    _write_package_tree(
        tmp_path,
        _TreePackage("deps/model", "model", (("model.pietto", model),)),
        _TreePackage(
            ".",
            "shop",
            (("other.pietto", other), ("report.pietto", report)),
            ("deps/model",),
        ),
    )
    code, document = _json("--project", str(tmp_path))
    assert code == 0, document
    (sales,) = [
        item for item in document["relations"] if item["name"] == "region_sales"
    ]
    model_package = {"name": "model", "namespace": "example", "version": "1.0.0"}
    shop = {"name": "shop", "namespace": "example", "version": "1.0.0"}
    (key,) = [item for item in sales["premises"] if item["kind"] == "unique"]
    assert key == {
        "kind": "unique",
        "rule": "customers.customer_key",
        "module": "deps/model/model.pietto",
        "package": model_package,
        "subject": "customers",
        "fields": ["id"],
        "proofs": ["fan_out"],
    }
    checks = [
        (item["module"], item["package"], item["rule"], item["subject"], item["fields"])
        for item in sales["premises"]
        if item["kind"] == "check"
    ]
    assert checks == [
        (module, package, "has_buyer", "orders", ["customer_id"])
        for module, package in (
            ("deps/model/model.pietto", model_package),
            ("report.pietto", shop),
        )
    ]
    joins = [row["row_preservation"] for row in sales["rows"] if row["role"] == "join"]
    both = [{"module": module, "name": "has_buyer"} for module, *_ in checks]
    assert joins == [{"input": "orders", "checks": both}] * 2
    _, text, _ = _run("explain", "--lineage", "--project", str(tmp_path))
    assert (
        "join inner OrderCustomer (keeps orders by deps/model/model.pietto/has_buyer, "
        "has_buyer): deps/model/model.pietto/orders.customer_id;"
    ) in text
    assert "; has_buyer (row_preservation)\n" in text


def test_a_check_that_admits_none_covers_a_table_whose_field_is_never_none(
    tmp_path: Path,
) -> None:
    """In a project as in a file: the source has a None there, `sure` none and `unsure` still one."""
    sources = SOURCES.replace("customer_id: Int", "customer_id: Int | None")
    program = sources + "".join(
        f"""
table {name}:
    from orders
    select id, customer_id = {value}, amount

check {name}_buyer:
    from {name}
    ensure customer_id is None or any(OrderCustomer({name}, c) for c in customers)

query of_{name}:
    from {name}
    inner join customers on OrderCustomer({name}, customers)
    select x = {name}.id
"""
        for name, value in (
            ("sure", "coalesce(customer_id, 0)"),
            ("unsure", "customer_id"),
        )
    )
    single = tmp_path / "single.pietto"
    single.write_text(program, encoding="utf-8")
    root = tmp_path / "project"
    root.mkdir()
    _project(root, {"main.pietto": program})
    for module, arguments in (
        (None, (str(single),)),
        ("main.pietto", ("--project", str(root))),
    ):
        code, document = _json(*arguments)
        assert code == 0, document
        found = {
            relation["name"]: [
                row["row_preservation"]
                for row in relation["rows"]
                if row["role"] == "join"
            ]
            for relation in document["relations"]
        }
        checks = [{"module": module, "name": "sure_buyer"}]
        assert found["of_sure"] == [{"input": "sure", "checks": checks}] * 2
        assert found["of_unsure"] == [None] * 2


def _rules_of_the_sql(root: Path, module: str, name: str) -> list[tuple[Any, ...]]:
    """Each rule that `emit-sql --kind check` gives the statement of `name`, with its module and
    what for."""
    code, out, err = _run(
        *("emit-sql", "--project", str(root), "--module", module),
        *("--kind", "check", "--name", name, "--dialect", "postgres"),
        *("--emission-contract", "contract.json", "--format", "json"),
    )
    assert code == 0, out + err
    return [
        (rule["sources"][0]["module"], rule["name"], rule["roles"])
        for rule in json.loads(out)["checks"]
    ]


def _premises(relation: dict[str, Any]) -> list[tuple[Any, ...]]:
    return [
        (item["module"], item["rule"], item["proofs"]) for item in relation["premises"]
    ]


def test_an_unnested_collection_brings_the_fields_it_was_collected_from(
    tmp_path: Path,
) -> None:
    """An element's field names no source field, but its SQL relies on the same rules, there and in
    each relation that reads it."""
    program = """shape Order:
    id: Int
    parent_id: Int
    total: Int | None
    order_key = unique(id)

shape Parent:
    id: Int
    parent_key = unique(id)

source orders: Order = postgres.table("orders")

source parents: Parent = postgres.table("parents")

query with_orders:
    let recent:
        from orders
        where parent_id > 0
        select id, total
        order by id
    from parents
    select:
        id
        recent_orders = collect recent

query expanded:
    from with_orders
    let o = unnest(with_orders.recent_orders)
    cross join o
    select oid = o.id, total = o.total

query big_ones:
    from expanded
    where total > 10
    select s = sum(total)

query parents_alone:
    from with_orders
    select id
"""
    order = {"id": "Int", "parent_id": "Int", "total": "Int?"}
    checked.write(
        tmp_path,
        {"main.pietto": program},
        checked.contract(
            "postgres",
            checked.source("postgres", "main.pietto", "orders", order),
            checked.source("postgres", "main.pietto", "parents", {"id": "Int"}),
        ),
    )
    code, document = _json("--project", str(tmp_path))
    assert code == 0, document
    orders, parents = (
        [("main.pietto", f"{rule}.not_null", ["read"]) for rule in rules]
        for rules in (["orders.id", "orders.parent_id"], ["parents.id"])
    )
    orders.append(("main.pietto", "orders.order_key", ["collect_order"]))
    found = {item["name"]: _premises(item) for item in document["relations"]}
    assert found == {
        "with_orders": orders + parents,
        "expanded": orders,
        "big_ones": orders,
        "parents_alone": orders[-1:] + parents,
    }
    # The list decides how many rows `expanded` has. No other relation of it has such rows.
    rows = {
        item["name"]: [
            (row["role"], row.get("join_kind"), *_leaves([row])) for row in item["rows"]
        ]
        for item in document["relations"]
    }
    leaves = ["orders.id", "orders.total", "orders.parent_id"]
    unnested = [("join", "cross", leaf) for leaf in leaves]
    assert rows == {
        "with_orders": [],
        "expanded": unnested,
        "big_ones": unnested,
        "parents_alone": [],
    }
    (argument,) = {
        (row["location"]["line"], row["location"]["column"])
        for item in document["relations"]
        if item["name"] == "expanded"
        for row in item["rows"]
    }
    line = program.split("\n")[argument[0] - 1]
    assert line[argument[1] - 1 :] == "with_orders.recent_orders)"
    readers = json.loads(lineage(project=tmp_path, uses="orders.parent_id"))["readers"]
    assert [
        (reader["name"], reader["output"], reader["role"]) for reader in readers
    ] == [
        ("with_orders", "recent_orders", "filter"),
        ("expanded", None, "join"),
        ("big_ones", None, "join"),
    ]
    # Its SQL leaves the list out, and so has no use for the key that the list relies on.
    found["parents_alone"] = parents
    for name, premises in found.items():
        assert premises == _rules_of_the_sql(tmp_path, "main.pietto", name), name


def test_premises_follow_one_order_of_the_modules(tmp_path: Path) -> None:
    """The rules of the sources come in the order of the modules, as `--kind check` lists them, and
    not in that of their imports; so do the checks."""

    def shape(name: str) -> str:
        return (
            f"shape {name.title()}:\n    b: Int\n    a: Int\n    second = unique(a)\n"
            f"    first = unique(b)\n\nsource {name}: {name.title()} = "
            f'postgres.table("{name}")\n\n'
        )

    middle = (
        shape("bs")
        + shape("ds")
        + """relationship OnA(b: Bs, d: Ds):
    b.a == d.a

relationship OnB(b: Bs, d: Ds):
    b.b == d.b

check late:
    from bs
    ensure any(OnA(bs, d) for d in ds)

check early:
    from bs
    ensure any(OnA(bs, d) for d in ds)

export (
    source bs,
    source ds,
    relationship OnA,
    relationship OnB,
)
"""
    )
    modules = {
        # It imports the last module first, whose sources are so resolved before the others.
        "a.pietto": """from "z.pietto" import source zs
from "m.pietto" import source bs, source ds, relationship OnA, relationship OnB

check main:
    from bs
    ensure any(OnA(bs, d) for d in ds)

query q:
    let other = ds
    from bs
    inner join ds on OnA(bs, ds)
    inner join other on OnB(bs, other)
    inner join zs on zs.a == ds.b
    group by ds.b
    select n = ds.b, s = sum(bs.a)
""",
        "m.pietto": 'from "z.pietto" import source zs\n\n' + middle,
        "z.pietto": shape("zs") + "export source zs\n",
    }
    fields = {"b": "Int", "a": "Int"}
    checked.write(
        tmp_path,
        modules,
        checked.contract(
            "postgres",
            *(
                checked.source("postgres", module, name, fields)
                for module, name in (
                    ("m.pietto", "bs"),
                    ("m.pietto", "ds"),
                    ("z.pietto", "zs"),
                )
            ),
        ),
    )
    code, document = _json("--project", str(tmp_path))
    assert code == 0, document
    (relation,) = document["relations"]
    premises = _premises(relation)
    rules = _rules_of_the_sql(tmp_path, "a.pietto", "q")
    assert premises == rules + [
        ("a.pietto", "main", ["row_preservation"]),
        ("m.pietto", "late", ["row_preservation"]),
        ("m.pietto", "early", ["row_preservation"]),
    ]
    assert [module for module, *_ in rules] == ["m.pietto"] * 6 + ["z.pietto"] * 2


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


def test_the_text_of_a_reader_names_another_module_of_its_place(
    tmp_path: Path,
) -> None:
    """What a member of an imported model reads stands in the model's module."""
    model = (
        SOURCES
        + """
model orders:
    total = sum(amount)
    big = amount > 1000

query own:
    from orders
    select total = orders.total

export (model orders, source orders)
"""
    )
    reader = """from "model.pietto" import model orders

query flags:
    from orders
    where amount > 1
    select id, big = orders.big
"""
    _project(tmp_path, {"model.pietto": model, "report.pietto": reader})
    arguments = ("--project", str(tmp_path), "--uses", "orders.amount")
    code, out, err = _run("explain", "--lineage", *arguments)
    assert (code, err) == (0, "")

    def place(text: str, line: str) -> str:
        row = text.split("\n").index(line)
        return f"{row + 1}:{line.index('amount') + 1}"

    big = place(model, "    big = amount > 1000")
    assert out.splitlines() == [
        "uses model.pietto/orders.amount",
        f"model.pietto query own.total aggregate {place(model, '    total = sum(amount)')}",
        f"report.pietto query flags filter {place(reader, '    where amount > 1')}",
        f"report.pietto query flags.big computed model.pietto:{big}",
    ]


def test_a_check_block_changes_no_lineage_of_its_project(tmp_path: Path) -> None:
    check = "\ncheck positive:\n    from orders\n    ensure amount > 0\n"
    found = []
    for name, rule in (("without", ""), ("with", check)):
        root = tmp_path / name
        root.mkdir()
        _project(
            root,
            {
                "sources.pietto": SOURCES + EXPORTS + rule,
                "queries.pietto": IMPORTS + QUERIES + rule,
            },
        )
        found.append(
            [
                _json("--project", str(root)),
                _json("--project", str(root), "--uses", "orders.amount"),
            ]
        )
    assert [code for code, _ in found[0]] == [0, 0]
    assert found[1] == found[0]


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


def test_uses_resolves_the_source_before_checking_its_shape(tmp_path: Path) -> None:
    other = SOURCES.replace("amount: Int", "price: Int")
    root = _project(tmp_path, {"b.pietto": other, "a.pietto": SOURCES})
    args = ("--project", str(root), "--uses", "orders.amount")
    code, document = _json(*args)
    assert code == 2
    assert document["relations"] is None
    (error,) = document["cli_errors"]
    assert error["kind"] == "usage"
    assert "a.pietto, b.pietto" in error["message"] and "--module" in error["message"]
    assert json.loads(lineage(project=root, uses="orders.amount")) == document
    code, document = _json(*args, "--module", "a.pietto")
    assert (code, document["uses"]["module"]) == (0, "a.pietto")
    code, document = _json(*args, "--module", "b.pietto")
    assert (code, document["relations"]) == (2, None)
    assert "no source orders has a field amount" in document["cli_errors"][0]["message"]


def test_project_uses_requires_one_field_name(tmp_path: Path) -> None:
    root = _project(tmp_path, {"main.pietto": SOURCES})
    code, document = _json("--project", str(root), "--uses", "orders.id.more")
    assert (code, document["relations"]) == (2, None)
    (error,) = document["cli_errors"]
    assert error["kind"] == "usage" and "SOURCE.FIELD" in error["message"]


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

query handed:
    from expanded
    select order_id
"""
        },
    )
    code, document = _json("--project", str(tmp_path))
    assert code == 0
    collected, expanded, handed = document["relations"]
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
    # A reader of that output knows no more, and does not call it a literal.
    assert [item["values"] for item in handed["outputs"]] == [[]]


def test_a_def_named_unnest_is_an_ordinary_call(tmp_path: Path) -> None:
    source = """shape Order:
    id: Int

source orders: Order = postgres.table("orders")

def unnest(n: Int) -> Int:
    return -n

query q:
    from orders
    let o = unnest(orders.id)
    where o > 2
    select y = o
"""
    (tmp_path / "p").mkdir()
    root = _project(tmp_path / "p", {"main.pietto": source})
    file = tmp_path / "one.pietto"
    file.write_text(source)
    for where in (("--project", str(root)), (str(file),)):
        code, document = _json(*where)
        assert code == 0
        (relation,) = document["relations"]
        (value,) = relation["outputs"][0]["values"]
        assert (value["transform"], value["leaf"]["field"]) == ("computed", "id")
        assert [row["role"] for row in relation["rows"]] == ["filter"]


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
    # The header, one line for each output, the rows and the premises of both queries.
    assert len(lines) == 2 * 3 + 3 + 1
    code, out, _ = _run("explain", "--lineage", *arguments, "--uses", "orders.amount")
    assert (code, out.split("\n")[0]) == (0, f"uses sources.pietto/{amount}")


def _emission_errors(arguments: tuple[str, ...]) -> list[dict[str, Any]]:
    """The errors of `emit-sql` for the same project and contract. Only its command names a
    dialect, so the way to a first contract in the text of the other has none."""
    selectors = ("--module", "sources.pietto", "--kind", "query", "--name")
    _, out, _ = _run(
        *("emit-sql", *arguments, *selectors, "region_sales"),
        *("--dialect", "postgres", "--format", "json"),
    )
    out = out.replace("--dialect postgres", "--dialect DIALECT")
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
        recursive union {mode}:
            anchor seeds.id
            step edges.src, edges.dst
    from walk
    select vertex{suffix}
"""


@pytest.mark.parametrize(
    ("mode", "suffix"),
    (
        ("distinct", ""),
        ("distinct as distances", ", distance"),
        ("all limit 2", ", depth"),
        ("all limit 2 as paths", ", depth, path_0, path_1, path_2"),
        ("all limit 2 as distances", ", distance"),
    ),
)
def test_a_recursive_table_walk_reaches_its_anchor_and_steps(
    tmp_path: Path, mode: str, suffix: str
) -> None:
    source = WALK.format(mode=mode, suffix=suffix)
    _project(tmp_path, {"main.pietto": source})
    code, document = _json("--project", str(tmp_path))
    assert code == 0
    file_code, single = _json(str(tmp_path / "main.pietto"))
    assert file_code == 0
    assert _without_places(single["relations"]) == _without_places(
        document["relations"]
    )
    (reach,) = document["relations"]
    vertex, *rest = reach["outputs"]
    # One value per leaf, however many generated layers lead to it.
    assert [(v["transform"], *_leaves([v])) for v in vertex["values"]] == [
        ("rename", "seeds.id"),
        ("rename", "edges.dst"),
    ]
    # The generated layers of the walk are no hops: each path names the let written.
    assert {
        (hop["hop"], hop["name"]) for value in vertex["values"] for hop in value["hops"]
    } == {("relation_let", "walk")}
    if mode == "distinct":
        assert not rest
    elif mode.endswith("distances"):
        (distance,) = rest
        assert [v["transform"] for v in distance["values"]] == ["aggregate"]
        groups = [row for row in reach["rows"] if row["role"] == "group"]
        assert _leaves(groups) == ["seeds.id", "edges.dst"]
    else:
        depth, *path = rest
        assert [v["transform"] for v in depth["values"]] == ["literal"]
        if mode.endswith("paths"):
            assert [_leaves(field["values"]) for field in path] == [
                ["seeds.id"],
                ["edges.dst"],
                ["edges.dst"],
            ]
        else:
            assert not path
    if mode.startswith("distinct") or mode.endswith("distances"):
        branches = [row for row in reach["rows"] if row["role"] == "set_branch"]
        assert _leaves(branches) == ["seeds.id", "edges.dst", "edges.src"]
    else:
        joins = [row for row in reach["rows"] if row["role"] == "join"]
        assert _leaves(joins) == ["seeds.id", "edges.src", "edges.dst"]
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


COMPARED = """shape S:
    id: Int
    a: Int
    x: Int
    y: Int
    s_key = unique(id)

source s: S = postgres.table("s")

source t: S = postgres.table("t")

table ranked:
    from s
    select a, r = rank() window(partition by y order by x)

table plain:
    from t
    select a, r = y

table firsts:
    from s
    group by a
    select f = first(y, order by x, id)

query kept:
    from s
    select distinct a, r = rank() window(partition by y order by x)

query kept_firsts:
    from firsts
    select distinct f

query kept_plain:
    from s
    select distinct a

query both:
    union distinct ranked, plain

query common:
    intersect distinct ranked, plain

query rest:
    except all ranked, plain

query rest_of_plain:
    except distinct plain, ranked

query every:
    union all ranked, plain

table plain_f:
    from t
    select f = y

query rest_of_firsts:
    except distinct plain_f, firsts

query count_rest:
    from rest_of_firsts
    select n = count()

query count_kept:
    from kept
    select n = count()

query count_both:
    from both
    select n = count()

query count_every:
    from every
    select n = count()
"""


def test_what_orders_a_compared_output_decides_the_rows(tmp_path: Path) -> None:
    """`distinct` and each set operation but `union all` compare the values of a window and of an
    ordered aggregate. The fields that order these then decide how many rows there are."""
    _project(tmp_path, {"main.pietto": COMPARED})
    code, document = _json("--project", str(tmp_path))
    assert code == 0, document
    relations = {item["name"]: item for item in document["relations"]}
    found = {
        name: {(row["role"], *_leaves([row])) for row in item["rows"]}
        for name, item in relations.items()
    }
    window = {("window_partition", "s.y"), ("window_order", "s.x")}
    columns = {("set_branch", leaf) for leaf in ("s.a", "t.a", "t.y")}
    distinct = {("distinct", leaf) for leaf in ("s.a", "s.y", "s.x")}
    assert found["kept"] == distinct == found["count_kept"]
    # `firsts` groups by `a`, and its output has the order of its aggregate.
    assert found["kept_firsts"] == {
        ("group", "s.a"),
        *(("distinct", leaf) for leaf in ("s.y", "s.x", "s.id")),
    }
    assert found["kept_plain"] == {("distinct", "s.a")}
    for name in ("both", "common", "rest", "rest_of_plain", "count_both"):
        assert found[name] == columns | window, name
    # What orders the operand's aggregate is no column of it. It decides which rows are equal, as
    # for `select distinct`.
    assert found["rest_of_firsts"] == {
        ("group", "s.a"),
        *(("set_branch", leaf) for leaf in ("t.y", "s.y")),
        *(("distinct", leaf) for leaf in ("s.x", "s.id")),
    }
    assert found["count_rest"] == found["rest_of_firsts"]
    # A `union all` keeps every row of its operands, whatever the values are.
    assert found["every"] == columns == found["count_every"]
    # The output has these rows as before.
    for name in ("ranked", "kept", "both", "every"):
        rows = relations[name]["outputs"][1]["rows"]
        assert {(row["role"], *_leaves([row])) for row in rows} == window, name
    readers = json.loads(lineage(project=tmp_path, uses="s.x"))["readers"]
    names = {reader["name"] for reader in readers if reader["output"] is None}
    assert names == {
        *("kept", "kept_firsts", "both", "common", "rest", "rest_of_plain"),
        *("rest_of_firsts", "count_kept", "count_both", "count_rest"),
    }
    premises = {name: _premises(item) for name, item in relations.items()}
    assert ("main.pietto", "s.x.not_null", ["read"]) in premises["count_kept"]
    assert ("main.pietto", "s.x.not_null", ["read"]) not in premises["count_every"]
    # No value of a field that only orders reaches the rows, so OpenLineage has none as DIRECT.
    code, out, _ = _run(
        "explain", "--lineage", "--project", str(tmp_path), "--format", "openlineage"
    )
    assert code == 0
    kinds = {
        (facet["dataset"]["name"].rpartition("/")[2], item["field"]): [
            kind["type"] for kind in item["transformations"]
        ]
        for facet in json.loads(out)
        for item in facet["facets"]["columnLineage"]["dataset"]
        if item["name"] == "main.pietto/s"
    }
    for name in ("kept_firsts", "rest_of_firsts", "count_rest", "both"):
        assert kinds[name, "x"] == ["INDIRECT"], name
    assert kinds["rest_of_firsts", "y"] == ["DIRECT"]


def test_a_join_row_of_an_output_names_its_join(tmp_path: Path) -> None:
    program = (
        SOURCES
        + """
shape Share:
    id: Int
    total: Int | None

relationship Same(share: Share, order: Order): share.total == order.amount

check known_buyer:
    from orders
    ensure any(OrderCustomer(orders, c) for c in customers)

table sums:
    from orders
    let buyer = customers
    let late = customers
    inner join buyer on OrderCustomer(orders, buyer)
    left join late on late.id == buyer.id
    group by buyer.region
    select region = buyer.region, sales = sum(orders.amount)

query shares:
    let east:
        from orders
        let buyer = customers
        let late = customers
        inner join buyer on OrderCustomer(orders, buyer)
        left join late on late.id == buyer.id
        where buyer.region == "east"
        select sales = sum(orders.amount)
    from orders
    select id, total = scalar east.sales

query tested:
    from orders
    select:
        seen = any(s.sales == orders.id for s in sums)
        same = any(h.total == orders.id for h in handed)

query handed:
    from shares
    select total

query rest:
    except all handed, shares_only

table shares_only:
    from shares
    select total

query on_a_field:
    from orders
    left join shares on shares.total == orders.amount
    select orders.id

query on_a_call:
    from orders
    left join shares on Same(shares, orders)
    select orders.id

query calls:
    from shares
    left join orders on orders.id == shares.id
    select same = Same(shares, orders)

table bought:
    from orders
    let buyer = customers
    inner join buyer on OrderCustomer(orders, buyer)
    select orders.id, orders.amount, buyer_id = buyer.id

query lists:
    let mine:
        capture customers
        from bought
        where bought.buyer_id == customers.id
        select id
        order by bought.amount, id
    from customers
    select id, bought_ids = collect mine

query unnested:
    from lists
    let item = unnest(lists.bought_ids)
    cross join item
    select lists.id
"""
    )
    _project(tmp_path, {"main.pietto": program})
    code, document = _json("--project", str(tmp_path))
    assert code == 0, document
    relations = {item["name"]: item for item in document["relations"]}
    module = "main.pietto"
    call = {"module": module, "name": "OrderCustomer"}
    keeps = {"input": "orders", "checks": [{"module": module, "name": "known_buyer"}]}

    def joins(rows: list[dict[str, Any]]) -> list[tuple[Any, ...]]:
        members = ("join_kind", "relationship", "row_preservation")
        for row in rows:
            assert (row["role"] == "join") == all(name in row for name in members), row
        return [
            (*_leaves([row]), *(row[name] for name in members))
            for row in rows
            if row["role"] == "join"
        ]

    # Rows of one JOIN and one leaf are one row where they come in at one read.
    expected = [
        ("orders.customer_id", "inner", call, keeps),
        ("customers.id", "inner", call, keeps),
        ("customers.id", "left", None, None),
    ]
    assert joins(relations["sums"]["rows"]) == [*expected, expected[-1]]
    _, total = relations["shares"]["outputs"]
    assert joins(total["rows"]) == [*expected, expected[-1]]
    seen, same = relations["tested"]["outputs"]
    # What a test reads has the role of the test, and no JOIN of its own.
    for test in (seen, same):
        assert test["rows"] and joins(test["rows"]) == []
    (handed,) = relations["handed"]["outputs"]
    assert joins(handed["rows"]) == expected
    assert joins(relations["rest"]["rows"]) == expected * 2
    # A read of an ON, a call and an `unnest` decide the match of their own JOIN, whatever JOINs
    # stand behind the output that they read. Each leaf of one read is one row.
    behind = ("orders.amount", "orders.customer_id", "customers.id", "customers.region")
    same_order = {"module": module, "name": "Same"}
    for name, relationship in (("on_a_field", None), ("on_a_call", same_order)):
        found = joins(relations[name]["rows"])
        assert sorted(found, key=str) == sorted(
            ((leaf, "left", relationship, None) for leaf in (*behind, "orders.amount")),
            key=str,
        )
    # What a call reads outside a JOIN keeps the JOIN that it comes from.
    (same,) = relations["calls"]["outputs"]
    assert joins(same["rows"]) == expected
    # `amount` only orders the list.
    found = joins(relations["unnested"]["rows"])
    assert {leaf for leaf, *_ in found} == {*behind[:3], "orders.id"}
    assert {tuple(row) for _, *row in found} == {("cross", None, None)}


def test_a_read_that_also_tests_its_leaf_has_one_value(tmp_path: Path) -> None:
    program = (
        SOURCES
        + """
query flags:
    from orders
    let l = orders.amount > 1 or any(o.amount == orders.amount for o in orders)
    select flag = l
"""
    )
    _project(tmp_path, {"main.pietto": program})
    code, document = _json("--project", str(tmp_path))
    assert code == 0, document
    ((flag,),) = [item["outputs"] for item in document["relations"]]
    values = [(item["transform"], *_leaves([item])) for item in flag["values"]]
    assert values == [("computed", "orders.amount")]
    assert [hop["name"] for hop in flag["values"][0]["hops"]] == ["l"]


def test_each_read_of_a_relationship_body_stands_at_the_call_alone(
    tmp_path: Path,
) -> None:
    """The body reads `amount` twice, so the call has it twice. A read of what the call gave is
    one read, of a `let` as of an output."""
    program = (
        SOURCES
        + """
relationship Near(order: Order, customer: Customer):
    order.customer_id == customer.id and order.amount > customer.id and order.amount < 100

query called:
    from orders
    let buyer = customers
    left join buyer on buyer.id == orders.customer_id
    let near = Near(orders, buyer)
    where near or Near(orders, buyer)
    select here = Near(orders, buyer), there = near
    order by there

query sorted:
    let nearest:
        from orders
        let buyer = customers
        inner join buyer on Near(orders, buyer)
        select top = max(buyer.id)
    from orders
    select id, top = scalar nearest.top
    order by top
"""
    )
    _project(tmp_path, {"main.pietto": program})
    code, document = _json("--project", str(tmp_path))
    assert code == 0, document
    called, ordered = document["relations"]
    call = ["orders.customer_id", "customers.id", "orders.amount"]
    call += ["customers.id", "orders.amount"]
    here, there = called["outputs"]
    assert _leaves(here["values"]) == call
    assert _leaves(there["values"]) == call[:3]
    rows = {
        role: _leaves([row for row in called["rows"] if row["role"] == role])
        for role in ("filter", "order")
    }
    assert rows == {"filter": call[:3] + call, "order": call[:3]}
    _, top = ordered["outputs"]
    assert _leaves(top["values"]) == ["customers.id"]
    assert _leaves(top["rows"]) == call
    # The value of `top` comes over the hop of the read, the rows over a hop without one.
    found = [
        (*_leaves([row]), row["hops"][0]["read"] is None) for row in ordered["rows"]
    ]
    assert found == [("customers.id", False), *((leaf, True) for leaf in call[:3])]


def test_the_members_of_one_table_are_none_of_the_next(tmp_path: Path) -> None:
    """Each table reads the next one through 50 members, of the 64 that the check accepts. The
    first of them has its lineage and its SQL, wherever it stands."""
    members = "".join(f"    m{n} = m{n - 1}\n" for n in range(1, 50))
    tables = [
        f'source s{number}: Row = postgres.table("s{number}")\n\n'
        f"model s{number}:\n    next = {below} on s{number}.id == next.id\n"
        f"    m0 = next.a\n{members}\n"
        f"table t{number}:\n    from s{number}\n    select id, a = m49\n"
        for number, below in enumerate(("t1", "t2", "s2"))
    ]
    shape = "shape Row:\n    id: Int\n    a: Int\n    row_key = unique(id)\n"
    fields = {"id": "Int", "a": "Int"}
    contract = checked.contract(
        "postgres",
        *(checked.source("postgres", "main.pietto", f"s{n}", fields) for n in range(3)),
    )
    first = ("--module", "main.pietto", "--kind", "table", "--name", "t0")
    target = ("--dialect", "postgres", "--emission-contract", "contract.json")
    for order in (tables, tables[::-1]):
        root = checked.write(
            tmp_path, {"main.pietto": "\n".join([shape, *order])}, contract
        )
        code, document = _json("--project", str(root))
        assert code == 0, document
        found = {item["name"]: item["outputs"][1] for item in document["relations"]}
        assert {name: _leaves(item["values"]) for name, item in found.items()} == {
            name: ["s2.a"] for name in ("t0", "t1", "t2")
        }
        code, out, _ = _run("emit-sql", "--project", str(root), *first, *target)
        assert code == 0, out


@pytest.mark.parametrize("project", [False, True])
def test_a_named_window_has_the_lineage_of_one_that_stands_at_its_calls(
    tmp_path: Path, project: bool
) -> None:
    """Two calls use the window. Each name in it is one read, also a member and a field over a
    path."""
    model = """
model orders:
    buyer = customers on buyer.id == customer_id
    total = sum(amount)
    size = amount * 2

"""
    groups = "partition by total % 2 order by total desc, customer_id"
    rows = "partition by orders.buyer.region order by size desc, id"
    text = """query by_group:
    from orders
{groups_let}    group by customer_id
    select customer_id, r = rank() {groups}, n = row_number() {groups}

query by_row:
    from orders
{rows_let}    select id, r = rank() {rows}, n = row_number() {rows}
"""
    texts = {
        "named": text.format(
            groups_let=f"    let g = window({groups})\n",
            groups="window g",
            rows_let=f"    let w = window({rows})\n",
            rows="window w",
        ),
        "written": text.format(
            groups_let="",
            groups=f"window({groups})",
            rows_let="",
            rows=f"window({rows})",
        ),
    }
    found = {}
    for name, queries in texts.items():
        root = tmp_path / name
        root.mkdir()
        _project(root, {"main.pietto": SOURCES + model + queries})
        place = ("--project", str(root)) if project else (str(root / "main.pietto"),)
        code, document = _json(*place)
        assert code == 0, document["cli_errors"]
        found[name] = document["relations"]

    def meaning(relation: dict[str, Any]) -> list[Any]:
        entries = [relation["rows"]]
        for output in relation["outputs"]:
            entries += [output["values"], output["rows"]]
        return [
            [(item.get("role", item.get("transform")), item["leaf"]) for item in entry]
            for entry in entries
        ]

    assert [meaning(item) for item in found["named"]] == [
        meaning(item) for item in found["written"]
    ]
    reads = [
        [
            read["target"].get("name", read["target"].get("field"))
            for read in item["reads"]
        ]
        for item in found["named"]
    ]
    assert reads == [
        ["total", "total", "customer_id", "customer_id", "customer_id"],
        ["orders.buyer.region", "size", "id", "id"],
    ]


def test_a_constant_in_a_type_is_no_read(tmp_path: Path) -> None:
    program = """scale: Int = 2

shape Row:
    id: Int
    amount: Decimal(9, 2)

source rows: Row = postgres.table("app.rows")

query above(least: Decimal(9, scale)):
    from rows
    where amount > least
    select id

table fixed:
    values (x: Decimal(9, scale)):
        1.5

query local:
    let given:
        values (y: Decimal(9, scale)):
            1.5
    from given
    select y
"""
    root = str(_project(tmp_path, {"main.pietto": program}))
    code, document = _json("--project", root)
    assert code == 0, document["cli_errors"]
    reads = {
        item["name"]: [read["target"]["kind"] for read in item["reads"]]
        for item in document["relations"]
    }
    assert reads == {
        "above": ["source", "parameter", "source"],
        "fixed": [],
        "local": ["relation"],
    }
    code, document = _json("--project", root, "--uses", "rows.amount")
    assert [(item["name"], item["role"]) for item in document["readers"]] == [
        ("above", "filter")
    ]


@pytest.mark.parametrize("kind", ["upstream", "import", "package"])
def test_a_path_enters_a_table_as_a_join_of_the_query_does(
    tmp_path: Path, kind: str
) -> None:
    """The kind of a hop is seen from the query, also where the model is another module's."""
    base = (
        SOURCES
        + """
table few:
    from customers
    where id < 9
    select id, region

model orders:
    buyer = few on buyer.id == customer_id
    place = buyer.region

export model orders, table few
"""
    )
    query = """
query q:
    from orders
    left join few on few.id == orders.customer_id
    where orders.buyer.id > 2
    select a = orders.buyer.region, b = few.region, c = place
"""
    if kind == "package":
        module = "package:example/base/base.pietto"
        main = f'from "{module}" import model orders, table few\n{query}'
        _write_package_tree(
            tmp_path,
            _TreePackage("deps/base", "base", (("base.pietto", base.encode()),)),
            _TreePackage(
                ".", "root", (("main.pietto", main.encode()),), ("deps/base",)
            ),
        )
    elif kind == "import":
        main = f'from "base.pietto" import model orders, table few\n{query}'
        _project(tmp_path, {"base.pietto": base, "main.pietto": main})
    else:
        _project(tmp_path, {"main.pietto": base + query})
    code, document = _json("--project", str(tmp_path))
    assert code == 0, document["cli_errors"]
    relation = next(item for item in document["relations"] if item["name"] == "q")
    named = [read["target"].get("name") for read in relation["reads"]]
    by_path, by_join, by_member = (
        output["values"][0]["hops"][0]["read"] for output in relation["outputs"]
    )
    assert named[by_path] == "orders.buyer.region"
    assert relation["reads"][by_join]["target"]["output"] == "region"
    # The text of a member is in no relation's reads.
    assert by_member is None
    entries = [
        item
        for output in relation["outputs"]
        for item in output["values"] + output["rows"]
    ]
    hops = [hop for item in entries + relation["rows"] for hop in item["hops"]]
    assert {(hop["hop"], hop["name"]) for hop in hops} == {(kind, "few")}


def test_group_keys_follow_the_input_of_an_imported_model(tmp_path: Path) -> None:
    base = (
        SOURCES
        + """
model orders:
    paid = amount

export model orders
"""
    )
    main = """from "base.pietto" import model orders as shop

query grouped:
    from shop
    let other = shop
    inner join other on other.id == shop.id
    group by grouping sets((shop.paid, other.paid), (shop.amount))
    select n = count()

query reader:
    from grouped
    select n
"""
    _project(tmp_path, {"base.pietto": base, "main.pietto": main})
    code, document = _json("--project", str(tmp_path))
    assert code == 0, document
    both, first = ["shop.paid", "other.paid"], ["shop.paid"]
    grouped, reader = document["relations"]
    for relation in (grouped, reader):
        rows = [row for row in relation["rows"] if row["role"] == "group"]
        assert _leaves(rows) == ["orders.amount", "orders.amount"]
        assert [row["grouping_sets"] for row in rows] == [
            {"key": "shop.paid", "groups": [both, first], "totals": []},
            {"key": "other.paid", "groups": [both], "totals": [first]},
        ]
    code, uses = _json("--project", str(tmp_path), "--uses", "orders.amount")
    assert code == 0, uses
    assert [row["name"] for row in uses["readers"] if row.get("role") == "group"] == [
        "grouped",
        "grouped",
        "reader",
        "reader",
    ]


def test_group_keys_distinguish_paths_and_columns_with_the_same_leaf(
    tmp_path: Path,
) -> None:
    text = (
        SOURCES
        + """
model orders:
    leftside = orders on leftside.id == orders.customer_id
    rightside = orders on rightside.id == orders.amount
    paid = amount
    regional = leftside.paid
    bucket = amount + 1

table previous:
    from orders
    select x = amount, y = amount

model previous:
    value_x = x

query by_path:
    from orders
    group by grouping sets((regional, rightside.amount), (orders.leftside.amount))
    select n = count()

query calculated:
    from orders
    group by grouping sets((leftside.bucket, rightside.bucket), (orders.leftside.bucket))
    select n = count()

query projected:
    from previous
    group by grouping sets((value_x, y), (x))
    select n = count()
"""
    )
    _project(tmp_path, {"main.pietto": text})
    code, document = _json("--project", str(tmp_path))
    assert code == 0, document
    relations = {item["name"]: item for item in document["relations"]}
    for query, first, second in [
        ("by_path", "regional", "rightside.amount"),
        ("calculated", "leftside.bucket", "rightside.bucket"),
        ("projected", "value_x", "y"),
    ]:
        rows = [row for row in relations[query]["rows"] if row["role"] == "group"]
        assert _leaves(rows) == ["orders.amount", "orders.amount"]
        both = [first, second]
        assert [row["grouping_sets"] for row in rows] == [
            {"key": first, "groups": [both, [first]], "totals": []},
            {"key": second, "groups": [both], "totals": [[first]]},
        ]


def test_scalar_and_collect_keep_each_grouping_key_of_a_shared_field(
    tmp_path: Path,
) -> None:
    text = """shape Item:
    x: Int | None
    y: Int
    z: Int
source raw: Item = postgres.table("raw")

table pair:
    from raw
    let alpha = x + y
    let beta = x - z
    group by rollup(alpha, beta)
    select n = count(), b = beta, a = alpha, mask = grouping_id(alpha, beta)
    order by mask, a, b
    limit 1

query report:
    let stash:
        from pair
        select b, n, a, mask
        order by mask, a, b
    from raw
    select solo = scalar pair.n, children = collect stash

query readback:
    from report
    select:
        size = len(report.children)
        lone = solo
        seen = any(p.n == report.solo for p in pair)
"""
    _project(tmp_path, {"main.pietto": text})
    code, document = _json("--project", str(tmp_path))
    assert code == 0, document
    pair, report, readback = document["relations"]
    solo, children = report["outputs"]
    size, lone, seen = readback["outputs"]
    both, first = ["alpha", "beta"], ["alpha"]
    alpha = {"key": "alpha", "groups": [both, first], "totals": [[]]}
    beta = {"key": "beta", "groups": [both], "totals": [first, []]}
    for item in (pair, solo, children, size, lone):
        assert [
            (row["leaf"]["field"], row.get("grouping_sets"))
            for row in item["rows"]
            if row["role"] == "group"
        ] == [("x", alpha), ("y", alpha), ("x", beta), ("z", beta)]
    # The same rows decide existence here, so the grouping role no longer applies.
    assert seen["rows"]
    assert all(
        row["role"] == "exists" and "grouping_sets" not in row for row in seen["rows"]
    )
    uses = json.loads(lineage(project=tmp_path, uses="raw.x"))
    assert [
        reader["output"] for reader in uses["readers"] if reader.get("role") == "group"
    ] == [
        None,
        None,
        "solo",
        "solo",
        "children",
        "children",
        "size",
        "size",
        "lone",
        "lone",
    ]


def _of(name: str) -> str:
    """The models of the measure tests and the query `name` of theirs."""

    pairs = merged.PAIRS if name in merged.PAIRS else measures.PAIRS
    return merged.MODELS + "query q:\n" + pairs[name][0]


@pytest.mark.parametrize("name", [*merged.PAIRS, *measures.PAIRS])
def test_a_query_that_reads_measures_shows_the_plan_of_its_sql(
    tmp_path: Path, name: str
) -> None:
    """The member and the text line of `emit-sql`, in a project and in a file."""

    text = measures.schema("postgres") + _of(name)
    root = measures.write_project(tmp_path / "p", "postgres", {"main.pietto": text})
    file = str(root / "main.pietto")
    emit = ["emit-sql", "--project", str(root), "--module", "main.pietto"]
    emit += ["--kind", "query", "--name", "q", "--dialect", "postgres"]
    emit += ["--emission-contract", "contract.json"]
    emitted = json.loads(_run(*emit, "--format", "json")[1])
    written = json.loads(
        _run("emit-sql", file, "--dialect", "postgres", "--format", "json")[1]
    )
    lines = _run(*emit, "--format", "text")[1].splitlines()
    # Neither rows nor an aggregate of the query over a path are a measure.
    plans = {"m03": "merged", "m09": "direct", "rows": None, "many_side_key": None}
    if name in plans:
        assert emitted.get("measures", {}).get("plan") == plans[name]
    for command, expected in (
        (["--project", str(root)], emitted.get("measures")),
        ([file], written["artifacts"][-1].get("measures")),
    ):
        code, document = _json(*command)
        assert (code, document["ok"]) == (0, True), document
        [relation] = document["relations"]
        assert relation["name"] == "q"
        assert ("measures" in relation) == (expected is not None)
        assert relation.get("measures") == expected
        printed = [
            line.removeprefix("  ")
            for line in _run("explain", "--lineage", *command)[1].splitlines()
            if line.startswith("  measures: ")
        ]
        assert len(printed) == (expected is not None)
        if command[0] == "--project":
            assert printed == [line for line in lines if line.startswith("measures: ")]
        elif printed:
            assert json.loads(printed[0].removeprefix("measures: ")) == expected


def test_measures_stand_at_the_relation_that_reads_them(tmp_path: Path) -> None:
    """Two modules have a table of one name, and neither a reader of it nor one whose relation `let`
    reads a measure has the member."""

    table = "table totals:\n    from orders\n    group by {}\n    select:\n        {}\n"
    main = (
        'from "base.pietto" import model orders, table totals as daily\n\n'
        + table.format("o_custkey", "o_custkey\n        lines.line_count")
        + "\nquery reader:\n    from daily\n    select order_total\n"
        + "\nquery local:\n    let own:\n        from orders\n"
        + "        group by o_orderkey\n        select:\n            o_orderkey\n"
        + "            order_count\n\n    from own\n    select order_count\n"
    )
    base = measures.schema("postgres") + merged.MODELS
    base += table.format("o_orderpriority", "o_orderpriority\n        order_total")
    base += "\nexport model orders, table totals\n"
    files = {"base.pietto": base, "main.pietto": main}
    root = measures.write_project(tmp_path / "p", "postgres", files, "base.pietto")
    code, document = _json("--project", str(root))
    assert code == 0, document
    found = {
        (item["module"], item["name"]): [
            (read["member"]["module"], read["read"])
            for read in item["measures"]["outputs"]
        ]
        for item in document["relations"]
        if "measures" in item
    }
    assert found == {
        ("base.pietto", "totals"): [("base.pietto", "order_total")],
        ("main.pietto", "totals"): [("base.pietto", "lines.line_count")],
    }
    assert len(document["relations"]) == 4
    [alone] = [
        item
        for item in _json("--project", str(root), "--module", "base.pietto")[1][
            "relations"
        ]
    ]
    assert alone in document["relations"]
    code, uses = _json("--project", str(root), "--uses", "orders.o_totalprice")
    assert code == 0 and "measures" not in uses
    facets = _run(
        "explain", "--lineage", "--project", str(root), "--format", "openlineage"
    )
    assert "covers_groups" not in facets[1]


@pytest.mark.skipif(sys.platform != "linux", reason="a file name that is not UTF-8")
def test_measures_stand_in_a_module_whose_name_is_not_utf_8(tmp_path: Path) -> None:
    text = measures.schema("postgres") + _of("m03")
    root = measures.write_project(tmp_path / "p", "postgres", {"main.pietto": text})
    (root / "main.pietto").rename(root / os.fsdecode(b"m\xff.pietto"))
    code, document = _json("--project", str(root))
    [relation] = document["relations"]
    assert (code, relation["module"]) == (0, "m\udcff.pietto")
    lines = _run("explain", "--lineage", "--project", str(root))[1].splitlines()
    [line] = [line for line in lines if line.startswith("  measures: ")]
    assert "\\udcff" in line
    assert json.loads(line.removeprefix("  measures: ")) == relation["measures"]


def test_the_measures_of_a_query_name_no_target(tmp_path: Path) -> None:
    """The document has them whether or not a target writes such a query."""

    shown = []
    for target in measures.TARGETS:
        text = measures.schema(target) + _of("by_ship_mode")
        root = measures.write_project(tmp_path / target, target, {"main.pietto": text})
        code, document = _json(
            "--project", str(root), "--emission-contract", "contract.json"
        )
        assert code == 0, document
        [relation] = document["relations"]
        shown.append(relation["measures"])
    assert shown[0]["plan"] == "merged"
    assert shown == [shown[0]] * len(measures.TARGETS)


def test_explain_without_lineage_refuses_a_query_over_paths_once(
    tmp_path: Path,
) -> None:
    """However many private relations its measures take."""

    path = tmp_path / "query.pietto"
    for name in ("m03_orders", "m03", "by_ship_mode"):
        path.write_text(measures.schema("postgres") + _of(name), encoding="utf-8")
        code, out, _ = _run("explain", str(path), "--format", "json")
        [refusal] = json.loads(out)["diagnostics"]
        assert (code, refusal["code"]) == (1, "PIE-I1000")
        assert "explain --lineage" in refusal["message"]

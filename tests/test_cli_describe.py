"""`pietto describe` lists the models of a file or project, `pietto.catalog.v1`:
each path with the key that proves its cardinality, each dimension and measure
with its type, and each measure with its grain."""

from __future__ import annotations

from pathlib import Path
import time
from typing import Any

import pytest

import _pietto_cli_public as cli
from _pietto_project_package import _TreePackage, _write_package_tree

SHAPES = """shape Customer:
    c_custkey: Int
    c_mktsegment: Text
    customer_key = unique(c_custkey)

shape Order:
    o_orderkey: Int
    o_custkey: Int
    o_totalprice: Decimal(15, 2)
    o_orderdate: Date
    o_orderpriority: Text | None
    order_key = unique(o_orderkey)

shape Line:
    l_orderkey: Int
    l_linenumber: Int
    l_extendedprice: Decimal(15, 2)
    l_discount: Decimal(15, 2)
    line_key = unique(l_orderkey, l_linenumber)

"""
SOURCES = """source customer: Customer = postgres.table("customer")
source orders: Order = postgres.table("orders")
source lineitem: Line = postgres.table("lineitem")

"""
RELATIONSHIPS = """relationship LineOrder(l: Line, o: Order):
    l.l_orderkey == o.o_orderkey

relationship OrderCustomer(o: Order, c: Customer):
    o.o_custkey == c.c_custkey

"""
MODELS = """model orders:
    customer = customer on OrderCustomer(orders, customer)
    lines = lineitem on LineOrder(lines, orders)
    order_month = date_trunc("month",o_orderdate)
    segment = customer.c_mktsegment
    order_count = count()
    order_total = sum(o_totalprice)
    avg_order = order_total / order_count
    urgent_total = sum(
        o_totalprice  # the whole order
        if o_orderpriority == "1-URGENT"
        else 0
    )
    per_order = lines.revenue / order_count
    any_urgent = any(o.o_orderpriority == "1-URGENT" for o in group)
    oldest = first(o_orderkey, order by o_orderkey)
    oldest_again = oldest

model lineitem:
    order = orders on LineOrder(lineitem, order)
    revenue = sum(l_extendedprice * (1 - l_discount))
"""
BASE = (
    "export shape Customer, shape Order, shape Line\n"
    "export source customer, source orders, source lineitem\n"
    "export relationship LineOrder, relationship OrderCustomer\n\n"
    + SHAPES
    + SOURCES
    + RELATIONSHIPS
)
MODEL = (
    'from "base.pietto" import source customer, source orders, source lineitem\n'
    'from "base.pietto" import relationship LineOrder, relationship OrderCustomer\n\n'
    + MODELS
    + "\nexport model orders\n"
)
FILES = {"base.pietto": BASE, "model.pietto": MODEL}

ORDER_KEY = {"name": "order_key", "fields": ["o_orderkey"]}
LINE_KEY = {"name": "line_key", "fields": ["l_orderkey", "l_linenumber"]}


def _describe(root: Path, files: dict[str, str], *selectors: str) -> cli.Run:
    (root / "pietto.toml").write_text(cli.PROJECT_CONFIG)
    for name, text in files.items():
        (root / name).write_text(text)
    return cli.run(
        "describe", "--project", ".", *selectors, "--format", "json", cwd=root
    )


def _members(model: dict[str, Any]) -> dict[str, dict[str, Any]]:
    return {member["name"]: member for member in model["members"]}


@pytest.mark.parametrize("project", [True, False])
def test_a_catalog_names_every_proof_type_and_grain(
    tmp_path: Path, project: bool
) -> None:
    if project:
        run, base, module = _describe(tmp_path, FILES), "base.pietto", "model.pietto"
    else:
        cli.source(tmp_path, SHAPES + SOURCES + RELATIONSHIPS + MODELS)
        run, base, module = (
            cli.run("describe", "main.pietto", "--format", "json", cwd=tmp_path),
            None,
            None,
        )
    assert (run.code, run.err) == (0, b"")
    document = run.json
    assert list(document) == [
        "format",
        "status",
        "models",
        "diagnostics",
        "cli_errors",
    ]
    assert (document["format"], document["status"]) == ("pietto.catalog.v1", "ok")
    orders, lines = document["models"]

    def source(name: str) -> dict[str, Any]:
        return {"module": base, "kind": "source", "name": name}

    assert (orders["module"], orders["name"], lines["name"]) == (
        module,
        "orders",
        "lineitem",
    )
    assert (orders["exported"], lines["exported"]) == (project, False)
    assert orders["relation"] == source("orders")
    assert orders["keys"] == [ORDER_KEY | {"strict": True}]
    assert lines["keys"] == [LINE_KEY | {"strict": True}]
    assert orders["fields"] == [
        {"name": "o_orderkey", "type": "Int", "nullable": False},
        {"name": "o_custkey", "type": "Int", "nullable": False},
        {"name": "o_totalprice", "type": "Decimal(15, 2)", "nullable": False},
        {"name": "o_orderdate", "type": "Date", "nullable": False},
        {"name": "o_orderpriority", "type": "Text", "nullable": True},
    ]

    members = _members(orders)
    assert list(members) == [
        "customer",
        "lines",
        "order_month",
        "segment",
        "order_count",
        "order_total",
        "avg_order",
        "urgent_total",
        "per_order",
        "any_urgent",
        "oldest",
        "oldest_again",
    ]
    for member in members.values():
        assert member.pop("location")["line"] > 0
    assert members["customer"] == {
        "kind": "path",
        "name": "customer",
        "target": source("customer"),
        "cardinality": "one",
        "proof": {"name": "customer_key", "fields": ["c_custkey"]},
        "reverse": "many",
        "reverse_proof": None,
    }
    assert members["lines"] == {
        "kind": "path",
        "name": "lines",
        "target": source("lineitem"),
        "cardinality": "many",
        "proof": None,
        "reverse": "one",
        "reverse_proof": ORDER_KEY,
    }
    assert members["order_month"] == {
        "kind": "dimension",
        "name": "order_month",
        "type": "Date",
        "nullable": False,
        "expression": 'date_trunc("month", o_orderdate)',
    }
    # A field read through a path may be None, whatever its shape says.
    assert (members["segment"]["type"], members["segment"]["nullable"]) == (
        "Text",
        True,
    )
    assert members["order_total"] == {
        "kind": "measure",
        "name": "order_total",
        "type": "Decimal(34, 2)",
        "nullable": False,
        "expression": "sum(o_totalprice)",
        "grain": {"relation": source("orders"), "key": ORDER_KEY},
        "aggregate": "sum",
        "empty": "0",
        "references": [],
    }
    empty = {
        name: (member["aggregate"], member["empty"])
        for name, member in members.items()
        if member["kind"] == "measure"
    }
    assert empty == {
        "order_count": ("count", "0"),
        "order_total": ("sum", "0"),
        "avg_order": (None, None),
        "urgent_total": ("sum", "0"),
        "per_order": (None, None),
        "any_urgent": ("any", "false"),
        "oldest": ("first", None),
        "oldest_again": (None, None),
    }
    # No row gives a first one, and another name of a measure has its type.
    for name in ("oldest", "oldest_again"):
        assert (members[name]["type"], members[name]["nullable"]) == ("Int", True)
    # On one line and without its comment.
    assert members["urgent_total"]["expression"] == (
        'sum(o_totalprice if o_orderpriority == "1-URGENT" else 0)'
    )

    def read(model: str, name: str, *path: str) -> dict[str, Any]:
        return {"module": module, "model": model, "name": name, "path": list(path)}

    average, mixed = members["avg_order"], members["per_order"]
    # None where it divides by 0.
    assert (average["type"], average["nullable"], average["grain"]) == (
        "Decimal(38, 12)",
        True,
        {"relation": source("orders"), "key": ORDER_KEY},
    )
    assert average["references"] == [
        read("orders", "order_total"),
        read("orders", "order_count"),
    ]
    # Its two parts count the rows of two relations.
    assert mixed["grain"] is None
    assert mixed["references"] == [
        read("lineitem", "revenue", "lines"),
        read("orders", "order_count"),
    ]
    order = _members(lines)["order"]
    assert (order["proof"], order["reverse"]) == (ORDER_KEY, "many")


def test_the_text_form_prints_the_same_tree(tmp_path: Path) -> None:
    _describe(tmp_path, FILES)
    run = cli.run("describe", "--project", ".", "--model", "lineitem", cwd=tmp_path)
    assert (run.code, run.err) == (0, b"")
    assert run.text == (
        "model.pietto model lineitem: source lineitem (base.pietto)\n"
        "  key line_key(l_orderkey, l_linenumber)\n"
        "  field l_orderkey: Int\n"
        "  field l_linenumber: Int\n"
        "  field l_extendedprice: Decimal(15, 2)\n"
        "  field l_discount: Decimal(15, 2)\n"
        "  path order: source orders (base.pietto), one by order_key(o_orderkey); "
        "reverse many\n"
        "  measure revenue: Decimal(38, 4) = "
        "sum(l_extendedprice * (1 - l_discount)); "
        "grain lineitem by line_key(l_orderkey, l_linenumber)\n"
    )


@pytest.mark.parametrize("project", [False, True])
def test_a_rounded_average_has_the_type_of_its_column(
    tmp_path: Path, project: bool
) -> None:
    """A query rounds the exact average once, whatever the name through which a measure reads it."""

    models = """TAX: Decimal(3, 2) = 0.06

model orders:
    lines = lineitem on LineOrder(lines, orders)
    mean = avg(o_totalprice)
    cents = round(mean, 2)
    taxed = round(-(avg(o_totalprice) * TAX), 2)
    beside = round(mean * coalesce(max(o_totalprice), 1), 2)
    less = round(mean, 2) - 1
    tested = round(mean, 2) if count() > 1 else None
    of_lines = round(lines.mean_price * 0.9, 3)
    of_a_quotient = round(lines.per_line * 100, 1)
    two = round(mean / lines.mean_price, 2)
    own_two = round(mean / avg(o_totalprice), 2)

model lineitem:
    mean_price = avg(l_extendedprice)
    per_line = sum(l_extendedprice) / count()
"""
    text = SHAPES + SOURCES + RELATIONSHIPS + models
    if project:
        run = _describe(tmp_path, {"main.pietto": text})
    else:
        cli.source(tmp_path, text)
        run = cli.run("describe", "main.pietto", "--format", "json", cwd=tmp_path)
    assert run.code == 0, run.out
    members = _members(run.json["models"][0])
    names = ("mean", "cents", "taxed", "beside", "less", "tested", "of_lines")
    assert {name: members[name]["type"] for name in names} == {
        "mean": "Decimal(25, 12)",
        "cents": "Decimal(15, 2)",
        "taxed": "Decimal(17, 2)",
        "beside": "Decimal(29, 2)",
        "less": "Decimal(16, 2)",
        "tested": "Decimal(15, 2)",
        "of_lines": "Decimal(17, 3)",
    }
    # Only a second average is rounded before the `round` reads it.
    lines = text.split("\n")
    warned = [
        (item["code"], lines[item["location"]["line"] - 1].split()[0])
        for item in run.json["diagnostics"]
    ]
    assert warned == [("PIE-S2115", "two"), ("PIE-S2115", "own_two")]


@pytest.mark.parametrize("project", [False, True])
def test_a_measure_is_told_of_a_second_rounding_as_its_query_is(
    tmp_path: Path, project: bool
) -> None:
    """`max` gives a quotient as it is rounded already, whether a dimension or a table computes it.
    An average and a sum take the values as they are."""

    measures = {
        "of_a_dimension": "round(lines.mean_price * max(third), 2)",
        "of_a_field": "round(lines.mean_price * max(share), 2)",
        "of_a_measure": "round(lines.mean_price * top_share, 2)",
        "of_a_choice": "round(lines.mean_price * coalesce(min(share), 1), 2)",
        "of_a_path": "round(lines.mean_price * lines.top_part, 2)",
        "of_a_sum": "round(lines.mean_price * sum(share), 2)",
        "of_an_average": "round(avg(share) * 100, 2)",
        "of_cents": "round(lines.mean_price * max(cents), 2)",
    }
    models = """table priced:
    from orders
    select o_orderkey, amount = o_totalprice, share = o_totalprice / 3, cents = round(o_totalprice / 3, 2)

model priced:
    lines = lineitem on lines.l_orderkey == priced.o_orderkey
    third = amount / 3
    top_share = max(share)
"""
    models += "".join(f"    {name} = {value}\n" for name, value in measures.items())
    models += """
model lineitem:
    part = l_extendedprice / 3
    mean_price = avg(l_extendedprice)
    top_part = max(part)
"""
    for name in measures:
        models += (
            f"\nquery q_{name}:\n    from priced\n    select:\n        r = {name}\n"
        )
    text = SHAPES + SOURCES + RELATIONSHIPS + models
    if project:
        run = _describe(tmp_path, {"main.pietto": text})
    else:
        cli.source(tmp_path, text)
        run = cli.run("describe", "main.pietto", "--format", "json", cwd=tmp_path)
    assert run.code == 0, run.out
    lines = text.split("\n")
    told: dict[str, list[str]] = {"model": [], "queries": []}
    for item in run.json["diagnostics"]:
        assert item["code"] == "PIE-S2115"
        name, _, value = lines[item["location"]["line"] - 1].strip().partition(" = ")
        if name == "r":
            told["queries"].append(value)
        else:
            told["model"].append(name)
    twice = ["of_a_dimension", "of_a_field", "of_a_measure", "of_a_choice", "of_a_path"]
    assert told == {"model": twice, "queries": twice}


@pytest.mark.parametrize("project", [False, True])
def test_a_table_of_written_rows_is_a_table(tmp_path: Path, project: bool) -> None:
    text = """table states:
    values(id: Int, name: Text):
        1, "open"
        2, "paid"

model states:
    twin = states on twin.id == states.id
    state_count = count()
"""
    if project:
        run = _describe(tmp_path, {"main.pietto": text})
        shown = cli.run("describe", "--project", ".", cwd=tmp_path)
    else:
        cli.source(tmp_path, text)
        run = cli.run("describe", "main.pietto", "--format", "json", cwd=tmp_path)
        shown = cli.run("describe", "main.pietto", cwd=tmp_path)
    module = "main.pietto" if project else None
    table = {"module": module, "kind": "table", "name": "states"}
    [model] = run.json["models"]
    members = _members(model)
    assert (model["relation"], members["twin"]["target"]) == (table, table)
    assert members["state_count"]["grain"]["relation"] == table
    assert "model states: table states" in shown.text


@pytest.mark.parametrize("project", [False, True])
def test_source_keys_keep_declaration_order_and_query_keys_are_derived(
    tmp_path: Path, project: bool
) -> None:
    text = """shape Event:
    id: Int
    seq: Int
    ref: Int | None
    optional = unique(ref)
    pair = unique(seq, id)
    identity = unique(id)

source events: Event = postgres.table("events")

query copies:
    from events
    select:
        id
        seq

model events:
    n = count()

model copies:
    original = events on original.id == copies.id and original.seq == copies.seq
    n = count()
"""
    if project:
        run = _describe(tmp_path, {"main.pietto": text})
    else:
        cli.source(tmp_path, text)
        run = cli.run("describe", "main.pietto", "--format", "json", cwd=tmp_path)
    assert run.code == 0, run.out
    events, copies = run.json["models"]
    pair = {"name": "pair", "fields": ["seq", "id"]}
    assert events["keys"] == [
        {"name": "optional", "fields": ["ref"], "strict": False},
        pair | {"strict": True},
        {"name": "identity", "fields": ["id"], "strict": True},
    ]
    assert _members(events)["n"]["grain"]["key"] == pair
    derived = {"name": None, "fields": ["id"]}
    assert copies["keys"] == [derived | {"strict": True}]
    members = _members(copies)
    assert members["n"]["grain"]["key"] == derived
    assert members["original"]["proof"] == pair
    assert members["original"]["reverse_proof"] == derived


def test_a_path_tries_only_the_keys_that_its_condition_names(tmp_path: Path) -> None:
    """The last of four hundred keys. A proof for each of them took fifty times as long."""

    own = "    own = unique(id)\n"
    others = "".join(
        f"    k{n} = unique(id, a{n // 20}, b{n % 20})\n" for n in range(400)
    )
    fields = "".join(f"    {name}{n}: Int\n" for name in "ab" for n in range(20))

    def spent(keys: str) -> float:
        cli.source(
            tmp_path,
            f"shape Row:\n    id: Int\n{fields}{keys}\n"
            'source rows: Row = postgres.table("rows")\n\n'
            "model rows:\n    same = rows on same.id == rows.id\n",
        )
        start = time.process_time()
        run = cli.run("describe", "main.pietto", "--format", "json", cwd=tmp_path)
        took = time.process_time() - start
        [rows] = run.json["models"]
        same, key = _members(rows)["same"], {"name": "own", "fields": ["id"]}
        assert (same["proof"], same["reverse_proof"]) == (key, key)
        return took

    spent(own)
    # Windows counts this clock in steps of 1/64 s, so one run can read as 0.
    first = max(1 / 64, *(spent(own + others) for _ in range(3)))
    assert spent(others + own) < 10 * first


@pytest.mark.parametrize("project", [False, True])
def test_a_copy_under_a_condition_fills_the_key_that_it_copies(
    tmp_path: Path, project: bool
) -> None:
    text = (
        SHAPES
        + SOURCES
        + """table kept:
    from orders
    select:
        o_orderkey
        dear = o_orderkey if o_totalprice > 100 else None

model lineitem:
    order = kept on order.dear == lineitem.l_orderkey
"""
    )
    if project:
        run = _describe(tmp_path, {"main.pietto": text})
    else:
        cli.source(tmp_path, text)
        run = cli.run("describe", "main.pietto", "--format", "json", cwd=tmp_path)
    assert run.code == 0, run.out
    [lines] = run.json["models"]
    order = _members(lines)["order"]
    assert order["proof"] == {"name": None, "fields": ["o_orderkey"]}


def test_a_query_has_the_keys_that_the_check_derives(tmp_path: Path) -> None:
    grouped = """query per_customer:
    from orders
    group by o_custkey
    select:
        o_custkey
        spent = sum(o_totalprice)

model per_customer:
    buyer = customer on per_customer.o_custkey == buyer.c_custkey
    spenders = count()

model customer:
    totals = per_customer on totals.o_custkey == customer.c_custkey
"""
    cli.source(tmp_path, SHAPES + SOURCES + grouped)
    run = cli.run("describe", "main.pietto", "--format", "json", cwd=tmp_path)
    assert run.code == 0
    derived, customer = run.json["models"]
    # No declaration names it.
    key = {"name": None, "fields": ["o_custkey"]}
    assert derived["relation"]["kind"] == "query"
    assert derived["keys"] == [key | {"strict": True}]
    assert _members(derived)["spenders"]["grain"]["key"] == key
    totals = _members(customer)["totals"]
    assert (totals["cardinality"], totals["proof"]) == ("one", key)


@pytest.mark.parametrize("operator", ["==", ">="])
def test_an_expression_fills_the_key_of_a_path(tmp_path: Path, operator: str) -> None:
    cli.source(
        tmp_path,
        f"""shape Order:
    id: Int
    code: Text
    placed: Date
    fee: Decimal(10, 2)
    order_key = unique(id)

shape Rate:
    code: Text
    month: Date
    factor: Decimal(6, 4)
    rate_key = unique(code, month)

source orders: Order = postgres.table("orders")
source rates: Rate = postgres.table("rates")

model orders:
    rate = rates on rate.code == orders.code and rate.month {operator} date_trunc("month", placed)
    {"converted = sum(fee * rate.factor)" if operator == "==" else "fees = sum(fee)"}
""",
    )
    run = cli.run("describe", "main.pietto", "--format", "json", cwd=tmp_path)
    assert run.code == 0, run
    rate = _members(run.json["models"][0])["rate"]
    key = {"name": "rate_key", "fields": ["code", "month"]}
    one = operator == "=="
    assert (rate["cardinality"], rate["proof"]) == (
        ("one", key) if one else ("many", None)
    )


def test_an_import_under_another_name_keeps_what_is_declared(tmp_path: Path) -> None:
    base = """type Cents = Decimal(15, 2)

type Money = Cents

shape Order:
    id: Int
    amount: Money
    order_key = unique(id)

source orders: Order = postgres.table("orders")

table large:
    from orders
    where amount > 100
    select:
        id
        amount

export source orders, table large
"""
    model = """from "base.pietto" import source orders as sales, table large

model large:
    sale = sales on sale.id == large.id
    amount_sold = sale.amount

model sales:
    sold = sum(amount)
"""
    run = _describe(tmp_path, {"base.pietto": base, "model.pietto": model})
    assert run.code == 0, run.out
    large, sales = run.json["models"]
    declared = {"module": "base.pietto", "kind": "source", "name": "orders"}
    assert (sales["name"], sales["relation"]) == ("sales", declared)
    assert large["relation"] == declared | {"kind": "table", "name": "large"}
    # A type is what its aliases stand for.
    assert [field["type"] for field in sales["fields"]] == ["Int", "Decimal(15, 2)"]
    members = _members(large)
    key = {"name": "order_key", "fields": ["id"]}
    assert (members["sale"]["target"], members["sale"]["proof"]) == (declared, key)
    assert members["amount_sold"]["type"] == "Decimal(15, 2)"
    assert _members(sales)["sold"]["grain"] == {"relation": declared, "key": key}


@pytest.mark.parametrize(
    "selectors, expected",
    [
        ((), ["orders", "lineitem"]),
        (("--module", "model.pietto"), ["orders", "lineitem"]),
        (("--model", "orders"), ["orders"]),
        (("--module", "model.pietto", "--model", "lineitem"), ["lineitem"]),
    ],
)
def test_selectors_combine(
    tmp_path: Path, selectors: tuple[str, ...], expected: list[str]
) -> None:
    run = _describe(tmp_path, FILES, *selectors)
    assert run.code == 0
    assert [model["name"] for model in run.json["models"]] == expected


@pytest.mark.parametrize(
    "selectors",
    [
        ("--model", "order"),
        ("--module", "base.pietto"),
        ("--module", "missing.pietto"),
        ("--module", "base.pietto", "--model", "orders"),
    ],
)
def test_a_selector_without_a_match_is_an_error(
    tmp_path: Path, selectors: tuple[str, ...]
) -> None:
    files = FILES if "--model" in selectors else {"base.pietto": BASE}
    run = _describe(tmp_path, files, *selectors)
    assert (run.code, run.err) == (2, b"")
    assert run.json == {
        "format": "pietto.catalog.v1",
        "status": "error",
        "models": [],
        "diagnostics": [],
        "cli_errors": [
            {
                "kind": "catalog_selector",
                "message": "No model of the project matches --module and --model.",
                "path": None,
            }
        ],
    }
    text = cli.run("describe", "--project", ".", *selectors, cwd=tmp_path)
    assert (text.code, text.out) == (2, b"")
    assert text.err == (
        b"project error: catalog_selector: "
        b"No model of the project matches --module and --model.\n"
    )


@pytest.mark.parametrize("project", [True, False])
def test_an_input_without_models_has_an_empty_catalog(
    tmp_path: Path, project: bool
) -> None:
    run = _describe(tmp_path, {"base.pietto": BASE})
    if not project:
        run = cli.run("describe", "base.pietto", "--format", "json", cwd=tmp_path)
    assert (run.code, run.json["status"], run.json["models"]) == (0, "ok", [])


def test_an_error_in_any_module_lists_its_diagnostics_and_no_model(
    tmp_path: Path,
) -> None:
    broken = "query q:\n    from nowhere\n    select:\n        x\n"
    run = _describe(tmp_path, {"base.pietto": BASE, "broken.pietto": broken})
    check = cli.run("check", "--project", ".", "--format", "json", cwd=tmp_path)
    assert (run.code, check.code) == (1, 1)
    assert (run.json["status"], run.json["models"]) == ("error", [])
    assert run.json["diagnostics"] == check.json["diagnostics"] != []
    text = cli.run("describe", "--project", ".", cwd=tmp_path)
    assert (text.code, text.out) == (1, b"")
    assert text.err == cli.run("check", "--project", ".", cwd=tmp_path).err


# The first members of a chain, and one more, which reads the one before it twice.
CHAINS = {
    "dimension": ("    d0 = o_custkey\n", "    d{n} = d{m} + d{m}\n"),
    "measure": ("    d0 = sum(o_custkey)\n", "    d{n} = d{m} + d{m}\n"),
    "over a path": (
        "    up = orders on orders.o_custkey == up.o_orderkey\n    d0 = o_custkey\n",
        "    d{n} = up.d{m} + up.d{m}\n",
    ),
    "path": (
        "".join(
            f"    {p}0 = orders on orders.o_custkey == {p}0.o_orderkey\n" for p in "pr"
        ),
        "".join(
            f"    {p}{{n}} = orders on p{{m}}.o_custkey == {p}{{n}}.o_orderkey"
            f" and r{{m}}.o_custkey == {p}{{n}}.o_orderkey\n"
            for p in "pr"
        ),
    ),
}


@pytest.mark.parametrize("kind", [*CHAINS, "check"])
def test_a_member_is_not_walked_again_at_each_read(tmp_path: Path, kind: str) -> None:
    """The check refuses these models at once. A walk over their text that followed each read
    would take twice as long for each member more."""

    first, more = CHAINS.get(kind, CHAINS["dimension"])

    def spent(members: int) -> float:
        text = 'from "base.pietto" import source orders\n\nmodel orders:\n' + first
        text += "".join(more.format(n=n, m=n - 1) for n in range(1, members))
        if kind == "check":
            text += f"\ncheck deep:\n    from orders\n    ensure d{members - 1} > 0\n"
        start = time.process_time()
        run = _describe(tmp_path, {"base.pietto": BASE, "main.pietto": text})
        took = time.process_time() - start
        assert (run.code, run.json["models"]) == (1, [])
        return took

    spent(11)
    # Windows counts this clock in steps of 1/64 s, so one run can read as 0.
    assert spent(20) < 10 * max(1 / 64, spent(11))


def test_a_file_error_is_the_one_that_check_reports(tmp_path: Path) -> None:
    cli.source(tmp_path, "query q:\n    from nowhere\n    select:\n        x\n")
    run = cli.run("describe", "main.pietto", "--format", "json", cwd=tmp_path)
    check = cli.run("check", "main.pietto", "--format", "json", cwd=tmp_path)
    assert (run.code, run.json["status"]) == (1, "error")
    assert run.json["diagnostics"] == check.json["diagnostics"] != []


def test_an_unreadable_input_exits_2(tmp_path: Path) -> None:
    run = cli.run("describe", "none.pietto", "--format", "json", cwd=tmp_path)
    assert run.code == 2
    [error] = run.json["cli_errors"]
    assert (error["kind"], error["path"]) == ("file_read", "none.pietto")
    run = cli.run("describe", "--project", ".", "--format", "json", cwd=tmp_path)
    check = cli.run("check", "--project", ".", "--format", "json", cwd=tmp_path)
    assert (run.code, run.json["cli_errors"]) == (2, check.json["cli_errors"])


def test_a_name_that_a_project_cannot_use_is_its_only_error(tmp_path: Path) -> None:
    """The check stops there, and names no error of another module."""

    (tmp_path / "x.pietto").mkdir()
    caller = (
        'from "x.pietto" import def half\n'
        "def quarter(n: Int) -> Int: return half(half(n))\n"
    )
    files = {"broken.pietto": "table t: from\n", "caller.pietto": caller}
    run = _describe(tmp_path, files)
    check = cli.run("check", "--project", ".", "--format", "json", cwd=tmp_path)
    assert (run.code, run.json["cli_errors"]) == (2, check.json["cli_errors"])
    assert [error["path"] for error in check.json["cli_errors"]] == ["x.pietto"]
    assert run.json["diagnostics"] == check.json["diagnostics"] == []
    said = cli.run("check", "--project", ".", cwd=tmp_path)
    listed = ("migrate", "--since", "0.2.9", "--list", "--project", ".")
    for command in (("describe", "--project", "."), listed):
        assert cli.run(*command, cwd=tmp_path) == said


def test_a_directory_in_place_of_a_file_names_the_project_form(tmp_path: Path) -> None:
    (tmp_path / "pietto.toml").write_text(cli.PROJECT_CONFIG)
    run = cli.run("describe", ".", cwd=tmp_path)
    assert (run.code, run.out) == (2, b"")
    assert "pietto describe --project ." in run.err.decode()


def test_a_schema_1_project_lists_no_model(tmp_path: Path) -> None:
    text = SHAPES + SOURCES + "model orders:\n    order_count = count()\n"
    (tmp_path / "main.pietto").write_text(text)
    config = cli.PROJECT_CONFIG.replace("schema_version = 2", "schema_version = 1")
    (tmp_path / "pietto.toml").write_text(config)
    run = cli.run("describe", "--project", ".", "--format", "json", cwd=tmp_path)
    assert (run.code, run.json["models"]) == (1, [])
    assert [item["code"] for item in run.json["diagnostics"]] == ["PIE-S2901"]


@pytest.mark.parametrize("project", [True, False])
def test_a_field_has_its_type_as_it_is_written_or_found(
    tmp_path: Path, project: bool
) -> None:
    """A shape's own text, no alias, and the merged type of a set operation."""

    source = """type Label = Text(max=20)
type Code = Label
type Place = Address
type Home = Place

shape Address:
    city: Text

shape Row:
    id: Int
    at: Timestamp( tz = 'UTC' )
    code: Code
    label: Text(note="a (b)") | None
    price: Decimal(15, 2)
    place: Home
    short: Code(3)
    size: Int
    row_key = unique(id)

source rows: Row = postgres.table("rows")

shape More:
    price: Decimal(20, 2)
    size: Decimal(4, 1)

source more: More = postgres.table("more")

table prices:
    from rows
    select:
        price
        size

table both:
    union all prices, more

table either:
    union distinct prices, more

table less:
    except all prices, more

table left:
    from less
    select:
        price
        size

model rows:
    here = place
    known = code

model both:
    p = price

model either:
    p = price

model less:
    p = price

model left:
    p = price
"""
    run = _describe(tmp_path, {"model.pietto": source})
    if not project:
        run = cli.run("describe", "model.pietto", "--format", "json", cwd=tmp_path)
    assert (run.code, run.json["diagnostics"]) == (0, [])
    rows, *merged = run.json["models"]
    assert [(field["name"], field["type"]) for field in rows["fields"]] == [
        ("id", "Int"),
        ("at", 'Timestamp(tz="UTC")'),
        ("code", "Text(max=20)"),
        ("label", 'Text(note="a (b)")'),
        ("price", "Decimal(15, 2)"),
        ("place", "Address"),
        ("short", "Text(max=20)"),
        ("size", "Int"),
    ]
    # The check of a project gives no type to a value of a shape.
    here = None if project else "Address"
    assert [member["type"] for member in rows["members"]] == [here, "Text"]
    for model in merged:
        [price, size], [member] = model["fields"], model["members"]
        assert (price["type"], member["type"]) == ("Decimal(20, 2)",) * 2
        assert size["type"] == "Decimal(20, 1)"


def test_the_arguments_of_types_cost_no_parse(tmp_path: Path) -> None:
    """Fifty tables pass twenty fields on. A parse for each took ten times as long."""

    def spent(kind: str) -> float:
        fields = "".join(f"    c{n}: {kind}\n" for n in range(20))
        chosen = "".join(f"        c{n}\n" for n in range(20))
        text = f'shape Row:\n{fields}\nsource rows: Row = postgres.table("rows")\n'
        for n in range(50):
            text += f"\ntable t{n}:\n    from rows\n    select:\n{chosen}"
        text += "\nmodel rows:\n    n = count()\n"
        (tmp_path / "main.pietto").write_text(text)
        start = time.process_time()
        for _ in range(5):  # some clocks step by 1/64 s
            assert cli.run("describe", "main.pietto", cwd=tmp_path).code == 0
        return time.process_time() - start

    spent("Text")
    assert spent("Text(max=20)") < 3 * spent("Text")


def test_a_source_without_a_shape_has_no_declared_fields(tmp_path: Path) -> None:
    text = (
        'source events = postgres.table("events")\n\n'
        "query some:\n    from events\n    select:\n        amount\n\n"
        "model events:\n    n = count()\n    total = sum(amount)\n\n"
        "model some:\n    total = sum(amount) + 1\n"
    )
    cli.source(tmp_path, text)
    run = cli.run("describe", "main.pietto", "--format", "json", cwd=tmp_path)
    assert run.code == 0
    [model, _] = run.json["models"]
    assert (model["keys"], model["fields"]) == ([], None)
    total = _members(model)["total"]
    assert (total["type"], total["nullable"], total["empty"]) == (None, False, "0")
    text = cli.run("describe", "main.pietto", cwd=tmp_path).text
    assert "  fields: not declared\n" in text


@pytest.mark.parametrize(
    "arguments, message",
    [
        ((), "one of the arguments path --project is required"),
        (("a.pietto", "--project", "."), "not allowed with argument"),
        (("a.pietto", "--model", "m"), "--module and --model need --project"),
        (("a.pietto", "--module", "m"), "--module and --model need --project"),
        (("--project", ".", "--format", "yaml"), "invalid choice: 'yaml'"),
        (
            ("--project", ".", "--model", "a", "--model", "b"),
            "argument --model: option given more than once",
        ),
    ],
)
def test_usage_errors(tmp_path: Path, arguments: tuple[str, ...], message: str) -> None:
    run = cli.run("describe", *arguments, cwd=tmp_path)
    assert (run.code, run.out) == (2, b"")
    assert run.err.startswith(b"usage: pietto describe ")
    assert message in run.err.decode()


def test_a_package_tree_lists_the_models_of_its_root(tmp_path: Path) -> None:
    """A dependency's models are listed only where `--module` names their module."""
    base = _TreePackage(
        "deps/base",
        "base",
        tuple((name, text.encode()) for name, text in FILES.items()),
        (),
        "example",
    )
    model = """from "package:example/base/base.pietto" import source customer

model customer:
    customers = count()
"""
    root = _TreePackage(
        ".", "root", (("main.pietto", model.encode()),), ("deps/base",), "example"
    )
    _write_package_tree(tmp_path, base, root)

    def names(*selectors: str) -> list[str]:
        run = cli.run(
            "describe",
            "--project",
            ".",
            *selectors,
            "--format",
            "json",
            cwd=tmp_path,
        )
        assert run.code == 0, run.out
        return [model["name"] for model in run.json["models"]]

    assert names() == ["customer"]
    assert names("--module", "deps/base/model.pietto") == ["orders", "lineitem"]

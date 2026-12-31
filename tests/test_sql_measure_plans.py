"""The SQL of queries whose measures need SELECTs of their own (Q15): each is the SQL of the queries
that an author would write for it, in both modes."""

from __future__ import annotations

import json
import re
import sqlite3
from contextlib import closing
from pathlib import Path
from typing import Any

import pytest

from _pietto_sql_measure_plans import MODELS, PAIRS, twin
from _pietto_sql_measures import (
    KEY_ALONE,
    schema,
    write_keyed,
    write_project,
)
from pietto.cli import main

DETAIL = "measure_plan_not_admitted"
PLANNED = ("postgres", "mysql")


def _file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], text: str, target: str
) -> Any:
    path = tmp_path / "query.pietto"
    path.write_text(schema(target) + text, encoding="utf-8")
    main(["emit-sql", str(path), "--dialect", target, "--format", "json"])
    found = json.loads(capsys.readouterr().out)
    found["errors"] = [
        (item["code"], item["message"])
        for item in found["diagnostics"]
        if item["severity"] == "error"
    ]
    return found


def _project(
    root: Path, capsys: pytest.CaptureFixture[str], text: str, target: str = "postgres"
) -> Any:
    write_project(root, target, {"main.pietto": schema(target) + text})
    return _emitted(root, capsys, target)


def _emitted(root: Path, capsys: pytest.CaptureFixture[str], target: str) -> Any:
    main(
        ["emit-sql", "--project", str(root), "--module", "main.pietto"]
        + ["--kind", "query", "--name", "q", "--dialect", target]
        + ["--emission-contract", "contract.json", "--format", "json"]
    )
    return json.loads(capsys.readouterr().out)


def _model(name: str) -> str:
    return MODELS + "query q:\n" + PAIRS[name][0]


def _numbered(sql: str) -> str:
    """The statement of a file with each private query, and each of its columns, by its number: their
    names are the compiler's own."""

    sql = sql.replace("`", '"')
    columns: dict[str, dict[str, str]] = {}

    def body(text: str) -> str:
        for name, binding in re.findall(r'(?:FROM|JOIN) "([^"]+)" AS "([^"]+)"', text):
            if name not in columns:
                continue
            read = re.escape(f'"{binding}".') + '"([^"]+)"'
            text = re.sub(read, lambda found: columns[name][found[1]], text)
            text = text.replace(
                f'"{name}" AS "{binding}"', str(list(columns).index(name))
            )
        return text

    parts = re.split(r'^(?:WITH |\),\n)"([^"]+)" AS \(\n', sql, flags=re.MULTILINE)
    *queries, last = parts[2::2]
    last, final = last.split("\n)\n", 1)
    texts = []
    for number, (name, query) in enumerate(zip(parts[1::2], [*queries, last])):
        select, rest = body(query).split("\nFROM ", 1)
        shown = re.findall(r' AS "([^"]+)",?$', select, flags=re.MULTILINE)
        columns[name] = {own: f"{number}.{place}" for place, own in enumerate(shown)}
        select = re.sub(r' AS "[^"]+"(,?)$', r"\1", select, flags=re.MULTILINE)
        texts.append(f"{select}\nFROM {rest}")
    return "\n".join([*texts, body(final)])


@pytest.mark.parametrize("target", PLANNED)
@pytest.mark.parametrize("name", PAIRS)
def test_a_file_writes_the_queries_of_the_plan(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str, target: str
) -> None:
    over = _file(tmp_path, capsys, _model(name), target)
    written = _file(tmp_path, capsys, twin(name, "q"), target)
    assert over["errors"] == written["errors"] == []
    # The private relations are no artifact.
    assert [item["name"] for item in over["artifacts"]][-1] == "q"
    texts = [item["artifacts"][-1]["sql"] for item in (over, written)]
    assert _numbered(texts[0]) == _numbered(texts[1])


@pytest.mark.parametrize("target", (*PLANNED, "duckdb"))
@pytest.mark.parametrize("name", PAIRS)
def test_a_project_writes_the_queries_of_the_plan(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str, target: str
) -> None:
    over = _project(tmp_path / "a", capsys, _model(name), target)
    written = _project(tmp_path / "b", capsys, twin(name, "q"), target)
    assert over["status"] == written["status"] == "VERIFIED", over
    columns = [
        [(column["label"], column["logical_type"]) for column in found["columns"]]
        for found in (over, written)
    ]
    assert columns[0] == columns[1]
    # The tables of `air_orders` take their aliases in another order.
    texts = [
        re.sub(r'["`][met](?=\d+["`])', '"', found["sql"]) for found in (over, written)
    ]
    if name == "air_orders":
        texts = [re.sub(r'"\d+["`]', "", text) for text in texts]
    # DuckDB has a stage of its own for a test of the rows of a path, and none for the twin's test of
    # a relation; tests/test_execution_measures.py has the rows.
    if (name, target) != ("air_orders", "duckdb"):
        assert texts[0] == texts[1]
    assert over["measures"]["plan"] == "merged"


_KEYS = {
    "customer": {"name": "customer_key", "fields": ["c_custkey"]},
    "nation": {"name": "nation_key", "fields": ["n_nationkey"]},
    "orders": {"name": "order_key", "fields": ["o_orderkey"]},
}


def _anchor(relation: str, path: list[str]) -> dict[str, Any]:
    named = {"module": "main.pietto", "kind": "source", "name": relation}
    return {"binding": "orders", "path": path, "relation": named}


def _one(path: list[str]) -> dict[str, Any]:
    key = _KEYS[path[-1]]
    return {"from": "orders", "path": path, "cardinality": "one", "key": key}


_LINES = {"from": "orders", "path": ["lines"], "cardinality": "many", "key": None}


def test_the_measures_of_a_merged_plan(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    found = _project(tmp_path / "a", capsys, _model("m03"))["measures"]
    to_nation = [_one(["customer"]), _one(["customer", "nation"])]
    assert found["group_keys"] == ["n_name"] and found["totals"] == []
    assert found["branches"] == [
        {
            "branch": 0,
            "strategy": "direct",
            "anchor": _anchor("orders", []),
            "grain_key": None,
            "joins": to_nation,
            "reverse": [],
            "covers_groups": True,
        },
        {
            "branch": 1,
            "strategy": "grain",
            "anchor": _anchor("lineitem", ["lines"]),
            "grain_key": None,
            "joins": [*to_nation, _LINES],
            "reverse": [{"from": "orders", "path": ["lines"], "key": _KEYS["orders"]}],
            "covers_groups": False,
        },
    ]
    outputs = [
        (item["output"], item["branch"], item["empty"], item["additive"])
        for item in found["outputs"]
    ]
    assert outputs == [
        ("orders", 0, "0", True),
        ("order_total", 0, "0", True),
        ("line_quantity", 1, "0", True),
    ]

    found = _project(tmp_path / "b", capsys, _model("by_ship_mode"))["measures"]
    [direct, keys] = found["branches"]
    assert (direct["strategy"], direct["joins"]) == ("direct", [_LINES])
    assert (keys["strategy"], keys["grain_key"]) == ("distinct_keys", _KEYS["orders"])
    outputs = [
        (item["output"], item["branch"], item["additive"], item["overlap_keys"])
        for item in found["outputs"]
    ]
    assert outputs == [
        ("order_total", 1, False, ["mode"]),
        ("line_quantity", 0, True, []),
    ]

    found = _project(tmp_path / "c", capsys, _model("spine"))["measures"]
    strategies = [item["strategy"] for item in found["branches"]]
    assert strategies == ["spine", "grain", "grain"]


def test_a_reader_of_a_merged_plan_adds_each_group_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The groups stay a key of its rows, so a total over them repeats nothing."""

    over = _model("m03").replace("query q:", "table totals:")
    text = (
        over + "query q:\n    from totals\n    select:\n        s = sum(order_total)\n"
    )
    found = _file(tmp_path, capsys, text, "postgres")
    assert found["errors"] == []
    assert _project(tmp_path / "p", capsys, text)["status"] == "VERIFIED"


def test_a_measure_whose_rows_repeat_needs_a_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Each query has its refusal, and the warnings of the others stay. A field that a JOIN compares
    may be no key, as in that of the orders of one customer."""

    shapes = schema("postgres").replace("    order_key = unique(o_orderkey)\n", "")
    text = _model("by_ship_mode") + "\nquery r:\n" + PAIRS["peers"][0]
    text += "\ntable bare:\n    from orders\n    select:\n        o_orderkey\n        o_totalprice\n"
    text += "\nmodel bare:\n    lines = lineitem on lines.l_orderkey == o_orderkey\n"
    text += "    total = sum(o_totalprice)\n\nquery s:\n    from lineitem\n    let b = bare\n"
    text += "    left join b on b.o_orderkey == l_orderkey\n    group by l_shipmode\n"
    text += "    select:\n        l_shipmode\n        b.total\n"
    text += "\nquery both:\n    from orders\n    let l = lineitem\n"
    text += "    inner join l on l.l_orderkey == orders.o_orderkey\n"
    text += "    group by lines.l_shipmode, l.l_linenumber\n    select:\n        lines.l_shipmode\n"
    text += "        l.l_linenumber\n        max_total = orders.order_total\n"
    text += "\nquery warned:\n    from orders\n    let c = customer\n"
    text += '    left join c on OrderCustomer(orders, c)\n    where c.c_mktsegment == "AUTO"\n'
    text += "    select:\n        o_orderkey\n"
    root = write_project(
        tmp_path / "p", "postgres", {"main.pietto": shapes + text}, "main.pietto"
    )
    said = []
    for command in ([str(root / "main.pietto")], ["--project", str(root)]):
        assert main(["check", *command, "--format", "json"]) == 1
        found = json.loads(capsys.readouterr().out)["diagnostics"]
        lines = (shapes + text).splitlines()
        said.append(
            [
                (
                    item["code"],
                    lines[item["location"]["line"] - 1].strip(),
                    item["message"],
                )
                for item in found
            ]
        )
    assert sorted(said[0]) == sorted(said[1])
    refusals = {line: message for code, line, message in said[0] if code == "PIE-S2907"}
    needs = "needs a unique key of orders whose fields are never None: orders rows repeat in this query"
    declare = "declare one, such as orders_key = unique(o_orderkey) if every source with its shape has one row per"
    without = "or read the measure in a query without the JOIN that repeats them"
    assert refusals == {
        "order_total": f"Measure order_total {needs} (grouped by mode); {declare} o_orderkey, or"
        " read the measure in a query that does not group by mode",
        "orders.order_count": f"Measure orders.order_count {needs} (grouped by o_orderpriority);"
        f" declare one, {without}",
        "max_total = orders.order_total": f"Measure orders.order_total {needs} (grouped by"
        f" l_shipmode, l_linenumber); {declare} o_orderkey, {without} and without l_shipmode in"
        " `group by`",
        "b.total": "Measure b.total needs a unique key of bare whose fields are never None: bare"
        " rows repeat in this query (grouped by l_shipmode); read the measure in a query"
        " without the JOIN that repeats them",
    }
    codes = [code for code, _, _ in said[0]]
    assert codes.count("PIE-S2383") == 1 and set(codes) == {"PIE-S2907", "PIE-S2383"}


def _key_advice(tmp_path: Path, capsys: pytest.CaptureFixture[str], text: str) -> str:
    root = write_project(tmp_path / "p", "postgres", {"main.pietto": text})
    messages: list[str] = []
    for command in ([str(root / "main.pietto")], ["--project", str(root)]):
        assert main(["check", *command, "--format", "json"]) == 1
        found = json.loads(capsys.readouterr().out)["diagnostics"]
        [error] = [item for item in found if item["severity"] == "error"]
        assert error["code"] == "PIE-S2907"
        messages.append(error["message"])
    assert messages[0] == messages[1]
    return messages[0]


@pytest.mark.parametrize("join", [True, False])
def test_a_key_of_a_shared_shape_must_hold_for_both_sources(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], join: bool
) -> None:
    text = """shape Shared:
    k: Int
    m: Int
    v: Int

source o: Shared = postgres.table("o")
source l: Shared = postgres.table("l")

model o:
    lines = l on lines.k == o.k
    total = sum(v)

query q:
    from o
"""
    if join:
        text += "    inner join l on l.k == o.k\n"
    key = "l.m" if join else "lines.m"
    text += f"    group by {key}\n    select:\n        {key}\n        o.total\n"
    advice = _key_advice(tmp_path, capsys, text)
    assert "unique(k) if every source with its shape has one row per k" in advice


@pytest.mark.parametrize("join", [True, False])
@pytest.mark.parametrize("column", ["k", "id = k"])
def test_a_projected_table_can_only_suggest_an_existing_source_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], join: bool, column: str
) -> None:
    field = column.split()[0]
    text = f"""shape Shared:
    k: Int
    m: Int
    v: Int

source o: Shared = postgres.table("o")
source l: Shared = postgres.table("l")

table base:
    from o
    select:
        {column}
        m
        v

model base:
    lines = l on lines.k == base.{field}
    total = sum(v)

query q:
    from base
"""
    if join:
        text += f"    inner join l on l.k == base.{field}\n"
    key = "l.m" if join else "lines.m"
    text += f"    group by {key}\n    select:\n        {key}\n        base.total\n"
    advice = _key_advice(tmp_path, capsys, text)
    assert "needs a unique key of base whose fields are never None" in advice
    assert "; read the measure in a query" in advice
    assert "select a key" not in advice
    assert "such as" not in advice and "one row per" not in advice


@pytest.mark.parametrize("kind", ["table", "query"])
@pytest.mark.parametrize("join", [True, False])
def test_a_source_key_can_split_distinct_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], kind: str, join: bool
) -> None:
    """Two events with different ids can contribute just one amount to base."""

    text = f"""shape Events:
    id: Int
    k: Int
    v: Int
    tag: Int | None
    pk = unique(id)

source events: Events = postgres.table("events")

{kind} base:
    from events
    select distinct k, v, tag

model base:
    matches = events on matches.k == base.k
    amount = sum(v)

query q:
    from base
"""
    if join:
        text += "    inner join events on events.k == base.k\n"
    key = "events.tag" if join else "matches.tag"
    text += f"    group by {key}\n    select x = base.amount\n"
    advice = _key_advice(tmp_path, capsys, text)
    assert "needs a unique key of base whose fields are never None" in advice
    assert "select" not in advice and "declare" not in advice


def _orders_gap() -> str:
    shapes = schema("postgres").replace(
        "    line_key = unique(l_orderkey, l_linenumber)\n", ""
    )
    return shapes + MODELS.replace(
        "    order_count = count()",
        "    order_count = count()\n    gap = lines.line_count - order_count",
    )


def test_read_a_derived_measure_over_the_model_that_defines_the_measure(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = _orders_gap()
    text += "query q:\n    from orders\n"
    joined = "    inner join lineitem on LineOrder(lineitem, orders)\n"
    joined += "    group by lineitem.l_shipmode\n    select:\n        lineitem.l_shipmode\n        orders.gap\n"
    advice = _key_advice(tmp_path, capsys, text + joined)
    assert "needs a unique key of lineitem" in advice
    assert "read the measure in a query over orders" in advice
    root = write_project(
        tmp_path / "p",
        "postgres",
        {"main.pietto": text + "    select x = orders.gap\n"},
    )
    assert _emitted(root, capsys, "postgres")["status"] == "VERIFIED"
    assert main(["emit-sql", str(root / "main.pietto"), "--dialect", "postgres"]) == 0


@pytest.mark.parametrize(
    "via", ["rename", "re-export", "shadow", "hidden", "two names"]
)
@pytest.mark.parametrize("grouped", [False, True])
def test_suggest_only_a_visible_name_of_the_defining_model(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], via: str, grouped: bool
) -> None:
    models = _orders_gap().replace("    customer_count = count()", "    gap = count()")
    files = {
        "base.pietto": models
        + "export model orders\nexport model lineitem\nexport model customer\n",
    }
    imports = 'from "base.pietto" import model lineitem as items\n'
    if via in ("re-export", "two names"):
        files["middle.pietto"] = (
            'from "base.pietto" import model orders as old\nexport model old\n'
        )
        imports += 'from "middle.pietto" import model old as sales\n'
    elif via != "hidden":
        imports += 'from "base.pietto" import model orders as sales\n'
    if via == "two names":
        imports += 'from "base.pietto" import model orders as other\n'
    if via in ("shadow", "hidden"):
        imports += 'from "base.pietto" import model customer as orders\n'
    query = """query q:
    from sales
    inner join items on items.l_orderkey == sales.o_orderkey
    group by items.l_shipmode
    select x = sales.gap
"""
    if via == "hidden":
        query = """query q:
    from orders
    inner join items on items.l_orderkey == orders.c_custkey
    group by items.l_shipmode
    select x = orders.placed.gap
"""
    if not grouped:
        query = query.replace("    group by items.l_shipmode\n", "")
    files["main.pietto"] = imports + query
    root = write_project(tmp_path / "p", "postgres", files, "base.pietto")
    found = _emitted(root, capsys, "postgres")
    [error] = [d for d in found["diagnostics"] if d["severity"] == "error"]
    assert error["code"] == "PIE-S2907"
    if via in ("hidden", "two names"):
        assert "read the measure in" not in error["message"]
    else:
        if grouped:
            assert error["message"].endswith(
                "read the measure in a query over sales that does not group by l_shipmode"
            )
        else:
            assert error["message"].endswith("read the measure in a query over sales")
        (root / "main.pietto").write_text(
            imports + "query q:\n    from sales\n    select x = sales.gap\n",
            encoding="utf-8",
        )
        assert _emitted(root, capsys, "postgres")["status"] == "VERIFIED"


@pytest.mark.parametrize(
    "inputs",
    [
        "    from orders\n",
        "    from orders\n    inner join lineitem on LineOrder(lineitem, orders)\n"
        "    group by lineitem.l_shipmode\n",
        "    from lineitem\n    inner join orders on orders.o_custkey == 1\n"
        "    group by lineitem.l_shipmode\n",
    ],
    ids=["alone", "joined", "key fixed by the removed join"],
)
def test_no_query_over_the_same_model_when_its_own_path_repeats_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], inputs: str
) -> None:
    text = _orders_gap().replace(
        "order_key = unique(o_orderkey)", "order_key = unique(o_custkey)"
    )
    text += "query q:\n" + inputs + "    select x = orders.gap\n"
    advice = _key_advice(tmp_path, capsys, text)
    assert "needs a unique key of lineitem" in advice
    assert "read the measure in" not in advice


@pytest.mark.parametrize("join", ["inner", "left", "right", "full"])
@pytest.mark.parametrize("swapped", [False, True])
def test_keep_a_join_when_where_completes_a_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], join: str, swapped: bool
) -> None:
    shapes = schema("postgres").replace("    order_key = unique(o_orderkey)\n", "")
    text = shapes + MODELS + "query q:\n"
    if swapped:
        text += "    from lineitem\n"
        text += f"    {join} join orders on lineitem.l_orderkey == orders.o_orderkey\n"
        held = "    where lineitem.l_linenumber == 1\n"
        prefix = "orders."
    else:
        text += "    from orders\n    let b = lineitem\n"
        text += f"    {join} join b on b.l_orderkey == orders.o_orderkey\n"
        held = "    where b.l_linenumber == 1\n"
        prefix = ""
    key = f"{prefix}lines.l_shipmode"
    groups = (
        f"    group by {key}\n    select:\n        {key}\n        {prefix}order_count\n"
    )
    advice = _key_advice(tmp_path, capsys, text + held + groups)
    assert advice.endswith(
        "read the measure in a query that does not group by l_shipmode"
    )
    many = _key_advice(tmp_path, capsys, text + held.replace("==", ">=") + groups)
    assert "without the JOIN that repeats them and without l_shipmode" in many


def _composite_join(target: str, field: str) -> str:
    return f"""shape Orders:
    id: Int
    v: Int

shape Lines:
    o_id: {field}
    no: {field}
    mode: Text
    line_key = unique(o_id, no)

source o: Orders = {target}.table("o")
source l: Lines = {target}.table("l")

model o:
    total = sum(v)

query q:
    from o
    let b = l
    right join b on b.o_id == o.id"""


@pytest.mark.parametrize("nullable", [False, True])
def test_proving_one_match_on_a_composite_key_after_removing_the_group(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], nullable: bool
) -> None:
    field = "Int | None" if nullable else "Int"
    text = _composite_join("postgres", field) + "\n    where b.no == 1"
    select = "\n    select x = o.total\n"
    if nullable:
        assert "needs a unique key of o" in _key_advice(tmp_path, capsys, text + select)
        text += " and b.o_id is not None"
    root = write_project(tmp_path / "p", "postgres", {"main.pietto": text + select})
    for command in ([str(root / "main.pietto")], ["--project", str(root)]):
        assert main(["check", *command, "--format", "json"]) == 0
        capsys.readouterr()


def test_a_nullable_key_can_keep_unmatched_lines(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = (
        _composite_join("sqlite", "Int | None")
        + " and b.no == 1\n    where b.no == 1\n"
    )
    groups = "    group by b.mode\n    select:\n        b.mode\n        x = o.total\n"
    count = "    select:\n        x = o.total\n        n = count()\n"
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("CREATE TABLE o (id INTEGER, v INTEGER)")
        db.execute(
            "CREATE TABLE l (o_id INTEGER, no INTEGER, mode TEXT, UNIQUE(o_id, no))"
        )
        db.execute("INSERT INTO o VALUES (1, -2)")
        db.execute(
            "INSERT INTO l VALUES (1, 1, 'a'), (1, 2, 'b'), (3, 1, 'u'), "
            "(NULL, 1, 'x'), (NULL, 1, 'x')"
        )
        for body, expected in (
            (groups, [("a", -2), ("u", 0), ("x", 0)]),
            (count, [(-2, 4)]),
        ):
            found = _file(tmp_path, capsys, text + body, "sqlite")
            assert found["errors"] == []
            [artifact] = found["artifacts"]
            assert sorted(db.execute(artifact["sql"])) == expected


# name: (the clauses of a table of one row, the field that names it in a plan, its declared key).
ONE_ROW = {
    "a limit": (
        "    select:\n        o_orderkey\n        o_totalprice\n"
        "    order by o_orderkey\n    limit 1\n",
        "o_orderkey",
        None,
    ),
    "a key held to a value": (
        "    where o_orderkey == 5\n    select:\n        o_totalprice\n        o_orderkey\n",
        "o_totalprice",
        "orders.order_key",
    ),
    "one group": (
        "    select:\n        latest = max(o_orderdate)\n        o_orderkey = count()\n"
        "        o_totalprice = count_distinct(o_custkey)\n",
        "o_orderkey",
        None,
    ),
}


@pytest.mark.parametrize("name", ONE_ROW)
def test_a_measure_of_a_table_of_one_row(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """Any field that is never None names the row, of which a declared key says nothing more."""

    clauses, field, declared = ONE_ROW[name]
    text = MODELS + "table one:\n    from orders\n" + clauses
    text += "\nmodel one:\n    total = sum(o_totalprice)\n\nquery q:\n    let o = one\n"
    text += "    from lineitem\n    left join o on o.o_orderkey == l_orderkey\n"
    text += (
        "    group by l_shipmode\n    select:\n        l_shipmode\n        o.total\n"
    )
    file = _file(tmp_path, capsys, text, "postgres")
    assert file["errors"] == []
    project = _project(tmp_path / "p", capsys, text)
    assert project["status"] == "VERIFIED", project
    for found in (file["artifacts"][-1]["measures"], project["measures"]):
        keys = [branch["grain_key"] for branch in found["branches"]]
        assert keys[-1] is not None and keys[-1]["fields"] == [field]
    main(
        ["emit-sql", "--project", str(tmp_path / "p"), "--module", "main.pietto"]
        + ["--emission-contract", "contract.json", "--kind", "check", "--name", "q"]
        + ["--dialect", "postgres", "--format", "json"]
    )
    checks = json.loads(capsys.readouterr().out)["checks"]
    found = {item["name"] for item in checks if "measure" in item["roles"]}
    assert {item for item in found if not item.endswith(".not_null")} == (
        {declared} if declared else set()
    )


# name: (the lets, the GROUP BY key, the same value written in another way).
SPELLINGS = {
    "the field of a let": (
        "    let y = o_orderpriority\n",
        "y",
        "o_orderpriority",
    ),
    "the field with its input": ("", "o_orderpriority", "orders.o_orderpriority"),
    "a let of the field": (
        "    let y = o_orderpriority\n",
        "o_orderpriority",
        "y",
    ),
    "the field over the path of a let": (
        "    let y = customer.nation.n_name\n",
        "y",
        "customer.nation.n_name",
    ),
    "a let of a let": (
        "    let z = o_orderpriority\n    let y = z\n",
        "y",
        "z",
    ),
    "a field of many rows": ("    let y = lines.l_shipmode\n", "y", "lines.l_shipmode"),
    "the value of a dimension": (
        "",
        "order_month",
        'date_trunc("month", o_orderdate)',
    ),
    "the value of a let": (
        "    let y = upper(o_orderpriority)\n",
        "y",
        "upper(orders.o_orderpriority)",
    ),
}


@pytest.mark.parametrize("name", SPELLINGS)
def test_a_key_is_read_by_each_of_its_spellings(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """As one SELECT reads it: in `having`, in a window and, but for a computed one, in `select`."""

    lets, key, other = SPELLINGS[name]
    texts = []
    for place, read in enumerate((key, other)):
        shown = "" if "(" in other else f"        shown = {read}\n"
        text = MODELS + "query q:\n    from orders\n" + lets + f"    group by {key}\n"
        text += f"    select:\n        k = {key}\n{shown}        order_total\n"
        text += "        lines.line_quantity\n"
        text += (
            f"        place = rank() window(partition by {read} order by order_total)\n"
        )
        text += f"    having {read} == {read}\n"
        file = _file(tmp_path, capsys, text, "postgres")
        assert file["errors"] == []
        project = _project(tmp_path / str(place), capsys, text)
        assert project["status"] == "VERIFIED", project
        assert project["measures"]["plan"] == "merged"
        texts.append((file["artifacts"][-1]["sql"], project["sql"]))
    assert texts[0] == texts[1]


# name: (a constant key, what stands beside it where only a literal or its name may stand).
CONSTANTS = {
    "a literal": ("2", 'round(order_total * Decimal("1.5"), 2)'),
    "a signed literal": ("-1", "round(order_total, -1)"),
    "its name": ("2", "round(order_total, k)"),
    "a unit": ('"month"', 'date_trunc("month", o_orderdate)'),
}


@pytest.mark.parametrize("beside", ["lines.line_quantity", "a window"])
@pytest.mark.parametrize("name", CONSTANTS)
def test_a_constant_key_is_read_as_itself(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str, beside: str
) -> None:
    """Beside a measure of other rows, and in an expression with a window."""

    constant, value = CONSTANTS[name]
    text = MODELS + f"query q:\n    from orders\n    let k = {constant}\n"
    text += "    group by o_orderdate, k\n    select:\n        o_orderdate\n        k\n"
    if beside == "a window":
        value = f"{value} if rank() window(order by order_total) > 1 else None"
    else:
        text += f"        {beside}\n"
    text += f"        x = {value}\n"
    file = _file(tmp_path, capsys, text, "postgres")
    assert file["errors"] == []
    project = _project(tmp_path / "p", capsys, text)
    assert project["status"] == "VERIFIED", project


@pytest.mark.parametrize("target", ["postgres", "mysql", "sqlite", "duckdb"])
@pytest.mark.parametrize("where", ["having", "select"])
def test_a_computed_constant_key_keeps_its_other_spelling(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str, where: str
) -> None:
    # The SQLite file reads an Int sum here, as Decimal needs a project.
    models = (
        MODELS.replace("sum(l_quantity)", "sum(l_linenumber)")
        if target == "sqlite"
        else MODELS
    )
    text = (
        models + 'query q:\n    from orders\n    let a = "abc"\n    let k = upper(a)\n'
    )
    text += "    group by o_orderpriority, k\n    select:\n        o_orderpriority\n        k\n"
    text += "        order_count\n        lines.line_quantity\n"
    if where == "having":
        text += "        x = order_count + 1\n    having upper(a) == k and order_count > 0\n"
    else:
        text += '        x = upper("abc")\n'
    if target != "duckdb":
        assert _file(tmp_path, capsys, text, target)["errors"] == []
    project = _project(tmp_path / "p", capsys, text, target)
    assert project["status"] == "VERIFIED", project
    assert project["measures"]["plan"] == "merged"


@pytest.mark.parametrize("value", ["coalesce(1, 2)", "abs(-1)"])
def test_a_total_does_not_rewrite_a_computation_as_its_invalid_alias(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], value: str
) -> None:
    text = (
        MODELS + f"query q:\n    from orders\n    let a = {value}\n    let k = a\n"
        "    group by o_orderpriority, k\n    select:\n        o_orderpriority\n"
        "        order_count\n        lines.line_quantity\n"
        "        combined = total(order_count, by k)\n"
        f"        x = order_count + {value}\n"
    )
    for result in (
        _file(tmp_path, capsys, text, "postgres"),
        _project(tmp_path / "p", capsys, text),
    ):
        [error] = [d for d in result["diagnostics"] if d["severity"] == "error"]
        assert error["code"] == "PIE-S2102"
        assert error["message"].startswith("Unknown field: k;")


def test_a_window_reads_the_column_of_a_constant_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Its value would name a column by its place, or be no field."""

    text = (
        MODELS + "query q:\n    from orders\n    let k = 2\n    group by o_custkey, k\n"
    )
    text += "    select:\n        o_custkey\n        k\n        lines.line_quantity\n"
    text += "        r = rank() window(partition by k order by order_total)\n"
    assert _file(tmp_path, capsys, text, "postgres")["errors"] == []
    project = _project(tmp_path / "p", capsys, text)
    assert project["status"] == "VERIFIED", project


@pytest.mark.parametrize("target", PLANNED)
@pytest.mark.parametrize(
    "tail",
    [
        "        r = rank() window(partition by k0 order by k0)\n",
        "        r = rank() window(order by n, k0, k0 desc)\n",
        "        r = lag(k0) window(order by k0)\n",
        "        r = sum(k0) window(partition by k0 order by n, k0)\n",
        "    qualify row_number() window(partition by k0 order by k0) == 1\n",
    ],
)
def test_a_window_reads_an_output_twice_that_a_path_has_a_field_of(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], tail: str, target: str
) -> None:
    """The output stands for its `let` in both keys, as one node. `check --project` ended in a
    panic there."""

    text = (
        MODELS + "query q:\n    from customer\n    let y = c_custkey\n    group by y\n"
    )
    text += "    select:\n        k0 = y\n        n = placed.order_count\n" + tail
    statements = []
    for name in ("k0", "o_custkey"):
        renamed = text.replace("k0", name)
        file = _file(tmp_path, capsys, renamed, target)
        assert file["errors"] == [], file
        project = _project(tmp_path / name, capsys, renamed, target)
        assert project["status"] == "VERIFIED", project
        statements.append(project["sql"].replace("k0", "o_custkey"))
    assert statements[0] == statements[1]


@pytest.mark.parametrize(
    "error", ["        x = nothere\n", "        x = upper(o_custkey)\n"]
)
@pytest.mark.parametrize(
    "aggregates",
    [
        "        s = sum(o_totalprice)\n        n = count()\n"
        "        f = first(o_totalprice, order by o_orderkey)\n        lines.line_count\n",
        # The key of the lines and the constant say that a line stands beside one order.
        "        s = sum(o_totalprice)\n        n = sum(opener.l_quantity)\n",
    ],
)
def test_an_error_beside_a_path_stands_alone(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], aggregates: str, error: str
) -> None:
    """No refusal of an aggregate that is right without it."""

    lines = "    lines = lineitem on LineOrder(lines, orders)\n"
    opener = "    opener = lineitem on opener.l_orderkey == o_orderkey and opener.l_linenumber == 1\n"
    text = (
        MODELS.replace(lines, lines + opener, 1)
        + "query q:\n    from orders\n    group by o_custkey\n    select:\n"
    )
    text += "        o_custkey\n" + aggregates
    assert _file(tmp_path, capsys, text, "postgres")["errors"] == []
    [(code, message)] = _file(tmp_path, capsys, text + error, "postgres")["errors"]
    project = _project(tmp_path / "p", capsys, text + error)
    [same] = [item for item in project["diagnostics"] if item["severity"] == "error"]
    assert (same["code"], same["message"]) == (code, message)
    assert code not in ("PIE-S2381", "PIE-S2333", "PIE-S2334")


def test_a_first_value_takes_no_join_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """It has no plan where its own rows are JOIN rows, and a file and a project say so alike."""

    opening = "    opening = first(o_totalprice, order by o_orderkey)\n"
    models = MODELS.replace(
        "    order_count = count()\n", "    order_count = count()\n" + opening
    )
    query = "query q:\n    from orders\n    group by {}\n    select:\n        {}\n        opening\n"
    query += "        lines.line_count\n"
    for place, key in enumerate(("customer.c_mktsegment", "lines.l_shipmode")):
        text = models + query.format(key, key)
        [(code, message)] = _file(tmp_path, capsys, text, "postgres")["errors"]
        assert code == "PIE-S2334" and "first over JOIN rows" in message
        found = _project(tmp_path / str(place), capsys, text)["diagnostics"]
        assert [
            (d["code"], d["message"]) for d in found if d["severity"] == "error"
        ] == [(code, message)]
    # Its order still has to end in a key.
    loose = models.replace("order by o_orderkey", "order by o_orderdate")
    text = loose + query.format("o_custkey", "o_custkey")
    [(code, _)] = _file(tmp_path, capsys, text, "postgres")["errors"]
    assert code == "PIE-S2104"
    found = _project(tmp_path / "loose", capsys, text)["diagnostics"]
    assert "PIE-S2104" in {item["code"] for item in found}


@pytest.mark.parametrize(
    "value", ["lines.revenue - order_total", "0 - order_total + lines.revenue"]
)
def test_a_measure_of_two_relations_adds_up_where_both_do(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], value: str
) -> None:
    models = MODELS.replace(
        "    order_count = count()\n", f"    order_count = count()\n    gap = {value}\n"
    )
    said = []
    for place, key in enumerate(("lines.l_shipmode", "o_custkey")):
        text = models + f"query q:\n    from orders\n    group by {key}\n"
        text += f"    select:\n        {key}\n        gap\n"
        found = _project(tmp_path / str(place), capsys, text)
        file = _file(tmp_path, capsys, text, "postgres")["artifacts"][-1]
        [output] = found["measures"]["outputs"]
        assert file["measures"]["outputs"][0]["additive"] == output["additive"]
        said.append((output["additive"], output["overlap_keys"]))
    assert said == [(False, ["l_shipmode"]), (True, [])]


@pytest.mark.parametrize("more", ["", "        orders.lines.line_quantity\n"])
def test_a_warning_of_a_query_with_a_plan_stands_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], more: str
) -> None:
    text = MODELS + "query q:\n    from orders\n    let c = customer\n"
    text += '    left join c on OrderCustomer(orders, c)\n    where c.c_mktsegment == "AUTO"\n'
    text += "    group by c.c_mktsegment\n    select:\n        c.c_mktsegment\n"
    text += "        orders.order_total\n" + more
    found = [
        _file(tmp_path, capsys, text, "postgres")["diagnostics"],
        _project(tmp_path / "p", capsys, text)["diagnostics"],
    ]
    assert [[item["code"] for item in items] for items in found] == [["PIE-S2383"]] * 2


def test_the_parts_are_joined_by_equalities(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """By IS NOT DISTINCT FROM PostgreSQL joins row by row: 40,000 groups took 44 s."""

    text = MODELS + "query q:\n    from orders\n    let k = microseconds(o_orderkey)\n"
    text += "    group by k\n    select:\n        k\n        order_total\n        lines.line_count\n"
    file = _file(tmp_path, capsys, text, "postgres")
    assert file["errors"] == []
    project = _project(tmp_path / "p", capsys, text)
    assert project["status"] == "VERIFIED", project
    for sql in (file["artifacts"][-1]["sql"], project["sql"]):
        assert "IS NULL) = (" in sql and "IS NOT DISTINCT FROM" not in sql


def test_a_key_with_a_long_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The private column takes a number, which PostgreSQL's 63 bytes have to hold."""

    long = "k" * 62
    text = MODELS + f"query q:\n    from orders\n    let {long} = o_orderpriority\n"
    text += f"    group by {long}\n    select:\n        {long}\n        order_total\n"
    file = _file(tmp_path, capsys, text + "        lines.line_count\n", "postgres")
    assert file["errors"] == []
    names = set(re.findall(r'"([^"]+)"', file["artifacts"][-1]["sql"]))
    assert long in names and all(len(name) <= 63 for name in names)


# name: (the query, the strategy of each branch with the names of its anchor).
FORMS: dict[str, tuple[str, list[tuple[str, str]]]] = {
    "many rows beside a key": (
        "    from orders\n    group by customer.nation.n_name\n    select:\n"
        "        customer.nation.n_name\n        order_total\n        lines.line_quantity\n",
        [("direct", ""), ("grain", "lines")],
    ),
    # A row of the lines without an order has a group too, whose orders are none.
    "a later JOIN that keeps its rows": (
        "    from orders\n    let l = lineitem\n    right join l on LineOrder(l, orders)\n"
        "    group by l.l_orderkey\n    select:\n        l.l_orderkey\n"
        "        orders.order_total\n",
        [("spine", ""), ("distinct_keys", "")],
    ),
    # A first value takes no JOIN rows: each path leaves it, that of an extreme too.
    "a first value beside many rows": (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        f = first(o_totalprice, order by o_orderkey)\n        lines.line_count\n",
        [("direct", ""), ("grain", "lines")],
    ),
    "a measure of a first value beside other rows": (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        opening\n        lines.line_count\n        customer.newest\n"
        "        at_nation\n        place = 1 + rank() window(order by opening)\n",
        [
            ("direct", ""),
            ("grain", "lines"),
            ("grain", "customer"),
            ("grain", ""),
        ],
    ),
    # The orders' own aggregates stay together, each path to many rows has its own.
    "two paths to many rows": (
        "    from customer\n    group by c_custkey\n    select:\n        c_custkey\n"
        "        customer_count\n        placed.order_count\n        placed.lines.line_count\n",
        [("direct", ""), ("grain", "placed"), ("grain", "placed.lines")],
    ),
    "an aggregate of the query beside a path that measures read": (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        n = count()\n        s = sum(o_totalprice)\n        lines.line_count\n",
        [("direct", ""), ("grain", "lines")],
    ),
    # The rows of orders repeat only beside the lines that `max` reads: no key is needed.
    "a measure beside an aggregate over many rows": (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        m = max(lines.l_quantity)\n        order_total\n",
        [("direct", ""), ("grain", "")],
    ),
    # The window reads the total again, by a copy of its text.
    "a window over a measure that needs a key": (
        "    from orders\n    group by lines.l_shipmode\n    select:\n"
        "        lines.l_shipmode\n        order_total\n"
        "        whole = sum(order_total) window()\n    having order_count > 0\n",
        [("distinct_keys", "")],
    ),
    # A test of a group and a count of the rows that pass it have one text.
    "a count of the rows that a test finds": (
        "    from lineitem\n    group by order.o_custkey\n    select:\n"
        "        order.o_custkey\n        order.lines.has_air\n        order.lines.airs\n",
        [("spine", ""), ("grain", "order.lines"), ("distinct_keys", "order.lines")],
    ),
    # Nothing in the test of the lines counts, but they repeat the orders that `count()` does.
    "a count() beside a measure over its own path": (
        "    from customer\n    group by nation.n_name\n    select:\n        nation.n_name\n"
        "        n = count()\n        by_air\n",
        [("direct", ""), ("grain", "placed.lines")],
    ),
    "extremes stay where the rows repeat": (
        "    from orders\n    group by lines.l_shipmode\n    select:\n"
        "        lines.l_shipmode\n        latest_month\n        order_count\n",
        [("direct", ""), ("distinct_keys", "")],
    ),
    # The two have one text, and stand in one private query below the window.
    "the count of the query beside that of a measure": (
        "    from lineitem\n    let other = lineitem\n"
        "    inner join other on other.l_orderkey == lineitem.l_orderkey\n"
        "    group by other.l_shipmode\n    select:\n        other.l_shipmode\n"
        "        pairs = count()\n        lineitem.line_count\n"
        "        place = rank() window(order by pairs) + 1\n",
        [("direct", ""), ("distinct_keys", "")],
    ),
    "the key of an input that a join may miss": (
        "    from customer\n    let o = orders\n    left join o on OrderCustomer(o, customer)\n"
        "    let l = lineitem\n    left join l on LineOrder(l, o)\n    group by c_mktsegment\n"
        "    select:\n        c_mktsegment\n        o.order_count\n",
        [("spine", ""), ("distinct_keys", "")],
    ),
}


@pytest.mark.parametrize("name", FORMS)
def test_the_branches_of_a_plan(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    query, expected = FORMS[name]
    models = MODELS.replace(
        "    customer_count = count()\n",
        "    customer_count = count()\n    by_air = placed.lines.has_air\n"
        "    newest = max(c_custkey)\n",
    )
    models = models.replace(
        "    order_count = count()\n",
        "    order_count = count()\n"
        "    opening = first(o_totalprice, order by o_orderkey)\n"
        "    at_nation = max(customer.c_nationkey)\n",
    )
    models = models.replace(
        "    line_count = count()\n",
        "    line_count = count()\n"
        '    airs = sum(1 for o in group if o.l_shipmode == "AIR")\n',
    )
    text = models + "query q:\n" + query
    file = _file(tmp_path, capsys, text, "postgres")
    assert file["errors"] == []
    project = _project(tmp_path / "p", capsys, text)
    assert project["status"] == "VERIFIED", project
    for found in (file["artifacts"][-1]["measures"], project["measures"]):
        assert found["plan"] == "merged"
        branches = [
            (branch["strategy"], ".".join(branch["anchor"]["path"]))
            for branch in found["branches"]
        ]
        assert branches == expected
        assert found["branches"][0]["covers_groups"]


def test_a_measure_of_several_branches_names_none(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    found = _project(tmp_path / "p", capsys, _model("across_anchors"))["measures"]
    outputs = {
        (item["output"], item["read"]): item["branch"] for item in found["outputs"]
    }
    assert outputs == {
        ("revenue_per_order", "revenue_per_order"): None,
        ("gap", "lines.revenue"): 1,
        ("gap", "order_total"): 0,
    }


# Each statement counts alone, so that no `sum` names a key by itself: the keys that it rests on.
KEYS = {
    "the paths of each branch, and the way back": (
        "    from orders\n    group by customer.nation.n_name\n    select:\n"
        "        customer.nation.n_name\n        order_count\n        lines.line_count\n",
        {"customer.customer_key", "nation.nation_key", "orders.order_key"},
    ),
    "the key of a path that finds the rows again": (
        "    from orders\n    group by o_orderpriority\n    select:\n        o_orderpriority\n"
        "        order_count\n        customer.customer_count\n",
        {"customer.customer_key"},
    ),
    "a key of two fields": (PAIRS["basket"][0], {"lineitem.line_key"}),
    "the key of the first input": (PAIRS["peers"][0], {"orders.order_key"}),
}


@pytest.mark.parametrize("name", KEYS)
def test_each_key_of_a_plan_is_a_premise(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    query, keys = KEYS[name]
    text = schema("postgres") + MODELS + "query q:\n" + query
    root = write_project(tmp_path / "p", "postgres", {"main.pietto": text})
    file = [str(root / "main.pietto")]
    project = ["--project", str(root), "--module", "main.pietto"]
    project += ["--emission-contract", "contract.json"]
    for command in (file, project):
        main(
            ["emit-sql", *command, "--kind", "check", "--name", "q"]
            + ["--dialect", "postgres", "--format", "json"]
        )
        checks = json.loads(capsys.readouterr().out)["checks"]
        found = {item["name"] for item in checks if "measure" in item["roles"]}
        assert found == keys


# name: (the `let`s, the GROUP BY key), which is the key of the orders by another way to write it.
OWN_KEYS = {
    "a field": ("", "o_orderkey"),
    "a field of the input": ("", "orders.o_orderkey"),
    "a let": ("    let k = o_orderkey\n", "k"),
    "a let of a let": ("    let j = orders.o_orderkey\n    let k = j\n", "k"),
}


@pytest.mark.parametrize("name", OWN_KEYS)
def test_a_group_key_that_tells_the_rows_apart_stands_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    lets, key = OWN_KEYS[name]
    text = f"{MODELS}query q:\n    from orders\n{lets}    group by {key}, lines.l_shipmode\n"
    text += (
        f"    select:\n        {key}\n        lines.l_shipmode\n        order_total\n"
    )
    file = _file(tmp_path, capsys, text, "postgres")
    assert file["errors"] == []
    project = _project(tmp_path / "p", capsys, text)
    assert project["status"] == "VERIFIED", project
    for found in (file["artifacts"][-1], project):
        [branch] = found["measures"]["branches"]
        assert branch["strategy"] == "distinct_keys"
        assert branch["grain_key"] == _KEYS["orders"]
        # The relation of the keys has it, and the part that reads each order once.
        assert found["sql"].count("GROUP BY") == 2


def test_a_key_without_a_uuid_names_the_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Every target groups by it; the SQL is the same on each."""

    text = _model("by_ship_mode")
    shapes = schema("postgres").replace(
        "    order_key = unique(o_orderkey)\n",
        "    o_ref: UUID\n    o_code: Text | None\n    ref_key = unique(o_ref)\n"
        "    code_key = unique(o_code)\n    orderkey_key = unique(o_orderkey)\n",
    )
    path = tmp_path / "query.pietto"
    for left_out, key in (("", "orderkey_key"), ("    orderkey_key", "ref_key")):
        kept = [
            line
            for line in shapes.splitlines(keepends=True)
            if not left_out or not line.startswith(left_out)
        ]
        path.write_text("".join(kept) + text, encoding="utf-8")
        main(["emit-sql", str(path), "--dialect", "postgres", "--format", "json"])
        [*_, artifact] = json.loads(capsys.readouterr().out)["artifacts"]
        keys = [item["grain_key"] for item in artifact["measures"]["branches"]]
        assert {"name": key, "fields": [f"o_{key[:-4]}"]} in keys


def test_a_plan_gives_a_key_as_it_is_declared(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """In a project as in a file. The SQL of a project is that of a key in the order of the shape."""

    text = MODELS + "query q:\n    from orders\n    group by lines.l_shipmode\n"
    text += "    select:\n        lines.l_shipmode\n        order_total\n"
    statements = set()
    for fields in (["o_custkey", "o_orderkey"], ["o_orderkey", "o_custkey"]):
        key = f"unique({', '.join(fields)})"
        shapes = schema("postgres").replace("unique(o_orderkey)", key)
        root = write_project(
            tmp_path / fields[0], "postgres", {"main.pietto": shapes + text}
        )
        path = str(root / "main.pietto")
        main(["emit-sql", path, "--dialect", "postgres", "--format", "json"])
        [*_, file] = json.loads(capsys.readouterr().out)["artifacts"]
        project = _emitted(root, capsys, "postgres")
        for found in (file, project):
            [branch] = found["measures"]["branches"]
            assert branch["grain_key"] == {"name": "order_key", "fields": fields}
        statements.add(project["sql"])
    assert len(statements) == 1


@pytest.mark.parametrize("key", ("UUID", "Bytes"))
@pytest.mark.parametrize("target", (*PLANNED, "duckdb", "sqlite"))
def test_a_row_is_counted_by_its_uuid_or_bytes_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str, key: str
) -> None:
    write_keyed(tmp_path / "q", target, key, KEY_ALONE)
    found = _emitted(tmp_path / "q", capsys, target)
    assert found["status"] == "VERIFIED", (found["blockers"], found["diagnostics"])


@pytest.mark.parametrize("target", (*PLANNED, "duckdb", "sqlite"))
def test_a_test_of_a_group_stands_beside_paths(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """One SELECT computes it, on every target."""

    beside_a_path = PAIRS["group_tests"][0].replace("        order_count\n", "")
    # A project makes a JOIN of the test in `where`.
    beside_a_test = (
        "    from lineitem\n    where any(o.o_orderkey == l_orderkey for o in orders)\n"
        "    group by l_shipmode\n    select:\n        l_shipmode\n"
        "        has_air\n        all_air\n"
    )
    # A test of a path is no JOIN until the window needs the groups in a query below it.
    beside_a_window = beside_a_test.replace("for o in orders)", "for o in order)")
    beside_a_window = beside_a_window.replace(
        "        has_air\n", "        twice = line_count * 2\n        has_air\n"
    )
    beside_a_window += (
        "    qualify row_number() window(order by twice desc, l_shipmode) <= 2\n"
    )
    queries = (beside_a_path, beside_a_test, beside_a_window)
    for place, query in enumerate(queries):
        text = MODELS + "query q:\n" + query
        found = _project(tmp_path / str(place), capsys, text, target)
        assert found["status"] == "VERIFIED", found
        assert found["measures"]["plan"] == "direct"
        empties = [item["empty"] for item in found["measures"]["outputs"]]
        assert empties[-2:] == ["false", "true"]


# name: (what stands before `group by`, a part of the message).
UNHELD = {
    "a table function": (
        "    from generate_series(1, 9, 1) as i\n"
        "    inner join orders on orders.o_orderkey == i\n",
        "takes its rows `from` a relation",
    ),
    "an asof JOIN": (
        "    let prev = orders\n    from orders\n"
        "    asof left join prev on prev.o_custkey == orders.o_custkey"
        " and orders.o_orderdate >= prev.o_orderdate\n",
        "only a table or query without relation lets takes an asof JOIN",
    ),
    "a let with capture": (
        "    let near:\n        capture orders\n        from lineitem\n"
        "        where l_orderkey == orders.o_orderkey\n        select l_linenumber\n"
        "        order by l_linenumber\n        limit 1\n    from orders\n"
        "    left join near on True\n",
        "only the query itself can read a relation `let` with `capture`",
    ),
    "an any(...) as a value": (
        "    from orders\n    where o_custkey > 3 or any(l.l_quantity > 2 for l in lines)\n",
        "takes no `any` value",
    ),
}


@pytest.mark.parametrize("name", UNHELD)
def test_rows_that_no_private_relation_holds(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """The nearest measure takes a row twice without harm, and needs none."""

    head, part = UNHELD[name]
    day = "    order_key = unique(o_orderkey)\n"
    declared = schema("postgres").replace(
        day, day + "    day_key = unique(o_custkey, o_orderdate)\n"
    )
    select = "    group by orders.lines.l_shipmode\n    select:\n        orders.lines.l_shipmode\n"
    found = []
    for name in ("order_total", "latest_month"):
        text = declared + MODELS + "query q:\n" + head + select
        text += f"        orders.{name}\n"
        root = write_project(tmp_path / name, "postgres", {"main.pietto": text})
        found.append(_emitted(root, capsys, "postgres"))
    [error] = [d for d in found[0]["diagnostics"] if d["severity"] == "error"]
    assert error["code"] == "PIE-S2909" and part in error["message"]
    assert "orders.order_total" in error["message"]
    assert found[1]["status"] == "VERIFIED", found[1]


def test_a_plan_over_the_models_of_another_module(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The module imports the model alone: the plan names the relations behind its paths itself."""

    whole = schema("postgres") + MODELS
    read = "query q:\n" + PAIRS["by_ship_mode"][0]
    files = {
        "base.pietto": whole + "export model orders\n",
        "main.pietto": 'from "base.pietto" import model orders\n' + read,
    }
    root = write_project(tmp_path / "a", "postgres", files, "base.pietto")
    over = _emitted(root, capsys, "postgres")
    assert over["status"] == "VERIFIED", over
    assert over["sql"] == _project(tmp_path / "b", capsys, MODELS + read)["sql"]


@pytest.mark.parametrize("target", PLANNED)
def test_a_header_parameter_stands_in_each_branch(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    text = _model("m03").replace("query q:", "query q(least: Int):")
    text = text.replace(
        "    group by n_name\n", "    where o_orderkey >= least\n    group by n_name\n"
    )
    found = _project(tmp_path / "p", capsys, text, target)
    assert found["status"] == "VERIFIED", found
    mark = "$1" if target == "postgres" else "?"
    assert len(found["parameter_uses"]) == found["sql"].count(mark) == 2


BLOCK = """query q:
    let named:
        from orders
        select:
            o_orderkey
            o_custkey

    let read:
        from orders
        left join named on named.o_orderkey == orders.o_orderkey
        group by lines.l_shipmode
        select:
            lines.l_shipmode
            order_total

    from read
    select:
        s = sum(order_total)
"""


def test_a_plan_in_a_block(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    """Two queries of one module may have a relation `let` of one name."""

    other = BLOCK.replace("query q:", "query p:").replace("l_shipmode", "l_quantity")
    found = _project(tmp_path / "p", capsys, MODELS + other + "\n" + BLOCK)
    assert found["status"] == "VERIFIED", found
    alone = _project(tmp_path / "a", capsys, MODELS + BLOCK)
    assert found["sql"] == alone["sql"]
    assert found["sql"].count("GROUP BY") == 2


@pytest.mark.parametrize("target", PLANNED)
def test_a_file_repeats_an_asof_join_in_each_part(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """A project refuses it (`UNHELD`)."""

    query = (
        "query q:\n    from orders\n    let earlier = dated\n"
        "    asof left join earlier on orders.o_custkey == earlier.o_custkey"
        " and orders.o_orderdate >= earlier.o_orderdate\n"
        "    group by earlier.top\n    select:\n        earlier.top\n"
        "        orders.order_total\n        lines.line_quantity\n"
    )
    text = schema(target) + (
        "shape Dated:\n    o_custkey: Int\n    o_orderdate: Date\n    top: Int\n"
        "    dated_key = unique(o_custkey, o_orderdate)\n\n"
        f'source dated: Dated = {target}.table("dated")\n\n'
    )
    path = tmp_path / "query.pietto"
    path.write_text(text + MODELS + query, encoding="utf-8")
    main(["emit-sql", str(path), "--dialect", target, "--format", "json"])
    found = json.loads(capsys.readouterr().out)
    assert found["diagnostics"] == []
    [artifact] = found["artifacts"]
    assert len(re.findall(r"dated[`\"]", artifact["sql"])) >= 2
    branches = artifact["measures"]["branches"]
    assert [item["strategy"] for item in branches] == ["direct", "grain"]


@pytest.mark.parametrize("target", PLANNED)
def test_a_condition_of_one_part_stays_out_of_the_others(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """The rewrite rules add a test that every aggregate of a query has to its JOIN; here each part
    has aggregates of its own."""

    models = MODELS.replace(
        "model orders:\n",
        "model orders:\n"
        '    has_low = any(x.o_orderpriority == "5-LOW" for x in group)\n',
    )
    query = (
        "query q:\n    from lineitem\n    let o = orders\n"
        "    left join o on o.o_orderkey == l_orderkey\n    group by l_shipmode\n"
        "    select:\n        l_shipmode\n        o.has_low\n{more}"
    )
    text = models + query.format(more="        o.order_total\n")
    file = _file(tmp_path, capsys, text, target)
    assert file["errors"] == []
    project = _project(tmp_path / "p", capsys, text, target)
    alone = models + query.format(more="")
    single = _file(tmp_path, capsys, alone, target)
    for sql, tests in (
        (file["artifacts"][-1]["sql"], 1),
        (project["sql"], 1),
        (single["artifacts"][-1]["sql"], 2),
    ):
        assert sql.count("5-LOW") == tests, sql


_SUBTOTAL = """query q:
    from orders
    let n_name = customer.nation.n_name
    group by rollup(n_name)
    select:
        n_name
        all_names = grouping(n_name)
        order_total
"""
_MERGED = _SUBTOTAL + "        lines.line_quantity\n"


@pytest.mark.parametrize("target", [*PLANNED, "sqlite", "duckdb"])
def test_subtotals_beside_a_plan(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """The same sets, keys and flags stand beside one SELECT and several."""
    for number, query in enumerate((_SUBTOTAL, _MERGED)):
        text = MODELS + query
        project = _project(tmp_path / str(number), capsys, text, target)
        assert project["status"] == "VERIFIED", project
        statements = [project]
        if target != "duckdb":
            # A Decimal needs a project on SQLite.
            if target == "sqlite":
                text = text.replace("sum(o_totalprice)", "sum(o_custkey)").replace(
                    "sum(l_quantity)", "sum(l_linenumber)"
                )
            file = _file(tmp_path, capsys, text, target)
            assert file["errors"] == []
            statements.append(file["artifacts"][-1])
        for found in statements:
            assert found["grouping_sets"] == {
                "keys": ["n_name"],
                "sets": [["n_name"], []],
                "outputs": [
                    {"output": "n_name", "function": None, "keys": ["n_name"]},
                    {"output": "all_names", "function": "grouping", "keys": ["n_name"]},
                ],
            }
            if query == _MERGED:
                measures = found["measures"]
                assert [part["strategy"] for part in measures["branches"]] == [
                    "direct",
                    "grain",
                ]
                assert all(not output["additive"] for output in measures["outputs"])


def test_each_part_of_a_plan_has_the_sets_of_the_query(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The JOIN distinguishes a total from the group of None by the level of each row."""
    mixed = _MERGED.replace("rollup(", "o_custkey, rollup(")
    average = "        a = avg(o_totalprice)\n"
    models = MODELS.replace(
        "model orders:\n", "model orders:\n    both = order_total + order_count\n"
    )
    parts = models + _MERGED + "        both\n"
    for number, text in enumerate(
        (
            MODELS + _MERGED,
            MODELS + mixed,
            MODELS + _MERGED + average,
            parts,
            parts + average,
        )
    ):
        file = _file(tmp_path, capsys, text, "postgres")
        assert file["errors"] == []
        sql = file["artifacts"][-1]["sql"]
        clause = "GROUPING SETS (" if text == MODELS + mixed else "ROLLUP ("
        assert sql.count(clause) == 2
        assert 'AND ("$m0"."level" = "$m1"."level")' in sql
        if average in text:
            # An exact Decimal mean divides the sum by the number of present values.
            assert re.search(r'COUNT\((?:"orders"\.)?"o_totalprice"\)', sql)
            assert 'AS "a"' in sql
        project = _project(tmp_path / str(number), capsys, text)
        assert project["status"] == "VERIFIED", project
        assert project["sql"].count(clause) == 2


def test_a_long_query_name_and_more_keys_than_one_level_holds(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The parts join on both levels. The document keeps the author's names."""
    keys = [f"k{i}" for i in range(32)]
    fields = "".join(f"    {key}: Int\n" for key in keys)
    source = schema("postgres").replace("shape Order:\n", "shape Order:\n" + fields)
    name = "q" * 60
    query = (
        f"query {name}:\n    from orders\n    group by rollup({', '.join(keys)})\n"
        "    select:\n        k31\n        level = grouping_id(k31)\n"
        "        order_total\n        lines.line_quantity\n"
    )
    path = tmp_path / "query.pietto"
    path.write_text(source + MODELS + query, encoding="utf-8")
    main(["emit-sql", str(path), "--dialect", "postgres", "--format", "json"])
    document = json.loads(capsys.readouterr().out)
    [found] = document["artifacts"]
    assert found["name"] == name
    assert found["grouping_sets"] == {
        "keys": keys,
        "sets": [keys[:n] for n in range(len(keys), -1, -1)],
        "outputs": [
            {"output": "k31", "function": None, "keys": ["k31"]},
            {"output": "level", "function": "grouping_id", "keys": ["k31"]},
        ],
    }
    for column in ("level_2", "level_3"):
        assert f'("$m0"."{column}" = "$m1"."{column}")' in found["sql"]


@pytest.mark.parametrize("form", ["rollup(n_name)", "rollup(o_orderkey, n_name)"])
def test_each_set_has_the_keys_of_its_rows_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], form: str
) -> None:
    """An order with lines of two modes counts once in the total, even by its own key."""
    text = MODELS + _MERGED.replace("customer.nation.n_name", "lines.l_shipmode")
    text = text.replace("rollup(n_name)", form)
    file = _file(tmp_path, capsys, text, "postgres")
    assert file["errors"] == []
    project = _project(tmp_path / "p", capsys, text)
    assert project["status"] == "VERIFIED", project
    for found in (file["artifacts"][-1], project):
        assert "distinct_keys" in [
            part["strategy"] for part in found["measures"]["branches"]
        ]
    sql = file["artifacts"][-1]["sql"]
    keys = sql.split("GROUPING SETS (\n")[1].splitlines()[: form.count(",") + 2]
    own = "o_orderkey_2" if "o_orderkey" in form else "o_orderkey"
    assert all(f'"$keys"."{own}"' in key for key in keys)


@pytest.mark.parametrize(
    ("more", "codes"),
    [
        ("    order by all_names, n_name\n    limit 3\n", []),
        ("    order by n_name\n    limit 3\n", ["PIE-S2389"]),
        ('    having coalesce(n_name, "?") != "x"\n', ["PIE-S2390"]),
        ("    having all_names or n_name is not None\n", []),
        ("    having order_total > 0 and not grouping(n_name)\n", []),
        ("        whole = sum(order_total) window(partition by all_names)\n", []),
        ("        whole = sum(order_total) window()\n", ["PIE-S2381"]),
    ],
)
def test_the_checks_of_subtotals_hold_beside_a_plan(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], more: str, codes: list[str]
) -> None:
    text = MODELS + _MERGED + more
    file = _file(tmp_path, capsys, text, "postgres")
    assert [code for code, _ in file["errors"]] == codes
    assert not any("$" in message for _, message in file["errors"])
    project = _project(tmp_path / "p", capsys, text)
    errors = [d for d in project["diagnostics"] if d["severity"] == "error"]
    assert [d["code"] for d in errors] == [
        "PIE-S2333" if code == "PIE-S2381" else code for code in codes
    ]
    assert not any("$" in d["message"] for d in errors)


@pytest.mark.parametrize("one", [True, False])
def test_a_reader_of_the_subtotals_of_a_plan_names_one_set(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], one: bool
) -> None:
    text = MODELS + _MERGED.replace("query q:", "table t:")
    text += "\nquery q:\n    from t\n"
    if one:
        text += "    where not all_names\n"
    text += "    select:\n        s = sum(order_total)\n"
    file = _file(tmp_path, capsys, text, "postgres")
    project = _project(tmp_path / "p", capsys, text)
    if one:
        assert file["errors"] == []
        assert project["status"] == "VERIFIED", project
    else:
        [(code, message)] = file["errors"]
        assert code == "PIE-S2381" and "(n_name), ()" in message
        [error] = [d for d in project["diagnostics"] if d["severity"] == "error"]
        assert error["code"] == "PIE-S2333" and "(n_name), ()" in error["message"]


@pytest.mark.parametrize("target", ["postgres", "mysql", "duckdb", "sqlite"])
def test_a_flag_of_a_plain_group_by_is_a_constant_beside_a_plan(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """MySQL has no GROUPING without ROLLUP (error 1111), and each SELECT of a plan has a plain GROUP
    BY: the flag is False beside them, as beside one SELECT."""

    text = MODELS + (
        "query q:\n    from orders\n    let n_name = customer.nation.n_name\n"
        "    group by {by}\n    select:\n        n_name\n        whole = {flag}\n"
        "        level = {level}\n        order_total\n        lines.line_quantity\n"
        "    having {test}\n"
    )
    constants = {"by": "n_name", "flag": "False", "level": "0", "test": "not False"}
    flags = {
        "flag": "grouping(n_name)",
        "level": "grouping_id(n_name)",
        "test": "not grouping(n_name)",
    }
    texts = [text.format(**constants)]
    for by in ("n_name", "grouping sets((n_name))"):
        texts.append(text.format(by=by, **flags))
    if target in PLANNED:
        files = [_file(tmp_path, capsys, text, target) for text in texts]
        assert files[0]["errors"] == []
        sql = [file["artifacts"][-1]["sql"] for file in files]
        assert sql[1:] == sql[:1] * 2
    documents = [
        _project(tmp_path / str(number), capsys, text, target)
        for number, text in enumerate(texts)
    ]
    sql = [document["sql"] for document in documents]
    assert sql[0] is not None and "GROUPING" not in sql[0]
    assert sql[1:] == sql[:1] * 2


def test_the_groups_of_several_sets_do_not_add_up(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A row is in a group of each set, by the keys that one of them leaves out."""

    for number, (clause, keys, overlap) in enumerate(
        [
            (
                "o_custkey, rollup(order_month)",
                ["o_custkey", "order_month"],
                ["order_month"],
            ),
            (
                "grouping sets((o_custkey, order_month), (o_custkey))",
                ["o_custkey", "order_month"],
                ["order_month"],
            ),
            (
                "cube(o_custkey, order_month)",
                ["o_custkey", "order_month"],
                ["o_custkey", "order_month"],
            ),
            (
                "grouping sets((o_custkey), (order_month)), o_orderpriority",
                ["o_custkey", "order_month", "o_orderpriority"],
                ["o_custkey", "order_month"],
            ),
            (
                "grouping sets((o_custkey, order_month))",
                ["o_custkey", "order_month"],
                [],
            ),
        ]
    ):
        text = (
            f"{MODELS}query q:\n    from orders\n    group by {clause}\n    select:\n"
            "        one = grouping(o_custkey)\n        two = grouping(order_month)\n"
            "        s = order_total\n        a = avg_order\n"
        )
        root = tmp_path / str(number)
        root.mkdir()
        file = _file(root, capsys, text, "postgres")
        assert file["errors"] == [], clause
        for found in (
            file["artifacts"][-1]["measures"],
            _project(root / "p", capsys, text)["measures"],
        ):
            assert found["group_keys"] == keys, clause
            for item in found["outputs"]:
                assert item["overlap_keys"] == overlap, clause
                assert item["additive"] == (overlap == []), clause


_OF_ORDERS = "inner join customer on OrderCustomer(orders, customer)"
_NEWEST = "left join newest on newest.day == orders.o_orderdate"


@pytest.mark.parametrize(
    ("rows", "key", "overlap"),
    [
        # A customer is of one nation at most, and has many orders.
        (
            ("customer", "left join nation on CustomerNation(customer, nation)"),
            "nation.n_name",
            [],
        ),
        (
            ("customer", "right join nation on CustomerNation(customer, nation)"),
            "nation.n_name",
            [],
        ),
        (
            ("customer", "full join nation on CustomerNation(customer, nation)"),
            "nation.n_name",
            [],
        ),
        (("orders", _OF_ORDERS), "orders.o_orderkey", ["o_orderkey"]),
        # `right join` keeps each nation, whichever one its condition names.
        (
            (
                "orders",
                "right join nation on nation.n_nationkey == 1 and o_custkey == n_nationkey",
                "cross join customer",
            ),
            "nation.n_name",
            ["n_name"],
        ),
        # The one row of a table stands beside some orders of a customer, and not beside others,
        # whatever a later condition says of it.
        (("orders", _NEWEST, _OF_ORDERS), "newest.day", ["day"]),
        (
            (
                "orders",
                _NEWEST,
                f"{_OF_ORDERS} and (newest.day is None or c_nationkey > 0)",
            ),
            "newest.day",
            ["day"],
        ),
    ],
)
def test_a_row_beside_several_rows_of_a_join_does_not_add_up(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    rows: tuple[str, ...],
    key: str,
    overlap: list[str],
) -> None:
    read = "\n    ".join(rows)
    text = (
        "table newest:\n    from orders\n    select day = max(o_orderdate)\n\n"
        "model customer:\n    customer_count = count()\n\n"
        f"query q:\n    from {read}\n    group by {key}\n    select:\n        {key}\n"
        "        customer.customer_count\n"
    )
    file = _file(tmp_path, capsys, text, "postgres")
    assert file["errors"] == []
    for found in (
        file["artifacts"][-1]["measures"],
        _project(tmp_path / "p", capsys, text)["measures"],
    ):
        [output] = found["outputs"]
        assert (output["overlap_keys"], output["additive"]) == (overlap, not overlap)


_LINES_OF_ORDERS = "LineOrder(lineitem, orders)"
_ORDERS_OF_CUSTOMERS = "OrderCustomer(orders, customer)"


@pytest.mark.parametrize(
    ("rows", "overlap"),
    [
        # A line has one order, and that one customer, whichever JOINs find them.
        (
            (
                "customer",
                f"left join orders on {_ORDERS_OF_CUSTOMERS}",
                f"left join lineitem on {_LINES_OF_ORDERS}",
            ),
            [],
        ),
        (
            (
                "customer",
                f"right join orders on {_ORDERS_OF_CUSTOMERS}",
                f"right join lineitem on {_LINES_OF_ORDERS}",
            ),
            [],
        ),
        (
            (
                "customer",
                f"full join orders on {_ORDERS_OF_CUSTOMERS}",
                f"full join lineitem on {_LINES_OF_ORDERS}",
            ),
            [],
        ),
        (
            (
                "lineitem",
                f"left join orders on {_LINES_OF_ORDERS}",
                f"full join customer on {_ORDERS_OF_CUSTOMERS}",
            ),
            [],
        ),
        # Many orders have a lower number.
        (
            (
                "customer",
                f"left join orders on {_ORDERS_OF_CUSTOMERS}",
                "left join lineitem on lineitem.l_orderkey > orders.o_orderkey",
            ),
            ["c_mktsegment"],
        ),
        # Of several orders beside a line only the first has its customer.
        (
            (
                "customer",
                f"right join orders on orders.o_orderkey == 1 and {_ORDERS_OF_CUSTOMERS}",
                "right join lineitem on lineitem.l_orderkey == orders.o_custkey",
            ),
            ["c_mktsegment"],
        ),
        # A line without an order stands beside each customer.
        (
            (
                "orders",
                f"right join lineitem on {_LINES_OF_ORDERS}",
                f"left join customer on {_ORDERS_OF_CUSTOMERS} or orders.o_custkey is None",
            ),
            ["c_mktsegment"],
        ),
    ],
)
def test_a_row_with_one_partner_at_each_join_adds_up(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    rows: tuple[str, ...],
    overlap: list[str],
) -> None:
    read = "\n    ".join(rows)
    text = (
        "model lineitem:\n    line_count = count()\n\n"
        f"query q:\n    from {read}\n    group by customer.c_mktsegment\n"
        "    select:\n        customer.c_mktsegment\n        lineitem.line_count\n"
    )
    file = _file(tmp_path, capsys, text, "postgres")
    assert file["errors"] == []
    for found in (
        file["artifacts"][-1]["measures"],
        _project(tmp_path / "p", capsys, text)["measures"],
    ):
        [output] = found["outputs"]
        assert (output["overlap_keys"], output["additive"]) == (overlap, not overlap)


@pytest.mark.parametrize(
    ("join", "key", "overlap"),
    [
        # An order has its own lines and the lines of others.
        ("cross join lineitem", "LineOrder(lineitem, orders)", True),
        ("cross join lineitem", "1 if LineOrder(lineitem, orders) else 0", True),
        # It can have lines of both kinds.
        (f"left join lineitem on {_LINES_OF_ORDERS}", "Bulk(lineitem)", True),
        (f"left join lineitem on {_LINES_OF_ORDERS}", "lineitem.bulk", True),
        (f"left join lineitem on {_LINES_OF_ORDERS}", "Costly(orders)", False),
        (f"left join lineitem on {_LINES_OF_ORDERS}", "costly", False),
    ],
)
def test_a_group_key_that_calls_a_relationship_reads_its_rows(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    join: str,
    key: str,
    overlap: bool,
) -> None:
    text = (
        "relationship Bulk(line: Line):\n    line.l_quantity > 100\n\n"
        "relationship Costly(o: Order):\n    o.o_totalprice > 100\n\n"
        "model orders:\n    lines = lineitem on LineOrder(lines, orders)\n"
        "    costly = 1 if Costly(orders) else 0\n    order_count = count()\n\n"
        "model lineitem:\n    bulk = 1 if Bulk(lineitem) else 0\n\n"
        f"query q:\n    from orders\n    {join}\n"
        f"    let kind = {key}\n    group by kind\n"
        "    select:\n        kind\n        orders.order_count\n"
    )
    file = _file(tmp_path, capsys, text, "postgres")
    assert file["errors"] == []
    for found in (
        file["artifacts"][-1]["measures"],
        _project(tmp_path / "p", capsys, text)["measures"],
    ):
        [output] = found["outputs"]
        assert output["overlap_keys"] == (["kind"] if overlap else [])
        assert output["additive"] is not overlap


_MEANS = """model orders:
    lines = lineitem on LineOrder(lines, orders)
    order_count = count()
    order_total = sum(o_totalprice)
    top_price = max(o_totalprice)

model lineitem:
    mean = avg(l_quantity)
    rate = max(l_discount)
    exact = round(mean * 0.06, 2)

"""


@pytest.mark.parametrize(
    ("target", "value", "detail", "accepted"),
    [
        # The exact product of an average and a sum has the digits of two sums.
        (
            "mysql",
            "round(lines.mean * order_total, 2)",
            "decimal_digits_limit_exceeded",
            "round(round(lines.mean, 6) * order_total, 2)",
        ),
        # Of two fractions each rounds first, at 12 places. The product has 24, and SQLite holds 18.
        (
            "sqlite",
            "round(lines.mean * (order_total / 12), 2)",
            "decimal_scale_limit_exceeded",
            "round(lines.mean * round(order_total / 12, 4), 2)",
        ),
    ],
)
def test_a_target_refuses_a_rounded_average_with_more_digits_than_it_holds(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    target: str,
    value: str,
    detail: str,
    accepted: str,
) -> None:
    for text, refused in ((value, [detail]), (accepted, [])):
        for more in ("", ", order_count"):
            query = "query q:\n    from orders\n    group by o_orderkey\n    select "
            query += f"x = {text}{more}\n"
            found = _project(tmp_path / "p", capsys, _MEANS + query, target)
            blockers = found.get("blockers", [])
            assert [item["subject"]["detail"] for item in blockers] == refused
            assert found["status"] == ("BLOCKED" if refused else "VERIFIED")


_OWN_MEAN = """model orders:
    lines = lineitem on LineOrder(lines, orders)
    price = sum(o_totalprice)
    mean_price = avg(o_totalprice)

model lineitem:
    line_count = count()

"""


@pytest.mark.parametrize("target", (*PLANNED, "sqlite"))
@pytest.mark.parametrize(
    "value",
    [
        "round(mean_price, 2) * max(price) window()",
        "round(mean_price, 2) - lag(price) window(order by o_orderkey)",
        "round(mean_price, 2) if rank() window(order by price) < 3 else None",
    ],
)
def test_a_rounded_average_in_an_output_with_a_window_reads_its_rows_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str, value: str
) -> None:
    """Its sum and its count stand in the part of the average, which the JOIN of a path repeats no
    more than the average itself."""

    query = "query q:\n    from orders\n    group by o_orderkey\n    select:\n"
    query += f"        o_orderkey\n        r = {value}\n"
    for more in ("", "        lines.line_count\n"):
        text = _OWN_MEAN + query + more
        if target != "sqlite":  # a single SQLite file adds up no Decimal
            assert _file(tmp_path, capsys, text, target)["errors"] == []
        found = _project(tmp_path / "p", capsys, text, target)
        assert found["status"] == "VERIFIED", found["diagnostics"]
    # An average that the author writes over a JOIN counts an order once for each line.
    joined = query.replace("mean_price", "avg(orders.o_totalprice)").replace(
        "    from orders\n",
        "    from orders\n    let l = lineitem\n    left join l on LineOrder(l, orders)\n",
    )
    found = _project(tmp_path / "j", capsys, _OWN_MEAN + joined, target)
    codes = {item["code"] for item in found["diagnostics"]}
    assert (found["status"], "PIE-S2333" in codes) == ("BLOCKED", True), codes


@pytest.mark.parametrize("target", PLANNED)
@pytest.mark.parametrize(
    "value",
    [
        "lines.exact",
        "round(lines.mean * lines.rate, 2)",
        "round(lines.mean * top_price, 2)",
    ],
)
@pytest.mark.parametrize("window", ["", "lines.mean * max(lines.rate) window()"])
def test_a_file_rounds_an_average_over_subtotals_as_it_does_alone(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    target: str,
    value: str,
    window: str,
) -> None:
    """Over several grouping sets one query of a file rounds the average first and warns of it, unless
    an output computes with a window and an average. Another measure changes neither."""

    query = (
        "query q:\n    from orders\n    group by rollup(o_custkey, o_orderpriority)\n"
        f"    select:\n        o_custkey\n        o_orderpriority\n        r = {value}\n"
        + (f"        w = {window}\n" if window else "")
    )
    read = []
    for more in ("", "        order_count\n"):
        found = _file(tmp_path, capsys, _MEANS + query + more, target)
        assert found["errors"] == []
        sql = found["artifacts"][-1]["sql"].replace("`", '"')
        shown = next(line for line in sql.splitlines() if ' AS "r"' in line)
        codes = {item["code"] for item in found["diagnostics"]}
        # The binding of a part has a `$`, and no column has one.
        read.append((set(re.findall(r'"(\w+)"', shown)), "PIE-S2115" in codes))
    assert read[0] == read[1]
    columns, warned = read[0]
    exact = {"sum_l_quantity", "count_l_quantity"}
    assert columns & {"avg_l_quantity", *exact} == (
        exact if window else {"avg_l_quantity"}
    )
    assert warned is not bool(window)


def test_the_private_relations_of_a_long_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """PostgreSQL cuts a name behind 63 bytes, and two of a plan would be one; the premises of the query
    are found under its private name too."""

    long = "q" * 60
    text = _model("m03").replace("query q:", f"query {long}:")
    path = tmp_path / "query.pietto"
    path.write_text(schema("postgres") + text, encoding="utf-8")
    main(["emit-sql", str(path), "--dialect", "postgres", "--format", "json"])
    [artifact] = json.loads(capsys.readouterr().out)["artifacts"]
    names = set(re.findall(r'"(\$[^"]+)" AS \(', artifact["sql"]))
    assert len(names) == 2 and all(len(name.encode()) <= 63 for name in names)
    main(
        ["emit-sql", str(path), "--kind", "check", "--name", long]
        + ["--dialect", "postgres", "--format", "json"]
    )
    checks = json.loads(capsys.readouterr().out)["checks"]
    found = {item["name"] for item in checks if "measure" in item["roles"]}
    assert found == {"customer.customer_key", "nation.nation_key", "orders.order_key"}


def test_groups_of_a_folding_collation_meet_by_their_bytes(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """`a` and `A` are two groups in each SELECT and in their JOIN, whatever the column says."""

    text = schema("mysql") + _model("m03")
    root = write_project(tmp_path / "p", "mysql", {"main.pietto": text})
    contract = root / "contract.json"
    declared = contract.read_text(encoding="utf-8")
    assert "utf8mb4_0900_bin" in declared
    contract.write_text(
        declared.replace("utf8mb4_0900_bin", "utf8mb4_0900_ai_ci"), encoding="utf-8"
    )
    # Each SELECT shows its key with the collation, which the file does not read off a contract.
    for found, named in (
        (_emitted(root, capsys, "mysql")["sql"], 0),
        (_file(tmp_path, capsys, _model("m03"), "mysql")["artifacts"][-1]["sql"], 2),
    ):
        assert found.count(") COLLATE utf8mb4_0900_bin AS ") == 2, found
        grouped = re.findall(r"GROUP BY\s+(\S+)( COLLATE utf8mb4_0900_bin)?", found)
        assert [binary != "" for _, binary in grouped] == [True, True], found
        [met] = re.findall(r"LEFT JOIN [^)]+? ON \(([^)]+<=>[^)]+)\)", found)
        assert met.count("COLLATE utf8mb4_0900_bin") == named


FIELDS = ("o_orderkey", "o_custkey", "o_totalprice")
_SELECTED = "".join(f"        {name}\n" for name in FIELDS)
_OVER = """
model lineitem:
    line_quantity = sum(l_quantity)

model base:
    customer = customer on customer.c_custkey == o_custkey
    lines = lineitem on lines.l_orderkey == o_orderkey
    own_count = count()

query q:
    from base
    group by {key}
    select:
        {key}
        own_count
"""
_EVERY_ROW = "LIMIT 18446744073709551615"


@pytest.mark.parametrize(
    "stored",
    (
        f"    from orders\n    select:\n{_SELECTED}    order by o_orderkey\n    limit 7\n",
        "    from orders\n    group by o_orderkey, o_custkey\n    select:\n"
        "        o_orderkey\n        o_custkey\n        o_totalprice = max(o_totalprice)\n",
    ),
    ids=("limit", "groups"),
)
def test_mysql_computes_a_stored_input_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], stored: str
) -> None:
    query = _OVER.format(key="customer.c_mktsegment")
    text = "table base:\n" + stored + query + "        lines.line_quantity\n"
    project = _project(tmp_path / "p", capsys, text, "mysql")
    assert project["status"] == "VERIFIED", project
    file = _file(tmp_path, capsys, text, "mysql")
    assert file["errors"] == []
    for sql in (project["sql"], file["artifacts"][-1]["sql"]):
        assert len(re.findall(r"`orders`", sql)) == 1, sql
        assert _EVERY_ROW in sql, sql


_SET = f"""table few:
    from orders
    where o_custkey > 1
    select:
{_SELECTED}
table dear:
    from orders
    where o_totalprice > 10
    select:
{_SELECTED}
table base:
    intersect distinct few, dear
"""


@pytest.mark.parametrize(
    ("key", "more", "measure"),
    (
        ("o_custkey", "        lines.line_quantity\n", "lines.line_quantity"),
        # The keys of the orders and their values are two SELECTs.
        ("lines.l_shipmode", "", "own_count"),
    ),
)
def test_mysql_refuses_a_plan_over_a_set_at_the_measure(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    key: str,
    more: str,
    measure: str,
) -> None:
    text = _SET + _OVER.format(key=key) + more
    found = _project(tmp_path / "p", capsys, text, "mysql")
    assert found["status"] == "BLOCKED"
    [blocker] = found["blockers"]
    assert (blocker["code"], blocker["subject"]["detail"]) == ("PIE-B1003", DETAIL)
    lines = (schema("mysql") + text).splitlines()
    place = blocker["location"]
    assert lines[place["line"] - 1][place["column"] - 1 :].startswith(measure)
    assert [lines[each["line"] - 1] for each in blocker["related"]] == ["table base:"]
    assert blocker["suggestion"].startswith(f"{measure}: Each SELECT of this query")
    # The ways out: a relation that MySQL stores, one SELECT, a file, and PostgreSQL.
    stored = text.replace("table base:\n", "table both:\n").replace(
        "model base:",
        f"table base:\n    from both\n    select distinct:\n{_SELECTED}\nmodel base:",
    )
    alone = _SET + _OVER.format(key="o_custkey")
    for place, (other, target) in enumerate(
        ((stored, "mysql"), (alone, "mysql"), (text, "postgres"))
    ):
        made = _project(tmp_path / str(place), capsys, other, target)
        assert made["status"] == "VERIFIED", made
    assert _file(tmp_path, capsys, text, "mysql")["errors"] == []


def test_a_set_that_the_author_reads_twice_keeps_its_refusal(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    query = _OVER.format(key="other.o_custkey").replace(
        "    group by",
        "    let other = base\n    inner join other on other.o_orderkey == base.o_orderkey\n    group by",
    )
    query = query.replace("        own_count\n", "        base.own_count\n")
    text = _SET + query + "        base.lines.line_quantity\n"
    found = _project(tmp_path / "p", capsys, text, "mysql")
    [blocker] = found["blockers"] or [found]
    assert blocker["subject"]["detail"] == "relation_read_limit_exceeded"


@pytest.mark.parametrize("beside", ("", "        order_count\n"))
def test_an_aggregate_that_mysql_lacks_is_refused_at_the_measure(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], beside: str
) -> None:
    """One SELECT and several name the same place."""

    models = MODELS.replace(
        "model lineitem:\n", "model lineitem:\n    spread = stddev(l_linenumber)\n"
    )
    query = (
        "query q:\n    from orders\n    group by o_custkey\n    select:\n"
        f"        o_custkey\n{beside}        lines.spread\n"
    )
    found = _project(tmp_path / "p", capsys, models + query, "mysql")
    [blocker] = found["blockers"]
    assert blocker["subject"]["detail"] == "stddev_int_not_admitted"
    line = (schema("mysql") + models + query).splitlines()[
        blocker["location"]["line"] - 1
    ]
    assert line.strip() == "lines.spread"

"""The SQL of queries that read members of models (Q15): each is the SQL of the query that an author
would write with the JOINs, on every target and in both modes; a plan of more than one SELECT is
refused by name."""

from __future__ import annotations

from decimal import Decimal
import json
import re
from pathlib import Path
import sqlite3
from typing import Any

import pytest

from _pietto_sql_measures import (
    FIELDS,
    MODELS,
    PAIRS,
    RELATIONSHIPS,
    ROWS,
    SHAPES,
    TARGETS,
    schema,
    sources,
    write_project,
)
from pietto.cli import main
from pietto.execution import compile_query

import _pietto_sql_emission_public as emission_public

FILE_TARGETS = ("postgres", "mysql", "sqlite")
# A single file for SQLite has no Decimal sum, product or quotient.
IN_A_SQLITE_FILE = {"dimension_key", "existence", "extreme", "window_key"}
# The independent reader of the documents has no month of MySQL, no window over groups and no
# `any(...)` that a definition or a path rewrites, with the JOINs written out or without.
UNREAD = {
    "postgres": {"ranked", "existence", "let_of_a_path"},
    "mysql": {"ranked", "existence", "extreme", "m09", "dimension_key", "rows"}
    | {"window_key", "let_of_a_path"},
}
# These read paths and dimensions, and no measure.
WITHOUT_A_MEASURE = {"many_side_key", "rows", "window_key"}
# In one SELECT a measure of each, or what the rest of the query aggregates, would repeat.
MERGED = {
    "m03": (
        "    from orders\n    group by customer.nation.n_name\n    select:\n"
        "        customer.nation.n_name\n        order_total\n"
        "        line_quantity = lines.line_quantity\n"
    ),
    "a_count": (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        n = count()\n        lines.line_count\n"
    ),
    "a_count_by_a_test": (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        '        n = sum(1 for o in group if o.o_orderpriority == "1-URGENT")\n'
        "        lines.line_count\n"
    ),
    "by_ship_mode": (
        "    from orders\n    let mode = lines.l_shipmode\n    group by mode\n    select:\n"
        "        mode\n        order_total\n"
    ),
    "a_count_beside_a_measure_of_a_measure": (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        n = count()\n        more_lines\n"
    ),
    "customers_of_orders": (
        "    from orders\n    select:\n        n = customer.customers\n"
    ),
}


def _file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str, text: str
) -> Any:
    path = tmp_path / "query.pietto"
    path.write_text(text, encoding="utf-8")
    main(["emit-sql", str(path), "--dialect", target, "--format", "json"])
    return json.loads(capsys.readouterr().out)


def _project(
    root: Path, capsys: pytest.CaptureFixture[str], target: str, module: str
) -> Any:
    main(
        ["emit-sql", "--project", str(root), "--module", module, "--kind", "query"]
        + ["--name", "q", "--dialect", target]
        + ["--emission-contract", "contract.json", "--format", "json"]
    )
    return json.loads(capsys.readouterr().out)


@pytest.mark.parametrize("target", FILE_TARGETS)
@pytest.mark.parametrize("name", PAIRS)
def test_a_file_writes_the_joins_of_the_paths(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str, target: str
) -> None:
    if target == "sqlite" and name not in IN_A_SQLITE_FILE:
        pytest.skip("a single file for SQLite has no Decimal sum")
    read, written = PAIRS[name]
    over = _file(
        tmp_path, capsys, target, schema(target) + MODELS + "query q:\n" + read
    )
    joined = _file(tmp_path, capsys, target, schema(target) + "query q:\n" + written)
    assert [d for d in over["diagnostics"] if d["severity"] == "error"] == []
    assert over["artifacts"][0]["sql"] == joined["artifacts"][0]["sql"]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("name", PAIRS)
def test_a_project_writes_the_joins_of_the_paths(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str, target: str
) -> None:
    read, written = PAIRS[name]
    files = {"main.pietto": schema(target) + MODELS + "query q:\n" + read}
    over = _project(
        write_project(tmp_path / "a", target, files), capsys, target, "main.pietto"
    )
    files = {"main.pietto": schema(target) + "query q:\n" + written}
    joined = _project(
        write_project(tmp_path / "b", target, files), capsys, target, "main.pietto"
    )
    assert over["status"] == joined["status"] == "VERIFIED"
    assert over["sql"] == joined["sql"]
    assert "measures" not in joined
    if name in WITHOUT_A_MEASURE:
        assert "measures" not in over
    else:
        assert over["measures"]["plan"] == "direct"
    if name not in UNREAD.get(target, PAIRS):
        text = json.dumps(over, separators=(",", ":"), ensure_ascii=False) + "\n"
        emission_public.decode_public(text.encode("utf-8"))


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("name", ["existence", "ranked", "explicit_join"])
def test_a_query_over_a_model_is_compiled_for_execution(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str, target: str
) -> None:
    """The compiled form counts the JOINs before each `any(...)`, those of the paths too."""

    text = schema(target) + MODELS + "query q:\n" + PAIRS[name][0]
    root = write_project(tmp_path / "p", target, {"main.pietto": text})
    query = compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="q",
        dialect=target,
        emission_contract="contract.json",
    )
    emitted = _project(root, capsys, target, "main.pietto")
    assert query.emission is not None
    assert json.loads(query.emission)["sql"] == emitted["sql"]


@pytest.mark.parametrize("target", TARGETS)
def test_a_parameter_with_the_name_of_a_path_changes_nothing(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """`lines` is the parameter; `lines.l_linenumber` and `for l in lines` read the path."""

    found = []
    for name in ("lines", "least"):
        text = (
            schema(target) + MODELS + f"query q({name}: Int):\n    from orders\n"
            f"    where any(l.l_linenumber > {name} for l in lines)\n"
            "    group by customer.c_mktsegment\n    select:\n"
            "        customer.c_mktsegment\n        top = max(lines.l_linenumber)\n"
        )
        root = write_project(tmp_path / name, target, {"main.pietto": text})
        found.append(_project(root, capsys, target, "main.pietto"))
    assert found[0]["status"] == "VERIFIED"
    assert found[0]["sql"] == found[1]["sql"]


@pytest.mark.parametrize("target", TARGETS)
def test_a_reader_needs_only_the_model(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """The relations and relationships of the paths are names of the model's module alone."""

    read, written = PAIRS["m03_orders"]
    base = (
        "export shape Nation, shape Customer, shape Order, shape Line\n"
        "export source nation, source customer, source orders, source lineitem\n"
        "export relationship LineOrder, relationship OrderCustomer, "
        "relationship CustomerNation\n"
        + SHAPES
        + sources(target)
        + "\n"
        + RELATIONSHIPS
    )
    model = (
        'from "base.pietto" import source nation, source customer, source orders, '
        "source lineitem\n"
        'from "base.pietto" import relationship LineOrder, relationship OrderCustomer, '
        "relationship CustomerNation\n"
        + MODELS
        + "export model customer, model orders, model lineitem\n"
    )
    files = {
        "base.pietto": base,
        "model.pietto": model,
        "main.pietto": 'from "model.pietto" import model orders\nquery q:\n' + read,
    }
    root = write_project(tmp_path / "a", target, files, "base.pietto")
    over = _project(root, capsys, target, "main.pietto")
    files = {"main.pietto": schema(target) + "query q:\n" + written}
    joined = _project(
        write_project(tmp_path / "b", target, files), capsys, target, "main.pietto"
    )
    assert over["sql"] == joined["sql"]


def test_the_measures_of_a_direct_plan(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = schema("postgres") + MODELS + "query q:\n" + PAIRS["m03_orders"][0]
    root = write_project(tmp_path / "p", "postgres", {"main.pietto": text})
    project = _project(root, capsys, "postgres", "main.pietto")["measures"]
    relation = {"module": "main.pietto", "kind": "source", "name": "orders"}
    joins = [
        {
            "from": "orders",
            "path": ["customer"],
            "cardinality": "one",
            "key": {"name": "customer_key", "fields": ["c_custkey"]},
        },
        {
            "from": "orders",
            "path": ["customer", "nation"],
            "cardinality": "one",
            "key": {"name": "nation_key", "fields": ["n_nationkey"]},
        },
    ]
    output = {
        "member": {"module": "main.pietto", "model": "orders", "name": "order_count"},
        "read": "order_count",
        "branch": 0,
        "aggregate": "count",
        "empty": "0",
        "additive": True,
        "overlap_keys": [],
    }
    assert project == {
        "plan": "direct",
        "group_keys": ["n_name"],
        "branches": [
            {
                "branch": 0,
                "strategy": "direct",
                "anchor": {"binding": "orders", "path": [], "relation": relation},
                "grain_key": None,
                "joins": joins,
                "reverse": [],
                "covers_groups": True,
            }
        ],
        "outputs": [
            {"output": "orders"} | output,
            {"output": "order_total"}
            | output
            | {
                "member": output["member"] | {"name": "order_total"},
                "read": "order_total",
                "aggregate": "sum",
            },
        ],
        "totals": [],
    }
    found = _file(tmp_path, capsys, "postgres", text)
    own = found["artifacts"][0]["measures"]
    assert own["branches"][0]["joins"] == joins and own["plan"] == "direct"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("name", MERGED)
def test_every_target_writes_a_plan_of_several_selects(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str, target: str
) -> None:
    query = MERGED[name]
    models = MODELS.replace(
        "model customer:\n", "model customer:\n    customers = count()\n"
    ).replace(
        "model orders:\n", "model orders:\n    more_lines = lines.line_count + 1\n"
    )
    text = schema(target) + models + "query q:\n" + query
    root = write_project(tmp_path / "p", target, {"main.pietto": text})
    assert main(["check", "--project", str(root)]) == 0
    capsys.readouterr()
    found = _project(root, capsys, target, "main.pietto")
    assert found["status"] == "VERIFIED", found
    assert found["measures"]["plan"] == "merged"


@pytest.mark.parametrize("name", ["a_count", "a_count_by_a_test"])
def test_a_count_of_the_query_has_no_rows_of_a_measure(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """PostgreSQL has a SELECT for the lines, and the one that counts orders reads no line."""

    text = schema("postgres") + MODELS + "query q:\n" + MERGED[name]
    root = write_project(tmp_path / "p", "postgres", {"main.pietto": text})
    [artifact] = _file(tmp_path, capsys, "postgres", text)["artifacts"]
    project = _project(root, capsys, "postgres", "main.pietto")
    assert project["status"] == "VERIFIED"
    for found in (artifact, project):
        assert found["measures"]["plan"] == "merged"
        assert found["sql"].count("lineitem") <= 3
        [count] = re.findall(r"COUNT\([^;]*?GROUP BY", found["sql"])[:1]
        assert "lineitem" not in count


RULE = """check c1:
    from orders
    group by o_custkey
    select:
        o_custkey
        {}
    ensure {} > 0
"""


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("behind", [False, True], ids=["own", "behind a table"])
def test_a_data_rule_counts_each_row_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], behind: bool, target: str
) -> None:
    """Two measures have a SELECT each, and one alone has one: a check adds a `count()` of its
    own where it sees no aggregate, which counts nothing that a reader sees."""

    def emitted(rule: str) -> list[tuple[int, Any]]:
        text = schema(target) + MODELS + rule
        root = write_project(tmp_path / "p", target, {"main.pietto": text})
        command = ["--kind", "check", "--name", "c1", "--dialect", target]
        command += ["--format", "json"]
        found = []
        if target in FILE_TARGETS:
            code = main(["emit-sql", str(root / "main.pietto"), *command])
            found.append((code, json.loads(capsys.readouterr().out)))
        command += ["--project", str(root), "--module", "main.pietto"]
        code = main(["emit-sql", *command, "--emission-contract", "contract.json"])
        return [*found, (code, json.loads(capsys.readouterr().out))]

    both = "lines.line_count\n        order_count"
    if behind:
        table = RULE[: RULE.index("    ensure")].replace("check c1", "table t")
        rule = (
            table.format(both) + "\ncheck c1:\n    from t\n    ensure order_count > 0\n"
        )
    else:
        rule = RULE.format(both, "order_count")
    for written in (rule, RULE.format("lines.line_count", "line_count")):
        *of_file, (code, project) = emitted(written)
        assert [found[0] for found in of_file] == [0] * (target in FILE_TARGETS)
        assert code == 0 and project["status"] == "VERIFIED"
        assert project["diagnostics"] == []


@pytest.mark.parametrize("target", FILE_TARGETS)
def test_a_long_way_has_a_name_that_every_target_takes(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """The author never wrote the name of the JOIN."""

    way = "the_order_that_comes_after_it"
    models = MODELS.replace(
        "model orders:\n",
        f"model orders:\n    {way} = orders on {way}.o_orderkey == orders.o_custkey\n",
    )
    query = f"query q:\n    from orders\n    select k = {way}.{way}.{way}.o_orderkey\n"
    found = _file(tmp_path, capsys, target, schema(target) + models + query)
    assert found["diagnostics"] == []


BAND = (
    "model orders:\n",
    'model orders:\n    band = "big" if o_totalprice > 60 else "small"\n'
    "    mean = order_total / order_count if order_count > 0 else None\n"
    "    nations = sum(customer.c_nationkey)\n"
    "    ahead = o_orderkey - o_custkey\n    farthest = min(ahead)\n"
    '    urgent = o_orderpriority == "1-URGENT"\n    segment = customer.c_mktsegment\n'
    "    paid = 1 if o_totalprice > 0 else 0\n"
    "    same = orders on same.o_custkey == orders.o_custkey\n",
)
HEAVY = ("model lineitem:\n", "model lineitem:\n    heavy = l_quantity > 2\n")
# name: (the query, its rows over the rows of the helper).
RESULTS: dict[str, tuple[str, list[tuple[object, ...]]]] = {
    "no rows": (
        "    from orders\n    where o_orderkey == -1\n    select:\n        order_count\n"
        "        order_total\n        mean\n        urgent_total\n",
        [(0, "0.00", None, "0.00")],
    ),
    "rows without a match": (
        "    from orders\n    where o_orderkey >= 5\n    group by o_orderkey\n    select:\n"
        "        o_orderkey\n        lines.line_count\n        lines.line_quantity\n"
        "    order by o_orderkey\n",
        [(5, 2, "11.00"), (6, 0, "0.00"), (9, 0, "0.00")],
    ),
    "a dimension of a missing row": (
        "    from lineitem\n    group by order.band\n    select:\n        order.band\n"
        "        line_count\n    order by band nulls last\n",
        [("big", 3), ("small", 3), (None, 1)],
    ),
    # It adds the value once for each order, however many orders a customer has.
    "a measure of values behind a path": (
        "    from orders\n    group by customer.c_mktsegment\n    select:\n"
        "        customer.c_mktsegment\n        nations\n"
        "    order by c_mktsegment nulls first\n",
        [(None, 0), ("AUTO", 11), ("BUILD", 10)],
    ),
    "a measure in a block": (
        "    let totals:\n        from orders\n        group by customer.c_mktsegment\n"
        "        select:\n            segment = customer.c_mktsegment\n            order_total\n"
        "    from totals\n    where segment is not None\n    select segment, order_total\n"
        "    order by segment\n",
        [("AUTO", "160.00"), ("BUILD", "120.00")],
    ),
    "a table that reads members": (
        "    from late\n    group by segment\n    select segment, n = count()\n"
        "    order by segment nulls last\n",
        [("AUTO", 2), ("BUILD", 2), (None, 1)],
    ),
    # Each row of the table counts, though it repeats rows of `orders`.
    "a count over a table that stores a JOIN": (
        "    from shipped\n    group by k\n    select k, pieces\n    order by k\n",
        [(10, 3), (20, 1), (30, 1), (40, 3), (77, 1)],
    ),
    # Only `having`, `order by` and a window over groups read outputs.
    "an output with the name of a measure": (
        "    from orders\n    group by o_custkey\n    select:\n"
        "        order_count = o_custkey\n        n = order_count * 2\n"
        "    order by order_count\n",
        [(10, 4), (20, 2), (30, 2), (40, 4), (77, 2)],
    ),
    # The row of `any(...)` hides the input, whose fields its path compares.
    "a row of any(...) with the name of the input": (
        "    from orders\n    where any(orders.l_quantity > 4 for orders in lines)\n"
        "    select o_orderkey\n    order by o_orderkey\n",
        [(3,), (5,)],
    ),
    "no such row": (
        "    from orders\n    where not any(orders.l_quantity > 4 for orders in lines)\n"
        "    select o_orderkey\n    order by o_orderkey\n",
        [(1,), (2,), (4,), (6,), (9,)],
    ),
    "a row around another one with the name of the input": (
        "    from orders\n    where any(any(l.l_quantity > 4 for l in lines) for orders in nation)\n"
        "    select o_orderkey\n    order by o_orderkey\n",
        [(3,), (5,)],
    ),
    "a path inside a negative test whose row hides the input": (
        "    from orders\n"
        "    where not any(any(l.l_quantity > 4 for l in lines) for orders in nation)\n"
        "    select o_orderkey\n    order by o_orderkey\n",
        [(1,), (2,), (4,), (6,), (9,)],
    ),
    "an extreme of numbers of fields": (
        "    from customer\n    let o = orders\n    left join o on OrderCustomer(o, customer)\n"
        "    group by c_custkey\n    select c_custkey, o.farthest\n    order by c_custkey\n",
        [(10, -9), (20, -17), (30, -26), (40, -35)],
    ),
    "a test of a dimension of the group": (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        n = sum(1 for o in group if o.urgent)\n"
        '        autos = sum(1 for o in group if o.segment == "AUTO")\n'
        "    order by o_custkey\n",
        [(10, 1, 2), (20, 1, 0), (30, 0, 1), (40, 1, 0), (77, 0, 0)],
    ),
    "a test of the group beside a path": (
        "    from orders\n    group by customer.c_mktsegment\n    select:\n"
        "        customer.c_mktsegment\n"
        "        paid = sum(o.o_totalprice for o in group if o.o_totalprice > 40)\n"
        "    order by c_mktsegment nulls first\n",
        [(None, "0.00"), ("AUTO", "150.00"), ("BUILD", "70.00")],
    ),
    # The groups are of the rows of a JOIN, and each field and dimension is one input's.
    "tests of the group over a written JOIN": (
        "    from orders\n    let l = lineitem\n"
        "    left join l on l.l_orderkey == orders.o_orderkey\n    group by o_custkey\n"
        "    select:\n        o_custkey\n"
        "        a = sum(g.l_quantity for g in group if g.o_totalprice > 40)\n"
        "        b = sum(1 for g in group if g.l_quantity > 2)\n"
        "        c = sum(1 for g in group if g.heavy)\n"
        "        d = sum(g.l_quantity for g in group if g.urgent)\n    order by o_custkey\n",
        [
            (10, "6.00", 1, 1, "3.00"),
            (20, "5.00", 1, 1, "5.00"),
            (30, "0.00", 0, 0, "0.00"),
            (40, "0.00", 2, 2, "0.00"),
            (77, "0.00", 0, 0, "0.00"),
        ],
    ),
    # Each order once, though the lines repeat it.
    "a sum of a dimension of constants beside many rows": (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        n = sum(paid)\n        lines.line_count\n    order by o_custkey\n",
        [(10, 2, 3), (20, 1, 1), (30, 1, 0), (40, 2, 2), (77, 1, 0)],
    ),
    "a generator over a dimension of constants beside many rows": (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        n = sum(o.paid for o in group if o.o_orderkey > 1)\n"
        "        lines.line_count\n    order by o_custkey\n",
        [(10, 1, 3), (20, 1, 1), (30, 1, 0), (40, 2, 2), (77, 1, 0)],
    ),
    # A row with the name of the input hides it, whose fields are those of the path's relation too.
    "a bare name of a row with the name of the input": (
        "    from orders\n    where any(o_orderkey > 4 for orders in same)\n"
        "    select o_orderkey\n    order by o_orderkey\n",
        [(5,), (6,), (9,)],
    ),
    "a bare name of such a row of a relation": (
        "    from orders\n    where any(o_orderkey > 4 for orders in late)\n"
        "    select o_orderkey\n    order by o_orderkey\n",
        [(1,), (2,), (3,), (4,), (5,), (6,), (9,)],
    ),
    "a count of the rows of a path": (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        n = count(1 if lines.l_quantity > 2 else None)\n    order by o_custkey\n",
        [(10, 1), (20, 1), (30, 0), (40, 2), (77, 0)],
    ),
    "a measure of the many side": (
        "    from orders\n    group by lines.l_shipmode\n    select:\n"
        "        lines.l_shipmode\n        lines.line_quantity\n"
        "    order by l_shipmode nulls first\n",
        [(None, "0.00"), ("AIR", "13.00"), ("RAIL", "5.00"), ("SHIP", "4.00")],
    ),
}
LATE = """table late:
    from orders
    where o_orderdate >= "1995-02-01"
    select:
        o_orderkey
        segment = customer.c_mktsegment

table shipped:
    from orders
    left join lineitem on LineOrder(lineitem, orders)
    select k = orders.o_custkey, lineitem.l_shipmode

model shipped:
    pieces = count()

"""


def _rows(sql: str) -> list[tuple[Any, ...]]:
    """What SQLite gives over the rows of the helper."""

    database = sqlite3.connect(":memory:")
    for table, fields in FIELDS.items():
        database.execute(f"CREATE TABLE {table} ({', '.join(f for f, _ in fields)})")
        # A Decimal is a whole number of its last places.
        rows = [
            [
                int(Decimal(value) * 100) if kind == "Decimal" else value
                for value, (_, kind) in zip(row, fields)
            ]
            for row in ROWS[table]
        ]
        marks = ", ".join("?" * len(fields))
        database.executemany(f"INSERT INTO {table} VALUES ({marks})", rows)
    found = database.execute(sql).fetchall()
    database.close()
    return found


@pytest.mark.parametrize("relation", ["a", "x"])
def test_a_group_field_keeps_its_input_beside_a_self_path(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], relation: str
) -> None:
    """Only order 2 has a match. Order 1 still contributes to the unmatched group."""

    text = (
        schema("sqlite")
        + f"""table {relation}:
    from orders
    select x = o_orderkey, k = o_custkey

model {relation}:
    p = {relation} on p.x == {relation}.x and {relation}.x == 2
    small = k < 11
    n = sum(1 for x in group if x.x < 3)
    s = sum(x.x for x in group if x.x < 3)
    passed = any(x.x < 3 for x in group)
    every = all(x.x < 3 for x in group)
    via = sum(1 for x in group if x.p.x < 3)
    matched = any(x.p.x < 3 for x in group)

query q:
    from {relation}
    group by p.k
    select p.k, n, s, passed, every, via, matched, also = sum(1 for small in group if small.small)
    order by k nulls last
"""
    )
    for source, errors in [
        (text, []),
        (text.replace("if x.x", "if x", 1), ["PIE-S2334"]),
    ]:
        file = _file(tmp_path, capsys, "sqlite", source)
        root = write_project(tmp_path / "p", "sqlite", {"main.pietto": source})
        project = _project(root, capsys, "sqlite", "main.pietto")
        for result in (file, project):
            assert [d["code"] for d in result["diagnostics"]] == errors
        if not errors:
            for sql in (file["artifacts"][-1]["sql"], project["sql"]):
                assert _rows(sql) == [
                    (10, 1, 2, 1, 1, 1, 1, 1),
                    (None, 1, 1, 1, 0, 0, 0, 1),
                ]


@pytest.mark.parametrize("target", TARGETS)
def test_a_measure_tests_a_relationship_in_an_aggregate_argument(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    text = (
        schema(target)
        + """shape Item:
    x: Int
    k: Int

relationship Active(r: Item):
    r.x < 3

table a:
    from orders
    select x = o_orderkey, k = o_custkey

model a:
    p = a on p.x == a.x and a.x == 2
    n = sum(1 if Active(a) else 0)

query q:
    from a
    group by p.k
    select p.k, n
    order by k nulls last
"""
    )
    root = write_project(tmp_path / "p", target, {"main.pietto": text})
    project = _project(root, capsys, target, "main.pietto")
    assert project["status"] == "VERIFIED", project["diagnostics"]
    if target == "sqlite":
        assert _rows(project["sql"]) == [(10, 1), (None, 1)]
        file = _file(tmp_path, capsys, target, text)
        assert _rows(file["artifacts"][-1]["sql"]) == [(10, 1), (None, 1)]
        scalar = text.replace("Active(a)", "abs(a) < 3")
        root = write_project(tmp_path / "s", target, {"main.pietto": scalar})
        for result in (
            _file(tmp_path, capsys, target, scalar),
            _project(root, capsys, target, "main.pietto"),
        ):
            assert [d["code"] for d in result["diagnostics"]] == ["PIE-S2102"]


@pytest.mark.parametrize("shadow", [False, True])
@pytest.mark.parametrize("relation", ["a", "x"])
def test_an_imported_measure_keeps_its_relationship(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], shadow: bool, relation: str
) -> None:
    predicates = """shape Input:
    x: Int

relationship Small(r: Input):
    r.x < 3

export relationship Small
"""
    model = (
        'from "predicates.pietto" import relationship Small as Active\n'
        + schema("sqlite")
        + f"""shape Item:
    x: Int

table {relation}:
    from orders
    select x = o_orderkey

model {relation}:
    n = sum(1 if Active({relation}) else 0)

export model {relation}, shape Item
"""
    )
    reader = f'from "model.pietto" import model {relation}'
    if shadow:
        reader += ", shape Item\nrelationship Active(r: Item):\n    r.x > 3"
    reader += f"\nquery q:\n    from {relation}\n    select n\n"
    files = {
        "predicates.pietto": predicates,
        "model.pietto": model,
        "main.pietto": reader,
    }
    root = write_project(tmp_path / "p", "sqlite", files, "model.pietto")
    result = _project(root, capsys, "sqlite", "main.pietto")
    assert result["status"] == "VERIFIED", result["diagnostics"]
    assert _rows(result["sql"]) == [(2,)]


@pytest.mark.parametrize("cycle", [False, True])
def test_an_invalid_relationship_of_an_imported_measure_stays_refused(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], cycle: bool
) -> None:
    """The reader's valid relationship cannot replace a failed expansion in the model."""
    model = schema("sqlite") + "shape Item:\n    x: Int\n"
    if cycle:
        model += "relationship Active(r: Item):\n    Active(r) and Active(r)\n"
        cause = "cycle"
    else:
        model += "relationship R0(r: Item):\n    r.x < 3\n"
        for i in range(1, 10):
            model += f"relationship R{i}(r: Item):\n    R{i - 1}(r) or R{i - 1}(r)\n"
        model += "relationship Active(r: Item):\n    R9(r)\n"
        cause = "expansion exceeds"
    model += (
        "table x:\n    from orders\n    select x = o_orderkey\n"
        "model x:\n    n = sum(1 if Active(x) else 0)\n"
        "export model x, shape Item\n"
    )
    reader = (
        'from "model.pietto" import model x, shape Item\n'
        "relationship Active(r: Item):\n    r.x > 3\n"
        "query q:\n    from x\n    select n\n"
    )
    files = {"model.pietto": model, "main.pietto": reader}
    root = write_project(tmp_path / "p", "sqlite", files, "model.pietto")
    result = _project(root, capsys, "sqlite", "main.pietto")
    assert result["status"] == "BLOCKED"
    first = result["diagnostics"][0]
    assert first["code"] == "PIE-S2604"
    assert first["location"]["path"] == "model.pietto"
    assert cause in first["message"]


@pytest.mark.parametrize("name", RESULTS)
def test_the_rows_of_a_query_over_a_model(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    query, expected = RESULTS[name]
    models = MODELS.replace(*BAND).replace(*HEAVY)
    text = schema("sqlite") + models + LATE + "query q:\n" + query
    root = write_project(tmp_path / "p", "sqlite", {"main.pietto": text})
    emission = _project(root, capsys, "sqlite", "main.pietto")
    assert emission["status"] == "VERIFIED", emission
    found = _rows(emission["sql"])
    decimals = [column["logical_type"] == "Decimal" for column in emission["columns"]]
    shown = [
        tuple(
            f"{value / 100:.2f}" if decimal and value is not None else value
            for value, decimal in zip(row, decimals)
        )
        for row in found
    ]
    assert shown == expected


TOTALLED = ("rollup(o_custkey)", "cube(o_custkey)", "grouping sets((o_custkey), ())")


@pytest.mark.parametrize("form", TOTALLED)
def test_a_measure_over_a_table_with_subtotals(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], form: str
) -> None:
    """The key is None in the total: a sum of that row alone is 0, and the key does not say that a row
    is there."""

    table = (
        "table t:\n    from orders\n    group by {}\n    select:\n        k = o_custkey\n"
        "        {}\n\nmodel t:\n    s = sum(k)\n    m = count()\n\nquery q:\n"
    )
    base = schema("sqlite") + table
    query = "    from t\n    group by n\n    select n, s\n    order by n\n"
    *_, artifact = _file(
        tmp_path, capsys, "sqlite", base.format(form, "n = count()") + query
    )["artifacts"]
    assert _rows(artifact["sql"]) == [(1, 127), (2, 50), (7, 0)]
    beside = (
        "    from nation\n    left join t on n_nationkey == 1\n    group by n_nationkey\n"
        "    select n_nationkey, t.m\n"
    )
    mean = "a = avg(o_orderkey)"
    [error] = _file(tmp_path, capsys, "sqlite", base.format(form, mean) + beside)[
        "diagnostics"
    ]
    assert error["code"] == "PIE-S2907"
    # Every set has the key.
    kept = "grouping sets((o_custkey, o_orderkey), (o_custkey))"
    there = (base.format(kept, mean) + beside).replace("    s = sum(k)\n", "")
    *_, artifact = _file(tmp_path, capsys, "sqlite", there)["artifacts"]
    assert _rows(artifact["sql"]) == [(1, 12), (2, 0), (3, 0), (4, 0)]
    for text, codes in ((base.format(form, mean) + beside, ["PIE-S2907"]), (there, [])):
        text = text.replace("sqlite.table", "postgres.table")
        root = write_project(tmp_path / "p", "postgres", {"main.pietto": text})
        found = _project(root, capsys, "postgres", "main.pietto")
        assert [item["code"] for item in found["diagnostics"]] == codes


# Each is None in no row of a table, and so says that a row is there; the last ones can be None.
THERE = (
    "keys",
    "keys * 2",
    "lines.numbers",
    "lines.line_count",
    "customer.met",
    "lines.first_line",
    "late",
    "max(o_orderkey) is None",
)
MAYBE = ("lines.furthest", "customer.kind", "max(o_orderkey)")


@pytest.mark.parametrize("item", [*THERE, *MAYBE])
def test_a_column_of_a_measure_says_that_a_row_is_there(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], item: str
) -> None:
    """A measure over a path without a row is 0 as one of no rows is; a dimension over it is None."""

    models = MODELS.replace(
        "model orders:\n",
        "model orders:\n    keys = sum(o_orderkey)\n    late = any(o.o_orderkey > 4 for o in group)\n",
    )
    models = models.replace(
        "model customer:\n",
        'model customer:\n    met = count()\n    kind = coalesce(c_mktsegment, "")\n',
    )
    models = models.replace(
        "model lineitem:\n",
        "model lineitem:\n    numbers = sum(l_linenumber)\n    furthest = max(l_linenumber)\n"
        "    first_line = coalesce(min(l_linenumber), 0)\n",
    )
    kind = ", customer.kind" if item == "customer.kind" else ""
    text = models + (
        f"table t:\n    from orders\n    group by customer.c_nationkey{kind}\n"
        f"    select:\n        k = customer.c_nationkey\n        s = {item}\n        top = max(o_custkey)\n\n"
        "model t:\n    m = count()\n\n"
        "query q:\n    from nation\n    left join t on t.k == n_nationkey\n"
        "    group by n_nationkey\n    select n_nationkey, t.m\n    order by n_nationkey\n"
    )
    in_file = _file(tmp_path, capsys, "sqlite", schema("sqlite") + text)
    root = write_project(
        tmp_path / "p", "sqlite", {"main.pietto": schema("sqlite") + text}
    )
    in_project = _project(root, capsys, "sqlite", "main.pietto")
    if item in MAYBE:
        for found in (in_file, in_project):
            assert [error["code"] for error in found["diagnostics"]] == ["PIE-S2907"]
        return
    for sql in (in_file["artifacts"][-1]["sql"], in_project["sql"]):
        assert _rows(sql) == [(1, 1), (2, 1), (3, 0), (4, 1)]


@pytest.mark.parametrize(
    ("item", "totals"),
    [
        ("order_count", (2, 0, 2)),
        ("keys", (3, 0, 11)),
        ("lines.line_count", (3, 0, 2)),
        ("latest_month", None),
    ],
)
def test_a_measure_of_an_outer_input_can_mark_a_table_row(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    item: str,
    totals: tuple[int, int, int] | None,
) -> None:
    """Nation 2 has a group without an order. Nation 3 has no group at all."""

    text = schema("sqlite") + MODELS.replace(
        "model orders:\n", "model orders:\n    keys = sum(o_orderkey)\n"
    )
    text += (
        "table t:\n    from customer\n"
        "    left join orders on o_custkey == c_custkey and o_orderkey != 3\n"
        "    group by c_nationkey\n    select:\n        k = max(c_nationkey)\n"
        f"        s = orders.{item}\n\n"
        "model t:\n    m = count()\n\n"
        "query q:\n    from nation\n    left join t on t.k == n_nationkey\n"
        "    group by n_nationkey\n    select n_nationkey, t.m, v = max(t.s)\n"
        "    order by n_nationkey\n"
    )
    _assert_outer_measure(tmp_path, capsys, text, totals)


@pytest.mark.parametrize(
    ("form", "measure", "totals"),
    [
        ("rollup(customer.c_nationkey)", "count()", (2, 0, 2)),
        ("cube(customer.c_nationkey)", "sum(o_orderkey)", (3, 0, 11)),
        ("grouping sets((customer.c_nationkey), ())", "lines.line_count", (3, 0, 2)),
        ("rollup(customer.c_nationkey)", "max(o_orderkey)", None),
    ],
)
def test_a_subtotal_key_does_not_make_another_inputs_measure_nullable(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    form: str,
    measure: str,
    totals: tuple[int, int, int] | None,
) -> None:
    text = schema("sqlite") + (
        "model lineitem:\n    line_count = count()\n\n"
        "model orders:\n    lines = lineitem on LineOrder(lines, orders)\n"
        f"    c_nationkey = {measure}\n\n"
        "table t:\n    from customer\n"
        "    left join orders on o_custkey == c_custkey and o_orderkey != 3\n"
        f"    group by {form}\n    select:\n        k = customer.c_nationkey\n"
        "        s = orders.c_nationkey\n\n"
        "model t:\n    m = count()\n\n"
        "query q:\n    from nation\n    left join t on t.k == n_nationkey\n"
        "    group by n_nationkey\n    select n_nationkey, t.m, v = max(t.s)\n"
        "    order by n_nationkey\n"
    )
    _assert_outer_measure(tmp_path, capsys, text, totals)


def _assert_outer_measure(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    text: str,
    totals: tuple[int, int, int] | None,
) -> None:
    file = _file(tmp_path, capsys, "sqlite", text)
    root = write_project(tmp_path / "p", "sqlite", {"main.pietto": text})
    project = _project(root, capsys, "sqlite", "main.pietto")
    if totals is None:
        for found in (file, project):
            assert [d["code"] for d in found["diagnostics"]] == ["PIE-S2907"]
        return
    first, second, fourth = totals
    for sql in (file["artifacts"][-1]["sql"], project["sql"]):
        assert _rows(sql) == [
            (1, 1, first),
            (2, 1, second),
            (3, 0, None),
            (4, 1, fourth),
        ]


@pytest.mark.parametrize("row", ["orders", "other"])
@pytest.mark.parametrize("source", ["orders.lines", "lines", "lineitem"])
@pytest.mark.parametrize("member", [False, True], ids=["field", "dimension"])
def test_a_bare_field_reads_only_the_visible_input_in_any(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    row: str,
    source: str,
    member: bool,
) -> None:
    """The row hides one of two inputs that have o_custkey and lacks that field itself."""

    text = schema("sqlite")
    if source != "lineitem" or member:
        text += MODELS
    text += "table other:\n    from orders\n    select o_orderkey, "
    if member:
        text += "k = o_custkey\n\nmodel other:\n    o_custkey = k\n\n"
    else:
        text += "o_custkey\n\n"
    text += (
        "query q:\n    from orders\n"
        "    left join other on other.o_orderkey == orders.o_orderkey + 1\n"
        f"    where any(o_custkey == 20 and l_linenumber > 0 for {row} in {source})\n"
        "    select orders.o_orderkey\n"
    )
    file = _file(tmp_path, capsys, "sqlite", text)
    root = write_project(tmp_path / "p", "sqlite", {"main.pietto": text})
    project = _project(root, capsys, "sqlite", "main.pietto")
    for sql in (file["artifacts"][-1]["sql"], project["sql"]):
        assert _rows(sql) == ([(2,)] if row == "orders" else [(3,)])


NESTED_ORDERS = """model orders:
    lines = lineitem on LineOrder(lines, orders)
    c_custkey = o_custkey + 1

"""


@pytest.mark.parametrize("source", ["orders.lines", "lines"])
@pytest.mark.parametrize("in_let", [False, True], ids=["select", "let"])
def test_nested_any_follows_the_input_path_under_a_row_of_its_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], source: str, in_let: bool
) -> None:
    """The outer row hides orders in the predicate, but the path still starts at orders."""

    test = f"any(any(c_custkey == 10 and x.l_linenumber > 1 for x in {source}) for orders in lineitem)"
    select = "    select o_orderkey, flag = "
    text = (
        schema("sqlite")
        + NESTED_ORDERS
        + (
            "query q:\n    from orders\n"
            "    left join customer on customer.c_custkey == orders.o_custkey\n"
            + (
                f"    let found = {test}\n{select}found\n"
                if in_let
                else f"{select}{test}\n"
            )
            + "    order by o_orderkey\n"
        )
    )
    root = write_project(tmp_path / "p", "sqlite", {"main.pietto": text})
    for command in (["--project", str(root)], [str(root / "main.pietto")]):
        main(["explain", *command, "--lineage", "--format", "json"])
        relations = json.loads(capsys.readouterr().out)["relations"]
        [query] = [item for item in relations if item["name"] == "q"]
        flag = query["outputs"][-1]
        assert [(v["leaf"]["source"], v["leaf"]["field"]) for v in flag["values"]] == [
            ("lineitem", "l_orderkey"),
            ("orders", "o_orderkey"),
            ("customer", "c_custkey"),
            ("lineitem", "l_linenumber"),
        ]
    file = _file(tmp_path, capsys, "sqlite", text)
    project = _project(root, capsys, "sqlite", "main.pietto")
    for sql in (file["artifacts"][-1]["sql"], project["sql"]):
        assert _rows(sql) == [(1, 1), (2, 0), (3, 0), (4, 0), (5, 0), (6, 0), (9, 0)]


@pytest.mark.parametrize("source", ["orders.lines", "lines", "lineitem"])
def test_a_nested_any_hides_the_outer_row_before_looking_for_its_fields(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], source: str
) -> None:
    """Neither the outer row's c_custkey nor the hidden dimension is a candidate."""

    text = (
        schema("sqlite")
        + NESTED_ORDERS
        + (
            "query q:\n    from orders\n"
            "    left join customer on customer.c_custkey == orders.o_custkey\n"
            "    where any(any(c_custkey == 10 and orders.l_linenumber > 1 "
            f"for orders in {source}) for orders in customer)\n"
            "    select o_orderkey\n    order by o_orderkey\n"
        )
    )
    file = _file(tmp_path, capsys, "sqlite", text)
    root = write_project(tmp_path / "p", "sqlite", {"main.pietto": text})
    project = _project(root, capsys, "sqlite", "main.pietto")
    for sql in (file["artifacts"][-1]["sql"], project["sql"]):
        assert _rows(sql) == ([(1,), (2,)] if source == "lineitem" else [(1,)])


# name: (what stands beside a test over a path, the query's rows or its refusal).
BESIDE_A_TEST = {
    "a set": ("query q:\n    union all ids, ids\n", [(1,), (1,)]),
    "a relation let": (
        "query q:\n    let one:\n        from ids\n        select k\n    from one\n"
        "    select k\n",
        [(1,)],
    ),
    "a relation let of its own": (
        "query q:\n    let one:\n        from orders\n"
        "        where any(l.l_linenumber > 1 for l in orders.lines)\n"
        "        select k = o_orderkey\n    from one\n    select k\n    order by k\n",
        "PIE-S2334",
    ),
}
TESTS_OF_A_PATH = {
    "where": "table x:\n    from orders\n    where {}\n    select o_orderkey\n\n",
    "let": "table x:\n    from orders\n    let late = {}\n    select o_orderkey, late\n\n",
    "select": "table x:\n    from orders\n    select o_orderkey, late = {}\n\n",
    "ensure": "check x:\n    from orders\n    ensure {}\n\n",
}


@pytest.mark.parametrize("clause", TESTS_OF_A_PATH)
@pytest.mark.parametrize("beside", BESIDE_A_TEST)
def test_a_test_over_a_path_leaves_the_file_its_other_forms(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], beside: str, clause: str
) -> None:
    """A relation let excludes ANY throughout its own block, even over a dotted path."""

    test = "any(l.l_linenumber > 1 for l in orders.lines)"
    query, expected = BESIDE_A_TEST[beside]
    text = schema("sqlite") + MODELS + TESTS_OF_A_PATH[clause].format(test)
    text += "table ids:\n    from orders\n    where o_orderkey == 1\n    select k = o_orderkey\n\n"
    found = _file(tmp_path, capsys, "sqlite", text + query)
    if isinstance(expected, str):
        root = write_project(tmp_path / "p", "sqlite", {"main.pietto": text + query})
        project = _project(root, capsys, "sqlite", "main.pietto")
        for result in (found, project):
            assert [d["code"] for d in result["diagnostics"]] == [expected]
        return
    assert found["diagnostics"] == []
    [sql] = [item["sql"] for item in found["artifacts"] if item["name"] == "q"]
    assert _rows(sql) == expected


# name: (the select of a check over all orders, its condition, what the rows that violate it show).
OF_ALL_ROWS = {
    "a measure": ("select order_count", "order_count", [(7,)]),
    "a measure by its input": ("select orders.order_count", "order_count", [(7,)]),
    "an output of one": ("select k = order_count * 2", "k", [(14,)]),
    "a measure over a path": ("select k = lines.line_count", "k", [(6,)]),
    "an output of an aggregate": ("select k = count()", "k", [(7,)]),
    "a window output that hides one": (
        "select o_orderkey, order_count = row_number() window(order by o_orderkey)",
        "order_count",
        [(1, 1), (2, 2), (3, 3), (4, 4), (5, 5), (6, 6), (9, 7)],
    ),
    "a let that hides one": (
        "let order_count = o_custkey\n    select order_count",
        "order_count",
        [(10,), (10,), (20,), (30,), (40,), (40,), (77,)],
    ),
}


@pytest.mark.parametrize("name", OF_ALL_ROWS)
def test_a_data_rule_over_a_measure_of_all_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """The rows of the check are one group, as with an aggregate that the check writes."""

    select, output, violating = OF_ALL_ROWS[name]
    for least, expected in ((-1, []), (100, violating)):
        rule = (
            f"check c1:\n    from orders\n    {select}\n    ensure {output} > {least}\n"
        )
        text = schema("sqlite") + MODELS + rule
        root = write_project(tmp_path / "p", "sqlite", {"main.pietto": text})
        command = ["--kind", "check", "--name", "c1", "--dialect", "sqlite"]
        command += ["--format", "json"]
        assert main(["emit-sql", str(root / "main.pietto"), *command]) == 0
        found = [json.loads(capsys.readouterr().out)]
        command += ["--project", str(root), "--module", "main.pietto"]
        command += ["--emission-contract", "contract.json"]
        assert main(["emit-sql", *command]) == 0
        found.append(json.loads(capsys.readouterr().out))
        for document in found:
            [check] = document["checks"]
            assert sorted(_rows(check["rows_sql"])) == expected
            assert _rows(check["sql"]) == [(len(expected),)]


def test_a_count_that_nobody_wrote_has_no_warning(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A Bool says that a row of the path is there: PIE-S2388 is for one that the author counts."""

    before = (
        "shape Note:\n    done: Bool\n    n_orderkey: Int\n\n"
        'source notes: Note = postgres.table("notes")\n\n'
        "model notes:\n    note_count = count()\n\n"
        "model orders:\n    notes = notes on notes.n_orderkey == o_orderkey\n\n"
    )
    query = (
        "query q:\n    from orders\n    group by o_orderkey\n    select:\n"
        "        o_orderkey\n        {}\n"
    )
    for shown, codes in (
        ("notes.note_count", []),
        ("k = count(notes.done)", ["PIE-S2388"]),
    ):
        text = schema("postgres") + before + query.format(shown)
        root = write_project(tmp_path / "p", "postgres", {"main.pietto": text})
        project = _project(root, capsys, "postgres", "main.pietto")
        file = _file(tmp_path, capsys, "postgres", text)
        for found in (project, file):
            assert [item["code"] for item in found["diagnostics"]] == codes

    # The one that he counts beside a member is named as he wrote it.
    own = "query q:\n    from notes\n    select:\n        note_count\n        k = count(done)\n"
    text = schema("postgres") + before + own
    root = write_project(tmp_path / "own", "postgres", {"main.pietto": text})
    project = _project(root, capsys, "postgres", "main.pietto")
    for found in (project, _file(tmp_path, capsys, "postgres", text)):
        (warning,) = found["diagnostics"]
        assert warning["message"].startswith(
            "`count(done)` counts every row whose done is not None"
        )


def test_the_text_form_names_the_measures(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = schema("postgres") + MODELS + "query q:\n" + PAIRS["one_row"][0]
    root = write_project(tmp_path / "p", "postgres", {"main.pietto": text})
    command = ["emit-sql", "--project", str(root), "--module", "main.pietto"]
    command += ["--kind", "query", "--name", "q", "--dialect", "postgres"]
    main([*command, "--emission-contract", "contract.json", "--format", "text"])
    shown = capsys.readouterr().out
    assert 'measures: {"branches"' in shown
    main(["emit-sql", str(root / "main.pietto"), "--dialect", "postgres"])
    assert "measures" not in capsys.readouterr().out


@pytest.mark.parametrize(
    ("name", "nation"), [("ranked", False), ("rows", True)], ids=["measure", "rows"]
)
def test_a_key_that_makes_a_path_one_row_is_a_premise(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str, nation: bool
) -> None:
    """The SQL counts each order once, or shows it once, only where `c_custkey` is unique."""

    text = schema("postgres") + MODELS + "query q:\n" + PAIRS[name][0]
    root = write_project(tmp_path / "p", "postgres", {"main.pietto": text})
    project, file = ["--project", str(root)], [str(root / "main.pietto")]
    for command in (project, file):
        main(["explain", *command, "--lineage", "--format", "json"])
        relations = json.loads(capsys.readouterr().out)["relations"]
        [found] = [item for item in relations if item["name"] == "q"]
        proofs = {item["rule"]: item["proofs"] for item in found["premises"]}
        assert proofs["customer.customer_key"] == ["measure"]
        assert ("nation.nation_key" in proofs) == nation
    project += ["--module", "main.pietto", "--emission-contract", "contract.json"]
    for command in (project, file):
        main(
            ["emit-sql", *command, "--kind", "check", "--name", "q"]
            + ["--dialect", "postgres", "--format", "json"]
        )
        checks = json.loads(capsys.readouterr().out)["checks"]
        roles = {item["name"]: item["roles"] for item in checks}
        assert roles["customer.customer_key"] == ["measure"]
        assert ("nation.nation_key" in roles) == nation


@pytest.mark.parametrize("source", ["lines", "orders.lines"])
def test_the_lineage_of_a_test_over_a_path(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], source: str
) -> None:
    """It reads the keys of the path and the field of the test, and relies on the field's rule."""

    query = f"query q:\n    from orders\n    where any(l.l_quantity > 1 for l in {source})\n"
    text = schema("postgres") + MODELS + query + "    select o_orderkey\n"
    root = write_project(tmp_path / "p", "postgres", {"main.pietto": text})
    file = str(root / "main.pietto")
    for command in (["--project", str(root)], [file]):
        main(["explain", *command, "--lineage"])
        shown = capsys.readouterr().out.split("query q\n")[1]
        reads = {"lineitem.l_orderkey", "orders.o_orderkey", "lineitem.l_quantity"}
        [rows] = [line for line in shown.split("\n") if line.startswith("  rows: ")]
        assert set(re.findall(r"exists: ([\w.]+)", rows)) == reads
    main(
        ["emit-sql", file, "--kind", "check", "--name", "q", "--dialect", "postgres"]
        + ["--format", "json"]
    )
    checks = json.loads(capsys.readouterr().out)["checks"]
    assert "lineitem.l_quantity.not_null" in {item["name"] for item in checks}


@pytest.mark.parametrize("target", FILE_TARGETS)
def test_a_sum_of_durations_over_no_rows_is_a_duration(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    declared = (
        "shape Event:\n    id: Int\n    began: Timestamp\n    ended: Timestamp | None\n\n"
        f'source event: Event = {target}.table("event")\n\n'
    )
    model = "model event:\n    took = sum(ended - began)\n\n"
    grouped = (
        "query q:\n    from event\n    group by id\n    select:\n        id = {}id\n"
    )
    read = declared + model + grouped.format("") + "        took\n"
    written = (
        declared
        + grouped.format("")
        .replace("by id", "by event.id")
        .replace("= id", "= event.id")
        + "        took = sum(event.ended - event.began)\n"
    )
    [over, joined] = [_file(tmp_path, capsys, target, text) for text in (read, written)]
    assert over["artifacts"][0]["sql"] == joined["artifacts"][0]["sql"]


@pytest.mark.parametrize("target", [*FILE_TARGETS, "duckdb"])
def test_a_measure_sums_the_durations_of_a_set(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """The zero of a sum is a duration where any operand of the set gives one at that place."""

    tables = (
        "table idle:\n    from orders\n    select:\n        o_custkey\n"
        "        open = None\n\n"
        "table busy:\n    from orders\n    select:\n        cust = o_custkey\n"
        "        spent = o_orderdate - o_orderdate\n\n"
        "table both:\n    union all idle, busy\n\n"
        "table again:\n    from both\n    select o_custkey, open\n\n"
    )
    for relation in ("both", "again"):
        model = f"model {relation}:\n    took = sum(open)\n\n"
        query = f"query q:\n    from {relation}\n    group by o_custkey\n    select:\n"
        query += "        o_custkey\n        took{}\n"
        read = tables + model + query.format("")
        written = tables + query.format(" = sum(open)")
        if target in FILE_TARGETS:
            found = [
                _file(tmp_path, capsys, target, schema(target) + text)["artifacts"]
                for text in (read, written)
            ]
            assert found[0][0]["sql"] == found[1][0]["sql"]
        if target != "sqlite":
            shown = []
            for name, text in {"read": read, "written": written}.items():
                files = {"main.pietto": schema(target) + text}
                root = write_project(tmp_path / f"{relation}_{name}", target, files)
                shown.append(_project(root, capsys, target, "main.pietto")["sql"])
            assert shown[0] == shown[1]


@pytest.mark.parametrize("target", FILE_TARGETS)
@pytest.mark.parametrize("beside", ["a set", "a relation let"])
def test_a_measure_tests_the_rows_of_a_group_beside_what_a_file_lowers(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str, beside: str
) -> None:
    """A file with a set operation or a `let NAME:` block is rewritten before its analysis."""

    lowered = {
        "a set": "table few:\n    from orders\n    select o_custkey\n\n"
        "query ids:\n    union all few, few\n\n",
        "a relation let": "query ids:\n    let few:\n        from orders\n"
        "        select o_custkey\n    from few\n    select o_custkey\n\n",
    }[beside]
    text = (
        "model orders:\n    late = sum(1 for o in group if o.o_custkey > 1)\n\n"
        "query q:\n    from orders\n    group by o_orderdate\n    select:\n"
        "        o_orderdate\n        late\n"
    )
    beside_it, alone = (
        _file(tmp_path, capsys, target, schema(target) + part)["artifacts"][-1]
        for part in (lowered + text, text)
    )
    assert beside_it == alone


@pytest.mark.parametrize(
    ("total", "fields"),
    [
        ("1 for g in group if g.l_quantity > 2", {"lineitem.l_quantity"}),
        ("1 for g in group if g.heavy", {"lineitem.l_quantity"}),
        (
            "g.l_quantity for g in group if g.o_totalprice > 2",
            {"lineitem.l_quantity", "orders.o_totalprice"},
        ),
    ],
)
def test_the_lineage_of_a_group_of_a_join(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], total: str, fields: set[str]
) -> None:
    """A row of the group has the fields and the members of each input."""

    query = (
        "query q:\n    from orders\n    let l = lineitem\n"
        "    left join l on l.l_orderkey == orders.o_orderkey\n    group by o_custkey\n"
        f"    select:\n        o_custkey\n        s = sum({total})\n"
    )
    text = schema("postgres") + MODELS.replace(*HEAVY) + query
    root = write_project(tmp_path / "p", "postgres", {"main.pietto": text})
    main(["explain", "--project", str(root), "--lineage"])
    shown = capsys.readouterr().out.split("main.pietto query q\n")[1]
    lines = [line for line in shown.split("\n") if line.startswith("  s <- ")]
    assert set(re.findall(r"(?:lineitem|orders)\.\w+", "".join(lines))) == fields


def test_the_lineage_of_a_member(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = schema("postgres") + MODELS + "query q:\n" + PAIRS["computed_measures"][0]
    root = write_project(tmp_path / "p", "postgres", {"main.pietto": text})
    main(["explain", "--project", str(root), "--lineage"])
    shown = capsys.readouterr().out.split("main.pietto query q\n")[1]
    assert "  n_name <- identity: nation.n_name\n" in shown
    assert "  avg_order <- aggregate(sum): orders.o_totalprice" in shown
    assert "join left OrderCustomer: orders.o_custkey" in shown

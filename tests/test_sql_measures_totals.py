"""The SQL of `total(m)` and `total(m, by k)` (Q15): that of the query an author would write with
one relation for the groups and one for each set of keys, on every target and in both modes."""

from __future__ import annotations

import json
import re
import sqlite3
from contextlib import closing
from pathlib import Path
from typing import Any

import pytest

from _pietto_sql_measures import TARGETS, schema, write_project
from _pietto_sql_totals import MERGED, MODELS, PAIRS
from pietto.cli import main

_JSON = ["--dialect", "postgres", "--format", "json"]
FILE_TARGETS = ("postgres", "mysql", "sqlite")
# A single file for SQLite has neither a Decimal storage contract nor round.
IN_A_SQLITE_FILE = {"some_rows", "one_row", "groups_beside_a_total"}


def _file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str, text: str
) -> Any:
    path = tmp_path / "query.pietto"
    path.write_text(text, encoding="utf-8")
    main(["emit-sql", str(path), "--dialect", target, "--format", "json"])
    return json.loads(capsys.readouterr().out)


def _project(
    root: Path, capsys: pytest.CaptureFixture[str], target: str, text: str
) -> Any:
    write_project(root, target, {"main.pietto": text})
    main(
        ["emit-sql", "--project", str(root), "--module", "main.pietto"]
        + ["--kind", "query", "--name", "q", "--dialect", target]
        + ["--emission-contract", "contract.json", "--format", "json"]
    )
    return json.loads(capsys.readouterr().out)


def _named(sql: str) -> str:
    """The statement with each relation of the compiler's, and its alias, named as in the twins."""

    sql = re.sub(r"[$]grouped[$]q|[$]g\b", "g", sql)
    return re.sub(r"[$]total(\d+)[$]q|[$]t(\d+)", r"t\1\2", sql)


@pytest.mark.parametrize(
    ("query", "rows"),
    [
        ("    select c = 1\n", [(1,), (1,)]),
        ("    select o_orderkey\n    order by o_orderkey\n", [(1,), (2,)]),
        (
            "    let v = window w\n    select r = count() window()\n    qualify r > 0\n",
            [(2,), (2,)],
        ),
    ],
)
def test_a_total_in_an_unused_window_does_not_group_the_rows(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    query: str,
    rows: list[tuple[int]],
) -> None:
    text = (
        schema("sqlite")
        + "query q:\n    from orders\n    let w = window(order by total(count()))\n"
        + query
    )
    file = _file(tmp_path, capsys, "sqlite", text)
    project = _project(tmp_path / "p", capsys, "sqlite", text)
    assert _errors(file) == _errors(project) == []
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("CREATE TABLE orders(o_orderkey INTEGER)")
        for found in (file["artifacts"][-1], project):
            assert db.execute(found["sql"]).fetchall() == []
        db.execute("INSERT INTO orders VALUES (1), (2)")
        for found in (file["artifacts"][-1], project):
            assert db.execute(found["sql"]).fetchall() == rows


def test_an_unused_total_by_key_adds_no_join_to_a_used_total(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    head = schema("sqlite") + "query q:\n    from orders\n"
    unused = "    let unused = window(order by total(sum(o_orderkey), by o_custkey))\n"
    body = """    let w = window(order by total(count()))
    group by o_custkey
    select:
        o_custkey
        r = rank() window w
"""
    statements = []
    for index, extra in enumerate(["", unused]):
        text = head + extra + body
        file = _file(tmp_path, capsys, "sqlite", text)
        project = _project(tmp_path / f"p{index}", capsys, "sqlite", text)
        assert _errors(file) == _errors(project) == []
        statements.append((file["artifacts"][-1]["sql"], project["sql"]))
    assert statements[0] == statements[1]


@pytest.mark.parametrize("target", FILE_TARGETS)
@pytest.mark.parametrize("name", PAIRS)
def test_a_file_joins_each_total_to_the_groups(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str, target: str
) -> None:
    read, written = PAIRS[name]
    joined = _file(tmp_path, capsys, target, schema(target) + written)
    over = _file(
        tmp_path, capsys, target, schema(target) + MODELS + "query q:\n" + read
    )
    if target == "sqlite" and name not in IN_A_SQLITE_FILE:
        reason = (
            "no function round"
            if name == "an_expression_of_totals"
            else "cannot sum Decimal values without a storage contract"
        )
        for document in (joined, over):
            assert any(
                code == "PIE-B1000" and reason in message
                for code, message in _errors(document)
            )
        assert over["artifacts"] == []
        return
    assert _errors(joined) == _errors(over) == []
    # The private relations are parts of the query, and no artifacts.
    [artifact] = over["artifacts"]
    twin = joined["artifacts"][-1]["sql"]
    assert _named(artifact["sql"]) == _named(twin)


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("name", PAIRS)
def test_a_project_joins_each_total_to_the_groups(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str, target: str
) -> None:
    read, written = PAIRS[name]
    joined = _project(tmp_path / "b", capsys, target, schema(target) + written)
    assert joined["status"] == "VERIFIED"
    text = schema(target) + MODELS + "query q:\n" + read
    over = _project(tmp_path / "a", capsys, target, text)
    assert over["status"] == "VERIFIED"
    if name != "some_rows" or target == "sqlite":
        assert _named(over["sql"]) == _named(joined["sql"])
    else:
        # The test of a path's rows is a JOIN here, and that of a relation in the twin is none: they
        # count their aliases, and DuckDB its stages, in another way. The rows are in
        # tests/test_execution_measures.py.
        assert over["sql"].count("EXISTS") == joined["sql"].count("EXISTS") == 2
    assert over["measures"]["plan"] == "merged"
    assert "$" not in json.dumps(over["measures"])


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("name", MERGED)
def test_a_total_stands_beside_measures_with_selects_of_their_own(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str, target: str
) -> None:
    text = schema(target) + MODELS + "query q:\n" + MERGED[name]
    assert _project(tmp_path / "p", capsys, target, text)["status"] == "VERIFIED"


def test_the_measures_name_each_total_and_its_keys(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = schema("postgres") + MODELS + "query q:\n" + PAIRS["by_a_key_with_none"][0]
    text = text.replace(
        "        month_orders = total(order_count, by month)\n",
        "        all_orders = total(order_count)\n",
    )
    found = _project(tmp_path / "p", capsys, "postgres", text)["measures"]
    assert found["plan"] == "merged"
    assert found["totals"] == [
        {"by": ["n_name"], "join": "keys", "branches": [1]},
        {"by": [], "join": "cross", "branches": [2]},
    ]
    assert [branch["strategy"] for branch in found["branches"]] == ["direct"] * 3
    assert "total_by" not in found["branches"][0]
    assert [branch["total_by"] for branch in found["branches"][1:]] == [["n_name"], []]
    # A total over the nations needs their path, one over all orders none.
    paths = [[join["path"] for join in b["joins"]] for b in found["branches"]]
    assert paths == [[["customer"], ["customer", "nation"]]] * 2 + [[]]
    assert [(o["output"], o["read"], o["branch"]) for o in found["outputs"]] == [
        ("order_count", "order_count", 0),
        ("nation_total", "order_total", 1),
        ("all_orders", "order_count", 2),
    ]


@pytest.mark.parametrize("mode", ["project", "file"])
def test_inline_aggregates_in_a_share_name_the_declaring_member(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str
) -> None:
    text = (
        schema("postgres")
        + """model orders:
    population = total(count())
    both = sum(o_custkey) + total(sum(o_custkey))
    own = count()
    from_named = own + total(own)

query q:
    from orders
    group by o_orderpriority
    select a = population, b = both, c = from_named
"""
    )
    if mode == "project":
        found = _project(tmp_path, capsys, "postgres", text)
    else:
        found = _file(tmp_path, capsys, "postgres", text)["artifacts"][-1]
    outputs = found["measures"]["outputs"]
    assert [
        (item["output"], item["read"], item["member"]["name"], item["branch"])
        for item in outputs
    ] == [
        ("a", "population", "population", 1),
        ("b", "both", "both", 0),
        ("b", "both", "both", 1),
        ("c", "from_named", "own", 0),
        ("c", "from_named", "own", 1),
    ]


def test_measure_reads_follow_the_query_in_a_single_expression(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = (
        schema("postgres")
        + MODELS
        + """query q:
    from orders
    group by o_custkey, o_orderpriority
    select difference = total(order_count, by o_custkey) - total(order_count)
"""
    )
    result = _project(tmp_path, capsys, "postgres", text)["measures"]
    assert [entry["by"] for entry in result["totals"]] == [["o_custkey"], []]
    # Branch numbers still name the actual joins and outputs.
    for total, read in zip(result["totals"], result["outputs"], strict=True):
        assert total["branches"] == [read["branch"]]
        assert result["branches"][read["branch"]]["total_by"] == total["by"]


@pytest.mark.parametrize("with_totals", [False, True])
def test_group_key_names_keep_distinct_bindings(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], with_totals: bool
) -> None:
    text = (
        schema("postgres")
        + MODELS
        + """query q:
    from orders
    let other = orders
    cross join other
    group by orders.o_custkey, other.o_custkey, orders.o_orderpriority
    select:
        left_key = orders.o_custkey
        right_key = other.o_custkey
        n = orders.order_count
"""
    )
    if with_totals:
        text += """        a = total(orders.order_count, by orders.o_custkey)
        b = total(orders.order_count, by other.o_custkey)
"""
    result = _project(tmp_path, capsys, "postgres", text)["measures"]
    keys = ["orders.o_custkey", "other.o_custkey"]
    assert result["group_keys"] == [*keys, "o_orderpriority"]
    if with_totals:
        assert [entry["by"] for entry in result["totals"]] == [[k] for k in keys]
        for total in result["totals"]:
            for branch in total["branches"]:
                assert result["branches"][branch]["total_by"] == total["by"]


def test_having_reads_each_output_alias_at_its_own_site(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = (
        schema("postgres")
        + MODELS
        + """query q:
    from orders
    group by o_custkey
    select:
        first = order_count
        n = total(order_count, by o_custkey)
    having total(first) > 0 and total(first) < 10
"""
    )
    result = _project(tmp_path, capsys, "postgres", text)["measures"]
    assert [(o["output"], o["read"]) for o in result["outputs"]] == [
        ("first", "order_count"),
        ("n", "order_count"),
        (None, "first"),
        (None, "first"),
    ]


@pytest.mark.parametrize("name", [*PAIRS, *MERGED])
def test_the_lineage_and_the_keys_of_a_query_with_totals(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """The keys after `by` are read as those of the groups are, in a file and in a project."""

    query = PAIRS[name][0] if name in PAIRS else MERGED[name]
    text = schema("postgres") + MODELS + "query q:\n" + query
    path = tmp_path / "query.pietto"
    path.write_text(text, encoding="utf-8")
    root = tmp_path / "p"
    write_project(root, "postgres", {"main.pietto": text})
    relied = []
    for where in (
        [str(path)],
        ["--project", str(root), "--module", "main.pietto"]
        + ["--emission-contract", "contract.json"],
    ):
        main(["emit-sql", *where, "--kind", "check", "--name", "q"] + _JSON)
        checks = json.loads(capsys.readouterr().out)["checks"]
        keys = {c["name"]: c["roles"] for c in checks if c["name"].endswith("_key")}
        relied.append(keys)
        main(["explain", "--lineage", *where[:4], "--format", "json"])
        lineage = capsys.readouterr().out
        assert "$" not in lineage
        [relation] = json.loads(lineage)["relations"]
        assert relation["measures"]["totals"]
    assert relied[0] == relied[1]
    paths = {"shares", "share_of_the_model", "by_a_key_with_none"}
    if name in paths:
        needed = ["measure"]
        assert relied[0] == {
            "customer.customer_key": needed,
            "nation.nation_key": needed,
        }
    elif name in MERGED:
        assert relied[0] == {"orders.order_key": ["measure"]}
    else:
        assert relied[0] == {}


@pytest.mark.parametrize("target", TARGETS)
def test_a_reader_adds_up_the_groups_beside_a_total(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """The total repeats no group: another query may add them up."""

    text = (
        schema(target)
        + MODELS
        + "table t:\n    from orders\n    group by customer.nation.n_name, o_custkey\n"
        "    select:\n        customer.nation.n_name\n        o_custkey\n        order_count\n"
        "        of_nation = total(order_count, by customer.nation.n_name)\n\n"
        "query q:\n    from t\n    select:\n        n = sum(order_count)\n"
    )
    assert _project(tmp_path / "p", capsys, target, text)["status"] == "VERIFIED"


def test_two_outputs_of_one_value(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """They read one column, and the lineage names the keys that find its rows for each."""

    text = (
        schema("postgres")
        + MODELS
        + "query q:\n    from orders\n    group by lines.l_shipmode\n    select:\n"
        "        lines.l_shipmode\n        a = order_total\n        b = order_total\n"
        "        c = total(lines.line_quantity)\n        d = total(lines.line_quantity)\n"
    )
    found = _project(tmp_path / "p", capsys, "postgres", text)
    assert found["status"] == "VERIFIED", found["blockers"]
    reads = [(o["output"], o["branch"]) for o in found["measures"]["outputs"]]
    assert reads == [("a", 0), ("b", 0), ("c", 1), ("d", 1)]


@pytest.mark.parametrize("names", [("mixed", "order_share"), ("order_share", "mixed")])
def test_a_share_stands_beside_a_measure_that_reads_it(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], names: tuple[str, str]
) -> None:
    """They read one column, and the share depends on nothing else that the other one reads."""

    share = "    order_share = order_total / total(order_total)\n"
    mixed = "    mixed = order_share + customer.customer_count\n"
    nation = "    nation = nation on CustomerNation(customer, nation)\n"
    models = MODELS.replace(share, share + mixed)
    models = models.replace(nation, nation + "    customer_count = count()\n")
    query = f"query q:\n    from orders\n    select {', '.join(names)}\n"
    text = schema("postgres") + models + query
    found = _project(tmp_path / "p", capsys, "postgres", text)
    assert _errors(found) == []
    assert found["status"] == "VERIFIED", found["blockers"]
    main(["explain", "--project", str(tmp_path / "p"), "--lineage", *_JSON[2:]])
    relations = json.loads(capsys.readouterr().out)["relations"]
    [outputs] = [item["outputs"] for item in relations if item["name"] == "q"]
    read = {
        item["name"]: {value["leaf"]["source"] for value in item["values"]}
        for item in outputs
    }
    assert read == {"order_share": {"orders"}, "mixed": {"orders", "customer"}}


_NATION = "    nation = nation on CustomerNation(customer, nation)\n"
_SIZED = MODELS.replace(
    _NATION, _NATION + '    size = "big" if c_nationkey > 1 else "small"\n'
)


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("lets", "again", "by_name"),
    [
        (["k = customer.size"], "customer.size", "k"),
        (
            ["k = customer.size"],
            '1 if customer.size == "big" else 0',
            '1 if k == "big" else 0',
        ),
        (
            ["size = customer.size", 'k = 1 if size == "big" else 0'],
            '1 if customer.size == "big" else 0',
            "k",
        ),
        # In one expression with the share, whose parts are columns of their own.
        (
            ["k = customer.size"],
            'order_share if customer.size == "big" else 0',
            'order_share if k == "big" else 0',
        ),
        (
            ["k = customer.size"],
            'customer.size if order_share > 0.1 else "other"',
            'k if order_share > 0.1 else "other"',
        ),
        (
            ["size = customer.size", 'k = 1 if size == "big" else 0'],
            'order_share if (1 if customer.size == "big" else 0) == 1 else 0',
            "order_share if k == 1 else 0",
        ),
    ],
)
def test_a_key_is_read_again_over_its_path_beside_a_total(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    lets: list[str],
    again: str,
    by_name: str,
    target: str,
) -> None:
    """What says whether the path has a row belongs to each read, and the SQL has the key once."""

    models = schema(target) + _SIZED
    texts = []
    for place, item in enumerate((again, by_name)):
        query = "".join(f"    let {bound}\n" for bound in lets)
        query = f"query q:\n    from orders\n{query}    group by k\n    select:\n"
        query += f"        k\n        order_share\n        again = {item}\n"
        found = _project(tmp_path / str(place), capsys, target, models + query)
        assert _errors(found) == []
        assert found["status"] == "VERIFIED", found["blockers"]
        texts.append(found["sql"])
    assert texts[0] == texts[1]


@pytest.mark.parametrize(
    "condition",
    [
        'having KEY == "big" and order_share > 0',
        # The share is an output of the query, whose value stands there before the key is a column.
        'having (order_share if KEY == "big" else 1) > 0',
        'qualify (order_share if KEY == "big" else 1) > 0 and place > 0',
    ],
)
def test_a_condition_reads_a_key_again_over_its_path_beside_a_total(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], condition: str
) -> None:
    """The lineage of the condition has the fields that the name of the key gives it."""

    models = schema("postgres") + _SIZED
    found = []
    for name in ("customer.size", "k"):
        query = (
            "query q:\n    from orders\n    let k = customer.size\n    group by k\n"
            "    select:\n        k\n        order_share\n"
            "        place = rank() window(order by order_total)\n"
            f"    {condition.replace('KEY', name)}\n"
        )
        document = _project(tmp_path / name, capsys, "postgres", models + query)
        assert _errors(document) == []
        assert document["status"] == "VERIFIED", document["blockers"]
        main(["explain", "--project", str(tmp_path / name), "--lineage", *_JSON[2:]])
        relations = json.loads(capsys.readouterr().out)["relations"]
        [rows] = [item["rows"] for item in relations if item["name"] == "q"]
        read = {(row["role"], *row["leaf"].values()) for row in rows}
        assert {"c_custkey", "c_nationkey"} <= {
            field for role, field, *_ in read if role == condition.split()[0]
        }
        found.append((document["sql"], read))
    assert found[0] == found[1]


@pytest.mark.parametrize(
    ("name", "tests", "value"),
    [
        ("lines", "", "lines.line_quantity / total(lines.line_quantity)"),
        ("customer", 'customer.c_mktsegment == "AUTO"', "order_share"),
    ],
)
def test_a_key_with_the_name_of_a_path_stands_beside_a_total(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    name: str,
    tests: str,
    value: str,
) -> None:
    """Before a dot the name is the path: the total reads nothing of the key."""

    texts = []
    for key in (name, "mode"):
        where = f"    where {tests}\n" if tests else ""
        text = (
            schema("postgres")
            + MODELS
            + f"query q:\n    from orders\n    let {key} = lines.l_shipmode\n{where}"
            + f"    group by {key}\n    select:\n        shown = {key}\n        s = {value}\n"
        )
        assert _errors(_file(tmp_path, capsys, "postgres", text)) == []
        found = _project(tmp_path / key, capsys, "postgres", text)
        assert _errors(found) == []
        texts.append(found["sql"])
    assert texts[0] == texts[1]


_CUSTOMERS = "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"


def _errors(document: Any) -> list[tuple[str, str]]:
    found = document["diagnostics"]
    return [(d["code"], d["message"]) for d in found if d["severity"] == "error"]


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_total_that_is_added_up_is_refused(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """Each group shows the total, so their sum counts it again; a share is of one group."""

    head = schema(target) + MODELS + "query q:\n" + _CUSTOMERS
    share = head + (
        "        r = sum(order_total / total(order_total)) window(order by o_custkey)\n"
    )
    assert _errors(_file(tmp_path, capsys, target, share)) == []
    twice = head + "        r = sum(total(order_total)) window()\n"
    reader = (
        schema(target)
        + MODELS
        + f"table t:\n{_CUSTOMERS}        whole = total(order_total)\n\n"
        + "query q:\n    from t\n    select:\n        r = sum(whole)\n"
    )
    for place, text in enumerate((twice, reader)):
        for mode, code in ((_file, "PIE-S2381"), (_project, "PIE-S2333")):
            folder = tmp_path if mode is _file else tmp_path / f"p{place}"
            [(found, message)] = _errors(mode(folder, capsys, target, text))
            assert found == code
            assert "adds a total once for each group" in message
            assert "$" not in message


def test_a_rule_reads_a_total(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    rule = "check half:\n    from orders\n    group by o_custkey\n"
    whole = "total(sum(o_totalprice))"
    ensured = f"{rule}    ensure sum(o_totalprice) * 2 <= {whole}\n"
    named = (
        f"{rule}    select:\n        own = sum(o_totalprice)\n"
        f"        whole = {whole}\n    ensure own * 2 <= whole\n"
    )
    for place, text in enumerate((ensured, named)):
        root = tmp_path / str(place)
        write_project(root, "postgres", {"main.pietto": schema("postgres") + text})
        main(
            ["emit-sql", "--project", str(root), "--module", "main.pietto"]
            + ["--kind", "check", "--name", "half", "--dialect", "postgres"]
            + ["--emission-contract", "contract.json", "--format", "json"]
        )
        found = json.loads(capsys.readouterr().out)
        assert found["status"] == "VERIFIED"
        [check] = found["checks"]
        assert check["sql"].count('"public"."orders"') == 2


@pytest.mark.parametrize("target", TARGETS)
def test_totals_in_a_block_with_a_header_parameter(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """The parameter keeps the same rows for the groups and the total."""

    text = (
        "query q(least: Int):\n    let t:\n        from orders\n"
        "        where o_custkey > least\n        group by o_custkey\n        select:\n"
        "            o_custkey\n            part = order_count * 100 / total(order_count)\n"
        "    from t\n    where part > least\n    select:\n        o_custkey\n        part\n"
    )
    found = _project(tmp_path / "p", capsys, target, schema(target) + MODELS + text)
    assert found["status"] == "VERIFIED", found["diagnostics"]


@pytest.mark.parametrize(
    "own",
    [
        "def total(x: Int) -> Int: return x\n\n",
        "derive total(x: Int) -> Int:\n    return x + 1\n\n",
        "constraint total(x: Int) -> Bool:\n    return x > 0\n\n",
        "shape Key:\n    id: Int\nrelationship total(a: Key, b: Key):\n    a.id == b.id\n\n",
    ],
)
def test_a_share_of_the_model_of_another_module(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], own: str
) -> None:
    """A callable of the reader cannot change a total declared in another module."""

    read = "query q:\n" + PAIRS["share_of_the_model"][0]
    base = schema("postgres") + MODELS + "export model orders\n"
    files = {
        "base.pietto": base,
        "main.pietto": f'from "base.pietto" import model orders\n{own}{read}',
    }
    root = write_project(tmp_path / "a", "postgres", files, "base.pietto")
    main(
        ["emit-sql", "--project", str(root), "--module", "main.pietto"]
        + ["--kind", "query", "--name", "q", "--dialect", "postgres"]
        + ["--emission-contract", "contract.json", "--format", "json"]
    )
    over = json.loads(capsys.readouterr().out)
    alone = _project(
        tmp_path / "b", capsys, "postgres", schema("postgres") + MODELS + read
    )
    assert (over["status"], over["sql"]) == ("VERIFIED", alone["sql"])


@pytest.mark.parametrize("length", (40, 63))
def test_the_relations_of_a_long_name_fit(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], length: int
) -> None:
    """PostgreSQL cuts a name at 63 bytes, and two of one query may be one then."""

    name = "q" * length
    text = schema("postgres") + MODELS + "query NAME:\n" + MERGED["overlapping_groups"]
    path = tmp_path / "query.pietto"
    path.write_text(text.replace("NAME", name), encoding="utf-8")
    main(["emit-sql", str(path), "--dialect", "postgres", "--format", "json"])
    [artifact] = json.loads(capsys.readouterr().out)["artifacts"]
    names = re.findall(r'^(?:WITH )?"([^"]+)" AS \(', artifact["sql"], re.MULTILINE)
    assert len(names) == len(set(names)) == 7
    assert max(len(each) for each in names) <= 63


@pytest.mark.parametrize("mode", ("file", "project"))
def test_a_total_beside_subtotals(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str
) -> None:
    """A row that leaves the key out has none, and None is a value of a key."""

    def errors(items: str) -> list[tuple[str, str]]:
        text = (
            f"{schema('postgres')}{MODELS}query q:\n    from orders\n"
            "    group by rollup(o_custkey)\n    select:\n        o_custkey\n"
            f"        of_all = grouping(o_custkey)\n{items}"
        )
        if mode == "file":
            return _errors(_file(tmp_path, capsys, "postgres", text))
        root = tmp_path / str(len(list(tmp_path.iterdir())))
        return _errors(_project(root, capsys, "postgres", text))

    assert errors("        order_total\n        x = total(order_total)\n") == []
    # A flag is no aggregate of the groups.
    assert errors("        x = total(order_total)\n") == []
    [(code, _)] = errors("        x = total(grouping(o_custkey))\n")
    assert code == "PIE-S2908"
    [(code, message)] = errors("        x = total(order_total, by o_custkey)\n")
    assert code == "PIE-S2908" and "beside subtotals" in message


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize(
    "grouping",
    [
        "o_custkey, rollup(o_orderpriority)",
        "o_custkey, cube(o_orderpriority)",
        "grouping sets((o_custkey, o_orderpriority), (o_custkey))",
    ],
)
def test_a_total_by_a_key_of_every_set(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], grouping: str, mode: str
) -> None:
    text = (
        schema("postgres")
        + MODELS
        + f"""query q:
    from orders
    group by {grouping}
    select:
        o_custkey
        o_orderpriority
        all_priorities = grouping(o_orderpriority)
        order_total
        lines.line_quantity
        customer_orders = total(order_count, by o_custkey)
        all_orders = total(order_count)
"""
    )

    def compile_query(name: str, source: str) -> Any:
        if mode == "file":
            return _file(tmp_path, capsys, "postgres", source)
        return _project(tmp_path / name, capsys, "postgres", source)

    result = compile_query("orders", text)
    assert _errors(result) == []
    found = result["artifacts"][-1] if mode == "file" else result
    measures = found["measures"]
    assert measures["group_keys"] == ["o_custkey", "o_orderpriority"]
    assert [t["by"] for t in measures["totals"]] == [["o_custkey"], []]
    assert found["grouping_sets"]["sets"] == [
        ["o_custkey", "o_orderpriority"],
        ["o_custkey"],
    ]
    bad = compile_query(
        "missing", text.replace(", by o_custkey)", ", by o_orderpriority)")
    )
    [error] = [d for d in bad["diagnostics"] if d["severity"] == "error"]
    assert error["code"] == "PIE-S2908"
    assert "the set (o_custkey) totals o_orderpriority" in error["message"]
    assert "by o_custkey" in error["suggestion"]
    line = "        customer_orders = total(order_count, by o_orderpriority)"
    assert error["location"]["column"] == line.index("o_orderpriority") + 1
    assert error["location"]["line"] == len(text.splitlines()) - 1


@pytest.mark.parametrize("clause", ["rollup(k)", "cube(k)", "grouping sets((k), ())"])
@pytest.mark.parametrize(
    ("low", "lets"),
    [
        ("o_custkey", "    let k = o_custkey + 1\n"),
        ("low", "    let low = abs(o_custkey)\n    let k = abs(o_custkey) + 1\n"),
    ],
    ids=["a field", "a computed key"],
)
def test_a_subtotal_keeps_the_value_computed_from_a_common_key(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    clause: str,
    low: str,
    lets: str,
) -> None:
    text = (
        schema("sqlite")
        + MODELS
        + f"""query q:
    from orders
{lets}    group by {low}, {clause}
    select:
        k
        copy = {low} + 1
        all_rows = grouping(k)
        order_count
        lines.line_count
        orders_here = total(order_count, by {low})
    order by all_rows
"""
    )
    file = _file(tmp_path, capsys, "sqlite", text)
    project = _project(tmp_path / "p", capsys, "sqlite", text)
    assert _errors(file) == _errors(project) == []
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("CREATE TABLE orders(o_orderkey INTEGER, o_custkey INTEGER)")
        db.execute("CREATE TABLE lineitem(l_orderkey INTEGER, l_linenumber INTEGER)")
        db.execute("INSERT INTO orders VALUES (1, 4)")
        db.execute("INSERT INTO lineitem VALUES (1, 1), (1, 2)")
        for found in (file["artifacts"][-1], project):
            assert db.execute(found["sql"]).fetchall() == [
                (5, 5, 0, 1, 2, 1),
                (None, 5, 1, 1, 2, 1),
            ]


# name: (the first lines of a query whose rows no relation of its own can hold, a part of the message).
UNHELD = {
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
    "a test that is no JOIN": (
        '    from orders\n    where any(l.l_shipmode == "AIR" for l in lines)'
        " or o_custkey == 10\n",
        "takes no `any` value",
    ),
}


@pytest.mark.parametrize("name", UNHELD)
def test_a_total_is_refused_where_no_relation_holds_the_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    head, part = UNHELD[name]
    text = schema("postgres") + MODELS + "query q:\n" + head
    text += "    group by orders.o_custkey\n    select:\n        orders.o_custkey\n"
    text += "        x = total(orders.order_count)\n"
    [(code, message)] = _errors(_project(tmp_path / "p", capsys, "postgres", text))
    assert code == "PIE-S2908"
    assert message.startswith("A total needs relations of its own") and part in message


@pytest.mark.parametrize("target", TARGETS)
def test_a_total_of_a_named_divisor_keeps_its_own_source(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """Reading the spelling of a quotient must not follow its divisor back to itself."""
    text = (
        schema(target)
        + MODELS
        + """query q:
    from orders
    group by o_custkey
    select:
        o_custkey
        ratio = 2 / total(order_count, by o_custkey) if order_count != 0 else None
        raw = total(order_count) / 2
"""
    )
    result = _project(tmp_path / "p", capsys, target, text)
    assert result["status"] == "VERIFIED"
    measures = result["measures"]
    assert [t["by"] for t in measures["totals"]] == [["o_custkey"], []]
    assert [(o["output"], o["read"], o["branch"]) for o in measures["outputs"]] == [
        ("ratio", "order_count", 1),
        ("ratio", "order_count", 0),
        ("raw", "order_count", 2),
    ]


@pytest.mark.parametrize("mode", ("file", "project"))
@pytest.mark.parametrize("alias", (False, True))
def test_having_checks_a_divisor_only_against_its_matching_total(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str, alias: bool
) -> None:
    guard = (
        "(2 / total(sum(o_orderkey), by o_custkey) if sum(o_orderkey) != 0 else None)"
    )
    text = (
        schema("sqlite")
        + f"""query q:
    from orders
    group by o_custkey
    select:
        o_custkey
        r = {guard if alias else "sum(o_orderkey)"}
    having {"r" if alias else guard} > 0
"""
    )
    if mode == "project":
        doc = _project(tmp_path / "p", capsys, "sqlite", text)
        assert doc["status"] == "VERIFIED"
        sql = doc["sql"]
    else:
        [artifact] = _file(tmp_path, capsys, "sqlite", text)["artifacts"]
        sql = artifact["sql"]
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("CREATE TABLE orders (o_custkey INTEGER, o_orderkey INTEGER)")
        db.executemany("INSERT INTO orders VALUES (?, ?)", [(1, 0), (2, 2)])
        for automatic in (0, 1):
            db.execute(f"PRAGMA automatic_index = {automatic}")
            assert db.execute(sql).fetchall() == [(2, 1 if alias else 2)]


@pytest.mark.parametrize(
    ("mode", "target"),
    [("file", t) for t in FILE_TARGETS] + [("project", t) for t in TARGETS],
)
@pytest.mark.parametrize(
    ("source", "key", "value", "measure", "tail"),
    [
        ("orders", "g", "o_custkey + 1", "part", ""),
        ("lineitem", "order", "l_orderkey", "order.part", ""),
        (
            "orders",
            "g",
            "o_custkey + 1",
            "total(count())",
            "    having o_custkey + 1 > 7\n",
        ),
        (
            "orders",
            "g",
            "o_custkey + 1",
            "total(count())",
            "        r = rank() window(order by g)\n    qualify r > 0 and o_custkey + 1 > 7\n",
        ),
    ],
)
def test_a_total_keeps_the_let_key_and_member_path(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    mode: str,
    target: str,
    source: str,
    key: str,
    value: str,
    measure: str,
    tail: str,
) -> None:
    models = MODELS.replace(
        "    order_count = count()\n",
        "    order_count = count()\n    part = order_count / total(order_count)\n",
    )
    text = (
        schema(target)
        + models
        + (
            f"query q:\n    from {source}\n    let {key} = {value}\n    group by {key}\n"
            f"    select:\n        {key}\n        metric = {measure}\n{tail}"
        )
    )
    if mode == "project":
        response = _project(tmp_path, capsys, target, text)
        assert response["status"] == "VERIFIED", response
        sql = response["sql"]
    else:
        response = _file(tmp_path, capsys, target, text)
        assert not [d for d in response["diagnostics"] if d["severity"] == "error"]
        [artifact] = response["artifacts"]
        sql = artifact["sql"]
    assert "JOIN" in sql


@pytest.mark.parametrize(
    ("count", "distinct"), [(1, True), (60, True), (61, True), (65, False)]
)
def test_mysql_counts_the_grouped_relation_and_one_table_per_grain(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], count: int, distinct: bool
) -> None:
    keys = [f"a{i}" for i in range(6)]
    fields = "".join(f"    {k}: Int\n" for k in keys)
    select = []
    for mask in range(1, count + 1):
        by = (
            ", ".join(k for i, k in enumerate(keys) if mask & (1 << i))
            if distinct
            else keys[0]
        )
        select.append(f"        n{mask} = total(count(), by {by})\n")
    text = (
        f'shape T:\n{fields}\nsource t: T = mysql.table("t")\n\n'
        "query simple:\n    from t\n    select a0\n\n"
        f"query q:\n    from t\n    group by {', '.join(keys)}\n    select:\n"
        + "".join(select)
    )
    response = _file(tmp_path, capsys, "mysql", text)
    errors = [d for d in response["diagnostics"] if d["severity"] == "error"]
    if distinct and count > 60:
        [error] = errors
        assert error["code"] == "PIE-B1000"
        assert "more than 61 tables in one SELECT" in error["message"]
        assert len(response["artifacts"]) == 1
    else:
        assert errors == []
        _, query = response["artifacts"]
        assert query["sql"].count(" JOIN ") == (count if distinct else 1)

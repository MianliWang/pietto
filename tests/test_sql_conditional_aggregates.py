"""SQL of the conditional count and sum of a group (Phase73 S02),
`sum(1 for o in group if TEST)` and `sum(o.f for o in group if TEST)`, and of a
conditional as the argument of an aggregate, `sum(x if TEST else 0)`, or around one, whose
rows on SQLite and DuckDB are compared with the ones written here."""

from __future__ import annotations


from contextlib import closing
from datetime import date
import itertools
import json
from pathlib import Path
import sqlite3
from typing import Any

import pytest

from pietto import cli, execution

import _pietto_sql_check_project as check_project
import _pietto_sql_emission_public as emission_public
import _pietto_sql_emission_worlds as emission_worlds
from _pietto_sql_emission import compile_case


@pytest.mark.parametrize("form", sorted(emission_worlds.G7_FORMS))
def test_mysql_g7_test_literals_stay_under_bind_safe_literals(tmp_path, form):
    """BB: a test literal is an aggregate argument's, which
    bind_safe_literals keeps in the SQL, so a form without a WHERE literal
    emits its preserve_literals SQL on both families, every reader
    accepting it; M1 to M3 bind their WHERE literal."""
    body = emission_worlds.G7_FORMS[form]
    _, postgres = emission_worlds.s03_world(
        tmp_path / "postgres", "postgres", body, "bind_safe_literals"
    )
    _, mysql = emission_worlds.s03_world(
        tmp_path / "mysql", "mysql", body, "bind_safe_literals"
    )
    postgres = json.loads(postgres)
    if form.startswith("M"):
        assert "$1" in postgres["sql"]
        assert emission_public.decode_public(mysql)["sql"].count("?") == 1
        return
    mysql = emission_public.decode_public(mysql)
    for target, document in (("postgres", postgres), ("mysql", mysql)):
        assert document["sql"] == emission_worlds.G7_FORM_SQL[form, target]


_LEVELS = """table per:
    from orders
    let i = items
    left join i on i.order_id == orders.id
    group by orders.id, orders.customer
    select:
        id = orders.id
        customer = orders.customer
        qty = sum(i.qty)
query result:
    from per
    group by customer
    select:
        customer
        total = sum(qty)
"""


_ORDERED = emission_worlds.S03_FORMS["C1"] + "    order by customer\n"


@pytest.mark.parametrize("body", (_ORDERED, _LEVELS))
def test_a_mysql_sum_reads_only_the_sources_of_its_query(tmp_path, body):
    """The project and the contract may hold a source of the same name in a module
    that the query does not read."""
    root = tmp_path / "alone"
    _, alone = emission_worlds.s03_world(root, "mysql", body)
    contract = json.loads((root / "contract.json").read_text(encoding="utf-8"))
    for source in list(contract["sources"]):
        twin = json.loads(json.dumps(source))
        twin["selector"]["module"] = "archive.pietto"
        twin["relation"]["name"] += " archive"
        contract["sources"].append(twin)
    files = {
        "main.pietto": (root / "main.pietto").read_text(encoding="utf-8"),
        "archive.pietto": emission_worlds.S03_HEADER.format(target="mysql"),
    }
    _, beside = compile_case(tmp_path / "beside", files, json.dumps(contract))
    assert (
        emission_public.decode_public(beside)["sql"]
        == emission_public.decode_public(alone)["sql"]
    )


_FIELDS = {
    "id": "Int",
    "k": "Int",
    "n": "Int?",
    "m": "Int?",
    "paid": "Bool?",
    "note": "Text?",
    "price": "Float?",
    "day": "Date?",
}
_ROWS = [
    # A group of every kind of row, one whose test holds nowhere, and one of None only.
    (1, 1, 5, 2, True, "a", 1.5, "2024-02-29"),
    (2, 1, -3, None, True, "b", -0.0, "2024-01-31"),
    (3, 1, 7, 7, False, "a", 2.5, "2023-12-31"),
    (4, 1, None, 1, True, None, None, None),
    (5, 1, 5, 2, None, "", 4.0, "2024-02-29"),
    (6, 2, 9, 1, False, "A", 8.0, "2024-03-01"),
    (7, 2, 4, None, None, "a ", 0.5, None),
    (8, 3, None, None, True, None, None, None),
]
_SHAPES = "".join(
    [
        "shape Order:\n",
        *(
            f"    {name}: {kind.rstrip('?')}{' | None' if kind.endswith('?') else ''}\n"
            for name, kind in _FIELDS.items()
        ),
        "    order_key = unique(id)\n\n",
        "shape Line:\n    id: Int\n    order_id: Int\n    qty: Int\n    flag: Text\n",
        "    line_key = unique(id)\n\n",
    ]
)
_LINES = [(1, 1, 10, "R"), (2, 1, 20, "N"), (3, 2, 5, "R"), (4, 6, 1, "N")]
_PLACES = {
    # Every aggregate, each kind of value and of test, with HAVING and ORDER BY of outputs.
    "grouped": (
        "    from orders\n    group by k\n    select:\n        k\n"
        "        zero = sum(n if paid else 0)\n"
        "        none = sum(n * 2 - m if paid else None)\n"
        "        mean = avg(n if paid else 0)\n"
        '        big = sum(price * 2.0 if note in ("a", "A") else 0)\n'
        "        texts = count(note if paid else None)\n"
        "        days = count_distinct(day if paid is None or paid else None)\n"
        "        low = min(n if paid else (m if n > 4 else None))\n"
        "        last = max(day if n > 1 else None)\n"
        "        missing = sum(1 if n is None else 0)\n"
        "        share = coalesce(sum(n if 0 < n <= 5 else 0), 0) * 100 / count()\n"
        "    having zero >= 0\n    order by zero desc, k\n",
        [
            (1, 2, 8, 0.5, 8.0, 2, 2, -3, "2024-02-29", 1, 200),
            (2, 0, 0, 0.0, 16.0, 0, 0, 1, "2024-03-01", 0, 200),
            (3, 0, 0, None, 0.0, 0, 0, None, None, 1, 0),
        ],
    ),
    # The whole input as one group, where no row passes the WHERE.
    "empty": (
        "    from orders\n    where id < 0\n    select:\n"
        "        zero = sum(n if paid else 0)\n        mean = avg(n if paid else 0)\n"
        "        texts = count(note if paid else None)\n        low = min(n if paid else 0)\n",
        [(0, None, 0, None)],
    ),
    # A JOIN repeats the orders: their tests and constants are read, their values are not.
    "joined": (
        "    from orders\n    left join lines on lines.order_id == orders.id\n"
        "    group by orders.k\n    select:\n        k = orders.k\n"
        "        qty = sum(lines.qty if orders.paid else 0)\n"
        "        rows = sum(1 if orders.n > 4 else 0)\n"
        '        top = max(orders.n if lines.flag == "R" else None)\n'
        "        kinds = count_distinct(orders.note if lines.qty > 1 else None)\n"
        "        high = max(lines.qty * 2 - orders.n if orders.paid else None)\n"
        "    order by k\n",
        [
            (1, 35, 4, 5, 2, 35),
            (2, 0, 1, None, 0, None),
            (3, 0, 0, None, 0, None),
        ],
    ),
    # Values over keys and aggregates, and a constant.
    "around": (
        "    from orders\n    group by k\n    select:\n        k\n"
        '        label = "one" if k == 1 else ("two" if k == 2 else None)\n'
        "        total = sum(n) if count(n) > 2 else 0\n"
        "        some = sum(n) is not None and count() > 1\n"
        "        picked = k in (1, 3)\n"
        "        mean = sum(price) / count(price) if count(price) > 0 else None\n"
        "        ever = 1 if any(o.paid for o in group) else 0\n"
        "        last = max(day) if k < 3 else None\n"
        "        fixed = 7\n"
        "        larger = max(1 if any(o.paid for o in group) else 0, count(n) - 1)\n"
        "    having total >= 0 and fixed == 7\n    order by total desc, k\n",
        [
            (1, "one", 14, True, True, 2.0, 1, "2024-02-29", 7, 3),
            (2, "two", 0, True, False, 4.25, 0, "2024-03-01", 7, 1),
            (3, None, 0, False, True, None, 1, None, 7, 1),
        ],
    ),
    "around_all": (
        "    from orders\n    where id < 0\n    select:\n"
        '        level = 2\n        name = "all"\n        n = count()\n'
        "        most = max(n) if count(n) > 0 else -1\n",
        [(2, "all", 0, -1)],
    ),
    # A key that is an `and`, whole inside a longer one.
    "around_an_and": (
        "    from orders\n    let both = paid and n > 4\n    group by both\n    select:\n"
        "        both\n        busy = both and count() > 1\n        rows = count()\n"
        "    having busy is None or rows > 3\n    order by rows desc\n",
        [(False, False, 4), (None, None, 3)],
    ),
    # `max(a, b)` and `min(a, b)` compare two values of each row that a group is tested for.
    "larger_of_two": (
        "    from orders\n    group by k\n    select:\n        k\n"
        "        some = any(max(o.n, o.m) == 5 for o in group)\n"
        "        each = all(min(o.id, 7) < 7 for o in group)\n"
        "        small = sum(1 for o in group if max(o.n, 3) == 3)\n"
        "        low = sum(1 for o in group if min(o.n, o.m) < 3)\n"
        "    order by k\n",
        [(1, True, True, 1, 2), (2, False, False, 0, 1), (3, False, False, 0, 0)],
    ),
    # Only a constant is read: the rows are those of the aggregates and groups beside it.
    "a_constant_of_all_rows": (
        "    let totals:\n        from orders\n        select:\n            level = 2\n"
        "            low = min(n)\n    from totals\n    select:\n        level\n",
        [(2,)],
    ),
    "a_constant_of_no_rows": (
        "    let totals:\n        from orders\n        where id < 0\n        select:\n"
        "            level = 2\n            low = min(n)\n"
        "    from totals\n    select:\n        t = sum(level)\n        c = count()\n",
        [(2, 1)],
    ),
    "a_constant_of_groups": (
        "    let groups:\n        from orders\n        group by k\n        select:\n"
        "            level = 2\n            rows = count()\n        having rows > 1\n"
        "    from groups\n    select:\n        level\n",
        [(2,), (2,)],
    ),
}
_BOUGHT = "sum(n if any(l.order_id == orders.id for l in lines) else 0)"
_ANY = (
    "    from orders\n    group by k\n    select:\n        k\n"
    f"        bought = {_BOUGHT}\n"
    "        late = count(note if not any(l.order_id == orders.id for l in lines) else None)\n"
    "    order by k\n",
    [(1, 2, 2), (2, 9, 1), (3, 0, 0)],
)
# A `let` beside the `any(...)`, as the value, inside its predicate and as one of its own.
_LETS = (
    "    from orders\n    let big = n > 4\n    let up = k + 1\n"
    "    let sold = any(l.order_id == orders.id for l in lines)\n"
    "    group by k\n    select:\n        k\n"
    "        late = sum(n if big and any(l.order_id == orders.id for l in lines) else 0)\n"
    "        most = max(up if any(l.order_id == orders.id for l in lines) else None)\n"
    "        texts = count(note if any(l.order_id == up for l in lines) else None)\n"
    "        rows = sum(1 if sold and any(l.qty > up for l in lines) else 0)\n"
    "    order by k\n",
    [(1, 5, 2, 4, 2), (2, 9, 3, 0, 1), (3, 0, None, 0, 0)],
)
# The `any(...)` alone decides: no field of the JOIN rows is read.
_DECIDED = (
    "    from orders\n    inner join lines on lines.order_id == orders.id\n"
    "    let sold = 1 if any(l.qty > 5 for l in lines) else 0\n"
    "    group by orders.k\n    select:\n        k = orders.k\n"
    "        rows = sum(1 if any(l.qty > 5 for l in lines) else 0)\n"
    "        some = sum(sold)\n"
    "        none = count(1 if any(l.qty < 0 for l in lines) else None)\n"
    "    order by k\n",
    [(1, 3, 3, 0), (2, 1, 1, 0)],
)
_ANYS = {"any": _ANY, "lets": _LETS, "decided": _DECIDED}
# MySQL and SQLite projects have no `string_agg`. The JOIN repeats the orders, whose fields the
# tests alone read.
_TEXTS = {
    "texts": (
        "    from orders\n    left join lines on lines.order_id == orders.id\n"
        "    group by orders.k\n    select:\n        k = orders.k\n"
        '        paid = string_agg(lines.flag if orders.paid else None, ",", '
        "order by orders.id, lines.id)\n"
        '        all = string_agg(lower(lines.flag if orders.paid else "x"), ",", '
        "order by orders.id, lines.id)\n"
        '        marks = string_agg("a" if orders.n > 4 else "b", "", order by orders.id, lines.id)\n'
        "    order by k\n",
        [
            (1, "R,N,R", "r,n,r,x,x", "aababa"),
            (2, None, "x,x", "ab"),
            (3, None, None, "b"),
        ],
    ),
    # An `any(...)` in the text and in a key of the order, whole and as a part of it.
    "tested_texts": (
        "    from orders\n    group by k\n    select:\n        k\n"
        "        sold = string_agg(note if any(l.order_id == orders.id for l in lines) "
        'else "-", ",", order by id)\n'
        '        first = string_agg("y" if paid else "n", "", '
        "order by any(l.order_id == orders.id for l in lines) desc, id)\n"
        '        last = string_agg(lower(note), ",", '
        "order by (1 if not any(l.order_id == orders.id for l in lines) else 2), id desc)\n"
        "    order by k\n",
        [
            (1, "a,b,-,-,-", "yynyn", ",a,b,a"),
            (2, "A,-", "nn", "a ,a"),
            (3, "-", "y", None),
        ],
    ),
}


def _projected(
    root: Path, target: str, body: str, header: str = "", *, declarations: str = ""
) -> execution.CompiledQuery:
    """`body` as query `q` of a project of `target`, compiled as `execute()` runs it."""
    connector = check_project.CONNECTORS[target]
    sources = (
        f"{_SHAPES}source orders: Order = {connector.format('orders')}\n"
        f"source lines: Line = {connector.format('lines')}\n\n"
    )
    lines = {"id": "Int", "order_id": "Int", "qty": "Int", "flag": "Text"}
    contract = check_project.contract(
        target,
        check_project.source(target, "main.pietto", "orders", _FIELDS),
        check_project.source(target, "main.pietto", "lines", lines),
    )
    if header:
        protocol = "postgres_extended" if target == "postgres" else f"{target}_prepared"
        contract["environment"].append(
            {"key": "parameter_protocol", "scope": "statement", "value": protocol}
        )
    check_project.write(
        root,
        {"main.pietto": f"{sources}{declarations}query q{header}:\n{body}"},
        contract,
    )
    return execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="q",
        dialect=target,
        emission_contract="contract.json",
    )


def _emitted(compiled: execution.CompiledQuery) -> str:
    assert compiled.emission is not None
    return json.loads(compiled.emission)["sql"]


def _in_a_file(
    root: Path, target: str, body: str, capsys: pytest.CaptureFixture[str]
) -> dict[str, Any]:
    connector = check_project.CONNECTORS[target].replace("app.", "")
    path = root / f"{target}.pietto"
    path.write_text(
        f"{_SHAPES}source orders: Order = {connector.format('orders')}\n"
        f"source lines: Line = {connector.format('lines')}\n\nquery q:\n{body}",
        encoding="utf-8",
    )
    cli.main(["emit-sql", str(path), "--dialect", target, "--format", "json"])
    return json.loads(capsys.readouterr().out)


def _on_sqlite(sql: str, *bound: Any) -> list[tuple[Any, ...]]:
    with closing(sqlite3.connect(":memory:")) as connection:
        for name, columns, rows in (
            ("orders", ", ".join(_FIELDS), _ROWS),
            ("lines", "id, order_id, qty, flag", _LINES),
        ):
            connection.execute(f"CREATE TABLE {name} ({columns})")
            marks = ", ".join("?" * len(rows[0]))
            connection.executemany(f"INSERT INTO {name} VALUES ({marks})", rows)
        return connection.execute(sql, bound).fetchall()


@pytest.mark.parametrize("target", check_project.TARGETS)
@pytest.mark.parametrize("place", (*_PLACES, *_ANYS))
def test_a_conditional_stands_in_every_aggregate(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str, place: str
) -> None:
    body, expected = (_PLACES | _ANYS)[place]
    compiled = _projected(tmp_path / "project", target, body)
    if target == "sqlite":
        assert _on_sqlite(_emitted(compiled)) == expected
    if target == "duckdb":
        return
    document = _in_a_file(tmp_path, target, body, capsys)
    assert document["artifacts"], document["diagnostics"]
    if target == "sqlite":
        sql = document["artifacts"][-1]["sql"]
        assert _on_sqlite(sql) == expected
        # Counting by a test needs no total in two halves.
        plain = "SUM(CASE WHEN (`orders`.`n` > 4) THEN 1 ELSE 0 END) AS `rows`"
        assert (plain in sql) == (place == "joined")


@pytest.mark.parametrize("target", check_project.TARGETS)
def test_each_aggregate_in_an_expression_keeps_its_relationship(
    tmp_path: Path, target: str
) -> None:
    declarations = """relationship Early(r: Order):
    r.id < 3
relationship Paid(r: Order):
    r.paid
"""
    body = """    from orders
    group by k
    select:
        k
        plus = sum(1 if Early(orders) else 0) + 1
        both = sum(1 if Early(orders) else 0) + sum(1 if Paid(orders) else 0)
        again = sum(1 if Early(orders) else 0) + sum(1 if Early(orders) else 0)
        mixed = k + sum(1 if Paid(orders) else 0) + count()
    order by k
"""
    compiled = _projected(tmp_path / "valid", target, body, declarations=declarations)
    if target == "sqlite":
        assert _on_sqlite(_emitted(compiled)) == [
            (1, 3, 5, 4, 9),
            (2, 1, 0, 0, 4),
            (3, 1, 1, 0, 5),
        ]
    invalid = body.replace("Paid(orders)", "Paid(orders, orders)", 1)
    with pytest.raises(execution.CompileRejected) as refused:
        _projected(tmp_path / "bad", target, invalid, declarations=declarations)
    assert "PIE-S2604" in str(refused.value)


@pytest.mark.parametrize("target", check_project.TARGETS)
@pytest.mark.parametrize(
    "value", ("None", "None if count() > 1 else None", "coalesce(None, None) is None")
)
def test_a_none_without_a_type_over_groups_is_refused(
    tmp_path: Path, target: str, value: str
) -> None:
    body = f"    from orders\n    group by k\n    select:\n        v = {value}\n        n = count()\n"
    with pytest.raises(execution.CompileRejected) as refused:
        _projected(tmp_path, target, body)
    assert "PIE-B1003" in str(refused.value)


@pytest.mark.parametrize("place", _TEXTS)
def test_a_text_of_joined_rows_lists_some_of_them_by_a_test(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], place: str
) -> None:
    body, _ = _TEXTS[place]
    sql = _emitted(_projected(tmp_path, "postgres", body))
    assert sql.lower().count("string_agg(") == 3
    document = _in_a_file(tmp_path, "postgres", body, capsys)
    assert document["artifacts"], document["diagnostics"]


@pytest.mark.parametrize(
    "place",
    (
        "    where {}\n    select id\n",
        "    select id, v = 1 if {} else 0\n",
        "    select o = sum(1 if {} else 0)\n",
        "    let w = {}\n    group by k\n    select k, o = max(id if w else 0)\n",
        "    group by k\n    select k, o = count(id if {} else None)\n    order by o\n",
    ),
)
def test_mysql_reads_no_stored_test_within_an_any_for_another(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], place: str
) -> None:
    """MySQL 8.4.12 and 8.4.13 can take the second of two `not any` for true whatever its
    rows are, where one of them reads a row around the `any` that holds them, and can lose a
    comparison of a test within an `any`. Only tests that compare fields with fields of a row
    around them or with literals need no switch, and a field that a relation computes is none."""
    key = "not any(x.k == l.id and {} for x in orders)"
    relations = (
        "\nquery marked:\n    from lines\n    select id, order_id, flag = 1\n"
        "\nquery kept:\n    from marked\n    select id, order_id, flag\n"
    )
    own = "not any(x.n > l.id for x in orders)"
    alone = "not any(l.qty > 2 and x.n == 3 for x in orders)"
    for number, (test, stored) in enumerate(
        (
            (f"{own} and not any(y.k != orders.id for y in orders)", True),
            ("not any(x.n > 3 for x in orders) and l.id + l.order_id == 1", True),
            (f"{own} and not any(y.k != l.id for y in orders)", False),
            (f"{alone} and not any(y.k == l.id for y in orders)", True),
            (key.format("x.n + orders.k == x.k"), True),
            (key.format("coalesce(x.n, orders.k) == x.k"), True),
            (key.format("(orders.k == x.k or x.n is None)"), True),
            (key.format("x.k == x.n + orders.k"), True),
            (key.format("(x.k == orders.k or x.n is None)"), True),
            (key.format("orders.k == x.k"), False),
            (key.format("x.n != 3"), False),
            ("not any(x.n - orders.k == m.flag for x in orders)", True),
            ("not any(x.k == m.flag for x in orders)", True),
            ("not any(x.k == m.id for x in orders)", False),
        )
    ):
        row, rows = ("m", "kept") if "m." in test else ("l", "lines")
        body = "    from orders\n" + place.format(
            f"any({row}.order_id == orders.k and {test} for {row} in {rows})"
        )
        body += relations if rows == "kept" else ""
        artifacts = _in_a_file(tmp_path, "mysql", body, capsys)["artifacts"]
        [file] = [item["sql"] for item in artifacts if item["name"] == "q"]
        project = _emitted(_projected(tmp_path / str(number), "mysql", body))
        for sql in (file, project):
            assert sql.count(",materialization=off") == stored, test


@pytest.mark.parametrize(
    ("tests", "doubled"),
    (
        ("any(l.order_id == k for l in lines) and not {two}", True),
        ("{two} and not any(l.order_id == k for l in lines)", True),
        ("{two}", False),
        (
            "any(l.order_id == k for l in lines) and not any(l.id == n for l in lines)",
            False,
        ),
    ),
)
def test_mysql_removes_the_duplicates_of_no_test_by_the_places_of_its_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], tests: str, doubled: bool
) -> None:
    """MySQL 8.4.12 and 8.4.13 can return a row twice, or lose it, where a test that joins two
    tables stands beside a negative one, or the negative one joins them."""
    two = "any(x.k == orders.id and any(l.id == x.n for l in lines) for x in orders)"
    test = (
        tests.format(two=two)
        .replace("== k", "== orders.k")
        .replace("== n", "== orders.n")
    )
    body = f"    from orders\n    where {test}\n    select id\n"
    [artifact] = _in_a_file(tmp_path, "mysql", body, capsys)["artifacts"]
    project = _emitted(_projected(tmp_path / "project", "mysql", body))
    for sql in (artifact["sql"], project):
        assert sql.count(",duplicateweedout=off") == doubled
        # In a session with a smaller one MySQL joins so in spite of the switch.
        assert sql.count(" SET_VAR(optimizer_search_depth=62)") == doubled
        assert ",materialization" not in sql


def _two(outer: str) -> str:
    """A test of two tables, one inside the other."""
    return f"any(x.k == {outer}.id and any(l.id == x.n for l in lines) for x in orders)"


@pytest.mark.parametrize(
    ("steps", "own", "stored"),
    ((3, True, 0), (4, True, 1), (8, True, 2), (12, False, 0)),
)
def test_mysql_stores_a_step_of_a_chain_of_tests(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    steps: int,
    own: bool,
    stored: int,
) -> None:
    """MySQL 8.4.13 plans the tests of a chain of queries at once: 12 tables with
    `duplicateweedout=off` can take it longer than anybody waits."""
    names = ["orders", *(f"t{step}" for step in range(1, steps + 1))]
    chain = "".join(
        f"table {name}:\n    from {read}\n    where any(b.n == {read}.id for b in "
        f"{read if own else 'orders'})\n    select id, k, n\n\n"
        for read, name in itertools.pairwise(names)
    )
    body = f"    from {names[-1]}\n    select id\n\n{chain}"
    artifacts = _in_a_file(tmp_path, "mysql", body, capsys)["artifacts"]
    [file] = [item["sql"] for item in artifacts if item["name"] == "q"]
    project = _emitted(_projected(tmp_path / "project", "mysql", body))
    for sql in (file, project):
        # Each read of a stored step is one of a copy where the next step reads it twice.
        limits = stored * (3 if own else 1)
        assert sql.count("LIMIT 18446744073709551615") == limits
        assert sql.count(",duplicateweedout=off") == own
        assert ",semijoin" not in sql


@pytest.mark.parametrize(
    ("body", "stored", "switch"),
    (
        # Without the switch even eight or ten tests over two tables need no stored step.
        *(
            (
                "    from orders\n    where "
                + " and ".join(
                    f"any(x.id == orders.n for x in v{i})" for i in range(count)
                )
                + "\n    select id\n\n"
                + "".join(
                    f"table v{i}:\n    from lines\n    let o = orders\n"
                    f"    inner join o on o.id == lines.order_id\n    where o.n != {i}\n"
                    "    select:\n        id = lines.id\n\n"
                    for i in range(count)
                ),
                0,
                None,
            )
            for count in (8, 10)
        ),
        # The `where` of a query picks its rows before its JOINs.
        (
            "    from orders\n"
            + "".join(
                f"    let j{i} = lines\n    inner join j{i} on j{i}.id == orders.k\n"
                for i in range(6)
            )
            + f"    where {_two('orders')} and {_two('orders')} and orders.id == 5\n"
            "    select:\n        id = orders.id\n",
            0,
            "semijoin",
        ),
        # Only after the WHERE is the sixth JOIN one table too many even with t stored.
        *(
            (
                "    from t\n"
                + "".join(
                    f"    let j{i} = lines\n    inner join j{i} on j{i}.id == t.k\n"
                    for i in range(joins)
                )
                + f"    where {_two('t')} and {_two('t')} and t.id == 5\n"
                "    select:\n        id = t.id\n\n"
                "table t:\n    from orders\n"
                f"    where {_two('orders')} and {_two('orders')}\n    select id, k, n\n",
                stored,
                switch,
            )
            for joins, stored, switch in (
                (5, 1, "duplicateweedout"),
                (6, 0, "semijoin"),
            )
        ),
        # The tests that a JOIN brings are those of the table that it reads.
        (
            "    from t\n    let j = lines\n    inner join j on j.id == t.k\n"
            f"    where {_two('t')} and {_two('t')} and not {_two('t')}\n"
            "    select:\n        id = t.id\n\n"
            "table t:\n    from orders\n"
            f"    where {_two('orders')} and {_two('orders')}\n    select id, k, n\n",
            1,
            "duplicateweedout",
        ),
    ),
)
def test_mysql_stores_only_a_table_whose_tests_it_cannot_plan(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    stored: int,
    switch: str | None,
) -> None:
    """A relation that MySQL stores is read whole: 1 s in place of 0.001 over 100,000 rows where
    the query picks one of them."""
    artifacts = _in_a_file(tmp_path, "mysql", body, capsys)["artifacts"]
    [file] = [item["sql"] for item in artifacts if item["name"] == "q"]
    project = _emitted(_projected(tmp_path / "project", "mysql", body))
    for sql in (file, project):
        assert sql.count("LIMIT 18446744073709551615") == stored
        for name in ("semijoin", "duplicateweedout"):
            assert sql.count(f",{name}=off") == (name == switch)
        before, _, _ = sql.partition("LIMIT 18446744073709551615")
        assert not stored or "JOIN" not in before


@pytest.mark.parametrize(
    ("clauses", "file", "project"),
    (
        ("    where {many} and not {two}\n    select id\n", "semijoin", "semijoin"),
        (
            "    where {two} and not {two}\n    select id\n",
            "duplicateweedout",
            "duplicateweedout",
        ),
        (
            "    group by k\n    select:\n        k\n        v = count(id if {held} else None)\n",
            "semijoin",
            None,
        ),
        ("    select:\n        v = count(id if {held} else None)\n", None, None),
    ),
)
def test_mysql_answers_tests_by_themselves_that_it_cannot_join(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    clauses: str,
    file: str | None,
    project: str | None,
) -> None:
    """No relation stands between the tests of one query, so MySQL 8.4.13 would plan them all
    at once."""
    two = "any(x.k == orders.id and any(l.id == x.n for l in lines) for x in orders)"
    held = "any(x.k == orders.id and any(l.id == x.n for l in lines) and 1 == 2 for x in orders)"
    body = "    from orders\n" + clauses.format(
        many=" and ".join([two] * 5), two=two, held=held
    )
    [artifact] = _in_a_file(tmp_path, "mysql", body, capsys)["artifacts"]
    emitted = _emitted(_projected(tmp_path / "project", "mysql", body))
    for sql, switch in ((artifact["sql"], file), (emitted, project)):
        for name in ("semijoin", "duplicateweedout"):
            assert sql.count(f",{name}=off") == (name == switch)


_LOW = _BOUGHT.replace("sum", "min")


@pytest.mark.parametrize(
    ("outputs", "tail", "said"),
    [
        (("min(note)", _BOUGHT), "", "PIE-S2314 error: Aggregate function min"),
        (("max(note)", _LOW), "", "PIE-S2314 error: Aggregate function max"),
        (
            ("min(n)", _LOW),
            f"    having:\n        {_BOUGHT} > 2\n",
            "PIE-S2103 error: This `having` needs a query of its own",
        ),
        (
            ("min(n)", _LOW),
            f"    order by {_BOUGHT}\n",
            "PIE-S2321 error: Unsupported grouped ORDER BY item",
        ),
    ],
)
def test_a_refusal_beside_an_any_in_an_aggregate_says_why_in_a_project(
    tmp_path: Path, outputs: tuple[str, str], tail: str, said: str
) -> None:
    body = (
        "    from orders\n    group by k\n    select:\n        k\n"
        f"        first = {outputs[0]}\n        second = {outputs[1]}\n{tail}"
    )
    with pytest.raises(execution.CompileRejected) as refused:
        _projected(tmp_path, "duckdb", body)
    assert said in str(refused.value)
    assert "PIE-S2333" not in str(refused.value)


@pytest.mark.parametrize("joined", (False, True))
@pytest.mark.parametrize(
    ("argument", "code", "said"),
    (
        (
            'orders.n if startswith(orders.note, "a") else 0',
            "PIE-S2103",
            'Unknown function: startswith; write `starts_with(orders.note, "a")`',
        ),
        (
            "orders.n if orders.note == 3 else 0",
            "PIE-S2105",
            "Invalid operands for operator ==",
        ),
        (
            'orders.n if orders.paid else (0 if orders.n in ("a", "b") else 1)',
            "PIE-S2105",
            "Invalid operands",
        ),
        (
            'orders.n if orders.paid else size("a")',
            "PIE-S2103",
            "Unknown function: size",
        ),
    ),
)
def test_an_error_within_a_conditional_is_reported_at_its_place(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    argument: str,
    code: str,
    said: str,
    joined: bool,
) -> None:
    join = "    left join lines on lines.id == orders.id\n" if joined else ""
    body = (
        f"    from orders\n{join}    group by orders.k\n    select:\n        k = orders.k\n"
        f"        total = sum({argument})\n        low = min({argument})\n"
    )
    found = [
        (item["code"], item["message"])
        for item in _in_a_file(tmp_path, "postgres", body, capsys)["diagnostics"]
    ]
    assert [item[0] for item in found] == [code, code]
    assert all(message.startswith(said) for _, message in found)
    with pytest.raises(execution.CompileRejected) as refused:
        _projected(tmp_path / "project", "postgres", body)
    assert f"{code} error: {said}" in str(refused.value)
    assert "PIE-S2315" not in str(refused.value)


_DEFS = """def paid_total(total: Int, paid: Bool | None) -> Int | None:
    return total if paid else None

def doubled(value: Int | None) -> Int | None:
    return value * 2

"""


@pytest.mark.parametrize(
    ("call", "said"),
    (
        ("paid_total(n, paid)", "paid_total at position 1 (total): expected Int, got"),
        ("doubled(price)", "doubled at position 1 (value): expected Int | None, got"),
    ),
)
@pytest.mark.parametrize(
    "tail",
    (
        "        total = sum({})\n",
        "        total = coalesce(sum({}), 0) + 1\n",
        "        rows = count()\n    having sum({}) > 1\n",
    ),
)
def test_a_def_argument_that_does_not_fit_is_the_error_of_an_aggregate_of_the_call(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    monkeypatch: pytest.MonkeyPatch,
    call: str,
    said: str,
    tail: str,
) -> None:
    monkeypatch.setattr(f"{__name__}._SHAPES", _SHAPES + _DEFS)
    body = (
        f"    from orders\n    group by k\n    select:\n        k\n{tail.format(call)}"
    )
    [found] = _in_a_file(tmp_path, "postgres", body, capsys)["diagnostics"]
    assert found["code"] == "PIE-S2395" and said in found["message"]
    with pytest.raises(execution.CompileRejected) as refused:
        _projected(tmp_path / "project", "postgres", body)
    place = f"{found['location']['line']}:{found['location']['column']}"
    assert f"{place} PIE-S2395 error: {found['message']}" in str(refused.value)
    assert "PIE-S2333" not in str(refused.value)


@pytest.mark.parametrize("read", ("{}", "value"))
@pytest.mark.parametrize(
    ("aggregate", "value"),
    (
        ("string_agg({}, ',', order by id)", 'coalesce(note, "-") if paid else "z"'),
        ("string_agg({}, ',', order by id)", "note if n > 4 else lower(trim(note))"),
        ("sum({})", "n * 2 - m if paid else k"),
        ("avg({})", "Float(n) * 2.0 if paid else price"),
        ("count({})", "lower(note) if paid else None"),
        ("count({})", "Float(n) * 2.0 if paid else -Float(k)"),
        ("count_distinct({})", "lower(note) if paid else note"),
        ("min({})", "(price if n > 4 else 0.5) if paid else Float(k)"),
        ("max({})", "day if n > 1 else None"),
    ),
)
def test_compile_query_takes_what_emit_sql_verifies_of_a_conditional(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    aggregate: str,
    value: str,
    read: str,
) -> None:
    aggregate = aggregate.replace("'", '"').format(read.format(value))
    let = "" if read == "{}" else f"    let value = {value}\n"
    body = f"    from orders\n{let}    group by k\n    select:\n        k\n        v = {aggregate}\n"
    compiled = _projected(tmp_path, "postgres", body)
    cli.main(
        [
            *("emit-sql", "--project", str(tmp_path), "--module", "main.pietto"),
            *("--kind", "query", "--name", "q", "--dialect", "postgres"),
            *("--emission-contract", "contract.json", "--format", "json"),
        ]
    )
    document = json.loads(capsys.readouterr().out)
    assert document["status"] == "VERIFIED"
    assert document["sql"] == _emitted(compiled)


@pytest.mark.parametrize(
    ("argument", "join", "code"),
    (
        ("price if paid else nothing", "", "PIE-S2333"),
        ("price if paid else (None if n > 1 else None)", "", "PIE-S2333"),
        (
            "price if paid else nothing",
            "    left join lines on lines.id == orders.id\n",
            "PIE-S2315",
        ),
    ),
)
def test_a_project_says_which_value_of_a_conditional_is_always_none(
    tmp_path: Path, argument: str, join: str, code: str
) -> None:
    body = (
        f"    from orders\n{join}    let nothing = None\n    group by k\n    select:\n"
        "        k = orders.k\n        total = sum({})\n"
    )
    with pytest.raises(execution.CompileRejected) as refused:
        _projected(tmp_path / "refused", "postgres", body.format(argument))
    said = str(refused.value)
    assert f"{code} error: " in said
    way = " value that is None in every row has no type here: write `None` itself in the conditional that takes it"
    assert way in said
    written = body.replace("    let nothing = None\n", "")
    assert _emitted(
        _projected(
            tmp_path / "taken", "postgres", written.format("price if paid else None")
        )
    )


@pytest.mark.parametrize("where", ("", "    where coalesce({}, n) > 0\n"))
def test_a_project_names_no_conditional_at_a_let_of_none_that_none_reads(
    tmp_path: Path, where: str
) -> None:
    group = "    group by k\n    select:\n        k\n        total = sum(price)\n"
    let = "    let nothing = None\n"
    with pytest.raises(execution.CompileRejected) as refused:
        _projected(
            tmp_path / "refused",
            "postgres",
            f"    from orders\n{let}{where.format('nothing')}{group}",
        )
    said = str(refused.value)
    assert "PIE-S2333 error: A `let` that is None in every row has no type here" in said
    assert "remove it, and write `None` where it is read" in said
    assert "conditional" not in said
    written = f"    from orders\n{where.format('None')}{group}"
    assert _emitted(_projected(tmp_path / "taken", "postgres", written))


@pytest.mark.parametrize("target", ("postgres", "mysql", "sqlite"))
@pytest.mark.parametrize(
    ("value", "groups"), (("orders.id", [(1, 5), (2, 2)]), ("up", [(1, 5)]))
)
def test_having_of_a_file_holds_an_aggregate_with_an_any(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    target: str,
    value: str,
    groups: list[tuple[int, int]],
) -> None:
    body = (
        "    from orders\n    let up = k + 1\n    group by k\n    select:\n        k\n"
        "        rows = count()\n"
        f"    having:\n        {_BOUGHT.replace('orders.id', value)} * 2 > 3\n    order by k\n"
    )
    document = _in_a_file(tmp_path, target, body, capsys)
    assert document["artifacts"], document["diagnostics"]
    if target == "sqlite":
        assert _on_sqlite(document["artifacts"][-1]["sql"]) == groups


@pytest.mark.parametrize("target", check_project.TARGETS)
def test_a_header_parameter_stands_where_a_constant_does(
    tmp_path: Path, target: str
) -> None:
    body = (
        "    from orders\n    group by k\n    select:\n        k\n"
        "        above = sum(n if n > low else 0)\n"
        "        filled = avg(n if paid else low)\n"
        "        noted = count_distinct(note if note != word else word)\n"
        "        last = max(day if paid else since)\n"
        "        late = count(k if any(l.qty > low and l.order_id == orders.id for l in"
        " lines) else None)\n"
        "    order by k\n"
    )
    header = "(low: Int, word: Text, since: Date)"
    compiled = _projected(tmp_path, target, body, header)
    if target == "sqlite":
        # `?1` to `?3` are the parameters in the header's order.
        assert _on_sqlite(_emitted(compiled), 4, "a", "2024-02-01") == [
            (1, 17, 2.5, 3, "2024-02-29", 2),
            (2, 9, 4.0, 2, "2024-02-01", 0),
            (3, 0, None, 1, None, 0),
        ]


@pytest.mark.parametrize("target", check_project.TARGETS)
def test_a_number_let_stands_over_groups_as_its_number(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """`max(a, b)` tests its second value for None."""
    body = (
        "    from orders\n    let low = 3\n    group by k\n    select:\n        k\n"
        "        most = max(count(), low)\n        least = min(sum(n), low)\n"
        "        known = low is not None and count() > 1\n    order by k\n"
    )
    emitted = [_emitted(_projected(tmp_path / "project", target, body))]
    if target != "duckdb":
        document = _in_a_file(tmp_path, target, body, capsys)
        assert document["artifacts"], document["diagnostics"]
        emitted.append(document["artifacts"][-1]["sql"])
    if target == "sqlite":
        for sql in emitted:
            assert _on_sqlite(sql) == [(1, 5, 3, 1), (2, 3, 3, 1), (3, 3, 0, 0)]


@pytest.mark.parametrize("target", check_project.TARGETS)
@pytest.mark.parametrize(
    ("tail", "expected"),
    (
        (
            "    group by lines.flag\n    select:\n"
            "        label = lines.flag if lines.flag != word else none\n"
            "        busy = sum(lines.qty) > low\n        fixed = low\n"
            "        larger = max(count(), low)\n    order by busy\n",
            [("R", 0, 15, 15), ("-", 1, 15, 15)],
        ),
        (
            "    select:\n        names = concat(word, none)\n        fixed = low\n"
            "        total = sum(lines.qty)\n        busy = count() > low\n",
            [("N-", 15, 36, 0)],
        ),
    ),
    ids=["group", "all"],
)
def test_a_header_parameter_stands_in_an_output_over_joined_rows(
    tmp_path: Path, target: str, tail: str, expected: list[tuple[Any, ...]]
) -> None:
    body = (
        f"    from lines\n    inner join orders on orders.id == lines.order_id\n{tail}"
    )
    header = "(word: Text, none: Text, low: Int)"
    compiled = _projected(tmp_path, target, body, header)
    if target == "sqlite":
        assert _on_sqlite(_emitted(compiled), "N", "-", 15) == expected


@pytest.mark.parametrize("target", check_project.TARGETS)
def test_a_sum_over_joined_groups_reads_the_fields_of_each_input(
    tmp_path: Path, target: str
) -> None:
    body = (
        "    from lines\n    inner join orders on orders.id == lines.order_id\n"
        "    group by orders.k\n    select:\n        k = orders.k\n"
        "        bought = sum(o.qty for o in group if o.paid)\n"
        "        fewer = sum(1 for o in group if o.qty < o.n)\n"
    )
    sql = _emitted(_projected(tmp_path, target, body))
    if target == "sqlite":
        orders: dict[Any, dict[str, Any]] = {
            row[0]: dict(zip(_FIELDS, row, strict=True)) for row in _ROWS
        }
        found: dict[Any, tuple[int, int]] = {}
        for _, order_id, qty, _ in _LINES:
            order = orders[order_id]
            bought, fewer = found.get(order["k"], (0, 0))
            found[order["k"]] = (
                bought + (qty if order["paid"] else 0),
                fewer + (qty < order["n"]),
            )
        assert sorted(_on_sqlite(sql)) == sorted(
            (k, *sums) for k, sums in found.items()
        )


@pytest.mark.parametrize("place", (*_PLACES, *_ANYS, *_TEXTS))
def test_duckdb_aggregates_conditionals(tmp_path: Path, place: str) -> None:
    pa = pytest.importorskip("pyarrow")
    pytest.importorskip("duckdb")
    body, expected = (_PLACES | _ANYS | _TEXTS)[place]
    types = {
        "Int": pa.int64(),
        "Bool": pa.bool_(),
        "Text": pa.string(),
        "Float": pa.float64(),
        "Date": pa.date32(),
    }

    def table(fields: dict[str, str], rows: list[tuple[Any, ...]]) -> Any:
        columns = [
            pa.array([None if v is None else date.fromisoformat(v) for v in values])
            if kind.startswith("Date")
            else pa.array(values, types[kind.rstrip("?")])
            for kind, values in zip(fields.values(), zip(*rows), strict=True)
        ]
        schema = pa.schema(
            pa.field(name, column.type, kind.endswith("?"))
            for (name, kind), column in zip(fields.items(), columns, strict=True)
        )
        return pa.table(columns, schema=schema)

    lines = {"id": "Int", "order_id": "Int", "qty": "Int", "flag": "Text"}
    tables = {"orders": table(_FIELDS, _ROWS), "lines": table(lines, _LINES)}
    joined = place == "joined" or place in _ANYS or place in _TEXTS
    names = ("orders", "lines") if joined else ("orders",)
    with execution.execute(
        _projected(tmp_path, "duckdb", body),
        route="duckdb_arrow",
        access=tuple(execution.DuckDBArrowInput(name, tables[name]) for name in names),
        premise=None,
        parameters=None,
    ) as result:
        rows = [
            tuple(row.values())
            for batch in result
            for row in pa.record_batch(batch).to_pylist()
        ]
    assert [
        tuple(v.isoformat() if isinstance(v, date) else v for v in row) for row in rows
    ] == expected


@pytest.mark.parametrize("target", check_project.TARGETS)
def test_an_extreme_and_a_distinct_count_ask_for_no_row_key(
    tmp_path: Path, target: str
) -> None:
    # Nothing states what makes a row of `few` unique, and one of its rows stands twice.
    body = (
        "    let few:\n        values(n: Int):\n            1\n            1\n            5\n"
        "    from orders\n    inner join few on few.n <= orders.n\n    group by few.n\n"
        "    select:\n        n = few.n\n"
        "        most = max(orders.m if orders.paid else None)\n"
        "        kinds = count_distinct(orders.note)\n    order by n\n"
    )
    sql = _emitted(_projected(tmp_path, target, body))
    if target == "sqlite":
        assert _on_sqlite(sql) == [(1, 2, 4), (5, 2, 3)]


def test_mysql_reads_no_column_by_an_in_list_within_an_aggregates_any(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # MySQL can lose its connection over such a column of a grouped query.
    test = "any(orders.k in (1, 2) and l.qty > orders.k for l in lines)"
    body = (
        "    from orders\n    group by k\n    select:\n        k\n"
        f"        some = sum(1 if {test} else 0)\n"
        f"        most = max(n if not {test} else None)\n"
        "    having some > 0\n    order by most\n"
    )
    sql = _in_a_file(tmp_path, "mysql", body, capsys)["artifacts"][-1]["sql"]
    assert "(`orders`.`k` IN (1, 2))" not in sql
    assert sql.count("(COALESCE(`orders`.`k`, `orders`.`k`) IN (1, 2))") == 5
    # A project computes each value in a relation before the grouped one.
    project = _projected(tmp_path / "project", "mysql", body)
    *relations, grouped = _emitted(project).split("), `p")[:3]
    assert ["EXISTS (" in relation for relation in relations] == [True, True]
    assert "GROUP BY" in grouped and "EXISTS (" not in grouped


_JOINED_LINES = """shape Sale:
    id: Int
    price: Decimal(10, 2)
    paid: Bool
    sale_key = unique(id)
shape Part:
    sale_id: Int
    nr: Int
    rate: Float
    part_key = unique(sale_id, nr)
source sales: Sale = {locator}("sales")
source parts: Part = {locator}("parts")
query result:
    from parts
    left join sales on sales.id == parts.sale_id
    group by parts.nr
    select:
"""


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    ("generator", "argument"),
    (
        (
            "sum(o.rate for o in group if o.paid)",
            "sum(rate if paid else None)",
        ),
        ("sum(1 for o in group if o.paid)", "count(1 if paid else None)"),
        (
            "sum(o.sale_id for o in group if o.nr > 1)",
            "sum(sale_id if parts.nr > 1 else None)",
        ),
    ),
)
def test_a_conditional_sum_over_join_rows_has_its_test_in_the_argument(
    tmp_path, capsys, target, generator, argument
):
    """A Float and a Decimal field too, which such a sum of one input still refuses."""
    texts = []
    for name, value in (("generator", generator), ("argument", argument)):
        path = tmp_path / f"{name}.pietto"
        head = _JOINED_LINES.format(locator=f"{target}.table")
        path.write_text(f"{head}        total = {value}\n", encoding="utf-8")
        assert cli.main(["emit-sql", str(path), "--dialect", target]) == 0
        texts.append(capsys.readouterr().out)
    assert texts[0] == texts[1]


def test_a_conditional_sum_that_a_join_repeats_is_refused(tmp_path, capsys):
    path = tmp_path / "repeated.pietto"
    head = _JOINED_LINES.format(locator="postgres.table").replace(
        "nr\n    sel", "rate\n    sel"
    )
    path.write_text(
        f"{head}        total = sum(o.price for o in group if o.paid)\n",
        encoding="utf-8",
    )
    assert cli.main(["check", str(path), "--format", "json"]) == 1
    [found] = json.loads(capsys.readouterr().out)["diagnostics"]
    assert (found["code"], found["location"]["column"]) == ("PIE-S2381", 17)

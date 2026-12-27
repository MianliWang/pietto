"""Subtotals in DuckDB and SQLite projects: the rows of each form beside an oracle that groups the
rows once for each set, the SQL that each target has for them, and what is refused."""

from __future__ import annotations

from collections.abc import Callable, Iterable
from decimal import Decimal
import json
from pathlib import Path
import sqlite3
from typing import Any

import pytest

import _pietto_sql_check_project as projects
from pietto.compiler import compile_all_sql

Row = tuple[Any, ...]
Set = tuple[str, ...]
FIELDS = {"id": "Int", "g": "Text?", "k": "Int?", "x": "Int?"}
ROWS: tuple[Row, ...] = (
    (1, "a", 1, 10),
    (2, "a", 1, None),
    (3, "a", -2, -7),
    (4, "b", 2, 0),
    (5, "b", None, 5),
    (6, None, 4, 3),
    (7, None, None, None),
    (8, "B", 1, 10),
    (9, "", 0, -3),
)
DECLARATIONS = """\
shape Item:
    id: Int
    g: Text | None
    k: Int | None
    x: Int | None
    item_key = unique(id)

source items: Item = {connector}

"""
PLACES = {"id": 0, "g": 1, "k": 2, "x": 3}
ROLLUP: tuple[Set, ...] = (("g", "k"), ("g",), ())
CUBE: tuple[Set, ...] = (("g", "k"), ("g",), ("k",), ())


def _sum(values: Iterable[int | None]) -> int:
    """A sum over no value is 0."""
    return sum(value for value in values if value is not None)


def _groups(
    rows: Iterable[Row], sets: Iterable[Set]
) -> list[tuple[Set, Row, list[Row]]]:
    """Each set with the values of g and k that its groups show, and the rows of each group."""
    found = []
    for keys in sets:
        groups: dict[Row, list[Row]] = {} if keys else {(None, None): []}
        for row in rows:
            shown = tuple(row[PLACES[key]] if key in keys else None for key in "gk")
            groups.setdefault(shown, []).append(row)
        found += [(keys, shown, group) for shown, group in groups.items()]
    return found


def _level(keys: Set) -> int:
    return 2 * ("g" not in keys) + ("k" not in keys)


def _totals(sets: Iterable[Set]) -> Callable[[list[Row]], list[Row]]:
    return lambda rows: [
        (*shown, _level(keys), len(group), _sum(row[3] for row in group))
        for keys, shown, group in _groups(rows, sets)
    ]


def _flagged(rows: list[Row]) -> list[Row]:
    return [
        ("g" not in keys, "k" not in keys, max((r[0] for r in group), default=None))
        for keys, _, group in _groups(rows, CUBE)
    ]


def _kept(rows: list[Row]) -> list[Row]:
    return [
        ("All" if "g" not in keys else shown[0], len(group))
        for keys, shown, group in _groups(rows, ROLLUP)
        if len(group) > 1
    ]


def _first_rows(rows: list[Row]) -> list[Row]:
    found = [
        (*shown, _level(keys), len(group))
        for keys, shown, group in _groups(rows, ROLLUP)
    ]
    found.sort(
        key=lambda row: (
            row[2],
            row[0] is None,
            row[0] or "",
            row[1] is None,
            row[1] or 0,
        )
    )
    return found[:7]


def _shares(rows: list[Row]) -> list[Row]:
    groups = _groups(rows, ROLLUP)
    return [
        (_level(keys), sum(len(g) for other, _, g in groups if other == keys))
        for keys, _, _ in groups
    ]


def _third(value: int | None) -> int | None:
    """The language's `%` keeps the sign of the dividend."""
    if value is None:
        return None
    return value % 3 if value >= 0 else -(-value % 3)


def _by_third(rows: list[Row]) -> list[Row]:
    kept = [row for row in rows if row[0] > 2]
    thirds = {_third(row[2]) for row in kept}
    by = [(third, False, sum(_third(r[2]) == third for r in kept)) for third in thirds]
    return [*by, (None, True, len(kept))]


def _ends(rows: list[Row]) -> list[Row]:
    return [
        (
            shown[0],
            group[0][2] if group else None,
            "/".join(row[1] for row in group if row[1] is not None)
            if any(row[1] is not None for row in group)
            else None,
        )
        for _, shown, group in _groups([r for r in rows if r[0] > 1], (("g",), ()))
    ]


FORM = """\
    from items
    group by {}
    select:
        g
        k
        level = grouping_id(g, k)
        n = count()
        total = sum(x)
"""
# The declarations of each query beside its rows.
QUERIES: dict[str, tuple[str, Callable[[list[Row]], list[Row]]]] = {
    "rollup": (FORM.format("rollup(g, k)"), _totals(ROLLUP)),
    "cube": (FORM.format("cube(g, k)"), _totals(CUBE)),
    "listed": (
        FORM.format("grouping sets((k), (g, k))"),
        _totals((("k",), ("g", "k"))),
    ),
    "beside": (FORM.format("g, rollup(k)"), _totals((("g", "k"), ("g",)))),
    "product": (FORM.format("rollup(g), rollup(k)"), _totals(CUBE)),
    "flags": (
        """\
    from items
    group by cube(g, k)
    select all_g = grouping(g), all_k = grouping(k), last_id = max(id)
""",
        _flagged,
    ),
    "labels": (
        """\
    from items
    group by rollup(g, k)
    select:
        label = "All" if grouping(g) else g
        n = count()
    having n > 1
""",
        _kept,
    ),
    "first_rows": (
        """\
    from items
    group by rollup(g, k)
    select:
        g
        k
        level = grouping_id(g, k)
        n = count()
    order by level, g, k
    limit 7
""",
        _first_rows,
    ),
    "computed": (
        """\
    from items
    let third = k % 3
    where id > 2
    group by rollup(third)
    select third, all_thirds = grouping(third), n = count()
""",
        _by_third,
    ),
    "filtered": (
        "    from items\n    where id > 2\n    group by rollup(g)\n    select g, n = count()\n",
        lambda rows: [
            (shown[0], len(group))
            for _, shown, group in _groups([r for r in rows if r[0] > 2], (("g",), ()))
        ],
    ),
    "ends": (
        """\
    from items
    where id > 1
    group by rollup(g)
    select g, begin = first(k, order by id), names = string_agg(g, "/", order by id)
""",
        _ends,
    ),
    # A reader that leaves columns of the groups unread: the rows stay.
    "only_level": (
        "    from totals\n    select level\n",
        lambda rows: [(_level(keys),) for keys, _, _ in _groups(rows, ROLLUP)],
    ),
    "only_key": (
        "    from totals\n    select k\n",
        lambda rows: [(shown[1],) for _, shown, _ in _groups(rows, ROLLUP)],
    ),
    "only_rows": (
        "    from totals\n    select n = count()\n",
        lambda rows: [(len(_groups(rows, ROLLUP)),)],
    ),
    "one_level": (
        "    from totals\n    where level == 1\n    select g, total\n",
        lambda rows: [
            (shown[0], _sum(row[3] for row in group))
            for keys, shown, group in _groups(rows, ROLLUP)
            if keys == ("g",)
        ],
    ),
    "shares": (
        "    from totals\n    select level, all = sum(n) window(partition by level)\n",
        _shares,
    ),
    "names": (
        "    from totals\n    select distinct g, all_names = level == 3\n",
        lambda rows: sorted(
            {(shown[0], keys == ()) for keys, shown, _ in _groups(rows, ROLLUP)},
            key=repr,
        ),
    ),
}


def _model(target: str) -> str:
    connector = projects.CONNECTORS[target].format("items")
    totals = "table totals:\n" + FORM.format("rollup(g, k)")
    return (
        DECLARATIONS.format(connector=connector)
        + totals
        + "".join(f"\nquery {name}:\n{body}" for name, (body, _) in QUERIES.items())
    )


def _documents(root: Path, target: str) -> dict[str, dict[str, Any]]:
    source = projects.source(target, "main.pietto", "items", FIELDS)
    projects.write(
        root, {"main.pietto": _model(target)}, projects.contract(target, source)
    )
    emitted = compile_all_sql(
        root, kind="query", dialect=target, emission_contract="contract.json"
    )
    batch = json.loads(emitted.document)
    assert batch["status"] == "VERIFIED", batch
    return {item["owner"]["name"]: item["document"] for item in batch["items"]}


def _sqlite_rows(sql: str, rows: list[Row]) -> list[Row]:
    database = sqlite3.connect(":memory:")
    database.execute(
        "CREATE TABLE items (id INTEGER NOT NULL, g TEXT, k INTEGER, x INTEGER)"
    )
    database.executemany("INSERT INTO items VALUES (?, ?, ?, ?)", rows)
    found = database.execute(sql).fetchall()
    database.close()
    return found


def _duckdb_rows(sql: str, rows: list[Row]) -> list[Row]:
    duckdb = pytest.importorskip("duckdb")
    database = duckdb.connect()
    database.execute(
        "CREATE TEMP TABLE pietto_arrow_0 (c0 BIGINT, c1 VARCHAR, c2 BIGINT, c3 BIGINT)"
    )
    for row in rows:
        database.execute("INSERT INTO pietto_arrow_0 VALUES (?, ?, ?, ?)", row)
    found = database.execute(sql).fetchall()
    database.close()
    return found


@pytest.mark.parametrize(
    ("target", "run"), [("duckdb", _duckdb_rows), ("sqlite", _sqlite_rows)]
)
def test_each_form_has_the_rows_of_its_sets(
    tmp_path: Path, target: str, run: Callable[[str, list[Row]], list[Row]]
) -> None:
    documents = _documents(tmp_path, target)
    assert set(documents) == set(QUERIES)
    for name, (_, oracle) in QUERIES.items():
        for rows in ([], list(ROWS[:1]), list(ROWS)):
            found = run(documents[name]["sql"], rows)
            assert sorted(found, key=repr) == sorted(
                # SQLite has 0 and 1 for a Bool.
                [
                    tuple(
                        int(v) if target == "sqlite" and v in (True, False) else v
                        for v in row
                    )
                    for row in oracle(rows)
                ],
                key=repr,
            ), (name, len(rows))


def test_duckdb_has_the_clause_itself(tmp_path: Path) -> None:
    documents = _documents(tmp_path, "duckdb")
    for name, clause in {
        "rollup": 'GROUP BY ROLLUP ("c1", "c2")',
        "cube": 'GROUP BY CUBE ("c1", "c2")',
        "product": 'GROUP BY CUBE ("c1", "c2")',
        "listed": 'GROUP BY GROUPING SETS (("c2"), ("c2", "c1"))',
        "beside": 'GROUP BY GROUPING SETS (("c1", "c2"), ("c1"))',
    }.items():
        assert clause in documents[name]["sql"]
    assert '(GROUPING("c1") = 1)' in documents["flags"]["sql"]
    assert 'GROUPING("c1", "c2") AS' in documents["rollup"]["sql"]


def test_sqlite_has_one_select_for_each_set(tmp_path: Path) -> None:
    documents = _documents(tmp_path, "sqlite")
    for name, sets in {"rollup": 3, "cube": 4, "listed": 2, "beside": 2}.items():
        sql = documents[name]["sql"]
        assert sql.count(" UNION ALL ") == sets - 1
        assert sql.startswith("WITH `q0` AS (SELECT ")
    # The sets read the rows that a `where` keeps from one relation, which SQLite computes once.
    for name in ("filtered", "computed"):
        sql = documents[name]["sql"]
        assert sql.count("`main`.`items`") == 1
        assert sql.count(" AS MATERIALIZED (") == 1
    # Beside a `first` each set ranks the rows of the table for itself.
    assert documents["ends"]["sql"].count("`main`.`items`") == 2


@pytest.mark.parametrize("target", ["duckdb", "sqlite"])
def test_a_totalled_key_may_be_none_and_a_flag_is_not(
    tmp_path: Path, target: str
) -> None:
    source = projects.source(target, "main.pietto", "items", FIELDS)
    connector = projects.CONNECTORS[target].format("items")
    body = (
        "query q:\n    from items\n    group by rollup(id)\n"
        "    select id, all_ids = grouping(id), level = grouping_id(id), n = count()\n"
    )
    projects.write(
        tmp_path,
        {"main.pietto": DECLARATIONS.format(connector=connector) + body},
        projects.contract(target, source),
    )
    emitted = compile_all_sql(
        tmp_path, kind="query", dialect=target, emission_contract="contract.json"
    )
    batch = json.loads(emitted.document)
    assert batch["status"] == "VERIFIED", batch
    (item,) = batch["items"]
    columns = item["document"]["columns"]
    assert [(c["label"], c["nullable"]) for c in columns] == [
        ("id", True),
        ("all_ids", False),
        ("level", False),
        ("n", False),
    ]
    assert [c["logical_type"]["name"] for c in columns] == ["Int", "Bool", "Int", "Int"]
    assert columns[2]["representation"]["domain"] == {
        "kind": "int_range",
        "min": "0",
        "max": "1",
    }


VALUES = """\
shape Item:
    id: Int
    g: Text | None
    k: Int | None
    x: Int | None
    m: Decimal(6, 2) | None
    item_key = unique(id)

source items: Item = {connector}

"""
VALUED = {**FIELDS, "m": "Decimal?"}
FEW: tuple[Row, ...] = (
    (1, "a", 1, 10, Decimal("1.50")),
    (2, "b", 0, 20, Decimal("0.25")),
)


def _emitted(root: Path, target: str, body: str) -> dict[str, Any]:
    """The document of `q`, over a table that has a Decimal too."""
    connector = projects.CONNECTORS[target].format("items")
    source = projects.source(target, "main.pietto", "items", VALUED)
    text = VALUES.format(connector=connector) + body
    contract = projects.contract(target, source)
    protocol = {"key": "parameter_protocol", "scope": "statement"}
    contract["environment"].append({**protocol, "value": f"{target}_prepared"})
    projects.write(root, {"main.pietto": text}, contract)
    emitted = compile_all_sql(
        root, kind="query", dialect=target, emission_contract="contract.json"
    )
    batch = json.loads(emitted.document)
    found = [i["document"] for i in batch["items"] if i["owner"]["name"] == "q"]
    return found[0] if found else batch["failure"]


def _rows(root: Path, target: str, body: str, rows: tuple[Row, ...]) -> list[Row]:
    """What the target returns for `q`, sorted, with SQLite's text of a Decimal as one."""
    document = _emitted(root, target, body)
    assert document["status"] == "VERIFIED", document["blockers"]
    columns = [column["logical_type"]["name"] for column in document["columns"]]
    if target == "sqlite":
        database: Any = sqlite3.connect(":memory:")
        types = "id INTEGER NOT NULL, g TEXT, k INTEGER, x INTEGER, m TEXT"
        database.execute(f"CREATE TABLE items ({types}) STRICT")
        rows = tuple(
            (*row[:4], None if row[4] is None else str(row[4])) for row in rows
        )
        name = "items"
    else:
        database = pytest.importorskip("duckdb").connect()
        name = "pietto_arrow_0"
        types = "c0 BIGINT NOT NULL, c1 VARCHAR, c2 BIGINT, c3 BIGINT, c4 DECIMAL(6, 2)"
        database.execute(f"CREATE TEMP TABLE {name} ({types})")
    for row in rows:
        database.execute(f"INSERT INTO {name} VALUES (?, ?, ?, ?, ?)", row)
    try:
        found = database.execute(document["sql"]).fetchall()
    finally:
        database.close()
    read = {"Decimal": lambda v: Decimal(v).normalize(), "Bool": bool}
    return sorted(
        (
            tuple(
                v if v is None or kind not in read else read[kind](v)
                for kind, v in zip(columns, row, strict=True)
            )
            for row in found
        ),
        key=repr,
    )


BOTH = pytest.mark.parametrize("target", ["duckdb", "sqlite"])


@BOTH
def test_a_total_keeps_the_group_of_none_apart_from_the_grand_total(
    tmp_path: Path, target: str
) -> None:
    rows = (*FEW, (3, "c", None, 4, None), (4, "d", None, 7, None))
    body = """query q:
    from items
    group by rollup(k)
    select n = count(), a = total(count())
    having k is None and {}
"""
    assert _rows(tmp_path / "total", target, body.format("grouping(k)"), rows) == [
        (4, 4)
    ]
    assert _rows(tmp_path / "data", target, body.format("not grouping(k)"), rows) == [
        (2, 4)
    ]


@BOTH
@pytest.mark.parametrize(
    ("expression", "detail", "total", "empty"),
    [
        ("100 / sum(x) if not grouping(id) else -1", (-20, 20), -1, -1),
        ("0 if id is None else 100 / sum(x)", (-20, 20), 0, 0),
        ("not grouping(id) and 100 / sum(x) > 5", (False, True), False, False),
        ("grouping(id) or 100 / sum(x) > 5", (False, True), True, True),
        (
            "1 <= (0 if grouping(id) else 1) <= 100 / sum(x)",
            (False, True),
            False,
            False,
        ),
        (
            "sum(id) * 3074457345618258603 if not grouping(id) else 0",
            (3074457345618258603, 6148914691236517206),
            0,
            0,
        ),
        ("sum(m) / count() if not grouping(id) else 0", (1, 2), 0, 0),
        ("coalesce(grouping_id(id), 100 / sum(x))", (0, 0), 1, 1),
        (
            "rank() window(order by 100 / sum(x) if not grouping(id) else 0)",
            (1, 3),
            2,
            1,
        ),
        (
            "sum(100 / sum(x) if not grouping(id) else 0) window(partition by grouping(id))",
            (0, 0),
            0,
            0,
        ),
    ],
)
def test_a_branch_can_leave_out_the_total(
    tmp_path: Path,
    target: str,
    expression: str,
    detail: tuple[int, int],
    total: int,
    empty: int,
) -> None:
    """Below the test the grand total would divide by zero or overflow."""
    body = f"""\
query q:
    from items
    group by rollup(id)
    select id, flag = grouping(id), v = {expression}
"""
    rows = ((1, "a", 1, -5, Decimal("1.00")), (2, "b", 2, 5, Decimal("2.00")))
    assert _rows(tmp_path / "empty", target, body, ()) == [(None, True, empty)]
    assert _rows(tmp_path / "full", target, body, rows) == [
        (1, False, detail[0]),
        (2, False, detail[1]),
        (None, True, total),
    ]


@BOTH
@pytest.mark.parametrize("group", ["", "    group by g\n", "    group by rollup(g)\n"])
def test_a_boolean_result_tests_its_left_operand_first(
    tmp_path: Path, target: str, group: str
) -> None:
    """A zero decides the result, a NULL still needs the right side."""
    value, divisor = ("min(k)", "min(id)") if group else ("k", "id")
    body = f"""\
query q:
    from items
{group}    select:
        g
        a = {value} != 0 and 100 / {value} > 5
        b = {value} == 0 or 100 / {value} < 5
        c = 1 <= {value} <= 100 / {value}
        d = {value} == 1 and 100 / {divisor} < 0
        e = {value} == 1 or 100 / {divisor} > 0
"""
    rows = (*FEW, (3, "c", None, None, None))
    expected: list[Row] = [
        ("a", True, False, True, False, True),
        ("b", False, True, False, False, True),
        ("c", None, None, None, False, True),
    ]
    if "rollup" in group:
        expected.append((None, False, True, False, False, True))
    assert _rows(tmp_path, target, body, rows) == expected


def test_a_chain_of_nullable_guards_reads_each_divisor_in_order(tmp_path: Path) -> None:
    # A simple CASE with two WHENs would double the previous test at each step in DuckDB.
    chain = " and ".join(["k != 0", *(f"{i} / k > 0" for i in range(1, 21))])
    body = f"query q:\n    from items\n    group by rollup(k)\n    select k, v = {chain}, c = count()\n"
    assert _rows(tmp_path, "duckdb", body, FEW) == [
        (0, False, 1),
        (1, True, 1),
        (None, None, 2),
    ]


@pytest.mark.parametrize("target", projects.TARGETS)
@pytest.mark.parametrize("guard", ["not grouping(id)", "id is not None"])
def test_a_guard_keeps_the_precision_of_the_averaged_values(
    tmp_path: Path, target: str, guard: str
) -> None:
    """The precision comes from the averaged values, even across a stage."""
    body = f"""\
query q:
    from items
    group by rollup(id)
    select v = round(avg(m) * 0.015, 2) if {guard} else 0
"""
    document = _emitted(tmp_path, target, body)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert document["columns"][0]["logical_type"]["parameters"] == {
        "precision": 7,
        "scale": 2,
    }


@pytest.mark.parametrize("target", projects.TARGETS)
def test_a_guard_on_a_joined_key_reads_the_totalled_key(
    tmp_path: Path, target: str
) -> None:
    body = """\
table labels:
    from items
    select label = id

query q:
    from items
    inner join labels on items.id == labels.label
    group by rollup(id)
    select v = round(avg(m) * 0.015, 2) if id is not None else 0
"""
    document = _emitted(tmp_path, target, body)
    assert document["status"] == "VERIFIED", document
    assert document["columns"][0]["logical_type"]["parameters"] == {
        "precision": 7,
        "scale": 2,
    }


@BOTH
def test_a_guarded_average_rounds_the_whole_product(
    tmp_path: Path, target: str
) -> None:
    """One third of a large factor, and a half cent, on both sides of zero."""
    body = """\
query q:
    from items
    group by rollup(g)
    select:
        g
        large = round(avg(m) * 100000000000, 2) if not grouping(g) else 0
        half = round(avg(m) * 0.015, 2) if not grouping(g) else 0
        total = round(avg(m) * 100000000000, 2) if grouping(g) else 0
        rate = round(avg(m) * (100 / sum(x)), 2) if not grouping(g) and sum(x) != 0 else 0
"""
    rows = tuple(
        (i, g, 1, x, Decimal(f"{v}.00") if v is not None else None)
        for i, (g, x, v) in enumerate(
            [
                ("a", 1, 1),
                ("a", 0, 0),
                ("a", 0, 0),
                ("a", 0, None),
                ("b", -1, -1),
                ("b", 0, 0),
                ("b", 0, 0),
                ("c", 0, None),
            ],
            1,
        )
    )
    third = Decimal("33333333333.33")
    cent = Decimal("0.01")
    assert _rows(tmp_path / "full", target, body, rows) == [
        ("a", third, cent, 0, Decimal("33.33")),
        ("b", -third, -cent, 0, Decimal("33.33")),
        ("c", None, None, 0, 0),
        (None, 0, 0, 0, 0),
    ]
    assert _rows(tmp_path / "part", target, body, rows[:4])[-1] == (
        None,
        0,
        0,
        third,
        0,
    )
    assert _rows(tmp_path / "empty", target, body, ()) == [(None, 0, 0, None, 0)]


@BOTH
def test_a_guard_with_two_fractions_keeps_their_separate_rounding(
    tmp_path: Path, target: str
) -> None:
    """Each third rounds to twelve places before the multiplication and addition."""
    body = """\
query q:
    from items
    group by rollup(g)
    select:
        g
        value = round(avg(m) + (max(m) / count(m)) * 100000000000, 2) if not grouping(g) else 0
"""
    rows = (
        (1, "a", 1, 1, Decimal("1.00")),
        (2, "a", 1, 0, Decimal("0.00")),
        (3, "a", 1, 0, Decimal("0.00")),
    )
    expected = [("a", Decimal("33333333333.63"))]
    assert (
        _rows(tmp_path / "plain", target, body.replace("rollup(g)", "g"), rows)
        == expected
    )
    assert _rows(tmp_path / "sets", target, body, rows) == [*expected, (None, 0)]


@BOTH
def test_a_coalesce_can_leave_out_a_rounded_average(
    tmp_path: Path, target: str
) -> None:
    body = """\
query q:
    from items
    group by rollup(g)
    select g, v = coalesce(0 if grouping(g) else None, round(avg(m) * (100 / sum(x)), 2))
"""
    rows = ((1, "a", 1, 1, Decimal("1.00")), (2, "b", 1, -1, Decimal("0.50")))
    assert _rows(tmp_path, target, body, rows) == [
        ("a", 100),
        ("b", -50),
        (None, 0),
    ]


@BOTH
def test_a_taken_branch_still_divides(tmp_path: Path, target: str) -> None:
    body = """\
query q:
    from items
    group by rollup(g)
    select v = grouping(g) and 100 / count() > 5
"""
    error = (
        sqlite3.OperationalError
        if target == "sqlite"
        else pytest.importorskip("duckdb").Error
    )
    with pytest.raises(error, match="(?i)division by zero"):
        _rows(tmp_path, target, body, ())


@BOTH
def test_a_total_reads_the_rows_of_its_key(tmp_path: Path, target: str) -> None:
    """The key is None in its total, and what an aggregate reads there is not."""
    body = """\
query q:
    from items
    group by rollup(m)
    select m, n = count(m), mean = avg(m), whole = round(avg(m), 1), most = max(m), first_m = first(m, order by id)
"""
    low, high = Decimal("0.25"), Decimal("1.5")
    assert _rows(tmp_path, target, body, FEW) == sorted(
        [
            (high, 1, high, high, high, high),
            (low, 1, low, Decimal("0.3"), low, low),
            (None, 2, Decimal("0.875"), Decimal("0.9"), high, high),
        ],
        key=repr,
    )


@BOTH
def test_two_keys_of_one_column_are_two_keys(tmp_path: Path, target: str) -> None:
    body = """\
table twice:
    from items
    select a = k, b = k

query q:
    from twice
    group by cube(a, b)
    select a, b, level = grouping_id(a, b), n = count()
    having grouping(a) or b is not None or grouping(b)
"""
    assert _rows(tmp_path, target, body, FEW) == sorted(
        [
            row
            for k in (0, 1)
            for row in ((k, k, 0, 1), (k, None, 1, 1), (None, k, 2, 1))
        ]
        + [(None, None, 3, 2)],
        key=repr,
    )


@BOTH
@pytest.mark.parametrize("by", ["g, fixed", "grouping sets((g, fixed))"])
@pytest.mark.parametrize("key", ["partition by", "order by"])
def test_a_window_keeps_the_selected_constant_group_key_for_limit(
    tmp_path: Path, target: str, by: str, key: str
) -> None:
    """The order includes both keys by their output names, even after a window splits the query."""
    body = f"""\
query q:
    from items
    let fixed = 7
    group by {by}
    select g, two = fixed, n = count(), peers = count() window({key} grouping_id(g))
    order by g, two
    limit 1
"""
    assert _rows(tmp_path / "both", target, body, FEW) == [("a", 7, 1, 2)]
    missing = body.replace("order by g, two", "order by two")
    document = _emitted(tmp_path / "missing", target, missing)
    assert document["status"] == "BLOCKED"
    assert "PIE-S2389" in [found["code"] for found in document["diagnostics"]]


@BOTH
def test_a_limit_above_more_groups_than_rows_stays(tmp_path: Path, target: str) -> None:
    """DuckDB 2.0.1 expects no more groups than rows, and leaves out a LIMIT above that number."""
    body = """\
query q:
    from items
    group by cube(g, k)
    select g, k, level = grouping_id(g, k), n = count()
    having g is not None or grouping(g)
    order by level, g, k
    limit 4
"""
    assert _rows(tmp_path, target, body, FEW) == sorted(
        [("a", 1, 0, 1), ("b", 0, 0, 1), ("a", None, 1, 1), ("b", None, 1, 1)],
        key=repr,
    )


@BOTH
def test_a_total_whose_parts_leave_64_bits_is_exact(
    tmp_path: Path, target: str
) -> None:
    """The groups of `x` hold one value each and need no check, its total does."""
    body = (
        "query q:\n    from items\n    group by rollup(x)\n    select x, s = sum(x)\n"
    )
    big = 2**62
    rows = tuple((i, None, None, x, None) for i, x in enumerate((big, big + 1, -big)))
    assert _rows(tmp_path, target, body, rows) == sorted(
        [(big, big), (big + 1, big + 1), (-big, -big), (None, big + 1)], key=repr
    )


def test_sqlite_divides_only_where_an_aggregate_reads_the_result(
    tmp_path: Path,
) -> None:
    """Computed once for all sets, `part` would divide by the 0 of each row."""
    body = """\
table parts:
    from items
    select g, k, part = x / k

query q:
    from parts
    group by {}
    select g, s = sum(o.part for o in group if o.k != 0)
"""
    plain = _rows(tmp_path / "plain", "sqlite", body.format("g"), FEW)
    assert plain == [("a", 10), ("b", 0)]
    several = _rows(tmp_path / "several", "sqlite", body.format("rollup(g)"), FEW)
    assert several == [*plain, (None, 10)]


@pytest.mark.parametrize("keys", ["g", "rollup(g)"])
def test_sqlite_tests_the_groups_beside_a_first(tmp_path: Path, keys: str) -> None:
    """The HAVING that guards `doubled` stood beside `first` in no statement (PIE-B1008), and takes
    no test of `first` itself, whose row it does not know."""
    body = f"""\
query q:
    from items
    group by {keys}
    select g, begin = first(k, order by id), doubled = sum(x) * 2
    having count() > 1 and begin is None
"""
    rows = ((1, "a", None, 1, None), (2, "a", 5, 2, None), (3, "b", None, 4, None))
    total = [(None, None, 14)] if "rollup" in keys else []
    assert _rows(tmp_path, "sqlite", body, rows) == [("a", None, 6), *total]


@BOTH
def test_the_input_of_the_sets_can_be_any_relation(tmp_path: Path, target: str) -> None:
    """One that ends in a limit; and a JOIN reads the groups twice."""
    body = """\
table some:
    from items
    select id, g, k, x
    order by x desc, id
    limit 1

table totals:
    from some
    group by rollup(g, k)
    select g, k, level = grouping_id(g, k), s = sum(x)

query q:
    from totals
    let other = totals
    left join other on other.level == totals.level + 1
    select level = totals.level, s = totals.s, above = other.level
"""
    # Level 1 follows level 0; no level is 2 or 4.
    assert _rows(tmp_path, target, body, FEW) == [
        (0, 20, 1),
        (1, 20, None),
        (3, 20, None),
    ]


@BOTH
@pytest.mark.parametrize(
    ("body", "code"),
    [
        (
            "table totals:\n    from items\n    group by rollup(g)\n    select g, s = sum(x)\n\n"
            "query q:\n    from totals\n    select twice = sum(s)\n",
            "PIE-S2333",
        ),
        (
            "query q:\n    from items\n    group by rollup(id)\n"
            "    select id, begin = first(x, order by k)\n",
            "PIE-S2104",
        ),
    ],
)
def test_the_checks_come_before_the_sql(
    tmp_path: Path, target: str, body: str, code: str
) -> None:
    document = _emitted(tmp_path, target, body)
    assert document["status"] == "BLOCKED"
    assert code in [found["code"] for found in document["diagnostics"]]


def test_a_parameter_of_every_set_is_bound_once(tmp_path: Path) -> None:
    body = """\
query q(low: Int):
    from items
    group by rollup(g)
    select g, n = sum(1 for o in group if o.x > low)
    having n > low
"""
    document = _emitted(tmp_path, "sqlite", body)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert document["sql"].count("?1") >= 3 and "?2" not in document["sql"]
    database = sqlite3.connect(":memory:")
    database.execute("CREATE TABLE items (id INT, g TEXT, k INT, x INT, m TEXT)")
    database.execute("INSERT INTO items VALUES (1, 'a', 1, 10, NULL)")
    assert database.execute(document["sql"], (0,)).fetchall() == [("a", 1), (None, 1)]
    database.close()

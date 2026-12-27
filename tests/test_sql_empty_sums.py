"""A `sum` over no rows, or over rows whose values are all None, is 0 of its type
(docs/language.md#a-sum-over-no-rows), and its SQL says so only where that can happen."""

from __future__ import annotations

import contextlib
from datetime import datetime, timedelta
from decimal import Decimal
import json
from pathlib import Path
import re
import sqlite3
from typing import Any

import duckdb
import pytest

import _pietto_sql_check_project as projects
from _pietto_semantic_public import check, codes, output_types, sql
from pietto.compiler import compile_sql
from pietto.execution import compile_query

_FIELDS = {
    "id": "Int",
    "status": "Text",
    "total": "Decimal",
    "fee": "Decimal?",
    "weight": "Float?",
    "disc": "Int?",
    "qty": "Int",
    "a": "Timestamp",
    "b": "Timestamp?",
}
_DUCKDB = {
    "Int": "BIGINT",
    "Text": "VARCHAR",
    "Decimal": "DECIMAL(6, 2)",
    "Float": "DOUBLE",
    "Timestamp": "TIMESTAMP",
}
_SQLITE = {
    "Int": "INTEGER",
    "Text": "TEXT",
    "Decimal": "TEXT",
    "Float": "REAL",
    "Timestamp": "TEXT",
}
_ALL_NONE = (1, "x", "1.50", None, None, None, 2, "2024-01-01 00:00:00.000000", None)
_VALUES = "s = sum(fee), i = sum(disc), w = sum(weight), d = sum(b - a)"
_QUERY = "query result:\n    from orders\n"


def _header(target: str) -> str:
    types = {
        name: kind.replace("Decimal", "Decimal(6, 2)").replace("?", " | None")
        for name, kind in _FIELDS.items()
    }
    fields = "".join(f"    {name}: {kind}\n" for name, kind in types.items())
    connector = projects.CONNECTORS[target].format("orders")
    return (
        f"shape Order:\n{fields}    orders_key = unique(id)\n\n"
        f"source orders: Order = {connector}\n\n"
    )


def _project(tmp_path: Path, target: str, body: str) -> dict[str, Any]:
    source = projects.source(target, "main.pietto", "orders", _FIELDS)
    root = projects.write(
        tmp_path / target,
        {"main.pietto": _header(target) + body},
        projects.contract(target, source),
    )
    emission = compile_sql(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
    )
    document = json.loads(emission.document)
    assert emission.status == "VERIFIED", document["blockers"]
    return document


def _run(target: str, statement: str, *rows: tuple[Any, ...]) -> list[tuple[Any, ...]]:
    """The rows of a DuckDB or SQLite statement over the table `rows`."""
    types, table = (
        (_DUCKDB, "pietto_arrow_0") if target == "duckdb" else (_SQLITE, "orders")
    )
    names = [
        f"c{at}" if target == "duckdb" else name for at, name in enumerate(_FIELDS)
    ]
    columns = ", ".join(
        f"{name} {types[kind.rstrip('?')]}"
        for name, kind in zip(names, _FIELDS.values(), strict=True)
    )
    opened: Any = (
        duckdb.connect() if target == "duckdb" else sqlite3.connect(":memory:")
    )
    with contextlib.closing(opened) as database:
        database.execute(f"CREATE TEMP TABLE {table} ({columns})")
        for row in rows:
            marks = ", ".join("?" * len(row))
            database.execute(f"INSERT INTO {table} VALUES ({marks})", row)
        return database.execute(statement.replace("`main`.", "")).fetchall()


@pytest.mark.parametrize("rows", ((), (_ALL_NONE,)), ids=("no-rows", "only-none"))
@pytest.mark.parametrize("target", ("duckdb", "sqlite"))
def test_a_sum_that_adds_nothing_up_is_the_zero_of_its_type(
    tmp_path: Path, target: str, rows: tuple[tuple[Any, ...], ...]
) -> None:
    body = (
        _QUERY + f"    select n = count(fee), {_VALUES}, a = avg(fee), m = max(disc)\n"
    )
    document = _project(tmp_path, target, body)
    found = _run(target, document["sql"], *rows)
    fee = Decimal("0.00") if target == "duckdb" else "0.00"
    assert [tuple(map(repr, row)) for row in found] == [
        tuple(map(repr, (0, fee, 0, 0.0, 0, None, None)))
    ]
    assert [column["nullable"] for column in document["columns"]] == [
        *[False] * 5,
        *[True] * 2,
    ]


@pytest.mark.parametrize("target", projects.TARGETS)
def test_the_sql_has_a_zero_only_where_a_sum_can_have_nothing_to_add(
    tmp_path: Path, target: str
) -> None:
    grouped = "    group by status\n    select status, "
    bare = _project(tmp_path / "bare", target, _QUERY + grouped + "s = sum(qty)\n")
    assert "coalesce" not in bare["sql"].lower()
    for at, body in enumerate(
        (
            "    select s = sum(qty)\n",
            grouped + "s = sum(disc)\n",
            grouped + "s = sum(qty if qty > 1 else None)\n",
        )
    ):
        document = _project(tmp_path / str(at), target, _QUERY + body)
        assert document["sql"].lower().count("coalesce(") == 1, document["sql"]


@pytest.mark.parametrize(
    ("dialect", "expected"),
    (
        (
            "postgres",
            (
                'CAST(COALESCE(SUM("fee"), 0) AS pg_catalog.numeric(25, 2))',
                'COALESCE(CAST(SUM(CAST("disc" AS pg_catalog.int8)) AS pg_catalog.int8), 0)',
                'COALESCE(SUM("weight" + 0.0), 0.0)',
            ),
        ),
        (
            "mysql",
            (
                "CAST(COALESCE(SUM(`fee`), 0) AS DECIMAL(25, 2))",
                "COALESCE(SUM(`disc`), 0)",
                "COALESCE(CASE WHEN ABS(SUM(`weight`)) < 1e300 THEN SUM(`weight`) + 0e0 "
                "ELSE SUM(`weight` * 0.5e0) * 2e0 END, 0e0)",
            ),
        ),
    ),
)
def test_a_single_file_writes_the_zero_of_each_type(
    dialect: str, expected: tuple[str, ...]
) -> None:
    body = _QUERY + "    select s = sum(fee), i = sum(disc), w = sum(weight)\n"
    text = sql(_header(dialect) + body, dialect)["result"]
    for value in expected:
        assert value in text


def test_a_sqlite_single_file_gives_zero() -> None:
    body = (
        _QUERY
        + "    select i = sum(disc), q = sum(qty), w = sum(weight), d = sum(b - a)\n"
    )
    text = sql(_header("sqlite") + body, "sqlite")["result"]
    assert list(map(repr, _run("sqlite", text)[0])) == ["0", "0", "0.0", "0"]
    assert _run("sqlite", text, _ALL_NONE) == [(0, 2, 0.0, 0)]


_FRAMES = {
    "": (None, 0, ()),
    " rows between 1 preceding and current row": (-1, 0, ()),
    " rows between 0 following and unbounded following": (0, None, ()),
    " rows between 3 preceding and 0 preceding": (-3, 0, ()),
    " rows between 0 following and 0 following": (0, 0, ()),
    " rows between 0 preceding and 0 preceding exclude current row": (0, 0, (0,)),
    " rows between 0 preceding and 0 preceding exclude ties": (0, 0, ()),
    " rows between unbounded preceding and unbounded following": (None, None, ()),
    " rows between 1 preceding and 1 following exclude ties": (-1, 1, ()),
    " rows between 3 preceding and 1 preceding": (-3, -1, ()),
    " rows between 1 following and 2 following": (1, 2, ()),
    " rows between 1 preceding and 1 following exclude current row": (-1, 1, (0,)),
    " rows between 1 preceding and 1 following exclude group": (-1, 1, (0,)),
}


@pytest.mark.parametrize("frame", _FRAMES)
def test_a_window_whose_frame_can_be_empty_gives_zero(
    tmp_path: Path, frame: str
) -> None:
    over = f"window(order by id{frame})"
    body = _QUERY + f"    select id, q = sum(qty) {over}, i = sum(disc) {over}\n"
    start, end, left_out = _FRAMES[frame]
    own_row = (start or 0) <= 0 <= (end or 0) and not left_out
    quantities, discounts = [5, 7, 9], [None, 3, None]
    rows = [
        (
            at,
            "x",
            1,
            None,
            None,
            discounts[at],
            quantities[at],
            datetime(2024, 1, 1),
            None,
        )
        for at in range(3)
    ]

    def total(values: list[int | None], at: int) -> int:
        low = 0 if start is None else max(0, at + start)
        high = 2 if end is None else min(2, at + end)
        places = [place for place in range(low, high + 1) if place - at not in left_out]
        return sum(values[place] or 0 for place in places)

    for target in projects.TARGETS:
        if target in {"mysql", "sqlite"} and "exclude" in frame:
            continue
        document = _project(tmp_path, target, body)
        # The sum of a value that is never None needs no zero where the frame holds its row.
        zeros = len(re.findall(r"coalesce\(", document["sql"], re.IGNORECASE))
        assert zeros == 1 + (not own_row), document["sql"]
        assert [column["nullable"] for column in document["columns"]] == [False] * 3
        if target == "duckdb":
            assert sorted(_run(target, document["sql"], *rows)) == [
                (at, total([*quantities], at), total(discounts, at)) for at in range(3)
            ]
    text = sql(_header("postgres") + body)["result"]
    assert text.count("COALESCE(") == 1 + (not own_row)


@pytest.mark.parametrize("target", ("duckdb", "sqlite"))
def test_a_group_of_none_is_kept_by_a_having_that_zero_passes(
    tmp_path: Path, target: str
) -> None:
    body = _QUERY + (
        "    group by status\n    select status, s = sum(disc)\n"
        "    having sum(disc) <= 0\n    order by s\n"
    )
    document = _project(tmp_path, target, body)
    more = (2, "y", "1.50", None, None, 4, 2, "2024-01-01 00:00:00.000000", None)
    assert _run(target, document["sql"], _ALL_NONE, more) == [("x", 0)]


@pytest.mark.parametrize("target", ("duckdb", "sqlite"))
def test_a_row_that_a_left_join_does_not_find_has_no_sum(
    tmp_path: Path, target: str
) -> None:
    body = (
        "query totals:\n    from orders\n    where qty > 5\n    group by id\n"
        "    select id, s = sum(disc)\n\n"
        "query result:\n    from orders\n    left join totals on totals.id == orders.id\n"
        "    select orders.id, s = totals.s, z = coalesce(totals.s, 0)\n"
    )
    document = _project(tmp_path, target, body)
    assert [column["nullable"] for column in document["columns"]] == [
        False,
        True,
        False,
    ]
    more = (2, "y", "1.50", None, None, None, 9, "2024-01-01 00:00:00.000000", None)
    assert sorted(_run(target, document["sql"], _ALL_NONE, more)) == [
        (1, None, 0),
        (2, 0, 0),
    ]


_FOUND = (2, "y", "1.50", None, None, 5, 2, "2024-01-01 00:00:00.000000", None)


@pytest.mark.parametrize("target", projects.TARGETS)
@pytest.mark.parametrize(
    ("windows", "found"),
    (
        ("w = count() window(partition by status)\n    qualify c > 0", [("y", 1, 1)]),
        ("w = count() window(partition by status)\n    having c > 0", [("y", 1, 1)]),
        ("w = lag(c, 1, 1) window(order by status)", [("x", 0, 1), ("y", 1, 0)]),
    ),
    ids=("qualify", "having", "lag"),
)
def test_a_count_of_a_test_is_never_none_beside_a_window(
    tmp_path: Path, target: str, windows: str, found: list[tuple[Any, ...]]
) -> None:
    """Its query was refused: the sum could be None there and the window's read of it could not."""
    count = "c = sum(1 for o in group if o.disc > 0)"
    body = f"    group by status\n    select status, {count}, {windows}\n"
    document = _project(tmp_path, target, _QUERY + body)
    assert [column["nullable"] for column in document["columns"]] == [False] * 3
    compiled = compile_query(
        tmp_path / target,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
    )
    assert compiled.emission is not None
    if target in ("duckdb", "sqlite"):
        rows = _run(target, document["sql"], _ALL_NONE, _FOUND)
        assert sorted(rows) == found


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_only_the_total_of_all_rows_can_be_over_none(
    tmp_path: Path, target: str
) -> None:
    """A set without a key has a row over an empty table, so its sum has the zero."""
    for sets, bare in (
        ("grouping sets (status, qty)", True),
        ("rollup(status)", False),
    ):
        body = f"    group by {sets}\n    select s = sum(total), f = sum(fee)\n"
        document = _project(tmp_path / str(bare), target, _QUERY + body)
        assert [column["nullable"] for column in document["columns"]] == [False] * 2
        total = "total" if target == "mysql" else '"total"'
        written = re.findall(
            rf"(COALESCE\((?:CAST\()?)?SUM\([^()]*{total}", document["sql"]
        )
        assert written and all(not zero for zero in written) == bare, document["sql"]


@pytest.mark.parametrize("target", ("duckdb", "sqlite"))
def test_the_total_of_all_rows_is_zero_over_an_empty_table(
    tmp_path: Path, target: str
) -> None:
    body = (
        "    group by rollup(status)\n"
        "    select status, n = count(), s = sum(disc), q = sum(qty), top = max(qty)\n"
    )
    document = _project(tmp_path, target, _QUERY + body)
    nullable = [column["nullable"] for column in document["columns"]]
    assert nullable == [True, False, False, False, True]
    assert _run(target, document["sql"]) == [(None, 0, 0, 0, None)]
    rows = _run(target, document["sql"], _ALL_NONE)
    assert sorted(rows, key=str) == [("x", 1, 0, 2, 2), (None, 1, 0, 2, 2)]


def test_a_sum_of_durations_is_a_duration_of_zero(tmp_path: Path) -> None:
    body = _QUERY + "    select d = sum(b - a) + seconds(1)\n"
    statement = _project(tmp_path, "duckdb", body)["sql"]
    assert timedelta(microseconds=_run("duckdb", statement)[0][0]) == timedelta(
        seconds=1
    )


@pytest.mark.parametrize(
    ("value", "way"),
    (
        ("v", "coalesce(max(v), 0)"),
        ("w * 2", "max(w * 2)"),
        ("b - a", "coalesce(max(b - a), seconds(0))"),
        ("spent", "coalesce(max(spent), seconds(0))"),
    ),
)
def test_the_one_value_of_a_group_reads_as_its_sum(value: str, way: str) -> None:
    """The way out of a repeated row: `max` of a None is None, where the sum is 0."""
    text = f"""shape Order:
    id: Int
    v: Int | None
    w: Int
    a: Timestamp
    b: Timestamp | None
    pk = unique(id)
shape Line:
    order_id: Int
source orders: Order = postgres.table("orders")
source lines: Line = postgres.table("lines")
table facts:
    from orders
    inner join lines on lines.order_id == orders.id
    select id = orders.id, v, w, a, b, spent = b - a
query result:
    from facts
    group by id
    select id, s = sum({value})
"""
    [refusal] = check(text)
    assert f"take `{way}`, the one value" in refusal.message
    assert codes(text.replace(f"sum({value})", way)) == []


def test_a_def_takes_a_sum() -> None:
    body = "def twice(x: Int) -> Int: return x * 2\n\n" + _QUERY
    text = (
        _header("postgres") + body + "    select s = twice(sum(disc)), a = avg(disc)\n"
    )
    assert codes(text) == []
    assert output_types(text, "result")["s"] == ("Int", "non_null")
    assert codes(text.replace("sum(disc)", "max(disc)")) == ["PIE-S2395"]


@pytest.mark.parametrize(
    ("value", "message"),
    (
        (
            "sum(fee) is None",
            "`sum(fee)` is never None since 0.2.9: a sum over no rows is 0; to test whether it "
            "added anything, write `count(fee) == 0`",
        ),
        (
            "sum(disc) window(order by id) is not None",
            "A window sum is never None since 0.2.9. To test for no values, compare "
            "the count of the same argument over the same window with 0",
        ),
        (
            "coalesce(sum(disc), 5)",
            "`coalesce(sum(disc), ...)` never gives its second value since 0.2.9: a sum over no "
            "rows is 0; write `sum(disc) if count(disc) > 0 else 5`",
        ),
        ("coalesce(sum(fee), 0)", None),
        ("coalesce(sum(weight), 0.0)", None),
        ("coalesce(sum(weight), Float(0))", None),
        ("coalesce(sum(fee), -0.00)", None),
        ("coalesce(sum(b - a), seconds(-0))", None),
        ("coalesce(sum(b - a), weeks(0.00))", None),
        (
            "coalesce(sum(b - a), seconds(1))",
            "`coalesce(sum(b - a), ...)` never gives its second value since 0.2.9: a sum over no "
            "rows is 0; write `sum(b - a) if count(b - a) > 0 else seconds(1)`",
        ),
        ("sum(fee) if count(fee) > 0 else None", None),
        ("max(fee) is None", None),
        ("sum(1 for o in group if o.qty > 1) is None", None),
    ),
)
def test_a_test_that_a_sum_never_passes_is_a_warning(
    value: str, message: str | None
) -> None:
    found = check(_header("postgres") + _QUERY + f"    select x = {value}\n")
    assert [(item.code, item.severity, item.message) for item in found] == (
        [] if message is None else [("PIE-S2403", "warning", message)]
    )

"""The `sqlite_file` execution route: its request checks, the defences of
its read-only open of the caller's file, the source check in the attempt's
read transaction, and the attempt's lifecycle (docs/spec/sqlite-project-v1.md,
"Execution"; PL.47). Native cells open test-owned files on Linux x86-64 with
the measured SQLite build, under the SQLite class of the `native` fixture
(lesson 80-2), and need PyArrow; each control cell shows the harm that its
defence prevents, and a result is judged by its types as well as its values.
The request checks run everywhere, Windows CI included, where the two cells
that need POSIX skip themselves."""

from __future__ import annotations

import copy
import importlib.util
import json
import math
import os
import pickle
import platform
import sqlite3
import subprocess
import sys
import threading
import time
from collections.abc import Sequence
from contextlib import closing
from datetime import UTC, date, datetime, timedelta
from decimal import ROUND_HALF_UP, Decimal
from pathlib import Path
from typing import Any
from uuid import UUID

import pytest

import _pietto_execution_api as api
import _pietto_project_package as package_tree
import _pietto_sql_sqlite as files
import _pietto_sql_durations as durations
import _pietto_sql_instants as instants
import _pietto_sql_time as calls

from pietto import execution

SCHEMA = (
    "CREATE TABLE orders (id INTEGER NOT NULL, amount INTEGER NOT NULL,"
    " note TEXT, ok INTEGER NOT NULL, price REAL NOT NULL) STRICT"
)
ROWS = ((1, 5, "a", 1, 1.5), (2, 7, None, 0, 2.5), (3, 9, "b", 1, -1.0))
FILTERED = """query q(low: Int, word: Text | None):
    from orders
    where amount > low and note == word
    select:
        id
        note
        ok
        price
"""
SUM = "query result:\n    from orders\n    select:\n        s = sum(id)\n"
WINDOW_SUM = SUM.replace("sum(id)", "sum(id) window(order by id)")
WINDOWS = """query result:
    from orders
    select:
        id
        r = rank() window(partition by ok order by amount desc)
        n = row_number() window(order by id)
        d = dense_rank() window(order by note)
        c = count(price) window(partition by ok)
        s = sum(id) window(order by id)
"""
FLOAT = "query f(x: Float):\n    from orders\n    where price > x\n    select:\n        id\n"
MAX = 2**63 - 1
# The result columns of FILTERED and GROUPED: name, Arrow type, nullable.
COLUMNS = (
    ("id", "int64", False),
    ("note", "string", True),
    ("ok", "bool", False),
    ("price", "double", False),
)
FIRST = (1, "a", True, 1.5)
# Applied to each native cell: see the `native` fixture.
NATIVE = pytest.mark.usefixtures("native")


def _pyarrow() -> Any:
    return pytest.importorskip("pyarrow", reason="results are Arrow batches")


def _contract(**ranges: tuple[int, int]) -> dict[str, Any]:
    """The helper's contract, with an `int_range` for each named Int field."""
    document = files.contract()
    for field in document["sources"][0]["fields"]:
        if field["name"] in ranges:
            low, high = ranges[field["name"]]
            field["representation"]["domain"].update(min=str(low), max=str(high))
    return document


def _compiled(
    root: Path, body: str = FILTERED, document: dict[str, Any] | None = None
) -> execution.CompiledQuery:
    kind = "query" if body.startswith("query") else "table"
    name = body.split("(")[0].split(":")[0].split()[-1]
    files.write(root, body, _contract() if document is None else document)
    return execution.compile_query(
        root,
        module="main.pietto",
        kind=kind,
        name=name,
        dialect="sqlite",
        emission_contract="contract.json",
    )


@pytest.fixture(scope="module")
def filtered_query(tmp_path_factory: pytest.TempPathFactory) -> execution.CompiledQuery:
    return _compiled(tmp_path_factory.mktemp("filtered") / "p")


def _database(
    path: Path,
    rows: tuple[tuple[object, ...], ...] = ROWS,
    schema: str = SCHEMA,
    *setup: str,
) -> Path:
    with closing(sqlite3.connect(path)) as connection:
        for statement in setup:
            connection.execute(statement)
        connection.execute(schema)
        if rows:
            marks = ", ".join("?" * len(rows[0]))
            connection.executemany(f"INSERT INTO orders VALUES ({marks})", rows)
        connection.commit()
    return path


# The native extension serves the execution entries (a pure checkout has none).
_NATIVE = importlib.util.find_spec("pietto._native") is not None

ARGUMENTS = {"low": 4, "word": "a"}


def _handle(query: Any, path: Any, **arguments: Any) -> Any:
    arguments = {"parameters": ARGUMENTS, **arguments}
    return execution.execute(
        query,
        route="sqlite_file",
        access=execution.SQLiteFileInput(path),
        premise=None,
        **arguments,
    )


def _refusal(query: Any, **arguments: Any) -> tuple[str, str | None]:
    arguments = {"route": "sqlite_file", "premise": None, **arguments}
    with pytest.raises(execution.RequestRejected) as refused:
        execution.execute(query, **arguments)
    assert refused.value.__cause__ is None and refused.value.__context__ is None
    return refused.value.code, refused.value.detail


def _held_elsewhere(handle: Any) -> bool:
    """RD-R-W9-35: where api.execution runs native, the extension's SQLite
    refuses a file that the test's own `sqlite3` connection holds open."""
    if not _NATIVE:
        return False
    failure = _failed(handle).failure
    assert (failure.code, failure.detail) == ("PIE-R2004", "file_open_conflict")
    return True


def _failed(handle: Any) -> Any:
    with pytest.raises(execution.AttemptFailed) as failed:
        with handle as result:
            list(result)
    assert failed.value.__cause__ is None and failed.value.__context__ is None
    return failed.value


def _table(pa: Any, handle: Any) -> Any:
    with handle as result:
        batches = [pa.record_batch(batch) for batch in result]
    return pa.Table.from_batches(batches, schema=pa.schema(handle))


def _judged(
    handle: Any,
    rows: Sequence[tuple[object, ...]],
    columns: tuple[tuple[str, str, bool], ...] = COLUMNS,
    *,
    ordered: bool = True,
) -> None:
    """Deliver the whole result and judge it against rows written before the
    run."""
    table = _table(_pyarrow(), handle)
    files.judge(*files.result_facts(table), columns, rows, ordered=ordered)


@pytest.fixture(scope="module")
def native(
    request: pytest.FixtureRequest,
    filtered_query: execution.CompiledQuery,
    tmp_path_factory: pytest.TempPathFactory,
) -> None:
    """The SQLite class of a native cell (docs/development.md, "SQLite target
    validation"): the cell runs on the measured build on Linux x86-64.
    Elsewhere `qualified` fails it and `report` skips it with a counted
    `PIETTO_NOT_RUN sqlite-native` line, while `hosted-refusal` asserts the
    route's own refusal before any file opens and skips the cell, which has
    nothing else to run. On a measured wheel without PyArrow this is the
    attempt's dependency refusal. PyArrow is an installation premise, not the
    build's: without it `qualified` and `report` skip the cell with the
    counted line `PIETTO_NOT_RUN sqlite-native ARROW`, and Gate 2's
    arrow-ready run of this file qualifies the cells with no skip."""
    declared = files.sqlite_class(
        os.environ, request.config.getoption("--pietto-sqlite-class")
    )
    missing = tmp_path_factory.mktemp("refused") / "absent.db"
    good = {"access": execution.SQLiteFileInput(missing), "parameters": ARGUMENTS}
    if _NATIVE:
        # The extension links its own SQLite: its route's answer is the build's.
        category = None
        try:
            _handle(filtered_query, missing)
        except execution.RequestRejected as error:
            assert (error.code, error.detail) == ("PIE-R2002", "engine_build_mismatch")
            category = "engine_build_mismatch"
    else:
        with closing(sqlite3.connect(":memory:")) as connection:
            category = files.refusal(files.observe(connection))
    if sys.platform != "linux" or platform.machine() != "x86_64":
        category = "SQLITE_PLATFORM"
    if files.decide(category, declared):
        if importlib.util.find_spec("pyarrow") is not None:
            return
        if declared != "hosted-refusal":
            pytest.skip("PIETTO_NOT_RUN sqlite-native ARROW")
        # A hosted wheel can have the measured SQLite build. Both a query
        # reading a table and one reading only literals still require Arrow
        # before the attempt inspects the missing file.
        literal = _literal_relation(tmp_path_factory.mktemp("literal") / "p")
        for query, parameters in ((filtered_query, ARGUMENTS), (literal, None)):
            failure = _failed(_handle(query, missing, parameters=parameters)).failure
            assert (failure.code, failure.detail) == ("PIE-R2001", "dependency_missing")
            assert not missing.exists()
        pytest.skip("the sqlite_file route refuses here: dependency_missing")
    assert _refusal(filtered_query, **good) == ("PIE-R2002", "engine_build_mismatch")
    assert not missing.exists()
    pytest.skip(f"the sqlite_file route refuses here: {category}")


def test_the_input_is_a_frozen_value_that_refuses_pickle_and_copy(
    tmp_path: Path,
) -> None:
    missing = tmp_path / "absent.db"
    value = execution.SQLiteFileInput(missing)
    assert value.path is missing and not missing.exists()
    with pytest.raises(AttributeError):
        value.path = "other"  # type: ignore[misc]
    for attempt in (pickle.dumps, copy.copy, copy.deepcopy):
        with pytest.raises(TypeError, match="cannot be pickled or copied"):
            attempt(value)
    assert value != execution.SQLiteFileInput(missing)


_CIVIL_HEADER = """shape Order:
    d: Date | None
    ts: Timestamp | None
source orders: Order = sqlite.table("orders")
"""
_CIVIL_QUERY = """query result(start: Date, end_at: Timestamp):
    from orders
    where (d >= start and ts <= end_at) or ts is None
    select:
        d
        ts
        cutoff = end_at
        day_value = date_of(ts)
        y = year(d)
        m = month(d)
        n = day(ts)
        h = hour(ts)
        mi = minute(ts)
    order by ts
"""


def _civil(root: Path) -> execution.CompiledQuery:
    fields = (("d", "Date", True), ("ts", "Timestamp", True))
    files.write(
        root,
        _CIVIL_QUERY,
        files.contract(files.source_entry(fields=fields)),
        _CIVIL_HEADER,
    )
    return execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="sqlite",
        emission_contract="contract.json",
    )


def test_sqlite_rejects_zoned_and_out_of_domain_timestamps_before_open(
    tmp_path: Path,
) -> None:
    query = _civil(tmp_path / "civil")
    for invalid in (
        datetime(2024, 3, 1, tzinfo=UTC),
        datetime.max.replace(microsecond=500000),
    ):
        assert _refusal(
            query,
            access=execution.SQLiteFileInput(tmp_path / "missing"),
            parameters={"start": date(2024, 2, 29), "end_at": invalid},
        ) == ("PIE-R1006", "parameter_value_mismatch:1:Timestamp")


@NATIVE
def test_civil_readback_checks_every_row_even_outside_the_filter(
    tmp_path: Path,
) -> None:
    pa = _pyarrow()
    query = _civil(tmp_path / "civil")
    high = datetime.max.replace(microsecond=499999)
    start = date(1000, 1, 1)
    leap = datetime(2024, 2, 29, 23, 59, 59, 999999)
    early = datetime(1969, 12, 31, 23, 59, 59, 999999)
    times = [datetime(1000, 1, 1), early, leap, high]
    path = _database(
        tmp_path / "clock",
        tuple((v.date().isoformat(), v.isoformat(" ", "microseconds")) for v in times)
        + ((None, None),),
        "CREATE TABLE orders(d TEXT, ts TEXT) STRICT",
    )
    params = {"start": start, "end_at": high}
    result = _table(pa, _handle(query, path, parameters=params))
    assert result.schema.types == [
        pa.date32(),
        pa.timestamp("us"),
        pa.timestamp("us"),
        pa.date32(),
        *([pa.int64()] * 5),
    ]
    assert [tuple(r.values()) for r in result.to_pylist()] == [
        (v.date(), v, high, v.date(), v.year, v.month, v.day, v.hour, v.minute)
        for v in times
    ] + [(None, None, high, None, None, None, None, None, None)]
    for wrong in (
        ("9999-12-31", "9999-12-31 23:59:59.500000"),
        ("0999-12-31", "1900-01-01 00:00:00.000000"),
        ("1900-02-29", "1900-01-01 00:00:00.000000"),
        ("1900-01-01", "1900-01-01 00:00:00.000"),
        ("1900-01-01", "1900-01-01 24:00:00.000000"),
        ("1900-01-01", "1900-01-01 00:00:00.000000Z"),
        ("1900-01-01", "1900-01-01 00:00:00.00000\0"),
    ):
        with closing(sqlite3.connect(path)) as connection:
            connection.execute("UPDATE orders SET d = ?, ts = ? WHERE rowid = 1", wrong)
            connection.commit()
        failure = _failed(
            _handle(query, path, parameters={"start": leap.date(), "end_at": high})
        ).failure
        assert (failure.code, failure.detail) == (
            "PIE-R2007",
            "source_value_out_of_range",
        )


def _calendar(query: Any, path: Path, rows: Sequence[tuple[Any, ...]]) -> Any:
    kinds = {"Int": "INTEGER", "Date": "TEXT", "Timestamp": "TEXT"}
    columns = ", ".join(
        f"{name} {kinds[kind]}{'' if nullable else ' NOT NULL'}"
        for name, kind, nullable in calls.FIELDS
    )
    with closing(sqlite3.connect(path)) as connection:
        connection.execute(f"CREATE TABLE rows({columns}) STRICT")
        connection.executemany(
            "INSERT INTO rows VALUES (?, ?, ?, ?, ?, ?, ?)",
            [tuple(map(calls.stored, row)) for row in rows],
        )
        connection.commit()
    return _handle(query, path, parameters=None)


@NATIVE
def test_each_calendar_call_agrees_with_python(tmp_path: Path) -> None:
    pa = _pyarrow()
    query = calls.compiled(tmp_path / "q", "sqlite", *calls.FORMS)
    rows = _table(pa, _calendar(query, tmp_path / "f", calls.ROWS)).to_pylist()
    assert {row["id"]: tuple(row.values()) for row in rows} == {
        row[0]: (row[0], *(calls.expected(form, row) for form in calls.FORMS))
        for row in calls.ROWS
    }


@NATIVE
@pytest.mark.parametrize(("form", "row", "detail"), calls.OUT_OF_RANGE)
def test_a_calendar_result_outside_the_range_fails_by_name(
    tmp_path: Path, form: str, row: str, detail: str
) -> None:
    query = calls.compiled(tmp_path / "q", "sqlite", form)
    path = tmp_path / "f"
    failure = _failed(_calendar(query, path, (calls.FAILING[row],))).failure
    assert (failure.code, failure.detail) == ("PIE-R3003", detail)


@NATIVE
def test_each_duration_form_agrees_with_python(tmp_path: Path) -> None:
    pa = _pyarrow()
    forms = list(durations.FORMS)
    query = calls.compiled(tmp_path / "q", "sqlite", *forms)
    # The first and the last row have times that `hours(-1)` moves out of the range.
    table = _table(pa, _calendar(query, tmp_path / "f", (durations.MIDDLE,)))
    (row,) = table.to_pylist()
    assert row.pop("id") == 1
    assert table.schema.field("v").type == pa.duration("us")
    seconds = forms.index("total_seconds(tn - ts)")
    assert table.schema.field(f"v{seconds}").type == pa.decimal128(18, 6)
    answers = [durations.expected(form, durations.MIDDLE) for form in forms]
    assert [
        value // durations.MICROSECOND if isinstance(value, timedelta) else value
        for value in row.values()
    ] == answers


@NATIVE
@pytest.mark.parametrize(
    ("form", "row", "detail"),
    (
        ("ts + microseconds(n)", "last", "timestamp_out_of_range"),
        ("date_bin(days(7), ts)", "first", "timestamp_out_of_range"),
        ("d + days(n)", "last", "date_out_of_range"),
        ("days(n)", "wide", "duration_overflow"),
        ("(tn - ts) + microseconds(m)", "widest", "duration_overflow"),
        ("(tn - ts) / n", "zero", "duration_division_by_zero"),
    ),
)
def test_a_duration_result_outside_its_range_fails_by_name(
    tmp_path: Path, form: str, row: str, detail: str
) -> None:
    query = calls.compiled(tmp_path / "q", "sqlite", form)
    path = tmp_path / "f"
    failure = _failed(_calendar(query, path, (durations.FAILING[row],))).failure
    assert (failure.code, failure.detail) == ("PIE-R3003", detail)


def _instants(query: Any, path: Path, rows: Sequence[Any], instant: int) -> Any:
    with closing(sqlite3.connect(path)) as connection:
        connection.execute(f"CREATE TABLE rows({instants.columns(instant)}) STRICT")
        connection.executemany("INSERT INTO rows VALUES (?, ?, ?, ?, ?, ?)", rows)
        connection.commit()
    return _handle(query, path, parameters=None)


@NATIVE
@pytest.mark.parametrize("instant", (0, 1))
def test_each_instant_form_agrees_with_python(tmp_path: Path, instant: int) -> None:
    pa = _pyarrow()
    query = instants.compiled(
        tmp_path / "q", "sqlite", *instants.FORMS, instant=instant
    )
    row = instants.ROWS[2]
    kept = [instants.stored(row, instant)]
    table = _table(pa, _instants(query, tmp_path / "f", kept, instant))
    bundled = _instants(api.reloaded(query), tmp_path / "g", kept, instant)
    assert _table(pa, bundled).equals(table)
    kinds = dict(zip(instants.FORMS, table.schema.types[1:], strict=True))
    assert kinds["at + hours(1)"] == pa.timestamp("us", tz="UTC")
    assert kinds['local(at, "UTC")'] == pa.timestamp("us")
    (values,) = table.to_pylist()
    assert list(values.values()) == [
        row[0],
        *(instants.result(form, row) for form in instants.FORMS),
    ]


@NATIVE
@pytest.mark.parametrize("instant", (0, 1))
def test_a_file_that_holds_no_instant_is_refused(tmp_path: Path, instant: int) -> None:
    query = instants.compiled(tmp_path / "q", "sqlite", "at", instant=instant)
    good = list(instants.stored(instants.ROWS[2], instant))
    late = "9999-12-31 23:59:59.500000" if instant == 0 else 253402300799500000
    for at in (late, "2024-01-31" if instant == 0 else -30610224000000001):
        good[1] = at
        path = tmp_path / str(abs(hash(at)))
        failure = _failed(_instants(query, path, [good], instant)).failure
        assert failure.detail == "source_value_out_of_range", at


@NATIVE
def test_an_instant_outside_its_range_fails_by_name(tmp_path: Path) -> None:
    query = instants.compiled(tmp_path / "q", "sqlite", "at + hours(1)")
    rows = [instants.stored(instants.ROWS[1])]
    failure = _failed(_instants(query, tmp_path / "f", rows, 0)).failure
    assert (failure.code, failure.detail) == ("PIE-R3003", "instant_out_of_range")


def test_compile_query_compiles_a_sqlite_query(
    filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    query = filtered_query
    assert (query.dialect, query.release, query.origin) == ("sqlite", "3.53.2", "live")
    assert (query.kind, query.name, query.literal_policy) == ("query", "q", "preserve")
    assert query.slots == ()
    assert query.parameters == (("low", "Int", False), ("word", "Text", True))
    root = files.write(tmp_path / "again", FILTERED, _contract())
    from pietto.compiler import compile_sql

    document = compile_sql(
        root,
        module="main.pietto",
        kind="query",
        name="q",
        dialect="sqlite",
        emission_contract="contract.json",
    )
    assert query.emission == document.document
    # Not the adapter's own refusal: bind-safe is refused by its rule 3.
    with pytest.raises(execution.CompileRejected):
        execution.compile_query(
            root,
            module="main.pietto",
            kind="query",
            name="q",
            dialect="sqlite",
            emission_contract="contract.json",
            literal_policy="bind-safe",
        )


JOINED = """query joined:
    from orders
    let c = customers
    left join c on orders.id == c.id
    select:
        orders.id
        c.name
"""
CUSTOMERS = (
    "CREATE TABLE customers (id INTEGER NOT NULL, name TEXT NOT NULL,"
    " vip INTEGER, rate REAL NOT NULL) STRICT"
)
CUSTOMER_ROWS = ((1, "a", 1, 0.5), (3, "b", None, 1.0))
JOINED_COLUMNS = (("id", "int64", False), ("name", "string", True))
# The same rows with a read of each field that a case below plants a fault in.
JOINED_WIDE = JOINED + "        orders.ok\n        c.vip\n        c.rate\n"


def _joined(
    root: Path,
    body: str = JOINED,
    *,
    header: str = files.JOINED_HEADER,
    amount: tuple[int, int] | None = None,
) -> execution.CompiledQuery:
    document = files.joined_contract()
    if amount is not None:
        domain = document["sources"][0]["fields"][1]["representation"]["domain"]
        domain.update(min=str(amount[0]), max=str(amount[1]))
    files.write(root, body, document, header)
    return execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name=body.split(":")[0].split()[-1],
        dialect="sqlite",
        emission_contract="contract.json",
    )


def _joined_database(
    path: Path,
    orders: tuple[tuple[object, ...], ...] = ROWS,
    customers: tuple[tuple[object, ...], ...] = CUSTOMER_ROWS,
    schema: str = CUSTOMERS,
    *setup: str,
) -> Path:
    _database(path, orders, SCHEMA, *setup)
    with closing(sqlite3.connect(path)) as connection:
        connection.execute(schema)
        if customers:
            marks = ", ".join("?" * len(customers[0]))
            connection.executemany(f"INSERT INTO customers VALUES ({marks})", customers)
        connection.commit()
    return path


@NATIVE
@pytest.mark.parametrize("joined", [False, True])
def test_a_page_by_id_relies_only_on_keys_the_file_checks(
    tmp_path: Path, joined: bool
) -> None:
    page = """query result:
    from orders
    select orders.id, orders.amount
    order by orders.id, orders.amount
    limit 1
"""
    if joined:
        page = """query result:
    from orders
    inner join totals on orders.amount == totals.id
    select orders.id, totals.hi
    order by orders.id, totals.hi
    limit 1

query totals:
    from customers
    group by id
    select id, hi = max(id)
"""
    rows = ((1, 3, "a", 1, 1.5), (1, 1, "b", 0, 2.5))
    duplicate = _joined_database(tmp_path / "duplicate", rows)
    # The complete order settles the tie even for a duplicate in the file.
    full = _joined(tmp_path / "full", page)
    _judged(
        _handle(full, duplicate, parameters=None),
        [(1, 1)],
        (("id", "int64", False), ("hi" if joined else "amount", "int64", joined)),
    )
    # Showing a further field requires agreement on the row of orders.
    shorter = _joined(
        tmp_path / "short",
        page.replace("select orders.id", "select orders.ok, orders.id"),
    )
    failure = _failed(_handle(shorter, duplicate, parameters=None)).failure
    assert (failure.code, failure.detail) == (R2007, "source_key_duplicate")
    assert (failure.relation, failure.key_fields) == (("main", "orders"), ("id",))


@NATIVE
def test_sqlite_file_reads_text_predicates_and_filtered_aggregates(
    tmp_path: Path,
) -> None:
    path = _database(tmp_path / "db")
    words = _compiled(
        tmp_path / "words",
        """query q:
    from orders
    select a = note like "a%", z = ends_with(note, "b"), padded = lpad(note, 2, "中")
    order by id
""",
    )
    _judged(
        _handle(words, path, parameters={}),
        [(True, False, "中a"), (None, None, None), (False, True, "中b")],
        (("a", "bool", True), ("z", "bool", True), ("padded", "string", True)),
    )
    total = _compiled(
        tmp_path / "total",
        """query q:
    from orders
    select:
        n = sum(1 for o in group if o.ok)
        s = sum(o.amount for o in group if o.ok and o.amount >= 0)
        some = any(o.ok for o in group)
        every = all(o.ok for o in group)
        words = string_agg(note, ",", order by id desc)
""",
    )
    columns = (
        ("n", "int64", False),
        ("s", "int64", False),
        ("some", "bool", False),
        ("every", "bool", False),
        ("words", "string", True),
    )
    _judged(_handle(total, path, parameters={}), [(2, 14, True, False, "b,a")], columns)
    _judged(
        _handle(total, _database(tmp_path / "empty", ()), parameters={}),
        [(0, 0, False, True, None)],
        columns,
    )


@NATIVE
def test_a_result_wider_than_a_database_route_batch_is_delivered_whole(
    tmp_path: Path,
) -> None:
    """PIE-R1004 `LIMIT` for 65 fields is the PostgreSQL and MySQL routes'
    only (docs/execution.md, "Errors")."""
    body = "table result:\n    from orders\n    select:\n" + "".join(
        f"        v{i} = id\n" for i in range(65)
    )
    _judged(
        _handle(
            _compiled(tmp_path / "p", body), _database(tmp_path / "o.db"), parameters={}
        ),
        [(row[0],) * 65 for row in ROWS],
        tuple((f"v{i}", "int64", False) for i in range(65)),
        ordered=False,
    )


@NATIVE
def test_window_order_uses_the_output_position_after_a_join(tmp_path: Path) -> None:
    body = (
        JOINED
        + "        pos = row_number() window(order by orders.id desc)\n    order by pos\n"
    )
    query = _joined(tmp_path / "p", body)
    path = _joined_database(tmp_path / "joined.db")
    _judged(
        _handle(query, path, parameters={}),
        [(3, "b", 1), (2, None, 2), (1, "a", 3)],
        (*JOINED_COLUMNS, ("pos", "int64", False)),
    )


@NATIVE
@pytest.mark.parametrize("rows", [ROWS, ()], ids=["rows", "no row"])
def test_subtotals_give_the_groups_of_each_set(
    tmp_path: Path, rows: tuple[tuple[object, ...], ...]
) -> None:
    body = (
        "query result:\n    from orders\n    where id > 1\n    group by rollup(ok)\n"
        "    select ok, all_ok = grouping(ok), n = count(), s = sum(amount)\n"
        "    order by all_ok, ok\n"
    )
    query = _compiled(tmp_path / "p", body)
    path = _database(tmp_path / "orders.db", rows)
    groups = [(False, False, 1, 7), (True, False, 1, 9)] if rows else []
    _judged(
        _handle(query, path, parameters={}),
        [*groups, (None, True, len(groups), 16 if rows else 0)],
        (
            ("ok", "bool", True),
            ("all_ok", "bool", False),
            ("n", "int64", False),
            ("s", "int64", False),
        ),
    )


@NATIVE
def test_a_join_runs_over_each_checked_source(tmp_path: Path) -> None:
    query = _joined(tmp_path / "p")
    path = _joined_database(tmp_path / "joined.db")
    before = path.read_bytes()
    _judged(
        _handle(query, path, parameters={}),
        [(1, "a"), (2, None), (3, "b")],
        JOINED_COLUMNS,
        ordered=False,
    )
    assert path.read_bytes() == before
    # The authorizer reports a read with no column of an input that the
    # statement reads only by its rowid alias, here `c.id`.
    body = JOINED.replace("left join", "inner join").replace("        c.name\n", "")
    rowid = _joined(tmp_path / "r", body)
    keyed = _joined_database(
        tmp_path / "rowid.db",
        schema=CUSTOMERS.replace("id INTEGER NOT NULL", "id INTEGER PRIMARY KEY"),
    )
    _judged(
        _handle(rowid, keyed, parameters={}),
        [(1,), (3,)],
        JOINED_COLUMNS[:1],
        ordered=False,
    )
    # A comparison of a right field is NULL for order 2, which matches no
    # customer, and so is a `not` of one; `NULL AND 0` is 0.
    body = JOINED.replace(
        "        c.name\n",
        "        e = c.id == orders.id\n        nt = not (c.rate > 0.0)\n"
        "        an = c.id == 1 and orders.ok\n",
    )
    _judged(
        _handle(_joined(tmp_path / "e", body), path, parameters={}),
        [(1, True, False, True), (2, None, None, False), (3, True, False, False)],
        (("id", "int64", False), *((name, "bool", True) for name in ("e", "nt", "an"))),
        ordered=False,
    )


@NATIVE
def test_an_asof_join_checks_its_sources_and_the_key_of_its_latest_row(
    tmp_path: Path,
) -> None:
    header = """shape Earlier:
    id: Int
    k: Text
    at: Timestamp | None

shape Joined:
    k: Text
    at: Timestamp
    v: Int
    latest = unique(k, at)

source orders: Earlier = sqlite.table("orders")
source prices: Joined = sqlite.table("prices")
"""
    body = """query q:
    from orders
    asof left join prices on orders.k == prices.k and orders.at >= prices.at
    select:
        orders.id
        prices.v
"""
    document = files.contract(
        files.source_entry(
            "orders",
            (("id", "Int", False), ("k", "Text", False), ("at", "Timestamp", True)),
        ),
        files.source_entry(
            "prices",
            (("k", "Text", False), ("at", "Timestamp", False), ("v", "Int", False)),
        ),
    )
    # An aggregate of the earlier rows reads each of them once, by that key.
    totals = body.split("    select:")[0] + (
        "    group by orders.k\n    select:\n        orders.k\n"
        "        n = count(orders.id)\n        high = max(prices.v)\n"
    )
    # A single row stands between the asof JOIN and the next one.
    chained = body.replace("    asof", "    let next = orders\n    asof").replace(
        "    select:", "    left join next on next.id == prices.v\n    select:"
    )

    def compiled(name: str, text: str) -> execution.CompiledQuery:
        files.write(tmp_path / name, text, document, header)
        return execution.compile_query(
            tmp_path / name,
            module="main.pietto",
            kind="query",
            name="q",
            dialect="sqlite",
            emission_contract="contract.json",
        )

    query, grouped = compiled("p", body), compiled("t", totals)
    chain = compiled("n", chained + "        next.k\n")
    columns = (("id", "int64", False), ("v", "int64", True))
    noon, later = "2024-02-29 12:00:00.000000", "2024-02-29 12:00:00.000001"
    prices = [("a", noon, 1), ("a", later, 3), ("b", noon, 4)]
    orders = [(1, "a", noon), (2, "a", later), (3, "A", later), (4, "b", None)]

    def database(name: str, rows: list[tuple[str, str, int]]) -> Path:
        path = tmp_path / name
        with closing(sqlite3.connect(path)) as connection:
            connection.execute(
                "CREATE TABLE orders (id INTEGER NOT NULL, k TEXT NOT NULL, at TEXT) STRICT"
            )
            connection.execute(
                "CREATE TABLE prices (k TEXT NOT NULL, at TEXT NOT NULL,"
                " v INTEGER NOT NULL) STRICT"
            )
            connection.executemany("INSERT INTO orders VALUES (?, ?, ?)", orders)
            connection.executemany("INSERT INTO prices VALUES (?, ?, ?)", rows)
            connection.commit()
        return path

    _judged(
        _handle(query, database("a.db", prices), parameters={}),
        [(1, 1), (2, 3), (3, None), (4, None)],
        columns,
        ordered=False,
    )
    _judged(
        _handle(chain, database("n.db", prices), parameters={}),
        [(1, 1, "a"), (2, 3, "A"), (3, None, None), (4, None, None)],
        (*columns, ("k", "string", True)),
        ordered=False,
    )
    _judged(
        _handle(grouped, database("t.db", prices), parameters={}),
        [("a", 2, 3), ("A", 1, None), ("b", 1, None)],
        (("k", "string", False), ("n", "int64", False), ("high", "int64", True)),
        ordered=False,
    )
    # A time that spells none, and two rows of one key and time: the one latest row is a
    # rule that the query relies on.
    for name, row, detail in (
        ("b.db", ("c", "2024-02-30 00:00:00.000000", 5), "source_value_out_of_range"),
        ("c.db", ("a", noon, 2), "source_key_duplicate"),
    ):
        planted = database(name, [*prices, row])
        for reader in (query, grouped):
            failure = _failed(_handle(reader, planted, parameters={})).failure
            assert (failure.code, failure.detail) == ("PIE-R2007", detail)


@NATIVE
def test_an_any_reads_its_checked_source_through_exists(tmp_path: Path) -> None:
    body = """query q:
    from orders
    where any(c.id == orders.id and c.vip for c in customers) or not any(c.id == orders.id for c in customers)
    select:
        id
        known = any(c.id == orders.id for c in customers)
"""
    query = _joined(tmp_path / "p", body)
    assert query.emission is not None
    assert b"EXISTS (SELECT 1 FROM `main`.`customers` AS `s1`" in query.emission
    _judged(
        _handle(query, _joined_database(tmp_path / "a.db"), parameters={}),
        [(1, True), (2, False)],
        (("id", "int64", False), ("known", "bool", False)),
        ordered=False,
    )
    # The table that only an EXISTS reads is checked as each source is.
    planted = _joined_database(tmp_path / "b.db", customers=((1, "a", 2, 0.5),))
    failure = _failed(_handle(query, planted, parameters={})).failure
    assert (failure.code, failure.detail) == ("PIE-R2007", "source_value_out_of_range")


@NATIVE
@pytest.mark.parametrize(
    ("table", "change", "detail"),
    [
        ("orders", "virtual", "source_object_mismatch"),
        ("orders", "ok 2", "source_value_out_of_range"),
        ("customers", "virtual", "source_object_mismatch"),
        ("customers", "vip 2", "source_value_out_of_range"),
        ("customers", "rate NULL", "source_null_found"),
        ("customers", "rate", "source_column_type_mismatch"),
        ("customers", "index", "source_object_mismatch"),
    ],
)
def test_each_source_of_a_join_passes_every_defence_on_what_it_reads(
    table: str,
    change: str,
    detail: str,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    _pyarrow()
    query = _joined(tmp_path / "p", JOINED_WIDE)
    path = tmp_path / "joined.db"
    orders, customers, schema, setup = ROWS, CUSTOMER_ROWS, CUSTOMERS, ()
    if (table, change) == ("orders", "ok 2"):
        orders = _row(ok=2)
    elif (table, change) == ("customers", "vip 2"):
        customers = ((1, "a", 2, 0.5),)
    elif change == "rate NULL":
        # The file's column takes a NULL that the contract's field does not.
        schema = CUSTOMERS.replace("rate REAL NOT NULL", "rate REAL")
        customers = ((1, "a", 1, None), (2, "b", 1, 0.5), (3, "c", 1, None))
    elif change == "rate":
        schema = CUSTOMERS.replace("rate REAL", "rate INTEGER")
        customers = ((1, "a", 1, 5),)
    # The faulty column, or the table where the fault is the table's own.
    column = change.split()[0] if change not in ("virtual", "index") else None
    count = {"rate NULL": 2, "ok 2": 1, "vip 2": 1}.get(change)
    named = (("main", table), column, count)
    _joined_database(path, orders, customers, schema, *setup)
    with closing(sqlite3.connect(path)) as connection:
        if change == "virtual":
            connection.executescript(
                f"ALTER TABLE {table} RENAME TO old;"
                f" CREATE VIRTUAL TABLE {table} USING fts5(id, name, ok, price)"
            )
        elif change == "index":
            connection.execute("CREATE INDEX c_lower ON customers(lower(name))")
        connection.commit()
    statements: list[str] = []
    real = sqlite3.connect

    def connect(*arguments: Any, **keywords: Any) -> Any:
        connection = real(*arguments, **keywords)
        connection.set_trace_callback(statements.append)
        return connection

    handle = _handle(query, path, parameters={})
    monkeypatch.setattr(sqlite3, "connect", connect)
    failed = _failed(handle)
    primary = failed.failure
    assert (primary.code, primary.detail) == ("PIE-R2007", detail)
    assert (primary.relation, primary.field, primary.count) == named
    types = ("INTEGER", "REAL") if change == "rate" else (None, None)
    assert (primary.found_type, primary.expected_type) == types
    assert not any(s.startswith("SELECT `s0`") for s in statements), statements
    assert failed.outcome is not None and failed.outcome.rows == 0
    # JOINED reads none of the faulty fields; the table itself stays checked.
    narrow = _handle(_joined(tmp_path / "narrow"), path, parameters={})
    if detail == "source_object_mismatch":
        failure = _failed(narrow).failure
        assert (failure.code, failure.detail) == ("PIE-R2007", detail)
    else:
        names: dict[object, object] = {row[0]: row[1] for row in customers}
        rows = [(row[0], names.get(row[0])) for row in orders]
        _judged(narrow, rows, JOINED_COLUMNS, ordered=False)


MEASURE_MODELS = """
model customers:
    placed = orders on placed.amount == customers.id
    people = count()

model orders:
    total = sum(amount)
    earned = sum(price)
"""
MEASURES = """query measures:
    from customers
    group by vip
    select:
        vip
        people
        placed.total
        placed.earned
    order by vip
"""


@NATIVE
def test_a_merged_measure_plan_checks_the_key_on_which_it_relies(
    tmp_path: Path,
) -> None:
    """Each measure is over the rows of its own relation: a customer counts once however many
    orders it has, and `customer_key` proves that an order counts once."""
    _pyarrow()
    header = files.JOINED_HEADER + MEASURE_MODELS
    query = _joined(tmp_path / "p", MEASURES, header=header)
    columns = (
        ("vip", "bool", True),
        ("people", "int64", False),
        ("total", "int64", False),
        ("earned", "double", False),
    )
    orders = ((1, 1, "a", 1, 1.5), (2, 1, None, 0, 2.5), (3, 4, "b", 1, -1.0))
    customers = (
        (1, "a", 1, 0.5),
        (2, "b", 1, 0.5),
        (3, "c", None, 1.0),
        (4, "d", 0, 1.0),
    )
    path = _joined_database(tmp_path / "good.db", orders, customers)
    rows = [(False, 1, 4, -1.0), (True, 2, 2, 4.0), (None, 1, 0, 0.0)]
    _judged(_handle(query, path, parameters={}), rows, columns)
    twice = (*customers, (1, "e", 0, 0.5))
    path = _joined_database(tmp_path / "twice.db", orders, twice)
    failure = _failed(_handle(query, path, parameters={})).failure
    assert (failure.code, failure.detail) == ("PIE-R2007", "source_key_duplicate")
    assert (failure.relation, failure.key_fields) == (("main", "customers"), ("id",))


@NATIVE
@pytest.mark.parametrize("aggregated", [True, False], ids=["count", "rows"])
def test_a_join_checks_the_key_on_which_its_aggregate_relies(
    aggregated: bool, tmp_path: Path
) -> None:
    """`key = unique(id)` proves that the JOIN repeats no order; `other`, which
    the same file breaks too, proves nothing here."""
    _pyarrow()
    header = files.JOINED_HEADER.replace(
        "    rate: Float", "    rate: Float\n    other = unique(name)"
    )
    assert header != files.JOINED_HEADER
    body = JOINED.split("    select:")[0]
    body += (
        "    select n = count(orders.id)\n" if aggregated else "    select orders.id\n"
    )
    query = _joined(tmp_path / "p", body, header=header)
    columns = (("n" if aggregated else "id", "int64", False),)
    names = ((1, "a", 1, 0.5), (3, "a", None, 1.0))
    path = _joined_database(tmp_path / "names.db", customers=names)
    whole = [(3,)] if aggregated else [(1,), (2,), (3,)]
    _judged(_handle(query, path, parameters={}), whole, columns, ordered=False)
    ids = (*names, (1, "b", 1, 0.5), (1, "c", 1, 0.5), (3, "d", 1, 0.5))
    path = _joined_database(tmp_path / "ids.db", customers=ids)
    if not aggregated:
        rows = [(1,), (1,), (1,), (2,), (3,), (3,)]
        _judged(_handle(query, path, parameters={}), rows, columns, ordered=False)
        return
    failure = _failed(_handle(query, path, parameters={})).failure
    assert (failure.code, failure.detail) == ("PIE-R2007", "source_key_duplicate")
    assert (failure.relation, failure.key_fields) == (("main", "customers"), ("id",))
    assert (failure.count, failure.field) == (2, None)


@NATIVE
def test_a_batch_is_charged_the_nbytes_its_consumer_imports(tmp_path: Path) -> None:
    """On whichever install runs it, `outcome.bytes` is the sum of the
    delivered batches' `nbytes`, and a batch carries a validity bitmap only
    on a column that holds a NULL in it. The numbers are 0.2.3's on ROWS."""
    pa = _pyarrow()
    body = "table result:\n    from orders\n    select:\n"
    query = _compiled(
        tmp_path / "p", body + "".join(f"        {c}\n" for c, *_ in COLUMNS)
    )
    path = _database(tmp_path / "orders.db")
    for limits, nbytes, bitmaps in (
        (
            execution.ExecutionLimits(batch_rows=2),
            [43, 22],
            [[False, True, False, False], [False, False, False, False]],
        ),
        (execution.ExecutionLimits(), [64], [[False, True, False, False]]),
    ):
        handle = _handle(query, path, parameters={}, limits=limits)
        with handle as result:
            batches = [pa.record_batch(batch) for batch in result]
        assert [b.nbytes for b in batches] == nbytes
        assert [
            [c.buffers()[0] is not None for c in b.columns] for b in batches
        ] == bitmaps
        assert handle.outcome.bytes == sum(nbytes)


GROUPED_JOIN = """query totals:
    from orders
    let c = customers
    inner join c on orders.id == c.id
    group by:
        c.name
    select:
        name = c.name
        s = sum(orders.amount)
"""
GROUPED_ONE = """query totals:
    from orders
    group by:
        note
    select:
        note
        s = sum(amount)
"""
SUBTOTALS_ONE = GROUPED_ONE.replace(
    "        note\n    select", "        rollup(note)\n    select"
)
UNION_ONE = """query totals:
    from both
    select note, s

table both:
    union all groups, amounts

query amounts:
    from orders
    select note, s = amount

""" + GROUPED_ONE.replace("totals", "groups")
WALK_ONE = """query totals:
    let walk:
        recursive union distinct:
            anchor orders.id
            step orders.id, orders.amount
    from walk
    select x = 100 / (vertex - 8)
"""


@NATIVE
@pytest.mark.parametrize(
    ("body", "delivered", "code"),
    [
        # Each group is computed as it is read, and Python's driver steps one
        # row past the last it returns: the fourth group's overflow lies past
        # the stop, and the crossing batch ends the attempt.
        (GROUPED_JOIN, [1], "PIE-R3004"),
        # Over one source the whole result is read when the attempt opens, unless the statement
        # adds the rows of several SELECTs, which can be more than the source has.
        (GROUPED_ONE, [], "PIE-R3003"),
        (SUBTOTALS_ONE, [1], "PIE-R3004"),
        (UNION_ONE, [1], "PIE-R3004"),
        (WALK_ONE, [1], "PIE-R3004"),
        # Ordered by the sum, every group is computed before the first row.
        (GROUPED_JOIN + "    order by:\n        s\n", [], "PIE-R3003"),
    ],
)
def test_an_error_past_the_stop_of_a_joined_read_may_not_be_seen(
    body: str, delivered: list[int], code: str, tmp_path: Path
) -> None:
    pa = _pyarrow()
    query = _joined(tmp_path / "p", body, amount=(0, MAX))
    orders = tuple(
        (i, amount, note, 1, 0.5)
        for i, (amount, note) in enumerate(
            (
                *((1, "a"), (2, "a"), (3, "b"), (4, "b")),
                *((5, "c"), (6, "c"), (MAX, "d"), (1, "d")),
            ),
            1,
        )
    )
    customers = tuple(
        (i, note, None, 0.5) for i, (_, _, note, _, _) in enumerate(orders, 1)
    )
    path = _joined_database(tmp_path / "joined.db", orders, customers)
    sizes = []
    limits = execution.ExecutionLimits(batch_rows=1, max_rows=1)
    with pytest.raises(execution.AttemptFailed) as failed:
        with _handle(query, path, parameters={}, limits=limits) as result:
            for batch in result:
                sizes.append(pa.record_batch(batch).num_rows)
    assert (failed.value.failure.code, sizes) == (code, delivered)


@pytest.mark.skipif(
    sys.platform == "win32", reason="Windows cannot remove the working directory"
)
def test_a_relative_path_is_refused_once_the_working_directory_is_gone(
    filtered_query: execution.CompiledQuery,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    gone = tmp_path / "gone"
    gone.mkdir()
    monkeypatch.chdir(gone)
    gone.rmdir()
    relative = {"access": execution.SQLiteFileInput("x.db"), "parameters": ARGUMENTS}
    assert _refusal(filtered_query, **relative) == ("PIE-R1002", "access_not_admitted")


def test_a_float_parameter_is_finite_before_any_file_opens(tmp_path: Path) -> None:
    query = _compiled(tmp_path / "p", FLOAT)
    access = execution.SQLiteFileInput(tmp_path / "absent.db")
    for value in (math.nan, math.inf, -math.inf, 1, True, None):
        refused = _refusal(query, access=access, parameters={"x": value})
        assert refused == ("PIE-R1006", "parameter_value_mismatch:0:Float"), value
    assert not (tmp_path / "absent.db").exists()


COUNTS = """query q(start: Int, length: Int, back: Int, before: Int, most: Int):
    from orders
    select:
        id
        part = substr(note, start, length)
        earlier = lag(id, back) window(order by id)
        low = min(id) window(order by id rows before preceding)
    order by id
    limit most
"""


def test_a_count_outside_its_place_is_refused_before_any_file_opens(
    tmp_path: Path,
) -> None:
    query = _compiled(tmp_path / "p", COUNTS)
    access = execution.SQLiteFileInput(tmp_path / "absent.db")
    held = {"start": 1, "length": 0, "back": 0, "before": 0, "most": 0}
    for ordinal, (name, least) in enumerate(held.items()):
        for value in (least - 1, -(2**63), 2**63, True, None):
            refused = _refusal(query, access=access, parameters={**held, name: value})
            assert refused == (
                "PIE-R1006",
                f"parameter_value_mismatch:{ordinal}:Int",
            ), name
    assert not (tmp_path / "absent.db").exists()


@NATIVE
def test_a_bound_count_reads_as_its_literal(tmp_path: Path) -> None:
    query = _compiled(tmp_path / "p", COUNTS)
    path = _database(tmp_path / "db", ROWS)
    columns = (
        ("id", "int64", False),
        ("part", "string", True),
        ("earlier", "int64", True),
        ("low", "int64", True),
    )
    top = 2**63 - 1
    for values, expected in (
        ((1, 1, 1, 1, 9), [(1, "a", None, 1), (2, None, 1, 1), (3, "b", 2, 2)]),
        ((1, top, 0, 0, 2), [(1, "a", 1, 1), (2, None, 2, 2)]),
        (
            (top, 1, top, top, top),
            [(1, "", None, 1), (2, None, None, 1), (3, "", None, 1)],
        ),
        ((1, 1, 1, 1, 0), []),
    ):
        names = ("start", "length", "back", "before", "most")
        _judged(
            _handle(query, path, parameters=dict(zip(names, values, strict=True))),
            expected,
            columns,
        )


def test_a_bundle_gives_the_query(filtered_query: execution.CompiledQuery) -> None:
    """Q17: the bundle of a SQLite query holds its inputs, and its load is the
    same query without the emission, with the same bundle."""
    bundle = execution.export_bundle(filtered_query)
    document = json.loads(bundle.payload)
    assert (document["format"], document["dialect"]) == (
        "pietto.compiled-execution.v3",
        "sqlite",
    )
    loaded = api.reloaded(filtered_query)
    facts = ("module", "kind", "name", "dialect", "release", "literal_policy")
    facts += ("slots", "parameters")
    assert [getattr(loaded, name) for name in facts] == [
        getattr(filtered_query, name) for name in facts
    ]
    assert (loaded.origin, loaded.emission) == ("bundle", None)
    assert execution.export_bundle(loaded) == bundle
    access = execution.SQLiteFileInput("absent.db")
    for query in (filtered_query, loaded):
        assert _refusal(query, access=access, parameters={"low": 1}) == (
            "PIE-R1006",
            "parameter_names_mismatch",
        )


@NATIVE
def test_a_loaded_query_returns_the_rows_and_keeps_the_checks(
    filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    path = _joined_database(tmp_path / "joined.db")
    _judged(_handle(api.reloaded(filtered_query), path), [FIRST])
    # The declared range of a source is no part of the SQL.
    body = JOINED + "        orders.amount\n"
    ranged = api.reloaded(_joined(tmp_path / "ranged", body, amount=(0, 6)))
    failure = _failed(_handle(ranged, path, parameters={})).failure
    assert (failure.code, failure.detail) == (
        "PIE-R2007",
        "source_value_out_of_range",
    )
    joined = api.reloaded(_joined(tmp_path / "p"))
    _judged(
        _handle(joined, path, parameters={}),
        [(1, "a"), (2, None), (3, "b")],
        JOINED_COLUMNS,
        ordered=False,
    )


@NATIVE
def test_a_filtered_query_returns_its_rows_and_leaves_the_file_unchanged(
    filtered_query: execution.CompiledQuery,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    pa = _pyarrow()
    path = _database(tmp_path / "orders.db")
    before = path.read_bytes()
    handle = _handle(filtered_query, path)
    expected = pa.schema(
        [
            pa.field("id", pa.int64(), nullable=False),
            pa.field("note", pa.string()),
            pa.field("ok", pa.bool_(), nullable=False),
            pa.field("price", pa.float64(), nullable=False),
        ]
    )
    assert pa.schema(handle) == expected and handle.outcome.end == "NOT_STARTED"
    _judged(handle, [FIRST])
    outcome = handle.outcome
    assert (outcome.end, outcome.transaction, outcome.cleanup, outcome.rows) == (
        "COMPLETE",
        "COMMIT_ACK",
        "CLOSED",
        1,
    )
    assert outcome.primary is None and outcome.cleanup_failures == ()
    _judged(_handle(filtered_query, path, parameters={"low": 0, "word": None}), [])
    # A relative path names the file of the working directory at execute().
    monkeypatch.chdir(tmp_path)
    relative = _handle(filtered_query, "orders.db")
    monkeypatch.chdir(tmp_path.parent)
    _judged(relative, [FIRST])
    assert path.read_bytes() == before
    assert sorted(p.name for p in tmp_path.iterdir()) == ["orders.db"]


@NATIVE
def test_a_package_root_query_returns_its_schema_2_twins_rows(
    filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    """PC2.02: a schema-4 package root's query runs on the route and returns
    the rows of its schema-2 twin (the same module and contract)."""
    root = files.write(tmp_path / "root", FILTERED, _contract())
    source = (root / "main.pietto").read_bytes()
    package_tree._write_package_tree(
        root,
        package_tree._TreePackage(".", "demo", assets=(("main.pietto", source),)),
    )
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="q",
        dialect="sqlite",
        emission_contract="contract.json",
    )
    path = _database(tmp_path / "orders.db")
    for compiled in (filtered_query, query):
        _judged(_handle(compiled, path), [FIRST])


@NATIVE
def test_a_symbolic_link_resolves_before_a_parent_step(
    filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    """`sub/link/../orders.db` names the file that the operating system and
    sqlite3.connect open, beside the link's target, not `sub/orders.db`."""
    _pyarrow()
    (tmp_path / "elsewhere" / "deep").mkdir(parents=True)
    (tmp_path / "sub").mkdir()
    (tmp_path / "sub" / "link").symlink_to(tmp_path / "elsewhere" / "deep")
    _database(tmp_path / "elsewhere" / "orders.db")
    _database(tmp_path / "sub" / "orders.db", _row(id=2))
    named = tmp_path / "sub" / "link" / ".." / "orders.db"
    _judged(_handle(filtered_query, named), [FIRST])


@NATIVE
@pytest.mark.parametrize("suffix", ["/", "/.", "/../other.db"])
def test_a_path_the_system_does_not_read_as_a_file_is_refused(
    filtered_query: execution.CompiledQuery, tmp_path: Path, suffix: str
) -> None:
    """The operating system reports ENOTDIR for each form, which
    `Path.resolve()` would drop or, before 3.13, step over."""
    _pyarrow()
    _database(tmp_path / "orders.db")
    _database(tmp_path / "other.db")
    failed = _failed(_handle(filtered_query, f"{tmp_path / 'orders.db'}{suffix}"))
    assert (failed.failure.code, failed.failure.detail) == (
        "PIE-R2004",
        "file_type_mismatch",
    )


@NATIVE
def test_a_path_that_names_no_database_is_answered_with_what_to_give(
    filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    _pyarrow()
    (tmp_path / "text.db").write_text("no database\n" * 100, encoding="utf-8")
    for name, detail in (
        ("typo.db", "file_type_mismatch"),
        (".", "file_type_mismatch"),
        ("text.db", "engine_call_failed:26"),
    ):
        failed = _failed(_handle(filtered_query, tmp_path / name))
        assert (failed.failure.code, failed.failure.detail) == ("PIE-R2004", detail)
        text = str(failed)
        assert "give the path of the database file" in text
        assert "SCRAM" not in text and str(tmp_path) not in text
    _judged(_handle(filtered_query, _database(tmp_path / "orders.db")), [FIRST])


@NATIVE
@pytest.mark.parametrize("size", [0, 1, 2])
def test_a_file_that_sqlite_takes_for_empty_keeps_its_wal_file(
    filtered_query: execution.CompiledQuery, tmp_path: Path, size: int
) -> None:
    """Beside a database of no byte, or of one, SQLite deletes the -wal file, which can hold every
    row. Beside a longer one it reads the rows from there."""
    _pyarrow()
    setup = ("PRAGMA journal_mode = WAL", "PRAGMA wal_autocheckpoint = 0")
    path = tmp_path / "orders.db"
    with closing(sqlite3.connect(path)) as writer:
        for statement in (*setup, SCHEMA):
            writer.execute(statement)
        writer.executemany("INSERT INTO orders VALUES (?, ?, ?, ?, ?)", ROWS)
        writer.commit()
        wal = Path(f"{path}-wal").read_bytes()
    path.write_bytes(b"S" * size)
    beside = Path(f"{path}-wal")
    beside.write_bytes(wal)
    handle = _handle(filtered_query, path)
    if size > 1:
        _judged(handle, [FIRST])
    else:
        failure = _failed(handle).failure
        assert (failure.code, failure.detail) == (R2004, "file_type_mismatch")
    assert beside.read_bytes() == wal


@NATIVE
def test_a_lock_held_to_the_deadline_ends_at_the_deadline(
    filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    """The attempt waits for the lock up to its deadline, so the lock's error is the deadline's."""
    _pyarrow()
    path = _database(tmp_path / "orders.db")
    limits = execution.ExecutionLimits(seconds=0.5)
    handle = _handle(filtered_query, path, limits=limits)
    with closing(sqlite3.connect(path, isolation_level=None)) as writer:
        writer.execute("BEGIN EXCLUSIVE")
        if _held_elsewhere(handle):
            return
        failed = _failed(handle)
    assert (failed.failure.code, failed.failure.detail) == (
        "PIE-R3001",
        "engine_call_failed:5",
    )
    outcome = handle.outcome
    assert (outcome.end, outcome.transaction, outcome.cleanup) == (
        "DEADLINE",
        "ROLLBACK_ACK",
        "CLOSED",
    )


def _index_fault(path: Path) -> None:
    _database(path)
    with closing(sqlite3.connect(path)) as connection:
        connection.execute("CREATE INDEX orders_amount ON orders(amount)")
        connection.execute("PRAGMA writable_schema = ON")
        connection.execute(
            "UPDATE sqlite_schema SET sql = 'CREATE INDEX orders_amount ON orders(id)'"
            " WHERE name = 'orders_amount'"
        )
        connection.commit()


def _planted(schema: str, rows: tuple[tuple[object, ...], ...]) -> Any:
    """A file whose rows were written under `schema` and whose table is then
    declared as SCHEMA, as a tampered file can be: SQLite does not check the
    stored rows against the new declaration."""

    def setup(path: Path) -> None:
        _database(path, rows, schema)
        with closing(sqlite3.connect(path)) as connection:
            connection.execute("PRAGMA writable_schema = ON")
            connection.execute(
                "UPDATE sqlite_schema SET sql = ? WHERE name = 'orders'", (SCHEMA,)
            )
            connection.commit()

    return setup


def _then(*statements: str, rows: tuple[tuple[object, ...], ...] = ROWS) -> Any:
    """A file of `rows` under SCHEMA, then `statements`."""

    def setup(path: Path) -> None:
        _database(path, rows)
        with closing(sqlite3.connect(path)) as connection:
            for statement in statements:
                connection.execute(statement)
            connection.commit()

    return setup


def _swap(column: str, declared: str) -> str:
    return SCHEMA.replace(column, declared, 1)


def _row(**change: object) -> tuple[tuple[object, ...], ...]:
    names = ("id", "amount", "note", "ok", "price")
    first = dict(zip(names, ROWS[0], strict=True)) | change
    return (tuple(first.values()), *ROWS[1:])


R2004, R2007, R3004 = "PIE-R2004", "PIE-R2007", "PIE-R3004"
INTEGRITY = (R2007, "source_integrity_failed")
# SCHEMA without STRICT, so `amount` stores text; SCHEMA with `amount` nullable.
TYPED = SCHEMA.removesuffix(" STRICT")
NULLABLE = _swap("amount INTEGER NOT NULL", "amount INTEGER")


@NATIVE
@pytest.mark.parametrize("companion", ["-wal", "-journal", "-shm", "-shm link"])
def test_a_companion_file_that_sqlite_would_block_on_or_rewrite_is_refused(
    filtered_query: execution.CompiledQuery, tmp_path: Path, companion: str
) -> None:
    """SQLite opens the -wal, -journal and -shm files itself: a FIFO would
    block it beyond the deadline, and it truncates an -shm file in place,
    through any other link to it. A timer frees a FIFO that SQLite opened,
    so that a regression fails instead of hanging."""
    _pyarrow()
    path = _database(tmp_path / "orders.db", ROWS, SCHEMA, "PRAGMA journal_mode = WAL")
    beside = Path(str(path) + companion.removesuffix(" link"))
    other = tmp_path / "other"
    if companion.endswith(" link"):
        other.write_bytes(b"x" * 80_000)
        os.link(other, beside)
    else:
        os.mkfifo(beside)
    timer = threading.Timer(
        5, lambda: os.close(os.open(beside, os.O_RDWR | os.O_NONBLOCK))
    )
    timer.start()
    try:
        failed = _failed(_handle(filtered_query, path))
    finally:
        timer.cancel()
    assert (failed.failure.code, failed.failure.detail) == (R2004, "file_type_mismatch")
    assert not other.exists() or other.read_bytes() == b"x" * 80_000


# A fault planted in the file, the read that shows its harm without the route,
# and that read's rows.
PLANTED = {
    # The index holds `amount` under the name of `id`: a row that the table
    # does not hold, which `quick_check` misses.
    "index fault": (
        _index_fault,
        "SELECT id, amount FROM orders WHERE id = 5",
        [(5, 5)],
    ),
    "planted STRICT type error": (
        _planted(TYPED, _row(amount="x")),
        "SELECT typeof(amount) FROM orders WHERE id = 1",
        [("text",)],
    ),
    "planted NOT NULL error": (
        _planted(NULLABLE, _row(amount=None)),
        "SELECT amount FROM orders WHERE id = 1",
        [(None,)],
    ),
}


@NATIVE
@pytest.mark.parametrize("case", PLANTED, ids=list(PLANTED))
def test_a_planted_fault_misleads_a_read_that_the_route_refuses(
    case: str, filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    _pyarrow()
    setup, read, rows = PLANTED[case]
    path = tmp_path / "orders.db"
    setup(path)
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as raw:
        assert raw.execute(read).fetchall() == rows
        quick = raw.execute("PRAGMA quick_check(orders)").fetchall()
    assert (quick == [("ok",)]) is (case == "index fault")
    failure = _failed(_handle(filtered_query, path)).failure
    assert (failure.code, failure.detail) == INTEGRITY


@NATIVE
def test_a_violated_check_constraint_is_no_premise(
    filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    """Row 1 breaks a CHECK planted in the file. A writable connection's
    integrity check reports it; the read-only one checks no CHECK, so the
    route reads the row, whose values hold the contract's domains."""
    _pyarrow()
    path = _database(tmp_path / "orders.db")
    with closing(sqlite3.connect(path)) as connection:
        connection.execute("PRAGMA writable_schema = ON")
        connection.execute(
            "UPDATE sqlite_schema SET sql = ? WHERE name = 'orders'",
            (SCHEMA.replace(") STRICT", ", CHECK (amount > 6)) STRICT"),),
        )
        connection.commit()
    with closing(sqlite3.connect(path)) as writable:
        assert writable.execute("PRAGMA integrity_check(orders)").fetchall() == [
            ("CHECK constraint failed in orders",)
        ]
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as read_only:
        assert read_only.execute("PRAGMA integrity_check(orders)").fetchall() == [
            ("ok",)
        ]
    _judged(_handle(filtered_query, path), [FIRST])


@NATIVE
def test_a_check_constraint_is_no_premise_beside_a_view(tmp_path: Path) -> None:
    """The rows of a view stand in a copy of the file in memory, where the integrity check of the
    other table would run its CHECKs: one that a row breaks, and one that calls a function of the
    program which wrote the file. What else it finds still ends the attempt."""
    query = _joined(tmp_path / "p")
    for at, (declared, sound) in enumerate(
        (
            ("price REAL NOT NULL, CHECK (amount > 6)", True),
            ("price REAL NOT NULL, CHECK (is_known(amount))", True),
            ("price TEXT NOT NULL", False),
        )
    ):
        path = _joined_database(tmp_path / f"{at}.db")
        with closing(sqlite3.connect(path)) as connection:
            connection.execute("ALTER TABLE customers RENAME TO kept")
            connection.execute("CREATE VIEW customers AS SELECT * FROM kept")
            connection.execute("PRAGMA writable_schema = ON")
            connection.execute(
                "UPDATE sqlite_schema SET sql = ? WHERE name = 'orders'",
                (_swap("price REAL NOT NULL", declared),),
            )
            connection.commit()
        handle = _handle(query, path, parameters={})
        if sound:
            rows = [(1, "a"), (2, None), (3, "b")]
            _judged(handle, rows, JOINED_COLUMNS, ordered=False)
        else:
            failure = _failed(handle).failure
            assert (failure.code, failure.detail) == INTEGRITY
            assert failure.relation == ("main", "orders")


# Files whose source is sound beside schema the route never reads.
SOUND = {
    # Project SQL compares with COLLATE BINARY: "A" is not "a".
    "NOCASE column": lambda p: _database(
        p,
        (*ROWS, (4, 8, "A", 0, 0.5)),
        _swap("note TEXT", "note TEXT COLLATE NOCASE"),
    ),
    "unique and NOCASE indexes": _then(
        "CREATE UNIQUE INDEX orders_id ON orders(id)",
        "CREATE INDEX orders_note ON orders(note COLLATE NOCASE, amount DESC)",
    ),
    "trigger": _then(
        "CREATE TABLE seen (id INTEGER)",
        "CREATE TRIGGER orders_seen AFTER INSERT ON orders"
        " BEGIN INSERT INTO seen VALUES (new.id); END",
    ),
    "broken view elsewhere": _then(
        "CREATE TABLE gone (a INTEGER)",
        "CREATE VIEW broken AS SELECT a FROM gone",
        "DROP TABLE gone",
    ),
    # Only the source's own indexes and columns are refused.
    "expressions elsewhere": _then(
        "CREATE TABLE other (a TEXT, b TEXT GENERATED ALWAYS AS (upper(a)))",
        "CREATE INDEX other_lower ON other(lower(a)) WHERE a > 'a'",
    ),
}


@NATIVE
@pytest.mark.parametrize("case", SOUND, ids=list(SOUND))
def test_a_sound_source_runs_beside_schema_the_route_never_reads(
    case: str, filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    _pyarrow()
    path = tmp_path / "orders.db"
    SOUND[case](path)
    _judged(_handle(filtered_query, path), [FIRST])


@NATIVE
def test_immutable_would_read_old_rows_where_the_route_reads_the_last_commit(
    filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    """Defence 1 never opens with `immutable=1`: on a WAL file whose last
    commit is still in the -wal file, such a reader keeps the old rows."""
    _pyarrow()
    path = _database(tmp_path / "orders.db", ROWS, SCHEMA, "PRAGMA journal_mode = WAL")
    writer = sqlite3.connect(path)
    try:
        writer.execute("PRAGMA wal_autocheckpoint = 0")
        writer.execute("INSERT INTO orders VALUES (4, 8, 'a', 0, 0.5)")
        writer.commit()
        stale = path.as_uri() + "?mode=ro&immutable=1"
        with closing(sqlite3.connect(stale, uri=True)) as old:
            assert old.execute("SELECT count(*) FROM orders").fetchone() == (3,)
        rows = [FIRST, (4, "a", False, 0.5)]
        if _held_elsewhere(_handle(filtered_query, path)):
            return
        _judged(_handle(filtered_query, path), rows, ordered=False)
    finally:
        writer.close()


@NATIVE
def test_windows_run_on_the_route(tmp_path: Path) -> None:
    """The ranking functions pass the authorizer, and each window's result
    column is checked as its document describes it."""
    query = _compiled(tmp_path / "p", WINDOWS, _contract(id=(0, MAX)))
    path = _database(tmp_path / "orders.db")
    columns = (
        ("id", "int64", False),
        *((name, "int64", False) for name in ("r", "n", "d", "c", "s")),
    )
    rows = [(1, 2, 1, 1, 2, 1), (2, 1, 2, 3, 1, 3), (3, 1, 3, 2, 2, 6)]
    _judged(_handle(query, path, parameters=None), rows, columns, ordered=False)


@NATIVE
@pytest.mark.parametrize("body", [SUM, WINDOW_SUM], ids=["grouped", "window"])
def test_a_sum_overflow_is_named_by_its_code_and_message(
    tmp_path: Path, body: str
) -> None:
    _pyarrow()
    query = _compiled(tmp_path / "p", body, _contract(id=(0, MAX)))
    path = _database(tmp_path / "orders.db", _row(id=MAX))
    failed = _failed(_handle(query, path, parameters=None))
    failure = failed.failure
    assert (failure.code, failure.detail, failure.phase, failure.cause) == (
        "PIE-R3003",
        "int_overflow",
        "query",
        "OperationalError",
    )
    assert "integer overflow" not in str(failed)
    assert failed.outcome is not None
    assert failed.outcome.transaction == "ROLLBACK_ACK"


@NATIVE
@pytest.mark.parametrize(
    ("value", "row", "word"),
    [
        ("sum(price)", {"price": sys.float_info.max}, "float_overflow"),
        ("avg(price)", {"price": sys.float_info.max}, "float_overflow"),
        (
            "sum(price) window(order by id)",
            {"price": sys.float_info.max},
            "float_overflow",
        ),
        ("price * 2.0 - price", {"price": sys.float_info.max}, "float_overflow"),
        ("price * price", {"price": 1e-300}, "float_underflow"),
        ("1.0 / price", {"price": 0.0}, "float_division_by_zero"),
        # The other operand is NULL, beside which SQLite skips a subquery.
        (
            "nullif(price, price) + (1.0 / price"
            " if any(o.id == orders.id for o in orders) else 1.0)",
            {"price": 0.0},
            "float_division_by_zero",
        ),
        ("sum(amount)", {"amount": MAX}, "int_overflow"),
        ("sum(amount) window(order by id)", {"amount": MAX}, "int_overflow"),
        ("amount + 1 - amount", {"amount": MAX}, "int_overflow"),
        ("abs(amount)", {"amount": -MAX - 1}, "int_overflow"),
        ("(-9223372036854775807 - 1) / amount", {"amount": -1}, "int_overflow"),
        ("id / amount", {"amount": 0}, "int_division_by_zero"),
        ("id % amount", {"amount": 0}, "int_division_by_zero"),
    ],
)
def test_a_failed_value_is_named_by_its_cause(
    tmp_path: Path, value: str, row: dict[str, Any], word: str
) -> None:
    """SQLite returns infinity, zero, NULL or a REAL here, and PostgreSQL fails."""
    _pyarrow()
    body = f"query result:\n    from orders\n    select v = {value}\n"
    query = _compiled(tmp_path / "p", body)
    second = (9, row.get("amount", 1), None, 1, row.get("price", 0.5))
    path = _database(tmp_path / "orders.db", _row(**row) + (second,))
    failed = _failed(_handle(query, path, parameters=None))
    failure = failed.failure
    assert (failure.code, failure.detail, failure.phase, failure.cause) == (
        "PIE-R3003",
        word,
        "query",
        "OperationalError",
    )
    assert "JSON path" not in str(failed)
    assert "integer overflow" not in str(failed)
    assert failed.outcome is not None
    assert failed.outcome.transaction == "ROLLBACK_ACK"


@NATIVE
def test_checked_float_results_reach_the_reader(tmp_path: Path) -> None:
    """The checks run no path that a finite, NULL or unread value would fail."""
    path = _database(tmp_path / "orders.db", ROWS + ((4, 1, None, 0, 0.0),))
    query = _compiled(
        tmp_path / "rows",
        """query result(p: Float):
    from orders
    where price + p > -9.0
    select:
        id
        m = (price - 0.5) * p
        d = 1.0 / price if price != 0.0 else 1.0 / p
        s = sum(price) window(order by id)
        a = avg(price) window()
        b = price != 0.0 and 1.0 / price > 0.5
        c = price == 0.0 or 1.0 / price > 0.5
        r = 0.1 <= price <= 3.0 / price
    order by id
""",
    )
    _judged(
        _handle(query, path, parameters={"p": 0.1}),
        [
            (
                *(i, (x - 0.5) * 0.1, 1.0 / x if x else 1.0 / 0.1, s, 0.75),
                *(i == 1, c, i == 1),
            )
            for i, x, s, c in (
                (1, 1.5, 1.5, True),
                (2, 2.5, 4.0, False),
                (3, -1.0, 3.0, False),
                (4, 0.0, 3.0, True),
            )
        ],
        (
            ("id", "int64", False),
            ("m", "double", False),
            *((name, "double", name != "s") for name in "dsa"),
            *((name, "bool", True) for name in "bcr"),
        ),
    )
    query = _compiled(
        tmp_path / "groups",
        """query result:
    from orders
    where id < 3 or note is not None
    group by ok
    select:
        ok
        s = sum(price)
        a = avg(price * 2.0)
    having s > 0.1
    order by s desc
""",
    )
    _judged(
        _handle(query, path, parameters=None),
        [(False, 2.5, 5.0), (True, 0.5, 0.5)],
        (("ok", "bool", False), ("s", "double", False), ("a", "double", True)),
    )


@NATIVE
def test_computed_order_keys_read_parameters_and_compare_text_by_bytes(
    tmp_path: Path,
) -> None:
    path = _database(
        tmp_path / "keys.db",
        ROWS + ((4, 7, "A", 1, 0.0), (5, 9, "a", 1, -0.0), (6, 6, None, 1, 1.0)),
        SCHEMA.replace("note TEXT", "note TEXT COLLATE NOCASE"),
    )
    for name, select, key, column in (
        ("hidden", "id", "coalesce(note, word)", ()),
        (
            "named",
            "id, shown = coalesce(note, word)",
            "shown",
            ("shown", "string", False),
        ),
    ):
        query = _compiled(
            tmp_path / name,
            f"query result(word: Text):\n    from orders\n    select {select}\n"
            f"    order by {key} desc, price * 2.0, id\n",
        )
        # NOCASE would tie "a" with "A".
        rows = [(3, "b"), (5, "a"), (1, "a"), (6, "Z"), (2, "Z"), (4, "A")]
        _judged(
            _handle(query, path, parameters={"word": "Z"}),
            [row if column else row[:1] for row in rows],
            (("id", "int64", False), *((column,) if column else ())),
        )


@NATIVE
def test_distinct_and_lists_on_a_nocase_column(tmp_path: Path) -> None:
    path = _database(
        tmp_path / "labels.db",
        ROWS + ((4, 7, "A", 1, 0.0), (5, 9, "a", 1, -0.0), (6, 6, None, 1, 1.0)),
        SCHEMA.replace("note TEXT", "note TEXT COLLATE NOCASE"),
    )
    query = _compiled(
        tmp_path / "distinct",
        """query result(low: Int, high: Int):
    from orders
    where low <= amount <= high
    select distinct note
    order by note
""",
    )
    _judged(
        _handle(query, path, parameters={"low": 5, "high": 9}),
        [("A",), ("a",), ("b",), (None,)],
        (("note", "string", True),),
    )
    query = _compiled(
        tmp_path / "options",
        """query result(word: Text | None):
    from orders
    where id in (1, 2, 4)
    select id, same = note in (word, None), different = note not in (word, "d")
    order by id
""",
    )
    _judged(
        _handle(query, path, parameters={"word": "a"}),
        [(1, True, False), (2, None, None), (4, None, True)],
        (("id", "int64", False), ("same", "bool", True), ("different", "bool", True)),
    )


@NATIVE
@pytest.mark.parametrize(
    ("way", "rows"),
    [
        ("", ["a", "b", None]),
        (" desc nulls first", [None, "b", "a"]),
        ("\n    limit 3", ["a", "b", None]),
    ],
)
def test_a_distinct_in_order_keeps_the_row_with_none(
    tmp_path: Path, way: str, rows: list[str | None]
) -> None:
    """The file has an index and figures by which SQLite 3.53.1 jumps from value to value."""
    notes = (None, "a", "b")
    path = _database(
        tmp_path / "notes.db",
        tuple((n, n, notes[n % 3], 1, 0.0) for n in range(36)),
    )
    with closing(sqlite3.connect(path)) as connection:
        connection.execute("CREATE INDEX notes ON orders (note)")
        connection.execute("ANALYZE")
    body = f"query result:\n    from orders\n    select distinct note\n    order by note{way}\n"
    _judged(
        _handle(_compiled(tmp_path / "distinct", body), path, parameters={}),
        [(row,) for row in rows],
        (("note", "string", True),),
    )


@NATIVE
def test_a_set_operation_reaches_the_reader(tmp_path: Path) -> None:
    path = _database(
        tmp_path / "sets.db",
        ((1, 5, "a", 1, 0.0), (2, 5, "A", 1, -0.0), (3, 7, None, 0, 1.5)),
        SCHEMA.replace("note TEXT", "note TEXT COLLATE NOCASE"),
    )
    query = _compiled(
        tmp_path / "project",
        """query result(low: Int):
    from rest
    where amount >= low
    select note, amount, price
    order by amount, note

table rest:
    except all twice, once

table twice:
    union all orders_of, orders_of, unknown

query orders_of:
    from orders
    select note, amount, price

query unknown:
    from orders
    where id == 3
    select note = None, amount = id, price

query once:
    from orders
    where note == "a" or note is None
    select note, amount, price
""",
    )
    _judged(
        _handle(query, path, parameters={"low": 4}),
        [("A", 5, 0.0), ("A", 5, 0.0), ("a", 5, 0.0), (None, 7, 1.5)],
        (
            ("note", "string", True),
            ("amount", "int64", False),
            ("price", "double", False),
        ),
    )


@NATIVE
def test_nulls_and_text_calls_keep_their_storage_and_binary_collation(
    tmp_path: Path,
) -> None:
    path = _database(
        tmp_path / "words.db",
        ROWS + ((4, 7, "A", 1, 0.0), (5, 9, " é😀 ", 1, 1.0)),
        SCHEMA.replace("note TEXT", "note TEXT COLLATE NOCASE"),
    )
    query = _compiled(
        tmp_path / "expressions",
        """query result(word: Text):
    from orders
    select:
        choice = coalesce(nullif(note, word), "?") if ok else None
        display = concat("[", trim(note), "]")
        equal = same_value(note, "a")
        letters = len(note)
        fragment = substr(note, 2, 1)
        rewritten = replace(note, "a", "*")
        found = contains(note, word)
        prefix = starts_with(note, "a")
        lo = lower(note)
        hi = upper(note)
    order by id
""",
    )
    _judged(
        _handle(query, path, parameters={"word": "a"}),
        [
            ("?", "[a]", True, 1, "", "*", True, True, "a", "A"),
            (None, None, False, None, None, None, None, None, None, None),
            ("b", "[b]", False, 1, "", "b", False, False, "b", "B"),
            ("A", "[A]", False, 1, "", "A", False, False, "a", "A"),
            (" é😀 ", "[é😀]", False, 5, "e", " é😀 ", False, False, " é😀 ", " É😀 "),
        ],
        (
            ("choice", "string", True),
            ("display", "string", True),
            ("equal", "bool", False),
            ("letters", "int64", True),
            ("fragment", "string", True),
            ("rewritten", "string", True),
            ("found", "bool", True),
            ("prefix", "bool", True),
            ("lo", "string", True),
            ("hi", "string", True),
        ),
    )


@pytest.fixture(scope="module")
def uuid_query(tmp_path_factory: pytest.TempPathFactory) -> execution.CompiledQuery:
    root = files.write(
        tmp_path_factory.mktemp("uuid") / "p",
        files.UUID_QUERY,
        files.contract(files.source_entry(fields=files.UUID_FIELDS)),
        files.UUID_HEADER,
    )
    return execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="sqlite",
        emission_contract="contract.json",
    )


def test_uuid_bindings_require_a_uuid_before_open(
    tmp_path: Path, uuid_query: execution.CompiledQuery
) -> None:
    value = UUID(int=1)
    for wrong in (value.bytes, str(value), value.int):
        assert _refusal(
            uuid_query,
            access=execution.SQLiteFileInput(tmp_path / "missing"),
            parameters={"p": wrong},
        ) == ("PIE-R1006", "parameter_value_mismatch:0:UUID")


@NATIVE
def test_uuid_blobs_keep_network_order_and_check_unselected_rows(
    tmp_path: Path, uuid_query: execution.CompiledQuery
) -> None:
    pa = _pyarrow()
    a = UUID("00112233-4455-6677-8899-aabbccddeeff")
    b = UUID(bytes=a.bytes_le)
    schema = "CREATE TABLE orders(id INTEGER NOT NULL, u BLOB) STRICT"
    path = _database(tmp_path / "ids", ((1, a.bytes), (2, b.bytes), (3, None)), schema)
    table = _table(pa, _handle(uuid_query, path, parameters={"p": a}))
    assert table.schema.types == [pa.uuid(), pa.uuid(), *([pa.bool_()] * 4)]
    assert [tuple(row.values()) for row in table.to_pylist()] == [
        (a, a, True, False, False, False),
        (b, a, False, True, False, False),
        (None, a, None, None, True, False),
    ]
    empty = _table(pa, _handle(uuid_query, path, parameters={"p": None}))
    assert empty.schema == table.schema
    assert [tuple(row.values()) for row in empty.to_pylist()] == [
        (u, None, None, None, u is None, True) for u in (a, b, None)
    ]
    text = _database(
        tmp_path / "text", ((1, str(a)),), schema.replace("u BLOB", "u TEXT")
    )
    failure = _failed(_handle(uuid_query, text, parameters={"p": a})).failure
    assert (failure.detail, failure.field) == ("source_column_type_mismatch", "u")
    assert (failure.found_type, failure.expected_type) == ("TEXT", "BLOB")
    for length in (15, 17):
        with closing(sqlite3.connect(path)) as connection:
            connection.execute("DELETE FROM orders WHERE id = 0")
            connection.execute("INSERT INTO orders VALUES (0, ?)", (bytes(length),))
            connection.commit()
        failure = _failed(_handle(uuid_query, path, parameters={"p": a})).failure
        assert (failure.code, failure.detail) == (
            "PIE-R2007",
            "source_value_out_of_range",
        )


@NATIVE
def test_uuids_are_keys_and_take_a_written_text(tmp_path: Path) -> None:
    """One is also the key that `first` needs, which the route checks before the query."""
    header = files.UUID_HEADER.replace("| None\n", "\n    key = unique(u)\n")
    key = "00112233-4455-6677-8899-aabbccddeeff"
    body = f"""query result:
    from orders
    where u != "{UUID(int=0)}"
    group by id
    select id, n = count_distinct(u), least = first(id, order by u), some = count(u)
    order by id
"""
    grouped = f"""query result:
    from orders
    group by u
    select u, n = count(), same = u == "{key.upper()}"
    having u >= "{key}"
    order by u desc
"""
    a, b, c = (UUID(text) for text in (key, "ff" + key[2:], str(UUID(int=0))))
    schema = "CREATE TABLE orders(id INTEGER NOT NULL, u BLOB NOT NULL UNIQUE) STRICT"
    path = _database(
        tmp_path / "keys", ((1, a.bytes), (1, b.bytes), (2, c.bytes)), schema
    )
    field = (("id", "Int", False), ("u", "UUID", False))
    contract = files.contract(files.source_entry(fields=field))
    found = {}
    for name, text in (("first", body), ("grouped", grouped)):
        query = execution.compile_query(
            files.write(tmp_path / name, text, contract, header),
            module="main.pietto",
            kind="query",
            name="result",
            dialect="sqlite",
            emission_contract="contract.json",
        )
        table = _table(_pyarrow(), _handle(query, path, parameters={}))
        found[name] = [tuple(row.values()) for row in table.to_pylist()]
    assert found == {
        "first": [(1, 2, 1, 2)],
        "grouped": [(b, 1, False), (a, 1, True)],
    }


# Each type of a field, the column of an ordinary table that keeps it and that of a STRICT one.
PLAIN = {
    "id": ("Int", "INT PRIMARY KEY", "INTEGER NOT NULL"),
    "n": ("Int?", "NUMERIC", "INTEGER"),
    "ok": ("Bool?", "BOOLEAN", "INTEGER"),
    "code": ("Text?", "VARCHAR(10) COLLATE NOCASE", "TEXT"),
    "price": ("Float?", "DOUBLE", "REAL"),
    "day": ("Date?", "DATE", "TEXT"),
    "at": ("Timestamp?", "DATETIME", "TEXT"),
    "since": ("Instant?", "TIMESTAMP", "TEXT"),
    "tick": ("Instant?", "BIGINT", "INTEGER"),
    "raw": ("Bytes?", "", "BLOB"),
    "u": ("UUID?", "BLOB", "BLOB"),
    "cents": ("Decimal(9, 2)?", "BIGINT", "INTEGER"),
    "total": ("Decimal(9, 2)?", "NVARCHAR(20)", "TEXT"),
    "share": ("Decimal(9, 2)?", "FLOAT", "REAL"),
}
PLAIN_ROWS = (
    (1, 5, 1, "a", 7, "2024-01-01", "2024-01-01 10:00:00.000000")
    + ("2024-01-01 10:00:00.000000", 1704103200000000)
    + (b"\x01", bytes(16), 1010, "10.10", 10.1),
    (2, "7", 0, "A", "2.5", "2023-12-31", "2023-12-31 23:59:59.999999")
    + ("2024-01-01 10:00:00.000001", "1704103200000000")
    + (b"", bytes(range(16)), "-5", "-0.05", "-0.05"),
    (3, -(2**63), None, "10", -0.0, "2024-02-29", "2024-01-01 00:00:00.000000")
    + ("1000-01-01 00:00:00.000000", -1)
    + (None, None, 0, "0.00", 0),
    (4, None, 1, *[None] * 11),
)


def _plain(root: Path, body: str) -> execution.CompiledQuery:
    stored = {"cents": "integer", "total": "text", "share": "real"}
    instants = {"since": "text", "tick": "integer"}
    entry = files.source_entry(fields=(("id", "Int", False),))
    for ordinal, (name, (kind, _, _)) in enumerate(PLAIN.items()):
        if name in stored:
            told = files.decimal_representation(stored[name], 9, 2, True)
        elif name in instants:
            told = {
                "storage": {"kind": f"sqlite_instant_{instants[name]}_us"},
                "nullable": True,
                "domain": {"kind": "instant"},
            }
        else:
            told = files.REPRESENTATIONS[kind.rstrip("?")] | {
                "nullable": kind[-1:] == "?"
            }
        field = {"ordinal": ordinal, "name": name, "column": name}
        entry["fields"][ordinal:] = [field | {"representation": copy.deepcopy(told)}]
    header = "shape Order:\n" + "".join(
        f"    {name}: {kind.replace('?', ' | None')}\n"
        for name, (kind, _, _) in PLAIN.items()
    )
    header += "    order_key = unique(id)\n"
    header += '\nsource orders: Order = sqlite.table("orders")\n'
    files.write(root, body, files.contract(entry), header)
    return execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="sqlite",
        emission_contract="contract.json",
    )


def _plain_database(
    path: Path, rows: Sequence[tuple[object, ...]] = PLAIN_ROWS, *, strict: bool = False
) -> Path:
    columns = ", ".join(f"{n} {kinds[1 + strict]}" for n, kinds in PLAIN.items())
    schema = f"CREATE TABLE orders ({columns}){' STRICT' if strict else ''}"
    return _database(path, tuple(rows), schema)


PLAIN_QUERIES = {
    "fields": "".join(f"        {name}\n" for name in PLAIN)
    + "    order by day, at desc, id\n",
    "tests": "        id\n        more = n > 6\n        early = day < at\n"
    "        passed = tick < since\n        gone = since - tick\n"
    '        old = day <= "2023-12-31" or at in ("2024-01-01 00:00:00", "2024-01-01 10:00:00")\n'
    '        same = code == "a"\n        below = code < "A1"\n        cheap = share < total\n'
    "        due = cents * 2\n        fee = price * 2\n    order by id\n",
    "ranks": "        id\n        last = lag(day) window(order by at, id)\n"
    "        place = rank() window(partition by ok order by code)\n    order by id\n",
}


@NATIVE
def test_an_ordinary_table_gives_the_rows_of_its_strict_twin(tmp_path: Path) -> None:
    plain = _plain_database(tmp_path / "plain.db")
    twin = _plain_database(tmp_path / "strict.db", strict=True)
    queries = {
        name: _plain(
            tmp_path / name, f"query result:\n    from orders\n    select:\n{b}"
        )
        for name, b in PLAIN_QUERIES.items()
    }
    groups = """query result:
    from orders
    where n < 6 or ok
    group by code
    select:
        code
        rows = count()
        n = sum(n)
        first = min(day)
        late = max(at)
        total = sum(total)
        parts = count_distinct(ok)
    order by code
"""
    queries["groups"] = _plain(tmp_path / "groups", groups)
    seen = {}
    for name, query in queries.items():
        seen[name] = _values(_handle(query, plain, parameters={}))
        assert seen[name] == _values(_handle(query, twin, parameters={})), name
    # "a" and "A" are two values, whatever the column's collation, and "10" is no number.
    assert [row[0] for row in seen["groups"]] == ["10", "a", None]
    assert [row[3] for row in seen["tests"]] == [False, True, False, None]
    assert [row[6:8] for row in seen["tests"]] == [
        (True, False),
        (False, True),
        (False, True),
        (None, None),
    ]
    assert seen["fields"][1][:7] == (
        1,
        5,
        True,
        "a",
        7.0,
        date(2024, 1, 1),
        datetime(2024, 1, 1, 10),
    )


@NATIVE
@pytest.mark.parametrize(
    ("column", "value", "found"),
    [
        ("n", "abc", ("text", "integer")),
        ("n", 7.5, ("real", "integer")),
        ("n", "1e400", ("real", "integer")),
        ("n", 2**63 * 1.0, ("real", "integer")),
        ("n", b"5", ("blob", "integer")),
        ("ok", "true", ("text", "integer")),
        ("ok", 2, None),
        ("code", b"a", ("blob", "text")),
        ("price", "abc", ("text", "real")),
        ("price", "1e400", None),
        ("day", 20240101, ("integer", "text")),
        ("day", "2023-02-29", None),
        ("at", "2024-01-01 10:00:00", None),
        ("at", 1704103200, ("integer", "text")),
        ("since", 1704103200000000, ("integer", "text")),
        ("since", "2024-01-01 10:00:00+00:00", None),
        ("tick", "2024-01-01 10:00:00.000000", ("text", "integer")),
        ("tick", 253402300800000000, None),
        ("raw", "a", ("text", "blob")),
        ("u", 5, ("integer", "blob")),
        ("u", bytes(15), None),
        ("cents", "1.5", ("real", "integer")),
        ("total", b"1.50", ("blob", "text")),
        ("total", 1.5, None),
        ("share", "x", ("text", "real")),
        ("share", 1.005, None),
    ],
)
def test_a_value_that_an_ordinary_table_keeps_and_the_field_does_not_is_refused(
    tmp_path: Path, column: str, value: object, found: tuple[str, str] | None
) -> None:
    """Two rows hold it, which the query would leave out. One that reads another field runs."""
    at = [*PLAIN].index(column)
    bad = tuple(
        (key, *(value if place == at else None for place in range(1, len(PLAIN))))
        for key in (8, 9)
    )
    path = _plain_database(tmp_path / "plain.db", (*PLAIN_ROWS, *bad))
    body = "query result:\n    from orders\n    where id == 1\n    select {}\n"
    failed = _failed(
        _handle(_plain(tmp_path / "p", body.format(column)), path, parameters={})
    )
    failure = failed.failure
    assert (failure.code, failure.detail) == (R2007, "source_value_out_of_range")
    assert (failure.relation, failure.field) == (("main", "orders"), column)
    assert failure.count == 2
    assert (failure.found_type, failure.expected_type) == (found or (None, None))
    told = "in a table that is not STRICT" if found else "YYYY-MM-DD HH:MM:SS.ffffff"
    assert told in str(failed) and "count=2" in str(failed)
    alone = _plain(tmp_path / "alone", body.format("id"))
    assert _values(_handle(alone, path, parameters={})) == [(1,)]


@NATIVE
def test_a_key_of_an_ordinary_table_proves_no_value(tmp_path: Path) -> None:
    query = _plain(tmp_path / "p", "query result:\n    from orders\n    select id\n")
    missing = tuple((None, *row[1:]) for row in PLAIN_ROWS[:2])
    path = _plain_database(tmp_path / "plain.db", (*missing, *PLAIN_ROWS[2:]))
    failure = _failed(_handle(query, path, parameters={})).failure
    assert (failure.code, failure.detail) == (R2007, "source_null_found")
    assert (failure.field, failure.count) == ("id", 2)


@NATIVE
@pytest.mark.parametrize(
    ("column", "declared", "stated"),
    [
        ("total", "DECIMAL(9, 2)", "TEXT"),
        ("cents", "NUMERIC", "INTEGER"),
        ("share", "NUMERIC", "REAL"),
        ("price", "INT", "REAL"),
        ("price", "NUM", "REAL"),
        ("price", "FLOATING POINT", "REAL"),
        ("code", "STRING", "TEXT"),
        ("code", "", "TEXT"),
        ("n", "VARCHAR(10)", "INTEGER"),
        ("raw", "TEXT", "BLOB"),
    ],
)
def test_a_column_of_another_affinity_is_refused_with_its_type(
    tmp_path: Path, column: str, declared: str, stated: str
) -> None:
    query = _plain(
        tmp_path / "p", f"query result:\n    from orders\n    select {column}\n"
    )
    columns = ", ".join(
        f"{name} {declared if name == column else kinds[1]}"
        for name, kinds in PLAIN.items()
    )
    path = _database(tmp_path / "o.db", (), f"CREATE TABLE orders ({columns})")
    failure = _failed(_handle(query, path, parameters={})).failure
    assert (failure.detail, failure.field) == ("source_column_type_mismatch", column)
    assert (failure.found_type, failure.expected_type) == (declared, stated)


def _view_database(path: Path, view: str, *setup: str) -> Path:
    """The ordinary table of `PLAIN_ROWS` as `stored`, then `setup`, then the view `orders`."""
    _plain_database(path)
    with closing(sqlite3.connect(path)) as connection:
        connection.execute("ALTER TABLE orders RENAME TO stored")
        for statement in (*setup, f"CREATE VIEW orders AS {view}"):
            connection.execute(statement)
        connection.commit()
    return path


def _reading(root: Path, *columns: str, rest: str = "") -> execution.CompiledQuery:
    listed = "".join(f"        {column}\n" for column in columns)
    return _plain(root, f"query result:\n    from orders\n{rest}    select:\n{listed}")


# The same rows, whose columns have the table's types, no type, and those of two arms.
SAME_VIEWS = {
    "plain": "SELECT * FROM stored",
    "computed": "SELECT id, "
    + ", ".join(f"iif(id, {name}, 0) AS {name}" for name in [*PLAIN][1:])
    + " FROM stored",
    "arms": "SELECT * FROM stored WHERE id < 2 UNION ALL SELECT id, "
    + ", ".join(f"coalesce({name}, NULL)" for name in [*PLAIN][1:])
    + " FROM stored WHERE id >= 2",
    "below": "SELECT * FROM (SELECT * FROM middle ORDER BY id DESC)",
}


@NATIVE
@pytest.mark.parametrize("form", sorted(SAME_VIEWS))
def test_a_view_gives_the_rows_of_its_table(tmp_path: Path, form: str) -> None:
    middle = "CREATE VIEW middle AS WITH s AS (SELECT * FROM Stored) SELECT * FROM s"
    path = _view_database(
        tmp_path / "v.db", SAME_VIEWS[form], "PRAGMA journal_mode=WAL", middle
    )
    table = _plain_database(tmp_path / "t.db")
    before = path.read_bytes()
    for name, body in PLAIN_QUERIES.items():
        query = _plain(
            tmp_path / name, f"query result:\n    from orders\n    select:\n{body}"
        )
        rows = _values(_handle(query, path, parameters={}))
        assert rows == _values(_handle(query, table, parameters={})), name
    assert path.read_bytes() == before


@NATIVE
def test_a_view_of_ordinary_sql_runs(tmp_path: Path) -> None:
    """A JOIN, groups, windows, a recursive WITH, tests and calls, beside a table of the file."""
    lines = """CREATE TABLE lines (
        id INTEGER PRIMARY KEY, order_id INT REFERENCES stored, qty INT, cents INT)"""
    view = """WITH RECURSIVE days(d, n) AS (
            SELECT '2024-01-01', 1 UNION ALL
            SELECT date(d, '+1 day'), n + 1 FROM days WHERE n < 3),
        big AS (SELECT order_id, sum(qty * l.cents) AS total, count(*) FILTER (WHERE qty > 1) AS n
            FROM lines l GROUP BY order_id HAVING sum(qty) > 0)
        SELECT s.id, big.total AS cents, big.n,
            CASE WHEN s.code IN ('a', 'b') THEN upper(s.code) ELSE substr(s.code || '-', 1, 1) END
                AS code,
            strftime('%Y-%m-%d', s.at) AS day, (SELECT max(d) FROM days) || ' 00:00:00.000000' AS at,
            rank() OVER (ORDER BY big.total DESC) <= 1 AS ok, round(avg(l.qty), 1) AS price
        FROM stored s JOIN big ON big.order_id = s.id LEFT JOIN lines l ON l.order_id = s.id
        WHERE EXISTS (SELECT 1 FROM lines x WHERE x.order_id = s.id)
        GROUP BY s.id ORDER BY s.id LIMIT 10"""
    rows = "INSERT INTO lines VALUES (1, 1, 2, 150), (2, 1, 1, 5), (3, 2, 3, 1000)"
    path = _view_database(tmp_path / "v.db", view, lines, rows)
    query = _reading(
        tmp_path / "p", "id", "cents", "n", "code", "day", "at", "ok", "price"
    )
    late = datetime(2024, 1, 3)
    assert sorted(_values(_handle(query, path, parameters={}))) == [
        (1, Decimal("3.05"), 1, "A", date(2024, 1, 1), late, False, 1.5),
        (2, Decimal("30.00"), 1, "A", date(2023, 12, 31), late, True, 3.0),
    ]


FOREIGN = "is not SQLite's own"
OWN_VALUE = "does not follow from the rows"
CLOCK = "the computer's clock or time zone"
VIEW_TABLE = "a table function or one of SQLite's own tables"
VIEW_REFUSALS = {
    "select": ("SELECT id, random() AS n FROM stored", "random", OWN_VALUE),
    "unread": ("SELECT id, n, random() AS x FROM stored", "random", OWN_VALUE),
    "order by": ("SELECT id, n FROM stored ORDER BY random()", "random", OWN_VALUE),
    "filter": (
        "SELECT 1 AS id, count(*) FILTER (WHERE randomblob(1) > x'10') AS n FROM stored",
        "randomblob",
        OWN_VALUE,
    ),
    "window": (
        "SELECT id, sum(n) OVER (ORDER BY changes()) AS n FROM stored",
        "changes",
        OWN_VALUE,
    ),
    "limit": ("SELECT id, n FROM stored LIMIT abs(random()) % 2", "random", OWN_VALUE),
    "with": (
        "WITH r AS (SELECT id, last_insert_rowid() AS n FROM stored) SELECT * FROM r",
        "last_insert_rowid",
        OWN_VALUE,
    ),
    "two below": ("SELECT id, n FROM middle", "total_changes", OWN_VALUE),
    "version": (
        "SELECT id, length(sqlite_version()) AS n FROM stored",
        "sqlite_version",
        OWN_VALUE,
    ),
    "current": (
        "SELECT id, n FROM stored WHERE at < CURRENT_TIMESTAMP",
        "current_timestamp",
        OWN_VALUE,
    ),
    "now": ("SELECT id, n FROM stored WHERE at < datetime('NOW')", "datetime", CLOCK),
    "quoted now": (
        'SELECT id, unixepoch(/* the time */ "now") AS n FROM stored',
        "unixepoch",
        CLOCK,
    ),
    "no time": ("SELECT id, n FROM stored WHERE at < date( )", "date", CLOCK),
    "no value": (
        "SELECT id, \"strftime\"('%s') + 0 AS n FROM stored",
        "strftime",
        CLOCK,
    ),
    "zone": (
        "SELECT id, julianday(at, 'localtime') > 0 AS n FROM stored",
        "julianday",
        CLOCK,
    ),
    "subsec": ("SELECT id, unixepoch('subsec') AS n FROM stored", "unixepoch", CLOCK),
    "subsecond": (
        "SELECT id, strftime('%s', 'SubSecond', '+1 day') + 0 AS n FROM stored",
        "strftime",
        CLOCK,
    ),
    "subsec beside a date": (
        "SELECT id, unixepoch('subsec') AS n FROM stored WHERE date(at) IS NOT NULL",
        "unixepoch",
        CLOCK,
    ),
    "time after a byte order mark": (
        "SELECT id, \ufeffunixepoch() AS n FROM stored",
        "unixepoch",
        CLOCK,
    ),
    "counted clock beside a WITH": (
        "WITH clock AS (SELECT 1) SELECT 1 AS id, count(*) AS n FROM main.clock",
        "time",
        CLOCK,
    ),
    "subsec apart": (
        "SELECT id, length(timediff(at, 'subsec')) AS n FROM stored",
        "timediff",
        CLOCK,
    ),
    "subsec within": (
        "SELECT id, length(date(coalesce(NULL, 'subsec'))) AS n FROM stored",
        "date",
        CLOCK,
    ),
    "clock below": ("SELECT id, n FROM clock", "time", CLOCK),
    "counted clock": ("SELECT 1 AS id, count(*) AS n FROM clock", "time", CLOCK),
    "own": ("SELECT id, twice(n) AS n FROM stored", "twice", FOREIGN),
    "module": ("SELECT id, rtreedepth(raw) AS n FROM stored", "rtreedepth", FOREIGN),
    "extension": (
        "SELECT id, load_extension('x') AS n FROM stored",
        "load_extension",
        FOREIGN,
    ),
    "table function": (
        "SELECT value AS id, 1 AS n FROM json_each('[1]')",
        "json_each",
        VIEW_TABLE,
    ),
    "counted function": (
        "SELECT 1 AS id, count(*) AS n FROM json_tree('[1]')",
        "json_tree",
        VIEW_TABLE,
    ),
    "schema": (
        "SELECT rootpage AS id, 1 AS n FROM sqlite_schema",
        "sqlite_master",
        VIEW_TABLE,
    ),
    "schema rows": (
        "SELECT 1 AS id, 1 AS n FROM Sqlite_Schema",
        "sqlite_schema",
        VIEW_TABLE,
    ),
    "pragma": (
        "SELECT cid AS id, 1 AS n FROM pragma_table_info('stored')",
        "pragma_table_info",
        VIEW_TABLE,
    ),
    "pages": ("SELECT 1 AS id, count(*) AS n FROM dbstat", "dbstat", VIEW_TABLE),
    "broken": (
        "SELECT id, gone AS n FROM stored",
        None,
        "SQLite cannot compile the view",
    ),
    "of the shell": (
        "SELECT value AS id, 1 AS n FROM generate_series(1, 3)",
        None,
        "SQLite cannot compile the view",
    ),
}


@NATIVE
@pytest.mark.parametrize("form", sorted(VIEW_REFUSALS))
def test_a_view_that_does_not_follow_from_its_rows_is_refused(
    tmp_path: Path, form: str
) -> None:
    view, function, told = VIEW_REFUSALS[form]
    path = _view_database(
        tmp_path / "v.db",
        view,
        "CREATE VIEW lower AS SELECT id, n + total_changes() AS n FROM stored",
        "CREATE VIEW middle AS SELECT * FROM lower",
        "CREATE VIEW clock AS SELECT id, n FROM stored WHERE time('now') > ''",
    )
    failed = _failed(_handle(_reading(tmp_path / "p", "id", "n"), path, parameters={}))
    failure = failed.failure
    call = told in (FOREIGN, OWN_VALUE, CLOCK)
    word = "view_call_not_admitted" if call else "view_expression_not_admitted"
    assert (failure.code, failure.detail) == (R2007, word)
    assert (failure.relation, failure.function) == (("main", "orders"), function)
    assert told in str(failed)
    if form == "broken":
        assert "no such column" not in str(failed) and "gone" not in str(failed)
    if form == "of the shell":
        assert "generate_series" in str(failed)
    assert (f'function="{function}"' in str(failed)) == (function is not None)
    assert failed.outcome is not None and failed.outcome.rows == 0


@NATIVE
@pytest.mark.parametrize(
    ("setup", "detail"),
    [
        ("CREATE INDEX i ON stored(lower(code))", "source_object_mismatch"),
        ("CREATE INDEX i ON stored(n) WHERE ok", "source_object_mismatch"),
        (
            "ALTER TABLE stored ADD COLUMN g AS (length(zeroblob(9)))",
            "source_columns_mismatch",
        ),
        ("CREATE VIRTUAL TABLE words USING fts5(id, n)", "source_object_mismatch"),
    ],
)
def test_each_table_below_a_view_passes_the_checks_of_a_source(
    tmp_path: Path, setup: str, detail: str
) -> None:
    table = "words" if "words" in setup else "stored"
    middle = f"CREATE VIEW middle AS SELECT id, n FROM {table}"
    view = "SELECT id, count(*) AS n FROM middle GROUP BY id"
    path = _view_database(tmp_path / "v.db", view, setup, middle)
    failed = _failed(_handle(_reading(tmp_path / "p", "id", "n"), path, parameters={}))
    failure = failed.failure
    assert (failure.code, failure.detail) == (R2007, detail)
    assert (failure.relation, failure.field) == (("main", "orders"), None)
    assert f'the view reads the table "{table}": sqlite_file reads a table' in str(
        failed
    )


@NATIVE
def test_the_checks_and_a_statement_read_one_set_of_rows_of_a_view(
    tmp_path: Path,
) -> None:
    """SQLite chooses the rows of such a view for each reader and the columns that it names, here by
    an index in another order: a check before the statement found the good rows 1 and 2, and the
    statement read 3 and 4, or an `any` the rows 2 and 4."""
    body = "query result:\n    from orders\n    select:\n        id\n        t = {}\n"
    low = _plain(tmp_path / "low", body.format("n < -7"))
    there = "any(b.id == orders.id and b.cents > 0 for b in orders)"
    paired = _plain(tmp_path / "paired", body.format(there))
    path = _view_database(
        tmp_path / "v.db",
        "SELECT id, n, cents FROM lots LIMIT 2",
        "CREATE TABLE lots (id INTEGER PRIMARY KEY, ok INT, n INT, cents INT)",
        "INSERT INTO lots VALUES (1, 1, 9, 30), (2, 1, 8, 10), (3, 1, -7.5, 40), (4, 1, -8.5, 20)",
        "CREATE INDEX by_n ON lots(ok, n)",
        "CREATE INDEX by_cents ON lots(ok, cents)",
    )
    if sqlite3.sqlite_version == files.QUALIFIED_SQLITE_BUILD.release:
        assert low.emission is not None and paired.emission is not None
        plain = json.loads(low.emission)["sql"], json.loads(paired.emission)["sql"]
        checked = "SELECT id FROM main.orders WHERE typeof(n) <> 'integer'"
        with closing(sqlite3.connect(path)) as connection:
            assert connection.execute(checked).fetchall() == []
            assert sorted(connection.execute(plain[0])) == [(3, 1), (4, 1)]
            assert (4, 0) in connection.execute(plain[1]).fetchall()
    failure = _failed(_handle(low, path, parameters={})).failure
    assert (failure.detail, failure.count) == ("source_value_out_of_range", 2)
    rows = _values(_handle(paired, path, parameters={}))
    assert len(rows) == 2 and all(t for _, t in rows)


def _views(
    root: Path, body: str, sources: dict[str, dict[str, str]]
) -> execution.CompiledQuery:
    """A query over named SQLite tables or views with the given fields."""
    header, entries = "", []
    for name, fields in sources.items():
        listed = "".join(f"    {field}: {kind}\n" for field, kind in fields.items())
        header += f'shape S_{name}:\n{listed}\nsource {name}: S_{name} = sqlite.table("{name}")\n\n'
        read = tuple(
            (field, kind.split(" ")[0], " " in kind) for field, kind in fields.items()
        )
        entries.append(files.source_entry(name, read))
    files.write(root, f"query result:\n{body}", files.contract(*entries), header)
    return execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="sqlite",
        emission_contract="contract.json",
    )


_SEEDS = "CREATE TABLE seeds(id INTEGER) STRICT;"
_EDGES = "CREATE TABLE edges(src INTEGER, dst INTEGER) STRICT;"
_VERTEX = ("vertex", "int64", True)


def _walk(
    root: Path, seed: str = "seeds", mode: str = "distinct"
) -> execution.CompiledQuery:
    extra = "" if mode == "distinct" else ", depth"
    if mode.endswith("as distances"):
        extra = ", distance"
    return _views(
        root,
        f"""    let walk:
        recursive union {mode}:
            anchor {seed}.id
            step edges.src, edges.dst
    from walk
    select vertex{extra}
""",
        {
            seed: {"id": "Int | None"},
            "edges": {"src": "Int | None", "dst": "Int | None"},
        },
    )


@pytest.fixture(scope="module")
def table_closure(tmp_path_factory: pytest.TempPathFactory) -> execution.CompiledQuery:
    return _walk(tmp_path_factory.mktemp("walk") / "p")


@NATIVE
@pytest.mark.parametrize("empty", (False, True), ids=("cycle", "empty"))
def test_table_walk_runs_from_a_file(
    tmp_path: Path, table_closure: execution.CompiledQuery, empty: bool
) -> None:
    """ALL preserves duplicate paths. DISTINCT visits each vertex once, including NULL."""
    path = tmp_path / "graph.db"
    with closing(sqlite3.connect(path)) as db:
        db.executescript(_SEEDS + _EDGES)
        if not empty:
            db.executescript(
                "INSERT INTO seeds VALUES (1), (1);"
                "INSERT INTO edges VALUES (1,2), (2,1), (2,NULL), (NULL,3);"
            )
    before = path.read_bytes()
    if not empty:
        paths = _walk(tmp_path / "paths", mode="all limit 2")
        _judged(
            _handle(paths, path, parameters={}),
            [(1, 0), (2, 1), (1, 2), (None, 2)] * 2,
            (_VERTEX, ("depth", "int64", False)),
            ordered=False,
        )
        distances = _walk(tmp_path / "distances", mode="distinct as distances")
        _judged(
            _handle(api.reloaded(distances), path, parameters={}),
            [(1, 0), (2, 1), (None, 2)],
            (_VERTEX, ("distance", "int64", True)),
            ordered=False,
        )
    _judged(
        _handle(table_closure, path, parameters={}),
        [] if empty else [(1,), (2,), (None,)],
        (_VERTEX,),
        ordered=False,
    )
    assert path.read_bytes() == before


# How a file can declare a key. Only the first two are the rowid of their table.
WALK_KEYS = {
    "Int": (
        ("INTEGER PRIMARY KEY", ""),
        ("INTEGER PRIMARY KEY", " STRICT"),
        ("INTEGER PRIMARY KEY", " WITHOUT ROWID"),
        ("INT PRIMARY KEY", ""),
        ("INTEGER NOT NULL", ""),
    ),
    "Text": (
        ("TEXT PRIMARY KEY", ""),
        ("TEXT PRIMARY KEY", " WITHOUT ROWID"),
        ("TEXT NOT NULL", " STRICT"),
    ),
}
WALKS = {
    "distinct": "",
    "distinct as distances": ", distance",
    "all limit 2": ", depth",
    "all limit 2 as distances": ", distance",
    "all limit 2 as paths": ", depth, path_0, path_1, path_2",
}


def _walked(mode: str, seeds: list[Any], edges: list[Any]) -> list[tuple[Any, ...]]:
    """The rows of a walk, from every path of at most two edges, or of as many as there are."""
    most = 2 if "limit" in mode else len(edges)
    paths: list[tuple[Any, ...]] = [(seed,) for seed in seeds]
    for path in paths:  # which grows, the shorter paths first
        if len(path) <= most:
            paths += [(*path, dst) for src, dst in edges if src == path[-1]]
    if mode.endswith("as paths"):
        return [(p[-1], len(p) - 1, *p, *[None] * (most + 1 - len(p))) for p in paths]
    if mode == "all limit 2":
        return [(path[-1], len(path) - 1) for path in paths]
    nearest: dict[Any, int] = {}
    for path in paths:
        nearest.setdefault(path[-1], len(path) - 1)
    return [*nearest.items()] if "distances" in mode else [(v,) for v in nearest]


@NATIVE
@pytest.mark.parametrize("kind", WALK_KEYS)
@pytest.mark.parametrize("mode", WALKS)
def test_a_table_walk_runs_over_each_declaration_of_its_keys(
    tmp_path: Path, mode: str, kind: str
) -> None:
    """SQLite asks the authorizer for a table of which it reads only the rowid in another way, and
    under the name of the recursion where that is the anchor, or both ends of the step."""
    value = {"Int": int, "Text": str}[kind]
    seeds = [value(1), value(4)]
    edges = [(value(a), value(b)) for a, b in ((3, 1), (1, 2), (1, 3), (2, 4))]
    stored = []
    for number, (declared, tail) in enumerate(WALK_KEYS[kind]):
        stored.append(tmp_path / f"{number}.db")
        with closing(sqlite3.connect(stored[-1])) as db:
            db.execute(f"CREATE TABLE seeds(id {declared}){tail}")
            db.execute(f"CREATE TABLE edges(src {kind.upper()}, dst {declared}){tail}")
            db.executemany("INSERT INTO seeds VALUES (?)", [(seed,) for seed in seeds])
            db.executemany("INSERT INTO edges VALUES (?, ?)", edges)
            db.commit()
    keys = [dst for _, dst in edges]
    for number, (anchor, start, found) in enumerate(
        (
            ("seeds.id", "edges.src", _walked(mode, seeds, edges)),
            ("edges.dst", "edges.src", _walked(mode, keys, edges)),
            ("seeds.id", "edges.dst", _walked(mode, seeds, [*zip(keys, keys)])),
        )
    ):
        query = _views(
            tmp_path / f"p{number}",
            f"    let walk:\n        recursive union {mode}:\n"
            f"            anchor {anchor}\n            step {start}, edges.dst\n"
            f"    from walk\n    select vertex{WALKS[mode]}\n",
            {"seeds": {"id": kind}, "edges": {"src": kind, "dst": kind}},
        )
        for path, declared in zip(stored, WALK_KEYS[kind], strict=True):
            rows = _values(_handle(query, path, parameters={}))
            assert sorted(rows, key=repr) == sorted(found, key=repr), declared


@NATIVE
@pytest.mark.parametrize(
    ("tables", "relation", "field"),
    [
        (_EDGES, "seeds", None),
        (_SEEDS, "edges", None),
        (_SEEDS + _EDGES.replace(", dst INTEGER", ""), "edges", "dst"),
    ],
    ids=("missing-anchor", "missing-step", "missing-destination"),
)
def test_table_walk_requires_both_sources_even_without_a_seed(
    tmp_path: Path,
    table_closure: execution.CompiledQuery,
    tables: str,
    relation: str,
    field: str | None,
) -> None:
    path = tmp_path / "empty.db"
    with closing(sqlite3.connect(path)) as db:
        db.executescript(tables)
    failed = _failed(_handle(table_closure, path, parameters={}))
    failure = failed.failure
    detail = "source_column_missing" if field else "source_relation_missing"
    assert (failure.code, failure.detail) == ("PIE-R2007", detail)
    assert (failure.relation, failure.field) == (("main", relation), field)
    assert failed.outcome is not None and failed.outcome.rows == 0


@NATIVE
def test_table_walk_reads_a_source_named_visited(tmp_path: Path) -> None:
    """A table or view with the generated relation's name is still a checked source."""
    plain = _views(
        tmp_path / "plain",
        "    from visited\n    select id\n",
        {"visited": {"id": "Int | None"}},
    )
    query = api.reloaded(_walk(tmp_path / "p", seed="visited"))
    bad = _database(
        tmp_path / "bad.db", (), "CREATE TABLE visited(id TEXT) STRICT", _EDGES
    )
    failure = _failed(_handle(query, bad, parameters={})).failure
    assert (failure.code, failure.detail) == (
        "PIE-R2007",
        "source_column_type_mismatch",
    )
    assert (failure.relation, failure.field) == (("main", "visited"), "id")
    for kind in ("TABLE", "VIEW"):
        path = _database(
            tmp_path / f"{kind}.db",
            (),
            f"CREATE {kind} visited AS SELECT id FROM seeds",
            _SEEDS,
            _EDGES,
            "INSERT INTO seeds VALUES (4)",
            "INSERT INTO edges VALUES (4, 5)",
        )
        _judged(_handle(plain, path, parameters={}), [(4,)], (("id", "int64", True),))
        _judged(
            _handle(query, path, parameters={}), [(4,), (5,)], (_VERTEX,), ordered=False
        )


LOTS = (
    "CREATE TABLE lots (id INTEGER PRIMARY KEY, ok INT, n INT, cents INT)",
    "INSERT INTO lots VALUES (1, 1, 40, 30), (2, 1, 30, 10), (3, 1, 20, 40), (4, 1, 10, 20)",
    "CREATE INDEX by_n ON lots(ok, n)",
    "CREATE INDEX by_cents ON lots(ok, cents)",
)
# Views over one view, whose rows SQLite chooses for each reader: those of `few` and of `named`,
# which reads `few`, are the same lots.
SHARED_VIEWS = {
    "a source below another": (
        "CREATE VIEW few AS SELECT id, n, cents FROM lots WHERE ok = 1 LIMIT 2",
        "CREATE VIEW named AS SELECT id, n AS c FROM few",
    ),
    "limit after a byte order mark": (
        "CREATE VIEW few AS SELECT id, n, cents FROM lots WHERE ok = 1 \ufeffLIMIT 2",
        "CREATE VIEW named AS SELECT id, n AS c FROM few",
    ),
    "below both": (
        "CREATE VIEW Low AS SELECT id, n, cents FROM lots WHERE ok = 1 LIMIT 2",
        "CREATE VIEW few AS SELECT id, cents FROM low",
        "CREATE VIEW named AS SELECT id, n AS c FROM LOW",
    ),
    "a chain": (
        "CREATE VIEW lowest AS SELECT * FROM lots WHERE ok = 1 LIMIT 3",
        "CREATE VIEW low AS SELECT * FROM lowest WHERE ok = 1 LIMIT 2",
        "CREATE VIEW few AS SELECT id, cents FROM low WHERE id IN (SELECT id FROM lowest)",
        "CREATE VIEW named AS SELECT id, n AS c FROM low",
    ),
    "the lowest before a window": (
        "CREATE VIEW lowest AS SELECT id, n, cents FROM lots WHERE ok = 1 LIMIT 2",
        "CREATE VIEW low AS SELECT id, n, row_number() OVER () AS pos FROM lowest",
        "CREATE VIEW few AS SELECT id, cents FROM lowest WHERE EXISTS (SELECT 1 FROM low)",
        "CREATE VIEW named AS SELECT id, n AS c FROM low",
    ),
    "a WITH that has the name of the other": (
        "CREATE VIEW few AS WITH named AS (SELECT * FROM lots WHERE ok = 1 LIMIT 2)"
        " SELECT named.id, cents, n FROM named, (SELECT count(*) FROM named)",
        "CREATE VIEW named AS SELECT id, n AS c FROM few WHERE EXISTS (SELECT 1 FROM few)",
    ),
    "a column beside GROUP BY": (
        "CREATE VIEW few AS SELECT ok, id, n, cents FROM lots GROUP BY ok",
        "CREATE VIEW named AS SELECT id, n AS c FROM few",
    ),
    "a subquery": (
        "CREATE VIEW few AS SELECT (SELECT l.id FROM lots l WHERE l.ok = o.ok) AS id, o.cents"
        " FROM lots o WHERE o.id = 1",
        "CREATE VIEW named AS SELECT id, 1 AS c FROM few WHERE id > 0",
    ),
}


@NATIVE
@pytest.mark.parametrize("form", sorted(SHARED_VIEWS))
def test_views_that_read_one_view_see_one_choice_of_its_rows(
    tmp_path: Path, form: str
) -> None:
    path = tmp_path / "v.db"
    with closing(sqlite3.connect(path)) as connection:
        for statement in (*LOTS, *SHARED_VIEWS[form]):
            connection.execute(statement)
        connection.commit()
        kept = {}
        for name, column in (("few", "cents"), ("named", "c")):
            rows = connection.execute(f"SELECT id, {column} FROM {name}").fetchall()
            kept[name] = {row[0] for row in rows}
        # The other forms agree by the plans of this SQLite, which may be others.
        if sqlite3.sqlite_version == files.QUALIFIED_SQLITE_BUILD.release and form in (
            "a source below another",
            "below both",
        ):
            assert kept["few"] != kept["named"]
    body = "    from few\n    left join named on few.id == named.id\n"
    query = _views(
        tmp_path / "p",
        body + "    select id = few.id, c = named.c\n",
        {"few": {"id": "Int", "cents": "Int"}, "named": {"id": "Int", "c": "Int"}},
    )
    before = path.read_bytes()
    rows = _values(_handle(query, path, parameters={}))
    assert len(rows) == len(kept["few"]) and all(c is not None for _, c in rows), rows
    assert path.read_bytes() == before


@NATIVE
def test_a_view_over_a_shared_one_compares_as_on_the_file(tmp_path: Path) -> None:
    """The rows of `low` come from a copy, and SQLite compares by a column's type and collation and
    not by its value alone: `n = '1'` holds for a number in a column of a numeric type, and beside
    a column of type TEXT only for a number that a view computes."""
    columns = {
        "id": "id",
        "whole": "n",
        "price": "price",
        "code": "code",
        "bare": "+code",
        "upper": "code COLLATE BINARY",
        "raw": "raw",
        "day": "day",
        "more": "n + 1",
        "word": "n || ''",
        "real": "CAST(n AS REAL)",
        "zero": "-0.0",
        "padded": "'a' COLLATE RTRIM",
        "kept": "pietto_0.p",
    }
    listed = ", ".join(f"{column} AS {name}" for name, column in columns.items())
    texts = ("'1'", "'2'", "2.0", "'a'", "'A'", "'a '", "'2024-01-01'", "x'00'")
    tested = []
    for at, name in enumerate(columns):
        tests = " || ".join(
            f"ifnull({name} {operator} {text}, '-')"
            for operator in ("=", "<")
            for text in (*texts, "o.p", "o.q", "o.s")
        )
        tested.append(
            f"SELECT low.id * 10000 + kept * 1000 + o.p * 100 + {at} AS id, low.kept,"
            f" typeof({name}) || quote({name}) || (atan2(zero, -1) < 0) || {tests} AS told"
            " FROM low, pietto_0 o"
        )
    path = _view_database(
        tmp_path / "v.db",
        "SELECT id FROM stored",
        "CREATE TABLE pietto_0 (p INT, q TEXT COLLATE NOCASE, s TEXT)",
        "INSERT INTO pietto_0 VALUES (1, 'A', '2'), (3, 'b', 'a')",
        f"CREATE VIEW low AS SELECT {listed} FROM stored, pietto_0 WHERE pietto_0.p = 1"
        f" UNION ALL SELECT {listed} FROM stored, pietto_0 WHERE pietto_0.p = 3",
        "CREATE VIEW tested AS " + " UNION ALL ".join(tested),
        "CREATE VIEW sorted AS SELECT DISTINCT code, 1 AS n FROM low WHERE code IS NOT NULL",
    )
    query = _views(
        tmp_path / "p",
        "    from tested\n    cross join sorted\n"
        "    select id = tested.id, kept = tested.kept, told = tested.told, code = sorted.code\n",
        {
            "tested": {"id": "Int", "kept": "Int", "told": "Text"},
            "sorted": {"code": "Text", "n": "Int"},
        },
    )
    with closing(sqlite3.connect(path)) as connection:
        plain = "SELECT t.id, t.kept, t.told, s.code FROM tested t, sorted s"
        expected = sorted(connection.execute(plain))
    assert len(expected) > 100
    assert sorted(_values(_handle(query, path, parameters={}))) == expected


@NATIVE
def test_a_shared_view_takes_room_only_where_its_rows_are_a_choice(
    tmp_path: Path,
) -> None:
    """200 MB in rows of one SELECT, which each reader finds again, and the same with a LIMIT."""
    sources = {"few": {"id": "Int", "n": "Int"}, "named": {"n": "Int"}}
    body = "    from few\n    cross join named\n    where few.id < 2\n"
    query = _views(
        tmp_path / "p",
        body + "    select id = few.id, n = few.n, m = named.n\n",
        sources,
    )
    for limit in ("", " LIMIT -1"):
        path = tmp_path / f"v{len(limit)}.db"
        with closing(sqlite3.connect(path)) as connection:
            for statement in (
                "CREATE TABLE many (id INTEGER PRIMARY KEY)",
                "WITH RECURSIVE k(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM k LIMIT 2000)"
                " INSERT INTO many SELECT i FROM k",
                "CREATE VIEW low AS SELECT id, printf('%.*c', 100000, 'x') AS wide"
                f" FROM many{limit}",
                "CREATE VIEW few AS SELECT id, length(wide) AS n FROM low",
                "CREATE VIEW named AS SELECT count(*) AS n FROM low",
            ):
                connection.execute(statement)
            connection.commit()
        if not limit:
            assert _values(_handle(query, path, parameters={})) == [(1, 100000, 2000)]
            continue
        failed = _failed(_handle(query, path, parameters={}))
        failure = failed.failure
        assert (failure.code, failure.detail) == (R3004, "view_resource_limit_exceeded")
        assert failure.relation == ("main", "few")
        assert "the views below them that several of them read" in str(failed)


@NATIVE
def test_subsec_after_a_time_reads_no_clock(tmp_path: Path) -> None:
    """Nor does the view that has the name of a part of the WITH."""
    view = (
        "WITH today AS (SELECT id, at FROM stored WHERE at IS NOT NULL)"
        " SELECT id, CAST(unixepoch(at, 'subsec') + strftime('%s', at, '+1 day', 'subsecond')"
        " AS INTEGER) + (SELECT count(*) FROM today) AS n FROM today"
        " WHERE strftime('subsec', at) = 'sub' || 'sec'"
        " AND unixepoch(at, ('subsec')) IS NOT NULL"
    )
    clock = "CREATE VIEW today AS SELECT id FROM stored WHERE at > datetime('now')"
    path = _view_database(tmp_path / "v.db", view, clock)
    rows = _values(_handle(_reading(tmp_path / "p", "id", "n"), path, parameters={}))
    with closing(sqlite3.connect(path)) as connection:
        expected = connection.execute("SELECT id, n FROM orders").fetchall()
    assert sorted(rows) == sorted(expected) and rows


# SQLite can state NUM for a CAST to REAL or INTEGER in both arms of a UNION.
CASTS = {
    "union all": "SELECT id, {0} AS {1} FROM stored WHERE id < 3"
    " UNION ALL SELECT id, {0} FROM stored WHERE id >= 3",
    "union": "SELECT id, {0} AS {1} FROM stored UNION SELECT id, {0} FROM stored",
    "with": "WITH a AS (SELECT id, {0} AS v FROM stored UNION ALL SELECT id, {0} FROM stored"
    " WHERE 0) SELECT id, v AS {1} FROM a",
    "recursive": "WITH RECURSIVE a(id, v) AS (SELECT id, {0} FROM stored UNION"
    " SELECT id, v FROM a) SELECT id, v AS {1} FROM a",
}


@NATIVE
@pytest.mark.parametrize("form", sorted(CASTS))
def test_a_field_reads_a_cast_in_the_first_part_of_a_union(
    tmp_path: Path, form: str
) -> None:
    for name, cast, convert in (
        ("price", "CAST(n AS REAL)", float),
        ("n", "CAST(cents AS INTEGER)", int),
        ("cents", "CAST(cents AS INTEGER)", lambda v: Decimal(v).scaleb(-2)),
        ("share", "CAST(id AS REAL)", Decimal),
    ):
        path = _view_database(tmp_path / f"{name}.db", CASTS[form].format(cast, name))
        with closing(sqlite3.connect(path)) as connection:
            types = {
                row[1]: row[2]
                for row in connection.execute("PRAGMA table_xinfo(orders)")
            }
            assert types[name] == "NUM"
            stored = connection.execute(f"SELECT id, {name} FROM orders").fetchall()
        query = _reading(tmp_path / f"p{name}", "id", name)
        rows = _values(_handle(query, path, parameters={}))
        assert sorted(rows, key=lambda row: row[0]) == sorted(
            (at, None if value is None else convert(value)) for at, value in stored
        )
    # Beside such a column SQLite reads a text as a number.
    path = _view_database(
        tmp_path / "t.db", CASTS[form].format("CAST(n AS REAL)", "code")
    )
    query = _reading(tmp_path / "t", "id", "code")
    failure = _failed(_handle(query, path, parameters={})).failure
    assert (failure.detail, failure.field) == ("source_column_type_mismatch", "code")
    assert (failure.found_type, failure.expected_type) == ("NUM", "TEXT")


@NATIVE
@pytest.mark.parametrize(
    ("value", "detail"),
    [
        ("json_extract(code, '$.a')", "engine_call_failed:1"),
        ("abs(-9223372036854775807 - id)", "int_overflow"),
    ],
)
def test_a_calculation_that_fails_names_its_view(
    tmp_path: Path, value: str, detail: str
) -> None:
    """In a source, and in a view that two sources read."""
    fields = {"id": "Int", "n": "Int"}
    query = _views(
        tmp_path / "p",
        "    from few\n    cross join named\n    select id = few.id, n = named.n\n",
        {"few": fields, "named": fields},
    )
    failing = f"SELECT id, {value} AS n FROM stored WHERE id = 1"
    for low, few, relation in (
        (f"{failing} LIMIT 1", "SELECT * FROM low", "few"),
        (failing, "SELECT id, id AS n FROM stored", "named"),
    ):
        path = _view_database(
            tmp_path / f"{relation}.db",
            "SELECT id FROM stored",
            f"CREATE VIEW low AS {low}",
            f"CREATE VIEW few AS {few}",
            "CREATE VIEW named AS SELECT * FROM low",
        )
        failed = _failed(_handle(query, path, parameters={}))
        failure = failed.failure
        assert (failure.code, failure.detail) == ("PIE-R3003", detail)
        assert (failure.relation, failure.function) == (("main", relation), None)
        assert "a calculation in the view, or in a view below it, failed" in str(failed)


@NATIVE
def test_a_view_gives_the_zero_that_a_column_keeps(tmp_path: Path) -> None:
    path = _view_database(tmp_path / "v.db", "SELECT id, -0.0 AS price FROM stored")
    query = _reading(tmp_path / "p", "id", "price", "up = price * 2.0")
    for _, price, up in _values(_handle(query, path, parameters={})):
        assert (price, up) == (0.0, 0.0)
        assert math.copysign(1.0, price) == math.copysign(1.0, up) == 1.0


@NATIVE
def test_the_values_of_a_view_are_checked_as_those_of_a_table(tmp_path: Path) -> None:
    def failure(view: str, *columns: str, rest: str = "") -> Any:
        name = f"c{len(list(tmp_path.iterdir()))}"
        path = _view_database(tmp_path / f"{name}.db", view)
        query = _reading(tmp_path / name, *columns, rest=rest)
        return _failed(_handle(query, path, parameters={})).failure

    text = failure("SELECT id, iif(id > 1, 'abc', n) AS n FROM stored", "id", "n")
    assert (text.detail, text.field) == ("source_value_out_of_range", "n")
    assert (text.count, text.found_type) == (3, "text")
    whole = failure("SELECT id, coalesce(price, 0) AS price FROM stored", "price")
    assert (whole.count, whole.found_type, whole.expected_type) == (
        1,
        "integer",
        "real",
    )
    missing = failure("SELECT nullif(id, 2) AS id FROM stored", "id")
    assert (missing.detail, missing.count) == ("source_null_found", 1)
    # The number 2.5 of a NUMERIC column is no text, and a REAL no whole number.
    typed = failure("SELECT id, CAST(n AS REAL) AS n FROM stored", "n")
    assert (typed.detail, typed.found_type) == ("source_column_type_mismatch", "REAL")
    gone = failure("SELECT id FROM stored", "id", "n")
    assert (gone.detail, gone.field) == ("source_column_missing", "n")
    twice = "    inner join b on b.id == orders.id\n"
    body = f"query result:\n    let b = orders\n    from orders\n{twice}"
    body += "    group by orders.code\n    select:\n        code = orders.code\n"
    body += "        total = sum(orders.cents)\n"
    path = _view_database(
        tmp_path / "k.db", "SELECT id / 2 AS id, code, cents FROM stored"
    )
    key = _failed(_handle(_plain(tmp_path / "k", body), path, parameters={})).failure
    assert (key.detail, key.key_fields) == ("source_key_duplicate", ("id",))


@NATIVE
@pytest.mark.parametrize(
    ("view", "code", "detail"),
    [
        (
            "SELECT 1 AS id FROM (WITH k(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM k"
            " LIMIT 1048577) SELECT i FROM k)",
            "PIE-R3004",
            "source_row_limit_exceeded",
        ),
        (
            "WITH k(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM k LIMIT 2000)"
            " SELECT i AS id, printf('%.*c', 100000, 'x') AS code FROM k",
            "PIE-R3004",
            "view_resource_limit_exceeded",
        ),
        (
            "SELECT id, length(zeroblob(134217729)) || 'x' AS code FROM stored",
            "PIE-R3004",
            "view_resource_limit_exceeded",
        ),
        (  # sixteen values at once, each within 128 MiB
            "SELECT id, length(max("
            + ", ".join(f"hex(zeroblob({60000000 + i}))" for i in range(16))
            + ")) AS code FROM stored",
            "PIE-R3004",
            "view_resource_limit_exceeded",
        ),
        (  # rows that each take some ten milliseconds, in few steps
            "WITH k(i, b) AS (SELECT 1, 0 UNION ALL"
            " SELECT i + 1, length(hex(zeroblob(12000000 + i))) FROM k) SELECT max(b) AS id FROM k",
            "PIE-R3001",
            "engine_call_failed:9",
        ),
        (
            "WITH k(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM k) SELECT max(i) AS id FROM k",
            "PIE-R3001",
            "engine_call_failed:9",
        ),
        (
            "SELECT sum(9223372036854775807 + id * 0) AS id FROM stored",
            "PIE-R3003",
            "int_overflow",
        ),
    ],
)
def test_a_view_that_does_not_end_within_the_limits_is_refused(
    tmp_path: Path, view: str, code: str, detail: str
) -> None:
    columns = ("id", "code") if "code" in view else ("id",)
    path = _view_database(tmp_path / "v.db", view)
    ends = code != "PIE-R3001"  # by another limit, before any deadline
    limits = execution.ExecutionLimits(seconds=60.0 if ends else 2.0)
    query = _reading(tmp_path / "p", *columns)
    started = time.monotonic()
    failure = _failed(_handle(query, path, parameters={}, limits=limits)).failure
    assert (failure.code, failure.detail) == (code, detail)
    assert ends or time.monotonic() - started < 4.5
    if ends:
        assert failure.relation == ("main", "orders")


@NATIVE
def test_an_ordinary_table_has_the_row_limit(tmp_path: Path) -> None:
    query = _plain(
        tmp_path / "p", "query result:\n    from orders\n    select n = count()\n"
    )
    path = _plain_database(tmp_path / "plain.db", ())
    for rows, delivered in ((2**20, [(2**20,)]), (1, None)):
        with closing(sqlite3.connect(path)) as connection:
            connection.execute(
                "WITH RECURSIVE k(id) AS (SELECT 1 UNION ALL SELECT id + 1 FROM k LIMIT ?)"
                " INSERT INTO orders (id) SELECT id + (SELECT count(*) FROM orders) FROM k",
                (rows,),
            )
            connection.commit()
        handle = _handle(query, path, parameters={})
        if delivered:
            assert _values(handle) == delivered
        else:
            failure = _failed(handle).failure
            assert (failure.code, failure.detail) == (
                R3004,
                "source_row_limit_exceeded",
            )


@NATIVE
def test_blob_values_reach_arrow_as_binary(tmp_path: Path) -> None:
    document = files.contract(files.source_entry("orders", files.BLOB_FIELDS))
    root = files.write(
        tmp_path / "blobs", files.BLOB_QUERY, document, files.BLOB_HEADER
    )
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="q",
        dialect="sqlite",
        emission_contract="contract.json",
    )
    path = _database(tmp_path / "blobs.db", files.BLOB_ROWS, files.BLOB_SCHEMA)
    _judged(
        _handle(query, path, parameters={}),
        files.BLOB_EXPECTED,
        (
            ("x", "binary", True),
            ("equal", "bool", True),
            ("different", "bool", True),
            ("missing", "bool", False),
            ("present", "bool", False),
        ),
    )


@NATIVE
def test_outer_rows_and_window_values_reach_the_reader(tmp_path: Path) -> None:
    path = _database(tmp_path / "joined.db", ROWS)
    joined = _compiled(
        tmp_path / "full",
        """query result:
    from orders
    let other = orders
    full join other on orders.note == other.note
    select a = orders.id, b = other.id
    order by orders.id, other.id
""",
    )
    _judged(
        _handle(joined, path, parameters={}),
        [(1, 1), (2, None), (3, 3), (None, 2)],
        (("a", "int64", True), ("b", "int64", True)),
    )
    window = _compiled(
        tmp_path / "values",
        """query result:
    from orders
    select:
        previous = lag(note) window(order by id)
        following = lead(price, 2) window(order by id)
        initial = first_value(ok) window(order by id)
        latest = last_value(note) window(order by id)
        second = nth_value(id, 2) window(order by id)
        bucket = ntile(2) window(order by id)
        fraction = percent_rank() window(order by id)
        distribution = cume_dist() window(order by id)
    order by id
""",
    )
    _judged(
        _handle(window, path, parameters={}),
        [
            (None, -1.0, True, "a", None, 1, 0.0, 1 / 3),
            ("a", None, True, None, 2, 1, 0.5, 2 / 3),
            (None, None, True, "b", 2, 2, 1.0, 1.0),
        ],
        (
            ("previous", "string", True),
            ("following", "double", True),
            ("initial", "bool", True),
            ("latest", "string", True),
            ("second", "int64", True),
            ("bucket", "int64", False),
            ("fraction", "double", False),
            ("distribution", "double", False),
        ),
    )


@NATIVE
def test_conversions_and_cumulative_average_reach_the_reader(tmp_path: Path) -> None:
    path = _database(tmp_path / "numeric.db", ROWS)
    query = _compiled(
        tmp_path / "numeric",
        """query result(nought: Float):
    from orders
    select:
        direction = sign(id)
        label = Text(amount)
        wide = Float(amount)
        flipped = -nought
        magnitude = abs(price)
        running = avg(amount) window(order by id)
        total = count(note) window()
    order by id
""",
    )
    _judged(
        _handle(query, path, parameters={"nought": -0.0}),
        [
            (1, "5", 5.0, 0.0, 1.5, 5.0, 2),
            (1, "7", 7.0, 0.0, 2.5, 6.0, 2),
            (1, "9", 9.0, 0.0, 1.0, 7.0, 2),
        ],
        (
            ("direction", "int64", False),
            ("label", "string", False),
            ("wide", "double", False),
            ("flipped", "double", False),
            ("magnitude", "double", False),
            ("running", "double", True),
            ("total", "int64", False),
        ),
    )


@NATIVE
def test_a_computed_column_that_check_leaves_unknown_delivers_its_null(
    tmp_path: Path,
) -> None:
    # A comparison of the nullable `note` is NULL for order 2, and so are a
    # `not` of one and `0 OR NULL`. Declared non-null, such a column failed
    # its NULL with PIE-R3005 result_value_mismatch.
    body = (
        "query result:\n    from orders\n    select:\n        id\n"
        '        m = note == "a"\n        n = not (note == "a")\n'
        '        o = ok or note == "b"\n'
    )
    _judged(
        _handle(
            _compiled(tmp_path / "p", body), _database(tmp_path / "o.db"), parameters={}
        ),
        [(1, True, False, True), (2, None, None, None), (3, False, True, True)],
        (("id", "int64", False), *((name, "bool", True) for name in "mno")),
    )


ARITHMETIC = """query result:
    from orders
    where amount - 1 > 4
    select:
        id
        v = amount * 2 - id
        a = abs(-amount)
"""
SUMMED = "query result:\n    from orders\n    select:\n        s = sum(amount * id)\n"


@NATIVE
def test_range_proved_arithmetic_runs_on_a_file_that_holds_its_ranges(
    tmp_path: Path,
) -> None:
    """S14's arithmetic runs on the route, and its proof rests on the
    contract's `int_range`, which the value check holds the file to: a value
    past it is refused before the statement runs, where SQLite would answer
    a REAL."""
    _pyarrow()
    document = _contract(id=(0, 100), amount=(0, 100))
    query = _compiled(tmp_path / "p", ARITHMETIC, document)
    assert query.emission is not None and b"ABS(-`s0`.`amount`)" in query.emission
    summed = _compiled(tmp_path / "q", SUMMED, document)
    path = _database(tmp_path / "orders.db")
    columns = (("id", "int64", False), ("v", "int64", False), ("a", "int64", False))
    _judged(_handle(query, path, parameters=None), [(2, 12, 7), (3, 15, 9)], columns)
    _judged(_handle(summed, path, parameters=None), [(46,)], (("s", "int64", False),))
    past = _database(tmp_path / "past.db", _row(amount=101))
    failure = _failed(_handle(query, past, parameters=None)).failure
    assert (failure.code, failure.detail) == (R2007, "source_value_out_of_range")


@NATIVE
def test_qualify_filters_window_rows_after_where_and_before_order(
    tmp_path: Path,
) -> None:
    query = _compiled(
        tmp_path / "p",
        """query result(cap: Int, floor_value: Int):
    from orders
    where amount >= floor_value
    select:
        id
        c0 = row_number() window(order by id)
    qualify c0 <= cap
    order by id desc
    limit 1
""",
    )
    path = _database(tmp_path / "db")
    for cap, expected in ((0, []), (1, [(2, 1)]), (2, [(3, 2)])):
        _judged(
            _handle(query, path, parameters={"cap": cap, "floor_value": 7}),
            expected,
            (("id", "int64", False), ("c0", "int64", False)),
        )


@NATIVE
def test_ordered_extremes_take_a_row_including_null_and_require_its_key(
    tmp_path: Path,
) -> None:
    header = files.HEADER.replace(
        "    price: Float", "    price: Float\n    k = unique(id)"
    )
    body = """query result:
    from orders
    where amount > 0
    group by ok
    select:
        ok
        earliest = first(note, order by amount desc, id)
        latest = last(note, order by amount desc, id)
    order by ok
"""
    contract = _contract()
    contract["sources"][0]["fields"][2]["column"] = "__PIETTO_RANK_1"
    root = files.write(tmp_path / "p", body, contract, header)
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="sqlite",
        emission_contract="contract.json",
    )
    rows = (
        (1, 3, None, 1, 0.0),
        (2, 3, "a", 1, 0.0),
        (3, 2, "b", 1, 0.0),
        (4, 2, "c", 0, 0.0),
        (5, 0, "z", 0, 0.0),
    )
    schema = SCHEMA.replace("note", "__PIETTO_RANK_1")
    path = _database(tmp_path / "db", rows[::-1], schema)
    _judged(
        _handle(query, path, parameters=None),
        [(False, "c", "c"), (True, None, "b")],
        (
            ("ok", "bool", False),
            ("earliest", "string", True),
            ("latest", "string", True),
        ),
    )
    duplicate = _database(tmp_path / "bad", rows + rows[-1:], schema)
    failure = _failed(_handle(query, duplicate, parameters=None)).failure
    assert (failure.code, failure.detail) == (R2007, "source_key_duplicate")
    assert (failure.relation, failure.key_fields) == (("main", "orders"), ("id",))
    assert (failure.count, failure.field) == (1, None)


@NATIVE
def test_projection_path_preserves_each_filter_and_parameter(tmp_path: Path) -> None:
    query = _compiled(
        tmp_path / "p",
        """query result(ceiling: Int, floor_value: Int):
    let lower_bounded:
        from orders
        where amount >= floor_value
        select x = id, n = amount
    let subset:
        from lower_bounded
        where n < ceiling
        select y = x
    from subset
    where y == 2 or y == 3
    select z = y
    order by y
""",
    )
    path = _database(tmp_path / "db", ROWS + ROWS[1:2])
    for ceiling, floor, expected in ((9, 7, [(2,), (2,)]), (12, 8, [(3,)]), (7, 0, [])):
        _judged(
            _handle(query, path, parameters={"ceiling": ceiling, "floor_value": floor}),
            expected,
            (("z", "int64", False),),
        )


@NATIVE
@pytest.mark.parametrize(
    ("body", "parameters"),
    [
        (
            """query result(low: Int, word: Text):
    let kept:
        from orders
        where amount >= low
        select id, note, ok, price, amount
        order by amount desc, id
        limit 3
    let groups:
        from kept
        where note != word or note is None
        group by ok
        select:
            ok
            n = count()
            best = max(price)
    from groups
    where n >= 1 and n < low
    select:
        ok
        n
        twice = best * 2.0
    order by ok
""",
            {"low": 2, "word": "a"},
        ),
        # Two reads of `groups` and two of `kept`.
        (
            """query result(most: Int):
    let other = groups
    from groups
    inner join other on other.ok == groups.ok
    where groups.n < most and any(k.price == other.best for k in kept)
    select:
        groups.ok
        other.n
        twice = other.best * 2.0
    order by groups.ok

query groups:
    from kept
    where note != "a" or note is None
    group by ok
    select:
        ok
        n = count()
        best = max(price)

query kept:
    from orders
    select note, ok, price
    order by amount desc, id
    limit 3
""",
            {"most": 2},
        ),
        (
            """query result(most: Int):
    from groups
    where n < most and best in prices and exists kept and n < scalar total.n
    select:
        ok
        n
        twice = best * 2.0
    order by ok

query total:
    from kept
    where price > -9.0
    select n = count()

query prices:
    from kept
    select price

query groups:
    from kept
    where note != "a" or note is None
    group by ok
    select:
        ok
        n = count()
        best = max(price)

query kept:
    from orders
    select note, ok, price
    order by amount desc, id
    limit 3
""",
            {"most": 2},
        ),
    ],
    ids=("from", "joined", "read"),
)
def test_relations_read_parameters_and_keep_each_type(
    tmp_path: Path, body: str, parameters: dict[str, object]
) -> None:
    """As compiled and as loaded from a bundle."""
    query = _compiled(tmp_path / "p", body)
    rows = (
        (1, 9, "a", 1, 8.0),
        (2, 9, "A", 1, 1.5),
        (3, 9, None, 0, -0.5),
        (4, 9, "A", 1, 4.0),
        (5, 1, "b", 0, 3.0),
    )
    path = _database(tmp_path / "db", rows)
    for one in (query, api.reloaded(query)):
        _judged(
            _handle(one, path, parameters=parameters),
            [(False, 1, -1.0), (True, 1, 3.0)],
            (("ok", "bool", False), ("n", "int64", False), ("twice", "double", True)),
        )


def _literal_relation(root: Path) -> execution.CompiledQuery:
    return _compiled(
        root,
        """query result:
    values(k: Int, label: Text | None, amount: Float | None, paid: Bool | None):
        -9223372036854775808, "é's", -0.0, False
        9223372036854775807, None, 1.5, True
        1, "", None, None
        1, "", None, None
""",
        _contract() | {"sources": []},
    )


@NATIVE
def test_literal_relation_keeps_types_and_requires_a_real_file(tmp_path: Path) -> None:
    query = _literal_relation(tmp_path / "p")
    path = tmp_path / "db"
    failure = _failed(_handle(query, path, parameters=None)).failure
    assert not path.exists()
    assert (failure.code, failure.detail) == (R2004, "file_type_mismatch")
    _database(path, (), "CREATE TABLE unrelated(id INTEGER)")
    _judged(
        _handle(query, path, parameters=None),
        [(-(2**63), "é's", -0.0, False), (MAX, None, 1.5, True)]
        + [(1, "", None, None)] * 2,
        (
            ("k", "int64", False),
            ("label", "string", True),
            ("amount", "double", True),
            ("paid", "bool", True),
        ),
        ordered=False,
    )


@NATIVE
def test_local_values_join_preserves_duplicates_and_padding(tmp_path: Path) -> None:
    query = _compiled(
        tmp_path / "p",
        """query result:
    let seed:
        values(k: Int, label: Text):
            1, "one"
            1, "one"
            2, "two"
    from orders
    left join seed on orders.id == seed.k
    select orders.id, seed.label
    order by orders.id
""",
    )
    path = _database(tmp_path / "db")
    _judged(
        _handle(query, path, parameters=None),
        [(1, "one"), (1, "one"), (2, "two"), (3, None)],
        (("id", "int64", False), ("label", "string", True)),
    )


@NATIVE
def test_int_percentiles_cast_before_interpolation(tmp_path: Path) -> None:
    query = _compiled(
        tmp_path / "p",
        """query result:
    from orders
    select:
        lo = quantile(amount, 0.0)
        a = quantile(amount, 0.49999999999999994)
        m = median(amount)
        b = quantile(amount, 0.5000000000000001)
        hi = quantile(amount, 1.0)
""",
    )
    rows = ((1, -(2**63), None, 1, 1.0), (2, 9223372036854774783, None, 1, 1.0))
    for i, sample in enumerate((rows, rows[::-1], ())):
        path = _database(tmp_path / f"source{i}.db", sample)
        expected = (float(rows[0][1]), -1024.0, 0.0, 2048.0, float(rows[1][1]))
        _judged(
            _handle(query, path, parameters=None),
            [expected if sample else (None,) * 5],
            tuple((name, "double", True) for name in ("lo", "a", "m", "b", "hi")),
        )


@NATIVE
def test_float_percentiles_stay_between_their_two_values(tmp_path: Path) -> None:
    """PERCENTILE_CONT adds a part of the difference of two values, which passes binary64
    here: it reads the halves of the values."""
    query = _compiled(
        tmp_path / "p",
        "query result:\n    from orders\n    select:\n        lo = quantile(price, 0.0)\n"
        "        m = median(price)\n        q = quantile(price, 0.25)\n"
        "        hi = quantile(price, 1.0)\n        f = median(Float(amount))\n",
    )
    columns = tuple((name, "double", True) for name in ("lo", "m", "q", "hi", "f"))
    for i, (prices, expected) in enumerate(
        (
            ((-1.7e308, 1.7e308), (-1.7e308, 0.0, -8.5e307, 1.7e308, 1.5)),
            ((0.5, -2.0, 4.0), (-2.0, 0.5, -0.75, 4.0, 2.0)),
            ((), (None,) * 5),
        )
    ):
        rows = tuple((n, n, None, 1, price) for n, price in enumerate(prices, 1))
        path = _database(tmp_path / f"source{i}.db", rows)
        _judged(_handle(query, path, parameters=None), [expected], columns)


@NATIVE
def test_count_distinct_tuple_skips_any_null_and_uses_binary_text(
    tmp_path: Path,
) -> None:
    query = _compiled(
        tmp_path / "p",
        """query result:
    from orders
    where id == 1 or amount > 0
    select n = count_distinct(note, ok, amount)
""",
    )
    rows = (
        (1, 1, None, 0, 1.0),
        (2, 1, "a", 1, 1.0),
        (3, 1, "A", 1, 1.0),
        (4, 1, "a", 1, 2.0),
        (5, 1, "a", 0, 2.0),
        (6, 0, "x", 0, 2.0),
    )
    for i, sample in enumerate((rows, rows[::-1], ())):
        path = _database(
            tmp_path / f"source{i}.db",
            sample,
            SCHEMA.replace("note TEXT", "note TEXT COLLATE NOCASE"),
        )
        _judged(
            _handle(query, path, parameters=None),
            [(3 if sample else 0,)],
            (("n", "int64", False),),
        )


@NATIVE
def test_division_and_remainder_follow_signed_integer_rules(tmp_path: Path) -> None:
    _pyarrow()
    query = _compiled(
        tmp_path / "p",
        """query result:
    from orders
    select q = amount / id, r = amount % id, z = amount % -1
    order by id
""",
        _contract(id=(1, 3)),
    )
    data = ((1, -(2**63), None, 0, 1.0), (2, -7, None, 1, 0.0), (3, 8, None, 1, 0.0))
    path = _database(tmp_path / "source.db", data)
    _judged(
        _handle(query, path, parameters=None),
        [(-(2**63), 0, 0), (-3, -1, 0), (2, 2, 0)],
        # A number that the query writes there can never be 0, unlike a field.
        tuple((name, "int64", name != "z") for name in ("q", "r", "z")),
    )


@NATIVE
def test_groups_of_a_limited_query_come_in_the_order_of_their_reader(
    tmp_path: Path,
) -> None:
    """SQLite 3.53.1 would return the groups 1 and 2, in the order of the first query."""
    _pyarrow()
    body = """query result:
    from early
    group by id
    select id, n = count()
    order by id desc
    limit 2

query early:
    from orders
    select id
    order by id
    limit 5
"""
    query = _compiled(tmp_path / "p", body, _contract(amount=(-100, 100)))
    data = tuple((n, 0, None, 0, 0.0) for n in range(1, 9))
    path = _database(tmp_path / "source.db", data)
    _judged(
        _handle(query, path, parameters=None),
        [(5, 1), (4, 1)],
        (("id", "int64", False), ("n", "int64", False)),
    )


@NATIVE
def test_window_arithmetic_keys_and_bounded_moving_sum(tmp_path: Path) -> None:
    _pyarrow()
    query = _compiled(
        tmp_path / "p",
        """query result:
    from orders
    let w = window(order by id)
    select:
        id
        pos = row_number() window w
        rev = row_number() window(order by amount + 1 desc, id)
        total = sum(amount) window(order by id rows between 1 preceding and current row)
    order by id
""",
        _contract(amount=(-100, 100)),
    )
    data = ((1, -7, None, 0, 1.0), (2, 3, None, 1, 0.0), (3, -2, None, 1, 0.0))
    path = _database(tmp_path / "source.db", data[::-1])
    _judged(
        _handle(query, path, parameters=None),
        [(1, 1, 3, -7), (2, 2, 1, -4), (3, 3, 2, 1)],
        tuple((name, "int64", False) for name in ("id", "pos", "rev", "total")),
    )


@NATIVE
def test_a_batch_gives_its_schema_and_takes_a_requested_one(
    filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    """`pyarrow.schema(batch)` is the schema of its handle, and a requested schema
    is PyArrow's cast."""
    pa = _pyarrow()
    path = _database(tmp_path / "orders.db")
    handle = _handle(filtered_query, path)
    with handle as result:
        batch = next(result)
        schema = pa.schema(handle)
        assert pa.schema(batch).equals(schema, check_metadata=True)
        widened = schema.set(0, schema.field(0).with_type(pa.string()))
        assert pa.record_batch(batch, schema=widened).schema == widened


CLASSES_CHILD = r"""
import inspect, json, sys
sys.path[:] = json.loads(sys.argv[1])
from pietto import execution


def signature(item):
    try:
        return str(inspect.signature(item))
    except (TypeError, ValueError) as caught:
        return type(caught).__name__


def facts(cls):
    names = sorted(n for n in dir(cls) if not n.startswith("_"))
    methods = [n for n in names if callable(getattr(cls, n))]
    shown = [[n, getattr(cls, n).__doc__, signature(getattr(cls, n))] for n in methods]
    return [cls.__doc__, signature(cls), shown]


query = execution.compile_query(
    sys.argv[2], module="main.pietto", kind="query", name="q", dialect="sqlite",
    emission_contract="contract.json")
handle = execution.execute(
    query, route="sqlite_file", access=execution.SQLiteFileInput(sys.argv[3]),
    premise=None, parameters={"low": 4, "word": "a"})
with handle as result:
    batch = next(result)
    before = [facts(type(handle)), facts(type(batch))]
after = [facts(execution.ResultHandle), facts(execution.ResultBatch)]
named = [type(handle) is execution.ResultHandle, type(batch) is execution.ResultBatch]
print(json.dumps({"before": before, "after": after, "named": named}))
"""


@NATIVE
def test_the_classes_execute_returns_are_documented_before_a_name_is_read(
    tmp_path: Path,
) -> None:
    """The first handle and batch that execute() returns already show their
    documented class surface (doc, class and method signatures), the same as
    once `pietto.execution.ResultHandle` and `ResultBatch` are read: the
    extension's classes are dressed before an instance is returned."""
    _pyarrow()  # the child reads a batch
    root = tmp_path / "p"
    files.write(root, FILTERED, _contract())
    path = _database(tmp_path / "orders.db")
    arguments = [json.dumps(sys.path), str(root), str(path)]
    command = [sys.executable, "-I", "-B", "-c", CLASSES_CHILD, *arguments]
    result = subprocess.run(command, capture_output=True, text=True, timeout=300)
    assert result.returncode == 0, result.stderr
    facts = json.loads(result.stdout)
    assert facts["named"] == [True, True]
    assert facts["before"] == facts["after"]


@NATIVE
def test_batches_follow_the_limits_and_close_opens_nothing(
    filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    pa = _pyarrow()
    every = {"low": 0, "word": "a"}
    rows = (*ROWS, (4, 9, "a", 0, 0.0), (5, 9, "a", 1, 0.25))
    path = _database(tmp_path / "more.db", rows)
    small = execution.ExecutionLimits(batch_rows=2)
    with _handle(filtered_query, path, parameters=every, limits=small) as result:
        sizes = [pa.record_batch(batch).num_rows for batch in result]
    assert sizes == [2, 1]
    capped = execution.ExecutionLimits(batch_rows=2, max_rows=2)
    handle = _handle(filtered_query, path, parameters=every, limits=capped)
    delivered = []
    with pytest.raises(execution.AttemptFailed) as failed:
        with handle as result:
            for batch in result:
                delivered.append(pa.record_batch(batch).num_rows)
    assert delivered == [2] and failed.value.failure.code == "PIE-R3004"
    absent = _handle(filtered_query, tmp_path / "absent.db")
    absent.close()
    assert absent.outcome.end == "NOT_STARTED" and not (tmp_path / "absent.db").exists()


# `Decimal` over the three storages of MONEY_HEADER (docs/spec/sqlite-project-v1.md).
MONEY_ROWS = (
    (1, "9.98", "0.5000", "3"),
    (2, "9.99", None, "0"),
    (3, "-0.01", "-9.9999", "-7"),
    (4, "9999999999.99", "0.0001", "999999"),
    (5, "10.00", "1.0000", "12"),
)
MONEY_PLACES = (2, 4, 0)


def _stored(storage: str, value: str | None, places: int) -> object:
    if value is None or storage == "text":
        return value
    exact = Decimal(value)
    return float(exact) if storage == "real" else int(exact.scaleb(places))


def _money(
    root: Path,
    body: str,
    storage: str,
    rows: Sequence[tuple[Any, ...]] = MONEY_ROWS,
    **bounds: str,
) -> Any:
    """The handle of `body` over `rows`, whose `Decimal`s are texts, with the `bounds` of `price`."""
    root.mkdir()
    document = files.money_contract(storage)
    document["sources"][0]["fields"][1]["representation"]["domain"].update(bounds)
    files.write(root / "p", body, document, header=files.MONEY_HEADER)
    query = execution.compile_query(
        root / "p",
        module="main.pietto",
        kind="query",
        name="result",
        dialect="sqlite",
        emission_contract="contract.json",
    )
    kind = files.MONEY_DECLARED[storage]
    schema = (
        f"CREATE TABLE orders (id INTEGER NOT NULL, price {kind} NOT NULL,"
        f" rate {kind}, qty {kind} NOT NULL) STRICT"
    )
    stored = tuple(
        (row[0], *(_stored(storage, v, p) for v, p in zip(row[1:], MONEY_PLACES)))
        for row in rows
    )
    return _handle(query, _database(root / "f.db", stored, schema), parameters=None)


def _values(handle: Any) -> list[tuple[Any, ...]]:
    table = _table(_pyarrow(), handle)
    return [tuple(row.values()) for row in table.to_pylist()]


@NATIVE
@pytest.mark.parametrize("storage", ["integer", "text", "real"])
def test_a_decimal_filter_and_sum_are_exact_over_each_storage(
    tmp_path: Path, storage: str
) -> None:
    body = (
        "query result:\n    from orders\n    where price >= 9.99\n    select:\n"
        "        id\n        price\n        rate\n    order by price desc\n"
    )
    assert _values(_money(tmp_path / "a", body, storage)) == [
        (4, Decimal("9999999999.99"), Decimal("0.0001")),
        (5, Decimal("10.00"), Decimal("1.0000")),
        (2, Decimal("9.99"), None),
    ]
    body = (
        "query result:\n    from orders\n    select:\n        s = sum(price)\n"
        "        t = sum(rate)\n        n = min(price)\n        m = max(qty)\n"
    )
    handle = _money(tmp_path / "b", body, storage)
    assert _values(handle) == [
        (
            Decimal("10000000029.95"),
            Decimal("-8.4998"),
            Decimal("-0.01"),
            Decimal("999999"),
        )
    ]
    pa = _pyarrow()
    assert pa.schema(handle).field("s").type == pa.decimal128(31, 2)


@NATIVE
def test_decimal_sums_past_64_bits_are_exact(tmp_path: Path) -> None:
    """Groups whose totals leave int64, mix signs, cancel or carry between
    the limbs; Python's integers are the oracle."""
    top = 10**18 - 1
    groups = [[top] * 40, [-top] * 40, [top, -top], [10**9, -1], [-(10**9), 1]]
    groups += [[0], [-1], [(-1) ** k * (top - k * 7919) for k in range(301)]]
    document = files.contract(files.source_entry(fields=(("g", "Int", False),)))
    document["sources"][0]["fields"].append(
        {
            "ordinal": 1,
            "name": "x",
            "column": "x",
            "representation": files.decimal_representation("integer", 18, 2),
        }
    )
    header = "shape Row:\n    g: Int\n    x: Decimal(18, 2)\n\n"
    header += 'source orders: Row = sqlite.table("orders")\n'
    body = "query result:\n    from orders\n    group by g\n    select:\n        g\n"
    body += "        s = sum(x)\n    order by s\n"
    files.write(tmp_path / "p", body, document, header=header)
    query = execution.compile_query(
        tmp_path / "p",
        module="main.pietto",
        kind="query",
        name="result",
        dialect="sqlite",
        emission_contract="contract.json",
    )
    rows = tuple((g, x) for g, values in enumerate(groups) for x in values)
    schema = "CREATE TABLE orders (g INTEGER NOT NULL, x INTEGER NOT NULL) STRICT"
    path = _database(tmp_path / "f.db", rows, schema)
    totals = {g: Decimal(sum(v)).scaleb(-2) for g, v in enumerate(groups)}
    got = _values(_handle(query, path, parameters=None))
    assert dict(got) == totals
    assert [total for _, total in got] == sorted(totals.values())


@NATIVE
@pytest.mark.parametrize(
    ("storage", "price"),
    [
        ("text", "9.999"),
        ("text", "9.9"),
        ("text", "09.99"),
        ("text", "-0.00"),
        ("text", "10000000000.00"),
        ("real", 9.999),
        ("real", 1e10),
        ("integer", 10**12),
        ("integer", -(10**12)),
    ],
)
def test_a_value_outside_its_decimal_is_refused_before_the_query(
    tmp_path: Path, storage: str, price: object
) -> None:
    """The query returns another row."""
    body = "query result:\n    from orders\n    where price == 9.99\n    select:\n"
    body += "        id\n"
    handle = _money(tmp_path / "a", body, storage)
    with closing(sqlite3.connect(tmp_path / "a" / "f.db")) as connection:
        connection.execute("UPDATE orders SET price = ? WHERE id = 5", (price,))
        connection.commit()
    failure = _failed(handle).failure
    assert (failure.code, failure.detail) == (R2007, "source_value_out_of_range")


@NATIVE
@pytest.mark.parametrize("storage", ["integer", "text", "real"])
def test_a_decimal_outside_its_declared_bounds_is_refused_before_the_query(
    tmp_path: Path, storage: str
) -> None:
    """The query returns another row. Its SQL relies on the bounds of every row."""
    body = "query result:\n    from orders\n    where id == 1\n    select:\n"
    body += "        v = price * price\n"
    bounds = {"min": "-1.50", "max": "100.00"}
    for name, price, inside in (
        ("a", "-1.50", True),
        ("b", "-1.51", False),
        ("c", "100.00", True),
        ("d", "100.01", False),
    ):
        rows = ((1, "2.00", None, "1"), (2, price, None, "1"))
        handle = _money(tmp_path / name, body, storage, rows, **bounds)
        if inside:
            assert _values(handle) == [(Decimal("4.0000"),)]
        else:
            failure = _failed(handle).failure
            assert (failure.code, failure.detail) == (
                R2007,
                "source_value_out_of_range",
            )


@NATIVE
@pytest.mark.parametrize("storage", ["integer", "text", "real"])
def test_decimal_quotients_averages_and_quantiles_reach_the_reader(
    tmp_path: Path, storage: str
) -> None:
    """The route admits each function of their SQL, and Arrow takes their digits."""
    rows = [(i, p, r, q) for i, p, r, q in MONEY_ROWS if len(p) < 12]
    body = (
        "query result:\n    from orders\n    select:\n        id\n"
        "        a = price / 7\n        b = round(price / 7, 2)\n"
        "        c = price / 7 > Float(price) / 7.5\n"
        "        d = avg(price) window(order by id)\n    order by a desc\n"
    )
    handle = _money(tmp_path / "a", body, storage, rows)
    exact = {i: Decimal(p) for i, p, _, _ in rows}
    places, cents = Decimal("1e-12"), Decimal("0.01")
    seen: list[Decimal] = []
    means = {}
    for i in sorted(exact):
        seen.append(exact[i])
        means[i] = (sum(seen, Decimal(0)) / len(seen)).quantize(places, ROUND_HALF_UP)
    assert _values(handle) == [
        (
            i,
            (exact[i] / 7).quantize(places, ROUND_HALF_UP),
            (exact[i] / 7).quantize(cents, ROUND_HALF_UP),
            exact[i] > 0,
            means[i],
        )
        for i in sorted(exact, key=lambda i: -exact[i])
    ]
    pa = _pyarrow()
    fields = pa.schema(handle)
    assert fields.field("a").type == pa.decimal128(22, 12)
    assert fields.field("d").type == pa.decimal128(22, 12)
    body = (
        "query result:\n    from orders\n    select:\n        a = avg(price)\n"
        "        b = median(price)\n        c = sum(price) / count()\n"
        "        d = Float(sum(price))\n"
    )
    ((mean, middle, ratio, total),) = _values(
        _money(tmp_path / "b", body, storage, rows)
    )
    values = sorted(exact.values())
    average = sum(values, Decimal(0)) / len(values)
    assert mean == ratio == average.quantize(places, ROUND_HALF_UP)
    assert middle == sum(values[(len(values) - 1) // 2 : len(values) // 2 + 1]) / (
        2 - len(values) % 2
    )
    assert total == float(sum(values))
    body = (
        "query early:\n    from orders\n    select:\n        id\n        v = price / 7\n\n"
        "query result:\n    from early\n    select before = lag(v) window(order by id)\n"
        "    order by id\n"
    )
    assert _values(_money(tmp_path / "c", body, storage, rows)) == [(None,)] + [
        ((exact[i] / 7).quantize(places, ROUND_HALF_UP),) for i in sorted(exact)[:-1]
    ]


@NATIVE
@pytest.mark.parametrize(
    ("value", "word"),
    [
        ("price * price", "decimal_overflow"),
        ("price / rate * price", "decimal_overflow"),
        ("price / (qty - qty)", "decimal_division_by_zero"),
        ("price % (qty - qty)", "decimal_division_by_zero"),
    ],
)
def test_a_decimal_failure_is_named_by_its_cause(
    tmp_path: Path, value: str, word: str
) -> None:
    body = f"query result:\n    from orders\n    select:\n        v = {value}\n"
    failure = _failed(_money(tmp_path / "a", body, "integer")).failure
    assert (failure.code, failure.detail) == ("PIE-R3003", word)

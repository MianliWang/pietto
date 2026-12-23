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
from collections.abc import Sequence
from contextlib import closing
from datetime import UTC, date, datetime
from pathlib import Path
from typing import Any
from uuid import UUID

import pytest

import _pietto_project_package as package_tree
import _pietto_sql_sqlite as files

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
    nothing else to run. PyArrow is an installation premise, not the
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
        if declared != "hosted-refusal" and importlib.util.find_spec("pyarrow") is None:
            pytest.skip("PIETTO_NOT_RUN sqlite-native ARROW")
        return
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


def test_compile_query_compiles_a_sqlite_query(
    filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    query = filtered_query
    assert (query.dialect, query.release, query.origin) == ("sqlite", "3.53.1", "live")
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
        ("orders", "STRICT", "source_object_mismatch"),
        ("orders", "ok 2", "source_value_out_of_range"),
        ("customers", "STRICT", "source_object_mismatch"),
        ("customers", "vip 2", "source_value_out_of_range"),
        ("customers", "rate NULL", "source_null_found"),
        ("customers", "rate", "source_columns_mismatch"),
        ("customers", "index", "source_object_mismatch"),
    ],
)
def test_each_source_of_a_join_passes_every_defence(
    table: str,
    change: str,
    detail: str,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    _pyarrow()
    query = _joined(tmp_path / "p")
    path = tmp_path / "joined.db"
    orders, customers, schema, setup = ROWS, CUSTOMER_ROWS, CUSTOMERS, ()
    if (table, change) == ("orders", "ok 2"):
        orders = _row(ok=2)
    elif (table, change) == ("customers", "vip 2"):
        customers = ((1, "a", 2, 0.5),)
    elif change == "rate NULL":
        # The file's column takes a NULL that the contract's field does not.
        schema = CUSTOMERS.replace("rate REAL NOT NULL", "rate REAL")
        customers = ((1, "a", 1, None),)
    elif change == "rate":
        schema = CUSTOMERS.replace("rate REAL", "rate INTEGER")
        customers = ((1, "a", 1, 5),)
    _joined_database(path, orders, customers, schema, *setup)
    with closing(sqlite3.connect(path)) as connection:
        if change == "STRICT":
            connection.executescript(
                f"ALTER TABLE {table} RENAME TO old;"
                f" CREATE TABLE {table} AS SELECT * FROM old; DROP TABLE old"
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
    assert (failed.failure.code, failed.failure.detail) == ("PIE-R2007", detail)
    assert not any(s.startswith("SELECT `s0`") for s in statements), statements
    assert failed.outcome is not None and failed.outcome.rows == 0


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


@NATIVE
@pytest.mark.parametrize(
    ("body", "delivered", "code"),
    [
        # Each group is computed as it is read, and Python's driver steps one
        # row past the last it returns: the fourth group's overflow lies past
        # the stop, and the crossing batch ends the attempt.
        (GROUPED_JOIN, [1], "PIE-R3004"),
        # Over one source the whole result is read when the attempt opens.
        (GROUPED_ONE, [], "PIE-R3003"),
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


def test_a_bundle_refuses_a_sqlite_query(
    filtered_query: execution.CompiledQuery,
) -> None:
    with pytest.raises(execution.RequestRejected) as refused:
        execution.export_bundle(filtered_query)
    assert (refused.value.code, refused.value.detail) == (
        "PIE-R1004",
        "bundle_dialect_not_admitted",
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
def test_a_lock_held_to_the_deadline_ends_at_the_deadline(
    filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    """The busy timeout is the time left, so its error is the deadline's."""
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
        *((name, "int64", False) for name in ("r", "n", "d", "c")),
        ("s", "int64", True),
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
    ("value", "price", "word"),
    [
        ("sum(price)", sys.float_info.max, "float_overflow"),
        ("avg(price)", sys.float_info.max, "float_overflow"),
        ("sum(price) window(order by id)", sys.float_info.max, "float_overflow"),
        ("price * 2.0 - price", sys.float_info.max, "float_overflow"),
        ("price * price", 1e-300, "float_underflow"),
        ("1.0 / price", 0.0, "float_division_by_zero"),
        # The other operand is NULL, beside which SQLite skips a subquery.
        (
            "nullif(price, price) + (1.0 / price"
            " if any(o.id == orders.id for o in orders) else 1.0)",
            0.0,
            "float_division_by_zero",
        ),
    ],
)
def test_a_float_failure_is_named_by_its_cause(
    tmp_path: Path, value: str, price: float, word: str
) -> None:
    """SQLite returns infinity, zero or NULL here, and PostgreSQL fails."""
    _pyarrow()
    body = f"query result:\n    from orders\n    select v = {value}\n"
    query = _compiled(tmp_path / "p", body)
    path = _database(
        tmp_path / "orders.db", _row(price=price) + ((9, 1, None, 1, price),)
    )
    failed = _failed(_handle(query, path, parameters=None))
    failure = failed.failure
    assert (failure.code, failure.detail, failure.phase, failure.cause) == (
        "PIE-R3003",
        word,
        "query",
        "OperationalError",
    )
    assert "Pietto Float" not in str(failed)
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
            *((name, "double", True) for name in "mdsa"),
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
        (("ok", "bool", False), ("s", "double", True), ("a", "double", True)),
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
    assert (failure.code, failure.detail) == ("PIE-R2007", "source_columns_mismatch")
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
    # `check` leaves a binary operation's nullability unknown, so `v` may be
    # NULL; a unary `-` and `abs` keep their operand's.
    columns = (("id", "int64", False), ("v", "int64", True), ("a", "int64", False))
    _judged(_handle(query, path, parameters=None), [(2, 12, 7), (3, 15, 9)], columns)
    _judged(_handle(summed, path, parameters=None), [(46,)], (("s", "int64", True),))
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
    assert failure.detail == "source_key_duplicate"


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
def test_literal_relation_keeps_types_and_requires_a_real_file(tmp_path: Path) -> None:
    query = _compiled(
        tmp_path / "p",
        """query result:
    values(k: Int, label: Text | None, amount: Float | None, paid: Bool | None):
        -9223372036854775808, "é's", -0.0, False
        9223372036854775807, None, 1.5, True
        1, "", None, None
        1, "", None, None
""",
        _contract() | {"sources": []},
    )
    path = tmp_path / "db"
    failure = _failed(_handle(query, path, parameters=None)).failure
    assert not path.exists()
    if importlib.util.find_spec("pyarrow") is None:
        # A table-free query still checks its result dependency before file I/O.
        assert (failure.code, failure.detail) == (
            "PIE-R2001",
            "dependency_missing",
        )
    _pyarrow()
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
        tuple((name, "int64", True) for name in ("q", "r", "z")),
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
        rev = row_number() window(order by amount + 1 desc)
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
        tuple(
            (name, "int64", name == "total") for name in ("id", "pos", "rev", "total")
        ),
    )


@NATIVE
def test_a_batch_answers_for_its_schema_as_the_pyarrow_batch_it_holds(
    filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    """D-L3R-1: `pyarrow.schema(batch)` asks the route's PyArrow RecordBatch for
    `__arrow_c_schema__`, which PyArrow 26 does not define (PIE-R4003
    BATCH_TRANSFER, cause AttributeError), while a requested schema is
    PyArrow's cast; the same on either implementation."""
    pa = _pyarrow()
    path = _database(tmp_path / "orders.db")
    handle = _handle(filtered_query, path)
    with handle as result:
        batch = next(result)
        schema = pa.schema(handle)
        if hasattr(pa.RecordBatch, "__arrow_c_schema__"):
            assert pa.schema(batch) == schema
        else:
            with pytest.raises(execution.HandleMisuse) as refused:
                pa.schema(batch)
            failure = refused.value.failure
            assert (failure.code, failure.detail, failure.cause) == (
                "PIE-R4003",
                None,
                "AttributeError",
            )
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

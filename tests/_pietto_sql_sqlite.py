"""A SQLite project and its contract (docs/spec/sqlite-project-v1.md): one
`sqlite.table("orders")` source of the four admitted field types, and a
contract that admits every tier 1 statement over it. Beside them, the SQLite
class of the native tests (docs/development.md, "SQLite target validation")
and the judge of the `sqlite_file` route's results."""

from __future__ import annotations

import copy
import itertools
import json
import re
import sqlite3
import subprocess
import sys
import textwrap
from collections.abc import Mapping, Sequence
from contextlib import closing
from dataclasses import dataclass
from itertools import count, product
from pathlib import Path
from typing import Any

import pytest


@dataclass(frozen=True, slots=True)
class SQLiteBuild:
    release: str
    source_id: str
    compile_options: tuple[str, ...]


# The support matrix's qualified SQLite build (D78.03): release, source id and
# compile options together. The product's own statement is pietto-sql's
# `QUALIFIED_SQLITE_BUILD`; this is the test's, as the crate test keeps its own.
QUALIFIED_SQLITE_BUILD = SQLiteBuild(
    release="3.53.2",
    source_id=(
        "2026-06-03 19:12:13 "
        "d6e03d8c777cfa2d35e3b60d8ec3e0187f3e9f99d8e2ee9cac695fd6fcdf1a24"
    ),
    compile_options=(
        "ATOMIC_INTRINSICS=1",
        "COMPILER=gcc-14.2.1 20250110 (Red Hat 14.2.1-11)",
        "DEFAULT_AUTOVACUUM",
        "DEFAULT_CACHE_SIZE=-2000",
        "DEFAULT_FILE_FORMAT=4",
        "DEFAULT_JOURNAL_SIZE_LIMIT=-1",
        "DEFAULT_MMAP_SIZE=0",
        "DEFAULT_PAGE_SIZE=4096",
        "DEFAULT_PCACHE_INITSZ=20",
        "DEFAULT_RECURSIVE_TRIGGERS",
        "DEFAULT_SECTOR_SIZE=4096",
        "DEFAULT_SYNCHRONOUS=2",
        "DEFAULT_WAL_AUTOCHECKPOINT=1000",
        "DEFAULT_WAL_SYNCHRONOUS=2",
        "DEFAULT_WORKER_THREADS=0",
        "DIRECT_OVERFLOW_READ",
        "ENABLE_DBSTAT_VTAB",
        "ENABLE_FTS3",
        "ENABLE_FTS3_PARENTHESIS",
        "ENABLE_FTS4",
        "ENABLE_FTS5",
        "ENABLE_GEOPOLY",
        "ENABLE_MATH_FUNCTIONS",
        "ENABLE_PERCENTILE",
        "ENABLE_RTREE",
        "MALLOC_SOFT_LIMIT=1024",
        "MAX_ATTACHED=10",
        "MAX_COLUMN=2000",
        "MAX_COMPOUND_SELECT=500",
        "MAX_DEFAULT_PAGE_SIZE=8192",
        "MAX_EXPR_DEPTH=1000",
        "MAX_FUNCTION_ARG=1000",
        "MAX_LENGTH=1000000000",
        "MAX_LIKE_PATTERN_LENGTH=50000",
        "MAX_MMAP_SIZE=0x7fff0000",
        "MAX_PAGE_COUNT=0xfffffffe",
        "MAX_PAGE_SIZE=65536",
        "MAX_SQL_LENGTH=1000000000",
        "MAX_TRIGGER_DEPTH=1000",
        "MAX_VARIABLE_NUMBER=32766",
        "MAX_VDBE_OP=250000000",
        "MAX_WORKER_THREADS=8",
        "MUTEX_PTHREADS",
        "SYSTEM_MALLOC",
        "TEMP_STORE=1",
        "THREADSAFE=1",
    ),
)

SQLITE_CLASS_VARIABLE = "PIETTO_SQLITE_CLASS"
SQLITE_CLASSES = ("hosted-refusal", "qualified", "report")


def observe(connection: sqlite3.Connection) -> SQLiteBuild:
    release, source_id = connection.execute(
        "SELECT sqlite_version(), sqlite_source_id()"
    ).fetchone()
    options = connection.execute("PRAGMA compile_options").fetchall()
    return SQLiteBuild(release, source_id, tuple(row[0] for row in options))


def refusal(observed: SQLiteBuild) -> str | None:
    """The first part of the identity that differs, or None when it is the
    measured build."""

    if observed.release != QUALIFIED_SQLITE_BUILD.release:
        return "SQLITE_BUILD_RELEASE"
    if observed.source_id != QUALIFIED_SQLITE_BUILD.source_id:
        return "SQLITE_BUILD_SOURCE"
    if observed.compile_options != QUALIFIED_SQLITE_BUILD.compile_options:
        return "SQLITE_BUILD_OPTIONS"
    return None


def sqlite_class(environ: Mapping[str, str], option: str | None) -> str:
    """The declared class; with none, hosted CI keeps the refusal and any
    other run reports. A class never qualifies a build."""

    declared = environ.get(SQLITE_CLASS_VARIABLE)
    if option is not None and declared is not None and declared != option:
        raise ValueError("PIETTO_SQLITE_CLASS_CONFLICT")
    value = option if option is not None else declared
    if value is None:
        return "hosted-refusal" if environ.get("GITHUB_ACTIONS") == "true" else "report"
    if value not in SQLITE_CLASSES:
        raise ValueError("PIETTO_SQLITE_CLASS_UNKNOWN")
    return value


def decide(category: str | None, declared: str) -> bool:
    """True when nothing differs; otherwise `hosted-refusal` keeps the
    asserted refusal (False), `qualified` fails and `report` skips with a
    counted line."""

    if category is None:
        return True
    if declared == "hosted-refusal":
        return False
    if declared == "qualified":
        pytest.fail(f"PIETTO_SQLITE_REQUIRED {category}", pytrace=False)
    pytest.skip(f"PIETTO_NOT_RUN sqlite-native {category}")


def qualified(observed: SQLiteBuild, declared: str) -> bool:
    return decide(refusal(observed), declared)


def result_facts(table: Any) -> tuple[list[tuple[str, str, bool]], list[Any]]:
    """What the judge reads of a PyArrow table: each column's name, type and
    nullability, and the rows as Python values."""
    return [(f.name, str(f.type), f.nullable) for f in table.schema], table.to_pylist()


def _typed(value: object) -> tuple[str, str]:
    # `True == 1`, `1.0 == 1` and `-0.0 == 0.0` in Python; a type and a repr
    # tell each pair apart.
    return type(value).__name__, repr(value)


def judge(
    columns: object,
    records: object,
    expected_columns: Sequence[tuple[str, str, bool]],
    expected_rows: Sequence[tuple[object, ...]],
    *,
    ordered: bool = True,
) -> None:
    """The `sqlite_file` route's result judge (lesson 72-4): the columns
    are exactly the expected names, Arrow types and nullability, and the
    records hold the expected rows value for value, each of the same Python
    type and zero sign, in order or, unordered, as a bag. It reads only what
    it is given and raises AssertionError at the first difference."""
    assert type(columns) is list and columns == list(expected_columns), columns
    labels = [name for name, _type, _nullable in expected_columns]
    assert type(records) is list, records
    assert all(type(r) is dict and list(r) == labels for r in records), records
    seen = [tuple(_typed(v) for v in r.values()) for r in records]
    wanted = [tuple(_typed(v) for v in row) for row in expected_rows]
    if not ordered:
        seen, wanted = sorted(seen), sorted(wanted)
    assert seen == wanted, (seen, wanted)


REPRESENTATIONS = {
    "Int": {
        "storage": {"kind": "sqlite_integer"},
        "domain": {"kind": "int_range", "min": str(-(2**63)), "max": str(2**63 - 1)},
    },
    "Text": {
        "storage": {"kind": "sqlite_text"},
        "domain": {
            "kind": "text",
            "max_characters": 100,
            "encoding": "UTF-8",
            "collation": "BINARY",
            "padding": "NO PAD",
        },
    },
    "Bool": {"storage": {"kind": "sqlite_bool01"}, "domain": {"kind": "bool01"}},
    "Date": {"storage": {"kind": "sqlite_date_text"}, "domain": {"kind": "date"}},
    "Timestamp": {
        "storage": {"kind": "sqlite_timestamp_text_us"},
        "domain": {"kind": "timestamp"},
    },
    "Instant": {
        "storage": {"kind": "sqlite_instant_text_us"},
        "domain": {"kind": "instant"},
    },
    "Bytes": {"storage": {"kind": "sqlite_blob"}, "domain": {"kind": "bytes"}},
    "UUID": {
        "storage": {"kind": "sqlite_uuid_blob"},
        "domain": {"kind": "uuid", "encoding": "standard_bytes"},
    },
    "Float": {
        "storage": {"kind": "sqlite_real"},
        "domain": {"kind": "finite_float", "format": "binary64"},
    },
}
BLOB_FIELDS = (("id", "Int", False), ("x", "Bytes", True), ("y", "Bytes", False))
BLOB_HEADER = """shape Content:
    id: Int
    x: Bytes | None
    y: Bytes

source orders: Content = sqlite.table("orders")
"""
BLOB_QUERY = """query q:
    from orders
    select:
        x
        equal = x == y
        different = x != y
        missing = x is None
        present = x is not None
    order by id
"""
BLOB_SCHEMA = "CREATE TABLE orders(id INTEGER NOT NULL, x BLOB, y BLOB NOT NULL) STRICT"
BLOB_ROWS = (
    (1, b"\x00\xff", b"\x00\xff"),
    (2, b"", b"\x00"),
    (3, None, b""),
    (4, b"A", b"a"),
)
BLOB_EXPECTED = (
    (b"\x00\xff", True, False, False, True),
    (b"", False, True, False, True),
    (None, None, None, True, False),
    (b"A", False, True, False, True),
)
UUID_FIELDS = (("id", "Int", False), ("u", "UUID", True))
UUID_HEADER = """shape Entry:
    id: Int
    u: UUID | None

source orders: Entry = sqlite.table("orders")
"""
UUID_QUERY = """query result(p: UUID | None):
    from orders
    where id > 0
    select:
        u
        bound = p
        equal = u == p
        different = p != u
        missing = u is None
        absent = p is None
    order by id
"""
FIELDS = (
    ("id", "Int", False),
    ("amount", "Int", False),
    ("note", "Text", True),
    ("ok", "Bool", False),
    ("price", "Float", False),
)
HEADER = """shape Order:
    id: Int
    amount: Int
    note: Text | None
    ok: Bool
    price: Float
    id_key = unique(id)
source orders: Order = sqlite.table("orders")
"""
PROJECTION = """table result:
    from orders
    select:
        id
        note
"""
PROJECTION_SQL = (
    "SELECT `s0`.`id` AS `id`, `s0`.`note` AS `note` FROM `main`.`orders` AS `s0`"
)


# `Decimal` fields: value * 10^scale, canonical text or REAL in the file.
MONEY_HEADER = """shape Line:
    id: Int
    price: Decimal(12, 2)
    rate: Decimal(5, 4) | None
    qty: Decimal(6, 0)
    id_key = unique(id)

source orders: Line = sqlite.table("orders")
"""
MONEY_FIELDS = (("price", 12, 2, False), ("rate", 5, 4, True), ("qty", 6, 0, False))
MONEY_DECLARED = {"integer": "INTEGER", "text": "TEXT", "real": "REAL"}


def decimal_representation(
    storage: str, precision: int, scale: int, nullable: bool = False, **bounds: str
) -> dict[str, Any]:
    """A `Decimal(precision, scale)` field in `sqlite_decimal_<storage>`."""
    digits = {"kind": "decimal", "precision": precision, "scale": scale}
    return {
        "storage": {"kind": f"sqlite_decimal_{storage}"},
        "nullable": nullable,
        "domain": digits | bounds,
    }


# A second source for JOINs (S13a), keyed by its `id`.
CUSTOMER_FIELDS = (
    ("id", "Int", False),
    ("name", "Text", False),
    ("vip", "Bool", True),
    ("rate", "Float", False),
)
JOINED_HEADER = (
    HEADER
    + """
shape Customer:
    id: Int
    name: Text
    vip: Bool | None
    rate: Float
    customer_key = unique(id)

source customers: Customer = sqlite.table("customers")
"""
)


def statement(name: str, value: object) -> dict[str, object]:
    return {"key": name, "scope": "statement", "value": value}


def source_entry(
    name: str = "orders", fields: tuple[tuple[str, str, bool], ...] = FIELDS
) -> dict[str, Any]:
    return {
        "selector": {"module": "main.pietto", "kind": "source", "name": name},
        "relation": {"namespace": "main", "name": name},
        "scan": "relation_rows",
        "fields": [
            {
                "ordinal": i,
                "name": field,
                "column": field,
                "representation": copy.deepcopy(REPRESENTATIONS[kind])
                | {"nullable": nullable},
            }
            for i, (field, kind, nullable) in enumerate(fields)
        ],
        "premises": [
            {"key": key, "scope": "source", "value": True}
            for key in ("row_domain_matches", "read_only_object")
        ],
    }


def contract(*sources: dict[str, Any]) -> dict[str, Any]:
    return {
        "format": "pietto.emission-contract.v1",
        "target": {"family": "sqlite", "release": "3.53.2"},
        "sources": list(sources) or [source_entry()],
        "environment": [
            statement("client_encoding", "UTF-8"),
            statement("operator_environment", "builtin_only"),
            statement("parameter_protocol", "sqlite_prepared"),
        ],
    }


def money_contract(storage: str = "integer") -> dict[str, Any]:
    """The contract of MONEY_HEADER's source, each `Decimal` in one storage."""
    entry = source_entry(fields=(("id", "Int", False),))
    for ordinal, (name, precision, scale, nullable) in enumerate(MONEY_FIELDS, 1):
        kept = decimal_representation(storage, precision, scale, nullable)
        entry["fields"].append(
            {"ordinal": ordinal, "name": name, "column": name, "representation": kept}
        )
    return contract(entry)


def joined_contract(*, customers: bool = True) -> dict[str, Any]:
    """The contract of both sources, or of `orders` alone."""
    entries = [source_entry()]
    if customers:
        entries.append(source_entry("customers", CUSTOMER_FIELDS))
    return contract(*entries)


SORTED = "query early:\n    from orders\n    select id, amount, spare = amount if amount > 1 else None\n"
SORTED_BY_ID = f"{SORTED}    order by id\n    limit 5\n"
_SETS = (
    "query low:\n    from orders\n    where id < 5\n    select id, amount\n\n"
    "query high:\n    from orders\n    where id > 2\n    select id, amount\n\n"
)
_LAST = "\nquery result:\n    from early\n    group by id\n    select id, n = count()\n"
# Programs whose last query groups what an earlier one sorts, whether SQLite 3.53.1 would keep the
# order of the earlier one, so that the SQL holds a `+`, and the rows over SORTED_ROWS.
SORTED_GROUPS: tuple[tuple[str, bool, list[tuple[Any, ...]]], ...] = (
    (
        f"{SORTED_BY_ID}{_LAST}    order by id desc\n    limit 2\n",
        True,
        [(5, 1), (4, 1)],
    ),
    # One key of two, and the place of `None` alone.
    (
        f"{SORTED}    order by amount asc nulls first, id\n    limit 5\n"
        "\nquery result:\n    from early\n    group by amount, id\n    select amount, id, n = count()\n"
        "    order by amount asc nulls first, id desc\n",
        True,
        [(1, 5, 1), (1, 2, 1), (2, 6, 1), (2, 3, 1), (3, 1, 1)],
    ),
    (
        f"{SORTED}    order by spare, id\n    limit 5\n"
        "\nquery result:\n    from early\n    group by spare\n"
        "    select spare, n = count()\n    order by spare asc nulls first\n",
        True,
        [(None, 1), (2, 2), (3, 2)],
    ),
    # SQLite keeps an ORDER BY without a LIMIT for a sum, and that of a relation with groups.
    (
        f"{SORTED}    order by amount\n"
        "\nquery result:\n    from early\n    group by amount\n"
        "    select amount, t = sum(id)\n    order by amount desc\n",
        True,
        [(3, 5), (2, 9), (1, 7)],
    ),
    (
        "query early:\n    from orders\n    group by id, amount\n"
        "    select id, amount, n = count()\n    order by amount\n"
        "\nquery result:\n    from early\n    group by amount\n"
        "    select amount, n = count()\n    order by amount desc\n",
        True,
        [(3, 2), (2, 2), (1, 2)],
    ),
    # Through a query between them, by another name, and beside a JOIN.
    (
        f"{SORTED_BY_ID}\nquery middle:\n    from early\n    where id > 1\n    select other = id\n"
        "\nquery result:\n    from orders\n"
        "    inner join middle on middle.other == orders.amount\n    group by middle.other\n"
        "    select last = middle.other, n = count()\n    order by last desc\n    limit 1\n",
        True,
        [(3, 2)],
    ),
    (
        f"{SORTED_BY_ID}\nquery result:\n    from early\n"
        "    left join orders on orders.id == early.amount\n    group by early.id\n"
        "    select id = early.id, n = count(orders.id)\n    order by id desc\n    limit 2\n",
        True,
        [(5, 1), (4, 1)],
    ),
    # Through a query with a FULL JOIN, of which the `where` makes a LEFT JOIN, and which SQLite writes
    # into the last one too: with an ORDER BY of its own there, and with a JOIN here.
    (
        f"{SORTED_BY_ID}\nquery middle:\n    from early\n"
        "    full join orders on orders.id == early.id\n    select key = early.id\n    order by key\n"
        "\nquery result:\n    from middle\n    where key > 0\n    group by key\n"
        "    select key, n = count()\n    order by key desc\n    limit 2\n",
        True,
        [(5, 1), (4, 1)],
    ),
    (
        f"{SORTED_BY_ID}\nquery middle:\n    from early\n"
        "    full join orders on orders.id == early.id\n    select id = early.id\n"
        "\nquery result:\n    from middle\n    left join orders on orders.id == middle.id\n"
        "    where middle.id > 0\n    group by middle.id\n"
        "    select id = middle.id, n = count()\n    order by id desc\n    limit 2\n",
        True,
        [(5, 1), (4, 1)],
    ),
    # Two names of one column, so that another list of keys is the same one to SQLite.
    (
        "query early:\n    from orders\n    let again = id\n    select id\n"
        "    order by id, again\n    limit 5\n"
        "\nquery middle:\n    from early\n    select one = id, other = id\n    order by one\n"
        "\nquery result:\n    from middle\n    group by one, other\n    select one, other, n = count()\n"
        "    order by other desc, one desc\n    limit 2\n",
        True,
        [(5, 5, 1), (4, 4, 1)],
    ),
    # SQLite also keeps the ORDER BY of a relation that it computes once for two reads.
    (
        f"{SORTED}    order by id\n\nquery result:\n    from early\n"
        "    where any(o.id == early.id for o in early)\n    group by id\n"
        "    select id, n = count()\n    order by id desc\n    limit 2\n",
        True,
        [(6, 1), (5, 1)],
    ),
    # SQLite sorts what a set operation compares by itself, also below another query and beside a JOIN.
    (
        f"{_SETS}table both:\n    union distinct low, high\n"
        "\nquery result:\n    from both\n    group by id\n    select id, n = count()\n"
        "    order by id desc\n    limit 2\n",
        True,
        [(6, 1), (5, 1)],
    ),
    (
        f"{_SETS}table both:\n    intersect distinct low, high\n"
        "\nquery middle:\n    from both\n    where id > 2\n    select id, other = amount\n    order by id\n"
        "\nquery result:\n    from middle\n    group by id, other\n    select other, id, n = count()\n"
        "    order by id desc, other asc nulls first\n",
        True,
        [(3, 4, 1), (2, 3, 1)],
    ),
    (
        f"{_SETS}table both:\n    except all high, low\n"
        "\nquery result:\n    from both\n    left join orders on orders.id == both.id\n"
        "    group by both.id\n    select id = both.id, n = sum(orders.amount)\n    order by id desc\n",
        True,
        [(6, 2), (5, 1)],
    ),
    # Nothing is lost in the same order, where a NULLS word or fewer keys make SQLite sort, and where it
    # drops the ORDER BY of the earlier query, so that an index can give the groups.
    (
        f"{SORTED}    order by id desc\n    limit 5\n{_LAST}    order by id desc\n    limit 2\n",
        False,
        [(6, 1), (5, 1)],
    ),
    (
        f"{SORTED}    order by id desc\n    limit 5\n{_LAST}    order by id\n    limit 2\n",
        False,
        [(2, 1), (3, 1)],
    ),
    (
        f"{SORTED}    order by amount, id\n    limit 5\n"
        "\nquery result:\n    from early\n    group by amount, id\n    select amount, id, n = count()\n"
        "    order by id desc\n    limit 2\n",
        False,
        [(2, 6, 1), (1, 5, 1)],
    ),
    (
        f"{SORTED}    order by id\n{_LAST}    order by id desc\n    limit 2\n",
        False,
        [(6, 1), (5, 1)],
    ),
    (
        f"{_SETS}table both:\n    union distinct low, high\n"
        "\nquery result:\n    from both\n    group by id\n    select id, n = count()\n"
        "    order by id\n    limit 2\n",
        False,
        [(1, 1), (2, 1)],
    ),
    (
        f"{_SETS}table both:\n    union all low, high\n"
        "\nquery result:\n    from both\n    group by id\n    select id, n = count()\n"
        "    order by id desc\n    limit 3\n",
        False,
        [(6, 1), (5, 1), (4, 2)],
    ),
)
SORTED_ROWS = [(i, amount) for i, amount in enumerate((3, 1, 2, 3, 1, 2), 1)]


def judge_sorted_groups(
    sql: str, marked: bool, expected: list[tuple[Any, ...]]
) -> None:
    """Whether `sql` has one `+` where it needs it, and gives the rows, which it needs it for."""
    assert sql.count("+`") == marked, sql
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE orders (id INTEGER, amount INTEGER)")
        connection.executemany("INSERT INTO orders VALUES (?, ?)", SORTED_ROWS)
        assert connection.execute(sql).fetchall() == expected
        if marked and sqlite3.sqlite_version == QUALIFIED_SQLITE_BUILD.release:
            plain = connection.execute(sql.replace("+`", "`")).fetchall()
            assert plain != expected, "SQLite no longer needs the `+`"


# Programs with a DISTINCT and an ORDER BY, the words of the SQL behind which a `+` or a CAST keeps
# SQLite 3.53.1 from losing rows, and the rows over the table of `judge_distinct`.
NULLS_HEADER = """shape Order:
    id: Int
    amount: Int | None
    note: Text | None
    price: Float | None
    shop: Int
    id_key = unique(id)
source orders: Order = sqlite.table("orders")
"""
NULLS_FIELDS = (
    ("id", "Int", False),
    ("amount", "Int", True),
    ("note", "Text", True),
    ("price", "Float", True),
    ("shop", "Int", False),
)
_AMOUNTS = "query result:\n    from orders\n    select distinct amount\n"
_PAIRS = [(n, a) for n in ("a", "b", None) for a in (1, 2, None)]
DISTINCT_NULLS: tuple[tuple[str, tuple[str, ...], list[tuple[Any, ...]]], ...] = (
    (f"{_AMOUNTS}    order by amount\n", ("BY",), [(1,), (2,), (None,)]),
    (
        f"{_AMOUNTS}    order by amount desc nulls first\n",
        ("BY",),
        [(None,), (2,), (1,)],
    ),
    # SQLite reads the index in the order of the query, and loses nothing.
    (
        f"{_AMOUNTS}    order by amount asc nulls first\n",
        (),
        [(None,), (1,), (2,)],
    ),
    (f"{_AMOUNTS}    order by amount desc\n", (), [(2,), (1,), (None,)]),
    # A small limit takes the first rows from the index, a large one seldom ends the read.
    (
        f"{_AMOUNTS}    order by amount\n    limit 3\n",
        ("DISTINCT",),
        [(1,), (2,), (None,)],
    ),
    (
        f"{_AMOUNTS}    order by amount desc nulls first\n    limit 2\n",
        ("DISTINCT",),
        [(None,), (2,)],
    ),
    (
        f"{_AMOUNTS}    order by amount\n    limit 1001\n",
        ("BY",),
        [(1,), (2,), (None,)],
    ),
    (
        "query result:\n    from orders\n    select distinct kind = note, amount\n"
        "    order by kind, amount\n",
        ("BY", ","),
        _PAIRS,
    ),
    # The `where` fixes the first field of the index.
    (
        "query result:\n    from orders\n    where shop == 2\n"
        "    select distinct shop, amount\n    order by shop, amount\n",
        (",",),
        [(2, 1), (2, 2), (2, None)],
    ),
    (
        "query result:\n    let few:\n        from orders\n        select distinct amount\n"
        "        order by amount desc nulls first\n        limit 2\n"
        "    from few\n    select rows = count(), amounts = count(amount)\n",
        ("DISTINCT",),
        [(2, 1)],
    ),
    # The output of a `Float` adds 0, and a shop is never `None`.
    (
        _AMOUNTS.replace("amount", "price") + "    order by price\n",
        (),
        [(0.5,), (1.5,), (None,)],
    ),
    (_AMOUNTS.replace("amount", "shop") + "    order by shop\n", (), [(1,), (2,)]),
)
# A project alone has these: SQLite moves the ORDER BY of a relation into the DISTINCT that reads it,
# knows an index of an expression, and after a unique field of a JOIN reads one for the next key.
_EARLY = (
    "query early:\n    from orders\n    select note, amount\n    order by amount\n\n"
)
DISTINCT_NULLS_OF_RELATIONS: tuple[
    tuple[str, tuple[str, ...], list[tuple[Any, ...]]], ...
] = (
    (
        f"{_EARLY}query result:\n    from early\n    select distinct amount\n",
        ("BY",),
        [(1,), (2,), (None,)],
    ),
    (
        _AMOUNTS.replace("amount", "more = amount + 1") + "    order by more\n",
        ("BY",),
        [(2,), (3,), (None,)],
    ),
    (
        f'{_EARLY}table middle:\n    from early\n    let first = note != "b"\n'
        "    select shown = amount, first\n\n"
        "query result:\n    from middle\n    where first\n    select distinct shown\n",
        ("BY",),
        [(1,), (2,), (None,)],
    ),
    (
        "query shops:\n    from orders\n    where id == 2\n    select id\n\n"
        "query result:\n    from orders\n    inner join shops on shops.id == orders.shop\n"
        "    select distinct first = shops.id, last = orders.amount\n"
        "    order by first, last\n",
        (",",),
        [(2, 1), (2, 2), (2, None)],
    ),
)


def judge_distinct(
    sql: str, marked: tuple[str, ...], expected: list[tuple[Any, ...]]
) -> None:
    """Whether `sql` has a `+` or a CAST behind each word of `marked` alone, and gives the rows, which
    it needs them for, over a table with indexes, 12 rows of each value and figures of ANALYZE."""
    sql = " ".join(sql.split())
    assert re.findall(r"(\w+|,) (?:CAST\(|\+)`", sql) == list(marked), sql
    values = itertools.product((None, 1, 2), (None, "a", "b"), (None, 0.5, 1.5), (1, 2))
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, amount INTEGER, note TEXT, price REAL,"
            " shop INTEGER NOT NULL)"
        )
        connection.executemany(
            "INSERT INTO orders (amount, note, price, shop) VALUES (?, ?, ?, ?)",
            [row for row in values for _ in range(4)],
        )
        for name in ("amount", "amount + 1", "note, amount", "shop, amount", "price"):
            connection.execute(f"CREATE INDEX [{name}] ON orders ({name})")
        connection.execute("ANALYZE")
        assert connection.execute(sql).fetchall() == expected
        if not marked or "DISTINCT" in marked:
            plan = connection.execute(f"EXPLAIN QUERY PLAN {sql}").fetchall()
            assert not any("ORDER BY" in step[3] for step in plan), plan
        if marked and sqlite3.sqlite_version == QUALIFIED_SQLITE_BUILD.release:
            plain = re.sub(r"CAST\((`\S+`) AS INTEGER\)", r"\1", sql).replace("+`", "`")
            assert connection.execute(plain).fetchall() != expected, plain


# Outer JOINs whose rows an index can give by an equality and then by a list of values, how often
# the SQL writes a value that can be `None` as another, and the rows over the table of `judge_listed`.
WANTED_HEADER = """shape Order:
    id: Int
    amount: Int | None
    wanted: Int | None
    shop: Int
    id_key = unique(id)
source orders: Order = sqlite.table("orders")
source stock: Order = sqlite.table("stock")
"""


def wanted_source(name: str, kind: str = "Int") -> dict[str, Any]:
    """The contract's entry of `orders` or `stock`."""
    kinds = ("Int", kind, kind, "Int")
    names = ("id", "amount", "wanted", "shop")
    nullable = (False, True, True, False)
    return source_entry(name, tuple(zip(names, kinds, nullable, strict=True)))


_WANTED = [(1, None), (2, None), (3, 3)]


def _wanted(on: str, kind: str = "left", before: str = "", where: str = "") -> str:
    """The orders with what `on` finds in the stock, or in the table that `before` makes of it."""
    other = "few" if before else "stock"
    return (
        f"{before}query result:\n    from orders\n"
        f"    {kind} join {other} on {on.replace('stock', other)}\n{where}"
        f"    select first = orders.id, second = {other}.id\n"
    )


_EQUAL = "stock.amount == orders.wanted"
_LISTED = f"{_EQUAL} and stock.shop in (1, 2)"
_FEW = "query few:\n    from stock\n    where shop in (1, 2)\n    select id, amount\n\n"
LISTED_JOINS: tuple[tuple[str, int, list[tuple[Any, ...]]], ...] = (
    (_wanted(_LISTED), True, _WANTED),
    (_wanted(f"(stock.shop == 1 or stock.shop == 2) and {_EQUAL}"), True, _WANTED),
    (
        _wanted("orders.wanted - 1 == stock.amount and stock.shop in (1, 2)"),
        True,
        [(1, None), (2, None), (3, None)],
    ),
    # The list of a relation that SQLite writes into the JOIN.
    (_wanted(_EQUAL, before=_FEW), True, _WANTED),
    # A `None` in a list does the same for the list behind it.
    (
        _wanted("stock.amount in (orders.wanted) and stock.shop in (1, 2)"),
        True,
        _WANTED,
    ),
    # SQLite makes a list of an `or` of `==` too.
    (
        _wanted(
            "(stock.amount == orders.wanted or stock.amount == orders.amount)"
            " and stock.shop in (1, 2)"
        ),
        2,
        _WANTED,
    ),
    # It reads a list of one constant as `==`.
    (
        _wanted(
            "stock.id == orders.id and stock.shop in (1, 2)"
            " and (stock.amount in (4,) or stock.amount == orders.wanted)"
        ),
        True,
        _WANTED,
    ),
    # A constant in it can be `None` too.
    *(
        (
            _wanted(
                "stock.id == orders.id and stock.shop in (1, 2)"
                f" and (stock.amount == 4 or stock.amount {none})"
            ),
            True,
            _WANTED,
        )
        for none in ("== nullif(9, 9)", "in (nullif(9, 9),)")
    ),
    # The sides of an `or` in parentheses stand in the same list.
    (
        _wanted(
            "stock.id == orders.id and stock.shop in (1, 2)"
            " and (stock.amount == 4 or (stock.amount == 7 or stock.amount == orders.wanted))"
        ),
        True,
        _WANTED,
    ),
    (
        _wanted(
            "stock.id == orders.id and stock.amount in (4, None) and stock.shop in (1, 2)"
        ),
        True,
        _WANTED,
    ),
    (
        _wanted(
            "stock.id == orders.id",
            before=_FEW.replace("shop in", "amount in (4, None) and shop in"),
        ),
        True,
        _WANTED,
    ),
    (
        _wanted(
            "stock.id == orders.id",
            before=_FEW.replace(
                "shop in", "(amount == 7 or amount == nullif(9, 9)) and shop in"
            ),
        ),
        True,
        [(1, None), (2, None), (3, None)],
    ),
    # A `not in` with a `None` finds no row, in an `or` either.
    (
        _wanted(
            "stock.amount not in (orders.wanted, 9) and stock.id > 1 or stock.id == 77"
        ),
        False,
        [(1, 3), (2, None), (3, None)],
    ),
    # The `where` leaves out each order without a partner, so that JOIN is an INNER one.
    (_wanted(_LISTED, where="    where stock.id > 0\n"), False, [(3, 3)]),
    # Without a list, and with a value that is never `None`, SQLite is right.
    (_wanted(_EQUAL), False, _WANTED),
    # An `any(...)` has no row without a partner, and a COALESCE would leave its fields no index.
    (
        _wanted(
            "any(o.wanted == stock.amount and (o.amount == stock.amount or o.wanted == 9)"
            " for o in orders) and stock.id == orders.id and stock.shop in (1, 2)"
            " and stock.amount in (4, 9)"
        ),
        False,
        _WANTED,
    ),
    # A comparison with `None` within a `not` finds nothing, and one with an empty blob would.
    (
        _wanted(f"not ({_EQUAL}) and stock.shop in (1, 2)"),
        False,
        [(1, 3), (2, None), (3, None)],
    ),
    (
        _wanted(f"({_EQUAL}) in (False,) and stock.shop in (1, 2)"),
        False,
        [(1, 3), (2, None), (3, None)],
    ),
    (
        _wanted("stock.amount == orders.shop and stock.shop in (1, 2)"),
        False,
        [(1, None), (2, None), (3, None)],
    ),
    # A table that gives a constant for some orders and `None` for another one.
    (
        "query named:\n    from orders\n    where id > 3\n    select id, wanted = 9\n\n"
        "query others:\n    from orders\n    where id <= 3\n    select id, wanted\n\n"
        "query every:\n    union all named, others\n\n"
        "query result:\n    from every\n"
        "    left join stock on stock.amount == every.wanted and stock.shop in (1, 2)\n"
        "    select first = every.id, second = stock.id\n",
        True,
        _WANTED,
    ),
)
# These are for projects alone. The parameter is `None`.
LISTED_IN_PROJECTS = (
    (_wanted(_LISTED, "full"), True, [*_WANTED, (None, 1), (None, 2)]),
    *(
        (
            _wanted(
                f"stock.id == 2 and ({test} or {_EQUAL}) and stock.shop in (1, 2)"
            ).replace("result:", "result(p: Int | None):"),
            2,
            [(1, None), (2, None), (3, None)],
        )
        for test in ("stock.amount == p", "stock.amount in (p,)")
    ),
    # The first side holds for the third order, whose product would leave signed 64 bits.
    (
        _wanted(
            "stock.id == orders.id and stock.shop in (1, 2)"
            f" and ({_EQUAL} or stock.amount == orders.amount * 4611686018427387904)"
        ),
        False,
        _WANTED,
    ),
    # The `where` of a table that the JOIN reads counts too, with a value of another one that is `None`.
    (
        _wanted(
            "stock.id == orders.id",
            before="query last:\n    from orders\n    where shop == 2\n    select id, amount\n"
            "    order by id\n    limit 1\n\n"
            + _FEW.replace(
                "shop in", "(amount == 7 or amount == scalar last.amount) and shop in"
            ),
        ),
        True,
        [(1, None), (2, None), (3, None)],
    ),
)


# How `judge_listed` keeps each type of an amount, and the values that stand there for 4 and 9.
WANTED_KINDS: dict[str, tuple[str, dict[int | None, Any]]] = {
    "Int": ("INTEGER", {}),
    "Text": ("TEXT", {4: "", 9: "z"}),
    "Bytes": ("BLOB", {4: b"", 9: b"z"}),
}


def judge_listed(
    sql: str, filled: int, expected: list[tuple[Any, ...]], kind: str = "Int"
) -> None:
    """Whether `sql` compares a value that is never NULL where it needs one, and gives the rows, which
    it needs it for. The first order leaves the search of the index at the first shop."""
    column, values = WANTED_KINDS[kind]
    given = (None,) * sql.count("?1")
    assert sql.count("''") == filled, sql
    with closing(sqlite3.connect(":memory:")) as connection:
        for table in ("orders", "stock"):
            connection.execute(
                f"CREATE TABLE {table} (id INTEGER, amount {column}, wanted {column},"
                " shop INTEGER NOT NULL)"
            )
            connection.executemany(
                f"INSERT INTO {table} VALUES (?, ?, ?, ?)",
                [
                    (n, values.get(amount, amount), values.get(wanted, wanted), shop)
                    for n, amount, wanted, shop in (
                        (1, None, 9, 1),
                        (2, None, None, 2),
                        (3, 4, 4, 2),
                    )
                ],
            )
        connection.execute("CREATE INDEX amounts ON stock (amount, shop)")
        connection.execute("CREATE INDEX counts ON stock (id, amount DESC, shop)")
        assert sorted(connection.execute(sql, given).fetchall(), key=repr) == expected
        if filled and sqlite3.sqlite_version == QUALIFIED_SQLITE_BUILD.release:
            plain = re.sub(r"COALESCE\((.+?), x?''\)", r"\1", sql).replace("''", "NULL")
            rows = connection.execute(plain, given).fetchall()
            assert sorted(rows, key=repr) != expected, plain


# Behind a JOIN with an `or`, queries that ask for the rows of `late` without a partner, and these.
_LATE = """    from orders
    let late = orders
    let more = orders
    inner join stock on orders.amount == stock.amount or orders.wanted == stock.wanted
    {kind} join late on late.id == orders.shop
"""
_MARKED = "table marked:\n    from orders\n    select id, mark = 2, shop\n\n"


def _late(test: str, more: str = "") -> str:
    """The rows for which `test` holds, beside the row that `more` has for each."""
    join = f"    inner join {more} on {more}.id == late.id\n" if more else ""
    return f"query result:\n{_LATE}{join}    where {test}\n    select late.id\n"


def _joined(outputs: str, reader: str) -> str:
    """The same with the outputs in a table, over which `reader` has the test."""
    return (
        f"table joined:\n{_LATE}{outputs}\n"
        f"query result:\n    from joined\n    where {reader}\n    select id\n"
    )


FORGETFUL: dict[str, tuple[str, list[tuple[int, ...]]]] = {
    "where": (_late("orders.shop is None"), [(3,)]),
    "where with an or": (
        _late("orders.shop is None or orders.shop == 1"),
        [(1,), (3,)],
    ),
    "having": (
        f"query result:\n{_LATE}    group by late.id, orders.shop\n"
        "    select id = late.id, n = count()\n    having orders.shop is None\n",
        [(3, 1)],
    ),
    "a table": (
        _joined("    select id = late.id, shop = orders.shop\n", "shop is None"),
        [(3,)],
    ),
    # SQLite makes a JOIN of the `any(...)`.
    "any": (
        _late("any(o.id == late.id and orders.shop is None for o in orders)"),
        [(3,)],
    ),
    "any before a join": (
        f"query result:\n{_LATE}"
        "    where any(o.id == late.id and orders.shop is None for o in orders)\n"
        "    inner join more on more.id == late.id\n    select late.id\n",
        [(3,)],
    ),
    "a table and an any": (
        _joined(
            "    select id = late.id, shop = orders.shop\n",
            "any(o.id == joined.id and joined.shop is None for o in orders)",
        ),
        [(3,)],
    ),
    # It leaves out a side of an `or` that it can decide by itself.
    "or with a field that is never None": (
        _late("orders.shop is None or late.id is None"),
        [(3,)],
    ),
    "or with a constant of a table": (
        _MARKED + _late("orders.shop is None or marked.mark == 1", "marked"),
        [(3,)],
    ),
    "or in an on": (
        f"table joined:\n{_LATE}    select id = late.id, shop = orders.shop\n\n"
        "query result:\n    from orders\n    inner join joined on joined.id == orders.id"
        " and (joined.shop is None or orders.id is None)\n    select orders.id\n",
        [(3,)],
    ),
    # It writes the constant that one test gives a field into the others.
    "or with a constant": (
        _late("late.shop == 1 and (orders.shop is None or late.shop == 2)"),
        [(3,)],
    ),
    "constant": (
        _late("late.shop == 1 and late.shop == coalesce(orders.amount, 1)"),
        [(3,)],
    ),
    "constant of a later input": (
        _late("more.shop == 1 and more.shop == coalesce(orders.amount, 1)", "more"),
        [(3,)],
    ),
    "constant below a later input": (
        _MARKED.replace("    select", "    where shop == 1\n    select")
        + _late("marked.shop == coalesce(orders.amount, 1)", "marked"),
        [(3,)],
    ),
    "constant by another one": (
        _late(
            "late.shop == 1 and more.shop == late.shop + 0"
            " and more.shop == coalesce(orders.amount, 1)",
            "more",
        ),
        [(3,)],
    ),
    "value of a constant": (
        "table named:\n    from orders\n    where shop == 1\n"
        "    select id, name = 7 if shop == 2 else None\n\n"
        + _late("same_value(orders.shop, named.name)", "named"),
        [(3,)],
    ),
    "value beside a False": (
        _late("same_value(orders.shop, 7 if late.shop == 2 and False else None)"),
        [(3,)],
    ),
    "constant of a reader": (
        _joined(
            "    where late.shop == coalesce(orders.amount, 1)\n"
            "    select id = late.id, shop = late.shop\n",
            "shop == 1",
        ),
        [(3,)],
    ),
}


# A query that joins such a table by a constant of it.
CONSTANT_OUTPUT = (
    f"table joined:\n{_LATE}    select id = late.id, sought = 10\n\n"
    "query result:\n    from joined\n    inner join stock on stock.amount == joined.sought\n"
    "    select joined.id, found = stock.id\n"
)


def judge_constant_output(sql: str) -> None:
    """Whether `sql` gives the rows, that without a partner too, and leaves the JOIN its index: it needs
    no `+`, for the constant is one value for all rows."""
    judge_forgetful(sql, [(1, 1), (2, 1), (3, 1)], needed=False)
    assert "+(" not in sql, sql


def judge_forgetful(sql: str, expected: list[tuple[int, ...]], needed: bool) -> None:
    """Whether `sql` gives the rows where indexes serve both sides of the `or`. Without the `+`, and with
    its constants in the plain form, it does not where that is `needed`."""
    rows = {
        "orders": [(1, 10, None, 1), (2, None, 7, 2), (3, None, None, 1)],
        "stock": [(1, 10, None, 0), (2, 11, 7, 0)],
    }
    with closing(sqlite3.connect(":memory:")) as connection:
        for table, values in rows.items():
            connection.execute(
                f"CREATE TABLE {table} (id INTEGER NOT NULL, amount INTEGER, wanted INTEGER,"
                " shop INTEGER)"
            )
            connection.executemany(f"INSERT INTO {table} VALUES (?, ?, ?, ?)", values)
        connection.execute("CREATE INDEX amounts ON stock (amount)")
        connection.execute("CREATE INDEX wants ON stock (wanted)")
        given = (None,) * sql.count("?1")
        assert sorted(connection.execute(sql, given).fetchall()) == expected, sql
        if needed and sqlite3.sqlite_version == QUALIFIED_SQLITE_BUILD.release:
            plain = in_plain_form(sql.replace("+(", "("))
            plain_rows = connection.execute(plain, given).fetchall()
            assert sorted(plain_rows) != expected, "SQLite needs no guard"


# Queries over three tables of people. SQLite writes the constant of a test into the others that read the
# same column. With an index on a call or a calculation over that column, it could then read the value of
# the index before it has found the row.
CALLED_FIELDS = (
    ("id", "Int", False),
    ("name", "Text", True),
    ("mail", "Text", True),
    ("age", "Int", True),
    ("points", "Int", True),
    ("born", "Date", True),
    ("active", "Bool", True),
    ("height", "Float", True),
)
CALLED_TABLES = ("guests", "staff", "members")
CALLED_HEADER = (
    "shape Person:\n"
    + "".join(
        f"    {name}: {kind}{' | None' if null else ''}\n"
        for name, kind, null in CALLED_FIELDS
    )
    + "    person_key = unique(id)\n"
    + "".join(
        f'source {name}: Person = sqlite.table("{name}")\n' for name in CALLED_TABLES
    )
)


def _asks(body: str, before: str = "") -> str:
    """The last query of a file, whose clauses are the lines of `body`, behind other tables."""
    return f"{before}query result:\n{textwrap.indent(body, '    ')}\n"


_BOTH = "select a = guests.id, b = staff.id"
_LOW = "lower(staff.name) == guests.mail"
_X = 'staff.name == "X"'
_CROSS = "from guests\ncross join staff\n"
_PAIRS = (
    "table pairs:\n    from guests\n    cross join staff\n"
    "    select b = staff.id, staff.name, guests.mail\n\n"
)


def _pairs(test: str, outputs: str, distinct: str = "") -> str:
    """A table of the guests and the staff for which `test` holds."""
    return (
        f"table pairs:\n    from guests\n    cross join staff\n    where {test}\n"
        f"    select {distinct}{outputs}\n\n"
    )


_DAYS = (
    "shape Day:\n    born: Date | None\n    day_key = unique(born)\n\n"
    'source days: Day = sqlite.table("days")\n\n'
)

_TAGGED = 'table tagged:\n    from guests\n    select id, mail, tag = "X"\n\n'
_KNOWN = (
    "table known:\n    from members\n    cross join guests\n    cross join staff\n"
    "    select a = guests.id, b = staff.id, staff.name, guests.mail, own = members.name,"
    ' low = trim(members.name), tag = "X", other = guests.name\n\n'
)


# Each with the expression of the index, or its columns.
CALLED: dict[str, tuple[str, str]] = {
    # SQLite runs the call while it builds an index of the members for the JOIN.
    "a test beside two joins": (
        "LOWER(name)",
        _asks(
            "from guests\ninner join members on members.age == guests.age\ncross join staff\n"
            f'where {_X} and lower(staff.name) == "x"\n{_BOTH}'
        ),
    ),
    # And for the members without a guest.
    "a test behind a right join": (
        "LOWER(name)",
        _asks(
            "from guests\nright join members on members.id == guests.id + 5\ncross join staff\n"
            f'where {_X} and lower(staff.name) == "x"\nselect a = members.id, b = staff.id'
        ),
    ),
    # SQLite knows that `staff.id` is no NULL, and reads none.
    "a null test beside a call in a not any": (
        "LOWER(name)",
        _asks(
            f"{_CROSS}where {_X} and not any(staff.id is not None and m.mail == lower(staff.name)"
            f" and m.id == guests.id for m in members)\n{_BOTH}"
        ),
    ),
    "a value of a table that equals a constant": (
        "LOWER(name)",
        _asks(
            'from pairs\nwhere word == "x"\nselect a, b',
            "table pairs:\n    from guests\n    cross join staff\n"
            f"    where staff.height == guests.height and {_X}\n    select a = guests.id, b = staff.id,"
            " word = coalesce(guests.mail, lower(staff.name))\n\n",
        ),
    ),
    "a call of the column alone that a table computes": (
        "LOWER(name)",
        _asks(
            'from known\nwhere name == "X" and low == "x"\nselect a, b',
            "table known:\n    from guests\n    inner join members on members.points == guests.age\n"
            "    cross join staff\n"
            "    select a = guests.id, b = staff.id, staff.name, low = lower(staff.name)\n\n",
        ),
    ),
    # A table gives the constant, and SQLite writes it in place of its column.
    "a constant of a table": (
        "LOWER(name)",
        _asks(
            "from known\nwhere name == tag and lower(name) == mail\nselect a, b",
            _KNOWN,
        ),
    ),
    "a value of a table": (
        "LOWER(name)",
        _asks(
            'from known\nwhere own == "X" and low == name and lower(name) == mail\nselect a, b',
            _KNOWN,
        ),
    ),
    "a value over a column of a table": (
        "LOWER(name)",
        _asks(
            'from known\nwhere own == "X" and name == trim(own) and lower(name) == mail\nselect a, b',
            _KNOWN,
        ),
    ),
    "a join": (
        "LOWER(name)",
        _asks(f"from guests\ninner join staff on {_LOW}\nwhere {_X}\n{_BOTH}"),
    ),
    "a constant in the on": (
        "LOWER(name)",
        _asks(
            f'from guests\ninner join staff on {_LOW} and "X" == staff.name\n{_BOTH}'
        ),
    ),
    "a call of a call": (
        "TRIM(LOWER(name))",
        _asks(
            f"{_CROSS}where {_X} and trim(lower(staff.name)) == guests.mail\n{_BOTH}"
        ),
    ),
    "an or": (
        "LOWER(name)",
        _asks(f"{_CROSS}where {_X} and ({_LOW} or guests.height == 1.5)\n{_BOTH}"),
    ),
    # SQLite finds the guests by one part of each side of the `or`.
    "an and in an or": (
        "LOWER(name)",
        _asks(
            f"{_CROSS}where {_X} and"
            f" ({_LOW} and staff.height == 1.5 or guests.height == 2.0)\n{_BOTH}"
        ),
    ),
    "a left join and a test of its rows": (
        "LOWER(name)",
        _asks(f"from guests\nleft join staff on {_LOW}\nwhere {_X}\n{_BOTH}"),
    ),
    "a left join and a later join": (
        "LOWER(name)",
        _asks(
            f"from staff\nleft join guests on {_LOW}\n"
            f"inner join members on members.height == guests.height\nwhere {_X}\n{_BOTH}"
        ),
    ),
    "a left join and a test of the reader": (
        "LOWER(name)",
        _asks(
            'from paired\nwhere mail != "z"\nselect a, b, mail',
            f"table paired:\n    from staff\n    left join guests on {_LOW}\n"
            f"    where {_X}\n    select a = guests.id, b = staff.id, guests.mail\n\n",
        ),
    ),
    "a left join of a table with a join": (
        "LOWER(name)",
        _asks(
            'from members\nleft join pairs on pairs.name == "X"\n'
            "select a = members.id, pairs.b",
            _pairs(_LOW, "b = staff.id, staff.name"),
        ),
    ),
    "an any in the on of such a left join": (
        "LOWER(name)",
        _asks(
            'from members\nleft join pairs on pairs.name == "X" and'
            " (any(g.height == 7.0 for g in guests) or lower(pairs.name) == pairs.mail)\n"
            "select a = members.id, pairs.b",
            _PAIRS,
        ),
    ),
    "an any": (
        "LOWER(name)",
        _asks(
            "from guests\ncross join members\nwhere members.height == 1.5 and"
            ' any(lower(s.name) == guests.mail and s.name == "X" for s in staff)\n'
            "select a = guests.id, b = members.id"
        ),
    ),
    "an any before a join": (
        "LOWER(name)",
        _asks(
            'from guests\nwhere any(s.name == "X" and lower(s.name) == guests.mail'
            " for s in staff)\ninner join members on members.id == guests.id\n"
            "where guests.id == 1\nselect a = guests.id, b = members.id"
        ),
    ),
    "an any in a not any": (
        "LOWER(name)",
        _asks(
            "from guests\nwhere not any(m.id == 1 and any(lower(s.name) == m.mail"
            ' and s.name == "X" for s in staff) for m in members)\nselect id'
        ),
    ),
    "an any with a call of the row": (
        "LOWER(name)",
        _asks(
            f"{_CROSS}where {_X} and any(m.mail == lower(staff.name)"
            f" and m.height == guests.height for m in members)\n{_BOTH}"
        ),
    ),
    "a not any with a call of the row": (
        "LOWER(name)",
        _asks(
            f"{_CROSS}where {_X} and"
            f" not any(m.mail == lower(staff.name) for m in members)\n{_BOTH}"
        ),
    ),
    # SQLite knows without a row that no `id` is None.
    "a not any with an or": (
        "LOWER(name)",
        _asks(
            f"{_CROSS}where {_X} and not any(m.height == 1.5"
            f" and ({_LOW} or staff.id is None) for m in members)\n{_BOTH}"
        ),
    ),
    "an any of a table with a call of the row": (
        "LOWER(name)",
        _asks(
            f"{_CROSS}where {_X} and any(o.height == 1.5"
            f' and lower(staff.name) == "x" for o in others)\n{_BOTH}',
            "table others:\n    from members\n    where id > 1\n"
            "    select id, height\n\n",
        ),
    ),
    "a table with an any": (
        "LOWER(name)",
        _asks(
            'from guests\ncross join marked\nwhere marked.known and marked.name == "X"\n'
            "select a = guests.id, b = marked.id",
            "table marked:\n    from staff\n    select id, name,"
            " known = any(m.mail == lower(staff.name) for m in members)\n\n",
        ),
    ),
    "a not any of one table": (
        "LOWER(name)",
        _asks(
            'from guests\nwhere not any(m.name == "X" and m.mail == lower(m.name)'
            " for m in members)\nselect id"
        ),
    ),
    "an any of one table in the on of a left join": (
        "LOWER(name)",
        _asks(
            "from guests\nleft join staff on staff.id == guests.id and"
            ' not any(m.name == "X" and m.mail == lower(m.name)'
            f" and m.height == guests.height for m in members)\n{_BOTH}"
        ),
    ),
    "an any of one table in an output": (
        "LOWER(name)",
        _asks(
            'from guests\nselect id, known = any(m.name == "X"'
            " and m.mail == lower(m.name) for m in members)"
        ),
    ),
    "a table with the constant": (
        "LOWER(name)",
        _asks(
            "from guests\ninner join some on lower(some.name) == guests.mail\n"
            "select a = guests.id, b = some.id",
            'table some:\n    from staff\n    where name == "X"\n    select id, name\n\n',
        ),
    ),
    "a table with a join": (
        "LOWER(name)",
        _asks(
            'from pairs\nwhere name == "X"\nselect a, b',
            _pairs(_LOW, "a = guests.id, b = staff.id, staff.name"),
        ),
    ),
    "a table with the call": (
        "LOWER(name)",
        _asks(
            'from guests\ncross join some\nwhere some.low == guests.mail and some.name == "X"\n'
            "select a = guests.id, b = some.id",
            "table some:\n    from staff\n    select id, name, low = lower(name)\n\n",
        ),
    ),
    "a union all": (
        "LOWER(name)",
        _asks(
            "from guests\ninner join either on lower(either.name) == guests.mail\n"
            'where either.name == "X"\nselect a = guests.id, b = either.id',
            "table one:\n    from staff\n    where id < 9\n    select id, name\n\n"
            "table two:\n    from members\n    select id, name\n\n"
            "table either:\n    union all one, two\n\n",
        ),
    ),
    # The two columns of the first operand come from one table.
    "a union all of one table and of two": (
        "COALESCE(name, mail)",
        _asks(
            'from guests\ncross join either\nwhere either.name == "X" and either.mail == "x"'
            " and coalesce(either.name, either.mail) == guests.name\n"
            "select a = guests.id, b = either.id",
            "table one:\n    from staff\n    select id, name, mail\n\n"
            "table two:\n    from staff\n    inner join members on members.id == staff.id\n"
            "    select id = staff.id, staff.name, members.mail\n\n"
            "table either:\n    union all one, two\n\n",
        ),
    ),
    "a window": (
        "LOWER(name)",
        _asks(
            'from pairs\nwhere name == "X" and n < 99\nselect a, b',
            _pairs(
                _LOW,
                "a = guests.id, b = staff.id, staff.name,"
                " n = count() window(partition by staff.name)",
            ),
        ),
    ),
    "a qualify": (
        "LOWER(name)",
        _asks(
            f"{_CROSS}where {_LOW}\nselect a = guests.id, b = staff.id, shown = staff.name,"
            " n = count() window(partition by staff.name)\n"
            'qualify shown == "X" and n < 99'
        ),
    ),
    # The SQL of a file computes the rows without it, and `staff.name` under a name of its own.
    "a qualify of a field": (
        "LOWER(name)",
        _asks(
            f"{_CROSS}where {_LOW}\nselect a = guests.id, b = staff.id,"
            f" n = count() window(partition by staff.name)\nqualify {_X} and n < 99"
        ),
    ),
    "a table with a qualify": (
        "LOWER(name)",
        _asks(
            "from guests\ninner join some on lower(some.name) == guests.mail\n"
            "select a = guests.id, b = some.id",
            "table some:\n    from staff\n    select id, name, n = row_number()"
            ' window(order by id)\n    qualify staff.name == "X"\n\n',
        ),
    ),
    # No index holds the call over a group key, but SQLite takes it for a constant of `guests.mail`.
    "a table with groups": (
        "TRIM(mail)",
        _asks(
            "from totals\ncross join staff\ncross join guests\n"
            'where totals.name == "X" and guests.mail == lower(totals.name)'
            f" and trim(guests.mail) == staff.mail\n{_BOTH}",
            "table totals:\n    from staff\n    group by name\n    select name, n = count()\n\n",
        ),
    ),
    # Its SQL reads the rows before the last JOIN once more, and those with a `born` alone.
    "a left join before an asof join": (
        "LOWER(name)",
        _asks(
            f"from staff\nleft join guests on {_LOW}\n"
            f"asof left join days on guests.born >= days.born\nwhere {_X}\n{_BOTH}, days.born",
            _DAYS,
        ),
    ),
    "one table": (
        "LOWER(name)",
        _asks('from staff\nwhere name == "X" and mail == lower(name)\nselect id'),
    ),
    "one table and a list": (
        "LOWER(name)",
        _asks(
            'from staff\nwhere name == "X" and mail in (lower(name), "y")\nselect id'
        ),
    ),
    "one table and a same_value": (
        "LOWER(name)",
        _asks(
            'from staff\nwhere name == "X" and same_value(mail, lower(name))\nselect id'
        ),
    ),
    "one table and a table over it": (
        "COALESCE(mail, 'q'), LOWER(name)",
        _asks(
            'from some\nwhere name == "X" and more == lower(name)\nselect id',
            'table some:\n    from staff\n    select id, name, more = coalesce(mail, "q")\n\n',
        ),
    ),
    # SQLite makes a list of the `or`.
    "one table and an or": (
        "mail, LOWER(name)",
        _asks(
            'from staff\nwhere name == "X" and (mail == trim(lower(name)) or mail == "y")\n'
            "select id"
        ),
    ),
    # It finds a constant for `guests.mail` too.
    "a value of two constants": (
        "TRIM(mail)",
        _asks(
            "from members\ncross join staff\ncross join guests\n"
            'where staff.name == "x" and members.mail == "x"'
            " and guests.mail == coalesce(staff.name, members.mail)"
            f" and trim(guests.mail) != members.name\n{_BOTH}"
        ),
    ),
    "a value of two constants of a table": (
        "LOWER(name)",
        _asks(
            'from known\nwhere own == "X" and mail == "X" and name == coalesce(own, mail)'
            " and lower(name) != other\nselect a, b",
            _KNOWN,
        ),
    ),
}
# These need columns of their own types.
CALLED_ALONE: dict[str, tuple[str, str]] = {
    # SQLite knows that `guests.id` is no NULL, and makes a 0 of the test.
    "a null test as the constant": (
        "NOT active",
        _asks(
            f"{_CROSS}where staff.active == (guests.id is None)"
            f" and (not staff.active) == guests.active\n{_BOTH}"
        ),
    ),
    # And of an `and` with a 0.
    "an and with False as the constant": (
        "NOT active",
        _asks(
            f"{_CROSS}where staff.active == (guests.age > 1 and False)"
            f" and (not staff.active) == guests.active\n{_BOTH}"
        ),
    ),
    # The SQL has a `+` before the `or`, so SQLite reads both sides as values.
    "plain tests behind a plus": (
        "age > 0",
        _asks(
            f"let late = members\n{_CROSS}inner join members on"
            " members.points == guests.points or members.mail == guests.mail\n"
            "full join late on late.id == guests.id\n"
            f"where staff.age == 5 and (staff.age > 0 or guests.age is None)\n{_BOTH}"
        ),
    ),
    "a list of one number": (
        "age + 1",
        _asks(
            f"{_CROSS}where staff.age in (1,) and staff.age + 1 == guests.points\n{_BOTH}"
        ),
    ),
    "a date": (
        "CAST(SUBSTR(born, 6, 2) AS INTEGER)",
        _asks(
            f'{_CROSS}where staff.born == "2000-03-05" and month(staff.born) == guests.id\n{_BOTH}'
        ),
    ),
    "a Bool": (
        "NOT active",
        _asks(
            f"{_CROSS}where staff.active == True and (not staff.active) == guests.active\n{_BOTH}"
        ),
    ),
    "a test as a value": (
        "age > 2",
        _asks(
            f"{_CROSS}where staff.age == 5 and (staff.age > 2) == guests.active\n{_BOTH}"
        ),
    ),
    "one table and a test as a value": (
        "age > 2",
        _asks(
            "from staff\nwhere age == 5 and active == (age > 2)\nselect id",
        ),
    ),
    "a test that a table computes": (
        "age > 2",
        _asks(
            "from guests\ncross join some\n"
            "where some.age == 5 and (some.old or guests.height == 2.0)\n"
            "select a = guests.id, b = some.id",
            "table some:\n    from staff\n    select id, age, old = age > 2\n\n",
        ),
    ),
    "a like of the column alone": (
        "name GLOB 'X*'",
        _asks(
            "from guests\ninner join members on members.points == guests.age\ncross join staff\n"
            f'where {_X} and staff.name like "X%"\n{_BOTH}'
        ),
    ),
    "one table and a range": (
        "LOWER(name)",
        _asks(
            'from staff\nwhere name == "X" and "a" <= mail <= lower(name)\nselect id'
        ),
    ),
    # The SQL has the last test in a subquery, which SQLite runs beside the rows of the first table.
    "a check behind an any": (
        "age + 1",
        _asks(
            f"{_CROSS}where staff.age == 5 and any(m.id == staff.id for m in members)"
            f" and staff.age + 1 == 6\n{_BOTH}"
        ),
    ),
    # The SQL reads the first test as a value, before the check.
    "a test before a check": (
        "age > 2",
        _asks(
            f"{_CROSS}where staff.age == 5 and (staff.age > 2 or guests.age + 1 == 6)\n{_BOTH}"
        ),
    ),
    # SQLite writes the constant into the subquery alone, and finds the staff by its value.
    "an any in the on of a right join": (
        "LOWER(name)",
        _asks(
            'from guests\nright join staff on staff.active == any(m.id == 1 and lower(staff.name) == "x"'
            f' for m in members)\nwhere staff.name == "Y"\n{_BOTH}'
        ),
    ),
    # The SQL has a call around each of the two, or around the first ones alone.
    "two dates": (
        "UNIXEPOCH(born)",
        _asks(
            f'{_CROSS}where staff.born == "2000-03-05"'
            f" and staff.born - guests.born < days(1)\n{_BOTH}"
        ),
    ),
    "the end of a text": (
        "CAST(name || X'00' AS BLOB)",
        _asks(
            f'{_CROSS}where staff.name == "x" and ends_with(guests.mail, staff.name)\n{_BOTH}'
        ),
    ),
    "three texts": (
        "name || '-'",
        _asks(
            f'{_CROSS}where {_X} and concat(staff.name, "-", guests.mail) == "X-x"\n{_BOTH}'
        ),
    ),
    "a number beside a Float": (
        "CAST(age AS REAL)",
        _asks(f"{_CROSS}where staff.age == 1 and staff.age == guests.height\n{_BOTH}"),
    ),
    # Beside the check of the first product the SQL asks each operand for a NULL.
    "a product of a product": (
        "age IS NULL",
        _asks(
            f"{_CROSS}where staff.height == guests.height and staff.age == 5"
            f" and guests.height * 2.0 * staff.age > 3.0\n{_BOTH}, c = guests.mail"
        ),
    ),
}
# The SQL of a file writes a value for a `None` of `staff.name` here, and that is a constant for SQLite.
CALLED_IN_FILES: dict[str, tuple[str, str]] = {
    "a constant of a union all": (
        "LOWER(name)",
        _asks(
            "from both\ncross join staff\n"
            "where staff.name == both.tag and lower(staff.name) == both.mail\n"
            "select a = both.id, b = staff.id",
            f'{_TAGGED}table others:\n    from members\n    select id, mail, tag = "x"\n\n'
            "table both:\n    union all tagged, others\n\n",
        ),
    ),
    "a left join with a list": (
        "TRIM(mail)",
        _asks(
            "from staff\nleft join guests on guests.mail == staff.name"
            " and guests.height in (1.0, 2.0) and trim(guests.mail) != staff.mail\n"
            f'where staff.name == "x" and concat(guests.name, "a") != "q"\n{_BOTH}'
        ),
    ),
    "a left join with a list and a value of a table": (
        "TRIM(mail)",
        _asks(
            "from some\nleft join guests on guests.mail == some.low"
            " and guests.height in (1.0, 2.0) and trim(guests.mail) != some.mail\n"
            'where some.name == "x" and concat(guests.name, "a") != "q"\n'
            "select a = guests.id, b = some.id",
            "table some:\n    from staff\n    select id, name, mail, low = trim(name)\n\n",
        ),
    ),
    # SQLite moves the test into `pairs`.
    "a left join by a constant of a table": (
        "LOWER(name)",
        _asks(
            "from tagged\nleft join pairs on pairs.name == tagged.tag\n"
            "select a = tagged.id, pairs.b",
            _TAGGED + _pairs(_LOW, "b = staff.id, staff.name"),
        ),
    ),
}
# Projects alone have these. The parameter is that of the constant.
CALLED_IN_PROJECTS: dict[str, tuple[str, str]] = {
    "a parameter": (
        "LOWER(name)",
        _asks(f"{_CROSS}where staff.name == p and {_LOW}\n{_BOTH}").replace(
            "result:", "result(p: Text | None):"
        ),
    ),
    # The SQL has a `+` before the first date, by which SQLite finds a constant for the other.
    "a date tied to the constant": (
        "CAST(SUBSTR(born, 6, 2) AS INTEGER)",
        _asks(
            'from guests\ncross join members\nwhere guests.born == "2000-03-05"'
            " and any(guests.born == s.born and month(s.born) == members.id for s in staff)\n"
            "select a = guests.id, b = members.id"
        ),
    ),
    # It stands before the date of a table beside a computed one too, and an index can hold it.
    "a computed date": (
        "+born",
        _asks(
            "from later\ninner join staff on staff.born == later.born\n"
            'where staff.born == "2000-03-05"\nselect a = later.id, b = staff.id',
            "table later:\n    from guests\n    select id, born = born if active else born\n\n",
        ),
    ),
    "a date in an any": (
        "+born",
        _asks(
            "from members\ninner join days on days.id == members.id\nselect days.id, days.n",
            'table days:\n    from staff\n    where "2000-03-05" == staff.born'
            " and any(g.born == staff.born for g in guests)\n"
            "    group by id, name\n    select id, name, n = count()\n\n",
        ),
    ),
    "a date in an any behind a join": (
        "+born",
        _asks(
            'from members\ncross join staff\nwhere staff.born == "2000-03-05"'
            " and any(g.born == staff.born and g.id == members.id for g in guests)\n"
            "select a = members.id, b = staff.id"
        ),
    ),
    "a date of a later join": (
        "+born",
        _asks(
            "from members\ncross join staff\ninner join guests on guests.born == staff.born"
            f' and guests.id == members.id\nwhere staff.born == "2000-03-05"\n{_BOTH}'
        ),
    ),
    "a product of an any": (
        "age IS NULL",
        _asks(
            f"{_CROSS}where staff.height == guests.height and staff.age == 5 and ((guests.id"
            " if any(m.id == guests.id for m in members) else 0) + 1) * staff.age > 0\n"
            f"{_BOTH}, c = guests.mail"
        ),
    ),
    "a relation in an in": (
        "LOWER(name)",
        _asks(
            f"{_CROSS}where {_X} and lower(staff.name) in mails\n{_BOTH}",
            "table mails:\n    from members\n    select mail\n\n",
        ),
    ),
    # In a subquery SQLite can build an index of the first table too.
    "a call of the column alone in a scalar": (
        "LOWER(name)",
        _asks(
            "from members\nwhere points >= scalar least.id\nselect id",
            "table least:\n    from guests\n    cross join staff\n"
            f'    where guests.height == 1.5 and {_X} and lower(staff.name) == "x"\n'
            "    select id = min(staff.id)\n\n",
        ),
    ),
    # The SQL has the check in a subquery, which SQLite runs beside the rows of the other table.
    "a check in a subquery": (
        "age + 1",
        _asks(
            "from guests\nleft join some on some.points == guests.points and guests.age + 1 == 6\n"
            "where some.height > 0.5 and guests.age == 5\nselect a = guests.id, b = some.id",
            "table some:\n    from staff\n    where points == 1\n    select id, points, height\n\n",
        ),
    ),
    "a full join and a test of both sides": (
        "LOWER(name)",
        _asks(
            f"from guests\nfull join staff on {_LOW}\n"
            f'where {_X} and concat(guests.name, "a") != "q"\n{_BOTH}'
        ),
    ),
    "a full join of a table with a join": (
        "LOWER(name)",
        _asks(
            'from members\nfull join pairs on pairs.name == "X" and lower(pairs.name) == pairs.mail\n'
            "where members.id > 2\nselect a = members.id, pairs.b",
            _PAIRS,
        ),
    ),
    "a distinct": (
        "LOWER(name)",
        _asks(
            'from pairs\nwhere name == "X"\nselect a, name',
            _pairs(_LOW, "a = guests.id, staff.name", "distinct "),
        ),
    ),
    "a union": (
        "LOWER(name)",
        _asks(
            'from either\nwhere name == "X"\nselect a, name',
            _pairs(_LOW, "a = guests.id, staff.name")
            + "table others:\n    from members\n    select a = id, name\n\n"
            "table either:\n    union distinct pairs, others\n\n",
        ),
    ),
}
# In these no condition computes with the column of the constant or with one that equals it, but it stands
# in other plain tests. So SQLite may carry the constant.
CARRIED: dict[str, str] = {
    "plain tests beside two joins": _asks(
        "from guests\ninner join members on members.age == guests.age\ncross join staff\n"
        f'where {_X} and staff.name is not None and staff.name != "y"\n{_BOTH}'
    ),
    "a join by the column": _asks(
        f"{_CROSS}where {_X} and staff.name == guests.name\n{_BOTH}"
    ),
    "tests of the column alone": _asks(
        f"{_CROSS}cross join members\nwhere {_X} and staff.name == guests.name"
        ' and staff.name is not None and staff.name != "z" and staff.name in ("X", "y")'
        ' and not (staff.name == "y" and guests.id > 1 or staff.name not in ("X", "z"))'
        f' and not any(m.id == 9 and staff.name > "X" for m in members)\n{_BOTH}'
    ),
    "a call of another column": _asks(
        f"{_CROSS}where {_X} and lower(staff.mail) == guests.mail\n{_BOTH}"
    ),
    "a test that equals an any": _asks(
        f'{_CROSS}where staff.active == any(m.name == "X" for m in members)'
        f" and (not staff.active) == guests.active\n{_BOTH}"
    ),
    "a key of the other table": _asks(
        f"{_CROSS}where {_X} and guests.mail == guests.name and staff.height == guests.height\n{_BOTH}"
    ),
}


# Projects alone have these.
CARRIED_IN_PROJECTS: dict[str, str] = {
    "a relation in an in": _asks(
        f"{_CROSS}where {_X} and staff.name == guests.name and staff.name in mails\n{_BOTH}",
        "table mails:\n    from members\n    select mail\n\n",
    ),
    "a constant that can fail": _asks(
        f"{_CROSS}where staff.age == p + 1 and staff.age == guests.age\n{_BOTH}"
    ).replace("result:", "result(p: Int | None):"),
    "a constant that can fail behind an any": _asks(
        f"{_CROSS}where any(m.id == staff.id for m in members) and staff.age == p + 1"
        f" and sign(staff.age) == guests.points\n{_BOTH}"
    ).replace("result:", "result(p: Int | None):"),
}
# Where no other test reads a text, a project names its collation at the column anyway, and so it does for a
# test in an `or`.
COLLATED_IN_PROJECTS = {
    "tests of the column alone",
    "a call of another column",
    "a test that equals an any",
    "a key of the other table",
}
# Here the plain form loses no row of the small tables on the release that Pietto qualifies, or on none. But
# a condition computes with the column of the constant, or with one that equals it.
APART: dict[str, str] = {
    # SQLite 3.40 to 3.50 runs the test again for the rows without a match.
    "a right join of the table itself": _asks(
        f'from guests\nright join staff on staff.mail == guests.name\nwhere {_X} and lower(staff.name) == "x"\n{_BOTH}'
    ),
    # SQLite 3.53.2 can run it for the first of two tables in a subquery, by its statistics.
    "an any in a not any": _asks(
        "from guests\nwhere not any(m.id == guests.id and"
        ' any(s.name == "X" and lower(s.name) == "x" for s in staff) for m in members)\nselect id'
    ),
    "a call that reads another column too": _asks(
        f"{_CROSS}where {_X} and coalesce(staff.name, staff.mail) == guests.mail\n{_BOTH}"
    ),
    "a call that reads the other table too": _asks(
        f"{_CROSS}where {_X} and coalesce(staff.name, guests.mail) == guests.name\n{_BOTH}"
    ),
    "a column tied to the constant": _asks(
        f"{_CROSS}where {_X} and staff.name == guests.name"
        f" and lower(guests.name) == guests.mail\n{_BOTH}"
    ),
    "a left join": _asks(
        f"from staff\nleft join guests on {_LOW}\nwhere {_X}\n{_BOTH}"
    ),
    "a left join with the constant": _asks(
        f"from guests\nleft join staff on {_LOW} and {_X}\n{_BOTH}"
    ),
    # The SQL has a COALESCE around the first name.
    "a left join with a list of another field": _asks(
        "from staff\nleft join guests on guests.mail == staff.name and guests.height in (1.0, 2.0)\n"
        f"where {_X} and guests.id is None\n{_BOTH}"
    ),
    # The SQL can read one end of such a range alone, as a value.
    "a range with a check": _asks(
        f"{_CROSS}where staff.age == 5 and 3 <= staff.age <= guests.points + 1\n{_BOTH}"
    ),
    "an any in an output": _asks(
        f"{_CROSS}where {_X}\nselect a = guests.id, b = staff.id,"
        " known = any(m.mail == lower(staff.name) for m in members)"
    ),
    "one table": _asks(
        'from staff\nwhere name == "X" and mail != lower(name)\nselect id'
    ),
}


def _numbers(text: str) -> str:
    """The same with numbers for the texts."""
    for old, new in (
        (r"\blower\(|\btrim\(", "sign("),
        (r"\bLOWER\(|\bTRIM\(", "SIGN("),
        (r"\bname\b", "age"),
        (r"\bmail\b", "points"),
        (r"\bText\b", "Int"),
        ('"X"', "5"),
        ('"x"', "1"),
        ('"y"', "2"),
        ('"z"', "9"),
        ("[\"']q[\"']", "0"),
    ):
        text = re.sub(old, new, text)
    return text


def _of_both(cases: dict[str, tuple[str, str]]) -> dict[str, tuple[str, str]]:
    """The `cases` of texts, and those of numbers where these can show the fault."""
    others = {
        "an any before a join",
        "a full join and a test of both sides",
        "a date tied to the constant",
        "a null test beside a call in a not any",
        "a computed date",
        "a date in an any",
        "a date in an any behind a join",
        "a date of a later join",
        "a product of an any",
        "a check in a subquery",
    }
    return cases | {
        f"{name}, by a number": (_numbers(expression), _numbers(body))
        for name, (expression, body) in cases.items()
        if name not in others
    }


_CALLED = _of_both(CALLED)
# A project names the collation of the texts in these for another reason too, at the column of the constant or
# at that of the call.
_COLLATED = {
    "one table and an or",
    "a value of two constants",
    "a distinct",
    "a union",
    "a value over a column of a table",
    "a value of two constants of a table",
    "a like of the column alone",
    "a left join of a table with a join",
    "an any in the on of such a left join",
    "a value of a table that equals a constant",
    "a constant of a table",
    "a table with the constant",
    "one table and a table over it",
    "a table with a qualify",
    "one table",
    "one table and a list",
    "one table and a same_value",
    "one table and a range",
    "a full join of a table with a join",
    "a table with groups",
}
CALLED_IN_PROJECTS = {
    name: case
    for name, case in (_CALLED | CALLED_ALONE | _of_both(CALLED_IN_PROJECTS)).items()
    if name not in _COLLATED
}
CALLED = _CALLED | CALLED_ALONE | CALLED_IN_FILES
_CARRIED = {f"{name}, by a number": _numbers(body) for name, body in CARRIED.items()}
CARRIED_IN_PROJECTS |= _CARRIED | {
    name: body for name, body in CARRIED.items() if name not in COLLATED_IN_PROJECTS
}
CARRIED |= _CARRIED
APART_IN_PROJECTS = {
    f"{name}, by a number": _numbers(body) for name, body in APART.items()
}
APART |= APART_IN_PROJECTS
# The SQL of a project has the comparison of the first table in a subquery.
APART_IN_PROJECTS["a union all with a subquery"] = _asks(
    "from guests\ncross join both\nwhere both.active == True and (not both.active) == guests.active\n"
    "select a = guests.id, b = both.id",
    'table one:\n    from members\n    select id, active = height >= Decimal("1.50", 3, 2)\n\n'
    "table two:\n    from staff\n    select id, active\n\n"
    "table both:\n    union all one, two\n\n",
)


def add_people(connection: sqlite3.Connection) -> None:
    """The tables of `CALLED`: eight people, of whom each begins with another one."""
    number = {"X": 5, "x": 1, "y": 2, "Y": 7, "xx": 11, None: None}
    names = ["X", "x", "X", "y", None, "X", "Y", "x"]
    mails = ["x", "y", "x", "X", "x", None, "y", "xx"]
    days = ["2000-03-05", "2000-03-05", "2001-03-05", None, "2000-04-05", "2000-02-05"]
    values = zip(
        names,
        mails,
        map(number.get, names),
        map(number.get, mails),
        [*days, "2000-03-05", "2000-03-06"],
        [1, 0, 1, 1, None, 0, 1, 0],
        [1.0, 2.0, 1.5, None, 3.0, 1.0, 2.0, 1.5],
        strict=True,
    )
    people = list(values)
    for at, table in enumerate(CALLED_TABLES):
        connection.execute(
            f"CREATE TABLE {table} (id INTEGER PRIMARY KEY, name TEXT, mail TEXT,"
            " age INTEGER, points INTEGER, born TEXT, active INTEGER, height REAL)"
        )
        rows = enumerate(people[at:] + people[:at], 1)
        connection.executemany(
            f"INSERT INTO {table} VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            [(n, *row) for n, row in rows],
        )
    connection.execute("CREATE TABLE days (born TEXT)")
    connection.executemany("INSERT INTO days VALUES (?)", {(day,) for day in days})


def holds_apart(sql: str) -> bool:
    """Whether `sql` has a constant, or one that a table gives, in a form that SQLite carries nowhere."""
    known = r"`\w+`\.`id` IS NULL|\(`\w+`\.`age` > 1\) AND 0"
    constant = (
        rf"(?:(?:\(CASE TYPEOF\()?(?:'|\d|\?)|`\w+`\.`(?:tag|c\d)`|\((?:{known})\))"
    )
    return bool(re.search(rf"= CAST\(['`]|` COLLATE BINARY = {constant}", sql))


def in_plain_form(sql: str) -> str:
    """`sql` with such a constant in the form that SQLite carries into other tests."""
    column = r"`\w+`\.`\w+`"
    plain = re.sub(rf"= CAST\(('[^']*'|{column}) AS TEXT\)", r"= \1", sql)
    plain = re.sub(
        rf"` COLLATE BINARY = (\d+|{column}|\({column} IS|\(\({column} > 1)",
        r"` = \1",
        plain,
    )
    return re.sub(r"` COLLATE BINARY = ('[^']*'|\?1)", r"` = \1 COLLATE BINARY", plain)


def judge_called(sql: str, expression: str, given: tuple[Any, ...] = ()) -> None:
    """Whether `sql` gives the same rows with each index over `expression`. With the constant in the plain
    form it does not on the release that Pietto qualifies."""
    plain = in_plain_form(sql)
    assert holds_apart(sql), sql
    others = ", ".join(name for name, _, _ in CALLED_FIELDS)
    forms = [expression, f"{expression}, {others}"]
    forms += [f"{name}, {expression}" for name, _, _ in CALLED_FIELDS[1:]]
    lost = 0
    expected: list[Any] = []
    for form, more in product(["", *forms], ((), ("points", "mail", "height"))):
        with closing(sqlite3.connect(":memory:")) as connection:
            add_people(connection)
            for table, index in product(CALLED_TABLES, (*more, form) if form else ()):
                connection.execute(
                    f"CREATE INDEX [{table} {index}] ON {table} ({index})"
                )
            connection.execute(f"PRAGMA automatic_index = {int(not more)}")
            rows = sorted(connection.execute(sql, given).fetchall(), key=repr)
            if not form:
                expected = rows
            assert rows == expected, form
            lost += sorted(connection.execute(plain, given), key=repr) != expected
    assert lost or sqlite3.sqlite_version != QUALIFIED_SQLITE_BUILD.release, plain


def judge_carried(sql: str) -> None:
    """Whether SQLite finds the rows of both tables of `sql` by an index on the name."""
    assert not holds_apart(sql), sql
    with closing(sqlite3.connect(":memory:")) as connection:
        add_people(connection)
        for table in CALLED_TABLES:
            connection.execute(f"CREATE INDEX {table}_name ON {table} (name)")
        plan = [row[3] for row in connection.execute(f"EXPLAIN QUERY PLAN {sql}")]
    assert len(plan) == 2 and all(step.startswith("SEARCH ") for step in plan), plan


def rows_in_little_memory(sql: str, table: str) -> str:
    """What `sql` prints over an empty `table` in a process whose SQLite may take 50 MB."""
    script = (
        "import sqlite3, sys\nc = sqlite3.connect(':memory:')\n"
        "c.execute('PRAGMA hard_heap_limit = 50000000')\n"
        "c.execute('CREATE TABLE ' + sys.argv[2])\n"
        "print(c.execute(sys.argv[1]).fetchall())\n"
    )
    done = subprocess.run(
        [sys.executable, "-c", script, sql, table],
        capture_output=True,
        text=True,
        check=False,
    )
    assert done.returncode == 0, done.stderr[-300:]
    return done.stdout


def write(
    root: Path, body: str, document: dict[str, Any], header: str = HEADER
) -> Path:
    """The project's files as bytes, so their digests hold on every platform."""
    root.mkdir(parents=True)
    (root / "pietto.toml").write_bytes(
        b'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (root / "main.pietto").write_bytes((header + "\n" + body).encode("utf-8"))
    (root / "contract.json").write_bytes(json.dumps(document).encode("utf-8"))
    return root


def generated_project(root: Path, case: Any) -> Path:
    """The project of a generated case (tests/_pietto_harness_generated_forms.py)
    over the tables ``t`` and ``u``."""
    import _pietto_harness_generated_forms as forms

    text = forms.module_text(case, "postgres")
    document = contract(*(source_entry(name, case.fields) for name in "tu"))
    return write(
        root, "", document, text.replace('postgres.table("app.', 'sqlite.table("')
    )


# A shop, with relations of which SQLite expects few rows, however many they have.
SHOP = {
    "sales": (("id", "Int"), ("cust", "Int"), ("prod", "Int"), ("code", "Text")),
    "refunds": (("id", "Int"), ("sale", "Int"), ("cust", "Int"), ("code", "Text")),
    "prod": (("id", "Int"), ("cat", "Int"), ("code", "Text")),
}
SHOP_HEADER = "".join(
    f"shape Of_{name}:\n"
    + "".join(f"    {field}: {kind}\n" for field, kind in fields)
    + f'    k = unique(id)\nsource {name}: Of_{name} = sqlite.table("{name}")\n'
    for name, fields in SHOP.items()
)
SHOP_QUERIES = """
query ranked:
    from sales
    select:
        id
        cust
        prod
        pos = row_number() window(partition by cust order by id desc)

query latest:
    from ranked
    where pos == 1
    select id, cust, prod

query flagged:
    from ranked
    select:
        id
        cust
        newest = pos == 1
        lately = pos <= 2
        chosen = same_value(1, pos) and prod >= 0
        twice = pos == 1 or pos == 2

query marked:
    from flagged
    where newest
    select id, cust, newest

query first:
    from sales
    select:
        id
        cust
        first = row_number() window(partition by cust order by id desc) == 1
    qualify first

query newest:
    from sales
    select id, cust
    qualify row_number() window(partition by cust order by id desc) == 1

query ordered:
    from sales
    select:
        id
        cust
        pos = row_number() window(partition by cust order by id desc)
    qualify pos == 1

query several:
    from sales
    select:
        id
        cust
        pos = row_number() window(partition by cust order by id desc)
    qualify pos <= 2

query recent:
    from sales
    inner join latest on latest.id == sales.id
    select sales.id, sales.cust, latest.prod

query places:
    from prod
    inner join ranked on ranked.id == prod.id
    select prod.id, ranked.pos

query back:
    from refunds
    group by sale
    select:
        sale
        n = count()

query totals:
    from refunds
    group by cust
    select:
        cust
        last = max(sale)

query items:
    from prod
    select:
        id
        name = upper(code)

query sold:
    from sales
    inner join prod on prod.id == sales.prod
    select sales.id, prod.cat

query returned:
    from refunds
    select id, sale, cust
    qualify row_number() window(partition by cust order by id desc) == 1

query kept:
    from prod
    inner join ranked on ranked.prod == prod.id
    where ranked.pos == 1
    select prod.id, last = ranked.id
"""


GROUPS_BY_CUSTOMER_AND_CODE = (
    "from refunds",
    "group by cust, code",
    "select cust, code, last = max(sale)",
)
CUSTOMER_PAGE = (
    "from sales",
    "inner join joined on joined.cust == sales.cust",
    "select a = sales.id, b = joined.last, c = sales.prod",
    "order by a, b desc",
    "limit 1",
)


def check_customer_page(sql: str) -> None:
    """Two groups can match one sale. Only the second sort key chooses the page."""
    assert "NULLS LAST," in sql.rsplit("ORDER BY", 1)[1]
    with closing(sqlite3.connect(":memory:")) as connection:
        shop(connection, 300, key=True, indexed=True)
        connection.execute("INSERT INTO refunds VALUES (99, 999, 0, 'other')")
        assert connection.execute(sql).fetchall() == [(0, 999, 0)]


# The FULL JOIN keeps a row of `prod` for which the `on` before it is not true. `both` has each row
# of `refunds` twice.
_KEEPS = (
    "from sales",
    "let other = sales",
    "inner join other on other.id == sales.id",
    "full join prod on prod.id == sales.prod",
)
_OF_BOTH = "inner join both on both.id == prod.id"
_PAIRS = "select a = sales.id, b = prod.id, c = both.id"
_OF_WIDE = "select wide.a, wide.b, c = both.id"
UNION_QUERIES = f"""
query one:
    from refunds
    select id, code

query two:
    from refunds
    where id > 0
    select id, code

query both:
    union all one, two

query once:
    union distinct one, two

query some:
    from both
    where id < 9
    select id

query spread:
    from both
    select id, n = count() window(partition by id)
    qualify id < 9

query rates:
    from both
    select id, rate = 10.0 / Float(id - 1)

query shown:
    from rates
    select id, rate

query more:
    from refunds
    select id, rate = 10.0 / Float(id - 1)

query every:
    union all rates, more

query good:
    from every
    where id > 1
    select id, rate

query wide:
    {"\n    ".join(_KEEPS)}
    select a = sales.id, b = prod.id

query counted:
    from wide
    group by b
    select b, n = count()

query joined:
    {"\n    ".join(_KEEPS)}
    {_OF_BOTH}
    {_PAIRS}
"""
_MATCHED = "SELECT a, b, id FROM kept JOIN twice ON id = b"
# Each query, whether the SQL computes the `union all` or a query over it once, and a query for the
# same rows.
UNION_CASES: dict[str, tuple[tuple[str, ...], bool, str]] = {
    "its own joins": ((*_KEEPS, _OF_BOTH, _PAIRS), True, _MATCHED),
    "a cross join": (
        (*_KEEPS, "cross join both", _PAIRS),
        True,
        "SELECT a, b, id FROM kept, twice",
    ),
    "a filter of the union": (
        (*_KEEPS, "inner join some on some.id == prod.id", "select c = some.id"),
        True,
        "SELECT id FROM kept JOIN twice ON id = b",
    ),
    # No reader reads the window, so SQLite sees a WHERE around the rest.
    "a qualify over the union": (
        (*_KEEPS, "inner join spread on spread.id == prod.id", "select c = spread.id"),
        True,
        "SELECT id FROM kept JOIN twice ON id = b",
    ),
    # Computed once, `rates` or `shown` would divide by zero for a row that the query leaves out.
    "a calculation that the query guards": (
        (
            *_KEEPS,
            "inner join shown on shown.id == prod.id",
            "where shown.id > 1",
            "select c = shown.rate",
        ),
        True,
        "VALUES (10.0), (10.0)",
    ),
    # So would `every`, for a row that `good` leaves out.
    "a calculation of the union that a filter guards": (
        (*_KEEPS, "inner join good on good.id == prod.id", "select c = good.rate"),
        True,
        "VALUES (10.0), (10.0), (10.0)",
    ),
    "a window": (
        (*_KEEPS, _OF_BOTH, "select n = count() window(partition by prod.id)"),
        True,
        "SELECT 2 FROM kept JOIN twice ON id = b",
    ),
    "another input": (
        ("from wide", "inner join both on both.id == wide.b", _OF_WIDE),
        True,
        _MATCHED,
    ),
    "a later input": (
        ("from both", "inner join wide on wide.b == both.id", _OF_WIDE),
        True,
        _MATCHED,
    ),
    "groups of another input": (
        (
            "from both",
            "inner join counted on counted.b == both.id",
            "select counted.b, counted.n, c = both.id",
        ),
        True,
        "SELECT b, 1, id FROM kept JOIN twice ON id = b",
    ),
    "a left join that a test makes an inner one": (
        (*_KEEPS, "left join both on both.id == prod.id", "where both.id > 0", _PAIRS),
        True,
        _MATCHED,
    ),
    "a left join that a test of a later input makes an inner one": (
        (
            *_KEEPS,
            "left join both on both.id == prod.id",
            "left join more on more.id == both.id",
            "where more.id > 0",
            _PAIRS,
        ),
        True,
        _MATCHED,
    ),
    "a left join with such a test behind a window": (
        (
            *_KEEPS,
            "left join both on both.id == prod.id",
            "select c = both.id,"
            " r = row_number() window(partition by both.id order by prod.id)",
            "qualify r <= 9 and c > 0",
        ),
        True,
        "VALUES (1, 1), (1, 2), (2, 1), (2, 2)",
    ),
    "a full join that a test makes a left one": (
        (
            "from wide",
            "inner join both on both.id == wide.b",
            "full join refunds on refunds.id == both.id",
            "where both.id > 0",
            _OF_WIDE,
        ),
        True,
        _MATCHED,
    ),
    "a left join": (
        (*_KEEPS, "left join both on both.id == prod.id", _PAIRS),
        False,
        "SELECT a, b, id FROM kept LEFT JOIN twice ON id = b",
    ),
    "a left join and a test of an earlier input": (
        (*_KEEPS, "left join both on both.id == prod.id", "where prod.id > 1", _PAIRS),
        False,
        f"{_MATCHED} WHERE b > 1",
    ),
    "no inner join before": (
        ("from sales", _KEEPS[3], _OF_BOTH, _PAIRS),
        False,
        _MATCHED,
    ),
    "no full join": (
        (*_KEEPS[:3], "left join prod on prod.id == sales.prod", _OF_BOTH, _PAIRS),
        False,
        f"{_MATCHED} WHERE a = 1",
    ),
    "a union distinct": (
        (*_KEEPS, "inner join once on once.id == prod.id", "select c = once.id"),
        False,
        "SELECT DISTINCT id FROM kept JOIN twice ON id = b",
    ),
    "groups": (
        (*_KEEPS, _OF_BOTH, "group by prod.id", "select b = prod.id, n = count()"),
        False,
        "SELECT b, 2 FROM kept",
    ),
    "groups of a table with both": (
        ("from joined", "group by b", "select b, n = count()"),
        False,
        "SELECT b, 2 FROM kept",
    ),
}


def judge_union(sql: str, stored: bool, expected: str) -> None:
    """The rows of `sql`, whose copy for an operand of the `union all` loses some on SQLite 3.53."""
    assert sql.count(" AS MATERIALIZED (") == stored, sql
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.executescript(
            "CREATE TABLE sales (id INTEGER, cust INTEGER, prod INTEGER, code TEXT);"
            "CREATE TABLE prod (id INTEGER, cat INTEGER, code TEXT);"
            "CREATE TABLE refunds (id INTEGER, sale INTEGER, cust INTEGER, code TEXT);"
            "INSERT INTO sales VALUES (1, 0, 1, 'a');"
            "INSERT INTO prod VALUES (1, 0, 'a'), (2, 0, 'b');"
            "INSERT INTO refunds VALUES (1, 1, 0, 'a'), (2, 1, 0, 'b');"
            "CREATE TABLE kept (a, b); INSERT INTO kept VALUES (1, 1), (NULL, 2);"
            "CREATE TABLE twice (id); INSERT INTO twice VALUES (1), (2), (1), (2);"
        )
        found = [sorted(connection.execute(text), key=repr) for text in (sql, expected)]
    assert found[0] == found[1] != [], sql


# SQLite marks the filter and the calculations of a table that it writes into a JOIN before a RIGHT or
# FULL one. The marks stay where a test needs a row of an input between the two, and an outer JOIN of the
# table below then takes them for its own.
MARKED_QUERIES = """
query stock:
    from sales
    full join prod on prod.id == sales.prod
    select id = prod.id, cat = coalesce(prod.cat, 0)

query dear:
    from stock
    where cat > 5
    select id, cat

query shown:
    from dear
    select id

query labels:
    from stock
    select id, label = coalesce(cat, 7)

query copied:
    from stock
    select id, cat

query wanted:
    from stock
    where any(paid.sale == stock.cat for paid in refunds)
    select id

query rated:
    from stock
    where cat > 5
    select id, rate = 10.0 / Float(id - 5)

query counted:
    from stock
    where cat > 5
    group by id
    select id, n = count()

query offers:
    from prod
    left join sales on sales.prod == prod.id
    select id = prod.id, cat = coalesce(prod.cat, 0), cust = coalesce(sales.cust, 5)

query unsold:
    from offers
    where cust == 5
    select id

query cheap:
    from offers
    where cat < 5
    select id

query more:
    from refunds
    select id, cat = coalesce(sale, 0)

query pool:
    union all stock, more

query dears:
    from pool
    where cat > 5
    select id

query merged:
    union distinct stock, more

query once:
    from merged
    where cat > 5
    select id

query ranks:
    from sales
    full join prod on prod.id == sales.prod
    select id = prod.id, pos = row_number() window(partition by prod.cat order by prod.id)

query tops:
    from ranks
    where pos == 1
    select id

query buyers:
    from offers
    select id, cat = cust

query mixed:
    union all buyers, more

query fives:
    from mixed
    where cat == 5
    select id

query spread:
    from stock
    select id, cat, n = count() window(partition by cat)
    qualify cat > 5

query spreads:
    from sales
    full join prod on prod.id == sales.prod
    select id = prod.id, kind = coalesce(prod.cat, 0), n = count() window(partition by prod.cat)
    qualify kind > 5

query gaps:
    from prod
    left join sales on sales.prod == prod.id
    select id = prod.id, buyer = coalesce(sales.cust, 5), n = count() window(partition by prod.cat)
    qualify buyer == 5

query firsts:
    from unsold
    select id, n = count() window(partition by id)
    qualify id < 9

query counts:
    from offers
    select id, cust, n = count() window(partition by id)
    qualify id < 9

query strangers:
    from counts
    where cust == 5
    select id

query kinds:
    from prod
    left join sales on sales.prod == prod.id
    where coalesce(sales.cust, 5) == 5
    select id = prod.id, kind = coalesce(prod.cat, 0), n = count() window(partition by prod.cat)
    qualify kind < 99

query paid:
    from refunds
    where id > 0
    select id, sale

query wide:
    from sales
    let other = sales
    inner join other on other.id == sales.id
    full join prod on prod.id == sales.prod
    select b = prod.id

query groups:
    from refunds
    group by sale
    select sale, n = count()

query report:
    from dear
    inner join paid on paid.id == dear.id
    full join prod on prod.id == paid.id
    select a = dear.id, b = paid.id
"""


def _marked(table: str, *clauses: str) -> tuple[str, ...]:
    """A query that joins `table` with `paid` before a FULL JOIN, with these clauses at its end."""
    return (
        f"from {table}",
        f"inner join paid on paid.id == {table}.id",
        "full join prod on prod.id == paid.id",
        *(clauses or ("where paid.id is not None", f"select {table}.id")),
    )


# The cases where the SQL computes a table once. `rated` would divide by zero for a row that the query
# leaves out, so it is the table below it. The other one is a `union all` beside such JOINs as those of
# `UNION_CASES`.
MARKED_ONCE = {"a calculation that can fail", "a union all beside a full join"}
# Each query, how many relations join one row more in a project and in a file, or are computed once, and
# its rows.
MARKED_CASES: dict[
    str, tuple[tuple[str, ...], tuple[int, int], list[tuple[Any, ...]]]
] = {
    "a filter": (_marked("dear"), (1, 1), [(2,), (4,)]),
    "a filter below columns alone": (_marked("shown"), (1, 1), [(2,), (4,)]),
    "an any": (_marked("wanted"), (1, 1), [(2,), (4,)]),
    "a calculation": (
        _marked("labels", "where paid.id > 0", "select paid.id, labels.label"),
        (1, 1),
        [(1, 1), (2, 9), (3, 1), (4, 9)],
    ),
    # A file writes a CAST in `copied`, so that an index can find `cat`.
    "a joined key": (
        (
            "from copied",
            "inner join paid on paid.sale == copied.cat",
            "full join prod on prod.id == paid.id",
            "where paid.id > 2",
            "select copied.id",
        ),
        (0, 1),
        [(2,), (4,), (5,)],
    ),
    "a calculation that can fail": (
        _marked("rated", "where paid.id > 0", "select paid.id, rated.rate"),
        (1, 1),
        [(2, -10 / 3), (4, -10.0)],
    ),
    "a left join": (_marked("unsold"), (1, 1), [(2,), (3,)]),
    "a left join below a later input": (
        (
            "from sales",
            "inner join unsold on unsold.id != sales.id",
            *_marked("unsold")[1:],
        ),
        (1, 1),
        [(2,), (3,), (3,)],
    ),
    # The SQL writes this LEFT JOIN as a CROSS JOIN, since `paid` needs a row of it.
    "a left join of the table itself": (
        (
            "from prod",
            "inner join groups on groups.sale == prod.cat",
            "left join unsold on unsold.id == prod.id",
            "inner join paid on paid.id == unsold.id",
            "full join sales on sales.id == paid.id",
            "where paid.id > 0",
            "select unsold.id",
        ),
        (1, 1),
        [(2,)],
    ),
    # No reader reads the window, so SQLite sees a WHERE around the rest.
    "a qualify": (_marked("spread"), (1, 1), [(2,), (4,)]),
    "a qualify behind a full join": (_marked("spreads"), (1, 1), [(2,), (4,)]),
    "a qualify behind a left join": (_marked("gaps"), (1, 1), [(2,), (3,)]),
    "a qualify over a filter": (_marked("firsts"), (1, 1), [(2,), (3,)]),
    "a filter over a qualify": (_marked("strangers"), (1, 1), [(2,), (3,)]),
    "a union all": (_marked("dears"), (1, 1), [(2,), (2,), (4,), (4,)]),
    "a union all of a left join": (_marked("fives"), (1, 1), [(2,), (3,)]),
    "a union all beside a full join": (
        (
            "from dears",
            "inner join wide on wide.b == dears.id",
            "full join refunds on refunds.id == wide.b",
            "where wide.b > 0",
            "select dears.id",
        ),
        (1, 1),
        [(2,), (2,), (4,), (4,), (5,)],
    ),
    # A project writes this RIGHT JOIN as an INNER one.
    "a right join": (
        (
            *_marked("dear")[:2],
            "right join prod on prod.id == paid.id",
            *_marked("dear")[3:],
        ),
        (0, 1),
        [(2,), (4,)],
    ),
    # Here `refunds` is a view, which Pietto does not see.
    "a view": (
        (
            "from dear",
            "inner join refunds on refunds.id == dear.id",
            "full join prod on prod.id == refunds.id",
            "where refunds.id > 0",
            "select dear.id",
        ),
        (1, 1),
        [(2,), (4,)],
    ),
    "a test of a later query": (
        ("from report", "where b > 0", "select a, b"),
        (1, 1),
        [(2, 2), (4, 4)],
    ),
    "a test that a later join has": (
        (
            "from sales",
            "left join report on report.b == sales.id and report.b > 0",
            "select sales.id, report.a",
        ),
        (1, 1),
        [(1, None), (2, 2)],
    ),
    # SQLite runs a test of what a window parts its rows by before the window.
    "a test behind a window": (
        _marked(
            "dear",
            "select b = paid.id,"
            " r = row_number() window(partition by paid.id order by prod.id)",
            "qualify r <= 9 and b > 0",
        ),
        (1, 1),
        [(2, 1), (4, 1)],
    ),
    "a test behind a window of a later query": (
        (
            "from report",
            "select b, r = row_number() window(partition by b order by a)",
            "qualify r <= 9 and b > 0",
        ),
        (1, 1),
        [(2, 1), (4, 1)],
    ),
    "no test": (
        _marked("dear", "select dear.id"),
        (0, 0),
        [(2,), (4,), (None,), (None,), (None,)],
    ),
    "a test of the last input": (
        _marked("dear", "where prod.id > 2", "select dear.id"),
        (0, 0),
        [(4,), (None,), (None,)],
    ),
    "a test for none": (
        _marked("dear", "where paid.id is None", "select prod.id"),
        (0, 0),
        [(1,), (3,), (5,)],
    ),
    "a later test of the first input": (
        ("from report", "where a > 0", "select a, b"),
        (0, 0),
        [(2, 2), (4, 4)],
    ),
    "a later join": (
        ("from report", "inner join sales on sales.id == report.a", "select sales.id"),
        (0, 0),
        [(2,)],
    ),
    "no input between": (
        (
            "from dear",
            "full join prod on prod.id == dear.id",
            "where dear.id > 0",
            "select dear.id",
        ),
        (0, 0),
        [(2,), (4,), (5,)],
    ),
    # SQLite writes no such table into a later input.
    "a full join below a later input": (
        ("from sales", "inner join dear on dear.id != sales.id", *_marked("dear")[1:]),
        (0, 0),
        [(2,), (4,), (4,)],
    ),
    "a left join and a filter on its left side": (
        _marked("cheap"),
        (0, 0),
        [(1,), (3,)],
    ),
    "a left join with a filter below a qualify": (
        _marked("kinds"),
        (0, 0),
        [(2,), (3,)],
    ),
    "groups": (_marked("counted"), (0, 0), [(2,), (4,)]),
    "a union distinct": (_marked("once"), (0, 0), [(2,), (4,)]),
    "a window": (_marked("tops"), (0, 0), [(1,), (2,)]),
    "columns alone": (_marked("copied"), (0, 0), [(1,), (2,), (3,), (4,)]),
}


# One row more, by which SQLite writes a table into no JOIN before a RIGHT or FULL one.
ONE_ROW = re.compile(r"\s+INNER JOIN \(SELECT 1\)")


def judge_marked(
    sql: str, kept: int, expected: list[tuple[Any, ...]], once: bool = False
) -> None:
    """The rows of `sql`, which SQLite 3.53 does not give without the row that `kept` tables have more, or
    without what it computes `once`."""
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.executescript(
            "CREATE TABLE sales (id INTEGER, cust INTEGER, prod INTEGER, code TEXT);"
            "CREATE TABLE prod (id INTEGER, cat INTEGER, code TEXT);"
            "CREATE TABLE returned (id INTEGER, sale INTEGER, cust INTEGER, code TEXT);"
            "CREATE VIEW refunds AS SELECT id, sale, cust, code FROM returned;"
            "INSERT INTO sales VALUES (1, 0, 1, 'a'), (2, 0, 4, 'a');"
            "INSERT INTO prod VALUES (1, 1, 'a'), (2, 9, 'b'), (3, 1, 'c'), (4, 9, 'd'),"
            " (5, 9, 'e');"
            "INSERT INTO returned VALUES (1, 2, 0, 'a'), (2, 9, 0, 'b'), (3, 2, 0, 'c'),"
            " (4, 9, 0, 'd');"
        )
        plain = ONE_ROW.sub("", sql.replace(" AS MATERIALIZED (", " AS ("))
        texts = [sql, plain] if kept else [sql]
        rows = [sorted(connection.execute(text), key=repr) for text in texts]
    assert rows[0] == expected, sql
    assert sql.count(" AS MATERIALIZED (") == (kept if once else 0), sql
    assert len(ONE_ROW.findall(sql)) == (0 if once else kept), sql
    if kept and (3, 51, 3) <= sqlite3.sqlite_version_info < (3, 55):
        assert rows[1] != expected, "SQLite needs neither"


# Queries for one row of such a table, or of the input between.
MARKED_LOOKUPS = {
    "the table": _marked(
        "unsold", "where unsold.id == 25 and paid.id > 0", "select unsold.id"
    ),
    "the input between": _marked(
        "unsold", "where paid.sale == 125", "select unsold.id"
    ),
}


def judge_marked_lookup(sql: str) -> None:
    """`sql` finds its rows by indexes. SQLite would read every sale if it computed the table once, and for
    the input between also if the row had a CROSS JOIN, whose order it keeps."""
    with closing(sqlite3.connect(":memory:")) as connection:
        shop(connection, 6000, key=True, indexed=True)
        connection.set_progress_handler(lambda: 1, 5000)
        assert connection.execute(sql).fetchall() == [(25,)] * 5


# SQLite joins 64 tables at most, and this query and the tables below it have as many.
MARKED_WIDE = (
    "from unsold",
    *(f"let l{n} = prod" for n in range(60)),
    *_marked("unsold")[1:3],
    *(f"left join l{n} on l{n}.id == unsold.id" for n in range(60)),
    *_marked("unsold")[3:],
)


# The second sale has no price yet. Its tag comes from the FULL JOIN alone, though it has the price of
# the first sale.
TAG_TABLES = {
    "sales": (("product", "Int", False), ("day", "Date", False)),
    "prices": (
        ("product", "Int", False),
        ("since", "Date", False),
        ("cents", "Int", False),
    ),
    "tags": (("product", "Int", False), ("cents", "Int", False)),
    "shops": (("product", "Int", False),),
    "depots": (("product", "Int", False),),
}
TAG_HEADER = "".join(
    f"shape Of_{name}:\n"
    + "".join(f"    {field}: {kind}\n" for field, kind, _ in fields)
    + ("    k = unique(product, since)\n" if name == "prices" else "")
    + f'source {name}: Of_{name} = sqlite.table("{name}")\n'
    for name, fields in TAG_TABLES.items()
)
TAG_QUERIES = """query result:
    from sales
    asof {} join prices on sales.product == prices.product and sales.day >= prices.since
    full join tags on tags.product == sales.product and tags.cents == prices.cents
    inner join both on both.product == tags.product
    select prices.cents, tags.product

query both:
    union all shops, depots
"""


def judge_tags(sql: str) -> None:
    """Each tag comes once for the shop and once for the depot."""
    assert sql.count(" AS MATERIALIZED (") == 1, sql
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.executescript(
            "CREATE TABLE sales (product INTEGER, day TEXT);"
            "CREATE TABLE prices (product INTEGER, since TEXT, cents INTEGER);"
            "CREATE TABLE tags (product INTEGER, cents INTEGER);"
            "CREATE TABLE shops (product INTEGER); CREATE TABLE depots (product INTEGER);"
            "INSERT INTO sales VALUES (1, '2026-01-05'), (2, '2026-01-06');"
            "INSERT INTO prices VALUES (1, '2026-01-01', 300), (2, '2026-02-01', 900);"
            "INSERT INTO tags VALUES (1, 300), (2, 300);"
            "INSERT INTO shops VALUES (1), (2); INSERT INTO depots VALUES (1), (2);"
        )
        rows = sorted(connection.execute(sql), key=repr)
    assert rows == [(300, 1), (300, 1), (None, 2), (None, 2)], sql


def shop_body(result: tuple[str, ...], joined: tuple[str, ...]) -> str:
    return "".join(
        f"query {name}:\n" + "".join(f"    {clause}\n" for clause in clauses) + "\n"
        for name, clauses in (("result", result), ("joined", joined))
        if clauses
    )


def shop(
    connection: sqlite3.Connection, size: int, *, key: bool, indexed: bool
) -> None:
    """Fill the tables of `SHOP` from `size` sales."""
    prods, custs = size // 50, size // 5
    rows: dict[str, list[tuple[Any, ...]]] = {
        "sales": [(i, i * 7 % custs, i * 11 % prods, "p") for i in range(size)],
        "refunds": [
            (i, i * 5, i * 5 * 7 % custs, f"P{i % prods}") for i in range(size // 5)
        ],
        "prod": [(i, i % 5, f"p{i}") for i in range(prods)],
    }
    types = {"Int": "INTEGER NOT NULL", "Text": "TEXT NOT NULL"}
    for name, fields in SHOP.items():
        columns = ", ".join(f"{field} {types[kind]}" for field, kind in fields)
        if key:
            columns = columns.replace("id INTEGER", "id INTEGER PRIMARY KEY", 1)
        connection.execute(f"CREATE TABLE {name} ({columns}) STRICT")
        values = ", ".join("?" * len(fields))
        connection.executemany(f"INSERT INTO {name} VALUES ({values})", rows[name])
    if indexed:
        for name, field in (
            ("sales", "cust"),
            ("sales", "prod"),
            ("refunds", "sale"),
            ("refunds", "cust"),
        ):
            connection.execute(f"CREATE INDEX i_{name}_{field} ON {name} ({field})")


def grows_as_the_rows(sql: str) -> None:
    """The work of `sql` over four times the rows, whatever SQLite knows of the tables."""
    for key, indexed, analyzed in product((False, True), repeat=3):
        if indexed and not key:
            continue
        steps = []
        for size in (1500, 6000):
            with closing(sqlite3.connect(":memory:")) as connection:
                shop(connection, size, key=key, indexed=indexed)
                if analyzed:
                    connection.execute("ANALYZE")
                ticks = count()
                connection.set_progress_handler(lambda: next(ticks) < 0, 100)
                found = connection.execute(sql).fetchall()
                steps.append(next(ticks))
                connection.set_progress_handler(None, 0)
                if size == 1500:
                    plain = sql.replace(" CROSS JOIN ", " INNER JOIN ")
                    plain = plain.replace(" MATERIALIZED", "")
                    assert sorted(found) == sorted(connection.execute(plain))
        assert steps[1] < 7 * steps[0] + 100, (key, indexed, analyzed, steps, sql)

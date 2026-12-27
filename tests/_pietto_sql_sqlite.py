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
    release="3.53.1",
    source_id=(
        "2026-05-05 10:34:17 "
        "c88b22011a54b4f6fbd149e9f8e4de77658ce58143a1af0e3785e4e6475127e9"
    ),
    compile_options=(
        "ATOMIC_INTRINSICS=1",
        "COMPILER=clang-22.1.3",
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
        "target": {"family": "sqlite", "release": "3.53.1"},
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


# Outer JOINs whose rows an index can give by an equality and then by a list of values, the way in
# which the SQL writes the value that can be `None`, and the rows over the table of `judge_listed`.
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
LISTED_JOINS: tuple[tuple[str, bool, list[tuple[Any, ...]]], ...] = (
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
    # The `where` leaves out each order without a partner, so that JOIN is an INNER one.
    (_wanted(_LISTED, where="    where stock.id > 0\n"), False, [(3, 3)]),
    # Without a list, and with a value that is never `None`, SQLite is right.
    (_wanted(_EQUAL), False, _WANTED),
    # A comparison with `None` within a `not` finds nothing, and one with an empty blob would.
    (
        _wanted(f"not ({_EQUAL}) and stock.shop in (1, 2)"),
        False,
        [(1, 3), (2, None), (3, None)],
    ),
    (
        _wanted("stock.amount == orders.shop and stock.shop in (1, 2)"),
        False,
        [(1, None), (2, None), (3, None)],
    ),
)
# A project alone has this.
LISTED_FULL_JOIN = (
    _wanted(_LISTED, "full"),
    True,
    [*_WANTED, (None, 1), (None, 2)],
)


# How `judge_listed` keeps each type of an amount, and the values that stand there for 4 and 9.
WANTED_KINDS: dict[str, tuple[str, dict[int | None, Any]]] = {
    "Int": ("INTEGER", {}),
    "Text": ("TEXT", {4: "", 9: "z"}),
    "Bytes": ("BLOB", {4: b"", 9: b"z"}),
}


def judge_listed(
    sql: str, filled: bool, expected: list[tuple[Any, ...]], kind: str = "Int"
) -> None:
    """Whether `sql` compares a value that is never NULL where it needs one, and gives the rows, which
    it needs it for. The first order leaves the search of the index at the first shop."""
    column, values = WANTED_KINDS[kind]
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
        assert sorted(connection.execute(sql).fetchall(), key=repr) == expected
        if filled and sqlite3.sqlite_version == QUALIFIED_SQLITE_BUILD.release:
            plain = re.sub(r"COALESCE\((.+?), x?''\)", r"\1", sql).replace("''", "NULL")
            rows = connection.execute(plain).fetchall()
            assert sorted(rows, key=repr) != expected, plain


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

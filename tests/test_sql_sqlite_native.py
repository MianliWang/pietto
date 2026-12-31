"""In-process qualification of SQLite SQL (Phase78 B1 and B2, D78.03, PL.47).

Each cell emits one program, as a single file with the SQLite backend or as
a project module with the SQLite project adapter, runs the SQL with the
standard-library `sqlite3` on a test-owned `:memory:` database of `STRICT`
tables, a project cell with its query parameters bound, and judges the raw
result against an oracle written before the run: a literal expected result,
the pure BAG/NULL equality oracle, or Python's own comparison operators with
NULL as unknown. Cells run only on the measured build, which its release,
source id and compile options identify together. On any other build the
SQLite class decides (`--pietto-sqlite-class` or `PIETTO_SQLITE_CLASS`):
`hosted-refusal` keeps the asserted refusal after each cell has emitted its
program, while `qualified` fails and `report` skips with a counted
`PIETTO_NOT_RUN sqlite-native` line in the module fixture, before a cell
emits anything. There only the coverage laws (SQLite) and the PostgreSQL
replay bindings (PostgreSQL, the golden's statements too) emit programs, the
laws those of every cell except the first tier's premise controls, the
bindings only those of the cells they replayed, and the self-tests still run.
"""

from __future__ import annotations

import ast
import calendar
import hashlib
import json
import math
import operator
import os
import re
import sqlite3
import struct
from collections import Counter
from collections.abc import Callable, Iterator, Sequence
from contextlib import closing
from dataclasses import dataclass, replace
from datetime import datetime, timedelta
from decimal import Decimal
from itertools import count, permutations, product
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

import pytest

import _pietto_cli_public as cli
import _pietto_ir_bag_null_oracle as oracle
import _pietto_sql_sqlite as project_files
import _pietto_sql_durations as durations
import _pietto_sql_time as calls
from _pietto_sql_sqlite import (
    QUALIFIED_SQLITE_BUILD,
    SQLITE_CLASS_VARIABLE,
    SQLITE_CLASSES,
)
from _pietto_sql_sqlite import SQLiteBuild as _Build
from _pietto_sql_sqlite import observe as _observe
from _pietto_sql_sqlite import qualified as _qualified
from _pietto_sql_sqlite import refusal as _refusal
from _pietto_sql_sqlite import sqlite_class as _sqlite_class
from pietto.compiler import compile_sql

REPO_ROOT = Path(__file__).resolve().parents[1]
SOURCE = REPO_ROOT / "tests/fixtures/sqlite/single_file.pietto"
SQL_GOLDEN = REPO_ROOT / "tests/fixtures/golden/emit_sqlite_single_file.sql"
# One PASS run of PostgreSQL 18.6 over the PostgreSQL bytes of every law cell
# and golden statement (D78.08); the file states its source and regeneration.
POSTGRES_REPLAY = REPO_ROOT / "tests/fixtures/sqlite/postgres_replay_v1.json"
POSTGRES_REPLAY_R1 = REPO_ROOT / "tests/fixtures/sqlite/postgres_replay_r1.json"
POSTGRES_REPLAY_R2 = REPO_ROOT / "tests/fixtures/sqlite/postgres_replay_r2.json"
POSTGRES_REPLAY_R3 = REPO_ROOT / "tests/fixtures/sqlite/postgres_replay_r3.json"
INT_MIN = -9_223_372_036_854_775_808
INT_MAX = 9_223_372_036_854_775_807
_MAX = 1.7976931348623157e308  # the largest finite Float
_RecordProperty = Callable[[str, object], None]

# The SQLite emitters' vocabulary, which the coverage laws require a native
# cell for: the single-file emitter's value types, comparisons (Pietto
# spelling to SQL), connectives, key directions, extrema and the types they
# read; the project adapter's value types with their storage kinds, the
# aggregate and window functions with the field types each reads, JOIN key
# types, arithmetic, rankings, frame units and frame bounds.
_COMPARISONS = {"==": "=", "!=": "<>", "<": "<", "<=": "<=", ">": ">", ">=": ">="}
_CONNECTIVES = ("AND", "OR")
_KINDS = ("Bool", "Float", "Int", "Text")
_DIRECTIONS = tuple(
    f"{direction} NULLS {place}"
    for direction in ("ASC", "DESC")
    for place in ("LAST", "FIRST")
)
_EXTREMA = ("MIN", "MAX")
_EXTREMA_TYPES = ("Float", "Int")
_DISTINCT_TYPES = _KINDS
_STORAGES = {
    "Int": "sqlite_integer",
    "Bool": "sqlite_bool01",
    "Text": "sqlite_text",
    "Float": "sqlite_real",
}
_ARGUMENTS = {
    "count_distinct": _KINDS,
    "min": ("Float", "Int"),
    "max": ("Float", "Int"),
    "avg": ("Int",),
    "sum": ("Int",),
}
# `_FLOAT_CELLS` run the checked `avg` and `sum` of a `Float`, and `_INT_CELLS` the
# checked `Int` operations and the split sums, whose SQL the census does not read.
_WINDOW_ARGUMENTS = {
    "count": _KINDS,
    "avg": ("Int",),
    "min": ("Float", "Int"),
    "max": ("Float", "Int"),
    "sum": ("Int",),
}
_KEYS = ("Int", "Text", "Bool")
_ARITHMETIC_OPERATORS = ("+", "-", "*")
_RANKING = ("dense_rank", "rank", "row_number")
_UNITS = {"ROWS": "rows", "RANGE": "range", "GROUPS": "groups"}
_BOUNDS = {
    "UNBOUNDED PRECEDING": "unbounded_preceding",
    "PRECEDING": "offset_preceding",
    "CURRENT ROW": "current_row",
    "FOLLOWING": "offset_following",
    "UNBOUNDED FOLLOWING": "unbounded_following",
}


@pytest.fixture(scope="module")
def native_build(request: pytest.FixtureRequest) -> bool:
    """True on the measured build; False is the asserted refusal."""

    declared = _sqlite_class(
        os.environ, request.config.getoption("--pietto-sqlite-class")
    )
    with closing(sqlite3.connect(":memory:")) as connection:
        observed = _observe(connection)
    return _qualified(observed, declared)


@dataclass(slots=True)
class _Native:
    """The native observations of one test, each kept as a user property."""

    qualified: bool
    record_property: _RecordProperty
    observed: int = 0

    def observe(self, name: str, payload: Sequence[object]) -> None:
        self.record_property(name, json.dumps(payload))
        self.observed += 1


@pytest.fixture
def native(
    native_build: bool,
    record_property: _RecordProperty,
    request: pytest.FixtureRequest,
) -> Iterator[_Native]:
    """The runtime witness of a native test: exactly one native observation
    on the measured build, whatever class is declared, and none on a refused
    build, where only `hosted-refusal` lets a native test start."""

    witness = _Native(native_build, record_property)
    yield witness
    expected = 1 if native_build else 0
    if witness.observed != expected:
        pytest.fail(
            f"PIETTO_SQLITE_UNOBSERVED {request.node.name}: "
            f"{witness.observed} native observations, expected {expected}",
            pytrace=False,
        )


# Fixture tables. Every column follows the premises of the SQLite rules:
# STRICT, BINARY collation, UTF-8, Bool as INTEGER 0/1, finite REAL. The
# premise controls below break one premise each on purpose.
_SCHEMA = (
    "CREATE TABLE `t` (`id` INTEGER NOT NULL, `n` INTEGER, `s` TEXT, "
    "`b` INTEGER, `x` REAL) STRICT"
)
_ROWS: tuple[tuple[object, ...], ...] = (
    (1, INT_MIN, "a", 1, -0.5),
    (2, INT_MAX, "A", 0, 1e300),
    (3, 0, "\u00e9", None, 0.0),
    (4, None, "e\u0301", 1, -0.0),
    (5, 7, None, 0, None),
    (6, 7, "\u4e2d", 1, 2.5),
    (7, 7, "\u4e2d", 1, 2.5),
    (8, None, "\U0001f600", None, None),
    (9, 1, "", 0, 1.0),
)
# What a STRICT REAL column gives back: it keeps no zero sign (row 4).
_READBACK: tuple[tuple[object, ...], ...] = (
    (1, INT_MIN, "a", 1, -0.5),
    (2, INT_MAX, "A", 0, 1e300),
    (3, 0, "\u00e9", None, 0.0),
    (4, None, "e\u0301", 1, 0.0),
    (5, 7, None, 0, None),
    (6, 7, "\u4e2d", 1, 2.5),
    (7, 7, "\u4e2d", 1, 2.5),
    (8, None, "\U0001f600", None, None),
    (9, 1, "", 0, 1.0),
)
_ACCOUNTS = (
    "CREATE TABLE `accounts` (`id` INTEGER NOT NULL, `name` TEXT NOT NULL, "
    "`active` INTEGER NOT NULL, `score` REAL, `region` TEXT) STRICT"
)
# Two Bool fields over every pair of FALSE, TRUE and NULL.
_PAIR_SCHEMA = (
    "CREATE TABLE `t` (`id` INTEGER NOT NULL, `b` INTEGER, `c` INTEGER) STRICT"
)
_PAIRS: tuple[tuple[object, ...], ...] = (
    (1, 0, 0),
    (2, 0, 1),
    (3, 0, None),
    (4, 1, 0),
    (5, 1, 1),
    (6, 1, None),
    (7, None, 0),
    (8, None, 1),
    (9, None, None),
)
# The `rows` table under a name with a backtick and with columns that are not
# the field names; a project contract maps `id`, `n`, `s`, `b` and `x` to them.
_ALIASED_TABLE = "t`x y"
_ALIASED_COLUMNS = ("i`d", "N space", '\u00e9"q', "select", "n")
_ALIASED_SCHEMA = (
    "CREATE TABLE `t``x y` (`i``d` INTEGER NOT NULL, `N space` INTEGER, "
    '`\u00e9"q` TEXT, `select` INTEGER, `n` REAL) STRICT'
)


def _n_rows(*pairs: tuple[int | None, int | None]) -> tuple[tuple[object, ...], ...]:
    """Rows of `t` that set only `id`, from 1, and each `(n, b)` pair."""

    return tuple((i, n, None, b, None) for i, (n, b) in enumerate(pairs, 1))


# The T2 fixtures (S10): `avg` over values that cancel, and one-sided `sum`
# values at and past the signed 64-bit bounds; the two `sum-mixed` tables
# break the non-negative `int_range` their contract declares on purpose.
_T2_FIXTURES: dict[str, tuple[str, str, tuple[tuple[object, ...], ...]]] = {
    "cancel": (
        "t",
        _SCHEMA,
        _n_rows((1, 0), (2**53, 0), (-(2**53), 0), (2**53, 1), (1, 1), (1, 1)),
    ),
    "sum-up": (
        "t",
        _SCHEMA,
        _n_rows(
            (INT_MAX - 7, 1), (3, 1), (4, 1), (None, 1), (0, 0), (5, 0), (None, None)
        ),
    ),
    "sum-down": (
        "t",
        _SCHEMA,
        _n_rows((INT_MIN + 7, 1), (-3, 1), (-4, 1), (None, 1), (0, 0)),
    ),
    "sum-over": ("t", _SCHEMA, _n_rows((INT_MAX, 1), (1, 1))),
    "sum-under": ("t", _SCHEMA, _n_rows((INT_MIN, 1), (-1, 1))),
    "sum-mixed": ("t", _SCHEMA, _n_rows((INT_MAX, 1), (1, 1), (-1, 1))),
    "sum-mixed-reversed": ("t", _SCHEMA, _n_rows((-1, 1), (1, 1), (INT_MAX, 1))),
}
# The T4 fixtures (S14): `n` at and inside the bounds of its declared range,
# so each arithmetic result reaches signed 64 bits; the `broken` tables break
# that range on purpose, and `square-over` sums squares past the maximum.
_ROOT = 3_037_000_499  # the largest Int whose square fits signed 64 bits
_T4_FIXTURES: dict[str, tuple[str, str, tuple[tuple[object, ...], ...]]] = {
    "arith-edges": (
        "t",
        _SCHEMA,
        _n_rows((INT_MAX - 1, 1), (INT_MIN + 1, 0), (0, None), (None, 1), (7, 0)),
    ),
    "arith-broken": ("t", _SCHEMA, _n_rows((INT_MAX, 1), (INT_MIN, 0))),
    "arith-square": (
        "t",
        _SCHEMA,
        _n_rows((_ROOT, 1), (2, 1), (0, 0), (None, 0), (1, None)),
    ),
    "arith-square-broken": ("t", _SCHEMA, _n_rows((INT_MAX, 1), (1, 1))),
    "arith-square-over": ("t", _SCHEMA, _n_rows((_ROOT, 1), (_ROOT, 1))),
    # Any `Int`: the contract declares no range. The sums over `int-cancel` fit where
    # SQLite's own `sum` over a moving frame, or in another order, fails.
    "int-edges": (
        "t",
        _SCHEMA,
        _n_rows((INT_MAX, 1), (INT_MIN, 0), (-7, 1), (7, 0), (0, 1), (None, 0)),
    ),
    "int-cancel": (
        "t",
        _SCHEMA,
        _n_rows(
            *((INT_MAX, 1), (-1, 1), (1, 1), (None, 1)),
            *((INT_MIN, 0), (1, 0), (-1, 0)),
        ),
    ),
}
# The `int_range` of `n` that a project contract declares for a fixture.
_N_RANGES = {
    "arith-edges": (INT_MIN + 1, INT_MAX - 1),
    "arith-broken": (INT_MIN + 1, INT_MAX - 1),
    "arith-square": (0, _ROOT),
    "arith-square-broken": (0, _ROOT),
    "arith-square-over": (0, _ROOT),
    "sum-up": (0, INT_MAX),
    "sum-over": (0, INT_MAX),
    "sum-mixed": (0, INT_MAX),
    "sum-mixed-reversed": (0, INT_MAX),
    "sum-down": (INT_MIN, 0),
    "sum-under": (INT_MIN, 0),
}
_FIXTURES: dict[str, tuple[str, str, tuple[tuple[object, ...], ...]]] = {
    **_T2_FIXTURES,
    **_T4_FIXTURES,
    "rows": ("t", _SCHEMA, _ROWS),
    "divisors": (
        "t",
        _SCHEMA,
        tuple((i, n, s, None, None) for i, (s, n) in enumerate(zip("abc", (2, 0, 7)))),
    ),
    "divisors-none": (
        "t",
        _SCHEMA,
        tuple(
            (i, n, s, None, None)
            for i, (s, n) in enumerate(zip("abcd", (2, 0, 7, None)))
        ),
    ),
    "nul-in-text": (
        "t",
        _SCHEMA,
        ((1, 0, "a\0b", 1, 1.0), (2, 1, "中\0", 1, 2.0)),
    ),
    "bool-pairs": ("t", _PAIR_SCHEMA, _PAIRS),
    "float-maxima": (
        "t",
        _SCHEMA,
        tuple((i, None, None, None, x) for i, x in enumerate((_MAX, _MAX, -_MAX), 1)),
    ),
    "nocase": ("t", _SCHEMA.replace("`s` TEXT", "`s` TEXT COLLATE NOCASE"), _ROWS),
    "aliased": (_ALIASED_TABLE, _ALIASED_SCHEMA, _ROWS),
    "aliased-nocase": (
        _ALIASED_TABLE,
        _ALIASED_SCHEMA.replace("q` TEXT", "q` TEXT COLLATE NOCASE"),
        _ROWS,
    ),
    "bool-two": (
        "t",
        _SCHEMA,
        ((1, None, None, 2, None), (2, None, None, 1, None), (3, None, None, 0, None)),
    ),
    # Columns named `true` and `false`, in mixed case, that no field declares
    # and that hold the other Bool value.
    "bool-named-columns": (
        "t",
        _SCHEMA.replace("`x` REAL", "`x` REAL, `True` INTEGER, `fAlSe` INTEGER"),
        tuple((*row, 0, 1) for row in _ROWS),
    ),
    "real-edges": (
        "t",
        _SCHEMA,
        (
            (1, None, None, None, math.inf),
            (2, None, None, None, -math.inf),
            (3, None, None, None, math.nan),
        ),
    ),
    "accounts": (
        "accounts",
        _ACCOUNTS,
        (
            (1, "Ann", 1, 0.9, "east"),
            (2, "Mia", 0, None, "west"),
            (3, "O'Neil `\u00e9`", 1, 0.5, None),
            (4, "Zed", 1, 0.4, "east"),
            (5, "mo", 0, 2.0, "east"),
            (6, "Bo", 1, None, "west"),
        ),
    ),
}
_HEADER = """shape Row:
    id: Int
    n: Int | None
    s: Text | None
    b: Bool | None
    x: Float | None
    id_key = unique(id)
source t: Row = sqlite.table("t")

"""
_ALIASED_HEADER = _HEADER.replace('sqlite.table("t")', 'sqlite.table("t`x y")')
_PAIR_HEADER = """shape Pair:
    id: Int
    b: Bool | None
    c: Bool | None

source t: Pair = sqlite.table("t")

"""
_TYPES = {"id": "Int", "n": "Int", "s": "Text", "b": "Bool", "x": "Float"}
_COLUMN_TYPES = {**_TYPES, "c": "Bool"}
_FIXTURE_COLUMNS = {"rows": tuple(_TYPES), "bool-pairs": ("id", "b", "c")}


@dataclass(frozen=True, slots=True)
class _Cell:
    name: str
    program: str
    columns: tuple[str, ...]
    rows: tuple[tuple[object, ...], ...]
    ordered: bool
    fixture: str = "rows"
    # The `where` condition of a cell that selects only `id`.
    condition: str | None = None
    # A project cell's query arguments in declaration order; None for a file.
    arguments: tuple[object, ...] | None = None


@dataclass(frozen=True, slots=True)
class _Record:
    """What one native run returned for the SQL bytes and parameters it ran."""

    sql: str
    columns: tuple[str, ...]
    rows: tuple[tuple[object, ...], ...]
    parameters: tuple[object, ...] = ()


def _q(*clauses: str, header: str = _HEADER, parameters: str = "") -> str:
    head = f"query q{parameters}:\n    from t\n"
    return header + head + "".join(f"    {c}\n" for c in clauses)


def _b(head: str, *items: str) -> str:
    return head + ":" + "".join(f"\n        {item}" for item in items)


def _ids(*values: object) -> tuple[tuple[object, ...], ...]:
    return tuple((value,) for value in values)


def _where(name: str, condition: str, *ids: object, fixture: str = "rows") -> _Cell:
    header = _PAIR_HEADER if fixture == "bool-pairs" else _HEADER
    program = _q(f"where {condition}", _b("select", "id"), header=header)
    return _Cell(name, program, ("id",), _ids(*ids), False, fixture, condition)


def _order(name: str, keys: tuple[str, ...], *ids: int) -> _Cell:
    return _Cell(
        name, _q(_b("select", "id"), _b("order by", *keys)), ("id",), _ids(*ids), True
    )


def _first(name: str, key: str, *ids: int) -> _Cell:
    return _order(name, (f"{key} nulls first", "id"), *ids)


_LITERALS = (
    "id",
    "big = 9223372036854775807",
    "zero = 0",
    "half = Float(1.5)",
    "nought = Float(0.0)",
    'quote = "O\'Neil"',
    'wide = "\u00e9\u4e2d\U0001f600"',
    "truth = True",
    "falsity = False",
)
_MATRIX: tuple[_Cell, ...] = (
    _Cell(
        "select-every-type", _q(_b("select", *_TYPES)), tuple(_TYPES), _READBACK, False
    ),
    _Cell(
        "select-literals",
        _q("where id == 1", _b("select", *_LITERALS)),
        tuple(item.split(" = ")[0] for item in _LITERALS),
        ((1, INT_MAX, 0, 1.5, 0.0, "O'Neil", "\u00e9\u4e2d\U0001f600", 1, 0),),
        False,
    ),
    _Cell(
        "select-multiplicity",
        _q(_b("select", "n", "s")),
        ("n", "s"),
        (
            (INT_MIN, "a"),
            (INT_MAX, "A"),
            (0, "\u00e9"),
            (None, "e\u0301"),
            (7, None),
            (7, "\u4e2d"),
            (7, "\u4e2d"),
            (None, "\U0001f600"),
            (1, ""),
        ),
        False,
    ),
    _Cell(
        "select-bool-results",
        _q(
            _b("select", "id", "yes = b == True", "flip = not b", "missing = x is None")
        ),
        ("id", "yes", "flip", "missing"),
        (
            (1, 1, 0, 0),
            (2, 0, 1, 0),
            (3, None, None, 0),
            (4, 1, 0, 0),
            (5, 0, 1, 1),
            (6, 1, 0, 0),
            (7, 1, 0, 0),
            (8, None, None, 1),
            (9, 0, 1, 0),
        ),
        False,
    ),
    _Cell(
        "select-connectives",
        _q(
            _b(
                "select",
                "id",
                "both = b and (x is not None)",
                "either = b or (x is None)",
            )
        ),
        ("id", "both", "either"),
        (
            (1, 1, 1),
            (2, 0, 0),
            (3, None, None),
            (4, 1, 1),
            (5, 0, 1),
            (6, 1, 1),
            (7, 1, 1),
            (8, 0, 1),
            (9, 0, 0),
        ),
        False,
    ),
    _where("where-int-ne", "n != 7", 1, 2, 3, 9),
    _where("where-int-lt", "n < 0", 1),
    _where("where-int-le", "n <= 0", 1, 3),
    _where("where-int-gt", "n > 7", 2),
    _where("where-int-ge-max", "n >= 9223372036854775807", 2),
    _where("where-text-lt-case", 'n is not None and s < "a"', 2, 9),
    _where("where-text-gt-non-ascii", 's > "z"', 3, 6, 7, 8),
    _where("where-text-ge-combining", 's >= "e"', 3, 4, 6, 7, 8),
    _where("where-text-le-empty", 's <= ""', 9),
    _where("where-text-ne", 's != "a"', 2, 3, 4, 6, 7, 8, 9),
    _where("where-bool-bare", "b", 1, 4, 6, 7),
    _where("where-bool-not", "not b", 2, 5, 9),
    _where("where-bool-ne", "b != False", 1, 4, 6, 7),
    _where("where-bool-none", "b is None", 3, 8),
    _where("where-bool-not-none", "b is not None", 1, 2, 4, 5, 6, 7, 9),
    # Bool order: FALSE before TRUE, and NULL is unknown, so never kept.
    _where("where-bool-lt-true", "b < True", 2, 5, 9),
    _where("where-bool-lt-false", "b < False"),
    _where("where-bool-le-true", "b <= True", 1, 2, 4, 5, 6, 7, 9),
    _where("where-bool-le-false", "b <= False", 2, 5, 9),
    _where("where-bool-gt-false", "b > False", 1, 4, 6, 7),
    _where("where-bool-gt-true", "b > True"),
    _where("where-bool-ge-false", "b >= False", 1, 2, 4, 5, 6, 7, 9),
    _where("where-bool-ge-true", "b >= True", 1, 4, 6, 7),
    _where("where-bool-pair-lt", "b < c", 2, fixture="bool-pairs"),
    _where("where-bool-pair-le", "b <= c", 1, 2, 5, fixture="bool-pairs"),
    _where("where-bool-pair-gt", "b > c", 4, fixture="bool-pairs"),
    _where("where-bool-pair-ge", "b >= c", 1, 4, 5, fixture="bool-pairs"),
    _where("where-int-not-none", "n is not None", 1, 2, 3, 5, 6, 7, 9),
    _where("where-text-none", "s is None", 5),
    _where("where-text-not-none", "s is not None", 1, 2, 3, 4, 6, 7, 8, 9),
    _where("where-float-none", "x is None", 5, 8),
    _where("where-float-not-none", "x is not None", 1, 2, 3, 4, 6, 7, 9),
    _where("where-float-eq-zero", "x == 0.0", 3, 4),
    _where("where-float-lt", "x < 0.5", 1, 3, 4),
    _where("where-float-le-zero", "x <= 0.0", 1, 3, 4),
    _where("where-float-gt-zero", "x > 0.0", 2, 6, 7, 9),
    _where("where-float-ge", "x >= 2.5", 2, 6, 7),
    _where("where-float-ne", "x != 1.0", 1, 2, 3, 4, 6, 7),
    _where("where-three-valued", '(n > 0 or s == "a") and not (b == False)', 1, 6, 7),
    _where("where-or-none", "b or x is None", 1, 4, 5, 6, 7, 8),
    _where("where-not-or", 'not (s == "a" or n is None)', 2, 3, 6, 7, 9),
    _order("order-int-asc", ("n", "id"), 1, 3, 9, 5, 6, 7, 2, 4, 8),
    _order("order-int-desc", ("n desc", "id"), 2, 5, 6, 7, 9, 3, 1, 4, 8),
    _order("order-text-asc", ("s", "id"), 9, 2, 1, 4, 3, 6, 7, 8, 5),
    _order("order-text-desc", ("s desc", "id"), 8, 6, 7, 3, 4, 1, 2, 9, 5),
    _order("order-bool-asc", ("b", "id"), 2, 5, 9, 1, 4, 6, 7, 3, 8),
    _order("order-bool-desc", ("b desc", "id"), 1, 4, 6, 7, 2, 5, 9, 3, 8),
    _order("order-float-asc", ("x", "id"), 1, 3, 4, 9, 6, 7, 2, 5, 8),
    _order("order-float-desc", ("x desc", "id"), 2, 6, 7, 9, 3, 4, 1, 5, 8),
    _first("order-int-nulls-first", "n", 4, 8, 1, 3, 9, 5, 6, 7, 2),
    _first("order-int-desc-nulls-first", "n desc", 4, 8, 2, 5, 6, 7, 9, 3, 1),
    _first("order-text-nulls-first", "s", 5, 9, 2, 1, 4, 3, 6, 7, 8),
    _first("order-text-desc-nulls-first", "s desc", 5, 8, 6, 7, 3, 4, 1, 2, 9),
    _first("order-bool-nulls-first", "b", 3, 8, 2, 5, 9, 1, 4, 6, 7),
    _first("order-bool-desc-nulls-first", "b desc", 3, 8, 1, 4, 6, 7, 2, 5, 9),
    _first("order-float-nulls-first", "x", 5, 8, 1, 3, 4, 9, 6, 7, 2),
    _first("order-float-desc-nulls-first", "x desc", 5, 8, 2, 6, 7, 9, 3, 4, 1),
    _order("order-two-keys", ("b", "x desc", "id"), 2, 9, 5, 6, 7, 4, 1, 3, 8),
    _order("order-id-desc", ("id desc",), 9, 8, 7, 6, 5, 4, 3, 2, 1),
    _Cell(
        "order-field-not-output",
        _q(_b("select", "id", "N = s"), _b("order by", "n", "id")),
        ("id", "N"),
        (
            (1, "a"),
            (3, "\u00e9"),
            (9, ""),
            (5, None),
            (6, "\u4e2d"),
            (7, "\u4e2d"),
            (2, "A"),
            (4, "e\u0301"),
            (8, "\U0001f600"),
        ),
        True,
    ),
    _Cell(
        "limit-three",
        _q(_b("select", "id"), _b("order by", "id"), "limit 3"),
        ("id",),
        _ids(1, 2, 3),
        True,
    ),
    _Cell(
        "limit-zero",
        _q(_b("select", "id"), _b("order by", "id"), "limit 0"),
        ("id",),
        (),
        True,
    ),
    _Cell(
        "limit-keeps-duplicates",
        _q("where n == 7", _b("select", "n", "s"), _b("order by", "s"), "limit 2"),
        ("n", "s"),
        ((7, "\u4e2d"), (7, "\u4e2d")),
        True,
    ),
    _Cell(
        "limit-nulls-first",
        _q(_b("select", "id"), _b("order by", "x desc nulls first", "id"), "limit 1"),
        ("id",),
        _ids(5),
        True,
    ),
    _Cell(
        "limit-nulls-last",
        _q(_b("select", "id"), _b("order by", "x desc", "id"), "limit 1"),
        ("id",),
        _ids(2),
        True,
    ),
    _Cell(
        "limit-max",
        _q(_b("select", "id"), "limit 9223372036854775807"),
        ("id",),
        _ids(1, 2, 3, 4, 5, 6, 7, 8, 9),
        False,
    ),
    _Cell(
        "count-each-type",
        _q(
            _b(
                "select",
                "rows = count()",
                "ns = count(n)",
                "ss = count(s)",
                "bs = count(b)",
                "xs = count(x)",
            )
        ),
        ("rows", "ns", "ss", "bs", "xs"),
        ((9, 7, 8, 7, 7),),
        False,
    ),
    _Cell(
        "min-max-extremes",
        _q(_b("select", "lo = min(n)", "hi = max(n)", "flo = min(x)", "fhi = max(x)")),
        ("lo", "hi", "flo", "fhi"),
        ((INT_MIN, INT_MAX, -0.5, 1e300),),
        False,
    ),
    _Cell(
        "aggregate-no-rows",
        _q(
            "where id > 100",
            _b(
                "select",
                "rows = count()",
                "seen = count(n)",
                "lo = min(n)",
                "hi = max(x)",
            ),
        ),
        ("rows", "seen", "lo", "hi"),
        ((0, 0, None, None),),
        False,
    ),
    _Cell(
        "group-no-rows",
        _q("where id > 100", _b("group by", "s"), _b("select", "s", "rows = count()")),
        ("s", "rows"),
        (),
        False,
    ),
    _Cell(
        "aggregate-only-nulls",
        _q(
            "where x is None",
            _b(
                "select", "rows = count()", "lo = min(x)", "hi = max(x)", "top = max(n)"
            ),
        ),
        ("rows", "lo", "hi", "top"),
        ((2, None, None, 7),),
        False,
    ),
    _Cell(
        "group-text",
        _q(_b("group by", "s"), _b("select", "s", "rows = count()", "hi = max(n)")),
        ("s", "rows", "hi"),
        (
            ("a", 1, INT_MIN),
            ("A", 1, INT_MAX),
            ("\u00e9", 1, 0),
            ("e\u0301", 1, None),
            (None, 1, 7),
            ("\u4e2d", 2, 7),
            ("\U0001f600", 1, None),
            ("", 1, 1),
        ),
        False,
    ),
    _Cell(
        "group-bool",
        _q(_b("group by", "b"), _b("select", "b", "rows = count()", "lo = min(x)")),
        ("b", "rows", "lo"),
        ((0, 3, 1.0), (1, 4, -0.5), (None, 2, 0.0)),
        False,
    ),
    _Cell(
        "group-float-zero",
        _q(_b("group by", "x"), _b("select", "x", "rows = count()")),
        ("x", "rows"),
        ((-0.5, 1), (1e300, 1), (0.0, 2), (None, 2), (2.5, 2), (1.0, 1)),
        False,
    ),
    _Cell(
        "group-int-null-key",
        _q(_b("group by", "n"), _b("select", "n", "rows = count()", "xs = count(x)")),
        ("n", "rows", "xs"),
        (
            (INT_MIN, 1, 1),
            (INT_MAX, 1, 1),
            (0, 1, 1),
            (None, 2, 1),
            (7, 3, 2),
            (1, 1, 1),
        ),
        False,
    ),
    _Cell(
        "group-two-keys",
        _q(_b("group by", "b", "n"), _b("select", "b", "n", "rows = count()")),
        ("b", "n", "rows"),
        (
            (1, INT_MIN, 1),
            (0, INT_MAX, 1),
            (None, 0, 1),
            (1, None, 1),
            (0, 7, 1),
            (1, 7, 2),
            (None, None, 1),
            (0, 1, 1),
        ),
        False,
    ),
    _Cell(
        "group-order-by-count",
        _q(
            "where n is not None",
            _b("group by", "b"),
            _b("select", "b", 'tag = "k"', "rows = count()", "lo = min(n)"),
            _b("order by", "rows desc", "b"),
        ),
        ("b", "tag", "rows", "lo"),
        ((0, "k", 3, 1), (1, "k", 3, INT_MIN), (None, "k", 1, 0)),
        True,
    ),
    _Cell(
        "group-order-by-max",
        _q(
            _b("group by", "s"),
            _b("select", "s", "hi = max(x)"),
            _b("order by", "hi desc", "s"),
        ),
        ("s", "hi"),
        (
            ("A", 1e300),
            ("\u4e2d", 2.5),
            ("", 1.0),
            ("e\u0301", 0.0),
            ("\u00e9", 0.0),
            ("a", -0.5),
            ("\U0001f600", None),
            (None, None),
        ),
        True,
    ),
    _Cell(
        "group-order-by-key-desc",
        _q(
            _b("group by", "b"),
            _b("select", "b", "rows = count()"),
            _b("order by", "b desc"),
        ),
        ("b", "rows"),
        ((1, 4), (0, 3), (None, 2)),
        True,
    ),
    _Cell(
        "group-limit",
        _q(
            _b("group by", "n"),
            _b("select", "n", "rows = count()"),
            _b("order by", "rows desc", "n"),
            "limit 2",
        ),
        ("n", "rows"),
        ((7, 3), (None, 2)),
        True,
    ),
)
# Each premise control breaks one premise of the SQLite rules on purpose: the
# premise is the caller's, and this is what the SQL then means.
_PREMISES: tuple[_Cell, ...] = (
    _Cell(
        "premise-nocase-merges-case",
        _q('where s == "a"', _b("select", "id")),
        ("id",),
        _ids(1, 2),
        False,
        "nocase",
    ),
    _Cell(
        "premise-bool-two-bare",
        _q("where b", _b("select", "id")),
        ("id",),
        _ids(1, 2),
        False,
        "bool-two",
    ),
    _Cell(
        "premise-bool-two-eq-true",
        _q("where b == True", _b("select", "id")),
        ("id",),
        _ids(2),
        False,
        "bool-two",
    ),
    _Cell(
        "premise-real-infinity-kept-nan-null",
        _q(_b("select", "id", "x")),
        ("id", "x"),
        ((1, math.inf), (2, -math.inf), (3, None)),
        False,
        "real-edges",
    ),
)
# Equality cells whose expected bag the pure BAG/NULL oracle derives from the
# fixture rows: `==` keeps TRUE rows, `not (==)` keeps FALSE rows.
_EQUALITIES = (
    ("n", "7", 7),
    ("n", "0", 0),
    ("n", "9223372036854775807", INT_MAX),
    ("s", '"a"', "a"),
    ("s", '"A"', "A"),
    ("s", '"\u00e9"', "\u00e9"),
    ("s", '"e\u0301"', "e\u0301"),
    ("s", '""', ""),
    ("b", "True", True),
    ("b", "False", False),
)


def _scalar(field: str, value: object) -> oracle.ProjectBagNullScalar:
    if value is None:
        return oracle.project_bag_null()
    if field == "b":
        assert value in (0, 1, True, False)
        return oracle.project_bag_bool(bool(value))
    if type(value) is int:
        return oracle.project_bag_int(value)
    assert type(value) is str
    return oracle.project_bag_text(value)


def _oracle_cells() -> tuple[_Cell, ...]:
    position = tuple(_TYPES).index
    cells: list[_Cell] = []
    for field, spelling, value in _EQUALITIES:
        truths = [
            (
                row[0],
                oracle.evaluate_project_bag_null_equality(
                    _scalar(field, row[position(field)]), _scalar(field, value)
                ),
            )
            for row in _ROWS
        ]
        for prefix, condition, keep in (
            ("oracle-eq", f"{field} == {spelling}", oracle.ProjectBagNullTruth.TRUE),
            (
                "oracle-not-eq",
                f"not ({field} == {spelling})",
                oracle.ProjectBagNullTruth.FALSE,
            ),
        ):
            ids = (identifier for identifier, truth in truths if truth is keep)
            cells.append(_where(f"{prefix}-{field}-{len(cells) // 2}", condition, *ids))
    return tuple(cells)


# Python's own comparison of two values of one type is the order oracle: Int
# and Float by value (`-0.0 == 0.0`), Text by code point, which BINARY UTF-8
# order keeps, and Bool with FALSE before TRUE. NULL makes a comparison unknown.
_PYTHON_OPERATORS: dict[str, Callable[[Any, Any], object]] = {
    "==": operator.eq,
    "!=": operator.ne,
    "<": operator.lt,
    "<=": operator.le,
    ">": operator.gt,
    ">=": operator.ge,
}
_NULL_TESTS = ("is None", "is not None")
_OUTPUTS = {
    "==": "eq",
    "!=": "ne",
    "<": "lt",
    "<=": "le",
    ">": "gt",
    ">=": "ge",
    "is None": "missing",
    "is not None": "present",
}


def _python_value(field: str, raw: object) -> object:
    if raw is None or _COLUMN_TYPES[field] != "Bool":
        return raw
    assert raw in (0, 1)
    return bool(raw)


def _python_truth(left: object, spelling: str, right: object) -> bool | None:
    if spelling in _NULL_TESTS:
        return (left is None) is (spelling == "is None")
    if left is None or right is None:
        return None
    return bool(_PYTHON_OPERATORS[spelling](left, right))


def _sql_truth(truth: bool | None) -> int | None:
    return None if truth is None else int(truth)


def _python_cells() -> tuple[_Cell, ...]:
    """SELECT cells whose expected values Python's operators derive from the
    fixture rows: each emitted comparison and NULL test of each value type
    against one literal, and the two Bool fields against each other."""

    position = tuple(_TYPES).index
    cells: list[_Cell] = []
    for field, literal in (("n", "7"), ("s", '"a"'), ("b", "True"), ("x", "0.0")):
        spellings = (*_COMPARISONS, *_NULL_TESTS)
        items = tuple(
            f"{_OUTPUTS[spelling]} = {field} {spelling}"
            + ("" if spelling in _NULL_TESTS else f" {literal}")
            for spelling in spellings
        )
        value = ast.literal_eval(literal)
        rows = tuple(
            (
                row[0],
                *(
                    _sql_truth(
                        _python_truth(
                            _python_value(field, row[position(field)]), spelling, value
                        )
                    )
                    for spelling in spellings
                ),
            )
            for row in _ROWS
        )
        columns = ("id", *(_OUTPUTS[spelling] for spelling in spellings))
        name = f"python-select-{_TYPES[field].lower()}"
        cells.append(_Cell(name, _q(_b("select", "id", *items)), columns, rows, False))
    spellings = tuple(_COMPARISONS)
    rows = tuple(
        (
            identifier,
            *(
                _sql_truth(
                    _python_truth(
                        _python_value("b", b), spelling, _python_value("c", c)
                    )
                )
                for spelling in spellings
            ),
        )
        for identifier, b, c in _PAIRS
    )
    items = tuple(f"{_OUTPUTS[spelling]} = b {spelling} c" for spelling in spellings)
    cells.append(
        _Cell(
            "python-select-bool-pair",
            _q(_b("select", "id", *items), header=_PAIR_HEADER),
            ("id", *(_OUTPUTS[spelling] for spelling in spellings)),
            rows,
            False,
            "bool-pairs",
        )
    )
    return tuple(cells)


_LAW_CELLS = _MATRIX + _oracle_cells() + _python_cells()


def _values(fixture: str, field: str, b: object) -> list[object]:
    """`field` of each row of `fixture` in the `group by b` group `b`."""

    _table, _schema, rows = _FIXTURES[fixture]
    at, key = tuple(_TYPES).index(field), tuple(_TYPES).index("b")
    return [row[at] for row in rows if row[key] == b]


def _avg(values: Sequence[object]) -> float | None:
    """`avg` of an Int field: compensated summation divided by the count,
    which SQLite's `AVG(CAST(x AS REAL))` equalled in every S05 case. Plain
    left-to-right summation is no oracle: it differs in the last bits, or more
    when values cancel (the lead's `avg` ruling under PL.47)."""

    present = [float(value) for value in values if isinstance(value, int)]
    return math.fsum(present) / len(present) if present else None


# The T2 forms (PL.47, S10), each cell run as a single file and as a project
# module. They stay out of `_LAW_CELLS`, whose PostgreSQL replay
# `postgres_replay_v1.json` binds; R1's `postgres_replay_r1.json` binds them.
# Each comparisons cell writes HAVING's six comparisons of one type with `and`
# and `or`; an output named like a column (`n`, `x`) or `TRUE` would change the
# result if HAVING read an output alias or a Bool literal as a name.
_T2_CELLS: tuple[_Cell, ...] = (
    _Cell(
        "t2-count-distinct-every-type",
        _q(
            _b(
                "select",
                *(f"d{f} = count_distinct({f})" for f in ("id", "n", "s", "b")),
            )
        ),
        ("did", "dn", "ds", "db"),
        ((9, 5, 7, 2),),
        False,
    ),
    _Cell(
        "t2-count-distinct-grouped-ordered",
        _q(
            _b("group by", "b"),
            _b("select", "b", "ds = count_distinct(s)"),
            _b("order by", "ds desc", "b"),
        ),
        ("b", "ds"),
        ((1, 3), (0, 2), (None, 2)),
        True,
    ),
    _Cell(
        "t2-avg-int-grouped",
        _q(_b("group by", "b"), _b("select", "b", "a = avg(n)", "e = avg(id)")),
        ("b", "a", "e"),
        tuple(
            (b, _avg(_values("rows", "n", b)), _avg(_values("rows", "id", b)))
            for b in (1, 0, None)
        ),
        False,
    ),
    _Cell(
        "t2-avg-int-cancelling",
        _q(_b("group by", "b"), _b("select", "b", "a = avg(n)")),
        ("b", "a"),
        tuple((b, _avg(_values("cancel", "n", b))) for b in (0, 1)),
        False,
        "cancel",
    ),
    _Cell(
        "t2-empty-input",
        _q(
            "where id > 100",
            _b("select", "a = avg(n)", "d = count_distinct(s)", "c = count()"),
        ),
        ("a", "d", "c"),
        ((None, 0, 0),),
        False,
    ),
    _Cell(
        "t2-all-null-input",
        _q("where n is None", _b("select", "a = avg(n)", "d = count_distinct(n)")),
        ("a", "d"),
        ((None, 0),),
        False,
    ),
    _Cell(
        "t2-having-outputs-named-like-columns",
        _q(
            _b("group by", "s"),
            _b("select", "s", "n = count()", "x = max(id)"),
            "having n > 1 or x == 9",
        ),
        ("s", "n", "x"),
        (("\u4e2d", 2, 7), ("", 1, 9)),
        False,
    ),
    _Cell(
        "t2-having-int-comparisons",
        _q(
            _b("group by", "b"),
            _b("select", "b", "c = count()"),
            "having c == 4 or c != 3 and c < 4 or c <= 2 and c > 1 and c >= 2",
        ),
        ("b", "c"),
        ((1, 4), (None, 2)),
        False,
    ),
    _Cell(
        "t2-having-float-comparisons",
        _q(
            _b("group by", "b"),
            _b("select", "b", "hi = max(x)"),
            "having hi == 2.5 or hi != 2.5 and hi > 1.0 and hi < 100.0"
            " or hi <= 0.0 and hi >= 0.0",
        ),
        ("b", "hi"),
        ((1, 2.5), (None, 0.0)),
        False,
    ),
    _Cell(
        "t2-having-text-comparisons",
        _q(
            _b("group by", "s"),
            _b("select", "s", "c = count()"),
            'having s == "a" or s != "A" and s < "b"'
            ' or s <= "" and s > "x" and s >= ""',
        ),
        ("s", "c"),
        (("a", 1), ("", 1)),
        False,
    ),
    _Cell(
        "t2-having-bool-comparisons",
        _q(
            _b("group by", "b"),
            _b("select", "b", "c = count()"),
            "having b == True or b != True and b < True"
            " or b <= False and b > False and b >= False",
        ),
        ("b", "c"),
        ((1, 4), (0, 3)),
        False,
    ),
    _Cell(
        "t2-having-bool-literal-beside-an-output-named-true",
        _q(
            _b("group by", "b"), _b("select", "b", "TRUE = count()"), "having b == True"
        ),
        ("b", "TRUE"),
        ((1, 4),),
        False,
    ),
    _Cell(
        "t2-having-avg-and-count-distinct",
        _q(
            _b("group by", "b"),
            _b("select", "b", "a = avg(id)", "d = count_distinct(s)"),
            "having a > 5.4 or d == 3",
        ),
        ("b", "a", "d"),
        ((1, 4.5, 3), (None, 5.5, 2)),
        False,
    ),
    _Cell(
        "t2-having-where-order-limit",
        _q(
            "where x is not None",
            _b("group by", "b"),
            _b("select", "b", "c = count()"),
            "having c > 1",
            _b("order by", "c desc", "b"),
            "limit 1",
        ),
        ("b", "c"),
        ((1, 4),),
        True,
    ),
)
# A Bool literal is written 1 or 0, so no output or column named `true` or
# `false`, in any letter case, stands in for it in `where` or `select`, as
# one stood in for B1's TRUE and FALSE. Each cell also runs as a project
# module; they stay out of `_LAW_CELLS`, whose PostgreSQL replay binds, and
# out of `_T2_CELLS`, which R1 replays.
_BOOL_NAME_CELLS: tuple[_Cell, ...] = (
    _Cell(
        "bool-literals-beside-outputs-named-true-and-false",
        _q(
            "where b == True or b == False",
            _b("select", "id", "TRUE = n", "FALSE = s", "yes = True", "no = False"),
        ),
        ("id", "TRUE", "FALSE", "yes", "no"),
        tuple((*row[:3], 1, 0) for row in _ROWS if row[3] is not None),
        False,
    ),
    _Cell(
        "bool-literals-beside-columns-named-true-and-false",
        _q(
            "where b == True or b == False and n == 7",
            _b("select", "id", "yes = True", "no = False"),
        ),
        ("id", "yes", "no"),
        tuple((i, 1, 0) for i in (1, 4, 5, 6, 7)),
        False,
        "bool-named-columns",
    ),
)

# Query parameters of each type with their arguments; -0.0 keeps its sign.
_PARAMETERS = (("n", 7), ("s", "a"), ("b", True), ("x", -0.0))


def _carried(value: object) -> object:
    """A bound argument as SQLite returns it: a `Bool` as 0 or 1."""

    return int(value) if type(value) is bool else value


def _parameter_cells() -> tuple[_Cell, ...]:
    """Project cells that read query parameters, with expected values from
    Python's operators: a parameter of each type in `select` (its value, each
    comparison with its field and one with the parameter on the left) and in
    `where`; an optional one bound to NULL and to a value; numbers given by
    first read, not declaration; the signed 64-bit extremes; a decomposed
    accent; and one in the `where` of an aggregated relation."""

    position = tuple(_TYPES).index
    spellings = tuple(_COMPARISONS)
    cells: list[_Cell] = []
    for field, value in _PARAMETERS:
        kind = _TYPES[field]
        raws = [(row[0], _python_value(field, row[position(field)])) for row in _ROWS]
        items = (
            "got = v",
            *(f"{_OUTPUTS[spelling]} = {field} {spelling} v" for spelling in spellings),
            f"rev = v < {field}",
        )
        rows = tuple(
            (
                identifier,
                _carried(value),
                *(_sql_truth(_python_truth(raw, s, value)) for s in spellings),
                _sql_truth(_python_truth(value, "<", raw)),
            )
            for identifier, raw in raws
        )
        columns = ("id", "got", *(_OUTPUTS[spelling] for spelling in spellings), "rev")
        signature = f"(v: {kind})"
        program = _q(_b("select", "id", *items), parameters=signature)
        name = f"project-parameter-select-{kind.lower()}"
        cells.append(_Cell(name, program, columns, rows, False, arguments=(value,)))
        kept = (i for i, raw in raws if _python_truth(value, "<=", raw) is True)
        program = _q(f"where v <= {field}", _b("select", "id"), parameters=signature)
        name = f"project-parameter-where-{kind.lower()}"
        cells.append(
            _Cell(name, program, ("id",), _ids(*kept), False, arguments=(value,))
        )
    program = _q(
        _b("select", "id", "missing = w is None", "eq = s == w"),
        parameters="(w: Text | None)",
    )
    for name, value in (("null", None), ("bound", "a")):
        rows = tuple(
            (row[0], int(value is None), _sql_truth(_python_truth(row[2], "==", value)))
            for row in _ROWS
        )
        cells.append(
            _Cell(
                f"project-parameter-optional-{name}",
                program,
                ("id", "missing", "eq"),
                rows,
                False,
                arguments=(value,),
            )
        )
    return (
        *cells,
        _Cell(
            "project-parameter-numbered-by-first-read",
            _q(
                "where n >= lo and n <= hi",
                _b("select", "id", "top = hi"),
                parameters="(lo: Int, hi: Int)",
            ),
            ("id", "top"),
            tuple((identifier, 7) for identifier in (3, 5, 6, 7, 9)),
            False,
            arguments=(0, 7),
        ),
        _Cell(
            "project-parameter-int-extremes",
            _q(
                "where n == lo or n == hi",
                _b("select", "id", "low = lo", "high = hi"),
                parameters="(lo: Int, hi: Int)",
            ),
            ("id", "low", "high"),
            ((1, INT_MIN, INT_MAX), (2, INT_MIN, INT_MAX)),
            False,
            arguments=(INT_MIN, INT_MAX),
        ),
        _Cell(
            "project-parameter-text-decomposed",
            _q("where s == v", _b("select", "id"), parameters="(v: Text)"),
            ("id",),
            _ids(4),
            False,
            arguments=("e\u0301",),
        ),
        _Cell(
            "project-parameter-where-grouped",
            _q(
                "where s != v",
                _b("group by", "b"),
                _b("select", "b", "rows = count()"),
                parameters="(v: Text)",
            ),
            ("b", "rows"),
            ((0, 2), (1, 3), (None, 2)),
            False,
            arguments=("a",),
        ),
    )


# A parameter as a grouped result, in the arguments that the SQL writes twice and as
# each count. They stay out of `_PROJECT_CELLS`, whose PostgreSQL replay binds.
_PARAMETER_PLACES = (
    _Cell(
        "project-parameter-grouped-result",
        _q(
            _b("group by", "b"),
            _b("select", "b", "rows = count()", "got = v"),
            parameters="(v: Float)",
        ),
        ("b", "rows", "got"),
        ((0, 3, -0.0), (1, 4, -0.0), (None, 2, -0.0)),
        False,
        arguments=(-0.0,),
    ),
    *(
        _Cell(
            f"project-parameter-text-calls-{name}",
            _q(
                _b(
                    "select",
                    "id",
                    "part = substr(s, start, length)",
                    'padded = lpad(old, 3, "0")',
                    "changed = replace(s, old, new)",
                ),
                parameters=("(start: Int, length: Int, old: Text, new: Text | None)"),
            ),
            ("id", "part", "padded", "changed"),
            tuple(
                (
                    row[0],
                    None
                    if row[2] is None
                    else str(row[2])[start - 1 : start - 1 + length],
                    old.rjust(3, "0"),
                    # SQL is NULL for a NULL replacement, matched or not.
                    None
                    if row[2] is None or new is None
                    else str(row[2]).replace(old, new),
                )
                for row in _ROWS
            ),
            False,
            arguments=(start, length, old, new),
        )
        for name, (start, length, old, new) in (
            ("bound", (1, 1, "a", "\U0001f600b")),
            ("null", (2, INT_MAX, "a", None)),
            ("past-the-end", (INT_MAX, 0, "A", "")),
        )
    ),
    *(
        _Cell(
            f"project-parameter-counts-{limit}",
            _q(
                _b(
                    "select",
                    "id",
                    "back = lag(id, k) window(order by id)",
                    "part = ntile(k) window(order by id)",
                    "own = nth_value(id, k) window(order by id)",
                    "low = min(id) window(order by id rows between p preceding"
                    " and k following)",
                ),
                "order by id",
                "limit m",
                parameters="(k: Int, p: Int, m: Int)",
            ),
            ("id", "back", "part", "own", "low"),
            tuple(
                (
                    identifier,
                    identifier - 2 if identifier > 2 else None,
                    1 if identifier <= 5 else 2,
                    2 if identifier >= 2 else None,
                    max(1, identifier - before),
                )
                for identifier in range(1, 10)
            )[:limit],
            True,
            arguments=(2, before, limit),
        )
        for before, limit in ((0, 0), (1, 4), (INT_MAX, INT_MAX))
    ),
)


# Aliased cells (PL.47) read the `aliased` table, whose contract maps each
# field to another column, so the SQL must name the contract's table and
# columns; the read runs again on a `COLLATE NOCASE` column.
_ALIASED_READ = _Cell(
    "project-aliased-read",
    _q(
        'where s != "a" and n is not None',
        _b("select", *_TYPES, 'low = s < "a"'),
        _b("order by", "s desc", "id"),
        header=_ALIASED_HEADER,
    ),
    (*_TYPES, "low"),
    (
        (6, 7, "\u4e2d", 1, 2.5, 0),
        (7, 7, "\u4e2d", 1, 2.5, 0),
        (3, 0, "\u00e9", None, 0.0, 0),
        (2, INT_MAX, "A", 0, 1e300, 1),
        (9, 1, "", 0, 1.0, 1),
    ),
    True,
    "aliased",
    arguments=(),
)
_ALIASED_CELLS = (
    _ALIASED_READ,
    replace(
        _ALIASED_READ, name=f"{_ALIASED_READ.name}-nocase", fixture="aliased-nocase"
    ),
    _Cell(
        "project-aliased-group-order-by-min",
        _q(
            "where x is not None",
            _b("group by", "b"),
            _b("select", "b", "rows = count()", "lo = min(n)", "hi = max(x)"),
            _b("order by", "lo", "b"),
            header=_ALIASED_HEADER,
        ),
        ("b", "rows", "lo", "hi"),
        ((1, 4, INT_MIN, 2.5), (None, 1, 0, 0.0), (0, 2, 1, 1e300)),
        True,
        "aliased",
        arguments=(),
    ),
)

# Project-only T2 cells (PL.47): `sum` of an Int over a one-sided
# `int_range`, at the bounds, in HAVING and ORDER BY and over no rows, and
# HAVING with a query parameter of each type.
_PROJECT_T2_CELLS = (
    _Cell(
        "project-t2-sum-up-to-the-bound",
        _q(_b("group by", "b"), _b("select", "b", "s = sum(n)", "c = count(n)")),
        ("b", "s", "c"),
        ((1, INT_MAX, 3), (0, 5, 2), (None, 0, 0)),
        False,
        "sum-up",
        arguments=(),
    ),
    _Cell(
        "project-t2-sum-down-to-the-bound",
        _q(_b("group by", "b"), _b("select", "b", "s = sum(n)")),
        ("b", "s"),
        ((1, INT_MIN), (0, 0)),
        False,
        "sum-down",
        arguments=(),
    ),
    _Cell(
        "project-t2-sum-having-order",
        _q(
            _b("group by", "b"),
            _b("select", "b", "s = sum(n)"),
            "having s > 0",
            _b("order by", "s desc"),
        ),
        ("b", "s"),
        ((1, INT_MAX), (0, 5)),
        True,
        "sum-up",
        arguments=(),
    ),
    _Cell(
        "project-t2-sum-empty-input",
        _q("where id > 100", _b("select", "s = sum(n)")),
        ("s",),
        ((0,),),
        False,
        "sum-up",
        arguments=(),
    ),
    _Cell(
        "project-t2-having-parameters",
        _q(
            _b("group by", "s", "b"),
            _b("select", "s", "b", "c = count()", "hi = max(x)"),
            "having c >= i and s != w and hi > f or b == k",
            parameters="(i: Int, w: Text, f: Float, k: Bool)",
        ),
        ("s", "b", "c", "hi"),
        (
            ("A", 0, 1, 1e300),
            (None, 0, 1, None),
            ("\u4e2d", 1, 2, 2.5),
            ("", 0, 1, 1.0),
        ),
        False,
        arguments=(2, "a", 0.0, False),
    ),
)


def _computed(
    fixture: str, *values: Callable[[int], int]
) -> tuple[tuple[object, ...], ...]:
    """Each row's `id` and Python's exact value of each function of its `n`,
    None where `n` is NULL."""

    rows = _FIXTURES[fixture][2]
    return tuple(
        (
            row[0],
            *(value(row[1]) if isinstance(row[1], int) else None for value in values),
        )
        for row in rows
    )


# The T4 forms (S14, Q2 T4 b), project mode only: range-proved `Int` `+`,
# `-`, `*`, unary `-` and `abs` in `select` and `where`, and in the argument
# of `avg` and `sum`. Each result is Python's exact `int`, so a REAL would
# fail the judge. They stay out of `_PROJECT_CELLS`, whose PostgreSQL replay
# R1 binds; R2's `postgres_replay_r2.json` binds each that PostgreSQL project
# emission writes, all but the minimum written as one signed literal (D78.15,
# D78.16). The `premise` cells break the declared range and show the harm
# the proof prevents: SQLite answers a REAL, with no error, for a `+`, `-`,
# `*` or unary `-` past signed 64 bits, and so does a `sum` of one.
_PROJECT_T4_CELLS: tuple[_Cell, ...] = (
    _Cell(
        "project-t4-select-at-the-bounds",
        _q(
            _b(
                "select",
                "id",
                "p = n + 1",
                "m = n - 1",
                "g = -n",
                "a = abs(n)",
                "z = -9223372036854775807 - 1",
                "k = -7 * 3",
            )
        ),
        ("id", "p", "m", "g", "a", "z", "k"),
        tuple(
            (*row, INT_MIN, -21)
            for row in _computed(
                "arith-edges",
                lambda n: n + 1,
                lambda n: n - 1,
                lambda n: -n,
                abs,
            )
        ),
        False,
        "arith-edges",
        arguments=(),
    ),
    _Cell(
        "project-t4-where",
        _q(
            "where n + 1 > 1 and -n < 0 and n * 1 != 0"
            " or abs(n) == 7 and n - 1 == 6 or n > -9223372036854775807 - 1 + 5",
            _b("select", "id"),
        ),
        ("id",),
        _ids(1, 3, 5),
        False,
        "arith-edges",
        arguments=(),
    ),
    _Cell(
        "project-t4-the-minimum-literal",
        _q(
            "where n > -9223372036854775808",
            _b("select", "id", "z = -9223372036854775808"),
        ),
        ("id", "z"),
        ((1, INT_MIN), (2, INT_MIN), (3, INT_MIN), (5, INT_MIN)),
        False,
        "arith-edges",
        arguments=(),
    ),
    _Cell(
        "project-t4-avg-at-the-bounds",
        _q(_b("group by", "b"), _b("select", "b", "a = avg(n - 1)")),
        ("b", "a"),
        tuple(
            (
                b,
                _avg(
                    [
                        v - 1
                        for v in _values("arith-edges", "n", b)
                        if isinstance(v, int)
                    ]
                ),
            )
            for b in (1, 0, None)
        ),
        False,
        "arith-edges",
        arguments=(),
    ),
    _Cell(
        "project-t4-sums-of-arithmetic",
        _q(
            _b("group by", "b"),
            _b(
                "select",
                "b",
                "s = sum(n * n)",
                "t = sum(n + 1)",
                "u = sum(-n)",
                "a = avg(n * 2)",
            ),
        ),
        ("b", "s", "t", "u", "a"),
        (
            (1, _ROOT**2 + 4, _ROOT + 4, -_ROOT - 2, _avg([2 * _ROOT, 4])),
            (0, 0, 1, 0, 0.0),
            (None, 1, 2, -1, 2.0),
        ),
        False,
        "arith-square",
        arguments=(),
    ),
    _Cell(
        "project-t4-select-squares",
        _q(_b("select", "id", "q = n * n", "r = -(n * n)")),
        ("id", "q", "r"),
        _computed("arith-square", lambda n: n * n, lambda n: -(n * n)),
        False,
        "arith-square",
        arguments=(),
    ),
    _Cell(
        "project-t4-premise-broken-range-gives-a-real",
        _q(_b("select", "id", "p = n + 1", "g = -n", "m = n - 1")),
        ("id", "p", "g", "m"),
        (
            (1, float(INT_MAX) + 1.0, -INT_MAX, INT_MAX - 1),
            (2, INT_MIN + 1, -float(INT_MIN), float(INT_MIN) - 1.0),
        ),
        False,
        "arith-broken",
        arguments=(),
    ),
    _Cell(
        "project-t4-premise-broken-range-squares-to-a-real",
        _q(_b("select", "id", "q = n * n")),
        ("id", "q"),
        ((1, float(INT_MAX) * float(INT_MAX)), (2, 1)),
        False,
        "arith-square-broken",
        arguments=(),
    ),
    _Cell(
        "project-t4-premise-broken-range-sums-a-real",
        _q(_b("select", "s = sum(n * n)")),
        ("s",),
        ((float(INT_MAX) * float(INT_MAX),),),
        False,
        "arith-square-broken",
        arguments=(),
    ),
)

# The window cells: rankings over ties and NULL keys, `Text` partition and
# order keys (again on the `nocase` fixture, where a key without `COLLATE
# BINARY` would tie `a` with `A`), count, min and max over each frame unit
# and bound kind, and `sum` over each monotone frame up to the signed 64-bit
# bounds. They stay out of `_PROJECT_CELLS`, whose R1 replay binds; R2's
# `postgres_replay_r2.json` binds each that PostgreSQL project emission
# writes.
_W = "window"
_WINDOW_BASE: tuple[_Cell, ...] = (
    _Cell(
        "project-window-rankings-over-ties-and-null-keys",
        _q(
            _b(
                "select",
                "id",
                f"r = rank() {_W}(order by n desc)",
                f"d = dense_rank() {_W}(order by n desc)",
                f"k = row_number() {_W}(order by n desc, id)",
            )
        ),
        ("id", "r", "d", "k"),
        (
            (1, 7, 5, 7),
            (2, 1, 1, 1),
            (3, 6, 4, 6),
            (4, 8, 6, 8),
            (5, 2, 2, 2),
            (6, 2, 2, 3),
            (7, 2, 2, 4),
            (8, 8, 6, 9),
            (9, 5, 3, 5),
        ),
        False,
        arguments=(),
    ),
    _Cell(
        "project-window-nulls-first-keys",
        _q(
            _b(
                "select",
                "id",
                *(
                    f"{field}{suffix} = rank()"
                    f" {_W}(order by {field}{direction} nulls first)"
                    for field in ("n", "s", "b", "x")
                    for suffix, direction in (("a", ""), ("d", " desc"))
                ),
            )
        ),
        ("id", "na", "nd", "sa", "sd", "ba", "bd", "xa", "xd"),
        (
            (1, 3, 9, 4, 7, 6, 3, 3, 9),
            (2, 9, 3, 3, 8, 3, 7, 9, 3),
            (3, 4, 8, 6, 5, 1, 1, 4, 7),
            (4, 1, 1, 5, 6, 6, 3, 4, 7),
            (5, 6, 4, 1, 1, 3, 7, 1, 1),
            (6, 6, 4, 7, 3, 6, 3, 7, 4),
            (7, 6, 4, 7, 3, 6, 3, 7, 4),
            (8, 1, 1, 9, 2, 1, 1, 1, 1),
            (9, 5, 7, 2, 9, 3, 7, 6, 6),
        ),
        False,
        arguments=(),
    ),
    _Cell(
        "project-window-text-keys-by-their-bytes",
        _q(
            _b(
                "select",
                "id",
                f"r = rank() {_W}(partition by b order by s)",
                f"d = dense_rank() {_W}(partition by b order by s desc)",
                f"c = count() {_W}(partition by s)",
                f"k = rank() {_W}(order by s)",
                f"g = count() {_W}(order by s groups between current row"
                " and current row)",
            )
        ),
        ("id", "r", "d", "c", "k", "g"),
        (
            (1, 1, 3, 1, 3, 1),
            (2, 2, 1, 1, 2, 1),
            (3, 1, 2, 1, 5, 1),
            (4, 2, 2, 1, 4, 1),
            (5, 3, 3, 1, 9, 1),
            (6, 3, 1, 2, 6, 2),
            (7, 3, 1, 2, 6, 2),
            (8, 2, 1, 1, 8, 1),
            (9, 1, 2, 1, 1, 1),
        ),
        False,
        arguments=(),
    ),
    _Cell(
        "project-window-rows-offsets",
        _q(
            _b(
                "select",
                "id",
                f"k = count(n) {_W}(order by id rows between 1 preceding"
                " and 1 following)",
                f"lo = min(n) {_W}(order by id rows between 2 preceding"
                " and current row)",
                f"hi = max(n) {_W}(order by id rows between current row"
                " and 2 following)",
            )
        ),
        ("id", "k", "lo", "hi"),
        (
            (1, 2, INT_MIN, INT_MAX),
            (2, 3, INT_MIN, INT_MAX),
            (3, 2, INT_MIN, 7),
            (4, 2, 0, 7),
            (5, 2, 0, 7),
            (6, 3, 7, 7),
            (7, 2, 7, 7),
            (8, 2, 7, 1),
            (9, 1, 1, 1),
        ),
        False,
        arguments=(),
    ),
    _Cell(
        "project-window-groups-and-range-frames",
        _q(
            _b(
                "select",
                "id",
                f"g = count() {_W}(order by b groups between 1 preceding"
                " and current row)",
                f"t = min(n) {_W}(order by b desc range between current row"
                " and unbounded following)",
                f"m = min(n) {_W}(order by b rows between unbounded preceding"
                " and unbounded following)",
            )
        ),
        ("id", "g", "t", "m"),
        (
            (1, 7, INT_MIN, INT_MIN),
            (2, 3, 0, INT_MIN),
            (3, 6, 0, INT_MIN),
            (4, 7, INT_MIN, INT_MIN),
            (5, 3, 0, INT_MIN),
            (6, 7, INT_MIN, INT_MIN),
            (7, 7, INT_MIN, INT_MIN),
            (8, 6, 0, INT_MIN),
            (9, 3, 0, INT_MIN),
        ),
        False,
        arguments=(),
    ),
    _Cell(
        "project-window-float-and-int-keys-and-following-offsets",
        _q(
            _b(
                "select",
                "id",
                f"a = count(n) {_W}(order by x, id rows between 1 following"
                " and 2 following)",
                f"z = count() {_W}(partition by x order by id rows between"
                " 1 preceding and 1 preceding)",
                f"p = rank() {_W}(partition by n order by x desc)",
            )
        ),
        ("id", "a", "z", "p"),
        (
            (1, 1, 0, 1),
            (2, 1, 0, 1),
            (3, 1, 0, 1),
            (4, 2, 1, 1),
            (5, 0, 0, 3),
            (6, 2, 0, 1),
            (7, 2, 1, 1),
            (8, 0, 1, 2),
            (9, 2, 0, 1),
        ),
        False,
        arguments=(),
    ),
    # PostgreSQL project emission accepts these Float arguments. The keyless
    # count() still has no read to anchor its result.
    _Cell(
        "project-window-float-arguments-and-an-empty-window",
        _q(
            _b(
                "select",
                "id",
                f"a = count(x) {_W}(order by x, id rows between 1 following"
                " and 2 following)",
                f"m = min(x) {_W}(order by b rows between unbounded preceding"
                " and unbounded following)",
                f"hi = max(x) {_W}(order by id rows between current row"
                " and 2 following)",
                f"c = count() {_W}()",
            )
        ),
        ("id", "a", "m", "hi", "c"),
        (
            (1, 2, -0.5, 1e300, 9),
            (2, 0, -0.5, 1e300, 9),
            (3, 2, -0.5, 0.0, 9),
            (4, 2, -0.5, 2.5, 9),
            (5, 0, -0.5, 2.5, 9),
            (6, 2, -0.5, 2.5, 9),
            (7, 1, -0.5, 2.5, 9),
            (8, 0, -0.5, 1.0, 9),
            (9, 2, -0.5, 1.0, 9),
        ),
        False,
        arguments=(),
    ),
    _Cell(
        "project-window-where-order-limit-around-windows",
        _q(
            "where n is not None",
            _b("select", "id", f"c = count(n) {_W}()", f"hi = max(n) {_W}()"),
            _b("order by", "id desc"),
            "limit 2",
        ),
        ("id", "c", "hi"),
        ((9, 7, INT_MAX), (7, 7, INT_MAX)),
        True,
        arguments=(),
    ),
    # Every monotone frame sums one sign up to the bound exactly.
    _Cell(
        "project-window-sum-up-to-the-bound-in-each-monotone-frame",
        _q(
            _b(
                "select",
                "id",
                f"a = sum(n) {_W}(partition by b order by id)",
                f"w = sum(n) {_W}(partition by b)",
                f"r = sum(n) {_W}(partition by b order by id rows between"
                " unbounded preceding and current row)",
                f"u = sum(n) {_W}(partition by b order by id rows between"
                " unbounded preceding and unbounded following)",
                f"g = sum(n) {_W}(partition by b order by id groups between"
                " unbounded preceding and current row)",
                f"h = sum(n) {_W}(partition by b order by id range between"
                " unbounded preceding and unbounded following)",
                f"q = sum(n) {_W}(partition by b order by id groups between"
                " unbounded preceding and unbounded following)",
            )
        ),
        ("id", "a", "w", "r", "u", "g", "h", "q"),
        tuple(
            (i, a, w, a, w, a, w, w)
            for i, a, w in (
                (1, INT_MAX - 7, INT_MAX),
                (2, INT_MAX - 4, INT_MAX),
                (3, INT_MAX, INT_MAX),
                (4, INT_MAX, INT_MAX),
                (5, 0, 5),
                (6, 5, 5),
                (7, 0, 0),
            )
        ),
        False,
        "sum-up",
        arguments=(),
    ),
    _Cell(
        "project-window-sum-down-to-the-bound",
        _q(
            _b(
                "select",
                "id",
                f"a = sum(n) {_W}(partition by b order by id)",
                f"w = sum(n) {_W}(partition by b)",
            )
        ),
        ("id", "a", "w"),
        (
            (1, INT_MIN + 7, INT_MIN),
            (2, INT_MIN + 4, INT_MIN),
            (3, INT_MIN, INT_MIN),
            (4, INT_MIN, INT_MIN),
            (5, 0, 0),
        ),
        False,
        "sum-down",
        arguments=(),
    ),
)
_WINDOW_CELLS = (
    *_WINDOW_BASE,
    *(
        replace(cell, name=f"{cell.name}-nocase", fixture="nocase")
        for cell in _WINDOW_BASE
        if cell.fixture == "rows"
        and re.search(r"\bs\b", cell.program.split("\nquery q", 1)[1])
    ),
)

# Project cells (PL.47): each single-file law and T2 cell's program as a
# project module, with the same oracle, and the parameter cells. Project SQL writes
# `COLLATE BINARY` where single files assume it, so each of these that reads
# `s` runs again on the `nocase` fixture with the same oracle; the `Bool` and
# `REAL` premise controls keep their meaning, as the contract assumes them.
_PROJECT_LAW_CELLS = (
    *(
        replace(cell, name=f"project-{cell.name}", arguments=())
        for cell in (*_LAW_CELLS, *_T2_CELLS)
    ),
    *_parameter_cells(),
    *_PROJECT_T2_CELLS,
)
_PROJECT_CELLS = (
    *_PROJECT_LAW_CELLS,
    *(
        replace(cell, name=f"{cell.name}-nocase", fixture="nocase")
        for cell in _PROJECT_LAW_CELLS
        if cell.fixture == "rows"
        and re.search(r"\bs\b", cell.program.split("\nquery q", 1)[1])
    ),
    *(
        replace(cell, name=f"project-{cell.name}", arguments=())
        for cell in (*_PREMISES, *_BOOL_NAME_CELLS)
        if cell.fixture != "nocase"
    ),
    *_ALIASED_CELLS,
)


# These cells have their own native result oracle. R1 and R2 keep the
# programs whose PostgreSQL SQL they replayed.
_PROJECT_DISTINCT_FLOAT = _Cell(
    "project-count-distinct-float",
    _q(_b("select", "d = count_distinct(x)")),
    ("d",),
    ((5,),),
    False,
    arguments=(),
)
_PROJECT_PREDICATES = (
    _PROJECT_DISTINCT_FLOAT,
    _Cell(
        "project-distinct-binary",
        _q("select distinct s", "order by s"),
        ("s",),
        _ids("", "A", "a", "e\u0301", "é", "中", "😀", None),
        True,
        "nocase",
        arguments=(),
    ),
    _Cell(
        "project-distinct-composite",
        _q("select distinct n, b, x"),
        ("n", "b", "x"),
        tuple(dict.fromkeys((n, b, x) for _, n, _, b, x in _READBACK)),
        False,
        arguments=(),
    ),
    _Cell(
        "project-distinct-null-limit",
        _q("select distinct n", "order by n desc", "limit 3"),
        ("n",),
        _ids(INT_MAX, 7, 1),
        True,
        arguments=(),
    ),
    _Cell(
        "project-distinct-repeated-key",
        _q("select distinct b, again = b", "order by b"),
        ("b", "again"),
        ((0, 0), (1, 1), (None, None)),
        True,
        arguments=(),
    ),
    _Cell(
        "project-boolean-range",
        _q(
            'where False <= b <= True and b not in (False,) and s in ("A", "中")',
            "select id",
        ),
        ("id",),
        _ids(6, 7),
        False,
        "nocase",
        arguments=(),
    ),
    _Cell(
        "project-text-between-in-no-case",
        _q('where "A" <= s <= "a" and s not in ("a", "B")', "select id"),
        ("id",),
        _ids(2),
        False,
        "nocase",
        arguments=(),
    ),
    _Cell(
        "project-between-in-unknown",
        _q(
            "where id <= 2",
            "select a = None <= id <= 1, b = id in (1, None), c = id not in (1, None)",
            "order by id",
        ),
        ("a", "b", "c"),
        ((None, 1, 0), (0, None, None)),
        True,
        arguments=(),
    ),
    _Cell(
        "project-parameter-reordered",
        _q(
            "where a <= id <= z and id in (z, a, 6)",
            "select id, p = b in (True, False)",
            "order by id",
            parameters="(z: Int, a: Int)",
        ),
        ("id", "p"),
        ((3, None), (6, 1), (8, None)),
        True,
        arguments=(8, 3),
    ),
    _Cell(
        "project-float-between-membership",
        _q(
            "where lo <= x <= hi and x in (zero, hi) and x not in (lo,)",
            "select id",
            "order by id",
            parameters="(zero: Float, lo: Float, hi: Float)",
        ),
        ("id",),
        _ids(3, 4, 6, 7),
        True,
        arguments=(-0.0, -0.5, 2.5),
    ),
)


_PROJECT_SCALARS = (
    _Cell(
        "project-ascii-case",
        _q(
            'select lo = lower(concat("É", s)), hi = upper(concat(s, "ß"))',
            "order by id",
        ),
        ("lo", "hi"),
        (
            ("Éa", "Aß"),
            ("Éa", "Aß"),
            ("Éé", "éß"),
            ("Ée\u0301", "E\u0301ß"),
            (None, None),
            ("É中", "中ß"),
            ("É中", "中ß"),
            ("É😀", "😀ß"),
            ("É", "ß"),
        ),
        True,
        "nocase",
        arguments=(),
    ),
    _Cell(
        "project-string-agg-text-and-duplicate-keys",
        _q('select words = string_agg(s, "|", order by s, s desc)'),
        ("words",),
        (("|A|a|e\u0301|é|中|中|😀",),),
        False,
        "nocase",
        arguments=(),
    ),
    _Cell(
        "project-string-agg-null-keys",
        _q('select words = string_agg(s, "|", order by b desc, id)'),
        ("words",),
        (("a|e\u0301|中|中|A||é|😀",),),
        False,
        arguments=(),
    ),
    *(
        _Cell(
            f"project-string-agg-{name}",
            _q(f"where {test}", 'select words = string_agg(s, "", order by id)'),
            ("words",),
            ((expected,),),
            False,
            arguments=(),
        )
        for name, test, expected in (
            ("empty", "id < 0", None),
            ("null", "s is None", None),
            ("blank", "id == 9", ""),
        )
    ),
    _Cell(
        "project-literal-suffix",
        _q('select a = ends_with(s, "a"), z = ends_with(s, "")', "order by id"),
        ("a", "z"),
        tuple(
            (int(s.endswith("a")), 1) if isinstance(s, str) else (None, None)
            for _, _, s, _, _ in _READBACK
        ),
        True,
        "nocase",
        arguments=(),
    ),
    _Cell(
        "project-like-escaped-and-unicode",
        _q(
            _b(
                "select",
                'a = s like "a%"',
                'single = s not like "_"',
                'escaped = concat(s, "%_*?[]!") like "%!%!_*?[]!!"',
                'padded = lpad(s, 1, "中")',
                "suffix = ends_with(word, s)",
            ),
            "order by id",
            parameters="(word: Text)",
        ),
        ("a", "single", "escaped", "padded", "suffix"),
        tuple(
            (None,) * 5
            if not isinstance(s, str)
            else (
                int(s.startswith("a")),
                int(len(s) != 1),
                1,
                s.rjust(1, "中"),
                int("中".endswith(s)),
            )
            for _, _, s, _, _ in _READBACK
        ),
        True,
        "nocase",
        arguments=("中",),
    ),
    _Cell(
        "project-filtered-count-and-tests",
        _q(
            _b(
                "select",
                "yes = any(o.b for o in group)",
                "every = all(o.b for o in group)",
                "paid = sum(1 for o in group if o.b)",
            ),
        ),
        ("yes", "every", "paid"),
        ((1, 0, 4),),
        False,
        arguments=(),
    ),
    _Cell(
        "project-empty-group-tests",
        _q(
            "where id < 0",
            "select yes = any(o.b for o in group), every = all(o.b for o in group)",
        ),
        ("yes", "every"),
        ((0, 1),),
        False,
        arguments=(),
    ),
    _Cell(
        "project-scalar-null-choice",
        _q(
            _b(
                "select",
                'chosen = s if b else "no"',
                'word = coalesce(None, s, "?")',
                'clean = nullif(s, "a")',
                'equal = same_value(s, "a")',
                "present = same_value(s, s)",
            ),
            "order by id",
        ),
        ("chosen", "word", "clean", "equal", "present"),
        tuple(
            (
                s if b else "no",
                s if s is not None else "?",
                None if s == "a" else s,
                int(s == "a"),
                1,
            )
            for _, _, s, b, _ in _READBACK
        ),
        True,
        "nocase",
        arguments=(),
    ),
    _Cell(
        "project-scalar-text",
        _q(
            _b(
                "select",
                'word = trim(concat(" ", s, " "))',
                'changed = replace(s, "a", "å")',
                'anywhere = contains(concat(s, "%_"), "%_")',
                'prefix = starts_with(s, "a")',
                'letters = len("é中")',
                'fragment = substr("é中😀", 2, 2)',
            ),
            "order by id",
        ),
        ("word", "changed", "anywhere", "prefix", "letters", "fragment"),
        tuple(
            (None, None, None, None, 3, "中😀")
            if not isinstance(s, str)
            else (s, s.replace("a", "å"), 1, int(s.startswith("a")), 3, "中😀")
            for _, _, s, _, _ in _READBACK
        ),
        True,
        "nocase",
        arguments=(),
    ),
    _Cell(
        "project-scalar-replace-null",
        _q(
            _b(
                "select",
                'gone = replace("ab", "", s)',
                'never = replace(s, "", None)',
                'kept = replace(s, "", "z")',
            ),
            "order by id",
        ),
        ("gone", "never", "kept"),
        tuple((None if s is None else "ab", None, s) for _, _, s, _, _ in _READBACK),
        True,
        arguments=(),
    ),
    # A single file takes only a literal search, so this cell has a parameter.
    _Cell(
        "project-scalar-replace-null-of-an-empty-value",
        _q(
            "where id >= low",
            _b(
                "select",
                'a = replace("ab", s, None)',
                'b = replace("ab", s, lower(s) if b else None)',
                'c = replace(replace("ab", s, s), s, "z")',
            ),
            "order by id",
            parameters="(low: Int)",
        ),
        ("a", "b", "c"),
        tuple(
            (None, None, None)
            if not isinstance(s, str)
            else (None, "ab" if b else None, "zb" if s == "a" else "ab")
            for _, _, s, b, _ in _READBACK
        ),
        True,
        arguments=(1,),
    ),
    _Cell(
        "project-scalar-nested-collation",
        _q(
            'where id >= low and (same_value(coalesce(s, "?"), "a") or same_value((s if b else None), "a"))',
            'select id, size = len(s), first = substr(s, 1, 1), replaced = replace(s, s, "A")',
            "order by id",
            parameters="(low: Int)",
        ),
        ("id", "size", "first", "replaced"),
        ((1, 1, "a", "A"),),
        True,
        "nocase",
        arguments=(1,),
    ),
    _Cell(
        "project-scalar-nullable-float",
        _q(
            "where id == 5",
            "select a = coalesce(x, nought), c = x if b else nought, d = nullif(nought, x)",
            parameters="(nought: Float)",
        ),
        ("a", "c", "d"),
        ((-0.0, -0.0, -0.0),),
        False,
        arguments=(-0.0,),
    ),
)

_PROJECT_JOINS = (
    _Cell(
        "join-comparisons-and-or",
        _q(
            "let p = t",
            "inner join p on t.s > p.s and t.id != p.id or t.id == p.id",
            "select a = t.id, b = p.id",
        ),
        ("a", "b"),
        tuple(
            (i, j)
            for i, _, s, _, _ in _READBACK
            for j, _, z, _, _ in _READBACK
            if i == j or isinstance(s, str) and isinstance(z, str) and s > z
        ),
        False,
        "nocase",
        arguments=(),
    ),
    _Cell(
        "right-join-real",
        _q(
            "let p = t",
            "right join p on t.x == p.x",
            "select a = t.id, b = p.id",
        ),
        ("a", "b"),
        (
            (1, 1),
            (2, 2),
            (3, 3),
            (3, 4),
            (4, 3),
            (4, 4),
            (None, 5),
            (6, 6),
            (6, 7),
            (7, 6),
            (7, 7),
            (None, 8),
            (9, 9),
        ),
        False,
        arguments=(),
    ),
    _Cell(
        "full-join-text-binary",
        _q(
            "let p = t",
            "full join p on t.s == p.s",
            "select a = t.id, b = p.id",
        ),
        ("a", "b"),
        (
            (1, 1),
            (2, 2),
            (3, 3),
            (4, 4),
            (5, None),
            (None, 5),
            (6, 6),
            (6, 7),
            (7, 6),
            (7, 7),
            (8, 8),
            (9, 9),
        ),
        False,
        "nocase",
        arguments=(),
    ),
    _Cell(
        "full-join-null-safe",
        _q(
            "let p = t",
            "full join p on same_value(t.s, p.s) and same_value(p.b, t.b)",
            "select a = t.id, b = p.id",
        ),
        ("a", "b"),
        (
            (1, 1),
            (2, 2),
            (3, 3),
            (4, 4),
            (5, 5),
            (6, 6),
            (6, 7),
            (7, 6),
            (7, 7),
            (8, 8),
            (9, 9),
        ),
        False,
        "nocase",
        arguments=(),
    ),
    _Cell(
        "cross-join-repeated-input",
        _q(
            "let p = t",
            "cross join p",
            "select a = t.id, b = p.id",
        ),
        ("a", "b"),
        tuple((a, b) for a in range(1, 10) for b in range(1, 10)),
        False,
        arguments=(),
    ),
)
_VALUE_WINDOWS = _Cell(
    "window-navigation-frame-and-distribution",
    _q(
        "where id <= 5",
        _b(
            "select",
            "id",
            'previous = lag(s, 1, "missing") window(order by id)',
            "following = lead(x, 2, None) window(order by id)",
            "present = lag(n, 0) window(order by id)",
            "initial = first_value(b) window(order by id)",
            "latest = last_value(s) window(order by id)",
            "second = nth_value(n, 2) window(order by id)",
            "bucket = ntile(2) window(order by id)",
            "fraction = percent_rank() window(order by id)",
            "distribution = cume_dist() window(order by id)",
        ),
        "order by id",
    ),
    (
        "id",
        "previous",
        "following",
        "present",
        "initial",
        "latest",
        "second",
        "bucket",
        "fraction",
        "distribution",
    ),
    (
        (1, "missing", 0.0, INT_MIN, 1, "a", None, 1, 0.0, 0.2),
        (2, "a", 0.0, INT_MAX, 1, "A", INT_MAX, 1, 0.25, 0.4),
        (3, "A", None, 0, 1, "é", INT_MAX, 1, 0.5, 0.6),
        (4, "é", None, None, 1, "e\u0301", INT_MAX, 2, 0.75, 0.8),
        (5, "e\u0301", None, 7, 1, None, INT_MAX, 2, 1.0, 1.0),
    ),
    True,
    arguments=(),
)
_NUMERIC_SCALARS = _Cell(
    "project-numeric-scalar",
    _q(
        "where id in (1, 2, 3, 4, 5)",
        _b(
            "select",
            "label = Text(n)",
            "wide = Float(n)",
            "direction = sign(n)",
            "positive = +n",
            "negative = -x",
            "magnitude = abs(x)",
            "minimum = -9223372036854775808",
        ),
        "order by id",
    ),
    ("label", "wide", "direction", "positive", "negative", "magnitude", "minimum"),
    (
        (str(INT_MIN), float(INT_MIN), -1, INT_MIN, 0.5, 0.5, INT_MIN),
        (str(INT_MAX), float(INT_MAX), 1, INT_MAX, -1e300, 1e300, INT_MIN),
        ("0", 0.0, 0, 0, -0.0, 0.0, INT_MIN),
        (None, None, None, None, -0.0, 0.0, INT_MIN),
        ("7", 7.0, 1, 7, None, None, INT_MIN),
    ),
    True,
    arguments=(),
)
_PROJECT_EXPRESSIONS = (
    _Cell(
        "project-lpad-none",
        _q('select padded = lpad(None, 3, "0")', "order by id"),
        ("padded",),
        ((None,),) * len(_READBACK),
        True,
        arguments=(),
    ),
    _Cell(
        "project-ranges-of-repeated-fields-and-branches",
        _q(
            _b(
                "select",
                "delta = n - n",
                "step = sign(n) + 1",
                "chars = coalesce(len(s), 0) * 2",
                "amount = (1 if b else 2) + 1",
            ),
            "order by id",
        ),
        ("delta", "step", "chars", "amount"),
        tuple(
            (
                0 if n is not None else None,
                (n > 0) - (n < 0) + 1 if isinstance(n, int) else None,
                len(s) * 2 if isinstance(s, str) else 0,
                2 if b else 3,
            )
            for _, n, s, b, _ in _READBACK
        ),
        True,
        arguments=(),
    ),
    _Cell(
        "project-sum-filtered-to-one-sign",
        _q(
            "where id > 2", "select paid = sum(o.id for o in group if o.id > 0 and o.b)"
        ),
        ("paid",),
        ((17,),),
        False,
        arguments=(),
    ),
)
_NUMERIC_AGGREGATES = (
    _Cell(
        "project-extrema-and-count-of-proved-arithmetic",
        _q("select nrows = count(n + 0), low = min(n + 0), high = max(n + 0)"),
        ("nrows", "low", "high"),
        ((7, INT_MIN, INT_MAX),),
        False,
        arguments=(),
    ),
    _Cell(
        "project-extrema-and-count-empty",
        _q(
            "where id < 1",
            "select nrows = count(n + 0), low = min(n + 0), high = max(n + 0)",
        ),
        ("nrows", "low", "high"),
        ((0, None, None),),
        False,
        arguments=(),
    ),
    _Cell(
        "project-count-and-average-windows",
        _q(
            _b(
                "select",
                "id",
                "letters = count(s) window()",
                "flags = count(b) window()",
                "running = avg(id) window(order by id)",
            ),
            "order by id",
        ),
        ("id", "letters", "flags", "running"),
        tuple((i, 8, 7, (i + 1) / 2) for i in range(1, 10)),
        True,
        arguments=(),
    ),
)
# The checked `Float` forms of a project: each operation, a check that a branch does not reach,
# `sum` and `avg` over groups, and both over windows. The results are Python's.
_FLOAT_CELLS = (
    _Cell(
        "project-float-arithmetic",
        _q(
            "where x * 2.0 > -2.0",
            _b(
                "select",
                "id",
                "a = x + 1.5",
                "s = 0.25 - x",
                "m = x * p",
                "d = x / 4.0",
                "nested = (x + 1.0) * 2.0 - x / 8.0",
            ),
            "order by id",
            parameters="(p: Float)",
        ),
        ("id", "a", "s", "m", "d", "nested"),
        tuple(
            (i, x + 1.5, 0.25 - x, x * 0.1, x / 4.0, (x + 1.0) * 2.0 - x / 8.0)
            for i, _, _, _, x in _READBACK
            if isinstance(x, float)
        ),
        True,
        arguments=(0.1,),
    ),
    _Cell(
        "project-float-checks-that-no-row-reaches",
        _q(
            _b(
                "select",
                "id",
                "inverse = 1.0 / x if x != 0.0 else 0.0",
                "never = Float(1.0) / 0.0 if id < 0 else x * 0.0",
                "nothing = x / 0.0 if x is None else None",
            ),
            "order by id",
        ),
        ("id", "inverse", "never", "nothing"),
        tuple(
            (
                i,
                1.0 / x if isinstance(x, float) and x else 0.0,
                x * 0.0 if isinstance(x, float) else None,
                None,
            )
            for i, _, _, _, x in _READBACK
        ),
        True,
        arguments=(),
    ),
    # A value of `and`, `or` or a range, and a test whose left operand holds a subquery: SQLite
    # would run the right operand or upper bound for the rows where `x` is zero.
    _Cell(
        "project-float-guards",
        _q(
            _b(
                "select",
                "id",
                "both = x != 0.0 and 1.0 / x > 0.5",
                "either = x == 0.0 or 1.0 / x > 0.5",
                "denied = not (x == 0.0 or 1.0 / x > 0.5)",
                "known = (id > 0 and x != 0.0 and 0.5 <= 1.0 / x <= 9.0) is not None",
                "left = 1.0 / x > 0.5 and b if x != 0.0 else b",
                "read = 1 if any(o.id == t.id and o.x != 0.0 for o in t)"
                " and 1.0 / x > 0.5 else 0",
                "unread = 1 if not any(o.id == t.id and o.x != 0.0 for o in t)"
                " or 1.0 / x > 0.5 else 0",
                "range = 0.1 <= abs(x) <= 1.0 / x",
                "beyond = not (0.1 <= abs(x) <= 1.0 / x)",
                "inside = 1 if (0.1 if any(o.id == t.id for o in t) else 0.2)"
                " <= abs(x) <= 1.0 / x else 0",
            ),
            "order by id",
        ),
        (
            *("id", "both", "either", "denied", "known", "left", "read", "unread"),
            *("range", "beyond", "inside"),
        ),
        (
            (1, 0, 0, 1, 1, 0, 0, 0, 0, 1, 0),
            (2, 0, 0, 1, 1, 0, 0, 0, 0, 1, 0),
            (3, 0, 1, 0, 1, None, 0, 1, 0, 1, 0),
            (4, 0, 1, 0, 1, 1, 0, 1, 0, 1, 0),
            (5, None, None, None, 0, 0, 0, 1, None, None, 0),
            (6, 0, 0, 1, 1, 0, 0, 0, 0, 1, 0),
            (7, 0, 0, 1, 1, 0, 0, 0, 0, 1, 0),
            (8, None, None, None, 0, None, 0, 1, None, None, 0),
            (9, 1, 1, 0, 1, 0, 1, 1, 1, 0, 1),
        ),
        True,
        arguments=(),
    ),
    _Cell(
        "project-float-guards-in-where",
        _q(
            "where (x != 0.0 and 1.0 / x > 0.5) is not None"
            " and (x == 0.0 or 1.0 / x > 0.5)"
            " and (0.1 <= abs(x) <= 1.0 / x) is not None",
            _b("select", "id"),
        ),
        ("id",),
        ((3,), (4,), (9,)),
        False,
        arguments=(),
    ),
    _Cell(
        "project-float-sum-and-average",
        _q(
            "group by b",
            _b("select", "b", "s = sum(x)", "a = avg(x)", "t = sum(x * 2.0)"),
            "having s < 1.0 or a > 1.0",
            "order by s desc",
        ),
        ("b", "s", "a", "t"),
        ((0, 1e300, 5e299, 2e300), (1, 4.5, 1.125, 9.0), (None, 0.0, 0.0, 0.0)),
        True,
        arguments=(),
    ),
    _Cell(
        "project-float-sum-and-average-of-no-value",
        _q("where x is None", "select s = sum(x), a = avg(x), n = count()"),
        ("s", "a", "n"),
        ((0.0, None, 2),),
        False,
        arguments=(),
    ),
    _Cell(
        "project-outputs-over-aggregates",
        _q(
            "group by b",
            _b(
                "select",
                "b",
                "mean = sum(x) / count(x)",
                "share = count(x) * Float(100.0) / count()",
                "spread = max(x) - min(x)",
                "missing = count() - count(x)",
                "known = coalesce(b, False)",
            ),
            "having mean >= 0.0 and share > 1.0",
            "order by mean desc",
        ),
        ("b", "mean", "share", "spread", "missing", "known"),
        (
            (0, 5e299, 200.0 / 3.0, 1e300, 1, 0),
            (1, 1.125, 100.0, 3.0, 0, 1),
            (None, 0.0, 50.0, 0.0, 1, 0),
        ),
        True,
        arguments=(),
    ),
    _Cell(
        "project-float-windows",
        _q(
            _b(
                "select",
                "id",
                f"s = sum(x) {_W}(partition by b order by id)",
                f"a = avg(x) {_W}(partition by b)",
            ),
            "order by id",
        ),
        ("id", "s", "a"),
        (
            (1, -0.5, 1.125),
            (2, 1e300, 5e299),
            (3, 0.0, 0.0),
            (4, -0.5, 1.125),
            (5, 1e300, 5e299),
            (6, 2.0, 1.125),
            (7, 4.5, 1.125),
            (8, 0.0, 0.0),
            (9, 1e300, 5e299),
        ),
        True,
        arguments=(),
    ),
)

# Single files assume a BINARY text column and have no header parameters.
_FILE_PREDICATES = tuple(
    replace(
        cell,
        name="file-" + cell.name.removeprefix("project-"),
        fixture="rows",
        arguments=None,
    )
    for cell in (*_PROJECT_PREDICATES, *_PROJECT_SCALARS, _NUMERIC_SCALARS)
    if cell.arguments == ()
)
_FILE_TEXT = (
    _Cell(
        "file-ascii-case-embedded-nul",
        _q("select hi = upper(s), lo = lower(upper(s))", "order by id"),
        ("hi", "lo"),
        (("A\0B", "a\0b"), ("中\0", "中\0")),
        True,
        "nul-in-text",
    ),
    _Cell(
        "file-string-agg-embedded-nul",
        _q('select words = string_agg(s, "|", order by id desc)'),
        ("words",),
        (("中\0|a\0b",),),
        False,
        "nul-in-text",
    ),
    _Cell(
        "file-literal-suffix-embedded-nul",
        _q('select a = ends_with(s, "a"), b = ends_with(s, "b")', "order by id"),
        ("a", "b"),
        ((0, 1), (0, 0)),
        True,
        "nul-in-text",
    ),
)


def _quotient(n: int, divisor: int) -> int:
    return abs(n) // abs(divisor) * (1 if (n < 0) == (divisor < 0) else -1)


def _remainder(n: int, divisor: int) -> int:
    return n - divisor * _quotient(n, divisor)


_EDGES = (INT_MAX, INT_MIN, -7, 7, 0, None)
# `Int` operations and sums without a declared range: checked as the SQL runs, as a
# single file does.
_INT_CELLS = (
    _Cell(
        "project-int-division",
        _q(
            _b(
                "select",
                "id",
                "half = n / 2",
                "odd = n % 2",
                "q = n / -7",
                "r = n % -7",
                "by = n / id",
                "of = 100 % (id - n / 2 * 0)",
                "whole = n % -1",
                "same = n / 3 * 3 + n % 3",
            ),
            "order by id",
        ),
        ("id", "half", "odd", "q", "r", "by", "of", "whole", "same"),
        tuple(
            (i, None, None, None, None, None, None, None, None)
            if n is None
            else (
                i,
                _quotient(n, 2),
                _remainder(n, 2),
                _quotient(n, -7),
                _remainder(n, -7),
                _quotient(n, i),
                100 % i,
                0,
                n,
            )
            for i, n in enumerate(_EDGES, 1)
        ),
        True,
        "int-edges",
        arguments=(),
    ),
    _Cell(
        "project-int-checks-that-no-row-reaches",
        _q(
            "where n / 2 != 3 or n is None",
            _b(
                "select",
                "id",
                "inverse = 100 / n if n != 0 else 0",
                "nothing = n / 0 if n is None else 1",
                "none = 5 % n if n is None else 1",
                "up = n + 1 if n < 0 else 0",
                "flag = n != 0 and 10 / n > 0",
            ),
            "order by id",
        ),
        ("id", "inverse", "nothing", "none", "up", "flag"),
        (
            (1, 0, 1, 1, 0, 0),
            (2, 0, 1, 1, INT_MIN + 1, 0),
            (3, -14, 1, 1, -6, 0),
            (5, 0, 1, 1, 0, 0),
            (6, 0, None, None, 0, None),
        ),
        True,
        "int-edges",
        arguments=(),
    ),
    _Cell(
        "project-int-split-sums",
        _q(
            "group by b",
            _b(
                "select",
                "b",
                "s = sum(n)",
                "triple = sum(id * 3)",
                "some = sum(i.n for i in group if i.id > 1)",
                "none = sum(i.n for i in group if i.id > 90)",
            ),
            "having s != 0",
            "order by s desc",
        ),
        ("b", "s", "triple", "some", "none"),
        ((1, INT_MAX, 30, 0, 0), (0, INT_MIN, 54, INT_MIN, 0)),
        True,
        "int-cancel",
        arguments=(),
    ),
    _Cell(
        "project-int-split-sum-of-no-value",
        _q("where n is None", _b("select", "s = sum(n)", "d = sum(n * n)")),
        ("s", "d"),
        ((0, 0),),
        True,
        "int-cancel",
        arguments=(),
    ),
    _Cell(
        "project-int-window-sums",
        _q(
            _b(
                "select",
                "id",
                f"run = sum(n) {_W}(order by id)",
                f"rest = sum(n) {_W}(order by id desc rows unbounded preceding)",
                f"moving = sum(n) {_W}(order by id rows between 1 preceding"
                " and current row)",
                f"ahead = sum(n) {_W}(order by id rows between 1 following"
                " and 3 following)",
                f"part = sum(n) {_W}(partition by b)",
            ),
            "order by id",
        ),
        ("id", "run", "rest", "moving", "ahead", "part"),
        (
            (1, INT_MAX, -1, INT_MAX, 0, INT_MAX),
            (2, INT_MAX - 1, INT_MIN, INT_MAX - 1, INT_MIN + 1, INT_MAX),
            (3, INT_MAX, INT_MIN + 1, 0, INT_MIN + 1, INT_MAX),
            (4, INT_MAX, INT_MIN, 1, INT_MIN, INT_MAX),
            (5, -1, INT_MIN, INT_MIN, 0, INT_MIN),
            (6, 0, 0, INT_MIN + 1, -1, INT_MIN),
            (7, -1, -1, 0, 0, INT_MIN),
        ),
        True,
        "int-cancel",
        arguments=(),
    ),
    # Keys that no range proves, by which SQLite sorts and groups the checked results.
    _Cell(
        "project-int-window-keys",
        _q(
            _b(
                "select",
                "id",
                f"place = rank() {_W}(order by n % id desc)",
                f"size = count() {_W}(partition by n / id)",
                f"back = sum(n) {_W}(order by 0 - id)",
                f"part = sum(n) {_W}(partition by n / id order by id * 3)",
            ),
            "order by id",
        ),
        ("id", "place", "size", "back", "part"),
        (
            (1, 3, 1, -1, INT_MAX),
            (2, 4, 4, INT_MIN, -1),
            (3, 1, 4, INT_MIN + 1, 0),
            (4, 7, 1, INT_MIN, 0),
            (5, 6, 1, INT_MIN, INT_MIN),
            (6, 1, 4, 0, 1),
            (7, 4, 4, -1, 0),
        ),
        True,
        "int-cancel",
        arguments=(),
    ),
    _Cell(
        "project-int-parameters",
        _q(
            "where n > p or n is None",
            _b("select", "id", "v = n + p", "w = p / 2", "z = n % p"),
            "order by id",
            parameters="(p: Int)",
        ),
        ("id", "v", "w", "z"),
        (
            (1, INT_MAX - 3, -1, 1),
            (4, 4, -1, 1),
            (5, -3, -1, 0),
            (6, None, -1, None),
        ),
        True,
        "int-edges",
        arguments=(-3,),
    ),
    _Cell(
        "project-int-over-aggregates",
        _q(
            "group by b",
            _b(
                "select",
                "b",
                "mean = sum(n) / count()",
                "more = count() + 1",
                "size = abs(max(n))",
                "down = -sum(id)",
            ),
            "order by b",
        ),
        ("b", "mean", "more", "size", "down"),
        (
            (0, _quotient(INT_MIN, 3), 4, 1, -18),
            (1, _quotient(INT_MAX, 4), 5, INT_MAX, -10),
        ),
        True,
        "int-cancel",
        arguments=(),
    ),
    # A bare `%` over the one value of another query too, whose range is proved.
    _Cell(
        "project-int-over-a-scalar-read",
        _q(
            _b(
                "select",
                "id",
                "v = id % (scalar some.m)",
                "w = (scalar some.m) % 4",
                "u = n / (scalar some.m)",
            ),
            "order by id",
        )
        + "\nquery some:\n    from t\n    select m = count()\n",
        ("id", "v", "w", "u"),
        tuple(
            (i, i % 6, 2, None if n is None else _quotient(n, 6))
            for i, n in enumerate(_EDGES, 1)
        ),
        True,
        "int-edges",
        arguments=(),
    ),
)
# A single file tests at run time what a project proves from a range, so the arithmetic,
# `sum` and `avg` cells hold there too, but for the ones that break the declared range.
_FILE_ARITHMETIC = tuple(
    replace(cell, name="file-" + cell.name.removeprefix("project-"), arguments=None)
    for cell in (*_PROJECT_T4_CELLS, *_FLOAT_CELLS, *_INT_CELLS)
    if cell.arguments == ()
    and "premise" not in cell.name
    and (_W not in cell.program or cell in _FLOAT_CELLS)
    and " for o in t)" not in cell.program  # a relation `any(...)`
    and "over-a" not in cell.name  # a file selects whole aggregates of its own rows
) + (
    # SQLite's own `sum` fails on the partial sums of these values, in one order or both.
    *(
        _Cell(
            f"file-{fixture}",
            _q("select s = sum(n)"),
            ("s",),
            ((total,),),
            False,
            fixture,
        )
        for fixture, total in (
            ("sum-mixed", INT_MAX),
            ("sum-mixed-reversed", INT_MAX),
            ("sum-down", INT_MIN),
            ("rows", 21),
        )
    ),
    _Cell(
        "file-filtered-sums",
        _q(
            _b(
                "select",
                "s = sum(i.n for i in group if i.b and i.id > 1)",
                "none = sum(i.n for i in group if i.id < 0)",
                "d = sum(i.id for i in group if i.id * 2 > 10)",
            )
        ),
        ("s", "none", "d"),
        ((14, 0, 30),),
        False,
    ),
    # Tied keys, a `None` key at both ends, each frame unit and both frame ends.
    _Cell(
        "file-float-window-frames",
        _q(
            "where id != 2",
            _b(
                "select",
                "id",
                f"peers = sum(x) {_W}(order by x)",
                f"each = sum(x) {_W}(order by x, id rows unbounded preceding)",
                f"groups = avg(x) {_W}(order by x groups between unbounded preceding"
                " and current row exclude no others)",
                f"first = avg(x) {_W}(order by x nulls first, id"
                " rows between unbounded preceding and current row)",
                f"every = sum(x) {_W}(order by x"
                " range between unbounded preceding and unbounded following)",
            ),
            "order by x, id",
        ),
        ("id", "peers", "each", "groups", "first", "every"),
        (
            (1, -0.5, -0.5, -0.5, -0.5, 5.5),
            (3, -0.5, -0.5, -0.5 / 3, -0.25, 5.5),
            (4, -0.5, -0.5, -0.5 / 3, -0.5 / 3, 5.5),
            (9, 0.5, 0.5, 0.125, 0.125, 5.5),
            (6, 5.5, 3.0, 5.5 / 6, 0.6, 5.5),
            (7, 5.5, 5.5, 5.5 / 6, 5.5 / 6, 5.5),
            (5, 5.5, 5.5, 5.5 / 6, None, 5.5),
            (8, 5.5, 5.5, 5.5 / 6, None, 5.5),
        ),
        True,
    ),
    # A named window over another, computed keys and arguments, and an order by the window.
    _Cell(
        "file-float-named-windows",
        _q(
            f"let w = {_W}(partition by n is None)",
            f"let v = {_W} w(order by id * 2 desc)",
            "where id != 2",
            _b(
                "select",
                "id",
                f"run = sum(x * 2.0) {_W} v",
                f"mean = avg(x) {_W} w",
            ),
            "order by run desc nulls first, id",
            "limit 5",
        ),
        ("id", "run", "mean"),
        (
            (3, 12.0, 1.1),
            (5, 12.0, 1.1),
            (6, 12.0, 1.1),
            (1, 11.0, 1.1),
            (7, 7.0, 1.1),
        ),
        True,
    ),
    _Cell(
        "file-int-beside-float",
        _q(
            "where id > 4",
            _b("select", "id", "s = id + x", "m = x * id", "d = 1 / Float(id)"),
        ),
        ("id", "s", "m", "d"),
        (
            (5, None, None, 1 / 5),
            (6, 8.5, 15.0, 1 / 6),
            (7, 9.5, 17.5, 1 / 7),
            (8, None, None, 1 / 8),
            (9, 10.0, 9.0, 1 / 9),
        ),
        False,
    ),
    _Cell(
        "file-checks-that-no-row-reaches",
        _q(
            "where id < 3",
            _b(
                "select",
                "id",
                "up = n + 1 if n < 0 else 0",
                "down = n - 1 if n > 0 else 0",
                "over = 9223372036854775807 + n if n < 0 else None",
            ),
        ),
        ("id", "up", "down", "over"),
        ((1, INT_MIN + 1, 0, -1), (2, 0, INT_MAX - 1, None)),
        False,
    ),
    # SQLite computes both sides of an AND or OR, and both bounds of a BETWEEN, that is a value.
    _Cell(
        "file-guards",
        _q(
            "where n > 5 or n + 1 > 0 or n < 0 or n is None",
            _b(
                "select",
                "id",
                "low = n < 0 and n + 1 < 0",
                "high = n > 5 or n + 1 > 0",
                "ratio = n != 0 and 1.0 / Float(n) > 0.5",
                "size = (n > -5 and abs(n) > 5) or n + 1 < 0",
                "seen = (n > 5 or n + 1 > 0) is not None",
                "near = 0.1 <= abs(x) <= 1.0 / x",
            ),
        ),
        ("id", "low", "high", "ratio", "size", "seen", "near"),
        (
            (1, 1, 0, 0, 1, 1, 0),
            (2, 0, 1, 0, 1, 1, 0),
            (3, 0, 1, 0, 0, 1, 0),
            (4, None, None, None, None, 0, 0),
            (5, 0, 1, 0, 1, 1, None),
            (6, 0, 1, 0, 1, 1, 0),
            (7, 0, 1, 0, 1, 1, 0),
            (8, None, None, None, None, 0, None),
            (9, 0, 1, 1, 0, 1, 1),
        ),
        False,
    ),
)
_CELLS = (
    _LAW_CELLS
    + _PREMISES
    + _T2_CELLS
    + _BOOL_NAME_CELLS
    + _FILE_PREDICATES
    + _FILE_TEXT
    + _FILE_ARITHMETIC
)


# The JOIN cells (S13a): INNER and LEFT JOINs of `t` with a second table `u`
# on an `Int`, `Text` or `Bool` key, NULL keys, a self-join, a LEFT JOIN's
# NULLs under a later `where`, grouping and aggregates over joined rows, and
# a chain of three inputs, and S14's arithmetic over joined rows (fixture
# `join-arith`). Each that compares `Text` runs again on the `join-nocase`
# fixture, whose key columns are `COLLATE NOCASE` with indexes of another
# collation, with the same oracle. They stay out of `_PROJECT_CELLS`, whose
# R1 replay binds; R3's `postgres_replay_r3.json` binds each that PostgreSQL
# project emission writes, all but the JOINs on a `Bool` key (D78.17).
_U_SCHEMA = (
    "CREATE TABLE `u` (`k` INTEGER NOT NULL, `w` TEXT, `c` INTEGER, `v` INTEGER) STRICT"
)
_U_ROWS: tuple[tuple[object, ...], ...] = (
    (7, "a", 1, 10),
    (0, "A", 0, 20),
    (1, "\u00e9", None, 30),
    (99, None, 1, 40),
    (-1, "", 0, None),
)
_U_TYPES = {"k": "Int", "w": "Text", "c": "Bool", "v": "Int"}
_JOIN_FIXTURES: dict[str, tuple[tuple[tuple[str, str, Any], ...], tuple[str, ...]]] = {
    "join": ((("t", _SCHEMA, _ROWS), ("u", _U_SCHEMA, _U_ROWS)), ()),
    "join-nocase": (
        (
            ("t", _SCHEMA.replace("`s` TEXT", "`s` TEXT COLLATE NOCASE"), _ROWS),
            ("u", _U_SCHEMA.replace("`w` TEXT", "`w` TEXT COLLATE NOCASE"), _U_ROWS),
        ),
        (
            "CREATE INDEX `t_s` ON `t` (`s`)",
            "CREATE INDEX `u_w` ON `u` (`w` COLLATE BINARY)",
            "CREATE INDEX `u_w_nocase` ON `u` (`w`)",
        ),
    ),
}
# The `join` tables under a contract whose `int_range`s bound `t.id`, `u.k`
# and `u.v` (S14 over joined rows; each value of the tables lies inside).
_JOIN_FIXTURES["join-arith"] = _JOIN_FIXTURES["join"]
_JOIN_RANGES = {"join-arith": {"id": (1, 9), "k": (-1, 99), "v": (0, 100)}}
_JOIN_HEADER = (
    _HEADER
    + """shape Ref:
    k: Int
    w: Text | None
    c: Bool | None
    v: Int | None
    by_k = unique(k)
    by_w = unique(w)

source u: Ref = sqlite.table("u")

"""
)


def _jq(*clauses: str, lets: tuple[str, ...] = ("r = u",)) -> str:
    head = "query q:\n    from t\n" + "".join(f"    let {let}\n" for let in lets)
    return _JOIN_HEADER + head + "".join(f"    {c}\n" for c in clauses)


def _join_cell(name: str, program: str, columns: tuple[str, ...], *rows: Any) -> _Cell:
    return _Cell(
        f"project-join-{name}", program, columns, rows, False, "join", arguments=()
    )


_JOIN_BASE = (
    _join_cell(
        "inner-int-with-null-keys",
        _jq("inner join r on t.n == r.k", _b("select", "t.id", "r.v")),
        ("id", "v"),
        (3, 20),
        (5, 10),
        (6, 10),
        (7, 10),
        (9, 30),
    ),
    _join_cell(
        "left-text-by-its-bytes",
        _jq("left join r on t.s == r.w", _b("select", "t.id", "r.v")),
        ("id", "v"),
        (1, 10),
        (2, 20),
        (3, 30),
        (4, None),
        (5, None),
        (6, None),
        (7, None),
        (8, None),
        (9, None),
    ),
    _join_cell(
        "inner-bool-fans-out",
        _jq("inner join r on t.b == r.c", _b("select", "t.id", "r.k")),
        ("id", "k"),
        *((i, k) for i in (1, 4, 6, 7) for k in (7, 99)),
        *((i, k) for i in (2, 5, 9) for k in (0, -1)),
    ),
    _join_cell(
        "self-join",
        _jq(
            "inner join p on t.n == p.n",
            _b("select", "t.id", "pid = p.id"),
            lets=("p = t",),
        ),
        ("id", "pid"),
        (1, 1),
        (2, 2),
        (3, 3),
        *((i, j) for i in (5, 6, 7) for j in (5, 6, 7)),
        (9, 9),
    ),
    _join_cell(
        "left-nulls-under-where",
        _jq(
            "left join r on t.n == r.k",
            "where r.v is None or r.v > 15",
            _b("select", "t.id"),
        ),
        ("id",),
        *_ids(1, 2, 3, 4, 8, 9),
    ),
    # A LEFT JOIN's NULLs fall in one group with the right table's own.
    _join_cell(
        "left-nulls-group-with-right-nulls",
        _jq(
            "left join r on t.n == r.k",
            _b("group by", "r.c"),
            _b("select", "c = r.c", "n = count()"),
        ),
        ("c", "n"),
        (0, 1),
        (1, 3),
        (None, 5),
    ),
    _join_cell(
        "inner-text-grouped",
        _jq(
            "inner join r on t.s == r.w",
            _b("group by", "r.c"),
            _b("select", "c = r.c", "n = count()", "hi = max(t.n)"),
        ),
        ("c", "n", "hi"),
        (1, 1, INT_MIN),
        (0, 2, INT_MAX),
        (None, 1, 0),
    ),
    replace(
        _join_cell(
            "left-grouped-having-order",
            _jq(
                "left join r on t.n == r.k",
                "where r.v is None or r.v < 25",
                _b("group by", "t.b"),
                _b("select", "b = t.b", "n = count()", "m = count(t.x)"),
                "having n > 1",
                _b("order by", "b"),
            ),
            ("b", "n", "m"),
            (0, 2, 1),
            (1, 4, 4),
            (None, 2, 1),
        ),
        ordered=True,
    ),
    _join_cell(
        "chain-of-three",
        _jq(
            "inner join r on t.n == r.k",
            "left join p on p.s == r.w and p.b == r.c",
            _b("select", "t.id", "r.v", "pid = p.id"),
            lets=("r = u", "p = t"),
        ),
        ("id", "v", "pid"),
        (3, 20, 2),
        (5, 10, 1),
        (6, 10, 1),
        (7, 10, 1),
        (9, 30, None),
    ),
    # The chain on `Text` keys alone, since PostgreSQL project emission
    # refuses a `Bool` comparison and so cannot replay the chain above.
    _join_cell(
        "chain-of-three-on-text",
        _jq(
            "inner join r on t.n == r.k",
            "left join p on p.s == r.w",
            _b("select", "t.id", "r.v", "pid = p.id"),
            lets=("r = u", "p = t"),
        ),
        ("id", "v", "pid"),
        (3, 20, 2),
        (5, 10, 1),
        (6, 10, 1),
        (7, 10, 1),
        (9, 30, 3),
    ),
    # A LEFT self-join on an `Int` and a `Text` key joined with `and`, whose
    # rows, the joined side's NULLs among them, are ordered and cut.
    replace(
        _join_cell(
            "left-self-join-on-int-and-text-limited",
            _jq(
                "left join p on t.n == p.n and t.s == p.s",
                _b("select", "t.id", "pid = p.id"),
                _b("order by", "p.id", "t.id"),
                "limit 10",
                lets=("p = t",),
            ),
            ("id", "pid"),
            (1, 1),
            (2, 2),
            (3, 3),
            (6, 6),
            (7, 6),
            (6, 7),
            (7, 7),
            (9, 9),
            (4, None),
            (5, None),
        ),
        ordered=True,
    ),
    # S14's arithmetic over joined rows, its bounds from each input's
    # contract: in `select` and `where`, over a LEFT JOIN's NULLs, in the
    # one-sided `sum` and the `avg` of a grouped JOIN, and over a self-join,
    # whose two reads of `id` are bounded apart.
    replace(
        _join_cell(
            "inner-arithmetic",
            _jq(
                "inner join r on t.n == r.k",
                "where r.v - t.id > 5",
                _b("select", "t.id", "s = r.v * 2 + r.k", "d = t.id - r.v"),
            ),
            ("id", "s", "d"),
            (3, 40, -17),
            (9, 61, -21),
        ),
        fixture="join-arith",
    ),
    replace(
        _join_cell(
            "left-arithmetic-over-nulls",
            _jq(
                "left join r on t.n == r.k",
                _b("select", "t.id", "w = r.v + 1", "g = -r.k", "a = abs(r.k - t.id)"),
            ),
            ("id", "w", "g", "a"),
            (1, None, None, None),
            (2, None, None, None),
            (3, 21, 0, 3),
            (4, None, None, None),
            (5, 11, -7, 2),
            (6, 11, -7, 1),
            (7, 11, -7, 0),
            (8, None, None, None),
            (9, 31, -1, 8),
        ),
        fixture="join-arith",
    ),
    replace(
        _join_cell(
            "inner-grouped-sum-and-avg-of-arithmetic",
            _jq(
                "inner join r on t.n == r.k",
                _b("group by", "r.k"),
                _b("select", "k = r.k", "s = sum(r.v * t.id)", "a = avg(r.v + t.id)"),
            ),
            ("k", "s", "a"),
            (0, 60, 23.0),
            (7, 180, 16.0),
            (1, 270, 39.0),
        ),
        fixture="join-arith",
    ),
    replace(
        _join_cell(
            "self-join-arithmetic",
            _jq(
                "inner join p on t.n == p.n",
                _b("select", "t.id", "s = t.id + p.id"),
                lets=("p = t",),
            ),
            ("id", "s"),
            (1, 2),
            (2, 4),
            (3, 6),
            *((i, i + j) for i in (5, 6, 7) for j in (5, 6, 7)),
            (9, 18),
        ),
        fixture="join-arith",
    ),
)
_JOIN_CELLS = (
    *_JOIN_BASE,
    *(
        replace(cell, name=f"{cell.name}-nocase", fixture="join-nocase")
        for cell in _JOIN_BASE
        if re.search(r"\.[sw]\b", cell.program.split("\nquery q", 1)[1])
    ),
)


def _cli(*argv: str, program: str, code: int = 0) -> Any:
    """The JSON document of `pietto ARGV main.pietto --format json` on a
    program that has no error, or with `code` 1 of one that is refused."""

    with TemporaryDirectory() as directory:
        name = cli.source(Path(directory), program).name
        result = cli.run(*argv[:1], name, *argv[1:], "--format", "json", cwd=directory)
    document = result.json
    assert result.code == code, document["diagnostics"]
    assert document["ok"] is (code == 0), document["diagnostics"]
    return document


def _emit_all(program: str, dialect: str = "sqlite") -> tuple[tuple[str, str], ...]:
    document = _cli("emit-sql", "--dialect", dialect, program=program)
    return tuple(
        (artifact["name"], artifact["sql"]) for artifact in document["artifacts"]
    )


def _emit(program: str) -> str:
    ((_name, sql),) = _emit_all(program)
    return sql


def _project_source(fixture: str) -> dict[str, Any]:
    """The contract entry of a fixture's table: `id` is the one non-null
    field, and an aliased fixture's fields read its own table and columns."""

    columns = _FIXTURE_COLUMNS["bool-pairs" if fixture == "bool-pairs" else "rows"]
    fields = tuple(
        (column, _COLUMN_TYPES[column], column != "id") for column in columns
    )
    entry = project_files.source_entry("t", fields)
    if fixture in _N_RANGES:
        low, high = _N_RANGES[fixture]
        domain = entry["fields"][1]["representation"]["domain"]
        domain.update(min=str(low), max=str(high))
    if fixture.startswith("aliased"):
        entry["relation"]["name"] = _ALIASED_TABLE
        for field, column in zip(entry["fields"], _ALIASED_COLUMNS, strict=True):
            field["column"] = column
    return entry


def _compile(root: Path, dialect: str = "sqlite") -> tuple[str, dict[str, Any]]:
    """`pietto emit-sql --project ROOT` of the query `q` in `main.pietto`
    over `contract.json`: the status and the emission document."""

    emission = compile_sql(
        root,
        module="main.pietto",
        kind="query",
        name="q",
        dialect=dialect,
        emission_contract="contract.json",
    )
    return emission.status, json.loads(emission.document)


def _verified(name: str, root: Path) -> dict[str, Any]:
    status, document = _compile(root)
    assert status == "VERIFIED", (
        name,
        document["diagnostics"],
        document.get("blockers"),
    )
    return document


# A project cell's verified emission document: its `sql` and `parameter_uses`.
_Emit = Callable[[_Cell], dict[str, Any]]


@pytest.fixture(scope="module")
def project_emit(tmp_path_factory: pytest.TempPathFactory) -> _Emit:
    """Emits a project cell's program as the module `main.pietto` of an
    explicit-module project whose contract describes the fixture table, once
    per program and contract, and returns the verified emission document."""

    emitted: dict[tuple[object, ...], dict[str, Any]] = {}

    def emit(cell: _Cell) -> dict[str, Any]:
        entry = _project_source(cell.fixture)
        key = (cell.program, json.dumps(entry))
        if key not in emitted:
            document = project_files.contract(entry)
            path = tmp_path_factory.mktemp("sqlite-project") / "project"
            project_files.write(path, cell.program, document, "")
            emitted[key] = _verified(cell.name, path)
        return emitted[key]

    return emit


_CARRIERS: dict[str, Callable[[Any], object]] = {
    "sqlite_integer": int,
    "sqlite_bool01": int,
    "sqlite_text": str,
    "sqlite_real": float,
}


def _binding(cell: _Cell, document: dict[str, Any]) -> tuple[object, ...]:
    """The values for `?1`, `?2`, ...: each read's argument, carried by its
    `physical_type`, at the `server_index` the document gives it."""

    assert cell.arguments is not None
    bound: dict[int, object] = {}
    for use in document["parameter_uses"]:
        value = cell.arguments[use["owner"]["parameter"]]
        carried = None if value is None else _CARRIERS[use["physical_type"]](value)
        assert repr(bound.setdefault(use["server_index"], carried)) == repr(carried)
    assert sorted(bound) == list(range(1, len(bound) + 1)), cell.name
    return tuple(bound[number] for number in sorted(bound))


def _run(fixture: str, sql: str, parameters: tuple[object, ...] = ()) -> _Record:
    table, schema, rows = _FIXTURES[fixture]
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(schema)
        marks = ", ".join("?" * len(rows[0]))
        quoted = table.replace("`", "``")
        connection.executemany(f"INSERT INTO `{quoted}` VALUES ({marks})", rows)
        cursor = connection.execute(sql, parameters)
        columns = tuple(item[0] for item in cursor.description)
        return _Record(sql, columns, tuple(cursor.fetchall()), parameters)


def _typed(row: object, width: int) -> tuple[tuple[str, str], ...]:
    """A row as type names and reprs: 1, 1.0 and True differ, and so do
    0.0 and -0.0 or a precomposed and a decomposed accent."""

    if type(row) is not tuple or len(row) != width:
        raise AssertionError(f"row {row!r} is not a tuple of width {width}")
    return tuple((type(value).__name__, repr(value)) for value in row)


def _judge(
    cell: _Cell, sql: str, record: object, parameters: tuple[object, ...] = ()
) -> None:
    """Judge only a record of a native run of exactly these SQL bytes with
    exactly these bound values."""

    if type(record) is not _Record:
        raise AssertionError(f"{cell.name}: no native record: {record!r}")
    if record.sql != sql:
        raise AssertionError(f"{cell.name}: the record ran other SQL bytes")
    width = len(parameters)
    if _typed(record.parameters, width) != _typed(parameters, width):
        raise AssertionError(f"{cell.name}: the record bound other values")
    if record.columns != cell.columns:
        raise AssertionError(f"{cell.name}: columns {record.columns!r}")
    if type(record.rows) is not tuple:
        raise AssertionError(f"{cell.name}: rows are not a tuple")
    width = len(cell.columns)
    observed = [_typed(row, width) for row in record.rows]
    expected = [_typed(row, width) for row in cell.rows]
    if cell.ordered and observed != expected:
        raise AssertionError(f"{cell.name}: rows {record.rows!r}")
    if not cell.ordered and Counter(observed) != Counter(expected):
        raise AssertionError(f"{cell.name}: bag {record.rows!r}")


@pytest.mark.parametrize("cell", _CELLS, ids=lambda cell: cell.name)
def test_each_cell_matches_its_prewritten_oracle(cell: _Cell, native: _Native) -> None:
    sql = _emit(cell.program)
    if not native.qualified:
        return
    record = _run(cell.fixture, sql)
    native.observe("cell", [cell.program, cell.fixture, sql, repr(record.rows)])
    _judge(cell, sql, record)


@pytest.mark.parametrize(
    "cell",
    (
        *_PROJECT_CELLS,
        *_PARAMETER_PLACES,
        *_PROJECT_T4_CELLS,
        *_WINDOW_CELLS,
        *_PROJECT_PREDICATES,
        *_PROJECT_SCALARS,
        *_PROJECT_EXPRESSIONS,
        _NUMERIC_SCALARS,
        *_NUMERIC_AGGREGATES,
        *_FLOAT_CELLS,
        *_INT_CELLS,
        *_PROJECT_JOINS,
        _VALUE_WINDOWS,
    ),
    ids=lambda cell: cell.name,
)
def test_each_project_cell_matches_its_prewritten_oracle(
    cell: _Cell,
    native: _Native,
    project_emit: _Emit,
) -> None:
    document = project_emit(cell)
    sql = document["sql"]
    parameters = _binding(cell, document)
    if not native.qualified:
        return
    record = _run(cell.fixture, sql, parameters)
    native.observe(
        "project_cell",
        [cell.program, cell.fixture, sql, repr(parameters), repr(record.rows)],
    )
    _judge(cell, sql, record, parameters)


# Programs over `c`, whose `v` is -0.0, -0.0 and -1.0: a value that stands for equal rows is
# 0.0, a value of one row keeps its sign, and a calculation has one result.
_ONE_ZERO: dict[str, tuple[str, list[tuple[object, ...]]]] = {
    "group": (
        "    from c\n    group by v\n"
        "    select v, n = count(), lo = min(v), hi = max(v)\n    order by v\n",
        [(-1.0, 1, -1.0, -1.0), (0.0, 2, 0.0, 0.0)],
    ),
    "distinct": (
        "    from c\n    select distinct v\n    order by v\n",
        [(-1.0,), (0.0,)],
    ),
    "windows": (
        "    from c\n    select:\n        id\n        v\n"
        "        hi = max(v) window(order by id)\n"
        "        one = first_value(v) window(order by id)\n    order by id\n",
        [(3, -0.0, 0.0, -0.0), (4, -0.0, 0.0, -0.0), (9, -1.0, 0.0, -0.0)],
    ),
    "calculation": (
        "    from g\n    select a = v * -1.0, h = hi * -1.0\n    order by n\n",
        [(1.0, 1.0), (-0.0, -0.0)],
    ),
}


@pytest.mark.parametrize("name", _ONE_ZERO)
def test_a_zero_of_rows_that_compare_equal_is_positive(
    native: _Native, tmp_path: Path, name: str
) -> None:
    body, rows = _ONE_ZERO[name]
    definitions = (
        "table c:\n    from t\n    where x in (0.0, 1.0)\n"
        "    select id, v = x * -1.0\n"
        "table g:\n    from c\n    group by v\n"
        "    select v, n = count(), hi = max(v)\n"
    )
    root = tmp_path / "project"
    contract = project_files.contract(_project_source("rows"))
    project_files.write(root, f"{_HEADER}{definitions}query q:\n{body}", contract, "")
    sql = _verified(name, root)["sql"]
    if not native.qualified:
        return
    found = [tuple(row) for row in _run("rows", sql).rows]
    native.observe("one_zero", [sql, repr(found)])
    assert repr(found) == repr(rows)


def test_the_one_zero_of_a_file_keeps_an_exact_number(native: _Native) -> None:
    # A file cannot see that a Float is stored as an INTEGER, which beyond 2**53 can be
    # no binary64.
    exact = 2**53 + 1
    bodies = {
        "group by x\n    select x, n = count()\n    order by x": [(0.0, 1), (exact, 2)],
        "select distinct x\n    order by x": [(0.0,), (exact,)],
        "select low = min(x), high = max(x)": [(0.0, exact)],
    }
    header = 'shape T:\n    x: Float\nsource t: T = sqlite.table("t")\n'
    statements = [
        _emit(f"{header}query q:\n    from t\n    {body}\n") for body in bodies
    ]
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        # Without a type the column keeps the sign of -0.0.
        connection.execute("CREATE TABLE t (x)")
        connection.executemany(
            "INSERT INTO t VALUES (?)", ((-0.0,), (exact,), (exact,))
        )
        found = [connection.execute(sql).fetchall() for sql in statements]
    native.observe("file_zero", [statements, repr(found)])
    assert repr(found) == repr(list(bodies.values()))


def test_nested_concat_keeps_operand_order_and_nulls_under_sqlite_depth_limit(
    native: _Native, project_emit: _Emit
) -> None:
    # A flat expansion needs more than SQLite's 1,000 expression levels.
    parts = [str(i) for i in range(249)]
    arguments = ", ".join(json.dumps(part) for part in parts)
    expression = "s"
    for _ in range(5):
        expression = f"concat({expression}, {arguments})"
    suffix = "".join(parts) * 5
    cell = _Cell(
        "nested-concat",
        _q(f"select result = {expression}", "order by id"),
        ("result",),
        tuple(
            (s + suffix if isinstance(s, str) else None,) for _, _, s, _, _ in _READBACK
        ),
        True,
    )
    statements = (_emit(cell.program), project_emit(cell)["sql"])
    if native.qualified:
        records = [_run(cell.fixture, sql) for sql in statements]
        native.observe("nested-concat", [statements, repr(records)])
        for sql, record in zip(statements, records, strict=True):
            _judge(cell, sql, record)


def _nested(first: str, step: str, count: int) -> str:
    """A `let` chain, each of whose values holds the one before."""
    lets = [f"let v{n} = {step.format(f'v{n - 1}')}" for n in range(1, count + 1)]
    return _q(f"let v0 = {first}", *lets, f"select v = v{count}")


def _sum_with_key_tests(count: int) -> str:
    return _q(
        f"where {' + '.join(['n'] * count)} > 3",
        "group by n",
        "select n, k = count()",
        "having " + " and ".join(f"n > {key}" for key in range(30)),
    )


def _joined_with_key_tests(count: int) -> str:
    return _q(
        *(f"let o{j} = t\n    inner join o{j} on o{j}.id == t.id" for j in range(30)),
        "where " + " and ".join(f"t.n > {key}" for key in range(count)),
        "group by t.n",
        "select key = t.n, k = count()",
        "having " + " and ".join(f"key > {key}" for key in range(count)),
    )


def _tables_that_read_twice(count: int) -> str:
    """Tables that each read the one before twice, so that SQLite reads `t` 2^count times."""
    steps = "".join(
        f"table t{n}:\n    from t{n - 1}\n    let o = t{n - 1}\n"
        f"    inner join o on o.id == t{n - 1}.id\n    select id = o.id\n"
        for n in range(1, count + 1)
    )
    first = "table t0:\n    from t\n    select id\n"
    return f"{_HEADER}{first}{steps}query q:\n    from t{count}\n    select id\n"


# Of each form, the most steps that are emitted: a longer statement would pass a limit of
# SQLite's parser or its expression levels, of which "project keys" fills the WHERE
# with the JOIN conditions and the tests of the keys, or of the reads of one table.
_LONGEST: dict[str, tuple[Callable[[int], str], int]] = {
    "ranges": (
        lambda n: _nested("n", "n + (1 if n <= n <= {} else 0)", n),
        124,
    ),
    "guards": (lambda n: _nested("b", "x / x > 0.1 and ({})", n), 354),
    "keys": (_sum_with_key_tests, 317),
    "project keys": (_joined_with_key_tests, 474),
    "reads": (_tables_that_read_twice, 15),
    "project reads": (_tables_that_read_twice, 15),
}


def test_the_longest_emitted_statements_are_read_by_sqlite(
    tmp_path: Path, native: _Native
) -> None:
    document = project_files.contract(_project_source("rows"))
    statements = []
    for name, (program, longest) in _LONGEST.items():
        if name.startswith("project"):
            for steps, found in ((longest, "VERIFIED"), (longest + 1, "BLOCKED")):
                root = tmp_path / str(steps)
                project_files.write(root, program(steps), document, "")
                status, emission = _compile(root)
                assert status == found, name
                if status == "VERIFIED":
                    statements.append(emission["sql"])
                else:
                    (blocker,) = emission["blockers"]
                    detail = blocker["subject"]["detail"]
                    assert detail == "generated_structure_limit_exceeded"
            continue
        statements.append(_emit_all(program(longest))[-1][1])
        refused = _cli(
            "emit-sql", "--dialect", "sqlite", program=program(longest + 1), code=1
        )
        assert {item["code"] for item in refused["diagnostics"]} == {"PIE-B1000"}, name
    if native.qualified:
        # Only the statement's form: the values of the rows pass the range of `Int`.
        plans = [len(_run("rows", f"EXPLAIN {sql}").rows) for sql in statements]
        native.observe("longest", [[len(sql) for sql in statements], plans])
        assert all(plans)


def test_blob_values_survive_both_emitters(tmp_path: Path, native: _Native) -> None:
    entry = project_files.source_entry("orders", project_files.BLOB_FIELDS)
    root = project_files.write(
        tmp_path / "binary",
        project_files.BLOB_QUERY,
        project_files.contract(entry),
        project_files.BLOB_HEADER,
    )
    project = _verified("blob", root)
    single = _emit(project_files.BLOB_HEADER + project_files.BLOB_QUERY)
    assert project["columns"][0]["representation"] == (
        project_files.REPRESENTATIONS["Bytes"] | {"nullable": True}
    )
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(project_files.BLOB_SCHEMA)
        connection.executemany(
            "INSERT INTO orders VALUES (?, ?, ?)", project_files.BLOB_ROWS
        )
        statements = (single, project["sql"])
        results = [connection.execute(sql).fetchall() for sql in statements]
        native.observe("blob", [statements, repr(results)])
        for rows in results:
            assert rows == list(project_files.BLOB_EXPECTED)
            assert type(rows[0][0]) is bytes


def _join_run(fixture: str, sql: str) -> _Record:
    tables, indexes = _JOIN_FIXTURES[fixture]
    with closing(sqlite3.connect(":memory:")) as connection:
        for table, schema, rows in tables:
            connection.execute(schema)
            marks = ", ".join("?" * len(rows[0]))
            connection.executemany(f"INSERT INTO `{table}` VALUES ({marks})", rows)
        for index in indexes:
            connection.execute(index)
        cursor = connection.execute(sql)
        columns = tuple(item[0] for item in cursor.description)
        return _Record(sql, columns, tuple(cursor.fetchall()))


def _join_sources(fixture: str) -> tuple[dict[str, Any], dict[str, Any]]:
    """The contract entries of a JOIN fixture's tables `t` and `u`, with the
    fixture's `int_range`s."""

    fields = tuple((c, t, c != "k") for c, t in _U_TYPES.items())
    sources = (_project_source("rows"), project_files.source_entry("u", fields))
    ranges = _JOIN_RANGES.get(fixture, {})
    for field in (f for source in sources for f in source["fields"]):
        if field["name"] in ranges:
            low, high = ranges[field["name"]]
            field["representation"]["domain"].update(min=str(low), max=str(high))
    return sources


def _join_emit(cell: _Cell, root: Path) -> str:
    document = project_files.contract(*_join_sources(cell.fixture))
    project_files.write(root, cell.program, document, "")
    return _verified(cell.name, root)["sql"]


@pytest.mark.parametrize("cell", _JOIN_CELLS, ids=lambda cell: cell.name)
def test_each_join_cell_matches_its_prewritten_oracle(
    cell: _Cell, native: _Native, tmp_path: Path
) -> None:
    sql = _join_emit(cell, tmp_path / "project")
    if not native.qualified:
        return
    record = _join_run(cell.fixture, sql)
    native.observe("join_cell", [cell.program, cell.fixture, sql, repr(record.rows)])
    _judge(cell, sql, record)


# JOINs that a project refuses and a single file writes, over the `join` tables.
_FILE_JOINS = (
    _join_cell(
        "right",
        _jq(
            "right join r on t.n == r.k and t.id != 6",
            _b("select", "t.id", "r.k", "s = t.id + r.v"),
        ),
        ("id", "k", "s"),
        (3, 0, 23),
        (5, 7, 15),
        (7, 7, 17),
        (9, 1, 39),
        (None, 99, None),
        (None, -1, None),
    ),
    _join_cell(
        "full",
        _jq("full join r on t.id == r.k", _b("select", "t.id", "r.k")),
        ("id", "k"),
        *((i, i if i in (1, 7) else None) for i in range(1, 10)),
        *((None, k) for k in (0, 99, -1)),
    ),
    _join_cell(
        "cross",
        _jq(
            "cross join r",
            "where t.id * r.k > 100",
            _b("select", "t.id", "p = t.id * r.k"),
        ),
        ("id", "p"),
        *((i, i * 99) for i in range(2, 10)),
    ),
    _join_cell(
        "on-arithmetic",
        _jq("left join r on t.id + 1 == r.k * 1 + 1", _b("select", "t.id", "r.v")),
        ("id", "v"),
        (1, 30),
        (7, 10),
        *((i, None) for i in (2, 3, 4, 5, 6, 8, 9)),
    ),
    _join_cell(
        "float-window",
        _jq(
            "inner join r on t.n == r.k",
            _b(
                "select",
                "t.id",
                f"s = sum(t.x) {_W}(partition by r.v order by t.id desc)",
            ),
        ),
        ("id", "s"),
        *((3, 0.0), (5, 5.0), (6, 5.0), (7, 2.5), (9, 1.0)),
    ),
    # SQLite reads `P` and `p` as one name.
    _join_cell(
        "names-that-differ-only-in-case",
        _jq(
            "inner join P on P.id == t.id",
            "inner join p on p.id == P.id + 1",
            _b("select", "t.id", "a = P.id", "b = p.id"),
            lets=("P = t", "p = t"),
        ),
        ("id", "a", "b"),
        *((i, i, i + 1) for i in range(1, 9)),
    ),
)


@pytest.mark.parametrize(
    "cell", (*_JOIN_BASE, *_FILE_JOINS), ids=lambda cell: cell.name
)
def test_each_join_cell_holds_in_a_single_file(cell: _Cell, native: _Native) -> None:
    sql = _emit(cell.program)
    if not native.qualified:
        return
    record = _join_run(cell.fixture, sql)
    native.observe("file_join", [cell.program, cell.fixture, sql, repr(record.rows)])
    _judge(cell, sql, record)


# The rows of `t` whose `n` is not 0, by an `any(...)` and by a `not any(...)`.
_LIVE_BY_ANY = (
    _JOIN_HEADER
    + """table live:
    from t
    where any(o.id == t.id and o.n != 0 for o in t)
    select id, n

"""
)
_LIVE_BY_NOT_ANY = (
    _JOIN_HEADER
    + """table zero:
    from t
    where n == 0
    select id

table live:
    from t
    where n is not None and not any(z.id == t.id for z in zero)
    select id, n

"""
)
# `any(...)` cells (an EXISTS that reads `u` or `t` again) and a JOIN on a
# relationship call, over the `join` tables; those that compare `Text` run
# again on `join-nocase`, with the same oracle.
_EXISTS_BASE = (
    _join_cell(
        "any-int",
        _jq("where any(r.k == t.n for r in u)", _b("select", "t.id"), lets=()),
        ("id",),
        *_ids(3, 5, 6, 7, 9),
    ),
    _join_cell(
        "not-any-null-keys",
        _jq("where not any(r.k == t.n for r in u)", _b("select", "t.id"), lets=()),
        ("id",),
        *_ids(1, 2, 4, 8),
    ),
    _join_cell(
        "any-text-with-a-filter",
        _jq(
            "where any(r.w == t.s and r.v > 15 for r in u)",
            _b("select", "t.id"),
            lets=(),
        ),
        ("id",),
        *_ids(2, 3),
    ),
    _join_cell(
        "any-selected",
        _jq(_b("select", "t.id", "e = any(r.c == t.b for r in u)"), lets=()),
        ("id", "e"),
        *((i, 0 if i in (3, 8) else 1) for i in range(1, 10)),
    ),
    _join_cell(
        "any-nested",
        _jq(
            "where any(r.k == t.n and any(p.id == r.k for p in t) for r in u)",
            _b("select", "t.id"),
            lets=(),
        ),
        ("id",),
        *_ids(5, 6, 7, 9),
    ),
    _join_cell(
        "any-over-joined-rows",
        _jq(
            "inner join r on t.n == r.k",
            "where any(p.s == r.w and p.b == t.b for p in t)",
            _b("select", "t.id", "r.v"),
        ),
        ("id", "v"),
        (6, 10),
        (7, 10),
    ),
    *(
        _join_cell(
            f"a-check-in-an-on-of-{name}",
            live
            + "query q:\n    from u\n"
            + f"    {kind} join live on live.n == u.k and 100 / live.n != 3\n"
            + "    select:\n        k = u.k\n        id = live.id\n",
            ("k", "id"),
            *((7, 5), (7, 6), (7, 7), (1, 9)),
            *(((0, None), (99, None), (-1, None)) if kind == "left" else ()),
        )
        for name, kind, live in (
            ("an-any", "inner", _LIVE_BY_ANY),
            ("an-any-left", "left", _LIVE_BY_ANY),
            ("a-not-any", "inner", _LIVE_BY_NOT_ANY),
            ("a-not-any-left", "left", _LIVE_BY_NOT_ANY),
        )
    ),
    _join_cell(
        "relationship-on",
        _jq("inner join r on TU(t, r)", _b("select", "t.id", "r.v"))
        + "\nrelationship TU(a: Row, b: Ref): a.n == b.k\n",
        ("id", "v"),
        (3, 20),
        (5, 10),
        (6, 10),
        (7, 10),
        (9, 30),
    ),
)
_EXISTS_CELLS = (
    *_EXISTS_BASE,
    *(
        replace(cell, name=f"{cell.name}-nocase", fixture="join-nocase")
        for cell in _EXISTS_BASE
        if re.search(r"\.[sw]\b", cell.program.split("\nquery q", 1)[1])
    ),
)


@pytest.mark.parametrize("cell", _EXISTS_CELLS, ids=lambda cell: cell.name)
def test_each_exists_cell_matches_its_prewritten_oracle(
    cell: _Cell, native: _Native, tmp_path: Path
) -> None:
    sql = _join_emit(cell, tmp_path / "project")
    assert ("EXISTS (SELECT 1 FROM" in sql) is ("any(" in cell.program), sql
    if not native.qualified:
        return
    record = _join_run(cell.fixture, sql)
    native.observe("exists_cell", [cell.program, cell.fixture, sql, repr(record.rows)])
    _judge(cell, sql, record)


# Civil values compare, group and order as their fixed-width text, a Text
# literal beside one as the value it spells (`.5` is `.500000`).
_CIVIL_HEADER = """shape Event:
    id: Int
    d: Date | None
    ts: Timestamp | None
    event_key = unique(id)

source e: Event = sqlite.table("e")

"""
_CIVIL_SCHEMA = "CREATE TABLE `e` (`id` INTEGER NOT NULL, `d` TEXT, `ts` TEXT) STRICT"
_CIVIL_ROWS = (
    (1, "2024-02-29", "2024-02-29 23:59:59.999999"),
    (2, "2024-02-29", "2024-02-29 00:00:00.000000"),
    (3, "2024-03-01", "2024-03-01 00:00:00.000000"),
    (4, None, "1000-01-01 00:00:00.000000"),
    (5, "9999-12-31", None),
    (6, "1000-01-01", "9999-12-31 23:59:59.499999"),
)


def _civil_cell(
    name: str, columns: tuple[str, ...], ordered: bool, *clauses: str, rows: Any
) -> _Cell:
    program = _CIVIL_HEADER + "query q:\n    from e\n"
    program += "".join(f"    {c}\n" for c in clauses)
    return _Cell(
        f"project-civil-{name}", program, columns, rows, ordered, "civil", arguments=()
    )


_CIVIL_CELLS = (
    _civil_cell(
        "date-range",
        ("id",),
        False,
        'where "2024-02-29" <= d < "2024-03-01"',
        _b("select", "id"),
        rows=_ids(1, 2),
    ),
    _civil_cell(
        "timestamp-literal-in-full-width",
        ("id",),
        False,
        'where ts == "2024-03-01 00:00:00" or ts > "9999-12-31 23:59:59.4"',
        _b("select", "id"),
        rows=_ids(3, 6),
    ),
    _civil_cell(
        "group-by-date-min-max-timestamp",
        ("d", "n", "lo", "hi"),
        True,
        _b(
            "group by d\n    select", "d", "n = count()", "lo = min(ts)", "hi = max(ts)"
        ),
        "order by d",
        rows=(
            (
                "1000-01-01",
                1,
                "9999-12-31 23:59:59.499999",
                "9999-12-31 23:59:59.499999",
            ),
            (
                "2024-02-29",
                2,
                "2024-02-29 00:00:00.000000",
                "2024-02-29 23:59:59.999999",
            ),
            (
                "2024-03-01",
                1,
                "2024-03-01 00:00:00.000000",
                "2024-03-01 00:00:00.000000",
            ),
            ("9999-12-31", 1, None, None),
            (None, 1, "1000-01-01 00:00:00.000000", "1000-01-01 00:00:00.000000"),
        ),
    ),
    _civil_cell(
        "rank-by-timestamp",
        ("id", "r"),
        False,
        _b("select", "id", "r = rank() window(order by ts desc)"),
        rows=((6, 1), (3, 2), (1, 3), (2, 4), (4, 5), (5, 6)),
    ),
    _civil_cell(
        "first-by-timestamp",
        ("d", "f"),
        False,
        "where ts is not None",
        _b("group by d\n    select", "d", "f = first(id, order by ts, id)"),
        rows=(("1000-01-01", 6), ("2024-02-29", 2), ("2024-03-01", 3), (None, 4)),
    ),
)


@pytest.mark.parametrize("cell", _CIVIL_CELLS, ids=lambda cell: cell.name)
def test_each_civil_cell_matches_its_prewritten_oracle(
    cell: _Cell, native: _Native, tmp_path: Path
) -> None:
    fields = (("id", "Int", False), ("d", "Date", True), ("ts", "Timestamp", True))
    document = project_files.contract(project_files.source_entry("e", fields))
    root = project_files.write(tmp_path / "project", cell.program, document, "")
    _judge_civil(cell, _verified(cell.name, root)["sql"], native)


@pytest.mark.parametrize(
    "cell",
    # A single file has no aggregate `first` yet.
    [cell for cell in _CIVIL_CELLS if "first(" not in cell.program],
    ids=lambda cell: cell.name,
)
def test_each_civil_cell_holds_in_a_single_file(cell: _Cell, native: _Native) -> None:
    _judge_civil(cell, _emit(cell.program), native)


def _judge_civil(cell: _Cell, sql: str, native: _Native) -> None:
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(_CIVIL_SCHEMA)
        connection.executemany("INSERT INTO `e` VALUES (?, ?, ?)", _CIVIL_ROWS)
        cursor = connection.execute(sql)
        columns = tuple(item[0] for item in cursor.description)
        record = _Record(sql, columns, tuple(cursor.fetchall()))
    native.observe("civil_cell", [cell.program, sql, repr(record.rows)])
    _judge(cell, sql, record)


def test_a_chain_of_queries_over_calendar_calls_runs(
    native: _Native, tmp_path: Path
) -> None:
    """Each query names the value of the one before it once, in a SELECT of its own, where eight
    reads of it would each compute it again."""
    names = ["rows", *(f"q{n}" for n in range(20))]
    entry = "".join(
        f"query {name}:\n    from {below}\n    select ts = add_months(ts, 1)\n\n"
        for below, name in zip(names, names[1:], strict=False)
    )
    query = "    from q19\n    select ts\n"
    path = tmp_path / "chain"
    document = calls.project(path, "sqlite", query, entry=f"{entry}query result:")
    sql = document["sql"]
    assert sql.count(" FROM (SELECT `s0`.`c0` AS o0") == 19
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE `rows` (`ts` TEXT) STRICT")
        row = ("2024-01-31 10:11:12.000013",)
        connection.execute("INSERT INTO `rows` VALUES (?)", row)
        rows = connection.execute(sql).fetchall()
    native.observe("calendar_chain", [sql, rows])
    # The February of 2025 has 28 days.
    assert rows == [("2025-09-28 10:11:12.000013",)]


@pytest.mark.parametrize("project", (False, True), ids=("file", "project"))
def test_each_calendar_call_agrees_with_python(
    project: bool, native: _Native, tmp_path: Path
) -> None:
    """Every form of `_pietto_sql_time.py` over its rows, and over each row whose
    result leaves 1000-01-01 to 9999-12-31, where the statement fails by name."""

    statements = {
        form: calls.project(tmp_path / str(i), "sqlite", calls.body(form))["sql"]
        if project
        else calls.file_sql(tmp_path, "sqlite", calls.body(form))
        for i, form in enumerate(calls.FORMS)
    }
    if not native.qualified:
        return
    columns = ", ".join(
        f"`{name}` {'INTEGER' if kind == 'Int' else 'TEXT'}"
        for name, kind, _nullable in calls.FIELDS
    )

    def run(sql: str, *rows: tuple[Any, ...]) -> object:
        with closing(sqlite3.connect(":memory:")) as connection:
            connection.execute(f"CREATE TABLE `rows` ({columns}) STRICT")
            connection.executemany(
                "INSERT INTO `rows` VALUES (?, ?, ?, ?, ?, ?, ?)",
                [tuple(map(calls.stored, row)) for row in rows],
            )
            try:
                return sorted(connection.execute(sql).fetchall())
            except sqlite3.OperationalError as error:
                return re.sub(" out of range: .*", "", str(error))

    def answer(form: str, *rows: tuple[Any, ...]) -> object:
        try:
            return [(row[0], calls.stored(calls.expected(form, row))) for row in rows]
        except OverflowError as error:
            return f"bad JSON path: 'Pietto {error}"

    results = {
        form: [run(sql, *calls.ROWS), *(run(sql, r) for r in calls.FAILING.values())]
        for form, sql in statements.items()
    }
    native.observe("calendar", [statements, repr(results)])
    assert results == {
        form: [
            answer(form, *calls.ROWS),
            *(answer(form, row) for row in calls.FAILING.values()),
        ]
        for form in statements
    }


def _moved_hour(row: dict[str, Any]) -> Any:
    return durations.moved(row["ts"], durations.times(row["m"], durations.HOUR))


_BESIDE_A_QUOTIENT = "(ts + hours(m)) + (days(1) if m / 3.0 > 0.5 else days(2))"


def _minus_third(row: dict[str, Any]) -> int | None:
    span = durations.between(row["tn"], row["ts"])
    return durations.nearest(span, 3)


# A move counts on from the microseconds of the one inside it.
_MOVES_IN_MOVES = {
    "(ts + hours(m)) - days(1)": lambda r: durations.moved(
        _moved_hour(r), -durations.DAY
    ),
    "microseconds(1) + (hours(m) + ts)": lambda r: durations.moved(_moved_hour(r), 1),
    "tn - (ts + hours(m))": lambda r: durations.between(_moved_hour(r), r["tn"]),
    "(ts + hours(m)) - tn": lambda r: durations.between(r["tn"], _moved_hour(r)),
    "date_bin(milliseconds(700), ts + hours(m))": lambda r: durations.binned(
        700_000, _moved_hour(r)
    ),
    # A quotient of a Decimal puts the operands in a SELECT of their own.
    _BESIDE_A_QUOTIENT: lambda r: durations.moved(
        _moved_hour(r),
        durations.DAY * (1 if r["m"] is not None and r["m"] > 1 else 2),
    ),
    # A quotient stands in a SELECT of its own, which names the operands of the move.
    "(ts + hours(m)) - (tn - ts) / 3": lambda r: durations.moved(
        _moved_hour(r), _minus_third(r)
    ),
    "tn - (ts + hours(m) / 3)": lambda r: durations.between(
        durations.moved(
            r["ts"],
            durations.nearest(durations.times(r["m"], durations.HOUR), 3),
        ),
        r["tn"],
    ),
}


@pytest.mark.parametrize("project", (False, True), ids=("file", "project"))
def test_each_duration_form_agrees_with_python(
    project: bool, native: _Native, tmp_path: Path
) -> None:
    """Every form of `_pietto_sql_durations.py` over the rows of the calendar, and over
    each row whose result leaves its range, where the statement fails by name."""

    forms = {**durations.FORMS_AND_FAILS, **_MOVES_IN_MOVES}
    if not project:
        # A Decimal, of which a file has no value.
        del forms["total_seconds(tn - ts)"], forms[_BESIDE_A_QUOTIENT]
    statements = {
        form: calls.project(tmp_path / str(i), "sqlite", calls.body(form))["sql"]
        if project
        else calls.file_sql(tmp_path, "sqlite", calls.body(form))
        for i, form in enumerate(forms)
    }
    if not native.qualified:
        return
    columns = ", ".join(
        f"`{name}` {'INTEGER' if kind == 'Int' else 'TEXT'}"
        for name, kind, _nullable in calls.FIELDS
    )

    def run(sql: str, row: tuple[Any, ...]) -> object:
        with closing(sqlite3.connect(":memory:")) as connection:
            connection.execute(f"CREATE TABLE `rows` ({columns}) STRICT")
            connection.execute(
                "INSERT INTO `rows` VALUES (?, ?, ?, ?, ?, ?, ?)",
                tuple(map(calls.stored, row)),
            )
            try:
                return connection.execute(sql).fetchone()[1]
            except sqlite3.OperationalError as error:
                name = str(error).removeprefix("bad JSON path: 'Pietto ")
                return name.split(":")[0].lower().replace(" ", "_")

    def answer(form: str, row: tuple[Any, ...]) -> object:
        try:
            names = (name for name, _, _ in calls.FIELDS)
            return calls.stored(forms[form](dict(zip(names, row, strict=True))))
        except durations.Outside as error:
            return str(error)

    rows = [*calls.ROWS, *durations.FAILING.values()]
    results = {
        form: [run(sql, row) for row in rows] for form, sql in statements.items()
    }
    native.observe("durations", [statements, repr(results)])
    assert results == {form: [answer(form, row) for row in rows] for form in forms}


@pytest.mark.parametrize("query", durations.AVERAGES)
def test_an_average_of_durations_agrees_with_python(
    native: _Native, tmp_path: Path, query: str
) -> None:
    """Over the rows of the calendar, none, and more whose sum passes signed 64 bits
    while the average is a `Duration`."""
    statements = {
        form: calls.project(
            tmp_path / form,
            "sqlite",
            durations.AVERAGES[query],
            entry=durations.SPANS.format(form=form),
        )["sql"]
        for form in durations.AVERAGED
    }
    if not native.qualified:
        return
    columns = ", ".join(
        f"`{name}` {'INTEGER' if kind == 'Int' else 'TEXT'}"
        for name, kind, _nullable in calls.FIELDS
    )
    longest = (durations.ORIGIN, calls.FIRST, durations.LONGEST, None, None, 1)
    wide = tuple((i, *longest) for i in range(100, 113))
    found, answers = [], []
    for rows in (calls.ROWS, (*calls.ROWS, *wide), ()):
        with closing(sqlite3.connect(":memory:")) as connection:
            connection.execute(f"CREATE TABLE `rows` ({columns}) STRICT")
            connection.executemany(
                "INSERT INTO `rows` VALUES (?, ?, ?, ?, ?, ?, ?)",
                [tuple(map(calls.stored, row)) for row in rows],
            )
            for form, sql in statements.items():
                found.append(dict(connection.execute(sql).fetchall()))
                answers.append(durations.averages(query, form, rows))
    native.observe("averages", [statements, repr(found)])
    assert found == answers


@pytest.mark.parametrize(
    ("step", "moved"),
    (
        ("ts + hours(1)", "2024-01-01 {0:02}:00:00.000000"),
        ("add_months(ts, 1)", "2024-{1:02}-01 00:00:00.000000"),
        ("date_bin(minutes(7), ts + hours(1))", None),
    ),
)
def test_a_chain_of_tables_moves_each_time_once(
    step: str, moved: str | None, native: _Native, tmp_path: Path
) -> None:
    """Each table more costs as much as the one before it, counted in the steps of SQLite's
    machine, and moves no time of a row that the last query leaves out."""

    def chain(length: int) -> str:
        tables = "".join(
            f"table t{n}:\n    from {f't{n - 1}' if n else 'rows'}\n"
            f"    select id, ts = {step}\n\n"
            for n in range(length)
        )
        return calls.project(
            tmp_path / str(length),
            "sqlite",
            f"    from t{length - 1}\n    where id <= 50\n    select id, ts\n",
            entry=f"{tables}query result:",
        )["sql"]

    statements = {length: chain(length) for length in (2, 4, 8)}
    if not native.qualified:
        return
    first, last = "2024-01-01 00:00:00.000000", calls.stored(calls.LAST_TIME)
    steps = {}
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE `rows` (`id` INTEGER NOT NULL, `ts` TEXT) STRICT"
        )
        connection.executemany(
            "INSERT INTO `rows` VALUES (?, ?)",
            [(n, first if n <= 50 else last) for n in range(1, 101)],
        )
        for length, sql in statements.items():
            ticks = count(1)
            # A chain that computes a time at each read stops here, at about 100 times these steps.
            connection.set_progress_handler(lambda: next(ticks) > 3_000_000, 1)
            rows = connection.execute(sql).fetchall()
            connection.set_progress_handler(None, 0)
            steps[length] = next(ticks)
            assert len(rows) == 50
            if moved is not None:
                assert {at for _, at in rows} == {moved.format(length, length + 1)}
    native.observe("moved_chains", [statements, repr(steps)])
    assert steps[8] - steps[4] < 3 * (steps[4] - steps[2])


@pytest.mark.parametrize("project", (False, True), ids=("file", "project"))
def test_a_sum_of_durations_fails_past_its_range_alone(
    project: bool, native: _Native, tmp_path: Path
) -> None:
    """A total inside the range is exact though its partial sums leave 64 bits, in a group and
    over a window; one outside it fails by name, not as an Int does."""

    day = 86_400_000_000
    # The last Timestamp less the first, about 9,000 years.
    longest = 284_012_524_799_499_999
    grouped, window = (
        calls.project(tmp_path / str(i), "sqlite", query)["sql"]
        if project
        else calls.file_sql(tmp_path, "sqlite", query)
        for i, query in enumerate(
            (
                "    from rows\n    select s = sum((tn - ts) * 3)\n",
                "    from rows\n    let w = (tn - ts) * 3\n    select id, s = sum(w)"
                " window(rows between unbounded preceding and unbounded following)\n",
            )
        )
    )
    if not native.qualified:
        return
    first, last = calls.stored(durations.FIRST_TIME), calls.stored(calls.LAST_TIME)

    def run(sql: str, *times: tuple[str | None, str | None]) -> object:
        with closing(sqlite3.connect(":memory:")) as connection:
            connection.execute(
                "CREATE TABLE `rows` (`id` INTEGER, `ts` TEXT, `tn` TEXT) STRICT"
            )
            rows = [(i, *pair) for i, pair in enumerate(times)]
            connection.executemany("INSERT INTO `rows` VALUES (?, ?, ?)", rows)
            try:
                return (connection.execute(sql).fetchone() or (None,))[-1]
            except sqlite3.OperationalError as error:
                return str(error).split(":")[1].strip()

    up, down = (first, last), (last, first)
    dated = (first, "1000-01-02 00:00:00.000000")
    results = {
        str(times): [run(sql, *times) for sql in (grouped, window)]
        for times in (
            [],
            [(None, first)],
            [up],
            [up] * 20 + [down] * 20 + [dated],
            [up, up],
            [down, down],
            [up] * 20,
        )
    }
    native.observe("duration_sums", [grouped, window, repr(results)])
    failed = "'Pietto Duration overflow"
    # The window has no row to stand in where the table has none.
    assert results.pop(str([])) == [0, None]
    assert results.pop(str([(None, first)])) == [0, 0]
    assert list(results.values()) == [
        [value, value] for value in (3 * longest, 3 * day, failed, failed, failed)
    ]


@pytest.mark.parametrize("form", ("tn + {}", "(tn - ts) + {}", "{} * scalar one.n"))
def test_a_duration_check_runs_beside_a_none(
    form: str, native: _Native, tmp_path: Path
) -> None:
    # SQLite skips an operand that holds a subquery where the other one is NULL.
    sql = calls.project(
        tmp_path / "project",
        "sqlite",
        "    from rows\n    select id, v = "
        + form.format("hours(scalar one.n)")
        + "\n",
        entry="query one:\n    from rows\n    select n\n    order by id\n    limit 1\n\n"
        "query result:",
    )["sql"]
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE `rows` (`id`, `ts`, `tn`, `n`)")
        connection.execute("INSERT INTO `rows` VALUES (1, NULL, NULL, 1 << 62)")
        with pytest.raises(sqlite3.OperationalError) as failed:
            connection.execute(sql).fetchall()
    native.observe("duration_beside_none", [sql, str(failed.value)])
    assert str(failed.value).startswith("bad JSON path: 'Pietto Duration overflow:")


_ASKED = "any(o.id == rows.id for o in rows)"


@pytest.mark.parametrize(
    ("form", "value"),
    (
        # The SQL reads `late` once more behind the operand with the subquery, without its check.
        (f"months_between(late, ts if {_ASKED} else tn)", -1),
        ("months_between(late, ts + (ts - ts) / 2)", -1),
        (f"(ts if {_ASKED} else tn) - late", -29 * 86_400_000_000),
        (f"hours(1 if {_ASKED} else 2) + late", "2024-02-29 11:00:00.000000"),
        (f"add_months(late, 1 if {_ASKED} else 2)", "2024-03-29 10:00:00.000000"),
        # One operand holds the check and the subquery, and the other one is NULL.
        (f"months_between(tn, late if {_ASKED} else ts)", None),
        (f"months_between(late if {_ASKED} else ts, tn)", None),
        (f"add_months(tn, month(late) if {_ASKED} else 2)", None),
        # So is a field in a row without a partner.
        (f"months_between(r.ts, late if {_ASKED} else rows.ts)", None),
        # SQLite does not see the first subquery, which stands behind the COLLATE of the `==`.
        (
            "months_between(add_months(ts if (scalar top.t) == ts else tn, n),"
            f" ts if {_ASKED} else tn)",
            -1,
        ),
        # `ts` itself is never NULL, so SQLite skips none of these checks.
        (f"months_between(ts, late if {_ASKED} else ts)", 1),
        (f"months_between(late if {_ASKED} else ts, ts)", -1),
        (
            f"add_months(ts, month(late) if {_ASKED} else 2)",
            "2024-03-31 10:00:00.000000",
        ),
    ),
)
def test_a_time_check_runs_beside_a_subquery(
    form: str, value: object, native: _Native, tmp_path: Path
) -> None:
    # A time past 9999 is NULL where no check runs, and beside a NULL SQLite skips an operand that
    # holds a subquery, with the checks in it.
    form = form.replace("late", "add_months(rows.ts, rows.n)")
    join = "    let r = rows\n    left join r on r.id == rows.id + 1\n"
    join = join if "r.ts" in form else ""
    query = f"    from rows\n{join}    select id = rows.id, v = {form}\n"
    entry = "query top:\n    from rows\n    select t = max(ts)\n\nquery result:"
    sql = calls.project(tmp_path / "project", "sqlite", query, entry=entry)["sql"]
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE `rows` (`id`, `ts`, `tn`, `n`)")
        connection.execute(
            "INSERT INTO `rows` VALUES (1, '2024-01-31 10:00:00.000000', NULL, 1)"
        )
        rows = connection.execute(sql).fetchall()
        connection.execute("UPDATE `rows` SET `n` = 1 << 40")
        with pytest.raises(sqlite3.OperationalError) as failed:
            connection.execute(sql).fetchall()
    native.observe("time_beside_subquery", [sql, rows, str(failed.value)])
    assert rows == [(1, value)]
    assert str(failed.value).startswith("bad JSON path: 'Pietto Timestamp out of range")


def _of_table(name: str, other: str) -> str:
    return f"({name} if any(o.id == t.id for o in rows) else {other})"


@pytest.mark.parametrize("project", (False, True), ids=("file", "project"))
@pytest.mark.parametrize("place", ("select", "on"))
@pytest.mark.parametrize(
    ("form", "value", "failure"),
    (
        (f"t.dn - {_of_table('t.moved', 't.d')}", 86_400_000_000, "Date out of"),
        (f"{_of_table('t.moved', 't.d')} - t.dn", -86_400_000_000, "Date out of"),
        (f"t.m % 7 + {_of_table('month(t.late)', '1')}", 7, "Timestamp out of"),
        (f"{_of_table('month(t.late)', '1')} * month(t.tn)", 2, "Timestamp out of"),
        (f"t.m + {_of_table('t.square', '1')}", 6, "integer overflow"),
        (f"Float({_of_table('t.square', '1')}) * Float(t.m)", 5.0, "integer over"),
        # SQLite sees no subquery that comes in with a column, so it runs this check too.
        ("t.dn - t.asked", 86_400_000_000, "Date out of"),
    ),
)
def test_a_check_in_a_column_runs_beside_a_subquery_and_a_none(
    form: str,
    value: object,
    failure: str,
    place: str,
    project: bool,
    native: _Native,
    tmp_path: Path,
) -> None:
    # The check stands in the SQL of the table alone. SQLite writes it into the query, and skips it
    # there with the operand that holds the subquery.
    entry = (
        "table t:\n    from rows\n    select:\n        id\n        ts\n        tn\n        d\n"
        "        dn\n        m\n        late = add_months(ts, n)\n        moved = add_months(d, n)\n"
        f"        asked = add_months(d, n) if {_ASKED} else d\n        square = n * n\n\n"
        "query result:"
    )
    query, answer = {
        "select": (f"    select id = t.id, v = {form}\n", [(1, None), (2, value)]),
        "on": (
            "    let r = rows\n"
            f"    inner join r on r.id == t.id and ({form}) is None\n    select id = t.id\n",
            [(1,)],
        ),
    }[place]
    query = f"    from t\n{query}"
    if project:
        sql = calls.project(tmp_path / "project", "sqlite", query, entry=entry)["sql"]
    else:
        sql = calls.file_sql(tmp_path, "sqlite", query, entry)
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE `rows` (`id`, `ts`, `d`, `tn`, `dn`, `n`, `m`)"
        )
        times = ("2024-01-31 10:00:00.000000", "2024-01-31")
        connection.executemany(
            "INSERT INTO `rows` VALUES (?, ?, ?, ?, ?, 1, ?)",
            ((1, *times, None, None, None), (2, *times, times[0], "2024-03-01", 5)),
        )
        rows = connection.execute(sql).fetchall()
        connection.execute("UPDATE `rows` SET `n` = 1 << 40 WHERE `id` = 1")
        with pytest.raises(sqlite3.OperationalError, match=failure) as failed:
            connection.execute(sql).fetchall()
    native.observe("column_beside_subquery", [sql, rows, str(failed.value)])
    assert rows == answer


@pytest.mark.parametrize(
    "form",
    (
        "(tn - ts) + (at - ts)",
        "tn < start + hours(n)",
        "start + hours(n) >= tn",
        "tn == start + hours(n)",
        "2 if start + hours(n) < tn else 3",
    ),
)
def test_a_check_in_a_subquery_of_its_own_runs_beside_a_none(
    form: str, native: _Native, tmp_path: Path
) -> None:
    # A move of a computed time stands over its operands, in a subquery, which SQLite skips where
    # the other operand is NULL, but for one behind a COLLATE.
    sql = calls.file_sql(
        tmp_path,
        "sqlite",
        f"    from late\n    select id, v = {form}\n",
        "table late:\n    from rows\n    select:\n        id\n        n\n        ts\n        tn\n"
        "        start = ts + hours(1)\n        at = ts + hours(n)\n\nquery result:",
    )
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE `rows` (`id`, `ts`, `tn`, `n`)")
        connection.execute(
            "INSERT INTO `rows` VALUES (1, '2024-01-31 00:00:00.000000', NULL, 1 << 62)"
        )
        with pytest.raises(sqlite3.OperationalError) as failed:
            connection.execute(sql).fetchall()
    native.observe("duration_beside_none", [sql, str(failed.value)])
    assert str(failed.value).startswith("bad JSON path: 'Pietto Duration overflow:")


@pytest.mark.parametrize(
    "form", ("tn + {}", "tn - (ts + {})", "(tn - ts) + {}", "dn - (d + days({count}))")
)
def test_a_duration_check_of_a_file_runs_beside_a_none(
    form: str, native: _Native, tmp_path: Path
) -> None:
    # A branch that a row can leave out keeps its `any(...)` in place. SQLite skips an operand
    # that holds a subquery where the other one is NULL.
    count = "n if any(o.k == rows.id for o in one) else 1"
    query = form.format(f"hours({count})", count=count)
    start = "ts" if form.startswith("tn +") else "hours(1)"
    sql = calls.file_sql(
        tmp_path,
        "sqlite",
        f"    from rows\n    select id, v = {start} if m == 1 else {query}\n",
        entry="query one:\n    from rows\n    select k = id\n\nquery result:",
    )
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE `rows` (`id`, `ts`, `d`, `tn`, `dn`, `n`, `m`)"
        )
        times = ("2024-01-31 00:00:00.000000", "2024-01-31", None, None)
        connection.execute(
            "INSERT INTO `rows` VALUES (1, ?, ?, ?, ?, 1 << 62, 2)", times
        )
        with pytest.raises(sqlite3.OperationalError) as failed:
            connection.execute(sql).fetchall()
    native.observe("duration_beside_none", [sql, str(failed.value)])
    assert str(failed.value).startswith("bad JSON path: 'Pietto Duration overflow:")


@pytest.mark.parametrize("step", ("ts + hours(1)", "add_months(ts, 1)"))
@pytest.mark.parametrize("union", (False, True), ids=("tables", "union"))
def test_tables_that_each_move_the_time_before_compute_it_once(
    step: str, union: bool, native: _Native, tmp_path: Path
) -> None:
    """SQLite writes such a table into its reader, whose call reads its operand up to six times."""

    tables = "table t0:\n    from rows\n    select id, ts\n\n"
    for i in range(4):
        tables += f"table m{i}:\n    from t{i}\n    select id, ts = {step}\n\n"
        body = "union all m{}, t0" if union else "from m{}\n    select id, ts"
        tables += f"table t{i + 1}:\n    {body.format(i)}\n\n"
    query = "    from t4\n    select id, v = ts + hours(1)\n"
    sql = calls.file_sql(tmp_path, "sqlite", query, f"{tables}query result:")
    if not native.qualified:
        return
    calculated = 0

    def seconds(text: str) -> int:
        nonlocal calculated
        calculated += 1
        return calendar.timegm(datetime.fromisoformat(text).timetuple())

    def day(text: str, months: str, _floor: str) -> str:
        nonlocal calculated
        calculated += 1
        moved = calls.add_months(datetime.fromisoformat(text), int(months.split()[0]))
        return str(moved.date())

    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE `rows` (`id` INTEGER, `ts` TEXT) STRICT")
        connection.execute(
            "INSERT INTO `rows` VALUES (1, '2024-01-31 10:00:00.000000')"
        )
        rows = connection.execute(sql).fetchall()
        # The function of SQLite that each move calls, counted.
        if step.startswith("ts"):
            connection.create_function("unixepoch", 1, seconds)
        else:
            connection.create_function("date", 3, day)
        # Another text, as Python keeps the statement of the first one.
        assert connection.execute(sql + "\n").fetchall() == rows
    native.observe("moved_once", [sql, rows, calculated])
    late = "2024-01-31 15" if step.startswith("ts") else "2024-05-29 11"
    assert (1, f"{late}:00:00.000000") in rows
    # Five moves, each of which calls it for its check, its seconds and its microseconds.
    assert 0 < calculated <= 5 * 3 * len(rows)


# Rows of `rows` with a time and a number that no test may move or triple in the last one.
_OPEN_ENDED = (
    (1, "2024-01-01 10:00:00.000000", 3, "2024-01-01 12:00:00.000000"),
    (2, "2024-01-02 10:00:00.000000", 4, "2024-01-03 00:00:00.000000"),
    (3, "2024-01-05 10:00:00.000000", 1 << 62, "9999-12-31 00:00:00.000000"),
)
_SPANS = "table spans:\n    from rows\n    select id, n, tn, start = ts + hours(9)\n\n"
_AGAIN = "table again:\n    from spans\n    select id, n, start = start + hours(1)\n\n"
_FLAGS = (
    "table flags:\n    from spans\n    select id, n, short = tn - start < days(30)\n\n"
)
_TRIPLES = "table triples:\n    from rows\n    select id, tn, start = ts + hours(9), big = n * 3\n\n"
_DAYS = """table days:
    from spans
    let day = add_months(start, 1)
    group by day
    select day, id = max(n) - 2, most = max(n)

"""
_TOTALS = (
    "table totals:\n    from rows\n    group by id\n    select id, most = max(n)\n\n"
)
_PLACES = """table places:
    from rows
    select id, n, place = row_number() window(partition by n order by id)

"""
_BOTH = """table pairs:
    from rows
    select id, n

table both:
    union distinct pairs, pairs

"""
_EVERY = _BOTH.replace("distinct", "all")
_SORTED = "table ordered:\n    from rows\n    select id, n\n    order by n, id\n\n"
_SHORT = "tn - start < days(30)"
_BESIDE = """from rows
    let o = {}
    left join o on o.id == rows.id and {{}} and o.n * 3 < 100
    select id = o.id"""
_JOINED = """from spans
    let o = rows
    inner join o on o.id == spans.id and {}
    where {}
    select id = spans.id"""


def _open_ended(connection: sqlite3.Connection) -> None:
    connection.execute(
        "CREATE TABLE `rows` (`id` INTEGER, `ts` TEXT, `n` INTEGER, `tn` TEXT) STRICT"
    )
    connection.executemany("INSERT INTO `rows` VALUES (?, ?, ?, ?)", _OPEN_ENDED)


@pytest.mark.parametrize(
    ("tables", "first", "query"),
    (
        (_SPANS, _SHORT, "from spans\n    where {} and n * 3 < 100\n    select id"),
        (
            _SPANS,
            _SHORT,
            'from spans\n    where {} and tn + days(1) < "2024-06-01 00:00:00"\n    select id',
        ),
        (
            _SPANS,
            "months_between(start, tn) < 5",
            "from spans\n    where {} and 0 <= n * 3 <= 100\n    select id",
        ),
        (
            _SPANS,
            _SHORT,
            "from spans\n    where id > 0 and {} and id < 9 and (n * 3 < 100 or n * 5 < 7)\n"
            "    select id",
        ),
        (
            _SPANS + _AGAIN,
            'start < "2024-01-05 00:00:00"',
            "from again\n    where {} and n * 3 < 100\n    select id",
        ),
        (
            _SPANS,
            _SHORT,
            "from spans\n    let short = {}\n    where short and n * 3 < 100\n    select id",
        ),
        (
            _SPANS + _FLAGS,
            "short",
            "from flags\n    where {} and 100 / (n - 4611686018427387904) < 9\n    select id",
        ),
        (
            _TRIPLES,
            _SHORT,
            "from triples\n    where {} and big < 100\n    select id",
        ),
        (
            _TRIPLES,
            _SHORT,
            "from triples\n    where {}\n    group by id, big\n    select id, big, c = count()\n"
            "    having big < 100",
        ),
        (
            _SPANS,
            'day < "2024-02-05 00:00:00"',
            "from spans\n    let day = add_months(start, 1)\n    group by day\n    select v = max(n) - 2, day\n    having {} and max(n) * 3 < 100",
        ),
        (
            _SPANS + _DAYS,
            'day < "2024-02-05 00:00:00"',
            'from days\n    where {} and day + hours(most * 3) > "2024-01-01 00:00:00"\n'
            "    select id",
        ),
        (
            _TOTALS,
            "most < 9",
            "from totals\n    where {} and most * 3 < 100\n    select id",
        ),
        (
            _PLACES,
            "n < 9",
            "from places\n    where {} and n * 3 < 100\n    select id, place",
        ),
        (_BOTH, "n < 9", "from both\n    where {} and n * 3 < 100\n    select id"),
        (
            _EVERY,
            "n < 9",
            "from both\n    where {} and n * 3 < 100\n    group by id\n    select id, c = count()",
        ),
        (_EVERY, "o.n < 9", _BESIDE.format("both")),
        (
            _SORTED,
            "n < 9",
            "from ordered\n    where {} and n * 3 < 100\n    group by id\n    select id, c = count()",
        ),
        (
            "",
            "n < 9",
            "from rows\n    select id, n, place = row_number() window(partition by n order by id)\n"
            "    qualify {} and n * 3 < 100",
        ),
        (_SPANS, 'o.start < "2024-01-05 00:00:00"', _BESIDE.format("spans")),
        (
            "",
            "max(n) != 4611686018427387904",
            "from rows\n    group by id\n    select id, most = max(n)\n"
            "    having {} and 100 / (max(n) - 4611686018427387904) < 9",
        ),
        (
            _SPANS,
            _SHORT,
            "from spans\n    where {} and any(o.id == spans.id and spans.n * 3 < 100 for o in rows)\n"
            "    select id",
        ),
        (
            _SPANS,
            "spans.tn - spans.start < days(30)",
            _JOINED.format("{} and spans.n * 3 < 100", "o.id < 9"),
        ),
        (
            _SPANS,
            "spans.tn - spans.start < days(30)",
            _JOINED.format("o.n * 3 < 100", "{}"),
        ),
    ),
    ids=(
        "number",
        "moved",
        "range",
        "parts",
        "chain",
        "let",
        "column",
        "read",
        "key",
        "having",
        "groups",
        "totals",
        "places",
        "sets",
        "every-group",
        "every-left",
        "ordered",
        "qualify",
        "left",
        "quotient",
        "any",
        "on",
        "where-and-on",
    ),
)
def test_a_row_that_an_earlier_test_leaves_out_runs_no_later_check(
    tables: str, first: str, query: str, native: _Native, tmp_path: Path
) -> None:
    """SQLite runs the parts of a condition that hold a subquery of the row after all others, takes
    those over a relation that it does not write into the reader into it, the last one first, and
    fills an index that it builds for a LEFT JOIN by the parts over stored columns alone."""

    kept, every = (
        calls.file_sql(
            tmp_path,
            "sqlite",
            f"    {query.format(test)}\n",
            f"{tables}query result:",
        )
        # The check fails for the row that the first test leaves out.
        for test in (first, f"({first} or True)")
    )
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _open_ended(connection)
        found = sorted({row[0] for row in connection.execute(kept)} - {None})
        with pytest.raises(sqlite3.OperationalError) as failed:
            connection.execute(every).fetchall()
    native.observe("tests_in_order", [kept, found, str(failed.value)])
    assert found == [1, 2]


@pytest.mark.parametrize(
    ("query", "rows"),
    (
        (
            """    let few:
        values(id: Int, n: Int):
            3, 4611686018427387904
    from few
    where n < 9 and n * 3 < 100
    select id
""",
            [],
        ),
        (
            """    from rows
    let o = marked
    left join o on o.id == rows.id and o.kept and o.n * 3 < 100
    select id = rows.id, other = o.id
""",
            [(1, None), (2, None), (3, None)],
        ),
    ),
    ids=("values", "constant"),
)
def test_a_test_that_no_row_passes_keeps_all_from_a_later_check(
    query: str, rows: list[object], native: _Native, tmp_path: Path
) -> None:
    marked = "table marked:\n    from rows\n    select id, n, kept = False\n\n"
    sql = calls.file_sql(tmp_path, "sqlite", query, f"{marked}query result:")
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _open_ended(connection)
        found = connection.execute(sql).fetchall()
    native.observe("no_row_passes", [sql, repr(found)])
    assert found == rows


@pytest.mark.parametrize(
    "table",
    (
        "table one:\n    from rows\n    group by id, n\n    select id, n, m = max(m)\n\n",
        "table each:\n    from rows\n    select id, n, m\n\n"
        "table one:\n    union all each, each\n\n",
    ),
    ids=("group", "every"),
)
def test_a_check_beside_another_input_loses_no_row_by_two_indexes(
    table: str, native: _Native, tmp_path: Path
) -> None:
    """SQLite writes the parts beside an OR into the search by each index of the OR, but computes a
    subquery in them once. It writes none in which it sees the subquery."""
    sql = calls.file_sql(
        tmp_path,
        "sqlite",
        "    from rows\n    let o = one\n"
        "    inner join o on (rows.id == o.id or rows.n == o.n) and o.n > 0 and o.m > rows.m * 3\n"
        "    select id = rows.id, other = o.id\n",
        f"{table}query result:",
    )
    if not native.qualified:
        return
    found = []
    for indexes in ((), ("id, m", "n")):
        with closing(sqlite3.connect(":memory:")) as connection:
            connection.execute(
                "CREATE TABLE `rows` (`id` INTEGER, `n` INTEGER, `m` INTEGER) STRICT"
            )
            connection.executemany(
                "INSERT INTO `rows` VALUES (?, ?, ?)",
                [(n, n % 4 + 1, n % 5) for n in range(20)],
            )
            for number, columns in enumerate(indexes):
                connection.execute(f"CREATE INDEX `by_{number}` ON `rows` ({columns})")
            found.append(sorted(connection.execute(sql).fetchall()))
            plan = connection.execute(f"EXPLAIN QUERY PLAN {sql}").fetchall()
    native.observe("rows_by_two_indexes", [sql, found])
    assert any("MULTI-INDEX OR" in row[3] for row in plan)
    assert found[0] == found[1] != []


_LOW = "table low:\n    from {}\n    select id, n, big = n * 3, less = n - 1\n\n"
_LOWS = _EVERY + _LOW.format("both")
_LAST = "from low\n    where id > 0 and {}\n    select id"


@pytest.mark.parametrize(
    ("tables", "query"),
    (
        (_LOWS, _LAST.format("(n > 9 or big < 100)")),
        (_LOWS, _LAST.format("(less > 9 or big < 100)")),
        (_LOWS, _LAST.format("(n < 9 and big > 0 or id == 3)")),
        (_LOWS, _LAST.format("not (n < 9 and big > 100)")),
        (
            _LOWS
            + "table fine:\n    from low\n    select id, ok = n > 9 or big < 100\n\n",
            "from fine\n    where id > 0 and ok\n    select id",
        ),
        (
            _SORTED + _LOW.format("ordered"),
            "from low\n    where id > 0 and (n > 9 or big < 100)\n    group by id\n"
            "    select id, c = count()",
        ),
        (
            "table tops:\n    from rows\n    group by id\n    select id, n = max(n)\n\n"
            + _LOW.format("tops"),
            _LAST.format("(n > 9 or big < 100)"),
        ),
        (
            _LOW.format("rows"),
            "from rows\n    let o = low\n"
            "    left join o on o.id == rows.id and o.less > 0 and (o.n > 9 or o.big < 100)\n"
            "    select id = o.id",
        ),
    ),
    ids=("every", "checks", "and", "not", "column", "ordered", "group", "left"),
)
def test_an_or_behind_a_test_keeps_its_right_side_from_a_row(
    tables: str, query: str, native: _Native, tmp_path: Path
) -> None:
    """SQLite runs both sides of an `or` that is a value, as in a subquery, and the right one first
    where only the left one holds a subquery."""
    kept, every = (
        calls.file_sql(tmp_path, "sqlite", f"    {body}\n", f"{tables}query result:")
        for body in (query, "from low\n    select big")
    )
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _open_ended(connection)
        found = sorted({row[0] for row in connection.execute(kept)})
        # `big` fails for the last row.
        with pytest.raises(sqlite3.OperationalError):
            connection.execute(every).fetchall()
    native.observe("or_in_order", [kept, found])
    assert found == [1, 2, 3]


@pytest.mark.parametrize(
    ("value", "found"),
    (
        ("n > 9 or big < 100", [True, True, True]),
        ("n < 9 and big > 9", [False, True, False]),
        ("not (n < 9 and big > 9)", [True, False, True]),
        ("0 <= n <= 9 <= big or True", [True, True, True]),
        ("-9 <= -n <= big", [True, True, False]),
        ("id == 3 or big < 100 or n * 5 < 7", [True, True, True]),
        ("id == 3 or less * 2 < 1 or big < 100", [True, True, True]),
        ("any(o.id == low.id for o in rows) or big < 100", [True, True, True]),
        ("(1 if n > 9 or big < 10 else 0) > 0", [True, False, True]),
        ("(1 if 0 <= nullif(n, n) <= big else 0) < 1", [True, True, True]),
        ("(n < 9 and big > 9) or id == 3 or big < 0", [False, True, True]),
    ),
    ids=(
        "or",
        "and",
        "not",
        "chain",
        "range",
        "own",
        "last",
        "any",
        "if",
        "none",
        "nest",
    ),
)
@pytest.mark.parametrize("place", ("value", "column", "where"))
@pytest.mark.parametrize("mode", ("file", "project"))
def test_a_check_that_comes_in_with_a_column_runs_behind_the_left_side(
    value: str,
    found: list[bool],
    place: str,
    mode: str,
    native: _Native,
    tmp_path: Path,
) -> None:
    """Of an `and`, an `or` or a range, as a check in the program's own text."""
    query = {
        "value": f"from low\n    select id, ok = {value}",
        "column": "from fine\n    select id, ok",
        "where": f"from low\n    where {value}\n    select id, ok = True",
    }[place]
    fine = f"table fine:\n    from low\n    select id, ok = {value}\n\n"
    entry = f"{_LOW.format('rows')}{fine}query result:"
    sql = _sql(mode, tmp_path, f"    {query}\n", entry)
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _open_ended(connection)
        rows = sorted(connection.execute(sql).fetchall())
    native.observe("column_check_in_order", [sql, rows])
    expected = enumerate(found, 1)
    assert rows == [(n, ok) for n, ok in expected if ok or place != "where"]


@pytest.mark.parametrize("mode", ("file", "project"))
@pytest.mark.parametrize("place", ("inline", "direct", "column"))
def test_a_subquery_column_guards_a_later_check(
    mode: str, place: str, native: _Native, tmp_path: Path
) -> None:
    """A reader can take the conjunction as a whole column of its WHERE."""
    guard = "any(o.id == rows.id and o.n > 9 for o in rows)"
    tables = f"table low:\n    from rows\n    select id, q = {guard}, big = n * 3\n\n"
    source, test = "low", "not q and big < 100"
    if place == "inline":
        tables = ""
        source, test = "rows", f"not {guard} and n * 3 < 100"
    elif place == "column":
        tables += f"table fine:\n    from low\n    select id, flag = {test}\n\n"
        source, test = "fine", "flag"
    query = f"    from {source}\n    where {test}\n    select id\n"
    sql = _sql(mode, tmp_path, query, f"{tables}query result:")
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _open_ended(connection)
        rows = sorted(connection.execute(sql).fetchall())
        connection.execute("UPDATE `rows` SET n = ? WHERE id = 3", (-(1 << 62),))
        with pytest.raises(sqlite3.OperationalError, match="integer overflow"):
            connection.execute(sql).fetchall()
    native.observe("subquery_before_check", [sql, rows])
    assert rows == [(1,), (2,)]


@pytest.mark.parametrize("indexed", (False, True))
@pytest.mark.parametrize("operator", ("x.id == low.big", "same_value(x.id, low.big)"))
def test_a_checked_column_in_a_nested_lookup_waits_for_the_outer_guard(
    indexed: bool, operator: str, native: _Native, tmp_path: Path
) -> None:
    """An index lookup can run the right side before a guard hidden by a projection."""
    entry = """table low:
    from rows
    select id, q = any(o.id == rows.id and o.n > 9 for o in rows), big = n * 3

query result:"""
    query = f"    from low\n    select id, flag = any(not low.q and {operator} for x in rows)\n"
    sql = _sql("project", tmp_path, query, entry)
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _open_ended(connection)
        if indexed:
            connection.execute("CREATE INDEX by_id ON `rows`(id)")
        connection.execute("UPDATE `rows` SET n = 1 WHERE id = 1")
        rows = sorted(connection.execute(sql))
        connection.execute("UPDATE `rows` SET n = ? WHERE id = 3", (-(1 << 62),))
        with pytest.raises(sqlite3.OperationalError, match="integer overflow"):
            connection.execute(sql).fetchall()
    native.observe("a_guard_before_a_lookup", [sql, rows])
    assert rows == [(1, 1), (2, 0), (3, 0)]


_LOW_FIRST = _LOW.format("rows").removesuffix("\n") + "    order by id\n\n"
_FEW = "    where any(o.id == low.id and o.n < 9 for o in rows)\n"


@pytest.mark.parametrize(
    ("value", "found"),
    (
        ("n > 9 or big < 100", [True, True, True]),
        ("n < 9 and big > 9", [False, True, False]),
        ("not (n < 9 and big > 9)", [True, False, True]),
        ("0 <= n <= 9 <= big or True", [True, True, True]),
        ("(n > 9 or big < 10) and (n > 9 or big < 12) or n == 4", [True, True, True]),
        ("(1 if n > 9 or big < 10 else 0) > 0", [True, False, True]),
    ),
    ids=("or", "and", "not", "chain", "nested", "if"),
)
@pytest.mark.parametrize("place", ("value", "column", "every", "limit"))
def test_a_check_of_an_ordered_table_runs_behind_the_left_side(
    value: str, found: list[bool], place: str, native: _Native, tmp_path: Path
) -> None:
    """SQLite computes an ordered table by itself, with each check for every row, where an output of
    its reader holds a function or a subquery."""
    query = {
        "column": "from fine\n    select id, ok",
        "every": f"from both\n    select id, ok = {value}",
        "limit": f"from low\n    select id, ok = {value}\n    order by id\n    limit 9",
    }.get(place, f"from low\n    select id, ok = {value}")
    fine = f"table fine:\n    from low\n    select id, ok = {value}\n\n"
    more = _LOW_FIRST.replace("low", "more")
    both = f"{more}table both:\n    union all low, more\n\n"
    sql = calls.file_sql(
        tmp_path,
        "sqlite",
        f"    {query}\n",
        f"{_LOW_FIRST}{fine}{both}query result:",
    )
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _open_ended(connection)
        rows = sorted(connection.execute(sql).fetchall())
    native.observe("ordered_column_check", [sql, rows])
    times = 2 if place == "every" else 1
    assert rows == [(n, ok) for n, ok in enumerate(found, 1) for _ in range(times)]


@pytest.mark.parametrize(
    "order", ("", "    order by id\n"), ids=("any-order", "ordered")
)
@pytest.mark.parametrize(
    ("value", "found"),
    (("n < 0 or big < 10", [1, 0]), ("n > 0 and big > 9", [0, 1])),
    ids=("or", "and"),
)
def test_a_check_of_an_ordered_table_runs_for_no_row_that_a_where_leaves_out(
    value: str, found: list[int], order: str, native: _Native, tmp_path: Path
) -> None:
    """Also by a test that SQLite does not take into the table."""
    low = _LOW.format("rows").removesuffix("\n") + f"{order}\n"
    kept, every = (
        calls.file_sql(
            tmp_path,
            "sqlite",
            f"    from low\n{where}    select id, ok = {value}\n",
            f"{low}query result:",
        )
        for where in (_FEW, "")
    )
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _open_ended(connection)
        rows = sorted(connection.execute(kept).fetchall())
        # `big` fails for the last row.
        with pytest.raises(sqlite3.OperationalError):
            connection.execute(every).fetchall()
    native.observe("ordered_check_behind_a_where", [kept, rows])
    assert rows == list(enumerate(found, 1))


@pytest.mark.parametrize(
    ("tables", "query", "found"),
    (
        (
            "table fine:\n    from later\n"
            "    select id, tn, start, ok = n < 0 or big < 100\n\n",
            "from fine\n    where tn - start < days(30) and ok\n    select id",
            [(1,), (2,)],
        ),
        (
            _SORTED,
            "from ordered\n    select id, ok = any(o.tn - o.start < days(30)"
            " and (o.n < 0 or o.big < 9) == True for o in later)",
            [(1, 0), (2, 0), (3, 0)],
        ),
    ),
    ids=("column", "any"),
)
def test_a_guarded_value_behind_a_part_with_a_subquery_waits_for_it(
    tables: str, query: str, found: list[object], native: _Native, tmp_path: Path
) -> None:
    """The guard of an output over an ordered table holds no subquery, so SQLite would run a part
    that reads it before one that does; a condition inside such an output keeps its own form."""
    sql = calls.file_sql(
        tmp_path, "sqlite", f"    {query}\n", f"{_LATER}{tables}query result:"
    )
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _open_ended(connection)
        # `big` fails for the last row, which the first part leaves out.
        rows = sorted(connection.execute(sql).fetchall())
    native.observe("guard_behind_a_subquery", [sql, rows])
    assert rows == found


_LATER = (
    "table later:\n    from rows\n"
    "    select id, n, tn, start = ts + hours(9), big = n * 3\n    order by id\n\n"
)
_FINE = (
    f"{_LOW_FIRST}table passed:\n    from low\n    select id, n, big\n\n"
    "table fine:\n    from passed\n    select id, n, big, ok = n < 9 and big > 9\n\n"
)
_AGAIN_FINE = (
    _FINE.replace("low", "more").replace("passed", "next").replace("fine", "again")
)
_ANY_ORDER = f"{_FINE}{_AGAIN_FINE}".replace("    order by id\n", "")
_REACHES = {
    "one": (_FINE, "from fine\n    where {}\n    "),
    "union": (
        f"{_FINE}{_AGAIN_FINE}table both:\n    union all fine, again\n\n",
        "from both\n    where {}\n    ",
    ),
    "table": (
        f"{_FINE}table picked:\n    from fine\n    where {{}}\n    select id, n\n\n",
        "from picked\n    ",
    ),
    "table-of-union": (
        f"{_ANY_ORDER}table both:\n    union all fine, again\n\n"
        "table picked:\n    from both\n    where {}\n    select id, n\n\n",
        "from picked\n    ",
    ),
}


@pytest.mark.parametrize("place", _REACHES)
@pytest.mark.parametrize(
    "test",
    (
        "((n < 9 and coalesce(big, 0) > 9) if n < 100 else False)",
        "(n < 9 and coalesce(big, 0) > 9) == True",
        "(n < 9 and n * 2 < 20 and coalesce(big, 0) > 9)",
        "(n < 9 and abs(big) > 9)",
        "ok",
        "not (n > 9 or not ok)",
        "not (n > 9 or big < 10)",
    ),
    ids=("branch", "compared", "own", "both", "column", "column-deep", "plain"),
)
@pytest.mark.parametrize(
    ("reader", "found"),
    (
        ("select c = count(), s = sum(id)", lambda n: [(n, 2 * n)]),
        (
            "group by id\n    select id, s = sum(id)\n    order by id",
            lambda n: [(2, 2 * n)],
        ),
        (
            "select id, r = row_number() window(order by id)\n    order by id, r",
            lambda n: [(2, i + 1) for i in range(n)],
        ),
        (
            "select id\n    qualify row_number() window(order by id) == 1",
            lambda n: [(2,)],
        ),
        ("group by id\n    select id, c = count()", lambda n: [(2, n)]),
        ("select id = id + 1", lambda n: [(3,)] * n),
        ("select id, four = any(o.n == 4 for o in rows)", lambda n: [(2, 1)] * n),
    ),
    ids=(
        "total",
        "ordered-sum",
        "ordered-window",
        "qualify",
        "group",
        "arithmetic",
        "any",
    ),
)
def test_a_where_with_a_guarded_value_reaches_an_ordered_table(
    place: str,
    test: str,
    reader: str,
    found: Callable[[int], list[object]],
    native: _Native,
    tmp_path: Path,
) -> None:
    """SQLite takes no part of a WHERE with a subquery into a relation that it computes by itself."""
    tables, query = _REACHES[place]
    sql = calls.file_sql(
        tmp_path,
        "sqlite",
        f"    {query.format(test)}{reader}\n",
        f"{tables.format(test)}query result:",
    )
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _open_ended(connection)
        # `big` fails for the last row.
        rows = connection.execute(sql).fetchall()
    native.observe("where_into_an_ordered_table", [sql, rows])
    assert rows == found(2 if "union" in place else 1)


def test_a_guard_inside_a_sum_runs_after_the_ordered_input(
    native: _Native, tmp_path: Path
) -> None:
    """The reader's ORDER BY lets SQLite drop the input order for a count, but not a sum."""
    count, total = (
        calls.file_sql(
            tmp_path,
            "sqlite",
            "    from low\n    group by id\n"
            f"    select id, c = {function}(1 if n < 9 and big > 9 else 0)\n"
            "    order by id\n",
            f"{_LOW_FIRST}query result:",
        )
        for function in ("count", "sum")
    )
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _open_ended(connection)
        rows = connection.execute(count).fetchall()
        with pytest.raises(sqlite3.OperationalError, match="integer overflow"):
            connection.execute(total).fetchall()
    native.observe("guard_inside_a_total", [count, total, rows])
    assert rows == [(1, 1), (2, 1), (3, 1)]


@pytest.mark.parametrize("join", ("inner", "left"))
@pytest.mark.parametrize("total", ("sum", "avg"))
def test_a_guarded_column_filters_an_ordered_table_before_a_join_and_total(
    join: str, total: str, native: _Native, tmp_path: Path
) -> None:
    sql = calls.file_sql(
        tmp_path,
        "sqlite",
        f"    from fine\n    let o = rows\n    {join} join o on o.id == fine.id\n"
        f"    where fine.ok\n    select s = {total}(o.id)\n",
        f"{_FINE}query result:",
    )
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _open_ended(connection)
        rows = connection.execute(sql).fetchall()
    native.observe("guarded_column_before_a_join", [sql, rows])
    assert rows == [(2,)]


@pytest.mark.parametrize(
    "ok",
    ("id == 2 and big > 9", "id == 2 and big > 9 or id == 1 and big > 9"),
    ids=("and", "or"),
)
@pytest.mark.parametrize(
    "order", ("", "    order by id\n"), ids=("any-order", "ordered")
)
@pytest.mark.parametrize(
    ("query", "found"),
    (
        ("from fine\n    where ok\n    select id", [(2,)]),
        (
            "from fine\n    where ok\n    select id, twice = id * 2\n    order by id",
            [(2, 4)],
        ),
        (
            "from fine\n    let o = rows\n    inner join o on o.n == fine.n\n"
            "    where fine.ok\n    select id = fine.id, twice = o.id * 2",
            [(2, 4)],
        ),
        (
            "from rows\n    select id, twice = n * 0, some = any(f.ok for f in fine)",
            [(1, 0, 1), (2, 0, 1), (3, 0, 1)],
        ),
        (
            "from fine\n    where tn - start < days(30) and ok\n    select id",
            [(2,)],
        ),
    ),
    ids=("alone", "own-order", "join", "any", "behind"),
)
def test_a_guarded_column_still_finds_rows_by_an_index(
    ok: str,
    order: str,
    query: str,
    found: list[object],
    native: _Native,
    tmp_path: Path,
) -> None:
    """A list serves no index, so a column that a WHERE of its reader reads has none."""
    later = _LATER.replace("    order by id\n", order)
    sql = calls.file_sql(
        tmp_path,
        "sqlite",
        f"    {query}\n",
        f"{later}table fine:\n    from later\n    select id, n, tn, start, ok = {ok}\n\n"
        "query result:",
    )
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _open_ended(connection)
        connection.execute("CREATE INDEX `by_id` ON `rows` (id)")
        rows = connection.execute(sql).fetchall()
        plan = connection.execute(f"EXPLAIN QUERY PLAN {sql}").fetchall()
    native.observe("guarded_column_by_an_index", [sql, rows])
    assert rows == found
    assert any("USING INDEX by_id (id=?)" in row[3] for row in plan), plan


_LISTED = """shape Pair:
    id: Int
    a: Bool | None
    m: Int | None
    k = unique(id)

source pairs: Pair = sqlite.table("pairs")

table priced:
    from pairs
    select id, a, price = 10 / m
    order by id

table flags:
    from priced
    select id, a, high = price > 3

query result:
    from {}
    select ok = {}
"""
_Bool = bool | None


def _either(left: _Bool, right: Callable[[], _Bool]) -> _Bool:
    if left:
        return True
    last = right()
    return True if last else None if None in (left, last) else False


def _both(left: _Bool, right: Callable[[], _Bool]) -> _Bool:
    last = _either(None if left is None else not left, lambda: _not(right()))
    return _not(last)


def _not(value: _Bool) -> _Bool:
    return None if value is None else not value


@pytest.mark.parametrize(
    ("table", "value", "model"),
    (
        ("priced", "a or price > 3", lambda a, high: _either(a, high)),
        ("priced", "a and price > 3", lambda a, high: _both(a, high)),
        ("flags", "a or high", lambda a, high: _either(a, high)),
        ("flags", "a and high", lambda a, high: _both(a, high)),
        (
            "priced",
            "a and (a if price > 3 else False)",
            lambda a, high: _both(a, lambda: a if high() else False),
        ),
        (
            "priced",
            "(((a or price > 3) and price > 3) or price > 3) and price > 3",
            lambda a, high: _both(_either(_both(_either(a, high), high), high), high),
        ),
        (
            "priced",
            "(((a and price > 3) or price > 3) and price > 3) or price > 3",
            lambda a, high: _either(_both(_either(_both(a, high), high), high), high),
        ),
    ),
    ids=("or", "and", "or-column", "and-column", "if", "nested-and", "nested-or"),
)
def test_a_list_keeps_a_check_behind_the_left_side(
    table: str,
    value: str,
    model: Callable[[_Bool, Callable[[], _Bool]], _Bool],
    native: _Native,
    tmp_path: Path,
) -> None:
    """SQLite computes the items of an IN list in their order, up to the first that matches: every
    pair of true, false and NULL, a right side that fails, and a column that holds 2 for true."""
    text = _LISTED.format(table, value)
    emitted = cli.emit_sql(tmp_path, text, "sqlite", "--format", "json")
    assert emitted.code == 0, emitted.json["diagnostics"]
    sql = str(emitted.json["artifacts"][-1]["sql"])
    assert " IN (" in sql and "(SELECT" not in sql, sql
    if not native.qualified:
        return
    found: list[object] = []
    expected: list[object] = []
    for a, m in product((0, 1, 2, None), (1, 5, None, 0)):

        def high(m: int | None = m) -> _Bool:
            return None if m is None else 10 // m > 3

        with closing(sqlite3.connect(":memory:")) as connection:
            connection.execute(
                "CREATE TABLE pairs (id INTEGER, a INTEGER, m INTEGER) STRICT"
            )
            connection.execute("INSERT INTO pairs VALUES (1, ?, ?)", (a, m))
            try:
                found.append(connection.execute(sql).fetchone()[0])
            except sqlite3.OperationalError:
                found.append("fails")
        try:
            expected.append(model(None if a is None else bool(a), high))
        except ZeroDivisionError:
            expected.append("fails")
    native.observe("list_in_order", [sql, found])
    assert found == expected


_TALL = (
    "table t0:\n    from rows\n    select id, m, z = n, price = 10 / m\n\n"
    + "".join(
        f"table t{n}:\n    from t{n - 1}\n    select id, m, price, z = {{}}\n\n"
        for n in range(1, 6)
    )
)
_LONG = f"table t5:\n    from rows\n    select id, z = n, big = {' + '.join(['n'] * 100)}\n\n"


@pytest.mark.parametrize(
    ("tables", "test", "found"),
    (
        (_TALL.replace("{}", "(z if 0 <= z <= price else 0)"), "", 0),
        (_TALL.replace("{}", "(z if m != 0 and 1 <= z <= price else 0)"), "", 0),
        (_LONG, " and 0 <= z <= big", 50),
    ),
    ids=("if", "and", "where"),
)
def test_a_range_that_is_no_value_repeats_nothing(
    tables: str, test: str, found: int, native: _Native, tmp_path: Path
) -> None:
    """In the test of an `if`, in a `where` and beside an `and` there. So a chain of tables stays one
    SELECT, which finds one row by an index and runs no check for the others."""
    sql = calls.file_sql(
        tmp_path,
        "sqlite",
        f"    from t5\n    where id == 1{test}\n    select id, z\n",
        f"{tables}query result:",
    )
    assert "MATERIALIZED" not in sql
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE `rows` (`id` INTEGER, `n` INTEGER, `m` INTEGER) STRICT"
        )
        connection.execute("CREATE INDEX `by_id` ON `rows` (id)")
        connection.executemany(
            "INSERT INTO `rows` VALUES (?, ?, ?)", [(1, 50, 5), (2, 7, 0)]
        )
        rows = connection.execute(sql).fetchall()
        plan = connection.execute(f"EXPLAIN QUERY PLAN {sql}").fetchall()
    native.observe("range_in_an_if", [sql, rows])
    assert rows == [(1, found)]
    assert [row[3] for row in plan] == ["SEARCH rows USING INDEX by_id (id=?)"]


def _sql(mode: str, tmp_path: Path, query: str, entry: str) -> str:
    if mode == "file":
        return calls.file_sql(tmp_path, "sqlite", query, entry)
    document = calls.project(tmp_path / "project", "sqlite", query, entry=entry)
    assert document["status"] == "VERIFIED", document
    return str(document["sql"])


def _guarded_lookups(
    sql: str,
    rows: list[tuple[int, int, int | None]],
    index: str,
    native: _Native,
) -> list[list[tuple[Any, ...]]]:
    """The first row overflows only when its guard admits it."""
    found = []
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE rows(id INTEGER, n INTEGER, m INTEGER) STRICT")
        connection.executemany(
            "INSERT INTO rows VALUES (?, ?, ?)",
            rows,
        )
        for step in ("", index, "ANALYZE"):
            if step:
                connection.execute(step)
            found.append(connection.execute(sql).fetchall())
            connection.execute("UPDATE rows SET n = 1 WHERE id = 1")
            with pytest.raises(sqlite3.OperationalError, match="integer overflow"):
                connection.execute(sql).fetchall()
            connection.execute("UPDATE rows SET n = 0 WHERE id = 1")
    native.observe("nested_any", [sql, found])
    return found


@pytest.mark.parametrize("mode", ("file", "project"))
@pytest.mark.parametrize("same", (False, True))
@pytest.mark.parametrize("negated", (False, True))
@pytest.mark.parametrize(
    ("guard", "inside"),
    (
        ("any(w.id == rows.id and w.n > 0 for w in rows)", False),
        ("not any(w.id == rows.id and w.n == 0 for w in rows)", False),
        ("any(w.id == x.id and w.n > 0 for w in rows)", False),
        ("any(w.id == x.id and w.n > 0 for w in rows)", True),
    ),
)
def test_a_nested_any_guards_a_check_after_an_independent_lookup(
    mode: str,
    same: bool,
    negated: bool,
    guard: str,
    inside: bool,
    native: _Native,
    tmp_path: Path,
) -> None:
    """Finding x by id must not move the check ahead of the test of w."""
    value = "y.m" if inside else "x.m"
    check = f"same_value({value}, rows.m * 2)" if same else f"rows.m * 2 == {value}"
    if inside:
        check = f"any(y.id == x.id and {check} for y in rows)"
    test = f"any({guard} and x.id == rows.id and {check} for x in rows)"
    clause = (
        f"where not {test}\n    select id" if negated else f"select id, ok = {test}"
    )
    sql = _sql(
        mode,
        tmp_path,
        f"    from rows\n    {clause}\n    order by id\n",
        "query result:",
    )
    if not native.qualified:
        return
    flags = [(1, 0), (2, 1), (3, int(same)), (4, 0)]
    expected = [(i,) for i, ok in flags if not ok] if negated else flags
    found = _guarded_lookups(
        sql,
        [(1, 0, 2**62), (2, 1, 0), (3, 1, None), (4, 1, -(2**62))],
        "CREATE UNIQUE INDEX by_id ON rows(id)",
        native,
    )
    assert found == [expected] * 3


@pytest.mark.parametrize("check", ("x.id == c.y", "same_value(x.id, c.y)"))
def test_a_projected_any_guards_a_checked_lookup_in_a_file(
    check: str, native: _Native, tmp_path: Path
) -> None:
    source = (
        "table c:\n    from rows\n"
        "    select id, q = any(w.id == rows.id and w.n == 0 for w in rows), y = m * 3\n\n"
        "query result:"
    )
    query = f"    from c\n    select id, flag = any(not c.q and {check} for x in rows)\n    order by id\n"
    sql = calls.file_sql(tmp_path, "sqlite", query, source)
    if not native.qualified:
        return
    found = _guarded_lookups(
        sql,
        [(1, 0, 2**62), (2, 1, 1), (3, 1, 2)],
        "CREATE INDEX by_id ON rows(id)",
        native,
    )
    assert found == [[(1, 0), (2, 1), (3, 0)]] * 3


_GUARDED = "from rows\n    where {}\n    select id"
_GUARDED_FEW = (
    "table few:\n    from rows\n    where n != 0 and m * 3 > 1\n    select id, n\n\n"
)


@pytest.mark.parametrize(
    ("tables", "query", "written"),
    (
        ("", _GUARDED.format("n != 0 and m * 3 > 1 and n == 2"), "`n` IS 2"),
        ("", _GUARDED.format("n > 0 and m * 3 > 1 and 2 == n"), "`n` IS 2"),
        ("", _GUARDED.format("n != 0 and m * 3 > 1 and n in (2,)"), "`n` IS 2"),
        (
            "",
            _GUARDED.format("(m * 3 > 1 if n != 0 else False) and n == 2"),
            "`n` IS 2",
        ),
        (
            "",
            _GUARDED.format("id > 1 and m * 3 > 1 and n == 2 and id == n"),
            "`n` IS 2",
        ),
        (
            "",
            "from rows\n    let o = rows\n    inner join o on o.id == rows.id and o.n == 2\n"
            "    where o.n != 0 and o.m * 3 > 1\n    select id = o.id",
            "`n` IS 2",
        ),
        (_GUARDED_FEW, "from few\n    where n == 2\n    select id", "`n` IS 2"),
        (
            "table few:\n    from rows\n    select id, n, q = n != 0, y = m * 3\n\n",
            "from few\n    where q and y > 1 and n == 2\n    select id",
            "`n` IS 2",
        ),
        (
            _GUARDED_FEW.replace("n\n\n", "n, c = count() window(partition by n)\n\n"),
            "from few\n    where n == 2\n    select id, c",
            "`n` IS 2",
        ),
        (
            "",
            "from rows\n    where any(o.id == rows.id and o.n != 0 and o.m * 3 > 1 and o.n == 2 for o in rows)\n"
            "    select id",
            "`n` IS 2",
        ),
        # Nothing stands before the check that the constant could change, and none of these fails.
        ("", _GUARDED.format("n == 2 and n != 0 and m * 3 > 1"), "`n` = 2"),
        ("", _GUARDED.format("id != 1 and m * 3 > 1 and n == 2"), "`n` = 2"),
        ("", _GUARDED.format("n != 0 and m > 1 and n == 2"), "`n` = 2"),
    ),
    ids=(
        "guard",
        "turned",
        "list",
        "conditional",
        "equal",
        "on",
        "table",
        "hidden",
        "window",
        "any",
        "first",
        "other",
        "none",
    ),
)
@pytest.mark.parametrize("mode", ("file", "project"))
def test_the_constant_of_a_test_reaches_no_guard_of_a_check(
    tables: str,
    query: str,
    written: str,
    mode: str,
    native: _Native,
    tmp_path: Path,
) -> None:
    """SQLite 3.53.1 writes the 2 of `n = 2` into `n <> 0`, and runs the check for each row. An
    index finds the rows of `n IS 2` too."""
    sql = _sql(mode, tmp_path, f"    {query}\n", f"{tables}query result:")
    columns = re.sub(r"`c\d+`", "`n`", sql)
    assert re.search(re.escape(written).replace("`n`", "`n`\\)?"), columns), sql
    if not native.qualified:
        return
    found = []
    for index in ("id", "n"):
        with closing(sqlite3.connect(":memory:")) as connection:
            connection.execute(
                "CREATE TABLE `rows` (`id` INTEGER, `n` INTEGER, `m` INTEGER) STRICT"
            )
            connection.executemany(
                "INSERT INTO `rows` VALUES (?, ?, ?)",
                [(1, 0, 2**62), (2, 2, 3), (3, 2, 0), (4, 1, 3)],
            )
            connection.execute(f"CREATE INDEX `by` ON `rows` (`{index}`)")
            found.append([row[0] for row in connection.execute(sql)])
            plan = connection.execute(f"EXPLAIN QUERY PLAN {sql}").fetchall()
    native.observe("constant_of_a_test", [sql, found])
    assert found == [[2], [2]]
    joined = "any(" in query or "join" in query
    assert joined or any("(n=?)" in row[3] for row in plan)


@pytest.mark.parametrize(
    ("table", "test"),
    (
        ("select id, n, y = m * 3", "y > 1 and n == nullif(2, 1)"),
        ("select id, n, m", "m * 3 > 1 and n == nullif(2, 1)"),
        ("where m * 3 > 1\n    select id, n", "id > 0 and n == nullif(2, 1)"),
    ),
    ids=("projected", "direct", "inside"),
)
@pytest.mark.parametrize("mode", ("file", "project"))
def test_an_unrelated_check_keeps_the_index_of_a_constant(
    table: str, test: str, mode: str, native: _Native, tmp_path: Path
) -> None:
    """The check reads m, so the equality on n can keep its spelling and its index."""
    entry = f"table few:\n    from rows\n    {table}\n\nquery result:"
    query = f"    from few\n    where {test}\n    select id\n"
    sql = _sql(mode, tmp_path, query, entry)
    if native.qualified:
        with closing(sqlite3.connect(":memory:")) as connection:
            connection.execute(
                "CREATE TABLE `rows` (`id` INTEGER, `n` INTEGER, `m` INTEGER) STRICT"
            )
            connection.executemany(
                "INSERT INTO `rows` VALUES (?, ?, ?)",
                [(1, 0, 3), (2, 2, 3), (3, 2, None), (4, 2, 0)],
            )
            connection.execute("CREATE INDEX by_n ON `rows`(n)")
            rows = connection.execute(sql).fetchall()
            plan = connection.execute(f"EXPLAIN QUERY PLAN {sql}").fetchall()
        native.observe("index_of_an_unrelated_column", [sql, rows, plan])
        assert rows == [(2,)]
        assert any("USING INDEX by_n (n=?)" in row[3] for row in plan)
    column = "`few`.`n`"
    if mode == "project":
        column = "`s0`.`c1`" if "y =" in table else "`s0`.`n`"
    assert f"({column} = (NULLIF(2, 1)))" in sql, sql


@pytest.mark.parametrize("test", ("n == nullif(2, 2)", "n in (None if 1 == 1 else 2,)"))
@pytest.mark.parametrize("mode", ("file", "project"))
def test_a_constant_none_behind_a_check_equals_no_none(
    test: str, mode: str, native: _Native, tmp_path: Path
) -> None:
    """An `IS` would find the row whose `n` is `None`."""
    few = "table few:\n    from rows\n    select id, m, n = None if id == 1 else n\n\n"
    query = f"from few\n    where m * 3 > 1 and (n is None or n != 9) and {test}\n    select id"
    sql = _sql(mode, tmp_path, f"    {query}\n", f"{few}query result:")
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE `rows` (`id` INTEGER, `n` INTEGER, `m` INTEGER) STRICT"
        )
        connection.executemany(
            "INSERT INTO `rows` VALUES (?, ?, ?)", [(1, 2, 3), (2, 2, 3)]
        )
        found = connection.execute(sql).fetchall()
    native.observe("constant_none", [sql, found])
    assert found == []


@pytest.mark.parametrize("mode", ("file", "project"))
def test_a_time_before_its_column_reaches_no_guard_of_a_check(
    mode: str, native: _Native, tmp_path: Path
) -> None:
    """SQLite 3.53.1 writes the constant of `'...' COLLATE BINARY = ts` into the first part."""
    first, second = "2024-01-01 00:00:00", "2024-01-02 00:00:00"
    test = f'ts != "{first}" and m * 3 > 1 and "{second}" == ts'
    sql = _sql(mode, tmp_path, f"    {_GUARDED.format(test)}\n", "query result:")
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE `rows` (`id` INTEGER, `ts` TEXT, `m` INTEGER) STRICT"
        )
        connection.executemany(
            "INSERT INTO `rows` VALUES (?, ?, ?)",
            [(1, f"{first}.000000", 2**62), (2, f"{second}.000000", 3)],
        )
        found = connection.execute(sql).fetchall()
    native.observe("time_before_its_column", [sql, found])
    assert found == [(2,)]


_KEYED = "    from rows\n    let o = {}\n    {} join o on {}\n    select id = rows.id, other = o.id\n"
_NEXT = """table one:
    from rows
    select id, n, m

table two:
    from rows
    select id = id + 1, n, m

table every:
    union all one, two

"""


@pytest.mark.parametrize(
    ("tables", "table", "kind", "on", "plan"),
    (
        (
            _NEXT.replace("id + 1", "id"),
            "every",
            "inner",
            "(o.n == rows.n * 2 or o.id == rows.id)",
            "MULTI-INDEX OR",
        ),
        (
            _SORTED,
            "ordered",
            "left",
            "o.n > 0 and (o.n == rows.n * 2 or o.id == rows.id)",
            "MULTI-INDEX OR",
        ),
        (
            "table later:\n    from rows\n    select id, n, z = m + 1\n\n",
            "later",
            "left",
            "o.z > 0 and (o.n == rows.n * 2 or o.id == rows.id)",
            "MULTI-INDEX OR",
        ),
        (_NEXT, "every", "left", "o.m >= 0 and o.id == rows.id", "SEARCH o "),
        (
            _SORTED,
            "ordered",
            "inner",
            "o.n > 0 and same_value(o.id, rows.n * 2)",
            "SEARCH rows USING INDEX by_0 (id=?)",
        ),
        (
            _SORTED,
            "ordered",
            "inner",
            "o.n > 0 and o.id in (rows.n * 2, rows.m)",
            "SEARCH rows USING INDEX by_0 (id=?)",
        ),
    ),
    ids=("every", "ordered", "computed", "column", "same", "in"),
)
def test_a_check_in_a_key_leaves_a_join_its_index(
    tables: str,
    table: str,
    kind: str,
    on: str,
    plan: str,
    native: _Native,
    tmp_path: Path,
) -> None:
    sql = calls.file_sql(
        tmp_path, "sqlite", _KEYED.format(table, kind, on), f"{tables}query result:"
    )
    # Without a test before it the check stands where it is.
    assert ("(SELECT CASE" in sql) == (on.count(" and ") > 0 and "rows.n * 2" in on)
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _numbered(connection, ("id", "n"))
        found = connection.execute(f"EXPLAIN QUERY PLAN {sql}").fetchall()
    native.observe("key_by_index", [sql, repr(found)])
    assert any(plan in row[3] for row in found)


def _numbered(connection: sqlite3.Connection, indexes: Sequence[str]) -> None:
    connection.execute(
        "CREATE TABLE `rows` (`id` INTEGER, `n` INTEGER, `m` INTEGER, `ts` TEXT, `tn` TEXT) STRICT"
    )
    connection.executemany(
        "INSERT INTO `rows` VALUES (?, ?, ?, ?, ?)",
        [
            (n, n % 7, n % 5, _hour(n * 5 % 11), _hour(n * 3 % 13 + 1))
            for n in range(40)
        ],
    )
    for number, columns in enumerate(indexes):
        connection.execute(f"CREATE INDEX `by_{number}` ON `rows` ({columns})")


def _hour(hour: int) -> str:
    return f"2024-01-01 {hour:02}:00:00.000000"


@pytest.mark.parametrize(
    ("name", "table", "first", "broken"),
    (("spans", _SPANS, _SHORT, [2]), ("both", _EVERY, "n < 9", [2, 2])),
    ids=("spans", "both"),
)
def test_a_data_rule_checks_no_row_that_its_filter_leaves_out(
    name: str,
    table: str,
    first: str,
    broken: list[int],
    native: _Native,
    tmp_path: Path,
) -> None:
    rule = f"check sane:\n    from {name}\n    where {first}\n    ensure n * 3 < 11\n\n"
    text = calls.file_text(
        "sqlite", "    from rows\n    select id\n", f"{table}{rule}query q:"
    )
    emitted = cli.emit_sql(
        tmp_path, text, "sqlite", "--kind", "check", "--format", "json"
    ).json
    assert emitted["diagnostics"] == []
    (sane,) = (rule for rule in emitted["checks"] if rule["name"] == "sane")
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        _open_ended(connection)
        found = [
            connection.execute(sane[name]).fetchall() for name in ("sql", "rows_sql")
        ]
    native.observe("rule_in_order", [repr(sane), repr(found)])
    assert found[0] == [(len(broken),)]
    assert [row[0] for row in found[1]] == broken


def test_a_data_rule_over_a_duration_finds_the_rows_that_break_it(
    native: _Native, tmp_path: Path
) -> None:
    """The violating rows of a test, of a filter and of a total, as Python finds them."""

    rules = (
        "check late:\n    from rows\n    ensure tn - ts <= days(30)\n\n"
        "check moved:\n    from rows\n    where d + days(28) < dn\n    ensure n < 0\n\n"
        "check total:\n    from rows\n    group by n\n"
        "    ensure max(tn) - min(ts) > hours(1)\n"
    )
    emitted = cli.emit_sql(
        tmp_path,
        calls.file_text("sqlite", "    from rows\n    select id\n", rules + "query q:"),
        "sqlite",
        "--kind",
        "check",
        "--format",
        "json",
    ).json
    assert emitted["diagnostics"] == []
    names = ("late", "moved", "total")
    statements = {r["name"]: r for r in emitted["checks"] if r["name"] in names}
    if not native.qualified:
        return
    rows = calls.ROWS[5:16]
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE `rows` (`id`, `ts`, `d`, `n`, `tn`, `dn`, `m`)"
        )
        connection.executemany(
            "INSERT INTO `rows` VALUES (?, ?, ?, ?, ?, ?, ?)",
            [tuple(map(calls.stored, row)) for row in rows],
        )
        found = {
            name: (
                connection.execute(statements[name]["sql"]).fetchone()[0],
                len(connection.execute(statements[name]["rows_sql"]).fetchall()),
            )
            for name in names
        }
    native.observe("duration_rules", [repr(statements), repr(found)])
    named: list[dict[str, Any]] = [
        dict(zip((n for n, _, _ in calls.FIELDS), row, strict=True)) for row in rows
    ]
    day, hour = timedelta(days=1), timedelta(hours=1)
    late = sum(r["tn"] - r["ts"] > 30 * day for r in named)
    moved = sum(r["d"] + 28 * day < r["dn"] and r["n"] >= 0 for r in named)
    groups = [[r for r in named if r["n"] == n] for n in {r["n"] for r in named}]
    total = sum(
        max(r["tn"] for r in group) - min(r["ts"] for r in group) <= hour
        for group in groups
    )
    assert min(late, moved, total) > 0
    assert found == {"late": (late,) * 2, "moved": (moved,) * 2, "total": (total,) * 2}


@pytest.mark.parametrize(
    "form",
    (
        "m + month(ts + hours(n))",
        "tn > ts + hours(n)",
        "ts + hours(n) > tn",
        "tn == ts + hours(n) or m > 0",
        "m + k",
        "m < k",
    ),
)
def test_a_check_over_a_moved_time_runs_beside_a_none(
    form: str, native: _Native, tmp_path: Path
) -> None:
    # The operands of the move stand in a SELECT of their own, since a table computes `ts`. SQLite
    # skips an operand that is one where the other operand is NULL.
    sql = calls.project(
        tmp_path / "project",
        "sqlite",
        f"    from latest\n    select id, v = {form}\n",
        entry="table later:\n    from rows\n    select id, n, m, tn, ts = ts + hours(1)\n\n"
        "table latest:\n    from later\n"
        "    select id, n, m, tn, ts, k = month(ts + hours(n))\n\nquery result:",
    )["sql"]
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE `rows` (`id`, `ts`, `tn`, `n`, `m`)")
        row = (1, "2024-01-01 00:00:00.000000", None, 1 << 62, None)
        connection.execute("INSERT INTO `rows` VALUES (?, ?, ?, ?, ?)", row)
        with pytest.raises(sqlite3.OperationalError) as failed:
            connection.execute(sql).fetchall()
    native.observe("moved_beside_none", [sql, str(failed.value)])
    assert str(failed.value).startswith("bad JSON path: 'Pietto Duration overflow:")


_ORDERED = {
    "where": "from later\n    where ts < {end} and n * 3 < 100\n    select id",
    "bool": "from later\n    where ts < {end} and (n * 3 < 3 or n * 5 > 2)\n    select id",
    "range": "from later\n    where ts < {end} and 0 < n * 3 <= 100\n    select id",
    "column": "from later\n    where ts < {end} and y < 100\n    select id",
    "difference": "from later\n    where tn - ts < days(30) and tn + days(1) < {end}\n"
    "    select id",
    "instant": 'from later\n    where instant(ts, "UTC") + hours(1) < instant({end}, "UTC")'
    " and n * 3 < 100\n    select id",
    "quotient": "from rows\n    where n / 3.0 < 100.0 and n * 3 < 100\n    select id",
    "table": "from short\n    where add_months(tn, 1) < {end}\n    select id",
    "left": "from rows\n    left join later on later.id == rows.id and later.ts < {end}"
    " and rows.n * 3 < 100\n    select id = rows.id, other = later.id",
    "key": "from later\n    inner join rows on later.ts < {end} and rows.id == later.n + 1\n"
    "    select id = later.id",
    "join": "from later\n    inner join rows on rows.id == later.id and later.n * 3 < 100\n"
    "    where later.ts < {end}\n    select id = later.id",
    "any": "from later\n    where ts < {end}"
    " and any(z.id == later.id and later.n * 3 < 100 for z in rows)\n    select id",
    "group": "from later\n    where ts < {end}\n    group by y\n    select y, c = count()\n"
    "    having y < 100",
    "distinct": "from later\n    where ts < {end}\n    select n = count_distinct(id, y)",
    "float": "from later\n    where ts < {end} and Float(n * 1.5) < 100.0\n    select id",
    "floats": "from rows\n    where Float(id * 1.5) > Float(n) and n * 3 < 100\n    select id",
    "read": "from rows\n    where id in early and n * 3 < 100\n    select id",
    "scalar": "from rows\n    where ts < scalar latest.last and n * 3 < 100\n    select id",
    "distinct table": "from short\n    select n = count_distinct(id, due)",
    "distinct rest": "from dated\n    where id < 3\n    select n = count_distinct(id, due)",
    "or": "from later\n    where tn - ts > days(9000) or y < 100\n    select id",
    "or before check": "from rows\n    where ((id == 1 and tn > ts) or (n == 2 and tn > ts))"
    " and n * 3 < 100\n    select id",
    "ors": "from later\n    where tn - ts > days(9000) or n < 0 or y < 100 or y < 200\n"
    "    select id",
    "quotient or": "from later\n    where n / 3.0 > 200.0 or y < 100\n    select id",
}


@pytest.mark.parametrize("form", _ORDERED)
def test_a_check_keeps_its_place_behind_a_computed_time(
    form: str, native: _Native, tmp_path: Path
) -> None:
    """The last row passes no test before the check, or passes the `or` by the left one. SQLite runs
    a test that holds a subquery of the row, as a move of a computed time does, after all others."""

    chain = "".join(
        f"table {name}:\n    from {below}\n"
        f"    select id, n, tn, y = {y}, ts = ts + hours(1)\n\n"
        for name, below, y in (("late", "rows", "n * 3"), ("later", "late", "y"))
    )
    end = '"2025-01-01 00:00:00"'
    sql = calls.project(
        tmp_path / "project",
        "sqlite",
        f"    {_ORDERED[form].format(end=end)}\n",
        entry=f"{chain}table short:\n    from later\n    where ts < {end}\n"
        "    select id, tn, due = add_months(tn, 1)\n\n"
        "table dated:\n    from rows\n    where id > 0\n"
        "    select id, due = add_months(tn, 1)\n\n"
        f"table early:\n    from later\n    where ts < {end}\n    select id\n\n"
        f"table latest:\n    from later\n    where ts < {end}\n    select last = max(ts)\n\n"
        "query result:",
    )["sql"]
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE `rows` (`id` INTEGER, `ts` TEXT, `tn` TEXT, `n` INTEGER) STRICT"
        )
        times = (
            ("2024-01-01 10:00:00.000000", "2024-01-01 12:00:00.000000", 1),
            ("2024-01-02 10:00:00.000000", "2024-01-03 00:00:00.000000", 2),
            ("9000-01-05 10:00:00.000000", "9999-12-31 00:00:00.000000", (1 << 63) - 1),
        )
        connection.executemany(
            "INSERT INTO `rows` VALUES (?, ?, ?, ?)",
            [(i, *row) for i, row in enumerate(times, 1)],
        )
        found = sorted(connection.execute(sql).fetchall())
        plan = [row[3] for row in connection.execute(f"EXPLAIN QUERY PLAN {sql}")]
    native.observe("ordered_checks", [sql, repr(found), plan])
    others: dict[str, list[tuple[int | None, ...]]] = {
        "left": [(1, 1), (2, 2), (3, None)],
        "group": [(3, 1), (6, 1)],
        "distinct": [(2,)],
        "distinct table": [(2,)],
        "distinct rest": [(2,)],
        "or": [(1,), (2,), (3,)],
        "ors": [(1,), (2,), (3,)],
        "quotient or": [(1,), (2,), (3,)],
    }
    assert found == others.get(form, [(1,), (2,)])
    # The JOIN still finds its rows by the key that holds the check.
    assert form != "key" or any("SEARCH" in step for step in plan)


@pytest.mark.parametrize("operator", ["or", "and"])
def test_a_chain_of_checks_repeats_each_operand_once(
    operator: str, tmp_path: Path
) -> None:
    """The guard of each check computed the quotient again, five times here."""

    tests = f" {operator} ".join(f"y < {n}" for n in range(4))
    sql = calls.project(
        tmp_path / "project",
        "sqlite",
        f"    from later\n    select id, v = n / 3.0 > 4242.5 {operator} {tests}\n",
        entry="table later:\n    from rows\n    select id, n, y = n * 3\n\nquery result:",
    )["sql"]
    assert sql.count("42425") == 2


_SPREAD = {
    "or": "from late\n    where {found} and (tn > ts + hours(1) or m == 2)\n    select id",
    "column": "from later\n    where {found} and (tn > ts or m == 2)\n    select id",
    "bool": "from flagged\n    where {found} and flag\n    select id",
    "any": "from flagged\n    where {found} and (known or m == 2)\n    select id",
    "quotient": "from flagged\n    where {found} and (third > 1.0 or m == 2)\n    select id",
    "distinct": "from single\n    where {found} and (tn > ts or m == 2)\n    select id",
    "union": "from both\n    where (tn > ts or m == 2) and {found}\n    select id",
    "picked": "from flagged\n    where picked and flag\n    select id",
    "group": "from later\n    where tn > ts or m == 2\n    group by id, n\n"
    "    select id, c = count()\n    having {found}",
    "having": "from later\n    where tn > ts or m == 2\n    group by id, n\n"
    "    select id, n, c = count()\n    having {found}",
    "alone": "from later\n    where (id == 9 and tn > ts) or (n == 5 and tn > ts) or id == 12\n"
    "    select id",
    "alone flag": "from flagged\n    where own\n    select id",
    "window": "from numbered\n    where (m == 1 or n == 5) and flag\n    select id, place",
    "qualify": "from flagged\n    select id, place = row_number()"
    " window(partition by m, n, flag order by id)\n    qualify (m == 1 or n == 5) and flag",
    "exists": "from rows\n    where any(z.ts < rows.tn and (z.id == 9 or z.n == 5)"
    " for z in later)\n    select id",
    "exists and": "from rows\n    select id, v = any(z.n != rows.m and (z.tn > z.ts or z.m == 2)"
    " and (z.id == 9 or z.n == 5) for z in later) and n * 3 < 100",
    "join": "from later\n    inner join few on few.tn > later.ts\n"
    "    where later.id == 9 or later.n == 5\n    select id = later.id",
    "expression": "from later\n    inner join few on hour(few.tn) == hour(later.ts) + 3\n"
    "    where later.id == 9 or later.n == 5\n    select id = later.id",
}


_SPREAD_TABLES = """table late:
    from rows
    select id, n, m, tn, ts = ts + hours(1)

table later:
    from late
    select id, n, m, tn, ts = ts + hours(1)

table flagged:
    from later
    select:
        id
        n
        m
        flag = tn > ts or m == 2
        third = n / 3.0
        known = any(z.id == later.m and z.n > 2 for z in rows)
        picked = id == 9 or n == 5
        own = (id == 9 and tn > ts) or (n == 5 and tn > ts)

table numbered:
    from flagged
    select id, n, m, flag, place = row_number() window(partition by m, n, flag order by id)

table single:
    from later
    select distinct id, n, m, tn, ts

table early:
    from rows
    select id, n, m, tn, ts

table both:
    union all later, early

table few:
    from rows
    where id == 5
    select tn

"""


def _spread_guards(connection: sqlite3.Connection, sql: str, form: str) -> None:
    """A row may match both keys, yet contributes once per matching SELECT."""

    def fails(message: str) -> None:
        with pytest.raises(sqlite3.OperationalError, match=message):
            connection.execute(sql).fetchall()

    ts, tn = "2024-01-01 00:00:00.000000", "2024-01-01 03:00:00.000000"
    late = "9999-12-31 22:30:00.000000"  # Only the second hour leaves the range.
    expected = {
        "alone": [(9,), (12,)],  # id == 12 admits the row even with NULL tn.
        "alone flag": [(9,)],
        "in": [],  # NULL m cannot match the set.
        "scalar": [(9,)],
        "output": [(9, 0)],
        "limited": [(9,)],
        "union": [(9,), (9,)],
    }
    for indexed in (False, True):
        if indexed:
            connection.execute("CREATE INDEX by_id ON rows(id, m, ts, tn, n)")
            connection.execute("CREATE INDEX by_n ON rows(n, tn)")
        connection.execute("DELETE FROM rows")
        connection.executemany(
            "INSERT INTO rows VALUES (?, ?, ?, ?, ?)",
            [
                (9, ts, tn, 5, None),
                (12, ts, None, 1, 1),
                (2, ts, None, 5, 1),
                (1, late, tn, 1, 1),
            ],
        )
        assert sorted(connection.execute(sql).fetchall()) == expected[form]
        # Moving a late time fails when a key admits the row.
        connection.execute("UPDATE rows SET ts = ?, n = 1, m = 3 WHERE id = 9", (late,))
        fails("Timestamp out of range")
        if form == "alone":
            # The final id == 12 branch cannot skip a check in the n == 5 branch.
            connection.execute("DELETE FROM rows")
            connection.execute("INSERT INTO rows VALUES (12, ?, NULL, 5, 5)", (late,))
            fails("Timestamp out of range")
        elif form in ("in", "scalar"):
            # A scan computes the sibling subquery even when neither key matches.
            connection.execute("DELETE FROM rows")
            connection.execute(
                "INSERT INTO rows VALUES (1, ?, ?, 1, ?)", (ts, tn, 1 << 62)
            )
            if indexed:
                assert connection.execute(sql).fetchall() == []
            else:
                fails("integer overflow")
            connection.execute("UPDATE rows SET id = 9")
            fails("integer overflow")
            # A scan tests the empty IN set or NULL scalar before the time check.
            connection.execute("UPDATE rows SET ts = ?, m = 1", (late,))
            if indexed:
                fails("Timestamp out of range")
            else:
                assert connection.execute(sql).fetchall() == []


def _spread_alike(sql: str, native: _Native, guarded: str | None = None) -> None:
    """The rows of `sql` without an index are those with each of some sets."""
    found: list[list[tuple[int, ...]]] = []
    plans = []
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE `rows`"
            " (`id` INTEGER, `ts` TEXT, `tn` TEXT, `n` INTEGER, `m` INTEGER) STRICT"
        )
        connection.executemany(
            "INSERT INTO `rows` VALUES (?, ?, ?, ?, ?)",
            [
                (i, f"2024-01-01 0{i % 5}:00:00.000000", *rest)
                for i in range(1, 61)
                for rest in [
                    (f"2024-01-01 0{i * 7 % 9}:30:00.000000", i % 7, i * 5 % 4)
                ]
            ],
        )
        for indexes in (
            (),
            ("id, m, ts, tn, n", "n, tn"),
            ("id, ts", "n, id, m, tn, ts"),
            ("id, n, m", "n, id"),
            ("m, id", "id, tn, ts, m", "n, ts, m, id, tn"),
            ("m, id, ts, tn, n", "n, tn"),
            ("id, ts", "n, tn, ts, id, m", "CAST(SUBSTR(tn, 12, 2) AS INTEGER)"),
            ("m, ts", "n, tn"),
        ):
            for at, columns in enumerate(indexes):
                connection.execute(f"CREATE INDEX i{at} ON `rows` ({columns})")
            found.append(sorted(connection.execute(sql).fetchall()))
            plans.append(
                [row[3] for row in connection.execute(f"EXPLAIN QUERY PLAN {sql}")]
            )
            for at in range(len(indexes)):
                connection.execute(f"DROP INDEX i{at}")
        native.observe("spread_tests", [sql, repr(found), plans])
        assert found[0]
        assert found == [found[0]] * len(found)
        assert any("MULTI-INDEX OR" in step for plan in plans for step in plan)
        if guarded is not None:
            shifted = [(5,), (19,), (33,), (47,)]
            early = [(5,), (12,), (19,), (26,), (33,), (40,), (47,)]
            expected = {
                "alone": [(5,), (12,), (19,), (33,), (47,)],
                "alone flag": shifted,
                "in": shifted,
                "scalar": shifted,
                "output": [(5, 0), (19, 1), (33, 0), (47, 1)],
                "limited": shifted,
                "union": sorted(shifted + early),
            }
            assert found[0] == expected[guarded]
            if guarded == "union":
                assert any(
                    "UNION ALL" in plan
                    and "MULTI-INDEX OR" in plan[: plan.index("UNION ALL")]
                    and "MULTI-INDEX OR" in plan[plan.index("UNION ALL") + 1 :]
                    for plan in plans
                )
            _spread_guards(connection, sql, guarded)


@pytest.mark.parametrize("form", _SPREAD)
def test_a_computed_time_beside_an_or_found_by_two_indexes(
    form: str, native: _Native, tmp_path: Path
) -> None:
    """SQLite writes a test into both branches of an `or` that it finds by two indexes, and a
    subquery in it once: it read the row there in the index of the first branch, and lost rows.
    An `or` that is alone still finds its rows so."""

    query = _SPREAD[form].format(found="(id == 9 or n == 5)")
    sql = calls.project(
        tmp_path / "project",
        "sqlite",
        f"    {query}\n",
        entry=f"{_SPREAD_TABLES}query result:",
    )["sql"]
    if not native.qualified:
        return
    _spread_alike(sql, native, form if form in ("alone", "alone flag") else None)


_TWO = "((id == 9 and tn > ts) or (n == 5 and tn > ts))"
_OTHER = "m * 2 > 5 or n * 2 == 10"
_APART = {
    "in": f"from later\n    where {_TWO} and m in found\n    select id",
    "scalar": f"from later\n    where {_TWO} and tn <= scalar top.h\n    select id",
    "output": f"from later\n    where {_TWO}\n    select id, k = any(z.id == later.m"
    f" and ({_OTHER.replace('m *', 'z.m *').replace('n *', 'z.n *')}) for z in rows)",
    "limited": "from picked\n    where m * 2 > 5 or n * 2 == 10\n    select id",
    "union": "from pair\n    select id",
}


@pytest.mark.parametrize("form", _APART)
def test_an_or_that_sqlite_joins_with_no_other_finds_its_rows_by_two_indexes(
    form: str, native: _Native, tmp_path: Path
) -> None:
    kept = f"    where {_TWO}\n    select id, n, m, tn, ts\n"
    sql = calls.project(
        tmp_path / "project",
        "sqlite",
        f"    {_APART[form]}\n",
        entry=f"{_SPREAD_TABLES}table found:\n    from rows\n    where {_OTHER}\n    select m\n\n"
        f"table top:\n    from rows\n    where {_OTHER}\n    select h = max(tn)\n\n"
        f"table picked:\n    from later\n{kept}    order by id\n    limit 1000\n\n"
        f"table one:\n    from later\n{kept}\ntable two:\n    from early\n{kept}\n"
        "table pair:\n    union all one, two\n\nquery result:",
    )["sql"]
    if native.qualified:
        _spread_alike(sql, native, form)


@pytest.mark.parametrize("projected", [False, True], ids=("where", "flag"))
def test_an_or_skips_the_second_time_check_only_when_the_first_arm_matches(
    projected: bool, native: _Native, tmp_path: Path
) -> None:
    """Both indexes find the row. Only the second arm adds a full day."""
    tables = """table late:
    from rows
    select id, n, tn, ts = ts + hours(1), tb = ts + hours(23)

table later:
    from late
    select id, n, tn, ts = ts + hours(1), tb = tb + hours(1)

"""
    test = "(id == 9 and tn > ts) or (n == 5 and tn > tb)"
    if projected:
        tables += f"table flagged:\n    from later\n    select id, own = {test}\n\n"
        query = "    from flagged\n    where own\n    select id\n"
    else:
        query = f"    from later\n    where {test}\n    select id\n"
    sql = calls.project(
        tmp_path / "project", "sqlite", query, entry=f"{tables}query result:"
    )["sql"]
    if not native.qualified:
        return
    found = []
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE rows (id INTEGER, n INTEGER, ts TEXT, tn TEXT) STRICT"
        )
        connection.execute(
            "INSERT INTO rows VALUES (9, 5, '9999-12-31 10:00:00.000000', NULL)"
        )
        for indexed in (False, True):
            if indexed:
                connection.execute("CREATE INDEX by_id ON rows(id)")
                connection.execute("CREATE INDEX by_n ON rows(n)")
            connection.execute("UPDATE rows SET tn = '9999-12-31 20:00:00.000000'")
            found.append(connection.execute(sql).fetchall())
            connection.execute("UPDATE rows SET tn = NULL")
            with pytest.raises(
                sqlite3.OperationalError, match="Timestamp out of range"
            ):
                connection.execute(sql).fetchall()
        plan = [row[3] for row in connection.execute(f"EXPLAIN QUERY PLAN {sql}")]
    native.observe("checked_or", [sql, found, plan])
    assert found == [[(9,)]] * 2
    assert any("MULTI-INDEX OR" in step for step in plan)


@pytest.mark.parametrize(
    ("test", "indexed"),
    (
        ("id in keep or y > 5", False),
        ("any(z.id == late.id and z.m == 2 for z in rows) or y > 5", False),
        ("id <= scalar top.c or y > 5", False),
        ("tn > ts and (id == 1 or y > 5)", False),
        ("id in keep or (n == 4 and y > 5)", True),
        ("id == 1 or (n == 4 and y > 5)", True),
        ("id == 9 or id in keep or (n == 4 and y > 5) or id == 12", True),
    ),
)
def test_a_check_of_a_column_keeps_out_of_a_row_that_an_or_takes_before(
    test: str, indexed: bool, native: _Native, tmp_path: Path
) -> None:
    """SQLite runs the right side first where only the left one holds a subquery, both sides in a
    SELECT without a table, and each branch by itself where indexes find the rows of all."""
    columns = "id, n, m, tn, ts = ts + hours(1)"
    sql = calls.project(
        tmp_path / "project",
        "sqlite",
        f"    from late\n    where {test}\n    select id\n",
        entry="table keep:\n    from rows\n    where id < 2\n    select id\n\n"
        "table top:\n    from rows\n    where id < 2\n    select c = max(id)\n\n"
        f"table moved:\n    from rows\n    select {columns}\n\ntable late:\n    from moved\n"
        f"    select {columns}, y = m * 4611686018427387904\n\nquery result:",
    )["sql"]
    if not native.qualified:
        return
    found = []
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE `rows`"
            " (`id` INTEGER, `ts` TEXT, `tn` TEXT, `n` INTEGER, `m` INTEGER) STRICT"
        )
        times = "2024-01-01 00:00:00.000000", "2024-01-02 00:00:00.000000"
        connection.executemany(
            "INSERT INTO `rows` VALUES (?, ?, ?, ?, ?)",
            [(1, *times, 4, 2), (2, *times, 4, 1), (3, *times, 5, 0)],
        )
        found.append(sorted(connection.execute(sql).fetchall()))
        connection.execute("CREATE INDEX by_id ON `rows` (`id`)")
        connection.execute("CREATE INDEX by_n ON `rows` (`n`)")
        found.append(sorted(connection.execute(sql).fetchall()))
        plan = connection.execute(f"EXPLAIN QUERY PLAN {sql}").fetchall()
    native.observe("taken_before_a_check", [sql, found])
    assert found == [[(1,), (2,)]] * 2
    assert any("MULTI-INDEX OR" in row[3] for row in plan) == indexed


# A single file has no `select distinct`.
_FILE_SPREAD = {
    **{form: query for form, query in _SPREAD.items() if form != "distinct"},
    "set": "from all_of\n    where {found} and flag\n    select id",
    "group": "from grouped\n    where picked\n    select id, c",
}


@pytest.mark.parametrize("form", _FILE_SPREAD)
def test_a_computed_time_of_a_file_beside_an_or_found_by_two_indexes(
    form: str, native: _Native, tmp_path: Path
) -> None:
    flags = "table {}:\n    from {}\n    select id, n, flag = tn > ts or m == 2\n\n"
    tables = _SPREAD_TABLES.replace("distinct ", "").replace(
        "n / 3.0", "Float(n) / 3.0"
    )
    tables += flags.format("one", "later") + flags.format("two", "early")
    sql = calls.file_sql(
        tmp_path,
        "sqlite",
        f"    {_FILE_SPREAD[form].format(found='(id == 9 or n == 5)')}\n",
        f"{tables}table all_of:\n    union distinct one, two\n\n"
        "table grouped:\n    from flagged\n    where flag\n    group by id, picked\n"
        "    select id, picked, c = count()\n\nquery result:",
    )
    if native.qualified:
        _spread_alike(sql, native)


# Backward asof JOINs (EN-11): the tables hold tied joined rows, which a true `unique(...)`
# would not, NULL keys and times on both sides, an exact match, equal earlier rows and a match
# whose value is NULL. On `nocase` every Text and time column is COLLATE NOCASE.
_ASOF_HEADER = """shape Earlier:
    id: Int
    k: Text | None
    ts: Timestamp | None

shape Joined:
    k: Text | None
    ts: Timestamp | None
    v: Int | None
    latest = unique(k, ts)
    moment = unique(ts)

source e: Earlier = sqlite.table("e")
source j: Joined = sqlite.table("j")

"""
_ASOF_ROWS = {
    "e": (
        (1, "a", "2024-02-29 12:00:00.000000"),
        (2, "a", "2024-02-29 12:00:00.000000"),
        (3, "a", "2024-02-29 11:59:59.999999"),
        (4, "A", "2024-02-29 23:00:00.000000"),
        (5, "a", "2024-02-28 00:00:00.000000"),
        (6, None, "2024-02-29 23:00:00.000000"),
        (7, "a", None),
        (8, "b", "2024-03-01 00:00:00.000000"),
    ),
    "j": (
        ("a", "2024-02-29 00:00:00.000000", 10),
        ("a", "2024-02-29 12:00:00.000000", 20),
        ("a", "2024-02-29 12:00:00.000000", 21),
        ("a", "2024-02-29 12:00:00.000001", 30),
        ("A", "2024-02-29 13:00:00.000000", 40),
        ("b", "2024-02-29 13:00:00.000000", None),
        (None, "2024-02-29 13:00:00.000000", 60),
        ("a", None, 70),
    ),
}
_ASOF_KEYED = ((1, 20), (1, 21), (2, 20), (2, 21), (3, 10), (4, 40), (8, None))


def _asof_cell(name: str, on: str, kind: str, *rows: tuple[int, int | None]) -> _Cell:
    program = (
        f"{_ASOF_HEADER}query q:\n    from e\n    let x = j\n"
        f"    asof {kind} join x on {on}\n    select:\n        e.id\n        x.v\n"
    )
    return _Cell(
        f"project-asof-{name}", program, ("id", "v"), rows, False, "asof", arguments=()
    )


_ASOF_BASE = (
    _asof_cell(
        "left",
        "e.k == x.k and e.ts >= x.ts",
        "left",
        *_ASOF_KEYED,
        *((i, None) for i in (5, 6, 7)),
    ),
    _asof_cell("inner", "x.k == e.k and x.ts <= e.ts", "inner", *_ASOF_KEYED),
    _asof_cell(
        "without-keys",
        "e.ts >= x.ts",
        "inner",
        *((i, v) for i in (1, 2) for v in (20, 21)),
        (3, 10),
        *((i, v) for i in (4, 6, 8) for v in (40, None, 60)),
    ),
)
_ASOF_CELLS = (
    *_ASOF_BASE,
    *(
        replace(cell, name=f"{cell.name}-nocase", fixture="asof-nocase")
        for cell in _ASOF_BASE
    ),
)


@pytest.mark.parametrize("cell", _ASOF_CELLS, ids=lambda cell: cell.name)
def test_each_asof_cell_matches_its_prewritten_oracle(
    cell: _Cell, native: _Native, tmp_path: Path
) -> None:
    earlier = (("id", "Int", False), ("k", "Text", True), ("ts", "Timestamp", True))
    joined = (("k", "Text", True), ("ts", "Timestamp", True), ("v", "Int", True))
    document = project_files.contract(
        project_files.source_entry("e", earlier),
        project_files.source_entry("j", joined),
    )
    root = project_files.write(tmp_path / "project", cell.program, document, "")
    _judge_asof(cell, _verified(cell.name, root)["sql"], native)


@pytest.mark.parametrize("cell", _ASOF_BASE, ids=lambda cell: cell.name)
def test_each_asof_cell_holds_in_a_single_file(cell: _Cell, native: _Native) -> None:
    _judge_asof(cell, _emit(cell.program), native)


# Cells of a project whose program a single file takes too, in the SQL of its own writer.
_FILE_WINDOWS = tuple(
    replace(cell, name=f"file-{cell.name}", arguments=None)
    for cell in (*_WINDOW_BASE, _VALUE_WINDOWS)
)


@pytest.mark.parametrize("cell", _FILE_WINDOWS, ids=lambda cell: cell.name)
def test_each_window_cell_holds_in_a_single_file(cell: _Cell, native: _Native) -> None:
    sql = _emit(cell.program)
    if not native.qualified:
        return
    record = _run(cell.fixture, sql)
    native.observe("file_window", [cell.program, cell.fixture, sql, repr(record.rows)])
    _judge(cell, sql, record)


@pytest.mark.parametrize("cell", _EXISTS_BASE, ids=lambda cell: cell.name)
def test_each_exists_cell_holds_in_a_single_file(cell: _Cell, native: _Native) -> None:
    sql = _emit_all(cell.program)[-1][1]
    assert ("EXISTS (SELECT 1 FROM" in sql) is ("any(" in cell.program), sql
    if not native.qualified:
        return
    record = _join_run(cell.fixture, sql)
    native.observe("file_exists", [cell.program, cell.fixture, sql, repr(record.rows)])
    _judge(cell, sql, record)


def _file_cell(name: str, body: str, columns: tuple[str, ...], *rows: Any) -> _Cell:
    """Relations of one file over `t` and `u`, the last of them `q`."""
    ordered = "\n    order by" in body.rsplit("query q", 1)[1]
    return _Cell(f"file-{name}", _JOIN_HEADER + body, columns, rows, ordered, "join")


_PER_N = """table per:
    from t
    group by n
    select:
        n
        rows = count()
        top = max(id)

"""
_FILE_RELATIONS = (
    _file_cell(
        "query-over-a-grouping",
        _PER_N
        + "query q:\n    from per\n    where rows > 1\n    select n, top\n    order by n\n",
        ("n", "top"),
        (7, 7),
        (None, 8),
    ),
    _file_cell(
        "grouping-of-a-grouping",
        _PER_N
        + "query q:\n    from per\n    group by rows\n"
        + "    select rows, groups_of = count(), top = sum(top)\n    order by rows\n",
        ("rows", "groups_of", "top"),
        (1, 4, 15),
        (2, 1, 8),
        (3, 1, 7),
    ),
    _file_cell(
        "filter-after-a-limit",
        "table top:\n    from t\n    select id, n\n    order by id desc\n    limit 4\n\n"
        "query q:\n    from top\n    where n == 7\n    select id\n",
        ("id",),
        *_ids(6, 7),
    ),
    _file_cell(
        "count-of-distinct-rows",
        "table pairs:\n    from t\n    select distinct n, b\n\n"
        "query q:\n    from pairs\n    select pairs = count(), of_n = count(n)\n",
        ("pairs", "of_n"),
        (8, 6),
    ),
    _file_cell(
        "relation-read-twice",
        _PER_N
        + "query q:\n    from per\n    let same = per\n"
        + "    inner join same on same.rows == per.rows and same.top > per.top\n"
        + "    select a = per.top, b = same.top\n    order by a, b\n",
        ("a", "b"),
        (1, 2),
        (1, 3),
        (1, 9),
        (2, 3),
        (2, 9),
        (3, 9),
    ),
    _file_cell(
        "outer-join-of-a-computed-key",
        "table keys:\n    from u\n    select:\n        next = k + 1\n        w\n\n"
        "query q:\n    from t\n    left join keys on keys.next == t.id\n"
        "    where t.id < 4\n    select id = t.id, w = keys.w\n    order by t.id\n",
        ("id", "w"),
        (1, "A"),
        (2, "\u00e9"),
        (3, None),
    ),
    _file_cell(
        "relation-let-and-values",
        "query q:\n    let labels:\n        values(rows: Int, label: Text | None):\n"
        '            1, "one"\n            2, None\n            4, "it\'s"\n'
        "    let per:\n        from t\n        group by n\n        select:\n"
        "            n\n            rows = count()\n"
        "    from labels\n    left join per on per.rows == labels.rows\n"
        "    select rows = labels.rows, label = labels.label, n = per.n\n"
        "    order by labels.rows, per.n\n",
        ("rows", "label", "n"),
        (1, "one", INT_MIN),
        (1, "one", 0),
        (1, "one", 1),
        (1, "one", INT_MAX),
        (2, None, None),
        (4, "it's", None),
    ),
    _file_cell(
        "values-without-a-row",
        "query q:\n    let none:\n        values(k: Int, x: Float)\n"
        "    from none\n    select rows = count(), top = max(k), total = sum(x)\n",
        ("rows", "top", "total"),
        (0, None, 0.0),
    ),
    _file_cell(
        "values-keep-the-sign-of-a-zero",
        "query q:\n    let v:\n        values(x: Float, b: Bool | None):\n"
        "            -0.0, True\n            1.5, None\n"
        "    from v\n    select x, b\n",
        ("x", "b"),
        (-0.0, 1),
        (1.5, None),
    ),
    _file_cell(
        "any-over-a-grouping",
        _PER_N
        + "query q:\n    from u\n    where not any(p.n == u.k and p.rows > 1 for p in per)\n"
        + "    select k\n    order by k\n",
        ("k",),
        *_ids(-1, 0, 1, 99),
    ),
    _file_cell(
        "first-row-of-each-group",
        "query q:\n    from t\n    where n is not None\n    select id\n"
        "    qualify row_number() window(partition by n order by id desc) == 1\n",
        ("id",),
        *_ids(1, 2, 3, 7, 9),
    ),
    _file_cell(
        "qualify-of-a-shown-and-a-hidden-window",
        "query q:\n    from t\n    select:\n        id\n"
        "        place = rank() window(order by n)\n"
        "    qualify place <= 5 and lag(id) window(order by id) is not None\n"
        "    order by place, id\n    limit 4\n",
        ("id", "place"),
        (3, 2),
        (9, 3),
        (5, 4),
        (6, 4),
    ),
    _file_cell(
        "windows-over-groups",
        "query q:\n    from t\n    group by b\n    select:\n        b\n"
        "        rows = count()\n        place = rank() window(order by rows desc)\n"
        "        all_rows = sum(rows) window()\n    order by place, b\n",
        ("b", "rows", "place", "all_rows"),
        (1, 4, 1, 9),
        (0, 3, 2, 9),
        (None, 2, 3, 9),
    ),
    _file_cell(
        "group-by-computed-values",
        "query q:\n    from t\n    let short = len(s) < 1\n    let rest = id % 2\n"
        "    group by short, rest\n    select:\n        short\n        rest\n"
        "        rows = count()\n        twice = count() * 2\n    order by short, rest\n",
        ("short", "rest", "rows", "twice"),
        (0, 0, 4, 8),
        (0, 1, 3, 6),
        (1, 1, 1, 2),
        (None, 1, 1, 2),
    ),
    _file_cell(
        "like-is-exact-in-case-and-in-its-other-characters",
        "query q:\n    let v:\n        values(id: Int, s: Text | None):\n"
        '            1, "a*c"\n            2, "abc"\n            3, "A*c"\n'
        '            4, "[x]"\n            5, "x"\n            6, None\n            7, "a?c"\n'
        '    from v\n    select:\n        id\n        star = s like "a*%"\n'
        '        one = s like "a_c"\n        set = s like "[x]"\n'
        '        other = s not like "%c"\n    order by id\n',
        ("id", "star", "one", "set", "other"),
        (1, 1, 1, 0, 0),
        (2, 0, 1, 0, 0),
        (3, 0, 0, 0, 0),
        (4, 0, 0, 1, 1),
        (5, 0, 0, 0, 1),
        (6, None, None, None, None),
        (7, 0, 1, 0, 0),
    ),
    _file_cell(
        "text-functions-of-a-field",
        "query q:\n    from t\n    where id in (2, 5, 8, 9)\n    select:\n        id\n"
        "        chars = len(s)\n        head = substr(s, 1, 1)\n"
        '        swapped = replace(s, "A", "bc")\n        same = replace(s, s, "x")\n'
        '        ends = ends_with(s, s)\n        wide = lpad(s, 3, "0")\n    order by id\n',
        ("id", "chars", "head", "swapped", "same", "ends", "wide"),
        (2, 1, "A", "bc", "x", 1, "00A"),
        (5, None, None, None, None, None, None),
        (8, 1, "\U0001f600", "\U0001f600", "x", 1, "00\U0001f600"),
        (9, 0, "", "", "", 1, "000"),
    ),
    # A column that can fail, and that its reader leaves out for a row or never reads.
    *(
        _file_cell(
            f"a-check-in-an-any-behind-{name}",
            "table per:\n    from t\n"
            "    let hit = any(r.k == t.n and 100 / t.n > 1 for r in u)\n    select:\n"
            "        id\n        n\n        k = (id if hit else 0) * 2 + (id if hit else 4)\n\n"
            + reader,
            ("id", "y"),
            *rows,
        )
        for name, reader, *rows in (
            (
                "an-if",
                "query q:\n    from per\n    where id > 2\n"
                "    select id, y = (k if n != 0 else 0)\n    order by id\n",
                *((3, 0), (4, 0), (5, 15), (6, 18), (7, 21), (8, 0), (9, 27)),
            ),
            (
                "a-coalesce",
                "query q:\n    from per\n    select id, y = coalesce(id, k)\n"
                "    order by id\n",
                *((n, n) for n in range(1, 10)),
            ),
            (
                "a-table-between",
                "table mid:\n    from per\n    select id, w = (k if n != 0 else 0)\n\n"
                "query q:\n    from mid\n    select id, y = w\n    order by id\n",
                *((1, 4), (2, 4), (3, 0), (4, 0), (5, 15), (6, 18), (7, 21), (8, 0)),
                (9, 27),
            ),
            (
                "two-tables",
                "table one:\n    from per\n    select id, n, k = (k if id > 0 else 0)\n\n"
                "table two:\n    from one\n    select id, n, k = (k if id > 0 else 0)\n\n"
                "query q:\n    from two\n    select id, y = (k if n != 0 else 0)\n"
                "    order by id\n",
                *((1, 4), (2, 4), (3, 0), (4, 0), (5, 15), (6, 18), (7, 21), (8, 0)),
                (9, 27),
            ),
            (
                "a-name-of-another-relation",
                "query q:\n    from per\n"
                "    select id, y = any(r.k == 7 and r.v == per.id + 5 for r in u)\n"
                "    order by id\n",
                *((n, int(n == 5)) for n in range(1, 10)),
            ),
        )
    ),
    *(
        _file_cell(
            f"a-failing-column-{name}",
            f"table per:\n    from t\n{where}    select id, n, v = 100 / n\n\n"
            + reader,
            ("id", "y"),
            *rows,
        )
        for name, where, reader, *rows in (
            (
                "beside-a-flag",
                "",
                "query q:\n    from per\n    let hit = any(r.k == per.n for r in u)\n"
                "    where id > 2\n"
                "    select id, y = (v if n != 0 else 0) + (id if hit else 0)\n"
                "    order by id\n",
                *((3, 3), (4, 0), (5, 19), (6, 20), (7, 21), (8, 0), (9, 109)),
            ),
            (
                "behind-a-flag-in-a-where",
                "",
                "query q:\n    from per\n    let hit = any(r.k == per.n for r in u)\n"
                "    where (n if hit else 0) * 2 > 0\n    select id, y = v\n    order by id\n",
                *((5, 14), (6, 14), (7, 14), (9, 100)),
            ),
            (
                "that-a-where-does-not-read",
                "    where id > 2\n",
                "query q:\n    from per\n    where 10 / id != 3\n    select id, y = id\n"
                "    order by id\n",
                *((n, n) for n in range(4, 10)),
            ),
            (
                "that-an-on-does-not-read",
                "    where id > 2\n",
                "query q:\n    from u\n    inner join per on per.id == u.k and 10 / per.id != 3\n"
                "    select id = per.id, y = u.v\n",
                (7, 10),
            ),
            (
                "that-a-left-join-does-not-read",
                "    where id > 2\n",
                "query q:\n    from u\n    left join per on per.id == u.k and u.k * 2 != 4\n"
                "    select id = u.k, y = per.id\n    order by u.k\n",
                *((-1, None), (0, None), (1, None), (7, 7), (99, None)),
            ),
        )
    ),
    *(
        _file_cell(
            f"no-column-of-{name}",
            f"table per:\n    from t\n    where id > 2\n    select {column}\n\n"
            "query q:\n    from per\n    where any(r.k * 2 == 14 for r in u)\n"
            "    select rows = count()\n",
            ("rows",),
            (rows,),
        )
        for name, column, rows in (
            ("a-relation", "v = 100 / n", 7),
            ("a-total", "v = sum(id * 4611686018427387904)", 1),
        )
    ),
    _file_cell(
        "a-check-in-a-test-behind-that-of-the-reader",
        "table per:\n    from t\n"
        "    let hit = any(r.k == t.n and 100 / t.n > 1 for r in u)\n"
        "    where (id if hit else 1) * 2 > 1\n    select id, n\n\n"
        "query q:\n    from per\n    where n != 0\n    select id, n\n    order by id\n",
        ("id", "n"),
        *((1, INT_MIN), (2, INT_MAX), (5, 7), (6, 7), (7, 7), (9, 1)),
    ),
    _file_cell(
        "a-failing-column-before-a-named-window",
        "table per:\n    from t\n    let w = window(order by id)\n    where id > 2\n"
        "    select v = 100 / n, place = row_number() window w\n    qualify place < 6\n\n"
        "query q:\n    from per\n    where 10 / place != 3\n    select place\n"
        "    order by place\n",
        ("place",),
        *_ids(1, 2, 4, 5),
    ),
)


def _flags(count: int, value: str = "id") -> str:
    """`count` flags of a row of `t` by its rows of `u`, and the sum of what they add."""
    lets = [
        f"    let h{i} = any(r.k == t.n and r.v > {10 * i} for r in u)\n"
        for i in range(count)
    ]
    total = " + ".join(f"({value} if h{i} else 0)" for i in range(count))
    return "".join(lets) + f"    let total = {total}\n"


# Values with an `any(...)` in an operand that a check repeats. For the ids 3, 5, 6, 7 and 9 the
# row of `u` has the `v` 20, 10, 10, 10 and 30.
_FLAGGED = (
    _file_cell(
        "flags-in-a-sum",
        "query q:\n    from t\n"
        + _flags(3)
        + "    where id > 2\n    select id, total, more = total * 2\n    order by id\n",
        ("id", "total", "more"),
        *((3, 6, 12), (4, 0, 0), (5, 5, 10), (6, 6, 12), (7, 7, 14), (8, 0, 0)),
        (9, 27, 54),
    ),
    _file_cell(
        "flags-in-a-where",
        "query q:\n    from t\n"
        + _flags(3)
        + "    where total > 6 and id < 9\n    select id, total\n",
        ("id", "total"),
        (7, 7),
    ),
    _file_cell(
        "flags-before-a-check",
        "query q:\n    from t\n"
        + _flags(3)
        + "    where total > 6 and 100 / n > 20\n    select id\n",
        ("id",),
        *_ids(9),
    ),
    _file_cell(
        "flags-with-a-check-of-their-own",
        "query q:\n    from t\n"
        "    let h0 = any(r.k == t.n and r.v * 2 > 20 for r in u)\n"
        "    let h1 = any(r.k == t.n and r.v * r.v > 100 for r in u)\n"
        "    let total = (id if h0 else 0) + (id if h1 else 0) + (1 if h1 else 0)\n"
        "    where id > 2 and id < 8\n    select id, total\n    order by id\n    limit 4\n",
        ("id", "total"),
        *((3, 7), (4, 0), (5, 0), (6, 0)),
    ),
    _file_cell(
        "flags-in-the-first-rows",
        "query q:\n    from t\n"
        + _flags(3)
        + "    select id, total\n    order by id desc\n    limit 2\n",
        ("id", "total"),
        (9, 27),
        (8, 0),
    ),
    _file_cell(
        "flags-in-an-order",
        "query q:\n    from t\n"
        + _flags(3)
        + "    select id\n    order by total desc, id\n    limit 3\n",
        ("id",),
        *_ids(9, 7, 3),
    ),
    _file_cell(
        "flags-in-the-values-of-a-group",
        "query q:\n    from t\n"
        + _flags(3)
        + "    let more = total + 1\n    where id > 4\n    group by n\n"
        "    select n, low = min(more), high = max(more), k = count()\n"
        "    having high > 1\n    order by high, n\n",
        ("n", "low", "high", "k"),
        *((7, 6, 8, 3), (1, 28, 28, 1)),
    ),
    _file_cell(
        "flags-in-a-group-key",
        "query q:\n    from t\n"
        + _flags(3, "n")
        + "    where id > 2\n    group by total\n"
        "    select total, more = total + 1, k = count()\n    order by total\n",
        ("total", "more", "k"),
        *((0, 1, 3), (3, 4, 1), (7, 8, 3)),
    ),
    _file_cell(
        "flags-beside-a-window",
        "query q:\n    from t\n"
        + _flags(3)
        + "    select:\n        id\n        place = rank() window(order by id desc)\n"
        "        more = total * 2\n"
        "    qualify rank() window(order by id desc) < 3 and total + 1 > 1\n",
        ("id", "place", "more"),
        (9, 1, 54),
    ),
    _file_cell(
        "flags-in-the-window-of-a-group",
        "query q:\n    from t\n"
        + _flags(3)
        + "    let more = total + 1\n    where id > 4\n    group by n\n"
        "    select:\n        n\n        high = max(more)\n"
        "        sofar = sum(high) window(order by n)\n"
        "        place = rank() window(order by high desc)\n"
        "    having n > 0\n    order by n\n",
        ("n", "high", "sofar", "place"),
        *((1, 28, 28, 1), (7, 8, 36, 2)),
    ),
    _file_cell(
        "flags-over-joined-rows",
        "query q:\n    from t\n    let r = u\n    let k = u\n"
        "    left join r on r.k == t.n\n"
        "    let hit = any(p.k == t.n and p.v == r.v for p in u)\n"
        "    where t.id in (1, 5, 9)\n"
        "    select id = t.id, k = r.k, v = (r.v if hit else 0) + t.id\n    order by id\n",
        ("id", "k", "v"),
        (1, None, 1),
        (5, 7, 15),
        (9, 1, 39),
    ),
    _file_cell(
        "flags-with-a-check-in-a-bounded-sum",
        "query q:\n    from t\n"
        + "".join(
            f"    let h{i} = any(r.k == t.n and t.id * 2 > {i} for r in u)\n"
            for i in range(4)
        )
        + "    where id > 2\n    select id, s = "
        + " + ".join(f"(1 if h{i} else 0)" for i in range(4))
        + "\n    order by id\n",
        ("id", "s"),
        *((3, 4), (4, 0), (5, 4), (6, 4), (7, 4), (8, 0), (9, 4)),
    ),
    _file_cell(
        "a-flag-that-guards-a-check",
        "query q:\n    from t\n    let hit = any(r.k == t.n and r.k != 0 for r in u)\n"
        "    where id in (3, 5, 9)\n"
        "    select id, v = (100 / n if hit else 0) + 1\n    order by id\n",
        ("id", "v"),
        *((3, 1), (5, 15), (9, 101)),
    ),
    _file_cell(
        "a-guard-of-a-check-in-a-flag",
        "query q:\n    from t\n    let hit = any(100 / t.n > 20 and r.k == t.n for r in u)\n"
        "    where id in (3, 5, 9)\n"
        "    select id, v = ((1 if hit else 0) + id if n != 0 else -1)\n    order by id\n",
        ("id", "v"),
        *((3, -1), (5, 5), (9, 10)),
    ),
)


@pytest.mark.parametrize("cell", _FLAGGED, ids=lambda cell: cell.name)
def test_a_value_with_an_any_in_a_checked_operand_is_computed_once(
    cell: _Cell, native: _Native
) -> None:
    """SQLite SQL writes an operand of a checked operation for the check and for the value. One
    with an `any(...)` is a column of the rows that it reads, where no row could fail by it."""
    sql = dict(_emit_all(cell.program))["q"]
    checked = cell.name == "file-a-guard-of-a-check-in-a-flag"
    assert ("WITH `__pietto_rows` AS " in sql) is not checked, sql
    if not checked:
        (rows, _select) = sql.split("\n)\nSELECT", 1)
        tests = cell.program.rsplit("query q", 1)[1].count("any(")
        assert rows.count("EXISTS (") == tests, sql
    if not native.qualified:
        return
    record = _join_run(cell.fixture, sql)
    native.observe("file_flags", [cell.program, sql, repr(record.rows)])
    _judge(cell, sql, record)


def test_a_flag_of_every_row_is_stored_and_one_that_a_row_can_leave_out_is_not() -> (
    None
):
    """SQLite computes a CTE that it merges once for each read of a column. It computes one that
    is MATERIALIZED for every row, also for one that the reader does not take, and with every
    column. The order of a field may be that of an index, which a LIMIT leaves early, and beside
    a LIMIT it computes the outputs of those rows alone that it may keep, but in a CTE that is
    MATERIALIZED those of every row."""
    whole = "query q:\n    from t\n" + _flags(3) + "    select id, total\n"
    lazy = (
        "query q:\n    from t\n    let hit = any(r.k == t.n for r in u)\n"
        "    select id, v = ((n if hit else 0) + 1 if id > 8 else 0)\n"
    )
    read = whole.replace("query q", "table t1") + "query q:\n    from t1\n"
    hits = (
        "query q:\n    from t\n    let hit = any(r.k == t.n for r in u)\n    group by n\n"
        "    select:\n        n\n        hits = sum(1 if hit else 0)\n"
    )
    some = whole.replace("select id", "where total > 6\n    select id")
    tested = some.replace("query q", "table t1") + "query q:\n    from t1\n"
    few = some + "    limit 2\n"
    last = whole + "    order by n * 2, id\n    limit 2\n"
    top = last.replace("query q", "table t1") + "query q:\n    from t1\n"
    between = (
        whole.replace("query q", "table t0").replace("select id", "select id, n")
        + "table t1:\n    from t0\n    select id, total = total + 1\n"
        "    order by n * 2, id\n    limit 2\nquery q:\n    from t1\n"
    )
    twice = top.replace("    from t1\n", "    from t1\n    let z = t1\n")
    twice += "    inner join z on t1.id == z.id\n    select t1.id, z.total\n"
    other = "(n if any(r.w == t.s for r in u) else 0) + 1"
    for program, once in (
        (whole, True),
        (lazy, False),
        (hits, False),
        (hits.replace("else 0", "else -1"), True),
        (read + "    select total\n", True),
        (read + "    where id == 3\n    select total\n", False),
        (hits.replace("else 0", "else -1") + "    having hits > 1\n", True),
        (hits.replace("else 0", "else -1") + "    having n == 7\n", False),
        (whole + "    qualify rank() window(order by n) < 3\n", True),
        (whole + "    qualify rank() window(order by n) < 3 and id == 3\n", False),
        (read + "    where total > 6\n    select total\n", True),
        (read + "    where total > 6 and id == 3\n    select total\n", False),
        (tested + "    select id\n    order by id * 2, id\n    limit 2\n", True),
        (tested + "    select id\n    order by id\n    limit 2\n", False),
        (read + "    select id\n", False),
        (few.replace("    limit", "    order by id\n    limit"), False),
        (few.replace("    limit", "    order by total desc, id\n    limit"), True),
        # A row that a test leaves out needs no value of the outputs or of a later test, nor does
        # one that sorts behind those of the LIMIT.
        (some.replace("total\n", "v = total + 1\n"), True),
        (some.replace("total\n", f"v = {other}\n"), False),
        (some.replace("total > 6", "id > 1 and total > 6"), True),
        (
            some.replace("total > 6", "id > 1 and total > 6").replace(
                "total\n", f"v = {other}\n"
            ),
            False,
        ),
        (some.replace("total > 6", "total > 6 and 100 / id > 3"), True),
        (some.replace("total > 6", f"total > 6 and {other} > 1"), False),
        (whole.replace("total\n", f"v = {other}\n    order by n * 2, id\n"), True),
        (last.replace("total\n", f"v = {other}\n"), False),
        (
            last.replace(
                "total\n    order by n * 2", "w = n * 2, total\n    order by w"
            ),
            False,
        ),
        (top + "    select total\n", False),
        (top + "    where total > 6\n    select total\n", True),
        (twice, True),
        (twice.replace("order by n * 2", "order by n"), False),
        # SQLite computes `t1` once where a JOIN keeps it from being the first input. It begins
        # with the first input of the FROM, and with the small one of an INNER JOIN.
        *(
            (
                top.replace(
                    "    from t1\n", f"    from {joins}\n    select v = total\n"
                ),
                once,
            )
            for joins, once in (
                ("u\n    left join t1 on t1.id == u.k", True),
                ("u\n    cross join t1", True),
                ("u\n    right join t1 on t1.id == u.k", True),
                ("t1\n    right join u on t1.id == u.k", True),
                ("t1\n    full join u on t1.id == u.k", True),
                ("t1\n    left join u on t1.id == u.k", False),
                ("t1\n    cross join u", False),
                ("u\n    inner join t1 on t1.id == u.k", False),
            )
        ),
        # Also where a table stands between the flags and the LIMIT.
        (between + "    where total > 6\n    select total\n", True),
        (between + "    select total\n", False),
    ):
        sql = dict(_emit_all(_JOIN_HEADER + program))["q"]
        assert ("`__pietto_rows` AS MATERIALIZED (" in sql) is once, sql


def test_an_any_does_not_hide_a_table_with_the_name_of_its_binding(
    native: _Native,
) -> None:
    """A single file names a field by its table, and an `any(...)` by a name of its own."""
    program = _HEADER.replace('sqlite.table("t")', 'sqlite.table("_PIETTO_VALUE_1")')
    program += 'source o: Row = sqlite.table("o")\n'
    program += (
        "query q:\n    from t\n    where any(x.n == t.id for x in o)\n    select id\n"
    )
    sql = _emit(program)
    assert "FROM `_PIETTO_VALUE_1` AS `t`\n" in sql
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        for table, values in (("_pietto_value_1", (1, 2, 3)), ("o", (2, 3, 9))):
            schema = _SCHEMA.replace("`t`", f"`{table}`")
            connection.execute(schema)
            connection.executemany(
                f"INSERT INTO `{table}` (`id`, `n`) VALUES (?, ?)",
                [(value, value) for value in values],
            )
        rows = connection.execute(sql).fetchall()
    native.observe("hidden_table", [program, sql, repr(rows)])
    assert rows == [(2,), (3,)]


@pytest.mark.parametrize("cell", _FILE_RELATIONS, ids=lambda cell: cell.name)
def test_each_relation_of_a_file_reads_the_others(cell: _Cell, native: _Native) -> None:
    sql = dict(_emit_all(cell.program))["q"]
    if not native.qualified:
        return
    record = _join_run(cell.fixture, sql)
    native.observe("file_relation", [cell.program, sql, repr(record.rows)])
    _judge(cell, sql, record)


def _judge_asof(cell: _Cell, sql: str, native: _Native) -> None:
    if not native.qualified:
        return
    text = "TEXT COLLATE NOCASE" if cell.fixture.endswith("nocase") else "TEXT"
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            f"CREATE TABLE `e` (`id` INTEGER NOT NULL, `k` {text}, `ts` {text}) STRICT"
        )
        connection.execute(
            f"CREATE TABLE `j` (`k` {text}, `ts` {text}, `v` INTEGER) STRICT"
        )
        for table, rows in _ASOF_ROWS.items():
            connection.executemany(f"INSERT INTO `{table}` VALUES (?, ?, ?)", rows)
        cursor = connection.execute(sql)
        columns = tuple(item[0] for item in cursor.description)
        record = _Record(sql, columns, tuple(cursor.fetchall()))
    native.observe("asof_cell", [cell.program, sql, repr(record.rows)])
    _judge(cell, sql, record)


_TOKEN = re.compile(
    r"\s*(`(?:[^`]|``)*`|\?\d+|'(?:[^']|'')*'|\d+(?:\.\d*)?(?:[eE][-+]?\d+)?"
    r"|[A-Z_]+|<>|<=|>=|[-=<>+*(),.])"
)
_BINARY = ("=", "<>", "<", "<=", ">", ">=", "AND", "OR", *_ARITHMETIC_OPERATORS)
_FUNCTIONS = ("COUNT", "SUM", "MIN", "MAX", "AVG", "RANK", "DENSE_RANK", "ROW_NUMBER")
_TABLE_TYPES = {"t": _COLUMN_TYPES, "u": _U_TYPES}
# A node read back: ("column", alias, column), ("parameter", number),
# ("literal", token), ("cmp", operator, left, right, collate),
# ("list", operator, value, bounds or options, collate),
# ("isnull", operand, negated), ("logic", operator, left, right),
# ("not", operand), ("arith", operator, left, right), ("neg", operand),
# ("abs", operand), ("zero", operand) for the `+ 0e0` of a Float,
# ("aggregate", function, argument, collate) and
# ("window", function, argument, partition keys, order keys, frame); a key is
# (value, collate, direction words) and a frame (unit, start, end).
_Node = tuple[Any, ...]


class _Statement:
    """One SELECT of the SQLite project adapter, read back from its bytes.
    The adapter writes each compound operand in parentheses, so a level holds
    at most one binary operator; anything else fails the read."""

    def __init__(self, sql: str) -> None:
        self.sql = sql
        self.tokens: list[str] = []
        position = len(sql) - len(sql.lstrip())
        while position < len(sql):
            match = _TOKEN.match(sql, position)
            assert match is not None, sql[position:]
            self.tokens.append(match.group(1))
            position = match.end()
        self.at = 0
        self.tables: dict[str, str] = {}
        self.binary: set[_Node] = set()  # the columns that an input gives the collation
        self.columns: list[tuple[str, str]] = []
        self.joins: list[tuple[str, _Node]] = []
        self.expect("SELECT")
        self.distinct = self.take("DISTINCT") is not None
        self.results = self.items(self.result)
        self.expect("FROM")
        self.table()
        while kind := self.take("INNER", "LEFT"):
            self.expect("JOIN")
            self.table()
            self.expect("ON")
            self.joins.append((kind, self.expression()))
        self.where = self.expression() if self.take("WHERE") else None
        self.group_by = self.items(self.key) if self.clause("GROUP", "BY") else ()
        self.having = self.expression() if self.take("HAVING") else None
        self.order_by = (
            self.items(lambda: self.key(terminal=True))
            if self.clause("ORDER", "BY")
            else ()
        )
        self.limit = self.next() if self.take("LIMIT") else None
        assert self.at == len(self.tokens), sql

    def take(self, *values: str) -> str | None:
        if self.at < len(self.tokens) and self.tokens[self.at] in values:
            self.at += 1
            return self.tokens[self.at - 1]
        return None

    def expect(self, *values: str) -> str:
        token = self.take(*values)
        assert token is not None, (values, self.tokens[self.at :], self.sql)
        return token

    def clause(self, *words: str) -> bool:
        if self.take(words[0]) is None:
            return False
        for word in words[1:]:
            self.expect(word)
        return True

    def next(self) -> str:
        self.at += 1
        return self.tokens[self.at - 1]

    def name(self) -> str:
        token = self.next()
        assert token.startswith("`"), (token, self.sql)
        return token[1:-1].replace("``", "`")

    def table(self) -> None:
        inner = self.take("(")
        fields: tuple[tuple[str, str | None], ...] = ()
        if inner:
            self.expect("SELECT")
            fields = self.items(self.field)
            self.expect("FROM")
        self.name()  # the schema
        self.expect(".")
        table = self.name()
        self.expect("AS")
        alias = self.name()
        if inner:  # which names the table as the rest of the statement does
            assert {scope for scope, _ in fields} == {alias}, self.sql
            self.expect(")")
            self.expect("AS")
            assert self.name() == alias, self.sql
        self.tables[alias] = table
        self.binary |= {("column", alias, name) for _, name in fields if name}

    def field(self) -> tuple[str, str | None]:
        """The table of a column of an input's own SELECT, and the name of one that it gives the
        collation."""
        scope = self.name()
        self.expect(".")
        name = self.name()
        if self.take("COLLATE") is None:
            return scope, None
        self.expect("BINARY")
        self.expect("AS")
        assert self.name() == name, self.sql
        return scope, name

    def by_bytes(self, node: _Node) -> bool:
        """Whether a comparison writes its collation, or the column that decides it brings one: the
        left one, or beside a value the right one."""
        _tag, _operator, left, right, collate = node
        beside = node[0] == "cmp" and left[0] != "column"
        return collate or (right if beside else left) in self.binary

    def items(self, read: Callable[[], Any]) -> tuple[Any, ...]:
        found = [read()]
        while self.take(","):
            found.append(read())
        return tuple(found)

    def result(self) -> _Node:
        value = self.expression()
        self.expect("AS")
        self.name()
        return value

    def key(self, *, terminal: bool = False) -> tuple[_Node, bool, str | None]:
        value, collate = self.collated(self.expression())
        direction = self.take("ASC", "DESC")
        if direction is None:
            assert not terminal, self.sql
            return value, collate, None
        if self.take("NULLS"):
            return value, collate, f"{direction} NULLS {self.expect('FIRST', 'LAST')}"
        # In these page fixtures only the first t.id is always non-null.
        # A LEFT self-join can supply NULL for the other occurrence of id.
        assert terminal and self.tokens[-2] == "LIMIT", self.sql
        first = next(iter(self.tables))
        assert self.tables[first] == "t" and value == ("column", first, "id"), self.sql
        return value, collate, direction

    @staticmethod
    def collated(node: _Node) -> tuple[_Node, bool]:
        return (node[1], True) if node[0] == "collate" else (node, False)

    def expression(self) -> _Node:
        left = self.unary()
        if self.take("BETWEEN"):
            value, collate = self.collated(left)
            lower = self.unary()
            self.expect("AND")
            return ("list", "BETWEEN", value, (lower, self.unary()), collate)
        negated = self.take("NOT") is not None
        if self.take("IN"):
            value, collate = self.collated(left)
            self.expect("(")
            items = self.items(self.unary)
            self.expect(")")
            return ("list", "NOT IN" if negated else "IN", value, items, collate)
        assert not negated, self.sql
        operator = self.take(*_BINARY)
        if operator is None:
            return left
        right = self.unary()
        assert self.take(*_BINARY) is None, self.sql
        if operator in ("AND", "OR"):
            return ("logic", operator, left, right)
        if (operator, right) == ("+", ("literal", "0e0")):
            return ("zero", left)
        if operator in _ARITHMETIC_OPERATORS:
            return ("arith", operator, left, right)
        (left, by_left), (right, by_right) = map(self.collated, (left, right))
        return ("cmp", operator, left, right, by_left or by_right)

    def unary(self) -> _Node:
        if self.take("+"):  # It keeps a key from an index and changes no value: no form
            return self.unary()
        if self.take("-"):
            return ("neg", self.unary())
        if self.take("NOT"):
            return ("not", self.unary())
        node = self.primary()
        if self.take("COLLATE"):
            self.expect("BINARY")
            node = ("collate", node)
        if self.take("IS"):
            negated = self.take("NOT") is not None
            self.expect("NULL")
            node = ("isnull", node, negated)
        return node

    def primary(self) -> _Node:
        token = self.next()
        if token == "(":
            node = self.expression()
            self.expect(")")
            return node
        if token.startswith("`"):
            self.at -= 1
            alias = self.name()
            self.expect(".")
            self.columns.append((alias, self.name()))
            return ("column", *self.columns[-1])
        if token.startswith("?"):
            return ("parameter", int(token[1:]))
        if token[0] in "'0123456789" or token == "NULL":
            return ("literal", token)
        if token in ("CAST", "ABS"):
            self.expect("(")
            node = self.expression()
            if token == "CAST":  # `avg` reads an Int as REAL: no form of its own
                self.expect("AS")
                self.expect("REAL")
            self.expect(")")
            return node if token == "CAST" else ("abs", node)
        if token == "COALESCE":  # the 0 of a sum over no rows: no form of its own
            self.expect("(")
            node = self.expression()
            total = node[1] if node[0] == "zero" else node
            assert total[0] in ("aggregate", "window") and total[1] == "sum", self.sql
            self.expect(",")
            self.expect("0", "0.0")
            self.expect(")")
            return node
        assert token in _FUNCTIONS, (token, self.sql)
        self.expect("(")
        function = "count_distinct" if self.take("DISTINCT") else token.lower()
        argument, collate = None, False
        if not self.take("*") and self.tokens[self.at] != ")":
            argument, collate = self.collated(self.expression())
        self.expect(")")
        if not self.take("OVER"):
            return ("aggregate", function, argument, collate)
        self.expect("(")
        partition = self.items(self.key) if self.clause("PARTITION", "BY") else ()
        order = self.items(self.key) if self.clause("ORDER", "BY") else ()
        frame = None
        if unit := self.take(*_UNITS):
            self.expect("BETWEEN")
            start = self.bound()
            self.expect("AND")
            frame = (_UNITS[unit], start, self.bound())
        self.expect(")")
        return ("window", function, argument, partition, order, frame)

    def bound(self) -> str:
        if self.take("UNBOUNDED"):
            text = "UNBOUNDED " + self.expect("PRECEDING", "FOLLOWING")
        elif self.take("CURRENT"):
            text = "CURRENT " + self.expect("ROW")
        else:
            self.next()  # the offset
            text = self.expect("PRECEDING", "FOLLOWING")
        return _BOUNDS[text]


def test_every_join_form_has_a_native_cell(tmp_path: Path) -> None:
    """Each JOIN kind on each key type of rule 5a, read from the SQL bytes."""
    forms: set[str] = set()
    for position, cell in enumerate(_JOIN_BASE):
        statement = _Statement(_join_emit(cell, tmp_path / str(position)))
        for kind, condition in statement.joins:
            pending = [condition]
            while pending:
                node = pending.pop()
                if node[0] == "logic":
                    pending.extend(node[2:])
                    continue
                assert node[0] == "cmp", node
                columns = node[2:4]
                assert all(column[0] == "column" for column in columns), node
                kinds = {
                    _TABLE_TYPES[statement.tables[alias]][name]
                    for _tag, alias, name in columns
                }
                assert len(kinds) == 1, node
                assert statement.by_bytes(node) is (kinds == {"Text"}), node
                forms.add(f"join {kind} {kinds.pop()}")
    assert forms == {
        f"join {kind} {key}" for kind in ("INNER", "LEFT") for key in _KEYS
    }


_OVERFLOW = ("OperationalError", 1, "SQLITE_ERROR", "integer overflow")


_SUM = _q(_b("select", "s = sum(n)"))
_WINDOW_SUM = _q(_b("select", f"s = sum(n) {_W}(order by id)"))


@pytest.mark.parametrize(
    ("program", "fixture", "expected"),
    [
        pytest.param(_SUM, "sum-over", _OVERFLOW, id="sum-over"),
        pytest.param(_SUM, "sum-under", _OVERFLOW, id="sum-under"),
        pytest.param(_SUM, "sum-mixed", _OVERFLOW, id="sum-mixed"),
        pytest.param(
            _SUM,
            "sum-mixed-reversed",
            ("rows", repr(((INT_MAX,),))),
            id="sum-mixed-reversed",
        ),
        pytest.param(
            _q(_b("select", "s = sum(n * n)")),
            "arith-square-over",
            _OVERFLOW,
            id="arith-square-over",
        ),
        pytest.param(
            _q(_b("select", "s = abs(n)")),
            "arith-broken",
            _OVERFLOW,
            id="arith-abs-of-the-minimum",
        ),
        pytest.param(_WINDOW_SUM, "sum-over", _OVERFLOW, id="window-sum-over"),
        pytest.param(_WINDOW_SUM, "sum-under", _OVERFLOW, id="window-sum-under"),
    ],
)
def test_a_one_sided_sum_or_abs_fails_exactly_outside_signed_64_bits(
    program: str,
    fixture: str,
    expected: tuple[object, ...],
    native: _Native,
    project_emit: _Emit,
) -> None:
    """Rule 35's `sum` cells (PL.47): over one sign SQLite fails exactly
    when the result leaves signed 64 bits, where PostgreSQL's exact sum
    raises SQLSTATE 22003, grouped or over a monotone window frame.
    The `sum-mixed` premise controls break the declared non-negative range:
    the exact sum fits in both scan orders, yet SQLite fails in one and not
    in the other, so a sum over a mixed range is split. A sum of arithmetic (S14)
    fails as a sum of a field does, and `abs` of the minimum, which a broken
    range lets in, fails too."""

    cell = _Cell(
        f"project-t2-{fixture}", program, ("s",), (), False, fixture, arguments=()
    )
    sql = project_emit(cell)["sql"]
    if not native.qualified:
        return
    try:
        observed: tuple[object, ...] = ("rows", repr(_run(fixture, sql).rows))
    except sqlite3.Error as error:
        observed = (
            type(error).__name__,
            error.sqlite_errorcode,
            error.sqlite_errorname,
            str(error),
        )
    native.observe("sum_order", [program, fixture, sql, list(observed)])
    assert observed == expected


_ZERO_DIVISOR = "Float(1.0) / 0.0 if any(o.id == t.id for o in t) else 1.0"
_INT_ZERO_DIVISOR = "1 / 0 if any(o.id == t.id for o in t) else 1"
_FILE, _PROJECT, _BOTH = ("file",), ("project",), ("file", "project")


def _fails(
    value: str,
    fixture: str,
    modes: tuple[str, ...],
    message: str,
    native: _Native,
    project_emit: _Emit,
) -> None:
    """`value` fails with `message` in each of `modes`, over a contract without a range."""

    cell = _Cell(value, _q(f"select v = {value}"), ("v",), (), False, arguments=())
    statements = [
        _emit(cell.program) if mode == "file" else project_emit(cell)["sql"]
        for mode in modes
    ]
    if not native.qualified:
        return
    messages = []
    for sql in statements:
        with pytest.raises(sqlite3.OperationalError) as failed:
            _run(fixture, sql)
        messages.append(str(failed.value))
    native.observe("int_failure", [value, fixture, statements, messages])
    assert set(messages) == {message}


@pytest.mark.parametrize(
    ("value", "fixture", "modes"),
    [
        ("n + 1", "arith-broken", _BOTH),
        ("n - 1", "arith-broken", _BOTH),
        ("n * n", "arith-square-broken", _BOTH),
        ("-n", "arith-broken", _BOTH),
        ("abs(n)", "arith-broken", _BOTH),
        ("n / -1", "arith-broken", _BOTH),
        ("n / (n % 2 * 0 - 1)", "arith-broken", _BOTH),
        ("9223372036854775807 + n if n > 0 else 0", "rows", _BOTH),
        ("n > 0 and n + 1 > 0", "rows", _BOTH),
        ("n + 1 > 0 and n < 0", "rows", _BOTH),
        ("(n + 1) * 0", "arith-broken", _BOTH),
        ("(n / -1) % 2", "arith-broken", _BOTH),
        # The digits of the least integer stand under its minus.
        ("0 - (-9223372036854775808)", "rows", _BOTH),
        ("-9223372036854775808 - 1", "rows", _BOTH),
        ("n * 0 - (-9223372036854775808)", "rows", _BOTH),
        ("coalesce(len(s), -9223372036854775808) - 1", "rows", _BOTH),
        ("-(coalesce(len(s), -9223372036854775808))", "rows", _BOTH),
        ("(1 if b else -9223372036854775808) * -1", "rows", _BOTH),
        ("coalesce(n - 1, 0)", "arith-broken", _BOTH),
        ("sum(n)", "sum-over", _BOTH),
        ("sum(n)", "sum-under", _BOTH),
        ("sum(n * n)", "arith-square-over", _BOTH),
        ("sum(n + 1)", "arith-broken", _BOTH),
        ("max(n * n)", "arith-square-broken", _FILE),
        ("sum(i.n for i in group if i.b)", "sum-over", _BOTH),
        ("sum(n) - 1", "sum-down", _PROJECT),
        (f"sum(n) {_W}(order by id)", "sum-over", _PROJECT),
        (
            f"sum(n) {_W}(order by id rows between 1 preceding and current row)",
            "sum-under",
            _PROJECT,
        ),
        (f"rank() {_W}(order by -n)", "arith-broken", _PROJECT),
        (f"sum(id) {_W}(partition by n + 1)", "arith-broken", _PROJECT),
    ],
)
def test_an_int_result_outside_signed_64_bits_fails(
    value: str,
    fixture: str,
    modes: tuple[str, ...],
    native: _Native,
    project_emit: _Emit,
) -> None:
    """SQLite answers a REAL for the operations and fails its own `sum` only by the order of
    the rows. The emitted SQL fails wherever the exact result leaves signed 64 bits."""

    _fails(value, fixture, modes, _OVERFLOW[3], native, project_emit)


@pytest.mark.parametrize(
    ("value", "modes"),
    [
        ("n / 0", _BOTH),
        ("n % 0", _BOTH),
        ("1 / n", _BOTH),
        ("1 % n", _BOTH),
        ("n / (n - n)", _BOTH),
        ("n % (n % -1)", _BOTH),
        ("1 / n > 0 and n != 0", _BOTH),
        ("n / 0 if id > 8 else n", _BOTH),
        ("coalesce(n % 0, 1)", _BOTH),
        ("(1 / n) * 0", _BOTH),
        # Beside a NULL, SQLite 3.53.1 skips an operand that holds a subquery.
        (f"n + ({_INT_ZERO_DIVISOR}) if n is None else 0", _PROJECT),
        (f"({_INT_ZERO_DIVISOR}) % n if n is None else 0", _PROJECT),
        (f"({_INT_ZERO_DIVISOR}) % 7 * sign(n) if n is None else 0", _PROJECT),
        ("sum(id) / (count() - count())", _PROJECT),
        (f"rank() {_W}(order by 1 / n)", _PROJECT),
    ],
)
def test_an_int_division_by_zero_fails(
    value: str, modes: tuple[str, ...], native: _Native, project_emit: _Emit
) -> None:
    """SQLite answers NULL. The `sqlite_file` route reads the cause in the message."""

    message = "bad JSON path: 'Pietto Int division by zero'"
    _fails(value, "rows", modes, message, native, project_emit)


@pytest.mark.parametrize("mode", _BOTH)
@pytest.mark.parametrize(
    "having",
    [
        "max(n) != 0",
        "sum(n) != 0",
        "not (max(n) == 0)",
        "max(n) in (2, 7)",
        "1 <= max(n) <= 9",
        "max(n) + 1 > 1",
        "coalesce(max(n), 1) > 0",
        "max(n) != 0 or count(n) > 9",
        "max(n) != 0 and v > 0",
        "v > 0 and max(n) != 0",
        "max(n) != 0 and w > 0",
        "most != 0 and max(n) != 0 and v > 0",
    ],
)
@pytest.mark.parametrize(
    "reader",
    [
        "",
        "query q:\n    from g\n    where v > 0\n    select s, v, w\n",
        # SQLite computes a relation that two read before it tests one.
        "query q:\n    from g\n    let h = g\n    inner join h on h.s == g.s\n"
        "    where g.v == h.v\n    select s = g.s, v = h.v, w = g.w\n",
    ],
)
def test_a_having_leaves_out_a_group_before_sqlite_computes_an_output(
    reader: str, having: str, mode: str, native: _Native, project_emit: _Emit
) -> None:
    """A test that is more than a comparison of outputs stands in a query over the groups."""
    groups = (
        "    from t\n    group by s, n\n"
        "    select s, most = max(n), v = 100 / max(n), w = 14 / n\n"
        f"    having {having}\n"
    )
    query = f"query g:\n{groups}{reader}" if reader else f"query q:\n{groups}"
    program = _HEADER + query
    if mode == "file":
        sql = dict(_emit_all(program))["q"]
    else:
        cell = _Cell(having, program, ("s", "v", "w"), (), False, arguments=())
        sql = project_emit(cell)["sql"]
    if not native.qualified:
        return
    found = _run("divisors", sql).rows
    # The first query shows `most` too.
    rows = sorted((row[0], *row[-2:]) for row in found)
    native.observe("having", [having, sql, rows])
    assert rows == [("a", 50, 7), ("c", 14, 2)]


@pytest.mark.parametrize(
    "having",
    [
        "first(n, order by id) != 0",
        "last(n, order by id) != 0 and count() > 0",
        "f + 1 > 1",
        "max(n) != 0",
        'first(s, order by id) != "b" and first(n, order by id desc) >= 2',
    ],
)
def test_a_having_beside_a_first_row_leaves_out_a_group_before_an_output(
    having: str, native: _Native, project_emit: _Emit
) -> None:
    """A SELECT inside ranks the rows for `first`, and the HAVING around it reads the ranks too."""
    program = _HEADER + (
        "query q:\n    from t\n    group by s\n    select:\n        s\n"
        "        f = first(n, order by id)\n        v = 100 / max(n)\n        w = sum(n) * 2\n"
        f"    having {having}\n"
    )
    cell = _Cell(having, program, ("s", "f", "v", "w"), (), False, arguments=())
    sql = project_emit(cell)["sql"]
    assert "HAVING" in sql
    if not native.qualified:
        return
    rows = sorted(_run("divisors", sql).rows)
    native.observe("having_first", [having, sql, rows])
    assert rows == [("a", 2, 50, 4), ("c", 7, 14, 14)]


_ANY = "1 if any(o.id == t.id for o in t) else 0"
_LONG = ", ".join(map(str, range(10, 2011)))


@pytest.mark.parametrize("mode", _BOTH)
@pytest.mark.parametrize(
    ("select", "having", "rows"),
    [
        # A None ends the tests as a False does, also of one of a key and of a comparison of outputs.
        (
            "s, v = 100 / max(n)",
            "max(n) > 0 and 100 / count(n) > 3",
            [("a", 50), ("c", 14)],
        ),
        (
            "n, v = 14 % count(n)",
            "abs(n) > 0 and 100 / count(n) > 3",
            [(2, 0), (7, 0)],
        ),
        (
            "s, most = max(n), v = 100 / count(n)",
            "most > 0 and v > 3",
            [("a", 2, 100), ("c", 7, 100)],
        ),
        # A test that computes protects a value that the next one reads by its name.
        (
            "s, v = 100 / (max(n) * 2)",
            "max(n) * 2 != 0 and v > 5",
            [("a", 25), ("c", 7)],
        ),
        # The last test alone leaves out a group that `w` fails for.
        (
            "s, v = 100 / (max(n) + 1), w = 14 / max(n)",
            "max(n) is not None and abs(v) < 90",
            [("a", 33, 7), ("c", 12, 2)],
        ),
        # One that can fail comes after the others.
        (
            "s, v = 14 / max(n)",
            "100 / max(n) > 3 and max(n) > 1",
            [("a", 7), ("c", 2)],
        ),
        # A remainder of 5 never fails, and has no check.
        (
            "s, v = 14 / max(n)",
            "100 / max(n) > 3 and max(n) % 5 > 1",
            [("a", 7), ("c", 2)],
        ),
        (
            "s, most = max(n), v = 14 / max(n)",
            "v > 0 and max(n) % 5 > 1",
            [("a", 2, 7), ("c", 7, 2)],
        ),
        # So does one of two that stand with the groups.
        (
            "s, r = max(n) % 5, v = 14 / max(n)",
            "v > 0 and r > 1 and max(n) % 5 != 4",
            [("a", 2, 7), ("c", 2, 2)],
        ),
        # SQLite can move a test of keys alone before those of the groups.
        (
            "n, most = max(n)",
            f"most != 0 and n % 5 not in ({_LONG}) and 100 / n > 3",
            [(2, 2), (7, 7)],
        ),
    ],
)
def test_a_having_ends_at_its_first_test_that_is_not_true(
    select: str,
    having: str,
    rows: list[tuple[object, ...]],
    mode: str,
    native: _Native,
    project_emit: _Emit,
) -> None:
    program = _q(f"group by {select[0]}", f"select {select}", f"having {having}")
    columns = tuple(item.split()[0] for item in select.split(", "))
    cell = _Cell(having, program, columns, (), False, arguments=())
    sql = _emit(program) if mode == "file" else project_emit(cell)["sql"]
    if not native.qualified:
        return
    found = sorted(_run("divisors-none", sql).rows)
    native.observe("having", [having, sql, found])
    assert found == rows


@pytest.mark.parametrize("mode", _BOTH)
@pytest.mark.parametrize("where", ["let r = id", "where id >= 0"])
@pytest.mark.parametrize(
    ("select", "having", "rows"),
    [
        (
            "s, total = max(n) + min(n), v = 100 / (max(n) + min(n))",
            "{} and total != 0 and v > 5",
            [("a", 4, 25), ("c", 14, 7)],
        ),
        (
            "s, v = 100 / max(n)",
            "max(n) != 0 and v > 5 and {}",
            [("a", 50), ("c", 14)],
        ),
        ("s", "max(n) != 0 and 100 / max(n) > 3 and {}", [("a",), ("c",)]),
        # One that can fail comes after the others here too.
        ("s", "100 / max(n) > 3 and max(n) % 5 > 1 and {}", [("a",), ("c",)]),
    ],
)
def test_the_tests_that_no_groups_take_run_in_their_order(
    select: str,
    having: str,
    rows: list[tuple[object, ...]],
    where: str,
    mode: str,
    native: _Native,
    project_emit: _Emit,
) -> None:
    """SQLite moves the parts of an AND into the groups, the last one first."""
    file = mode == "file"
    having = having.format(f"sum({_ANY}) > 0" if file else "min(id) >= least")
    program = _q(
        where,
        "group by s",
        f"select {select}",
        f"having {having}",
        parameters="" if file else "(least: Int)",
    )
    columns = tuple(item.split()[0] for item in select.split(", "))
    cell = _Cell(having, program, columns, (), False, arguments=(0,))
    sql = _emit(program) if file else project_emit(cell)["sql"]
    if not native.qualified:
        return
    found = sorted(_run("divisors-none", sql, () if file else (0,)).rows)
    native.observe("having_order", [having, sql, found])
    assert found == rows


@pytest.mark.parametrize("mode", _BOTH)
@pytest.mark.parametrize("value", ["count()", "max(n) / max(n)"])
@pytest.mark.parametrize(
    ("keys", "having", "rows"),
    [
        ("n, r", "n != 0 and 100 / n > 3", [(2, 1), (7, 1)]),
        ("n, r", "n % 5 != 0 and {}", [(2, 1), (7, 1)]),
        ("id, n", "id == 0 and 100 / n > 3", [(2, 1)]),
        ("id, n", "100 / n > 3 and id == 0", [(2, 1)]),
        ("id, n", "0 == id and 100 / n > 3", [(2, 1)]),
        ("id, n", "id in (0) and 100 / n > 3", [(2, 1)]),
    ],
)
def test_a_test_of_group_keys_leaves_out_a_row_before_a_key_fails(
    keys: str,
    having: str,
    rows: list[tuple[int, int]],
    value: str,
    mode: str,
    native: _Native,
    project_emit: _Emit,
) -> None:
    """SQLite moves a test of keys alone to the rows. A constant from an equality on an
    unselected key must not replace that key in the CASE that guards the division."""
    file = mode == "file"
    alone = f"100 / n > 3 and sum({_ANY}) > 0" if file else "100 / n > least"
    bound = "{}" in having and not file
    program = _q(
        *(["let r = 14 / n"] if keys == "n, r" else []),
        f"group by {keys}",
        f"select n, c = {value}",
        f"having {having.format(f'{alone} and max(id) >= 0')}",
        parameters="(least: Int)" * bound,
    )
    arguments = (3,) * bound
    cell = _Cell(having, program, ("n", "c"), (), False, arguments=arguments)
    sql = _emit(program) if file else project_emit(cell)["sql"]
    if not native.qualified:
        return
    found = sorted(_run("divisors-none", sql, arguments).rows)
    native.observe("having_keys", [having, sql, found])
    assert found == rows


@pytest.mark.parametrize("mode", _BOTH)
def test_sqlite_groups_take_all_tests_of_a_having_or_none(
    mode: str, native: _Native, project_emit: _Emit
) -> None:
    """SQLite computes each output of groups with a HAVING before a test that stands above."""

    def havings(tests: list[str], value: str, parameters: str = "") -> list[str]:
        program = _q(
            "group by s",
            f"select s, v = {value}",
            f"having {' and '.join(tests)}",
            parameters=parameters,
        )
        cell = _Cell(
            value, program, ("s", "v"), (), False, arguments=(1,) * bool(parameters)
        )
        sql = _emit(program) if mode == "file" else project_emit(cell)["sql"]
        assert sql.count(" <> 77") == len(tests) * (1 + ("HAVING" in sql))
        return re.findall(r"\bHAVING\b", sql)

    plain = ["max(n) != 77", "count(n) != 77"]
    checked = [f"100 / (max(n) + {i}) != 77" for i in range(60)]
    kept = [
        havings([*plain, *checked[:9]], "14 / max(n)"),
        # Not where no output has a check, nor past 200 names and operations.
        havings([*plain, *checked[:9]], "max(n)"),
        havings(plain, "max(n)"),
        havings([*plain, *checked], "14 / max(n)"),
        # 2,000 literals, with those of the other tests, and one more.
        *(
            havings([*plain, f"(max(n) != 77 or max(n) in ({options}))"], "14 / max(n)")
            for options in (", ".join(map(str, range(n))) for n in (1997, 1998))
        ),
    ]
    if mode == "project":
        # The numbers of the parameters follow the text.
        bound = "max(n) + least != 77"
        kept.append(havings([*plain, bound], "14 / max(n)", "(least: Int)"))
        # More than 500 levels, with those of the output.
        more = " + 1" * 90
        assert havings([*plain, f"v{more} != 77"], f"max(n){more}") == []
    else:
        # SQLite would run the `any` again.
        kept.append(havings([*plain, f"sum({_ANY}) + 1 != 77"], "14 / max(n)"))
    native.observe("group_tests", kept) if native.qualified else None
    assert [len(found) for found in kept] == [1, 0, 0, 0, 1, 0, 0]


@pytest.mark.parametrize(
    ("value", "fixture", "cause"),
    [
        ("sum(x)", "float-maxima", "overflow"),
        ("avg(x)", "float-maxima", "overflow"),
        (f"sum(x) {_W}(order by id)", "float-maxima", "overflow"),
        ("x + x", "float-maxima", "overflow"),
        ("0.0 - x - x", "float-maxima", "overflow"),
        ("x * x", "rows", "overflow"),
        ("x / 0.1", "float-maxima", "overflow"),
        ("1.0 / x / x", "float-maxima", "underflow"),
        ("(1.0 / x) * (1.0 / x)", "float-maxima", "underflow"),
        ("1.0 / x", "rows", "division by zero"),
        ("x / 0.0 if id > 8 else x", "rows", "division by zero"),
        # Beside a NULL, SQLite 3.53.1 skips an operand that holds a subquery.
        (f"x + ({_ZERO_DIVISOR}) if x is None else x", "rows", "division by zero"),
        (f"({_ZERO_DIVISOR}) * x if x is None else x", "rows", "division by zero"),
        (
            f"({_ZERO_DIVISOR}) <= x <= x * 2.0 if x is None else b",
            "rows",
            "division by zero",
        ),
        # The guard of an `and` runs its own checks once, before the right operand.
        ("1.0 / x > 0.5 and 1.0 / x > 0.0", "rows", "division by zero"),
        ("x != 0.0 and x * x > 1.0", "rows", "overflow"),
        ("-1.0 <= x <= 1.0 / x", "rows", "division by zero"),
    ],
)
def test_a_float_result_that_postgresql_refuses_fails_with_its_cause(
    value: str, fixture: str, cause: str, native: _Native, project_emit: _Emit
) -> None:
    """SQLite answers infinity, zero or NULL for these. The check of the emitted SQL fails
    instead, and the `sqlite_file` route reads the cause in the message."""

    cell = _Cell(value, _q(f"select v = {value}"), ("v",), (), False, arguments=())
    statements = [project_emit(cell)["sql"]]
    if " for o in t)" not in value:
        statements.append(_emit(cell.program))
    if not native.qualified:
        return
    messages = []
    for sql in statements:
        with pytest.raises(sqlite3.OperationalError) as failed:
            _run(fixture, sql)
        messages.append(str(failed.value))
    native.observe("float_failure", [value, fixture, statements, messages])
    assert set(messages) == {f"bad JSON path: 'Pietto Float {cause}'"}


def test_a_sliding_window_sum_can_fail_where_every_frame_fits(
    native: _Native,
) -> None:
    """SQLite's own `sum` over values of one sign and a frame that starts after the current
    row fails although every frame's exact sum fits, so a window `sum` that no range proves
    is split."""

    values = (-606, 0, INT_MIN + 2)
    frames = [values[i + 1 : i + 4] for i in range(len(values))]
    assert all(INT_MIN <= sum(frame) <= INT_MAX for frame in frames)
    sql = (
        "SELECT `id`, SUM(`n`) OVER (ORDER BY `id` ASC NULLS LAST ROWS BETWEEN"
        " 1 FOLLOWING AND 3 FOLLOWING) FROM `main`.`t`"
    )
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(_SCHEMA)
        rows = [(i, n, None, None, None) for i, n in enumerate(values, 1)]
        connection.executemany("INSERT INTO `t` VALUES (?, ?, ?, ?, ?)", rows)
        try:
            observed: object = connection.execute(sql).fetchall()
        except sqlite3.OperationalError as error:
            observed = str(error)
    native.observe("sliding_sum", [sql, list(values), repr(observed)])
    assert observed == "integer overflow"


_GOLDEN = {
    "active_accounts": _Cell(
        "active_accounts",
        "",
        ("id", "label", "score"),
        ((1, "Ann", 0.9), (3, "O'Neil `\u00e9`", 0.5), (4, "Zed", 0.4)),
        False,
    ),
    "ranked_names": _Cell(
        "ranked_names",
        "",
        ("id", "name", "flagged", "kind", "weight", "rank"),
        (
            (5, "mo", 1, "account", 1.5, INT_MAX),
            (3, "O'Neil `\u00e9`", 0, "account", 1.5, INT_MAX),
        ),
        True,
    ),
    "region_counts": _Cell(
        "region_counts",
        "",
        ("region", "accounts", "scored", "low", "high"),
        (("east", 3, 3, 1, 2.0), ("west", 2, 0, 2, None)),
        True,
    ),
    "totals": _Cell("totals", "", ("rows", "top"), ((6, 6),), False),
}


@pytest.mark.parametrize("name", tuple(_GOLDEN))
def test_the_reviewed_golden_runs_natively(name: str, native: _Native) -> None:
    golden = SQL_GOLDEN.read_text(encoding="utf-8")
    statements = tuple(
        re.findall(r"^-- (\w+)\n(.*?);$", golden, re.MULTILINE | re.DOTALL)
    )
    # The golden bytes are the emitter's bytes for the fixture source.
    assert _emit_all(SOURCE.read_text(encoding="utf-8")) == statements
    assert tuple(statement for statement, _sql in statements) == tuple(_GOLDEN)
    if not native.qualified:
        return
    sql = dict(statements)[name]
    record = _run("accounts", sql)
    native.observe("golden", [name, "accounts", sql, repr(record.rows)])
    _judge(_GOLDEN[name], sql, record)


# PostgreSQL type OIDs by Pietto type: int8 or int4, float8, text, bool. A
# column that projects a bare Float literal may also arrive as numeric (1700),
# because the PostgreSQL emitter writes that literal as a decimal.
_PG_OIDS = {"Int": (20, 23), "Float": (701,), "Text": (25,), "Bool": (16,)}
_PG_VALUES: dict[str, Callable[[str], object]] = {
    "int": int,
    "float": float,
    "decimal": Decimal,
    "str": ast.literal_eval,
    "bool": {"True": True, "False": False}.__getitem__,
}
_PG_BOOLS: dict[object, bool] = {0: False, 1: True}


def _postgres(program: str) -> dict[str, tuple[str, dict[str, tuple[str, bool]]]]:
    """The PostgreSQL statements of a program with its `sqlite.table`
    connector swapped for `postgres.table`, each with its output columns'
    Pietto types and whether the column projects a bare Float literal."""

    assert 'sqlite.table("' in program
    program = program.replace('sqlite.table("', 'postgres.table("')
    found: dict[str, dict[str, tuple[str, bool]]] = {}
    for relation in _cli("explain", program=program)["metadata"]["relations"]:
        columns = found.setdefault(relation["name"], {})
        fields = relation["output_schema"]["fields"]
        for field, projection in zip(fields, relation["projections"], strict=True):
            assert projection["name"] == field["name"]
            kind = field["type"]["canonical_name"]
            literal = projection["expression_kind"] == "literal" and kind == "Float"
            columns[field["name"]] = (kind, literal)
    return {name: (sql, found[name]) for name, sql in _emit_all(program, "postgres")}


def _pg_key(kind: str, value: object, oid: int, signed: bool) -> object:
    """A PostgreSQL value with its Pietto type kept, as the replay judge
    compares it: a Float as the finite decimal of its shortest repr, with
    its zero sign only when `signed`."""

    if value is None:
        return None
    if kind != "Float":
        if type(value) is not {"Int": int, "Text": str, "Bool": bool}[kind]:
            raise AssertionError(f"{kind} carried as {value!r}")
        return value
    if type(value) is float and oid == 701:
        number = Decimal(repr(value))
    elif type(value) is Decimal and oid == 1700:
        number = value
    else:
        raise AssertionError(f"Float carried as {value!r} under OID {oid}")
    if not number.is_finite():
        raise AssertionError(f"non-finite Float {value!r}")
    return number, signed and number == 0 and number.is_signed()


def _pg_rows(
    kinds: Sequence[str],
    rows: Sequence[Sequence[object]],
    oids: Sequence[int],
    signed: bool,
) -> list[tuple[object, ...]]:
    return [
        tuple(
            _pg_key(kind, value, oid, signed)
            for kind, value, oid in zip(kinds, row, oids, strict=True)
        )
        for row in rows
    ]


def _loaded(value: object, saved: object) -> bool:
    """Whether the replay loaded this fixture value: a Bool column's 0 or 1
    as a boolean, every other value with its own type."""

    if isinstance(saved, list) and saved[0] == "bool":
        return type(value) is int and value in (0, 1) and saved[1] == repr(bool(value))
    return saved == (None if value is None else [type(value).__name__, repr(value)])


def _masked(
    rows: list[tuple[object, ...]], masked: Sequence[int]
) -> list[tuple[object, ...]]:
    """Rows whose `masked` columns keep only whether each value is NULL."""

    return [
        tuple(key is None if i in masked else key for i, key in enumerate(row))
        for row in rows
    ]


def _pg_judge(
    name: str,
    cell: _Cell,
    columns: dict[str, tuple[str, bool]],
    entry: dict[str, Any],
) -> None:
    """Judges a saved PostgreSQL run against the cell's prewritten oracle:
    types kept, carriers by type OID, rows as a sequence or a bag, a zero
    sign as the declared `ZERO_SIGN`, and R1's cancelling `avg` as the
    declared `AVG_ORDER`, whose values must be among the saved candidates."""

    assert tuple(entry["columns"]) == cell.columns == tuple(columns), name
    kinds = [columns[column][0] for column in cell.columns]
    oids = entry["type_oids"]
    for column, oid in zip(cell.columns, oids, strict=True):
        kind, literal = columns[column]
        assert oid in _PG_OIDS[kind] + ((1700,) if literal else ()), (name, oid)
    observed = [
        [None if item is None else _PG_VALUES[item[0]](item[1]) for item in row]
        for row in entry["rows"]
    ]
    # The prewritten oracle, with a Bool column's 0 and 1 as booleans.
    wanted = [
        [
            _PG_BOOLS[value] if kind == "Bool" and value is not None else value
            for kind, value in zip(kinds, row, strict=True)
        ]
        for row in cell.rows
    ]
    canonical = [_PG_OIDS[kind][0] for kind in kinds]

    def agree(signed: bool, masked: Sequence[int] = ()) -> bool:
        seen = _masked(_pg_rows(kinds, observed, oids, signed), masked)
        want = _masked(_pg_rows(kinds, wanted, canonical, signed), masked)
        return seen == want if cell.ordered else Counter(seen) == Counter(want)

    difference = entry.get("observed_difference")
    assert difference is None or name in _AVG_ORDER, name
    if difference is not None and not agree(False):
        masked = [cell.columns.index(column) for column in difference["columns"]]
        assert all(kinds[i] == "Float" for i in masked), name
        assert agree(False, masked), (name, entry["rows"])
        want = _masked(_pg_rows(kinds, wanted, canonical, False), masked)
        allowed = dict(zip(want, difference["candidates"], strict=True))
        assert len(allowed) == len(want), name
        seen = _masked(_pg_rows(kinds, observed, oids, False), masked)
        for row, key in zip(observed, seen, strict=True):
            for i, values in zip(masked, allowed[key], strict=True):
                assert row[i] is None or _typed_value(row[i]) in values, (name, row)
        assert entry["divergences"] == ["AVG_ORDER"], name
        return
    assert agree(False), (name, entry["rows"])
    assert entry["divergences"] == ([] if agree(True) else ["ZERO_SIGN"]), name


def test_each_postgres_replay_binds_the_bytes_it_ran() -> None:
    """A saved PostgreSQL result counts for a cell only while the tree emits
    the PostgreSQL bytes that ran, on the fixture rows the run loaded, and
    while it meets the cell's prewritten oracle under the replay judge:
    types kept, carriers by type OID, rows as a sequence or a bag, and a zero
    sign as the one declared divergence (`ZERO_SIGN`). No database opens."""

    replay = json.loads(POSTGRES_REPLAY.read_text(encoding="utf-8"))
    assert replay["format"] == "pietto.phase78.s03.postgres-replay.v1"
    assert set(replay["fixtures"]) == {entry["fixture"] for entry in replay["entries"]}
    for name, saved in replay["fixtures"].items():
        table, _schema, rows = _FIXTURES[name]
        assert saved["table"] == table, name
        assert len(saved["rows"]) == len(rows), name
        for row, saved_row in zip(rows, saved["rows"]):
            pairs = zip(row, saved_row, strict=True)
            assert all(_loaded(value, item) for value, item in pairs), (name, row)
    subjects = []
    for cell in _LAW_CELLS:
        ((sql, columns),) = _postgres(cell.program).values()
        subjects.append((cell.name, cell, cell.fixture, sql, columns))
    golden = _postgres(SOURCE.read_text(encoding="utf-8"))
    for name, cell in _GOLDEN.items():
        subjects.append(("golden-" + name, cell, "accounts", *golden[name]))
    # One saved run per cell and golden statement, in that order, and no other.
    assert [entry["id"] for entry in replay["entries"]] == [s[0] for s in subjects]
    for entry, (name, cell, fixture, sql, columns) in zip(replay["entries"], subjects):
        assert entry["fixture"] == fixture, name
        digest = hashlib.sha256(sql.encode("utf-8")).hexdigest()
        assert entry["postgres_sql_sha256"] == digest, name
        _pg_judge(name, cell, columns, entry)


# R1's cancelling `avg` cells (route, B2 qualification and replay): the output
# column and the Int field it averages, grouped by `b`.
_AVG_ORDER = {
    "t2-avg-int-cancelling": {"a": "n"},
    "project-t2-avg-int-cancelling": {"a": "n"},
}
# A project contract's SQLite storage kinds and their PostgreSQL counterparts.
_PG_STORAGE = {
    "sqlite_integer": "pg_int8",
    "sqlite_text": "pg_text",
    "sqlite_bool01": "pg_bool",
    "sqlite_real": "pg_float8",
}
# How psycopg 3.3.8 sends an argument of each physical type: type OID,
# format (1 binary) and how its bytes read back. NULL is sent as 0, 0, None.
_PG_SENT: dict[str, tuple[int, int, Callable[[bytes], object]]] = {
    "pg_int8": (20, 1, lambda raw: int.from_bytes(raw, "big", signed=True)),
    "pg_float8": (701, 1, lambda raw: struct.unpack(">d", raw)[0]),
    "pg_text": (0, 0, lambda raw: raw.decode("utf-8")),
    "pg_bool": (16, 1, {b"\x01": True, b"\x00": False}.__getitem__),
}
_PG_SENT_WIDTH = {"pg_int8": 8, "pg_float8": 8, "pg_bool": 1}


def _typed_value(value: object) -> list[str]:
    return [type(value).__name__, repr(value)]


def _order_avgs(values: Sequence[object]) -> list[list[str]]:
    """Each order's left-to-right float8 sum from 0.0 divided by the count,
    as PostgreSQL's float8 `avg` sums in scan order (`float8_accum`)."""

    present = [float(value) for value in values if isinstance(value, int)]
    averages = set()
    for order in permutations(present):
        total = 0.0
        for value in order:
            total += value
        averages.add(total / len(present))
    return [_typed_value(value) for value in sorted(averages)]


def _pg_contract(fixture: str) -> dict[str, Any]:
    """A fixture's PostgreSQL 18.7 contract (R1): its SQLite contract entry
    with each storage and text domain restated for PostgreSQL, in schema
    `public`; selector, names, nullability, ranges and premises unchanged."""

    return _pg_document(_project_source(fixture))


def _pg_join_contract(fixture: str) -> dict[str, Any]:
    """A JOIN fixture's PostgreSQL 18.7 contract (R3): R1's rule on each of
    its two sources."""

    return _pg_document(*_join_sources(fixture))


def _pg_document(*entries: dict[str, Any]) -> dict[str, Any]:
    for entry in entries:
        entry["relation"]["namespace"] = "public"
        for field in entry["fields"]:
            representation = field["representation"]
            storage = representation["storage"]["kind"]
            representation["storage"] = {"kind": _PG_STORAGE[storage]}
            domain = representation["domain"]
            if domain["kind"] == "text":
                assert (domain["encoding"], domain["collation"]) == ("UTF-8", "BINARY")
                domain.update(encoding="UTF8", collation="C")
    settings = (
        ("client_encoding", "UTF8"),
        ("operator_environment", "builtin_only"),
        ("identifier_case", "quoted_exact"),
        ("parameter_protocol", "postgres_extended"),
    )
    return {
        "format": "pietto.emission-contract.v1",
        "target": {"family": "postgres", "release": "18.7"},
        "sources": list(entries),
        "environment": [project_files.statement(*item) for item in settings],
    }


def _pg_sent(kind: str, sent: object) -> object:
    """The argument that one `[oid, format, hex]` sent item carried."""

    assert isinstance(sent, list) and len(sent) == 3, sent
    oid, form, data = sent
    if data is None:
        assert (oid, form) == (0, 0), sent
        return None
    want_oid, want_form, read = _PG_SENT[kind]
    assert (oid, form) == (want_oid, want_form), (kind, sent)
    raw = bytes.fromhex(data)
    assert len(raw) == _PG_SENT_WIDTH.get(kind, len(raw)), (kind, sent)
    return read(raw)


_PgSubject = tuple[_Cell, dict[str, tuple[str, bool]], str, list[Any]]


def _pg_bind(
    replay: dict[str, Any],
    subjects: list[_PgSubject],
    cells: Sequence[_Cell],
    tmp_path: Path,
    contract_of: Callable[[str], dict[str, Any]] = _pg_contract,
    *,
    admitted: Sequence[str] = (),
) -> list[list[Any]]:
    """Binds a saved replay (R1, R2, R3) to the tree: the fixture rows it
    loaded, table by table; then, after `subjects`, each of `cells` that the
    PostgreSQL project pipeline emits over `contract_of` its fixture, with the
    arguments it binds; one saved run per subject, in that order, holding its
    bytes, arguments and sent forms, its rows judged against the prewritten
    oracle. Premise controls (a name holding `-premise-`) and `-nocase`
    variants are SQLite-only premises. Returns each refused cell with its
    blockers' codes and details."""

    assert set(replay["fixtures"]) == {entry["fixture"] for entry in replay["entries"]}
    for name, saved in replay["fixtures"].items():
        if "tables" in saved:
            tables, saved_tables = _JOIN_FIXTURES[name][0], saved["tables"]
        else:
            tables, saved_tables = (_FIXTURES[name],), (saved,)
        for (table, _schema, rows), saved_table in zip(
            tables, saved_tables, strict=True
        ):
            assert saved_table["table"] == table, name
            assert len(saved_table["rows"]) == len(rows), name
            for row, saved_row in zip(rows, saved_table["rows"]):
                pairs = zip(row, saved_row, strict=True)
                assert all(_loaded(value, item) for value, item in pairs), (name, row)
    refused: list[list[Any]] = []
    uncaptured: list[str] = []
    for index, cell in enumerate(cells):
        if "-premise-" in cell.name:
            continue  # SQLite-only premises
        if cell.fixture.endswith("nocase"):
            # Same program and PostgreSQL contract as its base cell.
            base_name = cell.name.removesuffix("-nocase")
            base = next(c for c in cells if c.name == base_name)
            assert cell.program == base.program, cell.name
            assert contract_of(cell.fixture) == contract_of(base.fixture)
            continue
        contract = contract_of(cell.fixture)
        if cell.fixture in replay["fixtures"]:
            # The replays were captured on 18.6, the release accepted then; all else is equal.
            captured = {"family": "postgres", "release": "18.6"}
            saved = replay["fixtures"][cell.fixture]["postgres_contract"]
            assert saved == {**contract, "target": captured}
        program = cell.program.replace('sqlite.table("', 'postgres.table("')
        root = project_files.write(tmp_path / str(index), program, contract, "")
        status, document = _compile(root, "postgres")
        if status != "VERIFIED":
            blockers = [
                [blocker["code"], blocker["subject"]["detail"]]
                for blocker in document["blockers"]
            ]
            refused.append([cell.name, blockers])
            continue
        bound: dict[int, list[Any]] = {}
        for use in document["parameter_uses"]:
            assert cell.arguments is not None
            argument = cell.arguments[use["owner"]["parameter"]]
            item = [
                use["physical_type"],
                _typed_value(argument) if argument is not None else None,
            ]
            assert bound.setdefault(use["server_index"], item) == item, cell.name
        assert sorted(bound) == list(range(1, len(bound) + 1)), cell.name
        columns = {
            column["label"]: (column["logical_type"]["name"], False)
            for column in document["columns"]
        }
        sql = document["sql"]
        if cell.name in admitted:
            # A historical refusal has no PostgreSQL execution to replay.
            # Check the newly emitted shape without crediting it with an old run.
            assert sql and tuple(columns) == cell.columns, cell.name
            uncaptured.append(cell.name)
            continue
        subjects.append((cell, columns, sql, [bound[i] for i in sorted(bound)]))
    assert uncaptured == list(admitted)
    # One saved run per emitted cell, in that order, and no other.
    assert [entry["id"] for entry in replay["entries"]] == [s[0].name for s in subjects]
    for entry, (cell, columns, sql, parameters) in zip(replay["entries"], subjects):
        name = cell.name
        assert entry["fixture"] == cell.fixture, name
        digest = hashlib.sha256(sql.encode("utf-8")).hexdigest()
        assert entry["postgres_sql_sha256"] == digest, name
        assert entry["parameters"] == parameters, name
        sent = entry["sent"]
        assert len(sent) == len(parameters), name
        for (kind, value), item in zip(parameters, sent, strict=True):
            argument = _pg_sent(kind, item)
            assert (None if argument is None else _typed_value(argument)) == value, name
        assert ("observed_difference" in entry) == (name in _AVG_ORDER), name
        if name in _AVG_ORDER:
            difference = entry["observed_difference"]
            assert difference["kind"] == "AVG_ORDER", name
            assert difference["columns"] == list(_AVG_ORDER[name]), name
            key = cell.columns.index("b")
            candidates = []
            for row in cell.rows:
                options = []
                for column, field in _AVG_ORDER[name].items():
                    values = _values(cell.fixture, field, row[key])
                    options.append(_order_avgs(values))
                    oracle = row[cell.columns.index(column)]
                    assert _typed_value(oracle) in options[-1], name
                candidates.append(options)
            assert difference["candidates"] == candidates, name
        _pg_judge(name, cell, columns, entry)
    return refused


def test_each_r1_postgres_replay_binds_the_bytes_it_ran(tmp_path: Path) -> None:
    """R1's saved PostgreSQL result counts for a T2 or project cell only while
    the tree emits the bytes and arguments that ran, over the fixture rows and
    the PostgreSQL contract the run loaded, while each argument was sent in
    its physical type's form, and while it meets the cell's prewritten oracle
    under the replay judge. Previously refused Bool cells now emit and
    have no saved run. No database opens."""

    replay = json.loads(POSTGRES_REPLAY_R1.read_text(encoding="utf-8"))
    assert replay["format"] == "pietto.phase78.b2-r1.postgres-replay.v1"
    subjects: list[_PgSubject] = []
    for cell in _T2_CELLS:
        ((sql, columns),) = _postgres(cell.program).values()
        subjects.append((cell, columns, sql, []))
    admitted = [name for name, _codes in replay["postgres_refused"]]
    assert not _pg_bind(replay, subjects, _PROJECT_CELLS, tmp_path, admitted=admitted)


def test_each_r2_postgres_replay_binds_the_bytes_it_ran(tmp_path: Path) -> None:
    """R2's saved PostgreSQL result counts for an S14 or S15 cell only under
    R1's rule: the bytes that ran, over the fixture rows and the PostgreSQL
    contract the run loaded, meeting the cell's prewritten oracle under the
    replay judge, with no declared divergence (no `AVG_ORDER`). Check the
    two historical refusals separately. The minimum now emits, and the
    window still has a blocker. Neither has a saved run. No database opens."""

    replay = json.loads(POSTGRES_REPLAY_R2.read_text(encoding="utf-8"))
    assert replay["format"] == "pietto.phase78.b2-r2.postgres-replay.v1"
    cells = (*_PROJECT_T4_CELLS, *_WINDOW_CELLS)
    literal, window = replay["postgres_refused"]
    minimum = "project-t4-the-minimum-literal"
    assert literal == [minimum, [["PIE-B1002", "literal_unrepresentable"]] * 2]
    name = "project-window-float-arguments-and-an-empty-window"
    assert window == [
        name,
        [["PIE-B1003", "count_argument_type_not_admitted"]],
    ]
    assert _pg_bind(replay, [], cells, tmp_path, admitted=(minimum,)) == [
        [name, [["PIE-B1004", "window_key_missing"]]],
    ]


def test_each_r2_row_number_entry_has_no_peers(
    native: _Native,
    project_emit: _Emit,
) -> None:
    """A saved `row_number` result counts only while no two rows of its window
    tie in the window's order (R2's D4): with `ROW_NUMBER()` read as `RANK()`
    the SQLite statement gives the same rows, so the numbers do not depend on
    how peers are ordered."""

    replay = json.loads(POSTGRES_REPLAY_R2.read_text(encoding="utf-8"))
    cells = {cell.name: cell for cell in (*_PROJECT_T4_CELLS, *_WINDOW_CELLS)}
    checked = []
    for entry in replay["entries"]:
        cell = cells[entry["id"]]
        sql = project_emit(cell)["sql"]
        if "ROW_NUMBER()" not in sql:
            continue
        ranked = sql.replace("ROW_NUMBER() OVER", "RANK() OVER")
        assert "ROW_NUMBER()" not in ranked, cell.name
        checked.append(cell.name)
        if native.qualified:
            numbered, by_rank = (
                _run(cell.fixture, text).rows for text in (sql, ranked)
            )
            assert Counter(numbered) == Counter(by_rank), cell.name
    assert checked
    if native.qualified:
        native.observe("r2_no_peers", checked)


def test_each_r3_postgres_replay_binds_the_bytes_it_ran(tmp_path: Path) -> None:
    """R3's saved PostgreSQL result counts for a JOIN cell, S14's arithmetic
    over joined rows among them, only under R1's rule: the bytes that ran,
    over the two tables and the two-source PostgreSQL contract the run
    loaded, meeting the cell's prewritten oracle under the replay judge, with
    no declared divergence (no `AVG_ORDER`). Previously refused Bool keys
    now emit and have no saved run. No database opens."""

    replay = json.loads(POSTGRES_REPLAY_R3.read_text(encoding="utf-8"))
    assert replay["format"] == "pietto.phase78.b2-r3.postgres-replay.v1"
    admitted = [name for name, _blockers in replay["postgres_refused"]]
    assert not _pg_bind(
        replay, [], _JOIN_CELLS, tmp_path, _pg_join_contract, admitted=admitted
    )


_WIDE = """shape Wide:
    id: Int
    ghost: Int | None

source t: Wide = sqlite.table("t")
source absent: Wide = sqlite.table("absent")

"""
_NO_GHOST = ("OperationalError", 1, "SQLITE_ERROR", "no such column: t.ghost")


@pytest.mark.parametrize(
    ("program", "expected"),
    [
        (_WIDE + "query q:\n    from t\n    select:\n        ghost\n", _NO_GHOST),
        (
            _WIDE
            + "query q:\n    from t\n    where ghost is None\n    select:\n        id\n",
            _NO_GHOST,
        ),
        (
            _WIDE
            + "query q:\n    from t\n    select:\n        id\n    order by:\n        ghost\n",
            _NO_GHOST,
        ),
        (
            _WIDE + "query q:\n    from absent\n    select:\n        id\n",
            ("OperationalError", 1, "SQLITE_ERROR", "no such table: absent"),
        ),
    ],
    ids=("select", "where", "order-by", "table"),
)
def test_a_name_the_database_lacks_fails_the_statement(
    program: str, expected: tuple[str, int, str, str], native: _Native
) -> None:
    sql = _emit(program)
    if not native.qualified:
        return
    with pytest.raises(sqlite3.Error) as caught:
        _run("rows", sql)
    error = caught.value
    observed = (
        type(error).__name__,
        error.sqlite_errorcode,
        error.sqlite_errorname,
        str(error),
    )
    native.observe("native_error", [program, "rows", sql, observed])
    assert observed == expected


@pytest.mark.parametrize(
    ("schema", "insert", "parameters", "expected"),
    [
        # Python's name table has no entry for SQLITE_CONSTRAINT_DATATYPE, so
        # this case judges the code and the text only.
        (
            _SCHEMA,
            "INSERT INTO `t` (`id`, `n`) VALUES (?, ?)",
            (1, "x"),
            (
                "IntegrityError",
                3091,
                None,
                "cannot store TEXT value in INTEGER column t.n",
            ),
        ),
        (
            "CREATE TABLE `r` (`x` REAL NOT NULL) STRICT",
            "INSERT INTO `r` VALUES (?)",
            (math.nan,),
            (
                "IntegrityError",
                1299,
                "SQLITE_CONSTRAINT_NOTNULL",
                "NOT NULL constraint failed: r.x",
            ),
        ),
    ],
    ids=("strict-text-into-integer", "nan-into-not-null-real"),
)
def test_the_fixture_premises_are_enforced_natively(
    schema: str,
    insert: str,
    parameters: tuple[object, ...],
    expected: tuple[str, int, str | None, str],
    native: _Native,
) -> None:
    if not native.qualified:
        return
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(schema)
        with pytest.raises(sqlite3.Error) as caught:
            connection.execute(insert, parameters)
    error = caught.value
    raw = (type(error).__name__, error.sqlite_errorcode, error.sqlite_errorname)
    native.observe(
        "premise_error", [schema, insert, repr(parameters), [*raw, str(error)]]
    )
    name = raw[2] if expected[2] is not None else None
    assert (*raw[:2], name, str(error)) == expected


def test_the_running_build_is_observed(
    native_build: bool, record_property: _RecordProperty
) -> None:
    with closing(sqlite3.connect(":memory:")) as connection:
        observed = _observe(connection)
    record_property(
        "sqlite_build",
        json.dumps(
            {
                "sqlite3.sqlite_version": sqlite3.sqlite_version,
                "sqlite_version()": observed.release,
                "sqlite_source_id()": observed.source_id,
                "compile_options": observed.compile_options,
                "refusal": _refusal(observed),
            }
        ),
    )
    assert observed.release == sqlite3.sqlite_version
    assert (_refusal(observed) is None) is native_build


_FORGED = (
    (replace(QUALIFIED_SQLITE_BUILD, release="3.53.1"), "SQLITE_BUILD_RELEASE"),
    (
        replace(
            QUALIFIED_SQLITE_BUILD,
            source_id=QUALIFIED_SQLITE_BUILD.source_id[:-1] + "8",
        ),
        "SQLITE_BUILD_SOURCE",
    ),
    (
        replace(
            QUALIFIED_SQLITE_BUILD,
            compile_options=tuple(
                "COMPILER=gcc-15.2.0" if option.startswith("COMPILER=") else option
                for option in QUALIFIED_SQLITE_BUILD.compile_options
            ),
        ),
        "SQLITE_BUILD_OPTIONS",
    ),
    (
        replace(
            QUALIFIED_SQLITE_BUILD,
            compile_options=(
                *QUALIFIED_SQLITE_BUILD.compile_options,
                "ENABLE_LOAD_EXTENSION",
            ),
        ),
        "SQLITE_BUILD_OPTIONS",
    ),
    (
        replace(
            QUALIFIED_SQLITE_BUILD,
            compile_options=QUALIFIED_SQLITE_BUILD.compile_options[:-1],
        ),
        "SQLITE_BUILD_OPTIONS",
    ),
    (
        replace(
            QUALIFIED_SQLITE_BUILD,
            compile_options=tuple(reversed(QUALIFIED_SQLITE_BUILD.compile_options)),
        ),
        "SQLITE_BUILD_OPTIONS",
    ),
    (
        _Build(
            "3.46.1",
            "2024-08-13 09:16:08 "
            "c9c2ab54ba1f5f46360f1b4f35d849cd3f080e6fc2b6c60e91b16c63f69aalt1",
            ("COMPILER=gcc-15.2.0", "ENABLE_LOAD_EXTENSION"),
        ),
        "SQLITE_BUILD_RELEASE",
    ),
)


@pytest.mark.parametrize(("forged", "category"), _FORGED)
def test_a_forged_build_is_refused_in_every_class(
    forged: _Build, category: str
) -> None:
    assert _refusal(forged) == category
    assert _qualified(forged, "hosted-refusal") is False
    with pytest.raises(
        pytest.skip.Exception, match=f"^PIETTO_NOT_RUN sqlite-native {category}$"
    ):
        _qualified(forged, "report")
    with pytest.raises(
        pytest.fail.Exception, match=f"^PIETTO_SQLITE_REQUIRED {category}$"
    ):
        _qualified(forged, "qualified")
    for declared in SQLITE_CLASSES:
        assert _qualified(QUALIFIED_SQLITE_BUILD, declared) is True


@pytest.mark.parametrize(
    ("environ", "option", "expected"),
    [
        ({}, None, "report"),
        ({"GITHUB_ACTIONS": "true"}, None, "hosted-refusal"),
        ({"GITHUB_ACTIONS": "true"}, "qualified", "qualified"),
        ({SQLITE_CLASS_VARIABLE: "qualified"}, None, "qualified"),
        ({SQLITE_CLASS_VARIABLE: "report"}, "report", "report"),
        # The job store's storage class is not this class.
        ({"PIETTO_STORAGE_CLASS": "qualified"}, None, "report"),
        ({"PIETTO_STORAGE_CLASS": "hosted-refusal"}, None, "report"),
    ],
)
def test_the_sqlite_class_is_declared_or_defaulted(
    environ: dict[str, str], option: str | None, expected: str
) -> None:
    assert _sqlite_class(environ, option) == expected


@pytest.mark.parametrize(
    ("environ", "option", "code"),
    [
        (
            {SQLITE_CLASS_VARIABLE: "report"},
            "qualified",
            "PIETTO_SQLITE_CLASS_CONFLICT",
        ),
        ({SQLITE_CLASS_VARIABLE: "QUALIFIED"}, None, "PIETTO_SQLITE_CLASS_UNKNOWN"),
        ({SQLITE_CLASS_VARIABLE: ""}, None, "PIETTO_SQLITE_CLASS_UNKNOWN"),
    ],
)
def test_a_conflicting_or_unknown_sqlite_class_fails_closed(
    environ: dict[str, str], option: str | None, code: str
) -> None:
    with pytest.raises(ValueError, match=f"^{code}$"):
        _sqlite_class(environ, option)


def _cell(name: str) -> _Cell:
    (cell,) = (cell for cell in _CELLS if cell.name == name)
    return cell


def test_the_judge_fails_every_fabricated_fail_open_shape() -> None:
    bag = _cell("select-multiplicity")
    order = _cell("order-text-asc")
    typed = _cell("select-literals")
    sql = "SELECT fabricated"

    def record(
        cell: _Cell, rows: tuple[tuple[object, ...], ...] | None = None
    ) -> _Record:
        return _Record(sql, cell.columns, cell.rows if rows is None else rows)

    for cell in (bag, order, typed):
        _judge(cell, sql, record(cell))
    _judge(bag, sql, record(bag, tuple(reversed(bag.rows))))

    literal = typed.rows[0]
    fabricated = [
        (bag, None),
        (bag, (sql, bag.columns, bag.rows)),
        (bag, replace(record(bag), sql=sql + " ")),
        (bag, replace(record(bag), columns=("n", "other"))),
        (bag, replace(record(bag), columns=("n",))),
        (bag, record(bag, ())),
        (bag, record(bag, bag.rows[1:])),
        (bag, record(bag, bag.rows + bag.rows[:1])),
        (bag, record(bag, tuple(dict.fromkeys(bag.rows)))),
        (bag, record(bag, tuple(row + (None,) for row in bag.rows))),
        (bag, replace(record(bag), rows=list(bag.rows))),
        (bag, record(bag, ((None, "a"), *bag.rows[1:]))),
        (
            bag,
            record(
                bag, ((INT_MIN, "a"), (INT_MAX, "A"), (0, "e\u0301"), *bag.rows[3:])
            ),
        ),
        (order, record(order, (order.rows[1], order.rows[0], *order.rows[2:]))),
        (order, record(order, order.rows[:-1])),
        (typed, record(typed, ((True, *literal[1:]),))),
        (typed, record(typed, ((1.0, *literal[1:]),))),
        (typed, record(typed, ((*literal[:4], -0.0, *literal[5:]),))),
        (typed, record(typed, ((*literal[:7], True, literal[8]),))),
        (typed, record(typed, ((*literal[:2], False, *literal[3:]),))),
    ]
    for cell, output in fabricated:
        with pytest.raises(AssertionError):
            _judge(cell, sql, output)

    bound = (7, -0.0)
    _judge(bag, sql, replace(record(bag), parameters=bound), bound)
    for parameters in ((), (7,), (7, 0.0), (7.0, -0.0), (7, -0.0, None), [7, -0.0]):
        with pytest.raises(AssertionError):
            _judge(bag, sql, replace(record(bag), parameters=parameters), bound)


def _python_ids(cell: _Cell) -> tuple[tuple[object, ...], ...] | None:
    """The ids a bare Bool field, one comparison or one NULL test keeps by
    Python's operators; None for a compound condition."""

    assert cell.condition is not None
    columns = _FIXTURE_COLUMNS[cell.fixture]
    match = re.fullmatch(
        r'(\w+)(?: (==|!=|<=|>=|<|>) ("[^"]*"|\S+)| (is None|is not None))?',
        cell.condition,
    )
    if match is None:
        return None
    field, spelling, right, test = match.groups()
    kept = []
    for row in _FIXTURES[cell.fixture][2]:
        value = _python_value(field, row[columns.index(field)])
        if test is not None:
            truth = _python_truth(value, test, None)
        elif spelling is None:
            truth = value
        elif right in columns:
            truth = _python_truth(
                value, spelling, _python_value(right, row[columns.index(right)])
            )
        else:
            truth = _python_truth(value, spelling, ast.literal_eval(right))
        if truth is True:
            kept.append(row[0])
    return _ids(*kept)


def test_each_single_where_oracle_agrees_with_python() -> None:
    """No SQLite: a prewritten `where` oracle of one comparison, NULL test or
    bare Bool field keeps exactly the rows Python's operators keep."""

    for cell in _LAW_CELLS:
        if cell.condition is None:
            continue
        expected = _python_ids(cell)
        if expected is None:
            assert re.search(r"\b(and|or|not)\b", cell.condition), cell.name
            continue
        assert Counter(cell.rows) == Counter(expected), cell.name


_SECTION = re.compile(r"\n(FROM|WHERE|GROUP BY|HAVING|ORDER BY|LIMIT)\b")
_TEXT_LITERAL = re.compile(r"'(?:[^']|'')*'")
_AGGREGATE = re.compile(
    r"\b(COUNT|MIN|MAX|AVG)\((DISTINCT |CAST\()?(\*|`t`\.`(\w+)`)(?: AS REAL\))?\)"
)
_COLUMN = re.compile(r"`t`\.`(\w+)`")
_FLOAT = re.compile(r"(?<![\w.`])\d+(?:\.\d+(?:e[+-]\d+)?|e[+-]\d+)(?![\w.`])")
_INT = re.compile(r"(?<![\w.`])\d+(?![\w.`])")
# `@<type>` stands for an aggregate of that result type.
_OPERAND = r"`t`\.`\w+`|@\w+|'\?'|\d+(?:\.\d+)?(?:e[+-]\d+)?"
_COMPARISON = re.compile(rf"({_OPERAND}) (<>|<=|>=|=|<|>) ({_OPERAND})")
_NULL_TEST = re.compile(r"(`t`\.`\w+`) (IS NOT NULL|IS NULL)")


def _aggregate_form(match: re.Match[str]) -> tuple[str, str]:
    """An aggregate's form, its name and argument type, and its result type."""

    function, prefix, _argument, column = match.groups()
    name = "count_distinct" if prefix == "DISTINCT " else function.lower()
    assert (name == "avg") is (prefix == "CAST("), match[0]
    argument = _COLUMN_TYPES[column] if column else "*"
    result = {"count": "Int", "count_distinct": "Int", "avg": "Float"}.get(name)
    return f"{name} {argument}", result or argument


def _operand_type(operand: str) -> str:
    if operand.startswith("@"):
        return operand[1:]
    column = _COLUMN.fullmatch(operand)
    if column is not None:
        return _COLUMN_TYPES[column[1]]
    if operand == "'?'":
        return "Text"
    return "Float" if _FLOAT.fullmatch(operand) else "Int"


def _forms(sql: str) -> set[str]:
    """The forms one statement uses, read from its bytes: each comparison,
    NULL test, connective and order direction with its clause and type."""

    parts = _SECTION.split(_TEXT_LITERAL.sub("'?'", sql))
    clauses = {"SELECT": parts[0], **dict(zip(parts[1::2], parts[2::2]))}
    forms = {"limit"} if "LIMIT" in clauses else set()
    if re.match(r"\s*SELECT\s+DISTINCT\b", sql):
        forms.add("distinct")
    for clause, text in clauses.items():
        name = clause.lower()
        forms.update(re.findall(r"\b(?:BETWEEN|NOT IN|IN)\b", text))
        for match in _AGGREGATE.finditer(text):
            forms.add(_aggregate_form(match)[0])
            if clause in ("ORDER BY", "HAVING"):
                forms.add(f"{name} aggregate")
        for column in _COLUMN.findall(_AGGREGATE.sub("", text)):
            forms.add(f"{name} {_COLUMN_TYPES[column]}")
        if clause == "ORDER BY":
            for column, direction in _ORDER_KEY.findall(text):
                forms.add(f"order by {_COLUMN_TYPES[column]} {direction}")
        if clause not in ("SELECT", "WHERE", "HAVING"):
            continue
        # shortcut: a Bool literal is 1 or 0 in the bytes, so each counts as
        # literal Int too outside HAVING, and only one compared with a Bool
        # operand counts as literal Bool; read the IR if the guards must
        # tell them apart.
        for literal, pattern in (("Float", _FLOAT), ("Int", _INT)):
            if clause != "HAVING" and pattern.search(
                _FLOAT.sub("", text) if literal == "Int" else text
            ):
                forms.add(f"literal {literal}")
        if "'?'" in text:
            forms.add("literal Text")
        typed = _AGGREGATE.sub(lambda match: "@" + _aggregate_form(match)[1], text)
        for left, comparison, right in _COMPARISON.findall(typed):
            kinds = {_operand_type(left), _operand_type(right)}
            if kinds == {"Bool", "Int"} and {left, right} & {"0", "1"}:
                kinds = {"Bool"}  # a Bool literal is written 1 or 0
                forms.add("literal Bool")
            assert len(kinds) == 1, sql
            forms.add(f"{name} {kinds.pop()} {comparison}")
        for operand, test in _NULL_TEST.findall(text):
            forms.add(f"{name} {_operand_type(operand)} {test}")
        for connective in re.findall(r"\b(AND|OR)\b", text):
            forms.add(f"{name} Bool {connective}")
        if re.search(r"\bNOT (?!NULL)", text):
            forms.add(f"{name} Bool NOT")
    return forms


# The emitter's own vocabulary, so a new value type, operator, connective,
# aggregate or direction needs a native cell before it can ship. Each
# comparison and NULL test is required per clause and value type, not once.
_ORDER_KEY = re.compile(r"`t`\.`(\w+)` (" + "|".join(map(re.escape, _DIRECTIONS)) + ")")
_REQUIRED_FORMS = {
    "distinct",
    "BETWEEN",
    "IN",
    "NOT IN",
    *(
        f"{clause} {kind}"
        for clause in ("select", "where", "group by", "order by")
        for kind in _KINDS
    ),
    *(f"count {kind}" for kind in ("*", *_KINDS)),
    *(f"{function.lower()} {kind}" for function in _EXTREMA for kind in _EXTREMA_TYPES),
    *(f"count_distinct {kind}" for kind in _DISTINCT_TYPES),
    "avg Int",
    "order by aggregate",
    "having aggregate",
    *(f"having {kind} {test}" for kind in _KINDS for test in _COMPARISONS.values()),
    *(f"having Bool {connective}" for connective in _CONNECTIVES),
    "limit",
    *(f"literal {kind}" for kind in _KINDS),
    *(
        f"{clause} {kind} {test}"
        for clause in ("select", "where")
        for kind in _KINDS
        for test in (
            *_COMPARISONS.values(),
            "IS NULL",
            "IS NOT NULL",
        )
    ),
    *(
        f"{clause} Bool {connective}"
        for clause in ("select", "where")
        for connective in (*_CONNECTIVES, "NOT")
    ),
    *(f"order by {kind} {direction}" for kind in _KINDS for direction in _DIRECTIONS),
}


def _missing_forms(cells: Sequence[_Cell]) -> set[str]:
    forms = set().union(*(_forms(_emit(cell.program)) for cell in cells))
    return _REQUIRED_FORMS - forms


_STORAGE_KINDS = {storage: kind for kind, storage in _STORAGES.items()}
_AGGREGATE_RESULTS = {"count": "Int", "count_distinct": "Int", "avg": "Float"}


def _project_forms(document: dict[str, Any]) -> set[str]:
    """The forms one verified project statement uses, read back from its SQL
    bytes: each column, parameter, literal, comparison, NULL test,
    connective, aggregate and key with its clause and type. A `1` or `0` is a
    Bool literal where a Bool reads it. It asserts that `COLLATE BINARY` is
    written exactly at each `Text` comparison and key, or for a comparison at
    the column that decides it, in the SELECT around its table."""

    statement = _Statement(document["sql"])
    parameters = {
        use["server_index"]: _STORAGE_KINDS[use["physical_type"]]
        for use in document["parameter_uses"]
    }
    forms = {"limit"} if statement.limit is not None else set()
    if statement.binary:
        forms.add("collated input")

    def kind(node: _Node, hint: str | None = None) -> str:
        tag = node[0]
        if tag in ("cmp", "isnull", "logic", "not", "list"):
            return "Bool"
        if tag in ("arith", "neg", "abs"):
            return "Int"
        if tag in ("aggregate", "window"):
            return _AGGREGATE_RESULTS.get(node[1]) or kind(node[2])
        if tag == "zero":
            assert kind(node[1]) == "Float", node
            return "Float"
        if tag == "column":
            return _TABLE_TYPES[statement.tables[node[1]]][node[2]]
        if tag == "parameter":
            return parameters[node[1]]
        assert tag == "literal", node
        if node[1].startswith("'"):
            return "Text"
        if re.search(r"[.eE]", node[1]):
            return "Float"
        return "Bool" if hint == "Bool" else "Int"

    def window(node: _Node) -> None:
        _tag, function, argument, partition, order, frame = node
        written = "" if argument is None else f" {kind(argument)}"
        if function == "count" and argument is None:
            written = " *"
        forms.add(f"window {function}{written}")
        for name, keys in (("partition", partition), ("order", order)):
            for value, collate, direction in keys:
                assert collate is (kind(value) == "Text"), statement.sql
                written = f" {direction}" if direction else ""
                forms.add(f"window {name} {kind(value)}{written}")
        if frame is not None:
            unit, start, end = frame
            forms.add(f"window frame {unit}")
            forms.add(f"window frame start {start}")
            forms.add(f"window frame end {end}")
            if function == "sum":
                forms.add(f"window sum frame {unit} {end}")

    def merges(node: _Node) -> bool:
        """A Float that stands for rows that compare equal, but for a DISTINCT."""
        extreme = node[0] in ("aggregate", "window") and node[1] in ("min", "max")
        key = node[0] == "column" and node in [key[0] for key in statement.group_by]
        return (extreme or key) and kind(node) == "Float"

    def walk(node: _Node, clause: str, hint: str | None = None) -> None:
        tag = node[0]
        if tag == "zero":
            node = node[1]
            tag = node[0]
            assert clause == "select" and (statement.distinct or merges(node)), node
            forms.add("one zero")
        else:
            assert clause != "select" or not merges(node), statement.sql
        if tag == "window":
            window(node)
        elif tag == "aggregate":
            _tag, function, argument, collate = node
            written = "*" if argument is None else kind(argument)
            assert collate is (function == "count_distinct" and written == "Text"), node
            forms.add(f"{function} {written}")
            if clause == "having":
                forms.add("having aggregate")
            if argument is not None and argument[0] in ("arith", "neg", "abs"):
                forms.add(f"{function} Int arithmetic")
                walk(argument, "aggregate")
        elif tag == "literal":
            forms.add(f"literal {kind(node, hint)}")
        elif tag == "parameter":
            forms.add(f"{clause} parameter {kind(node)}")
        elif tag == "column":
            forms.add(f"{clause} {kind(node)}")
        elif tag == "list":
            _tag, operator, value, items, _collate = node
            expected = kind(value)
            assert statement.by_bytes(node) is (expected == "Text"), node
            forms.add(f"{expected} {operator}")
            walk(value, clause)
            for item in items:
                if item != ("literal", "NULL"):
                    assert kind(item, expected) == expected, node
                    walk(item, clause, expected)
        elif tag == "cmp":
            _tag, operator, left, right, _collate = node
            types = (kind(left, kind(right)), kind(right, kind(left)))
            assert types[0] == types[1], node
            assert statement.by_bytes(node) is (types[0] == "Text"), node
            forms.add(f"{clause} {types[0]} {operator}")
            walk(left, clause, types[0])
            walk(right, clause, types[0])
        elif tag == "isnull":
            test = "IS NOT NULL" if node[2] else "IS NULL"
            forms.add(f"{clause} {kind(node[1])} {test}")
            walk(node[1], clause)
        elif tag in ("logic", "arith"):
            forms.add(f"{clause} {kind(node)} {node[1]}")
            walk(node[2], clause, kind(node))
            walk(node[3], clause, kind(node))
        else:
            written = {"not": "Bool NOT", "neg": "Int unary -", "abs": "Int ABS"}[tag]
            forms.add(f"{clause} {written}")
            if tag == "neg" and node[1] == ("literal", str(2**63)):
                forms.add("literal Int minimum")
            walk(node[1], clause, kind(node))

    labels = [column["logical_type"]["name"] for column in document["columns"]]
    for value, label in zip(statement.results, labels, strict=True):
        if statement.distinct:
            value, collate = statement.collated(value)
            assert kind(value) == label and collate is (label == "Text"), statement.sql
            assert (value[0] == "zero") is (label == "Float"), statement.sql
            forms.add(f"distinct {label}")
        walk(value, "select", label)
    for clause, condition in (("where", statement.where), ("having", statement.having)):
        if condition is not None:
            walk(condition, clause, "Bool")
    for clause, keys in (
        ("group by", statement.group_by),
        ("order by", statement.order_by),
    ):
        for value, collate, direction in keys:
            walk(value, clause)
            if value[0] == "aggregate":
                assert not collate, statement.sql
                forms.add(f"{clause} aggregate")
                continue
            assert collate is (kind(value) == "Text"), statement.sql
            if direction is not None:
                forms.add(f"{clause} {kind(value)} {direction}")
    return forms


# The adapter's own vocabulary (PL.47): its value types, operators,
# connectives, aggregate functions and key directions, and a query parameter
# of each type in `select`, `where` and `having`, each per clause and type;
# HAVING has no `not` or null test, which `check` refuses there (PIE-S2327).
_PROJECT_FORMS = {
    "one zero",
    *(f"distinct {kind}" for kind in _KINDS),
    *(f"{kind} {test}" for kind in _KINDS for test in ("IN", "NOT IN", "BETWEEN")),
    *(
        f"{clause} {kind}"
        for clause in ("select", "where", "group by", "order by")
        for kind in _KINDS
    ),
    *(
        f"{clause} parameter {kind}"
        for clause in ("select", "where", "having")
        for kind in _KINDS
    ),
    *(f"count {kind}" for kind in ("*", *_KINDS)),
    # Rule 10 admits each other aggregate over the field types it reads.
    *(
        f"{function} {kind}"
        for function, kinds in _ARGUMENTS.items()
        for kind in sorted(kinds)
    ),
    "order by aggregate",
    "having aggregate",
    "collated input",
    *(f"having {kind} {test}" for kind in _KINDS for test in _COMPARISONS.values()),
    *(f"having Bool {connective}" for connective in _CONNECTIVES),
    "limit",
    *(f"literal {kind}" for kind in _KINDS),
    *(
        f"{clause} {kind} {test}"
        for clause in ("select", "where")
        for kind in _KINDS
        for test in (*_COMPARISONS.values(), "IS NULL", "IS NOT NULL")
    ),
    *(
        f"{clause} Bool {connective}"
        for clause in ("select", "where")
        for connective in (*_CONNECTIVES, "NOT")
    ),
    *(f"order by {kind} {direction}" for kind in _KINDS for direction in _DIRECTIONS),
    "order by Int ASC",
    # S14: range-proved `Int` arithmetic in `select` and `where` and in the
    # argument of `avg` and `sum`, which `check` refuses `abs` in (PIE-S2315),
    # and the minimum written as one signed literal.
    *(
        f"{clause} Int {operator}"
        for clause in ("select", "where")
        for operator in (*_ARITHMETIC_OPERATORS, "unary -", "ABS")
    ),
    *(f"aggregate Int {operator}" for operator in (*_ARITHMETIC_OPERATORS, "unary -")),
    *(f"{function} Int arithmetic" for function in ("avg", "sum")),
    "literal Int minimum",
    # Windows: each function over each type it reads, each key type and
    # direction, each frame unit and bound kind, and `sum` over each unit of
    # the monotone frames.
    *(f"window {function}" for function in _RANKING),
    "window count *",
    *(
        f"window {function} {kind}"
        for function, kinds in _WINDOW_ARGUMENTS.items()
        for kind in sorted(kinds)
    ),
    *(f"window partition {kind}" for kind in _KINDS),
    *(
        f"window order {kind} {direction}"
        for kind in _KINDS
        for direction in _DIRECTIONS
    ),
    *(f"window frame {unit}" for unit in _UNITS.values()),
    *(
        f"window frame {side} {kind}"
        for side, excluded in (
            ("start", "unbounded_following"),
            ("end", "unbounded_preceding"),
        )
        for kind in _BOUNDS.values()
        if kind != excluded
    ),
    *(
        f"window sum frame {unit} {end}"
        for unit in _UNITS.values()
        for end in ("current_row", "unbounded_following")
    ),
}


def test_every_emitted_form_has_a_native_cell(
    project_emit: _Emit,
) -> None:
    assert _missing_forms((*_LAW_CELLS, *_T2_CELLS, *_FILE_PREDICATES)) == set()
    cells = (
        *_PROJECT_LAW_CELLS,
        *_PROJECT_T4_CELLS,
        *_WINDOW_CELLS,
        *_PROJECT_PREDICATES,
        *_NUMERIC_AGGREGATES,
    )
    documents = [project_emit(cell) for cell in cells]
    assert _PROJECT_FORMS - set().union(*map(_project_forms, documents)) == set()
    # A comparison of texts that has a collation from neither place is none of them.
    for document in documents:
        select, inner, rest = document["sql"].partition(" FROM (SELECT ")
        bare = select + inner + re.sub(r" COLLATE BINARY AS `\w+`", "", rest)
        if inner:
            with pytest.raises(AssertionError, match=r"\('(cmp|list)', "):
                _project_forms(document | {"sql": bare})
    for cell in _ALIASED_CELLS:
        statement = _Statement(project_emit(cell)["sql"])
        assert set(statement.tables.values()) == {_ALIASED_TABLE}
        assert {name for _alias, name in statement.columns} <= set(_ALIASED_COLUMNS)
    cells = (
        *_CELLS,
        *_PROJECT_CELLS,
        *_PARAMETER_PLACES,
        *_PROJECT_T4_CELLS,
        *_WINDOW_CELLS,
        *_PROJECT_PREDICATES,
        *_PROJECT_SCALARS,
        *_PROJECT_EXPRESSIONS,
        _NUMERIC_SCALARS,
        *_NUMERIC_AGGREGATES,
        *_FLOAT_CELLS,
        *_INT_CELLS,
        *_PROJECT_JOINS,
        _VALUE_WINDOWS,
    )
    names = [cell.name for cell in cells]
    assert len(names) == len(set(names))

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
from decimal import Decimal
from itertools import permutations
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

import pytest

import _pietto_cli_public as cli
import _pietto_ir_bag_null_oracle as oracle
import _pietto_sql_sqlite as project_files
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
_DIRECTIONS = ("ASC NULLS LAST", "DESC NULLS FIRST")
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
# `_FLOAT_CELLS` run the checked `avg` and `sum` of a `Float`, whose SQL the census
# does not read.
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


_LITERALS = (
    "id",
    "big = 9223372036854775807",
    "zero = 0",
    "half = 1.5",
    "nought = 0.0",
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
    _order("order-int-desc", ("n desc", "id"), 4, 8, 2, 5, 6, 7, 9, 3, 1),
    _order("order-text-asc", ("s", "id"), 9, 2, 1, 4, 3, 6, 7, 8, 5),
    _order("order-text-desc", ("s desc", "id"), 5, 8, 6, 7, 3, 4, 1, 2, 9),
    _order("order-bool-asc", ("b", "id"), 2, 5, 9, 1, 4, 6, 7, 3, 8),
    _order("order-bool-desc", ("b desc", "id"), 3, 8, 1, 4, 6, 7, 2, 5, 9),
    _order("order-float-asc", ("x", "id"), 1, 3, 4, 9, 6, 7, 2, 5, 8),
    _order("order-float-desc", ("x desc", "id"), 5, 8, 2, 6, 7, 9, 3, 4, 1),
    _order("order-two-keys", ("b", "x desc", "id"), 5, 2, 9, 6, 7, 4, 1, 8, 3),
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
        _q(_b("select", "id"), _b("order by", "x desc", "id"), "limit 1"),
        ("id",),
        _ids(5),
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
            ("\U0001f600", None),
            (None, None),
            ("A", 1e300),
            ("\u4e2d", 2.5),
            ("", 1.0),
            ("e\u0301", 0.0),
            ("\u00e9", 0.0),
            ("a", -0.5),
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
        ((None, 2), (1, 4), (0, 3)),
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
            _b("order by", "c desc"),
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
        ((1, INT_MAX, 3), (0, 5, 2), (None, None, 0)),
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
        ((None,),),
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
            (1, 9, 6, 9),
            (2, 3, 2, 3),
            (3, 8, 5, 8),
            (4, 1, 1, 1),
            (5, 4, 3, 4),
            (6, 4, 3, 5),
            (7, 4, 3, 6),
            (8, 1, 1, 2),
            (9, 7, 4, 7),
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
            (2, 2, 2, 1, 2, 1),
            (3, 1, 2, 1, 5, 1),
            (4, 2, 2, 1, 4, 1),
            (5, 3, 1, 1, 9, 1),
            (6, 3, 1, 2, 6, 2),
            (7, 3, 1, 2, 6, 2),
            (8, 2, 1, 1, 8, 1),
            (9, 1, 3, 1, 1, 1),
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
            (2, 3, 1, INT_MIN),
            (3, 6, INT_MIN, INT_MIN),
            (4, 7, INT_MIN, INT_MIN),
            (5, 3, 1, INT_MIN),
            (6, 7, INT_MIN, INT_MIN),
            (7, 7, INT_MIN, INT_MIN),
            (8, 6, INT_MIN, INT_MIN),
            (9, 3, 1, INT_MIN),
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
            (4, 2, 1, 2),
            (5, 0, 0, 1),
            (6, 2, 0, 2),
            (7, 2, 1, 2),
            (8, 0, 1, 1),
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
                (7, None, None),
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
        _ids(None, INT_MAX, 7),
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
        (("é|😀|a|e\u0301|中|中|A|",),),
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
                "never = 1.0 / 0.0 if id < 0 else x * 0.0",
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
        ((None, None, 2),),
        False,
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
# A single file tests at run time what a project proves from a range, so the arithmetic,
# `sum` and `avg` cells hold there too, but for the ones that break the declared range.
_FILE_ARITHMETIC = tuple(
    replace(cell, name="file-" + cell.name.removeprefix("project-"), arguments=None)
    for cell in (*_PROJECT_T4_CELLS, *_FLOAT_CELLS)
    if cell.arguments == ()
    and "premise" not in cell.name
    and _W not in cell.program
    and " for o in t)" not in cell.program  # a relation `any(...)`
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


# Of each form, the most steps that are emitted: a longer statement would pass a limit of
# SQLite's parser or its expression levels, of which the last one fills the WHERE with the JOIN
# conditions and the tests of the keys.
_LONGEST: dict[str, tuple[Callable[[int], str], int]] = {
    "ranges": (
        lambda n: _nested("n", "1 + (1 if n <= n <= {} else 0)", n),
        124,
    ),
    "guards": (lambda n: _nested("b", "x / x > 0.1 and ({})", n), 354),
    "keys": (_sum_with_key_tests, 317),
    "project keys": (_joined_with_key_tests, 474),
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
        statements.append(_emit(program(longest)))
        refused = _cli(
            "emit-sql", "--dialect", "sqlite", program=program(longest + 1), code=1
        )
        assert [item["code"] for item in refused["diagnostics"]] == ["PIE-B1000"], name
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
        rows=((5, 1), (6, 2), (3, 3), (1, 4), (2, 5), (4, 6)),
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
    sql = _verified(cell.name, root)["sql"]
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
# ("abs", operand), ("aggregate", function, argument, collate) and
# ("window", function, argument, partition keys, order keys, frame); a key is
# (value, collate, descending) and a frame (unit, start, end).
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
        self.order_by = self.items(self.key) if self.clause("ORDER", "BY") else ()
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
        self.name()  # the schema
        self.expect(".")
        table = self.name()
        self.expect("AS")
        self.tables[self.name()] = table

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

    def key(self) -> tuple[_Node, bool, bool | None]:
        value, collate = self.collated(self.expression())
        descending = None
        if self.take("ASC"):
            self.clause("NULLS", "LAST")
            descending = False
        elif self.take("DESC"):
            self.clause("NULLS", "FIRST")
            descending = True
        return value, collate, descending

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
        if operator in _ARITHMETIC_OPERATORS:
            return ("arith", operator, left, right)
        (left, by_left), (right, by_right) = map(self.collated, (left, right))
        return ("cmp", operator, left, right, by_left or by_right)

    def unary(self) -> _Node:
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
                assert len(kinds) == 1 and node[4] is (kinds == {"Text"}), node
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
    in the other, so a mixed range stays refused. A sum of arithmetic (S14)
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


_ZERO_DIVISOR = "1.0 / 0.0 if any(o.id == t.id for o in t) else 1.0"


@pytest.mark.parametrize(
    ("value", "fixture"),
    [
        ("n + 1", "arith-broken"),
        ("n - 1", "arith-broken"),
        ("n * n", "arith-square-broken"),
        ("-n", "arith-broken"),
        ("abs(n)", "arith-broken"),
        ("9223372036854775807 + n if n > 0 else 0", "rows"),
        ("n > 0 and n + 1 > 0", "rows"),
        ("n + 1 > 0 and n < 0", "rows"),
        ("(n + 1) * 0", "arith-broken"),
        ("coalesce(n - 1, 0)", "arith-broken"),
        ("sum(n)", "sum-over"),
        ("sum(n)", "sum-under"),
        ("sum(n * n)", "arith-square-over"),
        ("sum(n + 1)", "arith-broken"),
        ("max(n * n)", "arith-square-broken"),
        ("sum(i.n for i in group if i.b)", "sum-over"),
    ],
)
def test_an_int_result_outside_signed_64_bits_fails_in_a_single_file(
    value: str, fixture: str, native: _Native
) -> None:
    """SQLite answers a REAL for the operations and fails its own `sum` only by the order of
    the rows. The emitted SQL fails wherever the exact result leaves signed 64 bits."""

    sql = _emit(_q(f"select v = {value}"))
    if not native.qualified:
        return
    with pytest.raises(sqlite3.OperationalError) as failed:
        _run(fixture, sql)
    native.observe("int_failure", [value, fixture, sql, str(failed.value)])
    assert (failed.value.sqlite_errorname, str(failed.value)) == _OVERFLOW[2:]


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
    if _W not in value and " for o in t)" not in value:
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
    """Rule 5c's control: over values of one sign, a frame that starts
    after the current row fails although every frame's exact sum fits, so a
    window `sum` keeps the monotone frames, where every partial sum lies
    between zero and the largest frame's sum."""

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
    (replace(QUALIFIED_SQLITE_BUILD, release="3.53.2"), "SQLITE_BUILD_RELEASE"),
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
    written exactly at each `Text` comparison and key."""

    statement = _Statement(document["sql"])
    parameters = {
        use["server_index"]: _STORAGE_KINDS[use["physical_type"]]
        for use in document["parameter_uses"]
    }
    forms = {"limit"} if statement.limit is not None else set()

    def kind(node: _Node, hint: str | None = None) -> str:
        tag = node[0]
        if tag in ("cmp", "isnull", "logic", "not", "list"):
            return "Bool"
        if tag in ("arith", "neg", "abs"):
            return "Int"
        if tag == "aggregate":
            return _AGGREGATE_RESULTS.get(node[1]) or kind(node[2])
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
            for value, collate, descending in keys:
                assert collate is (kind(value) == "Text"), statement.sql
                direction = {None: "", False: " asc", True: " desc"}[descending]
                forms.add(f"window {name} {kind(value)}{direction}")
        if frame is not None:
            unit, start, end = frame
            forms.add(f"window frame {unit}")
            forms.add(f"window frame start {start}")
            forms.add(f"window frame end {end}")
            if function == "sum":
                forms.add(f"window sum frame {unit} {end}")

    def walk(node: _Node, clause: str, hint: str | None = None) -> None:
        tag = node[0]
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
            _tag, operator, value, items, collate = node
            expected = kind(value)
            assert collate is (expected == "Text"), node
            forms.add(f"{expected} {operator}")
            walk(value, clause)
            for item in items:
                if item != ("literal", "NULL"):
                    assert kind(item, expected) == expected, node
                    walk(item, clause, expected)
        elif tag == "cmp":
            _tag, operator, left, right, collate = node
            types = (kind(left, kind(right)), kind(right, kind(left)))
            assert types[0] == types[1] and collate is (types[0] == "Text"), node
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
            forms.add(f"distinct {label}")
        walk(value, "select", label)
    for clause, condition in (("where", statement.where), ("having", statement.having)):
        if condition is not None:
            walk(condition, clause, "Bool")
    for clause, keys in (
        ("group by", statement.group_by),
        ("order by", statement.order_by),
    ):
        for value, collate, descending in keys:
            walk(value, clause)
            if value[0] == "aggregate":
                assert not collate, statement.sql
                forms.add(f"{clause} aggregate")
                continue
            assert collate is (kind(value) == "Text"), statement.sql
            if descending is not None:
                direction = "desc" if descending else "asc"
                forms.add(f"{clause} {kind(value)} {direction}")
    return forms


# The adapter's own vocabulary (PL.47): its value types, operators,
# connectives, aggregate functions and key directions, and a query parameter
# of each type in `select`, `where` and `having`, each per clause and type;
# HAVING has no `not` or null test, which `check` refuses there (PIE-S2327).
_PROJECT_FORMS = {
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
    *(
        f"order by {kind} {direction}"
        for kind in _KINDS
        for direction in ("asc", "desc")
    ),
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
        for direction in ("asc", "desc")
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
    documents = (project_emit(cell) for cell in cells)
    assert _PROJECT_FORMS - set().union(*map(_project_forms, documents)) == set()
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
        *_PROJECT_JOINS,
        _VALUE_WINDOWS,
    )
    names = [cell.name for cell in cells]
    assert len(names) == len(set(names))

"""The calendar calls of SQL emission: one table, its rows, each call's program
and Python's own answer for every row.

`tests/test_sql_time_calendar.py` reads the SQL of the forms, and
`tests/test_sql_time_engine_replay.py` judges the rows that a server returned
for them, which `tests/fixtures/time/engine_replay_v1.json` keeps. DuckDB and
SQLite run them in the tests of their routes and `test_sql_sqlite_native.py`."""

from __future__ import annotations

import calendar
from collections.abc import Callable
from datetime import date, datetime, timedelta
from decimal import Decimal
import json
from pathlib import Path
from typing import Any

import _pietto_sql_duckdb as duckdb
import _pietto_sql_emission as probe
import _pietto_sql_sqlite as sqlite
from _pietto_cli_public import emit_sql
from pietto import execution
from pietto.compiler import compile_sql

FIELDS = (
    ("id", "Int", False),
    ("ts", "Timestamp", False),
    ("d", "Date", False),
    ("n", "Int", False),
    ("tn", "Timestamp", True),
    ("dn", "Date", True),
    ("m", "Int", True),
)
FIRST, LAST = date(1000, 1, 1), date(9999, 12, 31)
LAST_TIME = datetime(9999, 12, 31, 23, 59, 59, 499999)

# (ts, d, n, tn, dn, m): both ends of the civil range, month ends in leap and
# common years, both sides of an ISO year, before 1970, and None.
_VALUES: tuple[tuple[Any, ...], ...] = (
    (datetime(1000, 1, 6), date(1000, 1, 6), 0, LAST_TIME, LAST, 0),
    (LAST_TIME, LAST, 0, datetime(1000, 1, 6), date(1000, 1, 6), -1),
    # The half second that only the last day of the range excludes.
    (datetime(9999, 11, 30, 23, 59, 59, 999999), date(9999, 11, 30), 1, None, None, 1),
    (datetime(1000, 1, 31, 0, 0, 0, 1), date(1000, 1, 31), 107998, None, None, 12),
    (datetime(9999, 12, 30, 12), date(9999, 12, 30), -107999, None, None, -12),
    (
        datetime(2024, 1, 31, 23, 59, 59, 999999),
        date(2024, 1, 31),
        1,
        datetime(2024, 2, 29, 23, 59, 59, 999998),
        date(2024, 2, 29),
        1,
    ),
    (
        datetime(2024, 1, 31, 12, 30),
        date(2024, 1, 31),
        1,
        datetime(2024, 2, 29, 12, 30),
        date(2024, 2, 28),
        25,
    ),
    (
        datetime(2023, 1, 31),
        date(2023, 1, 31),
        1,
        datetime(2023, 2, 28),
        date(2023, 2, 28),
        13,
    ),
    (
        datetime(2024, 2, 29),
        date(2024, 2, 29),
        -12,
        datetime(2024, 1, 31),
        date(2024, 1, 31),
        -1,
    ),
    (
        datetime(2024, 3, 31, 1),
        date(2024, 3, 31),
        -1,
        datetime(2024, 2, 29),
        date(2024, 2, 29),
        None,
    ),
    (
        datetime(2024, 12, 30),
        date(2024, 12, 30),
        6,
        datetime(2025, 6, 30),
        date(2025, 6, 30),
        6,
    ),
    (
        datetime(2023, 1, 1, 0, 0, 7, 5),
        date(2023, 1, 1),
        24,
        datetime(2020, 12, 31),
        date(2020, 12, 31),
        2,
    ),
    (
        datetime(2020, 12, 31, 23, 59, 59, 499999),
        date(2020, 12, 31),
        2,
        datetime(2021, 1, 1),
        date(2021, 1, 1),
        3,
    ),
    (
        datetime(1969, 12, 31, 23, 59, 59, 999999),
        date(1969, 12, 31),
        2,
        datetime(1970, 1, 1),
        date(1970, 1, 1),
        -2,
    ),
    (
        datetime(1900, 2, 28, 5, 6, 7, 80),
        date(1900, 2, 28),
        1200,
        datetime(2000, 2, 28, 5, 6, 7, 79),
        date(2000, 2, 29),
        0,
    ),
    (
        datetime(1582, 10, 10, 10),
        date(1582, 10, 10),
        5,
        datetime(1583, 3, 10, 9),
        date(1583, 3, 10),
        5,
    ),
    (datetime(2026, 12, 21), date(2026, 12, 21), 1, None, date(2026, 11, 21), None),
)
ROWS = tuple((i, *values) for i, values in enumerate(_VALUES, 1))

# One row each whose shifted or truncated value leaves the range.
FAILING: dict[str, tuple[Any, ...]] = {
    "early": (
        1,
        datetime(1000, 1, 5, 23, 59, 59, 999999),
        date(1000, 1, 5),
        -1,
        None,
        None,
        -108000,
    ),
    "late": (1, datetime(9999, 12, 31, 1), date(9999, 12, 31), 1, None, None, 2**40),
    "half": (
        1,
        datetime(9999, 10, 31, 23, 59, 59, 500000),
        date(9999, 10, 31),
        2,
        None,
        None,
        2,
    ),
}


def _outside(value: Any) -> OverflowError:
    return OverflowError("Timestamp" if isinstance(value, datetime) else "Date")


def add_months(value: Any, months: int | None) -> Any:
    if value is None or months is None:
        return None
    index = value.year * 12 + value.month - 1 + months
    year, month = index // 12, index % 12 + 1
    if not 1000 <= year <= 9999:
        raise _outside(value)
    day = min(value.day, calendar.monthrange(year, month)[1])
    result = value.replace(year=year, month=month, day=day)
    if isinstance(result, datetime) and result > LAST_TIME:
        raise _outside(value)
    return result


def months_between(first: Any, second: Any) -> int | None:
    if first is None or second is None:
        return None
    months = (second.year - first.year) * 12 + second.month - first.month
    day = min(first.day, calendar.monthrange(second.year, second.month)[1])
    shifted = first.replace(year=second.year, month=second.month, day=day)
    return months - (shifted > second)


def trunc(unit: str, value: Any) -> Any:
    if value is None:
        return None
    if unit == "second":
        return value.replace(microsecond=0)
    day = value.date() if isinstance(value, datetime) else value
    if unit == "week":
        day -= timedelta(days=day.weekday())
        if day < FIRST:
            raise _outside(value)
    elif unit == "quarter":
        day = day.replace(month=(day.month - 1) // 3 * 3 + 1, day=1)
    else:
        assert unit == "month"
        day = day.replace(day=1)
    return (
        datetime(day.year, day.month, day.day) if isinstance(value, datetime) else day
    )


_PARTS: dict[str, Callable[[Any], int]] = {
    "quarter": lambda value: (value.month + 2) // 3,
    "weekday": lambda value: value.weekday(),
    "day_of_year": lambda value: value.timetuple().tm_yday,
    "iso_year": lambda value: value.isocalendar()[0],
    "iso_week": lambda value: value.isocalendar()[1],
    "second": lambda value: value.second,
    "microsecond": lambda value: value.microsecond,
}


def _part(name: str, field: str) -> Callable[[dict[str, Any]], Any]:
    return lambda r: None if r[field] is None else _PARTS[name](r[field])


# Each form as it is written, and Python's answer for a row.
FORMS: dict[str, Callable[[dict[str, Any]], Any]] = {
    **{
        f"{name}({field})": _part(name, field)
        for name in _PARTS
        for field in (
            ("ts", "tn") if name.endswith("second") else ("ts", "d", "tn", "dn")
        )
    },
    **{
        f'date_trunc("{unit}", {field})': lambda r, unit=unit, field=field: trunc(
            unit, r[field]
        )
        for unit in ("quarter", "week", "second")
        for field in (("ts", "tn") if unit == "second" else ("ts", "d", "tn", "dn"))
    },
    "months_between(ts, tn)": lambda r: months_between(r["ts"], r["tn"]),
    "months_between(tn, ts)": lambda r: months_between(r["tn"], r["ts"]),
    "months_between(d, dn)": lambda r: months_between(r["d"], r["dn"]),
    "months_between(dn, d)": lambda r: months_between(r["dn"], r["d"]),
    "add_months(ts, n)": lambda r: add_months(r["ts"], r["n"]),
    "add_months(tn, 0)": lambda r: add_months(r["tn"], 0),
    "add_months(ts, months_between(tn, tn))": lambda r: (
        None if r["tn"] is None else r["ts"]
    ),
    'add_months(date_trunc("quarter", ts), m)': lambda r: add_months(
        trunc("quarter", r["ts"]), r["m"]
    ),
    'date_trunc("week", add_months(ts, n))': lambda r: trunc(
        "week", add_months(r["ts"], r["n"])
    ),
    'date_trunc("week", date_of(add_months(ts, n)))': lambda r: trunc(
        "week", add_months(r["ts"], r["n"]).date()
    ),
    "months_between(add_months(d, n), dn)": lambda r: months_between(
        add_months(r["d"], r["n"]), r["dn"]
    ),
    'months_between(date_trunc("month", tn), add_months(ts, n))': lambda r: (
        months_between(trunc("month", r["tn"]), add_months(r["ts"], r["n"]))
    ),
}


# What a project states and a route checks for the values of each Int call.
RANGES = {
    "quarter": (1, 4),
    "weekday": (0, 6),
    "day_of_year": (1, 366),
    "iso_year": (1000, 9999),
    "iso_week": (1, 53),
    "second": (0, 59),
    "microsecond": (0, 999999),
    "months_between": (-108000, 107999),
}

# The other condition excludes the rows whose time leaves the range. PostgreSQL tests the cheaper
# call first, which the SQL of "beside" keeps from failing. A test inside the call does so in any
# order.
_OPEN = (
    "    from rows\n    where ts < add_months(now(), 12) and {} > tn\n    select id\n"
)
FILTERED = {
    "beside": _OPEN.format("add_months(ts, 1)"),
    "inside": _OPEN.format("add_months(ts, 1 if year(ts) < 9999 else None)"),
}


def expected(form: str, row: tuple[Any, ...]) -> Any:
    """Python's answer, or an OverflowError of the type whose range the result leaves."""
    return FORMS[form](dict(zip((name for name, _, _ in FIELDS), row, strict=True)))


def body(*forms: str) -> str:
    """A query of `id` and of each form: `v`, `v1`, `v2` and so on."""
    values = "".join(f"        v{i or ''} = {form}\n" for i, form in enumerate(forms))
    return f"    from rows\n    select:\n        id\n{values}"


# One call of each kind that leaves the range, a row of FAILING where it does,
# and the detail word of the failure.
OUT_OF_RANGE = (
    ("add_months(d, m)", "late", "date_out_of_range"),
    ("add_months(ts, n)", "half", "timestamp_out_of_range"),
    ('date_trunc("week", d)', "early", "date_out_of_range"),
    ('date_trunc("week", ts)', "early", "timestamp_out_of_range"),
)


_SHAPE = "shape Row:\n" + "".join(
    f"    {name}: {kind}{' | None' if nullable else ''}\n"
    for name, kind, nullable in FIELDS
)


def stored(value: Any) -> Any:
    """A value as a SQLite column holds it."""
    if isinstance(value, datetime):
        return value.isoformat(" ", "microseconds")
    if isinstance(value, Decimal):
        return f"{value:f}"
    return value.isoformat() if isinstance(value, date) else value


def file_text(dialect: str, query: str, entry: str = "query result:") -> str:
    key = "    row_key = unique(id)\n"
    return f'{_SHAPE}{key}source rows: Row = {dialect}.table("rows")\n{entry}\n{query}'


def file_sql(
    directory: Path, dialect: str, query: str, entry: str = "query result:"
) -> str:
    """A single file's SQL of its last relation."""
    text = file_text(dialect, query, entry)
    emitted = emit_sql(directory, text, dialect, "--format", "json")
    assert emitted.code == 0, emitted.json["diagnostics"]
    return str(emitted.json["artifacts"][-1]["sql"])


def embedded(
    directory: Path, dialect: str, query: str, entry: str = "query result:"
) -> Path:
    """A project over a DuckDB or SQLite table, with its `contract.json`."""
    target, connector, key = (
        (duckdb, "duckdb.arrow", "")
        if dialect == "duckdb"
        else (sqlite, "sqlite.table", "    row_key = unique(id)\n")
    )
    return target.write(
        directory,
        f"{entry}\n{query}",
        target.contract(target.source_entry("rows", FIELDS)),
        f'{_SHAPE}{key}\nsource rows: Row = {connector}("rows")\n',
    )


def compiled(directory: Path, dialect: str, *forms: str) -> execution.CompiledQuery:
    """The query of `forms` for DuckDB's or SQLite's execution route."""
    return execution.compile_query(
        embedded(directory, dialect, body(*forms)),
        module="main.pietto",
        kind="query",
        name="result",
        dialect=dialect,
        emission_contract="contract.json",
    )


def project(
    directory: Path,
    dialect: str,
    query: str,
    policy: str = "preserve_literals",
    entry: str = "query result:",
) -> dict[str, Any]:
    """A project's emission document, its Int fields 64 bits wide."""
    if dialect in ("duckdb", "sqlite"):
        emission = compile_sql(
            embedded(directory, dialect, query, entry),
            module="main.pietto",
            kind="query",
            name="result",
            dialect=dialect,
            emission_contract="contract.json",
        )
        return dict(json.loads(emission.document))
    domain = {"kind": "int_range", "min": str(-(2**63)), "max": str(2**63 - 1)}
    storage = {"kind": "pg_int8" if dialect == "postgres" else "my_bigint"}
    _, data = probe.temporal_case(
        directory,
        dialect,
        query,
        policy,
        fields=FIELDS,
        entry=entry,
        environment=[
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "postgres_extended"
                if dialect == "postgres"
                else "mysql_prepared",
            }
        ],
        representations={
            name: {"storage": storage, "nullable": nullable, "domain": domain}
            for name, kind, nullable in FIELDS
            if kind == "Int"
        },
    )
    return dict(json.loads(data))

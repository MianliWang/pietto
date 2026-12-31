"""The `Instant` forms of SQL emission: one table, its rows and Python's own answer for each,
with the projects that read an `Instant` from each storage.

An `Instant` is a time in UTC, here a naive datetime; a `Duration` is its microseconds."""

from __future__ import annotations

from collections.abc import Callable
from datetime import UTC, datetime, timedelta
import json
from pathlib import Path
from typing import Any

from _pietto_cli_public import emit_sql
import _pietto_sql_duckdb as duckdb
import _pietto_sql_emission as probe
import _pietto_sql_sqlite as sqlite
from pietto import execution
from pietto.compiler import compile_sql

FIRST = datetime(1000, 1, 1)
LAST = datetime(9999, 12, 31, 23, 59, 59, 499999)
MICROSECOND = timedelta(microseconds=1)
HOUR = 3_600_000_000

# The storages of an Instant, by target; the first is the one that the forms read.
STORAGES: dict[str, tuple[dict[str, Any], ...]] = {
    "postgres": ({"kind": "pg_timestamptz", "fractional_seconds": 6},),
    "mysql": (
        {"kind": "my_datetime", "fractional_seconds": 6},
        {"kind": "my_timestamp", "fractional_seconds": 6},
    ),
    "duckdb": ({"kind": "arrow_timestamp_us_utc"},),
    "sqlite": (
        {"kind": "sqlite_instant_text_us"},
        {"kind": "sqlite_instant_integer_us"},
    ),
}
ZONE = {"key": "session_time_zone", "scope": "statement", "value": "+00:00"}

FIELDS = (
    ("id", "Int", False),
    ("at", "Instant", False),
    ("bt", "Instant", True),
    ("ts", "Timestamp", False),
    ("n", "Int", False),
    ("m", "Int", True),
)
SHAPE = "shape Row:\n" + "".join(
    f"    {name}: {kind}{' | None' if nullable else ''}\n"
    for name, kind, nullable in FIELDS
)
Row = dict[str, Any]


class Outside(Exception):
    """The value is outside its range: the statement fails with this detail word."""


def _kept(value: datetime | None, microseconds: int | None, word: str) -> Any:
    if value is None or microseconds is None:
        return None
    try:
        moved = value + microseconds * MICROSECOND
    except OverflowError:
        raise Outside(word) from None
    if not FIRST <= moved <= LAST:
        raise Outside(word)
    return moved


def _between(first: datetime | None, second: datetime | None) -> int | None:
    if first is None or second is None:
        return None
    return (second - first) // MICROSECOND


def _moved(field: str, unit: int, count: str = "") -> Callable[[Row], Any]:
    def value(row: Row) -> Any:
        times = row[count] if count else 1
        amount = None if times is None else times * unit
        return _kept(row[field], amount, "instant_out_of_range")

    return value


FORMS: dict[str, Callable[[Row], Any]] = {
    "bt - at": lambda r: _between(r["at"], r["bt"]),
    "at + hours(1)": _moved("at", HOUR),
    "at - minutes(30)": _moved("at", -HOUR // 2),
    "hours(n) + at": _moved("at", HOUR, "n"),
    "at + hours(m)": _moved("at", HOUR, "m"),
    "bt + days(1)": _moved("bt", 24 * HOUR),
    'local(at, "UTC")': lambda r: r["at"],
    'local(bt, "UTC")': lambda r: r["bt"],
    'instant(ts, "UTC")': lambda r: r["ts"],
    'instant(ts, "UTC", "raise")': lambda r: r["ts"],
    'instant("2024-01-31 00:00:00", "UTC")': lambda r: datetime(2024, 1, 31),
    'at > instant("2024-01-31 00:00:00", "UTC")': lambda r: (
        r["at"] > datetime(2024, 1, 31)
    ),
    'instant(ts, "UTC") - at': lambda r: _between(r["at"], r["ts"]),
    'local(at, "UTC") - ts': lambda r: _between(r["ts"], r["at"]),
    'date_trunc("hour", local(at, "UTC"))': lambda r: r["at"].replace(
        minute=0, second=0, microsecond=0
    ),
    'year(local(at, "UTC"))': lambda r: r["at"].year,
    "coalesce(bt, at)": lambda r: r["bt"] or r["at"],
    "bt if n > 0 else at": lambda r: r["bt"] if r["n"] > 0 else r["at"],
    "nullif(at, bt)": lambda r: None if r["at"] == r["bt"] else r["at"],
    "same_value(at, bt)": lambda r: r["at"] == r["bt"],
}


def expected(form: str, row: tuple[Any, ...]) -> Any:
    """Python's answer for a row, or the `Outside` that names its failure."""
    values = dict(zip((name for name, *_ in FIELDS), row, strict=True))
    try:
        return FORMS[form](values)
    except Outside as failure:
        return failure


def result(form: str, row: tuple[Any, ...]) -> Any:
    """`expected` as `execute()` gives it: an `Instant` with its time zone, a `Duration` as a
    `timedelta`."""
    value = expected(form, row)
    if value is not None and form in INSTANT_FORMS:
        return value.replace(tzinfo=UTC)
    return (
        value * MICROSECOND if value is not None and form in DURATION_FORMS else value
    )


DURATION_FORMS = {"bt - at", 'instant(ts, "UTC") - at', 'local(at, "UTC") - ts'}
INSTANT_FORMS = {
    *(
        form
        for form in FORMS
        if " + " in form or form.startswith(("at - ", "instant("))
    ),
    "coalesce(bt, at)",
    "bt if n > 0 else at",
    "nullif(at, bt)",
} - DURATION_FORMS


# Both ends of the range, one microsecond on either side of an hour, before 1970, and None.
ROWS: tuple[tuple[Any, ...], ...] = (
    (1, FIRST, LAST, FIRST, 0, None),
    (2, LAST, FIRST, LAST, 0, 0),
    (3, datetime(2024, 1, 31), datetime(2024, 1, 31), datetime(2024, 1, 31), 1, -1),
    (4, datetime(2024, 1, 31, 0, 0, 0, 1), None, datetime(2024, 3, 10, 2, 30), -1, 24),
    (
        5,
        datetime(1969, 12, 31, 23, 59, 59, 999999),
        datetime(1970, 1, 1),
        datetime(1969, 12, 31, 23, 59, 59, 999998),
        100000,
        1,
    ),
    # An hour that New York's clocks skip, and one that they show twice.
    (
        6,
        datetime(2024, 3, 10, 7),
        datetime(2024, 3, 10, 6, 59, 59, 999999),
        datetime(2024, 11, 3, 1, 30),
        24,
        None,
    ),
)


def rows_of(target: str, instant: int = 0) -> tuple[tuple[Any, ...], ...]:
    """The rows whose Instants the storage holds: a MySQL TIMESTAMP ends in 2038."""
    if (target, instant) != ("mysql", 1):
        return ROWS
    held = (datetime(1970, 1, 1, 0, 0, 1), datetime(2038, 1, 19))
    return tuple(
        row
        for row in ROWS
        if all(at is None or held[0] <= at <= held[1] for at in row[1:3])
    )


def representation(
    target: str, kind: str, nullable: bool, instant: int = 0
) -> dict[str, Any]:
    """The contract representation of a field; `instant` picks a storage of STORAGES."""
    if kind == "Instant":
        storage, domain = STORAGES[target][instant], {"kind": "instant"}
        return {"storage": storage, "nullable": nullable, "domain": domain}
    if target == "duckdb":
        return duckdb.representation(kind) | {"nullable": nullable}
    if target == "sqlite":
        return {**sqlite.REPRESENTATIONS[kind], "nullable": nullable}
    pg = target == "postgres"
    if kind == "Int":
        return {
            "storage": {"kind": "pg_int8" if pg else "my_bigint"},
            "nullable": nullable,
            "domain": {
                "kind": "int_range",
                "min": str(-(2**63)),
                "max": str(2**63 - 1),
            },
        }
    storage = {"kind": "pg_timestamp" if pg else "my_datetime", "fractional_seconds": 6}
    return {"storage": storage, "nullable": nullable, "domain": {"kind": "timestamp"}}


def project(
    directory: Path,
    target: str,
    query: str,
    *,
    instant: int = 0,
    environment: tuple[dict[str, Any], ...] = (),
    policy: str = "preserve_literals",
    entry: str = "query result:",
) -> dict[str, Any]:
    """A project's emission document."""
    given = {
        name: representation(target, kind, nullable, instant)
        for name, kind, nullable in FIELDS
    }
    if target in ("postgres", "mysql"):
        protocol = "postgres_extended" if target == "postgres" else "mysql_prepared"
        _, data = probe.temporal_case(
            directory,
            target,
            query,
            policy,
            fields=FIELDS,
            entry=entry,
            environment=[
                {
                    "key": "parameter_protocol",
                    "scope": "statement",
                    "value": protocol,
                },
                *environment,
            ],
            representations=given,
        )
        return dict(json.loads(data))
    module = duckdb if target == "duckdb" else sqlite
    connector = "duckdb.arrow" if target == "duckdb" else "sqlite.table"
    source = module.source_entry("rows", ())
    source["fields"] = [
        {"ordinal": i, "name": name, "column": name, "representation": given[name]}
        for i, (name, *_) in enumerate(FIELDS)
    ]
    document = module.contract(source)
    document["environment"].extend(environment)
    module.write(
        directory,
        f"{entry}\n{query}",
        document,
        f'{SHAPE}    row_key = unique(id)\n\nsource rows: Row = {connector}("rows")\n',
    )
    return emitted(directory, target, entry.splitlines()[-1].split()[0], policy)


def emitted(
    directory: Path, target: str, kind: str = "query", policy: str = "preserve_literals"
) -> dict[str, Any]:
    """The emission document of `result` of a project that `project` wrote."""
    emission = compile_sql(
        directory,
        module="main.pietto",
        kind=kind,
        name="result",
        dialect=target,
        emission_contract="contract.json",
        literal_policy={
            "preserve_literals": "preserve",
            "bind_safe_literals": "bind-safe",
        }[policy],
    )
    return dict(json.loads(emission.document))


def compiled(
    directory: Path, target: str, *forms: str, instant: int = 0, body: str = ""
) -> execution.CompiledQuery:
    """The query of `forms`, or of `body`, for the target's execution route."""
    items = "".join(f"        v{i} = {form}\n" for i, form in enumerate(forms))
    query = body or f"    from rows\n    select:\n        id\n{items}"
    environment = (ZONE,) if (target, instant) == ("mysql", 1) else ()
    document = project(
        directory, target, query, instant=instant, environment=environment
    )
    assert document["status"] == "VERIFIED", document.get("blockers")
    return execution.compile_query(
        directory,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
    )


def stored(row: tuple[Any, ...], instant: int = 0) -> tuple[Any, ...]:
    """A row as a SQLite file holds it, whose Instants have the storage `instant`."""

    def value(kind: str, item: Any) -> Any:
        if not isinstance(item, datetime):
            return item
        if kind == "Instant" and instant == 1:
            return (item - datetime(1970, 1, 1)) // MICROSECOND
        return item.isoformat(" ", "microseconds")

    return tuple(
        value(kind, item) for (_, kind, _), item in zip(FIELDS, row, strict=True)
    )


def columns(instant: int = 0) -> str:
    """The columns of a SQLite table for `stored`."""
    kinds = {"Int": "INTEGER", "Timestamp": "TEXT"}
    kinds["Instant"] = "INTEGER" if instant == 1 else "TEXT"
    return ", ".join(f"`{name}` {kinds[kind]}" for name, kind, _ in FIELDS)


def file_text(target: str, form: str) -> str:
    """A single file of one form."""
    return (
        f"{SHAPE}    row_key = unique(id)\n"
        f'source rows: Row = {target}.table("rows")\n'
        f"query result:\n    from rows\n    select:\n        id\n        v = {form}\n"
    )


def file_sql(directory: Path, target: str, form: str) -> str:
    """The SQL of a single file of one form."""
    emitted = emit_sql(directory, file_text(target, form), target, "--format", "json")
    assert emitted.code == 0, emitted.json["diagnostics"]
    (artifact,) = emitted.json["artifacts"]
    return str(artifact["sql"])


def form_project(
    directory: Path, target: str, form: str, instant: int = 0
) -> dict[str, Any]:
    """The emission document of a project of one form."""
    query = f"    from rows\n    select:\n        id\n        v = {form}\n"
    environment = (ZONE,) if (target, instant) == ("mysql", 1) else ()
    return project(directory, target, query, instant=instant, environment=environment)

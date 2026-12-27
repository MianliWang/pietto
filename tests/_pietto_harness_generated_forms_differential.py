"""Differential of the generated opened forms across the targets that open them.

For a seed of the narrow profile of tests/_pietto_harness_generated_forms.py,
whose forms PostgreSQL and MySQL projects both open, ``rows`` draws the rows of
the sources ``t`` and ``u`` within the emission contract's domains. The
campaign loads them into one owned PostgreSQL 18.7 and one owned MySQL 8.4.13
container, compiles the case with ``compile_query`` for each target and runs
it through the public ``execute()`` on ``postgres_rows`` and ``mysql_rows``.
``compare`` then holds each public result to the generator's oracle, its
column names, Arrow types and nullability and no NULL in a column the oracle
types ``non_null``, and the two results to each other: a complete outcome and
the same rows as far as the language promises them. The decimal profile, whose
forms DuckDB projects open too, runs on the same two containers and in process
on ``duckdb_arrow``, whose SQL has its own writer. So does the time profile, and
each result of it is also held to the rows that Python computes
(tests/_pietto_harness_engine_oracle.py). The place of NULL in an
order is the target's (docs/language.md), and tied rows have no promised
order, so the row sequence is compared only under a
total ORDER BY of keys that cannot be NULL; otherwise the rows are compared as
multisets, and a LIMIT that cuts an unpromised order is checked against the
same query without it: each engine's rows must be a sub-multiset of its own
complete result, and the complete results must be equal. The differential
finds only disagreements between the targets: an error that the shared
project renderer of PostgreSQL and MySQL makes alike returns the same wrong
rows on both, and in the narrow profile is left to the byte and
target-conformance owners.

``hold`` runs the plans that tests/_pietto_harness_generated_forms_plan.py has
prepared, their statements as they are, under many MySQL settings.

Importing this module opens nothing; only ``campaign`` and ``hold`` start
containers, and pytest checks the pure parts
(tests/test_harness_generated_forms_differential.py). Both read the two engine
slots' suffixes before they open a container, and a SIGTERM or SIGHUP, as when
the session ends, stops them as an interrupt does: they still remove their
containers and write a FAILED report with what they observed.
"""

from __future__ import annotations

import argparse
from collections import Counter
from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import replace
from datetime import UTC, date, datetime, timedelta
from decimal import Decimal
import hashlib
import itertools
import json
import marshal
import multiprocessing
from multiprocessing.connection import wait
import os
from pathlib import Path
import random
import re
import signal
import sys
import time
from typing import Any

import _pietto_harness_engine_oracle as engines
import _pietto_harness_generated_forms as forms
import _pietto_harness_generated_forms_plan as plans
import _pietto_sql_duckdb as duckdb_files

ROOT = Path(__file__).resolve().parents[1]
PROFILE = "narrow"  # MySQL projects open only the narrow profile's forms
TARGETS = ("postgres", "mysql")
ROUTES = {
    "postgres": "postgres_rows",
    "mysql": "mysql_rows",
    "duckdb": "duckdb_arrow",
}
# The registered campaign: these narrow seeds and the digest of their cases
# and rows. A generator or row change registers a new campaign.
SEEDS = range(1000)
CORPUS_SHA256 = "faad1c006fb8dfddd11394f967b16c4d345b1f1c95c974a4c9649e8c0d657c30"
# The registered campaign of the decimal profile, on every target.
DECIMAL_SHA256 = "0f785d457e66b47623656363f5a62230827d5c939430175f1fbbcfbb6dbdb056"
# The registered campaign of the time profile, on every target.
TIME_SHA256 = "384f95a7b41dd7a87b1cd41fe56241453271bf1603a53693146c61e81c41a503"
# Values within the contract's domains (Int -1000..1000, Text of at most 16
# characters with no padding), few enough that joins, groups and ties occur.
POOL: dict[str, tuple] = {
    "Int": (-1000, -2, 0, 1, 2, 7, 1000),
    "Float": (-2.5, 0.0, 0.1, 0.5, 2.0, 1e15),
    "Text": ("", "a", "a ", "A", "Zz", "zz", "é", "abcdefghijklmnop"),
    "Bool": (False, True),
    "Date": (
        date(1999, 12, 31),
        date(2000, 1, 1),
        date(2024, 2, 29),
        date(2031, 6, 15),
    ),
    # Every value of the time profile's expressions over these is inside its range.
    "Timestamp": (
        datetime(1969, 12, 31, 23, 59, 59, 999999),
        datetime(1970, 1, 1),
        datetime(2024, 2, 29, 23, 59, 59, 500000),
        datetime(2024, 3, 10, 2, 30),
        datetime(2038, 1, 19, 3, 14, 8),
    ),
    "Instant": (
        datetime(1969, 12, 31, 23, 59, 59, 999999, UTC),
        datetime(1970, 1, 1, tzinfo=UTC),
        datetime(2024, 3, 10, 6, 59, 59, 999999, UTC),
        datetime(2024, 3, 10, 7, tzinfo=UTC),
        datetime(2038, 1, 19, 3, 14, 8, tzinfo=UTC),
    ),
    # Every value of the decimal profile's expressions over these is inside its
    # type, so that no target may report decimal_overflow.
    "Decimal(6, 2)": tuple(map(Decimal, ("-9999.99", "-1.05", "0.00", "0.01", "2.50"))),
    "Decimal(9, 4)": tuple(
        map(Decimal, ("-99999.9999", "-0.0001", "0.0000", "1.0500", "7.0000"))
    ),
    "Decimal(12, 0)": tuple(map(Decimal, ("-1000000000", "0", "1", "7", "1000"))),
}
# The Arrow type of a result column of each oracle type on both routes, as
# the schema names it; the campaign's launch-path run checks it on the engines.
ARROW_TYPES = {
    "Int": "int64",
    "Float": "double",
    "Text": "string",
    "Bool": "bool",
    "Date": "date32[day]",
    "Decimal": "decimal128",
    "Timestamp": "timestamp[us]",
    "Instant": "timestamp[us, tz=UTC]",
    "Duration": "duration[us]",
}
# Column definitions of the contract's storage per target
# (tests/_pietto_harness_generated_forms.py, _REPRESENTATION).
COLUMN = {
    "postgres": {
        "Int": "BIGINT",
        "Float": "DOUBLE PRECISION",
        "Text": 'TEXT COLLATE "C"',
        "Bool": "BOOLEAN",
        "Date": "DATE",
        "Decimal": "NUMERIC",
        "Timestamp": "TIMESTAMP(6)",
        "Instant": "TIMESTAMPTZ(6)",
    },
    "mysql": {
        "Int": "BIGINT",
        "Float": "DOUBLE",
        "Text": "VARCHAR(16) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin",
        "Bool": "TINYINT",
        "Date": "DATE",
        "Decimal": "DECIMAL",
        "Timestamp": "DATETIME(6)",
        "Instant": "DATETIME(6)",
    },
}


def _named(names: dict[str, str], kind: str) -> str:
    """The target's name of ``kind``, with the digits of a Decimal."""
    name, parenthesis, digits = kind.partition("(")
    return names[name] + parenthesis + digits


def rows(case: forms.Case, source: str) -> list[tuple]:
    """The rows of ``source`` (``t`` or ``u``) for ``case``: unique ids, NULL
    only in optional fields, every value in the contract's domain."""
    rng = random.Random(f"rows:{case.profile}:{case.seed}:{source}")
    ids = rng.sample(range(-3, 9), rng.randint(0, 6))
    return [
        (key,)
        + tuple(
            None if nullable and rng.random() < 0.3 else rng.choice(POOL[kind])
            for _, kind, nullable in case.fields[1:]
        )
        for key in ids
    ]


def corpus_digest(seeds, profile: str = PROFILE) -> str:
    digest = hashlib.sha256()
    for seed in seeds:
        case = forms.generate(seed, profile)
        digest.update(repr((case, rows(case, "t"), rows(case, "u"))).encode() + b"\n")
    return digest.hexdigest()


def _literal(value: Any, target: str) -> str:
    if value is None:
        return "NULL"
    if isinstance(value, bool):
        return (
            ("TRUE" if value else "FALSE") if target == "postgres" else str(int(value))
        )
    if isinstance(value, int):
        return str(value)
    if isinstance(value, float):
        # A binary64 literal that both parse exactly. PostgreSQL would read a
        # bare one as numeric, which has no negative zero.
        text = format(value, ".17e")
        return f"'{text}'::float8" if target == "postgres" else text
    if isinstance(value, datetime):
        zoned = value.tzinfo is not None and target == "postgres"
        value = value if zoned else value.replace(tzinfo=None)  # MySQL's is in UTC
        return f"TIMESTAMP{'TZ' * zoned} '{value.isoformat(' ')}'"
    if isinstance(value, date):
        return f"DATE '{value.isoformat()}'"
    if isinstance(value, Decimal):
        return format(value, "f")
    if target == "mysql":
        value = value.replace("\\", "\\\\")
    return "'" + value.replace("'", "''") + "'"


def _column(kind: str, target: str) -> str:
    """The column type of a field kind (``representation`` of the forms)."""
    if kind in COLUMN[target]:
        return COLUMN[target][kind]
    if kind in forms.NARROW_INTS:
        return "BIGINT" if target == "postgres" else forms.NARROW_INTS[kind][1]
    storage, domain = forms.representation(kind, target)
    text = COLUMN[target]["Text"].replace("(16)", f"({storage.get('length')})")
    text = text.replace("utf8mb4_0900_bin", domain.get("collation", ""))
    digits = storage.get("fractional_seconds")
    return {
        "pg_int8": "BIGINT",
        "my_bigint": "BIGINT",
        "pg_int4": "INTEGER",
        "my_int": "INT",
        "pg_text": text,
        "my_varchar": text,
        "pg_timestamp": f"TIMESTAMP({digits})",
        "my_datetime": f"DATETIME({digits})",
        "pg_numeric": kind.replace("Decimal", "NUMERIC"),
        "my_decimal": kind.replace("Decimal", "DECIMAL"),
    }[storage["kind"]]


def _tables(
    fields: tuple, held: dict, target: str, namespace: str = "app", keys: str = ""
) -> list[str]:
    """Statements that replace the tables ``held`` names with its rows."""
    names = ", ".join(f"{namespace}.{table}" for table in held)
    statements = [f"DROP TABLE IF EXISTS {names}"]
    columns = ", ".join(
        f"{name} {_column(kind, target)}{'' if nullable else ' NOT NULL'}"
        for name, kind, nullable in fields
    )
    for table, values in held.items():
        statements.append(f"CREATE TABLE {namespace}.{table} ({columns}{keys})")
        for first in range(0, len(values), 500):
            statements.append(
                f"INSERT INTO {namespace}.{table} VALUES "
                + ", ".join(
                    "(" + ", ".join(_literal(v, target) for v in row) + ")"
                    for row in values[first : first + 500]
                )
            )
    if target == "postgres":
        statements.append(f"GRANT SELECT ON {names} TO pietto_query")
    return statements


def table_sql(case: forms.Case, target: str) -> list[str]:
    """Statements that replace ``app.t`` and ``app.u`` with the case's rows."""
    held = {source: rows(case, source) for source in ("t", "u")}
    return _tables(case.fields, held, target)


def promised(case: forms.Case) -> bool:
    """Whether the language promises the row sequence: a total ORDER BY whose
    keys cannot be NULL. Row forms end on ``t``'s unique ``id``; an aggregate
    is total over its groups when it orders every key; JOIN rows repeat
    ``t.id``."""
    keys = [key for key, _ in case.order]
    if any(forms.typed(case, ("field", key))[1] != forms.NON_NULL for key in keys):
        return False
    if case.form == "aggregate":
        return set(keys) == set(case.keys)
    return case.form == "row"


def expected_schema(case: forms.Case) -> list[list]:
    """The schema each target must return: the oracle's names, the Arrow type
    of each oracle type, and nullable unless the oracle types it non_null."""
    return [
        [name, _named(ARROW_TYPES, kind), state != forms.NON_NULL]
        for name, kind, state in forms.expected_columns(case)
    ]


def _wanted(case: forms.Case, target: str, schema: list[list]) -> list[list]:
    """The schema that ``target`` must return: a DuckDB result says itself
    whether a column that the oracle types ``unknown`` can be NULL."""
    expected = expected_schema(case)
    if target == "duckdb" and len(schema) == len(expected):
        states = [state for *_, state in forms.expected_columns(case)]
        for column, state, seen in zip(expected, states, schema, strict=True):
            if state == forms.UNKNOWN:
                column[2] = seen[2]
    return expected


def encode(value: Any) -> Any:
    """A JSON value that keeps each public value exactly."""
    if isinstance(value, float):
        return {"float": value.hex()}
    if isinstance(value, date):
        return {"date": value.isoformat()}
    if isinstance(value, Decimal):
        return {"decimal": str(value)}
    if isinstance(value, timedelta):
        return {"microseconds": value // engines.MICROSECOND}
    return value


def _bag(result: dict) -> Counter:
    return Counter(json.dumps(row, sort_keys=True) for row in result["rows"])


def compare(case: forms.Case, limited: dict, full: dict | None = None) -> list[str]:
    """Every disagreement of the engines' public results for ``case``.

    ``limited`` and ``full`` map each target to its observation (``schema``,
    ``rows``, ``end``, ``count``) or to ``{"error": ...}``; ``full`` is the
    same query without its LIMIT, needed when the LIMIT cuts an order that
    the language does not promise."""
    problems = []
    runs = {"": limited, " without limit": full or {}}
    for label, observed in runs.items():
        for target in observed:
            result = observed[target]
            if "error" in result:
                problems.append(f"{target}{label}: {result['error']}")
            elif result["end"] != "COMPLETE" or result["count"] != len(result["rows"]):
                problems.append(
                    f"{target}{label}: {result['end']}, {result['count']} rows"
                )
    if problems:
        return problems
    for label, observed in runs.items():
        for target, result in observed.items():
            expected = _wanted(case, target, result["schema"])
            if result["schema"] != expected:
                problems.append(
                    f"{target}{label}: schema {result['schema']} != oracle {expected}"
                )
                continue
            nulls = [
                name
                for index, (name, _, nullable) in enumerate(expected)
                if not nullable and any(row[index] is None for row in result["rows"])
            ]
            if nulls:
                problems.append(f"{target}{label}: NULL in non_null columns {nulls}")
    first, *others = limited
    for other in others:
        pg, my = limited[first], limited[other]
        if promised(case):
            if pg["rows"] != my["rows"]:
                problems.append(f"{other} rows in order: {pg['rows']} != {my['rows']}")
        elif case.limit is None:
            if _bag(pg) != _bag(my):
                problems.append(f"{other} rows: {pg['rows']} != {my['rows']}")
        elif full is not None and _bag(full[first]) != _bag(full[other]):
            problems.append(
                f"{other} rows without limit: {full[first]['rows']}"
                f" != {full[other]['rows']}"
            )
    if promised(case) or case.limit is None:
        return problems
    if full is None:
        problems.append("an unpromised order under LIMIT needs the complete result")
    else:
        for target in limited:
            whole, part = _bag(full[target]), _bag(limited[target])
            if part - whole or part.total() != min(case.limit, whole.total()):
                problems.append(
                    f"{target}: {limited[target]['rows']} is not {case.limit}"
                    f" rows of {full[target]['rows']}"
                )
    return problems


def against_python(case: forms.Case, observed: dict) -> list[str]:
    """Where a result for a case of the time profile differs from Python's rows."""
    answers = engines.answers(case, rows(case, "t"), rows(case, "u"))
    wanted = [tuple(encode(value) for value in row) for row in answers]
    problems = []
    for target, result in observed.items():
        seen = [tuple(row) for row in result.get("rows", ())]
        if why := engines.disagreement(case, seen, wanted):
            problems.append(f"{target}: {why}: {seen} != Python's {wanted}")
    return problems


# ---- the campaign: containers, compile_query and execute() ----


def _execute(query: Any, target: str, endpoint: tuple) -> dict:
    import importlib

    # PyArrow is optional: only the explicit campaign, with an execute extra,
    # reaches this, and the core environment never imports it.
    pa: Any = importlib.import_module("pyarrow")

    from pietto.execution import ExecutionError, ExecutionLimits, execute

    access, premise = endpoint
    try:
        batches = []
        with execute(
            query,
            route=ROUTES[target],
            access=access,
            premise=premise,
            limits=ExecutionLimits(seconds=60),
        ) as result:
            schema = pa.schema(result)
            for batch in result:
                with batch:
                    batches.append(pa.record_batch(batch))
    except ExecutionError as error:
        return {"error": [error.code, error.detail]}
    table = pa.Table.from_batches(batches, schema=schema)
    columns = [column.to_pylist() for column in table.columns]
    return {
        "schema": [[f.name, str(f.type), f.nullable] for f in schema],
        "rows": [[encode(value) for value in row] for row in zip(*columns)],
        "end": result.outcome.end,
        "count": result.outcome.rows,
    }


def _inputs(case: forms.Case) -> tuple:
    """The case's rows as the inputs of ``duckdb_arrow``: those it reads."""
    import importlib

    pa: Any = importlib.import_module("pyarrow")

    from pietto.execution import DuckDBArrowInput

    def column(kind: str) -> Any:
        if kind in forms.DECIMALS:
            return pa.decimal128(*map(int, kind[8:-1].split(",")))
        return {
            "Int": pa.int64(),
            "Bool": pa.bool_(),
            "Date": pa.date32(),
            "Timestamp": pa.timestamp("us"),
            "Instant": pa.timestamp("us", "UTC"),
        }[kind]

    return tuple(
        DuckDBArrowInput(
            source,
            pa.table(
                {
                    name: pa.array([row[i] for row in rows(case, source)], column(kind))
                    for i, (name, kind, _) in enumerate(case.fields)
                }
            ),
        )
        for source in ("t", "u")[: 1 + (case.form == "join")]
    )


def _observe(case: forms.Case, root: Path, endpoints: dict) -> dict:
    from pietto.execution import CompileRejected, ExecutionError, compile_query

    observed = {}
    for target in endpoints:
        project = root / target
        if target == "duckdb":
            duckdb_files.generated_project(project, case)
        else:
            project.mkdir(parents=True)
            for name, text in forms.project_files(case, target).items():
                (project / name).write_text(text, encoding="utf-8")
        try:
            query = compile_query(
                project,
                module="main.pietto",
                kind="query",
                name="q",
                dialect=target,
                emission_contract="contract.json",
            )
        except (CompileRejected, ExecutionError) as error:
            observed[target] = {"error": ["compile_query", type(error).__name__]}
            continue
        endpoint = endpoints[target] or (_inputs(case), None)
        observed[target] = _execute(query, target, endpoint)
    return observed


def _resource(target: str, directory: Path) -> Any:
    from _pietto_target_conformance_resources import Resources

    # engine-slot exports the held slot's suffix; containers carry it.
    suffix = os.environ.get(f"PIETTO_ENGINE_SLOT_{target.upper()}_SUFFIX")
    if not suffix:
        raise ValueError(f"run under engine-slot {target}")
    pins = json.loads((ROOT / "tests/phase66_target_pins.json").read_text())
    directory.mkdir(mode=0o700)
    resource = Resources(target, pins["targets"][target], directory)
    resource.name += suffix
    resource.network_name = resource.name + "-network"
    return resource


def _prepare(resource: Any) -> tuple:
    """Acquire the container, the reader role and the ``app`` namespace, and
    return the public access and deployment premise of its route, which reads the
    tables' key from the data: they have no index."""
    from _pietto_execution_api_mysql_native import _configure_tls
    from _pietto_execution_source_assurance_probe import manager

    from pietto.execution import (
        MySQLAccess,
        MySQLDeploymentPremise,
        PostgresAccess,
        PostgresDeploymentPremise,
    )

    resource.acquire()
    password = resource._passwords[1]
    if resource.target == "postgres":
        manager(resource, "CREATE SCHEMA app")
        for sql, _ in resource.role_statements():
            manager(resource, sql)
        manager(resource, "GRANT USAGE ON SCHEMA app TO pietto_query")
        return (
            PostgresAccess(
                "127.0.0.1",
                resource.port,
                "phase66",
                "pietto_query",
                password,
                "disable",
            ),
            PostgresDeploymentPremise(schemas=("app", "pg_catalog"), verify="data"),
        )
    _configure_tls(resource)
    manager(
        resource,
        "CREATE DATABASE app CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin",
    )
    for sql, _ in resource.role_statements():
        manager(resource, sql)
    for grant in (
        "app.*",
        "performance_schema.threads",
        "performance_schema.events_transactions_current",
    ):
        manager(resource, f"GRANT SELECT ON {grant} TO 'pietto_query'@'%'")
    return (
        MySQLAccess(
            "localhost",
            resource.port,
            "app",
            "pietto_query",
            password,
            str(resource.ca_path),
            "pietto_query@%",
        ),
        MySQLDeploymentPremise(schemas=("app",), verify="data"),
    )


def _write(report: dict, directory: Path) -> None:
    (directory / "report.json").write_text(
        json.dumps(report, indent=1, sort_keys=True) + "\n", encoding="utf-8"
    )


@contextmanager
def _engines(
    directory: Path, work: Path, report: dict, prepare: Any = None
) -> Iterator[tuple[dict, dict]]:
    """Both engines' resources and endpoints for a body that fills ``report``.
    A SIGINT, a SIGTERM or a SIGHUP ends the body; the containers are then
    removed and ``report.json`` is written, whatever the body did."""
    resources: dict[str, Any] = {}
    names = ("SIGINT", "SIGTERM", "SIGHUP")
    stops = [getattr(signal, name) for name in names if hasattr(signal, name)]
    previous = {stop: signal.getsignal(stop) for stop in stops}

    def interrupt(signum: int, frame: object) -> None:
        for stop in stops:  # `timeout` sends two, and one is enough
            signal.signal(stop, signal.SIG_IGN)
        raise KeyboardInterrupt(f"campaign stopped by {signal.Signals(signum).name}")

    for stop in stops:
        signal.signal(stop, interrupt)
    try:
        endpoints = {}
        for target in TARGETS:  # every slot's suffix before any container
            resources[target] = _resource(target, work / target)
        for target in TARGETS:  # PostgreSQL first, as the slot locks are taken
            endpoints[target] = (prepare or _prepare)(resources[target])
        yield resources, endpoints
    except BaseException as error:
        report["status"] = "FAILED"
        report["failure"] = [type(error).__name__, str(error)[:500]]
        raise
    finally:
        try:
            for stop in stops:  # cleanup has its own deadline; it is not stopped
                signal.signal(stop, signal.SIG_IGN)
        except KeyboardInterrupt:  # one in these lines, and it was the last
            pass
        try:
            # A stop just before the body of `_Readers` leaves them all, and the
            # process would wait for them at its exit.
            for child in multiprocessing.active_children():
                child.kill()
            ends = {t: r.cleanup() for t, r in resources.items()}
            report["cleanup"] = {
                target: ", ".join(
                    [end["status"]]
                    + [f"{f['stage']} {f['kind']}" for f in end.get("failures", ())]
                )
                for target, end in ends.items()
            }
            if set(report["cleanup"].values()) - {"success"}:
                report["status"] = "FAILED"
            _write(report, directory)
        finally:
            for stop in stops:
                signal.signal(stop, previous[stop])


def campaign(directory: Path, seeds: range, profile: str = PROFILE) -> dict:
    """Run ``seeds`` on every engine of ``profile`` and write ``report.json`` in
    ``directory``."""
    from _pietto_execution_source_assurance_probe import manager

    directory.mkdir(mode=0o700)
    report: dict[str, Any] = {
        "profile": profile,
        "seeds": [seeds.start, seeds.stop],
        "corpus_sha256": corpus_digest(seeds, profile),
        "helper_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "status": "STARTED",
        "cases": [],
        "disagreements": [],
    }
    with _engines(directory, directory, report) as (resources, endpoints):
        if profile != PROFILE:
            endpoints["duckdb"] = None  # in process, over the case's own rows
        for seed in seeds:
            case = forms.generate(seed, profile)
            started = time.monotonic()
            for target in TARGETS:
                for sql in table_sql(case, target):
                    manager(resources[target], sql)
            work = directory / "work" / str(seed)
            limited = _observe(case, work / "limited", endpoints)
            full = None
            if case.limit is not None and not promised(case):
                full = _observe(replace(case, limit=None), work / "full", endpoints)
            problems = compare(case, limited, full)
            if profile == forms.TIME:
                problems += against_python(case, limited)
            report["cases"].append(
                {
                    "seed": seed,
                    "form": case.form,
                    "promised": promised(case),
                    "limited": limited,
                    "full": full,
                    "problems": problems,
                    "seconds": round(time.monotonic() - started, 3),
                }
            )
            if problems:
                report["disagreements"].append(seed)
        report["status"] = "COMPLETE"
    return report


# ---- the preregistered plans of one form, tests/_pietto_harness_generated_forms_plan.py ----

SESSIONS = 12  # reader sessions of each engine, each in its own process
HOLD_SECONDS = 840  # from the containers to their removal; a slot's limit is 900
_CLOSING = 75  # of them, for the examples and the cleanup
_EXAMPLES = 120  # at most for the examples; another run of the directory makes more
_CONTAINER = {"--cpus": "8", "--memory": "3g", "--pids-limit": "256"}
_SHAPE = ("clause", "words", "beside", "mode")  # one example of each
_HOLD: dict[str, Any] = {}  # what the reader processes inherit from ``hold``
_SESSION: dict[str, Any] = {}  # one reader process: its connections


def _sized(resource: Any) -> tuple:
    """``_prepare`` in a larger container of the local image only, whose reader
    account sees every table; polls for the server instead of three attempts."""
    import _pietto_target_conformance_resources as owner
    from _pietto_execution_source_assurance_probe import manager

    docker = resource.docker

    def sized(*arguments: str, **options: Any) -> str:
        if "pull" in arguments:
            raise RuntimeError("the pinned image is not on this host")
        if arguments[:2] == ("container", "create"):
            changed = ["--pull=never", *arguments[2:]]
            for option, value in _CONTAINER.items():
                changed[changed.index(option) + 1] = value
            at = changed.index("--tmpfs") + 1
            changed[at] = re.sub(r"size=\d+", "size=1610612736", changed[at])
            arguments = (*arguments[:2], *changed)
        return docker(*arguments, **options)

    resource.docker = sized
    before = owner.CONNECT_CHECKPOINTS, owner.MAX_CONNECT_ATTEMPTS
    owner.CONNECT_CHECKPOINTS = tuple(range(4, owner.STARTUP_SECONDS, 4))
    owner.MAX_CONNECT_ATTEMPTS = len(owner.CONNECT_CHECKPOINTS) + 1
    try:
        endpoint = _prepare(resource)
    finally:
        owner.CONNECT_CHECKPOINTS, owner.MAX_CONNECT_ATTEMPTS = before
    if resource.target == "postgres":
        manager(resource, "GRANT pg_read_all_data TO pietto_query")
    else:
        manager(resource, "GRANT SELECT ON *.* TO 'pietto_query'@'%'")
    return endpoint


class _NotHeld(Exception):
    """The server does not hold the values of a setting."""


def _open(target: str, manager: bool = False) -> Any:
    port, ca_path, passwords = _HOLD["servers"][target]
    if target == "postgres":
        import psycopg

        return psycopg.connect(
            host="127.0.0.1",
            port=port,
            dbname="phase66",
            user="pietto_manager" if manager else "pietto_query",
            password=passwords[not manager],
            autocommit=True,
            options="-c client_encoding=UTF8 -c statement_timeout=10000 -c timezone=UTC",
        )
    import mysql.connector

    return mysql.connector.connect(
        host="127.0.0.1",
        port=port,
        user="root" if manager else "pietto_query",
        password=passwords[not manager],
        autocommit=True,
        use_pure=False,
        raw=True,
        consume_results=True,  # the rows that ``_asked`` leaves unread
        charset="utf8mb4",
        collation="utf8mb4_0900_ai_ci",  # an ordinary client's
        ssl_ca=ca_path,
        ssl_verify_cert=True,
        connection_timeout=20,
        read_timeout=30,  # a stop is not seen before the server has answered
    )


def _decoders() -> dict[int, Any]:
    from mysql.connector.constants import FieldType as kind

    exact = (kind.TINY, kind.SHORT, kind.INT24, kind.LONG, kind.LONGLONG, kind.YEAR)
    return (
        dict.fromkeys(exact, int)
        | dict.fromkeys((kind.FLOAT, kind.DOUBLE), float)
        | {kind.DECIMAL: Decimal, kind.NEWDECIMAL: Decimal}
        | {kind.DATE: date.fromisoformat, kind.DATETIME: datetime.fromisoformat}
    )


def _lost(connection: Any, error: Exception, sql: str) -> None:
    """Raise the error of a statement whose server is gone as one that names the
    statement; an INSERT of many rows by its first ones."""
    held = getattr(connection, "is_connected", lambda: not connection.closed)
    if not held():
        raise ConnectionError(f"{error}: {sql[:9999]}") from None


def _asked(
    target: str, connection: Any, sql: str, known: Any = (), most: int = plans.MAX_ROWS
) -> dict:
    """``{"rows": ...}``, not many more than ``most``, or ``{"fails": kind}`` of
    one statement. PostgreSQL's also has the ``names`` of the columns; MySQL's
    has the ``warnings`` and the hash of the rows as they came, ``key``, and
    leaves out rows whose hash is ``known``. A lost server is raised."""
    if target == "postgres":
        import psycopg

        try:
            rows = []
            with connection.cursor() as cursor:
                for row in cursor.stream(sql):
                    rows.append(row)
                    if len(rows) > most:
                        break
                names = [column.name for column in cursor.description or ()]
            return {"rows": rows, "names": names}
        except psycopg.Error as error:
            _lost(connection, error, sql)
            return {"fails": plans.failure(error.sqlstate, str(error))}
    import mysql.connector

    decoders = _SESSION.setdefault("decoders", _decoders())
    try:
        with connection.cursor() as cursor:
            cursor.execute(sql)
            raw = cursor.fetchmany(most + 1)
            seen: dict[str, Any] = {"key": _hash(raw)}
            if seen["key"] not in known:
                read = [decoders.get(column[1], str) for column in cursor.description]
                try:
                    seen["rows"] = [
                        [None if v is None else f(v.decode()) for f, v in zip(read, r)]
                        for r in raw
                    ]
                except (ArithmeticError, ValueError):
                    return {"fails": "a value that its type does not have"}
            if len(raw) <= most and connection.warning_count:
                cursor.execute("SHOW WARNINGS")
                seen["warnings"] = [int(code) for _, code, _ in cursor.fetchall()]
            return seen
    except mysql.connector.Error as error:
        _lost(connection, error, sql)
        return {"fails": plans.failure(error.errno, str(error.msg))}


def _told(connection: Any, sql: str) -> list:
    """The one row that MySQL answers about its session. A full server can fail
    even that, while others hold the room that it needs, so ask again."""
    for pause in (0, 1, 2, 4, 8):
        time.sleep(pause)
        answer = _asked("mysql", connection, sql)
        if "rows" in answer:
            return answer["rows"][0]
    raise ValueError(f"MySQL does not answer {sql}: {answer['fails']}")


def _session(target: str, setting: str = "", manager: bool = False) -> Any:
    """This process's connection of ``target`` under ``setting``. A new one
    takes the server's global values, which ``hold`` has set, and must read
    them back; and a statement in it, the switches that its hint fixes."""
    key = f"{target} {manager}"
    current, connection = _SESSION.get(key, (None, None))
    if connection is not None and current == setting:
        return connection
    if connection is not None:
        connection.close()
    try:
        connection = _open(target, manager)
    except Exception as error:  # each driver has its own
        raise ConnectionError(f"{target} takes no session: {error}") from None
    if target == "mysql" and manager:
        # The tables of the examples would fill the server's disk with its log,
        # and the server then waits for room, whatever its limits of time say.
        _run(connection, ["SET SESSION sql_log_bin = 0"])
    elif target == "mysql":
        with connection.cursor() as cursor:
            cursor.execute("SET SESSION max_execution_time = 10000")
        for name, value in _HOLD["settings"][setting].items():
            held = _told(connection, f"SELECT @@{name}")[0]
            wanted = {"ON": "1", "OFF": "0"}.get(str(value), str(value)).split(",")
            if not set(wanted) <= set(str(held).split(",")):
                raise _NotHeld(f"{setting}: {name} is {held}")
        for switches in _HOLD["fixed"]:
            hint = f"/*+ SET_VAR(optimizer_switch='{switches}') */"
            held = _told(connection, f"SELECT {hint} @@optimizer_switch")[0]
            if not set(switches.split(",")) <= set(held.split(",")):
                raise _NotHeld(f"{setting}: with {switches} a statement has {held}")
        if setting in plans.MEASURED:
            first = _status(connection, setting)
            _SESSION["cost"] = _status(connection, setting) - first
    _SESSION[key] = setting, connection
    return connection


def _status(connection: Any, setting: str) -> int:
    """What the session has of the thing that ``setting`` is there for, that of
    the question itself among them."""
    status = f"SHOW SESSION STATUS LIKE '{plans.MEASURED[setting]}'"
    return int(_told(connection, status)[1])


def _spelled(target: str, sql: str, index: int | str) -> str:
    """The statement over the tables ``index`` instead of ``app``'s."""
    quote = '"' if target == "postgres" else "`"
    return sql.replace(f"{quote}app{quote}.", f"{quote}d{index}{quote}.")


def _held(fields: tuple, data: plans.Data, target: str, index: int | str) -> list[str]:
    """Statements that make the namespace ``d<index>`` with the data's tables."""
    keys = ", PRIMARY KEY (id)" if data.keyed else ""
    if keys and target == "mysql":
        for name, kind, _ in fields[1:]:
            wide = plans._length(kind) > 768  # 3,072 bytes, the longest index key
            keys += f", INDEX ({name}{'(99)' if wide else ''})"
    space = f"{'SCHEMA' if target == 'postgres' else 'DATABASE'} d{index}"
    tables = {"t": list(data.t), "u": list(data.u)}
    # Else PostgreSQL's autovacuum gives a statement another plan between two passes.
    analyze = "ANALYZE" if target == "postgres" else "ANALYZE TABLE"
    return [
        f"CREATE {space}",
        *_tables(fields, tables, target, f"d{index}", keys),
        f"{analyze} d{index}.t",
        f"{analyze} d{index}.u",
    ]


def _run(connection: Any, statements: list[str]) -> None:
    for sql in statements:
        try:
            with connection.cursor() as cursor:
                cursor.execute(sql)
                if cursor.description:
                    cursor.fetchall()
        except Exception as error:  # each driver has its own
            _lost(connection, error, sql)
            raise


def _load(job: tuple[str, int]) -> None:
    """Write one ``Data`` as the tables of its own namespace and read it back."""
    target, index = job
    fields, data = _HOLD["data"][index]
    connection = _session(target, manager=True)
    _run(connection, _held(fields, data, target, index))
    for name, rows in (("t", data.t), ("u", data.u)):
        read = f"SELECT * FROM d{index}.{name}"
        held = _asked(target, connection, read, most=len(rows)).get("rows", ())
        found, wrote = (
            sorted(repr(list(map(plans.normal, row))) for row in part)
            for part in (held, rows)
        )
        if found != wrote:
            raise ValueError(f"{target} does not hold the rows of {data.name}.{name}")


def _hash(rows: list) -> bytes:
    # Version 2 writes equal values alike; repr() takes six times as long.
    return hashlib.sha256(marshal.dumps(rows, 2)).digest()[:16]


def _postgres(program: Any, sql: dict, index: int | str, held: tuple) -> dict:
    """PostgreSQL's result over the tables ``index``, which hold ``held``, the
    fields and the data, with the members of its classes of rows."""
    session = _session("postgres")
    one = _asked("postgres", session, _spelled("postgres", sql["postgres"], index))
    if "members" in sql:
        query = _spelled("postgres", sql["members"], index)
        members = _asked("postgres", session, query, most=sys.maxsize)
        if "rows" in members:  # or no class is known, and every rounding counts
            one["members"] = members
    elif program.sums:
        one["members"] = plans.values_named(program, *held)
    return one


# What PostgreSQL leaves unjudged on a table.
_UNREAD = (
    *plans._SERVERS_OWN,
    "more rows than are read",
    "fewer columns than `sums` names",
)


def _reference(job: tuple[int, list[int]]) -> list[dict]:
    """PostgreSQL's result of a statement on each of the tables: its kind of
    failure, or the hash of its rows, which no result has where a zero is wrong."""
    number, indices = job
    program, sql = _HOLD["statements"][number]
    seen = []
    for index in indices:
        text = _spelled("postgres", sql["postgres"], index)
        one = _asked("postgres", _session("postgres"), text)
        if len(one.get("rows", ())) > plans.MAX_ROWS:
            one = {"fails": _UNREAD[-2]}
        elif one.get("rows") and max(program.sums, default=0) >= len(one["rows"][0]):
            one = {"fails": _UNREAD[-1]}
        elif "rows" in one:
            wrong = plans.wrong_zero(program, one["rows"])
            key = b"" if wrong else _hash(plans.canonical(program, one["rows"]))
            one = {"key": key}
        seen.append(one)
    return seen


def _observed(job: tuple[str, int, list[tuple]]) -> tuple:
    """MySQL's results of a statement under a setting on each of the tables,
    as (outcome, ``key`` of rows that are the same, the failures behind it), with
    its warnings, the steps of its plans and, of its runs over many rows, how many
    did what the setting is there for."""
    setting, number, wanted = job
    program, sql = _HOLD["statements"][number]
    outcomes, wrote = [], [0, 0]
    warned: Counter = Counter()
    steps: Counter = Counter()
    for index, reference in wanted:
        text = _spelled("mysql", sql["mysql"], index)
        data = _HOLD["data"][index][1]
        measured = setting in plans.MEASURED and len(data.t) >= 1000
        connection = _session("mysql", setting)
        before = _status(connection, setting) if measured else 0
        seen = _asked("mysql", connection, text, reference.get("known", ()))
        if measured:
            spent = _status(connection, setting) - before
            wrote = [wrote[0] + (spent > _SESSION["cost"]), wrote[1] + 1]
        warned.update(seen.get("warnings", ()))
        if data.explained:
            tree = _asked("mysql", connection, f"EXPLAIN FORMAT=TREE {text}")
            steps.update(plans.steps(tree["rows"][0][0]) if "rows" in tree else ())
        if "key" in seen and (
            "rows" not in seen  # these bytes were the same in an earlier setting
            or "key" in reference
            and _hash(plans.canonical(program, seen["rows"])) == reference["key"]
        ):
            outcomes.append(("same", seen["key"], ""))
            continue
        # The bytes differ, or one fails: now by the whole rule.
        one = _postgres(program, sql, index, _HOLD["data"][index])
        words = plans.difference(program, one, seen)
        most = max(len(side.get("rows", ())) for side in (one, seen))
        if "fails" in reference and most > plans.MAX_ROWS:
            # The answer that did not fail is cut, and may yet fail: MySQL's after
            # the rows read here, PostgreSQL's under its plan of a moment ago.
            words = "left to the plan"
        same = "both fail" if "fails" in seen else "same"
        why = " / ".join(side["fails"] for side in (one, seen) if "fails" in side)
        key = None if words else seen.get("key")
        outcomes.append((words or same, key, why))
    return number, outcomes, warned, steps, wrote


def _example(number: int, index: int, setting: str, words: str, end: float) -> dict:
    """The difference on as few rows as still show it, in the scratch ``dx``."""
    program, sql = _HOLD["statements"][number]
    fields, data = _HOLD["data"][index]
    shown: dict[str, dict] = {}
    for target in TARGETS:
        old = "SCHEMA" if target == "postgres" else "DATABASE"
        cascade = " CASCADE" if target == "postgres" else ""
        made = [f"DROP {old} IF EXISTS dx{cascade}"]
        made += _held(fields, replace(data, t=(), u=()), target, "x")
        _run(_session(target, manager=True), made)

    def shows(t: tuple, u: tuple) -> bool:
        rows = replace(data, t=t, u=u)
        for target in TARGETS:
            held = _held(fields, rows, target, "x")
            fill = [sql for sql in held if sql.startswith("INSERT")]
            fill[:0] = ["DELETE FROM dx.t", "DELETE FROM dx.u"]
            _run(_session(target, manager=True), fill)
        text = _spelled("mysql", sql["mysql"], "x")
        seen = {
            "postgres": _postgres(program, sql, "x", (fields, rows)),
            "mysql": _asked("mysql", _session("mysql", setting), text),
        }
        shown[repr((t, u))] = seen
        return plans.difference(program, seen["postgres"], seen["mysql"]) == words

    optional = [i for i, (_, _, null) in enumerate(fields) if null]
    end = min(end, time.monotonic() + 15)
    t, u = plans.shrunk(
        (data.t, data.u), optional, shows, lambda: time.monotonic() > end
    )
    again = shows(t, u)
    if not again:
        t, u = data.t, data.u
        again = shows(t, u)
    seen = shown[repr((t, u))]
    return {
        "clause": program.clause,
        "beside": program.beside,
        "setting": setting,
        "words": words,
        "again": again,
        "data": data.name,
        "program": program.text,
        "sql": sql,
        "fields": [name for name, _, _ in fields],
        "t": [list(map(plans.normal, row)) for row in t],
        "u": [list(map(plans.normal, row)) for row in u],
        "results": {
            target: one.get("fails")
            or [list(map(plans.normal, r)) for r in one["rows"]]
            for target, one in seen.items()
        },
    }


@contextmanager
def _unstopped() -> Iterator[None]:
    """The stops of ``_engines`` wait until the body is over: below the start of a
    process one would hide the process, and below the finalizers of its objects
    Python drops the exception, and the stop with it."""
    stops = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)
    before = signal.pthread_sigmask(signal.SIG_BLOCK, stops)
    try:
        yield
    finally:
        signal.pthread_sigmask(signal.SIG_SETMASK, before)


def _read(pipe: Any, inherited: list) -> None:
    """A reader process: one job after another until the hold ends or is gone.
    From ``_unstopped`` it blocks the stops that a closing session sends to every
    process of the group: ``hold`` alone cleans up, and kills its readers."""
    for other in inherited:  # or a killed hold would leave its pipes open
        other.close()
    while True:
        try:
            call, job = pipe.recv()
        except EOFError:
            return
        try:
            done = call(job)
        except (ConnectionError, _NotHeld) as error:
            done = error
        except Exception as error:
            done = RuntimeError(f"{type(error).__name__}: {error}")
        pipe.send(done)


class _Readers:
    """The reader processes of a hold. Each has a pipe of its own, so that none
    holds a lock that the others or the end of the hold would wait for."""

    def __init__(self, count: int) -> None:
        self.held: dict[Any, Any] = {}
        try:
            self._start(count)
        except BaseException:
            self.__exit__()
            raise

    @_unstopped()
    def _start(self, count: int) -> None:
        fork = multiprocessing.get_context("fork")
        for _ in range(count):
            mine, theirs = fork.Pipe()
            reader = fork.Process(target=_read, args=(theirs, [mine, *self.held]))
            reader.start()
            theirs.close()
            self.held[mine] = reader

    def __enter__(self) -> _Readers:
        return self

    @_unstopped()
    def __exit__(self, *_: object) -> None:
        for reader in self.held.values():
            reader.kill()
        for reader in self.held.values():
            reader.join()
        self.held.clear()

    def map(self, call: Any, jobs: list, end: float) -> list:
        """The results in the order of the jobs; a TimeoutError at ``end``. After
        a failure no other job starts, and those that run end first, so a crash
        names the statement of each session."""
        results: list[Any] = [None] * len(jobs)
        left, idle = iter(enumerate(jobs)), list(self.held)
        busy: dict[Any, int] = {}
        failed = False
        while True:
            for pipe in idle:
                for number, job in itertools.islice(left, not failed):
                    pipe.send((call, job))
                    busy[pipe] = number
            if not busy:
                break
            idle = list[Any](wait(list(busy), max(0.0, end - time.monotonic())))
            if not idle:
                raise TimeoutError("the time of the hold is over")
            for pipe in idle:
                number = busy.pop(pipe)
                try:
                    results[number] = pipe.recv()
                except EOFError:
                    results[number] = RuntimeError(f"a reader died: {jobs[number]}")
                failed = failed or isinstance(results[number], Exception)
        errors = [one for one in results if isinstance(one, Exception)]
        lost = [str(error) for error in errors if isinstance(error, ConnectionError)]
        if lost:
            raise ConnectionError("the server went away below " + "; ".join(lost))
        if errors:
            raise errors[0]
        return results


def _set(resource: Any, setting: str) -> None:
    """The server's global values, which every later session takes: those of the
    setting, and of the names that the others turn the defaults."""
    from _pietto_execution_source_assurance_probe import manager

    settings = _HOLD["settings"]
    for name in sorted({name for values in settings.values() for name in values}):
        manager(resource, f"SET GLOBAL {name} = DEFAULT")
    for name, value in settings[setting].items():
        manager(resource, f"SET GLOBAL {name} = {value!r}")


def _references(
    readers: Any, statements: list, held: list[dict[int, str]], end: float
) -> tuple[dict, list]:
    """For each statement the tables it is judged on, each with PostgreSQL's
    result; and what is not judged."""
    data = _HOLD["data"]
    jobs = [
        (n, [i for i in held[plan] if plans.judges(program, data[i][1])])
        for n, (plan, program, _, _) in enumerate(statements)
    ]
    wanted: dict[int, list] = {}
    unjudged = []
    for (number, indices), results in zip(jobs, readers.map(_reference, jobs, end)):
        plan, program, mode, _ = statements[number]
        wanted[number] = []
        for i, one in zip(indices, results):
            if one.get("fails") in _UNREAD:
                where = [program.clause, program.beside, mode, held[plan][i]]
                unjudged.append([plan, *where, one["fails"]])
            else:
                wanted[number].append((i, one))
    return wanted, unjudged


def _pass(readers: Any, jobs: list, report: dict, statements: list, end: float) -> None:
    """Run one setting and tally its outcomes; all of its statements, or, at
    the ``end`` of the time, none."""
    results = readers.map(_observed, jobs, end)
    cells: Counter = Counter()
    judged = [set(record["judged"]) for record in report["plans"]]
    for (setting, _, wanted), (number, outcomes, warned, steps, wrote) in zip(
        jobs, results
    ):
        plan, program, mode, _ = statements[number]
        record = report["plans"][plan]
        taken = record["steps"].setdefault(setting, {})
        for step, count in steps.items():
            taken[step] = taken.get(step, 0) + count
        if setting in plans.MEASURED:
            before = record["written"].get(setting, (0, 0))
            record["written"][setting] = [a + b for a, b in zip(before, wrote)]
        where = plan, program.clause, program.beside, mode, setting
        for (index, one), (outcome, key, why) in zip(wanted, outcomes):
            cells[*where, outcome] += 1
            if key:  # the next settings mostly give the same bytes
                one.setdefault("known", set()).add(key)
            if _HOLD["data"][index][1].t and outcome not in plans.UNJUDGED:
                judged[plan].add(number)
            if outcome not in plans.ALIKE:
                name = _HOLD["names"][plan][index]
                found = [number, index, name, setting, outcome, why]
                record["differences"].append(found)
        for code, count in warned.items():
            cells[*where, f"warning {code}"] += count
    for (plan, *where), count in sorted(cells.items()):
        report["plans"][plan]["cells"].append([*where, count])
    for record, numbers in zip(report["plans"], judged):
        record["judged"] = sorted(numbers)


def _examples(record: dict, statements: list, resource: Any, end: float) -> None:
    """An example of each clause, neighbour, mode and outcome that has none, on
    the smallest tables and in the plainest setting that showed it; each clause
    and outcome before a second of the same, until the ``end`` of the time."""

    def shape(found: list) -> tuple:
        _, program, mode, _ = statements[found[0]]
        return program.clause, found[4], program.beside, mode

    def plainness(found: list) -> tuple:
        number, index, _, setting, *_ = found
        _, program, _, sql = statements[number]
        size = len(_HOLD["data"][index][1].t)
        return size, bool(program.beside), setting != "default", len(sql["mysql"])

    have = {tuple(one[k] for k in _SHAPE) for one in record["examples"]}
    chosen: dict[tuple, list] = {}
    for found in sorted(record["differences"], key=plainness):
        if shape(found) not in have:
            chosen.setdefault(shape(found), found)
    first = {key[:2]: key for key in reversed(chosen)}
    for key in sorted(chosen, key=lambda key: first[key[:2]] != key):
        if time.monotonic() > end:
            return
        number, index, name, setting, words, _ = chosen[key]
        _set(resource, setting)
        shown = _example(number, index, setting, words, end)
        shown |= {"mode": statements[number][2], "data": name}
        record["examples"].append(shown)


def hold(directory: Path, seconds: float = HOLD_SECONDS) -> dict:
    """Run the prepared plans of ``directory`` in one hold of both slots:
    PostgreSQL's results, then each MySQL setting that is not done yet while
    time is left, then a small example of each kind of difference."""
    started = clock = time.monotonic()
    end = started + seconds - _CLOSING
    report, opened, statements = plans.opened(directory)
    records, order = report["plans"], plans.merged_settings(opened)
    record: dict[str, Any] = {"started": plans.stamp(), "seconds": {}, "problems": []}
    report["holds"].append(record)
    report["status"] = "PARTIAL"
    _write(report, directory)  # the digests, before the first statement runs
    tables: dict[str, int] = {}
    data: list = []
    held: list[dict[int, str]] = []
    for plan in opened:
        held.append({})  # its tables, with its own names for them
        for each in plans.data(plan):
            # By their text: as values, -0.0 == 0.0 would join two tables.
            key = repr((plan.fields, each.t, each.u, each.keyed, each.values))
            if key not in tables:
                tables[key] = len(data)
                data.append((plan.fields, each))
            held[-1].setdefault(tables[key], each.name)
    work = directory / f"hold-{len(report['holds'])}"
    work.mkdir(mode=0o700)

    def note(what: str) -> None:
        nonlocal clock
        now = time.monotonic()
        record["seconds"][what] = round(now - clock, 1)
        print(f"{now - started:6.1f} s  {what}", flush=True)
        clock = now

    def compare(readers: _Readers, mysql: Any) -> None:
        loads = [(target, i) for i in range(len(data)) for target in TARGETS]
        readers.map(_load, loads, end)
        note("tables")
        wanted, unjudged = _references(readers, statements, held, end)
        for index, one in enumerate(records):
            one["not judged"] = [row for i, *row in unjudged if i == index]
        note("PostgreSQL")
        longest = 0.0
        for name, values in order.items():
            due = [
                name in plans.settings(plan) and name not in one["done"]
                for plan, one in zip(opened, records)
            ]
            if not any(due):
                continue
            if clock + longest > end:
                break
            jobs = []
            for n, (plan, program, _, sql) in enumerate(statements):
                if due[plan] and plans.applies(sql["mysql"], values):
                    each = [
                        (i, one)
                        for i, one in wanted[n]
                        if plans.judges(program, data[i][1], name)
                    ]
                    jobs.append((name, n, each))
            _set(mysql, name)
            try:
                _pass(readers, jobs, report, statements, end)
            except _NotHeld as error:
                record["problems"].append(str(error))
                continue
            for one, now in zip(records, due):
                one["done"] += [name] * now
            note(name)
            longest = max(longest, record["seconds"][name])
            _write(report, directory)

    try:
        with _engines(directory, work, report, _sized) as (resources, _):
            note("containers")
            _SESSION.clear()
            _HOLD.update(
                servers={
                    target: (r.port, str(r.ca_path), r._passwords)
                    for target, r in resources.items()
                },
                data=data,
                names=held,
                statements=[(program, sql) for _, program, _, sql in statements],
                settings=order,
                fixed=sorted(
                    {plans.fixed(sql["mysql"]) for *_, sql in statements} - {""}
                ),
            )
            with _Readers(SESSIONS) as readers:
                try:
                    compare(readers, resources["mysql"])
                except TimeoutError:
                    last = [*record["seconds"]][-1]
                    record["problems"].append(f"the time was over after {last!r}")
            over = min(end + 45, time.monotonic() + _EXAMPLES)
            for left, one in zip(range(len(records), 0, -1), records):
                now = time.monotonic()
                until = now + (over - now) / left
                _examples(one, statements, resources["mysql"], until)
                _write(report, directory)
            note("examples")
            if all(
                set(plans.settings(p)) <= set(o["done"])
                for p, o in zip(opened, records)
            ):
                report["status"] = "COMPLETE"
    except BaseException as error:
        text = f"{type(error).__name__}: {error}"
        if isinstance(error, ConnectionError):
            record["crash"] = text
        else:
            record["problems"].append(text)
        _write(report, directory)
        raise
    return report


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--first", type=int, default=SEEDS.start)
    parser.add_argument("--stop", type=int, default=SEEDS.stop)
    profiles = (PROFILE, forms.DECIMAL, forms.TIME)
    parser.add_argument("--profile", choices=profiles, default=PROFILE)
    args = parser.parse_args(argv)
    report = campaign(args.directory, range(args.first, args.stop), args.profile)
    print(report["status"], len(report["cases"]), report.get("disagreements"))
    return 0 if report["status"] == "COMPLETE" and not report["disagreements"] else 1


if __name__ == "__main__":  # explicit native entry point
    raise SystemExit(main())

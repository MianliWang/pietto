"""The calendar calls on Date and Timestamp in SQL emission, per target and mode.

`check` admits the calendar parts, `months_between`, `add_months` of a
Timestamp and the `quarter`, `week` and `second` truncation units; until each
target has its SQL, `emit-sql` refuses every one of them with the blocker an
unsupported call already gets: PIE-B1000 in a single file, PIE-B1003 in a
project.
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_duckdb as duckdb
import _pietto_sql_emission as probe
import _pietto_sql_sqlite as sqlite
from _pietto_cli_public import check, emit_sql
from pietto.compiler import compile_sql

FORMS = (
    "quarter(d)",
    "weekday(ts)",
    "day_of_year(d)",
    "iso_year(ts)",
    "iso_week(d)",
    "second(ts)",
    "microsecond(ts)",
    "months_between(d, d)",
    "months_between(ts, ts)",
    "add_months(ts, 1)",
    'date_trunc("quarter", d)',
    'date_trunc("week", ts)',
    'date_trunc("second", ts)',
)
UNITS = {
    'date_trunc("quarter", d)',
    'date_trunc("week", ts)',
    'date_trunc("second", ts)',
}
FIELDS = (("id", "Int", False), ("ts", "Timestamp", False), ("d", "Date", False))


def _file(family: str) -> str:
    return (
        "shape Row:\n    id: Int\n    ts: Timestamp\n    d: Date\n"
        f'source rows: Row = {family}.table("rows")\n'
    )


def _body(form: str) -> str:
    return f"    from rows\n    select:\n        v = {form}\n"


@pytest.mark.parametrize("dialect", ("postgres", "mysql", "sqlite"))
@pytest.mark.parametrize("form", FORMS)
def test_a_single_file_checks_each_form_and_refuses_its_sql(
    tmp_path: Path, dialect: str, form: str
) -> None:
    text = _file(dialect) + "query result:\n" + _body(form)
    assert check(tmp_path, text).json["diagnostics"] == []
    emitted = emit_sql(tmp_path, text, dialect, "--format", "json")
    assert emitted.code == 1
    assert [d["code"] for d in emitted.json["diagnostics"]] == ["PIE-B1000"]
    assert emitted.json["artifacts"] == []


def test_a_single_file_names_why_it_refuses(tmp_path: Path) -> None:
    def refusal(dialect: str, form: str) -> str:
        text = _file(dialect) + "query result:\n" + _body(form)
        (diagnostic,) = emit_sql(tmp_path, text, dialect, "--format", "json").json[
            "diagnostics"
        ]
        return diagnostic["message"].split(". ", 1)[1]

    assert refusal("postgres", "quarter(d)") == (
        "Unsupported PostgreSQL function call: quarter"
    )
    assert refusal("mysql", "months_between(ts, ts)") == (
        "Unsupported MySQL function call: months_between"
    )
    # A Timestamp's month arithmetic is no Date's: it is refused, never cast.
    assert refusal("postgres", "add_months(ts, 1)") == (
        "PostgreSQL function add_months has an invalid typed shape"
    )
    assert refusal("mysql", "add_months(ts, 1)") == (
        "MySQL function add_months has an invalid typed shape"
    )
    assert refusal("postgres", 'date_trunc("week", d)') == (
        "PostgreSQL function date_trunc unit is unsupported"
    )
    assert refusal("sqlite", "weekday(ts)") == (
        "SQLite single-file SQL has no function weekday yet"
    )


def _project(tmp_path: Path, target: str, body: str) -> dict[str, Any]:
    header = (
        "shape Row:\n    id: Int\n    ts: Timestamp\n    d: Date\n"
        + ("    row_key = unique(id)\n" if target == "sqlite" else "")
        + "\n"
    )
    if target in ("postgres", "mysql"):
        _, data = probe.temporal_case(tmp_path, target, body, entry="query result:")
        return json.loads(data)
    body = "query result:\n" + body
    if target == "duckdb":
        root = duckdb.write(
            tmp_path / "project",
            body,
            duckdb.contract(duckdb.source_entry("rows", FIELDS)),
            header + 'source rows: Row = duckdb.arrow("rows")\n',
        )
    else:
        root = sqlite.write(
            tmp_path / "project",
            body,
            sqlite.contract(sqlite.source_entry("rows", FIELDS)),
            header + 'source rows: Row = sqlite.table("rows")\n',
        )
    emission = compile_sql(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
    )
    return json.loads(emission.document)


@pytest.mark.parametrize("target", ("postgres", "mysql", "duckdb", "sqlite"))
@pytest.mark.parametrize("form", FORMS)
def test_a_project_checks_each_form_and_blocks_its_sql(
    tmp_path: Path, target: str, form: str
) -> None:
    document = _project(tmp_path, target, _body(form))
    detail = {
        "duckdb": "duckdb_projection_not_admitted",
        "sqlite": "sqlite_expression_not_admitted",
    }.get(
        target,
        "date_trunc_unit_not_a_static_supported_text"
        if form in UNITS
        else "scalar_call_signature_not_admitted",
    )
    assert (document["status"], document["diagnostics"], document["artifact"]) == (
        "BLOCKED",
        [],
        None,
    )
    assert [(b["code"], b["subject"]["detail"]) for b in document["blockers"]] == [
        ("PIE-B1003", detail)
    ]


# Elsewhere than as a SELECT item a call is blocked with the detail its position
# gives, which an ORDER BY key gets whatever it computes.
@pytest.mark.parametrize(
    ("target", "body", "details"),
    [
        (
            "postgres",
            "    where quarter(d) == 1\n    select:\n        id\n",
            ["scalar_call_signature_not_admitted"],
        ),
        (
            "postgres",
            "    select:\n        id\n    order by:\n        quarter(d)\n",
            ["order_expression_requires_established_port"],
        ),
        (
            "mysql",
            '    select:\n        id\n    order by:\n        date_trunc("week", ts)\n',
            ["order_expression_requires_established_port"],
        ),
        (
            "duckdb",
            "    where quarter(d) == 1\n    select:\n        id\n",
            ["duckdb_filter_not_admitted"],
        ),
        (
            "duckdb",
            "    select:\n        id\n    order by:\n        quarter(d)\n",
            ["duckdb_order_not_admitted"],
        ),
        (
            "duckdb",
            "    select:\n        r = row_number() window(partition by quarter(d) order by id)\n",
            ["duckdb_projection_not_admitted"],
        ),
        (
            "sqlite",
            "    where quarter(d) == 1\n    select:\n        id\n",
            ["sqlite_expression_not_admitted"],
        ),
        (
            "sqlite",
            "    select:\n        id\n    order by:\n        quarter(d)\n",
            ["sqlite_order_not_admitted"],
        ),
        (
            "sqlite",
            "    select:\n        r = row_number() window(partition by quarter(d) order by id)\n",
            ["sqlite_window_not_admitted", "sqlite_expression_not_admitted"],
        ),
    ],
    ids=(
        "postgres-where",
        "postgres-order",
        "mysql-order",
        "duckdb-where",
        "duckdb-order",
        "duckdb-window",
        "sqlite-where",
        "sqlite-order",
        "sqlite-window",
    ),
)
def test_a_project_blocks_each_position_with_its_own_detail(
    tmp_path: Path, target: str, body: str, details: list[str]
) -> None:
    document = _project(tmp_path, target, "    from rows\n" + body)
    assert (document["status"], document["diagnostics"]) == ("BLOCKED", [])
    assert [b["subject"]["detail"] for b in document["blockers"]] == details

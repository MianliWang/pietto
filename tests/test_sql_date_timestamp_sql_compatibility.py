from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest

import _pietto_cli_public as cli_public

EVENT_SHAPE = (
    "shape Event:\n"
    "    category: Text\n"
    "    event_date: Date | None\n"
    "    required_event_date: Date\n"
    "    created_at: Timestamp\n"
    "    optional_created_at: Timestamp | None\n"
    "    amount: Int\n"
)


def test_semantic_date_timestamp_field_and_nullability_matrix_is_locked(
    tmp_path: Path,
) -> None:
    columns = _columns(
        tmp_path,
        _projected_source(
            "postgres.table",
            "event_date\n"
            "        required_event_date\n"
            "        created_at\n"
            "        optional_created_at",
        ),
    )

    assert columns == {
        "event_date": ("builtin", "Date", "nullable"),
        "required_event_date": ("builtin", "Date", "non_null"),
        "created_at": ("builtin", "Timestamp", "non_null"),
        "optional_created_at": ("builtin", "Timestamp", "nullable"),
    }


def test_semantic_date_timestamp_extrema_matrix_is_locked(tmp_path: Path) -> None:
    columns = _columns(
        tmp_path,
        _projected_source(
            "postgres.table",
            "first_event_date = min(event_date)\n"
            "        latest_event_date = max(event_date)\n"
            "        first_created_at = min(created_at)\n"
            "        latest_created_at = max(created_at)\n"
            "        first_qualified_date = min(events.event_date)\n"
            "        latest_qualified_created = max(events.created_at)",
        ),
    )

    assert columns == {
        "first_event_date": ("builtin", "Date", "nullable"),
        "latest_event_date": ("builtin", "Date", "nullable"),
        "first_created_at": ("builtin", "Timestamp", "nullable"),
        "latest_created_at": ("builtin", "Timestamp", "nullable"),
        "first_qualified_date": ("builtin", "Date", "nullable"),
        "latest_qualified_created": ("builtin", "Timestamp", "nullable"),
    }

    # The refused argument reports once and nothing cascades from its output.
    assert _error_codes(
        tmp_path,
        _projected_source("postgres.table", "value = min(event_date == event_date)"),
    ) == ["PIE-S2314"]


def test_ir_date_timestamp_extrema_aggregate_calls_match_semantics(
    tmp_path: Path,
) -> None:
    for grouped in (False, True):
        source = _extrema_source("postgres.table", grouped=grouped)
        columns = _columns(tmp_path, source)
        sql = _emit(tmp_path, source, "postgres")

        if grouped:
            assert columns.pop("category") == ("builtin", "Text", "non_null")
            assert sql.endswith('\nGROUP BY\n    "category"')
        for name, function, argument, type_name in (
            ("first_event_date", "MIN", "event_date", "Date"),
            ("latest_event_date", "MAX", "event_date", "Date"),
            ("first_created_at", "MIN", "created_at", "Timestamp"),
            ("latest_created_at", "MAX", "created_at", "Timestamp"),
        ):
            assert columns[name] == ("builtin", type_name, "nullable")
            assert f'    {function}("{argument}") AS "{name}"' in sql


def test_postgres_and_private_mysql_date_timestamp_extrema_sql_is_stable(
    tmp_path: Path,
) -> None:
    cases: tuple[tuple[str, tuple[str, ...]], ...] = (
        (
            "postgres",
            (
                'MIN("event_date") AS "first_event_date"',
                'MAX("event_date") AS "latest_event_date"',
                'MIN("created_at") AS "first_created_at"',
                'MAX("created_at") AS "latest_created_at"',
                'MIN("events"."event_date") AS "first_qualified_date"',
                'MAX("events"."created_at") AS "latest_qualified_created"',
            ),
        ),
        (
            "mysql",
            (
                "MIN(`event_date`) AS `first_event_date`",
                "MAX(`event_date`) AS `latest_event_date`",
                "MIN(`created_at`) AS `first_created_at`",
                "MAX(`created_at`) AS `latest_created_at`",
                "MIN(`events`.`event_date`) AS `first_qualified_date`",
                "MAX(`events`.`created_at`) AS `latest_qualified_created`",
            ),
        ),
    )

    for dialect, expected_fragments in cases:
        sql = _emit(
            tmp_path, _extrema_source(f"{dialect}.table", grouped=False), dialect
        )

        for fragment in expected_fragments:
            assert fragment in sql
        for forbidden in (
            "CAST(",
            "::",
            "AT TIME ZONE",
            "DATE_TRUNC",
            "EXTRACT(",
            "INTERVAL",
            "DATETIME",
            "TIMESTAMP(",
            "TIMEZONE",
            "PRECISION",
        ):
            assert forbidden not in sql.upper()


def test_date_timestamp_count_and_count_distinct_current_behavior_is_locked(
    tmp_path: Path,
) -> None:
    cases: tuple[tuple[str, tuple[str, ...]], ...] = (
        (
            "postgres",
            (
                'COUNT("event_date") AS "count_date"',
                'COUNT("created_at") AS "count_timestamp"',
                'COUNT(DISTINCT "event_date") AS "unique_date"',
                'COUNT(DISTINCT "created_at") AS "unique_timestamp"',
            ),
        ),
        (
            "mysql",
            (
                "COUNT(`event_date`) AS `count_date`",
                "COUNT(`created_at`) AS `count_timestamp`",
                "COUNT(DISTINCT `event_date`) AS `unique_date`",
                "COUNT(DISTINCT `created_at`) AS `unique_timestamp`",
            ),
        ),
    )

    for dialect, expected_fragments in cases:
        sql = _emit(
            tmp_path,
            _projected_source(
                f"{dialect}.table",
                "count_date = count(event_date)\n"
                "        count_timestamp = count(created_at)\n"
                "        unique_date = count_distinct(event_date)\n"
                "        unique_timestamp = count_distinct(created_at)",
            ),
            dialect,
        )

        for fragment in expected_fragments:
            assert fragment in sql


def test_date_timestamp_generic_comparison_posture_is_locked(tmp_path: Path) -> None:
    source = _projected_source(
        "postgres.table",
        "same_date = event_date == event_date\n"
        "        before_created = created_at < created_at",
    )

    assert _columns(tmp_path, source) == {
        "same_date": ("builtin", "Bool", "nullable"),
        "before_created": ("builtin", "Bool", "non_null"),
    }
    sql = _emit(tmp_path, source, "postgres")
    assert '    "event_date" = "event_date" AS "same_date",\n' in sql
    assert '    "created_at" < "created_at" AS "before_created"\n' in sql


@pytest.mark.parametrize(
    ("projection", "expected_code"),
    [
        ("value = event_date + 1", "PIE-S2105"),
        ("value = created_at + 1", "PIE-S2105"),
        ("value = event_date + event_date", "PIE-S2105"),
        ("value = created_at + created_at", "PIE-S2105"),
        ('value = Date("2024-01-01")', "PIE-S2103"),
        ('value = Timestamp("2024-01-01T00:00:00")', "PIE-S2103"),
    ],
)
def test_temporal_arithmetic_literals_and_functions_fail_closed(
    projection: str,
    expected_code: str,
    tmp_path: Path,
) -> None:
    # The value's type stays unknown, so nothing cascades from it.
    assert _error_codes(tmp_path, _projected_source("postgres.table", projection)) == [
        expected_code
    ]


TYPE_HINTS = {
    "DateTime": "; did you mean `Timestamp`?",
    "Interval": "; did you mean `Duration`?",
}


@pytest.mark.parametrize("type_name", ["DateTime", "Time", "Interval"])
def test_temporal_type_names_remain_unsupported(type_name: str, tmp_path: Path) -> None:
    run = cli_public.check(
        tmp_path,
        "shape TemporalBoundary:\n"
        f"    value: {type_name}\n"
        'source events: TemporalBoundary = postgres.table("events")\n'
        "table projected:\n"
        "    from events\n"
        "    select:\n"
        "        value\n",
    )

    assert run.code == 1
    assert [(item["code"], item["message"]) for item in run.json["diagnostics"]] == [
        ("PIE-S2002", f"Unknown type: {type_name}{TYPE_HINTS.get(type_name, '')}")
    ]


def test_static_audit_no_temporal_runtime_or_metadata_surface_was_added(
    tmp_path: Path,
) -> None:
    """The one zone conversion is `now()`, which reads the statement start in
    UTC whatever the session zone; MySQL converts no zone at all."""
    source = _projected_source("postgres.table", "stamp = now()")

    postgres = _emit(tmp_path, source, "postgres")
    mysql = _emit(tmp_path, source.replace("postgres.table", "mysql.table"), "mysql")

    assert postgres.count("AT TIME ZONE") == 1
    assert "(statement_timestamp() AT TIME ZONE 'UTC')" in postgres
    assert "AT TIME ZONE" not in mysql


def _projected_source(connector: str, projections: str) -> str:
    return (
        EVENT_SHAPE
        + f'source events: Event = {connector}("events")\n'
        + "table projected:\n"
        + "    from events\n"
        + "    select:\n"
        + f"        {projections}\n"
    )


def _extrema_source(connector: str, *, grouped: bool) -> str:
    projections = (
        "        category\n"
        "        first_event_date = min(event_date)\n"
        "        latest_event_date = max(event_date)\n"
        "        first_created_at = min(created_at)\n"
        "        latest_created_at = max(created_at)\n"
        if grouped
        else "        first_event_date = min(event_date)\n"
        "        latest_event_date = max(event_date)\n"
        "        first_created_at = min(created_at)\n"
        "        latest_created_at = max(created_at)\n"
        "        first_qualified_date = min(events.event_date)\n"
        "        latest_qualified_created = max(events.created_at)\n"
    )
    group_by = "    group by:\n        category\n" if grouped else ""
    return (
        EVENT_SHAPE
        + f'source events: Event = {connector}("events")\n'
        + "table extrema:\n"
        + "    from events\n"
        + group_by
        + "    select:\n"
        + projections
    )


def _columns(tmp_path: Path, source: str) -> dict[str, tuple[str, str, str]]:
    """The output columns of the source's one relation, as `explain --project` reports them."""
    root = cli_public.project(tmp_path, {"main.pietto": source})
    run = cli_public.run("explain", "--project", root, "--format", "json")
    assert run.code == 0, run.out
    ((columns,),) = [[r["columns"] for r in run.json["relations"]]]
    return {
        column["name"]: (
            column["type"]["kind"],
            column["type"]["name"],
            column["nullability"],
        )
        for column in columns
    }


def _emit(tmp_path: Path, source: str, dialect: str) -> str:
    run = cli_public.emit_sql(tmp_path, source, dialect, "--format", "json")
    assert (run.code, run.err) == (0, b""), run.out
    (artifact,) = run.json["artifacts"]
    return artifact["sql"]


def _error_codes(tmp_path: Path, source: str) -> list[str]:
    run = cli_public.check(tmp_path, source)
    assert run.code == 1
    payload: Any = run.json
    return [
        item["code"] for item in payload["diagnostics"] if item["severity"] == "error"
    ]

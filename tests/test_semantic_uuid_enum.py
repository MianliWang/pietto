from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest

import pietto.sql

import _pietto_cli_public as cli

READINESS_HEADER = (
    "enum Status:\n"
    "    draft\n"
    "    paid\n"
    "shape Event:\n"
    "    id: UUID\n"
    "    optional_id: UUID | None\n"
    "    status: Status\n"
    "    optional_status: Status | None\n"
    "    amount: Int\n"
)
DIALECTS = (("postgres.table", "postgres"), ("mysql.table", "mysql"))


def test_uuid_builtin_field_projection_and_nullability_readiness_is_locked(
    tmp_path: Path,
) -> None:
    relation = _relation(tmp_path, _source("postgres.table", "id\n        optional_id"))

    assert _fields(relation) == {
        "id": ("builtin", "UUID", "non_null"),
        "optional_id": ("builtin", "UUID", "nullable"),
    }
    assert _projection_kinds(relation) == {
        "id": "field_ref",
        "optional_id": "field_ref",
    }
    for (connector, dialect), fragments in zip(
        DIALECTS,
        (
            ('"id" AS "id"', '"optional_id" AS "optional_id"'),
            ("`id` AS `id`", "`optional_id` AS `optional_id`"),
        ),
    ):
        sql = _sql(tmp_path, _source(connector, "id\n        optional_id"), dialect)
        for fragment in fragments:
            assert fragment in sql


def test_uuid_direct_field_aggregate_readiness_matrix_is_locked(
    tmp_path: Path,
) -> None:
    projections = "known_ids = count(id)\n        unique_ids = count_distinct(id)"
    relation = _relation(tmp_path, _source("postgres.table", projections))

    assert _fields(relation) == {
        "known_ids": ("builtin", "Int", "non_null"),
        "unique_ids": ("builtin", "Int", "non_null"),
    }
    assert [
        (
            aggregate["projection_name"],
            aggregate["function"],
            [
                (argument["expression_kind"], argument["type"]["canonical_name"])
                for argument in aggregate["arguments"]
            ],
        )
        for aggregate in relation["aggregates"]
    ] == [
        ("known_ids", "count", [("field_ref", "UUID")]),
        ("unique_ids", "count_distinct", [("field_ref", "UUID")]),
    ]
    for (connector, dialect), fragments in zip(
        DIALECTS,
        (
            ('COUNT("id") AS "known_ids"', 'COUNT(DISTINCT "id") AS "unique_ids"'),
            ("COUNT(`id`) AS `known_ids`", "COUNT(DISTINCT `id`) AS `unique_ids`"),
        ),
    ):
        sql = _sql(tmp_path, _source(connector, projections), dialect)
        for fragment in fragments:
            assert fragment in sql

    for function in ("min", "max", "sum", "avg"):
        assert _errors(tmp_path, _source("postgres.table", f"value = {function}(id)"))


def test_uuid_deferred_literals_casts_and_comparison_posture_is_locked(
    tmp_path: Path,
) -> None:
    relation = _relation(
        tmp_path, _source("postgres.table", "same = id == optional_id")
    )

    assert _fields(relation) == {"same": ("builtin", "Bool", "unknown")}
    assert _projection_kinds(relation) == {"same": "predicate"}
    for projection in (
        'value = UUID("00000000-0000-0000-0000-000000000000")',
        "value = cast(id)",
    ):
        assert "PIE-S2103" in _errors(tmp_path, _source("postgres.table", projection))


def test_enum_metadata_and_field_projection_readiness_is_locked(
    tmp_path: Path,
) -> None:
    source = _source("postgres.table", "status\n        optional_status")
    run = cli.run(
        "explain", cli.source(tmp_path, source).name, "--format", "json", cwd=tmp_path
    )
    assert run.code == 0
    metadata = run.json["metadata"]
    relation = metadata["relations"][-1]

    assert [(item["name"], item["kind"]) for item in metadata["definitions"]][0] == (
        "Status",
        "enum",
    )
    assert _fields(relation) == {
        "status": ("enum", "Status", "non_null"),
        "optional_status": ("enum", "Status", "nullable"),
    }
    assert _projection_kinds(relation) == {
        "status": "field_ref",
        "optional_status": "field_ref",
    }
    for (connector, dialect), fragments in zip(
        DIALECTS,
        (
            ('"status" AS "status"', '"optional_status" AS "optional_status"'),
            ("`status` AS `status`", "`optional_status` AS `optional_status`"),
        ),
    ):
        sql = _sql(
            tmp_path, _source(connector, "status\n        optional_status"), dialect
        )
        for fragment in fragments:
            assert fragment in sql


@pytest.mark.parametrize("connector", ["postgres.table", "mysql.table"])
def test_enum_count_field_now_fails_closed_at_semantic_validation(
    tmp_path: Path, connector: str
) -> None:
    source = _source(connector, "known_statuses = count(status)")

    assert _errors(tmp_path, source) == ["PIE-S2314"]
    for function in ("count_distinct", "min", "max", "sum", "avg"):
        assert _errors(tmp_path, _source(connector, f"value = {function}(status)"))


def test_enum_literal_cast_and_specific_comparison_boundaries_remain_absent(
    tmp_path: Path,
) -> None:
    relation = _relation(
        tmp_path, _source("postgres.table", "same = status == optional_status")
    )

    assert _fields(relation) == {"same": ("builtin", "Bool", "unknown")}
    assert _projection_kinds(relation) == {"same": "predicate"}
    assert _errors(tmp_path, _source("postgres.table", "value = draft"))
    for projection, expected_code in (
        ("value = Status.draft", "PIE-S2102"),
        ('value = Status("draft")', "PIE-S2103"),
        ("value = cast(status)", "PIE-S2103"),
    ):
        assert expected_code in _errors(tmp_path, _source("postgres.table", projection))


def test_no_uuid_enum_output_surface_was_added(tmp_path: Path) -> None:
    source = _source("postgres.table", "id\n        status")
    name = cli.source(tmp_path, source).name
    documents = [
        cli.run("check", name, "--format", "json", cwd=tmp_path).json,
        cli.run(
            "emit-sql", name, "--dialect", "postgres", "--format", "json", cwd=tmp_path
        ).json,
    ]

    for document in documents:
        assert document["ok"] is True
        assert {"types", "type_output"}.isdisjoint(document)
    assert not hasattr(pietto.sql, "emit_mysql_sql")


def _source(connector: str, projections: str) -> str:
    return (
        READINESS_HEADER
        + f'source events: Event = {connector}("events")\n'
        + "table projected:\n"
        + "    from events\n"
        + "    select:\n"
        + f"        {projections}\n"
    )


def _relation(tmp_path: Path, source: str) -> dict[str, Any]:
    name = cli.source(tmp_path, source).name
    run = cli.run("explain", name, "--format", "json", cwd=tmp_path)
    assert run.code == 0, run.json["diagnostics"]
    return run.json["metadata"]["relations"][-1]


def _fields(relation: dict[str, Any]) -> dict[str, tuple[str, str, str]]:
    return {
        field["name"]: (
            field["type"]["canonical_kind"],
            field["type"]["canonical_name"],
            field["nullability"],
        )
        for field in relation["output_schema"]["fields"]
    }


def _projection_kinds(relation: dict[str, Any]) -> dict[str, str]:
    return {item["name"]: item["expression_kind"] for item in relation["projections"]}


def _sql(tmp_path: Path, source: str, dialect: str) -> str:
    run = cli.emit_sql(tmp_path, source, dialect, "--format", "json")
    assert run.code == 0, run.json["diagnostics"]
    (artifact,) = run.json["artifacts"]
    return artifact["sql"]


def _errors(tmp_path: Path, source: str) -> list[str]:
    return [
        d["code"]
        for d in cli.check(tmp_path, source).json["diagnostics"]
        if d["severity"] == "error"
    ]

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

    assert _fields(relation) == {"same": ("builtin", "Bool", "nullable")}
    assert _projection_kinds(relation) == {"same": "predicate"}
    for projection in (
        'value = UUID("00000000-0000-0000-0000-000000000000")',
        "value = cast(id)",
    ):
        assert "PIE-S2103" in _errors(tmp_path, _source("postgres.table", projection))


KEY = "0b7a4f0e-8c7e-4c1a-9f0e-2f1f5f8f7c11"


@pytest.mark.parametrize(
    "text",
    [
        "not-a-uuid",
        "",
        KEY.replace("-", ""),
        "{" + KEY + "}",
        KEY[:-1],
        KEY + "0",
        " " + KEY[1:],
        KEY[:-1] + "g",
        KEY[:-1] + "\N{FULLWIDTH DIGIT ONE}",
        KEY[:7] + "-e" + KEY[9:],
        "urn:uuid:" + KEY,
    ],
)
def test_a_text_beside_a_uuid_is_one(tmp_path: Path, text: str) -> None:
    """In a file and in a project: PostgreSQL would fail on most of these, and take the
    braces and the digits without hyphens: one form that each target reads alike is the rule."""
    rule = f'"{text}" is no UUID; write 32 hexadecimal digits as 8-4-4-4-12'
    for code, start, test in (
        ("PIE-S2105", "operator ==", f'id == "{text}"'),
        ("PIE-S2105", "operator <", f'"{text}" < id'),
        ("PIE-S2105", "operator between", f'"{KEY}" <= id <= "{text}"'),
        ("PIE-S2105", "operator between", f'None <= "{text}" <= id'),
        ("PIE-S2105", "operator in", f'id in ("{KEY}", "{text}")'),
        ("PIE-S2105", "operator not in", f'optional_id not in ("{text}",)'),
        ("PIE-S2104", "function same_value", f'same_value(id, "{text}")'),
    ):
        source = _source("postgres.table", f"value = {test}")
        run = cli.run(
            "check",
            cli.source(tmp_path, source).name,
            "--format",
            "json",
            cwd=tmp_path,
        )
        (found,) = run.json["diagnostics"]
        kind = "operands for" if code == "PIE-S2105" else "argument types for"
        assert (found["code"], found["message"]) == (
            code,
            f"Invalid {kind} {start}: {rule}",
        ), test


@pytest.mark.parametrize(
    ("kind", "valid", "invalid", "reason"),
    [
        ("UUID", KEY, KEY.replace("-", ""), "is no UUID"),
        ("UUID", KEY, "invalid", "is no UUID"),
        ("Date", "2024-01-31", "2024-02-30", "February 2024 has 29 days"),
        (
            "Timestamp",
            "2024-01-31 12:00:00",
            "2024-02-30 00:00:00",
            "February 2024 has 29 days",
        ),
        ("Status", "paid", "outside", "expected comparable operands"),
    ],
)
def test_two_written_texts_in_a_chain_must_both_spell_the_third_type(
    tmp_path: Path, kind: str, valid: str, invalid: str, reason: str
) -> None:
    header = (
        "enum Status: draft, paid\n"
        f"shape Row:\n    x: {kind}\n    t: Text\n"
        'source rows: Row = postgres.table("rows")\n'
        "query q:\n    from rows\n"
    )
    for prefix, test in (
        ("", f'"{invalid}" <= "{valid}" <= x'),
        (f'K: Text = "{invalid}"\n', f'x <= "{valid}" <= K'),
        ("", f'None <= "{invalid}" <= x'),
    ):
        source = f"{prefix}{header}    where {test}\n    select t\n"
        project = cli.project(tmp_path, {"main.pietto": source})
        for run in (
            cli.check(tmp_path, source),
            cli.run("check", "--project", str(project), "--format", "json"),
        ):
            (problem,) = run.json["diagnostics"]
            assert problem["code"] == "PIE-S2105", problem
            assert reason in problem["message"], problem

    # A Text column compares with the middle text as text.
    source = header + f'    where t <= "{valid}" <= x\n    select t\n'
    assert _errors(tmp_path, source) == []


def test_a_long_text_beside_a_uuid_is_quoted_in_part(tmp_path: Path) -> None:
    """A constant is quoted at each use, so 200 uses of a long one wrote it 200 times."""
    long = "\N{SNOWMAN}" * 20_000
    source = f'K: Text = "{long}"\n\n' + _source(
        "postgres.table", "value = id == K or optional_id == K"
    )
    run = cli.run(
        "check", cli.source(tmp_path, source).name, "--format", "json", cwd=tmp_path
    )
    rule = "is no UUID; write 32 hexadecimal digits as 8-4-4-4-12"
    assert [item["message"] for item in run.json["diagnostics"]] == [
        f'Invalid operands for operator ==: "{long[:45]}..." {rule}'
    ] * 2


def test_a_uuid_in_any_case_passes_the_check(tmp_path: Path) -> None:
    for text in (KEY, KEY.upper(), KEY.title()):
        source = _source("postgres.table", f'value = id == "{text}"')
        assert _fields(_relation(tmp_path, source)) == {
            "value": ("builtin", "Bool", "non_null")
        }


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

    assert _fields(relation) == {"same": ("builtin", "Bool", "nullable")}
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

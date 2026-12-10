from __future__ import annotations

import json
from pathlib import Path

import pytest

import _pietto_cli_public as cli

CONFIG = 'schema_version = 1\n\n[sources]\ninclude = ["*.pietto"]\nexclude = []\n'
MODELS = (
    "shape User:\n"
    "    id: Int\n"
    "    email: Text | None\n"
    "    score: Int\n"
    'source users: User = postgres.table("users")\n'
    "table projected:\n"
    "    from users\n"
    "    select:\n"
)


def _check(tmp_path: Path, files: dict[str, str], *options: str) -> cli.Run:
    root = cli.project(tmp_path, files, CONFIG)
    return cli.run("check", "--project", root, *options)


def _diagnostics(tmp_path: Path, files: dict[str, str]) -> list[dict]:
    document = _check(tmp_path, files, "--format", "json").json
    return document["diagnostics"]


@pytest.mark.parametrize(
    ("select_body", "message", "column"),
    [
        ("missing", "Unknown field: missing", 9),
        ("users.missing", "Unknown field: users.missing", 9),
        ("alias = missing", "Unknown field: missing", 17),
        ("alias = users.missing", "Unknown field: users.missing", 17),
        ("orders.id", "Unknown field: orders.id", 9),
        ("alias = orders.id", "Unknown field: orders.id", 17),
        ("db.users.id", "Unknown field: db.users.id", 9),
        ("alias = db.users.id", "Unknown field: db.users.id", 17),
    ],
    ids=[
        "bare",
        "qualified",
        "renamed-bare",
        "renamed-qualified",
        "wrong-qualifier",
        "wrong-qualifier-renamed",
        "multi-part",
        "multi-part-renamed",
    ],
)
def test_unknown_direct_field_emits_pie_s2102(
    tmp_path: Path, select_body: str, message: str, column: int
) -> None:
    diagnostics = _diagnostics(
        tmp_path, {"models.pietto": MODELS + f"        {select_body}\n"}
    )

    assert [
        (
            d["code"],
            d["severity"],
            d["message"],
            d["location"]["path"],
            d["location"]["line"],
            d["location"]["column"],
        )
        for d in diagnostics
    ] == [("PIE-S2102", "error", message, "models.pietto", 9, column)]


def test_duplicate_output_reports_pie_s2305_without_pie_s2102(tmp_path: Path) -> None:
    diagnostics = _diagnostics(
        tmp_path, {"models.pietto": MODELS + "        id\n        id = users.id\n"}
    )

    assert [(d["code"], d["message"], d["location"]["line"]) for d in diagnostics] == [
        ("PIE-S2305", "Duplicate projection field: id", 10)
    ]


def test_computed_alias_reports_its_unknown_field_once(tmp_path: Path) -> None:
    diagnostics = _diagnostics(
        tmp_path, {"models.pietto": MODELS + "        total = missing + 1\n"}
    )

    assert [
        (d["code"], d["message"], d["location"]["line"], d["location"]["column"])
        for d in diagnostics
    ] == [("PIE-S2102", "Unknown field: missing", 9, 17)]


def test_phase48_table_to_query_unknown_field_emits_pie_s2102(
    tmp_path: Path,
) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        {
            "models.pietto": "shape User:\n"
            "    id: Int\n"
            'source users: User = postgres.table("users")\n'
            "table staged:\n"
            "    from users\n"
            "    select:\n"
            "        id\n"
            "query exported:\n"
            "    from staged\n"
            "    select:\n"
            "        missing\n"
        },
    )

    assert [(d["code"], d["message"]) for d in diagnostics] == [
        ("PIE-S2102", "Unknown field: missing")
    ]


def test_direct_field_diagnostics_are_ordered_by_file_definition_and_select_item(
    tmp_path: Path,
) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        {
            "a_first.pietto": "shape User:\n"
            "    id: Int\n"
            'source users: User = postgres.table("users")\n'
            "table first:\n"
            "    from users\n"
            "    select:\n"
            "        first_missing\n"
            "        users.second_missing\n"
            "table second:\n"
            "    from users\n"
            "    select:\n"
            "        second_table_missing\n",
            "b_third.pietto": "table third:\n"
            "    from users\n"
            "    select:\n"
            "        third_missing\n",
        },
    )

    assert [d["message"] for d in diagnostics] == [
        "Unknown field: first_missing",
        "Unknown field: users.second_missing",
        "Unknown field: second_table_missing",
        "Unknown field: third_missing",
    ]


def test_project_json_v2_receives_unknown_field_diagnostics_without_private_fact_leakage(
    tmp_path: Path,
) -> None:
    run = _check(
        tmp_path,
        {"models.pietto": MODELS + "        users.missing\n"},
        "--format",
        "json",
    )
    document = run.json

    assert document["ok"] is False
    diagnostics = document["diagnostics"]
    assert [(item["code"], item["message"]) for item in diagnostics] == [
        ("PIE-S2102", "Unknown field: users.missing")
    ]
    assert diagnostics[0]["related_locations"] == []
    serialized = json.dumps(document)
    for private_fact in (
        "relation_row_schemas",
        "source_row_schemas",
        "ProjectRowSchema",
        "ProjectRowField",
        "ProjectRowFieldNullability",
        "ProjectRowFieldProvenance",
    ):
        assert private_fact not in serialized


def test_project_text_check_reports_unknown_direct_field_diagnostic_through_existing_flow(
    tmp_path: Path,
) -> None:
    run = _check(tmp_path, {"text.pietto": MODELS + "        missing\n"})

    assert run.code == 1
    assert run.out == b""
    err = run.err.decode("utf-8")
    assert "text.pietto" in err
    assert "PIE-S2102 error" in err
    assert "Unknown field: missing" in err

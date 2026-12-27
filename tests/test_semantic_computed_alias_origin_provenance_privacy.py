from __future__ import annotations

from pathlib import Path

from _pietto_cli_public import project, run

USERS = (
    "shape User:\n"
    "    id: Int\n"
    "    email: Text\n"
    "    score: Int\n"
    "    bonus: Int\n"
    'source users: User = postgres.table("users")\n'
)
SCHEMA_V1 = 'schema_version = 1\n\n[sources]\ninclude = ["*.pietto"]\n'
PRIVATE_JSON_FACTS = (
    "source_row_schemas",
    "relation_row_schemas",
    "relation_row_schema_states",
    "ProjectRowSchema",
    "ProjectRowField",
    "ProjectRowFieldProvenance",
    "ProjectRowFieldProvenanceKind",
    "provenance",
    "origin",
    "DERIVED_EXPRESSION",
    "derived_expression",
    "row_expression_schema",
    "row_expression_type_facts",
    "dependency_placeholders",
    "lineage_placeholders",
)


def _columns(tmp_path: Path, relations: str) -> dict[str, list[tuple[str, str, str]]]:
    """`explain --project`'s relation columns: name -> (column, type, nullability)."""
    root = project(tmp_path, {"models.pietto": USERS + relations})
    result = run("explain", "--project", root, "--format", "json")
    assert result.code == 0, result.out
    assert result.json["ok"] is True
    return {
        relation["name"]: [
            (column["name"], column["type"]["name"], column["nullability"])
            for column in relation["columns"]
        ]
        for relation in result.json["relations"]
    }


def test_a_computed_alias_has_its_expression_type_and_unknown_nullability(
    tmp_path: Path,
) -> None:
    assert _columns(
        tmp_path,
        "query scored:\n    from users\n    select:\n        total = score + bonus\n",
    ) == {"scored": [("total", "Int", "non_null")]}


def test_direct_and_renamed_projections_keep_the_source_column_facts(
    tmp_path: Path,
) -> None:
    assert _columns(
        tmp_path,
        "query renamed:\n"
        "    from users\n"
        "    select:\n"
        "        id\n"
        "        user_id = id\n",
    ) == {"renamed": [("id", "Int", "non_null"), ("user_id", "Int", "non_null")]}


def test_a_computed_alias_stays_derived_across_hops(tmp_path: Path) -> None:
    assert _columns(
        tmp_path,
        "query seed:\n"
        "    from users\n"
        "    select:\n"
        "        total = score + 1\n"
        "query exported:\n"
        "    from seed\n"
        "    select:\n"
        "        total\n"
        "query final:\n"
        "    from exported\n"
        "    select:\n"
        "        final_total = total\n",
    ) == {
        "seed": [("total", "Int", "non_null")],
        "exported": [("total", "Int", "non_null")],
        "final": [("final_total", "Int", "non_null")],
    }


def test_let_and_aggregate_outputs_have_concrete_columns(tmp_path: Path) -> None:
    assert _columns(
        tmp_path,
        "query let_output:\n"
        "    from users\n"
        "    let total = score + 1\n"
        "    select:\n"
        "        total\n"
        "query aggregate:\n"
        "    from users\n"
        "    select:\n"
        "        total = count()\n",
    ) == {
        "let_output": [("total", "Int", "non_null")],
        "aggregate": [("total", "Int", "non_null")],
    }


def test_grouped_output_without_an_aggregate_has_no_columns(tmp_path: Path) -> None:
    root = project(
        tmp_path,
        {
            "models.pietto": USERS + "query grouped:\n"
            "    from users\n"
            "    group by:\n"
            "        email\n"
            "    select:\n"
            "        email\n"
        },
    )
    result = run("explain", "--project", root, "--format", "json")

    assert result.code == 1
    assert result.codes == ["PIE-S2320"]
    assert result.json["relations"] is None


def test_project_check_json_keeps_derived_expression_provenance_private(
    tmp_path: Path,
) -> None:
    root = project(
        tmp_path,
        {
            "models.pietto": USERS
            + "query scored:\n    from users\n    select:\n        total = score + 1\n"
        },
        SCHEMA_V1,
    )
    result = run("check", "--project", root, "--format", "json")

    assert result.code == 0, result.out
    assert tuple(result.json) == (
        "schema_version",
        "command",
        "mode",
        "ok",
        "project",
        "inputs",
        "diagnostics",
        "cli_errors",
        "result",
    )
    for private_fact in PRIVATE_JSON_FACTS:
        assert private_fact not in result.text

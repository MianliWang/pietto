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
        ("scroe", "Unknown field: scroe; did you mean `score`?", 9),
        ("users.missing", "Unknown field: users.missing", 9),
        (
            "users.scroe",
            "Unknown field: users.scroe; did you mean `users.score`?",
            9,
        ),
        ("alias = missing", "Unknown field: missing", 17),
        ("alias = users.missing", "Unknown field: users.missing", 17),
        ("orders.id", "Unknown field: orders.id", 9),
        ("alias = orders.id", "Unknown field: orders.id", 17),
        ("db.users.id", "Unknown field: db.users.id", 9),
        ("alias = db.users.id", "Unknown field: db.users.id", 17),
    ],
    ids=[
        "bare",
        "misspelled",
        "qualified",
        "misspelled-qualified",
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


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize(
    ("body", "read", "near"),
    [
        ("    select id, scroe\n", "scroe", "score"),
        ("    select id, v = scroe\n", "scroe", "score"),
        ("    select id, v = users.scroe\n", "users.scroe", "users.score"),
        ("    group by scroe\n    select scroe, n = count()\n", "scroe", "score"),
        (
            "    group by users.scroe\n    select n = count()\n",
            "users.scroe",
            "users.score",
        ),
        (
            "    group by id, score\n    select id, v = scroe, n = count()\n",
            "scroe",
            "score",
        ),
        ("    select distinct scroe\n", "scroe", "score"),
        ("    select id, zzz\n    order by scroe\n", "zzz", None),
        ("    select id, v = other.scroe\n", "other.scroe", None),
    ],
)
def test_a_misspelled_field_alone_names_the_field_that_it_may_mean(
    tmp_path: Path, mode: str, body: str, read: str, near: str | None
) -> None:
    source = MODELS.partition("table projected")[0] + "query q:\n    from users\n"
    config = CONFIG.replace("= 1", "= 2")
    root = cli.project(tmp_path, {"main.pietto": source + body}, config)
    target = ("--project", root) if mode == "project" else (root / "main.pietto",)
    found = cli.run("check", *target, "--format", "json").json["diagnostics"]

    unknown = [item for item in found if item["code"] == "PIE-S2102"]
    hint = None if near is None else f"did you mean `{near}`?"
    assert (unknown[0]["message"], unknown[0]["suggestion"]) == (
        f"Unknown field: {read}" + ("" if hint is None else f"; {hint}"),
        hint,
    )
    if near is not None:
        (root / "main.pietto").write_text(source + body.replace(read, near))
        assert cli.run("check", *target).code == 0


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize(
    "body",
    [
        "    select id, v = round(scroe, 2)\n",
        "    select id, v = round(users.scroe, 2)\n",
        "    group by id\n    select id, v = round(sum(scroe), 2)\n",
        "    group by id\n    select id, v = sum(1 for u in group if round(u.scroe, 2) > 1)\n",
        # A read of a part of a time has a way of its own.
        "    select id, v = round(at.year, 2)\n",
    ],
)
def test_round_reports_a_misspelled_name_alone(
    tmp_path: Path, mode: str, body: str
) -> None:
    source = MODELS.partition("table projected")[0].replace(
        "    score:", "    at: Timestamp\n    score:"
    )
    files = {"main.pietto": source + "query q:\n    from users\n" + body}
    root = cli.project(tmp_path, files, CONFIG.replace("= 1", "= 2"))
    target = ("--project", root) if mode == "project" else (root / "main.pietto",)

    (found,) = cli.run("check", *target, "--format", "json").json["diagnostics"]

    assert found["code"] == "PIE-S2102" and found["suggestion"] is not None


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize("joined", [False, True])
def test_a_misspelled_member_of_a_generator_names_the_member(
    tmp_path: Path, mode: str, joined: bool
) -> None:
    source, join = MODELS.partition("table projected")[0], ""
    if joined:
        source += (
            "shape Team:\n    team: Int\n    team_key = unique(team)\n"
            'source teams: Team = postgres.table("teams")\n'
        )
        join = "    inner join teams on teams.team == users.id\n"
    source += (
        f"query q:\n    from users\n{join}    group by email\n"
        "    select email, n = sum(1 for u in group if u.{} > 1)\n"
    )
    files = {"main.pietto": source.format("scroe")}
    root = cli.project(tmp_path, files, CONFIG.replace("= 1", "= 2"))
    target = ("--project", root) if mode == "project" else (root / "main.pietto",)

    (found,) = cli.run("check", *target, "--format", "json").json["diagnostics"]

    hint = "did you mean `u.score`?"
    assert (found["message"], found["suggestion"]) == (
        f"Unknown field: scroe; {hint}",
        hint,
    )
    (root / "main.pietto").write_text(source.format("score"))
    assert cli.run("check", *target).code == 0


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

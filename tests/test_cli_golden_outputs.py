from __future__ import annotations

import json
from pathlib import Path

import pytest

import pietto.cli as cli

REPO_ROOT = Path(__file__).resolve().parents[1]
GOLDEN_ROOT = REPO_ROOT / "tests" / "fixtures" / "golden"


@pytest.mark.parametrize(
    ("example", "fixture"),
    [
        ("examples/basic/types.pietto", "check_types.json"),
        (
            "examples/sources/users.pietto",
            "check_sources_users_warning.json",
        ),
    ],
)
def test_check_json_matches_structural_golden(
    example: str,
    fixture: str,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    monkeypatch.chdir(REPO_ROOT)

    assert cli.main(["check", example, "--format", "json"]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    assert json.loads(captured.out) == _load_json(fixture)


@pytest.mark.parametrize(
    ("example", "fixture"),
    [
        (
            "examples/tables/active_users.pietto",
            "emit_sql_active_users.sql",
        ),
        (
            "examples/queries/active_user_emails.pietto",
            "emit_sql_active_user_emails.sql",
        ),
        (
            "tests/fixtures/postgres/compatibility_literals_identifiers.pietto",
            "emit_sql_compatibility_literals_identifiers.sql",
        ),
        (
            "tests/fixtures/postgres/compatibility_expressions.pietto",
            "emit_sql_compatibility_expressions.sql",
        ),
        (
            "tests/fixtures/postgres/compatibility_ordering_metadata.pietto",
            "emit_sql_compatibility_ordering_metadata.sql",
        ),
    ],
)
def test_emit_sql_matches_byte_exact_golden(
    example: str,
    fixture: str,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    monkeypatch.chdir(REPO_ROOT)

    assert cli.main(["emit-sql", example, "--dialect", "postgres"]) == 0

    captured = capsys.readouterr()
    # `/` of two Int values warns that it truncates.
    division = _INT_DIVISIONS.get(example)
    assert captured.err == (
        ""
        if division is None
        else f"{Path(example)}:{division[0]}:{division[1]} PIE-S2106 warning: `/` of two "
        "Int values truncates in SQL (`7 / 2` is 3, not 3.5); write "
        "`Float(x) / y`, or `Decimal(x) / y` except on SQLite, for a fractional result\n"
    )
    assert captured.out.encode("utf-8") == (GOLDEN_ROOT / fixture).read_bytes()


def test_emit_sql_json_matches_structural_golden(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    monkeypatch.chdir(REPO_ROOT)

    assert (
        cli.main(
            [
                "emit-sql",
                "examples/tables/active_users.pietto",
                "--dialect",
                "postgres",
                "--format",
                "json",
            ]
        )
        == 0
    )

    captured = capsys.readouterr()
    assert captured.err == ""
    assert json.loads(captured.out) == _load_json("emit_sql_active_users.json")


_INT_DIVISIONS = {
    "tests/fixtures/postgres/compatibility_expressions.pietto": (29, 19),
}


def _load_json(name: str) -> object:
    """Load one manually reviewed JSON golden fixture.

    Its paths are written with `/`; the CLI spells an input path as the
    platform does (`str(Path(...))`), so each is read the same way.
    """

    return json.loads(
        (GOLDEN_ROOT / name).read_text(encoding="utf-8"),
        object_hook=lambda item: (
            {**item, "path": str(Path(item["path"]))}
            if isinstance(item.get("path"), str)
            else item
        ),
    )

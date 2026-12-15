from __future__ import annotations

import json
from pathlib import Path

import pytest

import pietto.cli as cli

REPO_ROOT = Path(__file__).resolve().parents[1]
SOURCE = REPO_ROOT / "tests/fixtures/sqlite/single_file.pietto"
SQL_GOLDEN = REPO_ROOT / "tests/fixtures/golden/emit_sqlite_single_file.sql"
JSON_GOLDEN = REPO_ROOT / "tests/fixtures/golden/emit_sqlite_single_file.json"
HEADER = """shape User:
    id: Int
    name: Text
    active: Bool
    score: Float | None
    amount: Decimal(10, 2)
    born: Date
    seen: Timestamp
    uid: UUID

shape Order:
    id: Int
    user_id: Int

source users: User = sqlite.table("users")
source orders: Order = sqlite.table("orders")
source others: User = postgres.table("others")

"""


def test_text_cli_matches_the_reviewed_golden(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    assert cli.main(["emit-sql", str(SOURCE), "--dialect", "sqlite"]) == 0
    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.encode("utf-8") == SQL_GOLDEN.read_bytes()

    output = tmp_path / "out.sql"
    arguments = ["emit-sql", str(SOURCE), "--dialect", "sqlite", "--output"]
    assert cli.main([*arguments, str(output)]) == 0
    assert capsys.readouterr() == ("", "")
    assert output.read_bytes() == SQL_GOLDEN.read_bytes()


def test_json_cli_matches_the_structural_v1_golden(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.chdir(REPO_ROOT)
    path = SOURCE.relative_to(REPO_ROOT).as_posix()

    assert cli.main(["emit-sql", path, "--dialect", "sqlite", "--format=json"]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    document = json.loads(captured.out)
    golden = json.loads(JSON_GOLDEN.read_text(encoding="utf-8"))
    # The CLI spells the input path as the platform does.
    assert document == {**golden, "path": str(Path(golden["path"]))}
    assert (document["schema_version"], document["dialect"]) == (1, "sqlite")


def test_refusals_keep_backend_order_and_the_other_artifacts(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "mixed.pietto"
    path.write_text(
        HEADER
        + "query first_ok:\n    from users\n    select:\n        id\n\n"
        + "query bad:\n    from users\n    select:\n        x = id + 1\n\n"
        + "table second_ok:\n    from users\n    where active\n"
        + "    select:\n        name\n    limit 0\n\n"
        + "query worse:\n    from users\n    select:\n        amount\n",
        encoding="utf-8",
    )

    assert cli.main(["emit-sql", str(path), "--dialect", "sqlite"]) == 1
    captured = capsys.readouterr()
    assert captured.out == (
        "-- first_ok\nSELECT\n    `users`.`id` AS `id`\nFROM `users`;\n\n"
        "-- second_ok\nSELECT\n    `users`.`name` AS `name`\nFROM `users`\n"
        "WHERE `users`.`active`\nLIMIT 0;\n"
    )
    assert [
        line.split(" error: ", maxsplit=1)[1].split(". ", maxsplit=1)[0]
        for line in captured.err.splitlines()
    ] == [
        "SQLite SQL emission is not implemented for RelationIR: bad",
        "SQLite SQL emission is not implemented for RelationIR: worse",
    ]

    assert (
        cli.main(["emit-sql", str(path), "--dialect", "sqlite", "--format=json"]) == 1
    )
    document = json.loads(capsys.readouterr().out)
    assert document["ok"] is False and document["dialect"] == "sqlite"
    assert [item["name"] for item in document["artifacts"]] == ["first_ok", "second_ok"]
    assert [item["code"] for item in document["diagnostics"]] == ["PIE-B1000"] * 2


@pytest.mark.parametrize("output", ["text", "json"])
def test_a_file_with_a_top_level_constant_refuses_every_relation(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], output: str
) -> None:
    """D78.01: the IR holds a constant read as its literal, so SQLite refuses
    every relation of a file that declares a constant, with `--set` or not,
    naming the first constant in source order."""

    path = tmp_path / "constant.pietto"
    path.write_text(
        HEADER
        + "cutoff: Int = 5\n\nbase: Int = 1\n\n"
        + "query reads:\n    from users\n    where id > cutoff\n"
        + "    select:\n        id\n\n"
        + "query other:\n    from users\n    select:\n        name\n",
        encoding="utf-8",
    )
    reason = (
        "SQLite single-file SQL reads no top-level constant yet, and this file "
        "declares constant cutoff"
    )
    for settings in ((), ("--set", "cutoff=7")):
        arguments = ["emit-sql", str(path), "--dialect", "sqlite", *settings]
        assert cli.main([*arguments, f"--format={output}"]) == 1
        captured = capsys.readouterr()
        if output == "json":
            document = json.loads(captured.out)
            assert document["artifacts"] == []
            messages = [item["message"] for item in document["diagnostics"]]
        else:
            assert captured.out == ""
            messages = [
                line.split(" error: ", maxsplit=1)[1]
                for line in captured.err.splitlines()
            ]
        assert messages == [
            f"SQLite SQL emission is not implemented for RelationIR: {name}. {reason}"
            for name in ("reads", "other")
        ]


def test_names_are_backtick_quoted_and_literals_unsigned(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A backtick in a name is doubled, a non-ASCII name kept, and each
    literal written unsigned: Bool as 1 or 0, the Int maximum in full, a
    Float in its shortest form and Text with its quote doubled."""

    path = tmp_path / "names.pietto"
    path.write_text(
        "shape T:\n    id: Int\n\n"
        'source t: T = sqlite.table("odd`name \u00e9")\n\n'
        "query q:\n    from t\n    select:\n        id\n"
        "        yes = True\n        no = False\n        zero = 0\n"
        "        top = 9223372036854775807\n"
        "        nought = 0.0\n        tenth = 0.1\n"
        "        big = 1000000000000000000000000000000.0\n"
        '        text = "it\'s `x`\\n"\n',
        encoding="utf-8",
    )
    assert cli.main(["emit-sql", str(path), "--dialect", "sqlite"]) == 0
    assert capsys.readouterr() == (
        "-- q\nSELECT\n"
        "    `odd``name \u00e9`.`id` AS `id`,\n"
        "    1 AS `yes`,\n    0 AS `no`,\n    0 AS `zero`,\n"
        "    9223372036854775807 AS `top`,\n"
        "    0.0 AS `nought`,\n    0.1 AS `tenth`,\n    1e+30 AS `big`,\n"
        "    'it''s `x`\n' AS `text`\n"
        "FROM `odd``name \u00e9`;\n",
        "",
    )


def test_distinct_and_nullable_membership_are_emitted_together(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "filters.pietto"
    path.write_text(
        HEADER + "query names:\n    from users\n"
        '    where 0 <= id <= 10 and name in ("a", "B")\n'
        "    select distinct label = name, active\n"
        "    order by label desc, active\n    limit 2\n"
        "query scores:\n    from users\n"
        "    where score not in (0.0, None)\n"
        "    select n = count_distinct(score)\n",
        encoding="utf-8",
    )
    assert cli.main(["emit-sql", str(path), "--dialect", "sqlite"]) == 0
    sql = capsys.readouterr().out
    assert "SELECT DISTINCT\n" in sql
    assert "`users`.`id` BETWEEN 0 AND 10" in sql
    assert "`users`.`name` IN ('a', 'B')" in sql
    assert "DESC NULLS FIRST" in sql and "LIMIT 2" in sql
    assert "`users`.`score` NOT IN (0.0, NULL)" in sql
    assert "COUNT(DISTINCT `users`.`score`)" in sql


@pytest.mark.parametrize(
    ("condition", "code"),
    [("score in (1, 2)", "PIE-S2105"), ("0 <= score <= 10", "PIE-B1000")],
)
def test_filter_does_not_coerce_wide_integer_options_to_float(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], condition: str, code: str
) -> None:
    path = tmp_path / "mixed.pietto"
    path.write_text(
        HEADER + f"query q:\n    from users\n    where {condition}\n    select id\n",
        encoding="utf-8",
    )
    assert cli.main(["emit-sql", str(path), "--dialect", "sqlite"]) == 1
    captured = capsys.readouterr()
    assert code in captured.err and not captured.out


@pytest.mark.parametrize(
    "expression",
    [
        "lower(name)",
        "upper(name)",
        "len(name)",
        "substr(name, 2, 1)",
        'replace(name, name, "a")',
    ],
)
def test_text_calls_require_their_unicode_and_nul_guarantees(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], expression: str
) -> None:
    path = tmp_path / "text.pietto"
    path.write_text(
        HEADER + f"query q:\n    from users\n    select v = {expression}\n",
        encoding="utf-8",
    )
    assert cli.main(["emit-sql", str(path), "--dialect", "sqlite"]) == 1
    captured = capsys.readouterr()
    assert "PIE-B1000" in captured.err and not captured.out

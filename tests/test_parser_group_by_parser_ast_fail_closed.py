from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

import pietto.cli as cli
from pietto.parser_api import parse_source

REPO_ROOT = Path(__file__).resolve().parents[1]


@pytest.mark.parametrize(
    "body",
    [
        (
            "    from orders\n"
            "    select:\n"
            "        status\n"
            "    group by:\n"
            "        status\n"
        ),
        "    from orders\n    group by:\n    select:\n        status\n",
        "    from orders\n    group by:\n        lower(status)\n    select:\n        status\n",
        "    from orders\n    group by:\n        count()\n    select:\n        status\n",
        "    from orders\n    group by:\n        1\n    select:\n        status\n",
    ],
)
def test_invalid_group_by_shapes_are_parser_errors(body: str) -> None:
    result = parse_source(f"query grouped_orders:\n{body}", path="group-by.pietto")

    assert result.diagnostics
    assert all(diagnostic.code == "PIE-P1000" for diagnostic in result.diagnostics)


def test_cli_check_accepts_valid_grouped_relation(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "grouped.pietto", _grouped_program("query"))

    assert cli.main(["check", str(path)]) == 0

    captured = capsys.readouterr()
    assert captured.out == f"OK: {path}\n"
    assert captured.err == ""


def test_emit_sql_json_succeeds_with_group_by_artifact(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "grouped.pietto", _grouped_program("query"))

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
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
    result = json.loads(captured.out)
    assert result["ok"] is True
    assert result["diagnostics"] == []
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert len(artifacts) == 1
    assert "GROUP BY" in cast(str, artifacts[0]["sql"])


def test_group_by_grammar_and_diagnostics_are_registered() -> None:
    grammar = (REPO_ROOT / "grammar/Pietto.g4").read_text(encoding="utf-8")

    assert grammar.count("GROUP: 'group';") == 1
    for required in (
        "groupByClause",
        "groupByBody",
        "groupByItem",
        ": GROUP BY COLON NEWLINE NEWLINE* INDENT groupByBody DEDENT",
        ": groupByItem (COMMA groupByItem)* COMMA? NEWLINE",
    ):
        assert required in grammar


def _grouped_program(relation_kind: str) -> str:
    return (
        "shape Order:\n"
        "    status: Text\n"
        "    amount: Int\n"
        'source orders: Order = postgres.table("orders")\n'
        f"{relation_kind} grouped_orders:\n"
        "    from orders\n"
        '    where status == "paid"\n'
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = count()\n"
    )


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path

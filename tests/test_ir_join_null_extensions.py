from __future__ import annotations

import json
from pathlib import Path

import pytest

from pietto import cli

BASE = """shape Row:
    id: Int
    key: Int | None
    allow_any: Bool | None
source lhs: Row = postgres.table("lhs")
source rhs: Row = postgres.table("rhs")
relationship Link(l: Row, r: Row):
    l.id == r.id
"""


@pytest.mark.parametrize("kind", ("inner", "cross", "right", "full"))
def test_real_project_check_json_succeeds_for_each_kind(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], kind: str
) -> None:
    on = "" if kind == "cross" else " on lhs.id == r.id"
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(
        BASE
        + f"query result:\n    from lhs\n    let r = rhs\n    {kind} join r{on}\n"
        + "    select:\n        id = lhs.id\n",
        encoding="utf-8",
    )
    assert cli.main(["check", "--project", str(tmp_path), "--format", "json"]) == 0
    captured = capsys.readouterr()
    document = json.loads(captured.out)
    assert document["ok"] and not captured.err
    assert set(document) == {
        "schema_version",
        "command",
        "mode",
        "ok",
        "project",
        "inputs",
        "diagnostics",
        "cli_errors",
        "result",
    }

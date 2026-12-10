from __future__ import annotations

import json
from pathlib import Path

import pytest

import pietto.cli as cli


def test_incomplete_project_emit_sql_is_a_closed_usage_rejection(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # Slice13 introduced `emit-sql --project`; an incomplete invocation is now
    # the closed pietto.sql-emission.v1 usage rejection, not an argparse banner.
    root = _project_root(tmp_path, include=("*.pietto",))

    assert cli.main(["emit-sql", "--project", str(root)]) == 2

    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.endswith("\n") and not captured.out.endswith("\n\n")
    document = json.loads(captured.out)

    assert set(document) == {
        "format",
        "status",
        "artifact",
        "blockers",
        "diagnostics",
        "cli_errors",
    }
    assert document["format"] == "pietto.sql-emission.v1"
    assert document["status"] == "INPUT_REJECTED"
    assert document["artifact"] is None
    assert document["blockers"] == [] and document["diagnostics"] == []
    cli_errors = document["cli_errors"]
    assert isinstance(cli_errors, list) and len(cli_errors) == 1
    assert cli_errors[0]["kind"] == "usage" and cli_errors[0]["path"] is None
    assert "the following arguments are required" in cli_errors[0]["message"]
    assert str(root) not in json.dumps(document)
    # The missing arguments are discovered without opening any project root.
    assert cli.main(["emit-sql", "--project", str(tmp_path / "absent")]) == 2
    assert (
        capsys.readouterr().out
        == json.dumps(
            document, ensure_ascii=False, sort_keys=True, separators=(",", ":")
        )
        + "\n"
    )


def _project_root(
    tmp_path: Path,
    *,
    include: tuple[str, ...],
    exclude: tuple[str, ...] = (),
) -> Path:
    root = tmp_path / "project"
    root.mkdir(parents=True)
    config_text = (
        "schema_version = 1\n\n"
        "[sources]\n"
        f"include = {_toml_array(include)}\n"
        f"exclude = {_toml_array(exclude)}\n"
    )
    (root / "pietto.toml").write_text(config_text, encoding="utf-8")
    return root


def _toml_array(values: tuple[str, ...]) -> str:
    return "[" + ", ".join(json.dumps(value) for value in values) + "]"

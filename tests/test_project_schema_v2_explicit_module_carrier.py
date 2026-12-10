from __future__ import annotations

import json
from pathlib import Path

import pytest

import pietto.cli as cli


def test_schema_v2_project_text_cli_uses_completed_success_output(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _configured_project(tmp_path / "project", schema_version=2)
    _write(root, "row.pietto", "shape Row:\n    id: Int\n")

    assert cli.main(["check", "--project", str(root)]) == 0
    captured = capsys.readouterr()
    assert captured.out == "Project check OK: .\nFiles checked: 1\n"
    assert captured.err == ""


def test_schema_v2_project_json_keeps_exact_envelope_and_completed_success_exit(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _configured_project(tmp_path / "project", schema_version=2)
    _write(root, "row.pietto", "shape Row:\n    id: Int\n")
    expected = {
        "schema_version": 2,
        "command": "check",
        "mode": "project",
        "ok": True,
        "project": {"root": ".", "config_path": "pietto.toml"},
        "inputs": [{"path": "row.pietto", "kind": "source", "status": "parsed"}],
        "diagnostics": [],
        "cli_errors": [],
        "result": {"check": {"files_total": 1, "files_ok": 1, "files_with_errors": 0}},
    }

    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 0
    captured = capsys.readouterr()
    assert captured.out == f"{json.dumps(expected, ensure_ascii=True)}\n"
    assert captured.err == ""


def test_schema_v1_project_cli_output_remains_exact(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _configured_project(tmp_path / "project", schema_version=1)
    _write(root, "row.pietto", "shape Row:\n    id: Int\n")

    assert cli.main(["check", "--project", str(root)]) == 0
    captured = capsys.readouterr()
    assert captured.out == "Project check OK: .\nFiles checked: 1\n"
    assert captured.err == ""


def test_single_file_check_behavior_remains_exact(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source_path = tmp_path / "single.pietto"
    source_path.write_text("shape Row:\n    id: Int\n", encoding="utf-8")

    assert cli.main(["check", str(source_path)]) == 0
    captured = capsys.readouterr()
    assert captured.out == f"OK: {source_path}\n"
    assert captured.err == ""


def _configured_project(
    root: Path,
    *,
    schema_version: int,
    include: tuple[str, ...] = ("**/*.pietto",),
    exclude: tuple[str, ...] = (),
) -> Path:
    include_text = ", ".join(json.dumps(pattern) for pattern in include)
    exclude_text = ", ".join(json.dumps(pattern) for pattern in exclude)
    return _root_with_config(
        root,
        f"schema_version = {schema_version}\n\n"
        "[sources]\n"
        f"include = [{include_text}]\n"
        f"exclude = [{exclude_text}]\n",
    )


def _root_with_config(root: Path, config_text: str) -> Path:
    root.mkdir(parents=True)
    (root / "pietto.toml").write_text(config_text, encoding="utf-8")
    return root


def _write(root: Path, relative: str, source: str) -> None:
    path = root / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(source, encoding="utf-8")

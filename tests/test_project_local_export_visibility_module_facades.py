from __future__ import annotations

import json
from pathlib import Path

import pytest

import pietto.cli as cli


def _configured_project(
    root: Path,
    *,
    schema_version: int,
    include: tuple[str, ...] = ("*.pietto",),
) -> Path:
    root.mkdir(parents=True)
    patterns = ", ".join(json.dumps(pattern) for pattern in include)
    (root / "pietto.toml").write_text(
        f"schema_version = {schema_version}\n\n[sources]\ninclude = [{patterns}]\n",
        encoding="utf-8",
    )
    return root


def _write(root: Path, relative: str, source: str) -> None:
    path = root / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(source, encoding="utf-8")


def test_schema_v2_text_and_json_cli_remain_exact_and_serialize_no_export_facts(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _configured_project(tmp_path / "project", schema_version=2)
    _write(
        root,
        "row.pietto",
        "shape Row:\n    id: Int\nexport (\n    shape Row)\n",
    )

    assert cli.main(["check", "--project", str(root)]) == 0
    text_capture = capsys.readouterr()
    assert text_capture.out == "Project check OK: .\nFiles checked: 1\n"
    assert text_capture.err == ""

    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 0
    json_capture = capsys.readouterr()
    document = json.loads(json_capture.out)
    assert tuple(document) == (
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
    assert document["ok"] is True
    assert json_capture.err == ""
    for forbidden in (
        "module_exports",
        "ProjectModuleExport",
        "visibility",
        "target_identity",
        "explicit_reexport",
        "unresolved_export_binding",
    ):
        assert forbidden not in json_capture.out

from __future__ import annotations

from pathlib import Path

import pytest

import pietto.cli as cli


# Private model, graph, lineage and state names that no project JSON v2
# document may contain anywhere in its text.


def test_project_text_check_still_reports_pie_s2102_through_existing_flow(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _direct_source_project(tmp_path, "        missing\n")

    assert cli.main(["check", "--project", str(root)]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "models.pietto:9:9 PIE-S2102 error" in captured.err
    assert "Unknown field: missing" in captured.err


def _direct_source_project(tmp_path: Path, select_body: str) -> Path:
    return _project(
        tmp_path,
        "shape User:\n"
        "    id: Int\n"
        "    email: Text | None\n"
        "    score: Int\n"
        'source users: User = postgres.table("users")\n'
        "table projected:\n"
        "    from users\n"
        "    select:\n"
        f"{select_body}",
    )


def _project(tmp_path: Path, source_text: str) -> Path:
    root = tmp_path / "project"
    root.mkdir(parents=True)
    (root / "pietto.toml").write_text(
        'schema_version = 1\n\n[sources]\ninclude = ["*.pietto"]\nexclude = []\n',
        encoding="utf-8",
    )
    (root / "models.pietto").write_text(source_text, encoding="utf-8")
    return root

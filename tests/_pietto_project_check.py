"""Write a schema_version 2 project, or a schema_version 4 package tree, and
read its `check --project` JSON diagnostics."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from _pietto_project_package import _TreePackage, _write_package_tree
import pietto.cli as cli


def _check(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], files: dict[str, str]
) -> list[tuple[str, str, int, int, str]]:
    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n'
    )
    for name, text in files.items():
        (root / name).write_text(text)
    return _diagnostics(root, capsys)


def _package(
    path: str,
    name: str,
    files: dict[str, str],
    dependencies: tuple[str, ...] = (),
    namespace: str = "example",
) -> _TreePackage:
    """A package at ``path`` whose modules are ``files``, depending on the
    packages at ``dependencies``."""

    assets = tuple((asset, text.encode()) for asset, text in files.items())
    return _TreePackage(path, name, assets, dependencies, namespace)


def _check_packages(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], *packages: _TreePackage
) -> list[tuple[str, str, int, int, str]]:
    """`_check` of a package tree: ``packages`` each after its dependencies,
    the root last, every pin computed."""

    root = tmp_path / "project"
    root.mkdir()
    _write_package_tree(root, *packages)
    return _diagnostics(root, capsys)


def _diagnostics(
    root: Path, capsys: pytest.CaptureFixture[str]
) -> list[tuple[str, str, int, int, str]]:
    code = cli.main(["check", "--project", str(root), "--format", "json"])
    diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
    assert code == (1 if diagnostics else 0)
    return [
        (
            item["code"],
            item["location"]["path"],
            item["location"]["line"],
            item["location"]["column"],
            item["message"],
        )
        for item in diagnostics
    ]

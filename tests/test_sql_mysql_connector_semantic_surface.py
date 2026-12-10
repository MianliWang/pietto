from __future__ import annotations

import tomllib
from pathlib import Path

import pytest

import _pietto_cli_public as cli_public

REPO_ROOT = Path(__file__).resolve().parents[1]
CONNECTORS = (
    "postgres.table",
    "mysql.table",
    "duckdb.arrow",
    "sqlite.table",
    "oracle.table",
)
# The connectors each mode accepts; every other one is an unknown connector.
SINGLE_FILE_CONNECTORS = ("postgres.table", "mysql.table", "sqlite.table")
LEGACY_FLAT_CONNECTORS = ("postgres.table", "mysql.table")
EXPLICIT_MODULE_CONNECTORS = (
    "postgres.table",
    "mysql.table",
    "duckdb.arrow",
    "sqlite.table",
)


@pytest.mark.parametrize("connector", CONNECTORS)
@pytest.mark.parametrize(
    ("schema_version", "accepted"),
    [
        (None, SINGLE_FILE_CONNECTORS),
        (1, LEGACY_FLAT_CONNECTORS),
        (2, EXPLICIT_MODULE_CONNECTORS),
    ],
)
def test_connector_catalog_is_exact_and_static(
    connector: str,
    schema_version: int | None,
    accepted: tuple[str, ...],
    tmp_path: Path,
) -> None:
    source = (
        "shape R:\n    id: Int\n"
        f'source r: R = {connector}("r")\n'
        "table t:\n    from r\n    select:\n        id\n"
    )
    if schema_version is None:
        run = cli_public.check(tmp_path, source)
    else:
        root = cli_public.project(
            tmp_path,
            {"m.pietto": source},
            f'schema_version = {schema_version}\n\n[sources]\ninclude = ["*.pietto"]\n',
        )
        run = cli_public.run("check", "--project", root, "--format", "json")

    if connector in accepted:
        assert (run.code, run.json["diagnostics"]) == (0, []), run.out
    else:
        assert run.code == 1
        assert [
            (item["code"], item["message"]) for item in run.json["diagnostics"]
        ] == [("PIE-S2306", f"Unknown source connector: {connector}")]


def test_dependencies_and_sqlglot_boundary_are_unchanged() -> None:
    project = tomllib.loads(_read("pyproject.toml"))

    assert project["project"]["dependencies"] == ["antlr4-python3-runtime==4.13.2"]
    assert "sqlglot" not in _read("pyproject.toml").lower()
    assert 'name = "sqlglot"' not in _read("uv.lock")


def _read(path: str) -> str:
    return (REPO_ROOT / path).read_text(encoding="utf-8")

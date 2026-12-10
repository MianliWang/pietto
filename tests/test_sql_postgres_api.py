from __future__ import annotations

import re
from dataclasses import FrozenInstanceError
from pathlib import Path

import pytest
from _pietto_repo_facts import REPOSITORY_FACTS

from pietto.sql import SqlArtifact, SqlArtifactKind, SqlResult

EXAMPLE_PATHS = tuple(sorted(Path("examples").rglob("*.pietto")))
assert EXAMPLE_PATHS


def test_sql_models_are_frozen_and_tuple_backed() -> None:
    artifact = SqlArtifact(
        name="active_users",
        kind=SqlArtifactKind.RELATION,
        sql="",
    )
    result = SqlResult(artifacts=(artifact,), diagnostics=())

    assert isinstance(result.artifacts, tuple)
    assert isinstance(result.diagnostics, tuple)
    with pytest.raises(FrozenInstanceError):
        artifact.sql = "SELECT 1"  # type: ignore[misc]
    with pytest.raises(FrozenInstanceError):
        result.artifacts = ()  # type: ignore[misc]


def test_implemented_backend_diagnostics_match_documented_codes() -> None:
    implemented: set[str] = set()
    for path in Path("src/pietto/sql").rglob("*.py"):
        implemented.update(
            re.findall(
                r'["\'](PIE-B[0-9]{4})["\']',
                REPOSITORY_FACTS.python(path.resolve()).text,
            )
        )
    documented = set(
        re.findall(
            r"`(PIE-B[0-9]{4})`",
            Path("docs/spec/diagnostics.md").read_text(encoding="utf-8"),
        )
    )

    emission = set()
    for suffix in (
        "",
        "_contract",
        "_ast",
        "_rendering",
        "_verification",
        "_parameters",
        "_rows",
    ):
        path = Path("src/pietto/_project/project_sql_emission" + suffix + ".py")
        emission.update(
            re.findall(
                r'["\'](PIE-B[0-9]{4})["\']',
                REPOSITORY_FACTS.python(path.resolve()).text,
            )
        )
    assert implemented == {"PIE-B1000"}
    assert emission == {
        "PIE-B1001",
        "PIE-B1002",
        "PIE-B1003",
        "PIE-B1004",
        "PIE-B1005",
        "PIE-B1006",
        "PIE-B1007",
        "PIE-B1008",
    }
    assert implemented.isdisjoint(emission)
    assert documented == implemented | emission
    assert "`PIE-B1000`" in Path("docs/spec/diagnostics.md").read_text(encoding="utf-8")


def test_sql_backend_has_no_forbidden_integration_or_runtime_features() -> None:
    source = "\n".join(
        path.read_text(encoding="utf-8")
        for path in Path("src/pietto/sql").rglob("*.py")
    )

    assert "sqlglot" not in source
    assert "compile_to_ir" not in source
    assert "parse_source" not in source
    assert "analyze(" not in source
    assert "build_ir(" not in source
    for sql_keyword in (
        "CREATE TABLE",
        "CREATE VIEW",
        "WINDOW ",
    ):
        assert sql_keyword not in source
    # Single-file set operations are refused at check (PIE-S2334); the one
    # UNION ALL is MySQL's FULL JOIN emulation.
    assert source.count("UNION") == source.count("UNION ALL")
    assert [
        path.as_posix()
        for path in Path("src/pietto/sql").rglob("*.py")
        if "UNION" in path.read_text(encoding="utf-8")
    ] == ["src/pietto/sql/mysql_relations.py"]

from __future__ import annotations

import re
from dataclasses import FrozenInstanceError
from pathlib import Path

import pytest

from pietto.sql import SqlArtifact, SqlArtifactKind, SqlResult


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
    # The SQL backend and the project emission are the pietto-sql and
    # pietto-emit crates.
    implemented: set[str] = set()
    for path in Path("rust/crates/pietto-sql/src").rglob("*.rs"):
        implemented.update(
            re.findall(r'"(PIE-B[0-9]{4})"', path.read_text(encoding="utf-8"))
        )
    documented = set(
        re.findall(
            r"`(PIE-B[0-9]{4})`",
            Path("docs/spec/diagnostics.md").read_text(encoding="utf-8"),
        )
    )

    emission = set()
    for path in Path("rust/crates/pietto-emit/src").rglob("*.rs"):
        emission.update(
            re.findall(r'"(PIE-B[0-9]{4})"', path.read_text(encoding="utf-8"))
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
    paths = list(Path("rust/crates/pietto-sql/src").rglob("*.rs"))
    source = "\n".join(path.read_text(encoding="utf-8") for path in paths)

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
    # Outside the set operations of a file (`sets.rs`) the UNION ALLs are MySQL's
    # FULL JOIN emulation, the two sides of an asof JOIN and the SELECTs of grouping sets.
    # `server_limits.rs` writes no SQL: it reads that of files and projects.
    # A full-line Rust comment can describe a set operation without emitting it.
    writers = {
        path.as_posix(): "\n".join(
            line
            for line in path.read_text(encoding="utf-8").splitlines()
            if not line.lstrip().startswith("//")
        )
        for path in paths
        if path.name not in ("server_limits.rs", "sets.rs")
    }
    written = "\n".join(writers.values())
    assert written.count("UNION") == written.count("UNION ALL")
    assert sorted(path for path, code in writers.items() if "UNION" in code) == [
        "rust/crates/pietto-sql/src/sql/grouping_sets.rs",
        "rust/crates/pietto-sql/src/sql/latest_rows.rs",
        "rust/crates/pietto-sql/src/sql/mysql_relations.rs",
    ]

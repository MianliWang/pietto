"""Private result roles and aggregate facts stay out of the public surface.

The roles, facts and their validation have no public surface; their assertions
live in `rust/crates/pietto-project/tests/result_roles.rs`.
"""

from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path

import pietto
import pietto.cli as cli

EXPECTED_PROJECT_JSON_V2_KEYS = (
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


def test_new_private_facts_are_not_exported_or_serialized(tmp_path: Path) -> None:
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 1\n\n[sources]\ninclude = ["models.pietto"]\n',
        encoding="utf-8",
    )
    (tmp_path / "models.pietto").write_text(
        "shape User:\n"
        "    id: Int\n"
        "    email: Text\n"
        "    score: Int\n"
        "    bonus: Int | None\n"
        'source users: User = postgres.table("users")\n'
        "query projected:\n"
        "    from users\n"
        "    let adjusted = score + bonus\n"
        "    select:\n"
        "        id\n"
        "        renamed = id\n"
        "        computed = score + bonus\n"
        "        adjusted\n"
        "query aggregate:\n"
        "    from users\n"
        "    group by:\n"
        "        email\n"
        "    select:\n"
        "        email\n"
        "        total = count()\n",
        encoding="utf-8",
    )
    stdout = io.StringIO()
    with contextlib.redirect_stdout(stdout):
        cli.main(["check", "--project", str(tmp_path), "--format", "json"])
    document = json.loads(stdout.getvalue())
    serialized = json.dumps(document)

    assert document["ok"] is True
    assert tuple(document) == EXPECTED_PROJECT_JSON_V2_KEYS
    for name in (
        "ProjectRowResultRole",
        "ProjectAggregateResultFact",
        "relation_aggregate_result_facts",
        "ordinary_row_value",
        "group_key",
        "aggregate_result",
        "WindowResultIdentity",
        "WindowDependencyOccurrence",
        "WindowDependencyEdge",
        "WindowResultProjectFact",
        "RankingAdvancePolicy",
        "RankingWindowSemanticFact",
        "DistributionWindowPolicy",
        "DistributionWindowSemanticFact",
        "WindowOrderFieldBinding",
        "WindowOrderBindingFact",
        "WindowExpressionAnalysis",
        "NavigationDirection",
        "NavigationOffsetFact",
        "NavigationDefaultFact",
        "NavigationWindowSemanticFact",
        "window_result",
        "analyze_window_expression",
        "build_window_result_project_fact",
    ):
        assert not hasattr(pietto, name)
        assert name not in serialized

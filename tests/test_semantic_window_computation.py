from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_cli_public import run


_AGGREGATE = "Aggregate window functions are not implemented:"
_WINDOW_AGGREGATES = "; window aggregates are sum, count, avg, min and max"


@pytest.mark.parametrize("project", (False, True), ids=("single_file", "project"))
def test_a_refused_aggregate_window_names_the_window_aggregates(
    tmp_path: Path, project: bool
) -> None:
    """A single file and a project, which both admit aggregate windows, name
    them when they refuse another aggregate window."""
    source = tmp_path / "main.pietto"
    source.write_text(
        "shape Row:\n"
        "    id: Int\n"
        "    value: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query result:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "        a = count_distinct(value) window(order by id)\n"
        "        b = stddev(value) window(order by id)\n",
        encoding="utf-8",
    )
    target = ["--project", str(tmp_path)] if project else [str(source)]
    if project:
        (tmp_path / "pietto.toml").write_text(
            'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
        )
    result = run("check", *target, "--format", "json")
    suffix = _WINDOW_AGGREGATES
    assert result.code == 1
    assert [
        (item["code"], item["location"]["line"], item["message"])
        for item in result.json["diagnostics"]
    ] == [
        ("PIE-S2103", 9, f"{_AGGREGATE} count_distinct{suffix}"),
        ("PIE-S2103", 10, f"{_AGGREGATE} stddev{suffix}"),
    ]

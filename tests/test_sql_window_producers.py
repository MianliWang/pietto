"""Window composition across stages and the Slice9 R11/C09 membership obligation.

A completed window producer becomes an ordinary carried value after its own
stage, so an outer JOIN nulls it as a port instead of recomputing it above the
JOIN, and SEMI/ANTI wraps the complete right window terminal rather than any
shortcut.
"""

import pytest

import _pietto_sql_emission as probe
from pietto._project.project_sql_emission import serialize_project_sql_emission

TARGETS = ("postgres", "mysql")


def blockers(outcome) -> list[str]:
    return [item.detail for item in (outcome.blockers or ())]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "variant,kind,marker",
    (
        ("selected", "semi", "EXISTS ("),
        ("hidden", "anti", "(NOT EXISTS ("),
    ),
)
def test_g8_native_fixture_reads_the_complete_window_qualify_terminal(
    tmp_path, target, variant, kind, marker
):
    import _pietto_target_conformance_cases as cases
    from pietto._project.project_sql_emission_ast import SQLRowQuery
    from pietto._project.project_sql_emission_verification import verify_row_query

    item = probe.fixture(target, "A_window_qualify", variant)
    _, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    assert outcome.status == "VERIFIED", blockers(outcome)
    public = probe.decode_public(serialize_project_sql_emission(outcome))
    sql = public["sql"]
    assert "ROW_NUMBER() OVER (ORDER BY " in sql and f" WHERE {marker}" in sql
    assert [column["label"] for column in public["columns"]] == ["record_id"]
    assert public["columns"][0]["logical_type"]["name"] == "Int"
    assert public["columns"][0]["representation"]["storage"]["kind"] == (
        "pg_int8" if target == "postgres" else "my_bigint"
    )
    artifact = outcome.artifact
    assert artifact is not None
    query = artifact.ast
    assert type(query) is SQLRowQuery
    bodies = query.bodies
    window = next(unit for unit in bodies if getattr(unit, "window", None) is not None)
    qualify = next(
        unit
        for unit in bodies
        if getattr(getattr(unit, "block", None), "kind", None) is not None
        and unit.block.kind.value == "qualify"
    )
    # The tail `[not] any` (a `semi`/`anti` join before S6) reads the terminal.
    (read,) = probe.block_reads(query)
    terminal = read.target.producer
    assert read.kind == "exists" and read.predicate is not None
    assert (kind == "anti") is (" WHERE (NOT EXISTS (" in sql)
    assert qualify.scan.body is window
    assert terminal.scan.body is qualify
    assert len(terminal.columns) == (2 if variant == "selected" else 1)
    assert [column.selected for column in window.window.columns] == [
        variant == "selected"
    ]
    # A coherent-looking read that skips QUALIFY cannot retain the terminal.
    try:
        object.__setattr__(read.target, "producer", window)
        assert not verify_row_query(artifact.request, query)
    finally:
        object.__setattr__(read.target, "producer", terminal)
    assert verify_row_query(artifact.request, query)
    key = cases.window_key("A_window_qualify", variant)
    expected = [
        [cases._integer(v)]
        for v in (
            ("0", "1")
            if variant == "selected"
            else (cases.WINDOW_BIG, cases.WINDOW_BIG)
        )
    ]
    assert cases.WINDOW_EXPECTATIONS[key] == expected
    assert cases.window_metadata(target, key) == [20 if target == "postgres" else 8]
    assert cases.WINDOW_LABELS[key] == ("record_id",)
    assert cases.WINDOW_COLUMNS[key] == ("Int",)

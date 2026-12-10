from __future__ import annotations

import contextlib
import io
import json
import tempfile
from collections.abc import Sequence
from pathlib import Path

import pytest

import pietto.cli as cli
from _pietto_semantic_expressions import (
    Analysis,
    Diagnostic,
    Location,
    analysis,
    diagnostics,
)

SOURCE = 'shape Row:\n    id: UUID\nsource rows: Row = postgres.table("rows")\n'


def test_table_self_cycle_reports_p2302() -> None:
    result = analysis("table loop:\n    from loop\n    select:\n        id\n")

    assert _diagnostics(result) == [
        ("PIE-S2302", "error", "Relation cycle detected: loop -> loop")
    ]


def test_table_table_cycle_reports_one_p2302() -> None:
    result = analysis(
        "table first:\n"
        "    from second\n"
        "    select:\n"
        "        id\n"
        "table second:\n"
        "    from first\n"
        "    select:\n"
        "        id\n"
    )

    assert _diagnostics(result) == [
        (
            "PIE-S2302",
            "error",
            "Relation cycle detected: first -> second -> first",
        )
    ]


def test_query_table_mixed_cycle_reports_p2302() -> None:
    result = analysis(
        "query output:\n"
        "    from projected\n"
        "    select:\n"
        "        id\n"
        "table projected:\n"
        "    from output\n"
        "    select:\n"
        "        id\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2302"]
    assert result.diagnostics[0].message == (
        "Relation cycle detected: output -> projected -> output"
    )


def test_source_dependency_is_not_a_cycle() -> None:
    result = analysis(
        SOURCE + "table projected:\n    from rows\n    select:\n        id\n"
    )

    assert not any(diagnostic.code == "PIE-S2302" for diagnostic in result.diagnostics)


def test_acyclic_relation_chain_has_no_cycle_diagnostic() -> None:
    result = analysis(
        SOURCE + "table first:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "query second:\n"
        "    from first\n"
        "    select:\n"
        "        id\n"
        "table third:\n"
        "    from second\n"
        "    select:\n"
        "        id\n"
    )

    assert result.diagnostics == ()


def test_cycle_diagnostics_are_deterministic_and_use_closing_from_spans() -> None:
    found = diagnostics(
        "table first:\n"
        "    from second\n"
        "    select:\n"
        "        id\n"
        "table second:\n"
        "    from first\n"
        "    select:\n"
        "        id\n"
        "query self_cycle:\n"
        "    from self_cycle\n"
        "    select:\n"
        "        id\n"
    )

    # Each at the FROM clause that closes its cycle.
    assert _located(list(found)) == [
        (
            "PIE-S2302",
            "error",
            "Relation cycle detected: first -> second -> first",
            (6, 5, 6, 15),
        ),
        (
            "PIE-S2302",
            "error",
            "Relation cycle detected: self_cycle -> self_cycle",
            (10, 5, 10, 20),
        ),
    ]


def test_unknown_relation_still_reports_only_p2301() -> None:
    result = analysis("table projected:\n    from missing\n    select:\n        id\n")

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2301"]


def test_cycle_suppresses_field_diagnostics_but_not_an_unknown_function() -> None:
    result = analysis(
        "table first:\n"
        "    from second\n"
        "    where unknown_predicate(missing_where)\n"
        "    select:\n"
        "        missing_first\n"
        "table second:\n"
        "    from first\n"
        "    select:\n"
        "        missing_second\n"
    )

    # The cycle explains the unknown fields; a function name reads none of them.
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
    ] == [
        ("PIE-S2103", "Unknown function: unknown_predicate", 3, 11),
        ("PIE-S2302", "Relation cycle detected: first -> second -> first", 7, 5),
    ]


def test_a_join_target_closes_a_cycle_at_the_join_only_with_join_edges() -> None:
    script = (
        SOURCE + "table second:\n"
        "    from first\n"
        "    select:\n"
        "        id\n"
        "table first:\n"
        "    from rows\n"
        "    let peer = second\n"
        "    inner join peer on peer.id == rows.id\n"
        "    select:\n"
        "        id\n"
    )
    # FROM edges alone (a LEGACY_FLAT project check) close no cycle.
    assert _cycles(_flat_check(script)) == []
    assert _located(diagnostics(script)) == [
        (
            "PIE-S2302",
            "error",
            "Relation cycle detected: second -> first -> second",
            (11, 5, 11, 42),
        )
    ]


def test_every_join_that_closes_a_cycle_reports_it_in_join_order() -> None:
    script = (
        SOURCE + "table loop:\n"
        "    from rows\n"
        "    let again = loop\n"
        "    inner join again on rows.id == again.id\n"
        "    let other = rows\n"
        "    left join other on other.id == rows.id\n"
        "    cross join missing\n"
        "    let twice = loop\n"
        "    left join twice on twice.id == rows.id\n"
        "    select:\n"
        "        id\n"
    )
    # A source target and an unresolved target are no dependency edges.
    assert _cycles(diagnostics(script)) == [
        ("PIE-S2302", "error", "Relation cycle detected: loop -> loop", span)
        for span in ((7, 5, 7, 44), (12, 5, 12, 43))
    ]


def test_join_edges_are_followed_after_the_from_edge() -> None:
    script = (
        SOURCE + "table hub:\n"
        "    from back_from\n"
        "    let peer = back_join\n"
        "    inner join peer on peer.id == back_from.id\n"
        "    select:\n"
        "        id\n"
        "table back_from:\n"
        "    from hub\n"
        "    select:\n"
        "        id\n"
        "table back_join:\n"
        "    from hub\n"
        "    select:\n"
        "        id\n"
    )
    assert _located(diagnostics(script)) == [
        (
            "PIE-S2302",
            "error",
            "Relation cycle detected: hub -> back_from -> hub",
            (11, 5, 11, 13),
        ),
        (
            "PIE-S2302",
            "error",
            "Relation cycle detected: hub -> back_join -> hub",
            (15, 5, 15, 13),
        ),
    ]


FIGURE_EIGHT = {
    "a": "table a:\n    from b\n    let x = c\n    cross join x\n    select:\n        id\n",
    "b": "table b:\n    from a\n    select:\n        id\n",
    "c": "query c:\n    from rows\n    let y = b\n    cross join y\n"
    "    select:\n        id\n",
    "d": "table d:\n    from c\n    select:\n        id\n",
}


@pytest.mark.parametrize(
    ("order", "cycles"),
    [
        ("abcd", [("a -> b -> a", (11, 5, 11, 11))]),
        (
            "cabd",
            [("b -> a -> b", (11, 5, 11, 11)), ("c -> b -> a -> c", (13, 5, 13, 17))],
        ),
    ],
)
def test_every_relation_on_a_cycle_is_cyclic_whatever_the_definition_order(
    order: str, cycles: list[tuple[str, tuple[int, int, int, int]]]
) -> None:
    script = SOURCE + "".join(FIGURE_EIGHT[name] for name in order)
    # Query c is on the cycle a -> c -> b -> a, which no report names when a
    # is written first; d only reads the cycle.
    assert _cycles(diagnostics(script)) == [
        ("PIE-S2302", "error", f"Relation cycle detected: {path}", span)
        for path, span in cycles
    ]


@pytest.mark.parametrize(
    ("order", "path", "span"),
    [
        ("abcd", "a -> b -> a", (11, 5, 11, 11)),
        ("cabd", "a -> b -> a", (17, 5, 17, 11)),
        ("dcba", "b -> a -> b", (19, 5, 19, 11)),
    ],
)
def test_without_join_edges_every_cycle_is_reported_with_all_its_relations(
    order: str, path: str, span: tuple[int, int, int, int]
) -> None:
    script = SOURCE + "".join(FIGURE_EIGHT[name] for name in order)
    # Without JOIN edges, as a LEGACY_FLAT project check has them, every
    # relation reads one input: the one cycle is reported and names all of
    # its relations, whatever the order.
    assert _cycles(_flat_check(script)) == [
        ("PIE-S2302", "error", f"Relation cycle detected: {path}", span)
    ]


INNER_EIGHT = {
    "a": "table a:\n    from b\n    let x = c\n    inner join x\n    select:\n        id\n",
    "b": "table b:\n    from a\n    select:\n        id\n",
    "c": "query c:\n    from rows\n    let y = b\n    inner join y\n"
    "    select:\n        id\n",
}


@pytest.mark.parametrize(
    ("order", "span"), [("abc", (11, 5, 11, 11)), ("cab", (17, 5, 17, 11))]
)
def test_a_project_namespace_analysis_reports_only_the_from_cycle(
    order: str, span: tuple[int, int, int, int]
) -> None:
    script = SOURCE + "".join(INNER_EIGHT[name] for name in order)

    # A LEGACY_FLAT check passes no JOIN edges, so of the cycles a -> b -> a
    # and a -> c -> b -> a it reports only the one that FROM closes; the
    # project model refuses each JOIN, as that project mode has none.
    assert _cycles(_flat_check(script)) == [
        ("PIE-S2302", "error", "Relation cycle detected: a -> b -> a", span)
    ]


def _flat_check(source: str) -> list[Diagnostic]:
    """`check --project` of a LEGACY_FLAT (schema version 1) project."""
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        (root / "pietto.toml").write_text(
            'schema_version = 1\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
        )
        (root / "main.pietto").write_text(source, encoding="utf-8")
        stdout = io.StringIO()
        with contextlib.redirect_stdout(stdout):
            cli.main(["check", "--project", str(root), "--format", "json"])
    return [
        Diagnostic(
            item["code"],
            item["severity"],
            item["message"],
            Location(*(item["location"][key] for key in _SPAN)),
        )
        for item in json.loads(stdout.getvalue())["diagnostics"]
    ]


def _cycles(found: Sequence[Diagnostic]) -> list[tuple]:
    """The PIE-S2302 reports, located."""
    return _located([item for item in found if item.code == "PIE-S2302"])


_SPAN = ("line", "column", "end_line", "end_column")


def _located(
    diagnostics: Sequence[Diagnostic],
) -> list[tuple[str, str, str, tuple[int | None, ...]]]:
    return [
        (
            diagnostic.code,
            diagnostic.severity,
            diagnostic.message,
            (
                diagnostic.location.line,
                diagnostic.location.column,
                diagnostic.location.end_line,
                diagnostic.location.end_column,
            ),
        )
        for diagnostic in diagnostics
    ]


def _diagnostics(result: Analysis) -> list[tuple[str, str, str]]:
    return [
        (diagnostic.code, diagnostic.severity, diagnostic.message)
        for diagnostic in result.diagnostics
    ]

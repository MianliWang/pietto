from __future__ import annotations

import pytest

from _pietto_semantic_expressions import diagnostics, error_codes, run_json

SOURCE = 'shape Row:\n    id: UUID\nsource rows: Row = postgres.table("rows")\n'


def test_table_from_source_resolves_to_source() -> None:
    source = SOURCE + "table projected:\n    from rows\n    select:\n        id\n"

    assert _inputs(source) == {"projected": ("rows", "source")}
    assert diagnostics(source) == ()


def test_query_from_source_resolves_to_source() -> None:
    assert _inputs(
        SOURCE + "query output:\n    from rows\n    select:\n        id\n"
    ) == {"output": ("rows", "source")}


def test_query_from_table_resolves_to_table() -> None:
    assert _inputs(
        SOURCE + "table projected:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "query output:\n"
        "    from projected\n"
        "    select:\n"
        "        id\n"
    ) == {"projected": ("rows", "source"), "output": ("projected", "table")}


def test_table_from_query_resolves_to_query() -> None:
    assert _inputs(
        SOURCE + "query projected:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "table materialized:\n"
        "    from projected\n"
        "    select:\n"
        "        id\n"
    ) == {"projected": ("rows", "source"), "materialized": ("projected", "query")}


def test_forward_relation_references_resolve() -> None:
    source = (
        "query output:\n"
        "    from projected\n"
        "    select:\n"
        "        id\n"
        "table projected:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "shape Row:\n"
        "    id: UUID\n"
        'source rows: Row = postgres.table("rows")\n'
    )

    assert _inputs(source) == {
        "output": ("projected", "table"),
        "projected": ("rows", "source"),
    }
    assert diagnostics(source) == ()


def test_unknown_relation_reports_p2301() -> None:
    found = diagnostics("table projected:\n    from missing\n    select:\n        id\n")

    assert [
        (diagnostic.code, diagnostic.severity, diagnostic.message)
        for diagnostic in found
    ] == [("PIE-S2301", "error", "Unknown relation: missing")]


def test_unknown_relation_diagnostic_uses_from_clause_span() -> None:
    (diagnostic,) = diagnostics(
        "query output:\n    from missing\n    select:\n        id\n"
    )

    # The span of `from missing`.
    assert tuple(diagnostic.location) == (2, 5, 2, 17)


def test_relation_resolution_continues_after_unknown_target() -> None:
    found = diagnostics(
        SOURCE + "table broken:\n"
        "    from missing\n"
        "    select:\n"
        "        id\n"
        "query output:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
    )

    # `output` reads `id` from `rows` without a diagnostic of its own.
    assert [diagnostic.code for diagnostic in found] == ["PIE-S2301"]


def test_unknown_calls_are_reported_before_their_bare_name_arguments() -> None:
    found = diagnostics(
        SOURCE + "table projected:\n"
        "    from rows\n"
        "    where unknown_predicate(missing_field)\n"
        "    select:\n"
        "        missing_field\n"
        "        computed = unknown_call(missing_field)\n"
    )

    assert [(diagnostic.code, diagnostic.message) for diagnostic in found] == [
        ("PIE-S2103", "Unknown function: unknown_predicate"),
        ("PIE-S2102", "Unknown field: missing_field"),
        ("PIE-S2103", "Unknown function: unknown_call"),
    ]


def test_duplicate_relation_uses_first_binding_for_from_resolution() -> None:
    found = diagnostics(
        SOURCE + "table rows:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "query output:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
    )

    # Neither `from rows` is a cycle: both read the first binding, the source.
    assert [diagnostic.code for diagnostic in found] == ["PIE-S2001"]


def test_relation_cycles_are_resolved_and_diagnosed() -> None:
    found = diagnostics(
        "table first:\n"
        "    from second\n"
        "    select:\n"
        "        id\n"
        "table second:\n"
        "    from first\n"
        "    select:\n"
        "        id\n"
    )

    assert [diagnostic.code for diagnostic in found] == ["PIE-S2302"]


def test_other_distinct_forms_name_the_project_that_completes_them() -> None:
    found = diagnostics(
        'shape Row:\n    id: Json\nsource rows: Row = postgres.table("rows")\n'
        "query d:\n    from rows\n    select distinct:\n        id\n"
    )

    assert [
        (d.code, d.severity, d.location.line, d.location.column, d.message)
        for d in found
    ] == [
        (
            "PIE-S2334",
            "error",
            6,
            12,
            "SELECT DISTINCT is available only when an EXPLICIT_MODULES project "
            "(schema version 2) completes it.",
        )
    ]


def test_distinct_over_a_name_that_is_no_field_names_no_project() -> None:
    """A single file takes this DISTINCT once the name is right, and no project takes it before."""
    source = (
        'shape Row:\n    id: Int\n    kind: Text\nsource rows: Row = postgres.table("rows")\n'
        "query d:\n    from rows\n    select distinct {}\n"
    )

    assert [
        (d.code, d.location.column, d.message)
        for d in diagnostics(source.format("kidn"))
    ] == [
        (
            "PIE-S2334",
            12,
            "SELECT DISTINCT in a single file reads fields of its source, and `kidn` is none.",
        ),
        ("PIE-S2102", 21, "Unknown field: kidn; did you mean `kind`?"),
    ]
    assert diagnostics(source.format("kind")) == ()


_READS = (
    'shape Row:\n    id: UUID\nsource rows: Row = postgres.table("rows")\n'
    "table kept:\n    from rows\n    select id\n"
    "query from_table:\n    from kept\n    select id\n"
    "query from_query:\n    from from_table\n    select id\n"
    "query joined:\n    from rows\n    let k = kept\n"
    "    inner join k on k.id == rows.id\n    select rows.id\n"
    "query tested:\n    from rows\n"
    "    where any(k.id == rows.id for k in kept)\n    select id\n"
    "query filtered:\n    from rows\n"
    "    where any(k.id == rows.id for k in kept)\n"
    "    let other = rows\n    left join other on other.id == rows.id\n"
    "    select rows.id\n"
)


@pytest.mark.parametrize("mode", ["loose", "checked", "strict"])
def test_reads_of_a_relation_of_the_file_report_nothing(mode: str) -> None:
    """A FROM, a JOIN and an ANY that read a table or query of the file report
    nothing in any check mode: single-file SQL defines each table or query
    that a statement reads as a CTE of that statement."""

    assert diagnostics(_READS, "--check-mode", mode) == ()


def _inputs(source: str) -> dict[str, tuple[str, str]]:
    """Each relation's FROM input as `explain` resolves it: (name, kind)."""
    document = run_json("explain", source)
    return {
        relation["name"]: (relation["input"]["name"], relation["input"]["kind"])
        for relation in document["metadata"]["relations"]
    }


_DISTINCT = """shape Row:
    id: Int
    n: Int | None
    label: Text
source rows: Row = postgres.table("rows")
query q:
    from rows
"""


@pytest.mark.parametrize("mode", ["loose", "checked", "strict"])
def test_single_file_distinct_requires_visible_order_fields(mode: str) -> None:
    read = _DISTINCT + "    select distinct key = rows.n\n"
    for order in ["n", "rows.n", "key"]:
        assert (
            error_codes(read + f"    order by {order} desc\n", "--check-mode", mode)
            == []
        )

    for order in ["id", "rows.id"]:
        found = diagnostics(read + f"    order by {order}\n", "--check-mode", mode)
        assert [(d.code, d.location.line, d.location.column) for d in found] == [
            ("PIE-S2340", 9, 14)
        ]

    # An ambiguous alias cannot turn a hidden input into a visible key.
    assert error_codes(
        _DISTINCT + "    select distinct id = n\n    order by id\n",
        "--check-mode",
        mode,
    ) == ["PIE-S2102", "PIE-S2340"]


@pytest.mark.parametrize(
    "source",
    [
        _DISTINCT.replace("id: Int", "id: Bytes") + "    select distinct id, label\n",
        _DISTINCT + "    select distinct k = id + 1\n",
        _DISTINCT + "    select distinct k = count()\n",
        _DISTINCT + "    let k = id\n    select distinct k\n",
        _DISTINCT + "    select id\nquery r:\n    from q\n    select distinct id\n",
        pytest.param(
            _DISTINCT + "    select id, extra = n\n"
            "query h:\n    union all q, q\n"
            "query copy:\n    from h\n    select distinct id, saved = extra\n",
            id="set-input",
        ),
        _DISTINCT.replace("postgres.table", "sqlite.table").replace(
            "id: Int", "id: UUID"
        )
        + "    select distinct id\n",
        _DISTINCT.replace("rows: Row =", "rows =") + "    select distinct id\n",
    ],
)
def test_single_file_distinct_keeps_the_remaining_availability_gate(
    source: str,
) -> None:
    assert "PIE-S2334" in error_codes(source)


@pytest.mark.parametrize("target", ["postgres", "mysql", "sqlite"])
def test_distinct_direct_columns_keep_aliases_and_hidden_order_checks(
    target: str,
) -> None:
    src = _DISTINCT.replace("postgres.table", target + ".table")
    projected = src + "    select distinct k = rows.n, label\n"
    assert not error_codes(projected + "    order by k, label desc\n    limit 2\n")
    assert error_codes(projected + "    order by rows.id\n") == ["PIE-S2340"]

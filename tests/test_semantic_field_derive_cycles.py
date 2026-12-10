from __future__ import annotations

from typing import Any

import pytest
from _pietto_semantic_check import check


def test_derived_field_depending_on_base_field_is_acyclic() -> None:
    result = check(
        "shape User:\n    email: Text\n    email_norm: Text derive lower(trim(email))\n"
    )

    assert result.diagnostics == ()


def test_derived_field_can_depend_on_earlier_derived_field() -> None:
    result = check(
        "shape User:\n"
        "    email: Text\n"
        "    email_norm: Text derive lower(email)\n"
        "    display_email: Text derive lower(email_norm)\n"
    )

    assert result.diagnostics == ()


def test_derived_field_can_depend_on_later_derived_field() -> None:
    result = check(
        "shape User:\n"
        "    display_email: Text derive lower(email_norm)\n"
        "    email_norm: Text derive lower(email)\n"
        "    email: Text\n"
    )

    assert result.diagnostics == ()


def test_direct_field_derive_cycle_reports_pie_s2504() -> None:
    result = check("shape User:\n    a: Text derive a\n")

    assert _diagnostics(result.diagnostics) == [
        ("PIE-S2504", "error", "Derived field cycle involving a")
    ]


def test_two_field_derive_cycle_reports_once_at_earliest_field() -> None:
    (diagnostic,) = check(
        "shape User:\n    a: Text derive b\n    b: Text derive a\n",
        "field-cycles.pietto",
    ).diagnostics

    assert _diagnostics((diagnostic,)) == [
        ("PIE-S2504", "error", "Derived field cycle involving a")
    ]
    # At the earliest field, `a: Text derive b`.
    assert diagnostic.location.path == "field-cycles.pietto"
    assert (
        diagnostic.location.line,
        diagnostic.location.column,
        diagnostic.location.end_line,
        diagnostic.location.end_column,
    ) == (2, 5, 2, 21)


def test_three_field_derive_cycle_reports_once() -> None:
    result = check(
        "shape User:\n"
        "    a: Text derive b\n"
        "    b: Text derive c\n"
        "    c: Text derive a\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2504"]
    assert result.diagnostics[0].message == "Derived field cycle involving a"


def test_nested_builtin_call_dependency_participates_in_cycle() -> None:
    result = check(
        "shape User:\n"
        "    a: Text derive lower(trim(b))\n"
        "    b: Text derive lower(trim(a))\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2504"]


def test_comparison_dependencies_participate_in_cycle() -> None:
    result = check(
        "shape Flags:\n    a: Bool derive b == True\n    b: Bool derive a == True\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2504"]


def test_is_null_dependencies_participate_in_cycle() -> None:
    result = check(
        "shape Flags:\n    a: Bool derive b is None\n    b: Bool derive a is not None\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2504"]


@pytest.mark.parametrize(
    "source",
    (
        "shape Flags:\n    a: Bool derive b if True else False\n    b: Bool derive a\n",
        "shape Flags:\n    a: Bool derive b in (True,)\n    b: Bool derive a\n",
    ),
    ids=("conditional", "membership"),
)
def test_new_composite_expression_dependencies_participate_in_cycles(
    source: str,
) -> None:
    result = check(source)

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2504"]


def test_unknown_field_does_not_create_fake_cycle() -> None:
    result = check("shape User:\n    a: Text derive lower(missing)\n")

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2102"]


def test_shapes_are_checked_independently() -> None:
    result = check(
        "shape First:\n"
        "    a: Text derive a\n"
        "shape Second:\n"
        "    a: Text derive b\n"
        "    b: Text derive a\n"
    )

    assert [
        (diagnostic.location.line, diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
    ] == [
        (2, "PIE-S2504", "Derived field cycle involving a"),
        (4, "PIE-S2504", "Derived field cycle involving a"),
    ]


def test_disjoint_cycles_are_reported_in_source_order() -> None:
    result = check(
        "shape Record:\n"
        "    first: Text derive second\n"
        "    second: Text derive first\n"
        "    third: Text derive fourth\n"
        "    fourth: Text derive third\n"
    )

    assert [
        (diagnostic.location.line, diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
    ] == [
        (2, "PIE-S2504", "Derived field cycle involving first"),
        (4, "PIE-S2504", "Derived field cycle involving third"),
    ]


def _diagnostics(diagnostics: tuple[Any, ...]) -> list[tuple[str, str, str]]:
    return [
        (diagnostic.code, diagnostic.severity, diagnostic.message)
        for diagnostic in diagnostics
    ]

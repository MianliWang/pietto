from __future__ import annotations

from pathlib import Path

import pytest

import _pietto_cli_public as cli


def _diagnostics(tmp_path: Path, source: str) -> list[dict]:
    return cli.check(tmp_path, source).json["diagnostics"]


def _codes(tmp_path: Path, source: str) -> list[str]:
    return [d["code"] for d in _diagnostics(tmp_path, source)]


@pytest.mark.parametrize(
    "body",
    [
        "enabled",
        "amount >= 0",
        "label is not None",
        "True",
    ],
)
def test_known_bool_shape_check_passes(tmp_path: Path, body: str) -> None:
    source = (
        "shape Record:\n"
        "    enabled: Bool\n"
        "    amount: Int\n"
        "    label: Text | None\n"
        f"    valid = check({body})\n"
    )

    assert _diagnostics(tmp_path, source) == []


def test_known_non_bool_shape_check_reports_pie_s2202(tmp_path: Path) -> None:
    diagnostics = _diagnostics(
        tmp_path, "shape Record:\n    label: Text\n    valid_label = check(label)\n"
    )

    assert [(d["code"], d["severity"], d["message"]) for d in diagnostics] == [
        (
            "PIE-S2202",
            "error",
            'Expected Bool expression in shape check; a condition is a test: write `label != ""`',
        )
    ]


def test_known_bool_index_predicate_passes(tmp_path: Path) -> None:
    source = (
        "shape Record:\n"
        "    label: Text | None\n"
        "    active_label = index(label) when label is not None\n"
    )

    assert _diagnostics(tmp_path, source) == []


def test_known_non_bool_index_predicate_reports_pie_s2202(tmp_path: Path) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        "shape Record:\n    label: Text\n    active_label = index(label) when label\n",
    )

    assert [(d["code"], d["severity"], d["message"]) for d in diagnostics] == [
        (
            "PIE-S2202",
            "error",
            'Expected Bool expression in index predicate; a condition is a test: write `label != ""`',
        )
    ]


@pytest.mark.parametrize(
    ("item", "column"),
    [
        ("    valid_label = check(label)\n", 25),
        ("    active_label = index(label) when label\n", 38),
    ],
)
def test_shape_predicate_diagnostic_uses_expression_span(
    tmp_path: Path, item: str, column: int
) -> None:
    (diagnostic,) = _diagnostics(tmp_path, f"shape Record:\n    label: Text\n{item}")

    assert diagnostic["code"] == "PIE-S2202"
    assert diagnostic["location"] == {
        "path": "main.pietto",
        "line": 3,
        "column": column,
        "end_line": 3,
        "end_column": column + len("label"),
    }


def test_unknown_shape_field_suppresses_bool_cascade(tmp_path: Path) -> None:
    source = "shape Record:\n    label: Text\n    valid_label = check(missing)\n"

    assert _codes(tmp_path, source) == ["PIE-S2102"]


def test_unknown_field_type_suppresses_bool_cascade(tmp_path: Path) -> None:
    source = "shape Record:\n    value: Missing\n    valid_value = check(value)\n"

    assert _codes(tmp_path, source) == ["PIE-S2002"]


def test_unknown_shape_functions_do_not_cascade_to_bool_diagnostic(
    tmp_path: Path,
) -> None:
    source = (
        "shape Record:\n"
        "    label: Text\n"
        "    valid_label = check(unknown_check(label))\n"
        "    active_label = index(label) when unknown_index(label)\n"
    )

    assert _codes(tmp_path, source) == ["PIE-S2103", "PIE-S2103"]


def test_shape_predicate_diagnostics_follow_source_order(tmp_path: Path) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        "shape Record:\n"
        "    label: Text\n"
        "    amount: Int\n"
        "    valid_label = check(label)\n"
        "    positive_amount = index(amount) when amount\n",
    )

    assert [(d["location"]["line"], d["code"], d["message"]) for d in diagnostics] == [
        (
            4,
            "PIE-S2202",
            'Expected Bool expression in shape check; a condition is a test: write `label != ""`',
        ),
        (
            5,
            "PIE-S2202",
            "Expected Bool expression in index predicate; a condition is a test: write `amount != 0`",
        ),
    ]


def test_a_built_in_call_of_null_values_is_a_shape_condition_of_its_type(
    tmp_path: Path,
) -> None:
    """A built-in call whose always-null argument leaves its type unknown is a
    condition of the result type its signature fixes (before: accepted); an
    argument's own error explains an unknown type, so it adds nothing."""
    diagnostics = _diagnostics(
        tmp_path,
        "shape Record:\n"
        "    amount: Int\n"
        "    label: Text | None\n"
        "    sized = check(len(coalesce(None, None)))\n"
        "    unknown = check(len(missing))\n"
        "    by_label = index(label) when lower(coalesce(None, None))\n",
    )

    assert [
        (d["code"], d["location"]["line"], d["location"]["column"], d["message"])
        for d in diagnostics
    ] == [
        (
            "PIE-S2202",
            4,
            19,
            "Expected Bool expression in shape check; a condition is a test: write `x != 0`",
        ),
        ("PIE-S2102", 5, 25, "Unknown field: missing"),
        (
            "PIE-S2202",
            6,
            34,
            'Expected Bool expression in index predicate; a condition is a test: write `x != ""`',
        ),
    ]


def test_shape_predicates_mix_decimal_with_int_membership_as_queries_do(
    tmp_path: Path,
) -> None:
    # A shape check and an index condition type `in` as a query does: Decimal
    # mixes with Int, and Decimal with Float stays PIE-S2105.
    diagnostics = _diagnostics(
        tmp_path,
        "shape Record:\n"
        "    amount: Decimal(12, 2)\n"
        "    n: Int\n"
        "    f: Float\n"
        "    listed = check(amount in (1, 2.5))\n"
        "    mixed = check(amount in (f, 1))\n"
        "    listed_ix = index(amount) when n not in (amount, 3)\n",
    )

    assert [
        (d["code"], d["message"], d["location"]["line"], d["location"]["column"])
        for d in diagnostics
    ] == [
        (
            "PIE-S2105",
            "Invalid operands for operator in: a Decimal does not mix with a Float, "
            "here Decimal and Float; write Float(amount) for amount",
            6,
            19,
        )
    ]


def test_index_without_predicate_is_accepted(tmp_path: Path) -> None:
    source = "shape Record:\n    label: Text\n    label_idx = index(label)\n"

    assert _diagnostics(tmp_path, source) == []

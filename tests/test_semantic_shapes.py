from __future__ import annotations

from pathlib import Path

import pytest

import _pietto_cli_public as cli


def _diagnostics(tmp_path: Path, source: str) -> list[dict]:
    return cli.check(tmp_path, source).json["diagnostics"]


def _codes(tmp_path: Path, source: str) -> list[str]:
    return [d["code"] for d in _diagnostics(tmp_path, source)]


def _messages(tmp_path: Path, source: str, code: str) -> list[tuple[str, str]]:
    return [
        (d["severity"], d["message"])
        for d in _diagnostics(tmp_path, source)
        if d["code"] == code
    ]


def _project_check(tmp_path: Path, files: dict[str, str]) -> dict:
    root = cli.project(tmp_path, files)
    return cli.run("check", "--project", root, "--format", "json").json


def test_distinct_shape_item_names_have_no_duplicate_diagnostic(
    tmp_path: Path,
) -> None:
    source = (
        "shape User:\n"
        "    email: Text\n"
        "    valid_email = check(email is not None)\n"
        "    user_email = unique(email)\n"
        "    email_idx = index(email) when email is not None\n"
    )

    assert _diagnostics(tmp_path, source) == []


def test_duplicate_field_name_reports_p2501(tmp_path: Path) -> None:
    source = "shape User:\n    email: Text\n    email: Text | None\n"

    assert _messages(tmp_path, source, "PIE-S2501") == [
        ("error", "Duplicate shape item name in shape User: email")
    ]


@pytest.mark.parametrize(
    "conflicting_item",
    [
        "    email = check(True)\n",
        "    email = unique(email)\n",
        "    email = index(email)\n",
    ],
)
def test_field_name_conflicts_with_other_shape_item_kinds(
    tmp_path: Path, conflicting_item: str
) -> None:
    diagnostics = _diagnostics(
        tmp_path, f"shape User:\n    email: Text\n{conflicting_item}"
    )

    assert [(d["code"], d["message"]) for d in diagnostics] == [
        ("PIE-S2501", "Duplicate shape item name in shape User: email")
    ]


@pytest.mark.parametrize(
    "items",
    [
        ("    valid = check(True)\n    valid = check(False)\n"),
        ("    identity = unique(email)\n    identity = unique(email)\n"),
        ("    lookup = index(email)\n    lookup = index(email)\n"),
    ],
)
def test_duplicate_check_unique_and_index_names_report_p2501(
    tmp_path: Path, items: str
) -> None:
    assert _codes(tmp_path, f"shape User:\n    email: Text\n{items}") == ["PIE-S2501"]


def test_unique_target_existing_field_succeeds(tmp_path: Path) -> None:
    source = "shape User:\n    email: Text\n    user_email = unique(email)\n"

    assert _diagnostics(tmp_path, source) == []


def test_unique_unknown_target_reports_p2502(tmp_path: Path) -> None:
    source = "shape User:\n    email: Text\n    user_email = unique(missing_email)\n"

    assert _messages(tmp_path, source, "PIE-S2502") == [
        ("error", "Unknown target field in shape User: missing_email")
    ]


def test_index_target_existing_field_succeeds(tmp_path: Path) -> None:
    source = "shape User:\n    email: Text\n    user_email_idx = index(email)\n"

    assert _diagnostics(tmp_path, source) == []


def test_index_unknown_target_reports_p2502(tmp_path: Path) -> None:
    source = "shape User:\n    email: Text\n    user_email_idx = index(missing_email)\n"

    assert _messages(tmp_path, source, "PIE-S2502") == [
        ("error", "Unknown target field in shape User: missing_email")
    ]


@pytest.mark.parametrize(
    ("item", "message"),
    [
        (
            "user_email = unique(email, email)",
            "Duplicate target field in unique user_email: email",
        ),
        (
            "user_email_idx = index(email, email)",
            "Duplicate target field in index user_email_idx: email",
        ),
    ],
)
def test_repeated_target_field_reports_p2503(
    tmp_path: Path, item: str, message: str
) -> None:
    source = f"shape User:\n    email: Text\n    {item}\n"

    assert _messages(tmp_path, source, "PIE-S2503") == [("error", message)]


def test_shape_diagnostics_use_later_or_containing_item_spans(tmp_path: Path) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        "shape User:\n"
        "    email: Text\n"
        "    email: Text | None\n"
        "    missing_unique = unique(missing)\n"
        "    repeated_index = index(email, email)\n",
    )

    # Each diagnostic covers the whole later or containing shape item.
    assert [
        (
            d["code"],
            d["location"]["line"],
            d["location"]["column"],
            d["location"]["end_line"],
            d["location"]["end_column"],
        )
        for d in diagnostics
    ] == [
        ("PIE-S2501", 3, 5, 3, 23),
        ("PIE-S2502", 4, 5, 4, 37),
        ("PIE-S2503", 5, 5, 5, 41),
    ]


def test_shape_checks_continue_after_diagnostics(tmp_path: Path) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        "shape First:\n"
        "    id: UUID\n"
        "    missing_target = unique(missing)\n"
        "shape Second:\n"
        "    id: UUID\n"
        "    repeated_target = index(id, id)\n",
    )

    assert [(d["location"]["line"], d["code"]) for d in diagnostics] == [
        (3, "PIE-S2502"),
        (6, "PIE-S2503"),
    ]


def test_field_derive_unknown_function_reports_pie_s2103(tmp_path: Path) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        "shape User:\n"
        "    email: Text\n"
        "    normalized: Text derive unknown_call(email)\n"
        "    unchecked = check(email is not None)\n"
        "    partial_idx = index(email) when email is not None\n",
    )

    assert [(d["code"], d["message"]) for d in diagnostics] == [
        ("PIE-S2103", "Unknown function: unknown_call")
    ]


@pytest.mark.parametrize(
    ("item", "expected"),
    (
        (
            "k = unique(id, id)",
            ("PIE-S2503", "Duplicate target field in unique k: id", 3),
        ),
        (
            "i = index(id, id)",
            ("PIE-S2503", "Duplicate target field in index i: id", 3),
        ),
        (
            "k = unique(nosuch)",
            ("PIE-S2502", "Unknown target field in shape C: nosuch", 3),
        ),
        (
            "k = unique(id)\n    k = unique(id)",
            ("PIE-S2501", "Duplicate shape item name in shape C: k", 4),
        ),
    ),
)
def test_project_check_reports_the_single_file_shape_item_diagnostics(
    tmp_path: Path, item: str, expected: tuple[str, str, int]
) -> None:
    document = _project_check(
        tmp_path,
        {
            "main.pietto": f"shape C:\n    id: Int\n    {item}\n"
            'source cs: C = postgres.table("cs")\n'
            "query q:\n    from cs\n    select:\n        id\n"
        },
    )

    assert not document["ok"]
    assert [
        (d["code"], d["message"], d["location"]["line"])
        for d in document["diagnostics"]
    ] == [expected]


def test_project_check_orders_shape_item_diagnostics_by_module(tmp_path: Path) -> None:
    document = _project_check(
        tmp_path,
        {
            "a.pietto": "shape A:\n    id: Int\n    k = unique(nosuch)\n"
            'source as_: A = postgres.table("as_")\n'
            "relationship r(x: A, y: Nowhere): x.id == y.id\n"
            "query qa:\n    from as_\n    select:\n        id\n",
            "b.pietto": "shape B:\n    id: Int\n    i = index(id, id)\n"
            'source bs: B = postgres.table("bs")\n'
            "query qb:\n    from bs\n    select:\n        missing\n",
        },
    )

    # After the semantic analysis diagnostics, per module in selected-module
    # order, and before the relationship declaration diagnostics.
    assert [
        (d["location"]["path"], d["location"]["line"], d["code"])
        for d in document["diagnostics"]
    ][:4] == [
        ("b.pietto", 8, "PIE-S2102"),
        ("a.pietto", 3, "PIE-S2502"),
        ("b.pietto", 3, "PIE-S2503"),
        ("a.pietto", 5, "PIE-S2604"),
    ]

from __future__ import annotations

from typing import Any


import pytest

from pietto.parser_api import parse_source


@pytest.mark.parametrize(
    "source",
    [
        "table :\n    from users\n    select:\n        id\n",
        "table active_users\n    from users\n    select:\n        id\n",
        "table active_users:\n    select:\n        id\n",
        "table active_users:\n    from\n    select:\n        id\n",
        "table active_users:\n    from users\n",
        "table active_users:\n    from users\n    select:\n",
        "table active_users:\n    from users\n    where\n    select:\n        id\n",
        (
            "table active_users:\n"
            "    where deleted_at is None\n"
            "    from users\n"
            "    select:\n"
            "        id\n"
        ),
        (
            "table active_users:\n"
            "    from users\n"
            "    select:\n"
            "        id\n"
            "    where deleted_at is None\n"
        ),
        ("table active_users:\n    from users\n    select:\n        alias =\n"),
    ],
)
def test_malformed_tables_return_syntax_diagnostic(source: str) -> None:
    result = parse_source(source)

    assert _has_code(result, "PIE-P1000")


def test_select_assignment_remains_local_to_select_items() -> None:
    result = parse_source(
        "table active_users:\n"
        "    from users\n"
        "    where email_norm = lower(email)\n"
        "    select:\n"
        "        id\n"
    )

    assert _has_code(result, "PIE-P1000")


def test_table_rejects_old_postfix_nullability() -> None:
    result = parse_source(
        "shape User:\n"
        "    email: Email?\n"
        "table active_users:\n"
        "    from users\n"
        "    select:\n"
        "        email\n"
    )

    assert _has_code(result, "PIE-P1000")


def test_table_brace_block_reports_unsupported_brace() -> None:
    result = parse_source(
        "table active_users {\n    from users\n    select:\n        id\n}\n"
    )

    assert _has_code(result, "PIE-P1005")


def _has_code(result: Any, code: str) -> bool:
    return any(diagnostic.code == code for diagnostic in result.diagnostics)

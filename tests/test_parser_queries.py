from __future__ import annotations

from typing import Any


import pytest

from pietto.parser_api import parse_source


@pytest.mark.parametrize(
    "source",
    [
        "query :\n    from active_users\n    select:\n        email\n",
        "query active_user_emails\n    from active_users\n    select:\n        email\n",
        "query active_user_emails:\n    select:\n        email\n",
        "query active_user_emails:\n    from\n    select:\n        email\n",
        "query active_user_emails:\n    from active_users\n",
        "query active_user_emails:\n    from active_users\n    select:\n",
        (
            "query active_user_emails:\n"
            "    from active_users\n"
            "    where\n"
            "    select:\n"
            "        email\n"
        ),
        (
            "query active_user_emails:\n"
            "    where email is not None\n"
            "    from active_users\n"
            "    select:\n"
            "        email\n"
        ),
        (
            "query active_user_emails:\n"
            "    from active_users\n"
            "    select:\n"
            "        alias =\n"
        ),
    ],
)
def test_malformed_queries_return_syntax_diagnostic(source: str) -> None:
    result = parse_source(source)

    assert _has_code(result, "PIE-P1000")


@pytest.mark.parametrize(
    "source",
    [
        "query q():\n    from rows\n    select:\n        id\n",
        "table t(a: Int):\n    from rows\n    select:\n        id\n",
        (
            "query outer_query:\n"
            "    let inner_query(a: Int):\n"
            "        from rows\n"
            "        select:\n"
            "            id\n"
            "    from inner_query\n"
            "    select:\n"
            "        id\n"
        ),
        "query q(a):\n    from rows\n    select:\n        id\n",
    ],
)
def test_parameters_belong_only_to_a_nonempty_entry_query_header(source: str) -> None:
    result = parse_source(source)

    assert _has_code(result, "PIE-P1000")


def test_query_header_and_input_alias_guidance_parses_as_written() -> None:
    source = (
        "query filtered(\n    low: Int,\n    high: Int,\n):\n"
        "    let u = users\n"
        "    from u\n"
        "    let o = orders\n"
        "    left join o on u.id == o.user_id\n"
        "    where low <= u.id <= high\n"
        "    select id = u.id\n"
        "query numbers:\n"
        "    from generate_series(1, 3, 1) as n\n"
        "    select as = n\n"
    )
    assert not parse_source(source).diagnostics


@pytest.mark.parametrize(
    "header", ["query active_user_emails", "table active_user_emails"]
)
def test_missing_header_colon_keeps_one_recovered_diagnostic(header: str) -> None:
    result = parse_source(
        f"{header}\n    from active_users\n    select:\n        email\n"
    )

    assert [
        (item.code, item.location.line, item.location.column)
        for item in result.diagnostics
    ] == [("PIE-P1000", 1, len(header) + 1)]
    assert result.diagnostics[0].message == "Missing ':' before end of line."


def test_query_rejects_nested_query_syntax() -> None:
    result = parse_source(
        "query outer_query:\n"
        "    from active_users\n"
        "    select:\n"
        "        query inner_query:\n"
        "            from active_users\n"
        "            select:\n"
        "                email\n"
    )

    assert _has_code(result, "PIE-P1000")


def test_query_select_assignment_remains_local_to_select_items() -> None:
    result = parse_source(
        "query active_user_emails:\n"
        "    from active_users\n"
        "    where normalized = lower(email)\n"
        "    select:\n"
        "        email\n"
    )

    assert _has_code(result, "PIE-P1000")


def test_query_rejects_old_postfix_nullability() -> None:
    result = parse_source(
        "shape User:\n"
        "    email: Email?\n"
        "query active_user_emails:\n"
        "    from active_users\n"
        "    select:\n"
        "        email\n"
    )

    assert _has_code(result, "PIE-P1000")


def test_query_brace_block_reports_unsupported_brace() -> None:
    result = parse_source(
        "query active_user_emails {\n"
        "    from active_users\n"
        "    select:\n"
        "        email\n"
        "}\n"
    )

    assert _has_code(result, "PIE-P1005")


def _has_code(result: Any, code: str) -> bool:
    return any(diagnostic.code == code for diagnostic in result.diagnostics)

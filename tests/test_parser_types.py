from __future__ import annotations

from pietto.parser_api import parse_source


def test_type_alias_including_none_is_refused_where_the_alias_is_declared() -> None:
    result = parse_source("type MaybeAge = Int | None\ntype Other = Int nullable\n")

    assert [
        (item.code, item.location.line, item.location.column, item.suggestion)
        for item in result.diagnostics
    ] == [
        (
            "PIE-P1000",
            line,
            column,
            "Declare 'type Name = T' and write 'Name | None' where a value may be None.",
        )
        for line, column in ((1, 21), (2, 18))
    ]


def test_old_question_mark_nullability_is_rejected() -> None:
    result = parse_source("type MaybeAge = Int?\n")

    assert any(diagnostic.code == "PIE-P1000" for diagnostic in result.diagnostics)


def test_enum_header_line_without_colon_is_refused_with_a_suggestion() -> None:
    result = parse_source("enum OrderStatus pending, paid\n")

    assert [
        (item.code, item.location.line, item.location.column, item.suggestion)
        for item in result.diagnostics
    ] == [
        (
            "PIE-P1000",
            1,
            18,
            "Write ':' after the enum name, as in 'enum Status: active, suspended'.",
        )
    ]


def test_enum_header_line_rejects_a_trailing_comma_and_a_following_block() -> None:
    trailing = parse_source("enum S: a, b,\n")
    block = parse_source("enum S: a\n    b\n")

    assert [
        (item.code, item.message, item.location.line, item.location.column)
        for result in (trailing, block)
        for item in result.diagnostics
    ] == [
        (
            "PIE-P1000",
            "A trailing comma does not continue a list on the next line; "
            "remove the comma.",
            1,
            13,
        ),
        (
            "PIE-P1000",
            "This clause already has its content on the header line after ':'; "
            "an indented block cannot follow it.",
            2,
            5,
        ),
    ]

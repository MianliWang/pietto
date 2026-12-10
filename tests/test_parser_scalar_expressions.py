from __future__ import annotations


import pytest


from pietto.parser_api import parse_source


@pytest.mark.parametrize(
    "text",
    [
        "scalar last_day",
        "scalar a.b.c",
        "id in vip.id",
        "exists a.b",
        "id in f(1)",
    ],
)
def test_unlisted_relation_reference_spellings_are_syntax_errors(text: str) -> None:
    result = parse_source(f"type Result = Bool ensure {text}\n")

    assert any(item.code == "PIE-P1000" for item in result.diagnostics)


def test_modern_constraint_and_derive_bodies_require_explicit_return() -> None:

    result = parse_source(
        "constraint Positive(value: Int) -> Bool:\n"
        "    return value > 0\n"
        "derive Increment(value: Int) -> Int:\n"
        "    return value + 1\n"
    )
    assert result.diagnostics == ()
    retired = parse_source("constraint Positive(value: Int) -> Bool:\n    value > 0\n")
    assert (
        retired.diagnostics[0].suggestion == "Add 'return' before the body expression."
    )


def test_minus_signs_written_together_warn_that_they_are_no_comment() -> None:
    # `100 -- 50` is `100 - (-50)`, which SQL would read as `100` and a
    # comment. Each run of minus signs written together warns once, at its
    # first two; spaced signs, a `#` comment and text do not warn.
    result = parse_source(
        "type A = Int ensure self > 100 -- 50\n"
        "type B = Int ensure self == --1 + 1 --- 2\n"
        "type C = Int ensure self > 100 - -50 # -- not code\n"
        'type D = Text ensure self != "a--b"\n',
        path="minus.pietto",
    )
    assert [
        (
            item.code,
            item.severity.value,
            item.location.line,
            item.location.column,
            item.location.end_column,
        )
        for item in result.diagnostics
    ] == [
        ("PIE-P1009", "warning", 1, 32, 34),
        ("PIE-P1009", "warning", 2, 29, 31),
        ("PIE-P1009", "warning", 2, 37, 39),
    ]
    assert result.diagnostics[0].message == (
        "`--` is not a comment in Pietto: it is two minus signs, so `a -- b` is "
        "`a - (-b)`; start a comment with `#`, or write `- -b` for the minus signs"
    )

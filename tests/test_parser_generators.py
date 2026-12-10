"""Generator calls: `BODY for o in SOURCE [if TEST]` as a call's only
argument, read by a primary expression (Phase73 S02)."""

from __future__ import annotations


import pytest

from pietto.parser_api import parse_source


_BRACKETS = (
    "Write the generator without brackets, as in "
    "`sum(1 for o in c.xs if ...)`; count a row's list with `len(c.xs)`."
)


@pytest.mark.parametrize(
    ("item", "message"),
    [
        (
            "sum(1 for o in group for p in group)",
            (4, 40, "Unexpected 'for'; expected ')'."),
        ),
        (
            "sum(1 for o in group if o.a if o.b)",
            (4, 47, "Missing ')' before 'if'."),
        ),
        ("sum(x for o in group, 0)", (4, 39, "Missing ')' before ','.")),
        (
            "len([o for o in group])",
            (4, 23, f"Unexpected '['; expected an expression or ')'. {_BRACKETS}"),
        ),
        (
            "sum([o.v for o in c.xs])",
            (4, 23, f"Unexpected '['; expected an expression or ')'. {_BRACKETS}"),
        ),
        (
            "max([1, 2])",
            (4, 23, "Unexpected '['; expected an expression or ')'."),
        ),
    ],
)
def test_a_second_for_or_if_and_a_second_argument_stay_parse_errors(
    item: str, message: tuple[int, int, str]
) -> None:
    parsed = parse_source(
        f"query q:\n    from orders\n    group by k\n    select k, n = {item}\n"
    )

    assert [
        (d.code, d.location.line, d.location.column, d.message)
        for d in parsed.diagnostics
    ] == [("PIE-P1000", *message)]


@pytest.mark.parametrize(
    ("source", "message"),
    [
        (
            # A window call keeps callSuffix: its generator is no call argument.
            "query q:\n    from orders\n    select:\n"
            "        r = sum(1 for o in group) window(order by id)\n",
            (
                4,
                35,
                "Unexpected 'window'; expected ',' or end of line. A window call "
                "is a whole `select:` item on a line of its own.",
            ),
        ),
        (
            "query q:\n    from generate_series(1 for o in group) as n\n    select n\n",
            (2, 28, "Unexpected 'for'; expected ')' or ','."),
        ),
        (
            "query q:\n    from orders\n    select id\n"
            "    qualify sum(1 for o in group) window(order by id) > 1\n",
            (4, 19, "Unexpected 'for'."),
        ),
    ],
)
def test_window_table_function_and_qualify_calls_take_no_generator(
    source: str, message: tuple[int, int, str]
) -> None:
    parsed = parse_source(source)

    assert [
        (d.code, d.location.line, d.location.column, d.message)
        for d in parsed.diagnostics
    ] == [("PIE-P1000", *message)]

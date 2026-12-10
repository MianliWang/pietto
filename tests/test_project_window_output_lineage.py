from __future__ import annotations


import pytest

from pietto.parser_api import parse_source

IDENTITIES = (
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
    "lag",
    "lead",
)

SOURCE_PREFIX = (
    "shape Row:\n"
    "    id: Int\n"
    "    category: Text | None\n"
    "    amount: Int | None\n"
    "    score: Float\n"
    'source rows: Row = postgres.table("rows")\n'
)


def _assert_case(case: int, bound: int) -> None:
    assert type(case) is int and 0 <= case < bound


@pytest.mark.parametrize("case", range(8))
def test_every_selected_window_output_still_requires_an_explicit_alias(
    case: int,
) -> None:
    _assert_case(case, 8)
    identity = IDENTITIES[case]
    call = (
        "ntile(4)"
        if identity == "ntile"
        else f"{identity}(amount)"
        if identity in {"lag", "lead"}
        else f"{identity}()"
    )
    source = (
        SOURCE_PREFIX + "query missing_alias:\n"
        "    from rows\n"
        "    select:\n"
        f"        {call} window(order by id)\n"
    )
    parsed = parse_source(source)
    assert parsed.diagnostics
    assert {item.code for item in parsed.diagnostics} == {"PIE-P1000"}

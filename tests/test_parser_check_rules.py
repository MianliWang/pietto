"""`check NAME:` blocks (Q16a): what the parser accepts, and the located refusals of the
clauses a check body does not hold."""

from __future__ import annotations

from pathlib import Path

import pytest

from pietto.cli import main
from pietto.parser_api import parse_source

CHECKS = """check lines_have_orders:
    from lineitem
    ensure any(LineOrder(lineitem, o) for o in orders)

check one_row_per_order:
    from orders
    group by o_orderkey
    ensure count() == 1

check positive_net:
    from lineitem
    let net = l_extendedprice * (1 - l_discount)
    where l_returnflag != "R"
    ensure net > 0
"""


def _refusals(source: str) -> list[tuple[str, int, int, str]]:
    return [
        (d.code, d.location.line, d.location.column, d.message)
        for d in parse_source(source).diagnostics
    ]


def test_check_blocks_parse_and_are_already_formatted(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    assert _refusals(CHECKS) == []
    path = tmp_path / "checks.pietto"
    path.write_text(CHECKS, encoding="utf-8")
    assert main(["fmt", "--check", str(path)]) == 0, capsys.readouterr()


def test_fmt_writes_a_check_as_a_query_body(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "checks.pietto"
    path.write_text(
        "check  positive_net :\n  from lineitem\n  ensure   l_tax>=0\n",
        encoding="utf-8",
    )
    assert main(["fmt", "--write", str(path)]) == 0, capsys.readouterr()
    assert path.read_text(encoding="utf-8") == (
        "check positive_net:\n    from lineitem\n    ensure l_tax >= 0\n"
    )


@pytest.mark.parametrize(
    ("clause", "word"),
    [
        ("order by o_orderkey", "order"),
        ("limit 3", "limit"),
        ("qualify o_total > 0", "qualify"),
    ],
)
def test_a_clause_a_check_body_lacks_is_refused_where_it_stands(
    clause: str, word: str
) -> None:
    found = _refusals(
        f"check c:\n    from orders\n    {clause}\n    ensure o_total > 0\n"
    )
    assert [(code, line, column) for code, line, column, _ in found] == [
        ("PIE-P1000", 3, 5)
    ]
    assert found[0][3].startswith(f"Unexpected '{word}'; expected ")
    assert "'ensure'" in found[0][3]


def test_a_check_needs_its_condition_and_holds_no_distinct() -> None:
    (missing,) = _refusals("check c:\n    from orders\n    select o_total\n")
    assert missing[:3] == ("PIE-P1000", 3, 19)
    assert missing[3].startswith("Unexpected end of block; expected ")
    assert "'ensure'" in missing[3]
    assert _refusals(
        "check c:\n    from orders\n    select distinct o_total\n    ensure o_total > 0\n"
    ) == [
        (
            "PIE-P1000",
            3,
            12,
            "A check reads every row of its body; remove `distinct`, or group by the"
            " fields whose values must not repeat.",
        )
    ]


def test_check_stays_a_name_outside_a_top_level_block() -> None:
    assert (
        _refusals(
            "shape Order:\n    check: Int\n    positive = check(check > 0)\n\n"
            "query q:\n    from orders\n    select check\n"
        )
        == []
    )

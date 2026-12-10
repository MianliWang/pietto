"""Window frame EXCLUDE as `pietto check` reports it.

The exclusion, peer-group and frame-interval models have no public output; the
crate test `pietto-semantic/tests/window_semantics.rs::window_test_sources_match_the_oracle`
drives them on every source these tests parsed.
"""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_cli_public import check

REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase60-slice7-exclude-semantics-v1.md"
CURRENT_FUNCTION_CALLS = (
    "row_number()",
    "rank()",
    "dense_rank()",
    "percent_rank()",
    "cume_dist()",
    "ntile(4)",
    "lag(value, 1, value)",
    "lead(value, 1, value)",
)


def _source(frame: str, *, call: str = "row_number()") -> str:
    return (
        "shape Row:\n"
        "    id: Int\n"
        "    value: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query framed:\n"
        "    from rows\n"
        "    select:\n"
        f"        result = {call} window(\n"
        "            order by\n"
        "                id\n"
        f"            {frame})\n"
    )


def test_standalone_exclude_is_rejected_and_new_words_remain_contextual(
    tmp_path: Path,
) -> None:
    standalone = check(tmp_path, _source("exclude ties"))
    assert standalone.code == 1
    assert [
        (item["code"], item["message"], item["location"]["line"])
        for item in standalone.json["diagnostics"]
    ] == [("PIE-P1000", "Unexpected 'exclude'; expected ')'.", 11)]

    contextual = check(
        tmp_path,
        "shape Row:\n"
        "    exclude: Int\n"
        "    no: Int\n"
        "    others: Int\n"
        "    ties: Int\n"
        'source ties: Row = postgres.table("ties")\n'
        "query others:\n"
        "    from ties\n"
        "    select:\n"
        "        exclude\n"
        "        no\n",
    )
    assert (contextual.code, contextual.json["diagnostics"]) == (0, [])


@pytest.mark.parametrize("call", CURRENT_FUNCTION_CALLS)
def test_current_functions_recognize_exclude_then_reject_the_explicit_frame(
    tmp_path: Path,
    call: str,
) -> None:
    result = check(tmp_path, _source("rows current row exclude ties", call=call))

    matching = [
        item for item in result.json["diagnostics"] if item["code"] == "PIE-S2104"
    ]
    assert len(matching) == 1
    assert matching[0]["message"] == (
        f"Invalid window frame for function {call.partition('(')[0]}: "
        "explicit ROWS frame is not allowed"
    )


def test_lowering_filter_later_owner_and_public_boundaries_remain_exact() -> None:
    document = " ".join(SPEC.read_text(encoding="utf-8").split())
    for evidence in (
        "EXCLUDE NO OTHERS",
        "EXCLUDE CURRENT ROW",
        "EXCLUDE GROUP",
        "EXCLUDE TIES",
        "partition -> ordering -> peer groups -> base frame bounds -> partition clipping -> EXCLUDE -> function evaluation",
        "frame including EXCLUDE -> candidate rows -> aggregate FILTER selects aggregate inputs",
        "Slice 8 owns query-local named-window resolution and inheritance",
        "Slice 9 owns the first legal frame-sensitive functions and production explicit-frame SQL activation",
        "Slice 10 owns backend capability gating",
        "Add Phase 60 EXCLUDE semantics",
    ):
        assert evidence in document

"""GROUPS frames as `pietto check` reports them.

The peer-group and GROUPS-interval models have no public output; the crate test
`pietto-semantic/tests/window_semantics.rs::window_test_sources_match_the_oracle`
drives them on every source these tests parsed.
"""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_cli_public import check

REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase60-slice6-groups-peer-semantics-v1.md"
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
        "    secondary: Int\n"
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


@pytest.mark.parametrize("call", CURRENT_FUNCTION_CALLS)
def test_every_current_function_rejects_authored_groups_after_recognition(
    tmp_path: Path,
    call: str,
) -> None:
    result = check(tmp_path, _source("groups current row", call=call))

    matching = [
        item for item in result.json["diagnostics"] if item["code"] == "PIE-S2104"
    ]
    assert len(matching) == 1
    assert matching[0]["message"] == (
        f"Invalid window frame for function {call.partition('(')[0]}: "
        "explicit GROUPS frame is not allowed"
    )


def test_groups_keyword_remains_contextual_outside_frame_clause(tmp_path: Path) -> None:
    source = (
        "shape Row:\n"
        "    groups: Int\n"
        'source groups: Row = postgres.table("groups")\n'
        "query selected:\n"
        "    from groups\n"
        "    select:\n"
        "        groups\n"
    )

    result = check(tmp_path, source)

    assert (result.code, result.json["diagnostics"]) == (0, [])


def test_slice6_spec_locks_peer_groups_lowering_and_later_owners() -> None:
    document = " ".join(SPEC.read_text(encoding="utf-8").split())
    for evidence in (
        "peer(a, b) iff every resolved ordering-key comparison is EQUAL",
        "no ORDER BY produces one partition-wide peer group",
        "GROUPS <bound>",
        "GROUPS BETWEEN <start> AND <end>",
        "GROUPS CURRENT ROW selects the complete current peer group",
        "GROUPS offsets count peer groups, not rows",
        "RANGE CURRENT ROW consumes the same PeerGroupPartition",
        "Phase 64 owns typed comparison, collation, NULL, NaN, and coercion details",
        "Slice 7 owns EXCLUDE effects",
        "Slice 9 owns the first legal frame-sensitive callers and SQL activation",
        "A2/M17/D0",
        "Slice 7 is neither implemented nor authorized",
        "Add Phase 60 GROUPS and peer semantics",
    ):
        assert evidence in document

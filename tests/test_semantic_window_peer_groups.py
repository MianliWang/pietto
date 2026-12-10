"""GROUPS frames as `pietto check` reports them.

The peer-group and GROUPS-interval models have no public output; the crate test
`pietto-semantic/tests/window_semantics.rs::window_test_sources_match_the_oracle`
drives them on every source these tests parsed.
"""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_cli_public import check
from pietto import _window_identity
from pietto.ast_nodes import OrderItem
from pietto.ast_nodes import QueryDef
from pietto.ast_nodes import WindowExpr
from pietto.parser_api import parse_source
from pietto.semantic.window_semantics import AuthoredWindowSpecification
from pietto.semantic.window_semantics import PeerComparisonEvidence
from pietto.semantic.window_semantics import PeerComparisonOutcome
from pietto.semantic.window_semantics import PeerGroupConstructionFailure
from pietto.semantic.window_semantics import PeerGroupPartition
from pietto.semantic.window_semantics import ValidatedFrame
from pietto.semantic.window_semantics import ValidatedWindowSpecification
from pietto.semantic.window_semantics import WindowFrameApplicability
from pietto.semantic.window_semantics import WindowFunctionFramePolicy
from pietto.semantic.window_semantics import WindowFunctionFramePolicyKind
from pietto.semantic.window_semantics import authored_window_specification_from_ast
from pietto.semantic.window_semantics import build_peer_group_partition
from pietto.semantic.window_semantics import resolve_authored_window_specification
from pietto.semantic.window_semantics import validate_resolved_window_specification
from typing import cast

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


FRAME_IDENTITY = _window_identity.WindowFunctionIdentity(
    namespace=("slice6",),
    name="group_value_contract",
    role=_window_identity.WindowFunctionRole.WINDOW_FUNCTION,
)


FRAME_POLICY = WindowFunctionFramePolicy(
    identity=FRAME_IDENTITY,
    kind=WindowFunctionFramePolicyKind.FRAME_SENSITIVE,
)


def _forge_source(
    frame: str,
    *,
    call: str = "row_number()",
    order_by: tuple[str, ...] = ("id",),
) -> str:
    ordering = (
        "            order by\n"
        + ",\n".join(f"                {item}" for item in order_by)
        + "\n"
        if order_by
        else ""
    )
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
        f"{ordering}"
        f"            {frame})\n"
    )


def _window(
    frame: str,
    *,
    call: str = "row_number()",
    order_by: tuple[str, ...] = ("id",),
) -> WindowExpr:
    parsed = parse_source(
        _forge_source(frame, call=call, order_by=order_by),
        path="slice6.pietto",
    )
    assert parsed.diagnostics == ()
    assert parsed.ast is not None
    relation = cast(QueryDef, parsed.ast.definitions[-1])
    expression = relation.select_items[0].expression
    assert type(expression) is WindowExpr
    return expression


def _validated_frame(
    frame: str,
    *,
    order_by: tuple[str, ...] = ("id",),
) -> ValidatedWindowSpecification:
    expression = _window(frame, order_by=order_by)
    authored = authored_window_specification_from_ast(expression.spec)
    return _validated_authored(authored)


def _validated_authored(
    authored: AuthoredWindowSpecification,
) -> ValidatedWindowSpecification:
    resolved = resolve_authored_window_specification(
        authored,
        frame_applicability=WindowFrameApplicability.APPLICABLE,
    )
    result = validate_resolved_window_specification(
        resolved,
        function_identity=FRAME_IDENTITY,
        function_policy=FRAME_POLICY,
        argument_expressions=(),
    )
    assert type(result) is ValidatedWindowSpecification
    assert type(result.frame) is ValidatedFrame
    return result


def _peer_partition(
    order_by: tuple[OrderItem, ...],
    outcomes: tuple[tuple[PeerComparisonOutcome, ...], ...],
    *,
    partition_size: int | None = None,
) -> PeerGroupPartition | PeerGroupConstructionFailure:
    size = len(outcomes) + 1 if partition_size is None else partition_size
    comparisons = tuple(
        PeerComparisonEvidence(
            left_row_position=left,
            right_row_position=left + 1,
            order_key_position=key,
            ordering=ordering,
            outcome=outcome,
        )
        for left, row_outcomes in enumerate(outcomes)
        for key, (ordering, outcome) in enumerate(
            zip(order_by, row_outcomes, strict=True)
        )
    )
    return build_peer_group_partition(
        partition_size=size,
        order_by=order_by,
        comparisons=comparisons,
    )


def _three_unequal_groups(order_by: tuple[OrderItem, ...]) -> PeerGroupPartition:
    outcomes = (
        (PeerComparisonOutcome.EQUAL,),
        (PeerComparisonOutcome.EQUAL,),
        (PeerComparisonOutcome.NOT_EQUAL,),
        (PeerComparisonOutcome.NOT_EQUAL,),
        (PeerComparisonOutcome.EQUAL,),
        (PeerComparisonOutcome.EQUAL,),
        (PeerComparisonOutcome.EQUAL,),
    )
    result = _peer_partition(order_by, outcomes)
    assert type(result) is PeerGroupPartition
    return result


def test_peer_authority_exposes_exclude_readiness_without_excluding() -> None:
    validated = _validated_frame("groups current row")
    peers = _three_unequal_groups(validated.resolved.order_by)
    group = peers.group_for_position(5)
    current_position = 5
    assert tuple(group.positions) == (4, 5, 6, 7)
    assert (group.start, current_position, group.stop) == (4, 5, 8)
    assert not hasattr(peers, "excluded")

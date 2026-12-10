"""Window frame EXCLUDE as `pietto check` reports it.

The exclusion, peer-group and frame-interval models have no public output; the
crate test `pietto-semantic/tests/window_semantics.rs::window_test_sources_match_the_oracle`
drives them on every source these tests parsed.
"""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_cli_public import check
from dataclasses import fields
from dataclasses import replace
from pietto import _window_identity
from pietto.ast_nodes import QueryDef
from pietto.ast_nodes import WindowExpr
from pietto.parser_api import parse_source
from pietto.semantic.window_semantics import ExcludedFrameMembershipView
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
from pietto.semantic.window_semantics import exclude_frame_membership
from pietto.semantic.window_semantics import resolve_authored_window_specification
from pietto.semantic.window_semantics import validate_resolved_window_specification
from typing import cast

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


FRAME_IDENTITY = _window_identity.WindowFunctionIdentity(
    namespace=("slice7",),
    name="exclude_value_contract",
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
        path="slice7.pietto",
    )
    assert parsed.diagnostics == ()
    assert parsed.ast is not None
    relation = cast(QueryDef, parsed.ast.definitions[-1])
    expression = relation.select_items[0].expression
    assert type(expression) is WindowExpr
    return expression


def _validated(
    frame: str,
    *,
    order_by: tuple[str, ...] = ("id",),
) -> ValidatedWindowSpecification:
    expression = _window(frame, order_by=order_by)
    authored = authored_window_specification_from_ast(expression.spec)
    resolved = resolve_authored_window_specification(
        authored,
        frame_applicability=WindowFrameApplicability.APPLICABLE,
    )
    result = validate_resolved_window_specification(
        resolved,
        function_identity=FRAME_IDENTITY,
        function_policy=FRAME_POLICY,
    )
    assert type(result) is ValidatedWindowSpecification
    assert type(result.frame) is ValidatedFrame
    return result


def _peer_authority(
    specification: ValidatedWindowSpecification,
    outcomes: tuple[PeerComparisonOutcome, ...],
    *,
    partition_size: int,
) -> PeerGroupPartition | PeerGroupConstructionFailure:
    order_by = specification.resolved.order_by
    if not order_by:
        assert outcomes == ()
        comparisons: tuple[PeerComparisonEvidence, ...] = ()
    else:
        assert len(order_by) == 1
        assert len(outcomes) == partition_size - 1
        comparisons = tuple(
            PeerComparisonEvidence(
                left_row_position=left,
                right_row_position=left + 1,
                order_key_position=0,
                ordering=order_by[0],
                outcome=outcome,
            )
            for left, outcome in enumerate(outcomes)
        )
    return build_peer_group_partition(
        partition_size=partition_size,
        order_by=order_by,
        comparisons=comparisons,
    )


def _three_row_current_group(
    specification: ValidatedWindowSpecification,
) -> PeerGroupPartition:
    result = _peer_authority(
        specification,
        (
            PeerComparisonOutcome.NOT_EQUAL,
            PeerComparisonOutcome.NOT_EQUAL,
            PeerComparisonOutcome.EQUAL,
            PeerComparisonOutcome.EQUAL,
            PeerComparisonOutcome.NOT_EQUAL,
            PeerComparisonOutcome.NOT_EQUAL,
            PeerComparisonOutcome.NOT_EQUAL,
        ),
        partition_size=8,
    )
    assert type(result) is PeerGroupPartition
    assert (result.group_for_position(3).start, result.group_for_position(3).stop) == (
        2,
        5,
    )
    return result


def test_exclusion_view_is_frozen_lazy_span_authority() -> None:
    specification = _validated("rows between 2 preceding and 3 following exclude ties")
    peers = _three_row_current_group(specification)
    base = range(1, 7)
    result = exclude_frame_membership(
        specification,
        partition_size=8,
        base_positions=base,
        current_position=3,
        peer_authority=peers,
    )
    assert type(result) is ExcludedFrameMembershipView
    assert tuple(field.name for field in fields(ExcludedFrameMembershipView)) == (
        "specification",
        "partition_size",
        "base_positions",
        "current_position",
        "peers",
        "spans",
    )
    assert result.base_positions is base
    assert result.peers is peers
    assert result.current_peer_group is peers.group_for_position(3)
    assert all(type(span) is range for span in result.spans)
    assert not hasattr(result, "rows")
    assert not hasattr(result, "members")
    assert not isinstance(result.positions, (list, tuple))
    assert tuple(result.positions) == (1, 3, 5, 6)
    with pytest.raises(ValueError, match="complete, ordered, and exact"):
        replace(result, spans=(range(1, 7),))
    with pytest.raises(TypeError, match="unit-range tuple"):
        replace(
            result,
            spans=(range(1, 2), range(3, 5, 2), range(5, 7)),
        )

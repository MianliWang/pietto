from __future__ import annotations

from dataclasses import fields, replace
from pathlib import Path
from typing import cast

import pytest

import pietto.semantic.window_semantics as window_semantics
from pietto import _window_identity
from pietto.ast_nodes import (
    QueryDef,
    WindowExpr,
    WindowFrameUnit,
)
from pietto.ir.lowering import lower_expr
from pietto.parser_api import parse_source
from pietto.semantic import analyze
from pietto.semantic.model import (
    EffectiveNullability,
    ResolvedType,
    TypeKind,
    ValueType,
)
from pietto.semantic.window_semantics import (
    AuthoredWindowSpecification,
    RowsFramePositionInterval,
    ValidatedFrame,
    ValidatedWindowSpecification,
    WindowFunctionFramePolicy,
    WindowFunctionFramePolicyKind,
    resolve_authored_window_specification,
    rows_frame_position_interval,
    validate_resolved_window_specification,
)


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase60-slice4-rows-semantics-lowering-v1.md"
FRAME_IDENTITY = _window_identity.WindowFunctionIdentity(
    namespace=("slice4",),
    name="frame_value_contract",
    role=_window_identity.WindowFunctionRole.WINDOW_FUNCTION,
)
FRAME_POLICY = WindowFunctionFramePolicy(
    identity=FRAME_IDENTITY,
    kind=WindowFunctionFramePolicyKind.FRAME_SENSITIVE,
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


def _window(frame: str, *, call: str = "row_number()") -> WindowExpr:
    parsed = parse_source(_source(frame, call=call), path="slice4.pietto")
    assert parsed.diagnostics == ()
    assert parsed.ast is not None
    relation = cast(QueryDef, parsed.ast.definitions[-1])
    expression = relation.select_items[0].expression
    assert type(expression) is WindowExpr
    return expression


def test_rows_base_frame_fails_closed_for_non_rows() -> None:
    expression = _window("rows current row")
    frame = expression.spec.frame
    range_authored = AuthoredWindowSpecification(
        span=expression.spec.span,
        partition_by=expression.spec.partition_by,
        order_by=expression.spec.order_by,
        frame=replace(frame, unit=WindowFrameUnit.RANGE),
    )
    resolved = resolve_authored_window_specification(
        range_authored,
        frame_applicability=window_semantics.WindowFrameApplicability.APPLICABLE,
    )
    result = validate_resolved_window_specification(
        resolved,
        function_identity=FRAME_IDENTITY,
        function_policy=FRAME_POLICY,
    )
    assert type(result) is ValidatedWindowSpecification
    assert type(result.frame) is ValidatedFrame
    with pytest.raises(ValueError, match="requires ROWS frame semantics"):
        rows_frame_position_interval(
            result.frame,
            partition_size=5,
            current_position=2,
        )


def test_rows_interval_is_frozen_lazy_range_state_without_member_list() -> None:
    interval = RowsFramePositionInterval(partition_size=5, start=4, stop=2)
    assert tuple(field.name for field in fields(RowsFramePositionInterval)) == (
        "partition_size",
        "start",
        "stop",
    )
    assert interval.positions == range(4, 2)
    assert interval.empty
    assert not hasattr(interval, "members")
    assert not hasattr(interval, "rows")
    with pytest.raises(ValueError):
        replace(interval, start=6)


def test_ir_lowering_cannot_silently_drop_a_forged_explicit_frame() -> None:
    expression = _window("rows current row")
    parsed = parse_source(_source("rows current row"))
    assert parsed.ast is not None
    semantic = analyze(parsed.ast)
    forged = replace(
        semantic.model,
        expression_value_types={
            expression: ValueType(
                resolved_type=ResolvedType(name="Int", kind=TypeKind.BUILTIN),
                nullability=EffectiveNullability.NON_NULL,
            )
        },
    )
    lowered = lower_expr(expression, forged)
    assert lowered.expression is None
    assert len(lowered.diagnostics) == 1
    assert lowered.diagnostics[0].code == "PIE-I1000"
    assert "validated window semantic facts" in lowered.diagnostics[0].message


def test_slice4_spec_locks_canonical_lowering_and_activation_sequence() -> None:
    document = " ".join(SPEC.read_text(encoding="utf-8").split())
    for evidence in (
        "ROWS <bound>",
        "ROWS BETWEEN <start> AND <end>",
        "UNBOUNDED PRECEDING",
        "<expression SQL> PRECEDING",
        "CURRENT ROW",
        "<expression SQL> FOLLOWING",
        "UNBOUNDED FOLLOWING",
        "13-slice route unchanged",
        "Slices 4-7 establish frame semantics and canonical lowering contracts",
        "Slice 9 introduces the first legal frame-sensitive value-function callers",
        "Slice 10 owns backend capability gating",
        "Slice 11 owns broad real authored advanced-window E2E",
        "No successful explicit-frame SQL occurrence is required before Slice 9",
        "A2/M20/D0",
        "Slice 5 is neither implemented nor authorized",
        "Add Phase 60 ROWS semantics infrastructure",
    ):
        assert evidence in document

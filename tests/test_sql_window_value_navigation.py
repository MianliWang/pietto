from __future__ import annotations

from dataclasses import replace
from typing import cast

import pytest

from pietto.errors import Severity
from pietto.ast_nodes import (
    QueryDef,
    WindowExpr,
)
from pietto.ir import build_ir
from pietto.ir.model import (
    LiteralIR,
    NullabilityIR,
    RelationIR,
    ScriptIR,
    WindowCallIR,
    WindowFrameBoundKindIR,
    WindowFrameUnitIR,
    WindowNthDirectionIR,
    WindowNullTreatmentIR,
)
from pietto.parser_api import parse_source
from pietto.semantic import analyze
from pietto.semantic.window_semantics import (
    WindowNthDirection,
    WindowNullTreatment,
)


PREFIX = "shape Row:\n    id: Int\n    value: Int | None\n    category: Text | None\n"


def _source(
    call: str,
    *,
    frame: str | None = None,
    connector: str = "postgres.table",
    declarations: str = "",
) -> str:
    frame_source = "" if frame is None else f" {frame}"
    return (
        PREFIX + f'source rows: Row = {connector}("rows")\n'
        "query result:\n"
        "    from rows\n"
        "    select:\n"
        f"        result = {call} window(order by id{frame_source})\n"
        f"{declarations}"
    )


def _analysis(call: str, *, frame: str | None = None):
    parsed = parse_source(_source(call, frame=frame), path="slice9.pietto")
    assert parsed.diagnostics == () and parsed.ast is not None
    relation = cast(QueryDef, parsed.ast.definitions[-1])
    expression = cast(WindowExpr, relation.select_items[0].expression)
    result = analyze(parsed.ast)
    return result, relation, expression


def _compile(
    call: str,
    *,
    frame: str | None = None,
    connector: str = "postgres.table",
    expected_warning: bool = False,
) -> tuple[ScriptIR, WindowCallIR]:
    parsed = parse_source(
        _source(call, frame=frame, connector=connector),
        path="slice9.pietto",
    )
    assert parsed.diagnostics == () and parsed.ast is not None
    semantic = analyze(parsed.ast)
    assert [(item.code, item.severity) for item in semantic.diagnostics] == (
        [("PIE-S2385", Severity.WARNING)] if expected_warning else []
    )
    lowered = build_ir(parsed.ast, semantic.model)
    assert lowered.diagnostics == () and lowered.ir is not None
    relation = cast(RelationIR, lowered.ir.definitions[-1])
    expression = relation.projections[0].expression
    assert type(expression) is WindowCallIR
    return lowered.ir, expression


def test_reverse_modifier_order_is_parser_negative_and_keywords_are_contextual() -> (
    None
):
    invalid = parse_source(
        _source("nth_value(value, 2) respect nulls from first"),
        path="slice9.pietto",
    )
    assert invalid.ast is None
    assert invalid.diagnostics
    contextual = parse_source(
        "shape Keywords:\n"
        "    first: Int\n"
        "    last: Int\n"
        "    respect: Int\n"
        "    ignore: Int\n"
        "    nulls: Int\n",
        path="slice9.pietto",
    )
    assert contextual.diagnostics == () and contextual.ast is not None


def test_omitted_and_explicit_defaults_are_effectively_equal_but_authored_distinct() -> (
    None
):
    omitted, _, omitted_expression = _analysis("nth_value(value, 2)")
    explicit, _, explicit_expression = _analysis(
        "nth_value(value, 2) from first respect nulls"
    )
    assert omitted.diagnostics == explicit.diagnostics == ()
    omitted_fact = omitted.model.window_expression_analyses[
        omitted_expression
    ].frame_value_fact
    explicit_fact = explicit.model.window_expression_analyses[
        explicit_expression
    ].frame_value_fact
    assert omitted_fact is not None and explicit_fact is not None
    assert (
        omitted_fact.modifiers.null_treatment
        is (explicit_fact.modifiers.null_treatment)
        is WindowNullTreatment.RESPECT_NULLS
    )
    assert (
        omitted_fact.modifiers.nth_direction
        is (explicit_fact.modifiers.nth_direction)
        is WindowNthDirection.FROM_FIRST
    )
    assert not omitted_fact.modifiers.null_treatment_is_explicit
    assert not omitted_fact.modifiers.nth_direction_is_explicit
    assert explicit_fact.modifiers.null_treatment_is_explicit
    assert explicit_fact.modifiers.nth_direction_is_explicit
    with pytest.raises(ValueError, match="exact window use|exact authorship"):
        replace(explicit_fact, modifiers=omitted_fact.modifiers)
    omitted_analysis = omitted.model.window_expression_analyses[omitted_expression]
    explicit_analysis = explicit.model.window_expression_analyses[explicit_expression]
    with pytest.raises(ValueError, match="exact window use|exact authorship"):
        replace(
            explicit_analysis,
            validated_specification=omitted_analysis.validated_specification,
        )
    with pytest.raises(ValueError, match="exact source use|exact key"):
        replace(
            explicit.model,
            window_expression_analyses={explicit_expression: omitted_analysis},
        )
    forged_value_types = dict(explicit.model.expression_value_types)
    forged_value_types[explicit_expression] = replace(
        forged_value_types[explicit_expression]
    )
    with pytest.raises(ValueError, match="exact result type"):
        replace(explicit.model, expression_value_types=forged_value_types)


def test_window_ir_rejects_inconsistent_modifier_and_frame_combinations() -> None:
    _script, frame_value = _compile("first_value(value)")
    with pytest.raises(ValueError, match="frame IR must match"):
        replace(frame_value, spec=replace(frame_value.spec, frame=None))
    with pytest.raises(ValueError, match="NULL treatment"):
        replace(frame_value, null_treatment=None)
    with pytest.raises(ValueError, match="IGNORE NULLS"):
        replace(
            frame_value,
            null_treatment=WindowNullTreatmentIR.IGNORE_NULLS,
            null_treatment_is_explicit=False,
        )
    with pytest.raises(ValueError, match="nullable result"):
        replace(
            frame_value,
            value_type=replace(
                frame_value.value_type,
                nullability=NullabilityIR.NON_NULL,
            ),
        )
    value_argument = frame_value.arguments[0]
    with pytest.raises(ValueError, match="share exact T"):
        replace(
            frame_value,
            arguments=(
                replace(
                    value_argument,
                    value_type=replace(
                        value_argument.value_type,
                        canonical_name="Text",
                    ),
                ),
            ),
        )
    _nth_script, nth_value = _compile("nth_value(value, 2)")
    position = nth_value.arguments[1]
    assert type(position) is LiteralIR
    with pytest.raises(ValueError, match="positive integer literal"):
        replace(
            nth_value,
            arguments=(nth_value.arguments[0], replace(position, value=0)),
        )
    with pytest.raises(ValueError, match="exact non-null Int typing"):
        replace(
            nth_value,
            arguments=(
                nth_value.arguments[0],
                replace(
                    position,
                    value_type=replace(position.value_type, canonical_name="Text"),
                ),
            ),
        )
    with pytest.raises(ValueError, match="FROM LAST"):
        replace(
            nth_value,
            nth_direction=WindowNthDirectionIR.FROM_LAST,
            nth_direction_is_explicit=False,
        )

    default_frame = frame_value.spec.frame
    assert default_frame is not None
    with pytest.raises(ValueError, match="default frame IR"):
        replace(default_frame, unit=WindowFrameUnitIR.ROWS)

    _shorthand_script, shorthand = _compile(
        "first_value(value)",
        frame="rows unbounded preceding",
    )
    shorthand_frame = shorthand.spec.frame
    assert shorthand_frame is not None
    with pytest.raises(ValueError, match="shorthand frame IR"):
        replace(
            shorthand_frame,
            end=replace(
                shorthand_frame.end,
                kind=WindowFrameBoundKindIR.UNBOUNDED_FOLLOWING,
            ),
        )

    _exclude_script, excluded = _compile(
        "first_value(value)",
        frame="rows current row exclude ties",
    )
    excluded_frame = excluded.spec.frame
    assert excluded_frame is not None
    with pytest.raises(ValueError, match="omitted frame exclusion"):
        replace(excluded_frame, exclusion_is_explicit=False)

"""The authored and resolved window frame model's specification.

Frame resolution has no public output; the crate test
`pietto-semantic/tests/window_semantics.rs::window_test_sources_match_the_oracle`
drives it on every window source the window tests parse.
"""

from __future__ import annotations

from pathlib import Path
from dataclasses import FrozenInstanceError
from dataclasses import replace
from pietto.ast_nodes import LiteralExpr
from pietto.ast_nodes import NameExpr
from pietto.ast_nodes import OrderItem
from pietto.ast_nodes import Span
from pietto.semantic.window_semantics import AuthoredWindowFrame
from pietto.semantic.window_semantics import AuthoredWindowFrameExclusion
from pietto.semantic.window_semantics import AuthoredWindowFrameKind
from pietto.semantic.window_semantics import AuthoredWindowSpecification
from pietto.semantic.window_semantics import ResolvedWindowFrame
from pietto.semantic.window_semantics import ResolvedWindowSpecification
from pietto.semantic.window_semantics import WindowComponentOrigin
from pietto.semantic.window_semantics import WindowFrameApplicability
from pietto.semantic.window_semantics import WindowFrameBound
from pietto.semantic.window_semantics import WindowFrameBoundKind
from pietto.semantic.window_semantics import WindowFrameExclusion
from pietto.semantic.window_semantics import WindowFrameUnit
from pietto.semantic.window_semantics import resolve_authored_window_specification
from typing import Any
from typing import cast
import pytest

REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase60-slice2-authored-resolved-window-frame-model-v1.md"


def test_spec_freezes_slice2_scope_non_goals_lifecycle_and_subject() -> None:
    document = " ".join(SPEC.read_text(encoding="utf-8").split())
    for evidence in (
        "AuthoredWindowSpecification",
        "ResolvedWindowSpecification",
        "RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW",
        "The exact expression object is retained",
        "WindowFrameApplicability.NOT_APPLICABLE",
        "`INHERITED` requires local omission",
        "no semantic-equivalence key/API",
        "Phase 59 package/module/declaration/field/ current-window identities",
        "A2/M5/D0",
        "Slice 3 is neither implemented nor authorized",
        "Add Phase 60 authored window frame model",
    ):
        assert evidence in document


SPAN = Span(path="slice2.pietto", line=1, column=1, end_line=1, end_column=2)


def _literal(value: int = 1, *, column: int = 1) -> LiteralExpr:
    return LiteralExpr(
        span=replace(SPAN, column=column, end_column=column + 1),
        value=value,
    )


def _name(name: str, *, column: int = 1) -> NameExpr:
    return NameExpr(
        span=replace(SPAN, column=column, end_column=column + len(name)),
        name=name,
    )


def _order(name: str = "observed_at") -> OrderItem:
    expression = _name(name)
    return OrderItem(span=expression.span, expression=expression, direction=None)


def _bound(
    kind: WindowFrameBoundKind,
    offset: LiteralExpr | None = None,
) -> WindowFrameBound:
    return WindowFrameBound(kind=kind, offset=offset)


def _omitted_spec(
    *,
    partition_by: tuple[NameExpr, ...] = (),
    order_by: tuple[OrderItem, ...] = (),
) -> AuthoredWindowSpecification:
    return AuthoredWindowSpecification(
        span=SPAN,
        partition_by=partition_by,
        order_by=order_by,
        frame=AuthoredWindowFrame(kind=AuthoredWindowFrameKind.OMITTED),
    )


def _explicit_default_frame(
    exclusion: AuthoredWindowFrameExclusion,
) -> AuthoredWindowFrame:
    return AuthoredWindowFrame(
        kind=AuthoredWindowFrameKind.BETWEEN,
        unit=WindowFrameUnit.RANGE,
        start=_bound(WindowFrameBoundKind.UNBOUNDED_PRECEDING),
        end=_bound(WindowFrameBoundKind.CURRENT_ROW),
        exclusion=exclusion,
    )


@pytest.mark.parametrize(
    "kind",
    (
        WindowFrameBoundKind.UNBOUNDED_PRECEDING,
        WindowFrameBoundKind.CURRENT_ROW,
        WindowFrameBoundKind.UNBOUNDED_FOLLOWING,
    ),
)
def test_non_offset_bounds_are_typed_hashable_and_forbid_offsets(
    kind: WindowFrameBoundKind,
) -> None:
    bound = _bound(kind)
    assert bound.kind is kind
    assert bound.offset is None
    assert isinstance(hash(bound), int)
    with pytest.raises(ValueError):
        WindowFrameBound(kind=kind, offset=_literal())


@pytest.mark.parametrize(
    "kind",
    (
        WindowFrameBoundKind.OFFSET_PRECEDING,
        WindowFrameBoundKind.OFFSET_FOLLOWING,
    ),
)
def test_offset_bounds_retain_the_exact_existing_expression_object(
    kind: WindowFrameBoundKind,
) -> None:
    expression = _literal(7)
    bound = _bound(kind, expression)
    assert bound.offset is expression
    assert isinstance(hash(bound), int)
    with pytest.raises(TypeError):
        WindowFrameBound(kind=kind)
    with pytest.raises(TypeError):
        WindowFrameBound(kind=kind, offset=cast(Any, object()))


def test_frame_bound_rejects_non_enum_kind() -> None:
    with pytest.raises(TypeError):
        WindowFrameBound(kind=cast(Any, "current_row"))


@pytest.mark.parametrize("unit", tuple(WindowFrameUnit))
@pytest.mark.parametrize("exclusion", tuple(AuthoredWindowFrameExclusion))
def test_shorthand_and_between_forms_exhaustively_represent_authorship(
    unit: WindowFrameUnit,
    exclusion: AuthoredWindowFrameExclusion,
) -> None:
    start = _bound(WindowFrameBoundKind.OFFSET_PRECEDING, _literal(2))
    end = _bound(WindowFrameBoundKind.OFFSET_FOLLOWING, _literal(3))
    shorthand = AuthoredWindowFrame(
        kind=AuthoredWindowFrameKind.SHORTHAND,
        unit=unit,
        start=start,
        exclusion=exclusion,
    )
    between = AuthoredWindowFrame(
        kind=AuthoredWindowFrameKind.BETWEEN,
        unit=unit,
        start=start,
        end=end,
        exclusion=exclusion,
    )
    assert shorthand.end is None
    assert between.end is end
    assert shorthand != between
    assert all(isinstance(hash(frame), int) for frame in (shorthand, between))


@pytest.mark.parametrize(
    "changes",
    (
        {"unit": WindowFrameUnit.ROWS},
        {"start": WindowFrameBound(kind=WindowFrameBoundKind.CURRENT_ROW)},
        {"end": WindowFrameBound(kind=WindowFrameBoundKind.CURRENT_ROW)},
        {"exclusion": AuthoredWindowFrameExclusion.NO_OTHERS},
    ),
)
def test_omitted_frame_forbids_every_explicit_component(
    changes: dict[str, object],
) -> None:
    with pytest.raises(ValueError):
        AuthoredWindowFrame(kind=AuthoredWindowFrameKind.OMITTED, **changes)  # pyright: ignore[reportArgumentType]


@pytest.mark.parametrize(
    "frame",
    (
        AuthoredWindowFrame(
            kind=AuthoredWindowFrameKind.SHORTHAND,
            unit=WindowFrameUnit.ROWS,
            start=_bound(WindowFrameBoundKind.CURRENT_ROW),
        ),
        AuthoredWindowFrame(
            kind=AuthoredWindowFrameKind.BETWEEN,
            unit=WindowFrameUnit.ROWS,
            start=_bound(WindowFrameBoundKind.CURRENT_ROW),
            end=_bound(WindowFrameBoundKind.CURRENT_ROW),
        ),
    ),
)
def test_explicit_frame_shape_invariants_reject_missing_or_extra_end(
    frame: AuthoredWindowFrame,
) -> None:
    if frame.kind is AuthoredWindowFrameKind.SHORTHAND:
        with pytest.raises(ValueError):
            replace(frame, end=_bound(WindowFrameBoundKind.CURRENT_ROW))
    else:
        with pytest.raises(ValueError):
            replace(frame, end=None)
    with pytest.raises(ValueError):
        replace(frame, unit=None)
    with pytest.raises(ValueError):
        replace(frame, start=None)


def test_authored_specification_requires_exact_tuples_span_and_frame() -> None:
    frame = AuthoredWindowFrame(kind=AuthoredWindowFrameKind.OMITTED)
    specification = AuthoredWindowSpecification(
        span=SPAN,
        partition_by=(_name("account_id"),),
        order_by=(_order(),),
        frame=frame,
    )
    assert specification.frame is frame
    with pytest.raises(TypeError):
        replace(specification, span=cast(Any, object()))
    with pytest.raises(TypeError):
        replace(specification, partition_by=cast(Any, []))
    with pytest.raises(TypeError):
        replace(specification, order_by=cast(Any, []))
    with pytest.raises(TypeError):
        replace(specification, frame=cast(Any, object()))


def test_resolved_frame_applicability_origin_and_payload_invariants_fail_closed() -> (
    None
):
    omitted = AuthoredWindowFrame(kind=AuthoredWindowFrameKind.OMITTED)
    default = resolve_authored_window_specification(
        _omitted_spec(),
        frame_applicability=WindowFrameApplicability.APPLICABLE,
    ).frame
    with pytest.raises(ValueError):
        replace(default, origin=WindowComponentOrigin.NOT_APPLICABLE)
    with pytest.raises(ValueError):
        replace(default, unit=None)
    with pytest.raises(ValueError):
        replace(default, unit=WindowFrameUnit.ROWS)
    with pytest.raises(ValueError):
        replace(
            default,
            authored=_explicit_default_frame(AuthoredWindowFrameExclusion.OMITTED),
        )
    explicit = resolve_authored_window_specification(
        replace(
            _omitted_spec(),
            frame=_explicit_default_frame(AuthoredWindowFrameExclusion.OMITTED),
        ),
        frame_applicability=WindowFrameApplicability.APPLICABLE,
    ).frame
    with pytest.raises(ValueError):
        replace(
            explicit,
            start=_bound(WindowFrameBoundKind.UNBOUNDED_PRECEDING),
        )
    with pytest.raises(ValueError):
        replace(explicit, exclusion=WindowFrameExclusion.TIES)
    not_applicable = ResolvedWindowFrame(
        applicability=WindowFrameApplicability.NOT_APPLICABLE,
        origin=WindowComponentOrigin.NOT_APPLICABLE,
        authored=omitted,
    )
    with pytest.raises(ValueError):
        replace(not_applicable, unit=WindowFrameUnit.ROWS)
    with pytest.raises(ValueError):
        replace(not_applicable, origin=WindowComponentOrigin.EFFECTIVE_DEFAULT)


def test_component_origin_seam_accepts_exact_inherited_evidence_only() -> None:
    base_authored = replace(
        _omitted_spec(),
        frame=_explicit_default_frame(AuthoredWindowFrameExclusion.OMITTED),
    )
    base = resolve_authored_window_specification(
        base_authored,
        frame_applicability=WindowFrameApplicability.APPLICABLE,
    )
    authored = _omitted_spec()
    partition = (_name("account_id"),)
    ordering = (_order(),)
    inherited = ResolvedWindowSpecification(
        authored=authored,
        partition_by=partition,
        order_by=ordering,
        partition_origin=WindowComponentOrigin.INHERITED,
        ordering_origin=WindowComponentOrigin.INHERITED,
        frame=replace(base.frame, origin=WindowComponentOrigin.INHERITED),
    )
    assert inherited.partition_origin is WindowComponentOrigin.INHERITED
    assert inherited.ordering_origin is WindowComponentOrigin.INHERITED
    assert inherited.frame.origin is WindowComponentOrigin.INHERITED
    with pytest.raises(ValueError):
        replace(inherited, partition_by=())
    with pytest.raises(ValueError):
        replace(inherited, ordering_origin=WindowComponentOrigin.NOT_APPLICABLE)
    with pytest.raises(TypeError):
        replace(inherited, partition_origin=cast(Any, "inherited"))

    local_authored = _omitted_spec(
        partition_by=partition,
        order_by=ordering,
    )
    local = resolve_authored_window_specification(
        local_authored,
        frame_applicability=WindowFrameApplicability.APPLICABLE,
    )
    with pytest.raises(ValueError):
        replace(local, partition_by=(_name("other"),))
    with pytest.raises(ValueError):
        replace(local, partition_origin=WindowComponentOrigin.INHERITED)


def test_slice2_does_not_implement_bound_legality() -> None:
    authored = replace(
        _omitted_spec(),
        frame=AuthoredWindowFrame(
            kind=AuthoredWindowFrameKind.BETWEEN,
            unit=WindowFrameUnit.GROUPS,
            start=_bound(WindowFrameBoundKind.UNBOUNDED_FOLLOWING),
            end=_bound(WindowFrameBoundKind.UNBOUNDED_PRECEDING),
        ),
    )
    resolved = resolve_authored_window_specification(
        authored,
        frame_applicability=WindowFrameApplicability.APPLICABLE,
    )
    assert resolved.frame.start is authored.frame.start
    assert resolved.frame.end is authored.frame.end


def test_resolution_is_pure_deterministic_hashable_and_environment_independent(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    offset = _literal(5)
    authored = AuthoredWindowSpecification(
        span=SPAN,
        partition_by=(_name("account_id"),),
        order_by=(_order(),),
        frame=AuthoredWindowFrame(
            kind=AuthoredWindowFrameKind.SHORTHAND,
            unit=WindowFrameUnit.ROWS,
            start=_bound(WindowFrameBoundKind.OFFSET_PRECEDING, offset),
            exclusion=AuthoredWindowFrameExclusion.TIES,
        ),
    )
    first = resolve_authored_window_specification(
        authored,
        frame_applicability=WindowFrameApplicability.APPLICABLE,
    )
    monkeypatch.chdir(tmp_path)
    monkeypatch.setenv("PIETTO_WINDOW_FRAME_DEFAULT", "backend-owned")
    second = resolve_authored_window_specification(
        authored,
        frame_applicability=WindowFrameApplicability.APPLICABLE,
    )
    assert first == second
    assert hash(first) == hash(second)
    assert first.frame.start is authored.frame.start
    assert first.frame.start is not None
    assert first.frame.start.offset is offset
    with pytest.raises(FrozenInstanceError):
        first.frame.origin = WindowComponentOrigin.INHERITED  # pyright: ignore[reportAttributeAccessIssue]

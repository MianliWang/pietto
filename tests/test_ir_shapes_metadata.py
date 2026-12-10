from __future__ import annotations

from collections.abc import Mapping
from copy import deepcopy
from dataclasses import fields


from pietto.ast_nodes import Script
from pietto.errors import Severity
from pietto.ir import (
    IrResult,
    build_ir,
)
from pietto.parser_api import parse_source
from pietto.semantic import SemanticModel, analyze

SHAPE_SOURCE = (
    "shape User:\n"
    "    has_email = check(email is not None)\n"
    "    email: Text | None\n"
    "    user_email = unique(email)\n"
    "    deleted_at: Timestamp | None\n"
    "    active_email_idx = index(email) when deleted_at is None\n"
    "    email_norm: Text | None derive lower(trim(email)) @sensitive\n"
    "    all_email_idx = index(email)\n"
)


def test_shape_metadata_lowering_does_not_mutate_inputs() -> None:
    _, script, model = _build(SHAPE_SOURCE)
    original_script = deepcopy(script)
    original_model = _semantic_snapshot(model)

    build_ir(script, model)

    assert script == original_script
    assert _semantic_snapshot(model) == original_model


def _build(source: str) -> tuple[IrResult, Script, SemanticModel]:
    parse_result = parse_source(source, path="shape-metadata.pietto")
    assert parse_result.diagnostics == ()
    assert parse_result.ast is not None

    semantic_result = analyze(parse_result.ast)
    assert all(
        diagnostic.severity is not Severity.ERROR
        for diagnostic in semantic_result.diagnostics
    )
    result = build_ir(parse_result.ast, semantic_result.model)
    assert result.diagnostics == ()
    assert result.ir is not None
    return result, parse_result.ast, semantic_result.model


def _semantic_snapshot(model: SemanticModel) -> tuple[tuple[str, object], ...]:
    snapshot: list[tuple[str, object]] = []
    for field in fields(model):
        value = getattr(model, field.name)
        if isinstance(value, Mapping):
            value = tuple(value.items())
        snapshot.append((field.name, value))
    return tuple(snapshot)

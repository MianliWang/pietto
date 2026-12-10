from __future__ import annotations

import re
from collections.abc import Mapping
from dataclasses import FrozenInstanceError, fields, is_dataclass, replace
from pathlib import Path

import pytest
from antlr4 import ParserRuleContext
from antlr4.Token import Token

from pietto.ast_nodes import QueryDef, Script
from pietto.errors import Severity
from pietto.ir import (
    FieldRefIR,
    FilterIR,
    IrResult,
    IsNullIR,
    RelationIR,
    build_ir,
)
from pietto.parser_api import parse_source
from pietto.semantic import CheckMode, SemanticModel, analyze

PIPELINE_SOURCE = (
    "type Email = Text\n"
    "constraint valid_flag(x: Bool) -> Bool:\n"
    "    return x\n"
    "shape User:\n"
    "    id: UUID\n"
    "    email: Text | None\n"
    "    deleted_at: Timestamp | None\n"
    "derive copy_email(x: Text) -> Text:\n"
    "    return x\n"
    'source users: User = postgres.table("public.users")\n'
    "table active_users:\n"
    "    from users\n"
    "    where deleted_at is None\n"
    "    select:\n"
    "        email\n"
    "        email_norm = lower(trim(email))\n"
    "        id\n"
    "query active_user_emails:\n"
    "    from active_users\n"
    "    select:\n"
    "        id\n"
    "        email_norm\n"
    "        email\n"
)

EXAMPLE_PATHS = tuple(sorted(Path("examples").rglob("*.pietto")))
RELATION_EXAMPLE_PATHS = tuple(
    path
    for path in EXAMPLE_PATHS
    if re.search(r"^(?:table|query)\s", path.read_text(encoding="utf-8"), re.MULTILINE)
)
assert RELATION_EXAMPLE_PATHS, "Expected committed relation examples."


def test_relation_filter_and_public_graph_are_frontend_independent_and_frozen() -> None:
    result, _, _ = _compile(PIPELINE_SOURCE)
    table = _relation(result, "active_users")

    assert isinstance(table.filter, FilterIR)
    assert isinstance(table.filter.expression, IsNullIR)
    assert isinstance(table.filter.expression.value, FieldRefIR)
    _assert_frontend_independent(table)
    _assert_deeply_frozen(table)


def test_missing_query_schema_reports_deterministic_pie_i1000() -> None:
    _, script, model = _compile(PIPELINE_SOURCE)
    query = next(
        definition
        for definition in script.definitions
        if isinstance(definition, QueryDef)
    )
    schemas = dict(model.relation_row_schemas)
    schemas.pop(query)
    incomplete_model = replace(model, relation_row_schemas=schemas)

    first = build_ir(script, incomplete_model)
    second = build_ir(script, incomplete_model)

    assert first == second
    assert first.ir is None
    assert [
        (
            diagnostic.code,
            diagnostic.severity,
            diagnostic.location.path,
            diagnostic.location.line,
            diagnostic.message,
        )
        for diagnostic in first.diagnostics
    ] == [
        (
            "PIE-I1000",
            Severity.ERROR,
            "relations-integration.pietto",
            query.span.line,
            "Missing semantic fact required for IR lowering: relation row schema",
        )
    ]


def _compile(
    source: str,
    *,
    mode: CheckMode | None = None,
) -> tuple[IrResult, Script, SemanticModel]:
    parse_result = parse_source(source, path="relations-integration.pietto")
    assert parse_result.diagnostics == ()
    assert parse_result.ast is not None

    semantic_result = analyze(parse_result.ast, mode_override=mode)
    semantic_errors = tuple(
        diagnostic
        for diagnostic in semantic_result.diagnostics
        if diagnostic.severity is Severity.ERROR
    )
    assert semantic_errors == ()

    result = build_ir(parse_result.ast, semantic_result.model)
    assert all(
        diagnostic.severity is not Severity.ERROR for diagnostic in result.diagnostics
    )
    assert result.ir is not None
    return result, parse_result.ast, semantic_result.model


def _relation(result: IrResult, name: str) -> RelationIR:
    assert result.ir is not None
    return next(
        definition
        for definition in result.ir.definitions
        if isinstance(definition, RelationIR) and definition.name == name
    )


def _assert_frontend_independent(value: object) -> None:
    assert not isinstance(value, ParserRuleContext)
    assert not isinstance(value, Token)
    assert not type(value).__module__.startswith("pietto.generated")
    assert not type(value).__module__.startswith("pietto.ast_nodes")
    for child in _children(value):
        _assert_frontend_independent(child)


def _assert_deeply_frozen(value: object) -> None:
    if is_dataclass(value):
        dataclass_fields = fields(value)
        if dataclass_fields:
            field = dataclass_fields[0]
            with pytest.raises(FrozenInstanceError):
                setattr(value, field.name, getattr(value, field.name))
    for child in _children(value):
        _assert_deeply_frozen(child)


def _children(value: object) -> tuple[object, ...]:
    if is_dataclass(value):
        return tuple(getattr(value, field.name) for field in fields(value))
    if isinstance(value, Mapping):
        return tuple((*value.keys(), *value.values()))
    if isinstance(value, (list, tuple)):
        return tuple(value)
    return ()

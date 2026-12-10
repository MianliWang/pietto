from __future__ import annotations

from collections.abc import Mapping
from dataclasses import FrozenInstanceError, fields, is_dataclass, replace
from typing import Callable

import pytest
from antlr4 import ParserRuleContext
from antlr4.Token import Token

from pietto.ast_nodes import Script
from pietto.errors import Severity
from pietto.ir import (
    IrResult,
    RelationIR,
    build_ir,
)
from pietto.parser_api import parse_source
from pietto.semantic import CheckMode, SemanticModel, analyze

SOURCE = (
    "shape User:\n"
    "    id: UUID\n"
    "    email: Text | None\n"
    "    deleted_at: Timestamp | None\n"
    'source users: User = postgres.table("public.users")\n'
)


# Over a row of unknown type an ORDER BY key named alone is the SELECT output
# of that name, if any, else an input field that keeps its identity; SQL reads
# either by name.


@pytest.mark.parametrize(
    ("field_name", "expected_fact"),
    [
        ("from_resolutions", "resolved relation input"),
        ("relation_row_schemas", "relation row schema"),
        ("expression_value_types", "expression value type"),
    ],
)
def test_missing_relation_semantic_fact_returns_pie_i1000(
    field_name: str,
    expected_fact: str,
) -> None:
    _, script, model = _build(
        SOURCE + "table projected:\n    from users\n    select:\n        email\n"
    )
    incomplete_model = replace(model, **{field_name: {}})

    result = build_ir(script, incomplete_model)

    assert result.ir is None
    assert [
        (diagnostic.code, diagnostic.severity, diagnostic.message)
        for diagnostic in result.diagnostics
    ] == [
        (
            "PIE-I1000",
            Severity.ERROR,
            f"Missing semantic fact required for IR lowering: {expected_fact}",
        )
    ]


def test_relation_ir_is_frozen_and_frontend_independent() -> None:
    result, _, _ = _build(
        SOURCE + "table active:\n"
        "    from users\n"
        "    where deleted_at is None\n"
        "    select:\n"
        "        email\n"
    )
    relation = _relation_ir(result, "active")
    _assert_no_parser_or_antlr_objects(relation)

    values = [
        relation,
        relation.source,
        relation.filter,
        relation.projections[0],
        relation.row_schema,
    ]
    for value in values:
        assert value is not None
        field = fields(value)[0]
        with pytest.raises(FrozenInstanceError):
            setattr(value, field.name, getattr(value, field.name))


def _build(
    source: str,
    *,
    path: str | None = None,
    mode: CheckMode | None = None,
) -> tuple[IrResult, Script, SemanticModel]:
    parse_result = parse_source(source, path=path)
    assert parse_result.diagnostics == ()
    assert parse_result.ast is not None

    semantic_result = analyze(parse_result.ast, mode_override=mode)
    assert all(
        diagnostic.severity is not Severity.ERROR
        for diagnostic in semantic_result.diagnostics
    )
    result = build_ir(parse_result.ast, semantic_result.model)
    assert result.diagnostics == ()
    assert result.ir is not None
    return result, parse_result.ast, semantic_result.model


def _relation_ir(result: IrResult, name: str) -> RelationIR:
    assert result.ir is not None
    return next(
        definition
        for definition in result.ir.definitions
        if isinstance(definition, RelationIR) and definition.name == name
    )


def _assert_no_parser_or_antlr_objects(value: object) -> None:
    assert not isinstance(value, ParserRuleContext)
    assert not isinstance(value, Token)
    assert not type(value).__module__.startswith("pietto.generated")
    assert not type(value).__module__.startswith("pietto.ast_nodes")
    _walk_public_values(value, _assert_no_parser_or_antlr_objects)


def _walk_public_values(
    value: object,
    assertion: Callable[[object], None],
) -> None:
    if is_dataclass(value):
        for field in fields(value):
            assertion(getattr(value, field.name))
    elif isinstance(value, Mapping):
        for key, item in value.items():
            assertion(key)
            assertion(item)
    elif isinstance(value, (list, tuple)):
        for item in value:
            assertion(item)


def test_unknown_definition_has_missing_semantic_fact_failure() -> None:
    from typing import Any, cast

    from pietto import ast_nodes as ast
    from pietto.ir.builder import _lower_definition, _MissingSemanticFact

    class UnknownDefinition(ast.Node):
        pass

    unknown = UnknownDefinition(
        span=ast.Span(path=None, line=1, column=1, end_line=1, end_column=2)
    )
    with pytest.raises(_MissingSemanticFact) as raised:
        _lower_definition(unknown, cast(Any, None))
    assert raised.value.node is unknown

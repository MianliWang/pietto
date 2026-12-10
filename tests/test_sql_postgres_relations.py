from __future__ import annotations

from dataclasses import replace

import pytest

import pietto.ir as ir_api
import pietto.parser_api as parser_api
import pietto.semantic as semantic_api
from pietto.errors import Severity
from pietto.ir import (
    CallIR,
    ComparisonIR,
    LiteralIR,
    RelationIR,
    ScriptIR,
    SourceIR,
    SymbolId,
    SymbolNamespace,
    build_ir,
)
from pietto.sql import emit_postgres_sql

SOURCE = (
    "shape User:\n"
    "    email: Text | None\n"
    "    deleted_at: Timestamp | None\n"
    'source users: User = postgres.table("public.users")\n'
)


def test_unsupported_source_connector_reports_pie_b1000_without_crashing() -> None:
    script_ir = _compile(
        SOURCE + "table user_emails:\n    from users\n    select:\n        email\n"
    )
    source = _definition(script_ir, SourceIR, "users")
    bad_source = replace(
        source,
        connector=replace(source.connector, name="unsupported.table"),
    )
    definitions = tuple(
        bad_source if definition is source else definition
        for definition in script_ir.definitions
    )

    result = emit_postgres_sql(ScriptIR(definitions=definitions))

    assert result.artifacts == ()
    relation_diagnostic = next(
        diagnostic
        for diagnostic in result.diagnostics
        if "user_emails" in diagnostic.message
    )
    assert relation_diagnostic.code == "PIE-B1000"
    assert "postgres.table(Text)" in relation_diagnostic.message


def test_nul_in_source_table_name_reports_pie_b1000() -> None:
    script_ir = _compile(
        SOURCE + "table user_emails:\n    from users\n    select:\n        email\n"
    )
    source = _definition(script_ir, SourceIR, "users")
    bad_source = replace(
        source,
        connector=replace(source.connector, arguments=("public.\x00users",)),
    )
    definitions = tuple(
        bad_source if definition is source else definition
        for definition in script_ir.definitions
    )

    result = emit_postgres_sql(ScriptIR(definitions=definitions))

    assert result.artifacts == ()
    assert len(result.diagnostics) == 1
    diagnostic = result.diagnostics[0]
    assert diagnostic.code == "PIE-B1000"
    assert "identifiers must not contain NUL" in diagnostic.message
    assert "\x00" not in diagnostic.message


@pytest.mark.parametrize("table_name", ["a.b.c", ".users", "public.", "a..b"])
def test_malformed_dotted_source_table_name_reports_pie_b1000(
    table_name: str,
) -> None:
    script_ir = _compile(
        SOURCE + "table user_emails:\n    from users\n    select:\n        email\n"
    )
    source = _definition(script_ir, SourceIR, "users")
    bad_source = replace(
        source,
        connector=replace(source.connector, arguments=(table_name,)),
    )
    definitions = tuple(
        bad_source if definition is source else definition
        for definition in script_ir.definitions
    )

    result = emit_postgres_sql(ScriptIR(definitions=definitions))

    assert result.artifacts == ()
    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-B1000"]
    assert result.diagnostics[0].message.endswith(
        "PostgreSQL table name must be <table> or <schema>.<table>"
    )


def test_nul_in_relation_literal_reports_pie_b1000() -> None:
    script_ir = _compile(
        SOURCE + "table matching_users:\n"
        "    from users\n"
        '    where email == "safe"\n'
        "    select:\n"
        "        email\n"
    )
    relation = _definition(script_ir, RelationIR, "matching_users")
    assert relation.filter is not None
    expression = relation.filter.expression
    assert isinstance(expression, ComparisonIR)
    assert isinstance(expression.right, LiteralIR)
    bad_relation = replace(
        relation,
        filter=replace(
            relation.filter,
            expression=replace(
                expression,
                right=replace(expression.right, value="bad\x00value"),
            ),
        ),
    )
    definitions = tuple(
        bad_relation if definition is relation else definition
        for definition in script_ir.definitions
    )

    result = emit_postgres_sql(ScriptIR(definitions=definitions))

    assert result.artifacts == ()
    assert len(result.diagnostics) == 1
    diagnostic = result.diagnostics[0]
    assert diagnostic.code == "PIE-B1000"
    assert "string literals must not contain NUL" in diagnostic.message
    assert "\x00" not in diagnostic.message


def test_unsupported_projection_expression_becomes_pie_b1000() -> None:
    script_ir = _compile(
        SOURCE + "table user_emails:\n"
        "    from users\n"
        "    select:\n"
        "        normalized = lower(email)\n"
    )
    relation = _definition(script_ir, RelationIR, "user_emails")
    projection = relation.projections[0]
    assert isinstance(projection.expression, CallIR)
    bad_projection = replace(
        projection,
        expression=replace(
            projection.expression,
            callee="unsupported",
            callee_symbol=SymbolId(SymbolNamespace.CALLABLE, "unsupported"),
        ),
    )
    bad_relation = replace(relation, projections=(bad_projection,))
    definitions = tuple(
        bad_relation if definition is relation else definition
        for definition in script_ir.definitions
    )

    result = emit_postgres_sql(ScriptIR(definitions=definitions))

    assert result.artifacts == ()
    relation_diagnostic = next(
        diagnostic
        for diagnostic in result.diagnostics
        if "user_emails" in diagnostic.message
    )
    assert relation_diagnostic.code == "PIE-B1000"
    assert "Unsupported PostgreSQL function call" in relation_diagnostic.message


def test_relation_emitter_does_not_run_frontend_or_ir_builder(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    script_ir = _compile(
        SOURCE + "table user_emails:\n    from users\n    select:\n        email\n"
    )

    def unexpected_call(*args: object, **kwargs: object) -> object:
        del args, kwargs
        raise AssertionError("SQL emission must consume ScriptIR directly")

    monkeypatch.setattr(parser_api, "parse_source", unexpected_call)
    monkeypatch.setattr(semantic_api, "analyze", unexpected_call)
    monkeypatch.setattr(ir_api, "build_ir", unexpected_call)

    result = emit_postgres_sql(script_ir)

    assert [artifact.name for artifact in result.artifacts] == ["user_emails"]


def _compile(source: str) -> ScriptIR:
    parse_result = parser_api.parse_source(source, path="postgres-relations.pietto")
    assert parse_result.diagnostics == ()
    assert parse_result.ast is not None

    semantic_result = semantic_api.analyze(parse_result.ast)
    assert all(
        diagnostic.severity is not Severity.ERROR
        for diagnostic in semantic_result.diagnostics
    )
    ir_result = build_ir(parse_result.ast, semantic_result.model)
    assert ir_result.diagnostics == ()
    assert ir_result.ir is not None
    return ir_result.ir


def _definition[DefinitionT: (SourceIR, RelationIR)](
    script_ir: ScriptIR,
    definition_type: type[DefinitionT],
    name: str,
) -> DefinitionT:
    return next(
        definition
        for definition in script_ir.definitions
        if isinstance(definition, definition_type) and definition.name == name
    )

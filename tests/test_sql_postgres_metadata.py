from __future__ import annotations

from dataclasses import replace

from pietto.errors import Severity
from pietto.ir import (
    RelationIR,
    ScriptIR,
    SourceIR,
    build_ir,
)
from pietto.parser_api import parse_source
from pietto.semantic import analyze
from pietto.sql import SqlResult, emit_postgres_sql

METADATA_SOURCE = (
    "type Email = Text\n"
    "enum Status:\n"
    "    active\n"
    "constraint valid_email(email: Text) -> Bool:\n"
    "    return email is not None\n"
    "derive normalize_email(email: Text) -> Text:\n"
    "    return trim(email)\n"
    "shape User:\n"
    "    email: Email\n"
    'source users: User = postgres.table("users")\n'
)


def test_bad_connector_is_ignored_until_a_relation_uses_the_source() -> None:
    metadata_ir = _compile_ir(METADATA_SOURCE)
    invalid_metadata_ir = _replace_source_connector(metadata_ir)

    assert emit_postgres_sql(invalid_metadata_ir) == SqlResult((), ())

    relation_ir = _compile_ir(
        METADATA_SOURCE + "table user_emails:\n"
        "    from users\n"
        "    select:\n"
        "        email\n"
    )
    invalid_relation_ir = _replace_source_connector(relation_ir)

    result = emit_postgres_sql(invalid_relation_ir)

    assert result.artifacts == ()
    assert len(result.diagnostics) == 1
    diagnostic = result.diagnostics[0]
    assert diagnostic.code == "PIE-B1000"
    assert diagnostic.severity is Severity.ERROR
    assert "postgres.table(Text)" in diagnostic.message


def test_unsupported_relation_still_produces_pie_b1000() -> None:
    script_ir = _compile_ir(
        METADATA_SOURCE + "table user_emails:\n"
        "    from users\n"
        "    select:\n"
        "        email\n"
    )
    relation = next(
        definition
        for definition in script_ir.definitions
        if isinstance(definition, RelationIR)
    )
    unsupported = replace(relation, projections=())
    definitions = tuple(
        unsupported if definition is relation else definition
        for definition in script_ir.definitions
    )

    result = emit_postgres_sql(ScriptIR(definitions=definitions))

    assert result.artifacts == ()
    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-B1000"]


def _compile_ir(source: str) -> ScriptIR:
    parse_result = parse_source(source, path="postgres-metadata.pietto")
    assert parse_result.diagnostics == ()
    assert parse_result.ast is not None

    semantic_result = analyze(parse_result.ast)
    assert all(
        diagnostic.severity is not Severity.ERROR
        for diagnostic in semantic_result.diagnostics
    )
    ir_result = build_ir(parse_result.ast, semantic_result.model)
    assert ir_result.diagnostics == ()
    assert ir_result.ir is not None
    return ir_result.ir


def _replace_source_connector(script_ir: ScriptIR) -> ScriptIR:
    source = next(
        definition
        for definition in script_ir.definitions
        if isinstance(definition, SourceIR)
    )
    invalid = replace(
        source,
        connector=replace(source.connector, name="unsupported.table"),
    )
    return ScriptIR(
        definitions=tuple(
            invalid if definition is source else definition
            for definition in script_ir.definitions
        )
    )

from __future__ import annotations

from dataclasses import replace
from pathlib import Path


from pietto.errors import Diagnostic, Severity
from pietto.ir import CallIR, RelationIR, ScriptIR, SourceIR, build_ir
from pietto.parser_api import parse_source
from pietto.semantic import analyze
from pietto.sql import emit_postgres_sql

EXAMPLE_PATHS = tuple(sorted(Path("examples").rglob("*.pietto")))
assert EXAMPLE_PATHS, "Expected at least one committed Pietto example."

BASE_SOURCE = (
    "shape User:\n"
    "    id: UUID\n"
    "    email: Text | None\n"
    "    active: Bool\n"
    'source users: User = postgres.table("users")\n'
)


def test_artifacts_and_diagnostics_coexist_in_source_order() -> None:
    script_ir = _compile_ir(
        BASE_SOURCE + 'source backup: User = postgres.table("backup")\n'
        "table first_ok:\n"
        "    from users\n"
        "    select:\n"
        "        email\n"
        "table first_bad:\n"
        "    from backup\n"
        "    select:\n"
        "        email\n"
        "query second_ok:\n"
        "    from first_ok\n"
        "    select:\n"
        "        email\n"
        "query second_bad:\n"
        "    from users\n"
        "    select:\n"
        "        normalized = lower(email)\n"
    )
    backup = _source(script_ir, "backup")
    first_bad = _relation(script_ir, "first_bad")
    second_bad = _relation(script_ir, "second_bad")
    projection = second_bad.projections[0]
    assert isinstance(projection.expression, CallIR)

    invalid_backup = replace(
        backup,
        connector=replace(backup.connector, name="unsupported.table"),
    )
    invalid_second_bad = replace(
        second_bad,
        projections=(
            replace(
                projection,
                expression=replace(projection.expression, callee="unsupported"),
            ),
        ),
    )
    definitions = tuple(
        invalid_backup
        if definition is backup
        else invalid_second_bad
        if definition is second_bad
        else definition
        for definition in script_ir.definitions
    )

    result = emit_postgres_sql(ScriptIR(definitions=definitions))

    assert [artifact.name for artifact in result.artifacts] == [
        "first_ok",
        "second_ok",
    ]
    assert [
        (diagnostic.code, _diagnostic_definition_name(diagnostic))
        for diagnostic in result.diagnostics
    ] == [
        ("PIE-B1000", first_bad.name),
        ("PIE-B1000", second_bad.name),
    ]


def _compile_ir(source: str) -> ScriptIR:
    parse_result = parse_source(source, path="artifact-formatting.pietto")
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


def _source(script_ir: ScriptIR, name: str) -> SourceIR:
    return next(
        definition
        for definition in script_ir.definitions
        if isinstance(definition, SourceIR) and definition.name == name
    )


def _relation(script_ir: ScriptIR, name: str) -> RelationIR:
    return next(
        definition
        for definition in script_ir.definitions
        if isinstance(definition, RelationIR) and definition.name == name
    )


def _diagnostic_definition_name(diagnostic: Diagnostic) -> str:
    head = diagnostic.message.split(".", maxsplit=1)[0]
    return head.rsplit(": ", maxsplit=1)[-1]

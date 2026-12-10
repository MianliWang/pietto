from __future__ import annotations

import re
from pathlib import Path

import _pietto_cli_public as cli_public
import pietto
import pytest
import pietto.ir as ir_api
import pietto.parser_api as parser_api
import pietto.semantic as semantic_api
from pietto.errors import Severity
from pietto.ir import ScriptIR, build_ir
from pietto.sql.mysql import emit_mysql_sql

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
    'source users: User = mysql.table("users")\n'
)
RELATION_SOURCE = (
    METADATA_SOURCE + "table first:\n"
    "    from users\n"
    "    select:\n"
    "        email\n"
    "query second:\n"
    "    from first\n"
    "    select:\n"
    "        email\n"
)


def test_empty_script_ir_returns_empty_success(tmp_path: Path) -> None:
    run = cli_public.emit_sql(tmp_path, "", "mysql", "--format", "json")

    assert (run.code, run.err) == (0, b"")
    assert (run.json["ok"], run.json["diagnostics"], run.json["artifacts"]) == (
        True,
        [],
        [],
    )


def test_all_current_metadata_definitions_are_non_emitting(tmp_path: Path) -> None:
    run = cli_public.emit_sql(tmp_path, METADATA_SOURCE, "mysql", "--format", "json")

    assert (run.code, run.err) == (0, b"")
    assert (run.json["diagnostics"], run.json["artifacts"]) == ([], [])


def test_relations_render_in_definition_order(tmp_path: Path) -> None:
    run = cli_public.emit_sql(tmp_path, RELATION_SOURCE, "mysql", "--format", "json")

    assert (run.code, run.err) == (0, b"")
    artifacts = run.json["artifacts"]
    assert [artifact["name"] for artifact in artifacts] == ["first", "second"]
    assert artifacts[0]["sql"].endswith("FROM `users`")
    assert artifacts[1]["sql"].endswith("FROM `first`")
    assert run.json["diagnostics"] == []


def test_runtime_has_no_generic_or_public_emit_sql_dispatch() -> None:
    runtime_source = "\n".join(
        path.read_text(encoding="utf-8")
        for path in Path(pietto.__file__).parent.rglob("*.py")
        if "generated" not in path.parts
    ).lower()

    for forbidden in ("def emit_sql(", '"schema_version": 2'):
        assert forbidden not in runtime_source
    # An assignment, not prose: PIE-S2334 tells a schema_version = 1 project
    # to set `schema_version = 2` in its pietto.toml.
    assert not re.search(r"^\s*[\w.]*schema_version = 2", runtime_source, re.M)


def test_pietto_sql_exports_no_mysql_backend_or_generic_dispatch() -> None:
    """The MySQL backend, its renderers and a generic emit_sql stay off `pietto.sql`."""
    import pietto.sql as sql_api

    for name in (
        "emit_mysql_sql",
        "render_mysql_expression",
        "render_mysql_relation",
        "quote_identifier",
        "render_literal",
        "MySqlRenderError",
        "emit_sql",
    ):
        assert name not in sql_api.__all__
        assert not hasattr(sql_api, name)


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.


def test_mysql_backend_does_not_run_frontend_or_ir_builder(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    script_ir = _compile_ir(RELATION_SOURCE)

    def unexpected_call(*args: object, **kwargs: object) -> object:
        del args, kwargs
        raise AssertionError("MySQL backend must consume ScriptIR directly")

    monkeypatch.setattr(parser_api, "parse_source", unexpected_call)
    monkeypatch.setattr(semantic_api, "analyze", unexpected_call)
    monkeypatch.setattr(ir_api, "build_ir", unexpected_call)

    result = emit_mysql_sql(script_ir)

    assert [artifact.name for artifact in result.artifacts] == ["first", "second"]
    assert result.diagnostics == ()


def _compile_ir(source: str) -> ScriptIR:
    parse_result = parser_api.parse_source(source, path="mysql-api.pietto")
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

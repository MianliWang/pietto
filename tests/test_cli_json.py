from __future__ import annotations

import json
import re
from pathlib import Path
from typing import TypedDict, cast

import pytest

import pietto
import pietto.cli as cli
import pietto.ir as ir_api
import pietto.sql as sql_api
from pietto.cli_json import (
    CliError,
    OutputStatus,
    artifact_to_json_dict,
    check_result_to_json_dict,
    cli_error_to_json_dict,
    diagnostic_to_json_dict,
    emit_sql_result_to_json_dict,
    render_json_document,
)
from pietto.errors import Diagnostic, Severity, SourceLocation
from pietto.ir import IrResult
from pietto.sql import SqlArtifact, SqlArtifactKind, SqlResult
from _pietto_cli_python_route import python_route

SOURCE = (
    "shape User:\n"
    "    id: UUID\n"
    "    email: Text\n"
    'source users: User = postgres.table("users")\n'
)
RELATION = (
    SOURCE + "table user_emails:\n"
    "    from users\n"
    "    select:\n"
    "        id\n"
    "        email\n"
)
CHECK_KEYS = {
    "schema_version",
    "command",
    "ok",
    "path",
    "diagnostics",
    "cli_errors",
}
EMIT_KEYS = CHECK_KEYS | {"dialect", "artifacts", "output"}
DIAGNOSTIC_KEYS = {"code", "severity", "message", "location", "suggestion"}
LOCATION_KEYS = {"path", "line", "column", "end_line", "end_column"}
CLI_ERROR_KEYS = {"kind", "message", "path"}
ARTIFACT_KEYS = {"kind", "name", "sql"}
OUTPUT_KEYS = {"path", "written"}


class _JsonLocation(TypedDict):
    path: str | None


class _JsonDiagnostic(TypedDict):
    code: str
    location: _JsonLocation | None


class _JsonArtifact(TypedDict):
    name: str


def test_diagnostic_serialization_has_fixed_fields_and_lowercase_severity() -> None:
    diagnostic = _diagnostic(
        severity=Severity.WARNING,
        path="example.pietto",
        end_line=3,
        end_column=8,
        suggestion="Add explicit nullability.",
    )

    assert diagnostic_to_json_dict(diagnostic) == {
        "code": "PIE-S2005",
        "severity": "warning",
        "message": "Implicit nullability",
        "location": {
            "path": "example.pietto",
            "line": 2,
            "column": 12,
            "end_line": 3,
            "end_column": 8,
        },
        "suggestion": "Add explicit nullability.",
    }


def test_diagnostic_location_uses_fallback_and_preserves_null_fields() -> None:
    diagnostic = _diagnostic(
        severity=Severity.WARNING,
        path=None,
    )

    result = diagnostic_to_json_dict(
        diagnostic,
        fallback_path=Path("fallback.pietto"),
    )

    assert result["location"] == {
        "path": "fallback.pietto",
        "line": 2,
        "column": 12,
        "end_line": None,
        "end_column": None,
    }
    assert result["suggestion"] is None


def test_diagnostic_location_can_be_null_without_fake_coordinates() -> None:
    diagnostic = Diagnostic(
        code="PIE-B1000",
        severity=Severity.ERROR,
        message="Unsupported backend emission case.",
        location=cast(SourceLocation, None),
    )

    result = diagnostic_to_json_dict(
        diagnostic,
        fallback_path="fallback.pietto",
    )

    assert result["location"] is None


@pytest.mark.parametrize("severity", ["error", "warning", "info"])
def test_documented_severity_strings_are_supported(severity: str) -> None:
    diagnostic = Diagnostic(
        code="PIE-S2005",
        severity=cast(Severity, severity),
        message="message",
        location=SourceLocation(path=None, line=1, column=1),
    )

    assert diagnostic_to_json_dict(diagnostic)["severity"] == severity


def test_cli_error_serialization_has_fixed_fields_and_nullable_path() -> None:
    assert cli_error_to_json_dict(CliError(kind="usage", message="missing path")) == {
        "kind": "usage",
        "message": "missing path",
        "path": None,
    }
    assert cli_error_to_json_dict(
        CliError(
            kind="file_read",
            message="not found",
            path=Path("missing.pietto"),
        )
    ) == {
        "kind": "file_read",
        "message": "not found",
        "path": "missing.pietto",
    }


@pytest.mark.parametrize(
    "kind",
    [
        "file_read",
        "output_path",
        "output_write",
        "usage",
        "unsupported_dialect",
    ],
)
def test_documented_cli_error_kinds_are_supported(kind: str) -> None:
    assert CliError(kind=kind, message="message").kind == kind


def test_unsupported_cli_error_kind_is_rejected() -> None:
    with pytest.raises(ValueError, match="Unsupported CLI error kind"):
        CliError(kind="unknown", message="message")


def test_check_result_ok_is_computed_from_diagnostics_and_cli_errors() -> None:
    warning = _diagnostic(severity=Severity.WARNING, path=None)
    error = _diagnostic(severity=Severity.ERROR, path=None)
    cli_error = CliError(kind="file_read", message="not found")

    assert check_result_to_json_dict(path=None)["ok"] is True
    assert (
        check_result_to_json_dict(
            path="example.pietto",
            diagnostics=(warning,),
        )["ok"]
        is True
    )
    assert (
        check_result_to_json_dict(
            path="example.pietto",
            diagnostics=(error,),
        )["ok"]
        is False
    )
    assert (
        check_result_to_json_dict(
            path=None,
            cli_errors=(cli_error,),
        )["ok"]
        is False
    )


def test_check_result_has_stable_top_level_schema_and_no_package_version() -> None:
    result = check_result_to_json_dict(path=Path("example.pietto"))

    assert result == {
        "schema_version": 1,
        "command": "check",
        "ok": True,
        "path": "example.pietto",
        "diagnostics": [],
        "cli_errors": [],
    }
    assert "version" not in result
    assert "package_version" not in result


def test_artifact_serialization_preserves_raw_sql_text() -> None:
    artifact = _artifact("active_users", "SELECT '\\n\x1b\x00\x7f雪'")

    assert artifact_to_json_dict(artifact) == {
        "kind": "relation",
        "name": "active_users",
        "sql": "SELECT '\\n\x1b\x00\x7f雪'",
    }


def test_emit_sql_result_preserves_artifacts_and_diagnostics_in_order() -> None:
    first = _artifact("first", "SELECT 1")
    second = _artifact("second", "SELECT 2")
    warning = _diagnostic(
        severity=Severity.WARNING,
        path=None,
        code="PIE-S2005",
        message="first warning",
    )
    error = _diagnostic(
        severity=Severity.ERROR,
        path="backend.pietto",
        code="PIE-B1000",
        message="backend error",
    )

    result = emit_sql_result_to_json_dict(
        path=Path("input.pietto"),
        dialect="postgres",
        diagnostics=(warning, error),
        artifacts=(first, second),
    )

    assert result["ok"] is False
    artifacts = cast(list[_JsonArtifact], result["artifacts"])
    diagnostics = cast(list[_JsonDiagnostic], result["diagnostics"])
    assert [item["name"] for item in artifacts] == ["first", "second"]
    assert [item["code"] for item in diagnostics] == [
        "PIE-S2005",
        "PIE-B1000",
    ]
    location = diagnostics[0]["location"]
    assert location is not None
    assert location["path"] == "input.pietto"


@pytest.mark.parametrize("written", [True, False])
def test_emit_sql_result_serializes_output_status(written: bool) -> None:
    result = emit_sql_result_to_json_dict(
        path="input.pietto",
        dialect="postgres",
        output=OutputStatus(path=Path("out.sql"), written=written),
    )

    assert result["output"] == {
        "path": "out.sql",
        "written": written,
    }


def test_emit_sql_result_has_nullable_path_dialect_and_output() -> None:
    result = emit_sql_result_to_json_dict(path=None, dialect=None)

    assert result == {
        "schema_version": 1,
        "command": "emit-sql",
        "ok": True,
        "path": None,
        "dialect": None,
        "diagnostics": [],
        "cli_errors": [],
        "artifacts": [],
        "output": None,
    }


def test_json_document_has_one_newline_and_round_trips_controls_unicode() -> None:
    value = 'quote" slash\\ newline\n esc\x1b nul\x00 del\x7f snow雪'
    document = render_json_document(
        check_result_to_json_dict(
            path=value,
            cli_errors=(CliError(kind="usage", message=value, path=value),),
        )
    )

    assert document.endswith("\n")
    assert not document.endswith("\n\n")
    assert "\x1b" not in document
    assert "\x00" not in document
    assert "\x7f" not in document
    assert "雪" not in document
    parsed = json.loads(document)
    assert parsed["path"] == value
    assert parsed["cli_errors"][0]["message"] == value


def test_json_helpers_are_not_exported_from_top_level_package() -> None:
    for name in (
        "CliError",
        "OutputStatus",
        "check_result_to_json_dict",
        "emit_sql_result_to_json_dict",
        "render_json_document",
    ):
        assert not hasattr(pietto, name)


def test_check_json_schema_and_document_contract(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "warning.pietto", 'source raw = postgres.table("raw")\n')

    assert cli.main(["check", str(path), "--format=json"]) == 0
    result = _read_json_document(capsys, command="check")

    assert set(result) == CHECK_KEYS
    assert result["ok"] is True
    assert result["cli_errors"] == []
    diagnostic = cast(list[dict[str, object]], result["diagnostics"])[0]
    assert set(diagnostic) == DIAGNOSTIC_KEYS
    assert diagnostic["severity"] == "warning"
    location = cast(dict[str, object], diagnostic["location"])
    assert set(location) == LOCATION_KEYS
    assert location["path"] == str(path)


def test_emit_json_schema_artifact_and_output_contract(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "relation.pietto", RELATION)
    output = tmp_path / "relation.sql"

    assert _emit_json(path, output=output) == 0
    result = _read_json_document(capsys, command="emit-sql")

    assert set(result) == EMIT_KEYS
    assert result["ok"] is True
    assert result["dialect"] == "postgres"
    assert result["cli_errors"] == []
    artifact = cast(list[dict[str, object]], result["artifacts"])[0]
    assert set(artifact) == ARTIFACT_KEYS
    assert artifact["name"] == "user_emails"
    output_status = cast(dict[str, object], result["output"])
    assert set(output_status) == OUTPUT_KEYS
    assert output_status == {"path": str(output), "written": True}
    assert output.read_text(encoding="utf-8") == f"-- user_emails\n{artifact['sql']};\n"


def test_cli_error_schema_is_stable(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    missing = tmp_path / "missing.pietto"

    assert cli.main(["check", str(missing), "--format=json"]) == 2
    result = _read_json_document(capsys, command="check")

    assert result["ok"] is False
    error = cast(list[dict[str, object]], result["cli_errors"])[0]
    assert set(error) == CLI_ERROR_KEYS
    assert error["kind"] == "file_read"
    assert error["path"] == str(missing)


@pytest.mark.parametrize(
    ("name", "source", "expected_exit", "expected_ok", "expected_code"),
    [
        ("valid.pietto", "", 0, True, None),
        (
            "warning.pietto",
            'source raw = postgres.table("raw")\n',
            0,
            True,
            "PIE-S2303",
        ),
        ("parser.pietto", "shape User {\n", 1, False, "PIE-P1005"),
        (
            "semantic.pietto",
            "shape User:\n    email: MissingType\n",
            1,
            False,
            "PIE-S2002",
        ),
    ],
)
def test_check_json_exit_matrix(
    name: str,
    source: str,
    expected_exit: int,
    expected_ok: bool,
    expected_code: str | None,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, name, source)

    assert cli.main(["check", str(path), "--format=json"]) == expected_exit
    result = _read_json_document(capsys, command="check")

    assert result["ok"] is expected_ok
    codes = [
        diagnostic["code"]
        for diagnostic in cast(list[dict[str, object]], result["diagnostics"])
    ]
    if expected_code is None:
        assert codes == []
    else:
        assert expected_code in codes


@pytest.mark.parametrize(
    ("name", "source", "expected_exit", "expected_ok", "expected_code"),
    [
        ("valid.pietto", RELATION, 0, True, None),
        ("parser.pietto", "shape User {\n", 1, False, "PIE-P1005"),
        (
            "semantic.pietto",
            "shape User:\n    email: MissingType\n",
            1,
            False,
            "PIE-S2002",
        ),
    ],
)
def test_emit_json_exit_matrix(
    name: str,
    source: str,
    expected_exit: int,
    expected_ok: bool,
    expected_code: str | None,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, name, source)

    assert _emit_json(path) == expected_exit
    result = _read_json_document(capsys, command="emit-sql")

    assert result["ok"] is expected_ok
    codes = [
        diagnostic["code"]
        for diagnostic in cast(list[dict[str, object]], result["diagnostics"])
    ]
    if expected_code is None:
        assert codes == []
        assert cast(list[object], result["artifacts"])
    else:
        assert expected_code in codes


def test_emit_json_backend_and_usage_exit_matrix(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    python_route(monkeypatch)
    path = _write(tmp_path, "backend.pietto", SOURCE)
    output = tmp_path / "backend.sql"
    diagnostic = _error_diagnostic(path, "PIE-B1000", "unsupported backend case")
    artifact = _artifact("partial", "SELECT 1")
    monkeypatch.setattr(
        cli.sql_api,
        "emit_postgres_sql",
        lambda script_ir: SqlResult(
            artifacts=(artifact,),
            diagnostics=(diagnostic,),
        ),
    )

    assert _emit_json(path, output=output) == 1
    backend = _read_json_document(capsys, command="emit-sql")
    assert backend["ok"] is False
    assert backend["cli_errors"] == []
    assert cast(list[dict[str, object]], backend["artifacts"])[0]["sql"] == "SELECT 1"
    assert backend["output"] == {"path": str(output), "written": False}
    assert not output.exists()

    missing = tmp_path / "missing.pietto"
    assert _emit_json(missing) == 2
    file_error = _read_json_document(capsys, command="emit-sql")
    assert cast(list[dict[str, object]], file_error["cli_errors"])[0]["kind"] == (
        "file_read"
    )

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "oracle",
                "--format=json",
            ]
        )
        == 2
    )
    dialect_error = _read_json_document(capsys, command="emit-sql")
    assert dialect_error["dialect"] == "oracle"
    assert (
        cast(list[dict[str, object]], dialect_error["cli_errors"])[0]["kind"]
        == "unsupported_dialect"
    )


def test_json_output_failure_matrix(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    python_route(monkeypatch)
    path = _write(tmp_path, "input.pietto", RELATION)
    same_bytes = path.read_bytes()

    assert _emit_json(path, output=path) == 2
    rejected = _read_json_document(capsys, command="emit-sql")
    assert rejected["output"] == {"path": str(path), "written": False}
    assert cast(list[dict[str, object]], rejected["cli_errors"])[0]["kind"] == (
        "output_path"
    )
    assert path.read_bytes() == same_bytes

    output = _write(tmp_path, "out.sql", "original SQL\n")

    def fail_replace(source: Path, destination: Path) -> None:
        del source, destination
        raise PermissionError("replacement denied")

    monkeypatch.setattr(cli.os, "replace", fail_replace)
    assert _emit_json(path, output=output) == 2
    write_error = _read_json_document(capsys, command="emit-sql")
    assert write_error["output"] == {"path": str(output), "written": False}
    assert cast(list[dict[str, object]], write_error["cli_errors"])[0]["kind"] == (
        "output_write"
    )
    assert cast(list[object], write_error["artifacts"])
    assert output.read_text(encoding="utf-8") == "original SQL\n"
    assert not tuple(tmp_path.glob("*.tmp"))


def test_json_stage_short_circuiting(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    valid = _write(tmp_path, "valid.pietto", SOURCE)

    def unexpected_late_stage(*args: object, **kwargs: object) -> object:
        del args, kwargs
        raise AssertionError("check must stop before IR and SQL")

    monkeypatch.setattr(cli.ir_api, "build_ir", unexpected_late_stage)
    monkeypatch.setattr(cli.sql_api, "emit_postgres_sql", unexpected_late_stage)
    assert cli.main(["check", str(valid), "--format=json"]) == 0
    assert _read_json_document(capsys, command="check")["ok"] is True

    parser_error = _write(tmp_path, "parser.pietto", "shape User {\n")
    monkeypatch.setattr(cli.semantic_api, "analyze", unexpected_late_stage)
    assert _emit_json(parser_error) == 1
    assert _read_json_document(capsys, command="emit-sql")["ok"] is False


def test_emit_json_ir_error_stops_backend_and_output(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    python_route(monkeypatch)
    path = _write(tmp_path, "ir-error.pietto", SOURCE)
    output = tmp_path / "ir-error.sql"
    diagnostic = _error_diagnostic(path, "PIE-I1000", "missing semantic fact")
    monkeypatch.setattr(
        cli.ir_api,
        "build_ir",
        lambda script, model: IrResult(ir=None, diagnostics=(diagnostic,)),
    )

    def unexpected_emit(script_ir: object) -> object:
        del script_ir
        raise AssertionError("SQL backend must not run after IR errors")

    monkeypatch.setattr(cli.sql_api, "emit_postgres_sql", unexpected_emit)

    assert _emit_json(path, output=output) == 1
    result = _read_json_document(capsys, command="emit-sql")
    assert result["output"] == {"path": str(output), "written": False}
    assert not output.exists()


def test_emit_json_semantic_error_stops_ir_and_sql(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "semantic-error.pietto",
        "shape User:\n    email: MissingType\n",
    )

    def unexpected_late_stage(*args: object, **kwargs: object) -> object:
        del args, kwargs
        raise AssertionError("semantic errors must stop IR and SQL")

    monkeypatch.setattr(cli.ir_api, "build_ir", unexpected_late_stage)
    monkeypatch.setattr(cli.sql_api, "emit_postgres_sql", unexpected_late_stage)

    assert _emit_json(path) == 1
    result = _read_json_document(capsys, command="emit-sql")
    assert cast(list[dict[str, object]], result["diagnostics"])[0]["code"] == (
        "PIE-S2002"
    )


@pytest.mark.parametrize(
    ("name", "source", "expected_code"),
    [
        (
            "huge-integer.pietto",
            "type Huge = Int(max = " + "9" * 5000 + ")\n",
            "PIE-P1000",
        ),
        (
            "deep-parser.pietto",
            "derive deep() -> Int:\n    return " + "+" * 1500 + "1\n",
            "PIE-P1000",
        ),
        (
            "deep-semantic.pietto",
            "".join(
                [
                    *(
                        f"type Alias{index} = Alias{index + 1}\n"
                        for index in range(1399)
                    ),
                    "type Alias1399 = Int\n",
                ]
            ),
            "PIE-S2006",
        ),
    ],
)
def test_json_security_containment_regressions(
    name: str,
    source: str,
    expected_code: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, name, source)

    assert cli.main(["check", str(path), "--format=json"]) == 1
    captured = capsys.readouterr()
    result = _parse_json_document(captured.out, captured.err, command="check")

    assert "Traceback" not in captured.out
    assert "RecursionError" not in captured.out
    assert "ValueError" not in captured.out
    diagnostics = cast(list[dict[str, object]], result["diagnostics"])
    assert diagnostics[0]["code"] == expected_code


def test_json_round_trips_malicious_text_as_structured_data(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    python_route(monkeypatch)
    unsafe = 'line\nquote"slash\\esc\x1bnul\x00del\x7funicode雪'
    path = Path(str(tmp_path / unsafe))
    diagnostic = Diagnostic(
        code="PIE-B1000",
        severity=Severity.ERROR,
        message=unsafe,
        location=SourceLocation(path=None, line=1, column=1),
    )
    artifact = _artifact(unsafe, f"SELECT '{unsafe}'")
    real_parse = cli.parser_api.parse_source(SOURCE)
    assert real_parse.ast is not None
    monkeypatch.setattr(cli.parser_api, "parse_file", lambda checked: real_parse)
    monkeypatch.setattr(
        cli.sql_api,
        "emit_postgres_sql",
        lambda script_ir: SqlResult(
            artifacts=(artifact,),
            diagnostics=(diagnostic,),
        ),
    )

    assert _emit_json(path) == 1
    captured = capsys.readouterr()
    result = _parse_json_document(captured.out, captured.err, command="emit-sql")

    assert "\x1b" not in captured.out
    assert "\x00" not in captured.out
    assert "\x7f" not in captured.out
    assert "雪" not in captured.out
    serialized = cast(list[dict[str, object]], result["diagnostics"])[0]
    assert serialized["message"] == unsafe
    assert serialized["message"] != cli._escape_cli_text(unsafe)
    assert cast(list[dict[str, object]], result["artifacts"])[0]["sql"] == artifact.sql


def test_default_text_cli_remains_compatible(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    check_path = _write(tmp_path, "check.pietto", "")
    relation_path = _write(tmp_path, "relation.pietto", RELATION)

    assert cli.main(["check", str(check_path)]) == 0
    default_check = capsys.readouterr()
    assert default_check.out == f"OK: {check_path}\n"
    assert default_check.err == ""

    assert cli.main(["check", str(check_path), "--format", "text"]) == 0
    explicit_check = capsys.readouterr()
    assert explicit_check.out == f"OK: {check_path}\n"
    assert explicit_check.err == ""

    assert cli.main(["emit-sql", str(relation_path), "--dialect", "postgres"]) == 0
    default_emit = capsys.readouterr()
    assert default_emit.out.startswith("-- user_emails\nSELECT\n")
    assert default_emit.err == ""

    assert (
        cli.main(
            [
                "emit-sql",
                str(relation_path),
                "--dialect",
                "postgres",
                "--format",
                "text",
            ]
        )
        == 0
    )
    explicit_emit = capsys.readouterr()
    assert explicit_emit.out == default_emit.out
    assert explicit_emit.err == ""

    output = tmp_path / "out.sql"
    assert (
        cli.main(
            [
                "emit-sql",
                str(relation_path),
                "--dialect",
                "postgres",
                "--output",
                str(output),
            ]
        )
        == 0
    )
    text_output = capsys.readouterr()
    assert text_output.out == ""
    assert text_output.err == ""
    assert output.read_text(encoding="utf-8") == default_emit.out


def test_committed_examples_work_in_json_modes(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    check_example = Path("examples/basic/types.pietto")
    relation_example = Path("examples/tables/active_users.pietto")
    output = tmp_path / "active_users.sql"

    assert cli.main(["check", str(check_example), "--format=json"]) == 0
    checked = _read_json_document(capsys, command="check")
    assert checked["ok"] is True

    assert _emit_json(relation_example) == 0
    emitted = _read_json_document(capsys, command="emit-sql")
    assert emitted["ok"] is True
    assert cast(list[object], emitted["artifacts"])

    assert _emit_json(relation_example, output=output) == 0
    written = _read_json_document(capsys, command="emit-sql")
    assert written["output"] == {"path": str(output), "written": True}
    assert output.read_text(encoding="utf-8").startswith("-- active_users\nSELECT\n")


def test_cli_subcommands_and_compiler_wrappers_are_exact(
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert not hasattr(cli, "compile_to_ir")
    assert not hasattr(cli, "compile_to_sql")
    assert not hasattr(ir_api, "compile_to_ir")
    assert not hasattr(sql_api, "compile_to_sql")

    assert cli.main(["--help"]) == 0
    choices = re.search(r"\{([a-z,-]+)\}", capsys.readouterr().out)
    assert choices is not None
    assert choices.group(1).split(",") == [
        "check",
        "emit-sql",
        "explain",
        "migrate",
        "fmt",
        "lsp",
    ]


def _diagnostic(
    *,
    severity: Severity,
    path: str | None,
    code: str = "PIE-S2005",
    message: str = "Implicit nullability",
    end_line: int | None = None,
    end_column: int | None = None,
    suggestion: str | None = None,
) -> Diagnostic:
    return Diagnostic(
        code=code,
        severity=severity,
        message=message,
        location=SourceLocation(
            path=path,
            line=2,
            column=12,
            end_line=end_line,
            end_column=end_column,
        ),
        suggestion=suggestion,
    )


def _artifact(name: str, sql: str) -> SqlArtifact:
    return SqlArtifact(
        name=name,
        kind=SqlArtifactKind.RELATION,
        sql=sql,
    )


def _emit_json(path: Path, *, output: Path | None = None) -> int:
    arguments = [
        "emit-sql",
        str(path),
        "--dialect",
        "postgres",
        "--format=json",
    ]
    if output is not None:
        arguments.extend(["--output", str(output)])
    return cli.main(arguments)


def _read_json_document(
    capsys: pytest.CaptureFixture[str],
    *,
    command: str,
) -> dict[str, object]:
    captured = capsys.readouterr()
    return _parse_json_document(captured.out, captured.err, command=command)


def _parse_json_document(
    stdout: str,
    stderr: str,
    *,
    command: str,
) -> dict[str, object]:
    assert stderr == ""
    assert stdout.startswith("{")
    assert stdout.endswith("}\n")
    assert not stdout.endswith("\n\n")
    assert "OK:" not in stdout
    result = json.loads(stdout)
    assert isinstance(result, dict)
    assert result["schema_version"] == 1
    assert result["command"] == command
    assert "version" not in result
    assert "package_version" not in result
    return cast(dict[str, object], result)


def _error_diagnostic(path: Path, code: str, message: str) -> Diagnostic:
    return Diagnostic(
        code=code,
        severity=Severity.ERROR,
        message=message,
        location=SourceLocation(path=str(path), line=1, column=1),
    )


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path

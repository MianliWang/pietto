from __future__ import annotations

import json
import re
from pathlib import Path
from typing import cast

import pytest

import pietto
import pietto.cli as cli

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
# PostgreSQL cannot emit a relation over a MySQL source: PIE-B1000.
MYSQL_ONLY = (
    'source orders: User = mysql.table("orders")\n'
    "table order_count:\n"
    "    from orders\n"
    "    select:\n"
    "        total = count()\n"
)
# Lowering a grouped window over a source without a shape fails closed (PIE-I1000).
IR_ERROR = (
    'source items = postgres.table("shop.items")\n'
    "query q:\n"
    "    from items\n"
    "    group by kind\n"
    "    select:\n"
    "        kind\n"
    "        n = count()\n"
    "        r = rank() window(order by kind)\n"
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
    capsys: pytest.CaptureFixture[str],
) -> None:
    partial = "table partial:\n    from users\n    select:\n        id\n"
    path = _write(tmp_path, "backend.pietto", SOURCE + partial + MYSQL_ONLY)
    output = tmp_path / "backend.sql"

    assert _emit_json(path, output=output) == 1
    backend = _read_json_document(capsys, command="emit-sql")
    assert backend["ok"] is False
    assert backend["cli_errors"] == []
    assert cast(list[dict[str, object]], backend["artifacts"])[0]["name"] == "partial"
    assert [
        item["code"] for item in cast(list[dict[str, object]], backend["diagnostics"])
    ] == ["PIE-B1000"]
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
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "input.pietto", RELATION)
    same_bytes = path.read_bytes()

    assert _emit_json(path, output=path) == 2
    rejected = _read_json_document(capsys, command="emit-sql")
    assert rejected["output"] == {"path": str(path), "written": False}
    assert cast(list[dict[str, object]], rejected["cli_errors"])[0]["kind"] == (
        "output_path"
    )
    assert path.read_bytes() == same_bytes

    output = tmp_path / "missing" / "out.sql"
    assert _emit_json(path, output=output) == 2
    write_error = _read_json_document(capsys, command="emit-sql")
    assert write_error["output"] == {"path": str(output), "written": False}
    assert cast(list[dict[str, object]], write_error["cli_errors"])[0]["kind"] == (
        "output_write"
    )
    assert cast(list[object], write_error["artifacts"])
    assert not output.parent.exists()


def test_json_stage_short_circuiting(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    valid = _write(tmp_path, "valid.pietto", SOURCE)
    assert cli.main(["check", str(valid), "--format=json"]) == 0
    assert _read_json_document(capsys, command="check")["ok"] is True

    parser_error = _write(tmp_path, "parser.pietto", "shape User {\n")
    assert _emit_json(parser_error) == 1
    assert _read_json_document(capsys, command="emit-sql")["ok"] is False


def test_emit_json_ir_error_stops_backend_and_output(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "ir-error.pietto", IR_ERROR)
    output = tmp_path / "ir-error.sql"

    assert _emit_json(path, output=output) == 1
    result = _read_json_document(capsys, command="emit-sql")
    assert result["output"] == {"path": str(output), "written": False}
    assert result["artifacts"] == []
    assert [
        item["code"] for item in cast(list[dict[str, object]], result["diagnostics"])
    ] == ["PIE-S2303", "PIE-I1000"]
    assert not output.exists()


def test_emit_json_semantic_error_stops_ir_and_sql(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "semantic-error.pietto",
        "shape User:\n    email: MissingType\n",
    )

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

    assert cli.main(["--help"]) == 0
    choices = re.search(r"\{([a-z,-]+)\}", capsys.readouterr().out)
    assert choices is not None
    assert choices.group(1).split(",") == [
        "check",
        "emit-sql",
        "explain",
        "describe",
        "migrate",
        "fmt",
        "lsp",
        "fetch",
        "export-dbt",
        "export-cube",
        "capabilities",
        "emit-change",
        "contract",
        "package",
        "import",
    ]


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


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path

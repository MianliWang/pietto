from __future__ import annotations

import inspect
import os
import tomllib
from pathlib import Path

import pytest

import pietto.cli as cli
import pietto.sql as sql_api
from pietto.parser_api import parse_source

SOURCE = (
    "shape User:\n"
    "    email: Text\n"
    'source users: User = postgres.table("users")\n'
    "table user_emails:\n"
    "    from users\n"
    "    select:\n"
    "        email\n"
)


def test_psec_001_long_numeric_literal_is_diagnosed_without_cli_traceback(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = "type Huge = Int(max = " + "9" * 5000 + ")\n"

    result = parse_source(source)

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-P1000"]
    assert "maximum supported length" in result.diagnostics[0].message

    path = _write(tmp_path, "huge-integer.pietto", source)
    assert cli.main(["check", str(path)]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "PIE-P1000 error:" in captured.err
    assert "Traceback" not in captured.err
    assert "ValueError" not in captured.err


def test_psec_002_deep_parser_input_is_diagnosed_without_cli_traceback(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = "derive deep() -> Int:\n    return " + "+" * 1500 + "1\n"

    result = parse_source(source)

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-P1000"]
    assert "recursion limit" in result.diagnostics[0].message

    path = _write(tmp_path, "deep-parser.pietto", source)
    assert cli.main(["check", str(path)]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "PIE-P1000 error:" in captured.err
    assert "Traceback" not in captured.err
    assert "RecursionError" not in captured.err


def test_psec_002_semantic_recursion_stops_emit_sql_before_ir_and_backend(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    expression = " + ".join(["1"] * 1200)
    source = f"derive total() -> Int:\n    return {expression}\n"
    path = _write(tmp_path, "deep-semantic.pietto", source)

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    [line] = captured.err.splitlines()
    assert line.startswith(f"{path}:1:1 PIE-S2006 error:")
    assert "recursion limit" in line
    assert "Traceback" not in captured.err
    assert "RecursionError" not in captured.err


@pytest.mark.parametrize("alias_kind", ["same-file", "hard-link", "symlink"])
def test_psec_005_output_aliases_are_rejected_without_modifying_targets(
    alias_kind: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    input_path = _write(tmp_path, "input.pietto", SOURCE)
    input_bytes = input_path.read_bytes()

    if alias_kind == "same-file":
        output_path = input_path
        target_path = input_path
    elif alias_kind == "hard-link":
        output_path = tmp_path / "hard-link.pietto"
        os.link(input_path, output_path)
        target_path = input_path
    else:
        target_path = _write(tmp_path, "target.sql", "original SQL\n")
        output_path = tmp_path / "output.sql"
        output_path.symlink_to(target_path)

    assert _emit(input_path, output_path) == 2

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "output path must" in captured.err
    if alias_kind == "symlink":
        assert output_path.is_symlink()
        assert target_path.read_text(encoding="utf-8") == "original SQL\n"
    else:
        assert target_path.read_bytes() == input_bytes
        assert output_path.read_bytes() == input_bytes


def test_psec_005_backend_error_neither_creates_nor_truncates_output(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # PostgreSQL cannot emit a MySQL source's relation (PIE-B1000).
    input_path = _write(
        tmp_path, "input.pietto", SOURCE.replace("postgres.table", "mysql.table")
    )
    existing_output = _write(tmp_path, "existing.sql", "original SQL\n")
    missing_output = tmp_path / "missing.sql"

    assert _emit(input_path, existing_output) == 1
    capsys.readouterr()
    assert existing_output.read_text(encoding="utf-8") == "original SQL\n"

    assert _emit(input_path, missing_output) == 1
    captured = capsys.readouterr()
    assert captured.out == ""
    assert "PIE-B1000 error:" in captured.err
    assert not missing_output.exists()


def test_psec_007_production_dependencies_and_secret_ignores_remain_minimal() -> None:
    project = tomllib.loads(Path("pyproject.toml").read_text(encoding="utf-8"))
    dependencies = project["project"]["dependencies"]

    assert len(dependencies) == 1
    assert dependencies[0].startswith("antlr4-python3-runtime")
    for removed in ("pydantic", "rich", "sqlglot", "typer"):
        assert not any(requirement.startswith(removed) for requirement in dependencies)

    ignored = set(Path(".gitignore").read_text(encoding="utf-8").splitlines())
    assert {".env", ".env.*"} <= ignored


def test_cli_commands_work_without_runtime_or_compiler_wrappers(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert cli.main(["--help"]) == 0
    assert "check" in capsys.readouterr().out

    assert cli.main(["--version"]) == 0
    assert capsys.readouterr().out.startswith("pietto ")

    path = _write(tmp_path, "valid.pietto", SOURCE)
    assert cli.main(["check", str(path)]) == 0
    assert capsys.readouterr().out == f"OK: {path}\n"

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 0
    emitted = capsys.readouterr()
    assert (
        '-- user_emails\nSELECT\n    "email" AS "email"\nFROM "users";\n' == emitted.out
    )
    assert emitted.err == ""

    source = inspect.getsource(cli).lower()
    assert not hasattr(cli, "compile_to_ir")
    assert not hasattr(cli, "compile_to_sql")
    assert not hasattr(sql_api, "compile_to_sql")
    for forbidden in (
        "import psycopg",
        "import sqlalchemy",
        "subprocess",
        "socket",
        ".connect(",
        ".execute(",
        "schema introspection",
        "connector execution",
    ):
        assert forbidden not in source


def _emit(input_path: Path, output_path: Path) -> int:
    return cli.main(
        [
            "emit-sql",
            str(input_path),
            "--dialect",
            "postgres",
            "--output",
            str(output_path),
        ]
    )


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path

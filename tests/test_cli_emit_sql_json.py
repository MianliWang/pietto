from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

import pietto.cli as cli

SOURCE = (
    "shape User:\n"
    "    id: UUID\n"
    "    email: Text\n"
    "    active: Bool\n"
    'source users: User = postgres.table("users")\n'
)
# PostgreSQL cannot emit a MySQL source's relation (PIE-B1000).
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
RELATION = (
    SOURCE + "table active_users:\n"
    "    from users\n"
    "    where active == True\n"
    "    select:\n"
    "        id\n"
    "        email\n"
)
_EMIT_KEYS = {
    "schema_version",
    "command",
    "ok",
    "path",
    "dialect",
    "diagnostics",
    "cli_errors",
    "artifacts",
    "output",
}


def test_emit_sql_json_valid_file_returns_one_document(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "active_users.pietto", RELATION)

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format",
                "json",
            ]
        )
        == 0
    )

    captured = capsys.readouterr()
    result = _parse_json_document(captured.out, captured.err)
    assert set(result) == _EMIT_KEYS
    assert result["schema_version"] == 1
    assert result["command"] == "emit-sql"
    assert result["ok"] is True
    assert result["path"] == str(path)
    assert result["dialect"] == "postgres"
    assert result["diagnostics"] == []
    assert result["cli_errors"] == []
    assert result["output"] is None
    assert "version" not in result
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert artifacts == [
        {
            "kind": "relation",
            "name": "active_users",
            "sql": (
                "SELECT\n"
                '    "id" AS "id",\n'
                '    "email" AS "email"\n'
                'FROM "users"\n'
                'WHERE "active" = TRUE'
            ),
        }
    ]
    assert set(artifacts[0]) == {"kind", "name", "sql"}


def test_emit_sql_json_equals_form_preserves_artifact_order(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "relations.pietto",
        SOURCE + "table first:\n"
        "    from users\n"
        "    select:\n"
        "        email\n"
        "query second:\n"
        "    from first\n"
        "    select:\n"
        "        email\n",
    )

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format=json",
            ]
        )
        == 0
    )

    result = _read_json_document(capsys)
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert [artifact["name"] for artifact in artifacts] == ["first", "second"]


def test_emit_sql_json_warning_is_successful_and_preserved(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "warning.pietto",
        "shape User:\n"
        "    email: Text\n"
        'source users: User = postgres.table("users")\n'
        'source raw = postgres.table("raw")\n'
        "table user_emails:\n"
        "    from users\n"
        "    select:\n"
        "        email\n",
    )

    assert _emit_json(path) == 0
    result = _read_json_document(capsys)

    assert result["ok"] is True
    diagnostics = cast(list[dict[str, object]], result["diagnostics"])
    assert [diagnostic["severity"] for diagnostic in diagnostics] == ["warning"]
    assert [diagnostic["code"] for diagnostic in diagnostics] == ["PIE-S2303"]
    assert cast(list[object], result["artifacts"])


@pytest.mark.parametrize(
    ("name", "source", "expected_code"),
    [
        ("parser.pietto", "shape User {\n", "PIE-P1005"),
        (
            "semantic.pietto",
            "shape User:\n    email: MissingType\n",
            "PIE-S2002",
        ),
    ],
)
def test_emit_sql_json_frontend_errors_return_one(
    name: str,
    source: str,
    expected_code: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, name, source)

    assert _emit_json(path) == 1
    result = _read_json_document(capsys)

    assert result["ok"] is False
    assert expected_code in [
        diagnostic["code"]
        for diagnostic in cast(list[dict[str, object]], result["diagnostics"])
    ]
    assert result["cli_errors"] == []
    assert result["artifacts"] == []


def test_emit_sql_json_ir_error_stops_before_backend(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "ir-error.pietto", IR_ERROR)

    assert _emit_json(path) == 1
    result = _read_json_document(capsys)

    assert result["ok"] is False
    diagnostics = cast(list[dict[str, object]], result["diagnostics"])
    assert [item["code"] for item in diagnostics] == ["PIE-S2303", "PIE-I1000"]
    assert result["artifacts"] == []


def test_emit_sql_json_preserves_backend_artifacts_with_diagnostics(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    supported = "".join(
        f"table {name}:\n    from users\n    select:\n        id\n"
        for name in ("first", "second")
    )
    path = _write(tmp_path, "mixed-result.pietto", SOURCE + supported + MYSQL_ONLY)

    assert _emit_json(path) == 1
    result = _read_json_document(capsys)

    assert result["ok"] is False
    serialized = cast(list[dict[str, object]], result["artifacts"])
    assert [artifact["name"] for artifact in serialized] == ["first", "second"]
    assert cast(list[dict[str, object]], result["diagnostics"])[0]["code"] == (
        "PIE-B1000"
    )


def test_emit_sql_json_missing_file_returns_file_read_error(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = tmp_path / "missing.pietto"

    assert _emit_json(path) == 2
    result = _read_json_document(capsys)

    assert result["ok"] is False
    assert result["diagnostics"] == []
    error = cast(list[dict[str, object]], result["cli_errors"])[0]
    assert error["kind"] == "file_read"
    assert error["path"] == str(path)


def test_emit_sql_json_unsupported_dialect_is_structured_and_preserved(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # A parser error would exit 1: the dialect is refused before parsing.
    path = _write(tmp_path, "valid.pietto", "shape User {\n")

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
    result = _read_json_document(capsys)

    assert result["ok"] is False
    assert result["path"] == str(path)
    assert result["dialect"] == "oracle"
    error = cast(list[dict[str, object]], result["cli_errors"])[0]
    assert error["kind"] == "unsupported_dialect"
    assert error["path"] is None


@pytest.mark.parametrize(
    ("arguments", "expected_path", "expected_dialect"),
    [
        (["emit-sql", "--format=json"], None, None),
        (["emit-sql", "input.pietto", "--format", "json"], "input.pietto", None),
        (
            [
                "emit-sql",
                "input.pietto",
                "--dialect",
                "postgres",
                "--unknown",
                "--format=json",
            ],
            None,
            None,
        ),
    ],
)
def test_emit_sql_json_usage_errors_are_structured(
    arguments: list[str],
    expected_path: str | None,
    expected_dialect: str | None,
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert cli.main(arguments) == 2
    result = _read_json_document(capsys)

    assert result["ok"] is False
    assert result["path"] == expected_path
    assert result["dialect"] == expected_dialect
    assert result["diagnostics"] == []
    assert result["artifacts"] == []
    assert cast(list[dict[str, object]], result["cli_errors"])[0]["kind"] == ("usage")


def test_emit_sql_invalid_format_remains_plain_argparse_error(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "valid.pietto", SOURCE)

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format",
                "yaml",
            ]
        )
        == 2
    )

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "invalid choice: 'yaml'" in captured.err


@pytest.mark.parametrize(
    ("formats", "selected"),
    [
        (["--format", "json", "--format", "text"], "text"),
        (["--format=json", "--format=text"], "text"),
        (["--format", "text", "--format", "json"], "json"),
        (["--format", "json", "--format", "yaml"], None),
        (["--format", "yaml", "--format", "json"], None),
        (["--form", "json"], "json"),
        (["--form=json"], "json"),
        (["--format", "json", "--form", "text"], "text"),
        (["--format", "json", "--form", "yaml"], None),
    ],
)
def test_emit_sql_last_valid_format_wins(
    formats: list[str],
    selected: str | None,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "active_users.pietto", RELATION)

    exit_code = cli.main(["emit-sql", str(path), "--dialect", "postgres", *formats])

    captured = capsys.readouterr()
    if selected is None:
        assert (exit_code, captured.out) == (2, "")
        assert "invalid choice: 'yaml'" in captured.err
    elif selected == "json":
        assert (exit_code, captured.err) == (0, "")
        assert json.loads(captured.out)["artifacts"][0]["name"] == "active_users"
    else:
        assert (exit_code, captured.err) == (0, "")
        assert captured.out.startswith("-- active_users\nSELECT\n")


@pytest.mark.parametrize(
    ("formats", "plain_error"),
    [
        (["--form", "json", "--bogus"], None),
        (["--fo=json", "--check-mode", "bogus"], None),
        (["--format", "json", "--form", "text", "--bogus"], "unrecognized arguments"),
        (["--format", "json", "--format"], "expected one argument"),
    ],
)
def test_emit_sql_usage_errors_follow_the_resolved_format(
    formats: list[str],
    plain_error: str | None,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "active_users.pietto", RELATION)

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres", *formats]) == 2

    captured = capsys.readouterr()
    if plain_error is None:
        assert captured.err == ""
        assert json.loads(captured.out)["cli_errors"][0]["kind"] == "usage"
    else:
        assert captured.out == ""
        assert plain_error in captured.err


def test_double_dash_bounds_emit_sql_format_selection(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "active_users.pietto", RELATION)
    monkeypatch.chdir(tmp_path)

    assert (
        cli.main(
            ["--", "emit-sql", path.name, "--dialect", "postgres", "--form", "json"]
        )
        == 0
    )
    result = json.loads(capsys.readouterr().out)
    assert result["path"] == path.name
    assert result["artifacts"][0]["name"] == "active_users"

    assert cli.main(["emit-sql", "--dialect", "postgres", "--", "--format=json"]) == 2
    assert capsys.readouterr() == (
        "",
        "--format=json: error: No such file or directory (errno 2)\n",
    )


def test_emit_sql_text_modes_and_output_remain_unchanged(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "active_users.pietto", RELATION)
    expected = (
        "-- active_users\n"
        "SELECT\n"
        '    "id" AS "id",\n'
        '    "email" AS "email"\n'
        'FROM "users"\n'
        'WHERE "active" = TRUE;\n'
    )

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 0
    default = capsys.readouterr()
    assert default.out == expected
    assert default.err == ""

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format",
                "text",
            ]
        )
        == 0
    )
    explicit = capsys.readouterr()
    assert explicit.out == expected
    assert explicit.err == ""

    output = tmp_path / "out.sql"
    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format",
                "text",
                "--output",
                str(output),
            ]
        )
        == 0
    )
    written = capsys.readouterr()
    assert written.out == ""
    assert written.err == ""
    assert output.read_text(encoding="utf-8") == expected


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
def test_emit_sql_json_containment_failures_have_no_traceback(
    name: str,
    source: str,
    expected_code: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, name, source)

    assert _emit_json(path) == 1
    captured = capsys.readouterr()
    result = _parse_json_document(captured.out, captured.err)

    assert "Traceback" not in captured.out
    diagnostics = cast(list[dict[str, object]], result["diagnostics"])
    assert diagnostics[0]["code"] == expected_code


def test_emit_sql_json_parser_error_stops_all_later_stages(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "parser-error.pietto", "shape User {\n")

    assert _emit_json(path) == 1
    assert _read_json_document(capsys)["ok"] is False


def test_emit_sql_json_semantic_error_stops_ir_and_backend(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "semantic-error.pietto",
        "shape User:\n    email: MissingType\n",
    )

    assert _emit_json(path) == 1
    assert _read_json_document(capsys)["ok"] is False


def _emit_json(path: Path) -> int:
    return cli.main(
        [
            "emit-sql",
            str(path),
            "--dialect",
            "postgres",
            "--format=json",
        ]
    )


def _read_json_document(
    capsys: pytest.CaptureFixture[str],
) -> dict[str, object]:
    captured = capsys.readouterr()
    return _parse_json_document(captured.out, captured.err)


def _parse_json_document(stdout: str, stderr: str) -> dict[str, object]:
    assert stderr == ""
    assert stdout.startswith("{")
    assert stdout.endswith("}\n")
    assert not stdout.endswith("\n\n")
    result = json.loads(stdout)
    assert isinstance(result, dict)
    return cast(dict[str, object], result)


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path


OUTPUT_LIMIT = 64 * 1024 * 1024


def _fan_out(target: str, readers: int) -> str:
    """A relation of 6,000 columns and `readers` queries that each read it:
    every query's SQL repeats the relation's."""
    columns = "".join(f"        c{i} = id + {i}\n" for i in range(6000))
    head = (
        "shape T:\n    id: Int\n"
        f'source t: T = {target}.table("t")\n'
        "table wide:\n    from t\n    select:\n" + columns
    )
    return head + "".join(
        f"query q{k}:\n    from wide\n    select c0\n" for k in range(readers)
    )


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_emit_sql_refuses_sql_past_the_output_limit(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """The SQL of all artifacts together holds at most 64 MiB. The relation
    that passes the limit is refused with PIE-B1000, no artifact is returned
    and an existing output file keeps its bytes, in JSON and in text."""

    def emit(readers: int, *options: str) -> tuple[int, Path]:
        path = _write(tmp_path, "fan.pietto", _fan_out(target, readers))
        return cli.main(["emit-sql", str(path), "--dialect", target, *options]), path

    code, _ = emit(2, "--format=json")
    small = _read_json_document(capsys)
    assert code == 0
    wide, reader, other = (
        len(cast(str, artifact["sql"]).encode())
        for artifact in cast(list[dict[str, object]], small["artifacts"])
    )
    assert reader == other
    # This many readers still fit beside `wide`; the next one passes the limit.
    fitting = (OUTPUT_LIMIT - wide) // reader
    output = tmp_path / "out.sql"
    output.write_text("kept\n", encoding="utf-8")
    backend = {"postgres": "PostgreSQL", "mysql": "MySQL"}[target]
    message = (
        f"{backend} SQL emission refuses RelationIR: q{fitting}. Emitted SQL "
        "exceeds the 64 MiB output limit; split the file so that it emits less SQL"
    )

    code, path = emit(fitting + 2, "--format=json", "--output", str(output))
    refused = _read_json_document(capsys)
    assert code == 1
    assert refused["ok"] is False
    assert refused["artifacts"] == [] and refused["cli_errors"] == []
    assert refused["output"] == {"path": str(output), "written": False}
    assert output.read_text(encoding="utf-8") == "kept\n"
    [diagnostic] = cast(list[dict[str, object]], refused["diagnostics"])
    assert (diagnostic["code"], diagnostic["severity"]) == ("PIE-B1000", "error")
    assert diagnostic["message"] == message
    line = path.read_text(encoding="utf-8").splitlines().index(f"query q{fitting}:")
    assert cast(dict[str, object], diagnostic["location"])["line"] == line + 1

    assert cli.main(["emit-sql", str(path), "--dialect", target]) == 1
    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == f"{path}:{line + 1}:1 PIE-B1000 error: {message}\n"


@pytest.mark.parametrize(
    ("target", "call", "levels"),
    [
        ("postgres", 'lpad({}, 9, "x")', 16),
        ("mysql", '("x" if contains("ab", {}) else name)', 22),
        ("mysql", '("x" if starts_with("ab", {}) else name)', 22),
    ],
)
def test_emit_sql_stops_at_an_expression_past_the_output_limit(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    target: str,
    call: str,
    levels: int,
) -> None:
    """These calls write an operand two or three times, so nested ones grow with a
    power of their depth: the writing stops at the limit and not when the memory ends."""
    lets = "".join(
        f"    let v{n + 1} = {call.format(f'v{n}')}\n" for n in range(levels)
    )
    path = _write(
        tmp_path,
        "nested.pietto",
        "shape Row:\n    id: Int\n    name: Text\n\n"
        f'source rows: Row = {target}.table("rows")\n\n'
        f"query q:\n    from rows\n    let v0 = name\n{lets}    select id, v{levels}\n",
    )
    assert cli.main(["emit-sql", str(path), "--dialect", target]) == 1
    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err.endswith(
        "One expression exceeds the 64 MiB output limit, as nested calls repeat "
        "their operands; compute a part of it in another table\n"
    )

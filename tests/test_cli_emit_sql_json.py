from __future__ import annotations

import json
import subprocess
import sys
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


CHECKED = (
    "enum State: open, shut\n"
    "shape Item:\n"
    "    id: Int | None\n"
    "    state: State | None\n"
    "    item_key = unique(id)\n"
    "    known = check(id > 0)\n"
    'source items: Item = {connector}("items")\n'
    "relationship Same(a: Item, b: Item):\n"
    "    a.id == b.id\n"
    "check paired:\n"
    "    from items\n"
    "    ensure any(Same(items, i) for i in items)\n"
    "check some:\n"
    "    from items\n"
    "    ensure count() > 0\n"
)


def _checks(path: Path, *options: str) -> int:
    return cli.main(
        ["emit-sql", str(path), "--kind", "check", "--format", "json", *options]
    )


def test_kind_check_returns_the_check_emission_document(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A document of its own: each rule with what it is about and its two statements."""
    path = _write(tmp_path, "items.pietto", CHECKED.format(connector="postgres.table"))

    assert _checks(path, "--dialect", "postgres") == 0
    document = _read_json_document(capsys)
    assert list(document) == [
        "format",
        "mode",
        "dialect",
        "owner",
        "checks",
        "diagnostics",
        "output",
    ]
    checks = cast(list[dict[str, object]], document.pop("checks"))
    assert document == {
        "format": "pietto.check-emission.v1",
        "mode": "file",
        "dialect": "postgres",
        "owner": {"module": str(path), "kind": "check", "name": None},
        "diagnostics": [],
        "output": None,
    }
    items = {"namespace": None, "name": "items"}
    facts = [
        ("items.state.enum.State", "enum", None, ["state"]),
        ("items.item_key", "unique", None, ["id"]),
        ("items.known", "shape_check", None, []),
        ("paired", "check", "references", ["id"]),
        ("some", "check", "query", []),
    ]
    assert [
        {key: value for key, value in check.items() if "sql" not in key}
        for check in checks
    ] == [
        {
            "name": name,
            "kind": kind,
            "form": form,
            "source": "items",
            "relation": items,
            "fields": fields,
            "roles": [],
        }
        for name, kind, form, fields in facts
    ]
    # The text output holds the same statements.
    assert (
        cli.main(["emit-sql", str(path), "--kind", "check", "--dialect", "postgres"])
        == 0
    )
    text = "\n".join(
        f"-- {check['kind']} {check['name']}\n{check['sql']};\n\n"
        f"-- {check['kind']} {check['name']} rows\n{check['rows_sql']};\n"
        for check in checks
    )
    assert capsys.readouterr() == (text, "")

    output = tmp_path / "items.sql"
    selected = ["--name", "items.known", "--output", str(output)]
    assert _checks(path, "--dialect", "postgres", *selected) == 0
    document = _read_json_document(capsys)
    assert document["owner"] == {
        "module": str(path),
        "kind": "check",
        "name": "items.known",
    }
    assert document["checks"] == [checks[2]]
    assert document["output"] == {"path": str(output), "written": True}
    assert output.read_text(encoding="utf-8") in text


def test_a_failed_check_emission_returns_the_emit_sql_result(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The envelope of every failure, with the statements of the rules that the target states."""
    path = _write(tmp_path, "items.pietto", CHECKED.format(connector="mysql.table"))

    assert _checks(path, "--dialect", "postgres") == 1
    result = _read_json_document(capsys)
    assert set(result) == _EMIT_KEYS
    assert (result["ok"], result["artifacts"]) == (False, [])

    path.write_text(
        CHECKED.format(connector="sqlite.table") + "check typical:\n    from items\n"
        "    ensure median(id) == 1\n",
        encoding="utf-8",
    )
    assert _checks(path, "--dialect", "sqlite") == 1
    result = _read_json_document(capsys)
    assert set(result) == _EMIT_KEYS
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert [(item["name"], item["kind"]) for item in artifacts][-2:] == [
        ("some", "check"),
        ("some", "check_rows"),
    ]
    messages = [
        item["message"] for item in cast(list[dict[str, object]], result["diagnostics"])
    ]
    assert messages == [
        "SQLite SQL emission refuses check rule typical. "
        "SQLite single-file SQL has no aggregate median yet"
    ]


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


def _rows(target: str) -> str:
    return (
        "shape Row:\n    id: Int\n    name: Text\n    size: Float\n    by_id = unique(id)\n\n"
        f'source rows: Row = {target}.table("rows")\n\n'
    )


def _nested(first: str, call: str, levels: int) -> str:
    """The row lets `v1` to `v<levels>`, each `call` over the one before."""
    values = [first, *(call.format(f"v{n}") for n in range(levels))]
    return "    from rows\n" + "".join(
        f"    let v{n} = {value}\n" for n, value in enumerate(values)
    )


def _many(count: int, text: str, between: str = "") -> str:
    return between.join(text.format(n=n) for n in range(count))


_LPAD = 'lpad({}, 9, "x")'
_STARTS = '("x" if starts_with("ab", {}) else name)'
_TWICE = "{0} / {0}"
_REPEATED = (
    "One expression exceeds the 64 MiB output limit, as nested calls repeat "
    "their operands; compute a part of it in another table\n"
)
_CHECKED = (
    "One expression exceeds the 64 MiB output limit, as each checked operation "
    "repeats its operands; write a shorter expression\n"
)
_WHOLE = (
    "Emitted SQL exceeds the 64 MiB output limit; split the file so that it "
    "emits less SQL\n"
)


@pytest.mark.parametrize(
    ("target", "first", "call", "levels", "reason"),
    [
        ("postgres", "name", _LPAD, 16, _REPEATED),
        ("mysql", "name", _STARTS, 22, _REPEATED),
        ("sqlite", "Float(id)", _TWICE, 15, _CHECKED),
    ],
)
def test_emit_sql_stops_at_an_expression_past_the_output_limit(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    target: str,
    first: str,
    call: str,
    levels: int,
    reason: str,
) -> None:
    """These write an operand two or three times, so nested ones grow with a power of
    their depth: the writing stops at the limit and not when the memory ends."""
    text = f"query q:\n{_nested(first, call, levels)}    select id, v{levels}\n"
    path = _write(tmp_path, "nested.pietto", _rows(target) + text)
    assert cli.main(["emit-sql", str(path), "--dialect", target]) == 1
    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err.endswith(reason)


# The lets of a value of some MiB of SQL, its name, and how many of them take 700 MiB.
_LONG = {
    "postgres": (_nested("name", _LPAD, 10), "v10", 400),
    "mysql": (_nested("name", _STARTS, 14), "v14", 400),
    "sqlite": (_nested("Float(id)", "{} * v0", 150), "v150", 200),
}


@pytest.mark.skipif(sys.platform != "linux", reason="reads VmHWM of /proc")
@pytest.mark.parametrize("target", _LONG)
@pytest.mark.parametrize("shape", ["columns", "operands"])
def test_emit_sql_stops_at_values_past_the_output_limit_together(
    tmp_path: Path, target: str, shape: str
) -> None:
    """Each is below the limit: the writing stops at the one that passes it."""
    lets, value, count = _LONG[target]
    reason = _WHOLE
    if shape == "columns":
        selected = _many(count, f"c{{n}} = {value}", ", ")
    else:
        selected = f"c = coalesce({_many(count, value, ', ')})"
        reason = _CHECKED if target == "sqlite" else _REPEATED
    text = f"query q:\n{lets}    select {selected}\n"
    _refused_in_little_memory(tmp_path, target, text, reason)


@pytest.mark.skipif(sys.platform != "linux", reason="reads VmHWM of /proc")
@pytest.mark.parametrize(("target", "count"), [("postgres", 150), ("mysql", 120)])
@pytest.mark.parametrize(
    "clause",
    [
        *("windows", "totals", "partition", "window order", "qualify order"),
        *("tables", "group"),
    ],
)
def test_emit_sql_stops_at_a_clause_past_the_output_limit(
    tmp_path: Path, target: str, count: int, clause: str
) -> None:
    lets, value, _ = _LONG[target]
    lets += f"    let k = (1 if {value} == name else 0)\n"
    keys = lets + _many(count, "    let k{n} = k + {n}\n")
    listed = _many(count, "k{n}", ", ")
    named = "    select:\n        c = count(id) window w\n"
    query = {
        "windows": lets
        + _many(count, "    let w{n} = window(partition by k order by id)\n")
        + "    select:\n"
        + _many(count, "        c{n} = count(id) window w{n}\n"),
        # MySQL declares the window of a Float total, which reads it twice.
        "totals": keys
        + "    select:\n"
        + _many(count, "        c{n} = sum(size) window(partition by k{n})\n"),
        "partition": f"{keys}    let w = window(partition by {listed})\n{named}",
        "window order": f"{keys}    let w = window(order by {listed})\n{named}",
        "qualify order": f"{keys}    select:\n        id\n"
        "        c = row_number() window(order by id)\n    qualify c > 0\n"
        f"    order by {listed}\n",
        "group": f"{keys}    group by {listed}\n    select:\n        c = count()\n",
        # The query reads tables that the file writes after it, each through the last.
        "tables": "    from p1\n    select id\n\n"
        + "".join(
            f"table p{n}:\n{lets.replace('rows', f'p{n + 1}' if n < 30 else 'rows')}"
            f"    select id, name, {_many(6, 'c{n} = k', ', ')}\n\n"
            for n in range(1, 31)
        ),
    }[clause]
    # MySQL's windows of the totals alone take 180 MiB, over 140 for the rest.
    most = 250 if clause == "totals" else 600
    _refused_in_little_memory(tmp_path, target, f"query q:\n{query}", _WHOLE, most)


@pytest.mark.skipif(sys.platform != "linux", reason="reads VmHWM of /proc")
def test_emit_sql_stops_at_join_conditions_past_the_output_limit_together(
    tmp_path: Path,
) -> None:
    key = "rows.name"
    for _ in range(10):
        key = _LPAD.format(key)
    joins = _many(
        150,
        f"    let j{{n}} = rows\n    left join j{{n}} on j{{n}}.name == {key}\n",
    )
    query = f"query q:\n    from rows\n{joins}    select name = rows.name\n"
    _refused_in_little_memory(tmp_path, "postgres", query, _WHOLE)


@pytest.mark.skipif(sys.platform != "linux", reason="reads VmHWM of /proc")
@pytest.mark.parametrize("shape", ["full joins", "copied tables"])
def test_emit_sql_stops_at_mysql_relations_written_again_past_the_output_limit(
    tmp_path: Path, shape: str
) -> None:
    """MySQL has no FULL JOIN, so each writes the relations before it twice, and a CTE
    that ranks rows is written again for its second reader, with all that it reads."""
    if shape == "full joins":
        value = "rows.name"
        for _ in range(14):
            value = _STARTS.format(value).replace("else name", "else rows.name")
        query = (
            f"    from rows\n    let a = rows\n    left join a on a.name != {value}\n"
            + _many(
                8, "    let j{n} = rows\n    full join j{n} on j{n}.id == rows.id\n"
            )
            + "    select id = rows.id\n"
        )
    else:
        lets = _nested("name", _STARTS, 12)
        query = (
            "    from p1\n    let b = p1\n    inner join b on b.id == p1.id\n"
            "    select id = b.id\n\n"
        ) + "".join(
            f"table p{n}:\n{lets.replace('rows', f'p{n + 1}' if n < 60 else 'rows')}"
            f"    select:\n        id\n        name\n        k = v12\n"
            f"        r{n} = rank() window(order by id)\n    qualify r{n} > 0\n\n"
            for n in range(1, 61)
        )
    _refused_in_little_memory(tmp_path, "mysql", f"query q:\n{query}", _WHOLE)


@pytest.mark.skipif(sys.platform != "linux", reason="reads VmHWM of /proc")
@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_emit_sql_keeps_one_text_of_a_long_constant(
    tmp_path: Path, target: str
) -> None:
    """400 reads of a constant of a million characters are 400 MB of SQL and one text."""
    text = f'long: Text = "{"y" * 1_000_000}"\n\nquery q:\n    from rows\n    select:\n'
    text += _many(400, "        c{n} = long\n")
    _refused_in_little_memory(tmp_path, target, text, _WHOLE, 300)


def _refused_in_little_memory(
    tmp_path: Path, target: str, text: str, reason: str, most: int = 600
) -> None:
    path = _write(tmp_path, "wide.pietto", _rows(target) + text)
    script = (
        "import resource as r, sys\n"
        "r.setrlimit(r.RLIMIT_AS, (4 << 30, 4 << 30))\n"
        "from pietto.cli import main\n"
        "code = main(sys.argv[1:])\n"
        # Not ru_maxrss, which starts at the peak of the process that ran this one.
        "peak = open('/proc/self/status').read().split('VmHWM:')[1].split()[0]\n"
        "print(int(peak) >> 10)\n"
        "sys.exit(code)\n"
    )
    held = subprocess.run(
        [sys.executable, "-c", script, "emit-sql", str(path), "--dialect", target],
        capture_output=True,
        text=True,
    )
    assert held.returncode == 1, held.stderr
    assert held.stderr.endswith(reason), held.stderr
    assert int(held.stdout) < most  # MiB; the whole relation takes more than that


# Runs the command and prints its exit code and the most memory it held, in KiB.
_PEAK = """import sys
from pietto import cli
code = cli.main(sys.argv[1:])
with open("/proc/self/status") as status:
    print(code, *[line.split()[1] for line in status if line.startswith("VmHWM")])
"""


def _parts(count: int, item: str, joint: str = "") -> str:
    return joint.join(item.replace("#", str(n)) for n in range(count))


def _long_parts(target: str, form: str) -> str:
    """The body of a query with many parts of 1 to 20 MiB of SQL each."""
    count, levels, call = {
        "postgres": (60, 11, 'lpad({}, 9, "x")'),
        "mysql": (30, 16, '("x" if starts_with("ab", {}) else t.s)'),
        "sqlite": (60, 1, "{}" + " * t.f" * 300),
    }[target]
    field = "t.f" if target == "sqlite" else "t.s"
    lets = f"    let v0 = {field}\n" + "".join(
        f"    let v{n + 1} = {call.format(f'v{n}')}\n" for n in range(levels)
    )
    value = f"v{levels}"
    values = _parts(count, value, ", ")
    read = f"    from t\n{lets}"
    if form == "outputs":
        return read + "    select:\n" + _parts(count, f"        x# = {value}\n")
    if form == "options":
        return read + f"    where {field} in ({values})\n    select t.id\n"
    if form == "arguments":
        return read + f"    select x = coalesce({values})\n"
    if form in ("partition by", "order by"):
        # A computed Text key has no MySQL SQL.
        key = _parts(count, f"len({value})", ", ") if target == "mysql" else values
        return read + f"    select x = sum(t.f) window({form} {key})\n"
    if form == "named windows":
        read += "    let w = window(partition by v1 order by t.id)\n"
        return (
            read + "    select:\n" + _parts(count, "        x# = sum(t.f) window w\n")
        )
    if form == "declared windows":
        read += _parts(count, f"    let w# = window(partition by len({value}) + #)\n")
        return (
            read + "    select:\n" + _parts(count, "        x# = count() window w#\n")
        )
    if form == "distinct windows":
        window = f"window(partition by len({value}) + #)"
        return read + "    select:\n" + _parts(60, f"        x# = sum(t.f) {window}\n")
    if form == "outputs of a join":
        read = f"    let j = t\n    from t\n    left join j on j.id == t.id\n{lets}"
        return read + "    select:\n" + _parts(60, f"        x# = len({value}) + #\n")
    if form == "order of rows":
        return read + f"    select t.id\n    order by {values}\n"
    if form == "joins":
        nested = "t.s"
        for _ in range(levels):
            nested = call.format(nested)
        return (
            _parts(count, "    let j# = t\n")
            + "    from t\n"
            + _parts(count, f'    left join j# on j#.id == t.id and {nested} != "q"\n')
            + "    select t.id\n"
        )
    assert form == "tables"
    tables = "".join(
        f"\ntable a{n}:\n    from {f'a{n - 1}' if n else 't'}\n"
        + lets.replace("t.s", "s")
        + f"    select id, s, x = {value}\n"
        for n in range(count)
    )
    return f"    from a{count - 1}\n    select id\n{tables}"


@pytest.mark.skipif(sys.platform != "linux", reason="/proc/self/status is Linux's")
@pytest.mark.parametrize(
    ("target", "form"),
    [
        *(
            (target, form)
            for target in ("postgres", "mysql", "sqlite")
            for form in ("outputs", "options", "arguments", "partition by", "order by")
        ),
        ("sqlite", "named windows"),
        *(
            (target, form)
            for target in ("postgres", "mysql")
            for form in ("declared windows", "order of rows", "joins", "tables")
        ),
        ("mysql", "distinct windows"),
        ("mysql", "outputs of a join"),
    ],
)
def test_emit_sql_stops_at_parts_that_pass_the_output_limit_together(
    tmp_path: Path, target: str, form: str
) -> None:
    """Each part of these statements is within the limit alone. Thirty to sixty of them
    took 0.5 to 4 GiB, and more of them all the memory, before their file was refused."""
    path = _write(
        tmp_path,
        "parts.pietto",
        "shape Row:\n    id: Int\n    s: Text\n    f: Float\n\n"
        f'source t: Row = {target}.table("t")\n\n'
        f"query q:\n{_long_parts(target, form)}",
    )
    command = ["emit-sql", str(path), "--dialect", target]
    done = subprocess.run(
        [sys.executable, "-c", _PEAK, *command], capture_output=True, text=True
    )
    assert "exceeds the 64 MiB output limit" in done.stderr
    code, peak = map(int, done.stdout.split())
    assert code == 1
    assert peak < 384 * 1024


@pytest.mark.parametrize(
    ("target", "first", "call", "levels", "count", "last"),
    [
        ("postgres", "name", _LPAD, 11, 150, f"{'x' * 64} = id"),
        ("mysql", "name", _LPAD, 11, 300, "last = Float(id) % 2.0"),
        ("sqlite", "Float(id)", _TWICE, 10, 150, "last = id / id"),
    ],
)
def test_emit_sql_stops_at_a_file_past_the_output_limit(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    target: str,
    first: str,
    call: str,
    levels: int,
    count: int,
    last: str,
) -> None:
    """Each output is far below the limit and all of them are far above it. The last one is
    refused on its target: a writer that had not stopped before would name it instead."""
    outputs = _many(count, f"        c{{n}} = v{levels}\n")
    text = f"query q:\n{_nested(first, call, levels)}    select:\n{outputs}        {last}\n"
    path = _write(tmp_path, "wide.pietto", _rows(target) + text)
    assert cli.main(["emit-sql", str(path), "--dialect", target]) == 1
    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err.endswith(f"SQL emission refuses RelationIR: q. {_WHOLE}")


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_emit_sql_writes_a_rounded_float_up_to_the_output_limit(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """The round of a Float writes its operand five times: 60 MB of SQL is emitted."""
    text = "z" * 1_000_000
    reads = " and ".join(["long"] * 12)
    path = _write(
        tmp_path,
        "round.pietto",
        "shape Row:\n    id: Int\n    name: Text\n\n"
        f'source rows: Row = {target}.table("rows")\n\n'
        f'query q:\n    from rows\n    let long = name == "{text}"\n'
        f"    select r = round(Float(1.5) if {reads} else 0.5)\n",
    )
    output = tmp_path / "out.sql"
    argv = ["emit-sql", str(path), "--dialect", target, "--output", str(output)]
    assert cli.main(argv) == 0, capsys.readouterr()
    sql = output.read_text(encoding="utf-8")
    assert (sql.count(text), len(sql) < OUTPUT_LIMIT) == (60, True)


@pytest.mark.skipif(sys.platform != "linux", reason="reads /proc")
@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_emit_sql_refuses_a_rounded_float_before_it_is_written(
    tmp_path: Path, target: str
) -> None:
    """The operand is 50 MB, so the five copies of it alone would be 250 MB."""
    reads = " and ".join(["long"] * 50)
    path = _write(
        tmp_path,
        "round.pietto",
        "shape Row:\n    id: Int\n    name: Text\n\n"
        f'source rows: Row = {target}.table("rows")\n\n'
        f'query q:\n    from rows\n    let long = name == "{"z" * 1_000_000}"\n'
        f"    select r = round(Float(1.5) if {reads} else 0.5)\n",
    )
    code = (
        "import sys\n"
        "from pietto.cli import main\n"
        "print(main(['emit-sql', *sys.argv[1:]]))\n"
        "print(open('/proc/self/status').read().split('VmHWM:')[1].split()[0])\n"
    )
    done = subprocess.run(
        [sys.executable, "-c", code, str(path), "--dialect", target],
        capture_output=True,
        text=True,
        check=True,
    )
    assert "One expression exceeds the 64 MiB output limit" in done.stderr
    status, peak = done.stdout.split()
    assert (status, int(peak) < 300 * 1024) == ("1", True)

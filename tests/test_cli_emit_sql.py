from __future__ import annotations

import json
from pathlib import Path

import pytest

from _pietto_cli_public import EMIT_USAGE, invalid_kind
import pietto.cli as cli

SOURCE = (
    "shape User:\n"
    "    id: UUID\n"
    "    email: Text\n"
    "    active: Bool\n"
    'source users: User = postgres.table("users")\n'
)
MYSQL_ONLY = (
    'source orders: User = mysql.table("orders")\n'
    "table order_count:\n"
    "    from orders\n"
    "    select:\n"
    "        total = count()\n"
)
UNSUPPORTED = (
    "PostgreSQL SQL emission is not implemented for RelationIR: order_count. "
    "PostgreSQL relation emission requires postgres.table(Text)"
)

SQL_EXAMPLES = (
    (Path("examples/tables/active_users.pietto"), 1),
    # The query defines the table of its own file that it reads as a CTE.
    (Path("examples/queries/active_user_emails.pietto"), 3),
)


def test_emit_sql_valid_file_prints_postgres_sql(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "active_users.pietto",
        SOURCE + "table active_users:\n"
        "    from users\n"
        "    where active == True\n"
        "    select:\n"
        "        id\n"
        "        email\n",
    )

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 0

    captured = capsys.readouterr()
    assert captured.out == (
        "-- active_users\n"
        "SELECT\n"
        '    "id" AS "id",\n'
        '    "email" AS "email"\n'
        'FROM "users"\n'
        'WHERE "active" = TRUE;\n'
    )
    assert captured.err == ""


def test_emit_sql_preserves_multiple_artifact_order(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "relations.pietto",
        SOURCE + "table active_users:\n"
        "    from users\n"
        "    select:\n"
        "        email\n"
        "query active_user_emails:\n"
        "    from active_users\n"
        "    select:\n"
        "        email\n",
    )

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 0

    captured = capsys.readouterr()
    # Each statement is named and ends with `;`; the query defines the table of
    # its own file that it reads as a CTE.
    assert captured.out == (
        "-- active_users\n"
        'SELECT\n    "email" AS "email"\nFROM "users";\n'
        "\n"
        "-- active_user_emails\n"
        'WITH "active_users" AS (\n'
        'SELECT\n    "email" AS "email"\nFROM "users"\n'
        ")\n"
        'SELECT\n    "email" AS "email"\nFROM "active_users";\n'
    )
    assert captured.err == ""


def test_emit_sql_parser_error_stops_before_later_stages(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "syntax.pietto", "shape User {\n")

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "PIE-P1005 error:" in captured.err


def test_emit_sql_overly_long_integer_returns_parser_error_without_traceback(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "huge-integer.pietto",
        "type Huge = Int(max = " + "9" * 5000 + ")\n",
    )

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert f"{path}:1:23 PIE-P1000 error:" in captured.err
    assert "maximum supported length" in captured.err
    assert "Traceback" not in captured.err
    assert "ValueError" not in captured.err


def test_emit_sql_semantic_error_stops_before_ir(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "semantic.pietto",
        "shape User:\n    email: MissingType\n",
    )

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "PIE-S2002 error: Unknown type: MissingType" in captured.err


def test_emit_sql_rejects_comparison_between_type_families(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "mismatch.pietto",
        SOURCE + "table active_users:\n"
        "    from users\n"
        "    where active == 1\n"
        "    select:\n"
        "        id\n",
    )

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == (
        f"{path}:8:11 PIE-S2105 error: Invalid operands for operator ==: "
        "expected comparable operands, got Bool and Int; write the literal in the "
        "other operand's type\n"
    )


def test_emit_sql_deep_expression_stops_before_ir_without_traceback(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    expression = " + ".join(["1"] * 1200)
    path = _write(
        tmp_path,
        "deep-expression.pietto",
        f"derive total() -> Int:\n    return {expression}\n",
    )

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert f"{path}:1:1 PIE-S2006 error:" in captured.err
    assert "recursion limit" in captured.err
    assert "Traceback" not in captured.err
    assert "RecursionError" not in captured.err


def test_emit_sql_ir_error_stops_before_backend(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # Lowering a grouped window over a source without a shape fails closed.
    path = _write(
        tmp_path,
        "ir-error.pietto",
        'source items = postgres.table("shop.items")\n'
        "query q:\n"
        "    from items\n"
        "    group by kind\n"
        "    select:\n"
        "        kind\n"
        "        n = count()\n"
        "        r = rank() window(order by kind)\n",
    )

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err.splitlines()[1:] == [
        f"{path}:8:13 PIE-I1000 error: Missing semantic fact required for IR "
        "lowering: expression value type"
    ]


def test_emit_sql_backend_error_returns_one_and_stays_on_stderr(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "backend-error.pietto", SOURCE + MYSQL_ONLY)

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert f"{path}:7:1 PIE-B1000 error: {UNSUPPORTED}\n" == captured.err


def test_emit_sql_can_print_artifacts_and_backend_diagnostics_together(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "mixed-result.pietto",
        SOURCE
        + "table supported:\n    from users\n    select:\n        id\n"
        + MYSQL_ONLY,
    )

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 1

    captured = capsys.readouterr()
    assert captured.out == '-- supported\nSELECT\n    "id" AS "id"\nFROM "users";\n'
    assert captured.err == f"{path}:11:1 PIE-B1000 error: {UNSUPPORTED}\n"


def test_emit_sql_warning_does_not_prevent_later_stages(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "warning.pietto",
        "shape User:\n"
        "    email: Text\n"
        'source users: User = postgres.table("users")\n'
        # A source without a shape is a PIE-S2303 warning in the default mode.
        'source raw = postgres.table("raw")\n'
        "table user_emails:\n"
        "    from users\n"
        "    select:\n"
        "        email\n",
    )

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 0

    captured = capsys.readouterr()
    assert (
        '-- user_emails\nSELECT\n    "email" AS "email"\nFROM "users";\n'
        == captured.out
    )
    assert "PIE-S2303 warning:" in captured.err


def test_emit_sql_unsupported_dialect_is_usage_error(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "valid.pietto", "shape User {\n")

    assert cli.main(["emit-sql", str(path), "--dialect", "oracle"]) == 2

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "invalid choice: 'oracle'" in captured.err


def test_emit_sql_requires_explicit_dialect(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "valid.pietto", SOURCE)

    assert cli.main(["emit-sql", str(path)]) == 2

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "the following arguments are required: --dialect" in captured.err


def test_emit_sql_missing_file_returns_two(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = tmp_path / "missing.pietto"

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 2

    captured = capsys.readouterr()
    assert captured.out == ""
    assert str(path) in captured.err
    assert "No such file or directory" in captured.err


def test_check_still_does_not_build_ir_or_emit_sql(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # PostgreSQL cannot emit a MySQL source's relation; check never asks it to.
    path = _write(tmp_path, "valid-check.pietto", SOURCE + MYSQL_ONLY)

    assert cli.main(["check", str(path)]) == 0
    captured = capsys.readouterr()
    assert captured.out == f"OK: {path}\n"
    assert captured.err == ""


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_cli_rejects_malformed_dotted_table_name_before_sql(
    dialect: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = _write(
        tmp_path,
        "dotted.pietto",
        "shape Doc:\n    id: Int\n"
        f'source docs: Doc = {dialect}.table("a.b.c")\n'
        "table recent:\n    from docs\n    select:\n        id\n",
    )
    column = len(f"source docs: Doc = {dialect}.table(") + 1
    for argv in (
        ["check", str(source)],
        ["emit-sql", str(source), "--dialect", dialect],
        ["explain", str(source)],
    ):
        assert cli.main(argv) == 1
        captured = capsys.readouterr()
        assert captured.out == ""
        assert captured.err.startswith(f"{source}:3:{column} PIE-S2306 error: ")


@pytest.mark.parametrize(("path", "select_count"), SQL_EXAMPLES, ids=str)
def test_supported_committed_examples_emit_sql_to_stdout(
    path: Path,
    select_count: int,
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 0

    captured = capsys.readouterr()
    assert captured.out.count("SELECT\n") == select_count
    assert captured.out.endswith("\n")
    assert captured.err == ""


def test_committed_query_example_emits_ordered_sql_to_file(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = Path("examples/queries/active_user_emails.pietto")
    output = tmp_path / "active_user_emails.sql"

    assert (
        cli.main(
            [
                "emit-sql",
                str(source),
                "--dialect",
                "postgres",
                "--output",
                str(output),
            ]
        )
        == 0
    )

    captured = capsys.readouterr()
    sql = output.read_text(encoding="utf-8")
    assert captured.out == ""
    assert captured.err == ""
    assert sql.count("SELECT\n") == 3
    assert sql.index('FROM "public"."users"') < sql.index('FROM "active_users"')
    assert sql.startswith("-- active_users\nSELECT\n")
    assert ';\n\n-- active_user_emails\nWITH "active_users" AS (\nSELECT\n' in sql
    assert sql.endswith('FROM "active_users";\n')


CHECKS = (
    "shape User:\n"
    "    id: Int\n"
    "    user_key = unique(id)\n"
    'source users: User = postgres.table("users")\n'
    "query ids:\n"
    "    from users\n"
    "    select id\n"
)
KEY_SQL = """-- unique users.user_key
SELECT COUNT(*) AS "violations"
FROM (
SELECT
    "s"."id" AS "id",
    COUNT(*) AS "rows"
FROM "users" AS "s"
WHERE "s"."id" IS NOT NULL
GROUP BY
    "s"."id"
HAVING COUNT(*) > 1
) AS "d";

-- unique users.user_key rows
SELECT
    "s"."id" AS "id",
    COUNT(*) AS "rows"
FROM "users" AS "s"
WHERE "s"."id" IS NOT NULL
GROUP BY
    "s"."id"
HAVING COUNT(*) > 1;
"""


def test_kind_check_emits_the_data_rules_in_place_of_the_queries(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Both statements of each rule, or of the rule `--name` names, to stdout or a file."""
    path = _write(tmp_path, "users.pietto", CHECKS)
    emit = ["emit-sql", str(path), "--dialect", "postgres"]

    assert cli.main([*emit, "--kind", "check"]) == 0
    both = capsys.readouterr()
    assert both.err == ""
    absent = both.out.removesuffix(KEY_SQL)
    assert absent != both.out
    assert [line for line in absent.splitlines() if line.startswith("--")] == [
        "-- not_null users.id.not_null",
        "-- not_null users.id.not_null rows",
    ]

    output = tmp_path / "users.sql"
    named = [*emit, "--kind", "check", "--name", "users.user_key"]
    assert cli.main([*named, "--output", str(output)]) == 0
    assert capsys.readouterr() == ("", "")
    assert output.read_text(encoding="utf-8") == KEY_SQL

    # A file with no rule has nothing to emit, as one with no table or query.
    path.write_text("type Name = Text\n", encoding="utf-8")
    assert cli.main([*emit, "--kind", "check"]) == 0
    assert capsys.readouterr() == ("", "")


@pytest.mark.parametrize(
    ("options", "error"),
    [
        (["--name", "ids"], "--name needs --kind check"),
        (
            ["--kind", "check", "--name", "id"],
            "--name id: the file has no data rule, table or query of this name",
        ),
        pytest.param(
            ["--kind", "table"],
            invalid_kind("table", "check"),
            id="invalid-kind",
        ),
    ],
)
def test_the_rule_options_are_usage_errors_where_they_select_nothing(
    options: list[str],
    error: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "users.pietto", CHECKS)
    emit = ["emit-sql", str(path), "--dialect", "postgres"]

    assert cli.main([*emit, *options]) == 2
    captured = capsys.readouterr()
    assert captured.out == ""
    # Argparse wraps long option lists to the terminal width. Post-parse
    # usage errors show the same options on one line.
    usage, marker, message = captured.err.partition("\npietto emit-sql: error: ")
    assert " ".join(line.strip() for line in usage.splitlines()) + marker == EMIT_USAGE
    assert message == f"{error}\n"

    assert cli.main([*emit, *options, "--format", "json"]) == 2
    document = json.loads(capsys.readouterr().out)
    assert document["ok"] is False
    assert document["artifacts"] == []
    assert document["cli_errors"] == [{"kind": "usage", "message": error, "path": None}]


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path

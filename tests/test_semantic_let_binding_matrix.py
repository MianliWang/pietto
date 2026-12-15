from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

import pietto.cli as cli
from _pietto_semantic_expressions import (
    Analysis,
    analysis,
    emitted_sql,
)


SOURCE_PREFIX = (
    "shape Order:\n"
    "    id: Int\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    status: Text\n"
    'source orders: Order = postgres.table("orders")\n'
)
MYSQL_SOURCE_PREFIX = SOURCE_PREFIX.replace("postgres.table", "mysql.table")

SUPPORTED_RELATION = (
    "query enriched_orders:\n"
    "    from orders\n"
    "    let gross = amount + tax\n"
    "    where gross > 0\n"
    "    select:\n"
    "        gross_value = gross\n"
    "    order by:\n"
    "        gross\n"
)

CHECK_JSON_KEYS = (
    "schema_version",
    "command",
    "ok",
    "path",
    "diagnostics",
    "cli_errors",
)
EMIT_JSON_KEYS = (
    "schema_version",
    "command",
    "ok",
    "path",
    "dialect",
    "diagnostics",
    "cli_errors",
    "artifacts",
    "output",
)
EXPLAIN_JSON_KEYS = (
    "artifact",
    "schema_version",
    "command",
    "ok",
    "path",
    "diagnostics",
    "metadata",
)


@pytest.mark.parametrize("keyword", ["table", "query"])
def test_table_and_query_supported_row_level_matrix_inline_expands(
    keyword: str,
) -> None:
    sql = _postgres_sql(
        f"{keyword} enriched_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    where gross > 0\n"
        "    select:\n"
        "        gross_value = gross\n"
        "    order by:\n"
        "        gross\n"
    )

    # The row-level let names never reach SQL: each use is inlined.
    assert sql == (
        "SELECT\n"
        '    CAST("amount" AS bigint) + "tax" AS "gross_value"\n'
        'FROM "orders"\n'
        'WHERE (CAST("amount" AS bigint) + "tax") > 0\n'
        "ORDER BY\n"
        '    CAST("amount" AS bigint) + "tax" ASC'
    )


def test_supported_grouped_where_remains_pre_aggregate_row_scope() -> None:
    sql = _postgres_sql(
        "query grouped_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    where gross > 0\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = sum(amount)\n"
    )

    # The row-level let names never reach SQL: each use is inlined.
    assert sql == (
        "SELECT\n"
        '    "status" AS "status",\n'
        '    CAST(SUM(CAST("amount" AS pg_catalog.int8)) AS pg_catalog.int8) AS "total"\n'
        'FROM "orders"\n'
        'WHERE (CAST("amount" AS bigint) + "tax") > 0\n'
        "GROUP BY\n"
        '    "status"'
    )


def test_supported_dependency_and_qualified_input_matrix_inline_expands() -> None:
    sql = _postgres_sql(
        "query enriched_orders:\n"
        "    from orders\n"
        "    let gross = orders.amount + orders.tax\n"
        "    let net = gross - 5\n"
        "    select:\n"
        "        net_value = net\n"
        "    order by:\n"
        "        net\n"
    )

    # The row-level let names never reach SQL: each use is inlined.
    assert sql == (
        "SELECT\n"
        '    (CAST("orders"."amount" AS bigint) + "orders"."tax") - 5 AS "net_value"\n'
        'FROM "orders" AS "orders"\n'
        "ORDER BY\n"
        '    (CAST("orders"."amount" AS bigint) + "orders"."tax") - 5 ASC'
    )


def test_postgres_and_mysql_supported_matrix_emit_inline_sql() -> None:
    postgres_sql = _postgres_sql(SUPPORTED_RELATION)
    mysql_sql = _mysql_sql(SUPPORTED_RELATION)

    assert '"gross"' not in postgres_sql
    assert '(CAST("amount" AS bigint) + "tax") > 0' in postgres_sql
    assert 'CAST("amount" AS bigint) + "tax" AS "gross_value"' in postgres_sql
    assert "WITH " not in postgres_sql.upper()
    assert "FROM (SELECT" not in postgres_sql.upper()

    assert "`gross`" not in mysql_sql
    assert "(`amount` + `tax`) > 0" in mysql_sql
    assert "`amount` + `tax` AS `gross_value`" in mysql_sql
    assert "WITH " not in mysql_sql.upper()
    assert "FROM (SELECT" not in mysql_sql.upper()


def test_cli_json_output_and_explain_supported_matrix_is_schema_stable(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_source(tmp_path, "supported.pietto", SUPPORTED_RELATION)

    assert cli.main(["check", str(path), "--format", "json"]) == 0
    check_document = _read_json(capsys)
    assert tuple(check_document) == CHECK_JSON_KEYS
    assert check_document["schema_version"] == 1
    assert check_document["ok"] is True
    assert check_document["diagnostics"] == []
    assert "let_scopes" not in json.dumps(check_document)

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
    emit_document = _read_json(capsys)
    assert tuple(emit_document) == EMIT_JSON_KEYS
    assert emit_document["schema_version"] == 1
    assert emit_document["ok"] is True
    assert emit_document["diagnostics"] == []
    artifacts = cast(list[dict[str, object]], emit_document["artifacts"])
    assert len(artifacts) == 1
    sql = cast(str, artifacts[0]["sql"])
    assert '"gross"' not in sql
    assert "let_scopes" not in json.dumps(emit_document)

    output = tmp_path / "supported.sql"
    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--output",
                str(output),
            ]
        )
        == 0
    )
    captured = capsys.readouterr()
    output_sql = output.read_text(encoding="utf-8")
    assert captured.out == ""
    assert captured.err == ""
    assert '"gross"' not in output_sql
    assert "WITH " not in output_sql.upper()
    assert "FROM (SELECT" not in output_sql.upper()

    assert cli.main(["explain", str(path), "--format", "json"]) == 0
    explain_document = _read_json(capsys)
    assert tuple(explain_document) == EXPLAIN_JSON_KEYS
    assert explain_document["artifact"] == "Semantic Metadata Artifact v1"
    assert explain_document["schema_version"] == 1
    assert explain_document["ok"] is True
    assert explain_document["diagnostics"] == []
    assert "metadata" in explain_document
    assert "let_scopes" not in json.dumps(explain_document)


@pytest.mark.parametrize(
    ("body", "expected_code"),
    [
        pytest.param(
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        smallest = min(gross % 1)\n",
            "PIE-S2315",
            id="min-let-argument",
        ),
        pytest.param(
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        distinct_count = count_distinct(gross)\n",
            "PIE-S2315",
            id="count-distinct-let-unsupported-expanded-shape",
        ),
        pytest.param(
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        gross\n"
            "    select:\n"
            "        status\n"
            "        total = sum(amount)\n",
            "PIE-S2318",
            id="group-by-let-name",
        ),
        pytest.param(
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total = sum(amount)\n"
            "    having:\n"
            "        gross > 0\n",
            "PIE-S2324",
            id="satisfying-let-name",
        ),
        pytest.param(
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total = sum(amount)\n"
            "    order by:\n"
            "        gross\n",
            "PIE-S2321",
            id="grouped-order-let-name",
        ),
        pytest.param(
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        amount\n"
            "    limit gross\n",
            "PIE-S2307",
            id="limit-let-name",
        ),
        pytest.param(
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        gross_value = orders.gross\n",
            "PIE-S2102",
            id="qualified-let-like-reference",
        ),
        pytest.param(
            "    from orders\n"
            "    select:\n"
            "        gross = amount + tax\n"
            "        net = gross - 5\n",
            "PIE-S2102",
            id="projection-alias-expression-leaf",
        ),
        pytest.param(
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    let gross = amount - tax\n"
            "    select:\n"
            "        amount\n",
            # Two `let` lines of one name are refused by the query-local naming
            # check: `Duplicate query local name: gross`.
            "PIE-S2604",
            id="duplicate-let-name",
        ),
        pytest.param(
            "    from orders\n    let amount = tax\n    select:\n        amount\n",
            "PIE-S2329",
            id="let-shadows-input-field",
        ),
        pytest.param(
            "    from orders\n    let orders = amount\n    select:\n        amount\n",
            "PIE-S2329",
            id="let-shadows-source-name",
        ),
        pytest.param(
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        gross = amount\n",
            "PIE-S2329",
            id="projection-conflicts-with-let",
        ),
        pytest.param(
            "    from orders\n"
            "    let gross = net + tax\n"
            "    let net = amount\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
            id="later-let-reference",
        ),
        pytest.param(
            "    from orders\n"
            "    let gross = gross + tax\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
            id="self-reference",
        ),
        pytest.param(
            "    from orders\n"
            "    let gross = net\n"
            "    let net = gross\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
            id="source-order-cycle-like-case",
        ),
        pytest.param(
            "    from orders\n"
            "    let gross = sum(amount)\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2308",
            id="aggregate-call-inside-let",
        ),
    ],
)
def test_deferred_and_fail_closed_matrix_preserves_diagnostics(
    body: str,
    expected_code: str,
) -> None:
    semantic = _semantic_for("query boundary_matrix:\n" + body)
    codes = _error_codes(semantic)

    assert expected_code in codes
    assert "PIE-S2328" not in codes


def test_unsupported_min_max_aggregate_let_stops_before_ir() -> None:
    semantic = _semantic_for(
        "query boundary_matrix:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    select:\n"
        "        smallest = min(gross % 1)\n"
    )

    assert "PIE-S2315" in _error_codes(semantic)
    assert semantic.diagnostics != ()


def test_unsupported_matrix_emit_sql_json_and_output_fail_closed(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_source(
        tmp_path,
        "unsupported.pietto",
        "query boundary_matrix:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    select:\n"
        "        smallest = min(gross % 1)\n",
    )
    missing_output = tmp_path / "missing.sql"

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format",
                "json",
                "--output",
                str(missing_output),
            ]
        )
        == 1
    )
    document = _read_json(capsys)
    diagnostics = cast(list[dict[str, object]], document["diagnostics"])

    assert document["ok"] is False
    assert document["artifacts"] == []
    assert document["output"] == {"path": str(missing_output), "written": False}
    assert "PIE-S2315" in [diagnostic["code"] for diagnostic in diagnostics]
    assert "let_scopes" not in json.dumps(document)
    assert not missing_output.exists()

    existing_output = tmp_path / "existing.sql"
    existing_output.write_text("original SQL\n", encoding="utf-8")

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--output",
                str(existing_output),
            ]
        )
        == 1
    )
    text_failure = capsys.readouterr()
    assert "PIE-S2315" in text_failure.err
    assert existing_output.read_text(encoding="utf-8") == "original SQL\n"


def _semantic_for(source: str) -> Analysis:
    return analysis(SOURCE_PREFIX + source)


def _postgres_sql(source: str) -> str:
    (sql,) = emitted_sql(SOURCE_PREFIX + source).values()
    return sql


def _mysql_sql(source: str) -> str:
    (sql,) = emitted_sql(MYSQL_SOURCE_PREFIX + source, "mysql").values()
    return sql


def _error_codes(semantic: Analysis) -> list[str]:
    return [
        diagnostic.code
        for diagnostic in semantic.diagnostics
        if diagnostic.severity == "error"
    ]


def _write_source(tmp_path: Path, filename: str, relation_source: str) -> Path:
    path = tmp_path / filename
    path.write_text(SOURCE_PREFIX + relation_source, encoding="utf-8")
    return path


def _read_json(capsys: pytest.CaptureFixture[str]) -> dict[str, object]:
    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.endswith("\n")
    assert not captured.out.endswith("\n\n")
    return cast(dict[str, object], json.loads(captured.out))

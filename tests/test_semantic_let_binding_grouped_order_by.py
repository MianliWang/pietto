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
    "    region: Text | None\n"
    "    active: Bool\n"
    'source orders: Order = postgres.table("orders")\n'
)
MYSQL_SOURCE_PREFIX = SOURCE_PREFIX.replace("postgres.table", "mysql.table")


def test_grouped_order_by_direct_field_row_let_is_semantically_accepted() -> None:
    semantic = _semantic_for(
        "query grouped_orders:\n"
        "    from orders\n"
        "    let key = status\n"
        "    group by:\n"
        "        key\n"
        "    select:\n"
        "        status\n"
        "        total = count()\n"
        "    order by:\n"
        "        key\n"
    )

    assert _errors(semantic) == []


def test_grouped_order_by_qualified_chained_alias_row_let_is_accepted() -> None:
    semantic = _semantic_for(
        "query grouped_orders:\n"
        "    from orders\n"
        "    let region_key = orders.region\n"
        "    let bucket = region_key\n"
        "    group by:\n"
        "        bucket\n"
        "    select:\n"
        "        bucket_name = orders.region\n"
        "        total = count()\n"
        "    order by:\n"
        "        bucket desc\n"
    )

    assert _errors(semantic) == []


def test_ir_lowers_grouped_order_row_let_to_selected_field_expression() -> None:
    sql = _postgres_sql(
        "query grouped_orders:\n"
        "    from orders\n"
        "    let region_key = orders.region\n"
        "    let bucket = region_key\n"
        "    group by:\n"
        "        bucket\n"
        "    select:\n"
        "        bucket_name = orders.region\n"
        "        total = count()\n"
        "    order by:\n"
        "        bucket desc\n"
    )

    # The row-level let names never reach SQL: each use is inlined.
    assert sql == (
        "SELECT\n"
        '    "orders"."region" AS "bucket_name",\n'
        '    COUNT(*) AS "total"\n'
        'FROM "orders" AS "orders"\n'
        "GROUP BY\n"
        '    "orders"."region"\n'
        "ORDER BY\n"
        '    "orders"."region" DESC NULLS LAST'
    )


@pytest.mark.parametrize(
    ("prefix", "dialect", "expected_order", "forbidden"),
    [
        (
            SOURCE_PREFIX,
            "postgres",
            '    "orders"."status" DESC',
            ('"key"', "WITH ", "FROM (SELECT"),
        ),
        (
            MYSQL_SOURCE_PREFIX,
            "mysql",
            "    ANY_VALUE(`orders`.`status`) COLLATE utf8mb4_0900_bin DESC",
            ("`key`", "WITH ", "FROM (SELECT"),
        ),
    ],
)
def test_sql_inlines_grouped_order_by_row_let_without_hidden_layers(
    prefix: str,
    dialect: str,
    expected_order: str,
    forbidden: tuple[str, ...],
) -> None:
    sql = _sql_for(
        "query grouped_orders:\n"
        "    from orders\n"
        "    let key = orders.status\n"
        "    group by:\n"
        "        key\n"
        "    select:\n"
        "        status = orders.status\n"
        "        total = count()\n"
        "    order by:\n"
        "        key desc\n",
        prefix=prefix,
        dialect=dialect,
    )

    assert _order_by_clause(sql) == expected_order
    for fragment in forbidden:
        if fragment.endswith(" "):
            assert fragment not in sql.upper()
        else:
            assert fragment not in sql


def test_cli_json_and_explain_shapes_remain_compatible(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source_path = _write_source(
        tmp_path,
        "grouped_order_let.pietto",
        "query grouped_orders:\n"
        "    from orders\n"
        "    let key = status\n"
        "    group by:\n"
        "        key\n"
        "    select:\n"
        "        status\n"
        "        total = count()\n"
        "    order by:\n"
        "        key\n",
    )

    assert cli.main(["check", str(source_path)]) == 0
    check_output = capsys.readouterr()
    assert check_output.err == ""
    assert f"OK: {source_path}" in check_output.out

    assert (
        cli.main(
            [
                "emit-sql",
                str(source_path),
                "--dialect",
                "postgres",
                "--format",
                "json",
            ]
        )
        == 0
    )
    emit_document = _read_json(capsys)
    assert emit_document["ok"] is True
    assert emit_document["diagnostics"] == []
    assert len(cast(list[object], emit_document["artifacts"])) == 1
    assert "let_scopes" not in json.dumps(emit_document)

    assert cli.main(["explain", str(source_path), "--format", "json"]) == 0
    explain_document = _read_json(capsys)
    assert explain_document["ok"] is True
    assert explain_document["artifact"] == "Semantic Metadata Artifact v1"
    assert "metadata" in explain_document
    assert "let_scopes" not in json.dumps(explain_document)


@pytest.mark.parametrize(
    ("body", "expected_code"),
    [
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total = count()\n"
            "    order by:\n"
            "        gross\n",
            "PIE-S2321",
        ),
        (
            "    from orders\n"
            "    let normalized = lower(trim(status))\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total = count()\n"
            "    order by:\n"
            "        normalized\n",
            "PIE-S2321",
        ),
        (
            "    from orders\n"
            "    let one = 1\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total = count()\n"
            "    order by:\n"
            "        one\n",
            "PIE-S2321",
        ),
        (
            "    from orders\n"
            "    let key = status\n"
            "    group by:\n"
            "        key\n"
            "    select:\n"
            "        total = count()\n"
            "    order by:\n"
            "        key\n",
            "PIE-S2321",
        ),
        (
            "    from orders\n"
            "    let key = status\n"
            "    group by:\n"
            "        key\n"
            "    select:\n"
            "        status\n"
            "        total = count()\n"
            "    order by:\n"
            "        orders.key\n",
            "PIE-S2321",
        ),
        (
            "    from orders\n"
            "    let key = status\n"
            "    group by:\n"
            "        key\n"
            "    select:\n"
            "        status\n"
            "        total = count()\n"
            "    having key > 0\n",
            "PIE-S2105",
        ),
    ],
)
def test_non_slice5_grouped_order_let_consumers_remain_rejected(
    body: str,
    expected_code: str,
) -> None:
    semantic = _semantic_for("query grouped_orders:\n" + body)

    assert expected_code in _error_codes(semantic)


def _semantic_for(source: str) -> Analysis:
    return analysis(SOURCE_PREFIX + source)


def _postgres_sql(source: str, *, prefix: str = SOURCE_PREFIX) -> str:
    (sql,) = emitted_sql(prefix + source).values()
    return sql


def _sql_for(source: str, *, prefix: str, dialect: str) -> str:
    (sql,) = emitted_sql(prefix + source, dialect).values()
    return sql


def _write_source(tmp_path: Path, filename: str, relation_source: str) -> Path:
    path = tmp_path / filename
    path.write_text(SOURCE_PREFIX + relation_source, encoding="utf-8")
    return path


def _read_json(capsys: pytest.CaptureFixture[str]) -> dict[str, object]:
    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.endswith("\n")
    return cast(dict[str, object], json.loads(captured.out))


def _order_by_clause(sql: str) -> str:
    return sql.split("ORDER BY\n", maxsplit=1)[1].split("\nLIMIT", maxsplit=1)[0]


def _error_codes(semantic: Analysis) -> list[str]:
    return [
        diagnostic.code
        for diagnostic in semantic.diagnostics
        if diagnostic.severity == "error"
    ]


def _errors(semantic: Analysis) -> list[tuple[str, str]]:
    return [
        (diagnostic.code, diagnostic.message)
        for diagnostic in semantic.diagnostics
        if diagnostic.severity == "error"
    ]

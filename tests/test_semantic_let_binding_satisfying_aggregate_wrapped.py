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
    "    discount: Int\n"
    "    score: Float\n"
    "    weight: Float | None\n"
    "    status: Text\n"
    "    active: Bool\n"
    'source orders: Order = postgres.table("orders")\n'
)
MYSQL_SOURCE_PREFIX = SOURCE_PREFIX.replace("postgres.table", "mysql.table")


@pytest.mark.parametrize(
    "satisfying",
    [
        "sum(gross) > 10",
        "avg(weighted) > 1.5",
        "count(gross) > 0",
        "count_distinct(normalized) > 1",
    ],
)
def test_satisfying_aggregate_wrapped_row_let_is_semantically_accepted(
    satisfying: str,
) -> None:
    semantic = _semantic_for(_grouped_source(satisfying=satisfying))

    assert _errors(semantic) == []


def test_satisfying_selected_alias_for_aggregate_row_let_still_lowers_inline() -> None:
    sql = _postgres_sql(_grouped_source(satisfying="total > 10"))

    # The row-level let names never reach SQL: each use is inlined.
    assert sql == (
        "SELECT\n"
        '    "status" AS "status",\n'
        '    CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8) AS "total",\n'
        '    SUM(("score" * "weight") + 0.0) / COUNT(("score" * "weight")) AS "average_weighted",\n'
        '    COUNT((CAST("amount" AS bigint) + "tax")) AS "known_gross",\n'
        '    COUNT(DISTINCT lower(trim("status"))) AS "unique_normalized"\n'
        'FROM "orders"\n'
        "GROUP BY\n"
        '    "status"\n'
        "HAVING\n"
        '    CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8) > 10'
    )


@pytest.mark.parametrize(
    ("prefix", "dialect", "expected_having", "forbidden"),
    [
        (
            SOURCE_PREFIX,
            "postgres",
            '    CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8) > 10',
            ('"gross"', '"total"', "WITH ", "FROM (SELECT"),
        ),
        (
            MYSQL_SOURCE_PREFIX,
            "mysql",
            "    SUM((`amount` + `tax`)) > 10",
            ("`gross`", "`total`", "WITH ", "FROM (SELECT"),
        ),
    ],
)
def test_sql_inlines_satisfying_aggregate_row_let_without_hidden_layers(
    prefix: str,
    dialect: str,
    expected_having: str,
    forbidden: tuple[str, ...],
) -> None:
    sql = _sql_for(
        _grouped_source(satisfying="sum(gross) > 10"),
        prefix=prefix,
        dialect=dialect,
    )

    having = _having_clause(sql)
    assert having == expected_having
    for fragment in forbidden:
        if fragment.endswith(" "):
            assert fragment not in sql.upper()
        else:
            assert fragment not in having


def test_cli_json_and_explain_shapes_remain_compatible(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source_path = _write_source(
        tmp_path,
        "satisfying_aggregate_let.pietto",
        _grouped_source(satisfying="sum(gross) > 10"),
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
            "        total = sum(gross)\n"
            "    having:\n"
            "        gross > 10\n",
            "PIE-S2324",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total = sum(gross)\n"
            "    having:\n"
            "        sum(amount + tax) > 10\n",
            "PIE-S2308",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total = count()\n"
            "    having:\n"
            "        sum(gross) > 10\n",
            "PIE-S2308",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total = sum(gross)\n"
            "    having:\n"
            "        min(gross) > 10\n",
            "PIE-S2308",
        ),
        (
            "    from orders\n"
            "    let one = 1\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total = sum(one)\n"
            "    having:\n"
            "        sum(one) > 10\n",
            "PIE-S2315",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        amount\n"
            "    limit gross\n",
            "PIE-S2307",
        ),
    ],
)
def test_non_slice6_satisfying_let_consumers_remain_rejected(
    body: str,
    expected_code: str,
) -> None:
    semantic = _semantic_for("query grouped_orders:\n" + body)

    assert expected_code in _error_codes(semantic)


def _grouped_source(*, satisfying: str) -> str:
    return (
        "query grouped_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    let weighted = score * weight\n"
        "    let normalized = lower(trim(status))\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = sum(gross)\n"
        "        average_weighted = avg(weighted)\n"
        "        known_gross = count(gross)\n"
        "        unique_normalized = count_distinct(normalized)\n"
        "    having:\n"
        f"        {satisfying}\n"
    )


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


def _having_clause(sql: str) -> str:
    return sql.split("HAVING\n", maxsplit=1)[1].split("\nORDER BY", maxsplit=1)[0]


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

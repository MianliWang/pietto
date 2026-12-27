from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

import pietto.cli as cli
from _pietto_semantic_expressions import (
    Analysis,
    ValueFacts,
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
    "    price: Decimal\n"
    'source orders: Order = postgres.table("orders")\n'
)
MYSQL_SOURCE_PREFIX = SOURCE_PREFIX.replace("postgres.table", "mysql.table")


def test_sum_avg_row_let_arguments_are_semantically_accepted() -> None:
    semantic = _semantic_for(
        "query aggregate_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    let net = gross - discount\n"
        "    let weighted = score * weight\n"
        "    select:\n"
        "        total = sum(gross)\n"
        "        average_net = avg(net)\n"
        "        average_weighted = avg(weighted)\n"
    )
    schema = semantic.schema()

    assert _errors(semantic) == []
    _assert_field(schema["total"], "Int", "non_null")
    _assert_field(
        schema["average_net"],
        "Float",
        "nullable",
    )
    _assert_field(
        schema["average_weighted"],
        "Float",
        "nullable",
    )


def test_grouped_sum_avg_row_let_arguments_are_semantically_accepted() -> None:
    semantic = _semantic_for(
        "query aggregate_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    let weighted = score * weight\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = sum(gross)\n"
        "        average_weighted = avg(weighted)\n"
    )
    schema = semantic.schema()

    assert _errors(semantic) == []
    assert list(schema) == ["status", "total", "average_weighted"]
    _assert_field(schema["status"], "Text", "non_null")
    _assert_field(schema["total"], "Int", "non_null")
    _assert_field(
        schema["average_weighted"],
        "Float",
        "nullable",
    )


@pytest.mark.parametrize(
    ("prefix", "dialect", "expected_fragments", "forbidden"),
    [
        (
            SOURCE_PREFIX,
            "postgres",
            (
                'COALESCE(CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8), 0) AS "total"',
                'AVG(CAST(((CAST("amount" AS bigint) + "tax") - "discount") AS double precision)) '
                'AS "average_net"',
            ),
            ('"gross"', '"net"', "WITH ", "FROM (SELECT"),
        ),
        (
            MYSQL_SOURCE_PREFIX,
            "mysql",
            (
                "COALESCE(SUM((`amount` + `tax`)), 0) AS `total`",
                "AVG(CAST(((`amount` + `tax`) - `discount`) AS DOUBLE)) "
                "AS `average_net`",
            ),
            ("`gross`", "`net`", "WITH ", "FROM (SELECT"),
        ),
    ],
)
def test_sql_inlines_sum_avg_row_let_arguments_without_hidden_layers(
    prefix: str,
    dialect: str,
    expected_fragments: tuple[str, str],
    forbidden: tuple[str, ...],
) -> None:
    sql = _sql_for(
        "query aggregate_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    let net = gross - discount\n"
        "    select:\n"
        "        total = sum(gross)\n"
        "        average_net = avg(net)\n",
        prefix=prefix,
        dialect=dialect,
    )

    for fragment in expected_fragments:
        assert fragment in sql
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
        "aggregate_let.pietto",
        "query aggregate_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    select:\n"
        "        total = sum(gross)\n",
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
            "        gross\n"
            "    select:\n"
            "        status\n"
            "        total = sum(amount)\n",
            "PIE-S2318",
        ),
        (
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
        ),
        (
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
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        amount\n"
            "    limit gross\n",
            "PIE-S2307",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        total = sum(orders.gross)\n",
            "PIE-S2102",
        ),
        (
            "    from orders\n"
            "    select:\n"
            "        gross = amount + tax\n"
            "        total = sum(gross)\n",
            "PIE-S2102",
        ),
    ],
)
def test_remaining_non_slice2_let_consumers_remain_rejected(
    body: str,
    expected_code: str,
) -> None:
    semantic = _semantic_for("query aggregate_orders:\n" + body)

    assert expected_code in _error_codes(semantic)


@pytest.mark.parametrize(
    ("binding", "projection", "expected_code"),
    [
        ("one = 1", "total = sum(one)", "PIE-S2315"),
        ("ratio = amount / tax", "total = sum(ratio)", "PIE-S2315"),
        ("label = status", "total = sum(label)", "PIE-S2314"),
        ("flag = active", "average = avg(flag)", "PIE-S2314"),
    ],
)
def test_unsupported_sum_avg_let_expansion_shapes_keep_existing_diagnostics(
    binding: str,
    projection: str,
    expected_code: str,
) -> None:
    semantic = _semantic_for(
        "query aggregate_orders:\n"
        "    from orders\n"
        f"    let {binding}\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _error_codes(semantic) == [expected_code]


def _semantic_for(source: str) -> Analysis:
    return analysis(SOURCE_PREFIX + source)


def _sql_for(source: str, *, prefix: str, dialect: str) -> str:
    (sql,) = emitted_sql(prefix + source, dialect).values()
    return sql


def _assert_field(
    field: ValueFacts,
    expected_type: str,
    expected_nullability: str,
) -> None:
    assert field.resolved_type.name == expected_type
    assert field.nullability == expected_nullability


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


def _write_source(tmp_path: Path, filename: str, relation_source: str) -> Path:
    path = tmp_path / filename
    path.write_text(SOURCE_PREFIX + relation_source, encoding="utf-8")
    return path


def _read_json(capsys: pytest.CaptureFixture[str]) -> dict[str, object]:
    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.endswith("\n")
    return cast(dict[str, object], json.loads(captured.out))

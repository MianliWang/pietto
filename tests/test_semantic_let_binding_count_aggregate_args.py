from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

from _pietto_sql_mysql_case import mysql_lower
import pietto.cli as cli
from _pietto_semantic_expressions import (
    Analysis,
    ValueFacts,
    analysis,
    emitted_sql,
)

SOURCE_PREFIX = (
    "enum Status:\n"
    "    active\n"
    "    paused\n"
    "shape Order:\n"
    "    id: Int\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    discount: Int\n"
    "    score: Float\n"
    "    status: Text\n"
    "    active: Bool\n"
    "    raw: Bytes\n"
    "    payload: Json\n"
    "    anything: Any | None\n"
    "    enum_status: Status\n"
    'source orders: Order = postgres.table("orders")\n'
)
MYSQL_SOURCE_PREFIX = SOURCE_PREFIX.replace("postgres.table", "mysql.table")


def test_count_row_let_arguments_are_semantically_accepted() -> None:
    semantic = _semantic_for(
        "query aggregate_orders:\n"
        "    from orders\n"
        "    let amount_value = amount\n"
        "    let gross = amount + tax\n"
        "    let net = gross - discount\n"
        "    let normalized = lower(trim(status))\n"
        "    select:\n"
        "        known_amounts = count(amount_value)\n"
        "        known_gross = count(gross)\n"
        "        known_net = count(net)\n"
        "        known_normalized = count(normalized)\n"
    )
    schema = semantic.schema()

    assert _errors(semantic) == []
    assert list(schema) == [
        "known_amounts",
        "known_gross",
        "known_net",
        "known_normalized",
    ]
    for field_name in schema:
        _assert_field(schema[field_name], "Int", "non_null")


def test_count_distinct_row_let_arguments_are_semantically_accepted() -> None:
    semantic = _semantic_for(
        "query aggregate_orders:\n"
        "    from orders\n"
        "    let amount_value = amount\n"
        "    let label = status\n"
        "    let normalized = lower(trim(status))\n"
        "    select:\n"
        "        unique_amounts = count_distinct(amount_value)\n"
        "        unique_labels = count_distinct(label)\n"
        "        unique_normalized = count_distinct(normalized)\n"
    )
    schema = semantic.schema()

    assert _errors(semantic) == []
    assert list(schema) == [
        "unique_amounts",
        "unique_labels",
        "unique_normalized",
    ]
    for field_name in schema:
        _assert_field(schema[field_name], "Int", "non_null")


def test_grouped_count_family_row_let_arguments_are_semantically_accepted() -> None:
    semantic = _semantic_for(
        "query aggregate_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    let normalized = lower(trim(status))\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        known_gross = count(gross)\n"
        "        unique_normalized = count_distinct(normalized)\n"
    )
    schema = semantic.schema()

    assert _errors(semantic) == []
    assert list(schema) == ["status", "known_gross", "unique_normalized"]
    _assert_field(schema["status"], "Text", "non_null")
    _assert_field(schema["known_gross"], "Int", "non_null")
    _assert_field(
        schema["unique_normalized"],
        "Int",
        "non_null",
    )


@pytest.mark.parametrize(
    ("prefix", "dialect", "expected_fragments", "forbidden"),
    [
        (
            SOURCE_PREFIX,
            "postgres",
            (
                'COUNT(((CAST("amount" AS bigint) + "tax") - "discount")) AS "known_net"',
                'COUNT(DISTINCT lower(trim("status"))) AS "unique_normalized"',
            ),
            ('"gross"', '"net"', '"normalized"', "WITH ", "FROM (SELECT"),
        ),
        (
            MYSQL_SOURCE_PREFIX,
            "mysql",
            (
                "COUNT(((`amount` + `tax`) - `discount`)) AS `known_net`",
                f"COUNT(DISTINCT {mysql_lower('TRIM(`status`)')} COLLATE utf8mb4_0900_bin) AS `unique_normalized`",
            ),
            ("`gross`", "`net`", "`normalized`", "WITH ", "FROM (SELECT"),
        ),
    ],
)
def test_sql_inlines_count_family_row_let_arguments_without_hidden_layers(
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
        "    let normalized = lower(trim(status))\n"
        "    select:\n"
        "        known_net = count(net)\n"
        "        unique_normalized = count_distinct(normalized)\n",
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
        "count_aggregate_let.pietto",
        "query aggregate_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    let normalized = lower(trim(status))\n"
        "    select:\n"
        "        known_gross = count(gross)\n"
        "        unique_normalized = count_distinct(normalized)\n",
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
    ("binding", "projection", "expected_code"),
    [
        ("one = 1", "known = count(one)", "PIE-S2315"),
        # Read as its value, as `count_distinct(len(status))` (PL.48 (1)).
        ("label = status", "known = count_distinct(len(label))", "PIE-S2315"),
        ("gross = amount + tax", "known = count_distinct(gross)", "PIE-S2315"),
        ("raw_value = raw", "known = count_distinct(raw_value)", "PIE-S2314"),
        (
            "payload_value = payload",
            "known = count_distinct(payload_value)",
            "PIE-S2314",
        ),
        ("anything_value = anything", "known = count(anything_value)", "PIE-S2314"),
        ("enum_value = enum_status", "known = count(enum_value)", "PIE-S2314"),
        ("gross = amount + tax", "smallest = min(gross % 1)", "PIE-S2315"),
        ("gross = amount + tax", "largest = max(gross % 1)", "PIE-S2315"),
    ],
)
def test_unsupported_count_family_let_expansion_shapes_keep_existing_diagnostics(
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
            "        known = count(amount)\n",
            "PIE-S2318",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        known = count(amount)\n"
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
            "        known = count(amount)\n"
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
            "        known = count(orders.gross)\n",
            "PIE-S2102",
        ),
        (
            "    from orders\n"
            "    select:\n"
            "        gross = amount + tax\n"
            "        known = count(gross)\n",
            "PIE-S2102",
        ),
    ],
)
def test_non_slice3_let_consumers_remain_rejected(
    body: str,
    expected_code: str,
) -> None:
    semantic = _semantic_for("query aggregate_orders:\n" + body)

    assert expected_code in _error_codes(semantic)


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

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


@pytest.mark.parametrize(
    ("body", "expected_code"),
    [
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        smallest = min(gross % 1)\n",
            "PIE-S2315",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        distinct_count = count_distinct(gross)\n",
            "PIE-S2315",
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
            "    having:\n"
            "        gross > 0\n",
            "PIE-S2324",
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
            "    select:\n"
            "        amount\n"
            "    limit gross\n",
            "PIE-S2307",
        ),
    ],
)
def test_aggregate_and_result_scope_let_consumers_fail_closed(
    body: str,
    expected_code: str,
) -> None:
    semantic = _semantic_for("query aggregate_boundary:\n" + body)
    codes = _error_codes(semantic)

    assert expected_code in codes
    assert "PIE-S2328" not in codes


def test_unsupported_min_max_aggregate_let_never_reaches_successful_ir() -> None:
    semantic = _semantic_for(
        "query aggregate_boundary:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    select:\n"
        "        smallest = min(gross % 1)\n"
    )

    assert "PIE-S2315" in _error_codes(semantic)
    assert semantic.diagnostics != ()


def test_no_group_select_and_order_by_still_inline_row_level_let() -> None:
    sql = _postgres_sql(
        "query enriched_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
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
        "ORDER BY\n"
        '    CAST("amount" AS bigint) + "tax" ASC'
    )


def test_unsupported_aggregate_let_emit_sql_json_and_output_fail_closed(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_source(
        tmp_path,
        "aggregate_let.pietto",
        "query aggregate_boundary:\n"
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


def test_supported_grouped_row_level_where_still_emits_inline_sql() -> None:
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

    assert '"gross"' not in sql
    assert '(CAST("amount" AS bigint) + "tax") > 0' in sql
    assert "WITH " not in sql.upper()
    assert "FROM (SELECT" not in sql.upper()


def test_supported_row_level_explain_json_still_hides_let_scopes(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_source(
        tmp_path,
        "supported.pietto",
        "query enriched_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    select:\n"
        "        gross_value = gross\n",
    )

    assert cli.main(["explain", str(path), "--format", "json"]) == 0
    document = _read_json(capsys)

    assert document["ok"] is True
    assert document["artifact"] == "Semantic Metadata Artifact v1"
    assert "metadata" in document
    assert "let_scopes" not in json.dumps(document)


def test_unsupported_aggregate_let_explain_json_fails_without_metadata(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_source(
        tmp_path,
        "aggregate_let.pietto",
        "query aggregate_boundary:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    select:\n"
        "        smallest = min(gross % 1)\n",
    )

    assert cli.main(["explain", str(path), "--format", "json"]) == 1
    document = _read_json(capsys)
    diagnostics = cast(list[dict[str, object]], document["diagnostics"])

    assert document["ok"] is False
    assert "metadata" not in document
    assert cast(dict[str, object], document["error"])["stage"] == "semantic"
    assert "PIE-S2315" in [diagnostic["code"] for diagnostic in diagnostics]
    assert "let_scopes" not in json.dumps(document)


def _semantic_for(source: str) -> Analysis:
    return analysis(SOURCE_PREFIX + source)


def _postgres_sql(source: str) -> str:
    (sql,) = emitted_sql(SOURCE_PREFIX + source).values()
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

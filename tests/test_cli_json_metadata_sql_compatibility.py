from __future__ import annotations

import json
from pathlib import Path
from typing import Any, cast

import pytest

from _pietto_sql_mysql_case import mysql_lower
import pietto.cli as cli

# MySQL's product of two Float values stands under its underflow guard.
WEIGHTED = (
    "(CASE WHEN (`score` * `weight`) = 0 AND `score` <> 0 AND `weight` <> 0"
    " THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED)"
    " ELSE `score` * `weight` END)"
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

COMBINED_APPROVED_RELATION = (
    "query phase43_report:\n"
    "    from orders\n"
    "    let gross = amount + tax\n"
    "    let weighted = score * weight\n"
    "    let normalized = lower(trim(status))\n"
    "    let key = orders.status\n"
    "    group by:\n"
    "        key\n"
    "    select:\n"
    "        status_label = orders.status\n"
    "        total_amounts = sum(gross)\n"
    "        average_score = avg(weighted)\n"
    "        known_rows = count(gross)\n"
    "        unique_labels = count_distinct(normalized)\n"
    "    having:\n"
    "        sum(gross) > 10 and count(gross) > 0\n"
    "    order by:\n"
    "        key desc\n"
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
METADATA_KEYS = ("source", "definitions", "sources", "relations", "types")

PUBLIC_FORBIDDEN_STRINGS = (
    "let_scopes",
    "LetBindingIR",
    "RelationLayerIR",
    '"precision"',
    '"scale"',
)


def test_combined_phase43_check_json_and_explain_shapes_remain_stable(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_source(tmp_path, "combined.pietto", COMBINED_APPROVED_RELATION)

    assert cli.main(["check", str(path)]) == 0
    check_text = capsys.readouterr()
    assert check_text.err == ""
    assert check_text.out == f"OK: {path}\n"

    assert cli.main(["check", str(path), "--format", "json"]) == 0
    check_document = _read_json(capsys)
    assert tuple(check_document) == CHECK_JSON_KEYS
    assert check_document["schema_version"] == 1
    assert check_document["command"] == "check"
    assert check_document["ok"] is True
    assert check_document["path"] == str(path)
    assert check_document["diagnostics"] == []
    assert check_document["cli_errors"] == []
    _assert_no_public_let_or_precision_surface(check_document)

    assert cli.main(["explain", str(path)]) == 0
    explain_text = capsys.readouterr()
    assert explain_text.err == ""
    assert "Semantic Metadata Artifact v1\n" in explain_text.out
    assert "schema_version: 1\n" in explain_text.out
    assert "let_scopes" not in explain_text.out
    assert "LetBindingIR" not in explain_text.out
    assert "RelationLayerIR" not in explain_text.out

    assert cli.main(["explain", str(path), "--format", "json"]) == 0
    explain_document = _read_json(capsys)
    assert tuple(explain_document) == EXPLAIN_JSON_KEYS
    assert explain_document["artifact"] == "Semantic Metadata Artifact v1"
    assert explain_document["schema_version"] == 1
    assert explain_document["command"] == "explain"
    assert explain_document["ok"] is True
    assert explain_document["diagnostics"] == []
    metadata = cast(dict[str, object], explain_document["metadata"])
    assert tuple(metadata) == METADATA_KEYS
    _assert_no_public_let_or_precision_surface(explain_document)


@pytest.mark.parametrize(
    ("dialect", "prefix", "expected_fragments", "forbidden_identifiers"),
    [
        (
            "postgres",
            SOURCE_PREFIX,
            (
                'CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8) AS "total_amounts"',
                'SUM(("score" * "weight") + 0.0) / COUNT(("score" * "weight")) AS "average_score"',
                'COUNT((CAST("amount" AS bigint) + "tax")) AS "known_rows"',
                'COUNT(DISTINCT lower(trim("status"))) AS "unique_labels"',
                'GROUP BY\n    "orders"."status"',
                "HAVING",
                'CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8) > 10',
                'COUNT((CAST("amount" AS bigint) + "tax")) > 0',
                'ORDER BY\n    "orders"."status" DESC',
            ),
            ('"gross"', '"weighted"', '"normalized"', '"key"'),
        ),
        (
            "mysql",
            MYSQL_SOURCE_PREFIX,
            (
                "SUM((`amount` + `tax`)) AS `total_amounts`",
                f"CASE WHEN ABS(SUM({WEIGHTED})) < 1e300 THEN SUM({WEIGHTED}) + 0e0 ELSE SUM({WEIGHTED} * 0.5e0) * 2e0 END / COUNT({WEIGHTED}) AS `average_score`",
                "COUNT((`amount` + `tax`)) AS `known_rows`",
                f"COUNT(DISTINCT {mysql_lower('TRIM(`status`)')} COLLATE utf8mb4_0900_bin) AS `unique_labels`",
                "GROUP BY\n    `orders`.`status`",
                "HAVING",
                "SUM((`amount` + `tax`)) > 10",
                "COUNT((`amount` + `tax`)) > 0",
                "ORDER BY\n    ANY_VALUE(`orders`.`status`) COLLATE utf8mb4_0900_bin DESC",
            ),
            ("`gross`", "`weighted`", "`normalized`", "`key`"),
        ),
    ],
)
def test_combined_phase43_emit_sql_text_and_json_inline_expansion(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    dialect: str,
    prefix: str,
    expected_fragments: tuple[str, ...],
    forbidden_identifiers: tuple[str, ...],
) -> None:
    path = _write_source(
        tmp_path,
        f"{dialect}.pietto",
        COMBINED_APPROVED_RELATION,
        prefix,
    )

    assert cli.main(["emit-sql", str(path), "--dialect", dialect]) == 0
    text_output = capsys.readouterr()
    assert text_output.err == ""
    _assert_sql_compatibility(
        text_output.out,
        expected_fragments=expected_fragments,
        forbidden_identifiers=forbidden_identifiers,
    )

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                dialect,
                "--format",
                "json",
            ]
        )
        == 0
    )
    emit_document = _read_json(capsys)
    assert tuple(emit_document) == EMIT_JSON_KEYS
    assert emit_document["schema_version"] == 1
    assert emit_document["command"] == "emit-sql"
    assert emit_document["ok"] is True
    assert emit_document["dialect"] == dialect
    assert emit_document["diagnostics"] == []
    assert emit_document["cli_errors"] == []
    assert emit_document["output"] is None
    artifacts = cast(list[dict[str, object]], emit_document["artifacts"])
    assert len(artifacts) == 1
    assert artifacts[0]["kind"] == "relation"
    assert artifacts[0]["name"] == "phase43_report"
    _assert_sql_compatibility(
        cast(str, artifacts[0]["sql"]),
        expected_fragments=expected_fragments,
        forbidden_identifiers=forbidden_identifiers,
    )
    _assert_no_public_let_or_precision_surface(emit_document)


def test_emit_sql_output_writes_only_expanded_sql(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_source(tmp_path, "combined.pietto", COMBINED_APPROVED_RELATION)
    output = tmp_path / "phase43.sql"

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
    sql = output.read_text(encoding="utf-8")

    assert captured.out == ""
    assert captured.err == ""
    _assert_sql_compatibility(
        sql,
        expected_fragments=(
            'CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8) AS "total_amounts"',
            'SUM(("score" * "weight") + 0.0) / COUNT(("score" * "weight")) AS "average_score"',
            'COUNT((CAST("amount" AS bigint) + "tax")) AS "known_rows"',
            'COUNT(DISTINCT lower(trim("status"))) AS "unique_labels"',
            'GROUP BY\n    "orders"."status"',
            "HAVING",
            'CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8) > 10',
            'COUNT((CAST("amount" AS bigint) + "tax")) > 0',
            'ORDER BY\n    "orders"."status" DESC',
        ),
        forbidden_identifiers=('"gross"', '"weighted"', '"normalized"', '"key"'),
    )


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
            "        largest = max(gross % 1)\n",
            "PIE-S2315",
        ),
        (
            "    from orders\n    let one = 1\n    select:\n        total = sum(one)\n",
            "PIE-S2315",
        ),
        pytest.param(
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        gross\n"
            "    select:\n"
            "        status\n"
            "        total = count()\n",
            "PIE-S2318",
            id="non_key_select_beside_computed_group_key",
        ),
        pytest.param(
            "    from orders\n"
            "    let one = 1\n"
            "    group by:\n"
            "        one\n"
            "    select:\n"
            "        status\n"
            "        total = count()\n",
            "PIE-S2318",
            id="non_key_select_beside_literal_group_key",
        ),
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
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total = count()\n"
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
            "        sum(sum(gross)) > 10\n",
            "PIE-S2311",
        ),
    ],
)
def test_forbidden_phase43_let_contexts_fail_closed_in_check_json(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    expected_code: str,
) -> None:
    path = _write_source(tmp_path, "forbidden.pietto", "query forbidden:\n" + body)

    assert cli.main(["check", str(path), "--format", "json"]) == 1
    document = _read_json(capsys)
    diagnostics = cast(list[dict[str, object]], document["diagnostics"])

    assert tuple(document) == CHECK_JSON_KEYS
    assert document["schema_version"] == 1
    assert document["command"] == "check"
    assert document["ok"] is False
    assert document["cli_errors"] == []
    assert expected_code in [diagnostic["code"] for diagnostic in diagnostics]
    _assert_no_public_let_or_precision_surface(document)


def test_failed_emit_sql_json_output_does_not_write_file(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_source(
        tmp_path,
        "bad_emit.pietto",
        "query bad_emit:\n"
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

    assert tuple(document) == EMIT_JSON_KEYS
    assert document["ok"] is False
    assert document["artifacts"] == []
    assert document["output"] == {"path": str(missing_output), "written": False}
    assert "PIE-S2315" in [diagnostic["code"] for diagnostic in diagnostics]
    assert not missing_output.exists()
    _assert_no_public_let_or_precision_surface(document)


def test_failed_explain_json_keeps_artifact_error_envelope_without_metadata(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_source(
        tmp_path,
        "bad_explain.pietto",
        "query bad_explain:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = count()\n"
        "    having:\n"
        "        gross > 10\n",
    )

    assert cli.main(["explain", str(path), "--format", "json"]) == 1
    document = _read_json(capsys)
    diagnostics = cast(list[dict[str, object]], document["diagnostics"])

    assert document["artifact"] == "Semantic Metadata Artifact v1"
    assert document["schema_version"] == 1
    assert document["command"] == "explain"
    assert document["ok"] is False
    assert "metadata" not in document
    assert cast(dict[str, object], document["error"])["stage"] == "semantic"
    assert "PIE-S2324" in [diagnostic["code"] for diagnostic in diagnostics]
    _assert_no_public_let_or_precision_surface(document)


@pytest.mark.parametrize(
    ("predicate", "expected_fragment"),
    [
        (
            "avg(weighted) > 1.5",
            'HAVING\n    (SUM(("score" * "weight") + 0.0) / COUNT(("score" * "weight")))'
            " > CAST('1.5' AS pg_catalog.float8)",
        ),
        (
            "count(gross) > 0",
            'HAVING\n    COUNT((CAST("amount" AS bigint) + "tax")) > 0',
        ),
        (
            "count_distinct(normalized) > 1",
            'HAVING\n    COUNT(DISTINCT lower(trim("status"))) > 1',
        ),
    ],
)
def test_postgres_having_sql_covers_all_aggregate_let_families(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    predicate: str,
    expected_fragment: str,
) -> None:
    path = _write_source(
        tmp_path,
        "having_family.pietto",
        COMBINED_APPROVED_RELATION.replace(
            "sum(gross) > 10 and count(gross) > 0",
            predicate,
        ),
    )

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 0
    captured = capsys.readouterr()

    assert captured.err == ""
    assert expected_fragment in captured.out
    for identifier in ('"gross"', '"weighted"', '"normalized"', '"key"'):
        assert identifier not in captured.out
    assert "WITH " not in captured.out.upper()
    assert "FROM (SELECT" not in captured.out.upper()


DEF_SHAPES = (
    "shape Row:\n"
    "    id: Int\n"
    "    n: Int | None\n"
    "    text: Text\n"
    "    note: Text | None\n"
    "    lower: Text\n"
    'source rows: Row = postgres.table("rows")\n'
)


def test_explain_lists_no_def_and_locates_each_argument_use_at_the_argument(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = _write_source(
        tmp_path,
        "twice.pietto",
        "def twice(x: Int | None) -> Int | None: return x + x\n"
        "table t:\n    from rows\n    select:\n        id\n        d = twice(n)\n",
        DEF_SHAPES,
    )
    assert cli.main(["explain", str(path), "--format", "json"]) == 0
    metadata = cast(dict[str, Any], _read_json(capsys)["metadata"])
    assert [(d["name"], d["kind"]) for d in metadata["definitions"]] == [
        ("Row", "shape"),
        ("rows", "source"),
        ("t", "table"),
    ]
    (lineage,) = [
        entry for entry in metadata["relations"][0]["lineage"] if entry["output"] == "d"
    ]
    # Both uses of the argument are the real `n` at 13:19-13:20.
    assert [
        (
            leaf["location"]["line"],
            leaf["location"]["column"],
            leaf["location"]["end_line"],
            leaf["location"]["end_column"],
        )
        for leaf in lineage["field_leaves"]
    ] == [(13, 19, 13, 20)] * 2


@pytest.mark.parametrize("qualified", [False, True])
def test_reader_of_unknown_grouped_row_keeps_unknown_lineage(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    qualified: bool,
) -> None:
    field = "q.kind" if qualified else "kind"
    path = _write_source(
        tmp_path,
        "unknown-grouped-reader.pietto",
        "query q:\n    from items\n    group by kind\n"
        "    select:\n        kind\n        n = count()\n"
        f"query r:\n    from q\n    select:\n        kind = {field}\n",
        prefix='source items = postgres.table("shop.items")\n',
    )
    assert cli.main(["explain", str(path)]) == 0
    captured = capsys.readouterr()
    assert captured.err == (
        f"{path}:1:1 PIE-S2303 warning: Source items has no bound shape; "
        "row schema is unknown\n"
    )
    reader_text = captured.out.rsplit("  - r (query)\n", 1)[1].split("types:\n", 1)[0]
    assert reader_text == (
        "    input: q (query)\n"
        "    output fields:\n      - none\n"
        "    query: where=no group_keys=none satisfying=no order_by=0 limit=none\n"
        "    projections:\n"
        "      - kind kind=field_ref type=unknown kind=unknown canonical=unknown "
        "canonical_kind=unknown nullability=unknown support=unknown "
        "status=unknown leaves=none\n"
        "    order_by:\n      - none\n"
        "    aggregates:\n      - none\n"
        "    lineage:\n      - kind <- none\n"
    )
    assert cli.main(["explain", str(path), "--format", "json"]) == 0
    document = _read_json(capsys)
    assert tuple(document) == EXPLAIN_JSON_KEYS
    metadata = cast(dict[str, Any], document["metadata"])
    producer, reader = metadata["relations"]
    assert producer["output_schema"] == {"fields": []}
    assert reader["input_schema"] == reader["output_schema"] == {"fields": []}
    assert reader["lineage"] == [{"output": "kind", "field_leaves": []}]
    assert reader["projections"] == [
        {
            "name": "kind",
            "expression_kind": "field_ref",
            "type": {
                "status": "unknown",
                "name": None,
                "kind": "unknown",
                "canonical_name": None,
                "canonical_kind": "unknown",
                "nullability": "unknown",
                "support_posture": "unknown",
            },
            "field_leaves": [],
            "location": {
                "path": str(path),
                "line": 11,
                "column": 9,
                "end_line": 11,
                "end_column": 16 + len(field),
            },
        }
    ]


def _write_source(
    tmp_path: Path,
    filename: str,
    relation_source: str,
    prefix: str = SOURCE_PREFIX,
) -> Path:
    path = tmp_path / filename
    path.write_text(prefix + relation_source, encoding="utf-8")
    return path


def _read_json(capsys: pytest.CaptureFixture[str]) -> dict[str, object]:
    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.endswith("\n")
    assert not captured.out.endswith("\n\n")
    return cast(dict[str, object], json.loads(captured.out))


def _assert_sql_compatibility(
    sql: str,
    *,
    expected_fragments: tuple[str, ...],
    forbidden_identifiers: tuple[str, ...],
) -> None:
    for fragment in expected_fragments:
        assert fragment in sql
    for identifier in forbidden_identifiers:
        assert identifier not in sql
    assert "WITH " not in sql.upper()
    assert "FROM (SELECT" not in sql.upper()


def _assert_no_public_let_or_precision_surface(document: dict[str, object]) -> None:
    serialized = json.dumps(document, sort_keys=True)
    for forbidden in PUBLIC_FORBIDDEN_STRINGS:
        assert forbidden not in serialized

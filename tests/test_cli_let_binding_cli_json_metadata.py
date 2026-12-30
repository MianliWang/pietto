from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

import pietto.cli as cli


SOURCE_PREFIX = (
    "shape Order:\n"
    "    id: Int\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    status: Text\n"
    'source orders: Order = postgres.table("orders")\n'
)
MYSQL_SOURCE_PREFIX = SOURCE_PREFIX.replace("postgres.table", "mysql.table")
NULLABLE_TAX_PREFIX = SOURCE_PREFIX.replace("tax: Int\n", "tax: Int | None\n")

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
METADATA_KEYS = ("source", "definitions", "sources", "relations", "types")


def test_supported_let_check_text_and_json_preserve_cli_contract(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_source(tmp_path, "supported.pietto", SUPPORTED_RELATION)

    assert cli.main(["check", str(path)]) == 0
    text_output = capsys.readouterr()
    assert text_output.err == ""
    assert text_output.out == f"OK: {path}\n"

    assert cli.main(["check", str(path), "--format", "json"]) == 0
    document = _read_json(capsys)
    assert tuple(document) == CHECK_JSON_KEYS
    assert document["schema_version"] == 1
    assert document["command"] == "check"
    assert document["ok"] is True
    assert document["path"] == str(path)
    assert document["diagnostics"] == []
    assert document["cli_errors"] == []
    assert "let_scopes" not in json.dumps(document)


@pytest.mark.parametrize(
    ("dialect", "prefix", "forbidden_ref", "expected_where", "expected_alias"),
    [
        (
            "postgres",
            SOURCE_PREFIX,
            '"gross"',
            '(CAST("amount" AS bigint) + "tax") > 0',
            'CAST("amount" AS bigint) + "tax" AS "gross_value"',
        ),
        (
            "mysql",
            MYSQL_SOURCE_PREFIX,
            "`gross`",
            "(`amount` + `tax`) > 0",
            "`amount` + `tax` AS `gross_value`",
        ),
    ],
)
def test_supported_let_emit_sql_text_inlines_without_hidden_layers(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    dialect: str,
    prefix: str,
    forbidden_ref: str,
    expected_where: str,
    expected_alias: str,
) -> None:
    path = _write_source(tmp_path, f"{dialect}.pietto", SUPPORTED_RELATION, prefix)

    assert cli.main(["emit-sql", str(path), "--dialect", dialect]) == 0
    captured = capsys.readouterr()

    assert captured.err == ""
    assert forbidden_ref not in captured.out
    assert expected_where in captured.out
    assert expected_alias in captured.out
    assert "WITH " not in captured.out.upper()
    assert "FROM (SELECT" not in captured.out.upper()


@pytest.mark.parametrize(
    ("dialect", "prefix", "forbidden_ref"),
    [
        ("postgres", SOURCE_PREFIX, '"gross"'),
        ("mysql", MYSQL_SOURCE_PREFIX, "`gross`"),
    ],
)
def test_supported_let_emit_sql_json_preserves_schema_and_artifacts(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    dialect: str,
    prefix: str,
    forbidden_ref: str,
) -> None:
    path = _write_source(tmp_path, f"{dialect}.pietto", SUPPORTED_RELATION, prefix)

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
    document = _read_json(capsys)

    assert tuple(document) == EMIT_JSON_KEYS
    assert document["schema_version"] == 1
    assert document["command"] == "emit-sql"
    assert document["ok"] is True
    assert document["dialect"] == dialect
    assert document["diagnostics"] == []
    assert document["cli_errors"] == []
    assert document["output"] is None
    artifacts = cast(list[dict[str, object]], document["artifacts"])
    assert len(artifacts) == 1
    assert artifacts[0]["kind"] == "relation"
    assert artifacts[0]["name"] == "enriched_orders"
    sql = cast(str, artifacts[0]["sql"])
    assert forbidden_ref not in sql
    assert "WITH " not in sql.upper()
    assert "FROM (SELECT" not in sql.upper()
    assert "let_scopes" not in json.dumps(document)


def test_supported_let_emit_sql_output_writes_only_inline_sql(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_source(tmp_path, "supported.pietto", SUPPORTED_RELATION)
    output = tmp_path / "out.sql"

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
    assert '"gross"' not in sql
    assert '(CAST("amount" AS bigint) + "tax") > 0' in sql
    assert 'CAST("amount" AS bigint) + "tax" AS "gross_value"' in sql
    assert "WITH " not in sql.upper()
    assert "FROM (SELECT" not in sql.upper()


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
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    let net = orders.gross\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2102",
        ),
        # Two `let` lines of one name are the query-local naming check's
        # duplicate (PIE-S2604), before semantic analysis.
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    let gross = amount - tax\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2604",
        ),
        (
            "    from orders\n"
            "    let gross = gross + tax\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
        ),
    ],
)
def test_unsupported_let_emit_sql_json_and_output_fail_closed(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    expected_code: str,
) -> None:
    path = _write_source(tmp_path, "unsupported.pietto", "query bad:\n" + body)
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
    assert expected_code in [diagnostic["code"] for diagnostic in diagnostics]
    assert not missing_output.exists()

    existing_output = _write_text(tmp_path, "existing.sql", "original SQL\n")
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
    assert expected_code in text_failure.err
    assert existing_output.read_text(encoding="utf-8") == "original SQL\n"


def test_supported_let_explain_text_and_json_preserve_artifact_v1(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_source(tmp_path, "supported.pietto", SUPPORTED_RELATION)

    assert cli.main(["explain", str(path)]) == 0
    text_output = capsys.readouterr()
    assert text_output.err == ""
    assert "Semantic Metadata Artifact v1\n" in text_output.out
    assert "schema_version: 1\n" in text_output.out
    assert "let_scopes" not in text_output.out

    assert cli.main(["explain", str(path), "--format", "json"]) == 0
    document = _read_json(capsys)
    assert tuple(document) == EXPLAIN_JSON_KEYS
    assert document["artifact"] == "Semantic Metadata Artifact v1"
    assert document["schema_version"] == 1
    assert document["command"] == "explain"
    assert document["ok"] is True
    assert document["diagnostics"] == []
    metadata = cast(dict[str, object], document["metadata"])
    assert tuple(metadata) == METADATA_KEYS
    assert "let_scopes" not in json.dumps(document)


def test_unsupported_let_explain_json_fails_without_metadata(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_source(
        tmp_path,
        "unsupported.pietto",
        "query bad:\n"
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


def test_non_let_cli_json_metadata_shape_remains_stable(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_source(
        tmp_path,
        "plain.pietto",
        "query plain_orders:\n    from orders\n    select:\n        amount\n",
        NULLABLE_TAX_PREFIX,
    )

    assert cli.main(["check", str(path), "--format=json"]) == 0
    check_document = _read_json(capsys)
    assert tuple(check_document) == CHECK_JSON_KEYS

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
    emit_document = _read_json(capsys)
    assert tuple(emit_document) == EMIT_JSON_KEYS

    assert cli.main(["explain", str(path), "--format=json"]) == 0
    explain_document = _read_json(capsys)
    assert tuple(explain_document) == EXPLAIN_JSON_KEYS
    assert explain_document["artifact"] == "Semantic Metadata Artifact v1"
    assert explain_document["schema_version"] == 1
    assert explain_document["command"] == "explain"
    assert explain_document["ok"] is True
    assert "let_scopes" not in json.dumps(explain_document)
    assert tuple(cast(dict[str, object], explain_document["metadata"])) == (
        METADATA_KEYS
    )


_WALK = """query visits:
    let walk:
        recursive union all limit 2 as paths:
            anchor (orders.status, orders.id)
            step (orders.status, orders.id), (orders.status, orders.amount)
"""


def test_explain_keeps_walks_local_and_hides_the_expansion(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = (
        _WALK
        + """    from walk
    select walk.vertex_1, vertex_2, depth, path_0_1

table first_visit:
    let walk:
        recursive union distinct as distances:
            anchor "private_start$let$"
            step "private_start$let$", "private_end"
    from walk
    select vertex, distance
"""
    )
    prefix = SOURCE_PREFIX.replace('"orders"', '"private_table"')
    path = _write_source(tmp_path, "walks.pietto", source, prefix)
    assert cli.main(["explain", str(path), "--format=json"]) == 0
    result = capsys.readouterr()
    assert result.err == ""
    document = json.loads(result.out)
    assert tuple(document) == EXPLAIN_JSON_KEYS
    metadata = document["metadata"]
    assert tuple(metadata) == (*METADATA_KEYS, "walks")
    assert [d["name"] for d in metadata["definitions"]] == [
        "Order",
        "orders",
        "visits",
        "first_visit",
    ]
    assert [s["name"] for s in metadata["sources"]] == ["orders"]
    visits, first = metadata["walks"]
    assert visits == {
        "owner": "visits",
        "name": "walk",
        "quantifier": "all",
        "limit": 2,
        "output": "paths",
        "vertex_width": 2,
        "anchor": ["orders.status", "orders.id"],
        "step_from": ["orders.status", "orders.id"],
        "step_to": ["orders.status", "orders.amount"],
        "location": {
            "path": str(path),
            "line": 8,
            "column": 5,
            "end_line": 11,
            "end_column": len(_WALK.splitlines()[-1]) + 1,
        },
    }
    assert (first["owner"], first["name"], first["location"]["line"]) == (
        "first_visit",
        "walk",
        16,
    )
    assert (first["quantifier"], first["limit"], first["output"]) == (
        "distinct",
        None,
        "distances",
    )
    assert first["vertex_width"] == 1
    assert first["anchor"] == first["step_from"] == first["step_to"] == []
    rows, distances = metadata["relations"]
    for relation in (rows, distances):
        assert relation["input"] == {"name": "walk", "kind": "table"}
        assert relation["lineage"][0]["field_leaves"][0]["relation"] == "walk"
    assert [f["name"] for f in distances["input_schema"]["fields"]] == [
        "vertex",
        "distance",
    ]
    assert rows["projections"][0]["field_leaves"][0]["qualifier"] == ["walk"]
    assert cli.main(["explain", str(path)]) == 0
    text = capsys.readouterr()
    assert text.err == ""
    assert "visits.walk: union all limit 2 output=paths vertex_width=2" in text.out
    assert "step: orders.status, orders.id -> orders.status, orders.amount" in text.out
    assert (
        "first_visit.walk: union distinct output=distances vertex_width=1" in text.out
    )
    for hidden in ("$let", "$walk", "private_start", "private_end", "private_table"):
        assert hidden not in text.out and hidden not in result.out


def test_walk_explain_maps_group_aggregate_and_order_reads(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    body = _WALK.replace("2 as paths", "0").replace("orders.status", "orders.id") + (
        "    from walk\n    group by vertex_1\n"
        "    select vertex_1, first_depth = min(depth)\n    order by vertex_1\n"
    )
    path = _write_source(tmp_path, "group.pietto", body)
    assert cli.main(["explain", str(path), "--format=json"]) == 0
    document = json.loads(capsys.readouterr().out)
    (walk,) = document["metadata"]["walks"]
    assert (walk["limit"], walk["output"]) == (0, "visits")
    assert walk["anchor"] == walk["step_from"] == ["orders.id", "orders.id"]
    (relation,) = document["metadata"]["relations"]
    query = relation["query"]
    assert query["group_keys"][0]["relation"] == "walk"
    assert query["order_by"][0]["field_leaves"][0]["relation"] == "walk"
    (argument,) = relation["aggregates"][0]["arguments"]
    assert argument["field_leaves"][0]["relation"] == "walk"


@pytest.mark.parametrize(
    ("body", "stage", "expected"),
    [
        (
            "    from walk\n    inner join orders on walk.vertex_2 == orders.id\n"
            "    select walk.vertex_1\n",
            "ir",
            [("PIE-I1000", 7, 1)],
        ),
        (
            "    from walk\n    group by rollup(vertex_1)\n"
            "    select vertex_1, n = count()\n",
            "ir",
            [("PIE-I1000", 7, 1)],
        ),
        (
            "    let other:\n        from walk\n        select vertex_1\n"
            "    from other\n    select vertex_1\n",
            "semantic",
            [("PIE-S2345", 8, 5), ("PIE-S2345", 12, 5)],
        ),
        (
            "    from walk\n    select vertex_1\n"
            "table example:\n    values (id: Int):\n        (1)\n",
            "semantic",
            [("PIE-S2345", 8, 5), ("PIE-S2347", 15, 5)],
        ),
        (
            "    from walk\n    select vertex_1\n"
            "query merged:\n    union all visits, visits\n",
            "semantic",
            [("PIE-S2345", 8, 5)],
        ),
        ("    from walk\n    select edge_key\n", "semantic", [("PIE-S2102", 13, 12)]),
    ],
)
def test_walk_explain_keeps_other_refusals_without_partial_metadata(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    stage: str,
    expected: list[tuple[str, int, int]],
) -> None:
    path = _write_source(tmp_path, "refused.pietto", _WALK + body)
    assert cli.main(["explain", str(path), "--format=json"]) == 1
    result = capsys.readouterr()
    assert result.err == "" and "$let" not in result.out and "$walk" not in result.out
    document = json.loads(result.out)
    assert "metadata" not in document
    assert document["error"]["stage"] == stage
    assert [
        (d["code"], d["location"]["line"], d["location"]["column"])
        for d in document["diagnostics"]
    ] == expected


def _write_source(
    tmp_path: Path,
    filename: str,
    relation_source: str,
    prefix: str = SOURCE_PREFIX,
) -> Path:
    return _write_text(tmp_path, filename, prefix + relation_source)


def _write_text(tmp_path: Path, filename: str, content: str) -> Path:
    path = tmp_path / filename
    path.write_text(content, encoding="utf-8")
    return path


def _read_json(capsys: pytest.CaptureFixture[str]) -> dict[str, object]:
    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.endswith("\n")
    assert not captured.out.endswith("\n\n")
    return cast(dict[str, object], json.loads(captured.out))

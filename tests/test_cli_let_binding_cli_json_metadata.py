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


def test_table_distances_and_local_reads_hide_every_walk_layer(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    body = _WALK.replace("all limit 2 as paths", "distinct as distances")
    path = _write_source(
        tmp_path,
        "distance.pietto",
        body
        + """    let local:
        from orders
        select id
    from local
    left join walk on local.id == walk.vertex_2
    select local.id, walk.distance
""",
    )
    assert cli.main(["explain", str(path), "--format=json"]) == 0
    result = capsys.readouterr()
    metadata = json.loads(result.out)["metadata"]
    (walk,) = metadata["walks"]
    assert (walk["quantifier"], walk["limit"], walk["output"]) == (
        "distinct",
        None,
        "distances",
    )
    (relation,) = metadata["relations"]
    assert [i["name"] for i in relation["inputs"]] == ["local", "walk"]
    fields = relation["inputs"][1]["schema"]["fields"]
    assert [f["name"] for f in fields] == ["vertex_1", "vertex_2", "distance"]
    (local,) = metadata["locals"]
    assert local["name"] == "local" and local["owner"] == "visits"
    assert cli.main(["explain", str(path)]) == 0
    text = capsys.readouterr().out
    assert "visits.local (table)" in text
    assert "visits.walk: union distinct output=distances" in text
    for hidden in ("$let", "$walk", "bucket"):
        assert hidden not in text and hidden not in result.out


def test_local_joins_trace_walk_and_source_reads_without_exposing_the_expansion(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = _write_source(
        tmp_path,
        "combined.pietto",
        _WALK
        + """    let chosen:
        from walk
        inner join orders on walk.vertex_2 == orders.id
        select walk.vertex_1, orders.amount
    from chosen
    select vertex_1, amount

table repeated:
    let chosen:
        from later
        select id
    let later:
        from orders
        select id
    from chosen
    select id
""",
    )
    assert cli.main(["explain", str(path), "--format=json"]) == 0
    out = capsys.readouterr()
    assert out.err == "" and "$let" not in out.out and "$walk" not in out.out
    metadata = json.loads(out.out)["metadata"]
    assert tuple(metadata) == (*METADATA_KEYS, "walks", "locals")
    assert [r["name"] for r in metadata["relations"]] == ["visits", "repeated"]
    assert [(r["owner"], r["name"]) for r in metadata["locals"]] == [
        ("visits", "chosen"),
        ("repeated", "chosen"),
        ("repeated", "later"),
    ]
    assert [r["input"]["name"] for r in metadata["locals"]] == [
        "walk",
        "later",
        "orders",
    ]
    chosen = metadata["locals"][0]
    assert chosen["location"]["line"] == 12
    assert [(i["kind"], i["name"]) for i in chosen["inputs"]] == [
        ("table", "walk"),
        ("source", "orders"),
    ]
    join = chosen["joins"][0]
    assert (join["kind"], join["location"]["line"], join["location"]["column"]) == (
        "inner",
        14,
        9,
    )
    assert [r["input"] for r in metadata["relations"]] == [
        {"name": "chosen", "kind": "table"},
        {"name": "chosen", "kind": "table"},
    ]
    assert cli.main(["explain", "--lineage", str(path), "--format=json"]) == 0
    traced = json.loads(capsys.readouterr().out)["relations"]
    vertex, amount = traced[0]["outputs"]
    (value,) = vertex["values"]
    assert (value["leaf"]["source"], value["leaf"]["field"]) == ("orders", "status")
    assert [(h["name"], h["location"]["line"]) for h in value["hops"]] == [
        ("chosen", 17),
        ("walk", 15),
    ]
    assert amount["values"][0]["leaf"]["field"] == "amount"
    assert traced[1]["outputs"][0]["values"][0]["leaf"]["field"] == "id"


def test_plain_select_let_has_its_own_body_and_source_location(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = """query report:
    let prepared:
        from orders
        select total = amount + tax
    from prepared
    select total
"""
    path = _write_source(tmp_path, "prepared.pietto", source)
    assert cli.main(["explain", str(path), "--format=json"]) == 0
    metadata = json.loads(capsys.readouterr().out)["metadata"]
    assert tuple(metadata) == (*METADATA_KEYS, "locals")
    (relation,) = metadata["relations"]
    (local,) = metadata["locals"]
    assert (local["owner"], local["name"], local["kind"]) == (
        "report",
        "prepared",
        "table",
    )
    assert (local["location"]["line"], local["location"]["end_line"]) == (8, 10)
    assert relation["input_schema"] == local["output_schema"]
    assert "inputs" not in local and "joins" not in local
    assert [read["field"] for read in local["lineage"][0]["field_leaves"]] == [
        "amount",
        "tax",
    ]
    (leaf,) = relation["lineage"][0]["field_leaves"]
    assert (leaf["relation"], leaf["field"]) == ("prepared", "total")
    assert "input" not in leaf


@pytest.mark.parametrize(
    ("body", "code", "at"),
    [
        (
            "    let orders:\n        from orders\n        select id\n"
            "    from orders\n    select id\n",
            "PIE-S2001",
            (8, 5),
        ),
        (
            "    let prepared:\n        from later\n        select id\n"
            "    let later:\n        from prepared\n        select id\n"
            "    from prepared\n    select id\n",
            "PIE-S2302",
            (12, 9),
        ),
        (
            "    let chosen:\n        from orders\n        select id\n"
            "    from chosen\n    inner join orders on chosen.bad == orders.id\n"
            "    select chosen.id\n",
            "PIE-S2335",
            (12, 26),
        ),
        (
            "    let chosen:\n        from orders\n        select id\n"
            "    from chosen\n    where any(x.id == chosen.id for x in orders)\n"
            "    select id\n",
            "PIE-S2334",
            (12, 11),
        ),
    ],
)
def test_let_explain_locates_invalid_uses_before_describing_locals(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    code: str,
    at: tuple[int, int],
) -> None:
    path = _write_source(tmp_path, "invalid.pietto", "query report:\n" + body)
    assert cli.main(["explain", str(path), "--format=json"]) == 1
    result = capsys.readouterr()
    assert "$let" not in result.out and result.err == ""
    failure = json.loads(result.out)
    assert "metadata" not in failure and failure["error"]["stage"] == "semantic"
    (diagnostic,) = failure["diagnostics"]
    assert diagnostic["code"] == code
    place = diagnostic["location"]
    assert (place["line"], place["column"]) == at


def test_join_filters_keep_each_existence_binder_at_its_test(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = """query report:
    from orders
    let old = orders
    where any(x.id == orders.id for x in orders) and not any(x.tax == orders.id for x in orders)
    inner join old on old.amount == orders.amount
    select orders.id
"""
    path = _write_source(tmp_path, "filters.pietto", source)
    assert cli.main(["explain", str(path), "--format=json"]) == 0
    result = capsys.readouterr()
    assert "_pietto_any_" not in result.out
    (relation,) = json.loads(result.out)["metadata"]["relations"]
    assert relation["query"]["where"]["present"]
    assert [(i["binding"], i["visible"]) for i in relation["inputs"]] == [
        ("orders", True),
        ("x", False),
        ("x", False),
        ("old", True),
    ]
    semi, anti, final = relation["joins"]
    assert [j["kind"] for j in (semi, anti, final)] == ["semi", "anti", "inner"]
    for join, ordinal in ((semi, 1), (anti, 2)):
        leaf = join["condition"]["field_leaves"][0]
        assert (leaf["input"], leaf["qualifier"]) == (ordinal, ["x"])
        assert join["location"]["line"] == 10
    assert semi["location"]["column"] < anti["location"]["column"]
    assert cli.main(["explain", str(path)]) == 0
    text = capsys.readouterr().out
    assert "_pietto_any_" not in text
    assert "semi join 0 -> 1 at 10:11: reads=x:orders.id" in text
    assert "anti join 0 -> 2 at 10:54: reads=x:orders.tax" in text


@pytest.mark.parametrize(
    ("kind", "extends"),
    [("inner", []), ("left", [1]), ("right", [0]), ("full", [0, 1]), ("cross", [])],
)
def test_join_metadata_distinguishes_bindings_and_null_extended_inputs(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    kind: str,
    extends: list[int],
) -> None:
    on = (
        ""
        if kind == "cross"
        else ' on orders.id == peer.id and peer.status != "hidden"'
    )
    path = _write_source(
        tmp_path,
        "self.pietto",
        "query peers:\n    from orders\n    let peer = orders\n"
        f"    {kind} join peer{on}\n    select lhs = orders.id, rhs = peer.id\n",
        SOURCE_PREFIX.replace('"orders"', '"private_table"'),
    )
    assert cli.main(["explain", str(path), "--format=json"]) == 0
    result = capsys.readouterr()
    assert result.err == ""
    metadata = json.loads(result.out)["metadata"]
    assert tuple(metadata) == METADATA_KEYS
    (relation,) = metadata["relations"]
    assert [(i["ordinal"], i["binding"], i["visible"]) for i in relation["inputs"]] == [
        (0, "orders", True),
        (1, "peer", True),
    ]
    for item in relation["inputs"]:
        assert item["name"] == "orders" and item["schema"] == relation["input_schema"]
    (join,) = relation["joins"]
    assert (join["kind"], join["source_input"], join["target_input"]) == (kind, 0, 1)
    origin, target = relation["inputs"]
    assert (origin["location"]["line"], origin["location"]["column"]) == (8, 5)
    assert target["location"] == join["location"]
    assert join["null_extends"] == extends and join["latest"] is None
    if kind == "cross":
        assert join["condition"] is None
    else:
        reads = join["condition"]["field_leaves"]
        assert [(r["input"], r["field"]) for r in reads] == [
            (0, "id"),
            (1, "id"),
            (1, "status"),
        ]
        assert all(r["location"]["line"] == 10 for r in reads)
    for i, output in enumerate(relation["lineage"]):
        (leaf,) = output["field_leaves"]
        assert (leaf["relation"], leaf["input"], leaf["field"]) == ("orders", i, "id")
        assert leaf["location"]["line"] == 11
        assert leaf["qualifier"] == [relation["inputs"][i]["binding"]]
        nullable = "nullable" if i in extends else "non_null"
        field = relation["output_schema"]["fields"][i]
        assert field["nullability"] == field["type"]["nullability"] == nullable
        assert relation["projections"][i]["type"]["nullability"] == nullable
    assert cli.main(["explain", str(path)]) == 0
    text = capsys.readouterr().out
    assert "input 1: orders (source) as peer" in text
    assert f"{kind} join 0 -> 1 at 10:5" in text
    for private in ("hidden", "private_table"):
        assert private not in result.out and private not in text


def test_asof_explain_locates_the_latest_matching_column(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = """shape Rate:
    day: Date
    shop: Int
    price: Int
    rate_key = unique(shop, day)
source rates: Rate = postgres.table("rates")
query latest:
    from rates
    let earlier = rates
    asof left join earlier on rates.shop == earlier.shop and rates.day >= earlier.day
    select rates.day, earlier.price
"""
    path = _write_text(tmp_path, "latest.pietto", source)
    assert cli.main(["explain", str(path), "--format=json"]) == 0
    (relation,) = json.loads(capsys.readouterr().out)["metadata"]["relations"]
    (join,) = relation["joins"]
    latest = join["latest"]
    assert (join["kind"], latest["input"], latest["field"]) == ("left", 1, "day")
    assert latest["qualifier"] == ["earlier"]
    at = latest["location"]
    assert at["line"] == 10
    assert (
        source.splitlines()[9][at["column"] - 1 : at["end_column"] - 1] == "earlier.day"
    )


@pytest.mark.parametrize(
    ("body", "stage", "expected"),
    [
        (
            "    from walk\n    group by rollup(vertex_1)\n"
            "    select vertex_1, n = count()\n",
            "ir",
            [("PIE-I1000", 7, 1)],
        ),
        (
            "    let other:\n        from walk\n        select vertex_1\n"
            "    from walk\n    select vertex_1\n",
            "semantic",
            [("PIE-S2359", 12, 5)],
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

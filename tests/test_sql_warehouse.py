"""Native warehouse SQL is read-only. These tests use no credentials or network."""

from __future__ import annotations

import json
import sqlite3
from collections import Counter
from contextlib import closing
from pathlib import Path
from typing import Any, TypedDict

import pytest

from _pietto_cli_public import emit_sql, run
from pietto import compiler, execution

EXAMPLE = Path(__file__).resolve().parents[1] / "examples" / "projects" / "bigquery"
TARGETS = ("bigquery", "snowflake", "trino", "redshift")
STORAGE = {
    "bigquery": ("INT64", "STRING", "BOOL"),
    "snowflake": ("NUMBER(19,0)", "VARCHAR", "BOOLEAN"),
    "redshift": ("BIGINT", "VARCHAR", "BOOLEAN"),
    "trino": ("BIGINT", "VARCHAR", "BOOLEAN"),
}
BINARY = {
    "bigquery": "CAST(t0.`region` AS BYTES)",
    "snowflake": """TO_BINARY(t0."region", 'UTF-8')""",
    "trino": 'to_utf8(t0."region")',
    "redshift": """TO_VARBYTE(t0."region", 'utf8')""",
}


def local_table(target: str) -> str:
    # GoogleSQL quotes a table path as a unit. SQLite reads this as one name.
    return '"main.sales"' if target == "bigquery" else '"sales"'


def project(root: Path, target: str, namespace: str = "main") -> dict[str, Any]:
    """The example with its connector and physical types chosen independently."""
    (root / "pietto.toml").write_bytes((EXAMPLE / "pietto.toml").read_bytes())
    text = (EXAMPLE / "sales.pietto").read_text(encoding="utf-8")
    source = text.replace("bigquery.table", target + ".table").replace(
        "example-project.shop", namespace
    )
    (root / "sales.pietto").write_text(source, encoding="utf-8")
    doc = json.loads((EXAMPLE / "contract.json").read_bytes())
    doc["target"]["family"] = target
    [table] = doc["sources"]
    table["relation"]["namespace"] = namespace
    types = dict(zip(("int64", "utf8", "boolean"), STORAGE[target], strict=True))
    for field in table["fields"]:
        data = field["representation"]
        data["storage"]["kind"] = types[data["domain"]["kind"]]
    contract(root, doc)
    return doc


def contract(root: Path, doc: dict[str, Any]) -> None:
    (root / "contract.json").write_bytes(json.dumps(doc).encode())


class Selection(TypedDict):
    module: str
    kind: str
    name: str
    dialect: str
    emission_contract: str


def selection(target: str, name: str = "recent") -> Selection:
    return Selection(
        module="sales.pietto",
        kind="query",
        name=name,
        dialect=target,
        emission_contract="contract.json",
    )


def options(target: str) -> list[str]:
    return [
        arg
        for key, value in selection(target).items()
        for arg in ("--" + key.replace("_", "-"), str(value))
    ]


@pytest.mark.parametrize("target", TARGETS)
def test_example_file_project_python_and_capabilities(
    tmp_path: Path, target: str
) -> None:
    cloud = "example-project" if target == "bigquery" else "warehouse"
    root = tmp_path
    doc = project(root, target, cloud + ".shop")
    source = root / "sales.pietto"
    file = run("emit-sql", source, "--dialect", target, "--format", "json")
    assert (file.code, file.err) == (0, b"")
    statements = {a["name"]: a["sql"] for a in file.json["artifacts"]}
    assert statements.keys() == {"grouped", "recent"}
    table = (
        "`example-project.shop.sales`"
        if target == "bigquery"
        else '"warehouse"."shop"."sales"'
    )
    assert f"FROM {table} AS t0" in statements["recent"]
    assert "DESC NULLS LAST" in statements["recent"]
    assert BINARY[target] in statements["grouped"].split("GROUP BY ")[1].splitlines()[0]
    batch = compiler.compile_all_sql(
        root, dialect=target, emission_contract="contract.json"
    )
    assert batch.status == "VERIFIED"
    assert len(json.loads(batch.document)["items"]) == 2
    for item in json.loads(batch.document)["items"]:
        name = item["owner"]["name"]
        single = compiler.compile_sql(root, **selection(target, name))
        data = json.loads(single.document)
        assert item["document"] == data
        assert data["format"] == "pietto.warehouse-sql.v1"
        assert data["request"]["contract"] == doc
        assert data["target"] == dict(family=target, release="offline", environment=[])
        assert data["requirements"] == [{"kind": "offline_only"}]
        assert data["sql"] == statements[name]
        assert [c["ordinal"] for c in data["columns"]] == list(
            range(len(data["columns"]))
        )
        assert [c["nullable"] for c in data["columns"]] == (
            [False, False, True] if name == "recent" else [False, False, True, False]
        )
        if name == "recent":
            assert [c["label"] for c in data["columns"]] == ["id", "region", "n"]
            cmd = run(
                "emit-sql", "--project", root, *options(target), "--format", "json"
            )
            assert (cmd.code, cmd.out, cmd.err) == (0, single.document, b"")
    report = run(
        "capabilities", "--project", root, *options(target), "--format", "json"
    )
    assert report.code == 0 and report.json["sql_emission"]["status"] == "VERIFIED"
    for key in ("execution", "result_reading"):
        assert report.json[key] == {"limitation": "unsupported"}
    assert b"SELECT" not in report.out
    # A compile-only choice cannot open an execution route or emit a change.
    with pytest.raises(execution.RequestRejected):
        execution.compile_query(root, **selection(target))
    assert run("emit-change", source, "--name", "recent", "--dialect", target).code == 2
    check = run(
        "emit-sql", source, "--dialect", target, "--kind", "check", "--format", "json"
    )
    assert check.code != 0 and not check.json["artifacts"]


READS = """
query filtered:
    from sales
    where active
    select id, amount

query pairs:
    from filtered
    left join sales on filtered.id == sales.id and sales.amount > 0
    select:
        sale_id = filtered.id
        own = filtered.amount
        linked = sales.amount
    order by sale_id, own asc nulls first, linked desc

query sizes:
    from sales
    select:
        rows = count()
        valued = count(amount)
        customers = count_distinct(id)

query repeated:
    let copy = sales
    from sales
    left join copy on sales.id == copy.id
    select:
        sale_id = sales.id
        n = copy.amount
    order by sale_id, n desc

query prices:
    from sales
    where amount is not None
    group by id
    select:
        id
        rows = count()
        peak = max(amount)
    order by peak desc, id
    limit 2
"""


@pytest.mark.parametrize("target", TARGETS)
def test_numeric_subset_runs_unchanged_with_independent_rows(
    tmp_path: Path, target: str
) -> None:
    """Run the common SQL subset directly. No text-function or vendor emulation."""
    doc = project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    text = src.read_text(encoding="utf-8").split("query recent:")[0] + READS
    src.write_text(text, encoding="utf-8")
    # Change the physical spellings and reorder the mapping independently of the shape.
    fields = doc["sources"][0]["fields"]
    fields.reverse()
    for f in fields:
        f["column"] = "raw_" + f["name"]
    contract(tmp_path, doc)
    file = run("emit-sql", src, "--dialect", target, "--format", "json")
    assert file.code == 0, file.json
    batch = compiler.compile_all_sql(
        tmp_path, dialect=target, emission_contract="contract.json"
    )
    assert batch.status == "VERIFIED", batch.document
    expected = {
        "filtered": [(1, None), (1, 8), (3, -2)],
        "pairs": [(1, None, 8), (1, None, 4), (1, 8, 8), (1, 8, 4), (3, -2, None)],
        "sizes": [(5, 4, 3)],
        "repeated": [(1, n) for n in [8] * 3 + [4] * 3 + [None] * 3]
        + [(2, 13), (3, -2)],
        "prices": [(2, 1, 13), (1, 2, 8)],
    }
    plans = {
        a["owner"]["name"]: a["document"]["sql"]
        for a in json.loads(batch.document)["items"]
    }
    files = {a["name"]: a["sql"] for a in file.json["artifacts"]}
    assert files.keys() == plans.keys() == expected.keys()
    for scripts, prefix in ((files, ""), (plans, "raw_")):
        with closing(sqlite3.connect(":memory:")) as db:
            table = local_table(target)
            db.execute(
                f"CREATE TABLE {table} ({prefix}id INTEGER, {prefix}region TEXT, {prefix}amount INTEGER, {prefix}active INTEGER)"
            )
            db.executemany(
                f"INSERT INTO {table} VALUES (?,?,?,?)",
                [
                    (1, "a", None, 1),
                    (1, "a", 4, 0),
                    (1, "b", 8, 1),
                    (2, "b", 13, 0),
                    (3, "c", -2, 1),
                ],
            )
            for name, stmt in scripts.items():
                rows = db.execute(stmt).fetchall()
                if name == "filtered":
                    assert set(rows) == set(expected[name]) and len(rows) == 3
                else:
                    assert rows == expected[name], stmt


@pytest.mark.parametrize("target", TARGETS)
def test_contract_rejections_agree_with_physical_lineage(
    tmp_path: Path, target: str
) -> None:
    doc = project(tmp_path, target)

    def lineage() -> Any:
        return json.loads(
            compiler.lineage(project=tmp_path, emission_contract="contract.json")
        )

    assert lineage()["cli_errors"] == []
    [table] = doc["sources"]
    field = table["fields"][0]
    representation = field["representation"]
    for obj, key, bad in [
        (doc["target"], "release", "preview"),
        (table["relation"], "namespace", "other"),
        (table["relation"], "name", "returns"),
        (table, "fields", table["fields"][:-1]),
        (field, "column", "region"),
        (field, "ordinal", True),
        (field, "column", "bad column"),
        (representation["domain"], "kind", "date"),
        (representation["storage"], "kind", "VARCHAR"),
        (representation, "nullable", True),
    ]:
        was = obj[key]
        obj[key] = bad
        contract(tmp_path, doc)
        result = compiler.compile_sql(tmp_path, **selection(target))
        failure = json.loads(result.document)
        assert result.status == "INPUT_REJECTED" and failure["artifact"] is None
        assert failure["cli_errors"] and lineage()["cli_errors"], (key, bad)
        obj[key] = was
    contract(tmp_path, doc)
    assert compiler.compile_sql(tmp_path, **selection(target)).status == "VERIFIED"
    for rejected in (
        compiler.compile_sql(tmp_path, **selection(target), literal_policy="bind-safe"),
        compiler.compile_sql(tmp_path, **selection(target), rewrite_rules="v1"),
    ):
        assert (
            rejected.status == "BLOCKED"
            and not json.loads(rejected.document)["artifact"]
        )


@pytest.mark.parametrize("target", TARGETS)
def test_utf8_keys_and_literals_preserve_whitespace_and_spelling(
    tmp_path: Path, target: str
) -> None:
    project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    headers = src.read_text(encoding="utf-8").split("query recent:")[0]
    query = r"""query counted:
    from sales
    where region != "x'\\é" and region >= "a "
    group by region
    select:
        region
        n = count()
    having n > 1
    order by n desc, region
"""
    text = headers + query
    single = tmp_path / "single"
    single.mkdir()
    file = emit_sql(single, text, target, "--format", "json")
    assert file.code == 0, file.json
    [a] = file.json["artifacts"]
    sql = a["sql"]
    assert "78275cc3a9" in sql and "é" not in sql
    assert "HAVING (COUNT(*) > 1)" in sql and "'a '" in sql
    assert sql.count(BINARY[target]) == 4
    src.write_text(
        text
        + """
query exact:
    from sales
    select distinct region
    order by region
""",
        encoding="utf-8",
    )
    selected = compiler.compile_sql(tmp_path, **selection(target, "counted"))
    assert json.loads(selected.document)["sql"] == sql
    distinct = compiler.compile_sql(tmp_path, **selection(target, "exact"))
    sql = json.loads(distinct.document)["sql"]
    assert "GROUP BY " in sql and sql.count(BINARY[target]) == 2


@pytest.mark.parametrize("target", TARGETS)
def test_totals_accumulate_exactly_before_narrowing_and_default_to_zero(
    tmp_path: Path, target: str
) -> None:
    project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    base = src.read_text(encoding="utf-8").split("query recent:")[0]
    text = (
        base
        + """
query totals:
    from sales
    select total = sum(amount)
"""
    )
    src.write_text(text, encoding="utf-8")
    single = tmp_path / "single"
    single.mkdir()
    out = emit_sql(single, text, target, "--format", "json")
    assert out.code == 0, out.json
    [artifact] = out.json["artifacts"]
    sql = artifact["sql"]
    selection_args = selection(target, "totals")
    ordinary = compiler.compile_sql(tmp_path, **selection_args)
    data = json.loads(ordinary.document)
    assert data["sql"] == sql and data["columns"][0]["logical_type"] == dict(
        kind="builtin", name="Int", parameters=None
    )
    assert "COALESCE(" in sql and "SUM(CAST(t0." in sql
    if target == "snowflake":
        assert "NUMBER(38,0)" in sql and "AS NUMBER(19,0)" in sql
        assert f"BETWEEN {-(2**63)} AND {2**63 - 1} THEN 1 ELSE 0" in sql
    elif target == "bigquery":
        assert "AS BIGNUMERIC)) AS INT64), 0)" in sql
    else:
        assert "AS DECIMAL(38,0))) AS BIGINT), 0)" in sql
    # Use only inputs in SQLite's integer aggregate range here. This covers
    # NULL and empty input. Vendor-specific overflow checks are not SQLite's.
    with closing(sqlite3.connect(":memory:")) as db:
        table = local_table(target)
        db.execute(f"CREATE TABLE {table} (amount INTEGER)")
        for values, total in (([], 0), ([None], 0), ([2, 7, None, -5], 4)):
            db.execute(f"DELETE FROM {table}")
            db.executemany(f"INSERT INTO {table} VALUES (?)", [(x,) for x in values])
            assert db.execute(sql).fetchall() == [(total,)]


@pytest.mark.parametrize("target", TARGETS)
def test_decimal_precision_and_scale_follow_the_field_across_a_session(
    tmp_path: Path, target: str
) -> None:
    doc = project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    text = (
        header.replace("amount: Int", "amount: Decimal(12, 3)")
        + """
query prices:
    from sales
    group by id
    select id, high = max(amount)
"""
    )
    src.write_text(text, encoding="utf-8")
    kind = {"bigquery": "NUMERIC", "snowflake": "NUMBER"}.get(target, "DECIMAL")
    amount = doc["sources"][0]["fields"][2]["representation"]
    amount["storage"]["kind"] = kind + "(12,3)"
    amount["domain"]["kind"] = "decimal"
    contract(tmp_path, doc)
    dest = tmp_path / "file"
    dest.mkdir()
    out = emit_sql(dest, text, target, "--format", "json")
    assert out.code == 0, out.json
    [statement] = out.json["artifacts"]
    session = compiler.ProjectSession(tmp_path)
    for precision, scale in ((12, 3), (11, 3), (12, 2), (12, 3)):
        amount["storage"]["kind"] = f"{kind}({precision},{scale})"
        contract(tmp_path, doc)
        request = selection(target, "prices")
        fresh = compiler.compile_sql(tmp_path, **request)
        assert compiler.compile_sql(session, **request).document == fresh.document
        data = json.loads(fresh.document)
        if (precision, scale) == (12, 3):
            assert data["sql"] == statement["sql"]
            assert data["columns"][1]["logical_type"] == dict(
                kind="builtin", name="Decimal", parameters=dict(precision=12, scale=3)
            )
        else:
            assert fresh.status == "INPUT_REJECTED" and data["artifact"] is None
    for unsupported in ("Decimal", "Decimal(19, 3)", "Decimal(12, 10)"):
        bad = text.replace("Decimal(12, 3)", unsupported)
        rejected = emit_sql(dest, bad, target, "--format", "json")
        assert rejected.code == 1 and not rejected.json["artifacts"]


@pytest.mark.parametrize("target", TARGETS)
def test_unsupported_warehouse_shapes_have_no_statement(
    tmp_path: Path, target: str
) -> None:
    project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    purpose = tmp_path / "single"
    purpose.mkdir()
    top = src.read_text(encoding="utf-8").split("query recent:")[0] + "query recent:\n"
    for body in (
        "from sales\nselect:\n    calculated_sum = sum(amount * 2)",
        "from sales\nwhere id in (amount, 3)\nselect id",
        "from sales\nselect:\n    n = id + 1",
        "let s = sales\nfrom sales\nleft join s on s.id > sales.id\nselect sales.id",
        "let s = sales\nfrom sales\nleft join s on s.id == sales.id or sales.active\nselect sales.id",
    ):
        text = top + "    " + body.replace("\n", "\n    ") + "\n"
        result = emit_sql(purpose, text, target, "--format", "json")
        assert result.code == 1 and result.json["diagnostics"]
        assert not result.json["artifacts"]
        src.write_text(text, encoding="utf-8")
        statement = compiler.compile_sql(tmp_path, **selection(target))
        assert statement.status == "BLOCKED", statement.document
        assert json.loads(statement.document)["artifact"] is None
    text = top + "    from sales\n    select id\n"
    for changed in (
        text.replace("main.sales", "main.other name"),
        text.replace("main.sales", "other.catalog.shop.sales"),
        text.replace("main.sales", "_pietto_step_0"),
        text.replace(target + ".table", "postgres.table"),
    ):
        refused = emit_sql(purpose, changed, target, "--format", "json")
        assert refused.code and not refused.json["artifacts"]


@pytest.mark.parametrize("target", TARGETS)
def test_model_request_keeps_grain_and_metadata(tmp_path: Path, target: str) -> None:
    project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    with src.open("a", encoding="utf-8") as f:
        f.write(
            "\nmodel sales:\n    sale_count = count()\n    gross = sum(amount)\n"
            "\nexport model sales\n"
        )
    payload = dict(
        format="pietto.request.v1",
        module=src.name,
        model="sales",
        dimensions=["region"],
        measures=["sale_count", "gross"],
        where=["active"],
        order_by=["region"],
    )
    path = tmp_path / "request.json"
    path.write_bytes(json.dumps(payload).encode())
    cli = run(
        "emit-sql",
        "--project",
        tmp_path,
        "--request",
        path,
        "--dialect",
        target,
        "--emission-contract",
        "contract.json",
        "--format",
        "json",
    )
    session = compiler.ProjectSession(tmp_path)
    result = compiler.compile_request(
        session, request=path, dialect=target, emission_contract="contract.json"
    )
    assert (cli.code, cli.out) == (0, result.document)
    report = cli.json
    assert "WHERE " in report["sql"] and "COUNT(*)" in report["sql"]
    assert report["measures"]["group_keys"] == ["region"]
    assert "SUM(" in report["sql"]
    measures = report["measures"]["outputs"]
    assert [m["output"] for m in measures] == ["sale_count", "gross"]
    assert all(m["additive"] and not m["overlap_keys"] for m in measures)
    assert report["request"]["sources"][-1]["request"] == str(path)
    path.write_bytes(json.dumps(payload | {"where": ["not active"]}).encode())
    changed = compiler.compile_request(
        session, request=path, dialect=target, emission_contract="contract.json"
    )
    assert "NOT " in json.loads(changed.document)["sql"]

    # The MCP cursor ends on (count=2, amount=NULL, number=1). Another
    # group ties on both leading keys, followed by a non-NULL and a lower count.
    page = payload | dict(
        dimensions=["number = id", "amount"],
        measures=["rows = sale_count"],
        where=[],
        having=[
            "rows < 2 or (rows == 2 and "
            "(amount is not None or (amount is None and number > 1)))"
        ],
        order_by=[
            "rows desc nulls first",
            "amount asc nulls first",
            "number asc nulls first",
        ],
        limit=3,
    )
    path.write_bytes(json.dumps(page).encode())
    result = compiler.compile_request(
        session, request=path, dialect=target, emission_contract="contract.json"
    )
    assert result.status == "VERIFIED", result.document
    with closing(sqlite3.connect(":memory:")) as db:
        table = local_table(target)
        db.execute(
            f"CREATE TABLE {table} (id INTEGER, region TEXT, amount INTEGER, active INTEGER)"
        )
        db.executemany(
            f"INSERT INTO {table} VALUES (?, 'A', ?, 1)",
            [(1, None), (2, None), (1, 5)] * 2 + [(1, -5), (2, 2)],
        )
        assert db.execute(json.loads(result.document)["sql"]).fetchall() == [
            (2, None, 2),
            (1, 5, 2),
            (1, -5, 1),
        ]


@pytest.mark.parametrize("target", TARGETS)
def test_typed_filters_and_conditionals_agree_in_file_project_and_request(
    tmp_path: Path, target: str
) -> None:
    doc = project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    header = header.replace("amount: Int", "amount: Decimal(12, 3)").replace(
        "    active: Bool", "    active: Bool\n    sold: Date"
    )
    kind = {"snowflake": "NUMBER", "bigquery": "NUMERIC"}.get(target, "DECIMAL")
    fields = doc["sources"][0]["fields"]
    amount = fields[2]["representation"]
    amount["storage"]["kind"] = kind + "(12,3)"
    amount["domain"]["kind"] = "decimal"
    fields.append(
        dict(
            ordinal=4,
            name="sold",
            column="sold",
            representation=dict(
                storage=dict(kind="DATE"), domain=dict(kind="date"), nullable=False
            ),
        )
    )
    contract(tmp_path, doc)
    text = (
        header
        + """
query filtered:
    from sales
    where (
        id > -9223372036854775808 and -5 <= id <= 10
        and sold <= "2024-02-29" and amount > Decimal("-1.230")
        and region not in ("A", "a ", "é") and id in (-1, 0, 2)
    )
    select id, mark = 1 if active else 0
    order by id
"""
    )
    src.write_text(text, encoding="utf-8")
    dest = tmp_path / "file"
    dest.mkdir()
    single = emit_sql(dest, text, target, "--format", "json")
    assert single.code == 0, single.json
    [statement] = single.json["artifacts"]
    result = compiler.compile_sql(tmp_path, **selection(target, "filtered"))
    assert result.status == "VERIFIED", result.document
    sql = json.loads(result.document)["sql"]
    assert sql == statement["sql"]
    assert "'2024-02-29'" in sql and "'-1.230'" in sql
    assert "'-9223372036854775808'" in sql and "CASE WHEN" in sql
    assert " IN (-1, 0, 2)" in sql and BINARY[target] in sql
    assert "c3a9" in sql and "é" not in sql

    src.write_text(
        text + "\nmodel sales:\n    n = count()\n\nexport model sales\n",
        encoding="utf-8",
    )
    request = dict(
        format="pietto.request.v1",
        module=src.name,
        model="sales",
        dimensions=["sold"],
        measures=["n"],
        where=['sold <= "2024-02-29"', 'amount > Decimal("-1.230")'],
        order_by=["sold"],
        limit=3,
    )
    path = tmp_path / "request.json"
    path.write_bytes(json.dumps(request).encode())
    page = compiler.compile_request(
        tmp_path, request=path, dialect=target, emission_contract="contract.json"
    )
    assert page.status == "VERIFIED", page.document
    statement = json.loads(page.document)
    assert statement["columns"][0]["logical_type"]["name"] == "Date"
    assert "'2024-02-29'" in statement["sql"] and "'-1.230'" in statement["sql"]
    for invalid in (
        text.replace("2024-02-29", "2023-02-29"),
        text.replace("-1.230", "0.0000000001"),
        text.replace("-1, 0, 2", ", ".join(str(i) for i in range(129))),
    ):
        src.write_text(invalid, encoding="utf-8")
        rejected = compiler.compile_sql(tmp_path, **selection(target, "filtered"))
        assert rejected.status != "VERIFIED" and "sql" not in json.loads(
            rejected.document
        )
        file = emit_sql(dest, invalid, target, "--format", "json")
        assert file.code and not file.json["artifacts"]


@pytest.mark.parametrize("target", TARGETS)
def test_literal_graphs_preserve_empty_walks_nulls_and_path_counts(
    tmp_path: Path, target: str
) -> None:
    doc = project(tmp_path, target)
    doc["sources"] = []
    contract(tmp_path, doc)
    src = tmp_path / "sales.pietto"
    dest = tmp_path / "file"
    dest.mkdir()
    cases = [
        (
            "distinct",
            "anchor -9223372036854775808",
            [(-(2**63),), (1,), (None,)],
        ),
        ("distinct", "anchor", []),
        (
            "all limit 2",
            "anchor -9223372036854775808",
            [
                (-(2**63), 0),
                (1, 1),
                (1, 1),
                (-(2**63), 2),
                (-(2**63), 2),
                (None, 2),
                (None, 2),
            ],
        ),
    ]
    for mode, start, expected in cases:
        depth = ", depth" if mode.startswith("all") else ""
        text = f"""query walk:
    let path:
        recursive union {mode}:
            {start}
            step -9223372036854775808, 1
            step -9223372036854775808, 1
            step 1, -9223372036854775808
            step 1, None
            step None, 2
    from path
    select vertex{depth}
"""
        src.write_text(text, encoding="utf-8")
        single = emit_sql(dest, text, target, "--format", "json")
        assert single.code == 0, single.json
        [statement] = single.json["artifacts"]
        result = compiler.compile_sql(tmp_path, **selection(target, "walk"))
        assert result.status == "VERIFIED", result.document
        emitted = json.loads(result.document)
        sql = emitted["sql"]
        assert sql == statement["sql"] and "RECURSIVE" not in sql
        assert STORAGE[target][0] in sql
        assert [column["label"] for column in emitted["columns"]] == (
            ["vertex", "depth"] if depth else ["vertex"]
        )
        with closing(sqlite3.connect(":memory:")) as db:
            assert Counter(db.execute(sql)) == Counter(expected)

    project(tmp_path, target)
    source = src.read_text(encoding="utf-8").split("query recent:")[0]
    query = (
        source
        + """query walk:
    let path:
        recursive union distinct:
            anchor sales.id
            step sales.id, sales.amount
    from path
    select vertex
"""
    )
    src.write_text(query, encoding="utf-8")
    checked = compiler.compile_sql(tmp_path, **selection(target, "walk"))
    assert checked.status == "BLOCKED" and "sql" not in json.loads(checked.document)
    single = emit_sql(dest, query, target, "--format", "json")
    assert single.code and not single.json["artifacts"]

"""Native warehouse SQL is read-only. These tests use no credentials or network."""

from __future__ import annotations

import json
import re
import sqlite3
from collections import Counter
from contextlib import closing
from pathlib import Path
from typing import Any, TypedDict

import pytest

from _pietto_cli_public import emit_sql, run
from _pietto_repo_facts import REPOSITORY_FACTS
from _pietto_semantic_join_asof import CANONICAL, project_contract
from pietto import compiler, execution

EXAMPLE = REPOSITORY_FACTS.root / "examples" / "projects" / "bigquery"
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
    (root / "pietto.toml").write_bytes(
        REPOSITORY_FACTS.text(EXAMPLE / "pietto.toml").encode()
    )
    text = REPOSITORY_FACTS.text(EXAMPLE / "sales.pietto")
    source = text.replace("bigquery.table", target + ".table").replace(
        "example-project.shop", namespace
    )
    (root / "sales.pietto").write_text(source, encoding="utf-8")
    doc = json.loads(REPOSITORY_FACTS.text(EXAMPLE / "contract.json"))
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
    # Change only the input to SUM. Its widening and final range check
    # must survive both extremes of the conditional's domain.
    low, high = -(2**63), 2**63 - 1
    expr = f"sum({low} if active else {high})"
    src.write_text(text.replace("sum(amount)", expr), encoding="utf-8")
    result = compiler.compile_sql(tmp_path, **selection_args)
    assert result.status == "VERIFIED", result.document
    [conditional] = run("emit-sql", src, "--dialect", target, "--format", "json").json[
        "artifacts"
    ]
    quote = "`" if target == "bigquery" else '"'
    flag = f"t0.{quote}active{quote}"
    case = (
        f"(CASE WHEN {flag} THEN CAST('{low}' AS {STORAGE[target][0]}) ELSE {high} END)"
    )
    assert (
        conditional["sql"]
        == json.loads(result.document)["sql"]
        == sql.replace(f"t0.{quote}amount{quote}", case)
    )


@pytest.mark.parametrize("target", TARGETS)
def test_integer_cases_keep_all_groups_and_nullable_arithmetic(
    tmp_path: Path, target: str
) -> None:
    mapping = project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    src.write_text(
        header
        + """
query totals:
    from sales
    select total = sum(7 if active else -2)

query by_id:
    from sales
    group by id
    select id, n = sum(1 if active else 0), total = sum(7 if active else -2)
    order by id

query peaks:
    from sales
    group by id
    select id, high = max(3 if coalesce(amount, -1) >= 0 else 2)
    order by id

query arithmetic:
    from sales
    let quantity = amount
    select:
        id
        filled = coalesce(quantity, -33)
        written = amount if amount is not None else -33
        nullable_zero = amount * 0
        scaled = (1 if active else -2) * 2147483647 - 5 + 2
        endpoint = 9223372036854775806 + 1

query unmatched:
    let copy = sales
    from sales
    left join copy on sales.amount == copy.id
    select id = sales.id, other = coalesce(copy.id, -99)
""",
        encoding="utf-8",
    )
    for field in mapping["sources"][0]["fields"]:
        field["column"] = "raw_" + field["name"]
    contract(tmp_path, mapping)
    single = run("emit-sql", src, "--dialect", target, "--format", "json")
    assert single.code == 0, single.json
    batch = compiler.compile_all_sql(
        tmp_path, dialect=target, emission_contract="contract.json"
    )
    assert batch.status == "VERIFIED", batch.document
    plans = {
        i["owner"]["name"]: i["document"] for i in json.loads(batch.document)["items"]
    }
    assert [c["nullable"] for c in plans["arithmetic"]["columns"]] == [
        False,
        False,
        True,
        True,
        False,
        False,
    ]
    assert not plans["unmatched"]["columns"][1]["nullable"]
    files = {a["name"]: a["sql"] for a in single.json["artifacts"]}
    names = {"totals", "by_id", "peaks", "arithmetic", "unmatched"}
    assert files.keys() == plans.keys() == names
    for statements, prefix in (
        (files, ""),
        ({n: d["sql"] for n, d in plans.items()}, "raw_"),
    ):
        assert "SUM(CAST((CASE WHEN " in statements["totals"]
        with closing(sqlite3.connect(":memory:")) as db:
            table = local_table(target)
            db.execute(
                f"CREATE TABLE {table} ({prefix}id INTEGER, {prefix}amount INTEGER, {prefix}active INTEGER)"
            )
            assert db.execute(statements["totals"]).fetchall() == [(0,)]
            rows = [
                (1, None, False),
                (1, 2, False),
                (2, -(2**63), True),
                (2, 2**63 - 1, False),
            ]
            db.executemany(f"INSERT INTO {table} VALUES (?,?,?)", rows)
            assert db.execute(statements["totals"]).fetchall() == [(1,)]
            assert db.execute(statements["by_id"]).fetchall() == [(1, 0, -4), (2, 1, 5)]
            assert db.execute(statements["peaks"]).fetchall() == [(1, 3), (2, 3)]
            assert Counter(db.execute(statements["unmatched"])) == Counter(
                [(1, -99), (1, 2), (1, 2), (2, -99), (2, -99)]
            )
            expected = []
            for key, amount, active in rows:
                filled = amount if amount is not None else -33
                scaled = (1 if active else -2) * 2147483647 - 3
                expected.append(
                    (
                        key,
                        filled,
                        filled,
                        None if amount is None else 0,
                        scaled,
                        2**63 - 1,
                    )
                )
            assert Counter(db.execute(statements["arithmetic"])) == Counter(expected)


@pytest.mark.parametrize("target", TARGETS)
def test_ordered_windows_keep_ties_and_use_the_verified_input_columns(
    tmp_path: Path, target: str
) -> None:
    mapping = project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    header = header.replace(
        "    active: Bool", "    active: Bool\n    sale_key = unique(id)"
    )
    text = (
        header
        + """
query positions:
    from sales
    select:
        id
        seq = row_number() window(partition by active order by amount desc nulls first, id)
        dense = dense_rank() window(partition by active order by amount desc nulls first)
    order by id

query text_positions:
    from sales
    select:
        seq = row_number() window(partition by region order by id)
        dense = dense_rank() window(order by region)

query matched:
    let copy = sales
    from sales
    left join copy on sales.amount == copy.id
    select:
        sale_id = sales.id
        seq = row_number() window(partition by copy.active order by copy.amount desc nulls first, sales.id)
        dense = dense_rank() window(partition by sales.active order by sales.amount desc nulls first)
        filled = coalesce(copy.id, -33)
    order by sale_id
"""
    )
    src.write_text(text, encoding="utf-8")
    out = run("emit-sql", src, "--dialect", target, "--format", "json")
    assert out.code == 0, out.json
    files = {a["name"]: a["sql"] for a in out.json["artifacts"]}
    assert files["text_positions"].count(BINARY[target]) == 2
    mapping["sources"][0]["fields"][2]["column"] = "revenue"
    contract(tmp_path, mapping)
    result = compiler.compile_sql(tmp_path, **selection(target, "positions"))
    assert result.status == "VERIFIED", result.document
    doc = json.loads(result.document)
    assert doc["sql"] == files["positions"].replace("amount", "revenue")
    assert all(
        not c["nullable"] and c["logical_type"]["name"] == "Int" for c in doc["columns"]
    )
    assert doc["sql"].count(" DESC NULLS FIRST") == 2
    matched = compiler.compile_sql(tmp_path, **selection(target, "matched"))
    assert matched.status == "VERIFIED", matched.document
    joined = json.loads(matched.document)["sql"]
    assert joined == files["matched"].replace("amount", "revenue")
    lineage = json.loads(
        compiler.lineage(project=tmp_path, emission_contract="contract.json")
    )
    [relation] = [r for r in lineage["relations"] if r["name"] == "matched"]
    assert [
        (r["role"], r["leaf"]["physical"]["column"])
        for r in relation["outputs"][1]["rows"]
    ] == [
        ("window_partition", "active"),
        ("window_order", "revenue"),
        ("window_order", "id"),
    ]
    with closing(sqlite3.connect(":memory:")) as db:
        table = local_table(target)
        db.execute(
            f"CREATE TABLE {table} (id INTEGER, revenue INTEGER, active INTEGER)"
        )
        db.executemany(
            f"INSERT INTO {table} VALUES (?,?,?)",
            [(5, None, 1), (4, 8, 0), (1, 2, 1), (2, 8, 1), (3, 8, 1)],
        )
        assert db.execute(doc["sql"]).fetchall() == [
            (1, 4, 3),
            (2, 2, 2),
            (3, 3, 2),
            (4, 1, 1),
            (5, 1, 1),
        ]
        # The partition and first ordering key of seq come from the
        # optional copy. Its NULL-extended rows share a partition.
        db.execute(f"DELETE FROM {table}")
        db.executemany(
            f"INSERT INTO {table} VALUES (?,?,?)",
            [(1, None, 1), (2, 3, 1), (3, 2, 0), (4, 3, 0), (5, 9, 0), (6, 1, 1)],
        )
        assert db.execute(joined).fetchall() == [
            (1, 1, 1, -33),
            (2, 1, 2, 3),
            (3, 2, 3, 2),
            (4, 2, 2, 3),
            (5, 2, 1, -33),
            (6, 1, 3, 1),
        ]
    # Omitting only the tie breaker changes which visible id gets each number.
    src.write_text(
        text.split("query text_positions:")[0].replace("first, id)", "first)"),
        encoding="utf-8",
    )
    ambiguous = run("emit-sql", src, "--dialect", target, "--format", "json")
    assert "PIE-S2389" in ambiguous.codes and not ambiguous.json["artifacts"]
    refused = compiler.compile_sql(tmp_path, **selection(target, "positions"))
    assert refused.status == "BLOCKED"
    assert "PIE-S2389" in [
        d["code"] for d in json.loads(refused.document)["diagnostics"]
    ]


@pytest.mark.parametrize("target", TARGETS)
def test_rank_uses_input_cardinality_before_join_and_page_limits(
    tmp_path: Path, target: str
) -> None:
    project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    limited = """table limited:
    from sales
    select id, amount
    order by id, amount
    limit 10

"""
    query = """query recent:
    from limited
    select id, pos = rank() window(order by amount)
    order by pos, id
"""
    for source, bounded in (
        (limited + query, True),
        (
            "query recent:\n    from sales\n    select id\n"
            "    qualify rank() window(order by amount) == 1\n",
            False,
        ),
        (query.replace("from limited", "from sales") + "    limit 10\n", False),
        (
            limited
            + """query recent:
    from limited
    cross join sales
    select sale_id = limited.id, pos = rank() window(order by limited.amount)
    order by pos, sale_id
""",
            False,
        ),
    ):
        src.write_text(header + source, encoding="utf-8")
        out = run("emit-sql", src, "--dialect", target, "--format", "json")
        result = compiler.compile_sql(tmp_path, **selection(target))
        doc = json.loads(result.document)
        if target == "redshift" and not bounded:
            assert out.code == 1 and "recent" not in {
                a["name"] for a in out.json["artifacts"]
            }
            assert result.status == "BLOCKED" and doc["artifact"] is None
            assert "Redshift RANK" in doc["blockers"][0]["suggestion"]
            continue
        assert out.code == 0, out.json
        assert result.status == "VERIFIED", doc
        assert doc["sql"] == next(
            a["sql"] for a in out.json["artifacts"] if a["name"] == "recent"
        )
        assert doc["sql"].count("RANK() OVER (ORDER BY ") == 1
        if bounded:
            with closing(sqlite3.connect(":memory:")) as db:
                table = local_table(target)
                db.execute(f"CREATE TABLE {table} (id INTEGER, amount INTEGER)")
                db.executemany(
                    f"INSERT INTO {table} VALUES (?,?)", [(3, None), (2, 5), (1, 5)]
                )
                assert db.execute(doc["sql"]).fetchall() == [(1, 1), (2, 1), (3, 3)]


@pytest.mark.parametrize("target", TARGETS)
def test_window_neighbors_hidden_qualify_and_paging(
    tmp_path: Path, target: str
) -> None:
    doc = project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    src.write_text(
        header.replace("active: Bool", "active: Bool\n    sale_key = unique(id)")
        + """query neighbors:
    from sales
    let w = window(partition by active order by id)
    let earlier = window(partition by active order by id rows between 2 preceding and 1 preceding)
    select:
        id
        seq = row_number() window w
        bucket = ntile(2) window w
        prior = lag(amount, 1, 11) window w
        ahead = lead(amount, 1, 22) window w
        start_value = first_value(amount) window earlier
        end_value = last_value(amount) window earlier
        second = nth_value(amount, 2) window earlier
        n = count() window earlier
        known = count(amount) window earlier
        total = sum(amount) window earlier
        low = min(amount) window earlier
        high = max(amount) window earlier
    qualify seq <= 3 and (prior is None or prior >= 7)
    order by id

query winners:
    from sales
    select id
    qualify row_number() window(partition by active order by amount desc, id) == 1
    order by amount, id
    limit 1

query labels:
    from sales
    select prior = lag(region) window(order by id)
    order by prior
""",
        encoding="utf-8",
    )
    out = run("emit-sql", src, "--dialect", target, "--format", "json")
    assert out.code == 0, out.json
    files = {a["name"]: a["sql"] for a in out.json["artifacts"]}
    assert files["neighbors"].count("ROW_NUMBER()") == 1
    assert "ROWS BETWEEN 2 PRECEDING AND 1 PRECEDING" in files["neighbors"]
    assert ("LAG(1, 1)" in files["neighbors"]) == (target == "redshift")
    assert files["winners"].count("ROW_NUMBER()") == 1
    assert BINARY[target].replace("region", "v0") in files["labels"]
    doc["sources"][0]["fields"][2]["column"] = "revenue"
    contract(tmp_path, doc)
    batch = compiler.compile_all_sql(
        tmp_path, dialect=target, emission_contract="contract.json"
    )
    assert batch.status == "VERIFIED", batch.document
    results = {
        row["owner"]["name"]: row["document"]
        for row in json.loads(batch.document)["items"]
    }
    assert {name: data["sql"] for name, data in results.items()} == {
        name: sql.replace("amount", "revenue") for name, sql in files.items()
    }
    assert [c["label"] for c in results["winners"]["columns"]] == ["id"]
    assert [c["nullable"] for c in results["neighbors"]["columns"]] == [
        False,
        False,
        False,
        True,
        True,
        True,
        True,
        True,
        False,
        False,
        False,
        True,
        True,
    ]
    with closing(sqlite3.connect(":memory:")) as db:
        table = local_table(target)
        db.execute(f"CREATE TABLE {table}(id INTEGER, revenue INTEGER, active BOOLEAN)")
        db.executemany(
            f"INSERT INTO {table} VALUES(?,?,?)",
            [
                (6, None, False),
                (5, 7, False),
                (4, 4, True),
                (3, -2, True),
                (2, 8, True),
                (1, None, True),
            ],
        )
        assert db.execute(results["neighbors"]["sql"]).fetchall() == [
            (1, 1, 1, 11, 8, None, None, None, 0, 0, 0, None, None),
            (2, 2, 1, None, -2, None, None, None, 1, 0, 0, None, None),
            (3, 3, 2, 8, 4, None, 8, 8, 2, 1, 8, 8, 8),
            (5, 1, 1, 11, None, None, None, None, 0, 0, 0, None, None),
            (6, 2, 2, 7, 22, 7, 7, None, 1, 1, 7, 7, 7),
        ]
        assert db.execute(results["winners"]["sql"]).fetchall() == [(5,)]


@pytest.mark.parametrize("target", TARGETS)
def test_backward_asof_uses_keyed_dates_and_keeps_all_latest_rows(
    tmp_path: Path, target: str
) -> None:
    (tmp_path / "pietto.toml").write_bytes(
        REPOSITORY_FACTS.text(EXAMPLE / "pietto.toml").encode()
    )
    source = (
        CANONICAL.replace("postgres.table", target + ".table")
        .replace("shop.", "main.")
        .replace("Timestamp", "Date | None")
        .replace("product_id: Int", "product_id: Int | None")
        .replace(
            "orders.ordered_at >= price.valid_from",
            "price.valid_from <= orders.ordered_at",
        )
        .replace(
            "orders.product_id == price.product_id",
            "price.product_id == orders.product_id",
        )
    )
    doc = json.loads(project_contract())
    doc["target"] = {"family": target, "release": "offline"}
    doc["environment"] = []
    for table in doc["sources"]:
        table["selector"]["module"] = "sales.pietto"
        table["relation"]["namespace"] = "main"
        table["premises"] = []
        for field in table["fields"]:
            date = field["name"] in ("ordered_at", "valid_from")
            field["representation"] = {
                "storage": {"kind": "DATE" if date else STORAGE[target][0]},
                "domain": {"kind": "date" if date else "int64"},
                "nullable": date or field["name"] == "product_id",
            }
    contract(tmp_path, doc)
    src = tmp_path / "sales.pietto"
    # Include a violated uniqueness promise to catch accidental tie breaking.
    orders = [
        (1, 1, 1),
        (2, 1, 2),
        (3, 1, 3),
        (4, 1, 4),
        (5, 1, 7),
        (6, None, 3),
        (7, 1, None),
        (8, 2, 2),
        (9, 3, 2),
        (3, 1, 3),
    ]
    prices = [
        (1, 4, 40),
        (1, 2, 20),
        (None, 1, 10),
        (1, 2, 21),
        (2, 1, 80),
        (1, None, 90),
    ]
    matched = [
        (2, 20),
        (2, 21),
        (3, 20),
        (3, 21),
        (3, 20),
        (3, 21),
        (4, 40),
        (5, 40),
        (8, 80),
    ]
    absent = [(1, None), (6, None), (7, None), (9, None)]
    with closing(sqlite3.connect(":memory:")) as db:
        for name, fields, rows in (
            ("orders", "id, product_id, ordered_at", orders),
            ("prices", "product_id, valid_from, amount_cents", prices),
        ):
            sql_name = local_table(target).replace("sales", name)
            db.execute(f"CREATE TABLE {sql_name} ({fields}, private_column)")
            db.executemany(f"INSERT INTO {sql_name} ({fields}) VALUES(?,?,?)", rows)
        db.set_authorizer(
            lambda op, table, column, schema, trigger: (
                sqlite3.SQLITE_DENY
                if op == sqlite3.SQLITE_READ and column == "private_column"
                else sqlite3.SQLITE_OK
            )
        )
        for kind in ("left", "inner", "unkeyed"):
            text = source.replace("asof left", "asof " + kind)
            if kind == "unkeyed":
                text = source.replace(
                    "price.product_id == orders.product_id and ", ""
                ).replace("unique(product_id, valid_from)", "unique(valid_from)")
            src.write_text(text, encoding="utf-8")
            out = run("emit-sql", src, "--dialect", target, "--format", "json")
            single = compiler.compile_sql(tmp_path, **selection(target, "order_prices"))
            data = json.loads(single.document)
            if kind == "unkeyed":
                assert out.code == 1 and not out.json["artifacts"]
                assert single.status == "BLOCKED" and data["artifact"] is None
                continue
            assert out.code == 0, out.json
            [file] = out.json["artifacts"]
            assert single.status == "VERIFIED", data.get("blockers")
            assert data["sql"] == file["sql"]
            assert "LEAD(" in data["sql"] and "SELECT DISTINCT" in data["sql"]
            assert data["columns"][1]["nullable"] == (kind == "left")
            assert Counter(db.execute(data["sql"])) == Counter(
                matched + (absent if kind == "left" else [])
            )


@pytest.mark.parametrize("target", TARGETS)
def test_warehouse_window_peers_and_target_limits(tmp_path: Path, target: str) -> None:
    project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    header = header.replace("active: Bool", "active: Bool\n    sale_key = unique(id)")
    rows = "order by id rows between"
    whole = f"{rows} unbounded preceding and unbounded following"
    small = target != "snowflake"
    for value, spec, admits, expected in (
        ("count()", "order by amount", target != "redshift", [2, 2, 3]),
        (
            "count()",
            "order by amount groups between current row and current row",
            target != "redshift",
            [2, 2, 1],
        ),
        (
            "count()",
            "order by amount desc nulls first",
            target != "redshift",
            [3, 3, 1],
        ),
        ("count()", "order by amount, id", target != "redshift", [1, 2, 3]),
        (
            "count()",
            "order by amount range between current row and unbounded following",
            target != "redshift",
            [3, 3, 1],
        ),
        (
            "count()",
            "order by amount, id range between current row and unbounded following",
            target in ("snowflake", "trino"),
            [3, 2, 1],
        ),
        ("count()", f"{rows} 999 preceding and current row", True, [1, 2, 3]),
        ("count()", f"{rows} 1000 preceding and current row", small, [1, 2, 3]),
        ("count()", f"{rows} 500 preceding and 499 following", True, [3] * 3),
        ("count()", f"{rows} 500 preceding and 500 following", small, [3] * 3),
        ("count()", f"{rows} 1000 preceding and unbounded following", small, [3] * 3),
        ("count()", "", True, [3, 3, 3]),
        ("nth_value(id, 1000)", whole, True, [None] * 3),
        ("nth_value(id, 1001)", whole, target != "snowflake", [None] * 3),
    ):
        src.write_text(
            header + "query recent:\n    from sales\n"
            f"    select id, n = {value} window({spec})\n    order by id\n",
            encoding="utf-8",
        )
        out = run("emit-sql", src, "--dialect", target, "--format", "json")
        single = compiler.compile_sql(tmp_path, **selection(target))
        data = json.loads(single.document)
        if not admits:
            assert out.code == 1 and not out.json["artifacts"]
            assert single.status == "BLOCKED" and data["artifact"] is None
            continue
        assert out.code == 0, out.json
        [file] = out.json["artifacts"]
        assert single.status == "VERIFIED" and data["sql"] == file["sql"]
        with closing(sqlite3.connect(":memory:")) as db:
            table = local_table(target)
            db.execute(f"CREATE TABLE {table}(id INTEGER, amount INTEGER)")
            db.executemany(
                f"INSERT INTO {table} VALUES(?,?)", [(3, None), (2, 4), (1, 4)]
            )
            assert db.execute(data["sql"]).fetchall() == list(enumerate(expected, 1))


def both_ways(root: Path, target: str, text: str) -> dict[str, str]:
    """The statements of `text`, which its file and its project must agree on."""
    (root / "sales.pietto").write_text(text, encoding="utf-8")
    single = root / "single"
    single.mkdir(exist_ok=True)
    out = emit_sql(single, text, target, "--format", "json")
    assert out.code == 0, out.json
    files = {a["name"]: a["sql"] for a in out.json["artifacts"]}
    batch = compiler.compile_all_sql(
        root, dialect=target, emission_contract="contract.json"
    )
    assert batch.status == "VERIFIED", batch.document
    items = json.loads(batch.document)["items"]
    assert files == {i["owner"]["name"]: i["document"]["sql"] for i in items}
    return files


def refusals(root: Path, target: str, text: str, name: str) -> tuple[str, str]:
    """Why the file and the project emit no statement for the query `name`."""
    (root / "sales.pietto").write_text(text, encoding="utf-8")
    single = root / "single"
    single.mkdir(exist_ok=True)
    out = emit_sql(single, text, target, "--format", "json").json
    assert name not in {a["name"] for a in out["artifacts"]}
    [error] = [
        d["message"] for d in out["diagnostics"] if f": {name}. " in d["message"]
    ]
    result = compiler.compile_sql(root, **selection(target, name))
    data = json.loads(result.document)
    assert result.status == "BLOCKED" and data["artifact"] is None
    [blocker] = data["blockers"]
    return error.split(f": {name}. ")[1], blocker["suggestion"]


@pytest.mark.parametrize("target", TARGETS)
def test_rows_may_tie_for_one_window_of_a_query_only(
    tmp_path: Path, target: str
) -> None:
    """Trino sorts anew for some windows and then takes tied rows in another order, so that a
    running total and a row number of one row need not belong together."""
    project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    lots = "    let lots:\n        values(id: Int, amount: Int):\n"
    lots += "            1, 5\n" * 4
    tied = "window(partition by id order by amount"
    call = f"row_number() {tied})"
    number = f"seq = {call}"
    frame = "rows between 1 preceding and current row"
    total = f"near = sum(amount) {tied} {frame})"

    def step(kind: str, read: str, *items: str) -> str:
        rows = lots if read == "lots" else ""
        columns = "".join(f"        {item}\n" for item in ("id", "amount", *items))
        return f"{kind}:\n{rows}    from {read}\n    select:\n{columns}"

    for read in ("sales", "lots"):
        text = header + step("query recent", read, number, total)
        reasons = refusals(tmp_path, target, text + "    qualify seq <= 3\n", "recent")
        assert len(set(reasons)) == 1
        assert reasons[0].startswith("Each window of a warehouse query may take the ")
        # A window alone, or beside one that gives all tied rows one value, needs no such order.
        # A filter can name it again, because the SQL has one window for all that are equal.
        for items, test, expected in (
            ((), f"{call} >= 2 and {call} <= 3", [(1, 5)] * 2),
            (
                (number, f"place = dense_rank() {tied})"),
                f"{call} <= 3",
                [(1, 5, 1, 1), (1, 5, 2, 1), (1, 5, 3, 1)],
            ),
        ):
            text = header + step("query recent", read, *items)
            sql = both_ways(tmp_path, target, f"{text}    qualify {test}\n")["recent"]
            assert sql.count("ROW_NUMBER()") == 1
            if read == "lots":
                with closing(sqlite3.connect(":memory:")) as db:
                    assert sorted(db.execute(sql)) == expected
        # A step that reads such a relation is refused with it.
        text = header + step("table numbered", read, number, total)
        text += "\nquery recent:\n    from numbered\n    select id, seq\n"
        assert set(refusals(tmp_path, target, text, "recent")) == {reasons[0]}
        # Redshift's SQL needs a second window for a default.
        text = header + step("query recent", read, f"b = lag(amount, 1, 0) {tied})")
        if target == "redshift":
            [reason] = set(refusals(tmp_path, target, text, "recent"))
            assert reason.startswith("On Redshift the default of lag or lead takes a ")
        else:
            both_ways(tmp_path, target, text)
    # The table of another connector is the first reason.
    text = header.replace(f"{target}.", "postgres.")
    text += step("query recent", "sales", number, total)
    out = emit_sql(tmp_path / "single", text, target, "--format", "json").json
    [error] = out["diagnostics"]
    assert error["message"].endswith(
        ": recent. The connector does not belong to this warehouse dialect."
    )
    # The number of an earlier step ends the ties.
    sql = both_ways(
        tmp_path,
        target,
        header
        + step("table numbered", "lots", number)
        + f"""
query recent:
    from numbered
    select id, seq, near = sum(amount) window(partition by id order by seq {frame})
    qualify seq <= 3
    order by seq
""",
    )["recent"]
    with closing(sqlite3.connect(":memory:")) as db:
        assert db.execute(sql).fetchall() == [(1, 1, 5), (1, 2, 10), (1, 3, 10)]


def test_bigquery_range_frames_take_only_its_own_place_for_nulls(
    tmp_path: Path,
) -> None:
    """GoogleSQL and SQLite put NULLs first for ASC and last for DESC unless told otherwise.
    In a RANGE frame, also the default one, BigQuery refuses to be told otherwise. An aggregate
    is told so in no frame."""
    project(tmp_path, "bigquery")
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    header = header.replace("active: Bool", "active: Bool\n    sale_key = unique(id)")
    amount, end = "t0.`amount`", "between current row and unbounded following"
    for spec, order, expected in (
        ("order by amount", f"({amount} IS NULL) ASC, {amount} ASC", [1, 2, 3]),
        (
            "order by amount desc nulls first",
            f"({amount} IS NULL) DESC, {amount} DESC",
            [3, 2, 1],
        ),
        ("order by amount desc", f"{amount} DESC NULLS LAST", [2, 1, 3]),
        ("order by amount asc nulls first", f"{amount} ASC NULLS FIRST", [2, 3, 1]),
        (
            "partition by active order by amount, id desc",
            f"({amount} IS NULL) ASC, {amount} ASC, t0.`id` DESC NULLS LAST",
            [1, 2, 3],
        ),
        (
            f"order by amount range {end}",
            f"-CAST({amount} AS NUMERIC) DESC RANGE {end.upper()}",
            [3, 2, 1],
        ),
        (
            f"order by amount desc nulls first groups {end}",
            f"-CAST({amount} AS NUMERIC) ASC RANGE {end.upper()}",
            [1, 2, 3],
        ),
        (
            f"order by amount desc range {end}",
            f"{amount} DESC NULLS LAST RANGE {end.upper()}",
            [2, 3, 1],
        ),
        (
            "order by amount, id rows between 1 preceding and current row",
            f"({amount} IS NULL) ASC, {amount} ASC, (t0.`id` IS NULL) ASC, t0.`id` ASC"
            " ROWS BETWEEN 1 PRECEDING AND CURRENT ROW",
            [1, 2, 2],
        ),
    ):
        sql = both_ways(
            tmp_path,
            "bigquery",
            header + "query recent:\n    from sales\n"
            f"    select id, n = count() window({spec})\n    order by id\n",
        )["recent"]
        assert f"ORDER BY {order}) AS `n`" in sql
        with closing(sqlite3.connect(":memory:")) as db:
            db.execute(
                'CREATE TABLE "main.sales"(id INTEGER, amount INTEGER, active INTEGER)'
            )
            db.executemany(
                'INSERT INTO "main.sales" VALUES(?,?,1)', [(3, None), (2, 4), (1, -4)]
            )
            assert db.execute(sql).fetchall() == list(enumerate(expected, 1)), sql
    read = "query recent:\n    from sales\n    select id, n = "
    for call, frame in (
        ("row_number()", ""),
        ("lag(amount)", ""),
        ("first_value(id)", " rows unbounded preceding"),
    ):
        text = f"{header}{read}{call} window(order by amount, id{frame})\n"
        sql = both_ways(tmp_path, "bigquery", text)["recent"]
        assert f"ORDER BY {amount} ASC NULLS LAST, t0.`id` ASC NULLS LAST" in sql
    text = header + read + "count() window({})\n"
    # Every type of key takes the default frame. Another frame needs one number.
    sql = both_ways(
        tmp_path, "bigquery", text.format("order by region, active desc nulls first")
    )["recent"]
    assert (
        "OVER (ORDER BY (t0.`region` IS NULL) ASC, CAST(t0.`region` AS BYTES) ASC, "
        "(t0.`active` IS NULL) DESC, t0.`active` DESC) AS `n`" in sql
    )
    for spec in (f"order by region range {end}", f"order by id, amount groups {end}"):
        reasons = refusals(tmp_path, "bigquery", text.format(spec), "recent")
        assert set(reasons) == {"Use one numeric order key for a BigQuery RANGE frame."}


@pytest.mark.parametrize("target", TARGETS)
def test_an_output_named_like_an_input_gives_that_step_other_aliases(
    tmp_path: Path, target: str
) -> None:
    """In ORDER BY, Trino and BigQuery read `t0.id` as a field of an output called t0.
    BigQuery does so in GROUP BY and HAVING too."""
    project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    header = header.replace("active: Bool", "active: Bool\n    sale_key = unique(id)")
    second = "t1" if target == "redshift" else "T1"
    files = both_ways(
        tmp_path,
        target,
        header
        + f"""query grouped:
    let copy = sales
    from sales
    inner join copy on sales.active == copy.active
    group by sales.id
    select t0 = sales.id, {second} = count(copy.amount)
    having {second} > 0
    order by {second} desc, t0

query twice:
    from sales
    select t0 = amount, t_0 = id
    order by t_0 desc

query filtered:
    from sales
    select t0 = id
    qualify row_number() window(order by id desc) <= 2
    order by t0

query plain:
    from sales
    select id, t1 = amount, t00 = id
    order by id
""",
    )
    aliases = {
        name: set(re.findall(r"\b(t_*[0-9]+)\.", sql)) for name, sql in files.items()
    }
    assert aliases == {
        "grouped": {"t_0", "t_1"},
        "twice": {"t__0"},
        "filtered": {"t0", "t_0"},
        "plain": {"t0"},
    }
    for name, sql in files.items():
        assert set(re.findall(r" AS (t_*[0-9]+)\b", sql)) == aliases[name]
    with closing(sqlite3.connect(":memory:")) as db:
        table = local_table(target)
        db.execute(f"CREATE TABLE {table}(id INTEGER, amount INTEGER, active INTEGER)")
        db.executemany(
            f"INSERT INTO {table} VALUES(?,?,?)", [(3, None, 1), (2, 5, 1), (1, 7, 0)]
        )
        assert {name: db.execute(sql).fetchall() for name, sql in files.items()} == {
            "grouped": [(1, 1), (2, 1), (3, 1)],
            "twice": [(None, 3), (5, 2), (7, 1)],
            "filtered": [(2,), (3,)],
            "plain": [(1, 7, 1), (2, 5, 2), (3, None, 3)],
        }


def test_bigquery_refuses_result_names_that_it_reserves(tmp_path: Path) -> None:
    project(tmp_path, "bigquery")
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    for name in (
        "_PARTITIONDATE",
        "_table_key",
        "_File_x",
        "_row_timestamp",
        "__root__",
        "_colidentifier_1",
        "_CHANGE_TYPE",
    ):
        text = f"{header}query recent:\n    from sales\n    select {name} = id\n"
        for reason in refusals(tmp_path, "bigquery", text, "recent"):
            assert reason.startswith("BigQuery reserves output names that begin with ")
            assert reason.endswith(" Choose another output name.")
            assert any(
                name.upper().startswith(word)
                for word in re.findall(r"_[A-Z_]+", reason)
            )
    # A pseudocolumn can be read, and an earlier relation can use such a name.
    text = (
        header.replace("amount: Int", "_PARTITION_ID: Int")
        + "table parts:\n    from sales\n    select _table_no = _PARTITION_ID, id\n\n"
        "query recent:\n    from parts\n    where _table_no > 1\n    select no = _table_no, _partial = id\n"
    )
    src.write_text(text, encoding="utf-8")
    out = run("emit-sql", src, "--dialect", "bigquery", "--format", "json")
    assert out.code == 1
    [artifact] = out.json["artifacts"]
    assert artifact["name"] == "recent" and "AS `_table_no`" in artifact["sql"]
    project(tmp_path, "trino")
    both_ways(
        tmp_path,
        "trino",
        src.read_text(encoding="utf-8").split("query recent:")[0]
        + "query recent:\n    from sales\n    select _PARTITIONDATE = id\n",
    )


@pytest.mark.parametrize("target", TARGETS)
def test_a_redshift_full_join_takes_keys_only(tmp_path: Path, target: str) -> None:
    project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    text = (
        header
        + """query recent:
    let copy = sales
    from sales
    full join copy on sales.id == copy.amount and sales.active == copy.active{}
    select id = sales.id, other = copy.id
"""
    )
    rows = [(1, 2, 1), (2, 1, 1), (3, 9, 0)]
    for more, expected in (
        ("", [(1, 2), (2, 1), (3, None), (None, 3)]),
        (" and copy.id > 1", [(1, 2), (2, None), (3, None), (None, 1), (None, 3)]),
    ):
        if more and target == "redshift":
            assert set(refusals(tmp_path, target, text.format(more), "recent")) == {
                "A Redshift FULL JOIN takes only equalities between its two inputs."
            }
            continue
        sql = both_ways(tmp_path, target, text.format(more))["recent"]
        with closing(sqlite3.connect(":memory:")) as db:
            table = local_table(target)
            db.execute(
                f"CREATE TABLE {table}(id INTEGER, amount INTEGER, active INTEGER)"
            )
            db.executemany(f"INSERT INTO {table} VALUES(?,?,?)", rows)
            assert Counter(db.execute(sql)) == Counter(expected)


@pytest.mark.parametrize("target", TARGETS)
def test_a_text_constant_has_a_type_for_the_steps_that_read_it(
    tmp_path: Path, target: str
) -> None:
    """Redshift leaves a plain literal in a SELECT list without a type. Its other uses need none."""
    project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    sql = both_ways(
        tmp_path,
        target,
        header
        + """table labelled:
    from sales
    where region != "web"
    select id, kind = "web", none = "", mark = "a.b", side = "l" if active else "r"

query recent:
    from labelled
    group by kind
    select kind, n = count(none)
""",
    )["recent"]
    typed = ("CAST('web' AS VARCHAR(3))", "CAST('' AS VARCHAR(1))")
    kind, none = typed if target == "redshift" else ("'web'", "''")
    quote = "`" if target == "bigquery" else '"'
    assert f", {kind} AS {quote}kind{quote}, {none} AS {quote}none{quote}, " in sql
    assert "CAST('l'" not in sql and "612e62" in sql
    assert f"<> {BINARY[target].replace(f't0.{quote}region{quote}', "'web'")})" in sql


@pytest.mark.parametrize("target", TARGETS)
def test_warehouse_refusals_name_the_limit_or_the_cause(
    tmp_path: Path, target: str
) -> None:
    doc = project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    header = header.replace("active: Bool", "active: Bool\n    sale_key = unique(id)")

    def joined(count: int) -> str:
        return (
            f"{header}query recent:\n    from sales\n"
            + "".join(
                f"    let j{i} = sales\n    inner join j{i} on sales.id == j{i}.id\n"
                for i in range(count)
            )
            + "    select sales.id\n"
        )

    def steps(names: int) -> str:
        """`names` names and nothing else, in steps of up to 1,024."""
        text, read = header, "sales"
        for i in range(0, names, 1024):
            text += f"table s{i}:\n    from {read}\n    select:\n"
            columns = min(1024, names - i)
            text += "".join(f"        c{n} = id\n" for n in range(columns - 1))
            text, read = text + "        id\n", f"s{i}"
        head, _, body = text.rpartition("table ")
        return f"{head}query recent:{body.partition(':')[2]}"

    def nested(count: int) -> str:
        test = "not (" * count + "active" + ")" * count
        return (
            f"{header}query recent:\n    from sales\n    where {test}\n    select id\n"
        )

    def compiled(text: str) -> tuple[bool, str | None]:
        """Whether the file has a statement, and the reason if the project has none."""
        src.write_text(text, encoding="utf-8")
        out = run("emit-sql", src, "--dialect", target, "--format", "json").json
        data = json.loads(compiler.compile_sql(tmp_path, **selection(target)).document)
        found = "recent" in {a["name"] for a in out["artifacts"]}
        return found, None if "sql" in data else data["blockers"][0]["suggestion"]

    assert compiled(joined(30)) == (True, None)
    levels = "An expression in a project has at most 64 levels with the path to its columns. "
    assert compiled(joined(31)) == (
        True,
        levels + "Each later join on that path takes two.",
    )
    assert compiled(steps(4096)) == (True, None)
    assert compiled(steps(4097)) == (
        True,
        "A project statement has at most 4,096 names, literals and operations.",
    )
    assert compiled(nested(48)) == (True, None)
    for text, file, reason in (
        (
            joined(33),
            "Expected 1 to 1,024 columns and at most 32 joins.",
            "A query step has at most 32 joins.",
        ),
        (
            nested(62),
            "An expression in a file has at most 49 levels.",
            levels + "Each later join on that path takes two.",
        ),
    ):
        assert refusals(tmp_path, target, text, "recent") == (file, reason)
    query = f"{header}query recent:\n    from sales\n"
    members = ", ".join(map(str, range(128)))
    assert compiled(f"{query}    where id in ({members})\n    select id\n") == (
        True,
        None,
    )
    far = "2147483648) window(order by id)"
    for clause, reason in (
        (
            f"    where id in ({members}, 128)\n    select id\n",
            "`in` takes a direct column and 1 to 128 literals.",
        ),
        (
            f'    where region == "{"a" * 16_385}"\n    select id\n',
            "Text literals must be NUL-free and at most 16 KiB.",
        ),
        (
            f"    select id, n = lag(id, {far}\n",
            "Use an offset from 0 to 2,147,483,647 and a matching integer, Boolean"
            " or text literal default.",
        ),
        (
            f"    select id, n = ntile({far}\n",
            "Use a count or position from 1 to 2,147,483,647.",
        ),
        (
            f"    select id, n = nth_value(id, {far}\n",
            "Use a count or position from 1 to 2,147,483,647.",
        ),
    ):
        assert set(refusals(tmp_path, target, query + clause, "recent")) == {reason}
    keys = [f"k{i}" for i in range(33)]
    for count in (32, 33):
        some = keys[:count]
        text = "shape Rate:\n" + "".join(f"    {key}: Int\n" for key in some)
        text += f"    since: Date\n    rate_key = unique({', '.join(some)}, since)\n\n"
        text += f'source rates: Rate = {target}.table("main.rates")\n\n'
        text += "query recent:\n    from rates\n    let rate = rates\n"
        on = " and ".join(f"rates.{key} == rate.{key}" for key in some)
        text += f"    asof left join rate on {on} and rates.since >= rate.since\n"
        text += "    select day = rate.since\n"
        out = emit_sql(tmp_path / "single", text, target, "--format", "json").json
        assert [
            d["message"].partition(": recent. ")[2] for d in out["diagnostics"]
        ] == (
            []
            if count == 32
            else [
                "Use 1 to 32 direct equality keys and two Date columns for an ASOF join"
                " to a table."
            ]
        )
    for clause in (
        "    select id, n = lag(amount, step) window(order by id)\n",
        "    select id, n = count() window(order by id rows step preceding)\n",
        "    select id\n    order by id\n    limit step\n",
    ):
        src.write_text(
            f"{header}query recent(step: Int):\n    from sales\n{clause}",
            encoding="utf-8",
        )
        result = compiler.compile_sql(tmp_path, **selection(target))
        assert result.status == "BLOCKED"
        assert json.loads(result.document)["blockers"][0]["suggestion"] == (
            "A limit, frame offset or window argument cannot read a query parameter."
        )

    [table] = doc["sources"]
    text = f"{header}query recent:\n    from sales\n    select id\n"

    def rejected(text: str) -> tuple[str | None, str]:
        src.write_text(text, encoding="utf-8")
        contract(tmp_path, doc)
        result = compiler.compile_sql(tmp_path, **selection(target))
        assert result.status == "INPUT_REJECTED"
        [error] = json.loads(result.document)["cli_errors"]
        return error["path"], error["message"]

    path, message = rejected(text.replace("active: Bool", "active: Timestamp"))
    assert path == "sources/0/fields/3/representation"
    assert "Only Int, Text, Bool, Date and Decimal(p, s) " in message
    assert message.endswith(" have one. Leave other fields out of the shape.")
    long = "s" * 128
    table["relation"]["name"] = long
    assert rejected(text.replace("main.sales", f"main.{long}")) == (
        "sources/0/relation",
        "Expected a simple identifier of at most 127 bytes.",
    )
    if target == "redshift":
        table["relation"]["name"] = "Sales"
        assert rejected(text.replace("main.sales", "main.Sales")) == (
            "sources/0/relation",
            "Use lowercase identifiers on Redshift to avoid case folding.",
        )
    doc["sources"] = []
    assert rejected(text)[1] == "The contract has no entry for source sales."


@pytest.mark.parametrize("target", TARGETS)
def test_warehouse_query_parameters_follow_sql_emission_order(
    tmp_path: Path, target: str
) -> None:
    project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    header = header.replace("active: Bool", "active: Bool\n    sale_key = unique(id)")
    text = (
        header
        + """query recent(low: Int, unused: Bool, label: Text, enabled: Bool, day: Date | None):
    from sales
    where id >= low and active == enabled
    select id, at_day = day, note = label, cutoff = low
    order by id
"""
    )
    src.write_text(text, encoding="utf-8")
    session = compiler.ProjectSession(tmp_path)
    single = compiler.compile_sql(session, **selection(target))
    data = json.loads(single.document)
    assert single.status == "VERIFIED", data.get("blockers")
    cli = run("emit-sql", "--project", tmp_path, *options(target), "--format", "json")
    assert cli.code == 0 and cli.json == data
    assert data["requirements"] == [{"kind": "offline_only"}]
    assert not data["fixed_values"] and not data["ranges"]
    sql = data["sql"]
    integer, string, boolean = STORAGE[target]
    if target == "redshift":
        string = "VARCHAR(65535)"
    uses = data["parameter_uses"]
    expected = [(4, "DATE"), (2, string), (0, integer), (0, integer), (3, boolean)]
    position = 0
    for i, (usage, (parameter, kind)) in enumerate(zip(uses, expected, strict=True)):
        token = f"${i + 1}" if target == "redshift" else "?"
        start = sql.index(token, position)
        position = start + len(token)
        assert usage == {
            "use": i,
            "owner": {"kind": "parameter", "parameter": parameter},
            "server_index": i + 1,
            "physical_type": kind,
            "range": {"start": start, "end": position},
        }
        assert f"CAST({token} AS {kind})" in sql
    values = (2, False, "x?$1", True, None)
    with closing(sqlite3.connect(":memory:")) as db:
        table = local_table(target)
        db.execute(f"CREATE TABLE {table}(id INTEGER, active BOOLEAN)")
        db.executemany(
            f"INSERT INTO {table} VALUES(?,?)", [(1, True), (2, False), (3, True)]
        )
        args = tuple(values[u["owner"]["parameter"]] for u in uses)
        # SQLite assigns numeric affinity to STRING and treats $n as a name.
        local = sql.replace(" AS STRING)", " AS TEXT)") if target == "bigquery" else sql
        bound = (
            {str(i): arg for i, arg in enumerate(args, 1)}
            if target == "redshift"
            else args
        )
        assert db.execute(local, bound).fetchall() == [(3, None, "x?$1", 2)]
    # The statement is identical after a header reorder. Ownership changes.
    src.write_text(
        text.replace("low: Int, unused: Bool", "unused: Bool, low: Int"),
        encoding="utf-8",
    )
    reordered = compiler.compile_sql(session, **selection(target))
    assert (
        reordered.document
        == compiler.compile_sql(tmp_path, **selection(target)).document
    )
    current_doc = json.loads(reordered.document)
    assert current_doc["sql"] == sql
    assert [u["owner"]["parameter"] for u in current_doc["parameter_uses"]] == [
        4,
        2,
        1,
        1,
        3,
    ]
    # A literal can look like a placeholder. Only actual reads own ranges.
    src.write_text(text.replace("note = label", 'note = "é?$1"'), encoding="utf-8")
    current = compiler.compile_sql(session, **selection(target))
    assert current.status == "VERIFIED"
    assert [
        u["owner"]["parameter"] for u in json.loads(current.document)["parameter_uses"]
    ] == [4, 0, 0, 3]
    for other in (
        text.replace("unused: Bool", "unused: UUID"),
        text.replace("unused: Bool", "unused: Decimal(12, 2)"),
        text + "    limit low\n",
    ):
        src.write_text(other, encoding="utf-8")
        blocked = compiler.compile_sql(tmp_path, **selection(target))
        assert blocked.status == "BLOCKED"
        assert json.loads(blocked.document)["artifact"] is None


def test_warehouse_counts_parameter_uses_after_let_expansion(tmp_path: Path) -> None:
    target = "redshift"
    project(tmp_path, target)
    src = tmp_path / "sales.pietto"
    header = src.read_text(encoding="utf-8").split("query recent:")[0]
    source = header + "query recent(enabled: Bool):\n    from sales\n"
    names = ["enabled"]
    for i in range(1, (10_000).bit_length()):
        previous = names[-1]
        names.append(f"p{i}")
        source += f"    let p{i} = {previous} or {previous}\n"
    for n in (10_000, 10_001):
        uses = [name for i, name in enumerate(names) if n & (1 << i)]
        src.write_text(
            source + "    where " + " or ".join(uses) + "\n    select id\n",
            encoding="utf-8",
        )
        result = compiler.compile_sql(tmp_path, **selection(target))
        data = json.loads(result.document)
        if n == 10_000:
            assert result.status == "VERIFIED", data.get("blockers")
            final = data["parameter_uses"][-1]
            span = final["range"]
            assert final["server_index"] == n
            assert data["sql"][span["start"] : span["end"]] == "$10000"
        else:
            assert result.status == "BLOCKED" and data["artifact"] is None
            assert "10,000" in data["blockers"][0]["suggestion"]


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
        "from sales\nselect n = sum(id if active else 0)",
        "from sales\nselect n = sum(1 if not active else 0)",
        "from sales\nselect n = coalesce(amount, id)",
        "from sales\nselect n = coalesce(amount, id, 0)",
        "from sales\nselect n = coalesce(amount * 0, 1)",
        "from sales\nselect n = id * -1",
        "from sales\nselect n = 0 - id",
        "from sales\nselect n = (id + 1) - 1",
        "from sales\nselect n = (9223372036854775807 + 1) * 0",
        "from sales\nselect n = (-9223372036854775808 - 1) + 1",
        "from sales\nselect n = (2 if active else 1) * 4611686018427387904",
        "from sales\nselect n = count() + 1",
        "from sales\nselect n = lag(id) ignore nulls window(order by id)",
        "from sales\nselect n = lag(id, 2147483648) window(order by id)",
        "from sales\nselect n = ntile(2147483648) window(order by id)",
        "from sales\nselect n = nth_value(id, 1) from last window(order by id)",
        "from sales\nselect n = count() window(order by id groups between 1 preceding and current row)",
        "from sales\nselect n = count() window(order by id rows between 2147483648 preceding and current row)",
        "from sales\nselect n = count() window(order by id rows between 1 preceding and current row exclude current row)",
        "from sales\nselect n = dense_rank() window(order by id * 0)",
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
    anchor = "anchor -9223372036854775808"
    edges = """step -9223372036854775808, 1
            step -9223372036854775808, 1
            step 1, -9223372036854775808
            step 1, None
            step None, 2"""
    cases = [
        (
            "distinct",
            anchor,
            edges,
            "vertex",
            [(-(2**63),), (1,), (None,)],
        ),
        ("distinct", "anchor", edges, "vertex", []),
        (
            "distinct as distances",
            anchor,
            edges,
            "vertex, distance",
            [(-(2**63), 0), (1, 1), (None, 2)],
        ),
        (
            "all limit 1 as distances",
            anchor,
            edges,
            "vertex, distance",
            [(-(2**63), 0), (1, 1)],
        ),
        (
            "all limit 12 as paths",
            "anchor 3",
            "step 3, 3",
            "vertex, depth, path_0, path_12",
            [(3, i, 3, 3 if i == 12 else None) for i in range(13)],
        ),
        (
            "all limit 1 as paths",
            "anchor (1, 2)",
            "step (1, 2), (3, None)\n            step (1, 2), (3, None)",
            "vertex_1, vertex_2, depth, path_0_1, path_0_2, path_1_1, path_1_2",
            [
                (1, 2, 0, 1, 2, None, None),
                (3, None, 1, 1, 2, 3, None),
                (3, None, 1, 1, 2, 3, None),
            ],
        ),
        (
            "all limit 2",
            anchor,
            edges,
            "vertex, depth",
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
    for mode, start, steps, columns, expected in cases:
        text = f"""query walk:
    let path:
        recursive union {mode}:
            {start}
            {steps}
    from path
    select {columns}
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
        assert [column["label"] for column in emitted["columns"]] == columns.split(", ")
        with closing(sqlite3.connect(":memory:")) as db:
            assert Counter(db.execute(sql)) == Counter(expected)

    # Without rows no table stands behind the columns, so no WHERE can follow them. With many,
    # Trino would plan a stage for each SELECT of a union.
    for count, unions in ((0, 0), (1, 0), (200, 1 if target == "trino" else 199)):
        rows = [(i % 50, None if i % 7 == 0 else i) for i in range(count)]
        text = f"""query walk:
    let rows:
        values(id: Int, v: Int | None){":" if rows else ""}
{"".join(f"            {i}, {v}" + chr(10) for i, v in rows)}    from rows
    select n = count(), total = sum(v), ids = count_distinct(id)
"""
        sql = both_ways(tmp_path, target, text)["walk"]
        assert (sql.count("UNION ALL"), "WHERE" in sql) == (unions, False)
        assert (" LIMIT 0)" in sql) == (not rows)
        with closing(sqlite3.connect(":memory:")) as db:
            total = sum(v for _, v in rows if v is not None)
            assert db.execute(sql).fetchall() == [
                (count, total, len({i for i, _ in rows}))
            ]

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
    for unsupported in (
        query,
        query.replace("union distinct", "union distinct as distances"),
        query.replace("union distinct", "union all limit 1"),
        query.replace("union distinct", "union all limit 0 as paths"),
        query.replace("union distinct", "union all limit 2 as distances"),
        query.replace("sales.id", '"a"').replace("sales.amount", '"A"'),
    ):
        src.write_text(unsupported, encoding="utf-8")
        checked = compiler.compile_sql(tmp_path, **selection(target, "walk"))
        assert checked.status == "BLOCKED" and "sql" not in json.loads(checked.document)
        single = emit_sql(dest, unsupported, target, "--format", "json")
        assert single.code and not single.json["artifacts"]
        # The message names what the author wrote, and no layer of the compiler.
        reason = (
            "A recursive let over tables needs PostgreSQL, MySQL, DuckDB or SQLite."
        )
        messages = [item["message"] for item in single.json["diagnostics"]]
        assert any(reason in text for text in messages) is ("sales.id" in unsupported)

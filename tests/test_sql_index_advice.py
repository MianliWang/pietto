"""Index candidates and offline selection of a verified MySQL rendering."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_check_project as project
from _pietto_semantic_join_asof import MYSQL_ASOF_PAGE, project_contract
from _pietto_sql_emission_public import decode_public
from pietto.compiler import ProjectSession, compile_sql

OPTIONS: dict[str, Any] = dict(
    module="main.pietto",
    kind="query",
    name="report",
    dialect="mysql",
    emission_contract="contract.json",
)
COLLATION = "utf8mb4_0900_ai_ci"
SOURCES = """shape Customer:
    id: Int
    label: Text | None

source buyers: Customer = mysql.table("app.buyers")
source events: Customer = mysql.table("app.events")

query report:
"""
QUERY = (
    SOURCES
    + """    from buyers
    inner join events on buyers.label == events.label
    where buyers.id <= 300
    select buyer_id = buyers.id, event_id = events.id
"""
)


def join(root: Path, code: str = QUERY, collation: str = COLLATION) -> Path:
    sources = [
        project.source(
            "mysql",
            "main.pietto",
            name,
            {"id": "Int", "label": "Text?"},
            {"label": {"collation": collation}},
        )
        for name in ("buyers", "events")
    ]
    for item in sources:
        item["fields"][1]["column"] = "customer_name"
    return project.write(
        root, {"main.pietto": code}, project.contract("mysql", *sources)
    )


def emit(root, **options):
    reply = compile_sql(root, **(OPTIONS | options))
    assert reply.status == "VERIFIED", reply.document[:700]
    return json.loads(reply.document)


def snapshot(doc):
    key = {"namespace": "app", "column": "customer_name", "rows": 30000, "nulls": 0}
    return {
        "format": "pietto.statistics.v1",
        "statement_sha256": hashlib.sha256(doc["sql"].encode()).hexdigest(),
        "collation": COLLATION,
        "left": key | {"relation": "buyers", "selected": 300, "distinct": 300},
        "right": key
        | {
            "relation": "events",
            "distinct": 30000,
            "max_frequency": 1,
            "indexed": True,
        },
    }


def asof_project(root: Path) -> Path:
    source = MYSQL_ASOF_PAGE.replace("query order_prices:", "query report:")
    source += "    order by orders.id\n    limit 20\n"
    return project.write(
        root, {"main.pietto": source}, json.loads(project_contract("mysql"))
    )


def asof_counts(doc, earlier=5, joined=100_000, indexed=False):
    return {
        "format": "pietto.statistics.v1",
        "statement_sha256": hashlib.sha256(doc["sql"].encode()).hexdigest(),
        "asof": {"earlier_rows": earlier, "joined_rows": joined, "indexed": indexed},
    }


def command(root, *extra):
    return subprocess.run(
        [
            sys.executable,
            "-I",
            "-c",
            "from pietto.cli import main; raise SystemExit(main())",
            "emit-sql",
            "--project",
            str(root),
            "--module",
            "main.pietto",
            "--name",
            "report",
            "--kind",
            "query",
            "--dialect",
            "mysql",
            "--emission-contract",
            "contract.json",
            *extra,
        ],
        capture_output=True,
        check=False,
        timeout=45,
    )


def payments(dialect: str, kind: str, order: str):
    sources = project.source(
        dialect, "main.pietto", "payments", {"id": "Int", "n": "Int?"}
    )
    sources["fields"][1]["column"] = "amount_cents"
    code = f"""shape Payment:
    id: Int
    n: Int | None
    primary = unique(id)

source payments: Payment = {dialect}.table("app.payments")

{kind} report:
    from payments
    select id, price = n
    order by price {order}, id
    limit 10
"""
    return code, project.contract(dialect, sources)


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize(
    ("order", "pg_suffix", "mysql_test"),
    [
        ("asc", "", "ASC"),
        ("desc", " NULLS LAST", None),
        ("asc nulls first", " NULLS FIRST", None),
        ("desc nulls first", "", "DESC"),
    ],
)
def test_order_keys_follow_the_physical_column_and_null_placement(
    tmp_path, dialect, order, pg_suffix, mysql_test
):
    code, contract = payments(dialect, "query", order)
    root = project.write(tmp_path, {"main.pietto": code}, contract)
    doc = emit(root, dialect=dialect, index_advice=True)
    report = doc.pop("index_advice")
    assert doc == emit(root, dialect=dialect)
    assert report["statement_sha256"] == hashlib.sha256(doc["sql"].encode()).hexdigest()
    (item,) = report["candidates"]
    assert (item["kind"], item["namespace"], item["relation"]) == (
        "ordered_limit",
        "app",
        "payments",
    )
    direction = order.split()[0].upper()
    if dialect == "mysql":
        expected = [f"`amount_cents` {direction}", "`id` ASC"]
        if mysql_test:
            expected.insert(0, f"(`amount_cents` IS NULL) {mysql_test}")
        # Only the query leaves the ascending direction of the test implicit.
        prefix = {
            None: "",
            "ASC": "`t0`.`c1` IS NULL, ",
            "DESC": "`t0`.`c1` IS NULL DESC, ",
        }
        keys_sql = f"{prefix[mysql_test]}`t0`.`c1` {direction}, `t0`.`c2` ASC"
    else:
        expected = [f'"amount_cents" {direction}{pg_suffix}', '"id" ASC']
        keys_sql = f'"t0"."c1" {direction}{pg_suffix}, "t0"."c2" ASC'
    assert doc["sql"].endswith(f"ORDER BY {keys_sql} LIMIT 10")
    assert item["keys"] == expected
    assert item["applies_when"] and item["counterexample"]
    module = root / "main.pietto"
    module.write_text(
        code.replace("    select", "    where n is not None\n    select"),
        encoding="utf-8",
    )
    filtered = emit(root, dialect=dialect, index_advice=True)
    keys = filtered["index_advice"]["candidates"][0]["keys"]
    assert len(keys) == 2 and all("NULL" not in k for k in keys)
    assert "NULL" not in filtered["sql"].rsplit(" ORDER BY ", 1)[-1]
    module.write_text(code.replace("    limit 10\n", ""), encoding="utf-8")
    assert not emit(root, dialect=dialect, index_advice=True)["index_advice"][
        "candidates"
    ]


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize(
    ("where", "order", "columns"),
    [
        ("shop == 7", "day desc, id", ["shop_id ASC", "day DESC", "id ASC"]),
        ("7 == shop and n > 2", "day, id", ["shop_id ASC", "day ASC", "id ASC"]),
        ('day == "2025-06-15" and n == -3', "id", ["day ASC", "n ASC", "id ASC"]),
        # One value needs no order of its own.
        ("shop == 7", "shop desc, id", ["shop_id ASC", "id ASC"]),
        # These leave rows of more than one value, or the index has another order.
        ("shop == 7 or day is None", "day, id", ["day ASC", "id ASC"]),
        ("shop in (7, 8)", "day, id", ["day ASC", "id ASC"]),
        ("shop == n", "day, id", ["day ASC", "id ASC"]),
        ("shop + 1 == 7", "day, id", ["day ASC", "id ASC"]),
        ('code == "a"', "day, id", ["code ASC", "day ASC", "id ASC"]),
        ('code == "b"', "day, id", ["day ASC", "id ASC"]),
        # Any value that reads no row is one value. A Decimal can stand beside a whole number.
        ("price == 7", "id", ["price ASC", "id ASC"]),
        (
            "price == RATE and shop == abs(-7)",
            "id",
            ["price ASC", "shop_id ASC", "id ASC"],
        ),
        ("-RATE * 2 == price", "day, id", ["price ASC", "day ASC", "id ASC"]),
        ('code == lower("A")', "day, id", ["code ASC", "day ASC", "id ASC"]),
        # Both servers compare the column in a form that no index serves.
        ("shop == 7.5", "day, id", ["day ASC", "id ASC"]),
        ('code == lower("b")', "day, id", ["day ASC", "id ASC"]),
    ],
)
def test_order_keys_stand_behind_the_columns_that_hold_one_value(
    tmp_path, dialect, where, order, columns
):
    fields = {"id": "Int", "shop": "Int", "n": "Int?", "day": "Date", "code": "Text"}
    fields["price"] = "Decimal"
    narrowed = {}
    if '"b"' in where:
        other = "utf8mb4_0900_ai_ci" if dialect == "mysql" else "en_US.utf8"
        narrowed = {"code": {"collation": other}}
    if where == 'code == "b"' and dialect == "postgres":
        # MySQL compares the bytes of a text by no index of another collation, PostgreSQL does.
        columns = ["code ASC", *columns]
    source = project.source(dialect, "main.pietto", "payments", fields, narrowed)
    source["fields"][1]["column"] = "shop_id"
    declared = "".join(
        f"    {name}: {kind.replace('?', ' | None')}\n" for name, kind in fields.items()
    ).replace("Decimal", "Decimal(6, 2)")
    read = "RATE: Decimal(6, 2) = 7.25\n\n"
    read += f"shape Payment:\n{declared}    primary = unique(id)\n\n"
    read += f'source payments: Payment = {dialect}.table("app.payments")\n\n'
    page = f"    select id, shop, day\n    order by {order}\n    limit 10\n"
    mark = "`" if dialect == "mysql" else '"'
    expected = [
        f"{mark}{column}{mark} {direction}"
        for column, direction in map(str.split, columns)
    ]
    # The filter can stand in the query or in a table that it reads.
    for code in (
        f"query report:\n    from payments\n    where {where}\n{page}",
        f"table chosen:\n    from payments\n    where {where}\n    select id, shop, day\n\n"
        f"query report:\n    from chosen\n{page}",
    ):
        root = project.write(
            tmp_path, {"main.pietto": read + code}, project.contract(dialect, source)
        )
        (item,) = emit(root, dialect=dialect, index_advice=True)["index_advice"][
            "candidates"
        ]
        assert item["keys"] == expected


def test_order_keys_leave_a_year_out_that_the_sql_casts(tmp_path):
    """MySQL reads 24 beside a YEAR as 2024, so only a written year stands beside the bare column."""
    fields = {"id": "Int", "made": "Int"}
    years = {"made": {"min": "0", "max": "2155"}}
    cars = project.source("mysql", "main.pietto", "cars", fields, years)
    cars["fields"][1]["representation"]["storage"] = {"kind": "my_year"}
    contract = project.contract("mysql", cars)
    protocol = {"key": "parameter_protocol", "value": "mysql_prepared"}
    contract["environment"].append(protocol | {"scope": "statement"})
    code = """shape Car:
    id: Int
    made: Int
    primary = unique(id)

source cars: Car = mysql.table("app.cars")

query report(wanted: Int):
    from cars
    where made == {} and id < wanted
    select id
    order by id
    limit 10
"""
    for value, keys in [
        ("2007", ["`made` ASC", "`id` ASC"]),
        ("wanted", ["`id` ASC"]),
        ("24", ["`id` ASC"]),
    ]:
        root = project.write(tmp_path, {"main.pietto": code.format(value)}, contract)
        doc = emit(root, index_advice=True)
        (item,) = doc["index_advice"]["candidates"]
        assert item["keys"] == keys
        assert ("CAST(`s0`.`made` AS SIGNED)" in doc["sql"]) == (len(keys) == 1)


def test_asof_counts_can_skip_the_extra_group_without_changing_access(tmp_path):
    root = asof_project(tmp_path)
    session = ProjectSession(root)
    ordinary = emit(session)
    assert "MIN(" in ordinary["sql"] and ordinary["sql"].count(" LIMIT 20") == 2
    data = asof_counts(ordinary)
    raw = json.dumps(data)
    selected = compile_sql(session, **OPTIONS, statistics=raw, index_advice=True)
    child = command(root, "--statistics", raw, "--index-advice")
    assert (child.returncode, child.stdout, child.stderr) == (0, selected.document, b"")
    full = json.loads(selected.document)
    assert full.pop("index_advice") == {
        "format": "pietto.index-advice.v1",
        "statement_sha256": data["statement_sha256"],
        "plan": "asof_full_window",
        "reason": "small_asof_input",
        "candidate_pairs_upper_bound": None,
        "candidates": [],
    }
    assert "MIN(" not in full["sql"] and full["sql"].count(" LIMIT 20") == 1
    assert "MAX(" in full["sql"] and "`m1`.`valid_from` = `w`.`best`" in full["sql"]
    for key in ordinary.keys() - {"sql", "ranges"}:
        assert full[key] == ordinary[key]
    chosen = compile_sql(session, **OPTIONS, statistics=raw)
    assert decode_public(chosen.document) == full
    assert emit(session) == ordinary


def test_asof_counts_respect_both_table_sizes_index_and_statement(tmp_path):
    session = ProjectSession(asof_project(tmp_path))
    ordinary = emit(session)
    for earlier, joined, indexed, small in [
        (1, 1000, False, True),
        (100, 1000, False, True),
        (101, 1000, False, False),
        (1000, 10000, False, True),
        (1001, 100000, False, False),
        (1, 999, False, False),
        (0, 100000, False, False),
        (5, 100000, True, False),
        (1_000_000, 100000, False, False),
        (2**63 - 1, 2**63 - 1, False, False),
    ]:
        data = asof_counts(ordinary, earlier, joined, indexed)
        doc = emit(session, statistics=json.dumps(data), index_advice=True)
        report = doc.pop("index_advice")
        if small:
            assert report["plan"] == "asof_full_window" and "MIN(" not in doc["sql"]
        else:
            assert report["reason"] == "asof_page" and doc == ordinary
    stale = asof_counts(ordinary) | {"statement_sha256": "0" * 64}
    doc = emit(session, statistics=json.dumps(stale), index_advice=True)
    assert doc.pop("index_advice")["reason"] == "snapshot_mismatch"
    assert doc == ordinary


def test_asof_counts_never_supply_a_page_proof_or_select_a_text_lookup(tmp_path):
    root = asof_project(tmp_path / "page")
    module = root / "main.pietto"
    source = module.read_text(encoding="utf-8")
    module.write_text(source.replace("asof inner", "asof left"), encoding="utf-8")
    code, contract = payments("mysql", "query", "desc")
    single = project.write(tmp_path / "order", {"main.pietto": code}, contract)
    for other in [root, join(tmp_path / "lookup"), single]:
        ordinary = emit(other)
        report = emit(
            other, statistics=json.dumps(asof_counts(ordinary)), index_advice=True
        )
        assert report.pop("index_advice")["plan"] == "baseline"
        assert report == ordinary


def test_asof_counts_leave_a_query_of_columns_alone(tmp_path):
    """It has no JOIN for which the counts could choose a window."""
    root = asof_project(tmp_path)
    module = root / "main.pietto"
    source = module.read_text(encoding="utf-8")
    module.write_text(
        source.partition("query report:")[0]
        + "query report:\n    from orders\n    select id\n",
        encoding="utf-8",
    )
    session = ProjectSession(root)
    ordinary = emit(session)
    data = json.dumps(asof_counts(ordinary))
    assert emit(session, statistics=data) == ordinary
    advised = emit(session, statistics=data, index_advice=True)["index_advice"]
    assert (advised["plan"], advised["reason"]) == ("baseline", "unsupported_statement")


def test_asof_estimates_reject_ambiguous_or_untyped_counts(tmp_path):
    session = ProjectSession(asof_project(tmp_path))
    ordinary = emit(session)
    data = asof_counts(ordinary)
    counts = data["asof"]
    bad = [
        json.dumps(data | snapshot(ordinary)),
        json.dumps(data).replace('"asof"', r'"as\u006ff": null, "asof"'),
    ]
    for fields in [
        counts | {"earlier_rows": -1},
        counts | {"earlier_rows": 1.5},
        counts | {"earlier_rows": 2**63},
        counts | {"joined_rows": True},
        counts | {"indexed": 1},
        counts | {"extra": "private_value"},
        {"earlier_rows": 5, "joined_rows": 100000},
        None,
    ]:
        bad.append(json.dumps(data | {"asof": fields}))
    for raw in bad:
        result = compile_sql(session, **OPTIONS, statistics=raw)
        assert result.status == "INPUT_REJECTED"
        assert (
            json.loads(result.document)["cli_errors"][0]["kind"] == "statistics_input"
        )
        assert b"private_value" not in result.document


def test_statistics_choose_an_additional_native_equality_and_keep_the_original(
    tmp_path,
):
    root = join(tmp_path)
    session = ProjectSession(root)
    before = emit(session)
    assert "index_advice" not in before
    doc = emit(session, index_advice=True)
    advice = doc.pop("index_advice")
    assert doc == before
    assert advice["reason"] == "no_statistics" and advice["plan"] == "baseline"
    (candidate,) = advice["candidates"]
    assert candidate["keys"] == ["`customer_name`"]
    assert (
        candidate["left"]["relation"] == "buyers"
        and candidate["right"]["relation"] == "events"
    )
    assert "96000" in candidate["counterexample"]
    # The statement whose digest the report shows gains nothing from this index alone.
    assert "default SQL cannot look this index up" in candidate["applies_when"]
    assert "--statistics" in candidate["applies_when"]
    stats = json.dumps(snapshot(doc))
    made = compile_sql(session, **OPTIONS, index_advice=True, statistics=stats)
    cmd = command(root, "--index-advice", "--statistics", stats, "--format", "json")
    assert (cmd.returncode, cmd.stdout, cmd.stderr) == (0, made.document, b"")
    after = json.loads(made.document)
    decision = after.pop("index_advice")
    assert (
        decision["plan"] == "exact_with_lookup"
        and decision["reason"] == "selective_lookup"
    )
    assert decision["candidate_pairs_upper_bound"] == 300
    assert decision["statement_sha256"] == advice["statement_sha256"]
    assert after == emit(session, statistics=stats)
    assert before == emit(session)
    native = " AND (`m0`.`customer_name` = `m1`.`customer_name`)"
    assert after["sql"].count("COLLATE utf8mb4_0900_bin") == 2
    # The new native equality beside a range also triggers the existing
    # MySQL index-intersection safeguard in this query.
    protected = before["sql"].replace(
        "firstmatch=on", "firstmatch=on,index_merge_intersection=off"
    )
    assert (
        after["sql"].count(native) == 1
        and after["sql"].replace(native, "") == protected
    )
    assert {k for k in after if after[k] != before[k]} == {"sql", "ranges"}
    (token,) = [r for r in after["ranges"] if r["role"] == "text_lookup_separator"]
    assert (
        token["origins"]
        and after["sql"].encode()[token["start"] : token["end"]] == b" AND "
    )
    output = tmp_path / "saved.json"
    write = command(
        root, "--statistics=" + stats, "--index-advice", "--output", str(output)
    )
    assert write.returncode == 0 and output.read_bytes() == made.document


@pytest.mark.parametrize("limit", ["sql_bytes", "artifact_bytes"])
def test_only_the_larger_rendering_exceeds_the_budget(tmp_path, limit):
    root = join(tmp_path)
    stats = json.dumps(snapshot(emit(root)))
    contract = root / "contract.json"
    document = json.loads(contract.read_bytes())
    bounds: dict[str, int] = {}
    document["environment"].append(
        {"scope": "statement", "key": "resource_limits", "value": bounds}
    )

    def cap(n: int):
        bounds[limit] = n
        contract.write_text(json.dumps(document), encoding="utf-8")

    def size():
        reply = compile_sql(root, **OPTIONS, statistics=stats, index_advice=True)
        doc = json.loads(reply.document)
        assert doc["index_advice"]["plan"] == "exact_with_lookup"
        if limit == "sql_bytes":
            return len(doc["sql"].encode())
        return len(reply.document)  # Includes the report and final newline.

    # The premise itself is part of the document. Measure again with the
    # actual number of digits before crossing the boundary by one byte.
    cap(1_000_000)
    cap(size())
    boundary = size()
    cap(boundary)
    assert size() == boundary
    cap(boundary - 1)
    baseline = emit(root)
    chosen = emit(root, statistics=stats)
    if limit == "sql_bytes":
        assert chosen == baseline
    else:
        # Without the report even the alternative still fits.
        assert chosen["sql"] != baseline["sql"]
    report = emit(root, statistics=stats, index_advice=True)
    decision = report.pop("index_advice")
    assert report == baseline
    assert decision["plan"] == "baseline"
    assert decision["reason"] == "statement_limit"
    assert decision["candidate_pairs_upper_bound"] == 300
    cap(1)
    refused = compile_sql(root, **OPTIONS, statistics=stats, index_advice=True)
    assert refused == compile_sql(root, **OPTIONS) and refused.status == "BLOCKED"
    assert json.loads(refused.document)["blockers"][0]["code"] == "PIE-B1007"


@pytest.mark.parametrize(
    ("left", "right", "bound"),
    [
        ({"selected": 301, "distinct": 301}, {}, 301),
        ({}, {"distinct": 29998, "max_frequency": 3}, 900),
        ({"distinct": 1}, {}, 300),
        ({}, {"distinct": 15000, "max_frequency": 2}, 600),
        ({"selected": 1500, "distinct": 1500}, {}, 1500),
        (
            {"rows": 5000, "selected": 250, "distinct": 250},
            {"rows": 5000, "distinct": 5000},
            250,
        ),
        (
            {"rows": 3, "selected": 3, "distinct": 3},
            {"rows": 50000, "distinct": 49998, "max_frequency": 3},
            9,
        ),
    ],
)
def test_lookup_uses_filtered_counts_and_native_duplicates_on_both_routes(
    tmp_path, left, right, bound
):
    root = join(tmp_path, QUERY.replace("<= 300", f"<= {left.get('selected', 300)}"))
    before = emit(root)
    data = snapshot(before)
    data["left"].update(left)
    data["right"].update(right)
    raw = json.dumps(data)
    chosen = compile_sql(root, **OPTIONS, statistics=raw, index_advice=True)
    cmd = command(root, "--index-advice", "--statistics", raw)
    assert (cmd.returncode, cmd.stdout, cmd.stderr) == (0, chosen.document, b"")
    doc = json.loads(chosen.document)
    report = doc.pop("index_advice")
    assert report["plan"] == "exact_with_lookup"
    assert report["candidate_pairs_upper_bound"] == bound
    assert doc["sql"].count("COLLATE utf8mb4_0900_bin") == 2
    assert doc["sql"].count(" AND (`m0`.`customer_name` = `m1`.`customer_name`)") == 1
    assert doc == emit(root, statistics=raw)
    assert before == emit(root)


def test_distinct_left_keys_cannot_all_hit_the_largest_right_bucket(tmp_path):
    root = join(tmp_path)
    before = emit(root)
    data = snapshot(before)
    # One bucket of 12,001 rows and 17,999 singletons. At most one of 300
    # distinct probes can hit it. One duplicate can replace a singleton.
    data["right"].update(distinct=18000, max_frequency=12001)
    for distinct, reason in [(300, "selective_lookup"), (299, "repeated_keys")]:
        data["left"]["distinct"] = distinct
        doc = emit(root, index_advice=True, statistics=json.dumps(data))
        advice = doc.pop("index_advice")
        assert advice["reason"] == reason
        assert advice["candidate_pairs_upper_bound"] == 300 * 12001
        if reason == "repeated_keys":
            assert doc == before
        else:
            assert doc["sql"] != before["sql"]


def test_sparse_right_index_can_make_mysql_reverse_the_lookup(tmp_path):
    root = join(tmp_path, QUERY.replace("<= 300", "<= 376"))
    before = emit(root)
    data = snapshot(before)
    data["right"].update(rows=24000, nulls=23935, distinct=65)
    # At most 65 pairs match in each case. MySQL can still cost a probe
    # by the average size of a bucket across the entire index.
    for rows, selected, nulls in [(130, 65, 0), (130, 66, 1), (17600, 376, 0)]:
        data["left"].update(
            rows=rows, selected=selected, nulls=nulls, distinct=selected - nulls
        )
        doc = emit(root, index_advice=True, statistics=json.dumps(data))
        advice = doc.pop("index_advice")
        assert advice["candidate_pairs_upper_bound"] == selected - nulls
        if selected == 65:
            assert advice["plan"] == "exact_with_lookup"
        else:
            assert advice["reason"] == "broad_filter" and doc == before


def test_selectivity_counts_null_probes_and_uses_integer_cutoffs(tmp_path):
    root = join(tmp_path)
    before = emit(root)
    data = snapshot(before)
    rows = 2**63 - 1
    data["right"].update(rows=rows, distinct=rows)
    # Only one probe can match. NULLs still count as filtered rows.
    limit = rows // 2 - 9
    for selected in (limit, limit + 1):
        data["left"].update(
            rows=rows, selected=selected, nulls=selected - 1, distinct=1
        )
        doc = emit(root, index_advice=True, statistics=json.dumps(data))
        report = doc.pop("index_advice")
        assert report["candidate_pairs_upper_bound"] == 1
        if selected == limit:
            assert report["plan"] == "exact_with_lookup"
        else:
            assert report["reason"] == "broad_filter" and doc == before


def test_left_filter_access_is_unknown_even_with_a_small_probe_count(tmp_path):
    root = join(tmp_path)
    before = emit(root)
    data = snapshot(before)
    # The filtered probes and exact upper bounds are identical. A missing
    # index on the filter can make MySQL overestimate the number of probes.
    for rows, eligible in [(60000, True), (60001, False)]:
        data["left"]["rows"] = rows
        doc = emit(root, index_advice=True, statistics=json.dumps(data))
        report = doc.pop("index_advice")
        assert report["candidate_pairs_upper_bound"] == 300
        if eligible:
            assert report["plan"] == "exact_with_lookup"
        else:
            assert report["reason"] == "broad_filter" and doc == before


def test_small_right_table_keeps_baseline_even_with_one_unique_probe(tmp_path):
    root = join(tmp_path)
    before = emit(root)
    data = snapshot(before)
    data["left"].update(rows=5000, selected=1, distinct=1)
    data["right"].update(rows=4999, distinct=4999)
    doc = emit(root, statistics=json.dumps(data), index_advice=True)
    assert doc.pop("index_advice")["reason"] == "small_or_empty"
    assert doc == before


def test_repeated_right_keys_are_costed_even_with_few_filtered_rows(tmp_path):
    root = join(tmp_path)
    before = emit(root)
    data = snapshot(before)
    data["left"].update(rows=23000, distinct=1)
    data["right"].update(rows=23000, distinct=22601, max_frequency=400)
    doc = emit(root, index_advice=True, statistics=json.dumps(data))
    advice = doc.pop("index_advice")
    assert advice["reason"] == "repeated_keys" and doc == before
    assert advice["candidate_pairs_upper_bound"] == 120000


@pytest.mark.parametrize(
    "kind,predicate",
    [
        ("query", "1 <= buyers.id <= 300"),
        ("table", "42 < buyers.id < 343"),
        ("query", "101 <= buyers.id and buyers.id <= 400"),
        ("table", "buyers.id >= 1 and 301 > buyers.id"),
    ],
)
def test_integer_intervals_use_the_original_predicate_and_statement_digest(
    tmp_path, kind, predicate
):
    source = QUERY.replace("query report:", f"{kind} report:")
    original = emit(join(tmp_path, source), kind=kind)
    root = join(tmp_path, source.replace("buyers.id <= 300", predicate))
    before = emit(root, kind=kind)
    advice = emit(root, kind=kind, index_advice=True)
    report = advice.pop("index_advice")
    assert advice == before and report["reason"] == "unsupported_statement"
    assert report["statement_sha256"] == snapshot(before)["statement_sha256"]
    stale = json.dumps(snapshot(original))
    assert emit(root, kind=kind, statistics=stale) == before
    selected = emit(
        root, kind=kind, statistics=json.dumps(snapshot(before)), index_advice=True
    )
    assert selected["index_advice"]["plan"] == "exact_with_lookup"
    assert selected["sql"].count("COLLATE utf8mb4_0900_bin") == 2
    native = " AND (`m0`.`customer_name` = `m1`.`customer_name`)"
    assert selected["sql"].replace(native, "") == before["sql"]


@pytest.mark.parametrize(
    ("side", "changes", "reason"),
    [
        ("left", {"selected": 1875, "distinct": 1875}, "broad_filter"),
        ("right", {"distinct": 14999, "max_frequency": 3}, "broad_filter"),
        ("right", {"indexed": False}, "no_leading_index"),
        ("right", {"distinct": 17999, "max_frequency": 12002}, "many_candidates"),
        ("left", {"selected": 1501, "distinct": 1501}, "many_candidates"),
        ("left", {"selected": 0, "distinct": 0}, "small_or_empty"),
        ("left", {"nulls": 300, "distinct": 0}, "small_or_empty"),
        ("right", {"rows": 0, "distinct": 0, "max_frequency": 0}, "small_or_empty"),
        ("left", {"relation": "other"}, "snapshot_mismatch"),
        ("right", {"namespace": "other"}, "snapshot_mismatch"),
        ("right", {"column": "label"}, "snapshot_mismatch"),
    ],
)
def test_estimates_that_do_not_justify_a_lookup_keep_the_whole_document(
    tmp_path, side, changes, reason
):
    root = join(tmp_path)
    before = emit(root)
    data = snapshot(before)
    data[side].update(changes)
    after = emit(root, index_advice=True, statistics=json.dumps(data))
    decision = after.pop("index_advice")
    assert decision["plan"] == "baseline" and decision["reason"] == reason
    assert after == before
    if reason == "snapshot_mismatch":
        assert decision["candidate_pairs_upper_bound"] is None


def test_worst_bucket_uses_native_equivalence_classes_and_wide_integer_products(
    tmp_path,
):
    root = join(tmp_path)
    data = snapshot(emit(root))
    for left, right in [(240, 400), (2**63 - 1, 2**63 - 1)]:
        data["left"].update(rows=left, selected=left, distinct=1)
        data["right"].update(rows=right, distinct=1, max_frequency=right)
        decision = emit(root, index_advice=True, statistics=json.dumps(data))[
            "index_advice"
        ]
        assert decision["plan"] == "baseline"
        assert decision["candidate_pairs_upper_bound"] == left * right


def test_advice_is_opt_in_and_only_named_emissions_can_consume_it(tmp_path):
    root = join(tmp_path)
    base = emit(root)
    stats = json.dumps(snapshot(base))
    assert base == emit(root, index_advice=False, statistics=None)
    for extra in (
        {"statistics": stats, "dialect": "postgres"},
        {"statistics": stats, "rewrite_rules": "off"},
        {"statistics": stats, "literal_policy": "bind-safe"},
        {"statistics": stats, "kind": "check"},
        {"index_advice": True, "dialect": "sqlite"},
        {"index_advice": True, "dialect": "duckdb"},
        {"index_advice": True, "kind": "check"},
    ):
        rejected = OPTIONS.copy()
        rejected.update(extra)
        reply = compile_sql(root, **rejected)
        assert reply.status == "INPUT_REJECTED"
        assert "sql" not in json.loads(reply.document)
    for key, invalid in (("index_advice", 1), ("statistics", stats.encode())):
        rejected = OPTIONS.copy()
        rejected[key] = invalid
        with pytest.raises(TypeError, match=key):
            compile_sql(root, **rejected)
    for args in (
        ["--statistics", stats, "--statistics", stats],
        ["--statistics", stats, "--all"],
        ["--index-advice", "--all"],
        ["--index-advice", "--format", "text"],
    ):
        child = command(root, *args)
        assert child.returncode == 2 and b"SELECT " not in child.stdout


def test_snapshot_rejects_malformed_counts_and_names_without_echoing_values(tmp_path):
    root = join(tmp_path)
    data = snapshot(emit(root))
    raw = json.dumps(data)
    assert raw.count('"indexed"') == 1
    bad = [
        raw.replace('"indexed"', r'"in\u0064exed": false, "indexed"'),
        raw.replace('"nulls": 0', '"nulls": NaN', 1),
        raw.replace('"nulls": 0', '"nulls": 1e999', 1),
        raw.replace("events", r"\ud800"),
        raw + " " * 16384,
        "@snapshot.json",
        "private_value",
        "[]",
        "{}",
        "null",
        "",
        json.dumps(data | {"format": "pietto.statistics.v2"}),
        json.dumps(data | {"statement_sha256": "A" * 64}),
        json.dumps(data | {"statement_sha256": "a" * 63}),
        json.dumps(data | {"collation": "utf8mb4_0900_bin"}),
        json.dumps(data | {"histogram": ["private_value"]}),
    ]
    for key, value in [
        ("rows", None),
        ("rows", True),
        ("rows", 1.0),
        ("rows", "30000"),
        ("rows", -1),
        ("rows", 2**63),
        ("indexed", 1),
        ("nulls", 30001),
        ("distinct", 0),
        ("distinct", 30001),
        ("max_frequency", 0),
        ("max_frequency", 2),
        ("namespace", ""),
        ("column", "bad\0name"),
        ("relation", "x" * 65),
        ("value", "private_value"),
    ]:
        bad.append(json.dumps(data | {"right": data["right"] | {key: value}}))
    for change in [
        {"selected": 30001},
        {"nulls": 301},
        {"distinct": 301},
        {"selected": 0},
    ]:
        bad.append(json.dumps(data | {"left": data["left"] | change}))
    for record in bad:
        result = compile_sql(root, **OPTIONS, statistics=record, index_advice=True)
        assert result.status == "INPUT_REJECTED"
        doc = json.loads(result.document)
        assert doc["cli_errors"][0]["kind"] == "statistics_input" and "sql" not in doc
        assert (
            b"private_value" not in result.document
            and b"index_advice" not in result.document
        )


def test_stale_estimates_and_unqualified_versions_cannot_change_the_default(tmp_path):
    session = ProjectSession(join(tmp_path))
    original = emit(session)
    raw = json.dumps(snapshot(original))
    join(tmp_path, QUERY.replace("<= 300", "<= 299"))
    emitted = emit(session, statistics=raw, index_advice=True)
    assert emitted.pop("index_advice")["reason"] == "snapshot_mismatch"
    assert emitted == emit(session)
    assert emitted != original
    join(tmp_path)
    contract = tmp_path / "contract.json"
    document = json.loads(contract.read_bytes())
    document["target"]["release"] = "8.4.12"
    contract.write_text(json.dumps(document), encoding="utf-8")
    refusal = compile_sql(session, **OPTIONS, index_advice=True, statistics=raw)
    assert refusal == compile_sql(session, **OPTIONS) and refusal.status == "BLOCKED"
    assert (
        json.loads(refusal.document)["blockers"][0]["subject"]["detail"]
        == "target_release_mismatch"
    )


@pytest.mark.parametrize(
    ("code", "collation"),
    [
        (QUERY.replace("    where buyers.id <= 300\n", ""), COLLATION),
        (QUERY.replace("buyers.id <=", "events.id <="), COLLATION),
        (QUERY.replace("buyers.id <= 300", "buyers.id <= 300.5"), COLLATION),
        (QUERY.replace("buyers.id <= 300", "300.0 == buyers.id"), COLLATION),
        (QUERY.replace("buyers.id <=", "1 <= events.id <="), COLLATION),
        (QUERY.replace("buyers.id <=", "1.5 <= buyers.id <="), COLLATION),
        (QUERY.replace("buyers.id <= 300", "1 <= buyers.id <= events.id"), COLLATION),
        (QUERY.replace("buyers.id <= 300", "1 <= buyers.id <= 300.5"), COLLATION),
        (QUERY.replace("buyers.id <=", "buyers.id > 0 and events.id <="), COLLATION),
        (QUERY.replace("buyers.id <=", "buyers.id > 0.5 and buyers.id <="), COLLATION),
        (QUERY.replace("buyers.id <=", "buyers.id > 0 or buyers.id <="), COLLATION),
        (
            QUERY.partition("    where")[0]
            + """    group by buyers.id
    select buyer_id = buyers.id, n = count()
    having buyer_id <= 300
""",
            COLLATION,
        ),
        (QUERY.replace("inner join", "left join"), COLLATION),
        (
            QUERY.replace("buyers.label == events.label", "buyers.id == events.id"),
            COLLATION,
        ),
        (QUERY, "utf8mb4_0900_bin"),
    ],
)
def test_snapshot_never_establishes_eligibility(tmp_path, code, collation):
    root = join(tmp_path, code, collation)
    before = emit(root)
    raw = json.dumps(snapshot(before))
    assert emit(root, statistics=raw) == before
    assert (
        emit(root, statistics=raw, index_advice=True)["index_advice"]["plan"]
        == "baseline"
    )


@pytest.mark.parametrize(
    "query",
    [
        """    from events
    where any(b.id == events.id for b in buyers)
    select id
    order by id
    limit 10""",
        """    from buyers
    inner join events on buyers.label == events.label
    where buyers.id <= 300
    select buyer_id = buyers.id, flagged = any(b.id == events.id for b in buyers)""",
    ],
)
def test_nested_reads_preclude_simple_index_candidates(tmp_path, query):
    root = join(tmp_path, SOURCES + query + "\n")
    original = emit(root)
    assert "EXISTS" in original["sql"]
    raw = json.dumps(snapshot(original))
    advised = emit(root, index_advice=True, statistics=raw)
    report = advised.pop("index_advice")
    assert advised == original
    assert report["candidates"] == []
    assert report["reason"] == "unsupported_statement"


@pytest.mark.parametrize("side", [0, 1])
def test_lookup_needs_the_declared_native_profile_on_both_columns(tmp_path, side):
    root = join(tmp_path)
    contract = root / "contract.json"
    document = json.loads(contract.read_bytes())
    domain = document["sources"][side]["fields"][1]["representation"]["domain"]
    domain["padding"] = "PAD SPACE"
    contract.write_text(json.dumps(document), encoding="utf-8")
    baseline = emit(root)
    after = emit(root, statistics=json.dumps(snapshot(baseline)), index_advice=True)
    decision = after.pop("index_advice")
    assert after == baseline
    assert decision["reason"] == "unsupported_statement" and not decision["candidates"]


def test_reversed_operands_and_nullable_groups_use_the_same_physical_sides(tmp_path):
    root = join(
        tmp_path,
        QUERY.replace("buyers.label == events.label", "events.label == buyers.label"),
    )
    before = emit(root)
    data = snapshot(before)
    data["left"].update(nulls=150, distinct=75)
    data["right"].update(nulls=2, distinct=29997, max_frequency=2)
    after = emit(root, index_advice=True, statistics=json.dumps(data))
    decision = after["index_advice"]
    assert decision["plan"] == "exact_with_lookup"
    assert decision["candidate_pairs_upper_bound"] == 300
    assert " AND (`m1`.`customer_name` = `m0`.`customer_name`)" in after["sql"]


@pytest.mark.parametrize("dialect,old", [("postgres", "18.6"), ("mysql", "8.4.12")])
def test_ordered_table_advice_is_all_or_nothing_and_keeps_release_checks(
    tmp_path, dialect, old
):
    code, contract = payments(dialect, "table", "asc")
    root = project.write(tmp_path, {"main.pietto": code}, contract)
    options = OPTIONS | {"kind": "table", "dialect": dialect}
    verified = compile_sql(root, **options, index_advice=True)
    doc = json.loads(verified.document)
    assert doc.pop("index_advice")["reason"] == "ordered_limit"
    assert doc == json.loads(compile_sql(root, **options).document)
    (root / "main.pietto").write_text(
        code.replace("price asc, id", "price asc, price, id"), encoding="utf-8"
    )
    repeated = emit(root, kind="table", dialect=dialect, index_advice=True)
    assert not repeated["index_advice"]["candidates"]
    contract["target"]["release"] = old
    project.write(tmp_path, {"main.pietto": code}, contract)
    blocked = compile_sql(root, **options, index_advice=True)
    assert blocked == compile_sql(root, **options) and blocked.status == "BLOCKED"
    refusal = json.loads(blocked.document)
    assert "sql" not in refusal and "index_advice" not in refusal
    assert refusal["blockers"][0]["subject"]["detail"] == "target_release_mismatch"


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_an_order_above_a_relation_that_the_sql_keeps_apart_has_no_candidate(
    tmp_path, dialect
):
    """Five steps that each read the one before twice stand in a relation of their own."""
    code, contract = payments(dialect, "query", "asc")
    for steps in (3, 5):
        lets = "    let s0 = id\n" + "".join(
            f"    let s{n} = s{n - 1} * s{n - 1} % 1000 + s{n - 1}\n"
            for n in range(1, steps + 1)
        )
        text = code.replace("    from payments\n", f"    from payments\n{lets}")
        text = text.replace("price = n\n", f"price = n, last = s{steps}\n")
        root = project.write(tmp_path / str(steps), {"main.pietto": text}, contract)
        candidates = emit(root, dialect=dialect, index_advice=True)["index_advice"][
            "candidates"
        ]
        assert bool(candidates) is (steps == 3), steps


def test_example_follows_the_scan_even_when_other_contract_sources_exist(tmp_path):
    root = Path(__file__).resolve().parents[1] / "examples/index-advice"
    order = emit(root, name="first_events", index_advice=True)
    decision = order["index_advice"]
    assert decision["reason"] == "ordered_limit"
    (index,) = decision["candidates"]
    assert index["relation"] == "events" and index["keys"] == [
        "(`amount_cents` IS NULL) ASC",
        "`amount_cents` ASC",
        "`id` ASC",
    ]
    stats = (root / "statistics.json").read_text(encoding="utf-8")
    selected = emit(root, name="matches", index_advice=True, statistics=stats)
    assert selected["index_advice"]["plan"] == "exact_with_lookup"
    assert selected["index_advice"]["candidate_pairs_upper_bound"] == 300
    # A digest for the join gives no evidence for an unrelated statement.
    assert order == emit(root, name="first_events", index_advice=True, statistics=stats)
    for name in ("pietto.toml", "contract.json", "main.pietto"):
        (tmp_path / name).write_bytes((root / name).read_bytes())
    main = tmp_path / "main.pietto"
    source = main.read_text(encoding="utf-8")
    main.write_text(
        source.replace("price = amount_cents", "price = id % 7"), encoding="utf-8"
    )
    computed = emit(tmp_path, name="first_events", index_advice=True)
    assert computed["index_advice"]["candidates"] == []


def test_model_request_cannot_use_options_for_named_queries(tmp_path):
    for option in ("--statistics={}", "--index-advice"):
        result = subprocess.run(
            [
                sys.executable,
                "-I",
                "-c",
                "from pietto.cli import main; raise SystemExit(main())",
                "emit-sql",
                "--project",
                str(tmp_path),
                "--request",
                "-",
                "--dialect",
                "mysql",
                "--emission-contract",
                "contract.json",
                option,
            ],
            input=b"invalid",
            capture_output=True,
            check=False,
            timeout=30,
        )
        assert result.returncode == 2
        assert json.loads(result.stdout)["cli_errors"][0]["kind"] == (
            "statistics_input" if option.startswith("--statistics") else "index_advice"
        )

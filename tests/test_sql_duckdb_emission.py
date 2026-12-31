"""DuckDB emission through its independent adapter (AD78.03).

The expected SQL bytes, blockers and suggestions are those of
docs/spec/duckdb-arrow-route-v1.md, written before the runs. Every document
is read through `compile_sql`, which returns the bytes of `pietto emit-sql
--project ... --format json`; tampered artifacts are labelled forgeries.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

import pytest

from _pietto_repo_facts import REPOSITORY_FACTS
from _pietto_sql_duckdb import (
    DATA_BODY,
    DATA_FIELDS,
    DATA_HEADER,
    FIELDS,
    HEADER,
    INT,
    JOINED,
    JOINED_HEADER,
    ORDERED,
    ORDERED_SQL,
    PREDICATED,
    PREDICATED_SQL,
    PROJECTION,
    PROJECTION_SQL,
    RANKED_FIRST,
    RANKED_JOINS,
    SELF_JOINED,
    SELF_JOINED_SQL,
    TYPED_FIELDS,
    TYPED_HEADER,
    UUID_BODY,
    UUID_FIELDS,
    UUID_HEADER,
    UUID_OPTIONAL,
    asof_joins,
    contract,
    fenced_ctes,
    filtered,
    joined_contract,
    narrowed,
    representation,
    set_read_in_part,
    source_entry,
    statement,
    write,
)
from pietto import execution
from pietto.cli import main
from pietto.compiler import compile_sql

REPO_ROOT = Path(__file__).resolve().parents[1]


def selected(body: str) -> dict[str, Any]:
    kind = "query" if body.startswith("query") else "table"
    return {"module": "main.pietto", "kind": kind, "name": "result"}


def emit(
    root: Path, body: str, dialect: str = "duckdb", policy: str = "preserve"
) -> tuple[str, dict[str, Any]]:
    emission = compile_sql(
        root,
        **selected(body),
        dialect=dialect,
        emission_contract="contract.json",
        literal_policy=policy,
    )
    document = json.loads(emission.document)
    if dialect == "duckdb" and (document.get("sql") or "").startswith("WITH "):
        fenced_ctes(document)
    if dialect == "duckdb" and " ASOF " in (document.get("sql") or ""):
        asof_joins(document)
    return emission.status, document


def blockers(document: dict[str, Any]) -> list[tuple[str, str]]:
    return [(b["code"], b["subject"]["detail"]) for b in document["blockers"]]


OPERATORS = {"==": "=", "!=": "<>", "<": "<", "<=": "<=", ">": ">", ">=": ">="}


@pytest.mark.parametrize("operator", OPERATORS)
def test_a_filtered_query_is_one_select_over_the_registered_capture(
    tmp_path: Path, operator: str
) -> None:
    body = filtered(operator)
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED" and document["format"] == "pietto.sql-emission.v2"
    assert document["sql"] == (
        'SELECT "c0" AS "id", "c4" AS "price" FROM temp.main."pietto_arrow_0"'
        f' WHERE "c1" {OPERATORS[operator]} CAST($1 AS BIGINT)'
    )
    assert document["target"]["family"] == "duckdb"
    assert document["target"]["release"] == "2.0.1"
    assert document["fixed_values"] == [] and document["binding_obligations"] == []
    (use,) = document["parameter_uses"]
    assert document["sql"][use["range"]["start"] : use["range"]["end"]] == "$1"
    assert (use["owner"], use["server_index"], use["physical_type"]) == (
        {"kind": "parameter", "parameter": 0},
        1,
        "duckdb_bigint",
    )
    (parameter,) = document["parameters"]
    assert (parameter["name"], parameter["tag"], parameter["nullable"]) == (
        "min_amount",
        "Int",
        False,
    )
    columns = [
        (
            c["label"],
            c["logical_type"]["name"],
            c["nullable"],
            c["correspondence"]["field"],
        )
        for c in document["columns"]
    ]
    assert columns == [("id", "Int", False, 0), ("price", "Float", False, 4)]
    # The ranges cover the statement byte for byte, in order.
    ends = [(r["start"], r["end"]) for r in document["ranges"]]
    assert ends[0][0] == 0 and ends[-1][1] == len(document["sql"].encode())
    assert all(a[1] == b[0] for a, b in zip(ends, ends[1:]))


def test_a_pattern_from_a_parameter_keeps_its_escape_clause(tmp_path: Path) -> None:
    """Only a literal pattern can be read for a `!` before the statement runs."""
    body = (
        "query result(pattern: Text):\n    from orders\n"
        '    where note like pattern or note like "a%"\n    select id\n'
    )
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", document
    assert document["sql"].endswith(
        """ WHERE ("c2" LIKE CAST($1 AS VARCHAR) ESCAPE '!') OR ("c2" LIKE 'a%')"""
    )


def test_predicates_number_each_parameter_at_its_first_read(tmp_path: Path) -> None:
    """PREDICATED's placeholders in the order of first reads in the SQL, one
    per parameter, each read cast to its type and documented as one use of
    its parameter, whose reads list exactly those uses."""
    status, document = emit(write(tmp_path / "p", PREDICATED, contract()), PREDICATED)
    assert (status, document["sql"]) == ("VERIFIED", PREDICATED_SQL)
    sql = document["sql"].encode()
    uses = document["parameter_uses"]
    assert [
        (
            sql[u["range"]["start"] : u["range"]["end"]],
            u["use"],
            u["owner"],
            u["server_index"],
            u["physical_type"],
        )
        for u in uses
    ] == [
        (b"$1", 0, {"kind": "parameter", "parameter": 1}, 1, "duckdb_bigint"),
        (b"$2", 1, {"kind": "parameter", "parameter": 0}, 2, "duckdb_varchar"),
        (b"$3", 2, {"kind": "parameter", "parameter": 2}, 3, "duckdb_boolean"),
        (b"$4", 3, {"kind": "parameter", "parameter": 3}, 4, "duckdb_double"),
        (b"$1", 4, {"kind": "parameter", "parameter": 1}, 1, "duckdb_bigint"),
    ]
    ranges = {(r["start"], r["end"]): r["subject"] for r in document["ranges"]}
    for parameter in document["parameters"]:
        assert parameter["reads"] == [
            ranges[u["range"]["start"], u["range"]["end"]]
            for u in uses
            if u["owner"]["parameter"] == parameter["parameter"]
        ]
    assert [p["name"] for p in document["parameters"]] == [
        "label",
        "low",
        "flag",
        "cap",
    ]
    ends = [(r["start"], r["end"]) for r in document["ranges"]]
    assert ends[0][0] == 0 and ends[-1][1] == len(sql)
    assert all(a[1] == b[0] for a, b in zip(ends, ends[1:]))


# Each literal written with its type and sign, null tests, and NOT of a test.
FILTER_FORMS = {
    "least_int": (
        "amount > -9223372036854775808",
        '"c1" > CAST(-9223372036854775808 AS BIGINT)',
    ),
    "greatest_int": (
        "amount <= 9223372036854775807",
        '"c1" <= CAST(9223372036854775807 AS BIGINT)',
    ),
    "negative_zero": ("price == -0.0", "\"c4\" = CAST('-0.0' AS DOUBLE)"),
    "shortest_float": (
        "price >= 0.000001 and price < 0.1",
        "\"c4\" >= CAST('1e-06' AS DOUBLE) AND \"c4\" < CAST('0.1' AS DOUBLE)",
    ),
    "text": (
        r'''note == "it's a \\ \"q\" é"''',
        '"c2" = ' + "'it''s a \\ \"q\" é'",
    ),
    "bool": ("ok != False", '"c3" <> FALSE'),
    "null_tests": (
        "note is not None or not (ok == True)",
        '"c2" IS NOT NULL OR (NOT "c3" = TRUE)',
    ),
    "two_reads": ("amount >= id", '"c1" >= "c0"'),
    "boolean": ("not ok", 'NOT "c3"'),
    "bounds": ("id <= amount <= 10", '"c1" BETWEEN "c0" AND CAST(10 AS BIGINT)'),
    "negated_list": (
        "id not in (amount, 4, None)",
        '"c0" NOT IN ("c1", CAST(4 AS BIGINT), NULL)',
    ),
    "empty_list": ("id in ()", "FALSE"),
    "empty_negated_list": ("id not in ()", "TRUE"),
    "literal_on_the_left": ("-5 < amount", 'CAST(-5 AS BIGINT) < "c1"'),
}


@pytest.mark.parametrize("case", FILTER_FORMS)
def test_literals_keep_their_type_and_sign(tmp_path: Path, case: str) -> None:
    where, sql = FILTER_FORMS[case]
    body = (
        f"table result:\n    from orders\n    where {where}\n    select:\n        id\n"
    )
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    prefix = 'SELECT "c0" AS "id" FROM temp.main."pietto_arrow_0" WHERE '
    assert (status, document["sql"]) == ("VERIFIED", prefix + sql)
    assert document["format"] == "pietto.sql-emission.v1"
    assert document["parameter_uses"] == []


def test_distinct_filter_and_order_bind_the_written_fields(tmp_path: Path) -> None:
    body = (
        "query result(lo: Int, hi: Int):\n    from orders\n"
        "    where ok and lo <= amount <= hi and id in (hi, lo)\n"
        "    select distinct c0 = note, amount\n    order by note, amount\n    limit 5\n"
    )
    status, doc = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED"
    assert doc["sql"] == (
        'SELECT DISTINCT "c2" AS "c0", "c1" AS "amount" FROM temp.main."pietto_arrow_0"'
        ' WHERE ("c3" AND "c1" BETWEEN CAST($1 AS BIGINT) AND CAST($2 AS BIGINT))'
        ' AND "c0" IN (CAST($2 AS BIGINT), CAST($1 AS BIGINT))'
        ' ORDER BY "pietto_arrow_0"."c2" ASC NULLS LAST,'
        ' "pietto_arrow_0"."c1" ASC NULLS LAST LIMIT 5'
    )
    assert doc["ranges"][1]["subject"]["kind"] == "distinct"
    assert [u["server_index"] for u in doc["parameter_uses"]] == [1, 2, 2, 1]


def test_counts_of_distinct_tuples_keep_all_sources(tmp_path: Path) -> None:
    body = (
        "table result:\n    from orders\n    group by ok\n"
        "    select ok, n = count_distinct(note, price), k = count_distinct(id)\n"
        "    having n > 0\n    order by n\n"
    )
    status, doc = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED"
    pair = 'count(DISTINCT row("c2", "c4")) FILTER (WHERE "c2" IS NOT NULL AND "c4" IS NOT NULL)'
    sql = doc["sql"]
    assert pair in sql
    assert sql.count(pair.replace('"c', '"pietto_arrow_0"."c')) == 2
    assert 'count(DISTINCT "c0")' in sql
    n, k = doc["columns"][1:]
    assert n["representation"] == k["representation"]
    assert n["representation"]["domain"]["min"] == "0"
    assert n["nullable"] is k["nullable"] is False
    assert n["correspondence"]["field"] is None
    assert k["correspondence"]["field"] == 0
    refs = [r["subject"] for r in doc["ranges"] if r["role"] == "column"]
    assert refs[1:3] == refs[3:5] and refs[1] != refs[2]


def test_a_projection_names_only_pietto_owned_identifiers(tmp_path: Path) -> None:
    body = PROJECTION.replace("        note\n", "        label = note\n")
    key = source_entry()
    key["relation"]["name"] = "Odd key/é"
    for field in key["fields"]:
        field["column"] = "Caller " + field["column"]
    header = HEADER.replace('duckdb.arrow("orders")', 'duckdb.arrow("Odd key/é")')
    status, document = emit(write(tmp_path / "p", body, contract(key), header), body)
    assert (status, document["format"]) == ("VERIFIED", "pietto.sql-emission.v1")
    assert document["sql"] == PROJECTION_SQL.replace('"note"', '"label"')
    assert "parameters" not in document and document["parameter_uses"] == []
    assert [c["nullable"] for c in document["columns"]] == [False, True]


def _grouped(select: str, rest: str = "", head: str = "table result:") -> str:
    """A statement over `orders` grouped by `note`, selecting it and `select`."""
    return (
        f"{head}\n    from orders\n    group by note\n    select:\n        note\n"
        f"        {select}\n{rest}"
    )


GROUPED_FORMS = {
    "global": (
        "table result:\n    from orders\n    select:\n        n = count()\n"
        "        top = max(price)\n",
        'SELECT count(*) AS "n", max("c4") + 0e0 AS "top"'
        ' FROM temp.main."pietto_arrow_0"',
    ),
    "float_key": (
        "table result:\n    from orders\n    group by price\n    select:\n"
        "        price\n        n = count(note)\n",
        'SELECT "c4" + 0e0 AS "price", count("c2") AS "n"'
        ' FROM temp.main."pietto_arrow_0" GROUP BY "pietto_arrow_0"."c4"',
    ),
    "computed_from_a_float_key": (
        "table result:\n    from orders\n    group by price\n    select:\n"
        "        t = -price\n        n = count()\n",
        'SELECT -("c4" + 0e0) AS "t", count(*) AS "n" FROM temp.main."pietto_arrow_0"'
        ' GROUP BY "pietto_arrow_0"."c4"',
    ),
    "where": (
        filtered(">=")
        .replace("    select:", "    group by note\n    select:")
        .replace("        id\n        price\n", "        note\n        n = count()\n"),
        'SELECT "c2" AS "note", count(*) AS "n" FROM temp.main."pietto_arrow_0"'
        ' WHERE "c1" >= CAST($1 AS BIGINT) GROUP BY "pietto_arrow_0"."c2"',
    ),
    "having_count": (
        _grouped("n = count()", "    having n > p\n", "query result(p: Int):"),
        'SELECT "c2" AS "note", count(*) AS "n" FROM temp.main."pietto_arrow_0"'
        ' GROUP BY "pietto_arrow_0"."c2" HAVING count(*) > CAST($1 AS BIGINT)',
    ),
    "having_key": (
        "query result(p: Int):\n    from orders\n    group by id\n    select:\n"
        "        c0 = id\n        s = sum(amount)\n    having c0 != p\n",
        'SELECT "c0" AS "c0", CAST(sum("c1") AS BIGINT) AS "s"'
        ' FROM temp.main."pietto_arrow_0" GROUP BY "pietto_arrow_0"."c0"'
        ' HAVING "pietto_arrow_0"."c0" <> CAST($1 AS BIGINT)',
    ),
    "having_literal_or_parameter": (
        _grouped(
            "n = count()", "    having n > 3 or note != p\n", "query result(p: Text):"
        ),
        'SELECT "c2" AS "note", count(*) AS "n" FROM temp.main."pietto_arrow_0"'
        ' GROUP BY "pietto_arrow_0"."c2"'
        ' HAVING count(*) > CAST(3 AS BIGINT) OR "pietto_arrow_0"."c2" <> CAST($1 AS VARCHAR)',
    ),
    # Either output of one repeated key reads that key's one column.
    "having_repeated_key": (
        "table result:\n    from orders\n    group by id\n    select:\n"
        "        a = id\n        b = id\n        n = count()\n    having b == 1\n",
        'SELECT "c0" AS "a", "c0" AS "b", count(*) AS "n"'
        ' FROM temp.main."pietto_arrow_0" GROUP BY "pietto_arrow_0"."c0"'
        ' HAVING "pietto_arrow_0"."c0" = CAST(1 AS BIGINT)',
    ),
    # One parameter read in both, one placeholder.
    "where_and_having": (
        _grouped(
            "low = min(price)", "    having low > p\n", "query result(p: Float):"
        ).replace("    group by", "    where price < p\n    group by"),
        'SELECT "c2" AS "note", min("c4") + 0e0 AS "low"'
        ' FROM temp.main."pietto_arrow_0"'
        ' WHERE "c4" < CAST($1 AS DOUBLE) GROUP BY "pietto_arrow_0"."c2"'
        ' HAVING min("pietto_arrow_0"."c4") > CAST($1 AS DOUBLE)',
    ),
}


@pytest.mark.parametrize("case", GROUPED_FORMS)
def test_grouped_and_global_aggregates_read_qualified_names(
    tmp_path: Path, case: str
) -> None:
    body, sql = GROUPED_FORMS[case]
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert (status, document["sql"]) == ("VERIFIED", sql)
    ends = [(r["start"], r["end"]) for r in document["ranges"]]
    assert ends[0][0] == 0 and ends[-1][1] == len(sql.encode())
    assert all(a[1] == b[0] for a, b in zip(ends, ends[1:]))


ORDERED_FORMS = {
    "keys_and_limit": (
        PROJECTION + "    order by:\n        id desc\n        amount\n    limit 3\n",
        PROJECTION_SQL + ' ORDER BY "pietto_arrow_0"."c0" DESC NULLS LAST,'
        ' "pietto_arrow_0"."c1" ASC NULLS LAST LIMIT 3',
    ),
    "limit_zero": (PROJECTION + "    limit 0\n", PROJECTION_SQL + " LIMIT 0"),
    "largest_limit": (
        PROJECTION + f"    limit {2**63 - 1}\n",
        PROJECTION_SQL + f" LIMIT {2**63 - 1}",
    ),
    # A bare "c1" in ORDER BY would find the label before the column.
    "field_named_like_a_label": (
        PROJECTION.replace("        note\n", "        c1 = note\n")
        + "    order by:\n        amount\n",
        PROJECTION_SQL.replace('"note"', '"c1"')
        + ' ORDER BY "pietto_arrow_0"."c1" ASC NULLS LAST',
    ),
    "where": (
        filtered(">=") + "    order by:\n        price desc\n        id\n    limit 5\n",
        'SELECT "c0" AS "id", "c4" AS "price" FROM temp.main."pietto_arrow_0"'
        ' WHERE "c1" >= CAST($1 AS BIGINT)'
        ' ORDER BY "pietto_arrow_0"."c4" DESC NULLS LAST,'
        ' "pietto_arrow_0"."c0" ASC NULLS LAST LIMIT 5',
    ),
    "count_key": (
        _grouped("n = count()", "    order by:\n        n desc\n"),
        'SELECT "c2" AS "note", count(*) AS "n" FROM temp.main."pietto_arrow_0"'
        ' GROUP BY "pietto_arrow_0"."c2" ORDER BY count(*) DESC NULLS LAST',
    ),
    "grouped": (ORDERED, ORDERED_SQL),
}


@pytest.mark.parametrize("case", ORDERED_FORMS)
def test_order_keys_restate_their_values_with_nulls_clauses(
    tmp_path: Path, case: str
) -> None:
    body, sql = ORDERED_FORMS[case]
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert (status, document["sql"]) == ("VERIFIED", sql)
    ends = [(r["start"], r["end"]) for r in document["ranges"]]
    assert ends[0][0] == 0 and ends[-1][1] == len(sql.encode())
    assert all(a[1] == b[0] for a, b in zip(ends, ends[1:]))
    uses = [
        sql.encode()[u["range"]["start"] : u["range"]["end"]]
        for u in document["parameter_uses"]
    ]
    assert uses == ([b"$1"] if "$1" in sql else [])


SET_OF_TWO = (
    "table one:\n    from orders\n    select id, price\n\n"
    "table result:\n    {} one, one\n"
)
PICKED = 'temp.main."pietto_arrow_0"'
ONCE = f'WITH "p0" AS MATERIALIZED (SELECT "c0" AS "e0", "c4" AS "e1" FROM {PICKED} AS "r")'
PICKED_FORMS = {
    "distinct": (
        "table result:\n    from orders\n    select distinct price, id\n"
        "    order by price\n",
        f'SELECT DISTINCT "c4" + 0e0 AS "price", "c0" AS "id" FROM {PICKED}'
        ' ORDER BY "pietto_arrow_0"."c4" ASC NULLS LAST',
    ),
    "distinct_computed": (
        "table result:\n    from orders\n    select distinct t = -price\n",
        f'SELECT DISTINCT -"c4" + 0e0 AS "t" FROM {PICKED}',
    ),
    "staged_distinct": (
        "table one:\n    from orders\n    select distinct price\n\n"
        "table result:\n    from one\n    select price\n",
        f'WITH "p0" AS (SELECT DISTINCT "c4" + 0e0 AS "e0" FROM {PICKED} AS "r")'
        ' SELECT "e0" AS "price" FROM "p0" AS "r"',
    ),
    "staged_key_and_extreme": (
        "table result:\n    from orders\n    let p = -price\n    group by p\n"
        "    select p, low = min(price)\n",
        f'WITH "p0" AS (SELECT "c4" AS "f9", -("c4") AS "f10" FROM {PICKED} AS "r"),'
        ' "p1" AS (SELECT "f10" + 0e0 AS "f17", min("f9") + 0e0 AS "f18"'
        ' FROM "p0" AS "r" GROUP BY "f10")'
        ' SELECT "f17" AS "p", "f18" AS "low" FROM "p1" AS "r"',
    ),
    "window_extreme": (
        "table result:\n    from orders\n    select:\n        id\n"
        "        top = max(price) window(partition by note)\n"
        "        near = lag(price) window(order by id)\n",
        'WITH "p0" AS (SELECT "c0" AS "f5", max("c4") OVER (PARTITION BY "c2" RANGE'
        ' BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) + 0e0 AS "f10",'
        ' lag("c4") OVER (ORDER BY "c0" ASC NULLS LAST) AS "f11"'
        f' FROM {PICKED} AS "r")'
        ' SELECT "f5" AS "id", "f10" AS "top", "f11" AS "near" FROM "p0" AS "r"',
    ),
    "union_distinct": (
        SET_OF_TWO.format("union distinct"),
        f'{ONCE} SELECT "e0" AS "id", "e1" + 0e0 AS "price" FROM "p0"'
        ' UNION DISTINCT SELECT "e0" AS "id", "e1" + 0e0 AS "price" FROM "p0"',
    ),
    "except_all": (
        SET_OF_TWO.format("except all"),
        f'{ONCE} SELECT "e0" AS "id", "e1" + 0e0 AS "price" FROM "p0"'
        ' EXCEPT ALL SELECT "e0" AS "id", "e1" + 0e0 AS "price" FROM "p0"',
    ),
    # Each of these rows is one row of the inputs and keeps its bits.
    "union_all": (
        SET_OF_TWO.format("union all"),
        f'{ONCE} SELECT "e0" AS "id", "e1" AS "price" FROM "p0"'
        ' UNION ALL SELECT "e0" AS "id", "e1" AS "price" FROM "p0"',
    ),
    "plain": (
        "table result:\n    from orders\n    select price\n",
        f'SELECT "c4" AS "price" FROM {PICKED}',
    ),
}


@pytest.mark.parametrize("case", PICKED_FORMS)
def test_a_float_that_stands_for_equal_rows_is_written_with_one_zero(
    tmp_path: Path, case: str
) -> None:
    body, sql = PICKED_FORMS[case]
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert (status, document["sql"]) == ("VERIFIED", sql)
    guards = [
        sql.encode()[r["start"] : r["end"]]
        for r in document["ranges"]
        if r["role"] == "guard"
    ]
    assert guards == [b" + 0e0"] * sql.count("0e0")


def test_order_keys_predicates_and_the_limit_count_toward_the_nodes(
    tmp_path: Path,
) -> None:
    """GROUPED's 25 nodes, then a key and its value per order key and the
    limit; PREDICATED's 6 for the statement and its columns and 27 for its
    predicate, one per logical operator, comparison, null test, read,
    literal and placeholder."""
    for body, nodes, expected in (
        (ORDERED, 34, "VERIFIED"),
        (ORDERED, 33, "BLOCKED"),
        (PREDICATED, 33, "VERIFIED"),
        (PREDICATED, 32, "BLOCKED"),
    ):
        limited = contract()
        limited["environment"].append(statement("resource_limits", {"nodes": nodes}))
        root = write(tmp_path / f"{len(body)}-{nodes}", body, limited)
        status, emitted = emit(root, body)
        assert status == expected
        if status == "BLOCKED":
            assert blockers(emitted) == [
                ("PIE-B1007", "generated_structure_limit_exceeded")
            ]


def test_joins_and_arithmetic_count_toward_the_nodes(tmp_path: Path) -> None:
    """Rule 16 counts per JOIN the JOIN, its relation and its `on` as a
    predicate, and each operand of arithmetic: JOINED's 27 nodes are 2 for
    the statement and its relation, 8 for its columns, 3 for its `where`, 9
    for its INNER JOIN's `and` of two equalities and 5 for its LEFT JOIN;
    SELF_JOINED's 19 are 2, 8, 5 for its JOIN and 4 for its operands; and a
    projection's 12 are 2, 6 for its columns and 4 for its operands."""
    arithmetic = _selected("t = amount + id\n        m = amount * id")
    for name, body, header, document, nodes in (
        ("joined", JOINED, JOINED_HEADER, joined_contract, 27),
        ("self", SELF_JOINED, JOINED_HEADER, lambda: narrowed(joined_contract()), 19),
        ("arithmetic", arithmetic, HEADER, _bounded, 12),
    ):
        for limit, expected in ((nodes, "VERIFIED"), (nodes - 1, "BLOCKED")):
            limited = document()
            limited["environment"].append(
                statement("resource_limits", {"nodes": limit})
            )
            root = write(tmp_path / f"{name}-{limit}", body, limited, header)
            status, emitted = emit(root, body)
            assert status == expected, (name, limit)
            if status == "BLOCKED":
                assert blockers(emitted) == [
                    ("PIE-B1007", "generated_structure_limit_exceeded")
                ]


# Arithmetic: id ranges over [-5, 5] and amount over [0, 1000], so
# their Int arithmetic is proved and written unchecked; a Float + or - fails
# where DuckDB gives an infinity, and a * also where two non-zero operands
# give 0.
OVERFLOW = "error('Pietto Float overflow: the result is outside binary64')"
UNDERFLOW = (
    "error('Pietto Float underflow: a product of two non-zero Float values"
    " rounded to 0; use Int or scale the values')"
)
ARITHMETIC = """query result(w: Float, k: Int):
    from orders
    where amount > k
    select:
        t = amount + id
        d = id - amount
        m = amount * id
        f = price * w
        s = price - -1.5
        g = -price
        h = +price
"""
_W = "CAST($1 AS DOUBLE)"
_S = "\"c4\" - CAST('-1.5' AS DOUBLE)"
ARITHMETIC_SQL = (
    'SELECT "c1" + "c0" AS "t", "c0" - "c1" AS "d", "c1" * "c0" AS "m",'
    f' CASE WHEN isinf("c4" * {_W}) THEN {OVERFLOW}'
    f' WHEN ("c4" * {_W}) = 0 AND "c4" <> 0 AND {_W} <> 0 THEN {UNDERFLOW}'
    f' ELSE ("c4" * {_W}) END AS "f",'
    f' CASE WHEN isinf({_S}) THEN {OVERFLOW} ELSE ({_S}) END AS "s",'
    ' -"c4" AS "g", "c4" AS "h"'
    ' FROM temp.main."pietto_arrow_0" WHERE "c1" > CAST($2 AS BIGINT)'
)


def _bounded() -> dict[str, Any]:
    document = contract()
    fields = document["sources"][0]["fields"]
    fields[0]["representation"]["domain"].update(min="-5", max="5")
    fields[1]["representation"]["domain"].update(min="0", max="1000")
    return document


def test_projection_arithmetic_is_proved_or_checked(tmp_path: Path) -> None:
    """Each Int result's exact range is its column's domain; the projection's
    placeholders come first in SQL order, one use per placeholder; a grouped
    query computes over its keys."""
    status, document = emit(write(tmp_path / "p", ARITHMETIC, _bounded()), ARITHMETIC)
    assert (status, document["sql"]) == ("VERIFIED", ARITHMETIC_SQL)
    finite = {"kind": "finite_float", "format": "binary64"}
    assert [
        (
            c["label"],
            c["logical_type"]["name"],
            c["nullable"],
            c["representation"]["domain"],
            c["correspondence"]["field"],
            c["correspondence"]["computed"]["kind"],
        )
        for c in document["columns"]
    ] == [
        (*column, None, "expression")
        for column in (
            ("t", "Int", False, {"kind": "int_range", "min": "-5", "max": "1005"}),
            ("d", "Int", False, {"kind": "int_range", "min": "-1005", "max": "5"}),
            ("m", "Int", False, {"kind": "int_range", "min": "-5000", "max": "5000"}),
            *((label, "Float", False, finite) for label in "fsgh"),
        )
    ]
    sql = document["sql"].encode()
    assert [
        (sql[u["range"]["start"] : u["range"]["end"]], u["server_index"])
        for u in document["parameter_uses"]
    ] == [(b"$1", 1)] * 4 + [(b"$2", 2)]
    grouped = (
        "table result:\n    from orders\n    group by amount\n    select:\n"
        "        amount\n        t = amount - 1\n        n = count()\n"
    )
    status, document = emit(write(tmp_path / "g", grouped, _bounded()), grouped)
    assert (status, document["sql"]) == (
        "VERIFIED",
        'SELECT "c1" AS "amount", "c1" - CAST(1 AS BIGINT) AS "t", count(*) AS "n"'
        ' FROM temp.main."pietto_arrow_0" GROUP BY "pietto_arrow_0"."c1"',
    )
    assert document["columns"][1]["representation"]["domain"] == {
        "kind": "int_range",
        "min": "-1",
        "max": "999",
    }


def _selected(value: str, parameters: str = "") -> str:
    head = f"query result({parameters}):" if parameters else "table result:"
    return f"{head}\n    from orders\n    select:\n        id\n        {value}\n"


def test_int_boundaries_and_zero_divisors(tmp_path: Path) -> None:
    """DuckDB's own `//` and `%` fail a zero divisor, so the range that a
    divisor's bounds give leaves zero out."""
    body = _selected("q = amount / 1\n        r = amount % -1\n        z = id / 0")
    status, doc = emit(write(tmp_path / "safe", body, contract()), body)
    assert status == "VERIFIED"
    assert '"c1" // CAST(1 AS BIGINT)' in doc["sql"]
    assert '"c0" // CAST(0 AS BIGINT)' in doc["sql"]
    assert doc["columns"][2]["representation"]["domain"] == {
        "kind": "int_range",
        "min": "0",
        "max": "0",
    }
    body = _selected("q = amount / id\n        r = amount % id")
    status, doc = emit(write(tmp_path / "fields", body, _bounded()), body)
    assert status == "VERIFIED"
    assert '"c1" // "c0" AS "q", "c1" % "c0" AS "r"' in doc["sql"]
    assert [c["representation"]["domain"] for c in doc["columns"][1:]] == [
        {"kind": "int_range", "min": "-1000", "max": "1000"},
        {"kind": "int_range", "min": "0", "max": "4"},
    ]


def test_aggregate_guards_repeat_the_argument_origin(tmp_path: Path) -> None:
    body = "table result:\n    from orders\n    select n = avg(id), f = sum(price), s = stddev(price)\n"
    status, doc = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED"
    assert doc["sql"].count("CASE WHEN NOT isfinite(") == 3
    for call in ('avg(CAST("c0" AS DOUBLE))', 'sum("c4")', 'stddev_samp("c4")'):
        assert doc["sql"].count(call) == 2
    assert all(
        c["representation"]["domain"] == {"kind": "finite_float", "format": "binary64"}
        for c in doc["columns"]
    )
    assert [c["nullable"] for c in doc["columns"]] == [True, False, True]
    refs = [r["subject"] for r in doc["ranges"] if r["role"] == "column"]
    assert refs[::2] == refs[1::2] and len(refs) == 6


@pytest.mark.parametrize("call", ("stddev", "variance", "pvariance", "pstdev"))
def test_integer_statistics_do_not_round_inputs_to_double(
    tmp_path: Path, call: str
) -> None:
    body = f"table result:\n    from orders\n    select t = {call}(amount)\n"
    status, doc = emit(write(tmp_path / "p", body, contract()), body)
    assert (status, blockers(doc)) == (
        "BLOCKED",
        [("PIE-B1003", "aggregate_not_admitted")],
    )


def test_abs_reuses_the_source_integer_range_proof(tmp_path: Path) -> None:
    body = _selected("v = abs(id)")
    status, doc = emit(write(tmp_path / "p", body, _bounded()), body)
    assert status == "VERIFIED"
    assert doc["columns"][1]["representation"]["domain"] == {
        "kind": "int_range",
        "min": "0",
        "max": "5",
    }
    status, doc = emit(write(tmp_path / "q", body, contract()), body)
    assert status == "VERIFIED"
    assert doc["columns"][1]["representation"]["domain"] == INT["domain"]


@pytest.mark.parametrize(
    "body",
    (
        _selected("t = amount * 10000000000000000"),
        _selected("t = amount + k", "k: Int"),
        _selected("t = -amount"),
        _selected("t = amount / -1"),
    ),
)
def test_unproved_integer_result_has_the_full_signed_domain(
    tmp_path: Path, body: str
) -> None:
    status, doc = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", doc
    assert doc["columns"][1]["representation"]["domain"] == INT["domain"]


def test_scalar_parameters_and_tokens_follow_sql_order(tmp_path: Path) -> None:
    body = (
        "query result(minimum: Int, fallback: Int):\n"
        "    from orders\n    where id >= minimum\n"
        "    select t = amount if ok else fallback, s = Text(amount), zero = nullif(amount, minimum)\n"
    )
    status, doc = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED"
    assert doc["sql"] == (
        'SELECT CASE WHEN "c3" THEN "c1" ELSE CAST($1 AS BIGINT) END AS "t", '
        'CAST("c1" AS VARCHAR) AS "s", nullif("c1", CAST($2 AS BIGINT)) AS "zero" '
        'FROM temp.main."pietto_arrow_0" WHERE "c0" >= CAST($2 AS BIGINT)'
    )
    assert [u["server_index"] for u in doc["parameter_uses"]] == [1, 2, 2]
    assert [u["owner"]["parameter"] for u in doc["parameter_uses"]] == [1, 0, 0]
    assert [c["nullable"] for c in doc["columns"]] == [False, False, True]
    assert all(c["correspondence"]["computed"] for c in doc["columns"])


def test_group_key_scalars_and_distinct_calls(tmp_path: Path) -> None:
    for i, selection in enumerate(
        (
            "group by note\n    select note, size = len(note), n=count()",
            "select distinct size = len(note)",
        )
    ):
        body = f"table result:\n    from orders\n    {selection}\n"
        status, doc = emit(write(tmp_path / str(i), body, contract()), body)
        assert status == "VERIFIED"
        assert 'length("c2") AS "size"' in doc["sql"]
        assert doc["sql"].startswith("SELECT DISTINCT ") == bool(i)


def test_parameter_projection_keeps_read_order_type_and_nullability(
    tmp_path: Path,
) -> None:
    body = """query result(n: Int | None, k: Decimal(38, 38) | None, fallback: Int):
    from orders
    where amount >= n
    select echo = k, given = n, other = fallback, eq = amount == n
"""
    status, doc = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", doc
    assert 'CAST($1 AS DECIMAL(38,38)) AS "echo"' in doc["sql"]
    assert [u["server_index"] for u in doc["parameter_uses"]] == [1, 2, 3, 2, 2]
    assert [u["owner"]["parameter"] for u in doc["parameter_uses"]] == [1, 0, 2, 0, 0]
    assert [c["nullable"] for c in doc["columns"]] == [True, True, False, True]
    assert doc["columns"][0]["representation"]["storage"] == dict(
        kind="arrow_decimal128", precision=38, scale=38
    )
    assert all(c["correspondence"]["computed"] for c in doc["columns"])


def test_scalar_projection_requires_direct_exact_inputs(tmp_path: Path) -> None:
    body = _selected('x = lpad(note, amount, "0")')
    status, doc = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "BLOCKED"
    assert blockers(doc) == [("PIE-B1003", "select_expression_not_admitted")]


# Each refused value is on line 14, after `id`, but the aggregate's on 13. A
# nested value is built in stages, which name the refused node itself.
ARITHMETIC_REFUSALS = {
    "remainder": _selected("t = price % 1.5"),
    "nested_remainder": _selected("t = price + price % 1.5"),
}


@pytest.mark.parametrize("case", ARITHMETIC_REFUSALS)
def test_unadmitted_arithmetic_is_blocked(tmp_path: Path, case: str) -> None:
    body = ARITHMETIC_REFUSALS[case]
    status, document = emit(write(tmp_path / "p", body, _bounded()), body)
    detail = "select_expression_not_admitted"
    assert (status, blockers(document)) == ("BLOCKED", [("PIE-B1003", detail)])
    (blocker,) = document["blockers"]
    assert blocker["suggestion"] == B2_SUGGESTIONS[detail]
    location = blocker["location"]
    column = 21 if case == "nested_remainder" else 9
    assert (location["line"], location["column"]) == (14, column)


def test_composed_integer_projection_keeps_every_intermediate_bound(
    tmp_path: Path,
) -> None:
    body = _selected("t = amount + id + 1")
    status, doc = emit(write(tmp_path / "bounded", body, _bounded()), body)
    assert status == "VERIFIED", doc
    assert doc["columns"][1]["representation"]["domain"] == {
        "kind": "int_range",
        "min": "-4",
        "max": "1006",
    }
    assert '(("c1" + "c0") + CAST(1 AS BIGINT))' in doc["sql"]


def test_quantiles_interpolate_between_the_values_around_the_position(
    tmp_path: Path,
) -> None:
    body = """table result:
    from orders
    select middle = median(amount), half = quantile(amount, 0.5)
"""
    status, doc = emit(write(tmp_path / "ok", body, contract()), body)
    assert status == "VERIFIED", doc
    assert "quantile_cont" not in doc["sql"]
    assert [c["correspondence"]["function"] for c in doc["columns"]] == [
        "median",
        "quantile",
    ]
    for column in doc["columns"]:
        assert column["nullable"] and column["logical_type"]["name"] == "Float"
        assert column["correspondence"]["field"] == 1
    for i, (expr, low) in enumerate(
        (
            ("median(price)", "quantile_disc("),
            ("quantile(price, 0.9)", "list_filter(list("),
            ("quantile(amount, 0.9)", "list_filter(list("),
        )
    ):
        body = f"table result:\n    from orders\n    select v = {expr}\n"
        status, doc = emit(write(tmp_path / f"q{i}", body, contract()), body)
        assert status == "VERIFIED", doc
        assert low in doc["sql"] and "quantile_cont" not in doc["sql"]
        # The difference of two Float values can be infinite: only an Int writes it.
        assert ("greatest(" in doc["sql"]) is ("price" in expr)
        [column] = doc["columns"]
        assert column["nullable"] and column["logical_type"]["name"] == "Float"


def test_the_quantiles_of_one_field_read_one_copy_of_its_values(tmp_path: Path) -> None:
    body = """table result:
    from orders
    select:
        a = median(cost)
        b = quantile(cost, 0.9)
        c = quantile(cost, 0.90)
        d = median(Float(cost))
"""
    fields = contract(source_entry(fields=TYPED_FIELDS))
    status, doc = emit(write(tmp_path / "p", body, fields, TYPED_HEADER), body)
    assert status == "VERIFIED", doc
    middle = "0.5, 0.5000000000000000001"
    assert set(re.findall(r"quantile_disc\(.*?\]", doc["sql"])) == {
        f'quantile_disc("c3", [{middle}, 0.9000000000000000001]',
        f'quantile_disc(CAST("c3" AS DOUBLE), [{middle}]',
    }


def test_the_sql_of_many_quantiles_grows_with_their_number(tmp_path: Path) -> None:
    """They take their values from one sorted list, whose text holds none of the fractions."""
    sizes = []
    for name, value in (("exact", "cost"), ("float", "Float(cost)")):
        for count in (12, 48, 96):
            items = "".join(
                f"        q{i} = quantile({value}, 0.{i + 1:02d})\n"
                for i in range(count)
            )
            body = f"table result:\n    from orders\n    select:\n{items}"
            fields = contract(source_entry(fields=TYPED_FIELDS))
            root = write(tmp_path / f"{name}{count}", body, fields, TYPED_HEADER)
            status, doc = emit(root, body)
            assert status == "VERIFIED", doc
            assert "quantile_disc" not in doc["sql"]
            sizes.append(len(doc["sql"]) / count)
        assert max(sizes) < 1.5 * min(sizes), sizes
        sizes.clear()


@pytest.mark.parametrize(
    ("call", "at", "limit", "ways"),
    [
        # No rounding leaves Decimal(38, 2) fewer than 37 digits.
        ("median(z)", "median", "at most 37 digits", ["float", "narrow"]),
        ("quantile(z, 0.9)", "0.9", "at most 37 digits", ["float", "narrow"]),
        (
            "quantile(long, 0.95)",
            "0.95",
            "at most 37 digits",
            ["fewer", "float", "narrow", "round"],
        ),
        ("median(deep)", "median", "at most 37 digits", ["float", "round"]),
        (
            f"quantile(cost, 0.{'1' * 20})",
            "0.1",
            "a q of at most 19 decimal places",
            ["fewer", "float"],
        ),
        (
            f"quantile(z, 0.{'1' * 20})",
            "0.1",
            "a q of at most 19 decimal places",
            ["float"],
        ),
    ],
)
def test_a_quantile_that_duckdb_does_not_compute_names_the_ways_that_help(
    tmp_path: Path, call: str, at: str, limit: str, ways: list[str]
) -> None:
    columns = {
        "z": "Decimal(38, 2)",
        "cost": "Decimal(12, 2)",
        "long": "Decimal(36, 4)",
        "deep": "Decimal(37, 36)",
    }
    fields = contract(
        source_entry(fields=tuple((name, kind, True) for name, kind in columns.items()))
    )
    header = "shape Order:\n"
    header += "".join(f"    {name}: {kind} | None\n" for name, kind in columns.items())
    header += 'source orders: Order = duckdb.arrow("orders")\n'

    def result(name: str, call: str, before: str = "") -> tuple[str, dict, str]:
        source = "earlier" if before else "orders"
        line = f"    select x = {call}"
        body = f"{before}table result:\n    from {source}\n{line}\n"
        status, doc = emit(write(tmp_path / name, body, fields, header), body)
        return status, doc, line

    status, doc, line = result("refused", call)
    assert (status, blockers(doc)) == (
        "BLOCKED",
        [("PIE-B1004", "decimal_digits_limit_exceeded")],
    )
    [blocker] = doc["blockers"]
    assert blocker["location"]["column"] == line.index(at) + 1
    texts = {
        "fewer": "fewer digits in q",
        "float": "onvert the argument with Float(...)",
        "narrow": "select Decimal(x, p, s) with a smaller p in an earlier query",
        "round": "select round(x, n) with fewer decimal places in an earlier query",
    }
    assert limit in blocker["suggestion"]
    assert [way for way in texts if texts[way] in blocker["suggestion"]] == ways
    column = call.partition("(")[2].partition(",")[0].rstrip(")")
    scale = {"z": 2, "cost": 2, "long": 4, "deep": 36}[column]
    for name, call, value in (
        ("float", call.replace(column, f"Float({column})"), ""),
        ("fewer", f"quantile({column}, 0.9)", ""),
        (
            "narrow",
            call.replace(column, "v"),
            f"Decimal({column}, {scale + 1}, {scale})",
        ),
        ("round", call.replace(column, "v"), f"round({column}, 0)"),
        ("ends", f"quantile({column}, 1.0)", ""),
    ):
        if name == "fewer" and at == "median":
            continue
        before = f"table earlier:\n    from orders\n    select v = {value}\n"
        status, doc, _ = result(name, call, before if value else "")
        assert (status == "VERIFIED") is (name in (*ways, "ends")), (name, doc)


@pytest.mark.parametrize(
    ("expr", "parameters", "precision", "scale", "text"),
    (
        ("cost + cost", "", 13, 2, '("c3" + "c3")'),
        # DuckDB multiplies two values of at most 18 digits in 64 bits, unless
        # one of them has a wider type.
        (
            "cost * cost",
            "",
            24,
            4,
            'CAST(CAST("c3" AS DECIMAL(19,2)) * "c3" AS DECIMAL(24,4))',
        ),
        # An Int literal has its written digits and any other Int 19.
        (
            "cost * 2",
            "",
            13,
            2,
            '("c3" * CAST(CAST(2 AS BIGINT) AS DECIMAL(1,0)))',
        ),
        (
            "cost + 1000",
            "",
            13,
            2,
            '("c3" + CAST(CAST(1000 AS BIGINT) AS DECIMAL(4,0)))',
        ),
        ("cost * 1.5", "", 14, 3, """("c3" * CAST('1.5' AS DECIMAL(2,1)))"""),
        ("+cost", "", 12, 2, '"c3"'),
        ("-cost", "", 12, 2, '-"c3"'),
        ("id * cost", "", 31, 2, '("c0" * "c3")'),
        ("cost - id", "", 22, 2, '("c3" - "c0")'),
        # At most 38 digits: a longer value fails the statement.
        ("big - big", "", 38, 10, '("c4" - "c4")'),
        ("cost * big", "", 38, 12, '("c3" * "c4")'),
        ("cost + p", "p: Decimal(12, 2)", 13, 2, '("c3" + CAST($1 AS DECIMAL(12,2)))'),
        (
            "cost * p",
            "p: Decimal(18, 5)",
            30,
            7,
            'CAST(CAST("c3" AS DECIMAL(19,2)) * CAST($1 AS DECIMAL(18,5))'
            " AS DECIMAL(30,7))",
        ),
        ("cost + p", "p: Decimal(8, 5)", 16, 5, '("c3" + CAST($1 AS DECIMAL(8,5)))'),
    ),
)
def test_decimal_arithmetic_proves_exact_arrow_shape(
    tmp_path: Path, expr: str, parameters: str, precision: int, scale: int, text: str
) -> None:
    """The operation has a cast only where DuckDB's own type of it is another."""
    body = _selected("t = " + expr, parameters)
    status, doc = emit(_typed(tmp_path / "p", body), body)
    assert status == "VERIFIED"
    column = doc["columns"][1]
    shape = dict(precision=precision, scale=scale)
    assert column["logical_type"]["parameters"] == shape
    assert column["representation"] == dict(
        storage=dict(kind="arrow_decimal128", **shape),
        domain=dict(kind="decimal", **shape),
        nullable="cost" in expr,
    )
    assert doc["sql"].startswith(f'SELECT "c0" AS "id", {text} AS "t" FROM '), doc


@pytest.mark.parametrize(
    ("digits", "first"),
    (
        (5, "CAST('12345' AS DECIMAL(5,0))"),
        (6, "CAST(CAST(12345 AS BIGINT) AS DECIMAL(6,0))"),
    ),
)
def test_a_nullif_of_a_number_has_the_type_of_its_result(
    tmp_path: Path, digits: int, first: str
) -> None:
    """DuckDB gives it the type of its first value, which one stage writes only in the literal's
    own digits."""
    own, scaled = "Decimal(12, 2)", f"Decimal({digits}, 0)"
    fields = tuple(
        (name, kind.replace(own, scaled), null) for name, kind, null in TYPED_FIELDS
    )
    document = contract(source_entry(fields=fields))
    body = _selected("t = nullif(12345, cost)")
    header = TYPED_HEADER.replace(own, scaled)
    status, doc = emit(write(tmp_path / "p", body, document, header), body)
    assert status == "VERIFIED"
    assert f"nullif({first}, " in doc["sql"], doc["sql"]


@pytest.mark.parametrize(
    ("value", "parameters"),
    (("big * big * big * big", ""), ("cost * p", "p: Decimal(38, 37)")),
)
def test_decimal_arithmetic_is_refused_at_the_result_field(
    tmp_path: Path, value: str, parameters: str
) -> None:
    """A result of more than 38 decimal places stays refused, by the one blocker of the
    product, also where a parameter is read by it alone."""
    body = _selected(f"t = {value}", parameters)
    status, document = emit(_typed(tmp_path / "p", body), body)
    assert (status, blockers(document)) == (
        "BLOCKED",
        [("PIE-B1002", "decimal_scale_limit_exceeded")],
    )
    assert "round" in document["blockers"][0]["suggestion"]
    location = document["blockers"][0]["location"]
    assert (location["line"], location["column"]) == (14, 13)


@pytest.mark.parametrize("group", (False, True))
@pytest.mark.parametrize(
    ("value", "ways"),
    (
        (
            "cost / (big * big)",
            ("cost / round(big * big, 4)", "round(cost / (big * big), 6)"),
        ),
        ("cost / nullif(big * big, 0)", ("cost / round(nullif(big * big, 0), 4)",)),
        ("1 + cost / (big * big)", ("round(1 + cost / (big * big), 6)",)),
        ("round(cost / big, 30)", ("round(cost / big, 29)",)),
        ('round(big, -29, "floor")', ('round(big, -28, "floor")',)),
    ),
)
def test_a_power_of_ten_past_the_128_bits_of_duckdb_is_refused(
    tmp_path: Path, value: str, ways: tuple[str, ...], group: bool
) -> None:
    """Every row but one of value 0 would fail: the power follows from the types alone. The
    ways that the suggestion names are emitted."""

    def body(value: str) -> str:
        if not group:
            return _selected("t = " + value)
        value = value.replace("cost", "sum(cost)").replace(
            "big * big", "sum(big * big)"
        )
        value = re.sub(r"\bbig\b(?! \*|\))", "max(big)", value)
        return f"table result:\n    from orders\n    group by id\n    select id, t = {value}\n"

    status, document = emit(_typed(tmp_path / "p", body(value)), body(value))
    assert (status, blockers(document)) == (
        "BLOCKED",
        [("PIE-B1004", "decimal_digits_limit_exceeded")],
    )
    suggestion = document["blockers"][0]["suggestion"]
    assert "a / round(b, 4)" in suggestion and "round(a / b, 6)" in suggestion
    for number, way in enumerate(ways):
        status, document = emit(_typed(tmp_path / str(number), body(way)), body(way))
        assert status == "VERIFIED", (way, document["blockers"])


@pytest.mark.parametrize("value", ("price / price", "2.0 / price"))
def test_a_float_quotient_that_is_the_only_field_is_admitted(
    tmp_path: Path, value: str
) -> None:
    body = f"table result:\n    from orders\n    select x = {value}\n"
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", document


@pytest.mark.parametrize(
    "domain",
    [
        {"kind": "int_range", "min": "0", "max": str(2**64)},
        {"kind": "finite_float", "format": "binary64"},
    ],
)
def test_arithmetic_over_a_field_of_another_domain_is_rule_28s(
    tmp_path: Path, domain: dict[str, str]
) -> None:
    """Rule 7c proves nothing from a domain that rule 28 refuses."""
    document = contract()
    document["sources"][0]["fields"][1]["representation"]["domain"] = domain
    body = _selected("t = amount + id")
    status, emitted = emit(write(tmp_path / "p", body, document), body)
    assert (status, blockers(emitted)) == (
        "BLOCKED",
        [("PIE-B1002", "contract_storage_mismatch")],
    )


@pytest.mark.parametrize(
    ("value", "placeholders"), [("f = price * w", 4), ("f = price + w", 2)]
)
def test_the_parameter_limit_counts_each_written_placeholder(
    tmp_path: Path, value: str, placeholders: int
) -> None:
    """Rule 15 counts the placeholders that the Float checks repeat, one
    entry of parameter_uses each."""
    body = _selected(value, "w: Float")
    for limit, status in ((placeholders, "VERIFIED"), (placeholders - 1, "BLOCKED")):
        document = _bounded()
        document["environment"].append(
            statement("resource_limits", {"parameters": limit})
        )
        found, emitted = emit(write(tmp_path / str(limit), body, document), body)
        assert found == status
        if status == "VERIFIED":
            assert len(emitted["parameter_uses"]) == placeholders
        else:
            assert blockers(emitted) == [
                ("PIE-B1007", "parameter_occurrence_limit_exceeded")
            ]


def test_a_parameter_read_in_arithmetic_and_where_is_one_placeholder(
    tmp_path: Path,
) -> None:
    """One Float parameter read by the checked product and by the where is
    $1 at each of its five placeholders."""
    body = (
        "query result(w: Float):\n    from orders\n    where price > w\n"
        "    select:\n        id\n        f = price * w\n"
    )
    status, document = emit(write(tmp_path / "p", body, _bounded()), body)
    assert status == "VERIFIED"
    sql = document["sql"].encode()
    assert [
        (sql[u["range"]["start"] : u["range"]["end"]], u["server_index"])
        for u in document["parameter_uses"]
    ] == [(b"$1", 1)] * 5


@pytest.mark.parametrize(
    ("header", "clauses", "counts"),
    (
        ("n: Int", "select id, part = substr(note, n, 1)", [0]),
        ("n: Int", "select id\n    order by substr(note, n, 1), id", [0]),
        ("n: Int", "let y = -id\n    select id, y, part = substr(note, n, 1)", [0]),
        ("n: Int", 'where substr(note, n, 1) == "a" and id > 5\n    select id', [0]),
        (
            "n: Int",
            'where lpad(note, n, "x") == "a" and 9 / id > 3\n    select id',
            [0],
        ),
        (
            "n: Int, m: Int",
            'where 9 / len(substr(note, n, 1)) > 3 and substr(note, m, 1) == "a"\n'
            "    select id",
            None,
        ),
        (
            "n: Int, m: Int",
            'let share = 9 / id\n    where share > 2 and substr(note, n, 1) == "a"'
            ' and substr(note, m, 1) == "b"\n    select id, share',
            None,
        ),
        (
            "n: Int, m: Int",
            'let share = 9 / id\n    select id, x = share if substr(note, m, 1) == "a" else 0'
            ', y = share if substr(note, n, 1) == "a" else 0',
            None,
        ),
        # Each edge of the frame is a count of its own.
        (
            "n: Int",
            "select id, total = avg(amount) window(order by id rows between"
            " n preceding and n following)\n    order by id",
            [0, 0],
        ),
    ),
)
def test_each_count_is_listed_once_in_the_order_of_the_sql(
    tmp_path: Path, header: str, clauses: str, counts: list[int] | None
) -> None:
    """Also where the SQL writes the call again, and whatever was written on the way to it."""
    body = f"query result({header}):\n    from orders\n    {clauses}\n"
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", document
    reads = [use["owner"]["parameter"] for use in document["parameter_uses"]]
    listed = document["binding_obligations"]
    assert {entry["kind"] for entry in listed} == {"structural_count_interval"}
    found = [entry["parameters"] for entry in listed]
    assert found == [[k] for k in (counts or dict.fromkeys(reads))]
    # In one SELECT a call of an output names the output.
    named = [{"kind": "export", "position": 1}] if clauses.count("\n") == 0 else []
    for entry in listed:
        (parameter,) = entry["parameters"]
        read = document["parameters"][parameter]["reads"]
        assert entry["subject"] in (named or read)


def test_the_limit_of_a_collected_list_is_listed_once(tmp_path: Path) -> None:
    """The list is also written on the way to it, to see whether it can fail."""
    body = (
        "query result(n: Int):\n    let own:\n        capture orders\n"
        "        from customers\n        where customers.id == orders.id\n"
        "        select id\n        order by id\n        limit n\n"
        "    from orders\n    select id, found = collect own\n"
    )
    status, document = _joined(tmp_path, body)
    assert status == "VERIFIED" and document["sql"].count("$1") == 1, document
    (entry,) = document["binding_obligations"]
    assert entry["subject"]["kind"] == "result_limit", entry


def test_arithmetic_needs_the_operator_environment(tmp_path: Path) -> None:
    document = _bounded()
    document["environment"] = [
        p for p in document["environment"] if p["key"] != "operator_environment"
    ]
    body = _selected("t = amount + id")
    status, emitted = emit(write(tmp_path / "p", body, document), body)
    assert blockers(emitted) == [("PIE-B1004", "operator_environment_premise_missing")]


def _change(document: dict[str, Any], path: str, value: object) -> dict[str, Any]:
    *parents, last = path.split("/")
    node: Any = document
    for part in parents:
        node = node[int(part) if part.isdigit() else part]
    key: Any = int(last) if last.isdigit() else last
    if value is _DROP:
        del node[key]
    elif type(node) is list and key == len(node):
        node.append(value)
    else:
        node[key] = value
    return document


_DROP = object()
FIELD0 = "sources/0/fields/0/representation"


def test_the_byte_limits_admit_exactly_their_bytes(tmp_path: Path) -> None:
    body = filtered(">=")

    def limited(key: str, value: int) -> tuple[str, bytes]:
        document = contract()
        document["environment"].append(statement("resource_limits", {key: value}))
        root = write(tmp_path / f"{key}-{value}", body, document)
        emission = compile_sql(
            root, **selected(body), dialect="duckdb", emission_contract="contract.json"
        )
        return emission.status, emission.document

    sql = emit(write(tmp_path / "p", body, contract()), body)[1]["sql"].encode()
    assert limited("sql_bytes", len(sql))[0] == "VERIFIED"
    status, emitted = limited("sql_bytes", len(sql) - 1)
    assert (status, blockers(json.loads(emitted))) == (
        "BLOCKED",
        [("PIE-B1007", "sql_byte_limit_exceeded")],
    )
    # The document holds the limit itself; a limit of as many digits keeps
    # its size.
    status, emitted = limited("artifact_bytes", 99999)
    size = len(emitted)
    assert status == "VERIFIED" and 10000 < size < 99999
    status, emitted = limited("artifact_bytes", size)
    assert (status, len(emitted)) == ("VERIFIED", size)
    status, emitted = limited("artifact_bytes", size - 1)
    assert (status, blockers(json.loads(emitted))) == (
        "BLOCKED",
        [("PIE-B1007", "artifact_byte_limit_exceeded")],
    )


JOIN = """table result:
    from orders
    inner join more on orders.id == more.id
    select:
        a = orders.id
"""


def test_a_later_sources_refusals_come_before_the_first_sources_rule_27(
    tmp_path: Path,
) -> None:
    """Rule 27 of the first source is found before rules 19 and 20 of the
    second, and listed after them, by rule order."""
    header = HEADER + 'source more: Order = postgres.table("more")\n'
    document = _change(contract(), "sources/0/fields/2/representation/nullable", False)
    status, emitted = emit(write(tmp_path / "postgres", JOIN, document, header), JOIN)
    assert (status, blockers(emitted)) == (
        "BLOCKED",
        [
            ("PIE-B1006", "requirement_conflict"),
            ("PIE-B1001", "source_family_mismatch"),
            ("PIE-B1001", "source_mapping_missing"),
            ("PIE-B1002", "contract_nullability_mismatch"),
        ],
    )
    assert [b["location"]["line"] for b in emitted["blockers"][1:]] == [9, 9, 4]


def _joined(tmp_path: Path, body: str) -> tuple[str, dict[str, Any]]:
    return emit(write(tmp_path / "p", body, joined_contract(), JOINED_HEADER), body)


SHAPE_REFUSED = ("PIE-B1003", "query_shape_not_admitted")


@pytest.mark.parametrize(
    ("test", "on"),
    (
        ("orders.amount < customers.id", '("l"."c1" < "r"."c5")'),
        ("orders.amount != customers.id", '("l"."c1" <> "r"."c5")'),
        ("orders.amount == orders.id", '("l"."c1" = "l"."c0")'),
        (
            "orders.amount == customers.id or orders.id == 1",
            '(("l"."c1" = "r"."c5") OR ("l"."c0" = CAST(1 AS BIGINT)))',
        ),
        (
            "orders.amount == customers.id and orders.ok",
            '(("l"."c1" = "r"."c5") AND "l"."c3")',
        ),
        (
            'len(orders.note) == customers.id and lower(orders.note) == "x"',
            """((length("l"."c2") = "r"."c5") AND (lower("l"."c2") = 'x'))""",
        ),
        (
            "any(b.id == orders.id and b.id == customers.id for b in buyers)",
            'EXISTS (SELECT 1 FROM temp.main."pietto_arrow_2" AS "u0" WHERE'
            ' (("u0"."c8" = "l"."c0") AND ("u0"."c8" = "r"."c5")))',
        ),
    ),
)
@pytest.mark.parametrize("kind", ("inner", "left", "right", "full"))
def test_a_join_takes_any_test_of_its_two_inputs(
    tmp_path: Path, kind: str, test: str, on: str
) -> None:
    body = (
        "table result:\n    from orders\n"
        f"    {kind} join customers on {test}\n"
        "    left join buyers on buyers.id == orders.id\n"
        "    select:\n        id = orders.id\n"
    )
    status, emitted = _joined(tmp_path, body)
    assert status == "VERIFIED", emitted
    assert (
        f'{kind.upper()} JOIN temp.main."pietto_arrow_1" AS "r" ON {on})'
        in emitted["sql"]
    )


@pytest.mark.parametrize("kind", ("inner", "full"))
@pytest.mark.parametrize("more", ("", " or orders.ok"))
def test_a_join_on_a_float_remainder_is_rule_5_at_the_join(
    tmp_path: Path, kind: str, more: str
) -> None:
    body = (
        "table result:\n    from orders\n"
        f"    {kind} join customers on orders.price % 2.0 == customers.rate{more}\n"
        "    left join buyers on buyers.id == orders.id\n"
        "    select:\n        id = orders.id\n"
    )
    status, emitted = _joined(tmp_path, body)
    assert (status, blockers(emitted)) == ("BLOCKED", [SHAPE_REFUSED]), emitted
    assert emitted["blockers"][0]["location"]["line"] == 21
    assert emitted["blockers"][0]["suggestion"] == B2_SUGGESTIONS[SHAPE_REFUSED[1]]


@pytest.mark.parametrize("kind", ("inner", "left"))
def test_a_let_read_inside_an_aggregate_argument_over_join_rows_has_its_stage(
    tmp_path: Path, kind: str
) -> None:
    body = (
        "query result:\n    from orders\n"
        f"    {kind} join customers on customers.id == orders.amount\n"
        "    let d = orders.amount\n    select:\n        n = count(d + 1)\n"
    )
    status, emitted = _joined(tmp_path, body)
    assert status == "VERIFIED", emitted
    argument = 'CAST(CAST("f16" AS HUGEINT) + CAST(1 AS BIGINT) AS BIGINT)'
    assert f'SELECT count({argument}) AS "f26" FROM "p0"' in emitted["sql"]


@pytest.mark.parametrize("kind", ("right", "inner"))
def test_a_join_test_takes_a_parameter_and_no_nul_text(
    tmp_path: Path, kind: str
) -> None:
    """A NUL `Text` literal in `on` is rule 8b at the literal alone: a stage writes the JOIN."""
    join = f"{kind} join customers on orders.amount == customers.id and"
    tail = "    select:\n        id = orders.id\n"
    body = (
        f"query result(least: Int):\n    from orders\n    {join} customers.id == least\n"
        + tail
    )
    status, emitted = _joined(tmp_path / "parameter", body)
    assert status == "VERIFIED", emitted
    on = '(("l"."c1" = "r"."c5") AND ("r"."c5" = CAST($1 AS BIGINT)))'
    assert (
        f' {kind.upper()} JOIN temp.main."pietto_arrow_1" AS "r" ON {on}'
        in (emitted["sql"])
    )
    assert len(emitted["parameter_uses"]) == 1
    body = (
        f'table result:\n    from orders\n    {join} customers.name == "a\x00b"\n'
        + tail
    )
    status, emitted = _joined(tmp_path / "nul-text", body)
    found = [
        (*blocker, (b["location"]["line"], b["location"]["column"]))
        for blocker, b in zip(blockers(emitted), emitted["blockers"])
    ]
    assert (status, found) == (
        "BLOCKED",
        [("PIE-B1003", "text_literal_nul_not_admitted", (21, 81))],
    )


_ANY = "any(c.id == orders.amount for c in customers)"
_INNER = "inner join buyers on buyers.id == orders.id"
_LEFT = "left join buyers on buyers.id == orders.id"


_CUSTOMER = 'temp.main."pietto_arrow_1"'
_EQUI = "inner join customers on customers.id == orders.amount"
_AFTER = f'EXISTS (SELECT 1 FROM {_CUSTOMER} AS "u0" WHERE ("u0"."c5" = "r"."j9"))'


@pytest.mark.parametrize(
    ("stages", "filters"),
    (
        # A `where` of any(...) before a JOIN or between JOINs filters the rows so far.
        (
            (f"where {_ANY}", _INNER),
            f'AS "l" WHERE EXISTS (SELECT 1 FROM {_CUSTOMER} AS "r" WHERE ("r"."c5" = "l"."c1")))',
        ),
        (
            (f"where not {_ANY}", "full join buyers on buyers.id == orders.id"),
            f'AS "l" WHERE NOT EXISTS (SELECT 1 FROM {_CUSTOMER} AS "r"'
            ' WHERE ("r"."c5" = "l"."c1")))',
        ),
        (
            (_EQUI, "where any(b.id == orders.amount for b in buyers)", _LEFT),
            'FROM "j0" AS "l" WHERE EXISTS (SELECT 1 FROM temp.main."pietto_arrow_2" AS "r"'
            ' WHERE ("r"."c8" = "l"."j9")))',
        ),
        # After the JOINs it is the `where`.
        ((_INNER, f"where {_ANY}"), _AFTER),
        ((_LEFT, f"where {_ANY}"), _AFTER),
        ((_INNER, f"where not {_ANY}"), f"(NOT {_AFTER})"),
        (("right join buyers on buyers.id < orders.id", f"where {_ANY}"), _AFTER),
        ((_EQUI, _LEFT, f"where {_ANY}"), _AFTER.replace('"j9"', '"j28"')),
    ),
)
def test_an_any_filter_stands_before_between_and_after_joins(
    tmp_path: Path, stages: tuple[str, ...], filters: str
) -> None:
    body = (
        "table result:\n    from orders\n"
        + "".join(f"    {stage}\n" for stage in stages)
        + "    select:\n        id = orders.id\n"
    )
    status, emitted = _joined(tmp_path, body)
    assert status == "VERIFIED", emitted
    assert filters in emitted["sql"]


def test_an_any_filter_on_a_float_remainder_is_rule_5_at_the_any(
    tmp_path: Path,
) -> None:
    body = (
        "table result:\n    from orders\n"
        "    where any(c.rate % 2.0 == orders.price for c in customers)\n"
        f"    {_LEFT}\n    select:\n        id = orders.id\n"
    )
    status, emitted = _joined(tmp_path, body)
    assert (status, blockers(emitted)) == ("BLOCKED", [SHAPE_REFUSED])
    location = emitted["blockers"][0]["location"]
    assert (location["line"], location["column"]) == (21, 11)


def test_arithmetic_over_left_join_rows_is_null_on_the_joined_side(
    tmp_path: Path,
) -> None:
    """Arithmetic reads JOIN rows as a projection does: its Int range is
    proved from each input's int_range, and a column whose operand lies on a
    LEFT JOIN's joined side is nullable, a declared non-null field too, while
    over an INNER JOIN it keeps its operands' declared nullability."""
    document = narrowed(joined_contract())
    body = (
        "table result:\n    from orders\n"
        "    left join customers on orders.amount == customers.id\n"
        "    select:\n        id = orders.id\n        s = orders.amount + customers.id\n"
        "        r = customers.rate * orders.price\n        d = orders.id - orders.amount\n"
    )
    status, emitted = emit(write(tmp_path / "p", body, document, JOINED_HEADER), body)
    assert status == "VERIFIED", emitted
    assert emitted["sql"].startswith(
        'SELECT "c0" AS "id", "c1" + "c5" AS "s", CASE WHEN isinf("c7" * "c4")'
    )
    assert [
        (c["label"], c["nullable"], c["representation"]["domain"].get("max"))
        for c in emitted["columns"]
    ] == [
        ("id", False, "1000"),
        ("s", True, "2000"),
        ("r", True, None),
        ("d", False, "2000"),
    ]
    # An INNER JOIN keeps its operands' declared nullability.
    inner = body.replace("left join", "inner join")
    status, emitted = emit(write(tmp_path / "i", inner, document, JOINED_HEADER), inner)
    assert status == "VERIFIED", emitted
    assert [
        (c["nullable"], c["representation"]["domain"].get("max"))
        for c in emitted["columns"][:2]
    ] == [(False, "1000"), (False, "2000")]
    # Over the default ranges of all signed 64 bits the product is not proved.
    wide = (
        "table result:\n    from orders\n"
        "    inner join customers on orders.amount == customers.id\n"
        "    select:\n        id = orders.id\n        p = orders.amount * customers.id\n"
    )
    status, emitted = _joined(tmp_path / "w", wide)
    assert status == "VERIFIED", emitted
    assert emitted["columns"][1]["representation"]["domain"] == INT["domain"]


CHAINED = """table result:
    from orders
    {0} join customers on customers.id == orders.amount
    {1} join buyers on buyers.id == orders.id
    select:
        id = orders.id
        c = customers.id + orders.id
        b = buyers.id + orders.id
"""


@pytest.mark.parametrize(
    ("first", "second"),
    (
        ("inner", "left"),
        ("left", "inner"),
        ("left", "right"),
        ("full", "left"),
        ("inner", "full"),
        ("right", "inner"),
    ),
)
def test_arithmetic_follows_outer_nulls_across_join_stages(
    tmp_path: Path, first: str, second: str
) -> None:
    """Extending a prefix makes all earlier reads nullable, including the first."""
    body = (
        CHAINED.format(first, second)
        + "        cid = customers.id\n        bid = buyers.id\n"
    )
    document = narrowed(joined_contract())
    status, emitted = emit(write(tmp_path / "p", body, document, JOINED_HEADER), body)
    assert status == "VERIFIED", emitted
    prefix = second in ("right", "full")
    orders = first in ("right", "full") or prefix
    customers = first in ("left", "full") or prefix
    buyers = second in ("left", "full")
    expected = {
        "id": orders,
        "c": orders or customers,
        "b": orders or buyers,
        "cid": customers,
        "bid": buyers,
    }
    assert [
        (c["label"], c["nullable"], c["representation"]["nullable"])
        for c in emitted["columns"]
    ] == [(name, flag, flag) for name, flag in expected.items()]
    assert emitted["sql"].endswith(
        f' {first.upper()} JOIN temp.main."pietto_arrow_1" ON "c5" = "c1"'
        f' {second.upper()} JOIN temp.main."pietto_arrow_2" ON "c8" = "c0"'
    )


def test_cross_join_has_no_on_or_predicate_subject(tmp_path: Path) -> None:
    body = """table result:
    from orders
    cross join customers
    select:
        id = orders.id
        cid = customers.id
"""
    status, emitted = _joined(tmp_path, body)
    assert status == "VERIFIED", emitted
    assert emitted["sql"] == (
        'SELECT "c0" AS "id", "c5" AS "cid" FROM temp.main."pietto_arrow_0"'
        ' CROSS JOIN temp.main."pietto_arrow_1"'
    )
    assert not any(c["nullable"] for c in emitted["columns"])


BY_ID = "buyers.id == orders.id"
MIXED = "(customers.rate > 1.0 or buyers.rate < 1.0)"


@pytest.mark.parametrize(
    ("kind", "on", "where", "plain", "other"),
    (
        ("inner", BY_ID, "", 1, 0),
        ("inner", f"{BY_ID} and buyers.rate > customers.rate", "", 1, 0),
        ("inner", f'{BY_ID} and (orders.ok or buyers.name == "a")', "", 1, 0),
        ("inner", f"{BY_ID} and {MIXED}", "", 0, 1),
        ("inner", BY_ID, f" and {MIXED}", 0, 1),
        ("inner", BY_ID, " and any(b.id == orders.id for b in buyers)", 1, 0),
        ("inner", BY_ID, " and any(b.rate == customers.rate for b in buyers)", 0, 1),
        ("left", f"{BY_ID} and buyers.rate > customers.rate", "", 1, 0),
        ("left", f"{BY_ID} and customers.rate > 1.0", "", 0, 1),
        # No test asks for the rows without a buyer.
        ("left", BY_ID, " and (buyers.rate > 1.0 or orders.ok)", 1, 0),
        # A later test that can fail stands in a CASE with those before it.
        ("inner", BY_ID, " and buyers.id * 2 > 0", 0, 2),
        ("inner", BY_ID, " and coalesce(customers.id, 0) * 2 == 0", 2, 0),
        ("inner", f"{BY_ID} and coalesce(customers.id, 0) * 2 == 0", "", 0, 1),
        ("inner", f"{BY_ID} and buyers.id * 2 > 0", "", 1, 0),
        ("left", f"{BY_ID} and buyers.id * 2 > 0", "", 1, 0),
        # Stages refuse so many tests, and one SELECT takes them.
        ("inner", BY_ID, f" and {MIXED}{' and orders.id > 1' * 70}", 1, 0),
        # DuckDB takes this for one equality, and finds the rows of the JOIN by it.
        (
            "inner",
            "buyers.rate == customers.rate or (buyers.rate is None and customers.rate is None)",
            "",
            2,
            1,
        ),
    ),
)
def test_a_test_for_none_has_another_form_only_where_duckdb_needs_it(
    tmp_path: Path, kind: str, on: str, where: str, plain: int, other: int
) -> None:
    """DuckDB 2.0.1 makes an anti JOIN of `IS NULL`. That is fast, and loses the fields of `MIXED`."""
    body = (
        "table result:\n    from orders\n"
        "    left join customers on customers.id == orders.amount\n"
        f"    {kind} join buyers on {on}\n    where customers.id is None{where}\n"
        "    select id = orders.id\n"
    )
    status, emitted = _joined(tmp_path, body)
    assert status == "VERIFIED", emitted
    forms = [emitted["sql"].count(form) for form in (" IS NULL", " IS NOT NULL))")]
    assert forms == [plain, other], emitted["sql"]


@pytest.mark.parametrize(("test", "apart"), (("orders.ok", 0), ("1 > 2", 1)))
def test_a_none_that_a_row_chooses_leaves_a_key_to_the_join(
    tmp_path: Path, test: str, apart: int
) -> None:
    """DuckDB finds no row by the other form of a `same_value`. It needs it for a None that it can know."""
    body = (
        "table result:\n    from orders\n"
        "    left join customers on customers.id == orders.amount\n"
        f"    inner join buyers on same_value(buyers.id, (None if {test} else orders.id))\n"
        f"    where customers.id is None and {MIXED}\n    select id = orders.id\n"
    )
    status, emitted = _joined(tmp_path, body)
    assert status == "VERIFIED", emitted
    assert emitted["sql"].count(" IS NOT NULL))") == 1, emitted["sql"]
    assert emitted["sql"].count("), NULL)") == apart, emitted["sql"]


@pytest.mark.parametrize(
    ("result", "stored"),
    (
        ("from alone\n    where id in few\n    select id", False),
        # A query that is read twice is stored itself.
        (
            "from alone\n    let same = alone\n    inner join same on same.id == alone.id\n"
            "    select same.id",
            False,
        ),
        (
            "from alone\n    where any(b.id == alone.id for b in buyers)\n    select id",
            True,
        ),
        (
            "from alone\n    select id, found = any(b.id == alone.id for b in buyers)",
            True,
        ),
        (
            "from alone\n    where not any(b.id == alone.id for b in buyers)\n"
            "    left join orders on orders.id == alone.id\n    select alone.id",
            True,
        ),
        (
            "let own:\n        capture alone\n        from buyers\n"
            "        where buyers.id == alone.id\n        select id\n        order by id\n"
            "    from alone\n    select id, own = collect own",
            True,
        ),
    ),
)
def test_a_test_for_none_below_an_any_or_a_list_has_a_stored_stage(
    tmp_path: Path, result: str, stored: bool
) -> None:
    """DuckDB 2.0.1 reads the rows around an `any(...)` or a list twice, back to the last JOIN or stored stage."""
    body = (
        "query few:\n    from buyers\n    select id\n\n"
        "table alone:\n    from orders\n"
        "    left join customers on customers.id == orders.amount\n"
        f"    inner join buyers on {BY_ID}\n"
        "    where buyers.rate < 1.0 and customers.id is None\n"
        f"    select id = orders.id\n\nquery result:\n    {result}\n"
    )
    status, emitted = _joined(tmp_path, body)
    assert status == "VERIFIED", emitted
    stage = (
        r'"n1" AS MATERIALIZED \(SELECT \* FROM "j1" AS "r" WHERE \("j\d+" IS NULL\)\)'
    )
    assert bool(re.search(stage, emitted["sql"])) is stored, emitted["sql"]
    assert emitted["sql"].count(" IS NULL") == 1, emitted["sql"]


ASOF_HEADER = (
    TYPED_HEADER.replace(
        "    big: Decimal(38, 10)",
        "    big: Decimal(38, 10)\n    key = unique(id, at)",
    )
    + 'source later: Event = duckdb.arrow("later")\n'
    + 'source other: Event = duckdb.arrow("other")\n'
)


def _asof(tmp_path: Path, body: str, limit: int | None = None) -> tuple[str, dict]:
    document = contract(
        *(
            source_entry(name, fields=TYPED_FIELDS)
            for name in ("orders", "later", "other")
        )
    )
    if limit is not None:
        document["environment"].append(statement("resource_limits", {"nodes": limit}))
    return emit(write(tmp_path / f"p{limit}", body, document, ASOF_HEADER), body)


def test_asof_is_duckdb_asof_over_the_latest_keys_and_times_then_a_join_back(
    tmp_path: Path,
) -> None:
    """DuckDB's ASOF picks the latest (keys, time) of "m", the distinct keys
    and times of the joined rows that an earlier row can choose ("lb": each
    key's latest earlier time), and a JOIN back reads every joined row of
    them; each test keeps its written order and sides."""
    body = """table result:
    from orders
    asof left join later on later.id == orders.id and later.at <= orders.at
    select id = orders.id, matched = later.id
"""
    for limit in (29, 28):
        # Rule 16 counts the plan's `on`, as before: two source/prelude nodes,
        # four output nodes, two JOIN nodes, seven ON nodes, AND NOT ANY and
        # its eleven-node predicate.
        status, emitted = _asof(tmp_path, body, limit)
        if limit == 28:
            assert status == "BLOCKED"
            assert blockers(emitted) == [
                ("PIE-B1007", "generated_structure_limit_exceeded")
            ]
            continue
        assert status == "VERIFIED", emitted
        sql = emitted["sql"]
        assert sql == (
            'SELECT "c0" AS "id", "c5" AS "matched" FROM temp.main."pietto_arrow_0"'
            ' ASOF LEFT JOIN (SELECT DISTINCT "c5" AS "k0", "c7" AS "t"'
            ' FROM temp.main."pietto_arrow_1" INNER JOIN (SELECT "c0" AS "k0",'
            ' max("c2") AS "hi" FROM temp.main."pietto_arrow_0"'
            ' WHERE "c0" IS NOT NULL AND "c2" IS NOT NULL GROUP BY "c0") AS "lb"'
            ' ON "c5" = "lb"."k0" AND "c7" <= "lb"."hi") AS "m"'
            ' ON "m"."k0" = "c0" AND "m"."t" <= "c2"'
            ' LEFT JOIN temp.main."pietto_arrow_1" ON "c5" = "m"."k0" AND "c7" = "m"."t"'
        )
        spans = emitted["ranges"]
        assert [(r["start"], r["end"]) for r in spans] == list(
            zip(
                [0] + [r["end"] for r in spans[:-1]],
                [r["start"] for r in spans[1:]] + [len(sql)],
            )
        )
        assert asof_joins(emitted) == 1
        # Each input is read twice, each time as itself.
        for name in ('"pietto_arrow_0"', '"pietto_arrow_1"'):
            reads = [r for r in spans if sql[r["start"] : r["end"]] == name]
            assert len(reads) == 2 and reads[0]["subject"] == reads[1]["subject"]
        assert [c["nullable"] for c in emitted["columns"]] == [False, True]


def test_an_asof_join_after_a_join_bounds_its_rows_by_that_join_again(
    tmp_path: Path,
) -> None:
    """The earlier rows of an asof JOIN after another JOIN are that JOIN's
    rows, so "lb" writes the FROM read and that JOIN again. A time test
    written from the earlier side keeps `>=`."""
    status, emitted = _asof(
        tmp_path,
        """table result:
    from orders
    inner join other on other.id == orders.id
    asof inner join later on later.id == other.id and orders.at >= later.at
    select id = orders.id, matched = later.id
""",
    )
    assert status == "VERIFIED", emitted
    assert emitted["sql"] == (
        'SELECT "c0" AS "id", "c10" AS "matched" FROM temp.main."pietto_arrow_0"'
        ' INNER JOIN temp.main."pietto_arrow_1" ON "c5" = "c0"'
        ' ASOF INNER JOIN (SELECT DISTINCT "c10" AS "k0", "c12" AS "t"'
        ' FROM temp.main."pietto_arrow_2" INNER JOIN (SELECT "c5" AS "k0",'
        ' max("c2") AS "hi" FROM temp.main."pietto_arrow_0"'
        ' INNER JOIN temp.main."pietto_arrow_1" ON "c5" = "c0"'
        ' WHERE "c5" IS NOT NULL AND "c2" IS NOT NULL GROUP BY "c5") AS "lb"'
        ' ON "c10" = "lb"."k0" AND "c12" <= "lb"."hi") AS "m"'
        ' ON "m"."k0" = "c5" AND "c2" >= "m"."t"'
        ' INNER JOIN temp.main."pietto_arrow_2" ON "c10" = "m"."k0" AND "m"."t" = "c12"'
    )


@pytest.mark.parametrize(
    ("where", "moved"),
    [
        ("orders.id > 3", True),
        ("orders.big in (1, 2) or orders.id == 4", True),
        ("later.big > 3", False),
        ("orders.id + 1 > 3", False),
    ],
)
def test_the_bound_of_an_asof_join_reads_only_the_rows_that_a_test_keeps(
    tmp_path: Path, where: str, moved: bool
) -> None:
    """DuckDB takes such a test to the earlier rows of the ASOF by itself, but not to "lb"."""
    body = f"""table result:
    from orders
    asof left join later on later.id == orders.id and later.at <= orders.at
    where {where}
    select id = orders.id, matched = later.big
"""
    status, emitted = _asof(tmp_path, body)
    assert status == "VERIFIED", emitted
    bound = emitted["sql"].partition('max("')[2].partition(' AS "lb"')[0]
    assert (" IS NOT NULL AND (" in bound) == moved
    assert " WHERE " in emitted["sql"].rpartition(" ON ")[2]


# An asof JOIN over a query: over a source no test of its rows is a stage.
_CHOSEN = """table chosen:
    from orders
    select id, at, big

table first:
    from chosen
    asof left join later on later.id == chosen.id and later.at <= chosen.at
"""


@pytest.mark.parametrize(
    ("between", "where", "moved"),
    [
        ("", "id == 3", True),
        # DuckDB would look for the rows of an `any` again after the JOIN.
        ("", "any(o.id == second.id for o in other)", False),
        ("", "id == 3 or any(o.id == second.id for o in other)", False),
        ("", "id == 3 and any(o.id == second.id for o in other)", True),
        ("", "matched == 3", False),
        ("", "10 / id == 3", False),
        ("    order by chosen.id\n    limit 9\n", "id == 3", False),
        # Most rows can pass these: a copy of them costs more than the JOIN over all.
        ("", "id > 3 and id != 7", False),
        ("", "id > 3 and id in (7, 9)", True),
        # DuckDB could run the quotient for a price that the test leaves out.
        ("", "id == 3 and 10 / matched > 3", False),
    ],
    ids=[
        "one",
        "any",
        "one or any",
        "one and any",
        "joined",
        "quotient",
        "limit",
        "most rows",
        "a range beside values",
        "beside a quotient",
    ],
)
def test_the_tests_of_a_later_query_are_a_stage_before_an_asof_join(
    tmp_path: Path, between: str, where: str, moved: bool
) -> None:
    """ "b<n>" holds the earlier rows that pass them, and both reads of the earlier rows take it."""
    body = f"""{_CHOSEN}    select id = chosen.id, matched = later.big
{between}
table second:
    from first
    select id, matched

table result:
    from second
    where {where}
    select id, matched
"""
    status, emitted = _asof(tmp_path, body)
    assert status == "VERIFIED", emitted
    assert ('"b0" AS MATERIALIZED (SELECT ' in emitted["sql"]) == moved
    assert emitted["sql"].count('FROM "b0" AS ') == 2 * moved
    assert emitted["sql"].count("EXISTS") == ("any" in where)


@pytest.mark.parametrize("chain", [False, True], ids=["one", "chain"])
def test_the_rows_of_a_source_before_an_asof_join_are_no_stage(
    tmp_path: Path, chain: bool
) -> None:
    """DuckDB reads them faster than a copy of them. The rows of an asof JOIN before another one are
    a stage with the test."""
    body = """table first:
    from orders
    asof left join later on later.id == orders.id and later.at <= orders.at
    select id = orders.id, at = orders.at, matched = later.big
"""
    if chain:
        body += """
table second:
    from first
    asof left join other on other.id == first.id and other.at <= first.at
    select id = first.id, matched = other.big
"""
    body += f"""
table result:
    from {"second" if chain else "first"}
    where id == 3
    select id, matched
"""
    status, emitted = _asof(tmp_path, body)
    assert status == "VERIFIED", emitted
    stages = re.findall(r'"b\d+" AS MATERIALIZED \(.*? WHERE ', emitted["sql"])
    assert len(stages) == chain, emitted["sql"]
    assert '"b0"' not in emitted["sql"]


@pytest.mark.parametrize(
    ("share", "moved"),
    [("id", True), ("id is not None", True), ("10 / id", False)],
)
def test_a_test_of_a_value_that_can_fail_is_no_stage_before_an_asof_join(
    tmp_path: Path, share: str, moved: bool
) -> None:
    value = "True" if "None" in share else "3"
    body = f"""table shares:
    from orders
    where any(o.id == orders.id for o in other)
    select id, at, share = {share}

table first:
    from shares
    asof left join later on later.id == shares.id and later.at <= shares.at
    select id = shares.id, share, matched = later.big

table result:
    from first
    where share == {value}
    select id, matched
"""
    status, emitted = _asof(tmp_path, body)
    assert status == "VERIFIED", emitted
    assert ('"b0" AS MATERIALIZED (' in emitted["sql"]) == moved


# The body of a query `parts` that the last one joins, what the query with the asof JOIN does and
# selects beside it, and whether the test `id == 3` of the last one is a stage before that JOIN.
_PARTS = "    from other\n    select id, part = id\n"
_STATEMENTS = {
    "nothing": (_PARTS, "", "chosen.big", True),
    "a let": (
        _PARTS,
        "    let share = 10 / chosen.id\n    where share > 2\n",
        "chosen.big",
        False,
    ),
    "a let of a let": (
        _PARTS,
        "    let share = 10 / chosen.id\n    let half = share\n    where half > 2\n",
        "chosen.big",
        False,
    ),
    "a let that no test reads": (
        _PARTS,
        "    let share = 10 / chosen.id\n",
        "share",
        True,
    ),
    "an any of a value": (
        _PARTS,
        "",
        "any(o.id == chosen.id and 10 / o.id > 2 for o in other)",
        False,
    ),
    "a value beside": (
        "    from other\n    select id, part = 10 / id\n",
        "",
        "chosen.big",
        False,
    ),
    "a let beside": (
        "    from other\n    let share = 10 / id\n    select id, part = share\n",
        "",
        "chosen.big",
        False,
    ),
    "a call beside": (
        "    from other\n    select id, part = coalesce(day, day)\n",
        "",
        "chosen.big",
        True,
    ),
    "a total beside": (
        "    from other\n    group by id\n    select id, part = sum(id)\n",
        "",
        "chosen.big",
        False,
    ),
    "a greatest value beside": (
        "    from other\n    group by id\n    select id, part = max(day)\n",
        "",
        "chosen.big",
        True,
    ),
    "a window beside": (
        "    from other\n    select id, part = sum(id) window(partition by day)\n",
        "",
        "chosen.big",
        False,
    ),
}


@pytest.mark.parametrize("case", _STATEMENTS)
def test_no_test_is_a_stage_where_the_statement_could_then_fail(
    tmp_path: Path, case: str
) -> None:
    """DuckDB no longer sees by `id == 3` which rows of `parts` the JOIN needs, and it runs the tests
    of a statement in an order of its own. The other targets have the same rule."""
    parts, own, value, moved = _STATEMENTS[case]
    body = f"""table parts:
{parts}
{_CHOSEN}{own}    select id = chosen.id, value = {value}, matched = later.big

table result:
    from first
    left join parts on parts.id == first.id
    where first.id == 3
    select id = first.id, first.value, parts.part
"""
    status, emitted = _asof(tmp_path, body)
    assert status == "VERIFIED", emitted
    assert (
        re.search(r'"b\d+" AS MATERIALIZED \(', emitted["sql"]) is not None
    ) == moved, emitted["sql"]


def test_a_test_of_a_key_that_can_fail_is_no_stage_before_an_asof_join(
    tmp_path: Path,
) -> None:
    """DuckDB takes a test of a group's key to the rows of the group, before the one of their id."""
    body = """table shares:
    from orders
    let share = 10 / id
    where id != 0
    group by id, at, share
    select id, at, share, n = count()

table first:
    from shares
    asof left join later on later.id == shares.id and later.at <= shares.at
    select id = shares.id, share, matched = later.big

table result:
    from first
    where id == 3 and share == 3
    select id, matched
"""
    status, emitted = _asof(tmp_path, body)
    assert status == "VERIFIED", emitted
    assert "AS MATERIALIZED (SELECT" in emitted["sql"]
    assert '"b0"' not in emitted["sql"]


def test_a_long_chain_of_joins_asks_once_what_can_fail(tmp_path: Path) -> None:
    """A test that can fail in the first query ends that question at once, so both take the time that
    the rest of the emission does. It was asked for each JOIN, over all queries below."""

    def seconds(first: str) -> float:
        body, below = "", "orders"
        for n in range(80):
            test = first if n == 0 else f"{below}.id != {n}"
            body += (
                f"table q{n}:\n    from {below}\n    left join other on other.id == {below}.id\n"
                f"    where {test} and {below}.id > 1 and {below}.id in (2, 3)\n"
                f"    select id = {below}.id, at = {below}.at\n\n"
            )
            below = f"q{n}"
        body += f"table result:\n    from {below}\n    select id, at\n"
        start = time.process_time()
        status, emitted = _asof(tmp_path / first[0], body)
        assert status == "VERIFIED", emitted
        return time.process_time() - start

    can_fail = seconds("10 / orders.id > 1")
    assert seconds("orders.id != 4") < 3 * can_fail


@pytest.mark.parametrize("later", [False, True], ids=["one stage", "stages"])
def test_a_statement_past_a_limit_has_each_test_once(
    tmp_path: Path, later: bool
) -> None:
    """The tests that stand there again take the document past its limit, and those of the query do
    not."""
    ids = ", ".join(str(10_000_000 + n) for n in range(12_000 if later else 8_000))
    if later:
        body = f"{_CHOSEN}    select id = chosen.id, matched = later.big\n\ntable result:\n    from first\n"
        body += f"    where id in ({ids})\n    select id, matched\n"
    else:
        body = f"""table result:
    from orders
    asof left join later on later.id == orders.id and later.at <= orders.at
    where orders.id in ({ids})
    select id = orders.id, matched = later.big
"""
    status, emitted = _asof(tmp_path, body)
    assert status == "VERIFIED", emitted
    assert emitted["sql"].count("10000007") == 1


@pytest.mark.parametrize("earlier", [True, False])
def test_a_test_before_an_asof_join_stays_above_the_number_of_a_row(
    tmp_path: Path, earlier: bool
) -> None:
    """DuckDB keeps the first row of each key with an aggregate, but computes the whole window
    where it takes another test down beside the one of the number."""
    rows, join = (
        ("one", "")
        if earlier
        else ("every", "    inner join one on one.id == every.id\n")
    )
    body = f"""table one:
    from orders
    select id, at, big
    qualify row_number() window(partition by id order by at, big) == 1

table every:
    from orders
    select id, at, big

table result:
    from {rows}
{join}    asof left join later on later.id == {rows}.id and later.at <= {rows}.at
    where {rows}.id == 3
    select id = {rows}.id, matched = later.big
"""
    status, emitted = _asof(tmp_path, body)
    assert status == "VERIFIED", emitted
    stage = re.search(r'"b\d+" AS MATERIALIZED \(.*?\)\), ', emitted["sql"])
    assert stage, emitted["sql"]
    fenced = re.search(
        r' FROM \(SELECT \* FROM "\w+" OFFSET 0\) AS "r" WHERE \(', stage[0]
    )
    assert bool(fenced) == earlier, emitted["sql"]


def test_an_on_has_the_tests_that_each_branch_of_its_or_holds(tmp_path: Path) -> None:
    """DuckDB finds rows by a test inside an `or` in a WHERE, but not in an ON."""
    shared = "customers.id == orders.id and orders.amount == 2"
    body = """table result:
    from orders
    {join} join customers on {on}
    select id = orders.id, other = customers.id
"""
    # The last one is beside a test that can fail, which DuckDB could then run for other rows.
    ends = {"inner": "", "left": "", "right": " and orders.id + 1 > 2"}
    for join, end in ends.items():
        on = f"(({shared} and customers.id > 1) or (orders.ok and {shared})){end}"
        status, emitted = _joined(tmp_path / join, body.format(join=join, on=on))
        assert status == "VERIFIED", emitted
        on = emitted["sql"].partition(" ON ")[2]
        first = re.match(
            r'\("r"\."c\d+" = "l"\."c0"\) AND \("l"\."c\d+" = CAST\(2 AS BIGINT\)\) AND \(\(',
            on,
        )
        assert bool(first) == (not end), on


def test_a_staged_asof_join_reads_its_earlier_stage_twice(tmp_path: Path) -> None:
    """In stages the asof JOIN writes the same form over "l" and "r", reading
    them again as "e" and "x": its earlier stage is read twice, so it and the
    JOIN stage are fenced (R8.2, R8.3), and the first stage, read once, is
    not."""
    status, emitted = _asof(
        tmp_path,
        """table first:
    from orders
    where orders.id > 0
    select id, at

table result:
    from first
    asof left join later on later.id == first.id and later.at <= first.at
    select id = first.id, matched = later.big
""",
    )
    assert status == "VERIFIED", emitted
    assert emitted["sql"] == (
        'WITH "p0" AS (SELECT "c0" AS "f5", "c2" AS "f7" FROM temp.main."pietto_arrow_0"'
        ' AS "r" WHERE ("c0" > CAST(0 AS BIGINT))), "p1" AS MATERIALIZED (SELECT "f5"'
        ' AS "e0", "f7" AS "e1" FROM "p0" AS "r"), "j0" AS MATERIALIZED (SELECT'
        ' "l"."e0" AS "j7", "r"."c9" AS "j13" FROM "p1" AS "l" ASOF LEFT JOIN'
        ' (SELECT DISTINCT "x"."c5" AS "k0", "x"."c7" AS "t" FROM'
        ' temp.main."pietto_arrow_1" AS "x" INNER JOIN (SELECT "e"."e0" AS "k0",'
        ' max("e"."e1") AS "hi" FROM "p1" AS "e" WHERE "e"."e0" IS NOT NULL AND'
        ' "e"."e1" IS NOT NULL GROUP BY "e"."e0") AS "lb" ON "x"."c5" = "lb"."k0"'
        ' AND "x"."c7" <= "lb"."hi") AS "m" ON "m"."k0" = "l"."e0" AND "m"."t" <='
        ' "l"."e1" LEFT JOIN temp.main."pietto_arrow_1" AS "r" ON "r"."c5" ='
        ' "m"."k0" AND "r"."c7" = "m"."t") SELECT "j7" AS "id", "j13" AS "matched"'
        ' FROM "j0" AS "r"'
    )
    assert fenced_ctes(emitted) == {'"p0"': False, '"p1"': True, '"j0"': True}
    assert [c["nullable"] for c in emitted["columns"]] == [False, True]


def test_a_deep_total_above_an_asof_join_reads_a_stored_stage(tmp_path: Path) -> None:
    """The GROUP BY of the asof JOIN is no aggregate of the statement."""
    later = (
        "    asof left join later on later.id == orders.id and later.at <= orders.at\n"
    )
    body = _clamped(5, "", _TOTAL).replace(
        "    select id, amount\n",
        f"{later}    select id = orders.id, amount = later.id\n",
        1,
    )
    status, emitted = _asof(tmp_path, body)
    assert status == "VERIFIED", emitted
    assert sum(fenced_ctes(emitted).values()) == 1, emitted["sql"]


def test_each_asof_key_has_its_own_column_in_one_stage_and_in_stages(
    tmp_path: Path,
) -> None:
    """With two keys, "m" and "lb" give each key a column of its own, "k<i>"
    in written order: "lb" groups by both earlier keys, each joined key is
    bounded by its own, and the ASOF and the JOIN back test each key against
    its own column of "m", each test in its written order and sides."""
    on = "later.id == {e}.id and {e}.big == later.big and later.at <= {e}.at"
    first = "table first:\n    from orders\n    where orders.id > 0\n    select id, big, at\n\n"
    for e, sql in (
        (
            "orders",
            'SELECT "c0" AS "id", "c5" AS "matched" FROM temp.main."pietto_arrow_0"'
            ' ASOF LEFT JOIN (SELECT DISTINCT "c5" AS "k0", "c9" AS "k1", "c7" AS "t"'
            ' FROM temp.main."pietto_arrow_1" INNER JOIN (SELECT "c0" AS "k0",'
            ' "c4" AS "k1", max("c2") AS "hi" FROM temp.main."pietto_arrow_0"'
            ' WHERE "c0" IS NOT NULL AND "c4" IS NOT NULL AND "c2" IS NOT NULL'
            ' GROUP BY "c0", "c4") AS "lb" ON "c5" = "lb"."k0" AND "c9" = "lb"."k1"'
            ' AND "c7" <= "lb"."hi") AS "m" ON "m"."k0" = "c0" AND "c4" = "m"."k1"'
            ' AND "m"."t" <= "c2" LEFT JOIN temp.main."pietto_arrow_1"'
            ' ON "c5" = "m"."k0" AND "m"."k1" = "c9" AND "c7" = "m"."t"',
        ),
        (
            "first",
            'WITH "p0" AS (SELECT "c0" AS "f5", "c2" AS "f7", "c4" AS "f9"'
            ' FROM temp.main."pietto_arrow_0" AS "r" WHERE ("c0" > CAST(0 AS BIGINT))),'
            ' "p1" AS MATERIALIZED (SELECT "f5" AS "e0", "f9" AS "e1", "f7" AS "e2"'
            ' FROM "p0" AS "r"), "j0" AS MATERIALIZED (SELECT "l"."e0" AS "j8",'
            ' "r"."c5" AS "j11" FROM "p1" AS "l" ASOF LEFT JOIN (SELECT DISTINCT'
            ' "x"."c5" AS "k0", "x"."c9" AS "k1", "x"."c7" AS "t"'
            ' FROM temp.main."pietto_arrow_1" AS "x" INNER JOIN (SELECT'
            ' "e"."e0" AS "k0", "e"."e1" AS "k1", max("e"."e2") AS "hi"'
            ' FROM "p1" AS "e" WHERE "e"."e0" IS NOT NULL AND "e"."e1" IS NOT NULL'
            ' AND "e"."e2" IS NOT NULL GROUP BY "e"."e0", "e"."e1") AS "lb"'
            ' ON "x"."c5" = "lb"."k0" AND "x"."c9" = "lb"."k1"'
            ' AND "x"."c7" <= "lb"."hi") AS "m" ON "m"."k0" = "l"."e0"'
            ' AND "l"."e1" = "m"."k1" AND "m"."t" <= "l"."e2"'
            ' LEFT JOIN temp.main."pietto_arrow_1" AS "r" ON "r"."c5" = "m"."k0"'
            ' AND "m"."k1" = "r"."c9" AND "r"."c7" = "m"."t")'
            ' SELECT "j8" AS "id", "j11" AS "matched" FROM "j0" AS "r"',
        ),
    ):
        body = (first if e == "first" else "") + (
            f"table result:\n    from {e}\n"
            f"    asof left join later on {on.format(e=e)}\n"
            f"    select id = {e}.id, matched = later.id\n"
        )
        status, emitted = _asof(tmp_path / e, body)
        assert status == "VERIFIED", (e, emitted)
        assert emitted["sql"] == sql, e
        assert asof_joins(emitted) == 1


def test_asof_keys_of_two_decimal_scales_are_refused_in_one_stage_and_in_stages(
    tmp_path: Path,
) -> None:
    """As for any JOIN, asof keys agree on Decimal precision and scale: a
    `Decimal(12, 2)` key beside a `Decimal(38, 10)` one is rule 5 at the JOIN,
    in one stage and in stages."""
    header = ASOF_HEADER.replace("key = unique(id, at)", "key = unique(big, at)")
    asof = "    asof left join later on later.big == {e}.cost and later.at <= {e}.at\n"
    for name, body in (
        ("one", "table result:\n    from orders\n" + asof.format(e="orders")),
        (
            "staged",
            "table first:\n    from orders\n    where orders.id > 0\n"
            "    select id, cost, at\n\ntable result:\n    from first\n"
            + asof.format(e="first"),
        ),
    ):
        body += "    select id = later.id\n"
        document = contract(
            *(
                source_entry(n, fields=TYPED_FIELDS)
                for n in ("orders", "later", "other")
            )
        )
        status, emitted = emit(write(tmp_path / name, body, document, header), body)
        assert status == "BLOCKED", (name, emitted)
        assert blockers(emitted) == [SHAPE_REFUSED], name
        (blocker,) = emitted["blockers"]
        line = header.count("\n") + body.count("\n", 0, body.index("asof")) + 2
        assert blocker["location"]["line"] == line, name


@pytest.mark.parametrize("key", ("day", "at", "cost", "big"))
def test_matching_date_timestamp_and_decimal_keys_join(
    tmp_path: Path, key: str
) -> None:
    """Same-type keys use an ordinary equality, without an implicit cast."""
    header = TYPED_HEADER + 'source later: Event = duckdb.arrow("later")\n'
    document = contract(
        source_entry(fields=TYPED_FIELDS), source_entry("later", TYPED_FIELDS)
    )
    body = (
        "table result:\n    from orders\n"
        f"    inner join later on orders.{key} == later.{key}\n"
        "    select:\n        id = orders.id\n        other = later.id\n"
    )
    status, emitted = emit(write(tmp_path / "p", body, document, header), body)
    assert (status, emitted["sql"]) == (
        "VERIFIED",
        'SELECT "c0" AS "id", "c5" AS "other" FROM temp.main."pietto_arrow_0"'
        ' INNER JOIN temp.main."pietto_arrow_1"'
        f' ON "c{TYPED_KEYS[key]}" = "c{TYPED_KEYS[key] + 5}"',
    )


TYPED_KEYS = {name: k for k, (name, _kind, _nullable) in enumerate(TYPED_FIELDS)}


@pytest.mark.parametrize(
    "kind",
    (
        "Decimal(12, 2)",
        "Decimal(13, 2)",
        "Decimal(12, 3)",
        "Int",
        "Decimal(38, 38)",
        "Float",
    ),
)
def test_decimal_join_keys_compare_exactly(tmp_path: Path, kind: str) -> None:
    header = (
        TYPED_HEADER + f"type Cost = {kind}\nshape Other:\n    value: Cost\n"
        'source later: Other = duckdb.arrow("later")\n'
    )
    document = contract(
        source_entry(fields=TYPED_FIELDS),
        source_entry("later", (("value", kind, False),)),
    )
    body = (
        "table result:\n    from orders\n"
        "    left join later on orders.cost == later.value\n"
        "    select:\n        id = orders.id\n"
    )
    status, emitted = emit(write(tmp_path / "p", body, document, header), body)
    if kind == "Float":
        assert status == "VERIFIED"
        assert ' ON (CAST("l"."c3" AS DOUBLE) = "r"."c5")' in emitted["sql"]
        return
    if kind != "Decimal(38, 38)":
        # DuckDB compares both keys in one type that holds each value; a type
        # alias and different nullability leave the equality intact.
        assert status == "VERIFIED" and emitted["sql"].endswith(' ON "c3" = "c5"')
        return
    # No type holds 10 digits before the point and 38 after it: a pair for each value.
    assert status == "VERIFIED", emitted["blockers"]
    on = emitted["sql"].partition(" ON ")[2]
    assert on.count(" THEN row(CAST(trunc(") == 2


@pytest.mark.parametrize("logical", ("UUID", "Decimal", "Decimal(39, 2)"))
def test_a_field_of_another_type_is_refused_at_the_field(
    tmp_path: Path, logical: str
) -> None:
    """The field is refused although the statement does not read it."""
    header = HEADER.replace(
        "    price: Float\n", f"    price: Float\n    day: {logical}\n"
    )
    document = contract(source_entry(fields=FIELDS + (("day", "Int", False),)))
    status, emitted = emit(
        write(tmp_path / "p", PROJECTION, document, header), PROJECTION
    )
    expected = [("PIE-B1002", "contract_storage_mismatch")]
    if logical != "UUID":
        expected.insert(0, ("PIE-B1003", "field_type_not_admitted"))
    assert (status, blockers(emitted)) == ("BLOCKED", expected)
    assert [b["location"]["line"] for b in emitted["blockers"]] == [7] * len(expected)


@pytest.mark.parametrize(
    "changes,expected",
    (
        # Fields 0 and 2 break rule 27; the first in shape order is the site.
        (
            {"0/nullable": True, "2/nullable": False},
            [("PIE-B1002", "contract_nullability_mismatch", 2)],
        ),
        # Rule 28 at field 0 is found before rule 27 at field 1, and listed
        # after it.
        (
            {"0/storage/kind": "arrow_string", "1/nullable": True},
            [
                ("PIE-B1002", "contract_nullability_mismatch", 3),
                ("PIE-B1002", "contract_storage_mismatch", 2),
            ],
        ),
    ),
)
def test_field_rules_report_their_first_field_in_rule_order(
    tmp_path: Path, changes: dict[str, object], expected: list[tuple[str, str, int]]
) -> None:
    document = contract()
    for path, value in changes.items():
        field, _, rest = path.partition("/")
        _change(document, f"sources/0/fields/{field}/representation/{rest}", value)
    status, emitted = emit(write(tmp_path / "p", PROJECTION, document), PROJECTION)
    assert status == "BLOCKED"
    assert [
        (b["code"], b["subject"]["detail"], b["location"]["line"])
        for b in emitted["blockers"]
    ] == expected


B2_SUGGESTIONS = {
    "query_shape_not_admitted": (
        "DuckDB emission admits duckdb.arrow source reads joined by cross joins or"
        " by inner, left, right or full joins with any where test in on, such as inner join"
        " customers on orders.customer_id == customers.id, then where, group"
        " by, having, select, order by and limit;"
        " asof joins take a backward time test and optional equality keys,"
        " of matching Decimal precision and scale."
        " Write a read of a relation let that takes fields of the outer row as any(...),"
        " and try simple projections in each block of a window, set operation or derived relation"
    ),
    "source_count_not_admitted": (
        "read one or more duckdb.arrow sources; the DuckDB route runs one query"
        " over the Arrow tables passed to execute()"
    ),
    "source_identifier_unrepresentable": (
        'use the relation namespace "arrow"; the DuckDB route reads registered'
        " Arrow tables"
    ),
    "select_expression_not_admitted": (
        "select source fields directly, or group by keys and aggregates of"
        " fields, such as select: customer, total = sum(amount), or add,"
        " subtract or multiply Int and Float values, one at least a"
        " field or key, such as net = price - discount; for a scalar projection use a"
        " supported call such as year(day) or len(note); write a value that is no column, literal"
        " or arithmetic between an exact number and a Float as two comparisons, such as"
        " low <= abs(n) and abs(n) <= rate"
    ),
    "aggregate_not_admitted": (
        "use count(), count(field), count_distinct of fields, sum or avg of an Int, Float,"
        " Decimal or Duration field, Float variance, pvariance, stddev or pstdev, or min or max"
        " of an Int, Float, Decimal, Date, Timestamp, Instant or Duration field."
        " For conditional totals use sum(o.amount for o in group if o.paid)."
        " For ordered values use first, last or string_agg with order by"
    ),
    "group_key_not_admitted": (
        "group by source fields, such as group by customer; to group by a computed"
        " value, name it with let or select it in an earlier query and group by that"
        " name; DuckDB project SQL groups by no Bytes or Json value"
    ),
    "filter_predicate_not_admitted": (
        "compare fields or selected outputs with literals or query parameters of"
        " the same type, or numbers of any two types, and join the tests with and, or"
        " and not, such as where amount >= min_amount and note is not None; write an Int"
        " between an Int and a Float as two comparisons"
    ),
    "order_key_not_admitted": (
        "order by a source field, a SELECT output or an expression that select admits;"
        " DuckDB project SQL orders by no Bytes or Json value"
    ),
    "text_literal_nul_not_admitted": (
        "remove NUL from the Text literal; DuckDB emission writes no NUL into SQL text"
    ),
    "parameter_not_admitted": (
        "declare Int, Text, Bool, Float, Date, Timestamp, UUID or Decimal(p, s)"
        " parameters, p at most 38, and read each one where this target takes a"
        " literal of its type"
    ),
    "field_type_not_admitted": (
        "DuckDB emission reads Int, Text, Bool, Float, Date, Timestamp, Instant, UUID, Bytes and Json fields"
        " and Decimal(p, s) fields with p at most 38"
    ),
}


def test_a_field_out_of_shape_order_names_the_misplaced_fields(tmp_path: Path) -> None:
    document = contract()
    fields = document["sources"][0]["fields"]
    fields[0], fields[1] = fields[1], fields[0]
    status, emitted = emit(write(tmp_path / "p", PROJECTION, document), PROJECTION)
    assert blockers(emitted) == [("PIE-B1001", "contract_fields_mismatch")]
    related = emitted["blockers"][0]["related"]
    assert [r["line"] for r in related] == [2, 3]  # id and amount


def test_an_expression_scoped_field_premise_must_agree(tmp_path: Path) -> None:
    scope = {
        "kind": "expression",
        "source": {"module": "main.pietto", "kind": "source", "name": "orders"},
        "site": {"kind": "expression_site", "position": 0},
        "context": {"kind": "select_block", "position": 0},
    }
    for value, expected in ((INT["domain"], []), ({"kind": "bool01"}, ["mismatch"])):
        document = contract()
        document["environment"].append(
            {"key": "value_domain", "scope": scope, "value": value}
        )
        root = write(tmp_path / str(len(expected)), PROJECTION, document)
        status, emitted = emit(root, PROJECTION)
        assert status == ("BLOCKED" if expected else "VERIFIED")
        if expected:
            assert blockers(emitted) == [("PIE-B1005", "field_domain_premise_mismatch")]


def test_bind_safe_and_other_families_are_blocked(tmp_path: Path) -> None:
    root = write(tmp_path / "p", PROJECTION, contract())
    status, document = emit(root, PROJECTION, policy="bind-safe")
    assert blockers(document) == [("PIE-B1003", "literal_policy_not_admitted")]
    header = HEADER + 'source rows: Order = postgres.table("orders")\n'
    body = PROJECTION.replace("from orders", "from rows")
    root = write(tmp_path / "rows", body, contract(), header)
    assert blockers(emit(root, body)[1]) == [
        ("PIE-B1006", "requirement_conflict"),
        ("PIE-B1001", "source_family_mismatch"),
        ("PIE-B1001", "source_mapping_missing"),
    ]


@pytest.mark.parametrize(
    "path,value,error",
    (
        (
            "target/family",
            "postgres",
            "Emission contract contract.json is for postgres, not for duckdb: `pietto"
            " emit-sql --dialect postgres` takes it. For duckdb, `pietto contract draft"
            " --project ROOT --dialect duckdb --from catalog.json --emission-contract"
            " FILE --write` writes one from catalog.json, the result of the query that"
            " `pietto contract snapshot-query --dialect duckdb` prints.",
        ),
        ("sources/0/scan", "relation_rows", "Invalid emission contract structure."),
        (
            FIELD0 + "/storage",
            {"kind": "pg_int8"},
            "Storage kind must be one of: arrow_int64, arrow_bool, arrow_string,"
            " arrow_float64, arrow_date32, arrow_timestamp_us, arrow_decimal128,"
            " arrow_binary, arrow_json_utf8, arrow_uuid_fixed_size_binary_16,"
            " arrow_timestamp_us_utc.",
        ),
    ),
)
def test_a_contract_of_another_family_is_rejected(
    tmp_path: Path, path: str, value: object, error: str
) -> None:
    document = _change(contract(), path, value)
    status, emitted = emit(write(tmp_path / "p", PROJECTION, document), PROJECTION)
    assert status == "INPUT_REJECTED" and emitted["blockers"] == []
    assert emitted["cli_errors"] == [
        {"kind": "emission_contract_schema", "message": error, "path": path}
    ]


@pytest.mark.parametrize(
    "dialect,control", (("postgres", "mysql.table"), ("mysql", "postgres.table"))
)
def test_postgres_and_mysql_refuse_a_duckdb_source_as_another_family(
    tmp_path: Path, dialect: str, control: str
) -> None:
    """The blockers of a duckdb.arrow source are those of a source of another
    family that these emitters already refuse, in their existing order."""
    entry = source_entry()
    entry["scan"] = "relation_rows"
    entry["relation"] = {"namespace": "public", "name": "orders"}
    storage = {
        "postgres": {"Int": "pg_int8", "Text": "pg_text", "Bool": "pg_bool"},
        "mysql": {"Int": "my_bigint", "Text": "my_varchar", "Bool": "my_bool01"},
    }[dialect]
    for field, (_, kind, _) in zip(entry["fields"], FIELDS, strict=True):
        kind = storage.get(kind, "pg_float8" if dialect == "postgres" else "my_double")
        field["representation"]["storage"] = {"kind": kind} | (
            {"length": 100} if kind == "my_varchar" else {}
        )
    document = contract(entry)
    document["target"] = {
        "family": dialect,
        "release": {"postgres": "18.7", "mysql": "8.4.13"}[dialect],
    }
    results = []
    for connector in ("duckdb.arrow", control):
        header = HEADER.replace("duckdb.arrow", connector)
        root = write(tmp_path / connector, PROJECTION, document, header)
        status, emitted = emit(root, PROJECTION, dialect)
        results.append((status, blockers(emitted)))
    assert results[0] == results[1]
    assert results[0][0] == "BLOCKED"
    assert ("PIE-B1001", "source_family_mismatch") in results[0][1]


def test_compile_query_reads_only_the_contract_sources_the_query_reads(
    tmp_path: Path,
) -> None:
    header = HEADER + 'source more: Order = duckdb.arrow("more")\n'
    body = filtered(">=")
    root = write(
        tmp_path / "p", body, contract(source_entry(), source_entry("more")), header
    )
    query = execution.compile_query(
        root, **selected(body), dialect="duckdb", emission_contract="contract.json"
    )
    assert query.emission is not None
    read = json.loads(query.emission)["request"]["contract"]["sources"]
    assert [s["selector"]["name"] for s in read] == ["orders"]
    full = emit(root, body)[1]["request"]["contract"]["sources"]
    assert [s["selector"]["name"] for s in full] == ["orders", "more"]


def test_compile_query_raises_the_blocked_document(tmp_path: Path) -> None:
    body = PROJECTION.replace("        note\n", "        more = price % 1.5\n")
    root = write(tmp_path / "p", body, contract())
    with pytest.raises(execution.CompileRejected) as rejected:
        execution.compile_query(
            root, **selected(body), dialect="duckdb", emission_contract="contract.json"
        )
    assert rejected.value.status == "BLOCKED"
    assert (
        rejected.value.emission
        == compile_sql(
            root, **selected(body), dialect="duckdb", emission_contract="contract.json"
        ).document
    )


def test_each_read_of_a_self_join_has_its_own_bounds_and_nullability(
    tmp_path: Path,
) -> None:
    """SELF_JOINED: `parent`'s fields are those of the second read, its Int
    range proved from that read's int_range, and its LEFT JOIN makes them
    nullable, an arithmetic value with an operand among them too, while
    over an INNER JOIN they keep their declared nullability."""
    document = narrowed(joined_contract())
    body = SELF_JOINED
    status, emitted = emit(write(tmp_path / "p", body, document, JOINED_HEADER), body)
    assert (status, emitted["sql"]) == ("VERIFIED", SELF_JOINED_SQL), emitted
    assert [
        (c["label"], c["nullable"], c["representation"]["domain"].get("max"))
        for c in emitted["columns"]
    ] == [
        ("id", False, "1000"),
        ("up", True, "1000"),
        ("s", True, "2000"),
        ("r", True, None),
    ]
    inner = body.replace("left join", "inner join")
    status, emitted = emit(write(tmp_path / "i", inner, document, JOINED_HEADER), inner)
    assert status == "VERIFIED", emitted
    assert [c["nullable"] for c in emitted["columns"]] == [False] * 4


def test_a_decimal_where_reads_the_field_of_the_second_read(tmp_path: Path) -> None:
    """A `where` over a `Decimal` field of a JOIN's second read, of one source
    read twice or of a second source of one key, casts its literal to that
    field's own precision and scale."""
    twins = TYPED_HEADER + 'source twins: Event = duckdb.arrow("orders")\n'
    body = (
        "table result:\n    from orders\n{}"
        "    inner join twins on twins.id == orders.id\n"
        "    where twins.cost >= 1.5\n"
        "    select:\n        id = orders.id\n        other = twins.id\n"
    )
    for name, header, alias, sources in (
        ("alias", TYPED_HEADER, "    let twins = orders\n", ()),
        ("twins", twins, "", (source_entry("twins", TYPED_FIELDS, "orders"),)),
    ):
        document = contract(source_entry(fields=TYPED_FIELDS), *sources)
        text = body.format(alias)
        status, emitted = emit(write(tmp_path / name, text, document, header), text)
        assert (status, emitted["sql"]) == (
            "VERIFIED",
            'SELECT "c0" AS "id", "c5" AS "other" FROM temp.main."pietto_arrow_0"'
            ' INNER JOIN temp.main."pietto_arrow_1" ON "c5" = "c0"'
            " WHERE \"c8\" >= CAST('1.5' AS DECIMAL(2,1))",
        ), emitted


def test_filter_and_parameter_refusals_report_their_sites(tmp_path: Path) -> None:
    """Rule 8b at the literal; rule 9 at the declaration of the first
    parameter in header order that fails, else at the statement."""
    cases = (
        (
            PROJECTION.replace(
                "    select:", '    where note == "x" or note == "a\x00b"\n    select:'
            ),
            ("PIE-B1003", "text_literal_nul_not_admitted"),
            (12, 34),
        ),
        (
            filtered(">", "min_amount: Int, b: Int | None, c: Int"),
            ("PIE-B1003", "parameter_not_admitted"),
            (10, 31),
        ),
        (
            filtered(">", "c: Text, min_amount: Int"),
            ("PIE-B1003", "parameter_not_admitted"),
            (10, 14),
        ),
        (
            filtered(">=") + "        unsupported = Float(min_amount) % 2.0\n",
            ("PIE-B1003", "parameter_not_admitted"),
            (10, 1),
        ),
    )
    for position, (body, expected, site) in enumerate(cases):
        root = write(tmp_path / str(position), body, contract())
        status, document = emit(root, body)
        (blocker,) = (
            b for b in document["blockers"] if b["subject"]["detail"] == expected[1]
        )
        location = blocker["location"]
        assert (status, location["line"], location["column"]) == ("BLOCKED", *site)
        assert blocker["suggestion"] == B2_SUGGESTIONS[expected[1]]


def _typed(root: Path, body: str, document: dict[str, Any] | None = None) -> Path:
    """A project over TYPED_HEADER's source, with its contract by default."""
    entry = source_entry(fields=TYPED_FIELDS)
    return write(root, body, document or contract(entry), TYPED_HEADER)


TYPED_SELECT = 'SELECT "c0" AS "id" FROM temp.main."pietto_arrow_0" WHERE '


TYPED_FORMS = {
    "date": ('day >= "2024-01-01"', "\"c1\" >= CAST('2024-01-01' AS DATE)"),
    "date_on_the_left": (
        '"9999-12-31" == day',
        "CAST('9999-12-31' AS DATE) = \"c1\"",
    ),
    "timestamp": (
        'at < "2024-01-01 10:00:00.5"',
        "\"c2\" < CAST('2024-01-01 10:00:00.500000' AS TIMESTAMP)",
    ),
    "civil_end": (
        'at <= "9999-12-31 23:59:59.499999"',
        "\"c2\" <= CAST('9999-12-31 23:59:59.499999' AS TIMESTAMP)",
    ),
    # A number literal is the exact decimal it writes, cast to its own
    # precision and scale; a trailing zero is one of its digits.
    "decimal": ("cost > 1_000.5", "\"c3\" > CAST('1000.5' AS DECIMAL(5,1))"),
    "decimal_int": ("cost == 5", "\"c3\" = CAST('5' AS DECIMAL(1,0))"),
    "decimal_signed": ("cost > -0.25", "\"c3\" > CAST('-0.25' AS DECIMAL(2,2))"),
    "decimal_trailing_zero": (
        "cost != 0.120",
        "\"c3\" <> CAST('0.120' AS DECIMAL(3,3))",
    ),
    # A leading zero is not one of its digits.
    "decimal_leading_zeros": (
        "cost == 007 or cost < 00.50",
        "\"c3\" = CAST('7' AS DECIMAL(1,0)) OR \"c3\" < CAST('0.50' AS DECIMAL(2,2))",
    ),
    # Decimal(38, 10) and a literal of scale 10 fit in 38 digits together.
    "decimal_widest": (
        "big < 9999999999999999999999999999.0000000001",
        "\"c4\" < CAST('9999999999999999999999999999.0000000001' AS DECIMAL(38,10))",
    ),
    # The sign is exact on all 38 digits.
    "decimal_widest_signed": (
        "big > -9999999999999999999999999999.0000000001",
        "\"c4\" > CAST('-9999999999999999999999999999.0000000001' AS DECIMAL(38,10))",
    ),
    "null_tests": (
        "day is None or cost is not None",
        '"c1" IS NULL OR "c3" IS NOT NULL',
    ),
}


@pytest.mark.parametrize("case", TYPED_FORMS)
def test_typed_literals_are_cast_to_their_types(tmp_path: Path, case: str) -> None:
    where, sql = TYPED_FORMS[case]
    body = (
        f"table result:\n    from orders\n    where {where}\n    select:\n        id\n"
    )
    status, document = emit(_typed(tmp_path / "p", body), body)
    assert (status, document["sql"]) == ("VERIFIED", TYPED_SELECT + sql)


INLINED = {
    "def": "def cheap(c: Decimal | None) -> Bool | None:\n    return c < {1}\n\n"
    "def low(c: Decimal | None) -> Bool | None:\n    return cheap(c)\n\n"
    "table result:\n    from orders\n    where low({0})\n    select:\n        id\n",
    "relationship": "relationship cheap(o: Event): o.{0} < {1}\n\n"
    "table result:\n    from orders\n    where cheap(orders)\n    select:\n        id\n",
}


@pytest.mark.parametrize(
    "test", ["year(day) < 9999", "({} < day) if year(day) < 9999 else False"]
)
def test_a_where_of_a_source_read_takes_what_one_with_a_let_takes(
    tmp_path: Path, test: str
) -> None:
    where = f"    where {test}\n".format("add_months(day, 1)")
    found = []
    for name, more in {"bare": "", "let": "    let other = id\n"}.items():
        body = f"query result:\n    from orders\n{more}{where}    select id\n"
        status, document = emit(_typed(tmp_path / name, body), body)
        assert status == "VERIFIED", document
        found.append(document["sql"].split(" WHERE ")[1])
    # The `let` has its own stage, so the filter reads the stage's column.
    assert (
        found[0].split(") SELECT")[0].replace('"c1"', '"f6"')
        == (found[1].split(") SELECT")[0])
    )


@pytest.mark.parametrize(
    "literal,cast",
    (
        ("5", "CAST('5' AS DECIMAL(1,0))"),
        ("0.5", "CAST('0.5' AS DECIMAL(1,1))"),
        ("1_000.50", "CAST('1000.50' AS DECIMAL(6,2))"),
        ("-0.120", "CAST('-0.120' AS DECIMAL(3,3))"),
    ),
)
@pytest.mark.parametrize("form", INLINED)
def test_a_literal_of_an_inlined_body_keeps_its_digits_beside_a_decimal(
    tmp_path: Path, form: str, literal: str, cast: str
) -> None:
    """The inlined copy has the call's span, and still the digits of the body."""
    body = INLINED[form].format("cost", literal)
    status, document = emit(_typed(tmp_path / "p", body), body)
    assert (status, document["sql"]) == ("VERIFIED", f'{TYPED_SELECT}"c3" < {cast}')


@pytest.mark.parametrize("form", INLINED)
def test_a_literal_of_an_inlined_body_past_38_digits_is_refused(
    tmp_path: Path, form: str
) -> None:
    """Beside `Decimal(38, 10)`, as the same literal written in the `where`."""
    body = INLINED[form].format("big", "99999999999999999999999999999.0000000001")
    status, document = emit(_typed(tmp_path / "p", body), body)
    assert (status, blockers(document)) == ("BLOCKED", FILTER)


def test_typed_parameters_are_cast_to_their_types(tmp_path: Path) -> None:
    body = (
        "query result(since: Timestamp, on: Date, floor: Decimal(12, 2)):\n"
        "    from orders\n    where at >= since and (day == on or cost <= floor)\n"
        "    select:\n        id\n"
    )
    status, document = emit(_typed(tmp_path / "p", body), body)
    assert (status, document["sql"]) == (
        "VERIFIED",
        TYPED_SELECT + '"c2" >= CAST($1 AS TIMESTAMP) AND ("c1" = CAST($2 AS DATE)'
        ' OR "c3" <= CAST($3 AS DECIMAL(12,2)))',
    )
    assert [u["physical_type"] for u in document["parameter_uses"]] == [
        "duckdb_timestamp",
        "duckdb_date",
        "duckdb_decimal",
    ]
    assert [p["tag"] for p in document["parameters"]] == [
        "Timestamp",
        "Date",
        "Decimal",
    ]
    # PostgreSQL compares a `Decimal` and a `Float` as doubles too.
    body = "query result(ratio: Float):\n    from orders\n    where cost > ratio\n    select id\n"
    status, document = emit(_typed(tmp_path / "mixed", body), body)
    assert status == "VERIFIED"
    assert ' WHERE (CAST("c3" AS DOUBLE) > CAST($1 AS DOUBLE)))' in document["sql"]


def test_duckdb_decimal_parameter_precision_after_source_check(tmp_path: Path) -> None:
    header = """shape Line:
    cost: Decimal(38, 38) | None
source orders: Line = duckdb.arrow("orders")
"""
    document = contract(source_entry(fields=(("cost", "Decimal(38, 38)", True),)))

    def compare(kind: str, used: bool = True) -> dict[str, Any]:
        body = f"query result(k: {kind}):\n    from orders\n"
        if used:
            body += "    where cost == k\n"
        body += "    select cost\n"
        path = tmp_path / f"{kind.replace('|', 'optional')}-{used}"
        root = write(path, body, document, header)
        return emit(root, body)[1]

    accepted = compare("Decimal(38, 38)")
    assert accepted["status"] == "VERIFIED", accepted
    assert accepted["sql"].endswith(' WHERE "c0" = CAST($1 AS DECIMAL(38,38))')
    (use,) = accepted["parameter_uses"]
    assert (use["physical_type"], use["server_index"]) == ("duckdb_decimal", 1)
    parameter = ("PIE-B1003", "parameter_not_admitted")
    optional = compare("Decimal(38, 38) | None")
    assert optional["status"] == "VERIFIED"
    assert optional["parameters"][0]["nullable"]
    for kind in ("Decimal(39, 30)", "Decimal(39, 38)", "Decimal(65, 65)"):
        for used in (True, False):
            result = compare(kind, used)
            assert (result["status"], result["diagnostics"]) == ("BLOCKED", [])
            assert blockers(result) == (FILTER if used else []) + [parameter]
    for kind in ("Decimal(66, 65)", "Decimal(38, 39)"):
        result = compare(kind)
        assert result["status"] == "BLOCKED" and blockers(result) == []
        assert [d["code"] for d in result["diagnostics"]] == ["PIE-S2353"]


def test_decimal_sums_restate_their_form_and_keep_each_scale(
    tmp_path: Path,
) -> None:
    """`cost` sums natively, cast to its 12 + 19 digits; `big` has 38 digits
    already, and its values below and above zero are summed apart, so that no
    order of its rows passes the 128 bits of DuckDB's own total."""
    header = "type Money = Decimal(12, 2)\n" + TYPED_HEADER.replace(
        "cost: Decimal(12, 2)", "cost: Money"
    )
    body = (
        "table result:\n    from orders\n    group by day\n    select:\n"
        "        day\n        c1 = sum(cost)\n        total = sum(big)\n"
        "        numbers = sum(id)\n    order by:\n        c1 desc\n"
    )
    root = write(
        tmp_path / "p", body, contract(source_entry(fields=TYPED_FIELDS)), header
    )
    status, document = emit(root, body)
    sql = document["sql"]
    assert status == "VERIFIED", document
    zero = "CAST(0 AS DECIMAL(38,10))"
    assert sql == (
        'SELECT "c1" AS "day", coalesce(CAST(sum("c3") AS DECIMAL(31,2)), CAST(0 AS DECIMAL(31,2))) AS "c1",'
        f' (sum(CASE WHEN "c4" < {zero} THEN {zero} ELSE "c4" END)'
        f' + sum(CASE WHEN "c4" > {zero} THEN {zero} ELSE "c4" END)) AS "total",'
        ' CAST(sum("c0") AS BIGINT) AS "numbers" FROM temp.main."pietto_arrow_0"'
        ' GROUP BY "pietto_arrow_0"."c1" ORDER BY'
        ' coalesce(CAST(sum("pietto_arrow_0"."c3") AS DECIMAL(31,2)), CAST(0 AS DECIMAL(31,2))) DESC NULLS LAST'
    )
    for column, field, pair in zip(
        document["columns"][1:3],
        (3, 4),
        ({"precision": 31, "scale": 2}, {"precision": 38, "scale": 10}),
        strict=True,
    ):
        assert column["logical_type"] == {
            "kind": "builtin",
            "name": "Decimal",
            "parameters": pair,
        }
        assert column["nullable"] is False
        assert column["representation"] == {
            "storage": {"kind": "arrow_decimal128"} | pair,
            "domain": {"kind": "decimal"} | pair,
            "nullable": False,
        }
        assert column["correspondence"]["field"] == field
        assert column["correspondence"]["function"] == "sum"


@pytest.mark.parametrize(
    ("value", "text", "pair"),
    (
        ("sum(orders.cost)", r'CAST\(sum\("\w+"\) AS DECIMAL\(31,2\)\)', (31, 2)),
        ("sum(orders.cost * 2)", r"CAST\(sum\(.* AS DECIMAL\(32,2\)\)", (32, 2)),
        ("avg(orders.cost)", r'sum\("\w+"\).* AS DECIMAL\(22,12\)\)', (22, 12)),
        ("avg(orders.cost + orders.cost)", r"sum\(.* AS DECIMAL\(23,12\)\)", (23, 12)),
    ),
)
def test_a_decimal_total_reads_join_rows_that_a_key_does_not_repeat(
    tmp_path: Path, value: str, text: str, pair: tuple[int, int]
) -> None:
    header = TYPED_HEADER.replace(
        "    big: Decimal(38, 10)", "    big: Decimal(38, 10)\n    key = unique(big)"
    )
    body = (
        "table result:\n    from orders\n    let later = orders\n"
        "    inner join later on later.big == orders.big\n"
        f"    select total = {value}\n"
    )
    root = write(
        tmp_path / "p", body, contract(source_entry(fields=TYPED_FIELDS)), header
    )
    status, document = emit(root, body)
    assert status == "VERIFIED", document
    assert re.search(text, document["sql"], re.DOTALL)
    assert document["columns"][0]["logical_type"]["parameters"] == {
        "precision": pair[0],
        "scale": pair[1],
    }


@pytest.mark.parametrize(
    "query",
    (
        """table result:
    from orders
    let b = orders
    left join b on orders.id == b.id
    select:
        id = orders.id
        total = sum(b.cost) window(order by orders.id)
""",
        """table joined:
    from orders
    let b = orders
    left join b on orders.id == b.id
    select:
        id = orders.id
        cost = b.cost
table result:
    from joined
    select total = sum(cost)
""",
    ),
)
def test_a_decimal_sum_reads_join_rows_of_a_window_and_of_an_earlier_block(
    tmp_path: Path, query: str
) -> None:
    root = write(
        tmp_path / "p", query, contract(source_entry(fields=TYPED_FIELDS)), TYPED_HEADER
    )
    status, document = emit(root, query)
    assert status == "VERIFIED", document
    assert document["columns"][-1]["logical_type"]["parameters"] == {
        "precision": 31,
        "scale": 2,
    }


@pytest.mark.parametrize("kind", ("Decimal", "Decimal(39, 2)"))
def test_a_contract_cannot_supply_missing_or_unsupported_decimal_evidence(
    tmp_path: Path, kind: str
) -> None:
    header = TYPED_HEADER.replace("cost: Decimal(12, 2)", f"cost: {kind}")
    document = contract(source_entry(fields=TYPED_FIELDS))
    for name, stages, first in (
        (
            "sum",
            "select total = sum(cost)",
            ("PIE-B1003", "aggregate_not_admitted"),
        ),
        (
            "join",
            "let later = orders\n    inner join later on later.cost == orders.cost\n"
            "    select id = orders.id",
            SHAPE_REFUSED,
        ),
    ):
        body = f"table result:\n    from orders\n    {stages}\n"
        status, emitted = emit(write(tmp_path / name, body, document, header), body)
        assert (status, blockers(emitted)) == (
            "BLOCKED",
            [
                first,
                ("PIE-B1003", "field_type_not_admitted"),
                ("PIE-B1002", "contract_storage_mismatch"),
            ],
        )


FILTER = [("PIE-B1003", "filter_predicate_not_admitted")]
TYPED_REFUSALS = {
    **{
        name: (f"where {where}", "", FILTER)
        for name, where in (
            ("unfinished_date", 'day == "2024-2-29"'),
            ("date_before_1000", 'day > "0999-12-31"'),
            ("date_for_a_timestamp", 'at >= "2024-01-01"'),
            ("date_beside_a_timestamp_first", '"2024-01-01" <= at <= day'),
            ("date_in_a_strict_chain", 'day < "2024-01-01" < at'),
            ("date_in_a_falling_chain", 'at >= "2024-01-01" >= day'),
            ("timestamp_past_the_civil_end", 'at > "9999-12-31 23:59:59.5"'),
            ("seven_fractional_digits", 'at > "2024-01-01 00:00:00.0000001"'),
            ("t_separator", 'at > "2024-01-01T00:00:00"'),
            # No DuckDB type holds a number of 39 digits.
            ("decimal_literal_too_wide", f"big > {'9' * 29}.0000000001"),
        )
    },
}


@pytest.mark.parametrize("case", TYPED_REFUSALS)
def test_typed_forms_beyond_the_route_are_refused(tmp_path: Path, case: str) -> None:
    clauses, parameters, expected = TYPED_REFUSALS[case]
    head = f"query result({parameters}):" if parameters else "table result:"
    body = f"{head}\n    from orders\n    {clauses}\n"
    if "select:" not in clauses:
        body += "    select:\n        id\n"
    status, document = emit(_typed(tmp_path / "p", body), body)
    assert (status, blockers(document)) == ("BLOCKED", expected)


@pytest.mark.parametrize(
    ("where", "parameters", "places"),
    (
        # 10 or 28 digits before the point beside 38, 31 or 11 decimal places.
        ("cost > fine", "fine: Decimal(38, 38)", 38),
        ("cost in (fine, 0)", "fine: Decimal(38, 38)", 38),
        ("0 <= big <= fine", "fine: Decimal(38, 38)", 38),
        ("cost > 0.0000000000000000000000000000001", "", 31),
        ("0.00000000001 < big", "", 11),
        ("big not in (0.00000000001, None)", "", 11),
        ("same_value(cost, 0.0000000000000000000000000000001)", "", 31),
        ("not same_value(0.00000000001, big)", "", 11),
    ),
)
def test_decimals_without_a_common_type_compare_as_pairs(
    tmp_path: Path, where: str, parameters: str, places: int
) -> None:
    """Each value is its digits before the point and the rest, at the most decimal places."""
    head = f"query result({parameters}):" if parameters else "table result:"
    body = f"{head}\n    from orders\n    where {where}\n    select id\n"
    status, document = emit(_typed(tmp_path / "p", body), body)
    assert status == "VERIFIED", document["blockers"]
    sql = document["sql"].partition(" WHERE ")[2]
    values = 3 if where.startswith("0 <=") or "(fine, 0)" in where else 2
    assert sql.count(" THEN row(CAST(trunc(") == values
    assert sql.count(f" AS DECIMAL(38,{places}))) END") == values


@pytest.mark.parametrize(
    ("body", "column"),
    [
        pytest.param(
            "table days:\n    from orders\n    select id, day\n\n"
            "table result:\n    from days\n    where {} == 1\n    select id\n",
            "e",
            id="over_an_earlier_table",
        ),
        pytest.param(
            "table days:\n    from orders\n    where {} == 1\n    select id\n\n"
            "table result:\n    from days\n    select id\n",
            "c",
            id="in_an_earlier_table",
        ),
        pytest.param(
            "table result:\n    from orders\n    where {} == 1\n    select:\n"
            "        id\n        n = row_number() window(order by id)\n",
            "c",
            id="beside_a_window",
        ),
    ],
)
def test_a_where_of_several_stages_takes_the_calendar_calls_of_a_select(
    tmp_path: Path, body: str, column: str
) -> None:
    for call in ("year(day)", "quarter(day)"):
        text = body.format(call)
        status, document = emit(_typed(tmp_path / call[:4], text), text)
        assert status == "VERIFIED", document
        assert f' WHERE ({call[:-4]}"{column}' in document["sql"]


@pytest.mark.parametrize(
    ("argument", "test"),
    [
        ("o.day", " AND (year("),
        ("o.at", " AND (year("),
        ("add_months(o.day, o.id)", " THEN (year("),
    ],
)
def test_a_year_test_stands_in_a_case_only_where_its_argument_can_fail(
    tmp_path: Path, argument: str, test: str
) -> None:
    body = (
        "query result:\n    from orders\n"
        f"    where not any(o.id == orders.id and year({argument}) == 2024 for o in orders)\n"
        "    select id\n"
    )
    status, document = emit(_typed(tmp_path / "p", body), body)
    assert status == "VERIFIED", document
    assert test in document["sql"]


def _outside_cases(sql: str) -> str:
    """The SQL without its CASEs. DuckDB finds no row by a test that stands in one."""
    depth, rest = 0, ""
    for part in re.split(r"\b(CASE|END)\b", sql):
        if part in ("CASE", "END"):
            depth += 1 if part == "CASE" else -1
        elif not depth:
            rest += part
    return rest


# A query for each place of a condition over a customer and an order.
CONDITIONS = {
    **{
        f"{kind} join": f"    from orders\n    {kind} join customers on {{test}}\n"
        "    select orders.id\n"
        for kind in ("inner", "left", "right", "full")
    },
    "where": "    from orders\n    cross join customers\n    where {test}\n"
    "    select orders.id\n",
    "any": "    from orders\n    where any({test} for customers in customers)\n"
    "    select id\n",
    "not any before a join": "    from orders\n"
    "    where not any({test} for customers in customers)\n"
    "    inner join buyers on buyers.id == orders.id\n    select orders.id\n",
    "captured let": "    let own:\n        capture orders\n        from customers\n"
    "        where {test}\n        select id\n        order by id\n"
    "    from orders\n    select id, found = collect own\n",
}
EQUAL = r'"\w+" = ("\w"\.)?"\w+"\)'
DOUBLE = r"AS HUGEINT\) \* CAST\(2 "
TRIPLE = r"AS HUGEINT\) \* CAST\(3 "


@pytest.mark.parametrize("place", CONDITIONS)
@pytest.mark.parametrize(
    ("test", "shown", "guarded"),
    (
        ("customers.id == orders.amount and customers.id * 2 > 5", EQUAL, DOUBLE),
        # A test that can fail keeps its CASE where it stands first, too.
        (
            "customers.id * 2 > 5 and customers.id == orders.amount and orders.id * 3 > 7",
            EQUAL,
            f"{DOUBLE}|{TRIPLE}",
        ),
        (
            "customers.id * 2 > 5 and substr(customers.name, 1, 1) == orders.note",
            r"substr\(",
            DOUBLE,
        ),
        (
            "customers.id == orders.amount and matches(orders.note, customers.name)",
            EQUAL,
            r"regexp_matches\(",
        ),
        (
            "customers.id == orders.amount and orders.note like customers.name",
            EQUAL,
            " LIKE ",
        ),
        # The first test finds no row of the other relation.
        (
            "customers.id * 2 == 6 and customers.id == orders.amount and orders.id * 3 > 7",
            EQUAL,
            f"{DOUBLE}|{TRIPLE}",
        ),
    ),
)
def test_a_test_that_cannot_fail_stands_outside_the_case_of_one_that_can(
    tmp_path: Path, place: str, test: str, shown: str, guarded: str
) -> None:
    body = f"query result:\n{CONDITIONS[place]}".replace("{test}", test)
    root = write(tmp_path / "p", body, joined_contract(), JOINED_HEADER)
    status, document = emit(root, body)
    assert status == "VERIFIED", document
    outside = _outside_cases(document["sql"])
    assert re.search(shown, outside), document["sql"]
    assert re.search(guarded, document["sql"]), document["sql"]
    assert not re.search(guarded, outside), document["sql"]


# In a `where` DuckDB finds no row by an equality that can fail.
@pytest.mark.parametrize("place", [place for place in CONDITIONS if place != "where"])
@pytest.mark.parametrize(
    "later", ("customers.id * 3 > 7", 'substr(customers.name, 1, 1) == "a"')
)
def test_an_equality_that_can_fail_stands_outside_a_case_only_as_the_first_test(
    tmp_path: Path, place: str, later: str
) -> None:
    """No test keeps a row from the first one."""
    key = "customers.id * 2 == orders.amount"
    for n, test in enumerate((f"{key} and {later}", f"customers.id > 5 and {key}")):
        body = f"query result:\n{CONDITIONS[place]}".replace("{test}", test)
        root = write(tmp_path / str(n), body, joined_contract(), JOINED_HEADER)
        status, document = emit(root, body)
        assert status == "VERIFIED", document
        outside = _outside_cases(document["sql"])
        assert bool(re.search(DOUBLE, outside)) is (n == 0), document["sql"]


@pytest.mark.parametrize("joined", (False, True))
def test_only_a_where_above_a_join_shows_its_equality(
    tmp_path: Path, joined: bool
) -> None:
    """Among the rows of one table DuckDB has none to find by it."""
    join, field = (
        ("    cross join customers\n", "customers.id")
        if joined
        else ("", "orders.amount")
    )
    body = (
        f"query low:\n    from orders\n{join}    select orders.id, k = {field}\n\n"
        "query result:\n    from low\n    where k == id and id * 2 > 5\n    select id\n"
    )
    root = write(tmp_path / "p", body, joined_contract(), JOINED_HEADER)
    status, document = emit(root, body)
    assert status == "VERIFIED", document
    outside = _outside_cases(document["sql"])
    assert bool(re.search(EQUAL, outside)) is joined, document["sql"]


@pytest.mark.parametrize("place", CONDITIONS)
@pytest.mark.parametrize(
    "test",
    (
        'substr(customers.name, 1, 1) == "a"',
        "same_value(customers.name, orders.note)",
        "customers.id % 3 == 1",
        "orders.id == customers.id",
        'orders.note like "a%"',
    ),
)
def test_a_condition_in_which_no_test_can_fail_has_no_case(
    tmp_path: Path, place: str, test: str
) -> None:
    test = f"customers.id == orders.amount and {test}"
    body = f"query result:\n{CONDITIONS[place]}".replace("{test}", test)
    root = write(tmp_path / "p", body, joined_contract(), JOINED_HEADER)
    status, document = emit(root, body)
    assert status == "VERIFIED" and "CASE" not in document["sql"], document


@pytest.mark.parametrize(
    "test",
    (
        "customers.id in ({items}) and customers.id * 2 > 5",
        "customers.id > 0 and customers.id in ({items}, 100 / orders.id)",
    ),
)
def test_a_long_list_beside_a_test_that_can_fail_stands_once(
    tmp_path: Path, test: str
) -> None:
    """Outside the CASE as well, or before an option that can fail, it would take the statement past the
    limit of its parts."""
    test = test.replace("{items}", ", ".join(map(str, range(12_000))))
    body = f"query result:\n{CONDITIONS['left join']}".replace("{test}", test)
    root = write(tmp_path / "p", body, joined_contract(), JOINED_HEADER)
    status, document = emit(root, body)
    assert status == "VERIFIED", document
    assert document["sql"].count("CAST(11999 AS BIGINT)") == 1


@pytest.mark.parametrize("joined", (False, True))
@pytest.mark.parametrize(
    ("test", "staged"),
    (
        ("matches(orders.note, orders.note)", False),
        ("orders.note like orders.note and orders.id == 1", False),
        ('orders.id == 1 and orders.note like "a%"', False),
        ("orders.id == 1 and orders.note like orders.note", True),
        ("orders.id == 1 and (orders.ok or matches(orders.note, orders.note))", True),
        ("not (orders.ok or matches(orders.note, orders.note))", True),
    ),
)
def test_only_a_pattern_of_a_field_after_another_test_takes_stages(
    tmp_path: Path, test: str, staged: bool, joined: bool
) -> None:
    body = (
        "query result:\n    from orders\n"
        + ("    cross join customers\n" if joined else "")
        + f"    where {test}\n    select orders.id\n"
    )
    root = write(tmp_path / "p", body, joined_contract(), JOINED_HEADER)
    status, document = emit(root, body)
    assert status == "VERIFIED", document
    assert document["sql"].startswith("WITH ") is staged
    assert ("CASE" in document["sql"]) is staged


@pytest.mark.parametrize(
    ("condition", "sql"),
    (
        # DuckDB joins by an `in` that stands in no CASE.
        (
            "day is not None and id in chosen",
            ' WHERE ("c1" IS NOT NULL) AND ("c0" IN (SELECT "e0" FROM "p1"))',
        ),
        (
            "month(day) == 2 and id in chosen and id * 2 > 5",
            ' WHERE (month("c1") = CAST(2 AS BIGINT)) AND CASE WHEN'
            ' (month("c1") = CAST(2 AS BIGINT)) AND ("c0" IN (SELECT "e0" FROM "p1"))'
            " THEN (",
        ),
        # A sum of 38 digits can leave them. A None in the first test leaves its row out.
        (
            "month(day) == 2 and cost + big > 0",
            ' WHERE CASE WHEN (month("c1") = CAST(2 AS BIGINT)) THEN (("c3" + "c4") > ',
        ),
        # Among the rows of one table DuckDB has none to find: the second test only runs for those that
        # the first keeps.
        (
            "id * 2 > 5 and month(day) == 2",
            ' WHERE CASE WHEN ((CAST(CAST("c0" AS HUGEINT) * CAST(2 AS BIGINT) AS BIGINT)'
            ' > CAST(5 AS BIGINT))) IS FALSE THEN FALSE ELSE (month("c1") = ',
        ),
        # DuckDB computes the quotient before it would ask a CASE.
        (
            "day is not None and 100 / id in chosen",
            ' WHERE ("c1" IS NOT NULL) AND ((CAST(100 AS BIGINT) // "c0") IN'
            ' (SELECT "e0" FROM "p1"))',
        ),
        # Nothing here can come first.
        (
            "id * 2 > 5 and id * 3 > 7",
            ' WHERE CASE WHEN ((CAST(CAST("c0" AS HUGEINT) * CAST(2 AS BIGINT) AS BIGINT)'
            " > CAST(5 AS BIGINT))) IS FALSE THEN FALSE ELSE (",
        ),
    ),
)
def test_the_case_of_a_condition(tmp_path: Path, condition: str, sql: str) -> None:
    body = (
        "query chosen:\n    from orders\n    where cost > 1\n    select id\n\n"
        f"query result:\n    from orders\n    where {condition}\n    select id\n"
    )
    root = _typed(tmp_path / "p", body)
    emission = compile_sql(
        root,
        **selected("query"),
        dialect="duckdb",
        emission_contract="contract.json",
    )
    assert emission.status == "VERIFIED"
    assert sql in json.loads(emission.document)["sql"]


@pytest.mark.parametrize(
    ("clauses", "parameters", "sql"),
    (
        ("where cost > big", "", 'WHERE "c3" > "c4"'),
        (
            "where same_value(cost, big)",
            "",
            'WHERE ("c3" IS NOT DISTINCT FROM "c4")',
        ),
        (
            "where same_value(id, cost)",
            "",
            'WHERE ("c0" IS NOT DISTINCT FROM "c3")',
        ),
        ("where year(day) == 2024", "", 'WHERE (year("c1") = CAST(2024 AS BIGINT))'),
        (
            "group by cost\n    select:\n        cost\n        first = min(day)\n"
            '    having first > "2024-01-01"',
            "",
            "WHERE (\"f6\" > CAST('2024-01-01' AS DATE))",
        ),
        (
            "group by cost\n    select:\n        cost\n        last = max(at)\n"
            "    having last >= since",
            "since: Timestamp",
            'WHERE ("f6" >= CAST($1 AS TIMESTAMP))',
        ),
        (
            "where cost in (big, 0)",
            "",
            'WHERE "c3" IN ("c4", CAST(\'0\' AS DECIMAL(1,0)))',
        ),
        (
            "where big <= cost <= 1",
            "",
            'WHERE "c3" BETWEEN "c4" AND CAST(\'1\' AS DECIMAL(1,0))',
        ),
        (
            "where cost > other",
            "other: Decimal(12, 3)",
            'WHERE "c3" > CAST($1 AS DECIMAL(12,3))',
        ),
        ("where cost > n", "n: Int", 'WHERE "c3" > CAST($1 AS BIGINT)'),
        (
            "group by day\n    select:\n        day\n        total = sum(cost)\n"
            "    having total > 0",
            "",
            "WHERE (\"f6\" > CAST('0' AS DECIMAL(1,0)))",
        ),
        (
            "group by day\n    select:\n        day\n        top = max(cost)\n"
            "    having top > 1",
            "",
            "WHERE (\"f6\" > CAST('1' AS DECIMAL(1,0)))",
        ),
    ),
)
def test_decimals_of_any_digits_compare_with_each_other_and_with_ints(
    tmp_path: Path, clauses: str, parameters: str, sql: str
) -> None:
    head = f"query result({parameters}):" if parameters else "table result:"
    body = f"{head}\n    from orders\n    {clauses}\n"
    if "select:" not in clauses:
        body += "    select:\n        id\n"
    status, document = emit(_typed(tmp_path / "p", body), body)
    assert status == "VERIFIED", document
    assert sql in document["sql"]


@pytest.mark.parametrize(
    "field,change",
    (
        ("3", {"storage/precision": 13}),
        ("3", {"domain/scale": 3}),
        ("1", {"storage/kind": "arrow_timestamp_us"}),
        ("2", {"domain/kind": "date"}),
        ("4", {"storage/precision": 39, "domain/precision": 39}),
    ),
)
def test_a_typed_representation_must_fit_its_field(
    tmp_path: Path, field: str, change: dict[str, object]
) -> None:
    """Rule 28: a Decimal's storage and domain carry its declared (p, s), and
    a Date or Timestamp has its own storage and domain."""
    document = contract(source_entry(fields=TYPED_FIELDS))
    for path, value in change.items():
        _change(document, f"sources/0/fields/{field}/representation/{path}", value)
    body = "table result:\n    from orders\n    select:\n        id\n"
    status, emitted = emit(_typed(tmp_path / "p", body, document), body)
    assert (status, blockers(emitted)) == (
        "BLOCKED",
        [("PIE-B1002", "contract_storage_mismatch")],
    )


@pytest.mark.parametrize(
    "storage",
    (
        {"kind": "arrow_decimal128", "precision": 12},
        {"kind": "arrow_decimal128", "precision": 2, "scale": 3},
        {"kind": "arrow_decimal128", "precision": 0, "scale": 0},
        {"kind": "arrow_date32", "precision": 12, "scale": 2},
    ),
)
def test_a_typed_storage_has_exactly_its_members(
    tmp_path: Path, storage: dict[str, object]
) -> None:
    path = "sources/0/fields/3/representation/storage"
    document = _change(contract(source_entry(fields=TYPED_FIELDS)), path, storage)
    body = "table result:\n    from orders\n    select:\n        id\n"
    status, emitted = emit(_typed(tmp_path / "p", body, document), body)
    assert status == "INPUT_REJECTED" and emitted["cli_errors"]
    assert all(e["path"].startswith(path) for e in emitted["cli_errors"])


def test_the_adapter_imports_no_duckdb_pyarrow_or_sqlglot(tmp_path: Path) -> None:
    banned = {"duckdb", "pyarrow", "sqlglot"}
    for path in sorted((REPO_ROOT / "src/pietto/_project").glob("project_duckdb_*.py")):
        imported = REPOSITORY_FACTS.python(path).imported_modules
        assert not {name.partition(".")[0] for name in imported} & banned, path
    body = filtered(">=")
    root = write(tmp_path / "p", body, contract())
    script = (
        # The parent's Pietto: the child runs its implementation, pure or native.
        f"import sys\nsys.path.insert(0, {str(Path(execution.__file__).resolve().parents[2])!r})\n"
        "from pietto import execution\n"
        "from pietto.compiler import compile_sql\n"
        f"arguments = dict(module='main.pietto', kind='query', name='result',"
        f" dialect='duckdb', emission_contract='contract.json')\n"
        f"assert compile_sql({str(root)!r}, **arguments).status == 'VERIFIED'\n"
        f"execution.compile_query({str(root)!r}, **arguments)\n"
        f"print(sorted(set({sorted(banned)!r}) & {{m.partition('.')[0] for m in sys.modules}}))\n"
    )
    result = subprocess.run(
        [sys.executable, "-I", "-B", "-c", script],
        capture_output=True,
        text=True,
        check=True,
    )
    assert result.stdout == "[]\n"


def test_compile_query_is_built_from_the_verified_document(tmp_path: Path) -> None:
    body = filtered(">=")
    root = write(tmp_path / "p", body, contract())
    query = execution.compile_query(
        root,
        **selected(body),
        dialect="duckdb",
        emission_contract="contract.json",
    )
    assert (query.dialect, query.release, query.literal_policy, query.origin) == (
        "duckdb",
        "2.0.1",
        "preserve",
        "live",
    )
    assert query.slots == () and query.parameters == (("min_amount", "Int", False),)
    emission = compile_sql(
        root,
        **selected(body),
        dialect="duckdb",
        emission_contract="contract.json",
    )
    assert query.emission == emission.document
    unset: dict[str, Any] = {"access": None, "premise": None}
    with pytest.raises(execution.RequestRejected) as refused:
        execution.execute(query, route="postgres_rows", **unset)
    assert refused.value.code == "PIE-R1003"


def test_optional_uuid_filter_numbers_reads_in_sql_order(tmp_path: Path) -> None:
    document = contract(source_entry(fields=UUID_FIELDS))
    status, emitted = emit(
        write(tmp_path / "p", UUID_OPTIONAL, document, UUID_HEADER), UUID_OPTIONAL
    )
    assert status == "VERIFIED", emitted
    sql = emitted["sql"].encode()
    assert b"CAST($2 AS BLOB) IS NULL" in sql
    assert b"CAST($2 AS BLOB) IS NOT NULL" in sql
    assert [c["nullable"] for c in emitted["columns"]] == [False] * 4
    uses = emitted["parameter_uses"]
    positions = [1, 0, 0, 0, 0, 1]
    assert [u["owner"]["parameter"] for u in uses] == positions
    for n, use in enumerate(uses):
        server = 2 - positions[n]
        assert (use["use"], use["server_index"]) == (n, server)
        span = use["range"]
        assert sql[span["start"] : span["end"]] == f"${server}".encode()
    assert [len(p["reads"]) for p in emitted["parameters"]] == [4, 2]
    for key, source in (
        ("filter_predicate", "    where chosen is None\n    select id"),
        ("select_expression", "    select missing = chosen is None"),
    ):
        other = f"query result(chosen: Int | None):\n    from orders\n{source}\n"
        status, emitted = emit(
            write(tmp_path / key, other, document, UUID_HEADER), other
        )
        assert status == "VERIFIED", emitted
        assert "(CAST($1 AS BIGINT) IS NULL)" in emitted["sql"]


def test_uuid_reads_and_parameters_keep_their_physical_contract(tmp_path: Path) -> None:
    document = contract(source_entry(fields=UUID_FIELDS))
    status, emitted = emit(
        write(tmp_path / "p", UUID_BODY, document, UUID_HEADER), UUID_BODY
    )
    assert status == "VERIFIED", emitted
    columns = emitted["columns"]
    for col, nullable in zip(columns[1:4], (True, False, True), strict=True):
        assert col["logical_type"]["name"] == "UUID"
        assert col["nullable"] is nullable
        assert col["representation"] == {
            "storage": {"kind": "arrow_uuid_fixed_size_binary_16"},
            "domain": {"kind": "uuid", "encoding": "standard_bytes"},
            "nullable": nullable,
        }
    assert [c["nullable"] for c in columns[4:]] == [True, True, False]
    assert emitted["sql"].count("CAST($1 AS BLOB)") == 2
    assert [
        (u["server_index"], u["physical_type"]) for u in emitted["parameter_uses"]
    ] == [
        (1, "duckdb_blob"),
        (1, "duckdb_blob"),
    ]
    rep = document["sources"][0]["fields"][1]["representation"]
    for key in ("storage", "domain"):
        original = rep[key]
        rep[key] = representation("Bytes")[key]
        status, emitted = emit(
            write(tmp_path / key, UUID_BODY, document, UUID_HEADER), UUID_BODY
        )
        assert (status, blockers(emitted)) == (
            "BLOCKED",
            [("PIE-B1002", "contract_storage_mismatch")],
        )
        rep[key] = original


@pytest.mark.parametrize(
    "tail,sql",
    (
        ("select uid\n    order by uid", ' ORDER BY "r"."c1" ASC NULLS LAST'),
        ("select distinct uid", "SELECT DISTINCT "),
        ("group by uid\n    select uid, n = count()", " GROUP BY "),
        ("select n = count_distinct(uid)", "count(DISTINCT "),
        (
            "select id, n = row_number() window(partition by uid order by other, id)",
            "PARTITION BY ",
        ),
    ),
)
def test_a_uuid_is_a_key(tmp_path: Path, tail: str, sql: str) -> None:
    body = f"query result:\n    from orders\n    {tail}\n"
    document = contract(source_entry(fields=UUID_FIELDS))
    status, emitted = emit(write(tmp_path / "p", body, document, UUID_HEADER), body)
    assert status == "VERIFIED", emitted
    assert sql in emitted["sql"], emitted["sql"]


@pytest.mark.parametrize("operator,truth", (("in", "FALSE"), ("not in", "TRUE")))
@pytest.mark.parametrize(
    "tail",
    (
        "where {test}\n    select id",
        "select found = {test}",
        "group by uid\n    select uid, n = count()\n    having {test}",
    ),
)
def test_an_empty_uuid_list_is_constant_even_for_null(
    tmp_path: Path, operator: str, truth: str, tail: str
) -> None:
    clause = tail.format(test=f"uid {operator} ()")
    body = f"query result:\n    from orders\n    {clause}\n"
    document = contract(source_entry(fields=UUID_FIELDS))
    status, emitted = emit(write(tmp_path / "p", body, document, UUID_HEADER), body)
    assert status == "VERIFIED", emitted
    assert truth in emitted["sql"]
    if tail.startswith("select"):
        assert emitted["columns"][0]["nullable"] is False


@pytest.mark.parametrize("function", ("first", "last"))
def test_a_uuid_is_no_aggregated_value(tmp_path: Path, function: str) -> None:
    body = (
        f"query result:\n    from orders\n    select v = {function}(uid, order by id)\n"
    )
    header = UUID_HEADER.replace("other: UUID\n", "other: UUID\n    key = unique(id)\n")
    document = contract(source_entry(fields=UUID_FIELDS))
    status, emitted = emit(write(tmp_path / "p", body, document, header), body)
    assert status == "BLOCKED"
    assert blockers(emitted) == [("PIE-B1003", "aggregate_not_admitted")]


def test_data_columns_retain_distinct_domains_through_projection(
    tmp_path: Path,
) -> None:
    document = contract(source_entry(fields=DATA_FIELDS))
    status, emitted = emit(
        write(tmp_path / "p", DATA_BODY, document, DATA_HEADER), DATA_BODY
    )
    assert status == "VERIFIED", emitted
    assert [c["logical_type"]["name"] for c in emitted["columns"]] == [
        "Int",
        "Bytes",
        "Json",
        "Bool",
        "Bool",
        "Bool",
        "Bool",
    ]
    assert [c["nullable"] for c in emitted["columns"]] == [
        False,
        True,
        True,
        True,
        True,
        False,
        False,
    ]
    assert [c["representation"] for c in emitted["columns"][1:3]] == [
        {
            "storage": {"kind": "arrow_binary"},
            "nullable": True,
            "domain": {"kind": "bytes"},
        },
        {
            "storage": {"kind": "arrow_json_utf8"},
            "nullable": True,
            "domain": {"kind": "json"},
        },
    ]
    for i, wrong_kind in ((1, "Text"), (3, "Text"), (3, "Bytes")):
        wrong = contract(source_entry(fields=DATA_FIELDS))
        wrong["sources"][0]["fields"][i]["representation"] = representation(
            wrong_kind
        ) | {"nullable": True}
        status, emitted = emit(
            write(tmp_path / f"p{i}{wrong_kind}", DATA_BODY, wrong, DATA_HEADER),
            DATA_BODY,
        )
        assert (status, blockers(emitted)) == (
            "BLOCKED",
            [("PIE-B1002", "contract_storage_mismatch")],
        )


@pytest.mark.parametrize(
    "tail",
    (
        "where doc == doc\n    select id",
        "where doc != doc\n    select id",
        "where doc in ()\n    select id",
        "select equal = doc == doc",
        "select equal = same_value(doc, doc)",
        "group by doc\n    select doc, n = count()",
        "select distinct doc",
        "select doc\n    order by doc",
        "select n = count_distinct(doc)",
        "where payload < other\n    select id",
        "where payload == doc\n    select id",
    ),
)
def test_json_has_no_implicit_text_comparison_or_quotient(
    tmp_path: Path, tail: str
) -> None:
    body = f"table result:\n    from orders\n    {tail}\n"
    document = contract(source_entry(fields=DATA_FIELDS))
    status, emitted = emit(write(tmp_path / "p", body, document, DATA_HEADER), body)
    assert status == "BLOCKED", emitted
    assert not emitted.get("sql")
    assert emitted.get("diagnostics") or blockers(emitted)


def test_a_join_aggregate_cannot_rely_on_a_json_key(tmp_path: Path) -> None:
    body = """table result:
    from orders
    let other_read = orders
    inner join other_read on orders.{0} == other_read.{0}
    select n = count(orders.id)
"""
    header = DATA_HEADER.replace(
        "    doc: Json | None",
        "    doc: Json | None\n    by_id = unique(id)\n    by_doc = unique(doc)",
    )
    document = contract(source_entry(fields=DATA_FIELDS))
    # The runtime compares only the key that the JOIN names, so the Json key is harmless.
    by_id = body.format("id")
    status, emitted = emit(write(tmp_path / "id", by_id, document, header), by_id)
    assert status == "VERIFIED", emitted
    # A key over a Json field would need the comparison that Json does not have.
    by_doc = body.format("doc")
    status, emitted = emit(write(tmp_path / "doc", by_doc, document, header), by_doc)
    assert status == "BLOCKED" and not emitted.get("sql")


@pytest.mark.parametrize(
    "call", ['starts_with(note, "a")', "coalesce(ok, True)", "same_value(note, note)"]
)
def test_a_where_takes_the_bool_calls_that_a_select_takes(
    tmp_path: Path, call: str
) -> None:
    body = (
        f"table result:\n    from orders\n    where {call}\n    select hit = {call}\n"
    )
    status, emitted = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", emitted


def test_regex_is_an_explicit_duckdb_call_with_real_bound_parameters(
    tmp_path: Path,
) -> None:
    body = """query result(pattern: Text):
    from orders
    where matches(note, pattern)
    select hit = matches(note, pattern)
"""
    status, emitted = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", emitted
    assert emitted["sql"].count('regexp_matches("c2", CAST($1 AS VARCHAR))') == 2
    assert [p["server_index"] for p in emitted["parameter_uses"]] == [1, 1]


@pytest.mark.parametrize(
    ("direction", "side", "minimum", "maximum"),
    (
        ("asc", "preceding", -(2**63) + 2, 2**63 - 1),
        ("desc", "following", -(2**63) + 2, 2**63 - 1),
        ("desc", "preceding", -(2**63), 2**63 - 3),
        ("asc", "following", -(2**63), 2**63 - 3),
    ),
)
def test_range_boundary_requires_exact_signed_threshold(
    tmp_path: Path, direction: str, side: str, minimum: int, maximum: int
) -> None:
    frame = (
        "2 preceding" if side == "preceding" else "between current row and 2 following"
    )
    body = _selected(f"v = sum(amount) window(order by id {direction} range {frame})")
    bounded = contract()
    field = bounded["sources"][0]["fields"][0]
    field["representation"]["domain"].update(min=str(minimum), max=str(maximum))
    status, doc = emit(write(tmp_path / "ok", body, bounded), body)
    assert status == "VERIFIED", doc
    assert f"2 {side.upper()}" in doc["sql"]
    status, doc = emit(write(tmp_path / "unsafe", body, contract()), body)
    assert status == "BLOCKED" and SHAPE_REFUSED in blockers(doc)


@pytest.mark.parametrize("direction", ("asc", "desc"))
def test_a_range_frame_that_ends_before_the_current_row_is_written_in_reverse(
    tmp_path: Path, direction: str
) -> None:
    """DuckDB 2.0.1 misreads a RANGE frame from UNBOUNDED PRECEDING to n
    PRECEDING, and no other one."""
    other = "DESC" if direction == "asc" else "ASC"
    same, opposite = f"{direction.upper()} NULLS LAST", f"{other} NULLS FIRST"
    after = "RANGE BETWEEN 1 FOLLOWING AND UNBOUNDED FOLLOWING"
    ties = "RANGE BETWEEN 0 FOLLOWING AND UNBOUNDED FOLLOWING EXCLUDE TIES"
    wide = "RANGE BETWEEN 18446744073709551615 PRECEDING AND 1 PRECEDING"
    nth = 'nth_value("c2", CAST(2 AS BIGINT))'
    windows = [
        ("count()", "1 preceding", "count(*)", opposite, after),
        ("count()", "0 preceding exclude ties", "count(*)", opposite, ties),
        ("first_value(note)", "1 preceding", 'last_value("c2")', opposite, after),
        ("last_value(note)", "1 preceding", 'first_value("c2")', opposite, after),
        ("nth_value(note, 2)", "1 preceding", nth, same, wide),
    ]
    windows = [
        (c, f"range between unbounded preceding and {e}", *w) for c, e, *w in windows
    ]
    windows += [
        ("first_value(note)", frame, 'first_value("c2")', same, frame.upper())
        for frame in (
            "range between unbounded preceding and current row",
            "range between unbounded preceding and 1 following",
            "range between 2 preceding and 1 preceding",
            "range between 1 following and unbounded following",
            "rows between unbounded preceding and 1 preceding",
            "groups between unbounded preceding and 1 preceding",
        )
    ]
    body = "table result:\n    from orders\n    select:\n" + "".join(
        f"        v{i} = {call} window(order by id {direction} {frame})\n"
        for i, (call, frame, *_) in enumerate(windows)
    )
    status, doc = emit(write(tmp_path / "p", body, narrowed(contract())), body)
    assert status == "VERIFIED", doc
    for _, frame, call, order, written in windows:
        sql = f'{call} OVER (ORDER BY "c0" {order} {written})'
        assert sql in doc["sql"], frame


@pytest.mark.parametrize("direct", [True, False])
def test_typed_values_need_no_physical_source(tmp_path: Path, direct: bool) -> None:
    body = (
        """query result:
    values(id: Int, ok: Bool, note: Text | None, cost: Float):
        1, True, "O'Reilly", -0.0
        2, False, None, 2.0
"""
        if direct
        else """query result:
    let seed:
        values(id: Int, ok: Bool, note: Text | None, cost: Float):
            1, True, "O'Reilly", -0.0
            2, False, None, 2.0
    from seed
    select id, ok, note, cost
"""
    )
    document = contract()
    document["sources"] = []
    root = write(tmp_path / "values", body, document, header="")
    status, doc = emit(root, body)
    assert status == "VERIFIED", doc
    assert "temp.main" not in doc["sql"]
    assert "'O''Reilly'" in doc["sql"]
    assert "CAST(NULL AS VARCHAR)" in doc["sql"]
    assert doc["request"]["contract"]["sources"] == []
    assert [(c["logical_type"]["name"], c["nullable"]) for c in doc["columns"]] == [
        ("Int", False),
        ("Bool", False),
        ("Text", True),
        ("Float", False),
    ]
    assert all(c["correspondence"]["source"] is None for c in doc["columns"])
    if direct:
        for i, column in enumerate(doc["columns"]):
            refs = column["correspondence"]
            field = {"kind": "values_column", "position": i}
            assert refs["projection"] == refs["values_column"] == field
            assert refs["field"] is refs["source_port"] is None
            assert refs["input_port"] == {"kind": "selected_plan", "position": 0}
            assert refs["sql_symbol"] == i
    document["environment"].append(statement("resource_limits", {"columns": 3}))
    root = write(tmp_path / "width", body, document, header="")
    status, doc = emit(root, body)
    assert status == "BLOCKED"
    assert blockers(doc) == [("PIE-B1007", "generated_structure_limit_exceeded")]


def test_nested_calendar_calls_past_the_limit_are_refused_at_once(
    tmp_path: Path,
) -> None:
    """Each of 30 calls filled the statement up to its limit again, for 3 to 15 s."""
    fields = (("id", "Int", False), ("day", "Date", False))
    months = "id"
    for _ in range(30):
        months = f"months_between(add_months(day, {months}), day)"
    body = f"query result:\n    from days\n    select v = {months}"
    header = 'shape Day:\n    id: Int\n    day: Date\n\nsource days: Day = duckdb.arrow("days")\n\n'
    root = write(
        tmp_path / "p", body + "\n", contract(source_entry("days", fields)), header
    )
    started = time.process_time()
    status, document = emit(root, body)
    assert time.process_time() - started < 1
    assert status == "BLOCKED"
    assert blockers(document) == [("PIE-B1007", "generated_structure_limit_exceeded")]


_BASE = "table base:\n    from orders\n    select id, amount, note, ok, price\n\n"
_TYPED_BASE = "table base:\n    from orders\n    select id, day, at, cost, big\n\n"

# A block that reads another query takes what one stage takes: lists with a
# None option, inclusive chains, like and literals typed by the Date,
# Timestamp or Decimal value beside them.
STAGED_FILTERS = {
    "like": (_BASE, 'note like "a!_%"', "(\"e2\" LIKE 'a!_%' ESCAPE '!')"),
    "like_that_escapes_nothing": (
        _BASE,
        'note like "%a_\\\\é%" or note not like "b%"',
        "((\"e2\" LIKE '%a_\\é%') OR (\"e2\" NOT LIKE 'b%'))",
    ),
    "not_in": (
        _BASE,
        "amount not in (1, 2, None)",
        '("e1" NOT IN (CAST(1 AS BIGINT), CAST(2 AS BIGINT), NULL))',
    ),
    "chain": (
        _BASE,
        "1 <= amount <= 5",
        '("e1" BETWEEN CAST(1 AS BIGINT) AND CAST(5 AS BIGINT))',
    ),
    "temporal": (
        _TYPED_BASE,
        'day >= "2024-01-01" and at in ("2024-01-01 10:00:00.5", "1000-01-01 00:00:00")',
        '(("e1" >= CAST(\'2024-01-01\' AS DATE)) AND ("e2" IN'
        " (CAST('2024-01-01 10:00:00.500000' AS TIMESTAMP),"
        " CAST('1000-01-01 00:00:00.000000' AS TIMESTAMP))))",
    ),
    "decimal": (
        _TYPED_BASE,
        "cost > 1_000.5 or 0 <= cost <= 99.99",
        '(("e3" > CAST(\'1000.5\' AS DECIMAL(5,1))) OR ("e3" BETWEEN'
        " CAST('0' AS DECIMAL(1,0)) AND CAST('99.99' AS DECIMAL(4,2))))",
    ),
}


@pytest.mark.parametrize("case", STAGED_FILTERS)
def test_a_staged_block_takes_the_one_stage_predicates(
    tmp_path: Path, case: str
) -> None:
    base, where, sql = STAGED_FILTERS[case]
    body = base + f"table result:\n    from base\n    where {where}\n    select id\n"
    typed = base == _TYPED_BASE
    root = (
        _typed(tmp_path / "p", body)
        if typed
        else write(tmp_path / "p", body, contract())
    )
    status, document = emit(root, body)
    assert status == "VERIFIED", document
    assert f'FROM "p0" AS "r" WHERE {sql}) SELECT "f10" AS "id"' in document["sql"]


def test_a_staged_block_writes_the_one_stage_calls_and_checked_arithmetic(
    tmp_path: Path,
) -> None:
    """Calls compose; a Float quotient fails where PostgreSQL's float8 `/`
    does; a Decimal operation has a cast only where DuckDB's own type differs
    from its proved shape."""
    body = _BASE + (
        "table result:\n    from base\n    select:\n        id\n"
        '        x = coalesce(substr(note, 1, 2), "")\n        n = len(upper(note))\n'
        "        f = Text(amount)\n        y = price / price\n"
        "        z = price if ok else None\n"
    )
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", document
    quotient = '("e4" / "e4")'
    assert document["sql"].endswith(
        ' SELECT "e0" AS "id", coalesce(substr("e2", CAST(1 AS BIGINT),'
        ' CAST(2 AS BIGINT)), \'\') AS "x", length(upper("e2")) AS "n",'
        ' CAST("e1" AS VARCHAR) AS "f", CASE WHEN "e4" = 0 AND "e4" IS NOT NULL'
        " THEN error('Pietto Float division by zero: a divisor was 0; test it"
        f" first, as in y / z if z != 0.0 else None') WHEN isinf({quotient})"
        " THEN error('Pietto Float overflow: the result is outside binary64')"
        f' WHEN {quotient} = 0 AND "e4" <> 0 THEN error(\'Pietto Float underflow:'
        " a quotient of a non-zero Float value rounded to 0; use Int or scale the"
        f' values\') ELSE {quotient} END AS "y", CASE WHEN "e3" THEN "e4" ELSE'
        ' NULL END AS "z" FROM "p0" AS "r"'
    )
    assert [c["nullable"] for c in document["columns"]] == [
        False,
        False,
        True,
        False,
        False,
        True,
    ]
    body = _TYPED_BASE + (
        "table result:\n    from base\n    select:\n        id\n"
        "        t = cost * 2 - cost\n        u = -cost\n        r = round(cost, -1)\n"
    )
    status, document = emit(_typed(tmp_path / "typed", body), body)
    assert status == "VERIFIED", document
    assert document["sql"].endswith(
        ' SELECT "e0" AS "id", (("e3" * CAST(CAST(2 AS BIGINT) AS DECIMAL(1,0)))'
        ' - "e3") AS "t",'
        ' -("e3") AS "u", CAST(round("e3", CAST(-(CAST(1 AS BIGINT)) AS INTEGER))'
        ' AS DECIMAL(11,0)) AS "r" FROM "p0" AS "r"'
    )
    shapes = [c["logical_type"]["parameters"] for c in document["columns"][1:]]
    assert shapes == [
        {"precision": 14, "scale": 2},
        {"precision": 12, "scale": 2},
        {"precision": 11, "scale": 0},
    ]


@pytest.mark.parametrize(
    ("dividend", "operator", "divisor"),
    [
        ("cost", "/", "big"),
        ("cost", "%", "big"),
        ("cost", "/", "id"),
        ("Float(cost)", "/", "Float(big)"),
        ("Float(cost)", "/", "id"),
    ],
)
def test_a_quotient_by_nullif_reads_its_divisor_as_often_as_any_other(
    tmp_path: Path, dividend: str, operator: str, divisor: str
) -> None:
    """DuckDB reads `b` twice in `nullif(b, 0)`: the test of `b` that would fail the statement
    gives NULL instead, and so four such quotients inside one another cost what plain ones do."""

    def sql(name: str, value: str) -> str:
        body = _TYPED_BASE + (
            "table result:\n    from base\n    select:\n        id\n"
            f"        x = {value}\n"
        )
        status, document = emit(_typed(tmp_path / name, body), body)
        assert status == "VERIFIED", document
        return str(document["sql"])

    plain = sql("plain", f"{dividend} {operator} {divisor}")
    fails = r"THEN error\('Pietto {} division by zero: [^']*'\)"
    exact = r"CASE WHEN \S+ IS NOT NULL AND (\S+) = 0 " + fails.format("Decimal")
    expected, decimals = re.subn(
        exact + " ELSE (.*?) END", r"CASE WHEN \1 <> 0 THEN \2 ELSE NULL END", plain
    )
    real = r" = 0 AND (?:CAST\()?\S+(?: AS DOUBLE\))? IS NOT NULL "
    expected, floats = re.subn(real + fails.format("Float"), " = 0 THEN NULL", expected)
    assert (decimals, floats) in ((1, 0), (0, 1)), plain
    nullif = f"{dividend} {operator} nullif({divisor}, 0)"
    assert sql("nullif", nullif) == expected
    # A divisor of a divisor.
    deep = [
        sql(name, f"{dividend} {operator} {inner}")
        for name, inner in (
            ("deep", f"({dividend} {operator} {divisor})"),
            ("deep_nullif", f"nullif({nullif}, 0)"),
        )
    ]
    assert "nullif(" not in deep[1]
    assert len(deep[1]) < len(deep[0])


def test_a_decimal_sum_of_a_computed_value_has_19_more_digits(
    tmp_path: Path,
) -> None:
    body = (
        "table result:\n    from orders\n    group by day\n    select:\n"
        "        day\n        total = sum(cost + cost)\n"
    )
    status, document = emit(_typed(tmp_path / "p", body), body)
    assert status == "VERIFIED", document
    assert (
        'coalesce(CAST(sum(("c3" + "c3")) AS DECIMAL(32,2)), CAST(0 AS DECIMAL(32,2))) AS "f'
        in document["sql"]
    )
    assert document["columns"][1]["logical_type"]["parameters"] == {
        "precision": 32,
        "scale": 2,
    }


def _site(root: Path, text: str) -> tuple[int, int]:
    """The line and column of the first `text` in the module."""
    for number, line in enumerate((root / "main.pietto").read_text().splitlines(), 1):
        if text in line:
            return number, line.index(text) + 1
    raise AssertionError(text)


# A refused node of a staged block is named at its own site, alone: the
# one-stage rules would blame the stages around it.
STAGED_REFUSALS = {
    "invalid_date": (
        'where day >= "2024-2-29"\n    select id',
        ("PIE-B1003", "filter_predicate_not_admitted"),
        'day >= "2024-2-29"',
    ),
    "too_fine_product": (
        "select id, x = abs(big * big * big * big)",
        ("PIE-B1002", "decimal_scale_limit_exceeded"),
        "big * big * big * big",
    ),
    "nul_text": (
        'where Text(id) == "a\x00b"\n    select id',
        ("PIE-B1003", "text_literal_nul_not_admitted"),
        '"a\x00b"',
    ),
}


@pytest.mark.parametrize("case", STAGED_REFUSALS)
def test_a_refused_staged_node_is_named_at_its_own_site(
    tmp_path: Path, case: str
) -> None:
    clauses, blocker, text = STAGED_REFUSALS[case]
    body = _TYPED_BASE + f"table result:\n    from base\n    {clauses}\n"
    root = _typed(tmp_path / "p", body)
    status, document = emit(root, body)
    assert (status, blockers(document)) == ("BLOCKED", [blocker])
    location = document["blockers"][0]["location"]
    assert (location["line"], location["column"]) == _site(root, text)


@pytest.mark.parametrize(
    ("body", "detail"),
    [
        (
            "    left join customers on orders.amount == customers.id and orders.ok\n"
            '    select:\n        id = orders.id\n        n = len("abc")\n',
            "select_expression_not_admitted",
        ),
        (
            "    left join customers on orders.amount == customers.id and orders.ok\n"
            "    select:\n        id = orders.id\n        n = orders.price % 1.5\n",
            "select_expression_not_admitted",
        ),
        (
            "    where any(c.id == orders.amount for c in customers)\n    select id\n"
            '    order by id > len("abc"), id\n',
            "order_key_not_admitted",
        ),
    ],
)
def test_a_refusal_names_the_clause_that_no_stage_takes(
    tmp_path: Path, body: str, detail: str
) -> None:
    """Not the JOIN or the filter that one stage alone refuses and more stages write."""
    status, emitted = _joined(tmp_path, f"table result:\n    from orders\n{body}")
    assert (status, blockers(emitted)) == ("BLOCKED", [("PIE-B1003", detail)])


@pytest.mark.parametrize(
    ("function", "renamed", "computed"),
    (("sum", (31, 2), (32, 2)), ("avg", (22, 12), (23, 12))),
)
def test_a_decimal_total_reads_a_value_that_an_earlier_block_computes(
    tmp_path: Path, function: str, renamed: tuple[int, int], computed: tuple[int, int]
) -> None:
    body = (
        "table result:\n    from orders\n    let c = cost\n    group by day\n"
        f"    select day, total = {function}(c)\n"
    )
    for name, value, pair in (
        ("renamed", "cost", renamed),
        ("computed", "cost + cost", computed),
    ):
        text = body.replace("let c = cost", f"let c = {value}")
        status, document = emit(_typed(tmp_path / name, text), text)
        assert status == "VERIFIED", document
        assert document["columns"][1]["logical_type"]["parameters"] == {
            "precision": pair[0],
            "scale": pair[1],
        }


def test_staged_sources_filters_and_structure_limits(tmp_path: Path) -> None:
    body = """table result:
    from orders
    where ok
    select:
        id
        rn = row_number() window(order by amount + 1, id)
    qualify:
        rn <= 2
    order by id
"""
    status, emitted = emit(write(tmp_path / "safe", body, narrowed(contract())), body)
    assert status == "VERIFIED", emitted
    assert emitted["sql"].count(" WHERE ") == 2
    assert " + CAST(1 AS BIGINT)" in emitted["sql"]
    nodes = len(emitted["ranges"])
    for key, value, expected in (
        ("nodes", nodes, "VERIFIED"),
        ("nodes", nodes - 1, "BLOCKED"),
        ("columns", 5, "BLOCKED"),
    ):
        document = narrowed(contract())
        document["environment"].append(statement("resource_limits", {key: value}))
        root = write(tmp_path / f"{key}-{value}", body, document)
        status, emitted = emit(root, body)
        assert status == expected
        if expected == "BLOCKED":
            assert blockers(emitted) == [
                ("PIE-B1007", "generated_structure_limit_exceeded")
            ]
    status, emitted = emit(write(tmp_path / "wide", body, contract()), body)
    assert status == "VERIFIED", emitted
    assert 'CAST(CAST("c1" AS HUGEINT) + CAST(1 AS BIGINT) AS BIGINT)' in emitted["sql"]
    missing = narrowed(contract())
    missing["environment"] = [
        item for item in missing["environment"] if item["key"] != "operator_environment"
    ]
    status, emitted = emit(write(tmp_path / "missing", body, missing), body)
    assert blockers(emitted) == [("PIE-B1004", "operator_environment_premise_missing")]


def test_any_without_a_join_reads_the_bound_inner_and_outer_columns(
    tmp_path: Path,
) -> None:
    body = f"table result:\n    from orders\n    where {_ANY}\n    select id\n"
    status, emitted = _joined(tmp_path, body)
    assert status == "VERIFIED", emitted
    assert 'EXISTS (SELECT 1 FROM temp.main."pietto_arrow_1"' in emitted["sql"]
    assert '"u0"."c5" = "r"."c1"' in emitted["sql"]


def test_joined_string_agg_preserves_order_keys_on_the_staged_route(
    tmp_path: Path,
) -> None:
    body = """table result:
    from orders
    left join customers on orders.amount == customers.id
    select words = string_agg(orders.note, "|", order by customers.name desc, orders.id)
"""
    status, doc = _joined(tmp_path / "flat", body)
    assert status == "VERIFIED", doc
    words = (
        """string_agg("j10", '|' ORDER BY "j14" DESC NULLS LAST, "j8" ASC NULLS LAST)"""
    )
    assert words in doc["sql"]

    staged = body.replace("table result:", "table labels:")
    staged += """
table result:
    from labels
    select words
"""
    status, doc = _joined(tmp_path / "staged", staged)
    assert status == "VERIFIED", doc
    assert words in doc["sql"]


def test_staged_origins_are_independent_of_the_result_domain(tmp_path: Path) -> None:
    body = """table projected:
    from orders
    select amount, id
table result:
    from projected
    where any(other.id == projected.id for other in orders)
    select:
        total = sum(amount)
        n = count(id)
        mean = avg(amount)
        low = min(amount)
        rows_seen = count()
"""
    status, doc = emit(write(tmp_path / "p", body, narrowed(contract())), body)
    assert status == "VERIFIED", doc
    sql = doc["sql"]
    assert [
        r["subject"]
        for r in doc["ranges"]
        if "pietto_arrow" in sql[r["start"] : r["end"]]
    ] == [{"kind": "definition", "position": 0}] * 2
    total, n, mean, low, rows_seen = doc["columns"]
    for column, ordinal in ((total, 1), (n, 0), (mean, 1), (low, 1)):
        origin = column["correspondence"]
        assert origin["source"]["name"] == "orders"
        assert origin["field"] == ordinal
        assert origin["source_port"] == {"kind": "source_port", "position": ordinal}
    assert rows_seen["correspondence"]["source_port"] is None
    assert total["representation"]["domain"]["max"] == str(2**63 - 1)
    assert n["representation"]["domain"]["min"] == "0"
    assert mean["representation"]["storage"]["kind"] == "arrow_float64"
    assert low["representation"]["domain"]["max"] == "1000"

    window = """table result:
    from orders
    select:
        previous = lag(amount, 1, 5000) window(order by id)
        lowest = min(amount) window(order by id)
        avg_amount = avg(amount) window(order by id)
        position = row_number() window(order by id)
"""
    status, doc = emit(write(tmp_path / "w", window, narrowed(contract())), window)
    assert status == "VERIFIED", doc
    previous, lowest, average, position = doc["columns"]
    amount_port = total["correspondence"]["source_port"]
    for column in (previous, lowest, average):
        assert column["correspondence"]["source_port"] == amount_port
    assert position["correspondence"]["source_port"] is None
    assert int(previous["representation"]["domain"]["max"]) >= 5000
    assert lowest["representation"]["domain"] == low["representation"]["domain"]
    assert average["representation"]["storage"]["kind"] == "arrow_float64"


def test_a_window_default_meets_a_computed_int(tmp_path: Path) -> None:
    """`lag` and `lead` with a default over a computed column, whose type is known and
    whose nullability is not, may be null only where the column or the default is."""
    cases = (
        ("id + 1", "lag(v, 1, 0)", False),
        ("id + 1", "lag(v, 0)", False),
        ("id + 1", "lag(v)", True),
        ("len(note) + 1", "lag(v, 1, 0)", True),
        ("len(note) + 1", "lead(id, 2, v)", True),
    )
    for number, (value, call, nullable) in enumerate(cases):
        body = (
            f"table base:\n    from orders\n    select id, v = {value}\n\n"
            "table result:\n    from base\n    select:\n        id\n"
            f"        w = {call} window(order by id)\n"
        )
        status, doc = emit(write(tmp_path / str(number), body, contract()), body)
        assert status == "VERIFIED", (value, call, doc)
        assert doc["columns"][1]["nullable"] is nullable, (value, call)
    # A later query reads the result of a relation that also has a QUALIFY.
    body = (
        "table base:\n    from orders\n    select id, v = id + 1\n\n"
        "table ranked:\n    from base\n    select:\n        id\n"
        "        w = lag(v, 1, 0) window(order by id)\n    qualify w > 1\n\n"
        "table result:\n    from ranked\n    select id, w\n"
    )
    status, doc = emit(write(tmp_path / "qualify", body, contract()), body)
    assert status == "VERIFIED", doc
    assert doc["columns"][1]["nullable"] is False


def _clamped(steps: int, condition: str, end: str = "    select id\n") -> str:
    """Queries that each read the value of the one before three times."""
    clamp = "0 if amount < 0 else 100 if amount > 100 else amount"
    chain = "".join(
        f"table s{n}:\n    from s{n - 1}\n    select id, amount = {clamp}\n\n"
        for n in range(1, steps + 1)
    )
    first = "table s0:\n    from orders\n    select id, amount\n\n"
    return f"{first}{chain}table result:\n    from s{steps}\n{condition}{end}"


_PARENT = "    let parent = orders\n    {0} join parent on parent.id == {1}\n"
_TOTAL = "    select n = sum(amount)\n"


def _totalled(steps: int, end: str = _TOTAL, joined: bool = True) -> str:
    """`_clamped`, over a JOIN where `joined`, with an aggregate as its `end`."""
    chain = _clamped(steps, "", end)
    first = _PARENT.format("left", "orders.id")
    first += "    select id = orders.id, amount = orders.amount\n"
    return chain.replace("    select id, amount\n", first, 1) if joined else chain


_GROUPED = "    group by amount\n    select amount, n = count()\n"


def _compared(steps: int, on: str, kind: str = "inner", end: str = "") -> str:
    """`_clamped`, then a JOIN of `orders` with its last query."""
    join = f"    from orders\n    {kind} join s{steps} on {on}\n{end}"
    chain = _clamped(steps, "", "    select id = orders.id\n")
    return chain.replace(f"    from s{steps}\n", join)


def _any_of(steps: int, test: str) -> str:
    """`_clamped`, then a value of `orders` that asks for a row of its last query."""
    end = f"    select id, found = any({test} for b in s{steps})\n"
    return _clamped(steps, "", end).replace(f"    from s{steps}\n", "    from orders\n")


def _collected(steps: int, end: str, where: str = "s{0}.id == orders.id") -> str:
    """`_clamped`, then the list of the rows of its last query for each row of `orders`."""
    own = f"    let own:\n        capture orders\n        from s{steps}\n"
    own += f"        where {where.format(steps)}\n{end}    from orders\n"
    chain = _clamped(steps, "", "    select id, listed = collect own\n")
    return chain.replace(
        f"    from s{steps}\n    select id, listed", f"{own}    select id, listed"
    )


_TOP = "table top:\n    from orders\n"
_FROM_TOP = "    limit 2\n\ntable result:\n    from top\n    select id\n"
# Staged statements whose CTE fences and columns follow their reads: a stage
# read once is inlined, one read twice is fenced, as is a JOIN stage over it
# on either side, and a stage selects only what a later stage reads, but for
# DISTINCT, an ordering by position and a set other than UNION ALL. A stage is
# fenced too where a condition over it, or an aggregate above a JOIN, would write
# more than 100 columns, and VALUES where DuckDB would lose a parameter over them. `emit`
# checks every staged statement against these rules (`fenced_ctes`); here
# each also has its count of fences.
_SEEDED = (
    "query result(p: Text):\n    let seed:\n        values(a: Text, b: Int):\n"
    '            "a", 1\n            "b", 2\n    from seed\n    where seed.a >= p\n'
    "    select seed.a, n = count() window(partition by seed.a)\n"
)
STAGED_FENCES = {
    "values_below_a_window": (_SEEDED, 1),
    "values_without_a_parameter": (
        _SEEDED.replace("(p: Text)", "").replace(">= p", '>= "a"'),
        0,
    ),
    "values_below_a_running_window": (
        _SEEDED.replace("by seed.a)", "by seed.a order by seed.b)"),
        0,
    ),
    # The statement does not read the table of a field that nothing reads.
    "values_beside_an_unread_table": (
        _SEEDED.replace(
            "    from seed\n",
            "    let own:\n        from seed\n        select a, b, n = scalar total.n\n    from own\n",
        ).replace("seed.a", "own.a")
        + "\ntable total:\n    from orders\n    select n = count()\n",
        1,
    ),
    "values_beside_a_table": (
        _SEEDED.replace(
            "    where",
            "    inner join orders on orders.note == seed.a\n    where",
        ),
        0,
    ),
    "read_once": (
        "table result:\n    from orders\n    let q = price + price\n    select id, q\n",
        0,
    ),
    "read_twice": (_BASE + "table result:\n    union all base, base\n", 1),
    "shared_ranked_stage": (RANKED_JOINS, 4),
    "shared_on_the_left": (RANKED_FIRST, 4),
    "unread_fields": (
        _BASE + "table result:\n    from base\n    where ok\n    select id\n",
        0,
    ),
    "no_field_read": (
        _BASE + "table result:\n    from base\n    select n = count()\n",
        0,
    ),
    "distinct": (
        "table kinds:\n    from orders\n    select distinct ok, note\n\n"
        "table result:\n    from kinds\n    select n = count()\n",
        0,
    ),
    "union_all_read_once": (
        _BASE + "table twice:\n    union all base, base\n\n"
        "table result:\n    from twice\n    select id\n",
        1,
    ),
    "deep_filter": (_clamped(5, "    where amount > 1\n"), 1),
    "deep_filters": (
        _clamped(5, "    where amount > 1\n").replace(
            "    from s4\n", "    from s4\n    where amount < 9\n"
        ),
        1,
    ),
    "shallow_filter": (_clamped(4, "    where amount > 1\n"), 0),
    "deep_order_beside_a_filter": (
        _clamped(
            5,
            "    where id > 2\n",
            "    select id, amount\n    order by amount, id\n",
        ),
        0,
    ),
    "deep_without_a_filter": (_clamped(9, ""), 0),
    "deep_having_of_a_key": (
        _clamped(5, "", _GROUPED + "    having amount > 1\n"),
        1,
    ),
    "deep_filter_of_a_key": (
        _clamped(5, "", _GROUPED).replace("table result:", "table groups:")
        + "\ntable result:\n    from groups\n    where amount > 1\n    select n\n",
        1,
    ),
    "deep_having_of_a_key_above_a_join": (
        _clamped(
            5,
            _PARENT.format("inner", "s5.id"),
            "    group by s5.amount\n    select amount = s5.amount, n = count()\n"
            "    having amount > 1\n",
        ),
        1,
    ),
    "deep_having_of_a_total": (
        _clamped(
            9,
            "",
            "    group by id\n    select id, most = max(amount)\n    having most > 1\n",
        ),
        0,
    ),
    "deep_filter_of_a_union": (
        _clamped(5, "")
        .replace(
            "table result:\n    from s5\n", "table both:\n    union all s5, plain\n"
        )
        .replace(
            "    select id\n",
            "\ntable plain:\n    from orders\n    select id, amount\n",
        )
        + "\ntable result:\n    from both\n    where amount > 1\n    select id\n",
        1,
    ),
    "deep_key_of_a_join_without_a_filter": (
        _compared(9, "orders.id == s9.amount"),
        0,
    ),
    "deep_key_that_a_filter_pins": (
        _compared(5, "orders.id == s5.amount", end="    where orders.id == 7\n"),
        1,
    ),
    "deep_test_in_a_join": (
        _compared(5, "orders.id == s5.id and s5.amount > 3", "left"),
        1,
    ),
    "deep_key_beside_a_filtered_input": (
        _compared(5, "orders.id == s5.amount")
        .replace("    from orders\n    inner", "    from few\n    inner")
        .replace(" on orders.id", " on few.id")
        .replace("id = orders.id\n", "id = few.id\n")
        + "\ntable few:\n    from orders\n    where id == 7\n    select id\n",
        1,
    ),
    "deep_fields_of_one_side_in_a_join": (
        _compared(5, "orders.id == s5.id and s5.amount == s5.id"),
        1,
    ),
    "deep_test_of_each_side_in_a_join": (
        _compared(5, "orders.id == s5.id and s5.amount > 3 and orders.id < 9"),
        1,
    ),
    "deep_test_of_none_in_a_join": (
        _compared(
            5, "orders.id == s5.id and s5.amount is not None and orders.id is not None"
        ),
        1,
    ),
    "shallow_key_that_a_filter_pins": (
        _compared(4, "orders.id == s4.amount", end="    where orders.id == 7\n"),
        0,
    ),
    "deep_value_above_a_join": (_compared(9, "orders.id == s9.id"), 0),
    "deep_test_in_an_any": (_any_of(5, "b.id == orders.id and b.amount > 3"), 1),
    "deep_key_of_an_any": (_any_of(5, "b.amount == orders.id"), 1),
    "deep_key_beside_an_any": (
        _clamped(
            5,
            "",
            "    select id, found = any(o.id == s5.amount and o.amount > 3 for o in orders)\n",
        ),
        0,
    ),
    "shallow_key_of_an_any": (_any_of(4, "b.amount == orders.id"), 0),
    "deep_key_of_a_collected_list": (
        _collected(
            5, "        select id\n        order by id\n", "s{0}.amount == orders.id"
        ),
        1,
    ),
    "deep_order_of_a_collected_list": (
        _collected(5, "        select id\n        order by s5.amount, id\n"),
        0,
    ),
    "deep_order_of_a_limited_list": (
        _collected(
            5, "        select id\n        order by s5.amount, id\n        limit 3\n"
        ),
        0,
    ),
    "deep_fields_of_a_collected_list": (
        _collected(5, "        select id, amount\n        order by id\n"),
        0,
    ),
    "deep_order_of_a_list_above_an_any": (
        _collected(5, "        select id\n        order by s5.amount, id\n").replace(
            "    from orders\n    select id, amount\n",
            "    from orders\n    let twice = any(o.id == orders.id for o in orders)\n"
            "    select id, amount = amount if twice else 0\n",
            1,
        ),
        1,
    ),
    "deep_member_of_an_in": (
        _clamped(5, "", "    select id, found = id in own\n").replace(
            "    from s5\n",
            "    let own:\n        from s5\n        select amount\n    from orders\n",
        ),
        1,
    ),
    "deep_total_above_a_join": (_totalled(9), 1),
    "deep_group_above_a_join": (
        _totalled(5, "    group by amount\n    select amount, n = count()\n"),
        1,
    ),
    "deep_key_of_a_join_above_a_join": (
        _totalled(
            5,
            _PARENT.format("inner", "s5.amount")
            + "    group by parent.id\n    select id = parent.id, n = count()\n",
        ),
        1,
    ),
    "shallow_total_above_a_join": (_totalled(4), 0),
    "deep_order_below_a_total": (
        _totalled(5, "    select id\n    order by amount, id\n    limit 5\n").replace(
            "table result:", "table first:"
        )
        + "\ntable result:\n    from first\n    select n = sum(id)\n",
        0,
    ),
    "deep_total_without_a_join": (_totalled(9, joined=False), 0),
    "deep_total_below_a_join": (
        _totalled(
            9,
            _PARENT.format("left", "s9.id") + "    select n = sum(s9.amount)\n",
            joined=False,
        ),
        0,
    ),
    "deep_total_above_a_union": (
        _totalled(9, joined=False)
        .replace(
            "    select id, amount\n\n",
            "    select id, amount\n\ntable both:\n    union all s0, orders_too\n\n"
            "table orders_too:\n    from orders\n    select id, amount\n\n",
            1,
        )
        .replace("    from s0\n", "    from both\n"),
        0,
    ),
    "union_distinct": (set_read_in_part("union distinct"), 0),
    "except_all": (set_read_in_part("except all"), 0),
    "intersect_all": (set_read_in_part("intersect all"), 0),
    "ordered_by_fields": (
        _TOP
        + "    select id, amount, note\n    order by amount desc, id\n"
        + _FROM_TOP,
        0,
    ),
    "ordered_by_position": (
        _TOP + "    select id, k = id * 2\n    order by k desc, id\n" + _FROM_TOP,
        0,
    ),
    "ordered_by_renamed_int": (
        _TOP + "    select id, k = amount\n    order by k desc, id\n" + _FROM_TOP,
        0,
    ),
}


@pytest.mark.parametrize("case", STAGED_FENCES)
def test_staged_fences_and_columns_follow_the_reads(tmp_path: Path, case: str) -> None:
    body, fenced = STAGED_FENCES[case]
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", document
    fences = fenced_ctes(document)
    assert fences and sum(fences.values()) == fenced, document["sql"]
    sql = document["sql"]
    if case == "unread_fields":
        # base selects id and ok, the two fields that the next stage reads.
        assert [f'"c{k}"' in sql for k in range(5)] == [True, False, False, True, False]
    if case == "no_field_read":
        # A stage without a read column has its rows alone.
        assert '"p0" AS (SELECT TRUE AS "row" FROM temp.main."pietto_arrow_0" AS' in sql
        assert '"c' not in sql
    if case == "distinct":
        assert 'DISTINCT "c3" AS "e' in sql and '"c2" AS "e' in sql
    if case == "union_all_read_once":
        # base and the UNION ALL select only id, the field that the next stage reads.
        assert '"p0" AS MATERIALIZED (SELECT "c0" AS "e0" FROM ' in sql
        assert ' UNION ALL SELECT "e0" AS "e' in sql and sql.count(' AS "e') == 3
    if case in ("union_distinct", "except_all", "intersect_all"):
        # The set compares id and amount, which no later stage reads: it keeps them.
        assert (
            '"s0" AS (SELECT "e0" AS "e4", "e1" AS "e5" FROM "p0"'
            f' {case.replace("_", " ").upper()} SELECT "e2" AS "e4", "e3" AS "e5"'
            ' FROM "p1")'
        ) in sql
    if case == "ordered_by_fields":
        # The ordering reads the input's fields, so the stage keeps only id.
        assert '"p0" AS (SELECT "c0" AS "e0" FROM ' in sql
        assert (
            ' ORDER BY "r"."c1" DESC NULLS LAST, "r"."c0" ASC NULLS LAST LIMIT 2)'
            in sql
        )
    if case in ("ordered_by_position", "ordered_by_renamed_int"):
        # ORDER BY 2 names k, which no later stage reads: the stage keeps it.
        assert ' AS "e1" FROM ' in sql
        assert ' ORDER BY 2 DESC NULLS LAST, "r"."c0" ASC NULLS LAST LIMIT 2)' in sql


def test_a_test_beside_long_decimal_conditionals_fills_the_statement(
    tmp_path: Path,
) -> None:
    """Whether such a conditional can fail is asked of a second copy of its SQL, which is no
    part of the statement: it takes them until the next one would pass the limit."""
    long = "big"
    for _ in range(6):
        long = f"max({long}, cost)"

    def parts(count: int) -> int:
        tests = " or ".join(f"{long} > {n}" for n in range(count))
        body = f"table result:\n    from orders\n    select ok = id > 0 and ({tests})\n"
        document = contract(source_entry(fields=TYPED_FIELDS))
        root = write(tmp_path / str(count), body, document, TYPED_HEADER)
        status, document = emit(root, body)
        return len(document["ranges"]) if status == "VERIFIED" else 0

    one = parts(3) - parts(2)
    most = 32768 // one
    held = parts(most) or parts(most - 1)
    assert held + one > 32768 - 64


def test_the_tests_of_a_value_inside_clamps_are_asked_once(tmp_path: Path) -> None:
    """Each `max` and `min` writes the value up to four times, below the same test."""
    count = 20
    lets = "".join(f"    let v{n} = {n + 1} / amount\n" for n in range(count))
    items = "".join(
        f"        x{n} = max(1, min(max(0, min(v{n} if amount != 0 else 0, 100)), 50))\n"
        for n in range(count)
    )
    body = f"table result:\n    from orders\n{lets}    select:\n        id\n{items}"
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", document
    guarded = r'CASE WHEN \("\w+" <> CAST\(0 AS BIGINT\)\) THEN \(CAST\('
    assert len(re.findall(guarded, document["sql"])) == count, document["sql"][:900]
    assert " THEN TRUE END" not in document["sql"]


def test_values_that_would_lose_a_parameter_are_no_inlined_stage(
    tmp_path: Path,
) -> None:
    """The reader of the stages refuses the same statement with its VALUES inlined."""
    _, document = emit(write(tmp_path / "p", _SEEDED, contract()), _SEEDED)
    fence = " AS MATERIALIZED ("
    at, less = document["sql"].index(fence), len(fence) - len(" AS (")
    document["sql"] = document["sql"].replace(fence, " AS (")
    for part in document["ranges"]:
        for end in ("start", "end"):
            part[end] -= less if part[end] > at else 0
    with pytest.raises(AssertionError, match="v0"):
        fenced_ctes(document)


@pytest.mark.parametrize("value", ["len(note)", "amount * id", "1 + amount", "note"])
def test_a_stage_orders_by_a_computed_value_of_its_own_select(
    tmp_path: Path, value: str
) -> None:
    body = _TOP + f"    select id, k = {value}\n    order by k, id\n" + _FROM_TOP
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", document
    # ORDER BY 2 names k, which no later stage reads: the stage keeps it.
    assert ' AS "e1" FROM ' in document["sql"]
    order = ' ORDER BY 2 ASC NULLS LAST, "r"."c0" ASC NULLS LAST LIMIT 2)'
    assert order in document["sql"]


@pytest.mark.parametrize(
    ("value", "computed"),
    [
        ("len(note)", True),
        ("amount * id", True),
        ("1 + amount", True),
        ("count() + 1", True),
        ("note", False),
        ("amount", False),
        ("sum(amount)", False),
    ],
)
def test_a_grouped_stage_that_orders_by_a_computed_output_keeps_its_column(
    tmp_path: Path, value: str, computed: bool
) -> None:
    body = (
        _TOP + "    group by id, amount, note\n    select:\n        id\n"
        f"        n = count()\n        k = {value}\n    order by k, id\n" + _FROM_TOP
    )
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", document
    # The next stage reads only id; an ordering by position keeps k too, and never n.
    sql = document["sql"]
    assert sql.count(' AS "e') == (2 if computed else 1), sql
    assert (" ORDER BY 2 ASC NULLS LAST, " in sql) is computed


@pytest.mark.parametrize(
    ("predicate", "operator"),
    [
        ("-amount > 3", "-"),
        ("3 < amount + 1", "+"),
        ("amount - 1 <= 3", "-"),
        ("amount * 2 >= 3", "*"),
    ],
)
def test_checked_int_filter_and_order_preserve_intermediate_bounds(
    tmp_path: Path, predicate: str, operator: str
) -> None:
    body = (
        f"query result:\n    from orders\n    where {predicate}\n"
        "    select id, amount\n    order by -amount desc, id\n"
    )
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", document
    where, order = document["sql"].split(" ORDER BY ")
    check = where.split(" WHERE ")[1]
    assert "AS HUGEINT" in check and operator in check and "AS BIGINT)" in check
    assert order == (
        'CAST(-(CAST("r"."f6" AS HUGEINT)) AS BIGINT) DESC NULLS LAST, '
        '"r"."f5" ASC NULLS LAST'
    )
    assert [c["label"] for c in document["columns"]] == ["id", "amount"]


def test_integer_alias_order_reuses_the_typed_duckdb_output(tmp_path: Path) -> None:
    body = (
        "query result:\n    from orders\n    select id, fee = amount + 1\n"
        "    order by fee, id\n"
    )
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", document
    assert document["sql"].count(" + ") == 1
    assert document["sql"].endswith(
        ' ORDER BY 2 ASC NULLS LAST, "pietto_arrow_0"."c0" ASC NULLS LAST'
    )


# An order by a select name sends a single query to stages, but one stage keeps
# the query it writes when the stages need a later form, such as like or upper.
ALIAS_ORDERS = {
    "like_and_upper": ("", ""),
    "like_upper_and_now": (
        "\n        t = now()",
        ', make_timestamp(epoch_us(now())) AS "t"',
    ),
}


@pytest.mark.parametrize("case", ALIAS_ORDERS)
def test_an_order_by_a_select_name_keeps_the_one_stage_sql(
    tmp_path: Path, case: str
) -> None:
    item, column = ALIAS_ORDERS[case]
    body = (
        'table result:\n    from orders\n    where note like "a%"\n    select:\n'
        f"        id\n        n = amount\n        u = upper(note){item}\n"
        "    order by n\n"
    )
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", document
    assert document["sql"] == (
        f'SELECT "c0" AS "id", "c1" AS "n", upper("c2") AS "u"{column} FROM'
        """ temp.main."pietto_arrow_0" WHERE ("c2" LIKE 'a%')"""
        ' ORDER BY "pietto_arrow_0"."c1" ASC NULLS LAST'
    )


def test_a_nested_order_key_emits_what_a_let_of_it_emits(tmp_path: Path) -> None:
    head = "query result:\n    from orders\n"
    texts = []
    for name, body in {
        "key": f"{head}    select id\n    order by amount * 2 + 1, id\n",
        "let": f"{head}    let k = amount * 2 + 1\n    select id\n    order by k, id\n",
    }.items():
        status, document = emit(write(tmp_path / name, body, contract()), body)
        assert status == "VERIFIED", document
        assert [c["label"] for c in document["columns"]] == ["id"]
        texts.append(document["sql"])
    order = texts[0].split(" ORDER BY ")[1]
    computed, key_place = order.removesuffix(', "r"."c0" ASC NULLS LAST').split(" ASC ")
    assert key_place == "NULLS LAST"
    assert computed.count('"r".') == computed.count('"c')
    unqualified = computed.replace('"r".', "")
    assert f'{unqualified} AS "f' in texts[1]


KEYED_QUERIES = {
    "one": "query result:\n    from orders\n",
    "join": "query result:\n    from orders\n"
    "    left join customers on orders.id == customers.id\n",
    "parameter": "query result(least: Int):\n    from orders\n"
    "    where orders.amount > least\n",
    "join_and_parameter": "query result(least: Int):\n    from orders\n"
    "    inner join customers on orders.id == customers.id\n"
    "    where orders.amount > least\n",
}


@pytest.mark.parametrize("query", KEYED_QUERIES)
@pytest.mark.parametrize(
    ("value", "admitted"),
    [
        ("orders.amount + orders.id", True),
        ("orders.price * 2.0", True),
        ("lower(orders.note)", True),
        ("orders.amount > 3", True),
        ("least - orders.amount", True),
        ("1 if orders.ok else least", True),
        ("orders.price % 1.5", False),
    ],
)
def test_an_order_key_takes_what_a_select_item_takes(
    tmp_path: Path, query: str, value: str, admitted: bool
) -> None:
    """The name of an output, and an expression that repeats an item, read the
    item's position; any other key is written as an item is, with its fields
    qualified, as an output may have a column's name."""
    if "least" in value and "least" not in KEYED_QUERIES[query]:
        value = value.replace("least", "4")
    item = f"    select:\n        id = orders.id\n        c1 = {value}\n"
    emitted = {}
    for name, tail in {
        "item": item + "    order by orders.id\n",
        "name": item + "    order by c1 desc, orders.id\n",
        "repeat": item + f"    order by {value} desc, orders.id\n",
        "hidden": f"    select id = orders.id\n    order by {value} desc, orders.id\n",
    }.items():
        emitted[name] = _joined(tmp_path / name, KEYED_QUERIES[query] + tail)
    if not admitted:
        assert [blockers(document) for _, document in emitted.values()] == [
            [("PIE-B1003", "select_expression_not_admitted")],
            [("PIE-B1003", "select_expression_not_admitted")],
            [("PIE-B1003", "select_expression_not_admitted")],
            [("PIE-B1003", "order_key_not_admitted")],
        ]
        return
    assert {status for status, _ in emitted.values()} == {"VERIFIED"}
    texts = {name: document["sql"] for name, (_, document) in emitted.items()}
    written = texts["item"].split(' AS "id", ')[1].split(' AS "c1" FROM ')[0]
    last = ', "pietto_arrow_0"."c0" ASC NULLS LAST'
    assert texts["name"].endswith(f" ORDER BY 2 DESC NULLS LAST{last}")
    assert texts["repeat"] == texts["name"]
    order = texts["hidden"].split(" ORDER BY ")[1]
    assert order.count('"pietto_arrow_0"."c') == written.count('"c') + 1
    assert order.replace('"pietto_arrow_0"."c', '"c') == (
        f'{written} DESC NULLS LAST, "c0" ASC NULLS LAST'
    )
    reads = value.count("least") + KEYED_QUERIES[query].count("> least")
    for _, document in emitted.values():
        assert len(document["parameter_uses"]) == reads


@pytest.mark.parametrize(
    ("key", "refused"),
    [
        ("amount % 7", []),
        # DuckDB fails a divisor of 0.
        ("amount % id", []),
        ("Float(amount) * 1.5", []),
        ("amount * Float(1.5)", []),
        ("price % 1.5", ["order_key_not_admitted"]),
        ("amount * 1.5", []),
    ],
)
def test_a_hidden_order_key_needs_the_proofs_of_a_select_item(
    tmp_path: Path, key: str, refused: list[str]
) -> None:
    body = f"query result:\n    from orders\n    select id\n    order by {key}, id\n"
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == ("BLOCKED" if refused else "VERIFIED")
    assert [b["subject"]["detail"] for b in document.get("blockers", ())] == refused


@pytest.mark.parametrize("value", ["1.5 * 2.0", "1 + 1", "7 % 2", "abs(-1)"])
@pytest.mark.parametrize(
    "rest",
    [
        "    select:\n        id\n        h = price / 2.0\n",
        "    let k = amount + 1\n    select:\n        id\n        h = k\n",
        "    select:\n        id\n",
    ],
    ids=("quotient", "let", "plain"),
)
def test_a_constant_is_an_item_and_an_order_key(
    tmp_path: Path, rest: str, value: str
) -> None:
    head = f"query result:\n    from orders\n{rest}"
    for name, tail in (
        ("item", f"        v = {value}\n"),
        ("hidden", f"    order by {value}, id\n"),
    ):
        body = head + tail
        status, document = emit(write(tmp_path / name, body, contract()), body)
        assert status == "VERIFIED", document


# `check` names a key that is wrong, such as `lower(amount)` (PIE-S2104).
@pytest.mark.parametrize("key", ["None is None", "year(None)"])
def test_an_order_key_without_a_type_is_named(tmp_path: Path, key: str) -> None:
    body = f"query result:\n    from orders\n    select id\n    order by {key}, id\n"
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "BLOCKED"
    assert blockers(document) == [("PIE-B1003", "order_by_evidence_missing")]
    (blocker,) = document["blockers"]
    assert blocker["location"]["column"] == 14
    assert "every part of a known type that orders" in blocker["suggestion"]


@pytest.mark.parametrize(
    ("key", "message", "suggestion"),
    [
        (
            "round(amount, 1)",
            "Invalid arguments for function round: write round(value) with a Decimal or Float value, "
            "or round(value, digits) with a Decimal value and digits an Int literal from -30 to 30; `amount` is an Int, which has nothing to round",
            "`amount` is an Int, which has nothing to round",
        ),
        (
            "lower(amount)",
            "Invalid argument type for function lower at position 1: expected Text, got Int",
            None,
        ),
    ],
)
def test_an_order_key_that_is_a_wrong_call_is_named_at_the_call(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    key: str,
    message: str,
    suggestion: str | None,
) -> None:
    """`check` names it before the SQL is written, as a single file does. Before, `check` passed it
    and the whole clause was blocked with `order_by_evidence_missing`."""
    order = f"    order by {key}, id"
    body = f"query result:\n    from orders\n    select id\n{order}\n"
    root = write(tmp_path / "p", body, contract())
    status, document = emit(root, body)
    assert (status, blockers(document)) == ("BLOCKED", [])
    assert main(["check", "--project", str(root), "--format", "json"]) == 1
    (checked,) = json.loads(capsys.readouterr().out)["diagnostics"]
    text = (root / "main.pietto").read_text(encoding="utf-8")
    line = text.splitlines().index(order) + 1
    assert checked == {
        "code": "PIE-S2104",
        "severity": "error",
        "message": message,
        "location": {
            "path": "main.pietto",
            "line": line,
            "column": 14,
            "end_line": line,
            "end_column": 14 + len(key),
        },
        "suggestion": suggestion,
        "related_locations": [],
    }
    assert [
        {**found, "related_locations": []} for found in document["diagnostics"]
    ] == [checked]


def test_checked_int_filter_without_sort_retains_the_checked_cast(
    tmp_path: Path,
) -> None:
    body = "query result:\n    from orders\n    where amount + 1 > 3\n    select id\n"
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED"
    assert (
        'CAST(CAST("c1" AS HUGEINT) + CAST(1 AS BIGINT) AS BIGINT) > CAST(3 AS BIGINT)'
        in document["sql"]
    )


@pytest.mark.parametrize(
    "selector,key", [("amount", "-amount"), ("fee = amount + 1", "fee")]
)
def test_a_where_takes_checked_arithmetic_beside_a_computed_order(
    tmp_path: Path, selector: str, key: str
) -> None:
    body = (
        "query result:\n    from orders\n    where amount + id > 3\n"
        f"    select id, {selector}\n    order by {key}\n"
    )
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", document
    total = 'CAST(CAST("c1" AS HUGEINT) + "c0" AS BIGINT)'
    assert f" WHERE ({total} > CAST(3 AS BIGINT)))" in document["sql"]


def _with_cost_bounds(low: str | None, high: str | None) -> dict[str, Any]:
    """The typed contract whose `cost` declares bounds."""
    document = contract(source_entry(fields=TYPED_FIELDS))
    domain = document["sources"][0]["fields"][3]["representation"]["domain"]
    domain.update({k: v for k, v in (("min", low), ("max", high)) if v is not None})
    return document


@pytest.mark.parametrize(
    "low, high, valid",
    (
        ("0", None, True),
        (None, "9999999999.99", True),
        ("-0.01", "-0.01", True),
        ("1", "0.99", False),
        ("-0", None, False),
        ("0.001", None, False),
        ("10000000000", None, False),
        ("1e2", None, False),
        ("NaN", None, False),
        ("", None, False),
        (None, "+1", False),
    ),
)
def test_a_contract_bounds_a_decimal_field_by_canonical_text(
    tmp_path: Path, low: str | None, high: str | None, valid: bool
) -> None:
    body = "table result:\n    from orders\n    select cost\n"
    root = write(tmp_path / "p", body, _with_cost_bounds(low, high), TYPED_HEADER)
    status, document = emit(root, body)
    if not valid:
        assert status == "INPUT_REJECTED", document
        return
    assert status == "VERIFIED", document
    # A bound is a fact of the input: no result column publishes one.
    assert document["columns"][0]["representation"]["domain"] == {
        "kind": "decimal",
        "precision": 12,
        "scale": 2,
    }


# DuckDB 2.0.1 takes a JOIN whose one side has no row, by the statistics or by an empty table, for
# one without rows, although it keeps those of the other side (project_duckdb_sql.rs, NO_BOUND).
# Orders of four customers, 1000 to 1003, and of one that is no customer. Each JOIN keeps every
# order that it reads and finds no customer. The bounds of a sum are 0 where its values begin at 0.
_KEPT_ORDERS = [
    (100 * i, 1000 + i % 4 if i < 40 else 2000, "n", True, 0.5) for i in range(46)
]
_NO_RATE = "customers.id == orders.amount and customers.rate > 90.0"
_KEEPING = {
    "a relation that keeps no row": (
        "table few:\n    from customers\n    where rate > 90.0\n    select id\n\n",
        "    left join few on few.id == orders.amount\n",
    ),
    "a condition": ("", f"    left join customers on {_NO_RATE}\n"),
    "a full JOIN": (
        "table few:\n    from customers\n    where rate > 90.0\n    select id\n\n",
        "    full join few on few.id == orders.amount\n    where orders.id is not None\n",
    ),
    "a key of no customer": (
        "",
        "    left join customers on customers.id == orders.amount\n"
        "    where orders.amount == 2000\n",
    ),
    "a second read of an empty table": (
        "table all_buyers:\n    from buyers\n    select id\n\n",
        "    let a = all_buyers\n    left join a on a.id == orders.amount\n"
        "    let b = all_buyers\n    left join b on b.id == orders.amount\n",
    ),
}
_KEEPING_READERS = {
    "sums in order": (
        "    from kept\n    group by amount\n    select amount, n = sum(paid)\n    order by amount\n"
    ),
    "a condition on a sum": (
        "    from kept\n    group by amount\n    select amount, n = sum(paid)\n    having n > 10\n"
    ),
    "a sum of values that one of each group computes": (
        "    from kept\n    group by amount\n"
        "    select amount, n = sum(o.paid for o in group if o.id >= 0)\n    having n > 10\n"
    ),
    "a limit": (
        "    from numbered\n    where id == 16 or n != 100\n    select id, n\n"
        "    order by n, id\n    limit 3\n"
    ),
    "any": (
        "    from orders\n    where any(k.paid > 3 for k in kept)\n    select id\n"
    ),
    "not any": (
        "    from orders\n    where not any(k.paid > 3 for k in kept)\n    select id\n"
    ),
    "exists": "    from orders\n    where exists kept\n    select id\n",
}


def _keeping(join: str, reader: str) -> str:
    before, joined = _KEEPING[join]
    return (
        f"{before}table kept:\n    from orders\n{joined}"
        "    select id = orders.id, amount = orders.amount, paid = orders.id\n\n"
        "table numbered:\n    from kept\n    group by id\n    select id, n = count()\n\n"
        f"table result:\n{_KEEPING_READERS[reader]}"
    )


def _kept_rows(join: str, reader: str) -> list[tuple[int, ...]]:
    """The rows of the program by its definition."""
    kept = [o for o in _KEPT_ORDERS if join != "a key of no customer" or o[1] == 2000]
    sums = {o[1]: sum(p[0] for p in kept if p[1] == o[1]) for o in kept}
    match reader:
        case "a limit":
            return [(o[0], 1) for o in kept[:3]]
        case "any" | "exists":
            return [(o[0],) for o in _KEPT_ORDERS]
        case "not any":
            return []
    return sorted(sums.items())


def _on_tables(
    document: dict[str, Any], orders: Any = _KEPT_ORDERS, *, empty: bool = False
) -> list[Any]:
    """The rows of the SQL over tables of DuckDB, which have statistics: `orders`, and the
    customers, who are the buyers too, unless `empty`."""
    database = pytest.importorskip("duckdb").connect(config={"temp_directory": ""})
    fields = "c0 BIGINT, c1 BIGINT, c2 VARCHAR, c3 BOOLEAN, c4 DOUBLE"
    database.execute(f"CREATE TEMP TABLE pietto_arrow_0({fields})")
    database.executemany("INSERT INTO pietto_arrow_0 VALUES (?, ?, ?, ?, ?)", [*orders])
    fields = "c5 BIGINT, c6 VARCHAR, c7 DOUBLE"
    database.execute(f"CREATE TEMP TABLE pietto_arrow_1({fields})")
    if not empty:
        database.execute(
            "INSERT INTO pietto_arrow_1 SELECT 1000 + i, 'c', i FROM range(4) t(i)"
        )
    database.execute(
        "CREATE TEMP TABLE pietto_arrow_2 AS SELECT c5 AS c8, c6 AS c9, c7 AS c10 FROM pietto_arrow_1"
    )
    return database.execute(document["sql"]).fetchall()


_LONE = "where customers.id is None"


@pytest.mark.parametrize(
    ("on", "clauses", "reader", "expected"),
    (
        # DuckDB takes each of these products away.
        ("", f"{_LONE} and buyers.id * 1 > 0", "select id", [1002, 1003]),
        ("", f"{_LONE} and buyers.id * 0 == 0", "select id", [1002, 1003]),
        (
            "",
            f"{_LONE} and (buyers.id * 1 > 1002 or not orders.ok)",
            "select id",
            [1003],
        ),
        (
            "",
            f"{_LONE} and buyers.id > 0 and (1 if orders.ok else 0) * 2 >= 0",
            "select id",
            [1002, 1003],
        ),
        (
            "",
            f"let one = 1\n    {_LONE} and buyers.id * one > 0",
            "select id",
            [1002, 1003],
        ),
        # In an `on` the key of the JOIN stands in the CASE.
        (" and coalesce(customers.id, 0) * 1 == 0", _LONE, "select id", [1002, 1003]),
        (" and customers.id * 1 > 0", _LONE, "select id", []),
        # Tests of a later query, after groups, after a window and of two reads of one query.
        (
            "",
            "",
            "where partner is None and buyer * 1 > 0\n    select id",
            [1002, 1003],
        ),
        (
            "",
            "",
            "group by partner, buyer\n    select id = buyer, partner, n = count()\n"
            "    having partner is None and id * 1 > 0",
            [1002, 1003],
        ),
        (
            "",
            "",
            "select id, partner, n = count() window(partition by partner, buyer)\n"
            "    qualify partner is None and buyer * 1 > 0",
            [1002, 1003],
        ),
        (
            "",
            "",
            "let same = joined\n    inner join same on same.id == joined.id\n"
            "    where joined.partner is None and same.buyer * 1 > 0\n    select joined.id",
            [1002, 1003],
        ),
        # An `any(...)` has the test for None in a stage below it.
        (
            "",
            f"{_LONE} and buyers.id * 1 > 0 and any(b.id == orders.id for b in buyers)",
            "select id",
            [1002, 1003],
        ),
    ),
)
def test_a_later_test_that_duckdb_can_simplify_loses_no_row_without_a_partner(
    tmp_path: Path, on: str, clauses: str, reader: str, expected: list[int]
) -> None:
    """The CASE around a later test reads the fields of the tests before it too."""
    body = (
        "table joined:\n    from orders\n"
        "    left join customers on customers.id == orders.amount\n"
        f"    inner join buyers on {BY_ID}{on}\n    {clauses}\n"
        "    select id = orders.id, partner = customers.id, buyer = buyers.id\n\n"
        f"table result:\n    from joined\n    {reader}\n"
    )
    status, document = _joined(tmp_path, body)
    assert status == "VERIFIED", document
    # The last two have no customer. Each has a buyer.
    orders = [(1000 + i, 1002 + i, "n", True, 0.5) for i in range(4)]
    found = sorted(row[0] for row in _on_tables(document, orders))
    assert found == expected, document["sql"]


@pytest.mark.parametrize(
    "join, test, expected",
    [
        (
            "inner join other on other.amount == priced.code",
            "any(o.id == priced.code for o in orders)",
            [(1, 2, 3), (2, 3, 1), (2, 3, 2), (2, 3, 4)],
        ),
        (
            "left join other on other.amount == priced.amount",
            'coalesce(other.note, "") == ""',
            [(1, 2, 2), (1, 2, 4), (2, 3, 2), (2, 3, 4), (4, 5, 2), (4, 5, 4)],
        ),
    ],
)
def test_a_filter_before_a_value_keeps_the_two_reads_of_a_relation_apart(
    tmp_path: Path, join: str, test: str, expected: list[tuple[int, int, int]]
) -> None:
    orders = [
        (1, 2, "a", True, 1.0),
        (2, 2, None, True, 1.0),
        (3, 1, "b", True, 1.0),
        (4, 2, None, True, 1.0),
    ]
    body = (
        "table base:\n    from orders\n    select id, amount, note\n"
        "table priced:\n    from base\n    select code = id, amount, v = id + 1\n"
        "table result:\n    from priced\n    let other = base\n"
        f"    {join}\n    where {test}\n    select priced.code, priced.v, partner = other.id\n"
    )
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", document
    assert sorted(_on_tables(document, orders)) == expected


@pytest.mark.parametrize("join", _KEEPING)
@pytest.mark.parametrize("reader", _KEEPING_READERS)
def test_rows_without_a_partner_are_counted_in_limits_sums_and_exists(
    tmp_path: Path, join: str, reader: str
) -> None:
    body = _keeping(join, reader)
    root = write(tmp_path / "p", body, joined_contract(), JOINED_HEADER)
    status, document = emit(root, body)
    assert status == "VERIFIED", document
    rows = _on_tables(document, empty="empty" in join)
    assert sorted(rows) == _kept_rows(join, reader), document["sql"]


def test_a_filtered_out_join_side_keeps_the_other_sides_totals(tmp_path: Path) -> None:
    """An impossible remainder leaves all orders unmatched. DuckDB can
    otherwise underestimate the sums and discard every group in HAVING."""
    body = """table eligible:
    from customers
    where id % 7 == 7
    select id

table kept:
    from orders
    left join eligible on orders.id == eligible.id
    select bucket = orders.amount, score = 500 if orders.id % 2 == 1 else 0, partner = eligible.id

table result:
    from kept
    group by bucket
    select bucket, total = sum(score), matched = sum(partner), n = count(), partners = count(partner)
    having total > 10
    order by bucket
    limit 2
"""
    orders = [(1000 + i, 101 + i % 3, "n", True, 0.5) for i in range(64)]
    root = write(tmp_path / "p", body, joined_contract(), JOINED_HEADER)
    status, document = emit(root, body)
    assert status == "VERIFIED", document
    # Both leading buckets have eleven odd IDs. Neither has a partner.
    assert _on_tables(document, orders) == [
        (101, 5500, 0, 22, 0),
        (102, 5500, 0, 21, 0),
    ]


@pytest.mark.parametrize("join", _KEEPING)
@pytest.mark.parametrize(
    "shown, read",
    (
        ("", "len(listed.xs)"),
        (", price = orders.price", "len(listed.xs)"),
        (", price = orders.price", "sum(1 for o in listed.xs if o.price > 0.0)"),
    ),
    ids=("no captured field", "a field that nobody reads", "a field that is read"),
)
def test_a_captured_let_keeps_its_limit_over_rows_without_a_partner(
    tmp_path: Path, join: str, shown: str, read: str
) -> None:
    """Its SQL reads the outer row only where it writes a captured field."""
    before, _, _ = _keeping(join, "a limit").partition("table result:")
    body = (
        f"{before}table listed:\n    let own:\n        capture orders\n"
        "        from numbered\n        where numbered.id == 0 or numbered.n != 100\n"
        f"        select oid = numbered.id{shown}\n        order by numbered.id\n"
        "        limit 2\n    from orders\n    where orders.id < 400\n"
        "    select id, xs = collect own\n\n"
        f"table result:\n    from listed\n    select id, n = {read}\n"
    )
    root = write(tmp_path / "p", body, joined_contract(), JOINED_HEADER)
    status, document = emit(root, body)
    assert status == "VERIFIED", document
    rows = _on_tables(document, empty="empty" in join)
    assert sorted(rows) == [(0, 2), (100, 2), (200, 2), (300, 2)], document["sql"]


def test_the_first_rows_of_each_list_are_found_without_a_sort(tmp_path: Path) -> None:
    """DuckDB keeps the first rows of each customer as it reads them. With `OFFSET 0` it numbers
    all rows of the table in a window: slower, and more than `memory_bytes` may hold."""
    body = (
        "table result:\n    let own:\n        capture customers\n        from orders\n"
        "        where orders.amount == customers.id\n        select orders.id\n"
        "        order by id desc\n        limit 2\n    from customers\n"
        "    select id, xs = collect own\n"
    )
    root = write(tmp_path / "p", body, joined_contract(), JOINED_HEADER)
    status, document = emit(root, body)
    assert status == "VERIFIED", document
    ((_, plan),) = _on_tables({"sql": f"EXPLAIN {document['sql']}"})
    assert "arg_m" in plan and "Window" not in plan, plan
    lists = {key: [row["id"] for row in xs] for key, xs in _on_tables(document)}
    assert lists == {1000 + i: [3600 + 100 * i, 3200 + 100 * i] for i in range(4)}


@pytest.mark.parametrize("window", (False, True))
def test_an_int_sum_past_64_bits_fails_over_rows_without_a_partner(
    tmp_path: Path, window: bool
) -> None:
    """DuckDB chose the sum that does not look for an overflow, and the total wrapped."""
    value = "sum(orders.amount)"
    body = (
        f"query result:\n    from orders\n    left join customers on {_NO_RATE}\n"
        + (
            f"    select:\n        id = orders.id\n        n = {value} window()\n"
            if window
            else f"    group by orders.note\n    select note = orders.note, n = {value}\n"
        )
    )
    root = write(tmp_path / "p", body, joined_contract(), JOINED_HEADER)
    status, document = emit(root, body)
    assert status == "VERIFIED", document
    duckdb = pytest.importorskip("duckdb")
    orders = [(i, 2**62, "n", True, 0.5) for i in range(1, 6)]
    with pytest.raises(duckdb.ConversionException, match="out of range"):
        _on_tables(document, orders)


@pytest.mark.parametrize(
    "body, forms",
    (
        # One stage and several; a limit that a parameter gives.
        (
            "query result:\n    from orders\n    left join customers on customers.id == orders.amount\n"
            "    select id = orders.id\n    order by orders.id, customers.id\n    limit 3\n",
            [" LIMIT 3 OFFSET 0"],
        ),
        (
            "query result(most: Int):\n    from orders\n"
            f"    left join customers on {_NO_RATE}\n    group by orders.id\n"
            "    select id = orders.id, n = sum(orders.amount)\n    order by id\n    limit most\n",
            [
                'CAST(sum(CASE WHEN "j9" IS NOT NULL THEN "j9" END) AS BIGINT)',
                " LIMIT CAST($1 AS BIGINT) OFFSET 0",
            ],
        ),
        # A computed argument is computed once.
        (
            f"query result:\n    from orders\n    left join customers on {_NO_RATE}\n"
            "    group by orders.note\n"
            "    select note = orders.note, n = sum(orders.amount * 2)\n",
            ['sum(CASE WHEN "a0" IS NOT NULL THEN "a0" END)'],
        ),
        # Only an EXISTS without an outer field reads one row: DuckDB numbers those of another.
        (
            "query result:\n    from orders\n"
            "    select:\n        id\n        a = any(c.rate > 1.0 for c in customers)\n"
            "        b = any(c.id == orders.amount for c in customers)\n",
            [" > CAST('1.0' AS DOUBLE)) LIMIT 1 OFFSET 0) AS \"a\"", '."c1")) AS "b"'],
        ),
        # DuckDB makes an anti JOIN of it, which keeps the orders without a customer.
        (
            "query result:\n    from orders\n"
            "    where not any(c.id == orders.amount for c in customers)\n"
            "    select id\n    order by id\n    limit 3\n",
            [" LIMIT 3 OFFSET 0"],
        ),
        # DuckDB numbers the rows of a list that read the outer row, and would sort them all for an
        # OFFSET. The EXISTS in it reads no outer row.
        (
            "table result:\n    let own:\n        capture customers\n        from orders\n"
            "        where orders.amount == customers.id and exists buyers\n"
            "        select orders.id\n        order by id\n        limit 3\n"
            "    from customers\n    select id, xs = collect own\n",
            [' NULLS LAST LIMIT 3) AS "x")', " LIMIT 1 OFFSET 0)"],
        ),
        (
            "table listed:\n    let own:\n        capture customers\n        from orders\n"
            "        select orders.id, unread = customers.id\n        order by id\n"
            "        limit 3\n    from customers\n    select id, xs = collect own\n\n"
            "table result:\n    from listed\n    select id, n = len(listed.xs)\n",
            [' NULLS LAST LIMIT 3 OFFSET 0) AS "x")'],
        ),
        # An inner or cross JOIN and a set operation lose no row that DuckDB counts.
        (
            "table few:\n    from orders\n"
            "    inner join customers on customers.id == orders.amount\n"
            "    group by orders.id\n    select id = orders.id, n = sum(orders.amount)\n\n"
            "table all_of:\n    union all few, few\n\n"
            "table result:\n    from all_of\n    group by id\n    select id, n = sum(n)\n"
            "    order by id\n    limit 3\n",
            ['sum("j', 'sum("e', " LIMIT 3"],
        ),
    ),
)
def test_only_statements_that_keep_rows_without_a_partner_hide_bounds(
    tmp_path: Path, body: str, forms: list[str]
) -> None:
    root = write(tmp_path / "p", body, joined_contract(), JOINED_HEADER)
    status, document = emit(root, body)
    assert status == "VERIFIED", document
    sql = document["sql"]
    assert [form for form in forms if form not in sql] == [], sql
    if " LIMIT 3" in forms:
        assert "OFFSET" not in sql and "CASE" not in sql, sql
    assert sql.count("OFFSET 0") == sum("OFFSET 0" in form for form in forms), sql

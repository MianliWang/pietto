"""DuckDB emission through its independent adapter (AD78.03).

The expected SQL bytes, blockers and suggestions are those of
docs/spec/duckdb-arrow-route-v1.md, written before the runs. Every document
is read through `compile_sql`, which returns the bytes of `pietto emit-sql
--project ... --format json`; tampered artifacts are labelled forgeries.
"""

from __future__ import annotations

import json
import subprocess
import sys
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
        "    select distinct c0 = note, amount\n    order by note\n    limit 5\n"
    )
    status, doc = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED"
    assert doc["sql"] == (
        'SELECT DISTINCT "c2" AS "c0", "c1" AS "amount" FROM temp.main."pietto_arrow_0"'
        ' WHERE ("c3" AND "c1" BETWEEN CAST($1 AS BIGINT) AND CAST($2 AS BIGINT))'
        ' AND "c0" IN (CAST($2 AS BIGINT), CAST($1 AS BIGINT))'
        ' ORDER BY "pietto_arrow_0"."c2" ASC NULLS LAST LIMIT 5'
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
        'SELECT count(*) AS "n", max("c4") AS "top" FROM temp.main."pietto_arrow_0"',
    ),
    "float_key": (
        "table result:\n    from orders\n    group by price\n    select:\n"
        "        price\n        n = count(note)\n",
        'SELECT "c4" AS "price", count("c2") AS "n" FROM temp.main."pietto_arrow_0"'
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
        'SELECT "c2" AS "note", min("c4") AS "low" FROM temp.main."pietto_arrow_0"'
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
        PROJECTION_SQL + ' ORDER BY "pietto_arrow_0"."c0" DESC NULLS FIRST,'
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
        filtered(">=") + "    order by:\n        price desc\n    limit 5\n",
        'SELECT "c0" AS "id", "c4" AS "price" FROM temp.main."pietto_arrow_0"'
        ' WHERE "c1" >= CAST($1 AS BIGINT)'
        ' ORDER BY "pietto_arrow_0"."c4" DESC NULLS FIRST LIMIT 5',
    ),
    "count_key": (
        _grouped("n = count()", "    order by:\n        n desc\n"),
        'SELECT "c2" AS "note", count(*) AS "n" FROM temp.main."pietto_arrow_0"'
        ' GROUP BY "pietto_arrow_0"."c2" ORDER BY count(*) DESC NULLS FIRST',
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


def test_order_keys_predicates_and_the_limit_count_toward_the_nodes(
    tmp_path: Path,
) -> None:
    """GROUPED's 25 nodes, then a key and its value per order key and the
    limit; PREDICATED's 6 for the statement and its columns and 27 for its
    predicate, one per logical operator, comparison, null test, read,
    literal and placeholder."""
    for body, nodes, expected in (
        (ORDERED, 32, "VERIFIED"),
        (ORDERED, 31, "BLOCKED"),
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
        c["nullable"]
        and c["representation"]["domain"]
        == {"kind": "finite_float", "format": "binary64"}
        for c in doc["columns"]
    )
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
    "mixed_types": _selected("t = amount + 1.5"),
    "nested_mixed": _selected("t = amount + id + 1.5"),
    "signed_literal": _selected("t = -1.5"),
    "literals": _selected("t = 1 + 2"),
    "nested_literals": _selected("t = 1 + 2 + 3"),
    "aggregate_operand": "table result:\n    from orders\n    select:\n        t = count() + 1\n",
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
    line = 13 if case == "aggregate_operand" else 14
    column = 13 if case == "nested_mixed" else 9
    assert (location["line"], location["column"]) == (line, column)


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


def test_median_uses_integer_images_and_rejects_other_interpolation(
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
    for i, expr in enumerate(("median(price)", "quantile(amount, 0.9)")):
        body = f"table result:\n    from orders\n    select v = {expr}\n"
        status, doc = emit(write(tmp_path / f"q{i}", body, contract()), body)
        assert status == "BLOCKED"
        assert blockers(doc) == [("PIE-B1003", "aggregate_not_admitted")]


@pytest.mark.parametrize(
    ("expr", "parameters", "precision", "scale"),
    (
        ("cost + cost", "", 13, 2),
        ("cost * cost", "", 24, 4),
        # An Int literal has its written digits and any other Int 19.
        ("cost * 2", "", 13, 2),
        ("cost + 1000", "", 13, 2),
        ("+cost", "", 12, 2),
        ("-cost", "", 12, 2),
        ("id * cost", "", 31, 2),
        ("cost - id", "", 22, 2),
        # At most 38 digits: a longer value fails the statement.
        ("big - big", "", 38, 10),
        ("cost * big", "", 38, 12),
        ("cost + p", "p: Decimal(12, 2)", 13, 2),
        ("cost * p", "p: Decimal(18, 5)", 30, 7),
        ("cost + p", "p: Decimal(8, 5)", 16, 5),
    ),
)
def test_decimal_arithmetic_proves_exact_arrow_shape(
    tmp_path: Path, expr: str, parameters: str, precision: int, scale: int
) -> None:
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
    if "*" in expr or " + " in expr or " - " in expr:
        assert doc["sql"].count(" AS DECIMAL(38,") == 2 + (precision == 38)
        assert f' AS DECIMAL({precision},{scale})) AS "t"' in doc["sql"]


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
    "join",
    (
        "inner join customers on orders.amount < customers.id",
        "inner join customers on orders.amount != customers.id",
        "inner join customers on orders.amount == orders.id",
        "inner join customers on orders.amount == customers.id or orders.id == 1",
        "inner join customers on orders.amount == customers.id and orders.ok",
        "left join customers on orders.amount == 1 and orders.id == customers.id",
        "inner join customers on orders.amount == customers.rate",
    ),
)
def test_other_joins_are_rule_5_at_the_join(tmp_path: Path, join: str) -> None:
    """A JOIN of another kind, or an `on` that is not an `and` of `==` between
    one field of each side, is refused by rule 5 alone, at its clause; the
    rest of the statement is admitted."""
    body = (
        "table result:\n    from orders\n"
        f"    {join}\n"
        "    left join buyers on buyers.id == orders.id\n"
        "    select:\n        id = orders.id\n"
    )
    status, emitted = _joined(tmp_path, body)
    assert (status, blockers(emitted)) == ("BLOCKED", [SHAPE_REFUSED]), emitted
    assert emitted["blockers"][0]["location"]["line"] == 21
    assert emitted["blockers"][0]["suggestion"] == B2_SUGGESTIONS[SHAPE_REFUSED[1]]


@pytest.mark.parametrize("kind", ("inner", "left"))
def test_a_let_read_inside_an_aggregate_argument_over_join_rows_is_rule_5(
    tmp_path: Path, kind: str
) -> None:
    """PL.48 (1): over JOIN rows a `let` read inside an aggregate's argument
    passes `check --project`, where it was PIE-S2315, and DuckDB emission
    admits no `let` stage: rule 5 at the `let`, beside the argument's own
    refusal."""
    body = (
        "query result:\n    from orders\n"
        f"    {kind} join customers on customers.id == orders.amount\n"
        "    let d = orders.amount\n    select:\n        n = count(d + 1)\n"
    )
    status, emitted = _joined(tmp_path, body)
    assert not emitted["diagnostics"]
    assert (status, blockers(emitted)) == (
        "BLOCKED",
        [SHAPE_REFUSED, ("PIE-B1003", "aggregate_not_admitted")],
    )
    assert [b["location"]["line"] for b in emitted["blockers"]] == [22, 24]


@pytest.mark.parametrize("kind", ("right", "inner"))
def test_a_refused_join_is_rule_5_beside_rules_9_and_8b(
    tmp_path: Path, kind: str
) -> None:
    """D79.28 and D79.29: a refused JOIN is rule 5's alone at its clause,
    beside rule 9 for a parameter that only its `on` reads, at the
    statement, and rule 8b for a NUL `Text` literal there, at the literal;
    a `right join` or an `inner join` whose `on` reads either."""
    join = f"{kind} join customers on orders.amount == customers.id and"
    for head, test, also, site in (
        (
            "query result(least: Int):",
            "customers.id == least",
            "parameter_not_admitted",
            (19, 1),
        ),
        (
            "table result:",
            'customers.name == "a\x00b"',
            "text_literal_nul_not_admitted",
            (21, 81),
        ),
    ):
        body = (
            f"{head}\n    from orders\n    {join} {test}\n"
            "    select:\n        id = orders.id\n"
        )
        status, emitted = _joined(tmp_path / also, body)
        found = [
            (*blocker, (b["location"]["line"], b["location"]["column"]))
            for blocker, b in zip(blockers(emitted), emitted["blockers"])
        ]
        assert (status, found) == (
            "BLOCKED",
            [(*SHAPE_REFUSED, (21, 5)), ("PIE-B1003", also, site)],
        )


_ANY = "any(c.id == orders.amount for c in customers)"
_INNER = "inner join buyers on buyers.id == orders.id"
_LEFT = "left join buyers on buyers.id == orders.id"


@pytest.mark.parametrize(
    ("stages", "site", "where"),
    (
        # A `where` of any(...) before a JOIN or between JOINs filters them.
        ((f"where {_ANY}", _INNER), (21, 11), None),
        (
            (
                "inner join customers on customers.id == orders.amount",
                "where any(b.id == orders.amount for b in buyers)",
                _LEFT,
            ),
            (22, 11),
            None,
        ),
        # After the JOINs it is the `where`, which rule 8 refuses too.
        ((_INNER, f"where {_ANY}"), (22, 11), 22),
        ((_INNER, f"where not {_ANY}"), (22, 15), 22),
        ((_LEFT, f"where {_ANY}"), (22, 11), 22),
        (
            (
                "inner join customers on customers.id == orders.amount",
                _LEFT,
                f"where {_ANY}",
            ),
            (23, 11),
            23,
        ),
        (
            ("right join buyers on buyers.id == orders.id", f"where {_ANY}"),
            (22, 11),
            22,
        ),
        # A refused JOIN before it is the first refused stage.
        (("right join buyers on buyers.id < orders.id", f"where {_ANY}"), (21, 5), 22),
    ),
)
def test_an_any_filter_is_rule_5_at_the_any(
    tmp_path: Path,
    stages: tuple[str, ...],
    site: tuple[int, int],
    where: int | None,
) -> None:
    """An `any(...)` filter before, between or after admitted JOINs
    is refused by rule 5 at the `any(...)`, never at an admitted JOIN
    or at the statement, whatever source it reads; rule 8 also refuses it in
    the `where` after the JOINs."""
    body = (
        "table result:\n    from orders\n"
        + "".join(f"    {stage}\n" for stage in stages)
        + "    select:\n        id = orders.id\n"
    )
    status, emitted = _joined(tmp_path, body)
    found = [
        (code, detail, (b["location"]["line"], b["location"]["column"]))
        for (code, detail), b in zip(blockers(emitted), emitted["blockers"])
    ]
    filtered = [("PIE-B1003", "filter_predicate_not_admitted", (where, 5))]
    assert (status, found) == (
        "BLOCKED",
        [(*SHAPE_REFUSED, site), *(filtered if where else [])],
    )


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
def test_decimal_join_keys_compare_exactly_within_38_digits(
    tmp_path: Path, kind: str
) -> None:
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
    if kind not in ("Decimal(38, 38)", "Float"):
        # DuckDB compares both keys in one type that holds each value; a type
        # alias and different nullability leave the equality intact.
        assert status == "VERIFIED" and emitted["sql"].endswith(' ON "c3" = "c5"')
        return
    assert (status, blockers(emitted)) == ("BLOCKED", [SHAPE_REFUSED])
    assert emitted["blockers"][0]["location"]["line"] == 16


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
        " by inner, left, right or full joins on equalities of fields of one type, such as inner join"
        " customers on orders.customer_id == customers.id, then where, group"
        " by, having, select, order by and limit;"
        " asof joins take a backward time test and optional equality keys,"
        " of matching Decimal precision and scale."
        " Try simple projections in each block of a window, set operation or derived relation"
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
        " subtract or multiply two Int or two Float values, one at least a"
        " field or key, such as net = price - discount; for a scalar projection use a"
        " supported call such as year(day) or len(note)"
    ),
    "aggregate_not_admitted": (
        "use count(), count(field), count_distinct of fields, sum or avg of an Int or Float field, Float variance, pvariance, stddev or pstdev, or min or max of an Int,"
        " Float, Decimal, Date or Timestamp field. With one source read and no"
        " joins, sum also accepts a Decimal field."
        " For conditional totals use sum(o.amount for o in group if o.paid)."
        " For ordered values use first, last or string_agg with order by"
    ),
    "group_key_not_admitted": (
        "group by source fields, such as group by customer; to group by a computed"
        " value, name it with let or select it in an earlier query and group by that"
        " name; a query with a JOIN groups by fields only, so select its rows in one"
        " query and group them in the next"
    ),
    "filter_predicate_not_admitted": (
        "compare fields or selected outputs with literals or query parameters of"
        " the same type, and join the tests with and, or and not, such as where"
        " amount >= min_amount and note is not None"
    ),
    "order_key_not_admitted": (
        "order by a source field or selected output. For a simple Int key,"
        " select amount and use order by -amount"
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
        "DuckDB emission reads Int, Text, Bool, Float, Date, Timestamp, UUID, Bytes and Json fields"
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
        ("target/family", "postgres", "Invalid emission contract structure."),
        ("sources/0/scan", "relation_rows", "Invalid emission contract structure."),
        (
            FIELD0 + "/storage",
            {"kind": "pg_int8"},
            "Storage kind must be one of: arrow_int64, arrow_bool, arrow_string,"
            " arrow_float64, arrow_date32, arrow_timestamp_us, arrow_decimal128,"
            " arrow_binary, arrow_json_utf8, arrow_uuid_fixed_size_binary_16.",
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
    body = PROJECTION.replace("        note\n", "        more = amount + 1.5\n")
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
            filtered(">=") + "        unsupported = abs(min_amount)\n",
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
def test_a_let_opens_the_where_of_a_source_read(tmp_path: Path, test: str) -> None:
    """Without the `let` a query that reads the source itself takes no such `where`."""
    head = "query result:\n    from orders\n"
    tail = f"    where {test}\n    select id\n"
    body = head + tail.format("add_months(day, 1)")
    status, document = emit(_typed(tmp_path / "bare", body), body)
    assert (status, blockers(document)) == ("BLOCKED", FILTER)
    body = head + "    let other = id\n" + tail.format("add_months(day, 1)")
    status, _document = emit(_typed(tmp_path / "let", body), body)
    assert status == "VERIFIED"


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


@pytest.mark.parametrize(
    "literal", ("99999999999999999999999999999.0000000001", "0.00000000001")
)
@pytest.mark.parametrize("form", INLINED)
def test_a_literal_of_an_inlined_body_past_38_digits_is_refused(
    tmp_path: Path, form: str, literal: str
) -> None:
    """Beside `Decimal(38, 10)`, as the same literal written in the `where`."""
    body = INLINED[form].format("big", literal)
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


def test_decimal_sums_restate_the_native_aggregate_and_keep_each_scale(
    tmp_path: Path,
) -> None:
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
    assert (status, document["sql"]) == (
        "VERIFIED",
        'SELECT "c1" AS "day", sum("c3") AS "c1", sum("c4") AS "total",'
        ' CAST(sum("c0") AS BIGINT) AS "numbers" FROM temp.main."pietto_arrow_0"'
        ' GROUP BY "pietto_arrow_0"."c1" ORDER BY sum("pietto_arrow_0"."c3") DESC NULLS FIRST',
    )
    for column, field, scale in zip(
        document["columns"][1:3], (3, 4), (2, 10), strict=True
    ):
        pair = {"precision": 38, "scale": scale}
        assert column["logical_type"] == {
            "kind": "builtin",
            "name": "Decimal",
            "parameters": pair,
        }
        assert column["nullable"] is True
        assert column["representation"] == {
            "storage": {"kind": "arrow_decimal128"} | pair,
            "domain": {"kind": "decimal"} | pair,
            "nullable": True,
        }
        assert column["correspondence"]["field"] == field
        assert column["correspondence"]["function"] == "sum"


def test_a_join_with_a_proven_key_still_refuses_a_decimal_sum(tmp_path: Path) -> None:
    header = TYPED_HEADER.replace(
        "    big: Decimal(38, 10)", "    big: Decimal(38, 10)\n    key = unique(big)"
    )
    body = (
        "table result:\n    from orders\n    let later = orders\n"
        "    inner join later on later.big == orders.big\n"
        "    select total = sum(orders.cost)\n"
    )
    root = write(
        tmp_path / "p", body, contract(source_entry(fields=TYPED_FIELDS)), header
    )
    status, document = emit(root, body)
    assert not document["diagnostics"]
    assert (status, blockers(document)) == (
        "BLOCKED",
        [("PIE-B1003", "aggregate_not_admitted")],
    )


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
def test_a_window_or_derived_table_cannot_hide_a_join_from_decimal_sum(
    tmp_path: Path, query: str
) -> None:
    root = write(
        tmp_path / "p", query, contract(source_entry(fields=TYPED_FIELDS)), TYPED_HEADER
    )
    status, document = emit(root, query)
    assert not document["diagnostics"]
    assert status == "BLOCKED"
    assert {code for code, _ in blockers(document)} == {"PIE-B1003"}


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
            ("impossible_date", 'day == "2024-02-30"'),
            ("date_before_1000", 'day > "0999-12-31"'),
            ("date_for_a_timestamp", 'at >= "2024-01-01"'),
            ("timestamp_past_the_civil_end", 'at > "9999-12-31 23:59:59.5"'),
            ("seven_fractional_digits", 'at > "2024-01-01 00:00:00.0000001"'),
            ("t_separator", 'at > "2024-01-01T00:00:00"'),
            # Decimal(12, 2) beside a literal of scale 31 needs 41 digits,
            # Decimal(38, 10) beside one of scale 11 needs 39.
            ("decimal_literal_too_wide", "cost > 0.0000000000000000000000000000001"),
            ("decimal_scale_beyond_38", "big > 0.00000000001"),
        )
    },
    # A select takes year(day); the where of a one-stage query takes no call but a Bool one.
    "calendar_call_in_a_where": ("where year(day) == 2024", "", FILTER),
    "calendar_call_as_an_order_key": (
        "select:\n        id\n    order by year(day)",
        "",
        [("PIE-B1003", "order_key_not_admitted")],
    ),
    # No DuckDB type holds 10 integer digits and 38 decimal places.
    "wide_decimal_comparison": ("where cost > fine", "fine: Decimal(38, 38)", FILTER),
    "wide_decimal_list": ("where cost in (fine, 0)", "fine: Decimal(38, 38)", FILTER),
    "wide_decimal_bounds": ("where 0 <= big <= fine", "fine: Decimal(38, 38)", FILTER),
    "decimal_with_a_float_parameter": ("where cost > ratio", "ratio: Float", FILTER),
    # DuckDB has no exact Decimal average for this window.
    "window_avg_of_a_decimal": (
        "select:\n        id\n        m = avg(cost) window(order by id)",
        "",
        [("PIE-B1003", "query_shape_not_admitted")],
    ),
    # A `having` compares the tier 1 types only (HAVING_TYPES).
    "having_on_a_date_output": (
        "group by cost\n    select:\n        cost\n        first = min(day)\n"
        '    having first > "2024-01-01"',
        "",
        FILTER,
    ),
    "having_on_a_timestamp_output": (
        "group by cost\n    select:\n        cost\n        last = max(at)\n"
        "    having last >= since",
        "since: Timestamp",
        FILTER,
    ),
    "avg_of_a_decimal": (
        "group by day\n    select:\n        day\n        mean = avg(cost)",
        "",
        [("PIE-B1003", "aggregate_not_admitted")],
    ),
    # A Decimal quotient has no type, so the statement has no plan.
    "decimal_division": (
        "where cost / 2 > big",
        "",
        [("PIE-B1003", "query_shape_not_admitted")],
    ),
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
    ("body", "column"),
    [
        pytest.param(
            "table days:\n    from orders\n    select id, day\n\n"
            "table result:\n    from days\n    where {} == 1\n    select id\n",
            "e",
            id="over_an_earlier_table",
        ),
        # Emitted by itself, `days` is refused: `calendar_call_in_a_where` above.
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
    documents = {}
    for call in ("year(day)", "quarter(day)"):
        text = body.format(call)
        documents[call] = emit(_typed(tmp_path / call[:4], text), text)
    status, document = documents["year(day)"]
    assert status == "VERIFIED", document
    assert f' WHERE (year("{column}' in document["sql"]
    # A call that no select takes is refused there too.
    status, document = documents["quarter(day)"]
    assert (status, blockers(document)) == (
        "BLOCKED",
        [("PIE-B1003", "filter_predicate_not_admitted")],
    )


@pytest.mark.parametrize(
    ("clauses", "parameters", "sql"),
    (
        ("where cost > big", "", 'WHERE "c3" > "c4"'),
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
        assert status == "BLOCKED"
        assert blockers(emitted) == [
            ("PIE-B1003", f"{key}_not_admitted"),
            ("PIE-B1003", "parameter_not_admitted"),
        ]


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
    "tail,details",
    (
        ("select uid\n    order by uid", ["order_key"]),
        ("select distinct uid", ["select_expression"]),
        (
            "group by uid\n    select uid, n = count()",
            ["select_expression", "group_key"],
        ),
        ("select n = count_distinct(uid)", ["aggregate"]),
        ("select x = coalesce(uid, other)", ["select_expression"]),
        (
            "let r = orders\n    inner join r on r.other == orders.other\n    select orders.id",
            ["query_shape"],
        ),
    ),
)
def test_uuid_does_not_enable_blob_operations(
    tmp_path: Path, tail: str, details: list[str]
) -> None:
    body = f"query result:\n    from orders\n    {tail}\n"
    document = contract(source_entry(fields=UUID_FIELDS))
    status, emitted = emit(write(tmp_path / "p", body, document, UUID_HEADER), body)
    assert status == "BLOCKED"
    assert blockers(emitted) == [
        ("PIE-B1003", f"{detail}_not_admitted") for detail in details
    ]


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


def test_join_aggregate_cannot_compare_a_json_key_implicitly(tmp_path: Path) -> None:
    body = """table result:
    from orders
    let other_read = orders
    inner join other_read on orders.id == other_read.id
    select n = count()
"""
    # Aggregation would check even an unrelated declared unique key.
    header = DATA_HEADER.replace(
        "    doc: Json | None", "    doc: Json | None\n    key = unique(doc)"
    )
    document = contract(source_entry(fields=DATA_FIELDS))
    status, emitted = emit(write(tmp_path / "p", body, document, header), body)
    assert status == "BLOCKED" and not emitted.get("sql")
    assert blockers(emitted) == [SHAPE_REFUSED]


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
    orders = ["ASC NULLS LAST", "DESC NULLS FIRST"]
    same, opposite = orders if direction == "asc" else orders[::-1]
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


_BASE = "table base:\n    from orders\n    select id, amount, note, ok, price\n\n"
_TYPED_BASE = "table base:\n    from orders\n    select id, day, at, cost, big\n\n"

# A block that reads another query takes what one stage takes: lists with a
# None option, inclusive chains, like and literals typed by the Date,
# Timestamp or Decimal value beside them.
STAGED_FILTERS = {
    "like": (_BASE, 'note like "a!_%"', "(\"e2\" LIKE 'a!_%' ESCAPE '!')"),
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
    does; a Decimal widens to 38 digits and takes its proved shape."""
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
        ' SELECT "e0" AS "id", CAST(CAST(CAST(CAST("e3" AS DECIMAL(38,2)) *'
        " CAST(CAST(2 AS BIGINT) AS DECIMAL(38,0)) AS DECIMAL(13,2)) AS"
        ' DECIMAL(38,2)) - CAST("e3" AS DECIMAL(38,2)) AS DECIMAL(14,2)) AS "t",'
        ' -("e3") AS "u", CAST(round("e3", CAST(-(CAST(1 AS BIGINT)) AS INTEGER))'
        ' AS DECIMAL(11,0)) AS "r" FROM "p0" AS "r"'
    )
    shapes = [c["logical_type"]["parameters"] for c in document["columns"][1:]]
    assert shapes == [
        {"precision": 14, "scale": 2},
        {"precision": 12, "scale": 2},
        {"precision": 11, "scale": 0},
    ]


def test_a_decimal_sum_of_a_computed_value_over_one_read_has_38_digits(
    tmp_path: Path,
) -> None:
    """One source read and no JOIN, as for a Decimal field."""
    body = (
        "table result:\n    from orders\n    group by day\n    select:\n"
        "        day\n        total = sum(cost + cost)\n"
    )
    status, document = emit(_typed(tmp_path / "p", body), body)
    assert status == "VERIFIED", document
    assert (
        'sum(CAST(CAST("c3" AS DECIMAL(38,2)) + CAST("c3" AS DECIMAL(38,2)) AS'
        ' DECIMAL(13,2))) AS "f'
    ) in document["sql"]
    assert document["columns"][1]["logical_type"]["parameters"] == {
        "precision": 38,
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
        'where day >= "2024-02-30"\n    select id',
        "filter_predicate_not_admitted",
        'day >= "2024-02-30"',
    ),
    "too_fine_product": (
        "select id, x = abs(big * big * big * big)",
        "decimal_scale_limit_exceeded",
        "big * big * big * big",
    ),
    "nul_text": (
        'where Text(id) == "a\x00b"\n    select id',
        "text_literal_nul_not_admitted",
        '"a\x00b"',
    ),
    "decimal_sum_across_stages": (
        "group by day\n    select day, total = sum(cost)",
        "aggregate_not_admitted",
        "sum(cost)",
    ),
}


@pytest.mark.parametrize("case", STAGED_REFUSALS)
def test_a_refused_staged_node_is_named_at_its_own_site(
    tmp_path: Path, case: str
) -> None:
    clauses, detail, text = STAGED_REFUSALS[case]
    body = _TYPED_BASE + f"table result:\n    from base\n    {clauses}\n"
    root = _typed(tmp_path / "p", body)
    status, document = emit(root, body)
    code = "PIE-B1002" if case == "too_fine_product" else "PIE-B1003"
    assert (status, blockers(document)) == ("BLOCKED", [(code, detail)])
    location = document["blockers"][0]["location"]
    assert (location["line"], location["column"]) == _site(root, text)


def test_a_decimal_sum_reads_no_value_that_an_earlier_block_computes(
    tmp_path: Path,
) -> None:
    """One read and no JOIN: a let that renames a Decimal field is a sum
    input, one that computes a Decimal is not."""
    body = (
        "table result:\n    from orders\n    let c = cost\n    group by day\n"
        "    select day, total = sum(c)\n"
    )
    status, document = emit(_typed(tmp_path / "renamed", body), body)
    assert status == "VERIFIED", document
    body = body.replace("let c = cost", "let c = cost + cost")
    root = _typed(tmp_path / "computed", body)
    status, document = emit(root, body)
    assert (status, blockers(document)) == (
        "BLOCKED",
        [("PIE-B1003", "aggregate_not_admitted")],
    )
    location = document["blockers"][0]["location"]
    assert (location["line"], location["column"]) == _site(root, "sum(c)")


def test_staged_sources_filters_and_structure_limits(tmp_path: Path) -> None:
    body = """table result:
    from orders
    where ok
    select:
        id
        rn = row_number() window(order by amount + 1)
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
    assert status == "BLOCKED" and "sql" not in doc
    assert blockers(doc) == [("PIE-B1003", "aggregate_not_admitted")]

    staged = body.replace("table result:", "table labels:")
    staged += """
table result:
    from labels
    select words
"""
    status, doc = _joined(tmp_path / "staged", staged)
    assert status == "VERIFIED", doc
    assert (
        """string_agg("j10", '|' ORDER BY "j14" DESC NULLS FIRST, "j8" ASC NULLS LAST)"""
    ) in doc["sql"]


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


def _clamped(steps: int, condition: str) -> str:
    """Queries that each read the value of the one before three times."""
    clamp = "0 if amount < 0 else 100 if amount > 100 else amount"
    chain = "".join(
        f"table s{n}:\n    from s{n - 1}\n    select id, amount = {clamp}\n\n"
        for n in range(1, steps + 1)
    )
    first = "table s0:\n    from orders\n    select id, amount\n\n"
    return f"{first}{chain}table result:\n    from s{steps}\n{condition}    select id\n"


_TOP = "table top:\n    from orders\n"
_FROM_TOP = "    limit 2\n\ntable result:\n    from top\n    select id\n"
# Staged statements whose CTE fences and columns follow their reads: a stage
# read once is inlined, one read twice is fenced, as is a JOIN stage over it
# on either side, and a stage selects only what a later stage reads, but for
# DISTINCT, an ordering by position and a set other than UNION ALL. A stage is
# fenced too where a filter over it would write more than 100 columns. `emit`
# checks every staged statement against these rules (`fenced_ctes`); here
# each also has its count of fences.
STAGED_FENCES = {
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
    "deep_without_a_filter": (_clamped(9, ""), 0),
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
        _TOP + "    select id, k = id * 2\n    order by k desc\n" + _FROM_TOP,
        0,
    ),
    "ordered_by_renamed_int": (
        _TOP + "    select id, k = amount\n    order by k desc\n" + _FROM_TOP,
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
        assert '"p0" AS (SELECT "c0" AS "e0" FROM temp.main."pietto_arrow_0" AS' in sql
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
            ' ORDER BY "r"."c1" DESC NULLS FIRST, "r"."c0" ASC NULLS LAST LIMIT 2)'
            in sql
        )
    if case in ("ordered_by_position", "ordered_by_renamed_int"):
        # ORDER BY 2 names k, which no later stage reads: the stage keeps it.
        assert (
            ' AS "e1" FROM ' in sql and " ORDER BY 2 DESC NULLS FIRST LIMIT 2)" in sql
        )


@pytest.mark.parametrize("value", ["len(note)", "amount * id", "1 + amount", "note"])
def test_an_ungrouped_stage_orders_by_no_other_value_of_its_own_select(
    tmp_path: Path, value: str
) -> None:
    body = _TOP + f"    select id, k = {value}\n    order by k\n" + _FROM_TOP
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert (status, blockers(document)) == ("BLOCKED", [SHAPE_REFUSED])


@pytest.mark.parametrize("value", ["orders.amount", "lower(orders.note)"])
def test_a_key_over_a_join_that_names_an_output_names_the_earlier_query(
    tmp_path: Path, value: str
) -> None:
    """The way of PIE-S2102 emits here as well, where no `let` name is a key."""
    join = "    from orders\n    left join customers on customers.id == orders.id\n"
    select = f"    select id = orders.id, k = {value}\n"

    def sent(name: str, body: str) -> tuple[str, dict[str, Any]]:
        root = write(tmp_path / name, body, joined_contract(), JOINED_HEADER)
        return emit(root, body)

    _, refused = sent("p", f"query result:\n{join}{select}    order by k\n")
    (told,) = refused["diagnostics"]
    assert told["code"] == "PIE-S2102"
    assert "compute it in an earlier query" in told["message"]
    named = f"    let v = {value}\n    select id = orders.id, k = v\n    order by v\n"
    assert sent("let", f"query result:\n{join}{named}")[0] == "BLOCKED"
    way = "query result:\n    from t\n    select id, k\n    order by k\n"
    assert sent("way", f"{way}table t:\n{join}{select}")[0] == "VERIFIED"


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
def test_a_grouped_stage_that_orders_by_a_computed_output_keeps_every_column(
    tmp_path: Path, value: str, computed: bool
) -> None:
    body = (
        _TOP + "    group by id, amount, note\n    select:\n        id\n"
        f"        n = count()\n        k = {value}\n    order by k\n" + _FROM_TOP
    )
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "VERIFIED", document
    # The next stage reads only id; an ordering by position keeps n and k too.
    sql = document["sql"]
    assert sql.count(' AS "e') == (3 if computed else 1), sql
    assert (" ORDER BY 3 ASC NULLS LAST LIMIT 2)" in sql) is computed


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
        'CAST(-CAST("r"."f6" AS HUGEINT) AS BIGINT) DESC NULLS FIRST, '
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
        ' ORDER BY 2 ASC NULLS LAST, "r"."c0" ASC NULLS LAST'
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
        """ temp.main."pietto_arrow_0" WHERE ("c2" LIKE 'a%' ESCAPE '!')"""
        ' ORDER BY "pietto_arrow_0"."c1" ASC NULLS LAST'
    )


@pytest.mark.parametrize("key", ["amount + id", "amount * 2 + 1", "price + 1.5"])
def test_unsupported_duckdb_order_cannot_fall_back_to_the_field(
    tmp_path: Path, key: str
) -> None:
    body = f"query result:\n    from orders\n    select id, amount, price\n    order by {key}\n"
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "BLOCKED"
    assert blockers(document) == [("PIE-B1003", "order_key_not_admitted")]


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
def test_computed_order_does_not_widen_where(
    tmp_path: Path, selector: str, key: str
) -> None:
    body = (
        "query result:\n    from orders\n    where amount + id > 3\n"
        f"    select id, {selector}\n    order by {key}\n"
    )
    status, document = emit(write(tmp_path / "p", body, contract()), body)
    assert status == "BLOCKED" and "sql" not in document
    assert ("PIE-B1003", "filter_predicate_not_admitted") in blockers(document)

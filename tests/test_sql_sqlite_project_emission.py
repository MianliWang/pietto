"""SQLite project emission (docs/spec/sqlite-project-v1.md).

A project `sqlite.table` source checks; the PostgreSQL, MySQL and DuckDB
emitters refuse it with the blockers they give a source of another family,
and the SQLite adapter emits the tier 1 forms or refuses by its rules.
"""

from __future__ import annotations

import json
import re
import sqlite3
import subprocess
import sys
import uuid
from collections import Counter
from collections.abc import Callable, Iterable, Sequence
from contextlib import closing
from datetime import date, timedelta
from decimal import Decimal
from fractions import Fraction
from itertools import count, groupby, pairwise, product
from operator import ge, gt, le, lt
from pathlib import Path
from time import process_time
from typing import Any, NamedTuple

import pytest

import _pietto_sql_sqlite as sqlite
from _pietto_sql_duckdb import FIELDS, HEADER, PROJECTION, contract, source_entry, write
from pietto.cli import main
from pietto.compiler import compile_sql

# Each target's release, its storage kind of each logical type (DuckDB keeps
# the helper's), and a source of another family that it already refuses.
TARGETS = {
    "postgres": (
        "18.7",
        {"Int": "pg_int8", "Text": "pg_text", "Bool": "pg_bool", "Float": "pg_float8"},
        "duckdb.arrow",
    ),
    "mysql": (
        "8.4.13",
        {
            "Int": "my_bigint",
            "Text": "my_varchar",
            "Bool": "my_bool01",
            "Float": "my_double",
        },
        "duckdb.arrow",
    ),
    "duckdb": ("2.0.1", None, "postgres.table"),
}


@pytest.mark.parametrize("dialect", TARGETS)
def test_other_targets_refuse_a_sqlite_source_as_another_family(
    tmp_path: Path, dialect: str
) -> None:
    release, storage, control = TARGETS[dialect]
    entry = source_entry()
    if storage is not None:
        entry["scan"] = "relation_rows"
        entry["relation"] = {"namespace": "public", "name": "orders"}
        for field, (_, logical, _) in zip(entry["fields"], FIELDS, strict=True):
            kind = storage[logical]
            field["representation"]["storage"] = {"kind": kind} | (
                {"length": 100} if kind == "my_varchar" else {}
            )
    document = contract(entry)
    document["target"] = {"family": dialect, "release": release}
    results = []
    for connector in ("sqlite.table", control):
        header = HEADER.replace("duckdb.arrow", connector)
        root = write(tmp_path / connector, PROJECTION, document, header)
        emission = compile_sql(
            root,
            module="main.pietto",
            kind="table",
            name="result",
            dialect=dialect,
            emission_contract="contract.json",
        )
        # A blocker at the source ends where its connector's spelling ends.
        blockers = [
            b | {"location": b["location"] and b["location"] | {"end_column": None}}
            for b in json.loads(emission.document)["blockers"]
        ]
        results.append((emission.status, blockers))
    assert results[0] == results[1]
    status, blockers = results[0]
    details = [(b["code"], b["subject"]["detail"]) for b in blockers]
    assert status == "BLOCKED"
    assert ("PIE-B1001", "source_family_mismatch") in details
    assert ("PIE-B1006", "requirement_conflict") in details


FILTERED = """query result(m: Int, t: Text | None):
    from orders
    where amount > m and note == t or not ok and note is not None
    select:
        id
        n = m
        k = 1
        s = "a'b"
        f = ok == False
        g = t
    order by:
        amount desc
        note
        id
    limit 5
"""
FILTERED_SQL = (
    "SELECT `s0`.`id` AS `id`, ?1 AS `n`, 1 AS `k`, 'a''b' AS `s`,"
    " `s0`.`ok` = 0 AS `f`, ?2 AS `g` FROM `main`.`orders` AS `s0`"
    " WHERE ((`s0`.`amount` > ?1) AND (`s0`.`note` COLLATE BINARY = ?2))"
    " OR ((NOT `s0`.`ok`) AND (`s0`.`note` IS NOT NULL))"
    " ORDER BY `s0`.`amount` DESC,"
    " `s0`.`note` COLLATE BINARY ASC, `s0`.`id` ASC LIMIT 5"
)
GROUPED = """query result:
    from orders
    where note is not None
    group by:
        note
    select:
        note
        c = count()
        s = count(price)
        lo = min(id)
        hi = max(price)
        k = 2
    order by:
        c desc
        note
"""
GROUPED_SQL = (
    "SELECT `s0`.`note` AS `note`, COUNT(*) AS `c`, COUNT(`s0`.`price`) AS `s`,"
    " MIN(`s0`.`id`) AS `lo`, MAX(`s0`.`price`) + 0e0 AS `hi`, 2 AS `k`"
    " FROM `main`.`orders` AS `s0` WHERE `s0`.`note` IS NOT NULL"
    " GROUP BY `s0`.`note` COLLATE BINARY"
    " ORDER BY COUNT(*) DESC NULLS LAST, `s0`.`note` COLLATE BINARY ASC NULLS LAST"
)


def emit(
    tmp_path: Path,
    body: str,
    document: dict[str, Any] | None = None,
    header: str = sqlite.HEADER,
    **options: Any,
) -> tuple[str, dict[str, Any]]:
    root = sqlite.write(
        tmp_path / "project", body, document or sqlite.contract(), header
    )
    emission = compile_sql(
        root,
        module="main.pietto",
        kind=body.split(maxsplit=1)[0],
        name="result",
        dialect="sqlite",
        emission_contract="contract.json",
        **options,
    )
    return emission.status, json.loads(emission.document)


def details(document: dict[str, Any]) -> list[tuple[str, str]]:
    return [(b["code"], b["subject"]["detail"]) for b in document["blockers"]]


def test_literal_only_input_has_no_physical_owner_and_keeps_statement_checks(
    tmp_path: Path,
) -> None:
    body = """query result(floor_value: Int):
    let seed:
        values(id: Int, name: Text):
            1, "x"
            2, "y"
    from seed
    where id >= floor_value
    select name
"""
    contract = sqlite.contract() | {"sources": []}
    status, result = emit(tmp_path / "ok", body, contract, "")
    assert status == "VERIFIED", result
    column = result["columns"][0]["correspondence"]
    assert column["values_column"] == {"kind": "values_column", "position": 1}
    assert "source" not in column
    assert result["sql"].endswith("WHERE `s0`.`column1` >= ?1")
    for premise in contract["environment"]:
        reduced = contract | {
            "environment": [e for e in contract["environment"] if e != premise]
        }
        status, result = emit(tmp_path / premise["key"], body, reduced, "")
        assert status == "BLOCKED"
        assert details(result) == [("PIE-B1004", f"{premise['key']}_premise_missing")]
    for limit in ("columns", "nodes"):
        limited = contract | {
            "environment": contract["environment"]
            + [sqlite.statement("resource_limits", {limit: 1})]
        }
        status, result = emit(tmp_path / limit, body, limited, "")
        assert status == "BLOCKED"
        assert details(result) == [("PIE-B1007", "generated_structure_limit_exceeded")]


@pytest.mark.parametrize("property_name", ("domain", "storage"))
def test_bytes_need_a_blob_and_a_binary_domain(
    tmp_path: Path, property_name: str
) -> None:
    source = sqlite.source_entry("orders", sqlite.BLOB_FIELDS)
    field = source["fields"][1]["representation"]
    field[property_name] = sqlite.REPRESENTATIONS["Text"][property_name]
    status, document = emit(
        tmp_path,
        "query result:\n    from orders\n    select x\n",
        sqlite.contract(source),
        sqlite.BLOB_HEADER,
    )
    assert status == "BLOCKED"
    assert details(document) == [("PIE-B1002", "contract_storage_mismatch")]


def test_uuid_fields_and_parameters_share_only_the_uuid_representation(
    tmp_path: Path,
) -> None:
    source = sqlite.source_entry(fields=sqlite.UUID_FIELDS)
    status, document = emit(
        tmp_path / "ok", sqlite.UUID_QUERY, sqlite.contract(source), sqlite.UUID_HEADER
    )
    assert status == "VERIFIED", document
    assert [col["representation"] for col in document["columns"][:2]] == [
        source["fields"][1]["representation"]
    ] * 2
    assert [
        (use["server_index"], use["physical_type"])
        for use in document["parameter_uses"]
    ] == [(1, "sqlite_uuid_blob")] * 4
    for key in ("domain", "storage"):
        wrong = sqlite.source_entry(fields=sqlite.UUID_FIELDS)
        wrong["fields"][1]["representation"][key] = sqlite.REPRESENTATIONS["Bytes"][key]
        status, document = emit(
            tmp_path / key,
            sqlite.UUID_QUERY,
            sqlite.contract(wrong),
            sqlite.UUID_HEADER,
        )
        assert status == "BLOCKED"
        assert details(document) == [("PIE-B1002", "contract_storage_mismatch")]


_LOW, _MIDDLE, _HIGH = bytes(16), b"\x80" + bytes(15), b"\xff" * 16


@pytest.mark.parametrize(
    ("clause", "rows"),
    [
        ("select id\n    order by u, id", [(3,), (4,), (6,), (1,), (2,), (5,)]),
        (
            "select id\n    order by u desc nulls last, id",
            [(1,), (4,), (6,), (3,), (2,), (5,)],
        ),
        (
            "select distinct u\n    order by u",
            [(_LOW,), (_MIDDLE,), (_HIGH,), (None,)],
        ),
        ("select c = count(u), d = count_distinct(u)", [(4, 3)]),
        (
            "group by u\n    select u, c = count()\n    order by u",
            [(_LOW, 1), (_MIDDLE, 2), (_HIGH, 1), (None, 2)],
        ),
        (
            'group by u\n    select u, c = count(), low = u < "80000000-0000-0000-0000-000000000000"\n'
            '    having u != "ffffffff-ffff-ffff-ffff-ffffffffffff"\n    order by u',
            [(_LOW, 1, 1), (_MIDDLE, 2, 0)],
        ),
        (
            "let k = coalesce(u, u)\n    group by k\n    select k, c = count()\n"
            "    having c > 1\n    order by k",
            [(_MIDDLE, 2), (None, 2)],
        ),
        (
            "select id, n = row_number() window(partition by u order by id)\n    order by id",
            [(1, 1), (2, 1), (3, 1), (4, 1), (5, 2), (6, 2)],
        ),
        (
            "select id, n = rank() window(order by u)\n    order by id",
            [(1, 4), (2, 5), (3, 1), (4, 2), (5, 5), (6, 2)],
        ),
        (
            "select id, n = count(u) window(order by id)\n    order by id",
            [(1, 1), (2, 1), (3, 2), (4, 3), (5, 3), (6, 4)],
        ),
        (
            "where any(r.u == orders.u for r in orders)\n"
            "    select id\n    order by u desc, id",
            [(1,), (4,), (6,), (3,)],
        ),
    ],
)
def test_uuids_order_and_group_by_their_bytes(
    tmp_path: Path, clause: str, rows: list[tuple[Any, ...]]
) -> None:
    status, document = emit(
        tmp_path,
        f"query result:\n    from orders\n    {clause}\n",
        sqlite.contract(sqlite.source_entry(fields=sqlite.UUID_FIELDS)),
        sqlite.UUID_HEADER,
    )
    assert status == "VERIFIED", document
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE orders (id INTEGER NOT NULL, u BLOB) STRICT")
        stored = [_HIGH, None, _LOW, _MIDDLE, None, _MIDDLE]
        connection.executemany(
            "INSERT INTO orders VALUES (?, ?)", list(enumerate(stored, 1))
        )
        assert connection.execute(document["sql"]).fetchall() == rows


@pytest.mark.parametrize("function", ("first", "last"))
def test_a_uuid_is_no_aggregated_value(tmp_path: Path, function: str) -> None:
    status, document = emit(
        tmp_path,
        f"query result:\n    from orders\n    select v = {function}(u, order by id)\n",
        sqlite.contract(sqlite.source_entry(fields=sqlite.UUID_FIELDS)),
        sqlite.UUID_HEADER.replace("| None\n", "| None\n    key = unique(id)\n"),
    )
    assert status == "BLOCKED"
    assert ("PIE-B1003", "aggregate_not_admitted") in details(document)


UUID_TESTS: dict[str, Callable[[bytes | None, bytes], bool]] = {
    "{u} < p": lambda u, p: u is not None and u < p,
    "p > {u}": lambda u, p: u is not None and u < p,
    "p <= {u} <= p": lambda u, p: u == p,
    "{u} in (p, p)": lambda u, p: u == p,
    "{u} not in (p,)": lambda u, p: u not in (None, p),
    "same_value({u}, p)": lambda u, p: u == p,
    "coalesce({u}, p) == p": lambda u, p: u in (None, p),
    "nullif({u}, p) is None": lambda u, p: u in (None, p),
    "(p if {u} is None else {u}) != p": lambda u, p: u not in (None, p),
    "({u} == p) is None": lambda u, p: u is None,
}
UUID_PLACES = {
    "where": "    where {orders}\n    select id\n",
    "let": "    let found = {orders}\n    where not (found is None) and found\n    select id\n",
    "on": "    let r = orders\n    inner join r on r.id == orders.id and {r}\n"
    "    select r.id\n",
    "any": "    where any(r.id == orders.id and {r} for r in orders)\n    select id\n",
    "qualify": "    select:\n        id\n        n = rank() window(order by id)\n"
    "    qualify n > 0 and {orders}\n",
    "filter": "    group by id\n    select:\n        id\n        n = sum(1 for r in group if {r})\n"
    "    having n > 0\n",
}


@pytest.mark.parametrize("place", UUID_PLACES)
@pytest.mark.parametrize(
    ("test", "written"),
    [(test, False) for test in UUID_TESTS]
    # A text beside a value of a `coalesce`, a `nullif` or a conditional stays a Text.
    + [(t, True) for t in UUID_TESTS if not re.search("coalesce|nullif| if ", t)],
)
def test_every_condition_takes_the_tests_of_a_uuid(
    tmp_path: Path, test: str, place: str, written: bool
) -> None:
    """The other UUID is a parameter, or the text that spells it beside the UUID."""
    alias = "r" if "{r}" in UUID_PLACES[place] else "orders"
    column = "r.u" if alias == "r" else "orders.u" if place == "on" else "u"
    condition = test.format(u=column)
    if written:
        condition = re.sub(r"\bp\b", f'"{uuid.UUID(bytes=_MIDDLE)}"', condition)
    body = UUID_PLACES[place].format_map({alias: condition})
    status, document = emit(
        tmp_path,
        f"query result{'' if written else '(p: UUID)'}:\n    from orders\n{body}",
        sqlite.contract(sqlite.source_entry(fields=sqlite.UUID_FIELDS)),
        sqlite.UUID_HEADER,
    )
    assert status == "VERIFIED", document
    middle = b"\x80" + bytes(15)
    rows = [
        (1, b"\xff" * 16),
        (2, None),
        (3, bytes(16)),
        (4, middle),
        (5, None),
        (6, middle),
    ]
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE orders (id INTEGER NOT NULL, u BLOB) STRICT")
        connection.executemany("INSERT INTO orders VALUES (?, ?)", rows)
        values = [] if written else [middle]
        found = connection.execute(document["sql"], values).fetchall()
    kept = [i for i, u in rows if UUID_TESTS[test](u, middle)]
    assert sorted(row[0] for row in found) == kept


@pytest.mark.parametrize(
    "value",
    [
        "u is None",
        "u is not None",
        "u == u",
        "u != p",
        "1 if u is None else 0",
        "1 if u == p else 0",
    ],
)
def test_a_test_of_a_uuid_is_an_order_key(tmp_path: Path, value: str) -> None:
    head = f"query result{'(p: UUID)' if 'p' in value else ''}:\n    from orders\n"
    low, high = bytes(15) + b"\1", b"\xff" * 16
    rows = [(1, high), (2, None), (3, low), (4, high), (5, None)]
    found = {}
    for name, tail in {
        "item": f"    select:\n        id\n        v = {value}\n",
        "name": f"    select:\n        id\n        v = {value}\n    order by v desc, id\n",
        "hidden": f"    select id\n    order by {value} desc, id\n",
    }.items():
        status, document = emit(
            tmp_path / name,
            head + tail,
            sqlite.contract(sqlite.source_entry(fields=sqlite.UUID_FIELDS)),
            sqlite.UUID_HEADER,
        )
        assert status == "VERIFIED", document
        with closing(sqlite3.connect(":memory:")) as connection:
            connection.execute(
                "CREATE TABLE orders (id INTEGER NOT NULL, u BLOB) STRICT"
            )
            connection.executemany("INSERT INTO orders VALUES (?, ?)", rows)
            values = [low] * ("p" in value)
            found[name] = connection.execute(document["sql"], values).fetchall()
    expected = _descending(found["item"])
    assert [row[0] for row in found["name"]] == expected
    assert [row[0] for row in found["hidden"]] == expected


# `check` names a key that is wrong, such as `lower(amount)` (PIE-S2104).
@pytest.mark.parametrize("key", ["None is None", "year(None)"])
def test_an_order_key_without_a_type_is_named(tmp_path: Path, key: str) -> None:
    body = f"query result:\n    from orders\n    select id\n    order by {key}, id\n"
    status, document = emit(tmp_path, body)
    assert status == "BLOCKED"
    assert details(document) == [("PIE-B1003", "order_by_evidence_missing")]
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
    root = tmp_path / "project"
    status, document = emit(tmp_path, body)
    assert (status, details(document)) == ("BLOCKED", [])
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


@pytest.mark.parametrize(
    ("body", "sql", "form"),
    [
        (sqlite.PROJECTION, sqlite.PROJECTION_SQL, "v1"),
        (FILTERED, FILTERED_SQL, "v2"),
        (GROUPED, GROUPED_SQL, "v1"),
        (
            "query result:\n    from orders\n    select:\n        c = count()\n"
            "        hi = max(id)\n",
            "SELECT COUNT(*) AS `c`, MAX(`s0`.`id`) AS `hi`"
            " FROM `main`.`orders` AS `s0`",
            "v1",
        ),
        (
            "query result(t: Text, p: Float):\n    from orders\n"
            '    where t <= note and p == price and note < "m"\n'
            "    select:\n        id\n",
            "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
            " WHERE ((?1 COLLATE BINARY <= `s0`.`note`) AND (?2 = `s0`.`price`))"
            " AND (`s0`.`note` COLLATE BINARY < 'm')",
            "v2",
        ),
    ],
)
def test_tier1_forms_emit_their_sql(
    tmp_path: Path, body: str, sql: str, form: str
) -> None:
    status, document = emit(tmp_path, body)
    assert (status, document["format"], document["sql"]) == (
        "VERIFIED",
        f"pietto.sql-emission.{form}",
        sql,
    )
    assert document["target"]["family"] == "sqlite"
    # The ranges cover the statement byte for byte, in order.
    ranges = document["ranges"]
    assert [r["start"] for r in ranges] == [0] + [r["end"] for r in ranges[:-1]]
    assert ranges[-1]["end"] == len(sql.encode("utf-8"))


@pytest.mark.parametrize(
    ("body", "sql"),
    [
        (
            "query result:\n    from orders\n"
            "    where any(c.id == orders.id for c in customers)\n"
            "    select:\n        id\n",
            "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` WHERE EXISTS"
            " (SELECT 1 FROM `main`.`customers` AS `s1` WHERE `s1`.`id` = `s0`.`id`)",
        ),
        (
            "query result:\n    from orders\n"
            "    where not any(c.id == orders.amount and c.vip for c in customers)\n"
            "    select:\n        id\n",
            "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` WHERE NOT EXISTS"
            " (SELECT 1 FROM `main`.`customers` AS `s1`"
            " WHERE (`s1`.`id` = `s0`.`amount`) AND `s1`.`vip`)",
        ),
        (
            "query result:\n    from orders\n    select:\n        id\n"
            "        known = any(c.id == orders.id"
            " and any(o.amount == c.id for o in orders) for c in customers)\n",
            "SELECT `s0`.`id` AS `id`, EXISTS (SELECT 1 FROM `main`.`customers` AS `s1`"
            " WHERE (`s1`.`id` = `s0`.`id`) AND EXISTS (SELECT 1 FROM `main`.`orders`"
            " AS `s2` WHERE `s2`.`amount` = `s1`.`id`)) AS `known`"
            " FROM `main`.`orders` AS `s0`",
        ),
        (
            "query result:\n    from orders\n    let c = customers\n"
            "    inner join c on c.id == orders.id\n"
            "    where any(o.amount == c.id and o.note == c.name for o in orders)\n"
            "    select:\n        orders.id\n",
            "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
            " INNER JOIN `main`.`customers` AS `s1` ON `s1`.`id` = `s0`.`id`"
            " WHERE EXISTS (SELECT 1 FROM `main`.`orders` AS `s2`"
            " WHERE (`s2`.`amount` = `s1`.`id`)"
            " AND (`s2`.`note` COLLATE BINARY = `s1`.`name`))",
        ),
        (
            "query result:\n    from orders\n    let c = customers\n"
            "    left join c on OC(orders, c)\n"
            "    select:\n        orders.id\n        c.name\n\n"
            "relationship OC(o: Order, c: Customer): o.amount == c.id\n",
            "SELECT `s0`.`id` AS `id`, `s1`.`name` AS `name` FROM `main`.`orders` AS `s0`"
            " LEFT JOIN `main`.`customers` AS `s1` ON `s0`.`amount` = `s1`.`id`",
        ),
    ],
)
def test_any_and_a_relationship_call_write_exists_and_the_body(
    tmp_path: Path, body: str, sql: str
) -> None:
    """Each `any(...)` reads its source in an EXISTS of its own, with the next
    alias, and an `on` writes its relationship's body."""
    status, document = emit(
        tmp_path, body, sqlite.joined_contract(), sqlite.JOINED_HEADER
    )
    assert (status, document["sql"]) == ("VERIFIED", sql), document


LATE = """
table late:
    from customers
    where vip
    select id
"""
BIG_ORDERS = """
table big_orders:
    from orders
    where amount > 0
    select:
        id
        amount
        note
"""


@pytest.mark.parametrize(
    ("body", "sql"),
    [
        (
            "query result:\n    from orders\n"
            "    where any(l.id == orders.id for l in late)\n"
            "    select:\n        id\n" + LATE,
            "WITH `q0` AS MATERIALIZED (SELECT `s0`.`id` AS `c0`"
            " FROM `main`.`customers` AS `s0` WHERE `s0`.`vip`)"
            " SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
            " WHERE EXISTS (SELECT 1 FROM `q0` AS `s1`"
            " WHERE `s1`.`c0` = `s0`.`id`)",
        ),
        # The source that the any(...) reads is declared before the FROM source.
        (
            "query result:\n    from customers\n"
            "    where any(o.id == customers.id for o in big_orders)\n"
            "    select:\n        id\n" + BIG_ORDERS,
            "WITH `q0` AS MATERIALIZED (SELECT `s0`.`id` AS `c0`"
            " FROM `main`.`orders` AS `s0` WHERE `s0`.`amount` > 0)"
            " SELECT `s0`.`id` AS `id` FROM `main`.`customers` AS `s0`"
            " WHERE EXISTS (SELECT 1 FROM `q0` AS `s1`"
            " WHERE `s1`.`c0` = `s0`.`id`)",
        ),
        (
            "query result:\n    from orders\n"
            "    where any(b.id == orders.id for b in big_orders)"
            " and any(l.id == orders.id for l in late)\n"
            "    select:\n        id\n" + BIG_ORDERS + LATE,
            "WITH `q0` AS MATERIALIZED (SELECT `s0`.`id` AS `c0`"
            " FROM `main`.`orders` AS `s0` WHERE `s0`.`amount` > 0),"
            " `q1` AS MATERIALIZED (SELECT `s0`.`id` AS `c0`"
            " FROM `main`.`customers` AS `s0` WHERE `s0`.`vip`)"
            " SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
            " WHERE EXISTS (SELECT 1 FROM `q0` AS `s1`"
            " WHERE `s1`.`c0` = `s0`.`id`)"
            " AND EXISTS (SELECT 1 FROM `q1` AS `s2` WHERE `s2`.`c0` = `s0`.`id`)",
        ),
    ],
)
def test_an_any_over_a_table_or_query_reads_its_relation(
    tmp_path: Path, body: str, sql: str
) -> None:
    status, document = emit(
        tmp_path, body, sqlite.joined_contract(), sqlite.JOINED_HEADER
    )
    assert (status, document.get("sql")) == ("VERIFIED", sql), document


VIPS = 'source vips: Customer = sqlite.table("vips")\n'


def test_a_let_holds_the_any_tests_of_two_queries(tmp_path: Path) -> None:
    body = (
        "query result:\n    from orders\n"
        "    let vip = any(v.id == orders.id for v in vips)\n"
        "    let known = any(c.id == orders.id for c in customers)\n"
        "    where vip and not known\n    select:\n        id\n"
    )
    document = sqlite.contract(
        sqlite.source_entry(),
        sqlite.source_entry("customers", sqlite.CUSTOMER_FIELDS),
        sqlite.source_entry("vips", sqlite.CUSTOMER_FIELDS),
    )
    status, result = emit(tmp_path, body, document, sqlite.JOINED_HEADER + VIPS)
    assert status == "VERIFIED", details(result)
    with closing(sqlite3.connect(":memory:")) as connection:
        for table, ids in {
            "orders": (1, 2, 3),
            "vips": (1, 2, 4),
            "customers": (2, 3),
        }.items():
            connection.execute(f"CREATE TABLE {table} (id)")
            connection.executemany(
                f"INSERT INTO {table} VALUES (?)", [(i,) for i in ids]
            )
        assert connection.execute(result["sql"]).fetchall() == [(1,)]


@pytest.mark.parametrize(
    ("body", "sql"),
    [
        (
            "query result:\n    from big_orders\n"
            "    where any(c.id == big_orders.id for c in customers)\n"
            "    select:\n        id\n",
            "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
            " WHERE (`s0`.`amount` > 0) AND EXISTS (SELECT 1 FROM"
            " `main`.`customers` AS `s1` WHERE `s1`.`id` = `s0`.`id`)",
        ),
        (
            "query noted:\n    from big_orders\n    where note is not None\n"
            "    select:\n        id\n        amount\n\n"
            "query result:\n    from noted\n"
            "    where not any(c.id == noted.amount and c.vip for c in customers)\n"
            "    select:\n        id\n"
            "        seen = any(o.amount == noted.id for o in orders)\n",
            "SELECT `s0`.`id` AS `id`, EXISTS (SELECT 1 FROM `main`.`orders` AS `s2`"
            " WHERE `s2`.`amount` = `s0`.`id`) AS `seen` FROM `main`.`orders` AS `s0`"
            " WHERE ((`s0`.`amount` > 0) AND (`s0`.`note` IS NOT NULL))"
            " AND (NOT EXISTS (SELECT 1 FROM `main`.`customers` AS `s1`"
            " WHERE (`s1`.`id` = `s0`.`amount`) AND `s1`.`vip`))",
        ),
    ],
)
def test_any_beside_a_path_that_renames_and_filters_reads_its_own_source(
    tmp_path: Path, body: str, sql: str
) -> None:
    """A source that only `any(...)` reads is no step of the path, whose
    WHEREs come first."""
    status, document = emit(
        tmp_path, body, sqlite.joined_contract(), sqlite.JOINED_HEADER + BIG_ORDERS
    )
    assert (status, document["sql"]) == ("VERIFIED", sql), document


CIVIL_FIELDS = (
    ("id", "Int", False),
    ("k", "Int", True),
    ("d", "Date", True),
    ("ts", "Timestamp", True),
    ("t", "Text", True),
)
CIVIL_HEADER = """shape Event:
    id: Int
    k: Int | None
    d: Date | None
    ts: Timestamp | None
    t: Text | None
    event_key = unique(id)

source events: Event = sqlite.table("events")
"""


@pytest.mark.parametrize(
    ("body", "sql"),
    [
        (
            'query result:\n    from events\n    where "2024-02-29" <= d < "2024-03-01"'
            ' or ts >= "2024-02-29 23:59:59.5"\n    select:\n        id\n',
            "SELECT `s0`.`id` AS `id` FROM (SELECT `s0`.`id`,"
            " `s0`.`d` COLLATE BINARY AS `d`, `s0`.`ts` COLLATE BINARY AS `ts`"
            " FROM `main`.`events` AS `s0`) AS `s0`"
            " WHERE (('2024-02-29' <= `s0`.`d`) AND (`s0`.`d` < '2024-03-01'))"
            " OR (`s0`.`ts` >= '2024-02-29 23:59:59.500000')",
        ),
        (
            'query result:\n    from events\n    where d in ("2024-02-29", "1000-01-01")'
            ' and "2024-01-01 00:00:00" <= ts <= "9999-12-31 23:59:59.499999"\n'
            "    select:\n        id\n",
            "SELECT `s0`.`id` AS `id` FROM `main`.`events` AS `s0`"
            " WHERE (`s0`.`d` COLLATE BINARY IN ('2024-02-29', '1000-01-01'))"
            " AND (`s0`.`ts` COLLATE BINARY BETWEEN '2024-01-01 00:00:00.000000'"
            " AND '9999-12-31 23:59:59.499999')",
        ),
        (
            "query result:\n    from events\n    group by d\n    select:\n        d\n"
            "        n = count(ts)\n        first_at = min(ts)\n"
            "        last_at = max(ts)\n    order by last_at desc\n",
            "SELECT `s0`.`d` AS `d`, COUNT(`s0`.`ts`) AS `n`,"
            " MIN(`s0`.`ts` COLLATE BINARY) AS `first_at`,"
            " MAX(`s0`.`ts` COLLATE BINARY) AS `last_at` FROM `main`.`events` AS `s0`"
            " GROUP BY `s0`.`d` COLLATE BINARY"
            " ORDER BY MAX(`s0`.`ts` COLLATE BINARY) COLLATE BINARY DESC NULLS LAST",
        ),
        (
            "query result:\n    from events\n    where ts is not None\n    group by k\n"
            "    select:\n        k\n        latest = last(t, order by ts, id)\n",
            "SELECT `s0`.`k` AS `k`, MAX(CASE WHEN `__pietto_rank_1` = 1"
            " THEN `s0`.`t` END) AS `latest` FROM (SELECT `k`, `t`,"
            " ROW_NUMBER() OVER (PARTITION BY `s0`.`k` ORDER BY `s0`.`ts` COLLATE BINARY"
            " DESC NULLS FIRST, `s0`.`id` DESC NULLS FIRST) AS `__pietto_rank_1`"
            " FROM `main`.`events` AS `s0` WHERE `s0`.`ts` IS NOT NULL) AS `s0`"
            " GROUP BY `s0`.`k`",
        ),
        (
            "query result:\n    from events\n    select:\n        id\n"
            "        r = rank() window(partition by d order by ts desc)\n",
            "SELECT `s0`.`id` AS `id`, RANK() OVER (PARTITION BY `s0`.`d` COLLATE BINARY"
            " ORDER BY `s0`.`ts` COLLATE BINARY DESC NULLS LAST) AS `r`"
            " FROM `main`.`events` AS `s0`",
        ),
    ],
)
def test_civil_values_compare_group_and_order_by_their_fixed_width_text(
    tmp_path: Path, body: str, sql: str
) -> None:
    """A `Text` literal beside a `Date` or `Timestamp` is the value it spells,
    written as the stored values' fixed-width text."""
    contract = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
    status, document = emit(tmp_path, body, contract, CIVIL_HEADER)
    assert (status, document["sql"]) == ("VERIFIED", sql), document


@pytest.mark.parametrize("flag", (True, False))
def test_guarded_or_preserves_the_subjects_of_its_operators(
    tmp_path: Path, flag: bool
) -> None:
    test = (
        "(id == 1 and tn > ts) or (k == 2 and tn > ts)"
        " or (id == 3 and k == 4 and tn > ts)"
    )
    tables = f"""
table late:
    from events
    select id, k, tn = ts, ts = ts + hours(1)
table later:
    from late
    select id, k, tn, ts = ts + hours(1)
table flagged:
    from later
    select id, own = {test}
"""
    contract = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
    rows = "flagged\n    where own" if flag else f"later\n    where {test}"
    body = f"query result:\n    from {rows}\n    select id\n"
    status, document = emit(tmp_path, body, contract, CIVIL_HEADER + tables)
    assert status == "VERIFIED", document
    sql = document["sql"].encode()

    def subjects(operator: bytes) -> list[int]:
        return [
            token["subject"]["position"]
            for token in document["ranges"]
            if token["role"] == "operator"
            and sql[token["start"] : token["end"]] == operator
        ]

    # Guards repeat earlier arms, keeping the same subjects on their copies.
    arms = subjects(b" AND ")
    chain = subjects(b" OR ")
    assert len(arms) > len(set(arms)) == test.count(" and ")
    assert len(set(chain)) == test.count(" or ")
    assert set(arms).isdisjoint(chain)


@pytest.mark.parametrize("field", ("d", "ts"))
@pytest.mark.parametrize("kind", ("inner", "left", "right", "full"))
def test_same_value_of_civil_values_joins(
    tmp_path: Path, field: str, kind: str
) -> None:
    contract = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
    body = (
        "query result:\n    from events\n    let other = events\n"
        f"    {kind} join other on same_value(events.{field}, other.{field})\n"
        "    select a = events.id, b = other.id\n"
    )
    status, document = emit(tmp_path, body, contract, CIVIL_HEADER)
    assert status == "VERIFIED", document
    first, second = f"`s0`.`{field}`", f"`s1`.`{field}`"
    same = "COLLATE BINARY IS NOT DISTINCT FROM"
    test = f"{first if kind == 'inner' else f'(+{first})'} {same} {second}"
    assert document["sql"].endswith(
        f" {kind.upper()} JOIN `main`.`events` AS `s1` ON {test}"
    )


@pytest.mark.parametrize(
    ("fields", "header", "left", "right"),
    [
        (sqlite.BLOB_FIELDS, sqlite.BLOB_HEADER, "x", "y"),
        (sqlite.UUID_FIELDS, sqlite.UUID_HEADER, "u", "u"),
    ],
)
def test_same_value_of_stored_bytes_and_uuids(
    tmp_path: Path, fields: Any, header: str, left: str, right: str
) -> None:
    body = (
        f"query result:\n    from orders\n    where same_value({left}, {right})\n"
        f"    select a = id, b = same_value({right}, {left})\n"
    )
    contract = sqlite.contract(sqlite.source_entry(fields=fields))
    status, document = emit(tmp_path, body, contract, header)
    assert status == "VERIFIED", document
    one, other = f"`s0`.`{left}`", f"`s0`.`{right}`"
    assert f" WHERE {one} IS NOT DISTINCT FROM {other}" in document["sql"]
    assert f"{other} IS NOT DISTINCT FROM {one} AS `b`" in document["sql"]


@pytest.mark.parametrize(
    ("test", "kept"),
    [
        ("d == ts", [1]),
        ("ts != d", [2, 3]),
        ("d < ts", [2]),
        ("d <= ts <= d", [1]),
        ('"2024-02-29" <= d <= ts', [1, 2]),
        ('d <= "2024-02-29" <= ts', [1, 2]),
        ('ts <= d <= "2024-02-29"', [1, 3]),
        ('not (ts <= d <= "2024-02-28")', [1, 2, 3, 4]),
        ('d <= "2024-02-29 00:00:00.000001" <= ts', [2]),
        ('ts <= d <= "2024-02-28 23:59:59.999999"', []),
        ("same_value(d, ts)", [1, 6]),
        ("coalesce(d == ts, k == 2)", [1, 5, 6]),
    ],
)
@pytest.mark.parametrize("place", ("where", "on", "any"))
def test_a_date_is_the_midnight_that_begins_it(
    tmp_path: Path, place: str, test: str, kept: list[int]
) -> None:
    """Beside a Timestamp, on SQLite as on the other targets."""
    inner = re.sub(r"\b(d|ts|k)\b", r"o.\1", test)
    body = {
        "where": f"    where {test}\n    select id\n",
        "on": f"    let o = events\n    inner join o on o.id == events.id and {inner}\n"
        "    select o.id\n",
        "any": f"    where any(o.id == events.id and {inner} for o in events)\n    select id\n",
    }[place]
    contract = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
    body = f"query result:\n    from events\n{body}"
    status, document = emit(tmp_path, body, contract, CIVIL_HEADER)
    assert status == "VERIFIED", document
    day, midnight = "2024-02-29", "2024-02-29 00:00:00.000000"
    rows = [
        (1, 1, day, midnight),
        (2, 1, day, "2024-02-29 00:00:00.000001"),
        (3, 1, day, "2024-02-28 23:59:59.999999"),
        (4, 1, day, None),
        (5, 2, None, midnight),
        (6, 2, None, None),
    ]
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE events (id INTEGER, k INTEGER, d, ts, t)")
        connection.executemany("INSERT INTO events VALUES (?, ?, ?, ?, NULL)", rows)
        found = connection.execute(document["sql"]).fetchall()
    assert sorted(row[0] for row in found) == kept


@pytest.mark.parametrize(
    "test",
    (
        'd < "2024-3-01"',
        'ts < "2024-02-29T00:00:00"',
        # A Date alone beside a Timestamp, in a chain that is no inclusive one of the two too.
        'd < "2024-02-29" < ts',
        'ts >= "2024-02-29" >= d',
        '"2024-02-29" <= ts <= d',
    ),
)
def test_a_text_literal_that_spells_no_civil_value_is_refused(
    tmp_path: Path, test: str
) -> None:
    contract = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
    body = f"query result:\n    from events\n    where {test}\n"
    status, document = emit(
        tmp_path, body + "    select:\n        id\n", contract, CIVIL_HEADER
    )
    assert status == "BLOCKED"
    assert details(document) == [("PIE-B1003", "expression_not_admitted")]


@pytest.mark.parametrize(
    ("body", "civil", "expected"),
    [
        (
            "query result:\n    let near:\n        capture orders\n"
            "        from customers\n        where customers.id == orders.id\n"
            "        select:\n            id\n"
            "    from orders\n    where exists near\n    select:\n        id\n",
            False,
            {
                "query_shape_not_admitted": "read or join sqlite.table sources, VALUES"
                " relations, tables and queries. Test the rows of a let with capture"
                " lines with any(...) instead, such as any(i.k == a.k and i.n > 1 for i"
                " in items). For a collected list join the rows and read them flat. Under"
                " distinct, select Int, Decimal, Text, Bool, Float, Date, Timestamp, Instant,"
                " Duration or UUID values",
            },
        ),
        (
            'query result:\n    from orders\n    where matches(note, "a")\n'
            "    select:\n        id\n",
            False,
            {
                "expression_not_admitted": "use comparisons of two values of one"
                " type or of two numbers, two of them for an Int or a Decimal between one and"
                " a Float, logical and NULL tests, supported scalar calls, +, -, *, / and % of two Int"
                " values or of a Decimal and a Decimal or Int value, or +, -, * and / of a"
                " Float with a Float or an Int. Add and subtract times and Durations, and"
                " multiply or divide a Duration by an Int, without a literal None. Float(x)"
                " converts a Decimal. In an"
                " aggregate argument use +, - and * of"
                " fields and number literals. Compare a Date or Timestamp"
                " with the other of the two or"
                " with a Text literal that spells one value (YYYY-MM-DD, YYYY-MM-DD"
                " HH:MM:SS[.ffffff]), a UUID with one that spells it,"
                " and Bytes fields with == or !=. Instead of matches(...)"
                " or a like with another pattern use like with a literal pattern, contains,"
                " starts_with or ends_with. For round(x) of a Float test the bounds of x."
                " A query that"
                " in reads has one column. One that scalar reads has at most one row:"
                " aggregate it without group by or give it an order by a unique key and"
                " limit 1. Write a number literal in arithmetic with at most 18 digits, the decimal places of the value beside it"
                " included",
            },
        ),
        (
            "query result:\n    from events\n    group by k\n"
            "    select:\n        k\n        n = count_distinct(d, k)\n",
            True,
            {
                "aggregate_not_admitted": "use count or count_distinct of a value that is"
                " not Bytes, min or max of a number, Date, Timestamp, Instant or"
                " Duration, avg or sum of an Int, Decimal, Float or Duration, median or quantile of an Int"
                " field, a Decimal or a Float, or a group"
                " test, filtered count or"
                " filtered Int sum. Select first and last of one sqlite.table source"
                " in a query where no where, group by or other aggregate"
                " reads a computed let. Their value has a type other than Bytes or"
                " UUID, and their order and the group by keys cover a unique key of"
                " fields declared without None. Select count_distinct of several fields"
                " as the only output of a query without group by",
            },
        ),
    ],
)
def test_a_refusal_names_the_way_that_works(
    tmp_path: Path, body: str, civil: bool, expected: dict[str, str]
) -> None:
    contract, header = (
        (sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS)), CIVIL_HEADER)
        if civil
        else (sqlite.joined_contract(), sqlite.JOINED_HEADER)
    )
    status, document = emit(tmp_path, body, contract, header)
    assert status == "BLOCKED"
    found = {b["subject"]["detail"]: b["suggestion"] for b in document["blockers"]}
    assert {detail: found[detail] for detail in expected} == expected


def test_a_bool_literal_is_not_read_as_a_name(tmp_path: Path) -> None:
    """SQLite reads TRUE and FALSE as a column or a result alias so named."""
    document = sqlite.contract()
    document["sources"][0]["fields"][1]["column"] = "true"
    body = "query result:\n    from orders\n    where ok == True\n"
    body += "    select:\n        TRUE = id\n        f = False\n"
    status, document = emit(tmp_path, body, document)
    assert (status, document["sql"]) == (
        "VERIFIED",
        "SELECT `s0`.`id` AS `TRUE`, 0 AS `f` FROM `main`.`orders` AS `s0`"
        " WHERE `s0`.`ok` = 1",
    )


def test_distinct_uses_each_visible_column_before_order_and_limit(
    tmp_path: Path,
) -> None:
    body = """query result:
    from orders
    where ok and id <= amount
    select distinct label = orders.note, price, ok, amount
    order by note, amount desc, price, ok
    limit 7
"""
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED"
    assert document["sql"] == (
        "SELECT DISTINCT +`s0`.`note` COLLATE BINARY AS `label`, `s0`.`price` + 0e0 AS `price`,"
        " `s0`.`ok` AS `ok`, `s0`.`amount` AS `amount` FROM `main`.`orders` AS `s0`"
        " WHERE `s0`.`ok` AND (`s0`.`id` <= `s0`.`amount`)"
        " ORDER BY `s0`.`note` COLLATE BINARY ASC NULLS LAST, `s0`.`amount` DESC NULLS LAST,"
        " `s0`.`price` ASC NULLS LAST, `s0`.`ok` ASC NULLS LAST LIMIT 7"
    )
    (token,) = [r for r in document["ranges"] if r["role"] == "distinct"]
    assert token["subject"] == {"kind": "distinct", "position": 0}
    assert document["sql"][token["start"] : token["end"]] == "DISTINCT "
    assert [
        (column["label"], column["nullable"], column["correspondence"]["field"])
        for column in document["columns"]
    ] == [
        ("label", True, 2),
        ("price", False, 4),
        ("ok", False, 3),
        ("amount", False, 1),
    ]


def test_distinct_preserves_left_join_occurrences(tmp_path: Path) -> None:
    body = """query result:
    from orders
    let c = customers
    left join c on orders.id == c.id
    select distinct oid = orders.id, cid = c.id, client = c.name
    order by orders.id, c.id
"""
    status, document = emit(
        tmp_path, body, sqlite.joined_contract(), sqlite.JOINED_HEADER
    )
    assert status == "VERIFIED"
    assert document["sql"] == (
        "SELECT DISTINCT `s0`.`id` AS `oid`, `s1`.`id` AS `cid`,"
        " `s1`.`name` COLLATE BINARY AS `client` FROM `main`.`orders` AS `s0`"
        " LEFT JOIN `main`.`customers` AS `s1` ON `s0`.`id` = `s1`.`id`"
        " ORDER BY `s0`.`id` ASC NULLS LAST, `s1`.`id` ASC NULLS LAST"
    )
    assert [
        (column["correspondence"]["source"]["name"], column["nullable"])
        for column in document["columns"]
    ] == [("orders", False), ("customers", True), ("customers", True)]


@pytest.mark.parametrize(
    ("clauses", "expected"),
    [
        (
            '    select distinct big = amount > 4, word = coalesce(note, "?")\n'
            "    order by big, word desc\n",
            [(0, "b"), (0, "a"), (1, "b"), (1, "?")],
        ),
        (
            "    let odd = amount % 2\n    select distinct odd, ok\n"
            "    order by odd desc, ok\n",
            [(1, 1), (0, 0)],
        ),
        (
            "    group by note, ok\n    select distinct ok, n = count()\n"
            "    order by n desc, ok\n    limit 2\n",
            [(1, 2), (0, 1)],
        ),
        (
            "    group by note, ok\n    select distinct low = min(price) * 0.0 + 1.0\n",
            [(1.0,)],
        ),
        (
            "    select distinct:\n        note\n"
            "        n = count() window(partition by note)\n"
            "    order by note\n",
            [("a", 2), ("b", 3), (None, 1)],
        ),
        # `-4.0 * 0.0` is a negative zero, which equals the other.
        ("    select distinct zero = price * 0.0\n", [(0.0,)]),
    ],
)
def test_distinct_compares_outputs_of_every_kind(
    tmp_path: Path, clauses: str, expected: list[tuple[Any, ...]]
) -> None:
    status, document = emit(tmp_path, "query result:\n    from orders\n" + clauses)
    assert status == "VERIFIED", document
    assert _groups(document["sql"], COMPUTED_ROWS) == expected


@pytest.mark.parametrize(
    ("flag", "key", "expected"),
    [
        # SQLite reads `+x AND 0` as the number of a column.
        ("c.id > 1 and False", "1", [(0, 1), (0, 5), (0, None)]),
        ("c.id > 1 and orders.ok and debug", "1", [(0, 1), (0, 5), (0, None)]),
        # A key that is no such number keeps its `+`.
        (
            "c.id > 1 and orders.ok",
            "+(`s1`.`id` > 1) AND `s0`.`ok`",
            [(0, 1), (1, 5), (0, None), (None, None)],
        ),
        (
            "False and c.id > 1",
            "+0 AND (`s1`.`id` > 1)",
            [(0, 1), (0, 5), (0, None)],
        ),
        (
            "c.id > 1 or False",
            "+(`s1`.`id` > 1) OR 0",
            [(0, 1), (1, 5), (None, None)],
        ),
    ],
)
def test_distinct_orders_by_a_flag_that_is_always_false(
    tmp_path: Path, flag: str, key: str, expected: list[tuple[Any, ...]]
) -> None:
    body = (
        "query result:\n    from orders\n    let c = customers\n"
        "    left join c on orders.id == c.id\n"
        f"    select distinct flag = {flag}, cid = c.id\n    order by cid, flag\n"
        "\ndebug: Bool = False\n"
    )
    status, document = emit(
        tmp_path, body, sqlite.joined_contract(), sqlite.JOINED_HEADER
    )
    assert status == "VERIFIED", details(document)
    assert document["sql"].endswith(
        f" ORDER BY `s1`.`id` ASC NULLS LAST, {key} ASC NULLS LAST"
    )
    assert _groups(document["sql"], COMPUTED_ROWS, customers=(1, 5)) == expected


def test_one_query_holds_every_clause(tmp_path: Path) -> None:
    """Each clause reads what the ones before it return, so the SQL has a SELECT for each step
    that SQL cannot write in the same one."""
    body = """query result:
    from orders
    let c = customers
    left join c on orders.id == c.id
    let known = c.id is not None
    where amount != 0 or known
    group by note, known
    select distinct:
        note
        n = count()
        total = sum(amount)
        place = rank() window(order by total desc)
    having total > 0
    qualify place <= 4 and row_number() window(order by note desc, total, n) < 4
    order by total desc, note, n, place
    limit 5
"""
    status, document = emit(
        tmp_path, body, sqlite.joined_contract(), sqlite.JOINED_HEADER
    )
    assert status == "VERIFIED", document
    assert _groups(document["sql"], COMPUTED_ROWS, customers=(1, 5)) == [
        ("b", 1, 7, 1),
        ("a", 1, 3, 4),
    ]


@pytest.mark.parametrize("name", ["d", "ts", "t"])
def test_distinct_compares_the_picks_of_text_dates_and_timestamps(
    tmp_path: Path, name: str
) -> None:
    body = (
        "query result:\n    from events\n    group by k\n    select distinct:\n"
        f"        v = first({name}, order by id)\n        w = last({name}, order by id)\n"
    )
    entry = sqlite.source_entry("events", CIVIL_FIELDS)
    status, document = emit(tmp_path, body, sqlite.contract(entry), CIVIL_HEADER)
    assert status == "VERIFIED", details(document)
    days = {"d": "2024-02-0{}", "ts": "2024-02-0{} 00:00:00.000000", "t": "day {}"}
    first, last = days[name].format(1), days[name].format(2)
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE events (id, k, d TEXT, ts TEXT, t TEXT)")
        connection.executemany(
            f"INSERT INTO events (id, k, {name}) VALUES (?, ?, ?)",
            [(n, n % 2, first if n < 3 else last) for n in range(1, 5)],
        )
        assert connection.execute(document["sql"]).fetchall() == [(first, last)]


def test_a_let_that_only_names_a_field_needs_no_relation(tmp_path: Path) -> None:
    body = """query result:
    from orders
    let word = note
    let same = word
    where same is not None
    group by same
    select same, last = first(amount, order by price desc, id)
    order by same
"""
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    assert "WITH" not in document["sql"]
    assert _groups(document["sql"], COMPUTED_ROWS) == [("a", -8), ("b", 0)]


@pytest.mark.parametrize("steps", (1, 2, 6, 9, 12))
@pytest.mark.parametrize(
    ("output", "kept"),
    [
        ("0 if ok == 0 else v", (20, 0, 20, 20, 20, 0)),
        ("v if ok != 0 else None", (20, None, 20, 20, 20, None)),
        ("0 if ok == 0 else (v if id > 3 else 7)", (7, 0, 7, 20, 20, 0)),
    ],
)
def test_a_let_fails_for_no_row_whose_conditional_takes_its_other_branch(
    tmp_path: Path, steps: int, output: str, kept: tuple[int | None, ...]
) -> None:
    """SQLite stores a relation that its reader does not take in, and then computes every let."""
    chain = "".join(f"    let v{i + 1} = v{i} + v{i} - v{i}\n" for i in range(steps))
    output = output.replace("v", f"v{steps}").replace("ok", "part")
    body = (
        "query result:\n    from orders\n    let part = 1 if ok else 0\n"
        f"    let v0 = 20 / part\n{chain}    select id, r = {output}\n    order by id\n"
    )
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    rows = _groups(document["sql"], COMPUTED_ROWS)
    assert rows == [(row[0], r) for row, r in zip(COMPUTED_ROWS, kept, strict=True)]


def test_a_let_with_only_conditional_reads_in_a_later_relation(tmp_path: Path) -> None:
    """Both reads must be accounted for. A NULL test asks for the else branch."""
    header = (
        sqlite.HEADER
        + """
table parts:
    from orders
    select id, note, ok, v0 = 100 / amount

"""
    )
    chain = "".join(f"    let v{i + 1} = v{i} + v{i} - v{i}\n" for i in range(9))
    body = (
        f"query result:\n    from parts\n{chain}"
        '    let hidden = note == "hide"\n'
        "    select id, x = 0 if hidden else v9, y = (v9 if id > 0 else 1) if ok else 2\n"
        "    order by id\n"
    )
    status, document = emit(tmp_path, body, header=header)
    assert status == "VERIFIED", details(document)
    rows = [(1, 0, "hide", 0, 0.0), (2, 5, None, 0, -0.0), (3, 4, "hide", 1, 1.5)]
    sql = document["sql"]
    assert _groups(sql, rows) == [(1, 0, 2), (2, 20, 2), (3, 0, 25)]
    for note, ok in [(None, 0), ("hide", 1)]:
        with pytest.raises(sqlite3.OperationalError, match="Int division by zero"):
            _groups(sql, [(1, 0, note, ok, 0.0)])


def test_a_let_fails_for_a_read_also_outside_a_branch(tmp_path: Path) -> None:
    body = """query result:
    from orders
    let v = 100 / amount
    select id, x = 0 if amount == 0 else v, y = v
"""
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    with pytest.raises(sqlite3.OperationalError, match="Int division by zero"):
        _groups(document["sql"], COMPUTED_ROWS)


def test_a_branch_guard_keeps_all_twelve_reads(tmp_path: Path) -> None:
    values = ", ".join(f"x{i} = {i} if amount == 0 else v3" for i in range(12))
    body = f"""query result:
    from orders
    let v0 = 100 / amount
    let v1 = v0 + v0 - v0
    let v2 = v1 + v1 - v1
    let v3 = v2 + v2 - v2
    select {values}
    order by id
"""
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    rows = [(1, 0, None, 0, 1.0), (2, 5, "x", 1, 0.5)]
    assert _groups(document["sql"], rows) == [tuple(range(12)), (20,) * 12]


def test_a_branch_guard_numbers_parameters_by_first_sql_read(tmp_path: Path) -> None:
    chain = "".join(f"    let v{i + 1} = v{i} + v{i} - v{i}\n" for i in range(6))
    body = (
        "query result(mark: Int, zero: Int):\n    from orders\n"
        f"    let v0 = 100 / amount\n{chain}"
        "    select id, m = mark, x = 0 if amount == zero else v6\n    order by id\n"
    )
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    uses = document["parameter_uses"]
    assert {(u["owner"]["parameter"], u["server_index"]) for u in uses} == {
        (0, 2),
        (1, 1),
    }
    rows = [(1, 0, None, 0, 1.0), (2, 5, "x", 1, 0.5)]
    assert _groups(document["sql"], rows, (0, 17)) == [(1, 17, 0), (2, 17, 20)]


def test_a_branch_guard_lists_a_count_of_its_test_once(tmp_path: Path) -> None:
    body = (
        "query result(start: Int):\n    from orders\n    let share = 100 / amount\n"
        '    select id, x = share if substr(note, start, 1) == "a" else 0\n'
    )
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    assert len(document["parameter_uses"]) == 2
    counts = [check["parameters"] for check in document["binding_obligations"]]
    assert counts == [[0]]


def test_a_branch_guard_that_can_fail_waits_for_its_filter(tmp_path: Path) -> None:
    chain = "".join(f"    let v{i + 1} = v{i} + v{i} - v{i}\n" for i in range(6))
    body = (
        "query result:\n    from orders\n"
        f"    let v0 = 100 / id\n{chain}"
        "    where amount != 0\n    select id, x = 0 if 1 / amount == 0 else v6\n"
    )
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    rows = [(1, 0, None, 0, 1.0), (2, 1, "x", 1, 0.5)]
    assert _groups(document["sql"], rows) == [(2, 50)]


@pytest.mark.parametrize(
    ("condition", "where", "limit"),
    [
        ("any(o.id == orders.id and o.amount == 0 for o in orders)", "", ""),
        ("seen", "", ""),
        ('any(o.id == orders.id and o.note == "hide" for o in orders)', "", ""),
        ("orders.amount == 0", "where any(o.id == orders.id for o in orders)", ""),
        ("orders.amount == 0", "", "limit 2"),
        ("orders.note is None", "where orders.amount != 0", ""),
    ],
)
def test_a_branch_guard_over_a_filtered_or_nested_read(
    tmp_path: Path, condition: str, where: str, limit: str
) -> None:
    chain = "".join(f"    let v{i + 1} = v{i} + v{i} - v{i}\n" for i in range(6))
    if condition == "seen":
        chain += (
            "    let seen = any(o.id == orders.id and o.amount == 0 for o in orders)\n"
        )
    body = (
        "query result:\n    from orders\n"
        f"    let v0 = 100 / amount\n{chain}    {where}\n"
        f"    select orders.id, x = 0 if {condition} else v6\n"
        f"    order by orders.id\n    {limit}\n"
    )
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    rows = [(1, 0, "hide", 0, 1.0), (2, 5, "x", 1, 0.5)]
    expected = [(2, 20)] if where == "where orders.amount != 0" else [(1, 0), (2, 20)]
    assert _groups(document["sql"], rows) == expected


def test_a_branch_guard_takes_the_place_of_an_any_that_nobody_reads(
    tmp_path: Path,
) -> None:
    """It knows the texts of its own input, not those of the input that had the place."""
    body = """query result:
    from fees
    select id, own = None if any(o.note == fees.note or o.id == fees.amount for o in orders) else fee
    order by id

table fees:
    from orders
    select:
        id
        amount
        note
        fee = amount * 1000
        known = any(c.id == orders.id for c in customers)
"""
    status, document = emit(
        tmp_path, body, sqlite.joined_contract(), sqlite.JOINED_HEADER
    )
    assert status == "VERIFIED", details(document)
    read = (
        "(SELECT `s1`.`id`, `s1`.`note` COLLATE BINARY AS `note` FROM `main`.`orders`"
    )
    assert document["sql"].count(read) == 2, document["sql"]
    rows = [(1, 5, None, 0, 1.0), (2, 1, None, 1, 0.5), (3, 7, "x", 1, 0.5)]
    assert _groups(document["sql"], rows) == [(1, 5000), (2, None), (3, None)]


def test_a_branch_guard_does_not_give_lpad_a_computed_argument(tmp_path: Path) -> None:
    body = """query result:
    from orders
    let v = 100 / amount
    let up = upper(note)
    select id, x = 0 if lpad(up, 4, "x") == "HIDE" else v
    order by id
"""
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    rows = [(1, 1, "hide", 0, 1.0), (2, 5, "x", 1, 0.5)]
    assert _groups(document["sql"], rows) == [(1, 0), (2, 20)]


def test_between_and_membership_number_parameters_in_sql_order(tmp_path: Path) -> None:
    body = """query result(lo: Int, hi: Int, word: Text | None):
    from orders
    where not (lo <= amount <= hi) or amount in (id, lo)
    select present = note in (word, "a"), outside = note not in ("a", word)
"""
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED"
    assert document["sql"] == (
        "SELECT `s0`.`note` COLLATE BINARY IN (?1, 'a') AS `present`, "
        "`s0`.`note` COLLATE BINARY NOT IN ('a', ?1) AS `outside` "
        "FROM `main`.`orders` AS `s0` WHERE (NOT (`s0`.`amount` BETWEEN ?2 AND ?3)) "
        "OR (`s0`.`amount` IN (`s0`.`id`, ?2))"
    )
    assert [
        (use["owner"]["parameter"], use["server_index"])
        for use in document["parameter_uses"]
    ] == [(2, 1), (2, 1), (0, 2), (1, 3), (0, 2)]


def test_conditional_numbering_follows_case_and_nested_text_collation(
    tmp_path: Path,
) -> None:
    body = """query result(yes: Text, no: Text, flag: Bool):
    from orders
    select v = nullif(yes if flag else no, note), z = coalesce(note, yes) == no
"""
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED"
    assert document["sql"] == (
        "SELECT NULLIF((CASE WHEN ?1 THEN ?2 ELSE ?3 END) COLLATE BINARY, `s0`.`note`) AS `v`, "
        "(COALESCE(`s0`.`note`, ?2)) COLLATE BINARY = ?3 AS `z` FROM `main`.`orders` AS `s0`"
    )
    assert [
        (use["owner"]["parameter"], use["server_index"])
        for use in document["parameter_uses"]
    ] == [(2, 1), (0, 2), (1, 3), (0, 2), (1, 3)]


@pytest.mark.parametrize(
    "pattern",
    ["suffix", '"\ufffd"', '"\ufffe"', '"\uffff"', '"' + "中" * 16667 + '"'],
    ids=["parameter", "replacement", "fffe", "ffff", "too-many-bytes"],
)
def test_like_needs_a_lossless_literal_glob(tmp_path: Path, pattern: str) -> None:
    body = f"query result(suffix: Text):\n    from orders\n    where note like {pattern}\n    select id\n"
    status, document = emit(tmp_path, body)
    assert status == "BLOCKED"
    assert details(document) == [("PIE-B1003", "expression_not_admitted")]


def test_suffix_and_like_read_the_subject_once_per_call(tmp_path: Path) -> None:
    body = """query result(word: Text):
    from orders
    select a = ends_with(word, note), b = word like "a!%*?[]!!'"
"""
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", document
    assert [
        (use["owner"]["parameter"], use["server_index"])
        for use in document["parameter_uses"]
    ] == [(0, 1), (0, 1)]
    assert "GLOB 'a%[*][?][[]]!'''" in document["sql"]


def test_replace_reads_again_a_replacement_that_an_empty_search_leaves_unread(
    tmp_path: Path,
) -> None:
    """SQLite's REPLACE of an empty text returns its first argument and reads no NULL
    replacement; the other targets give NULL."""
    body = """query result:
    from orders
    select:
        a = replace("ab", note, lower(note))
        b = replace(note, "", None)
        c = replace(note, "x", note)
        d = replace(note, note, "x")
"""
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", document
    assert document["sql"] == (
        "SELECT REPLACE('ab', `s0`.`note`, (LOWER(`s0`.`note`))) || "
        "SUBSTR((LOWER(`s0`.`note`)), 1, 0) AS `a`, "
        "REPLACE(`s0`.`note`, '', NULL) || SUBSTR(NULL, 1, 0) AS `b`, "
        "REPLACE(`s0`.`note`, 'x', `s0`.`note`) AS `c`, "
        "REPLACE(`s0`.`note`, `s0`.`note`, 'x') AS `d` FROM `main`.`orders` AS `s0`"
    )


def test_a_replacement_read_twice_holds_no_other_one(tmp_path: Path) -> None:
    """Each nesting would double the SQL of the innermost replacement."""
    body = "query result:\n    from orders\n    select a = {}\n"
    inner = "replace(note, note, note)"
    for name, value in (
        ("read once", f'replace(note, "x", {inner})'),
        ("the text", f"replace({inner}, note, note)"),
    ):
        status, document = emit(tmp_path / name, body.format(value))
        assert status == "VERIFIED", document

    value = f"replace(note, note, lower({inner}))"
    status, document = emit(tmp_path / "read twice", body.format(value))
    assert (status, details(document)) == (
        "BLOCKED",
        [("PIE-B1003", "expression_not_admitted")],
    )


def test_string_agg_keeps_both_directions_without_an_extra_tie_breaker(
    tmp_path: Path,
) -> None:
    body = """query result:
    from orders
    select words = string_agg(note, "|", order by note, note desc)
"""
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", document
    assert document["sql"] == (
        "SELECT STRING_AGG(`s0`.`note`, '|' ORDER BY `s0`.`note` COLLATE BINARY ASC NULLS LAST,"
        " `s0`.`note` COLLATE BINARY DESC NULLS LAST) AS `words` FROM `main`.`orders` AS `s0`"
    )


def test_string_agg_takes_a_computed_let_as_an_order_key(tmp_path: Path) -> None:
    """As a single file does, also one that is a constant or holds an `any(...)`."""
    body = """query result:
    from orders
    let far = abs(amount - 4)
    let kept = any(o.id == orders.id + 3 for o in orders)
    let one = 1
    select words = string_agg(note, "|", order by kept desc, one, far desc, id)
"""
    status, document = emit(tmp_path, body, _ranges(amount=(-9, 9), id=(0, 9)))
    assert status == "VERIFIED", document
    assert _groups(document["sql"], COMPUTED_ROWS) == [("a|a|b|b|b",)]


@pytest.mark.parametrize(
    ("tail", "kept"),
    [
        ("", 5),
        ("    order by s desc, note\n", 5),
        ("    order by s desc, note\n    limit 2\n", 3),
        ("    having s < 9\n    order by s desc, note\n    limit 2\n", 2),
    ],
)
def test_a_join_reads_a_table_that_groups_ranks_and_orders(
    tmp_path: Path, tail: str, kept: int
) -> None:
    """A project refused such a table beside a JOIN, which a single file joins."""
    body = f"""query result:
    from orders
    inner join totals on totals.note == orders.note
    select:
        orders.id
        s = coalesce(totals.s, 0)
        totals.place

table totals:
    from orders
    group by note
    select:
        note
        s = sum(amount)
        place = rank() window(order by s desc, note)
{tail}"""
    status, document = emit(tmp_path, body, _ranges(amount=(-9, 9), id=(0, 9)))
    assert status == "VERIFIED", document
    b = [(4, 14, 1), (5, 14, 1), (6, 14, 1)]
    a = [(1, -5, 3), (2, -5, 3)]
    # The rank counts the groups that HAVING keeps.
    expected = {5: a + b, 3: b, 2: [(1, -5, 2), (2, -5, 2)]}[kept]
    assert sorted(_groups(document["sql"], COMPUTED_ROWS)) == expected


def test_joined_string_agg_keeps_both_inputs_and_requires_a_literal_separator(
    tmp_path: Path,
) -> None:
    body = """query result:
    from orders
    let c = customers
    left join c on orders.id == c.id
    select words = string_agg(orders.note, "|", order by c.name desc, orders.id)
"""
    status, document = emit(
        tmp_path, body, sqlite.joined_contract(), sqlite.JOINED_HEADER
    )
    assert status == "VERIFIED", document
    assert (
        "STRING_AGG(`s0`.`note`, '|' ORDER BY `s1`.`name` COLLATE BINARY DESC NULLS LAST,"
        " `s0`.`id` ASC NULLS LAST)"
    ) in document["sql"]
    status, document = emit(
        tmp_path / "field",
        body.replace('"|"', "c.name"),
        sqlite.joined_contract(),
        sqlite.JOINED_HEADER,
    )
    assert status == "BLOCKED" and "sql" not in document
    assert details(document) == [("PIE-B1003", "aggregate_not_admitted")]


def test_the_document_numbers_and_describes_each_value(tmp_path: Path) -> None:
    status, document = emit(tmp_path, FILTERED)
    assert status == "VERIFIED"
    sql = document["sql"].encode("utf-8")
    uses = document["parameter_uses"]
    assert [
        (u["owner"]["parameter"], u["server_index"], u["physical_type"]) for u in uses
    ] == [
        (0, 1, "sqlite_integer"),
        (1, 2, "sqlite_text"),
        (0, 1, "sqlite_integer"),
        (1, 2, "sqlite_text"),
    ]
    assert [sql[u["range"]["start"] : u["range"]["end"]] for u in uses] == [
        b"?1",
        b"?2",
        b"?1",
        b"?2",
    ]
    assert [
        (p["name"], p["tag"], p["nullable"], len(p["reads"]))
        for p in (document["parameters"])
    ] == [("m", "Int", False, 2), ("t", "Text", True, 2)]
    generated = [r for r in document["requirements"] if r["denominator"] == "generated"]
    assert [(r["kind"], r["rule"], r["evidence"]) for r in generated] == [
        ("query_parameter", "R04", [{"parameter": j}]) for j in (0, 1, 0, 1)
    ]
    assert {
        r["rule"] for r in document["requirements"] if r["denominator"] == "original"
    } == {"sqlite_b2"}
    columns = {c["label"]: c for c in document["columns"]}
    int_full = {"kind": "int_range", "min": str(-(2**63)), "max": str(2**63 - 1)}
    assert columns["id"]["representation"] == sqlite.REPRESENTATIONS["Int"] | {
        "nullable": False
    }
    assert columns["id"]["correspondence"]["field"] == 0
    assert [
        (c["label"], c["logical_type"]["name"], c["representation"])
        for c in document["columns"][1:]
    ] == [
        (
            "n",
            "Int",
            {
                "storage": {"kind": "sqlite_integer"},
                "nullable": False,
                "domain": int_full,
            },
        ),
        (
            "k",
            "Int",
            {
                "storage": {"kind": "sqlite_integer"},
                "nullable": False,
                "domain": {"kind": "int_range", "min": "1", "max": "1"},
            },
        ),
        (
            "s",
            "Text",
            {
                "storage": {"kind": "sqlite_text"},
                "nullable": False,
                "domain": sqlite.REPRESENTATIONS["Text"]["domain"]
                | {"max_characters": 3},
            },
        ),
        (
            "f",
            "Bool",
            {
                "storage": {"kind": "sqlite_bool01"},
                "nullable": False,
                "domain": {"kind": "bool01"},
            },
        ),
        (
            "g",
            "Text",
            {
                "storage": {"kind": "sqlite_text"},
                "nullable": True,
                "domain": sqlite.REPRESENTATIONS["Text"]["domain"]
                | {"max_characters": None},
            },
        ),
    ]
    assert [c["correspondence"]["sql_symbol"] for c in document["columns"]] == list(
        range(6)
    )


def test_grouped_columns_name_their_key_or_aggregate(tmp_path: Path) -> None:
    status, document = emit(tmp_path, GROUPED)
    assert status == "VERIFIED"
    columns = {c["label"]: c for c in document["columns"]}
    assert columns["note"]["representation"] == sqlite.REPRESENTATIONS["Text"] | {
        "nullable": True
    }
    assert columns["note"]["correspondence"]["group_key"]["kind"] == "group_key"
    assert columns["c"]["representation"] == {
        "storage": {"kind": "sqlite_integer"},
        "nullable": False,
        "domain": {"kind": "int_range", "min": "0", "max": str(2**63 - 1)},
    }
    # min and max keep their field's storage and domain, and may be NULL.
    assert columns["lo"]["representation"] == sqlite.REPRESENTATIONS["Int"] | {
        "nullable": True
    }
    assert columns["hi"]["representation"] == sqlite.REPRESENTATIONS["Float"] | {
        "nullable": True
    }
    assert {columns[k]["correspondence"]["aggregate"]["kind"] for k in "cs"} == {
        "aggregate"
    }


def _contract(change: str) -> dict[str, Any]:
    document = sqlite.contract()
    entry, environment = document["sources"][0], document["environment"]
    fields = entry["fields"]
    if change == "namespace":
        entry["relation"]["namespace"] = "public"
    elif change == "mismatch":
        entry["relation"]["name"] = "Orders"
    elif change == "folded":
        fields[2]["column"] = "ID"
    elif change == "nullable":
        fields[0]["representation"]["nullable"] = True
    elif change == "storage":
        fields[1]["representation"]["storage"] = {"kind": "sqlite_real"}
    elif change == "collation":
        fields[2]["representation"]["domain"]["collation"] = "NOCASE"
    elif change == "encoding":
        environment[0]["value"] = "UTF8"
    elif change == "operators":
        del environment[1]
    elif change == "protocol":
        environment[2]["value"] = "postgres_extended"
    elif change == "release":
        document["target"]["release"] = "3.53.1"
    elif change == "identifier_case":
        environment.append(
            {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"}
        )
    elif change == "row_domain":
        entry["premises"] = entry["premises"][1:]
    elif change == "columns":
        environment.append(
            {"key": "resource_limits", "scope": "statement", "value": {"columns": 4}}
        )
    return document


@pytest.mark.parametrize(
    ("change", "expected"),
    [
        ("release", [("PIE-B1003", "target_release_mismatch")]),
        ("identifier_case", [("PIE-B1003", "premise_not_admitted")]),
        ("operators", [("PIE-B1004", "operator_environment_premise_missing")]),
        ("protocol", [("PIE-B1005", "parameter_protocol_premise_mismatch")]),
        ("columns", [("PIE-B1007", "generated_structure_limit_exceeded")]),
        ("namespace", [("PIE-B1001", "source_identifier_unrepresentable")]),
        ("mismatch", [("PIE-B1001", "contract_relation_mismatch")]),
        ("row_domain", [("PIE-B1001", "row_domain_premise_missing")]),
        ("encoding", [("PIE-B1005", "client_encoding_premise_mismatch")]),
        ("folded", [("PIE-B1001", "column_identifier_unrepresentable")]),
        ("nullable", [("PIE-B1002", "contract_nullability_mismatch")]),
        ("storage", [("PIE-B1002", "contract_storage_mismatch")]),
        ("collation", [("PIE-B1002", "contract_storage_mismatch")]),
    ],
)
def test_contract_refusals(
    tmp_path: Path, change: str, expected: list[tuple[str, str]]
) -> None:
    status, document = emit(tmp_path, FILTERED, _contract(change))
    assert status == "BLOCKED" and "sql" not in document
    assert details(document) == expected
    if change == "release":
        assert document["blockers"][0]["suggestion"] == (
            'the reviewed sqlite release is "3.53.2"'
        )


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "query result:\n    let recent:\n        from orders\n"
            "        select:\n            id\n        order by id\n"
            "    from orders\n    select:\n        id\n"
            "        recent_orders = collect recent\n",
            [("PIE-B1003", "query_shape_not_admitted", 16)],
        ),
        (
            "query result:\n    from orders\n    where price % 2.0 > 1\n"
            "    select:\n        id\n",
            [("PIE-B1003", "expression_not_admitted", 12)],
        ),
        (
            "query result:\n    from orders\n    group by:\n        note\n"
            "    select:\n        note\n        a = stddev(price)\n"
            "        d = count_distinct(price)\n        s = variance(price)\n",
            [("PIE-B1003", "aggregate_not_admitted", 16)],
        ),
        (
            "query result:\n    from orders\n    select:\n        id\n"
            '        m = matches(note, "a")\n',
            [("PIE-B1003", "expression_not_admitted", 14)],
        ),
    ],
)
def test_statement_refusals_at_their_first_site(
    tmp_path: Path, body: str, expected: list[tuple[str, str, int]]
) -> None:
    status, document = emit(tmp_path, body)
    assert status == "BLOCKED"
    assert [
        (b["code"], b["subject"]["detail"], b["location"]["line"])
        for b in document["blockers"]
    ] == expected


HAVING = """query result(v: Int, t: Text):
    from orders
    where amount > v
    group by:
        note
        ok
    select:
        note
        ok
        amount = count()
        d = count_distinct(note)
        a = avg(amount)
        s = sum(id)
    having amount > v and ok == True or note < t and a > 1.5 and s >= 0
    order by:
        d desc
        a
        note, ok
    limit 3
"""
# HAVING writes each key and aggregate itself, never the output alias
# `amount`, which also names a column; `id`'s int_range lies above zero.
HAVING_SQL = (
    "SELECT `s0`.`note` AS `note`, `s0`.`ok` AS `ok`, COUNT(*) AS `amount`,"
    " COUNT(DISTINCT `s0`.`note` COLLATE BINARY) AS `d`,"
    " AVG(CAST(`s0`.`amount` AS REAL)) AS `a`, SUM(`s0`.`id`) AS `s`"
    " FROM (SELECT `s0`.`id`, `s0`.`amount`, `s0`.`note` COLLATE BINARY AS `note`,"
    " `s0`.`ok` FROM `main`.`orders` AS `s0`) AS `s0` WHERE `s0`.`amount` > ?1"
    " GROUP BY `s0`.`note` COLLATE BINARY, `s0`.`ok`"
    " HAVING ((COUNT(*) > ?1) AND (`s0`.`ok` = 1))"
    " OR (((`s0`.`note` < ?2)"
    " AND (AVG(CAST(`s0`.`amount` AS REAL)) > 1.5)) AND (SUM(`s0`.`id`) >= 0))"
    " ORDER BY COUNT(DISTINCT `s0`.`note` COLLATE BINARY) DESC NULLS LAST,"
    " AVG(CAST(`s0`.`amount` AS REAL)) ASC NULLS LAST,"
    " `s0`.`note` COLLATE BINARY ASC NULLS LAST, `s0`.`ok` ASC NULLS LAST LIMIT 3"
)


# With no key an Int column's range alone bounds its sums.
UNKEYED = sqlite.HEADER.replace("    id_key = unique(id)\n", "\n")


def _ranged(low: str, high: str) -> dict[str, Any]:
    """The contract with `id`'s int_range from `low` to `high`."""
    document = sqlite.contract()
    domain = document["sources"][0]["fields"][0]["representation"]["domain"]
    domain.update(min=low, max=high)
    return document


def test_tier2_aggregates_and_having_emit_their_sql(tmp_path: Path) -> None:
    status, document = emit(tmp_path, HAVING, _ranged("0", str(2**63 - 1)))
    assert (status, document["format"], document["sql"]) == (
        "VERIFIED",
        "pietto.sql-emission.v2",
        HAVING_SQL,
    )
    ranges = document["ranges"]
    assert [r["start"] for r in ranges] == [0] + [r["end"] for r in ranges[:-1]]
    assert ranges[-1]["end"] == len(HAVING_SQL.encode("utf-8"))
    # A HAVING parameter is numbered by its first read, after the WHERE's.
    assert [
        (u["owner"]["parameter"], u["server_index"], u["physical_type"])
        for u in document["parameter_uses"]
    ] == [(0, 1, "sqlite_integer"), (0, 1, "sqlite_integer"), (1, 2, "sqlite_text")]
    columns = {c["label"]: c for c in document["columns"]}
    counted = {"kind": "int_range", "min": "0", "max": str(2**63 - 1)}
    full = {"kind": "int_range", "min": str(-(2**63)), "max": str(2**63 - 1)}
    real = {"kind": "finite_float", "format": "binary64"}
    assert [
        (
            label,
            columns[label]["logical_type"]["name"],
            columns[label]["representation"],
            columns[label]["correspondence"]["aggregate"]["kind"],
        )
        for label in ("amount", "d", "a", "s")
    ] == [
        (
            "amount",
            "Int",
            {
                "storage": {"kind": "sqlite_integer"},
                "nullable": False,
                "domain": counted,
            },
            "aggregate",
        ),
        (
            "d",
            "Int",
            {
                "storage": {"kind": "sqlite_integer"},
                "nullable": False,
                "domain": counted,
            },
            "aggregate",
        ),
        (
            "a",
            "Float",
            {"storage": {"kind": "sqlite_real"}, "nullable": True, "domain": real},
            "aggregate",
        ),
        (
            "s",
            "Int",
            {"storage": {"kind": "sqlite_integer"}, "nullable": False, "domain": full},
            "aggregate",
        ),
    ]


@pytest.mark.parametrize("name", ("a", "b"))
def test_a_having_reads_either_output_of_a_repeated_key(
    tmp_path: Path, name: str
) -> None:
    """Both outputs of one `group by` key read that key's one column."""
    body = (
        "query result:\n    from orders\n    group by:\n        id\n"
        "        amount\n    select:\n        a = id\n        b = id\n"
        f"        amount\n        n = count()\n    having amount == {name}\n"
    )
    status, document = emit(tmp_path, body)
    assert (status, document["sql"]) == (
        "VERIFIED",
        "SELECT `s0`.`id` AS `a`, `s0`.`id` AS `b`, `s0`.`amount` AS `amount`,"
        " COUNT(*) AS `n` FROM `main`.`orders` AS `s0`"
        " GROUP BY `s0`.`id`, `s0`.`amount` HAVING `s0`.`amount` = `s0`.`id`",
    )


@pytest.mark.parametrize(
    ("low", "high", "native"),
    [
        ("0", str(2**63 - 1), True),
        ("5", "9", True),
        (str(-(2**63)), "0", True),
        ("-7", "-1", True),
        # A SQLite file holds fewer than 2^48 rows.
        ("-32768", "32767", True),
        ("-32768", "32768", False),
        (str(-(2**63)), str(2**63 - 1), False),
    ],
)
def test_a_sum_is_split_unless_no_partial_sum_can_fail_alone(
    tmp_path: Path, low: str, high: str, native: bool
) -> None:
    """SQLite fails a sum once a partial sum leaves signed 64 bits. Over one sign every
    partial sum lies between zero and the result, and over a narrow range none can leave.
    Otherwise the high and the low 32 bits are summed apart, and only a result outside
    signed 64 bits fails."""
    body = "query result:\n    from orders\n    group by:\n        ok\n"
    body += "    select:\n        ok\n        s = sum(id)\n        n = count()\n"
    status, document = emit(tmp_path, body, _ranged(low, high), UNKEYED)
    halves = "SUM(`s0`.`id` >> 32)", "SUM(`s0`.`id` & 4294967295)"
    upper = f"{halves[0]} + ({halves[1]} >> 32)"
    split = (
        f"CASE WHEN {upper} BETWEEN -2147483648 AND 2147483647"
        f" THEN ((({upper}) << 32) | ({halves[1]} & 4294967295))"
        f" WHEN {halves[0]} IS NOT NULL THEN {INT_FAILS} END"
    )
    assert (status, document["sql"]) == (
        "VERIFIED",
        f"SELECT `s0`.`ok` AS `ok`, {'SUM(`s0`.`id`)' if native else split} AS `s`,"
        " COUNT(*) AS `n` FROM `main`.`orders` AS `s0` GROUP BY `s0`.`ok`",
    )


def test_a_sum_over_an_unfitting_field_has_no_range_rule(tmp_path: Path) -> None:
    """A proof reads only a field that passes rule 33."""
    document = _ranged("-1", "1")
    document["sources"][0]["fields"][0]["representation"]["storage"] = {
        "kind": "sqlite_real"
    }
    body = "query result:\n    from orders\n    select:\n        s = sum(id)\n"
    status, refused = emit(tmp_path, body, document)
    assert (status, details(refused)) == (
        "BLOCKED",
        [("PIE-B1002", "contract_storage_mismatch")],
    )


INT_MIN, INT_MAX = -(2**63), 2**63 - 1
INT_FAILS = "ABS(-9223372036854775807 - 1)"  # SQLite's own `integer overflow`
ROOT = 3037000499  # the largest Int whose square fits signed 64 bits
ARITHMETIC = """query result:
    from orders
    where -(amount * 2) < id - 1 and amount > -9223372036854775808
    select:
        id
        a = abs(amount - 1) + id * 3
        k = -1
"""
# Every non-atom operand is in parentheses, so a unary minus is never `--`,
# and the minimum is one signed literal, which SQLite reads as an INTEGER.
ARITHMETIC_SQL = (
    "SELECT `s0`.`id` AS `id`, ABS(`s0`.`amount` - 1) + (`s0`.`id` * 3) AS `a`,"
    " -1 AS `k` FROM `main`.`orders` AS `s0`"
    " WHERE ((-(`s0`.`amount` * 2)) < (`s0`.`id` - 1))"
    " AND (`s0`.`amount` > (-9223372036854775808))"
)
SUMMED = """query result:
    from orders
    where amount - 1 > 0
    group by:
        ok
    select:
        ok
        s = sum(amount * id)
        a = avg(amount - id)
"""
SUMMED_SQL = (
    "SELECT `s0`.`ok` AS `ok`, SUM(`s0`.`amount` * `s0`.`id`) AS `s`,"
    " AVG(CAST(`s0`.`amount` - `s0`.`id` AS REAL)) AS `a`"
    " FROM `main`.`orders` AS `s0` WHERE (`s0`.`amount` - 1) > 0"
    " GROUP BY `s0`.`ok`"
)


def _ranges(**bounds: tuple[int, int]) -> dict[str, Any]:
    """The contract with an `int_range` for each named `Int` field."""
    document = sqlite.contract()
    for field in document["sources"][0]["fields"]:
        if field["name"] in bounds:
            low, high = bounds[field["name"]]
            field["representation"]["domain"].update(min=str(low), max=str(high))
    return document


@pytest.mark.parametrize(
    ("body", "document", "sql"),
    [
        (ARITHMETIC, _ranges(amount=(-10, 10), id=(0, 100)), ARITHMETIC_SQL),
        (SUMMED, _ranges(amount=(0, ROOT), id=(0, ROOT)), SUMMED_SQL),
    ],
)
def test_range_proved_int_arithmetic_emits_its_sql(
    tmp_path: Path, body: str, document: dict[str, Any], sql: str
) -> None:
    status, emitted = emit(tmp_path, body, document)
    assert (status, emitted["sql"]) == ("VERIFIED", sql)
    ranges = emitted["ranges"]
    assert [r["start"] for r in ranges] == [0] + [r["end"] for r in ranges[:-1]]
    assert ranges[-1]["end"] == len(sql.encode("utf-8"))
    # An arithmetic or `sum` column has the widest `Int` domain.
    full = {"kind": "int_range", "min": str(INT_MIN), "max": str(INT_MAX)}
    for column in emitted["columns"][1:]:
        if column["logical_type"]["name"] == "Int":
            assert column["representation"]["domain"] == full, column


@pytest.mark.parametrize(
    ("value", "low", "high", "proved"),
    [
        ("amount + 1", INT_MIN, INT_MAX - 1, True),
        ("amount + 1", INT_MIN, INT_MAX, False),
        ("amount - 1", INT_MIN + 1, INT_MAX, True),
        ("amount - 1", INT_MIN, INT_MAX, False),
        ("amount * 2", INT_MIN // 2, INT_MAX // 2, True),
        ("amount * 2", INT_MIN // 2, INT_MAX // 2 + 1, False),
        ("amount * -2", INT_MIN // 2 + 1, -(INT_MIN // 2), True),
        ("amount * -2", INT_MIN // 2, 0, False),
        ("-amount", INT_MIN + 1, INT_MAX, True),
        ("-amount", INT_MIN, 0, False),
        ("abs(amount)", INT_MIN + 1, 0, True),
        ("abs(amount)", INT_MIN, INT_MAX, False),
        # Two fields: every corner counts, `id` running from 0 to 2.
        ("amount * id", -(2**62), 1, True),
        ("amount * id", -(2**62) - 1, 1, False),
        ("amount + id", 0, INT_MAX - 2, True),
        ("amount + id", 0, INT_MAX - 1, False),
        ("amount - id", INT_MIN + 2, 0, True),
        ("amount - id", INT_MIN + 1, 0, False),
        ("amount / 2", INT_MIN, INT_MAX, True),
        ("amount % 2", INT_MIN, INT_MAX, True),
        ("amount / -1", INT_MIN, INT_MAX, False),
        ("amount / -1", INT_MIN + 1, INT_MAX, True),
        ("amount % -1", INT_MIN, INT_MAX, True),
        ("amount / id", INT_MIN, INT_MAX, False),
        ("amount % id", INT_MIN, INT_MAX, False),
        ("amount / (id + 1)", INT_MIN, INT_MAX, True),
        ("(amount % 10) * 2", INT_MIN, INT_MAX, True),
        ("7 / (amount % 4)", 1, 3, True),
        ("7 / (amount % -4)", -3, -1, True),
        ("7 / (amount % 3)", 1, 3, False),
        ("7 / (amount % 4)", 0, 3, False),
        ("(amount + 1) / 2", INT_MIN, INT_MAX, False),
        # Each intermediate result too: SQLite would go on with a REAL.
        ("(amount + 1) - 2", 0, INT_MAX - 1, True),
        ("(amount + 1) - 2", 0, INT_MAX, False),
        ("-9223372036854775807 - 1", 0, 0, True),
        ("-9223372036854775808 - 1", 0, 0, False),
        ("abs(-9223372036854775808)", 0, 0, False),
        ("-(-9223372036854775808)", 0, 0, False),
    ],
)
def test_int_arithmetic_is_checked_unless_every_bound_is_inside_signed_64_bits(
    tmp_path: Path, value: str, low: int, high: int, proved: bool
) -> None:
    """The statement has a check exactly where a row inside the ranges fails."""
    body = f"query result:\n    from orders\n    select:\n        id\n        v = {value}\n"
    status, document = emit(tmp_path, body, _ranges(amount=(low, high), id=(0, 2)))
    assert status == "VERIFIED", document["blockers"]
    if "abs(" not in value:  # ABS fails by itself
        assert ("TYPEOF" not in document["sql"]) is proved
    messages = set()
    for amount, key in product((low, high), range(3)):
        try:
            ((_, result),) = _groups(document["sql"], [(key, amount, None, 1, 0.0)])
            assert type(result) is int
        except sqlite3.OperationalError as error:
            messages.add(str(error))
    assert (not messages) is proved
    assert messages <= {
        "integer overflow",
        "bad JSON path: 'Pietto Int division by zero'",
    }


@pytest.mark.parametrize(
    ("value", "high", "checked", "split"),
    [
        ("sum(amount * id)", ROOT, False, False),
        ("sum(-amount)", ROOT, False, False),
        ("sum(amount - id)", ROOT, False, True),
        # Each row's argument too: SQLite sums a REAL without an error.
        ("sum(amount + 1)", INT_MAX, True, False),
        ("avg(amount + 1)", INT_MAX, True, False),
        # The argument runs from -1 to 9223372036854775806.
        ("sum((amount + 1) - 2)", INT_MAX, True, True),
        ("count(amount + 1)", ROOT, False, False),
        ("min(amount + 1)", ROOT, False, False),
        ("max(amount + 1)", ROOT, False, False),
        ("min(amount + 1)", INT_MAX, True, False),
    ],
)
def test_an_aggregate_argument_is_checked_row_by_row_and_a_two_sided_sum_split(
    tmp_path: Path, value: str, high: int, checked: bool, split: bool
) -> None:
    """`amount` runs from 0 to `high` and `id` from 0 to ROOT."""
    body = f"query result:\n    from orders\n    select:\n        s = {value}\n"
    document = _ranges(amount=(0, high), id=(0, ROOT))
    status, emitted = emit(tmp_path, body, document, UNKEYED)
    assert status == "VERIFIED", details(emitted)
    assert (("TYPEOF" in emitted["sql"]), (">> 32" in emitted["sql"])) == (
        checked,
        split,
    )


@pytest.mark.parametrize(
    ("value", "sql"),
    [
        (
            "amount + p",
            f"CASE TYPEOF(`s0`.`amount` + ?1) WHEN 'real' THEN {INT_FAILS}"
            " ELSE `s0`.`amount` + ?1 END",
        ),
        (
            "-amount",
            f"CASE TYPEOF(-`s0`.`amount`) WHEN 'real' THEN {INT_FAILS}"
            " ELSE -`s0`.`amount` END",
        ),
        ("abs(amount)", "ABS(`s0`.`amount`)"),
        (
            "amount / id",
            f"CASE TYPEOF(`s0`.`amount` / `s0`.`id`) WHEN 'real' THEN {INT_FAILS}"
            " WHEN 'null' THEN json_extract('{}', CASE WHEN `s0`.`id` = 0 AND"
            " `s0`.`amount` IS NOT NULL THEN 'Pietto Int division by zero' END)"
            " ELSE `s0`.`amount` / `s0`.`id` END",
        ),
        (
            "amount % id",
            "CASE TYPEOF(`s0`.`amount` % `s0`.`id`)"
            " WHEN 'null' THEN json_extract('{}', CASE WHEN `s0`.`id` = 0 AND"
            " `s0`.`amount` IS NOT NULL THEN 'Pietto Int division by zero' END)"
            " ELSE `s0`.`amount` % `s0`.`id` END",
        ),
        # The first read of the result runs the checks of its operands, and the rest repeats
        # them plain.
        (
            "(amount + 1) - id",
            f"CASE TYPEOF((CASE TYPEOF(`s0`.`amount` + 1) WHEN 'real' THEN {INT_FAILS}"
            " ELSE `s0`.`amount` + 1 END) - `s0`.`id`)"
            f" WHEN 'real' THEN {INT_FAILS} ELSE (`s0`.`amount` + 1) - `s0`.`id` END",
        ),
        (
            "sum(id) window(order by id rows between 1 preceding and current row)",
            "CASE WHEN {h} + ({l} >> 32) BETWEEN -2147483648 AND 2147483647 THEN"
            " ((({h} + ({l} >> 32)) << 32) | ({l} & 4294967295))"
            f" WHEN {{h}} IS NOT NULL THEN {INT_FAILS} END",
        ),
    ],
)
def test_an_unproved_int_value_writes_its_check(
    tmp_path: Path, value: str, sql: str
) -> None:
    over = (
        " OVER (ORDER BY `s0`.`id` ASC NULLS LAST ROWS BETWEEN 1 PRECEDING"
        " AND CURRENT ROW)"
    )
    halves = [f"SUM(`s0`.`id` {half}){over}" for half in (">> 32", "& 4294967295")]
    sql = sql.replace("{h}", halves[0]).replace("{l}", halves[1])
    body = "query result(p: Int):\n    from orders\n"
    body += f"    where id != p\n    select v = {value}\n"
    status, document = emit(tmp_path, body)
    assert (status, document["sql"]) == (
        "VERIFIED",
        f"SELECT {sql} AS `v` FROM `main`.`orders` AS `s0` WHERE `s0`.`id` <> ?1",
    )


@pytest.mark.parametrize(
    ("function", "calls"), [("rank()", 1), ("sum(id)", 6), ("sum(price)", 3)]
)
def test_each_call_of_a_window_repeats_its_checked_int_keys(
    tmp_path: Path, function: str, calls: int
) -> None:
    """SQLite sorts once for the calls whose windows are the same text."""
    body = f"query result:\n    from orders\n    select v = {function}"
    body += " window(partition by amount - id order by id * 2 desc)\n"
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    minus, times = (
        f"CASE TYPEOF({value}) WHEN 'real' THEN {INT_FAILS} ELSE {value} END"
        for value in ("`s0`.`amount` - `s0`.`id`", "`s0`.`id` * 2")
    )
    over = f" OVER (PARTITION BY {minus} ORDER BY {times} DESC NULLS LAST"
    if calls > 1:
        over += " RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW"
    sql = document["sql"]
    assert (sql.count(f"{over})"), sql.count(" OVER (")) == (calls, calls), sql


@pytest.mark.parametrize("window", ["", " window(order by id)"])
def test_sum_uses_non_null_unique_key_domains_for_all_partial_sums(
    tmp_path: Path, window: str
) -> None:
    body = f"query result:\n    from orders\n    select s = sum(amount){window}\n"
    keyed = sqlite.HEADER
    for name, header, high, ok in (
        ("boundary", keyed, INT_MAX // 2, True),
        ("too-wide", keyed, INT_MAX // 2 + 1, False),
        ("unkeyed", UNKEYED, INT_MAX // 2, False),
        ("nullable", keyed.replace("id: Int", "id: Int | None"), INT_MAX // 2, False),
    ):
        document = _ranges(id=(6, 7), amount=(INT_MIN // 2, high))
        if name == "nullable":
            document["sources"][0]["fields"][0]["representation"]["nullable"] = True
        status, result = emit(tmp_path / name, body, document, header)
        assert status == "VERIFIED", details(result)
        assert (">> 32" not in result["sql"]) is ok


@pytest.mark.parametrize(
    ("keys", "nullable", "plain"),
    [
        ("ok", False, True),
        ("id", False, True),
        ("id", True, False),
        ("id, ok", False, False),
    ],
)
def test_a_group_bounds_its_readers_sum_by_all_key_values(
    tmp_path: Path, keys: str, nullable: bool, plain: bool
) -> None:
    body = f"""query result:
    from grouped
    select s = sum(v)

query grouped:
    from orders
    group by {keys}
    select {keys}, v = max(amount)
"""
    low, high = INT_MIN // 2, INT_MAX // 2
    document = _ranges(id=(1, 2), amount=(low, high))
    header = UNKEYED
    if nullable:
        header = header.replace("id: Int", "id: Int | None")
        document["sources"][0]["fields"][0]["representation"]["nullable"] = True
    status, result = emit(tmp_path, body, document, header)
    assert status == "VERIFIED", details(result)
    sql = result["sql"]
    assert (">> 32" not in sql) is plain
    # The first three groups of the pair would overflow a plain partial sum.
    rows: list[tuple[int | None, int, None, int, float]] = [
        (1, high, None, 0, 0.0),
        (1, high, None, 1, 0.0),
        (2, high, None, 0, 0.0),
        (2, low, None, 1, 0.0),
    ]
    expected = 3 * high + low if keys == "id, ok" else 2 * high
    if nullable:
        rows.append((None, low, None, 0, 0.0))
        expected += low
    assert _groups(sql, rows, nullable_id=nullable) == [(expected,)]


@pytest.mark.parametrize(
    ("predicate", "proved"),
    [
        ("amount >= 0 and ok", True),
        ("0 > amount", True),
        ("id >= 0", False),
        ("amount >= 0 or ok", False),
        ("amount != 0", False),
    ],
)
def test_sum_sign_proof_uses_the_same_field_and_only_required_filters(
    tmp_path: Path, predicate: str, proved: bool
) -> None:
    body = f"query result:\n    from orders\n    where {predicate}\n    select s = sum(amount)\n"
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    assert (">> 32" not in document["sql"]) is proved


def test_a_self_join_keeps_the_two_field_ranges_independent(tmp_path: Path) -> None:
    body = """query result:
    from orders
    let other = orders
    inner join other on orders.id == other.id
    select delta = orders.amount - other.amount
"""
    status, result = emit(tmp_path, body)
    assert status == "VERIFIED", details(result)
    assert "TYPEOF(`s0`.`amount` - `s1`.`amount`)" in result["sql"]


@pytest.mark.parametrize(
    "value",
    [
        "price - None",
        "price % 2.0",
        "9223372036854775808",
        "0 - 9223372036854775808",
        "-9223372036854775809",
        "amount + 9223372036854775808",
        "amount * -9223372036854775809",
    ],
)
def test_arithmetic_outside_the_tier_is_rule_9(tmp_path: Path, value: str) -> None:
    """An operation with None, a Float `%`, and 9223372036854775808 anywhere but
    right after a unary minus stay refused."""
    body = "query result(p: Int):\n    from orders\n    select:\n        id\n"
    status, document = emit(tmp_path, body + f"        v = {value}\n")
    assert (status, details(document)) == (
        "BLOCKED",
        [("PIE-B1003", "expression_not_admitted")],
    )


FINITE = "BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308"
FAILS = "ELSE json_extract('{}', CASE WHEN"
OVERFLOW = "THEN 'Pietto Float overflow' END) END"
UNDERFLOW = "THEN 'Pietto Float underflow'"
DOUBLED = (
    f"CASE WHEN (`s0`.`price` * 2.0) {FINITE} AND ((`s0`.`price` * 2.0) <> 0"
    f" OR `s0`.`price` = 0 OR 2.0 = 0) THEN `s0`.`price` * 2.0 {FAILS}"
    f" (`s0`.`price` * 2.0) = 0 {UNDERFLOW} WHEN (`s0`.`price` * 2.0) IS NOT NULL"
    f" {OVERFLOW}"
)
TOTAL = (
    f"CASE WHEN SUM(`s0`.`price`) {FINITE} THEN SUM(`s0`.`price`) {FAILS}"
    f" COUNT(`s0`.`price`) > 0 {OVERFLOW}"
)
RUNNING = (
    " OVER (PARTITION BY `s0`.`ok` ORDER BY `s0`.`id` ASC NULLS LAST RANGE"
    " BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW)"
)
WHOLE = " OVER (RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW)"
FLOATS = {
    # Each operation runs inside its checks, which read its operands again.
    "arithmetic": (
        "query result(p: Float):\n    from orders\n    select:\n"
        "        a = price + p\n        s = price - 0.5\n"
        "        m = price * 2.0\n        d = p / price\n",
        f"SELECT CASE WHEN (`s0`.`price` + ?1) {FINITE} THEN `s0`.`price` + ?1"
        f" {FAILS} (`s0`.`price` + ?1) IS NOT NULL {OVERFLOW} AS `a`,"
        f" CASE WHEN (`s0`.`price` - 0.5) {FINITE} THEN `s0`.`price` - 0.5"
        f" {FAILS} (`s0`.`price` - 0.5) IS NOT NULL {OVERFLOW} AS `s`,"
        f" {DOUBLED} AS `m`,"
        f" CASE WHEN (?1 / `s0`.`price`) {FINITE} AND ((?1 / `s0`.`price`) <> 0"
        f" OR ?1 = 0) THEN ?1 / `s0`.`price` {FAILS} `s0`.`price` = 0"
        f" AND ?1 IS NOT NULL THEN 'Pietto Float division by zero'"
        f" WHEN (?1 / `s0`.`price`) = 0 {UNDERFLOW}"
        f" WHEN (?1 / `s0`.`price`) IS NOT NULL {OVERFLOW} AS `d`"
        " FROM `main`.`orders` AS `s0`",
    ),
    # The NULL test runs the checks of an operand once. The rest repeats it plain.
    "nested": (
        "query result:\n    from orders\n    where price * 2.0 > 1.0\n"
        "    select v = price * 2.0 + 1.0\n",
        f"SELECT CASE WHEN (({DOUBLED}) IS NULL) + (1.0 IS NULL) THEN NULL"
        f" WHEN ((`s0`.`price` * 2.0) + 1.0) {FINITE}"
        f" THEN (`s0`.`price` * 2.0) + 1.0"
        f" {FAILS} ((`s0`.`price` * 2.0) + 1.0) IS NOT NULL {OVERFLOW} AS `v`"
        f" FROM `main`.`orders` AS `s0` WHERE ({DOUBLED}) > 1.0",
    ),
    # The value of an `and`, an `or` or a range skips a check that its left operand or lower
    # bound makes needless, and what it repeats is plain. The top of a `where` keeps its parts.
    "guards": (
        "query result:\n    from orders\n"
        "    where id > 1 and price * 2.0 > 1.0 and 0.5 <= price <= price * 2.0\n"
        "    select:\n"
        "        a = price * 2.0 > 1.0 and price * 2.0 > 1.0\n"
        "        o = ok or price * 2.0 > 1.0\n"
        "        p = price * 2.0 > 1.0 and ok\n"
        "        r = price * 2.0 <= price <= price * 2.0\n"
        '        t = "a" <= note <= ("b" if price * 2.0 > 1.0 else "c")\n'
        "        l = price * 2.0 <= price <= 9.0\n",
        f"SELECT CASE WHEN (({DOUBLED}) > 1.0) = 0 THEN 0"
        f" ELSE ((`s0`.`price` * 2.0) > 1.0) AND (({DOUBLED}) > 1.0) END AS `a`,"
        f" CASE WHEN `s0`.`ok` <> 0 THEN 1 ELSE `s0`.`ok` OR (({DOUBLED}) > 1.0) END"
        f" AS `o`, (({DOUBLED}) > 1.0) AND `s0`.`ok` AS `p`,"
        f" CASE `s0`.`price` BETWEEN ({DOUBLED}) AND NULL WHEN 0 THEN 0 ELSE"
        f" `s0`.`price` BETWEEN (`s0`.`price` * 2.0) AND ({DOUBLED}) END AS `r`,"
        f" CASE `s0`.`note` COLLATE BINARY BETWEEN 'a' AND NULL WHEN 0 THEN 0 ELSE"
        f" `s0`.`note` COLLATE BINARY BETWEEN 'a' AND (CASE WHEN (({DOUBLED}) > 1.0)"
        f" THEN 'b' ELSE 'c' END) END AS `t`,"
        f" `s0`.`price` BETWEEN ({DOUBLED}) AND 9.0 AS `l`"
        f" FROM `main`.`orders` AS `s0` WHERE ((`s0`.`id` > 1)"
        f" AND (({DOUBLED}) > 1.0)) AND (`s0`.`price` BETWEEN 0.5 AND ({DOUBLED}))",
    ),
    "aggregates": (
        "query result:\n    from orders\n    group by note\n    select:\n"
        "        s = sum(price)\n        a = avg(price * 2.0)\n"
        "    having s > 0.5\n    order by s desc\n",
        f"SELECT {TOTAL} AS `s`, CASE WHEN AVG({DOUBLED}) {FINITE}"
        f" THEN AVG({DOUBLED}) {FAILS} COUNT(`s0`.`price` * 2.0) > 0 {OVERFLOW}"
        " AS `a` FROM `main`.`orders` AS `s0` GROUP BY `s0`.`note` COLLATE BINARY"
        f" HAVING {TOTAL} > 0.5 ORDER BY {TOTAL} DESC NULLS LAST",
    ),
    "windows": (
        "query result:\n    from orders\n    select:\n"
        "        s = sum(price) window(partition by ok order by id)\n"
        "        a = avg(price) window()\n",
        f"SELECT CASE WHEN SUM(`s0`.`price`){RUNNING} {FINITE}"
        f" THEN SUM(`s0`.`price`){RUNNING} {FAILS} COUNT(`s0`.`price`){RUNNING}"
        f" > 0 {OVERFLOW} AS `s`, CASE WHEN AVG(`s0`.`price`){WHOLE} {FINITE}"
        f" THEN AVG(`s0`.`price`){WHOLE} {FAILS} COUNT(`s0`.`price`){WHOLE} > 0"
        f" {OVERFLOW} AS `a` FROM `main`.`orders` AS `s0`",
    ),
}


@pytest.mark.parametrize("name", tuple(FLOATS))
def test_a_float_result_is_checked_in_its_sql(tmp_path: Path, name: str) -> None:
    """`+ - * /`, `sum` and `avg` of `Float` fail past the finite range, at a
    zero divisor and at an underflow, as PostgreSQL's do."""
    body, sql = FLOATS[name]
    status, document = emit(tmp_path, body)
    assert (status, document.get("sql")) == ("VERIFIED", sql)
    ranges = document["ranges"]
    assert [r["start"] for r in ranges] == [0] + [r["end"] for r in ranges[:-1]]
    assert ranges[-1]["end"] == len(sql.encode("utf-8"))
    guards = [sql[r["start"] : r["end"]] for r in ranges if r["role"] == "guard"]
    assert "json_extract" in "".join(guards)
    for column in document["columns"]:
        tag = column["logical_type"]["name"]
        assert tag == ("Bool" if name == "guards" else "Float")
        # `note` and an average can be None, and so can a quotient by a column.
        assert column["representation"] == sqlite.REPRESENTATIONS[tag] | {
            "nullable": (name in ("aggregates", "windows") and column["label"] == "a")
            or column["label"] in ("d", "t")
        }


def _computed(value: str, tail: str = "", group: str = "note") -> str:
    """`value` as the output `v` of a query over `orders`, grouped by `group`."""
    body = f"query result:\n    from orders\n    group by {group}\n    select:\n"
    return body + f"        {group}\n        v = {value}\n{tail}"


def _groups(
    sql: str,
    rows: list[tuple[Any, ...]],
    values: Sequence[Any] = (),
    indexed: str | None = None,
    customers: Sequence[int] = (),
    *,
    nullable_id: bool = False,
) -> list[tuple[Any, ...]]:
    """What SQLite returns for `sql` over `rows` of (id, amount, note, ok, price)."""
    with closing(sqlite3.connect(":memory:")) as connection:
        id_type = "INTEGER" if nullable_id else "INTEGER NOT NULL"
        connection.execute(
            f"CREATE TABLE orders (id {id_type}, amount INTEGER NOT NULL,"
            " note TEXT, ok INTEGER NOT NULL, price REAL NOT NULL) STRICT"
        )
        connection.executemany("INSERT INTO orders VALUES (?, ?, ?, ?, ?)", rows)
        connection.execute("CREATE TABLE customers (id INTEGER NOT NULL) STRICT")
        connection.executemany(
            "INSERT INTO customers VALUES (?)", [(i,) for i in customers]
        )
        if indexed is not None:
            connection.execute(f"CREATE INDEX i ON orders ({indexed})")
            connection.execute("ANALYZE")
        return connection.execute(sql, values).fetchall()


def test_nested_checks_keep_three_valued_logic(tmp_path: Path) -> None:
    """An alternating chain must not double the guarded prefix at each level."""
    header = (
        sqlite.HEADER + "\ntable low:\n    from orders\n"
        '    select id, q = note == "a", y = amount * 3, z = id * 3\n\n'
    )
    value = "q"
    for _ in range(8):
        value = f"(({value} or y < 3) and z < 9)"
    body = f"query result:\n    from low\n    select id, v = {value}\n    order by id\n"
    status, document = emit(tmp_path, body, header=header)
    assert status == "VERIFIED", document
    sql = document["sql"]
    rows = [
        (1, 1 << 62, "a", 1, 0.5),
        (2, 2, None, 0, 1.0),
        (3, 0, "b", 1, 1.5),
    ]
    assert _groups(sql, rows) == [(1, 1), (2, None), (3, 0)]
    with pytest.raises(sqlite3.OperationalError, match="integer overflow"):
        _groups(sql, [(1, 1 << 62, "b", 1, 0.5)])


COMPUTED_ROWS = [
    (1, 3, "a", 1, 1.5),
    (2, -8, "a", 0, 2.25),
    (3, 5, None, 1, -4.0),
    (4, 7, "b", 1, 0.5),
    (5, 7, "b", 1, 0.25),
    (6, 0, "b", 0, 8.0),
]


@pytest.mark.parametrize(
    ("value", "expected"),
    [
        ("sum(price) / count(price)", (1.875, -4.0, 8.75 / 3)),
        ("sum(price) / 2", (1.875, -2.0, 4.375)),
        ("count() * Float(100.0) / sum(price)", (200 / 3.75, -25.0, 300 / 8.75)),
        ("sum(price) - avg(price)", (1.875, 0.0, 8.75 - 8.75 / 3)),
        ("-max(price) * min(price)", (-3.375, -16.0, -2.0)),
        ("coalesce(sum(price), 0.0) + 1", (4.75, -3.0, 9.75)),
        ("nullif(max(price), min(price))", (2.25, None, 8.0)),
        # The range of a `min` or `max` is that of what it reads, and a sum is an `Int`.
        ("max(amount) - min(amount)", (11, 0, 7)),
        ("max(amount + 1) * 2", (8, 12, 16)),
        ("sum(amount) / 4", (-1, 1, 3)),
        ("sum(amount) % 4", (-1, 1, 2)),
        ("count() - count(note)", (0, 1, 0)),
        ("abs(min(amount)) + len(note)", (9, None, 1)),
        (
            'coalesce(upper(string_agg(note, "-", order by id)), note, "?")',
            ("A-A", "?", "B-B-B"),
        ),
        ("same_value(min(price), max(price))", (0, 1, 0)),
    ],
)
def test_a_grouped_output_computes_over_aggregates_keys_and_literals(
    tmp_path: Path, value: str, expected: tuple[Any, ...]
) -> None:
    """And orders the groups by its position."""
    header = sqlite.HEADER.replace("price: Float", "price: Float\n    k = unique(id)")
    document = _ranges(amount=(-9, 9), id=(0, 9))
    body = _computed(value, "    order by v desc\n")
    status, document = emit(tmp_path, body, document, header)
    assert status == "VERIFIED", details(document)
    assert " ORDER BY 2 " in document["sql"]
    rows = _groups(document["sql"], COMPUTED_ROWS)
    assert {note: (type(v), v) for note, v in rows} == {
        note: (type(v), v) for note, v in zip(("a", None, "b"), expected, strict=True)
    }
    known = [v for _, v in rows if v is not None]
    assert known == sorted(known, reverse=True)


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    group by k\n    select:\n        k\n        v = date_of(max(ts))\n"
            "    order by v\n",
            [(2, "2020-02-29"), (1, "2024-01-02"), (None, None)],
        ),
        (
            "    group by ts\n    select:\n        n = count()\n"
            "        v = date_of(ts)\n    order by v desc nulls first\n",
            [(1, None), (1, "2024-01-02"), (1, "2023-05-06"), (1, "2020-02-29")],
        ),
        (
            "    group by k\n    select:\n        k\n        v = add_months(max(d), 1)\n"
            "    order by v\n",
            [(2, "2020-03-29"), (1, "2024-02-02"), (None, None)],
        ),
        (
            "    group by k\n    select:\n        k\n"
            '        v = date_trunc("week", min(ts))\n    order by v desc\n',
            [
                (1, "2023-05-01 00:00:00.000000"),
                (2, "2020-02-24 00:00:00.000000"),
                (None, None),
            ],
        ),
        # A window's `qualify` also orders the rows by position.
        *(
            (
                f"    select:\n        id\n        {field}\n"
                "        r = row_number() window(order by id)\n"
                f"    qualify r < 4\n    order by {field}\n",
                [(2, values[1], 2), (1, values[0], 1), (3, None, 3)],
            )
            for field, values in (
                ("d", ("2024-01-02", "2023-05-06")),
                ("ts", ("2024-01-02 03:04:05.000006", "2023-05-06 00:00:00.000000")),
            )
        ),
    ],
)
def test_a_civil_output_orders_by_its_position(
    tmp_path: Path, body: str, expected: list[tuple[Any, ...]]
) -> None:
    contract = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
    body = "query result:\n    from events\n" + body
    status, document = emit(tmp_path, body, contract, CIVIL_HEADER)
    assert status == "VERIFIED", details(document)
    assert " ORDER BY 2 COLLATE BINARY " in document["sql"]
    assert _events(document["sql"]) == expected


def _events(sql: str) -> list[tuple[Any, ...]]:
    """What SQLite returns for `sql` over four events."""
    rows = [
        (1, 1, "2024-01-02", "2024-01-02 03:04:05.000006", None),
        (2, 1, "2023-05-06", "2023-05-06 00:00:00.000000", None),
        (3, None, None, None, None),
        (4, 2, "2020-02-29", "2020-02-29 23:59:59.999999", None),
    ]
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE events (id INTEGER NOT NULL, k INTEGER, d TEXT, ts TEXT,"
            " t TEXT) STRICT"
        )
        connection.executemany("INSERT INTO events VALUES (?, ?, ?, ?, ?)", rows)
        return connection.execute(sql).fetchall()


@pytest.mark.parametrize(
    ("clauses", "expected"),
    [
        (
            "    select:\n        id\n        x = lag(ts) window(order by id)\n",
            [
                (1, None),
                (2, "2024-01-02 03:04:05.000006"),
                (3, "2023-05-06 00:00:00.000000"),
                (4, None),
            ],
        ),
        (
            "    select:\n        id\n"
            "        x = lead(d) window(partition by k order by id)\n",
            [(1, "2023-05-06"), (2, None), (3, None), (4, None)],
        ),
        (
            "    select:\n        id\n        x = first_value(d) window(order by id)\n"
            "        y = max(ts) window(partition by k)\n",
            [
                (1, "2024-01-02", "2024-01-02 03:04:05.000006"),
                (2, "2024-01-02", "2024-01-02 03:04:05.000006"),
                (3, "2024-01-02", None),
                (4, "2024-01-02", "2020-02-29 23:59:59.999999"),
            ],
        ),
        (
            "    select id, x = d if k == 1 else None, y = coalesce(d, date_of(ts)),"
            " z = nullif(d, date_of(ts)), same = same_value(d, date_of(ts))\n",
            [
                (1, "2024-01-02", "2024-01-02", None, 1),
                (2, "2023-05-06", "2023-05-06", None, 1),
                (3, None, None, None, 1),
                (4, None, "2020-02-29", None, 1),
            ],
        ),
        (
            '    let year_start = date_trunc("year", d)\n    group by year_start\n'
            "    select year_start, n = count_distinct(ts), last = max(d)\n",
            [
                (None, 0, None),
                ("2020-01-01", 1, "2020-02-29"),
                ("2023-01-01", 1, "2023-05-06"),
                ("2024-01-01", 1, "2024-01-02"),
            ],
        ),
        (
            "    group by k\n    select:\n        k\n        x = max(d)\n"
            "        before = lag(x) window(order by k)\n",
            [
                (1, "2024-01-02", None),
                (2, "2020-02-29", "2024-01-02"),
                (None, None, "2020-02-29"),
            ],
        ),
        (
            '    select distinct late = d >= "2023-01-01", day = coalesce(d, date_of(ts))\n'
            "    order by day desc, late\n",
            [(1, "2024-01-02"), (1, "2023-05-06"), (0, "2020-02-29"), (None, None)],
        ),
    ],
)
def test_civil_values_stand_where_other_values_do(
    tmp_path: Path, clauses: str, expected: list[tuple[Any, ...]]
) -> None:
    contract = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
    body = "query result:\n    from events\n" + clauses
    status, document = emit(tmp_path, body, contract, CIVIL_HEADER)
    assert status == "VERIFIED", document
    assert sorted(_events(document["sql"]), key=repr) == sorted(expected, key=repr)


def test_the_tests_that_no_groups_take_stand_in_two_parts(tmp_path: Path) -> None:
    """SQLite moves no test with a subquery into the groups. The numbers of the parameters follow
    the text."""
    body = (
        "query result(least: Int, most: Int):\n    from orders\n    where id > 0\n"
        "    group by qty\n    select:\n        qty\n"
        "        mean = sum(price) / count(price)\n"
        "        total = max(id) + min(id)\n        v = 100 / (max(id) + min(id))\n"
        "        n = count()\n    having "
    )
    found = []
    for having in (
        "max(price) / 3 > 0.5 and total != 0 and v > least and total != most and 100 / total > 3",
        # One with a subquery is a test of the groups.
        "mean > 0.5 and 100 / max(id) > least",
        "v > least and qty in (1, most)",
        # The groups take all of these.
        "n > least and qty != most and 100 / max(id) > 3",
    ):
        root = tmp_path / str(len(found))
        root.mkdir()
        status, document = emit(
            root, body + having, sqlite.money_contract(), sqlite.MONEY_HEADER
        )
        assert (status, document.get("blockers", [])) == ("VERIFIED", [])
        numbers = list(dict.fromkeys(re.findall(r"\?\d", document["sql"])))
        assert numbers == sorted(numbers)
        head, _, tests = document["sql"].rpartition(" WHERE ")
        tests = re.sub(r"\(SELECT .*\)(?= > ')", "(u)", tests)
        tests = re.sub(r"\(CASE TYPEOF.*? END\)(?= > )", "(d)", tests)
        found.append(("MATERIALIZED" in head, re.sub(r"'\d+'", "'t'", tests)))
    assert found == [
        (
            False,
            "(`s0`.`c2` <> 0) AND CASE WHEN NOT COALESCE((u) > 't', 0) THEN 0"
            " WHEN NOT COALESCE(`s0`.`c3` > ?1, 0) THEN 0"
            " WHEN NOT COALESCE(`s0`.`c2` <> ?2, 0) THEN 0 ELSE (d) > 3 END",
        ),
        (True, "(d) > ?1"),
        (
            False,
            "CASE WHEN NOT COALESCE(`s0`.`c0` IN (1, ?1), 0) THEN 0"
            " ELSE `s0`.`c3` > ?2 END",
        ),
        (True, "(d) > 3"),
    ]


@pytest.mark.parametrize("rules", ["v2", "off"])
@pytest.mark.parametrize("name", ["zero", "TRUE"])
@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    group by note\n    select note, n = count(), {} = 0\n"
            "    having count() > 1 and sum(amount) * 2 > 1\n",
            [("b", 3, 0)],
        ),
        # Only the table has a column of the name.
        (
            "    group by amount\n    select amount, each = 100 / amount, n = count()\n"
            "    having n > 1 and each > 1\n",
            [(7, 14, 2)],
        ),
    ],
)
def test_the_tests_of_groups_read_no_column_and_no_result_called_true(
    tmp_path: Path, body: str, expected: list[Any], name: str, rules: str
) -> None:
    """SQLite reads the word `TRUE` as a result or a column so named, in any case."""
    body = f"query result:\n    from orders\n{body.format(name)}"
    status, document = emit(tmp_path, body, rewrite_rules=rules)
    assert status == "VERIFIED", details(document)
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute(
            "CREATE TABLE orders (id INTEGER, amount INTEGER, note TEXT, ok INTEGER,"
            f" price REAL, `{name.lower()}` INTEGER DEFAULT 0)"
        )
        database.executemany(
            "INSERT INTO orders (id, amount, note, ok, price) VALUES (?, ?, ?, ?, ?)",
            COMPUTED_ROWS,
        )
        assert database.execute(document["sql"]).fetchall() == expected


def test_having_reads_a_computed_output(tmp_path: Path) -> None:
    body = _computed("sum(price) / count()", "    having v > 1.9\n")
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    assert _groups(document["sql"], COMPUTED_ROWS) == [("b", 8.75 / 3)]


KEYED_HEADER = sqlite.HEADER.replace("price: Float", "price: Float\n    k = unique(id)")
DEFINITIONS: dict[str, tuple[str, str, str, list[tuple[Any, ...]]]] = {
    # Only what the statement reads is written.
    "grouped": (
        "query totals:\n    from orders\n    group by note\n    select:\n"
        "        note\n        n = count()\n        low = min(amount)\n",
        "query result:\n    from totals\n    where n > 1\n    select:\n"
        "        note\n        n\n",
        "WITH `q0` AS (SELECT `s0`.`note` AS `c0`, COUNT(*) AS `c1`"
        " FROM `main`.`orders` AS `s0` GROUP BY `s0`.`note` COLLATE BINARY)"
        " SELECT `s0`.`c0` AS `note`, `s0`.`c1` AS `n` FROM `q0` AS `s0`"
        " WHERE `s0`.`c1` > 1",
        [("a", 2), ("b", 3)],
    ),
    # The key and range of the source bound the sums of both levels.
    "group of a group": (
        "query totals:\n    from orders\n    group by note, ok\n    select:\n"
        "        note\n        ok\n        s = sum(amount)\n",
        "query result:\n    from totals\n    group by note\n    select:\n"
        "        note\n        parts = count()\n        most = max(s)\n"
        "        total = sum(s)\n",
        "WITH `q0` AS (SELECT `s0`.`note` AS `c0`, SUM(`s0`.`amount`) AS `c1`"
        " FROM `main`.`orders` AS `s0`"
        " GROUP BY `s0`.`note` COLLATE BINARY, `s0`.`ok`)"
        " SELECT `s0`.`c0` AS `note`, COUNT(*) AS `parts`,"
        " MAX(`s0`.`c1`) AS `most`, SUM(`s0`.`c1`) AS `total` FROM `q0` AS `s0`"
        " GROUP BY `s0`.`c0` COLLATE BINARY",
        [(None, 1, 5, 5), ("a", 2, 3, -5), ("b", 2, 14, 14)],
    ),
    # The declared range of `amount` proves `next`.
    "limited": (
        "query top:\n    from orders\n    select:\n        id\n        note\n"
        "        amount\n    order by amount desc, id\n    limit 3\n",
        "query result:\n    from top\n    where note is not None\n    select:\n"
        "        id\n        next = amount + 1\n    order by id\n",
        "WITH `q0` AS (SELECT `s0`.`id` AS `c0`, `s0`.`note` AS `c1`,"
        " `s0`.`amount` AS `c2` FROM `main`.`orders` AS `s0`"
        " ORDER BY `s0`.`amount` DESC NULLS LAST, `s0`.`id` ASC NULLS LAST LIMIT 3)"
        " SELECT `s0`.`c0` AS `id`, `s0`.`c2` + 1 AS `next` FROM `q0` AS `s0`"
        " WHERE `s0`.`c1` IS NOT NULL ORDER BY `s0`.`c0` ASC NULLS LAST",
        [(4, 8), (5, 8)],
    ),
    # DISTINCT compares every field, also one that nothing reads.
    "distinct": (
        "query pairs:\n    from orders\n    select distinct note, ok\n",
        "query result:\n    from pairs\n    select n = count()\n",
        "WITH `q0` AS (SELECT DISTINCT `s0`.`note` COLLATE BINARY AS `c0`,"
        " `s0`.`ok` AS `c1` FROM `main`.`orders` AS `s0`)"
        " SELECT COUNT(*) AS `n` FROM `q0` AS `s0`",
        [(5,)],
    ),
    # The reader's WHERE follows the window.
    "window": (
        "query ranked:\n    from orders\n    select:\n        note\n"
        "        amount\n"
        "        place = rank() window(partition by note order by amount desc)\n",
        "query result:\n    from ranked\n    where place == 1\n    select:\n"
        "        note\n        amount\n",
        "WITH `q0` AS (SELECT `s0`.`note` AS `c0`, `s0`.`amount` AS `c1`,"
        " RANK() OVER (PARTITION BY `s0`.`note` COLLATE BINARY"
        " ORDER BY `s0`.`amount` DESC NULLS LAST) AS `c2`"
        " FROM `main`.`orders` AS `s0`)"
        " SELECT `s0`.`c0` AS `note`, `s0`.`c1` AS `amount` FROM `q0` AS `s0`"
        " WHERE `s0`.`c2` = 1",
        [(None, 5), ("a", 3), ("b", 7), ("b", 7)],
    ),
    "computed": (
        "query twice:\n    from orders\n    where amount != 0\n    select:\n"
        "        note\n        double = amount * 2\n",
        "query result:\n    from twice\n    group by note\n    select:\n"
        "        note\n        s = sum(double)\n        high = max(double + 1)\n",
        "WITH `q0` AS (SELECT `s0`.`note` AS `c0`, `s0`.`amount` * 2 AS `c1`"
        " FROM `main`.`orders` AS `s0` WHERE `s0`.`amount` <> 0)"
        " SELECT `s0`.`c0` AS `note`, SUM(`s0`.`c1`) AS `s`,"
        " MAX(`s0`.`c1` + 1) AS `high` FROM `q0` AS `s0`"
        " GROUP BY `s0`.`c0` COLLATE BINARY",
        [(None, 10, 11), ("a", -10, 7), ("b", 28, 15)],
    ),
    # An aggregate without groups returns one row, also over no rows.
    "total": (
        "query total:\n    from orders\n    where amount > 100\n    select:\n"
        "        n = count()\n        high = max(amount)\n",
        "query result:\n    from total\n    select:\n        n\n"
        "        nothing = high is None\n",
        "WITH `q0` AS (SELECT COUNT(*) AS `c0`, MAX(`s0`.`amount`) AS `c1`"
        " FROM `main`.`orders` AS `s0` WHERE `s0`.`amount` > 100)"
        " SELECT `s0`.`c0` AS `n`, `s0`.`c1` IS NULL AS `nothing`"
        " FROM `q0` AS `s0`",
        [(0, 1)],
    ),
    # Definitions that only rename and filter fold into their reader.
    "chain": (
        "query kept:\n    from orders\n    where amount > -9\n    select:\n"
        "        who = note\n        amount\n\n"
        "query sums:\n    from kept\n    group by who\n    select:\n"
        "        who\n        s = sum(amount)\n\n"
        "table named:\n    from sums\n    where who is not None\n    select:\n"
        "        label = who\n        s\n\n"
        "query best:\n    from named\n    select:\n        label\n        s\n"
        "    order by s desc, label\n    limit 1\n",
        "query result:\n    from best\n    select:\n        label\n        s\n",
        "WITH `q0` AS (SELECT `s0`.`note` AS `c0`, SUM(`s0`.`amount`) AS `c1`"
        " FROM `main`.`orders` AS `s0` WHERE `s0`.`amount` > (-9)"
        " GROUP BY `s0`.`note` COLLATE BINARY),"
        " `q1` AS (SELECT `s0`.`c0` AS `c0`, `s0`.`c1` AS `c1` FROM `q0` AS `s0`"
        " WHERE `s0`.`c0` IS NOT NULL ORDER BY `s0`.`c1` DESC NULLS LAST,"
        " `s0`.`c0` COLLATE BINARY ASC NULLS LAST LIMIT 1)"
        " SELECT `s0`.`c0` AS `label`, `s0`.`c1` AS `s` FROM `q1` AS `s0`",
        [("b", 14)],
    ),
    # One row for each note, so the JOIN repeats no order.
    "joined": (
        "query totals:\n    from orders\n    group by note\n    select:\n"
        "        note\n        s = sum(amount)\n",
        "query result:\n    from orders\n"
        "    left join totals on totals.note == orders.note\n    where orders.ok\n"
        "    select:\n        orders.id\n        rest = totals.s - orders.amount\n",
        "WITH `q0` AS (SELECT `s0`.`note` AS `c0`, SUM(`s0`.`amount`) AS `c1`"
        " FROM `main`.`orders` AS `s0` GROUP BY `s0`.`note` COLLATE BINARY)"
        " SELECT `s0`.`id` AS `id`, `s1`.`c1` - `s0`.`amount` AS `rest`"
        " FROM `main`.`orders` AS `s0`"
        " LEFT JOIN `q0` AS `s1` ON `s1`.`c0` COLLATE BINARY = `s0`.`note`"
        " WHERE `s0`.`ok`",
        [(1, -8), (3, None), (4, 7), (5, 7)],
    ),
    "two joined": (
        "query totals:\n    from orders\n    group by note\n    select:\n"
        "        note\n        n = count()\n\n"
        "query lows:\n    from orders\n    where amount < 0\n    group by note\n"
        "    select:\n        note\n        low = min(amount)\n",
        "query result:\n    from totals\n"
        "    full join lows on lows.note == totals.note\n"
        "    select:\n        totals.note\n        totals.n\n        lows.low\n",
        "WITH `q0` AS (SELECT `s0`.`note` AS `c0`, COUNT(*) AS `c1`"
        " FROM `main`.`orders` AS `s0` GROUP BY `s0`.`note` COLLATE BINARY),"
        " `q1` AS (SELECT `s0`.`note` AS `c0`, MIN(`s0`.`amount`) AS `c1`"
        " FROM `main`.`orders` AS `s0` WHERE `s0`.`amount` < 0"
        " GROUP BY `s0`.`note` COLLATE BINARY)"
        " SELECT `s0`.`c0` AS `note`, `s0`.`c1` AS `n`, `s1`.`c1` AS `low`"
        " FROM `q0` AS `s0`"
        " FULL JOIN `q1` AS `s1` ON `s1`.`c0` COLLATE BINARY = `s0`.`c0`",
        [(None, 1, None), ("a", 2, -8), ("b", 3, None)],
    ),
    "any": (
        "query totals:\n    from orders\n    group by note\n    select:\n"
        "        note\n        s = sum(amount)\n",
        "query result:\n    from orders\n"
        "    where any(t.note == orders.note and t.s > 5 for t in totals)\n"
        "    select:\n        id\n"
        "        alone = not any(t.s == orders.amount for t in totals)\n",
        "WITH `q0` AS MATERIALIZED"
        " (SELECT `s0`.`note` AS `c0`, CAST(SUM(`s0`.`amount`) AS INTEGER) AS `c1`"
        " FROM `main`.`orders` AS `s0` GROUP BY `s0`.`note` COLLATE BINARY)"
        " SELECT `s0`.`id` AS `id`, NOT EXISTS (SELECT 1 FROM `q0` AS `s2`"
        " WHERE `s2`.`c1` = `s0`.`amount`) AS `alone`"
        " FROM `main`.`orders` AS `s0` WHERE EXISTS (SELECT 1 FROM `q0` AS `s1`"
        " WHERE (`s1`.`c0` COLLATE BINARY = `s0`.`note`) AND (`s1`.`c1` > 5))",
        [(4, 1), (5, 1), (6, 1)],
    ),
    "any of values": (
        "query known:\n    values(label: Text, top: Int):\n"
        '        "a", 1\n        "b", 9\n',
        "query result:\n    from orders\n"
        "    where any(k.label == orders.note and orders.amount < k.top"
        " for k in known)\n    select id\n",
        "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
        " WHERE EXISTS (SELECT 1 FROM (VALUES ('a', 1), ('b', 9)) AS `s1`"
        " WHERE (`s1`.`column1` COLLATE BINARY = `s0`.`note`)"
        " AND (`s0`.`amount` < `s1`.`column2`))",
        [(2,), (4,), (5,), (6,)],
    ),
    # The LIMIT stays inside the subquery, which runs once.
    "in": (
        "query largest:\n    from orders\n    select id\n"
        "    order by amount desc, id\n    limit 2\n",
        "query result:\n    from orders\n    where id in largest\n    select id\n",
        "WITH `q0` AS (SELECT `s0`.`id` AS `c0` FROM `main`.`orders` AS `s0`"
        " ORDER BY `s0`.`amount` DESC NULLS LAST, `s0`.`id` ASC NULLS LAST LIMIT 2)"
        " SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
        " WHERE `s0`.`id` IN (SELECT `s1`.`c0` FROM `q0` AS `s1`)",
        [(4,), (5,)],
    ),
    # `None in kept` is None, and so is a value beside a `None` that no row equals.
    "in with None": (
        'query kept:\n    from orders\n    where note != "b" or note is None\n'
        "    select note\n",
        "query result:\n    from orders\n"
        "    select:\n        id\n        kept = note in kept\n"
        "        gone = note not in kept\n",
        "WITH `q0` AS MATERIALIZED (SELECT `s0`.`note` AS `c0`"
        " FROM `main`.`orders` AS `s0`"
        " WHERE (`s0`.`note` COLLATE BINARY <> 'b') OR (`s0`.`note` IS NULL))"
        " SELECT `s0`.`id` AS `id`,"
        " `s0`.`note` COLLATE BINARY IN (SELECT `s1`.`c0` FROM `q0` AS `s1`) AS `kept`,"
        " `s0`.`note` COLLATE BINARY NOT IN (SELECT `s2`.`c0` FROM `q0` AS `s2`)"
        " AS `gone` FROM `main`.`orders` AS `s0`",
        [(1, 1, 0), (2, 1, 0), *((n, None, None) for n in range(3, 7))],
    ),
    "in values": (
        "query known:\n    values(top: Int):\n        7\n        -8\n",
        "query result:\n    from orders\n    where amount + 0 in known\n"
        "    select id\n",
        "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
        " WHERE (`s0`.`amount` + 0)"
        " IN (SELECT `s1`.`column1` FROM (VALUES (7), (-8)) AS `s1`)",
        [(2,), (4,), (5,)],
    ),
    # Without the `+`, SQLite gives the tested average back as an INTEGER.
    "in Float": (
        "query means:\n    from orders\n    group by note\n    select:\n"
        "        mean = avg(amount)\n        n = count()\n\n"
        "query prices:\n    from orders\n    select price\n",
        "query result:\n    from means\n    where mean not in prices\n"
        "    group by mean\n    select:\n        mean\n        n = sum(n)\n",
        "WITH `q0` AS (SELECT AVG(CAST(`s0`.`amount` AS REAL)) AS `c0`, COUNT(*) AS `c1`"
        " FROM `main`.`orders` AS `s0` GROUP BY `s0`.`note` COLLATE BINARY),"
        " `q1` AS (SELECT `s0`.`price` AS `c0` FROM `main`.`orders` AS `s0`)"
        " SELECT `s0`.`c0` + 0e0 AS `mean`, SUM(`s0`.`c1`) AS `n` FROM `q0` AS `s0`"
        " WHERE `s0`.`c0` NOT IN (SELECT +`s1`.`c0` FROM `q1` AS `s1`)"
        " GROUP BY `s0`.`c0`",
        [(-2.5, 2), (14 / 3, 3), (5.0, 1)],
    ),
    "exists": (
        "query late:\n    from orders\n    where amount > 100\n    select id\n",
        "query result:\n    from orders\n    where exists orders and not (exists late)\n"
        "    select:\n        id\n        late = exists late\n",
        "WITH `q0` AS MATERIALIZED (SELECT 1 AS `c0` FROM `main`.`orders` AS `s0`"
        " WHERE `s0`.`amount` > 100)"
        " SELECT `s0`.`id` AS `id`, EXISTS (SELECT 1 FROM `q0` AS `s3`) AS `late`"
        " FROM `main`.`orders` AS `s0`"
        " WHERE EXISTS (SELECT 1 FROM `main`.`orders` AS `s1`)"
        " AND (NOT EXISTS (SELECT 1 FROM `q0` AS `s2`))",
        [(n, 0) for n in range(1, 7)],
    ),
    # One aggregate without groups is one row, and its range holds in the reader.
    "scalar": (
        "query total:\n    from orders\n    select:\n        high = max(amount)\n"
        "        n = count()\n",
        "query result:\n    from orders\n    where amount == scalar total.high\n"
        "    select:\n        id\n        rest = (scalar total.high) - amount\n",
        "WITH `q0` AS MATERIALIZED (SELECT MAX(`s0`.`amount`) AS `c0`"
        " FROM `main`.`orders` AS `s0`)"
        " SELECT `s0`.`id` AS `id`,"
        " (SELECT `s2`.`c0` FROM `q0` AS `s2`) - `s0`.`amount` AS `rest`"
        " FROM `main`.`orders` AS `s0`"
        " WHERE `s0`.`amount` = (SELECT `s1`.`c0` FROM `q0` AS `s1`)",
        [(4, 0), (5, 0)],
    ),
    # SQLite would group again for each row that the test runs on, and so for a value computed
    # over an aggregate.
    "groups in an any": (
        "query totals:\n    from orders\n    group by note\n    select:\n"
        "        note\n        n = count()\n",
        "query result:\n    from orders\n"
        "    where any(t.n > orders.amount for t in totals)\n    select id\n",
        "WITH `q0` AS MATERIALIZED (SELECT COUNT(*) AS `c0`"
        " FROM `main`.`orders` AS `s0` GROUP BY `s0`.`note` COLLATE BINARY)"
        " SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
        " WHERE EXISTS (SELECT 1 FROM `q0` AS `s1` WHERE `s1`.`c0` > `s0`.`amount`)",
        [(2,), (6,)],
    ),
    "a value over an aggregate in an any": (
        "query spread:\n    from orders\n    select high = max(amount) - min(amount)\n",
        "query result:\n    from orders\n"
        "    where any(s.high < orders.amount * 3 for s in spread)\n    select id\n",
        "WITH `q0` AS MATERIALIZED (SELECT MAX(`s0`.`amount`) - MIN(`s0`.`amount`)"
        " AS `c0` FROM `main`.`orders` AS `s0`)"
        " SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
        " WHERE EXISTS (SELECT 1 FROM `q0` AS `s1`"
        " WHERE `s1`.`c0` < (`s0`.`amount` * 3))",
        [(4,), (5,)],
    ),
    "a test in an any": (
        "query repeated:\n    from orders\n"
        "    where any(o.note == orders.note and o.id < orders.id for o in orders)\n"
        "    select amount\n",
        "query result:\n    from orders\n"
        "    where any(r.amount > orders.amount for r in repeated)\n    select id\n",
        "WITH `q0` AS MATERIALIZED (SELECT `s0`.`amount` AS `c0`"
        " FROM `main`.`orders` AS `s0`"
        " WHERE EXISTS (SELECT 1 FROM `main`.`orders` AS `s1`"
        " WHERE (`s1`.`note` COLLATE BINARY = `s0`.`note`)"
        " AND (`s1`.`id` < `s0`.`id`)))"
        " SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
        " WHERE EXISTS (SELECT 1 FROM `q0` AS `s1` WHERE `s1`.`c0` > `s0`.`amount`)",
        [(1,), (2,), (3,), (6,)],
    ),
    # SQLite finds the rows of an equality in an index, which it builds only over a relation that
    # it computed.
    "a key in an any": (
        "query good:\n    from orders\n    where ok\n    select amount\n",
        "query result:\n    from orders\n"
        "    where any(g.amount == orders.id and g.amount > 3 for g in good)\n"
        "    select id\n",
        "WITH `q0` AS MATERIALIZED (SELECT `s0`.`amount` AS `c0`"
        " FROM `main`.`orders` AS `s0` WHERE `s0`.`ok`)"
        " SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
        " WHERE EXISTS (SELECT 1 FROM `q0` AS `s1`"
        " WHERE (`s1`.`c0` = `s0`.`id`) AND (`s1`.`c0` > 3))",
        [(5,)],
    ),
    # A range test can use an index of the table, which the relation computed would not have.
    "a range in an any": (
        "query good:\n    from orders\n    where ok\n    select amount\n",
        "query result:\n    from orders\n"
        "    where any(g.amount > orders.id for g in good)\n    select id\n",
        "WITH `q0` AS (SELECT `s0`.`amount` AS `c0`"
        " FROM `main`.`orders` AS `s0` WHERE `s0`.`ok`)"
        " SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
        " WHERE EXISTS (SELECT 1 FROM `q0` AS `s1` WHERE `s1`.`c0` > `s0`.`id`)",
        [(1,), (2,), (3,), (4,), (5,), (6,)],
    ),
    "a computed key of a join": (
        "query next:\n    from orders\n    select:\n        id\n"
        "        after = id + 1\n",
        "query result:\n    from orders\n    left join next on next.after == orders.id\n"
        "    select:\n        orders.id\n        before = next.id\n",
        "WITH `q0` AS MATERIALIZED (SELECT `s0`.`id` AS `c0`,"
        " CAST(`s0`.`id` + 1 AS INTEGER) AS `c1` FROM `main`.`orders` AS `s0`)"
        " SELECT `s0`.`id` AS `id`, `s1`.`c0` AS `before`"
        " FROM `main`.`orders` AS `s0`"
        " LEFT JOIN `q0` AS `s1` ON `s1`.`c1` = `s0`.`id`",
        [(1, None), (2, 1), (3, 2), (4, 3), (5, 4), (6, 5)],
    ),
    # One index holds both fields.
    "a computed and a plain key of a join": (
        "query next:\n    from orders\n    select:\n        ok\n"
        "        after = id + 1\n",
        "query result:\n    from orders\n"
        "    left join next on next.after == orders.id and next.ok == orders.ok\n"
        "    select:\n        orders.id\n        before = next.after - 1\n",
        "WITH `q0` AS MATERIALIZED (SELECT `s0`.`ok` AS `c0`,"
        " CAST(`s0`.`id` + 1 AS INTEGER) AS `c1` FROM `main`.`orders` AS `s0`)"
        " SELECT `s0`.`id` AS `id`, `s1`.`c1` - 1 AS `before`"
        " FROM `main`.`orders` AS `s0` LEFT JOIN `q0` AS `s1`"
        " ON (`s1`.`c1` = `s0`.`id`) AND (`s1`.`c0` = `s0`.`ok`)",
        [(1, None), (2, None), (3, None), (4, 3), (5, 4), (6, None)],
    ),
    # SQLite writes no relation that groups into its reader, whatever it joins.
    "a grouped join in a join": (
        "query next:\n    from orders\n    select after = id + 1\n\n"
        "query totals:\n    from orders\n"
        "    inner join next on next.after == orders.id\n    group by orders.ok\n"
        "    select:\n        ok = orders.ok\n        n = count()\n",
        "query result:\n    from orders\n    inner join totals on totals.ok == orders.ok\n"
        "    where orders.id < 3\n    select:\n        orders.id\n        totals.n\n",
        "WITH `q0` AS MATERIALIZED (SELECT CAST(`s0`.`id` + 1 AS INTEGER) AS `c0`"
        " FROM `main`.`orders` AS `s0`),"
        " `q1` AS (SELECT `s0`.`ok` AS `c0`, COUNT(*) AS `c1`"
        " FROM `main`.`orders` AS `s0` INNER JOIN `q0` AS `s1`"
        " ON `s1`.`c0` = `s0`.`id` GROUP BY `s0`.`ok`)"
        " SELECT `s0`.`id` AS `id`, `s1`.`c1` AS `n` FROM `main`.`orders` AS `s0`"
        " INNER JOIN `q1` AS `s1` ON `s1`.`c0` = `s0`.`ok` WHERE `s0`.`id` < 3",
        [(1, 3), (2, 2)],
    ),
    # SQLite builds no index for this JOIN.
    "a computed key of a right join": (
        "query next:\n    from orders\n    select after = id + 1\n",
        "query result:\n    from orders\n    right join next on next.after == orders.id\n"
        "    select orders.id\n",
        "WITH `q0` AS (SELECT CAST(`s0`.`id` + 1 AS INTEGER) AS `c0`"
        " FROM `main`.`orders` AS `s0`)"
        " SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
        " RIGHT JOIN `q0` AS `s1` ON `s1`.`c0` = `s0`.`id`",
        [(2,), (3,), (4,), (5,), (6,), (None,)],
    ),
    "a sum in an any": (
        "query totals:\n    from orders\n    group by ok\n    select n = count(id)\n",
        "query result:\n    from orders\n"
        "    where not any(orders.id == t.n for t in totals)\n    select id\n",
        "WITH `q0` AS MATERIALIZED (SELECT CAST(COUNT(`s0`.`id`) AS INTEGER) AS `c0`"
        " FROM `main`.`orders` AS `s0` GROUP BY `s0`.`ok`)"
        " SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
        " WHERE NOT EXISTS (SELECT 1 FROM `q0` AS `s1`"
        " WHERE `s0`.`id` = `s1`.`c0`)",
        [(1,), (3,), (5,), (6,)],
    ),
}


def _uncast(sql: str) -> str:
    """`sql` with the columns of its relations as they are computed."""
    return re.sub(
        r"CAST\(((?:(?! AS ).)+) AS (?:INTEGER|REAL|TEXT)\)(?= AS `c\d+`)", r"\1", sql
    )


@pytest.mark.parametrize(
    ("below", "key"),
    [
        ("    where ok\n    select v = amount\n", "id"),
        ("    select v = amount + 1\n", "id"),
        ("    group by note\n    select v = count()\n", "id"),
        ("    group by note\n    select v = max(amount) + 1\n", "id"),
        ("    select v = price + 0.5\n", "price"),
        ("    group by price\n    select v = price, n = count()\n", "price"),
        ("    select distinct v = price\n", "price"),
        ("    select v = trim(note)\n", "note"),
    ],
)
@pytest.mark.parametrize("through", [False, True])
@pytest.mark.parametrize(
    "reader",
    [
        "    where any(k.v == orders.{} for k in keys)\n    select id\n",
        "    select:\n        id\n        found = any(orders.{} == k.v for k in keys)\n",
        "    where not any(same_value(orders.{}, k.v) for k in keys)\n    select id\n",
        "    where any(any(o.id > 5 for o in orders) and k.v == orders.{} for k in keys)\n"
        "    select id\n",
        "    left join keys on keys.v == orders.{}\n    select orders.id\n",
    ],
)
def test_sqlite_finds_the_rows_of_a_definition_in_an_index(
    tmp_path: Path, reader: str, through: bool, below: str, key: str
) -> None:
    """Not by a scan for each row of the reader, whatever computes the column."""
    name = "lower" if through else "keys"
    body = f"query result:\n    from orders\n{reader.format(key)}\n"
    body += f"query {name}:\n    from orders\n{below}"
    if through:
        body += "\nquery keys:\n    from lower\n    where v is not None\n    select v\n"
    status, document = emit(tmp_path, body, _ranges(amount=(-9, 9), id=(0, 9)))
    assert status == "VERIFIED", document
    sql = document["sql"]
    plan = [row[3] for row in _groups(f"EXPLAIN QUERY PLAN {sql}", COMPUTED_ROWS)]
    assert any("AUTOMATIC" in step for step in plan), (sql, plan)
    plain = _uncast(sql).replace(" MATERIALIZED", "")
    assert ("CAST(" in sql) is (below != "    where ok\n    select v = amount\n"), sql
    assert _groups(sql, COMPUTED_ROWS) == _groups(plain, COMPUTED_ROWS)


ITEMS = """shape Item:
    id: Int
    ok: Bool | None
    ratio: Float | None
    note: Text | None
    day: Date | None
    at: Timestamp | None
source orders: Item = sqlite.table("orders")
"""


@pytest.mark.parametrize(
    ("field", "value", "name"),
    [
        ("id", "id - 1", "INTEGER"),
        ("ok", "not ok", "INTEGER"),
        ("ratio", "ratio * 1.0", "REAL"),
        ("note", "trim(note)", "TEXT"),
        ("day", "date_of(at)", "TEXT"),
        ("at", 'date_trunc("day", at)', "TEXT"),
    ],
)
@pytest.mark.parametrize(
    "declared", ["day TEXT, at TEXT) STRICT", "day DATE, at DATETIME)"]
)
def test_the_type_of_a_computed_key_changes_no_value(
    tmp_path: Path, declared: str, field: str, value: str, name: str
) -> None:
    """The CAST gives an index of the column to a test, and the values as they were."""
    body = (
        f"query result:\n    from orders\n    left join keys on keys.v == orders.{field}\n    select:\n"
        f"        orders.id\n        other = keys.id\n        v = keys.v\n\n"
        f"query keys:\n    from orders\n    select:\n        id\n        v = {value}\n"
    )
    kinds = ("Int", "Bool", "Float", "Text", "Date", "Timestamp")
    fields = [
        (found, kind, found != "id")
        for found, kind in zip(("id", "ok", "ratio", "note", "day", "at"), kinds)
    ]
    contract = sqlite.contract(sqlite.source_entry(fields=tuple(fields)))
    contract["sources"][0]["fields"][0]["representation"]["domain"].update(
        min="0", max="99"
    )
    status, document = emit(tmp_path, body, contract, ITEMS)
    assert status == "VERIFIED", document
    sql = document["sql"]
    assert re.search(rf"CAST\(.+ AS {name}\) AS `c1` FROM", sql), sql
    rows = [
        (1, 1, -0.0, "A", "2020-01-01", "2020-01-02 03:04:05.000006"),
        (2, 0, 0.0, "a", "2020-01-02", "2020-01-02 00:00:00.000000"),
        (3, None, 5.0, " a", "2020-01-02", "2020-01-01 23:59:59.999999"),
        (4, 1, 1e300, "12", None, None),
        (5, 0, 0.1, "", "0001-01-01", "9999-12-31 00:00:00.000000"),
        (6, None, None, None, "2020-01-01", "2020-01-01 00:00:00.000000"),
    ]
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE orders (id INTEGER NOT NULL, ok INTEGER, ratio REAL,"
            f" note TEXT COLLATE NOCASE, {declared}"
        )
        connection.executemany("INSERT INTO orders VALUES (?, ?, ?, ?, ?, ?)", rows)
        found, plain = (
            sorted(
                connection.execute(f"SELECT *, typeof(`v`) FROM ({text})"),
                key=repr,
            )
            for text in (sql, _uncast(sql))
        )
        plan = [row[3] for row in connection.execute(f"EXPLAIN QUERY PLAN {sql}")]
    assert repr(found) == repr(plain)
    assert {row[3] for row in found} == {name.lower(), "null"}
    assert any("AUTOMATIC" in step for step in plan), plan


TRIPS = """shape Trip:
    id: Int
    day: Date
    at: Timestamp
    trip_key = unique(id)
source trips: Trip = sqlite.table("trips")
source stops: Trip = sqlite.table("stops")

query keys:
    from stops
    select:
        id
        v = date_of(at)

query totals:
    from keys
    group by v
    select:
        v
        n = count()

query days:
    from trips
    where id >= 0
    select:
        id
        v = day
"""


@pytest.mark.parametrize(
    ("body", "on"),
    [
        # One input stands behind the other.
        (
            "    from trips\n    left join keys on keys.v == trips.day\n"
            "    select a = trips.id, b = keys.id\n",
            "ON `s1`.`c1` COLLATE BINARY = (+`s0`.`day`)",
        ),
        (
            "    from trips\n    left join stops on same_value(trips.day, stops.day)\n"
            "    select a = trips.id, b = stops.id\n",
            "ON (+`s0`.`day`) COLLATE BINARY IS NOT DISTINCT FROM `s1`.`day`",
        ),
        (
            "    from trips\n    left join stops on same_value(trips.day, stops.day)"
            " and trips.at == stops.at\n    select a = trips.id, b = stops.id\n",
            "ON ((+`s0`.`day`) COLLATE BINARY IS NOT DISTINCT FROM `s1`.`day`) AND",
        ),
        (
            "    from trips\n    left join stops on stops.at == trips.at\n"
            "    select a = trips.id, b = stops.id\n",
            "ON `s1`.`at` COLLATE BINARY = (+`s0`.`at`)",
        ),
        (
            "    from days\n    left join keys on keys.v == days.v\n"
            "    select a = days.id, b = keys.id\n",
            "ON `s1`.`c1` COLLATE BINARY = (+`s0`.`c1`)",
        ),
        (
            "    from trips\n    cross join stops\n    where stops.day == trips.day\n"
            "    select a = trips.id, b = stops.id\n",
            "WHERE (`s1`.`day` COLLATE BINARY = `s0`.`day`)"
            " AND (`s1`.`day` COLLATE BINARY = (+`s0`.`day`))",
        ),
        (
            "    from trips\n    inner join stops on stops.id == trips.id\n"
            "    inner join totals on totals.v == trips.day\n"
            "    select a = trips.id, b = totals.n\n",
            "CROSS JOIN `q1` AS `s2` ON (`s2`.`c0` COLLATE BINARY = `s0`.`day`)"
            " AND (`s2`.`c0` COLLATE BINARY = (+`s0`.`day`))",
        ),
        (
            "    from trips\n    where not any(k.v == trips.day for k in keys)\n"
            "    select a = id, b = id\n",
            "WHERE (`s1`.`c0` COLLATE BINARY = `s0`.`day`)"
            " AND (`s1`.`c0` COLLATE BINARY = (+`s0`.`day`))",
        ),
        (
            "    from trips\n    where any(trips.day == s.day for s in stops)\n"
            "    select a = id, b = id\n",
            "WHERE (`s0`.`day` COLLATE BINARY = `s1`.`day`)"
            " AND ((+`s0`.`day`) COLLATE BINARY = `s1`.`day`)",
        ),
        # The constant finds the rows of the first inputs by their own index.
        (
            "    from trips\n    cross join stops\n    where any(t.day == trips.day"
            ' and t.day == stops.day and t.day == "2000-03-05" for t in trips)\n'
            "    select a = trips.id, b = stops.id\n",
            "WHERE (((`s0`.`day` COLLATE BINARY = `s2`.`day`)"
            " AND ((+`s0`.`day`) COLLATE BINARY = `s2`.`day`))",
        ),
        (
            "    from trips\n    let t = trips\n    cross join stops\n    cross join t\n"
            "    where t.day == trips.day and t.day == stops.day"
            ' and t.day == "2000-03-05"\n'
            "    select a = trips.id, b = stops.id\n",
            "(`s1`.`day` COLLATE BINARY = `s2`.`day`)"
            " AND ((+`s1`.`day`) COLLATE BINARY = `s2`.`day`)",
        ),
        # SQLite chooses the first one.
        (
            "    from trips\n    inner join keys on keys.v == trips.day\n"
            "    where trips.id > 5\n    select a = trips.id, b = keys.id\n",
            "ON (`s1`.`c1` COLLATE BINARY = `s0`.`day`)"
            " AND (`s1`.`c1` COLLATE BINARY = (+`s0`.`day`))",
        ),
        # The `where` leaves out the rows without a match, so this is one too.
        (
            "    from trips\n    left join keys on keys.v == trips.day\n"
            "    where keys.id > 5 and trips.id > 5\n    select a = trips.id, b = keys.id\n",
            "ON (`s1`.`c1` COLLATE BINARY = `s0`.`day`)"
            " AND (`s1`.`c1` COLLATE BINARY = (+`s0`.`day`))",
        ),
    ],
)
def test_sqlite_finds_a_date_by_an_index_whatever_the_type_of_its_column(
    tmp_path: Path, body: str, on: str
) -> None:
    """A column declared DATE has NUMERIC affinity, beside which SQLite uses no index of a text."""
    fields = (("id", "Int", False), ("day", "Date", False), ("at", "Timestamp", False))
    entries = [sqlite.source_entry(name, fields) for name in ("trips", "stops")]
    for entry in entries:
        entry["fields"][0]["representation"]["domain"].update(min="0", max="999")
    status, document = emit(
        tmp_path, "query result:\n" + body, sqlite.contract(*entries), TRIPS
    )
    assert status == "VERIFIED", document
    sql = document["sql"]
    assert on in sql, sql
    text, date = "day TEXT, at TEXT", "day DATE, at DATETIME"
    found, work = [], []
    for trips, stops in ((text, text), (date, date), (date, text), (text, date)):
        ticks = count()
        with closing(sqlite3.connect(":memory:")) as connection:
            for name, declared in (("trips", trips), ("stops", stops)):
                connection.execute(
                    f"CREATE TABLE {name} (id INTEGER PRIMARY KEY, {declared})"
                )
                connection.execute(
                    "WITH n(i) AS (VALUES (1) UNION ALL SELECT i + 1 FROM n WHERE i < 500)"
                    f" INSERT INTO {name} SELECT i, date('2000-01-01', i || ' days'),"
                    " date('2000-01-01', i || ' days') || ' 10:00:00.000000' FROM n"
                )
                connection.execute(f"CREATE INDEX {name}_day ON {name}(day)")
            connection.set_progress_handler(lambda: next(ticks) * 0, 1000)
            found.append(sorted(connection.execute(sql)))
        work.append(next(ticks))
    assert all(rows == found[0] for rows in found)
    assert len(found[0]) in (0, 1, 495, 500)
    # One pass for each row of the other table takes more than 700,000 steps.
    assert max(work) < 200, work


RIDE_FIELDS = (
    ("id", "Int", False),
    ("n", "Int", False),
    ("t", "Text", True),
    ("day", "Date", False),
    ("at", "Timestamp", False),
    ("ins", "Instant", False),
)
RIDE_HEADER = """shape Ride:
    id: Int
    n: Int
    t: Text | None
    day: Date
    at: Timestamp
    ins: Instant
    ride_key = unique(id)
source rides: Ride = sqlite.table("rides")
source stops: Ride = sqlite.table("stops")
source legs: Ride = sqlite.table("legs")
"""


class Ride(NamedTuple):
    id: int
    n: int
    t: str | None
    day: str
    at: str
    ins: str


Rides = list[Ride]
Rows = Callable[[Rides, Rides, Rides], Iterable[tuple[Any, ...]]]


def _rides(size: int) -> dict[str, Rides]:
    """The rows of each table. Only case or a trailing space tells four texts apart, which are equal
    in a NOCASE or an RTRIM column, and four times fall on one day."""
    tables: dict[str, Rides] = {"rides": [], "stops": [], "legs": []}
    for shift, rows in enumerate(tables.values()):
        for i in range(1, size + 1):
            group, place = divmod(i + shift, 4)
            text = (f"k{group}", f"K{group}", f"k{group} ", f"K{group} ")[place]
            day = (date(2000, 1, 1) + timedelta(group)).isoformat()
            at = f"{day} 0{place}:00:00.000000"
            n = (i - 12) * 7 % size + 5 + shift * size // 2
            rows.append(Ride(i, n, text if i % 10 else None, day, at, at))
    return tables


def _fill(
    connection: sqlite3.Connection, size: int, collation: str, index: str | None
) -> None:
    """Create the tables. Their texts and times have this collation, and an index of each column has
    that of `index`: an empty one leaves it the column's own, and None makes no index."""
    kept = f"TEXT COLLATE {collation}"
    for name, rows in _rides(size).items():
        connection.execute(
            f"CREATE TABLE {name} (id INTEGER PRIMARY KEY, n INTEGER, t {kept},"
            f" day {kept}, at {kept}, ins {kept})"
        )
        connection.executemany(f"INSERT INTO {name} VALUES (?, ?, ?, ?, ?, ?)", rows)
        for column in () if index is None else Ride._fields[1:]:
            connection.execute(
                f"CREATE INDEX {name}_{column} ON {name}({column}{index})"
            )


def _ride_sql(tmp_path: Path, clauses: str) -> str:
    entries = [sqlite.source_entry(name, RIDE_FIELDS) for name in _rides(0)]
    body = f"query result:\n    from {clauses}\n"
    status, document = emit(tmp_path, body, sqlite.contract(*entries), RIDE_HEADER)
    assert status == "VERIFIED", document
    return document["sql"]


def _judge_rides(sql: str, rows: Rows, *, ordered: bool = False) -> None:
    """`sql` compares bytes, whatever collation the columns and their indexes have."""
    expected = list(rows(*_rides(40).values()))
    assert expected
    for collation, index in product(
        ("BINARY", "NOCASE", "RTRIM"), (None, "", " COLLATE BINARY")
    ):
        with closing(sqlite3.connect(":memory:")) as connection:
            _fill(connection, 40, collation, index)
            found = connection.execute(sql).fetchall()
        assert Counter(found) == Counter(expected), (collation, index, sql)
        assert not ordered or found == expected, sql


def _ride_plans(sql: str) -> Iterable[tuple[list[str], list[int]]]:
    """The plan of `sql` over tables whose indexes serve it, and its work at two sizes."""
    for collation, index in (("BINARY", ""), ("NOCASE", " COLLATE BINARY")):
        plan, work = [], []
        for size in (200, 800):
            with closing(sqlite3.connect(":memory:")) as connection:
                _fill(connection, size, collation, index)
                steps = connection.execute(f"EXPLAIN QUERY PLAN {sql}")
                plan = [step[3] for step in steps]
                ticks = count()
                connection.set_progress_handler(lambda: next(ticks) < 0, 100)
                connection.execute(sql).fetchall()
                work.append(next(ticks))
        yield plan, work


def _k9(ride: Ride) -> bool:
    return ride.t == "k9" or ride.n == 5


def _twice(ride: Ride) -> bool:
    return ride.t == "k9" and ride.n * 2 > 20 or ride.t == "K9 "


def _same(ride: Ride, stop: Ride) -> bool:
    return ride.t is not None and ride.t == stop.t


def _either(ride: Ride, stop: Ride) -> bool:
    return _same(ride, stop) or ride.n == stop.n


def _lower(ride: Ride) -> str | None:
    return None if ride.t is None else ride.t.lower()


def _few(stops: Rides) -> set[str | None]:
    return {stop.t for stop in stops[:5]}


def _late(stops: Rides) -> Rides:
    return [stop for stop in stops if stop.t == "k9" or stop.n > 40]


def _left(
    rides: Rides, stops: Rides, test: Callable[[Ride, Ride], bool] = _either
) -> list[tuple[int, int | None]]:
    """The ids of a LEFT JOIN, which are also the places of the rows."""
    return [
        (ride.id, found)
        for ride in rides
        for found in [stop.id for stop in stops if test(ride, stop)] or [None]
    ]


def _checked(branches: int) -> str:
    """The first branch of the `or` takes a row for which the check of the second one fails."""
    tests = [f't == "{t}" and big == 0' for t in ("k3", *map(str, range(2, branches)))]
    return (
        f"low\n    where n == 5 or {' or '.join(tests)}\n    select id\n\n"
        "table low:\n    from rides\n    select id, n, t, big = n * 4611686018427387904"
    )


BRANCHES: dict[str, Callable[[Ride], bool]] = {
    't == "k9" or n == 5': _k9,
    't == "k9" or t == "K9 "': lambda ride: ride.t in ("k9", "K9 "),
    't == "k9" or t is None': lambda ride: ride.t in ("k9", None),
    't == "k9" or day == "2000-01-02"': lambda ride: (
        ride.t == "k9" or ride.day == "2000-01-02"
    ),
    'at == "2000-01-10 01:00:00" or n == 5': lambda ride: (
        ride.at == "2000-01-10 01:00:00.000000" or ride.n == 5
    ),
    'n == 5 or ins == instant("2000-01-10 01:00:00", "UTC")': lambda ride: (
        ride.ins == "2000-01-10 01:00:00.000000" or ride.n == 5
    ),
    '"k9" <= t <= "k9 " or n == 5': lambda ride: (
        "k9" <= (ride.t or "") <= "k9 " or ride.n == 5
    ),
    't < "K1" or n == 5': lambda ride: (ride.t or "k") < "K1" or ride.n == 5,
    't in ("k9", "K8") or n == 5': lambda ride: ride.t in ("k9", "K8") or ride.n == 5,
    't like "k9%" or t == "K9"': lambda ride: (
        (ride.t or "").startswith("k9") or ride.t == "K9"
    ),
    'same_value(t, "k9") or n == 5': _k9,
    '(t == "k9" or n == 5) and day > "2000-01-05"': lambda ride: (
        _k9(ride) and ride.day > "2000-01-05"
    ),
    '"k9" == t or n == 5': _k9,
    'same_value("k9", t) or n == 5': _k9,
    '"k9" <= t <= lower(t) or n == 5': lambda ride: (
        ride.t is not None and "k9" <= ride.t <= ride.t.lower() or ride.n == 5
    ),
    'lower(t) <= t <= "k1" or n == 5': lambda ride: (
        ride.t is not None and ride.t.lower() <= ride.t <= "k1" or ride.n == 5
    ),
    'day <= "2000-01-05" <= date_of(at) or n == 5': lambda ride: (
        ride.day <= "2000-01-05" <= ride.at[:10] or ride.n == 5
    ),
    'nullif(t, "K9") == "k9" and n > 5 or n == 5': _k9,
    "Text(5) == t or n == 5": lambda ride: ride.n == 5,
    't == "k9" and months_between(date_of(at), day) == 0 or n == 5': _k9,
    # Nine branches, none with a check.
    " or ".join(f'day == "2000-01-{day:02}"' for day in range(1, 10)): lambda ride: (
        "2000-01-01" <= ride.day <= "2000-01-09"
    ),
}
K9 = 'rides\n    where t == "k9" or n == 5\n'
TWICE = 't == "k9" and {0} > 20 or t == "K9 "'
ON = "{0}.t == rides.t or {0}.n == rides.n"
PAIR = "\n    select a = rides.id, b = stops.id"
FEW = "\n\ntable few:\n    from stops\n    where id < 6\n    select t"
LATE = (
    '\n\ntable late:\n    from stops\n    where t == "k9" or n > 40\n'
    "    select id, t, low = lower(t)"
)
OF_BOTH = "rides\n    inner join legs on legs.id == rides.id\n    left join "


def _either_text(rides: Rides, stops: Rides, legs: Rides) -> list[tuple[int, Any]]:
    """The rows of a LEFT JOIN of the stops with the text of the ride or of its leg."""
    texts = [{ride.t, leg.t} - {None} for ride, leg in zip(rides, legs)]
    return _left(rides, stops, lambda ride, stop: stop.t in texts[ride.id - 1])


INPUT = r"(FROM|JOIN) \(SELECT "  # around a table or a relation
# SQLite makes a list of two equalities of one column, and compares it by the collation of that.
ONE_TEXT: dict[str, tuple[str, Rows]] = {
    "a left join of a table that shows one text twice": (
        f"{OF_BOTH}near on near.t == rides.t or legs.t == near.name\n"
        "    select a = rides.id, b = near.id\n\n"
        "table near:\n    from stops\n    select id, t, name = t",
        _either_text,
    ),
    "a left join by one text twice in a branch": (
        f"{OF_BOTH}stops on stops.n > 40"
        f" and (stops.t == rides.t or stops.t == legs.t) or stops.id == rides.n{PAIR}",
        lambda rides, stops, legs: _left(
            rides,
            stops,
            lambda ride, stop: (
                stop.n > 40
                and stop.t is not None
                and stop.t in (ride.t, legs[ride.id - 1].t)
                or stop.id == ride.n
            ),
        ),
    ),
}
EITHER: dict[str, tuple[str, Rows]] = {
    **ONE_TEXT,
    **{
        test: (
            f"rides\n    where {test}\n    select id",
            lambda rides, stops, legs, kept=kept: [
                (ride.id,) for ride in rides if kept(ride)
            ],
        )
        for test, kept in BRANCHES.items()
    },
    "eight with a check": (_checked(8), lambda rides, stops, legs: [(12,)]),
    "a check by a name": (
        f"rides\n    let twice = n * 2\n    where {TWICE.format('twice')}\n    select id",
        lambda rides, stops, legs: [(ride.id,) for ride in rides if _twice(ride)],
    ),
    "a column of a table": (
        "marked\n    where own\n    select id\n\n"
        'table marked:\n    from rides\n    select id, own = t == "k9" or n == 5',
        lambda rides, stops, legs: [(ride.id,) for ride in rides if _k9(ride)],
    ),
    "count": (
        f"{K9}    select c = count()",
        lambda rides, stops, legs: [(sum(map(_k9, rides)),)],
    ),
    "groups": (
        f"{K9}    group by t\n    select t, c = count()",
        lambda rides, stops, legs: Counter(r.t for r in rides if _k9(r)).items(),
    ),
    "a window": (
        f"{K9}    select id, place = row_number() window(order by id desc)",
        lambda rides, stops, legs: [
            (ride.id, place)
            for place, ride in enumerate(filter(_k9, reversed(rides)), 1)
        ],
    ),
    "the next page": (
        'rides\n    where t > "K9" or t == "K9" and id > 36\n    select t, id\n'
        "    order by t, id\n    limit 5",
        lambda rides, stops, legs: sorted(
            (r.t, r.id) for r in rides if r.t and (r.t, r.id) > ("K9", 36)
        )[:5],
    ),
    "an inner join": (
        f"rides\n    inner join stops on {ON.format('stops')}{PAIR}",
        lambda rides, stops, legs: [pair for pair in _left(rides, stops) if pair[1]],
    ),
    "an inner join by a computed text": (
        "rides\n    inner join stops on stops.t == lower(rides.t)"
        f" or stops.n == rides.n{PAIR}",
        lambda rides, stops, legs: [
            pair
            for pair in _left(
                rides,
                stops,
                lambda ride, stop: (
                    ride.t is not None and ride.t.lower() == stop.t or ride.n == stop.n
                ),
            )
            if pair[1]
        ],
    ),
    "a left join": (
        f"rides\n    left join stops on {ON.format('stops')}{PAIR}",
        lambda rides, stops, legs: _left(rides, stops),
    ),
    **{
        f"a left join by a range with {sign}": (
            f"rides\n    left join stops on stops.t {sign} rides.t and stops.day == rides.day"
            f" or stops.n == rides.n{PAIR}",
            lambda rides, stops, legs, holds=holds: _left(
                rides,
                stops,
                lambda ride, stop: (
                    stop.day == ride.day
                    and stop.t is not None
                    and ride.t is not None
                    and holds(stop.t, ride.t)
                    or stop.n == ride.n
                ),
            ),
        )
        for sign, holds in {"<": lt, "<=": le, ">": gt, ">=": ge}.items()
    },
    # Two rows without a text have the same value, so the `where` leaves those of `rides` out.
    "a left join by the same value": (
        "rides\n    left join stops on same_value(stops.t, rides.t) or stops.n == rides.n\n"
        f"    where rides.t is not None{PAIR}",
        lambda rides, stops, legs: _left([ride for ride in rides if ride.t], stops),
    ),
    "a left join by one text twice, not as a list": (
        "rides\n    left join stops on same_value(rides.day, stops.day) and stops.id > 3"
        f" or rides.t <= stops.t <= rides.t or stops.t == rides.t{PAIR}",
        lambda rides, stops, legs: _left(
            rides,
            stops,
            lambda ride, stop: (
                ride.day == stop.day and stop.id > 3 or _same(ride, stop)
            ),
        ),
    ),
    "a left join by a pattern": (
        f'rides\n    left join stops on stops.t like "k9 %" or stops.t == rides.t{PAIR}',
        lambda rides, stops, legs: _left(
            rides, stops, lambda ride, stop: stop.t == "k9 " or _same(ride, stop)
        ),
    ),
    "two left joins": (
        f"rides\n    left join stops on {ON.format('stops')}\n"
        f"    left join legs on {ON.format('legs')}{PAIR}, c = legs.id",
        lambda rides, stops, legs: [
            (ride, stop, leg)
            for ride, stop in _left(rides, stops)
            for _, leg in _left(rides[ride - 1 : ride], legs)
        ],
    ),
    # No index serves the list, and a COLLATE in the `or` would leave none for its branches.
    "a left join by an or beside a list": (
        "rides\n    left join stops on (rides.t == stops.t or stops.id == rides.n)"
        f" and len(stops.t) in (2, 3){PAIR}",
        lambda rides, stops, legs: _left(
            rides,
            [stop for stop in stops if len(stop.t or "") in (2, 3)],
            lambda ride, stop: _same(ride, stop) or stop.id == ride.n,
        ),
    ),
    "a left join by two texts beside a list": (
        "rides\n    left join stops on (stops.t == rides.t or stops.at == rides.at)"
        f" and len(stops.t) in (2, 3){PAIR}",
        lambda rides, stops, legs: _left(
            rides,
            [stop for stop in stops if len(stop.t or "") in (2, 3)],
            lambda ride, stop: _same(ride, stop) or stop.at == ride.at,
        ),
    ),
    # The SQL compares COALESCE(rides.t, x''), which has no collation, with a NOCASE column.
    "a left join by a text beside an or and a list": (
        "rides\n    left join stops on rides.t == stops.t"
        f" and (stops.day == rides.day or stops.n == 25) and len(stops.t) in (2, 3){PAIR}",
        lambda rides, stops, legs: _left(
            rides,
            [stop for stop in stops if len(stop.t or "") in (2, 3)],
            lambda ride, stop: (
                _same(ride, stop) and (stop.day == ride.day or stop.n == 25)
            ),
        ),
    ),
    "a left join beside a list": (
        "rides\n    left join stops on rides.t == stops.t and stops.n in (25, 26, 58)\n"
        f'    where rides.t == "k9" or rides.n == 5{PAIR}',
        lambda rides, stops, legs: _left(
            [ride for ride in rides if _k9(ride)],
            [stop for stop in stops if stop.n in (25, 26, 58)],
            _same,
        ),
    ),
    "a left join by one text twice that the where makes an inner one": (
        "rides\n    inner join legs on legs.id == rides.id\n"
        "    left join stops on stops.t == rides.t or stops.t == legs.t\n"
        f"    where stops.n > 0{PAIR}",
        lambda rides, stops, legs: [
            (ride.id, stop.id)
            for ride, leg in zip(rides, legs)
            for stop in stops
            if stop.t is not None and stop.t in (ride.t, leg.t)
        ],
    ),
    "an equality beside an or of the other input": (
        "rides\n    cross join stops\n    where rides.t == stops.t"
        f' and (stops.t == "k9" or stops.n == 25){PAIR}',
        lambda rides, stops, legs: [
            (ride.id, stop.id)
            for ride, stop in product(rides, stops)
            if _same(ride, stop) and (stop.t == "k9" or stop.n == 25)
        ],
    ),
    "a left join that the where makes an inner one": (
        "rides\n    left join stops on stops.id == rides.id\n"
        f'    where stops.t == "k9" or stops.n == 25{PAIR}',
        lambda rides, stops, legs: [
            (stop.id, stop.id) for stop in stops if stop.t == "k9" or stop.n == 25
        ],
    ),
    # SQLite itself makes no INNER JOIN of this one, and would find no row of `stops` by its text.
    "a left join of which only Pietto proves that": (
        "rides\n    left join stops on stops.t == rides.t\n"
        f'    where stops.t == "k9" or stops.n == 25 and stops.day is not None{PAIR}',
        lambda rides, stops, legs: [
            (a, b)
            for a, b in _left(rides, stops, _same)
            if b and (stops[b - 1].t == "k9" or stops[b - 1].n == 25)
        ],
    ),
    "a text in a table": (
        f"rides\n    where t in few or n == 5\n    select id{FEW}",
        lambda rides, stops, legs: [
            (ride.id,)
            for ride in rides
            if ride.t and ride.t in _few(stops) or ride.n == 5
        ],
    ),
    "a branch with an any": (
        "rides\n    where n < 7 and any(l.t == rides.t for l in legs)"
        ' or t == "k9"\n    select id',
        lambda rides, stops, legs: [
            (ride.id,)
            for ride in rides
            if ride.t == "k9" or ride.n < 7 and any(_same(ride, leg) for leg in legs)
        ],
    ),
    "an inner join by a computed text first": (
        "rides\n    inner join stops on lower(rides.t) == stops.t"
        f" or stops.n == rides.n{PAIR}",
        lambda rides, stops, legs: [
            pair
            for pair in _left(
                rides,
                stops,
                lambda ride, stop: (
                    ride.t is not None and ride.t.lower() == stop.t or ride.n == stop.n
                ),
            )
            if pair[1]
        ],
    ),
    "a left join by a text of the right side first": (
        "rides\n    left join stops on stops.t == rides.t\n"
        f'    where rides.t == "k9" or rides.n == 5{PAIR}',
        lambda rides, stops, legs: _left(
            [ride for ride in rides if _k9(ride)], stops, _same
        ),
    ),
    "a distinct table joined left": (
        "rides\n    left join late on late.t == rides.t\n"
        "    select a = rides.id, b = late.t\n\n"
        'table late:\n    from stops\n    where t == "k9" or n == 45\n'
        "    select distinct t",
        lambda rides, stops, legs: [
            (ride.id, ride.t if ride.t in texts else None)
            for texts in [{stop.t for stop in stops if stop.t == "k9" or stop.n == 45}]
            for ride in rides
        ],
    ),
    "a joined table joined left": (
        "rides\n    left join late on late.t == rides.t\n"
        "    select a = rides.id, b = late.id\n\n"
        "table late:\n    from stops\n    inner join legs on legs.id == stops.id\n"
        '    where stops.t == "k9" or stops.n > 40\n    select stops.id, stops.t',
        lambda rides, stops, legs: _left(rides, _late(stops), _same),
    ),
    "a distinct reader": (
        "rides\n    left join late on late.id == rides.id\n"
        f"    select distinct a = rides.id, b = late.low{LATE}",
        lambda rides, stops, legs: [
            (ride.id, _lower(stop) if stop in _late(stops) else None)
            for ride, stop in zip(rides, stops)
        ],
    ),
    "a flag of a joined reader": (
        "flagged\n    inner join stops on stops.id == flagged.id\n"
        "    where flagged.own\n    select a = flagged.id, b = stops.id\n\n"
        'table flagged:\n    from rides\n    select id, own = t == "k9" or n == 5',
        lambda rides, stops, legs: [(ride.id, ride.id) for ride in rides if _k9(ride)],
    ),
    "any beside a constant": (
        f'rides\n    where any(s.day == "2000-01-06" and ({ON.format("s")})'
        " for s in stops)\n    select id",
        lambda rides, stops, legs: [
            (ride.id,)
            for ride in rides
            if any(stop.day == "2000-01-06" and _either(ride, stop) for stop in stops)
        ],
    ),
    "any beside a test of its own field": (
        f"rides\n    where any(s.t == lower(s.t) and ({ON.format('s')})"
        " for s in stops)\n    select id",
        lambda rides, stops, legs: [
            (ride.id,)
            for ride in rides
            if any(
                stop.t is not None and stop.t == stop.t.lower() and _either(ride, stop)
                for stop in stops
            )
        ],
    ),
    "not any beside a key": (
        "rides\n    where not any(s.id == rides.id and"
        " (s.t == rides.t or s.day > rides.day) for s in stops)\n    select id",
        lambda rides, stops, legs: [
            (ride.id,)
            for ride, stop in zip(rides, stops)
            if not (_same(ride, stop) or ride.day < stop.day)
        ],
    ),
    "any beside a range": (
        f"rides\n    where any(({ON.format('s')}) and s.id > 3 for s in stops)\n    select id",
        lambda rides, stops, legs: {(a,) for a, b in _left(rides, stops[3:]) if b},
    ),
    "any": (
        f"rides\n    where any({ON.format('s')} for s in stops)\n    select id",
        lambda rides, stops, legs: {(a,) for a, b in _left(rides, stops) if b},
    ),
    "not any": (
        f"rides\n    where not any({ON.format('s')} for s in stops)\n    select id",
        lambda rides, stops, legs: [(a,) for a, b in _left(rides, stops) if b is None],
    ),
    "any behind a test": (
        f"rides\n    where n > 9 and any({ON.format('s')} for s in stops)\n    select id",
        lambda rides, stops, legs: {
            (a,) for a, b in _left(rides, stops) if b and rides[a - 1].n > 9
        },
    ),
    # The table computes the fee behind a copy of the test.
    "any before a value that can fail": (
        "fees\n    select id, own = None if"
        " any(s.t == fees.t or s.n == fees.n for s in stops) else fee\n\n"
        "table fees:\n    from rides\n    select id, n, t, fee = n * 1000",
        lambda rides, stops, legs: [
            (
                ride.id,
                None if any(_either(ride, stop) for stop in stops) else ride.n * 1000,
            )
            for ride in rides
        ],
    ),
}


@pytest.mark.parametrize("form", EITHER)
def test_an_or_over_texts_or_times_finds_the_rows_of_each_branch_by_an_index(
    tmp_path: Path, form: str
) -> None:
    """SQLite 3.53.2 looks for none in an `or` in which it sees a COLLATE."""
    clauses, rows = EITHER[form]
    sql = _ride_sql(tmp_path, clauses)
    assert re.search(INPUT, sql), sql
    _judge_rides(sql, rows, ordered="limit" in clauses)
    for plan, work in _ride_plans(sql):
        # Only of a JOIN and of an `any` it reads a table whole, the first one, and what it stored.
        scans = [step for step in plan if step.startswith("SCAN ") and "(" not in step]
        stored = [step for step in plan if step.startswith("MATERIALIZE")]
        assert len(scans) <= ("stops" in clauses) + len(stored), plan
        assert work[1] < 7 * work[0] + 100, (work, plan)


OF_A_FULL_JOIN = "an any in a table of a full join"
# The clauses, a step of the plan, and the rows.
KEPT: dict[str, tuple[str, str, Rows]] = {
    # SQLite would compute the SELECT around `stops` by itself.
    "a right join": (
        f"rides\n    right join stops on {ON.format('stops')}{PAIR}",
        "SCAN s1",
        lambda rides, stops, legs: [(a, b) for b, a in _left(stops, rides)],
    ),
    "a full join": (
        f"rides\n    full join stops on {ON.format('stops')}{PAIR}",
        "SCAN s1",
        lambda rides, stops, legs: [
            *_left(rides, stops),
            *((a, b) for b, a in _left(stops, rides) if a is None),
        ],
    ),
    "distinct over a left join": (
        "rides\n    left join stops on stops.id == rides.id\n"
        '    where stops.t == "k9" or rides.n == 5\n    select distinct rides.n',
        "SEARCH s1 USING INTEGER PRIMARY KEY",
        lambda rides, stops, legs: [
            (ride.n,)
            for ride, stop in zip(rides, stops)
            if stop.t == "k9" or ride.n == 5
        ],
    ),
    # Through one it would find no row of `stops` by the text.
    "a left join by the text": (
        "rides\n    left join stops on stops.t == rides.t\n"
        f'    where stops.t == "k9" or rides.n == 5{PAIR}',
        "INDEX stops_t (t=?)",
        lambda rides, stops, legs: [
            (a, b)
            for a, b in _left(rides, stops, _same)
            if b and stops[b - 1].t == "k9" or rides[a - 1].n == 5
        ],
    ),
    "a left join of a table by its text": (
        "rides\n    left join late on late.t == rides.t\n"
        "    select a = rides.id, b = late.id\n\n"
        'table late:\n    from stops\n    where t == "k9" or n > 40\n    select id, t',
        "INDEX stops_t (t=?)",
        lambda rides, stops, legs: _left(
            rides, [stop for stop in stops if stop.t == "k9" or stop.n > 40], _same
        ),
    ),
    "a left join by a list of texts": (
        f"{OF_BOTH}stops on stops.t in (rides.t, legs.t) or stops.n == 25{PAIR}",
        "SCAN s2",
        lambda rides, stops, legs: _left(
            rides,
            stops,
            lambda ride, stop: (
                stop.t is not None
                and stop.t in (ride.t, legs[ride.id - 1].t)
                or stop.n == 25
            ),
        ),
    ),
    # It finds the row of the `any` by the other test.
    "any beside a key": (
        "rides\n    where any(s.id == rides.id and"
        " (s.t == rides.t or s.day > rides.day) for s in stops)\n    select id",
        "SEARCH s1 EXISTS USING INTEGER PRIMARY KEY",
        lambda rides, stops, legs: [
            (ride.id,)
            for ride, stop in zip(rides, stops)
            if _same(ride, stop) or ride.day < stop.day
        ],
    ),
    # A GLOB compares bytes, and the SQL names no collation.
    "a pattern": (
        'rides\n    where t like "k9%" or n == 5\n    select id',
        "INDEX rides_t (t>? AND t<?)",
        lambda rides, stops, legs: [
            (ride.id,)
            for ride in rides
            if (ride.t or "").startswith("k9") or ride.n == 5
        ],
    ),
    "a branch without an index": (
        'rides\n    where t == "k9" or t != "K3" and n - 5 == 0\n    select id',
        "SCAN s0",
        lambda rides, stops, legs: [(ride.id,) for ride in rides if _k9(ride)],
    ),
    "a branch of two columns": (
        'rides\n    where t == "k9" or n == id\n    select id',
        "SCAN s0",
        lambda rides, stops, legs: [
            (ride.id,) for ride in rides if ride.t == "k9" or ride.n == ride.id
        ],
    ),
    "a check behind a test": (
        f"rides\n    where {TWICE.format('n * 2')}\n    select id",
        "SCAN s0",
        lambda rides, stops, legs: [(ride.id,) for ride in rides if _twice(ride)],
    ),
    "a check in a later branch": (
        'rides\n    where t == "K9 " or n * 2 > 20 and t == "k9"\n    select id',
        "SCAN s0",
        lambda rides, stops, legs: [(ride.id,) for ride in rides if _twice(ride)],
    ),
    # Found by its index, a later branch would run its check for the row that the first one takes.
    "nine with a check": (_checked(9), "SCAN s0", lambda rides, stops, legs: [(12,)]),
    "a not in": (
        'rides\n    where t not in ("k9", "K8") or n == 5\n    select id',
        "SCAN s0",
        lambda rides, stops, legs: [
            (ride.id,)
            for ride in rides
            if ride.t is not None and ride.t not in ("k9", "K8") or ride.n == 5
        ],
    ),
    "a list with a field of the input": (
        'rides\n    where t in (lower(t), "K9") or n == 5\n    select id',
        "SCAN s0",
        lambda rides, stops, legs: [
            (ride.id,)
            for ride in rides
            if ride.t is not None and ride.t in (ride.t.lower(), "K9") or ride.n == 5
        ],
    ),
    "a text not in a table": (
        f"rides\n    where t not in few or n == 5\n    select id{FEW}",
        "SCAN s0",
        lambda rides, stops, legs: [
            (ride.id,)
            for ride in rides
            if ride.t is not None and ride.t not in _few(stops) or ride.n == 5
        ],
    ),
    # No index finds the rows of one input by a test of the other.
    "a branch for each input": (
        "rides\n    inner join stops on stops.id == rides.id\n"
        f'    where rides.t == "k9" or stops.n == 25{PAIR}',
        "SCAN s",
        lambda rides, stops, legs: [
            (ride.id, stop.id)
            for ride, stop in zip(rides, stops)
            if ride.t == "k9" or stop.n == 25
        ],
    ),
    "a left join by a computed text": (
        "rides\n    left join stops on stops.t == lower(rides.t)"
        f" or stops.n == rides.n{PAIR}",
        "SCAN s1",
        lambda rides, stops, legs: _left(
            rides,
            stops,
            lambda ride, stop: (
                ride.t is not None and stop.t == ride.t.lower() or ride.n == stop.n
            ),
        ),
    ),
    "a left join by a computed text of the right side": (
        'rides\n    left join stops on rides.t == coalesce(nullif(stops.t, "K9"), "k9")'
        f" or stops.n == rides.n{PAIR}",
        "SCAN s1",
        lambda rides, stops, legs: _left(
            rides,
            stops,
            lambda ride, stop: (
                ride.t == ("k9" if stop.t in (None, "K9") else stop.t)
                or ride.n == stop.n
            ),
        ),
    ),
    "a left join by a text of an earlier one": (
        "rides\n    left join stops on stops.t == rides.t\n"
        "    left join legs on legs.t == stops.t or legs.n == rides.n"
        f"{PAIR}, c = legs.id",
        "SCAN s2",
        lambda rides, stops, legs: [
            (a, b, c)
            for a, b in _left(rides, stops, _same)
            for c in [
                leg.id
                for leg in legs
                if b and _same(stops[b - 1], leg) or leg.n == rides[a - 1].n
            ]
            or [None]
        ],
    ),
}
# The same, where a subquery stands around another input.
BESIDE: dict[str, tuple[str, str, Rows]] = {
    "a range of a computed text": (
        "rides\n    left join stops on stops.t == rides.t\n"
        '    where "a" <= lower(rides.t) <= stops.t and rides.n > 5 or rides.n == 5'
        f"{PAIR}",
        "s0",
        lambda rides, stops, legs: [
            (a, b)
            for a, b in _left(rides, stops, _same)
            if b
            and "a" <= (_lower(rides[a - 1]) or "") <= (stops[b - 1].t or "")
            and rides[a - 1].n > 5
            or rides[a - 1].n == 5
        ],
    ),
    # A test that can fail keeps the SQL from testing the rows of `rides` beside the `or` too.
    "a text of the right side of a left join by a key": (
        "rides\n    left join stops on stops.id == rides.id\n"
        '    where (rides.t == "k9" and stops.t != "k9" or rides.n == 5)'
        f" and 10 / rides.id >= 0{PAIR}",
        "MULTI-INDEX OR",
        lambda rides, stops, legs: [
            (ride.id, stop.id)
            for ride, stop in zip(rides, stops)
            if ride.t == "k9" and stop.t not in (None, "k9") or ride.n == 5
        ],
    ),
    # Its SQL reads the rows of a SELECT DISTINCT.
    "count_distinct of two fields over a left join": (
        "rides\n    left join stops on stops.id == rides.id\n"
        '    where stops.t == "k9" or rides.n > 20\n'
        "    select c = count_distinct(rides.t, rides.day)",
        "SEARCH s1 USING INTEGER PRIMARY KEY",
        lambda rides, stops, legs: [
            (
                len(
                    {
                        (ride.t, ride.day)
                        for ride, stop in zip(rides, stops)
                        if (stop.t == "k9" or ride.n > 20) and ride.t is not None
                    }
                ),
            )
        ],
    ),
    # A row of it can be missing beside a row of a later input too.
    "a table before a right join": (
        "rides\n    inner join late on late.t == rides.t\n"
        "    right join legs on legs.id == late.id\n"
        f"    select a = rides.id, b = late.id, c = legs.id{LATE}",
        "INDEX stops_t (t=?)",
        lambda rides, stops, legs: [
            (a, b, leg.id)
            for leg in legs
            for a, b in [
                pair for pair in _left(rides, _late(stops), _same) if pair[1] == leg.id
            ]
            or [(None, None)]
        ],
    ),
    "a table of a full join that is a left one": (
        "rides\n    full join late on late.t == rides.t\n    where rides.id > 0\n"
        f"    select a = rides.id, b = late.id{LATE}",
        "INDEX stops_t (t=?)",
        lambda rides, stops, legs: _left(rides, _late(stops), _same),
    ),
    OF_A_FULL_JOIN: (
        "rides\n    full join seen on seen.id == rides.id\n"
        "    select a = rides.id, b = seen.id\n\n"
        "table seen:\n    from stops\n"
        "    where any(l.t == stops.t or l.n == stops.n for l in legs)\n    select id",
        "INDEX legs_t (t=?)",
        lambda rides, stops, legs: [
            (
                ride.id,
                ride.id if any(_either(stop, leg) for leg in legs) else None,
            )
            for ride, stop in zip(rides, stops)
        ],
    ),
    "a table of a table joined left": (
        "rides\n    left join later on later.t == rides.t\n"
        f"    select a = rides.id, b = later.id{LATE}\n\n"
        "table later:\n    from late\n    where low is not None\n    select id, t, low",
        "INDEX stops_t (t=?)",
        lambda rides, stops, legs: _left(rides, _late(stops), _same),
    ),
}


@pytest.mark.parametrize("form", (*KEPT, *BESIDE))
def test_an_or_keeps_its_collation_where_a_select_around_an_input_serves_no_index(
    tmp_path: Path, form: str
) -> None:
    clauses, step, rows = (KEPT | BESIDE)[form]
    sql = _ride_sql(tmp_path, clauses)
    assert form in BESIDE or not re.search(INPUT, sql), sql
    reviewed = sqlite3.sqlite_version == sqlite.QUALIFIED_SQLITE_BUILD.release
    if form == "nine with a check" and not reviewed:
        return  # SQLite 3.53.1 finds the rows of each branch by its index and runs its check.
    _judge_rides(sql, rows)
    if form.startswith("a left join by a") and not reviewed:
        return  # Here too it finds the rows of each branch by its index.
    for plan, _work in _ride_plans(sql):
        assert any(step in found for found in plan), plan
        # SQLite stores the rows of a table that a FULL JOIN reads behind a filter.
        stored = any("MATERIALIZE" in found for found in plan)
        assert stored == (form == OF_A_FULL_JOIN), plan


@pytest.mark.parametrize("form", ONE_TEXT)
def test_an_or_over_one_text_needs_a_test_that_is_no_equality(
    tmp_path: Path, form: str
) -> None:
    clauses, rows = ONE_TEXT[form]
    sql = _ride_sql(tmp_path, clauses)
    assert sql.count(" AND 1)") == 1, sql
    if sqlite3.sqlite_version == sqlite.QUALIFIED_SQLITE_BUILD.release:
        with closing(sqlite3.connect(":memory:")) as connection:
            _fill(connection, 40, "NOCASE", "")
            listed = connection.execute(sql.replace(" AND 1)", ")")).fetchall()
        assert Counter(listed) != Counter(rows(*_rides(40).values())), (
            "SQLite needs none"
        )


@pytest.mark.parametrize(
    "test",
    (
        "stops.t == rides.t or stops.t == legs.t",
        "rides.t == stops.t or (stops.t == legs.t or stops.t == rides.t)",
    ),
)
def test_a_left_join_by_an_or_over_one_text_compares_a_list_by_its_bytes(
    tmp_path: Path, test: str
) -> None:
    sql = _ride_sql(tmp_path, f"{OF_BOTH}stops on {test}{PAIR}")
    assert "ON `s2`.`t` COLLATE BINARY IN (`s0`.`t`, `s1`.`t`" in sql, sql
    _judge_rides(sql, _either_text)
    for plan, work in _ride_plans(sql):
        assert any("INDEX stops_t (t=?) LEFT-JOIN" in step for step in plan), plan
        assert work[1] < 7 * work[0] + 100, (work, plan)


def test_a_left_join_by_an_or_over_one_text_keeps_a_check_from_the_row_of_an_earlier_part(
    tmp_path: Path,
) -> None:
    """SQLite computes each value of a list that it finds rows by. 5,000,000 days leave the range of a
    date."""
    clauses = (
        "moved\n    left join stops on stops.n == moved.n"
        " and (stops.day == moved.day or stops.day == moved.later)\n"
        "    select a = moved.id, b = stops.id\n\n"
        "table moved:\n    from rides\n    select id, n, day, later = day + days(n * 1000000)"
    )
    with closing(sqlite3.connect(":memory:")) as connection:
        _fill(connection, 1, "BINARY", None)
        connection.execute("CREATE INDEX of_both ON stops (n, day)")
        assert connection.execute(_ride_sql(tmp_path, clauses)).fetchall() == [(1, 1)]


@pytest.mark.parametrize("keys", ("shop, amount COLLATE BINARY", "amount, shop"))
@pytest.mark.parametrize("shop", ("== orders.shop", "== 1", "in (1, 2)"))
def test_an_index_of_two_fields_serves_a_left_join_by_an_or_over_one_text(
    tmp_path: Path, shop: str, keys: str
) -> None:
    """Without statistics SQLite takes no index of both for the branches of an `or`."""
    on = f"stock.shop {shop} and (stock.amount == orders.wanted or stock.amount == orders.amount)"
    body = f"query result:\n    from orders\n    left join stock on {on}\n"
    body += "    select first = orders.id, second = stock.id\n"
    header = sqlite.WANTED_HEADER.replace("Int | None", "Text | None")
    sources = (sqlite.wanted_source(name, "Text") for name in ("orders", "stock"))
    status, emitted = emit(tmp_path, body, sqlite.contract(*sources), header)
    assert status == "VERIFIED", emitted
    collation = "NOCASE" if "BINARY" in keys else "BINARY"
    with closing(sqlite3.connect(":memory:")) as connection:
        for name in ("orders", "stock"):
            connection.execute(
                f"CREATE TABLE {name} (id INTEGER, amount TEXT COLLATE {collation},"
                " wanted TEXT, shop INTEGER)"
            )
            connection.executemany(
                f"INSERT INTO {name} VALUES (?, ?, ?, 1)",
                ((n, f"n{n}", f"N{n + 1}" if n % 2 else None) for n in range(1500)),
            )
        connection.execute(f"CREATE INDEX of_both ON stock ({keys})")
        connection.execute("CREATE INDEX of_shop ON stock (shop)")
        # A pass over the stock of the shop for each order takes more than 9,000,000 steps.
        ticks = count()
        connection.set_progress_handler(lambda: next(ticks) > 500, 1000)
        rows = connection.execute(emitted["sql"]).fetchall()
    assert sorted(rows) == [(n, n) for n in range(1500)], emitted["sql"]


def test_a_text_beside_an_or_and_a_list_compares_with_a_number_by_its_bytes(
    tmp_path: Path,
) -> None:
    """A CAST gives the collation of its column, which an INTEGER can have too, and a COALESCE none."""
    on = (
        "orders.wanted == Text(stock.id) and stock.shop in (1, 2)"
        " and (stock.amount == orders.amount or stock.shop == 2)"
    )
    body = f"query result:\n    from orders\n    left join stock on {on}\n"
    body += "    select first = orders.id, second = stock.id\n"
    header = sqlite.WANTED_HEADER.replace("Int | None", "Text | None")
    sources = (sqlite.wanted_source(name, "Text") for name in ("orders", "stock"))
    status, emitted = emit(tmp_path, body, sqlite.contract(*sources), header)
    assert status == "VERIFIED", emitted
    with closing(sqlite3.connect(":memory:")) as connection:
        for name in ("orders", "stock"):
            connection.execute(
                f"CREATE TABLE {name}"
                " (id INTEGER COLLATE RTRIM, amount TEXT, wanted TEXT, shop INTEGER)"
            )
        connection.execute(
            "INSERT INTO orders VALUES (1, 'a', '3 ', 1), (2, 'a', '3', 1)"
        )
        connection.execute("INSERT INTO stock VALUES (3, 'a', NULL, 1)")
        rows = connection.execute(emitted["sql"]).fetchall()
    assert sorted(rows) == [(1, None), (2, 3)], emitted["sql"]


@pytest.mark.parametrize("last", ("", " and stock.shop in (1, 2)"))
def test_an_or_compares_two_columns_of_a_view_that_are_one_by_their_bytes(
    tmp_path: Path, last: str
) -> None:
    """Nor does it match a `None`, by which SQLite would find rows in a list beside another one."""
    on = f"(orders.wanted == stock.amount or orders.amount == stock.wanted){last}"
    body = f"query result:\n    from orders\n    left join stock on {on}\n"
    body += "    select first = orders.id, second = stock.id\n"
    header = sqlite.WANTED_HEADER.replace("Int | None", "Text | None")
    sources = (sqlite.wanted_source(name, "Text") for name in ("orders", "stock"))
    status, emitted = emit(tmp_path, body, sqlite.contract(*sources), header)
    assert status == "VERIFIED", emitted
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.executescript(
            "CREATE TABLE orders (id INT, amount TEXT, wanted TEXT, shop INT);"
            "CREATE TABLE kept (id INT, label TEXT COLLATE NOCASE, shop INT);"
            "CREATE VIEW stock AS SELECT id, label AS amount, label AS wanted, shop FROM kept;"
            "CREATE INDEX labels ON kept (label, shop);"
            "INSERT INTO orders VALUES (1, 'q', 'q', 1), (2, NULL, NULL, 1), (3, 'a', 'b', 1);"
            "INSERT INTO kept VALUES (1, NULL, 2), (2, 'A', 1), (3, 'b', 2), (4, 'a', 1);"
        )
        rows = connection.execute(emitted["sql"]).fetchall()
    assert sorted(rows, key=repr) == [(1, None), (2, None), (3, 3), (3, 4)]


@pytest.mark.parametrize(
    "form",
    (
        't == "k9" or n == 5',
        '(t == "k9" or n == 5) and day > "2000-01-05"',
        "groups",
        "an inner join",
        "a left join",
        "any",
    ),
)
def test_an_or_compares_a_text_whose_collation_the_connection_lacks(
    tmp_path: Path, form: str
) -> None:
    """The SQL names BINARY, so SQLite asks for no other, but for a text of the right side of a
    LEFT JOIN, which only the other side compares by its bytes."""
    clauses, rows = EITHER[form]
    sql = _ride_sql(tmp_path, clauses)
    with closing(sqlite3.connect(tmp_path / "rides.db")) as connection:
        connection.create_collation("own", lambda a, b: (a > b) - (a < b))
        _fill(connection, 40, "own", " COLLATE BINARY")
        connection.commit()
    with closing(sqlite3.connect(tmp_path / "rides.db")) as connection:
        if form == "a left join":
            with pytest.raises(sqlite3.OperationalError, match="collation sequence"):
                connection.execute(sql)
            return
        found = connection.execute(sql).fetchall()
    assert Counter(found) == Counter(rows(*_rides(40).values()))


# The clauses and their rows.
BESIDE_AN_OR: dict[str, tuple[str, Rows]] = {
    # SQLite derives no other `==` from one that shows a COLLATE.
    "a day of three inputs": (
        "rides\n    cross join legs\n    cross join stops\n"
        "    where rides.day == stops.day and legs.day == stops.day"
        ' and stops.day == "2000-01-05" and (stops.t == "k4" or stops.n > 3)\n'
        "    select a = rides.id, b = stops.id, c = legs.id",
        lambda rides, stops, legs: product(
            (ride.id for ride in rides if ride.day == "2000-01-05"),
            (stop.id for stop in stops if stop.day == "2000-01-05"),
            (leg.id for leg in legs if leg.day == "2000-01-05"),
        ),
    ),
    "a text on the left of a join": (
        "rides\n    inner join stops on rides.t == stops.t\n"
        f'    where rides.day == "2000-01-05" or rides.n == 5{PAIR}',
        lambda rides, stops, legs: [
            pair
            for pair in _left(
                [ride for ride in rides if ride.day == "2000-01-05" or ride.n == 5],
                stops,
                _same,
            )
            if pair[1]
        ],
    ),
    "a text on the left of a left join": (
        "rides\n    left join stops on rides.t == stops.t\n"
        f'    where rides.day == "2000-01-05" or rides.n == 5{PAIR}',
        lambda rides, stops, legs: _left(
            [ride for ride in rides if ride.day == "2000-01-05" or ride.n == 5],
            stops,
            _same,
        ),
    ),
    "a range between two inputs": (
        "rides\n    inner join stops on rides.day <= stops.day <= rides.day\n"
        f'    where rides.t == "k9" or rides.n == 5{PAIR}',
        lambda rides, stops, legs: [
            (ride.id, stop.id)
            for ride in rides
            if _k9(ride)
            for stop in stops
            if ride.day == stop.day
        ],
    ),
    "a computed text in a table": (
        f"rides\n    where lower(t) in few and n > 5 or n == 5\n    select id{FEW}",
        lambda rides, stops, legs: [
            (ride.id,)
            for ride in rides
            if _lower(ride) in _few(stops) and ride.n > 5 or ride.n == 5
        ],
    ),
    "a computed text not in a table": (
        "rides\n    where trim(t) not in few and n > 9 or n == 5\n    select id"
        "\n\ntable few:\n    from stops\n    where 0 < id < 9\n    select t",
        lambda rides, stops, legs: [
            (ride.id,)
            for ride in rides
            if ride.t is not None
            and ride.t.strip(" ") not in {stop.t for stop in stops[:8]}
            and ride.n > 9
            or ride.n == 5
        ],
    ),
    "a constant in a table": (
        f'rides\n    where "K0" in few and n > 38 or t == "k9"\n    select id{FEW}',
        lambda rides, stops, legs: [
            (ride.id,)
            for ride in rides
            if "K0" in _few(stops) and ride.n > 38 or ride.t == "k9"
        ],
    ),
}


@pytest.mark.parametrize(
    ("form", "lacks"),
    [
        (form, lacks)
        for form, (clauses, _rows) in BESIDE_AN_OR.items()
        for lacks in (False, True)
        # SQLite asks for the collation of each text that a relation passes on.
        if not (lacks and "table few" in clauses)
    ],
)
def test_a_comparison_beside_an_or_compares_by_bytes_and_asks_for_no_collation(
    tmp_path: Path, form: str, lacks: bool
) -> None:
    clauses, rows = BESIDE_AN_OR[form]
    sql = _ride_sql(tmp_path, clauses)
    if not lacks:
        _judge_rides(sql, rows)
        return
    with closing(sqlite3.connect(tmp_path / "rides.db")) as connection:
        connection.create_collation("own", lambda a, b: (a > b) - (a < b))
        _fill(connection, 40, "own", " COLLATE BINARY")
        connection.commit()
    with closing(sqlite3.connect(tmp_path / "rides.db")) as connection:
        found = connection.execute(sql).fetchall()
    assert Counter(found) == Counter(rows(*_rides(40).values()))


# The tests of two inputs with a constant beside one of the keys, and the first side of each `==`.
KEYS = {
    "stops first": "stops.t == rides.t and stops.day == rides.day",
    "rides first": "rides.t == stops.t and rides.day == stops.day",
}


@pytest.mark.parametrize("either", ("", ' and (stops.n > 3 or stops.t == "K1")'))
@pytest.mark.parametrize("keys", KEYS)
@pytest.mark.parametrize("constant", ("rides", "stops"))
def test_a_constant_beside_one_of_two_join_keys_leaves_the_other_its_index(
    tmp_path: Path, constant: str, keys: str, either: str
) -> None:
    """Three of four rows have the constant, and four rows of each table a day. Without the counts of
    ANALYZE SQLite 3.53.2 takes the index of the text where it counts the constant twice."""
    test = f'{constant}.t == "k1"{either}'
    clauses = f"rides\n    inner join stops on {KEYS[keys]}\n    where {test}{PAIR}"
    _grows_with_the_rows(_ride_sql(tmp_path, clauses))


@pytest.mark.parametrize("keys", KEYS)
@pytest.mark.parametrize(
    "form",
    (
        'cross join stops\n    where {} and rides.t == "k1" and stops.t == "k1"' + PAIR,
        'where t == "k1" and not any({} and stops.t == "k1" for stops in stops)\n'
        "    select id",
        'where t == "k1"\n'
        '    select id, b = any({} and stops.t == "k1" for stops in stops)',
    ),
    ids=("both keys", "not any", "an output"),
)
def test_a_constant_on_both_inputs_leaves_the_other_key_its_index(
    tmp_path: Path, form: str, keys: str
) -> None:
    _grows_with_the_rows(_ride_sql(tmp_path, f"rides\n    {form.format(KEYS[keys])}"))


def test_a_check_in_an_output_leaves_a_constant_of_the_query_its_index(
    tmp_path: Path,
) -> None:
    """SQLite carries no constant from the `where` into the output, so the check cannot fail by it."""
    late = "any(v.day + days(1) > rides.day and v.id == rides.id for v in legs)"
    clauses = (
        "rides\n    cross join stops\n    where stops.day == rides.day"
        ' and stops.day == "2000-01-05"\n'
        f"    select a = rides.id, b = stops.id, late = {late}"
    )
    _grows_with_the_rows(_ride_sql(tmp_path, clauses))


def _grows_with_the_rows(sql: str) -> None:
    """Whether four times as many rows cost `sql` about four times the work."""
    work = []
    for size in (400, 1600):
        with closing(sqlite3.connect(":memory:")) as connection:
            _fill(connection, size, "BINARY", "")
            for name in ("rides", "stops"):
                connection.execute(f"UPDATE {name} SET t = 'k1' WHERE id % 4")
            ticks = count()
            connection.set_progress_handler(lambda: next(ticks) < 0, 100)
            connection.execute(sql).fetchall()
        work.append(next(ticks))
    assert work[1] < 7 * work[0] + 100, (work, sql)


def test_an_or_of_an_any_reads_no_column_of_the_query_around_it(tmp_path: Path) -> None:
    """A name that `stops` lacks is an error, though the `rides` around it have it."""
    sql = _ride_sql(tmp_path, EITHER["any"][0])
    with closing(sqlite3.connect(":memory:")) as connection:
        _fill(connection, 40, "BINARY", None)
        connection.execute("ALTER TABLE stops RENAME COLUMN n TO other")
        with pytest.raises(sqlite3.OperationalError, match=r"no such column: s1\.n"):
            connection.execute(sql).fetchall()


# A constant of each type, and the value that the tables hold.
CONSTANTS = {
    "t": ('"k9"', "k9"),
    "day": ('"2000-01-10"', "2000-01-10"),
    "at": ('"2000-01-10 01:00:00"', "2000-01-10 01:00:00.000000"),
    "ins": ('instant("2000-01-10 01:00:00", "UTC")', "2000-01-10 01:00:00.000000"),
}
# The second input, the clauses, and the rows by the ids of the rides and of the stops with the value.
REACHED: dict[str, tuple[str, str, Callable[[list[int], list[int]], Any]]] = {
    "rows": ("stops", f"cross join stops\n    where {{test}}{PAIR}", product),
    "order by": (
        "stops",
        f"cross join stops\n    where {{test}}{PAIR}\n    order by a, b",
        product,
    ),
    "count": (
        "stops",
        "cross join stops\n    where {test}\n    select c = count()",
        lambda rides, stops: [(len(rides) * len(stops),)],
    ),
    "groups": (
        "totals",
        "cross join totals\n    where {test}\n    select a = rides.id, b = totals.c\n\n"
        "table totals:\n    from stops\n    group by {field}\n"
        "    select {field}, c = count()",
        lambda rides, stops: [(ride, len(stops)) for ride in rides],
    ),
    "any": (
        "s",
        "where any({test} for s in stops)\n    select id",
        lambda rides, stops: [(ride,) for ride in rides],
    ),
}


@pytest.mark.parametrize("first", (False, True))
@pytest.mark.parametrize("reader", REACHED)
@pytest.mark.parametrize("field", CONSTANTS)
def test_a_constant_beside_a_joined_text_or_time_finds_the_rows_of_both(
    tmp_path: Path, field: str, reader: str, first: bool
) -> None:
    """SQLite 3.53.2 carries none to the other input from an `=` with the COLLATE before it."""
    value, stored = CONSTANTS[field]
    other, clauses, rows = REACHED[reader]
    column = f"{other}.{field}"
    constant = f"{value} == {column}" if first else f"{column} == {value}"
    test = f"{column} == rides.{field} and {constant}"
    sql = _ride_sql(tmp_path, f"rides\n    {clauses.format(test=test, field=field)}")

    def ids(table: Rides) -> list[int]:
        return [row.id for row in table if getattr(row, field) == stored]

    _judge_rides(
        sql,
        lambda rides, stops, legs: rows(ids(rides), ids(stops)),
        ordered="order by" in clauses,
    )
    for plan, work in _ride_plans(sql):
        assert not any(step.startswith("SCAN ") for step in plan), plan
        assert work[1] <= work[0] + 1, (work, plan)


def test_a_constant_beside_a_computed_key_loses_no_row_by_two_indexes(
    tmp_path: Path,
) -> None:
    """SQLite writes the `==` into both branches of the `or`, but no test in which it sees a subquery,
    and it sees none behind a COLLATE."""
    clauses = (
        "rides\n    cross join marked\n    where marked.mark == rides.t"
        ' and marked.mark == "k9" and (marked.n == 40 or marked.id == 9)\n'
        "    select a = rides.id, b = marked.id\n\n"
        "table marked:\n    from stops\n"
        '    select id, n, mark = "k9" if any(l.t == stops.t for l in legs) else "K9"'
    )
    sql = _ride_sql(tmp_path, clauses)
    with closing(sqlite3.connect(":memory:")) as connection:
        _fill(connection, 40, "BINARY", None)
        for index in ("n", "n, t"):
            connection.execute(f"CREATE INDEX [{index}] ON stops ({index})")
            rows = connection.execute(sql).fetchall()
            assert sorted(rows) == [(36, 9), (36, 37)], (index, sql)


def test_an_or_past_the_limit_with_its_subqueries_has_the_plain_text(
    tmp_path: Path,
) -> None:
    body = (
        'query result:\n    from events\n    where t == "a" or k == 1\n    select id\n'
    )
    plain = (
        "SELECT `s0`.`id` AS `id` FROM `main`.`events` AS `s0`"
        " WHERE (`s0`.`t` COLLATE BINARY = 'a') OR (`s0`.`k` = 1)"
    )

    def emitted(limit: int | None) -> tuple[str, dict[str, Any]]:
        contract = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
        if limit is not None:
            entry = sqlite.statement("resource_limits", {"sql_bytes": limit})
            contract["environment"].append(entry)
        return emit(tmp_path / str(limit), body, contract, CIVIL_HEADER)

    whole = emitted(None)[1]["sql"]
    assert re.search(INPUT, whole), whole
    for limit, sql in (
        (len(whole), whole),
        (len(whole) - 1, plain),
        (len(plain), plain),
    ):
        status, document = emitted(limit)
        assert (status, document["sql"]) == ("VERIFIED", sql), document
    status, document = emitted(len(plain) - 1)
    assert status == "BLOCKED"
    assert details(document) == [("PIE-B1007", "sql_byte_limit_exceeded")]


OVERFLOWS = "({}id - 4) * 9223372036854775807 < 1"
CHECK = OVERFLOWS.format("one.")
LOOKUP = "other.x == one.x and other.x == {value}"
ANY = "any(e.x == one.x and e.x == other.x and e.x == {value} for e in events)"
BIG = "select id, d, t, big = (id - 4) * 9223372036854775807"
WIDE = "(one.x >= {low} or one.k == 1) and (other.x >= {low} or other.k == 1)"
IN_AN_ANY = f"any(e.id == one.id and {OVERFLOWS.format('e.')} for e in events)"


@pytest.mark.parametrize("field", ("d", "t"))
@pytest.mark.parametrize(
    ("clauses", "one", "earlier"),
    [
        (f"where {LOOKUP}", None, None),
        (f"where {CHECK} and {LOOKUP}", None, True),
        (f"where {LOOKUP.replace(' and ', f' and {CHECK} and ')}", None, True),
        (f"where {CHECK} and {ANY}", None, True),
        (f"where {LOOKUP}", f"where {OVERFLOWS.format('')}\n    select id, d, t", True),
        (f"where one.big < 1 and {LOOKUP}", BIG, True),
        (f"where {LOOKUP} and {CHECK}", None, False),
        (f"where {ANY} and {CHECK}", None, False),
        (f"where {LOOKUP} and one.big < 1", BIG, False),
        # SQLite runs the parts of a `where` before those of an `on`.
        (
            f"let e = events\n    inner join e on {CHECK} and e.id == one.id\n"
            f"    where {LOOKUP}",
            None,
            False,
        ),
        # An `or` gives both columns the collation, so that no equality needs it.
        (
            f"where {LOOKUP.replace(' and ', f' and {CHECK} and ')} and {WIDE}",
            None,
            True,
        ),
        (f"where {LOOKUP} and {CHECK} and {WIDE}", None, False),
        (
            f"where {LOOKUP.replace(' and ', f' and {IN_AN_ANY} and ')}",
            None,
            True,
        ),
        (
            f"where {LOOKUP} and {WIDE}",
            f"where {OVERFLOWS.format('')}\n    select id, k, d, t",
            True,
        ),
    ],
    ids=(
        "none",
        "before",
        "between",
        "before_any",
        "in_a_table",
        "in_its_column",
        "behind",
        "behind_any",
        "behind_in_a_column",
        "in_an_on",
        "between_beside_an_or",
        "behind_beside_an_or",
        "in_an_any",
        "in_a_table_beside_an_or",
    ),
)
def test_a_constant_lookup_never_skips_an_earlier_check(
    tmp_path: Path, field: str, clauses: str, one: str | None, earlier: bool | None
) -> None:
    """Finding the rows of `one` by the constant would skip the one that overflows."""
    value, low = {"d": ("2000-03-05", "1999-01-01"), "t": ("k", "a")}[field]
    first = "few" if one else "events"
    clauses = clauses.replace("one.", f"{first}.").replace(".x", f".{field}")
    clauses = clauses.format(value=json.dumps(value), low=json.dumps(low))
    body = (
        f"query result:\n    from {first}\n    let other = events\n    cross join other\n"
        f"    {clauses}\n    select a = {first}.id, b = other.id\n"
    )
    if one:
        body += f"\ntable few:\n    from events\n    {one}\n"
    contract = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
    status, document = emit(tmp_path, body, contract, CIVIL_HEADER)
    assert status == "VERIFIED", document
    sql = document["sql"]
    # Only so does the constant of `other` find no row of `one`.
    assert (f"`{field}` COLLATE BINARY = '{value}'" in sql) is bool(earlier), sql
    with closing(sqlite3.connect(":memory:")) as connection:
        _looked_up(connection)
        if not earlier:
            rows = product((4, 5) if earlier is None else (4,), (4, 5))
            assert sorted(connection.execute(sql)) == list(rows)
        elif sqlite3.sqlite_version == sqlite.QUALIFIED_SQLITE_BUILD.release:
            with pytest.raises(sqlite3.OperationalError, match="integer overflow"):
                connection.execute(sql).fetchall()


def _looked_up(connection: sqlite3.Connection) -> None:
    connection.execute(
        "CREATE TABLE events(id INTEGER PRIMARY KEY, k INTEGER,"
        " d DATE COLLATE NOCASE, ts TEXT, t TEXT COLLATE NOCASE)"
    )
    connection.execute("CREATE INDEX by_date ON events(d COLLATE BINARY)")
    connection.execute("CREATE INDEX by_text ON events(t COLLATE BINARY)")
    connection.executemany(
        "INSERT INTO events(id, d, t) VALUES (?, ?, ?)",
        [
            (1, "2000-03-04", "K"),
            (2, None, None),
            (4, "2000-03-05", "k"),
            (5, "2000-03-05", "k"),
        ],
    )


@pytest.mark.parametrize(
    "test", ("in kept", "== scalar one.v", 'in ("k", scalar one.v)')
)
def test_a_lookup_by_the_rows_of_a_relation_never_skips_an_earlier_check(
    tmp_path: Path, test: str
) -> None:
    """Such a value finds rows as a constant does."""
    wide = '(events.t >= "a" or events.k == 1) and (other.t >= "a" or other.k == 1)'
    body = (
        "query result:\n    from events\n    let other = events\n    cross join other\n"
        f"    where other.t == events.t and {OVERFLOWS.format('events.')}"
        f" and other.t {test} and {wide}\n    select a = events.id, b = other.id\n\n"
        "table kept:\n    from events\n    where id == 4\n    select t\n\n"
        "query one:\n    from events\n    where id == 4\n    select v = first(t, order by id)\n"
    )
    contract = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
    status, document = emit(tmp_path, body, contract, CIVIL_HEADER)
    assert status == "VERIFIED", document
    with closing(sqlite3.connect(":memory:")) as connection:
        _looked_up(connection)
        if sqlite3.sqlite_version == sqlite.QUALIFIED_SQLITE_BUILD.release:
            with pytest.raises(sqlite3.OperationalError, match="integer overflow"):
                connection.execute(document["sql"]).fetchall()


LAST_DAY = 'any(e.d == "9999-12-31" and e.d + days(1) > {} for e in events)'


@pytest.mark.parametrize(
    ("clauses", "rows"),
    (
        ('where d == "9999-12-31" and d + days(1) > "2000-01-01"\n    select id', []),
        (
            "let other = events\n    cross join other\n    where other.d == events.d"
            ' and other.d == "9999-12-31" and other.d + days(1) > "2000-01-01"\n'
            "    select events.id",
            [],
        ),
        (f"select id, b = {LAST_DAY.format('events.d')}", [(1, 0)]),
        (
            f"let b = {LAST_DAY.format('events.d')}\n    where b or id == 1\n    select id",
            [(1,)],
        ),
        (
            f"select id, b = any(o.id == events.id and {LAST_DAY.format('o.d')}"
            " for o in events)",
            [(1, 0)],
        ),
        (
            f"let b = {LAST_DAY.format('events.d')}\n    group by b\n"
            "    select b, n = count()",
            [(0, 1)],
        ),
    ),
    ids=("alone", "joined", "an_output", "a_let", "an_any_in_an_any", "a_key"),
)
def test_a_constant_runs_no_check_of_its_column_before_a_row(
    tmp_path: Path, clauses: str, rows: list[tuple[int, ...]]
) -> None:
    """SQLite writes a constant beside a bare column into each test of the column, and runs one that
    then reads no other before any row."""
    body = f"query result:\n    from events\n    {clauses}\n"
    contract = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
    status, document = emit(tmp_path, body, contract, CIVIL_HEADER)
    assert status == "VERIFIED", document
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE events(id INTEGER PRIMARY KEY, k INTEGER, d TEXT, ts TEXT, t TEXT)"
        )
        connection.execute("INSERT INTO events(id, d) VALUES (1, '2000-01-01')")
        assert connection.execute(document["sql"]).fetchall() == rows


@pytest.mark.parametrize("name", ("true", "False"))
def test_an_or_reads_a_column_whose_name_sqlite_changes_in_a_subquery(
    tmp_path: Path, name: str
) -> None:
    entry = sqlite.source_entry("events", CIVIL_FIELDS)
    [field] = [field for field in entry["fields"] if field["name"] == "t"]
    field["column"] = name
    body = (
        'query result:\n    from events\n    where t == "a" or k == 1\n    select id\n'
    )
    status, document = emit(tmp_path, body, sqlite.contract(entry), CIVIL_HEADER)
    assert status == "VERIFIED", document
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE events(id INTEGER PRIMARY KEY, k INTEGER, d TEXT, ts TEXT,"
            f' "{name}" TEXT COLLATE NOCASE)'
        )
        connection.execute("INSERT INTO events(id, k) VALUES (1, 1), (2, 2)")
        connection.execute(f'INSERT INTO events(id, "{name}") VALUES (3, ?)', ("a",))
        connection.execute(f'INSERT INTO events(id, "{name}") VALUES (4, ?)', ("A",))
        assert sorted(connection.execute(document["sql"])) == [(1,), (3,)]


@pytest.mark.parametrize("same_first", (True, False))
def test_a_timestamp_equality_beside_same_value_skips_null_pairs(
    tmp_path: Path, same_first: bool
) -> None:
    same = "same_value(events.ts, other.ts)"
    equal = "events.ts == other.ts"
    on = " and ".join((same, equal) if same_first else (equal, same))
    body = (
        "query result:\n    from events\n    let other = events\n"
        f"    left join other on {on}\n    select a = events.id, b = other.id\n"
    )
    contract = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
    status, document = emit(tmp_path, body, contract, CIVIL_HEADER)
    assert status == "VERIFIED", document
    sql = document["sql"]
    nulls = [(i, None) for i in range(250)]
    stamp = "2026-01-01 01:23:00.000000"
    expected = nulls + [(i, j) for i in (250, 251) for j in (250, 251)]
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE events (id INTEGER PRIMARY KEY, k INTEGER, d TEXT, ts TEXT, t TEXT)"
        )
        connection.executemany(
            "INSERT INTO events(id, ts) VALUES (?, ?)",
            nulls + [(250, stamp), (251, stamp)],
        )
        for indexed in (False, True):
            if indexed:
                connection.execute("CREATE INDEX events_ts ON events(ts)")
            ticks = count()
            connection.set_progress_handler(lambda: next(ticks) * 0, 1000)
            assert sorted(connection.execute(sql)) == expected
            connection.set_progress_handler(None, 0)
            # Looking up the NULLs for each other NULL costs over 300,000 steps.
            assert next(ticks) < 100, sql
    same_sql = "((+`s0`.`ts`) COLLATE BINARY IS NOT DISTINCT FROM (+`s1`.`ts`))"
    equal_sql = "((+`s0`.`ts`) COLLATE BINARY = `s1`.`ts`)"
    terms = (same_sql, equal_sql) if same_first else (equal_sql, same_sql)
    assert sql.endswith(" ON " + " AND ".join(terms)), sql


@pytest.mark.parametrize("kind", ("inner", "left"))
@pytest.mark.parametrize(
    "checked", ("orders.amount + o.amount > 0", "1.0 / o.price < 9.0")
)
@pytest.mark.parametrize("first", (True, False))
def test_a_checked_part_of_a_join_leaves_its_equality_an_index(
    tmp_path: Path, kind: str, checked: str, first: bool
) -> None:
    """Inside a CASE beside the check, SQLite reads every pair of rows."""
    equal = "o.id == orders.amount"
    on = " and ".join((checked, equal) if first else (equal, checked))
    body = (
        f"query result:\n    from orders\n    let o = orders\n    {kind} join o on {on}\n"
        "    select:\n        a = orders.id\n        b = o.id\n"
    )
    status, document = emit(tmp_path, body, _ranges(id=(0, 9)))
    assert status == "VERIFIED", document
    sql = document["sql"]
    plan = [row[3] for row in _groups(f"EXPLAIN QUERY PLAN {sql}", COMPUTED_ROWS)]
    assert any(" USING AUTOMATIC " in step for step in plan), plan
    pairs = [(1, 3), (3, 5)]
    if kind == "left":
        pairs += [(i, None) for i in (2, 4, 5, 6)]
    assert sorted(_groups(sql, COMPUTED_ROWS), key=repr) == sorted(pairs, key=repr)


# Queries whose rows find those of `orders`, but not those of one another.
PAIRED = """
query plain:
    from orders
    where id > 0
    select id, ok

query after:
    from orders
    select:
        id
        ok
        c = id + 1

query before:
    from orders
    select d = id - 1

query opened:
    from after
    group by c
    select:
        c
        n = count()

query closed:
    from after
    where ok
    group by c
    select:
        c
        n = count()

query largest:
    from orders
    group by id
    select:
        id
        top = max(amount)

query counts:
    from orders
    group by id
    select:
        id
        n = count()

query single:
    from orders
    select distinct id, ok, note

query first:
    from single
    select:
        id
        next = id + 1
    order by id
    limit 1000

query most:
    from counts
    where n > 0
    select id

query joined:
    from orders
    inner join counts on counts.id == orders.id
    select orders.id

query linked:
    from orders
    inner join after on after.c == orders.id
    select:
        orders.id
        twice = orders.id * 2

query started:
    from after
    inner join orders on orders.id == after.c
    select orders.id

query few:
    from linked
    where id > 1
    select id

query large:
    from orders
    where amount > 0
    select:
        id
        half = amount + 1
"""
AFTER = "inner join after on after.c == orders.id"
BEFORE = "inner join before on before.d == orders.id"
COUNTS = "inner join counts on counts.id == orders.id"
OPENED = "inner join opened on opened.c == orders.id"
CLOSED = "inner join closed on closed.c == orders.id"
SINGLE = "inner join single on single.id == orders.id"


@pytest.mark.parametrize(
    "tail",
    [
        "    select i = {}.id\n",
        # An index of the table can give this order.
        "    select i = {}.id\n    order by i\n",
        "    group by {0}.id\n    select i = {0}.id, n = count()\n",
    ],
)
@pytest.mark.parametrize(
    ("inputs", "kinds"),
    [
        # A computed column has an index like one of a table, from either side.
        (("orders", AFTER), "INNER"),
        (("orders", AFTER, BEFORE), "INNER INNER"),
        (("orders", AFTER, "right join plain on plain.id == orders.id"), "INNER RIGHT"),
        (("orders", AFTER, "full join plain on plain.id == orders.id"), "INNER FULL"),
        # SQLite expects few rows of a relation that groups, whatever its fields are.
        (("orders", OPENED, CLOSED), "INNER CROSS"),
        (("orders", OPENED, CLOSED, COUNTS), "INNER CROSS CROSS"),
        (
            ("orders", OPENED, "right join plain on plain.id == orders.id"),
            "INNER RIGHT",
        ),
        (("orders", COUNTS, "inner join most on most.id == orders.id"), "INNER CROSS"),
        (("orders", AFTER, BEFORE, COUNTS), "INNER INNER CROSS"),
        (
            ("orders", "inner join joined on joined.id == orders.id", COUNTS),
            "INNER CROSS",
        ),
        # So does a relation that SQLite computes by itself, beside one that groups.
        (("orders", COUNTS, SINGLE), "INNER CROSS"),
        (("orders", SINGLE, COUNTS), "INNER CROSS"),
        (
            ("orders", "inner join first on first.next == orders.id", COUNTS),
            "INNER CROSS",
        ),
        (
            ("orders", OPENED, "inner join first on first.id == orders.id"),
            "INNER CROSS",
        ),
        (
            ("counts", "inner join orders on orders.id == counts.id", SINGLE),
            "INNER CROSS",
        ),
        (
            ("orders", SINGLE, "inner join first on first.id == orders.id"),
            "INNER INNER",
        ),
        # The FROM input is the one to start from.
        (
            ("counts", "inner join orders on orders.id == counts.id", OPENED),
            "INNER CROSS",
        ),
        (("after", "inner join orders on orders.id == after.c", COUNTS), "INNER CROSS"),
        (("after", "inner join counts on counts.id == after.c"), "CROSS"),
        # One that finds the other as well could start too, before what follows.
        (
            (
                "orders",
                "inner join largest on largest.id == orders.id",
                "inner join counts on counts.id == orders.id and counts.id == largest.id",
            ),
            "INNER CROSS",
        ),
        # The first one alone does not find these rows.
        (
            (
                "orders",
                COUNTS,
                "inner join plain on plain.id == orders.id + counts.n - 1",
            ),
            "INNER CROSS",
        ),
        # SQLite moves neither input of an outer JOIN.
        (("orders", "left join plain on plain.id == orders.id", COUNTS), "LEFT INNER"),
        (
            (
                "orders",
                "left join plain on plain.id == orders.id",
                "inner join counts on same_value(counts.id, plain.id)",
            ),
            "LEFT CROSS",
        ),
        (("orders", "right join plain on plain.id == orders.id", AFTER), "INNER INNER"),
        # The JOIN inside is not written among these.
        (
            ("orders", "inner join linked on linked.id == orders.id", BEFORE),
            "INNER INNER",
        ),
        (("orders", "inner join few on few.id == orders.id", BEFORE), "INNER INNER"),
        # No index finds the rows of `before` and of the first input inside, but for those of
        # the whole relation.
        (("before", "inner join started on started.id == before.d"), "INNER"),
        # An index of the table on the plain key alone would find many rows.
        (("orders", f"{AFTER} and after.ok == orders.ok"), "CROSS"),
        (("orders", f"{AFTER} and after.ok == orders.ok", COUNTS), "CROSS INNER"),
        (
            (
                "after",
                "inner join orders on orders.id == after.c and orders.ok == after.ok",
            ),
            "CROSS",
        ),
        # What follows a `cross join` stays behind the inputs before it, but SQLite can
        # read the other input of the `cross join` last.
        (("orders", "cross join plain", AFTER), "CROSS INNER"),
        (
            ("orders", "cross join plain", f"{AFTER} and after.id == plain.id"),
            "CROSS INNER",
        ),
        (
            (
                "orders",
                "cross join plain",
                "inner join largest on largest.id == orders.id and largest.top == plain.id",
            ),
            "CROSS INNER",
        ),
        (
            (
                "orders",
                COUNTS,
                "cross join plain",
                "inner join largest on largest.id == orders.id and largest.top == plain.id",
            ),
            "INNER CROSS INNER",
        ),
        (("orders", "cross join counts", OPENED), "CROSS INNER"),
        (
            ("counts", "cross join plain", "inner join large on large.id == plain.id"),
            "CROSS INNER",
        ),
        (
            (
                "orders",
                "cross join counts",
                "inner join plain on plain.id == counts.id",
                "inner join opened on opened.c == plain.id",
            ),
            "CROSS INNER INNER",
        ),
        (
            (
                "orders",
                "cross join plain",
                "inner join counts on counts.id == plain.id",
            ),
            "CROSS INNER",
        ),
        # Without an `==` an index can serve either side.
        (
            ("orders", OPENED, "inner join counts on counts.id > orders.id"),
            "INNER INNER",
        ),
        # An outer JOIN whose NULL rows the `where` leaves out is an INNER one, also for SQLite.
        (
            (
                "orders",
                "left join opened on opened.c == orders.id",
                "left join counts on counts.id == orders.id",
                "where opened.n > 0 and counts.n is not None",
            ),
            "LEFT CROSS",
        ),
        (
            (
                "orders",
                COUNTS,
                "right join largest on same_value(largest.id, orders.id)",
                "where orders.id > 0",
            ),
            "INNER CROSS",
        ),
        (
            (
                "counts",
                "inner join orders on orders.id == counts.id",
                "full join opened on opened.c == orders.id",
                "where orders.id == opened.c",
            ),
            "INNER CROSS",
        ),
        # So is one before it, where the `on` of this one leaves them out.
        (
            (
                "orders",
                COUNTS,
                "left join opened on opened.c == orders.id",
                "left join plain on plain.id == opened.c",
                "where plain.ok",
            ),
            "INNER CROSS CROSS",
        ),
        (
            (
                "orders",
                "right join after on after.c == orders.id",
                "where orders.id > 0",
            ),
            "INNER",
        ),
        # SQLite would keep these outer ones, and read all of `plain` for each row.
        (
            (
                "orders",
                "right join plain on plain.id == orders.id",
                "inner join large on large.id == orders.amount",
            ),
            "INNER INNER",
        ),
        (
            (
                "orders",
                "full join plain on plain.id == orders.id",
                "inner join large on large.id == orders.amount and large.half == plain.id",
            ),
            "INNER CROSS",
        ),
        # A test in `where` finds the rows of a relation too.
        (
            ("orders", AFTER, "cross join counts", "where counts.n == after.c"),
            "INNER CROSS",
        ),
        # The rows of the third input are found by those that a LEFT JOIN adds.
        (
            (
                "orders",
                "left join after on after.c == orders.id",
                "inner join plain on plain.id == after.c and plain.ok == after.ok",
                "inner join counts on counts.id == plain.id",
            ),
            "LEFT CROSS CROSS",
        ),
        # It counts and finds the rows of these relations as those of their table.
        (
            (
                "orders",
                "inner join large on large.id == orders.id",
                "inner join plain on plain.id == orders.id",
            ),
            "INNER INNER",
        ),
    ],
)
def test_sqlite_reads_the_table_between_two_relations(
    tmp_path: Path, inputs: tuple[str, ...], kinds: str, tail: str
) -> None:
    """It would pair all their rows first, and finds the table by one of them alone."""
    root, *joins = inputs
    body = f"query result:\n    from {root}\n"
    body += "".join(f"    {join}\n" for join in joins)
    body += f"{tail.format(root)}{PAIRED}".replace("before.id", "before.d")
    status, document = emit(
        tmp_path, body, _ranges(amount=(-9, 9), id=(0, 9)), KEYED_HEADER
    )
    assert status == "VERIFIED", document
    sql = document["sql"]
    statement = sql[sql.rfind(") SELECT ") :]
    assert re.findall(r"(\w+) JOIN", statement) == kinds.split()
    many = [(n, n % 7, "a", n % 2, 0.5) for n in range(400)]
    # A `cross join` that no other test reads repeats its whole input, and so does a JOIN without
    # an `==`. SQLite finds no rows of the input that a RIGHT or FULL JOIN adds.
    tied = any("orders.id" in join and "plain.id" in join for join in joins)
    alone = "cross join plain" in joins and not tied
    outer = len(re.findall("RIGHT|FULL", kinds)) if "where" not in joins[-1] else 0
    unequal = any(" > " in join for join in joins if " join " in join)
    scans = 1 + outer + alone + ("cross join counts" in joins) + unequal
    for rows, indexed in ((COMPUTED_ROWS, None), (many, None), (many, "id")):
        plan = _groups(f"EXPLAIN QUERY PLAN {sql}", rows, indexed=indexed)
        steps = [step for _, parent, _, step in plan if not parent]
        assert sum(step.startswith("SCAN ") for step in steps) <= scans, plan
    written = iter(join.split()[0].upper() for join in joins if " join " in join)
    plain = _uncast(sql).removesuffix(statement).replace(" CROSS JOIN ", " INNER JOIN ")
    plain += re.sub(r"\w+(?= JOIN)", lambda _: next(written), statement)
    assert sorted(map(repr, _groups(sql, COMPUTED_ROWS))) == sorted(
        map(repr, _groups(plain, COMPUTED_ROWS))
    )


# A table of facts, one of a fifth of its rows, and one of a fiftieth.
PARITY = """
query parity:
    from sales
    select distinct:
        id
        cust
        odd = id % 2 == 1
"""
PROD = "inner join prod on prod.id == sales.prod"
RANKED = "inner join ranked on ranked.cust == sales.cust"
FLAGGED = "inner join flagged on flagged.cust == sales.cust"
MARKED = "inner join marked on marked.cust == sales.cust"


@pytest.mark.parametrize(
    ("inputs", "kinds"),
    [
        # One row of each customer, which SQLite takes for few rows.
        (
            ("sales", PROD, "inner join latest on latest.cust == sales.cust"),
            "INNER CROSS",
        ),
        (
            ("sales", PROD, "inner join newest on newest.cust == sales.cust"),
            "INNER CROSS",
        ),
        (
            ("sales", PROD, "inner join ordered on ordered.cust == sales.cust"),
            "INNER CROSS",
        ),
        (("sales", PROD, RANKED, "where ranked.pos == 1"), "INNER CROSS"),
        (("sales", PROD, RANKED, "where ranked.pos in (1)"), "INNER CROSS"),
        (("sales", PROD, RANKED, "where same_value(1, ranked.pos)"), "INNER CROSS"),
        (("sales", PROD, f"{RANKED} and ranked.pos == 1"), "INNER CROSS"),
        # SQLite writes the `Bool` of a relation into its reader, and sees the same tests.
        (("sales", PROD, FLAGGED, "where flagged.newest"), "INNER CROSS"),
        (("sales", PROD, FLAGGED, "where flagged.chosen"), "INNER CROSS"),
        (
            ("sales", PROD, FLAGGED, "where sales.id >= 0 and flagged.newest"),
            "INNER CROSS",
        ),
        (("sales", PROD, f"{FLAGGED} and flagged.newest"), "INNER CROSS"),
        (("sales", PROD, MARKED), "INNER CROSS"),
        (
            ("sales", PROD, "inner join first on first.cust == sales.cust"),
            "INNER CROSS",
        ),
        (
            (
                "sales",
                PROD,
                MARKED,
                "inner join back on back.sale == marked.id",
            ),
            "INNER CROSS CROSS",
        ),
        (
            ("latest", "inner join sales on sales.cust == latest.cust", PROD),
            "INNER CROSS",
        ),
        (
            ("sales", "inner join latest on latest.cust == sales.cust", PROD),
            "INNER CROSS",
        ),
        (
            ("sales", PROD, "left join latest on latest.cust == sales.cust"),
            "INNER LEFT",
        ),
        # The relation that groups finds `latest`, but not the inputs before it.
        (
            (
                "sales",
                PROD,
                "inner join latest on latest.cust == sales.cust",
                "inner join back on back.sale == latest.id",
            ),
            "INNER CROSS CROSS",
        ),
        # SQLite would find the rows by the field of `sales` first, and then pair them with those
        # of `latest`.
        (
            (
                "sales",
                PROD,
                "inner join latest on latest.cust == sales.cust",
                "inner join refunds on refunds.sale == latest.id "
                "and refunds.cust == sales.cust",
            ),
            "INNER CROSS CROSS",
        ),
        (
            (
                "sales",
                PROD,
                "inner join latest on latest.cust == sales.cust",
                "inner join refunds on refunds.sale == latest.id",
            ),
            "INNER CROSS INNER",
        ),
        # The same where both inputs stand behind a CROSS JOIN: the first one would come first.
        (
            (
                "sales",
                PROD,
                "inner join latest on latest.cust == sales.cust",
                "inner join returned on returned.cust == sales.cust",
                "inner join refunds on refunds.id == returned.id "
                "and refunds.cust == latest.cust",
            ),
            "INNER CROSS CROSS CROSS",
        ),
        (
            (
                "sales",
                PROD,
                "inner join latest on latest.cust == sales.cust",
                "inner join returned on returned.cust == sales.cust",
                "inner join refunds on refunds.id == returned.id "
                "and refunds.cust == returned.cust",
            ),
            "INNER CROSS CROSS INNER",
        ),
        # So it is beside the input that SQLite starts from.
        (
            (
                "sales",
                "inner join latest on latest.cust == sales.cust",
                "inner join refunds on refunds.sale == latest.id "
                "and refunds.cust == sales.cust",
            ),
            "INNER CROSS",
        ),
        (
            (
                "sales",
                "inner join latest on latest.cust == sales.cust",
                "inner join refunds on refunds.sale == latest.id "
                "and refunds.cust == latest.cust",
            ),
            "INNER INNER",
        ),
        # One `Bool` in two is not few rows either, where SQLite has no index of it.
        (
            (
                "sales",
                PROD,
                "inner join parity on parity.cust == sales.cust",
                "where parity.odd == True",
            ),
            "INNER CROSS",
        ),
        # SQLite expects all rows where no `==` tests the window beside a constant.
        (("sales", PROD, RANKED, "where ranked.pos <= 1"), "INNER INNER"),
        (("sales", PROD, RANKED, "where ranked.pos not in (1)"), "INNER INNER"),
        (("sales", PROD, RANKED, "where ranked.prod == 3"), "INNER INNER"),
        (("sales", PROD, FLAGGED, "where flagged.lately"), "INNER INNER"),
        (("sales", PROD, FLAGGED, "where flagged.twice"), "INNER INNER"),
        (("sales", PROD, FLAGGED, "where not flagged.newest"), "INNER INNER"),
        (("sales", PROD, FLAGGED, "where flagged.newest == True"), "INNER INNER"),
        (
            (
                "refunds",
                "inner join prod on prod.id == refunds.id",
                "inner join items on items.id == prod.id",
                'where items.name == "P3"',
            ),
            "INNER INNER",
        ),
        (("sales", PROD, "inner join ranked on ranked.pos == sales.id"), "INNER INNER"),
        (
            ("sales", PROD, "inner join several on several.cust == sales.cust"),
            "INNER INNER",
        ),
        # What a relation that groups does not find stands behind it, also a computed field.
        (
            (
                "refunds",
                "inner join totals on totals.cust == refunds.cust",
                "inner join items on items.name == refunds.code",
            ),
            "INNER CROSS",
        ),
        (
            ("totals", "inner join sales on sales.id == totals.last", PROD),
            "INNER CROSS",
        ),
        (
            (
                "totals",
                "inner join sales on sales.id == totals.last",
                "inner join prod on prod.id == totals.cust",
            ),
            "INNER INNER",
        ),
        # Nor can one that groups start where a JOIN inside the other input reads a table that it
        # does not find.
        (("sold", "inner join back on back.sale == sold.id"), "CROSS"),
    ],
)
def test_sqlite_pairs_no_tables_of_other_sizes(
    tmp_path: Path, inputs: tuple[str, ...], kinds: str
) -> None:
    """The work grows as the rows do, with statistics and without, with indexes and without."""
    root, *clauses = inputs
    fields = [root, *(clause.split()[2] for clause in clauses if " join " in clause)]
    body = f"query result:\n    from {root}\n"
    body += "".join(f"    {clause}\n" for clause in clauses)
    body += "    select:\n" + "".join(
        f"        v{n} = {name}.{'sale' if name == 'back' else 'cust' if name == 'totals' else 'id'}\n"
        for n, name in enumerate(fields)
    )
    sql = _shop_sql(tmp_path, body)
    statement = sql[sql.rfind(") SELECT ") :]
    assert re.findall(r"(\w+) JOIN", statement) == kinds.split()
    sqlite.grows_as_the_rows(sql)


NUMBERED = ("from sales", PROD, RANKED, "inner join back on back.sale == ranked.id")
OF_NUMBERED = "select a = sales.id, b = back.n"
LEFT_RANKED = "left join ranked on ranked.cust == sales.cust"
LEFT_NUMBERED = ("from sales", PROD, LEFT_RANKED)
IDS = "select a = sales.id, b = ranked.id"


@pytest.mark.parametrize(
    ("result", "joined", "kinds"),
    [
        # The query that joins the rows tests them, or one that reads it.
        (
            (*NUMBERED, "let newest = ranked.pos == 1", "where newest", OF_NUMBERED),
            (),
            "INNER CROSS CROSS",
        ),
        (
            (
                *NUMBERED,
                "let newest = same_value(ranked.pos, 1)",
                "where newest and sales.id >= 0",
                OF_NUMBERED,
            ),
            (),
            "INNER CROSS CROSS",
        ),
        (
            ("from joined", "where newest", "select a, b"),
            (*NUMBERED, f"{OF_NUMBERED}, newest = ranked.pos == 1"),
            "INNER CROSS CROSS",
        ),
        (
            ("from joined", "where pos == 1", "select a, b"),
            (*NUMBERED, f"{OF_NUMBERED}, pos = ranked.pos"),
            "INNER CROSS CROSS",
        ),
        (
            ("from joined", "where newest", "select a, b"),
            (
                *NUMBERED,
                "select distinct a = sales.id, b = back.n, newest = ranked.pos == 1",
            ),
            "INNER CROSS CROSS",
        ),
        # The test leaves out the rows that an outer JOIN fills, wherever it stands.
        (
            (*LEFT_NUMBERED, "let newest = ranked.pos == 1", "where newest", IDS),
            (),
            "INNER CROSS",
        ),
        (
            ("from joined", "where newest", "select a, b"),
            (*LEFT_NUMBERED, f"{IDS}, newest = ranked.pos == 1"),
            "INNER CROSS",
        ),
        (
            ("from joined", "where newest or second", "select a, b"),
            (
                *LEFT_NUMBERED,
                f"{IDS}, newest = ranked.pos == 1, second = ranked.pos == 2",
            ),
            "INNER LEFT",
        ),
        (
            ("from joined", "where newest", "select a, b"),
            (
                "from sales",
                LEFT_RANKED,
                PROD,
                f"{IDS}, newest = ranked.pos == 1",
            ),
            "LEFT CROSS",
        ),
        (
            ("from joined", "where newest", "select a, b"),
            (
                "from sales",
                PROD,
                LEFT_RANKED.replace("left", "right"),
                f"{IDS}, newest = ranked.pos == 1 and sales.id >= 0",
            ),
            "INNER CROSS",
        ),
        (
            ("from joined", "where newest", "select a, b"),
            (
                "from sales",
                PROD,
                LEFT_RANKED.replace("left", "full"),
                f"{IDS}, newest = ranked.pos == 1 and sales.id >= 0",
            ),
            "INNER CROSS",
        ),
        (
            (
                "from refunds",
                "inner join joined on joined.a == refunds.sale",
                "where joined.newest",
                "select refunds.id, joined.b",
            ),
            (*LEFT_NUMBERED, f"{IDS}, newest = ranked.pos == 1"),
            "INNER CROSS INNER",
        ),
        # SQLite runs no test of the reader inside a `limit`.
        (
            ("from joined", "where newest", "select a, b"),
            (
                "from sales",
                PROD,
                RANKED,
                "select a = sales.id, b = ranked.id, newest = ranked.pos == 1",
                "order by a, b",
                "limit 100000",
            ),
            "INNER INNER",
        ),
        # SQLite starts from `latest`, and would pair it with `prod` inside the relation.
        (
            (
                "from latest",
                "inner join sold on sold.id == latest.id",
                "select latest.id, sold.cat",
            ),
            (),
            "CROSS INNER",
        ),
        # The picked rows of `kept` stand behind its `prod`, by which the reader finds it.
        (
            (
                "from refunds",
                "inner join sales on sales.id == refunds.sale",
                "inner join kept on kept.id == sales.prod",
                "select refunds.id, kept.last",
            ),
            (),
            "CROSS INNER CROSS",
        ),
        # Here the reader finds the picked rows themselves, and `prod` by them.
        (
            (
                "from refunds",
                "inner join sales on sales.id == refunds.sale",
                "inner join kept on kept.last == sales.id",
                "select refunds.id, k = kept.id",
            ),
            (),
            "INNER INNER CROSS",
        ),
        (
            (
                "from sales",
                "inner join kept on kept.id == sales.prod",
                "select sales.id, kept.last",
            ),
            (),
            "INNER INNER",
        ),
    ],
)
def test_sqlite_orders_the_inputs_of_a_relation_among_those_of_its_reader(
    tmp_path: Path, result: tuple[str, ...], joined: tuple[str, ...], kinds: str
) -> None:
    """The words of all JOINs in the SQL, whose work grows as the rows do."""
    sql = _shop_sql(tmp_path, sqlite.shop_body(result, joined))
    assert re.findall(r"(\w+) JOIN", sql) == kinds.split()
    assert "MATERIALIZED" not in sql
    sqlite.grows_as_the_rows(sql)


SALES = "inner join sales on sales.prod == prod.id"
REFUNDS = "inner join refunds on refunds.sale == sales.id"
FOUND = "select a = refunds.sale, b = prod.id"
BY_LATEST = ("from latest", "inner join joined on joined.a == latest.id")


@pytest.mark.parametrize("field", ("sales.id", "refunds.sale"))
@pytest.mark.parametrize(
    "tables",
    [
        ("from sales", PROD, REFUNDS),
        ("from sales", REFUNDS, PROD),
        ("from prod", SALES, REFUNDS),
        ("from refunds", "inner join sales on sales.id == refunds.sale", PROD),
    ],
)
@pytest.mark.parametrize(
    "result",
    [
        (*BY_LATEST, "select latest.cust, joined.b"),
        (*BY_LATEST, "select v = joined.b, latest.cust", "order by v, cust"),
        (
            "from ranked",
            "inner join joined on joined.a == ranked.id",
            "let newest = ranked.pos == 1",
            "where newest",
            "group by joined.b, ranked.cust",
            "select joined.b, n = count()",
        ),
        (
            "from totals",
            "inner join joined on joined.a == totals.last",
            "select joined.b",
        ),
        (
            "from prod",
            "inner join latest on latest.prod == prod.id",
            "inner join joined on joined.a == latest.id",
            "select distinct joined.b, latest.cust",
        ),
    ],
)
def test_sqlite_pairs_no_table_of_a_relation_with_few_rows_before_it(
    tmp_path: Path, result: tuple[str, ...], tables: tuple[str, ...], field: str
) -> None:
    """By whichever of its tables the reader finds the relation."""
    joined = (*tables, f"select a = {field}, b = prod.id")
    sql = _shop_sql(tmp_path, sqlite.shop_body(result, joined))
    assert re.search(r"MATERIALIZED \(SELECT [^()]* JOIN", sql) is None
    sqlite.grows_as_the_rows(sql)


@pytest.mark.parametrize(
    ("joined", "written"),
    [
        (
            ("from sales", PROD, REFUNDS, FOUND),
            "FROM `main`.`refunds` AS `s2` "
            "CROSS JOIN `main`.`sales` AS `s0` ON `s2`.`sale` = `s0`.`id` "
            "CROSS JOIN `main`.`prod` AS `s1` ON `s1`.`id` = `s0`.`prod`)",
        ),
        # Each part of an `on` stands with the last of the inputs that it reads.
        (
            (
                "from sales",
                PROD,
                f"{REFUNDS} and refunds.id >= 0 and (refunds.id >= prod.id or sales.id > 5)",
                FOUND,
            ),
            "FROM `main`.`refunds` AS `s2` "
            "CROSS JOIN `main`.`sales` AS `s0` ON (`s2`.`sale` = `s0`.`id`) AND (`s2`.`id` >= 0) "
            "CROSS JOIN `main`.`prod` AS `s1` ON (`s1`.`id` = `s0`.`prod`) "
            "AND ((`s2`.`id` >= `s1`.`id`) OR (`s0`.`id` > 5)))",
        ),
        # One of two fields finds the first table.
        (
            ("from sales", PROD, REFUNDS, f"{FOUND}, c = sales.id"),
            "FROM `main`.`sales` AS `s0` CROSS JOIN `main`.`prod` AS `s1` ON",
        ),
        # A LEFT JOIN follows the inputs that it reads, and its `on` stays whole.
        (
            (
                "from sales",
                "left join prod on prod.id == sales.prod and prod.cat < 4",
                REFUNDS,
                FOUND,
            ),
            "FROM `main`.`refunds` AS `s2` "
            "CROSS JOIN `main`.`sales` AS `s0` ON `s2`.`sale` = `s0`.`id` "
            "LEFT JOIN `main`.`prod` AS `s1` ON (`s1`.`id` = `s0`.`prod`) AND (`s1`.`cat` < 4))",
        ),
        # Without an index of the values that find `prod`, it comes last.
        (
            (
                "from sales",
                "inner join prod on prod.id + 1 == sales.prod",
                REFUNDS,
                FOUND,
            ),
            "FROM `main`.`refunds` AS `s2` "
            "CROSS JOIN `main`.`sales` AS `s0` ON `s2`.`sale` = `s0`.`id` "
            "INNER JOIN `main`.`prod` AS `s1` ON (CASE",
        ),
        (
            (
                "from sales",
                "inner join prod on prod.id + 1 == sales.prod",
                "inner join items on items.id == sales.prod",
                REFUNDS,
                FOUND,
            ),
            "CROSS JOIN `main`.`sales` AS `s0` ON `s3`.`sale` = `s0`.`id` "
            "CROSS JOIN `q2` AS `s2` ON `s2`.`c0` = `s0`.`prod` "
            "INNER JOIN `main`.`prod` AS `s1` ON (CASE",
        ),
        # No later INNER JOIN could hold the test of `prod`, so SQLite computes this by itself.
        (
            (
                "from sales",
                "left join prod on prod.id == sales.prod",
                f"{REFUNDS} and prod.cat is None",
                "select a = refunds.sale, b = sales.id",
            ),
            "`q2` AS MATERIALIZED (SELECT",
        ),
        # A `cross join` and what follows it keep their places.
        (
            (
                "from prod",
                SALES,
                "cross join refunds",
                "inner join items on items.id == refunds.id",
                "where refunds.id == 3",
                "select a = sales.id, b = prod.id",
            ),
            "FROM `main`.`sales` AS `s1` "
            "CROSS JOIN `main`.`prod` AS `s0` ON `s1`.`prod` = `s0`.`id` "
            "CROSS JOIN `main`.`refunds` AS `s2` INNER JOIN `q2` AS `s3` ON",
        ),
        # So it is in a relation inside this one.
        (
            (
                "from refunds",
                "inner join sold on sold.id == refunds.sale",
                "select a = sold.cat, b = refunds.id",
            ),
            "FROM `main`.`prod` AS `s1` "
            "CROSS JOIN `main`.`sales` AS `s0` ON `s1`.`id` = `s0`.`prod`), "
            "`q3` AS (SELECT `s1`.`c1` AS `c0`, `s0`.`id` AS `c1` FROM `q2` AS `s1` "
            "CROSS JOIN `main`.`refunds` AS `s0` ON `s1`.`c0` = `s0`.`sale`)",
        ),
    ],
)
def test_a_relation_begins_with_the_table_by_which_its_reader_finds_it(
    tmp_path: Path, joined: tuple[str, ...], written: str
) -> None:
    """SQLite would pair the tables before that with the picked rows."""
    again = " and joined.c == latest.id" if "c = " in joined[-1] else ""
    result = (*BY_LATEST[:1], BY_LATEST[1] + again, "select latest.cust, joined.b")
    sql = _shop_sql(tmp_path, sqlite.shop_body(result, joined))
    assert written in sql
    sqlite.grows_as_the_rows(sql)


@pytest.mark.parametrize(
    ("result", "joined", "more", "expected"),
    [
        # Two fields find the relation, the first one by the LEFT JOIN.
        (
            (
                "from latest",
                "inner join joined on same_value(joined.a, latest.prod) "
                "and joined.c == latest.id",
                "select u = latest.id, v = joined.b",
            ),
            (
                "from sales",
                "left join prod on prod.id == sales.cust",
                f"{REFUNDS} and (prod.cat != refunds.id or prod.id is None)",
                "select a = prod.cat, b = refunds.id, c = refunds.sale",
            ),
            "",
            "SELECT l.id, r.id FROM (SELECT max(id) AS id, cust, prod FROM sales "
            "GROUP BY cust) AS l LEFT JOIN prod AS p ON p.id = l.cust "
            "JOIN refunds AS r ON r.sale = l.id AND (p.cat <> r.id OR p.id IS NULL) "
            "WHERE p.cat IS l.prod",
        ),
        # The one field of a relation whose reader begins with another input.
        (
            (
                "from totals",
                "inner join middle on middle.x == totals.cust",
                "select u = totals.cust, v = middle.y",
            ),
            (
                "from sales",
                "left join prod on prod.id == sales.cust",
                f"{REFUNDS} and sales.id >= 0",
                "select a = prod.cat, b = refunds.id",
            ),
            "query middle:\n    from joined\n"
            "    inner join sales on same_value(sales.cust, joined.a)\n"
            "    select x = sales.cust, y = joined.b\n",
            "SELECT o.cust, r.id FROM sales AS o JOIN refunds AS r "
            "JOIN sales AS s ON s.id = r.sale LEFT JOIN prod AS p ON p.id = s.cust "
            "WHERE o.cust IN (SELECT cust FROM refunds) AND p.cat IS o.cust",
        ),
    ],
)
def test_a_relation_that_a_left_join_finds_keeps_its_on(
    tmp_path: Path,
    result: tuple[str, ...],
    joined: tuple[str, ...],
    more: str,
    expected: str,
) -> None:
    """`same_value` passes the rows without a `prod`, so the relation cannot begin with it."""
    sql = _shop_sql(tmp_path, sqlite.shop_body(result, joined) + more)
    assert sql.count(" LEFT JOIN `main`.`prod` AS `s1` ON ") == 1
    with closing(sqlite3.connect(":memory:")) as connection:
        sqlite.shop(connection, 1500, key=True, indexed=True)
        rows = connection.execute(sql).fetchall()
        assert rows
        assert sorted(rows) == sorted(connection.execute(expected))
    sqlite.grows_as_the_rows(sql)


def test_a_relation_with_a_check_is_not_computed_once_for_its_order(
    tmp_path: Path,
) -> None:
    """SQLite would run the check for the rows that the reader leaves out."""
    result = (*BY_LATEST, "where joined.c != 5", "select joined.a, joined.d")
    joined = (
        "from sales",
        "left join prod on prod.id == sales.prod",
        f"{REFUNDS} and (prod.cat is None or prod.cat < 4)",
        "select a = refunds.sale, c = sales.cust, d = 100 % (sales.cust - 5)",
    )
    sql = _shop_sql(tmp_path, sqlite.shop_body(result, joined))
    assert "MATERIALIZED" not in sql
    with closing(sqlite3.connect(":memory:")) as connection:
        sqlite.shop(connection, 300, key=True, indexed=True)
        assert connection.execute(sql).fetchall()
        with pytest.raises(sqlite3.OperationalError, match="Pietto Int division by"):
            connection.execute(sql.replace("`q2` AS (", "`q2` AS MATERIALIZED ("))


def test_a_relation_that_two_reads_share_keeps_the_order_of_all_its_rows(
    tmp_path: Path,
) -> None:
    """SQLite computes it once, and runs no test of one reader in it."""
    result = (
        "from joined",
        "where newest and any(other.a == joined.b for other in joined)",
        "select a, b",
    )
    joined = (
        "from sales",
        PROD,
        "inner join ranked on ranked.cust == sales.cust",
        "select a = sales.id, b = ranked.id, newest = ranked.pos == 1",
    )
    sql = _shop_sql(tmp_path, sqlite.shop_body(result, joined))
    assert "`q1` AS MATERIALIZED (" in sql
    assert re.findall(r"(\w+) JOIN", sql) == ["INNER", "INNER"]
    sqlite.grows_as_the_rows(sql)


@pytest.mark.parametrize("name", sqlite.UNION_CASES)
def test_a_full_join_beside_a_union_all_keeps_its_rows(
    tmp_path: Path, name: str
) -> None:
    """SQLite copies a SELECT for each operand of a `union all` that it joins, and the copies lose
    the rows that a FULL JOIN behind an INNER one keeps."""
    result, stored, expected = sqlite.UNION_CASES[name]
    sql = _shop_sql(tmp_path, sqlite.shop_body(result, ()) + sqlite.UNION_QUERIES)
    sqlite.judge_union(sql, stored, expected)


@pytest.mark.parametrize("kind", ["inner", "left"])
def test_a_full_join_behind_an_asof_join_beside_a_union_all_keeps_its_rows(
    tmp_path: Path, kind: str
) -> None:
    """The SQL of an asof JOIN is an INNER JOIN with an `on`, of the `asof left join` too."""
    entries = (sqlite.source_entry(*table) for table in sqlite.TAG_TABLES.items())
    body = sqlite.TAG_QUERIES.format(kind)
    status, document = emit(
        tmp_path, body, sqlite.contract(*entries), sqlite.TAG_HEADER
    )
    assert status == "VERIFIED", document
    sqlite.judge_tags(document["sql"])


@pytest.mark.parametrize("name", sqlite.MARKED_CASES)
def test_a_relation_joined_before_a_full_join_keeps_its_filter(
    tmp_path: Path, name: str
) -> None:
    """SQLite writes the relation into the JOIN, and an outer JOIN below takes its filter and its
    calculations where a test makes the FULL JOIN a LEFT one."""
    result, (kept, _), expected = sqlite.MARKED_CASES[name]
    sql = _shop_sql(tmp_path, sqlite.shop_body(result, ()) + sqlite.MARKED_QUERIES)
    sqlite.judge_marked(sql, kept, expected, name in sqlite.MARKED_ONCE)


@pytest.mark.parametrize("name", sqlite.MARKED_LOOKUPS)
def test_a_query_for_one_row_of_a_relation_joined_before_a_full_join_finds_it(
    tmp_path: Path, name: str
) -> None:
    body = sqlite.shop_body(sqlite.MARKED_LOOKUPS[name], ())
    sqlite.judge_marked_lookup(_shop_sql(tmp_path, body + sqlite.MARKED_QUERIES))


def test_a_relation_of_so_many_joins_before_a_full_join_is_computed_once(
    tmp_path: Path,
) -> None:
    body = sqlite.shop_body(sqlite.MARKED_WIDE, ()) + sqlite.MARKED_QUERIES
    sqlite.judge_marked(_shop_sql(tmp_path, body), 1, [(2,), (3,)], once=True)


def test_a_distinct_over_such_a_join_needs_no_row_more(tmp_path: Path) -> None:
    """SQLite writes no relation into a DISTINCT with a FULL JOIN."""
    *joins, _ = sqlite.MARKED_CASES["a filter"][0]
    result = (*joins, "select distinct dear.cat")
    sql = _shop_sql(tmp_path, sqlite.shop_body(result, ()) + sqlite.MARKED_QUERIES)
    sqlite.judge_marked(sql, 0, [(9,)])


TOTALS = "inner join totals on totals.cust == sales.cust"
RETURNED = "inner join refunds on refunds.cust == sales.cust"
OF_TOTALS = "select a = sales.id, b = totals.last"


@pytest.mark.parametrize(
    ("result", "joined", "apart"),
    [
        (
            ("from sales", TOTALS, OF_TOTALS, "order by a, b"),
            (),
            "ORDER BY +`s0`.`id` ASC",
        ),
        (
            ("from sales", PROD, TOTALS, OF_TOTALS, "order by a desc, b"),
            (),
            "ORDER BY +`s0`.`id` DESC",
        ),
        (
            (
                "from sales",
                PROD,
                "left join totals on totals.cust == sales.cust",
                OF_TOTALS,
                "order by a, b",
            ),
            (),
            "ORDER BY +`s0`.`id` ASC",
        ),
        (
            (
                "from sales",
                TOTALS,
                "group by sales.id, totals.last",
                f"{OF_TOTALS}, n = count()",
            ),
            (),
            "GROUP BY +`s0`.`id`, `s1`",
        ),
        # SQLite takes the keys of a group and the outputs of a `distinct` in any order.
        (
            (
                "from sales",
                TOTALS,
                "group by totals.last, sales.id, sales.code",
                f"{OF_TOTALS}, n = count()",
            ),
            (),
            "GROUP BY `s1`.`c1`, +`s0`.`id`, +`s0`.`code`",
        ),
        (
            (
                "from sales",
                TOTALS,
                "select distinct b = totals.last, a = sales.id",
            ),
            (),
            "SELECT DISTINCT `s1`.`c1` AS `b`, +`s0`.`id` AS `a`",
        ),
        (
            (
                "from sales",
                TOTALS,
                "select distinct a = sales.id, b = exists returned",
            ),
            (),
            "SELECT DISTINCT +`s0`.`id` AS `a`, EXISTS",
        ),
        (
            ("from sales", TOTALS, OF_TOTALS.replace("select", "select distinct")),
            (),
            "SELECT DISTINCT +`s0`.`id` AS `a`",
        ),
        (
            (
                "from sales",
                TOTALS,
                f"{OF_TOTALS}, n = row_number() window(order by sales.id, totals.last)",
            ),
            (),
            "OVER (ORDER BY +`s0`.`id` ASC",
        ),
        (
            (
                "from sales",
                TOTALS,
                f"{OF_TOTALS}, n = row_number() "
                "window(order by sales.id, totals.last, sales.code)",
            ),
            (),
            "OVER (ORDER BY +`s0`.`id` ASC NULLS LAST, `s1`.`c1` ASC NULLS LAST, `s0`",
        ),
        (
            (
                "from sales",
                TOTALS,
                f"{OF_TOTALS}, n = rank() window(partition by sales.id order by totals.last)",
            ),
            (),
            "OVER (PARTITION BY +`s0`.`id` ORDER BY `s1`",
        ),
        # The query that sorts reads the one that joins.
        (
            ("from joined", "where late", "select a, b", "order by a, b"),
            ("from sales", TOTALS, f"{OF_TOTALS}, late = totals.last > 3"),
            "ORDER BY +`s0`.`c0` ASC",
        ),
        # A `limit` of more rows than SQLite would stop early for.
        (
            ("from sales", TOTALS, OF_TOTALS, "order by a, b", "limit 1001"),
            (),
            "ORDER BY +`s0`.`id` ASC",
        ),
        (
            (
                "from sales",
                TOTALS,
                OF_TOTALS.replace("select", "select distinct"),
                "order by a, b",
                "limit 100000",
            ),
            (),
            "SELECT DISTINCT +`s0`.`id` AS `a`",
        ),
        # Nor does it stop early where a test of another input leaves out most rows, here or in a
        # joined relation.
        (
            (
                "from sales",
                PROD,
                TOTALS,
                "where sales.prod == 3 and prod.cat == 3",
                OF_TOTALS,
                "order by a, b",
                "limit 10",
            ),
            (),
            "ORDER BY +`s0`.`id` ASC",
        ),
        (
            (
                "from sales",
                "inner join latest on latest.cust == sales.cust",
                "select distinct a = sales.id, b = latest.id",
                "order by a, b",
                "limit 10",
            ),
            (),
            "SELECT DISTINCT +`s0`.`id` AS `a`",
        ),
        # A reader finds rows by the column of a relation, so it keeps its type.
        (
            ("from joined", "select joined.b"),
            ("from sales", TOTALS, OF_TOTALS.replace("select", "select distinct")),
            "SELECT DISTINCT CAST(`s0`.`id` AS INTEGER) AS `c0`",
        ),
        # An index finds the row of this reader.
        (
            ("from joined", "where joined.a == 5", "select joined.b"),
            ("from sales", TOTALS, OF_TOTALS.replace("select", "select distinct")),
            None,
        ),
        # It does beside a test that reads the input of the first key alone, wherever that stands,
        # in the order of a field that several rows share.
        *(
            (
                (
                    "from sales",
                    TOTALS,
                    test,
                    OF_TOTALS.replace("sales.id", "sales.cust"),
                    "order by a, b",
                    "limit 10",
                ),
                (),
                None,
            )
            for test in (
                "where sales.id > 100",
                "where sales.id != 7 and (sales.prod == 3 or sales.cust > 9)",
                "where any(r.sale == sales.id for r in refunds)",
            )
        ),
        (
            (
                "from joined",
                "where a < 900",
                "select a, b",
                "order by a, b",
                "limit 10",
            ),
            ("from sales", RETURNED, TOTALS, "where sales.prod >= 3", OF_TOTALS),
            None,
        ),
        # So it does where one row finds several of another table.
        (
            (
                "from sales",
                PROD,
                TOTALS,
                "select a = prod.id, b = totals.last",
                "order by a, b",
                "limit 10",
            ),
            (),
            None,
        ),
        # Else it keeps the order only for the product, also for a relation that it takes in.
        *(
            (
                ("from sales", *joins, OF_TOTALS, "order by a, b", "limit 10"),
                (),
                "ORDER BY +`s0`.`id` ASC",
            )
            for joins in (
                (TOTALS,),
                (PROD, TOTALS, 'where sales.code == "p"'),
                (PROD.replace("inner", "left"), TOTALS),
            )
        ),
        (
            ("from joined", "where late", "select a, b", "order by a, b", "limit 10"),
            ("from sales", PROD, TOTALS, f"{OF_TOTALS}, late = sales.prod > 4"),
            "ORDER BY +`s0`.`c0` ASC",
        ),
        (
            (
                "from sales",
                PROD,
                TOTALS,
                OF_TOTALS.replace("select", "select distinct"),
                "order by a, b",
                "limit 10",
            ),
            (),
            "ORDER BY +`s0`.`id` ASC",
        ),
        (
            (
                "from sales",
                PROD,
                TOTALS,
                OF_TOTALS.replace("select", "select distinct"),
                "order by a, b",
            ),
            (),
            "ORDER BY +`s0`.`id` ASC",
        ),
        # One key, a key of the few rows first, keys of one input, a stop after ten rows, and no input
        # of few rows.
        (("from sales", TOTALS, OF_TOTALS, "order by a"), (), None),
        (("from sales", TOTALS, OF_TOTALS, "order by b, a"), (), None),
        (
            (
                "from sales",
                TOTALS,
                "select a = sales.id, b = sales.code, c = totals.last",
                "order by a, b",
            ),
            (),
            None,
        ),
        (
            ("from sales", RETURNED, TOTALS, OF_TOTALS, "order by a, b", "limit 1000"),
            (),
            None,
        ),
        (
            ("from sales", PROD, "select a = sales.id, b = prod.cat", "order by a, b"),
            (),
            None,
        ),
    ],
)
def test_a_sort_of_joined_rows_hides_no_product(
    tmp_path: Path, result: tuple[str, ...], joined: tuple[str, ...], apart: str | None
) -> None:
    """SQLite 3.53.1 sorts less for a product, which keeps the order of a key of a table."""
    sql = _shop_sql(tmp_path, sqlite.shop_body(result, joined))
    if apart is None:
        assert "+`" not in sql
        assert "CAST(" not in sql
    else:
        assert apart in sql
        plain = sql.replace("+`", "`").replace(
            "CAST(`s0`.`id` AS INTEGER)", "`s0`.`id`"
        )
        assert plain != sql
        with closing(sqlite3.connect(":memory:")) as connection:
            sqlite.shop(connection, 300, key=True, indexed=False)
            rows = connection.execute(sql).fetchall()
            assert sorted(rows) == sorted(connection.execute(plain))
            if "order by" in result[-1]:
                assert rows == connection.execute(plain).fetchall()
    sqlite.grows_as_the_rows(sql)


PLAIN = (
    "query joined:\n    from sales\n    where sales.prod != 3\n    select id, cust, prod\n\n"
    "query other:\n    from refunds\n    select id, cust, prod = id\n\n"
)
WITH_TOTALS = "".join(
    f"query {name}:\n    from sales\n    {TOTALS}\n    {OF_TOTALS}\n\n"
    for name in ("joined", "other")
)
WITH_PROD = "".join(
    f"query {name}:\n    from sales\n    {kind} join prod on prod.id == sales.prod\n"
    "    select a = sales.id, cust = sales.cust, cat = prod.id\n\n"
    for name, kind in (("joined", "inner"), ("other", "left"))
)
LEFT_TOTALS = "".join(
    f"query {name}:\n    from sales\n    {PROD}\n    left {TOTALS.removeprefix('inner ')}\n"
    "    select a = sales.id, b = totals.last\n\n"
    for name in ("joined", "other")
)


@pytest.mark.parametrize(
    ("operands", "operation", "reader", "written"),
    [
        # SQLite sorts each operand to compare the rows.
        (WITH_TOTALS, "union distinct", (), "SELECT +`s1`.`c0` AS `c0`"),
        (WITH_TOTALS, "except all", (), "(PARTITION BY +`s1`.`c0`, `s1`.`c1`)"),
        (
            WITH_TOTALS,
            "intersect distinct",
            ("from both", "inner join prod on prod.id == both.b", "select both.a"),
            "SELECT CAST(`s1`.`c0` AS INTEGER) AS `c0`",
        ),
        # An index finds the rows that a reader of the set asks for.
        (
            WITH_TOTALS,
            "union distinct",
            ("from both", "where a == 5", "select b"),
            "SELECT `s1`.`c0` AS `c0`",
        ),
        # But not one through the numbers of the copies.
        (
            WITH_TOTALS,
            "intersect all",
            ("from both", "where a == 5", "select b"),
            "(PARTITION BY CAST(`s1`.`c0` AS INTEGER), `s1`.`c1`)",
        ),
        # It writes the sort of a reader into each operand of a UNION ALL.
        (
            WITH_TOTALS,
            "union all",
            ("from both", "select a, b", "order by a, b"),
            "ORDER BY +`s0`.`c0` ASC",
        ),
        (
            WITH_TOTALS,
            "union all",
            (
                "from both",
                "select a, b",
                "order by a, b",
                "limit 10",
            ),
            "ORDER BY +`s0`.`c0` ASC",
        ),
        # Not that of one that groups them.
        (
            WITH_TOTALS,
            "union all",
            ("from both", "group by a, b", "select a, b, n = count()"),
            "GROUP BY `s0`.`c0`, `s0`.`c1`",
        ),
        (
            WITH_TOTALS,
            "union all",
            (
                "from both",
                "select a, n = rank() window(partition by a order by b)",
            ),
            "OVER (PARTITION BY +`s0`.`c0` ORDER BY",
        ),
        (
            PLAIN,
            "union all",
            (
                "from both",
                "inner join totals on totals.cust == both.cust",
                "select both.id, totals.last",
                "order by both.id, totals.last",
            ),
            "ORDER BY +`s0`.`c0` ASC",
        ),
        (
            PLAIN,
            "union all",
            (
                "from both",
                "inner join totals on totals.cust == both.cust",
                "select both.id, totals.last",
                "order by both.id, totals.last",
                "limit 10",
            ),
            "ORDER BY +`s0`.`c0` ASC",
        ),
        # Its JOINs would stand between those of the reader.
        (
            WITH_TOTALS,
            "union all",
            ("from both", "inner join prod on prod.id == both.b", "select both.a"),
            "`q3` AS MATERIALIZED",
        ),
        (
            WITH_PROD,
            "union all",
            ("from latest", "inner join both on both.a == latest.id", "select both.a"),
            "`q4` AS MATERIALIZED",
        ),
        (
            WITH_PROD,
            "union all",
            (
                "from refunds",
                "inner join both on same_value(both.cat, refunds.id)",
                "select both.a",
            ),
            "`q2` AS MATERIALIZED",
        ),
        # SQLite forgets a CROSS JOIN in the first operand.
        (
            "query joined:\n    from latest\n    select id, cust\n\n"
            "query other:\n    from refunds\n    select id, cust\n\n",
            "union all",
            (
                "from sales",
                PROD,
                "inner join both on both.cust == sales.cust",
                "select a = sales.id, b = prod.id, c = both.id",
            ),
            "`q3` AS MATERIALIZED",
        ),
        # The rows that a test keeps of a window in an operand look few.
        (
            "query joined:\n    from ranked\n    select id, cust, pos\n\n"
            "query other:\n    from ranked\n    select id, cust, pos\n\n",
            "union distinct",
            (
                "from sales",
                PROD,
                "inner join both on both.cust == sales.cust",
                "where both.pos == 1",
                "select a = sales.id, b = prod.id, c = both.id",
            ),
            "CROSS JOIN `q3`",
        ),
        # A test of the reader makes a LEFT JOIN of each operand an INNER one.
        (
            LEFT_TOTALS,
            "union distinct",
            ("from both", "where b > 0", "select a, b"),
            "CROSS JOIN `q0`",
        ),
        # A CAST in an operand would hide the column by which SQLite builds an index.
        (
            "query joined:\n    from latest\n    select id, cust\n\n"
            "query other:\n    from latest\n    select id, cust\n\n",
            "union all",
            (
                "from sales",
                "inner join both on both.cust == sales.cust",
                "select b = 1",
            ),
            "SELECT `s1`.`c0` AS `c1` FROM",
        ),
        (
            "table joined:\n    union all newer, other\n\n"
            "query newer:\n    from latest\n    select id, cust\n\n"
            "query other:\n    from latest\n    select id, cust\n\n",
            "union all",
            (
                "from sales",
                "inner join both on both.cust == sales.cust",
                "select b = 1",
            ),
            "SELECT `s1`.`c0` AS `c1` FROM `q4` AS `s1`",
        ),
        # So a query that computes the column writes it, not the operand.
        (
            "query joined:\n    from sales\n    select v = id\n\n"
            "query other:\n    from refunds\n    group by sale\n    select v = max(id)\n\n",
            "union all",
            (
                "from both",
                "inner join sales on sales.id * 2 == both.v",
                "select both.v",
            ),
            "SELECT CAST(MAX(`s0`.`id`) AS INTEGER) AS `c0`",
        ),
        # No index finds a row of either side of a test of two calculations.
        (
            "query joined:\n    from sales\n    select v = id + 1\n\n"
            "query other:\n    from refunds\n    select v = sale\n\n",
            "union all",
            (
                "from both",
                "inner join sales on sales.id * 2 == both.v",
                "select both.v",
            ),
            "`q2` AS MATERIALIZED",
        ),
        # SQLite would compute a set of a few rows again for each row of another input.
        (
            "query joined:\n    from sales\n    select v = max(id)\n\n"
            "query other:\n    from refunds\n    select v = max(sale)\n\n",
            "union all",
            (
                "from both",
                "inner join sales on both.v == sales.cust",
                PROD,
                "group by prod.id",
                "select b = prod.id, n = count()",
            ),
            "`q2` AS MATERIALIZED",
        ),
        (
            "query joined:\n    from sales\n    select v = cust\n\n"
            "query other:\n    from sales\n    select v = id\n    order by id\n    limit 3\n\n",
            "intersect distinct",
            (
                "from both",
                "inner join sales on both.v == sales.cust",
                PROD,
                "group by prod.id",
                "select b = prod.id, n = count()",
            ),
            "`q2` AS MATERIALIZED",
        ),
    ],
)
def test_a_set_operation_pairs_no_tables_of_other_sizes(
    tmp_path: Path,
    operands: str,
    operation: str,
    reader: tuple[str, ...],
    written: str,
) -> None:
    """SQLite writes a reader into each operand of a UNION ALL, and sorts each one of the others."""
    result = f"{operation} joined, other"
    body = f"query result:\n    {result}\n\n{operands}"
    if reader:
        body = sqlite.shop_body(reader, ()) + f"table both:\n    {result}\n\n{operands}"
    sql = _shop_sql(tmp_path, body)
    assert written in sql, sql
    sqlite.grows_as_the_rows(sql)


def test_a_page_keeps_the_full_order_of_several_groups_per_key(tmp_path: Path) -> None:
    body = sqlite.shop_body(sqlite.CUSTOMER_PAGE, sqlite.GROUPS_BY_CUSTOMER_AND_CODE)
    sqlite.check_customer_page(_shop_sql(tmp_path, body))


@pytest.mark.parametrize(
    ("where", "value", "nullable", "rows"),
    [
        ("note is not None", "note", False, [("b", 2)]),
        ("note is not None or ok", "note", True, [("b", 2), (None, 1)]),
        ("ok", 'coalesce(note, "a")', False, [("a", 1), ("b", 2)]),
        ("ok", 'nullif(note, "x")', True, [("b", 2), (None, 1)]),
        ("ok", 'note if ok else "a"', True, [("b", 2), (None, 1)]),
        ("ok", 'coalesce(note, "a") if ok else "x"', False, [("a", 1), ("b", 2)]),
        ("ok", 'same_value(note, "b")', False, [(0, 1), (1, 2)]),
    ],
)
def test_a_page_uses_the_non_null_facts_of_the_projection_it_reads(
    tmp_path: Path, where: str, value: str, nullable: bool, rows: list[tuple[Any, ...]]
) -> None:
    body = f"""query result:
    from items
    select name, id
    order by name, id
    limit 2

query items:
    from orders
    where {where}
    select ok, name = {value}, id
    order by id
    limit 5
"""
    status, result = emit(tmp_path, body)
    assert status == "VERIFIED", details(result)
    sql = result["sql"]
    earlier, final = sql.rsplit(" ORDER BY ", 1)
    assert "ASC NULLS LAST LIMIT 5" in earlier
    assert final.count("NULLS LAST") == int(nullable)
    assert _groups(sql, [(1, 1, None, 1, 0.0), (2, 2, "b", 1, 0.0)]) == rows


def test_a_page_reads_a_table_with_a_limit_in_the_order_of_the_table(
    tmp_path: Path,
) -> None:
    """SQLite takes the rows as they come only where both orders have the same words."""
    body = """query result:
    from newest
    where amount > 1
    select id, amount
    order by id
    limit 3

table newest:
    from orders
    select id, amount
    order by id
    limit 100
"""
    status, result = emit(tmp_path, body)
    assert status == "VERIFIED", details(result)
    sql = result["sql"]
    assert sql.count(" ASC NULLS LAST LIMIT") == 2, sql
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, amount INTEGER)"
        )
        connection.executemany(
            "INSERT INTO orders VALUES (?, ?)", ((n, n) for n in range(200))
        )
        plan = [step[3] for step in connection.execute(f"EXPLAIN QUERY PLAN {sql}")]
        rows = connection.execute(sql).fetchall()
    assert not any("ORDER BY" in step for step in plan), plan
    assert rows == [(2, 2), (3, 3), (4, 4)]


@pytest.mark.parametrize(
    ("join", "where", "order", "rows"),
    [
        ("inner", "", "1 ASC, 2 ASC", [(1, 1)]),
        ("left", "", "1 ASC, 2 ASC NULLS LAST", [(1, 1), (3, None)]),
        ("right", "", "1 ASC NULLS LAST, 2 ASC", [(1, 1), (None, 2)]),
        ("right", "    where orders.id is not None\n", "1 ASC, 2 ASC", [(1, 1)]),
        (
            "full",
            "",
            "1 ASC NULLS LAST, 2 ASC NULLS LAST",
            [(1, 1), (3, None), (None, 2)],
        ),
    ],
)
def test_a_page_forgets_earlier_join_facts_on_null_extension(
    tmp_path: Path, join: str, where: str, order: str, rows: list[tuple[Any, ...]]
) -> None:
    body = f"""query result:
    from orders
    let other = orders
    inner join other on orders.id == other.id
    {join} join customers on orders.id == customers.id
{where}    select a = orders.id, b = customers.id
    order by a, b
    limit 5
"""
    status, result = emit(
        tmp_path, body, sqlite.joined_contract(), sqlite.JOINED_HEADER
    )
    assert status == "VERIFIED", details(result)
    sql = result["sql"]
    assert sql.endswith(f" ORDER BY {order} LIMIT 5")
    data = [(1, 1, None, 0, 0.0), (3, 1, None, 1, 0.0)]
    assert _groups(sql, data, customers=[1, 2]) == rows


@pytest.mark.parametrize(
    ("select", "order"),
    [
        ("id, amount, note", "`s0`.`id` ASC"),
        # The full order establishes agreement on these outputs without a key.
        ("id, amount", "`s0`.`id` ASC, `s0`.`amount` ASC"),
        # A shorter order could let an index skip a failing row.
        (
            "id, amount, n = coalesce(7 / amount, 0)",
            "`s0`.`id` ASC NULLS LAST, `s0`.`amount` ASC NULLS LAST",
        ),
    ],
)
def test_a_table_page_keeps_its_ties_unless_the_verified_key_suffices(
    tmp_path: Path, select: str, order: str
) -> None:
    body = f"""query result:
    from orders
    select {select}
    order by id, amount
    limit 1
"""
    status, result = emit(tmp_path, body)
    assert status == "VERIFIED", details(result)
    sql = result["sql"]
    assert sql.endswith(f" ORDER BY {order} LIMIT 1")
    if "coalesce" in select:
        with pytest.raises(sqlite3.OperationalError, match="Int division by zero"):
            _groups(sql, [(1, 0, None, 0, 0.0)], indexed="id")


def test_a_page_keeps_a_column_read_only_by_the_order(tmp_path: Path) -> None:
    body = """query result:
    from orders
    select id, note
    order by id, amount
    limit 1
"""
    status, result = emit(tmp_path, body)
    assert status == "VERIFIED", details(result)

    def authorize(action: int, table: str | None, field: str | None, *_: object) -> int:
        if action == sqlite3.SQLITE_READ and (table, field) == ("orders", "amount"):
            return sqlite3.SQLITE_DENY
        return sqlite3.SQLITE_OK

    with closing(sqlite3.connect(":memory:")) as db:
        db.execute(
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, amount INTEGER, note TEXT)"
        )
        db.set_authorizer(authorize)
        with pytest.raises(sqlite3.DatabaseError, match="amount"):
            db.execute(result["sql"])


@pytest.mark.parametrize("direction", ["asc nulls last", "desc nulls first"])
def test_a_page_can_sort_by_a_verified_key_alone(
    tmp_path: Path, direction: str
) -> None:
    # Showing the product requires the key already. Ordering just the two
    # selected values would establish agreement without checking any key.
    page = (
        "from sales",
        TOTALS,
        f"{OF_TOTALS}, c = sales.prod",
        f"order by a {direction}, b",
        "limit 7",
    )
    sql = _shop_sql(tmp_path, sqlite.shop_body(page, ()))
    order = sql.rsplit(" ORDER BY ", 1)[1]
    assert order == f"+`s0`.`id` {direction.upper()} LIMIT 7"
    with closing(sqlite3.connect(":memory:")) as connection:
        sqlite.shop(connection, 300, key=True, indexed=True)
        rows = connection.execute(sql).fetchall()
        full = sql.replace(" LIMIT 7", ", 2 ASC NULLS LAST LIMIT 7")
        assert len(rows) == 7
        assert rows == connection.execute(full).fetchall()


def test_a_page_of_rows_without_a_partner_makes_no_product(tmp_path: Path) -> None:
    """SQLite takes it for tables of this size after `ANALYZE`, and no row ends it by the `limit`."""
    page = ("from sales", PROD, TOTALS, 'where sales.code == "q"', OF_TOTALS)
    sql = _shop_sql(
        tmp_path, sqlite.shop_body((*page, "order by a, b", "limit 50"), ())
    )
    with closing(sqlite3.connect(":memory:")) as connection:
        sqlite.shop(connection, 24_000, key=True, indexed=True)
        connection.execute("UPDATE sales SET cust = -1 - cust, code = 'q' WHERE id % 2")
        connection.execute("ANALYZE")
        ticks = count()
        connection.set_progress_handler(lambda: next(ticks) > 1000, 1000)
        assert connection.execute(sql).fetchall() == []


@pytest.mark.parametrize(
    ("body", "marked", "expected"),
    [
        *sqlite.SORTED_GROUPS,
        # SQLite compares the ways of the sorts for a DISTINCT.
        (
            "query early:\n    from orders\n    select id\n    order by id\n    limit 5\n"
            "\nquery result:\n    from early\n    select distinct id\n"
            "    order by id desc\n    limit 2\n",
            False,
            [(5,), (4,)],
        ),
    ],
)
def test_groups_of_a_sorted_relation_come_in_the_order_of_their_reader(
    tmp_path: Path, body: str, marked: bool, expected: list[tuple[Any, ...]]
) -> None:
    """SQLite 3.53.1 takes the groups in the order of the relation, whichever way that sorts."""
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", document
    sqlite.judge_sorted_groups(document["sql"], marked, expected)


@pytest.mark.parametrize(
    ("body", "marked", "expected"),
    [*sqlite.DISTINCT_NULLS, *sqlite.DISTINCT_NULLS_OF_RELATIONS],
)
def test_a_distinct_in_order_keeps_the_rows_with_none(
    tmp_path: Path,
    body: str,
    marked: tuple[str, ...],
    expected: list[tuple[Any, ...]],
) -> None:
    """SQLite 3.53.1 jumps from value to value of an index and ends where the NULLs begin."""
    source = sqlite.source_entry(fields=sqlite.NULLS_FIELDS)
    source["fields"][1]["representation"]["domain"].update(min="0", max="9")
    document = sqlite.contract(source)
    status, emitted = emit(tmp_path, body, document, sqlite.NULLS_HEADER)
    assert status == "VERIFIED", emitted
    sqlite.judge_distinct(emitted["sql"], marked, expected)


@pytest.mark.parametrize(
    ("body", "filled", "expected"),
    [*sqlite.LISTED_JOINS, *sqlite.LISTED_IN_PROJECTS],
)
def test_an_outer_join_with_a_list_matches_no_none(
    tmp_path: Path, body: str, filled: int, expected: list[tuple[Any, ...]]
) -> None:
    """SQLite 3.53.1 goes on with the list after the row of an order that wants `None`."""
    document = sqlite.contract(*map(sqlite.wanted_source, ("orders", "stock")))
    status, emitted = emit(tmp_path, body, document, sqlite.WANTED_HEADER)
    assert status == "VERIFIED", emitted
    sqlite.judge_listed(emitted["sql"], filled, expected)


@pytest.mark.parametrize("kind", ("right", "full"))
def test_a_constant_of_a_table_behind_an_or_leaves_a_join_its_index(
    tmp_path: Path, kind: str
) -> None:
    document = sqlite.contract(*map(sqlite.wanted_source, ("orders", "stock")))
    body = sqlite.CONSTANT_OUTPUT.replace("{kind}", kind)
    tables, name, query = body.partition("query result")
    header = f"{sqlite.WANTED_HEADER}\n{tables}"
    status, emitted = emit(tmp_path, name + query, document, header)
    assert status == "VERIFIED", emitted
    sqlite.judge_constant_output(emitted["sql"])


@pytest.mark.parametrize("kind", ("right", "full"))
@pytest.mark.parametrize("form", (*sqlite.FORGETFUL, "where by a parameter"))
def test_a_right_or_full_join_behind_an_or_knows_its_partners(
    tmp_path: Path, form: str, kind: str
) -> None:
    """SQLite copies such a test into each branch of the `or`, where it leaves out the partners."""
    if form == "where by a parameter":
        body, expected = sqlite.FORGETFUL["where"]
        body = body.replace("orders.shop is None", "same_value(orders.shop, p)")
        body = body.replace("result:", "result(p: Int | None):")
    else:
        body, expected = sqlite.FORGETFUL[form]
    document = sqlite.contract(*map(sqlite.wanted_source, ("orders", "stock")))
    tables, name, query = body.replace("{kind}", kind).partition("query result")
    header = f"{sqlite.WANTED_HEADER}\n{tables}"
    status, emitted = emit(tmp_path, name + query, document, header)
    assert status == "VERIFIED", emitted
    needed = (form, kind) != ("or with a field that is never None", "full")
    sqlite.judge_forgetful(emitted["sql"], expected, needed)


def _called_sql(tmp_path: Path, body: str) -> str:
    """The SQL of the last query of `body` over the tables of `sqlite.CALLED`."""
    entries = [
        sqlite.source_entry(table, sqlite.CALLED_FIELDS)
        for table in sqlite.CALLED_TABLES
    ]
    if "source days" in body:
        entries.append(sqlite.source_entry("days", (("born", "Date", True),)))
    tables, name, query = body.partition("query result")
    header = f"{sqlite.CALLED_HEADER}\n{tables}"
    status, emitted = emit(tmp_path, name + query, sqlite.contract(*entries), header)
    assert status == "VERIFIED", emitted
    return emitted["sql"]


@pytest.mark.parametrize("case", sqlite.CALLED_IN_PROJECTS)
def test_an_index_on_a_call_over_the_column_of_a_constant_loses_no_row(
    tmp_path: Path, case: str
) -> None:
    """SQLite 3.53.2 writes the constant into the call, and reads that from the index too early."""
    expression, body = sqlite.CALLED_IN_PROJECTS[case]
    given = {"a parameter": ("X",), "a parameter, by a number": (5,)}.get(case, ())
    sqlite.judge_called(_called_sql(tmp_path, body), expression, given)


@pytest.mark.parametrize("case", sqlite.CARRIED_IN_PROJECTS)
def test_a_constant_beside_plain_tests_alone_keeps_its_plain_form(
    tmp_path: Path, case: str
) -> None:
    sql = _called_sql(tmp_path, sqlite.CARRIED_IN_PROJECTS[case])
    assert not sqlite.holds_apart(sql), sql


@pytest.mark.parametrize("case", sqlite.APART_IN_PROJECTS)
def test_a_constant_beside_any_calculation_with_its_column_stands_apart(
    tmp_path: Path, case: str
) -> None:
    sql = _called_sql(tmp_path, sqlite.APART_IN_PROJECTS[case])
    assert sqlite.holds_apart(sql), sql


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
@pytest.mark.parametrize(
    "call", ("shown.price * 2 == orders.price", "shown.price / orders.qty > 1.00")
)
def test_a_constant_beside_a_calculation_of_decimals_stands_apart(
    tmp_path: Path, storage: str, call: str
) -> None:
    header = (
        f"{sqlite.MONEY_HEADER}\ntable shown:\n    from orders\n    select id, price\n"
    )
    body = (
        "query result:\n    from orders\n    cross join shown\n"
        f"    where shown.price == 1.50 and {call}\n"
        "    select a = orders.id, b = shown.id\n"
    )
    status, emitted = emit(tmp_path, body, sqlite.money_contract(storage), header)
    assert status == "VERIFIED", emitted
    assert sqlite.holds_apart(emitted["sql"]), emitted["sql"]


def test_a_constant_beside_a_joined_column_still_finds_the_rows_of_both(
    tmp_path: Path,
) -> None:
    sqlite.judge_carried(_called_sql(tmp_path, sqlite.CARRIED["a join by the column"]))


def test_a_constant_beside_a_joined_day_reaches_two_tables_with_groups(
    tmp_path: Path,
) -> None:
    """The SQL has a `+` before a day of such a table, but no index holds that."""
    sql = _called_sql(
        tmp_path,
        "table firsts:\n    from guests\n    group by born\n    select born, n = count()\n\n"
        "table seconds:\n    from staff\n    group by born\n    select born, n = count()\n\n"
        "query result:\n    from firsts\n    inner join seconds on seconds.born == firsts.born\n"
        '    where firsts.born == "2000-03-05"\n    select a = firsts.n, b = seconds.n\n',
    )
    with closing(sqlite3.connect(":memory:")) as connection:
        sqlite.add_people(connection)
        for table in ("guests", "staff"):
            connection.execute(f"CREATE INDEX {table}_born ON {table} (born)")
        plan = [row[3] for row in connection.execute(f"EXPLAIN QUERY PLAN {sql}")]
    assert sum("(born=?)" in step for step in plan) == 2, plan


@pytest.mark.parametrize("last", ("stock.id in (3,)", "stock.id == 3"))
def test_a_none_after_an_outer_join_with_a_list_stays_one(
    tmp_path: Path, last: str
) -> None:
    """No later query takes the value for a `None` that the `on` had no need of."""
    body = (
        "query result:\n    from joined\n    select first = id, second = amount == wanted\n\n"
        "table joined:\n    from orders\n    left join stock on stock.shop in (1, 2)"
        f" and stock.id == orders.id + 1 and {last}\n"
        "    select distinct id = orders.id, amount = orders.amount,"
        " wanted = orders.wanted, other = stock.id\n"
    )
    document = sqlite.contract(*map(sqlite.wanted_source, ("orders", "stock")))
    status, emitted = emit(tmp_path, body, document, sqlite.WANTED_HEADER)
    assert status == "VERIFIED", emitted
    with closing(sqlite3.connect(":memory:")) as connection:
        for table in ("orders", "stock"):
            connection.execute(
                f"CREATE TABLE {table} (id INTEGER, amount INTEGER, wanted INTEGER, shop INTEGER)"
            )
            connection.executemany(
                f"INSERT INTO {table} VALUES (?, ?, ?, ?)",
                [(1, None, 9, 1), (2, None, None, 2), (3, 4, 4, 2)],
            )
        rows = connection.execute(emitted["sql"]).fetchall()
    assert sorted(rows) == [(1, None), (2, None), (3, 1)], emitted["sql"]


@pytest.mark.parametrize(
    ("body", "expected"),
    (
        (
            "query result:\n    from orders\n    {join}"
            "    select orders.id, x = orders.id not in (orders.low, orders.high)\n",
            [(1, None), (2, 0), (3, None), (4, 1)],
        ),
        (
            "query result(p: Int | None):\n    from orders\n    {join}"
            "    select orders.id, x = orders.id in (2, p)\n",
            [(1, None), (2, 1), (3, None), (4, None)],
        ),
        (
            "query result:\n    from orders\n    {join}"
            "    select orders.id, x = orders.id not in highs\n\n"
            "table highs:\n    from orders\n    select high\n",
            [(1, None), (2, 0), (3, None), (4, None)],
        ),
        (
            "query result(p: Int | None):\n    from orders\n    left join late on "
            "late.order_id == orders.id and late.id not in (9, p) or late.id == orders.amount\n"
            "    select orders.id, x = late.id\n",
            [(1, None), (2, None), (3, None), (4, None)],
        ),
        # The last test of the `on` is one of a constant behind a check.
        (
            "query result:\n    from joined\n    inner join orders on orders.id == joined.id\n"
            "    select joined.id, x = joined.high == orders.amount\n\n"
            "table joined:\n    from orders\n    left join late on 10 / orders.amount >= 0"
            " and late.id in (orders.low, orders.high) and late.order_id < 9 and late.order_id == 3\n"
            "    select orders.id, orders.high\n",
            [(1, None), (2, 0), (3, None), (4, 0)],
        ),
    ),
    ids=("columns", "parameter", "relation", "within an or", "after the on"),
)
def test_a_list_beside_an_outer_join_with_an_or_keeps_its_none(
    tmp_path: Path, body: str, expected: list[tuple[Any, ...]]
) -> None:
    """The value that stands for a `None` in an `on` changes no other test of the statement."""
    join = "left join late on late.order_id == orders.id or late.id == orders.amount\n"
    body = body.replace("{join}", join) + (
        '\ntable late:\n    from visits\n    where kind == "web" or note == "b"\n'
        "    select id, order_id\n"
    )
    orders = (("id", "Int", False), ("amount", "Int", False), ("low", "Int", True))
    orders += (("high", "Int", True),)
    visits = (("id", "Int", False), ("order_id", "Int", True), ("kind", "Text", True))
    visits += (("note", "Text", True),)
    header = "".join(
        f"shape {name.title()}:\n"
        + "".join(f"    {n}: {t}{' | None' * null}\n" for n, t, null in fields)
        + f'\nsource {name}: {name.title()} = sqlite.table("{name}")\n\n'
        for name, fields in (("orders", orders), ("visits", visits))
    )
    document = sqlite.contract(
        sqlite.source_entry("orders", orders), sqlite.source_entry("visits", visits)
    )
    status, emitted = emit(tmp_path, body, document, header)
    assert status == "VERIFIED", emitted
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.executescript(
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, amount INT, low INT, high INT);"
            "CREATE TABLE visits (id INTEGER PRIMARY KEY, order_id INT, kind TEXT, note TEXT);"
            "INSERT INTO orders VALUES (1, 10, 7, NULL), (2, 20, 2, 5), (3, 30, NULL, NULL),"
            " (4, 40, 1, 2);"
            "INSERT INTO visits VALUES (1, 1, 'web', 'a'), (2, 3, 'shop', 'b'),"
            " (3, 4, 'call', 'c'), (4, NULL, 'web', 'd');"
        )
        rows = connection.execute(emitted["sql"], [None] * ("(p:" in body)).fetchall()
    assert sorted(rows) == expected


@pytest.mark.parametrize("kind", ("Text", "Bytes"))
@pytest.mark.parametrize("case", (0, 5), ids=("a list", "an or"))
def test_an_outer_join_with_a_list_matches_an_empty_value_alone(
    tmp_path: Path, case: int, kind: str
) -> None:
    """The value that stands for a `None` equals no value of the type."""
    body, filled, expected = sqlite.LISTED_JOINS[case]
    header = sqlite.WANTED_HEADER.replace("Int | None", f"{kind} | None")
    sources = (sqlite.wanted_source(name, kind) for name in ("orders", "stock"))
    status, emitted = emit(tmp_path, body, sqlite.contract(*sources), header)
    assert status == "VERIFIED", emitted
    sqlite.judge_listed(emitted["sql"], filled, expected, kind)


SMALL = {
    "literal rows": "table few:\n    values(id: Int, cust: Int):\n        3, 3\n        5, 5\n",
    "a limit": "query few:\n    from sales\n    select id, cust\n    order by id\n    limit 3\n",
    "one row": "query few:\n    from sales\n    select id = max(id), cust = max(cust)\n",
    "one key": "query few:\n    from sales\n    where id == 5\n    select id, cust\n",
}


@pytest.mark.parametrize("few", SMALL)
@pytest.mark.parametrize(
    "operation", ("union all", "union distinct", "except distinct", "except all")
)
def test_a_small_operand_leaves_a_set_its_index(
    tmp_path: Path, operation: str, few: str
) -> None:
    """SQLite knows no type of a literal column, and expects as many rows of an EXCEPT as of its
    last SELECT."""
    operands = "query every:\n    from sales\n    select id, cust\n\n" + SMALL[few]
    operands += f"\ntable both:\n    {operation} every, few\n\n"
    operands += (
        "query later:\n    from both\n    where cust > 2\n    select id, cust\n\n"
    )
    for number, reader in enumerate(
        (
            "from sales\n    left join both on both.id == sales.id",
            "from both\n    inner join sales on sales.id == both.id",
            "from sales\n    inner join later on later.id == sales.id",
            "from sales\n    where not any(b.id == sales.id for b in both)",
        )
    ):
        body = f"query result:\n    {reader}\n    select n = count()\n\n{operands}"
        sqlite.grows_as_the_rows(_shop_sql(tmp_path / str(number), body))


@pytest.mark.parametrize(
    "every",
    (
        "table every:\n    union all sales, refunds\n",
        "table every:\n    intersect distinct sales, sales\n",
        "query every:\n    from both\n    where id >= 0\n    select id, cust, prod, code\n\n"
        "table both:\n    union distinct sales, refunds\n",
        "query every:\n    from others\n    where id >= 0\n    select id, cust, prod, code\n\n"
        "table others:\n    except distinct sales, few\n",
    ),
)
def test_a_small_operand_leaves_a_set_of_sources_its_index(
    tmp_path: Path, every: str
) -> None:
    """The last SELECT of an EXCEPT reads the tables below, also those that are operands."""
    body = (
        "query result:\n    from rest\n    inner join sales on sales.id == rest.id\n"
        f"    select n = count()\n\ntable rest:\n    except distinct every, few\n\n{every}\n"
        "table few:\n    values(id: Int, cust: Int, prod: Int, code: Text):\n"
        '        3, 3, 3, "p"\n'
    )
    sqlite.grows_as_the_rows(_shop_sql(tmp_path, body))


GUARDED = {
    "groups": "from sales\n    group by cust\n    select n = max(id), m = count()",
    "rows once": "from sales\n    select distinct n = id, m = id + 1",
    "a window": "from sales\n    select n = id, m = count() window(partition by cust)",
    "a limit": "from sales\n    select n = id, m = id + 1\n    order by id\n    limit 100000",
    "a set": "from pairs\n    select n, m\n\ntable pairs:\n    union distinct pair, pair\n\n"
    "query pair:\n    from sales\n    select n = id, m = id + 1",
}


@pytest.mark.parametrize(
    "both",
    (
        "table both:\n    union all online, shop\n",
        "table both:\n    union distinct online, shop\n",
        "query both:\n    from sales\n    select v = id\n",
    ),
)
@pytest.mark.parametrize(
    "join",
    (
        "inner join t on t.n + 1 == both.v",
        "left join t on t.n + 1 == both.v",
        "inner join t on same_value(both.v, t.n + 1)",
    ),
)
@pytest.mark.parametrize("relation", GUARDED)
def test_a_guard_beside_a_JOIN_leaves_a_column_its_index(
    tmp_path: Path, relation: str, join: str, both: str
) -> None:
    """A SELECT around the column of a table, or of a set that computes it, would hide it."""
    body = (
        f"query result:\n    from both\n    {join}\n    where t.m > 0\n"
        f"    select n = count()\n\nquery t:\n    {GUARDED[relation]}\n\n{both}\n"
        "query online:\n    from sales\n    select v = id + 1\n\n"
        "query shop:\n    from refunds\n    select v = sale\n"
    )
    sqlite.grows_as_the_rows(_shop_sql(tmp_path, body))


@pytest.mark.parametrize(
    "found", ("t.id + 1 == both.v", "same_value(t.id + 1, both.v)")
)
@pytest.mark.parametrize(
    ("other", "guard"),
    (("", "where both.k >= 0"), ("inner join refunds on refunds.id == both.k", "")),
)
@pytest.mark.parametrize("operation", ("union all", "union distinct"))
def test_a_guard_that_reads_a_set_alone_leaves_it_its_index(
    tmp_path: Path, operation: str, other: str, guard: str, found: str
) -> None:
    """It leaves out no single row of `t`, and neither does the test of another JOIN."""
    body = (
        f"query result:\n    let t = sales\n    from both\n    {other}\n"
        f"    inner join t on {found}\n    {guard}\n    select n = count()\n\n"
        f"table both:\n    {operation} online, shop\n\n"
        "query online:\n    from sales\n    select k = id, v = id + 1\n\n"
        "query shop:\n    from refunds\n    select k = id, v = sale\n"
    )
    sqlite.grows_as_the_rows(_shop_sql(tmp_path, body))


def test_a_where_leaves_the_same_value_of_a_left_join_its_index(tmp_path: Path) -> None:
    """SQLite tests it for each row of the first input, before it looks for the others."""
    body = (
        "query result:\n    let t = sales\n    from both\n"
        "    left join t on same_value(both.k + 1, t.id)\n    where both.k >= 0\n"
        "    select n = count(), m = max(t.cust)\n\n"
        "table both:\n    union distinct online, shop\n\n"
        "query online:\n    from sales\n    select k = id\n\n"
        "query shop:\n    from refunds\n    select k = sale\n"
    )
    sqlite.grows_as_the_rows(_shop_sql(tmp_path, body))


def test_a_JOIN_by_a_plain_field_does_not_compute_a_set_first(tmp_path: Path) -> None:
    """A test of two calculations stands beside one that finds a row by its key."""
    calculation = "prod if prod > 3 else 0"
    body = (
        "query result:\n    let own = sales\n    from both\n"
        "    inner join own on both.id == own.id and own.id == 7 and both.v == "
        f"({calculation.replace('prod', 'own.prod')})\n"
        "    select both.id, both.v\n\ntable both:\n    union all online, shop\n\n"
        f"query online:\n    from sales\n    select id, v = {calculation}\n\n"
        "query shop:\n    from refunds\n    select id, v = sale\n"
    )
    sql = _shop_sql(tmp_path, body)
    with closing(sqlite3.connect(":memory:")) as connection:
        sqlite.shop(connection, 6000, key=True, indexed=False)
        ticks = count()
        connection.set_progress_handler(lambda: next(ticks) > 20, 100)
        assert connection.execute(sql).fetchall() == [(7, 77)]


def test_a_JOIN_by_a_field_of_one_value_computes_a_set_first(tmp_path: Path) -> None:
    """An index over `code` alone finds every row of the other input."""
    calculation = "id if id > 3 else 0"
    body = (
        "query result:\n    let own = sales\n    from both\n"
        "    inner join own on both.code == own.code and both.v == "
        f"({calculation.replace('id', 'own.id')})\n"
        "    select both.id, own = own.id\n\ntable both:\n    union all online, shop\n\n"
        f"query online:\n    from sales\n    select id, code, v = {calculation}\n\n"
        "query shop:\n    from refunds\n    select id, code, v = sale\n"
    )
    sqlite.grows_as_the_rows(_shop_sql(tmp_path, body))


@pytest.mark.parametrize(
    ("online", "shop"),
    (
        ("from sales\n    select k = id, v = id if id > 3 else 0", "cust"),
        (
            "let w = sales\n    from sales\n    inner join w on w.id < 3 and w.cust >= 0\n"
            "    select k = w.id, v = sales.id if sales.id > 3 else 0",
            "id",
        ),
    ),
)
def test_a_union_with_repeated_keys_computes_the_set_first(
    tmp_path: Path, online: str, shop: str
) -> None:
    """Only one arm has a key, or a JOIN repeats it for each sale."""
    body = (
        "query result:\n    let z = sales\n    from both\n"
        "    inner join z on both.k == z.cust and both.v == (z.id if z.id > 3 else 0)\n"
        "    select both.k, m = z.id\n\ntable both:\n    union all online, shop\n\n"
        f"query online:\n    {online}\n\nquery shop:\n    from sales\n    select k = {shop}, v = id\n"
    )
    sql = _shop_sql(tmp_path, body)
    steps = []
    for size in (1000, 4000):
        with closing(sqlite3.connect(":memory:")) as connection:
            sqlite.shop(connection, size, key=False, indexed=False)
            connection.execute("UPDATE sales SET cust = id % 3")
            ticks = count()
            connection.set_progress_handler(lambda: next(ticks) < 0, 100)
            assert len(connection.execute(sql).fetchall()) >= size
            steps.append(next(ticks))
    assert steps[1] < 7 * steps[0], (steps, sql)


@pytest.mark.parametrize(
    "test", ("same_value(x.id, facts.k * 2)", "x.id == facts.k * 2")
)
def test_a_plain_guard_in_any_keeps_the_lookup_index(tmp_path: Path, test: str) -> None:
    body = (
        "query result:\n    from facts\n"
        f"    where not any(facts.k > 0 and {test} for x in sales)\n    select k\n\n"
        "table facts:\n    union distinct online, shop\n\n"
        "query online:\n    from sales\n    select k = id\n\n"
        "query shop:\n    from refunds\n    select k = sale\n"
    )
    sql = _shop_sql(tmp_path, body)
    with closing(sqlite3.connect(":memory:")) as connection:
        sqlite.shop(connection, 6000, key=True, indexed=True)
        ticks = count()
        connection.set_progress_handler(lambda: next(ticks) > 2000, 1000)
        assert len(connection.execute(sql).fetchall()) == 3001


def test_each_bool_of_a_chain_of_queries_is_looked_at_once(tmp_path: Path) -> None:
    """Each reads two of the query below, so looking again would double the work 30 times."""
    body = f"query result:\n    from sales\n    {PROD}\n"
    body += "    inner join q30 on q30.cust == sales.cust\n    where q30.k\n"
    body += "    select a = sales.id, b = q30.id\n"
    body += "\nquery q0:\n    from flagged\n"
    body += "    select id, cust, k = newest, j = lately\n"
    for n in range(30):
        body += f"\nquery q{n + 1}:\n    from q{n}\n"
        body += "    select id, cust, k = k and j, j = j and k\n"
    sql = _shop_sql(tmp_path, body)
    assert re.findall(r"(\w+) JOIN", sql) == ["INNER", "CROSS"]


@pytest.mark.parametrize(
    ("clauses", "stored"),
    [
        # Its JOIN could stand between those of the reader.
        (("from refunds", "inner join recent on recent.cust == refunds.cust"), True),
        (("from ranked", "inner join recent on recent.id == ranked.id"), True),
        (("from recent", "where recent.cust == 5"), False),
        # It joins a window, and a test in its reader keeps few rows of another one.
        (
            (
                "from ranked",
                "inner join places on places.id == ranked.id",
                "where ranked.pos == 1",
            ),
            True,
        ),
        (("from sales", "inner join places on places.id == sales.id"), False),
    ],
)
def test_a_relation_that_joins_a_window_is_stored_where_sqlite_would_split_it(
    tmp_path: Path, clauses: tuple[str, ...], stored: bool
) -> None:
    body = "query result:\n" + "".join(f"    {clause}\n" for clause in clauses)
    name = "places" if any("places" in clause for clause in clauses) else "recent"
    sql = _shop_sql(tmp_path, f"{body}    select v = {name}.id\n")
    last = max(int(n) for n in re.findall(r"`q(\d+)` AS", sql))
    assert f"`q{last}` AS {'MATERIALIZED ' * stored}(" in sql
    sqlite.grows_as_the_rows(sql)


def _shop_sql(tmp_path: Path, body: str) -> str:
    entries = [
        sqlite.source_entry(name, tuple((field, kind, False) for field, kind in fields))
        for name, fields in sqlite.SHOP.items()
    ]
    status, document = emit(
        tmp_path,
        body + sqlite.SHOP_QUERIES + PARITY,
        sqlite.contract(*entries),
        sqlite.SHOP_HEADER,
    )
    assert status == "VERIFIED", document
    return document["sql"]


@pytest.mark.parametrize(
    ("kind", "test", "narrow"),
    [
        ("left", "single.id > 1", True),
        ("left", "1 <= single.id <= 4", True),
        ("left", "single.id in (1, 7)", True),
        ("left", "single.id not in (1, 7) and orders.ok", True),
        ("left", "single.note is not None", True),
        ("left", "single.ok", True),
        ("left", "not single.ok", True),
        ("left", "not (single.id > 5)", True),
        ("left", 'single.id < 2 or single.note == "b"', True),
        ("left", "not (single.id < 2 or single.id > 5)", True),
        ("left", "not (single.ok and single.id > 1)", True),
        ("left", "single.id + 1 > 2", True),
        ("left", "0 > -single.id", True),
        ("left", "(single.id > 1) is not None", True),
        ("left", "orders.ok", False),
        ("left", "single.id is None", False),
        ("left", "not (single.id is not None)", False),
        ("left", "not (single.ok and orders.ok)", False),
        ("left", "single.ok or orders.ok", False),
        ("left", "(single.id is None) == orders.ok", False),
        ("left", "same_value(single.id, orders.amount)", False),
        ("right", "counts.n > 0", True),
        ("right", "single.id > 1", False),
        ("full", "single.id > orders.id", True),
        ("full", "single.id > 1", False),
        ("full", "orders.id > 1", False),
    ],
)
@pytest.mark.parametrize("let", (False, True))
def test_a_test_that_no_null_passes_makes_an_outer_join_an_inner_one(
    tmp_path: Path, kind: str, test: str, narrow: bool, let: bool
) -> None:
    """Beside a relation that groups it then stands behind the table. The rows stay."""
    on = "single.id == orders.amount"
    body = f"query result:\n    from orders\n    {COUNTS}\n    {kind} join single on {on}\n"
    body += f"    let kept = {test}\n    where kept\n" if let else f"    where {test}\n"
    body += f"    select i = orders.id, j = single.id, counts.n\n{PAIRED}"
    contract = _ranges(amount=(-9, 9), id=(0, 9))
    status, document = emit(tmp_path, body, contract, KEYED_HEADER)
    assert status == "VERIFIED", document
    head, tail = document["sql"].rsplit(" JOIN ", 1)
    assert head.endswith(" CROSS" if narrow else f" {kind.upper()}"), document["sql"]
    outer = f"{head.rsplit(' ', 1)[0]} {kind.upper()} JOIN {tail}"
    found, authored = (
        sorted(map(repr, _groups(sql, COMPUTED_ROWS)))
        for sql in (document["sql"], outer)
    )
    assert found == authored


@pytest.mark.parametrize(
    ("clauses", "typed"),
    [
        ("    from after\n    inner join orders on orders.id == after.c\n", True),
        (
            "    from orders\n    cross join after\n    where orders.id == after.c\n",
            True,
        ),
        # The second JOIN makes the first one an INNER JOIN, which SQLite reads from either side.
        (
            "    from after\n    left join orders on orders.id == after.c\n"
            "    inner join plain on plain.id == orders.id\n",
            True,
        ),
        ("    from orders\n    inner join after on after.id == orders.id\n", False),
        (
            "    from orders\n    cross join after\n    where orders.id < after.c\n",
            False,
        ),
        ("    from after\n    where after.c == 3\n", False),
        # SQLite finds no rows by a list, but for one of a single constant.
        (
            "    from orders\n    cross join after\n    where after.c in (orders.id)\n",
            False,
        ),
    ],
)
def test_a_computed_field_has_its_type_where_a_row_finds_it(
    tmp_path: Path, clauses: str, typed: bool
) -> None:
    """On either side of the test, and nowhere else."""
    body = f"query result:\n{clauses}    select v = after.c\n{PAIRED}"
    contract = _ranges(amount=(-9, 9), id=(0, 9))
    status, document = emit(tmp_path, body, contract, KEYED_HEADER)
    assert status == "VERIFIED", document
    assert ("CAST(`s0`.`id` + 1 AS INTEGER) AS `c" in document["sql"]) == typed


NEAR = "left join near on near.id == orders.id"
EQUAL = "inner join {0} on {0}.c == orders.id"
SAME = "inner join {0} on same_value({0}.c, orders.id)"


@pytest.mark.parametrize(
    ("joins", "field", "reader", "fences"),
    [
        ((NEAR,), "near.id", SAME, 1),
        ((NEAR, "left join last on last.id == near.id"), "last.id", EQUAL, 1),
        (
            (NEAR, "inner join other on same_value(other.id, near.id)"),
            "other.id",
            EQUAL,
            1,
        ),
        (
            ("cross join one", "inner join near on near.id == one.id"),
            "near.id",
            EQUAL,
            1,
        ),
        # The second JOIN makes the first one an INNER JOIN.
        (
            (NEAR,),
            "near.id",
            f"{SAME.replace('inner', 'left')}\n    inner join other on other.id == {{0}}.a",
            1,
        ),
        # SQLite takes a relation that groups for a small one.
        (
            (
                "inner join groups on groups.id == orders.id",
                "inner join more on more.id == orders.id",
            ),
            "more.id",
            EQUAL,
            1,
        ),
        (
            ("inner join groups on groups.id == orders.amount",),
            "orders.id",
            f"inner join more on more.id == orders.id\n    {EQUAL}",
            1,
        ),
        # So it is with one that it computes by itself, but only beside one that groups.
        (
            ("inner join first on first.id == orders.amount",),
            "orders.id",
            f"inner join more on more.id == orders.id\n    {EQUAL}",
            1,
        ),
        (("inner join first on first.id == orders.amount",), "orders.id", EQUAL, 0),
        # Behind a relation that groups, SQLite reads what follows a LEFT JOIN after `orders`.
        (
            (NEAR, "left join other on other.id == orders.id"),
            "other.id",
            f"inner join more on more.id == orders.id\n    {EQUAL}",
            1,
        ),
        (
            (NEAR,),
            "near.id",
            f"inner join more on more.id == orders.id\n    {EQUAL}",
            0,
        ),
        # SQLite finds no rows of `orders` by an expression over them.
        (
            ("inner join other on other.id == orders.id + 1",),
            "other.id",
            f"{EQUAL} + 1",
            1,
        ),
        # An `on` of a computed and a plain field is a CROSS JOIN. `both` is computed once too.
        (
            ("inner join both on both.n == orders.id and both.ok == orders.ok",),
            "both.id",
            EQUAL,
            2,
        ),
        # So it is with a RIGHT JOIN whose NULL rows a test leaves out.
        (
            (
                "right join both on both.n == orders.id and both.ok == orders.ok",
                "where orders.id > 0",
            ),
            "both.id",
            EQUAL,
            2,
        ),
        # SQLite looks at the first LEFT JOIN again after it takes the second relation in.
        ((NEAR, "left join other on other.id == near.id"), "other.id", EQUAL, 0),
        # An `==` leaves out the rows that the LEFT JOIN fills with NULL.
        ((NEAR,), "near.id", EQUAL, 0),
        ((NEAR, "left join other on other.id == orders.id"), "other.id", EQUAL, 0),
        ((NEAR, "inner join other on other.id == near.id"), "other.id", SAME, 0),
        # The rows of `orders` find those of the others.
        ((NEAR,), "orders.id", SAME, 0),
        ((NEAR,), "near.id", f"{SAME} and {{0}}.a == orders.id", 0),
        (("inner join near on near.id == orders.id",), "near.id", SAME, 0),
        # SQLite does not take these in.
        ((NEAR,), "near.id", SAME.replace("inner", "left"), 0),
        ((NEAR, "full join other on other.id == near.id"), "near.id", SAME, 0),
    ],
)
@pytest.mark.parametrize("name", ["wide", "passed"])
def test_sqlite_does_not_pair_the_rows_before_a_left_join(
    tmp_path: Path,
    joins: tuple[str, ...],
    field: str,
    reader: str,
    fences: int,
    name: str,
) -> None:
    """A reader finds the rows of the relation by a field that a JOIN in it adds."""
    body = f"query result:\n    from orders\n    {reader.format(name)}\n"
    body += (
        f"    select:\n        i = orders.id\n        v = {name}.next\n    order by i\n"
    )
    body += "\nquery wide:\n    let last = orders\n    from orders\n"
    body += "".join(f"    {join}\n" for join in joins)
    body += f"    select:\n        a = orders.id\n        c = {field}\n"
    body += "        next = orders.id + 1\n"
    body += "\nquery passed:\n    from wide\n    select:\n        a\n        c\n"
    body += "        next = a + 2\n"
    for other, clause in {
        "near": "    select id\n",
        "other": "    select id\n",
        "one": "    where id == 1\n    select id\n",
        "groups": "    group by amount\n    select id = amount, n = count()\n",
        "more": "    group by id\n    select id, n = count()\n",
        "both": "    select id, ok, n = id + 0\n",
        "first": "    select distinct id\n",
    }.items():
        body += f"\nquery {other}:\n    from orders\n{clause}"
    status, document = emit(
        tmp_path, body, _ranges(amount=(-9, 9), id=(0, 9)), KEYED_HEADER
    )
    assert status == "VERIFIED", document
    sql = document["sql"]
    assert sql.count("AS MATERIALIZED (") == fences
    taken = sql.replace("AS MATERIALIZED (", "AS (")
    many = [(n, n, "a", n % 2, 0.5) for n in range(400)]

    def pairs(sql: str) -> bool:
        plans = [
            _groups(f"EXPLAIN QUERY PLAN {sql}", many, indexed=indexed)
            for indexed in (None, "id", "amount")
        ]
        return any(
            sum(not parent and step.startswith("SCAN ") for _, parent, _, step in plan)
            > 1
            for plan in plans
        )

    assert (pairs(sql), pairs(taken)) == (False, fences > 0)
    for rows in (COMPUTED_ROWS, many):
        assert sorted(_groups(sql, rows)) == sorted(_groups(taken, rows))


@pytest.mark.parametrize("name", tuple(DEFINITIONS))
def test_a_definition_that_does_not_fold_is_one_relation(
    tmp_path: Path, name: str
) -> None:
    """Written before its reader, wherever it stands in the file."""
    below, reader, sql, rows = DEFINITIONS[name]
    contract = _ranges(amount=(-9, 9), id=(0, 9))
    document: dict[str, Any] = {}
    for order, body in enumerate((f"{below}\n{reader}", f"{reader}\n{below}")):
        status, document = emit(tmp_path / str(order), body, contract, KEYED_HEADER)
        assert (status, document.get("sql")) == ("VERIFIED", sql), document
    ranges = document["ranges"]
    assert [r["start"] for r in ranges] == [0] + [r["end"] for r in ranges[:-1]]
    assert ranges[-1]["end"] == len(sql.encode("utf-8"))
    # 5 is no 5.0 here.
    assert sorted(map(repr, _groups(sql, COMPUTED_ROWS))) == sorted(map(repr, rows))


@pytest.mark.parametrize(
    ("reader", "expected"),
    [
        ("    from totals\n    select level\n", [(2,)]),
        ("    from totals\n    select t = sum(level), c = count()\n", [(2, 1)]),
        ('    from totals\n    select o = level + 1, word = "a"\n', [(3, "a")]),
        (
            "    from totals\n    left join orders on orders.id == totals.level\n"
            "    select level = totals.level\n",
            [(2,)],
        ),
        (
            "    let only:\n        from totals\n        select level\n"
            "    from only\n    where level in only\n    select n = count()\n",
            [(1,)],
        ),
    ],
)
def test_a_constant_beside_an_aggregate_of_all_rows_is_read_from_one_row(
    tmp_path: Path, reader: str, expected: list[tuple[Any, ...]]
) -> None:
    """Also where nothing reads the aggregate, and over a table without rows."""
    totals = "query totals:\n    from orders\n    select:\n        level = 2\n"
    totals += '        name = "all"\n        most = max(amount) is not None\n'
    body = f"{totals}\nquery result:\n{reader}"
    status, document = emit(tmp_path, body, sqlite.contract(), KEYED_HEADER)
    assert status == "VERIFIED", document
    for rows in (COMPUTED_ROWS, []):
        assert _groups(document["sql"], rows) == expected


@pytest.mark.parametrize(
    ("below", "one"),
    [
        ("    where id == 1\n    select note\n", False),
        ("    select note\n    order by id\n    limit 2\n", False),
        ("    group by note\n    select:\n        note\n        n = count()\n", False),
        ("    select note\n    order by id\n    limit 1\n", True),
        (
            '    where id == 1\n    select note = string_agg(note, ",", order by id)\n',
            True,
        ),
    ],
)
def test_a_scalar_read_needs_a_query_of_at_most_one_row(
    tmp_path: Path, below: str, one: bool
) -> None:
    """SQLite takes the first of several rows, where the other targets fail."""
    read = "scalar some.note"
    body = (
        f"query some:\n    from orders\n{below}\n"
        f"query result:\n    from orders\n    where note == {read}\n"
        f"    select:\n        id\n        word = {read}\n    order by word, id desc\n"
    )
    status, document = emit(tmp_path, body, sqlite.contract())
    if one:
        assert status == "VERIFIED", document
        assert " ORDER BY 2 COLLATE BINARY " in document["sql"]
        assert _groups(document["sql"], COMPUTED_ROWS) == [(2, "a"), (1, "a")]
        return
    assert details(document) == [("PIE-B1003", "expression_not_admitted")]
    (blocker,) = document["blockers"]
    lines = (sqlite.HEADER + "\n" + body).splitlines()
    line = next(n for n, text in enumerate(lines) if read in text)
    place = blocker["location"]["line"], blocker["location"]["column"]
    assert place == (line + 1, lines[line].index(read) + 1)
    way = (
        "aggregate it without group by or give it an order by a unique key and limit 1"
    )
    assert way in blocker["suggestion"]


def test_a_scalar_alone_in_a_list_is_none_where_its_query_has_no_row(
    tmp_path: Path,
) -> None:
    """SQLite would read the rows of the subquery, and pass each `id` for want of one."""
    body = (
        "query some:\n    from orders\n    where id == 99\n    select id, amount\n"
        "    order by id\n    limit 1\n\n"
        "query result:\n    from orders\n    where id not in (scalar some.amount,)\n"
        "    select id\n"
    )
    status, document = emit(tmp_path, body, sqlite.contract())
    assert status == "VERIFIED", document
    assert _groups(document["sql"], COMPUTED_ROWS) == []


def test_in_reads_a_join_of_one_column(tmp_path: Path) -> None:
    """Check does not know how many columns a JOIN returns."""
    for number, selected in enumerate(("customers.name", "customers.name, orders.id")):
        body = (
            "query known:\n    from orders\n"
            "    inner join customers on customers.id == orders.id\n"
            f"    select {selected}\n\n"
            "query result:\n    from orders\n    where note in known\n    select id\n"
        )
        status, document = emit(
            tmp_path / str(number), body, sqlite.joined_contract(), sqlite.JOINED_HEADER
        )
        if number:
            # `check` knows the columns of the JOIN, and refuses two of them.
            codes = [item["code"] for item in document["diagnostics"]]
            assert (status, codes) == ("BLOCKED", ["PIE-S2105"])
        else:
            assert status == "VERIFIED", document


def test_a_query_with_a_limit_gives_both_of_its_reads_one_choice(
    tmp_path: Path,
) -> None:
    """SQLite computes a relation that two inputs read once, and its order leaves it no choice."""
    body = (
        "query some:\n    from orders\n    select:\n        id\n        note\n"
        "    order by ok, id desc\n    limit 3\n\n"
        "query result:\n    let other = some\n    from some\n    cross join other\n"
        "    where not any(s.note == some.note and s.id != some.id for s in some)\n"
        "    select:\n        some.id\n        again = other.id\n"
    )
    status, document = emit(tmp_path, body, sqlite.contract())
    assert status == "VERIFIED", document
    sql = document["sql"]
    assert sql.startswith("WITH `q0` AS MATERIALIZED (")
    picks = set()
    for step in (1, -1):
        with closing(sqlite3.connect(":memory:")) as connection:
            connection.execute("CREATE TABLE orders (id, note, ok)")
            connection.executemany(
                "INSERT INTO orders VALUES (?, ?, ?)",
                [(n, chr(96 + n), n != 5) for n in range(1, 7)][::step],
            )
            plan = connection.execute(f"EXPLAIN QUERY PLAN {sql}").fetchall()
            assert [detail for *_, detail in plan].count("MATERIALIZE q0") == 1
            rows = connection.execute(sql).fetchall()
        chosen = {row[0] for row in rows}
        assert sorted(rows) == sorted(product(chosen, chosen))
        picks.add(frozenset(chosen))
    assert picks == {frozenset({4, 5, 6})}


@pytest.mark.parametrize(
    ("totals", "after", "once"),
    [
        ("sum(v)", "", False),
        ("sum(v), m = sum(v * price)", "", True),
        ("sum(v), m = sum(v * price)", "    having n > 0.0\n", True),
        # SQLite would find the rows of a key in an index.
        ("sum(v), m = sum(v * price)", "    having amount > 0 and n > 0.0\n", False),
        ("sum(v), m = sum(v * price)", "    order by amount\n    limit 1\n", False),
        ("sum(v), m = sum(v * price)", "    order by n, amount\n    limit 1\n", True),
    ],
)
def test_a_checked_value_that_totals_repeat_is_computed_once(
    tmp_path: Path, totals: str, after: str, once: bool
) -> None:
    """SQLite writes `v` into each place of a total and its check, which takes up to three times
    as long as one relation of its values."""
    body = (
        "query result:\n    from orders\n    let v = price * (1.0 - price)\n"
        f"    group by amount\n    select amount, n = {totals}\n{after}"
    )
    status, document = emit(tmp_path, body, sqlite.contract())
    assert status == "VERIFIED", details(document)
    sql = document["sql"]
    assert sql.startswith("WITH `q0` AS MATERIALIZED (" if once else "WITH `q0` AS (")
    rows = [(n, n % 3, None, 1, n / 16) for n in range(9)]
    assert _groups(sql, rows) == _groups(sql.replace(" MATERIALIZED", ""), rows) != []


@pytest.mark.parametrize(("joins", "once"), [(5, True), (6, False)])
def test_a_relation_of_many_tables_keeps_the_order_of_its_joins(
    tmp_path: Path, joins: int, once: bool
) -> None:
    """Alone, SQLite can join seven tables in an order that takes much longer."""
    body = "query result:\n    from orders\n"
    for n in range(joins):
        body += (
            f"    let c{n} = customers\n    inner join c{n} on c{n}.id == orders.id\n"
        )
    body += (
        "    let v = price * (1.0 - price)\n    group by amount\n"
        "    select amount, n = sum(v), m = sum(v * price)\n"
    )
    status, document = emit(
        tmp_path, body, sqlite.joined_contract(), sqlite.JOINED_HEADER
    )
    assert status == "VERIFIED", details(document)
    assert ("AS MATERIALIZED" in document["sql"]) is once


@pytest.mark.parametrize(
    ("where", "once"), [("amount > 1", False), ("amount > 1 and v > 0.0", True)]
)
def test_only_a_test_of_a_checked_value_keeps_a_relation_apart(
    tmp_path: Path, where: str, once: bool
) -> None:
    """SQLite computes an output only for the rows that pass the tests of both queries."""
    body = (
        "query some:\n    from orders\n    where ok\n    select amount, v = 1.0 / price\n\n"
        f"query result:\n    from some\n    where {where}\n    select amount, v\n"
    )
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    assert ("AS MATERIALIZED" in document["sql"]) is once
    rows = [(1, 2, None, 1, 0.5), (2, 2, None, 0, 0.0), (3, 1, None, 1, 4.0)]
    for indexed in (None, "amount", "amount, price"):
        assert _groups(document["sql"], rows, indexed=indexed) == [(2, 2.0)]


def _outputs(value: str) -> str:
    return "".join(f"        x{i} = {value}\n".replace("{i}", str(i)) for i in range(8))


def _ratios(source: str, name: str) -> str:
    """Four queries over `source`, each of which divides the value of the one before by `name`."""
    queries, value = [], "1.0"
    for n in range(4):
        queries.append(
            f"query r{n}:\n    from {source}\n    select:\n        amount\n        {name}\n"
            f"        v{n} = {value} / {name}\n\n"
        )
        source, value = f"r{n}", f"v{n}"
    return "".join(queries)


CHECKED = (
    "query checked:\n    from orders\n    select amount, price, v = 1.0 / price\n\n"
)
KNOWN = (
    "query known:\n    from orders\n    where price > 0.3\n    group by amount\n"
    "    select amount, n = count()\n\n"
)
KNOWN_TEST = "any(k.amount == orders.id for k in known)"


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            f"{CHECKED}query result:\n    from checked\n    group by amount\n"
            "    select:\n        amount\n"
            + _outputs("sum(v if price > {i}.0 else None)"),
            [(1, 2.0, *[0.0] * 7), (2, *[0.25] * 4, *[0.0] * 4)],
        ),
        (
            f"{CHECKED}query result:\n    from checked\n    select distinct:\n"
            "        amount\n" + _outputs("v * v > {i}.0 if price > 0.0 else None"),
            [(1, *[None] * 8), (1, *[1] * 4, *[0] * 4), (2, 1, *[0] * 7)],
        ),
        # SQLite may write a value with a guarded check into its reader up to a higher size.
        (
            f"{_ratios('orders', 'price')}query result:\n    from r3\n    group by amount\n"
            "    select amount, x = sum(v3 if price > 0.0 else None)\n",
            [(1, 16.0), (2, 0.00390625)],
        ),
        # The rows that a `where` keeps have a relation of their own beside such a test.
        (
            f"{KNOWN}query checked:\n    from orders\n    select:\n        amount\n"
            f"        price\n        v = 1.0 / price\n        t = {KNOWN_TEST}\n\n"
            "query result:\n    from checked\n    where price > 0.0\n    group by amount\n"
            "    select amount, x = sum(v), n = sum(1 for c in group if c.t)\n",
            [(1, 2.0, 1), (2, 0.25, 0)],
        ),
    ],
)
def test_totals_never_run_the_check_of_a_value_that_they_guard(
    tmp_path: Path, body: str, expected: list[tuple[Any, ...]]
) -> None:
    """A relation computed once runs its checks for every row, 1.0 / 0.0 here."""
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    rows = [(1, 1, None, 1, 0.0), (2, 1, None, 1, 0.5), (3, 2, None, 1, 4.0)]
    found = _groups(document["sql"], rows)
    assert sorted(found, key=str) == sorted(expected, key=str)


RANKED = "rank() window(order by amount)"


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            f"    select:\n        id\n        v = {KNOWN_TEST}\n        w = {RANKED}\n",
            [(1, 0, 3), (2, 0, 1), (3, 1, 4), (4, 0, 5), (5, 0, 5), (6, 0, 2)],
        ),
        (
            f"    let v = {KNOWN_TEST}\n    select id, v\n    qualify {RANKED} <= 4\n",
            [(1, 0), (2, 0), (3, 1), (6, 0)],
        ),
        (
            f"    let v = {KNOWN_TEST}\n    select:\n        id\n"
            "        w = row_number() window(order by id)\n    order by v desc, id\n"
            "    limit 3\n",
            [(1, 1), (2, 2), (3, 3)],
        ),
        (
            f"    select ok, v = {KNOWN_TEST}\n\nquery result:\n    from some\n"
            "    group by ok\n    select ok, n = sum(1 for s in group if s.v)\n",
            [(0, 0), (1, 1)],
        ),
        (
            f"    select ok, amount, v = {KNOWN_TEST}\n\nquery result:\n    from some\n"
            "    where amount < 7\n    group by ok\n"
            "    select ok, n = sum(1 for s in group if s.v), rows = count()\n",
            [(0, 0, 2), (1, 1, 2)],
        ),
        (
            f"    select id, ok, v = {KNOWN_TEST}\n\nquery result:\n    from some\n"
            "    inner join orders on orders.id == some.id\n    group by orders.ok\n"
            "    select orders.ok, n = max(orders.amount if some.v else None)\n",
            [(0, None), (1, 5)],
        ),
        (
            f"    select ok, v = {KNOWN_TEST}\n\nquery result:\n    from some\n"
            "    group by ok\n    select ok, n = sum(1 for s in group if s.v)\n"
            "    order by ok\n    limit 1\n",
            [(0, 0)],
        ),
        (
            f"    select ok, amount, v = {KNOWN_TEST}\n\nquery small:\n    from some\n"
            "    where amount < 7\n    select ok, w = not v\n\n"
            "query result:\n    from small\n    group by ok\n"
            "    select ok, n = sum(1 for s in group if s.w)\n",
            [(0, 2), (1, 1)],
        ),
        (
            f"    select ok, amount, v = {KNOWN_TEST}\n\nquery small:\n    from some\n"
            "    where amount < 7\n    select ok, v\n\n"
            "query result:\n    from small\n    group by ok\n"
            "    select ok, n = sum(1 for s in group if s.v)\n",
            [(0, 0), (1, 1)],
        ),
        (
            f"    select id, v = {KNOWN_TEST}\n\nquery small:\n    from some\n"
            "    inner join orders on orders.id == some.id\n"
            "    select orders.ok, orders.amount, some.v\n\n"
            "query result:\n    from small\n    group by ok\n"
            "    select ok, n = max(amount if v else None)\n",
            [(0, None), (1, 5)],
        ),
    ],
)
def test_a_test_of_a_query_finds_its_rows_by_an_index_beside_windows_and_totals(
    tmp_path: Path, body: str, expected: list[tuple[Any, ...]]
) -> None:
    """SQLite builds the index of a computed relation while it reads the rows of a SELECT, and none
    for what it computes after a window or inside a total."""
    name = "some" if "query result" in body else "result"
    body = f"{KNOWN}query {name}:\n    from orders\n{body}"
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    sql = document["sql"]
    assert sorted(_groups(sql, COMPUTED_ROWS)) == expected
    plan = [row[3] for row in _groups(f"EXPLAIN QUERY PLAN {sql}", COMPUTED_ROWS)]
    assert any("USING AUTOMATIC" in step and "(c0=?)" in step for step in plan), plan


@pytest.mark.parametrize(
    "test",
    (
        "id in ids",
        "id == scalar top.id",
        "exists ids",
        "any(i.id < orders.id for i in ids)",
    ),
)
def test_totals_store_no_relation_for_a_subquery_without_an_index(
    tmp_path: Path, test: str
) -> None:
    """SQLite runs a subquery that reads nothing of the row once, and reads all rows of `<`."""
    status, document = emit(
        tmp_path,
        "query ids:\n    from orders\n    where ok\n    select distinct id\n\n"
        "query top:\n    from orders\n    select id = max(id)\n\n"
        f"query some:\n    from orders\n    select amount, v = {test}\n\n"
        "query result:\n    from some\n    group by amount\n"
        "    select amount, n = sum(1 for s in group if s.v)\n",
    )
    assert status == "VERIFIED", details(document)
    assert "`q1` AS (SELECT `s0`.`amount`" in document["sql"], document["sql"]


def _chain(length: int, first: str, step: str) -> str:
    """`result` over `length` queries, each over the one before it."""
    body = f"query result:\n    from q{length - 1}\n    select v\n"
    body += f"\nquery q0:\n    from orders\n{first}"
    return body + "".join(
        f"\nquery q{i}:\n    from q{i - 1}\n{step}".replace("{n}", str(-i))
        for i in range(1, length)
    )


TEXT = '    select v = coalesce(note, "")\n'
FIVE = "    order by v\n    limit 5\n"
COUNTED = (
    "    let w = v + 1\n    where w > 0\n    group by w\n"
    "    select:\n        v = w\n        n = count()\n"
)


@pytest.mark.parametrize(
    ("length", "first", "step", "values"),
    [
        (40, "    select v = amount\n", "v + v", (2**39, 0)),
        (40, TEXT, 'lpad(v, 9, "x")', ("xxxxxxxxa", "x" * 9)),
        (40, "    select v = note\n", 'replace("abc", "", v)', ("abc", None)),
        (40, "    select v = note\n", 'replace(v, "", v)', ("a", None)),
        (400, "    select v = amount\n", "-(abs(v) + 1)", (-400, -399)),
        (300, "    select v = amount\n", "v + 1\n    where v != {n}", (300, 299)),
    ],
)
def test_a_chain_grows_only_with_its_length(
    tmp_path: Path, length: int, first: str, step: str, values: tuple[Any, ...]
) -> None:
    """SQLite writes a column into each place that reads it, 2**39 of them here, and the test of a
    relation beside its reader's, so the statement has some relations computed once."""
    value, _, test = step.partition("\n")
    body = _chain(length, first, f"{test}\n    select v = {value}\n".lstrip("\n"))
    status, document = emit(tmp_path, body, _ranges(amount=(0, 1)))
    assert status == "VERIFIED", details(document)
    sql = document["sql"]
    assert "AS MATERIALIZED (" in sql and len(sql) < 200 * length
    rows = [(1, 1, "a", 1, 0.0), (2, 0, None, 1, 0.0)]
    assert _groups(sql, rows) == [(value,) for value in values]


def test_chained_tests_prepare_in_little_memory(tmp_path: Path) -> None:
    """SQLite multiplies `(a and b) or (a and c)` out of a WHERE, more than 3 GB for these lets."""
    lets = "    let v0 = amount > 1\n" + "".join(
        f"    let v{i} = (v{i - 1} and id == {i}) or (v{i - 1} and amount == {i})\n"
        for i in range(1, 8)
    )
    body = f"query result:\n    from orders\n{lets}    where v7\n    select id\n"
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    table = "orders (id, amount, note, ok, price)"
    assert sqlite.rows_in_little_memory(document["sql"], table) == "[]\n"


def test_the_tests_of_joined_chains_stay_inside_the_depth_of_sqlite(
    tmp_path: Path,
) -> None:
    """SQLite joins the tests of the relations that it takes in by ANDs, one level for each, and
    refuses 1,000 levels."""
    step = "    where w != {n}\n    select w, v = v + 1\n"
    chain = _chain(335, "    select w = id, v = amount\n", step).split("\n\n", 1)[1]
    body = "query result:\n    from a334\n"
    for name in "bc":
        body += f"    inner join {name}334 on {name}334.w == a334.w\n"
    body += "    select v = c334.v\n"
    for name in "abc":
        body += "\n" + re.sub(r"\bq(?=\d)", name, chain)
    status, document = emit(tmp_path, body, _ranges(amount=(0, 1)))
    assert status == "VERIFIED", details(document)
    assert document["sql"].count("AS MATERIALIZED (") == 3
    assert _groups(document["sql"], [(1, 1, None, 1, 0.0)]) == [(335,)]


@pytest.mark.parametrize(
    ("length", "first", "step", "admitted"),
    [
        (499, f"    select v = amount\n{FIVE}", f"    select v\n{FIVE}", True),
        (500, f"    select v = amount\n{FIVE}", f"    select v\n{FIVE}", False),
        # Each query is one relation for its `let` and one for its groups.
        (250, "    select v = amount\n", COUNTED, True),
        (251, "    select v = amount\n", COUNTED, False),
    ],
)
def test_a_chain_of_relations_counts_as_depth(
    tmp_path: Path, length: int, first: str, step: str, admitted: bool
) -> None:
    body = _chain(length, first, step)
    status, document = emit(tmp_path, body, _ranges(amount=(0, 9)))
    if admitted:
        assert status == "VERIFIED", details(document)
        rows = [(i, i % 5, None, 1, 0.0) for i in range(9)]
        assert len(_groups(document["sql"], rows)) == 5
    else:
        assert details(document) == [
            ("PIE-B1007", "generated_structure_limit_exceeded")
        ]


def _windows(queries: int, levels: int, more: str = "", each: int = 1) -> str:
    """`queries` queries, each with a key of `levels` levels over the one before, and `each`
    windows with frames of their own."""
    body, source, value, key = [], "orders", "amount", "id"
    for n in range(queries):
        name = "result" if n == queries - 1 else f"q{n}"
        body.append(
            f"query {name}:\n    from {source}\n    let w = {value}{' + 1' * levels}\n"
            f"{more}    select:\n        v = w\n"
            f"        r = rank() window(partition by {key} order by w)\n"
        )
        body[-1] += "".join(
            f"        s{i} = count({key}) window(partition by w order by {key}"
            f" rows between {i} preceding and current row)\n"
            for i in range(1, each)
        )
        source, value, key = name, "v", "r"
    return "\n".join(body)


def _chained(queries: int, test: str, window: str) -> str:
    """`queries` queries, each with `test` and `window` over the window of the one before."""
    body = ""
    for n in range(queries):
        body += (
            f"query {'result' if n == queries - 1 else f'q{n}'}:\n"
            f"    from {f'q{n - 1}' if n else 'orders'}\n{test}    select:\n"
            "        id\n        amount\n        price\n"
            f"        r = {window} window(order by {'r' if n else 'ok'}, id)\n\n"
        ).replace("{r}", "r" if n else "amount")
    return body


PARTITIONED = _chained(240, "    where {r} > -9\n", "count()").replace(
    "order by", "partition by"
)


def _kept(levels: int) -> str:
    """A test that SQLite copies through a `qualify` into the window before it."""
    value = f"amount{' + 1' * levels}"
    return (
        "query first:\n    from orders\n    select:\n        id\n        amount\n"
        "        r = lag(amount) window(partition by amount order by id)\n"
        "    qualify r < 99 or r is None\n\n"
        f"query result:\n    from first\n    where {value} > -5\n    select:\n"
        f"        id\n        v = {value}\n"
        "        s = rank() window(partition by amount order by r)\n"
    )


def _deep_key(levels: int) -> str:
    """A window with a deep key that the `order by` reads again, beside another window."""
    deep = "amount" + " + 1" * levels
    return (
        "query first:\n    from orders\n    select:\n        id\n        ok\n"
        "        amount\n        m = min(amount) window(partition by ok order by id)\n\n"
        f"query result:\n    from first\n    let w = {deep}\n    where amount > -9\n"
        "    select:\n        id\n"
        "        r = row_number() window(partition by ok order by w, id)\n"
        f"        y = {deep}\n        n = count() window(partition by ok)\n"
        "    order by r, id\n"
    )


RANKED_SUM = (
    "query first:\n    from orders\n    select id, amount\n"
    "    qualify row_number() window(partition by amount order by id) < 9\n\n"
    f"query result:\n    from first\n    let w = amount{' + 1' * 488}\n"
    "    select id, r = rank() window(partition by w order by id)\n"
)


@pytest.mark.parametrize(
    ("body", "admitted"),
    [
        # SQLite computes a window again for an `order by` that reads it.
        (RANKED_SUM, True),
        (f"{RANKED_SUM}    order by r, id\n", False),
        # That one stands inside the others.
        (_deep_key(320), True),
        (_deep_key(335), False),
        (_windows(4, 137), True),
        (_windows(4, 142), False),
        (_windows(20, 22), True),
        (_windows(20, 24), False),
        # A test of the rows counts with the keys, with each check that its SQL writes.
        (_chained(240, "    where amount > -9\n", "rank()"), True),
        (_chained(108, "    where price / price < 9.0\n", "rank()"), True),
        (_chained(110, "    where price / price < 9.0\n", "rank()"), False),
        # The argument of a window counts twice.
        (_chained(196, "", "lag(amount)"), True),
        (_chained(200, "", "lag(amount)"), False),
        # A split sum reads the halves of its argument.
        (_chained(80, "", "sum(id)"), True),
        (_chained(85, "", "sum(id)"), False),
        # The zero of a `Float` adds a level, and so does its sign.
        (_chained(164, "", "max(price)"), True),
        (_chained(166, "", "max(price)"), False),
        (_chained(196, "    where price > -9.0\n", "rank()"), True),
        (_chained(202, "    where price > -9.0\n", "rank()"), False),
        # SQLite copies no test of a window below it.
        (PARTITIONED, True),
        (_kept(320), True),
        (_kept(326), False),
        # A relation that SQLite takes in adds no level.
        (_windows(4, 155, "    where w > -5\n"), True),
        (_windows(1, 300, each=3), True),
        (_windows(1, 300, each=4), False),
        # The windows of one text are computed together.
        (
            _windows(1, 300).replace("rank", "dense_rank")
            + "        d = rank() window(partition by id order by w)\n",
            True,
        ),
    ],
)
def test_the_windows_of_a_statement_share_its_levels(
    tmp_path: Path, body: str, admitted: bool
) -> None:
    """SQLite writes a SELECT with a window as two and adds the levels of the SELECTs around it to
    those of its keys. It refuses 1,000 levels."""
    status, document = emit(tmp_path, body, _ranges(amount=(0, 9)))
    if admitted:
        assert status == "VERIFIED", details(document)
        assert len(_groups(document["sql"], COMPUTED_ROWS[:3])) == 3
    else:
        assert details(document) == [
            ("PIE-B1007", "generated_structure_limit_exceeded")
        ]


@pytest.mark.parametrize(("tests", "admitted"), [(29, True), (30, False)])
def test_any_tests_inside_one_another_add_up_their_levels(
    tmp_path: Path, tests: int, admitted: bool
) -> None:
    """SQLite counts those of each on top of the levels around it."""
    test = f"o{tests}.id == o{tests - 1}.id"
    for n in range(tests - 1, 0, -1):
        around = f"o{n - 1}" if n > 1 else "orders"
        test = f"o{n}.id == {around}.id and any({test} for o{n + 1} in orders)"
    body = f"query result:\n    from orders\n    where any({test} for o1 in orders)\n"
    status, document = emit(tmp_path, f"{body}    select v = orders.id\n")
    if admitted:
        assert status == "VERIFIED", details(document)
        assert len(_groups(document["sql"], COMPUTED_ROWS[:3])) == 3
    else:
        assert details(document) == [
            ("PIE-B1007", "generated_structure_limit_exceeded")
        ]


SOME = "query some:\n    from orders\n    where price > -9.0 and ok\n"
EACH = "    select:\n        amount\n        each = 1.0 / price\n"
HAVING_EACH = (
    "    group by price\n    select:\n        price\n        each = 1.0 / price\n"
    "        n = count()\n    having each > 0.2 and n > 0\n"
)
GUARDS = {
    # SQLite would move the reader's test of a key before the HAVING.
    "where over groups": (
        "query prices:\n    from orders\n    group by price\n    select:\n"
        "        price\n        n = count()\n    having n > 1\n\n"
        "query result:\n    from prices\n    where 1.0 / price > 0.2\n"
        "    select price\n",
        " MATERIALIZED",
    ),
    "where two relations above the test": (
        f"{SOME}    select:\n        id\n        price\n        next = id + 1\n\n"
        "query more:\n    from some\n    select:\n        price\n"
        "        last = next + 1\n\n"
        "query result:\n    from more\n    where 1.0 / price > 0.2\n"
        "    select:\n        price\n        last\n",
        " MATERIALIZED",
    ),
    "a join": (
        f"{SOME}{EACH}\n"
        "query result:\n    from orders\n"
        "    left join some on some.each == orders.price"
        " and some.amount == orders.amount\n"
        "    select orders.id\n",
        " MATERIALIZED",
    ),
    "having over a checked column": (
        f"{SOME}{EACH}\n"
        "query result:\n    from some\n    group by each\n    select:\n"
        "        each\n        n = count()\n    having each > 0.2\n",
        " MATERIALIZED",
    ),
    # And the HAVING of one SELECT before its WHERE.
    "having over a relation": (
        f"{SOME}    select:\n        price\n        next = id + 1\n\n"
        f"query result:\n    from some\n{HAVING_EACH}",
        "CASE WHEN COUNT(*) THEN ",
    ),
    "having": (
        f"query result:\n    from orders\n    where price > -9.0 and ok\n{HAVING_EACH}",
        "CASE WHEN COUNT(*) THEN ",
    ),
}


@pytest.mark.parametrize("name", tuple(GUARDS))
def test_a_check_never_runs_on_rows_that_another_test_leaves_out(
    tmp_path: Path, name: str
) -> None:
    """Whatever index SQLite reads the rows by."""
    body, guard = GUARDS[name]
    status, document = emit(tmp_path, body, _ranges(id=(0, 9)))
    assert status == "VERIFIED", details(document)
    sql = document["sql"]
    assert sql.count(guard) == 1
    unguarded = sql.replace(guard, "", 1)
    if guard != " MATERIALIZED":
        assert sql.endswith(" END")
        unguarded = unguarded[: -len(" END")]
    prices = (0.5, 0.0, 0.5, 8.0, 8.0, 2.0)
    rows = [(i, 0, "a", int(price != 0.0), price) for i, price in enumerate(prices)]
    indexes = (None, "price", "price, id", "amount, price")
    expected = sorted(_groups(sql, rows))
    assert expected
    failed = 0
    for indexed in indexes:
        assert sorted(_groups(sql, rows, indexed=indexed)) == expected
        try:
            _groups(unguarded, rows, indexed=indexed)
        except sqlite3.OperationalError as error:
            assert "division by zero" in str(error)
            failed += 1
    assert failed


@pytest.mark.parametrize("guard", ("top < 100", 'note != "a"'))
@pytest.mark.parametrize("last", ("", " and top == 5"))
@pytest.mark.parametrize(
    "clauses",
    (
        "group by note\n    select note, top = max(id)",
        "select distinct note, top = id",
        "select note, top = max(id) window(partition by note)",
        "select note, top = id + 0",
    ),
)
def test_a_guard_holds_over_a_relation_that_sqlite_computes_itself(
    tmp_path: Path, clauses: str, guard: str, last: str
) -> None:
    """SQLite copies the tests into it in another order, and writes the 5 into the guard."""
    body = (
        f"query result:\n    from tops\n    where {guard} and top * 2 > 1{last}\n"
        f"    select note, top\n\nquery tops:\n    from orders\n    {clauses}\n"
    )
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    rows = [(2**62, 0, "a", 1, 0.0), (5, 0, "b", 1, 0.0)]
    for indexed in (None, "id", "note"):
        assert _groups(document["sql"], rows, indexed=indexed) == [("b", 5)]


@pytest.mark.parametrize(
    ("having", "held"),
    [
        ("each > 0.2", True),
        ("n > 0 and each > 0.2", False),
        ("each > 0.2 and n > 0", True),
        ("each > 0.2 or n > 0", False),
        ("price > 0.2 and n > 0", False),
        ("mean > 0.2", False),
    ],
)
def test_only_a_test_that_sqlite_would_move_is_held(
    tmp_path: Path, having: str, held: bool
) -> None:
    """A term with an aggregate stays in the HAVING, and one without a check may go."""
    body = (
        "query result:\n    from orders\n    group by price\n    select:\n"
        "        price\n        each = 1.0 / price\n        n = count()\n"
        f"        mean = sum(price) / count()\n    having {having}\n"
    )
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    assert (" HAVING CASE WHEN COUNT(*) THEN " in document["sql"]) is held


@pytest.mark.parametrize("reader", ["note", "x"])
def test_only_a_window_sum_that_the_sql_has_needs_its_frame(
    tmp_path: Path, reader: str
) -> None:
    body = (
        f"query result:\n    from some\n    select {reader}\n\n"
        "query some:\n    from orders\n    select:\n        note\n"
        "        x = sum(price) window(order by id rows between 1 preceding and current row)\n"
    )
    status, document = emit(tmp_path, body)
    if reader == "note":
        assert status == "VERIFIED", details(document)
        assert "SUM(" not in document["sql"]
    else:
        assert details(document) == [("PIE-B1003", "window_sum_frame_not_admitted")]


@pytest.mark.parametrize(("default", "checked"), [(9, False), (2**63 - 1, True)])
def test_the_default_of_a_window_is_one_of_its_values(
    tmp_path: Path, default: int, checked: bool
) -> None:
    body = (
        "query result:\n    from some\n    select y = x + 1\n\n"
        "query some:\n    from orders\n    select:\n"
        f"        x = lag(id, 1, {default}) window(order by id)\n"
    )
    status, document = emit(tmp_path, body, _ranges(id=(0, 9)))
    assert status == "VERIFIED", details(document)
    assert ("TYPEOF" in document["sql"]) is checked


@pytest.mark.parametrize(("default", "sql"), [("1.5", "1.5"), ("-0.0", "(-1.0 * 0.0)")])
def test_a_decimal_default_of_a_float_window_is_a_float(
    tmp_path: Path, default: str, sql: str
) -> None:
    status, document = emit(
        tmp_path,
        "query result:\n    from orders\n"
        f"    select x = lag(price, 1, {default}) window(order by id)\n",
    )
    assert status == "VERIFIED", details(document)
    assert f"LAG(`s0`.`price`, 1, {sql}) OVER (" in document["sql"]


@pytest.mark.parametrize(
    ("group", "over"),
    [("    group by note\n", ""), ("", " window(partition by note)")],
    ids=["group", "window"],
)
@pytest.mark.parametrize(("reader", "keyed"), [("note", False), ("x", True)])
def test_a_sum_that_the_sql_has_not_relies_on_no_key(
    tmp_path: Path, reader: str, keyed: bool, group: str, over: str
) -> None:
    root = sqlite.write(
        tmp_path / "project",
        f"query result:\n    from some\n    select {reader}\n\nquery some:\n"
        f"    from orders\n{group}    select:\n        note\n"
        f"        x = sum(amount){over}\n",
        _ranges(id=(0, 9), amount=(-(2**59), 2**59)),
        sqlite.HEADER,
    )
    emission = compile_sql(
        root,
        module="main.pietto",
        kind="check",
        name="result",
        dialect="sqlite",
        emission_contract="contract.json",
    )
    roles = {c["name"]: c["roles"] for c in json.loads(emission.document)["checks"]}
    assert ("sum_bound" in roles.get("orders.id_key", [])) is keyed, roles


@pytest.mark.parametrize("factor", [2**61 - 1, 2**61])
def test_a_join_adds_a_row_for_an_unmatched_one_of_each_side(
    tmp_path: Path, factor: int
) -> None:
    """A FULL JOIN of one row with one has two, more than their product."""
    one = "    from orders\n    select x ="
    body = (
        f"query result:\n    from pair\n    select v = n * {factor}\n\n"
        "query pair:\n    from low\n    full join high on high.x == low.x\n"
        "    select n = row_number() window(order by high.x)\n\n"
        f"query low:\n{one} min(amount)\n\nquery high:\n{one} max(amount)\n"
    )
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    assert ("TYPEOF" in document["sql"]) is (factor == 2**61)
    assert _groups(document["sql"], COMPUTED_ROWS) == [(factor,), (2 * factor,)]


@pytest.mark.parametrize(
    ("value", "prices", "expected"),
    [
        # `max` reads the check of each row's product, and `min` hides a failing row.
        (f"max(price * 0.{'0' * 199}1) + 1.0", (1e-200,), "underflow"),
        (f"min(price * 1{'0' * 200}.0) + 1.0", (1.0, 1e200), "overflow"),
        ("sum(price) / 2.0", (1e308, 1e308), "overflow"),
        ("sum(price) / (count() - count(note))", (1.0,), "division by zero"),
        ("max(price) * max(price)", (1e200,), "overflow"),
    ],
)
def test_a_computed_output_keeps_every_check(
    tmp_path: Path, value: str, prices: tuple[float, ...], expected: str
) -> None:
    status, document = emit(tmp_path, _computed(value))
    assert status == "VERIFIED", details(document)
    rows = [(i, 0, "a", 1, price) for i, price in enumerate(prices)]
    with pytest.raises(sqlite3.OperationalError, match=f"Pietto Float {expected}"):
        _groups(document["sql"], rows)


@pytest.mark.parametrize(
    ("value", "expected"),
    [
        ("coalesce(count_distinct(id, note), 0)", ["aggregate_not_admitted"]),
        ("round(avg(price))", ["expression_not_admitted"]),
    ],
)
def test_a_computed_output_outside_the_tier_is_refused(
    tmp_path: Path, value: str, expected: list[str]
) -> None:
    header = sqlite.HEADER.replace("price: Float", "price: Float\n    k = unique(id)")
    document = _ranges(amount=(0, 9))
    status, document = emit(tmp_path, _computed(value), document, header)
    assert status == "BLOCKED"
    assert [detail for _, detail in details(document)] == expected


COUNTED_RANK = "        n = count()\n        w = rank() window(order by n desc)\n"


@pytest.mark.parametrize(
    ("clauses", "expected"),
    [
        (
            f"{COUNTED_RANK}    order by v, note\n",
            [(None, -4.0, 1, 3), ("a", 1.875, 2, 2), ("b", 8.75 / 3, 3, 1)],
        ),
        (
            "        n = count()\n    qualify rank() window(order by n desc) <= 2\n"
            "    order by v desc, note\n",
            [("b", 8.75 / 3, 3), ("a", 1.875, 2)],
        ),
    ],
)
def test_groups_order_by_what_they_compute_beside_a_window(
    tmp_path: Path, clauses: str, expected: list[tuple[Any, ...]]
) -> None:
    status, document = emit(tmp_path, _computed("sum(price) / count(price)", clauses))
    assert status == "VERIFIED", details(document)
    assert _groups(document["sql"], COMPUTED_ROWS) == expected


@pytest.mark.parametrize(
    ("body", "admitted"),
    [
        ("{group}f = first(price, order by id)\n        v = -sum(price)\n", True),
        ("{group}f = first(price, order by id)\n    order by note\n", True),
        ("{group}f = first(price, order by id)\n    order by f\n", True),
        (
            "{group}f = first(price, order by id)\n        v = -sum(price)\n"
            "    order by v\n",
            True,
        ),
        ("{group}f = last(price, order by id)\n    having f > 1.0\n", True),
        # Beside a window, a relation of its own ranks the rows.
        (
            f"{{group}}f = first(price, order by id)\n{COUNTED_RANK}    order by f\n",
            True,
        ),
        (f"{{group}}f = coalesce(last(price, order by id), 0.0)\n{COUNTED_RANK}", True),
        (
            f"{{group}}f = last(price, order by id)\n{COUNTED_RANK}    having f > 1.0\n",
            True,
        ),
        (
            '    let word = coalesce(note, "")\n    group by word\n'
            "    select word, f = first(price, order by id)\n",
            False,
        ),
        (
            "    let v = amount + 1\n{group}f = first(price, order by id)\n"
            "        n = sum(v)\n",
            False,
        ),
        # `k` is unique, and its field is declared with None.
        ("{known}{group}f = first(price, order by note)\n", False),
        ("{known}{group}f = first(price, order by note, id)\n", True),
        ("{group}f = first(price, order by blob, id)\n", False),
        ("    select:\n        n = count_distinct(id, note)\n", True),
        ("{group}n = count_distinct(id, note)\n", False),
        (
            "    select:\n        n = count_distinct(id, note)\n"
            "        rows = count()\n",
            False,
        ),
    ],
)
def test_first_last_and_tuples_stand_as_the_suggestion_says(
    tmp_path: Path, body: str, admitted: bool
) -> None:
    group = "    group by note\n    select:\n        note\n        "
    header = sqlite.HEADER.replace(
        "price: Float", "price: Float\n    blob: Bytes\n    k = unique(note)"
    )
    entry = sqlite.source_entry(fields=(*sqlite.FIELDS, ("blob", "Bytes", False)))
    known = "    where note is not None\n"
    body = "query result:\n    from orders\n" + body.format(group=group, known=known)
    status, document = emit(tmp_path, body, sqlite.contract(entry), header)
    assert status == ("VERIFIED" if admitted else "BLOCKED")
    if not admitted:
        assert details(document) == [("PIE-B1003", "aggregate_not_admitted")]


@pytest.mark.parametrize(
    ("having", "outputs", "ranks", "expected"),
    [
        ("f > 3", "n = count()", 1, [(2,)]),
        ("f > 3", "note", 1, [(None,), ("b",)]),
        ("l < 5", "note, f", 2, [("a", 3), ("b", 7)]),
        ("after > 4 and m > 5", "n = count()", 1, [(1,)]),
        # No rank where the `having` tests none, and none for a pick that it does not test.
        ("m > 3", "n = count()", 0, [(2,)]),
    ],
)
def test_a_having_tests_a_pick_that_no_reader_needs(
    tmp_path: Path, having: str, outputs: str, ranks: int, expected: list[Any]
) -> None:
    body = (
        f"query result:\n    from picked\n    select {outputs}\n\n"
        "table picked:\n    from orders\n    group by note\n    select:\n        note\n"
        "        f = first(amount, order by id)\n        l = last(amount, order by id)\n"
        "        after = first(amount, order by id) + 1\n        m = max(amount)\n"
        f"    having {having}\n"
    )
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    assert document["sql"].count("ROW_NUMBER()") == ranks
    assert _groups(document["sql"], COMPUTED_ROWS) == expected


BY_NOTE = (
    "query result:\n    from orders\n    group by note\n    select:\n        note\n"
)
FIRST = "coalesce(first(amount, order by price, id), 0)"
GUARDED_HAVING = "    having min(amount) != -8 and 100 / (min(amount) + 8) > 0\n"


@pytest.mark.parametrize(
    ("outputs", "expected"),
    [
        (
            f"        v = {FIRST} + 1\n    order by v desc\n",
            [("b", 8), (None, 6), ("a", 4)],
        ),
        (
            "        v = first(amount, order by id)\n        n = count()\n"
            "    order by v, note\n    limit 2\n",
            [("a", 3, 2), (None, 5, 1)],
        ),
        (
            f"        v = {FIRST}\n        w = rank() window(order by v desc)\n"
            "    order by w\n",
            [("b", 7, 1), (None, 5, 2), ("a", 3, 3)],
        ),
        (
            f"        v = {FIRST}\n        w = lag(v) window(order by note nulls first)\n"
            "    order by v\n",
            [("a", 3, 5), (None, 5, None), ("b", 7, 3)],
        ),
        (
            f"        v = {FIRST}\n    qualify rank() window(order by v) <= 2\n"
            "    order by note nulls first\n",
            [(None, 5), ("a", 3)],
        ),
        (
            f"        v = {FIRST}\n        w = rank() window(order by note)\n"
            "    qualify w <= 2 and v > 3\n",
            [("b", 7, 2)],
        ),
        (
            f"        v = {FIRST}\n        w = rank() window(partition by v order by note)\n"
            "    order by note\n",
            [("a", 3, 1), ("b", 7, 1), (None, 5, 1)],
        ),
        # The groups test themselves before they compute `w`, by their pick too.
        (
            "        v = first(amount, order by id)\n        w = 100 / (min(amount) + 8)\n"
            "    having min(amount) != -8\n    order by v\n",
            [(None, 5, 7), ("b", 7, 12)],
        ),
        (
            "        v = last(amount, order by id)\n        w = 100 / (min(amount) + 8)\n"
            "    having abs(v) < 8\n    order by v\n",
            [("b", 0, 12), (None, 5, 7)],
        ),
        # So they do below the values that compute with a pick.
        (
            f"        v = {FIRST}\n        w = 100 / (min(amount) + 8)\n{GUARDED_HAVING}"
            "    order by v\n",
            [(None, 5, 7), ("b", 7, 12)],
        ),
        (
            "        w = 100 / (min(amount) + 8)\n"
            f"        r = rank() window(order by {FIRST} desc)\n{GUARDED_HAVING}    order by r\n",
            [("b", 12, 1), (None, 7, 2)],
        ),
        # A test of outputs alone is the HAVING itself, beside a pick or of one.
        (
            "        v = first(amount, order by id)\n        n = count()\n"
            "    having n > 1\n    order by v\n",
            [("a", 3, 2), ("b", 7, 3)],
        ),
        (
            f"        v = last(amount, order by id)\n        w = {FIRST}\n"
            "    having v > -8 and v < 5\n",
            [("b", 0, 7)],
        ),
        (
            "        v = last(amount, order by id)\n        n = count()\n"
            "        w = 100 / (min(amount) + 8)\n"
            "    having v != -8 and n < 3 and 100 / (min(amount) + 8) > 0\n",
            [(None, 5, 1, 7)],
        ),
    ],
)
def test_expressions_order_and_windows_read_the_picks_of_groups(
    tmp_path: Path, outputs: str, expected: list[tuple[Any, ...]]
) -> None:
    """A relation of its own ranks the rows, and what reads its picks computes over them."""
    status, document = emit(tmp_path, f"{BY_NOTE}{outputs}")
    assert status == "VERIFIED", details(document)
    assert _groups(document["sql"], COMPUTED_ROWS) == expected


@pytest.mark.parametrize(
    ("reader", "expected"),
    [
        ("    where w > 9\n    select note, v, w\n", [("b", 7, 12)]),
        # SQLite computes `w` once for each group of the relation, before this reader's tests.
        (
            f"    select note, v, w = {' + '.join(['w * w'] * 40)}\n    order by v\n",
            [(None, 5, 1960), ("b", 7, 5760)],
        ),
    ],
)
def test_groups_with_a_pick_take_the_having_of_a_relation_before_its_reader(
    tmp_path: Path, reader: str, expected: list[tuple[Any, ...]]
) -> None:
    body = BY_NOTE.replace("result", "groups")
    body += f"        v = {FIRST}\n        w = 100 / (min(amount) + 8)\n"
    body += "    having min(amount) != -8\n"
    status, document = emit(tmp_path, f"{body}query result:\n    from groups\n{reader}")
    assert status == "VERIFIED", details(document)
    assert _groups(document["sql"], COMPUTED_ROWS) == expected


def test_a_test_with_a_parameter_protects_what_computes_with_a_pick(
    tmp_path: Path,
) -> None:
    """It keeps the tests out of the groups, which have one of their own."""
    body = BY_NOTE.replace("result", "result(least: Int)")
    body += f"        v = {FIRST}\n        n = count()\n"
    body += "        w = 100 / (min(amount) + 8)\n"
    body += "    having n < 3 and min(amount) != -8 and n + least > 0\n"
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED", details(document)
    assert _groups(document["sql"], COMPUTED_ROWS, (0,)) == [(None, 5, 1, 7)]


def test_groups_with_a_pick_take_a_test_of_a_rounded_average(tmp_path: Path) -> None:
    """The groups hand it on with its totals to the SELECT that rounds it."""
    clauses = (
        "    group by qty\n    select:\n        qty\n"
        "        v = coalesce(last(id, order by id), 0)\n"
        "        m = round(avg(price) * 3, 1)\n        w = 100 / (min(id) - 1)\n"
        "    having min(id) != 1 and m + 0 != 0.1 and 100 / (min(id) - 1) > 0\n"
    )
    rows = [
        (1, "2.00", None, "1"),
        (2, "0.10", None, "2"),
        (3, "0.15", None, "2"),
        (4, "0.03", None, "3"),
        (5, "0.04", None, "3"),
    ]
    assert _money_run(tmp_path, clauses, "integer", rows) == [("2", 3, "0.4", 100)]


def test_float_checks_count_against_the_limits(tmp_path: Path) -> None:
    """Rules 15, 19 and 20 read the statement as written: each repeat of a
    parameter, the bytes, three levels for each `Float` operation and two for
    an `and`, an `or` or a range before one."""

    def limited(name: str, body: str, **limits: int) -> list[tuple[str, str]]:
        document = sqlite.contract()
        if limits:
            entry = sqlite.statement("resource_limits", limits)
            document["environment"].append(entry)
        status, result = emit(tmp_path / name, body, document)
        assert status in ("VERIFIED", "BLOCKED")
        return [] if status == "VERIFIED" else details(result)

    body = "query result(p: Float):\n    from orders\n    select v = price {} p\n"
    for name, operator, written in (("add", "+", 3), ("divide", "/", 6)):
        value = body.format(operator)
        assert limited(name, value, parameters=written) == []
        assert limited(f"{name}-past", value, parameters=written - 1) == [
            ("PIE-B1007", "parameter_occurrence_limit_exceeded")
        ]
    size = len(emit(tmp_path / "size", body.format("+"))[1]["sql"])
    assert limited("bytes", body.format("+"), sql_bytes=size) == []
    assert limited("fewer", body.format("+"), sql_bytes=size - 1) == [
        ("PIE-B1007", "sql_byte_limit_exceeded")
    ]
    # Twenty Float operations are 60 of the 500 levels, and three belong to the
    # first operand, the comparison and the conditional.
    head = "query result:\n    from orders\n    select v = "
    deep = head + "(1 if price" + " + 1.0" * 20 + " > 0.0 else 0)"
    assert limited("deep", deep + " + 1" * 437 + "\n") == []
    assert limited("deeper", deep + " + 1" * 438 + "\n") == [
        ("PIE-B1007", "generated_structure_limit_exceeded")
    ]
    # The comparison takes one level, and the `and` two or, without an operation
    # on its right, one. So does a range before its upper bound.
    past = [("PIE-B1007", "generated_structure_limit_exceeded")]
    for name, right, terms in (("guard", "price * 2.0", 434), ("test", "price", 435)):
        for more, found in ((0, []), (1, past)):
            value = deep + " + 1" * (terms + more) + f" > 0 and {right} > 1.0\n"
            assert limited(f"{name}{more}", value) == found
            value = deep.replace("v = ", "v = 0 <= ") + " + 1" * (terms + 1 + more)
            value += f" <= (1 if {right} > 1.0 else 0)\n"
            assert limited(f"range-{name}{more}", value) == found


def test_a_statement_is_refused_before_its_plan_fills_the_memory(
    tmp_path: Path,
) -> None:
    """The calls of a `def` repeat its body: 300 of 511 nodes each, from 6 KB of text,
    pass four times the 32,768 nodes of a statement, and the plan is not built whole."""
    defs = "def f0(n: Int) -> Int:\n    return n + n\n\n" + "".join(
        f"def f{i}(n: Int) -> Int:\n    return f{i - 1}(n) + f{i - 1}(n)\n\n"
        for i in range(1, 8)
    )
    items = "".join(f"        v{i} = f7(id)\n" for i in range(300))
    body = f"query result:\n    from orders\n    select:\n{items}\n{defs}"
    status, result = emit(tmp_path, body)
    assert status == "BLOCKED"
    assert details(result) == [("PIE-B1007", "generated_structure_limit_exceeded")]
    location = result["blockers"][0]["location"]
    assert location["end_line"] - location["line"] == 302


def test_each_repeat_of_a_parameter_is_a_read(tmp_path: Path) -> None:
    """`reads` has every rendered read in plan order, and a check repeats its
    operands."""
    status, document = emit(
        tmp_path,
        "query result(p: Float, q: Float):\n    from orders\n"
        "    where price > q\n    select:\n        a = price + p\n"
        "        m = p * price\n        d = price / p\n        c = p > q\n",
    )
    assert status == "VERIFIED"
    owners = [use["owner"]["parameter"] for use in document["parameter_uses"]]
    reads = [parameter["reads"] for parameter in document["parameters"]]
    assert [len(found) for found in reads] == [3 + 6 + 6 + 1, 2]
    assert [owners.count(j) for j in (0, 1)] == [len(found) for found in reads]
    for found in reads:
        positions = [read["position"] for read in found]
        assert positions == sorted(positions)
    assert len({read["position"] for read in reads[0]}) == 4


@pytest.mark.skipif(sys.platform != "linux", reason="reads /proc")
def test_a_document_past_its_limit_is_refused_before_it_is_built(
    tmp_path: Path,
) -> None:
    """Two kilobytes of `Float` additions took 2 GiB for a document that rule 39
    refuses. Each token of the SQL is a record of the document."""
    chain = "price" + " + price" * 160
    root = sqlite.write(
        tmp_path / "p",
        "query result:\n    from orders\n    select:\n"
        + "".join(f"        v{i} = {chain}\n" for i in range(3)),
        sqlite.contract(),
    )
    code = (
        "import sys\n"
        "from pietto.compiler import compile_sql\n"
        "result = compile_sql(sys.argv[1], module='main.pietto', kind='query',"
        " name='result', dialect='sqlite', emission_contract='contract.json')\n"
        "print(result.document.decode())\n"
        "print(open('/proc/self/status').read().split('VmHWM:')[1].split()[0])\n"
    )
    done = subprocess.run(
        [sys.executable, "-c", code, str(root)],
        capture_output=True,
        text=True,
        check=True,
    )
    document, peak = done.stdout.rsplit("\n", 2)[:2]
    assert details(json.loads(document)) == [
        ("PIE-B1007", "artifact_byte_limit_exceeded")
    ]
    assert int(peak) < 1024 * 1024


def test_arithmetic_over_an_unfitting_field_has_no_range_rule(tmp_path: Path) -> None:
    """A proof reads only fields that pass rule 33."""
    document = sqlite.contract()
    document["sources"][0]["fields"][1]["representation"]["storage"] = {
        "kind": "sqlite_real"
    }
    body = "query result:\n    from orders\n    select:\n        v = amount + 1\n"
    status, refused = emit(tmp_path, body, document)
    assert (status, details(refused)) == (
        "BLOCKED",
        [("PIE-B1002", "contract_storage_mismatch")],
    )


WINDOWED = """query result(v: Int):
    from orders
    where amount > v
    select:
        id
        r = rank() window(partition by note order by amount desc)
        d = dense_rank() window(order by ok, price desc)
        n = row_number() window(partition by ok order by id)
        c = count() window(partition by note)
        k = count(price) window(order by id rows between 2 preceding and 1 following)
        lo = min(id) window(order by note groups between 1 preceding and current row)
        hi = max(price) window(order by id range between current row and unbounded following)
        s = sum(id) window(order by id)
        t = sum(id) window(partition by ok)
    order by:
        id
    limit 5
"""
# Each window inline, with the frame the plan resolves written out: an
# omitted frame is RANGE from UNBOUNDED PRECEDING to CURRENT ROW, which is
# the whole partition without ORDER BY.
WINDOWED_SQL = (
    "SELECT `s0`.`id` AS `id`, RANK() OVER (PARTITION BY `s0`.`note` COLLATE"
    " BINARY ORDER BY `s0`.`amount` DESC NULLS LAST) AS `r`, DENSE_RANK() OVER"
    " (ORDER BY `s0`.`ok` ASC NULLS LAST, `s0`.`price` DESC NULLS LAST) AS `d`,"
    " ROW_NUMBER() OVER (PARTITION BY `s0`.`ok` ORDER BY `s0`.`id` ASC NULLS"
    " LAST) AS `n`, COUNT(*) OVER (PARTITION BY `s0`.`note` COLLATE BINARY RANGE"
    " BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS `c`, COUNT(`s0`.`price`)"
    " OVER (ORDER BY `s0`.`id` ASC NULLS LAST ROWS BETWEEN 2 PRECEDING AND 1"
    " FOLLOWING) AS `k`, MIN(`s0`.`id`) OVER (ORDER BY"
    " `s0`.`note` COLLATE BINARY ASC NULLS LAST GROUPS BETWEEN 1 PRECEDING AND"
    " CURRENT ROW) AS `lo`, MAX(`s0`.`price`) OVER (ORDER BY"
    " `s0`.`id` ASC NULLS LAST RANGE BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING"
    ") + 0e0 AS `hi`, SUM(`s0`.`id`) OVER (ORDER BY `s0`.`id` ASC NULLS"
    " LAST RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS `s`,"
    " SUM(`s0`.`id`) OVER (PARTITION BY `s0`.`ok` RANGE BETWEEN UNBOUNDED"
    " PRECEDING AND CURRENT ROW) AS `t` FROM `main`.`orders` AS `s0`"
    " WHERE `s0`.`amount` > ?1 ORDER BY `s0`.`id` ASC NULLS LAST LIMIT 5"
)


def test_windows_over_one_source_emit_their_sql(tmp_path: Path) -> None:
    status, document = emit(tmp_path, WINDOWED, _ranged("0", str(2**63 - 1)))
    assert (status, document["sql"]) == ("VERIFIED", WINDOWED_SQL)
    ranges = document["ranges"]
    assert [r["start"] for r in ranges] == [0] + [r["end"] for r in ranges[:-1]]
    assert ranges[-1]["end"] == len(WINDOWED_SQL.encode("utf-8"))
    columns = {c["label"]: c for c in document["columns"]}
    full = sqlite.REPRESENTATIONS["Int"]["domain"]
    domains = {
        label: {"kind": "int_range", "min": low, "max": str(2**63 - 1)}
        for label, low in (("r", "1"), ("d", "1"), ("n", "1"), ("c", "0"), ("k", "0"))
    }
    domains |= {
        "lo": {"kind": "int_range", "min": "0", "max": str(2**63 - 1)},
        "hi": sqlite.REPRESENTATIONS["Float"]["domain"],
        "s": full,
        "t": full,
    }
    assert {
        label: columns[label]["representation"]["domain"] for label in domains
    } == domains
    nullable = [label for label in domains if columns[label]["nullable"]]
    assert nullable == ["lo", "hi"]
    assert {
        columns[label]["correspondence"]["window"]["kind"] for label in domains
    } == {"window"}


@pytest.mark.parametrize(
    ("select", "expected"),
    [
        # Sliding averages, RANGE offsets and exclusions are rule 5b.
        (
            "        r = avg(amount) window(order by id rows between 1 preceding and current row)\n",
            [("PIE-B1003", "window_not_admitted", 15)],
        ),
        (
            "        r = avg(price) window(order by id rows between 1 preceding and current row)\n",
            [("PIE-B1003", "window_not_admitted", 15)],
        ),
        (
            "        r = max(id) window(order by id range between 1 preceding"
            " and current row)\n",
            [("PIE-B1003", "window_not_admitted", 15)],
        ),
        (
            "        r = count() window(order by id rows between 1 preceding"
            " and current row exclude current row)\n",
            [("PIE-B1003", "window_not_admitted", 15)],
        ),
        # SQLite keeps the rounding of the rows that leave a sliding frame.
        (
            "        s = sum(price) window(order by id rows between 1 preceding"
            " and current row)\n",
            [("PIE-B1003", "window_sum_frame_not_admitted", 15)],
        ),
    ],
)
def test_window_refusals_at_their_first_site(
    tmp_path: Path, select: str, expected: list[tuple[str, str, int]]
) -> None:
    body = "query result:\n    from orders\n    let w = window(order by id)\n"
    body += "    select:\n        id\n" + select
    status, document = emit(tmp_path, body, _ranged("0", str(2**63 - 1)))
    assert status == "BLOCKED"
    assert [
        (b["code"], b["subject"]["detail"], b["location"]["line"])
        for b in document["blockers"]
    ] == expected


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    group by:\n        note\n    select:\n        note\n"
            "        c = count()\n        r = rank() window(order by note)\n",
            [("a", 2, 1), ("b", 1, 2), (None, 1, 3)],
        ),
        # A window that reads no key or argument is still over grouped rows.
        (
            "    group by:\n        note\n    select:\n        note\n"
            "        k = count()\n        c = count() window()\n",
            [("a", 2, 3), ("b", 1, 3), (None, 1, 3)],
        ),
        # The `where` keeps one row of each note, so the groups differ from the rows.
        (
            "    let odd = id % 2 == 1\n    where odd or note is None\n"
            "    group by note\n    select:\n        note\n        k = count()\n"
            '        c = count() window()\n    having k == 1\n    qualify c == 3 or note == "a"\n',
            [("a", 1, 3), ("b", 1, 3), (None, 1, 3)],
        ),
        (
            "    select:\n        id\n        r = row_number() window(order by id)\n"
            "    qualify r < 4 and r > 1\n",
            [(2, 2), (3, 3)],
        ),
        (
            "    select:\n        id\n        r = row_number() window(order by id)\n"
            "    qualify r < 4\n    order by note desc, amount\n",
            [(3, 3), (2, 2), (1, 1)],
        ),
        (
            "    select id\n"
            "    qualify row_number() window(partition by note order by id) == 1\n",
            [(1,), (3,), (4,)],
        ),
        (
            "    let half = amount / 2\n    where half > 4\n"
            "    select:\n        id\n        half\n    order by half desc\n",
            [(1, 15), (2, 10), (3, 5)],
        ),
        (
            "    let who = note\n    group by who\n    select:\n        who\n        n = count()\n",
            [("a", 2), ("b", 1), (None, 1)],
        ),
        (
            "    let who = note\n    group by note\n    select:\n        who\n        n = count()\n",
            [("a", 2), ("b", 1), (None, 1)],
        ),
        (
            "    let d = amount\n    select:\n        c = count(d + 1)\n",
            [(4,)],
        ),
    ],
)
def test_each_clause_reads_the_rows_that_the_one_before_it_computes(
    tmp_path: Path, body: str, expected: list[tuple[Any, ...]]
) -> None:
    status, document = emit(
        tmp_path, "query result:\n    from orders\n" + body, _ranges(amount=(0, 99))
    )
    assert status == "VERIFIED", details(document)
    rows = [
        (4, 4, None, 1, 0.5),
        (1, 30, "a", 1, 0.5),
        (2, 20, "a", 0, 0.5),
        (3, 10, "b", 1, 0.5),
    ]
    found = _groups(document["sql"], rows)
    if "order by note desc" in body or "order by half" in body:
        assert found == expected
    else:
        assert sorted(found, key=repr) == sorted(expected, key=repr)


@pytest.mark.parametrize("predicate", ["r <= 1", "1 >= r"])
def test_qualify_compares_a_selected_window_before_order_and_limit(
    tmp_path: Path, predicate: str
) -> None:
    status, document = emit(
        tmp_path,
        f"""query result:
    from orders
    select:
        id
        r = row_number() window(order by id)
    qualify {predicate}
    order by id desc
    limit 1
""",
    )
    assert status == "VERIFIED", document
    assert document["sql"].endswith(
        ") WHERE `c1` <= 1 ORDER BY 1 DESC NULLS LAST LIMIT 1"
    )


def test_exclude_no_others_is_left_out(tmp_path: Path) -> None:
    """`exclude no others` excludes nothing, so its SQL is the frame's."""
    frame = "order by id rows between 1 preceding and current row"
    sql = []
    for exclude in ("", " exclude no others"):
        body = "query result:\n    from orders\n    select:\n"
        body += f"        c = count() window({frame}{exclude})\n"
        status, document = emit(tmp_path / str(len(sql)), body)
        assert status == "VERIFIED"
        sql.append(document["sql"])
    assert sql[0] == sql[1]
    assert "EXCLUDE" not in sql[1]


def test_a_window_needs_the_operator_environment(tmp_path: Path) -> None:
    body = "query result:\n    from orders\n    select:\n"
    body += "        r = count() window()\n"
    status, document = emit(tmp_path, body, _contract("operators"))
    assert (status, details(document)) == (
        "BLOCKED",
        [("PIE-B1004", "operator_environment_premise_missing")],
    )


def test_field_and_parameter_types_outside_the_tier(tmp_path: Path) -> None:
    header = sqlite.HEADER.replace("price: Float", "price: Decimal(19, 2)")
    body = "query result(d: Decimal(10, 2)):\n    from orders\n    select:\n"
    body += "        id\n        x = d\n"
    status, document = emit(tmp_path / "unread", body, header=header)
    assert (status, details(document)) == (
        "BLOCKED",
        [("PIE-B1003", "parameter_not_admitted")],
    )
    status, document = emit(tmp_path / "read", body + "        price\n", header=header)
    assert (status, details(document)) == (
        "BLOCKED",
        [
            ("PIE-B1003", "field_type_not_admitted"),
            ("PIE-B1003", "parameter_not_admitted"),
            ("PIE-B1002", "contract_storage_mismatch"),
        ],
    )


@pytest.mark.parametrize(
    ("clauses", "read"),
    [
        ("    select id, note\n", False),
        ("    where price is not None\n    select id\n", True),
        ("    select id\n    order by price, id\n", True),
        ("    group by price\n    select n = count()\n", True),
        ("    select n = count(price)\n", True),
        (
            "    select id\n    qualify row_number() window(order by price, id) == 1\n",
            True,
        ),
        ("    let half = price\n    select id\n", False),
        ("    let half = price\n    where half is None\n    select id\n", True),
    ],
)
@pytest.mark.parametrize("staged", [False, True])
@pytest.mark.parametrize("declared", ["Decimal(20, 2)", "Duration"])
def test_only_a_field_that_the_statement_reads_needs_a_type_of_the_tier(
    tmp_path: Path, clauses: str, read: bool, staged: bool, declared: str
) -> None:
    """A table may declare a wide Decimal column that no clause reads, or a Duration, which
    no column holds, also through a query that passes it on."""
    header = sqlite.HEADER.replace("price: Float", f"price: {declared}")
    source = "orders"
    if staged:
        header += "\nquery every:\n    from orders\n    select id, note, price\n\n"
        source = "every"
    body = f"query result:\n    from {source}\n{clauses}"
    status, document = emit(tmp_path, body, header=header)
    assert (status, "field_type_not_admitted" in str(document.get("blockers"))) == (
        ("BLOCKED", True) if read else ("VERIFIED", False)
    )


def test_unrelated_refusals_stay_beside_the_sqlite_ones(tmp_path: Path) -> None:
    """Rules 1-35 are checked together: a statement refused for an unrelated
    reason, a bind-safe policy and a contract that misnames the table, keeps
    each refusal in rule order."""
    body = "query result:\n    from orders\n    where price % 2.0 > 1\n"
    body += "    select:\n        id\n"
    status, document = emit(
        tmp_path, body, _contract("mismatch"), literal_policy="bind-safe"
    )
    assert (status, details(document)) == (
        "BLOCKED",
        [
            ("PIE-B1003", "literal_policy_not_admitted"),
            ("PIE-B1003", "expression_not_admitted"),
            ("PIE-B1001", "contract_relation_mismatch"),
        ],
    )


def test_a_source_of_another_family_and_contract_schema_errors(
    tmp_path: Path,
) -> None:
    header = sqlite.HEADER.replace('sqlite.table("orders")', 'postgres.table("orders")')
    status, document = emit(tmp_path / "family", sqlite.PROJECTION, header=header)
    assert status == "BLOCKED"
    assert ("PIE-B1001", "source_family_mismatch") in details(document)
    assert ("PIE-B1006", "requirement_conflict") in details(document)
    duplicate = sqlite.contract()
    duplicate["sources"][0]["fields"][2]["column"] = "id"
    # An exact duplicate column, and a DuckDB contract: its family alone is named.
    for path, document, expected in (
        ("columns", duplicate, ["sources/0/fields/2/column"]),
        ("target", contract(), ["target/family"]),
    ):
        status, refused = emit(tmp_path / path, sqlite.PROJECTION, document)
        assert status == "INPUT_REJECTED"
        assert {e["kind"] for e in refused["cli_errors"]} == {
            "emission_contract_schema"
        }
        assert [e["path"] for e in refused["cli_errors"]] == expected


# S13a: INNER and LEFT JOINs of sqlite.table sources (T3 b).
JOINED_HEADER = (
    sqlite.JOINED_HEADER
    + """
query recent:
    from orders
    select:
        id
"""
)
joined_contract = sqlite.joined_contract


LEFT_JOIN = """query result:
    from orders
    let c = customers
    left join c on orders.id == c.id and orders.note == c.name
    where c.vip is None or c.vip
    select:
        orders.id
        c.name
    order by:
        c.name desc
        orders.id
    limit 4
"""
LEFT_JOIN_SQL = (
    "SELECT `s0`.`id` AS `id`, `s1`.`name` AS `name`"
    " FROM `main`.`orders` AS `s0` LEFT JOIN `main`.`customers` AS `s1`"
    " ON (`s0`.`id` = `s1`.`id`) AND (`s0`.`note` COLLATE BINARY = `s1`.`name`)"
    " WHERE (`s1`.`vip` IS NULL) OR `s1`.`vip`"
    " ORDER BY `s1`.`name` COLLATE BINARY DESC NULLS LAST, `s0`.`id` ASC"
    " LIMIT 4"
)
GROUPED_JOIN = """query result:
    from orders
    let c = customers
    inner join c on c.id == orders.id
    where orders.ok == c.vip
    group by:
        c.name
    select:
        name = c.name
        n = count()
        a = avg(orders.amount)
        hi = max(c.rate)
    having n > 1
    order by:
        n desc
        name
"""
GROUPED_JOIN_SQL = (
    "SELECT `s1`.`name` AS `name`, COUNT(*) AS `n`,"
    " AVG(CAST(`s0`.`amount` AS REAL)) AS `a`, MAX(`s1`.`rate`) + 0e0 AS `hi`"
    " FROM `main`.`orders` AS `s0` INNER JOIN `main`.`customers` AS `s1`"
    " ON `s1`.`id` = `s0`.`id` WHERE `s0`.`ok` = `s1`.`vip`"
    " GROUP BY `s1`.`name` COLLATE BINARY HAVING COUNT(*) > 1"
    " ORDER BY COUNT(*) DESC NULLS LAST, `s1`.`name` COLLATE BINARY ASC NULLS LAST"
)
# A self-join and a third input: each input has its own alias, in input order.
CHAINED_JOIN = """query result:
    from orders
    let p = orders
    let c = customers
    inner join p on orders.id == p.amount
    left join c on c.id == p.id and c.vip == p.ok
    select:
        orders.id
        pid = p.id
        c.name
"""
CHAINED_JOIN_SQL = (
    "SELECT `s0`.`id` AS `id`, `s1`.`id` AS `pid`, `s2`.`name` AS `name`"
    " FROM `main`.`orders` AS `s0` INNER JOIN `main`.`orders` AS `s1`"
    " ON `s0`.`id` = `s1`.`amount` LEFT JOIN `main`.`customers` AS `s2`"
    " ON (`s2`.`id` = `s1`.`id`) AND (`s2`.`vip` = `s1`.`ok`)"
)


@pytest.mark.parametrize(
    ("body", "sql"),
    [
        (LEFT_JOIN, LEFT_JOIN_SQL),
        (GROUPED_JOIN, GROUPED_JOIN_SQL),
        (CHAINED_JOIN, CHAINED_JOIN_SQL),
    ],
)
def test_joins_emit_their_sql(tmp_path: Path, body: str, sql: str) -> None:
    status, document = emit(tmp_path, body, joined_contract(), JOINED_HEADER)
    assert (status, document["format"], document["sql"]) == (
        "VERIFIED",
        "pietto.sql-emission.v1",
        sql,
    )
    ranges = document["ranges"]
    assert [r["start"] for r in ranges] == [0] + [r["end"] for r in ranges[:-1]]
    assert ranges[-1]["end"] == len(sql.encode("utf-8"))
    joins = [r for r in ranges if r["role"] == "join"]
    assert [r["subject"]["kind"] for r in joins] == ["join"] * sql.count(" JOIN ")


def test_joined_columns_name_their_input(tmp_path: Path) -> None:
    status, document = emit(tmp_path, LEFT_JOIN, joined_contract(), JOINED_HEADER)
    assert status == "VERIFIED"
    columns = {c["label"]: c for c in document["columns"]}
    # A LEFT JOIN's right field is nullable in the result, whatever its
    # contract says; each column names the JOIN input port it reads.
    assert columns["id"]["representation"] == sqlite.REPRESENTATIONS["Int"] | {
        "nullable": False
    }
    assert columns["name"]["representation"] == sqlite.REPRESENTATIONS["Text"] | {
        "nullable": True
    }
    assert [
        (
            c["correspondence"]["source"]["name"],
            c["correspondence"]["field"],
            c["correspondence"]["join_port"]["kind"],
            "input_port" in c["correspondence"],
        )
        for c in document["columns"]
    ] == [("orders", 0, "join_port", False), ("customers", 1, "join_port", False)]
    status, document = emit(
        tmp_path / "g", GROUPED_JOIN, joined_contract(), JOINED_HEADER
    )
    columns = {c["label"]: c for c in document["columns"]}
    assert columns["name"]["correspondence"]["group_key"]["kind"] == "group_key"
    assert columns["hi"]["representation"] == sqlite.REPRESENTATIONS["Float"] | {
        "nullable": True
    }
    # A comparison of a LEFT JOIN's right field is NULL on a left row that
    # matches nothing, and so is a `not` or an `and` of one.
    body = LEFT_JOIN.split("    where")[0] + (
        "    select:\n        orders.id\n        e = c.id == orders.id\n"
        "        nt = not (c.rate > 0.0)\n        an = c.id == 1 and orders.ok\n"
    )
    status, document = emit(tmp_path / "e", body, joined_contract(), JOINED_HEADER)
    assert [
        (c["label"], c["nullable"], c["representation"]["nullable"])
        for c in document["columns"]
    ] == [
        ("id", False, False),
        ("e", True, True),
        ("nt", True, True),
        ("an", True, True),
    ]


def _join(on: str, kind: str = "inner", extra: str = "") -> str:
    return (
        "query result:\n    from orders\n    let c = customers\n"
        f"    {kind} join c on {on}\n{extra}    select:\n        orders.id\n"
    )


@pytest.mark.parametrize(
    ("clause", "nullable"),
    [
        ("right join c on orders.id == c.id", (True, False)),
        ("full join c on orders.id == c.id", (True, True)),
        ("inner join c on orders.price == c.rate", (False, False)),
        ("cross join c", (False, False)),
        ("inner join c on orders.id > c.id", (False, False)),
        ("inner join c on orders.id == c.id or orders.note == c.name", (False, False)),
        ("left join c on same_value(orders.note, c.name)", (False, True)),
    ],
)
def test_join_output_preserves_the_correct_side(
    tmp_path: Path, clause: str, nullable: tuple[bool, bool]
) -> None:
    body = (
        "query result:\n    from orders\n    let c = customers\n"
        f"    {clause}\n    select oid = orders.id, cid = c.id\n"
    )
    status, document = emit(tmp_path, body, joined_contract(), JOINED_HEADER)
    assert status == "VERIFIED", document
    columns = document["columns"]
    assert tuple(c["nullable"] for c in columns) == nullable
    assert tuple(c["representation"]["nullable"] for c in columns) == nullable
    assert [c["correspondence"]["source"]["name"] for c in columns] == [
        "orders",
        "customers",
    ]
    sql = document["sql"]
    assert f" {clause.split()[0].upper()} JOIN " in sql
    assert (" ON " in sql) == (" on " in clause)
    if "same_value" in clause:
        assert "COLLATE BINARY IS NOT DISTINCT FROM" in sql


def test_nullable_unique_key_cannot_prove_one_null_safe_match(tmp_path: Path) -> None:
    # Two customers may both have no name. A null-safe match could count a
    # single order twice even though the declared unique key is satisfied.
    header = JOINED_HEADER.replace("name: Text\n", "name: Text | None\n").replace(
        "customer_key = unique(id)", "customer_key = unique(name)"
    )
    document = joined_contract()
    document["sources"][1]["fields"][1]["representation"]["nullable"] = True
    regular = _join("orders.note == c.name", "full").replace(
        "        orders.id", "        n = count(orders.id)"
    )
    status, _ = emit(tmp_path / "ordinary", regular, document, header)
    assert status == "VERIFIED"
    null_safe = regular.replace(
        "orders.note == c.name", "same_value(orders.note, c.name)"
    )
    status, result = emit(tmp_path / "nullsafe", null_safe, document, header)
    assert status == "BLOCKED"
    assert [item["code"] for item in result["diagnostics"]] == ["PIE-S2333"]


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        # SQLite has no `matches`, and no Text equals an Int.
        (_join('orders.id == c.id and matches(c.name, "a")'), [(9, 27)]),
    ],
)
def test_join_refusals_at_their_first_site(
    tmp_path: Path, body: str, expected: list[tuple[float, int]]
) -> None:
    status, document = emit(tmp_path, body, joined_contract(), JOINED_HEADER)
    assert status == "BLOCKED", document
    rules = {
        "query_shape_not_admitted": 5,
        "source_count_not_admitted": 6,
        "join_condition_not_admitted": 5.1,
        "window_not_admitted": 5.2,
        "expression_not_admitted": 9,
        "aggregate_not_admitted": 10,
        "group_key_not_admitted": 12,
        "order_key_not_admitted": 13,
    }
    assert [
        (rules[b["subject"]["detail"]], b["location"]["line"])
        for b in document["blockers"]
    ] == expected
    assert {b["code"] for b in document["blockers"]} == {"PIE-B1003"}


CONDITIONS = {
    "orders.id == c.id and orders.amount == orders.id": lambda o, c: (
        o[0] == c[0] and o[1] == o[0]
    ),
    "orders.id == c.id and c.id == 1": lambda o, c: o[0] == c[0] == 1,
    "orders.id == c.id or orders.amount > 20": lambda o, c: o[0] == c[0] or o[1] > 20,
    'c.name == "a" and not orders.ok': lambda o, c: c[1] == "a" and not o[3],
    "len(c.name) + orders.id == 3": lambda o, c: len(c[1]) + o[0] == 3,
    'orders.note like "a%" and c.id in (1, 5)': lambda o, c: (
        (o[2] or "").startswith("a") and c[0] in (1, 5)
    ),
    "c.vip": lambda o, c: bool(c[2]),
    "any(d.id == orders.id and d.id < c.id for d in customers)": lambda o, c: (
        o[0] in (1, 2, 5) and o[0] < c[0]
    ),
    "not any(d.id == orders.id for d in customers) and c.id == 1": lambda o, c: (
        o[0] not in (1, 2, 5) and c[0] == 1
    ),
    "True": lambda o, c: True,
}


@pytest.mark.parametrize("kind", ("inner", "left", "right", "full"))
@pytest.mark.parametrize("on", CONDITIONS)
def test_a_join_takes_any_test_of_its_inputs(
    tmp_path: Path, kind: str, on: str
) -> None:
    body = _join(on, kind).replace(
        "        orders.id\n", "        o = orders.id\n        i = c.id\n"
    )
    document = joined_contract()
    document["sources"][0]["fields"][0]["representation"]["domain"] |= {
        "min": "0",
        "max": "9",
    }
    status, emitted = emit(tmp_path, body, document, JOINED_HEADER)
    assert status == "VERIFIED", details(emitted)
    orders = [(1, 30, "a", 1, 0.5), (2, 2, "ab", 0, 0.5), (3, 10, None, 0, 0.5)]
    customers = [(1, "a", 1, 0.5), (2, "bb", 0, 0.5), (5, "", None, 0.5)]
    pairs = [(o[0], c[0]) for o in orders for c in customers if CONDITIONS[on](o, c)]
    if kind in ("left", "full"):
        pairs += [(o[0], None) for o in orders if o[0] not in {p[0] for p in pairs}]
    if kind in ("right", "full"):
        pairs += [(None, c[0]) for c in customers if c[0] not in {p[1] for p in pairs}]
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE orders (id INTEGER, amount INTEGER, note TEXT, ok, price)"
        )
        connection.execute("CREATE TABLE customers (id INTEGER, name TEXT, vip, rate)")
        connection.executemany("INSERT INTO orders VALUES (?, ?, ?, ?, ?)", orders)
        connection.executemany("INSERT INTO customers VALUES (?, ?, ?, ?)", customers)
        found = connection.execute(emitted["sql"]).fetchall()
    assert sorted(found, key=repr) == sorted(pairs, key=repr)


@pytest.mark.parametrize("negated", (False, True), ids=("any", "not_any"))
@pytest.mark.parametrize("kind", ("inner", "left"))
def test_an_any_filter_before_a_join_keeps_the_rows_of_the_join(
    tmp_path: Path, kind: str, negated: bool
) -> None:
    """The filter stands before the JOIN or after it, and the rows are the same."""
    test = (
        "    where " + "not " * negated + "any(d.id == orders.id for d in customers)\n"
    )
    join = f"    let c = customers\n    {kind} join c on c.id == orders.amount\n"
    select = "    select:\n        o = orders.id\n        i = c.id\n"
    found = []
    for place in (test + join, join + test):
        status, emitted = emit(
            tmp_path / str(len(found)),
            "query result:\n    from orders\n" + place + select,
            joined_contract(),
            JOINED_HEADER,
        )
        assert status == "VERIFIED", details(emitted)
        found.append(emitted["sql"])
    assert found[0] == found[1]
    assert "NOT EXISTS" in found[0] if negated else " WHERE EXISTS (" in found[0]


@pytest.mark.parametrize("negated", (False, True), ids=("any", "not_any"))
@pytest.mark.parametrize("kind", ("right", "full"))
def test_an_any_filter_tests_no_row_that_a_later_join_adds(
    tmp_path: Path, kind: str, negated: bool
) -> None:
    """Each filter stands before the RIGHT or FULL JOIN that adds rows after it."""
    test = "not " * negated + "any(x.id == orders.id for x in customers)"
    body = (
        "query result:\n    from orders\n    let c = customers\n"
        "    let d = customers\n"
        f"    where {test}\n    {kind} join c on c.id == orders.amount\n"
        f"    where any(x.id == c.id and x.vip for x in customers)\n"
        f"    {kind} join d on d.id <= c.id\n"
        "    where orders.id is not None or d.id > 1\n"
        "    select:\n        o = orders.id\n        i = c.id\n        j = d.id\n"
    )
    status, emitted = emit(tmp_path, body, joined_contract(), JOINED_HEADER)
    assert status == "VERIFIED", details(emitted)

    def join(
        left: list[tuple[Any, ...]], on: Callable[[tuple[Any, ...], int], bool]
    ) -> list[tuple[Any, ...]]:
        pairs = [(row, c) for row in left for c in (1, 2, 5) if on(row, c)]
        rows = [(*row, c) for row, c in pairs]
        if kind == "full":
            rows += [(*row, None) for row in left if row not in [p[0] for p in pairs]]
        empty = (None,) * len(left[0])
        return rows + [(*empty, c) for c in (1, 2, 5) if c not in [p[1] for p in pairs]]

    orders = [(1, 2), (2, 9), (3, 2), (4, 5), (5, 1)]
    kept = [o for o in orders if (o[0] in (1, 2, 5)) is not negated]
    rows = [row for row in join(kept, lambda o, c: o[1] == c) if row[2] in (1, 5)]
    rows = join(rows, lambda row, d: row[2] is not None and d <= row[2])
    expected = [(o, i, j) for o, _, i, j in rows if o is not None or (j or 0) > 1]
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE orders (id INTEGER, amount INTEGER)")
        connection.execute("CREATE TABLE customers (id INTEGER, vip)")
        connection.executemany("INSERT INTO orders VALUES (?, ?)", orders)
        connection.executemany(
            "INSERT INTO customers VALUES (?, ?)", [(1, 1), (2, 0), (5, 1)]
        )
        found = connection.execute(emitted["sql"]).fetchall()
    assert sorted(found, key=repr) == sorted(expected, key=repr)
    assert emitted["sql"].startswith("WITH `q0` AS (SELECT ")
    assert ", `q1` AS (SELECT " in emitted["sql"]


def test_a_joined_source_passes_the_source_rules(tmp_path: Path) -> None:
    # Rules 23-35 hold for each JOIN input's source: one without a contract
    # entry, of another family, or with another collation.
    status, document = emit(
        tmp_path / "a", GROUPED_JOIN, joined_contract(customers=False), JOINED_HEADER
    )
    assert details(document) == [("PIE-B1001", "source_mapping_missing")]
    header = JOINED_HEADER.replace(
        'sqlite.table("customers")', 'postgres.table("customers")'
    )
    status, document = emit(tmp_path / "b", GROUPED_JOIN, joined_contract(), header)
    assert ("PIE-B1001", "source_family_mismatch") in details(document)
    contract = joined_contract()
    contract["sources"][1]["fields"][1]["representation"]["domain"]["collation"] = (
        "NOCASE"
    )
    status, document = emit(tmp_path / "d", LEFT_JOIN, contract, JOINED_HEADER)
    assert details(document) == [("PIE-B1002", "contract_storage_mismatch")]


@pytest.mark.parametrize(
    ("narrowed", "select", "check"),
    [
        (0, "v = c.id + 1", "TYPEOF"),
        (1, "v = c.id + 1", None),
        (0, "s = sum(c.id)", ">> 32"),
        (1, "s = sum(c.id)", None),
    ],
)
def test_joined_arithmetic_reads_its_own_input_s_int_range(
    tmp_path: Path, narrowed: int, select: str, check: str | None
) -> None:
    """A proof reads the `int_range` of the input whose field it reads: `id` lies from 0 to 100 in one source's contract only, and `c.id`
    is proved by `customers`' alone."""
    document = joined_contract()
    domain = document["sources"][narrowed]["fields"][0]["representation"]["domain"]
    domain.update(min="0", max="100")
    # Both sides keyed, so a `sum` reads no row that the JOIN repeats.
    header = JOINED_HEADER.replace(
        "    price: Float\n", "    price: Float\n    order_key = unique(id)\n", 1
    )
    body = _join("orders.id == c.id").replace("orders.id\n", f"{select}\n")
    status, emitted = emit(tmp_path, body, document, header)
    assert status == "VERIFIED", details(emitted)
    assert [c for c in ("TYPEOF", ">> 32") if c in emitted["sql"]] == [check][
        : bool(check)
    ]


def test_a_join_needs_the_operator_environment(tmp_path: Path) -> None:
    document = joined_contract()
    document["environment"] = [
        e for e in document["environment"] if e["key"] != "operator_environment"
    ]
    status, found = emit(tmp_path, CHAINED_JOIN, document, JOINED_HEADER)
    assert details(found) == [("PIE-B1004", "operator_environment_premise_missing")]


@pytest.mark.parametrize("joins", [63, 64])
def test_a_statement_joins_at_most_64_inputs(tmp_path: Path, joins: int) -> None:
    body = "query result:\n    from orders\n"
    body += "".join(f"    let p{n} = orders\n" for n in range(joins))
    body += "".join(
        f"    inner join p{n} on orders.id == p{n}.id\n" for n in range(joins)
    )
    body += "    select:\n        orders.id\n"
    status, document = emit(tmp_path, body, joined_contract(), JOINED_HEADER)
    if joins < 64:
        assert status == "VERIFIED"
    else:
        assert details(document) == [
            ("PIE-B1007", "generated_structure_limit_exceeded")
        ]


# Every spelling of `Int` arithmetic, and one value of each other kind of expression.
ORDERED_VALUES = (
    "amount + 1",
    "amount - id",
    "amount * -2",
    "amount / 3",
    "amount % 3",
    "-amount",
    "abs(amount)",
    "abs(amount - 3) + id",
    "coalesce(nullif(amount, 7), 0)",
    "sign(amount)",
    "len(note)",
    "1 if ok else amount",
    "price * 2.0",
    "Float(amount)",
    "lower(note)",
    'coalesce(note, "b")',
    "amount > 0",
    "note is None",
)
ORDER_ROWS = [*COMPUTED_ROWS, (7, -8, "B", 1, -0.0)]


def _descending(rows: list[tuple[Any, ...]]) -> list[int]:
    """The ids of rows of (id, value), by value from high to low, then by id."""
    known = sorted((r for r in sorted(rows) if r[1] is not None), key=lambda r: r[1])
    groups = [list(group) for _, group in groupby(known, key=lambda r: r[1])]
    return [r[0] for group in reversed(groups) for r in group] + sorted(
        r[0] for r in rows if r[1] is None
    )


@pytest.mark.parametrize("ranked", (False, True), ids=("plain", "qualify"))
@pytest.mark.parametrize("value", ORDERED_VALUES)
def test_a_computed_order_key_sorts_as_its_value(
    tmp_path: Path, value: str, ranked: bool
) -> None:
    """By the name of its output, by a repeat of its expression, or shown by no
    output."""
    head = "query result:\n    from orders\n    select:\n        id\n"
    item = f"        c1 = {value}\n"
    tail = (
        "        r = row_number() window(order by id)\n    qualify r <= 6\n"
        if ranked
        else ""
    )
    forms = {
        "item": f"{head}{item}{tail}",
        "name": f"{head}{item}{tail}    order by c1 desc, id\n",
        "hidden": f"{head}{tail}    order by {value} desc, id\n",
    }
    # A conversion is no repeat of another one, and QUALIFY hides its input.
    if not (ranked and value == "Float(amount)"):
        forms["repeat"] = f"{head}{item}{tail}    order by {value} desc, id\n"
    results = {}
    for name, body in forms.items():
        status, document = emit(
            tmp_path / name, body, _ranges(amount=(-10, 10), id=(0, 100))
        )
        assert status == "VERIFIED", document
        results[name] = _groups(document["sql"], ORDER_ROWS)
        if name == "name":
            assert " ORDER BY 2 " in document["sql"]
    rows = [row[:2] for row in results.pop("item")]
    assert len(rows) == (6 if ranked else 7)
    expected = _descending(rows)
    for found in results.values():
        assert [row[0] for row in found] == expected


_LATE = "amount + (1 if id > least else -20)"
_WORD = "amount + (20 if note == word else 0)"


@pytest.mark.parametrize(
    ("body", "values", "reads", "ranked"),
    [
        # Only the key reads the parameter.
        (
            f"    select id\n    order by {_LATE}",
            [3],
            [1],
            lambda r: r[1] - 21 * (r[0] < 4),
        ),
        (
            f"    where amount > least\n    select id\n    order by {_LATE}",
            [3],
            [2],
            lambda r: r[1] - 21 * (r[0] < 4) if r[1] > 3 else None,
        ),
        (
            f"    select id\n    order by {_WORD}",
            ["b"],
            [1],
            lambda r: r[1] + 20 * (r[2] == "b"),
        ),
        (
            "    select id\n    order by coalesce(note, word)",
            ["azz"],
            [1],
            lambda r: r[2] or "azz",
        ),
        # The name of an output reads its position, and the hidden key a parameter.
        (
            f"    select:\n        id\n        c = {_LATE}\n"
            f"    order by c desc, {_WORD}",
            [3, "b"],
            [1, 1],
            lambda r: r[1] - 21 * (r[0] < 4),
        ),
    ],
)
def test_an_order_key_reads_a_parameter(
    tmp_path: Path,
    body: str,
    values: list[Any],
    reads: list[int],
    ranked: Callable[[tuple[Any, ...]], Any],
) -> None:
    names = [n for n in ("least: Int", "word: Text") if n.split(":")[0] in body]
    status, document = emit(
        tmp_path,
        f"query result({', '.join(names)}):\n    from orders\n{body} desc, id\n",
        _ranges(amount=(-10, 10)),
    )
    assert status == "VERIFIED", document
    uses = [use["owner"]["parameter"] for use in document["parameter_uses"]]
    assert [uses.count(at) for at in range(len(names))] == reads
    assert [len(p["reads"]) for p in document["parameters"]] == reads
    found = _groups(document["sql"], ORDER_ROWS, values)
    kept = [(r[0], ranked(r)) for r in ORDER_ROWS]
    assert [row[0] for row in found] == _descending(
        [row for row in kept if row[1] is not None]
    )


@pytest.mark.parametrize(
    ("tail", "ordered"),
    [
        (
            "    left join customers on orders.id == customers.id\n"
            "    select:\n        id = orders.id\n        k = orders.amount\n",
            "2",
        ),
        (
            "    left join customers on orders.id == customers.id\n"
            "    select:\n        id = orders.id\n        k = customers.name\n",
            "2 COLLATE BINARY",
        ),
        (
            "    left join customers on orders.id == customers.id\n"
            "    select:\n        id = orders.id\n        k = -orders.amount\n",
            "2",
        ),
        (
            "    select:\n        id\n        k = amount\n"
            "        r = row_number() window(order by id)\n    qualify r <= 5\n",
            "2",
        ),
        (
            "    select:\n        id\n        k = note\n"
            "        r = row_number() window(order by id)\n    qualify r <= 5\n",
            "2 COLLATE BINARY",
        ),
    ],
)
def test_an_output_name_orders_by_the_output(
    tmp_path: Path, tail: str, ordered: str
) -> None:
    document = joined_contract()
    document["sources"][0]["fields"][1]["representation"]["domain"].update(
        min="-10", max="10"
    )
    status, document = emit(
        tmp_path,
        f"query result:\n    from orders\n{tail}    order by k desc, "
        + ("id\n" if "qualify" in tail else "orders.id\n"),
        document,
        JOINED_HEADER,
    )
    assert status == "VERIFIED", document
    assert f" ORDER BY {ordered} DESC NULLS LAST, " in document["sql"]
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE orders (id, amount, note, ok, price)")
        connection.executemany("INSERT INTO orders VALUES (?, ?, ?, ?, ?)", ORDER_ROWS)
        connection.execute("CREATE TABLE customers (id, name, vip, rate)")
        connection.executemany(
            "INSERT INTO customers VALUES (?, ?, 1, 1.0)",
            [(1, "b"), (3, "B"), (4, "c")],
        )
        rows = connection.execute(document["sql"]).fetchall()
    assert len(rows) == (5 if "qualify" in tail else 7)
    assert len({row[1] for row in rows}) > 2
    assert [row[0] for row in rows] == _descending([row[:2] for row in rows])


# EN-11: backward asof JOINs: the latest joined time of each earlier key and time, then every joined row of it.
ASOF_HEADER = """shape Order:
    id: Int
    product: Text | None
    region: Int
    ordered_at: Timestamp | None
    code: UUID | None

shape Price:
    id: Int
    product: Text
    region: Int
    valid_from: Timestamp
    code: UUID
    price_key = unique(product, region, valid_from)
    moment = unique(valid_from)
    code_key = unique(code, valid_from)

shape Region:
    id: Int
    name: Text | None

source orders: Order = sqlite.table("orders")
source prices: Price = sqlite.table("prices")
source regions: Region = sqlite.table("regions")
"""
_ORDER_FIELDS = (
    ("id", "Int", False),
    ("product", "Text", True),
    ("region", "Int", False),
    ("ordered_at", "Timestamp", True),
    ("code", "UUID", True),
)
_PRICE_FIELDS = (
    ("id", "Int", False),
    ("product", "Text", False),
    ("region", "Int", False),
    ("valid_from", "Timestamp", False),
    ("code", "UUID", False),
)


def asof_contract(*others: str) -> dict[str, Any]:
    fields = {
        "orders": _ORDER_FIELDS,
        "prices": _PRICE_FIELDS,
        "regions": (("id", "Int", False), ("name", "Text", True)),
    }
    names = ("orders", "prices", *others)
    return sqlite.contract(*(sqlite.source_entry(n, fields[n]) for n in names))


# Two keys, one of them written from the joined side.
ASOF_KEYS = """query result:
    from orders
    let p = prices
    asof left join p on p.product == orders.product and orders.region == p.region and orders.ordered_at >= p.valid_from
    select:
        orders.id
        price = p.id
"""
# No key, after a LEFT JOIN and before an INNER JOIN.
ASOF_CHAIN = """query result:
    from orders
    let r = regions
    let p = prices
    let q = regions
    left join r on r.id == orders.region
    asof inner join p on p.valid_from <= orders.ordered_at
    inner join q on q.id == p.region
    select:
        orders.id
        r.name
        price = p.id
"""
# One row where SQLite expects eight.
_EIGHT = (
    "CROSS JOIN (SELECT 1 FROM (VALUES (1), (1), (1), (1), (1), (1), (1), (1)) "
    "LIMIT 1 + 0) "
)
ASOF_KEYS_SQL = (
    "SELECT `s0`.`id` AS `id`, `s1`.`id` AS `price` FROM `main`.`orders` AS `s0` "
    f"{_EIGHT}CROSS JOIN (SELECT `s1`.`id` AS `id`, `s1`.`product` AS `product`, `s1`.`region` "
    "AS `region`, `s1`.`valid_from` AS `valid_from`, `w`.`k0` AS `k0`, `w`.`k1` AS "
    "`k1`, `w`.`t` AS `t` FROM (SELECT `u`.`k0` AS `k0`, `u`.`k1` AS `k1`, `u`.`t` AS "
    "`t`, `u`.`side` AS `side`, MAX(`u`.`rt` COLLATE BINARY) OVER (PARTITION BY "
    "`u`.`k0` COLLATE BINARY, `u`.`k1` ORDER BY `u`.`t` COLLATE BINARY, `u`.`side` "
    "ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS `best` FROM (SELECT "
    "DISTINCT `s0`.`product` COLLATE BINARY AS `k0`, `s0`.`region` AS `k1`, CASE WHEN "
    "`s0`.`product` IS NOT NULL AND `s0`.`region` IS NOT NULL THEN `s0`.`ordered_at` "
    "END COLLATE BINARY AS `t`, NULL AS `rt`, 1 AS `side` FROM `main`.`orders` AS "
    "`s0` UNION ALL SELECT `s1`.`product`, `s1`.`region`, `s1`.`valid_from`, "
    "`s1`.`valid_from`, 0 FROM `main`.`prices` AS `s1` INNER JOIN (SELECT "
    "`s0`.`product` AS `k0`, `s0`.`region` AS `k1`, MAX(`s0`.`ordered_at` COLLATE "
    "BINARY) AS `hi` FROM `main`.`orders` AS `s0` WHERE `s0`.`product` IS NOT NULL "
    "AND `s0`.`region` IS NOT NULL AND `s0`.`ordered_at` IS NOT NULL GROUP BY "
    "`s0`.`product` COLLATE BINARY, `s0`.`region`) AS `lb` ON `s1`.`product` COLLATE "
    "BINARY = `lb`.`k0` AND `s1`.`region` = `lb`.`k1` AND `s1`.`valid_from` COLLATE "
    "BINARY <= `lb`.`hi`) AS `u`) AS `w` LEFT JOIN (SELECT `s1`.`id` AS `id`, "
    "`s1`.`product` AS `product`, `s1`.`region` AS `region`, `s1`.`valid_from` AS "
    "`valid_from` FROM `main`.`prices` AS `s1` INNER JOIN (SELECT `s0`.`product` AS "
    "`k0`, `s0`.`region` AS `k1`, MAX(`s0`.`ordered_at` COLLATE BINARY) AS `hi` FROM "
    "`main`.`orders` AS `s0` WHERE `s0`.`product` IS NOT NULL AND `s0`.`region` IS "
    "NOT NULL AND `s0`.`ordered_at` IS NOT NULL GROUP BY `s0`.`product` COLLATE "
    "BINARY, `s0`.`region`) AS `lb` ON `s1`.`product` COLLATE BINARY = `lb`.`k0` AND "
    "`s1`.`region` = `lb`.`k1` AND `s1`.`valid_from` COLLATE BINARY <= `lb`.`hi` "
    "LIMIT -1) AS `s1` ON `s1`.`product` COLLATE BINARY = `w`.`k0` AND `s1`.`region` "
    "= `w`.`k1` AND `s1`.`valid_from` COLLATE BINARY = `w`.`best` WHERE `w`.`side` <> "
    "0 LIMIT -1) AS `s1` ON `s1`.`k0` COLLATE BINARY IS `s0`.`product` AND `s1`.`k1` "
    "IS `s0`.`region` AND `s1`.`t` COLLATE BINARY IS CASE WHEN `s0`.`product` IS NOT "
    "NULL AND `s0`.`region` IS NOT NULL THEN `s0`.`ordered_at` END"
)
ASOF_CHAIN_SQL = (
    "SELECT `s0`.`id` AS `id`, `s1`.`name` AS `name`, `s2`.`id` AS `price` FROM "
    "`main`.`orders` AS `s0` LEFT JOIN `main`.`regions` AS `s1` ON `s1`.`id` = "
    f"`s0`.`region` {_EIGHT}CROSS JOIN (SELECT `s2`.`id` AS `id`, `s2`.`region` AS `region`, "
    "`s2`.`valid_from` AS `valid_from`, `w`.`t` AS `t` FROM (SELECT `u`.`t` AS `t`, "
    "`u`.`side` AS `side`, MAX(`u`.`rt` COLLATE BINARY) OVER (ORDER BY `u`.`t` "
    "COLLATE BINARY, `u`.`side` ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS "
    "`best` FROM (SELECT DISTINCT `s0`.`ordered_at` COLLATE BINARY AS `t`, NULL AS "
    "`rt`, 1 AS `side` FROM `main`.`orders` AS `s0` LEFT JOIN `main`.`regions` AS "
    "`s1` ON `s1`.`id` = `s0`.`region` WHERE `s0`.`ordered_at` IS NOT NULL UNION ALL "
    "SELECT `s2`.`valid_from`, `s2`.`valid_from`, 0 FROM `main`.`prices` AS `s2` "
    "INNER JOIN (SELECT MAX(`s0`.`ordered_at` COLLATE BINARY) AS `hi` FROM "
    "`main`.`orders` AS `s0` LEFT JOIN `main`.`regions` AS `s1` ON `s1`.`id` = "
    "`s0`.`region` WHERE `s0`.`ordered_at` IS NOT NULL) AS `lb` ON `s2`.`valid_from` "
    "COLLATE BINARY <= `lb`.`hi`) AS `u`) AS `w` CROSS JOIN (SELECT `s2`.`id` AS "
    "`id`, `s2`.`region` AS `region`, `s2`.`valid_from` AS `valid_from` FROM "
    "`main`.`prices` AS `s2` INNER JOIN (SELECT MAX(`s0`.`ordered_at` COLLATE BINARY) "
    "AS `hi` FROM `main`.`orders` AS `s0` LEFT JOIN `main`.`regions` AS `s1` ON "
    "`s1`.`id` = `s0`.`region` WHERE `s0`.`ordered_at` IS NOT NULL) AS `lb` ON "
    "`s2`.`valid_from` COLLATE BINARY <= `lb`.`hi` LIMIT -1) AS `s2` ON "
    "`s2`.`valid_from` COLLATE BINARY = `w`.`best` WHERE `w`.`side` <> 0 LIMIT -1) AS "
    "`s2` ON `s2`.`t` COLLATE BINARY IS `s0`.`ordered_at` CROSS JOIN (SELECT 1) "
    "INNER JOIN `main`.`regions` AS `s3` ON `s3`.`id` = `s2`.`region`"
)


@pytest.mark.parametrize(
    ("body", "others", "sql", "nullable"),
    [
        (ASOF_KEYS, (), ASOF_KEYS_SQL, (False, True)),
        (ASOF_CHAIN, ("regions",), ASOF_CHAIN_SQL, (False, True, False)),
    ],
    ids=["keys", "chain"],
)
def test_asof_joins_emit_their_sql(
    tmp_path: Path,
    body: str,
    others: tuple[str, ...],
    sql: str,
    nullable: tuple[bool, ...],
) -> None:
    status, document = emit(tmp_path, body, asof_contract(*others), ASOF_HEADER)
    assert (status, document.get("sql")) == ("VERIFIED", sql), document
    assert tuple(c["nullable"] for c in document["columns"]) == nullable
    ranges = document["ranges"]
    assert [r["start"] for r in ranges] == [0] + [r["end"] for r in ranges[:-1]]
    assert ranges[-1]["end"] == len(sql.encode("utf-8"))


@pytest.mark.parametrize("rules", ["v2", "off"])
@pytest.mark.parametrize("name", ["TRUE", "false", "kept"])
def test_a_column_called_true_is_read_through_a_derived_table(
    tmp_path: Path, name: str, rules: str
) -> None:
    """SQLite names such a column of a derived table by its place, as `column1`."""
    prices = asof_contract()
    columns = {field["name"]: field for field in prices["sources"][1]["fields"]}
    columns["region"]["column"] = name
    columns["id"]["column"] = f"{name}_"
    root = tmp_path / "asof"
    root.mkdir()
    body = f"{ASOF_KEYS}        p.region\n"
    status, document = emit(root, body, prices, ASOF_HEADER, rewrite_rules=rules)
    assert status == "VERIFIED", details(document)
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE orders (id, product, region, ordered_at, code)")
        database.execute(
            f"CREATE TABLE prices (`{name}_`, product, `{name}`, valid_from, code)"
        )
        days = [f"2024-01-0{day} 00:00:00.000000" for day in range(1, 5)]
        orders = [(1, "a", 5, days[1]), (2, "a", 5, days[0]), (3, "b", 6, days[3])]
        database.executemany("INSERT INTO orders VALUES (?, ?, ?, ?, NULL)", orders)
        priced = [(10, "a", 5, days[1]), (11, "b", 6, days[2]), (12, "b", 7, days[2])]
        database.executemany("INSERT INTO prices VALUES (?, ?, ?, ?, x'')", priced)
        rows = sorted(database.execute(document["sql"]))
        assert rows == [(1, 10, 5), (2, None, None), (3, 11, 6)]

    ranked = sqlite.contract()
    ranked["sources"][0]["fields"][2]["column"] = name
    body = (
        'query result:\n    from orders\n    where note != "c"\n    group by note\n'
        "    select note, f = first(amount, order by id), m = max(amount)\n"
        '    having note > ""\n    order by note\n'
    )
    status, document = emit(tmp_path, body, ranked, rewrite_rules=rules)
    assert status == "VERIFIED", details(document)
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute(f"CREATE TABLE orders (id, amount, `{name}`, ok, price)")
        rows = [*COMPUTED_ROWS, (0, 9, "c", 1, 1.0)]
        database.executemany("INSERT INTO orders VALUES (?, ?, ?, ?, ?)", rows)
        assert database.execute(document["sql"]).fetchall() == [
            ("a", 3, 3),
            ("b", 7, 7),
        ]


@pytest.mark.parametrize("key", ["product", "region"])
def test_an_asof_join_compares_text_and_times_by_their_bytes(
    tmp_path: Path, key: str
) -> None:
    """Each comparison, order, partition, group and `MAX` of a `Text` or civil value of the
    form writes `COLLATE BINARY`, and none of an `Int` does."""
    body = ASOF_KEYS.replace(
        "p.product == orders.product and orders.region == p.region",
        f"p.{key} == orders.{key}",
    )
    status, document = emit(tmp_path, body, asof_contract(), ASOF_HEADER)
    assert status == "VERIFIED", document
    sql, text = document["sql"], key == "product"
    tests = re.findall(
        r"`(\w+)`( COLLATE BINARY)? (=|<=|IS) (?:`s0`|`lb`|`w`|CASE)", sql
    )
    assert [(name, operator) for name, _, operator in tests] == [
        *((key, "="), ("valid_from", "<=")) * 2,
        *((key, "="), ("valid_from", "=")),
        *(("k0", "IS"), ("t", "IS")),
    ]
    assert [bool(collate) for _, collate, _ in tests] == [text, True] * 4, sql
    for clause in (
        "SELECT DISTINCT `s0`.`{}`",
        "PARTITION BY `u`.`k0`",
        "GROUP BY `s0`.`{}`",
    ):
        assert (clause.format(key) + " COLLATE BINARY" in sql) == text, sql
    # An earlier time whose key is None finds nothing, and counts as None.
    time = f"CASE WHEN `s0`.`{key}` IS NOT NULL THEN `s0`.`ordered_at` END"
    assert f"{time} COLLATE BINARY AS `t`" in sql
    assert sql.endswith(f" IS {time}")
    assert "ORDER BY `u`.`t` COLLATE BINARY, `u`.`side` ROWS" in sql
    latest = re.findall(r"MAX\(`(\w+`\.`\w+)` COLLATE BINARY\)", sql)
    hi = "s0`.`ordered_at"
    assert latest == ["u`.`rt", hi, hi] and sql.count("MAX(") == 3


@pytest.mark.parametrize(
    ("where", "moved"),
    [
        ("orders.id == 7", "(`s0`.`id` = 7)"),
        ('orders.product == "a" or orders.region < 3', None),
        ("any(r.id == orders.region for r in regions)", "EXISTS"),
        # These read the price, or could fail for an order that another test drops.
        ("p.id > 3", ""),
        ("orders.id + 1 > 4", ""),
        # SQLite chose another plan with the test in the window, and ran the quotient for a price that
        # no order takes.
        ("orders.id == 7 and 10 / p.id > 1", ""),
    ],
    ids=["one", "or", "any", "price", "sum", "beside a quotient"],
)
def test_an_asof_join_reads_only_the_rows_that_a_test_keeps(
    tmp_path: Path, where: str, moved: str | None
) -> None:
    """The window and both reads for the last time of a key have the test; the row itself is
    still tested where the query does it."""
    body = ASOF_KEYS.replace("    select:", f"    where {where}\n    select:")
    status, document = emit(tmp_path, body, asof_contract("regions"), ASOF_HEADER)
    assert status == "VERIFIED", document
    window, _, after = document["sql"].rpartition(" LIMIT -1) AS `s1` ON ")
    if moved is None:
        moved = "((`s0`.`product` COLLATE BINARY = 'a') OR ((+`s0`.`region`) < 3))"
    assert window.count(moved or "WHERE (") == (3 if moved else 0)
    assert after.count(" WHERE ") == 1 + after.count("EXISTS")


@pytest.mark.parametrize(
    ("test", "read"),
    [
        ("orders.region > 2", "((+`s0`.`region`) > 2)"),
        ("2 <= orders.region <= 5", "((+`s0`.`region`) BETWEEN 2 AND 5)"),
        (
            "orders.region < 2 or orders.region == 3",
            "(((+`s0`.`region`) < 2) OR (`s0`.`region` = 3))",
        ),
        ("orders.id in (2, 5)", "(`s0`.`id` IN (2, 5))"),
        ("orders.product is None", "(`s0`.`product` IS NULL)"),
        (
            "any(r.id == orders.region and r.id > 1 for r in regions)",
            "EXISTS (SELECT 1 FROM `main`.`regions` AS `s2` WHERE (`s2`.`id` = `s0`.`region`) AND (`s2`.`id` > 1))",
        ),
    ],
    ids=["one bound", "two bounds", "or", "values", "none", "any"],
)
def test_the_window_of_an_asof_join_looks_up_no_range_by_an_index(
    tmp_path: Path, test: str, read: str
) -> None:
    """SQLite takes a range for few rows and looks each up, which takes longer than to read the
    table where most rows pass. The `+` keeps it from that; the query's own test has none."""
    body = ASOF_KEYS.replace("    select:", f"    where {test}\n    select:")
    status, document = emit(tmp_path, body, asof_contract("regions"), ASOF_HEADER)
    assert status == "VERIFIED", document
    window, _, after = document["sql"].rpartition(" LIMIT -1) AS `s1` ON ")
    assert window.count(f" AND {read}") + window.count(f" WHERE {read}") == 3
    own = read.replace("(+`s0`.`region`)", "`s0`.`region`")
    assert own[1:-1] in after and "+" not in after


_CODE = "left join o on o.code == orders.code\n    "
_REGION = "left join regions on regions.id == o.region\n    "


@pytest.mark.parametrize(
    ("joins", "test", "few"),
    [
        (_CODE, "orders.id > 2", False),
        (_CODE, "orders.id != 2", False),
        (_CODE, "orders.id not in (2, 5)", False),
        (_CODE, "orders.id == 2 or orders.id > 5", False),
        (_CODE, "orders.id == 2 or orders.id in (5, 7)", True),
        (_CODE, "orders.id == 2 and orders.id != 3", True),
        (_CODE, "orders.region != 2", True),
        (_CODE, "orders.region > orders.id", False),
        # SQLite leaves out a LEFT JOIN that nothing else reads, and does not read its columns.
        (_CODE, "orders.code is not None", False),
        (_CODE, "o.code is not None", False),
        (_CODE.replace("left", "inner"), "orders.code is not None", True),
        (_CODE + _REGION, "orders.code is not None", False),
        (_CODE + _REGION, "o.region > 2", False),
        (_CODE + _REGION.replace("left", "inner"), "orders.code is not None", True),
        (_CODE + _REGION.replace("left", "inner"), "o.region > 2", True),
    ],
)
def test_the_window_of_an_asof_join_reads_another_column_only_for_few_rows(
    tmp_path: Path, joins: str, test: str, few: bool
) -> None:
    """SQLite reads the keys and the time from an index that has them, and for another column each row
    of the table, which takes longer than the window where most rows pass."""
    body = ASOF_KEYS.replace(
        "    asof left join",
        f"    let o = orders\n    {joins}asof left join",
    ).replace("    select:", f"    where {test}\n    select:")
    status, document = emit(tmp_path, body, asof_contract("regions"), ASOF_HEADER)
    assert status == "VERIFIED", document
    asof = joins.count("join") + 1
    window, _, after = document["sql"].rpartition(f" LIMIT -1) AS `s{asof}` ON ")
    assert after.count(" WHERE ") == 1
    own = after.partition(" WHERE ")[2].partition(") AND (")[0].strip("()")
    assert re.sub(r"\(\+(`s\d`\.`\w+`)\)", r"\1", window).count(own) == 3 * few


def test_the_window_of_an_asof_join_reads_the_columns_of_a_left_join_for_its_key(
    tmp_path: Path,
) -> None:
    body = ASOF_KEYS.replace("orders.region == p.region", "o.region == p.region")
    body = body.replace(
        "    asof left join", f"    let o = orders\n    {_CODE}asof left join"
    ).replace("    select:", "    where orders.code is not None\n    select:")
    status, document = emit(tmp_path, body, asof_contract(), ASOF_HEADER)
    assert status == "VERIFIED", document
    window = document["sql"].rpartition(" LIMIT -1) AS `s2` ON ")[0]
    assert window.count("(`s0`.`code` IS NOT NULL)") == 3


# What can fail in a statement whose last query tests `id`, and whether that test moves.
_BESIDE = {
    "nothing": ("orders.id", "price is not None", "id", True),
    "the value of a test": ("10 / orders.id", "price is not None", "id", False),
    "a test": ("orders.id", "10 / id > 1", "id", False),
    "a value beside": ("orders.id", "price is not None", "10 / id", False),
}


@pytest.mark.parametrize("case", _BESIDE)
def test_no_test_of_a_later_query_moves_where_the_statement_could_then_fail(
    tmp_path: Path, case: str
) -> None:
    code, test, beside, moved = _BESIDE[case]
    first = ASOF_KEYS.replace("query result:", "query first:")
    first = first.replace("    select:\n", f"    select:\n        code = {code}\n")
    body = (
        "query others:\n    from regions\n"
        f"    select:\n        id\n        part = {beside}\n\n"
        f"{first}\nquery chosen:\n    from first\n    where {test}\n"
        "    select:\n        id\n        code\n\n"
        "query result:\n    from chosen\n    left join others on others.id == chosen.id\n"
        "    where chosen.code == 7\n    select:\n        chosen.id\n        others.part\n"
    )
    status, document = emit(tmp_path, body, asof_contract("regions"), ASOF_HEADER)
    assert status == "VERIFIED", document
    window = (
        document["sql"].partition(" OVER (")[2].rpartition(" LIMIT -1) AS `s1` ON ")[0]
    )
    assert ("= 7" in window) == moved


@pytest.mark.parametrize("test", ["r.id > 2", "10 / r.id > 2"])
def test_no_test_moves_beside_a_value_that_looks_for_rows_by_one_that_can_fail(
    tmp_path: Path, test: str
) -> None:
    value = f"any(r.id == orders.region and {test} for r in regions)"
    first = ASOF_KEYS.replace("query result:", "query first:")
    first = first.replace("    select:\n", f"    select:\n        found = {value}\n")
    body = f"{first}\nquery result:\n    from first\n    where id == 7\n"
    body += "    select:\n        id\n        found\n"
    status, document = emit(tmp_path, body, asof_contract("regions"), ASOF_HEADER)
    assert status == "VERIFIED", document
    relation = document["sql"].rpartition(") SELECT ")[0]
    assert ("`id` = 7" in relation) == ("/" not in test)


def test_a_test_of_a_value_that_can_fail_is_no_test_of_the_window(
    tmp_path: Path,
) -> None:
    """And nor is any other test of that statement."""
    body = (
        "query shares:\n    from orders\n    select:\n        id\n        region\n"
        "        product\n        ordered_at\n        share = 10 / id\n\n"
    )
    asof = ASOF_KEYS.replace("orders", "shares")
    body += asof.replace(
        "    select:", "    where shares.id > 0 and share > 2\n    select:"
    )
    status, document = emit(tmp_path, body, asof_contract(), ASOF_HEADER)
    assert status == "VERIFIED", document
    window, _, after = document["sql"].rpartition(" LIMIT -1) AS `s1` ON ")
    assert (window.count(" > 2)"), after.count(" > 2)")) == (0, 1)
    assert (window.count(" > 0)"), after.count(" > 0)")) == (0, 1)


@pytest.mark.parametrize("form", ["asof", "or"])
def test_a_statement_past_a_limit_has_each_test_once(tmp_path: Path, form: str) -> None:
    """The tests that stand there again take the document past its limit, and those of the query do
    not."""
    ids = ", ".join(str(10_000_000 + n) for n in range(8_000))
    if form == "asof":
        body = ASOF_KEYS.replace(
            "    select:", f"    where orders.id in ({ids})\n    select:"
        )
    else:
        where = f"(p.region == 1 and orders.id in ({ids})) or (p.region == 2 and orders.id in ({ids}))"
        body = _GROUPS.format(on="p.id == orders.region", where=where)
    status, document = emit(tmp_path, body, asof_contract(), ASOF_HEADER)
    assert status == "VERIFIED", document
    assert document["sql"].count("10000007") == (1 if form == "asof" else 2)


def test_an_any_over_a_table_of_the_program_stays_behind_an_asof_join(
    tmp_path: Path,
) -> None:
    """A row of `shares` can fail, also for an order that the JOIN drops."""
    test = "    where any(s.id == orders.region for s in shares)\n"
    body = "query shares:\n    from regions\n    where 10 / id > 1\n    select id\n\n"
    body += ASOF_KEYS.replace("    select:", test + "    select:")
    status, document = emit(tmp_path, body, asof_contract("regions"), ASOF_HEADER)
    assert status == "VERIFIED", document
    window, _, after = document["sql"].rpartition(" LIMIT -1) AS `s1` ON ")
    assert (window.count("EXISTS ("), after.count("EXISTS (")) == (0, 1)


@pytest.mark.parametrize("join", ["right", "full"])
def test_a_later_join_that_adds_rows_keeps_each_test_after_an_asof_join(
    tmp_path: Path, join: str
) -> None:
    """It returns rows without the earlier inputs, for which the test is true here."""
    body = ASOF_CHAIN.replace("inner join q", f"{join} join q").replace(
        "    select:", "    where orders.id is None or orders.id == 7\n    select:"
    )
    status, document = emit(tmp_path, body, asof_contract("regions"), ASOF_HEADER)
    assert status == "VERIFIED", document
    assert document["sql"].count("`id` = 7") == 1


@pytest.mark.parametrize(
    ("between", "reader", "test", "moved"),
    [
        ("", "", "id == 7", True),
        # The window does not read the ids, and most of them can pass.
        ("", "", "id > 7", False),
        # And nor does it beside an `==` that stays, of the price.
        ("", "", "id > 7 and first.price == 3", False),
        ("", "", "id > 7 and first.region == 3", True),
        ("    order by orders.id\n    limit 9\n", "", "id == 7", False),
        (
            "",
            "    let f = first\n    left join f on f.id == first.id\n",
            "id == 7",
            False,
        ),
    ],
    ids=[
        "alone",
        "a range",
        "beside a later value",
        "beside a value",
        "limit",
        "two readers",
    ],
)
def test_the_test_of_a_later_query_stands_in_the_relation_of_an_asof_join(
    tmp_path: Path, between: str, reader: str, test: str, moved: bool
) -> None:
    first = ASOF_KEYS.replace("query result:", "query first:")
    first += "        orders.region\n" + between
    header = ASOF_HEADER.replace(
        "    code: UUID | None\n",
        "    code: UUID | None\n    order_key = unique(id)\n",
        1,
    )
    body = f"{first}\nquery result:\n    from first\n{reader}    where first.{test}\n"
    body += "    select:\n        first.id\n        first.price\n"
    status, document = emit(tmp_path, body, asof_contract(), header)
    assert status == "VERIFIED", document
    relation, _, last = document["sql"].rpartition(") SELECT ")
    test = test.partition(" and ")[0].removeprefix("id ").replace("==", "=")
    found = (f"`id` {test}" in relation, f"`c0` {test}" in last)
    assert found == (moved, not moved)


@pytest.mark.parametrize("value", ["id == 5", "price == 5"])
def test_a_later_test_stands_beside_the_one_that_finds_few(
    tmp_path: Path, value: str
) -> None:
    """In the query of the first asof JOIN, or in that of the second, which alone has the first price
    before it. The ids are no column that a window else reads."""
    fields = "".join(
        f"        orders.{name}\n" for name in ("product", "region", "ordered_at")
    )
    second = ASOF_KEYS.replace("orders", "first").replace("price = p.id", "price")
    body = ASOF_KEYS.replace("query result:", "query first:") + fields
    body += "\n" + second.replace("query result:", "query second:")
    body += "        last = p.id\n\nquery result:\n    from second\n"
    body += f"    where {value} and id != 42\n    select:\n        id\n        last\n"
    status, document = emit(tmp_path, body, asof_contract(), ASOF_HEADER)
    assert status == "VERIFIED", document
    sql = document["sql"]
    assert (sql.count(" = 5)"), sql.count(" <> 42)")) == (4, 4), sql


# Two groups of tests that share the key, of which SQLite finds no row inside the `or`.
_GROUPS = """query result:
    from orders
    let p = prices
    inner join p on {on}
    where {where}
    select:
        orders.id
        price = p.id
"""
_KEYED = (
    "(p.id == orders.region and orders.id < 3 and p.region == 1)"
    " or (p.region == 2 and p.id == orders.region and orders.id > 5)"
)


@pytest.mark.parametrize("place", ["on", "where"])
def test_each_input_of_a_join_has_the_tests_that_an_or_makes_of_it(
    tmp_path: Path, place: str
) -> None:
    """The key that both branches hold stands beside the `or`, and each input has what they test
    of it alone."""
    other = {"on": "orders.id > 0", "where": "orders.region == p.region"}[place]
    texts = {"on": other, "where": other, place: _KEYED}
    status, document = emit(
        tmp_path, _GROUPS.format(**texts), asof_contract(), ASOF_HEADER
    )
    assert status == "VERIFIED", document
    sql = document["sql"]
    key = "`s1`.`id` = `s0`.`region`"
    clause = sql.partition({"on": " ON ", "where": " WHERE "}[place])[2]
    assert clause.startswith("((") and sql.count(key) == 3
    assert "(`s0`.`id` < 3) OR (`s0`.`id` > 5)" in sql
    assert "(`s1`.`region` = 1) OR (`s1`.`region` = 2)" in sql


@pytest.mark.parametrize(
    "where",
    [
        # One input, a branch without a test of the other, and a test that can fail.
        "orders.id < 3 or orders.region == 2",
        "p.id == 1 or orders.id < 3",
        "(p.id == 1 and orders.id + 1 < 3) or (p.id == 2 and orders.id > 5)",
        "((p.id == 1 and orders.id < 3) or (p.id == 2 and orders.id > 5)) and p.id + 1 > 3",
    ],
    ids=["one input", "one each", "a sum", "beside a sum"],
)
def test_an_or_that_gives_no_input_a_test_stays_alone(
    tmp_path: Path, where: str
) -> None:
    body = _GROUPS.format(on="p.region == orders.region", where=where)
    status, document = emit(tmp_path, body, asof_contract(), ASOF_HEADER)
    assert status == "VERIFIED", document
    clause = document["sql"].partition(" WHERE ")[2]
    assert clause.count(" OR ") == 1 and clause.count("`s0`.`id` < 3") <= 1


def test_an_aggregate_of_earlier_fields_reads_an_asof_join(tmp_path: Path) -> None:
    body, _ = ASOF_KEYS.split("    select:")
    body += (
        "    group by orders.region\n    select:\n        orders.region\n"
        "        n = count(orders.id)\n        newest = max(p.id)\n"
    )
    status, document = emit(tmp_path, body, asof_contract(), ASOF_HEADER)
    _, joined = ASOF_KEYS_SQL.split(" FROM `main`.`orders` AS `s0` CROSS", 1)
    assert (status, document.get("sql")) == (
        "VERIFIED",
        "SELECT `s0`.`region` AS `region`, COUNT(`s0`.`id`) AS `n`, MAX(`s1`.`id`) AS"
        f" `newest` FROM `main`.`orders` AS `s0` CROSS{joined} GROUP BY `s0`.`region`",
    ), document


def test_an_asof_join_reads_queries_and_is_read_by_them(tmp_path: Path) -> None:
    def sql(name: str, body: str, *others: str) -> str:
        document = asof_contract(*others)
        status, found = emit(tmp_path / name, body, document, ASOF_HEADER)
        assert status == "VERIFIED", found
        return found["sql"]

    later = "\nquery result:\n    from first\n    where price > 1\n    select:\n        id\n"
    first = ASOF_KEYS.replace("query result:", "query first:")
    # SQLite may take the joined rows into the query that reads them once.
    assert sql("later", first + later) == (
        f"WITH `q0` AS ({ASOF_KEYS_SQL.replace('AS `id`', 'AS `c0`', 1).replace('AS `price`', 'AS `c1`')})"
        " SELECT `s0`.`c0` AS `id` FROM `q0` AS `s0` WHERE `s0`.`c1` > 1"
    )
    # A query with another input reads them as SQLite computed them, also through a query
    # that only selects, since SQLite would put the other input before the JOIN.
    middle = "\nquery second:\n    from first\n    select:\n        id\n        price\n"
    for name, below, joined in (("first", "", "q0"), ("second", middle, "q1")):
        for start, (one, two) in enumerate(((name, "prices"), ("prices", name))):
            reader = (
                f"\nquery result:\n    from {one}\n    inner join {two}"
                f" on {name}.price == prices.id\n    select:\n        {name}.id\n"
            )
            found = sql(f"{name}{start}", first + below + reader)
            fenced = re.findall(r"`(q\d)` AS (MATERIALIZED )?\(", found)
            assert fenced == [
                *(("q0", ""),)[: joined == "q1"],
                (joined, "MATERIALIZED "),
            ]
    # SQLite can put a query that groups between both sides of either form.
    counts = "\nquery counts:\n    from regions\n    group by id\n    select:\n        id\n        n = count()\n"
    for kind, (key, join) in product(
        ("left", "inner"), {"orders": "INNER", "p": "CROSS"}.items()
    ):
        text = ASOF_KEYS.replace("asof left", f"asof {kind}").replace(
            "    select:",
            f"    inner join counts on counts.id == {key}.region\n    select:",
        )
        found = sql(f"behind-{kind}-{key}", text + counts, "regions")
        assert f" {join} JOIN `q0` AS `s2` ON" in found
    # The form reads its earlier rows four times, so SQLite computes a query of them once,
    # but not one that a JOIN after the form reads.
    recent = (
        "query recent:\n    from orders\n    where id > 5\n    select:\n        id\n"
        "        product\n        region\n        ordered_at\n\n"
        "query areas:\n    from regions\n    select:\n        id\n        name\n\n"
    )
    body = ASOF_KEYS.replace("orders", "recent").replace(
        "    select:", "    inner join areas on areas.id == p.region\n    select:"
    )
    found = sql("earlier", recent + body, "regions")
    assert re.findall(r"`(q\d)` AS (MATERIALIZED )?\(", found) == [
        ("q0", "MATERIALIZED "),
        ("q1", ""),
    ]
    assert found.count("FROM `q0` AS `s0`") == 4 and found.count("`orders`") == 1
    body = ASOF_KEYS.replace(
        "    select:", "    where any(r.id == p.region for r in regions)\n    select:"
    )
    assert sql("any", body, "regions") == (
        f"{ASOF_KEYS_SQL} WHERE EXISTS (SELECT 1 FROM `main`.`regions` AS `s2`"
        " WHERE `s2`.`id` = `s1`.`region`)"
    )


def test_an_asof_join_matches_no_uuid_key(tmp_path: Path) -> None:
    body = ASOF_KEYS.replace(
        "p.product == orders.product and orders.region == p.region",
        "p.code == orders.code",
    )
    status, document = emit(tmp_path, body, asof_contract(), ASOF_HEADER)
    assert (status, details(document)) == (
        "BLOCKED",
        [("PIE-B1003", "join_condition_not_admitted")],
    )
    suggestion = document["blockers"][0]["suggestion"]
    assert suggestion == (
        "use cross join without on, or test the inputs that are joined so far in on. An"
        " asof join compares fields of one type (Int, Text, Bool, Date, Timestamp or"
        " Instant)"
    )
    # A field of each type that it names is a key.
    for kind in re.findall(r"[A-Z]\w+", suggestion.rpartition("(")[2]):
        entries = (
            sqlite.source_entry(name, (*fields, ("code", kind, optional)))
            for name, fields, optional in (
                ("orders", _ORDER_FIELDS[:-1], True),
                ("prices", _PRICE_FIELDS[:-1], False),
            )
        )
        header = ASOF_HEADER.replace("code: UUID", f"code: {kind}")
        status, document = emit(
            tmp_path / kind, body, sqlite.contract(*entries), header
        )
        assert status == "VERIFIED", (kind, document)


def asof_tables(*indexes: str, rows: int = 0) -> sqlite3.Connection:
    """`rows` prices of one region, each a minute after the last, and an order half a minute
    after each. One region in four has a name."""
    connection = sqlite3.connect(":memory:")
    types = {"Int": "INTEGER", "UUID": "BLOB"}
    for table, fields, second in (
        ("orders", _ORDER_FIELDS, 30),
        ("prices", _PRICE_FIELDS, 0),
    ):
        columns = ", ".join(f"{name} {types.get(t, 'TEXT')}" for name, t, _ in fields)
        connection.execute(f"CREATE TABLE {table} ({columns}) STRICT")
        moments = (
            f"2024-01-{n // 1440 + 1:02} {n // 60 % 24:02}:{n % 60:02}:{second:02}.000000"
            for n in range(rows)
        )
        connection.executemany(
            f"INSERT INTO {table} VALUES (?, 'a', 1, ?, NULL)", enumerate(moments)
        )
    connection.execute("CREATE TABLE regions (id INTEGER, name TEXT) STRICT")
    regions = ((n, None if n % 4 else "x") for n in range(rows))
    connection.executemany("INSERT INTO regions VALUES (?, ?)", regions)
    for index in indexes:
        connection.execute(index)
    return connection


@pytest.mark.parametrize("kind", ("left", "inner"))
def test_an_asof_preserves_the_index_of_an_earlier_join(
    tmp_path: Path, kind: str
) -> None:
    """The two copies of the JOIN must not count its own test as an earlier guard."""
    body = (
        "query result:\n    let t = orders\n    from facts\n"
        "    inner join t on same_value(t.id * 2, facts.id)\n"
        f"    asof {kind} join prices on facts.region == prices.region "
        "and facts.ordered_at >= prices.valid_from\n"
        "    select facts.id, matched = t.id, price = prices.id\n\n"
        "query facts:\n    from orders\n    where id >= 0\n    select id, region, ordered_at\n"
    )
    status, document = emit(tmp_path, body, asof_contract(), ASOF_HEADER)
    assert status == "VERIFIED", document
    steps = []
    for size in (1000, 4000):
        with closing(asof_tables(rows=size)) as connection:
            ticks = count()
            connection.set_progress_handler(lambda: next(ticks) < 0, 100)
            assert sorted(connection.execute(document["sql"])) == [
                (2 * i, i, 2 * i) for i in range(size // 2)
            ]
            steps.append(next(ticks))
    assert steps[1] < 7 * steps[0], (steps, document["sql"])


# How a query reads the joined rows of an asof JOIN: in the same query, or as another one.
ASOF_READERS = {
    "alone": ("", ""),
    "a value": ("    where p.id == 7\n", ""),
    "a key": ("    where p.region == 1\n", ""),
    "a value of both": ("    where p.id == orders.id\n", ""),
    "a value and a key of both": (
        '    where p.product == "a" and p.region == orders.region\n',
        "",
    ),
    # The filter finds 500 regions for each order before the JOIN finds its price.
    "a later table": (
        '    inner join regions on regions.id == p.id\n    where regions.name == "x"\n',
        "",
    ),
    "a later table, optional": (
        '    left join regions on regions.id == p.id\n    where regions.name == "x"\n',
        "",
    ),
    "a computed key": ("", "    from first\n"),
    "a filter above": ("", "    from first\n    where price == 7\n"),
    "a join": (
        "",
        "    from prices\n    inner join first on first.price == prices.id\n",
    ),
    "a join of the first input": (
        "",
        "    from first\n    inner join prices on first.price == prices.id\n",
    ),
    "a join above": (
        "",
        "    from prices\n    inner join second on second.price == prices.id\n",
    ),
}


@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize("reader", tuple(ASOF_READERS))
def test_an_asof_join_never_pairs_its_inputs_by_their_keys_alone(
    tmp_path: Path, reader: str, kind: str
) -> None:
    """2,000 orders and 2,000 prices of one region make 4,000,000 such pairs, whatever
    indexes and statistics lead SQLite to them."""
    where, above = ASOF_READERS[reader]
    body = ASOF_KEYS.replace("p.product == orders.product and ", "")
    body = body.replace("asof left", f"asof {kind}")
    body = body.replace("    select:", f"{where}    select:")
    if above:
        name = "second" if "second" in above else "first"
        body = body.replace("query result:", "query first:")
        body += (
            "\nquery second:\n    from first\n    select:\n        id\n        price\n"
        )
        body += f"\nquery result:\n{above}    select:\n        {name}.id\n        {name}.price\n"
    if reader == "a computed key":
        keyed = "query keyed:\n    from orders\n    select:\n        id\n"
        keyed += "        region = region + 0\n        ordered_at\n\nquery first:\n    from keyed\n"
        body = body.replace("query first:\n    from orders\n", keyed)
        body = body.replace("orders.", "keyed.")
    later = "join regions" in where
    contract = asof_contract(*("regions",) * later)
    status, document = emit(tmp_path, body, contract, ASOF_HEADER)
    assert status == "VERIFIED", document
    sql, bags = document["sql"], []
    region = "CREATE INDEX a ON prices(region)"
    moment = "CREATE UNIQUE INDEX b ON prices(region, valid_from)"
    others = (
        "CREATE INDEX c ON orders(region)",
        "CREATE INDEX d ON prices(id)",
        "CREATE UNIQUE INDEX e ON regions(id)",
        "CREATE INDEX f ON regions(name)",
    )
    for indexes in ((), (region,), (moment,), others, (region, moment, *others)):
        for statistics in ((), ("ANALYZE",)):
            with closing(asof_tables(*indexes, *statistics, rows=2_000)) as connection:
                steps = count(1)
                # SQLite stops at the first true answer.
                connection.set_progress_handler(lambda: next(steps) > 2_000, 1_000)
                bags.append(sorted(connection.execute(sql).fetchall()))
    assert all(bag == bags[0] for bag in bags)
    one = any(test in where + above for test in ("== 7", "p.id == 7"))
    assert len(bags[0]) == (1 if one else 500 if later else 2_000)


@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize("analyzed", ["now", "at one order"])
def test_an_asof_join_searches_its_rows_where_sqlite_expects_one_order(
    tmp_path: Path, kind: str, analyzed: str
) -> None:
    """The statistics give one order for a product, and one product has 167 of 2,000. SQLite then
    read the whole derived table for each order."""
    body = ASOF_KEYS.replace("p.product == orders.product and ", "")
    body = body.replace("asof left", f"asof {kind}")
    body = body.replace("    select:", '    where orders.product == "hot"\n    select:')
    status, document = emit(tmp_path, body, asof_contract(), ASOF_HEADER)
    assert status == "VERIFIED", document
    product = "CREATE INDEX a ON orders(product)"
    with closing(asof_tables(product, rows=2_000)) as connection:
        connection.execute("UPDATE orders SET product = iif(id % 12, 'p' || id, 'hot')")
        if analyzed == "now":
            connection.execute("ANALYZE")
        else:
            others = connection.execute("SELECT * FROM orders WHERE id > 0").fetchall()
            connection.execute("DELETE FROM orders WHERE id > 0")
            connection.execute("ANALYZE")
            connection.executemany("INSERT INTO orders VALUES (?, ?, ?, ?, ?)", others)
        steps = count(1)
        connection.set_progress_handler(lambda: next(steps) > 1_000, 1_000)
        assert len(connection.execute(document["sql"]).fetchall()) == 167


def test_the_keys_and_time_of_an_asof_join_have_names_of_their_own(
    tmp_path: Path,
) -> None:
    """SQLite reads `K1_` and `k1_` as one name."""
    prices = tuple(
        ({"valid_from": "t", "code": "K1_"}.get(name, name), kind, optional)
        for name, kind, optional in _PRICE_FIELDS
    )
    header = ASOF_HEADER.replace("valid_from", "t")
    header = header.replace("    code: UUID\n", "    K1_: UUID\n")
    header = header.replace("unique(code", "unique(K1_")
    document = sqlite.contract(
        sqlite.source_entry("orders", _ORDER_FIELDS),
        sqlite.source_entry("prices", prices),
    )
    body = ASOF_KEYS.replace("valid_from", "t").replace(
        "        price = p.id\n", "        p.t\n        p.K1_\n"
    )
    status, found = emit(tmp_path, body, document, header)
    assert status == "VERIFIED", found
    with closing(asof_tables(rows=3)) as connection:
        connection.execute("ALTER TABLE prices RENAME valid_from TO t")
        connection.execute("ALTER TABLE prices RENAME code TO K1_")
        rows = connection.execute(found["sql"]).fetchall()
    assert rows == [(n, f"2024-01-01 00:{n:02}:00.000000", None) for n in range(3)]


@pytest.mark.parametrize("joins", [60, 61, 62])
def test_an_asof_join_is_two_of_the_64_inputs(tmp_path: Path, joins: int) -> None:
    """SQLite joins at most 64 tables. The asof JOIN is two of them, and three before a JOIN."""
    lets = "".join(f"    let r{n} = regions\n" for n in range(joins))
    lines = "".join(
        f"    inner join r{n} on r{n}.id == orders.region\n" for n in range(joins)
    )
    body = ASOF_KEYS.replace("    let p = prices\n", "    let p = prices\n" + lets)
    for place, most in (("    asof", 61), ("    select:", 60)):
        path = tmp_path / place.strip(" :")
        text = body.replace(place, lines + place)
        status, document = emit(path, text, asof_contract("regions"), ASOF_HEADER)
        if joins <= most:
            assert status == "VERIFIED", document
            with closing(asof_tables()) as connection:
                assert connection.execute(document["sql"]).fetchall() == []
        else:
            assert details(document) == [
                ("PIE-B1007", "generated_structure_limit_exceeded")
            ]


@pytest.mark.parametrize("asof", [False, True])
def test_the_keys_and_time_of_an_asof_join_are_columns_more(
    tmp_path: Path, asof: bool
) -> None:
    body = ASOF_KEYS if asof else ASOF_KEYS.replace("asof left", "left")
    for columns in (5, 7, 8):
        document = asof_contract()
        limits = sqlite.statement("resource_limits", {"columns": columns})
        document["environment"].append(limits)
        path = tmp_path / str(columns)
        status, found = emit(path, body, document, ASOF_HEADER)
        assert (status == "VERIFIED") == (columns == 8 or not asof), found
        if status != "VERIFIED":
            assert details(found) == [
                ("PIE-B1007", "generated_structure_limit_exceeded")
            ]


@pytest.mark.parametrize(
    ("selection", "key", "sql"),
    [
        ("amount", "-amount", "-`s0`.`amount`"),
        ("amount", "amount + 1", "`s0`.`amount` + 1"),
        ("fee = amount * 2", "fee", "2"),
    ],
)
def test_an_integer_order_key_is_checked_without_a_range(
    tmp_path: Path, selection: str, key: str, sql: str
) -> None:
    body = f"query result:\n    from orders\n    select id, {selection}\n    order by {key} desc, id\n"
    status, document = emit(tmp_path / "bounded", body, _ranges(amount=(-10, 10)))
    assert status == "VERIFIED", document
    assert document["sql"].endswith(
        f" ORDER BY {sql} DESC NULLS LAST, `s0`.`id` ASC NULLS LAST"
    )
    status, document = emit(tmp_path / "wide", body)
    assert status == "VERIFIED", details(document)
    assert "TYPEOF" in document["sql"]
    with pytest.raises(sqlite3.OperationalError, match="integer overflow"):
        edge = INT_MIN if key == "-amount" else INT_MAX
        _groups(document["sql"], [(1, edge, None, 1, 0.0)])


# `Decimal` over its three storages (docs/spec/sqlite-project-v1.md, "Decimal").
# Inside a statement a value is its units, value * 10^scale in 64 bits.
P, R, Q = "`s0`.`price`", "`s0`.`rate`", "`s0`.`qty`"
MONEY_FROM = " FROM `main`.`orders` AS `s0`"


def _printed(units: str, places: int, first: str = "") -> str:
    """The canonical text of `units`; the texts below spell out one of each. A check stands in
    the `first` place only."""
    one = 10**places
    return (
        f"SUBSTR('-', 1, {first or units} < 0) || ABS({units} / {one}) || '.' ||"
        f" SUBSTR(ABS({units} % {one}) + {one}, 2)"
    )


def _guarded(units: str, first: str = "") -> str:
    return (
        f"(CASE TYPEOF({first or units}) WHEN 'real' THEN"
        f" json_extract('{{}}', 'Pietto Decimal overflow') ELSE {units} END)"
    )


def _money(
    tmp_path: Path, clauses: str, document: dict[str, Any] | None = None
) -> tuple[str, dict[str, Any]]:
    body = "query result:\n    from orders\n" + clauses
    document = document or sqlite.money_contract()
    return emit(tmp_path, body, document, sqlite.MONEY_HEADER)


@pytest.mark.parametrize(
    ("storage", "price", "qty"),
    [
        (
            "integer",
            "SUBSTR('-', 1, `s0`.`price` < 0) || ABS(`s0`.`price` / 100) || '.' ||"
            " SUBSTR(ABS(`s0`.`price` % 100) + 100, 2)",
            "CAST(`s0`.`qty` AS TEXT)",
        ),
        ("text", P, Q),
        (
            "real",
            _printed("CAST(ROUND(`s0`.`price` * 100.0) AS INTEGER)", 2),
            "CAST(CAST(ROUND(`s0`.`qty` * 1.0) AS INTEGER) AS TEXT)",
        ),
    ],
)
def test_a_decimal_field_reaches_the_result_as_canonical_text(
    tmp_path: Path, storage: str, price: str, qty: str
) -> None:
    clauses = "    select:\n        price\n        qty\n"
    status, document = _money(tmp_path, clauses, sqlite.money_contract(storage))
    assert (status, document.get("blockers", [])) == ("VERIFIED", [])
    assert document["sql"] == f"SELECT {price} AS `price`, {qty} AS `qty`{MONEY_FROM}"
    assert [c["representation"] for c in document["columns"]] == [
        sqlite.decimal_representation("text", 12, 2),
        sqlite.decimal_representation("text", 6, 0),
    ]


@pytest.mark.parametrize(
    ("condition", "sql"),
    [
        ("price > rate", f"({P} * 100) > {R}"),
        ("price == price", f"{P} = {P}"),
        ("qty >= 5", f"{Q} >= 5"),
        ("price >= 9", f"{P} >= 900"),
        ("id < price", f"(`s0`.`id` * 100) < {P}"),
        ("1 <= price <= qty", f"{P} BETWEEN 100 AND ({Q} * 100)"),
        ("price >= 9.99", f"{P} >= 999"),
        ("price in (0.5, 1.25)", f"{P} IN (50, 125)"),
        # A literal with more places rounds to the units that compare alike; a half equals none.
        ("not (qty == 1.5)", f"NOT ({Q} = 1.5)"),
        ("qty != 1.5", f"{Q} <> 1.5"),
        ("qty < 1.5", f"{Q} < 2"),
        ("qty <= -1.5", f"{Q} <= (-2)"),
        ("qty > 1.5", f"{Q} > 1"),
        ("qty >= -1.5", f"{Q} >= (-1)"),
        ("qty in (1.5, 2)", f"{Q} IN (1.5, 2)"),
        ("rate == 0.00001", f"{R} = 0.5"),
        # A literal of any length only compares, so it needs no units of its own.
        ("rate > 0.4999999999999999999", f"{R} > 4999"),
        ("rate < 0.5000000000000000001", f"{R} < 5001"),
        ("rate != 0.5000000000000000001", f"{R} <> 5000.5"),
    ],
)
def test_decimal_comparisons_are_exact_at_the_common_scale(
    tmp_path: Path, condition: str, sql: str
) -> None:
    clauses = f"    where {condition}\n    select:\n        id\n"
    status, document = _money(tmp_path, clauses)
    assert (status, document.get("blockers", [])) == ("VERIFIED", [])
    assert document["sql"] == f"SELECT `s0`.`id` AS `id`{MONEY_FROM} WHERE {sql}"


@pytest.mark.parametrize(
    ("value", "units", "first", "digits"),
    [
        # Proved inside 64 bits by the fields' digits: no check.
        ("price + rate", f"(({P} * 100) + {R})", "", (15, 4)),
        ("price * qty", f"({P} * {Q})", "", (18, 2)),
        ("price - 1", f"({P} - 100)", "", (13, 2)),
        ("-price", f"(-{P})", "", (12, 2)),
        ("Decimal(price, 14, 3)", f"(+({P} * 10))", "", (14, 3)),
        # Not proved: SQLite's result is an INTEGER, or a REAL past 64 bits.
        ("price * price", f"({P} * {P})", _guarded(f"{P} * {P}"), (24, 4)),
        (
            "price * price + rate",
            f"(({P} * {P}) + {R})",
            _guarded(f"({P} * {P}) + {R}", f"{_guarded(f'{P} * {P}')} + {R}"),
            (25, 4),
        ),
    ],
)
def test_decimal_arithmetic_is_checked_where_it_is_not_proved(
    tmp_path: Path, value: str, units: str, first: str, digits: tuple[int, int]
) -> None:
    status, document = _money(tmp_path, f"    select:\n        v = {value}\n")
    assert (status, document.get("blockers", [])) == ("VERIFIED", [])
    text = _printed(units, digits[1], first)
    assert document["sql"] == f"SELECT {text} AS `v`{MONEY_FROM}"
    column = document["columns"][0]
    pair = {"precision": digits[0], "scale": digits[1]}
    assert column["representation"]["domain"] == {"kind": "decimal"} | pair
    assert column["logical_type"]["parameters"] == pair


def test_signed_int_literals_keep_their_digits_beside_a_decimal(tmp_path: Path) -> None:
    status, document = _money(
        tmp_path,
        """    let k = 5
    select:
        product = price * -5
        branch = price if id == 1 else +5
        named = coalesce(price, -k)
        folded = price * -(1 + 2)
        calculated = price * -(id + 2)
""",
    )
    assert status == "VERIFIED", document
    assert [
        column["logical_type"]["parameters"]["precision"]
        for column in document["columns"]
    ] == [13, 12, 21, 13, 31]


@pytest.mark.parametrize(
    ("call", "depth"),
    [("Decimal({}, 38, 4)", 40), ("+({})", 40), ("abs({} * qty)", 8)],
)
def test_nested_decimal_calls_do_not_double_a_level(
    tmp_path: Path, call: str, depth: int
) -> None:
    """No level doubles the SQL of its operand, or the time that it takes to write it."""

    def size(levels: int) -> int:
        value = "price * price"
        for _ in range(levels):
            value = call.format(value)
        clauses = f"    where {value} > 1\n    select:\n        id\n"
        status, document = _money(tmp_path / str(levels), clauses)
        assert (status, document.get("blockers", [])) == ("VERIFIED", [])
        return len(document["sql"])

    half = depth // 2
    small, middle, large = size(2), size(2 + half), size(2 + depth)
    assert large - middle <= 4 * (middle - small), (small, middle, large)


def test_a_decimal_sum_adds_two_limbs_and_prints_the_exact_total(
    tmp_path: Path,
) -> None:
    status, document = _money(tmp_path, "    select:\n        s = sum(price)\n")
    assert (status, document.get("blockers", [])) == ("VERIFIED", [])
    h, low = (f"COALESCE(SUM({P} {op} 1000000000), 0)" for op in "/%")
    floor = f"{h} + {low} / 1000000000 - ({low} % 1000000000 < 0)"
    rest = f"({low} % 1000000000 + 1000000000) % 1000000000"
    above = f"-({h}) - {low} / 1000000000 - ({low} % 1000000000 > 0)"
    least = f"(1000000000 - {low} % 1000000000) % 1000000000"

    def digits(high: str, part: str) -> str:
        return (
            f"COALESCE(NULLIF({high}, 0) || SUBSTR({part} / 100 + 10000000, 2),"
            f" {part} / 100) || '.' || SUBSTR({part} % 100 + 100, 2)"
        )

    total = (
        f"CASE WHEN {floor} < 0 THEN '-' || {digits(above, least)}"
        f" ELSE {digits(floor, rest)} END"
    )
    assert document["sql"] == f"SELECT {total} AS `s`{MONEY_FROM}"
    domain = document["columns"][0]["representation"]["domain"]
    assert domain == {"kind": "decimal", "precision": 31, "scale": 2}


@pytest.mark.parametrize(
    "clauses",
    [
        "    group by:\n        qty\n    select:\n        qty\n"
        "        s = sum(price)\n    having s > 5\n    order by s desc\n",
        "    select:\n        n = count_distinct(price)\n        a = min(price)\n"
        "        b = max(rate)\n",
        "    select:\n        id\n        s = sum(price) window(order by id"
        " rows between 2 preceding and current row)\n"
        "        p = lag(price) window(order by price, id)\n",
        "    select distinct:\n        price\n    order by price\n",
        "    select:\n        v = coalesce(rate, price)\n",
        "    select:\n        v = price if qty > 1 else rate\n",
    ],
    ids=["grouped", "extremes", "windows", "distinct", "coalesce", "if"],
)
@pytest.mark.parametrize("storage", ["integer", "text", "real"])
def test_decimal_shapes_that_sqlite_admits(
    tmp_path: Path, storage: str, clauses: str
) -> None:
    status, document = _money(tmp_path, clauses, sqlite.money_contract(storage))
    assert (status, document.get("blockers", [])) == ("VERIFIED", [])


@pytest.mark.parametrize(
    ("declared", "storage", "digits"),
    [
        ("Decimal(16, 2)", "real", (16, 2)),
        ("Decimal(12, 2)", "integer", (12, 3)),
        ("Decimal(12, 2)", "text", (13, 2)),
    ],
    ids=["REAL over 15 digits", "scale", "precision"],
)
def test_a_decimal_field_that_its_storage_cannot_hold_is_refused(
    tmp_path: Path, declared: str, storage: str, digits: tuple[int, int]
) -> None:
    document = sqlite.contract()
    representation = sqlite.decimal_representation(storage, *digits)
    document["sources"][0]["fields"][4]["representation"] = representation
    header = sqlite.HEADER.replace("price: Float", f"price: {declared}")
    body = "query result:\n    from orders\n    select:\n        id\n"
    status, emitted = emit(tmp_path, body, document, header)
    assert (status, details(emitted)) == (
        "BLOCKED",
        [("PIE-B1002", "contract_storage_mismatch")],
    )


NINETEEN = "0.5000000000000000001"


@pytest.mark.parametrize(
    "clauses",
    [
        "    select:\n        v = rate * rate * rate * rate * rate\n",
        f"    select id\n    order by ({NINETEEN} if id < 3 else price), id\n",
        f"    select id\n    order by coalesce(rate, {NINETEEN}) desc, id\n",
        f"    where coalesce(rate, {NINETEEN}) == price\n    select id\n",
        f"    select v = Float(coalesce(rate, {NINETEEN}))\n",
        f"    select v = sign({NINETEEN})\n",
    ],
    ids=["product", "order by a branch", "order by coalesce", "where", "Float", "sign"],
)
def test_a_decimal_past_18_places_is_refused_in_every_clause(
    tmp_path: Path, clauses: str
) -> None:
    status, document = _money(tmp_path, clauses)
    assert (status, details(document)) == (
        "BLOCKED",
        [("PIE-B1002", "decimal_scale_limit_exceeded")],
    )


# id, price, rate, qty.
MONEY_ROWS = (
    (1, "9.98", "0.5000", "3"),
    (2, "9.99", None, "0"),
    (3, "-0.01", "-9.9999", "-7"),
    (4, "9999999999.99", "0.0001", "999999"),
    (5, "10.00", "1.0000", "10"),
)


@pytest.mark.parametrize(
    "test", ("same_value(x.id, orders.id * 2)", "orders.id * 2 == x.id")
)
@pytest.mark.parametrize("negated", (False, True))
@pytest.mark.parametrize(
    "guard",
    (
        "round(orders.price / 3, 2) > 0.5",
        "priced.third > 0.5",
        "any(w.id == orders.id and w.price > 1 for w in orders)",
    ),
)
def test_a_lookup_in_any_waits_for_a_guard_of_the_outer_row(
    tmp_path: Path, test: str, negated: bool, guard: str
) -> None:
    """An indexed search must not double 2**62 before the guard rules it out."""
    predicate = f"any({guard} and {test} for x in orders)"
    clause = (
        f"where not {predicate}\n    select id"
        if negated
        else f"select id, ok = {predicate}"
    )
    if "priced" in guard:
        body = (
            "query priced:\n    from orders\n    select id, third = round(price / 3, 2)\n\n"
            f"query result:\n    from priced\n    {clause.replace('orders.', 'priced.')}\n"
        )
        status, document = emit(
            tmp_path, body, sqlite.money_contract(), sqlite.MONEY_HEADER
        )
    else:
        status, document = _money(tmp_path, f"    {clause}\n")
    assert status == "VERIFIED", document
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE orders(id INTEGER PRIMARY KEY, price INTEGER, rate, qty)"
        )
        connection.executemany(
            "INSERT INTO orders VALUES (?, ?, NULL, 1)",
            [(1, 300), (2, 300), (2**62, 0)],
        )
        rows = sorted(connection.execute(document["sql"]))
    assert rows == ([(2,), (2**62,)] if negated else [(1, 1), (2, 0), (2**62, 0)])


def _money_run(
    tmp_path: Path,
    clauses: str,
    storage: str,
    rows: Sequence[tuple[Any, ...]] = MONEY_ROWS,
    before: str = "",
    source: str = "orders",
    digits: int = 12,
    command: str = "",
    first: str = "",
) -> list[tuple[Any, ...]]:
    """What SQLite returns for a query over `rows`, each `Decimal` kept in `storage` and `price` a
    `Decimal(digits, 2)`."""
    body = f"{first}query result:\n    from {source}\n{clauses}"
    contract = sqlite.money_contract(storage)
    price = contract["sources"][0]["fields"][1]["representation"]["domain"]
    price["precision"] = digits
    header = before + sqlite.MONEY_HEADER.replace("(12, 2)", f"({digits}, 2)")
    status, document = emit(tmp_path, body, contract, header)
    assert (status, document.get("blockers", [])) == ("VERIFIED", [])

    def kept(value: str | None, places: int) -> object:
        if value is None or storage == "text":
            return value
        return float(value) if storage == "real" else int(Decimal(value).scaleb(places))

    kind = sqlite.MONEY_DECLARED[storage]
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            f"CREATE TABLE orders (id INTEGER NOT NULL, price {kind} NOT NULL,"
            f" rate {kind}, qty {kind} NOT NULL) STRICT"
        )
        connection.executemany(
            "INSERT INTO orders VALUES (?, ?, ?, ?)",
            [(i, kept(p, 2), kept(r, 4), kept(q, 0)) for i, p, r, q in rows],
        )
        return connection.execute(command + document["sql"]).fetchall()


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
def test_a_guarded_decimal_sum_uses_the_declared_sqlite_storage(
    tmp_path: Path, storage: str
) -> None:
    clauses = "    select s = sum(rate), old = sum(rate) if count(rate) > 0 else None\n"
    missing = (1, "12.30", None, "2")
    for name, rows, expected in (
        ("empty", [], ("0.0000", None)),
        ("missing", [missing], ("0.0000", None)),
        (
            "mixed",
            [missing, (2, "7.25", "0.1234", "1"), (3, "1.10", "-0.0123", "4")],
            ("0.1111", "0.1111"),
        ),
    ):
        assert _money_run(tmp_path / name, clauses, storage, rows) == [expected]


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
def test_a_branch_guard_keeps_the_scale_of_the_readers_comparison(
    tmp_path: Path, storage: str
) -> None:
    chain = "".join(f"    let v{i + 1} = v{i} + v{i} - v{i}\n" for i in range(6))
    clauses = (
        f"    let v0 = 100 / id\n{chain}"
        "    select id, x = 0 if price == rate else v6\n    order by id\n"
    )
    rows = [
        (0, "1.00", "1.0000", "1"),
        (2, "1.00", "0.0100", "1"),
        (4, "1.00", None, "1"),
    ]
    assert _money_run(tmp_path, clauses, storage, rows) == [(0, 0), (2, 50), (4, 25)]


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
@pytest.mark.parametrize("shift", ["", " + 0"])
def test_sqlite_finds_a_decimal_that_a_query_reads_or_computes(
    tmp_path: Path, storage: str, shift: str
) -> None:
    """By the units in an index that it builds, not by a scan for each row."""
    before = f"query rates:\n    from orders\n    select:\n        id\n        v = rate{shift}\n\n"
    clauses = (
        "    left join rates on rates.v == orders.rate\n    select:\n        orders.id\n"
        "        other = rates.id\n        v = rates.v\n    order by orders.id\n"
    )
    found = _money_run(tmp_path, clauses, storage, before=before)
    plan = _money_run(
        tmp_path / "plan",
        clauses,
        storage,
        before=before,
        command="EXPLAIN QUERY PLAN ",
    )
    assert found == [
        (i, None if rate is None else i, rate) for i, _, rate, _ in MONEY_ROWS
    ]
    assert any("AUTOMATIC" in row[3] for row in plan), plan


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
@pytest.mark.parametrize(
    ("kind", "where"),
    [("inner", ""), ("left", "    where rates.price > orders.rate\n")],
)
def test_an_on_of_a_plain_field_and_a_computed_decimal_is_a_cross_join(
    tmp_path: Path, storage: str, kind: str, where: str
) -> None:
    body = (
        "query rates:\n    from orders\n    select id, price, v = rate\n\n"
        "query result:\n    from orders\n"
        f"    {kind} join rates on rates.id == orders.id and rates.v == orders.rate\n"
        f"{where}    select orders.id\n"
    )
    status, document = emit(
        tmp_path, body, sqlite.money_contract(storage), sqlite.MONEY_HEADER
    )
    assert status == "VERIFIED", document
    kind = kind.upper() if storage == "integer" else "CROSS"
    assert re.findall(r"(\w+) JOIN", document["sql"]) == [kind]


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
@pytest.mark.parametrize(
    ("clauses", "expected"),
    [
        (
            "    select:\n        id\n        v = price - rate\n    order by v desc, id\n",
            [
                (4, "9999999999.9899"),
                (3, "9.9899"),
                (1, "9.4800"),
                (5, "9.0000"),
                (2, None),
            ],
        ),
        (
            "    where price >= 9.99 and qty < 10.5\n    select:\n        id\n"
            "        v = price * qty\n    order by id\n",
            [(2, "0.00"), (5, "100.00")],
        ),
        # `price` has more places than the column `qty` that it is looked up in.
        (
            "    where price in keys\n    select:\n        id\n",
            [(5,)],
        ),
        (
            "    select:\n        id\n        s = sum(rate) window(order by id)\n"
            "    order by id\n",
            [
                (1, "0.5000"),
                (2, "0.5000"),
                (3, "-9.4999"),
                (4, "-9.4998"),
                (5, "-8.4998"),
            ],
        ),
        # Nothing proves that the units of the key fit 64 bits.
        (
            "    select:\n        id\n"
            "        r = rank() window(order by price * rate * qty desc)\n"
            "    order by id\n",
            [(1, 3), (2, 5), (3, 4), (4, 1), (5, 2)],
        ),
        # A SELECT before the clause computes the value that the clause tests.
        (
            "    let cost = price * rate\n    where cost > 0.09\n"
            "    select:\n        id\n        cost\n    order by id\n",
            [
                (1, "4.990000"),
                (3, "0.099999"),
                (4, "999999.999999"),
                (5, "10.000000"),
            ],
        ),
        (
            "    select:\n        id\n"
            "        s = sum(price) window(order by id)\n"
            "    qualify s > 19.965\n    order by id\n",
            [(2, "19.97"), (4, "10000000019.95"), (5, "10000000029.95")],
        ),
        (
            "    select:\n        v = sum(price) * 2\n        low = min(price)\n"
            "        n = count_distinct(price)\n",
            [("20000000059.90", "-0.01", 5)],
        ),
        # 10.00 and 1.0000 are one value in two scales, 9.99 and None are not.
        (
            "    where id in (2, 5)\n    select:\n        id\n"
            "        a = nullif(price, rate * 10)\n        b = nullif(rate, qty * 0.1)\n"
            "    order by id\n",
            [(2, "9.9900", None), (5, None, None)],
        ),
        (
            "    where id < 3\n    select:\n        id\n"
            "        a = nullif(price, None)\n        b = nullif(rate * 2, None)\n"
            "        c = nullif(0.5, None) == price\n    order by id\n",
            [(1, "9.98", "1.0000", 0), (2, "9.99", None, 0)],
        ),
        (
            "    select:\n        v = sum(price if rate > 0 else 0)\n"
            "        w = sum(price * rate if qty < 5 else None)\n"
            "        low = min(rate if id != 3 else None)\n"
            "        high = max(price if id < 4 else 1.5)\n"
            "        n = count_distinct(price if rate > 0 else None)\n",
            [("10000000019.97", "5.089999", "0.0001", "9.99", 3)],
        ),
    ],
    ids=[
        "difference",
        "filter",
        "membership",
        "running sum",
        "checked window key",
        "computed let",
        "qualify",
        "total times two",
        "nullif of two scales",
        "nullif of None",
        "conditional aggregates",
    ],
)
def test_decimal_values_are_exact_over_each_storage(
    tmp_path: Path, storage: str, clauses: str, expected: list[tuple[Any, ...]]
) -> None:
    keys = "query keys:\n    from orders\n    select:\n        qty\n\n"
    assert _money_run(tmp_path / "p", clauses, storage, before=keys) == expected


def test_a_decimal_total_past_64_bits_prints_compares_and_fails_in_arithmetic(
    tmp_path: Path,
) -> None:
    """A total of `price * price` with four places passes 2^63 units at the second row."""
    top = "9999999999.99"
    small = [(1, "9.98", None, "1"), (2, "-9.98", None, "1")]
    # 30,000,000.00 squared is 9 * 10^14, whose units are 9 * 10^18.
    large = [(i, "30000000.00", None, "2") for i in (3, 4, 5)]
    grouped = (
        "    group by:\n        qty\n    select:\n        qty\n"
        "        s = sum(price * price)\n"
    )
    rows = small + large
    clauses = grouped + "    having s > 900000000000000\n"
    assert _money_run(tmp_path / "a", clauses, "integer", rows) == [
        ("2", "2700000000000000.0000")
    ]
    clauses = grouped + "    order by s desc\n"
    assert _money_run(tmp_path / "b", clauses, "integer", rows) == [
        ("2", "2700000000000000.0000"),
        ("1", "199.2008"),
    ]
    doubled = grouped.replace("sum(price * price)", "sum(price * price) + 1")
    for name, clauses, bad in [
        ("c", doubled, rows),
        ("d", grouped, [(1, top, None, "1")]),
    ]:
        with pytest.raises(sqlite3.OperationalError, match="Pietto Decimal overflow"):
            _money_run(tmp_path / name, clauses, "integer", bad)
    assert _money_run(tmp_path / "e", doubled, "integer", small) == [("1", "200.2008")]


FEE = "FEE: Decimal(3, 2) = 0.02\n\n"


@pytest.mark.parametrize(
    "value",
    [
        "0.01",
        "-0.01",
        "0.01 + 0.01",
        "FEE",
        "Decimal(0.02, 5, 2)",
        "Decimal(2)",
        "2",
        "True",
    ],
)
def test_an_order_by_of_a_constant_output_sorts_nothing(
    tmp_path: Path, value: str
) -> None:
    """SQLite reads an integer key as the number of a result column, and the units of a small
    constant are such an integer."""
    clauses = (
        f"    select:\n        price\n        id\n        v = {value}\n"
        "    order by v, id desc\n    limit 2\n"
    )
    rows = _money_run(tmp_path / "p", clauses, "integer", before=FEE)
    assert [row[1] for row in rows] == [5, 4]


@pytest.mark.parametrize(
    "key",
    [
        "0.02",
        "(-0.02)",
        "0.01 + 0.01",
        "(-FEE)",
        "Decimal(2)",
        "(-2)",
        "+2",
        "(-(-1))",
        # SQLite's parser makes an integer of each of these.
        '"a" is None',
        '"a" is not None',
        "0.02 is not None",
        "(1234567890123456789.5 / 3) is not None",
        "(-2) is not None",
        "True is not None",
        '("a" is None) is not None',
        "orders.id == 1 and False",
        "False and orders.id == 1",
        '(orders.id == 1 and "a" is None) is not None',
    ],
)
def test_a_constant_key_of_a_join_sorts_nothing(tmp_path: Path, key: str) -> None:
    before = f"{FEE}query copies:\n    from orders\n    select:\n        n = id\n\n"
    clauses = (
        "    inner join copies on orders.id == copies.n\n"
        "    select:\n        orders.price\n        orders.id\n"
        f"    order by {key}, orders.id desc\n    limit 2\n"
    )
    rows = _money_run(tmp_path / "p", clauses, "integer", before=before)
    assert [row[1] for row in rows] == [5, 4]


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
@pytest.mark.parametrize(
    ("condition", "ids"),
    [
        # Literals that no `qty` equals, with more places than it has.
        ("0.5 in (qty, 0.25)", []),
        ("0.5 not in (qty, 0.25)", [1, 2, 3, 4, 5]),
        ("0.5 in (qty, 0.50)", [1, 2, 3, 4, 5]),
        ("-0.5 in (qty, 0.5)", []),
        ("0.1 <= 0.05 <= qty", []),
        # Past 64 bits in the units of `price`.
        ("100000000000000000001 in (price, 100000000000000000002)", []),
        (
            "100000000000000000001 not in (price, 100000000000000000002)",
            [1, 2, 3, 4, 5],
        ),
        # 19 places, which no computed value has. Row 2 has no `rate`.
        ("rate == 0.5000000000000000000", [1]),
        ("rate == 0.5000000000000000001", []),
        ("rate != 0.5000000000000000001", [1, 3, 4, 5]),
        ("rate < 0.5000000000000000001", [1, 3, 4]),
        ("rate > 0.4999999999999999999", [1, 5]),
        ("rate in (0.5000000000000000001, 1)", [5]),
        ("rate not in (0.5000000000000000001, 1)", [1, 3, 4]),
        ("0.5000000000000000001 in (rate, 0.5000000000000000002)", []),
    ],
)
def test_a_literal_with_more_places_compares_by_its_own_value(
    tmp_path: Path, storage: str, condition: str, ids: list[int]
) -> None:
    clauses = f"    where {condition}\n    select:\n        id\n    order by id\n"
    assert _money_run(tmp_path / "p", clauses, storage) == [(i,) for i in ids]


FINE = """HALF: Decimal(20, 19) = 0.5000000000000000000
OVER: Decimal(20, 19) = 0.5000000000000000001
UNDER: Decimal(20, 19) = -0.0100000000000000001
ONE: Decimal(3, 2) = 1.00

query rates:
    from orders
    select:
        rate

"""


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
@pytest.mark.parametrize(
    ("condition", "ids"),
    [
        ("rate == HALF", [1]),
        ("HALF == rate", [1]),
        ("rate == OVER", []),
        ("rate != OVER", [1, 3, 4, 5]),
        ("rate < OVER", [1, 3, 4]),
        ("OVER > rate", [1, 3, 4]),
        ("rate in (OVER, ONE)", [5]),
        ("rate not in (OVER, ONE)", [1, 3, 4]),
        ("same_value(rate, OVER)", []),
        ("price < UNDER", []),
        ("price > UNDER", [1, 2, 3, 4, 5]),
        ("price <= -UNDER", [3]),
        ("price == -(-UNDER)", []),
        ("price < -HALF", []),
        ("-HALF < price", [1, 2, 3, 4, 5]),
        ("HALF in rates", [1, 2, 3, 4, 5]),
        ("OVER in rates", []),
        ("HALF == 0.5", [1, 2, 3, 4, 5]),
        ("OVER == HALF", []),
        ("HALF < OVER", [1, 2, 3, 4, 5]),
        ("qty < OVER", [2, 3]),
    ],
)
def test_a_constant_with_more_places_compares_as_its_literal(
    tmp_path: Path, storage: str, condition: str, ids: list[int]
) -> None:
    clauses = f"    where {condition}\n    select:\n        id\n    order by id\n"
    found = _money_run(tmp_path / "p", clauses, storage, before=FINE)
    assert found == [(i,) for i in ids]


@pytest.mark.parametrize(
    ("condition", "keys"),
    [
        ("s == HALF", ["3"]),
        ("s == OVER", []),
        ("s < OVER", ["-7", "0", "3", "999999"]),
        ("s > -OVER", ["0", "10", "3", "999999"]),
        ("s == -OVER", []),
        ("-s == -HALF", ["3"]),
        ("s == -(-HALF)", ["3"]),
    ],
)
def test_a_total_compares_with_a_constant_of_more_places(
    tmp_path: Path, condition: str, keys: list[str]
) -> None:
    clauses = (
        "    group by:\n        qty\n    select:\n        qty\n        s = sum(rate)\n"
        f"    having {condition}\n"
    )
    rows = _money_run(tmp_path / "p", clauses, "integer", before=FINE)
    assert sorted(key for key, _ in rows) == keys


@pytest.mark.parametrize(
    ("test", "found"),
    [
        ("sum(rate) > -FAR", 1),
        ("sum(rate) <= -FAR", 0),
        ("sum(rate) < FAR", 1),
        ("sum(rate) >= FAR", 0),
    ],
)
def test_a_total_beside_a_literal_past_128_bits_keeps_the_sign(
    tmp_path: Path, test: str, found: int
) -> None:
    """The units of 10^37 with their decimal places pass the 128 bits in which the compiler holds
    them."""
    shown = test.replace("FAR", "1" + "0" * 37 + ".0")
    clauses = (
        "    group by:\n        qty\n    select:\n        qty\n"
        f"        held = {shown}\n"
    )
    rows = _money_run(tmp_path / "p", clauses, "integer")
    assert {held for _, held in rows} == {found}


def test_a_constant_past_the_least_int_is_not_that_int(tmp_path: Path) -> None:
    """Binary64 rounds the units of the constant to -2^63, which are those of `Decimal(id)`."""
    before = "PAST: Decimal(19, 0) = 9223372036854775809\n\n"
    clauses = "    where Decimal(id) COMPARED -PAST\n    select:\n        id\n"
    rows = [(INT_MIN, "0.00", None, "1")]
    for name, operator, found in (("a", "==", []), ("b", ">", [(INT_MIN,)])):
        text = clauses.replace("COMPARED", operator)
        assert _money_run(tmp_path / name, text, "integer", rows, before) == found


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
@pytest.mark.parametrize(
    ("condition", "ids"),
    [
        # Beside a quotient, 9999999999.99 / 7 = 1428571428.57 at its twelve places.
        ("price / 7 < {1428571428.57000000001}", [1, 2, 3, 4, 5]),
        ("price / 7 >= {1428571428.56999999999}", [4]),
        ("price / 7 > -{92233720.36854775808}", [1, 2, 3, 4, 5]),
        ("price / 7 == {1428571428.57000000001}", []),
        ("price / 7 in ({1428571428.57000000001}, {1428571428.57})", [4]),
        ("{0.5} <= price / 7 <= {1428571428.56999999999}", [1, 2, 5]),
        # Beside units and another constant.
        ("price < {92233720368547758.08}", [1, 2, 3, 4, 5]),
        ("price <= {9999999999.98999999999}", [1, 2, 3, 5]),
        ("price > -{92233720368547758.08}", [1, 2, 3, 4, 5]),
        ("id != {9223372036854775808}", [1, 2, 3, 4, 5]),
        ("{92233720368547758.08} > {92233720368547758.07}", [1, 2, 3, 4, 5]),
    ],
)
def test_a_decimal_constant_past_64_bits_compares_by_its_value(
    tmp_path: Path, storage: str, condition: str, ids: list[int]
) -> None:
    condition = re.sub(r"\{(.*?)\}", r'Decimal("\1")', condition)
    clauses = f"    where {condition}\n    select:\n        id\n    order by id\n"
    assert _money_run(tmp_path / "p", clauses, storage) == [(i,) for i in ids]


@pytest.mark.parametrize(
    ("constant", "ids"),
    [
        ("LEAST", [1]),
        ('Decimal("9.985", 4, 3)', [1]),
        ('-Decimal("-9.985", 4, 3)', [1]),
        ('Decimal("9.985000000001", 13, 12)', [1]),
        ('Decimal("9.985")', [1]),
        # A whole number needs no units that signed 64 bits hold.
        ('Decimal("99999999999999999999", 20, 0)', [1, 2, 4, 5]),
    ],
)
def test_a_decimal_constant_beside_a_float_becomes_a_real_once(
    tmp_path: Path, constant: str, ids: list[int]
) -> None:
    clauses = f"    where 0 < Float(price) < {constant}\n    select id\n"
    before = "LEAST: Decimal = 9.985\n\n"
    rows = _money_run(tmp_path / "p", clauses, "integer", before=before)
    assert rows == [(i,) for i in ids]


@pytest.mark.parametrize(
    ("value", "blocker"),
    [
        ("1428571428.57000000001", ("PIE-B1003", "expression_not_admitted")),
        ("0.1234567890123456789", ("PIE-B1002", "decimal_scale_limit_exceeded")),
    ],
)
def test_a_decimal_constant_that_sqlite_does_not_hold_is_refused_beside_a_float(
    tmp_path: Path, value: str, blocker: tuple[str, str]
) -> None:
    header = f"LEAST: Decimal = {value}\n\n" + sqlite.MONEY_HEADER
    for name, constant in (("a", "LEAST"), ("b", f'Decimal("{value}")')):
        body = f"query result:\n    from orders\n    where Float(price) < {constant}\n    select id\n"
        status, document = emit(tmp_path / name, body, sqlite.money_contract(), header)
        assert (status, details(document)) == ("BLOCKED", [blocker])


def test_a_having_test_takes_a_literal_with_more_places(tmp_path: Path) -> None:
    clauses = (
        "    group by:\n        qty\n    select:\n        qty\n        s = sum(rate)\n"
        "    having s > 0.4999999999999999999\n    order by qty\n"
    )
    rows = _money_run(tmp_path / "p", clauses, "integer")
    assert rows == [("3", "0.5000"), ("10", "1.0000")]


WIDE = "9000000000000000.00"
SHOWN_BY_SCALAR = (
    "query whole:\n    from orders\n    select:\n        s = sum(price)\n\n"
)


@pytest.mark.parametrize("sign", ["", "-"])
@pytest.mark.parametrize(
    ("before", "source", "clauses", "expected"),
    [
        (
            "",
            "orders",
            "    select:\n        id\n        s = sum(price) window(order by id)\n"
            "        r = row_number() window(order by id desc)\n    qualify r == 1\n",
            [(12, "108000000000000000.00", 1)],
        ),
        (
            "",
            "orders",
            "    group by:\n        qty\n    select:\n        qty\n        s = sum(price)\n"
            "        r = rank() window(order by qty)\n    order by r\n",
            [("1", "108000000000000000.00", 1)],
        ),
        (
            "query totals:\n    from orders\n    group by:\n        qty\n    select:\n"
            "        qty\n        s = sum(price)\n\n",
            "totals",
            "    select:\n        qty\n        s\n    order by qty\n",
            [("1", "108000000000000000.00")],
        ),
        (
            SHOWN_BY_SCALAR,
            "orders",
            "    where id == 12\n    select:\n        id\n        t = scalar whole.s\n",
            [(12, "108000000000000000.00")],
        ),
        (
            f"{SHOWN_BY_SCALAR}query middle:\n    from orders\n    select:\n        id\n"
            "        t = scalar whole.s\n\n",
            "middle",
            "    where id == 12\n    select:\n        id\n        t\n",
            [(12, "108000000000000000.00")],
        ),
        (
            SHOWN_BY_SCALAR,
            "orders",
            "    select:\n        id\n        t = scalar whole.s\n"
            "        r = row_number() window(order by id desc)\n    qualify r == 1\n",
            [(12, "108000000000000000.00", 1)],
        ),
    ],
    ids=[
        "qualify",
        "window over groups",
        "later query",
        "scalar",
        "scalar of a later query",
        "scalar beside a qualify",
    ],
)
def test_a_total_that_is_only_shown_is_exact_past_64_bits(
    tmp_path: Path,
    before: str,
    source: str,
    clauses: str,
    expected: list[tuple[Any, ...]],
    sign: str,
) -> None:
    rows = [(i, sign + WIDE, None, "1") for i in range(1, 13)]
    found = _money_run(
        tmp_path / "p", clauses, "integer", rows, before, source, digits=18
    )
    assert found == [tuple(sign + v if v == expected[0][1] else v for v in expected[0])]


@pytest.mark.parametrize(
    ("before", "source", "clauses"),
    [
        (
            "",
            "orders",
            "    select:\n        id\n        s = sum(price) window(order by id)\n"
            "    qualify s > 1\n",
        ),
        (
            "query totals:\n    from orders\n    select:\n        s = sum(price)\n\n",
            "totals",
            "    where s > 1\n    select:\n        s\n",
        ),
        (
            SHOWN_BY_SCALAR,
            "orders",
            "    where scalar whole.s > 1\n    select:\n        id\n"
            "        s = scalar whole.s\n",
        ),
        (
            "",
            "orders",
            "    group by:\n        qty\n    select:\n"
            "        r = rank() window(order by s)\n        s = sum(price)\n",
        ),
        (
            "",
            "orders",
            "    group by:\n        qty\n    select:\n        s = sum(price)\n"
            "    having s > -1\n",
        ),
        (
            "LEAST: Decimal(3, 2) = 1.00\n\n",
            "orders",
            "    group by:\n        qty\n    select:\n        s = sum(price)\n"
            "    having s > LEAST\n",
        ),
    ],
    ids=[
        "qualify",
        "later query",
        "scalar in a test",
        "window key",
        "having with a sign",
        "having with a constant",
    ],
)
def test_a_total_that_another_step_reads_fails_past_64_bits(
    tmp_path: Path, before: str, source: str, clauses: str
) -> None:
    rows = [(i, WIDE, None, "1") for i in range(1, 13)]
    with pytest.raises(sqlite3.OperationalError, match="Pietto Decimal overflow"):
        _money_run(tmp_path / "p", clauses, "integer", rows, before, source, digits=18)
    # Two of these prices fit.
    found = _money_run(
        tmp_path / "q", clauses, "integer", rows[:2], before, source, digits=18
    )
    assert found[-1][-1] == "18000000000000000.00"


def test_a_decimal_of_the_least_int_needs_no_check(tmp_path: Path) -> None:
    clauses = (
        "    select:\n        v = Decimal(id)\n        w = coalesce(Decimal(id), 0)\n"
    )
    rows = [(INT_MIN, "0.00", None, "1"), (INT_MAX, "0.00", None, "1")]
    found = _money_run(tmp_path / "p", clauses, "integer", rows)
    assert found == [(str(INT_MIN),) * 2, (str(INT_MAX),) * 2]


def _places(
    value: Fraction | None, places: int, mode: str = "half_away_from_zero"
) -> str | None:
    """The decimal text of `value`, rounded once to `places`."""
    if value is None:
        return None
    whole, rest = divmod(abs(value) * Fraction(10) ** places, 1)
    up = {
        "half_away_from_zero": rest >= Fraction(1, 2),
        "half_even": rest > Fraction(1, 2) or (rest == Fraction(1, 2) and whole % 2),
        "toward_zero": False,
        "away_from_zero": rest > 0,
        "floor": rest > 0 and value < 0,
        "ceiling": rest > 0 and value > 0,
    }[mode]
    units = (int(whole) + bool(up)) * 10 ** max(-places, 0)
    one = 10 ** max(places, 0)
    sign = "-" if units and value < 0 else ""
    rest_digits = f".{units % one:0{places}d}" if places > 0 else ""
    return f"{sign}{units // one}{rest_digits}"


def _twelve(value: Fraction) -> Fraction:
    """A quotient as it is read: rounded to its 12 places."""
    return Fraction(_places(value, 12) or 0)


QUOTIENT_ROWS = (
    (1, "10.00", "0.5000", "3"),
    (2, "-10.00", "0.3000", "3"),
    (3, "0.05", "-9.9999", "-2"),
    (4, "9999999999.99", "2.5000", "999999"),
    (5, "0.15", None, "100"),
    (6, "-0.25", "1.0000", "10"),
    (7, "0.01", "0.0625", "8"),
)
# A value over the fields p, r and q, its decimal places and its rounding.
QUOTIENTS: tuple[tuple[str, int, Callable[..., Fraction], str], ...] = (
    ("price / qty", 12, lambda p, r, q: p / q, "half_away_from_zero"),
    ("price / rate", 12, lambda p, r, q: p / r, "half_away_from_zero"),
    ("7 / price", 12, lambda p, r, q: 7 / p, "half_away_from_zero"),
    ("round(price / qty, 2)", 2, lambda p, r, q: p / q, "half_away_from_zero"),
    ("round(price / qty * 100, 1)", 1, lambda p, r, q: p / q * 100, "half_even"),
    ("round(rate - 100 * price / qty, 3)", 3, lambda p, r, q: r - 100 * p / q, "floor"),
    ("round(price, 1)", 1, lambda p, r, q: p, "half_even"),
    ("round(price, 1)", 1, lambda p, r, q: p, "half_away_from_zero"),
    ("round(price, -1)", -1, lambda p, r, q: p, "ceiling"),
    ("round(price, 4)", 4, lambda p, r, q: p, "half_away_from_zero"),
    ("nullif(price / 7, None)", 12, lambda p, r, q: p / 7, "half_away_from_zero"),
    ("price % 0.03", 2, lambda p, r, q: _rest(p, Fraction(3, 100)), "toward_zero"),
    ("price % rate", 4, lambda p, r, q: _rest(p, r), "toward_zero"),
    *(
        ("round(price / qty, 2)", 2, lambda p, r, q: p / q, mode)
        for mode in ("half_even", "toward_zero", "away_from_zero", "floor", "ceiling")
    ),
    # A value that reads a quotient takes its 12 places.
    ("price / qty + rate", 12, lambda p, r, q: _twelve(p / q) + r, "toward_zero"),
    ("rate - price / qty", 12, lambda p, r, q: r - _twelve(p / q), "toward_zero"),
    ("-abs(price / qty)", 12, lambda p, r, q: -abs(_twelve(p / q)), "toward_zero"),
    ("price / qty * rate", 16, lambda p, r, q: _twelve(p / q) * r, "toward_zero"),
    (
        "price / (rate / qty)",
        12,
        lambda p, r, q: p / _twelve(r / q),
        "half_away_from_zero",
    ),
    (
        "(price / qty) / (rate / 3)",
        12,
        lambda p, r, q: _twelve(p / q) / _twelve(r / 3),
        "half_away_from_zero",
    ),
    (
        "round(price / (rate / qty), 2)",
        2,
        lambda p, r, q: p / _twelve(r / q),
        "half_even",
    ),
    (
        "round((price / qty + 1) * 3, 1)",
        1,
        lambda p, r, q: (p / q + 1) * 3,
        "half_away_from_zero",
    ),
    (
        "price / 3 if price / qty > rate else rate",
        12,
        lambda p, r, q: _twelve(p / 3) if _twelve(p / q) > r else r,
        "toward_zero",
    ),
    (
        "Decimal(price / qty, 24, 14)",
        14,
        lambda p, r, q: _twelve(p / q),
        "toward_zero",
    ),
)


def _rest(value: Fraction, divisor: Fraction) -> Fraction:
    rest = abs(value) % abs(divisor)
    return -rest if value < 0 else rest


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
def test_a_decimal_quotient_is_exact_and_rounded_once(
    tmp_path: Path, storage: str
) -> None:
    clauses = "    select:\n"
    for at, (form, _, _, mode) in enumerate(QUOTIENTS):
        if mode != "half_away_from_zero" and form.startswith("round("):
            form = f'{form[:-1]}, "{mode}")'
        clauses += f"        v{at} = {form}\n"
    rows = [
        (i, f"{float(p) / 1e4:.2f}" if storage == "real" and len(p) > 12 else p, r, q)
        for i, p, r, q in QUOTIENT_ROWS
    ]
    found = _money_run(tmp_path, clauses + "    order by id\n", storage, rows)
    for row, (_, p, r, q) in zip(found, rows, strict=True):
        for value, (form, places, exact, mode) in zip(row, QUOTIENTS, strict=True):
            null = r is None and "rate" in form
            result = None if null else exact(*map(Fraction, (p, r or "1", q)))
            assert value == _places(result, places, mode), (form, mode, p, r, q)


def _total(values: Iterable[Fraction]) -> Fraction:
    return sum(values, Fraction(0))


def _sorted_place(values: list[Fraction], fraction: str) -> Fraction:
    place = Fraction(fraction) * (len(values) - 1)
    low = int(place)
    high = min(low + 1, len(values) - 1)
    return values[low] + (values[high] - values[low]) * (place - low)


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
def test_a_decimal_average_and_a_quantile_are_exact(
    tmp_path: Path, storage: str
) -> None:
    rates = ["0.0001", None, "-0.0002", "9.9999", "0.0003", "0.0003", None]
    rows = [(i, "0.00", rate, str(i % 2 + 1)) for i, rate in enumerate(rates)]
    rows += [(9, "0.01", None, "7"), (10, "9999999.99", None, "7")]
    clauses = (
        "    group by qty\n    select:\n        qty\n        a = avg(rate)\n"
        '        b = round(avg(rate) * 100 + 1, 1, "half_even")\n'
        "        c = avg(rate) / avg(price + 1)\n        d = median(rate)\n"
        "        e = quantile(rate, 0.333)\n        f = quantile(price, 1.0)\n"
        "        g = sum(rate) / count()\n        h = sum(price) / sum(qty)\n"
        "        i = 1.5 / count()\n"
        "        k = avg(price)\n    order by a, qty\n"
    )
    found = {row[0]: row[1:] for row in _money_run(tmp_path, clauses, storage, rows)}
    assert list(found) == ["1", "2", "7"]
    for qty, row in found.items():
        group = [r for r in rows if r[3] == qty]
        rate = sorted(Fraction(r[2]) for r in group if r[2] is not None)
        price = sorted(Fraction(r[1]) for r in group)
        mean = _total(rate) / len(rate) if rate else None
        cost = _total(price) / len(price)
        rows_of = Fraction(1, len(group))
        both = None if mean is None else _twelve(mean) / _twelve(cost + 1)
        once = None if mean is None else mean * 100 + 1
        assert row == (
            _places(mean, 12),
            _places(once, 1, "half_even"),
            _places(both, 12),
            _places(_sorted_place(rate, "0.5") if rate else None, 5),
            _places(_sorted_place(rate, "0.333") if rate else None, 7),
            _places(price[-1], 2),
            _places(_total(rate) * rows_of, 12),
            _places(_total(price) / _total(Fraction(r[3]) for r in group), 12),
            _places(Fraction(3, 2) * rows_of, 12),
            _places(cost, 12),
        )


def test_a_query_reads_the_quotients_of_an_earlier_one(tmp_path: Path) -> None:
    """Each reader of a pair: a test, a key, a match, a list, an aggregate and a window."""
    early = (
        "query early:\n    from orders\n    select:\n        id\n        qty\n"
        "        v = price / 7\n\n"
    )
    prices = ["-0.01", "0.02", "-0.02", "35.00", "0.02", "1234567.89", "-9000000000.00"]
    rows = [(i, price, None, str(i % 2)) for i, price in enumerate(prices)]
    exact = [_twelve(Fraction(price) / 7) for price in prices]
    shown = [_places(value, 12) for value in exact]

    def run(name: str, clauses: str) -> list[tuple[Any, ...]]:
        return _money_run(
            tmp_path / name, clauses, "integer", rows, source="early", first=early
        )

    order = sorted(range(7), key=lambda i: (exact[i], i))
    assert run(
        "sorted",
        "    select:\n        id\n        v\n    order by:\n        v\n        id\n",
    ) == [(i, shown[i]) for i in order]
    assert run(
        "tested",
        "    where v > -99999999999999999999 and v < 99999999999999999999"
        " and -0.0014285714291 < v and v not in (5, 0.002857142857) and v != 1.5\n"
        "    select id\n    order by id\n",
    ) == [(0,), (5,)]
    assert run("distinct", "    select distinct v\n    order by v desc\n") == [
        (_places(v, 12),) for v in sorted(set(exact), reverse=True)
    ]
    group = "    group by qty\n    select:\n        qty\n        a = sum(v)\n"
    group += "        b = avg(v)\n        c = min(v)\n        d = max(v)\n"
    group += (
        "        e = median(v)\n        f = count_distinct(v)\n        g = count(v)\n"
    )
    halves = [[exact[i] for i in range(7) if i % 2 == half] for half in (0, 1)]
    assert run("grouped", group + "    order by qty\n") == [
        (
            str(half),
            _places(_total(values), 12),
            _places(_total(values) / len(values), 12),
            _places(min(values), 12),
            _places(max(values), 12),
            _places(_sorted_place(sorted(values), "0.5"), 13),
            len(set(values)),
            len(values),
        )
        for half, values in enumerate(halves)
    ]
    window = "    select:\n        id\n        a = sum(v) window(order by id)\n"
    window += "        b = avg(v) window(order by id rows between 1 preceding and 1 following)\n"
    window += "        c = lag(v, 1, 0.5) window(order by id)\n"
    window += "        d = rank() window(order by v desc)\n    order by a desc\n"
    expected = []
    for i in range(7):
        near = exact[max(i - 1, 0) : i + 2]
        total, mean = _total(exact[: i + 1]), _total(near) / len(near)
        before = shown[i - 1] if i else "0.500000000000"
        rank = 1 + sum(v > exact[i] for v in exact)
        expected.append(
            (total, (i, _places(total, 12), _places(mean, 12), before, rank))
        )
    expected.sort(key=lambda row: row[0], reverse=True)
    assert run("windows", window) == [row for _, row in expected]
    joined = "    inner join orders on orders.price / 7 == early.v and orders.id >= early.id\n"
    joined += "    select:\n        id = early.id\n        other = orders.id\n"
    assert sorted(run("joined", joined)) == [*((i, i) for i in range(2)), (1, 4)] + [
        (i, i) for i in range(2, 7)
    ]


def test_a_constant_of_many_places_compares_with_units_and_quotients(
    tmp_path: Path,
) -> None:
    prices = ["-1.00", "-0.50", "0.00", "0.50", "3.50", "3.51"]
    rows = [(i, price, None, "7") for i, price in enumerate(prices)]
    constants = "HALF: Decimal(20, 19) = 0.5000000000000000001\n"
    constants += "LESS: Decimal(20, 19) = -0.0714285714290000001\n\n"
    clauses = "    select:\n        a = price > HALF\n        b = -HALF < price\n"
    clauses += "        c = price / 7 >= HALF\n        d = price / 7 < LESS\n"
    clauses += "        e = price / 7 in (HALF, 0.5)\n    order by id\n"
    found = _money_run(tmp_path, clauses, "text", rows, constants)
    half, less = Fraction("0.5000000000000000001"), Fraction("-0.0714285714290000001")
    for row, price in zip(found, map(Fraction, prices), strict=True):
        share = _twelve(price / 7)
        tests = (price > half, -half < price, share >= half, share < less)
        assert row == (*map(int, tests), int(share == Fraction(1, 2)))


def test_a_quantile_sorts_units_up_to_64_bits(tmp_path: Path) -> None:
    prices = ["-9200000000.00", "9200000000.00", "-5000000000.01", "4.00", "-0.01"]
    rows = [(i, price, None, "1") for i, price in enumerate(prices)]
    early = "query early:\n    from orders\n    select v = price + 0.000000001\n\n"
    clauses = "    select:\n"
    for at, fraction in enumerate(("0.0", "0.25", "0.4", "0.5", "0.9", "1.0")):
        clauses += f"        v{at} = quantile(v, {fraction})\n"
    ((*found,),) = _money_run(
        tmp_path, clauses, "integer", rows, source="early", first=early
    )
    values = sorted(Fraction(price) + Fraction(1, 10**9) for price in prices)
    assert found == [
        _places(_sorted_place(values, "0.0"), 9),
        _places(_sorted_place(values, "0.25"), 11),
        _places(_sorted_place(values, "0.4"), 10),
        _places(_sorted_place(values, "0.5"), 10),
        _places(_sorted_place(values, "0.9"), 10),
        _places(_sorted_place(values, "1.0"), 9),
    ]


def test_a_window_average_of_a_decimal_is_exact_beside_other_clauses(
    tmp_path: Path,
) -> None:
    rows = [(i, f"{i * i}.0{i}", None, str(i % 3)) for i in range(1, 8)]
    price = {i: Fraction(p) for i, p, _, _ in rows}

    def mean(ids: Sequence[int]) -> str | None:
        return _places(_total(price[i] for i in ids) / len(ids), 12)

    clauses = (
        "    select:\n        id\n        a = avg(price) window(partition by qty)\n"
    )
    clauses += "        k = row_number() window(order by id desc)\n"
    thirds = {i: mean([j for j in price if j % 3 == i % 3]) for i in price}
    found = _money_run(
        tmp_path / "keys",
        clauses + "    order by:\n        a desc\n        price\n",
        "text",
        rows,
    )
    order = sorted(price, key=lambda i: (-Fraction(thirds[i] or 0), price[i]))
    assert found == [(i, thirds[i], 8 - i) for i in order]
    found = _money_run(
        tmp_path / "qualify",
        clauses + "    qualify k <= 2\n    order by a\n",
        "integer",
        rows,
    )
    assert found == sorted(
        [(7, thirds[7], 1), (6, thirds[6], 2)], key=lambda row: Fraction(row[1] or 0)
    )


WINDOW_VALUES: dict[str, Callable[[list[str | None], int], str | None]] = {
    "lag({})": lambda values, at: values[at - 1] if at else None,
    "lead({})": lambda values, at: [*values, None][at + 1],
    "first_value({})": lambda values, at: values[0],
    "last_value({})": lambda values, at: values[-1],
    "nth_value({}, 2)": lambda values, at: values[1],
    "min({})": lambda values, at: min(values, key=lambda v: Fraction(v or 0)),
    "max({})": lambda values, at: max(values, key=lambda v: Fraction(v or 0)),
}


@pytest.mark.parametrize("call", WINDOW_VALUES)
@pytest.mark.parametrize(
    ("early", "value", "key", "clauses", "exact"),
    [
        ("price / 7", "v", "id", "", lambda price: price / 7),
        ("Decimal(price, 26, 12)", "v", "id", "", lambda price: price),
        ("", "avg(price)", "qty", "    group by qty\n", lambda price: price),
    ],
    ids=["quotient of a query", "digits of a query", "average of the groups"],
)
def test_a_window_alone_reads_the_quotients_of_all_rows(
    tmp_path: Path,
    call: str,
    early: str,
    value: str,
    key: str,
    clauses: str,
    exact: Callable[[Fraction], Fraction],
) -> None:
    """Without another window that needs a SELECT of its own."""
    prices = ["0.35", "-20.00", "1234567.89", "0.02", "-0.01"]
    rows = [(i, price, None, str(i)) for i, price in enumerate(prices)]
    values = [_places(exact(Fraction(price)), 12) for price in prices]
    ids: list[Any] = [q if key == "qty" else i for i, _, _, q in rows]
    frame = " rows between unbounded preceding and unbounded following"
    window = f"window(order by {key}{'' if call.startswith('l') and 'st' not in call else frame})"
    clauses += (
        f"    select:\n        {key}\n        x = {call.format(value)} {window}\n"
    )
    first = f"query early:\n    from orders\n    select:\n        id\n        v = {early}\n\n"

    def run(name: str, more: str) -> list[tuple[Any, ...]]:
        return _money_run(
            tmp_path / name,
            clauses + more,
            "integer",
            rows,
            source="early" if early else "orders",
            first=first if early else "",
        )

    expected = [
        (name, WINDOW_VALUES[call](list(values), at)) for at, name in enumerate(ids)
    ]
    assert sorted(run("plain", "")) == expected
    order = f"    order by:\n        x desc\n        {key} desc\n    limit 3\n"
    expected.sort(reverse=True)
    expected.sort(key=lambda row: (row[1] is None, -Fraction(row[1] or 0)))
    assert run("ordered", order) == expected[:3]


@pytest.mark.parametrize(
    ("key", "exact"),
    [
        ("price / qty + 1", lambda q: q + 1),
        ("1 - price / qty", lambda q: 1 - q),
        ("price / qty * 2", lambda q: q * 2),
        ("-(price / qty)", lambda q: -q),
        ("abs(price / qty)", abs),
        ("sign(price / qty) + 1", lambda q: (q > 0) - (q < 0) + 1),
        ("round(price / qty, 0) + 1", lambda q: Fraction(_places(q, 0) or 0)),
    ],
)
def test_a_window_with_a_key_computed_from_a_quotient_reads_all_rows(
    tmp_path: Path, key: str, exact: Callable[[Fraction], Fraction]
) -> None:
    rows = [(1, "3.00", None, "3"), (2, "-5.00", None, "3"), (3, "8.00", None, "7")]
    rows += [(4, "-6.00", None, "6"), (5, "9.50", None, "7"), (6, "0.00", None, "2")]
    keys = {i: exact(_twelve(Fraction(p) / int(q))) for i, p, _, q in rows}
    price = {i: Fraction(p) for i, p, _, _ in rows}
    top = {
        i: _places(max(price[j] for j in keys if keys[j] == keys[i]), 2) for i in keys
    }
    rank = {i: 1 + sum(other > keys[i] for other in keys.values()) for i in keys}
    order = sorted(keys, key=lambda i: (keys[i], i))
    after = {i: _places(price[j], 2) for j, i in pairwise(order)}
    for name, call, expected in (
        ("top", f"max(price) window(partition by {key})", top),
        ("rank", f"rank() window(order by {key} desc)", rank),
        ("lag", f"lag(price) window(order by {key}, id)", after),
    ):
        clauses = f"    select:\n        id\n        x = {call}\n    order by id\n"
        found = _money_run(tmp_path / name, clauses, "integer", rows)
        assert found == [(i, expected.get(i)) for i in keys], name
    clauses = f"    let w = {key}\n    select id\n"
    clauses += "    qualify rank() window(order by w desc) <= 2\n    order by id\n"
    found = _money_run(tmp_path / "qualify", clauses, "integer", rows)
    assert found == [(i,) for i in keys if rank[i] <= 2]


@pytest.mark.parametrize("call", ["avg(price)", "median(price)"])
@pytest.mark.parametrize(
    ("value", "expected"),
    [
        ("count() > 1 and {} > 1", [1, 0]),
        ("count() > 1 or {} > 1", [1, 0]),
        ("count() > 1 and not ({} > 1)", [0, 0]),
        ("count() > 1 or 0 < coalesce({}, 0) < 1", [1, 1]),
        ("1 if count() > 5 or 1 < {} else 0", [1, 0]),
        ("1 < count() < {} + 3", [1, 0]),
        ("{} is None or count() > 1 and {} > 1", [1, 0]),
    ],
)
def test_the_average_of_a_decimal_stands_on_each_side_of_and_and_or(
    tmp_path: Path, call: str, value: str, expected: list[int]
) -> None:
    rows = [(i, p, None, "1") for i, p in enumerate(("2.00", "-7.50", "2.00", "8.75"))]
    rows.append((9, "0.50", None, "2"))
    clauses = "    group by qty\n    select:\n        qty\n"
    clauses += f"        v = {value.replace('{}', call)}\n    order by qty\n"
    found = _money_run(tmp_path, clauses, "integer", rows)
    assert [row[1] for row in found] == expected


@pytest.mark.parametrize("group", ["", "    group by qty\n"], ids=["all", "group"])
@pytest.mark.parametrize(
    ("value", "places", "exact"),
    [
        ("sum(price) / count()", 12, lambda total, count: total / count),
        ("round(sum(price) / count(), 1)", 1, lambda total, count: total / count),
        ("sum(price) % count()", 2, lambda total, count: _rest(total, Fraction(count))),
        ("median(price) / count()", 12, lambda total, count: Fraction(2) / count),
        ("count() * avg(price)", 12, lambda total, count: total),
    ],
)
def test_a_count_in_a_quotient_stands_beside_a_first_and_a_last_row(
    tmp_path: Path,
    group: str,
    value: str,
    places: int,
    exact: Callable[[Fraction, int], Fraction],
) -> None:
    """The ranked rows have no column that only an order key of `first` or `last` reads."""
    rows = [(i, p, None, "1") for i, p in enumerate(("2.00", "-7.50", "2.00", "8.75"))]
    for at, pick in enumerate(("first", "last")):
        clauses = f"{group}    select:\n        v = {value}\n"
        clauses += f"        w = {pick}(qty, order by id)\n"
        found = _money_run(tmp_path / str(at), clauses, "integer", rows)
        assert found == [(_places(exact(Fraction("5.25"), 4), places), "1")]


@pytest.mark.parametrize(
    "window",
    ["avg(price) window(order by id)", "max(price / 7) window(order by id)"],
)
def test_no_output_name_replaces_a_hidden_key_beside_a_window(
    tmp_path: Path, window: str
) -> None:
    """SQLite reads a bare name in an `order by` as the output of that name."""
    rows = [
        (1, "5.00", "1.0000", "1"),
        (2, "7.00", "2.0000", "1"),
        (3, "7.00", "3.0000", "1"),
        (4, "6.00", "4.0000", "1"),
    ]
    for at, names in enumerate((("k0", "K1"), ("K1", "k0"), ("n0", "k0_1"))):
        clauses = (
            f"    select:\n        {names[0]} = id\n        {names[1]} = 10 - id\n"
        )
        clauses += f"        m = {window}\n    order by price desc, rate desc, id\n    limit 3\n"
        found = _money_run(tmp_path / str(at), clauses, "integer", rows)
        assert [row[:2] for row in found] == [(3, 7), (2, 8), (4, 6)]


@pytest.mark.parametrize("sign", ["", "-"])
@pytest.mark.parametrize(
    ("clauses", "ids"),
    [
        (
            "        m = avg(qty) window(order by id)\n    order by s{}, id\n",
            [16, 15, 14],
        ),
        (
            "        r = row_number() window(order by id desc)\n"
            "    qualify r > 2\n    order by s{}, id\n",
            [14, 13, 12],
        ),
        (
            "        r = row_number() window(order by id desc)\n"
            "        m = avg(qty) window(order by id)\n"
            "    qualify r > 2\n    order by:\n        r\n        s\n",
            [14, 13, 12],
        ),
    ],
    ids=["average", "qualify", "both"],
)
def test_a_total_past_64_bits_orders_beside_a_window_average_or_a_qualify(
    tmp_path: Path, clauses: str, ids: list[int], sign: str
) -> None:
    """The last five of the totals differ in the low bits alone."""
    rows = [(i, sign + (WIDE if i < 12 else "0.01"), None, "1") for i in range(1, 17)]
    body = "    select:\n        id\n        s = sum(price) window(order by id)\n"
    body += clauses.format("" if sign else " desc") + "    limit 3\n"
    found = _money_run(tmp_path, body, "integer", rows, digits=18)
    assert [row[:2] for row in found] == [
        (i, f"{sign}99000000000000000.{i - 11:02d}") for i in ids
    ]


# Groups by `qty`: prices in cents. The first two have one average over different totals.
AVERAGED = {"1": [35, 40, 40], "2": [35, 40, 40] * 2, "3": [1, 1, 10]}
AVERAGED |= {"6": [1] * 5 + [2], "7": [100]}


@pytest.mark.parametrize(
    ("beside", "clause"),
    [
        ("count()", ""),
        ("rank() window(order by qty)", ""),
        ("count()", "    qualify rank() window(order by qty) < 9\n"),
        (
            "rank() window(order by qty)",
            "    qualify w < 9 and m != 1.00 and round(m * 30) >= 0\n",
        ),
        ("first(rate, order by id)", ""),
    ],
    ids=["alone", "window", "qualify", "window and qualify", "first"],
)
def test_a_round_of_an_average_does_not_depend_on_what_stands_beside_it(
    tmp_path: Path, beside: str, clause: str
) -> None:
    """These clauses read the groups from a SELECT of their own, which hands on the totals of an
    average that a `round` takes. What else reads that one, as the last `qualify` and the order
    by `m`, has its 12 places: equal ones tie."""
    first = "first" in beside
    # `first` needs the key of `orders`, which has no quotient to average.
    source, part, divisor = ("orders", "price", 1) if first else ("s", "seventh", 7)
    rows = [
        (
            100 * int(qty) + i,
            f"{cents / 100:.2f}",
            None if qty == "7" else "0.0001",
            qty,
        )
        for qty, prices in AVERAGED.items()
        for i, cents in enumerate(prices)
    ]
    query = "query s:\n    from orders\n    select:\n        id\n        price\n"
    query += "        rate\n        qty\n        seventh = price / 7\n\n"
    clauses = (
        "    group by qty\n    select:\n        qty\n        a = round(avg(price) * 30)\n"
        "        b = round(avg(price) * count(), 1)\n"
        f"        c = round(avg({part}), 11)\n"
        "        d = round(avg(price) / count(), 11)\n"
        '        e = round(avg(rate) - 1, 3, "floor")\n'
        f"        f = round(avg({part}) * 30.5, 2)\n"
        f"        g = round(1.25 - avg({part}) * count(), 5)\n"
        f"        h = round(max({part}) - (-avg({part}) + 0.125) * 3, 4)\n"
        # A value of more places than the averaged ones have.
        f"        k = round(avg({part}) * 10 + 0.0000000000025, 12)\n"
        f"        m = avg(price)\n        w = {beside}\n{clause}"
        f"    order by {'w, ' * first}m, qty desc\n"
    )
    before = "" if first else query
    found = _money_run(tmp_path, clauses, "integer", rows, before=before, source=source)
    expected = []
    for rank, (qty, prices) in enumerate(AVERAGED.items(), 1):
        count, null = len(prices), qty == "7"
        mean = _total(Fraction(p, 100) for p in prices) / count
        parts = _total(_twelve(Fraction(p, 100 * divisor)) for p in prices)
        most = _twelve(Fraction(max(prices), 100 * divisor))
        ranked = rank if "rank" in beside else None if null else "0.0001"
        row = (
            qty,
            _places(mean * 30, 0),
            _places(mean * count, 1),
            _places(parts / count, 11),
            # A quotient of an average rounds both where they are written.
            _places(_twelve(_twelve(mean) / count), 11),
            None if null else "-1.000",
            _places(parts / count * Fraction("30.5"), 2),
            _places(Fraction("1.25") - parts, 5),
            _places(most - (Fraction("0.125") - parts / count) * 3, 4),
            _places(parts / count * 10 + Fraction("0.0000000000025"), 12),
            _places(mean, 12),
            count if "count" in beside else ranked,
        )
        if not (null and "m !=" in clause):
            expected.append((_twelve(mean), -int(qty), row))
    assert found == [row for *_, row in sorted(expected)]


@pytest.mark.parametrize(
    ("window", "columns", "most"),
    [
        ("lag(v) window(order by id)", 1, 1997),
        ("avg(price) window(order by id)", 3, 665),
    ],
    ids=["keys", "averages"],
)
def test_the_columns_of_the_select_inside_a_wrapped_one_count(
    tmp_path: Path, window: str, columns: int, most: int
) -> None:
    """SQLite takes 2,000: here the outputs, the parts of an average and three keys."""
    before = "query s:\n    from orders\n    select:\n        id\n        price\n        v = price / qty\n\n"
    for outputs in (most, most + 1):
        others = "id" if columns == 1 else window
        body = f"{before}query result:\n    from s\n    select:\n        x = {window}\n"
        body += "".join(f"        a{i} = {others}\n" for i in range(outputs - 1))
        body += "    order by:\n        price\n        v\n        id\n"
        status, document = emit(
            tmp_path / str(outputs),
            body,
            sqlite.money_contract("integer"),
            sqlite.MONEY_HEADER,
        )
        if outputs > most:
            assert details(document) == [
                ("PIE-B1007", "generated_structure_limit_exceeded")
            ]
            continue
        assert status == "VERIFIED", details(document)
        with closing(sqlite3.connect(":memory:")) as connection:
            connection.execute(
                "CREATE TABLE orders (id INT, price INT, rate INT, qty INT)"
            )
            connection.execute("INSERT INTO orders VALUES (1, 250, 1, 2)")
            assert len(connection.execute(document["sql"]).fetchall()[0]) == outputs


@pytest.mark.parametrize(("levels", "admitted"), [(310, True), (330, False)])
def test_window_averages_share_the_levels_of_a_statement(
    tmp_path: Path, levels: int, admitted: bool
) -> None:
    """As other windows do: SQLite adds the levels of the keys of each one."""
    body = f"query result:\n    from orders\n    let w = id{' + 1' * levels}\n    select:\n"
    body += "".join(
        f"        a{i} = avg(price) window(partition by w order by id"
        f" rows between {i} preceding and current row)\n"
        for i in range(4)
    )
    document = sqlite.money_contract("integer")
    document["sources"][0]["fields"][0]["representation"]["domain"].update(
        min="0", max="9"
    )
    status, document = emit(tmp_path, body, document, sqlite.MONEY_HEADER)
    if admitted:
        assert status == "VERIFIED", details(document)
        with closing(sqlite3.connect(":memory:")) as connection:
            connection.execute("CREATE TABLE orders (id INTEGER, price INTEGER)")
            connection.execute("INSERT INTO orders VALUES (1, 250)")
            found = connection.execute(document["sql"]).fetchall()
        assert found == [("2.500000000000",) * 4]
    else:
        assert details(document) == [
            ("PIE-B1007", "generated_structure_limit_exceeded")
        ]


def test_a_remainder_of_18_places_reads_units_up_to_64_bits(tmp_path: Path) -> None:
    """The units of 5.00 to 9.00 fit, and stay exact on the way there."""
    prices = ["3.00", "6.00", "-6.00", "9.00", "-9.00"]
    fine = "Decimal(price, 36, 18)"
    clauses = f"    select:\n        a = 7 % {fine}\n        b = {fine} % 4\n    order by id\n"
    rows = [(i, price, None, "1") for i, price in enumerate(prices)]
    seven, four = Fraction(7), Fraction(4)
    assert _money_run(tmp_path, clauses, "integer", rows) == [
        (_places(_rest(seven, p), 18), _places(_rest(p, four), 18))
        for p in map(Fraction, prices)
    ]


@pytest.mark.parametrize("value", ["price / qty", "price % qty", "round(1 / qty, 2)"])
def test_a_zero_divisor_of_a_decimal_fails_beside_a_null_too(
    tmp_path: Path, value: str
) -> None:
    rows = [(1, "1.00", None, "0")]
    for at, form in enumerate(
        (value, f"{value} > rate", f"{value} + rate", f"{value} in (1.5, rate)")
    ):
        with pytest.raises(sqlite3.OperationalError, match="Decimal division by zero"):
            _money_run(tmp_path / str(at), f"    select v = {form}\n", "integer", rows)
    missing = (
        f"    select v = {value.replace('price', 'rate').replace('1 /', 'rate /')}\n"
    )
    assert _money_run(tmp_path / "null", missing, "integer", rows) == [(None,)]


def test_a_quotient_past_its_whole_part_fails(tmp_path: Path) -> None:
    """A pair holds 4 * 10^18 before the point, and no wrong number leaves the statement."""
    rows = [(1, "9999999999.99", "0.0001", "1")]
    clauses = "    select v = price / rate * price / rate\n"
    with pytest.raises(sqlite3.OperationalError, match="Pietto Decimal overflow"):
        _money_run(tmp_path / "over", clauses, "integer", rows)
    clauses = "    select v = price / rate * price\n"
    with pytest.raises(sqlite3.OperationalError, match="Pietto Decimal overflow"):
        _money_run(tmp_path / "product", clauses, "integer", rows)
    clauses = "    select v = price / rate * 40000\n"
    exact = Fraction("9999999999.99") * 10_000 * 40_000
    assert _money_run(tmp_path / "fits", clauses, "integer", rows) == [
        (_places(exact, 12),)
    ]


def test_a_decimal_becomes_the_nearest_binary64(tmp_path: Path) -> None:
    prices = ["0.01", "-0.10", "9999999999.99", "35.00", "123456.78", "7000000000.07"]
    rows = [(i, price, None, "3") for i, price in enumerate(prices)]
    clauses = (
        "    select:\n        a = Float(price)\n        b = Float(price / qty)\n"
        "        c = Float(price / qty) * 0.5\n        d = price > Float(price / qty)\n"
        "        e = -price <= Float(price / qty) <= price\n    order by id\n"
    )
    found = _money_run(tmp_path / "rows", clauses, "text", rows)
    for row, (_, price, _, _) in zip(found, rows, strict=True):
        third = float(_twelve(Fraction(price) / 3))
        inside = -float(price) <= third <= float(price)
        tests = (int(float(price) > third), int(inside))
        assert row == (float(price), third, third * 0.5, *tests)
    clauses = (
        "    select:\n        a = Float(sum(price)) / count()\n"
        "        b = avg(Float(price))\n        c = median(Float(price))\n"
        "        d = count(Float(price) * Float(2.0))\n        e = count(Float(rate))\n"
    )
    ((ratio, mean, median, *counts),) = _money_run(
        tmp_path / "sums", clauses, "integer", rows
    )
    assert counts == [6, 0]
    values = sorted(map(float, prices))
    assert ratio == float(sum(map(Fraction, prices))) / 6
    assert mean == pytest.approx(ratio, rel=1e-15)
    assert median == (values[2] + values[3]) / 2


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
def test_declared_bounds_of_a_decimal_prove_a_product(
    tmp_path: Path, storage: str
) -> None:
    document = sqlite.money_contract(storage)
    clauses = "    select:\n        v = price * price\n"
    status, emitted = _money(tmp_path / "wide", clauses, document)
    assert status == "VERIFIED" and "Pietto Decimal overflow" in emitted["sql"]
    domain = document["sources"][0]["fields"][1]["representation"]["domain"]
    domain.update(min="-10000000.00", max="10000000.00")
    status, emitted = _money(tmp_path / "bounded", clauses, document)
    assert status == "VERIFIED" and "Pietto Decimal overflow" not in emitted["sql"]


def test_a_long_constant_has_room_beside_each_amount(tmp_path: Path) -> None:
    """Fifteen years at 5 percent are a number of 12 decimal places, and radians to degrees
    divides a product. Beside a quotient the numerator is one 64-bit integer, up to 190,000.00."""
    years, degrees = "1.0" + " / 1.05" * 15, "180 / 3.141592653589793"
    factors = {
        years: Fraction("0.481017098091"),
        degrees: 180 / Fraction("3.141592653589793"),
    }
    product: tuple[tuple[str, Callable[[Fraction, int], Fraction]], ...] = (
        ("sum(price)", lambda price, qty: price),
        ("sum(price * qty)", lambda price, qty: price * qty),
    )
    quotient: tuple[tuple[str, Callable[[Fraction, int], Fraction]], ...] = (
        ("avg(price)", lambda price, qty: price),
        ("sum(price) / sum(qty)", lambda price, qty: price / qty),
    )
    small, large = ("9.98", "3"), ("9999999999.99", "999")
    for name, forms, constants, amounts in (
        ("product", product, (years, degrees), (small, ("-0.01", "-7"), large)),
        ("quotient", quotient, (years,), (small, ("-0.01", "-7"), ("189999.99", "1"))),
    ):
        rows = [(k, price, None, qty) for k, (price, qty) in enumerate(amounts)]
        items = "".join(
            f"        v{k}_{j} = round({form} * ({constant}), 2)\n"
            for k, constant in enumerate(constants)
            for j, (form, _) in enumerate(forms)
        )
        clauses = f"    group by id\n    select:\n        id\n{items}    order by id\n"
        found = _money_run(tmp_path / name, clauses, "integer", rows)
        assert [row[1:] for row in found] == [
            tuple(
                _places(value(Fraction(price), int(qty)) * factors[constant], 2)
                for constant in constants
                for _, value in forms
            )
            for _, price, _, qty in rows
        ]


def test_a_short_constant_beside_a_long_one_keeps_its_divisor(tmp_path: Path) -> None:
    """A number of 12 places in its stead leaves `price / 3` the only quotient, whose numerator has
    no room for radians to degrees, and a product of two such numbers has too many places."""
    years, degrees = "1.0" + " / 1.05" * 15, "180 / 3.141592653589793"
    prices = ("0.01", "1.00", "12.03", "99999.99", "9999999.99")
    third, turn = Fraction(1, 3), 180 / Fraction("3.141592653589793")
    for name, form, factor, amounts in (
        (
            "sum",
            f"price / 3 + price * ({degrees}) + price * (1.0 / 12)",
            third + turn + Fraction(1, 12),
            prices,
        ),
        (
            "product",
            f"price * ({years}) * (1.0 / 1.2)",
            1 / Fraction("1.05") ** 15 / Fraction("1.2"),
            prices[:4],
        ),
        (
            "rounded",
            f"price * ({degrees}) + price * round(1.0 / 3, 12)",
            Fraction("57.295779513082325") + Fraction("0.333333333333"),
            prices,
        ),
    ):
        rows = [(k, price, None, 1) for k, price in enumerate(amounts)]
        clauses = f"    select:\n        a = round({form}, 2)\n    order by id\n"
        found = _money_run(tmp_path / name, clauses, "integer", rows, digits=10)
        expected = [(_places(Fraction(price) * factor, 2),) for price in amounts]
        assert found == expected, name


def test_a_quotient_of_literals_is_exact_in_a_product(tmp_path: Path) -> None:
    """One that some places hold stands at the fewest of them, any other one as a pair."""
    prices = ("1272000.00", "1273000.00", "9999999999.99", "-0.01")
    rows = [(i, price, None, "1") for i, price in enumerate(prices)]
    for name, form, factor in (
        ("rate", "price * (7.25 / 100)", Fraction(725, 10_000)),
        ("more", "price * (1 + 7.25 / 100)", Fraction(10_725, 10_000)),
        ("whole", "price * (30.0 / 3)", Fraction(10)),
        ("year", "price * (30.0 / 365)", Fraction(82_191_780_822, 10**12)),
        ("constant", "price * TAX", Fraction(725, 10_000)),
        ("fine_constant", "price * YEAR", Fraction(82_191_780_822, 10**12)),
    ):
        clauses = f"    select:\n        v = {form}\n    order by id\n"
        constants = (
            "TAX: Decimal(13, 12) = 0.0725\nYEAR: Decimal(13, 12) = 0.082191780822\n"
        )
        run = _money_run(tmp_path / name, clauses, "integer", rows, constants + "\n")
        found = [v for (v,) in run]
        assert found == [_places(Fraction(price) * factor, 14) for price in prices]
    clauses = (
        "    select:\n        a = price + 7.25 / 100\n"
        "        b = 1.0 / 4 if price > 0 else 0.5\n"
        "        c = price > 1273000 + 1.0 / 4\n    order by id\n"
    )
    found = _money_run(tmp_path / "beside", clauses, "text", rows)
    assert found[2:] == [
        ("10000000000.062500000000", "0.250000000000", 1),
        ("0.062500000000", "0.500000000000", 0),
    ]


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
def test_an_asof_join_reads_the_decimals_of_its_source(
    tmp_path: Path, storage: str
) -> None:
    kept = {
        "integer": (999, 1000),
        "text": ("9.99", "10.00"),
        "real": (9.99, 10.0),
    }[storage]
    document = asof_contract()
    fields = document["sources"][1]["fields"]
    cost = sqlite.decimal_representation(storage, 6, 2)
    fields.append(
        {
            "ordinal": len(fields),
            "name": "cost",
            "column": "cost",
            "representation": cost,
        }
    )
    clauses = (
        "        orders.id\n        p.cost\n        more = p.cost * orders.region\n"
    )
    head = ASOF_KEYS.split("    select:")[0]
    status, emitted = emit(
        tmp_path,
        f"{head}    where p.cost > 9.989\n    select:\n{clauses}    order by p.cost desc\n",
        document,
        ASOF_HEADER.replace("    price_key", "    cost: Decimal(6, 2)\n    price_key"),
    )
    assert (status, emitted.get("blockers", [])) == ("VERIFIED", [])
    kind, code = sqlite.MONEY_DECLARED[storage], "0" * 32
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE orders (id, product, region, ordered_at, code)"
        )
        connection.execute(
            f"CREATE TABLE prices (id, product, region, valid_from, code, cost {kind})"
        )
        times = [f"2026-01-0{day} 00:00:00.000000" for day in range(1, 5)]
        connection.executemany(
            "INSERT INTO orders VALUES (?, 'a', 3, ?, NULL)",
            [(1, times[0]), (2, times[1]), (3, times[3])],
        )
        connection.executemany(
            "INSERT INTO prices VALUES (?, 'a', 3, ?, ?, ?)",
            [(1, times[1], code, kept[0]), (2, times[2], code, kept[1])],
        )
        rows = connection.execute(emitted["sql"]).fetchall()
    assert rows == [(3, "10.00", "30.00"), (2, "9.99", "29.97")]


@pytest.mark.parametrize(
    ("column", "literal"), [("k", "{}"), ("t", '"{}"'), ("d", '"{}-01-01"')]
)
def test_a_long_list_compiles_in_linear_time(
    tmp_path: Path, column: str, literal: str
) -> None:
    def seconds(size: int) -> float:
        options = ", ".join(literal.format(1000 + number) for number in range(size))
        body = f"query result:\n    from events\n    where {column} in ({options})\n    select id\n"
        start = process_time()
        source = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
        status, emitted = emit(tmp_path / str(size), body, source, CIVIL_HEADER)
        used = process_time() - start
        assert status == "VERIFIED", emitted
        return used

    # Four times the options; Windows counts this clock in steps of 1/64 s.
    assert seconds(8_000) < 10 * max(1 / 64, seconds(2_000))


@pytest.mark.parametrize(
    ("value", "code", "detail"),
    [
        ("price / 7 * (price / 3)", "PIE-B1002", "decimal_scale_limit_exceeded"),
        ("quantile(price, 0.1234567891)", "PIE-B1002", "decimal_scale_limit_exceeded"),
        ("round(price / 7, 19)", "PIE-B1002", "decimal_scale_limit_exceeded"),
        (
            "qty <= price * 0.00000001 <= Float(qty)",
            "PIE-B1003",
            "expression_not_admitted",
        ),
        ("price + 99999999999999999999", "PIE-B1003", "expression_not_admitted"),
        (
            'price + Decimal("92233720368547758.08")',
            "PIE-B1003",
            "expression_not_admitted",
        ),
        ("price + d", "PIE-B1003", "parameter_not_admitted"),
    ],
)
def test_decimal_forms_outside_the_tier_are_refused(
    tmp_path: Path, value: str, code: str, detail: str
) -> None:
    parameter = "(d: Decimal(10, 2))" if value.endswith("d") else ""
    body = (
        f"query result{parameter}:\n    from orders\n    select:\n        v = {value}\n"
    )
    document = sqlite.money_contract()
    status, emitted = emit(tmp_path, body, document, sqlite.MONEY_HEADER)
    assert status == "BLOCKED"
    assert (code, detail) in details(emitted)


@pytest.mark.parametrize("test", ["None in kept", "None not in kept"])
@pytest.mark.parametrize("column", ["price", "s = sum(rate)", "id"])
def test_none_in_a_relation_is_refused_by_name(
    tmp_path: Path, column: str, test: str
) -> None:
    header = (
        f"query kept:\n    from orders\n    select:\n        {column}\n\n"
        f"{sqlite.MONEY_HEADER}"
    )
    for name, clauses in (
        ("where", f"    where {test}\n    select:\n        id\n"),
        ("select", f"    select:\n        v = {test}\n"),
    ):
        body = f"query result:\n    from orders\n{clauses}"
        status, emitted = emit(tmp_path / name, body, sqlite.money_contract(), header)
        assert status == "BLOCKED"
        assert details(emitted) == [("PIE-B1003", "expression_not_admitted")]


@pytest.mark.parametrize(
    ("default", "first"),
    [
        ("0", "0.00"),
        ("LEAST", "0.50"),
        ("7 - 5.5", "1.50"),
        ('Decimal("0.25")', "0.25"),
    ],
)
def test_a_decimal_window_default_has_the_units_of_its_value(
    tmp_path: Path, default: str, first: str
) -> None:
    clauses = f"    select v = lag(price, 1, {default}) window(order by id)\n"
    rows = _money_run(
        tmp_path / "p", clauses, "integer", before="LEAST: Decimal(9, 1) = 0.5\n\n"
    )
    assert [value for (value,) in rows] == [
        first,
        "9.98",
        "9.99",
        "-0.01",
        "9999999999.99",
    ]


@pytest.mark.parametrize(
    ("value", "detail", "advice"),
    [
        (
            "price + 99999999999999999.99",
            "expression_not_admitted",
            "Write a number literal in arithmetic with at most 18 digits, the decimal places of"
            " the value beside it included",
        ),
        (
            "lag(price, 1, 0.005) window(order by id)",
            "window_not_admitted",
            "a default of lag or lead with no more decimal places than the argument",
        ),
    ],
)
def test_a_number_that_a_decimal_does_not_hold_is_refused_by_that_name(
    tmp_path: Path, value: str, detail: str, advice: str
) -> None:
    status, emitted = _money(
        tmp_path, f"    select:\n        id\n        v = {value}\n"
    )
    assert status == "BLOCKED"
    (blocker,) = emitted["blockers"]
    assert blocker["subject"]["detail"] == detail
    assert advice in blocker["suggestion"]


@pytest.mark.parametrize("value", ["price", "price * qty", "coalesce(price, 0)"])
def test_check_refuses_a_decimal_that_drops_a_place(tmp_path: Path, value: str) -> None:
    body = (
        f"query earlier:\n    from orders\n    select:\n        cost = {value}\n\n"
        "query result:\n    from earlier\n    select:\n        v = Decimal(cost, 12, 1)\n"
    )
    document = sqlite.money_contract()
    status, emitted = emit(tmp_path, body, document, sqlite.MONEY_HEADER)
    assert status == "BLOCKED"
    (found,) = emitted["diagnostics"]
    assert found["code"] == "PIE-S2104"
    assert "the value has 2 decimal places and the type 1" in found["message"]

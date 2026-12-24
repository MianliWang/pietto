"""SQLite project emission (docs/spec/sqlite-project-v1.md).

A project `sqlite.table` source checks; the PostgreSQL, MySQL and DuckDB
emitters refuse it with the blockers they give a source of another family,
and the SQLite adapter emits the tier 1 forms or refuses by its rules.
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_sqlite as sqlite
from _pietto_sql_duckdb import FIELDS, HEADER, PROJECTION, contract, source_entry, write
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
    limit 5
"""
FILTERED_SQL = (
    "SELECT `s0`.`id` AS `id`, ?1 AS `n`, 1 AS `k`, 'a''b' AS `s`,"
    " `s0`.`ok` = 0 AS `f`, ?2 AS `g` FROM `main`.`orders` AS `s0`"
    " WHERE ((`s0`.`amount` > ?1) AND (`s0`.`note` COLLATE BINARY = ?2))"
    " OR ((NOT `s0`.`ok`) AND (`s0`.`note` IS NOT NULL))"
    " ORDER BY `s0`.`amount` DESC NULLS FIRST,"
    " `s0`.`note` COLLATE BINARY ASC NULLS LAST LIMIT 5"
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
    " MIN(`s0`.`id`) AS `lo`, MAX(`s0`.`price`) AS `hi`, 2 AS `k`"
    " FROM `main`.`orders` AS `s0` WHERE `s0`.`note` IS NOT NULL"
    " GROUP BY `s0`.`note` COLLATE BINARY"
    " ORDER BY COUNT(*) DESC NULLS FIRST, `s0`.`note` COLLATE BINARY ASC NULLS LAST"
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


@pytest.mark.parametrize(
    ("clause", "detail"),
    [
        ("select u\n    order by u", "order_key_not_admitted"),
        ("select distinct u", "query_shape_not_admitted"),
        ("select b = u < u", "expression_not_admitted"),
        ("select c = count(u)", "aggregate_not_admitted"),
        ("select n = row_number() window(order by u)", "window_not_admitted"),
        ("group by u\n    select u, c = count()", "group_key_not_admitted"),
    ],
)
def test_uuid_does_not_enable_ordering_or_grouping(
    tmp_path: Path, clause: str, detail: str
) -> None:
    status, document = emit(
        tmp_path,
        f"query result:\n    from orders\n    {clause}\n",
        sqlite.contract(sqlite.source_entry(fields=sqlite.UUID_FIELDS)),
        sqlite.UUID_HEADER,
    )
    assert status == "BLOCKED"
    assert ("PIE-B1003", detail) in details(document)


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
    ("body", "site", "source"),
    [
        (
            "query result:\n    from orders\n"
            "    where any(l.id == orders.id for l in late)\n"
            "    select:\n        id\n" + LATE,
            "any(l.id == orders.id for l in late)",
            1,
        ),
        # The source that the any(...) reads is declared before the FROM source.
        (
            "query result:\n    from customers\n"
            "    where any(o.id == customers.id for o in big_orders)\n"
            "    select:\n        id\n" + BIG_ORDERS,
            "any(o.id == customers.id for o in big_orders)",
            0,
        ),
        # An any(...) that reads the FROM source again brings in no source.
        (
            "query result:\n    from orders\n"
            "    where any(b.id == orders.id for b in big_orders)"
            " and any(l.id == orders.id for l in late)\n"
            "    select:\n        id\n" + BIG_ORDERS + LATE,
            "any(l.id == orders.id for l in late)",
            1,
        ),
    ],
)
def test_a_source_that_only_a_table_reads_for_any_is_refused_at_the_any(
    tmp_path: Path, body: str, site: str, source: int
) -> None:
    status, document = emit(
        tmp_path, body, sqlite.joined_contract(), sqlite.JOINED_HEADER
    )
    assert status == "BLOCKED"
    (count,) = (
        b
        for b in document["blockers"]
        if b["subject"]["detail"] == "source_count_not_admitted"
    )
    lines = (sqlite.JOINED_HEADER + "\n" + body).splitlines()
    (line,) = (n for n, text in enumerate(lines) if site in text)
    assert (count["location"]["line"], count["location"]["column"]) == (
        line + 1,
        lines[line].index(site) + 1,
    )
    assert count["subject"]["reference"] == {"kind": "definition", "position": source}


VIPS = 'source vips: Customer = sqlite.table("vips")\n'


def test_rule_six_stands_at_the_earliest_any_in_the_text(tmp_path: Path) -> None:
    """Two sources that only refused `any(...)`s read, tested in the other
    order than they are declared: rule 6 stands at the first in the text."""
    site = "any(v.id == orders.id for v in vip_rows)"
    body = (
        "query result:\n    from orders\n"
        f"    where {site} and any(c.id == orders.id for c in cust_rows)\n"
        "    select:\n        id\n"
        "\ntable cust_rows:\n    from customers\n    where vip\n    select id\n"
        "\ntable vip_rows:\n    from vips\n    where vip\n    select id\n"
    )
    header = sqlite.JOINED_HEADER + VIPS
    document = sqlite.contract(
        sqlite.source_entry(),
        sqlite.source_entry("customers", sqlite.CUSTOMER_FIELDS),
        sqlite.source_entry("vips", sqlite.CUSTOMER_FIELDS),
    )
    status, result = emit(tmp_path, body, document, header)
    assert status == "BLOCKED"
    (count,) = (
        b
        for b in result["blockers"]
        if b["subject"]["detail"] == "source_count_not_admitted"
    )
    lines = (header + "\n" + body).splitlines()
    (line,) = (n for n, text in enumerate(lines) if site in text)
    assert (count["location"]["line"], count["location"]["column"]) == (
        line + 1,
        lines[line].index(site) + 1,
    )
    assert count["subject"]["reference"] == {"kind": "definition", "position": 2}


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
            "SELECT `s0`.`id` AS `id` FROM `main`.`events` AS `s0`"
            " WHERE (('2024-02-29' COLLATE BINARY <= `s0`.`d`)"
            " AND (`s0`.`d` COLLATE BINARY < '2024-03-01'))"
            " OR (`s0`.`ts` COLLATE BINARY >= '2024-02-29 23:59:59.500000')",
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
            " ORDER BY MAX(`s0`.`ts` COLLATE BINARY) COLLATE BINARY DESC NULLS FIRST",
        ),
        (
            "query result:\n    from events\n    where ts is not None\n    group by k\n"
            "    select:\n        k\n        latest = last(t, order by ts, id)\n",
            "SELECT `s0`.`k` AS `k`, MAX(CASE WHEN `__pietto_rank_1` = 1"
            " THEN `s0`.`t` END) AS `latest` FROM (SELECT `id`, `k`, `d`, `ts`, `t`,"
            " ROW_NUMBER() OVER (PARTITION BY `s0`.`k` ORDER BY `s0`.`ts` COLLATE BINARY"
            " DESC NULLS FIRST, `s0`.`id` DESC NULLS FIRST) AS `__pietto_rank_1`"
            " FROM `main`.`events` AS `s0` WHERE `s0`.`ts` IS NOT NULL) AS `s0`"
            " GROUP BY `s0`.`k`",
        ),
        (
            "query result:\n    from events\n    select:\n        id\n"
            "        r = rank() window(partition by d order by ts desc)\n",
            "SELECT `s0`.`id` AS `id`, RANK() OVER (PARTITION BY `s0`.`d` COLLATE BINARY"
            " ORDER BY `s0`.`ts` COLLATE BINARY DESC NULLS FIRST) AS `r`"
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
    assert document["sql"].endswith(
        f" {kind.upper()} JOIN `main`.`events` AS `s1`"
        f" ON `s0`.`{field}` COLLATE BINARY IS NOT DISTINCT FROM `s1`.`{field}`"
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


@pytest.mark.parametrize("literal", ('"2024-13-01"', '"2024-02-29T00:00:00"'))
def test_a_text_literal_that_spells_no_civil_value_is_refused(
    tmp_path: Path, literal: str
) -> None:
    contract = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
    field = "d" if literal == '"2024-13-01"' else "ts"
    body = f"query result:\n    from events\n    where {field} < {literal}\n"
    status, document = emit(
        tmp_path, body + "    select:\n        id\n", contract, CIVIL_HEADER
    )
    assert status == "BLOCKED"
    assert details(document) == [("PIE-B1003", "expression_not_admitted")]


@pytest.mark.parametrize("call", ("date_of", "hour", "minute"))
def test_a_calendar_call_over_none_is_refused(tmp_path: Path, call: str) -> None:
    contract = sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS))
    body = f"query result:\n    from events\n    select:\n        z = {call}(None)\n"
    status, document = emit(tmp_path, body, contract, CIVIL_HEADER)
    assert status == "BLOCKED"
    assert details(document) == [("PIE-B1003", "expression_not_admitted")]


ANY_POSITIONS = (
    "the selected relation's where or select, not in a let or a where before a JOIN"
)


@pytest.mark.parametrize(
    ("body", "civil", "expected"),
    [
        (
            "query result:\n    from orders\n"
            "    let known = any(c.id == orders.id for c in customers)\n"
            "    where known\n    select:\n        id\n",
            False,
            {
                "query_shape_not_admitted": "read sqlite.table sources or"
                " VALUES relations, directly or through tables and queries that only"
                " rename and filter one of them or their JOIN; test any(...) over a"
                f" sqlite.table source in {ANY_POSITIONS}. Use direct Int, Text, Bool"
                " or Float fields for DISTINCT and ungrouped input for windows. In"
                " qualify, compare a selected Int window with an Int literal or"
                " parameter",
                "source_count_not_admitted": "read one sqlite.table source, or"
                " join sqlite.table sources",
                "expression_not_admitted": "use same-type comparisons, logical"
                " and NULL tests, supported scalar calls, range-proved Int arithmetic"
                " or +, -, * and / of two Float values. Float(n) converts an Int in"
                " select and where. In an aggregate argument use +, - and * of Float"
                " fields and Float literals. Compare a Date or Timestamp"
                " with a Text literal that spells one value (YYYY-MM-DD, YYYY-MM-DD"
                " HH:MM:SS[.ffffff]), and UUID or Bytes values with == or !=. Test"
                f" any(...) in {ANY_POSITIONS}",
            },
        ),
        (
            "query result:\n    from orders\n"
            "    where any(c.id == orders.id for c in customers)\n"
            "    let c = customers\n    left join c on c.id == orders.amount\n"
            "    select:\n        orders.id\n",
            False,
            {
                "join_condition_not_admitted": "use cross join without on, or compare"
                " fields of the same type (Int, Text, Bool, Float, Date or Timestamp)"
                " from the new source and an earlier input, directly or through a"
                f" relationship. Test any(...) in {ANY_POSITIONS}",
            },
        ),
        (
            "query result:\n    from events\n    group by k\n"
            "    select:\n        k\n        n = count_distinct(d)\n",
            True,
            {
                "aggregate_not_admitted": "use count, count_distinct of an Int,"
                " Text, Bool or Float field, min or max of a number, Date or Timestamp,"
                " avg or sum of an Int or Float, or a group test, filtered count or"
                " filtered Int sum",
            },
        ),
    ],
)
def test_a_refusal_names_the_admitted_any_positions_and_aggregate_types(
    tmp_path: Path, body: str, civil: bool, expected: dict[str, str]
) -> None:
    """An `any(...)` in a `let` or in a `where` before a JOIN, and
    `count_distinct` of a `Date`, stay refused; each suggestion says why."""
    contract, header = (
        (sqlite.contract(sqlite.source_entry("events", CIVIL_FIELDS)), CIVIL_HEADER)
        if civil
        else (sqlite.joined_contract(), sqlite.JOINED_HEADER)
    )
    status, document = emit(tmp_path, body, contract, header)
    assert status == "BLOCKED"
    assert {
        b["subject"]["detail"]: b["suggestion"] for b in document["blockers"]
    } == expected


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
    order by note, amount desc
    limit 7
"""
    status, document = emit(tmp_path, body)
    assert status == "VERIFIED"
    assert document["sql"] == (
        "SELECT DISTINCT `s0`.`note` COLLATE BINARY AS `label`, `s0`.`price` AS `price`,"
        " `s0`.`ok` AS `ok`, `s0`.`amount` AS `amount` FROM `main`.`orders` AS `s0`"
        " WHERE `s0`.`ok` AND (`s0`.`id` <= `s0`.`amount`)"
        " ORDER BY `s0`.`note` COLLATE BINARY ASC NULLS LAST, `s0`.`amount` DESC NULLS FIRST LIMIT 7"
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
        " `s0`.`note` COLLATE BINARY DESC NULLS FIRST) AS `words` FROM `main`.`orders` AS `s0`"
    )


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
        "STRING_AGG(`s0`.`note`, '|' ORDER BY `s1`.`name` COLLATE BINARY DESC NULLS FIRST,"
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
            # A comparison's nullability `check` leaves unknown: nullable.
            "f",
            "Bool",
            {
                "storage": {"kind": "sqlite_bool01"},
                "nullable": True,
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
        document["target"]["release"] = "3.45.0"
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
    assert (status, details(document)) == ("BLOCKED", expected)


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "query result:\n    from orders\n    select distinct:\n        nothing = note is None\n",
            [("PIE-B1003", "query_shape_not_admitted", 12)],
        ),
        (
            "query result:\n    let recent:\n        from orders\n"
            "        select:\n            id\n        order by id\n"
            "    from orders\n    select:\n        id\n"
            "        recent_orders = collect recent\n",
            [("PIE-B1003", "query_shape_not_admitted", 16)],
        ),
        (
            "query result:\n    from orders\n    where amount + 1 > 3\n"
            "    select:\n        id\n        s = -1\n",
            [("PIE-B1004", "int_arithmetic_range_proof_missing", 12)],
        ),
        (
            "query result:\n    from orders\n    where price > 1\n"
            "    select:\n        id\n",
            [("PIE-B1003", "expression_not_admitted", 12)],
        ),
        # Rule 9b sorts after rule 9 and before rule 10, wherever its site.
        (
            "query result(p: Int):\n    from orders\n    select:\n"
            "        v = amount + 1\n        w = p + 1\n",
            [
                ("PIE-B1003", "expression_not_admitted", 14),
                ("PIE-B1004", "int_arithmetic_range_proof_missing", 13),
            ],
        ),
        (
            "query result:\n    from orders\n    select:\n"
            "        c = count(amount + 1)\n",
            [
                ("PIE-B1004", "int_arithmetic_range_proof_missing", 13),
            ],
        ),
        # A `let` read inside an aggregate's argument passes `check --project`,
        # and SQLite emission admits no `let` stage.
        (
            "query result:\n    from orders\n    let d = amount\n"
            "    select:\n        c = count(d + 1)\n",
            [
                ("PIE-B1003", "query_shape_not_admitted", 12),
                ("PIE-B1003", "expression_not_admitted", 14),
                ("PIE-B1003", "aggregate_not_admitted", 14),
            ],
        ),
        (
            "query result:\n    from orders\n    group by:\n        note\n"
            "    select:\n        note\n        c = count() + 1\n"
            "        t = sum(amount)\n",
            [
                ("PIE-B1003", "expression_not_admitted", 16),
                ("PIE-B1003", "aggregate_not_admitted", 16),
                ("PIE-B1003", "select_expression_not_admitted", 16),
                ("PIE-B1004", "sum_range_proof_missing", 17),
            ],
        ),
        (
            "query result:\n    from orders\n    group by:\n        note\n"
            "    select:\n        note\n        d = abs(max(id))\n",
            [
                ("PIE-B1003", "expression_not_admitted", 16),
                ("PIE-B1003", "aggregate_not_admitted", 16),
                ("PIE-B1003", "select_expression_not_admitted", 16),
            ],
        ),
        (
            "query result:\n    from orders\n    select v = sum(price) * 2.0\n",
            [
                ("PIE-B1003", "aggregate_not_admitted", 12),
                ("PIE-B1003", "select_expression_not_admitted", 12),
            ],
        ),
        (
            "query result:\n    from orders\n    group by:\n        note\n"
            "    select:\n        note\n        a = stddev(price)\n"
            "        d = count_distinct(price)\n        s = median(price)\n",
            [("PIE-B1003", "aggregate_not_admitted", 16)],
        ),
        (
            "query result:\n    from orders\n    select:\n        id\n"
            '        m = matches(note, "a")\n',
            [("PIE-B1003", "expression_not_admitted", 14)],
        ),
        # A `let` that renames a GROUP BY field passes `check --project`, and
        # SQLite emission admits no `let` stage.
        (
            "query result:\n    from orders\n    let who = note\n    group by note\n"
            "    select:\n        who\n        n = count()\n",
            [("PIE-B1003", "query_shape_not_admitted", 12)],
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
    limit 3
"""
# HAVING writes each key and aggregate itself, never the output alias
# `amount`, which also names a column; `id`'s int_range lies above zero.
HAVING_SQL = (
    "SELECT `s0`.`note` AS `note`, `s0`.`ok` AS `ok`, COUNT(*) AS `amount`,"
    " COUNT(DISTINCT `s0`.`note` COLLATE BINARY) AS `d`,"
    " AVG(CAST(`s0`.`amount` AS REAL)) AS `a`, SUM(`s0`.`id`) AS `s`"
    " FROM `main`.`orders` AS `s0` WHERE `s0`.`amount` > ?1"
    " GROUP BY `s0`.`note` COLLATE BINARY, `s0`.`ok`"
    " HAVING ((COUNT(*) > ?1) AND (`s0`.`ok` = 1))"
    " OR (((`s0`.`note` COLLATE BINARY < ?2)"
    " AND (AVG(CAST(`s0`.`amount` AS REAL)) > 1.5)) AND (SUM(`s0`.`id`) >= 0))"
    " ORDER BY COUNT(DISTINCT `s0`.`note` COLLATE BINARY) DESC NULLS FIRST,"
    " AVG(CAST(`s0`.`amount` AS REAL)) ASC NULLS LAST LIMIT 3"
)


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
            {"storage": {"kind": "sqlite_integer"}, "nullable": True, "domain": full},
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
    ("low", "high", "admitted"),
    [
        ("0", str(2**63 - 1), True),
        ("5", "9", True),
        (str(-(2**63)), "0", True),
        ("-7", "-1", True),
        ("-1", "1", False),
        (str(-(2**63)), str(2**63 - 1), False),
    ],
)
def test_sum_needs_an_int_range_on_one_side_of_zero(
    tmp_path: Path, low: str, high: str, admitted: bool
) -> None:
    """SQLite fails a sum once a partial sum leaves signed 64 bits, so a sum
    over values of both signs may fail where the exact sum fits; over one
    sign every partial sum lies between zero and the result."""
    body = "query result:\n    from orders\n    group by:\n        ok\n"
    body += "    select:\n        ok\n        s = sum(id)\n        n = count()\n"
    status, document = emit(tmp_path, body, _ranged(low, high))
    if admitted:
        assert (status, document["sql"]) == (
            "VERIFIED",
            "SELECT `s0`.`ok` AS `ok`, SUM(`s0`.`id`) AS `s`, COUNT(*) AS `n`"
            " FROM `main`.`orders` AS `s0` GROUP BY `s0`.`ok`",
        )
        return
    assert status == "BLOCKED"
    (blocker,) = document["blockers"]
    assert (blocker["code"], blocker["subject"]["detail"]) == (
        "PIE-B1004",
        "sum_range_proof_missing",
    )
    assert blocker["location"]["line"] == 16
    assert blocker["suggestion"] == (
        "declare an int_range on one side of zero, or keep this sum in"
        " check/plan: SQLite can fail a sum over values of both signs whose"
        " result fits"
    )


def test_a_sum_over_an_unfitting_field_has_no_range_rule(tmp_path: Path) -> None:
    """Rule 35 reads only a field that passes rule 33."""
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
    ("value", "low", "high", "admitted"),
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
def test_int_arithmetic_needs_every_bound_inside_signed_64_bits(
    tmp_path: Path, value: str, low: int, high: int, admitted: bool
) -> None:
    body = f"query result:\n    from orders\n    select:\n        id\n        v = {value}\n"
    status, document = emit(tmp_path, body, _ranges(amount=(low, high), id=(0, 2)))
    if admitted:
        assert status == "VERIFIED", document["blockers"]
        return
    assert status == "BLOCKED"
    (blocker,) = document["blockers"]
    assert (blocker["code"], blocker["subject"]["detail"]) == (
        "PIE-B1004",
        "int_arithmetic_range_proof_missing",
    )
    assert blocker["location"]["line"] == 14
    assert blocker["suggestion"] == (
        "declare int_range bounds that keep each operand and result inside"
        " signed 64 bits and exclude zero from divisors"
    )


@pytest.mark.parametrize(
    ("value", "high", "expected"),
    [
        ("sum(amount * id)", ROOT, []),
        ("sum(-amount)", ROOT, []),
        (
            "sum(amount - id)",
            ROOT,
            [("PIE-B1004", "sum_range_proof_missing")],
        ),
        # Each row's argument too: SQLite sums a REAL without an error.
        (
            "sum(amount + 1)",
            INT_MAX,
            [("PIE-B1004", "int_arithmetic_range_proof_missing")],
        ),
        (
            "avg(amount + 1)",
            INT_MAX,
            [("PIE-B1004", "int_arithmetic_range_proof_missing")],
        ),
        # Rule 35 yields to rule 9b inside the argument, though the argument
        # runs from -1 to 9223372036854775806.
        (
            "sum((amount + 1) - 2)",
            INT_MAX,
            [("PIE-B1004", "int_arithmetic_range_proof_missing")],
        ),
        ("count(amount + 1)", ROOT, []),
        ("min(amount + 1)", ROOT, []),
        ("max(amount + 1)", ROOT, []),
        (
            "min(amount + 1)",
            INT_MAX,
            [("PIE-B1004", "int_arithmetic_range_proof_missing")],
        ),
    ],
)
def test_an_aggregate_argument_is_proved_row_by_row_and_a_sum_one_sided(
    tmp_path: Path, value: str, high: int, expected: list[tuple[str, str]]
) -> None:
    """`amount` runs from 0 to `high` and `id` from 0 to ROOT."""
    body = f"query result:\n    from orders\n    select:\n        s = {value}\n"
    document = _ranges(amount=(0, high), id=(0, ROOT))
    status, emitted = emit(tmp_path, body, document)
    found = details(emitted) if status == "BLOCKED" else []
    assert (status, found) == ("BLOCKED" if expected else "VERIFIED", expected)


@pytest.mark.parametrize("window", ["", " window(order by id)"])
def test_sum_uses_non_null_unique_key_domains_for_all_partial_sums(
    tmp_path: Path, window: str
) -> None:
    body = f"query result:\n    from orders\n    select s = sum(amount){window}\n"
    keyed = sqlite.HEADER.replace(
        "    price: Float", "    price: Float\n    k = unique(id)"
    )
    for name, header, high, ok in (
        ("boundary", keyed, INT_MAX // 2, True),
        ("too-wide", keyed, INT_MAX // 2 + 1, False),
        ("unkeyed", sqlite.HEADER, INT_MAX // 2, False),
        ("nullable", keyed.replace("id: Int", "id: Int | None"), INT_MAX // 2, False),
    ):
        document = _ranges(id=(6, 7), amount=(INT_MIN // 2, high))
        if name == "nullable":
            document["sources"][0]["fields"][0]["representation"]["nullable"] = True
        status, result = emit(tmp_path / name, body, document, header)
        assert status == ("VERIFIED" if ok else "BLOCKED"), result
        if not ok:
            assert details(result) == [("PIE-B1004", "sum_range_proof_missing")]


@pytest.mark.parametrize(
    ("predicate", "allowed"),
    [
        ("amount >= 0 and ok", True),
        ("0 > amount", True),
        ("id >= 0", False),
        ("amount >= 0 or ok", False),
        ("amount != 0", False),
    ],
)
def test_sum_sign_proof_uses_the_same_field_and_only_required_filters(
    tmp_path: Path, predicate: str, allowed: bool
) -> None:
    body = f"query result:\n    from orders\n    where {predicate}\n    select s = sum(amount)\n"
    status, document = emit(tmp_path, body)
    assert status == ("VERIFIED" if allowed else "BLOCKED"), document
    if not allowed:
        assert details(document) == [("PIE-B1004", "sum_range_proof_missing")]


def test_a_self_join_keeps_the_two_field_ranges_independent(tmp_path: Path) -> None:
    body = """query result:
    from orders
    let other = orders
    inner join other on orders.id == other.id
    select delta = orders.amount - other.amount
"""
    status, result = emit(tmp_path, body)
    assert status == "BLOCKED"
    assert details(result) == [("PIE-B1004", "int_arithmetic_range_proof_missing")]


@pytest.mark.parametrize(
    "value",
    [
        "amount + p",
        "price * 2",
        "amount * price",
        "price - None",
        "amount / p",
        "price % 2.0",
        "9223372036854775808",
        "0 - 9223372036854775808",
        "-9223372036854775809",
        "amount + 9223372036854775808",
        "amount * -9223372036854775809",
    ],
)
def test_arithmetic_outside_the_tier_is_rule_9(tmp_path: Path, value: str) -> None:
    """Int arithmetic on parameters stays refused, and so do an operation of an
    Int and a Float, a Float `%` and 9223372036854775808 anywhere but right
    after a unary minus, with no range rule over a literal that rule 9 refuses."""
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
        f" HAVING {TOTAL} > 0.5 ORDER BY {TOTAL} DESC NULLS FIRST",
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
        assert column["representation"] == sqlite.REPRESENTATIONS[tag] | {
            "nullable": True
        }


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
    """Rule 9b reads only fields that pass rule 33, as rule 35 does."""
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
    " BINARY ORDER BY `s0`.`amount` DESC NULLS FIRST) AS `r`, DENSE_RANK() OVER"
    " (ORDER BY `s0`.`ok` ASC NULLS LAST, `s0`.`price` DESC NULLS FIRST) AS `d`,"
    " ROW_NUMBER() OVER (PARTITION BY `s0`.`ok` ORDER BY `s0`.`id` ASC NULLS"
    " LAST) AS `n`, COUNT(*) OVER (PARTITION BY `s0`.`note` COLLATE BINARY RANGE"
    " BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS `c`, COUNT(`s0`.`price`)"
    " OVER (ORDER BY `s0`.`id` ASC NULLS LAST ROWS BETWEEN 2 PRECEDING AND 1"
    " FOLLOWING) AS `k`, MIN(`s0`.`id`) OVER (ORDER BY"
    " `s0`.`note` COLLATE BINARY ASC NULLS LAST GROUPS BETWEEN 1 PRECEDING AND"
    " CURRENT ROW) AS `lo`, MAX(`s0`.`price`) OVER (ORDER BY"
    " `s0`.`id` ASC NULLS LAST RANGE BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING"
    ") AS `hi`, SUM(`s0`.`id`) OVER (ORDER BY `s0`.`id` ASC NULLS"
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
    assert [columns[label]["nullable"] for label in domains] == [False] * 5 + [True] * 4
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
        # With no key, `count()` counts rows in their scan order in any
        # frame but the default (D78.16).
        (
            "        r = count() window(rows between 1 preceding and current row)\n",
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
        # A sliding sum is rule 5c even over a one-sided range, and a mixed
        # range is rule 35 at the window.
        (
            "        s = sum(id) window(order by id rows between 1 preceding"
            " and current row)\n"
            "        t = sum(id) window(order by id rows between current row"
            " and unbounded following)\n",
            [("PIE-B1003", "window_sum_frame_not_admitted", 15)],
        ),
        (
            "        s = sum(price) window(order by id rows between 1 preceding"
            " and current row)\n",
            [("PIE-B1003", "window_sum_frame_not_admitted", 15)],
        ),
        (
            "        s = sum(amount) window(order by id)\n",
            [("PIE-B1004", "sum_range_proof_missing", 15)],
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
            [
                ("PIE-B1003", "query_shape_not_admitted"),
                ("PIE-B1003", "window_not_admitted"),
                ("PIE-B1003", "select_expression_not_admitted"),
            ],
        ),
        # A window that reads no key or argument is still over grouped rows.
        (
            "    group by:\n        note\n    select:\n        note\n"
            "        k = count()\n        c = count() window()\n",
            [
                ("PIE-B1003", "query_shape_not_admitted"),
                ("PIE-B1003", "window_not_admitted"),
                ("PIE-B1003", "select_expression_not_admitted"),
            ],
        ),
        (
            "    select:\n        id\n        r = row_number() window(order by id)\n"
            "    qualify r < 3 and r > 1\n",
            [("PIE-B1003", "query_shape_not_admitted")],
        ),
        (
            "    select:\n        id\n        r = row_number() window(order by id)\n"
            "    qualify r < 3\n    order by note\n",
            [("PIE-B1003", "query_shape_not_admitted")],
        ),
    ],
)
def test_windows_refuse_groups_compound_qualify_and_hidden_outer_keys(
    tmp_path: Path, body: str, expected: list[tuple[str, str]]
) -> None:
    status, document = emit(tmp_path, "query result:\n    from orders\n" + body)
    assert (status, details(document)) == ("BLOCKED", expected)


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
        ") WHERE `c1` <= 1 ORDER BY 1 DESC NULLS FIRST LIMIT 1"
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
    header = sqlite.HEADER.replace("price: Float", "price: Decimal(10, 2)")
    body = "query result(d: Decimal(10, 2)):\n    from orders\n    select:\n"
    body += "        id\n        x = d\n"
    status, document = emit(tmp_path, body, header=header)
    assert (status, details(document)) == (
        "BLOCKED",
        [
            ("PIE-B1003", "field_type_not_admitted"),
            ("PIE-B1003", "parameter_not_admitted"),
            ("PIE-B1002", "contract_storage_mismatch"),
        ],
    )


@pytest.mark.parametrize(
    ("clauses", "expected"),
    [
        # A Decimal quotient has no type, so the statement has no plan.
        (
            "    where price / 2 > price\n    select:\n        id\n",
            [("PIE-B1003", "query_shape_not_admitted")],
        ),
        (
            "    select:\n        a = avg(price)\n",
            [
                ("PIE-B1003", "field_type_not_admitted"),
                ("PIE-B1003", "aggregate_not_admitted"),
                # The fixture's contract keeps `price` stored as a Float.
                ("PIE-B1002", "contract_storage_mismatch"),
            ],
        ),
    ],
)
def test_decimal_division_and_avg_stay_refused(
    tmp_path: Path, clauses: str, expected: list[tuple[str, str]]
) -> None:
    header = sqlite.HEADER.replace("price: Float", "price: Decimal(10, 2)")
    body = "query result:\n    from orders\n" + clauses
    status, document = emit(tmp_path, body, header=header)
    assert (status, details(document)) == ("BLOCKED", expected)


def test_unrelated_refusals_stay_beside_the_sqlite_ones(tmp_path: Path) -> None:
    """Rules 1-35 are checked together: a statement refused for an unrelated
    reason, a bind-safe policy and a contract that misnames the table, keeps
    each refusal in rule order."""
    body = "query result:\n    from orders\n    where amount + 1 > 3\n"
    body += "    select:\n        id\n"
    status, document = emit(
        tmp_path, body, _contract("mismatch"), literal_policy="bind-safe"
    )
    assert (status, details(document)) == (
        "BLOCKED",
        [
            ("PIE-B1003", "literal_policy_not_admitted"),
            ("PIE-B1004", "int_arithmetic_range_proof_missing"),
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
    # An exact duplicate column, and a DuckDB contract whose target, scan and
    # storages are another family's.
    for path, document, expected in (
        ("columns", duplicate, ["sources/0/fields/2/column"]),
        ("target", contract(), ["target/family", "sources/0/scan"]),
    ):
        status, refused = emit(tmp_path / path, sqlite.PROJECTION, document)
        assert status == "INPUT_REJECTED"
        assert {e["kind"] for e in refused["cli_errors"]} == {
            "emission_contract_schema"
        }
        paths = [e["path"] for e in refused["cli_errors"]]
        assert paths[: len(expected)] == expected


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
    limit 4
"""
LEFT_JOIN_SQL = (
    "SELECT `s0`.`id` AS `id`, `s1`.`name` AS `name`"
    " FROM `main`.`orders` AS `s0` LEFT JOIN `main`.`customers` AS `s1`"
    " ON (`s0`.`id` = `s1`.`id`) AND (`s0`.`note` COLLATE BINARY = `s1`.`name`)"
    " WHERE (`s1`.`vip` IS NULL) OR `s1`.`vip`"
    " ORDER BY `s1`.`name` COLLATE BINARY DESC NULLS FIRST LIMIT 4"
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
    " AVG(CAST(`s0`.`amount` AS REAL)) AS `a`, MAX(`s1`.`rate`) AS `hi`"
    " FROM `main`.`orders` AS `s0` INNER JOIN `main`.`customers` AS `s1`"
    " ON `s1`.`id` = `s0`.`id` WHERE `s0`.`ok` = `s1`.`vip`"
    " GROUP BY `s1`.`name` COLLATE BINARY HAVING COUNT(*) > 1"
    " ORDER BY COUNT(*) DESC NULLS FIRST, `s1`.`name` COLLATE BINARY ASC NULLS LAST"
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
        "unique(id)", "unique(name)"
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
        (_join("orders.id == c.id and orders.amount == orders.id"), [(5.1, 27)]),
        (_join("orders.id == c.id and c.id == 1"), [(5.1, 27)]),
        (
            # A JOIN to a query: rule 5 at the JOIN, as in tier 1.
            "query result:\n    from orders\n    let r = recent\n"
            "    inner join r on orders.id == r.id\n    select:\n        orders.id\n",
            [(5, 27), (5.1, 27)],
        ),
        (
            # After an admitted JOIN, both rules name the JOIN to a query.
            "query result:\n    from orders\n    let c = customers\n"
            "    let r = recent\n    inner join c on orders.id == c.id\n"
            "    inner join r on orders.id == r.id\n    select:\n        orders.id\n"
            "    order by:\n        c.name\n",
            [(5, 29), (5.1, 29)],
        ),
        (
            # Beside a JOIN to a query, rules 9-13 and 35 are not checked:
            # not the mixed-sign sum after it, nor a source's fields before
            # or after it, nor arithmetic.
            "query result:\n    from orders\n    let c = customers\n"
            "    let r = folks\n    inner join c on orders.id == c.id\n"
            "    inner join r on orders.id == r.id\n    select:\n"
            "        s = sum(orders.amount)\n"
            "\nquery folks:\n    from customers\n    select:\n        id\n",
            [(5, 29), (5.1, 29)],
        ),
        (
            "query result:\n    from orders\n    let c = customers\n"
            "    let r = folks\n    inner join r on orders.id == r.id\n"
            "    inner join c on orders.id == c.id\n    group by:\n        c.name\n"
            "    select:\n        name = c.name\n        m = max(c.rate)\n"
            "\nquery folks:\n    from customers\n    select:\n        id\n",
            [(5, 28), (5.1, 28)],
        ),
        (
            "query result:\n    from orders\n    let c = customers\n"
            "    let r = folks\n    inner join r on orders.id == r.id\n"
            "    inner join c on orders.id == c.id\n"
            "    where orders.amount + 1 > 2\n    select:\n        c.name\n"
            "    order by:\n        c.name\n"
            "\nquery folks:\n    from customers\n    select:\n        id\n",
            [(5, 28), (5.1, 28)],
        ),
        (
            # An any() that a `let` names, which a relationship's call spells,
            # stays refused; rule 6 stands at the any() that reads `customers`.
            "query result:\n    from orders\n"
            "    let known = any(OC(orders, c) for c in customers)\n"
            "    where known\n    select:\n        id\n"
            "\nrelationship OC(o: Order, c: Customer): o.id == c.id\n",
            [(5, 26), (6, 26), (9, 26)],
        ),
        # Refused for another reason beside an admitted JOIN (77-2): the
        # first site of rule 5 is `distinct`, and of rule 9b the sum, whose
        # bounds the full `int_range` of `amount` leaves unproved.
        (
            _join("orders.id == c.id")
            .replace("select:", "select distinct:")
            .replace("        orders.id", "        missing = c.id is None"),
            [(5, 28)],
        ),
        (
            _join("orders.id == c.id", extra="    where orders.amount + 1 > 2\n"),
            [(9.2, 28)],
        ),
        # PL.48 (1): a `let` read inside an aggregate's argument over JOIN
        # rows passes `check --project`, where it was PIE-S2315, and SQLite
        # emission admits no `let` stage: rule 5 at the `let`, beside the
        # argument's own refusals.
        (
            "query result:\n    from orders\n    let c = customers\n"
            "    inner join c on c.id == orders.amount\n    let d = orders.amount\n"
            "    select:\n        n = count(d + 1)\n",
            [(5, 28), (9, 30), (10, 30)],
        ),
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
        "int_arithmetic_range_proof_missing": 9.2,
        "aggregate_not_admitted": 10,
        "group_key_not_admitted": 12,
        "order_key_not_admitted": 13,
        "sum_range_proof_missing": 35,
    }
    assert [
        (rules[b["subject"]["detail"]], b["location"]["line"])
        for b in document["blockers"]
    ] == expected
    assert [b["code"] for b in document["blockers"]] == [
        "PIE-B1004" if rule in (9.2, 35) else "PIE-B1003" for rule, _line in expected
    ]


def test_a_joined_source_passes_the_source_rules(tmp_path: Path) -> None:
    # Rules 23-35 hold for each JOIN input's source: one without a contract
    # entry, of another family, or with a mixed-sign sum.
    status, document = emit(
        tmp_path / "a", GROUPED_JOIN, joined_contract(customers=False), JOINED_HEADER
    )
    assert details(document) == [("PIE-B1001", "source_mapping_missing")]
    header = JOINED_HEADER.replace(
        'sqlite.table("customers")', 'postgres.table("customers")'
    )
    status, document = emit(tmp_path / "b", GROUPED_JOIN, joined_contract(), header)
    assert ("PIE-B1001", "source_family_mismatch") in details(document)
    body = GROUPED_JOIN.replace("a = avg(orders.amount)", "a = sum(orders.amount)")
    status, document = emit(tmp_path / "c", body, joined_contract(), JOINED_HEADER)
    assert details(document) == [("PIE-B1004", "sum_range_proof_missing")]
    contract = joined_contract()
    contract["sources"][1]["fields"][1]["representation"]["domain"]["collation"] = (
        "NOCASE"
    )
    status, document = emit(tmp_path / "d", LEFT_JOIN, contract, JOINED_HEADER)
    assert details(document) == [("PIE-B1002", "contract_storage_mismatch")]


@pytest.mark.parametrize(
    ("narrowed", "select", "expected"),
    [
        (0, "v = c.id + 1", [("PIE-B1004", "int_arithmetic_range_proof_missing")]),
        (1, "v = c.id + 1", []),
        (0, "s = sum(c.id)", [("PIE-B1004", "sum_range_proof_missing")]),
        (1, "s = sum(c.id)", []),
    ],
)
def test_joined_arithmetic_reads_its_own_input_s_int_range(
    tmp_path: Path, narrowed: int, select: str, expected: list[tuple[str, str]]
) -> None:
    """Rules 9b and 35 read the `int_range` of the input whose field they
    read: `id` lies from 0 to 100 in one source's contract only, and `c.id`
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
    if expected:
        assert (status, details(emitted)) == ("BLOCKED", expected)
    else:
        assert status == "VERIFIED", emitted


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


@pytest.mark.parametrize(
    ("selection", "key", "sql"),
    [
        ("amount", "-amount", "-`s0`.`amount`"),
        ("amount", "amount + 1", "`s0`.`amount` + 1"),
        ("fee = amount * 2", "fee", "2"),
    ],
)
def test_integer_order_requires_an_exact_sqlite_range(
    tmp_path: Path, selection: str, key: str, sql: str
) -> None:
    body = f"query result:\n    from orders\n    select id, {selection}\n    order by {key} desc, id\n"
    status, document = emit(tmp_path / "bounded", body, _ranges(amount=(-10, 10)))
    assert status == "VERIFIED", document
    assert document["sql"].endswith(
        f" ORDER BY {sql} DESC NULLS FIRST, `s0`.`id` ASC NULLS LAST"
    )
    status, document = emit(tmp_path / "wide", body)
    assert status == "BLOCKED" and "sql" not in document
    assert details(document) == [("PIE-B1004", "int_arithmetic_range_proof_missing")]
